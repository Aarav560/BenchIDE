//! Hands a build to our own engine, on a thread of its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bench_engine::Error;

use crate::{BuildError, Built, Job, Lock, Properties};

/// Stops the engine when the caller no longer waits.
struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(crate) async fn compile(
    folders: bench_engine::Folders,
    cache: Option<std::path::PathBuf>,
    job: &Job,
    on_percent: &mut impl FnMut(f32),
) -> Result<Built, BuildError> {
    let cache = cache.or_else(bench_engine::cache);
    let cache = cache.ok_or_else(|| BuildError::Other("There is no folder for the build.".into()))?;
    let work = bench_engine::Job {
        sketch: job.sketch.clone(),
        fqbn: job.fqbn.clone(),
        unsaved: job.unsaved.clone(),
        warnings: job.warnings.clone(),
        cache,
        folder: None,
    };
    let stop = Stop(Arc::default());
    let flag = stop.0.clone();
    let (sender, mut parts) = tokio::sync::mpsc::unbounded_channel();
    let task = tokio::task::spawn_blocking(move || {
        bench_engine::build(&folders, &work, &flag, &|part| {
            // Nobody listens any more when the build was stopped.
            let _ = sender.send(part);
        })
    });
    // The channel closes when the build is over.
    while let Some(part) = parts.recv().await {
        on_percent(part * 100.0);
    }
    let built = task
        .await
        .map_err(|e| BuildError::Other(e.to_string()))?
        .map_err(|e| match e {
            Error::Sketch { diagnostics, output } => BuildError::Sketch { diagnostics, output },
            Error::MissingPlatform(name) => BuildError::MissingPlatform(name),
            Error::TooBig(message) => BuildError::TooBig(message),
            other => BuildError::Other(other.to_string()),
        })?;
    Ok(Built {
        lock: Lock::of_own(&built, &job.fqbn),
        folder: built.folder,
        properties: Properties::from_pairs(built.properties.iter()),
        sections: built.sections,
        warnings: built.warnings,
        fallback: None,
    })
}
