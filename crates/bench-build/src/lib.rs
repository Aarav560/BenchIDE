//! Compiles sketches and installs board support, through `arduino-cli` running as a daemon.
//!
//! One daemon serves the whole app, so indexes are loaded once instead of on every compile.

mod language;
mod lock;
mod own;
mod packages;
mod pins;
mod props;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tonic::transport::Channel;

pub use bench_engine::{Diagnostic, Section};
pub use language::LanguageServer;
pub use lock::{Lock, Pinned};
pub use packages::{BoardDetails, BoardOption, Catalog, Dependency, Example, Package};
pub use pins::{BoardMap, BoardPin};
pub use props::Properties;

#[allow(clippy::all, clippy::pedantic, dead_code)]
mod rpc {
    // The nesting mirrors the package names, because the generated code refers to its neighbours by path.
    pub mod cc {
        pub mod arduino {
            pub mod cli {
                pub mod commands {
                    pub mod v1 {
                        tonic::include_proto!("cc.arduino.cli.commands.v1");
                    }
                }
            }
        }
    }
    pub mod google {
        pub mod rpc {
            tonic::include_proto!("google.rpc");
        }
    }
}
use rpc::cc::arduino::cli::commands::v1::arduino_core_service_client::ArduinoCoreServiceClient;
use rpc::cc::arduino::cli::commands::v1::{self as pb, compile_response, init_response};

type Client = ArduinoCoreServiceClient<Channel>;

/// The daemon's own limit for one message.
const MAX_MESSAGE: usize = 16 * 1024 * 1024;
const START_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("The Arduino compiler (arduino-cli) was not found.")]
    NoCompiler,
    #[error("The Arduino compiler did not start: {0}")]
    NotStarted(String),
    #[error("Support for {0} is not installed.")]
    MissingPlatform(String),
    #[error("The sketch has errors.")]
    Sketch {
        diagnostics: Vec<Diagnostic>,
        output: String,
    },
    #[error("The sketch is too big for this board: {0}")]
    TooBig(String),
    #[error("{0}")]
    Other(String),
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
    /// Why `arduino-cli` built it after our own engine gave up.
    pub fallback: Option<String>,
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

pub struct BuildService {
    folders: Option<bench_engine::Folders>,
    client: Client,
    instance: pb::Instance,
    port: u16,
    /// Problems found while loading platforms and libraries. Not fatal: other boards still work.
    pub problems: Vec<String>,
    _daemon: Child,
}

impl BuildService {
    /// Starts the daemon and loads what is installed. `config` is an `arduino-cli.yaml`, if any.
    pub async fn start(cli: &Path, config: Option<&Path>) -> Result<Self, BuildError> {
        let mut command = Command::new(cli);
        command.args(["daemon", "--port", "0", "--json"]);
        if let Some(config) = config {
            command.arg("--config-file").arg(config);
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut daemon = command
            // The daemon stops when its input closes, so it cannot outlive us, even after a crash.
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => BuildError::NoCompiler,
                _ => BuildError::NotStarted(e.to_string()),
            })?;
        let output = daemon
            .stdout
            .take()
            .ok_or_else(|| BuildError::NotStarted("it has no output".into()))?;
        let mut lines = BufReader::new(output).lines();
        let port = tokio::time::timeout(START_TIMEOUT, async {
            let mut text = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                text.push_str(&line);
                if let Some(port) = daemon_port(&text) {
                    return Ok(port);
                }
            }
            Err(BuildError::NotStarted(if text.is_empty() {
                "it stopped at once".into()
            } else {
                text
            }))
        })
        .await
        .map_err(|_| BuildError::NotStarted("it did not answer in 20 seconds".into()))??;
        // Keep reading, or a chatty daemon would block on a full pipe.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });

        let mut client = ArduinoCoreServiceClient::connect(format!("http://127.0.0.1:{port}"))
            .await
            .map_err(|e| BuildError::NotStarted(e.to_string()))?
            .max_decoding_message_size(MAX_MESSAGE)
            .max_encoding_message_size(MAX_MESSAGE);
        let instance = client
            .create(pb::CreateRequest {})
            .await
            .map_err(other)?
            .into_inner()
            .instance;
        let instance = instance.ok_or_else(|| BuildError::NotStarted("it gave no instance".into()))?;
        let mut service = BuildService {
            folders: None,
            client,
            instance,
            port,
            problems: Vec::new(),
            _daemon: daemon,
        };
        // Asked, not worked out: both must build with the same libraries.
        if let (Some(data), Some(user)) = (
            service.folder_setting("directories.data").await,
            service.folder_setting("directories.user").await,
        ) {
            service.folders = Some(bench_engine::Folders { data, user });
        }
        service.reload().await?;
        Ok(service)
    }

    /// Loads installed platforms and libraries again, after something was installed.
    pub async fn reload(&mut self) -> Result<(), BuildError> {
        let request = pb::InitRequest {
            instance: Some(self.instance),
            ..Default::default()
        };
        let mut stream = self.client.init(request).await.map_err(other)?.into_inner();
        self.problems.clear();
        while let Some(response) = stream.message().await.map_err(other)? {
            if let Some(init_response::Message::Error(status)) = response.message {
                self.problems.push(status.message);
            }
        }
        Ok(())
    }

    /// Where other programs reach the daemon.
    pub fn address(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// A second handle to the same daemon, so that a compile does not block other calls.
    pub fn compiler(&self) -> Compiler {
        Compiler {
            client: self.client.clone(),
            instance: self.instance,
            folders: self.folders.clone(),
            cache: None,
        }
    }

    /// Adds board lists for this run only. The user's own configuration file is never changed.
    pub async fn add_indexes(&mut self, urls: &[&str]) -> Result<(), BuildError> {
        const KEY: &str = "board_manager.additional_urls";
        let request = pb::SettingsGetValueRequest {
            key: KEY.into(),
            value_format: "json".into(),
        };
        let current = self.client.settings_get_value(request).await.map_err(other)?;
        let mut all: Vec<String> = serde_json::from_str(&current.into_inner().encoded_value).unwrap_or_default();
        for url in urls {
            if !all.iter().any(|u| u == url) {
                all.push(url.to_string());
            }
        }
        let all = serde_json::to_string(&all).map_err(|e| BuildError::Other(e.to_string()))?;
        self.set(KEY, &all).await
    }

    async fn folder_setting(&mut self, key: &str) -> Option<PathBuf> {
        let request = pb::SettingsGetValueRequest {
            key: key.into(),
            value_format: "json".into(),
        };
        let value = self.client.settings_get_value(request).await.ok()?.into_inner();
        let folder: String = serde_json::from_str(&value.encoded_value).ok()?;
        (!folder.is_empty()).then(|| folder.into())
    }

    /// Changes a setting of this run, given as JSON.
    async fn set(&mut self, key: &str, json: &str) -> Result<(), BuildError> {
        let request = pb::SettingsSetValueRequest {
            key: key.into(),
            encoded_value: json.into(),
            value_format: "json".into(),
        };
        self.client.settings_set_value(request).await.map_err(other).map(drop)
    }

    /// Downloads the board list and installs the platform that `fqbn` belongs to.
    pub async fn install(&mut self, fqbn: &str, mut on_step: impl FnMut(Install)) -> Result<(), BuildError> {
        self.update(&mut on_step).await?;
        self.install_platform(fqbn, "", on_step).await
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Install {
    pub label: String,
    pub done: u64,
    /// Zero when unknown.
    pub total: u64,
}

#[derive(Clone)]
pub struct Compiler {
    client: Client,
    instance: pb::Instance,
    /// Where our own engine finds boards and libraries. Without it, `arduino-cli` builds.
    folders: Option<bench_engine::Folders>,
    cache: Option<PathBuf>,
}

impl Compiler {
    /// Keeps compiled files somewhere else than usual.
    #[must_use]
    pub fn with_cache(mut self, cache: PathBuf) -> Self {
        self.cache = Some(cache);
        self
    }

    /// Leaves the building to `arduino-cli`.
    #[must_use]
    pub fn with_cli(mut self) -> Self {
        self.folders = None;
        self
    }

    /// Compiles a sketch. Dropping the returned future cancels the build.
    ///
    /// Our own engine does it. When a step fails that has nothing to do with the user's code, `arduino-cli` gets a try:
    /// a board package may use something that we do not know.
    pub async fn compile(&mut self, job: &Job, mut on_percent: impl FnMut(f32)) -> Result<Built, BuildError> {
        if let Some(folders) = self.folders.clone() {
            match own::compile(folders, self.cache.clone(), job, &mut on_percent).await {
                Err(BuildError::Other(reason)) => {
                    let mut built = self.compile_with_cli(job, on_percent).await?;
                    built.fallback = Some(reason);
                    return Ok(built);
                }
                result => return result,
            }
        }
        self.compile_with_cli(job, on_percent).await
    }

    async fn compile_with_cli(&mut self, job: &Job, mut on_percent: impl FnMut(f32)) -> Result<Built, BuildError> {
        // No build path is passed: that would switch off the shared cache of compiled cores.
        let request = pb::CompileRequest {
            instance: Some(self.instance),
            fqbn: job.fqbn.clone(),
            sketch_path: job.sketch.to_string_lossy().into_owned(),
            warnings: if job.warnings.is_empty() {
                "default".into()
            } else {
                job.warnings.clone()
            },
            source_override: job.unsaved.clone(),
            ..Default::default()
        };
        let mut stream = self
            .client
            .compile(request)
            .await
            .map_err(|e| failed(e, job, None, ""))?
            .into_inner();
        let mut output = Vec::new();
        let mut result = None;
        loop {
            match stream.message().await {
                Ok(Some(response)) => match response.message {
                    Some(compile_response::Message::ErrStream(bytes)) => output.extend(bytes),
                    Some(compile_response::Message::Progress(p)) => on_percent(p.percent),
                    Some(compile_response::Message::Result(r)) => result = Some(r),
                    _ => {}
                },
                Ok(None) => break,
                Err(status) => return Err(failed(status, job, result, &String::from_utf8_lossy(&output))),
            }
        }
        let result = result.ok_or_else(|| BuildError::Other("The compiler gave no result.".into()))?;
        Ok(Built {
            folder: PathBuf::from(&result.build_path),
            properties: Properties::new(&result.build_properties),
            sections: result
                .executable_sections_size
                .iter()
                .map(|s| Section {
                    name: s.name.clone(),
                    size: s.size.max(0) as u64,
                    max: s.max_size.max(0) as u64,
                })
                .collect(),
            warnings: diagnostics(&result),
            lock: Lock::of(&result, &job.fqbn),
            fallback: None,
        })
    }
}

fn failed(status: tonic::Status, job: &Job, result: Option<pb::BuilderResult>, output: &str) -> BuildError {
    let diagnostics = result.as_ref().map(diagnostics).unwrap_or_default();
    if diagnostics.iter().any(|d| d.error) {
        return BuildError::Sketch {
            diagnostics,
            output: output.into(),
        };
    }
    let message = status.message();
    if message.contains("platform not installed") || message.contains("Platform '") && message.contains("not found") {
        return BuildError::MissingPlatform(job.fqbn.split(':').take(2).collect::<Vec<_>>().join(":"));
    }
    if output.trim().is_empty() {
        BuildError::Other(message.to_string())
    } else {
        BuildError::Sketch {
            diagnostics,
            output: output.into(),
        }
    }
}

fn diagnostics(result: &pb::BuilderResult) -> Vec<Diagnostic> {
    result
        .diagnostics
        .iter()
        .map(|d| Diagnostic {
            error: d.severity.eq_ignore_ascii_case("error") || d.severity.eq_ignore_ascii_case("fatal"),
            // The lines after the first repeat the code and point at it, which the editor already does.
            message: d.message.lines().next().unwrap_or_default().trim().to_string(),
            file: d.file.clone(),
            line: d.line.max(1) as u32,
            column: d.column.max(1) as u32,
        })
        .collect()
}

fn platform(fqbn: &str) -> Result<(&str, &str), BuildError> {
    let mut parts = fqbn.split(':');
    match (parts.next(), parts.next()) {
        (Some(package), Some(architecture)) if !package.is_empty() && !architecture.is_empty() => {
            Ok((package, architecture))
        }
        _ => Err(BuildError::Other(format!("{fqbn} is not a board name."))),
    }
}

/// The daemon announces itself with `{"IP": "127.0.0.1", "Port": "50051"}`, over several lines.
fn daemon_port(text: &str) -> Option<u16> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let port = value
        .as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("port"))?
        .1;
    port.as_str()
        .map_or_else(|| port.as_u64()?.try_into().ok(), |s| s.parse().ok())
}

fn other(status: tonic::Status) -> BuildError {
    BuildError::Other(status.message().to_string())
}

/// Finds `arduino-cli`: next to our own program first, then on the PATH, then the copy inside an Arduino IDE.
pub fn find_cli() -> Option<PathBuf> {
    find_tool("arduino-cli")
}

/// Finds a program that belongs to Arduino, in the same places as [`find_cli`]. Arduino IDE 2 also brings
/// `arduino-language-server` and `clangd`.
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
        let root = std::env::temp_dir().join(format!("bench-cli-{}", std::process::id()));
        let folder = root.join("Programs/Arduino IDE/resources/app/lib/backend/resources");
        let cli = folder.join(format!("arduino-cli{}", std::env::consts::EXE_SUFFIX));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&cli, "").unwrap();
        let found = first("arduino-cli", ide_folders(Some(root.clone()), None));
        let nothing = first("arduino-cli", ide_folders(None, Some(root.clone())));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((found, nothing), (Some(cli), None));
    }

    #[test]
    fn reads_the_port_from_either_spelling() {
        assert_eq!(
            daemon_port("{\n  \"IP\": \"127.0.0.1\",\n  \"Port\": \"50051\"\n}"),
            Some(50051)
        );
        assert_eq!(daemon_port("{\"port\": 7}"), Some(7));
        assert_eq!(daemon_port("{\n  \"IP\": \"127"), None);
    }

    #[test]
    fn splits_board_names() {
        assert_eq!(platform("esp32:esp32:esp32:PSRAM=on").unwrap(), ("esp32", "esp32"));
        assert!(platform("uno").is_err());
    }
}
