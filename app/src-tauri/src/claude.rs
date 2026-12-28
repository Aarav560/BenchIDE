//! Tells Claude Desktop on this computer about the app, when the user asks for it. Only our own entry is touched.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

const FILE: &str = "claude_desktop_config.json";
const NAME: &str = "benchide";

/// The folders where an installed Claude Desktop keeps its settings. The version from the Windows package reads a copy of
/// `%APPDATA%\Claude` inside its own folder, so both count.
pub fn places() -> Vec<PathBuf> {
    find(dirs::config_dir().as_deref(), dirs::data_local_dir().as_deref())
}

fn find(roaming: Option<&Path>, local: Option<&Path>) -> Vec<PathBuf> {
    let packaged = local
        .and_then(|l| fs::read_dir(l.join("Packages")).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("Claude_"))
        .map(|e| e.path().join("LocalCache").join("Roaming").join("Claude"));
    roaming
        .map(|r| r.join("Claude"))
        .into_iter()
        .chain(packaged)
        .filter(|p| p.is_dir())
        .collect()
}

fn read(file: &Path) -> Result<Map<String, Value>, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("{} cannot be read: {e}", file.display())),
    };
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(text)
        .map_err(|e| format!("{} has a mistake in it, so nothing was changed: {e}", file.display()))
}

/// `missing` without Claude Desktop, `on` when it knows this program, else `off`.
pub fn state(places: &[PathBuf], program: &str) -> &'static str {
    let knows = |p: &PathBuf| {
        read(&p.join(FILE))
            .is_ok_and(|c| c.get("mcpServers").and_then(|s| s.get(NAME)?.get("command")) == Some(&json!(program)))
    };
    match places {
        [] => "missing",
        all if all.iter().all(knows) => "on",
        _ => "off",
    }
}

/// Adds our entry, or takes it out. Everything is read and checked before the first file is written, and the old state
/// of each file is kept beside it.
pub fn set(places: &[PathBuf], program: Option<&str>) -> Result<(), String> {
    if places.is_empty() {
        return Err("Claude Desktop was not found on this computer. Install it, start it once, and try again.".into());
    }
    let mut ready = Vec::new();
    for place in places {
        let file = place.join(FILE);
        let mut config = read(&file)?;
        let before = config.clone();
        let servers = config.entry("mcpServers").or_insert_with(|| json!({}));
        let servers = servers.as_object_mut().ok_or_else(|| {
            format!(
                "“mcpServers” in {} is not a list of servers, so nothing was changed.",
                file.display()
            )
        })?;
        match program {
            Some(program) => servers.insert(NAME.into(), json!({ "command": program, "args": ["--mcp"] })),
            None => servers.remove(NAME),
        };
        if config != before {
            ready.push((file, config));
        }
    }
    for (file, config) in ready {
        let failed = |e: std::io::Error| format!("{} cannot be written: {e}", file.display());
        if file.exists() {
            fs::copy(&file, file.with_extension("before-benchide.json")).map_err(failed)?;
        }
        let fresh = file.with_extension("benchide-new");
        fs::write(&fresh, serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?).map_err(failed)?;
        fs::rename(&fresh, &file).map_err(failed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("bench-claude-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn both_kinds_of_installation_are_found() {
        let root = folder("find");
        let (roaming, local) = (root.join("Roaming"), root.join("Local"));
        assert!(find(Some(&roaming), Some(&local)).is_empty());
        let packaged = local.join("Packages/Claude_abc/LocalCache/Roaming/Claude");
        for f in [
            &roaming.join("Claude"),
            &packaged,
            &local.join("Packages/Other_abc/LocalCache/Roaming/Claude"),
        ] {
            fs::create_dir_all(f).unwrap();
        }
        assert_eq!(find(Some(&roaming), Some(&local)), [roaming.join("Claude"), packaged]);
    }

    #[test]
    fn only_our_entry_changes() {
        let root = folder("merge");
        let (file, places) = (root.join(FILE), [root.clone()]);
        let theirs = "\u{feff}{\"theme\":\"dark\",\"mcpServers\":{\"files\":{\"command\":\"npx\"}}}";
        fs::write(&file, theirs).unwrap();
        assert_eq!(state(&places, "C:\\B\\b.exe"), "off");
        set(&places, Some("C:\\B\\b.exe")).unwrap();
        assert_eq!(state(&places, "C:\\B\\b.exe"), "on");
        assert_eq!(state(&places, "D:\\moved.exe"), "off", "the program was moved");
        let now = read(&file).unwrap();
        assert_eq!(
            (&now["theme"], &now["mcpServers"]["files"]["command"]),
            (&json!("dark"), &json!("npx"))
        );
        assert_eq!(
            fs::read_to_string(root.join("claude_desktop_config.before-benchide.json")).unwrap(),
            theirs
        );
        set(&places, None).unwrap();
        assert_eq!(
            read(&file).unwrap()["mcpServers"],
            json!({ "files": { "command": "npx" } })
        );
    }

    #[test]
    fn a_broken_file_is_left_alone() {
        let root = folder("broken");
        let (good, bad) = (root.join("a"), root.join("b"));
        fs::create_dir_all(&good).unwrap();
        fs::create_dir_all(&bad).unwrap();
        for text in ["{ oops", "{\"mcpServers\": 3}"] {
            fs::write(bad.join(FILE), text).unwrap();
            assert!(set(&[good.clone(), bad.clone()], Some("b")).is_err());
            assert_eq!(fs::read_to_string(bad.join(FILE)).unwrap(), text);
            assert!(!good.join(FILE).exists(), "nothing at all is written");
        }
        assert!(set(&[], Some("b")).is_err());
        assert_eq!(state(&[], "b"), "missing");
    }
}
