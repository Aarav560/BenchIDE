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
    // The uninstaller asks for this before it deletes anything.
    if std::env::args().nth(1).as_deref() == Some("--before-uninstall") {
        std::process::exit(bench_app::before_uninstall(
            std::env::args().any(|a| a == "--keep-work"),
        ));
    }
    bench_app::run();
}
