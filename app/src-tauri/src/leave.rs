//! What happens before the app is uninstalled. The uninstaller can delete the app's data folder, and that is also where
//! example sketches and modules live, which people change. So they are copied to Documents first.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The folders with the user's own work, and what they are called in the copy.
const WORK: [(&str, &str); 3] = [
    ("sketches", "Sketches"),
    ("my-panels", "My modules"),
    ("panels", "Added modules"),
];

/// Copies `from` into `to`, and reads every file back. Links are left out: deleting the data does not delete their targets.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (kind, goal) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            copy(&entry.path(), &goal)?;
        } else if kind.is_file() {
            let bytes = fs::read(entry.path())?;
            fs::write(&goal, &bytes)?;
            if fs::read(&goal)? != bytes {
                return Err(io::Error::other(format!(
                    "{} was not written correctly",
                    goal.display()
                )));
            }
        }
    }
    Ok(())
}

fn has_files(folder: &Path) -> io::Result<bool> {
    let entries = match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        other => other?,
    };
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_file() || kind.is_dir() && has_files(&entry.path())? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Copies the user's work into a new folder in `documents`. `None` when there is none. An earlier copy is never touched.
pub fn keep_work(data: &Path, documents: &Path) -> io::Result<Option<PathBuf>> {
    let mut found = Vec::new();
    for (folder, name) in WORK {
        if has_files(&data.join(folder))? {
            found.push((data.join(folder), name));
        }
    }
    if found.is_empty() {
        return Ok(None);
    }
    fs::create_dir_all(documents)?;
    for n in 1..1000 {
        let name = if n == 1 {
            "BenchIDE".into()
        } else {
            format!("BenchIDE {n}")
        };
        let goal = documents.join(name);
        match fs::create_dir(&goal) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            other => other?,
        }
        for (folder, name) in found {
            copy(&folder, &goal.join(name))?;
        }
        return Ok(Some(goal));
    }
    Err(io::Error::other("there are too many copies in Documents"))
}

/// The uninstaller, which the installer puts beside the program. A copy from the zip has none.
pub fn uninstaller(program: &Path) -> Option<PathBuf> {
    Some(program.with_file_name("uninstall.exe")).filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("bench-leave-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn sketches_and_modules_are_copied_and_an_earlier_copy_stays() {
        let root = folder("copy");
        let (data, documents) = (root.join("data"), root.join("Documents"));
        write(data.join("sketches/radar/radar.ino"), "mine");
        write(data.join("sketches/radar/src/deep/a.h"), "deep");
        write(data.join("my-panels/x/panel.js"), "x");
        write(data.join("panels/y/panel.js"), "y");
        write(data.join("cache/big"), "not work");
        write(documents.join("BenchIDE/other.txt"), "somebody's");
        let goal = keep_work(&data, &documents).unwrap().unwrap();
        assert_eq!(goal, documents.join("BenchIDE 2"));
        let text = |p: &str| fs::read_to_string(goal.join(p)).unwrap();
        assert_eq!(text("Sketches/radar/radar.ino"), "mine");
        assert_eq!(text("Sketches/radar/src/deep/a.h"), "deep");
        assert_eq!(text("My modules/x/panel.js"), "x");
        assert_eq!(text("Added modules/y/panel.js"), "y");
        assert_eq!(fs::read_dir(&goal).unwrap().count(), 3);
        assert_eq!(fs::read_dir(documents.join("BenchIDE")).unwrap().count(), 1);
        assert!(
            data.join("sketches/radar/radar.ino").exists(),
            "only the uninstaller deletes"
        );
    }

    #[test]
    fn nothing_to_keep_makes_no_folder_and_a_failure_is_told() {
        let root = folder("none");
        fs::create_dir_all(root.join("data/sketches/empty")).unwrap();
        assert_eq!(keep_work(&root.join("data"), &root.join("Documents")).unwrap(), None);
        assert!(!root.join("Documents").exists());
        write(root.join("data/sketches/a/a.ino"), "a");
        write(root.join("file"), "in the way");
        assert!(keep_work(&root.join("data"), &root.join("file")).is_err());
    }

    #[test]
    fn only_an_installed_program_has_an_uninstaller() {
        let root = folder("beside");
        assert_eq!(uninstaller(&root.join("bench-app.exe")), None);
        write(root.join("uninstall.exe"), "");
        assert_eq!(
            uninstaller(&root.join("bench-app.exe")),
            Some(root.join("uninstall.exe"))
        );
    }
}
