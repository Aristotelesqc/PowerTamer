//! Streaming SHA-256 for update archives and their files (ADR 0009 §3).
//!
//! On Windows it is BCrypt (`Win32_Security_Cryptography`), as ADR 0009 §3 asks. PowerTamer only
//! ships for Windows; the portable version below exists so the staging tests also run on the
//! Linux hosts that agents develop on, and both pass the same test vectors.

/// A SHA-256 digest as the manifest writes it: 64 lowercase hex characters.
pub(crate) fn to_hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(windows)]
pub(crate) use bcrypt::Sha256;
#[cfg(not(windows))]
pub(crate) use portable::Sha256;

#[cfg(windows)]
mod bcrypt {
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash,
        BCryptFinishHash, BCryptHashData,
    };

    /// A BCrypt SHA-256 hash object, destroyed when dropped.
    pub(crate) struct Sha256(BCRYPT_HASH_HANDLE);

    impl Sha256 {
        /// Opens a hash on the built-in SHA-256 provider. Fails only if BCrypt is unusable.
        pub(crate) fn new() -> std::io::Result<Self> {
            let mut handle: BCRYPT_HASH_HANDLE = null_mut();
            // SAFETY: the pseudo-handle needs no provider; BCrypt allocates the hash object when
            // the buffer is null, and there is no secret.
            let status = unsafe {
                BCryptCreateHash(
                    BCRYPT_SHA256_ALG_HANDLE,
                    &mut handle,
                    null_mut(),
                    0,
                    null(),
                    0,
                    0,
                )
            };
            if status < 0 || handle.is_null() {
                return Err(std::io::Error::other(format!(
                    "BCryptCreateHash failed: {status:#x}"
                )));
            }
            Ok(Self(handle))
        }

        pub(crate) fn update(&mut self, mut data: &[u8]) {
            while !data.is_empty() {
                let len = data.len().min(u32::MAX as usize);
                // SAFETY: the hash is live and `data[..len]` is readable.
                let status = unsafe { BCryptHashData(self.0, data.as_ptr(), len as u32, 0) };
                // Hashing in-memory bytes on a live SHA-256 object has no failure mode.
                assert!(status >= 0, "BCryptHashData failed: {status:#x}");
                data = &data[len..];
            }
        }

        pub(crate) fn finish(self) -> [u8; 32] {
            let mut digest = [0u8; 32];
            // SAFETY: the hash is live and `digest` is exactly the SHA-256 output size.
            let status = unsafe { BCryptFinishHash(self.0, digest.as_mut_ptr(), 32, 0) };
            assert!(status >= 0, "BCryptFinishHash failed: {status:#x}");
            digest
        }
    }

    impl Drop for Sha256 {
        fn drop(&mut self) {
            // SAFETY: the hash handle is live and destroyed exactly once.
            unsafe { BCryptDestroyHash(self.0) };
        }
    }
}

#[cfg(not(windows))]
mod portable {
    /// FIPS 180-4 SHA-256, for tests on non-Windows hosts only.
    pub(crate) struct Sha256 {
        state: [u32; 8],
        block: Vec<u8>,
        length: u64,
    }

    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    impl Sha256 {
        pub(crate) fn new() -> std::io::Result<Self> {
            Ok(Self {
                state: [
                    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                    0x1f83d9ab, 0x5be0cd19,
                ],
                block: Vec::with_capacity(64),
                length: 0,
            })
        }

        pub(crate) fn update(&mut self, data: &[u8]) {
            self.length = self.length.wrapping_add(data.len() as u64);
            for &byte in data {
                self.block.push(byte);
                if self.block.len() == 64 {
                    let block = std::mem::take(&mut self.block);
                    self.compress(&block);
                    self.block = block;
                    self.block.clear();
                }
            }
        }

        pub(crate) fn finish(mut self) -> [u8; 32] {
            let bits = self.length.wrapping_mul(8);
            let mut tail = vec![0x80u8];
            while (self.block.len() + tail.len()) % 64 != 56 {
                tail.push(0);
            }
            tail.extend_from_slice(&bits.to_be_bytes());
            let length = self.length;
            self.update(&tail);
            self.length = length;
            let mut digest = [0u8; 32];
            for (chunk, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
                *chunk = word.to_be_bytes();
            }
            digest
        }

        fn compress(&mut self, block: &[u8]) {
            let mut w = [0u32; 64];
            for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
                w[i] = u32::from_be_bytes(*chunk);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ (!e & g);
                let t1 = h
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                h = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            for (state, value) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
                *state = state.wrapping_add(value);
            }
        }
    }
}

/// The digest of `data` in one call.
#[cfg(test)]
pub(crate) fn digest(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new().unwrap();
    hasher.update(data);
    hasher.finish()
}

/// Streams `path` through SHA-256 and returns `(size_bytes, lowercase_hex_sha256)`.
pub(crate) fn file_size_and_sha256(path: &std::path::Path) -> std::io::Result<(u64, String)> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new()?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        hasher.update(&buf[..read]);
    }
    Ok((total, to_hex(&hasher.finish())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_fips_180_test_vectors() {
        assert_eq!(
            to_hex(&digest(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_hex(&digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            to_hex(&digest(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn chunked_input_gives_the_same_digest() {
        let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let mut hasher = Sha256::new().unwrap();
        for chunk in data.chunks(97) {
            hasher.update(chunk);
        }
        assert_eq!(hasher.finish(), digest(&data));
        assert_eq!(
            to_hex(&digest(&vec![b'a'; 1_000_000])),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }
}
