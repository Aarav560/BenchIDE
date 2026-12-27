use std::path::Path;

use addr2line::Loader;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{ElfError, readable, unreadable};

/// What a crashed ESP32 wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    /// The chip's own words, such as `LoadProhibited`.
    pub reason: String,
    pub addresses: Vec<u32>,
    /// The address that was read or written when that was the problem.
    pub target: Option<u32>,
    /// The first digits of the program's SHA-256, if the chip gave them.
    pub program: Option<String>,
    /// RISC-V chips print registers and raw stack instead of a list of calls.
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Frame {
    pub address: u32,
    pub function: String,
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Crash {
    pub reason: String,
    /// The reason in plain words, if we know it.
    pub meaning: String,
    /// Innermost first.
    pub frames: Vec<Frame>,
    /// Whether the board ran this very program. `None` when the chip did not say.
    pub same_program: Option<bool>,
    pub partial: bool,
}

fn hex(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix("0x")?;
    let end = digits.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(digits.len());
    u32::from_str_radix(&digits[..end], 16).ok()
}

/// The number after `name` and a colon, as in `EXCVADDR: 0x00000000`.
fn register(text: &str, name: &str) -> Option<u32> {
    text.match_indices(name).find_map(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].trim_start().strip_prefix(':')?;
        (!before.is_some_and(char::is_alphanumeric))
            .then(|| hex(after))
            .flatten()
    })
}

/// Finds the last crash in text from the board. Returns `None` until it is complete.
pub fn find_crash(text: &str) -> Option<Report> {
    const STARTS: [&str; 4] = [
        "Guru Meditation Error",
        "abort() was called",
        "assert failed",
        "Stack smashing protect",
    ];
    let start = STARTS.iter().filter_map(|s| text.rfind(s)).max()?;
    let text = &text[start..];
    let first = text.lines().next().unwrap_or_default().trim();
    // "Core  1 panic'ed (LoadProhibited). Exception was unhandled."
    let reason = match first.split_once("panic'ed (").and_then(|(_, r)| r.split_once(')')) {
        Some((reason, _)) => reason.to_string(),
        None => first.chars().take(200).collect(),
    };
    let program = text
        .split_once("ELF file SHA256:")
        .map(|(_, t)| {
            t.trim_start()
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .collect::<String>()
        })
        .filter(|p| p.len() >= 8);
    let mut report = Report {
        reason,
        program,
        target: register(text, "EXCVADDR").or_else(|| register(text, "MTVAL")),
        ..Report::default()
    };
    if let Some((_, trace)) = text.split_once("Backtrace:") {
        let (line, _) = trace.trim_start_matches(' ').split_once('\n')?; // a line without its end is still arriving
        report.addresses = line
            .split_whitespace()
            .filter_map(|pair| hex(pair.split(':').next()?))
            .take(100)
            .collect();
    } else {
        report.partial = true;
        report.addresses = [register(text, "MEPC")?, register(text, "RA")?].into();
    }
    (!report.addresses.is_empty()).then_some(report)
}

/// Finds the functions and lines that a crash report names.
pub fn decode(elf: &Path, report: &Report) -> Result<Crash, ElfError> {
    let loader = Loader::new(elf).map_err(unreadable)?;
    let mut frames = Vec::new();
    for &address in &report.addresses {
        let before = frames.len();
        let mut found = loader.find_frames(address.into()).map_err(unreadable)?;
        while let Some(frame) = found.next().map_err(unreadable)? {
            let function = frame
                .function
                .as_ref()
                .and_then(|f| f.raw_name().ok().map(|n| readable(&n)));
            let location = frame.location.as_ref();
            frames.push(Frame {
                address,
                function: function.unwrap_or_default(),
                file: location.and_then(|l| l.file).unwrap_or_default().to_string(),
                line: location.and_then(|l| l.line).unwrap_or_default(),
            });
        }
        if frames.len() == before {
            // Code in the chip's ROM, or a damaged stack.
            let function = loader.find_symbol(address.into()).map(readable).unwrap_or_default();
            frames.push(Frame {
                address,
                function,
                file: String::new(),
                line: 0,
            });
        }
    }
    let same_program = match &report.program {
        Some(start) => {
            let digest = Sha256::digest(std::fs::read(elf).map_err(unreadable)?);
            let digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            Some(digest.starts_with(&start.to_ascii_lowercase()))
        }
        None => None,
    };
    Ok(Crash {
        meaning: meaning(report),
        reason: report.reason.clone(),
        frames,
        same_program,
        partial: report.partial,
    })
}

fn meaning(report: &Report) -> String {
    let near_zero = report.target.is_some_and(|t| t < 0x1000);
    let text = match report.reason.as_str() {
        "LoadProhibited" | "Load access fault" if near_zero => "It read through a pointer that is null.",
        "StoreProhibited" | "Store access fault" if near_zero => "It wrote through a pointer that is null.",
        "LoadProhibited" | "Load access fault" => {
            "It read from an address that is not memory: often a pointer that is no longer valid or an index past the end of an array."
        }
        "StoreProhibited" | "Store access fault" => {
            "It wrote to an address that is not memory: often a pointer that is no longer valid or an index past the end of an array."
        }
        "InstrFetchProhibited" | "Instruction access fault" => {
            "It jumped to an address that is not code: often a function pointer that was never set."
        }
        "IllegalInstruction" | "Illegal instruction" => {
            "It ran something that is not code. A function that should return a value but does not, or a damaged stack, can cause this."
        }
        "IntegerDivideByZero" => "It divided by zero.",
        "LoadStoreAlignment" => "It read or wrote a number at an odd address.",
        r if r.starts_with("Interrupt wdt timeout") => {
            "An interrupt, or code that switches interrupts off, took too long."
        }
        r if r.contains("Stack canary") || r.starts_with("Stack") => {
            "A task used more stack than it has. Large local arrays and deep recursion do this."
        }
        r if r.starts_with("Cache disabled") => {
            "An interrupt ran code from flash while flash was busy. Mark the function IRAM_ATTR."
        }
        r if r.starts_with("abort()") => "The program stopped itself, often because memory ran out or a check failed.",
        r if r.starts_with("assert failed") => "A check in the code failed.",
        _ => "",
    };
    text.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = include_str!("../tests/esp32-crash.txt");

    #[test]
    fn reads_what_a_real_esp32_program_wrote() {
        let report = find_crash(REAL).unwrap();
        assert_eq!(report.reason, "LoadProhibited");
        assert_eq!(report.addresses, [0x400d_1a56, 0x400d_1a63, 0x400d_4375, 0x400f_47bd]);
        assert_eq!((report.target, report.partial), (Some(0), false));
        assert_eq!(report.program.as_deref(), Some("f1671bd16"));
        assert!(meaning(&report).contains("null"));
    }

    #[test]
    fn waits_for_the_end_of_the_backtrace() {
        let cut = REAL.find("0x400d4375").unwrap();
        assert_eq!(find_crash(&REAL[..cut]), None);
        assert_eq!(find_crash("all is well"), None);
    }

    #[test]
    fn risc_v_gives_only_two_places() {
        let text = "Guru Meditation Error: Core  0 panic'ed (Store access fault). Exception was unhandled.\n\n\
            Core  0 register dump:\nMEPC    : 0x4200a1b2  RA      : 0x4200a1a0  SP      : 0x3fc95e10\n\
            MCAUSE  : 0x00000007  MTVAL   : 0x00000004  MHARTID : 0x00000000\n";
        let report = find_crash(text).unwrap();
        assert_eq!(
            (report.addresses.as_slice(), report.partial),
            ([0x4200_a1b2, 0x4200_a1a0].as_slice(), true)
        );
        assert_eq!(meaning(&report), "It wrote through a pointer that is null.");
    }

    #[test]
    fn noise_never_panics() {
        for i in (0..REAL.len()).step_by(7) {
            let mut bytes = REAL.as_bytes().to_vec();
            bytes[i] = b'\xff';
            let text = String::from_utf8_lossy(&bytes);
            let _ = find_crash(&text);
            let _ = find_crash(text.get(i..).unwrap_or_default());
        }
        assert_eq!(find_crash("Guru Meditation Error\nBacktrace: 0xzz é:é\n"), None);
    }
}
