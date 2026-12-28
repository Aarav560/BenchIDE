//! ESP32 uploads. `espflash` speaks the protocol; this module decides what to write.
//!
//! The flash is divided into 4 KB sectors. Sectors that differ from our last upload are
//! written, and `espflash` verifies them. For all others the chip itself computes an MD5
//! of what it holds; any region that is not what we expect is written too. So every byte
//! of every file has been proven by the end, and the cached copy is never trusted.

use std::ops::Range;
use std::path::PathBuf;

use bench_ports::{NativePort, Session, link_from_native};
use espflash::Error as EspError;
use espflash::connection::{Connection, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::Flasher;
use espflash::image_format::Segment;
use espflash::target::{Chip, ProgressCallbacks};
use md5::{Digest, Md5};
use serialport::{SerialPortType, UsbPortInfo};

use crate::{OnProgress, Phase, Progress, Report, UploadError, Uploader};

pub const SECTOR: usize = 4096;
/// Tried from fast to slow. The one that works is reported, to be remembered for this board.
pub const BAUD_RATES: [u32; 4] = [921_600, 460_800, 230_400, 115_200];
/// The bootloader always starts at this speed.
const FIRST_BAUD: u32 = 115_200;
/// USB built into the chip. The port may vanish and return when the chip resets.
const ESPRESSIF_USB: u16 = 0x303A;

/// One file of a build and where it belongs in flash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashFile {
    pub address: u32,
    pub data: Vec<u8>,
}

/// Finds `0x10000 "sketch.ino.bin"` pairs in the build's own esptool arguments
/// (the `upload.pattern_args` property), so no address is ever assumed.
///
/// Returns `None` when the arguments ask for something this uploader does not do, such as
/// erasing the chip or changing flash settings. The package's own tool does it then.
pub fn parse_flash_files(arguments: &str) -> Option<Vec<(u32, PathBuf)>> {
    let words = split_words(arguments);
    let mut files = Vec::new();
    let mut words = words.iter().peekable();
    while let Some(word) = words.next() {
        match word.replace('_', "-").as_str() {
            "-e" | "--erase-all" | "--encrypt" | "--encrypt-files" => return None,
            "-fm" | "--flash-mode" | "-ff" | "--flash-freq" | "-fs" | "--flash-size" => {
                if !matches!(words.next()?.as_str(), "keep" | "detect") {
                    return None;
                }
            }
            _ => {
                if let Some(address) = word.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok())
                    && let Some(path) = words.next_if(|w| !w.starts_with('-'))
                {
                    files.push((address, PathBuf::from(path)));
                }
            }
        }
    }
    (!files.is_empty()).then_some(files)
}

/// Splits at spaces outside double quotes. Backslashes stay, since Windows paths contain them.
fn split_words(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => words.push(String::new()),
            c => words.last_mut().expect("never empty").push(c),
        }
    }
    words.retain(|w| !w.is_empty());
    words
}

/// Which bytes to write, and which to have the chip check instead.
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    write: Vec<Range<usize>>,
    check: Vec<Range<usize>>,
}

fn plan(new: &[u8], old: Option<&[u8]>) -> Plan {
    // One extra run costs more round trips than writing a couple of sectors again.
    const WORTH_SKIPPING: usize = 3 * SECTOR;
    let mut plan = Plan::default();
    let whole = 0..new.len();
    let Some(old) = old else {
        // Nothing known. Ask once: the same build may well be there already.
        plan.check.push(whole);
        return plan;
    };
    let same = |s: usize| new.get(s..new.len().min(s + SECTOR)) == old.get(s..new.len().min(s + SECTOR));
    let mut runs: Vec<(bool, Range<usize>)> = Vec::new();
    for start in whole.clone().step_by(SECTOR) {
        let end = new.len().min(start + SECTOR);
        match runs.last_mut() {
            Some((unchanged, run)) if *unchanged == same(start) => run.end = end,
            _ => runs.push((same(start), start..end)),
        }
    }
    for (unchanged, run) in runs {
        if unchanged && (run.len() >= WORTH_SKIPPING || run == whole) {
            plan.check.push(run);
        } else {
            join(&mut plan.write, run);
        }
    }
    plan
}

/// Adds a run, merging it with the previous one when they touch.
fn join(runs: &mut Vec<Range<usize>>, run: Range<usize>) {
    match runs.last_mut() {
        Some(last) if last.end == run.start => last.end = run.end,
        _ => runs.push(run),
    }
}

/// What this module needs from a chip. Tests use a fake one.
trait ChipFlash {
    fn md5(&mut self, address: u32, length: usize) -> Result<[u8; 16], UploadError>;
    /// Writes and verifies all parts, then starts the program.
    fn write(&mut self, parts: &[(u32, &[u8])], on_progress: OnProgress) -> Result<(), UploadError>;
    fn restart(&mut self) -> Result<(), UploadError>;
}

/// Makes the flash equal to `files`. Returns the number of bytes written and repaired.
fn synchronise(
    flash: &mut dyn ChipFlash,
    files: &[FlashFile],
    previous: &[FlashFile],
    on_progress: OnProgress,
) -> Result<(usize, usize), UploadError> {
    let mut parts: Vec<(u32, &[u8])> = Vec::new();
    let mut repaired = 0;
    for (done, file) in files.iter().enumerate() {
        on_progress(Progress {
            phase: Phase::Comparing,
            done,
            total: files.len(),
        });
        let old = previous
            .iter()
            .find(|p| p.address == file.address)
            .map(|p| p.data.as_slice());
        let Plan { mut write, check } = plan(&file.data, old);
        for run in check {
            let bytes = &file.data[run.clone()];
            let expected: [u8; 16] = Md5::digest(bytes).into();
            if flash.md5(file.address + run.start as u32, run.len())? != expected {
                if old.is_some() {
                    repaired += run.len();
                }
                write.push(run);
            }
        }
        write.sort_by_key(|r| r.start);
        let mut joined = Vec::new();
        write.into_iter().for_each(|run| join(&mut joined, run));
        parts.extend(
            joined
                .into_iter()
                .map(|r| (file.address + r.start as u32, &file.data[r])),
        );
    }
    if parts.is_empty() {
        flash.restart()?;
    } else {
        flash.write(&parts, on_progress)?;
    }
    Ok((parts.iter().map(|(_, d)| d.len()).sum(), repaired))
}

/// Uploads to any chip `espflash` supports.
#[derive(Debug, Clone)]
pub struct Esp32Uploader {
    files: Vec<FlashFile>,
    previous: Vec<FlashFile>,
    fastest: u32,
    reset: bool,
    stub: bool,
}

impl Esp32Uploader {
    /// `previous` holds the files of the last upload, as a guess at what the board has.
    /// `fastest` is the speed to start with: one remembered for this board, or the first of [`BAUD_RATES`].
    pub fn new(files: Vec<FlashFile>, previous: Vec<FlashFile>, fastest: u32) -> Result<Self, UploadError> {
        if files.is_empty() || files.iter().any(|f| f.data.is_empty()) {
            return Err(UploadError::Empty);
        }
        if files.iter().any(|f| !(f.address as usize).is_multiple_of(SECTOR)) {
            // Writing it would erase the start of its first sector, which may belong to something else.
            return Err(UploadError::Esp(
                "A build file does not start on a flash sector. Nothing was written.".into(),
            ));
        }
        Ok(Esp32Uploader {
            files,
            previous,
            fastest,
            reset: true,
            stub: true,
        })
    }

    /// For boards without reset wiring: the user has already started the bootloader by hand,
    /// and starts the program by hand afterwards.
    pub fn without_reset(mut self) -> Self {
        self.reset = false;
        self
    }

    /// Talks to the chip's built-in bootloader only, without loading a faster helper into its RAM.
    pub fn without_stub(mut self) -> Self {
        self.stub = false;
        self
    }

    /// The chip this build is for, from the header of its bootloader or app.
    fn built_for(&self) -> Option<Chip> {
        const MAGIC: u8 = 0xE9;
        self.files
            .iter()
            .filter(|f| f.data.len() > 24 && f.data[0] == MAGIC)
            .find_map(|f| Chip::try_from(u16::from_le_bytes([f.data[12], f.data[13]])).ok())
    }
}

impl Uploader for Esp32Uploader {
    fn upload(&self, session: &Session, on_progress: OnProgress) -> Result<Report, UploadError> {
        let mut port = session.borrow()?;
        let name = port.port().to_string();
        let usb = usb_info(&name);
        let mut native = match port.take() {
            Some(link) => link.into_native().ok_or(UploadError::Simulated(name))?,
            None => return Err(UploadError::LostContact),
        };
        let mut speeds: Vec<u32> = BAUD_RATES.into_iter().filter(|b| *b < self.fastest).collect();
        speeds.insert(0, self.fastest);
        let mut report = Report {
            size: self.files.iter().map(|f| f.data.len()).sum(),
            ..Report::default()
        };
        let mut result = Err(UploadError::NoAnswer);
        for (attempt, &speed) in speeds.iter().enumerate() {
            on_progress(Progress {
                phase: Phase::Connecting,
                done: attempt,
                total: speeds.len(),
            });
            report.reconnects = attempt;
            report.baud = Some(speed);
            let (returned, outcome) = self.attempt(native, usb.clone(), speed, &mut report, on_progress);
            native = returned;
            result = outcome;
            // A slower speed cures noise, not a wrong chip.
            if !matches!(
                result,
                Err(UploadError::NoAnswer | UploadError::LostContact | UploadError::VerifyFailed { .. })
            ) {
                break;
            }
        }
        // With built-in USB the handle may be dead after the reset, so let the session reopen the port.
        if usb.vid != ESPRESSIF_USB
            && let Ok(link) = link_from_native(native, FIRST_BAUD)
        {
            port.put_back(link);
        }
        result.map(|()| report)
    }
}

impl Esp32Uploader {
    fn attempt(
        &self,
        native: NativePort,
        usb: UsbPortInfo,
        speed: u32,
        report: &mut Report,
        on_progress: OnProgress,
    ) -> (NativePort, Result<(), UploadError>) {
        use serialport::SerialPort;
        let mut native = native;
        if let Err(e) = native
            .set_baud_rate(FIRST_BAUD)
            .and_then(|()| native.set_timeout(std::time::Duration::from_secs(3)))
        {
            return (native, Err(UploadError::Esp(e.to_string())));
        }
        let (after, before) = if self.reset {
            (ResetAfterOperation::HardReset, ResetBeforeOperation::DefaultReset)
        } else {
            (ResetAfterOperation::NoReset, ResetBeforeOperation::NoReset)
        };
        let connection = Connection::new(native, usb, after, before, FIRST_BAUD);
        let mut flasher = match Flasher::try_connect(connection, self.stub, true, false, self.built_for(), Some(speed))
        {
            Ok(flasher) => flasher,
            Err(failed) => {
                let (error, connection) = *failed;
                return (connection.into_serial(), Err(translate(error)));
            }
        };
        report.board = flasher.chip().to_string();
        let outcome = synchronise(
            &mut RealFlash(&mut flasher, self.stub),
            &self.files,
            &self.previous,
            on_progress,
        );
        let result = outcome.map(|(written, repaired)| {
            report.written = Some(written);
            report.repaired = repaired;
        });
        (flasher.into_connection().into_serial(), result)
    }
}

fn usb_info(port: &str) -> UsbPortInfo {
    let known = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.port_name == port);
    match known.map(|p| p.port_type) {
        Some(SerialPortType::UsbPort(info)) => info,
        _ => UsbPortInfo {
            vid: 0,
            pid: 0,
            serial_number: None,
            manufacturer: None,
            product: None,
        },
    }
}

/// The connection, and whether the helper program runs on the chip.
struct RealFlash<'a>(&'a mut Flasher, bool);

impl ChipFlash for RealFlash<'_> {
    fn md5(&mut self, address: u32, length: usize) -> Result<[u8; 16], UploadError> {
        Ok(self
            .0
            .checksum_md5(address, length as u32)
            .map_err(during)?
            .to_be_bytes())
    }

    fn write(&mut self, parts: &[(u32, &[u8])], on_progress: OnProgress) -> Result<(), UploadError> {
        let segments: Vec<Segment> = parts
            .iter()
            .map(|(address, data)| Segment::new(*address, data))
            .collect();
        let total = parts.iter().map(|(_, d)| d.len()).sum();
        let mut progress = WriteProgress {
            on_progress,
            parts,
            part: 0,
            blocks: 1,
            before: 0,
            total,
        };
        self.0.write_bins_to_flash(&segments, &mut progress).map_err(during)
    }

    fn restart(&mut self) -> Result<(), UploadError> {
        let chip = self.0.chip();
        self.0.connection().reset_after(self.1, chip).map_err(during)
    }
}

/// Turns blocks per segment into bytes over the whole upload.
struct WriteProgress<'a, 'b> {
    on_progress: OnProgress<'a>,
    parts: &'b [(u32, &'b [u8])],
    part: usize,
    blocks: usize,
    before: usize,
    total: usize,
}

impl WriteProgress<'_, '_> {
    fn length(&self) -> usize {
        self.parts.get(self.part).map_or(0, |p| p.1.len())
    }
}

impl ProgressCallbacks for WriteProgress<'_, '_> {
    fn init(&mut self, _address: u32, total: usize) {
        self.blocks = total.max(1);
    }
    fn update(&mut self, current: usize) {
        let done = self.before + self.length() * current.min(self.blocks) / self.blocks;
        (self.on_progress)(Progress {
            phase: Phase::Writing,
            done,
            total: self.total,
        });
    }
    fn verifying(&mut self) {
        let done = self.before + self.length();
        (self.on_progress)(Progress {
            phase: Phase::Verifying,
            done,
            total: self.total,
        });
    }
    fn finish(&mut self, _skipped: bool) {
        self.before += self.length();
        self.part += 1;
    }
}

/// After the chip has answered once, silence means the connection broke.
fn during(error: EspError) -> UploadError {
    match translate(error) {
        UploadError::NoAnswer => UploadError::LostContact,
        other => other,
    }
}

fn translate(error: EspError) -> UploadError {
    match error {
        EspError::ChipMismatch(built_for, found) => UploadError::ChipMismatch { built_for, found },
        EspError::VerifyFailed => UploadError::VerifyFailed { address: 0 },
        EspError::Connection(_) => UploadError::NoAnswer,
        EspError::Flashing(_) | EspError::IncorrectResponse => UploadError::LostContact,
        other => UploadError::Esp(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        flash: Vec<u8>,
        hashed: usize,
        writes: Vec<(u32, usize)>,
        restarts: usize,
    }
    impl Fake {
        fn new() -> Self {
            Fake {
                flash: vec![0xFF; 1 << 20],
                hashed: 0,
                writes: vec![],
                restarts: 0,
            }
        }
        fn holding(files: &[FlashFile]) -> Self {
            let mut fake = Fake::new();
            for f in files {
                fake.flash[f.address as usize..][..f.data.len()].copy_from_slice(&f.data);
            }
            fake
        }
    }
    impl ChipFlash for Fake {
        fn md5(&mut self, address: u32, length: usize) -> Result<[u8; 16], UploadError> {
            self.hashed += length;
            Ok(Md5::digest(&self.flash[address as usize..][..length]).into())
        }
        fn write(&mut self, parts: &[(u32, &[u8])], _: OnProgress) -> Result<(), UploadError> {
            for (address, data) in parts {
                let start = *address as usize;
                assert_eq!(start % SECTOR, 0, "a write must start on a sector");
                // Like the real chip: whole sectors are erased, whatever the length.
                self.flash[start..start + data.len().next_multiple_of(SECTOR)].fill(0xFF);
                self.flash[start..][..data.len()].copy_from_slice(data);
                self.writes.push((*address, data.len()));
            }
            Ok(())
        }
        fn restart(&mut self) -> Result<(), UploadError> {
            self.restarts += 1;
            Ok(())
        }
    }

    fn bytes(length: usize, seed: u32) -> Vec<u8> {
        (0..length as u32)
            .map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 13) as u8)
            .collect()
    }
    fn build(app: Vec<u8>) -> Vec<FlashFile> {
        vec![
            FlashFile {
                address: 0x1000,
                data: bytes(18_000, 1),
            },
            FlashFile {
                address: 0x8000,
                data: bytes(3072, 2),
            },
            FlashFile {
                address: 0x10000,
                data: app,
            },
        ]
    }
    fn sync(fake: &mut Fake, files: &[FlashFile], previous: &[FlashFile]) -> (usize, usize) {
        let result = synchronise(fake, files, previous, &mut |_| {}).unwrap();
        for f in files {
            assert_eq!(
                &fake.flash[f.address as usize..][..f.data.len()],
                &f.data[..],
                "file at {:#x}",
                f.address
            );
        }
        result
    }

    #[test]
    fn a_first_upload_writes_everything() {
        let files = build(bytes(200_000, 3));
        assert_eq!(sync(&mut Fake::new(), &files, &[]).0, 18_000 + 3072 + 200_000);
    }

    #[test]
    fn the_same_build_writes_nothing_and_restarts_the_board() {
        let files = build(bytes(200_000, 3));
        for previous in [&files[..], &[]] {
            let mut fake = Fake::holding(&files);
            assert_eq!(sync(&mut fake, &files, previous), (0, 0));
            assert_eq!((fake.writes.len(), fake.restarts), (0, 1));
        }
    }

    #[test]
    fn a_small_change_writes_one_sector() {
        let old = build(bytes(200_000, 3));
        let mut new = old.clone();
        new[2].data[50_000] ^= 1;
        let mut fake = Fake::holding(&old);
        assert_eq!(sync(&mut fake, &new, &old), (SECTOR, 0));
        assert_eq!(fake.writes, [(0x10000 + 12 * SECTOR as u32, SECTOR)]);
    }

    #[test]
    fn a_board_flashed_by_someone_else_is_put_right() {
        let old = build(bytes(200_000, 3));
        let mut new = old.clone();
        new[2].data[50_000] ^= 1;
        let mut fake = Fake::holding(&build(bytes(200_000, 99)));
        let (written, repaired) = sync(&mut fake, &new, &old);
        assert_eq!(written, 200_000);
        assert!(repaired > 0);
    }

    #[test]
    fn growing_and_shrinking_images_end_correct() {
        for (before, after) in [(100, 50_001), (50_001, 100), (4096, 4097), (8192, 8192), (1, 1)] {
            let (old, new) = (build(bytes(before, 3)), build(bytes(after, 3)));
            sync(&mut Fake::holding(&old), &new, &old);
        }
    }

    #[test]
    fn every_byte_is_either_written_or_checked_and_hashed_at_most_once() {
        let old = bytes(300_000, 3);
        for stride in [4096, 9000, 20_000, 70_000] {
            let mut new = old.clone();
            (0..new.len()).step_by(stride).for_each(|i| new[i] ^= 0x55);
            let Plan { write, check } = plan(&new, Some(&old));
            let mut all: Vec<_> = write.iter().chain(&check).cloned().collect();
            all.sort_by_key(|r| r.start);
            assert_eq!(all[0].start, 0);
            assert_eq!(all.last().unwrap().end, new.len());
            assert!(all.windows(2).all(|w| w[0].end == w[1].start));
            assert!(check.iter().all(|r| new[r.clone()] == old[r.clone()]));
            let mut fake = Fake::holding(&build(old.clone()));
            sync(&mut fake, &build(new), &build(old.clone()));
            assert!(fake.hashed <= 300_000 + 18_000 + 3072);
        }
    }

    #[test]
    fn addresses_come_from_the_build() {
        let args = r#"--chip esp32 --port "COM5" --baud 921600 --before default-reset --after hard-reset write-flash -z --flash-mode keep --flash-freq keep --flash-size keep 0x1000 "C:\Users\A B\sketch.ino.bootloader.bin" 0x8000 "C:\b\p.bin" 0x10000 "C:\b\s.bin" "#;
        let files = parse_flash_files(args).unwrap();
        assert_eq!(
            files[0],
            (0x1000, PathBuf::from(r"C:\Users\A B\sketch.ino.bootloader.bin"))
        );
        assert_eq!(files.iter().map(|f| f.0).collect::<Vec<_>>(), [0x1000, 0x8000, 0x10000]);
    }

    #[test]
    fn requests_we_do_not_support_are_handed_on() {
        assert_eq!(parse_flash_files("write_flash -e 0x0 a.bin"), None);
        assert_eq!(parse_flash_files("write_flash --flash_mode dio 0x0 a.bin"), None);
        assert_eq!(parse_flash_files("write-flash"), None);
    }

    #[test]
    fn a_misaligned_file_is_refused() {
        let file = FlashFile {
            address: 0x1010,
            data: vec![1],
        };
        assert!(Esp32Uploader::new(vec![file], vec![], BAUD_RATES[0]).is_err());
    }

    #[test]
    fn the_chip_is_read_from_the_image_header() {
        let mut data = vec![0xFF; 64];
        data[0] = 0xE9;
        for (id, chip) in [(0u16, Chip::Esp32), (5, Chip::Esp32c3), (9, Chip::Esp32s3)] {
            data[12..14].copy_from_slice(&id.to_le_bytes());
            let up = Esp32Uploader::new(
                vec![FlashFile {
                    address: 0,
                    data: data.clone(),
                }],
                vec![],
                115_200,
            )
            .unwrap();
            assert_eq!(up.built_for(), Some(chip));
        }
    }
}
