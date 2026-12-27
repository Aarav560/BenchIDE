//! Carries serial data from a port to the window, in batches of about one frame.

use std::time::{Duration, Instant};

use bench_ports::{Event, Subscription};
use bench_stream::{Detection, Format, Parser, detect};
use serde::Serialize;

const BATCH: Duration = Duration::from_millis(12);
/// Enough for detection, even with long lines.
const SAMPLE: usize = 4096;
/// Asked too often, detection on a slow stream would be wasted work.
const SAMPLE_STEP: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Batch {
    pub text: String,
    pub readings: Vec<Timed>,
    /// Set when it changes. The format's id and the panel that suits it.
    pub format: Option<(Format, &'static str)>,
    /// Several formats fit; the user has to choose.
    pub unclear: Vec<Format>,
    /// Totals since the port was opened or the board was reset by an upload.
    pub bad: u64,
    pub lost: usize,
    pub state: Option<State>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Timed {
    /// Milliseconds since the feed began.
    pub t: f64,
    #[serde(flatten)]
    pub reading: bench_stream::Reading,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "is", content = "why")]
pub enum State {
    Paused,
    Resumed,
    Closed(String),
}

struct Reader {
    start: Instant,
    chosen: Option<Format>,
    parser: Option<Parser>,
    sample: Vec<u8>,
    asked: usize,
    lost: usize,
    /// The end of a character that was split between two batches.
    partial: Vec<u8>,
}

/// Runs until the port closes, the subscription ends or `send` returns false.
pub fn run(
    events: &Subscription,
    chosen: Option<Format>,
    mut send: impl FnMut(Batch) -> bool,
    keep: impl Fn() -> bool,
) {
    let mut reader = Reader {
        start: Instant::now(),
        chosen,
        parser: None,
        sample: Vec::new(),
        asked: 0,
        lost: 0,
        partial: Vec::new(),
    };
    while keep() {
        let Some(first) = events.next(Duration::from_millis(100)) else {
            continue;
        };
        let mut batch = Batch::default();
        let end = Instant::now() + BATCH;
        let mut next = Some(first);
        while let Some(event) = next {
            let closed = matches!(event, Event::Closed(_));
            let paused = matches!(event, Event::Paused | Event::Resumed);
            reader.take(event, &mut batch);
            if closed {
                reader.finish(&mut batch);
                send(batch);
                return;
            }
            // A change of state gets a batch of its own, so two of them can never merge into one.
            next = if paused {
                None
            } else {
                events.next(end.saturating_duration_since(Instant::now()))
            };
        }
        reader.finish(&mut batch);
        if !send(batch) {
            return;
        }
    }
}

impl Reader {
    fn take(&mut self, event: Event, batch: &mut Batch) {
        match event {
            Event::Data { at, bytes } => self.data(at, &bytes, batch),
            Event::Lost(count) => {
                self.lost += count;
                // Bytes are missing, so the next reading may be cut.
                self.parser = self.parser.take().map(|p| Parser::joining(p.format()));
            }
            Event::Paused => batch.state = Some(State::Paused),
            Event::Resumed => {
                // Another program may be running now, with another format.
                (self.parser, self.asked, self.lost) = (None, 0, 0);
                self.sample.clear();
                self.partial.clear();
                batch.state = Some(State::Resumed);
            }
            Event::Closed(why) => batch.state = Some(State::Closed(why)),
        }
    }

    fn data(&mut self, at: Instant, bytes: &[u8], batch: &mut Batch) {
        self.partial.extend_from_slice(bytes);
        let whole = match std::str::from_utf8(&self.partial) {
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => self.partial.len(),
        };
        batch.text.push_str(&String::from_utf8_lossy(&self.partial[..whole]));
        self.partial.drain(..whole);

        let t = at.saturating_duration_since(self.start).as_secs_f64() * 1000.0;
        if self.parser.is_none() {
            self.sample.extend_from_slice(bytes);
            self.recognise(batch);
        }
        if let Some(parser) = &mut self.parser {
            batch
                .readings
                .extend(parser.push(bytes).into_iter().map(|reading| Timed { t, reading }));
        }
    }

    fn recognise(&mut self, batch: &mut Batch) {
        if self.chosen.is_none() && self.sample.len() < self.asked + SAMPLE_STEP {
            return;
        }
        self.asked = self.sample.len();
        let format = match self.chosen.map_or_else(|| detect(&self.sample), Detection::Found) {
            Detection::Found(format) => format,
            Detection::Unclear(formats) => return batch.unclear = formats,
            Detection::Unknown => {
                // Start afresh now and then: the beginning may have been a greeting.
                if self.sample.len() > SAMPLE {
                    (self.sample, self.asked) = (Vec::new(), 0);
                }
                return;
            }
        };
        self.sample = Vec::new();
        self.parser = Some(Parser::joining(format));
        batch.format = Some((format, format.suggested_panel()));
    }

    fn finish(&mut self, batch: &mut Batch) {
        batch.bad = self.parser.as_ref().map_or(0, Parser::bad);
        batch.lost = self.lost;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::{Ports, SIMULATOR};
    use bench_ports::PortManager;

    #[test]
    fn simulated_radar_arrives_as_readings_and_survives_an_upload() {
        let session = PortManager::new(Ports::default()).open(SIMULATOR, 9600).unwrap();
        let events = session.subscribe(1 << 16);
        let mut all: Vec<Batch> = Vec::new();
        let began = Instant::now();
        let upload = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1200));
            drop(session.borrow().unwrap());
            std::thread::sleep(Duration::from_millis(1600));
        });
        run(
            &events,
            None,
            |batch| {
                all.push(batch);
                began.elapsed() < Duration::from_millis(2700)
            },
            || true,
        );
        upload.join().unwrap();
        let formats = all.iter().filter_map(|b| b.format).collect::<Vec<_>>();
        assert_eq!(
            formats,
            [(Format::Radar, "radar"); 2],
            "recognised again after the upload"
        );
        let states: Vec<_> = all.iter().filter_map(|b| b.state.clone()).collect();
        assert_eq!(states, [State::Paused, State::Resumed]);
        let readings: Vec<_> = all.iter().flat_map(|b| &b.readings).collect();
        assert!(readings.len() > 20 && readings.windows(2).all(|w| w[0].t <= w[1].t));
        assert_eq!(all.last().unwrap().bad, 0);
    }
}
