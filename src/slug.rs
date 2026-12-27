use rand::RngExt;
use std::fmt;

/// Document identifier: three groups of four lowercase alphanumerics
/// (`abc1-def2-ghi3`). Knowing it grants access, so it is also the secret.
///
/// A `Slug` is always well formed, which makes it safe to use in file names.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Slug(String);

const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";

impl Slug {
    pub fn random() -> Self {
        // `rand::rng()` is a CSPRNG seeded by the OS.
        let mut rng = rand::rng();
        let mut s = String::with_capacity(14);
        for i in 0..12 {
            if i > 0 && i % 4 == 0 {
                s.push('-');
            }
            s.push(ALPHABET[rng.random_range(0..ALPHABET.len())] as char);
        }
        Slug(s)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let valid = s.len() == 14
            && s.bytes().enumerate().all(|(i, b)| match i {
                4 | 9 => b == b'-',
                _ => ALPHABET.contains(&b),
            });
        valid.then(|| Slug(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Slug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_slugs_are_valid() {
        for _ in 0..1000 {
            let slug = Slug::random();
            assert_eq!(Slug::parse(slug.as_str()), Some(slug));
        }
    }

    #[test]
    fn rejects_malformed() {
        for s in [
            "", "abc1-def2-ghi", "ABC1-def2-ghi3", "abc1def2-ghi34", "../1-def2-ghi3",
            "abc1-def2-ghi3x", "ébc-def2-ghi3",
        ] {
            assert!(Slug::parse(s).is_none(), "{s}");
        }
    }
}
