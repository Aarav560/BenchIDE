use std::fs;
use std::path::PathBuf;

use bench_upload::{HexError, History, parse_hex};

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("bench-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Folder(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reads_hex_with_gaps_and_segments() {
    let hex = ":0400000001020304F2\n:020008000A0BE1\n:020000021000EC\n:0100000055AA\n:00000001FF\n";
    let image = parse_hex(hex).unwrap();
    assert_eq!(image[..10], [1, 2, 3, 4, 255, 255, 255, 255, 10, 11]);
    assert_eq!((image.len(), image[0x10000]), (0x10001, 0x55));
}

#[test]
fn damaged_hex_is_refused_with_the_line() {
    for (hex, error) in [
        (":0400000001020304F2\n", HexError::Truncated),
        (":0400000001020305F2\n:00000001FF", HexError::Checksum(1)),
        (":04000000010203F6\n:00000001FF", HexError::Malformed(1)),
        ("hello", HexError::Malformed(1)),
        (":zz00000001020304F2", HexError::Malformed(1)),
        (":0100000001FE\n:0100000002FD\n:00000001FF", HexError::Overlap(2)),
        (":02000004FFFFFC\n:0100000001FE\n:00000001FF", HexError::OutOfRange(2)),
        ("", HexError::Truncated),
    ] {
        assert_eq!(parse_hex(hex), Err(error), "{hex}");
    }
}

#[test]
fn keeps_twenty_builds_and_can_read_them_back() {
    let folder = Folder::new("history");
    let history = History::new(&folder.0);
    assert!(history.builds().unwrap().is_empty());
    for i in 0..25u8 {
        history
            .add(
                if i % 2 == 0 { "uno" } else { "esp32" },
                u64::from(i),
                &[("app.bin", &[i; 10])],
            )
            .unwrap();
    }
    let builds = history.builds().unwrap();
    assert_eq!((builds.len(), builds[0].id, builds[19].id), (20, 6, 25));
    let latest = history.latest("esp32").unwrap().unwrap();
    assert_eq!(history.read(&latest, "app.bin").unwrap(), [23; 10]);
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 20);
}

#[test]
fn a_cut_short_or_damaged_build_is_not_offered() {
    let folder = Folder::new("damaged");
    let history = History::new(&folder.0);
    let build = history.add("uno", 1, &[("app.hex", b"good")]).unwrap();
    fs::create_dir_all(folder.0.join("000002")).unwrap();
    assert_eq!(history.builds().unwrap().len(), 1);
    assert_eq!(history.add("uno", 2, &[("app.hex", b"next")]).unwrap().id, 2);
    fs::write(folder.0.join("000001/app.hex"), b"bad!").unwrap();
    assert!(history.read(&build, "app.hex").is_err());
    assert!(history.add("uno", 3, &[("../escape", b"x")]).is_err());
}
