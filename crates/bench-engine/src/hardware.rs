//! Installed platforms, and everything that a board name such as `esp32:esp32:esp32:PSRAM=on` stands for.

use std::fs;
use std::path::{Path, PathBuf};

use crate::props::Map;
use crate::{Error, version};

/// Where Arduino's tools keep what is installed. We share these folders with the Arduino IDE.
#[derive(Debug, Clone)]
pub struct Folders {
    /// Platforms and their tools.
    pub data: PathBuf,
    /// The sketchbook, with the user's libraries.
    pub user: PathBuf,
}

impl Folders {
    /// The usual places, unless the user's `arduino-cli.yaml` or the environment names others.
    pub fn find() -> Option<Folders> {
        let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let data = var("ARDUINO_DIRECTORIES_DATA").or_else(|| {
            if cfg!(windows) {
                Some(dirs::data_local_dir()?.join("Arduino15"))
            } else if cfg!(target_os = "macos") {
                Some(dirs::home_dir()?.join("Library/Arduino15"))
            } else {
                Some(dirs::home_dir()?.join(".arduino15"))
            }
        })?;
        // The system knows where this is: OneDrive likes to move it.
        let documents = if cfg!(any(windows, target_os = "macos")) {
            dirs::document_dir()?
        } else {
            dirs::home_dir()?
        };
        let mut folders = Folders {
            data: data.clone(),
            user: documents.join("Arduino"),
        };
        if let Ok(text) = fs::read_to_string(data.join("arduino-cli.yaml")) {
            folders.configure(&text);
        }
        if let Some(user) = var("ARDUINO_DIRECTORIES_USER") {
            folders.user = user;
        }
        Some(folders)
    }

    /// Takes `directories.data` and `directories.user` from an `arduino-cli.yaml`.
    pub fn configure(&mut self, yaml: &str) {
        let mut inside = false;
        for line in yaml.lines() {
            if !line.starts_with([' ', '\t']) {
                inside = line.trim_end() == "directories:";
            } else if inside && let Some((key, value)) = line.split_once(':') {
                let value = value.trim();
                let plain = value.trim_matches(['"', '\'']);
                let value = if value.starts_with('"') {
                    plain.replace("\\\\", "\\")
                } else {
                    plain.to_string()
                };
                match key.trim() {
                    "data" if !value.is_empty() => self.data = value.into(),
                    "user" if !value.is_empty() => self.user = value.into(),
                    _ => {}
                }
            }
        }
    }

    pub fn platform(&self, package: &str, architecture: &str) -> Option<Platform> {
        let own = self.user.join("hardware").join(package).join(architecture);
        let path = if own.join("boards.txt").is_file() {
            own
        } else {
            let all = self
                .data
                .join("packages")
                .join(package)
                .join("hardware")
                .join(architecture);
            newest(&all)?
        };
        let read = |name: &str| {
            fs::read_to_string(path.join(name))
                .map(|t| Map::parse(&t))
                .unwrap_or_default()
        };
        let (mut properties, mut boards) = (read("platform.txt"), read("boards.txt"));
        properties.merge(&read("platform.local.txt"));
        boards.merge(&read("boards.local.txt"));
        let version = path.file_name().unwrap_or_default().to_string_lossy();
        Some(Platform {
            package: package.into(),
            architecture: architecture.into(),
            version: if path.starts_with(&self.data) {
                version.into_owned()
            } else {
                properties.text("version").into()
            },
            properties,
            boards,
            path,
        })
    }
}

/// The folder with the highest version in its name.
fn newest(folder: &Path) -> Option<PathBuf> {
    folders(folder).into_iter().max_by(|a, b| {
        let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        version::compare(&name(a), &name(b))
    })
}

/// The folders inside a folder, sorted, without hidden ones.
pub(crate) fn folders(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.') && p.is_dir())
        .collect();
    found.sort();
    found
}

#[derive(Debug, Clone)]
pub struct Platform {
    pub package: String,
    pub architecture: String,
    pub version: String,
    pub path: PathBuf,
    properties: Map,
    boards: Map,
}

impl Platform {
    pub fn id(&self) -> String {
        format!("{}:{}", self.package, self.architecture)
    }

    /// The address of the board list that it came from.
    pub fn list(&self) -> Option<String> {
        let json: serde_json::Value = serde_json::from_slice(&fs::read(self.path.join("installed.json")).ok()?).ok()?;
        json["packages"][0]["url"].as_str().map(String::from)
    }

    /// The exact tools this version was released with.
    fn tools(&self) -> Vec<(String, String, String)> {
        let read = || -> Option<Vec<(String, String, String)>> {
            let json: serde_json::Value =
                serde_json::from_slice(&fs::read(self.path.join("installed.json")).ok()?).ok()?;
            let platform = &json["packages"][0]["platforms"][0];
            let text = |v: &serde_json::Value| v.as_str().map(String::from);
            Some(
                platform["toolsDependencies"]
                    .as_array()?
                    .iter()
                    .filter_map(|t| Some((text(&t["packager"])?, text(&t["name"])?, text(&t["version"])?)))
                    .collect(),
            )
        };
        read().unwrap_or_default()
    }
}

/// A board with its options chosen, and the platforms it takes its parts from.
#[derive(Debug, Clone)]
pub struct Board {
    pub fqbn: String,
    pub platform: Platform,
    /// The platform that its core comes from: often the same one.
    pub core: Platform,
    pub properties: Map,
}

impl Board {
    pub fn load(folders_: &Folders, fqbn: &str) -> Result<Board, Error> {
        let mut parts = fqbn.splitn(4, ':');
        let (Some(package), Some(architecture), Some(id)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(Error::Other(format!("{fqbn} is not a board name.")));
        };
        let chosen = parts.next().unwrap_or_default();
        let missing = |package: &str| Error::MissingPlatform(format!("{package}:{architecture}"));
        let platform = folders_
            .platform(package, architecture)
            .ok_or_else(|| missing(package))?;
        let board = platform.boards.below(id);
        if board.get("name").is_none() {
            return Err(Error::Other(format!(
                "There is no board {id} in {package}:{architecture}."
            )));
        }
        let board = choose(&board, chosen)?;

        // A core or variant may belong to another package: `arduino:standard`.
        let refer = |key: &str| -> Result<(Platform, String), Error> {
            match board.text(key).split_once(':') {
                Some((other, name)) => {
                    let found = folders_.platform(other, architecture).ok_or_else(|| missing(other))?;
                    Ok((found, name.into()))
                }
                None => Ok((platform.clone(), board.text(key).into())),
            }
        };
        let (core, core_name) = refer("build.core")?;
        let (variant, variant_name) = refer("build.variant")?;

        let mut all = Map::default();
        tools(folders_, &[&core, &platform], &mut all);
        all.merge(&core.properties);
        if core.path != platform.path {
            all.merge(&platform.properties);
        }
        all.merge(&board);
        for key in ["upload.tool", "bootloader.tool", "program.tool", "debug.tool"] {
            for key in [key.to_string(), format!("{key}.default"), format!("{key}.serial")] {
                let Some((other, tool)) = all.get(&key).and_then(|v| v.split_once(':')) else {
                    continue;
                };
                let prefix = format!("tools.{tool}");
                if let Some(other) = folders_.platform(other, architecture) {
                    for (key, value) in other.properties.below(&prefix).iter() {
                        all.add(&format!("{prefix}.{key}"), value);
                    }
                }
            }
            if let Some(tool) = all.get(key).map(String::from) {
                all.add(&format!("{key}.default"), tool);
            }
        }
        let path = |p: &Path| p.to_string_lossy().into_owned();
        all.add("build.board", format!("{architecture}_{id}").to_uppercase());
        all.set("_id", id);
        all.set("build.arch", architecture.to_uppercase());
        all.set("build.fqbn", fqbn);
        all.set("build.core", core_name.as_str());
        all.set("build.core.path", path(&core.path.join("cores").join(&core_name)));
        all.set("build.core.platform.path", path(&core.path));
        all.set("build.board.platform.path", path(&platform.path));
        all.set("build.system.path", path(&core.path.join("system")));
        all.set("build.variant", variant_name.as_str());
        let variant_path = if variant_name.is_empty() {
            String::new()
        } else {
            path(&variant.path.join("variants").join(&variant_name))
        };
        all.set("build.variant.path", variant_path);
        all.set("runtime.platform.path", path(&platform.path));
        all.set(
            "runtime.hardware.path",
            path(platform.path.parent().unwrap_or(&platform.path)),
        );
        all.set("runtime.os", system());
        // The version of the Arduino IDE whose behaviour sketches can rely on.
        all.set("runtime.ide.version", "10607");
        all.set("ide_version", "10607");
        all.set("software", "ARDUINO");
        for global in [folders_.data.join("packages"), folders_.user.join("hardware")] {
            if let Ok(text) = fs::read_to_string(global.join("platform.txt")) {
                all.merge(&Map::parse(&text));
            }
        }
        Ok(Board {
            fqbn: fqbn.into(),
            platform,
            core,
            properties: all,
        })
    }
}

fn system() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macosx",
        _ => "linux",
    }
}

/// Copies the properties of the chosen option of every menu to the board itself. The first option is the default.
fn choose(board: &Map, chosen: &str) -> Result<Map, Error> {
    let mut wanted = Vec::new();
    for option in chosen.split(',').filter(|o| !o.is_empty()) {
        let (menu, value) = option
            .split_once('=')
            .ok_or_else(|| Error::Other(format!("{option} is not a board option.")))?;
        if board.get(&format!("menu.{menu}.{value}")).is_none() {
            return Err(Error::Other(format!("This board has no option {menu}={value}.")));
        }
        wanted.push((menu, value));
    }
    let mut out = Map::default();
    let mut options: Vec<(&str, &str)> = Vec::new();
    for (key, value) in board.iter() {
        let Some(rest) = key.strip_prefix("menu.") else {
            out.set(key, value);
            continue;
        };
        if let Some((menu, option)) = rest.split_once('.')
            && !option.contains('.')
            && !options.iter().any(|(m, _)| *m == menu)
        {
            let option = wanted.iter().find(|(m, _)| *m == menu).map_or(option, |(_, v)| v);
            options.push((menu, option));
        }
    }
    for (menu, option) in options {
        out.merge(&board.below(&format!("menu.{menu}.{option}")));
    }
    Ok(out)
}

/// `runtime.tools.NAME.path` for every installed tool. Of several versions, a platform gets the one it asks for.
fn tools(at: &Folders, platforms: &[&Platform], all: &mut Map) {
    let mut set = |path: &Path, name: &str, version: &str| {
        let path = path.to_string_lossy();
        all.set(&format!("runtime.tools.{name}.path"), path.as_ref());
        all.set(&format!("runtime.tools.{name}-{version}.path"), path);
    };
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for package in folders(&at.data.join("packages")) {
        for tool in folders(&package.join("tools")) {
            let mut versions = folders(&tool);
            versions.sort_by(|a, b| version::compare(&name(a), &name(b)));
            for path in versions {
                set(&path, &name(&tool), &name(&path));
            }
        }
    }
    for platform in platforms {
        for (package, tool, version) in platform.tools() {
            let path = at
                .data
                .join("packages")
                .join(package)
                .join("tools")
                .join(&tool)
                .join(&version);
            if path.is_dir() {
                set(&path, &tool, &version);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_replace_the_boards_own_values() {
        let board = Map::parse(
            "name=Nano\nbuild.mcu=none\nmenu.cpu.new=New\nmenu.cpu.new.build.mcu=a\nmenu.cpu.old=Old\nmenu.cpu.old.build.mcu=b\n",
        );
        assert_eq!(choose(&board, "").unwrap().get("build.mcu"), Some("a"));
        assert_eq!(choose(&board, "cpu=old").unwrap().get("build.mcu"), Some("b"));
        assert!(choose(&board, "cpu=other").is_err() && choose(&board, "cpu").is_err());
    }

    #[test]
    fn folders_come_from_the_users_configuration() {
        let mut folders = Folders {
            data: "a".into(),
            user: "b".into(),
        };
        folders.configure("board_manager:\n  data: no\ndirectories:\n  data: \"C:\\\\x\"\n  user: '/my sketches'\nother:\n  user: no\n");
        assert_eq!((folders.data, folders.user), ("C:\\x".into(), "/my sketches".into()));
    }
}
