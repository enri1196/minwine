//! The Windows Installer install (M11, installer slice 3d, D921, D925).
//!
//! `no_std` with `alloc`, generic over the allocator: the guest msi.dll
//! passes its process heap (D682), the host tests `std`'s `System`.
//! The install reads the package through [`Package`] and changes the
//! machine through [`Machine`], which the guest implements over NT calls
//! and the tests over a model of the registry and the file system. The
//! grammars (conditions, formatted text, costing, the sequence order) are
//! `msi-engine`'s (D922).
//!
//! - [`session`]: the properties, the tables and the states, as
//!   `msi_engine::Env` reads them;
//! - [`actions`]: the standard actions and the engine's own custom
//!   actions (types 19, 35, 51);
//! - [`driven`]: a session whose actions a program runs one by one;
//! - [`script`]: the install script, run at `InstallFinalize` with
//!   rollback;
//! - [`registry`]: the Registry table's value forms and `RegLocator`'s raw
//!   values;
//! - [`version`]: the file versioning rules.
//!
//! An allocation that fails ends the process, as every `Vec` push does
//! (D925).

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod actions;
pub mod custom;
pub mod driven;
pub mod query;
pub mod register;
pub mod registry;
pub mod script;
pub mod session;
pub mod version;

use alloc::vec::Vec;
use core::alloc::Allocator;

pub use session::{Init, Session};

/// An allocator the install can clone into each of its collections.
pub trait Alloc: Allocator + Clone {}
impl<T: Allocator + Clone> Alloc for T {}

/// UTF-8 text.
pub type Text<A> = Vec<u8, A>;

/// `ERROR_SUCCESS`.
pub const ERROR_SUCCESS: u32 = 0;
/// `ERROR_INSTALL_USEREXIT`.
pub const ERROR_INSTALL_USEREXIT: u32 = 1602;
/// `ERROR_INSTALL_FAILURE`: the install failed and was rolled back.
pub const ERROR_INSTALL_FAILURE: u32 = 1603;
/// `ERROR_INVALID_COMMAND_LINE`.
pub const ERROR_INVALID_COMMAND_LINE: u32 = 1639;
/// `ERROR_FUNCTION_FAILED`.
pub const ERROR_FUNCTION_FAILED: u32 = 1627;
/// `ERROR_NO_MORE_ITEMS`: from a custom action, skip the rest of the
/// sequence with success.
pub const ERROR_NO_MORE_ITEMS: u32 = 259;
/// `ERROR_FUNCTION_NOT_CALLED`: from a custom action, continue.
pub const ERROR_FUNCTION_NOT_CALLED: u32 = 1626;

/// Text in `a`.
pub fn text<A: Alloc>(a: &A, s: &str) -> Text<A> {
    let mut t = Vec::new_in(a.clone());
    t.extend_from_slice(s.as_bytes());
    t
}

/// The text as `&str`; text built here is always UTF-8.
pub fn as_str<A: Alloc>(t: &Text<A>) -> &str {
    core::str::from_utf8(t).unwrap_or("")
}

/// A `Sink` that appends to a [`Text`].
#[derive(Debug)]
pub struct Out<'a, A: Alloc>(pub &'a mut Text<A>);

impl<A: Alloc> msi_engine::Sink for Out<'_, A> {
    fn push_str(&mut self, s: &str) {
        self.0.extend_from_slice(s.as_bytes());
    }
}

/// One field of a table row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field<A: Alloc> {
    Null,
    Int(i32),
    Str(Text<A>),
}

impl<A: Alloc> Field<A> {
    /// The text of a string field; `None` for null or an integer.
    pub fn str(&self) -> Option<&str> {
        match self {
            Field::Str(t) => Some(as_str(t)),
            _ => None,
        }
    }

    /// An integer field's value.
    pub fn int(&self) -> Option<i32> {
        match self {
            Field::Int(v) => Some(*v),
            _ => None,
        }
    }
}

/// A table's column names and rows. Stream columns read as null.
#[derive(Clone, Debug)]
pub struct Table<A: Alloc> {
    pub columns: Vec<Text<A>, A>,
    pub rows: Vec<Vec<Field<A>, A>, A>,
}

impl<A: Alloc> Table<A> {
    /// The index of column `name`.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.as_slice() == name.as_bytes())
    }
}

/// Where a file's bytes are, as its Media row and the package's Word Count
/// say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSource<'a> {
    /// In a cabinet: `#name` is a stream of the package, `name` a file
    /// beside it. `key` is the file's name in the cabinet (its File key).
    Cabinet { cabinet: &'a str, key: &'a str },
    /// Uncompressed, at this path relative to the package's folder.
    Uncompressed { path: &'a str },
}

/// The package, as the install reads it.
pub trait Package<A: Alloc> {
    /// Table `name`, or `None` when the package has no such table. An
    /// error is a Windows error code.
    fn table(&mut self, name: &str) -> Result<Option<Table<A>>, u32>;
    /// The bytes of a file, appended to `out`.
    fn file(&mut self, source: FileSource<'_>, out: &mut Text<A>) -> Result<(), u32>;
    /// The summary information's Word Count (PID 15), 0 when absent.
    fn word_count(&mut self) -> i32;
    /// The summary information's revision number (PID 9): the package
    /// code.
    fn package_code(&mut self, out: &mut Text<A>);
    /// The bytes of the package's stream `name` (a Binary row's is
    /// `Binary.<Name>`), appended to `out`. A package that cannot read
    /// streams fails every DLL custom action from the Binary table.
    fn stream(&mut self, name: &str, out: &mut Text<A>) -> Result<(), u32> {
        let _ = (name, out);
        Err(ERROR_FUNCTION_FAILED)
    }
}

/// A predefined registry key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Root {
    ClassesRoot,
    CurrentUser,
    LocalMachine,
    Users,
}

/// A registry key: a root, a path below it (no leading or trailing `\`),
/// and the view (`KEY_WOW64_32KEY` when `wow64_32`, else
/// `KEY_WOW64_64KEY`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key<'a> {
    pub root: Root,
    pub path: &'a str,
    pub wow64_32: bool,
}

/// Registry value types.
pub mod value_type {
    pub const SZ: u32 = 1;
    pub const EXPAND_SZ: u32 = 2;
    pub const BINARY: u32 = 3;
    pub const DWORD: u32 = 4;
    pub const MULTI_SZ: u32 = 7;
    pub const QWORD: u32 = 11;
}

/// What the install needs to know of an existing file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileInfo {
    pub size: u64,
    /// The `VS_FIXEDFILEINFO` file version (`dwFileVersionMS` in the high
    /// half), for a file that has one.
    pub version: Option<u64>,
    /// The version resource's language ids, for a versioned file: the
    /// first, and whether there is one.
    pub language: Option<u16>,
    /// Creation and last-write times (FILETIME).
    pub created: u64,
    pub modified: u64,
}

/// The machine the install changes. Paths are full Windows paths (`C:\`
/// and below), without a trailing `\`. Errors are Windows error codes.
pub trait Machine<A: Alloc> {
    /// Value `name` (empty: the default value) of `key`: its type, its data
    /// appended to `out`. `None` when the key or the value is missing.
    fn read_value(&mut self, key: Key<'_>, name: &str, out: &mut Text<A>) -> Option<u32>;
    /// Set value `name` of `key`, creating the key and its parents.
    fn write_value(&mut self, key: Key<'_>, name: &str, ty: u32, data: &[u8]) -> Result<(), u32>;
    /// Delete value `name` of `key`; a missing one is success.
    fn delete_value(&mut self, key: Key<'_>, name: &str) -> Result<(), u32>;
    fn key_exists(&mut self, key: Key<'_>) -> bool;
    /// Create `key` and its parents.
    fn create_key(&mut self, key: Key<'_>) -> Result<(), u32>;
    /// Delete `key` with its subkeys; a missing one is success.
    fn delete_key(&mut self, key: Key<'_>) -> Result<(), u32>;
    /// The names of `key`'s values (or, with `subkeys`, of its subkeys),
    /// appended to `out`; false when the key is missing.
    fn names(&mut self, key: Key<'_>, subkeys: bool, out: &mut Vec<Text<A>, A>) -> bool;

    fn file_info(&mut self, path: &str) -> Option<FileInfo>;
    /// Create or replace file `path` with `data`.
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), u32>;
    /// Rename `from` to `to` on the same volume; `to` must not exist.
    fn move_file(&mut self, from: &str, to: &str) -> Result<(), u32>;
    fn delete_file(&mut self, path: &str) -> Result<(), u32>;
    /// Copy file `from` to `to`, which must not exist.
    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), u32>;
    fn dir_exists(&mut self, path: &str) -> bool;
    /// Create one directory whose parent exists.
    fn create_dir(&mut self, path: &str) -> Result<(), u32>;
    /// Remove one empty directory.
    fn remove_dir(&mut self, path: &str) -> Result<(), u32>;
    /// Whether `path` is a directory with nothing in it.
    fn dir_is_empty(&mut self, path: &str) -> bool;

    /// The local date, as `YYYYMMDD`.
    fn today(&mut self) -> u32;
    /// One line of the install's log.
    fn log(&mut self, line: &str);

    /// Run a DLL custom action (D930): load DLL `path`, call its export
    /// `entry` as `UINT WINAPI entry(MSIHANDLE hInstall)` with a session
    /// handle over `state`, which the DLL reads and changes, and unload it.
    /// The entry's return, or the Windows error that kept it from running.
    fn run_dll(&mut self, path: &str, entry: &str, state: &mut session::State<A>) -> Result<u32, u32> {
        let _ = (path, entry, state);
        Err(ERROR_FUNCTION_FAILED)
    }

    /// Start a process for an EXE custom action (D932): `command_line` as
    /// `CreateProcessW` takes it, in `directory` (`None`: the installing
    /// process's current directory). A token for [`Machine::wait_process`]
    /// or [`Machine::release_process`], or the Windows error.
    fn start_process(&mut self, command_line: &str, directory: Option<&str>) -> Result<u64, u32> {
        let _ = (command_line, directory);
        Err(ERROR_FUNCTION_FAILED)
    }

    /// Wait for a started process to end and release it: its exit code, or
    /// the Windows error.
    fn wait_process(&mut self, process: u64) -> Result<u32, u32> {
        let _ = process;
        Err(ERROR_FUNCTION_FAILED)
    }

    /// Release a started process without waiting for it.
    fn release_process(&mut self, process: u64) {
        let _ = process;
    }
}

#[cfg(test)]
mod tests;
