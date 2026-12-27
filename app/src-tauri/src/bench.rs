//! The app without its window: one open sketch, one open port, one build at a time.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bench_build::{BuildError, BuildService, Built, Diagnostic, Install, Job, Section};
use bench_ports::{PortError, PortManager, Session};
use bench_stream::{Format, serial_baud};
use bench_upload::esp::BAUD_RATES;
use bench_upload::{
    Build, CliUploader, Esp32Uploader, FlashFile, History, Phase, Report, UnoUploader, UploadError, Uploader,
};
use serde::{Deserialize, Serialize};

use crate::boards::{Ports, SIMULATOR};
use crate::feed::{self, Batch};
use crate::settings::Store;

const ESP32_LIST: &str = "https://espressif.github.io/arduino-esp32/package_esp32_index.json";
/// Unread serial data kept for the window: a few seconds even at 2 Mbaud.
const BACKLOG: usize = 1 << 20;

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
    /// The editor's text for every file, by name.
    pub files: HashMap<String, String>,
}

impl Work {
    fn job(&self) -> Job {
        Job {
            sketch: self.sketch.clone(),
            fqbn: self.fqbn.clone(),
            unsaved: self.files.clone(),
        }
    }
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
    image: Image,
    compiled: Compiled,
}

#[derive(Default)]
struct Builder {
    service: Option<BuildService>,
    /// The last build. The compiler keeps one folder per sketch, so only this one still exists.
    ready: Option<Ready>,
}

#[derive(Default)]
struct Connection {
    session: Option<Session>,
    /// Counts connections, so that an old feed knows it has been replaced.
    number: u64,
}

pub struct Bench {
    ports: PortManager,
    connection: Arc<Mutex<Connection>>,
    builder: tokio::sync::Mutex<Builder>,
    /// The newest background build asked for. Older ones that are still waiting give up.
    latest: AtomicU64,
    pub store: Store,
    data: PathBuf,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Bench {
    pub fn new(data: PathBuf) -> Self {
        Bench {
            ports: PortManager::new(Ports::default()),
            connection: Arc::default(),
            builder: tokio::sync::Mutex::default(),
            latest: AtomicU64::new(0),
            store: Store::load(&data.join("settings.json")),
            data,
        }
    }

    // ---- serial

    /// Opens a port at the speed the sketch uses and sends what arrives to `send`, from a thread of its own.
    pub fn connect(
        &self,
        port: &str,
        source: &str,
        format: Option<Format>,
        mut send: impl FnMut(Batch) -> bool + Send + 'static,
    ) -> Result<u32, Problem> {
        self.disconnect();
        let baud = baud(source);
        let session = self.ports.open(port, baud)?;
        let events = session.subscribe(BACKLOG);
        let number = {
            let mut connection = lock(&self.connection);
            connection.session = Some(session);
            connection.number += 1;
            connection.number
        };
        let connection = Arc::downgrade(&self.connection);
        std::thread::spawn(move || {
            let current = || connection.upgrade().is_some_and(|c| lock(&c).number == number);
            feed::run(&events, format, |batch| current() && send(batch), current);
            if let Some(connection) = connection.upgrade() {
                let mut connection = lock(&connection);
                if connection.number == number {
                    connection.session = None;
                }
            }
        });
        Ok(baud)
    }

    pub fn disconnect(&self) {
        let mut connection = lock(&self.connection);
        connection.session = None;
        connection.number += 1;
    }

    pub fn send(&self, text: &str) -> Result<(), Problem> {
        Ok(self.session()?.write(text.as_bytes())?)
    }

    fn session(&self) -> Result<Session, Problem> {
        lock(&self.connection)
            .session
            .clone()
            .ok_or_else(|| "No board is connected.".to_string().into())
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
        let job = work.job();
        if let Some(ready) = &builder.ready
            && ready.job == job
        {
            let mut ready = ready.clone();
            ready.compiled.reused = true;
            return Ok(ready);
        }
        builder.ready = None;
        on_step(Step {
            phase: "Compiling",
            part: 0.0,
        });
        let mut compiler = service(builder).await?.compiler();
        let result = compiler
            .compile(&job, |p| {
                on_step(Step {
                    phase: "Compiling",
                    part: p / 100.0,
                })
            })
            .await;
        if result
            .as_ref()
            .is_err_and(|e| matches!(e, BuildError::Other(m) if m.contains("transport")))
        {
            builder.service = None; // the daemon died; the next build starts a new one
        }
        let built = result?;
        let image = image(&built, &job)?;
        let compiled = Compiled {
            sections: built.sections,
            warnings: built.warnings,
            reused: false,
        };
        let ready = Ready { job, image, compiled };
        builder.ready = Some(ready.clone());
        Ok(ready)
    }

    /// Installs support for a board. Only called after the user agreed to the download.
    pub async fn install(&self, fqbn: &str, on_step: impl FnMut(Install)) -> Result<(), Problem> {
        let mut builder = self.builder.lock().await;
        builder.ready = None;
        let service = service(&mut builder).await?;
        if fqbn.starts_with("esp32:") {
            service.add_indexes(&[ESP32_LIST]).await?;
        }
        Ok(service.install(fqbn, on_step).await?)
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
        let image = self.build(&mut builder, work, on_step.clone()).await?.image;
        let source = main_source(work);
        self.flash(&work.sketch, &work.fqbn, image, baud(&source), on_step)
            .await
    }

    /// "Uploads" to the simulator, which plays its recording whatever the sketch says.
    pub async fn simulate(&self, on_step: impl Fn(Step)) -> Result<Uploaded, Problem> {
        let session = self.session()?;
        if session.port() != SIMULATOR {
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
        if board != self.board_key(&work.fqbn)? {
            return Err("That build was made for another board or port.".to_string().into());
        }
        self.flash(
            &work.sketch,
            &work.fqbn,
            Image::Files(files),
            baud(&main_source(work)),
            on_step,
        )
        .await
    }

    fn history(&self, sketch: &std::path::Path) -> History {
        // One folder per project, named so that two sketches called "blink" stay apart.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in sketch.to_string_lossy().bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
        let name = sketch.file_name().unwrap_or_default().to_string_lossy();
        History::new(self.data.join("builds").join(format!("{name}-{hash:016x}")))
    }

    fn board_key(&self, fqbn: &str) -> Result<String, Problem> {
        Ok(format!("{fqbn}@{}", self.session()?.port()))
    }

    async fn flash(
        &self,
        sketch: &std::path::Path,
        fqbn: &str,
        image: Image,
        baud: u32,
        on_step: impl Fn(Step) + Send + 'static,
    ) -> Result<Uploaded, Problem> {
        let session = self.session()?;
        let key = self.board_key(fqbn)?;
        let history = self.history(sketch);
        let port = session.port().to_string();
        let fastest = self.store.get().speeds.get(&port).copied().unwrap_or(BAUD_RATES[0]);
        let fqbn = fqbn.to_string();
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
        if let Some(speed) = report.baud {
            let _ = self.store.change(|s| drop(s.speeds.insert(port, speed)));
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
            simulated: false,
        })
    }
}

async fn service(builder: &mut Builder) -> Result<&mut BuildService, Problem> {
    if builder.service.is_none() {
        let cli = bench_build::find_cli().ok_or(BuildError::NoCompiler)?;
        builder.service = Some(BuildService::start(&cli, None).await?);
    }
    builder.service.as_mut().ok_or_else(|| BuildError::NoCompiler.into())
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
            })
        }
    })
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
                .connect(SIMULATOR, "Serial.begin(115200);", None, move |b| first.send(b).is_ok())
                .unwrap(),
            115_200
        );
        old.recv_timeout(Duration::from_secs(3)).unwrap();
        let (second, new) = mpsc::channel();
        assert_eq!(
            bench
                .connect(SIMULATOR, "", None, move |b| second.send(b).is_ok())
                .unwrap(),
            9600
        );
        new.recv_timeout(Duration::from_secs(3)).unwrap();
        // The old thread ends and drops its sender.
        while old.recv_timeout(Duration::from_secs(3)).is_ok() {}
        assert_eq!(old.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        bench.disconnect();
        assert!(bench.send("x").unwrap_err().message.contains("No board"));
    }

    #[tokio::test]
    async fn the_simulator_shows_every_step_and_returns_the_port() {
        let bench = bench("steps");
        let (sender, batches) = mpsc::channel();
        bench
            .connect(SIMULATOR, "", None, move |b| sender.send(b).is_ok())
            .unwrap();
        let steps = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&steps);
        let done = bench.simulate(move |s| lock(&seen).push(s.phase)).await.unwrap();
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
