//! Runs `clangd`, which knows what the code means: completion, definitions, formatting.
//!
//! It is a separate program and knows plain C++. [`Translator`] makes sketches look like that to it.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bench_engine::{Folders, Reading};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedSender;

use crate::translate::Translator;
use crate::{BuildError, Catalog, Job, away, cache};

/// A longer message is a sign of a broken stream, not of a big answer.
const MOST: usize = 64 * 1024 * 1024;
/// How long the user must have stopped typing before the sketch is looked at again.
const PAUSE: Duration = Duration::from_millis(800);

type Shared = Arc<Mutex<Translator>>;
/// Gets each message for the editor. Returns false to stop listening.
type Listener = Arc<Mutex<dyn FnMut(String) -> bool + Send>>;

pub struct LanguageServer {
    translator: Shared,
    input: UnboundedSender<Value>,
    editor: Listener,
    changed: Arc<Notify>,
    /// Ends the looking when the server is dropped.
    _looking: Looking,
    _process: Child,
}

struct Looking {
    task: tokio::task::JoinHandle<()>,
    stop: Arc<AtomicBool>,
}

impl Drop for Looking {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.task.abort();
    }
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn look(folders: &Folders, job: &Job, stop: &Arc<AtomicBool>) -> Result<Reading, BuildError> {
    let (folders, work, stop) = (folders.clone(), job.work(cache()?), Arc::clone(stop));
    away(move || bench_engine::read(&folders, &work, &stop)).await
}

impl LanguageServer {
    /// Starts `clangd` for one board and sketch. `style` is a clang-format file, for sketches that have none of their own.
    /// `on_message` returns false to stop listening.
    pub async fn start(
        clangd: &Path,
        style: &str,
        catalog: &Catalog,
        fqbn: &str,
        sketch: &Path,
        on_message: impl FnMut(String) -> bool + Send + 'static,
    ) -> Result<Self, BuildError> {
        let mut job = Job {
            sketch: sketch.into(),
            fqbn: fqbn.into(),
            ..Job::default()
        };
        let folders = catalog.store.folders().clone();
        let stop = Arc::<AtomicBool>::default();
        let reading = look(&folders, &job, &stop).await?;
        let failed = |e: std::io::Error| BuildError::Other(format!("clangd did not start: {e}"));
        // clangd looks for this file above the one it formats.
        let own = std::fs::read_to_string(sketch.join(".clang-format"));
        std::fs::write(reading.folder.join(".clang-format"), own.as_deref().unwrap_or(style)).map_err(failed)?;
        let translator: Shared = Arc::new(Mutex::new(Translator::new(sketch, reading)));

        let mut command = Command::new(clangd);
        command.args([
            "--background-index=false",
            "--clang-tidy=false",
            "--header-insertion=never",
            "--pch-storage=memory",
            "--log=error",
            "-j=2",
        ]);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(failed)?;
        let (Some(mut pipe), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err(BuildError::Other("clangd has no input or output.".into()));
        };
        // Written by a task of its own: a full pipe must not hold up the reading, or both programs wait for each other.
        let (input, mut messages) = tokio::sync::mpsc::unbounded_channel::<Value>();
        tokio::spawn(async move {
            while let Some(message) = messages.recv().await {
                let text = message.to_string();
                let text = format!("Content-Length: {}\r\n\r\n{text}", text.len());
                if pipe.write_all(text.as_bytes()).await.is_err() || pipe.flush().await.is_err() {
                    break;
                }
            }
        });
        let editor: Listener = Arc::new(Mutex::new(on_message));
        let (heard, shared) = (Arc::clone(&editor), Arc::clone(&translator));
        tokio::spawn(async move {
            let mut output = BufReader::new(output);
            while let Ok(Some(message)) = read(&mut output).await {
                let Ok(message) = serde_json::from_str(&message) else {
                    continue;
                };
                let message = lock(&shared).take_clangd(message);
                if message.is_some_and(|m| !lock(&heard)(m.to_string())) {
                    break;
                }
            }
        });

        // New libraries and functions are found while the user pauses.
        let changed = Arc::new(Notify::new());
        let (noticed, shared, out, flag) = (
            Arc::clone(&changed),
            Arc::clone(&translator),
            input.clone(),
            Arc::clone(&stop),
        );
        let task = tokio::spawn(async move {
            loop {
                noticed.notified().await;
                while tokio::time::timeout(PAUSE, noticed.notified()).await.is_ok() {}
                job.unsaved = lock(&shared).unsaved();
                let Ok(reading) = look(&folders, &job, &flag).await else {
                    continue;
                };
                let mut translator = lock(&shared);
                // If the text went on, its lines are elsewhere by now. Then this happens again soon.
                if translator.unsaved() == job.unsaved {
                    for message in translator.renew(reading) {
                        let _ = out.send(message);
                    }
                }
            }
        });
        Ok(LanguageServer {
            translator,
            input,
            editor,
            changed,
            _looking: Looking { task, stop },
            _process: process,
        })
    }

    /// Passes on a message from the editor.
    pub fn send(&self, message: &str) -> Result<(), BuildError> {
        let message = serde_json::from_str(message).map_err(|e| BuildError::Other(e.to_string()))?;
        let mut translator = lock(&self.translator);
        let out = translator.take_editor(message);
        for message in out.clangd {
            self.input
                .send(message)
                .map_err(|_| BuildError::Other("clangd stopped.".into()))?;
        }
        drop(translator);
        for message in out.editor {
            lock(&self.editor)(message.to_string());
        }
        if out.changed {
            self.changed.notify_one();
        }
        Ok(())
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
