//! Turns raw serial bytes into readings. No I/O happens here.
//!
//! Serial data is untrusted: noise, a wrong baud rate or a half-sent line are normal.
//! Nothing in this crate may panic on any input, and a reading that cannot be
//! understood is counted instead of being guessed at.

mod detect;
mod parser;
mod sketch;

pub use detect::{Detection, detect};
pub use parser::Parser;
pub use sketch::{SerialPorts, serial_baud};

use serde::{Deserialize, Serialize};

/// How a sketch writes its readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    /// `angle,distance.` with whole numbers: the first full stop after the comma ends the reading.
    Radar,
    /// `angle,distance.` where the distance has decimals (`90,12.50.`): the second full stop ends it.
    RadarDecimal,
    /// One line per reading, values separated by commas, semicolons or tabs.
    Csv,
    /// One line per reading, `label:value` pairs.
    Labels,
    /// One JSON object per line.
    JsonLines,
}

impl Format {
    pub const ALL: [Format; 5] = [
        Format::Radar,
        Format::RadarDecimal,
        Format::Csv,
        Format::Labels,
        Format::JsonLines,
    ];

    /// The built-in panel that suits this format best.
    pub fn suggested_panel(self) -> &'static str {
        match self {
            Format::Radar | Format::RadarDecimal => "radar",
            Format::Csv | Format::Labels | Format::JsonLines => "plot",
        }
    }
}

/// One complete reading. Values are always finite.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    pub name: String,
    pub value: f64,
}

impl Reading {
    pub fn get(&self, name: &str) -> Option<f64> {
        self.fields.iter().find(|f| f.name == name).map(|f| f.value)
    }
}
