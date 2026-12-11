use super::{Ladder, RESIDUAL_TOLERANCE};
use std::arch::aarch64::*;

#[inline]
pub(crate) fn process_four(mut ladders: [&mut Ladder; 4], input: [f32; 4]) -> [f32; 4] {
    debug_assert!(ladders.iter().all(|ladder| !ladder.oversampled));
    let params = ladders
        .each_mut()
        .map(|ladder| ladder.parameters_for_sample());
    // SAFETY: the caller reaches this module only with NEON enabled, and pack/unpack use
    // four-element arrays. Each lane holds one independent filter with its own state.
    unsafe {
        let [g, feedback, tap] =
            std::array::from_fn(|i| pack(std::array::from_fn(|lane| params[lane][i])));
        let voltage = vmulq_n_f32(pack(input), 1.1);
        let memory: [float32x4_t; 4] =
            std::array::from_fn(|i| pack(std::array::from_fn(|lane| ladders[lane].memory[i])));
        let mut y = std::array::from_fn(|i| {
            let nodes = pack(std::array::from_fn(|lane| ladders[lane].nodes[i]));
            vsubq_f32(vaddq_f32(memory[i], memory[i]), nodes)
        });
        // A lane that meets the scalar solver's residual tolerance keeps its converged state
        // while the remaining lanes finish their Newton steps.
        let mut active = vdupq_n_u32(u32::MAX);
        let one = vdupq_n_f32(1.);
        for iteration in 0..3 {
            let y3 = y[3];
            let (u, su) = saturate(vfmsq_f32(voltage, feedback, y3));
            let [(v0, s0), (v1, s1), (v2, s2), (v3, s3)] = y.map(|x| saturate(x));
            let error = |i, upstream, downstream| {
                vsubq_f32(
                    vfmaq_f32(memory[i], g, vsubq_f32(upstream, downstream)),
                    y[i],
                )
            };
            let [e0, e1, e2, e3] = [
                error(0, u, v0),
                error(1, v0, v1),
                error(2, v1, v2),
                error(3, v2, v3),
            ];
            let [d0, d1, d2, d3] = [s0, s1, s2, s3].map(|s| vmulq_f32(g, s));
            // Eliminate the lower three rows, then solve the first row with feedback.
            let [i1, i2, i3] = [d1, d2, d3].map(|d| reciprocal(vaddq_f32(one, d)));
            let [k1, k2, k3] = [vmulq_f32(d0, i1), vmulq_f32(d1, i2), vmulq_f32(d2, i3)];
            let [q1, q2, q3] = [vmulq_f32(e1, i1), vmulq_f32(e2, i2), vmulq_f32(e3, i3)];
            let offset2 = vfmaq_f32(q2, k2, q1);
            let offset3 = vfmaq_f32(q3, k3, offset2);
            let loop_slope = vmulq_f32(vmulq_f32(g, feedback), su);
            let numerator = vfmsq_f32(e0, loop_slope, offset3);
            let denominator = vfmaq_f32(
                vaddq_f32(one, d0),
                vmulq_f32(vmulq_f32(loop_slope, k1), k2),
                k3,
            );
            let delta0 = vdivq_f32(numerator, denominator);
            let delta1 = vfmaq_f32(q1, k1, delta0);
            let delta2 = vfmaq_f32(q2, k2, delta1);
            let delta3 = vfmaq_f32(q3, k3, delta2);
            let delta = [delta0, delta1, delta2, delta3];
            for (node, step) in y.iter_mut().zip(delta) {
                let next = vaddq_f32(*node, step);
                *node = if iteration == 0 {
                    next
                } else {
                    vbslq_f32(active, next, *node)
                };
            }
            if iteration == 2 {
                break;
            }
            let max = vmaxq_f32(
                vmaxq_f32(vabsq_f32(delta0), vabsq_f32(delta1)),
                vmaxq_f32(vabsq_f32(delta2), vabsq_f32(delta3)),
            );
            let max = vmaxq_f32(max, vabsq_f32(vmulq_f32(feedback, delta3)));
            let residual = vmulq_f32(vmulq_f32(g, max), max);
            active = vandq_u32(active, vcgtq_f32(residual, vdupq_n_f32(RESIDUAL_TOLERANCE)));
            if vmaxvq_u32(active) == 0 {
                break;
            }
        }
        for i in 0..4 {
            let next_memory = unpack(vsubq_f32(vaddq_f32(y[i], y[i]), memory[i]));
            let nodes = unpack(y[i]);
            for lane in 0..4 {
                ladders[lane].memory[i] = next_memory[lane];
                ladders[lane].nodes[i] = nodes[lane];
            }
        }
        unpack(vaddq_f32(
            vmulq_f32(y[3], vsubq_f32(one, tap)),
            vmulq_f32(y[1], tap),
        ))
    }
}

#[inline]
unsafe fn pack(values: [f32; 4]) -> float32x4_t {
    unsafe { vld1q_f32(values.as_ptr()) }
}

#[inline]
unsafe fn unpack(value: float32x4_t) -> [f32; 4] {
    let mut values = [0.; 4];
    unsafe { vst1q_f32(values.as_mut_ptr(), value) };
    values
}

#[inline]
unsafe fn reciprocal(x: float32x4_t) -> float32x4_t {
    unsafe { vdivq_f32(vdupq_n_f32(1.), x) }
}

#[inline]
unsafe fn saturate(x: float32x4_t) -> (float32x4_t, float32x4_t) {
    unsafe {
        let x = vminq_f32(vmaxq_f32(x, vdupq_n_f32(-3.)), vdupq_n_f32(3.));
        let square = vmulq_f32(x, x);
        let reciprocal = reciprocal(vaddq_f32(vdupq_n_f32(3.), square));
        let slope = vmulq_f32(vsubq_f32(vdupq_n_f32(9.), square), reciprocal);
        (
            vmulq_n_f32(
                vmulq_f32(x, vfmaq_n_f32(vdupq_n_f32(1.), reciprocal, 24.)),
                1. / 9.,
            ),
            vmulq_n_f32(vmulq_f32(slope, slope), 1. / 9.),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::CONTROL;

    #[test]
    fn batched_ladders_match_scalar_under_modulation_and_slope_changes() {
        let mut scalar: [Ladder; 4] = std::array::from_fn(|_| Ladder::default());
        let mut vector: [Ladder; 4] = std::array::from_fn(|_| Ladder::default());
        let mut peak_error = 0.0_f32;
        for sample in 0..48_000 {
            if sample % CONTROL == 0 {
                for (lane, (a, b)) in scalar.iter_mut().zip(&mut vector).enumerate() {
                    let base = [0.007, 0.026, 0.1, 0.31][lane];
                    let coefficient = base * (0.75 + 0.25 * (sample as f32 * 0.0008).sin());
                    let res = [0., 0.34, 0.87, 1.][lane];
                    let twelve_db = (sample / 1024 + lane) % 2 == 0;
                    for ladder in [a, b] {
                        ladder.configure(coefficient, res, sample == 0, false);
                        ladder.set_slope(twelve_db, sample == 0);
                    }
                }
            }
            let input = std::array::from_fn(|i| {
                let t = sample as f32 * (0.036 + 0.107 * i as f32);
                0.62 * t.sin() + 0.32 * (t * 2.9).sin()
            });
            let reference: [f32; 4] = std::array::from_fn(|i| scalar[i].process(input[i]));
            for (actual, expected) in process_four(vector.each_mut(), input)
                .into_iter()
                .zip(reference)
            {
                peak_error = peak_error.max((actual - expected).abs());
            }
        }
        assert!(peak_error < 2e-5, "max sample error {peak_error}");
    }
}
