#[allow(dead_code)]
#[path = "../../src-tauri/src/engine/mod.rs"]
mod engine;

use engine::{
    Engine, Event,
    midi::channel_event,
    patch::{LADDER_12, LADDER_24, PRESETS, Performance},
};
use std::ffi::c_char;

pub struct Instrument {
    engine: Engine,
    base: Performance,
}

impl Instrument {
    fn new(rate: f64) -> Self {
        let base = Performance::default();
        let sample_rate = if rate.is_finite() && rate >= 8_000. {
            rate.round().min(384_000.) as u32
        } else {
            48_000
        };
        Self {
            engine: Engine::new(sample_rate, base),
            base,
        }
    }

    fn parameters(&mut self, preset: u32, trims: [f32; 4], slopes: [u32; 2], tempo: f64) {
        let [volume, cutoff, resonance, reverb] = trims;
        let changed = u32::from(self.base.preset) != preset;
        if changed
            && let Ok(preset) = u8::try_from(preset)
            && let Some(performance) = Performance::factory(preset)
        {
            self.base = performance;
        }
        let mut next = self.base;
        next.volume = volume;
        next.reverb = (next.reverb + reverb).clamp(0., 1.);
        if tempo.is_finite() && tempo > 0. {
            next.bpm = ((tempo as f32 - 40.) / 200.).clamp(0., 1.);
        }
        for layer in &mut next.layers {
            for (filter, slope) in layer.filters.iter_mut().zip(slopes) {
                filter.kind = match slope {
                    1 => LADDER_12,
                    2 => LADDER_24,
                    _ => filter.kind,
                };
                filter.cutoff = (filter.cutoff + cutoff).clamp(0., 1.);
                filter.resonance = (filter.resonance + resonance).clamp(0., 1.);
            }
        }
        // Keep gates paired with their host note-offs while changing presets during a note.
        if next != self.engine.performance {
            self.engine.apply(next, false);
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn mpoly_create(rate: f64) -> *mut Instrument {
    Box::into_raw(Box::new(Instrument::new(rate)))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpoly_destroy(instrument: *mut Instrument) {
    // The DPF instance owns this pointer and releases it once, outside audio processing.
    unsafe { drop(Box::from_raw(instrument)) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpoly_reset(instrument: &mut Instrument) {
    instrument.engine.event(Event::Panic);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpoly_parameters(
    instrument: &mut Instrument,
    preset: u32,
    volume: f32,
    cutoff: f32,
    resonance: f32,
    reverb: f32,
    slope_a: u32,
    slope_b: u32,
    tempo: f64,
) {
    instrument.parameters(
        preset,
        [volume, cutoff, resonance, reverb],
        [slope_a, slope_b],
        tempo,
    );
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpoly_midi(instrument: &mut Instrument, status: u8, a: u8, b: u8) {
    if let Some(event) = channel_event(status, a, b) {
        instrument.engine.event(event);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn mpoly_render(
    instrument: &mut Instrument,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
) {
    // Each output points to at least frames samples supplied by the host.
    for index in 0..frames as usize {
        let [l, r] = instrument.engine.render();
        unsafe {
            left.add(index).write(l);
            right.add(index).write(r);
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn mpoly_preset_count() -> u32 {
    PRESETS.len() as u32
}

#[unsafe(no_mangle)]
extern "C" fn mpoly_preset_name(index: u32, length: &mut usize) -> *const c_char {
    let name = PRESETS.get(index as usize).copied().unwrap_or_default();
    *length = name.len();
    name.as_ptr().cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_midi_renders_and_reset_clears_the_voice() {
        let mut instrument = Instrument::new(96_000.);
        let mut left = [0.; 4096];
        let mut right = [0.; 4096];
        unsafe {
            mpoly_render(&mut instrument, left.as_mut_ptr(), right.as_mut_ptr(), 256);
            mpoly_midi(&mut instrument, 0x9f, 60, 100);
            mpoly_render(
                &mut instrument,
                left.as_mut_ptr().add(256),
                right.as_mut_ptr().add(256),
                3840,
            );
        }
        assert!(left[..256].iter().all(|sample| *sample == 0.));
        assert!(left[256..].iter().any(|sample| sample.abs() > 0.001));
        assert!(right[256..].iter().any(|sample| sample.abs() > 0.001));
        assert!(
            left.iter()
                .chain(right.iter())
                .all(|sample| sample.is_finite())
        );
        unsafe { mpoly_midi(&mut instrument, 0x8f, 60, 0) };
        assert_eq!(instrument.engine.keys(), [0; 4]);
        unsafe { mpoly_reset(&mut instrument) };
        assert_eq!(instrument.engine.render(), [0.; 2]);
    }

    #[test]
    fn host_slopes_can_override_and_restore_each_factory_filter() {
        let mut instrument = Instrument::new(48_000.);
        let trims = [0.72, 0., 0., 0.];
        instrument.parameters(3, trims, [1, 2], 0.);
        for layer in &instrument.engine.performance.layers {
            assert_eq!(
                layer.filters.map(|filter| filter.kind),
                [LADDER_12, LADDER_24]
            );
        }
        instrument.parameters(3, trims, [2, 1], 0.);
        for layer in &instrument.engine.performance.layers {
            assert_eq!(
                layer.filters.map(|filter| filter.kind),
                [LADDER_24, LADDER_12]
            );
        }
        instrument.parameters(3, trims, [0, 0], 0.);
        assert_eq!(
            instrument.engine.performance,
            Performance::factory(3).unwrap()
        );
    }

    #[test]
    fn parameter_trims_follow_the_factory_preset() {
        let mut instrument = Instrument::new(48_000.);
        instrument.parameters(1, [0.3, 0.1, 0., -0.1], [0, 0], 90.);
        let performance = instrument.engine.performance;
        assert_eq!(performance.preset, 1);
        assert_eq!(performance.volume, 0.3);
        assert_eq!(performance.bpm(), 90.);
        assert!((performance.layers[0].filters[0].cutoff - 0.56).abs() < 0.0001);
        instrument.parameters(1, [0.72, 0., 0., 0.], [0, 0], 0.);
        assert_eq!(
            instrument.engine.performance,
            Performance::factory(1).unwrap()
        );
    }
}
