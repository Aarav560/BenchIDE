use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use bench_engine::upload::{Action, Port, Tools};
use bench_ports::{Opener, Session, SystemOpener, list_ports};

use crate::{OnProgress, Phase, Progress, Report, UploadError, Uploader};

/// How long a bootloader may take to show up as a port. The numbers are those of the Arduino IDE.
const APPEAR: Duration = Duration::from_secs(10);
/// A port that is still there after this time never went away: its bootloader was running already.
const STAYED: Duration = Duration::from_secs(5);
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// Uploads with the tool that the board's package brings, for every board we have no uploader for.
#[derive(Debug, Clone, PartialEq)]
pub struct PackageUploader {
    /// The board and, if one is used, the programmer.
    pub tools: Tools,
    /// Named in the report.
    pub board: String,
    /// The folder holding the compiled files, and their name, such as `radar.ino`.
    pub build: PathBuf,
    pub project: String,
}

fn names() -> Vec<String> {
    list_ports().map_or_else(|_| Vec::new(), |all| all.into_iter().map(|p| p.name).collect())
}

/// Waits until a port shows up that was not there a moment ago, and returns it. If none does, it is the old one.
fn bootloader(
    old: &str,
    before: Vec<String>,
    mut ports: impl FnMut() -> Vec<String>,
    limits: [Duration; 3],
) -> Option<String> {
    let [appear, stayed, every] = limits;
    let (began, mut last, mut left) = (Instant::now(), before, false);
    loop {
        let now = ports();
        if let Some(new) = now.iter().find(|p| !last.contains(p)) {
            return Some(new.clone());
        }
        let here = now.iter().any(|p| p == old);
        left |= !here;
        if here && !left && began.elapsed() >= stayed {
            return Some(old.into());
        }
        if began.elapsed() >= appear {
            return None;
        }
        last = now;
        sleep(every);
    }
}

/// The line that says what went wrong. Tools like to end with something polite instead.
fn reason(text: &str) -> &str {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    let bad = [
        "error",
        "fail",
        "can't",
        "cannot",
        "could not",
        "unable",
        "not in sync",
        "timeout",
        "no device",
        "not found",
    ];
    lines()
        .find(|l| bad.iter().any(|b| l.to_lowercase().contains(b)))
        .or_else(|| lines().next_back())
        .unwrap_or("it gave no reason.")
}

fn run(command: &[String]) -> Result<(), UploadError> {
    let Some((program, arguments)) = command.split_first() else {
        return Ok(());
    };
    let name = Path::new(program)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut process = Command::new(program);
    process.args(arguments).stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut process, 0x0800_0000); // CREATE_NO_WINDOW
    let output = process.output().map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => UploadError::NoTool(name.clone()),
        _ => UploadError::File(e),
    })?;
    if output.status.success() {
        return Ok(());
    }
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Err(UploadError::Tool {
        message: reason(&text).to_string(),
        name,
        output: text,
    })
}

impl PackageUploader {
    fn command(&self, action: Action, port: &str) -> Result<Vec<String>, UploadError> {
        let found = list_ports().unwrap_or_default().into_iter().find(|p| p.name == port);
        let usb = found.as_ref().and_then(|p| p.usb);
        let port = Port {
            address: port.into(),
            vid: usb.map(|u| u.0),
            pid: usb.map(|u| u.1),
            serial: found.and_then(|p| p.serial_number).unwrap_or_default(),
        };
        let command = self.tools.command(action, &port, &self.build, &self.project);
        Ok(command
            .map_err(|e| UploadError::Package(e.to_string()))?
            .unwrap_or_default())
    }

    /// Runs commands while the port is free. It is opened again afterwards, whatever happens.
    fn act(&self, port: &Session, actions: &[Action]) -> Result<(), UploadError> {
        let mut port = port.borrow()?;
        // Asked for before anything happens: an erased chip without a bootloader would be worse than an error.
        let commands: Vec<_> = actions
            .iter()
            .map(|a| self.command(*a, port.port()))
            .collect::<Result<_, _>>()?;
        // The tool opens the port itself.
        drop(port.take());
        commands.iter().try_for_each(|c| run(c))
    }

    /// Writes the program with an external programmer. On many boards this takes the place of the bootloader.
    pub fn program(&self, port: &Session) -> Result<(), UploadError> {
        self.act(port, &[Action::Program])
    }

    /// Erases the chip, sets its fuses and writes a bootloader, with an external programmer. This changes how the
    /// chip starts, so it is only called after the user confirmed it.
    pub fn burn_bootloader(&self, port: &Session) -> Result<(), UploadError> {
        self.act(port, &[Action::Erase, Action::Bootloader])
    }
}

impl Uploader for PackageUploader {
    fn upload(&self, port: &Session, on_progress: OnProgress) -> Result<Report, UploadError> {
        let mut step = |phase, done| on_progress(Progress { phase, done, total: 1 });
        step(Phase::Connecting, 0);
        let mut port = port.borrow()?;
        let old = port.port().to_string();
        // A board that cannot be uploaded to must not be restarted.
        self.command(Action::Upload, &old)?;
        drop(port.take());
        let mut address = old.clone();
        if self.tools.touch() {
            let before = names();
            // Boards with USB of their own start the bootloader when their port is closed at this speed.
            let mut link = SystemOpener.open(&old, 1200)?;
            link.set_control(false, false)?;
            drop(link);
            if self.tools.waits() {
                let limits = [APPEAR, STAYED, LOOK_EVERY];
                address = bootloader(&old, before, names, limits).ok_or(UploadError::NoBootloader)?;
                // A new port is sometimes listed before it can be opened.
                sleep(Duration::from_millis(250));
            } else {
                sleep(Duration::from_millis(500));
            }
        }
        step(Phase::Writing, 0);
        run(&self.command(Action::Upload, &address)?)?;
        if self.tools.touch() && self.tools.waits() {
            // Opening the bootloader's port again would only lose it once the program starts.
            let end = Instant::now() + Duration::from_secs(2);
            while names().contains(&address) && Instant::now() < end {
                sleep(LOOK_EVERY);
            }
        }
        step(Phase::Verifying, 1);
        Ok(Report {
            board: self.board.clone(),
            ..Report::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays one list of ports after another, then repeats the last.
    fn wait(lists: &[&[&str]]) -> Option<String> {
        let mut at = 0;
        let list = |l: &[&str]| l.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        let limits = [300, 100, 1].map(Duration::from_millis);
        let ports = || {
            at += 1;
            list(lists[at.min(lists.len() - 1)])
        };
        bootloader("COM3", list(lists[0]), ports, limits)
    }

    #[test]
    fn the_new_port_is_used() {
        assert_eq!(
            wait(&[&["COM1", "COM3"], &["COM1"], &["COM1", "COM4"]]).unwrap(),
            "COM4"
        );
        // Both at once, and the same name again.
        assert_eq!(wait(&[&["COM3"], &["COM3", "COM4"]]).unwrap(), "COM4");
        assert_eq!(wait(&[&["COM3"], &[], &[], &["COM3"]]).unwrap(), "COM3");
    }

    #[test]
    fn a_port_that_stays_is_used_and_one_that_is_gone_is_not() {
        assert_eq!(wait(&[&["COM3"]]).unwrap(), "COM3");
        assert_eq!(wait(&[&["COM1", "COM3"], &["COM1"]]), None);
    }

    #[test]
    fn the_line_with_the_reason_is_shown() {
        let text = "avrdude: opening\navrdude: ser_open(): can't open device \"COM9\"\n\navrdude done.  Thank you.\n";
        assert_eq!(reason(text), "avrdude: ser_open(): can't open device \"COM9\"");
        assert_eq!(reason("one\ntwo\n\n"), "two");
        assert_eq!(reason(""), "it gave no reason.");
    }
}
