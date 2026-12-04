//! The shared key dispatch's rules (M9 Task 37, D608 item 4, D613 item 2):
//! the key kinds, the blob-type names, `BCRYPT_KEY_DATA_BLOB`, and the
//! argument order every key export checks before its key's kind is known.
//! `guest-dlls/bcrypt/src/key.rs` is the only entry of the exports that take
//! or make a key, and dispatches on [`Kind`] through its per-kind table
//! (KDF keys, Task 36; cipher keys, Task 37; asymmetric keys, Task 38 adds
//! its row and changes no common step without a new entry amending D608).

use crate::hash::object_kind;
use crate::names::{self, Matched};
use crate::status::*;
use nt_types::abi::Plain;

/// The key kinds of the common header's kind word (D608 item 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A key derivation key (Task 36, D579 item 2).
    Kdf,
    /// A cipher key (Task 37).
    Cipher,
    /// Reserved for Task 38's asymmetric keys.
    Asymmetric,
}

impl Kind {
    pub fn word(self) -> u32 {
        match self {
            Kind::Kdf => object_kind::KDF_KEY,
            Kind::Cipher => object_kind::CIPHER_KEY,
            Kind::Asymmetric => object_kind::ASYMMETRIC_KEY,
        }
    }

    pub fn of_word(w: u32) -> Option<Kind> {
        match w {
            object_kind::KDF_KEY => Some(Kind::Kdf),
            object_kind::CIPHER_KEY => Some(Kind::Cipher),
            object_kind::ASYMMETRIC_KEY => Some(Kind::Asymmetric),
            _ => None,
        }
    }
}

/// The blob types a symmetric key takes (Learn, `BCryptExportKey`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blob {
    /// `BCRYPT_KEY_DATA_BLOB`.
    KeyData,
    /// `BCRYPT_OPAQUE_KEY_BLOB`.
    Opaque,
    /// `BCRYPT_AES_WRAP_KEY_BLOB`.
    AesWrap,
}

const BLOB_NAMES: [&str; 3] = ["KeyDataBlob", "OpaqueKeyBlob", "Rfc3565KeyWrapBlob"];

/// The blob type a program names, compared exactly (r1 `kblob-import-args`,
/// `kblob-export-args`: another case, a trailing space, the empty name and
/// every asymmetric name are `STATUS_NOT_SUPPORTED`; a NULL name is checked
/// by the caller, `STATUS_INVALID_PARAMETER`).
pub fn blob(read: impl FnMut(usize) -> u16) -> Result<Blob, u32> {
    match names::compare(&BLOB_NAMES, read) {
        Matched::Exact(0) => Ok(Blob::KeyData),
        Matched::Exact(1) => Ok(Blob::Opaque),
        Matched::Exact(2) => Ok(Blob::AesWrap),
        _ => Err(NOT_SUPPORTED),
    }
}

/// `BCRYPT_KEY_DATA_BLOB_MAGIC` ("KDBM") and `BCRYPT_KEY_DATA_BLOB_VERSION1`.
pub const KEY_DATA_MAGIC: u32 = 0x4d42_444b;
pub const KEY_DATA_VERSION: u32 = 1;
nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `BCRYPT_KEY_DATA_BLOB_HEADER` (mingw-w64's `bcrypt.h`): the header of
    /// a `BCRYPT_KEY_DATA_BLOB`, the key bytes after it. A blob header (D688
    /// rule 12): built and parsed as bytes ([`Plain`]), never a view of the
    /// program's buffer.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyDataBlobHeader {
        pub magic: u32 = 0,
        pub version: u32 = 4,
        pub cb_key_data: u32 = 8,
    }
}

/// `sizeof(BCRYPT_KEY_DATA_BLOB_HEADER)`.
pub const KEY_DATA_HEADER: u32 = KeyDataBlobHeader::SIZE as u32;

/// The header of a `BCRYPT_KEY_DATA_BLOB` of `n` key bytes (r1
/// `kblob-keydata-* blob=4b44424d01000000...`).
pub fn key_data_header(n: u32) -> [u8; KeyDataBlobHeader::SIZE] {
    let mut h = [0u8; KeyDataBlobHeader::SIZE];
    KeyDataBlobHeader { magic: KEY_DATA_MAGIC, version: KEY_DATA_VERSION, cb_key_data: n }.write_to(&mut h);
    h
}

/// The key length a `BCRYPT_KEY_DATA_BLOB` of `cb_input` bytes declares,
/// from its header `h` (r1 `kblob-import-*`): a wrong magic or version, a
/// zero length or one past the input is `STATUS_INVALID_PARAMETER`;
/// trailing bytes are fine. The caller checks `cb_input >= 12` first
/// (shorter is `STATUS_BUFFER_TOO_SMALL`, `kblob-import-input11`).
pub fn key_data_len(h: &[u8; KeyDataBlobHeader::SIZE], cb_input: u32) -> Result<u32, u32> {
    let Some(h) = KeyDataBlobHeader::read_from(h) else { return Err(INVALID_PARAMETER) };
    let n = h.cb_key_data;
    if h.magic != KEY_DATA_MAGIC || h.version != KEY_DATA_VERSION || n == 0 || n > cb_input - KEY_DATA_HEADER {
        return Err(INVALID_PARAMETER);
    }
    Ok(n)
}

/// `BCryptExportKey`'s checks before the key (r1 `prec-export`,
/// `kblob-export-args`): a NULL `pcbResult` is `STATUS_INVALID_PARAMETER`
/// even with a NULL key. After the key, `*pcbResult` receives 0, then
/// [`export_args`].
pub fn export_result(result_null: bool) -> Result<(), u32> {
    if result_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// `BCryptExportKey`'s checks once the key is known and `*pcbResult` is 0:
/// flags, then a NULL blob type (`STATUS_INVALID_PARAMETER`).
pub fn export_args(flags: u32, type_null: bool) -> Result<(), u32> {
    if flags != 0 || type_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// `BCryptExportKey`'s output once the blob's size is known: a NULL output
/// is a size query (`cbOutput` ignored, r1 `null-len64=0x0`); a shorter
/// buffer is `STATUS_BUFFER_TOO_SMALL` with the size and nothing written.
/// The answer: whether to write.
pub fn export_fits(output_null: bool, cb_output: u32, size: u32) -> Result<bool, u32> {
    if output_null {
        Ok(false)
    } else if cb_output < size {
        Err(BUFFER_TOO_SMALL)
    } else {
        Ok(true)
    }
}

/// `BCryptImportKey`'s checks after the algorithm handle (r1 `prec-import`,
/// `kblob-import-args`): a NULL `phKey`, then a NULL blob type, are
/// `STATUS_INVALID_PARAMETER`; then the name ([`blob`]). The object buffer
/// comes next ([`crate::hash::place`]), then [`import_args`].
pub fn import_out(out_null: bool, type_null: bool) -> Result<(), u32> {
    if out_null || type_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// `BCryptImportKey`'s flags and input, after the buffer: flags 0, a
/// non-NULL input.
pub fn import_args(flags: u32, input_null: bool) -> Result<(), u32> {
    if flags != 0 || input_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// `BCryptDuplicateKey`'s checks after the key (r1 `kdup-args`,
/// `prec-dup`): a NULL `phNewKey` is `STATUS_INVALID_PARAMETER`, then the
/// buffer ([`crate::hash::place`]), then flags 0.
pub fn duplicate_out(out_null: bool) -> Result<(), u32> {
    if out_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

pub fn duplicate_flags(flags: u32) -> Result<(), u32> {
    if flags != 0 { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// `BCryptEncrypt`'s and `BCryptDecrypt`'s first check (r1 `prec-encrypt
/// nullkey-nullres=0xc000000d`): a NULL `pcbResult` before the key.
pub fn crypt_result(result_null: bool) -> Result<(), u32> {
    if result_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}
