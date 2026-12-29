//! Builds with a real compiler. Needs an installed board: `BENCH_FQBN=arduino:avr:uno cargo test -p bench-engine`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use bench_engine::{Built, Error, Folders, Job, absent_headers, build};

struct Setup {
    folder: PathBuf,
    at: Folders,
    job: Job,
}

/// A sketch with a header, a second tab and a library, in folders of its own.
fn setup(name: &str) -> Option<Setup> {
    let Ok(fqbn) = std::env::var("BENCH_FQBN") else {
        eprintln!("Skipped: BENCH_FQBN is not set.");
        return None;
    };
    let folder = std::env::temp_dir().join(format!("bench engine {name} {}", std::process::id()));
    let sketch = folder.join("blink");
    let at = Folders {
        user: folder.join("user"),
        ..Folders::find().unwrap()
    };
    let setup = Setup {
        job: Job {
            sketch,
            fqbn,
            cache: folder.join("cache"),
            ..Job::default()
        },
        folder,
        at,
    };
    setup.write(
        "blink/blink.ino",
        "#include <Lamp.h>\n#include \"speed.h\"\nvoid setup() { on(); later(); }\nvoid loop() { delay(SPEED); }\n",
    );
    setup.write("blink/other.ino", "void later() { digitalWrite(3, HIGH); }\n");
    setup.write("blink/speed.h", "#define SPEED 100\n");
    setup.write(
        "user/libraries/Lamp/library.properties",
        "name=Lamp\nversion=1.0.0\narchitectures=*\n",
    );
    setup.write("user/libraries/Lamp/src/Lamp.h", "void on();\n");
    setup.write(
        "user/libraries/Lamp/src/Lamp.cpp",
        "#include <Arduino.h>\n#include \"Lamp.h\"\nvoid on() { pinMode(3, OUTPUT); }\n",
    );
    Some(setup)
}

impl Setup {
    fn write(&self, name: &str, text: &str) {
        let path = self.folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn build(&self) -> Result<Built, Error> {
        build(&self.at, &self.job, &AtomicBool::new(false), &|_| {})
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn time(built: &Built, name: &str) -> SystemTime {
    fs::metadata(built.folder.join(name)).unwrap().modified().unwrap()
}

fn program(built: &Built) -> Vec<u8> {
    fs::read(Path::new(&built.folder).join("blink.ino.elf")).unwrap()
}

const PARTS: [&str; 4] = [
    "sketch/blink.ino.cpp.o",
    "libraries/Lamp/Lamp.cpp.o",
    "core/core.a",
    "blink.ino.elf",
];

#[test]
fn only_what_changed_is_compiled_again() {
    let Some(setup) = setup("again") else { return };
    let first = setup.build().unwrap();
    assert_eq!(
        first.libraries.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        ["Lamp"]
    );
    let times = |b: &Built| PARTS.map(|p| time(b, p));
    let before = times(&first);

    assert_eq!(times(&setup.build().unwrap()), before, "nothing changed");

    setup.write("blink/speed.h", "#define SPEED 2000\n");
    let second = setup.build().unwrap();
    let after = times(&second);
    assert!(after[0] > before[0], "the sketch uses this header");
    assert_eq!(after[1..3], before[1..3], "the library and the core do not");
    assert!(after[3] > before[3]);
    assert_ne!(program(&first).len(), 0);

    setup.write(
        "user/libraries/Lamp/src/Lamp.cpp",
        "#include <Arduino.h>\nvoid on() { pinMode(4, OUTPUT); }\n",
    );
    let last = times(&setup.build().unwrap());
    assert_eq!((last[0], last[2]), (after[0], after[2]));
    assert!(last[1] > after[1] && last[3] > after[3]);
}

#[test]
fn a_kept_build_gives_the_same_program_as_a_new_one() {
    let Some(setup) = setup("same") else { return };
    setup.build().unwrap();
    setup.write("blink/blink.ino", "void setup() { later(); }\nvoid loop() { }\n");
    let kept = setup.build().unwrap();
    assert!(kept.libraries.is_empty(), "the library is not used any more");
    let bytes = program(&kept);
    fs::remove_dir_all(&kept.folder).unwrap();
    assert!(program(&setup.build().unwrap()) == bytes);
}

#[test]
fn errors_are_placed_in_the_users_files() {
    let Some(mut setup) = setup("errors") else { return };
    // Text from the editor counts, not the file.
    setup
        .job
        .unsaved
        .insert("other.ino".into(), "\n\nvoid later() { nothing(); }\n".into());
    let Err(Error::Sketch { diagnostics, .. }) = setup.build() else {
        panic!("must fail")
    };
    let error = diagnostics.iter().find(|d| d.error).unwrap();
    assert!(error.file.ends_with("other.ino"), "{error:?}");
    assert_eq!(error.line, 3);
    setup.job.unsaved.clear();
    setup.build().unwrap();

    setup.write(
        "blink/blink.ino",
        "#include <NoSuchLibrary.h>\nvoid setup() { }\nvoid loop() { }\n",
    );
    let Err(Error::Sketch { diagnostics, .. }) = setup.build() else {
        panic!("must fail")
    };
    assert!(diagnostics[0].message.contains("NoSuchLibrary.h"), "{diagnostics:?}");
    assert_eq!(diagnostics[0].line, 1);

    // Several at once. One stands behind a condition that does not hold, one in a header of the sketch.
    setup.write(
        "blink/blink.ino",
        "#include <First.h>\n#if 0\n#include <Never.h>\n#endif\n#include <sub/Second.h>\n#include \"other.h\"\nvoid setup() { }\nvoid loop() { }\n",
    );
    setup.write("blink/other.h", "#include <Third.h>\n");
    let Err(Error::Sketch { diagnostics, .. }) = setup.build() else {
        panic!("must fail")
    };
    assert_eq!(absent_headers(&diagnostics), ["First.h", "sub/Second.h", "Third.h"]);
    assert_eq!(diagnostics.iter().map(|d| d.line).collect::<Vec<_>>(), [1, 5, 1]);
    setup.write(
        "blink/blink.ino",
        "#include <NoSuchLibrary.h>\nvoid setup() { }\nvoid loop() { }\n",
    );

    // A library that is installed afterwards is found.
    setup.write("user/libraries/NoSuchLibrary/NoSuchLibrary.h", "\n");
    assert_eq!(setup.build().unwrap().libraries.len(), 1);
}

#[test]
fn warnings_stay_when_nothing_is_compiled_again() {
    let Some(mut setup) = setup("warnings") else { return };
    setup.job.warnings = "all".into();
    setup.write("blink/other.ino", "void later() { int unused; }\n");
    for _ in 0..2 {
        let warnings = setup.build().unwrap().warnings;
        assert!(
            warnings
                .iter()
                .any(|w| w.message.contains("unused") && w.file.ends_with("other.ino")),
            "{warnings:?}"
        );
    }
}

#[test]
fn a_build_can_be_stopped_and_a_sketch_can_be_too_big() {
    let Some(setup) = setup("stop") else { return };
    let stopped = build(&setup.at, &setup.job, &AtomicBool::new(true), &|_| {});
    assert!(matches!(stopped, Err(Error::Stopped)), "{stopped:?}");
    if setup.job.fqbn == "arduino:avr:uno" {
        setup.write(
            "blink/other.ino",
            "char all[3000];\nvoid later() { for (char &c : all) c = millis(); Serial.println(all[millis()]); }\n",
        );
        let big = setup.build();
        assert!(matches!(&big, Err(Error::TooBig(m)) if m.contains("2048")), "{big:?}");
    }
}
