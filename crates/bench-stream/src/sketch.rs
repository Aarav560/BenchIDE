//! Reads the baud rate a sketch uses, so nobody has to pick it from a list.

use std::collections::HashMap;

/// Baud rate per serial object, such as `Serial` or `Serial1`.
pub type SerialPorts = HashMap<String, u32>;

/// Finds `Serial.begin(9600)` and friends, following a simple `#define` or `const` name.
/// Returns nothing for an expression it cannot follow; the caller then keeps the user's setting.
pub fn serial_baud(source: &str) -> SerialPorts {
    let code = strip_comments(source);
    let mut found = SerialPorts::new();
    let mut rest = code.as_str();
    while let Some(at) = rest.find(".begin") {
        let object: String = rest[..at]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        rest = &rest[at + ".begin".len()..];
        if !object.starts_with("Serial") {
            continue;
        }
        let Some(arguments) = rest.trim_start().strip_prefix('(') else {
            continue;
        };
        let argument = arguments.split([',', ')']).next().unwrap_or("").trim();
        if let Some(baud) = integer(argument).or_else(|| constant(&code, argument)) {
            found.entry(object).or_insert(baud);
        }
    }
    found
}

fn constant(code: &str, name: &str) -> Option<u32> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    code.lines().find_map(|line| {
        let line = line.trim();
        if let Some(define) = line.strip_prefix("#define") {
            let mut words = define.split_whitespace();
            return (words.next() == Some(name))
                .then(|| words.next().and_then(integer))
                .flatten();
        }
        let (left, right) = line.split_once('=')?;
        (left.split_whitespace().last() == Some(name))
            .then(|| integer(right.split(';').next()?.trim()))
            .flatten()
    })
}

fn integer(text: &str) -> Option<u32> {
    let digits = text
        .trim_matches(['(', ')', ' '])
        .trim_end_matches(['u', 'U', 'l', 'L']);
    digits.replace('\'', "").parse().ok().filter(|b| *b > 0)
}

/// Blanks comments and keeps strings, so `"http://x"` does not start a comment.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('/', Some('/')) => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut previous = ' ';
                for c in chars.by_ref() {
                    if previous == '*' && c == '/' {
                        break;
                    }
                    if c == '\n' {
                        out.push('\n');
                    }
                    previous = c;
                }
                out.push(' ');
            }
            ('"' | '\'', _) => {
                out.push(c);
                while let Some(inner) = chars.next() {
                    out.push(inner);
                    if inner == '\\' {
                        out.extend(chars.next());
                    } else if inner == c || inner == '\n' {
                        break;
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}
