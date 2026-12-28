//! Runs the real arduino-cli. Set `BENCH_CLI` to its path; without it these tests are skipped.
//! `BENCH_FQBN` names an installed board and turns on the compile tests.

use std::fs;
use std::path::{Path, PathBuf};

use std::time::Duration;

use bench_build::{BuildError, BuildService, Job, LanguageServer, Lock, Pinned};
use serde_json::json;

struct Setup {
    folder: PathBuf,
    service: BuildService,
}

async fn setup(name: &str) -> Option<Setup> {
    let cli = std::env::var_os("BENCH_CLI")?;
    let folder = std::env::temp_dir().join(format!("bench-build-{name}-{}", std::process::id()));
    fs::create_dir_all(folder.join("radar")).unwrap();
    let service = BuildService::start(
        Path::new(&cli),
        std::env::var_os("BENCH_CONFIG").as_ref().map(Path::new),
    )
    .await
    .unwrap();
    Some(Setup { folder, service })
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
async fn a_missing_program_is_named() {
    let result = BuildService::start(Path::new("/no/such/arduino-cli"), None).await;
    assert!(matches!(result, Err(BuildError::NoCompiler)));
}

#[tokio::test]
async fn board_lists_can_be_added_for_one_run() {
    let Some(mut setup) = setup("lists").await else { return };
    setup
        .service
        .add_indexes(&["https://example.com/package_a_index.json"])
        .await
        .unwrap();
    setup
        .service
        .add_indexes(&["https://example.com/package_b_index.json"])
        .await
        .unwrap();
}

#[tokio::test]
async fn a_board_that_is_not_installed_is_named() {
    let Some(setup) = setup("missing").await else { return };
    let job = setup.job("nobody:nothing:board", GOOD);
    let result = setup.service.compiler().compile(&job, |_| {}).await;
    assert!(
        matches!(&result, Err(BuildError::MissingPlatform(p)) if p == "nobody:nothing"),
        "{result:?}"
    );
}

#[tokio::test]
async fn compiles_and_places_errors() {
    let (Some(setup), Ok(fqbn)) = (setup("compile").await, std::env::var("BENCH_FQBN")) else {
        return;
    };
    let mut compiler = setup.service.compiler();
    let job = setup.job(&fqbn, GOOD);
    let built = compiler.compile(&job, |_| {}).await.unwrap();
    assert!(built.folder.join("radar.ino.elf").is_file());
    assert!(!built.sections.is_empty());
    assert!(built.properties.upload_arguments().is_some());
    assert_eq!(built.fallback, None, "our own engine must do it");
    let theirs = compiler.clone().with_cli().compile(&job, |_| {}).await.unwrap();
    assert_ne!(built.folder, theirs.folder);
    assert_eq!(built.sections, theirs.sections);
    assert_eq!(built.lock, theirs.lock);
    // Only the folder differs.
    let upload = |b: &bench_build::Built| {
        let all = b.properties.upload_arguments().unwrap();
        all.replace(&*b.folder.to_string_lossy(), "")
    };
    assert_eq!(upload(&built), upload(&theirs));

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
    let (Some(setup), Ok(fqbn)) = (setup("catalog").await, std::env::var("BENCH_FQBN")) else {
        return;
    };
    let mut catalog = setup.service.catalog();
    assert!(catalog.boards().await.unwrap().iter().any(|(id, _)| *id == fqbn));

    let nano = catalog.details("arduino:avr:nano:cpu=atmega328old").await.unwrap();
    let chosen: Vec<_> = nano.options[0]
        .values
        .iter()
        .filter(|v| v.2)
        .map(|v| v.0.as_str())
        .collect();
    assert_eq!((nano.options[0].id.as_str(), chosen), ("cpu", vec!["atmega328old"]));
    assert!(!nano.programmers.is_empty());

    let found = catalog.search_libraries("servo", &fqbn).await.unwrap();
    assert_eq!(found[0].name, "Servo");
    assert!(found[0].versions.len() > 3 && found[0].fits);
    assert!(!catalog.dependencies("Adafruit SSD1306", "").await.unwrap().is_empty());
    assert!(!catalog.examples(&fqbn).await.unwrap().is_empty());

    let platforms = catalog.search_platforms("avr").await.unwrap();
    assert!(
        platforms
            .iter()
            .any(|p| p.id == "arduino:avr" && !p.installed.is_empty())
    );
}

/// Needs `BENCH_LANGUAGE`, a folder with `arduino-language-server` and `clangd`.
#[tokio::test]
async fn the_language_server_completes_names() {
    let (Some(setup), Ok(fqbn), Some(tools)) = (
        setup("language").await,
        std::env::var("BENCH_FQBN"),
        std::env::var_os("BENCH_LANGUAGE"),
    ) else {
        return;
    };
    let (tools, source) = (PathBuf::from(tools), "void setup() {\n  pinMo\n}\nvoid loop() {}\n");
    let job = setup.job(&fqbn, source);
    let uri = |path: &Path| format!("file://{}", path.display());
    let file = uri(&job.sketch.join("radar.ino"));
    let (answers, mut inbox) = tokio::sync::mpsc::unbounded_channel();
    let (server, clangd) = (tools.join("arduino-language-server"), tools.join("clangd"));
    let mut server = LanguageServer::start(&server, &clangd, Path::new(""), &setup.service, &fqbn, move |m| {
        answers.send(m).is_ok()
    })
    .await
    .unwrap();
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "processId": null, "rootUri": uri(&job.sketch), "capabilities": {}}});
    let opened = json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {
        "uri": file, "languageId": "cpp", "version": 1, "text": source}}});
    let ask = json!({"jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": {
        "textDocument": {"uri": file}, "position": {"line": 1, "character": 7}}});
    server.send(&hello.to_string()).await.unwrap();
    let mut asked = false;
    let found = tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(message) = inbox.recv().await {
            let message: serde_json::Value = serde_json::from_str(&message).unwrap();
            if message["method"].is_string() && !message["id"].is_null() {
                let reply = json!({"jsonrpc": "2.0", "id": message["id"], "result": null});
                server.send(&reply.to_string()).await.unwrap();
            }
            if message["id"] == 1 && !asked {
                asked = true;
                server
                    .send(&json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}).to_string())
                    .await
                    .unwrap();
                server.send(&opened.to_string()).await.unwrap();
                server.send(&ask.to_string()).await.unwrap();
            }
            if message["id"] == 2 && message["method"].is_null() {
                // clangd still reads the sketch on a busy computer. The editor asks again with every letter.
                if message["result"]["items"].is_null() {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    server.send(&ask.to_string()).await.unwrap();
                    continue;
                }
                return message.to_string();
            }
        }
        String::new()
    })
    .await
    .unwrap();
    assert!(found.contains("pinMode"), "{found}");
}

/// The versions are older than the installed ones, so passing means the pins were really used.
/// Run it a second time without internet to check the cache: `BENCH_CONFIG` can point to a broken proxy.
#[tokio::test]
async fn a_pinned_project_builds_with_its_own_versions() {
    let (Some(setup), Ok(_)) = (setup("pinned").await, std::env::var("BENCH_FQBN")) else {
        return;
    };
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
    assert_eq!(
        setup.service.catalog().lock(&job.sketch).await.unwrap(),
        Some(lock.clone())
    );
    let mut compiler = setup.service.pinned(&job.sketch, "benchide", |_| {}).await.unwrap();
    let built = compiler.compile(&job, |_| {}).await.unwrap();
    assert_eq!(built.lock, lock);
    let normal = setup.service.compiler().compile(&job, |_| {}).await.unwrap();
    assert_ne!(normal.lock.platforms, lock.platforms, "the installed version is newer");
    assert_eq!(normal.lock.libraries.len(), 1);
}
