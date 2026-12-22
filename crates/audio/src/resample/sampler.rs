//! A streaming, variable-speed sinc resampler. All table generation,
//! filtering and history management run on the decoder worker.
use super::BLOCK;
use crate::{Error, MAX};
use rubato::{
    WindowFunction, calculate_cutoff,
    interpolation::interp_cubic_weights,
    sinc_interpolator::{AlignedBuf, AnyInterpolator, SincInterpolator, make_interpolator},
};

const TAPS: usize = 128;
const PHASES: u64 = 128;
const CACHE_SIZE: usize = 6;
const MAX_TABLE_ROWS: u64 = 512;

// Hold the transition band constant in *output* Hz. For example, a 96 kHz
// file at 2× sent to a 48 kHz sink needs four times as many input taps.
// Neighboring fractional positions are then four times closer relative
// to the output, so fewer rows keep the filter table roughly the same size.
fn taps(step: u64, unit: u64) -> usize {
    (TAPS as u64 * step.max(unit))
        .div_ceil(unit)
        .next_multiple_of(8) as usize
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

// A fixed speed visits the same fractional positions every few samples.
// Build just those rows when the cycle is short. For longer cycles use
// a bounded grid and interpolate between adjacent rows at runtime.
fn rows(step: u64, unit: u64, phase: u64) -> usize {
    let period = unit / gcd(unit, gcd(step, phase));
    let cutoff = step.max(unit);
    if period * cutoff <= MAX_TABLE_ROWS * unit {
        period as usize
    } else {
        (PHASES * unit).div_ceil(cutoff).max(2) as usize
    }
}

// Combine adjacent fractional positions once per table on the decoder
// worker. Both channels and all future blocks can reuse the same weights.
struct Kernel {
    offset: usize,
    weights: AlignedBuf<f32>,
}

struct Filter {
    sinc: AnyInterpolator<f32>,
    table: Vec<Kernel>,
}

impl Filter {
    fn new(step: u64, unit: u64, phases: usize) -> Self {
        let ratio = unit as f64 / step as f64;
        let points = taps(step, unit);
        let window = WindowFunction::Blackman2;
        let cutoff = calculate_cutoff(TAPS, window);
        // Four neighboring rows span at most two adjacent input frames.
        // 24 prototype rows per output interval, interpolated only once
        // during setup. This keeps rapid slider motion off the hot path.
        let count = (24 * unit).div_ceil(step).clamp(4, phases.max(4) as u64) as usize;
        let sinc = make_interpolator(points, ratio, Some(cutoff), count, window);
        let table = (0..phases)
            .map(|n| {
                // Rubato stores the exact integer position in its final row.
                let row = (n * count / phases) as isize;
                let fraction = (n * count % phases) as f32 / phases as f32;
                let neighbors = [-2, -1, 0, 1].map(|i| {
                    let phase = row + i;
                    (
                        1 + phase.div_euclid(count as isize),
                        phase.rem_euclid(count as isize),
                    )
                });
                let mut weights = AlignedBuf::zeroed(points + 1);
                let offset = sinc.make_combined_sinc(
                    &neighbors,
                    &interp_cubic_weights(fraction),
                    &mut weights,
                );
                // The fourth tap may spill one source frame into the
                // next window. Rubato stores that weight at points.
                debug_assert!((0..=1).contains(&offset));
                Kernel {
                    offset: offset as usize,
                    weights,
                }
            })
            .collect();
        Self { sinc, table }
    }

    fn sample(&self, wave: &[f32], base: usize, row: usize) -> f32 {
        let kernel = &self.table[row];
        let start = base + kernel.offset;
        let last = self.sinc.nbr_points();
        let wave = &wave[start..=start + last];
        self.sinc
            .get_sinc_dot_product(wave, 0, &kernel.weights[..last])
            + kernel.weights[last] * wave[last]
    }
}

#[derive(Default)]
struct Filters(Vec<(u64, Filter)>);

impl Filters {
    fn get(&mut self, step: u64, unit: u64, phase: u64) -> &Filter {
        let key = step.max(unit);
        let phases = rows(step, unit, phase);
        if let Some(index) = self
            .0
            .iter()
            .position(|(s, f)| *s == key && f.table.len() == phases)
        {
            self.0[..=index].rotate_right(1);
        } else {
            self.0.truncate(CACHE_SIZE - 1);
            self.0.insert(0, (key, Filter::new(key, unit, phases)));
        }
        &self.0[0].1
    }
}

/// Phase is in source frames times (output Hz * 100). Because the requested
/// rate is in hundredths, each output sample advances it by an exact integer.
/// A speed change replaces only that increment and the low-pass cutoff. It
/// never resets the history, inserts silence or rounds a partial sample away.
pub(super) struct Sampler {
    input_rate: u32,
    unit: u64,
    phase: u64,
    filters: Filters,
    // Retain enough samples on either side for any allowed speed.
    pub(super) span: usize,
    wave: [Vec<f32>; 2],
}

impl Sampler {
    pub(super) fn new(input_rate: u32, output_rate: u32) -> Result<Self, Error> {
        if !(8_000..=384_000).contains(&input_rate) {
            return Err(Error::Unsupported);
        }
        let unit = u64::from(output_rate) * 100;
        let span = taps(u64::from(input_rate) * u64::from(MAX), unit);
        Ok(Self {
            input_rate,
            unit,
            phase: span as u64 * unit,
            filters: Filters::default(),
            span,
            wave: std::array::from_fn(|_| vec![0.; span + BLOCK + span / 2 + 2]),
        })
    }

    /// Returns the original slice for exact pass-through, otherwise fills
    /// scratch. Call with full blocks except for the last one.
    pub(super) fn process<'a>(
        &mut self,
        data: &'a [f32],
        speed: u16,
        finish: bool,
        scratch: &mut Vec<f32>,
    ) -> Option<&'a [f32]> {
        let step = u64::from(self.input_rate) * u64::from(speed);
        let unit = self.unit;
        let span = self.span;
        let [left, right] = &mut self.wave;
        let (frames, tail) = data.as_chunks::<2>();
        debug_assert!(tail.is_empty());
        debug_assert!(frames.len() == BLOCK || (finish && frames.len() <= BLOCK));
        if step == unit && self.phase.is_multiple_of(unit) && span <= BLOCK {
            // A mod can leave an integral number of frames in the lookahead.
            // Release those unfiltered before resuming native pass-through.
            // A fractional phase still needs interpolation to stay aligned.
            let first = (self.phase / unit) as usize;
            debug_assert!(first <= span);
            if first < span {
                scratch.clear();
                for i in first..span {
                    scratch.extend_from_slice(&[left[i], right[i]]);
                }
                scratch.extend_from_slice(data);
                self.phase = span as u64 * unit;
            }
            if !finish {
                for (i, &[l, r]) in frames[BLOCK - span..].iter().enumerate() {
                    left[i] = l;
                    right[i] = r;
                }
            }
            return (first == span).then_some(data);
        }
        for (i, &[l, r]) in frames.iter().enumerate() {
            left[span + i] = l;
            right[span + i] = r;
        }
        let stop = span + frames.len();
        if finish {
            left[stop..stop + span / 2 + 1].fill(0.);
            right[stop..stop + span / 2 + 1].fill(0.);
        }
        let limit = (stop - if finish { 0 } else { span / 2 }) as u64 * unit;
        let filter = self.filters.get(step, unit, self.phase);
        let phases = filter.table.len();
        let half = filter.sinc.nbr_points() / 2;
        scratch.clear();
        while self.phase < limit {
            let base = (self.phase / unit) as usize - half;
            let scaled = self.phase % unit * phases as u64;
            let row = (scaled / unit) as usize;
            let rem = scaled % unit;
            let blend = rem as f32 / unit as f32;
            let sample = |wave: &[f32]| {
                let a = filter.sample(wave, base, row);
                if rem == 0 {
                    return a;
                }
                let b = if row + 1 == phases {
                    filter.sample(wave, base + 1, 0)
                } else {
                    filter.sample(wave, base, row + 1)
                };
                a + (b - a) * blend
            };
            scratch.push(sample(left));
            scratch.push(sample(right));
            self.phase += step;
        }
        if !finish {
            self.phase -= BLOCK as u64 * unit;
            left.copy_within(BLOCK..stop, 0);
            right.copy_within(BLOCK..stop, 0);
        }
        None
    }
}
