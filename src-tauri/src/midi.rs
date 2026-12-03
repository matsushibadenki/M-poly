#[cfg(target_os = "macos")]
mod backend {
    use crate::{audio::Input, engine::Event};
    use std::{
        ffi::{CStr, c_char, c_void},
        slice,
        sync::{Arc, Mutex},
    };

    #[derive(serde::Serialize)]
    pub struct Port {
        pub id: u32,
        pub name: String,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Handle {
        client: u32,
        port: u32,
        source: u32,
    }
    unsafe extern "C" {
        fn molti_midi_count() -> usize;
        fn molti_midi_source(index: usize) -> u32;
        fn molti_midi_name(endpoint: u32, data: *mut c_char, capacity: usize) -> bool;
        fn molti_midi_open(handle: *mut Handle, source: u32, context: *mut c_void) -> i32;
        fn molti_midi_close(handle: *mut Handle);
    }
    pub fn ports() -> Vec<Port> {
        (0..unsafe { molti_midi_count() })
            .filter_map(|index| {
                let id = unsafe { molti_midi_source(index) };
                if id == 0 {
                    return None;
                }
                let mut name = [0; 256];
                let name = if unsafe { molti_midi_name(id, name.as_mut_ptr(), name.len()) } {
                    unsafe { CStr::from_ptr(name.as_ptr()) }
                        .to_string_lossy()
                        .into_owned()
                } else {
                    format!("MIDI {}", index + 1)
                };
                Some(Port { id, name })
            })
            .collect()
    }
    #[derive(Default)]
    struct Parser {
        status: u8,
        index: usize,
        data: [u8; 2],
    }
    impl Parser {
        fn feed(&mut self, value: u8) -> Option<Event> {
            if value >= 0xf8 {
                return None;
            }
            if value & 0x80 != 0 {
                self.status = if value < 0xf0 { value } else { 0 };
                self.index = 0;
                return None;
            }
            if self.status == 0 {
                return None;
            }
            self.data[self.index] = value;
            self.index += 1;
            let kind = self.status & 0xf0;
            if self.index < if matches!(kind, 0xc0 | 0xd0) { 1 } else { 2 } {
                return None;
            }
            self.index = 0;
            let owner = 1 + (self.status & 0x0f);
            let [a, b] = self.data;
            match kind {
                0x80 => Some(Event::NoteOff { owner, note: a }),
                0x90 => Some(Event::NoteOn {
                    owner,
                    note: a,
                    velocity: b,
                }),
                0xa0 => Some(Event::PolyPressure {
                    owner,
                    note: a,
                    value: b,
                }),
                0xb0 if a == 64 => Some(Event::Sustain { owner, on: b >= 64 }),
                0xb0 if a == 1 => Some(Event::Wheel {
                    owner,
                    value: b as f32 / 127.,
                }),
                0xb0 if matches!(a, 120 | 123) => Some(Event::ReleaseOwner(owner)),
                0xd0 => Some(Event::ChannelPressure { owner, value: a }),
                0xe0 => Some(Event::Bend {
                    owner,
                    value: (f32::from(u16::from(b) << 7 | u16::from(a)) - 8192.) / 8192.,
                }),
                _ => None,
            }
        }
    }
    struct Context {
        parser: Mutex<Parser>,
        input: Arc<Input>,
    }

    pub struct Connection {
        handle: Handle,
        context: Box<Context>,
    }
    impl Connection {
        pub fn open(source: u32, input: Arc<Input>) -> Result<Self, String> {
            if !ports().iter().any(|p| p.id == source) {
                return Err("MIDI source unavailable".into());
            }
            let mut context = Box::new(Context {
                parser: Mutex::new(Parser::default()),
                input,
            });
            let context_ptr = (&mut *context as *mut Context).cast();
            let mut handle = Handle::default();
            let result = unsafe { molti_midi_open(&mut handle, source, context_ptr) };
            if result != 0 {
                return Err(format!("Core MIDI error {result}"));
            }
            Ok(Self { handle, context })
        }
    }
    impl Drop for Connection {
        fn drop(&mut self) {
            unsafe { molti_midi_close(&mut self.handle) };
            for owner in 1..=16 {
                let _ = self.context.input.event(Event::ReleaseOwner(owner));
            }
        }
    }
    #[unsafe(no_mangle)]
    extern "C" fn molti_midi_message(context: *mut c_void, data: *const u8, len: usize) {
        // Core MIDI owns the packet for the callback and the context until the port is disposed.
        let context = unsafe { &*context.cast::<Context>() };
        let data = unsafe { slice::from_raw_parts(data, len) };
        if let Ok(mut parser) = context.parser.lock() {
            for &byte in data {
                if let Some(event) = parser.feed(byte) {
                    let _ = context.input.event(event);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn parses_key_and_channel_pressure_with_running_status() {
            let mut parser = Parser::default();
            let events: Vec<_> = [0xa3, 60, 0xf8, 88, 64, 10, 0xd4, 51, 24]
                .into_iter()
                .filter_map(|byte| parser.feed(byte))
                .collect();
            assert!(matches!(
                events.as_slice(),
                [
                    Event::PolyPressure {
                        owner: 4,
                        note: 60,
                        value: 88
                    },
                    Event::PolyPressure {
                        owner: 4,
                        note: 64,
                        value: 10
                    },
                    Event::ChannelPressure {
                        owner: 5,
                        value: 51
                    },
                    Event::ChannelPressure {
                        owner: 5,
                        value: 24
                    },
                ]
            ));
        }

        #[test]
        fn parses_running_status_and_interleaved_clock() {
            let mut parser = Parser::default();
            let events: Vec<_> = [0x93, 60, 0xf8, 90, 60, 0, 0xb3, 64, 127]
                .into_iter()
                .filter_map(|byte| parser.feed(byte))
                .collect();
            assert!(matches!(
                events.as_slice(),
                [
                    Event::NoteOn {
                        owner: 4,
                        note: 60,
                        velocity: 90
                    },
                    Event::NoteOn {
                        owner: 4,
                        note: 60,
                        velocity: 0
                    },
                    Event::Sustain { owner: 4, on: true },
                ]
            ));
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod backend {
    #[derive(serde::Serialize)]
    pub struct Port {
        pub id: u32,
        pub name: String,
    }
    pub fn ports() -> Vec<Port> {
        Vec::new()
    }
    pub struct Connection;
    impl Connection {
        pub fn open(_: u32, _: std::sync::Arc<crate::audio::Input>) -> Result<Self, String> {
            Err("Native MIDI is available on macOS".into())
        }
    }
}
pub use backend::*;
