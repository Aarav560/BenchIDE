//! Uploads to the real ESP32 ROM bootloader, running in Espressif's QEMU.
//!
//! Not a hardware test: it proves the protocol and the flash contents, not reset wiring,
//! USB chips or speed. Run it with
//! `BENCH_QEMU=/path/to/qemu-system-xtensa cargo test -p bench-upload --test esp_rom -- --ignored`
#![cfg(target_os = "linux")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use bench_ports::{PortManager, Session, SystemOpener};
use bench_upload::{Esp32Uploader, FlashFile, Report, UploadError, Uploader};

struct Esp32 {
    qemu: Child,
    port: String,
    flash: PathBuf,
}

impl Esp32 {
    /// Starts a chip that waits in its bootloader, as if BOOT were held during reset.
    fn start(name: &str, contents: &[(u32, &[u8])]) -> Self {
        let flash = std::env::temp_dir().join(format!("bench-esp-{name}-{}.bin", std::process::id()));
        let mut data = vec![0xFF; 4 << 20];
        for (address, bytes) in contents {
            data[*address as usize..][..bytes.len()].copy_from_slice(bytes);
        }
        fs::write(&flash, data).unwrap();
        let mut qemu = Command::new(std::env::var_os("BENCH_QEMU").expect("set BENCH_QEMU"))
            .args([
                "-machine", "esp32", "-display", "none", "-monitor", "none", "-serial", "pty",
            ])
            .args(["-global", "driver=esp32.gpio,property=strap_mode,value=0x0f"])
            .arg("-drive")
            .arg(format!("file={},if=mtd,format=raw", flash.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let port = BufReader::new(qemu.stdout.as_mut().unwrap())
            .lines()
            .map_while(Result::ok)
            .find_map(|l| Some(l[l.find("/dev/pts/")?..].split_whitespace().next()?.to_string()))
            .expect("QEMU names its serial port");
        Esp32 { qemu, port, flash }
    }

    fn session(&self) -> Session {
        PortManager::new(SystemOpener).open(&self.port, 115_200).unwrap()
    }

    fn upload(&self, files: &[FlashFile], previous: &[FlashFile]) -> Result<Report, UploadError> {
        let session = self.session();
        let mut last = 0;
        let start = std::time::Instant::now();
        let report = Esp32Uploader::new(files.to_vec(), previous.to_vec(), 115_200)?
            .without_reset()
            .without_stub() // the current stub does not start in QEMU, with esptool either
            .upload(&session, &mut |p| {
                assert!(p.done <= p.total, "{p:?}");
                last = p.total;
            })?;
        let _ = writeln!(std::io::stderr(), "{report:?} in {:?}", start.elapsed());
        let flash = fs::read(&self.flash).unwrap();
        for f in files {
            assert!(
                flash[f.address as usize..].starts_with(&f.data),
                "wrong flash at {:#x}",
                f.address
            );
        }
        Ok(report)
    }
}

impl Drop for Esp32 {
    fn drop(&mut self) {
        let _ = self.qemu.kill();
        let _ = self.qemu.wait();
        let _ = fs::remove_file(&self.flash);
    }
}

fn bytes(length: usize, seed: u32) -> Vec<u8> {
    (0..length as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 13) as u8)
        .collect()
}

fn build(seed: u32) -> Vec<FlashFile> {
    [(0x1000, 18_000), (0x8000, 3072), (0x10000, 200_001)]
        .map(|(address, length)| FlashFile {
            address,
            data: bytes(length, seed),
        })
        .to_vec()
}

#[test]
#[ignore = "needs Espressif's QEMU"]
fn a_first_upload_writes_everything() {
    let chip = Esp32::start("first", &[]);
    let report = chip.upload(&build(1), &[]).unwrap();
    assert_eq!(
        (report.board.as_str(), report.written),
        ("esp32", Some(18_000 + 3072 + 200_001))
    );
}

#[test]
#[ignore = "needs Espressif's QEMU"]
fn a_small_change_writes_one_sector() {
    let old = build(1);
    let chip = Esp32::start(
        "small",
        &old.iter().map(|f| (f.address, &f.data[..])).collect::<Vec<_>>(),
    );
    let mut new = old.clone();
    new[2].data[50_000] ^= 1;
    let report = chip.upload(&new, &old).unwrap();
    assert_eq!((report.written, report.repaired), (Some(4096), 0));
}

/// The ROM of a classic ESP32 rejects the question which chip it is. Waiting for a better answer took 3 seconds, twice.
#[test]
#[ignore = "needs Espressif's QEMU"]
fn connecting_does_not_wait_for_an_answer_that_was_given() {
    let same = vec![FlashFile {
        address: 0x8000,
        data: bytes(3072, 1),
    }];
    let chip = Esp32::start("fast", &[(0x8000, &same[0].data)]);
    let start = std::time::Instant::now();
    assert_eq!(chip.upload(&same, &same).unwrap().written, Some(0));
    assert!(start.elapsed().as_secs_f32() < 2.5, "{:?}", start.elapsed());
}

#[test]
#[ignore = "needs Espressif's QEMU"]
fn a_board_flashed_by_another_program_is_put_right() {
    let other = build(0x5a5a_5a5a);
    let chip = Esp32::start(
        "other",
        &other.iter().map(|f| (f.address, &f.data[..])).collect::<Vec<_>>(),
    );
    let old = build(1);
    let mut new = old.clone();
    new[2].data[50_000] ^= 1;
    assert!(chip.upload(&new, &old).unwrap().repaired > 0);
}

#[test]
#[ignore = "needs Espressif's QEMU"]
fn a_build_for_another_chip_is_refused() {
    let chip = Esp32::start("wrong", &[]);
    let mut data = bytes(5000, 1);
    data[0] = 0xE9;
    data[12..14].copy_from_slice(&9u16.to_le_bytes()); // ESP32-S3
    let error = chip.upload(&[FlashFile { address: 0x1000, data }], &[]).unwrap_err();
    assert!(matches!(error, UploadError::ChipMismatch { .. }), "{error:?}");
    assert!(
        fs::read(&chip.flash).unwrap().iter().all(|b| *b == 0xFF),
        "nothing may be written"
    );
}
