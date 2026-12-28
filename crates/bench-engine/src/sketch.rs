//! Turns a sketch folder into C++ files that the compiler understands.

use std::collections::HashMap;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::prototypes::Insertion;

/// Files that belong to a sketch and are not `.ino`. What is not code never reaches the compiler.
const CODE: [&str; 13] = [
    "c", "cpp", "cc", "cxx", "S", "h", "hh", "hpp", "hxx", "tpp", "ipp", "inl", "inc",
];
const COMPILED: [&str; 5] = ["c", "cpp", "cc", "cxx", "S"];

pub(crate) fn extension(path: &Path) -> &str {
    path.extension().and_then(|e| e.to_str()).unwrap_or_default()
}

pub(crate) fn is_source(path: &Path) -> bool {
    COMPILED.contains(&extension(path))
}

/// The files in a folder in order of their names, with those of an inner folder in the place of that folder.
pub(crate) fn sources(folder: &Path, recursive: bool) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
        .collect();
    entries.sort();
    let mut found = Vec::new();
    for entry in entries {
        if entry.is_file() {
            found.push(entry);
        } else if recursive {
            found.extend(sources(&entry, true));
        }
    }
    found
}

/// A `.ino` file's place in the merged file.
#[derive(Debug, Clone)]
struct Part {
    path: String,
    lines: Vec<String>,
}

#[derive(Debug)]
pub struct Sketch {
    pub folder: PathBuf,
    /// The name of the main file, such as `radar.ino`.
    pub main: String,
    parts: Vec<Part>,
    /// The other files, relative to the folder, with their text.
    others: Vec<(PathBuf, Vec<u8>)>,
    /// Whether it includes `Arduino.h` itself.
    included: bool,
}

impl Sketch {
    /// Reads a sketch. `unsaved` replaces files on disk, by path relative to the folder.
    pub fn read(folder: &Path, unsaved: &HashMap<String, String>) -> Result<Sketch, Error> {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let failed = |path: &Path, e: io::Error| Error::Other(format!("{} could not be read: {e}", path.display()));
        let mut files = sources(folder, false);
        files.extend(sources_below_src(folder));
        let text = |path: &Path| -> Result<Vec<u8>, Error> {
            let relative = path
                .strip_prefix(folder)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            match unsaved.get(&relative) {
                Some(text) => Ok(text.clone().into_bytes()),
                None => fs::read(path).map_err(|e| failed(path, e)),
            }
        };
        let is_ino = |p: &Path| p.parent() == Some(folder) && ["ino", "pde"].contains(&extension(p));
        let main = ["ino", "pde"]
            .iter()
            .map(|e| folder.join(format!("{name}.{e}")))
            .find(|p| p.is_file())
            .ok_or_else(|| Error::Other(format!("This folder has no {name}.ino, so it is not a sketch.")))?;
        let mut tabs: Vec<&PathBuf> = files.iter().filter(|p| is_ino(p) && **p != main).collect();
        tabs.sort_by_key(|p| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase());
        let mut parts = Vec::new();
        for path in std::iter::once(&main).chain(tabs) {
            let text = String::from_utf8_lossy(&text(path)?).into_owned();
            parts.push(Part {
                path: path.to_string_lossy().into_owned(),
                lines: text.trim_start_matches('\u{feff}').lines().map(String::from).collect(),
            });
        }
        let mut others = Vec::new();
        for path in files.iter().filter(|p| CODE.contains(&extension(p))) {
            let relative = path.strip_prefix(folder).unwrap_or(path).to_path_buf();
            others.push((relative, text(path)?));
        }
        let arduino = |line: &String| {
            let line = line.trim_start().strip_prefix('#').map(str::trim_start);
            let file = line.and_then(|l| l.strip_prefix("include")).map(str::trim_start);
            file.is_some_and(|f| f.starts_with("<Arduino.h>") || f.starts_with("\"Arduino.h\""))
        };
        Ok(Sketch {
            folder: folder.to_path_buf(),
            main: main.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            included: parts.iter().flat_map(|p| &p.lines).any(arduino),
            parts,
            others,
        })
    }

    /// The `.ino` files, by full path.
    pub fn tabs(&self) -> Vec<&str> {
        self.parts.iter().map(|p| p.path.as_str()).collect()
    }

    /// The other files, relative to the folder.
    pub fn others(&self) -> impl Iterator<Item = &Path> {
        self.others.iter().map(|(path, _)| path.as_path())
    }

    /// All `.ino` files as one C++ file. Messages about it name the original files and lines.
    pub fn merged(&self, insertions: &[Insertion]) -> String {
        self.lined(insertions).0
    }

    /// The merged file, and for each of its lines the number of the tab and the line there, both from 0.
    pub fn lined(&self, insertions: &[Insertion]) -> (String, Vec<Option<(usize, usize)>>) {
        let mut out = String::new();
        let mut places = Vec::new();
        if !self.included {
            out.push_str("#include <Arduino.h>\n");
            places.push(None);
        }
        // Writing to a String cannot fail.
        for (tab, part) in self.parts.iter().enumerate() {
            let name = quoted(&part.path);
            let _ = writeln!(out, "#line 1 {name}");
            places.push(None);
            for (index, line) in part.lines.iter().enumerate() {
                let number = index + 1;
                let mut any = false;
                for i in insertions.iter().filter(|i| i.file == part.path && i.line == number) {
                    let _ = writeln!(out, "#line {} {}\n{}", i.from.1, quoted(&i.from.0), i.text);
                    places.extend(i.text.split('\n').map(|_| None).chain([None]));
                    any = true;
                }
                if any {
                    let _ = writeln!(out, "#line {number} {name}");
                    places.push(None);
                }
                out.push_str(line);
                out.push('\n');
                places.push(Some((tab, index)));
            }
        }
        (out, places)
    }

    /// Writes the other files to `to`, where the merged file goes, and returns the ones to compile. With `named`,
    /// messages about them name the originals.
    pub fn copy(&self, to: &Path, named: bool) -> Result<Vec<PathBuf>, Error> {
        let mut compiled = Vec::new();
        for (relative, text) in &self.others {
            let path = to.join(relative);
            let mut out = Vec::new();
            if named {
                let original = self.folder.join(relative);
                out = format!("#line 1 {}\n", quoted(&original.to_string_lossy())).into_bytes();
            }
            out.extend(text);
            write(&path, &out)?;
            if is_source(&path) {
                compiled.push(path);
            }
        }
        // A file that was renamed or deleted must not stay in the build.
        for path in sources(to, false).into_iter().chain(sources_below_src(to)) {
            let relative = path.strip_prefix(to).unwrap_or(&path);
            if CODE.contains(&extension(&path))
                && !relative.starts_with(format!("{}.cpp", self.main))
                && !self.others.iter().any(|(r, _)| r == relative)
            {
                fs::remove_file(&path)?;
            }
        }
        Ok(compiled)
    }

    /// Everything in the sketch that can change which libraries it needs: preprocessor lines, without comments.
    pub fn directives(&self) -> String {
        let mut out = String::new();
        for part in &self.parts {
            directives(&part.lines.join("\n"), &mut out);
        }
        for (path, text) in &self.others {
            let _ = writeln!(out, "{}", path.display());
            directives(&String::from_utf8_lossy(text), &mut out);
        }
        out
    }
}

fn sources_below_src(folder: &Path) -> Vec<PathBuf> {
    sources(&folder.join("src"), true)
}

fn directives(text: &str, out: &mut String) {
    // Long lines may be continued with a backslash.
    let text = text.replace("\\\r\n", "").replace("\\\n", "");
    let (mut plain, mut chars) = (String::with_capacity(text.len()), text.chars().peekable());
    let mut quote = None;
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(_), '\\') => {
                plain.push(c);
                plain.extend(chars.next());
                continue;
            }
            // A string cannot go on over the end of a line. Without this, an apostrophe in `#error don't` would hide the rest.
            (Some(q), _) if c == q || c == '\n' => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '/') if chars.peek() == Some(&'/') => {
                while chars.next_if(|c| *c != '\n').is_some() {}
                continue;
            }
            (None, '/') if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                plain.push(' ');
                continue;
            }
            _ => {}
        }
        plain.push(c);
    }
    for line in plain.lines().map(str::trim).filter(|l| l.starts_with('#')) {
        out.push_str(line);
        out.push('\n');
    }
    // A raw string can hide or fake a directive, so its text counts whole.
    if plain.contains("R\"") {
        out.push_str(&plain);
    }
}

fn quoted(path: &str) -> String {
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Writes a file only when its text changed, so that its time tells when that was.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> String {
        let mut out = String::new();
        directives(text, &mut out);
        out
    }

    #[test]
    fn only_preprocessor_lines_decide_about_libraries() {
        assert_eq!(
            found("int a; // #x\n  #include <A.h> // note\n/* #include <B.h>\n*/ int b;"),
            "#include <A.h>\n"
        );
        assert_eq!(found("#define A \\\n 1\n"), "#define A  1\n");
        assert_eq!(
            found("#error don't\n#include <C.h>\nchar *s = \"/*\";\n#if 1\n"),
            "#error don't\n#include <C.h>\n#if 1\n"
        );
        assert_ne!(found("s = R\"(\n#if 1\n)\";"), found("#if 1\n"));
    }

    #[test]
    fn a_sketch_becomes_one_file() {
        let folder = std::env::temp_dir().join(format!("bench-sketch-{}/a", std::process::id()));
        let build = folder.join("../build");
        fs::create_dir_all(folder.join("src/in")).unwrap();
        for (name, text) in [
            ("a.ino", "old"),
            ("c.ino", "int c;"),
            ("B.ino", "int b;\n"),
            ("d.cpp", "int d;"),
            ("src/in/e.c", ""),
            ("src/x.ino", "no"),
            ("n.txt", "no"),
        ] {
            fs::write(folder.join(name), text).unwrap();
        }
        let sketch = Sketch::read(&folder, &HashMap::from([("a.ino".into(), "int a;".into())])).unwrap();
        let merged = sketch
            .merged(&[])
            .replace("\\\\", "/")
            .replace(&folder.to_string_lossy().replace('\\', "/"), "");
        assert_eq!(
            merged.replace("//", "/"),
            "#include <Arduino.h>\n#line 1 \"/a.ino\"\nint a;\n#line 1 \"/B.ino\"\nint b;\n#line 1 \"/c.ino\"\nint c;\n"
        );
        assert_eq!(
            sketch.copy(&build, true).unwrap(),
            [build.join("d.cpp"), build.join("src/in/e.c")]
        );
        fs::remove_file(folder.join("d.cpp")).unwrap();
        Sketch::read(&folder, &HashMap::new())
            .unwrap()
            .copy(&build, true)
            .unwrap();
        assert!(!build.join("d.cpp").exists() && build.join("src/in/e.c").exists());
        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }
}
