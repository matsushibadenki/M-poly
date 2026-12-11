//! Four nonlinear trapezoidal stages with an implicit global feedback loop.
//! The previous model was adapted from Raspberry-Pi-synth's ProphetCore ladder.

use super::CONTROL;

pub const RESAMPLER_DELAY: usize = 8;
const TAP_STEP: f32 = 1. / 64.;
const RESIDUAL_TOLERANCE: f32 = 5e-7;

#[derive(Default)]
pub struct Ladder {
    memory: [f32; 4],
    nodes: [f32; 4],
    input: [f32; 8],
    even: [f32; 5],
    odd: [f32; 8],
    parameters: [f32; 2],
    target: [f32; 2],
    increment: [f32; 2],
    remaining: usize,
    oversampled: bool,
    tap_mix: f32,
    target_tap: f32,
}

impl Ladder {
    pub fn oversamples(rate: f32) -> bool {
        // High-rate hosts already put Nyquist well above the modeled cutoff range.
        rate < 176_400.
    }

    pub fn configure(
        &mut self,
        base_coefficient: f32,
        resonance: f32,
        immediate: bool,
        oversampled: bool,
    ) {
        let coefficient = if oversampled {
            // tan(w / 2) from tan(w) rewarps the same pole at twice the sample rate.
            base_coefficient / (1. + (1. + base_coefficient * base_coefficient).sqrt())
        } else {
            base_coefficient
        };
        self.oversampled = oversampled;
        let feedback = resonance * (5.5 - 1.25 * resonance);
        let target = [coefficient, feedback];
        if immediate || self.parameters[0] == 0. {
            self.parameters = target;
            self.remaining = 0;
        } else if target != self.target {
            self.increment =
                std::array::from_fn(|i| (target[i] - self.parameters[i]) / CONTROL as f32);
            self.remaining = CONTROL;
        }
        self.target = target;
    }

    pub fn set_slope(&mut self, twelve_db: bool, immediate: bool) {
        self.target_tap = if twelve_db { 1. } else { 0. };
        if immediate {
            self.tap_mix = self.target_tap;
        }
    }

    fn parameters_for_sample(&mut self) -> [f32; 3] {
        if self.remaining > 0 {
            self.remaining -= 1;
            for (parameter, increment) in self.parameters.iter_mut().zip(self.increment) {
                *parameter += increment;
            }
            if self.remaining == 0 {
                self.parameters = self.target;
            }
        }

        let [g, feedback] = self.parameters;
        // Crossfade the taps at the host rate while keeping the ladder's feedback alive.
        if self.tap_mix != self.target_tap {
            self.tap_mix += (self.target_tap - self.tap_mix).clamp(-TAP_STEP, TAP_STEP);
        }
        [g, feedback, self.tap_mix]
    }

    pub fn process(&mut self, input: f32) -> f32 {
        let [g, feedback, tap_mix] = self.parameters_for_sample();
        let input = input * 1.1;
        if !self.oversampled {
            return self.step(input, g, feedback, tap_mix);
        }
        push(&mut self.input, input);
        let first = self.step(self.input[4], g, feedback, tap_mix);
        let second = self.step(2. * halfband(&self.input), g, feedback, tap_mix);
        push(&mut self.even, first);
        // Decimate on the even phase. Its odd-tap history ends on the previous frame.
        let output = 0.5 * self.even[4] + halfband(&self.odd);
        push(&mut self.odd, second);
        output
    }

    #[inline]
    fn step(&mut self, input: f32, g: f32, feedback: f32, tap_mix: f32) -> f32 {
        // The trapezoidal memory is the last output plus a half-step of slope.
        // Extrapolate one full step before solving the nonlinear residuals.
        let mut y: [f32; 4] = std::array::from_fn(|i| 2. * self.memory[i] - self.nodes[i]);
        for _ in 0..3 {
            let (u, su) = saturate(input - feedback * y[3]);
            let (v0, s0) = saturate(y[0]);
            let (v1, s1) = saturate(y[1]);
            let (v2, s2) = saturate(y[2]);
            let (v3, s3) = saturate(y[3]);
            let error = [
                self.memory[0] + g * (u - v0) - y[0],
                self.memory[1] + g * (v0 - v1) - y[1],
                self.memory[2] + g * (v1 - v2) - y[2],
                self.memory[3] + g * (v2 - v3) - y[3],
            ];
            let [d0, d1, d2, d3] = [g * s0, g * s1, g * s2, g * s3];

            // The last three Newton rows are bidiagonal. Eliminate them into
            // delta3 = offset3 + gain3 * delta0, then solve the first row's feedback term.
            let inv1 = 1. / (1. + d1);
            let inv2 = 1. / (1. + d2);
            let inv3 = 1. / (1. + d3);
            let gain1 = d0 * inv1;
            let gain2 = d1 * inv2;
            let gain3 = d2 * inv3;
            let offset1 = error[1] * inv1;
            let offset2 = error[2] * inv2 + gain2 * offset1;
            let offset3 = error[3] * inv3 + gain3 * offset2;
            let loop_slope = (g * feedback) * su;
            let delta0 =
                (error[0] - loop_slope * offset3) / (1. + d0 + loop_slope * gain1 * gain2 * gain3);
            let delta1 = offset1 + gain1 * delta0;
            let delta2 = error[2] * inv2 + gain2 * delta1;
            let delta3 = error[3] * inv3 + gain3 * delta2;
            y = [y[0] + delta0, y[1] + delta1, y[2] + delta2, y[3] + delta3];
            // A curvature bound of 1 limits each nonlinear remainder to
            // half the square of its input step. Bound both terms per row.
            let max_step = delta0
                .abs()
                .max(delta1.abs())
                .max(delta2.abs())
                .max(delta3.abs())
                .max((feedback * delta3).abs());
            if g * max_step * max_step <= RESIDUAL_TOLERANCE {
                break;
            }
        }
        self.memory = std::array::from_fn(|i| 2. * y[i] - self.memory[i]);
        self.nodes = y;
        // The 12 dB/oct output taps stage two. Resonance still feeds back stage four.
        y[3] * (1. - tap_mix) + y[1] * tap_mix
    }
}

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
mod batch;

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
pub(super) use batch::process_four;

/// Bounded rational approximation to tanh, with its analytical derivative.
#[inline]
fn saturate(x: f32) -> (f32, f32) {
    let x = x.clamp(-3., 3.);
    let square = x * x;
    let reciprocal = 1. / (3. + square);
    let slope = (9. - square) * reciprocal;
    (x * (1. + 24. * reciprocal) / 9., (slope * slope) / 9.)
}

#[inline]
fn push<const N: usize>(history: &mut [f32; N], sample: f32) {
    history.copy_within(..N - 1, 1);
    history[0] = sample;
}

// Non-center phase of a 17-tap Blackman-windowed half-band FIR.
// Together with its 0.5 center tap it has unit DC gain.
#[inline]
fn halfband(x: &[f32; 8]) -> f32 {
    -0.000_664_777_1 * (x[0] + x[7]) + 0.010_948_41 * (x[1] + x[6]) - 0.058_824_774 * (x[2] + x[5])
        + 0.298_541_13 * (x[3] + x[4])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{PI, TAU};

    fn configured(rate: f32, cutoff: f32, resonance: f32) -> Ladder {
        let mut ladder = Ladder::default();
        ladder.configure(
            (PI * cutoff / rate).tan(),
            resonance,
            true,
            Ladder::oversamples(rate),
        );
        ladder
    }

    fn tone_amplitude(rate: f32, frequency: f32, mut sample: impl FnMut(usize) -> f32) -> f32 {
        let frames = (rate / 5.) as usize;
        let mut projection = [0.; 2];
        for i in 0..2 * frames {
            let signal = sample(i);
            if i >= frames {
                let (sin, cos) = (TAU * frequency * i as f32 / rate).sin_cos();
                projection[0] += signal * sin;
                projection[1] += signal * cos;
            }
        }
        2. * projection[0].hypot(projection[1]) / frames as f32
    }

    #[test]
    fn adaptive_solver_keeps_the_nonlinear_residual_small() {
        for g in [0.001, 0.02, 0.1, 0.34] {
            for feedback in [0., 1.8, 4.25] {
                let mut ladder = Ladder::default();
                for i in 0..4096 {
                    let input = 0.45 * (i as f32 * 0.093).sin() + 0.17 * (i as f32 * 0.79).sin();
                    let memory = ladder.memory;
                    ladder.step(input, g, feedback, 0.);
                    let mut upstream = saturate(input - feedback * ladder.nodes[3]).0;
                    for (i, node) in ladder.nodes.into_iter().enumerate() {
                        let output = saturate(node).0;
                        let residual = memory[i] + g * (upstream - output) - node;
                        assert!(residual.abs() <= 2e-6, "g={g} k={feedback}: {residual}");
                        upstream = output;
                    }
                }
            }
        }
    }

    #[test]
    fn ladder_taps_have_twelve_and_twenty_four_db_per_octave_rolloff() {
        for rate in [44_100., 48_000., 96_000., 192_000.] {
            for (twelve_db, expected) in [(true, 12.), (false, 24.)] {
                let gain = |frequency| {
                    let mut ladder = configured(rate, 400., 0.);
                    ladder.set_slope(twelve_db, true);
                    tone_amplitude(rate, frequency, |i| {
                        ladder.process(0.001 * (TAU * frequency * i as f32 / rate).sin())
                    })
                };
                let slope = 20. * (gain(2_400.) / gain(4_800.)).log10();
                assert!((slope - expected).abs() < 0.75, "{rate} Hz: {slope} dB/oct");
            }
        }
    }

    #[test]
    fn slope_crossfade_keeps_the_live_feedback_state() {
        let mut changing = configured(48_000., 900., 0.8);
        let mut reference = configured(48_000., 900., 0.8);
        for i in 0..1_024 {
            if i == 512 {
                changing.set_slope(true, false);
            }
            if i == 576 {
                assert_eq!(changing.tap_mix, 1.);
                changing.set_slope(false, false);
            }
            let input = 0.25 * (TAU * 220. * i as f32 / 48_000.).sin();
            let output = changing.process(input);
            reference.process(input);
            assert_eq!(changing.nodes, reference.nodes);
            assert!(output.is_finite());
            if i == 512 {
                assert_eq!(changing.tap_mix, TAP_STEP);
            }
        }
        assert_eq!(changing.tap_mix, 0.);
    }

    #[test]
    fn resonance_oscillates_near_cutoff_only_at_the_top_of_the_range() {
        for rate in [44_100., 96_000., 192_000.] {
            let mut resonant = configured(rate, 1_000., 1.);
            let mut damped = configured(rate, 1_000., 0.8);
            let mut previous = 0.;
            let mut crossings = 0;
            let frames = (rate / 10.) as usize;
            let mut peak = 0.0_f32;
            let mut damped_peak = 0.0_f32;
            for i in 0..4 * frames {
                let input = if i == 0 { 0.6 } else { 0. };
                let y = resonant.process(input);
                let z = damped.process(input);
                if i >= 3 * frames {
                    peak = peak.max(y.abs());
                    damped_peak = damped_peak.max(z.abs());
                    crossings += usize::from(previous < 0. && y >= 0.);
                }
                previous = y;
            }
            assert!((90..=110).contains(&crossings), "{rate} Hz: {crossings}");
            assert!((0.015..1.).contains(&peak), "{rate} Hz: {peak}");
            assert!(damped_peak < 0.0001, "{rate} Hz: {damped_peak}");
        }
    }

    #[test]
    fn oversampling_reduces_a_folded_nonlinear_harmonic() {
        let rate = 48_000.;
        let frequency = 7_000.;
        let folded = 1_000.; // The seventh harmonic at 49 kHz.
        let cutoff = 9_600.;
        let g = (PI * cutoff / rate).tan();
        let measure = |oversampled, band| {
            let mut ladder = configured(rate, cutoff, 0.8);
            let feedback = ladder.parameters[1];
            tone_amplitude(rate, band, |i| {
                let input = 0.95 * (TAU * frequency * i as f32 / rate).sin();
                if oversampled {
                    ladder.process(input)
                } else {
                    ladder.step(input * 1.1, g, feedback, 0.)
                }
            })
        };
        let alias = |oversampled| measure(oversampled, folded) / measure(oversampled, frequency);
        let reduction = 20. * (alias(false) / alias(true)).log10();
        assert!(reduction > 14., "{reduction} dB");
    }

    #[test]
    fn rapid_cutoff_and_resonance_changes_stay_bounded() {
        let mut ladder = configured(48_000., 20., 0.);
        let mut rng = 42_u32;
        let mut previous = 0.;
        for i in 0..48_000 {
            if i % CONTROL == 0 {
                let high = (i / CONTROL) % 2 == 0;
                let cutoff = if high { 0.21 } else { 20. / 48_000. };
                ladder.configure((PI * cutoff).tan(), if high { 1. } else { 0. }, false, true);
            }
            rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let input = (rng >> 8) as f32 / 8_388_608. - 1.;
            let output = ladder.process(input);
            assert!(output.abs() < 1.5, "{i}: {output}");
            assert!((output - previous).abs() < 1.0, "{i}: {output}");
            previous = output;
        }
    }
}
