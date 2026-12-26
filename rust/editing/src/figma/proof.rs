//! How Fuse and the plugin show each other that they know the connection code without ever sending it.
//! The same steps are in plugins/figma/ui.html; change both together.
//!
//! Both sides pick a random nonce, then prove the code with an HMAC over both nonces. Every proof and key has its own label,
//! so nothing one side sends is an answer the other side accepts. Later messages carry an HMAC over a number that only goes up.
//! A recorded exchange lets somebody test guesses, so a code has 60 random bits and each guess costs 600,000 rounds of PBKDF2.

use crate::win;

pub const CODE_LENGTH: usize = 12;
const ROUNDS: u64 = 600_000;

pub type Key = [u8; 32];

pub struct FigmaProof {
    secret: Key,
}

impl FigmaProof {
    /// Slow on purpose.
    pub fn from_code(code: &str) -> Self {
        Self { secret: win::pbkdf2_sha256(code.as_bytes(), b"fuse figma v1", ROUNDS) }
    }

    pub fn of_fuse(&self, plugin_nonce: &str, fuse_nonce: &str) -> String {
        hex(&self.make(&["fuse proof", plugin_nonce, fuse_nonce]))
    }
    pub fn of_plugin(&self, plugin_nonce: &str, fuse_nonce: &str, window: &str) -> String {
        hex(&self.make(&["plugin proof", plugin_nonce, fuse_nonce, window]))
    }
    pub fn fuse_key(&self, plugin_nonce: &str, fuse_nonce: &str) -> Key {
        self.make(&["fuse key", plugin_nonce, fuse_nonce])
    }
    pub fn plugin_key(&self, plugin_nonce: &str, fuse_nonce: &str) -> Key {
        self.make(&["plugin key", plugin_nonce, fuse_nonce])
    }

    fn make(&self, parts: &[&str]) -> Key {
        win::hmac_sha256(&self.secret, parts.join("\n").as_bytes())
    }

    #[cfg(test)]
    pub fn secret_text(&self) -> String {
        hex(&self.secret)
    }
}

pub fn nonce() -> String {
    hex(&win::random::<32>())
}

pub fn is_nonce(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn seal(key: &Key, kind: &str, number: i64, body: &[u8]) -> String {
    let mut message = format!("{kind}\n{number}\n").into_bytes();
    message.extend_from_slice(body);
    hex(&win::hmac_sha256(key, &message))
}

/// Takes equally long wherever the two differ, so the time says nothing about the right one.
pub fn is_same(expected: &str, given: &str) -> bool {
    let difference = expected.bytes().zip(given.bytes()).fold(0, |all, (a, b)| all | (a ^ b));
    expected.len() == given.len() && std::hint::black_box(difference) == 0
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_whole_texts() {
        assert!(is_same("abc", "abc"));
        assert!(!is_same("abc", "abd") && !is_same("abc", "ab") && !is_same("abc", "abcd") && !is_same("abc", ""));
        assert!(is_nonce(&nonce()) && !is_nonce(&nonce().to_uppercase().replace('1', "A")) && !is_nonce("abc"));
    }

    /// Worked out with Python's hashlib and hmac, so a change here that the plugin does not share is noticed.
    #[test]
    fn the_proofs_are_the_ones_the_plugin_makes() {
        let proof = FigmaProof::from_code("ABCDEFGH2345");
        assert_eq!(proof.secret_text(), "ec7cdf18604c407c2dd3de1039555d710853f786c2b1c155defd80acefda12a2");
        assert_eq!(proof.of_plugin("aa", "bb", "w"), "f0121318c4383f0d2e9c2c5c68d48e91f9f6ba0c4c410529132eecf3f85f4f1a");
        assert_eq!(
            seal(&proof.fuse_key("aa", "bb"), "answer", 7, "Chào".as_bytes()),
            "f4d7eff48994e711ca22887d693b6b14fee69fceaa2d3ef4e6d7d7e7fe626453"
        );
    }
}
