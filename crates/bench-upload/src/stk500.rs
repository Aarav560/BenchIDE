//! The part of STK500v1 that the Optiboot bootloader speaks.
//!
//! Optiboot does not forgive: if a command does not end where it should, it stops
//! answering and starts the sketch. So any error here means "reset and begin again",
//! never "send that command once more".

use std::time::{Duration, Instant};

use bench_ports::Link;

use crate::UploadError;

const OK: u8 = 0x10;
const IN_SYNC: u8 = 0x14;
const END: u8 = 0x20;
const GET_SYNC: u8 = 0x30;
const LEAVE: u8 = 0x51;
const LOAD_ADDRESS: u8 = 0x55;
const PROGRAM_PAGE: u8 = 0x64;
const READ_PAGE: u8 = 0x74;
const READ_SIGNATURE: u8 = 0x75;
const FLASH: u8 = b'F';

pub const PAGE: usize = 128;
/// More would not help: the bootloader starts the sketch a second after its blinking.
const GREETINGS: usize = 3;

/// Late answers, held back by the USB chip, arrive within this time.
const SETTLE: Duration = Duration::from_millis(25);

/// Waiting times. The defaults suit a real board; tests shorten them.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// DTR stays off this long, so the reset capacitor can discharge.
    pub reset_off: Duration,
    /// From the reset to the first greeting. The chip itself needs 65 ms before it hears anything.
    pub boot: Duration,
    /// How long to wait for the answer to one greeting. The Uno's bootloader first blinks for 375 ms and does not
    /// read meanwhile, and the chip keeps only two bytes, which is one greeting. A second one sent too early loses
    /// bytes, and then the bootloader reads half a command and gives up.
    pub sync: Duration,
    pub reply: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            reset_off: Duration::from_millis(100),
            boot: Duration::from_millis(100),
            sync: Duration::from_millis(450),
            reply: Duration::from_millis(500),
        }
    }
}

pub struct Bootloader<'a> {
    link: &'a mut dyn Link,
    timing: Timing,
}

impl<'a> Bootloader<'a> {
    /// Resets the board into its bootloader and waits until it answers.
    pub fn enter(link: &'a mut dyn Link, timing: Timing) -> Result<Self, UploadError> {
        link.set_control(false, false).map_err(UploadError::PortLost)?;
        std::thread::sleep(timing.reset_off);
        link.set_control(true, true).map_err(UploadError::PortLost)?;
        std::thread::sleep(timing.boot);
        // The old sketch may have been printing right up to the reset.
        link.clear_input().map_err(UploadError::PortLost)?;
        let mut boot = Bootloader { link, timing };
        for _ in 0..GREETINGS {
            boot.send(&[GET_SYNC, END])?;
            if boot.answers()? {
                return Ok(boot);
            }
        }
        Err(UploadError::NoAnswer)
    }

    /// Looks for IN_SYNC, OK while ignoring anything before it, then lets late answers
    /// to earlier attempts arrive and be dropped.
    fn answers(&mut self) -> Result<bool, UploadError> {
        let deadline = Instant::now() + self.timing.sync;
        let mut last = 0;
        let mut byte = [0u8];
        while Instant::now() < deadline {
            if self.link.read(&mut byte).map_err(UploadError::PortLost)? == 0 {
                continue;
            }
            if last == IN_SYNC && byte[0] == OK {
                std::thread::sleep(SETTLE.min(self.timing.sync / 4));
                self.link.clear_input().map_err(UploadError::PortLost)?;
                return Ok(true);
            }
            last = byte[0];
        }
        Ok(false)
    }

    pub fn signature(&mut self) -> Result<[u8; 3], UploadError> {
        let mut signature = [0; 3];
        self.command(&[READ_SIGNATURE, END], &mut signature)?;
        Ok(signature)
    }

    /// Writes one page. The board erases it first, so `data` must be the whole page.
    pub fn write_page(&mut self, address: usize, data: &[u8; PAGE]) -> Result<(), UploadError> {
        self.load_address(address)?;
        let mut message = Vec::with_capacity(PAGE + 5);
        message.extend_from_slice(&[PROGRAM_PAGE, 0, PAGE as u8, FLASH]);
        message.extend_from_slice(data);
        message.push(END);
        self.command(&message, &mut [])
    }

    pub fn read_page(&mut self, address: usize) -> Result<[u8; PAGE], UploadError> {
        self.load_address(address)?;
        let mut data = [0; PAGE];
        self.command(&[READ_PAGE, 0, PAGE as u8, FLASH, END], &mut data)?;
        Ok(data)
    }

    /// Starts the sketch. Failure does not matter: the board does so by itself after a second.
    pub fn leave(mut self) {
        let _ = self.command(&[LEAVE, END], &mut []);
    }

    /// Flash is addressed in 16-bit words, low byte first.
    fn load_address(&mut self, address: usize) -> Result<(), UploadError> {
        let [low, high] = ((address / 2) as u16).to_le_bytes();
        self.command(&[LOAD_ADDRESS, low, high, END], &mut [])
    }

    fn command(&mut self, message: &[u8], answer: &mut [u8]) -> Result<(), UploadError> {
        self.send(message)?;
        let (mut start, mut end) = ([0], [0]);
        self.receive(&mut start)?;
        if start[0] != IN_SYNC {
            return Err(UploadError::LostContact);
        }
        self.receive(answer)?;
        self.receive(&mut end)?;
        if end[0] != OK {
            return Err(UploadError::LostContact);
        }
        Ok(())
    }

    fn send(&mut self, message: &[u8]) -> Result<(), UploadError> {
        self.link.write_all(message).map_err(UploadError::PortLost)
    }

    fn receive(&mut self, buffer: &mut [u8]) -> Result<(), UploadError> {
        let mut deadline = Instant::now() + self.timing.reply;
        let mut got = 0;
        while got < buffer.len() {
            match self.link.read(&mut buffer[got..]) {
                Ok(0) if Instant::now() >= deadline => return Err(UploadError::LostContact),
                Ok(0) => {}
                Ok(n) => {
                    got += n;
                    deadline = Instant::now() + self.timing.reply;
                }
                Err(error) => return Err(UploadError::PortLost(error)),
            }
        }
        Ok(())
    }
}
