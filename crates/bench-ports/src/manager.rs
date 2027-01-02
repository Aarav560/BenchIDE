use std::collections::HashMap;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::queue::{Event, Queue, Subscription};
use crate::{Link, Opener, PortError};

/// How long to keep trying to reopen a port that a library closed or that re-enumerated
/// over USB after a reset.
const REOPEN_FOR: Duration = Duration::from_secs(5);

/// Hands out sessions and makes sure each port is opened only once.
pub struct PortManager {
    opener: Arc<dyn Opener>,
    sessions: Mutex<HashMap<String, Opened>>,
}

struct Opened {
    shared: Weak<Shared>,
    worker: JoinHandle<()>,
}

impl PortManager {
    pub fn new(opener: impl Opener + 'static) -> Self {
        PortManager {
            opener: Arc::new(opener),
            sessions: Mutex::default(),
        }
    }

    /// Opens a port, or joins the session that already has it. A joined session keeps its
    /// baud rate; use [`Session::set_baud`] to change it for everyone.
    pub fn open(&self, port: &str, baud: u32) -> Result<Session, PortError> {
        let mut sessions = lock(&self.sessions);
        if let Some(shared) = sessions.get(port).and_then(|o| o.shared.upgrade())
            && !lock(&shared.state).closed
        {
            return Ok(Session { shared });
        }
        if let Some(old) = sessions.remove(port) {
            // The last session was dropped or lost its port, but its thread may still be letting go.
            let _ = old.worker.join();
        }
        let link = self.opener.open(port, baud)?;
        let (commands, inbox) = mpsc::channel();
        let shared = Arc::new(Shared {
            port: port.to_string(),
            commands: Mutex::new(commands),
            state: Mutex::new(State {
                baud,
                ..State::default()
            }),
        });
        // The thread holds a weak reference: when the last session is dropped, it stops and
        // the operating system gets the port back.
        let worker = Worker {
            shared: Arc::downgrade(&shared),
            opener: Arc::clone(&self.opener),
            port: port.into(),
            baud,
        };
        let thread = thread::Builder::new()
            .name(format!("port {port}"))
            .spawn(move || worker.run(link, inbox))
            .map_err(|source| PortError::Io {
                port: port.into(),
                source,
            })?;
        let opened = Opened {
            shared: Arc::downgrade(&shared),
            worker: thread,
        };
        sessions.insert(port.to_string(), opened);
        Ok(Session { shared })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Shared {
    port: String,
    commands: Mutex<Sender<Command>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    subscribers: Vec<Weak<Queue>>,
    baud: u32,
    borrowed: bool,
    closed: bool,
}

impl Shared {
    fn broadcast(&self, event: &Event) {
        lock(&self.state).subscribers.retain(|s| match s.upgrade() {
            Some(queue) => {
                queue.push(event.clone());
                true
            }
            None => false,
        });
    }
}

enum Command {
    Write(Vec<u8>, Sender<io::Result<()>>),
    SetBaud(u32, Sender<io::Result<()>>),
    Borrow {
        ready: Sender<Box<dyn Link>>,
        back: Receiver<Option<Box<dyn Link>>>,
    },
}

/// A shared, open port. Clones are cheap; the port closes when the last one is dropped.
#[derive(Clone)]
pub struct Session {
    shared: Arc<Shared>,
}

impl Session {
    pub fn port(&self) -> &str {
        &self.shared.port
    }

    pub fn baud(&self) -> u32 {
        lock(&self.shared.state).baud
    }

    pub fn is_open(&self) -> bool {
        !lock(&self.shared.state).closed
    }

    /// Starts listening. `capacity` is how many unread bytes to keep before dropping old ones.
    pub fn subscribe(&self, capacity: usize) -> Subscription {
        let queue = Arc::new(Queue::new(capacity));
        let mut state = lock(&self.shared.state);
        if state.closed {
            queue.push(Event::Closed(format!("{} is closed.", self.shared.port)));
        } else {
            if state.borrowed {
                queue.push(Event::Paused);
            }
            state.subscribers.push(Arc::downgrade(&queue));
        }
        Subscription { queue }
    }

    pub fn write(&self, bytes: &[u8]) -> Result<(), PortError> {
        let bytes = bytes.to_vec();
        self.ask(|reply| Command::Write(bytes, reply))
    }

    pub fn set_baud(&self, baud: u32) -> Result<(), PortError> {
        self.ask(|reply| Command::SetBaud(baud, reply))
    }

    fn ask(&self, command: impl FnOnce(Sender<io::Result<()>>) -> Command) -> Result<(), PortError> {
        let (reply, answer) = mpsc::channel();
        if lock(&self.shared.state).borrowed {
            return Err(PortError::Borrowed(self.shared.port.clone()));
        }
        self.send(command(reply))?;
        match answer.recv() {
            Ok(result) => result.map_err(|source| PortError::Io {
                port: self.shared.port.clone(),
                source,
            }),
            Err(_) => Err(self.closed()),
        }
    }

    /// Takes the port for exclusive use, such as an upload. Subscribers see `Paused`. The port
    /// goes back when the guard is dropped, also after an error or a panic.
    pub fn borrow(&self) -> Result<Borrowed, PortError> {
        {
            let mut state = lock(&self.shared.state);
            if state.closed {
                return Err(self.closed());
            }
            if state.borrowed {
                return Err(PortError::Borrowed(self.shared.port.clone()));
            }
            state.borrowed = true;
        }
        let (ready, link) = mpsc::channel();
        let (give_back, back) = mpsc::channel();
        self.send(Command::Borrow { ready, back })?;
        let link = link.recv().map_err(|_| self.closed())?;
        Ok(Borrowed {
            link: Some(link),
            give_back,
            port: self.shared.port.clone(),
            _session: self.clone(),
        })
    }

    fn send(&self, command: Command) -> Result<(), PortError> {
        lock(&self.shared.commands).send(command).map_err(|_| self.closed())
    }

    fn closed(&self) -> PortError {
        PortError::Closed(self.shared.port.clone())
    }
}

/// Exclusive use of a port. Dropping it gives the port back.
pub struct Borrowed {
    link: Option<Box<dyn Link>>,
    give_back: Sender<Option<Box<dyn Link>>>,
    port: String,
    /// Keeps the session alive, so the port has somewhere to return to.
    _session: Session,
}

impl Borrowed {
    pub fn port(&self) -> &str {
        &self.port
    }

    pub fn link(&mut self) -> Result<&mut dyn Link, PortError> {
        match &mut self.link {
            Some(link) => Ok(link.as_mut()),
            None => Err(PortError::Closed(self.port.clone())),
        }
    }

    /// Takes the link out for a library or program that must own the port. The session
    /// reopens the port by name when the guard is dropped, unless [`Borrowed::put_back`] is called.
    pub fn take(&mut self) -> Option<Box<dyn Link>> {
        self.link.take()
    }

    pub fn put_back(&mut self, link: Box<dyn Link>) {
        self.link = Some(link);
    }
}

impl Drop for Borrowed {
    fn drop(&mut self) {
        // From here on the port is free: what others ask now waits until the thread has it back. Were it free only
        // then, a second upload or a new speed right after the first would be refused for a moment.
        lock(&self._session.shared.state).borrowed = false;
        // If the thread is gone there is nobody to give the port to, and dropping it closes it.
        let _ = self.give_back.send(self.link.take());
    }
}

struct Worker {
    shared: Weak<Shared>,
    opener: Arc<dyn Opener>,
    port: String,
    baud: u32,
}

impl Worker {
    fn run(mut self, mut link: Box<dyn Link>, inbox: Receiver<Command>) {
        let mut buffer = [0u8; 4096];
        loop {
            loop {
                match inbox.try_recv() {
                    Ok(Command::Write(bytes, reply)) => drop(reply.send(link.write_all(&bytes))),
                    Ok(Command::SetBaud(baud, reply)) => {
                        // Setting the speed on Windows also drops DTR, which silences boards with native USB.
                        let result = if link.baud() == baud {
                            Ok(())
                        } else {
                            link.set_baud(baud)
                        };
                        if result.is_ok() {
                            self.baud = baud;
                            if let Some(shared) = self.shared.upgrade() {
                                lock(&shared.state).baud = baud;
                            }
                        }
                        drop(reply.send(result));
                    }
                    Ok(Command::Borrow { ready, back }) => match self.lend(link, ready, back) {
                        Ok(returned) => link = returned,
                        Err(error) => return self.close(&error.to_string()),
                    },
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            match link.read(&mut buffer) {
                Ok(0) => {}
                Ok(n) => {
                    let Some(shared) = self.shared.upgrade() else { return };
                    shared.broadcast(&Event::Data {
                        at: Instant::now(),
                        bytes: buffer[..n].into(),
                    });
                }
                Err(_) => return self.close(&PortError::Closed(self.port.clone()).to_string()),
            }
        }
    }

    fn lend(
        &self,
        link: Box<dyn Link>,
        ready: Sender<Box<dyn Link>>,
        back: Receiver<Option<Box<dyn Link>>>,
    ) -> Result<Box<dyn Link>, PortError> {
        self.broadcast(&Event::Paused);
        let returned = match ready.send(link) {
            Ok(()) => back.recv().ok().flatten(),
            Err(unsent) => Some(unsent.0),
        };
        // An upload ends at its own speed, and possibly with the port in a bad state.
        let usable = returned.and_then(|mut l| (l.baud() == self.baud || l.set_baud(self.baud).is_ok()).then_some(l));
        let link = match usable {
            Some(link) => link,
            None => self.reopen()?,
        };
        self.broadcast(&Event::Resumed);
        Ok(link)
    }

    fn reopen(&self) -> Result<Box<dyn Link>, PortError> {
        let deadline = Instant::now() + REOPEN_FOR;
        loop {
            match self.opener.open(&self.port, self.baud) {
                Ok(link) => return Ok(link),
                Err(error) if Instant::now() >= deadline || self.shared.strong_count() == 0 => return Err(error),
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    fn broadcast(&self, event: &Event) {
        if let Some(shared) = self.shared.upgrade() {
            shared.broadcast(event);
        }
    }

    fn close(&self, reason: &str) {
        let Some(shared) = self.shared.upgrade() else { return };
        {
            let mut state = lock(&shared.state);
            state.closed = true;
            state.borrowed = false;
        }
        shared.broadcast(&Event::Closed(reason.to_string()));
    }
}
