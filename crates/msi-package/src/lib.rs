//! Windows Installer packages, read on the host (installer slice 2 of D874,
//! D920). The database is read through the `msi` crate (D885); embedded
//! cabinets through `redist::cab` (D859).
//!
//! - [`Package::open`]: the package, from its bytes.
//! - [`Package::flags`]: the summary information's Word Count flags.
//! - [`Package::properties`], [`Package::table`]: the Property table, and any
//!   table's rows.
//! - [`Package::directories`]: the Directory table resolved ([`directory`]).
//! - [`Package::files`]: each File row joined with its Component and Media
//!   rows, its target path and its source.
//! - [`Package::extract`]: the bytes of files in embedded cabinets.
//! - [`service`]: the host side of msi.dll's `MinwineMsi` call (D921).
//!
//! The install engine (conditions, features, actions, `msi.dll` and
//! `msiexec`) is slice 3's; nothing here writes outside the package.

pub mod directory;
pub mod query;
pub mod service;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::sync::Arc;

pub use directory::{DirPaths, Directories, DirectoryRow, Name};
pub use msi::Value;
use redist::cab::{CabError, Cabinet};

/// `msidbFileAttributesNoncompressed`.
pub const FILE_NONCOMPRESSED: i32 = 0x2000;
/// `msidbFileAttributesCompressed`.
pub const FILE_COMPRESSED: i32 = 0x4000;

/// Why a package, or part of it, cannot be read.
#[derive(Debug)]
pub enum MsiError {
    /// Not an OLE compound file holding an MSI database.
    Open(String),
    /// A table or stream that exists does not read.
    Read { what: String, error: String },
    /// A row lacks a column the format requires, or holds a value of the
    /// wrong kind.
    Table { table: String, row: String, reason: String },
    /// The Directory table cannot be resolved.
    Directory { key: String, reason: &'static str },
    /// A File row cannot be placed or read.
    File { key: String, reason: String },
    /// An embedded cabinet does not read.
    Cabinet { stream: String, error: CabError },
}

impl std::fmt::Display for MsiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MsiError::Open(error) => write!(f, "not an MSI package: {error}"),
            MsiError::Read { what, error } => write!(f, "{what} does not read: {error}"),
            MsiError::Table { table, row, reason } => write!(f, "{table} row {row:?}: {reason}"),
            MsiError::Directory { key, reason } => write!(f, "directory {key:?}: {reason}"),
            MsiError::File { key, reason } => write!(f, "file {key:?}: {reason}"),
            MsiError::Cabinet { stream, error } => write!(f, "cabinet {stream:?}: {error}"),
        }
    }
}

impl std::error::Error for MsiError {}

/// The summary information's Word Count (PID 15) flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// Bit 0: source files use short names.
    pub short_names: bool,
    /// Bit 1: source files are compressed (in cabinets) unless a file says
    /// otherwise.
    pub compressed: bool,
    /// Bit 2: an administrative image.
    pub admin_image: bool,
    /// Bit 3: elevated privileges are not required.
    pub no_elevation: bool,
}

impl Flags {
    pub fn from_word_count(word_count: i32) -> Flags {
        Flags {
            short_names: word_count & 1 != 0,
            compressed: word_count & 2 != 0,
            admin_image: word_count & 4 != 0,
            no_elevation: word_count & 8 != 0,
        }
    }
}

/// A table's columns and rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

/// Where a file's bytes are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// In the package's stream of this name (Media `Cabinet` `#name`).
    Embedded { stream: String },
    /// In a cabinet file beside the package (Media `Cabinet` without `#`).
    External { cabinet: String },
    /// Uncompressed, at this path relative to the package's folder.
    Uncompressed { path: Vec<String> },
}

/// A File row with its component, media and paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The File table key, which is also its name in a cabinet.
    pub key: String,
    pub component: String,
    pub directory: String,
    pub name: Name,
    pub size: u32,
    pub sequence: i32,
    pub attributes: i32,
    /// The Media row's `DiskId`.
    pub disk: i32,
    /// The directory's target path and the long name.
    pub target: Vec<String>,
    pub source: Source,
}

/// An opened package.
pub struct Package {
    db: msi::Package<Cursor<Arc<[u8]>>>,
}

impl std::fmt::Debug for Package {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Package").field("type", &self.db.package_type()).finish_non_exhaustive()
    }
}

impl Package {
    pub fn open(bytes: Vec<u8>) -> Result<Package, MsiError> {
        Package::open_shared(Arc::from(bytes))
    }

    /// Open a package over shared bytes, without copying them: the
    /// `MinwineMsi` service reopens a package from the bytes it keeps,
    /// because `msi::Package` is not `Send` (D921).
    pub fn open_shared(bytes: Arc<[u8]>) -> Result<Package, MsiError> {
        let db = msi::Package::open(Cursor::new(bytes)).map_err(|e| MsiError::Open(e.to_string()))?;
        Ok(Package { db })
    }

    /// Installer (`.msi`), patch (`.msp`) or transform (`.mst`).
    pub fn package_type(&self) -> msi::PackageType {
        self.db.package_type()
    }

    /// The Word Count flags; an absent Word Count reads as 0.
    pub fn flags(&self) -> Flags {
        Flags::from_word_count(self.db.summary_info().word_count().unwrap_or(0))
    }

    /// The tables' names, in the package's order.
    pub fn table_names(&self) -> Vec<String> {
        self.db.tables().map(|t| t.name().to_owned()).collect()
    }

    /// The rows of table `name`, or `None` when the package has no such
    /// table.
    pub fn table(&mut self, name: &str) -> Result<Option<Table>, MsiError> {
        let Some(table) = self.db.get_table(name) else { return Ok(None) };
        let columns = table.columns().iter().map(|c| c.name().to_owned()).collect();
        let rows = self
            .db
            .select_rows(msi::Select::table(name))
            .map_err(|e| MsiError::Read { what: format!("table {name}"), error: e.to_string() })?;
        let rows = rows.map(|row| (0..row.len()).map(|i| row[i].clone()).collect()).collect();
        Ok(Some(Table { columns, rows }))
    }

    /// The Property table. Rows with a null value are left out.
    pub fn properties(&mut self) -> Result<BTreeMap<String, String>, MsiError> {
        let mut out = BTreeMap::new();
        for row in self.rows("Property", &["Property", "Value"])? {
            let name = text(&row, "Property", 0, "Property")?;
            if let Some(value) = row[1].as_str() {
                out.insert(name.to_owned(), value.to_owned());
            }
        }
        Ok(out)
    }

    /// The Directory table resolved. `property` gives the values of
    /// directory properties that override a target path (such as
    /// `TARGETDIR` or `ProgramFiles64Folder`).
    pub fn directories(&mut self, property: &dyn Fn(&str) -> Option<String>) -> Result<Directories, MsiError> {
        let mut dirs = Vec::new();
        for row in self.rows("Directory", &["Directory", "Directory_Parent", "DefaultDir"])? {
            let key = text(&row, "Directory", 0, "Directory")?.to_owned();
            let parent = row[1].as_str().map(str::to_owned);
            let default_dir = text(&row, "Directory", 2, "DefaultDir")?.to_owned();
            dirs.push(DirectoryRow { key, parent, default_dir });
        }
        directory::resolve(&dirs, property, self.flags().short_names)
    }

    /// Every File row, in the table's order, placed with `dirs`.
    pub fn files(&mut self, dirs: &Directories) -> Result<Vec<File>, MsiError> {
        let flags = self.flags();
        let mut components = BTreeMap::new();
        for row in self.rows("Component", &["Component", "Directory_"])? {
            components.insert(
                text(&row, "Component", 0, "Component")?.to_owned(),
                text(&row, "Component", 1, "Directory_")?.to_owned(),
            );
        }
        let mut media = Vec::new();
        for row in self.rows("Media", &["DiskId", "LastSequence", "Cabinet"])? {
            let disk = int(&row, "Media", 0, "DiskId")?;
            let last = int(&row, "Media", 1, "LastSequence")?;
            media.push((last, disk, row[2].as_str().map(str::to_owned)));
        }
        media.sort();
        let mut out = Vec::new();
        for row in self.rows("File", &["File", "Component_", "FileName", "FileSize", "Attributes", "Sequence"])? {
            let key = text(&row, "File", 0, "File")?.to_owned();
            let fail = |reason: &str| MsiError::File { key: key.clone(), reason: reason.to_owned() };
            let component = text(&row, "File", 1, "Component_")?.to_owned();
            let name = Name::parse(text(&row, "File", 2, "FileName")?).ok_or_else(|| fail("an empty FileName"))?;
            let size = u32::try_from(int(&row, "File", 3, "FileSize")?).map_err(|_| fail("a negative FileSize"))?;
            let attributes = row[4].as_int().unwrap_or(0);
            let sequence = int(&row, "File", 5, "Sequence")?;
            let directory =
                components.get(&component).ok_or_else(|| fail("its component is not in the table"))?.clone();
            let paths = dirs.get(&directory).ok_or_else(|| fail("its directory is not in the table"))?;
            // The first Media row whose LastSequence reaches the file's.
            let (_, disk, cabinet) = media
                .iter()
                .find(|(last, _, _)| *last >= sequence)
                .ok_or_else(|| fail("no Media row covers its sequence"))?;
            let compressed = if attributes & FILE_COMPRESSED != 0 {
                true
            } else if attributes & FILE_NONCOMPRESSED != 0 {
                false
            } else {
                flags.compressed
            };
            let source = if compressed {
                match cabinet.as_deref() {
                    Some(c) if c.starts_with('#') && c.len() > 1 => Source::Embedded { stream: c[1..].to_owned() },
                    Some(c) if !c.is_empty() && !c.starts_with('#') => Source::External { cabinet: c.to_owned() },
                    _ => return Err(fail("it is compressed and its Media row names no cabinet")),
                }
            } else {
                let mut path = paths.source.clone();
                path.push(name.pick(flags.short_names).to_owned());
                Source::Uncompressed { path }
            };
            let mut target = paths.target.clone();
            target.push(name.long.clone());
            out.push(File { key, component, directory, name, size, sequence, attributes, disk: *disk, target, source });
        }
        Ok(out)
    }

    /// The bytes of `files`, each of which must be in an embedded cabinet,
    /// as (file key, bytes) in the order given. Each cabinet is read once.
    pub fn extract(&mut self, files: &[File]) -> Result<Vec<(String, Vec<u8>)>, MsiError> {
        let mut by_stream: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for file in files {
            let Source::Embedded { stream } = &file.source else {
                return Err(MsiError::File {
                    key: file.key.clone(),
                    reason: "it is not in an embedded cabinet".into(),
                });
            };
            by_stream.entry(stream).or_default().insert(&file.key);
        }
        let mut found: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (stream, keys) in by_stream {
            let bytes = self.stream(stream)?;
            let cabinet =
                Cabinet::parse(&bytes).map_err(|error| MsiError::Cabinet { stream: stream.to_owned(), error })?;
            let taken = cabinet
                .extract(|entry| keys.contains(entry.name.as_str()))
                .map_err(|error| MsiError::Cabinet { stream: stream.to_owned(), error })?;
            found.extend(taken);
        }
        let mut out = Vec::with_capacity(files.len());
        for file in files {
            let fail = |reason: &str| MsiError::File { key: file.key.clone(), reason: reason.to_owned() };
            let bytes = found.get(&file.key).ok_or_else(|| fail("its cabinet has no entry of its key"))?;
            if bytes.len() != file.size as usize {
                return Err(fail("its cabinet entry's size differs from FileSize"));
            }
            out.push((file.key.clone(), bytes.clone()));
        }
        Ok(out)
    }

    /// The whole stream `name`.
    pub fn stream(&mut self, name: &str) -> Result<Vec<u8>, MsiError> {
        let what = || format!("stream {name:?}");
        let mut reader =
            self.db.read_stream(name).map_err(|e| MsiError::Read { what: what(), error: e.to_string() })?;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).map_err(|e| MsiError::Read { what: what(), error: e.to_string() })?;
        Ok(bytes)
    }

    /// The rows of `table` with `columns` in that order; no rows when the
    /// package has no such table. A table that lacks one of the columns is
    /// an error.
    fn rows(&mut self, table: &str, columns: &[&str]) -> Result<Vec<Vec<Value>>, MsiError> {
        let Some(t) = self.table(table)? else { return Ok(Vec::new()) };
        let mut at = Vec::with_capacity(columns.len());
        for &column in columns {
            let index = t.columns.iter().position(|c| c == column).ok_or_else(|| MsiError::Table {
                table: table.to_owned(),
                row: String::new(),
                reason: format!("the table has no {column} column"),
            })?;
            at.push(index);
        }
        Ok(t.rows.into_iter().map(|row| at.iter().map(|&i| row[i].clone()).collect()).collect())
    }
}

/// The row's first value as text, for errors.
fn row_name(row: &[Value]) -> String {
    row.first().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default()
}

/// Column `at` of `row`, which must be a non-null string.
fn text<'r>(row: &'r [Value], table: &str, at: usize, column: &str) -> Result<&'r str, MsiError> {
    row[at].as_str().ok_or_else(|| MsiError::Table {
        table: table.to_owned(),
        row: row_name(row),
        reason: format!("{column} is not a string"),
    })
}

/// Column `at` of `row`, which must be a non-null integer.
fn int(row: &[Value], table: &str, at: usize, column: &str) -> Result<i32, MsiError> {
    row[at].as_int().ok_or_else(|| MsiError::Table {
        table: table.to_owned(),
        row: row_name(row),
        reason: format!("{column} is not an integer"),
    })
}

#[cfg(test)]
mod tests;
