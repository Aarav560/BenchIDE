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
}

impl Uploader for CliUploader {
    fn upload(&self, port: &Session, on_progress: OnProgress) -> Result<Report, UploadError> {
        let mut port = port.borrow()?;
        // The CLI opens the port itself, so ours must be closed first. It is reopened on return.
        drop(port.take());
        on_progress(Progress {
            phase: Phase::Writing,
            done: 0,
            total: 1,
        });
        let output = Command::new(&self.cli)
            .args([
                "upload",
                "--fqbn",
                &self.fqbn,
                "--port",
                port.port(),
                "--verify",
                "--input-dir",
            ])
            .arg(&self.build)
            .stdin(Stdio::null())
            .output()?;
        if !output.status.success() {
            let text = String::from_utf8_lossy(&output.stderr);
            let last = text
                .lines()
                .rfind(|l| !l.trim().is_empty())
                .unwrap_or("it gave no reason.");
            return Err(UploadError::Cli(last.trim().to_string()));
        }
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
