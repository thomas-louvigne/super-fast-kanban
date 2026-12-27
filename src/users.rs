//! Anonymous identities. A user is just a random token; the default name and
//! color derive from it, so only custom names need to be stored.

use crate::store::write_atomic;
use rand::RngExt;
use serde::Serialize;
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::RwLock,
};

const ANIMALS: [&str; 32] = [
    "Renard", "Loup", "Hibou", "Castor", "Lynx", "Ours", "Panda", "Koala", "Tigre", "Lion",
    "Faucon", "Dauphin", "Blaireau", "Cerf", "Chamois", "Corbeau", "Hérisson", "Lapin", "Lézard",
    "Manchot", "Morse", "Narval", "Phoque", "Pélican", "Raton", "Requin", "Sanglier", "Toucan",
    "Écureuil", "Bison", "Chat", "Caméléon",
];
const ADJECTIVES: [&str; 32] = [
    "Bleu", "Rouge", "Vert", "Doré", "Argenté", "Violet", "Rapide", "Calme", "Joyeux", "Curieux",
    "Malin", "Discret", "Vaillant", "Rêveur", "Agile", "Sage", "Hardi", "Paisible", "Pensif",
    "Lunaire", "Solaire", "Boréal", "Polaire", "Sauvage", "Gourmand", "Bavard", "Espiègle",
    "Loyal", "Tranquille", "Intrépide", "Mystérieux", "Élégant",
];
const COLORS: [&str; 8] = [
    "#c2410c", "#a16207", "#15803d", "#0f766e", "#0369a1", "#4338ca", "#7e22ce", "#be185d",
];
const MAX_NAME_CHARS: usize = 40;
/// Bounds `users.json` since anyone can pick a name.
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
    #[schema(example = "Renard Bleu")]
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
    names: RwLock<HashMap<String, String>>,
    save: tokio::sync::Mutex<()>,
}

impl Users {
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        let path = dir.join("users.json");
        let names = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Users { path, names: RwLock::new(names), save: Default::default() })
    }

    pub fn get(&self, token: &Token) -> User {
        let custom = self.names.read().unwrap().get(token.as_str()).cloned();
        User {
            name: custom.unwrap_or_else(|| {
                format!("{} {}", ANIMALS[token.byte(0) % 32], ADJECTIVES[token.byte(1) % 32])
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
        let _saving = self.save.lock().await;
        let mut names = self.names.read().unwrap().clone();
        names.insert(token.as_str().to_owned(), name.to_owned());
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
    }
}
