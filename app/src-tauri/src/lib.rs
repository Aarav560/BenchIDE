//! The commands the window can call. Each one only passes its request on to [`bench::Bench`].

mod bench;
mod boards;
mod claude;
mod feed;
mod leave;
mod mcp;
mod panels;
mod settings;
mod sketch;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use bench::{Bench, Change, Compiled, Problem, Step, Uploaded, Work};
use bench_build::{BoardDetails, Dependency, Example, Install, Lock, Package, Sought};
use bench_elf::{Crash, Memory};
use bench_stream::Format;
use bench_upload::Build;
use boards::Board;
use feed::Batch;
use mcp::{Assistant, Call};
use panels::Panel;
use serde::Serialize;
use sketch::Sketch;
use tauri::ipc::Channel;
use tauri::{Manager, State};

/// The sketches that belong to the example modules. `radar` is also what a first start opens.
static EXAMPLES: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/examples-sketches");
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
    bench.list_boards()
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
fn open_example(app: tauri::AppHandle, name: Option<String>) -> Result<Sketch> {
    let name = name.as_deref().unwrap_or("radar");
    let text = EXAMPLES
        .get_file(format!("{name}/{name}.ino"))
        .and_then(|f| f.contents_utf8())
        .ok_or_else(|| format!("There is no example called {name}."))?;
    let folder = app.path().app_data_dir().map_err(|e| e.to_string())?.join("sketches");
    Ok(match sketch::open(&folder.join(name)) {
        Ok(sketch) => sketch,
        Err(_) => sketch::create(&folder, name, text)?,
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
fn disconnect(bench: App, port: String) {
    bench.disconnect(&port);
}

#[tauri::command(async)]
fn send(bench: App, port: String, text: String) -> Result<()> {
    bench.send(&port, &text)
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
async fn simulate(bench: App<'_>, port: String, on_step: Channel<Step>) -> Result<Uploaded> {
    bench.simulate(&port, move |step| drop(on_step.send(step))).await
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

/// Takes an `.ino` file out of a sketch and makes it a sketch of its own, next to the old one.
#[tauri::command(async)]
fn split_sketch(folder: PathBuf, name: String) -> Result<Sketch> {
    Ok(sketch::split(&folder, &name)?)
}

/// Makes a sketch from an `.ino` file that is in no folder of its name.
#[tauri::command(async)]
fn adopt_sketch(path: PathBuf) -> Result<Sketch> {
    let parent = path.parent().ok_or_else(|| "That is not a sketch.".to_string())?;
    Ok(sketch::adopt(&path, parent)?)
}

#[tauri::command(async)]
fn copy_sketch(folder: PathBuf, path: PathBuf) -> Result<Sketch> {
    Ok(sketch::copy_to(&folder, &path)?)
}

/// Every board of the installed packages.
#[tauri::command]
async fn all_boards(bench: App<'_>) -> Result<Vec<(String, String)>> {
    Ok(bench.catalog()?.boards().await?)
}

#[tauri::command]
async fn board_details(bench: App<'_>, fqbn: String) -> Result<BoardDetails> {
    Ok(bench.catalog()?.details(&fqbn).await?)
}

/// Without words, the libraries that are installed.
#[tauri::command]
async fn libraries(bench: App<'_>, words: String, fqbn: String) -> Result<Vec<Package>> {
    let catalog = bench.catalog()?;
    Ok(if words.trim().is_empty() {
        catalog.libraries(&fqbn).await?
    } else {
        catalog.search_libraries(&words, &fqbn).await?
    })
}

/// Libraries for headers that a build did not find.
#[tauri::command]
async fn find_headers(bench: App<'_>, headers: Vec<String>, fqbn: String) -> Result<Vec<Sought>> {
    Ok(bench.catalog()?.find_headers(headers, &fqbn).await?)
}

#[tauri::command]
async fn board_packages(bench: App<'_>, words: String) -> Result<Vec<Package>> {
    Ok(bench.catalog()?.search_platforms(&words).await?)
}

#[tauri::command]
async fn dependencies(bench: App<'_>, name: String, version: String) -> Result<Vec<Dependency>> {
    Ok(bench.catalog()?.dependencies(&name, &version).await?)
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
    Ok(bench.catalog()?.examples(&fqbn).await?)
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
    Ok(bench.catalog()?.lock(&sketch).await?)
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
async fn burn_bootloader(bench: App<'_>, port: String, fqbn: String, programmer: String) -> Result<()> {
    bench.burn_bootloader(&port, &fqbn, &programmer).await
}

#[tauri::command]
async fn start_language(bench: App<'_>, fqbn: String, sketch: PathBuf, on_message: Channel<String>) -> Result<bool> {
    bench
        .start_language(&fqbn, &sketch, move |m| on_message.send(m).is_ok())
        .await
}

#[tauri::command]
async fn tell_language(bench: App<'_>, message: String) -> Result<()> {
    bench.tell_language(&message).await
}

#[tauri::command(async)]
fn record(bench: App, port: String, path: PathBuf) -> Result<()> {
    bench.record(&port, &path)
}

#[tauri::command]
fn stop_recording(bench: App, port: String) {
    bench.stop_recording(&port);
}

/// Returns the name of the port that plays the recording.
#[tauri::command(async)]
fn replay(bench: App, path: PathBuf) -> Result<String> {
    bench.replay(&path)
}

/// Writes text to a file the user chose in a dialog.
#[tauri::command(async)]
fn save_text(path: PathBuf, text: String) -> Result<()> {
    std::fs::write(&path, text).map_err(|e| format!("{} was not saved: {e}", path.display()).into())
}

/// Reads a source file outside the sketch, such as a library's header, to show where something is defined.
#[tauri::command(async)]
fn read_source(path: PathBuf) -> Result<String> {
    Ok(sketch::read(&path)?)
}

#[tauri::command(async)]
fn panels(bench: App) -> Vec<Panel> {
    panels::list(&bench.store)
}

#[tauri::command(async)]
fn add_panel(bench: App, path: PathBuf) -> Result<String> {
    Ok(panels::add(&bench.store, bench.data(), &path)?)
}

#[tauri::command(async)]
fn remove_panel(bench: App, id: String) -> Result<()> {
    Ok(panels::remove(&bench.store, bench.data(), &id)?)
}

#[tauri::command(async)]
fn create_panel(bench: App, path: PathBuf) -> Result<PathBuf> {
    let id = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let parent = path
        .parent()
        .ok_or_else(|| "Choose a folder for the panel.".to_string())?;
    Ok(panels::create(&bench.store, parent, id, id, None)?)
}

#[tauri::command(async)]
fn allow_panel(bench: App, id: String, permission: String) -> Result<()> {
    Ok(panels::allow(&bench.store, &id, &permission)?)
}

#[tauri::command(async)]
fn panel_stamp(bench: App, id: String) -> u64 {
    panels::stamp(&bench.store, &id)
}

/// Panels that installed libraries bring along. They are offered and never added by themselves.
#[tauri::command]
async fn library_panels(bench: App<'_>) -> Result<Vec<(String, PathBuf)>> {
    let folders = bench.catalog()?.library_folders().await?;
    let with = |(name, folder): (String, PathBuf)| {
        let folder = folder.join("extras").join("panel");
        folder.join("panel.json").is_file().then_some((name, folder))
    };
    Ok(folders.into_iter().filter_map(with).collect())
}

#[tauri::command(async)]
fn tile(bench: App, z: u32, x: u32, y: u32) -> Result<tauri::ipc::Response> {
    Ok(tauri::ipc::Response::new(panels::tile(bench.data(), z, x, y)?))
}

/// Shows one view in a window of its own. It gets its data from the main window.
#[tauri::command]
async fn pop_out(app: tauri::AppHandle, query: String, title: String) -> Result<()> {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let label = format!("view-{}", COUNT.fetch_add(1, Ordering::Relaxed));
    let url = tauri::WebviewUrl::App(format!("index.html?{query}").into());
    // Windows wants the same arguments for every window of a program.
    let main = &app.config().app.windows[0];
    tauri::WebviewWindowBuilder::new(&app, label, url)
        .additional_browser_args(main.additional_browser_args.as_deref().unwrap_or_default())
        .title(title)
        .inner_size(560.0, 560.0)
        .min_inner_size(280.0, 220.0)
        .background_color(tauri::window::Color(13, 13, 14, 255))
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Lets an assistant on this computer in, until the app closes. Its calls go to the window.
#[tauri::command(async)]
fn open_assistant(bench: App, assistant: State<Assistant>, on_call: Channel<Call>) -> Result<()> {
    Ok(assistant.open(bench.data(), move |call| on_call.send(call).is_ok())?)
}

#[tauri::command(async)]
fn close_assistant(assistant: State<Assistant>) {
    assistant.close();
}

#[tauri::command]
fn answer_assistant(assistant: State<Assistant>, id: u64, ok: bool, text: String) {
    assistant.answer(id, ok, text);
}

/// Creates a panel that an assistant wrote. It gets no permissions, and the user has to open it.
#[tauri::command(async)]
fn write_panel(bench: App, id: String, name: String, code: String) -> Result<PathBuf> {
    let parent = bench.data().join("my-panels");
    Ok(panels::create(&bench.store, &parent, &id, &name, Some(&code))?)
}

/// Saves what the module creator made. False if the module's file was changed by hand and nothing was written.
#[tauri::command(async)]
fn save_module(
    bench: App,
    manifest: panels::Manifest,
    code: String,
    before: Option<String>,
    fresh: bool,
    example: bool,
) -> Result<bool> {
    // An example belongs to the app and goes away with its files when it is removed.
    let parent = bench.data().join(if example { "panels" } else { "my-panels" });
    Ok(panels::save(
        &bench.store,
        &parent,
        &manifest,
        &code,
        before.as_deref(),
        fresh,
    )?)
}

/// Writes a module into one zip file, to pass it on.
#[tauri::command(async)]
fn share_module(bench: App, id: String, path: PathBuf) -> Result<()> {
    Ok(panels::share(&bench.store, &id, &path)?)
}

/// Where this program is, for the settings of an assistant.
#[tauri::command]
fn program_path() -> String {
    std::env::current_exe().unwrap_or_default().display().to_string()
}

/// Whether Claude Desktop is here and knows this program: `missing`, `off` or `on`.
#[tauri::command(async)]
fn claude_desktop() -> &'static str {
    claude::state(&claude::places(), &program_path())
}

#[tauri::command(async)]
fn connect_claude(on: bool) -> Result<()> {
    Ok(claude::set(&claude::places(), on.then(program_path).as_deref())?)
}

#[tauri::command(async)]
fn decode_crash(bench: App, sketch: PathBuf, fqbn: String, port: String, text: String) -> Result<Option<Crash>> {
    bench.decode_crash(&sketch, &fqbn, &port, &text)
}

/// What fills the memory of the last build.
#[tauri::command]
async fn memory(bench: App<'_>, work: Work) -> Result<Memory> {
    bench.memory(&work).await
}

/// Passes an assistant's calls on to the running app. This is what `--mcp` starts.
pub fn relay() -> std::result::Result<(), String> {
    mcp::relay(data_folder().ok_or("There is no folder for the app's data.")?)
}

fn data_folder() -> Option<PathBuf> {
    let context: tauri::Context = tauri::generate_context!();
    Some(dirs::data_dir()?.join(&context.config().identifier))
}

/// Tidies up before an uninstall, and copies the user's work when the data is about to be deleted.
/// Returns 0 when there was nothing to keep, 10 when it was copied, and 1 when that failed.
pub fn before_uninstall(keep_work: bool) -> i32 {
    // Only if Claude Desktop starts this very program: another copy may still be in use.
    let places: Vec<_> = claude::places()
        .into_iter()
        .filter(|p| claude::state(std::slice::from_ref(p), &program_path()) == "on")
        .collect();
    if !places.is_empty() {
        let _ = claude::set(&places, None);
    }
    if !keep_work {
        return 0;
    }
    match data_folder()
        .zip(dirs::document_dir())
        .map(|(data, documents)| leave::keep_work(&data, &documents))
    {
        Some(Ok(None)) => 0,
        Some(Ok(Some(_))) => 10,
        _ => 1,
    }
}

/// Where the app keeps its data, and whether it was installed or runs from the zip.
#[tauri::command]
fn installation() -> (bool, String) {
    let data = data_folder().unwrap_or_default().display().to_string();
    (
        std::env::current_exe().is_ok_and(|p| leave::uninstaller(&p).is_some()),
        data,
    )
}

/// Starts the uninstaller, which asks again itself.
#[tauri::command]
fn uninstall() -> Result<()> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let uninstaller =
        leave::uninstaller(&program).ok_or_else(|| "This copy of the app was not installed.".to_string())?;
    std::process::Command::new(uninstaller)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Starts the app and returns when its window is closed.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("panel", |context, request| {
            panels::serve(&context.app_handle().state::<Bench>().store, request.uri().path())
        })
        .on_window_event(|window, event| {
            // Views in windows of their own live off the main window, so they go with it.
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .setup(|app| {
            app.manage(Bench::new(app.path().app_data_dir()?));
            app.manage(Assistant::default());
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
            split_sketch,
            adopt_sketch,
            copy_sketch,
            all_boards,
            board_details,
            libraries,
            find_headers,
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
            record,
            stop_recording,
            replay,
            save_text,
            read_source,
            panels,
            add_panel,
            remove_panel,
            create_panel,
            allow_panel,
            panel_stamp,
            library_panels,
            tile,
            pop_out,
            open_assistant,
            close_assistant,
            answer_assistant,
            write_panel,
            save_module,
            share_module,
            program_path,
            claude_desktop,
            connect_claude,
            installation,
            uninstall,
            decode_crash,
            memory,
            start_language,
            tell_language
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
