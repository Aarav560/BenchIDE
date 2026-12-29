//! Runs a platform's recipes in the order of Arduino's sketch build process.

use std::collections::HashMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::gcc::{self, Diagnostic};
use crate::hardware::{Board, Folders, Platform, folders};
use crate::library::{self, Library, Place, Precompiled};
use crate::props::{Map, split};
use crate::prototypes::{self, Insertion};
use crate::sketch::{Sketch, extension, is_source, sources, write};
use crate::{Error, Section};

/// What to build.
#[derive(Debug, Clone, Default)]
pub struct Job {
    pub sketch: PathBuf,
    pub fqbn: String,
    /// Replaces files on disk, by path relative to the sketch.
    pub unsaved: HashMap<String, String>,
    /// `none`, `default`, `more` or `all`.
    pub warnings: String,
    /// Where compiled files and cores are kept between builds.
    pub cache: PathBuf,
    /// The folder for this build, if not one inside the cache.
    pub folder: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Built {
    pub folder: PathBuf,
    pub properties: Map,
    pub sections: Vec<Section>,
    pub warnings: Vec<Diagnostic>,
    pub board: Platform,
    pub core: Platform,
    pub libraries: Vec<Library>,
}

/// Builds that nobody used for this long are deleted.
const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);
/// Windows allows 32767 characters for one command.
const LONGEST: usize = 30_000;

/// Builds a sketch. Setting `stop` ends it soon after. `on_progress` gets a number from 0 to 1.
pub fn build(at: &Folders, job: &Job, stop: &AtomicBool, on_progress: &(dyn Fn(f32) + Sync)) -> Result<Built, Error> {
    let mut b = begin(at, job, stop, on_progress)?;
    b.hooks("prebuild")?;
    on_progress(0.05);
    let sources = b.sketch.copy(&b.folder.join("sketch"), true)?;
    let libraries = b.discover(at, &sources)?;
    on_progress(0.2);
    let mut objects = b.compile_sketch(&sources, &libraries)?;
    on_progress(0.35);
    objects.extend(b.compile_libraries(&libraries)?);
    on_progress(0.6);
    let (variant, archive) = b.compile_core(&job.cache)?;
    objects.extend(variant);
    on_progress(0.8);
    b.link(&objects, &archive)?;
    on_progress(0.95);
    let sections = b.sizes()?;
    on_progress(1.0);

    let output = std::mem::take(&mut *b.output.lock().unwrap_or_else(PoisonError::into_inner));
    Ok(Built {
        warnings: gcc::diagnostics(&output, &b.main)
            .into_iter()
            .filter(|d| !d.error)
            .collect(),
        folder: b.folder,
        properties: b.properties,
        sections,
        core: b.board.core,
        board: b.board.platform,
        libraries,
    })
}

/// What a program needs that reads the sketch as the compiler does.
#[derive(Debug)]
pub struct Reading {
    /// Holds copies of the sketch's files.
    pub folder: PathBuf,
    /// The merged `.ino` files.
    pub main: PathBuf,
    /// Declarations that the merged file needs.
    pub insertions: Vec<Insertion>,
    /// Each file of the sketch with a command for clang.
    pub commands: Vec<(PathBuf, Vec<String>)>,
}

/// Finds the libraries of a sketch and the commands that would compile it. Mistakes in the sketch do not stop this.
pub fn read(at: &Folders, job: &Job, stop: &AtomicBool) -> Result<Reading, Error> {
    let sketch = std::path::absolute(&job.sketch)?;
    let mut job = job.clone();
    job.folder = Some(job.cache.join("language").join(hash(&(sketch, &job.fqbn))));
    let mut b = begin(at, &job, stop, &|_| {})?;
    b.patient = true;
    b.hooks("prebuild")?;
    let folder = b.folder.join("sketch");
    b.sketch.copy(&folder, false)?;
    let sources: Vec<PathBuf> = b.sketch.others().map(|f| folder.join(f)).collect();
    let compiled: Vec<PathBuf> = sources.iter().filter(|p| is_source(p)).cloned().collect();
    let libraries = b.discover(at, &compiled)?;
    let text = fs::read(folder.join(format!("{}.cpp.ii", b.sketch.main))).unwrap_or_default();
    let insertions = prototypes::missing(&String::from_utf8_lossy(&text), &b.sketch.tabs());
    let main = folder.join(format!("{}.cpp", b.sketch.main));
    let includes = b.includes(&libraries);
    let mut commands = Vec::new();
    for source in std::iter::once(main.clone()).chain(sources) {
        // A header is read as part of the C++ files.
        let kind = if is_source(&source) { extension(&source) } else { "cpp" };
        if kind == "S" {
            continue;
        }
        let unit = Unit {
            object: beside(&source, ".o"),
            source: source.clone(),
        };
        let command = b.command(&b.recipe(kind, &includes)?, &unit);
        commands.push((unit.source.clone(), b.for_clang(&command, kind == "c", &unit.source)?));
    }
    Ok(Reading {
        folder,
        main,
        insertions,
        commands,
    })
}

/// Reads everything, and makes the folder for the build.
fn begin<'a>(
    at: &Folders,
    job: &Job,
    stop: &'a AtomicBool,
    on_progress: &'a (dyn Fn(f32) + Sync),
) -> Result<Build<'a>, Error> {
    let board = Board::load(at, &job.fqbn)?;
    let sketch_folder = std::path::absolute(&job.sketch)?;
    let sketch = Sketch::read(&sketch_folder, &job.unsaved)?;
    let folder = match &job.folder {
        Some(folder) => std::path::absolute(folder)?,
        // Short names, because many Windows programs stop at paths of 260 characters.
        None => job.cache.join("sketches").join(hash(&(&sketch_folder, &job.fqbn))),
    };
    fs::create_dir_all(folder.join("sketch"))?;
    // Two programs may build the same sketch, but not at once.
    let lock = fs::File::create(folder.join("used.stamp"))?;
    lock.lock()?;
    prune(&job.cache);

    let mut properties = board.properties.clone();
    let path = |p: &Path| p.to_string_lossy().into_owned();
    properties.set("build.path", path(&folder));
    properties.set("build.project_name", sketch.main.as_str());
    properties.set("build.source.path", path(&sketch_folder));
    properties.set("sketch_path", path(&sketch_folder));
    // A few platforms look for a portable IDE's preferences there.
    let program = std::env::current_exe().unwrap_or_default();
    properties.set("runtime.ide.path", path(program.parent().unwrap_or(&folder)));
    let level = if job.warnings.is_empty() {
        "default"
    } else {
        &job.warnings
    };
    if let Some(flags) = properties
        .get(&format!("compiler.warning_flags.{level}"))
        .map(String::from)
    {
        properties.set("compiler.warning_flags", flags);
    }
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for (key, value) in [("utc", now), ("local", now), ("zone", 0), ("dst", 0)] {
        properties.set(&format!("extra.time.{key}"), value.to_string());
    }

    Ok(Build {
        main: sketch_folder.join(&sketch.main),
        sketch,
        board,
        folder,
        properties,
        stop,
        on_progress,
        times: Mutex::default(),
        output: Mutex::default(),
        patient: false,
        _lock: lock,
    })
}

/// Makes an empty header in `folder`. `false` if its name would lead out of there.
fn blank(folder: &Path, header: &str) -> Result<bool, Error> {
    let name = Path::new(header);
    if header.contains(':') || !name.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Ok(false);
    }
    let file = folder.join(name);
    fs::create_dir_all(file.parent().unwrap_or(folder))?;
    fs::write(file, "")?;
    Ok(true)
}

/// Reads what `gcc -E -dM -v` prints: the names it defines, and the folders where it looks for headers.
fn own_words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let target = text
        .lines()
        .find_map(|l| l.strip_prefix("Target: "))
        .unwrap_or_default();
    // clang has no idea of some chips. A plain 32-bit machine comes close: what the compiler defines follows below.
    let known = ["avr", "arm", "riscv32"].iter().any(|t| target.starts_with(t));
    words.push(format!(
        "--target={}",
        if known { target } else { "i386-unknown-none-elf" }
    ));
    words.push("-nostdinc".into());
    words.push("-ferror-limit=0".into());
    // What the compiler was told about the chip, such as `-mmcu=atmega328p`, shows in the names it defines.
    let chip = [
        "__AVR", "__avr", "__ARM", "__arm", "__thumb", "__riscv", "__xtensa", "__XTENSA", "__XCHAL",
    ];
    words.extend(
        text.lines()
            .filter_map(|l| l.strip_prefix("#define ")?.split_once(' '))
            .filter(|(name, _)| !name.contains('(') && chip.iter().any(|c| name.starts_with(c)))
            .map(|(name, value)| format!("-D{name}={value}")),
    );
    let folders = text
        .lines()
        .skip_while(|l| !l.starts_with("#include <...>"))
        .skip(1)
        .take_while(|l| l.starts_with(' '));
    for folder in folders {
        let folder = folder.trim();
        // `..` in a path hides that two paths are the same.
        let folder = fs::canonicalize(folder).map_or_else(|_| folder.into(), |p| p.to_string_lossy().into_owned());
        words.push("-isystem".into());
        words.push(folder.strip_prefix(r"\\?\").map_or(folder.clone(), String::from));
    }
    words
}

fn hash(value: &impl Hash) -> String {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Deletes what was not used for a month. Only folders that we made, which hold our stamp.
fn prune(cache: &Path) {
    for old in ["sketches", "cores", "language"]
        .iter()
        .flat_map(|f| folders(&cache.join(f)))
    {
        let used = fs::metadata(old.join("used.stamp")).and_then(|m| m.modified());
        if used.is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP)) {
            let _ = fs::remove_dir_all(old);
        }
    }
}

struct Build<'a> {
    sketch: Sketch,
    /// The sketch's main file.
    main: PathBuf,
    board: Board,
    folder: PathBuf,
    properties: Map,
    stop: &'a AtomicBool,
    on_progress: &'a (dyn Fn(f32) + Sync),
    /// When files were changed. Asking the disk is slow, and most sources use the same headers.
    times: Mutex<HashMap<PathBuf, Option<SystemTime>>>,
    /// What the compiler said, for the warnings.
    output: Mutex<String>,
    /// Whether to go on although a header is nowhere to be found.
    patient: bool,
    _lock: fs::File,
}

/// One source file, and where its result goes.
struct Unit {
    source: PathBuf,
    object: PathBuf,
}

/// What was learned about a sketch's libraries, so that the next build need not look again.
#[derive(Serialize, Deserialize)]
struct Scan {
    key: String,
    libraries: Vec<PathBuf>,
    files: Vec<PathBuf>,
    merged: String,
}

fn beside(path: &Path, extension: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(extension);
    name.into()
}

/// The folder where a flat library keeps more sources.
fn utility(library: &Library) -> Option<PathBuf> {
    Some(library.source.join("utility")).filter(|u| !library.recursive && u.is_dir())
}

fn include(path: &Path) -> String {
    format!("\"-I{}\"", path.display())
}

impl Build<'_> {
    fn run(&self, command: &[String]) -> Result<(bool, String), Error> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped);
        }
        let Some((program, arguments)) = command.split_first() else {
            return Ok((true, String::new()));
        };
        let mut process = Command::new(program);
        // Messages in English, because we read them.
        process
            .args(arguments)
            .current_dir(&self.folder)
            .env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .stdin(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut process, 0x0800_0000); // CREATE_NO_WINDOW
        let output = process
            .output()
            .map_err(|e| Error::Other(format!("{program} could not be started: {e}")))?;
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Ok((output.status.success(), text))
    }

    /// Runs a step that has nothing to do with the user's code.
    fn step(&self, properties: &Map, recipe: &str) -> Result<String, Error> {
        let command = properties.command(recipe);
        match self.run(&command)? {
            (true, output) => Ok(output),
            (false, output) => Err(Error::Step {
                command: command.join(" "),
                output,
            }),
        }
    }

    fn hooks(&self, name: &str) -> Result<(), Error> {
        for recipe in self.properties.recipes(&format!("recipe.hooks.{name}.")) {
            self.step(&self.properties, recipe)?;
        }
        Ok(())
    }

    fn failed(&self, output: String) -> Error {
        Error::Sketch {
            diagnostics: gcc::diagnostics(&output, &self.main),
            output,
        }
    }

    /// Does work for `count` things on all processors. Results come in order.
    fn parallel<T: Send>(
        &self,
        count: usize,
        work: impl Fn(usize) -> Result<T, Error> + Sync,
    ) -> Result<Vec<T>, Error> {
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<Option<Result<T, Error>>>> = Mutex::new((0..count).map(|_| None).collect());
        let threads = std::thread::available_parallelism().map_or(2, usize::from).min(count);
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    loop {
                        let n = next.fetch_add(1, Ordering::Relaxed);
                        if n >= count {
                            break;
                        }
                        let result = work(n);
                        if result.is_err() {
                            next.store(count, Ordering::Relaxed);
                        }
                        results.lock().unwrap_or_else(PoisonError::into_inner)[n] = Some(result);
                    }
                });
            }
        });
        results
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .into_iter()
            .flatten()
            .collect()
    }

    fn time(&self, path: &Path) -> Option<SystemTime> {
        let mut times = self.times.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(time) = times.get(path) {
            return *time;
        }
        let time = fs::metadata(path).and_then(|m| m.modified()).ok();
        times.insert(path.to_path_buf(), time);
        time
    }

    /// Whether no file is newer than `stamp`, and all still exist.
    fn older<'p>(&self, files: impl IntoIterator<Item = &'p Path>, stamp: SystemTime) -> bool {
        files.into_iter().all(|f| self.time(f).is_some_and(|t| t <= stamp))
    }

    /// The include path: the core, the variant, and the libraries in the order they were found.
    fn includes(&self, libraries: &[Library]) -> String {
        let own = ["build.core.path", "build.variant.path"].map(|k| self.properties.text(k));
        let own = own.iter().filter(|p| !p.is_empty()).map(|p| include(Path::new(p)));
        own.chain(libraries.iter().map(|l| include(&l.source)))
            .collect::<Vec<_>>()
            .join(" ")
    }

    // Finding libraries

    fn preprocess(&self, source: &Path, includes: &str, to: Option<&Path>) -> Result<(bool, String), Error> {
        let mut p = self.properties.clone();
        p.set("build.library_discovery_phase", "1");
        if p.get("recipe.preproc.macros").is_none() {
            let recipe = p.text("recipe.cpp.o.pattern");
            let recipe = recipe
                .replace("{compiler.cpp.flags}", "{compiler.cpp.flags} -w -x c++ -E")
                .replace("{object_file}", "{preprocessed_file_path}");
            p.set("recipe.preproc.macros", recipe);
        }
        let nowhere = if cfg!(windows) { "NUL" } else { "/dev/null" };
        p.set("includes", includes);
        p.set("source_file", source.to_string_lossy());
        p.set(
            "preprocessed_file_path",
            to.map_or(nowhere.into(), Path::to_string_lossy),
        );
        let mut command = p.command(p.text("recipe.preproc.macros"));
        command.retain(|a| !["-MMD", "-MD", "-CC", "-C"].contains(&a.as_str()));
        command.extend([
            "-MMD".into(),
            "-MF".into(),
            self.scanned(source).to_string_lossy().into_owned(),
        ]);
        self.run(&command)
    }

    /// Where the list of files goes that a source needs, for finding libraries.
    fn scanned(&self, source: &Path) -> PathBuf {
        match source.strip_prefix(&self.folder) {
            Ok(_) => beside(source, ".scan.d"),
            Err(_) => self.folder.join("scan").join(format!("{}.d", hash(&source))),
        }
    }

    fn library_sources(&self, library: &Library) -> Vec<PathBuf> {
        if library.precompiled == Precompiled::Full && self.ready_made(library).is_some() {
            return Vec::new();
        }
        let mut found = sources(&library.source, library.recursive);
        found.extend(utility(library).map(|u| sources(&u, false)).unwrap_or_default());
        found.retain(|p| is_source(p));
        found
    }

    /// Finds the libraries a sketch needs, by letting the compiler look for headers and helping it each time one is
    /// absent. Also writes the sketch as C++, with declarations added.
    fn discover(&self, at: &Folders, others: &[PathBuf]) -> Result<Vec<Library>, Error> {
        let architecture = self.board.platform.architecture.as_str();
        let mut all = at.libraries();
        all.extend(Library::all(
            &self.board.platform.path.join("libraries"),
            Place::Platform,
        ));
        if self.board.core.path != self.board.platform.path {
            all.extend(Library::all(&self.board.core.path.join("libraries"), Place::Core));
        }
        let folder = self.folder.join("sketch");
        let merged_path = folder.join(format!("{}.cpp.merged", self.sketch.main));
        let preprocessed = folder.join(format!("{}.cpp.ii", self.sketch.main));
        let cpp = folder.join(format!("{}.cpp", self.sketch.main));
        let merged = self.sketch.merged(&[]);
        write(&merged_path, merged.as_bytes())?;
        fs::create_dir_all(self.folder.join("scan"))?;

        // What was found last time still holds when nothing changed that could matter.
        let memory = self.folder.join("scan.json");
        let known: Vec<String> = all.iter().map(|l| format!("{l:?}")).collect();
        let recipes =
            ["recipe.preproc.macros", "recipe.cpp.o.pattern"].map(|r| self.properties.expand(self.properties.text(r)));
        let recipes = recipes.map(|r| split(&r).iter().map(|a| self.with_contents(a)).collect::<Vec<_>>());
        let key = hash(&(self.sketch.directives(), known, recipes));
        let old: Option<Scan> = fs::read(&memory).ok().and_then(|t| serde_json::from_slice(&t).ok());
        let old = old.filter(|s| {
            s.key == key
                && self
                    .time(&memory)
                    .is_some_and(|stamp| self.older(s.files.iter().map(PathBuf::as_path), stamp))
        });
        if let Some(old) = old {
            let find = |p: &PathBuf| all.iter().find(|l| l.path == *p).cloned();
            if let Some(libraries) = old.libraries.iter().map(find).collect::<Option<Vec<_>>>() {
                if old.merged != hash(&merged) || !cpp.is_file() {
                    let (good, _) = self.preprocess(&merged_path, &self.includes(&libraries), Some(&preprocessed))?;
                    self.write_sketch(&cpp, good.then_some(&preprocessed))?;
                    fs::write(
                        &memory,
                        serde_json::to_vec(&Scan {
                            merged: hash(&merged),
                            ..old
                        })
                        .unwrap_or_default(),
                    )?;
                }
                return Ok(libraries);
            }
        }
        let _ = fs::remove_file(&memory);

        let mut libraries: Vec<Library> = Vec::new();
        // Each source, with the library it belongs to.
        let mut queue: Vec<(PathBuf, Option<usize>)> = vec![(merged_path, None)];
        queue.extend(others.iter().map(|p| (p.clone(), None)));
        let own = queue.len();
        // Headers that nothing provides. Empty files take their place, so that the next one is found too and the user
        // hears of all of them at once.
        let blanks = self.folder.join("scan/absent");
        let _ = fs::remove_dir_all(&blanks);
        let mut lost: Vec<(String, String)> = Vec::new();
        // Sources are looked at several at once. A result counts only if nothing was added since.
        let mut results: HashMap<usize, (usize, (bool, String))> = HashMap::new();
        let batch = std::thread::available_parallelism().map_or(2, usize::from) * 2;
        let mut n = 0;
        while n < queue.len() {
            if results
                .get(&n)
                .is_none_or(|(count, _)| *count != libraries.len() + lost.len())
            {
                let mut includes = self.includes(&libraries);
                if !lost.is_empty() {
                    includes = format!("{includes} {}", include(&blanks));
                }
                let until = queue.len().min(n + batch);
                let found = self.parallel(until - n, |i| {
                    let (source, library) = &queue[n + i];
                    let extra = library
                        .and_then(|l| utility(&libraries[l]))
                        .map(|u| format!(" {}", include(&u)));
                    let to = (n + i == 0).then_some(preprocessed.as_path());
                    self.preprocess(source, &(includes.clone() + &extra.unwrap_or_default()), to)
                })?;
                results.extend(
                    found
                        .into_iter()
                        .enumerate()
                        .map(|(i, r)| (n + i, (libraries.len() + lost.len(), r))),
                );
            }
            let Some((_, (good, output))) = results.get(&n) else {
                break;
            };
            let absent = if *good { None } else { gcc::absent_header(output) };
            if let Some(header) = absent {
                let candidates: Vec<Library> = all
                    .iter()
                    .filter(|l| !libraries.iter().any(|u| u.name == l.name))
                    .cloned()
                    .collect();
                if let Some(library) = library::resolve(&candidates, header, architecture) {
                    let index = libraries.len();
                    queue.extend(self.library_sources(library).into_iter().map(|s| (s, Some(index))));
                    libraries.push(library.clone());
                    continue;
                }
                if n < own && !lost.iter().any(|(h, _)| h == header) {
                    let blank = blank(&blanks, header)?;
                    lost.push((header.to_string(), output.clone()));
                    if blank {
                        continue;
                    }
                }
            }
            n += 1;
        }
        if !lost.is_empty() && !self.patient {
            return Err(self.failed(
                lost.into_iter()
                    .map(|(_, output)| output)
                    .collect::<Vec<_>>()
                    .join("\n"),
            ));
        }
        let good = results.get(&0).is_some_and(|(_, (good, _))| *good);
        self.write_sketch(&cpp, good.then_some(&preprocessed))?;

        // The sketch's own files are covered by the key.
        let mut files: Vec<PathBuf> = queue
            .iter()
            .filter_map(|(source, _)| fs::read_to_string(self.scanned(source)).ok())
            .flat_map(|t| gcc::dependencies(&t))
            .map(PathBuf::from)
            .filter(|p| !p.starts_with(&folder))
            .collect();
        files.sort();
        files.dedup();
        // One that failed for another reason, such as `#error`, may have more to say later.
        if lost.is_empty() && (0..queue.len()).all(|n| results.get(&n).is_some_and(|(_, (good, _))| *good)) {
            let scan = Scan {
                key,
                libraries: libraries.iter().map(|l| l.path.clone()).collect(),
                files,
                merged: hash(&merged),
            };
            fs::write(&memory, serde_json::to_vec(&scan).unwrap_or_default())?;
        }
        Ok(libraries)
    }

    fn write_sketch(&self, cpp: &Path, preprocessed: Option<&PathBuf>) -> Result<(), Error> {
        let text = preprocessed.and_then(|p| fs::read(p).ok()).unwrap_or_default();
        let missing = prototypes::missing(&String::from_utf8_lossy(&text), &self.sketch.tabs());
        write(cpp, self.sketch.merged(&missing).as_bytes())?;
        Ok(())
    }

    /// The same command in words that clang knows, whatever the chip: only what changes the meaning of the code stays, and
    /// the compiler's own folders and names are spelled out.
    fn for_clang(&self, command: &[String], c: bool, source: &Path) -> Result<Vec<String>, Error> {
        let Some((compiler, arguments)) = command.split_first() else {
            return Ok(Vec::new());
        };
        let mut plain = Vec::new();
        for argument in arguments {
            match argument
                .strip_prefix('@')
                .and_then(|f| fs::read_to_string(self.folder.join(f)).ok())
            {
                Some(text) => plain.extend(split(&text.replace('\n', " "))),
                None => plain.push(argument.clone()),
            }
        }
        let mut kept: Vec<String> = Vec::new();
        let mut machine: Vec<String> = Vec::new();
        let mut all = plain.into_iter();
        while let Some(argument) = all.next() {
            // These may have their value as the next argument.
            let pair = [
                "-I",
                "-D",
                "-U",
                "-isystem",
                "-iquote",
                "-idirafter",
                "-include",
                "-iprefix",
                "-imacros",
                "-iwithprefix",
                "-iwithprefixbefore",
            ];
            if pair.contains(&argument.as_str()) {
                kept.push(argument);
                kept.extend(all.next());
            } else if ["-I", "-D", "-U", "-i", "-std="]
                .iter()
                .any(|p| argument.starts_with(p))
            {
                if argument.starts_with("-std=") {
                    machine.push(argument.clone());
                }
                kept.push(argument);
            } else if argument.starts_with("-m") {
                machine.push(argument);
            } else if [
                "-fno-exceptions",
                "-fno-rtti",
                "-fexceptions",
                "-frtti",
                "-fshort-enums",
                "-funsigned-char",
                "-fpermissive",
            ]
            .contains(&argument.as_str())
            {
                machine.push(argument.clone());
                kept.push(argument);
            }
        }
        let own = self.own_words(compiler, &machine, c)?;
        let mut out = vec!["clang".to_string(), if c { "-xc" } else { "-xc++" }.into()];
        out.extend(own);
        out.extend(kept);
        out.push(source.to_string_lossy().into_owned());
        Ok(out)
    }

    /// What the compiler knows by itself: its folders and names, as arguments. Asked once and kept.
    fn own_words(&self, compiler: &str, machine: &[String], c: bool) -> Result<Vec<String>, Error> {
        let place = self.folder.join("scan");
        fs::create_dir_all(&place)?;
        let memory = place.join(format!("words-{}.json", hash(&(compiler, machine, c))));
        if let Some(old) = fs::read(&memory).ok().and_then(|t| serde_json::from_slice(&t).ok()) {
            return Ok(old);
        }
        let nowhere = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let mut command = vec![compiler.to_string()];
        command.extend(machine.iter().cloned());
        command.extend(["-E", "-dM", "-v", if c { "-xc" } else { "-xc++" }, nowhere].map(String::from));
        let (good, text) = self.run(&command)?;
        let words = own_words(&text);
        if good {
            fs::write(&memory, serde_json::to_vec(&words).unwrap_or_default())?;
        }
        Ok(words)
    }

    // Compiling

    /// `@file` arguments stand for the file's text, so a change in it is a change of the command.
    fn with_contents(&self, argument: &str) -> String {
        let file = argument
            .strip_prefix('@')
            .map(Path::new)
            .filter(|p| p.starts_with(&self.folder));
        match file {
            Some(file) => format!("{argument}\n{}", fs::read_to_string(file).unwrap_or_default()),
            None => argument.into(),
        }
    }

    fn command(&self, recipe: &str, unit: &Unit) -> Vec<String> {
        let text = recipe
            .replace("{source_file}", &unit.source.to_string_lossy())
            .replace("{object_file}", &unit.object.to_string_lossy());
        Map::default().command(&text)
    }

    /// The recipe for a kind of source, with everything filled in but the file names.
    fn recipe(&self, extension: &str, includes: &str) -> Result<String, Error> {
        let key = |e: &str| format!("recipe.{e}.o.pattern");
        let recipe = self.properties.get(&key(extension)).or_else(|| match extension {
            "cc" | "cxx" => self.properties.get(&key("cpp")),
            _ => None,
        });
        let recipe =
            recipe.ok_or_else(|| Error::Other(format!("This board's package cannot compile .{extension} files.")))?;
        let mut properties = self.properties.clone();
        properties.set("includes", includes);
        Ok(properties.expand(recipe))
    }

    /// Compiles what changed since the last time. `all` goes on after an error, to show every mistake at once.
    fn compile(&self, units: Vec<Unit>, includes: &str, all: bool) -> Result<Vec<PathBuf>, Error> {
        let mut recipes = HashMap::new();
        for unit in &units {
            let extension = extension(&unit.source);
            if !recipes.contains_key(extension) {
                recipes.insert(extension, self.recipe(extension, includes)?);
            }
        }
        let results = self.parallel(units.len(), |n| {
            let unit = &units[n];
            let command = self.command(&recipes[extension(&unit.source)], unit);
            let result = self.compile_one(unit, &command)?;
            match result {
                (false, output) if !all => Err(self.failed(output)),
                result => Ok(result),
            }
        })?;
        let mut failed = false;
        let mut text = String::new();
        for (good, output) in results {
            failed |= !good;
            text.push_str(&output);
        }
        if failed {
            return Err(self.failed(text));
        }
        self.output
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_str(&text);
        Ok(units.into_iter().map(|u| u.object).collect())
    }

    fn compile_one(&self, unit: &Unit, command: &[String]) -> Result<(bool, String), Error> {
        let (stamp, log) = (beside(&unit.object, ".command"), beside(&unit.object, ".log"));
        let text = command
            .iter()
            .map(|a| self.with_contents(a))
            .collect::<Vec<_>>()
            .join("\n");
        let fresh = || -> Option<String> {
            let time = fs::metadata(&stamp).and_then(|m| m.modified()).ok()?;
            let needs = fs::read_to_string(unit.object.with_extension("d")).ok()?;
            let needs = gcc::dependencies(&needs);
            let same = fs::read_to_string(&stamp).is_ok_and(|t| t == text);
            (same && unit.object.is_file() && !needs.is_empty() && self.older(needs.iter().map(Path::new), time))
                .then(|| fs::read_to_string(&log).unwrap_or_default())
        };
        if let Some(output) = fresh() {
            return Ok((true, output));
        }
        if let Some(folder) = unit.object.parent() {
            fs::create_dir_all(folder)?;
        }
        let _ = fs::remove_file(&unit.object);
        // Written first: a file that changes while the compiler reads it is then newer than this.
        fs::write(&stamp, text)?;
        let (good, output) = self.run(command)?;
        fs::write(&log, &output)?;
        if !good {
            let _ = fs::remove_file(&unit.object);
        }
        Ok((good, output))
    }

    fn compile_sketch(&self, others: &[PathBuf], libraries: &[Library]) -> Result<Vec<PathBuf>, Error> {
        self.hooks("sketch.prebuild")?;
        let mut units = vec![self.folder.join("sketch").join(format!("{}.cpp", self.sketch.main))];
        units.extend(others.iter().cloned());
        let units = units
            .into_iter()
            .map(|source| Unit {
                object: beside(&source, ".o"),
                source,
            })
            .collect();
        let objects = self.compile(units, &self.includes(libraries), true)?;
        self.hooks("sketch.postbuild")?;
        Ok(objects)
    }

    /// Compiles libraries and returns what to link. Ready-made code goes into the linker flags.
    fn compile_libraries(&mut self, libraries: &[Library]) -> Result<Vec<PathBuf>, Error> {
        self.hooks("libraries.prebuild")?;
        let includes = self.includes(libraries);
        let mut objects = Vec::new();
        for (n, library) in libraries.iter().enumerate() {
            let to = self.folder.join("libraries").join(library.folder());
            if let Some((folder, files)) = self.ready_made(library) {
                let mut flags = format!(
                    "{} \"-L{}\"",
                    self.properties.text("compiler.libraries.ldflags"),
                    folder.display()
                );
                for file in files {
                    flags = format!("{flags} {file}");
                }
                self.properties
                    .set("compiler.libraries.ldflags", format!("{flags} {}", library.ldflags));
            } else if !library.ldflags.is_empty() {
                let flags = format!(
                    "{} {}",
                    self.properties.text("compiler.libraries.ldflags"),
                    library.ldflags
                );
                self.properties.set("compiler.libraries.ldflags", flags);
            }
            let units = self.library_sources(library).into_iter().map(|source| {
                let name = source.strip_prefix(&library.source).unwrap_or(&source);
                Unit {
                    object: beside(&to.join(name), ".o"),
                    source,
                }
            });
            let extra = utility(library)
                .map(|u| format!(" {}", include(&u)))
                .unwrap_or_default();
            let made = self.compile(units.collect(), &(includes.clone() + &extra), false)?;
            // Asked for by some flat libraries too, but Arduino follows it only for those with a `src` folder.
            if library.archive && library.recursive && !made.is_empty() {
                let archive = to.join(format!("{}.a", library.folder()));
                self.archive(&made, &archive)?;
                objects.push(archive);
            } else {
                objects.extend(made);
            }
            (self.on_progress)(0.35 + 0.25 * (n + 1) as f32 / libraries.len() as f32);
        }
        self.hooks("libraries.postbuild")?;
        Ok(objects)
    }

    /// The folder with ready-made code for this chip, and the linker flags for the files in it.
    fn ready_made(&self, library: &Library) -> Option<(PathBuf, Vec<String>)> {
        if library.precompiled == Precompiled::No {
            return None;
        }
        let p = &self.properties;
        let chip = library.source.join(p.expand(p.text("build.mcu")));
        let given = ["build.fpu", "build.float-abi"].map(|k| p.get(k).map(|v| p.expand(v)));
        let [fpu, abi] = match given {
            [Some(fpu), Some(abi)] => [fpu, abi],
            _ => {
                let command = p.command(p.text("recipe.cpp.o.pattern"));
                ["-mfpu=", "-mfloat-abi="].map(|f| {
                    command
                        .iter()
                        .find_map(|a| a.strip_prefix(f))
                        .unwrap_or_default()
                        .into()
                })
            }
        };
        [chip.join(format!("{fpu}-{abi}")), chip]
            .into_iter()
            .find_map(|folder| {
                let mut names: Vec<String> = fs::read_dir(&folder)
                    .ok()?
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.ends_with(".a") || n.ends_with(".so"))
                    .collect();
                names.sort();
                let mut flags: Vec<String> = Vec::new();
                for name in names {
                    let base = name.rsplit_once('.').map_or(name.as_str(), |(base, _)| base);
                    let flag = match base.strip_prefix("lib") {
                        Some(short) => format!("-l{short}"),
                        None => format!("-l:{name}"),
                    };
                    if !flags.contains(&flag) {
                        flags.push(flag);
                    }
                }
                (!flags.is_empty()).then_some((folder, flags))
            })
    }

    fn archive(&self, objects: &[PathBuf], to: &Path) -> Result<(), Error> {
        let _ = fs::remove_file(to);
        let mut p = self.properties.clone();
        p.set("archive_file", to.file_name().unwrap_or_default().to_string_lossy());
        p.set("archive_file_path", to.to_string_lossy());
        let recipe = p.text("recipe.ar.pattern").to_string();
        // Most platforms allow many files at once, which saves starting the program for each.
        let together = recipe.contains("\"{object_file}\"");
        let mut chunk = String::new();
        for (n, object) in objects.iter().enumerate() {
            let object = object.to_string_lossy();
            if !chunk.is_empty() {
                chunk.push_str("\" \"");
            }
            chunk.push_str(&object);
            if !together || chunk.len() > LONGEST / 2 || n + 1 == objects.len() {
                p.set("object_file", std::mem::take(&mut chunk));
                self.step(&p, &recipe)?;
            }
        }
        Ok(())
    }

    /// Compiles the core, or takes it from the cache: it is the same for every sketch.
    fn compile_core(&self, cache: &Path) -> Result<(Vec<PathBuf>, PathBuf), Error> {
        self.hooks("core.prebuild")?;
        let includes = self.includes(&[]);
        let to = self.folder.join("core");
        let units = |folder: &Path| -> Vec<Unit> {
            let files = sources(folder, true).into_iter().filter(|p| is_source(p));
            files
                .map(|source| {
                    let name = source.strip_prefix(folder).unwrap_or(&source);
                    Unit {
                        object: beside(&to.join(name), ".o"),
                        source,
                    }
                })
                .collect()
        };
        let variant = self.properties.text("build.variant.path");
        let variant = if variant.is_empty() {
            Vec::new()
        } else {
            units(Path::new(variant))
        };
        let variant = self.compile(variant, &includes, false)?;

        let core = PathBuf::from(self.properties.text("build.core.path"));
        let units = units(&core);
        let archive = to.join("core.a");
        fs::create_dir_all(&to)?;
        // The names of this sketch and its folder are in the command, but not in the result. Except where they are
        // given to the code itself: the Uno R4 prints them when it crashes. Such a core is for one sketch.
        let mut parts = Vec::new();
        for extension in ["c", "cpp", "S"] {
            let command = split(&self.recipe(extension, &includes).unwrap_or_default());
            parts.extend(command.iter().map(|a| {
                if a.starts_with("-D") {
                    return a.clone();
                }
                self.with_contents(a)
                    .replace(self.properties.text("build.path"), "{build}")
                    .replace(self.properties.text("build.source.path"), "{sketch}")
                    .replace(self.properties.text("build.project_name"), "{name}")
            }));
        }
        let names: Vec<&PathBuf> = units.iter().map(|u| &u.source).collect();
        let kept = cache.join("cores").join(hash(&(parts, names))).join("core.a");
        // Headers count too, so everything in the folders is compared.
        let mut files = sources(&core, true);
        files.extend(sources(Path::new(self.properties.text("build.variant.path")), true));
        let time = fs::metadata(&kept).and_then(|m| m.modified());
        if time.is_ok_and(|t| self.older(files.iter().map(PathBuf::as_path), t)) {
            // A copy with the old time, so that an unchanged core does not cause new linking.
            if fs::metadata(&archive).and_then(|m| m.modified()).ok()
                != fs::metadata(&kept).and_then(|m| m.modified()).ok()
            {
                fs::copy(&kept, &archive)?;
                fs::File::options()
                    .write(true)
                    .open(&archive)?
                    .set_modified(fs::metadata(&kept)?.modified()?)?;
            }
        } else {
            let objects = self.compile(units, &includes, false)?;
            self.archive(&objects, &archive)?;
            if let Some(folder) = kept.parent() {
                fs::create_dir_all(folder)?;
                // Moved into place whole, for a second program that looks at the same time.
                let new = folder.join(format!("core.{}", std::process::id()));
                fs::copy(&archive, &new)?;
                fs::rename(&new, &kept)?;
                let time = fs::metadata(&kept)?.modified()?;
                fs::File::options().write(true).open(&archive)?.set_modified(time)?;
            }
        }
        if let Some(folder) = kept.parent() {
            fs::write(folder.join("used.stamp"), "")?;
        }
        self.hooks("core.postbuild")?;
        Ok((variant, archive))
    }

    // Finishing

    /// Everything that the finished files depend on, to see whether they are still right.
    fn state(&self, objects: &[PathBuf], archive: &Path, recipes: &[String]) -> String {
        let mut hasher = DefaultHasher::new();
        recipes.hash(&mut hasher);
        for object in objects.iter().map(PathBuf::as_path).chain([archive]) {
            (object, fs::metadata(object).and_then(|m| m.modified()).ok()).hash(&mut hasher);
        }
        for file in sources(&self.folder, false) {
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if ["used.stamp", "link.stamp", "scan.json"].contains(&name.as_str()) {
                continue;
            }
            name.hash(&mut hasher);
            match fs::metadata(&file) {
                Ok(m) if m.len() > 1 << 20 => (m.len(), m.modified().ok()).hash(&mut hasher),
                _ => fs::read(&file).ok().hash(&mut hasher),
            }
        }
        format!("{:016x}", hasher.finish())
    }

    fn link(&self, objects: &[PathBuf], archive: &Path) -> Result<(), Error> {
        let mut p = self.properties.clone();
        let mut list = objects
            .iter()
            .map(|o| format!("\"{}\"", o.display()))
            .collect::<Vec<_>>()
            .join(" ");
        if cfg!(windows) && list.len() > LONGEST / 2 {
            let file = self.folder.join("objects.rsp");
            write(&file, list.replace('\\', "\\\\").as_bytes())?;
            list = format!("\"@{}\"", file.display());
        }
        p.set("object_files", list);
        p.set("archive_file", "core/core.a");
        p.set("archive_file_path", archive.to_string_lossy());
        let mut combine: Vec<String> = p.recipes("recipe.c.combine.").into_iter().map(String::from).collect();
        if combine.is_empty() {
            combine.push(p.text("recipe.c.combine.pattern").into());
        }
        let copies: Vec<String> = p.recipes("recipe.objcopy.").into_iter().map(String::from).collect();
        let hook = |name: &str| {
            p.recipes(&format!("recipe.hooks.{name}."))
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        let every: Vec<String> = [
            &hook("linking.prelink"),
            &combine,
            &hook("linking.postlink"),
            &hook("objcopy.preobjcopy"),
            &copies,
            &hook("objcopy.postobjcopy"),
        ]
        .into_iter()
        .flatten()
        .map(|r| p.expand(&without_time(r)))
        .collect();
        let stamp = self.folder.join("link.stamp");
        if fs::read_to_string(&stamp).is_ok_and(|s| s == self.state(objects, archive, &every)) {
            return Ok(());
        }
        let _ = fs::remove_file(&stamp);
        self.hooks("linking.prelink")?;
        for recipe in &combine {
            let (good, output) = self.run(&p.command(recipe))?;
            if !good {
                return Err(self.failed(output));
            }
        }
        self.hooks("linking.postlink")?;
        (self.on_progress)(0.9);
        self.hooks("objcopy.preobjcopy")?;
        for recipe in &copies {
            self.step(&p, recipe)?;
        }
        self.hooks("objcopy.postobjcopy")?;
        fs::write(&stamp, self.state(objects, archive, &every))?;
        Ok(())
    }

    fn sizes(&self) -> Result<Vec<Section>, Error> {
        let p = &self.properties;
        if let Some(recipe) = p.get("recipe.advanced_size.pattern").filter(|r| !r.is_empty()) {
            #[derive(Deserialize)]
            struct Part {
                name: String,
                #[serde(default)]
                size: u64,
                #[serde(default)]
                max_size: u64,
            }
            #[derive(Deserialize)]
            struct Answer {
                #[serde(default)]
                severity: String,
                #[serde(default)]
                error: String,
                #[serde(default)]
                sections: Vec<Part>,
            }
            let answer: Answer = serde_json::from_str(&self.step(p, recipe)?)
                .map_err(|e| Error::Other(format!("The size was not understood: {e}")))?;
            if answer.severity == "error" {
                return Err(Error::TooBig(answer.error));
            }
            return Ok(answer
                .sections
                .into_iter()
                .map(|s| Section {
                    name: s.name,
                    size: s.size,
                    max: s.max_size,
                })
                .collect());
        }
        let Some(recipe) = p.get("recipe.size.pattern").filter(|r| !r.is_empty()) else {
            return Ok(Vec::new());
        };
        let output = self.step(p, recipe)?;
        let mut sections = Vec::new();
        for (name, words, regex, max) in [
            ("text", "program storage", "recipe.size.regex", "upload.maximum_size"),
            ("data", "memory", "recipe.size.regex.data", "upload.maximum_data_size"),
        ] {
            let Some(regex) = p.get(regex).filter(|r| !r.is_empty()) else {
                continue;
            };
            let regex = Regex::new(regex).map_err(|e| Error::Other(e.to_string()))?;
            let size = output
                .lines()
                .filter_map(|l| regex.captures(l)?.get(1)?.as_str().parse::<u64>().ok())
                .sum();
            let max = p.expand(p.text(max)).parse().unwrap_or(0);
            if max > 0 && size > max {
                return Err(Error::TooBig(format!(
                    "it needs {size} bytes of {words}, and there are {max}."
                )));
            }
            sections.push(Section {
                name: name.into(),
                size,
                max,
            });
        }
        Ok(sections)
    }
}

/// A recipe that names the time would never count as unchanged.
fn without_time(recipe: &str) -> String {
    ["utc", "local", "zone", "dst"]
        .iter()
        .fold(recipe.into(), |r: String, k| {
            r.replace(&format!("{{extra.time.{k}}}"), "")
        })
}
