//! Needs programs from a real compiler, so it is skipped without them:
//! `BENCH_CRASH_ELF` is the ESP32 program that wrote `esp32-crash.txt`; `BENCH_ELF` is any program that uses Servo.

use std::path::{Path, PathBuf};

fn elf(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

#[test]
fn a_real_crash_leads_to_its_line() {
    let Some(elf) = elf("BENCH_CRASH_ELF") else { return };
    let report = bench_elf::find_crash(include_str!("esp32-crash.txt")).unwrap();
    let crash = bench_elf::decode(&elf, &report).unwrap();
    println!("{crash:#?}");
    assert_eq!(crash.same_program, Some(true));
    let first = &crash.frames[0];
    assert!(first.file.ends_with("crash.ino") && first.line == 6, "{first:?}");
    assert_eq!(first.function, "readSensor()");
    assert!(crash.frames.iter().any(|f| f.function == "loop()"));
}

#[test]
fn memory_is_counted_by_library() {
    let Some(elf) = elf("BENCH_ELF") else { return };
    let memory = bench_elf::memory(&elf, Path::new("/x")).unwrap();
    println!("{:#?}\n{:#?}", memory.sources, &memory.symbols[..12]);
    let of = |name: &str| memory.sources.iter().find(|s| s.0 == name).map_or(0, |s| s.1);
    assert!(of("Servo") > 100 && of("Core") > 100 && of("Sketch") > 10);
}
