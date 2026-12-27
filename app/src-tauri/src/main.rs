// No console window beside the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // An assistant starts the program this way and talks to it over its input and output.
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        if let Err(e) = bench_app::relay() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    bench_app::run();
}
