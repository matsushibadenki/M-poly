use std::{f32::consts::TAU, sync::OnceLock};

const SIZE: usize = 512;
const BANDS: usize = 9;
const FOLD_SHAPES: usize = 64;
const FOLD_HARMONICS: usize = 8;
const FOLD_QUARTER: usize = 2048;
type FoldQuarter = [f32; FOLD_QUARTER + 1];
type Cycle = [f32; SIZE + 1];

pub struct Tables {
    bands: Vec<[Cycle; 4]>,
    fold: [[f32; FOLD_HARMONICS]; FOLD_SHAPES + 1],
    full_fold: Option<&'static [FoldQuarter]>,
}
impl Tables {
    pub fn new(enable_fold_table: bool) -> Self {
        let mut bands = Vec::with_capacity(BANDS);
        for band in 0..BANDS {
            let mut frames = [[0.; SIZE + 1]; 4];
            for i in 0..SIZE {
                let phase = i as f32 * TAU / SIZE as f32;
                let max = 128 >> band;
                for (frame, table) in frames.iter_mut().enumerate() {
                    let mut sum = 0.;
                    for h in 1..=max {
                        let k = h as f32;
                        let weight = match frame {
                            0 => f32::from(h == 1),
                            1 => {
                                if h % 2 == 1 {
                                    0.86 / k.powf(1.2)
                                } else {
                                    0.
                                }
                            }
                            2 => ((k - 4.) * 0.74).cos().powi(4) * (0.72 / k.sqrt()),
                            _ => {
                                if h % 3 == 1 {
                                    0.79 / k.sqrt()
                                } else {
                                    0.
                                }
                            }
                        };
                        sum += (phase * k).sin() * weight;
                    }
                    table[i] = sum;
                }
            }
            for table in &mut frames {
                let peak = table.iter().fold(1.0_f32, |a, x| a.max(x.abs()));
                for value in table.iter_mut() {
                    *value /= peak;
                }
                table[SIZE] = table[0];
            }
            bands.push(frames);
        }
        let fold = std::array::from_fn(|shape| {
            let gain = 1. + 4. * shape as f64 / FOLD_SHAPES as f64;
            std::array::from_fn(|i| fold_coefficient(2 * i + 1, gain))
        });
        static FULL_FOLD: OnceLock<Vec<FoldQuarter>> = OnceLock::new();
        let full_fold =
            enable_fold_table.then(|| FULL_FOLD.get_or_init(|| build_full_fold(&fold)).as_slice());
        Self {
            bands,
            fold,
            full_fold,
        }
    }

    fn read(&self, phase: f32, step: f32, shape: f32) -> f32 {
        let band = ((step * 256.).log2().ceil() as usize).min(BANDS - 1);
        let position = phase * SIZE as f32;
        let index = (position as usize).min(SIZE - 1);
        let blend = position - index as f32;
        let scan = shape * 3.;
        let frame = (scan as usize).min(2);
        let read_frame = |table: &Cycle| table[index] + blend * (table[index + 1] - table[index]);
        let a = read_frame(&self.bands[band][frame]);
        a + (scan - frame as f32) * (read_frame(&self.bands[band][frame + 1]) - a)
    }

    fn wavefold(&self, phase: f32, step: f32, shape: f32, use_fold_table: bool) -> f32 {
        let (lower, blend) = fold_scan(shape);
        // The highest partial stays below the start of the Nyquist fade.
        if use_fold_table
            && step * (2 * FOLD_HARMONICS - 1) as f32 <= 0.45
            && let Some(table) = self.full_fold
        {
            return Self::read_full_fold(table, phase + 0.25 * step, lower, blend);
        }
        self.wavefold_partials(phase, step, lower, blend)
    }

    fn read_full_fold(table: &[FoldQuarter], phase: f32, lower: usize, blend: f32) -> f32 {
        // Odd sine harmonics mirror within a half-cycle and flip sign between half-cycles.
        let phase = phase - f32::from(phase >= 1.);
        let negative = phase >= 0.5;
        let half = phase - 0.5 * f32::from(negative);
        let position = (0.25 - (half - 0.25).abs()) * (4 * FOLD_QUARTER) as f32;
        let index = (position as usize).min(FOLD_QUARTER - 1);
        let fraction = position - index as f32;
        let sample = |row: &FoldQuarter| row[index] + fraction * (row[index + 1] - row[index]);
        let a = sample(&table[lower]);
        let b = sample(&table[lower + 1]);
        let value = a + blend * (b - a);
        if negative { -value } else { value }
    }

    fn wavefold_partials(&self, phase: f32, step: f32, lower: usize, blend: f32) -> f32 {
        // The old two-point average led the phase by a quarter of a sample.
        let fundamental = ((phase + 0.25 * step) * TAU).sin();
        let recurrence = 2. - 4. * fundamental * fundamental;
        let mut previous = -fundamental;
        let mut current = fundamental;
        let mut signal = 0.;
        for (i, (&a, &b)) in self.fold[lower]
            .iter()
            .zip(&self.fold[lower + 1])
            .enumerate()
        {
            let frequency = step * (2 * i + 1) as f32;
            if frequency >= 0.5 {
                break;
            }
            // Remove partials near Nyquist smoothly as notes bend or glide.
            let weight = ((0.5 - frequency) * 20.).min(1.);
            signal += (a + blend * (b - a)) * current * weight;
            (previous, current) = (current, recurrence * current - previous);
        }
        signal
    }
}

fn fold_scan(shape: f32) -> (usize, f32) {
    let scan = shape * FOLD_SHAPES as f32;
    let lower = (scan as usize).min(FOLD_SHAPES - 1);
    (lower, scan - lower as f32)
}

fn build_full_fold(fold: &[[f32; FOLD_HARMONICS]; FOLD_SHAPES + 1]) -> Vec<FoldQuarter> {
    let basis: Vec<[f64; FOLD_HARMONICS]> = (0..=FOLD_QUARTER)
        .map(|i| {
            let phase = std::f64::consts::FRAC_PI_2 * i as f64 / FOLD_QUARTER as f64;
            std::array::from_fn(|h| ((2 * h + 1) as f64 * phase).sin())
        })
        .collect();
    fold.iter()
        .map(|partials| {
            std::array::from_fn(|i| {
                partials
                    .iter()
                    .zip(&basis[i])
                    .map(|(&a, &b)| f64::from(a) * b)
                    .sum::<f64>() as f32
            })
        })
        .collect()
}

// Odd sine partials of sin(gain * sin(phase)): 2 * J_order(gain).
// This converges quickly for gain 1..5 and is evaluated only at engine startup.
fn fold_coefficient(order: usize, gain: f64) -> f32 {
    let half_gain = gain * 0.5;
    let mut term = (1..=order).fold(1., |term, n| term * half_gain / n as f64);
    let mut sum = term;
    for n in 1..=16 {
        term *= -(half_gain * half_gain) / (n * (n + order)) as f64;
        sum += term;
    }
    (2. * sum) as f32
}

fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.
    } else if t > 1. - dt {
        let x = (t - 1.) / dt;
        x * x + x + x + 1.
    } else {
        0.
    }
}

pub fn wrap_time(phase: f32, step: f32) -> Option<f32> {
    (phase + step >= 1.).then(|| ((1. - phase) / step).clamp(0., 1.))
}

pub struct Wave<'a> {
    pub kind: u8,
    pub step: f32,
    pub shape: f32,
    pub tables: &'a Tables,
    pub use_fold_table: bool,
}

impl Wave<'_> {
    fn width(&self) -> f32 {
        0.09 + 0.82 * self.shape
    }

    fn raw(&self, phase: f32) -> f32 {
        let saw = || 2. * phase - 1.;
        let pulse = || {
            let width = self.width();
            (if phase < width { 1. } else { -1. }) - (2. * width - 1.)
        };
        match self.kind {
            0 => saw(),
            1 => pulse(),
            2 => 1. - 4. * (phase - 0.5).abs(),
            3 => (phase * TAU).sin(),
            4 => self.tables.read(phase, self.step, self.shape),
            5 => self
                .tables
                .wavefold(phase, self.step, self.shape, self.use_fold_table),
            _ => 0.58 * saw() + 0.42 * pulse(),
        }
    }

    pub fn sample(&self, phase: f32) -> f32 {
        let raw = self.raw(phase);
        let pulse =
            || blep(phase, self.step) - blep((phase - self.width()).rem_euclid(1.), self.step);
        raw + match self.kind {
            0 => -blep(phase, self.step),
            1 => pulse(),
            6 => -0.58 * blep(phase, self.step) + 0.42 * pulse(),
            _ => 0.,
        }
    }

    pub fn sync(
        &self,
        phase: f32,
        modulation: f32,
        reset: Option<f32>,
        carry: &mut f32,
    ) -> (f32, f32) {
        // Approximate the phase offset as constant over this sample interval.
        let p = if modulation == 0. {
            phase
        } else {
            (phase + modulation).rem_euclid(1.)
        };
        let mut correction = Correction {
            current: *carry,
            next: 0.,
        };
        let next = if let Some(time) = reset {
            let before = p + time * self.step;
            let after = modulation.rem_euclid(1.);
            // At a coincident edge, take the left limit and count just the net jump.
            self.edges(p, before.next_down(), 0., &mut correction);
            let left = before.next_down().rem_euclid(1.);
            correction.step(time, self.raw(after) - self.raw(left));
            if self.kind == 2 || self.kind == 3 {
                let slope = |p: f32| {
                    if self.kind == 2 {
                        if p < 0.5 { 4. } else { -4. }
                    } else {
                        TAU * (p * TAU).cos()
                    }
                };
                correction.slope(time, self.step * (slope(after) - slope(left)));
            }
            let rest = self.step * (1. - time);
            self.edges(after, after + rest, time, &mut correction);
            rest
        } else {
            self.edges(p, p + self.step, 0., &mut correction);
            (phase + self.step).fract()
        };
        *carry = correction.next;
        (self.raw(p) + correction.current, next)
    }

    fn edges(&self, start: f32, end: f32, time: f32, correction: &mut Correction) {
        let (wrap, fall) = match self.kind {
            0 => (-2., 0.),
            1 => (2., -2.),
            6 => (2. * (0.42 - 0.58), -2. * 0.42),
            _ => return,
        };
        if end >= 1. {
            correction.step(time + (1. - start) / self.step, wrap);
        }
        if fall != 0. {
            let width = self.width();
            let edge = if start < width { width } else { width + 1. };
            if end >= edge {
                correction.step(time + (edge - start) / self.step, fall);
            }
        }
    }
}

struct Correction {
    current: f32,
    next: f32,
}

impl Correction {
    fn step(&mut self, time: f32, height: f32) {
        let time = time.clamp(0., 1.);
        self.current += 0.5 * height * (1. - time).powi(2);
        self.next -= 0.5 * height * time.powi(2);
    }

    fn slope(&mut self, time: f32, change: f32) {
        self.current += change * (1. - time).powi(3) / 6.;
        self.next += change * time.powi(3) / 6.;
    }
}

pub fn lfo(wave: u8, phase: f32, held: f32) -> f32 {
    match wave {
        1 => 1. - 4. * (phase - 0.5).abs(),
        2 => {
            if phase < 0.5 {
                1.
            } else {
                -1.
            }
        }
        3 => held,
        _ => (phase * TAU).sin(),
    }
}

pub fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    ((*state >> 8) as f32 / 8_388_608.) - 1.
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU as TAU64;

    const RATE: usize = 48_000;
    const FRAMES: usize = RATE / 10;

    fn bin_energy(samples: &[f32], frequency: usize) -> f64 {
        let angle = TAU64 * frequency as f64 / RATE as f64;
        let [real, imag] =
            samples
                .iter()
                .enumerate()
                .fold([0., 0.], |[real, imag], (i, sample)| {
                    let (sin, cos) = (angle * i as f64).sin_cos();
                    [
                        real + f64::from(*sample) * cos,
                        imag + f64::from(*sample) * sin,
                    ]
                });
        let scale = if frequency == 0 || frequency == RATE / 2 {
            1.
        } else {
            2.
        };
        scale * (real * real + imag * imag) / samples.len() as f64
    }

    #[test]
    fn wavefold_table_matches_full_partial_sum_and_joins_fade_without_a_jump() {
        let tables = Tables::new(true);
        let edge = 0.45 / (2 * FOLD_HARMONICS - 1) as f32;
        for shape in [0., 0.13, 0.55, 0.94, 1.] {
            let (lower, blend) = fold_scan(shape);
            for step in [0.000_1, 0.008, edge.next_down(), edge.next_up(), 0.15] {
                for i in 0..=4096 {
                    let phase = i as f32 / 4096.;
                    let old = tables.wavefold_partials(phase, step, lower, blend);
                    let new = tables.wavefold(phase, step, shape, true);
                    assert!(
                        (old - new).abs() < 4e-6,
                        "shape {shape}, phase {phase}, step {step}: {old} vs {new}"
                    );
                }
            }
        }
    }

    #[test]
    fn sync_preserves_phase_advance_after_a_fractional_master_reset() {
        let tables = Tables::new(true);
        let wave = Wave {
            kind: 0,
            step: 0.25,
            shape: 0.5,
            tables: &tables,
            use_fold_table: true,
        };
        let time = wrap_time(0.9375, 0.25);
        assert_eq!(time, Some(0.25));
        let mut carry = 0.;
        let (value, next) = wave.sync(0.375, 0., time, &mut carry);
        assert_eq!(next, 0.1875);
        assert!((value - (-0.25 - 0.4375 * 0.5625)).abs() < 1e-6);
        assert!((carry - 0.4375 * 0.0625).abs() < 1e-6);
    }

    #[test]
    fn sync_follows_free_running_blep_when_no_reset_occurs() {
        let tables = Tables::new(true);
        for kind in [0, 1, 6] {
            let wave = Wave {
                kind,
                step: 0.125,
                shape: 0.5,
                tables: &tables,
                use_fold_table: true,
            };
            let mut phase = 0.25;
            let mut carry = 0.;
            for _ in 0..64 {
                let (corrected, next) = wave.sync(phase, 0., None, &mut carry);
                assert!(
                    (corrected - wave.sample(phase)).abs() < 1e-6,
                    "wave {kind}, phase {phase}"
                );
                phase = next;
            }
        }
    }

    #[test]
    fn hard_sync_reduces_nonharmonic_energy_at_high_pitch() {
        let tables = Tables::new(true);
        let master = 2_900;
        let wave = Wave {
            kind: 0,
            step: 7_100. / RATE as f32,
            shape: 0.5,
            tables: &tables,
            use_fold_table: true,
        };
        let mut phase = 0.;
        let mut legacy_phase = 0.;
        let mut carry = 0.;
        let mut legacy = Vec::with_capacity(FRAMES);
        let mut corrected = Vec::with_capacity(FRAMES);
        for i in 0..2 * FRAMES {
            let remainder = i * master % RATE;
            let master_step = master as f32 / RATE as f32;
            let reset = wrap_time(remainder as f32 / RATE as f32, master_step);
            let (value, next) = wave.sync(phase, 0., reset, &mut carry);
            if i >= FRAMES {
                corrected.push(value);
                legacy.push(wave.sample(legacy_phase));
            }
            phase = next;
            legacy_phase = if reset.is_some() {
                0.
            } else {
                (legacy_phase + wave.step).fract()
            };
        }
        let noise = |samples: &[f32]| {
            let total = samples.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
            let harmonic = (0..=RATE / 2)
                .step_by(master)
                .map(|f| bin_energy(samples, f))
                .sum::<f64>();
            (total - harmonic) / total
        };
        let ratio = noise(&corrected) / noise(&legacy);
        assert!(ratio < 0.4, "remaining nonharmonic energy: {ratio}");
    }

    #[test]
    fn wavefold_keeps_low_pitch_timbre_and_rejects_a_folded_partial() {
        let tables = Tables::new(true);
        let shape = 1.;
        let legacy = |phase: f32, step| {
            let fold = |p: f32| ((p * TAU).sin() * 5.).sin();
            0.5 * (fold(phase) + fold(phase + 0.5 * step))
        };
        let low_step = 100. / RATE as f32;
        for i in 0..512 {
            let phase = i as f32 / 512.;
            assert!(
                (tables.wavefold(phase, low_step, shape, true) - legacy(phase, low_step)).abs()
                    < 0.002
            );
        }
        let frequency = 7_000;
        let step = frequency as f32 / RATE as f32;
        let mut old = Vec::with_capacity(FRAMES);
        let mut new = Vec::with_capacity(FRAMES);
        for i in 0..FRAMES {
            let phase = (i * frequency % RATE) as f32 / RATE as f32;
            old.push(legacy(phase, step));
            new.push(tables.wavefold(phase, step, shape, true));
        }
        let folded = 13_000; // The fifth harmonic at 35 kHz folds to 13 kHz.
        assert!(bin_energy(&new, folded) < bin_energy(&old, folded) * 0.001);
        assert!(bin_energy(&new, 3 * frequency) > 10.);
    }
}
