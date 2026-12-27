//! The commands the window can call. Each one only passes its request on to [`bench::Bench`].

mod bench;
mod boards;
mod feed;
mod settings;
mod sketch;

use std::path::PathBuf;

use bench::{Bench, Change, Compiled, Problem, Step, Uploaded, Work};
use bench_build::{BoardDetails, Dependency, Example, Install, Lock, Package};
use bench_stream::Format;
use bench_upload::Build;
use boards::Board;
use feed::Batch;
use serde::Serialize;
use sketch::Sketch;
use tauri::ipc::Channel;
use tauri::{Manager, State};

const EXAMPLE: &str = include_str!("../examples-sketches/radar/radar.ino");
const EMPTY: &str = "void setup() {\n  Serial.begin(9600);\n}\n\nvoid loop() {\n}\n";

type Result<T> = std::result::Result<T, Problem>;
type App<'a> = State<'a, Bench>;

#[derive(Serialize)]
struct Hello {
    ui: serde_json::Value,
    known: Vec<(&'static str, &'static str)>,
    warnings: String,
    board_lists: Vec<String>,
}

#[tauri::command]
fn hello(bench: App) -> Hello {
    let settings = bench.store.get();
    Hello {
        ui: settings.ui,
        known: boards::KNOWN.to_vec(),
        warnings: settings.warnings,
        board_lists: settings.board_lists,
    }
}

#[tauri::command]
fn remember(bench: App, ui: serde_json::Value) -> Result<()> {
    Ok(bench.store.change(|s| s.ui = ui)?)
}

#[tauri::command(async)]
fn boards(bench: App) -> Result<Vec<Board>> {
    Ok(boards::describe(bench_ports::list_ports()?, &bench.store.get().boards))
}

#[tauri::command]
fn pick_board(bench: App, port: String, fqbn: String) -> Result<()> {
    Ok(bench.store.change(|s| drop(s.boards.insert(port, fqbn)))?)
}

#[tauri::command(async)]
fn open_sketch(path: PathBuf) -> Result<Sketch> {
    Ok(sketch::open(&path)?)
}

/// Opens the user's own copy of the radar example, making it the first time.
#[tauri::command(async)]
fn open_example(app: tauri::AppHandle) -> Result<Sketch> {
    let folder = app.path().app_data_dir().map_err(|e| e.to_string())?.join("sketches");
    Ok(match sketch::open(&folder.join("radar")) {
        Ok(sketch) => sketch,
        Err(_) => sketch::create(&folder, "radar", EXAMPLE)?,
    })
}

/// `path` is where the user chose to put the new sketch, such as `C:\Sketches\blink`.
#[tauri::command(async)]
fn new_sketch(path: PathBuf) -> Result<Sketch> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let parent = path
        .parent()
        .ok_or_else(|| "Choose a folder for the sketch.".to_string())?;
    Ok(sketch::create(
        parent,
        name.strip_suffix(".ino").unwrap_or(name),
        EMPTY,
    )?)
}

#[tauri::command(async)]
fn save_file(folder: PathBuf, name: String, text: String) -> Result<()> {
    Ok(sketch::save(&folder, &name, &text)?)
}

#[tauri::command(async)]
fn connect(
    bench: App,
    port: String,
    source: String,
    speed: Option<u32>,
    format: Option<Format>,
    on_batch: Channel<Batch>,
) -> Result<u32> {
    bench.connect(&port, &source, speed, format, move |batch| on_batch.send(batch).is_ok())
}

#[tauri::command(async)]
fn disconnect(bench: App) {
    bench.disconnect();
}

#[tauri::command(async)]
fn send(bench: App, text: String) -> Result<()> {
    bench.send(&text)
}

#[tauri::command]
async fn compile(bench: App<'_>, work: Work, background: bool, on_step: Channel<Step>) -> Result<Option<Compiled>> {
    bench
        .compile(&work, background, move |step| drop(on_step.send(step)))
        .await
}

#[tauri::command]
async fn upload(bench: App<'_>, work: Work, on_step: Channel<Step>) -> Result<Uploaded> {
    bench.upload(&work, move |step| drop(on_step.send(step))).await
}

/// Runs the simulated board. It needs no compiler, so the app can be tried without one.
#[tauri::command]
async fn simulate(bench: App<'_>, on_step: Channel<Step>) -> Result<Uploaded> {
    bench.simulate(move |step| drop(on_step.send(step))).await
}

#[tauri::command]
async fn install(bench: App<'_>, fqbn: String, on_step: Channel<Install>) -> Result<()> {
    bench.install(&fqbn, move |step| drop(on_step.send(step))).await
}

#[tauri::command(async)]
fn builds(bench: App, sketch: PathBuf) -> Result<Vec<Build>> {
    bench.builds(&sketch)
}

#[tauri::command]
async fn roll_back(bench: App<'_>, work: Work, id: u64, on_step: Channel<Step>) -> Result<Uploaded> {
    bench.roll_back(&work, id, move |step| drop(on_step.send(step))).await
}

#[tauri::command]
fn set_warnings(bench: App, level: String) -> Result<()> {
    Ok(bench.store.change(|s| s.warnings = level)?)
}

#[tauri::command(async)]
fn add_file(folder: PathBuf, name: String) -> Result<Sketch> {
    sketch::add_file(&folder, &name)?;
    Ok(sketch::open(&folder)?)
}

/// Every board of the installed packages.
#[tauri::command]
async fn all_boards(bench: App<'_>) -> Result<Vec<(String, String)>> {
    Ok(bench.catalog().await?.boards().await?)
}

#[tauri::command]
async fn board_details(bench: App<'_>, fqbn: String) -> Result<BoardDetails> {
    Ok(bench.catalog().await?.details(&fqbn).await?)
}

/// Without words, the libraries that are installed.
#[tauri::command]
async fn libraries(bench: App<'_>, words: String, fqbn: String) -> Result<Vec<Package>> {
    let mut catalog = bench.catalog().await?;
    Ok(if words.trim().is_empty() {
        catalog.libraries(&fqbn).await?
    } else {
        catalog.search_libraries(&words, &fqbn).await?
    })
}

#[tauri::command]
async fn board_packages(bench: App<'_>, words: String) -> Result<Vec<Package>> {
    Ok(bench.catalog().await?.search_platforms(&words).await?)
}

#[tauri::command]
async fn dependencies(bench: App<'_>, name: String, version: String) -> Result<Vec<Dependency>> {
    Ok(bench.catalog().await?.dependencies(&name, &version).await?)
}

#[tauri::command]
async fn change(bench: App<'_>, change: Change, on_step: Channel<Install>) -> Result<()> {
    bench.change(change, move |step| drop(on_step.send(step))).await
}

#[tauri::command]
async fn add_list(bench: App<'_>, url: String) -> Result<()> {
    bench.add_list(&url).await
}

#[tauri::command]
async fn examples(bench: App<'_>, fqbn: String) -> Result<Vec<Example>> {
    Ok(bench.catalog().await?.examples(&fqbn).await?)
}

#[tauri::command(async)]
fn copy_example(app: tauri::AppHandle, path: PathBuf) -> Result<Sketch> {
    let folder = app.path().app_data_dir().map_err(|e| e.to_string())?.join("sketches");
    Ok(sketch::copy(&path, &folder)?)
}

#[tauri::command]
async fn pinned(bench: App<'_>, sketch: PathBuf) -> Result<Option<Lock>> {
    if !sketch.join("sketch.yaml").is_file() {
        return Ok(None);
    }
    Ok(bench.catalog().await?.lock(&sketch).await?)
}

#[tauri::command]
async fn restore(bench: App<'_>, sketch: PathBuf, profile: String, on_step: Channel<Install>) -> Result<()> {
    bench
        .restore(&sketch, &profile, move |step| drop(on_step.send(step)))
        .await
}

#[tauri::command]
async fn pin(bench: App<'_>, work: Work, on_step: Channel<Install>) -> Result<Lock> {
    bench.pin(&work, move |step| drop(on_step.send(step))).await
}

#[tauri::command(async)]
fn unpin(sketch: PathBuf) -> Result<()> {
    Ok(Lock::remove(&sketch)?)
}

#[tauri::command]
async fn export(bench: App<'_>, work: Work) -> Result<PathBuf> {
    bench.export(&work).await
}

#[tauri::command]
async fn program(bench: App<'_>, work: Work, programmer: String) -> Result<()> {
    bench.program(&work, &programmer).await
}

#[tauri::command]
async fn burn_bootloader(bench: App<'_>, fqbn: String, programmer: String) -> Result<()> {
    bench.burn_bootloader(&fqbn, &programmer).await
}

#[tauri::command]
async fn start_language(bench: App<'_>, fqbn: String, on_message: Channel<String>) -> Result<bool> {
    bench.start_language(&fqbn, move |m| on_message.send(m).is_ok()).await
}

#[tauri::command]
async fn tell_language(bench: App<'_>, message: String) -> Result<()> {
    bench.tell_language(&message).await
}

/// Starts the app and returns when its window is closed.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            app.manage(Bench::new(app.path().app_data_dir()?));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            hello,
            remember,
            boards,
            pick_board,
            open_sketch,
            open_example,
            new_sketch,
            save_file,
            connect,
            disconnect,
            send,
            compile,
            upload,
            simulate,
            install,
            builds,
            roll_back,
            set_warnings,
            add_file,
            all_boards,
            board_details,
            libraries,
            board_packages,
            dependencies,
            change,
            add_list,
            examples,
            copy_example,
            pinned,
            restore,
            pin,
            unpin,
            export,
            program,
            burn_bootloader,
            start_language,
            tell_language
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
