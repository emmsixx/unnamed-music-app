use crate::{Error, Voice};
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction, audioadapter_buffers::direct::InterleavedSlice,
};

const BLOCK: usize = 512;

/// One fixed-ratio segment at a time. Each rate gets its own anti-alias filter.
/// Rubato's set_resample_ratio alone leaves the old cutoff in place.
struct Segment {
    filter: Option<Async<f32>>,
    scratch: Vec<f32>,
    ratio: f64,
    delay: usize,
    input: u64,
    output: u64,
    speed: u16,
}

impl Segment {
    fn new(input_rate: u32, output_rate: u32, speed: u16) -> Result<Self, Error> {
        if !(8000..=384_000).contains(&input_rate) {
            return Err(Error::Unsupported);
        }
        let ratio = f64::from(output_rate) * 100.0 / (f64::from(input_rate) * f64::from(speed));
        let filter = if ratio == 1.0 {
            None
        } else {
            let params = SincInterpolationParameters::new(128, WindowFunction::Blackman2)
                .oversampling_factor(128)
                .interpolation(SincInterpolationType::Linear);
            Some(
                Async::<f32>::new_sinc(ratio, 1.0, &params, BLOCK, 2, FixedAsync::Input)
                    .map_err(|_| Error::Resample)?,
            )
        };
        let delay = filter.as_ref().map_or(0, Resampler::output_delay);
        let capacity = filter.as_ref().map_or(0, Resampler::output_frames_max);
        Ok(Self {
            filter,
            scratch: vec![0.; capacity * 2],
            ratio,
            speed,
            delay,
            input: 0,
            output: 0,
        })
    }

    fn process(&mut self, data: &[f32], dest: &mut Vec<f32>) -> Result<(), Error> {
        let Some(filter) = self.filter.as_mut() else {
            dest.extend_from_slice(data);
            return Ok(());
        };
        let frames = data.len() / 2;
        self.input += frames as u64;
        let expected = (self.input as f64 * self.ratio).round() as u64;
        let adapter = InterleavedSlice::new(data, 2, frames).map_err(|_| Error::Resample)?;
        let capacity = self.scratch.len() / 2;
        let mut out = InterleavedSlice::new_mut(&mut self.scratch, 2, capacity)
            .map_err(|_| Error::Resample)?;
        let indexing = Indexing {
            partial_len: Some(frames),
            ..Indexing::default()
        };
        let (_, written) = filter
            .process_into_buffer(&adapter, &mut out, Some(&indexing))
            .map_err(|_| Error::Resample)?;
        let skip = self.delay.min(written);
        self.delay -= skip;
        let take = (written - skip).min((expected - self.output) as usize);
        self.output += take as u64;
        dest.extend_from_slice(&self.scratch[skip * 2..(skip + take) * 2]);
        Ok(())
    }
}

pub(super) struct Converter<'a> {
    voice: &'a Voice,
    input_rate: u32,
    segment: Segment,
    pending: Vec<f32>,
    converted: Vec<f32>,
    fade_in: bool,
    gain: f32,
}

impl<'a> Converter<'a> {
    pub fn new(voice: &'a Voice, input_rate: u32) -> Result<Self, Error> {
        let segment = Segment::new(
            input_rate,
            voice.engine.clock.sample_rate,
            voice.engine.speed(),
        )?;
        Ok(Self {
            voice,
            input_rate,
            segment,
            pending: Vec::with_capacity(BLOCK * 2),
            converted: Vec::with_capacity(BLOCK * 6),
            fade_in: true,
            gain: voice.engine.gain(),
        })
    }

    pub fn push(&mut self, mut samples: &[f32]) -> Result<(), Error> {
        while !samples.is_empty() {
            let count = (BLOCK * 2 - self.pending.len()).min(samples.len());
            self.pending.extend_from_slice(&samples[..count]);
            samples = &samples[count..];
            if self.pending.len() == BLOCK * 2 {
                self.process(false)?;
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), Error> {
        self.process(true)?;
        self.voice.send(&[0., 0.], 0)
    }

    fn process(&mut self, finish: bool) -> Result<(), Error> {
        let rate = self.voice.engine.clock.sample_rate;
        let speed = self.voice.engine.speed();
        let switching = speed != self.segment.speed;
        self.converted.clear();
        if !self.pending.is_empty() {
            self.segment.process(&self.pending, &mut self.converted)?;
            self.pending.clear();
        }
        if finish || switching {
            self.segment.process(&[], &mut self.converted)?;
        }
        // A short fade at each edge of a change avoids discontinuities without
        // restarting the decoder or changing the length of the source.
        let fade = (rate as usize / 500).min(self.converted.len() / 4);
        for i in 0..fade {
            let gain = i as f32 / fade as f32;
            let last = self.converted.len() - (i + 1) * 2;
            for ch in 0..2 {
                if self.fade_in {
                    self.converted[i * 2 + ch] *= gain;
                }
                if switching || finish {
                    self.converted[last + ch] *= gain;
                }
            }
        }
        // Scale on the decoder worker after resampling. A short ramp keeps
        // adjacent blocks continuous as the listener drags the volume slider.
        let target = self.voice.engine.gain();
        if (self.gain != 1. || target != 1.) && !self.converted.is_empty() {
            let ramp = if self.gain == target {
                0
            } else {
                (rate as usize / 200).min(self.converted.len() / 2)
            };
            let (transition, steady) = self.converted.split_at_mut(ramp * 2);
            for (i, frame) in transition.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let t = (i + 1) as f32 / ramp as f32;
                let scale = self.gain + (target - self.gain) * t;
                frame[0] *= scale;
                frame[1] *= scale;
            }
            for sample in steady {
                *sample *= target;
            }
            self.gain = target;
        }
        self.voice.send(&self.converted, self.segment.speed)?;
        self.fade_in = switching;
        if switching && !finish {
            self.segment = Segment::new(self.input_rate, rate, speed)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_ramps_both_channels_on_the_decoder_before_output() {
        let (engine, mut output) = crate::Engine::new(48_000);
        let voice = engine.begin(0, true);
        let mut converter = Converter::new(&voice, 48_000).unwrap();
        let block: Vec<_> = (0..BLOCK).flat_map(|_| [0.8, -0.4]).collect();
        converter.push(&block).unwrap();
        engine.set_volume(50);
        converter.push(&block).unwrap();
        let mut previous = 0.8;
        assert_eq!(
            output.render(BLOCK * 2, |i, l, r| {
                if i >= BLOCK {
                    assert!(l <= previous && previous - l < 0.003);
                    assert_eq!(l, -2. * r);
                    previous = l;
                }
            }),
            BLOCK * 2
        );
        assert!((previous - 0.2).abs() < 0.0001);
    }

    fn tone(speed: u16, hz: f32, input_rate: u32, output_rate: u32) -> Vec<f32> {
        let mut segment = Segment::new(input_rate, output_rate, speed).unwrap();
        let mut samples = Vec::new();
        let source: Vec<_> = (0..input_rate)
            .flat_map(|i| {
                let s = (i as f32 * std::f32::consts::TAU * hz / input_rate as f32).sin();
                [s, s]
            })
            .collect();
        for chunk in source.chunks(BLOCK * 2) {
            segment.process(chunk, &mut samples).unwrap();
        }
        segment.process(&[], &mut samples).unwrap();
        samples.into_iter().step_by(2).collect()
    }

    #[test]
    fn pitch_and_duration_follow_speed_at_all_presets_and_between() {
        for speed in [50, 75, 99, 100, 101, 137, 150, 200] {
            for input in [44_100, 48_000] {
                let samples = tone(speed, 440., input, 48_000);
                let expected = (4_800_000.0 / f64::from(speed)).round() as usize;
                assert!(
                    expected.abs_diff(samples.len()) <= 1,
                    "{input} Hz speed={speed} expected {expected}, got {}",
                    samples.len()
                );
                let crossings = samples
                    .windows(2)
                    .filter(|w| w[0] <= 0. && w[1] > 0.)
                    .count();
                let hz = crossings as f32 * 48000.0 / samples.len() as f32;
                assert!(
                    (hz - 4.4 * speed as f32).abs() < 2.1,
                    "speed={speed} measured {hz}"
                );
            }
        }
    }

    #[test]
    fn double_speed_rejects_out_of_band_energy() {
        let out = tone(200, 16000., 48000, 48000);
        let peak = out[100..out.len() - 100]
            .iter()
            .map(|x| x.abs())
            .fold(0.0, f32::max);
        assert!(peak < 0.02, "aliased peak {peak}");
    }
}
