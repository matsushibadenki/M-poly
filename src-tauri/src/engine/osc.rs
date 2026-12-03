use std::f32::consts::TAU;

const SIZE: usize = 512;
const BANDS: usize = 9;
type Cycle = [f32; SIZE + 1];

pub struct Tables(Vec<[Cycle; 4]>);
impl Tables {
    pub fn new() -> Self {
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
        Self(bands)
    }

    fn read(&self, phase: f32, step: f32, shape: f32) -> f32 {
        let band = ((step * 256.).log2().ceil() as usize).min(BANDS - 1);
        let position = phase * SIZE as f32;
        let index = (position as usize).min(SIZE - 1);
        let blend = position - index as f32;
        let scan = shape * 3.;
        let frame = (scan as usize).min(2);
        let read_frame = |table: &Cycle| table[index] + blend * (table[index + 1] - table[index]);
        let a = read_frame(&self.0[band][frame]);
        a + (scan - frame as f32) * (read_frame(&self.0[band][frame + 1]) - a)
    }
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

pub fn sample(wave: u8, phase: f32, step: f32, shape: f32, tables: &Tables) -> f32 {
    let saw = |p| 2. * p - 1. - blep(p, step);
    let pulse = || {
        let width = 0.09 + 0.82 * shape;
        let edge = (phase - width).rem_euclid(1.);
        (if phase < width { 1. } else { -1. }) + blep(phase, step)
            - blep(edge, step)
            - (2. * width - 1.)
    };
    match wave {
        0 => saw(phase),
        1 => pulse(),
        2 => 1. - 4. * (phase - 0.5).abs(),
        3 => (phase * TAU).sin(),
        4 => tables.read(phase, step, shape),
        5 => {
            let gain = 1.0 + shape * 4.0;
            let fold = |p: f32| ((p * TAU).sin() * gain).sin();
            0.5 * (fold(phase) + fold(phase + 0.5 * step))
        }
        _ => 0.58 * saw(phase) + 0.42 * pulse(),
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
