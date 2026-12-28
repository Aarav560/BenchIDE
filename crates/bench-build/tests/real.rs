//! Uses the boards that are installed. `BENCH_FQBN` names one of them and turns these tests on. `BENCH_CONFIG` may name a
//! settings file.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bench_build::{BuildError, Catalog, Job, LanguageServer, Lock, Pinned, open};
use serde_json::{Value, json};

struct Setup {
    folder: PathBuf,
    catalog: Catalog,
    fqbn: String,
}

fn setup(name: &str) -> Option<Setup> {
    let fqbn = std::env::var("BENCH_FQBN").ok()?;
    let folder = std::env::temp_dir().join(format!("bench-build-{name}-{}", std::process::id()));
    fs::create_dir_all(folder.join("radar")).unwrap();
    let config = std::env::var_os("BENCH_CONFIG");
    let catalog = open(config.as_ref().map(Path::new), &[]).unwrap();
    Some(Setup { folder, catalog, fqbn })
}

impl Setup {
    fn job(&self, fqbn: &str, source: &str) -> Job {
        let sketch = self.folder.join("radar");
        fs::write(sketch.join("radar.ino"), source).unwrap();
        Job {
            sketch,
            fqbn: fqbn.into(),
            ..Job::default()
        }
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

const GOOD: &str = "void setup() { Serial.begin(9600); }\nvoid loop() {}\n";

#[tokio::test]
async fn a_board_that_is_not_installed_is_named() {
    let Some(setup) = setup("missing") else { return };
    let job = setup.job("nobody:nothing:board", GOOD);
    let result = setup.catalog.compiler().compile(&job, |_| {}).await;
    assert!(
        matches!(&result, Err(BuildError::MissingPlatform(p)) if p == "nobody:nothing"),
        "{result:?}"
    );
}

#[tokio::test]
async fn compiles_and_places_errors() {
    let Some(setup) = setup("compile") else { return };
    let compiler = setup.catalog.compiler();
    let job = setup.job(&setup.fqbn, GOOD);
    let built = compiler.compile(&job, |_| {}).await.unwrap();
    assert!(built.folder.join("radar.ino.elf").is_file());
    assert!(!built.sections.is_empty());
    assert!(built.properties.upload_arguments().is_some());
    // The editor's text wins over the file, and the error is where the mistake is.
    let mut broken = job.clone();
    broken
        .unsaved
        .insert("radar.ino".into(), GOOD.replace("9600);", "9600)"));
    let Err(BuildError::Sketch { diagnostics, .. }) = compiler.compile(&broken, |_| {}).await else {
        panic!("a missing semicolon must fail")
    };
    let error = diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!((error.line, error.file.ends_with("radar.ino")), (1, true), "{error:?}");
    assert!(!error.message.contains(['\n', '^']), "{:?}", error.message);
}

#[tokio::test]
async fn boards_libraries_and_platforms_can_be_browsed() {
    let Some(setup) = setup("catalog") else { return };
    let (catalog, fqbn) = (&setup.catalog, &setup.fqbn);
    assert!(catalog.boards().await.unwrap().iter().any(|(id, _)| id == fqbn));

    let nano = catalog.details("arduino:avr:nano:cpu=atmega328old").await.unwrap();
    let chosen: Vec<_> = nano.options[0]
        .values
        .iter()
        .filter(|v| v.2)
        .map(|v| v.0.as_str())
        .collect();
    assert_eq!((nano.options[0].id.as_str(), chosen), ("cpu", vec!["atmega328old"]));
    assert!(!nano.programmers.is_empty());

    let found = catalog.search_libraries("servo", fqbn).await.unwrap();
    assert_eq!(found[0].name, "Servo");
    assert!(found[0].versions.len() > 3 && found[0].fits);
    assert!(!catalog.dependencies("Adafruit SSD1306", "").await.unwrap().is_empty());
    assert!(!catalog.examples(fqbn).await.unwrap().is_empty());

    let platforms = catalog.search_platforms("avr").await.unwrap();
    assert!(
        platforms
            .iter()
            .any(|p| p.id == "arduino:avr" && !p.installed.is_empty())
    );
}

/// The editor's side of a conversation with the language server.
struct Editor {
    server: LanguageServer,
    inbox: tokio::sync::mpsc::UnboundedReceiver<String>,
    file: String,
    asked: u32,
}

impl Editor {
    /// Needs `BENCH_LANGUAGE`, a folder with `clangd`.
    async fn open(setup: &Setup, source: &str) -> Option<Self> {
        let clangd = PathBuf::from(std::env::var_os("BENCH_LANGUAGE")?).join("clangd");
        let job = setup.job(&setup.fqbn, source);
        let (answers, inbox) = tokio::sync::mpsc::unbounded_channel();
        let send = move |m| answers.send(m).is_ok();
        let server = LanguageServer::start(&clangd, "", &setup.catalog, &setup.fqbn, &job.sketch, send)
            .await
            .unwrap();
        let folder = format!("file://{}", job.sketch.display());
        let mut editor = Editor {
            server,
            inbox,
            file: format!("{folder}/radar.ino"),
            asked: 0,
        };
        editor
            .ask(
                "initialize",
                json!({"processId": null, "rootUri": folder, "capabilities": {}}),
            )
            .await;
        editor.tell("initialized", json!({}));
        let document = json!({"uri": editor.file, "languageId": "cpp", "version": 1, "text": source});
        editor.tell("textDocument/didOpen", json!({ "textDocument": document }));
        Some(editor)
    }

    fn tell(&self, method: &str, params: Value) {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.server.send(&message.to_string()).unwrap();
    }

    async fn ask(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        let message = json!({"jsonrpc": "2.0", "id": self.asked, "method": method, "params": params});
        self.server.send(&message.to_string()).unwrap();
        while let Some(message) = self.inbox.recv().await {
            let message: Value = serde_json::from_str(&message).unwrap();
            if message["method"].is_null() && message["id"] == self.asked {
                return message["result"].clone();
            }
        }
        panic!("the server stopped")
    }

    async fn at(&mut self, method: &str, line: u32, character: u32) -> Value {
        let position = json!({"line": line, "character": character});
        let params = json!({"textDocument": {"uri": self.file}, "position": position});
        self.ask(method, params).await
    }

    /// Asks for suggestions until `name` is among them. The headers have to be read first.
    async fn suggests(&mut self, name: &str, line: u32, character: u32) {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let found = self.at("textDocument/completion", line, character).await;
            let items = found["items"].as_array().cloned().unwrap_or_default();
            if items
                .iter()
                .any(|i| i["label"].as_str().unwrap().trim().starts_with(name))
            {
                return;
            }
            assert!(Instant::now() < end, "{name} is not in {found}");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}

#[tokio::test]
async fn the_language_server_knows_the_board() {
    let Some(setup) = setup("language") else { return };
    let source = "void setup() {\n  pinMo;\n  Serial.beg;\n  later();\n}\nvoid loop() {}\nvoid later() {}\n";
    let Some(mut editor) = Editor::open(&setup, source).await else {
        return;
    };
    editor.suggests("pinMode", 1, 7).await;
    editor.suggests("begin", 2, 12).await;
    // A function further down, which only works with its declaration in front.
    let place = editor.at("textDocument/definition", 3, 4).await;
    assert_eq!(
        (&place[0]["uri"], &place[0]["range"]["start"]["line"]),
        (&json!(editor.file), &json!(6)),
        "{place}"
    );
    let place = editor.at("textDocument/hover", 3, 4).await;
    assert!(place.to_string().contains("later"), "{place}");
}

/// Needs the Servo library, and a board that it works with.
#[tokio::test]
async fn the_language_server_notices_a_new_library() {
    let Some(setup) = setup("newlibrary") else { return };
    let Some(mut editor) = Editor::open(&setup, GOOD).await else {
        return;
    };
    let start = json!({"line": 0, "character": 0});
    let change = json!({"range": {"start": start, "end": start}, "text": "#include <Servo.h>\nServo s;\nvoid more() { s.wri }\n"});
    let document = json!({"uri": editor.file, "version": 2});
    editor.tell(
        "textDocument/didChange",
        json!({"textDocument": document, "contentChanges": [change]}),
    );
    editor.suggests("writeMicroseconds", 2, 19).await;
}

/// The versions are older than the installed ones, so passing means the pins were really used.
/// Run it a second time without internet to check the cache: `BENCH_CONFIG` can point to a broken proxy.
#[tokio::test]
async fn a_pinned_project_builds_with_its_own_versions() {
    let Some(setup) = setup("pinned") else { return };
    let source = "#include <Servo.h>\nServo s;\nvoid setup() { s.attach(9); }\nvoid loop() {}\n";
    let job = setup.job("arduino:avr:uno", source);
    let pin = |name: &str, version: &str| Pinned {
        name: name.into(),
        version: version.into(),
        from: String::new(),
    };
    let lock = Lock {
        profile: "benchide".into(),
        fqbn: job.fqbn.clone(),
        platforms: vec![pin("arduino:avr", "1.8.6")],
        libraries: vec![pin("Servo", "1.2.1")],
    };
    lock.save(&job.sketch).unwrap();
    assert_eq!(setup.catalog.lock(&job.sketch).await.unwrap(), Some(lock.clone()));
    let compiler = setup.catalog.pinned(&job.sketch, "benchide", |_| {}).await.unwrap();
    let built = compiler.compile(&job, |_| {}).await.unwrap();
    assert_eq!(built.lock, lock);
    let normal = setup.catalog.compiler().compile(&job, |_| {}).await.unwrap();
    assert_ne!(normal.lock.platforms, lock.platforms, "the installed version is newer");
    assert_eq!(normal.lock.libraries.len(), 1);
}
