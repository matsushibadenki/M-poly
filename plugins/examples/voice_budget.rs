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

#[cfg(target_os = "macos")]
fn thread_cpu_seconds() -> f64 {
    const CLOCK_THREAD_CPUTIME_ID: i32 = 16;
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: i32) -> u64;
    }
    // SAFETY: the clock is a valid Darwin clock ID. The function takes no pointers.
    unsafe { clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) as f64 * 1e-9 }
}

fn report(name: &str, durations: &mut [f64], budget: f64) {
    durations.sort_unstable_by(f64::total_cmp);
    let count = durations.len();
    let average = durations.iter().sum::<f64>() / count as f64;
    let percentile = |p: usize| 1000. * durations[(count * p / 100).min(count - 1)];
    let misses = count - durations.partition_point(|&duration| duration <= budget);
    println!(
        "  {name:<10} avg {:.3} ms | p50 {:.3} | p95 {:.3} | p99 {:.3} | {misses}/{count} over budget",
        1000. * average,
        percentile(50),
        percentile(95),
        percentile(99),
    );
}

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

    let blocks = rate / BLOCK;
    let mut elapsed = Vec::with_capacity(blocks as usize);
    #[cfg(target_os = "macos")]
    let mut cpu = Vec::with_capacity(blocks as usize);
    for _ in 0..blocks {
        let start = Instant::now();
        #[cfg(target_os = "macos")]
        let cpu_start = thread_cpu_seconds();
        for _ in 0..BLOCK {
            black_box(engine.render());
        }
        #[cfg(target_os = "macos")]
        cpu.push(thread_cpu_seconds() - cpu_start);
        elapsed.push(start.elapsed().as_secs_f64());
    }
    let budget = f64::from(BLOCK) / f64::from(rate);
    let name = match mode {
        "factory" => "factory stack",
        "sync" => "sync + wavefold",
        _ => "dual ladder + sync",
    };
    println!(
        "{rate:>6} Hz | {name} | {POLYPHONY} voices | {:.3} ms budget",
        budget * 1000.
    );
    report("wall", &mut elapsed, budget);
    #[cfg(target_os = "macos")]
    report("thread CPU", &mut cpu, budget);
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
