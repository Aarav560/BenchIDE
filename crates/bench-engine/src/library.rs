//! Finds the library behind an `#include`, by the rules in Arduino's sketch build process.

use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};

use crate::hardware::folders;
use crate::props::Map;

/// Where a library was found, from the least to the most preferred place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Core,
    Platform,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precompiled {
    No,
    /// Ready-made code next to sources that are compiled too.
    Mixed,
    /// Sources are only for chips without ready-made code.
    Full,
}

#[derive(Debug, Clone)]
pub struct Library {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub place: Place,
    /// The folder that goes on the include path.
    pub source: PathBuf,
    /// Whether folders inside `source` are compiled as well.
    pub recursive: bool,
    pub precompiled: Precompiled,
    pub ldflags: String,
    /// Link it as one archive.
    pub archive: bool,
    pub(crate) architectures: Vec<String>,
    pub(crate) author: String,
    pub(crate) about: String,
    pub(crate) website: String,
    pub(crate) headers: Vec<String>,
}

impl Library {
    pub fn load(path: &Path, place: Place) -> Option<Library> {
        let folder = path.file_name()?.to_string_lossy().into_owned();
        let properties = fs::read(path.join("library.properties"))
            .ok()
            .map(|t| Map::parse(&String::from_utf8_lossy(&t)));
        let recursive = properties.is_some() && path.join("src").is_dir();
        let source = if recursive {
            path.join("src")
        } else {
            path.to_path_buf()
        };
        let headers: Vec<String> = fs::read_dir(&source)
            .ok()?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| [".h", ".hpp", ".hh"].iter().any(|e| n.ends_with(e)))
            .collect();
        if properties.is_none() && headers.is_empty() {
            return None;
        }
        let properties = properties.unwrap_or_default();
        let name = properties.get("name").filter(|n| !n.is_empty()).unwrap_or(&folder);
        Some(Library {
            name: name.into(),
            version: properties.text("version").into(),
            path: path.to_path_buf(),
            place,
            source,
            recursive,
            precompiled: match properties.text("precompiled") {
                "true" => Precompiled::Mixed,
                "full" => Precompiled::Full,
                _ => Precompiled::No,
            },
            ldflags: properties.text("ldflags").into(),
            archive: properties.text("dot_a_linkage") == "true",
            architectures: properties
                .get("architectures")
                .unwrap_or("*")
                .split(',')
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty())
                .collect(),
            author: properties.text("author").into(),
            about: properties.text("sentence").into(),
            website: properties.text("url").into(),
            headers,
        })
    }

    /// Every library in a `libraries` folder.
    pub fn all(folder: &Path, place: Place) -> Vec<Library> {
        folders(folder).iter().filter_map(|f| Library::load(f, place)).collect()
    }

    pub fn folder(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn optimized(&self, architecture: &str) -> bool {
        self.architectures.iter().any(|a| a == architecture)
    }

    fn compatible(&self, architecture: &str) -> bool {
        self.architectures.is_empty() || self.optimized(architecture) || self.optimized("*")
    }
}

/// How well a library's or a folder's name fits a header, 6 being the same name.
fn likeness(name: &str, header: &str) -> u8 {
    let name = name.replace(' ', "_");
    match name.strip_prefix(header) {
        Some("") => 6,
        Some("-main") => 5,
        Some("-master") => 4,
        Some(_) => 3,
        None if name.ends_with(header) => 2,
        None if name.contains(header) => 1,
        None => 0,
    }
}

/// The library that provides `header`, for a chip of this architecture.
pub fn resolve<'a>(libraries: &'a [Library], header: &str, architecture: &str) -> Option<&'a Library> {
    let base = header.rsplit('/').next().unwrap_or(header);
    let base = base.rsplit_once('.').map_or(base, |(base, _)| base);
    let best = |candidates: &mut dyn Iterator<Item = &'a Library>| {
        candidates.max_by_key(|l| {
            let (name, folder) = (likeness(&l.name, base), likeness(&l.folder(), base));
            (
                l.compatible(architecture),
                name == 6 && folder == 6,
                name.max(folder),
                l.optimized(architecture),
                l.place,
                Reverse(l.folder().to_lowercase()),
            )
        })
    };
    best(&mut libraries.iter().filter(|l| l.headers.iter().any(|h| h == header)))
        // `#include <folder/file.h>`, where the folder is inside the library.
        .or_else(|| {
            let inside = |l: &&Library| header.contains('/') && l.source.join(header).is_file();
            best(&mut libraries.iter().filter(inside))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(folder: &str, name: &str, architectures: &str, place: Place) -> Library {
        Library {
            name: name.into(),
            version: String::new(),
            path: Path::new("/l").join(folder),
            place,
            source: Path::new("/l").join(folder),
            recursive: false,
            precompiled: Precompiled::No,
            ldflags: String::new(),
            archive: false,
            architectures: architectures.split(',').map(String::from).collect(),
            author: String::new(),
            about: String::new(),
            website: String::new(),
            headers: vec!["Servo.h".into()],
        }
    }

    #[test]
    fn the_rules_apply_in_order() {
        let pick = |libraries: &[Library]| resolve(libraries, "Servo.h", "avr").unwrap().folder();
        // Fits the chip, before the right name.
        assert_eq!(
            pick(&[
                library("Servo", "Servo", "sam", Place::User),
                library("Other", "Other", "*", Place::Core)
            ]),
            "Other"
        );
        // The right name, before being made for the chip.
        assert_eq!(
            pick(&[
                library("Servo", "Servo", "*", Place::Core),
                library("MyServo", "MyServo", "avr", Place::User)
            ]),
            "Servo"
        );
        // -main before -master before a longer name.
        assert_eq!(
            pick(&[
                library("Servo-master", "x", "*", Place::User),
                library("Servo-main", "x", "*", Place::User),
                library("Servo2", "x", "*", Place::User)
            ]),
            "Servo-main"
        );
        // Made for the chip, before the user's own copy; then the user's copy; then the alphabet.
        assert_eq!(
            pick(&[
                library("a", "a", "*", Place::User),
                library("b", "b", "avr", Place::Platform)
            ]),
            "b"
        );
        assert_eq!(
            pick(&[
                library("a", "a", "avr", Place::Platform),
                library("b", "b", "avr", Place::User)
            ]),
            "b"
        );
        assert_eq!(
            pick(&[library("b", "b", "*", Place::User), library("a", "a", "*", Place::User)]),
            "a"
        );
        assert!(resolve(&[library("a", "a", "*", Place::User)], "Other.h", "avr").is_none());
    }
}
