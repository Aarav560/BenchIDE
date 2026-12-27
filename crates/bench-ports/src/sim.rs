use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::link::{Link, NativePort, Opener, READ_TIMEOUT};
use crate::{PortError, Recording};

/// Boards that exist only in memory. Names not registered here do not exist.
#[derive(Clone, Default)]
pub struct SimOpener {
    boards: Arc<Mutex<HashMap<String, SimBoard>>>,
}

impl SimOpener {
    pub fn add(&self, port: &str, board: SimBoard) {
        lock(&self.boards).insert(port.to_string(), board);
    }

    pub fn remove(&self, port: &str) {
        if let Some(board) = lock(&self.boards).remove(port) {
            board.unplug();
        }
    }
}

impl Opener for SimOpener {
    fn open(&self, port: &str, baud: u32) -> Result<Box<dyn Link>, PortError> {
        let board = lock(&self.boards)
            .get(port)
            .cloned()
            .ok_or_else(|| PortError::NotFound(port.into()))?;
        let mut state = lock(&board.state);
        if state.open {
            return Err(PortError::Busy(port.into()));
        }
        state.open = true;
        state.opened += 1;
        state.baud = baud;
        drop(state);
        Ok(Box::new(SimLink {
            board,
            start: Instant::now(),
            next: 0,
            rest: Vec::new(),
            dtr: true,
        }))
    }
}

/// A pretend board that plays a recording at its real speed, starting over on reset.
#[derive(Clone)]
pub struct SimBoard {
    recording: Arc<Recording>,
    repeat: bool,
    state: Arc<Mutex<SimState>>,
}

#[derive(Default)]
struct SimState {
    open: bool,
    unplugged: bool,
    opened: usize,
    resets: usize,
    baud: u32,
    received: Vec<u8>,
}

impl SimBoard {
    pub fn new(recording: Recording) -> Self {
        SimBoard {
            recording: Arc::new(recording),
            repeat: false,
            state: Arc::default(),
        }
    }

    /// Plays the recording again and again.
    pub fn repeating(mut self) -> Self {
        self.repeat = !self.recording.chunks.is_empty();
        self
    }

    /// The cable is pulled out: every later read or write fails.
    pub fn unplug(&self) {
        lock(&self.state).unplugged = true;
    }

    /// Everything the app has sent to the board.
    pub fn received(&self) -> Vec<u8> {
        lock(&self.state).received.clone()
    }

    pub fn times_opened(&self) -> usize {
        lock(&self.state).opened
    }

    pub fn is_open(&self) -> bool {
        lock(&self.state).open
    }

    pub fn baud(&self) -> u32 {
        lock(&self.state).baud
    }

    pub fn resets(&self) -> usize {
        lock(&self.state).resets
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct SimLink {
    board: SimBoard,
    start: Instant,
    next: usize,
    rest: Vec<u8>,
    dtr: bool,
}

impl SimLink {
    fn alive(&self) -> io::Result<()> {
        if lock(&self.board.state).unplugged {
            Err(io::ErrorKind::BrokenPipe.into())
        } else {
            Ok(())
        }
    }
}

impl Drop for SimLink {
    fn drop(&mut self) {
        lock(&self.board.state).open = false;
    }
}

impl Link for SimLink {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.alive()?;
        if self.rest.is_empty() {
            let recording = Arc::clone(&self.board.recording);
            if self.next == recording.chunks.len() && self.board.repeat {
                let length = recording.chunks.last().map_or(Duration::ZERO, |c| c.at);
                // The pause avoids a busy loop when a recording holds a single moment.
                self.start += length + READ_TIMEOUT;
                self.next = 0;
            }
            let due = recording
                .chunks
                .get(self.next)
                .map(|c| (self.start + c.at).saturating_duration_since(Instant::now()));
            match due {
                Some(wait) if wait <= READ_TIMEOUT => {
                    thread::sleep(wait);
                    self.rest = recording.chunks[self.next].bytes.clone();
                    self.next += 1;
                }
                _ => {
                    thread::sleep(READ_TIMEOUT);
                    self.alive()?;
                    return Ok(0);
                }
            }
        }
        let n = self.rest.len().min(buffer.len());
        buffer[..n].copy_from_slice(&self.rest[..n]);
        self.rest.drain(..n);
        Ok(n)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.alive()?;
        lock(&self.board.state).received.extend_from_slice(bytes);
        Ok(())
    }

    fn baud(&self) -> u32 {
        lock(&self.board.state).baud
    }

    fn set_baud(&mut self, baud: u32) -> io::Result<()> {
        self.alive()?;
        lock(&self.board.state).baud = baud;
        Ok(())
    }

    fn set_control(&mut self, dtr: bool, _rts: bool) -> io::Result<()> {
        self.alive()?;
        if dtr && !self.dtr {
            lock(&self.board.state).resets += 1;
            self.start = Instant::now();
            self.next = 0;
            self.rest.clear();
        }
        self.dtr = dtr;
        Ok(())
    }

    fn clear_input(&mut self) -> io::Result<()> {
        self.rest.clear();
        self.alive()
    }

    fn into_native(self: Box<Self>) -> Option<NativePort> {
        None
    }
}
