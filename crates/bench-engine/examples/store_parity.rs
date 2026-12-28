//! Compares what we say about boards and libraries with what `arduino-cli` says, and what both install.
//!
//! `store_parity <arduino-cli> <arduino-cli.yaml> ask` compares answers, `… install <folder>` compares installations.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use bench_engine::store::Store;
use bench_engine::{Config, Folders};
use serde_json::Value;

type Set = BTreeSet<String>;

struct Cli {
    program: String,
    config: PathBuf,
}

impl Cli {
    fn run(&self, args: &[&str]) -> Result<Value, String> {
        let out = Command::new(&self.program)
            .arg("--config-file")
            .arg(&self.config)
            .arg("--json")
            .args(args)
            .output();
        let out = out.map_err(|e| e.to_string())?;
        let json: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        if out.status.success() {
            Ok(json)
        } else {
            Err(json["error"].to_string() + &String::from_utf8_lossy(&out.stderr))
        }
    }
}

#[derive(Default)]
struct Count {
    same: AtomicUsize,
    different: AtomicUsize,
}

impl Count {
    fn check(&self, what: &str, ours: &Set, theirs: &Set) {
        if ours == theirs {
            self.same.fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.different.fetch_add(1, Ordering::Relaxed);
        let some = |a: &Set, b: &Set| a.difference(b).take(4).cloned().collect::<Vec<_>>();
        println!(
            "DIFFERENT {what}\n  only ours   {:?}\n  only theirs {:?}",
            some(ours, theirs),
            some(theirs, ours)
        );
    }
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

/// Runs `act` for every item, a few at a time.
fn each<T: Sync>(items: &[T], act: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    act(item);
                }
            });
        }
    });
}

fn ask(cli: &Cli, store: &Store) {
    let count = Count::default();
    let boards = store.boards();
    let theirs = cli.run(&["board", "listall"]).expect("board listall");
    count.check(
        "boards",
        &boards.iter().map(|(id, name)| format!("{id} {name}")).collect(),
        &list(&theirs, "boards")
            .iter()
            .map(|b| format!("{} {}", s(b, "fqbn"), s(b, "name")))
            .collect(),
    );

    let theirs = cli.run(&["core", "search"]).expect("core search");
    let mut ours = Set::new();
    for id in list(&theirs, "platforms").iter().map(|p| s(p, "id")) {
        let found = store.search_platforms(id).into_iter().find(|p| p.id == id);
        ours.extend(found.map(|p| {
            format!(
                "{id} [{}] {} {:?}",
                p.installed,
                p.fits,
                p.versions.iter().cloned().collect::<Set>()
            )
        }));
    }
    let theirs = list(&theirs, "platforms").iter().map(|p| {
        let releases: BTreeMap<String, Value> = serde_json::from_value(p["releases"].clone()).unwrap_or_default();
        let latest = releases
            .get(s(p, "latest_version"))
            .is_some_and(|r| r["compatible"] == true);
        format!(
            "{} [{}] {latest} {:?}",
            s(p, "id"),
            s(p, "installed_version"),
            releases.keys().cloned().collect::<Set>()
        )
    });
    count.check("platforms", &ours, &theirs.collect());

    // Some boards of every platform.
    let mut picked: Vec<String> = Vec::new();
    for platform in store.platforms() {
        let all: Vec<_> = boards
            .iter()
            .filter(|(id, _)| id.starts_with(&format!("{}:", platform.id())))
            .collect();
        picked.extend(all.iter().step_by((all.len() / 10).max(1)).map(|(id, _)| id.clone()));
    }
    println!("{} boards in detail", picked.len());
    each(&picked, |fqbn| {
        let ours: Set = match store.details(fqbn) {
            Ok(d) => {
                let menus = d.options.iter().enumerate();
                let options =
                    menus.flat_map(|(n, o)| o.values.iter().map(move |v| format!("{n} {} {} {v:?}", o.id, o.label)));
                options.chain(d.programmers.iter().map(|p| format!("{p:?}"))).collect()
            }
            Err(e) => [e.to_string()].into(),
        };
        let theirs: Set = match cli.run(&["board", "details", "-b", fqbn]) {
            Ok(d) => {
                let menus = list(&d, "config_options").iter().enumerate();
                let options = menus.flat_map(|(n, o)| {
                    list(o, "values").iter().map(move |v| {
                        let value = (
                            s(v, "value").to_string(),
                            s(v, "value_label").to_string(),
                            v["selected"] == true,
                        );
                        format!("{n} {} {} {value:?}", s(o, "option"), s(o, "option_label"))
                    })
                });
                options
                    .chain(
                        list(&d, "programmers")
                            .iter()
                            .map(|p| format!("{:?}", (s(p, "id"), s(p, "name")))),
                    )
                    .collect()
            }
            Err(e) => [e].into(),
        };
        count.check(fqbn, &ours, &theirs);
    });

    for fqbn in ["arduino:avr:uno", "esp32:esp32:esp32"] {
        let ours = store
            .examples(fqbn)
            .into_iter()
            .map(|e| format!("{} {}", e.library, e.path.display()));
        let theirs = cli.run(&["lib", "examples", "-b", fqbn]).expect("lib examples");
        let theirs = list(&theirs, "examples").iter().flat_map(|e| {
            let name = s(&e["library"], "name").to_string();
            list(e, "examples")
                .iter()
                .map(move |p| format!("{name} {}", p.as_str().unwrap_or_default()))
        });
        count.check(&format!("examples for {fqbn}"), &ours.collect(), &theirs.collect());
    }

    for words in ["servo", "adafruit gfx", "wifi manager", "bme280", "FastLED"] {
        let ours = store.search_libraries(words, "arduino:avr:uno").expect("search");
        let theirs = cli
            .run(&["lib", "search", words, "--omit-releases-details"])
            .expect("lib search");
        let theirs: BTreeMap<&str, &Value> = list(&theirs, "libraries").iter().map(|l| (s(l, "name"), l)).collect();
        let missing: Set = ours
            .iter()
            .filter(|p| !theirs.contains_key(p.id.as_str()))
            .map(|p| p.id.clone())
            .collect();
        println!(
            "search {words}: {} ours (at most 60), {} theirs, only ours {missing:?}",
            ours.len(),
            theirs.len()
        );
        for p in ours.iter().filter(|p| theirs.contains_key(p.id.as_str())) {
            let their = theirs[p.id.as_str()];
            let versions = list(their, "available_versions")
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            count.check(
                &format!("versions of {}", p.id),
                &p.versions.iter().cloned().collect(),
                &versions,
            );
        }
    }

    // Every so many of the libraries that need others.
    let mut needy: Vec<String> = Vec::new();
    let index = fs::read(cli.config.with_file_name("needy.txt")).unwrap_or_default();
    needy.extend(String::from_utf8_lossy(&index).lines().map(String::from));
    println!("{} libraries with dependencies", needy.len());
    each(&needy, |line| {
        let (name, version) = line.split_once('\t').unwrap_or((line, ""));
        let ours = store.dependencies(name, version);
        let theirs = cli.run(&["lib", "deps", &format!("{name}@{version}")]);
        let (ours, theirs): (Set, Set) = match (ours, theirs) {
            (Ok(ours), Ok(theirs)) => (
                ours.iter().map(|d| format!("{} {}", d.name, d.needed)).collect(),
                list(&theirs, "dependencies")
                    .iter()
                    .map(|d| format!("{} {}", s(d, "name"), s(d, "version_required")))
                    .collect(),
            ),
            (Err(_), Err(_)) => (Set::new(), Set::new()),
            (Err(e), Ok(_)) => ([e.to_string()].into(), Set::new()),
            (Ok(_), Err(e)) => (Set::new(), [e].into()),
        };
        count.check(&format!("dependencies of {name} {version}"), &ours, &theirs);
    });
    println!("{:?} same, {:?} different", count.same, count.different);
}

/// Every file with its content's hash, and whether it can be run. Empty folders do not count.
fn tree(root: &Path) -> Set {
    let mut found = Set::new();
    let mut look = vec![root.to_path_buf()];
    while let Some(folder) = look.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap_or(&path).display().to_string();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_symlink() {
                found.insert(format!(
                    "{name} -> {}",
                    fs::read_link(&path).unwrap_or_default().display()
                ));
            } else if meta.is_dir() {
                look.push(path);
            } else {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut hash = DefaultHasher::new();
                fs::read(&path).unwrap_or_default().hash(&mut hash);
                #[cfg(unix)]
                let mode = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
                #[cfg(not(unix))]
                let mode = false;
                found.insert(format!("{name} {:x} {mode}", hash.finish()));
            }
        }
    }
    found
}

fn install(program: &str, folder: &Path, proxy: &str) {
    let count = Count::default();
    let at = |side: &str| Folders {
        data: folder.join(side).join("data"),
        user: folder.join(side).join("user"),
        pins: None,
    };
    let (ours, theirs) = (at("ours"), at("theirs"));
    let config = folder.join("theirs.yaml");
    fs::create_dir_all(folder).expect("folder");
    let text = format!(
        "directories:\n  data: {}\n  user: {}\nnetwork:\n  proxy: {proxy}\nlibrary:\n  enable_unsafe_install: true\n",
        theirs.data.display(),
        theirs.user.display()
    );
    fs::write(&config, text).expect("config");
    let cli = Cli {
        program: program.into(),
        config,
    };
    let store = Store::new(Config {
        downloads: ours.data.join("staging"),
        folders: ours.clone(),
        lists: Vec::new(),
        proxy: proxy.into(),
    });
    let quiet = &mut |_| {};
    store.update(quiet).expect("our update");
    cli.run(&["core", "update-index"]).expect("their update");
    cli.run(&["lib", "update-index"]).expect("their update");
    let compare = |what: &str| {
        for (part, a, b) in [
            ("libraries", ours.user.join("libraries"), theirs.user.join("libraries")),
            (
                "packages",
                ours.data.join("packages/arduino"),
                theirs.data.join("packages/arduino"),
            ),
        ] {
            let (a, b) = (tree(&a), tree(&b));
            // The record holds the same facts, but not in the same order.
            let plain = |t: Set| t.into_iter().filter(|l| !l.contains("installed.json")).collect::<Set>();
            println!("{what}: {} entries in {part}", a.len());
            count.check(&format!("{part} after {what}"), &plain(a), &plain(b));
        }
    };
    for name in ["package_index.json", "library_index.json"] {
        let same = fs::read(ours.data.join(name)).ok() == fs::read(theirs.data.join(name)).ok();
        println!("{name}: {}", if same { "same" } else { "DIFFERENT" });
    }
    for (name, version) in [
        ("SD", "1.2.4"),
        ("SD", ""),
        ("Adafruit GFX Library", "1.11.9"),
        ("ArduinoJson", ""),
    ] {
        store.install_library(name, version, quiet).expect(name);
        let wanted = if version.is_empty() {
            name.into()
        } else {
            format!("{name}@{version}")
        };
        cli.run(&["lib", "install", &wanted]).expect(name);
    }
    compare("installing libraries");
    store.remove_library("SD").expect("remove");
    cli.run(&["lib", "uninstall", "SD"]).expect("remove");
    compare("removing one");
    for version in ["1.8.6", "1.8.7"] {
        store
            .install_platform("arduino:megaavr", version, quiet)
            .expect("platform");
        cli.run(&["core", "install", &format!("arduino:megaavr@{version}")])
            .expect("platform");
    }
    compare("installing and replacing boards");
    let record = |at: &Folders| -> Value {
        let path = at.data.join("packages/arduino/hardware/megaavr/1.8.7/installed.json");
        serde_json::from_slice(&fs::read(path).expect("record")).expect("json")
    };
    println!("records: ours {}\n", describe(&record(&ours), &record(&theirs), ""));
    let seen = cli_on(&cli, &ours, folder, proxy);
    println!("arduino-cli sees in our folders: {seen}");
    store.remove_platform("arduino:megaavr").expect("remove");
    cli.run(&["core", "uninstall", "arduino:megaavr"]).expect("remove");
    compare("removing boards");
    println!("{:?} same, {:?} different", count.same, count.different);
}

/// What `arduino-cli` finds in folders that we filled.
fn cli_on(cli: &Cli, at: &Folders, folder: &Path, proxy: &str) -> String {
    let config = folder.join("mixed.yaml");
    let text = format!(
        "directories:\n  data: {}\n  user: {}\nnetwork:\n  proxy: {proxy}\n",
        at.data.display(),
        at.user.display()
    );
    fs::write(&config, text).expect("config");
    let cli = Cli {
        program: cli.program.clone(),
        config,
    };
    let cores = cli.run(&["core", "list"]).unwrap_or_default();
    let libraries = cli.run(&["lib", "list"]).unwrap_or_default();
    let cores: Vec<_> = list(&cores, "platforms")
        .iter()
        .map(|p| format!("{} {}", s(p, "id"), s(p, "installed_version")))
        .collect();
    let libraries: Vec<_> = list(&libraries, "installed_libraries")
        .iter()
        .map(|l| s(&l["library"], "name").to_string())
        .collect();
    format!("{cores:?} {libraries:?}")
}

/// Where two records differ.
fn describe(a: &Value, b: &Value, at: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter()
                .map(|k| describe(&a[k], &b[k], &format!("{at}/{k}")))
                .collect()
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() && x.first().is_some_and(Value::is_object) => x
            .iter()
            .zip(y)
            .enumerate()
            .map(|(n, (p, q))| describe(p, q, &format!("{at}/{n}")))
            .collect(),
        _ if a == b => String::new(),
        _ => format!("\n  {at}: {a:.60} / {b:.60}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = PathBuf::from(&args[1]);
    match args[2].as_str() {
        "ask" => {
            let store = Store::new(Config::find(Some(&config)).expect("folders"));
            ask(
                &Cli {
                    program: args[0].clone(),
                    config,
                },
                &store,
            );
        }
        _ => {
            let proxy = std::env::var("HTTPS_PROXY").unwrap_or_default();
            install(&args[0], Path::new(&args[3]), &proxy);
        }
    }
}
