use super::{
    CONTROL, Pad,
    ladder::{Ladder, RESAMPLER_DELAY},
    osc,
    patch::*,
};
use std::f32::consts::{FRAC_PI_2, PI};

#[derive(Clone, Copy, Default, PartialEq)]
enum Stage {
    #[default]
    Idle,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

#[derive(Default)]
struct Contour {
    stage: Stage,
    level: f32,
    initial: f32,
    time: f32,
}
impl Contour {
    fn next(&mut self, stage: Stage) {
        self.initial = self.level;
        self.time = 0.;
        self.stage = stage;
    }
    fn start(&mut self, env: &Envelope) {
        self.next(if env.delay > 0. {
            Stage::Delay
        } else {
            Stage::Attack
        });
    }
    fn release(&mut self) {
        if self.stage != Stage::Idle {
            self.next(Stage::Release);
        }
    }
    fn tick(&mut self, env: &Envelope, seconds: f32) -> f32 {
        use Stage::*;
        let (duration, target, next) = match self.stage {
            Idle => return 0.,
            Sustain => {
                self.level += (env.sustain - self.level) * 0.01;
                return self.level;
            }
            Delay => (env.delay.powi(3) * 3., self.initial, Attack),
            Attack => (
                0.002 + env.attack.powi(3) * 8.,
                1.,
                if env.hold > 0. { Hold } else { Decay },
            ),
            Hold => (env.hold.powi(3) * 4., 1., Decay),
            Decay => (
                0.008 + env.decay.powi(3) * 9.,
                env.sustain,
                if env.looping { Attack } else { Sustain },
            ),
            Release => (0.009 + env.release.powi(3) * 14., 0., Idle),
        };
        self.time += seconds;
        let x = (self.time / duration.max(0.000_01)).min(1.);
        let curve = match env.curve {
            1 => x,
            2 if self.stage == Attack => x * x,
            2 => 1. - (1. - x).powi(4),
            _ => 1. - (1. - x).powi(2),
        };
        self.level = self.initial + (target - self.initial) * curve;
        if x == 1. {
            self.next(next);
        }
        self.level
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Alignment {
    #[default]
    None,
    ParallelA,
    ParallelB,
    SeriesB,
}

#[derive(Default)]
struct Delay {
    samples: [f32; RESAMPLER_DELAY],
    head: usize,
}

impl Delay {
    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let output = std::mem::replace(&mut self.samples[self.head], input);
        self.head = (self.head + 1) % RESAMPLER_DELAY;
        output
    }
}

const DRIVE_APPROX_LIMIT: f32 = 3.;

// [7/6] Pade approximation to tanh near zero. Keep libm outside the
// interval where the approximation error is below 2e-6.
#[inline]
fn saturate_voice(input: f32) -> f32 {
    if input.abs() > DRIVE_APPROX_LIMIT {
        return input.tanh();
    }
    let square = input * input;
    let numerator = input * (135_135. + square * (17_325. + square * (378. + square)));
    let denominator = 135_135. + square * (62_370. + square * (3_150. + 28. * square));
    numerator / denominator
}

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
#[inline]
fn saturate_four(input: [f32; 4]) -> [f32; 4] {
    use std::arch::aarch64::*;

    // SAFETY: this path is compiled with NEON. Both arrays have four readable/writable lanes.
    unsafe {
        let x = vld1q_f32(input.as_ptr());
        if vmaxvq_f32(vabsq_f32(x)) > DRIVE_APPROX_LIMIT {
            return input.map(saturate_voice);
        }
        let square = vmulq_f32(x, x);
        let numerator = vfmaq_f32(
            vdupq_n_f32(135_135.),
            square,
            vfmaq_f32(
                vdupq_n_f32(17_325.),
                square,
                vaddq_f32(vdupq_n_f32(378.), square),
            ),
        );
        let denominator = vfmaq_f32(
            vdupq_n_f32(135_135.),
            square,
            vfmaq_f32(
                vdupq_n_f32(62_370.),
                square,
                vfmaq_n_f32(vdupq_n_f32(3_150.), square, 28.),
            ),
        );
        let saturated = vdivq_f32(vmulq_f32(x, numerator), denominator);
        let mut output = [0.; 4];
        vst1q_f32(output.as_mut_ptr(), saturated);
        output
    }
}

#[derive(Default)]
struct FilterState {
    kind: u8,
    ladder: Ladder,
    integrators: [f32; 2],
}
impl FilterState {
    fn configure(
        &mut self,
        kind: u8,
        coefficient: f32,
        resonance: f32,
        immediate: bool,
        oversampled: bool,
    ) {
        if is_ladder(kind) {
            if !is_ladder(self.kind) {
                self.ladder = Ladder::default();
            }
            self.ladder
                .configure(coefficient, resonance, immediate, oversampled);
            self.ladder.set_slope(kind == LADDER_12, immediate);
        }
        self.kind = kind;
    }

    fn tick(&mut self, input: f32, coeff: f32, res: f32) -> f32 {
        if self.kind == 4 {
            return input;
        }
        if is_ladder(self.kind) {
            return self.ladder.process(input);
        }
        let damping = 1.8 - 1.68 * res;
        let [s1, s2] = self.integrators;
        let input = saturate_voice(input * (1. + res * 0.15));
        let bp = (s1 + (input - s2) * coeff) / (1. + coeff * (coeff + damping));
        let lp = s2 + coeff * bp;
        self.integrators = [2. * bp - s1, 2. * lp - s2];
        match self.kind {
            2 => input - damping * bp - lp,
            3 => bp * 1.3,
            _ => lp,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct ChannelExpression {
    pub bend: f32,
    pub wheel: f32,
    pub pressure: u8,
}

pub struct Trigger {
    pub layer: usize,
    pub note: u8,
    pub velocity: u8,
    pub owner: u8,
    pub frame: u64,
    pub previous_note: f32,
}

pub struct Voice {
    pub active: bool,
    pub gate: bool,
    pub sustained: bool,
    pub layer: usize,
    pub note: u8,
    pub owner: u8,
    pub start: u64,
    pub level: f32,
    last: u64,
    phase: [f32; 4],
    sync_carry: [f32; 4],
    step: [f32; 4],
    levels: [f32; 4],
    balances: [f32; 4],
    shapes: [f32; 4],
    tuning: [f32; 4],
    env: [Contour; 4],
    filter: [FilterState; 2],
    alignment: Alignment,
    filter_delay: Delay,
    series: bool,
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    batch_ladders: bool,
    coeff: [f32; 2],
    res: [f32; 2],
    lfo_phase: [f32; 5],
    lfo_hold: [f32; 5],
    lfo_rates: [(f32, f32); 5],
    rng: u32,
    card_filter: f32,
    card_time: f32,
    card_lfo: f32,
    card_amp: f32,
    velocity: f32,
    velocity_gain: f32,
    poly_pressure: f32,
    channel_pressure: f32,
    pan: [f32; 2],
    motion_phase: f32,
    motion_step: usize,
    pitch: f32,
    amp_target: f32,
    amp: f32,
    output: [f32; 2],
    tail: [f32; 2],
    cutoff_mod: [f32; 2],
}

impl Voice {
    pub fn new(index: usize) -> Self {
        let mut rng = (index as u32 + 1).wrapping_mul(0x9e3779b9);
        let mut noise = || osc::random(&mut rng);
        let phase = std::array::from_fn(|_| (noise() + 1.) * 0.5);
        let lfo_phase = std::array::from_fn(|_| (noise() + 1.) * 0.5);
        let tuning = std::array::from_fn(|_| noise());
        let card_filter = noise();
        let card_time = noise();
        let card_lfo = noise();
        let card_amp = noise();
        Self {
            active: false,
            gate: false,
            sustained: false,
            layer: 0,
            note: 60,
            owner: 0,
            start: 0,
            level: 0.,
            last: 0,
            phase,
            sync_carry: [0.; 4],
            step: [0.; 4],
            levels: [0.; 4],
            balances: [0.5; 4],
            shapes: [0.5; 4],
            tuning,
            env: std::array::from_fn(|_| Contour::default()),
            filter: std::array::from_fn(|_| FilterState::default()),
            alignment: Alignment::None,
            filter_delay: Delay::default(),
            series: false,
            #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
            batch_ladders: false,
            coeff: [0.; 2],
            res: [0.; 2],
            lfo_phase,
            lfo_hold: [0.; 5],
            lfo_rates: [(-1., 0.); 5],
            rng,
            card_filter,
            card_time,
            card_lfo,
            card_amp,
            velocity: 0.,
            velocity_gain: 0.,
            poly_pressure: 0.,
            channel_pressure: 0.,
            pan: [0.707; 2],
            motion_phase: 0.,
            motion_step: 0,
            pitch: 60.,
            amp_target: 0.,
            amp: 0.,
            output: [0.; 2],
            tail: [0.; 2],
            cutoff_mod: [0.; 2],
        }
    }

    pub fn start(&mut self, trigger: Trigger, program: &Layer, rate: f32) {
        let Trigger {
            layer,
            note,
            velocity,
            owner,
            frame,
            previous_note,
        } = trigger;
        let same_layer = self.layer == layer;
        let was_active = self.active;
        if !was_active || !same_layer {
            self.sync_carry = [0.; 4];
        }
        if !same_layer {
            self.filter = std::array::from_fn(|_| FilterState::default());
            #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
            {
                self.batch_ladders = false;
            }
            self.filter_delay = Delay::default();
            self.env = std::array::from_fn(|_| Contour::default());
        }
        if !was_active {
            let silent_frames = frame.saturating_sub(self.last) as f64;
            for i in 0..4 {
                self.phase[i] = (self.phase[i] as f64 + silent_frames * self.step[i] as f64)
                    .rem_euclid(1.) as f32;
            }
            for (i, lfo) in program.lfos.iter().enumerate() {
                self.lfo_phase[i] = (self.lfo_phase[i] as f64
                    + silent_frames / rate as f64 * Self::lfo_rate(lfo.rate) as f64)
                    .rem_euclid(1.) as f32;
            }
        }
        self.active = true;
        self.gate = true;
        self.sustained = false;
        self.layer = layer;
        self.note = note;
        self.owner = owner;
        self.start = frame;
        self.velocity = velocity as f32 / 127.;
        self.velocity_gain = (0.18 + 0.82 * self.velocity).powf(1.35);
        self.poly_pressure = 0.;
        self.channel_pressure = 0.;
        self.pitch = if program.glide > 0. {
            previous_note
        } else {
            note as f32
        };
        self.motion_phase = 0.;
        self.motion_step = 0;
        self.tail = if was_active { self.output } else { [0.; 2] };
        self.amp = 0.;
        for (contour, e) in self.env.iter_mut().zip(&program.envelopes) {
            contour.start(e);
        }
    }

    pub fn release(&mut self) {
        self.gate = false;
        self.sustained = false;
        for contour in &mut self.env {
            contour.release();
        }
    }

    fn lfo_rate(rate: f32) -> f32 {
        0.04 * 800.0_f32.powf(rate)
    }

    pub fn update(
        &mut self,
        perf: &Performance,
        pad: &Pad,
        rate: f32,
        frame: u64,
        expression: ChannelExpression,
        key_pressure: u8,
    ) {
        let prog = &perf.layers[self.layer];
        let dt = CONTROL as f32 / rate;
        let tone_variation = prog.drift * self.card_filter;
        let mut e = [0.; 4];
        for (i, contour) in self.env.iter_mut().enumerate() {
            e[i] = contour.tick(
                &prog.envelopes[i],
                dt * (1. + self.card_time * prog.drift * 0.27),
            );
        }
        if self.env[0].stage == Stage::Idle {
            self.amp_target = 0.;
            if self.amp < 0.000_01 {
                self.active = false;
                self.level = 0.;
                self.last = frame;
                return;
            }
        }

        let mut lfos = [0.; 5];
        for (i, settings) in prog.lfos.iter().enumerate() {
            let (value, frequency) = &mut self.lfo_rates[i];
            if *value != settings.rate {
                *value = settings.rate;
                *frequency = Self::lfo_rate(settings.rate);
            }
            let next =
                self.lfo_phase[i] + *frequency * (1. + 0.12 * self.card_lfo * prog.drift) * dt;
            if next >= 1. {
                self.lfo_hold[i] = osc::random(&mut self.rng);
            }
            self.lfo_phase[i] = next.fract();
            if settings.depth > 0. {
                lfos[i] =
                    osc::lfo(settings.wave, self.lfo_phase[i], self.lfo_hold[i]) * settings.depth;
            }
        }

        let pressure_alpha = dt / (0.012 + dt);
        let poly_target = if self.gate {
            f32::from(key_pressure) / 127.
        } else {
            0.
        };
        self.poly_pressure += (poly_target - self.poly_pressure) * pressure_alpha;
        self.channel_pressure +=
            (f32::from(expression.pressure) / 127. - self.channel_pressure) * pressure_alpha;

        let mut mods = [0.; 8];
        for route in &prog.routes {
            let signal = match route.source {
                1..=5 => lfos[(route.source - 1) as usize],
                6..=9 => e[(route.source - 6) as usize],
                10 => self.velocity,
                11 => (self.note as f32 - 60.) / 60.,
                12 => pad.pos[0],
                13 => pad.pos[1],
                14 => expression.wheel,
                15 => self.lfo_hold[0],
                POLY_AFTERTOUCH => self.poly_pressure,
                CHANNEL_AFTERTOUCH => self.channel_pressure,
                _ => continue,
            };
            mods[route.target as usize] += signal * (2. * route.amount - 1.);
        }

        let lane = |index: usize, step| {
            let lane = &prog.lanes[index];
            lane.steps[step % usize::from(lane.length)]
        };
        let mut motion_pitch = 0.;
        if prog.motion {
            let timing = 0.25 + lane(0, self.motion_step) * 1.5;
            self.motion_phase += dt * (perf.bpm() / 60.) * 2. / timing;
            if self.motion_phase >= 1. {
                self.motion_phase -= 1.;
                self.motion_step = self.motion_step.wrapping_add(1);
            }
            motion_pitch = (24. * (lane(1, self.motion_step) - 0.5)).round();
            mods[1] += (lane(2, self.motion_step) - 0.5) * 0.75;
            mods[3] += (lane(3, self.motion_step) - 0.5) * 0.75;
        }
        let time = 0.002 + prog.glide.powi(2) * 1.5 * (1. + self.card_time * prog.drift * 0.31);
        self.pitch += (self.note as f32 - self.pitch) * (dt / time).min(1.);
        let vca = match prog.vca {
            0 => e[0],
            2 => e[0].powi(2),
            _ => ((e[0] - 0.022) / 0.978).max(0.).powf(1.13),
        };
        self.amp_target = vca
            * self.velocity_gain
            * prog.level
            * (1. + 0.20 * self.card_amp * prog.drift)
            * (1. + mods[4]).clamp(0., 2.);
        let pan = (prog.pan + mods[5] * 0.5).clamp(0., 1.) * FRAC_PI_2;
        self.pan = [pan.cos(), pan.sin()];
        let oversampled = Ladder::oversamples(rate);
        let alignment = match (
            prog.series,
            oversampled && is_ladder(prog.filters[0].kind),
            oversampled && is_ladder(prog.filters[1].kind),
        ) {
            (true, true, _) => Alignment::SeriesB,
            (false, false, true) => Alignment::ParallelA,
            (false, true, false) => Alignment::ParallelB,
            _ => Alignment::None,
        };
        if alignment != self.alignment {
            self.alignment = alignment;
            self.filter_delay = Delay::default();
        }
        self.series = prog.series;
        let new_voice = frame <= self.start + CONTROL as u64;
        for (i, filter) in prog.filters.iter().enumerate() {
            let cut = filter.cutoff
                + tone_variation * 0.07
                + (2. * filter.env - 1.) * e[1] * 0.28
                + mods[1 + i] * 0.42
                + pad.pos[0] * perf.xy * 0.27
                + (self.note as f32 - 60.) * filter.keytrack * 0.0036;
            let target =
                (PI * (20. * 940.0_f32.powf(cut.clamp(0., 1.))).min(rate * 0.21) / rate).tan();
            self.cutoff_mod[i] +=
                (target - self.cutoff_mod[i]) * if new_voice { 1. } else { 0.088 };
            self.coeff[i] = self.cutoff_mod[i];
            self.res[i] =
                (filter.resonance + mods[6] * 0.5 + pad.pos[1] * perf.xy * 0.29).clamp(0., 1.);
            self.filter[i].configure(
                filter.kind,
                self.coeff[i],
                self.res[i],
                new_voice,
                oversampled,
            );
        }

        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        {
            // Close to self-oscillation, small rounding or input changes can alter phase.
            // Keep both the scalar ladder and the original partial sum in that range.
            self.batch_ladders = !oversampled
                && !prog.series
                && prog.filters.iter().all(|filter| is_ladder(filter.kind))
                && self.res.iter().all(|&res| res < 0.90);
        }

        let drift_clock = frame as f64 / rate as f64;
        for (i, osc) in prog.oscillators.iter().enumerate() {
            let semitones = ((osc.tune - 0.5) * 48.).round() + (osc.fine - 0.5) * 0.7;
            let drift = ((drift_clock * (0.8 + self.tuning[i] as f64 * 0.3) + i as f64).sin()
                as f32
                * 0.047
                + self.tuning[i] * 0.27)
                * prog.drift;
            let pitch = self.pitch
                + expression.bend
                + motion_pitch
                + semitones
                + drift
                + mods[0] * 6.
                + expression.wheel * lfos[0] * 1.4;
            self.step[i] = (440. * 2.0_f32.powf((pitch - 69.) / 12.) / rate).clamp(0.000_001, 0.45);
            self.shapes[i] = (osc.shape + mods[3] * 0.65).clamp(0., 1.);
            self.balances[i] = (osc.balance + mods[7] * 0.6).clamp(0., 1.);
            self.levels[i] = if osc.on { osc.level } else { 0. };
        }
    }

    #[inline]
    fn oscillator_mix(
        &mut self,
        prog: &Layer,
        tables: &osc::Tables,
        use_fold_table: bool,
    ) -> [f32; 2] {
        let mut bins = [0.; 2];
        let mut signals = [0.; 4];
        let reset = osc::wrap_time(self.phase[0], self.step[0]);
        for i in 0..4 {
            let osc = &prog.oscillators[i];
            let synced = i != 0 && osc.sync;
            let modulation_source = (i == 0 && prog.xmod > 0.) || (i < 2 && prog.ring > 0.);
            if self.levels[i] == 0. && !modulation_source && !synced {
                // Keep the running phase if this oscillator is enabled later.
                self.phase[i] = (self.phase[i] + self.step[i]).fract();
                self.sync_carry[i] = 0.;
                continue;
            }
            let modulation = if i == 0 {
                0.
            } else {
                signals[0] * prog.xmod * 0.42
            };
            let wave = osc::Wave {
                kind: osc.wave,
                step: self.step[i],
                shape: self.shapes[i],
                tables,
                use_fold_table,
            };
            let (raw, next) = if synced {
                wave.sync(self.phase[i], modulation, reset, &mut self.sync_carry[i])
            } else {
                let phase = if modulation == 0. {
                    self.phase[i]
                } else {
                    (self.phase[i] + modulation).rem_euclid(1.)
                };
                let carry = std::mem::take(&mut self.sync_carry[i]);
                (
                    wave.sample(phase) + carry,
                    (self.phase[i] + self.step[i]).fract(),
                )
            };
            self.phase[i] = next;
            signals[i] = raw;
            let val = raw * self.levels[i];
            bins[0] += val * (1. - self.balances[i]);
            bins[1] += val * self.balances[i];
        }
        let extra =
            osc::random(&mut self.rng) * prog.noise * 0.65 + signals[0] * signals[1] * prog.ring;
        bins[0] += 0.65 * extra;
        bins[1] += 0.35 * extra;
        let drive = 0.9 + prog.drive * 3.;
        [bins[0] * drive, bins[1] * drive]
    }

    pub fn tick(&mut self, prog: &Layer, tables: &osc::Tables, smooth: f32) -> [f32; 2] {
        let [a_input, mut b_input] = self.oscillator_mix(prog, tables, false);
        let mut a = self.filter[0].tick(saturate_voice(a_input), self.coeff[0], self.res[0]);
        // Recombine the direct signal and the resampled ladder at the same frame.
        if self.alignment == Alignment::SeriesB {
            b_input = self.filter_delay.process(b_input);
        }
        let mut b = self.filter[1].tick(
            saturate_voice(b_input + if self.series { a } else { 0. }),
            self.coeff[1],
            self.res[1],
        );
        match self.alignment {
            Alignment::ParallelA => a = self.filter_delay.process(a),
            Alignment::ParallelB => b = self.filter_delay.process(b),
            _ => {}
        }
        let mixed = if self.series { b } else { (a + b) * 0.76 };
        self.apply_amp(mixed, smooth)
    }

    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    pub fn tick_pair(
        a: &mut Self,
        b: &mut Self,
        programs: &[Layer; LAYERS],
        tables: &osc::Tables,
        smooth: f32,
    ) -> Option<[[f32; 2]; 2]> {
        if !a.active || !b.active || !a.batch_ladders || !b.batch_ladders {
            return None;
        }
        let [a0, a1] = a.oscillator_mix(&programs[a.layer], tables, true);
        let [b0, b1] = b.oscillator_mix(&programs[b.layer], tables, true);
        let [filter_a0, filter_a1] = &mut a.filter;
        let [filter_b0, filter_b1] = &mut b.filter;
        let [a0, a1, b0, b1] = super::ladder::process_four(
            [
                &mut filter_a0.ladder,
                &mut filter_a1.ladder,
                &mut filter_b0.ladder,
                &mut filter_b1.ladder,
            ],
            saturate_four([a0, a1, b0, b1]),
        );
        Some([
            a.apply_amp((a0 + a1) * 0.76, smooth),
            b.apply_amp((b0 + b1) * 0.76, smooth),
        ])
    }

    #[inline]
    fn apply_amp(&mut self, mixed: f32, smooth: f32) -> [f32; 2] {
        self.amp += (self.amp_target - self.amp) * smooth;
        self.level = self.amp;
        for i in 0..2 {
            self.output[i] = mixed * self.amp * self.pan[i] + self.tail[i];
            self.tail[i] *= 1. - smooth;
        }
        self.output
    }
}

#[cfg(test)]
mod tests {
    use super::saturate_voice;

    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    #[test]
    fn high_resonance_keeps_the_original_signal_path() {
        use super::{ChannelExpression, LADDER_24, Pad, Performance, Trigger, Voice};

        let mut perf = Performance::default();
        perf.layers[0].filters[1].kind = LADDER_24;
        let mut voice = Voice::new(0);
        voice.start(
            Trigger {
                layer: 0,
                note: 60,
                velocity: 100,
                owner: 0,
                frame: 0,
                previous_note: 60.,
            },
            &perf.layers[0],
            192_000.,
        );
        let pad = Pad::default();
        voice.update(&perf, &pad, 192_000., 0, ChannelExpression::default(), 0);
        assert!(voice.batch_ladders);
        perf.layers[0].filters[1].resonance = 1.;
        voice.update(&perf, &pad, 192_000., 16, ChannelExpression::default(), 0);
        assert!(!voice.batch_ladders);
    }

    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    #[test]
    fn batched_drive_matches_scalar_for_approximation_and_fallback() {
        for i in -512..512 {
            let base = i as f32 / 128.;
            let inputs = [base, -base, base + 0.01, base - 0.01];
            let actual = super::saturate_four(inputs);
            for (actual, expected) in actual.into_iter().zip(inputs.map(saturate_voice)) {
                assert!((actual - expected).abs() <= 3e-7, "{actual} vs {expected}");
            }
        }
    }

    #[test]
    fn fast_drive_tracks_tanh_across_the_signal_range() {
        for i in -8192..=8192 {
            let x = i as f32 / 1024.;
            assert!((saturate_voice(x) - x.tanh()).abs() <= 2e-6, "{x}");
        }
    }
}
