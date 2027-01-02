//! Uploading. The uploaders borrow a port from `bench-ports`, and the port goes back
//! whatever happens. Every byte written is read back or checksummed: verification is
//! never traded for speed.

pub mod esp;
mod hex;
mod history;
mod image;
mod package;
mod stk500;
mod uno;

pub use esp::{Esp32Uploader, FlashFile, parse_flash_files};
pub use hex::{HexError, parse_hex};
pub use history::{Build, History};
pub use image::Image;
pub use package::PackageUploader;
pub use stk500::Timing;
pub use uno::{UNO_FLASH_END, UnoUploader};

use bench_ports::{PortError, Session};
use serde::Serialize;

/// Where an upload is. The Run button shows these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Connecting,
    Comparing,
    Writing,
    Verifying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub phase: Phase,
    pub done: usize,
    pub total: usize,
}

pub type OnProgress<'a> = &'a mut dyn FnMut(Progress);

/// What an upload did, for the status line and the benchmarks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub board: String,
    /// Bytes in the image.
    pub size: usize,
    /// Bytes actually written, in whole pages or sectors. `None` if the tool does not say.
    pub written: Option<usize>,
    /// Pages rewritten because the board did not hold what we expected.
    pub repaired: usize,
    /// How many times the connection had to be started again.
    pub reconnects: usize,
    /// The speed that worked, worth remembering for this board.
    pub baud: Option<u32>,
}

/// One way to put a program on a board.
pub trait Uploader {
    fn upload(&self, port: &Session, on_progress: OnProgress) -> Result<Report, UploadError>;

    /// What happened step by step, for looking into a failure.
    fn log(&self) -> String {
        String::new()
    }
}

/// Why an upload failed. The text says what happened; [`UploadError::fix`] says what to try.
#[derive(Debug, thiserror::Error)]
pub enum UploadError {
    #[error(transparent)]
    Port(#[from] PortError),
    #[error("The board did not answer.")]
    NoAnswer,
    #[error("The board stopped answering during the upload.")]
    LostContact,
    /// The computer could not use the port. Only this points to the cable.
    #[error("The port stopped working during the upload: {0}.")]
    PortLost(std::io::Error),
    #[error("This is not an ATmega328P: its signature is {0:02X} {1:02X} {2:02X}. Nothing was written.")]
    WrongChip(u8, u8, u8),
    #[error("The program needs {needed} bytes, but this board has room for {available}. Nothing was written.")]
    TooBig { needed: usize, available: usize },
    #[error("The program is empty. Nothing was written.")]
    Empty,
    #[error("The board's memory at 0x{address:04X} does not hold what was written.")]
    VerifyFailed { address: usize },
    #[error("The build file is damaged: {0}")]
    BadFile(#[from] HexError),
    #[error("The build is for {built_for}, but the connected chip is {found}. Nothing was written.")]
    ChipMismatch { built_for: String, found: String },
    #[error("{0}")]
    Esp(String),
    /// The tool of a board's package failed.
    #[error("{name} could not upload: {message}")]
    Tool {
        name: String,
        message: String,
        /// Everything it said.
        output: String,
    },
    #[error("The board's package lacks its upload tool, {0}.")]
    NoTool(String),
    #[error("{0}")]
    Package(String),
    #[error("The board did not start its bootloader. Nothing was written.")]
    NoBootloader,
    #[error("{0} is a simulated port, which this uploader cannot use.")]
    Simulated(String),
    #[error("{0}")]
    File(#[from] std::io::Error),
}

impl UploadError {
    /// The most likely cure, in plain words.
    pub fn fix(&self) -> Option<&'static str> {
        Some(match self {
            UploadError::NoAnswer => {
                "Check that the right board and port are selected, and unplug anything on pins 0 and 1. On an ESP32, hold the BOOT button while connecting."
            }
            UploadError::LostContact => {
                "Press the board's reset button and upload again. If that does not help, unplug anything on pins 0 and 1, and check that the right board is selected. Nothing is broken: the bootloader is untouched."
            }
            UploadError::PortLost(_) => {
                "Unplug the board, plug it in again, and upload once more. If it happens again, try another USB cable. The bootloader is untouched."
            }
            UploadError::WrongChip(..) | UploadError::ChipMismatch { .. } => {
                "Select the board that is really connected, then run again."
            }
            UploadError::TooBig { .. } => {
                "Remove a library you do not need, or move constant text into flash with F()."
            }
            UploadError::VerifyFailed { .. } => {
                "Upload once more. If it fails at the same address again, that part of the chip's memory is worn out."
            }
            UploadError::NoTool(_) => "Remove the board's package under Libraries and boards, then install it again.",
            UploadError::NoBootloader => {
                "Press the board's reset button twice, quickly. Then pick the port that appears, and run again."
            }
            UploadError::BadFile(_) => "Compile again. If that does not help, clear the build cache.",
            _ => return None,
        })
    }
}
