use std::path::{Path, PathBuf};
use std::{fs, io};

use bench_engine::upload::Tools;

use crate::{
    Esp32Uploader, FlashFile, PackageUploader, UnoUploader, UploadError, Uploader, parse_flash_files, parse_hex,
};

/// What an upload needs, read into memory so that a later build cannot change it.
#[derive(Debug, Clone, PartialEq)]
pub enum Image {
    /// Files at their flash addresses, for our own uploaders.
    Files(Vec<FlashFile>),
    /// Everything else is up to the tool of the board's package.
    Package(Box<PackageUploader>),
}

fn is_uno(fqbn: &str) -> bool {
    fqbn == "arduino:avr:uno" || fqbn.starts_with("arduino:avr:uno:")
}

impl Image {
    /// Reads a finished build. `arguments` are what the board's platform would hand to its upload tool,
    /// and `tools` is only asked for boards we have no uploader for.
    pub fn read<E>(
        fqbn: &str,
        sketch: &Path,
        folder: &Path,
        arguments: Option<&str>,
        tools: impl FnOnce() -> Result<Tools, E>,
    ) -> Result<Self, E>
    where
        E: From<UploadError>,
    {
        let named = |path: &Path, e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", path.display()));
        let name = sketch.file_name().unwrap_or_default().to_string_lossy();
        if is_uno(fqbn) {
            let path = folder.join(format!("{name}.ino.hex"));
            let text = fs::read_to_string(&path).map_err(|e| UploadError::from(named(&path, e)))?;
            let data = parse_hex(&text).map_err(UploadError::from)?;
            return Ok(Image::Files(vec![FlashFile { address: 0, data }]));
        }
        if fqbn.starts_with("esp32:")
            && let Some(files) = arguments.and_then(parse_flash_files)
        {
            let read = |(address, path): (u32, PathBuf)| match fs::read(&path) {
                Ok(data) => Ok(FlashFile { address, data }),
                Err(e) => Err(UploadError::from(named(&path, e)).into()),
            };
            return files.into_iter().map(read).collect::<Result<_, E>>().map(Image::Files);
        }
        Ok(Image::Package(Box::new(PackageUploader {
            tools: tools()?,
            board: fqbn.into(),
            build: folder.to_path_buf(),
            project: format!("{name}.ino"),
        })))
    }

    /// The uploader for this board. `previous` is what the board holds as far as we know.
    pub fn uploader(
        &self,
        fqbn: &str,
        previous: Vec<FlashFile>,
        fastest: u32,
    ) -> Result<Box<dyn Uploader>, UploadError> {
        Ok(match self {
            Image::Files(files) if is_uno(fqbn) => {
                let data = files.first().map(|f| f.data.clone()).unwrap_or_default();
                Box::new(UnoUploader::new(data, previous.into_iter().next().map(|f| f.data))?)
            }
            Image::Files(files) => Box::new(Esp32Uploader::new(files.clone(), previous, fastest)?),
            Image::Package(uploader) => uploader.clone(),
        })
    }
}
