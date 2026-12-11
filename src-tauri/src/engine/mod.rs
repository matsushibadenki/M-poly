mod effects;
mod ladder;
pub mod midi;
mod osc;
pub mod patch;
mod voice;

use effects::{Insert, Master};
use patch::{LAYERS, Performance};
use voice::{ChannelExpression, Trigger, Voice};

pub const POLYPHONY: usize = 32;
const OWNERS: usize = 17;
const CONTROL: usize = 16;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    NoteOn {
        owner: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        owner: u8,
        note: u8,
    },
    Sustain {
        owner: u8,
        on: bool,
    },
    Bend {
        owner: u8,
        value: f32,
    },
    Wheel {
        owner: u8,
        value: f32,
    },
    PolyPressure {
        owner: u8,
        note: u8,
        value: u8,
    },
    ChannelPressure {
        owner: u8,
        value: u8,
    },
    ReleaseOwner(u8),
    Panic,
    Pad {
        x: f32,
        y: f32,
        vx: f32,
        vy: f32,
        held: bool,
    },
}

#[derive(Default)]
pub struct Pad {
    pub pos: [f32; 2],
    vel: [f32; 2],
    held: bool,
}
impl Pad {
    fn tick(&mut self, dt: f32) {
        if self.held {
            return;
        }
        for i in 0..2 {
            self.vel[i] += (-self.pos[i] * 3.2 - 1.7 * self.vel[i]) * dt;
            self.pos[i] += self.vel[i] * dt;
            if self.pos[i].abs() > 1. {
                self.pos[i] = self.pos[i].signum();
                self.vel[i] *= -0.72;
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Held {
    velocity: u8,
    pressure: u8,
    down: bool,
}
#[derive(Default)]
struct Arp {
    phase: f32,
    cursor: usize,
    sounding: Option<(u8, u8)>,
}

pub struct Engine {
    rate: f32,
    frame: u64,
    control: usize,
    pub performance: Performance,
    pub pad: Pad,
    pool: [Voice; POLYPHONY],
    tables: osc::Tables,
    inserts: [Insert; LAYERS],
    master: Master,
    rotation: usize,
    prior: [Option<u8>; LAYERS],
    held: [[Held; 128]; OWNERS],
    has_held: bool,
    sustain: [bool; OWNERS],
    channels: [ChannelExpression; OWNERS],
    arp: Arp,
    amp_smoothing: f32,
}

impl Engine {
    pub fn new(rate: u32, performance: Performance) -> Self {
        let rate = rate as f32;
        Self {
            rate,
            frame: 0,
            control: 0,
            performance,
            pad: Pad::default(),
            pool: std::array::from_fn(Voice::new),
            tables: osc::Tables::new(
                cfg!(all(target_arch = "aarch64", target_feature = "neon"))
                    && !ladder::Ladder::oversamples(rate),
            ),
            inserts: std::array::from_fn(|_| Insert::new(rate)),
            master: Master::new(rate),
            rotation: 0,
            prior: [None; LAYERS],
            held: [[Held::default(); 128]; OWNERS],
            has_held: false,
            sustain: [false; OWNERS],
            channels: [ChannelExpression::default(); OWNERS],
            arp: Arp::default(),
            amp_smoothing: 1. - (-1. / (rate * 0.0018)).exp(),
        }
    }

    pub fn apply(&mut self, next: Performance, reset: bool) {
        let previous = self.performance;
        let arp_changed = previous.arp != next.arp;
        if arp_changed || reset {
            self.release_all();
            self.arp = Arp::default();
        }
        if reset || previous.rotate != next.rotate {
            self.rotation = 0;
        }
        if reset {
            self.held = [[Held::default(); 128]; OWNERS];
            self.has_held = false;
            self.prior = [None; LAYERS];
            self.pad = Pad::default();
        }
        for (i, layer) in next.layers.iter().enumerate() {
            if previous.layers[i].on && !layer.on {
                for voice in &mut self.pool {
                    if voice.active && voice.layer == i && (voice.gate || voice.sustained) {
                        voice.release();
                    }
                }
            }
        }
        self.performance = next;
    }

    fn release_all(&mut self) {
        for voice in &mut self.pool {
            if voice.active && (voice.gate || voice.sustained) {
                voice.release();
            }
        }
    }

    fn trigger(&mut self, owner: u8, note: u8, velocity: u8) {
        let mut layers = [0; LAYERS];
        let mut count = 0;
        for (i, layer) in self.performance.layers.iter().enumerate() {
            if layer.on {
                layers[count] = i;
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        let chosen = if self.performance.rotate == 0 {
            count
        } else {
            1
        };
        if self.performance.rotate == 2 {
            self.rotation = (self.frame as usize ^ self.rotation.wrapping_mul(1_664_525))
                .wrapping_add(1_013_904_223);
        }
        for step in 0..chosen {
            let layer = layers[if chosen == count {
                step
            } else {
                self.rotation % count
            }];
            let voice = self
                .pool
                .iter_mut()
                .min_by(|a, b| {
                    let order = |v: &Voice| {
                        if !v.active && v.layer == layer {
                            0
                        } else if !v.active {
                            1
                        } else if v.layer == layer && v.note == note && v.owner == owner && !v.gate
                        {
                            2
                        } else if !v.gate && !v.sustained {
                            3
                        } else {
                            4
                        }
                    };
                    order(a).cmp(&order(b)).then_with(|| {
                        if a.active && b.active && !a.gate && !b.gate {
                            a.level.total_cmp(&b.level)
                        } else {
                            a.start.cmp(&b.start)
                        }
                    })
                })
                .expect("voice pool is nonempty");
            let program = &self.performance.layers[layer];
            let from = self.prior[layer].unwrap_or(note) as f32;
            voice.start(
                Trigger {
                    layer,
                    note,
                    velocity,
                    owner,
                    frame: self.frame,
                    previous_note: from,
                },
                program,
                self.rate,
            );
            voice.update(
                &self.performance,
                &self.pad,
                self.rate,
                self.frame,
                self.channels[owner as usize],
                self.held[owner as usize][note as usize].pressure,
            );
            self.prior[layer] = Some(note);
        }
        if self.performance.rotate == 1 {
            self.rotation = self.rotation.wrapping_add(1);
        }
    }

    fn release_note(&mut self, owner: u8, note: u8, pedal: bool) {
        for voice in &mut self.pool {
            if voice.active && voice.owner == owner && voice.note == note && voice.gate {
                if pedal {
                    voice.gate = false;
                    voice.sustained = true;
                } else {
                    voice.release();
                }
            }
        }
    }

    pub fn event(&mut self, event: Event) {
        let held_changed = matches!(
            event,
            Event::NoteOn { .. }
                | Event::NoteOff { .. }
                | Event::Sustain { on: false, .. }
                | Event::ReleaseOwner(_)
                | Event::Panic
        );
        match event {
            Event::NoteOn {
                owner,
                note,
                velocity,
            } if velocity > 0 => {
                let held = &mut self.held[owner as usize][note as usize];
                let retrigger = held.down;
                *held = Held {
                    velocity,
                    pressure: 0,
                    down: true,
                };
                if self.performance.arp == 0 {
                    if retrigger {
                        self.release_note(owner, note, false);
                    }
                    self.trigger(owner, note, velocity);
                }
            }
            Event::NoteOff { owner, note } | Event::NoteOn { owner, note, .. } => {
                let pedal = self.sustain[owner as usize];
                let held = &mut self.held[owner as usize][note as usize];
                held.down = false;
                held.pressure = 0;
                if !pedal {
                    held.velocity = 0;
                }
                if self.performance.arp == 0 {
                    self.release_note(owner, note, pedal);
                }
            }
            Event::Sustain { owner, on } => {
                self.sustain[owner as usize] = on;
                if !on {
                    for held in &mut self.held[owner as usize] {
                        if !held.down {
                            held.velocity = 0;
                        }
                    }
                    for v in &mut self.pool {
                        if v.active && v.owner == owner && v.sustained {
                            v.release();
                        }
                    }
                }
            }
            Event::Bend { owner, value } => self.channels[owner as usize].bend = value * 2.,
            Event::Wheel { owner, value } => self.channels[owner as usize].wheel = value,
            Event::PolyPressure { owner, note, value } => {
                let held = &mut self.held[owner as usize][note as usize];
                if held.down {
                    held.pressure = value.min(127);
                }
            }
            Event::ChannelPressure { owner, value } => {
                self.channels[owner as usize].pressure = value.min(127);
            }
            Event::ReleaseOwner(owner) => {
                self.held[owner as usize] = [Held::default(); 128];
                self.sustain[owner as usize] = false;
                self.channels[owner as usize] = ChannelExpression::default();
                if self.arp.sounding.is_some_and(|(source, _)| source == owner) {
                    self.arp.sounding = None;
                }
                for voice in &mut self.pool {
                    if voice.active && voice.owner == owner && (voice.gate || voice.sustained) {
                        voice.release();
                    }
                }
            }
            Event::Panic => {
                self.pool = std::array::from_fn(Voice::new);
                self.held = [[Held::default(); 128]; OWNERS];
                self.arp = Arp::default();
                self.sustain = [false; OWNERS];
                self.channels = [ChannelExpression::default(); OWNERS];
                self.inserts.iter_mut().for_each(Insert::clear);
                self.master.clear();
            }
            Event::Pad { x, y, vx, vy, held } => {
                self.pad.pos = [x, y];
                self.pad.vel = [vx, vy];
                self.pad.held = held;
            }
        }
        if held_changed {
            self.has_held = self.held.iter().flatten().any(|note| note.velocity > 0);
        }
    }

    fn arpeggiate(&mut self, dt: f32) {
        if !self.has_held {
            if let Some((owner, note)) = self.arp.sounding.take() {
                self.release_note(owner, note, false);
            }
            self.arp = Arp::default();
            return;
        }
        self.arp.phase += dt * self.performance.bpm() / 30.;
        if self.arp.phase >= 0.57
            && let Some((owner, note)) = self.arp.sounding.take()
        {
            self.release_note(owner, note, false);
        }
        if self.arp.phase < 1. && self.arp.cursor != 0 {
            return;
        }
        self.arp.phase = self.arp.phase.fract();

        let mut notes = [(0, 0, 0); 128];
        let mut len = 0;
        for n in 0..128 {
            if let Some((owner, held)) = self
                .held
                .iter()
                .enumerate()
                .map(|(i, h)| (i, h[n]))
                .find(|(_, h)| h.velocity > 0)
            {
                notes[len] = (owner as u8, n as u8, held.velocity);
                len += 1;
            }
        }
        if len == 0 {
            self.arp = Arp::default();
            return;
        }
        let step = self.arp.cursor;
        let i = match self.performance.arp {
            2 => len - 1 - step % len,
            3 if len > 1 => {
                let period = 2 * len - 2;
                let pos = step % period;
                pos.min(period - pos)
            }
            _ => step % len,
        };
        let (owner, note, velocity) = notes[i];
        self.trigger(owner, note, velocity);
        self.arp.sounding = Some((owner, note));
        self.arp.cursor = step.wrapping_add(1);
    }

    pub fn render(&mut self) -> [f32; 2] {
        if self.control == 0 {
            let dt = CONTROL as f32 / self.rate;
            self.pad.tick(dt);
            if self.performance.arp > 0 {
                self.arpeggiate(dt);
            }
            for voice in &mut self.pool {
                if voice.active {
                    voice.update(
                        &self.performance,
                        &self.pad,
                        self.rate,
                        self.frame,
                        self.channels[voice.owner as usize],
                        self.held[voice.owner as usize][voice.note as usize].pressure,
                    );
                }
            }
        }
        self.frame += 1;
        self.control = (self.control + 1) % CONTROL;
        let mut mix = [[0.; 2]; LAYERS];
        let mut mix_voice = |layer: usize, signal: [f32; 2]| {
            for (bin, sample) in mix[layer].iter_mut().zip(signal) {
                *bin += sample * 0.34;
            }
        };
        let render_voice = |voice: &mut Voice| {
            voice.tick(
                &self.performance.layers[voice.layer],
                &self.tables,
                self.amp_smoothing,
            )
        };
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        {
            let (pairs, rest) = self.pool.as_chunks_mut::<2>();
            for [a, b] in pairs {
                if let Some([left, right]) = Voice::tick_pair(
                    a,
                    b,
                    &self.performance.layers,
                    &self.tables,
                    self.amp_smoothing,
                ) {
                    mix_voice(a.layer, left);
                    mix_voice(b.layer, right);
                } else {
                    for voice in [a, b] {
                        if voice.active {
                            mix_voice(voice.layer, render_voice(voice));
                        }
                    }
                }
            }
            for voice in rest {
                if voice.active {
                    mix_voice(voice.layer, render_voice(voice));
                }
            }
        }
        #[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
        for voice in &mut self.pool {
            if voice.active {
                mix_voice(voice.layer, render_voice(voice));
            }
        }
        let mut output = [0.; 2];
        let bpm = self.performance.bpm();
        for (i, insert) in self.inserts.iter_mut().enumerate() {
            let layer = &self.performance.layers[i];
            let wet = insert.tick(mix[i], layer.chorus, layer.delay, bpm);
            for (bin, sample) in output.iter_mut().zip(wet) {
                *bin += sample;
            }
        }
        self.master.tick(
            output,
            self.performance.reverb,
            self.performance.tone,
            self.performance.volume,
        )
    }

    pub fn voices(&self) -> usize {
        self.pool.iter().filter(|v| v.active).count()
    }
    pub fn keys(&self) -> [u32; 4] {
        self.key_states().0
    }

    pub fn key_states(&self) -> ([u32; 4], [u32; 4]) {
        let mut local = [0; 4];
        let mut midi = [0; 4];
        for (owner, held) in self.held.iter().enumerate() {
            let mask = if owner == 0 { &mut local } else { &mut midi };
            for (n, key) in held.iter().enumerate() {
                if key.down {
                    mask[n / 32] |= 1 << (n % 32);
                }
            }
        }
        (std::array::from_fn(|i| local[i] | midi[i]), midi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(engine: &mut Engine, note: u8, velocity: u8) {
        engine.event(Event::NoteOn {
            owner: 0,
            note,
            velocity,
        });
    }
    fn run(engine: &mut Engine, frames: usize) -> f32 {
        (0..frames).fold(0.0_f32, |peak, _| {
            let [a, b] = engine.render();
            assert!(a.is_finite() && b.is_finite());
            peak.max(a.abs()).max(b.abs())
        })
    }

    #[test]
    fn every_factory_performance_plays_and_releases() {
        for i in 0..patch::PRESETS.len() {
            let patch = Performance::factory(i as u8).unwrap();
            assert!(patch.validate());
            let mut engine = Engine::new(48_000, patch);
            assert_eq!(run(&mut engine, 256), 0.);
            for key in [48, 55, 60, 63] {
                note(&mut engine, key, 108);
            }
            assert!(run(&mut engine, 8_000) > 0.005, "silent preset {i}");
            assert!(engine.voices() > 0);
            for key in [48, 55, 60, 63] {
                note(&mut engine, key, 0);
            }
            run(&mut engine, 210_000);
            assert_eq!(engine.voices(), 0, "stuck preset {i}");
            assert_eq!(engine.keys(), [0; 4]);
        }
    }

    #[test]
    fn cycle_and_stack_assign_expected_layers() {
        let mut engine = Engine::new(48_000, Performance::factory(3).unwrap());
        for i in 0..5 {
            note(&mut engine, 60 + i, 90);
        }
        for v in engine.pool.iter().filter(|v| v.active) {
            assert_eq!(v.layer, (v.note as usize - 60) % 4);
        }
        assert_eq!(engine.voices(), 5);
        let mut patch = engine.performance;
        patch.rotate = 0;
        engine.apply(patch, true);
        note(&mut engine, 72, 127);
        assert_eq!(
            engine
                .pool
                .iter()
                .filter(|v| v.gate && v.note == 72)
                .count(),
            4
        );
    }

    #[test]
    fn voice_pool_caps_polyphony_and_stays_finite_under_modulation() {
        let mut patch = Performance::factory(3).unwrap();
        patch.rotate = 0;
        for layer in &mut patch.layers {
            layer.motion = true;
            layer.drive = 1.;
            layer.xmod = 1.;
            layer.filters[0].resonance = 1.;
            layer.filters[1].resonance = 1.;
        }
        let mut engine = Engine::new(48_000, patch);
        for key in 40..70 {
            note(&mut engine, key, 127);
        }
        engine.event(Event::Pad {
            x: 0.6,
            y: 0.9,
            vx: 8.,
            vy: -8.,
            held: false,
        });
        assert!(run(&mut engine, 10_000) > 0.01);
        assert_eq!(engine.voices(), POLYPHONY);
        assert!(engine.pad.pos.iter().all(|v| v.abs() <= 1.));
        engine.event(Event::Panic);
        assert_eq!(engine.voices(), 0);
    }

    #[test]
    fn patch_edits_validate_indexes_and_round_trip() {
        let mut patch = Performance::default();
        patch.edit("layers.0.lanes.2.length", 0.).unwrap();
        patch.edit("layers.0.lanes.2.7", 0.92).unwrap();
        patch.edit("layers.0.oscillators.3.wave", 1.).unwrap();
        assert_eq!(patch.layers[0].lanes[2].length, 1);
        assert_eq!(patch.layers[0].lanes[2].steps[7], 0.92);
        assert_eq!(patch.layers[0].oscillators[3].wave, 6);
        assert!(patch.edit("layers.4.oscillators.3.wave", 0.).is_err());
        assert!(patch.edit("volume", f32::NAN).is_err());
        let copy: Performance =
            serde_json::from_str(&serde_json::to_string(&patch).unwrap()).unwrap();
        assert!(copy.validate());
        assert_eq!(patch, copy);
    }

    #[test]
    fn filter_edits_keep_legacy_ids_and_serialize_each_ladder_slope() {
        let mut patch = Performance::default();
        let a = "layers.0.filters.0.kind";
        let b = "layers.0.filters.1.kind";
        for id in 0..=patch::LADDER_12 {
            patch
                .edit(a, f32::from(id) / f32::from(patch::LADDER_12))
                .unwrap();
            assert_eq!(patch.layers[0].filters[0].kind, id);
            assert!(patch.validate());
        }
        patch.edit(b, 0.).unwrap();
        let saved = serde_json::to_string(&patch).unwrap();
        let restored: Performance = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            restored.layers[0].filters.map(|filter| filter.kind),
            [patch::LADDER_12, patch::LADDER_24]
        );
        assert_eq!(restored, patch);
        assert!(restored.validate());
    }

    #[test]
    fn poly_pressure_changes_only_the_matching_note_and_channel() {
        let mut patch = Performance::default();
        patch.layers[0].drift = 0.;
        patch.layers[0].envelopes[0].sustain = 1.;
        patch.layers[0].routes = [patch::Route::default(); 6];
        patch.layers[0].routes[0] = patch::Route {
            source: patch::POLY_AFTERTOUCH,
            target: 4,
            amount: 1.,
        };
        let mut engine = Engine::new(48_000, patch);
        for (owner, note) in [(1, 60), (1, 64), (2, 60)] {
            engine.event(Event::NoteOn {
                owner,
                note,
                velocity: 100,
            });
        }
        engine.event(Event::PolyPressure {
            owner: 1,
            note: 60,
            value: 127,
        });
        run(&mut engine, 3_000);
        let level = levels(&engine);
        assert!(level[0] > level[1] * 1.9);
        assert_eq!(level[1], level[2]);

        engine.event(Event::NoteOff { owner: 1, note: 60 });
        engine.event(Event::PolyPressure {
            owner: 1,
            note: 60,
            value: 127,
        });
        engine.event(Event::NoteOn {
            owner: 1,
            note: 60,
            velocity: 100,
        });
        assert_eq!(engine.held[1][60].pressure, 0);
        run(&mut engine, 4_000);
        let level = levels(&engine);
        assert!((level[0] - level[1]).abs() < 0.0001);
    }

    #[test]
    fn channel_pressure_changes_all_notes_on_that_channel() {
        let mut patch = Performance::default();
        patch.layers[0].drift = 0.;
        patch.layers[0].routes = [patch::Route::default(); 6];
        patch.layers[0].routes[0] = patch::Route {
            source: patch::CHANNEL_AFTERTOUCH,
            target: 4,
            amount: 1.,
        };
        let mut engine = Engine::new(48_000, patch);
        for (owner, note) in [(1, 60), (1, 64), (2, 60)] {
            engine.event(Event::NoteOn {
                owner,
                note,
                velocity: 100,
            });
        }
        engine.event(Event::ChannelPressure {
            owner: 1,
            value: 127,
        });
        run(&mut engine, 4_000);
        let level = levels(&engine);
        assert_eq!(level[0], level[1]);
        assert!(level[0] > level[2] * 1.9);
    }

    fn levels(engine: &Engine) -> [f32; 3] {
        [(1, 60), (1, 64), (2, 60)].map(|(owner, note)| {
            engine
                .pool
                .iter()
                .find(|v| v.gate && v.owner == owner && v.note == note)
                .unwrap()
                .level
        })
    }

    #[test]
    fn midi_key_mask_excludes_local_only_keys() {
        let mut engine = Engine::new(48_000, Performance::default());
        note(&mut engine, 60, 90);
        note(&mut engine, 67, 90);
        engine.event(Event::NoteOn {
            owner: 2,
            note: 60,
            velocity: 90,
        });
        let (all, midi) = engine.key_states();
        assert_eq!(all, [0, 1 << 28, 1 << 3, 0]);
        assert_eq!(midi, [0, 1 << 28, 0, 0]);
        engine.event(Event::NoteOff { owner: 0, note: 60 });
        assert_eq!(engine.key_states(), (all, midi));
        engine.event(Event::NoteOff { owner: 2, note: 60 });
        assert_eq!(engine.key_states(), ([0, 0, 1 << 3, 0], [0; 4]));
    }

    #[test]
    fn aftertouch_sources_append_to_existing_patch_ids() {
        let mut patch = Performance::default();
        let existing = patch.layers[0].routes[0];
        for id in [15, patch::POLY_AFTERTOUCH, patch::CHANNEL_AFTERTOUCH] {
            patch
                .edit("layers.0.routes.1.source", f32::from(id) / 17.)
                .unwrap();
            let copy: Performance =
                serde_json::from_str(&serde_json::to_string(&patch).unwrap()).unwrap();
            assert!(copy.validate());
            assert_eq!(copy.layers[0].routes[1].source, id);
            assert_eq!(copy.layers[0].routes[0], existing);
        }
    }

    #[test]
    fn sustain_and_blur_release_only_the_matching_input() {
        let mut engine = Engine::new(48_000, Performance::default());
        engine.event(Event::Sustain { owner: 0, on: true });
        note(&mut engine, 60, 90);
        engine.event(Event::NoteOn {
            owner: 1,
            note: 60,
            velocity: 90,
        });
        note(&mut engine, 60, 0);
        assert!(engine.pool.iter().any(|v| v.owner == 0 && v.sustained));
        engine.event(Event::ReleaseOwner(0));
        assert!(!engine.pool.iter().any(|v| v.owner == 0 && v.sustained));
        assert!(engine.pool.iter().any(|v| v.owner == 1 && v.gate));
        assert_ne!(engine.keys()[1] & (1 << 28), 0);
    }
}
