//! Reads which pins a board has from its own package, so that any board that is installed gets a map.
//!
//! Every package describes its pins to the compiler in `pins_arduino.h` or `variant.h`. This reads the part of the
//! C preprocessor those files use: conditions, includes from the package, and names for numbers. Anything it cannot
//! work out is left out, never guessed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::Properties;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoardPin {
    pub number: u32,
    /// What is usually written in a sketch: `13`, `A0` or `PA5`.
    pub label: String,
    /// Every name the package gives it, such as `SDA` or `LED_BUILTIN`.
    pub names: Vec<String>,
    pub pwm: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct BoardMap {
    /// The processor, such as `atmega328p`.
    pub chip: String,
    /// Whether these are all pins that a sketch can use. Some packages only name a few.
    pub complete: bool,
    pub pins: Vec<BoardPin>,
}

/// Files this large or this deeply nested are not pin definitions.
const DEEPEST: usize = 12;
const LARGEST: u64 = 2 * 1024 * 1024;
const MOST_PINS: u32 = 256;

#[derive(Default)]
struct Reader {
    /// Where includes are looked for, after the folder of the file itself.
    folders: Vec<PathBuf>,
    /// The package. Nothing outside of it is read.
    root: PathBuf,
    names: HashMap<String, String>,
    /// Macros with one argument: its name and the text.
    calls: HashMap<String, (String, String)>,
    /// Names in the order they were given.
    order: Vec<String>,
    /// Names given as constants for a pin, which are pins whatever they are called.
    constants: BTreeSet<String>,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('/') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("//") {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
        } else if let Some(inner) = rest.strip_prefix("/*") {
            let end = inner.find("*/").unwrap_or(inner.len());
            out.extend(inner[..end].chars().filter(|c| *c == '\n'));
            out.push(' ');
            rest = inner.get(end + 2..).unwrap_or_default();
        } else {
            out.push('/');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out.replace("\\\r\n", " ").replace("\\\n", " ")
}

impl Reader {
    fn define(&mut self, name: &str, value: &str) {
        if self.names.insert(name.into(), value.trim().into()).is_none() {
            self.order.push(name.into());
        }
    }

    fn read(&mut self, file: &Path, depth: usize) {
        let Ok(file) = file.canonicalize() else { return };
        if depth > DEEPEST || !file.starts_with(&self.root) || file.metadata().map_or(0, |m| m.len()) > LARGEST {
            return;
        }
        let Ok(bytes) = std::fs::read(&file) else { return };
        let text = without_comments(&String::from_utf8_lossy(&bytes));
        let here = file.parent().unwrap_or(&file).to_path_buf();
        // For each open condition: whether its lines count, and whether a branch was taken already.
        let mut open: Vec<(bool, bool)> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            let on = open.iter().all(|(on, _)| *on);
            let Some(command) = line.strip_prefix('#').map(str::trim) else {
                if on {
                    self.constant(line);
                }
                continue;
            };
            let (word, rest) = command.split_at(command.find(|c| !is_word(c)).unwrap_or(command.len()));
            let rest = rest.trim();
            match word {
                "if" | "ifdef" | "ifndef" => {
                    let yes = on
                        && match word {
                            "if" => self.value(rest).is_some_and(|v| v != 0),
                            "ifdef" => self.is_defined(rest),
                            _ => !self.is_defined(rest),
                        };
                    open.push((yes, yes));
                }
                "elif" | "else" => {
                    let outer = open.len() < 2 || open[..open.len() - 1].iter().all(|(on, _)| *on);
                    let yes = word == "else" || self.value(rest).is_some_and(|v| v != 0);
                    if let Some((on, taken)) = open.last_mut() {
                        *on = outer && yes && !*taken;
                        *taken |= *on;
                    }
                }
                "endif" => drop(open.pop()),
                "define" if on => self.macro_line(rest),
                "undef" if on => drop(self.names.remove(rest)),
                "include" if on => {
                    let name = rest.trim_matches(['"', '<', '>', ' ']);
                    let found = std::iter::once(&here)
                        .chain(&self.folders)
                        .map(|f| f.join(name))
                        .find(|f| f.is_file());
                    if let Some(found) = found {
                        self.read(&found, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }

    fn is_defined(&self, name: &str) -> bool {
        let name = name.split_whitespace().next().unwrap_or_default();
        self.names.contains_key(name) || self.calls.contains_key(name)
    }

    fn macro_line(&mut self, rest: &str) {
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
        let (name, value) = rest.split_at(end);
        if let Some(inner) = value.strip_prefix('(') {
            if let Some((argument, body)) = inner.split_once(')') {
                self.calls
                    .insert(name.into(), (argument.trim().into(), body.trim().into()));
            }
        } else if value.trim() != name {
            // `#define SDA SDA` only says that the name exists.
            self.define(name, value);
        }
    }

    /// `static const uint8_t SDA = 21;`, also several in one line or in an enum.
    fn constant(&mut self, line: &str) {
        for part in line.split([';', ',']) {
            let Some((left, value)) = part.split_once('=') else {
                continue;
            };
            let words: Vec<&str> = left.split_whitespace().collect();
            let Some((name, kind)) = words.split_last() else {
                continue;
            };
            let fixed = kind
                .iter()
                .any(|w| *w == "const" || *w == "constexpr" || w.ends_with("_t"));
            if !name.chars().all(is_word) || !(fixed || kind.is_empty()) || value.contains('{') {
                continue;
            }
            // A number that changes with each line, as in an enum, is not followed.
            if fixed {
                self.constants.insert((*name).into());
            }
            self.define(name, value.trim_end_matches('}'));
        }
    }

    fn value(&self, text: &str) -> Option<i64> {
        self.evaluate(text, None, 0)
    }

    fn evaluate(&self, text: &str, argument: Option<(&str, i64)>, depth: usize) -> Option<i64> {
        if depth > 24 || text.is_empty() {
            return None;
        }
        let mut parser = Parser {
            reader: self,
            rest: text,
            argument,
            depth,
        };
        let value = parser.binary(0)?;
        parser.rest.trim().is_empty().then_some(value)
    }
}

/// The expressions of the preprocessor, by precedence.
struct Parser<'a> {
    reader: &'a Reader,
    rest: &'a str,
    argument: Option<(&'a str, i64)>,
    depth: usize,
}

const OPERATORS: [&[&str]; 9] = [
    &["||"],
    &["&&"],
    &["|"],
    &["^"],
    &["&"],
    &["==", "!="],
    &["<=", ">=", "<", ">"],
    &["+", "-"],
    &["*", "/", "%"],
];

impl<'a> Parser<'a> {
    fn eat(&mut self, token: &str) -> bool {
        self.rest = self.rest.trim_start();
        let next = self.rest.strip_prefix(token);
        // `|` is not the start of `||`.
        let longer = next.is_some_and(|n| matches!(token, "|" | "&") && n.starts_with(token));
        if let (Some(next), false) = (next, longer) {
            self.rest = next;
            return true;
        }
        false
    }

    fn word(&mut self) -> &'a str {
        self.rest = self.rest.trim_start();
        let (word, rest) = self
            .rest
            .split_at(self.rest.find(|c| !is_word(c)).unwrap_or(self.rest.len()));
        self.rest = rest;
        word
    }

    /// `None` when part of it is unknown, except where the other half of `||` or `&&` decides alone.
    fn binary(&mut self, level: usize) -> Option<i64> {
        let Some(operators) = OPERATORS.get(level) else {
            return self.one();
        };
        let mut left = self.binary(level + 1);
        while let Some(operator) = operators.iter().find(|o| self.eat(o)) {
            let right = self.binary(level + 1);
            left = match (*operator, left, right) {
                ("||", Some(a), _) | ("||", _, Some(a)) if a != 0 => Some(1),
                ("&&", Some(0), _) | ("&&", _, Some(0)) => Some(0),
                (o, Some(a), Some(b)) => match o {
                    "||" => Some(i64::from(a != 0 || b != 0)),
                    "&&" => Some(i64::from(a != 0 && b != 0)),
                    "|" => Some(a | b),
                    "^" => Some(a ^ b),
                    "&" => Some(a & b),
                    "==" => Some(i64::from(a == b)),
                    "!=" => Some(i64::from(a != b)),
                    "<=" => Some(i64::from(a <= b)),
                    ">=" => Some(i64::from(a >= b)),
                    "<" => Some(i64::from(a < b)),
                    ">" => Some(i64::from(a > b)),
                    "+" => a.checked_add(b),
                    "-" => a.checked_sub(b),
                    "*" => a.checked_mul(b),
                    "/" => a.checked_div(b),
                    _ => a.checked_rem(b),
                },
                _ => None,
            };
        }
        left
    }

    fn one(&mut self) -> Option<i64> {
        self.depth += 1;
        if self.depth > 60 {
            self.rest = "";
            return None;
        }
        let value = self.primary();
        self.depth -= 1;
        value
    }

    fn primary(&mut self) -> Option<i64> {
        if self.eat("!") {
            return self.one().map(|v| i64::from(v == 0));
        }
        if self.eat("-") {
            return self.one()?.checked_neg();
        }
        if self.eat("(") {
            // A cast, such as `(uint8_t)`, changes nothing here.
            let mut ahead = Parser { ..*self };
            let name = ahead.word();
            if name.ends_with("_t") && ahead.eat(")") {
                self.rest = ahead.rest;
                return self.one();
            }
            let value = self.binary(0);
            return if self.eat(")") { value } else { None };
        }
        let word = self.word();
        if word == "defined" {
            let inside = self.eat("(");
            let name = self.word();
            if inside {
                self.eat(")");
            }
            return Some(i64::from(self.reader.is_defined(name)));
        }
        if word.starts_with(|c: char| c.is_ascii_digit()) {
            let digits = word.trim_end_matches(['u', 'U', 'l', 'L']);
            return match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
                Some(hex) => i64::from_str_radix(hex, 16).ok(),
                None => digits.parse().ok(),
            };
        }
        if let Some((name, value)) = self.argument
            && name == word
        {
            return Some(value);
        }
        if self.rest.trim_start().starts_with('(') {
            self.eat("(");
            let value = self.binary(0);
            if !self.eat(")") {
                return None;
            }
            let (argument, body) = self.reader.calls.get(word)?;
            return self.reader.evaluate(body, Some((argument, value?)), self.depth + 1);
        }
        let text = self.reader.names.get(word)?;
        self.reader.evaluate(text, None, self.depth + 1)
    }
}

/// `PA5`, `P13` or `PIN_PA5`: a pin named after the processor's port.
fn port_name(name: &str) -> Option<&str> {
    let short = name.strip_prefix("PIN_").unwrap_or(name);
    let after = short.strip_prefix('P')?;
    let digits = after.trim_start_matches(|c: char| c.is_ascii_uppercase());
    (after.len() - digits.len() == 1 && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
        .then_some(short)
}

fn numbered<'a>(name: &'a str, start: &str) -> Option<&'a str> {
    let digits = name.strip_prefix(start)?;
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then_some(digits)
}

const KNOWN: [&str; 20] = [
    "SDA",
    "SCL",
    "SDA1",
    "SCL1",
    "MOSI",
    "MISO",
    "SCK",
    "SS",
    "MOSI1",
    "MISO1",
    "SCK1",
    "SS1",
    "TX",
    "RX",
    "TX1",
    "RX1",
    "TX2",
    "RX2",
    "LED_BUILTIN",
    "RGB_BUILTIN",
];

/// Whether a `#define` names a pin. Constants of a pin's type are pins under any name.
fn is_pin_name(name: &str) -> bool {
    KNOWN.contains(&name)
        || port_name(name).is_some()
        || ["A", "D", "DAC", "T", "LED", "LED_BUILTIN_"]
            .iter()
            .any(|s| numbered(name, s).is_some())
}

/// Other spellings of the common names, for packages that only have these.
fn plain_name(name: &str) -> Option<&str> {
    Some(match name {
        "PIN_WIRE_SDA" | "PIN_WIRE0_SDA" | "PIN_I2C_SDA" => "SDA",
        "PIN_WIRE_SCL" | "PIN_WIRE0_SCL" | "PIN_I2C_SCL" => "SCL",
        "PIN_SPI_MOSI" | "PIN_SPI0_MOSI" => "MOSI",
        "PIN_SPI_MISO" | "PIN_SPI0_MISO" => "MISO",
        "PIN_SPI_SCK" | "PIN_SPI0_SCK" => "SCK",
        "PIN_SPI_SS" | "PIN_SPI0_SS" => "SS",
        "PIN_SERIAL_RX" | "PIN_SERIAL1_RX" => "RX",
        "PIN_SERIAL_TX" | "PIN_SERIAL1_TX" => "TX",
        "PIN_LED" | "PIN_LED1" => "LED_BUILTIN",
        _ => numbered(name, "PIN_A").map(|_| &name[4..])?,
    })
}

/// Pins in the sense of the Espressif chips, whose packages only name the special ones.
fn gpio(chip: &str) -> Option<BTreeSet<u32>> {
    let spans: &[(u32, u32)] = match chip {
        "esp32" => &[(0, 19), (21, 23), (25, 27), (32, 39)],
        "esp32s2" => &[(0, 21), (26, 46)],
        "esp32s3" => &[(0, 21), (26, 48)],
        "esp32c2" => &[(0, 20)],
        "esp32c3" => &[(0, 21)],
        "esp32c5" => &[(0, 28)],
        "esp32c6" => &[(0, 30)],
        "esp32c61" => &[(0, 29)],
        "esp32h2" => &[(0, 27)],
        "esp32p4" => &[(0, 54)],
        // 17 stands for the one analog input.
        "esp8266" => &[(0, 17)],
        _ => return None,
    };
    Some(spans.iter().flat_map(|(first, last)| *first..=*last).collect())
}

/// `None` when the package does not say.
pub fn board_map(properties: &Properties) -> Option<BoardMap> {
    let get = |key: &str| properties.get(key).filter(|v| !v.is_empty());
    let path = |key: &str| get(key).map(PathBuf::from).filter(|p| p.is_dir());
    let variant = path("build.variant.path");
    let core = path("build.core.path");
    let root = path("build.board.platform.path").or_else(|| path("runtime.platform.path"));
    // A board may borrow its variant from another package.
    let root = match (&root, variant.as_ref().or(core.as_ref())) {
        (Some(root), Some(used)) if used.starts_with(root) => root.clone(),
        (_, Some(used)) => used.parent()?.parent()?.to_path_buf(),
        _ => return None,
    };
    let config = variant.as_ref().map(|v| v.join("config"));
    let folders: Vec<PathBuf> = variant.into_iter().chain(config).chain(core).collect();
    let mut reader = Reader {
        root: root.canonicalize().ok()?,
        folders: folders.clone(),
        ..Reader::default()
    };

    // For an ARM chip the first only names the core.
    let chip = get("build.mcu")
        .filter(|m| !m.starts_with("cortex"))
        .or(get("build.chip"));
    let chip = chip.or(get("build.mcu")).unwrap_or_default().to_lowercase();
    if let Some(name) = chip.strip_prefix("at") {
        // The compiler's own name for the processor: __AVR_ATmega328P__.
        let family = ["mega", "tiny", "xmega"]
            .iter()
            .find_map(|f| Some((*f, name.strip_prefix(f)?)));
        if let Some((family, model)) = family {
            reader.define(&format!("__AVR_AT{family}{}__", model.to_uppercase()), "1");
        }
        if name.starts_with("90") {
            reader.define(&format!("__AVR_{}__", chip.to_uppercase()), "1");
        }
    } else if chip.starts_with("avr") {
        reader.define(&format!("__AVR_{}__", chip.to_uppercase()), "1");
    }
    if let Some(board) = get("build.board") {
        reader.define(&format!("ARDUINO_{board}"), "1");
    }
    for key in properties.keys().filter(|k| k.starts_with("build.")) {
        for flag in properties.get(key).unwrap_or_default().split_whitespace() {
            if let Some(flag) = flag.trim_matches(['"', '\'']).strip_prefix("-D") {
                let (name, value) = flag.split_once('=').unwrap_or((flag, "1"));
                if !name.is_empty() && name.chars().all(is_word) && !value.contains('{') {
                    reader.define(name, value.trim_matches(['"', '\'', '\\']));
                }
            }
        }
    }

    let special = get("build.variant_h").map(|v| v.trim_matches(['"', '\\']).to_string());
    let files = special
        .into_iter()
        .chain(["pins_arduino.h", "variant.h", "core_pins.h"].map(String::from));
    // The first folder that says anything about its pins is the board's own.
    for file in files {
        if let Some(found) = folders.iter().map(|f| f.join(&file)).find(|f| f.is_file()) {
            reader.read(&found, 0);
        }
    }
    let (pins, complete) = pins(&reader, &chip);
    (!pins.is_empty()).then_some(BoardMap { chip, complete, pins })
}

fn pins(reader: &Reader, chip: &str) -> (Vec<BoardPin>, bool) {
    let known = |name: &str| {
        reader
            .value(reader.names.get(name)?)
            .and_then(|n| u32::try_from(n).ok())
    };
    let range = gpio(chip).or_else(|| {
        // This package writes 31 where a board has no such pin.
        chip.starts_with("rp2")
            .then(|| (0..known("NUM_DIGITAL_PINS").filter(|n| (1..=48).contains(n)).unwrap_or(30)).collect())
    });
    let mut named: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut add = |name: &str, text: &str| {
        let number = reader.value(text).and_then(|v| u32::try_from(v).ok());
        // An RGB light on an ESP32 is given as its pin plus the number of pins.
        let Some(number) = number.filter(|n| *n < MOST_PINS) else {
            return;
        };
        if range.as_ref().is_some_and(|r| !r.contains(&number)) {
            return;
        }
        let names = named.entry(number).or_default();
        if !names.iter().any(|n| n == name) {
            names.push(name.into());
        }
    };
    for name in &reader.order {
        let Some(text) = reader.names.get(name) else { continue };
        let constant = reader.constants.contains(name)
            && ![
                "NUM",
                "COUNT",
                "MAX",
                "SIZE",
                "CHANNEL",
                "FREQ",
                "INTERFACES",
                "BITS",
                "RESOLUTION",
            ]
            .iter()
            .any(|w| name.contains(w));
        if constant || is_pin_name(name) {
            add(name, text);
        } else if let Some(plain) = plain_name(name).filter(|p| !reader.names.contains_key(*p)) {
            add(plain, text);
        }
    }

    let named_by = |start: &str| {
        named
            .values()
            .filter(|n| n.iter().any(|n| numbered(n, start).is_some()))
            .count()
    };
    let ports = named
        .values()
        .filter(|n| n.iter().any(|n| port_name(n).is_some()))
        .count();
    let mut numbers: BTreeSet<u32> = named.keys().copied().collect();
    let mut complete = ports >= 4;
    if let Some(range) = &range {
        // Boards that print D0, D1 … on themselves have no others.
        if named_by("D") < 4 || chip == "esp8266" {
            numbers.extend(range);
        }
        complete = range.is_subset(&numbers);
    } else if ports < 4 {
        let count = [
            "NUM_DIGITAL_PINS",
            "PINS_COUNT",
            "NUM_TOTAL_PINS",
            "CORE_NUM_TOTAL_PINS",
        ]
        .iter()
        .filter_map(|n| reader.value(reader.names.get(*n)?))
        .find(|n| *n > 0);
        if let Some(count) = count.and_then(|n| u32::try_from(n).ok()).filter(|n| *n <= MOST_PINS) {
            numbers.extend(0..count);
            complete = true;
        }
    }

    // Where the digital pins end, a sketch says A0 instead of 14.
    let first_analog = named
        .iter()
        .find(|(_, names)| names.iter().any(|n| n == "A0"))
        .map(|(n, _)| *n)
        .filter(|n| *n > 9 && range.is_none() || chip == "esp8266");
    let pwm = |n: u32| {
        let (argument, body) = reader.calls.get("digitalPinHasPWM")?;
        reader.evaluate(body, Some((argument, i64::from(n))), 0)
    };
    let pins = numbers
        .into_iter()
        .map(|number| {
            let names = named.remove(&number).unwrap_or_default();
            let port = names.iter().find_map(|n| port_name(n)).filter(|_| ports >= 4);
            let analog = names
                .iter()
                .find(|n| numbered(n, "A").is_some())
                .filter(|_| first_analog.is_some_and(|f| number >= f));
            let label = port
                .map(String::from)
                .or_else(|| analog.cloned())
                .unwrap_or_else(|| number.to_string());
            BoardPin {
                pwm: range.is_none() && pwm(number).is_some_and(|v| v != 0),
                names: names.into_iter().filter(|n| *n != label).collect(),
                label,
                number,
            }
        })
        .collect();
    (pins, complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(files: &[(&str, &str)], mcu: &str, extra: &[(&str, &str)]) -> Option<BoardMap> {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let mut lines = vec![
            format!("runtime.platform.path={}", dir.path().display()),
            format!("build.variant.path={}", dir.path().join("variants/v").display()),
            format!("build.mcu={mcu}"),
        ];
        lines.extend(extra.iter().map(|(k, v)| format!("{k}={v}")));
        board_map(&Properties::new(&lines))
    }
    fn pin<'a>(map: &'a BoardMap, label: &str) -> &'a BoardPin {
        map.pins.iter().find(|p| p.label == label).unwrap()
    }

    #[test]
    fn an_uno_has_its_twenty_pins() {
        let map = board(
            &[(
                "variants/v/pins_arduino.h",
                "#define NUM_DIGITAL_PINS 20\n#if defined(__AVR_ATmega8__)\n#define digitalPinHasPWM(p) ((p) == 9)\n#else\n\
                 #define digitalPinHasPWM(p) ((p) == 3 || (p) == 5)\n#endif\n#define PIN_A0 (14)\n\
                 static const uint8_t A0 = PIN_A0; /* analog */\n#define PIN_WIRE_SDA (18)\n\
                 static const uint8_t SDA = PIN_WIRE_SDA;\n#define LED_BUILTIN 13\n",
            )],
            "atmega328p",
            &[],
        )
        .unwrap();
        assert!(map.complete);
        assert_eq!(map.pins.len(), 20);
        assert_eq!(pin(&map, "A0").number, 14);
        assert_eq!(pin(&map, "13").names, ["LED_BUILTIN"]);
        assert!(pin(&map, "3").pwm && !pin(&map, "4").pwm && !pin(&map, "9").pwm);
        assert_eq!(pin(&map, "18").names, ["SDA"]);
    }

    #[test]
    fn an_esp32_shows_every_pin_or_only_the_printed_ones() {
        let all =
            "static const uint8_t LED_BUILTIN = SOC_GPIO_PIN_COUNT + 8;\nstatic const uint8_t TX = 21, RX = 20;\n";
        let map = board(&[("variants/v/pins_arduino.h", all)], "esp32c3", &[]).unwrap();
        assert_eq!(map.pins.len(), 22);
        assert_eq!(
            (pin(&map, "21").names[0].as_str(), pin(&map, "20").names[0].as_str()),
            ("TX", "RX")
        );
        let some: String = (0..5)
            .map(|i| format!("static const uint8_t D{i} = {};\n", i + 2))
            .collect();
        let map = board(&[("variants/v/pins_arduino.h", &some)], "esp32c3", &[]).unwrap();
        assert!(!map.complete);
        assert_eq!(map.pins.len(), 5);
        assert_eq!(pin(&map, "2").names, ["D0"]);
    }

    #[test]
    fn stm32_pins_are_called_by_their_port() {
        let text = "#define PA3 PIN_A1\n#define PA2 1\n#define PC13 23\n#define PB0 4\n#define PA3_ALT1 (PA3 | ALT1)\n#define PIN_A1 (8)\n#define LED_BUILTIN PC13\n";
        let map = board(
            &[("variants/v/variant_X.h", text)],
            "cortex-m4",
            &[("build.variant_h", "variant_X.h")],
        )
        .unwrap();
        assert_eq!(
            map.pins.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(),
            ["PA2", "PB0", "PA3", "PC13"]
        );
        assert_eq!(pin(&map, "PC13").names, ["LED_BUILTIN"]);
    }

    #[test]
    fn options_and_includes_count_but_nothing_outside_the_package_is_read() {
        let files = [
            (
                "variants/v/pins_arduino.h",
                "#include \"../generic/common.h\"\n#include \"../../../../../../../../etc/hostname\"\n#ifdef REMAP\n#define D1 5\n#elif 1\n#define D1 6\n#endif\n",
            ),
            ("variants/generic/common.h", "#define SDA 4\n"),
        ];
        let map = board(&files, "x", &[("build.extra_flags", "-DREMAP=1 -Os")]).unwrap();
        assert_eq!(pin(&map, "5").names, ["D1"]);
        assert_eq!(pin(&map, "4").names, ["SDA"]);
        assert_eq!(pin(&board(&files, "x", &[]).unwrap(), "6").names, ["D1"]);
    }

    #[test]
    fn names_that_lead_in_circles_end() {
        let text = "#define SDA SCL\n#define SCL SDA\n#define A1 ((((((A1))))))\n#define D2 f(f(2))\n#define f(x) f(x)\n#define D3 3\n";
        let map = board(&[("variants/v/pins_arduino.h", text)], "x", &[]).unwrap();
        assert_eq!(map.pins.len(), 1);
        assert!(board(&[("variants/v/pins_arduino.h", "")], "x", &[]).is_none());
    }

    /// Every board of the packages under `BENCH_PACKAGES`. Prints those without a map, and writes all to `BENCH_MAPS`.
    #[test]
    #[ignore = "needs board packages: set BENCH_PACKAGES"]
    fn real_packages() {
        fn find(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.join("boards.txt").is_file() {
                    out.push(p);
                } else if p.is_dir() {
                    find(&p, out);
                }
            }
        }
        // Folders are called `<package>-<architecture>`.
        let package = |platform: &Path| {
            let root = std::env::var("BENCH_PACKAGES").unwrap();
            let name = platform
                .strip_prefix(root)
                .unwrap()
                .iter()
                .next()
                .unwrap()
                .to_string_lossy();
            name.replacen('-', ":", 1)
        };
        let mut platforms = Vec::new();
        find(Path::new(&std::env::var("BENCH_PACKAGES").unwrap()), &mut platforms);
        let mut all = (0, 0);
        let mut maps = BTreeMap::new();
        for platform in platforms {
            let text = String::from_utf8_lossy(&std::fs::read(platform.join("boards.txt")).unwrap()).into_owned();
            // As arduino-cli does: the board's lines, then those of one choice from each menu.
            let mut boards: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
            for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
                if let Some((key, value)) = line.split_once('=')
                    && let Some((id, key)) = key.trim().split_once('.')
                    && id != "menu"
                {
                    boards
                        .entry(id.into())
                        .or_default()
                        .push((key.into(), value.trim().into()));
                }
            }
            let (mut good, mut bad) = (Vec::new(), Vec::new());
            for (id, lines) in &boards {
                if !lines.iter().any(|(k, _)| k == "name") {
                    continue;
                }
                let mut values: BTreeMap<String, String> = BTreeMap::new();
                let mut chosen: HashMap<&str, &str> = HashMap::new();
                for (key, value) in lines {
                    if let Some(menu) = key.strip_prefix("menu.") {
                        let mut parts = menu.splitn(3, '.');
                        let (Some(menu), Some(choice)) = (parts.next(), parts.next()) else {
                            continue;
                        };
                        if *chosen.entry(menu).or_insert(choice) == choice
                            && let Some(key) = parts.next()
                        {
                            values.insert(key.into(), value.clone());
                        }
                    } else {
                        values.insert(key.clone(), value.clone());
                    }
                }
                for _ in 0..4 {
                    let known = values.clone();
                    for v in values.values_mut() {
                        for (k, with) in &known {
                            *v = v.replace(&format!("{{{k}}}"), with);
                        }
                    }
                }
                let place = |kind: &str, key: &str| {
                    let name = values.get(key).map(String::as_str).unwrap_or_default();
                    platform.join(kind).join(name.rsplit(':').next().unwrap_or_default())
                };
                let mut lines: Vec<String> = values.iter().map(|(k, v)| format!("{k}={v}")).collect();
                if values.contains_key("build.variant") {
                    lines.push(format!(
                        "build.variant.path={}",
                        place("variants", "build.variant").display()
                    ));
                }
                lines.push(format!("build.core.path={}", place("cores", "build.core").display()));
                lines.push(format!("runtime.platform.path={}", platform.display()));
                match board_map(&Properties::new(&lines)) {
                    Some(map) if map.pins.len() > 1 => {
                        maps.insert(format!("{}:{id}", package(&platform)), map.clone());
                        good.push((id, map));
                    }
                    _ => bad.push(id),
                }
            }
            all = (all.0 + good.len(), all.1 + bad.len());
            println!("{}: {} maps, without: {bad:?}", platform.display(), good.len());
            if let Some((id, map)) = good.first() {
                let some: Vec<_> = map
                    .pins
                    .iter()
                    .take(70)
                    .map(|p| {
                        format!(
                            "{}{}{}",
                            p.label,
                            if p.pwm { "~" } else { "" },
                            if p.names.is_empty() {
                                String::new()
                            } else {
                                format!("({})", p.names.join(" "))
                            }
                        )
                    })
                    .collect();
                println!("   {id} [{}] {}: {}", map.chip, map.pins.len(), some.join(" "));
            }
        }
        println!("total: {} with a map, {} without", all.0, all.1);
        if let Ok(file) = std::env::var("BENCH_MAPS") {
            std::fs::write(file, serde_json::to_string(&maps).unwrap()).unwrap();
        }
    }
}
