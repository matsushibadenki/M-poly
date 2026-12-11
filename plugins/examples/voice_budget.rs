#[allow(dead_code)]
#[path = "../../src-tauri/src/engine/mod.rs"]
mod engine;

use engine::{
    Engine, Event, POLYPHONY,
    patch::{LADDER_24, Performance},
};
use std::{hint::black_box, time::Instant};

const BLOCK: u32 = 128;
const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

fn measure(rate: u32, mode: &str) {
    let mut patch = Performance::default();
    let layer = patch.layers[0];
    patch.layers.fill(layer);
    for layer in &mut patch.layers {
        layer.on = true;
        if mode != "factory" {
            layer.oscillators[1].wave = 5;
            layer.oscillators[1].shape = 0.95;
            layer.oscillators[1].tune = 0.78;
            layer.oscillators[1].sync = true;
            layer.oscillators[2].on = true;
            layer.oscillators[2].sync = true;
        }
        if mode == "dual" {
            layer.filters[1].kind = LADDER_24;
        }
    }

    let mut engine = Engine::new(rate, patch);
    for note in 65..73 {
        engine.event(Event::NoteOn {
            owner: 0,
            note,
            velocity: 100,
        });
    }
    assert_eq!(engine.voices(), POLYPHONY);
    for _ in 0..rate / 10 {
        black_box(engine.render());
    }

    let mut durations = Vec::with_capacity((rate / BLOCK) as usize);
    for _ in 0..rate / BLOCK {
        let start = Instant::now();
        for _ in 0..BLOCK {
            black_box(engine.render());
        }
        durations.push(start.elapsed().as_secs_f64());
    }
    durations.sort_unstable_by(f64::total_cmp);
    let p95 = durations[durations.len() * 95 / 100];
    let budget = f64::from(BLOCK) / f64::from(rate);
    let used = durations.iter().sum::<f64>() / (durations.len() as f64 * budget);
    let name = match mode {
        "factory" => "factory stack",
        "sync" => "sync + wavefold",
        _ => "dual ladder + sync",
    };
    println!(
        "{rate:>6} Hz | {name:<15} | {POLYPHONY} voices | {:.1}% render time | p95 {:.3}/{:.3} ms",
        used * 100.,
        p95 * 1000.,
        budget * 1000.,
    );
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {
            for rate in RATES {
                for mode in ["factory", "sync"] {
                    measure(rate, mode);
                }
            }
        }
        [rate, mode]
            if matches!(mode.as_str(), "factory" | "sync" | "dual")
                && let Ok(rate) = rate.parse::<u32>()
                && RATES.contains(&rate) =>
        {
            measure(rate, mode);
        }
        _ => {
            eprintln!("Usage: voice_budget [44100|48000|96000|192000 factory|sync|dual]");
            std::process::exit(2);
        }
    }
}
