//! On-disk storage: `<slug>.md` or `<slug>.org` holds the readable text and
//! `<slug>.yrs` the collaborative state needed to merge offline edits.

use crate::slug::Slug;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Md,
    Org,
}

impl Format {
    fn ext(self) -> &'static str {
        match self {
            Format::Md => "md",
            Format::Org => "org",
        }
    }
}

pub struct Stored {
    pub format: Format,
    pub text: String,
    /// Absent when only the text file exists.
    pub state: Option<Vec<u8>>,
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        Ok(Store { dir: dir.to_owned() })
    }

    fn path(&self, slug: &Slug, ext: &str) -> PathBuf {
        self.dir.join(format!("{slug}.{ext}"))
    }

    fn format_of(&self, slug: &Slug) -> Option<Format> {
        [Format::Md, Format::Org]
            .into_iter()
            .find(|f| self.path(slug, f.ext()).exists())
    }

    /// Creates a document under a fresh slug.
    pub fn create(&self, format: Format, text: &str) -> io::Result<Slug> {
        loop {
            let slug = Slug::random();
            if self.format_of(&slug).is_some() {
                continue;
            }
            let path = self.path(&slug, format.ext());
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                other => other?,
            };
            if let Err(e) = file.write_all(text.as_bytes()).and_then(|_| file.sync_all()) {
                let _ = fs::remove_file(&path);
                return Err(e);
            }
            return Ok(slug);
        }
    }

    pub fn load(&self, slug: &Slug) -> io::Result<Option<Stored>> {
        let Some(format) = self.format_of(slug) else {
            return Ok(None);
        };
        let text = fs::read_to_string(self.path(slug, format.ext()))?;
        let state = match fs::read(self.path(slug, "yrs")) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Some(Stored { format, text, state }))
    }

    /// Writes the state first: it is the reference, the text derives from it.
    pub fn save(&self, slug: &Slug, format: Format, state: &[u8], text: &str) -> io::Result<()> {
        write_atomic(&self.path(slug, "yrs"), state)?;
        write_atomic(&self.path(slug, format.ext()), text.as_bytes())
    }

    /// Keeps a copy of a text file that no longer matches the saved state.
    pub fn backup(&self, slug: &Slug, format: Format) -> io::Result<PathBuf> {
        let secs = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let to = self.path(slug, &format!("{}.{secs}.bak", format.ext()));
        fs::copy(self.path(slug, format.ext()), &to)?;
        Ok(to)
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}
