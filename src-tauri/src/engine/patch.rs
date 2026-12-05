use serde::{Deserialize, Serialize};

pub const LAYERS: usize = 4;
pub const STEPS: usize = 8;
pub const POLY_AFTERTOUCH: u8 = 16;
pub const CHANNEL_AFTERTOUCH: u8 = 17;
pub const PRESETS: [&str; 6] = [
    "Voltage Drift",
    "Copper Ladder",
    "Glass Current",
    "Four Corners",
    "Velvet Bloom",
    "Circuit Steps",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Oscillator {
    pub on: bool,
    pub wave: u8,
    pub level: f32,
    pub tune: f32,
    pub fine: f32,
    pub shape: f32,
    pub balance: f32,
    pub sync: bool,
}
impl Default for Oscillator {
    fn default() -> Self {
        Self {
            on: true,
            wave: 0,
            level: 0.65,
            tune: 0.5,
            fine: 0.5,
            shape: 0.5,
            balance: 0.35,
            sync: false,
        }
    }
}

// Model IDs are persisted in saved performances. Keep existing IDs stable.
pub const LADDER_24: u8 = 0;
pub const LADDER_12: u8 = 5;

pub fn is_ladder(model: u8) -> bool {
    matches!(model, LADDER_24 | LADDER_12)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub kind: u8,
    pub cutoff: f32,
    pub resonance: f32,
    pub env: f32,
    pub keytrack: f32,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            kind: LADDER_24,
            cutoff: 0.63,
            resonance: 0.25,
            env: 0.63,
            keytrack: 0.3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Envelope {
    pub delay: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub curve: u8,
    pub looping: bool,
}
impl Default for Envelope {
    fn default() -> Self {
        Self {
            delay: 0.,
            attack: 0.06,
            hold: 0.,
            decay: 0.32,
            sustain: 0.72,
            release: 0.24,
            curve: 0,
            looping: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lfo {
    pub wave: u8,
    pub rate: f32,
    pub depth: f32,
}
impl Default for Lfo {
    fn default() -> Self {
        Self {
            wave: 0,
            rate: 0.25,
            depth: 0.12,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    pub source: u8,
    pub target: u8,
    pub amount: f32,
}
impl Default for Route {
    fn default() -> Self {
        Self {
            source: 0,
            target: 0,
            amount: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lane {
    pub length: u8,
    pub steps: [f32; STEPS],
}
impl Default for Lane {
    fn default() -> Self {
        Self {
            length: STEPS as u8,
            steps: [0.5; STEPS],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub on: bool,
    pub level: f32,
    pub pan: f32,
    pub drift: f32,
    pub glide: f32,
    pub drive: f32,
    pub chorus: f32,
    pub delay: f32,
    pub noise: f32,
    pub ring: f32,
    pub xmod: f32,
    pub series: bool,
    pub motion: bool,
    pub vca: u8,
    pub oscillators: [Oscillator; 4],
    pub filters: [Filter; 2],
    pub envelopes: [Envelope; 4],
    pub lfos: [Lfo; 5],
    pub routes: [Route; 6],
    pub lanes: [Lane; 4],
}
impl Default for Layer {
    fn default() -> Self {
        let osc = Oscillator::default();
        let envelope = Envelope::default();
        let lfo = Lfo::default();
        Self {
            on: false,
            level: 0.80,
            pan: 0.5,
            drift: 0.48,
            glide: 0.,
            drive: 0.25,
            chorus: 0.16,
            delay: 0.10,
            noise: 0.015,
            ring: 0.,
            xmod: 0.,
            series: false,
            motion: false,
            vca: 1,
            oscillators: [
                osc,
                Oscillator {
                    wave: 1,
                    level: 0.44,
                    fine: 0.62,
                    balance: 0.58,
                    ..osc
                },
                Oscillator {
                    wave: 2,
                    level: 0.18,
                    tune: 0.25,
                    balance: 0.12,
                    ..osc
                },
                Oscillator {
                    on: false,
                    wave: 4,
                    level: 0.28,
                    tune: 0.75,
                    balance: 0.82,
                    ..osc
                },
            ],
            filters: [
                Filter::default(),
                Filter {
                    kind: 1,
                    cutoff: 0.72,
                    resonance: 0.14,
                    env: 0.52,
                    ..Filter::default()
                },
            ],
            envelopes: [
                envelope,
                Envelope {
                    attack: 0.04,
                    decay: 0.36,
                    sustain: 0.25,
                    ..envelope
                },
                envelope,
                envelope,
            ],
            lfos: [
                lfo,
                Lfo {
                    wave: 1,
                    rate: 0.42,
                    depth: 0.08,
                },
                lfo,
                lfo,
                lfo,
            ],
            routes: [
                Route {
                    source: 1,
                    target: 1,
                    amount: 0.67,
                },
                Route {
                    source: 2,
                    target: 3,
                    amount: 0.55,
                },
                Route::default(),
                Route::default(),
                Route::default(),
                Route::default(),
            ],
            lanes: [
                Lane::default(),
                Lane {
                    length: 5,
                    steps: [0.5, 0.42, 0.59, 0.5, 0.67, 0.5, 0.5, 0.5],
                },
                Lane {
                    length: 7,
                    steps: [0.65, 0.40, 0.52, 0.62, 0.33, 0.74, 0.46, 0.5],
                },
                Lane {
                    length: 3,
                    steps: [0.39, 0.66, 0.51, 0.5, 0.5, 0.5, 0.5, 0.5],
                },
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Performance {
    pub preset: u8,
    pub volume: f32,
    pub reverb: f32,
    pub tone: f32,
    pub bpm: f32,
    pub rotate: u8,
    pub arp: u8,
    pub xy: f32,
    pub layers: [Layer; LAYERS],
}
impl Default for Performance {
    fn default() -> Self {
        Self::factory(0).expect("default factory sound exists")
    }
}
impl Performance {
    pub fn factory(index: u8) -> Option<Self> {
        PRESETS.get(index as usize)?;
        let mut layers = [Layer::default(); LAYERS];
        layers[0].on = true;
        let mut perf = Self {
            preset: index,
            volume: 0.72,
            reverb: 0.19,
            tone: 0.5,
            bpm: 0.4,
            rotate: 0,
            arp: 0,
            xy: 0.42,
            layers,
        };
        let a = &mut perf.layers[0];
        match index {
            1 => {
                a.filters[0].cutoff = 0.46;
                a.filters[0].resonance = 0.64;
                a.oscillators[1].tune = 0.25;
                a.oscillators[1].wave = 0;
                a.oscillators[2].shape = 0.23;
                a.drive = 0.55;
                a.chorus = 0.02;
                a.delay = 0.03;
            }
            2 => {
                a.oscillators[0].wave = 4;
                a.oscillators[1].wave = 5;
                a.oscillators[1].shape = 0.43;
                a.oscillators[3].on = true;
                a.oscillators[3].wave = 3;
                a.ring = 0.15;
                a.filters[0].cutoff = 0.76;
                a.envelopes[0].release = 0.41;
                a.delay = 0.30;
            }
            3 => {
                perf.rotate = 1;
                for (i, layer) in perf.layers.iter_mut().enumerate() {
                    layer.on = true;
                    layer.pan = [0.26, 0.72, 0.42, 0.63][i];
                    layer.oscillators[0].wave = [0, 4, 2, 5][i];
                    layer.filters[0].kind = [0, 3, 1, 2][i];
                    layer.filters[0].cutoff = [0.55, 0.60, 0.78, 0.65][i];
                    layer.delay = 0.2;
                }
            }
            4 => {
                a.envelopes[0].attack = 0.46;
                a.envelopes[0].release = 0.57;
                a.filters[0].cutoff = 0.57;
                a.chorus = 0.44;
                a.pan = 0.31;
                perf.layers[1] = *a;
                let b = &mut perf.layers[1];
                b.pan = 0.69;
                b.oscillators[0].wave = 4;
                b.oscillators[0].fine = 0.73;
                b.level = 0.47;
                perf.reverb = 0.37;
            }
            5 => {
                a.motion = true;
                a.series = true;
                a.filters[0].kind = 2;
                a.filters[0].cutoff = 0.35;
                a.filters[1].cutoff = 0.63;
                a.oscillators[1].sync = true;
                a.oscillators[1].tune = 0.63;
                a.xmod = 0.12;
                a.delay = 0.27;
                a.envelopes[0].release = 0.17;
                perf.arp = 1;
            }
            _ => {}
        }
        Some(perf)
    }
    pub fn bpm(&self) -> f32 {
        40.0 + self.bpm * 200.0
    }

    pub fn edit(&mut self, path: &str, value: f32) -> Result<(), &'static str> {
        if !value.is_finite() {
            return Err("Invalid parameter value");
        }
        let value = value.clamp(0., 1.);
        let flag = value >= 0.5;
        let mut parts = path.split('.');
        let Some(section) = parts.next() else {
            return Err("Unknown parameter");
        };
        let index = |part: Option<&str>, len| {
            part.and_then(|s| s.parse::<usize>().ok())
                .filter(|&i| i < len)
                .ok_or("Invalid index")
        };
        let choice = |max| (value * max as f32).round() as u8;
        match (
            section,
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) {
            ("volume", None, None, None, None, None) => self.volume = value,
            ("reverb", None, None, None, None, None) => self.reverb = value,
            ("tone", None, None, None, None, None) => self.tone = value,
            ("bpm", None, None, None, None, None) => self.bpm = value,
            ("xy", None, None, None, None, None) => self.xy = value,
            ("rotate", None, None, None, None, None) => self.rotate = choice(2),
            ("arp", None, None, None, None, None) => self.arp = choice(3),
            ("layers", layer, Some(field), unit, param, None) => {
                let layer = &mut self.layers[index(layer, LAYERS)?];
                match (field, unit, param) {
                    ("on", None, None) => layer.on = flag,
                    ("level", None, None) => layer.level = value,
                    ("pan", None, None) => layer.pan = value,
                    ("drift", None, None) => layer.drift = value,
                    ("glide", None, None) => layer.glide = value,
                    ("drive", None, None) => layer.drive = value,
                    ("chorus", None, None) => layer.chorus = value,
                    ("delay", None, None) => layer.delay = value,
                    ("noise", None, None) => layer.noise = value,
                    ("ring", None, None) => layer.ring = value,
                    ("xmod", None, None) => layer.xmod = value,
                    ("series", None, None) => layer.series = flag,
                    ("motion", None, None) => layer.motion = flag,
                    ("vca", None, None) => layer.vca = choice(2),
                    ("oscillators", unit, Some(param)) => {
                        let osc = &mut layer.oscillators[index(unit, 4)?];
                        match param {
                            "on" => osc.on = flag,
                            "sync" => osc.sync = flag,
                            "wave" => osc.wave = choice(6),
                            "level" => osc.level = value,
                            "tune" => osc.tune = value,
                            "fine" => osc.fine = value,
                            "shape" => osc.shape = value,
                            "balance" => osc.balance = value,
                            _ => return Err("Unknown oscillator parameter"),
                        }
                    }
                    ("filters", unit, Some(param)) => {
                        let filter = &mut layer.filters[index(unit, 2)?];
                        match param {
                            "kind" => filter.kind = choice(LADDER_12),
                            "cutoff" => filter.cutoff = value,
                            "resonance" => filter.resonance = value,
                            "env" => filter.env = value,
                            "keytrack" => filter.keytrack = value,
                            _ => return Err("Unknown filter parameter"),
                        }
                    }
                    ("envelopes", unit, Some(param)) => {
                        let env = &mut layer.envelopes[index(unit, 4)?];
                        match param {
                            "delay" => env.delay = value,
                            "attack" => env.attack = value,
                            "hold" => env.hold = value,
                            "decay" => env.decay = value,
                            "sustain" => env.sustain = value,
                            "release" => env.release = value,
                            "curve" => env.curve = choice(2),
                            "looping" => env.looping = flag,
                            _ => return Err("Unknown envelope parameter"),
                        }
                    }
                    ("lfos", unit, Some(param)) => {
                        let lfo = &mut layer.lfos[index(unit, 5)?];
                        match param {
                            "wave" => lfo.wave = choice(3),
                            "rate" => lfo.rate = value,
                            "depth" => lfo.depth = value,
                            _ => return Err("Unknown LFO parameter"),
                        }
                    }
                    ("routes", unit, Some(param)) => {
                        let route = &mut layer.routes[index(unit, 6)?];
                        match param {
                            "source" => route.source = choice(CHANNEL_AFTERTOUCH),
                            "target" => route.target = choice(7),
                            "amount" => route.amount = value,
                            _ => return Err("Unknown route parameter"),
                        }
                    }
                    ("lanes", unit, Some(param)) => {
                        let lane = &mut layer.lanes[index(unit, 4)?];
                        if param == "length" {
                            lane.length = 1 + choice(7);
                        } else {
                            lane.steps[index(Some(param), STEPS)?] = value;
                        }
                    }
                    _ => return Err("Unknown layer parameter"),
                }
            }
            _ => return Err("Unknown parameter"),
        }
        Ok(())
    }

    pub fn validate(&self) -> bool {
        let unit = |value: f32| (0.0..=1.0).contains(&value);
        let all = |values: &[f32]| values.iter().copied().all(unit);
        (self.preset as usize) < PRESETS.len()
            && self.rotate <= 2
            && self.arp <= 3
            && all(&[self.volume, self.reverb, self.tone, self.bpm, self.xy])
            && self.layers.iter().all(|l| {
                l.vca <= 2
                    && all(&[
                        l.level, l.pan, l.drift, l.glide, l.drive, l.chorus, l.delay, l.noise,
                        l.ring, l.xmod,
                    ])
                    && l.oscillators
                        .iter()
                        .all(|o| o.wave <= 6 && all(&[o.level, o.tune, o.fine, o.shape, o.balance]))
                    && l.filters.iter().all(|f| {
                        f.kind <= LADDER_12 && all(&[f.cutoff, f.resonance, f.env, f.keytrack])
                    })
                    && l.envelopes.iter().all(|e| {
                        e.curve <= 2
                            && all(&[e.delay, e.attack, e.hold, e.decay, e.sustain, e.release])
                    })
                    && l.lfos
                        .iter()
                        .all(|l| l.wave <= 3 && all(&[l.rate, l.depth]))
                    && l.routes
                        .iter()
                        .all(|r| r.source <= CHANNEL_AFTERTOUCH && r.target <= 7 && unit(r.amount))
                    && l.lanes
                        .iter()
                        .all(|l| (1..=8).contains(&l.length) && all(&l.steps))
            })
    }
}
