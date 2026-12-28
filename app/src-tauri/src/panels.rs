//! Panels that are web pages: those that come with the app and those the user adds.
//!
//! Each runs in a sandboxed frame. It has no origin of its own, the policy below lets it load nothing but its own
//! files, and it can only talk to the window through messages (see `app/panels/shared/panel.js` and `docs/PANELS.md`).

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use include_dir::{Dir, include_dir};
use serde::{Deserialize, Serialize};
use tauri::http::{Response, header};

use crate::settings::{Added, Store};

static BUILT_IN: Dir = include_dir!("$CARGO_MANIFEST_DIR/../panels");
/// The page, the look and the API that every panel uses.
const SHARED: &str = "shared";
/// The preview of the module creator. It is served like a panel but not offered as one.
#[cfg(test)]
const MAKER: &str = "maker";
const MANIFEST: &str = "panel.json";
const MOST_FILES: usize = 500;
const MOST_BYTES: u64 = 20 * 1024 * 1024;

/// Written out instead of 'self', because the frame has no origin that 'self' could stand for. Windows serves
/// custom schemes over http, the others under their own name.
const POLICY: &str = "sandbox allow-scripts; default-src 'none'; script-src panel: http://panel.localhost; \
style-src panel: http://panel.localhost 'unsafe-inline'; font-src panel: http://panel.localhost; \
img-src panel: http://panel.localhost data: blob:; connect-src 'none'; form-action 'none'; base-uri 'none'; \
webrtc 'block'";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub about: String,
    /// The values the panel shows. The user can map any field of the data to each.
    #[serde(default)]
    pub inputs: Vec<Input>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    /// `send` to send to the board, `map` to load map tiles.
    #[serde(default)]
    pub permissions: Vec<String>,
    /// What a module made in the module creator is put together from, so that it can be opened there again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub id: String,
    pub name: String,
    /// Field names that mean this input.
    #[serde(default)]
    pub matches: Vec<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub id: String,
    pub name: String,
    /// Its type is the setting's type: a number, a text or a switch.
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct Panel {
    #[serde(flatten)]
    pub manifest: Manifest,
    pub built_in: bool,
    pub allowed: Vec<String>,
    pub folder: Option<PathBuf>,
}

fn parse(bytes: &[u8]) -> Result<Manifest, String> {
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if !manifest.id.starts_with(|c: char| c.is_ascii_lowercase())
        || manifest.id.len() > 40
        || !manifest.id.chars().all(good)
    {
        return Err(format!(
            "{MANIFEST}: the id needs small letters, digits and -, and starts with a letter."
        ));
    }
    if let Some(p) = manifest
        .permissions
        .iter()
        .find(|p| !["send", "map"].contains(&p.as_str()))
    {
        return Err(format!("{MANIFEST}: there is no permission called “{p}”."));
    }
    if BUILT_IN.get_dir(&manifest.id).is_some() || ["radar", "plot", "serial"].contains(&manifest.id.as_str()) {
        return Err(format!(
            "{MANIFEST}: a module called “{}” comes with the app.",
            manifest.id
        ));
    }
    Ok(manifest)
}

fn read(folder: &Path) -> Result<Manifest, String> {
    let bytes = fs::read(folder.join(MANIFEST)).map_err(|_| format!("There is no {MANIFEST} in this folder."))?;
    let manifest = parse(&bytes)?;
    if !folder.join("panel.js").is_file() {
        return Err("There is no panel.js in this folder.".into());
    }
    Ok(manifest)
}

/// Everything that can be opened. A panel whose folder is gone or broken is left out.
pub fn list(store: &Store) -> Vec<Panel> {
    let built_in = BUILT_IN.dirs().filter_map(|dir| {
        let manifest = dir.get_file(dir.path().join(MANIFEST))?;
        let manifest: Manifest = serde_json::from_slice(manifest.contents()).ok()?;
        Some(Panel {
            allowed: manifest.permissions.clone(),
            manifest,
            built_in: true,
            folder: None,
        })
    });
    let added = store.get().panels.into_values().filter_map(|a| {
        Some(Panel {
            manifest: read(&a.folder).ok()?,
            built_in: false,
            allowed: a.allowed,
            folder: Some(a.folder),
        })
    });
    built_in.chain(added).collect()
}

/// Adds a panel from its folder, which stays where it is, or from a zip file, which is unpacked into `data`.
pub fn add(store: &Store, data: &Path, path: &Path) -> Result<String, String> {
    let folder = if path.is_dir() {
        path.to_path_buf()
    } else {
        unpack(&fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?, data)?
    };
    let id = read(&folder)?.id;
    store.change(|s| {
        let allowed = Vec::new(); // another version may do other things, so it has to ask again
        s.panels.insert(id.clone(), Added { folder, allowed });
    })?;
    Ok(id)
}

/// Unpacks into a new folder first, so that a broken file leaves the old version alone.
fn unpack(bytes: &[u8], data: &Path) -> Result<PathBuf, String> {
    let bad = |e: zip::result::ZipError| format!("The zip file cannot be read: {e}");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
    if zip.len() > MOST_FILES {
        return Err(format!("The zip file holds more than {MOST_FILES} files."));
    }
    let mut files = BTreeMap::new();
    let mut left = MOST_BYTES;
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(bad)?;
        if file.is_dir() {
            continue;
        }
        let name = file
            .enclosed_name()
            .ok_or("The zip file holds a file that points outside of it.")?;
        let mut content = Vec::new();
        // Counts what really comes out; the size in the file could be a lie.
        file.take(left + 1)
            .read_to_end(&mut content)
            .map_err(|e| e.to_string())?;
        left = left
            .checked_sub(content.len() as u64)
            .ok_or("The zip file is larger than 20 MB when unpacked.")?;
        files.insert(name, content);
    }
    // Many zip files hold one folder with everything in it.
    let root = files
        .keys()
        .filter(|n| n.file_name().is_some_and(|f| f == MANIFEST))
        .min_by_key(|n| n.components().count())
        .and_then(|n| n.parent().map(Path::to_path_buf))
        .ok_or_else(|| format!("There is no {MANIFEST} in this zip file."))?;
    let id = parse(&files[&root.join(MANIFEST)])?.id;
    let folder = data.join("panels").join(&id);
    let fresh = data.join("panels").join(format!("{id}.new"));
    let failed = |e: std::io::Error| format!("The module could not be unpacked: {e}");
    let _ = fs::remove_dir_all(&fresh);
    for (name, content) in &files {
        if let Ok(name) = name.strip_prefix(&root) {
            let to = fresh.join(name);
            fs::create_dir_all(to.parent().unwrap_or(&fresh)).map_err(failed)?;
            fs::write(to, content).map_err(failed)?;
        }
    }
    read(&fresh)?;
    if folder.exists() {
        fs::remove_dir_all(&folder).map_err(failed)?;
    }
    fs::rename(&fresh, &folder).map_err(failed)?;
    Ok(folder)
}

/// Forgets a panel. Its folder is deleted if the app made it: unpacked from a zip, or put together in the module creator.
/// A folder that the user wrote or keeps elsewhere stays.
pub fn remove(store: &Store, data: &Path, id: &str) -> Result<(), String> {
    let mut gone = None;
    store.change(|s| gone = s.panels.remove(id))?;
    let ours = |a: &Added| {
        a.folder == data.join("panels").join(id)
            || a.folder == data.join("my-panels").join(id) && read(&a.folder).is_ok_and(|m| !m.pieces.is_empty())
    };
    if let Some(added) = gone.filter(ours) {
        fs::remove_dir_all(added.folder).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Puts a module's folder into a zip file that `add` can read again.
pub fn share(store: &Store, id: &str, path: &Path) -> Result<(), String> {
    fn collect(folder: &Path, below: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in fs::read_dir(folder.join(below))?.flatten() {
            let name = below.join(entry.file_name());
            // Links are left out: they could lead anywhere on the disk.
            match entry.file_type()? {
                t if t.is_dir() && name.components().count() < 6 => collect(folder, &name, files)?,
                t if t.is_file() && files.len() < MOST_FILES => files.push(name),
                _ => {}
            }
        }
        Ok(())
    }
    let folder = store.get().panels.get(id).map(|p| p.folder.clone());
    let folder = folder.ok_or("This module is no longer installed.")?;
    let failed = |e: std::io::Error| format!("The module could not be written: {e}");
    let mut files = Vec::new();
    collect(&folder, Path::new(""), &mut files).map_err(failed)?;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut left = MOST_BYTES;
    for name in files {
        let content = fs::read(folder.join(&name)).map_err(failed)?;
        left = left
            .checked_sub(content.len() as u64)
            .ok_or("The module is larger than 20 MB.")?;
        let inside = name.to_string_lossy().replace('\\', "/");
        zip.start_file(format!("{id}/{inside}"), zip::write::SimpleFileOptions::default())
            .map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut zip, &content).map_err(failed)?;
    }
    let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();
    fs::write(path, bytes).map_err(failed)
}

pub fn allow(store: &Store, id: &str, permission: &str) -> Result<(), String> {
    store.change(|s| {
        if let Some(panel) = s.panels.get_mut(id)
            && !panel.allowed.iter().any(|p| p == permission)
        {
            panel.allowed.push(permission.into());
        }
    })
}

/// Starts a new panel from the template, or from `code` if there is some.
pub fn create(store: &Store, parent: &Path, id: &str, name: &str, code: Option<&str>) -> Result<PathBuf, String> {
    let folder = parent.join(id);
    if folder.exists() {
        return Err(format!("There is already something called {id} here."));
    }
    let template = |file: &str| {
        BUILT_IN
            .get_file(format!("{SHARED}/template/{file}"))
            .and_then(|f| f.contents_utf8())
            .unwrap_or_default()
    };
    let mut manifest: Manifest = serde_json::from_str(template(MANIFEST)).map_err(|e| e.to_string())?;
    (manifest.id, manifest.name) = (id.into(), name.into());
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    parse(&manifest)?;
    let failed = |e: std::io::Error| format!("The module could not be created: {e}");
    fs::create_dir_all(&folder).map_err(failed)?;
    fs::write(folder.join(MANIFEST), manifest).map_err(failed)?;
    fs::write(folder.join("panel.js"), code.unwrap_or_else(|| template("panel.js"))).map_err(failed)?;
    add(store, parent, &folder)?;
    Ok(folder)
}

/// Saves what the module creator made: a new panel in `parent`, or a new state of the one called `manifest.id`.
/// `before` is the code that the creator last wrote. If the file holds something else, somebody changed it by hand:
/// then nothing is written and the answer is `false`. Without `before` it is replaced, and kept as panel.before.js.
pub fn save(
    store: &Store,
    parent: &Path,
    manifest: &Manifest,
    code: &str,
    before: Option<&str>,
    fresh: bool,
) -> Result<bool, String> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|e| e.to_string())?;
    parse(&bytes)?;
    let failed = |e: std::io::Error| format!("The module could not be saved: {e}");
    if fresh {
        let folder = parent.join(&manifest.id);
        if folder.exists() {
            return Err(format!("There is already something called {} here.", manifest.id));
        }
        fs::create_dir_all(&folder).map_err(failed)?;
        fs::write(folder.join("panel.js"), code).map_err(failed)?;
        fs::write(folder.join(MANIFEST), bytes).map_err(failed)?;
        add(store, parent, &folder)?;
        return Ok(true);
    }
    let Some(folder) = store.get().panels.get(&manifest.id).map(|p| p.folder.clone()) else {
        return Err("This module is no longer installed.".into());
    };
    let now = fs::read(folder.join("panel.js")).unwrap_or_default();
    if now != code.as_bytes() && before.map(str::as_bytes) != Some(&now[..]) {
        if before.is_some() {
            return Ok(false);
        }
        fs::write(folder.join("panel.before.js"), now).map_err(failed)?;
    }
    fs::write(folder.join(MANIFEST), bytes).map_err(failed)?;
    fs::write(folder.join("panel.js"), code).map_err(failed)?;
    Ok(true)
}

/// Changes whenever a file of the panel does. The window looks at it to reload a panel that is being written.
pub fn stamp(store: &Store, id: &str) -> u64 {
    fn newest(folder: &Path, depth: usize) -> u64 {
        let Ok(entries) = fs::read_dir(folder) else { return 0 };
        entries
            .flatten()
            .take(MOST_FILES)
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() && depth < 3 => newest(&e.path(), depth + 1),
                Ok(m) => m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as u64),
                Err(_) => 0,
            })
            .max()
            .unwrap_or(0)
    }
    store.get().panels.get(id).map_or(0, |p| newest(&p.folder, 0))
}

/// Answers `panel://localhost/<id>/<file>`.
pub fn serve(store: &Store, path: &str) -> Response<Vec<u8>> {
    let (id, file) = path.trim_start_matches('/').split_once('/').unwrap_or((path, ""));
    let found = if file.is_empty() {
        BUILT_IN
            .get_file(format!("{SHARED}/page.html"))
            .map(|f| f.contents().to_vec())
    } else if !Path::new(file).components().all(|c| matches!(c, Component::Normal(_))) {
        None
    } else if let Some(f) = BUILT_IN.get_file(format!("{id}/{file}")) {
        Some(f.contents().to_vec())
    } else {
        // Follows no link out of the panel's folder.
        store.get().panels.get(id).and_then(|p| {
            let folder = p.folder.canonicalize().ok()?;
            let file = folder.join(file).canonicalize().ok()?;
            fs::read(file.starts_with(&folder).then_some(file)?).ok()
        })
    };
    let kind = match file.rsplit('.').next().unwrap_or_default() {
        "" => "text/html",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    };
    let mut response = Response::new(found.clone().unwrap_or_default());
    if found.is_none() {
        *response.status_mut() = tauri::http::StatusCode::NOT_FOUND;
    }
    for (name, value) in [
        (header::CONTENT_TYPE, kind),
        (header::CONTENT_SECURITY_POLICY, POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "no-store"),
        // The frame has no origin, so its own scripts count as coming from elsewhere.
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ] {
        response
            .headers_mut()
            .insert(name, header::HeaderValue::from_static(value));
    }
    response
}

/// One tile of the OpenStreetMap map, as PNG. Kept on disk, as their rules ask, and so that maps work offline.
pub fn tile(data: &Path, z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    const KEEP: Duration = Duration::from_secs(14 * 24 * 3600);
    if z > 19 || x >= 1 << z || y >= 1 << z {
        return Err("There is no such map tile.".into());
    }
    let path = data.join("map").join(format!("{z}-{x}-{y}.png"));
    let age = fs::metadata(&path).ok().and_then(|m| m.modified().ok()?.elapsed().ok());
    if age.is_some_and(|a| a < KEEP) {
        return fs::read(&path).map_err(|e| e.to_string());
    }
    let agent = concat!("BenchIDE/", env!("CARGO_PKG_VERSION"));
    let answer = ureq::get(format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png"))
        .header("User-Agent", agent)
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(1 << 20).read_to_vec());
    match answer {
        Ok(png) => {
            let _ = fs::create_dir_all(data.join("map")).and_then(|()| fs::write(&path, &png));
            Ok(png)
        }
        // An old map is better than none.
        Err(e) => fs::read(&path).map_err(|_| format!("The map could not be loaded: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn setup(name: &str) -> (PathBuf, Store) {
        let data = std::env::temp_dir().join(format!("bench-panels-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(&data).unwrap();
        let store = Store::load(&data.join("settings.json"));
        (data, store)
    }

    fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    const GOOD: &str = r#"{"id":"dial","name":"Dial","version":"1.0.0","permissions":["send"]}"#;

    #[test]
    fn built_in_panels_are_complete() {
        let (_, store) = setup("built-in");
        let all = list(&store);
        assert_eq!(serve(&store, "/maker/panel.js").status(), 200);
        for dir in BUILT_IN
            .dirs()
            .filter(|d| ![SHARED, MAKER].map(Path::new).contains(&d.path()))
        {
            let id = dir.path().to_str().unwrap();
            assert!(all.iter().any(|p| p.manifest.id == id), "{id}: broken manifest");
            assert_eq!(serve(&store, &format!("/{id}/panel.js")).status(), 200, "{id}");
        }
        let page = serve(&store, "/any/");
        assert!(
            page.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("connect-src 'none'")
        );
        assert_eq!(serve(&store, "/shared/panel.js").status(), 200);
    }

    #[test]
    fn a_made_module_is_saved_again_but_not_over_changes_by_hand() {
        let (data, store) = setup("made");
        let mut made: Manifest = serde_json::from_str(
            r#"{"id":"mine","name":"Mine","version":"1.0.0","permissions":["send"],"pieces":[{"kind":"button"}]}"#,
        )
        .unwrap();
        assert!(save(&store, &data, &made, "one", None, true).unwrap());
        assert!(
            save(&store, &data, &made, "one", None, true).is_err(),
            "never over a folder"
        );
        allow(&store, "mine", "send").unwrap();
        made.name = "Better".into();
        assert!(save(&store, &data, &made, "two", Some("one"), false).unwrap());
        let panel = list(&store).pop().unwrap();
        assert_eq!(
            (panel.manifest.name.as_str(), panel.manifest.pieces.len()),
            ("Better", 1)
        );
        let folder = panel.folder.unwrap();
        assert!(!folder.join("panel.before.js").exists());

        fs::write(folder.join("panel.js"), "by hand").unwrap();
        assert!(!save(&store, &data, &made, "three", Some("two"), false).unwrap());
        assert_eq!(fs::read(folder.join("panel.js")).unwrap(), b"by hand");
        assert!(save(&store, &data, &made, "three", None, false).unwrap());
        assert_eq!(fs::read(folder.join("panel.js")).unwrap(), b"three");
        assert_eq!(fs::read(folder.join("panel.before.js")).unwrap(), b"by hand");

        made.id = "maker".into();
        assert!(
            save(&store, &data, &made, "x", None, true).is_err(),
            "names of the app are taken"
        );
        made.id = "../x".into();
        assert!(save(&store, &data, &made, "x", None, true).is_err());
    }

    #[test]
    fn a_module_is_shared_as_a_zip_and_removed_with_its_files() {
        let (data, store) = setup("share");
        let mine = data.join("my-panels");
        let made: Manifest =
            serde_json::from_str(r#"{"id":"mine","name":"Mine","version":"1.0.0","pieces":[{"kind":"text"}]}"#)
                .unwrap();
        save(&store, &mine, &made, "one", None, true).unwrap();
        let file = data.join("mine.zip");
        share(&store, "mine", &file).unwrap();
        remove(&store, &data, "mine").unwrap();
        assert!(!mine.join("mine").exists());
        assert_eq!(add(&store, &data, &file).unwrap(), "mine");
        assert_eq!(serve(&store, "/mine/panel.js").body(), b"one");
        assert_eq!(list(&store).pop().unwrap().manifest.pieces.len(), 1);
        assert!(share(&store, "other", &file).is_err());

        // Written by hand: the app forgets it and leaves the files.
        create(&store, &mine, "coded", "Coded", None).unwrap();
        remove(&store, &data, "coded").unwrap();
        assert!(mine.join("coded").join("panel.js").exists());
    }

    #[test]
    fn a_zip_is_unpacked_and_starts_without_permissions() {
        let (data, store) = setup("zip");
        let file = data.join("dial.zip");
        fs::write(
            &file,
            zipped(&[("dial-main/panel.json", GOOD), ("dial-main/panel.js", "1")]),
        )
        .unwrap();
        assert_eq!(add(&store, &data, &file).unwrap(), "dial");
        allow(&store, "dial", "send").unwrap();
        assert_eq!(list(&store).last().unwrap().allowed, ["send"]);
        assert_eq!(serve(&store, "/dial/panel.js").body(), b"1");
        add(&store, &data, &file).unwrap();
        assert!(
            list(&store).last().unwrap().allowed.is_empty(),
            "a new version has to ask again"
        );
        remove(&store, &data, "dial").unwrap();
        assert!(!data.join("panels/dial").exists());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn nothing_escapes_the_panel_folder() {
        let (data, store) = setup("escape");
        fs::write(data.join("secret.txt"), "secret").unwrap();
        let with = |name| zipped(&[("panel.json", GOOD), ("panel.js", ""), (name, "x")]);
        fs::write(data.join("up.zip"), with("../secret.txt")).unwrap();
        assert!(add(&store, &data, &data.join("up.zip")).is_err());
        fs::write(data.join("root.zip"), with("/etc/bench-test")).unwrap();
        add(&store, &data, &data.join("root.zip")).unwrap();
        assert!(data.join("panels/dial/etc/bench-test").exists() && !Path::new("/etc/bench-test").exists());
        let folder = create(&store, &data.join("mine"), "my-panel", "My panel", None).unwrap();
        assert_eq!(serve(&store, "/my-panel/panel.js").status(), 200);
        for path in [
            "/my-panel/../../secret.txt",
            "/my-panel/%2e%2e/secret.txt",
            "/nobody/panel.js",
        ] {
            assert_eq!(serve(&store, path).status(), 404, "{path}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(data.join("secret.txt"), folder.join("link.txt")).unwrap();
            assert_eq!(serve(&store, "/my-panel/link.txt").status(), 404);
        }
        assert!(stamp(&store, "my-panel") > 0);
        remove(&store, &data, "my-panel").unwrap();
        assert!(folder.exists(), "the author's own folder stays");
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_bad_manifest_is_explained() {
        for (text, word) in [
            (r#"{"id":"radar","name":"","version":""}"#, "comes with the app"),
            (r#"{"id":"../x","name":"","version":""}"#, "small letters"),
            (r#"{"id":"x","name":"","version":"","permissions":["files"]}"#, "files"),
            (r#"{"id":"x"}"#, "name"),
        ] {
            let error = parse(text.as_bytes()).unwrap_err();
            assert!(error.contains(word), "{error}");
        }
    }

    #[test]
    fn impossible_tiles_are_refused_without_a_request() {
        assert!(tile(Path::new("/nowhere"), 3, 8, 0).is_err());
        assert!(tile(Path::new("/nowhere"), 32, 0, 0).is_err());
    }
}
