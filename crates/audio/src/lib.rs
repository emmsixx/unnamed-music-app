//! Stereo playback. The producer runs on a decoder thread. The only code on
//! the device thread is Output::render and the host's sample-format conversion.
mod buffering;
mod decoder;
mod mp3;
mod resample;
pub use decoder::buffered_ogg_duration_ms;
pub use mp3::{Mp3Index, Mp3Point, mp3_duration_ms};

use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub const HALF: u16 = 75;
pub const NORMAL: u16 = 100;
pub const DOUBLE: u16 = 150;
pub const MIN: u16 = 50;
pub const MAX: u16 = 200;

fn duration_ms(samples: u64, rate: u32) -> Option<u32> {
    if !(8_000..=384_000).contains(&rate) {
        return None;
    }
    let rate = u64::from(rate);
    let ms = samples.checked_mul(1000)?.checked_add(rate / 2)? / rate;
    u32::try_from(ms).ok().filter(|&value| value > 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("This track's audio format is unsupported.")]
    Unsupported,
    #[error("The audio stream ended unexpectedly. Try playing it again.")]
    Stream,
    #[error("The track ended early. Press Play to retry from this position.")]
    Incomplete,
    #[error("This position is outside the available audio. Try an earlier point in the track.")]
    Seek,
    #[error("Could not convert audio to the output format.")]
    Resample,
    #[error("Playback was superseded.")]
    Cancelled,
    #[error("The audio output disconnected.")]
    Disconnected,
}

struct Frame {
    samples: [f32; 2],
    generation: u32,
    speed: u16, // zero marks the end of a fully decoded stream
}

struct Clock {
    generation: AtomicU32,
    playing: AtomicBool,
    speed: AtomicU16,
    volume: AtomicU8,
    replay_gain: AtomicU32,
    interaction: AtomicU32,
    start_ms: AtomicU32,
    rendered: AtomicU64,
    finished: AtomicU32,
    output_tail_ms: AtomicU32,
    audible: AtomicU32,
    underruns: AtomicU32,
    frame_limit: AtomicU32,
    opening_limit: AtomicU32,
}

/// Controllers are owned by the application actor. Clones share the same sink.
#[derive(Clone)]
pub struct Engine {
    clock: Arc<Clock>,
    writer: Arc<Writer>,
}

// Only control and decoder threads have a Writer. The device callback
// consumes the ring without taking a lock or waking another thread.
struct Writer {
    state: Mutex<ProducerState>,
    changed: Condvar,
}

struct ProducerState {
    producer: Producer<Frame>,
    sample_rate: u32,
    converted_for: Option<u32>,
    refill: Duration,
}

impl ProducerState {
    fn new(producer: Producer<Frame>, sample_rate: u32) -> Self {
        Self {
            producer,
            sample_rate,
            converted_for: None,
            // The producer waits only after filling the ring. Leave at
            // least five intervals of headroom for scheduling jitter.
            refill: Duration::from_millis(u64::from(
                (initial_limit(sample_rate) * 1000 / sample_rate / 6).min(10),
            )),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum OutputChange {
    Unchanged,
    Configured,
    RestartVoice,
}

/// Unique owner of the read side. Never shared between simultaneous callbacks.
pub struct Output {
    clock: Arc<Clock>,
    consumer: Consumer<Frame>,
    sample_rate: u32,
    target: buffering::FillTarget,
    generation: u32,
    source_ticks: u64,
    starved: bool,
    preroll: usize,
}

/// A writer is invalidated by the next track, seek or stop. Stale HTTP reads
/// can finish in the background without feeding the new track.
pub struct Voice {
    engine: Engine,
    generation: u32,
}

// The device callback must never allocate, resize or signal the producer.
const RING_FRAMES: usize = 32_768;

fn initial_limit(sample_rate: u32) -> u32 {
    // A locked iPhone can request an entire 4096-frame hardware slice.
    // Keep room for it plus a decoder block, including at 44.1 kHz.
    (sample_rate / 20).max(4096 + 512)
}

impl Engine {
    pub fn new(sample_rate: u32) -> (Self, Output) {
        assert!((8_000..=384_000).contains(&sample_rate));
        let (producer, consumer) = RingBuffer::new(RING_FRAMES);
        let clock = Arc::new(Clock {
            generation: AtomicU32::new(1),
            playing: AtomicBool::new(false),
            speed: AtomicU16::new(NORMAL),
            volume: AtomicU8::new(100),
            replay_gain: AtomicU32::new(1_f32.to_bits()),
            interaction: AtomicU32::new(0),
            start_ms: AtomicU32::new(0),
            rendered: AtomicU64::new(0),
            finished: AtomicU32::new(0),
            output_tail_ms: AtomicU32::new(0),
            audible: AtomicU32::new(0),
            underruns: AtomicU32::new(0),
            frame_limit: AtomicU32::new(initial_limit(sample_rate)),
            opening_limit: AtomicU32::new(initial_limit(sample_rate)),
        });
        (
            Self {
                clock: clock.clone(),
                writer: Arc::new(Writer {
                    state: Mutex::new(ProducerState::new(producer, sample_rate)),
                    changed: Condvar::new(),
                }),
            },
            Output::new(clock, consumer, sample_rate),
        )
    }

    /// Rebuild the PCM ring on the control worker, after the previous
    /// device has surrendered its unique consumer. The clock, volume and
    /// speed survive. Restart only if conversion had already begun.
    pub fn configure_output(&self, output: &mut Output, sample_rate: u32) -> OutputChange {
        if output.sample_rate == sample_rate
            || !Arc::ptr_eq(&output.clock, &self.clock)
            || !(8_000..=384_000).contains(&sample_rate)
        {
            return OutputChange::Unchanged;
        }
        let (producer, consumer) = RingBuffer::new(RING_FRAMES);
        let Ok(mut current) = self.writer.state.lock() else {
            return OutputChange::Unchanged;
        };
        // An HTTP reader that has not reached its first sample yet can
        // keep its connection. Once conversion starts, retire the voice
        // before exposing the new ring to any waiting writers.
        let change = if current.converted_for == Some(self.clock.generation.load(Acquire)) {
            self.clock.playing.store(false, Release);
            self.clock.start_ms.store(self.position_ms(), Relaxed);
            self.clock.generation.fetch_add(1, AcqRel);
            OutputChange::RestartVoice
        } else {
            OutputChange::Configured
        };
        self.clock
            .frame_limit
            .store(initial_limit(sample_rate), Relaxed);
        self.clock
            .opening_limit
            .store(initial_limit(sample_rate), Relaxed);
        *current = ProducerState::new(producer, sample_rate);
        *output = Output::new(self.clock.clone(), consumer, sample_rate);
        self.writer.changed.notify_all();
        change
    }

    pub fn begin(&self, position_ms: u32, playing: bool) -> Voice {
        self.clock.playing.store(false, Release);
        self.clock.start_ms.store(position_ms, Relaxed);
        let generation = self.clock.generation.fetch_add(1, AcqRel).wrapping_add(1);
        self.set_playing(playing);
        Voice {
            engine: self.clone(),
            generation,
        }
    }

    pub fn stop(&self) {
        self.begin(0, false);
    }
    pub fn set_playing(&self, playing: bool) {
        // Pair the state change with the writer's wait so resuming or
        // retiring a paused voice cannot lose its wake-up.
        let _guard = self.writer.state.lock().ok();
        self.clock.playing.store(playing, Release);
        self.writer.changed.notify_all();
    }
    /// Let the decoder reduce its lead while a control is in use. This
    /// hint never drops queued samples or changes the audio or source clock.
    pub fn prepare_adjustment(&self) {
        self.clock.interaction.fetch_add(1, Relaxed);
    }
    pub fn set_speed(&self, rate: u16) {
        let rate = rate.clamp(MIN, MAX);
        if self.clock.speed.swap(rate, Relaxed) != rate {
            self.prepare_adjustment();
        }
    }
    pub fn speed(&self) -> u16 {
        self.clock.speed.load(Relaxed)
    }
    pub fn set_volume(&self, percent: u8) {
        let level = percent.min(100);
        if self.clock.volume.swap(level, Relaxed) != level {
            self.prepare_adjustment();
        }
    }
    /// Already limited by the recording's peak on the control worker.
    /// The converter ramps the combined gain after resampling.
    pub fn set_replay_gain(&self, multiplier: f32) {
        self.clock.replay_gain.store(multiplier.to_bits(), Relaxed);
    }
    fn gain(&self) -> f32 {
        let fraction = f32::from(self.clock.volume.load(Relaxed)) / 100.;
        fraction * fraction * f32::from_bits(self.clock.replay_gain.load(Relaxed))
    }
    pub fn finished(&self) -> bool {
        self.clock.finished.load(Acquire) == self.clock.generation.load(Acquire)
    }
    /// Sample decoder backpressure from the control worker. If a writer is
    /// busy, defer the check. The device callback never visits the writer.
    pub fn output_full(&self) -> bool {
        self.writer
            .state
            .try_lock()
            .is_ok_and(|state| self.slots(&state.producer) == 0)
    }
    fn slots(&self, producer: &Producer<Frame>) -> usize {
        let queued = RING_FRAMES - producer.slots();
        self.frame_budget().saturating_sub(queued)
    }

    // Before a new track or seek first reaches the device, speed commands
    // may still be arriving for that selection. Keep the opening short.
    // Once heard, use the full steady reserve, including after a stall.
    fn frame_budget(&self) -> usize {
        if self.rendered_position_ms().is_none() {
            self.clock.opening_limit.load(Relaxed) as usize
        } else {
            self.clock.frame_limit.load(Relaxed) as usize
        }
    }
    /// Time to keep the device running after the last packet of the queue.
    /// Subsequent songs can enter the output immediately.
    pub fn output_tail(&self) -> Duration {
        Duration::from_millis(self.clock.output_tail_ms.load(Relaxed).into())
    }
    pub fn underruns(&self) -> u32 {
        self.clock.underruns.load(Relaxed)
    }
    pub fn buffering(&self) -> bool {
        self.clock.playing.load(Acquire)
            && self.clock.audible.load(Acquire) != self.clock.generation.load(Acquire)
            && !self.finished()
    }
    pub fn position_ms(&self) -> u32 {
        self.rendered_position_ms()
            .unwrap_or_else(|| self.start_ms())
    }
    /// Where the current generation begins, heard or not.
    pub fn start_ms(&self) -> u32 {
        self.clock.start_ms.load(Relaxed)
    }

    /// The requested position is visible immediately. Only the device's
    /// first rendered frames can confirm the current generation has started.
    pub fn rendered_position_ms(&self) -> Option<u32> {
        let stamp = self.clock.rendered.load(Acquire);
        ((stamp >> 32) as u32 == self.clock.generation.load(Acquire)).then_some(stamp as u32)
    }
}

impl Output {
    fn new(clock: Arc<Clock>, consumer: Consumer<Frame>, sample_rate: u32) -> Self {
        Self {
            target: buffering::FillTarget::new(clock.interaction.load(Relaxed)),
            clock,
            consumer,
            sample_rate,
            generation: 0,
            source_ticks: 0,
            starved: true,
            // Wait for a short cushion after starting, seeking or
            // starvation. This is buffered PCM, not a wall-clock delay.
            preroll: (sample_rate / 25) as usize,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Returns frames of real audio. Always writes the entire requested region,
    /// including silence on pause, seek, end-of-stream and network starvation.
    pub fn render(&mut self, frames: usize, write: impl FnMut(usize, f32, f32)) -> usize {
        self.render_with_latency(frames, Duration::ZERO, write)
    }

    /// `queued` is the delay until this block reaches the output. Some
    /// backends don't report it. Never sample a system clock in the callback.
    pub fn render_with_latency(
        &mut self,
        frames: usize,
        queued: Duration,
        mut write: impl FnMut(usize, f32, f32),
    ) -> usize {
        let mut n = 0;
        let mut finished = false;
        let clock = &self.clock;
        let volume = clock.volume.load(Relaxed);
        if let Some((opening, limit)) =
            self.target
                .update(self.sample_rate, frames, clock.interaction.load(Relaxed))
        {
            clock.opening_limit.store(opening, Relaxed);
            clock.frame_limit.store(limit, Relaxed);
        }
        let generation = clock.generation.load(Acquire);
        if self.generation != generation {
            self.generation = generation;
            self.source_ticks = 0;
            self.starved = true;
        }
        if clock.playing.load(Acquire) && clock.finished.load(Relaxed) != generation {
            // Take one snapshot of the ring per hardware period. Recheck the
            // generation before consuming it so a concurrent seek cannot make
            // this callback discard frames belonging to the new voice.
            // Mute includes previously queued samples. Still consume frames
            // and advance source time, including while seeking.
            let muted = volume == 0;
            let available = self.consumer.slots();
            let target = frames
                .max(self.preroll)
                .min(self.consumer.buffer().capacity());
            if available != 0
                && let Ok(chunk) = self.consumer.read_chunk(available)
                && clock.generation.load(Acquire) == generation
            {
                let (first, second) = chunk.as_slices();
                let data = first.iter().chain(second);
                let stale = data
                    .clone()
                    .take_while(|f| f.generation != generation)
                    .count();
                // Only the current writer can append to this generation,
                // and its end marker is always its final slot. Consume it
                // alongside a full last period as well as a short tail.
                let end = stale < available
                    && second
                        .last()
                        .or_else(|| first.last())
                        .is_some_and(|f| f.speed == 0);
                let mut consumed = stale;
                // A single decoder block may cover just one small callback.
                // Don't play a fragment and immediately stall. A complete
                // short tail is always playable, even below the target.
                if !self.starved || available - stale >= target || end {
                    let remaining = available - stale - usize::from(end);
                    for frame in data.skip(stale).take(remaining.min(frames)) {
                        let [left, right] = if muted { [0.; 2] } else { frame.samples };
                        write(n, left, right);
                        n += 1;
                        self.source_ticks += u64::from(frame.speed);
                    }
                    finished = end && n == remaining;
                    consumed += n + usize::from(finished);
                }
                chunk.commit(consumed);
            }
            if n > 0 {
                let elapsed_ms = self.source_ticks * 10 / u64::from(self.sample_rate);
                let pos = clock
                    .start_ms
                    .load(Relaxed)
                    .saturating_add(elapsed_ms as u32);
                clock
                    .rendered
                    .store((u64::from(generation) << 32) | u64::from(pos), Release);
                self.starved = false;
                clock.audible.store(generation, Release);
            }
            if finished {
                // The hardware still has the last block and possibly earlier
                // ones in flight. Include a scheduling period of headroom,
                // a floor for unknown latency and a cap for bad timestamps.
                let period = (frames as u128 * 1000).div_ceil(u128::from(self.sample_rate));
                let tail = (queued.as_millis() + 2 * period).clamp(80, 500);
                clock.output_tail_ms.store(tail as u32, Relaxed);
                // Publish both values before advancing the queue.
                clock.finished.store(generation, Release);
            } else if n < frames && !self.starved && clock.generation.load(Acquire) == generation {
                clock.underruns.fetch_add(1, Relaxed);
                clock.audible.store(0, Release);
                self.starved = true;
            }
        }
        for i in n..frames {
            write(i, 0.0, 0.0);
        }
        n
    }
}

impl Voice {
    pub fn active(&self) -> bool {
        self.generation == self.engine.clock.generation.load(Acquire)
    }

    // Claim the device format once per converter, at the first decoded
    // sample. Serialize this boundary with a concurrent device change.
    fn output_rate(&self) -> Result<u32, Error> {
        let mut state = self
            .engine
            .writer
            .state
            .lock()
            .map_err(|_| Error::Disconnected)?;
        if !self.active() {
            return Err(Error::Cancelled);
        }
        state.converted_for = Some(self.generation);
        Ok(state.sample_rate)
    }

    fn send(&self, mut samples: &[f32], speed: u16) -> Result<(), Error> {
        let writer = &self.engine.writer;
        while !samples.is_empty() {
            if !self.active() {
                return Err(Error::Cancelled);
            }
            let mut state = writer.state.lock().map_err(|_| Error::Disconnected)?;
            // Serialize generations at the producer boundary. Stale frames
            // may precede a new voice but can never interleave with it.
            if !self.active() {
                return Err(Error::Cancelled);
            }
            state.converted_for = Some(self.generation);
            let producer = &mut state.producer;
            if producer.is_abandoned() {
                return Err(Error::Disconnected);
            }
            let slots = self.engine.slots(producer).min(samples.len() / 2);
            if slots > 0 {
                let frames = samples[..2 * slots]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| Frame {
                        samples: [pair[0].clamp(-1.0, 1.0), pair[1].clamp(-1.0, 1.0)],
                        generation: self.generation,
                        speed,
                    });
                producer
                    .write_chunk_uninit(slots)
                    .map_err(|_| Error::Disconnected)?
                    .fill_from_iter(frames);
            }
            samples = &samples[2 * slots..];
            if !samples.is_empty() {
                let wait = if self.engine.clock.playing.load(Acquire) {
                    state.refill
                } else {
                    // A controller normally signals first. Also notice an
                    // abandoned consumer if its host vanishes during pause.
                    Duration::from_secs(2)
                };
                drop(
                    writer
                        .changed
                        .wait_timeout(state, wait)
                        .map_err(|_| Error::Disconnected)?,
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_an_output_retires_old_pcm_and_keeps_the_source_clock() {
        let (engine, mut output) = Engine::new(48_000);
        let (_, mut wrong) = Engine::new(44_100);
        let previous = engine.begin(900, true);
        previous.send(&vec![0.8; 4096 * 2], NORMAL).unwrap();
        assert_eq!(
            engine.configure_output(&mut wrong, 48_000),
            OutputChange::Unchanged
        );
        assert_eq!(
            engine.configure_output(&mut output, 0),
            OutputChange::Unchanged
        );
        assert_eq!(
            engine.configure_output(&mut output, 48_000),
            OutputChange::Unchanged
        );
        assert!(previous.active());
        assert_eq!(output.render(480, |_, _, _| {}), 480);
        assert_eq!(
            engine.configure_output(&mut output, 96_000),
            OutputChange::RestartVoice
        );
        assert_eq!(engine.position_ms(), 910);
        assert_eq!(previous.send(&[0.8; 2], NORMAL), Err(Error::Cancelled));
        let next = engine.begin(engine.position_ms(), true);
        assert_eq!(
            output.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))),
            0
        );
        next.send(&vec![0.4; 4096 * 2], DOUBLE).unwrap();
        assert_eq!(
            output.render(960, |_, l, r| assert_eq!((l, r), (0.4, 0.4))),
            960
        );
        assert_eq!(engine.position_ms(), 925);
    }

    #[test]
    fn a_full_paused_ring_wakes_on_resume_or_replacement() {
        use std::sync::mpsc;
        for resume in [true, false] {
            let (engine, mut output) = Engine::new(48_000);
            let voice = engine.begin(500, false);
            let frames = output.clock.frame_limit.load(Relaxed) as usize;
            voice.send(&vec![0.5; frames * 2], NORMAL).unwrap();
            let (tx, rx) = mpsc::channel();
            let worker = std::thread::spawn(move || {
                tx.send(voice.send(&[0.25, 0.25], NORMAL)).unwrap();
            });
            assert!(rx.recv_timeout(Duration::from_millis(30)).is_err());
            if resume {
                engine.set_playing(true);
                assert_eq!(
                    output.render(frames, |_, l, r| assert_eq!((l, r), (0.5, 0.5))),
                    frames
                );
                assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), Ok(()));
                assert_eq!(
                    output.render(1, |_, l, r| assert_eq!((l, r), (0.25, 0.25))),
                    1
                );
            } else {
                engine.begin(1_500, false);
                assert_eq!(
                    rx.recv_timeout(Duration::from_secs(1)).unwrap(),
                    Err(Error::Cancelled)
                );
                assert_eq!(engine.position_ms(), 1_500);
                assert_eq!(
                    output.render(512, |_, l, r| assert_eq!((l, r), (0., 0.))),
                    0
                );
            }
            worker.join().unwrap();
        }
    }

    #[test]
    fn an_oversized_device_period_can_play_whole_blocks_without_larger_normal_latency() {
        let (engine, mut out) = Engine::new(48_000);
        let voice = engine.begin(0, true);
        let ordinary = 4096 + 512;
        let period = 8192;
        voice.send(&vec![0.25; ordinary * 2], NORMAL).unwrap();
        assert!(engine.output_full());
        // The first callback is the earliest some backends tell us their
        // actual period. Keep all the audio until a full period is ready.
        assert_eq!(
            out.render(period, |_, l, r| assert_eq!((l, r), (0., 0.))),
            0
        );
        assert!(!engine.output_full());
        voice
            .send(&vec![0.25; (period - ordinary) * 2], NORMAL)
            .unwrap();
        for block in 0..8 {
            if block != 0 {
                voice.send(&vec![0.25; period * 2], NORMAL).unwrap();
            }
            assert_eq!(
                out.render(period, |_, l, r| assert_eq!((l, r), (0.25, 0.25))),
                period
            );
        }
        assert_eq!(engine.position_ms(), 1365);
        assert_eq!(engine.underruns(), 0);
    }

    #[test]
    fn a_large_callback_fits_and_network_starvation_freezes_the_clock() {
        let (engine, mut out) = Engine::new(44_100);
        let voice = engine.begin(500, true);
        assert!(engine.buffering());
        assert!(out.consumer.buffer().capacity() >= 4096);
        voice.send(&[0.25; 8192], NORMAL).unwrap();
        assert_eq!(out.render(4096, |_, _, _| {}), 4096);
        assert!(!engine.buffering());
        let played = engine.position_ms();
        for _ in 0..4 {
            assert_eq!(out.render(128, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
        }
        assert_eq!(engine.position_ms(), played);
        assert!(engine.buffering());
        assert_eq!(engine.underruns(), 1);
        voice.send(&[0.5; 256], DOUBLE).unwrap();
        assert_eq!(out.render(128, |_, _, _| {}), 0);
        assert_eq!(engine.underruns(), 1);
        voice.send(&[0.5; 4096], DOUBLE).unwrap();
        assert_eq!(out.render(128, |_, _, _| {}), 128);
        assert!(!engine.buffering());
        assert!(engine.position_ms() > played);
    }

    #[test]
    fn seek_primes_the_ring_but_plays_a_short_final_block() {
        let (engine, mut output) = Engine::new(48_000);
        let prior = engine.begin(0, true);
        prior.send(&[0.9; 800], NORMAL).unwrap();
        let current = engine.begin(30_000, true);
        assert_eq!(engine.rendered_position_ms(), None);
        current.send(&[0.25; 240], MAX).unwrap();
        assert_eq!(
            output.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))),
            0
        );
        assert_eq!(engine.position_ms(), 30_000);
        assert!(engine.buffering());
        current.send(&[0.25; 720], MAX).unwrap();
        // A 10 ms callback can fit, but the next packet hasn't arrived.
        assert_eq!(
            output.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))),
            0
        );
        assert!(engine.buffering());
        current.send(&[0.25; 2880], MAX).unwrap();
        assert_eq!(
            output.render(480, |_, l, r| assert_eq!((l, r), (0.25, 0.25))),
            480
        );
        assert_eq!(engine.position_ms(), 30_020);
        assert_eq!(engine.rendered_position_ms(), Some(30_020));
        for _ in 0..3 {
            assert_eq!(output.render(480, |_, _, _| {}), 480);
        }
        current.send(&[0.5; 96], NORMAL).unwrap();
        current.send(&[0., 0.], 0).unwrap();
        assert_eq!(output.render(480, |_, _, _| {}), 48);
        assert!(engine.finished());
        assert_eq!(engine.position_ms(), 30_081);
        assert_eq!(engine.underruns(), 0);

        let short = engine.begin(0, true);
        short.send(&[0.5; 96], NORMAL).unwrap();
        short.send(&[0., 0.], 0).unwrap();
        assert_eq!(output.render(480, |_, _, _| {}), 48);
        assert!(engine.finished());
    }

    #[test]
    fn hardware_tail_accounts_for_periods_and_bounds_backend_timestamps() {
        let (engine, mut out) = Engine::new(48_000);
        for (queued, frames, expected) in [
            (0, 128, 80),
            (0, 4096, 172),
            (115, 480, 135),
            (u64::MAX, 480, 500),
        ] {
            let voice = engine.begin(0, true);
            voice.send(&[0.5; 96], NORMAL).unwrap();
            voice.send(&[0., 0.], 0).unwrap();
            assert_eq!(
                out.render_with_latency(frames, Duration::from_millis(queued), |_, _, _| {}),
                48
            );
            assert!(engine.finished());
            assert_eq!(engine.output_tail(), Duration::from_millis(expected));
        }
    }

    #[test]
    fn finishing_on_a_hardware_boundary_needs_no_extra_silent_callback() {
        for period in [64, 480, 1_024, 4_096] {
            let (engine, mut out) = Engine::new(48_000);
            let previous = engine.begin(0, true);
            previous.send(&[0.; 16], NORMAL).unwrap();
            previous.send(&[0., 0.], 0).unwrap();
            let current = engine.begin(17, true);
            current.send(&vec![0.25; period * 2], NORMAL).unwrap();
            current.send(&[0., 0.], 0).unwrap();
            assert_eq!(
                out.render(period, |_, l, r| assert_eq!((l, r), (0.25, 0.25))),
                period
            );
            assert!(engine.finished());
            assert_eq!(engine.rendered_position_ms(), Some(17 + period as u32 / 48));
            assert_eq!(
                out.render(period, |_, l, r| assert_eq!((l, r), (0., 0.))),
                0
            );
            assert_eq!(engine.underruns(), 0);
        }
    }

    #[test]
    fn clock_uses_rendered_source_frames_and_discards_stale_audio() {
        let (engine, mut out) = Engine::new(48000);
        engine.set_speed(23);
        assert_eq!(engine.speed(), MIN);
        engine.set_speed(400);
        assert_eq!(engine.speed(), MAX);
        let old = engine.begin(0, true);
        old.send(&[0.75; 100], NORMAL).unwrap();
        let current = engine.begin(3000, false);
        assert_eq!(old.send(&[1.0, 1.0], NORMAL), Err(Error::Cancelled));
        current.send(&[0.5; 960], DOUBLE).unwrap();
        current.send(&[0.; 960], HALF).unwrap();
        current.send(&[0., 0.], 0).unwrap();
        assert_eq!(out.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
        assert_eq!(engine.position_ms(), 3000);
        engine.set_playing(true);
        assert_eq!(
            out.render(480, |_, l, r| assert_eq!((l, r), (0.5, 0.5))),
            480
        );
        assert_eq!(engine.position_ms(), 3015);
        out.render(512, |_, _, _| {});
        assert!(engine.finished());
        assert_eq!(engine.position_ms(), 3022);
        assert_eq!(engine.underruns(), 0);
    }
}
