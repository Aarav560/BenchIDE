use crate::Format;
use crate::parser::{Parser, is_label, number, split_csv};

/// What a sample of serial data looks like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detection {
    /// One format fits.
    Found(Format),
    /// Several fit and the difference matters. Ask the user.
    Unclear(Vec<Format>),
    /// Too little data, or none of the known formats.
    Unknown,
}

const ENOUGH: usize = 4;
/// Share of readings that must parse. Real links drop a byte now and then.
const GOOD_SHARE: f64 = 0.9;

/// Looks at the start of a stream. The first reading is ignored, since it may be cut off.
pub fn detect(sample: &[u8]) -> Detection {
    let text = String::from_utf8_lossy(sample);
    let text: String = text.split_inclusive('\n').filter(|l| !l.starts_with('~')).collect();
    match radar(&text) {
        Detection::Unknown => {}
        found => return found,
    }
    // The first line may be cut off at its start and the last at its end.
    let mut lines: Vec<&str> = text.split('\n').map(str::trim).collect();
    lines.pop();
    if !lines.is_empty() {
        lines.remove(0);
    }
    lines.retain(|l| !l.is_empty());
    if lines.len() < ENOUGH {
        return Detection::Unknown;
    }
    for format in [Format::JsonLines, Format::Labels] {
        if fits(format, &lines) {
            return Detection::Found(format);
        }
    }
    if fits(Format::Csv, &lines) && same_width(&lines) {
        return Detection::Found(Format::Csv);
    }
    Detection::Unknown
}

fn fits(format: Format, lines: &[&str]) -> bool {
    let mut parser = Parser::new(format);
    let good: usize = lines
        .iter()
        .map(|l| parser.push(format!("{l}\n").as_bytes()).len())
        .sum();
    good as f64 >= lines.len() as f64 * GOOD_SHARE
}

fn same_width(lines: &[&str]) -> bool {
    let widths: Vec<usize> = lines
        .iter()
        .filter(|l| !split_csv(l).any(is_label))
        .map(|l| split_csv(l).count())
        .collect();
    let Some(&first) = widths.last() else {
        return false;
    };
    widths.iter().filter(|&&w| w == first).count() as f64 >= widths.len() as f64 * GOOD_SHARE
}

/// Between two commas of `90,12.91,13.` sits `12.91`: one distance, a full stop, the next angle.
/// Counting the full stops there tells whole numbers from decimals, with or without newlines.
fn radar(text: &str) -> Detection {
    let mut parts: Vec<&str> = text.split(',').collect();
    parts.pop(); // may be incomplete
    if parts.len() < ENOUGH + 1 {
        return Detection::Unknown;
    }
    let pieces: Vec<Vec<&str>> = parts[1..]
        .iter()
        .map(|p| p.split('.').map(str::trim).collect())
        .collect();
    let share = |stops: usize| {
        pieces
            .iter()
            .filter(|p| p.len() == stops + 1 && p.iter().all(|n| whole(n)))
            .count() as f64
            / pieces.len() as f64
    };
    if share(1) >= GOOD_SHARE {
        // `1.0,2.0\n` also has one stop between commas, but there the newline sits
        // inside a piece and the text after the stop is never the start of a line.
        let ends_lines = parts[1..].iter().all(|p| match p.split_once('\n') {
            Some((before, _)) => before.trim_end().ends_with('.'),
            None => true,
        });
        let has_lines = parts[1..].iter().any(|p| p.contains('\n'));
        if !ends_lines {
            return Detection::Unknown;
        }
        // Without newlines, `21.5,40.2,` could be endless CSV. Angles move in small steps; that decides.
        let angles = column(&pieces, 1);
        return if has_lines || sweeps(&angles) {
            Detection::Found(Format::Radar)
        } else {
            Detection::Unknown
        };
    }
    if share(2) >= GOOD_SHARE {
        // `90,12.50.91,` is a decimal distance, unless the *angle* is the decimal one.
        let angles = column(&pieces, 2);
        return if sweeps(&angles) {
            Detection::Found(Format::RadarDecimal)
        } else {
            Detection::Unclear(vec![Format::RadarDecimal, Format::Radar])
        };
    }
    Detection::Unknown
}

fn whole(text: &str) -> bool {
    !text.is_empty() && text.len() <= 6 && text.bytes().all(|b| b.is_ascii_digit())
}

fn column(pieces: &[Vec<&str>], index: usize) -> Vec<f64> {
    pieces
        .iter()
        .filter_map(|p| p.get(index).and_then(|n| number(n)))
        .collect()
}

/// A servo sweep: values within a full turn that keep changing by small steps.
fn sweeps(values: &[f64]) -> bool {
    let steps: Vec<f64> = values.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    let small = steps.iter().filter(|s| (1.0..=20.0).contains(*s)).count();
    values.iter().all(|v| *v <= 360.0) && !steps.is_empty() && small as f64 >= steps.len() as f64 * 0.8
}
