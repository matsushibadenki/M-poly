use std::f32::consts::TAU;

struct Line {
    samples: Vec<[f32; 2]>,
    cursor: usize,
    available: usize,
}
impl Line {
    fn new(length: usize) -> Self {
        Self {
            samples: vec![[0.; 2]; length],
            cursor: 0,
            available: 0,
        }
    }
    fn at(&self, delay: usize, channel: usize) -> f32 {
        if delay > self.available {
            return 0.;
        }
        let index = if delay <= self.cursor {
            self.cursor - delay
        } else {
            self.samples.len() - (delay - self.cursor)
        };
        self.samples[index][channel]
    }
    fn frac(&self, delay: f32, channel: usize) -> f32 {
        let n = delay as usize;
        let a = self.at(n, channel);
        a + delay.fract() * (self.at(n + 1, channel) - a)
    }
    fn clear(&mut self) {
        self.available = 0;
    }
    fn write(&mut self, frame: [f32; 2]) {
        self.samples[self.cursor] = frame;
        self.cursor += 1;
        self.available = (self.available + 1).min(self.samples.len() - 1);
        if self.cursor == self.samples.len() {
            self.cursor = 0;
        }
    }
}

pub struct Insert {
    chorus: Line,
    echo: Line,
    phase: f32,
    tap: f32,
    rate: f32,
}
impl Insert {
    pub fn new(rate: f32) -> Self {
        Self {
            chorus: Line::new((rate * 0.045) as usize + 2),
            echo: Line::new((rate * 1.36) as usize + 2),
            phase: 0.,
            tap: rate * 0.25,
            rate,
        }
    }
    pub fn clear(&mut self) {
        self.chorus.clear();
        self.echo.clear();
    }
    pub fn tick(&mut self, dry: [f32; 2], chorus: f32, delay: f32, bpm: f32) -> [f32; 2] {
        self.phase = (self.phase + 0.36 / self.rate).fract();
        let modulation = (self.phase * TAU).sin() * 0.0037;
        let left = self.chorus.frac((0.012 + modulation) * self.rate, 0);
        let right = self.chorus.frac((0.015 - modulation) * self.rate, 1);
        self.chorus.write(dry);
        let signal = [
            dry[0] + chorus * 0.72 * left,
            dry[1] + chorus * 0.72 * right,
        ];
        self.tap += (self.rate * 45. / bpm - self.tap) * 0.001;
        let l = self.echo.frac(self.tap, 0);
        let r = self.echo.frac(self.tap * 0.77, 1);
        self.echo
            .write([signal[0] + r * delay * 0.64, signal[1] + l * delay * 0.64]);
        [signal[0] + l * delay * 0.8, signal[1] + r * delay * 0.8]
    }
}

pub struct Master {
    room: [Line; 4],
    delays: [usize; 4],
    damping: [f32; 4],
    low: [f32; 2],
    eq_coeff: f32,
    gain: f32,
}
impl Master {
    pub fn new(rate: f32) -> Self {
        let delays = [0.0297, 0.0367, 0.0411, 0.0539].map(|t| (rate * t) as usize);
        Self {
            room: delays.map(|n| Line::new(n + 1)),
            delays,
            damping: [0.; 4],
            low: [0.; 2],
            eq_coeff: 1. - (-4600. / rate).exp(),
            gain: 0.,
        }
    }
    pub fn clear(&mut self) {
        self.room.iter_mut().for_each(Line::clear);
        self.damping = [0.; 4];
        self.low = [0.; 2];
    }
    pub fn tick(&mut self, signal: [f32; 2], reverb: f32, tone: f32, volume: f32) -> [f32; 2] {
        for (i, line) in self.room.iter().enumerate() {
            self.damping[i] += (line.at(self.delays[i], 0) - self.damping[i]) * 0.29;
        }
        let [a, b, c, d] = self.damping;
        let matrix = [a + b + c + d, a - b + c - d, a + b - c - d, a - b - c + d];
        for (i, room) in self.room.iter_mut().enumerate() {
            room.write([signal[i % 2] * 0.28 + matrix[i] * 0.34, 0.]);
        }
        self.gain += (volume * volume - self.gain) * 0.0012;
        let decorrelated = [a - c + d, b + c - d];
        std::array::from_fn(|i| {
            let wet = signal[i] + decorrelated[i] * reverb * 0.61;
            self.low[i] += (wet - self.low[i]) * self.eq_coeff;
            let eq = wet + (wet - 2. * self.low[i]) * (tone - 0.5) * 0.85;
            (eq * self.gain).tanh()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Line;

    #[test]
    fn delay_reads_keep_fractional_positions_across_wrap_and_clear() {
        let mut line = Line::new(5);
        assert_eq!(line.at(1, 0), 0.);
        for n in 1..=7 {
            line.write([n as f32, -(n as f32)]);
        }
        assert_eq!(line.at(1, 0), 7.);
        assert_eq!(line.at(4, 0), 4.);
        assert_eq!(line.frac(3.25, 1), -4.75);
        line.clear();
        assert_eq!(line.at(1, 0), 0.);
        line.write([11., 12.]);
        assert_eq!(line.at(1, 1), 12.);
        assert_eq!(line.at(2, 1), 0.);
    }
}
