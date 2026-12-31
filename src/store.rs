//! On-disk storage: `<id>.enc` holds the format and the collaborative state of a
//! document, encrypted with a key derived from its link (see `crypt`).

use crate::{crypt::Key, legacy};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions, Permissions},
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Unused documents are deleted after 6 months, unless they ask for less.
const RETENTION: Duration = DAY.saturating_mul(183);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Md,
    Org,
}

pub struct Store {
    dir: PathBuf,
    /// Bytes in the directory, kept up to date on each write.
    used: AtomicU64,
}

impl Store {
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        fs::create_dir_all(dir)?;
        // Encrypted or not, other local accounts have no business here.
        let mode = fs::metadata(dir)?.permissions().mode();
        if mode & 0o077 != 0
            && let Err(e) = fs::set_permissions(dir, Permissions::from_mode(mode & !0o077))
        {
            tracing::warn!("other accounts may read {}: {e}", dir.display());
        }
        let store = Store { dir: dir.to_owned(), used: 0.into() };
        legacy::encrypt(&store, dir)?;
        let mut used = 0;
        for entry in fs::read_dir(dir)? {
            used += entry?.metadata()?.len();
        }
        store.used.store(used, Ordering::Relaxed);
        Ok(store)
    }

    pub fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }

    fn path(&self, key: &Key) -> PathBuf {
        self.dir.join(format!("{}.enc", key.id))
    }

    /// Fails if the document already exists.
    pub fn create(&self, key: &Key, format: Format, state: &[u8]) -> io::Result<()> {
        let (path, bytes) = (self.path(key), seal(key, format, state)?);
        let mut file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        self.used.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    pub fn load(&self, key: &Key) -> io::Result<Option<(Format, Vec<u8>)>> {
        let sealed = match fs::read(self.path(key)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let mut state = key.open(&sealed)?;
        let format = match state.pop() {
            Some(b'm') => Format::Md,
            Some(b'o') => Format::Org,
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown format")),
        };
        Ok(Some((format, state)))
    }

    pub fn save(&self, key: &Key, format: Format, state: &[u8]) -> io::Result<()> {
        let (path, bytes) = (self.path(key), seal(key, format, state)?);
        let old = fs::metadata(&path).map_or(0, |m| m.len());
        write_atomic(&path, &bytes)?;
        self.used.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        self.used.fetch_sub(old, Ordering::Relaxed);
        Ok(())
    }

    /// Records that a document is in use. The server cannot read the settings of a
    /// closed document, so a shorter retention is an older modification date.
    pub fn touch(&self, key: &Key, months: Option<&str>) -> io::Result<()> {
        let kept = match months {
            Some("1") => DAY * 31,
            Some("3") => DAY * 92,
            _ => RETENTION,
        };
        let file = OpenOptions::new().write(true).open(self.path(key))?;
        file.set_modified(SystemTime::now() - (RETENTION - kept))
    }

    /// Deletes the documents unused for too long. Live ones must be touched first.
    pub fn delete_unused(&self) -> io::Result<usize> {
        let mut deleted = 0;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            if entry.path().extension().is_none_or(|ext| ext != "enc") {
                continue;
            }
            let meta = entry.metadata()?;
            // A date in the future is an error, not an age.
            if meta.modified()?.elapsed().is_ok_and(|age| age > RETENTION) {
                fs::remove_file(entry.path())?;
                self.used.fetch_sub(meta.len(), Ordering::Relaxed);
                deleted += 1;
            }
        }
        Ok(deleted)
    }
}

/// The last byte is the format.
fn seal(key: &Key, format: Format, state: &[u8]) -> io::Result<Vec<u8>> {
    let format = match format {
        Format::Md => b'm',
        Format::Org => b'o',
    };
    key.seal(&[state, &[format]].concat())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}
