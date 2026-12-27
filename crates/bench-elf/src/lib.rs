//! Reads a compiled program (an ELF file) to explain a crash and to show what fills the memory.

mod crash;
mod memory;

pub use crash::{Crash, Frame, Report, decode, find_crash};
pub use memory::{Memory, Symbol, memory};

#[derive(Debug, thiserror::Error)]
pub enum ElfError {
    #[error("The compiled program cannot be read: {0}")]
    Unreadable(String),
}

fn unreadable(e: impl std::fmt::Display) -> ElfError {
    ElfError::Unreadable(e.to_string())
}

/// `_Z10readSensorv` is `readSensor()`.
fn readable(name: &str) -> String {
    cpp_demangle::Symbol::new(name)
        .ok()
        .and_then(|s| s.demangle().ok())
        .unwrap_or_else(|| name.to_string())
}
