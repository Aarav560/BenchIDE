//! Works out which command of a platform puts a program on a board. Running it is up to the caller.

use std::fs;
use std::path::Path;

use crate::Error;
use crate::hardware::{Board, Folders, Platform};
use crate::props::{Map, split};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Through the bootloader that is on the board.
    Upload,
    /// With an external programmer.
    Program,
    /// Empties the chip and sets its fuses. The first half of writing a bootloader.
    Erase,
    Bootloader,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Action::Upload => "upload",
            Action::Program => "program",
            Action::Erase => "erase",
            Action::Bootloader => "bootloader",
        }
    }
}

/// The port to upload to, with what USB says about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Port {
    /// Such as `COM3` or `/dev/ttyACM0`.
    pub address: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub serial: String,
}

/// Everything about a board that its upload commands may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    properties: Map,
    programmer: Map,
}

/// The programmers of a platform, with `{id}.` in front of every name.
fn programmers(platform: &Platform) -> Map {
    let text = fs::read(platform.path.join("programmers.txt")).unwrap_or_default();
    Map::parse(&String::from_utf8_lossy(&text))
}

impl Tools {
    pub fn new(at: &Folders, fqbn: &str, programmer: Option<&str>) -> Result<Tools, Error> {
        let board = Board::load(at, fqbn)?;
        let mut properties = board.properties;
        let mut settings = Map::default();
        if let Some(id) = programmer {
            let found = [&board.platform, &board.core]
                .map(|p| programmers(p).below(id))
                .into_iter()
                .find(|p| p.get("name").is_some());
            let found = found.ok_or_else(|| Error::Other(format!("This board has no programmer {id}.")))?;
            properties.merge(&found);
            settings = found;
        }
        Ok(Tools {
            properties,
            programmer: settings,
        })
    }

    /// Whether opening the port at 1200 baud starts the bootloader.
    pub fn touch(&self) -> bool {
        self.properties.text("upload.use_1200bps_touch") == "true"
    }

    /// Whether the bootloader then shows up as a new port.
    pub fn waits(&self) -> bool {
        self.properties.text("upload.wait_for_upload_port") == "true"
    }

    /// The command for `action`, or `None` where the platform says that nothing is to be done. `build` is the folder
    /// with the compiled files, and `project` their name, such as `radar.ino`. What was written is always verified, where
    /// the platform's tool can do that.
    pub fn command(
        &self,
        action: Action,
        port: &Port,
        build: &Path,
        project: &str,
    ) -> Result<Option<Vec<String>>, Error> {
        let mut p = self.properties.clone();
        let name = action.name();
        // A bootloader is written in two steps by one tool.
        let family = if action == Action::Erase { "bootloader" } else { name };
        let tool = [".serial", ".default", ""]
            .iter()
            .find_map(|end| p.get(&format!("{family}.tool{end}")))
            .filter(|t| !t.is_empty())
            .map(|t| t.rsplit(':').next().unwrap_or(t).to_string());
        let missing = || {
            Error::Other(format!(
                "This board's package does not say how to do this ({family}.tool)."
            ))
        };
        let tool = tool.ok_or_else(missing)?;

        // What holds for one kind of port only.
        let special = p.below(&format!("{name}.serial"));
        for (key, value) in special.iter() {
            p.set(&format!("{name}.{key}"), value);
        }
        // Inside a tool's own settings, short names such as {cmd} mean the tool's.
        let own = p.below(&format!("tools.{tool}"));
        p.merge(&own);
        // A programmer may bring its own settings for the tool.
        p.merge(&self.programmer);
        if action == Action::Upload && p.get("upload.protocol").is_none() {
            return Err(Error::Other(
                "This board can only be programmed with an external programmer. Choose yours in the settings.".into(),
            ));
        }
        let label = Path::new(&port.address).file_name().unwrap_or_default();
        let label = if cfg!(windows) {
            port.address.clone()
        } else {
            label.to_string_lossy().into_owned()
        };
        for (key, value) in [
            ("serial.port", port.address.as_str()),
            ("serial.port.file", &label),
            ("upload.port.address", &port.address),
            ("upload.port.label", &label),
            ("upload.port.protocol", "serial"),
            ("upload.port.protocolLabel", "Serial Port (USB)"),
            ("upload.port.properties.name", &label),
            ("upload.port.properties.serialNumber", &port.serial),
        ] {
            p.set(key, value);
        }
        for (key, id) in [("vid", port.vid), ("pid", port.pid)] {
            if let Some(id) = id {
                p.set(&format!("upload.port.properties.{key}"), format!("0x{id:04X}"));
            }
        }
        p.set("build.path", build.to_string_lossy());
        p.set("build.project_name", project);
        // Some platforms use the setting of one action in the pattern of another.
        for name in ["upload", "program", "erase", "bootloader"] {
            if let Some(quiet) = p.get(&format!("{name}.params.quiet")).map(String::from) {
                p.set(&format!("{name}.verbose"), quiet);
            }
            if let Some(verify) = p.get(&format!("{name}.params.verify")).map(String::from) {
                p.set(&format!("{name}.verify"), verify);
            }
        }
        let pattern = p.get(&format!("{name}.pattern")).ok_or_else(missing)?;
        // Braces that are no name stay: some tools have commands with braces of their own.
        let command = split(&p.expand(pattern));
        Ok((!command.is_empty()).then_some(command))
    }
}
