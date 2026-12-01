// SPDX-License-Identifier: GPL-3.0-or-later

//! XDG directory layout and 0600/0700 file permission helpers.

use std::env;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

use crate::error::{ClipdError, Result};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Resolved XDG paths for `clipd` data and configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub img_dir: PathBuf,
    pub thumb_dir: PathBuf,
    pub config_dir: PathBuf,
    pub config_path: PathBuf,
}

impl AppPaths {
    /// Resolve paths from `$XDG_DATA_HOME`, `$XDG_CONFIG_HOME`, or `$HOME`.
    pub fn from_env() -> Result<Self> {
        let home = env::var_os("HOME").map(PathBuf::from);
        let data_root = env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty() && Path::new(v).is_absolute())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".local/share")))
            .ok_or(ClipdError::MissingHomeDir)?;

        let config_root = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty() && Path::new(v).is_absolute())
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".config")))
            .ok_or(ClipdError::MissingHomeDir)?;

        Ok(Self::from_roots(&data_root, &config_root))
    }

    /// Build paths rooted under explicit data and config base directories (useful for tests).
    pub fn from_roots(data_root: &Path, config_root: &Path) -> Self {
        let data_dir = data_root.join("clipd");
        let config_dir = config_root.join("clipd");
        Self {
            db_path: data_dir.join("clipd.db"),
            img_dir: data_dir.join("img"),
            thumb_dir: data_dir.join("thumb"),
            config_path: config_dir.join("config.toml"),
            data_dir,
            config_dir,
        }
    }

    /// Create all required directories with `0700` permissions.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.data_dir,
            &self.img_dir,
            &self.thumb_dir,
            &self.config_dir,
        ] {
            ensure_dir_0700(dir)?;
        }
        Ok(())
    }

    /// Enforce `0600` permissions on the SQLite DB and its WAL/SHM sidecar files if present.
    pub fn enforce_db_permissions(&self) -> Result<()> {
        enforce_0600(&self.db_path)?;
        if let Some(name) = self.db_path.file_name().and_then(|n| n.to_str()) {
            let parent = self.db_path.parent().unwrap_or_else(|| Path::new("."));
            enforce_0600(&parent.join(format!("{name}-wal")))?;
            enforce_0600(&parent.join(format!("{name}-shm")))?;
        }
        Ok(())
    }
}

/// Create `dir` (and parents) and ensure its mode is `0700`.
pub fn ensure_dir_0700(dir: &Path) -> Result<()> {
    if !dir.exists() {
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder.create(dir)?;
    }
    #[cfg(unix)]
    {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Set file permissions to `0600` if the file exists.
pub fn enforce_0600(path: &Path) -> Result<()> {
    #[cfg(unix)]
    if path.exists() {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Atomically write `bytes` to `target` with `0600` permissions using temp file + rename.
pub fn write_atomic_0600(target: &Path, bytes: &[u8]) -> Result<()> {
    let parent = target.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "target has no parent")
    })?;
    ensure_dir_0700(parent)?;

    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("clipd");
    let tmp_path = parent.join(format!(".{file_name}.tmp.{pid}.{seq}"));

    let write_result = (|| -> Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);

        let mut file = opts.open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, target)?;
        enforce_0600(target)?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_result
}
