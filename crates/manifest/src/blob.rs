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

use crate::Error;

pub const MAGIC: u32 = u32::from_le_bytes(*b"mwAC");
pub const VERSION: u32 = 1;
pub const SECTIONS: usize = 8;
pub const HEADER: usize = 16 + 8 * SECTIONS;

/// Assemblies, in roster order (the root is roster index 1): flags,
/// identity, directory, manifest path, name (offset and length each), the
/// version as `a << 16 | b`, `c << 16 | d`, and one reserved word.
pub const S_ASSEMBLY: usize = 0;
pub const ASSEMBLY_SIZE: usize = 48;
/// The root's compatibility elements, 32 bytes each as Windows returns
/// them: GUID, type (1 `supportedOS`, 3 `maxversiontested`), padding,
/// `MaxVersionTested`.
pub const S_COMPAT: usize = 1;
pub const COMPAT_SIZE: usize = 32;
/// The root's settings: namespace, name, value.
pub const S_SETTING: usize = 2;
pub const SETTING_SIZE: usize = 24;
/// The root's run level: level, UI access.
pub const S_RUNLEVEL: usize = 3;
pub const RUNLEVEL_SIZE: usize = 8;
/// Keyed sections: key, roster index, data (offset and length).
pub const S_DLL: usize = 4;
pub const S_CLASS: usize = 5;
pub const KEYED_SIZE: usize = 20;
/// COM servers: CLSID, roster index, threading model, ProgID, DLL name.
pub const S_COM: usize = 6;
pub const COM_SIZE: usize = 40;
/// ProgIDs: key, roster index, data (the CLSID).
pub const S_PROGID: usize = 7;

/// Assembly flags.
pub const ASM_ROOT: u32 = 1;
pub const ASM_STORE: u32 = 2;
pub const ASM_PRIVATE: u32 = 4;

/// `ACTIVATION_CONTEXT_SECTION_*`.
pub const SECTION_DLL_REDIRECTION: u32 = 2;
pub const SECTION_WINDOW_CLASS_REDIRECTION: u32 = 3;
pub const SECTION_COM_SERVER_REDIRECTION: u32 = 4;
pub const SECTION_COM_PROGID_REDIRECTION: u32 = 7;

/// A string in the blob: offset and length in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Str {
    pub off: u32,
    pub len: u32,
}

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

fn rd(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

impl<'b> Blob<'b> {
    /// Check the header and that every table and string it names is inside.
    pub fn new(b: &'b [u8]) -> Result<Self, Error> {
        if b.len() < HEADER || rd(b, 0) != MAGIC || rd(b, 4) != VERSION || rd(b, 12) as usize != SECTIONS {
            return Err(Error::BadContext);
        }
        let total = rd(b, 8) as usize;
        if total > b.len() || total < HEADER {
            return Err(Error::BadContext);
        }
        let b = &b[..total];
        let blob = Blob(b);
        let sizes =
            [ASSEMBLY_SIZE, COMPAT_SIZE, SETTING_SIZE, RUNLEVEL_SIZE, KEYED_SIZE, KEYED_SIZE, COM_SIZE, KEYED_SIZE];
        for (s, &size) in sizes.iter().enumerate() {
            let (off, n) = blob.table(s);
            let end =
                (n as usize).checked_mul(size).and_then(|x| x.checked_add(off as usize)).ok_or(Error::BadContext)?;
            if end > total || (n > 0 && (off as usize) < HEADER) {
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
            let e = blob.entry(S_SETTING, i, SETTING_SIZE);
            if !(0..3).all(|k| ok(blob.str_at(e + 8 * k))) {
                return Err(Error::BadContext);
            }
        }
        for s in [S_DLL, S_CLASS, S_PROGID] {
            for i in 0..blob.count(s) {
                let e = blob.entry(s, i, KEYED_SIZE);
                if !ok(blob.str_at(e)) || !ok(blob.str_at(e + 12)) {
                    return Err(Error::BadContext);
                }
            }
        }
        for i in 0..blob.count(S_COM) {
            let e = blob.entry(S_COM, i, COM_SIZE);
            if !ok(blob.str_at(e + 24)) || !ok(blob.str_at(e + 32)) {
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

    fn u32(&self, at: usize) -> u32 {
        rd(self.0, at)
    }

    fn table(&self, s: usize) -> (u32, u32) {
        (self.u32(16 + 8 * s), self.u32(20 + 8 * s))
    }

    pub fn count(&self, s: usize) -> usize {
        self.table(s).1 as usize
    }

    fn entry(&self, s: usize, i: usize, size: usize) -> usize {
        self.table(s).0 as usize + i * size
    }

    fn str_at(&self, at: usize) -> Str {
        Str { off: self.u32(at), len: self.u32(at + 4) }
    }

    /// The UTF-16 units of `s`.
    pub fn units(&self, s: Str) -> impl Iterator<Item = u16> + Clone + 'b {
        let b = &self.0[s.off as usize..(s.off + s.len) as usize];
        b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))
    }

    pub fn assembly(&self, i: usize) -> Assembly {
        let e = self.entry(S_ASSEMBLY, i, ASSEMBLY_SIZE);
        let v0 = self.u32(e + 36);
        let v1 = self.u32(e + 40);
        Assembly {
            flags: self.u32(e),
            identity: self.str_at(e + 4),
            directory: self.str_at(e + 12),
            manifest: self.str_at(e + 20),
            name: self.str_at(e + 28),
            version: [(v0 >> 16) as u16, v0 as u16, (v1 >> 16) as u16, v1 as u16],
        }
    }

    /// The compatibility entries' bytes (32 each).
    pub fn compat(&self) -> &'b [u8] {
        let (off, n) = self.table(S_COMPAT);
        &self.0[off as usize..off as usize + n as usize * COMPAT_SIZE]
    }

    /// The root's run level and UI access (0, 0 without one).
    pub fn run_level(&self) -> (u32, u32) {
        if self.count(S_RUNLEVEL) == 0 {
            return (0, 0);
        }
        let e = self.entry(S_RUNLEVEL, 0, RUNLEVEL_SIZE);
        (self.u32(e), self.u32(e + 4))
    }

    /// The value of setting `name` in namespace `ns` (exact match).
    pub fn setting(&self, ns: &[u16], name: &[u16]) -> Option<Str> {
        (0..self.count(S_SETTING)).find_map(|i| {
            let e = self.entry(S_SETTING, i, SETTING_SIZE);
            let eq = |s: Str, w: &[u16]| self.units(s).eq(w.iter().copied());
            (eq(self.str_at(e), ns) && eq(self.str_at(e + 8), name)).then(|| self.str_at(e + 16))
        })
    }

    fn section_range(&self, s: usize, size: usize) -> Str {
        let (off, n) = self.table(s);
        Str { off, len: n * size as u32 }
    }

    /// Look `key` up in keyed section `s` ([`S_DLL`], [`S_CLASS`],
    /// [`S_PROGID`]), folding case as Windows does.
    pub fn find(&self, s: usize, key: impl Iterator<Item = u16> + Clone) -> Option<Found> {
        let up = rtl::case::upcase;
        (0..self.count(s)).find_map(|i| {
            let e = self.entry(s, i, KEYED_SIZE);
            let k = self.str_at(e);
            let same = self.units(k).map(up).eq(key.clone().map(up));
            same.then(|| Found {
                data: self.str_at(e + 12),
                roster: self.u32(e + 8),
                section: self.section_range(s, KEYED_SIZE),
            })
        })
    }

    /// Look a CLSID up in the COM server section; the data is the entry.
    pub fn find_com(&self, clsid: &[u8; 16]) -> Option<Found> {
        (0..self.count(S_COM)).find_map(|i| {
            let e = self.entry(S_COM, i, COM_SIZE);
            (self.0[e..e + 16] == clsid[..]).then(|| Found {
                data: Str { off: e as u32, len: COM_SIZE as u32 },
                roster: self.u32(e + 16),
                section: self.section_range(S_COM, COM_SIZE),
            })
        })
    }

    /// A [`Blob::find_com`] answer's threading model (0 none, 1 Apartment,
    /// 2 Free, 3 Both, 4 Neutral), ProgID and DLL file name (D319).
    pub fn com_entry(&self, f: &Found) -> (u32, Str, Str) {
        let e = f.data.off as usize;
        (self.u32(e + 20), self.str_at(e + 24), self.str_at(e + 32))
    }

    /// The DLL redirection's full path for a [`S_DLL`] answer.
    pub fn dll_path(&self, f: &Found) -> Str {
        // data: Size, Flags, TotalPathLength, PathSegmentCount,
        // PathSegmentOffset (20), then one segment at 20 (Length, Offset
        // from data), then the path.
        let d = f.data.off as usize;
        Str { off: f.data.off + self.u32(d + 24), len: self.u32(d + 20) }
    }
}
