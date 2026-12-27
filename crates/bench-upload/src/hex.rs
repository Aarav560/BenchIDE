/// A damaged Intel HEX file. Lines count from 1.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HexError {
    #[error("line {0} is not Intel HEX.")]
    Malformed(usize),
    #[error("line {0} has a wrong checksum.")]
    Checksum(usize),
    #[error("line {0} writes to an address that was already filled.")]
    Overlap(usize),
    #[error("line {0} lies far outside any supported chip.")]
    OutOfRange(usize),
    #[error("it stops before the end marker.")]
    Truncated,
}

/// Far above any AVR, and low enough that a corrupt address cannot use up memory.
const LIMIT: usize = 1 << 20;

/// Reads an Intel HEX file into a flat image starting at address 0. Gaps hold 0xFF, as erased flash does.
pub fn parse_hex(text: &str) -> Result<Vec<u8>, HexError> {
    let mut image: Vec<u8> = Vec::new();
    let mut filled: Vec<bool> = Vec::new();
    let mut base = 0usize;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let record = decode(line).ok_or(HexError::Malformed(number))?;
        if record.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) != 0 {
            return Err(HexError::Checksum(number));
        }
        let [length, high, low, kind, body @ ..] = record.as_slice() else {
            return Err(HexError::Malformed(number));
        };
        let data = &body[..body.len() - 1];
        if data.len() != usize::from(*length) {
            return Err(HexError::Malformed(number));
        }
        match (kind, data) {
            (0x00, _) => {
                let start = base + usize::from(u16::from_be_bytes([*high, *low]));
                let end = start + data.len();
                if end > LIMIT {
                    return Err(HexError::OutOfRange(number));
                }
                if end > image.len() {
                    image.resize(end, 0xFF);
                    filled.resize(end, false);
                }
                if filled[start..end].contains(&true) {
                    return Err(HexError::Overlap(number));
                }
                image[start..end].copy_from_slice(data);
                filled[start..end].fill(true);
            }
            (0x01, []) => return Ok(image),
            (0x02, [a, b]) => base = usize::from(u16::from_be_bytes([*a, *b])) << 4,
            (0x04, [a, b]) => base = usize::from(u16::from_be_bytes([*a, *b])) << 16,
            // Start addresses matter to a debugger, not to flash.
            (0x03 | 0x05, [_, _, _, _]) => {}
            _ => return Err(HexError::Malformed(number)),
        }
    }
    Err(HexError::Truncated)
}

fn decode(line: &str) -> Option<Vec<u8>> {
    let digits = line.strip_prefix(':')?.as_bytes();
    if digits.len() < 10 || digits.len() % 2 != 0 {
        return None;
    }
    digits
        .chunks(2)
        .map(|pair| {
            let hex = |b: u8| char::from(b).to_digit(16);
            Some((hex(pair[0])? * 16 + hex(pair[1])?) as u8)
        })
        .collect()
}
