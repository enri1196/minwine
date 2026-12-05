//! The compiled context (D313): minwine's own format, little-endian.
//!
//! ```text
//! 0   magic "mwAC"        4  version (1)      8  total size
//! 12  section count (SECTIONS)
//! 16  per section: offset of its entry table, entry count
//! ```
//!
//! Strings are UTF-16 with a terminating NUL that their lengths (in bytes)
//! leave out; offsets count from the start of the blob. The DLL and window
//! class entries' `data` has the layout Windows returns as `lpData` from
//! `FindActCtxSectionString`.
//!
//! Each record is a struct (D708), written by [`crate::compile`] and read
//! here with `Plain` from bytes [`Blob::new`] has checked (D688 rule 12).

use core::mem::size_of;

use nt_types::abi::{
    ActCtxDataDllRedirection, ActCtxDataDllRedirectionPathSegment, CompatibilityContextElement, Plain,
};

use crate::Error;

pub const MAGIC: u32 = u32::from_le_bytes(*b"mwAC");
pub const VERSION: u32 = 1;
pub const SECTIONS: usize = 8;
pub const HEADER: usize = size_of::<Header>();

/// Assemblies, in roster order (the root is roster index 1):
/// [`AssemblyRecord`]s.
pub const S_ASSEMBLY: usize = 0;
pub const ASSEMBLY_SIZE: usize = size_of::<AssemblyRecord>();
/// The root's compatibility elements, as Windows returns them
/// ([`CompatibilityContextElement`]).
pub const S_COMPAT: usize = 1;
pub const COMPAT_SIZE: usize = size_of::<CompatibilityContextElement>();
/// The root's settings: [`SettingRecord`]s.
pub const S_SETTING: usize = 2;
pub const SETTING_SIZE: usize = size_of::<SettingRecord>();
/// The root's run level: one [`RunLevelRecord`].
pub const S_RUNLEVEL: usize = 3;
pub const RUNLEVEL_SIZE: usize = size_of::<RunLevelRecord>();
/// Keyed sections: [`KeyedRecord`]s.
pub const S_DLL: usize = 4;
pub const S_CLASS: usize = 5;
pub const KEYED_SIZE: usize = size_of::<KeyedRecord>();
/// COM servers: [`ComRecord`]s.
pub const S_COM: usize = 6;
pub const COM_SIZE: usize = size_of::<ComRecord>();
/// ProgIDs: [`KeyedRecord`]s whose data is the CLSID.
pub const S_PROGID: usize = 7;

/// Each section's record size, by section index.
pub const RECORD_SIZES: [usize; SECTIONS] =
    [ASSEMBLY_SIZE, COMPAT_SIZE, SETTING_SIZE, RUNLEVEL_SIZE, KEYED_SIZE, KEYED_SIZE, COM_SIZE, KEYED_SIZE];

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// A string or data range in the blob: offset and length in bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Str {
        pub off: u32 = 0,
        pub len: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// A section's entry table: its offset and entry count.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SectionTable {
        pub off: u32 = 0,
        pub count: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 80, no_padding, plain)]
    /// The blob's header (D708). Before: `compile` wrote, and `Blob` and
    /// ntdll's `copy_blob` read, the words at 0, 4, 8, 12 and `16 + 8 * s`,
    /// `20 + 8 * s`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Header {
        pub magic: u32 = 0,
        pub version: u32 = 4,
        pub total: u32 = 8,
        pub sections: u32 = 12,
        pub tables: [SectionTable; SECTIONS] = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 48, no_padding, plain)]
    /// One assembly (D708). Before: `compile` at `e + 4` to `e + 44`,
    /// `Blob::assembly` at `e + 4` to `e + 40`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AssemblyRecord {
        /// `ASM_*`.
        pub flags: u32 = 0,
        pub identity: Str = 4,
        pub directory: Str = 12,
        pub manifest: Str = 20,
        pub name: Str = 28,
        /// `a << 16 | b`, then `c << 16 | d`.
        pub version: [u32; 2] = 36,
        /// Reserved; zero.
        pub _reserved: u32 = 44,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// One setting of the root (D708): namespace, name, value.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SettingRecord {
        pub namespace: Str = 0,
        pub name: Str = 8,
        pub value: Str = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// The root's run level (D708).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RunLevelRecord {
        pub level: u32 = 0,
        pub ui_access: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// An entry of a keyed section (DLLs, window classes, ProgIDs; D708):
    /// the key, the roster index, the `lpData` range.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyedRecord {
        pub key: Str = 0,
        pub roster: u32 = 8,
        pub data: Str = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// A COM server (D708, D319): the CLSID, the roster index, the
    /// threading model, the ProgID and the DLL name.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ComRecord {
        pub clsid: [u8; 16] = 0,
        pub roster: u32 = 16,
        /// 0 none, 1 Apartment, 2 Free, 3 Both, 4 Neutral.
        pub threading_model: u32 = 20,
        pub progid: Str = 24,
        pub dll: Str = 32,
    }
}

/// Assembly flags.
pub const ASM_ROOT: u32 = 1;
pub const ASM_STORE: u32 = 2;
pub const ASM_PRIVATE: u32 = 4;

/// `ACTIVATION_CONTEXT_SECTION_*`.
pub const SECTION_DLL_REDIRECTION: u32 = 2;
pub const SECTION_WINDOW_CLASS_REDIRECTION: u32 = 3;
pub const SECTION_COM_SERVER_REDIRECTION: u32 = 4;
pub const SECTION_COM_PROGID_REDIRECTION: u32 = 7;

/// One assembly of a context.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Assembly {
    pub flags: u32,
    pub identity: Str,
    pub directory: Str,
    pub manifest: Str,
    pub name: Str,
    pub version: [u16; 4],
}

/// A keyed section's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// Offset and length of `lpData` in the blob.
    pub data: Str,
    /// `ulAssemblyRosterIndex`.
    pub roster: u32,
    /// The section table's offset and total length, for
    /// `lpSectionBase`/`ulSectionTotalLength`.
    pub section: Str,
}

/// A validated compiled context.
#[derive(Clone, Copy, Debug)]
pub struct Blob<'b>(&'b [u8]);

/// The record at `at` in `b`, or all zero where `b` ends first.
fn rec<T: Plain + Default>(b: &[u8], at: usize) -> T {
    b.get(at..).and_then(T::read_from).unwrap_or_default()
}

impl<'b> Blob<'b> {
    /// Check the header and that every table and string it names is inside.
    pub fn new(b: &'b [u8]) -> Result<Self, Error> {
        let h = Header::read_from(b).ok_or(Error::BadContext)?;
        if h.magic != MAGIC || h.version != VERSION || h.sections as usize != SECTIONS {
            return Err(Error::BadContext);
        }
        let total = h.total as usize;
        if total > b.len() || total < HEADER {
            return Err(Error::BadContext);
        }
        let b = &b[..total];
        let blob = Blob(b);
        for (t, size) in h.tables.into_iter().zip(RECORD_SIZES) {
            let end = (t.count as usize)
                .checked_mul(size)
                .and_then(|x| x.checked_add(t.off as usize))
                .ok_or(Error::BadContext)?;
            if end > total || (t.count > 0 && (t.off as usize) < HEADER) {
                return Err(Error::BadContext);
            }
        }
        // Every string and data range a table names.
        let ok = |s: Str| (s.off as usize).checked_add(s.len as usize).is_some_and(|e| e <= total);
        for i in 0..blob.count(S_ASSEMBLY) {
            let a = blob.assembly(i);
            if ![a.identity, a.directory, a.manifest, a.name].into_iter().all(ok) {
                return Err(Error::BadContext);
            }
        }
        for i in 0..blob.count(S_SETTING) {
            let e: SettingRecord = blob.record(S_SETTING, i);
            if ![e.namespace, e.name, e.value].into_iter().all(ok) {
                return Err(Error::BadContext);
            }
        }
        for s in [S_DLL, S_CLASS, S_PROGID] {
            for i in 0..blob.count(s) {
                let e: KeyedRecord = blob.record(s, i);
                if !ok(e.key) || !ok(e.data) {
                    return Err(Error::BadContext);
                }
            }
        }
        for i in 0..blob.count(S_COM) {
            let e: ComRecord = blob.record(S_COM, i);
            if !ok(e.progid) || !ok(e.dll) {
                return Err(Error::BadContext);
            }
        }
        Ok(blob)
    }

    pub fn bytes(&self) -> &'b [u8] {
        self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn table(&self, s: usize) -> SectionTable {
        rec::<Header>(self.0, 0).tables[s]
    }

    pub fn count(&self, s: usize) -> usize {
        self.table(s).count as usize
    }

    fn entry(&self, s: usize, i: usize) -> usize {
        self.table(s).off as usize + i * RECORD_SIZES[s]
    }

    /// Record `i` of section `s`.
    fn record<T: Plain + Default>(&self, s: usize, i: usize) -> T {
        rec(self.0, self.entry(s, i))
    }

    /// The UTF-16 units of `s`.
    pub fn units(&self, s: Str) -> impl Iterator<Item = u16> + Clone + 'b {
        let b = &self.0[s.off as usize..(s.off + s.len) as usize];
        b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c))
    }

    pub fn assembly(&self, i: usize) -> Assembly {
        let e: AssemblyRecord = self.record(S_ASSEMBLY, i);
        let [v0, v1] = e.version;
        Assembly {
            flags: e.flags,
            identity: e.identity,
            directory: e.directory,
            manifest: e.manifest,
            name: e.name,
            version: [(v0 >> 16) as u16, v0 as u16, (v1 >> 16) as u16, v1 as u16],
        }
    }

    /// The compatibility entries' bytes (32 each).
    pub fn compat(&self) -> &'b [u8] {
        let t = self.table(S_COMPAT);
        &self.0[t.off as usize..t.off as usize + t.count as usize * COMPAT_SIZE]
    }

    /// The compatibility entries.
    pub fn compat_elements(&self) -> impl Iterator<Item = CompatibilityContextElement> + 'b {
        let blob = *self;
        (0..self.count(S_COMPAT)).map(move |i| blob.record(S_COMPAT, i))
    }

    /// The root's run level and UI access (0, 0 without one).
    pub fn run_level(&self) -> (u32, u32) {
        if self.count(S_RUNLEVEL) == 0 {
            return (0, 0);
        }
        let e: RunLevelRecord = self.record(S_RUNLEVEL, 0);
        (e.level, e.ui_access)
    }

    /// The value of setting `name` in namespace `ns` (exact match).
    pub fn setting(&self, ns: &[u16], name: &[u16]) -> Option<Str> {
        (0..self.count(S_SETTING)).find_map(|i| {
            let e: SettingRecord = self.record(S_SETTING, i);
            let eq = |s: Str, w: &[u16]| self.units(s).eq(w.iter().copied());
            (eq(e.namespace, ns) && eq(e.name, name)).then_some(e.value)
        })
    }

    fn section_range(&self, s: usize) -> Str {
        let t = self.table(s);
        Str { off: t.off, len: t.count * RECORD_SIZES[s] as u32 }
    }

    /// Look `key` up in keyed section `s` ([`S_DLL`], [`S_CLASS`],
    /// [`S_PROGID`]), folding case as Windows does.
    pub fn find(&self, s: usize, key: impl Iterator<Item = u16> + Clone) -> Option<Found> {
        let up = rtl::case::upcase;
        (0..self.count(s)).find_map(|i| {
            let e: KeyedRecord = self.record(s, i);
            let same = self.units(e.key).map(up).eq(key.clone().map(up));
            same.then(|| Found { data: e.data, roster: e.roster, section: self.section_range(s) })
        })
    }

    /// Look a CLSID up in the COM server section; the data is the entry.
    pub fn find_com(&self, clsid: &[u8; 16]) -> Option<Found> {
        (0..self.count(S_COM)).find_map(|i| {
            let e: ComRecord = self.record(S_COM, i);
            (e.clsid == *clsid).then(|| Found {
                data: Str { off: self.entry(S_COM, i) as u32, len: COM_SIZE as u32 },
                roster: e.roster,
                section: self.section_range(S_COM),
            })
        })
    }

    /// A [`Blob::find_com`] answer's threading model (0 none, 1 Apartment,
    /// 2 Free, 3 Both, 4 Neutral), ProgID and DLL file name (D319).
    pub fn com_entry(&self, f: &Found) -> (u32, Str, Str) {
        let e: ComRecord = rec(self.0, f.data.off as usize);
        (e.threading_model, e.progid, e.dll)
    }

    /// The DLL redirection's full path for a [`S_DLL`] answer: its data is
    /// the redirection header, one path segment at the header's segment
    /// offset (20), then the path.
    pub fn dll_path(&self, f: &Found) -> Str {
        let d = f.data.off as usize;
        let segment: ActCtxDataDllRedirectionPathSegment = rec(self.0, d + size_of::<ActCtxDataDllRedirection>());
        Str { off: f.data.off + segment.offset, len: segment.length }
    }
}
