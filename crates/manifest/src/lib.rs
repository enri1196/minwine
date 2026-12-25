//! Side-by-side manifests and compiled activation contexts (D313 to D316).
//!
//! `no_std`, no allocator, no `unsafe`: the host reads the exe's manifest
//! with it at process start (D314) and ntdll/kernelbase use it for
//! `CreateActCtx` (D315). The pieces:
//!
//! - [`text`]: the byte encodings Windows accepts (UTF-8, UTF-16 with a BOM);
//! - [`xml`]: a namespace-aware walk over `xmlparser`'s tokens with
//!   Windows' limits and refusals;
//! - [`schema`]: the manifest elements this crate understands, as
//!   [`schema::Visitor`] callbacks;
//! - [`compile`]: the dependency graph over a [`compile::Source`] and the
//!   writer of the compiled context;
//! - [`blob`]: reading a compiled context and its section lookups;
//! - [`policy`]: the version and ANSI code page a context selects;
//! - [`store`]: the built-in assembly store's manifests (D316);
//! - [`installed`]: the shared assemblies installers add to it (D1195).

#![no_std]

pub mod blob;
pub mod compile;
pub mod installed;
pub mod policy;
pub mod schema;
pub mod store;
pub mod text;
pub mod xml;

#[cfg(test)]
mod tests;

/// Why a manifest or a context was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not well-formed XML, a second root, an unbound prefix, a mismatched
    /// end tag.
    Malformed,
    /// A DTD or an entity declaration.
    Dtd,
    /// An entity reference other than the predefined ones and character
    /// references.
    Entity,
    /// The root is not asm.v1's `assembly`.
    Root,
    /// `manifestVersion` missing or not `1.0`.
    ManifestVersion,
    /// An element of the asm.v1 namespace the schema does not define.
    UnknownElement,
    /// A `supportedOS` or `clsid` that is not a GUID.
    BadGuid,
    /// Nesting deeper than [`xml::MAX_DEPTH`].
    TooDeep,
    /// More attributes on one element, namespace bindings, assemblies or
    /// dependencies than the bounds allow.
    TooMany,
    /// An empty file.
    Empty,
    /// More than [`text::MAX_SIZE`] bytes.
    TooBig,
    /// Bytes that are not valid UTF-8 or UTF-16.
    Encoding,
    /// A dependency that resolves nowhere.
    MissingDependency,
    /// The output buffer is too small (the sizing pass gives the size).
    Buffer,
    /// A compiled context that is not one.
    BadContext,
}

/// `ERROR_SXS_CANT_GEN_ACTCTX`.
pub const ERROR_SXS_CANT_GEN_ACTCTX: u32 = 14001;
/// `ERROR_SXS_MANIFEST_TOO_BIG`.
pub const ERROR_SXS_MANIFEST_TOO_BIG: u32 = 14105;
/// `ERROR_FILE_INVALID`.
pub const ERROR_FILE_INVALID: u32 = 1006;

impl Error {
    /// The Win32 error Windows reports for it (runs r1 to r3).
    pub fn win32(self) -> u32 {
        match self {
            Error::Empty => ERROR_FILE_INVALID,
            Error::TooBig => ERROR_SXS_MANIFEST_TOO_BIG,
            Error::Buffer => 122,
            _ => ERROR_SXS_CANT_GEN_ACTCTX,
        }
    }

    /// The NTSTATUS behind [`Error::win32`]: `STATUS_SXS_CANT_GEN_ACTCTX`,
    /// `STATUS_FILE_INVALID`, and for an oversized manifest the
    /// FACILITY_WIN32 form of 14105.
    pub fn status(self) -> u32 {
        match self {
            Error::Empty => 0xC000_0098,
            Error::TooBig => 0xC007_0000 | ERROR_SXS_MANIFEST_TOO_BIG,
            Error::Buffer => 0xC000_0023,
            _ => 0xC015_0002,
        }
    }
}
