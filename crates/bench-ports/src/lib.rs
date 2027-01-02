//! The only code in the app that opens a serial port.
//!
//! One thread per open port owns the handle and broadcasts what it reads. Everything
//! else (serial view, plotter, panels, recorder, MCP) subscribes. The uploader
//! borrows the port and the thread gets it back whatever happens.

mod link;
mod manager;
mod queue;
mod recording;
mod sim;

pub use link::{Link, NativePort, Opener, PortInfo, SystemOpener, link_from_native, list_ports};
pub use manager::{Borrowed, PortManager, Session};
pub use queue::{Event, Subscription};
pub use recording::{Chunk, Recorder, Recording};
pub use sim::{SimBoard, SimOpener};

/// Why a port could not be used, in words a user can act on.
#[derive(Debug, thiserror::Error)]
pub enum PortError {
    #[error("{0} is not connected. Check the USB cable, or pick another port.")]
    NotFound(String),
    #[error(
        "{0} is in use by another program. Close other serial monitors, such as the Arduino IDE or Processing, and try again."
    )]
    Busy(String),
    #[error("{0} is being used for an upload.")]
    Borrowed(String),
    #[error("{0} was disconnected.")]
    Closed(String),
    #[error("{port}: {source}")]
    Io { port: String, source: std::io::Error },
}

impl PortError {
    pub(crate) fn from_serial(port: &str, error: serialport::Error) -> Self {
        use serialport::ErrorKind;
        use std::io::ErrorKind as Io;
        match error.kind() {
            ErrorKind::NoDevice | ErrorKind::Io(Io::NotFound) => {
                // Windows reports a port held by someone else as "no device" too. Its text says more, but in the
                // language of the computer, so what counts is whether the port is still there.
                if link::list_ports().is_ok_and(|all| all.iter().any(|p| p.name == port)) {
                    PortError::Busy(port.into())
                } else {
                    PortError::NotFound(port.into())
                }
            }
            ErrorKind::Io(Io::PermissionDenied | Io::ResourceBusy) => PortError::Busy(port.into()),
            _ => PortError::Io {
                port: port.into(),
                source: error.into(),
            },
        }
    }
}
