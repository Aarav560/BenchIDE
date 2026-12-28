//! Pins a project to exact versions, in the `sketch.yaml` that `arduino-cli` itself reads.
//!
//! The pinned versions live in a cache of their own, apart from the libraries the user has installed.

use std::fmt::Write;
use std::path::Path;

use serde::Serialize;

use crate::pb::{self, init_response};
use crate::{BuildError, BuildService, Catalog, Compiler, Install, other};

/// The profile we write. A file with other profiles belongs to the user.
const PROFILE: &str = "benchide";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Lock {
    pub profile: String,
    pub fqbn: String,
    pub platforms: Vec<Pinned>,
    pub libraries: Vec<Pinned>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Pinned {
    pub name: String,
    pub version: String,
    /// Where the platform's list is, or the folder of a library that no list knows.
    pub from: String,
}

impl Lock {
    pub(crate) fn of(result: &pb::BuilderResult, fqbn: &str) -> Self {
        let mut platforms: Vec<Pinned> = [&result.board_platform, &result.build_platform]
            .into_iter()
            .flatten()
            .map(|p| Pinned {
                name: p.id.clone(),
                version: p.version.clone(),
                from: if p.id.starts_with("arduino:") {
                    String::new()
                } else {
                    p.package_url.clone()
                },
            })
            .collect();
        platforms.dedup();
        let libraries = result
            .used_libraries
            .iter()
            // The others come with the platform, which is pinned already.
            .filter(|l| matches!(l.location(), pb::LibraryLocation::User | pb::LibraryLocation::Profile))
            .map(|l| Pinned {
                name: l.name.clone(),
                version: l.version.clone(),
                from: String::new(),
            })
            .collect();
        Lock::new(fqbn, platforms, libraries)
    }

    pub(crate) fn of_own(built: &bench_engine::Built, fqbn: &str) -> Self {
        let mut platforms: Vec<Pinned> = [&built.board, &built.core]
            .into_iter()
            .map(|p| Pinned {
                name: p.id(),
                version: p.version.clone(),
                from: if p.package == "arduino" {
                    String::new()
                } else {
                    p.list().unwrap_or_default()
                },
            })
            .collect();
        platforms.dedup();
        let own = built
            .libraries
            .iter()
            .filter(|l| l.place == bench_engine::library::Place::User);
        let libraries = own.map(|l| Pinned {
            name: l.name.clone(),
            version: l.version.clone(),
            from: String::new(),
        });
        Lock::new(fqbn, platforms, libraries.collect())
    }

    fn new(fqbn: &str, platforms: Vec<Pinned>, mut libraries: Vec<Pinned>) -> Self {
        libraries.sort_by(|a, b| a.name.cmp(&b.name));
        Lock {
            profile: PROFILE.into(),
            fqbn: fqbn.into(),
            platforms,
            libraries,
        }
    }

    fn yaml(&self) -> String {
        let mut out = format!(
            "# Exact versions for this project. Written by BenchIDE, read by arduino-cli.\nprofiles:\n  {}:\n",
            self.profile
        );
        // Writing to a String cannot fail.
        let _ = writeln!(out, "    fqbn: {}\n    platforms:", self.fqbn);
        for p in &self.platforms {
            let _ = writeln!(out, "      - platform: {} ({})", p.name, p.version);
            if !p.from.is_empty() {
                let _ = writeln!(out, "        platform_index_url: {}", p.from);
            }
        }
        if !self.libraries.is_empty() {
            out.push_str("    libraries:\n");
        }
        for l in &self.libraries {
            let _ = if l.from.is_empty() {
                writeln!(out, "      - {} ({})", l.name, l.version)
            } else {
                writeln!(out, "      - dir: {}", l.from)
            };
        }
        let _ = writeln!(out, "default_profile: {}", self.profile);
        out
    }

    /// Writes `sketch.yaml`. One that somebody else wrote is left alone.
    pub fn save(&self, sketch: &Path) -> Result<(), BuildError> {
        let path = sketch.join("sketch.yaml");
        if std::fs::read_to_string(&path).is_ok_and(|t| !t.contains("Written by BenchIDE")) {
            return Err(BuildError::Other(
                "This sketch has its own sketch.yaml. Add the versions there by hand.".into(),
            ));
        }
        std::fs::write(&path, self.yaml()).map_err(|e| BuildError::Other(format!("sketch.yaml was not written: {e}")))
    }

    /// Removes our `sketch.yaml`, and only ours.
    pub fn remove(sketch: &Path) -> Result<(), BuildError> {
        let path = sketch.join("sketch.yaml");
        match std::fs::read_to_string(&path) {
            Ok(text) if text.contains("Written by BenchIDE") => {
                std::fs::remove_file(&path).map_err(|e| BuildError::Other(e.to_string()))
            }
            Ok(_) => Err(BuildError::Other(
                "This sketch.yaml was not written by the app, so it stays.".into(),
            )),
            Err(_) => Ok(()),
        }
    }
}

impl Catalog {
    /// The versions a sketch is pinned to, if it is.
    pub async fn lock(&mut self, sketch: &Path) -> Result<Option<Lock>, BuildError> {
        let request = pb::LoadSketchRequest {
            sketch_path: sketch.to_string_lossy().into_owned(),
        };
        let sketch = self
            .client
            .load_sketch(request)
            .await
            .map_err(other)?
            .into_inner()
            .sketch;
        Ok(sketch
            .and_then(|s| s.default_profile)
            .filter(|p| !p.name.is_empty())
            .map(|p| Lock {
                profile: p.name,
                fqbn: p.fqbn,
                platforms: p
                    .platforms
                    .into_iter()
                    .map(|p| Pinned {
                        name: p.id,
                        version: p.version.unwrap_or_default(),
                        from: p.index_url.unwrap_or_default(),
                    })
                    .collect(),
                libraries: p
                    .libraries
                    .into_iter()
                    .filter_map(|l| {
                        use pb::profile_library_reference::Library;
                        Some(match l.library? {
                            Library::IndexLibrary(l) => Pinned {
                                name: l.name,
                                version: l.version,
                                from: String::new(),
                            },
                            Library::LocalLibrary(l) => Pinned {
                                name: l.path.clone(),
                                version: String::new(),
                                from: l.path,
                            },
                        })
                    })
                    .collect(),
            }))
    }
}

impl BuildService {
    /// A compiler that sees only the pinned versions. Downloads those it has never fetched before; after that it
    /// works without internet.
    pub async fn pinned(
        &self,
        sketch: &Path,
        profile: &str,
        mut on_step: impl FnMut(Install),
    ) -> Result<Compiler, BuildError> {
        let mut client = self.client.clone();
        let instance = client
            .create(pb::CreateRequest {})
            .await
            .map_err(other)?
            .into_inner()
            .instance;
        let instance = instance.ok_or_else(|| BuildError::Other("arduino-cli gave no instance.".into()))?;
        let request = pb::InitRequest {
            instance: Some(instance),
            profile: profile.into(),
            sketch_path: sketch.to_string_lossy().into_owned(),
        };
        let mut stream = client.init(request).await.map_err(other)?.into_inner();
        let mut label = String::new();
        let mut problems = Vec::new();
        while let Some(response) = stream.message().await.map_err(other)? {
            match response.message {
                Some(init_response::Message::InitProgress(p)) => {
                    if let Some(p) = p.download_progress {
                        crate::packages::downloaded(p, &mut label, &mut on_step);
                    }
                }
                Some(init_response::Message::Error(status)) => problems.push(status.message),
                _ => {}
            }
        }
        if problems.is_empty() {
            // Our engine knows only what is installed for everyone.
            Ok(Compiler {
                client,
                instance,
                folders: None,
                cache: None,
            })
        } else {
            Err(BuildError::Other(format!(
                "The pinned versions could not be loaded: {}",
                problems.join(" ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strangers_file_is_neither_overwritten_nor_removed() {
        let folder = std::env::temp_dir().join(format!("bench-lock-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let lock = Lock {
            profile: PROFILE.into(),
            fqbn: "arduino:avr:uno".into(),
            platforms: vec![Pinned {
                name: "arduino:avr".into(),
                version: "1.8.6".into(),
                from: String::new(),
            }],
            libraries: vec![Pinned {
                name: "Servo".into(),
                version: "1.2.2".into(),
                from: String::new(),
            }],
        };
        lock.save(&folder).unwrap();
        lock.save(&folder).unwrap();
        let text = std::fs::read_to_string(folder.join("sketch.yaml")).unwrap();
        assert!(
            text.contains("- platform: arduino:avr (1.8.6)\n") && text.contains("- Servo (1.2.2)\n"),
            "{text}"
        );
        Lock::remove(&folder).unwrap();
        assert!(!folder.join("sketch.yaml").exists());
        std::fs::write(folder.join("sketch.yaml"), "profiles: {}\n").unwrap();
        assert!(lock.save(&folder).is_err() && Lock::remove(&folder).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
