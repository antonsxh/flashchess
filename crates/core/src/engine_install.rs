//! Finds Stockfish on this machine or installs the official build.
//!
//! The download only happens on explicit request and is checked against a
//! built-in checksum. After that flashchess works offline.

use std::{
    env, fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::net::agent;
use crate::tr;

pub const VERSION: &str = "Stockfish 19";
const BASE: &str = "https://github.com/official-stockfish/Stockfish/releases/download/sf_19/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Package {
    pub file: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// Official package for a target system, named as in `std::env::consts`.
pub fn package_for(os: &str, arch: &str) -> Option<Package> {
    let (file, sha256, size) = match (os, arch) {
        ("linux", "x86_64") => (
            "stockfish-linux-x86-64-universal.tar.gz",
            "9defc0d4e55d49c65a6d042f3e571a39fcea499ade6dbe741b53b8c65e03611f",
            81_388_977,
        ),
        ("linux", "aarch64") => (
            "stockfish-linux-arm64-universal.tar.gz",
            "fe26cfd1d9db4c8af3d21e24d9ff34cacb31c1f940085a7583da11796f2bac01",
            80_181_250,
        ),
        ("macos", _) => (
            "stockfish-macos-universal.tar.gz",
            "a1f0e3bcc5a6927a11fe6fc8e54a779754645f3c2bae2cf13420fd1957adaa77",
            82_323_876,
        ),
        ("windows", "x86_64") => (
            "stockfish-windows-x86-64-universal.zip",
            "3c8bf1f9ea66a09350a40df4f632288285ac206d99f33ab5842c408fc30b48a7",
            81_431_614,
        ),
        ("windows", "aarch64") => (
            "stockfish-windows-arm64-universal.zip",
            "8372ad3f0d7276deb2c70f801f541ec7db463219fc6d9c7592864e542aa4f401",
            80_190_536,
        ),
        _ => return None,
    };
    Some(Package { file, sha256, size })
}

pub fn exe_name(os: &str) -> &'static str {
    if os == "windows" {
        "stockfish.exe"
    } else {
        "stockfish"
    }
}

/// Search order: user's choice, bundled, installed, PATH.
pub fn locate(custom: Option<&Path>, data_dir: &Path) -> Option<PathBuf> {
    let exe = exe_name(env::consts::OS);
    let mut candidates: Vec<PathBuf> = Vec::new();
    candidates.extend(custom.map(Path::to_owned));
    candidates.extend(env::var_os("FLASHCHESS_STOCKFISH").map(PathBuf::from));
    if let Some(dir) = env::current_exe().ok().as_deref().and_then(Path::parent) {
        candidates.push(dir.join(exe));
        candidates.push(dir.join("../Resources").join(exe));
        candidates.push(dir.join("../lib/flashchess").join(exe));
    }
    candidates.push(data_dir.join("engine").join(exe));
    if let Some(path) = env::var_os("PATH") {
        candidates.extend(env::split_paths(&path).map(|d| d.join(exe)));
    }
    // Debian puts games outside the usual PATH.
    candidates.push("/usr/games/stockfish".into());
    candidates.into_iter().find(|p| p.is_file())
}

/// Downloads, verifies and unpacks Stockfish into `dir`.
pub fn install(
    pkg: Package,
    os: &str,
    dir: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<PathBuf> {
    let url = format!("{BASE}{}", pkg.file);
    let response = agent(None).get(&url).call().with_context(|| {
        tr!(
            "Stockfish konnte nicht geladen werden",
            "Stockfish could not be downloaded"
        )
    })?;
    if !response.status().is_success() {
        let status = response.status();
        bail!(tr!(
            "Stockfish: Server antwortet mit {status}",
            "Stockfish: the server responded with {status}"
        ));
    }
    let mut body = response.into_body();
    let mut data = Vec::with_capacity(pkg.size as usize);
    // Allow a bit more than expected; the checksum catches a wrong size.
    let mut reader = body.with_config().limit(pkg.size + 1024).reader();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        let n = reader
            .read(&mut chunk)
            .with_context(|| tr!("Download abgebrochen", "Download interrupted"))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..n]);
        progress(data.len() as u64, pkg.size);
    }
    install_archive(pkg, os, &data, dir)
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn install_archive(pkg: Package, os: &str, data: &[u8], dir: &Path) -> Result<PathBuf> {
    if sha256_hex(data) != pkg.sha256 {
        let file = pkg.file;
        bail!(tr!(
            "Prüfsumme von {file} stimmt nicht – Download verworfen",
            "Checksum mismatch for {file} – download discarded"
        ));
    }
    fs::create_dir_all(dir)?;
    let target = dir.join(exe_name(os));
    let mut found = false;
    // Licence and authors belong to the engine (GPLv3) and are stored with it.
    let mut store = |path: &Path, reader: &mut dyn Read| -> Result<()> {
        let parts: Vec<_> = path.components().collect();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if parts.len() != 2 {
            return Ok(());
        }
        let out = match name {
            "Copying.txt" => dir.join("Stockfish-Copying.txt"),
            "AUTHORS" => dir.join("Stockfish-AUTHORS.txt"),
            n if n.starts_with("stockfish-") => {
                found = true;
                target.clone()
            }
            _ => return Ok(()),
        };
        let tmp = out.with_extension("part");
        let mut file = fs::File::create(&tmp)?;
        std::io::copy(reader, &mut file)?;
        #[cfg(unix)]
        if out == target {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        drop(file);
        fs::rename(&tmp, &out)?;
        Ok(())
    };
    if pkg.file.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if let Some(path) = entry.enclosed_name().filter(|_| entry.is_file()) {
                store(&path, &mut entry)?;
            }
        }
    } else {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(data));
        for entry in tar.entries()? {
            let mut entry = entry?;
            if entry.header().entry_type().is_file() {
                let path = entry.path()?.into_owned();
                store(&path, &mut entry)?;
            }
        }
    }
    if !found {
        let file = pkg.file;
        bail!(tr!(
            "Im Archiv {file} fehlt die Engine",
            "The archive {file} does not contain the engine"
        ));
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_desktop_target_has_a_package() {
        for (os, arch) in [
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("macos", "aarch64"),
            ("macos", "x86_64"),
            ("windows", "x86_64"),
            ("windows", "aarch64"),
        ] {
            assert_eq!(package_for(os, arch).unwrap().sha256.len(), 64);
        }
        assert!(package_for("plan9", "x86_64").is_none());
    }

    #[test]
    fn manipulated_archives_are_rejected() {
        let dir = env::temp_dir().join("flashchess-test-reject");
        let pkg = package_for("linux", "x86_64").unwrap();
        let err = install_archive(pkg, "linux", b"nope", &dir).unwrap_err();
        assert!(err.to_string().contains("Checksum"));
        assert!(!dir.join("stockfish").exists());
    }
}
