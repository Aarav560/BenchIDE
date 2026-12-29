//! The lists of boards and libraries: searching them, and installing from them.
//!
//! The folders and files are those of the Arduino IDE, which goes on seeing what we install, and the other way round.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::fetch::{self, Remote, plain, rename};
use crate::hardware::{Platform, folders};
use crate::library::{Library, Place};
use crate::props::Map;
use crate::{Board, Config, Error, Folders, Pins, Profile, Step, Wanted, compare, version};

/// Enough to choose from; a longer list only slows the window down.
const MOST: usize = 60;
const BOARDS: &str = "https://downloads.arduino.cc/packages/package_index.tar.bz2";
const LIBRARIES: &str = "https://downloads.arduino.cc/libraries/library_index.tar.bz2";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoardOption {
    pub id: String,
    pub label: String,
    /// Id, label and whether it is in use.
    pub values: Vec<(String, String, bool)>,
}

#[derive(Debug, Clone)]
pub struct Details {
    pub name: String,
    pub options: Vec<BoardOption>,
    /// Id and name.
    pub programmers: Vec<(String, String)>,
    pub properties: Map,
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

/// One line of the list of libraries, which has one for every version.
#[derive(Deserialize)]
struct Line {
    name: String,
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    maintainer: String,
    #[serde(default)]
    sentence: String,
    #[serde(default)]
    paragraph: String,
    #[serde(default)]
    website: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    architectures: Vec<String>,
    #[serde(default)]
    types: Vec<String>,
    #[serde(default, rename = "providesIncludes")]
    includes: Vec<String>,
    url: String,
    #[serde(rename = "archiveFileName")]
    file: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    checksum: String,
    #[serde(default)]
    dependencies: Vec<Need>,
}

/// A library that another one needs.
#[derive(Debug, Clone, Deserialize)]
struct Need {
    name: String,
    #[serde(default)]
    version: String,
}

#[derive(Debug, Clone)]
struct Release {
    version: String,
    remote: Remote,
    needs: Vec<Need>,
}

/// A library in the list.
#[derive(Debug)]
struct Listed {
    name: String,
    author: String,
    about: String,
    website: String,
    architectures: Vec<String>,
    headers: Vec<String>,
    /// How many other libraries need it: the best sign of what people use.
    needed: usize,
    /// Everything that a search looks at, in small letters.
    words: String,
    /// Newest first.
    releases: Vec<Release>,
}

/// What could provide a header that was not found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sought {
    pub header: String,
    /// The best first.
    pub libraries: Vec<Package>,
    /// Whether these libraries are known to have it. If not, only their names are alike.
    pub sure: bool,
    /// Whether the first one is clearly what the sketch means.
    pub clear: bool,
    /// Boards whose support brings it, if it is not for the chosen board.
    pub boards: Vec<String>,
}

/// The headers of libraries that their authors do not list. Written by `tools/headers.py`.
static HEADERS: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    include_str!("headers.txt")
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .collect()
});

/// Headers of a chip's own software, by how they begin, and the boards that have it.
const OF_CHIPS: [(&str, &str, &str); 10] = [
    // Arduino's library of this name is only for an old shield. Nearly every sketch means that of the ESP32.
    ("WiFi.h", "esp32", "ESP32"),
    ("esp_", "esp32", "ESP32"),
    ("driver/", "esp32", "ESP32"),
    ("freertos/", "esp32", "ESP32"),
    ("BluetoothSerial.h", "esp32", "ESP32"),
    ("ESP8266", "esp8266", "ESP8266"),
    ("avr/", "avr", "Arduino Uno, Nano and Mega"),
    ("util/delay.h", "avr", "Arduino Uno, Nano and Mega"),
    ("hardware/", "rp2040", "Raspberry Pi Pico"),
    ("pico/", "rp2040", "Raspberry Pi Pico"),
];

type Shelf = Arc<BTreeMap<String, Listed>>;

#[derive(Debug, Clone)]
pub struct Store {
    at: Folders,
    downloads: PathBuf,
    agent: ureq::Agent,
    /// Addresses of board lists besides Arduino's own.
    lists: Vec<String>,
    /// The list of libraries, with the time of its file. Reading it takes a moment, so that happens once.
    shelf: Arc<Mutex<Option<(SystemTime, Shelf)>>>,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn array<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn remote(v: &Value) -> Remote {
    Remote {
        url: text(v, "url").into(),
        file: text(v, "archiveFileName").into(),
        checksum: text(v, "checksum").into(),
        // Some lists write it as a number, others as text.
        size: v["size"].as_u64().or_else(|| text(v, "size").parse().ok()).unwrap_or(0),
    }
}

fn fits(architectures: &[String], fqbn: &str) -> bool {
    let wanted = fqbn.split(':').nth(1).unwrap_or_default();
    architectures.is_empty() || architectures.iter().any(|a| a == "*" || a.eq_ignore_ascii_case(wanted))
}

/// `arduino:avr` or a board of it, in two parts.
fn halves(id: &str) -> Result<(&str, &str), Error> {
    let mut parts = id.split(':');
    match (parts.next(), parts.next()) {
        (Some(package), Some(architecture)) => Ok((plain(package)?, plain(architecture)?)),
        _ => Err(Error::Other(format!("{id} does not name boards."))),
    }
}

/// How well a tool made for `host` runs here: 0 is best, `None` is not at all.
fn suits(host: &str, os: &str, processor: &str) -> Option<u8> {
    // Not a program at all, but files.
    if host == "all" {
        return Some(9);
    }
    let (first, rest) = host.split_once('-').unwrap_or((host, ""));
    let x86 = matches!(first, "i386" | "i486" | "i586" | "i686");
    let x64 = matches!(first, "x86_64" | "amd64");
    let arm = matches!(first, "aarch64" | "arm64");
    let ours = match os {
        "windows" => rest.contains("mingw32") || rest.contains("cygwin"),
        "macos" => rest.contains("apple-darwin"),
        _ => rest.contains("linux"),
    };
    if !ours {
        return None;
    }
    match (os, processor) {
        // Windows and macOS also run programs for older processors.
        ("windows" | "macos", "aarch64") => match () {
            () if arm => Some(0),
            () if x64 => Some(1),
            () if x86 => Some(2),
            () => None,
        },
        ("windows" | "macos", _) => match () {
            () if x64 => Some(0),
            () if x86 => Some(1),
            () => None,
        },
        (_, "aarch64") => arm.then_some(0),
        (_, "arm") => (first.starts_with("arm") && rest.contains("gnueabihf")).then_some(0),
        (_, "x86") => x86.then_some(0),
        (_, other) => (first == other || (x64 && other == "x86_64")).then_some(0),
    }
}

/// The download of a tool for this computer.
fn flavour(tool: &Value) -> Option<&Value> {
    use std::env::consts::{ARCH, OS};
    let all = array(tool, "systems").iter();
    all.filter_map(|s| Some((suits(text(s, "host"), OS, ARCH)?, s)))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, s)| s)
}

/// The packages of all lists, each with the address of its list.
struct Lists(Vec<(String, Value)>);

impl Lists {
    fn tool(&self, need: &Value) -> Option<&Value> {
        let all = self.0.iter().filter(|(_, p)| text(p, "name") == text(need, "packager"));
        all.flat_map(|(_, p)| array(p, "tools"))
            .find(|t| text(t, "name") == text(need, "name") && text(t, "version") == text(need, "version"))
    }

    /// All versions of a platform, newest first: the address of the list, the package and the platform.
    fn versions(&self, package: &str, architecture: &str) -> Vec<(&str, &Value, &Value)> {
        let mut all: Vec<_> = self
            .0
            .iter()
            .filter(|(_, p)| text(p, "name") == package)
            .flat_map(|(url, p)| array(p, "platforms").iter().map(move |x| (url.as_str(), p, x)))
            .filter(|(_, _, x)| text(x, "architecture") == architecture)
            .collect();
        all.sort_by(|a, b| compare(text(b.2, "version"), text(a.2, "version")));
        all
    }

    fn runs_here(&self, platform: &Value) -> bool {
        array(platform, "toolsDependencies")
            .iter()
            .all(|n| self.tool(n).is_none_or(|t| flavour(t).is_some()))
    }
}

impl Store {
    pub fn new(config: Config) -> Store {
        let mut store = Store {
            agent: fetch::agent(&config.proxy),
            at: config.folders,
            downloads: config.downloads,
            lists: Vec::new(),
            shelf: Arc::default(),
        };
        for list in &config.lists {
            store.add_list(list);
        }
        store
    }

    /// Where everything is that is installed for all sketches.
    pub fn folders(&self) -> &Folders {
        &self.at
    }

    /// Whether the lists of boards and libraries were ever downloaded.
    pub fn has_lists(&self) -> bool {
        ["package_index.json", "library_index.json"]
            .iter()
            .all(|f| self.at.data.join(f).is_file())
    }

    /// Adds the address of a board list.
    pub fn add_list(&mut self, url: &str) {
        if url != BOARDS && !self.lists.iter().any(|u| u == url) {
            self.lists.push(url.into());
        }
    }

    // Boards

    /// The installed platforms, each in its newest version.
    pub fn platforms(&self) -> Vec<Platform> {
        let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut ids: Vec<(String, String)> = Vec::new();
        for package in folders(&self.at.data.join("packages")) {
            for architecture in folders(&package.join("hardware")) {
                ids.push((name(&package), name(&architecture)));
            }
        }
        for package in folders(&self.at.user.join("hardware")) {
            for architecture in folders(&package) {
                if architecture.join("boards.txt").is_file() {
                    ids.push((name(&package), name(&architecture)));
                }
            }
        }
        ids.sort();
        ids.dedup();
        ids.iter().filter_map(|(p, a)| self.at.platform(p, a)).collect()
    }

    /// Every board of every installed platform: its FQBN and name.
    pub fn boards(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for platform in self.platforms() {
            for (key, value) in platform.boards().iter() {
                if let Some(id) = key
                    .strip_suffix(".name")
                    .filter(|id| !id.contains('.') && *id != "menu")
                    && platform.boards().get(&format!("{id}.hide")).is_none()
                {
                    found.push((format!("{}:{id}", platform.id()), value.to_string()));
                }
            }
        }
        found
    }

    /// The menus of a board. `fqbn` may carry choices already, which are then marked.
    pub fn details(&self, fqbn: &str) -> Result<Details, Error> {
        let board = Board::load(&self.at, fqbn)?;
        let mut parts = fqbn.splitn(4, ':').skip(2);
        let (id, chosen) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        let all = board.platform.boards();
        let own = all.below(id);
        let mut options: Vec<BoardOption> = Vec::new();
        for (key, _) in own.iter() {
            let mut parts = key.split('.');
            let (Some("menu"), Some(menu), Some(value)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let Some(label) = own.get(&format!("menu.{menu}.{value}")) else {
                continue;
            };
            let wanted = chosen
                .split(',')
                .filter_map(|c| c.split_once('='))
                .find(|(m, _)| *m == menu);
            let option = match options.iter_mut().position(|o| o.id == menu) {
                Some(n) => &mut options[n],
                None => {
                    let label = all.text(&format!("menu.{menu}")).to_string();
                    options.push(BoardOption {
                        id: menu.into(),
                        label,
                        values: Vec::new(),
                    });
                    options.last_mut().expect("just added")
                }
            };
            if !option.values.iter().any(|(v, _, _)| v == value) {
                let on = wanted.map_or(option.values.is_empty(), |(_, v)| v == value);
                option.values.push((value.into(), label.into(), on));
            }
        }
        // Menus stand in the order of their titles in boards.txt.
        let order: Vec<&str> = all.iter().filter_map(|(k, _)| k.strip_prefix("menu.")).collect();
        options.sort_by_key(|o| order.iter().position(|m| *m == o.id));

        let mut programmers: BTreeMap<String, String> = BTreeMap::new();
        for platform in [&board.core, &board.platform] {
            let text = fs::read(platform.path.join("programmers.txt")).unwrap_or_default();
            for (key, value) in Map::parse(&String::from_utf8_lossy(&text)).iter() {
                if let Some(id) = key.strip_suffix(".name").filter(|id| !id.contains('.')) {
                    programmers.insert(id.into(), value.into());
                }
            }
        }
        Ok(Details {
            name: own.text("name").into(),
            options,
            programmers: programmers.into_iter().collect(),
            properties: board.properties,
        })
    }

    fn lists(&self) -> Lists {
        let mut found = Vec::new();
        for url in std::iter::once(BOARDS).chain(self.lists.iter().map(String::as_str)) {
            let Some(json) = list_file(url).and_then(|f| fs::read(self.at.data.join(f)).ok()) else {
                continue;
            };
            // One broken list must not hide the others.
            let json: Value = serde_json::from_slice(&json).unwrap_or_default();
            found.extend(array(&json, "packages").iter().map(|p| (url.to_string(), p.clone())));
        }
        Lists(found)
    }

    pub fn search_platforms(&self, words: &str) -> Vec<Package> {
        let lists = self.lists();
        let mut ids: Vec<(&str, &str)> = Vec::new();
        for (_, package) in &lists.0 {
            for platform in array(package, "platforms") {
                let id = (text(package, "name"), text(platform, "architecture"));
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let words = words.to_lowercase();
        let mut found: Vec<Package> = ids
            .into_iter()
            .filter_map(|(name, architecture)| {
                let all = lists.versions(name, architecture);
                let (_, package, latest) = *all.first()?;
                let id = format!("{name}:{architecture}");
                let boards = array(latest, "boards")
                    .iter()
                    .map(|b| text(b, "name"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let about = [
                    &id,
                    text(latest, "name"),
                    text(package, "maintainer"),
                    text(package, "websiteURL"),
                    &boards,
                ]
                .join("\n")
                .to_lowercase();
                if !words.split_whitespace().all(|w| about.contains(w)) {
                    return None;
                }
                Some(Package {
                    name: text(latest, "name").into(),
                    author: text(package, "maintainer").into(),
                    about: boards,
                    website: text(package, "websiteURL").into(),
                    installed: self
                        .at
                        .platform(name, architecture)
                        .map(|p| p.version)
                        .unwrap_or_default(),
                    versions: all.iter().map(|(_, _, p)| text(p, "version").into()).collect(),
                    fits: lists.runs_here(latest),
                    size: remote(latest).size,
                    id,
                })
            })
            .collect();
        found.sort_by_key(|p| (p.installed.is_empty(), p.name.to_lowercase()));
        found.truncate(MOST);
        found
    }

    // Libraries

    fn shelf(&self) -> Result<Shelf, Error> {
        let path = self.at.data.join("library_index.json");
        let time = fs::metadata(&path)
            .and_then(|m| m.modified())
            .map_err(|_| Error::Other("The list of libraries was not downloaded yet.".into()))?;
        let mut kept = self.shelf.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((old, shelf)) = &*kept
            && *old == time
        {
            return Ok(shelf.clone());
        }
        #[derive(Deserialize)]
        struct Index {
            libraries: Vec<Line>,
        }
        let index: Index = serde_json::from_slice(&fs::read(&path)?)
            .map_err(|e| Error::Other(format!("The list of libraries is damaged: {e}")))?;
        let mut all: BTreeMap<String, Vec<Line>> = BTreeMap::new();
        for line in index.libraries {
            all.entry(line.name.clone()).or_default().push(line);
        }
        let shelf: Shelf = Arc::new(counted(
            all.into_iter()
                .filter_map(|(n, lines)| Some((n, listed(lines)?)))
                .collect(),
        ));
        *kept = Some((time, shelf.clone()));
        Ok(shelf)
    }

    pub fn search_libraries(&self, words: &str, fqbn: &str) -> Result<Vec<Package>, Error> {
        let shelf = self.shelf()?;
        let mine: HashMap<String, String> = self.own().into_iter().map(|l| (l.name, l.version)).collect();
        let words = words.trim().to_lowercase();
        let mut found: Vec<&Listed> = shelf
            .values()
            .filter(|l| words.split_whitespace().all(|w| l.words.contains(w)))
            .collect();
        // Whoever types "servo" wants Servo first, not every library that mentions one.
        found.sort_by_cached_key(|l| {
            let name = l.name.to_lowercase();
            (
                name != words,
                !name.starts_with(&words),
                !name.contains(&words),
                !fits(&l.architectures, fqbn),
                name,
            )
        });
        found.truncate(MOST);
        Ok(found.into_iter().map(|l| l.package(&mine, fqbn)).collect())
    }

    /// Looks for libraries that have these headers.
    pub fn find_headers(&self, headers: &[String], fqbn: &str) -> Result<Vec<Sought>, Error> {
        let shelf = self.shelf()?;
        let mine: HashMap<String, String> = self.own().into_iter().map(|l| (l.name, l.version)).collect();
        let (package, architecture) = halves(fqbn)?;
        let others: Vec<(String, Vec<Library>)> = self
            .platforms()
            .into_iter()
            .filter(|p| p.package != package || p.architecture != architecture)
            .map(|p| (p.name(), Library::all(&p.path.join("libraries"), Place::Platform)))
            .collect();
        let wanted = headers.iter().map(|header| {
            let (found, sure) = providers(&shelf, header, fqbn);
            let best = found.first().filter(|l| sure && fits(&l.architectures, fqbn));
            let good = best.is_some_and(|l| found.len() == 1 || l.needed > 2 || bare(&l.name) == stem(header));
            let of = OF_CHIPS
                .iter()
                .find(|(start, chip, _)| header.starts_with(start) && *chip != architecture);
            let boards: Vec<String> = match of {
                Some((_, _, name)) => vec![(*name).to_string()],
                None if good => Vec::new(),
                None => others
                    .iter()
                    .filter(|(_, libraries)| libraries.iter().any(|l| l.headers.contains(header)))
                    .map(|(name, _)| name.clone())
                    .collect(),
            };
            Sought {
                header: header.clone(),
                libraries: found.into_iter().take(8).map(|l| l.package(&mine, fqbn)).collect(),
                sure,
                clear: good && boards.is_empty(),
                boards,
            }
        });
        Ok(wanted.collect())
    }

    /// The user's own libraries.
    fn own(&self) -> Vec<Library> {
        self.at.libraries()
    }

    /// Libraries the user has installed, with a newer version if there is one.
    pub fn libraries(&self, fqbn: &str) -> Vec<Package> {
        let shelf = self.shelf().ok();
        let mut all: Vec<Package> = self
            .own()
            .into_iter()
            .map(|l| {
                let newest = shelf
                    .as_ref()
                    .and_then(|s| Some(s.get(&l.name)?.releases[0].version.clone()));
                Package {
                    id: l.name.clone(),
                    fits: fits(&l.architectures, fqbn),
                    versions: newest.into_iter().filter(|v| compare(v, &l.version).is_gt()).collect(),
                    author: l.author,
                    about: l.about,
                    website: l.website,
                    installed: l.version,
                    name: l.name,
                    size: 0,
                }
            })
            .collect();
        all.sort_by_key(|p| p.name.to_lowercase());
        all
    }

    /// Every installed library: the user's, and those of the board's package, or of every package without a board.
    fn installed(&self, fqbn: &str) -> Vec<Library> {
        let mut all = self.own();
        let board = Board::load(&self.at, fqbn);
        let platforms = match &board {
            Ok(b) if b.core.path != b.platform.path => vec![b.platform.clone(), b.core.clone()],
            Ok(b) => vec![b.platform.clone()],
            Err(_) => self.platforms(),
        };
        all.extend(
            platforms
                .iter()
                .flat_map(|p| Library::all(&p.path.join("libraries"), Place::Platform)),
        );
        all
    }

    /// Example sketches of installed libraries, those of the board's own libraries included.
    pub fn examples(&self, fqbn: &str) -> Vec<Example> {
        let mut all = Vec::new();
        for library in self.installed(fqbn) {
            let mut look = vec![library.path.join("examples")];
            while let Some(folder) = look.pop() {
                let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if ["ino", "pde"]
                    .iter()
                    .any(|e| folder.join(format!("{name}.{e}")).is_file())
                {
                    all.push(Example {
                        library: library.name.clone(),
                        name,
                        path: folder,
                    });
                } else {
                    look.extend(folders(&folder));
                }
            }
        }
        all.sort_by_key(|e| (e.library.to_lowercase(), e.name.to_lowercase(), e.path.clone()));
        all
    }

    /// The name and folder of every installed library.
    pub fn library_folders(&self) -> Vec<(String, PathBuf)> {
        self.installed("").into_iter().map(|l| (l.name, l.path)).collect()
    }

    /// What installing a library would bring along, itself included. An empty version means the newest.
    pub fn dependencies(&self, name: &str, version: &str) -> Result<Vec<Dependency>, Error> {
        let shelf = self.shelf()?;
        let mine: HashMap<String, String> = self.own().into_iter().map(|l| (l.name, l.version)).collect();
        let picked = solve(&shelf, name, version)?;
        Ok(picked
            .into_iter()
            .map(|(name, release)| Dependency {
                installed: mine.get(&name).cloned().unwrap_or_default(),
                needed: release.version.clone(),
                name,
            })
            .collect())
    }

    // Changing what is installed

    /// Downloads the lists of boards and libraries. A list that cannot be reached does not stop the others: their
    /// names are returned.
    pub fn update(&self, on_step: &mut dyn FnMut(Step)) -> Result<Vec<String>, Error> {
        let mut problems = Vec::new();
        for url in [BOARDS, LIBRARIES]
            .into_iter()
            .chain(self.lists.iter().map(String::as_str))
        {
            on_step(Step {
                label: "Updating the lists of boards and libraries".into(),
                done: 0,
                total: 0,
            });
            if let Err(e) = self.update_one(url) {
                if url == BOARDS || url == LIBRARIES {
                    return Err(e);
                }
                problems.push(e.to_string());
            }
        }
        Ok(problems)
    }

    fn update_one(&self, url: &str) -> Result<(), Error> {
        let name = list_file(url).ok_or_else(|| Error::Other(format!("{url} is not the address of a list.")))?;
        let bytes = fetch::text(&self.agent, url)?;
        let mut files = Vec::new();
        if url.ends_with(".tar.bz2") {
            let mut inside = fetch::members(&bytes)?;
            let mut take = |name: &str| {
                inside
                    .iter()
                    .position(|(n, _)| n == name)
                    .map(|i| inside.swap_remove(i).1)
            };
            let (list, signature) = (take(&name), take(&format!("{name}.sig")));
            let (Some(list), Some(signature)) = (list, signature) else {
                return Err(Error::Other(format!("{url} does not hold a signed list.")));
            };
            if !fetch::signed(&list, &signature) {
                return Err(Error::Other(format!(
                    "{url} is not signed by Arduino. The old list stays."
                )));
            }
            files.push((name.clone(), list));
            files.push((format!("{name}.sig"), signature));
        } else {
            let json: Value =
                serde_json::from_slice(&bytes).map_err(|e| Error::Other(format!("{url} is not a list: {e}")))?;
            if !json["packages"].is_array() {
                return Err(Error::Other(format!("{url} is not a list of boards.")));
            }
            files.push((name, bytes));
        }
        fs::create_dir_all(&self.at.data)?;
        for (name, bytes) in files {
            // Whole or not at all: other programs read these files too.
            let new = self.at.data.join(format!("{name}.{}.new", std::process::id()));
            fs::write(&new, bytes)?;
            rename(&new, &self.at.data.join(name))?;
        }
        Ok(())
    }

    /// Installs board support and its tools; `id` is a platform such as `arduino:avr`. An empty version means the
    /// newest. Older versions go afterwards.
    pub fn install_platform(&self, id: &str, version: &str, on_step: &mut dyn FnMut(Step)) -> Result<(), Error> {
        let _alone = alone(&self.at.data)?;
        let (package, architecture) = halves(id)?;
        let hardware = self
            .at
            .data
            .join("packages")
            .join(package)
            .join("hardware")
            .join(architecture);
        let old = self.used(&hardware);
        let to = self.place_platform(&self.at.data, id, version, on_step)?;
        for other in folders(&hardware).into_iter().filter(|f| *f != to) {
            fs::remove_dir_all(other)?;
        }
        self.sweep(old)
    }

    /// Puts a platform and its tools into `data`, and returns its folder.
    fn place_platform(
        &self,
        data: &Path,
        id: &str,
        version: &str,
        on_step: &mut dyn FnMut(Step),
    ) -> Result<PathBuf, Error> {
        let (package, architecture) = halves(id)?;
        let lists = self.lists();
        let all = lists.versions(package, architecture);
        let (list, owner, platform) = *all
            .iter()
            .find(|(_, _, p)| {
                if version.is_empty() {
                    lists.runs_here(p)
                } else {
                    text(p, "version") == version
                }
            })
            .ok_or_else(|| match version {
                "" => Error::Other(format!(
                    "No list has boards called {package}:{architecture} for this computer."
                )),
                _ => Error::Other(format!("No list has version {version} of {package}:{architecture}.")),
            })?;
        let mut tools = Vec::new();
        for need in array(platform, "toolsDependencies") {
            let (name, version) = (text(need, "name"), text(need, "version"));
            let to = tool_in(data, need)?;
            if to.is_dir() {
                continue;
            }
            let tool = lists
                .tool(need)
                .ok_or_else(|| Error::Other(format!("No list has the tool {name} {version}.")))?;
            let system = flavour(tool)
                .ok_or_else(|| Error::Other(format!("The tool {name} {version} does not exist for this computer.")))?;
            tools.push((format!("{name} {version}"), remote(system), to));
        }
        let version = plain(text(platform, "version"))?;
        let hardware = data.join("packages").join(package).join("hardware").join(architecture);
        let to = hardware.join(version);

        // Everything is fetched and checked before anything changes.
        let staging = self.downloads.join("packages");
        let tmp = data.join("tmp");
        let mut ready = Vec::new();
        for (label, remote, to) in tools {
            ready.push((fetch::file(&self.agent, &remote, &staging, &label, on_step)?, label, to));
        }
        let label = format!("{} {version}", text(platform, "name"));
        let archive = fetch::file(&self.agent, &remote(platform), &staging, &label, on_step)?;
        for (archive, label, to) in ready {
            on_step(Step {
                label: format!("Installing {label}"),
                done: 0,
                total: 0,
            });
            fetch::unpack(&archive, &to, &tmp)?;
            finish(&to);
        }
        on_step(Step {
            label: format!("Installing {label}"),
            done: 0,
            total: 0,
        });
        let new = tmp.join(format!("platform-{}", std::process::id()));
        let _ = fs::remove_dir_all(&new);
        fetch::unpack(&archive, &new, &tmp)?;
        fs::write(new.join("installed.json"), record(list, owner, platform))?;
        if to.is_dir() {
            fs::remove_dir_all(&to)?;
        }
        fs::create_dir_all(&hardware)?;
        rename(&new, &to)?;
        finish(&to);
        Ok(to)
    }

    pub fn remove_platform(&self, id: &str) -> Result<(), Error> {
        let _alone = alone(&self.at.data)?;
        let (package, architecture) = halves(id)?;
        let folder = self
            .at
            .data
            .join("packages")
            .join(package)
            .join("hardware")
            .join(architecture);
        if !folder.is_dir() {
            return Err(Error::MissingPlatform(format!("{package}:{architecture}")));
        }
        let tools = self.used(&folder);
        fs::remove_dir_all(&folder)?;
        self.sweep(tools)
    }

    /// The tools that the installed versions of a platform use.
    fn used(&self, hardware: &Path) -> HashSet<PathBuf> {
        let platforms = folders(hardware).into_iter().map(|f| f.join("installed.json"));
        let records = platforms.filter_map(|f| serde_json::from_slice::<Value>(&fs::read(f).ok()?).ok());
        records
            .flat_map(|r| array(&r["packages"][0]["platforms"][0], "toolsDependencies").to_vec())
            .filter_map(|need| tool_in(&self.at.data, &need).ok())
            .collect()
    }

    /// Deletes those of these tools that no installed platform uses any more.
    fn sweep(&self, tools: HashSet<PathBuf>) -> Result<(), Error> {
        let packages = folders(&self.at.data.join("packages"));
        let all = packages.iter().flat_map(|p| folders(&p.join("hardware")));
        let used: HashSet<PathBuf> = all.flat_map(|h| self.used(&h)).collect();
        for tool in tools.difference(&used).filter(|t| t.is_dir()) {
            fs::remove_dir_all(tool)?;
            // Only goes when no other version is in it.
            if let Some(name) = tool.parent() {
                let _ = fs::remove_dir(name);
            }
        }
        Ok(())
    }

    /// Installs a library and what it depends on. An empty version means the newest.
    pub fn install_library(&self, name: &str, version: &str, on_step: &mut dyn FnMut(Step)) -> Result<(), Error> {
        let _alone = alone(&self.at.data)?;
        let shelf = self.shelf()?;
        let mine = self.own();
        let staging = self.downloads.join("libraries");
        let mut ready = Vec::new();
        for (name, release) in solve(&shelf, name, version)? {
            if mine.iter().any(|l| l.name == name && l.version == release.version) {
                continue;
            }
            let label = format!("{name} {}", release.version);
            ready.push((
                fetch::file(&self.agent, &release.remote, &staging, &label, on_step)?,
                name,
            ));
        }
        for (archive, name) in ready {
            on_step(Step {
                label: format!("Installing {name}"),
                done: 0,
                total: 0,
            });
            self.put_library(&archive, &name)?;
        }
        Ok(())
    }

    /// Unpacks a library to where it belongs, in place of an older version.
    fn put_library(&self, archive: &Path, name: &str) -> Result<(), Error> {
        let tmp = self.at.data.join("tmp");
        let new = tmp.join(format!("library-{}", std::process::id()));
        let _ = fs::remove_dir_all(&new);
        fetch::unpack(archive, &new, &tmp)?;
        let result = self.replace_library(&new, name);
        let _ = fs::remove_dir_all(&new);
        result
    }

    /// Moves the folder `new` to the user's libraries. An older version is deleted only when the new one is there.
    fn replace_library(&self, new: &Path, name: &str) -> Result<(), Error> {
        let libraries = self.at.user.join("libraries");
        fs::create_dir_all(&libraries)?;
        let to = libraries.join(plain(&folder_name(name))?);
        let mut old: Vec<PathBuf> = self
            .own()
            .into_iter()
            .filter(|l| l.name == name)
            .map(|l| l.path)
            .collect();
        if to.exists() && !old.contains(&to) {
            old.push(to.clone());
        }
        for path in &old {
            guard(path)?;
        }
        let mut aside = Vec::new();
        for (n, path) in old.iter().enumerate() {
            let away = self.at.data.join("tmp").join(format!("old-{}-{n}", std::process::id()));
            move_folder(path, &away)?;
            aside.push((away, path));
        }
        if let Err(e) = move_folder(new, &to) {
            for (away, path) in aside {
                let _ = move_folder(&away, path);
            }
            return Err(e.into());
        }
        for (away, _) in aside {
            let _ = fs::remove_dir_all(away);
        }
        Ok(())
    }

    /// The folders of a project's exact versions. Fetches those that `cache` does not hold yet; after that this works
    /// without internet.
    pub fn pinned(
        &self,
        sketch: &Path,
        name: &str,
        cache: &Path,
        on_step: &mut dyn FnMut(Step),
    ) -> Result<Folders, Error> {
        let _alone = alone(&cache.join("pinned"))?;
        let profile = Profile::named(sketch, name)?;
        let data = cache.join("pinned");
        let mut pins = Pins::default();
        for wanted in &profile.platforms {
            let (package, architecture) = halves(&wanted.name)?;
            let folder = if wanted.version.is_empty() {
                // Any version will do, so the installed one does.
                let installed = self.at.platform(package, architecture);
                installed
                    .ok_or_else(|| Error::MissingPlatform(wanted.name.clone()))?
                    .path
            } else {
                self.pinned_platform(&data, wanted, on_step)?
            };
            pins.platforms.push((package.into(), architecture.into(), folder));
        }
        for wanted in &profile.libraries {
            let folder = if wanted.version.is_empty() {
                std::path::absolute(sketch)?.join(&wanted.from)
            } else {
                self.pinned_library(&data, wanted, on_step)?
            };
            if Library::load(&folder, Place::User).is_none() {
                return Err(Error::Other(format!("There is no library in {}.", folder.display())));
            }
            pins.libraries.push(folder);
        }
        Ok(Folders {
            pins: Some(pins),
            ..self.at.clone()
        })
    }

    fn pinned_platform(&self, data: &Path, wanted: &Wanted, on_step: &mut dyn FnMut(Step)) -> Result<PathBuf, Error> {
        let (package, architecture) = halves(&wanted.name)?;
        let version = plain(&wanted.version)?;
        let folder = data
            .join("packages")
            .join(package)
            .join("hardware")
            .join(architecture)
            .join(version);
        if folder.is_dir() {
            return Ok(folder);
        }
        let mut store = self.clone();
        if !wanted.from.is_empty() {
            store.add_list(&wanted.from);
        }
        let known = |s: &Store| {
            s.lists()
                .versions(package, architecture)
                .iter()
                .any(|(_, _, p)| text(p, "version") == version)
        };
        if !known(&store) {
            store.update_one(if wanted.from.is_empty() { BOARDS } else { &wanted.from })?;
        }
        store.place_platform(data, &wanted.name, version, on_step)
    }

    fn pinned_library(&self, data: &Path, wanted: &Wanted, on_step: &mut dyn FnMut(Step)) -> Result<PathBuf, Error> {
        let to = data
            .join("libraries")
            .join(folder_name(&wanted.name))
            .join(plain(&wanted.version)?);
        // The folder is named as when it is installed, because that decides between libraries with the same header.
        let to = to.join(folder_name(&wanted.name));
        if to.is_dir() {
            return Ok(to);
        }
        let find = || -> Option<Remote> {
            let shelf = self.shelf().ok()?;
            let releases = &shelf.get(&wanted.name)?.releases;
            Some(releases.iter().find(|r| r.version == wanted.version)?.remote.clone())
        };
        let mut remote = find();
        if remote.is_none() {
            self.update_one(LIBRARIES)?;
            remote = find();
        }
        let label = format!("{} {}", wanted.name, wanted.version);
        let remote = remote.ok_or_else(|| Error::Other(format!("The library {label} is not in the list.")))?;
        let archive = fetch::file(&self.agent, &remote, &self.downloads.join("libraries"), &label, on_step)?;
        fetch::unpack(&archive, &to, &data.join("tmp"))?;
        Ok(to)
    }

    pub fn remove_library(&self, name: &str) -> Result<(), Error> {
        let _alone = alone(&self.at.data)?;
        let found: Vec<Library> = self.own().into_iter().filter(|l| l.name == name).collect();
        if found.is_empty() {
            return Err(Error::Other(format!("The library {name} is not installed.")));
        }
        for library in found {
            guard(&library.path)?;
            fs::remove_dir_all(library.path)?;
        }
        Ok(())
    }

    /// Installs a library from a `.zip` file or a Git address. Nobody has looked at such a library; the app asks the
    /// user before it calls this.
    pub fn install_from(&self, source: &str) -> Result<(), Error> {
        let _alone = alone(&self.at.data)?;
        let tmp = self.at.data.join("tmp");
        fs::create_dir_all(&tmp)?;
        let new = tmp.join(format!("from-{}", std::process::id()));
        let _ = fs::remove_dir_all(&new);
        let result = if source.contains("://") || source.starts_with("git@") {
            clone(&self.agent, source, &new).map(|()| repository(source))
        } else {
            let name = Path::new(source)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            fetch::unpack(Path::new(source), &new, &tmp).map(|()| name)
        };
        let result = result.and_then(|name| {
            let library = Library::load(&new, Place::User)
                .ok_or_else(|| Error::Other("There is no Arduino library in it.".into()))?;
            // Without a name of its own, the library was named after our temporary folder.
            let name = if Some(library.name.as_str()) == new.file_name().and_then(|n| n.to_str()) {
                name
            } else {
                library.name
            };
            self.replace_library(&new, &name)
        });
        let _ = fs::remove_dir_all(&new);
        result
    }
}

/// Two of our programs may install something, but not at once: they could share a tool. Lasts as long as the file.
fn alone(data: &Path) -> Result<fs::File, Error> {
    fs::create_dir_all(data.join("tmp"))?;
    let lock = fs::File::create(data.join("tmp/benchide.lock"))?;
    lock.lock()?;
    Ok(lock)
}

/// The folder of a tool.
fn tool_in(data: &Path, need: &Value) -> Result<PathBuf, Error> {
    let mut path = data.join("packages").join(plain(text(need, "packager"))?).join("tools");
    path.extend([plain(text(need, "name"))?, plain(text(need, "version"))?]);
    Ok(path)
}

/// A library's name as a folder.
fn folder_name(name: &str) -> String {
    let fine = |c: char| c.is_ascii_alphanumeric() || "-._".contains(c);
    name.chars().map(|c| if fine(c) { c } else { '_' }).collect()
}

/// The name of the file that a list is kept in.
fn list_file(url: &str) -> Option<String> {
    let name = url.split(['?', '#']).next()?.rsplit('/').next()?;
    let name = name
        .strip_suffix(".tar.bz2")
        .map_or_else(|| name.to_string(), |n| format!("{n}.json"));
    (plain(&name).is_ok() && name.ends_with(".json")).then_some(name)
}

impl Listed {
    /// `mine` are the installed libraries with their versions.
    fn package(&self, mine: &HashMap<String, String>, fqbn: &str) -> Package {
        Package {
            id: self.name.clone(),
            name: self.name.clone(),
            author: self.author.clone(),
            about: self.about.clone(),
            website: self.website.clone(),
            installed: mine.get(&self.name).cloned().unwrap_or_default(),
            versions: self.releases.iter().map(|r| r.version.clone()).collect(),
            fits: fits(&self.architectures, fqbn),
            size: self.releases[0].remote.size,
        }
    }
}

/// Adds up how many libraries need each one.
fn counted(mut all: BTreeMap<String, Listed>) -> BTreeMap<String, Listed> {
    let needs: Vec<String> = all
        .values()
        .flat_map(|l| l.releases[0].needs.iter().map(|n| n.name.clone()))
        .collect();
    for name in needs {
        if let Some(library) = all.get_mut(&name) {
            library.needed += 1;
        }
    }
    all
}

/// A name without anything that people write differently.
fn bare(name: &str) -> String {
    let letters = name.chars().filter(char::is_ascii_alphanumeric);
    letters.map(|c| c.to_ascii_lowercase()).collect()
}

fn stem(header: &str) -> String {
    bare(
        Path::new(header)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default(),
    )
}

/// The libraries for a header, the best first, and whether they are known to have it.
fn providers<'a>(shelf: &'a BTreeMap<String, Listed>, header: &str, fqbn: &str) -> (Vec<&'a Listed>, bool) {
    let stem = stem(header);
    let mut found: Vec<&Listed> = shelf
        .values()
        .filter(|l| l.headers.iter().any(|h| h.eq_ignore_ascii_case(header)))
        .collect();
    let sure = !found.is_empty();
    if !sure && stem.len() > 3 {
        found.extend(shelf.values().filter(|l| bare(&l.name).contains(&stem)));
    }
    found.sort_by_cached_key(|l| {
        let named = bare(&l.name) == stem;
        // Something that nobody uses must not come first only because it claims to run on every board.
        let trusted = named || l.needed > 0;
        (
            !trusted,
            !fits(&l.architectures, fqbn),
            Reverse(l.needed),
            !named,
            l.name.to_lowercase(),
        )
    });
    (found, sure)
}

/// All versions of one library as one.
fn listed(mut lines: Vec<Line>) -> Option<Listed> {
    lines.sort_by(|a, b| compare(&b.version, &a.version));
    let first = lines.first()?;
    let parts = [
        &first.name,
        &first.author,
        &first.maintainer,
        &first.sentence,
        &first.paragraph,
        &first.category,
        &first.architectures.join(" "),
        &first.types.join(" "),
        &first.includes.join(" "),
    ];
    Some(Listed {
        words: parts.map(|p| p.to_lowercase()).join("\n"),
        name: first.name.clone(),
        author: first.author.clone(),
        about: first.sentence.clone(),
        website: first.website.clone(),
        architectures: first.architectures.clone(),
        headers: {
            let known = HEADERS.get(first.name.as_str()).copied().unwrap_or_default();
            let listed = first.includes.iter().map(|h| h.trim());
            listed.chain(known.split_whitespace()).map(String::from).collect()
        },
        needed: 0,
        releases: lines
            .into_iter()
            .map(|l| Release {
                version: l.version,
                remote: Remote {
                    url: l.url,
                    file: l.file,
                    checksum: l.checksum,
                    size: l.size,
                },
                needs: l.dependencies,
            })
            .collect(),
    })
}

/// Chooses a version of a library and of everything it needs, the newest that fit together. In order of their names.
fn solve<'a>(shelf: &'a Shelf, name: &str, version: &str) -> Result<BTreeMap<String, &'a Release>, Error> {
    struct Search<'a> {
        shelf: &'a Shelf,
        picked: BTreeMap<String, &'a Release>,
        /// Some wishes cannot be met, and finding that out could take forever.
        left: u32,
        problem: String,
    }
    impl<'a> Search<'a> {
        fn all(&mut self, needs: &[Need]) -> bool {
            let Some((need, rest)) = needs.split_first() else {
                return true;
            };
            if let Some(have) = self.picked.get(&need.name) {
                return version::meets(&have.version, &need.version).unwrap_or(true) && self.all(rest);
            }
            let Some(library) = self.shelf.get(&need.name) else {
                self.problem = format!("It needs {}, which is not in the list of libraries.", need.name);
                return false;
            };
            for release in &library.releases {
                if !version::meets(&release.version, &need.version).unwrap_or(true) {
                    continue;
                }
                if self.left == 0 {
                    return false;
                }
                self.left -= 1;
                let before = self.picked.clone();
                self.picked.insert(need.name.clone(), release);
                let more: Vec<Need> = release.needs.iter().chain(rest).cloned().collect();
                if self.all(&more) {
                    return true;
                }
                self.picked = before;
            }
            if self.problem.is_empty() {
                self.problem = format!("No version of {} fits: {} is needed.", need.name, need.version);
            }
            false
        }
    }
    let library = shelf
        .get(name)
        .ok_or_else(|| Error::Other(format!("There is no library {name} in the list.")))?;
    let release = match version {
        "" => library.releases.first(),
        _ => library.releases.iter().find(|r| r.version == version),
    };
    let release = release.ok_or_else(|| Error::Other(format!("The library {name} has no version {version}.")))?;
    let mut search = Search {
        shelf,
        picked: BTreeMap::from([(name.into(), release)]),
        left: 20_000,
        problem: String::new(),
    };
    if search.all(&release.needs) {
        Ok(search.picked)
    } else {
        Err(Error::Other(format!("{name} cannot be installed. {}", search.problem)))
    }
}

/// What the Arduino IDE writes beside a platform: its part of the list.
fn record(list: &str, package: &Value, platform: &Value) -> String {
    let mut owner = package.clone();
    if let Some(owner) = owner.as_object_mut() {
        owner.insert("platforms".into(), json!([platform]));
        owner.insert("url".into(), json!(list));
        if let Some(site) = owner.remove("websiteURL") {
            owner.insert("websiteUrl".into(), site);
        }
    }
    let trusted = list == BOARDS;
    serde_json::to_string_pretty(&json!({ "packages": [owner], "IsTrusted": trusted, "version": 2 }))
        .unwrap_or_default()
}

/// Some packages bring a script that finishes the installation, such as for USB drivers. It comes from the checked
/// archive. If it fails, only its own work is absent.
fn finish(folder: &Path) {
    let name = if cfg!(windows) {
        "post_install.bat"
    } else {
        "post_install.sh"
    };
    let script = folder.join(name);
    if script.is_file() {
        let mut command = Command::new(&script);
        command
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let _ = command.status();
    }
}

/// A folder under version control is somebody's work, not a download.
fn guard(path: &Path) -> Result<(), Error> {
    for name in [".git", ".svn", ".hg", ".development"] {
        if path.join(name).exists() {
            return Err(Error::Other(format!(
                "{} looks like your own work, because it has a {name}. It was not touched.",
                path.display()
            )));
        }
    }
    Ok(())
}

/// The libraries may be on another disk than our temporary folder.
fn move_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let copied = copy_folder(from, to);
    if copied.is_err() {
        let _ = fs::remove_dir_all(to);
        return copied;
    }
    fs::remove_dir_all(from)
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)?.flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The name of a repository: the last part of its address.
fn repository(url: &str) -> String {
    let url = url.split('#').next().unwrap_or_default().trim_end_matches('/');
    let name = url.rsplit(['/', ':']).next().unwrap_or_default();
    name.strip_suffix(".git").unwrap_or(name).into()
}

/// Gets a repository's files. `#name` at the end of the address chooses a branch or tag.
fn clone(agent: &ureq::Agent, source: &str, to: &Path) -> Result<(), Error> {
    let (url, branch) = source.split_once('#').map_or((source, None), |(u, b)| (u, Some(b)));
    if url.starts_with('-') || branch.is_some_and(|b| b.starts_with('-')) {
        return Err(Error::Other(format!("{source} is not a Git address.")));
    }
    let mut git = Command::new("git");
    git.args(["clone", "--depth", "1", "--recurse-submodules", "--shallow-submodules"]);
    if let Some(branch) = branch {
        git.args(["--branch", branch]);
    }
    git.arg("--")
        .arg(url)
        .arg(to)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut git, 0x0800_0000); // CREATE_NO_WINDOW
    match git.output() {
        Ok(done) if done.status.success() => {
            // A download, not somebody's work: it may be replaced later.
            let _ = fs::remove_dir_all(to.join(".git"));
            Ok(())
        }
        Ok(done) => {
            let text = String::from_utf8_lossy(&done.stderr).trim().to_string();
            Err(Error::Other(format!("Git could not get {url}: {text}")))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => zipped(agent, url, branch, to),
        Err(e) => Err(e.into()),
    }
}

/// Without Git installed: GitHub also gives a repository's files as a zip.
fn zipped(agent: &ureq::Agent, url: &str, branch: Option<&str>, to: &Path) -> Result<(), Error> {
    let path = url
        .strip_prefix("https://github.com/")
        .map(|p| p.trim_end_matches('/').trim_end_matches(".git"));
    let Some(path) = path else {
        return Err(Error::Other(
            "This address needs Git, which is not installed. Download the library as a zip instead.".into(),
        ));
    };
    let bytes = fetch::text(
        agent,
        &format!("https://github.com/{path}/archive/{}.zip", branch.unwrap_or("HEAD")),
    )?;
    let work = to.with_extension("work");
    fs::create_dir_all(&work)?;
    let archive = work.join("library.zip");
    let result = fs::write(&archive, bytes)
        .map_err(Error::from)
        .and_then(|()| fetch::unpack(&archive, to, &work));
    let _ = fs::remove_dir_all(work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(lines: &str) -> Shelf {
        let mut all: BTreeMap<String, Vec<Line>> = BTreeMap::new();
        for line in lines.lines() {
            let mut words = line.split_whitespace();
            let (name, version) = (words.next().unwrap(), words.next().unwrap());
            let needs: Vec<Value> = words
                .map(|w| {
                    let (name, version) = w.split_once(':').unwrap_or((w, ""));
                    json!({ "name": name, "version": version })
                })
                .collect();
            let line =
                json!({ "name": name, "version": version, "url": "", "archiveFileName": "", "dependencies": needs });
            all.entry(name.into())
                .or_default()
                .push(serde_json::from_value(line).unwrap());
        }
        Arc::new(all.into_iter().filter_map(|(n, l)| Some((n, listed(l)?))).collect())
    }

    fn picked(shelf: &Shelf, name: &str, version: &str) -> Result<String, String> {
        let found = solve(shelf, name, version).map_err(|e| e.to_string())?;
        Ok(found
            .iter()
            .map(|(n, r)| format!("{n} {}", r.version))
            .collect::<Vec<_>>()
            .join(", "))
    }

    #[test]
    fn dependencies_fit_together() {
        let shelf = shelf(
            "a 1.0.0 b c\na 0.9.0 b\nb 2.0.0 d:>=2.0.0\nb 1.0.0 d\nc 1.0.0 d:<2.0.0\nd 1.5.0\nd 2.1.0\n\
             loop1 1.0.0 loop2\nloop2 1.0.0 loop1\nbad 1.0.0 gone\nodd 1.0.0 d:=9.9.9",
        );
        // The newest b cannot be used with c.
        assert_eq!(picked(&shelf, "a", "").unwrap(), "a 1.0.0, b 1.0.0, c 1.0.0, d 1.5.0");
        assert_eq!(picked(&shelf, "a", "0.9.0").unwrap(), "a 0.9.0, b 2.0.0, d 2.1.0");
        assert_eq!(picked(&shelf, "loop1", "").unwrap(), "loop1 1.0.0, loop2 1.0.0");
        assert!(picked(&shelf, "bad", "").unwrap_err().contains("gone"));
        assert!(picked(&shelf, "odd", "").unwrap_err().contains("=9.9.9"));
        assert!(picked(&shelf, "a", "7.0.0").is_err() && picked(&shelf, "none", "").is_err());
    }

    #[test]
    fn tools_are_chosen_for_the_computer() {
        assert_eq!(suits("i686-mingw32", "windows", "x86_64"), Some(1));
        assert_eq!(suits("x86_64-mingw32", "windows", "x86_64"), Some(0));
        assert_eq!(suits("arm64-mingw32", "windows", "x86_64"), None);
        assert_eq!(suits("x86_64-mingw32", "windows", "aarch64"), Some(1));
        assert_eq!(suits("x86_64-pc-linux-gnu", "linux", "x86_64"), Some(0));
        assert_eq!(suits("i686-pc-linux-gnu", "linux", "x86_64"), None);
        assert_eq!(suits("aarch64-linux-gnu", "linux", "aarch64"), Some(0));
        assert_eq!(suits("arm-linux-gnueabihf", "linux", "arm"), Some(0));
        assert_eq!(suits("x86_64-apple-darwin", "macos", "aarch64"), Some(1));
        assert_eq!(suits("x86_64-apple-darwin", "windows", "x86_64"), None);
        assert_eq!(suits("all", "windows", "x86_64"), Some(9));
    }

    #[test]
    fn a_library_fits_by_architecture() {
        assert!(fits(&["*".into()], "esp32:esp32:esp32"));
        assert!(fits(&["avr".into(), "ESP32".into()], "esp32:esp32:esp32"));
        assert!(!fits(&["avr".into()], "esp32:esp32:esp32"));
    }

    #[test]
    fn addresses_give_names() {
        assert_eq!(list_file(BOARDS).unwrap(), "package_index.json");
        assert_eq!(
            list_file("https://a.b/c/package_x_index.json?v=1").unwrap(),
            "package_x_index.json"
        );
        assert!(list_file("https://a.b/c/").is_none() && list_file("https://a.b/x.zip").is_none());
        for url in [
            "https://github.com/me/Lib.git",
            "https://github.com/me/Lib#v1",
            "git@github.com:me/Lib.git",
            "https://a.b/Lib/",
        ] {
            assert_eq!(repository(url), "Lib", "{url}");
        }
    }

    #[test]
    fn libraries_are_replaced_whole_and_own_work_is_kept() {
        let root = std::env::temp_dir().join(format!("bench-store-{}", std::process::id()));
        let store = Store::new(Config {
            folders: Folders {
                data: root.join("data"),
                user: root.join("user"),
                pins: None,
            },
            downloads: root.join("data/staging"),
            lists: Vec::new(),
            proxy: String::new(),
        });
        fs::create_dir_all(root.join("data/tmp")).unwrap();
        let make = |version: &str| {
            let new = root.join("data/tmp/new");
            fs::create_dir_all(&new).unwrap();
            fs::write(
                new.join("library.properties"),
                format!("name=My Lib\nversion={version}\n"),
            )
            .unwrap();
            fs::write(new.join(format!("v{version}.h")), "").unwrap();
            new
        };
        store.replace_library(&make("1.0.0"), "My Lib").unwrap();
        store.replace_library(&make("2.0.0"), "My Lib").unwrap();
        let folder = root.join("user/libraries/My_Lib");
        assert!(folder.join("v2.0.0.h").exists() && !folder.join("v1.0.0.h").exists());
        assert_eq!(store.libraries("")[0].installed, "2.0.0");

        fs::create_dir(folder.join(".git")).unwrap();
        assert!(store.replace_library(&make("3.0.0"), "My Lib").is_err());
        assert!(store.remove_library("My Lib").is_err());
        assert!(folder.join("v2.0.0.h").exists());
        fs::remove_dir(folder.join(".git")).unwrap();
        store.remove_library("My Lib").unwrap();
        assert!(!folder.exists() && store.remove_library("My Lib").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    /// `git` is part of every computer that we are built on.
    #[test]
    fn libraries_come_from_zips_and_git() {
        let root = std::env::temp_dir().join(format!("bench-from-{}", std::process::id()));
        let store = Store::new(Config {
            folders: Folders {
                data: root.join("data"),
                user: root.join("user"),
                pins: None,
            },
            downloads: root.join("data/staging"),
            lists: Vec::new(),
            proxy: String::new(),
        });
        fs::create_dir_all(root.join("lib/src")).unwrap();
        fs::write(root.join("lib/library.properties"), "name=Zip Lib\nversion=1.0.0\n").unwrap();
        fs::write(root.join("lib/src/ZipLib.h"), "").unwrap();

        // Everything in one folder, as GitHub makes them.
        let archive = root.join("Lib-main.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for name in ["library.properties", "src/ZipLib.h"] {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(format!("Lib-main/{name}"), options).unwrap();
            std::io::Write::write_all(&mut zip, &fs::read(root.join("lib").join(name)).unwrap()).unwrap();
        }
        zip.finish().unwrap();
        store.install_from(&archive.to_string_lossy()).unwrap();
        let folder = root.join("user/libraries/Zip_Lib");
        assert!(folder.join("src/ZipLib.h").is_file());

        let git = |words: &[&str]| {
            let mut git = Command::new("git");
            git.args([
                "-c",
                "user.name=a",
                "-c",
                "user.email=a@b",
                "-c",
                "commit.gpgsign=false",
            ]);
            assert!(
                git.args(words)
                    .current_dir(root.join("lib"))
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        };
        fs::write(root.join("lib/library.properties"), "name=Zip Lib\nversion=2.0.0\n").unwrap();
        git(&["init"]);
        git(&["add", "."]);
        git(&["commit", "-m", "x"]);
        git(&["tag", "v2"]);
        let address = format!("file://{}/lib", root.display());
        store.install_from(&format!("{address}#v2")).unwrap();
        assert_eq!(store.libraries("")[0].installed, "2.0.0");
        assert!(!folder.join(".git").exists());

        assert!(store.install_from(&format!("{address}#none")).is_err());
        assert!(store.install_from("--upload-pack=x://y").is_err());
        fs::write(root.join("empty.zip"), "no zip").unwrap();
        assert!(store.install_from(&root.join("empty.zip").to_string_lossy()).is_err());
        assert_eq!(store.libraries("")[0].installed, "2.0.0");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn libraries_are_found_by_their_headers() {
        let line = |name: &str, architectures: &str, headers: &[&str], needs: &[&str]| {
            let line = json!({
                "name": name, "version": "1.0.0", "url": "", "archiveFileName": "", "architectures": [architectures],
                "providesIncludes": headers, "dependencies": needs.iter().map(|n| json!({ "name": n })).collect::<Vec<_>>(),
            });
            (
                name.to_string(),
                listed(vec![serde_json::from_value(line).unwrap()]).unwrap(),
            )
        };
        let shelf = counted(BTreeMap::from([
            line("A copy", "*", &["Servo.h"], &[]),
            line("Servo", "avr", &["Servo.h"], &[]),
            line("Arm", "*", &["Arm.h"], &["Servo"]),
            // From our own table.
            line("DHT sensor library", "*", &[], &[]),
            line("Big-Display Driver", "*", &["other.h"], &[]),
        ]));
        let names = |header: &str, fqbn: &str| {
            let (found, sure) = providers(&shelf, header, fqbn);
            (found.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), sure)
        };
        assert_eq!(names("Servo.h", "a:avr:uno"), (vec!["Servo", "A copy"], true));
        assert_eq!(names("servo.h", "a:esp32:x"), (vec!["Servo", "A copy"], true));
        assert_eq!(names("DHT.h", "a:avr:uno"), (vec!["DHT sensor library"], true));
        assert_eq!(names("BigDisplay.h", "a:avr:uno"), (vec!["Big-Display Driver"], false));
        assert_eq!(names("no.h", "a:avr:uno"), (vec![], false));
    }
}
