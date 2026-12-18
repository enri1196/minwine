//! The DPAPI blob `CryptProtectData` returns and `CryptUnprotectData`
//! reads (D959), in the field order of the public descriptions:
//!
//! | field | size |
//! |---|---|
//! | version (1) | 4 |
//! | provider `{df9d8cd0-1501-11d1-8c7a-00c04fc297eb}` | 16 |
//! | master key version (1) | 4 |
//! | master key GUID | 16 |
//! | flags | 4 |
//! | description: its byte length, then UTF-16 with its NUL | 4 + n |
//! | cipher `CALG_AES_256`, its key bits (256) | 4 + 4 |
//! | salt: length (32), bytes | 4 + 32 |
//! | HMAC key: length (0), bytes | 4 |
//! | hash `CALG_SHA_512`, its bits (512) | 4 + 4 |
//! | second HMAC key: length (32), bytes | 4 + 32 |
//! | data: length, AES-256-CBC with PKCS #7 padding | 4 + n |
//! | sign: length (64), HMAC-SHA-512 | 4 + 64 |
//!
//! The key hash is SHA-1 of the 64-byte master key. The session key is
//! HMAC-SHA-512 under the key hash of the salt and then the entropy; the
//! cipher key is its first 32 bytes (CryptDeriveKey: a 64-byte value is no
//! longer than SHA-512's block and at least the key's length), the IV
//! zero. The sign is HMAC-SHA-512 under the key hash of the second HMAC key,
//! the entropy, and the blob from the master key version through the data.

use crate::cursor::{Reader, Writer};
use crate::kdf::{self, AES256_KEY, BLOCK, SHA512_LEN};
use crate::masterkey::{KEY_LEN, MasterKey};
use crate::{CALG_AES_256, CALG_SHA_512, Error, Guid};
use zeroize::Zeroize;

/// The blob's version and its master key reference's version.
pub const VERSION: u32 = 1;
pub const MASTER_KEY_VERSION: u32 = 1;
/// `{df9d8cd0-1501-11d1-8c7a-00c04fc297eb}`, the provider every DPAPI
/// blob names.
pub const PROVIDER: Guid =
    Guid { data1: 0xdf9d_8cd0, data2: 0x1501, data3: 0x11d1, data4: [0x8c, 0x7a, 0x00, 0xc0, 0x4f, 0xc2, 0x97, 0xeb] };
/// The salt's and the second HMAC key's lengths minwine writes.
pub const SALT_LEN: usize = 32;
pub const HMAC_KEY_LEN: usize = 32;
/// The cipher's and the hash's bit lengths.
pub const CIPHER_BITS: u32 = 256;
pub const HASH_BITS: u32 = 512;

/// `CRYPTPROTECT_LOCAL_MACHINE`: the blob is under the machine's master
/// key. It is the one caller flag the blob keeps (D960).
pub const LOCAL_MACHINE: u32 = 0x4;
/// `CRYPTPROTECT_AUDIT`, also kept (inferred, D960).
pub const AUDIT: u32 = 0x10;
/// The caller flags the blob records.
pub const STORED_FLAGS: u32 = LOCAL_MACHINE | AUDIT;

/// A parsed blob: views into its bytes.
#[derive(Clone, Copy, Debug)]
pub struct Blob<'a> {
    pub master_key: Guid,
    pub flags: u32,
    /// UTF-16LE with its NUL, as stored.
    pub description: &'a [u8],
    pub cipher_alg: u32,
    pub cipher_bits: u32,
    pub salt: &'a [u8],
    pub hmac_key: &'a [u8],
    pub hash_alg: u32,
    pub hash_bits: u32,
    pub hmac2_key: &'a [u8],
    pub data: &'a [u8],
    pub sign: &'a [u8],
    /// What the sign covers.
    signed: &'a [u8],
}

impl Blob<'_> {
    /// The description's units, up to its first NUL.
    pub fn description_units(&self) -> impl Iterator<Item = u16> + Clone + '_ {
        self.description.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0)
    }

    pub fn local_machine(&self) -> bool {
        self.flags & LOCAL_MACHINE != 0
    }
}

/// Read a blob. Anything that is not one is [`Error::Malformed`]; bytes
/// after its sign are ignored (inferred, D960).
pub fn parse(b: &[u8]) -> Result<Blob<'_>, Error> {
    let mut r = Reader::new(b);
    if r.u32()? != VERSION || Guid::read(&mut r)? != PROVIDER {
        return Err(Error::Malformed);
    }
    let start = r.pos();
    if r.u32()? != MASTER_KEY_VERSION {
        return Err(Error::Malformed);
    }
    let master_key = Guid::read(&mut r)?;
    let flags = r.u32()?;
    let description = r.sized()?;
    let cipher_alg = r.u32()?;
    let cipher_bits = r.u32()?;
    let salt = r.sized()?;
    let hmac_key = r.sized()?;
    let hash_alg = r.u32()?;
    let hash_bits = r.u32()?;
    let hmac2_key = r.sized()?;
    let data = r.sized()?;
    let end = r.pos();
    let sign = r.sized()?;
    Ok(Blob {
        master_key,
        flags,
        description,
        cipher_alg,
        cipher_bits,
        salt,
        hmac_key,
        hash_alg,
        hash_bits,
        hmac2_key,
        data,
        sign,
        signed: &b[start..end],
    })
}

/// The ciphertext's length for `n` bytes of data: PKCS #7 always adds 1
/// to 16 bytes.
pub fn cipher_len(n: usize) -> usize {
    (n / BLOCK + 1) * BLOCK
}

/// The blob's length for a description of `description_units` units
/// (without its NUL) and `n` bytes of data.
pub fn len(description_units: usize, n: usize) -> usize {
    let desc = 2 * (description_units + 1);
    4 + 16
        + 4
        + 16
        + 4
        + (4 + desc)
        + 8
        + (4 + SALT_LEN)
        + 4
        + 8
        + (4 + HMAC_KEY_LEN)
        + (4 + cipher_len(n))
        + (4 + SHA512_LEN)
}

/// What a blob is sealed with besides the data.
#[derive(Debug)]
pub struct Seal<'a> {
    pub master: &'a MasterKey,
    /// The caller's flags; the blob keeps [`STORED_FLAGS`].
    pub flags: u32,
    /// The description's units without a NUL.
    pub description: &'a [u16],
    pub entropy: &'a [u8],
    /// Random.
    pub salt: [u8; SALT_LEN],
    pub hmac_key: [u8; HMAC_KEY_LEN],
}

fn key_hash(master: &[u8; KEY_LEN]) -> [u8; kdf::SHA1_LEN] {
    kdf::sha1(&[master])
}

fn cipher_key(kh: &[u8; kdf::SHA1_LEN], salt: &[u8], entropy: &[u8]) -> [u8; AES256_KEY] {
    let mut session = kdf::hmac_sha512(kh, &[salt, entropy]);
    let mut key = [0u8; AES256_KEY];
    key.copy_from_slice(&session[..AES256_KEY]);
    session.zeroize();
    key
}

/// Seal `data` into `out`, which holds [`len`] bytes; the blob's length.
pub fn protect(s: &Seal<'_>, data: &[u8], out: &mut [u8]) -> usize {
    let n = len(s.description.len(), data.len());
    let mut w = Writer::new(&mut out[..n]);
    w.u32(VERSION);
    PROVIDER.write(&mut w);
    let start = w.pos();
    w.u32(MASTER_KEY_VERSION);
    s.master.guid.write(&mut w);
    w.u32(s.flags & STORED_FLAGS);
    w.u32(2 * (s.description.len() as u32 + 1));
    for &u in s.description {
        w.u16(u);
    }
    w.u16(0);
    w.u32(CALG_AES_256);
    w.u32(CIPHER_BITS);
    w.sized(&s.salt);
    w.sized(&[]);
    w.u32(CALG_SHA_512);
    w.u32(HASH_BITS);
    w.sized(&s.hmac_key);
    let clen = cipher_len(data.len());
    w.u32(clen as u32);
    let at = w.pos();
    w.put(data);
    let pad = (clen - data.len()) as u8;
    for _ in data.len()..clen {
        w.put(&[pad]);
    }
    let kh = key_hash(&s.master.key);
    let mut key = cipher_key(&kh, &s.salt, s.entropy);
    kdf::cbc_encrypt(&key, &[0; BLOCK], w.written_mut(at, at + clen));
    key.zeroize();
    let end = w.pos();
    let sign = kdf::hmac_sha512(&kh, &[&s.hmac_key, s.entropy, w.written(start, end)]);
    w.sized(&sign);
    n
}

/// Open `blob` with its master key's 64 bytes and the caller's entropy
/// into `out` (at least `blob.data.len()` bytes); the data's length.
pub fn unprotect(blob: &Blob<'_>, master: &[u8; KEY_LEN], entropy: &[u8], out: &mut [u8]) -> Result<usize, Error> {
    if blob.cipher_alg != CALG_AES_256
        || blob.cipher_bits != CIPHER_BITS
        || blob.hash_alg != CALG_SHA_512
        || blob.hash_bits != HASH_BITS
    {
        return Err(Error::Algorithm);
    }
    let kh = key_hash(master);
    let sign = kdf::hmac_sha512(&kh, &[blob.hmac2_key, entropy, blob.signed]);
    if !kdf::same(&sign, blob.sign) {
        return Err(Error::Integrity);
    }
    let n = blob.data.len();
    if n == 0 || !n.is_multiple_of(BLOCK) || out.len() < n {
        return Err(Error::Integrity);
    }
    let plain = &mut out[..n];
    plain.copy_from_slice(blob.data);
    let mut key = cipher_key(&kh, blob.salt, entropy);
    kdf::cbc_decrypt(&key, &[0; BLOCK], plain);
    key.zeroize();
    let pad = usize::from(plain[n - 1]);
    if pad == 0 || pad > BLOCK || plain[n - pad..].iter().any(|&b| usize::from(b) != pad) {
        plain.zeroize();
        return Err(Error::Integrity);
    }
    Ok(n - pad)
}
