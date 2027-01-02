//! Tests the Uno uploader against a fake bootloader written from the Optiboot 4.4 source
//! that ships with the Arduino AVR core.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bench_ports::{Link, NativePort, Opener, PortError, PortManager, Session};
use bench_upload::{Phase, Report, Timing, UNO_FLASH_END, UnoUploader, UploadError, Uploader};

const FLASH: usize = 0x8000;

struct Board {
    flash: Vec<u8>,
    signature: [u8; 3],
    baud: u32,
    dtr: bool,
    /// Optiboot is running. Otherwise the sketch is, and it ignores us.
    boot: bool,
    address: usize,
    input: Vec<u8>,
    output: VecDeque<u8>,
    /// Bytes both ways, to compare strategies.
    wire: usize,
    writes: usize,
    resets: usize,
    // Faults
    sketch_noise: Vec<u8>,
    stuck_page: Option<usize>,
    /// Lose the byte after this many have been sent to the board, once.
    lose: Option<usize>,
    dead: bool,
    unplug_after_writes: Option<usize>,
}

impl Default for Board {
    fn default() -> Self {
        let mut flash = vec![0xFF; FLASH];
        flash[UNO_FLASH_END..].fill(0xB0); // the bootloader itself
        Board {
            flash,
            signature: [0x1E, 0x95, 0x0F],
            baud: 0,
            dtr: true,
            boot: false,
            address: 0,
            input: vec![],
            output: VecDeque::new(),
            wire: 0,
            writes: 0,
            resets: 0,
            sketch_noise: vec![],
            stuck_page: None,
            lose: None,
            dead: false,
            unplug_after_writes: None,
        }
    }
}

impl Board {
    fn receive(&mut self, byte: u8) {
        self.wire += 1;
        if let Some(n) = &mut self.lose {
            if *n == 0 {
                self.lose = None;
                return;
            }
            *n -= 1;
        }
        if !self.boot || self.dead || self.baud != 115_200 {
            return;
        }
        self.input.push(byte);
        self.step();
    }

    fn step(&mut self) {
        let Some(&command) = self.input.first() else { return };
        // Length of each command including the closing 0x20, as optiboot.c consumes them.
        let length = match command {
            0x41 => 3,
            0x42 => 22,
            0x45 => 7,
            0x55 => 4,
            0x56 => 6,
            0x74 => 5,
            0x64 if self.input.len() >= 3 => 5 + usize::from(self.input[2]),
            0x64 => return,
            _ => 2,
        };
        if self.input.len() < length {
            return;
        }
        let message: Vec<u8> = self.input.drain(..length).collect();
        if message[length - 1] != 0x20 {
            // verifySpace(): the watchdog fires and the sketch starts.
            self.boot = false;
            self.input.clear();
            return;
        }
        self.output.push_back(0x14);
        match command {
            0x55 => self.address = usize::from(u16::from_le_bytes([message[1], message[2]])) * 2,
            0x64 => {
                let page = self.address & !127;
                assert!(page < UNO_FLASH_END, "the bootloader must never be overwritten");
                self.writes += 1;
                if self.stuck_page != Some(page / 128) {
                    self.flash[page..page + 128].fill(0xFF);
                    self.flash[page..][..length - 5].copy_from_slice(&message[4..length - 1]);
                }
            }
            0x74 => {
                let n = usize::from(message[2]);
                self.output.extend(&self.flash[self.address..self.address + n]);
                self.address += n;
            }
            0x75 => self.output.extend(self.signature),
            0x51 => self.boot = false,
            _ => {}
        }
        self.output.push_back(0x10);
    }
}

/// The cable: what the port manager opens.
#[derive(Clone, Default)]
struct Cable(Arc<Mutex<Board>>);

/// One port manager for all uploads, as in the app: it waits for a port to be given back before opening it again.
struct Bench {
    cable: Cable,
    ports: PortManager,
}

impl Default for Bench {
    fn default() -> Self {
        let cable = Cable::default();
        let ports = PortManager::new(cable.clone());
        Bench { cable, ports }
    }
}

impl std::ops::Deref for Bench {
    type Target = Cable;
    fn deref(&self) -> &Cable {
        &self.cable
    }
}

impl Cable {
    fn set(&self, change: impl FnOnce(&mut Board)) -> &Self {
        change(&mut self.0.lock().unwrap());
        self
    }
    fn get<T>(&self, read: impl FnOnce(&Board) -> T) -> T {
        read(&self.0.lock().unwrap())
    }
}

impl Bench {
    fn session(&self) -> Session {
        self.ports.open("COM3", 9600).unwrap()
    }
    fn upload(&self, new: &[u8], old: Option<&[u8]>) -> Result<Report, UploadError> {
        let quick = Timing {
            reset_off: Duration::ZERO,
            boot: Duration::ZERO,
            sync: Duration::from_millis(8),
            reply: Duration::from_millis(30),
        };
        let result = UnoUploader::new(new.to_vec(), old.map(<[u8]>::to_vec))?
            .with_timing(quick)
            .upload(&self.session(), &mut |p| {
                assert!(p.done <= p.total);
            });
        if result.is_ok() {
            self.get(|b| assert!(b.flash.starts_with(new), "reported success with wrong flash"));
        }
        self.get(|b| assert!(b.flash[UNO_FLASH_END..].iter().all(|x| *x == 0xB0)));
        result
    }
}

impl Opener for Cable {
    fn open(&self, _: &str, baud: u32) -> Result<Box<dyn Link>, PortError> {
        self.set(|b| b.baud = baud);
        Ok(Box::new(self.clone()))
    }
}

impl Link for Cable {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut b = self.0.lock().unwrap();
        if b.unplug_after_writes.is_some_and(|n| b.writes >= n) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let n = buffer.len().min(b.output.len());
        for slot in &mut buffer[..n] {
            *slot = b.output.pop_front().unwrap();
        }
        b.wire += n;
        drop(b);
        if n == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(n)
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.set(|b| bytes.iter().for_each(|x| b.receive(*x)));
        Ok(())
    }
    fn baud(&self) -> u32 {
        self.get(|b| b.baud)
    }
    fn set_baud(&mut self, baud: u32) -> io::Result<()> {
        self.set(|b| b.baud = baud);
        Ok(())
    }
    fn set_control(&mut self, dtr: bool, _: bool) -> io::Result<()> {
        self.set(|b| {
            if dtr && !b.dtr {
                b.boot = true;
                b.resets += 1;
                b.input.clear();
                b.output.extend(b.sketch_noise.clone());
            }
            b.dtr = dtr;
        });
        Ok(())
    }
    fn clear_input(&mut self) -> io::Result<()> {
        Ok(()) // noise is still in flight when the uploader clears, so it must cope
    }
    fn into_native(self: Box<Self>) -> Option<NativePort> {
        None
    }
}

fn image(length: usize, seed: u32) -> Vec<u8> {
    (0..length as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 11) as u8)
        .collect()
}

#[test]
fn writes_every_page_of_an_unknown_board() {
    let bench = Bench::default();
    let report = bench.upload(&image(5000, 1), None).unwrap();
    assert_eq!(
        (report.written, report.repaired, report.reconnects),
        (Some(40 * 128), 0, 0)
    );
}

#[test]
fn a_changed_constant_writes_one_page() {
    let (bench, old) = (Bench::default(), image(5000, 1));
    bench.upload(&old, None).unwrap();
    let mut new = old.clone();
    new[1000] ^= 1;
    assert_eq!(bench.upload(&new, Some(&old)).unwrap().written, Some(128));
}

#[test]
fn an_unchanged_sketch_is_only_verified() {
    let (bench, old) = (Bench::default(), image(5000, 1));
    bench.upload(&old, None).unwrap();
    assert_eq!(bench.upload(&old, Some(&old)).unwrap().written, Some(0));
}

#[test]
fn a_board_flashed_by_another_program_is_put_right() {
    let (bench, old) = (Bench::default(), image(5000, 1));
    bench.upload(&image(6000, 0x5a5a_5a5a), None).unwrap();
    let mut new = old.clone();
    new[1000] ^= 1;
    let report = bench.upload(&new, Some(&old)).unwrap();
    assert_eq!(report.repaired, 39, "every page but the predicted one was wrong");
}

#[test]
fn a_good_guess_never_costs_more_than_a_full_upload() {
    let old = image(10_000, 1);
    for changed in [0, 1, 20, 60, 79] {
        let mut new = old.clone();
        (0..changed).for_each(|p| new[p * 128] ^= 1);
        let wire = |previous: Option<&[u8]>| {
            let bench = Bench::default();
            bench.upload(&old, None).unwrap();
            let before = bench.get(|b| b.wire);
            bench.upload(&new, previous).unwrap();
            bench.get(|b| b.wire) - before
        };
        assert!(wire(Some(&old)) <= wire(None), "{changed} pages changed");
    }
}

#[test]
fn shorter_and_longer_images_are_correct() {
    let bench = Bench::default();
    let mut previous: Option<Vec<u8>> = None;
    for length in [5000, 100, 5001, 128, 129, 1, UNO_FLASH_END] {
        let new = image(length, 1);
        bench.upload(&new, previous.as_deref()).unwrap();
        previous = Some(new);
    }
}

#[test]
fn an_image_that_would_reach_the_bootloader_is_refused_before_the_port_is_touched() {
    let bench = Bench::default();
    let result = bench.upload(&image(UNO_FLASH_END + 1, 1), None);
    assert!(matches!(result, Err(UploadError::TooBig { .. })));
    assert_eq!(bench.get(|b| (b.resets, b.wire)), (0, 0));
    assert!(matches!(bench.upload(&[], None), Err(UploadError::Empty)));
}

#[test]
fn a_different_chip_is_never_written() {
    let bench = Bench::default();
    bench.set(|b| b.signature = [0x1E, 0x98, 0x01]);
    assert!(matches!(
        bench.upload(&image(500, 1), None),
        Err(UploadError::WrongChip(0x1E, 0x98, 0x01))
    ));
    assert_eq!(bench.get(|b| (b.writes, b.resets)), (0, 1), "no point in trying again");
}

#[test]
fn output_from_the_old_sketch_does_not_confuse_sync() {
    let bench = Bench::default();
    // Includes a lone IN_SYNC and a lone OK.
    bench.set(|b| b.sketch_noise = b"15,38.\x14 16\x10,37.".to_vec());
    bench.upload(&image(500, 1), None).unwrap();
}

#[test]
fn one_lost_byte_anywhere_is_survived() {
    // Optiboot leaves the bootloader when it loses its place, so this needs a new reset.
    for at in (0..3000).step_by(7) {
        let bench = Bench::default();
        bench.set(|b| b.lose = Some(at));
        let report = bench
            .upload(&image(1500, 1), None)
            .unwrap_or_else(|e| panic!("byte {at}: {e}"));
        assert!(report.reconnects <= 1, "byte {at}");
    }
}

#[test]
fn worn_out_flash_is_reported_with_its_address() {
    let bench = Bench::default();
    bench.set(|b| b.stuck_page = Some(3));
    assert!(matches!(
        bench.upload(&image(1000, 1), None),
        Err(UploadError::VerifyFailed { address: 384 })
    ));
}

#[test]
fn a_silent_board_gives_a_useful_error() {
    let bench = Bench::default();
    bench.set(|b| b.dead = true);
    let error = bench.upload(&image(500, 1), None).unwrap_err();
    assert!(matches!(error, UploadError::NoAnswer));
    assert!(error.fix().unwrap().contains("pins 0 and 1"));
    assert_eq!(bench.get(|b| b.resets), 3);
}

#[test]
fn pulling_the_cable_out_is_an_error_not_a_hang() {
    let bench = Bench::default();
    bench.set(|b| b.unplug_after_writes = Some(3));
    assert!(matches!(
        bench.upload(&image(5000, 1), None),
        Err(UploadError::PortLost(_))
    ));
}

#[test]
fn the_port_comes_back_at_its_old_speed() {
    for dead in [false, true] {
        let bench = Bench::default();
        bench.set(|b| b.dead = dead);
        let session = bench.session();
        let quick = Timing {
            reset_off: Duration::ZERO,
            boot: Duration::ZERO,
            sync: Duration::from_millis(5),
            reply: Duration::from_millis(20),
        };
        let _ = UnoUploader::new(image(500, 1), None)
            .unwrap()
            .with_timing(quick)
            .upload(&session, &mut |_| {});
        // A write is answered only by a working port thread, so it also proves the return happened.
        while matches!(session.write(b"hi"), Err(PortError::Borrowed(_))) {
            std::thread::yield_now();
        }
        assert_eq!(bench.get(|b| b.baud), 9600);
    }
}

#[test]
fn phases_arrive_in_order() {
    let bench = Bench::default();
    let mut phases = Vec::new();
    UnoUploader::new(image(2000, 1), None)
        .unwrap()
        .upload(&bench.session(), &mut |p| {
            if phases.last() != Some(&p.phase) {
                phases.push(p.phase);
            }
        })
        .unwrap();
    assert_eq!(
        phases,
        [Phase::Comparing, Phase::Connecting, Phase::Writing, Phase::Verifying]
    );
}
