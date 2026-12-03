use crate::engine::{Engine, Event, patch::Performance};
use cpal::{
    FromSample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

pub const SCOPE_LEN: usize = 256;
const MINI_SCOPE_POINTS: usize = 32;

#[derive(Serialize)]
pub struct Report {
    pub rate: u32,
    pub online: bool,
    pub voices: u32,
    pub peak: [f32; 2],
    pub pad: [f32; 2],
    pub keys: [u32; 4],
    pub midi_keys: [u32; 4],
    pub scope_preview: [i8; MINI_SCOPE_POINTS],
}

#[derive(Default)]
pub struct Meter {
    rate: AtomicU32,
    online: AtomicBool,
    voices: AtomicU32,
    peak: [AtomicU32; 2],
    pad: [AtomicU32; 2],
    keys: [AtomicU32; 4],
    midi_keys: [AtomicU32; 4],
    index: AtomicU32,
    wave: Wave,
}
struct Wave([AtomicU32; SCOPE_LEN]);
impl Default for Wave {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU32::new(0)))
    }
}

impl Meter {
    pub fn report(&self) -> Report {
        Report {
            rate: self.rate.load(Relaxed),
            online: self.online.load(Relaxed),
            voices: self.voices.load(Relaxed),
            peak: std::array::from_fn(|i| f32::from_bits(self.peak[i].load(Relaxed))),
            pad: std::array::from_fn(|i| f32::from_bits(self.pad[i].load(Relaxed))),
            keys: std::array::from_fn(|i| self.keys[i].load(Relaxed)),
            midi_keys: std::array::from_fn(|i| self.midi_keys[i].load(Relaxed)),
            scope_preview: self.scope_preview(),
        }
    }
    fn scope_preview(&self) -> [i8; MINI_SCOPE_POINTS] {
        // Send a compact, signed trace. The native scope continues to read the full ring.
        let end = self.index.load(Relaxed) as usize + SCOPE_LEN;
        std::array::from_fn(|i| {
            let index = (end - 1 - (MINI_SCOPE_POINTS - 1 - i) * 3) % SCOPE_LEN;
            let sample = f32::from_bits(self.wave.0[index].load(Relaxed));
            (sample.clamp(-1., 1.) * 127.).round() as i8
        })
    }

    pub fn scope(&self) -> [f32; SCOPE_LEN] {
        let start = self.index.load(Relaxed) as usize;
        std::array::from_fn(|i| f32::from_bits(self.wave.0[(i + start) % SCOPE_LEN].load(Relaxed)))
    }
}

#[allow(clippy::large_enum_variant)] // Copy into a preallocated queue so neither side frees memory on the audio thread.
enum Command {
    Play(Event),
    Patch(Performance, bool),
}

pub struct Input {
    queue: Mutex<Producer<Command>>,
    overflow: AtomicBool,
}
impl Input {
    fn new() -> (Arc<Self>, Consumer<Command>) {
        let (producer, consumer) = RingBuffer::new(512);
        (
            Arc::new(Self {
                queue: Mutex::new(producer),
                overflow: AtomicBool::new(false),
            }),
            consumer,
        )
    }
    fn send(&self, command: Command) -> Result<(), &'static str> {
        self.queue
            .lock()
            .map_err(|_| "Audio queue unavailable")?
            .push(command)
            .map_err(|_| "Audio queue full")
    }
    pub fn event(&self, event: Event) -> Result<(), &'static str> {
        self.send(Command::Play(event))
            .inspect_err(|_| self.overflow.store(true, Relaxed))
    }
    pub fn edit(&self, patch: Performance, reset: bool) -> Result<(), &'static str> {
        self.send(Command::Patch(patch, reset))
    }
}

pub struct Audio {
    _stream: cpal::Stream,
    pub input: Arc<Input>,
}
impl Audio {
    pub fn open(performance: Performance, meter: Arc<Meter>) -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("No default audio output")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let sample_format = config.sample_format();
        let config = config.config();
        let (input, queue) = Input::new();
        let playback = Playback {
            engine: Engine::new(config.sample_rate, performance),
            queue,
            meter: meter.clone(),
            input: input.clone(),
            peak: [0.; 2],
            scope_index: 0,
            count: 0,
        };
        use SampleFormat::*;
        let stream = match sample_format {
            F32 => start::<f32>(&device, config, playback),
            F64 => start::<f64>(&device, config, playback),
            I8 => start::<i8>(&device, config, playback),
            I16 => start::<i16>(&device, config, playback),
            I24 => start::<cpal::I24>(&device, config, playback),
            I32 => start::<i32>(&device, config, playback),
            I64 => start::<i64>(&device, config, playback),
            U8 => start::<u8>(&device, config, playback),
            U16 => start::<u16>(&device, config, playback),
            U24 => start::<cpal::U24>(&device, config, playback),
            U32 => start::<u32>(&device, config, playback),
            U64 => start::<u64>(&device, config, playback),
            _ => return Err(format!("Unsupported output format {sample_format:?}")),
        }
        .map_err(|e| e.to_string())?;
        meter.rate.store(config.sample_rate, Relaxed);
        meter.online.store(true, Relaxed);
        if let Err(e) = stream.play() {
            meter.online.store(false, Relaxed);
            return Err(e.to_string());
        }
        Ok(Self {
            _stream: stream,
            input,
        })
    }
}

struct Playback {
    engine: Engine,
    queue: Consumer<Command>,
    meter: Arc<Meter>,
    input: Arc<Input>,
    peak: [f32; 2],
    scope_index: usize,
    count: usize,
}
impl Playback {
    fn callback<T: SizedSample + FromSample<f32>>(&mut self, buffer: &mut [T], channels: usize) {
        for _ in 0..512 {
            let Ok(command) = self.queue.pop() else {
                break;
            };
            match command {
                Command::Play(event) => self.engine.event(event),
                Command::Patch(patch, reset) => self.engine.apply(patch, reset),
            }
        }
        if self.input.overflow.swap(false, Relaxed) {
            self.engine.event(Event::Panic);
        }

        for output in buffer.chunks_mut(channels) {
            let frame = self.engine.render();
            let mono = (frame[0] + frame[1]) * 0.5;
            for (peak, sample) in self.peak.iter_mut().zip(frame) {
                *peak = sample.abs().max(*peak * 0.999_8);
            }
            if self.count.is_multiple_of(4) {
                self.meter.wave.0[self.scope_index].store(mono.to_bits(), Relaxed);
                self.scope_index = (self.scope_index + 1) % SCOPE_LEN;
            }
            self.count = self.count.wrapping_add(1);
            for (i, sample) in output.iter_mut().enumerate() {
                *sample = T::from_sample(if channels == 1 {
                    mono
                } else {
                    frame.get(i).copied().unwrap_or(0.)
                });
            }
        }
        let (keys, midi_keys) = self.engine.key_states();
        for i in 0..4 {
            self.meter.keys[i].store(keys[i], Relaxed);
            self.meter.midi_keys[i].store(midi_keys[i], Relaxed);
        }
        for i in 0..2 {
            self.meter.peak[i].store(self.peak[i].to_bits(), Relaxed);
            self.meter.pad[i].store(self.engine.pad.pos[i].to_bits(), Relaxed);
        }
        self.meter.index.store(self.scope_index as u32, Relaxed);
        self.meter
            .voices
            .store(self.engine.voices() as u32, Relaxed);
    }
}
fn start<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut playback: Playback,
) -> Result<cpal::Stream, cpal::Error> {
    let meter = playback.meter.clone();
    device.build_output_stream(
        config,
        move |output, _| playback.callback::<T>(output, config.channels as usize),
        move |error| {
            eprintln!("Audio output: {error}");
            meter.online.store(false, Relaxed);
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_preview_preserves_sign_and_order_across_ring_wrap() {
        let meter = Meter::default();
        meter.index.store(3, Relaxed);
        meter.wave.0[SCOPE_LEN - 1].store((-0.5_f32).to_bits(), Relaxed);
        meter.wave.0[2].store(0.5_f32.to_bits(), Relaxed);
        let points = meter.report().scope_preview;
        assert_eq!(points.len(), MINI_SCOPE_POINTS);
        assert_eq!(&points[MINI_SCOPE_POINTS - 2..], &[-64, 64]);
    }
}
