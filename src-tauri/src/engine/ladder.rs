// Adapted from Raspberry-Pi-synth src/instruments/analog.rs (ProphetCore ladder).
#[derive(Default)]
pub struct Ladder {
    state: [f32; 4],
    previous: f32,
}

impl Ladder {
    pub fn process(&mut self, input: f32, g: f32, resonance: f32) -> f32 {
        let g2 = g * g;
        let loop_gain = resonance * g2 * g2;
        let memory = self.state.iter().fold(0.0, |sum, state| sum * g + state) * (1.0 - g);
        let source = ((input + self.previous * 0.08) * 1.4).tanh() * 0.78;
        let excitation = source - resonance * memory;
        let mut signal = excitation / (1.0 + loop_gain);
        for _ in 0..2 {
            let t = (excitation - loop_gain * signal).tanh();
            signal -= (signal - t) / (1.0 + loop_gain * (1.0 - t * t));
        }
        for state in &mut self.state {
            let delta = (signal - *state) * g;
            signal = *state + delta;
            *state = signal + delta;
        }
        self.previous = signal;
        signal
    }
}
