//! The commands the window can call. Each one only passes its request on to [`bench::Bench`].

mod bench;
mod boards;
mod feed;
mod settings;
mod sketch;

use std::path::PathBuf;

use bench::{Bench, Compiled, Problem, Step, Uploaded, Work};
use bench_build::Install;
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
}

#[tauri::command]
fn hello(bench: App) -> Hello {
    Hello {
        ui: bench.store.get().ui,
        known: boards::KNOWN.to_vec(),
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
fn connect(bench: App, port: String, source: String, format: Option<Format>, on_batch: Channel<Batch>) -> Result<u32> {
    bench.connect(&port, &source, format, move |batch| on_batch.send(batch).is_ok())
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
            roll_back
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
