//! Boards, board support and libraries, for the window.

use std::path::{Path, PathBuf};

use bench_engine::store::Store;
use bench_engine::{Error, Profile, Step};
use serde::Serialize;

use crate::pins::{BoardMap, board_map};
use crate::{
    BoardOption, BuildError, Compiler, Dependency, Example, Lock, Package, Properties, Sought, away, cache, follow,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoardDetails {
    pub name: String,
    pub options: Vec<BoardOption>,
    /// Id and name.
    pub programmers: Vec<(String, String)>,
    /// The board's pins, if its package describes them.
    pub map: Option<BoardMap>,
}

/// What is installed and what could be. Copies share what they have read, so a search never waits for a compile.
#[derive(Clone)]
pub struct Catalog {
    pub(crate) store: Store,
}

impl Catalog {
    async fn ask<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Store) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, BuildError> {
        let store = self.store.clone();
        away(move || work(&store)).await
    }

    async fn change<T: Send + 'static>(
        &self,
        on_step: impl FnMut(Step),
        work: impl FnOnce(&Store, &mut dyn FnMut(Step)) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, BuildError> {
        let store = self.store.clone();
        follow(on_step, move |sender| work(&store, &mut |step| drop(sender.send(step)))).await
    }

    pub fn compiler(&self) -> Compiler {
        Compiler {
            folders: self.store.folders().clone(),
            cache: None,
        }
    }

    pub fn add_list(&mut self, url: &str) {
        self.store.add_list(url);
    }

    /// Every board of every installed platform: its FQBN and name.
    pub async fn boards(&self) -> Result<Vec<(String, String)>, BuildError> {
        self.ask(|s| Ok(s.boards())).await
    }

    /// The menus of a board. `fqbn` may carry choices already, which are then marked.
    pub async fn details(&self, fqbn: &str) -> Result<BoardDetails, BuildError> {
        let fqbn = fqbn.to_string();
        self.ask(move |s| {
            let d = s.details(&fqbn)?;
            Ok(BoardDetails {
                map: board_map(&Properties::from_pairs(d.properties.iter())),
                name: d.name,
                options: d.options,
                programmers: d.programmers,
            })
        })
        .await
    }

    /// Fetches the lists if there are none yet, as on a new computer.
    async fn lists(&self) -> Result<(), BuildError> {
        self.ask(|s| {
            if s.has_lists() {
                Ok(())
            } else {
                s.update(&mut |_| {}).map(drop)
            }
        })
        .await
    }

    pub async fn search_libraries(&self, words: &str, fqbn: &str) -> Result<Vec<Package>, BuildError> {
        self.lists().await?;
        let (words, fqbn) = (words.to_string(), fqbn.to_string());
        self.ask(move |s| s.search_libraries(&words, &fqbn)).await
    }

    /// Libraries that have these headers.
    pub async fn find_headers(&self, headers: Vec<String>, fqbn: &str) -> Result<Vec<Sought>, BuildError> {
        self.lists().await?;
        let fqbn = fqbn.to_string();
        self.ask(move |s| s.find_headers(&headers, &fqbn)).await
    }

    /// Libraries the user has installed, with newer versions if there are any.
    pub async fn libraries(&self, fqbn: &str) -> Result<Vec<Package>, BuildError> {
        let fqbn = fqbn.to_string();
        self.ask(move |s| Ok(s.libraries(&fqbn))).await
    }

    /// Example sketches of installed libraries, those of the board's own libraries included.
    pub async fn examples(&self, fqbn: &str) -> Result<Vec<Example>, BuildError> {
        let fqbn = fqbn.to_string();
        self.ask(move |s| Ok(s.examples(&fqbn))).await
    }

    /// The name and folder of every installed library.
    pub async fn library_folders(&self) -> Result<Vec<(String, PathBuf)>, BuildError> {
        self.ask(|s| Ok(s.library_folders())).await
    }

    /// What installing a library would bring along, itself included.
    pub async fn dependencies(&self, name: &str, version: &str) -> Result<Vec<Dependency>, BuildError> {
        self.lists().await?;
        let (name, version) = (name.to_string(), version.to_string());
        self.ask(move |s| s.dependencies(&name, &version)).await
    }

    pub async fn search_platforms(&self, words: &str) -> Result<Vec<Package>, BuildError> {
        self.lists().await?;
        let words = words.to_string();
        self.ask(move |s| Ok(s.search_platforms(&words))).await
    }

    /// Downloads the lists of boards and libraries. Returns what went wrong with single lists.
    pub async fn update(&self, on_step: impl FnMut(Step)) -> Result<Vec<String>, BuildError> {
        self.change(on_step, |s, on| s.update(on)).await
    }

    /// Downloads the lists and installs the platform that `fqbn` belongs to.
    pub async fn install(&self, fqbn: &str, on_step: impl FnMut(Step)) -> Result<(), BuildError> {
        let id = fqbn.split(':').take(2).collect::<Vec<_>>().join(":");
        self.change(on_step, move |s, on| {
            s.update(on)?;
            s.install_platform(&id, "", on)
        })
        .await
    }

    /// Installs board support; `id` is a platform such as `arduino:avr`. An empty version means the newest.
    pub async fn install_platform(&self, id: &str, version: &str, on_step: impl FnMut(Step)) -> Result<(), BuildError> {
        let (id, version) = (id.to_string(), version.to_string());
        self.change(on_step, move |s, on| s.install_platform(&id, &version, on))
            .await
    }

    pub async fn remove_platform(&self, id: &str) -> Result<(), BuildError> {
        let id = id.to_string();
        self.ask(move |s| s.remove_platform(&id)).await
    }

    /// Installs a library and what it depends on.
    pub async fn install_library(
        &self,
        name: &str,
        version: &str,
        on_step: impl FnMut(Step),
    ) -> Result<(), BuildError> {
        let (name, version) = (name.to_string(), version.to_string());
        self.change(on_step, move |s, on| s.install_library(&name, &version, on))
            .await
    }

    pub async fn remove_library(&self, name: &str) -> Result<(), BuildError> {
        let name = name.to_string();
        self.ask(move |s| s.remove_library(&name)).await
    }

    /// Installs from a `.zip` file or a Git address. Nobody has looked at such a library, so the app asks the user before
    /// it calls this.
    pub async fn install_from(&self, source: &str) -> Result<(), BuildError> {
        let source = source.to_string();
        self.ask(move |s| s.install_from(&source)).await
    }

    /// The versions a sketch is pinned to, if it is.
    pub async fn lock(&self, sketch: &Path) -> Result<Option<Lock>, BuildError> {
        let sketch = sketch.to_path_buf();
        self.ask(move |_| Ok(Profile::of(&sketch)?.map(Lock::from))).await
    }

    /// A compiler that sees only the pinned versions. Downloads those it has never fetched before; after that it
    /// works without internet.
    pub async fn pinned(
        &self,
        sketch: &Path,
        profile: &str,
        on_step: impl FnMut(Step),
    ) -> Result<Compiler, BuildError> {
        let (sketch, profile, cache) = (sketch.to_path_buf(), profile.to_string(), cache()?);
        let folders = self
            .change(on_step, move |s, on| s.pinned(&sketch, &profile, &cache, on))
            .await?;
        Ok(Compiler { folders, cache: None })
    }
}
