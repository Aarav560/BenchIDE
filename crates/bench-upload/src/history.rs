//! The last builds that were uploaded, so a board can be rolled back.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

const KEEP: usize = 20;
const INFO: &str = "build.json";

/// One uploaded build. Its files sit next to `build.json` in the same folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    /// Counts up. Also the folder name.
    pub id: u64,
    /// Seconds since 1970, from the caller's clock.
    pub time: u64,
    pub board: String,
    pub files: Vec<BuildFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildFile {
    pub name: String,
    pub md5: String,
}

/// Uploaded builds of one project, newest last.
#[derive(Debug, Clone)]
pub struct History {
    folder: PathBuf,
}

impl History {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        History { folder: folder.into() }
    }

    /// Every readable build. A folder without a valid `build.json` is a save that was cut short; it is ignored.
    pub fn builds(&self) -> io::Result<Vec<Build>> {
        let entries = match fs::read_dir(&self.folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            other => other?,
        };
        let mut builds: Vec<Build> = Vec::new();
        for entry in entries {
            let info = fs::read(entry?.path().join(INFO)).ok();
            builds.extend(info.and_then(|i| serde_json::from_slice(&i).ok()));
        }
        builds.sort_by_key(|b| b.id);
        Ok(builds)
    }

    /// The build most recently uploaded to this board type: our best guess at what it holds.
    pub fn latest(&self, board: &str) -> io::Result<Option<Build>> {
        Ok(self.builds()?.into_iter().rfind(|b| b.board == board))
    }

    /// Stores a copy of the uploaded files and drops the oldest builds beyond twenty.
    pub fn add(&self, board: &str, time: u64, files: &[(&str, &[u8])]) -> io::Result<Build> {
        let builds = self.builds()?;
        let id = builds.last().map_or(1, |b| b.id + 1);
        let folder = self.path(id);
        if folder.exists() {
            fs::remove_dir_all(&folder)?; // left over from a save that was cut short
        }
        fs::create_dir_all(&folder)?;
        let mut build = Build {
            id,
            time,
            board: board.into(),
            files: Vec::new(),
        };
        for (name, data) in files {
            if Path::new(name).file_name() != Some(name.as_ref()) || *name == INFO {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{name} is not a plain file name."),
                ));
            }
            fs::write(folder.join(name), data)?;
            build.files.push(BuildFile {
                name: name.to_string(),
                md5: digest(data),
            });
        }
        // Written last: only now does the build count.
        fs::write(folder.join(INFO), serde_json::to_vec_pretty(&build)?)?;
        let excess = (builds.len() + 1).saturating_sub(KEEP);
        for old in &builds[..excess] {
            fs::remove_dir_all(self.path(old.id))?;
        }
        Ok(build)
    }

    /// Reads a stored file, refusing one that has changed since it was uploaded.
    pub fn read(&self, build: &Build, name: &str) -> io::Result<Vec<u8>> {
        let file = build
            .files
            .iter()
            .find(|f| f.name == name)
            .ok_or(io::ErrorKind::NotFound)?;
        let data = fs::read(self.path(build.id).join(&file.name))?;
        if digest(&data) != file.md5 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("The stored copy of {name} is damaged."),
            ));
        }
        Ok(data)
    }

    fn path(&self, id: u64) -> PathBuf {
        self.folder.join(format!("{id:06}"))
    }
}

fn digest(data: &[u8]) -> String {
    Md5::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}
