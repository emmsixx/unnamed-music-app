mod sampler;
#[cfg(test)]
mod tests;

use crate::{Error, Voice};
use sampler::Sampler;

const BLOCK: usize = 512;

pub(super) struct Converter<'a> {
    voice: &'a Voice,
    output_rate: u32,
    sampler: Sampler,
    pending: Vec<f32>,
    converted: Vec<f32>,
    fade_in: bool,
    gain: f32,
}

impl<'a> Converter<'a> {
    pub fn new(voice: &'a Voice, input_rate: u32) -> Result<Self, Error> {
        let output_rate = voice.output_rate()?;
        let sampler = Sampler::new(input_rate, output_rate)?;
        Ok(Self {
            voice,
            output_rate,
            sampler,
            pending: Vec::with_capacity(BLOCK * 2),
            converted: Vec::with_capacity(BLOCK * 6),
            fade_in: true,
            gain: voice.engine.gain(),
        })
    }

    pub fn push(&mut self, mut samples: &[f32]) -> Result<(), Error> {
        // Only a block straddling decoder packets needs to be assembled.
        // Most decoders yield several complete blocks per packet.
        if !self.pending.is_empty() {
            let count = (BLOCK * 2 - self.pending.len()).min(samples.len());
            self.pending.extend_from_slice(&samples[..count]);
            samples = &samples[count..];
            if self.pending.len() == BLOCK * 2 {
                let mut block = std::mem::take(&mut self.pending);
                self.process(&block, false)?;
                block.clear();
                self.pending = block;
            }
        }
        let (blocks, remainder) = samples.as_chunks::<{ BLOCK * 2 }>();
        for block in blocks {
            self.process(block, false)?;
        }
        self.pending.extend_from_slice(remainder);
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), Error> {
        let tail = std::mem::take(&mut self.pending);
        self.process(&tail, true)?;
        self.voice.send(&[0., 0.], 0)
    }

    fn process(&mut self, data: &[f32], finish: bool) -> Result<(), Error> {
        let rate = self.output_rate;
        let speed = self.voice.engine.speed();
        let target = self.voice.engine.gain();
        let fading = self.fade_in || finish;
        if let Some(native) = self
            .sampler
            .process(data, speed, finish, &mut self.converted)
        {
            if !fading && self.gain == 1. && target == 1. {
                return self.voice.send(native, speed);
            }
            self.converted.clear();
            self.converted.extend_from_slice(native);
        }
        if self.converted.is_empty() {
            return Ok(());
        }
        if fading {
            let fade = (rate as usize / 500).min(self.converted.len() / 4);
            for i in 0..fade {
                let gain = i as f32 / fade as f32;
                let last = self.converted.len() - (i + 1) * 2;
                for ch in 0..2 {
                    if self.fade_in {
                        self.converted[i * 2 + ch] *= gain;
                    }
                    if finish {
                        self.converted[last + ch] *= gain;
                    }
                }
            }
        }
        // Scale on the decoder worker after resampling. A short ramp keeps
        // adjacent blocks continuous as the listener drags the volume slider.
        if self.gain != 1. || target != 1. {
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
        self.fade_in = false;
        self.voice.send(&self.converted, speed)
    }
}
