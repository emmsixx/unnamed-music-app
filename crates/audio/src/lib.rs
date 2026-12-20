//! Stereo playback. The producer runs on a decoder thread. The only code on
//! the device thread is Output::render and the host's sample-format conversion.
mod decoder;
mod resample;

use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const HALF: u16 = 75;
pub const NORMAL: u16 = 100;
pub const DOUBLE: u16 = 150;
pub const MIN: u16 = 50;
pub const MAX: u16 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("This track's audio format is unsupported.")]
    Unsupported,
    #[error("The audio stream ended unexpectedly. Try playing it again.")]
    Stream,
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
    start_ms: AtomicU32,
    rendered: AtomicU64,
    finished: AtomicU32,
    audible: AtomicU32,
    underruns: AtomicU32,
    sample_rate: u32,
}

/// Controllers are owned by the application actor. Clones share the same sink.
#[derive(Clone)]
pub struct Engine {
    clock: Arc<Clock>,
    producer: Arc<Mutex<Producer<Frame>>>,
}

/// Unique owner of the read side. Never shared between simultaneous callbacks.
pub struct Output {
    clock: Arc<Clock>,
    consumer: Consumer<Frame>,
    generation: u32,
    source_ticks: u64,
    starved: bool,
}

/// A writer is invalidated by the next track, seek or stop. Stale HTTP reads
/// can finish in the background without feeding the new track.
pub struct Voice {
    engine: Engine,
    generation: u32,
}

impl Engine {
    pub fn new(sample_rate: u32) -> (Self, Output) {
        assert!((8_000..=384_000).contains(&sample_rate));
        // A locked iPhone can request an entire 4096-frame hardware slice.
        // Keep room for it plus a decoder block, including at 44.1 kHz.
        let capacity = (sample_rate / 20).max(4096 + 512);
        let (producer, consumer) = RingBuffer::new(capacity as usize);
        let clock = Arc::new(Clock {
            generation: AtomicU32::new(1),
            playing: AtomicBool::new(false),
            speed: AtomicU16::new(NORMAL),
            volume: AtomicU8::new(100),
            start_ms: AtomicU32::new(0),
            rendered: AtomicU64::new(0),
            finished: AtomicU32::new(0),
            audible: AtomicU32::new(0),
            underruns: AtomicU32::new(0),
            sample_rate,
        });
        (
            Self {
                clock: clock.clone(),
                producer: Arc::new(Mutex::new(producer)),
            },
            Output {
                clock,
                consumer,
                generation: 0,
                source_ticks: 0,
                starved: true,
            },
        )
    }

    pub fn begin(&self, position_ms: u32, playing: bool) -> Voice {
        self.set_playing(false);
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
        self.clock.playing.store(playing, Release);
    }
    pub fn set_speed(&self, rate: u16) {
        self.clock.speed.store(rate.clamp(MIN, MAX), Relaxed);
    }
    pub fn speed(&self) -> u16 {
        self.clock.speed.load(Relaxed)
    }
    pub fn set_volume(&self, percent: u8) {
        self.clock.volume.store(percent.min(100), Relaxed);
    }
    fn gain(&self) -> f32 {
        let fraction = f32::from(self.clock.volume.load(Relaxed)) / 100.;
        fraction * fraction
    }
    pub fn finished(&self) -> bool {
        self.clock.finished.load(Acquire) == self.clock.generation.load(Acquire)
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
            .unwrap_or_else(|| self.clock.start_ms.load(Relaxed))
    }

    /// The requested position is visible immediately. Only the device's
    /// first rendered frames can confirm the current generation has started.
    pub fn rendered_position_ms(&self) -> Option<u32> {
        let stamp = self.clock.rendered.load(Acquire);
        ((stamp >> 32) as u32 == self.clock.generation.load(Acquire)).then_some(stamp as u32)
    }
}

impl Output {
    /// Returns frames of real audio. Always writes the entire requested region,
    /// including silence on pause, seek, end-of-stream and network starvation.
    pub fn render(&mut self, frames: usize, mut write: impl FnMut(usize, f32, f32)) -> usize {
        let mut n = 0;
        let clock = &self.clock;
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
            let muted = clock.volume.load(Relaxed) == 0;
            let available = self.consumer.slots();
            let period = frames.min(self.consumer.buffer().capacity());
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
                let end = second
                    .last()
                    .or_else(|| first.last())
                    .is_some_and(|f| f.speed == 0);
                let mut consumed = stale;
                // A seek or rebuffer can land between decoder blocks. Wait for
                // one full period, but always play a short tail up to its marker.
                if !self.starved || available - stale >= period || end {
                    for frame in data.skip(stale).take(frames) {
                        consumed += 1;
                        if frame.speed == 0 {
                            clock.finished.store(generation, Release);
                            break;
                        }
                        let [left, right] = if muted { [0.; 2] } else { frame.samples };
                        write(n, left, right);
                        n += 1;
                        self.source_ticks += u64::from(frame.speed);
                    }
                }
                chunk.commit(consumed);
            }
            if n > 0 {
                let elapsed_ms = self.source_ticks * 10 / u64::from(clock.sample_rate);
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
            if n < frames && !self.starved && clock.finished.load(Relaxed) != generation {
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

    fn send(&self, mut samples: &[f32], speed: u16) -> Result<(), Error> {
        while !samples.is_empty() {
            if !self.active() {
                return Err(Error::Cancelled);
            }
            let mut producer = self
                .engine
                .producer
                .lock()
                .map_err(|_| Error::Disconnected)?;
            // Serialize generations at the producer boundary. Stale frames
            // may precede a new voice but can never interleave with it.
            if !self.active() {
                return Err(Error::Cancelled);
            }
            if producer.is_abandoned() {
                return Err(Error::Disconnected);
            }
            let slots = producer.slots().min(samples.len() / 2);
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
            drop(producer);
            samples = &samples[2 * slots..];
            if !samples.is_empty() {
                let delay = if self.engine.clock.playing.load(Relaxed) {
                    2
                } else {
                    25
                };
                std::thread::sleep(Duration::from_millis(delay));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(out.render(128, |_, _, _| {}), 128);
        assert!(!engine.buffering());
        assert!(engine.position_ms() > played);
    }

    #[test]
    fn seek_waits_for_a_full_period_but_plays_a_short_final_block() {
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
        assert_eq!(
            output.render(480, |_, l, r| assert_eq!((l, r), (0.25, 0.25))),
            480
        );
        assert_eq!(engine.position_ms(), 30_020);
        assert_eq!(engine.rendered_position_ms(), Some(30_020));
        current.send(&[0.5; 96], NORMAL).unwrap();
        current.send(&[0., 0.], 0).unwrap();
        assert_eq!(output.render(480, |_, _, _| {}), 48);
        assert!(engine.finished());
        assert_eq!(engine.position_ms(), 30_021);
        assert_eq!(engine.underruns(), 0);

        let short = engine.begin(0, true);
        short.send(&[0.5; 96], NORMAL).unwrap();
        short.send(&[0., 0.], 0).unwrap();
        assert_eq!(output.render(480, |_, _, _| {}), 48);
        assert!(engine.finished());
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
        assert_eq!(out.render(480, |_, l, r| assert_eq!((l, r), (0., 0.))), 0);
        assert_eq!(engine.position_ms(), 3000);
        engine.set_playing(true);
        assert_eq!(
            out.render(480, |_, l, r| assert_eq!((l, r), (0.5, 0.5))),
            480
        );
        assert_eq!(engine.position_ms(), 3015);
        current.send(&[0.; 960], HALF).unwrap();
        current.send(&[0., 0.], 0).unwrap();
        out.render(512, |_, _, _| {});
        assert!(engine.finished());
        assert_eq!(engine.position_ms(), 3022);
        assert_eq!(engine.underruns(), 0);
    }
}
