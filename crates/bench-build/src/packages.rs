//! Boards, board support and libraries, as `arduino-cli` sees them.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::pb::{self, download_progress::Message as Download};
use crate::pins::{BoardMap, board_map};
use crate::{BuildError, BuildService, Client, Install, Properties, other, platform};

/// Enough to choose from; a longer list only slows the window down.
const MOST: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoardOption {
    pub id: String,
    pub label: String,
    /// Id, label and whether it is in use.
    pub values: Vec<(String, String, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoardDetails {
    pub name: String,
    pub options: Vec<BoardOption>,
    /// Id and name.
    pub programmers: Vec<(String, String)>,
    /// The board's pins, if its package describes them.
    pub map: Option<BoardMap>,
    /// Where its maker shows them.
    pub pinout: String,
}

/// A library or a platform, in the same words, so that one list can show both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Package {
    /// What to install: a library's name or a platform such as `arduino:avr`.
    pub id: String,
    pub name: String,
    pub author: String,
    pub about: String,
    pub website: String,
    /// Empty when not installed.
    pub installed: String,
    /// Newest first.
    pub versions: Vec<String>,
    /// Whether it claims to work with the board asked about.
    pub fits: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Dependency {
    pub name: String,
    pub needed: String,
    /// Empty when not installed.
    pub installed: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Example {
    pub library: String,
    pub name: String,
    pub path: PathBuf,
}

/// Reads what is available. A separate handle, so that a search never waits for a compile.
#[derive(Clone)]
pub struct Catalog {
    pub(crate) client: Client,
    pub(crate) instance: pb::Instance,
}

fn fits(architectures: &[String], fqbn: &str) -> bool {
    let wanted = fqbn.split(':').nth(1).unwrap_or_default();
    architectures.is_empty() || architectures.iter().any(|a| a == "*" || a.eq_ignore_ascii_case(wanted))
}

/// Newest first. Parts that are not numbers count as older, so that 2.0.0-rc1 comes after 2.0.0.
fn sort_versions(versions: &mut [String]) {
    let key = |v: &String| -> Vec<(bool, u64)> {
        let (main, rest) = v.split_once('-').map_or((v.as_str(), ""), |(m, r)| (m, r));
        let mut parts: Vec<_> = main.split('.').map(|p| (true, p.parse().unwrap_or(0))).collect();
        parts.resize(4, (true, 0));
        parts.push((rest.is_empty(), 0));
        parts
    };
    versions.sort_by(|a, b| key(b).cmp(&key(a)).then_with(|| b.cmp(a)));
}

impl Catalog {
    /// Every board of every installed platform: its FQBN and name.
    pub async fn boards(&mut self) -> Result<Vec<(String, String)>, BuildError> {
        let request = pb::BoardListAllRequest {
            instance: Some(self.instance),
            ..Default::default()
        };
        let boards = self
            .client
            .board_list_all(request)
            .await
            .map_err(other)?
            .into_inner()
            .boards;
        Ok(boards.into_iter().map(|b| (b.fqbn, b.name)).collect())
    }

    /// The menus of a board. `fqbn` may carry choices already, which are then marked.
    pub async fn details(&mut self, fqbn: &str) -> Result<BoardDetails, BuildError> {
        let request = pb::BoardDetailsRequest {
            instance: Some(self.instance),
            fqbn: fqbn.into(),
            ..Default::default()
        };
        let d = self.client.board_details(request).await.map_err(other)?.into_inner();
        Ok(BoardDetails {
            map: board_map(&Properties::new(&d.build_properties)),
            pinout: d.pinout,
            name: d.name,
            options: d
                .config_options
                .into_iter()
                .map(|o| BoardOption {
                    id: o.option,
                    label: o.option_label,
                    values: o
                        .values
                        .into_iter()
                        .map(|v| (v.value, v.value_label, v.selected))
                        .collect(),
                })
                .collect(),
            programmers: d.programmers.into_iter().map(|p| (p.id, p.name)).collect(),
        })
    }

    pub async fn search_libraries(&mut self, words: &str, fqbn: &str) -> Result<Vec<Package>, BuildError> {
        let request = pb::LibrarySearchRequest {
            instance: Some(self.instance),
            search_args: words.into(),
            omit_releases_details: true,
        };
        let found = self
            .client
            .library_search(request)
            .await
            .map_err(other)?
            .into_inner()
            .libraries;
        let mine: BTreeMap<_, _> = self
            .libraries(fqbn)
            .await?
            .into_iter()
            .map(|p| (p.id.clone(), p.installed))
            .collect();
        let mut found: Vec<Package> = found
            .into_iter()
            .filter_map(|l| {
                let latest = l.latest?;
                let mut versions = l.available_versions;
                sort_versions(&mut versions);
                Some(Package {
                    installed: mine.get(&l.name).cloned().unwrap_or_default(),
                    id: l.name.clone(),
                    name: l.name,
                    author: latest.author,
                    about: latest.sentence,
                    website: latest.website,
                    versions,
                    fits: fits(&latest.architectures, fqbn),
                    size: latest.resources.map_or(0, |r| r.size.max(0) as u64),
                })
            })
            .collect();
        // Whoever types "servo" wants Servo first, not every library that mentions one.
        let words = words.trim().to_lowercase();
        found.sort_by_key(|p| {
            let name = p.name.to_lowercase();
            (
                name != words,
                !name.starts_with(&words),
                !name.contains(&words),
                !p.fits,
                name,
            )
        });
        found.truncate(MOST);
        Ok(found)
    }

    /// Libraries the user has installed, with newer versions if there are any.
    pub async fn libraries(&mut self, fqbn: &str) -> Result<Vec<Package>, BuildError> {
        let all = self.installed(fqbn).await?;
        let mut all: Vec<Package> = all
            .into_iter()
            .filter_map(|l| Some((l.library?, l.release)))
            .filter(|(l, _)| l.location() == pb::LibraryLocation::User)
            .map(|(l, newer)| Package {
                fits: l
                    .compatible_with
                    .get(fqbn)
                    .copied()
                    .unwrap_or_else(|| fits(&l.architectures, fqbn)),
                versions: newer.into_iter().map(|r| r.version).collect(),
                id: l.name.clone(),
                name: l.name,
                author: l.author,
                about: l.sentence,
                website: l.website,
                installed: l.version,
                size: 0,
            })
            .collect();
        all.sort_by_key(|p| p.name.to_lowercase());
        Ok(all)
    }

    /// Example sketches of installed libraries, those of the board's own libraries included.
    pub async fn examples(&mut self, fqbn: &str) -> Result<Vec<Example>, BuildError> {
        let mut all: Vec<Example> = self
            .installed(fqbn)
            .await?
            .into_iter()
            .filter_map(|l| l.library)
            .flat_map(|l| {
                let library = l.name;
                l.examples.into_iter().map(move |path| {
                    let path = PathBuf::from(path);
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    Example {
                        library: library.clone(),
                        name,
                        path,
                    }
                })
            })
            .collect();
        all.sort_by_key(|e| (e.library.to_lowercase(), e.name.to_lowercase()));
        all.dedup();
        Ok(all)
    }

    /// The name and folder of every installed library.
    pub async fn library_folders(&mut self) -> Result<Vec<(String, PathBuf)>, BuildError> {
        let all = self.installed("").await?.into_iter().filter_map(|l| l.library);
        Ok(all.map(|l| (l.name, PathBuf::from(l.install_dir))).collect())
    }

    async fn installed(&mut self, fqbn: &str) -> Result<Vec<pb::InstalledLibrary>, BuildError> {
        let request = pb::LibraryListRequest {
            instance: Some(self.instance),
            all: true,
            fqbn: fqbn.into(),
            ..Default::default()
        };
        match self.client.library_list(request.clone()).await {
            Ok(r) => Ok(r.into_inner().installed_libraries),
            // A board whose platform is not installed cannot be asked about.
            Err(_) => {
                let request = pb::LibraryListRequest {
                    fqbn: String::new(),
                    ..request
                };
                Ok(self
                    .client
                    .library_list(request)
                    .await
                    .map_err(other)?
                    .into_inner()
                    .installed_libraries)
            }
        }
    }

    /// What installing a library would bring along, itself included.
    pub async fn dependencies(&mut self, name: &str, version: &str) -> Result<Vec<Dependency>, BuildError> {
        let request = pb::LibraryResolveDependenciesRequest {
            instance: Some(self.instance),
            name: name.into(),
            version: version.into(),
            ..Default::default()
        };
        let found = self
            .client
            .library_resolve_dependencies(request)
            .await
            .map_err(other)?
            .into_inner()
            .dependencies;
        Ok(found
            .into_iter()
            .map(|d| Dependency {
                name: d.name,
                needed: d.version_required,
                installed: d.version_installed,
            })
            .collect())
    }

    pub async fn search_platforms(&mut self, words: &str) -> Result<Vec<Package>, BuildError> {
        let request = pb::PlatformSearchRequest {
            instance: Some(self.instance),
            search_args: words.into(),
            ..Default::default()
        };
        let found = self
            .client
            .platform_search(request)
            .await
            .map_err(other)?
            .into_inner()
            .search_output;
        let mut found: Vec<Package> = found
            .into_iter()
            .filter_map(|p| {
                let meta = p.metadata?;
                let mut versions: Vec<String> = p.releases.keys().cloned().collect();
                sort_versions(&mut versions);
                let latest = p
                    .releases
                    .get(&p.latest_version)
                    .or_else(|| p.releases.values().next())?;
                let boards: Vec<_> = latest.boards.iter().map(|b| b.name.as_str()).collect();
                Some(Package {
                    id: meta.id,
                    name: latest.name.clone(),
                    author: meta.maintainer,
                    about: boards.join(", "),
                    website: meta.website,
                    installed: p.installed_version,
                    versions,
                    fits: latest.compatible,
                    size: 0,
                })
            })
            .collect();
        found.sort_by_key(|p| (p.installed.is_empty(), p.name.to_lowercase()));
        found.truncate(MOST);
        Ok(found)
    }
}

/// Reads an answer to its end and passes its progress on. The answers differ only in their type.
macro_rules! follow {
    ($stream:expr, $kind:ident, $on:expr) => {{
        let mut stream = $stream.await.map_err(other)?.into_inner();
        let mut label = String::new();
        while let Some(response) = stream.message().await.map_err(other)? {
            match response.message {
                Some(pb::$kind::Message::Progress(p)) => downloaded(p, &mut label, $on),
                Some(pb::$kind::Message::TaskProgress(t)) if !t.name.is_empty() => {
                    $on(Install {
                        label: t.name,
                        done: 0,
                        total: 0,
                    });
                }
                _ => {}
            }
        }
    }};
}

/// The same for answers without downloads.
macro_rules! finish {
    ($stream:expr) => {{
        let mut stream = $stream.await.map_err(other)?.into_inner();
        while stream.message().await.map_err(other)?.is_some() {}
    }};
}

pub(crate) fn downloaded(p: pb::DownloadProgress, label: &mut String, on_step: &mut impl FnMut(Install)) {
    match p.message {
        Some(Download::Start(start)) => *label = format!("Downloading {}", start.label),
        Some(Download::Update(u)) => on_step(Install {
            label: label.clone(),
            done: u.downloaded.max(0) as u64,
            total: u.total_size.max(0) as u64,
        }),
        _ => {}
    }
}

impl BuildService {
    pub fn catalog(&self) -> Catalog {
        Catalog {
            client: self.client.clone(),
            instance: self.instance,
        }
    }

    /// Downloads the lists of boards and libraries.
    pub async fn update(&mut self, mut on_step: impl FnMut(Install)) -> Result<(), BuildError> {
        on_step(Install {
            label: "Updating the lists of boards and libraries".into(),
            done: 0,
            total: 0,
        });
        let instance = Some(self.instance);
        finish!(self.client.update_index(pb::UpdateIndexRequest {
            instance,
            ..Default::default()
        }));
        finish!(self.client.update_libraries_index(pb::UpdateLibrariesIndexRequest {
            instance,
            ..Default::default()
        }));
        self.reload().await
    }

    /// Installs board support; `id` is a platform such as `arduino:avr`. An empty version means the newest.
    pub async fn install_platform(
        &mut self,
        id: &str,
        version: &str,
        mut on_step: impl FnMut(Install),
    ) -> Result<(), BuildError> {
        let (package, architecture) = platform(id)?;
        let request = pb::PlatformInstallRequest {
            instance: Some(self.instance),
            platform_package: package.into(),
            architecture: architecture.into(),
            version: version.into(),
            ..Default::default()
        };
        follow!(
            self.client.platform_install(request),
            platform_install_response,
            &mut on_step
        );
        self.reload().await
    }

    pub async fn remove_platform(&mut self, id: &str) -> Result<(), BuildError> {
        let (package, architecture) = platform(id)?;
        finish!(self.client.platform_uninstall(pb::PlatformUninstallRequest {
            instance: Some(self.instance),
            platform_package: package.into(),
            architecture: architecture.into(),
            ..Default::default()
        }));
        self.reload().await
    }

    /// Installs a library and what it depends on.
    pub async fn install_library(
        &mut self,
        name: &str,
        version: &str,
        mut on_step: impl FnMut(Install),
    ) -> Result<(), BuildError> {
        let request = pb::LibraryInstallRequest {
            instance: Some(self.instance),
            name: name.into(),
            version: version.into(),
            ..Default::default()
        };
        follow!(
            self.client.library_install(request),
            library_install_response,
            &mut on_step
        );
        self.reload().await
    }

    pub async fn remove_library(&mut self, name: &str) -> Result<(), BuildError> {
        finish!(self.client.library_uninstall(pb::LibraryUninstallRequest {
            instance: Some(self.instance),
            name: name.into(),
            ..Default::default()
        }));
        self.reload().await
    }

    /// Installs from a `.zip` file or a Git address. `arduino-cli` wants this allowed first, because nobody has
    /// looked at such a library; the app asks the user before it calls this.
    pub async fn install_from(&mut self, source: &str) -> Result<(), BuildError> {
        self.set("library.enable_unsafe_install", "true").await?;
        let instance = Some(self.instance);
        let result = async {
            if source.to_lowercase().ends_with(".zip") && !source.contains("://") {
                finish!(self.client.zip_library_install(pb::ZipLibraryInstallRequest {
                    instance,
                    path: source.into(),
                    overwrite: true
                }));
            } else {
                finish!(self.client.git_library_install(pb::GitLibraryInstallRequest {
                    instance,
                    url: source.into(),
                    overwrite: true
                }));
            }
            Ok(())
        }
        .await;
        self.set("library.enable_unsafe_install", "false").await?;
        result?;
        self.reload().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_sorted_as_numbers() {
        let mut v: Vec<String> = ["1.9.0", "1.10.0", "2.0.0-rc1", "2.0.0", "1.2"]
            .map(String::from)
            .into();
        sort_versions(&mut v);
        assert_eq!(v, ["2.0.0", "2.0.0-rc1", "1.10.0", "1.9.0", "1.2"]);
    }

    #[test]
    fn a_library_fits_by_architecture() {
        assert!(fits(&["*".into()], "esp32:esp32:esp32"));
        assert!(fits(&["avr".into(), "ESP32".into()], "esp32:esp32:esp32"));
        assert!(!fits(&["avr".into()], "esp32:esp32:esp32"));
    }
}
