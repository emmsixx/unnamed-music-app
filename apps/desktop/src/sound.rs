use cpal::{
    ErrorKind, FromSample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use music_audio::Output;
use music_core::{Client, Command, DeviceEvent};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering::Relaxed},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

// Device setup, recovery and teardown can all block. Keep them off GPUI and
// off the decoder. The device worker sleeps indefinitely while paused.
pub struct Sound {
    control: mpsc::Sender<bool>,
    active: bool,
}

impl Sound {
    pub fn open(root: PathBuf) -> (Arc<Client>, Self) {
        let rate = cpal::default_host()
            .default_output_device()
            .and_then(|d| d.default_output_config().ok())
            .map(|c| c.sample_rate())
            .filter(|r| (8000..=384000).contains(r))
            .unwrap_or(48000);
        let (client, output) = Client::open(root, rate);
        let client = Arc::new(client);
        let (control, rx) = mpsc::channel();
        let worker = client.clone();
        std::thread::Builder::new()
            .name("audio-device".into())
            .spawn(move || run(worker, rx, output, rate))
            .expect("start audio device worker");
        (
            client,
            Self {
                control,
                active: false,
            },
        )
    }

    pub fn update(&mut self, playing: bool) {
        if self.active != playing {
            let _ = self.control.send(playing);
            self.active = playing;
        }
    }
}

const HEALTHY: u8 = 0;
const RECOVERING: u8 = 1;
const LOST: u8 = 2;

#[derive(Default)]
struct Health(AtomicU8);

impl Health {
    fn report(&self, kind: ErrorKind) {
        match kind {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
            // ALSA plugins can report a burst of backend errors during xrun
            // recovery, then resume on the very next period.
            ErrorKind::BackendError | ErrorKind::DeviceBusy => {
                self.0.fetch_max(RECOVERING, Relaxed);
            }
            _ => self.0.store(LOST, Relaxed),
        }
    }

    fn rendered(&self) {
        if self.0.load(Relaxed) == RECOVERING {
            let _ = self
                .0
                .compare_exchange(RECOVERING, HEALTHY, Relaxed, Relaxed);
        }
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

fn run(client: Arc<Client>, rx: Receiver<bool>, output: Output, rate: u32) {
    let (returned, available) = mpsc::sync_channel(1);
    let _ = returned.try_send(output);
    let mut stream: Option<cpal::Stream> = None;
    let mut active = false;
    let mut health = Arc::new(Health::default());
    let mut recovering = None;
    loop {
        let message = if active {
            rx.recv_timeout(Duration::from_millis(100))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match message {
            Err(RecvTimeoutError::Disconnected) => break,
            Ok(false) => {
                if let Some(s) = &stream {
                    let _ = s.pause();
                }
                active = false;
                recovering = None;
                continue;
            }
            Ok(true) => {
                if health.0.load(Relaxed) == LOST {
                    stream = None;
                }
                if stream.is_none() {
                    health = Arc::new(Health::default());
                    stream = available
                        .recv_timeout(Duration::from_millis(500))
                        .ok()
                        .and_then(|output| {
                            open_stream(
                                rate,
                                Lease {
                                    output: Some(output),
                                    returned: returned.clone(),
                                },
                                health.clone(),
                            )
                        });
                }
                if stream.as_ref().is_some_and(|s| s.play().is_ok()) {
                    active = true;
                    client.send(Command::Device(DeviceEvent::OutputReady));
                    continue;
                }
            }
            Err(RecvTimeoutError::Timeout) => match health.0.load(Relaxed) {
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

fn open_stream(rate: u32, output: Lease, health: Arc<Health>) -> Option<cpal::Stream> {
    let device = cpal::default_host().default_output_device()?;
    let mut config = device.default_output_config().ok()?;
    if config.sample_rate() != rate {
        // Never feed the original clock to a replacement at a different rate.
        config = device
            .supported_output_configs()
            .ok()?
            .filter(|c| c.channels() == config.channels())
            .find_map(|c| c.try_with_sample_rate(rate))?;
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
        move |data: &mut [T], _| {
            health.rendered();
            let output = lease.output.as_mut().expect("live audio callback");
            output.render(data.len() / channels, |i, l, r| {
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
    #[test]
    fn a_recovered_alsa_period_clears_transient_errors_only() {
        let health = Health::default();
        health.report(ErrorKind::Xrun);
        health.report(ErrorKind::BackendError);
        assert_eq!(health.0.load(Relaxed), RECOVERING);
        health.rendered();
        health.report(ErrorKind::DeviceChanged);
        assert_eq!(health.0.load(Relaxed), HEALTHY);
        health.report(ErrorKind::DeviceNotAvailable);
        health.report(ErrorKind::BackendError);
        health.rendered();
        assert_eq!(health.0.load(Relaxed), LOST);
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
