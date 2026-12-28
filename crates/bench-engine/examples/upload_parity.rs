//! Compares our upload commands with those of `arduino-cli`. Nothing is uploaded: the board packages must be copies whose
//! tools only write down how they were started.
//!
//! `upload_parity <arduino-cli> <data folder> <build folder> <log folder> [part/parts]`

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::{env, fs};

use bench_engine::upload::{Action, Port, Tools};
use bench_engine::{Config, Folders, store::Store};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [cli, data, build, logs, rest @ ..] = args.as_slice() else {
        eprintln!("upload_parity <arduino-cli> <data folder> <build folder> <log folder> [part/parts]");
        return;
    };
    let part = rest.first().and_then(|p| p.split_once('/')).unwrap_or(("0", "1"));
    let (part, parts): (usize, usize) = (part.0.parse().unwrap(), part.1.parse().unwrap());
    let at = Folders {
        data: data.into(),
        user: Path::new(data).join("user"),
        pins: None,
    };
    let store = Store::new(Config {
        folders: at.clone(),
        downloads: Path::new(data).join("staging"),
        lists: Vec::new(),
        proxy: String::new(),
    });
    let log = Path::new(logs).join(format!("{part}.log"));

    // Every kind of board once with its bootloader, and every programmer of every platform once.
    let mut asked: BTreeMap<(String, String, String), (String, Vec<&str>)> = BTreeMap::new();
    for (fqbn, _) in store.boards() {
        let Ok(details) = store.details(&fqbn) else { continue };
        let platform = fqbn.split(':').take(2).collect::<Vec<_>>().join(":");
        let p = &details.properties;
        let kind = format!(
            "{} {} {} {}",
            p.text("upload.tool.default"),
            p.text("upload.protocol"),
            p.text("build.mcu"),
            p.text("bootloader.file")
        );
        asked
            .entry((platform.clone(), kind.clone(), String::new()))
            .or_insert((fqbn.clone(), vec!["upload"]));
        for (programmer, _) in details.programmers {
            asked
                .entry((platform.clone(), p.text("build.mcu").into(), programmer))
                .or_insert((fqbn.clone(), vec!["program", "burn"]));
        }
    }
    let (mut same, mut different, mut refused) = (0, 0, 0);
    for (n, ((_, _, programmer), (fqbn, actions))) in asked.iter().enumerate() {
        if n % parts != part {
            continue;
        }
        for action in actions {
            let _ = fs::remove_file(&log);
            let mut command = Command::new(cli);
            command.args([
                if *action == "burn" { "burn-bootloader" } else { "upload" },
                "--verify",
                "-b",
                fqbn,
                "-p",
                "/dev/ttyACM7",
                "--discovery-timeout",
                "1ms",
            ]);
            if *action != "burn" {
                command.args(["--input-dir", build]);
            }
            if !programmer.is_empty() {
                command.args(["--programmer", programmer]);
            }
            // Asked once; delete the log folder to ask again.
            let known = Path::new(logs).join(format!("{fqbn} {action} {programmer}").replace(':', "-"));
            if !known.exists() {
                let out = command
                    .env("ARDUINO_DIRECTORIES_DATA", data)
                    .env("BENCH_LOG", &log)
                    .output()
                    .expect("arduino-cli starts");
                let answer = if out.status.success() {
                    fs::read_to_string(&log).unwrap_or_default()
                } else {
                    format!("!{}", String::from_utf8_lossy(&out.stderr).trim())
                };
                fs::write(&known, answer).expect("the log folder can be written");
            }
            let theirs = fs::read_to_string(&known).unwrap_or_default();
            let port = Port {
                address: "/dev/ttyACM7".into(),
                ..Port::default()
            };
            let steps = match *action {
                "upload" => vec![Action::Upload],
                "program" => vec![Action::Program],
                _ => vec![Action::Erase, Action::Bootloader],
            };
            let _ = fs::remove_file(&log);
            let ours = Tools::new(&at, fqbn, Some(programmer.as_str()).filter(|p| !p.is_empty())).and_then(|tools| {
                let all: Result<Vec<_>, _> = steps
                    .iter()
                    .map(|s| tools.command(*s, &port, Path::new(build), "x.ino"))
                    .collect();
                Ok(all?.into_iter().flatten().collect::<Vec<_>>())
            });
            let problem = ours.as_ref().err().map(ToString::to_string).unwrap_or_default();
            let mut started = true;
            for command in ours.iter().flatten() {
                started &= Command::new(&command[0])
                    .args(&command[1..])
                    .env("BENCH_LOG", &log)
                    .status()
                    .is_ok_and(|s| s.success());
            }
            let mine = fs::read_to_string(&log).unwrap_or_default();
            let good = !theirs.starts_with('!');
            if !good && (ours.is_err() || !started) {
                refused += 1;
                println!("refused {fqbn} {action} {programmer}: {} / {problem}", theirs.trim());
            } else if good && ours.is_ok() && mine == theirs {
                same += 1;
            } else {
                different += 1;
                println!("--- {fqbn} {action} {programmer}\ntheirs: {theirs}\nours: {mine}{problem}");
            }
        }
    }
    println!("{same} the same, {different} different, {refused} refused by both");
}
