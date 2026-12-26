use std::io;

use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Security::Cryptography::{
    BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData,
};

/// SHA-256 as Windows computes it.
pub struct Sha256(BCRYPT_HASH_HANDLE);

impl Sha256 {
    pub fn new() -> io::Result<Self> {
        let mut hash = BCRYPT_HASH_HANDLE::default();
        // SAFETY: `hash` is valid for writes; Windows allocates the hash object itself.
        checked(unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, None, None, 0) })?;
        Ok(Self(hash))
    }

    pub fn add(&mut self, bytes: &[u8]) -> io::Result<()> {
        // SAFETY: the handle is open for as long as `self` lives; the slice carries its length.
        checked(unsafe { BCryptHashData(self.0, bytes, 0) })
    }

    /// Lowercase hexadecimal.
    pub fn finish(self) -> io::Result<String> {
        let mut hash = [0u8; 32];
        // SAFETY: as in `add`.
        checked(unsafe { BCryptFinishHash(self.0, &mut hash, 0) })?;
        Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: ours, and not used again.
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

fn checked(status: NTSTATUS) -> io::Result<()> {
    status.ok().map_err(|e| io::Error::other(e.message()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_text_has_the_known_hash() {
        let mut hash = Sha256::new().unwrap();
        hash.add(b"a").unwrap();
        hash.add(b"bc").unwrap();
        assert_eq!(hash.finish().unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
