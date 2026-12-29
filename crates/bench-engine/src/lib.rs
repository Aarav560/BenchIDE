//! Builds Arduino sketches: our own replacement for `arduino-cli compile`.
//!
//! Written from Arduino's published specifications (sketches, libraries, platforms and the build process), and checked by
//! comparing the finished programs with those of `arduino-cli`. The compilers come with the board packages.

mod build;
mod config;
mod fetch;
mod gcc;
pub mod hardware;
pub mod library;
mod props;
mod prototypes;
mod sketch;
pub mod store;
pub mod upload;
mod version;

pub use build::{Built, Job, Reading, build, read};
pub use config::{Config, Profile, Wanted};
pub use gcc::{Diagnostic, absent_headers};
pub use hardware::{Board, Folders, Pins};
pub use props::{Map, foreign, split};
pub use prototypes::Insertion;
pub use sketch::Sketch;
pub use version::compare;

/// Where compiled files are kept. All of it can be made again.
pub fn cache() -> Option<std::path::PathBuf> {
    let var = |name| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
    };
    match std::env::consts::OS {
        // Short, because many Windows programs stop at paths of 260 characters.
        "windows" => Some(var("LOCALAPPDATA")?.join("BenchIDE-build")),
        "macos" => Some(var("HOME")?.join("Library/Caches/BenchIDE")),
        _ => Some(
            var("XDG_CACHE_HOME")
                .or_else(|| Some(var("HOME")?.join(".cache")))?
                .join("benchide"),
        ),
    }
}

/// A part of an installation, to show to the user.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Step {
    pub label: String,
    pub done: u64,
    /// Zero when unknown.
    pub total: u64,
}

/// Space used, such as flash or RAM.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Section {
    pub name: String,
    pub size: u64,
    pub max: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Support for {0} is not installed.")]
    MissingPlatform(String),
    #[error("The sketch has errors.")]
    Sketch {
        diagnostics: Vec<Diagnostic>,
        output: String,
    },
    #[error("The sketch is too big for this board: {0}")]
    TooBig(String),
    #[error("The build was stopped.")]
    Stopped,
    #[error("A step of the build failed: {command}\n{output}")]
    Step { command: String, output: String },
    #[error("{0}")]
    Other(String),
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Other(e.to_string())
    }
}
