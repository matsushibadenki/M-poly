mod audio;
mod document;
pub mod engine;
mod midi;
mod renderer;

use document::{Document, Language, Preferences, Snapshot};
use engine::Event;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

type Shared = Arc<Mutex<Document>>;
const PANELS: [&str; 5] = ["osc", "filter", "mod", "motion", "effects"];

fn lock(shared: &Shared) -> Result<MutexGuard<'_, Document>, String> {
    shared
        .lock()
        .map_err(|_| "Instrument state unavailable".into())
}
fn change(
    app: &AppHandle,
    shared: &Shared,
    apply: impl FnOnce(&mut Document) -> Result<(), String>,
) -> Result<Snapshot, String> {
    let next = {
        let mut doc = lock(shared)?;
        apply(&mut doc)?;
        doc.changed()
    };
    let _ = app.emit("document-changed", &next);
    Ok(next)
}
#[tauri::command]
fn snapshot(shared: State<'_, Shared>) -> Result<Snapshot, String> {
    Ok(lock(&shared)?.snapshot())
}

#[tauri::command]
fn edit(
    app: AppHandle,
    shared: State<'_, Shared>,
    path: String,
    value: f32,
) -> Result<Snapshot, String> {
    change(&app, &shared, |doc| doc.edit(&path, value))
}
#[tauri::command]
fn load(
    app: AppHandle,
    shared: State<'_, Shared>,
    user: Option<String>,
    factory: Option<u8>,
) -> Result<Snapshot, String> {
    change(&app, &shared, |doc| doc.load(user, factory))
}
#[tauri::command]
fn save(app: AppHandle, shared: State<'_, Shared>, name: String) -> Result<Snapshot, String> {
    change(&app, &shared, |doc| doc.save(name))
}
#[tauri::command]
fn preferences(
    app: AppHandle,
    shared: State<'_, Shared>,
    options: Preferences,
) -> Result<Snapshot, String> {
    change(&app, &shared, |doc| doc.set_preferences(options))
}
#[tauri::command]
fn report(shared: State<'_, Shared>) -> Result<audio::Report, String> {
    Ok(lock(&shared)?.meter.report())
}

#[tauri::command]
fn restart_audio(app: AppHandle, shared: State<'_, Shared>) -> Result<Snapshot, String> {
    change(&app, &shared, |doc| {
        doc.restart_audio();
        Ok(())
    })
}
#[tauri::command]
fn midi_ports() -> Vec<midi::Port> {
    midi::ports()
}

#[tauri::command]
fn connect_midi(
    app: AppHandle,
    shared: State<'_, Shared>,
    port: Option<u32>,
) -> Result<Snapshot, String> {
    change(&app, &shared, |doc| doc.connect_midi(port))
}

fn send(shared: &Shared, event: Event) -> Result<(), String> {
    if let Some(audio) = &lock(shared)?.audio {
        audio.input.event(event)?;
    }
    Ok(())
}
#[tauri::command]
fn note(shared: State<'_, Shared>, key: u8, velocity: u8) -> Result<(), String> {
    if key > 127 || velocity > 127 {
        return Err("Invalid note".into());
    }
    send(
        &shared,
        Event::NoteOn {
            owner: 0,
            note: key,
            velocity,
        },
    )
}
#[tauri::command]
fn poly_pressure(shared: State<'_, Shared>, key: u8, value: u8) -> Result<(), String> {
    if key > 127 || value > 127 {
        return Err("Invalid key pressure".into());
    }
    send(
        &shared,
        Event::PolyPressure {
            owner: 0,
            note: key,
            value,
        },
    )
}

#[tauri::command]
fn release_keys(shared: State<'_, Shared>) -> Result<(), String> {
    send(&shared, Event::ReleaseOwner(0))
}

#[tauri::command]
fn panic_notes(shared: State<'_, Shared>) -> Result<(), String> {
    send(&shared, Event::Panic)
}

#[tauri::command]
fn expression(shared: State<'_, Shared>, bend: f32, wheel: f32, pedal: bool) -> Result<(), String> {
    send(
        &shared,
        Event::Sustain {
            owner: 0,
            on: pedal,
        },
    )?;
    send(
        &shared,
        Event::Bend {
            owner: 0,
            value: bend.clamp(-1., 1.),
        },
    )?;
    send(
        &shared,
        Event::Wheel {
            owner: 0,
            value: wheel.clamp(0., 1.),
        },
    )
}
#[tauri::command]
fn pad(
    shared: State<'_, Shared>,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    held: bool,
) -> Result<(), String> {
    send(
        &shared,
        Event::Pad {
            x: x.clamp(-1., 1.),
            y: y.clamp(-1., 1.),
            vx: vx.clamp(-9., 9.),
            vy: vy.clamp(-9., 9.),
            held,
        },
    )
}

fn set_panel_dock(app: &AppHandle, panel: String, floating: bool) -> Result<Snapshot, String> {
    let state = app.state::<Shared>();
    let (next, changed) = {
        let mut doc = lock(&state)?;
        let changed = if floating {
            doc.docked_out.insert(panel)
        } else {
            doc.docked_out.remove(&panel)
        };
        let next = if changed {
            doc.changed()
        } else {
            doc.snapshot()
        };
        (next, changed)
    };
    if changed {
        let _ = app.emit("document-changed", &next);
    }
    Ok(next)
}

#[tauri::command]
async fn panel(
    app: AppHandle,
    panel: String,
    floating: bool,
    title: Option<String>,
) -> Result<Snapshot, String> {
    if !PANELS.contains(&panel.as_str()) {
        return Err("Unknown panel".into());
    }
    let label = format!("panel-{panel}");
    if !floating {
        if let Some(view) = app.get_webview_window(&label) {
            view.destroy().map_err(|e| e.to_string())?;
        }
    } else if let Some(view) = app.get_webview_window(&label) {
        view.set_focus().map_err(|e| e.to_string())?;
    } else {
        WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("index.html".into()))
            .title(title.unwrap_or_else(|| "M-poly".into()))
            .inner_size(770., 430.)
            .min_inner_size(410., 340.)
            .build()
            .map_err(|e| e.to_string())?;
    }
    set_panel_dock(&app, panel, floating)
}
#[tauri::command]
async fn scope(app: AppHandle, title: String) -> Result<(), String> {
    renderer::open(app.clone(), app.state::<Shared>().inner().clone(), title)
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let locale = std::env::var("LANG").unwrap_or_default();
            let language = if locale.starts_with("ja") {
                Language::Ja
            } else if locale.starts_with("zh") {
                Language::Zh
            } else {
                Language::En
            };
            let path = app.path().app_data_dir()?.join("performances.json");
            app.manage(Arc::new(Mutex::new(Document::open(path, language))));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                let app = window.app_handle();
                if let Some(panel) = window.label().strip_prefix("panel-") {
                    let _ = set_panel_dock(app, panel.into(), false);
                } else if window.label() == "main" {
                    app.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            edit,
            load,
            save,
            preferences,
            report,
            restart_audio,
            midi_ports,
            connect_midi,
            note,
            poly_pressure,
            release_keys,
            panic_notes,
            expression,
            pad,
            panel,
            scope
        ])
        .run(tauri::generate_context!())
        .expect("Tauri runtime failed");
}

pub fn audio_probe() -> Result<bool, Box<dyn std::error::Error>> {
    let meter = Arc::new(audio::Meter::default());
    let audio = audio::Audio::open(Default::default(), meter.clone())?;
    audio.input.event(Event::NoteOn {
        owner: 0,
        note: 57,
        velocity: 48,
    })?;
    std::thread::sleep(std::time::Duration::from_millis(180));
    let report = meter.report();
    println!("{}", serde_json::to_string(&report)?);
    Ok(report.online && report.voices > 0 && report.peak[0] > 0.0001)
}
