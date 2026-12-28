//! Measures BenchIDE's own compiling and uploading against `arduino-cli`, if there is one, as docs/BENCHMARKS.md reports them.
//!
//! Both sides compile the same sketch with the same installed boards, each with a cache of its own, and they take turns.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs};

use bench_build::{Compiler, Job, find_tool, open};
use bench_ports::{PortManager, SystemOpener, list_ports};
use bench_upload::esp::BAUD_RATES;
use bench_upload::{FlashFile, Image};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const HELP: &str = "\
benchctl ports
benchctl compile <board> [--runs 10] [--config arduino-cli.yaml] [--only blink]
benchctl upload  <board> <port> [--runs 10] [--config arduino-cli.yaml] [--only blink]

<board> is a full name such as arduino:avr:uno or esp32:esp32:esp32.
upload replaces the program on the board, many times. It never touches fuses or the bootloader.
Without arduino-cli, on the PATH or in an Arduino IDE 2, only BenchIDE is measured.";

const BLINK: &str = include_str!("../sketches/blink.ino");
const RADAR: &str = include_str!("../../../app/src-tauri/examples-sketches/radar/radar.ino");
const LARGE_UNO: &str = include_str!("../sketches/large-uno.ino");
const LARGE_ESP32: &str = include_str!("../sketches/large-esp32.ino");

fn sketches(board: &str) -> Vec<(&'static str, &'static str)> {
    if board.starts_with("esp32:") {
        // The radar needs the Servo library, which has no ESP32 version.
        vec![("blink", BLINK), ("large", LARGE_ESP32)]
    } else {
        vec![("blink", BLINK), ("radar", RADAR), ("large", LARGE_UNO)]
    }
}

/// The edit of the "one line" case: every sketch has this line once or more, and only the first one changes.
fn edited(text: &str, run: usize) -> String {
    assert!(text.contains("delay(30)"));
    text.replacen("delay(30)", &format!("delay({})", 31 + run), 1)
}

/// The edit of the "new library" case. No sketch uses Wire before it.
fn with_library(text: &str) -> String {
    format!(
        "#include <Wire.h>\n{}",
        text.replacen("void setup() {", "void setup() {\n  Wire.begin();", 1)
    )
}

struct Options {
    board: String,
    port: Option<String>,
    runs: usize,
    config: Option<PathBuf>,
    only: Option<String>,
}

fn options(mut words: impl Iterator<Item = String>) -> Result<Options> {
    let mut o = Options {
        board: String::new(),
        port: None,
        runs: 10,
        config: None,
        only: None,
    };
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or_else(|| format!("{word} needs a value."));
        match word.as_str() {
            "--runs" => o.runs = value()?.parse()?,
            "--config" => o.config = Some(value()?.into()),
            "--only" => o.only = Some(value()?),
            _ if o.board.is_empty() => o.board = word,
            _ => o.port = Some(word),
        }
    }
    if o.board.is_empty() || o.runs == 0 {
        return Err(HELP.into());
    }
    Ok(o)
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut words = env::args().skip(1);
    match words.next().as_deref() {
        Some("ports") => {
            for port in list_ports()? {
                println!("{port:?}");
            }
            Ok(())
        }
        Some("compile") => compile(options(words)?).await,
        Some("upload") => upload(options(words)?).await,
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

/// One of the two contestants, with its own copy of everything.
struct Side {
    folder: PathBuf,
    config: PathBuf,
}

impl Side {
    /// Uses the user's own settings, except for the place of the build cache.
    fn new(cli: Option<&Path>, root: &Path, name: &str, config: Option<&Path>) -> Result<Self> {
        let folder = root.join(name);
        fs::create_dir_all(&folder)?;
        let Some(cli) = cli else {
            return Ok(Side {
                folder,
                config: PathBuf::new(),
            });
        };
        let mut dump = Command::new(cli);
        dump.args(["config", "dump"]);
        if let Some(config) = config {
            dump.arg("--config-file").arg(config);
        }
        let settings = String::from_utf8(dump.output()?.stdout)?;
        if settings.contains("build_cache:") {
            return Err(
                "Your arduino-cli settings have a build_cache section. Pass a copy without it as --config.".into(),
            );
        }
        let config = folder.join("arduino-cli.yaml");
        // In single quotes YAML takes the backslashes of Windows paths as they are.
        let cache = folder.join("cache").display().to_string().replace('\'', "''");
        fs::write(
            &config,
            format!("{}\nbuild_cache:\n    path: '{cache}'\n", settings.trim()),
        )?;
        Ok(Side { folder, config })
    }

    /// Forgets every compiled file.
    fn forget(&self) -> Result<()> {
        let cache = self.folder.join("cache");
        // On Windows a virus scanner may still be looking at the files of the last build.
        for _ in 0..50 {
            if !cache.exists() || fs::remove_dir_all(&cache).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(fs::remove_dir_all(cache)?)
    }

    fn sketch(&self, folder: &str, name: &str, text: &str) -> Result<PathBuf> {
        let sketch = self.folder.join(folder).join(name);
        fs::create_dir_all(&sketch)?;
        fs::write(sketch.join(format!("{name}.ino")), text)?;
        Ok(sketch)
    }
}

async fn ours(compiler: &Compiler, board: &str, sketch: &Path) -> Result<(Duration, Image, PathBuf)> {
    let job = Job {
        sketch: sketch.into(),
        fqbn: board.into(),
        ..Job::default()
    };
    let began = Instant::now();
    let built = compiler.compile(&job, |_| ()).await?;
    let image = Image::read(
        board,
        sketch,
        &built.folder,
        built.properties.upload_arguments().as_deref(),
        || compiler.tools(board, None).map_err(Box::<dyn Error>::from),
    )?;
    Ok((began.elapsed(), image, built.folder))
}

fn theirs(cli: &Path, config: &Path, words: &[&str]) -> Result<Duration> {
    let began = Instant::now();
    let out = Command::new(cli)
        .arg("--config-file")
        .arg(config)
        .args(words)
        .stdin(Stdio::null())
        .output()?;
    let took = began.elapsed();
    if out.status.success() {
        Ok(took)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string().into())
    }
}

/// The median and the slowest, in seconds.
fn summary(times: &[Duration]) -> String {
    let mut t: Vec<f32> = times.iter().map(Duration::as_secs_f32).collect();
    if t.is_empty() {
        return "- | -".into();
    }
    t.sort_by(f32::total_cmp);
    let middle = (t[(t.len() - 1) / 2] + t[t.len() / 2]) / 2.0;
    format!("{middle:.2} | {:.2}", t[t.len() - 1])
}

fn root() -> Result<PathBuf> {
    let root = env::temp_dir().join(format!("benchctl-{}", std::process::id()));
    fs::create_dir_all(&root)?;
    Ok(root)
}

async fn compile(o: Options) -> Result<()> {
    let cli = find_tool("arduino-cli");
    let root = root()?;
    let a = Side::new(cli.as_deref(), &root, "ours", o.config.as_deref())?;
    let b = Side::new(cli.as_deref(), &root, "theirs", o.config.as_deref())?;
    let began = Instant::now();
    let installed = open(o.config.as_deref(), &[])?;
    println!("Compile, {}, {} runs. Seconds.\n", o.board, o.runs);
    println!(
        "Getting ready, once for each start of the app: {:.2} s\n",
        began.elapsed().as_secs_f32()
    );
    println!("| Sketch | Case | BenchIDE median | slowest | arduino-cli median | slowest |\n|---|---|---|---|---|---|");
    let sides = if cli.is_some() { 2 } else { 1 };
    let compiler = installed.compiler().with_cache(a.folder.join("cache"));
    for (name, text) in sketches(&o.board) {
        if o.only.as_deref().is_some_and(|only| only != name) {
            continue;
        }
        for case in ["first build", "no change", "one line changed", "library added"] {
            let (mut x, mut y) = (Vec::new(), Vec::new());
            for run in 0..o.runs {
                // A library stays compiled in the sketch's build, so that case needs a new sketch every time.
                let folder = match case {
                    "library added" => format!("sketch{run}"),
                    _ => "sketch".into(),
                };
                let fresh = case == "library added";
                for side in [&a, &b].into_iter().take(sides) {
                    let sketch = side.sketch(&folder, name, text)?;
                    if case == "first build" {
                        side.forget()?;
                    }
                    if fresh || (run == 0 && case != "first build") {
                        prepare(side, &a, &compiler, cli.as_deref(), &o.board, &sketch).await?;
                    }
                    match case {
                        "one line changed" => _ = side.sketch(&folder, name, &edited(text, run))?,
                        "library added" => _ = side.sketch(&folder, name, &with_library(text))?,
                        _ => {}
                    }
                }
                let sketch = |side: &Side| side.folder.join(&folder).join(name);
                // They take turns at going first, so that neither gains from a warm disk.
                for first in [run % 2 == 0, run % 2 != 0] {
                    if first {
                        x.push(ours(&compiler, &o.board, &sketch(&a)).await?.0);
                    } else if let Some(cli) = &cli {
                        let path = sketch(&b).display().to_string();
                        y.push(theirs(cli, &b.config, &["compile", "--fqbn", &o.board, &path])?);
                    }
                }
            }
            println!("| {name} | {case} | {} | {} |", summary(&x), summary(&y));
        }
    }
    fs::remove_dir_all(root)?;
    Ok(())
}

/// A build that is not measured.
async fn prepare(
    side: &Side,
    a: &Side,
    compiler: &Compiler,
    cli: Option<&Path>,
    board: &str,
    sketch: &Path,
) -> Result<()> {
    if std::ptr::eq(side, a) {
        ours(compiler, board, sketch).await?;
    } else if let Some(cli) = cli {
        theirs(
            cli,
            &side.config,
            &["compile", "--fqbn", board, &sketch.display().to_string()],
        )?;
    }
    Ok(())
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

async fn upload(o: Options) -> Result<()> {
    let port = o.port.ok_or("Which port? `benchctl ports` lists them.")?;
    let cli = find_tool("arduino-cli");
    let root = root()?;
    let side = Side::new(cli.as_deref(), &root, "builds", o.config.as_deref())?;
    let compiler = open(o.config.as_deref(), &[])?
        .compiler()
        .with_cache(side.folder.join("cache"));
    println!(
        "Upload to {} on {port}, {} runs. Seconds. Every BenchIDE upload is verified.\n",
        o.board, o.runs
    );
    println!("| Sketch | Case | How | median | slowest | failed |\n|---|---|---|---|---|---|");
    for (name, text) in sketches(&o.board) {
        if o.only.as_deref().is_some_and(|only| only != name) {
            continue;
        }
        // Compiled before anything is measured. Build 0 only brings the board into a known state.
        let mut builds: Vec<(Image, PathBuf)> = Vec::new();
        for run in 0..=o.runs {
            let sketch = side.sketch("sketch", name, &edited(text, run))?;
            let (_, image, folder) = ours(&compiler, &o.board, &sketch).await?;
            let kept = root.join(format!("{name}-{run}"));
            copy(&folder, &kept)?;
            builds.push((image, kept));
        }
        for case in ["one line changed", "same program again"] {
            let build = |run: usize| &builds[if case == "one line changed" { run } else { 0 }];
            for how in ["BenchIDE", "arduino-cli", "arduino-cli --verify"] {
                if how != "BenchIDE" && cli.is_none() {
                    continue;
                }
                let (mut times, mut failed) = (Vec::new(), 0);
                for run in 0..=o.runs {
                    let result = if how == "BenchIDE" {
                        let previous = match run.checked_sub(1).map(|r| &build(r).0) {
                            Some(Image::Files(files)) => files.clone(),
                            _ => Vec::new(),
                        };
                        send(&o.board, &port, &build(run).0, previous)
                    } else if let Some(cli) = &cli {
                        let folder = build(run).1.display().to_string();
                        let mut words = vec!["upload", "--fqbn", &o.board, "--port", &port, "--input-dir", &folder];
                        words.extend(how.strip_prefix("arduino-cli ").filter(|w| !w.is_empty()));
                        theirs(cli, &side.config, &words)
                    } else {
                        continue;
                    };
                    match result {
                        Ok(took) if run > 0 => times.push(took),
                        Ok(_) => {}
                        Err(e) => {
                            failed += 1;
                            eprintln!("{how}, run {run}: {e}");
                        }
                    }
                    if run == 0 && failed > 0 {
                        return Err("The first upload failed, so nothing was measured.".into());
                    }
                }
                println!("| {name} | {case} | {how} | {} | {failed} |", summary(&times));
            }
        }
    }
    fs::remove_dir_all(root)?;
    Ok(())
}

/// One upload with our own uploader, from opening the port to closing it.
fn send(board: &str, port: &str, image: &Image, previous: Vec<FlashFile>) -> Result<Duration> {
    let began = Instant::now();
    let session = PortManager::new(SystemOpener).open(port, 115_200)?;
    let uploader = image.uploader(board, previous, BAUD_RATES[0])?;
    uploader.upload(&session, &mut |_| ())?;
    drop(session);
    Ok(began.elapsed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sketch_can_be_edited_for_every_case() {
        for board in ["arduino:avr:uno", "esp32:esp32:esp32"] {
            for (_, text) in sketches(board) {
                assert_ne!(edited(text, 0), edited(text, 1));
                assert_eq!(edited(text, 0).lines().count(), text.lines().count());
                assert!(!text.contains("Wire") && with_library(text).contains("Wire.begin();"));
            }
        }
    }

    #[test]
    fn the_median_is_the_middle() {
        let t = |s: &[u64]| summary(&s.iter().map(|s| Duration::from_secs(*s)).collect::<Vec<_>>());
        assert_eq!(t(&[9, 1, 2]), "2.00 | 9.00");
        assert_eq!(t(&[4, 1, 2, 9]), "3.00 | 9.00");
        assert_eq!(t(&[]), "- | -");
    }
}
