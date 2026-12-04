use super::Event;

/// Decode one complete MIDI 1.0 channel message. Owner 0 is reserved for the standalone keyboard.
pub fn channel_event(status: u8, a: u8, b: u8) -> Option<Event> {
    let owner = 1 + (status & 0x0f);
    let a = a & 0x7f;
    let b = b & 0x7f;
    match status & 0xf0 {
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
            value: f32::from(b) / 127.,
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
