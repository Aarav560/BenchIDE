//! Installs boards: `cargo run -p bench-engine --example install -- <platform> [version]`.

use bench_engine::Config;
use bench_engine::store::Store;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let store = Store::new(Config::find(None).expect("a home folder"));
    let mut last = String::new();
    let result = store.install_platform(&arguments[0], arguments.get(1).map_or("", |v| v), &mut |s| {
        if s.label != last {
            println!("{}", s.label);
            last = s.label;
        }
    });
    if let Err(e) = result {
        println!("{e}");
        std::process::exit(1);
    }
}
