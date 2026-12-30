//! Encrypts, at startup, the files that earlier versions stored in clear.

use crate::{
    crypt::Key,
    room,
    slug::Slug,
    store::{Format, Store, write_atomic},
    users::{self, Token},
};
use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    path::Path,
    time::UNIX_EPOCH,
};

pub fn encrypt(store: &Store, dir: &Path) -> anyhow::Result<()> {
    encrypt_names(dir)?;
    let mut left = 0;
    for path in files(dir)? {
        let Some((slug, ext)) = parse(&path) else { continue };
        let format = match ext.as_str() {
            "md" => Format::Md,
            "org" => Format::Org,
            _ => continue,
        };
        if let Err(e) = encrypt_document(store, dir, &path, &Key::of_slug(&slug), format) {
            tracing::error!("cannot encrypt a document, left in clear: {e:#}");
        }
    }
    for path in files(dir)? {
        match parse(&path) {
            // A write that never completed.
            Some((_, ext)) if ext.ends_with("tmp") => fs::remove_file(path)?,
            Some(_) => left += 1,
            None => {}
        }
    }
    if left > 0 {
        // No link in the logs: it is the key.
        tracing::warn!(
            "{left} files from an earlier version are still in clear in {} (such as .bak copies): \
             move them elsewhere or delete them",
            dir.display()
        );
    }
    Ok(())
}

fn files(dir: &Path) -> io::Result<Vec<std::path::PathBuf>> {
    fs::read_dir(dir)?.map(|e| Ok(e?.path())).collect()
}

/// Splits `<slug>.<ext>`; encrypted files do not have a slug in their name.
fn parse(path: &Path) -> Option<(Slug, String)> {
    let (slug, ext) = path.file_name()?.to_str()?.split_once('.')?;
    Some((Slug::parse(slug)?, ext.to_owned()))
}

/// Removes the clear files last, so that an interruption loses nothing.
fn encrypt_document(
    store: &Store,
    dir: &Path,
    path: &Path,
    key: &Key,
    format: Format,
) -> anyhow::Result<()> {
    let state_path = path.with_extension("yrs");
    if store.load(key)?.is_none() {
        let text = fs::read_to_string(path)?;
        let state = match fs::read(&state_path) {
            Ok(state) => {
                if room::text_of(&state)? != text {
                    // Edited outside the server: the state wins, but keep the edit.
                    let mut copy = path.as_os_str().to_owned();
                    copy.push(format!(".{}.bak", UNIX_EPOCH.elapsed()?.as_secs()));
                    write_atomic(Path::new(&copy), text.as_bytes())?;
                }
                state
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => room::state_of(&text),
            Err(e) => return Err(e.into()),
        };
        store.save(key, format, &state)?;
    }
    File::open(dir)?.sync_all()?;
    remove(&state_path)?;
    Ok(remove(path)?)
}

fn encrypt_names(dir: &Path) -> anyhow::Result<()> {
    let clear = dir.join("users.json");
    let sealed = dir.join(users::FILE);
    remove(&dir.join("users.json.tmp"))?;
    if !clear.exists() {
        return Ok(());
    }
    if !sealed.exists() {
        let names: HashMap<String, String> = serde_json::from_slice(&fs::read(&clear)?)?;
        let names = names
            .iter()
            .filter_map(|(token, name)| Some((Key::of_token(&Token::parse(token)?), name)))
            .map(|(key, name)| Ok((key.seal(name.as_bytes())?, key.id)).map(|(name, id)| (id, name)))
            .collect::<io::Result<HashMap<_, _>>>()?;
        write_atomic(&sealed, &serde_json::to_vec(&names)?)?;
        File::open(dir)?.sync_all()?;
    }
    Ok(remove(&clear)?)
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::users::Users;

    #[test]
    fn clear_files_are_encrypted_without_loss() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let [plain, synced, edited, corrupt] = std::array::from_fn(|_| Slug::random());
        let write = |name: String, bytes: &[u8]| fs::write(dir.join(name), bytes).unwrap();
        let state = room::state_of("synced 🎉");
        write(format!("{plain}.org"), b"plain");
        write(format!("{synced}.md"), "synced 🎉".as_bytes());
        write(format!("{synced}.yrs"), &state);
        write(format!("{synced}.md.tmp"), b"sync");
        write(format!("{edited}.md"), b"edited outside");
        write(format!("{edited}.yrs"), &state);
        write(format!("{corrupt}.md"), b"corrupt");
        write(format!("{corrupt}.yrs"), b"\xff\xff");
        let token = Token::random();
        write("users.json".into(), format!(r#"{{"{}":"Zoé"}}"#, token.as_str()).as_bytes());

        let store = Store::open(dir).unwrap();
        let load = |slug: &Slug| store.load(&Key::of_slug(slug)).unwrap();
        let (format, imported) = load(&plain).unwrap();
        assert_eq!((format, room::text_of(&imported).unwrap()), (Format::Org, "plain".into()));
        // The same state, byte for byte: offline clients can still merge.
        assert_eq!(load(&synced), Some((Format::Md, state.clone())));
        assert_eq!(load(&edited), Some((Format::Md, state)));
        assert!(load(&corrupt).is_none());
        assert_eq!(Users::open(dir).unwrap().get(&token).name, "Zoé");

        // Only what could not be converted safely remains in clear.
        let mut left: Vec<_> = files(dir).unwrap().iter().filter_map(|p| parse(p)).collect();
        left.sort_by_key(|(_, ext)| ext.clone());
        assert_eq!(left.len(), 3, "{left:?}");
        assert_eq!(left[0], (corrupt.clone(), "md".into()));
        assert!(left[1].0 == edited && left[1].1.ends_with(".bak"));
        assert_eq!(left[2], (corrupt, "yrs".into()));
        assert!(!dir.join("users.json").exists());
        let size: u64 = files(dir).unwrap().iter().map(|p| p.metadata().unwrap().len()).sum();
        assert_eq!(store.used(), size);
    }
}
