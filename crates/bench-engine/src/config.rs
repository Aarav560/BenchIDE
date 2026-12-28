//! Reads the user's `arduino-cli.yaml` and a project's `sketch.yaml`.

use std::fs;
use std::path::{Path, PathBuf};

use yaml_rust2::{Yaml, YamlLoader};

use crate::{Error, Folders};

/// What applies to every sketch.
#[derive(Debug, Clone)]
pub struct Config {
    pub folders: Folders,
    /// Where downloads are kept.
    pub downloads: PathBuf,
    /// Addresses of board lists besides Arduino's own.
    pub lists: Vec<String>,
    /// Empty when there is none.
    pub proxy: String,
}

fn load(yaml: &str) -> Result<Yaml, Error> {
    let mut all = YamlLoader::load_from_str(yaml).map_err(|e| Error::Other(e.to_string()))?;
    Ok(if all.is_empty() { Yaml::Null } else { all.swap_remove(0) })
}

fn text(yaml: &Yaml) -> Option<String> {
    match yaml {
        Yaml::String(s) => Some(s.clone()),
        Yaml::Integer(n) => Some(n.to_string()),
        Yaml::Real(n) => Some(n.clone()),
        _ => None,
    }
    .filter(|s| !s.is_empty())
}

impl Config {
    /// The user's own settings, or those in `file`. The environment comes before both.
    pub fn find(file: Option<&Path>) -> Option<Config> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let usual = if cfg!(windows) {
            dirs::data_local_dir()?.join("Arduino15")
        } else if cfg!(target_os = "macos") {
            dirs::home_dir()?.join("Library/Arduino15")
        } else {
            dirs::home_dir()?.join(".arduino15")
        };
        // The system knows where this is: OneDrive likes to move it.
        let documents = if cfg!(any(windows, target_os = "macos")) {
            dirs::document_dir()?
        } else {
            dirs::home_dir()?
        };
        let data = var("ARDUINO_DIRECTORIES_DATA").map_or(usual, PathBuf::from);
        let file = match file {
            Some(file) => file.to_path_buf(),
            None => var("ARDUINO_CONFIG_FILE").map_or_else(|| data.join("arduino-cli.yaml"), PathBuf::from),
        };
        let yaml = fs::read_to_string(file).unwrap_or_default();
        Some(Config::read(&yaml, data, documents.join("Arduino"), &var))
    }

    fn read(yaml: &str, data: PathBuf, user: PathBuf, var: &dyn Fn(&str) -> Option<String>) -> Config {
        // A broken file must not keep anyone from working.
        let yaml = load(yaml).unwrap_or(Yaml::Null);
        let get = |section: &str, key: &str| {
            let name = format!("ARDUINO_{section}_{key}").to_uppercase();
            var(&name).or_else(|| text(&yaml[section][key]))
        };
        let data = get("directories", "data").map_or(data, PathBuf::from);
        let lists = var("ARDUINO_BOARD_MANAGER_ADDITIONAL_URLS").map_or_else(
            || {
                yaml["board_manager"]["additional_urls"]
                    .as_vec()
                    .into_iter()
                    .flatten()
                    .filter_map(text)
                    .collect()
            },
            |all| all.split_whitespace().map(String::from).collect(),
        );
        Config {
            downloads: get("directories", "downloads").map_or_else(|| data.join("staging"), PathBuf::from),
            folders: Folders {
                data,
                user: get("directories", "user").map_or(user, PathBuf::from),
                pins: None,
            },
            lists,
            proxy: get("network", "proxy").unwrap_or_default(),
        }
    }
}

/// The versions that a project is made for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub fqbn: String,
    pub platforms: Vec<Wanted>,
    pub libraries: Vec<Wanted>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    /// Empty for a platform means the installed one.
    pub version: String,
    /// The address of the platform's list, or the folder of a library.
    pub from: String,
}

/// `Name (1.2.3)`
fn versioned(text: &str) -> Wanted {
    let text = text.trim();
    let split = text.strip_suffix(')').and_then(|t| t.rsplit_once('('));
    let (name, version) = split.unwrap_or((text, ""));
    Wanted {
        name: name.trim().into(),
        version: version.trim().into(),
        from: String::new(),
    }
}

impl Profile {
    /// The default profile of a sketch, if it has one.
    pub fn of(sketch: &Path) -> Result<Option<Profile>, Error> {
        let Some(yaml) = file(sketch)? else { return Ok(None) };
        match text(&yaml["default_profile"]) {
            Some(name) => Profile::read(&yaml, &name).map(Some),
            None => Ok(None),
        }
    }

    pub fn named(sketch: &Path, name: &str) -> Result<Profile, Error> {
        let yaml = file(sketch)?.ok_or_else(|| Error::Other("This sketch has no sketch.yaml.".into()))?;
        Profile::read(&yaml, name)
    }

    fn read(yaml: &Yaml, name: &str) -> Result<Profile, Error> {
        let bad = |what: &str| Error::Other(format!("sketch.yaml: {what}"));
        let profile = &yaml["profiles"][name];
        if profile.as_hash().is_none() {
            return Err(bad(&format!("there is no profile {name}.")));
        }
        let entries = |key: &str| profile[key].as_vec().map(Vec::as_slice).unwrap_or_default();
        let platforms = entries("platforms").iter().map(|p| {
            let wanted = text(&p["platform"]).ok_or_else(|| bad("a platform has no name."))?;
            Ok(Wanted {
                from: text(&p["platform_index_url"]).unwrap_or_default(),
                ..versioned(&wanted)
            })
        });
        let libraries = entries("libraries").iter().map(|l| {
            if let Some(folder) = text(&l["dir"]) {
                return Ok(Wanted {
                    name: folder.clone(),
                    version: String::new(),
                    from: folder,
                });
            }
            let wanted = text(l).or_else(|| text(&l["dependency"])).map(|w| versioned(&w));
            wanted
                .filter(|w| !w.version.is_empty())
                .ok_or_else(|| bad("a library has no version."))
        });
        Ok(Profile {
            name: name.into(),
            fqbn: text(&profile["fqbn"]).ok_or_else(|| bad("the profile has no fqbn."))?,
            platforms: platforms.collect::<Result<_, Error>>()?,
            libraries: libraries.collect::<Result<_, Error>>()?,
        })
    }
}

fn file(sketch: &Path) -> Result<Option<Yaml>, Error> {
    for name in ["sketch.yaml", "sketch.yml"] {
        match fs::read_to_string(sketch.join(name)) {
            Ok(yaml) => return load(&yaml).map(Some).map_err(|e| Error::Other(format!("{name}: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_from_the_file_and_the_environment() {
        let yaml = "board_manager:\n  additional_urls: [https://a/x.json, 'https://b/y.json']\ndirectories:\n  data: \"C:\\\\x\"\n  user: '/my sketches'\nnetwork:\n  proxy: http://p:1\n";
        let config = Config::read(yaml, "a".into(), "b".into(), &|_| None);
        assert_eq!(config.folders.data, PathBuf::from("C:\\x"));
        assert_eq!(config.folders.user, PathBuf::from("/my sketches"));
        assert_eq!((config.lists.len(), config.proxy.as_str()), (2, "http://p:1"));

        let var = |name: &str| (name == "ARDUINO_DIRECTORIES_USER").then(|| "/other".to_string());
        assert_eq!(
            Config::read(yaml, "a".into(), "b".into(), &var).folders.user,
            PathBuf::from("/other")
        );
        for broken in ["", "directories: 3", "a: [", "- 1"] {
            let config = Config::read(broken, "a".into(), "b".into(), &|_| None);
            assert_eq!(
                (config.folders.data, config.folders.user),
                ("a".into(), "b".into()),
                "{broken}"
            );
        }
    }

    #[test]
    fn profiles_are_read() {
        let yaml = load(
            "profiles:\n  one:\n    notes: x\n    fqbn: a:b:c\n    platforms:\n      - platform: a:b (1.2.3)\n        platform_index_url: https://l/x.json\n      - platform: c:b\n    libraries:\n      - My Lib (extra) (1.0.0)\n      - dependency: Other (2.0.0)\n      - dir: ../mine\n  two: {}\ndefault_profile: one\n",
        )
        .unwrap();
        let one = Profile::read(&yaml, "one").unwrap();
        let wanted = |name: &str, version: &str, from: &str| Wanted {
            name: name.into(),
            version: version.into(),
            from: from.into(),
        };
        assert_eq!(one.fqbn, "a:b:c");
        assert_eq!(
            one.platforms,
            [wanted("a:b", "1.2.3", "https://l/x.json"), wanted("c:b", "", "")]
        );
        assert_eq!(
            one.libraries,
            [
                wanted("My Lib (extra)", "1.0.0", ""),
                wanted("Other", "2.0.0", ""),
                wanted("../mine", "", "../mine")
            ]
        );
        assert!(Profile::read(&yaml, "two").is_err() && Profile::read(&yaml, "three").is_err());
    }
}
