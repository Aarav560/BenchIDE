//! Compiles sketches, installs boards and libraries, and suggests code. The work is done by `bench-engine`, on threads
//! of its own, so that nothing here ever holds up the window.

mod language;
mod lock;
mod packages;
mod pins;
mod props;
mod translate;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bench_engine::store::Store;
use bench_engine::{Config, Error, Folders};

pub use bench_engine::store::{BoardOption, Dependency, Example, Package, Sought};
pub use bench_engine::upload::Tools;
pub use bench_engine::{Diagnostic, Section, Step as Install, absent_headers};
pub use language::LanguageServer;
pub use lock::{Lock, Pinned};
pub use packages::{BoardDetails, Catalog};
pub use pins::{BoardMap, BoardPin};
pub use props::Properties;

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("Support for {0} is not installed.")]
    MissingPlatform(String),
    #[error("The sketch has errors.")]
    Sketch {
        diagnostics: Vec<Diagnostic>,
        output: String,
    },
    #[error("The sketch is too big for this board: {0}")]
    TooBig(String),
    #[error("A step of the build failed that has nothing to do with your code. The board's package may be damaged.")]
    Step { output: String },
    #[error("{0}")]
    Other(String),
}

impl From<Error> for BuildError {
    fn from(e: Error) -> Self {
        match e {
            Error::Sketch { diagnostics, output } => BuildError::Sketch { diagnostics, output },
            Error::MissingPlatform(name) => BuildError::MissingPlatform(name),
            Error::TooBig(message) => BuildError::TooBig(message),
            Error::Step { command, output } => BuildError::Step {
                output: format!("{command}\n{output}"),
            },
            other => BuildError::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Built {
    /// Where the compiled files are.
    pub folder: PathBuf,
    pub properties: Properties,
    pub sections: Vec<Section>,
    pub warnings: Vec<Diagnostic>,
    /// The versions this build used.
    pub lock: Lock,
}

/// What to compile. `unsaved` replaces files on disk, by path relative to the sketch, so a
/// background build can see what is in the editor without saving it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Job {
    pub sketch: PathBuf,
    pub fqbn: String,
    pub unsaved: HashMap<String, String>,
    /// `none`, `default`, `more` or `all`. Empty means default.
    pub warnings: String,
}

impl Job {
    fn work(&self, cache: PathBuf) -> bench_engine::Job {
        bench_engine::Job {
            sketch: self.sketch.clone(),
            fqbn: self.fqbn.clone(),
            unsaved: self.unsaved.clone(),
            warnings: self.warnings.clone(),
            cache,
            folder: None,
        }
    }
}

/// Finds what is installed, with the user's own Arduino settings or those in `config`. `lists` are more board lists, for
/// this app only: the user's settings are never changed.
pub fn open(config: Option<&Path>, lists: &[String]) -> Result<Catalog, BuildError> {
    let config = Config::find(config);
    let config = config.ok_or_else(|| BuildError::Other("Windows did not say where your documents are.".into()))?;
    let mut store = Store::new(config);
    for list in lists {
        store.add_list(list);
    }
    Ok(Catalog { store })
}

fn cache() -> Result<PathBuf, BuildError> {
    bench_engine::cache().ok_or_else(|| BuildError::Other("There is no folder for the build.".into()))
}

/// Does slow work on a thread where that is allowed.
async fn away<T: Send + 'static>(work: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Result<T, BuildError> {
    let done = tokio::task::spawn_blocking(work).await;
    Ok(done.map_err(|e| BuildError::Other(e.to_string()))??)
}

/// The same for work that says how far it is.
async fn follow<T: Send + 'static, S: Send + 'static>(
    mut on_step: impl FnMut(S),
    work: impl FnOnce(&tokio::sync::mpsc::UnboundedSender<S>) -> Result<T, Error> + Send + 'static,
) -> Result<T, BuildError> {
    let (sender, mut steps) = tokio::sync::mpsc::unbounded_channel();
    let task = tokio::task::spawn_blocking(move || work(&sender));
    // The channel closes when the work is over.
    while let Some(step) = steps.recv().await {
        on_step(step);
    }
    Ok(task.await.map_err(|e| BuildError::Other(e.to_string()))??)
}

/// Stops the engine when the caller no longer waits.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub struct Compiler {
    folders: Folders,
    cache: Option<PathBuf>,
}

impl Compiler {
    /// Keeps compiled files somewhere else than usual.
    #[must_use]
    pub fn with_cache(mut self, cache: PathBuf) -> Self {
        self.cache = Some(cache);
        self
    }

    /// Compiles a sketch. Dropping the returned future cancels the build.
    pub async fn compile(&self, job: &Job, mut on_percent: impl FnMut(f32)) -> Result<Built, BuildError> {
        let cache = self.cache.clone().map_or_else(cache, Ok)?;
        let (work, folders) = (job.work(cache), self.folders.clone());
        let stop = Stop(Arc::default());
        let flag = stop.0.clone();
        let built = follow(
            |part: f32| on_percent(part * 100.0),
            move |sender| {
                bench_engine::build(&folders, &work, &flag, &|part| {
                    // Nobody listens any more when the build was stopped.
                    let _ = sender.send(part);
                })
            },
        )
        .await?;
        Ok(Built {
            lock: Lock::of(&built, &job.fqbn),
            folder: built.folder,
            properties: Properties::from_pairs(built.properties.iter()),
            sections: built.sections,
            warnings: built.warnings,
        })
    }

    /// The tools that put a program on a board, from the same versions of the packages.
    pub fn tools(&self, fqbn: &str, programmer: Option<&str>) -> Result<Tools, BuildError> {
        Ok(Tools::new(&self.folders, fqbn, programmer)?)
    }
}

/// Finds a program that came with the app: beside our own first, then on the PATH, then the copy inside an Arduino IDE 2.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.to_path_buf()));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let ide = ide_folders(var("LOCALAPPDATA"), var("ProgramFiles"));
    first(name, beside.into_iter().chain(std::env::split_paths(&path)).chain(ide))
}

/// Where Arduino IDE 2 keeps its copy on Windows, installed for one person or for everyone.
fn ide_folders(local: Option<PathBuf>, program_files: Option<PathBuf>) -> impl Iterator<Item = PathBuf> {
    [local.map(|dir| dir.join("Programs")), program_files]
        .into_iter()
        .flatten()
        .map(|dir| dir.join("Arduino IDE/resources/app/lib/backend/resources"))
}

fn first(name: &str, folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    folders.map(|dir| dir.join(&name)).find(|file| file.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_copy_inside_an_arduino_ide() {
        let root = std::env::temp_dir().join(format!("bench-tool-{}", std::process::id()));
        let folder = root.join("Programs/Arduino IDE/resources/app/lib/backend/resources");
        let tool = folder.join(format!("clangd{}", std::env::consts::EXE_SUFFIX));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&tool, "").unwrap();
        let found = first("clangd", ide_folders(Some(root.clone()), None));
        let nothing = first("clangd", ide_folders(None, Some(root.clone())));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((found, nothing), (Some(tool), None));
    }
}
