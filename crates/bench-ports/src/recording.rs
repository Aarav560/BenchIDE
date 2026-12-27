//! Recordings of serial traffic: a text file, so one can be read, diffed and edited by hand.
//!
//! ```text
//! benchrec 1 9600
//! 0 15,38.
//! 32000 16,37.\n
//! ```
//! Each line is microseconds since the start, a space, and the bytes with escapes.

use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub at: Duration,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub baud: u32,
    pub chunks: Vec<Chunk>,
}

impl Recording {
    pub fn load(input: impl BufRead) -> io::Result<Self> {
        let mut lines = input.lines();
        let header = lines.next().transpose()?.unwrap_or_default();
        let baud = header
            .strip_prefix("benchrec 1 ")
            .and_then(|b| b.trim().parse().ok())
            .ok_or_else(|| bad(1, "this is not a BenchIDE recording"))?;
        let mut chunks: Vec<Chunk> = Vec::new();
        for (i, line) in lines.enumerate() {
            let line = line?;
            if line.is_empty() {
                continue;
            }
            let (time, text) = line.split_once(' ').ok_or_else(|| bad(i + 2, "missing time"))?;
            let at = Duration::from_micros(time.parse().map_err(|_| bad(i + 2, "bad time"))?);
            if chunks.last().is_some_and(|c| c.at > at) {
                return Err(bad(i + 2, "time runs backwards"));
            }
            let bytes = unescape(text).ok_or_else(|| bad(i + 2, "bad escape"))?;
            chunks.push(Chunk { at, bytes });
        }
        Ok(Recording { baud, chunks })
    }

    pub fn save(&self, mut output: impl Write) -> io::Result<()> {
        writeln!(output, "benchrec 1 {}", self.baud)?;
        for chunk in &self.chunks {
            write_chunk(&mut output, chunk.at, &chunk.bytes)?;
        }
        Ok(())
    }
}

/// Writes a recording as it happens, so a crash loses at most the last moment.
#[derive(Debug)]
pub struct Recorder<W: Write> {
    output: W,
    start: Instant,
}

impl<W: Write> Recorder<W> {
    pub fn new(mut output: W, baud: u32) -> io::Result<Self> {
        writeln!(output, "benchrec 1 {baud}")?;
        Ok(Recorder {
            output,
            start: Instant::now(),
        })
    }

    pub fn add(&mut self, at: Instant, bytes: &[u8]) -> io::Result<()> {
        write_chunk(&mut self.output, at.saturating_duration_since(self.start), bytes)
    }
}

fn write_chunk(output: &mut impl Write, at: Duration, bytes: &[u8]) -> io::Result<()> {
    writeln!(output, "{} {}", at.as_micros(), bytes.escape_ascii())
}

/// The reverse of `escape_ascii`.
fn unescape(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        out.push(match bytes.next()? {
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            c @ (b'\\' | b'\'' | b'"') => c,
            b'x' => {
                let hex = |b: u8| char::from(b).to_digit(16);
                (hex(bytes.next()?)? * 16 + hex(bytes.next()?)?) as u8
            }
            _ => return None,
        });
    }
    Some(out)
}

fn bad(line: usize, what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("Line {line}: {what}."))
}
