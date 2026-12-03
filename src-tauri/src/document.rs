use crate::{
    audio::{Audio, Meter},
    engine::patch::Performance,
    midi,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::Arc,
};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Black,
    White,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    En,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "zh-CN")]
    Zh,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: Theme,
    pub language: Language,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Library {
    preferences: Preferences,
    patches: BTreeMap<String, Performance>,
}

#[derive(Clone, Serialize)]
pub struct Snapshot {
    pub revision: u64,
    pub preset_revision: u64,
    pub performance: Performance,
    pub preferences: Preferences,
    pub docked_out: BTreeSet<String>,
    pub saved: Vec<String>,
    pub selected: Option<String>,
    pub dirty: bool,
    pub audio_error: Option<String>,
    pub midi: Option<u32>,
}

pub struct Document {
    revision: u64,
    preset_revision: u64,
    path: PathBuf,
    library: Library,
    pub performance: Performance,
    saved_performance: Performance,
    selected: Option<String>,
    pub docked_out: BTreeSet<String>,
    pub meter: Arc<Meter>,
    pub audio: Option<Audio>,
    audio_error: Option<String>,
    pub midi: Option<midi::Connection>,
    midi_source: Option<u32>,
}
impl Document {
    pub fn open(path: PathBuf, language: Language) -> Self {
        let library = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Library>(&bytes)
                .map(|mut library| {
                    library.patches.retain(|_, perf| perf.validate());
                    library
                })
                .unwrap_or_else(|error| {
                    eprintln!("Cannot open sound library {}: {error}", path.display());
                    Library {
                        preferences: Preferences {
                            language,
                            ..Preferences::default()
                        },
                        ..Library::default()
                    }
                }),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    eprintln!("Cannot read sound library: {error}");
                }
                Library {
                    preferences: Preferences {
                        language,
                        ..Preferences::default()
                    },
                    ..Library::default()
                }
            }
        };
        let performance = Performance::default();
        let mut doc = Self {
            revision: 0,
            preset_revision: 0,
            path,
            library,
            performance,
            saved_performance: performance,
            selected: None,
            docked_out: BTreeSet::new(),
            meter: Arc::new(Meter::default()),
            audio: None,
            audio_error: None,
            midi: None,
            midi_source: None,
        };
        doc.restart_audio();
        doc
    }
    fn write_library(&self) -> Result<(), String> {
        let parent = self.path.parent().ok_or("Invalid library location")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec_pretty(&self.library).map_err(|e| e.to_string())?;
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        file.persist(&self.path).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn set_preferences(&mut self, preferences: Preferences) -> Result<(), String> {
        let old = self.library.preferences;
        self.library.preferences = preferences;
        if let Err(error) = self.write_library() {
            self.library.preferences = old;
            return Err(error);
        }
        Ok(())
    }
    pub fn save(&mut self, name: String) -> Result<(), String> {
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
            return Err("Invalid performance name".into());
        }
        let old = self.library.patches.insert(name.clone(), self.performance);
        if let Err(error) = self.write_library() {
            if let Some(old) = old {
                self.library.patches.insert(name, old);
            } else {
                self.library.patches.remove(&name);
            }
            return Err(error);
        }
        self.selected = Some(name);
        self.saved_performance = self.performance;
        Ok(())
    }
    pub fn edit(&mut self, path: &str, value: f32) -> Result<(), String> {
        let mut next = self.performance;
        next.edit(path, value)?;
        self.commit(next, false)
    }
    fn commit(&mut self, next: Performance, reset: bool) -> Result<(), String> {
        if let Some(audio) = &self.audio {
            audio.input.edit(next, reset)?;
        }
        self.performance = next;
        Ok(())
    }
    pub fn load(&mut self, user: Option<String>, factory: Option<u8>) -> Result<(), String> {
        let next = if let Some(name) = &user {
            self.library.patches.get(name).copied()
        } else {
            factory.and_then(Performance::factory)
        }
        .ok_or("Performance not found")?;
        self.commit(next, true)?;
        self.preset_revision += 1;
        self.saved_performance = next;
        self.selected = user;
        Ok(())
    }
    pub fn restart_audio(&mut self) {
        let source = self.midi_source.take();
        self.midi = None;
        self.audio = None;
        self.meter = Arc::new(Meter::default());
        match Audio::open(self.performance, self.meter.clone()) {
            Ok(audio) => {
                self.audio = Some(audio);
                self.audio_error = None;
                if source.is_some()
                    && let Err(error) = self.connect_midi(source)
                {
                    eprintln!("MIDI reconnect: {error}");
                }
            }
            Err(error) => {
                eprintln!("Audio output: {error}");
                self.audio_error = Some(error);
            }
        }
    }
    pub fn connect_midi(&mut self, id: Option<u32>) -> Result<(), String> {
        if id == self.midi_source {
            return Ok(());
        }
        if let Some(id) = id {
            let input = self
                .audio
                .as_ref()
                .ok_or("Audio output unavailable")?
                .input
                .clone();
            let next = midi::Connection::open(id, input)?;
            self.midi = Some(next);
        } else {
            self.midi = None;
        }
        self.midi_source = id;
        Ok(())
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            preset_revision: self.preset_revision,
            performance: self.performance,
            preferences: self.library.preferences,
            docked_out: self.docked_out.clone(),
            saved: self.library.patches.keys().cloned().collect(),
            selected: self.selected.clone(),
            dirty: self.saved_performance != self.performance,
            audio_error: self.audio_error.clone(),
            midi: self.midi_source,
        }
    }
    pub fn changed(&mut self) -> Snapshot {
        self.revision += 1;
        self.snapshot()
    }
}
