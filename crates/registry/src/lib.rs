//! The registry storage of a prefix (M9 Task 18, D304).
//!
//! Three hives live in `<prefix>/registry/`: the machine hive, the prefix
//! user's hive and that user's classes hive. Each is a checkpoint plus an
//! append-only journal (`docs/registry.md`). Every minwine process of the
//! prefix, independent roots included, commits by appending a record while
//! it holds the hive's open-file-description lock, and learns of other
//! processes' commits through a shared change sequence. There is no server.
//!
//! This crate knows keys, values, names, ids and limits. NT semantics
//! (handles, access, statuses, predefined keys, HKCR precedence, link
//! resolution, notification filters) are Task 19's, in `nt-layer`.

pub mod crc;
mod format;
mod hive;
pub mod regf;
pub mod seed;
mod store;
#[doc(hidden)]
pub mod testing;
pub mod tree;

pub use hive::{Hive, Txn};
pub use store::{Store, boot_id};
pub use tree::{BootId, Change, ChangeKind, Key, KeyId, Marks, ROOT, Tree, Value, flags};

/// A hive of the prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HiveKind {
    /// `\REGISTRY\MACHINE` (`HKEY_LOCAL_MACHINE`).
    Machine = 0,
    /// `\REGISTRY\USER\<SID>` (`HKEY_CURRENT_USER`).
    User = 1,
    /// `\REGISTRY\USER\<SID>_Classes`: the user's half of `HKEY_CLASSES_ROOT`.
    Classes = 2,
}

impl HiveKind {
    pub const ALL: [HiveKind; 3] = [HiveKind::Machine, HiveKind::User, HiveKind::Classes];

    /// Its files' stem in `<prefix>/registry/`.
    pub fn stem(self) -> &'static str {
        match self {
            HiveKind::Machine => "machine",
            HiveKind::User => "user",
            HiveKind::Classes => "classes",
        }
    }

    pub(crate) fn from_u32(v: u32) -> Option<HiveKind> {
        Self::ALL.into_iter().find(|k| *k as u32 == v)
    }

    /// The NT path it is mounted at, for the user `sid`.
    pub fn identity(self, sid: &str) -> String {
        match self {
            HiveKind::Machine => r"\REGISTRY\MACHINE".to_string(),
            HiveKind::User => format!(r"\REGISTRY\USER\{sid}"),
            HiveKind::Classes => format!(r"\REGISTRY\USER\{sid}_Classes"),
        }
    }
}

/// Limits of names and sizes (D304; Microsoft's "Registry element size
/// limits" where it gives one).
pub mod limits {
    /// UTF-16 units of one key name component (D305: 256, as measured).
    pub const KEY_NAME: usize = 256;
    /// UTF-16 units of a value name.
    pub const VALUE_NAME: usize = 16_383;
    /// UTF-16 units of a class name (a `UNICODE_STRING`'s).
    pub const CLASS_NAME: usize = 32_767;
    /// Keys below a hive's root.
    pub const DEPTH: u32 = 512;
    /// Bytes of a security descriptor.
    pub const SECURITY: usize = 64 << 10;
    /// Bytes of a value's data (D305: 1 GiB; Windows: available memory, a
    /// recorded difference).
    pub const VALUE_DATA: usize = 1 << 30;
    /// Bytes of one journal record (one commit).
    pub const RECORD: usize = (1 << 30) + (1 << 20);
}

/// Why a registry operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The hive's files are not a valid hive (D304 "Recovery and
    /// corruption"): every operation on it fails until it is opened again.
    Corrupt(String),
    /// A host I/O error; the next operation tries again from the files.
    Io(std::io::ErrorKind),
    /// The key id is not in the hive: it was deleted (ids are never reused).
    KeyDeleted,
    /// No such value.
    NotFound,
    /// A key of that name exists (rename).
    Exists,
    /// The key has subkeys.
    HasSubkeys,
    /// The root cannot be deleted or renamed.
    CannotDelete,
    /// A persistent key below a volatile one.
    ChildMustBeVolatile,
    /// A name or flag outside the limits.
    NameInvalid,
    /// Data, a security descriptor or a commit over its limit.
    TooLarge,
    /// Deeper than [`limits::DEPTH`].
    TooDeep,
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::Io(e.kind())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Corrupt(m) => write!(f, "registry hive corrupt: {m}"),
            Error::Io(k) => write!(f, "registry I/O error: {k}"),
            other => write!(f, "{other:?}"),
        }
    }
}

impl std::error::Error for Error {}

/// Now as a FILETIME (100 ns units since 1601-01-01 UTC).
pub fn filetime_now() -> u64 {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    116_444_736_000_000_000u64.saturating_add(d.as_secs() * 10_000_000 + u64::from(d.subsec_nanos()) / 100)
}

/// A name as UTF-16 units.
pub fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[cfg(test)]
mod tests;
