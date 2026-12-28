//! Runs a board package's own upload tool, here a script that writes down what it was asked to do.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use bench_engine::Folders;
use bench_engine::upload::Tools;
use bench_ports::{PortManager, Recording, Session, SimBoard, SimOpener};
use bench_upload::{PackageUploader, UploadError, Uploader};

const BOARDS: &str =
    "toy.name=Toy\ntoy.upload.tool=pen\ntoy.upload.protocol=toy\ntoy.bootloader.tool=pen\ntoy.build.mcu=chip\n";
const PLATFORM: &str = r#"name=Toys
version=1.0.0
tools.pen.path={runtime.platform.path}
tools.pen.upload.params.verbose=-v
tools.pen.upload.params.quiet=-q
tools.pen.upload.pattern="{path}/pen" write {upload.verbose} {serial.port} "{build.path}/{build.project_name}.hex"
tools.pen.program.params.quiet=
tools.pen.program.pattern="{path}/pen" program {program.extra_params} {serial.port}
tools.pen.erase.params.quiet=
tools.pen.erase.pattern="{path}/pen" erase
"#;

struct Toy {
    root: PathBuf,
    board: SimBoard,
    session: Session,
}

impl Drop for Toy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// `more` is added to the platform, and the tool ends with `end`.
fn toy(name: &str, more: &str, end: &str) -> Toy {
    let root = std::env::temp_dir().join(format!("bench-package {name} {}", std::process::id()));
    let platform = root.join("packages/shop/hardware/toy/1.0.0");
    fs::create_dir_all(&platform).unwrap();
    fs::write(platform.join("boards.txt"), BOARDS).unwrap();
    fs::write(platform.join("platform.txt"), format!("{PLATFORM}{more}")).unwrap();
    fs::write(
        platform.join("programmers.txt"),
        "stick.name=Stick\nstick.program.tool=pen\nstick.program.extra_params=-Pusb\n",
    )
    .unwrap();
    let pen = platform.join("pen");
    let log = root.join("log");
    fs::write(&pen, format!("#!/bin/sh\necho \"$@\" >> '{}'\n{end}\n", log.display())).unwrap();
    fs::set_permissions(&pen, fs::Permissions::from_mode(0o755)).unwrap();
    let (opener, board) = (
        SimOpener::default(),
        SimBoard::new(Recording {
            baud: 9600,
            chunks: Vec::new(),
        }),
    );
    opener.add("SIM", board.clone());
    let session = PortManager::new(opener).open("SIM", 9600).unwrap();
    Toy { root, board, session }
}

impl Toy {
    fn uploader(&self, programmer: Option<&str>) -> PackageUploader {
        let at = Folders {
            data: self.root.clone(),
            user: self.root.join("none"),
            pins: None,
        };
        PackageUploader {
            tools: Tools::new(&at, "shop:toy:toy", programmer).unwrap(),
            board: "shop:toy:toy".into(),
            build: "/a b".into(),
            project: "radar.ino".into(),
        }
    }
    fn log(&self) -> String {
        fs::read_to_string(self.root.join("log")).unwrap_or_default()
    }
}

#[test]
fn the_tool_gets_the_port_and_gives_it_back() {
    let toy = toy("upload", "", "");
    let report = toy.uploader(None).upload(&toy.session, &mut |_| {}).unwrap();
    assert_eq!(report.board, "shop:toy:toy");
    assert_eq!(toy.log(), "write -q SIM /a b/radar.ino.hex\n");
    // Closed for the tool, then opened once more.
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(toy.board.times_opened(), 2);
    assert!(toy.session.is_open());
}

#[test]
fn a_failed_tool_is_quoted() {
    let toy = toy(
        "fails",
        "",
        "echo hello; echo 'pen: error: no ink' >&2; echo bye >&2; exit 3",
    );
    let result = toy.uploader(None).upload(&toy.session, &mut |_| {});
    let Err(UploadError::Tool { name, message, output }) = result else {
        panic!("{result:?}")
    };
    assert_eq!((name.as_str(), message.as_str()), ("pen", "pen: error: no ink"));
    assert_eq!(output, "hello\npen: error: no ink\nbye\n");
    assert!(toy.session.is_open());
}

#[test]
fn a_programmer_brings_its_settings() {
    let toy = toy("program", "", "");
    toy.uploader(Some("stick")).program(&toy.session).unwrap();
    assert_eq!(toy.log(), "program -Pusb SIM\n");
}

#[test]
fn nothing_is_erased_without_a_bootloader_to_write() {
    let toy = toy("careful", "", "");
    assert!(toy.uploader(Some("stick")).burn_bootloader(&toy.session).is_err());
    assert_eq!(toy.log(), "");
}

#[test]
fn a_bootloader_is_not_written_if_erasing_failed() {
    let more = "tools.pen.bootloader.params.quiet=\ntools.pen.bootloader.pattern=\"{path}/pen\" burn\n";
    let good = toy("burns", more, "");
    good.uploader(Some("stick")).burn_bootloader(&good.session).unwrap();
    assert_eq!(good.log(), "erase\nburn\n");
    let bad = toy("stops", more, "exit 1");
    assert!(bad.uploader(Some("stick")).burn_bootloader(&bad.session).is_err());
    assert_eq!(bad.log(), "erase\n");
}
