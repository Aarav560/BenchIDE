//! Sketch folders on disk. An existing Arduino sketch opens as it is.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

const SOURCES: [&str; 9] = ["ino", "h", "hpp", "c", "cpp", "s", "S", "md", "txt"];
const MAX_FILE: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sketch {
    pub folder: PathBuf,
    pub name: String,
    /// The main file first, then the rest by name.
    pub files: Vec<SourceFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceFile {
    /// Relative to the folder, always with forward slashes.
    pub name: String,
    pub text: String,
}

/// Opens a sketch by its folder or by any `.ino` file in it.
pub fn open(path: &Path) -> Result<Sketch, String> {
    let folder = if path.is_dir() {
        path
    } else {
        path.parent().ok_or("That is not a sketch.")?
    };
    let name = folder
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("That folder has no usable name.")?
        .to_string();
    let main = format!("{name}.ino");
    if !folder.join(&main).is_file() {
        // The Arduino rule. Renaming someone's folder without asking would be worse than saying so.
        return Err(match path.extension() {
            Some(e) if e == "ino" => {
                format!(
                    "Arduino needs a sketch to be in a folder of the same name. Move it into a folder called “{}”.",
                    path.file_stem().unwrap_or_default().display()
                )
            }
            _ => format!("There is no {main} in this folder, so it is not a sketch."),
        });
    }
    let mut files = Vec::new();
    collect(folder, folder, 0, &mut files)?;
    files.sort_by(|a, b| (a.name != main, &a.name).cmp(&(b.name != main, &b.name)));
    Ok(Sketch {
        folder: folder.to_path_buf(),
        name,
        files,
    })
}

/// Reads the folder itself and everything under `src`, which is what Arduino compiles.
fn collect(root: &Path, folder: &Path, depth: usize, files: &mut Vec<SourceFile>) -> Result<(), String> {
    for entry in fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let name = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if path.is_dir() {
            if depth < 8 && (depth > 0 || name == "src") {
                collect(root, &path, depth + 1, files)?;
            }
            continue;
        }
        let known = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| SOURCES.contains(&e));
        if !known || fs::metadata(&path).is_ok_and(|m| m.len() > MAX_FILE) {
            continue;
        }
        // Guessing the encoding could damage the file on the next save.
        let text = fs::read_to_string(&path)
            .map_err(|_| format!("{name} is not UTF-8 text. Convert it, then open the sketch again."))?;
        files.push(SourceFile { name, text });
    }
    Ok(())
}

/// Saves one file of a sketch. The old text stays intact if the computer stops halfway.
pub fn save(folder: &Path, name: &str, text: &str) -> Result<(), String> {
    let path = inside(folder, name)?;
    let failed = |e: std::io::Error| format!("{name} was not saved: {e}");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(failed)?;
    }
    let temporary = path.with_extension("saving~");
    fs::write(&temporary, text).map_err(failed)?;
    fs::rename(&temporary, &path).map_err(failed)
}

/// Creates a sketch and refuses to touch one that exists.
pub fn create(parent: &Path, name: &str, text: &str) -> Result<Sketch, String> {
    let good = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if name.is_empty() || name.len() > 63 || !name.chars().all(good) || name.starts_with('-') {
        return Err("Use letters, digits, - and _ in the name.".into());
    }
    let folder = parent.join(name);
    if folder.exists() {
        return Err(format!("There is already something called {name} here."));
    }
    save(&folder, &format!("{name}.ino"), text)?;
    open(&folder)
}

/// Reads one source file, wherever it is.
pub fn read(path: &Path) -> Result<String, String> {
    let known = path
        .extension()
        .and_then(|e| e.to_str())
        .is_none_or(|e| SOURCES.contains(&e) || e == "tpp");
    if !known
        || fs::metadata(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .len()
            > MAX_FILE
    {
        return Err(format!("{} is not a source file.", path.display()));
    }
    fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Copies an example into `parent`, so that the original stays as it was. A copy made earlier is opened again.
pub fn copy(example: &Path, parent: &Path) -> Result<Sketch, String> {
    let sketch = open(example)?;
    let folder = parent.join(&sketch.name);
    if !folder.exists() {
        for file in &sketch.files {
            save(&folder, &file.name, &file.text)?;
        }
    }
    open(&folder)
}

/// Adds an empty file to a sketch.
pub fn add_file(folder: &Path, name: &str) -> Result<(), String> {
    let known = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SOURCES.contains(&e));
    if !known {
        return Err("Give the file an ending that Arduino knows, such as .h, .cpp or .ino.".into());
    }
    if inside(folder, name)?.exists() {
        return Err(format!("There is already a {name}."));
    }
    save(folder, name, "")
}

/// Gives a file of a sketch a folder next to that sketch, where it is a program of its own.
pub fn split(folder: &Path, name: &str) -> Result<Sketch, String> {
    let path = inside(folder, name)?;
    let main = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if path.extension().is_none_or(|e| e != "ino") || path.file_stem().is_some_and(|s| s == main) {
        return Err(format!("{name} cannot be a sketch of its own."));
    }
    let parent = folder.parent().ok_or("This sketch is in no folder.")?;
    let sketch = adopt(&path, parent)?;
    fs::remove_file(&path).map_err(|e| {
        format!(
            "{} was made, but {name} is still here as well: {e}",
            sketch.folder.display()
        )
    })?;
    Ok(sketch)
}

/// Makes a sketch in `parent` from a single `.ino` file, which stays as it is.
pub fn adopt(file: &Path, parent: &Path) -> Result<Sketch, String> {
    let text = read(file)?;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    create(parent, &stem.replace(' ', "_"), &text)
}

/// Copies a whole sketch to `to`, with everything in its folder. The main file gets the new name.
pub fn copy_to(folder: &Path, to: &Path) -> Result<Sketch, String> {
    let old = open(folder)?;
    let (parent, name) = (to.parent(), to.file_name().and_then(|n| n.to_str()));
    let (Some(parent), Some(name)) = (parent, name) else {
        return Err("Choose a folder for the copy.".into());
    };
    if to.starts_with(folder) {
        return Err("The copy cannot be inside the sketch itself.".into());
    }
    if inside(folder, &format!("{name}.ino"))?.exists() && name != old.name {
        return Err(format!(
            "The sketch already has a file called {name}.ino. Choose another name."
        ));
    }
    create(parent, name, &old.files[0].text)?;
    copy_rest(folder, to, &format!("{}.ino", old.name)).map_err(|e| format!("The copy is not complete: {e}"))?;
    open(to)
}

fn copy_rest(from: &Path, to: &Path, except: &str) -> std::io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (kind, name) = (entry.file_type()?, entry.file_name());
        // A link could lead anywhere, also back to this folder.
        if kind.is_dir() {
            fs::create_dir_all(to.join(&name))?;
            copy_rest(&entry.path(), &to.join(&name), "")?;
        } else if kind.is_file() && name != except {
            fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

fn inside(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let relative = Path::new(name);
    let plain = relative.components().all(|c| matches!(c, Component::Normal(_)));
    let known = relative
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SOURCES.contains(&e));
    if !plain || !known || name.is_empty() {
        return Err(format!("{name} is not a file name a sketch can have."));
    }
    Ok(folder.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_example_is_copied_once_and_files_can_be_added() {
        let root = std::env::temp_dir().join(format!("bench-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        create(&root.join("library"), "Sweep", "void loop() {}").unwrap();
        let mine = copy(&root.join("library/Sweep"), &root.join("mine")).unwrap();
        save(&mine.folder, "Sweep.ino", "changed").unwrap();
        assert_eq!(
            copy(&root.join("library/Sweep"), &root.join("mine")).unwrap().files[0].text,
            "changed"
        );
        assert_eq!(
            open(&root.join("library/Sweep")).unwrap().files[0].text,
            "void loop() {}"
        );
        add_file(&mine.folder, "motor.h").unwrap();
        assert!(add_file(&mine.folder, "motor.h").is_err());
        assert!(add_file(&mine.folder, "run.exe").is_err());
        assert!(add_file(&mine.folder, "../out.h").is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    fn temporary(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("bench-sketch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_file_becomes_its_own_sketch() {
        let root = temporary("split");
        let radar = create(&root, "radar", "main").unwrap().folder;
        for (name, text) in [("blink.ino", "blink"), ("a.h", "h"), ("taken.ino", "mine")] {
            save(&radar, name, text).unwrap();
        }
        let blink = split(&radar, "blink.ino").unwrap();
        assert_eq!(blink.folder, root.join("blink"));
        assert_eq!(blink.files[0].text, "blink");
        assert!(!radar.join("blink.ino").exists());
        assert!(split(&radar, "radar.ino").is_err());
        assert!(split(&radar, "a.h").is_err());
        // Nothing is lost when the name is taken.
        create(&root, "taken", "other").unwrap();
        assert!(split(&radar, "taken.ino").unwrap_err().contains("already"));
        assert!(radar.join("taken.ino").is_file());
        assert_eq!(open(&root.join("taken")).unwrap().files[0].text, "other");
        // A file that lies somewhere alone, as it is often downloaded.
        fs::write(root.join("my servo.ino"), "servo").unwrap();
        let servo = adopt(&root.join("my servo.ino"), &root).unwrap();
        assert_eq!(
            (servo.name.as_str(), servo.files[0].text.as_str()),
            ("my_servo", "servo")
        );
        assert!(root.join("my servo.ino").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_sketch_is_copied_with_everything_in_it() {
        let root = temporary("whole");
        let radar = create(&root, "radar", "main").unwrap().folder;
        save(&radar, "src/b.cpp", "b").unwrap();
        fs::create_dir(radar.join("data")).unwrap();
        fs::write(radar.join("data/page.html"), "page").unwrap();
        let other = root.join("elsewhere");
        fs::create_dir(&other).unwrap();
        let copy = copy_to(&radar, &other.join("sonar")).unwrap();
        assert_eq!(
            copy.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["sonar.ino", "src/b.cpp"]
        );
        assert!(!other.join("sonar/radar.ino").exists());
        assert_eq!(fs::read(other.join("sonar/data/page.html")).unwrap(), b"page");
        assert_eq!(open(&radar).unwrap().files.len(), 2);
        assert!(copy_to(&radar, &other.join("sonar")).unwrap_err().contains("already"));
        assert!(copy_to(&radar, &radar.join("inner")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opens_a_sketch_by_folder_or_file() {
        let root = temporary("open");
        let folder = root.join("radar");
        fs::create_dir_all(folder.join("src/deep")).unwrap();
        fs::create_dir_all(folder.join("data")).unwrap();
        for (name, text) in [
            ("radar.ino", "main"),
            ("a.h", "h"),
            ("src/deep/b.cpp", "b"),
            ("data/c.txt", "no"),
            ("x.png", "no"),
        ] {
            fs::write(folder.join(name), text).unwrap();
        }
        let sketch = open(&folder).unwrap();
        assert_eq!(
            sketch.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["radar.ino", "a.h", "src/deep/b.cpp"]
        );
        assert_eq!(open(&folder.join("radar.ino")).unwrap(), sketch);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explains_what_is_wrong_with_a_folder() {
        let root = temporary("wrong");
        fs::write(root.join("blink.ino"), "").unwrap();
        assert!(open(&root.join("blink.ino")).unwrap_err().contains("“blink”"));
        assert!(open(&root).unwrap_err().contains("not a sketch"));
        let folder = root.join("old");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("old.ino"), b"// caf\xe9").unwrap();
        assert!(open(&folder).unwrap_err().contains("UTF-8"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saving_cannot_leave_the_sketch() {
        let root = temporary("save");
        let sketch = create(&root, "blink", "one").unwrap();
        save(&sketch.folder, "blink.ino", "two").unwrap();
        assert_eq!(open(&sketch.folder).unwrap().files[0].text, "two");
        for name in ["../x.ino", "/etc/x.ino", "", "run.exe", "a/../../x.ino"] {
            assert!(save(&sketch.folder, name, "x").is_err(), "{name}");
        }
        assert!(create(&root, "blink", "").unwrap_err().contains("already"));
        assert!(create(&root, "../up", "").is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
