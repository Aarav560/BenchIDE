//! Downloads files, checks them and unpacks them.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::{Error, Step};

/// What a list says about a file.
#[derive(Debug, Clone, Default)]
pub(crate) struct Remote {
    pub url: String,
    /// The name to keep it under.
    pub file: String,
    /// `SHA-256:…`
    pub checksum: String,
    pub size: u64,
}

/// `proxy` may be empty: then the environment decides.
pub(crate) fn agent(proxy: &str) -> ureq::Agent {
    let proxy = ureq::Proxy::new(proxy).ok().or_else(ureq::Proxy::try_from_env);
    ureq::Agent::config_builder()
        .proxy(proxy)
        // The certificates of the system, so that networks with their own, such as at some schools, work too.
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .user_agent(concat!("BenchIDE/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(30)))
        // A connection that says nothing for this long is dead. Large files may take as long as they need.
        .timeout_per_read(Some(Duration::from_secs(60)))
        .build()
        .into()
}

fn failed(url: &str, e: &impl std::fmt::Display) -> Error {
    Error::Other(format!("{url} could not be downloaded: {e}"))
}

/// Some lists still give addresses without encryption, though their servers have it.
fn open_url(agent: &ureq::Agent, url: &str) -> Result<ureq::http::Response<ureq::Body>, Error> {
    if let Some(rest) = url.strip_prefix("http://")
        && let Ok(answer) = agent.get(format!("https://{rest}")).call()
    {
        return Ok(answer);
    }
    agent.get(url).call().map_err(|e| failed(url, &e))
}

/// Downloads a small file into memory.
pub(crate) fn text(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, Error> {
    let mut answer = agent.get(url).call().map_err(|e| failed(url, &e))?;
    // The list of libraries has 63 MB and is growing.
    let limit = 512 << 20;
    answer
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| failed(url, &e))
}

/// Downloads a file unless it is there already, and checks it against its list. Nothing unchecked is ever returned.
pub(crate) fn file(
    agent: &ureq::Agent,
    remote: &Remote,
    folder: &Path,
    label: &str,
    on_step: &mut dyn FnMut(Step),
) -> Result<PathBuf, Error> {
    let wanted = remote.checksum.strip_prefix("SHA-256:").ok_or_else(|| {
        Error::Other(format!(
            "{} has no SHA-256 checksum, so it cannot be checked.",
            remote.file
        ))
    })?;
    let to = folder.join(plain(&remote.file)?);
    if checksum(&to).is_ok_and(|c| c.eq_ignore_ascii_case(wanted)) {
        return Ok(to);
    }
    fs::create_dir_all(folder)?;
    let mut answer = open_url(agent, &remote.url)?;
    let part = folder.join(format!("{}.{}.part", remote.file, std::process::id()));
    let mut save = || -> Result<String, Error> {
        let mut out = fs::File::create(&part)?;
        let mut input = answer.body_mut().as_reader();
        let (mut hash, mut done, mut told) = (Sha256::new(), 0, 0);
        let mut buffer = vec![0; 1 << 16];
        loop {
            let count = input.read(&mut buffer).map_err(|e| failed(&remote.url, &e))?;
            if count == 0 {
                break;
            }
            out.write_all(&buffer[..count])?;
            hash.update(&buffer[..count]);
            done += count as u64;
            if done - told > 1 << 18 {
                told = done;
                on_step(Step {
                    label: format!("Downloading {label}"),
                    done,
                    total: remote.size,
                });
            }
        }
        out.flush()?;
        Ok(hex(&hash.finalize()))
    };
    let result = save();
    if let Ok(found) = &result
        && found.eq_ignore_ascii_case(wanted)
    {
        fs::rename(&part, &to)?;
        return Ok(to);
    }
    let _ = fs::remove_file(&part);
    result?;
    Err(Error::Other(format!(
        "{} is not the file that its list describes. It was deleted.",
        remote.file
    )))
}

/// A name that stays inside its folder.
pub(crate) fn plain(name: &str) -> Result<&str, Error> {
    let mut parts = Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) if !name.contains(['/', '\\', ':']) => Ok(name),
        _ => Err(Error::Other(format!("“{name}” is not a file name."))),
    }
}

fn checksum(path: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut input = fs::File::open(path)?;
    let mut buffer = vec![0; 1 << 16];
    loop {
        match input.read(&mut buffer)? {
            0 => return Ok(hex(&hash.finalize())),
            count => hash.update(&buffer[..count]),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Unpacks an archive into `to`, which must not exist. The one folder that archives consist of is left out.
pub(crate) fn unpack(archive: &Path, to: &Path, work: &Path) -> Result<(), Error> {
    let name = archive.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    fs::create_dir_all(work)?;
    let unique = |n: u32| work.join(format!("new-{}-{n}", std::process::id()));
    let inside = (0..).map(unique).find(|p| !p.exists()).unwrap_or_else(|| unique(0));
    fs::create_dir(&inside)?;
    let result = open(archive, &name, &inside).and_then(|()| {
        // Loose files and macOS's own folder beside it do not count.
        let folders: Vec<PathBuf> = fs::read_dir(&inside)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && !p.ends_with("__MACOSX"))
            .collect();
        let [root] = &folders[..] else {
            return Err(Error::Other(format!("{name} does not hold exactly one folder.")));
        };
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        rename(root, to)?;
        Ok(())
    });
    let _ = fs::remove_dir_all(&inside);
    result
}

/// On Windows a virus scanner may hold new files for a moment.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(_) if cfg!(windows) && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

fn open(archive: &Path, name: &str, to: &Path) -> Result<(), Error> {
    let input = io::BufReader::new(fs::File::open(archive)?);
    let broken = |e: &dyn std::fmt::Display| Error::Other(format!("{name} could not be unpacked: {e}"));
    let ends = |all: &[&str]| all.iter().any(|e| name.ends_with(e));
    // Both crates refuse names that lead out of the folder.
    let tar = |input: &mut dyn Read| {
        let mut tar = tar::Archive::new(input);
        tar.set_preserve_mtime(true);
        tar.unpack(to).map_err(|e| broken(&e))
    };
    if ends(&[".zip"]) {
        let mut zip = zip::ZipArchive::new(input).map_err(|e| broken(&e))?;
        zip.extract(to).map_err(|e| broken(&e))
    } else if ends(&[".tar.gz", ".tgz"]) {
        tar(&mut flate2::read::MultiGzDecoder::new(input))
    } else if ends(&[".tar.bz2", ".tar.bz", ".tbz"]) {
        tar(&mut bzip2::read::MultiBzDecoder::new(input))
    } else if ends(&[".tar.xz", ".txz"]) {
        tar(&mut lzma_rust2::XzReader::new(input, true))
    } else if ends(&[".tar.zst"]) {
        tar(&mut ruzstd::decoding::StreamingDecoder::new(input).map_err(|e| broken(&e))?)
    } else {
        Err(broken(&"this kind of archive is not known"))
    }
}

/// Reads the files of a `.tar.bz2` in memory.
pub(crate) fn members(archive: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let mut found = Vec::new();
    for entry in tar::Archive::new(bzip2::read::MultiBzDecoder::new(archive)).entries()? {
        let mut entry = entry?;
        let name = entry
            .path()?
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        found.push((name, bytes));
    }
    Ok(found)
}

/// The key that Arduino signs its lists with: RSA, 4096 bits, fingerprint
/// DE5C C440 A157 1670 AB6D B7C5 24A2 6BAD 7F29 4291.
const KEY: &[u8] = include_bytes!("keys/arduino.bin");

/// Checks an OpenPGP signature (RFC 4880, version 4, RSA with SHA-512) by Arduino.
pub(crate) fn signed(data: &[u8], signature: &[u8]) -> bool {
    check(data, signature).is_some()
}

fn check(data: &[u8], signature: &[u8]) -> Option<()> {
    let short = |bytes: &[u8], at: usize| Some(usize::from(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?])));
    // A signature packet, with its length in one or two bytes.
    let body = match signature {
        [0xC2, length @ 0..=191, rest @ ..] => rest.get(..usize::from(*length))?,
        [0xC2, a @ 192..=223, b, rest @ ..] => rest.get(..((usize::from(*a) - 192) << 8) + usize::from(*b) + 192)?,
        _ => return None,
    };
    // Version 4, over a file, RSA, SHA-512.
    if body.get(..4)? != [4, 0, 1, 10] {
        return None;
    }
    let covered = body.get(..6 + short(body, 4)?)?;
    let rest = body.get(covered.len()..)?;
    let rest = rest.get(2 + short(rest, 0)?..)?;
    let bits = short(rest, 2)?;
    let number = rest.get(4..4 + bits.div_ceil(8))?;
    // Leading zeros are left out in the file, but the check wants them.
    let mut full = vec![0; KEY.len().checked_sub(number.len())?];
    full.extend_from_slice(number);

    let mut message = Vec::with_capacity(data.len() + covered.len() + 6);
    message.extend_from_slice(data);
    message.extend_from_slice(covered);
    message.extend_from_slice(&[4, 0xFF]);
    message.extend_from_slice(&u32::try_from(covered.len()).ok()?.to_be_bytes());
    aws_lc_rs::signature::RsaPublicKeyComponents { n: KEY, e: &[1, 0, 1] }
        .verify(&aws_lc_rs::signature::RSA_PKCS1_2048_8192_SHA512, &message, &full)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_their_folder() {
        assert!(plain("a-1.0.zip").is_ok());
        for name in ["", ".", "..", "../a", "a/b", "/a", "a\\b", "C:a"] {
            assert!(plain(name).is_err(), "{name}");
        }
    }

    /// The smallest list that Arduino signed was too big for a test, so this uses the installed one.
    #[test]
    fn a_changed_list_is_noticed() {
        let Some(folders) = crate::Folders::find() else { return };
        let read = |name: &str| fs::read(folders.data.join(name));
        let (Ok(mut list), Ok(signature)) = (read("package_index.json"), read("package_index.json.sig")) else {
            eprintln!("Skipped: no board list is installed.");
            return;
        };
        assert!(signed(&list, &signature));
        list[1000] ^= 1;
        assert!(!signed(&list, &signature));
        assert!(!signed(&list, &signature[..100]) && !signed(&list, &[]));
    }

    #[test]
    fn archives_lose_their_outer_folder_and_cannot_leave_it() {
        let work = std::env::temp_dir().join(format!("bench-unpack-{}", std::process::id()));
        fs::create_dir_all(&work).unwrap();
        let make = |name: &str, files: &[&str]| {
            let path = work.join(name);
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
                fs::File::create(&path).unwrap(),
                flate2::Compression::fast(),
            ));
            for file in files {
                let mut header = tar::Header::new_gnu();
                // `set_path` would refuse the bad ones.
                header.as_gnu_mut().unwrap().name[..file.len()].copy_from_slice(file.as_bytes());
                header.set_size(2);
                header.set_mode(0o644);
                header.set_cksum();
                tar.append(&header, &b"hi"[..]).unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap();
            path
        };
        let good = make("a.tar.gz", &["root/in/x.txt", "loose.txt", "__MACOSX/y"]);
        unpack(&good, &work.join("to/good"), &work.join("tmp")).unwrap();
        assert_eq!(fs::read(work.join("to/good/in/x.txt")).unwrap(), b"hi");
        let _ = unpack(
            &make("b.tgz", &["root/x", "../../out.txt"]),
            &work.join("to/bad"),
            &work.join("tmp"),
        );
        assert!(!work.join("out.txt").exists() && !work.join("tmp/out.txt").exists());
        assert!(unpack(&make("c.tgz", &["a/x", "b/x"]), &work.join("to/two"), &work.join("tmp")).is_err());
        assert!(!work.join("to/two").exists());
        assert_eq!(fs::read_dir(work.join("tmp")).unwrap().count(), 0);
        fs::remove_dir_all(work).unwrap();
    }
}
