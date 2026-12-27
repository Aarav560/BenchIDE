use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::{CliUploader, Esp32Uploader, FlashFile, UnoUploader, UploadError, Uploader, parse_flash_files, parse_hex};

/// What an upload needs, read into memory so that a later build cannot change it.
#[derive(Debug, Clone, PartialEq)]
pub enum Image {
    /// Files at their flash addresses, for our own uploaders.
    Files(Vec<FlashFile>),
    /// Everything else goes through `arduino-cli` from this folder.
    Folder(PathBuf),
}

fn is_uno(fqbn: &str) -> bool {
    fqbn == "arduino:avr:uno" || fqbn.starts_with("arduino:avr:uno:")
}

impl Image {
    /// Reads a finished build. `arguments` are what the board's platform would hand to its upload tool.
    pub fn read(fqbn: &str, sketch: &Path, folder: &Path, arguments: Option<&str>) -> Result<Self, UploadError> {
        let named = |path: &Path, e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", path.display()));
        if is_uno(fqbn) {
            let name = sketch.file_name().unwrap_or_default().to_string_lossy();
            let path = folder.join(format!("{name}.ino.hex"));
            let data = parse_hex(&fs::read_to_string(&path).map_err(|e| named(&path, e))?)?;
            return Ok(Image::Files(vec![FlashFile { address: 0, data }]));
        }
        if fqbn.starts_with("esp32:")
            && let Some(files) = arguments.and_then(parse_flash_files)
        {
            let read = |(address, path): (u32, PathBuf)| match fs::read(&path) {
                Ok(data) => Ok(FlashFile { address, data }),
                Err(e) => Err(named(&path, e).into()),
            };
            return files.into_iter().map(read).collect::<Result<_, _>>().map(Image::Files);
        }
        Ok(Image::Folder(folder.to_path_buf()))
    }

    /// The uploader for this board. `previous` is what the board holds as far as we know, and `cli` is only used for
    /// boards we have no uploader for.
    pub fn uploader(
        &self,
        fqbn: &str,
        previous: Vec<FlashFile>,
        fastest: u32,
        cli: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<Box<dyn Uploader>, UploadError> {
        Ok(match self {
            Image::Files(files) if is_uno(fqbn) => {
                let data = files.first().map(|f| f.data.clone()).unwrap_or_default();
                Box::new(UnoUploader::new(data, previous.into_iter().next().map(|f| f.data))?)
            }
            Image::Files(files) => Box::new(Esp32Uploader::new(files.clone(), previous, fastest)?),
            Image::Folder(folder) => Box::new(CliUploader {
                cli: cli().ok_or_else(|| UploadError::Cli("arduino-cli was not found.".into()))?,
                fqbn: fqbn.into(),
                build: folder.clone(),
                programmer: None,
            }),
        })
    }
}
