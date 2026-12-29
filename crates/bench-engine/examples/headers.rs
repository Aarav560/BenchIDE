//! Shows which libraries would be offered for missing headers: `cargo run --example headers -- <fqbn> <header>…`.

use bench_engine::Config;
use bench_engine::store::Store;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let fqbn = arguments.next().expect("a board");
    let store = Store::new(Config::find(None).expect("a home folder"));
    let headers: Vec<String> = arguments.collect();
    for s in store.find_headers(&headers, &fqbn).unwrap_or_else(|e| panic!("{e}")) {
        let names: Vec<_> = s
            .libraries
            .iter()
            .map(|l| {
                if l.fits {
                    l.name.clone()
                } else {
                    format!("({})", l.name)
                }
            })
            .collect();
        println!(
            "{}{} {:?} {}",
            s.header,
            if s.sure { "" } else { "?" },
            s.boards,
            names.join(" | ")
        );
    }
}
