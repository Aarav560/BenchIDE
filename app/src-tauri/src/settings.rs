use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

/// What the app remembers between runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// The board the user picked for each port, for ports whose USB id does not tell.
    pub boards: HashMap<String, String>,
    /// The fastest reliable upload speed found for each port.
    pub speeds: HashMap<String, u32>,
    /// The folder of the sketch that was last uploaded to each board and port.
    pub holds: HashMap<String, PathBuf>,
    /// How much the compiler warns about: `none`, `default`, `more` or `all`.
    pub warnings: String,
    /// Extra board lists, added for this app only.
    pub board_lists: Vec<String>,
    /// Panels the user added, by id.
    pub panels: BTreeMap<String, Added>,
    /// Belongs to the window: open sketches, layout, chosen panels.
    pub ui: serde_json::Value,
}

/// A panel the user added, and what they allowed it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Added {
    /// Its folder. A panel added from a folder stays there, so that its author can keep working on it.
    pub folder: PathBuf,
    pub allowed: Vec<String>,
}

pub struct Store {
    path: PathBuf,
    settings: Mutex<Settings>,
}

impl Store {
    /// Loads the file. A damaged one is kept aside, so that nothing is lost and the app still starts.
    pub fn load(path: &Path) -> Self {
        let settings = match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let _ = fs::rename(path, path.with_extension("damaged.json"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        Store {
            path: path.to_path_buf(),
            settings: Mutex::new(settings),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> Settings {
        self.lock().clone()
    }

    pub fn change(&self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut settings = self.lock();
        change(&mut settings);
        let failed = |e: std::io::Error| format!("Settings were not saved: {e}");
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder).map_err(failed)?;
        }
        let temporary = self.path.with_extension("saving~");
        fs::write(
            &temporary,
            serde_json::to_vec_pretty(&*settings).map_err(|e| e.to_string())?,
        )
        .map_err(failed)?;
        fs::rename(&temporary, &self.path).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_and_survives_damage() {
        let path = std::env::temp_dir().join(format!("bench-settings-{}/s.json", std::process::id()));
        Store::load(&path)
            .change(|s| _ = s.speeds.insert("COM5".into(), 460_800))
            .unwrap();
        assert_eq!(Store::load(&path).get().speeds["COM5"], 460_800);
        fs::write(&path, "{oops").unwrap();
        assert_eq!(Store::load(&path).get(), Settings::default());
        assert!(path.with_extension("damaged.json").exists());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
