//! The dependency graph and the compiled-context writer (D313, D316).
//!
//! A [`Source`] owns the manifests: the root at index 0 and whatever its
//! `load` finds. [`roster`] parses the root, resolves dependencies
//! recursively and orders the assemblies; [`compile`] writes the blob
//! ([`crate::blob`]) into a caller's buffer, or only measures it.

use core::mem::size_of;

use nt_types::abi::{
    ActCtxDataDllRedirection, ActCtxDataDllRedirectionPathSegment, ActCtxDataWindowClassRedirection,
    CompatibilityContextElement, Guid, Plain,
};

use crate::Error;
use crate::blob::*;
use crate::schema::{self, Identity, Visitor};
use crate::xml;

/// Assemblies in one context (a bound of this crate; D316).
pub const MAX_ASSEMBLIES: usize = 64;
/// Dependencies one manifest may name.
pub const MAX_DEPENDENCIES: usize = 32;

/// A bounded string decoded from a raw attribute.
#[derive(Clone, Copy, Debug)]
pub struct Fixed<const N: usize> {
    b: [u8; N],
    n: usize,
}

impl<const N: usize> Default for Fixed<N> {
    fn default() -> Self {
        Fixed { b: [0; N], n: 0 }
    }
}

impl<const N: usize> Fixed<N> {
    fn of(raw: &str) -> Result<Self, Error> {
        let mut f = Self::default();
        for c in xml::chars(raw) {
            let mut t = [0u8; 4];
            let s = c.encode_utf8(&mut t);
            f.b.get_mut(f.n..f.n + s.len()).ok_or(Error::TooMany)?.copy_from_slice(s.as_bytes());
            f.n += s.len();
        }
        Ok(f)
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }
}

/// A dependency's identity, decoded and owned.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ident {
    pub name: Fixed<256>,
    pub kind: Fixed<32>,
    pub arch: Fixed<32>,
    pub token: Fixed<32>,
    pub language: Fixed<64>,
    /// `None` when absent or not `a.b.c.d`.
    pub version: Option<[u16; 4]>,
    pub optional: bool,
}

impl Ident {
    pub fn of(id: &Identity<'_>, optional: bool) -> Result<Self, Error> {
        Ok(Ident {
            name: Fixed::of(id.name)?,
            kind: Fixed::of(id.kind)?,
            arch: Fixed::of(id.arch)?,
            token: Fixed::of(id.token)?,
            language: Fixed::of(id.language)?,
            version: schema::parse_version(id.version),
            optional,
        })
    }

    /// `processorArchitecture` is `arch`, the process's own, or `*`, and
    /// `language` neutral (D316, D1153).
    pub fn is_neutral_for(&self, arch: &str) -> bool {
        let a = self.arch.as_str();
        let l = self.language.as_str();
        (a.eq_ignore_ascii_case(arch) || a == "*") && (l.is_empty() || l == "*" || l.eq_ignore_ascii_case("neutral"))
    }
}

/// Where the manifests come from.
pub trait Source {
    /// The decoded text of manifest `i`.
    fn text(&self, i: usize) -> &str;
    /// The DOS directory its files are in, without a trailing backslash.
    fn dir(&self, i: usize) -> &str;
    /// Where its manifest was read (a DOS path; the image for a resource).
    fn manifest_path(&self, i: usize) -> &str;
    /// [`ASM_ROOT`], [`ASM_STORE`] or [`ASM_PRIVATE`].
    fn flags(&self, i: usize) -> u32;
    /// Find the assembly `id` that manifest `from` depends on: its index
    /// (the same index for the same assembly), `None` if it is nowhere.
    fn load(&mut self, from: usize, id: &Ident) -> Result<Option<usize>, Error>;
}

/// The assemblies of a context in roster order, as source indices.
#[derive(Clone, Copy, Debug)]
pub struct Roster {
    pub src: [u16; MAX_ASSEMBLIES],
    pub n: usize,
}

struct Deps {
    list: [Ident; MAX_DEPENDENCIES],
    n: usize,
}

impl<'a> Visitor<'a> for Deps {
    fn dependency(&mut self, id: &Identity<'a>, optional: bool) -> Result<(), Error> {
        if self.n == MAX_DEPENDENCIES {
            return Err(Error::TooMany);
        }
        self.list[self.n] = Ident::of(id, optional)?;
        self.n += 1;
        Ok(())
    }
}

/// Parse the root and every assembly it needs, resolving each dependency
/// once.
pub fn roster(src: &mut impl Source) -> Result<Roster, Error> {
    let mut r = Roster { src: [0; MAX_ASSEMBLIES], n: 1 };
    let mut i = 0;
    while i < r.n {
        let at = r.src[i] as usize;
        let mut deps = Deps { list: [Ident::default(); MAX_DEPENDENCIES], n: 0 };
        schema::parse(src.text(at), &mut deps)?;
        for d in &deps.list[..deps.n] {
            match src.load(at, d)? {
                Some(idx) => {
                    if !r.src[..r.n].contains(&(idx as u16)) {
                        if r.n == MAX_ASSEMBLIES {
                            return Err(Error::TooMany);
                        }
                        r.src[r.n] = idx as u16;
                        r.n += 1;
                    }
                }
                None if d.optional => {}
                None => return Err(Error::MissingDependency),
            }
        }
        i += 1;
    }
    Ok(r)
}

/// Writes into a buffer that may be too small (or empty, to measure).
struct Out<'o> {
    buf: &'o mut [u8],
    heap: usize,
}

impl Out<'_> {
    fn put(&mut self, at: usize, bytes: &[u8]) {
        if let Some(d) = self.buf.get_mut(at..at + bytes.len()) {
            d.copy_from_slice(bytes);
        }
    }

    /// A record at `at`, whole, where the buffer has room for it.
    fn record<T: Plain>(&mut self, at: usize, v: &T) {
        if let Some(d) = self.buf.get_mut(at..at + T::SIZE) {
            v.write_to(d);
        }
    }

    fn align(&mut self) {
        self.heap = self.heap.next_multiple_of(4);
    }

    /// UTF-16 units, NUL-terminated, on the heap.
    fn units(&mut self, it: impl Iterator<Item = u16>) -> Str {
        self.align();
        let off = self.heap;
        for u in it {
            let h = self.heap;
            self.put(h, &u.to_le_bytes());
            self.heap += 2;
        }
        let len = self.heap - off;
        let h = self.heap;
        self.put(h, &[0, 0]);
        self.heap += 2;
        Str { off: off as u32, len: len as u32 }
    }

    fn raw(&mut self, raw: &str) -> Str {
        self.units(xml::units(raw))
    }

    fn plain(&mut self, s: &str) -> Str {
        self.units(s.encode_utf16())
    }

    fn bytes(&mut self, b: &[u8]) -> Str {
        self.align();
        let off = self.heap;
        self.put(off, b);
        self.heap += b.len();
        Str { off: off as u32, len: b.len() as u32 }
    }
}

#[derive(Default, Clone, Copy)]
struct Counts {
    n: [usize; SECTIONS],
}

/// One assembly's contribution, in one of two passes.
struct Pass<'a, 'p, 'o> {
    root: bool,
    roster: u32,
    dir: &'a str,
    version: [u16; 4],
    counts: &'p mut Counts,
    /// The start of each table when writing.
    out: Option<(&'p mut Out<'o>, [usize; SECTIONS])>,
    identity: Option<Identity<'a>>,
}

impl<'a, 'p, 'o> Visitor<'a> for Pass<'a, 'p, 'o> {
    fn identity(&mut self, id: &Identity<'a>) -> Result<(), Error> {
        self.identity = Some(*id);
        if let Some(v) = schema::parse_version(id.version) {
            self.version = v;
        }
        Ok(())
    }

    fn file(&mut self, name: &'a str) -> Result<(), Error> {
        let i = self.counts.n[S_DLL];
        self.counts.n[S_DLL] += 1;
        if let Some((out, cur)) = &mut self.out {
            let e = cur[S_DLL] + i * KEYED_SIZE;
            let key = out.raw(name);
            // The data: header, one path segment, the path.
            const HEAD: usize = size_of::<ActCtxDataDllRedirection>();
            out.align();
            let data = out.heap;
            out.heap += HEAD + size_of::<ActCtxDataDllRedirectionPathSegment>();
            let path = out.units(self.dir.encode_utf16().chain([b'\\' as u16]).chain(xml::units(name)));
            // `ulLength` is the entry's header, as Windows reports it (run
            // r1: 20); the segment and path follow it.
            let header = ActCtxDataDllRedirection {
                size: HEAD as u32,
                flags: 2, // the path includes the base name
                total_path_length: path.len,
                path_segment_count: 1,
                path_segment_offset: HEAD as u32,
            };
            out.record(data, &header);
            out.record(
                data + HEAD,
                &ActCtxDataDllRedirectionPathSegment { length: path.len, offset: path.off - data as u32 },
            );
            let data = Str { off: data as u32, len: HEAD as u32 };
            out.record(e, &KeyedRecord { key, roster: self.roster, data });
        }
        Ok(())
    }

    fn window_class(&mut self, file: &'a str, class: &'a str, versioned: bool) -> Result<(), Error> {
        let i = self.counts.n[S_CLASS];
        self.counts.n[S_CLASS] += 1;
        if let Some((out, cur)) = &mut self.out {
            let e = cur[S_CLASS] + i * KEYED_SIZE;
            let key = out.raw(class);
            out.align();
            let data = out.heap;
            out.heap += size_of::<ActCtxDataWindowClassRedirection>();
            let mut vbuf = [0u16; 32];
            let mut vn = 0;
            if versioned {
                for (k, part) in self.version.iter().enumerate() {
                    let mut t = [0u8; 5];
                    let mut tn = 0;
                    let mut x = *part;
                    loop {
                        t[tn] = b'0' + (x % 10) as u8;
                        tn += 1;
                        x /= 10;
                        if x == 0 {
                            break;
                        }
                    }
                    while tn > 0 {
                        tn -= 1;
                        vbuf[vn] = t[tn] as u16;
                        vn += 1;
                    }
                    vbuf[vn] = if k == 3 { b'!' } else { b'.' } as u16;
                    vn += 1;
                }
            }
            let name = out.units(vbuf[..vn].iter().copied().chain(xml::units(class)));
            let dll = out.raw(file);
            let data_len = (out.heap - data) as u32;
            let header = ActCtxDataWindowClassRedirection {
                size: size_of::<ActCtxDataWindowClassRedirection>() as u32,
                flags: 0,
                version_specific_class_name_length: name.len,
                version_specific_class_name_offset: name.off - data as u32,
                dll_name_length: dll.len,
                dll_name_offset: dll.off - data as u32,
            };
            out.record(data, &header);
            let data = Str { off: data as u32, len: data_len };
            out.record(e, &KeyedRecord { key, roster: self.roster, data });
        }
        Ok(())
    }

    fn com_class(&mut self, file: &'a str, clsid: [u8; 16], progid: &'a str, threading: &'a str) -> Result<(), Error> {
        let i = self.counts.n[S_COM];
        self.counts.n[S_COM] += 1;
        let model = if xml::value_is(threading, "Apartment", true) {
            1
        } else if xml::value_is(threading, "Free", true) {
            2
        } else if xml::value_is(threading, "Both", true) {
            3
        } else if xml::value_is(threading, "Neutral", true) {
            4
        } else {
            0
        };
        if let Some((out, cur)) = &mut self.out {
            let e = cur[S_COM] + i * COM_SIZE;
            let progid = out.raw(progid);
            let dll = out.raw(file);
            out.record(e, &ComRecord { clsid, roster: self.roster, threading_model: model, progid, dll });
        }
        if !progid.is_empty() {
            self.progid(clsid, progid)?;
        }
        Ok(())
    }

    fn progid(&mut self, clsid: [u8; 16], progid: &'a str) -> Result<(), Error> {
        let i = self.counts.n[S_PROGID];
        self.counts.n[S_PROGID] += 1;
        if let Some((out, cur)) = &mut self.out {
            let e = cur[S_PROGID] + i * KEYED_SIZE;
            let key = out.raw(progid);
            let data = out.bytes(&clsid);
            out.record(e, &KeyedRecord { key, roster: self.roster, data });
        }
        Ok(())
    }

    fn supported_os(&mut self, guid: [u8; 16]) -> Result<(), Error> {
        self.compat(guid, 1, 0);
        Ok(())
    }

    fn max_version_tested(&mut self, v: u64) -> Result<(), Error> {
        self.compat([0; 16], 3, v);
        Ok(())
    }

    fn setting(&mut self, ns: &'a str, name: &'a str, value: &'a str) -> Result<(), Error> {
        if !self.root {
            return Ok(());
        }
        let i = self.counts.n[S_SETTING];
        self.counts.n[S_SETTING] += 1;
        if let Some((out, cur)) = &mut self.out {
            let e = cur[S_SETTING] + i * SETTING_SIZE;
            let namespace = out.raw(ns);
            let name = out.raw(name);
            let value = out.raw(value);
            out.record(e, &SettingRecord { namespace, name, value });
        }
        Ok(())
    }

    fn run_level(&mut self, level: u32, ui_access: bool) -> Result<(), Error> {
        if !self.root || self.counts.n[S_RUNLEVEL] > 0 {
            return Ok(());
        }
        self.counts.n[S_RUNLEVEL] = 1;
        if let Some((out, cur)) = &mut self.out {
            out.record(cur[S_RUNLEVEL], &RunLevelRecord { level, ui_access: ui_access as u32 });
        }
        Ok(())
    }
}

impl Pass<'_, '_, '_> {
    fn compat(&mut self, guid: [u8; 16], kind: u32, mvt: u64) {
        if !self.root {
            return;
        }
        let i = self.counts.n[S_COMPAT];
        self.counts.n[S_COMPAT] += 1;
        if let Some((out, cur)) = &mut self.out {
            let e = cur[S_COMPAT] + i * COMPAT_SIZE;
            let element = CompatibilityContextElement {
                id: Guid::from_bytes(guid),
                kind,
                max_version_tested: mvt,
                ..CompatibilityContextElement::default()
            };
            out.record(e, &element);
        }
    }
}

/// `name,attr="value",...` with the attributes sorted, as Windows encodes
/// an identity (run r2).
fn encode_identity(out: &mut Out<'_>, id: &Identity<'_>) -> Str {
    let attrs = [
        ("language", id.language),
        ("processorArchitecture", id.arch),
        ("publicKeyToken", id.token),
        ("type", id.kind),
        ("version", id.version),
    ];
    let name = xml::units(id.name);
    let rest = attrs.into_iter().filter(|(_, v)| !v.is_empty()).flat_map(|(k, v)| {
        [b',' as u16]
            .into_iter()
            .chain(k.encode_utf16())
            .chain([b'=' as u16, b'"' as u16])
            .chain(xml::units(v))
            .chain([b'"' as u16])
    });
    out.units(name.chain(rest))
}

/// Write the compiled context of `r` into `buf`; returns its size. With a
/// buffer too small (or empty), nothing useful is written and
/// [`Error::Buffer`] is returned only when `buf` is nonempty, so an empty
/// buffer measures.
pub fn compile(src: &impl Source, r: &Roster, buf: &mut [u8]) -> Result<usize, Error> {
    // Pass 1: count every section's entries.
    let mut counts = Counts::default();
    for (k, &src_at) in r.src.iter().enumerate().take(r.n) {
        let at = src_at as usize;
        let mut p = Pass {
            root: k == 0,
            roster: k as u32 + 1,
            dir: src.dir(at),
            version: [0; 4],
            counts: &mut counts,
            out: None,
            identity: None,
        };
        schema::parse(src.text(at), &mut p)?;
    }
    counts.n[S_ASSEMBLY] = r.n;
    let mut tables = [0usize; SECTIONS];
    let mut at = HEADER;
    for ((t, n), size) in tables.iter_mut().zip(counts.n).zip(RECORD_SIZES) {
        *t = at;
        at += n * size;
    }
    let measuring = buf.is_empty();
    let mut out = Out { buf, heap: at };
    // Pass 2: write, counting again to place each entry.
    let mut again = Counts::default();
    for (k, &src_at) in r.src.iter().enumerate().take(r.n) {
        let at = src_at as usize;
        let text = src.text(at);
        let mut p = Pass {
            root: k == 0,
            roster: k as u32 + 1,
            dir: src.dir(at),
            version: [0; 4],
            counts: &mut again,
            out: Some((&mut out, tables)),
            identity: None,
        };
        schema::parse(text, &mut p)?;
        let (id, version) = (p.identity.unwrap_or_default(), p.version);
        let e = tables[S_ASSEMBLY] + k * ASSEMBLY_SIZE;
        let identity = encode_identity(&mut out, &id);
        let directory = out.plain(src.dir(at));
        let manifest = out.plain(src.manifest_path(at));
        let name = out.raw(id.name);
        let record = AssemblyRecord {
            flags: src.flags(at) | if k == 0 { ASM_ROOT } else { 0 },
            identity,
            directory,
            manifest,
            name,
            version: [(version[0] as u32) << 16 | version[1] as u32, (version[2] as u32) << 16 | version[3] as u32],
            _reserved: 0,
        };
        out.record(e, &record);
    }
    out.align();
    let total = out.heap;
    let header = Header {
        magic: MAGIC,
        version: VERSION,
        total: total as u32,
        sections: SECTIONS as u32,
        tables: core::array::from_fn(|s| SectionTable { off: tables[s] as u32, count: counts.n[s] as u32 }),
    };
    out.record(0, &header);
    if !measuring && total > out.buf.len() {
        return Err(Error::Buffer);
    }
    Ok(total)
}
