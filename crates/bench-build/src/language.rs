//! Runs `arduino-language-server`, which knows what the code means: completion, definitions, formatting.
//!
//! It is a separate program under the AGPL. We only pass its messages along, as JSON text.

use std::path::Path;
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};

use crate::{BuildError, BuildService};

/// A longer message is a sign of a broken stream, not of a big answer.
const MOST: usize = 64 * 1024 * 1024;

pub struct LanguageServer {
    input: ChildStdin,
    _process: Child,
}

impl LanguageServer {
    /// Starts the server for one board. It asks our `arduino-cli` daemon for libraries and compiler settings,
    /// so it sees the same boards as a build. `style` is a clang-format file. `on_message` returns false to stop listening.
    pub async fn start(
        server: &Path,
        clangd: &Path,
        style: &Path,
        service: &BuildService,
        fqbn: &str,
        mut on_message: impl FnMut(String) -> bool + Send + 'static,
    ) -> Result<Self, BuildError> {
        let mut command = Command::new(server);
        command
            .arg("-clangd")
            .arg(clangd)
            .arg("-format-conf-path")
            .arg(style)
            // Errors come from our own builds, which use the real compiler.
            .arg("-no-real-time-diagnostics")
            .args(["-fqbn", fqbn, "-cli-daemon-addr", &service.address()])
            .args(["-cli-daemon-instance", &service.instance.id.to_string()]);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let failed = |e: std::io::Error| BuildError::NotStarted(e.to_string());
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(failed)?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err(BuildError::NotStarted("it has no input or output".into()));
        };
        tokio::spawn(async move {
            let mut output = BufReader::new(output);
            while let Ok(Some(message)) = read(&mut output).await {
                if !on_message(message) {
                    break;
                }
            }
        });
        Ok(LanguageServer {
            input,
            _process: process,
        })
    }

    pub async fn send(&mut self, message: &str) -> std::io::Result<()> {
        let head = format!("Content-Length: {}\r\n\r\n", message.len());
        self.input.write_all(head.as_bytes()).await?;
        self.input.write_all(message.as_bytes()).await?;
        self.input.flush().await
    }
}

/// One message: headers, an empty line, then as many bytes as the header says. `None` at the end.
async fn read(input: &mut BufReader<impl AsyncRead + Unpin>) -> std::io::Result<Option<String>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).await? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok().filter(|n| *n <= MOST);
        }
    }
    let length = length.ok_or(std::io::ErrorKind::InvalidData)?;
    let mut body = vec![0; length];
    input.read_exact(&mut body).await?;
    Ok(Some(String::from_utf8_lossy(&body).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn messages_are_split_by_their_length() {
        let bytes = "Content-Length: 4\r\n\r\n\"é\"content-length: 2\r\nOther: x\r\n\r\n{}";
        let mut input = BufReader::new(bytes.as_bytes());
        assert_eq!(read(&mut input).await.unwrap().as_deref(), Some("\"é\""));
        assert_eq!(read(&mut input).await.unwrap().as_deref(), Some("{}"));
        assert_eq!(read(&mut input).await.unwrap(), None);
        let mut bad = BufReader::new("Content-Length: 99999999999\r\n\r\n{}".as_bytes());
        assert!(read(&mut bad).await.is_err());
    }
}
