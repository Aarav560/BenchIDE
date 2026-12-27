use crate::{Field, Format, Reading};

/// Longer than any sensible reading. Without a limit, a stream that never sends
/// its terminator would grow the buffer for ever.
const MAX_READING: usize = 4096;
const MAX_FIELDS: usize = 256;

/// Splits a byte stream into readings. Results do not depend on how the bytes
/// were divided into chunks.
#[derive(Debug, Clone)]
pub struct Parser {
    format: Format,
    buffer: Vec<u8>,
    /// Drop everything up to the next terminator: we may have joined mid-reading.
    skipping: bool,
    /// Inside a line that starts with `~`: the app's pin helper, not the sketch's data.
    helper: bool,
    last: u8,
    header: Vec<String>,
    seen_csv: bool,
    bad: u64,
}

impl Parser {
    /// A parser for a stream seen from its very first byte.
    pub fn new(format: Format) -> Self {
        Parser {
            format,
            buffer: Vec::new(),
            skipping: false,
            helper: false,
            last: b'\n',
            header: Vec::new(),
            seen_csv: false,
            bad: 0,
        }
    }

    /// A parser that joins a stream already in progress. The first reading is
    /// dropped, because `15,38.` might be the tail of `115,38.` and nobody could tell.
    pub fn joining(format: Format) -> Self {
        Parser {
            skipping: true,
            last: 0,
            ..Parser::new(format)
        }
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Readings that could not be understood so far.
    pub fn bad(&self) -> u64 {
        self.bad
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Reading> {
        let mut out = Vec::new();
        for &byte in bytes {
            let starts = std::mem::replace(&mut self.last, byte) == b'\n';
            self.helper = if self.helper {
                !starts || byte == b'~'
            } else {
                starts && byte == b'~'
            };
            if self.helper {
                continue;
            }
            if !self.ends_with(byte) {
                if self.buffer.len() < MAX_READING {
                    self.buffer.push(byte);
                } else if !self.skipping {
                    self.skipping = true;
                    self.bad += 1;
                }
                continue;
            }
            let raw = std::mem::take(&mut self.buffer);
            if std::mem::take(&mut self.skipping) {
                continue;
            }
            match self.parse(&raw) {
                Parsed::Reading(fields) => out.push(Reading { fields }),
                Parsed::Nothing => {}
                Parsed::Bad => self.bad += 1,
            }
        }
        out
    }

    /// Does this byte complete the reading held in the buffer?
    fn ends_with(&self, byte: u8) -> bool {
        let stops = match self.format {
            Format::Radar => 1,
            Format::RadarDecimal => 2,
            _ => return byte == b'\n',
        };
        if byte != b'.' {
            return false;
        }
        match self.buffer.iter().rposition(|&b| b == b',') {
            Some(comma) => self.buffer[comma..].iter().filter(|&&b| b == b'.').count() + 1 == stops,
            // A stop with no comma before it: the comma was lost, or we joined mid-reading.
            None => true,
        }
    }

    fn parse(&mut self, raw: &[u8]) -> Parsed {
        let Ok(text) = std::str::from_utf8(raw) else {
            return Parsed::Bad;
        };
        let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        if text.is_empty() {
            return Parsed::Nothing;
        }
        let fields = match self.format {
            Format::Radar | Format::RadarDecimal => radar(text),
            Format::Csv => return self.csv(text),
            Format::Labels => labels(text),
            Format::JsonLines => json(text),
        };
        fields.map_or(Parsed::Bad, Parsed::Reading)
    }

    fn csv(&mut self, text: &str) -> Parsed {
        let first = !std::mem::replace(&mut self.seen_csv, true);
        let cells: Vec<&str> = split_csv(text).collect();
        if cells.len() > MAX_FIELDS {
            return Parsed::Bad;
        }
        let values: Option<Vec<f64>> = cells.iter().map(|c| number(c)).collect();
        match values {
            Some(values) => Parsed::Reading(
                values
                    .into_iter()
                    .enumerate()
                    .map(|(i, value)| Field {
                        name: self.column(i, cells.len()),
                        value,
                    })
                    .collect(),
            ),
            // A first line made only of words names the columns.
            None if first && cells.iter().all(|c| is_label(c)) => {
                self.header = cells.iter().map(|c| c.to_string()).collect();
                Parsed::Nothing
            }
            None => Parsed::Bad,
        }
    }

    fn column(&self, index: usize, count: usize) -> String {
        match self.header.get(index) {
            Some(name) if self.header.len() == count => name.clone(),
            _ => format!("value{}", index + 1),
        }
    }
}

enum Parsed {
    Reading(Vec<Field>),
    Nothing,
    Bad,
}

fn radar(text: &str) -> Option<Vec<Field>> {
    let (angle, distance) = text.split_once(',')?;
    let (angle, distance) = (number(angle)?, number(distance)?);
    // Outside a full turn it is not an angle, so a digit was lost or repeated.
    if !(-360.0..=360.0).contains(&angle) || distance < 0.0 {
        return None;
    }
    Some(vec![field("angle", angle), field("distance", distance)])
}

fn labels(text: &str) -> Option<Vec<Field>> {
    let mut fields = Vec::new();
    // "temp: 21.5, hum: 40" and "temp:21.5 hum:40" both occur in the wild.
    let mut rest = text;
    while let Some((name, tail)) = rest.split_once([':', '=']) {
        let name = name.trim_matches(|c: char| c.is_whitespace() || c == ',' || c == ';');
        let tail = tail.trim_start();
        let end = tail
            .find(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .unwrap_or(tail.len());
        if !is_label(name) || fields.len() == MAX_FIELDS {
            return None;
        }
        fields.push(field(name, number(&tail[..end])?));
        rest = &tail[end..];
    }
    let leftover = rest.trim_matches(|c: char| c.is_whitespace() || c == ',' || c == ';');
    (!fields.is_empty() && leftover.is_empty()).then_some(fields)
}

fn json(text: &str) -> Option<Vec<Field>> {
    let serde_json::Value::Object(object) = serde_json::from_str(text).ok()? else {
        return None;
    };
    let mut fields = Vec::new();
    flatten("", &object, &mut fields);
    (!fields.is_empty() && fields.len() <= MAX_FIELDS).then_some(fields)
}

/// `{"imu":{"x":1}}` becomes `imu.x`. serde_json limits nesting, so this cannot overflow the stack.
fn flatten(prefix: &str, object: &serde_json::Map<String, serde_json::Value>, out: &mut Vec<Field>) {
    use serde_json::Value;
    for (key, value) in object {
        let name = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            Value::Number(n) => out.extend(n.as_f64().filter(|v| v.is_finite()).map(|v| field(&name, v))),
            Value::Bool(b) => out.push(field(&name, f64::from(*b))),
            Value::Object(inner) => flatten(&name, inner, out),
            _ => {}
        }
    }
}

pub(crate) fn split_csv(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', ';', '\t']).map(str::trim)
}

/// Arduino prints `nan`, `inf` and `ovf` for bad floats. None of them can be drawn.
pub(crate) fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

pub(crate) fn is_label(text: &str) -> bool {
    text.chars().any(char::is_alphabetic) && text.len() <= 64 && !text.chars().any(char::is_control)
}

fn field(name: &str, value: f64) -> Field {
    Field {
        name: name.to_string(),
        value,
    }
}
