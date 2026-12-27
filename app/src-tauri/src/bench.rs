//! The app without its window: several open ports, one build at a time.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bench_build::{
    BuildError, BuildService, Built, Catalog, Compiler, Diagnostic, Install, Job, LanguageServer, Lock, Section,
};
use bench_elf::{Crash, Memory};
use bench_ports::{Event, PortError, PortManager, Recorder, Recording, Session};
use bench_stream::{Format, serial_baud};
use bench_upload::esp::BAUD_RATES;
use bench_upload::{
    Build, CliUploader, Esp32Uploader, FlashFile, History, Phase, Report, UnoUploader, UploadError, Uploader,
};
use serde::{Deserialize, Serialize};

use crate::boards::{self, Board, Ports};
use crate::feed::{self, Batch};
use crate::settings::Store;

const ESP32_LIST: &str = "https://espressif.github.io/arduino-esp32/package_esp32_index.json";
/// Unread serial data kept for the window: a few seconds even at 2 Mbaud.
const BACKLOG: usize = 1 << 20;

/// How Arduino's own examples are laid out. A `.clang-format` file in the sketch wins over this.
const STYLE: &str = "BasedOnStyle: LLVM\nColumnLimit: 0\nIndentWidth: 2\nTabWidth: 2\nUseTab: Never\n\
AllowShortFunctionsOnASingleLine: Empty\nIndentCaseLabels: true\nSortIncludes: Never\n\
SpacesBeforeTrailingComments: 2\nKeepEmptyLinesAtTheStartOfBlocks: false\n";

/// Something went wrong, in words for the user.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Problem {
    pub message: String,
    pub fix: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
    /// The compiler's own words.
    pub output: String,
    /// `compiler` or `platform`: what has to be installed first.
    pub missing: Option<&'static str>,
}

impl From<String> for Problem {
    fn from(message: String) -> Self {
        Problem {
            message,
            ..Problem::default()
        }
    }
}

impl From<PortError> for Problem {
    fn from(e: PortError) -> Self {
        e.to_string().into()
    }
}

impl From<UploadError> for Problem {
    fn from(e: UploadError) -> Self {
        Problem {
            message: e.to_string(),
            fix: e.fix().map(String::from),
            ..Problem::default()
        }
    }
}

impl From<BuildError> for Problem {
    fn from(e: BuildError) -> Self {
        let mut problem = Problem::from(e.to_string());
        match e {
            BuildError::NoCompiler => {
                problem.missing = Some("compiler");
                problem.fix =
                    Some("Install Arduino IDE 2, or run “winget install ArduinoSA.CLI”, then try again.".into());
            }
            BuildError::MissingPlatform(_) => problem.missing = Some("platform"),
            BuildError::Sketch { diagnostics, output } => (problem.diagnostics, problem.output) = (diagnostics, output),
            BuildError::NotStarted(_) | BuildError::Other(_) => {}
        }
        problem
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Work {
    pub sketch: PathBuf,
    pub fqbn: String,
    #[serde(default)]
    pub port: String,
    /// The serial speed, if the user chose one by hand.
    #[serde(default)]
    pub speed: Option<u32>,
    /// The editor's text for every file, by name.
    pub files: HashMap<String, String>,
    /// The profile of `sketch.yaml` to build with, if the user agreed to use the pinned versions.
    #[serde(default)]
    pub profile: Option<String>,
}

impl Work {
    fn job(&self, warnings: String) -> Job {
        Job {
            sketch: self.sketch.clone(),
            fqbn: self.fqbn.clone(),
            unsaved: self.files.clone(),
            warnings,
        }
    }
}

/// Something to install or remove.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", tag = "do")]
pub enum Change {
    Update,
    AddLibrary {
        id: String,
        version: String,
    },
    RemoveLibrary {
        id: String,
    },
    /// A `.zip` file or a Git address.
    AddFrom {
        source: String,
    },
    AddBoards {
        id: String,
        version: String,
    },
    RemoveBoards {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub phase: &'static str,
    /// From 0 to 1 within this phase.
    pub part: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Compiled {
    pub sections: Vec<Section>,
    pub warnings: Vec<Diagnostic>,
    /// The code had not changed since the last build, so that one was used.
    pub reused: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Uploaded {
    pub board: String,
    pub size: usize,
    pub written: Option<usize>,
    pub repaired: usize,
    pub seconds: f32,
    /// The serial speed from now on.
    pub baud: u32,
    /// Nothing was really uploaded: the simulator plays a recording.
    pub simulated: bool,
}

/// What an upload needs, read into memory so that a later build cannot change it.
#[derive(Debug, Clone, PartialEq)]
enum Image {
    /// Files at their flash addresses, for our own uploaders.
    Files(Vec<FlashFile>),
    /// Everything else goes through `arduino-cli` from this folder.
    Folder(PathBuf),
}

#[derive(Clone)]
struct Ready {
    job: Job,
    profile: Option<String>,
    image: Image,
    folder: PathBuf,
    lock: Lock,
    compiled: Compiled,
}

#[derive(Default)]
struct Builder {
    service: Option<BuildService>,
    /// The last build. The compiler keeps one folder per sketch, so only this one still exists.
    ready: Option<Ready>,
    /// A compiler that sees only the pinned versions, and the text of the `sketch.yaml` it was made from.
    pinned: Option<(PathBuf, String, Compiler)>,
}

/// The open ports by name.
type Connections = HashMap<String, Connection>;

struct Connection {
    session: Session,
    /// Counts connections, so that an old feed knows it has been replaced.
    number: u64,
    recording: Option<Arc<AtomicBool>>,
}

pub struct Bench {
    boards: Ports,
    ports: PortManager,
    connections: Arc<Mutex<Connections>>,
    opened: AtomicU64,
    builder: tokio::sync::Mutex<Builder>,
    /// The newest background build asked for. Older ones that are still waiting give up.
    latest: AtomicU64,
    catalog: Mutex<Option<Catalog>>,
    language: tokio::sync::Mutex<Option<LanguageServer>>,
    pub store: Store,
    data: PathBuf,
}

fn stop(recording: Option<Arc<AtomicBool>>) {
    if let Some(on) = recording {
        on.store(false, Ordering::Relaxed);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Bench {
    pub fn new(data: PathBuf) -> Self {
        let boards = Ports::default();
        Bench {
            ports: PortManager::new(boards.clone()),
            boards,
            connections: Arc::default(),
            opened: AtomicU64::new(0),
            builder: tokio::sync::Mutex::default(),
            latest: AtomicU64::new(0),
            catalog: Mutex::default(),
            language: tokio::sync::Mutex::default(),
            store: Store::load(&data.join("settings.json")),
            data,
        }
    }

    pub fn data(&self) -> &Path {
        &self.data
    }

    // ---- serial

    /// Opens a port at the speed the sketch uses, or at `speed` if the user chose one, and sends what arrives to `send`, from a thread of its own.
    pub fn connect(
        &self,
        port: &str,
        source: &str,
        speed: Option<u32>,
        format: Option<Format>,
        mut send: impl FnMut(Batch) -> bool + Send + 'static,
    ) -> Result<u32, Problem> {
        self.disconnect(port);
        let baud = speed.unwrap_or_else(|| baud(source));
        let session = self.ports.open(port, baud)?;
        let events = session.subscribe(BACKLOG);
        let number = self.opened.fetch_add(1, Ordering::Relaxed);
        let connection = Connection {
            session,
            number,
            recording: None,
        };
        lock(&self.connections).insert(port.into(), connection);
        let (all, port) = (Arc::downgrade(&self.connections), port.to_string());
        std::thread::spawn(move || {
            let current = || {
                all.upgrade()
                    .is_some_and(|all| lock(&all).get(&port).is_some_and(|c| c.number == number))
            };
            feed::run(&events, format, |batch| current() && send(batch), current);
            if let Some(all) = all.upgrade() {
                let mut all = lock(&all);
                if all.get(&port).is_some_and(|c| c.number == number)
                    && let Some(closed) = all.remove(&port)
                {
                    stop(closed.recording);
                }
            }
        });
        Ok(baud)
    }

    pub fn disconnect(&self, port: &str) {
        if let Some(closed) = lock(&self.connections).remove(port) {
            stop(closed.recording);
        }
    }

    pub fn send(&self, port: &str, text: &str) -> Result<(), Problem> {
        Ok(self.session(port)?.write(text.as_bytes())?)
    }

    fn session(&self, port: &str) -> Result<Session, Problem> {
        lock(&self.connections)
            .get(port)
            .map(|c| c.session.clone())
            .ok_or_else(|| "No board is connected.".to_string().into())
    }

    /// Writes everything that arrives to a file, with its time, until [`Self::stop_recording`].
    pub fn record(&self, port: &str, path: &Path) -> Result<(), Problem> {
        let session = self.session(port)?;
        let events = session.subscribe(BACKLOG);
        let failed = |e: std::io::Error| Problem::from(format!("The recording could not be written: {e}"));
        let file = std::io::BufWriter::new(fs::File::create(path).map_err(failed)?);
        let mut recorder = Recorder::new(file, session.baud()).map_err(failed)?;
        let on = Arc::new(AtomicBool::new(true));
        if let Some(connection) = lock(&self.connections).get_mut(port) {
            stop(connection.recording.replace(Arc::clone(&on)));
        }
        std::thread::spawn(move || {
            while on.load(Ordering::Relaxed) {
                match events.next(Duration::from_millis(200)) {
                    Some(Event::Data { at, bytes }) if recorder.add(at, &bytes).is_err() => return,
                    Some(Event::Closed(_)) => return,
                    _ => {}
                }
            }
        });
        Ok(())
    }

    pub fn stop_recording(&self, port: &str) {
        if let Some(connection) = lock(&self.connections).get_mut(port) {
            stop(connection.recording.take());
        }
    }

    /// Adds a recording to the list of boards. Connecting to it plays it, over and over.
    pub fn replay(&self, path: &Path) -> Result<String, Problem> {
        let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let recording = Recording::load(std::io::BufReader::new(file)).map_err(|e| e.to_string())?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        Ok(self.boards.replay(&name, recording))
    }

    pub fn list_boards(&self) -> Result<Vec<Board>, Problem> {
        let mut boards = boards::describe(bench_ports::list_ports()?, &self.store.get().boards);
        boards.extend(self.boards.replays());
        Ok(boards)
    }

    // ---- building

    /// Compiles, or returns the last build if nothing changed. Builds run one after another: stopping one halfway
    /// would throw away compiled libraries that the next one needs. A background build that is no longer the newest
    /// when its turn comes returns `None`.
    pub async fn compile(
        &self,
        work: &Work,
        background: bool,
        on_step: impl Fn(Step),
    ) -> Result<Option<Compiled>, Problem> {
        let ticket = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        let mut builder = self.builder.lock().await;
        if background && self.latest.load(Ordering::Relaxed) != ticket {
            return Ok(None);
        }
        Ok(Some(self.build(&mut builder, work, on_step).await?.compiled))
    }

    async fn build(&self, builder: &mut Builder, work: &Work, on_step: impl Fn(Step)) -> Result<Ready, Problem> {
        let job = work.job(self.store.get().warnings);
        if let Some(ready) = &builder.ready
            && ready.job == job
            && ready.profile == work.profile
        {
            let mut ready = ready.clone();
            ready.compiled.reused = true;
            return Ok(ready);
        }
        builder.ready = None;
        let step = |part| {
            on_step(Step {
                phase: "Compiling",
                part,
            })
        };
        step(0.0);
        let mut compiler = match &work.profile {
            Some(profile) => self.pinned(builder, &work.sketch, profile, |_| {}).await?,
            None => self.service(builder).await?.compiler(),
        };
        let result = compiler.compile(&job, |p| step(p / 100.0)).await;
        if result
            .as_ref()
            .is_err_and(|e| matches!(e, BuildError::Other(m) if m.contains("transport")))
        {
            // The daemon died; the next build starts a new one.
            (builder.service, builder.pinned) = (None, None);
            *lock(&self.catalog) = None;
        }
        let built = result?;
        let image = image(&built, &job)?;
        let compiled = Compiled {
            sections: built.sections,
            warnings: built.warnings,
            reused: false,
        };
        let ready = Ready {
            job,
            profile: work.profile.clone(),
            image,
            folder: built.folder,
            lock: built.lock,
            compiled,
        };
        builder.ready = Some(ready.clone());
        Ok(ready)
    }

    /// Installs support for a board. Only called after the user agreed to the download.
    pub async fn install(&self, fqbn: &str, on_step: impl FnMut(Install)) -> Result<(), Problem> {
        let mut builder = self.builder.lock().await;
        builder.ready = None;
        Ok(self.service(&mut builder).await?.install(fqbn, on_step).await?)
    }

    async fn service<'a>(&self, builder: &'a mut Builder) -> Result<&'a mut BuildService, Problem> {
        if builder.service.is_none() {
            let cli = bench_build::find_cli().ok_or(BuildError::NoCompiler)?;
            let mut service = BuildService::start(&cli, None).await?;
            // The ESP32's list is always there, so that its boards can be found by searching.
            let mut lists = self.store.get().board_lists;
            lists.push(ESP32_LIST.into());
            service
                .add_indexes(&lists.iter().map(String::as_str).collect::<Vec<_>>())
                .await?;
            service.reload().await?;
            *lock(&self.catalog) = Some(service.catalog());
            builder.service = Some(service);
        }
        builder.service.as_mut().ok_or_else(|| BuildError::NoCompiler.into())
    }

    // ---- boards, libraries and pinned versions

    /// For looking things up. It does not wait for a running build, except to start the service.
    pub async fn catalog(&self) -> Result<Catalog, Problem> {
        if let Some(catalog) = lock(&self.catalog).clone() {
            return Ok(catalog);
        }
        let mut builder = self.builder.lock().await;
        Ok(self.service(&mut builder).await?.catalog())
    }

    /// Installs, removes or updates something. Only called after the user agreed to it.
    pub async fn change(&self, change: Change, on_step: impl FnMut(Install)) -> Result<(), Problem> {
        let mut builder = self.builder.lock().await;
        builder.ready = None;
        let service = self.service(&mut builder).await?;
        match change {
            Change::Update => service.update(on_step).await,
            Change::AddLibrary { id, version } => service.install_library(&id, &version, on_step).await,
            Change::RemoveLibrary { id } => service.remove_library(&id).await,
            Change::AddFrom { source } => service.install_from(&source).await,
            Change::AddBoards { id, version } => service.install_platform(&id, &version, on_step).await,
            Change::RemoveBoards { id } => service.remove_platform(&id).await,
        }?;
        Ok(())
    }

    /// Adds a board list and remembers it.
    pub async fn add_list(&self, url: &str) -> Result<(), Problem> {
        if !url.starts_with("https://") || !url.ends_with(".json") {
            return Err(
                "A board list is a web address that starts with https:// and ends with .json."
                    .to_string()
                    .into(),
            );
        }
        let mut builder = self.builder.lock().await;
        let service = self.service(&mut builder).await?;
        service.add_indexes(&[url]).await?;
        service.update(|_| {}).await?;
        self.store.change(|s| {
            if !s.board_lists.iter().any(|u| u == url) {
                s.board_lists.push(url.into());
            }
        })?;
        Ok(())
    }

    async fn pinned(
        &self,
        builder: &mut Builder,
        sketch: &Path,
        profile: &str,
        on_step: impl FnMut(Install),
    ) -> Result<Compiler, Problem> {
        let text = fs::read_to_string(sketch.join("sketch.yaml")).map_err(|e| format!("sketch.yaml: {e}"))?;
        if let Some((folder, old, compiler)) = &builder.pinned
            && folder == sketch
            && *old == text
        {
            return Ok(compiler.clone());
        }
        let compiler = self.service(builder).await?.pinned(sketch, profile, on_step).await?;
        builder.pinned = Some((sketch.into(), text, compiler.clone()));
        Ok(compiler)
    }

    /// Fetches the pinned versions that are not in the cache yet.
    pub async fn restore(&self, sketch: &Path, profile: &str, on_step: impl FnMut(Install)) -> Result<(), Problem> {
        let mut builder = self.builder.lock().await;
        self.pinned(&mut builder, sketch, profile, on_step).await.map(drop)
    }

    /// Builds once and pins the versions that were used. They are loaded right away, so that a version which
    /// cannot be fetched again shows up now and not a year later.
    pub async fn pin(&self, work: &Work, on_step: impl FnMut(Install)) -> Result<Lock, Problem> {
        let mut builder = self.builder.lock().await;
        let versions = self.build(&mut builder, work, |_| {}).await?.lock;
        versions.save(&work.sketch)?;
        if let Err(e) = self
            .pinned(&mut builder, &work.sketch, &versions.profile, on_step)
            .await
        {
            let _ = Lock::remove(&work.sketch);
            return Err(e);
        }
        Ok(versions)
    }

    /// Copies the compiled files into the sketch folder, where Arduino IDE puts them too.
    pub async fn export(&self, work: &Work) -> Result<PathBuf, Problem> {
        let mut builder = self.builder.lock().await;
        let from = self.build(&mut builder, work, |_| {}).await?.folder;
        let board = work.fqbn.split(':').take(3).collect::<Vec<_>>().join(".");
        let to = work.sketch.join("build").join(board);
        let copy = || -> std::io::Result<()> {
            fs::create_dir_all(&to)?;
            for entry in fs::read_dir(&from)? {
                let path = entry?.path();
                let wanted = path
                    .extension()
                    .is_some_and(|e| ["hex", "bin", "elf", "eep", "uf2"].iter().any(|w| e == *w));
                if let Some(name) = path.file_name().filter(|_| wanted) {
                    fs::copy(&path, to.join(name))?;
                }
            }
            Ok(())
        };
        copy().map_err(|e| format!("The compiled files were not copied: {e}"))?;
        Ok(to)
    }

    // ---- external programmers

    /// Uploads with an external programmer. That replaces the bootloader's part of the flash on some boards.
    pub async fn program(&self, work: &Work, programmer: &str) -> Result<(), Problem> {
        let mut builder = self.builder.lock().await;
        let build = self.build(&mut builder, work, |_| {}).await?.folder;
        self.with_programmer(&work.port, &work.fqbn, build, programmer, |cli, session| {
            cli.upload(session, &mut |_| {}).map(drop)
        })
        .await
    }

    /// Changes fuses. The window asks twice before it calls this.
    pub async fn burn_bootloader(&self, port: &str, fqbn: &str, programmer: &str) -> Result<(), Problem> {
        self.with_programmer(port, fqbn, PathBuf::new(), programmer, CliUploader::burn_bootloader)
            .await
    }

    async fn with_programmer(
        &self,
        port: &str,
        fqbn: &str,
        build: PathBuf,
        programmer: &str,
        act: impl FnOnce(&CliUploader, &Session) -> Result<(), UploadError> + Send + 'static,
    ) -> Result<(), Problem> {
        let session = self.session(port)?;
        if boards::is_simulated(session.port()) {
            return Err("The simulated board has no programmer.".to_string().into());
        }
        let cli = CliUploader {
            cli: bench_build::find_cli().ok_or(BuildError::NoCompiler)?,
            fqbn: fqbn.into(),
            build,
            programmer: Some(programmer.into()),
        };
        tokio::task::spawn_blocking(move || act(&cli, &session))
            .await
            .map_err(|e| e.to_string())??;
        Ok(())
    }

    // ---- the language server

    /// Starts it for one board, replacing the one before. `false` when it is not installed.
    pub async fn start_language(
        &self,
        fqbn: &str,
        send: impl FnMut(String) -> bool + Send + 'static,
    ) -> Result<bool, Problem> {
        *self.language.lock().await = None;
        let find = bench_build::find_tool;
        let (Some(server), Some(clangd)) = (find("arduino-language-server"), find("clangd")) else {
            return Ok(false);
        };
        let style = self.data.join("clang-format.yaml");
        fs::create_dir_all(&self.data)
            .and_then(|()| fs::write(&style, STYLE))
            .map_err(|e| e.to_string())?;
        let mut builder = self.builder.lock().await;
        let service = self.service(&mut builder).await?;
        let started = LanguageServer::start(&server, &clangd, &style, service, fqbn, send).await?;
        *self.language.lock().await = Some(started);
        Ok(true)
    }

    pub async fn tell_language(&self, message: &str) -> Result<(), Problem> {
        match &mut *self.language.lock().await {
            Some(server) => server.send(message).await.map_err(|e| e.to_string().into()),
            None => Err("The language server is not running.".to_string().into()),
        }
    }

    // ---- uploading

    /// Compiles if needed, then uploads to the connected board.
    pub async fn upload(
        &self,
        work: &Work,
        on_step: impl Fn(Step) + Send + Clone + 'static,
    ) -> Result<Uploaded, Problem> {
        // Held until the end: `arduino-cli` may read the build folder while uploading.
        let mut builder = self.builder.lock().await;
        let ready = self.build(&mut builder, work, on_step.clone()).await?;
        self.flash(work, ready.image, Some(elf(&ready.folder, &work.sketch)), on_step)
            .await
    }

    /// "Uploads" to the simulator, which plays its recording whatever the sketch says.
    pub async fn simulate(&self, port: &str, on_step: impl Fn(Step)) -> Result<Uploaded, Problem> {
        let session = self.session(port)?;
        if !boards::is_simulated(port) {
            return Err("The simulator is not connected.".to_string().into());
        }
        pretend(&session, on_step).await
    }

    pub fn builds(&self, sketch: &std::path::Path) -> Result<Vec<Build>, Problem> {
        self.history(sketch).builds().map_err(|e| e.to_string().into())
    }

    /// Uploads an earlier build again.
    pub async fn roll_back(
        &self,
        work: &Work,
        id: u64,
        on_step: impl Fn(Step) + Send + 'static,
    ) -> Result<Uploaded, Problem> {
        let history = self.history(&work.sketch);
        let read = || -> std::io::Result<Option<(String, Vec<FlashFile>)>> {
            let Some(build) = history.builds()?.into_iter().find(|b| b.id == id) else {
                return Ok(None);
            };
            Ok(Some((build.board.clone(), stored(&history, &build)?)))
        };
        let (board, files) = read()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "That build is no longer stored.".to_string())?;
        if board != format!("{}@{}", work.fqbn, work.port) {
            return Err("That build was made for another board or port.".to_string().into());
        }
        self.flash(work, Image::Files(files), None, on_step).await
    }

    /// The program that runs on a board, with the information that leads back to the source.
    fn running(&self, sketch: &Path, fqbn: &str, port: &str) -> PathBuf {
        let name: String = format!("{}@{port}", boards::plain(fqbn))
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        self.builds_of(sketch).join(format!("running-{name}.elf"))
    }

    /// Explains the last crash in `text`, if there is a complete one.
    pub fn decode_crash(&self, sketch: &Path, fqbn: &str, port: &str, text: &str) -> Result<Option<Crash>, Problem> {
        let Some(report) = bench_elf::find_crash(text) else {
            return Ok(None);
        };
        let elf = self.running(sketch, fqbn, port);
        if !elf.is_file() {
            return Err(Problem {
                message: format!("The board crashed: {}.", report.reason),
                fix: Some("Upload this sketch from here once; then the lines can be named.".into()),
                ..Problem::default()
            });
        }
        bench_elf::decode(&elf, &report)
            .map(Some)
            .map_err(|e| e.to_string().into())
    }

    pub async fn memory(&self, work: &Work) -> Result<Memory, Problem> {
        let mut builder = self.builder.lock().await;
        let folder = self.build(&mut builder, work, |_| {}).await?.folder;
        let (elf, sketch) = (elf(&folder, &work.sketch), work.sketch.clone());
        let read = move || bench_elf::memory(&elf, &sketch).map_err(|e| e.to_string());
        Ok(tokio::task::spawn_blocking(read).await.map_err(|e| e.to_string())??)
    }

    fn history(&self, sketch: &std::path::Path) -> History {
        History::new(self.builds_of(sketch))
    }

    fn builds_of(&self, sketch: &Path) -> PathBuf {
        // One folder per project, named so that two sketches called "blink" stay apart.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in sketch.to_string_lossy().bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
        let name = sketch.file_name().unwrap_or_default().to_string_lossy();
        self.data.join("builds").join(format!("{name}-{hash:016x}"))
    }

    async fn flash(
        &self,
        work: &Work,
        image: Image,
        elf: Option<PathBuf>,
        on_step: impl Fn(Step) + Send + 'static,
    ) -> Result<Uploaded, Problem> {
        let session = self.session(&work.port)?;
        let (fqbn, port) = (work.fqbn.clone(), work.port.clone());
        let key = format!("{fqbn}@{port}");
        let history = self.history(&work.sketch);
        let baud = work.speed.unwrap_or_else(|| baud(&main_source(work)));
        let fastest = self.store.get().speeds.get(&port).copied().unwrap_or(BAUD_RATES[0]);
        // Uploading blocks, so it gets a thread where that is allowed.
        let (report, seconds) = tokio::task::spawn_blocking(move || -> Result<(Report, f32), Problem> {
            let began = std::time::Instant::now();
            // An unreadable history only costs time: the uploader reads the board back in any case.
            let previous = history
                .latest(&key)
                .ok()
                .flatten()
                .and_then(|b| stored(&history, &b).ok())
                .unwrap_or_default();
            let uploader = uploader(&fqbn, &image, previous, fastest)?;
            let report = uploader.upload(&session, &mut |p| {
                on_step(Step {
                    phase: phase(p.phase),
                    part: p.done as f32 / p.total.max(1) as f32,
                });
            })?;
            let seconds = began.elapsed().as_secs_f32();
            if let Image::Files(files) = &image {
                let named: Vec<_> = files
                    .iter()
                    .map(|f| (format!("{:#x}.bin", f.address), f.data.as_slice()))
                    .collect();
                let named: Vec<_> = named.iter().map(|(n, d)| (n.as_str(), *d)).collect();
                let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                // The upload worked; a full disk must not make it look as if it had not.
                let _ = history.add(&key, time, &named);
            }
            let _ = session.set_baud(baud);
            Ok((report, seconds))
        })
        .await
        .map_err(|e| e.to_string())??;
        // Kept so that a crash can be explained later, even after the code has changed.
        let running = self.running(&work.sketch, &work.fqbn, &work.port);
        match elf {
            Some(elf) => {
                let copy = running
                    .parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| fs::copy(elf, &running));
                if copy.is_err() {
                    let _ = fs::remove_file(&running);
                }
            }
            None => drop(fs::remove_file(&running)),
        }
        if let Some(speed) = report.baud {
            let _ = self.store.change(|s| _ = s.speeds.insert(port, speed));
        }
        let Report {
            board,
            size,
            written,
            repaired,
            ..
        } = report;
        Ok(Uploaded {
            board,
            size,
            written,
            repaired,
            seconds,
            baud,
            simulated: false,
        })
    }
}

fn is_uno(fqbn: &str) -> bool {
    fqbn == "arduino:avr:uno" || fqbn.starts_with("arduino:avr:uno:")
}

fn image(built: &Built, job: &Job) -> Result<Image, Problem> {
    let missing = |path: &std::path::Path, e| Problem::from(format!("{}: {e}", path.display()));
    if is_uno(&job.fqbn) {
        let name = job.sketch.file_name().unwrap_or_default().to_string_lossy();
        let path = built.folder.join(format!("{name}.ino.hex"));
        let text = fs::read_to_string(&path).map_err(|e| missing(&path, e))?;
        let data = bench_upload::parse_hex(&text).map_err(UploadError::from)?;
        return Ok(Image::Files(vec![FlashFile { address: 0, data }]));
    }
    if job.fqbn.starts_with("esp32:")
        && let Some(files) = built
            .properties
            .upload_arguments()
            .and_then(|a| bench_upload::parse_flash_files(&a))
    {
        let read = |(address, path): (u32, PathBuf)| match fs::read(&path) {
            Ok(data) => Ok(FlashFile { address, data }),
            Err(e) => Err(missing(&path, e)),
        };
        return files.into_iter().map(read).collect::<Result<_, _>>().map(Image::Files);
    }
    Ok(Image::Folder(built.folder.clone()))
}

fn uploader(fqbn: &str, image: &Image, previous: Vec<FlashFile>, fastest: u32) -> Result<Box<dyn Uploader>, Problem> {
    Ok(match image {
        Image::Files(files) if is_uno(fqbn) => {
            let data = files.first().map(|f| f.data.clone()).unwrap_or_default();
            Box::new(UnoUploader::new(data, previous.into_iter().next().map(|f| f.data))?)
        }
        Image::Files(files) => Box::new(Esp32Uploader::new(files.clone(), previous, fastest)?),
        Image::Folder(folder) => {
            let cli = bench_build::find_cli().ok_or(BuildError::NoCompiler)?;
            Box::new(CliUploader {
                cli,
                fqbn: fqbn.into(),
                build: folder.clone(),
                programmer: None,
            })
        }
    })
}

fn elf(folder: &Path, sketch: &Path) -> PathBuf {
    folder.join(format!("{}.ino.elf", sketch.file_name().unwrap_or_default().display()))
}

/// Files are stored under their flash address, such as `0x10000.bin`.
fn stored(history: &History, build: &Build) -> std::io::Result<Vec<FlashFile>> {
    let mut files = Vec::new();
    for file in &build.files {
        let address = file
            .name
            .strip_prefix("0x")
            .and_then(|n| u32::from_str_radix(n.strip_suffix(".bin")?, 16).ok());
        let address = address.ok_or(std::io::ErrorKind::InvalidData)?;
        files.push(FlashFile {
            address,
            data: history.read(build, &file.name)?,
        });
    }
    Ok(files)
}

/// The simulator takes no program. It shows the same steps and says so in the result.
async fn pretend(session: &Session, on_step: impl Fn(Step)) -> Result<Uploaded, Problem> {
    let port = session.borrow()?;
    for (phase, ticks) in [("Connecting", 8), ("Comparing", 10), ("Writing", 26), ("Verifying", 12)] {
        for tick in 0..=ticks {
            on_step(Step {
                phase,
                part: tick as f32 / ticks as f32,
            });
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
    drop(port);
    Ok(Uploaded {
        board: "Simulated Uno".into(),
        size: 0,
        written: None,
        repaired: 0,
        seconds: 0.0,
        baud: session.baud(),
        simulated: true,
    })
}

fn phase(phase: Phase) -> &'static str {
    match phase {
        Phase::Connecting => "Connecting",
        Phase::Comparing => "Comparing",
        Phase::Writing => "Writing",
        Phase::Verifying => "Verifying",
    }
}

fn main_source(work: &Work) -> String {
    let name = work.sketch.file_name().unwrap_or_default().to_string_lossy();
    work.files.get(&format!("{name}.ino")).cloned().unwrap_or_default()
}

/// The speed of the main serial port. 9600 is what most examples use.
fn baud(source: &str) -> u32 {
    serial_baud(source)
        .get("Serial")
        .copied()
        .filter(|b| *b > 0)
        .unwrap_or(9600)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::SIMULATOR;
    use std::sync::mpsc;

    fn bench(name: &str) -> Bench {
        let data = std::env::temp_dir().join(format!("bench-app-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        Bench::new(data)
    }

    #[test]
    fn a_new_connection_replaces_the_old_feed() {
        let bench = bench("replace");
        let (first, old) = mpsc::channel();
        assert_eq!(
            bench
                .connect(SIMULATOR, "Serial.begin(115200);", None, None, move |b| first
                    .send(b)
                    .is_ok())
                .unwrap(),
            115_200
        );
        old.recv_timeout(Duration::from_secs(3)).unwrap();
        let (second, new) = mpsc::channel();
        assert_eq!(
            bench
                .connect(SIMULATOR, "", None, None, move |b| second.send(b).is_ok())
                .unwrap(),
            9600
        );
        new.recv_timeout(Duration::from_secs(3)).unwrap();
        // The old thread ends and drops its sender.
        while old.recv_timeout(Duration::from_secs(3)).is_ok() {}
        assert_eq!(old.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        bench.disconnect(SIMULATOR);
        assert!(bench.send(SIMULATOR, "x").unwrap_err().message.contains("No board"));
    }

    #[tokio::test]
    async fn the_simulator_shows_every_step_and_returns_the_port() {
        let bench = bench("steps");
        let (sender, batches) = mpsc::channel();
        bench
            .connect(SIMULATOR, "", None, None, move |b| sender.send(b).is_ok())
            .unwrap();
        let steps = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&steps);
        let done = bench
            .simulate(SIMULATOR, move |s| lock(&seen).push(s.phase))
            .await
            .unwrap();
        assert!(done.simulated);
        let mut phases = lock(&steps).clone();
        phases.dedup();
        assert_eq!(phases, ["Connecting", "Comparing", "Writing", "Verifying"]);
        let end = std::time::Instant::now() + Duration::from_secs(3);
        while batches.recv_timeout(Duration::from_secs(1)).unwrap().state != Some(feed::State::Resumed) {
            assert!(std::time::Instant::now() < end);
        }
    }

    #[test]
    fn a_recording_plays_like_a_board_next_to_the_simulator() {
        let bench = bench("record");
        fs::create_dir_all(&bench.data).unwrap();
        let file = bench.data.join("sweep.benchrec");
        let (sender, batches) = mpsc::channel();
        bench
            .connect(SIMULATOR, "", None, None, move |b| sender.send(b).is_ok())
            .unwrap();
        bench.record(SIMULATOR, &file).unwrap();
        for _ in 0..30 {
            batches.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        bench.stop_recording(SIMULATOR);
        std::thread::sleep(Duration::from_millis(300));
        let port = bench.replay(&file).unwrap();
        assert_eq!(port, "Recording sweep");
        assert!(
            bench
                .list_boards()
                .unwrap()
                .iter()
                .any(|b| b.port == port && b.simulated)
        );
        let (sender, replayed) = mpsc::channel();
        bench
            .connect(&port, "", None, None, move |b| sender.send(b).is_ok())
            .unwrap();
        assert!(
            replayed
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .text
                .contains(',')
        );
        // The first board is still connected.
        while batches.try_recv().is_ok() {}
        batches.recv_timeout(Duration::from_secs(3)).unwrap();
        fs::remove_dir_all(&bench.data).unwrap();
    }

    #[test]
    fn stored_builds_come_back_with_their_addresses() {
        let bench = bench("stored");
        let history = bench.history("/x/radar".as_ref());
        let build = history
            .add("esp32@COM5", 1, &[("0x1000.bin", b"boot"), ("0x10000.bin", b"app")])
            .unwrap();
        let files = stored(&history, &build).unwrap();
        assert_eq!(files.iter().map(|f| f.address).collect::<Vec<_>>(), [0x1000, 0x10000]);
        assert_ne!(
            bench.history("/y/radar".as_ref()).builds().unwrap().len(),
            1,
            "same name, other folder"
        );
        fs::remove_dir_all(&bench.data).unwrap();
    }

    #[test]
    fn a_missing_compiler_says_how_to_get_one() {
        let problem = Problem::from(BuildError::NoCompiler);
        assert_eq!(problem.missing, Some("compiler"));
        assert!(problem.fix.unwrap().contains("winget"));
    }
}
