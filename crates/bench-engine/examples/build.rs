//! Builds one sketch: `cargo run -p bench-engine --example build -- <fqbn> <sketch> [profile]`.

use std::sync::atomic::AtomicBool;

use bench_engine::store::Store;
use bench_engine::{Config, Error, Job, build, cache};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [fqbn, sketch, profile @ ..] = &arguments[..] else {
        eprintln!("build <fqbn> <sketch> [profile]");
        std::process::exit(2);
    };
    let store = Store::new(Config::find(None).expect("a home folder"));
    let folders = match profile.first() {
        Some(name) => store
            .pinned(sketch.as_ref(), name, &cache().expect("a cache folder"), &mut |s| {
                eprintln!("{}", s.label)
            })
            .unwrap_or_else(|e| panic!("{e}")),
        None => store.folders().clone(),
    };
    let job = Job {
        sketch: sketch.into(),
        fqbn: fqbn.clone(),
        cache: cache().expect("a cache folder"),
        ..Job::default()
    };
    match build(&folders, &job, &AtomicBool::new(false), &|_| {}) {
        Ok(built) => {
            println!("{}", built.folder.display());
            built
                .sections
                .iter()
                .for_each(|s| println!("{}: {} of {}", s.name, s.size, s.max));
        }
        Err(e) => {
            println!("{e}");
            if let Error::Sketch { output, .. } = e {
                println!("{output}");
            }
            std::process::exit(1);
        }
    }
}
