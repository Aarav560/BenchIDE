use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bench_ports::{Chunk, Link, Opener, PortError, PortInfo, Recording, SimBoard, SimOpener, SystemOpener};
use serde::Serialize;

/// The port name of the board that exists only in memory.
pub const SIMULATOR: &str = "Simulator";

/// Boards offered in the picker. Uno and ESP32 use our own uploaders, the others the tool of their package.
pub const KNOWN: [(&str, &str); 8] = [
    ("arduino:avr:uno", "Arduino Uno"),
    ("esp32:esp32:esp32", "ESP32"),
    ("esp32:esp32:esp32s3", "ESP32-S3"),
    ("esp32:esp32:esp32c3", "ESP32-C3"),
    ("esp32:esp32:esp32c6", "ESP32-C6"),
    ("arduino:avr:nano", "Arduino Nano"),
    ("arduino:avr:mega", "Arduino Mega"),
    ("arduino:avr:leonardo", "Arduino Leonardo"),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Board {
    pub port: String,
    /// Empty when the USB id fits several boards and the user has not picked one yet.
    pub fqbn: Option<String>,
    pub name: String,
    pub simulated: bool,
}

/// Only ids that belong to one board are trusted. A CH340 or CP2102 chip sits on Uno clones and ESP32 boards alike.
fn from_usb(usb: (u16, u16)) -> Option<&'static str> {
    match usb {
        (0x2341 | 0x2A03, 0x0043 | 0x0001 | 0x0243) => Some("arduino:avr:uno"),
        (0x2341 | 0x2A03, 0x0042 | 0x0010 | 0x0242) => Some("arduino:avr:mega"),
        (0x2341 | 0x2A03, 0x0036 | 0x8036) => Some("arduino:avr:leonardo"),
        _ => None,
    }
}

/// A board's name without the choices from its menus: `arduino:avr:nano:cpu=atmega328old` is a Nano.
pub fn plain(fqbn: &str) -> &str {
    fqbn.match_indices(':').nth(2).map_or(fqbn, |(at, _)| &fqbn[..at])
}

pub fn describe(ports: Vec<PortInfo>, picked: &HashMap<String, String>) -> Vec<Board> {
    let real = ports.into_iter().filter(|p| p.usb.is_some()).map(|p| {
        let fqbn = picked
            .get(&p.name)
            .cloned()
            .or_else(|| p.usb.and_then(from_usb).map(String::from));
        let known = fqbn
            .as_ref()
            .and_then(|f| KNOWN.iter().find(|(k, _)| *k == plain(f)))
            .map(|(_, name)| name.to_string());
        let name = known
            .or_else(|| fqbn.clone())
            .or(p.product)
            .unwrap_or_else(|| "Unknown board".into());
        Board {
            port: p.name,
            fqbn,
            name,
            simulated: false,
        }
    });
    let simulator = Board {
        port: SIMULATOR.into(),
        fqbn: Some("arduino:avr:uno".into()),
        name: "Simulated Uno".into(),
        simulated: true,
    };
    real.chain([simulator]).collect()
}

/// Recordings that are played back show up as ports whose names start like this.
const REPLAY: &str = "Recording ";

pub fn is_simulated(port: &str) -> bool {
    port == SIMULATOR || port.starts_with(REPLAY)
}

/// Opens real ports, and the simulator and recordings by their names.
#[derive(Clone)]
pub struct Ports {
    simulator: Arc<SimOpener>,
    replays: Arc<Mutex<Vec<String>>>,
}

impl Ports {
    /// Returns the name of the port that plays the recording.
    pub fn replay(&self, name: &str, recording: Recording) -> String {
        let port = format!("{REPLAY}{name}");
        self.simulator.add(&port, SimBoard::new(recording).repeating());
        let mut replays = self.replays.lock().unwrap_or_else(PoisonError::into_inner);
        if !replays.contains(&port) {
            replays.push(port.clone());
        }
        port
    }

    pub fn replays(&self) -> Vec<Board> {
        let replays = self.replays.lock().unwrap_or_else(PoisonError::into_inner);
        let board = |port: &String| Board {
            port: port.clone(),
            fqbn: Some("arduino:avr:uno".into()),
            name: port.clone(),
            simulated: true,
        };
        replays.iter().map(board).collect()
    }
}

impl Default for Ports {
    fn default() -> Self {
        let simulator = Arc::new(SimOpener::default());
        simulator.add(SIMULATOR, SimBoard::new(radar()).repeating());
        Ports {
            simulator,
            replays: Arc::default(),
        }
    }
}

impl Opener for Ports {
    fn open(&self, port: &str, baud: u32) -> Result<Box<dyn Link>, PortError> {
        if is_simulated(port) {
            self.simulator.open(port, baud)
        } else {
            SystemOpener.open(port, baud)
        }
    }
}

/// The tutorial radar sketch in front of three objects, one of them moving. Eight sweeps, then again.
fn radar() -> Recording {
    let sweep = || (15..165).chain((16..=165).rev());
    let angles: Vec<i32> = (0..4).flat_map(|_| sweep()).collect();
    let total = angles.len() as f64;
    let chunks = angles.iter().enumerate().map(|(i, &angle)| {
        let a = f64::from(angle);
        let turn = TAU * i as f64 / total;
        let things = [
            (42.0, 9.0, 24.0),
            (88.0 + 14.0 * turn.sin(), 6.0, 16.0 + 4.0 * (2.0 * turn).cos()),
            (128.0, 12.0, 32.0),
        ];
        let echo = things.iter().find(|(centre, half, _)| (a - centre).abs() < *half);
        let distance = echo.map_or(62.0 + 18.0 * (a * 1.7).sin().abs(), |(centre, _, d)| {
            d + (a - centre).abs() * 0.18
        });
        Chunk {
            at: Duration::from_millis(32 * i as u64),
            bytes: format!("{angle},{}.", distance.round()).into_bytes(),
        }
    });
    Recording {
        baud: 9600,
        chunks: chunks.collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, usb: Option<(u16, u16)>) -> PortInfo {
        PortInfo {
            name: name.into(),
            usb,
            product: Some("USB Serial".into()),
            serial_number: None,
        }
    }

    #[test]
    fn a_shared_usb_chip_is_not_guessed() {
        let picked = HashMap::from([("COM7".to_string(), "esp32:esp32:esp32".to_string())]);
        let ports = vec![
            port("COM1", None),
            port("COM3", Some((0x2341, 0x43))),
            port("COM5", Some((0x1A86, 0x7523))),
            port("COM7", Some((0x1A86, 0x7523))),
        ];
        let boards = describe(ports, &picked);
        let names: Vec<_> = boards
            .iter()
            .map(|b| (b.port.as_str(), b.name.as_str(), b.fqbn.is_some()))
            .collect();
        assert_eq!(
            names,
            [
                ("COM3", "Arduino Uno", true),
                ("COM5", "USB Serial", false),
                ("COM7", "ESP32", true),
                ("Simulator", "Simulated Uno", true)
            ]
        );
    }

    #[test]
    fn the_simulated_radar_is_recognised() {
        let bytes: Vec<u8> = radar().chunks.into_iter().flat_map(|c| c.bytes).collect();
        assert_eq!(
            bench_stream::detect(&bytes[..600]),
            bench_stream::Detection::Found(bench_stream::Format::Radar)
        );
    }
}
