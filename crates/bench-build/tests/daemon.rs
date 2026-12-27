//! Runs the real arduino-cli. Set `BENCH_CLI` to its path; without it these tests are skipped.
//! `BENCH_FQBN` names an installed board and turns on the compile tests.

use std::fs;
use std::path::{Path, PathBuf};

use bench_build::{BuildError, BuildService, Job};

struct Setup {
    folder: PathBuf,
    service: BuildService,
}

async fn setup(name: &str) -> Option<Setup> {
    let cli = std::env::var_os("BENCH_CLI")?;
    let folder = std::env::temp_dir().join(format!("bench-build-{name}-{}", std::process::id()));
    fs::create_dir_all(folder.join("radar")).unwrap();
    let service = BuildService::start(Path::new(&cli), None).await.unwrap();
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
