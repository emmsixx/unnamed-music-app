use cpal::{
    DeviceId, ErrorKind, FromSample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use music_audio::Output;
use music_core::{Client, Command, DeviceEvent, Snapshot};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Weak,
        atomic::{AtomicU8, AtomicU32, Ordering::Relaxed},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

// Device setup, recovery and teardown can all block. Keep them off GPUI and
// off the decoder. The device worker sleeps indefinitely while paused.
pub struct Sound {
    control: mpsc::Sender<Control>,
    client: Weak<Client>,
    active: bool,
    paused_at: Option<u64>,
    output_stops: u64,
}

/// An output the listener can choose. The driver's own ID survives restarts,
/// and the name still identifies one that is unplugged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
}

pub type OutputList = async_channel::Sender<Vec<OutputDevice>>;

#[derive(Debug)]
enum Control {
    Play(u64),
    Pause,
    Release,
    Choose(Option<DeviceId>),
    List(OutputList),
}

impl Sound {
    pub fn open(root: PathBuf, output: Option<String>) -> (Arc<Client>, Self) {
        // Even asking for the default output format can block on a hung
        // audio service. Let the window open with a provisional rate.
        let chosen = output.and_then(|id| id.parse().ok());
        let (client, output) = Client::open(root, 48_000);
        let client = Arc::new(client);
        let (control, rx) = mpsc::channel();
        let worker = client.clone();
        std::thread::Builder::new()
            .name("audio-device".into())
            .spawn(move || run(worker, rx, output, chosen))
            .expect("start audio device worker");
        (
            client.clone(),
            Self {
                control,
                client: Arc::downgrade(&client),
                active: false,
                paused_at: None,
                output_stops: 0,
            },
        )
    }

    /// Playback moves to the new output where it is. None follows the
    /// system's default.
    pub fn choose(&self, output: Option<String>) {
        let output = output.and_then(|id| id.parse().ok());
        let _ = self.control.send(Control::Choose(output));
    }

    /// Asking the drivers can take a while. The list arrives when they
    /// have answered.
    pub fn list_outputs(&self) -> async_channel::Receiver<Vec<OutputDevice>> {
        let (reply, list) = async_channel::bounded(1);
        let _ = self.control.send(Control::List(reply));
        list
    }

    pub fn update(&mut self, view: &Snapshot) {
        // A paused driver may retain the end of its last period. It can
        // resume unchanged, but a paused seek must discard that old audio
        // even if a fast Play coalesced both updates into one snapshot.
        if self.output_stops != view.output_stops
            || self
                .paused_at
                .is_some_and(|revision| revision != view.timeline_revision || !view.connected)
        {
            // A stalled stream may still say that it is playing. Recreate
            // it even when the failed and retrying snapshots coalesced.
            self.output_stops = view.output_stops;
            self.active = false;
            self.paused_at = None;
            let _ = self.control.send(Control::Release);
        }
        if self.active == view.playing {
            return;
        }
        self.active = view.playing;
        let control = if view.playing {
            self.paused_at = None;
            // Send this before asking the device worker. Even its initial
            // driver query can still be blocked during the first Play.
            if let Some(client) = self.client.upgrade() {
                client.send(Command::Device(DeviceEvent::OutputOpening));
            }
            Control::Play(view.output_stops)
        } else if view.connected {
            self.paused_at = Some(view.timeline_revision);
            Control::Pause
        } else {
            Control::Release
        };
        let _ = self.control.send(control);
    }
}

const HEALTHY: u8 = 0;
const RECOVERING: u8 = 1;
const LOST: u8 = 2;

#[derive(Default)]
struct Health {
    state: AtomicU8,
    xruns: AtomicU32,
}

impl Health {
    fn report(&self, kind: ErrorKind) {
        match kind {
            ErrorKind::Xrun => {
                self.xruns.fetch_add(1, Relaxed);
            }
            ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
            // ALSA plugins can report a burst of backend errors during xrun
            // recovery, then resume on the very next period.
            ErrorKind::BackendError | ErrorKind::DeviceBusy => {
                self.state.fetch_max(RECOVERING, Relaxed);
            }
            _ => self.state.store(LOST, Relaxed),
        }
    }

    fn rendered(&self) {
        if self.state.load(Relaxed) == RECOVERING {
            let _ = self
                .state
                .compare_exchange(RECOVERING, HEALTHY, Relaxed, Relaxed);
        }
    }

    // The error callback only increments an atomic. Coalesce bursts on
    // the device worker and keep totals across device replacements.
    fn collect_xruns(&self, total: &mut u64) -> Option<DeviceEvent> {
        let events = self.xruns.swap(0, Relaxed);
        if events == 0 {
            return None;
        }
        *total += u64::from(events);
        Some(DeviceEvent::OutputUnderruns(*total))
    }
}

// A CPAL callback owns the unique ring consumer. Return it at stream teardown
// so a fresh Play can reopen the default output after the OS replaces it.
struct Lease {
    output: Option<Output>,
    returned: SyncSender<Output>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(output) = self.output.take() {
            let _ = self.returned.try_send(output);
        }
    }
}

fn run(
    client: Arc<Client>,
    rx: Receiver<Control>,
    mut output: Output,
    mut chosen: Option<DeviceId>,
) {
    // Resolve the rate before the first Play whenever possible, without
    // opening or retaining an idle stream. Recheck on every actual open.
    if let Some((_, config)) = find_output(chosen.as_ref()) {
        let Some(configured) = client.configure_output(output, config.sample_rate()) else {
            return;
        };
        output = configured;
    }
    let (returned, available) = mpsc::sync_channel(1);
    let _ = returned.try_send(output);
    let mut stream: Option<cpal::Stream> = None;
    let mut active = false;
    let mut health = Arc::new(Health::default());
    let mut recovering = None;
    let mut xruns = 0;
    let mut last_check = Instant::now();
    loop {
        let message = if active {
            rx.recv_timeout(Duration::from_millis(100))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        if message.is_ok() || last_check.elapsed() >= Duration::from_secs(1) {
            if let Some(event) = health.collect_xruns(&mut xruns) {
                client.send(Command::Device(event));
            }
            last_check = Instant::now();
        }
        let message = match message {
            Ok(Control::List(reply)) => {
                let _ = reply.try_send(outputs());
                continue;
            }
            Ok(Control::Choose(next)) if next == chosen => continue,
            Ok(Control::Choose(next)) => {
                chosen = next;
                stream = None;
                if !active {
                    continue;
                }
                // The ring keeps what the old device has not taken yet.
                active = false;
                recovering = None;
                client.send(Command::Device(DeviceEvent::OutputOpening));
                Ok(Control::Play(client.snapshot().output_stops))
            }
            message => message,
        };
        match message {
            Err(RecvTimeoutError::Disconnected) => break,
            Ok(Control::Choose(_) | Control::List(_)) => unreachable!("handled above"),
            Ok(command @ (Control::Pause | Control::Release)) => {
                // Some output drivers cannot pause and would otherwise
                // keep scheduling silence indefinitely while idle.
                if matches!(command, Control::Release)
                    || stream.as_ref().is_some_and(|s| s.pause().is_err())
                {
                    stream = None;
                }
                active = false;
                recovering = None;
                continue;
            }
            Ok(Control::Play(stops)) => {
                // Setup might finish after a timeout, a sign-out or a
                // manual pause. Never start that stale request on recovery.
                let requested = || {
                    let view = client.snapshot();
                    view.playing && view.output_stops == stops
                };
                if !requested() {
                    continue;
                }
                if health.state.load(Relaxed) == LOST {
                    stream = None;
                }
                // A chosen output can be present and still refuse to open or
                // start, as when another app holds it. Then use the default.
                let fallback = chosen.is_some().then_some(None);
                for target in [Some(chosen.as_ref()), fallback].into_iter().flatten() {
                    if stream.is_none() {
                        health = Arc::new(Health::default());
                        stream = available
                            .recv_timeout(Duration::from_millis(500))
                            .ok()
                            .and_then(|output| {
                                open_stream(
                                    &client,
                                    target,
                                    Lease {
                                        output: Some(output),
                                        returned: returned.clone(),
                                    },
                                    health.clone(),
                                )
                            });
                    }
                    active = requested() && stream.as_ref().is_some_and(|s| s.play().is_ok());
                    if active || !requested() {
                        break;
                    }
                    // Returns the samples for the next attempt.
                    stream = None;
                }
                if active {
                    client.send(Command::Device(DeviceEvent::OutputReady));
                    continue;
                }
                if !requested() {
                    stream = None;
                    recovering = None;
                    continue;
                }
            }
            Err(RecvTimeoutError::Timeout) => match health.state.load(Relaxed) {
                HEALTHY => {
                    recovering = None;
                    continue;
                }
                RECOVERING
                    if recovering.get_or_insert_with(Instant::now).elapsed()
                        < Duration::from_millis(750) =>
                {
                    continue;
                }
                _ => {}
            },
        }
        stream = None;
        active = false;
        recovering = None;
        client.send(Command::Device(DeviceEvent::OutputError));
    }
}

type Usable = (cpal::Device, cpal::SupportedStreamConfig);

fn usable(device: cpal::Device) -> Option<Usable> {
    let config = device.default_output_config().ok()?;
    (config.channels() > 0 && (8_000..=384_000).contains(&config.sample_rate()))
        .then_some((device, config))
}

/// The chosen output, or the system's default while that one is away.
fn find_output(chosen: Option<&DeviceId>) -> Option<Usable> {
    let host = cpal::default_host();
    chosen
        .and_then(|id| host.device_by_id(id))
        .and_then(usable)
        .or_else(|| usable(host.default_output_device()?))
}

/// ALSA lists every plugin and channel layout as a device of its own. Leave
/// out what duplicates another entry or isn't a place to listen.
fn worth_listing(id: &str) -> bool {
    let Some(pcm) = id.strip_prefix("alsa:") else {
        return true;
    };
    let kind = pcm.split(':').next().unwrap_or(pcm);
    !matches!(
        kind,
        "default"
            | "sysdefault"
            | "null"
            | "hw"
            | "front"
            | "rear"
            | "center_lfe"
            | "side"
            | "dmix"
            | "dsnoop"
            | "iec958"
            | "spdif"
            | "lavrate"
            | "samplerate"
            | "speexrate"
            | "speex"
            | "jack"
            | "oss"
            | "upmix"
            | "vdownmix"
            | "usbstream"
    ) && !kind.starts_with("surround")
}

fn outputs() -> Vec<OutputDevice> {
    let Ok(devices) = cpal::default_host().output_devices() else {
        return Vec::new();
    };
    let devices = devices.filter_map(|device| {
        let id = device.id().ok()?.to_string();
        let name = device.description().ok()?.name().trim().to_owned();
        (worth_listing(&id) && !name.is_empty()).then_some(OutputDevice { id, name })
    });
    tell_apart(devices.collect())
}

/// Two of the same model share a name.
fn tell_apart(mut devices: Vec<OutputDevice>) -> Vec<OutputDevice> {
    let mut seen = HashMap::new();
    for device in &mut devices {
        let count = seen.entry(device.name.clone()).or_insert(0);
        *count += 1;
        if *count > 1 {
            device.name = format!("{} ({count})", device.name);
        }
    }
    devices
}

fn open_stream(
    client: &Client,
    chosen: Option<&DeviceId>,
    mut output: Lease,
    health: Arc<Health>,
) -> Option<cpal::Stream> {
    let (device, config) = find_output(chosen)?;
    let rate = config.sample_rate();
    output.output = client.configure_output(output.output.take()?, rate);
    if output.output.as_ref()?.sample_rate() != rate {
        return None;
    }
    macro_rules! stream {
        ($ty:ty) => {
            build::<$ty>(&device, config.into(), output, health).ok()
        };
    }
    match config.sample_format() {
        SampleFormat::F32 => stream!(f32),
        SampleFormat::F64 => stream!(f64),
        SampleFormat::I16 => stream!(i16),
        SampleFormat::I32 => stream!(i32),
        SampleFormat::I24 => stream!(cpal::I24),
        SampleFormat::U16 => stream!(u16),
        SampleFormat::U8 => stream!(u8),
        SampleFormat::I8 => stream!(i8),
        _ => None,
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut lease: Lease,
    health: Arc<Health>,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = config.channels as usize;
    let errors = health.clone();
    device.build_output_stream(
        config,
        move |data: &mut [T], info| {
            health.rendered();
            let output = lease.output.as_mut().expect("live audio callback");
            let time = info.timestamp();
            let queued = time.playback.duration_since(time.callback);
            output.render_with_latency(data.len() / channels, queued, |i, l, r| {
                let frame = &mut data[i * channels..(i + 1) * channels];
                if channels == 1 {
                    frame[0] = T::from_sample(0.5 * (l + r));
                } else {
                    frame[0] = T::from_sample(l);
                    frame[1] = T::from_sample(r);
                    frame[2..].fill(T::from_sample(0.));
                }
            });
        },
        move |err| errors.report(err.kind()),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // A reply channel has no equality of its own.
    impl PartialEq for Control {
        fn eq(&self, other: &Self) -> bool {
            format!("{self:?}") == format!("{other:?}")
        }
    }

    #[test]
    fn a_device_list_names_each_output_once() {
        let device = |id: &str, name: &str| OutputDevice {
            id: id.into(),
            name: name.into(),
        };
        let list = tell_apart(vec![
            device("wasapi:1", "USB DAC"),
            device("wasapi:2", "Speakers"),
            device("wasapi:3", "USB DAC"),
        ]);
        let names: Vec<_> = list.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["USB DAC", "Speakers", "USB DAC (2)"]);
        for id in [
            "alsa:plughw:CARD=PCH,DEV=0",
            "alsa:pipewire",
            "alsa:hdmi:CARD=0",
            "wasapi:null",
        ] {
            assert!(worth_listing(id), "{id}");
        }
        for id in [
            "alsa:null",
            "alsa:hw:0,0",
            "alsa:surround51:CARD=PCH",
            "alsa:default",
        ] {
            assert!(!worth_listing(id), "{id}");
        }
    }

    #[test]
    fn resume_preserves_the_device_only_for_an_unchanged_timeline() {
        for skipped_snapshot in [false, true] {
            let (control, rx) = mpsc::channel();
            let mut device = Sound {
                control,
                client: Weak::new(),
                active: false,
                paused_at: None,
                output_stops: 0,
            };
            let mut view = Snapshot {
                playing: true,
                connected: true,
                ..Snapshot::default()
            };
            device.update(&view);
            view.playing = false;
            view.timeline_revision += 1;
            device.update(&view);
            // Artwork and volume updates leave the paused device intact.
            device.update(&view);
            view.playing = true;
            device.update(&view);
            assert_eq!(
                rx.try_iter().collect::<Vec<_>>(),
                [Control::Play(0), Control::Pause, Control::Play(0)]
            );
            view.playing = false;
            view.timeline_revision += 1;
            device.update(&view);
            view.timeline_revision += 1;
            if !skipped_snapshot {
                device.update(&view);
            }
            view.playing = true;
            device.update(&view);
            assert_eq!(
                rx.try_iter().collect::<Vec<_>>(),
                [Control::Pause, Control::Release, Control::Play(0)]
            );
            view.playing = false;
            view.connected = false;
            device.update(&view);
            assert_eq!(rx.try_recv(), Ok(Control::Release));
        }
    }

    #[test]
    fn a_failed_device_is_released_before_play_even_if_pause_was_not_observed() {
        for paused in [true, false] {
            let (control, rx) = mpsc::channel();
            let mut device = Sound {
                control,
                client: Weak::new(),
                active: false,
                paused_at: None,
                output_stops: 0,
            };
            let mut view = Snapshot {
                connected: true,
                playing: true,
                ..Snapshot::default()
            };
            device.update(&view);
            view.output_stops += 1;
            if paused {
                view.playing = false;
                device.update(&view);
            }
            view.playing = true;
            device.update(&view);
            device.update(&view);
            assert_eq!(
                rx.try_iter().collect::<Vec<_>>(),
                [Control::Play(0), Control::Release, Control::Play(1)]
            );
        }
    }

    #[test]
    fn a_recovered_alsa_period_clears_transient_errors_only() {
        let health = Health::default();
        health.report(ErrorKind::Xrun);
        health.report(ErrorKind::BackendError);
        assert_eq!(health.state.load(Relaxed), RECOVERING);
        health.rendered();
        health.report(ErrorKind::DeviceChanged);
        assert_eq!(health.state.load(Relaxed), HEALTHY);
        health.report(ErrorKind::DeviceNotAvailable);
        health.report(ErrorKind::BackendError);
        health.rendered();
        assert_eq!(health.state.load(Relaxed), LOST);
    }

    #[test]
    fn driver_underruns_are_counted_independently_of_stream_recovery() {
        let device = Health::default();
        let mut total = 0;
        for _ in 0..5 {
            device.report(ErrorKind::Xrun);
        }
        assert!(matches!(
            device.collect_xruns(&mut total),
            Some(DeviceEvent::OutputUnderruns(5))
        ));
        assert!(device.collect_xruns(&mut total).is_none());
        assert_eq!(device.state.load(Relaxed), HEALTHY);
        let replacement = Health::default();
        replacement.report(ErrorKind::Xrun);
        assert!(matches!(
            replacement.collect_xruns(&mut total),
            Some(DeviceEvent::OutputUnderruns(6))
        ));
    }

    #[test]
    fn replacing_a_stream_returns_the_same_consumer() {
        let (_engine, output) = music_audio::Engine::new(48000);
        let (returned, available) = mpsc::sync_channel(1);
        let lease = Lease {
            output: Some(output),
            returned,
        };
        assert!(available.try_recv().is_err());
        drop(lease);
        let mut output = available.try_recv().unwrap();
        assert_eq!(output.render(128, |_, _, _| {}), 0);
    }
}
