use std::fmt::Write;
use std::sync::{Arc, Mutex, PoisonError};

use bench_ports::{Link, Session};

use crate::stk500::{Bootloader, PAGE, Timing};
use crate::{OnProgress, Phase, Progress, Report, UploadError, Uploader};

/// The bootloader starts here on an Uno. Nothing at or above this address is ever written.
pub const UNO_FLASH_END: usize = 0x7E00;
const SIGNATURE: [u8; 3] = [0x1E, 0x95, 0x0F];
const BAUD: u32 = 115_200;
const ATTEMPTS: usize = 3;
const REPAIR_ROUNDS: usize = 2;

/// Uploads to an Uno: predict which pages changed, write them, then read back the whole image.
///
/// `previous` is only a guess at what the board holds. If it is wrong, because another program
/// flashed the board, the read-back finds the difference and repairs it. With no guess, every
/// page is written. See `docs/PLAN.md`, section 2.1, for why this beats reading first.
#[derive(Debug, Clone)]
pub struct UnoUploader {
    image: Vec<u8>,
    previous: Option<Vec<u8>>,
    timing: Timing,
    log: Arc<Mutex<String>>,
}

impl UnoUploader {
    /// Refuses an image that is empty or would reach the bootloader.
    pub fn new(image: Vec<u8>, previous: Option<Vec<u8>>) -> Result<Self, UploadError> {
        if image.is_empty() {
            return Err(UploadError::Empty);
        }
        if image.len() > UNO_FLASH_END {
            return Err(UploadError::TooBig {
                needed: image.len(),
                available: UNO_FLASH_END,
            });
        }
        Ok(UnoUploader {
            image,
            previous,
            timing: Timing::default(),
            log: Arc::default(),
        })
    }

    pub fn with_timing(mut self, timing: Timing) -> Self {
        self.timing = timing;
        self
    }

    fn note(&self, text: std::fmt::Arguments) {
        let _ = writeln!(self.log.lock().unwrap_or_else(PoisonError::into_inner), "{text}");
    }

    fn page(&self, page: usize) -> [u8; PAGE] {
        padded(&self.image, page)
    }

    fn predicted(&self) -> Vec<usize> {
        let pages = 0..self.image.len().div_ceil(PAGE);
        match &self.previous {
            // A page the old image did not reach holds leftovers we know nothing about.
            Some(old) => pages
                .filter(|&p| p * PAGE >= old.len() || padded(old, p) != self.page(p))
                .collect(),
            None => pages.collect(),
        }
    }

    /// Does the board hold our bytes in this page? Leftovers after the end of the image do not count.
    fn matches(&self, page: usize, found: &[u8; PAGE]) -> bool {
        let start = page * PAGE;
        let wanted = &self.image[start..self.image.len().min(start + PAGE)];
        found.starts_with(wanted)
    }

    fn attempt(
        &self,
        link: &mut dyn Link,
        timing: Timing,
        todo: &mut Vec<usize>,
        report: &mut Report,
        on_progress: OnProgress,
    ) -> Result<(), UploadError> {
        let mut boot = Bootloader::enter(link, timing)?;
        self.note(format_args!("  The bootloader answers."));
        let [a, b, c] = boot.signature()?;
        self.note(format_args!(
            "  Signature {a:02X} {b:02X} {c:02X}. Pages to write: {}.",
            todo.len()
        ));
        if [a, b, c] != SIGNATURE {
            boot.leave();
            return Err(UploadError::WrongChip(a, b, c));
        }
        let pages = self.image.len().div_ceil(PAGE);
        let mut check: Vec<usize> = (0..pages).collect();
        for round in 0..=REPAIR_ROUNDS {
            let writing = todo.len();
            // Newest first in `todo`, so a page leaves the list only once the board has confirmed it.
            todo.reverse();
            while let Some(&page) = todo.last() {
                on_progress(Progress {
                    phase: Phase::Writing,
                    done: writing - todo.len(),
                    total: writing,
                });
                boot.write_page(page * PAGE, &self.page(page))?;
                *report.written.get_or_insert(0) += PAGE;
                todo.pop();
            }
            let total = check.len();
            for (done, page) in std::mem::take(&mut check).into_iter().enumerate() {
                on_progress(Progress {
                    phase: Phase::Verifying,
                    done,
                    total,
                });
                if !self.matches(page, &boot.read_page(page * PAGE)?) {
                    todo.push(page);
                }
            }
            if todo.is_empty() {
                on_progress(Progress {
                    phase: Phase::Verifying,
                    done: total,
                    total,
                });
                boot.leave();
                return Ok(());
            }
            if round < REPAIR_ROUNDS {
                report.repaired += todo.len();
            }
            check.clone_from(todo);
        }
        Err(UploadError::VerifyFailed {
            address: todo[0] * PAGE,
        })
    }
}

fn padded(image: &[u8], page: usize) -> [u8; PAGE] {
    let mut out = [0xFF; PAGE];
    let start = (page * PAGE).min(image.len());
    let data = &image[start..image.len().min(start + PAGE)];
    out[..data.len()].copy_from_slice(data);
    out
}

impl Uploader for UnoUploader {
    fn upload(&self, port: &Session, on_progress: OnProgress) -> Result<Report, UploadError> {
        let mut port = port.borrow()?;
        let link = port.link()?;
        link.set_baud(BAUD).map_err(UploadError::PortLost)?;
        let mut report = Report {
            board: "Arduino Uno".into(),
            size: self.image.len(),
            written: Some(0),
            ..Report::default()
        };
        on_progress(Progress {
            phase: Phase::Comparing,
            done: 0,
            total: 1,
        });
        let mut todo = self.predicted();
        for attempt in 1.. {
            on_progress(Progress {
                phase: Phase::Connecting,
                done: attempt - 1,
                total: ATTEMPTS,
            });
            // The same moment again could miss the bootloader again, so each try greets it a little later.
            let timing = Timing {
                boot: self.timing.boot * (2 * attempt as u32 - 1),
                ..self.timing
            };
            self.note(format_args!(
                "Try {attempt}: reset, then a greeting after {} ms at {BAUD} baud.",
                timing.boot.as_millis()
            ));
            let result = self.attempt(link, timing, &mut todo, &mut report, on_progress);
            if let Err(error) = &result {
                self.note(format_args!("  {error} Pages still to write: {}.", todo.len()));
            }
            match result {
                Ok(()) => return Ok(report),
                Err(UploadError::NoAnswer | UploadError::LostContact | UploadError::PortLost(_))
                    if attempt < ATTEMPTS =>
                {
                    report.reconnects += 1;
                    // `attempt` keeps the unfinished pages in write order, newest last.
                    todo.sort_unstable();
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("the loop returns on its last attempt")
    }

    fn log(&self) -> String {
        self.log.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}
