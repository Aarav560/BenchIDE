use std::io;
use std::time::Duration;

use serde::Serialize;

use crate::PortError;

#[cfg(unix)]
pub type NativePort = serialport::TTYPort;
#[cfg(windows)]
pub type NativePort = serialport::COMPort;

/// How long one read may block. Short, so the port thread also notices writes and borrow requests.
pub(crate) const READ_TIMEOUT: Duration = Duration::from_millis(10);

/// How long one write may take. A page of an Uno takes 11.5 ms on the wire, so the time limit for reads would make
/// Windows cut it short, and not every driver then says correctly how much was sent.
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);

/// An open serial connection, real or simulated.
pub trait Link: Send {
    /// Waits briefly for data. `Ok(0)` means none arrived in time; an error means the port is gone.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize>;
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn baud(&self) -> u32;
    fn set_baud(&mut self, baud: u32) -> io::Result<()>;
    /// Sets the DTR and RTS lines, which are wired to reset on most boards.
    fn set_control(&mut self, dtr: bool, rts: bool) -> io::Result<()>;
    /// Throws away bytes that arrived but were not read yet.
    fn clear_input(&mut self) -> io::Result<()>;
    /// The operating system's own port, for libraries that insist on it. `None` when simulated.
    fn into_native(self: Box<Self>) -> Option<NativePort>;
}

/// Opens links by name. Tests swap in a simulated one.
pub trait Opener: Send + Sync {
    fn open(&self, port: &str, baud: u32) -> Result<Box<dyn Link>, PortError>;
}

/// Opens real ports.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemOpener;

impl Opener for SystemOpener {
    fn open(&self, port: &str, baud: u32) -> Result<Box<dyn Link>, PortError> {
        let port = serialport::new(port, baud)
            .timeout(READ_TIMEOUT)
            // Boards with native USB send nothing until DTR is on.
            .dtr_on_open(true)
            .open_native()
            .map_err(|e| PortError::from_serial(port, e))?;
        Ok(Box::new(SystemLink { port, baud }))
    }
}

/// Wraps a port that a library handed back, so a session can go on using it.
pub fn link_from_native(mut port: NativePort, baud: u32) -> io::Result<Box<dyn Link>> {
    use serialport::SerialPort;
    port.set_timeout(READ_TIMEOUT)?;
    port.set_baud_rate(baud)?;
    Ok(Box::new(SystemLink { port, baud }))
}

/// A port that takes nothing for the whole time limit has failed.
fn write_all(port: &mut NativePort, mut rest: &[u8]) -> io::Result<()> {
    while !rest.is_empty() {
        match io::Write::write(port, rest) {
            Ok(0) => return Err(io::ErrorKind::TimedOut.into()),
            Ok(n) => rest = &rest[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

struct SystemLink {
    port: NativePort,
    baud: u32,
}

impl Link for SystemLink {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match io::Read::read(&mut self.port, buffer) {
            Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => Ok(0),
            // On Unix a hung-up port reads as end of file, not as an error.
            Ok(0) if cfg!(unix) => Err(io::ErrorKind::BrokenPipe.into()),
            other => other,
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        use serialport::SerialPort;
        // The port has one time limit for both directions.
        self.port.set_timeout(WRITE_TIMEOUT)?;
        let result = write_all(&mut self.port, bytes);
        self.port.set_timeout(READ_TIMEOUT)?;
        result
    }

    fn baud(&self) -> u32 {
        self.baud
    }

    fn set_baud(&mut self, baud: u32) -> io::Result<()> {
        serialport::SerialPort::set_baud_rate(&mut self.port, baud)?;
        self.baud = baud;
        Ok(())
    }

    fn set_control(&mut self, dtr: bool, rts: bool) -> io::Result<()> {
        use serialport::SerialPort;
        self.port.write_data_terminal_ready(dtr)?;
        self.port.write_request_to_send(rts)?;
        Ok(())
    }

    fn clear_input(&mut self) -> io::Result<()> {
        use serialport::{ClearBuffer, SerialPort};
        Ok(self.port.clear(ClearBuffer::Input)?)
    }

    fn into_native(self: Box<Self>) -> Option<NativePort> {
        Some(self.port)
    }
}

/// A port as the operating system describes it. The USB ids alone do not identify a
/// board: a CH340 chip looks the same on an Uno clone and on an ESP32.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PortInfo {
    pub name: String,
    pub usb: Option<(u16, u16)>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
}

pub fn list_ports() -> Result<Vec<PortInfo>, PortError> {
    let ports = serialport::available_ports().map_err(|e| PortError::from_serial("Serial ports", e))?;
    Ok(ports
        .into_iter()
        .map(|p| {
            let (usb, product, serial_number) = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => (Some((u.vid, u.pid)), u.product, u.serial_number),
                _ => (None, None, None),
            };
            PortInfo {
                name: p.port_name,
                usb,
                product,
                serial_number,
            }
        })
        .collect())
}
