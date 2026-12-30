//! Encryption at rest. Each secret (a document link, an identity token) yields
//! both the name its data is stored under and the key encrypting it. The secret
//! itself is never written, so the disk alone reveals nothing.

use crate::{slug::Slug, users::Token};
use argon2::{Algorithm, Argon2, Params, Version};
use blake2::{Blake2b512, Digest};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::Aead};
use rand::RngExt;
use std::io;

const NONCE: usize = 24;

#[derive(Clone)]
pub struct Key {
    /// Names the data without revealing the secret, in hexadecimal.
    pub id: String,
    cipher: XChaCha20Poly1305,
}

impl Key {
    /// Slow (tens of milliseconds) and memory hungry on purpose: a link has only
    /// 62 random bits, too few to resist fast guessing against a stolen disk.
    pub fn of_slug(slug: &Slug) -> Self {
        // Changing any of these makes the existing documents unreachable. The
        // salt has to be fixed: the link is all we have to find the file.
        let params = Params::new(19 * 1024, 2, 1, Some(48)).expect("valid parameters");
        let mut out = [0; 48];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(slug.as_str().as_bytes(), b"super-fast-kanban/document", &mut out)
            .expect("valid lengths");
        Self::new(&out)
    }

    /// Fast: tokens have 128 random bits.
    pub fn of_token(token: &Token) -> Self {
        let out = Blake2b512::new()
            .chain_update(b"super-fast-kanban/user")
            .chain_update(token.as_str())
            .finalize();
        Self::new(&out[..48])
    }

    fn new(bytes: &[u8]) -> Self {
        let (id, key) = bytes.split_at(16);
        Key {
            id: id.iter().map(|b| format!("{b:02x}")).collect(),
            cipher: XChaCha20Poly1305::new_from_slice(key).expect("32 bytes"),
        }
    }

    pub fn seal(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
        let nonce: [u8; NONCE] = rand::rng().random();
        let sealed = self.cipher.encrypt(&XNonce::from(nonce), plain).map_err(io::Error::other)?;
        Ok([&nonce[..], &sealed].concat())
    }

    /// Fails if the data was altered.
    pub fn open(&self, sealed: &[u8]) -> io::Result<Vec<u8>> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "cannot decrypt");
        let (nonce, sealed) = sealed.split_first_chunk::<NONCE>().ok_or_else(invalid)?;
        self.cipher.decrypt(&XNonce::from(*nonce), sealed).map_err(|_| invalid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_detects_tampering() {
        let key = Key::of_slug(&Slug::parse("abc1-def2-ghi3").unwrap());
        // Pinned: another value would mean that existing files are lost.
        assert_eq!(key.id, "e7af26a9178d05f58f78f920257c109c");
        assert_eq!(Key::of_token(&Token::parse(&"a".repeat(32)).unwrap()).id, "ba40683eb70429e4da602e6921f7b363");
        let mut sealed = key.seal(b"secret").unwrap();
        assert_ne!(sealed, key.seal(b"secret").unwrap());
        assert_eq!(key.open(&sealed).unwrap(), b"secret");
        assert!(Key::of_slug(&Slug::random()).open(&sealed).is_err());
        *sealed.last_mut().unwrap() ^= 1;
        assert!(key.open(&sealed).is_err());
        assert!(key.open(b"short").is_err());
    }
}
