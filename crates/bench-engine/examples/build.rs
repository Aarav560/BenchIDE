//! Builds one sketch: `cargo run -p bench-engine --example build -- <fqbn> <sketch>`.

use std::sync::atomic::AtomicBool;

use bench_engine::{Error, Folders, Job, build, cache};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [fqbn, sketch] = &arguments[..] else {
        eprintln!("build <fqbn> <sketch>");
        std::process::exit(2);
    };
    let folders = Folders::find().expect("a home folder");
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
