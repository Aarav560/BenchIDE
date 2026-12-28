//! Builds sketches with `arduino-cli` and with our engine, in the same folder, and compares the finished programs.
//!
//! `cargo run --release -p bench-engine --example parity -- <arduino-cli> <config> <work folder> <fqbn> <sketch>...`

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use bench_engine::{Error, Folders, Job, build};

/// The files that get onto a chip.
fn programs(folder: &Path) -> HashMap<String, Vec<u8>> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    files
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            ["hex", "bin", "eep", "uf2"].contains(&p.extension().and_then(|e| e.to_str()).unwrap_or_default())
                // Made by arduino-cli itself, not by the platform, and used by nobody here.
                && !name.contains("with_bootloader")
        })
        .filter_map(|p| {
            Some((
                p.file_name()?.to_string_lossy().into_owned(),
                without_fingerprint(fs::read(&p).ok()?),
            ))
        })
        .collect()
}

/// An ESP32 program holds a hash of its debug file, where folder names differ even between two runs of arduino-cli, and
/// ends with a checksum and a hash of all that. Those bytes become zero, and no others.
fn without_fingerprint(mut bytes: Vec<u8>) -> Vec<u8> {
    for start in [0, 0x10000] {
        // The magic number of an image, and that of the description that holds the hash.
        let app =
            bytes.get(start) == Some(&0xE9) && bytes.get(start + 32..start + 36) == Some(&[0x32, 0x54, 0xCD, 0xAB]);
        if app {
            bytes[start + 0xB0..start + 0xD0].fill(0);
            let end = bytes.iter().rposition(|b| *b != 0xFF).map_or(0, |n| n + 1);
            let end = if start == 0 { bytes.len() } else { end };
            bytes[end.saturating_sub(33)..end].fill(0);
        }
    }
    bytes
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [cli, config, work, fqbn, sketches @ ..] = &arguments[..] else {
        eprintln!("parity <arduino-cli> <config> <work folder> <fqbn> <sketch>...");
        std::process::exit(2);
    };
    let folders = Folders::find().expect("a home folder");
    let (mut same, mut bad, mut both_fail, mut better) = (0, 0, 0, 0);
    let mut seconds = (0.0, 0.0);
    for sketch in sketches {
        let folder = PathBuf::from(work).join("build");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("a work folder");
        let began = Instant::now();
        let theirs = Command::new(cli)
            .args(["--config-file", config, "compile", "-b", fqbn, "--build-path"])
            .arg(&folder)
            .arg(std::path::absolute(sketch).expect("a path"))
            .current_dir(&folder)
            .output()
            .expect("arduino-cli starts");
        let cli_time = began.elapsed().as_secs_f64();
        let expected = programs(&folder);
        let _ = fs::remove_dir_all(&folder);
        if !theirs.status.success() {
            let text = String::from_utf8_lossy(&theirs.stderr);
            println!("    {}", text.lines().take(3).collect::<Vec<_>>().join("\n    "));
        }
        let job = Job {
            sketch: sketch.into(),
            fqbn: fqbn.clone(),
            cache: PathBuf::from(work).join("cache"),
            folder: Some(folder.clone()),
            ..Job::default()
        };
        let began = Instant::now();
        let ours = build(&folders, &job, &AtomicBool::new(false), &|_| {});
        let our_time = began.elapsed().as_secs_f64();
        let name = sketch.rsplit('/').next().unwrap_or(sketch);
        match (theirs.status.success(), &ours) {
            (true, Ok(_)) => {
                let found = programs(&folder);
                let different: Vec<_> = expected.keys().filter(|k| expected.get(*k) != found.get(*k)).collect();
                if different.is_empty() && !expected.is_empty() {
                    same += 1;
                    seconds = (seconds.0 + cli_time, seconds.1 + our_time);
                    println!("same       {name}  {cli_time:.1}s / {our_time:.1}s");
                } else {
                    bad += 1;
                    println!("DIFFERENT  {name}  {different:?}");
                }
            }
            (true, Err(e)) => {
                bad += 1;
                let text = match e {
                    Error::Sketch { output, .. } => output.lines().take(12).collect::<Vec<_>>().join("\n    "),
                    other => other.to_string(),
                };
                println!("ONLY OURS FAILS  {name}\n    {text}");
            }
            (false, Err(e)) => {
                if let Error::Sketch { diagnostics, .. } = e {
                    println!(
                        "    ours: {:?}",
                        diagnostics.iter().find(|d| d.error).map(|d| &d.message)
                    );
                }
                both_fail += 1;
                println!("both fail  {name}");
            }
            (false, Ok(_)) => {
                better += 1;
                println!("only arduino-cli fails  {name}");
            }
        }
    }
    println!("{same} the same, {bad} wrong, {both_fail} fail in both, {better} fail only in arduino-cli");
    println!("time: arduino-cli {:.1}s, ours {:.1}s", seconds.0, seconds.1);
    std::process::exit(i32::from(bad > 0));
}
