//! Anonymous identities. A user is just a random token; the default name and
//! color derive from it, so only custom names need to be stored, encrypted with
//! a key derived from the token.

use crate::{crypt::Key, store::write_atomic};
use rand::RngExt;
use serde::Serialize;
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::RwLock,
};

const ANIMALS: [&str; 32] = [
    "Fox", "Wolf", "Owl", "Beaver", "Lynx", "Bear", "Panda", "Koala", "Tiger", "Lion", "Falcon",
    "Dolphin", "Badger", "Deer", "Chamois", "Raven", "Hedgehog", "Rabbit", "Lizard", "Penguin",
    "Walrus", "Narwhal", "Seal", "Pelican", "Raccoon", "Shark", "Boar", "Toucan", "Squirrel",
    "Bison", "Cat", "Chameleon",
];
const ADJECTIVES: [&str; 32] = [
    "Blue", "Red", "Green", "Golden", "Silver", "Violet", "Swift", "Calm", "Joyful", "Curious",
    "Clever", "Discreet", "Valiant", "Dreamy", "Agile", "Wise", "Bold", "Peaceful", "Pensive",
    "Lunar", "Solar", "Boreal", "Polar", "Wild", "Hungry", "Chatty", "Playful", "Loyal", "Quiet",
    "Fearless", "Mysterious", "Elegant",
];
const COLORS: [&str; 8] = [
    "#c2410c", "#a16207", "#15803d", "#0f766e", "#0369a1", "#4338ca", "#7e22ce", "#be185d",
];
pub const FILE: &str = "names.json";
const MAX_NAME_CHARS: usize = 40;
/// Bounds the names file since anyone can pick a name.
const MAX_CUSTOM_NAMES: usize = 100_000;

/// 128-bit random token, in hexadecimal.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Token(String);

impl Token {
    pub fn random() -> Self {
        Token(format!("{:032x}", rand::rng().random::<u128>()))
    }

    pub fn parse(s: &str) -> Option<Self> {
        let valid = s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        valid.then(|| Token(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn byte(&self, i: usize) -> usize {
        usize::from_str_radix(&self.0[i * 2..i * 2 + 2], 16).unwrap_or(0)
    }
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct User {
    #[schema(example = "Blue Fox")]
    pub name: String,
    #[schema(example = "#0369a1")]
    pub color: String,
}

#[derive(Debug)]
pub enum RenameError {
    Invalid,
    Full,
    Io(io::Error),
}

pub struct Users {
    path: PathBuf,
    /// Encrypted names, by key id.
    names: RwLock<HashMap<String, Vec<u8>>>,
    save: tokio::sync::Mutex<()>,
}

impl Users {
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        let path = dir.join(FILE);
        let names = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Users { path, names: RwLock::new(names), save: Default::default() })
    }

    pub fn get(&self, token: &Token) -> User {
        let key = Key::of_token(token);
        let sealed = self.names.read().unwrap().get(&key.id).cloned();
        let custom = sealed.and_then(|s| String::from_utf8(key.open(&s).ok()?).ok());
        User {
            name: custom.unwrap_or_else(|| {
                format!("{} {}", ADJECTIVES[token.byte(1) % 32], ANIMALS[token.byte(0) % 32])
            }),
            color: COLORS[token.byte(2) % 8].to_owned(),
        }
    }

    pub async fn rename(&self, token: &Token, name: &str) -> Result<User, RenameError> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_NAME_CHARS
            || name.chars().any(char::is_control)
        {
            return Err(RenameError::Invalid);
        }
        let key = Key::of_token(token);
        let sealed = key.seal(name.as_bytes()).map_err(RenameError::Io)?;
        let _saving = self.save.lock().await;
        let mut names = self.names.read().unwrap().clone();
        names.insert(key.id, sealed);
        if names.len() > MAX_CUSTOM_NAMES {
            return Err(RenameError::Full);
        }
        let json = serde_json::to_vec(&names).map_err(|e| RenameError::Io(e.into()))?;
        write_atomic(&self.path, &json).map_err(RenameError::Io)?;
        *self.names.write().unwrap() = names;
        Ok(self.get(token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn names_are_stable_and_renames_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let token = Token::random();
        let users = Users::open(dir.path()).unwrap();
        assert_eq!(users.get(&token).name, users.get(&token).name);
        assert!(matches!(users.rename(&token, "  \n ").await, Err(RenameError::Invalid)));
        assert!(matches!(users.rename(&token, &"x".repeat(41)).await, Err(RenameError::Invalid)));
        users.rename(&token, " Zoé ").await.unwrap();
        assert_eq!(Users::open(dir.path()).unwrap().get(&token).name, "Zoé");
        let file = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!file.contains(token.as_str()) && !file.contains("Zo"));
    }
}
