use std::path::PathBuf;
use std::process::{Command, Stdio};

use bench_ports::Session;

use crate::{OnProgress, Phase, Progress, Report, UploadError, Uploader};

/// Uploads through `arduino-cli`, for every board we have no uploader for.
#[derive(Debug, Clone)]
pub struct CliUploader {
    pub cli: PathBuf,
    /// The board's full name, such as `arduino:avr:mega`.
    pub fqbn: String,
    /// The folder holding the compiled files.
    pub build: PathBuf,
    /// An external programmer, such as `usbasp`, instead of the bootloader.
    pub programmer: Option<String>,
}

impl CliUploader {
    /// Writes a bootloader and the fuses with an external programmer. This changes how the chip starts, so it is
    /// only called after the user confirmed it.
    pub fn burn_bootloader(&self, port: &Session) -> Result<(), UploadError> {
        self.run(port, &["burn-bootloader", "--verify"])
    }

    fn run(&self, port: &Session, arguments: &[&str]) -> Result<(), UploadError> {
        let mut port = port.borrow()?;
        // The CLI opens the port itself, so ours must be closed first. It is reopened on return.
        drop(port.take());
        let mut command = Command::new(&self.cli);
        command
            .args(arguments)
            .args(["--fqbn", &self.fqbn, "--port", port.port()]);
        if let Some(programmer) = &self.programmer {
            command.args(["--programmer", programmer]);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let output = command.stdin(Stdio::null()).output()?;
        if output.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&output.stderr);
        let last = text
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("it gave no reason.");
        Err(UploadError::Cli(last.trim().to_string()))
    }
}

impl Uploader for CliUploader {
    fn upload(&self, port: &Session, on_progress: OnProgress) -> Result<Report, UploadError> {
        on_progress(Progress {
            phase: Phase::Writing,
            done: 0,
            total: 1,
        });
        self.run(
            port,
            &["upload", "--verify", "--input-dir", &self.build.to_string_lossy()],
        )?;
        on_progress(Progress {
            phase: Phase::Verifying,
            done: 1,
            total: 1,
        });
        Ok(Report {
            board: self.fqbn.clone(),
            ..Report::default()
        })
    }
}
