//! msi.dll's private call (installer slice 3, D921):
//! `MinwineMsi(Handle, Operation, Input, InputLength, Output,
//! OutputLength, ReturnLength)`, syscall 176, broker class.
//!
//! msi.dll runs the install (conditions, properties, the sequence, the
//! file and registry writes) in the guest. The host only reads packages,
//! through `crates/msi-package` (D920): one host object per open package.
//! The values here are minwine's own; no Windows layout crosses.
//!
//! - `Handle` is a host package id ([`op::OPEN`] returns one), or 0 for
//!   `OPEN`. It is not an NT handle.
//! - `Input` holds `InputLength` bytes, `Output` receives at most
//!   `OutputLength` bytes, both at most [`MAX_TRANSFER`]. `ReturnLength`,
//!   optional, receives the length of the whole answer, or, with
//!   `STATUS_BUFFER_TOO_SMALL`, the length the output needs.
//! - An operation that ran answers `STATUS_SUCCESS` and starts its output
//!   with an [`Outcome`]. Its `reason` says whether the package had what
//!   was asked; msi.dll turns it into the error its API returns. NT
//!   statuses mean the call itself was wrong: an unknown operation or
//!   malformed input is `STATUS_INVALID_PARAMETER`, an unknown id
//!   `STATUS_INVALID_HANDLE`, an output too short for the answer (or for
//!   one row of [`op::ROWS`]) `STATUS_BUFFER_TOO_SMALL`. A package or
//!   external cabinet handle that does not read answers the status the
//!   read returned.
//!
//! Strings are UTF-8 without NULs, each preceded by its `u32` length. All
//! integers are little-endian.

use crate::abi::Plain;

/// The most bytes an operation's input or output carries.
pub const MAX_TRANSFER: u32 = 1 << 20;

/// The operations.
pub mod op {
    /// Handle 0. Input a `u64`: the NT handle of the package file, opened
    /// by the guest with read access. Output [`super::Outcome`] then the
    /// `u64` package id (with [`super::reason::OK`] only).
    pub const OPEN: u32 = 1;
    /// Output [`super::Outcome`], [`super::SummaryHeader`], then
    /// `count` [`super::SummaryEntry`] records, each followed by its
    /// string when its `vt` is [`super::vt::LPSTR`].
    pub const SUMMARY: u32 = 2;
    /// Output [`super::Outcome`], a `u32` count, then the table names as
    /// strings, in the package's order.
    pub const TABLES: u32 = 3;
    /// Input the table name. Output [`super::Outcome`], a `u32` count, then
    /// `count` [`super::ColumnRecord`] records, each followed by the
    /// column's name.
    pub const COLUMNS: u32 = 4;
    /// Input [`super::RowsRequest`] then the table name. Output
    /// [`super::Outcome`], [`super::RowsHeader`], then `count` rows of one
    /// [`super::ValueHeader`] (and its string) per column, from row
    /// `first`. As many whole rows as fit; the first row must fit.
    pub const ROWS: u32 = 5;
    /// Input [`super::Chunk`] then the stream name. Output
    /// [`super::Outcome`], [`super::ChunkHeader`], then the stream's bytes
    /// from `offset`, as many as fit.
    pub const STREAM: u32 = 6;
    /// Input [`super::FileRequest`], the cabinet name, then the file's key.
    /// Output [`super::Outcome`], [`super::ChunkHeader`], then the file's
    /// bytes from `offset`, as many as fit.
    pub const FILE: u32 = 7;
    /// Output [`super::Outcome`]. The id is not reused. The package's
    /// views go with it.
    pub const CLOSE: u32 = 8;
    /// Prepare a view (D923, D924). Input the SQL as the only string.
    /// Output [`super::Outcome`]; with [`super::reason::OK`],
    /// [`super::ViewHeader`], then `count` [`super::ColumnRecord`] records
    /// (each followed by the column's name), the selected columns in
    /// order. A query outside the documented SELECT form answers
    /// [`super::reason::BAD_QUERY`] with a [`super::bad_query`] detail; a
    /// table the package lacks, [`super::reason::NO_TABLE`]. ``ALTER TABLE
    /// `table` HOLD`` and `FREE` prepare a view of no columns that runs to
    /// no rows (D1197).
    pub const PREPARE: u32 = 9;
    /// Run a prepared view. Input [`super::ExecuteRequest`] then exactly
    /// `markers` values, each a [`super::ValueHeader`] (`NULL`, `INT` or
    /// `STRING`, its string after it), in the markers' order. Output
    /// [`super::Outcome`] then the `u32` number of rows. A result past
    /// the host's row limit answers [`super::reason::UNSUPPORTED`]. A view
    /// runs again from scratch each time.
    pub const EXECUTE: u32 = 10;
    /// Input [`super::FetchRequest`]. Output as [`ROWS`]' (the total being
    /// the view's rows), the selected columns only. A view never executed
    /// is `STATUS_INVALID_PARAMETER`.
    pub const FETCH: u32 = 11;
    /// Input the `u32` view id. Output [`super::Outcome`]. The id is not
    /// reused.
    pub const FINISH: u32 = 12;
    /// Add a temporary row through a view of one table (D1197). Input
    /// [`super::ExecuteRequest`] then `count` values as [`EXECUTE`]'s, one
    /// per column of the view from the first; the columns left are null.
    /// Output [`super::Outcome`]; [`super::reason::REFUSED_ROW`] when the
    /// row does not go into the table. The row is the table's last until the
    /// package closes; the file does not change.
    pub const INSERT: u32 = 13;
}

/// [`Outcome::reason`].
pub mod reason {
    pub const OK: u32 = 0;
    /// The file is not an OLE compound file holding an MSI database.
    pub const NOT_PACKAGE: u32 = 1;
    /// The package has no table of that name.
    pub const NO_TABLE: u32 = 2;
    /// The package has no stream of that name.
    pub const NO_STREAM: u32 = 3;
    /// The cabinet has no file of that key.
    pub const NO_FILE: u32 = 4;
    /// A table, stream or cabinet that exists does not read.
    pub const CORRUPT: u32 = 5;
    /// A cabinet the reader refuses: spanned, or compressed with a method
    /// other than none, MSZIP or LZX (D885, D1198); or a view whose result passes the
    /// host's row limit (D923).
    pub const UNSUPPORTED: u32 = 6;
    /// A query outside the documented SELECT form (D923); the
    /// [`super::Outcome::detail`] is a [`super::bad_query`] value.
    pub const BAD_QUERY: u32 = 7;
    /// A row [`super::op::INSERT`] cannot add: a primary key the table has,
    /// a null in a column that takes none, a value of the wrong type, more
    /// values than columns, or a view of no table or of more than one.
    pub const REFUSED_ROW: u32 = 8;
}

/// [`Outcome::detail`] with [`reason::BAD_QUERY`]: what the query broke.
pub mod bad_query {
    /// Not a single SELECT of the documented form.
    pub const SYNTAX: u32 = 1;
    /// A column no listed table has.
    pub const NO_COLUMN: u32 = 2;
    /// An unqualified column more than one listed table has.
    pub const AMBIGUOUS: u32 = 3;
    /// An operation on the wrong type (a string ordered, a stream
    /// compared, a constant of the other type).
    pub const TYPE: u32 = 4;
    /// More than 32 operations in WHERE.
    pub const TOO_MANY_OPERATIONS: u32 = 5;
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// How an operation that ran ended.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Outcome {
        /// [`reason`].
        pub reason: u32 = 0,
        /// 0, except with [`reason::BAD_QUERY`] ([`bad_query`]).
        pub detail: u32 = 4,
    }
}

/// The `vt` of a [`SummaryEntry`]: the property's type, as
/// `MsiSummaryInfoGetProperty` reports it.
pub mod vt {
    pub const I2: u32 = 2;
    pub const I4: u32 = 3;
    pub const LPSTR: u32 = 30;
    pub const FILETIME: u32 = 64;
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::SUMMARY`]'s header.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SummaryHeader {
        /// [`package_type`].
        pub package_type: u32 = 0,
        pub count: u32 = 4,
    }
}

/// [`SummaryHeader::package_type`].
pub mod package_type {
    pub const INSTALLER: u32 = 1;
    pub const PATCH: u32 = 2;
    pub const TRANSFORM: u32 = 3;
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// One summary information property present in the package.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SummaryEntry {
        /// The property id (`PID_*`, 1 to 19).
        pub pid: u32 = 0,
        /// [`vt`].
        pub vt: u32 = 4,
        /// The `I2` or `I4` value, the FILETIME, or the string's length.
        pub value: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// One column of [`op::COLUMNS`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ColumnRecord {
        /// [`column_kind`].
        pub kind: u32 = 0,
        /// [`column_flags`].
        pub flags: u32 = 4,
        /// A string column's maximum length, 0 for unlimited or not a
        /// string.
        pub width: u32 = 8,
        pub name_len: u32 = 12,
    }
}

/// [`ColumnRecord::kind`].
pub mod column_kind {
    pub const INT16: u32 = 1;
    pub const INT32: u32 = 2;
    pub const STRING: u32 = 3;
    /// A stream column (`v0`): its values are stream names.
    pub const BINARY: u32 = 4;
}

/// [`ColumnRecord::flags`].
pub mod column_flags {
    pub const NULLABLE: u32 = 1;
    pub const PRIMARY_KEY: u32 = 2;
    pub const LOCALIZABLE: u32 = 4;
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::ROWS`]' input, followed by the table name.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RowsRequest {
        /// The first row, counted from 0 in the table's order.
        pub first: u32 = 0,
        /// The most rows to answer; 0 for as many as fit.
        pub max: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::ROWS`]' answer header.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RowsHeader {
        /// The table's rows.
        pub total: u32 = 0,
        /// The rows that follow.
        pub count: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// One value of a row.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ValueHeader {
        /// [`value_tag`].
        pub tag: u32 = 0,
        /// The integer (its bits), or the length of the string that
        /// follows.
        pub value: u32 = 4,
    }
}

/// [`ValueHeader::tag`].
pub mod value_tag {
    pub const NULL: u32 = 0;
    pub const INT: u32 = 1;
    pub const STRING: u32 = 2;
    /// A stream column's value: the string that follows is the stream's
    /// name (the table name and the row's primary keys, joined by `.`).
    pub const STREAM: u32 = 3;
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`op::PREPARE`]'s answer header, followed by the columns.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ViewHeader {
        /// The view's id within the package, from 1, never reused.
        pub view: u32 = 0,
        /// The `?` markers [`op::EXECUTE`] needs values for.
        pub markers: u32 = 4,
        /// The columns that follow.
        pub count: u32 = 8,
        /// 0; reserved.
        pub reserved: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::EXECUTE`]'s and [`op::INSERT`]'s input, followed by the values.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ExecuteRequest {
        pub view: u32 = 0,
        /// The values that follow; for `EXECUTE` the view's `markers`
        /// exactly.
        pub count: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`op::FETCH`]'s input.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FetchRequest {
        pub view: u32 = 0,
        /// The first row, counted from 0 in the view's order.
        pub first: u32 = 4,
        /// The most rows to answer; 0 for as many as fit.
        pub max: u32 = 8,
        /// 0; reserved.
        pub reserved: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::STREAM`]'s input, followed by the stream name.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Chunk {
        pub offset: u64 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::STREAM`]'s and [`op::FILE`]'s answer header, followed by the
    /// bytes from the requested offset.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ChunkHeader {
        /// The stream's or the file's whole size.
        pub total: u64 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`op::FILE`]'s input, followed by `cabinet_len` bytes of cabinet
    /// name and `key_len` bytes of File table key.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FileRequest {
        pub offset: u64 = 0,
        /// The NT handle of an external cabinet the guest opened, or 0
        /// when the cabinet is the package's stream of that name (Media
        /// `Cabinet` `#name`, without the `#`).
        pub cabinet_file: u64 = 8,
        /// The Media row's cabinet name: the stream name, or the external
        /// file's name. It names the host's cache of the cabinet's files.
        pub cabinet_len: u32 = 16,
        pub key_len: u32 = 20,
    }
}

/// The string at `at` of `bytes` (a `u32` length, then the bytes) and the
/// position after it; `None` if it runs past the end or is not UTF-8.
pub fn read_str(bytes: &[u8], at: usize) -> Option<(&str, usize)> {
    let len = u32::read_from(bytes.get(at..)?)? as usize;
    let start = at.checked_add(4)?;
    let end = start.checked_add(len)?;
    let s = core::str::from_utf8(bytes.get(start..end)?).ok()?;
    Some((s, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_read_with_their_length_and_refuse_overruns() {
        let out = [4, 0, 0, 0, b'F', b'i', b'l', b'e', 0, 0, 0, 0];
        assert_eq!(read_str(&out, 0), Some(("File", 8)));
        assert_eq!(read_str(&out, 8), Some(("", 12)));
        assert_eq!(read_str(&out, 12), None);
        assert_eq!(read_str(&out[..7], 0), None);
        assert_eq!(read_str(&[0xFF, 0xFF, 0xFF, 0xFF], 0), None);
        assert_eq!(read_str(&[1, 0, 0, 0, 0xFF], 0), None);
    }

    #[test]
    fn records_are_little_endian_at_their_offsets() {
        let mut b = [0u8; 24];
        FileRequest { offset: 0x0102, cabinet_file: 0x0304, cabinet_len: 5, key_len: 6 }.write_to(&mut b);
        assert_eq!(b[0..2], [0x02, 0x01]);
        assert_eq!(b[8..10], [0x04, 0x03]);
        assert_eq!((b[16], b[20]), (5, 6));
        assert_eq!(FileRequest::read_from(&b).unwrap().key_len, 6);
    }
}
