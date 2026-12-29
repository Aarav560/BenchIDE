//! Reads what the compiler and the linker say.

use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

/// A compiler message, placed where it belongs. Lines and columns count from 1.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Diagnostic {
    pub error: bool,
    pub message: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
}

#[expect(clippy::unwrap_used, reason = "the patterns are constant, and the tests use them")]
static MESSAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+?):(\d+):(?:(\d+):)? (fatal error|error|warning): (.*)$").unwrap());
#[expect(clippy::unwrap_used, reason = "the patterns are constant, and the tests use them")]
static LINKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:.*[/\\]ld(?:\.exe)?: )?(.+?):(\d+): ((?:undefined reference to|multiple definition of) .*)$")
        .unwrap()
});
#[expect(clippy::unwrap_used, reason = "the patterns are constant, and the tests use them")]
static UNDEFINED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"undefined reference to [`'‘](setup|loop)(?:\(\))?['’]").unwrap());
#[expect(clippy::unwrap_used, reason = "the patterns are constant, and the tests use them")]
static ABSENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"fatal error: (.+): No such file or directory").unwrap());

/// The messages in a compiler's output, each once. `main` is the sketch's main file.
pub fn diagnostics(output: &str, main: &Path) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in output.lines().map(str::trim_end) {
        let number = |text: Option<regex::Match>| text.and_then(|t| t.as_str().parse().ok()).unwrap_or(1).max(1);
        let found = if let Some(m) = MESSAGE.captures(line) {
            Diagnostic {
                error: &m[4] != "warning",
                message: m[5].trim().into(),
                file: m[1].into(),
                line: number(m.get(2)),
                column: number(m.get(3)),
            }
        } else if let Some(m) = UNDEFINED.captures(line) {
            Diagnostic {
                error: true,
                message: format!("The sketch has no {}() function.", &m[1]),
                file: main.to_string_lossy().into_owned(),
                line: 1,
                column: 1,
            }
        } else if let Some(m) = LINKER.captures(line) {
            Diagnostic {
                error: true,
                message: m[3].into(),
                file: m[1].into(),
                line: number(m.get(2)),
                column: 1,
            }
        } else {
            continue;
        };
        if seen.insert(found.clone()) {
            out.push(found);
        }
    }
    out
}

/// The header that the compiler could not find.
pub fn absent_header(output: &str) -> Option<&str> {
    ABSENT.captures(output).and_then(|m| m.get(1)).map(|m| m.as_str())
}

/// All headers that were not found, each once.
pub fn absent_headers(diagnostics: &[Diagnostic]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for d in diagnostics.iter().filter(|d| d.error) {
        if let Some(header) = d.message.strip_suffix(": No such file or directory")
            && [".h", ".hpp", ".hh"].iter().any(|e| header.ends_with(e))
            && !found.iter().any(|f| f == header)
        {
            found.push(header.into());
        }
    }
    found
}

/// The files a `.d` file names as needed, as `make` would read them.
pub fn dependencies(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.peek() {
                Some('\r' | '\n') => {}
                Some(' ' | '#' | '\\') => current.extend(chars.next()),
                _ => current.push(c),
            },
            '$' if chars.peek() == Some(&'$') => current.extend(chars.next()),
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    // The part before the first colon is the file that is made.
    let made = out.iter().position(|f| f.ends_with(':')).map_or(0, |n| n + 1);
    out.drain(..made);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_placed() {
        let text = "In file included from /a/b.ino:1:0:\nC:\\x y\\b.ino:3:7: error: expected ';' before '}'\n code\n    ^\n\
/a/b.ino:9: warning: old\n/a/b.ino:1:10: fatal error: No.h: No such file or directory\n/a/b.ino:9: warning: old\n\
/tmp/x.ltrans0.o: In function `f':\n/l/Servo.cpp:58: undefined reference to `digitalWrite'\n/x/bin/ld: /a/b.ino:5: undefined reference to `q()'\nmain.cpp:(.text+0x1): undefined reference to `loop'\n";
        let found = diagnostics(text, Path::new("/a/b.ino"));
        let short: Vec<_> = found
            .iter()
            .map(|d| (d.error, d.file.as_str(), d.line, d.column, d.message.as_str()))
            .collect();
        assert_eq!(
            short,
            [
                (true, "C:\\x y\\b.ino", 3, 7, "expected ';' before '}'"),
                (false, "/a/b.ino", 9, 1, "old"),
                (true, "/a/b.ino", 1, 10, "No.h: No such file or directory"),
                (true, "/l/Servo.cpp", 58, 1, "undefined reference to `digitalWrite'"),
                (true, "/a/b.ino", 5, 1, "undefined reference to `q()'"),
                (true, "/a/b.ino", 1, 1, "The sketch has no loop() function."),
            ]
        );
        assert_eq!(absent_header(text), Some("No.h"));
    }

    #[test]
    fn dependency_files() {
        assert_eq!(
            dependencies("C:\\b\\a.o: C:\\s\\a.cpp \\\r\n /x\\ y/b.h \\\n  /c$$.h\n"),
            ["C:\\s\\a.cpp", "/x y/b.h", "/c$.h"]
        );
        assert_eq!(dependencies("a.o:\n"), [""; 0]);
    }
}
