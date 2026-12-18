//! The master key file, `Microsoft\Protect\<SID>\<GUID>` (D959), in the
//! layout of the public descriptions:
//!
//! | field | size |
//! |---|---|
//! | version (2) | 4 |
//! | two reserved `DWORD`s (0) | 8 |
//! | the GUID's lowercase text, UTF-16 | 72 |
//! | two `DWORD`s (0) | 8 |
//! | flags | 4 |
//! | the lengths of the master key, backup key, CREDHIST and domain key parts | 4 × 8 |
//! | the parts, in that order | |
//!
//! A key record (the master key part, and the backup key part) is its
//! version (2), a 16-byte salt, the PBKDF2 round count, `CALG_SHA_512`,
//! `CALG_AES_256`, then 144 encrypted bytes: a 16-byte HMAC salt, the
//! 64-byte HMAC and the 64-byte key. The wrapping key and IV are the 48
//! bytes [`pbkdf2_dpapi`](crate::kdf::pbkdf2_dpapi) derives from the
//! pre-key and the salt; the HMAC is HMAC-SHA-512 under (HMAC-SHA-512 under
//! the pre-key of the HMAC salt) of the key.
//!
//! A user's pre-key is HMAC-SHA-1 under the SHA-1 of the UTF-16 password
//! of the SID's UTF-16 text with its NUL (a local account, flag
//! [`FLAG_SHA1`]); minwine's accounts have no password, so the hash is
//! SHA-1 of nothing (inferred, D959). The machine's pre-key is the
//! machine half of the `DPAPI_SYSTEM` secret. The local backup record is
//! minwine's reading of the public descriptions: the same key wrapped
//! under SHA-1 of the SID's text with its NUL and the secret's user half
//! (inferred, D959).

use crate::cursor::{Reader, Writer};
use crate::kdf::{self, AES256_KEY, BLOCK, SHA1_LEN, SHA512_LEN};
use crate::text::{GUID_TEXT_UNITS, Guid};
use crate::{CALG_AES_256, CALG_SHA_512, Error};
use zeroize::Zeroize;

/// A master key's length.
pub const KEY_LEN: usize = 64;
pub const FILE_VERSION: u32 = 2;
pub const RECORD_VERSION: u32 = 2;
/// The PBKDF2 rounds minwine writes: what the public descriptions give
/// for a current Windows local account (inferred, D959).
pub const ROUNDS: u32 = 8000;
/// The rounds a record may ask for when read; more is refused.
pub const MAX_ROUNDS: u32 = 1 << 20;
const SALT: usize = 16;
const HMAC_SALT: usize = 16;
const ENCRYPTED: usize = HMAC_SALT + SHA512_LEN + KEY_LEN;
/// A key record's length.
pub const RECORD_LEN: usize = 4 + SALT + 4 + 4 + 4 + ENCRYPTED;
/// The header's length.
pub const HEADER_LEN: usize = 4 + 8 + 2 * GUID_TEXT_UNITS + 8 + 4 + 4 * 8;
/// The flags' bit for a pre-key from SHA-1 of the password (a local
/// account), not the NT hash.
pub const FLAG_SHA1: u32 = 0x4;
/// The flags' bit for a backup key under the `DPAPI_SYSTEM` secret.
pub const FLAG_SYSTEM_BACKUP: u32 = 0x1;
/// A user's file: both bits (inferred, D959).
pub const USER_FLAGS: u32 = FLAG_SHA1 | FLAG_SYSTEM_BACKUP;
/// The machine's file: no password, no backup (inferred, D959).
pub const MACHINE_FLAGS: u32 = 0;
/// The `DPAPI_SYSTEM` secret: a version `DWORD` (1), the machine half and
/// the user half.
pub const SYSTEM_SECRET_LEN: usize = 4 + 2 * SHA1_LEN;
pub const SYSTEM_SECRET_VERSION: u32 = 1;
/// The machine account's SID, whose folder holds the machine's keys.
pub const SYSTEM_SID: &str = "S-1-5-18";

/// A master key: its GUID and its 64 bytes, wiped when dropped.
#[derive(Clone)]
pub struct MasterKey {
    pub guid: Guid,
    pub key: [u8; KEY_LEN],
}

impl core::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MasterKey").field("guid", &self.guid).finish_non_exhaustive()
    }
}

impl Drop for MasterKey {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// The two halves of `DPAPI_SYSTEM`.
#[derive(Clone)]
pub struct SystemSecret {
    pub machine: [u8; SHA1_LEN],
    pub user: [u8; SHA1_LEN],
}

impl core::fmt::Debug for SystemSecret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SystemSecret { .. }")
    }
}

impl Drop for SystemSecret {
    fn drop(&mut self) {
        self.machine.zeroize();
        self.user.zeroize();
    }
}

impl SystemSecret {
    /// Its stored form: version 1, the machine half, the user half.
    pub fn to_bytes(&self) -> [u8; SYSTEM_SECRET_LEN] {
        let mut b = [0u8; SYSTEM_SECRET_LEN];
        let mut w = Writer::new(&mut b);
        w.u32(SYSTEM_SECRET_VERSION);
        w.put(&self.machine);
        w.put(&self.user);
        b
    }

    pub fn parse(b: &[u8]) -> Result<SystemSecret, Error> {
        let mut r = Reader::new(b);
        if b.len() != SYSTEM_SECRET_LEN || r.u32()? != SYSTEM_SECRET_VERSION {
            return Err(Error::Malformed);
        }
        Ok(SystemSecret { machine: r.array()?, user: r.array()? })
    }
}

/// The UTF-16LE bytes of `text` and a NUL, fed to `f` a unit at a time.
fn with_nul(text: &[u16], mut f: impl FnMut(&[u8])) {
    for &u in text {
        f(&u.to_le_bytes());
    }
    f(&[0, 0]);
}

/// SHA-1 of an empty UTF-16 password: the hash of a local account
/// without one (inferred, D959).
pub fn empty_password_hash() -> [u8; SHA1_LEN] {
    kdf::sha1(&[])
}

/// A user's pre-key: HMAC-SHA-1 under the password's hash of the SID's
/// text with its NUL.
pub fn user_prekey(sid_text: &[u16], password_hash: &[u8; SHA1_LEN]) -> [u8; SHA1_LEN] {
    use digest::{KeyInit, Mac};
    let mut m = <hmac::Hmac<sha1::Sha1> as KeyInit>::new_from_slice(password_hash).expect("any key length");
    with_nul(sid_text, |b| Mac::update(&mut m, b));
    let mut out = [0u8; SHA1_LEN];
    out.copy_from_slice(&m.finalize().into_bytes());
    out
}

/// The pre-key of a user's local backup record: SHA-1 of the SID's text
/// with its NUL, then the secret's user half (inferred, D959).
pub fn backup_prekey(sid_text: &[u16], secret: &SystemSecret) -> [u8; SHA1_LEN] {
    use digest::Digest;
    let mut h = sha1::Sha1::new();
    with_nul(sid_text, |b| Digest::update(&mut h, b));
    Digest::update(&mut h, secret.user);
    let mut out = [0u8; SHA1_LEN];
    out.copy_from_slice(&h.finalize());
    out
}

/// The wrapping key and IV of a record.
fn wrapping(prekey: &[u8], salt: &[u8], rounds: u32) -> ([u8; AES256_KEY], [u8; BLOCK]) {
    let mut derived = [0u8; AES256_KEY + BLOCK];
    kdf::pbkdf2_dpapi(prekey, salt, rounds, &mut derived);
    let mut key = [0u8; AES256_KEY];
    let mut iv = [0u8; BLOCK];
    key.copy_from_slice(&derived[..AES256_KEY]);
    iv.copy_from_slice(&derived[AES256_KEY..]);
    derived.zeroize();
    (key, iv)
}

fn key_hmac(prekey: &[u8], hmac_salt: &[u8], key: &[u8]) -> [u8; SHA512_LEN] {
    let mut first = kdf::hmac_sha512(prekey, &[hmac_salt]);
    let h = kdf::hmac_sha512(&first, &[key]);
    first.zeroize();
    h
}

/// Wrap `key` under `prekey` into a record; `salt` and `hmac_salt` random.
pub fn wrap(
    key: &[u8; KEY_LEN],
    prekey: &[u8],
    salt: &[u8; SALT],
    hmac_salt: &[u8; HMAC_SALT],
    rounds: u32,
) -> [u8; RECORD_LEN] {
    let mut out = [0u8; RECORD_LEN];
    let mut w = Writer::new(&mut out);
    w.u32(RECORD_VERSION);
    w.put(salt);
    w.u32(rounds);
    w.u32(CALG_SHA_512);
    w.u32(CALG_AES_256);
    let at = w.pos();
    w.put(hmac_salt);
    w.put(&key_hmac(prekey, hmac_salt, key));
    w.put(key);
    let (mut k, iv) = wrapping(prekey, salt, rounds);
    kdf::cbc_encrypt(&k, &iv, w.written_mut(at, at + ENCRYPTED));
    k.zeroize();
    out
}

/// Unwrap a record under `prekey`: [`Error::Key`] when its HMAC does not
/// check.
pub fn unwrap(record: &[u8], prekey: &[u8]) -> Result<[u8; KEY_LEN], Error> {
    let mut r = Reader::new(record);
    if r.u32()? != RECORD_VERSION {
        return Err(Error::Malformed);
    }
    let salt: [u8; SALT] = r.array()?;
    let rounds = r.u32()?;
    let (hash, cipher) = (r.u32()?, r.u32()?);
    if hash != CALG_SHA_512 || cipher != CALG_AES_256 {
        return Err(Error::Algorithm);
    }
    if rounds == 0 || rounds > MAX_ROUNDS {
        return Err(Error::Malformed);
    }
    let mut plain: [u8; ENCRYPTED] = r.array()?;
    let (mut k, iv) = wrapping(prekey, &salt, rounds);
    kdf::cbc_decrypt(&k, &iv, &mut plain);
    k.zeroize();
    let mut p = Reader::new(&plain);
    let (hmac_salt, stored, key) = (p.take(HMAC_SALT)?, p.take(SHA512_LEN)?, p.take(KEY_LEN)?);
    let ok = kdf::same(&key_hmac(prekey, hmac_salt, key), stored);
    let mut out = [0u8; KEY_LEN];
    if ok {
        out.copy_from_slice(key);
    }
    plain.zeroize();
    if ok { Ok(out) } else { Err(Error::Key) }
}

/// A parsed master key file: views into its bytes.
#[derive(Clone, Copy, Debug)]
pub struct File<'a> {
    pub guid: Guid,
    pub flags: u32,
    pub master: &'a [u8],
    pub backup: &'a [u8],
    pub credhist: &'a [u8],
    pub domain: &'a [u8],
}

/// A file's length: the header, the master key record, and the backup
/// record when there is one.
pub fn file_len(backup: bool) -> usize {
    HEADER_LEN + RECORD_LEN * (1 + usize::from(backup))
}

/// Write a file into `out` ([`file_len`] bytes); its length. There is no
/// CREDHIST part (minwine keeps no password history) and no domain part
/// (a local account).
pub fn write_file(
    guid: &Guid,
    flags: u32,
    master: &[u8; RECORD_LEN],
    backup: Option<&[u8; RECORD_LEN]>,
    out: &mut [u8],
) -> usize {
    let n = file_len(backup.is_some());
    let mut w = Writer::new(&mut out[..n]);
    w.u32(FILE_VERSION);
    w.u32(0);
    w.u32(0);
    for u in guid.text() {
        w.u16(u);
    }
    w.u32(0);
    w.u32(0);
    w.u32(flags);
    w.u64(RECORD_LEN as u64);
    w.u64(backup.map_or(0, |b| b.len() as u64));
    w.u64(0);
    w.u64(0);
    w.put(master);
    if let Some(b) = backup {
        w.put(b);
    }
    n
}

/// Read a file.
pub fn parse_file(b: &[u8]) -> Result<File<'_>, Error> {
    let mut r = Reader::new(b);
    if r.u32()? != FILE_VERSION {
        return Err(Error::Malformed);
    }
    r.take(8)?;
    let mut text = [0u16; GUID_TEXT_UNITS];
    for t in text.iter_mut() {
        *t = r.u16()?;
    }
    let guid = Guid::parse_text(&text).ok_or(Error::Malformed)?;
    r.take(8)?;
    let flags = r.u32()?;
    let (master, backup, credhist, domain) = (r.u64()?, r.u64()?, r.u64()?, r.u64()?);
    Ok(File {
        guid,
        flags,
        master: r.part(master)?,
        backup: r.part(backup)?,
        credhist: r.part(credhist)?,
        domain: r.part(domain)?,
    })
}
