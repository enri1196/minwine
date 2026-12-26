//! The reader of "MSFT" type library files.

use alloc::vec::Vec;
use core::cell::Cell;

use com::hr::{TYPE_E_CANTLOADLIBRARY, TYPE_E_INVDATAREAD as BAD, TYPE_E_UNSUPFORMAT};
use com::variant::{Val, vt};

use super::{
    Alloc, Base, CodePage, Const, Custom, DEEPEST, Doc, Entry, Func, Guid, Import, Layer, Leaf, Library, Param, Pick,
    Place, Result, Shape, Target, Text, Type, Var, flag, kind, param, push, ty,
};

pub const SIGNATURE: u32 = u32::from_le_bytes(*b"MSFT");
/// The older format, of which nothing is known here.
const OLD: u32 = u32::from_le_bytes(*b"SLTG");
pub const VERSION: u32 = 0x1_0002;

/// The segments, in the order of the file's directory.
pub mod seg {
    pub const TYPES: usize = 0;
    pub const IMPORTS: usize = 1;
    pub const FILES: usize = 2;
    pub const REFERENCES: usize = 3;
    pub const GUID_HASH: usize = 4;
    pub const GUIDS: usize = 5;
    pub const NAME_HASH: usize = 6;
    pub const NAMES: usize = 7;
    pub const STRINGS: usize = 8;
    pub const SHAPES: usize = 9;
    pub const ARRAYS: usize = 10;
    pub const VALUES: usize = 11;
    pub const CUSTOM: usize = 12;
    pub const COUNT: usize = 15;
}

/// The lengths of the records, in words.
pub const HEAD: usize = 21;
pub const TYPE: usize = 25;
/// What follows a function's record: help context, help string, entry point,
/// two unknown words, the help string's number, custom data. A variable's
/// goes to the custom data and the number.
pub const FUNC_MORE: usize = 7;
pub const VAR_MORE: usize = 5;

/// Bits of the header's flags.
pub const HAS_HELP_FILE: u32 = 0x10;
pub const ALWAYS: u32 = 0x40;
pub const HAS_HELP_DLL: u32 = 0x100;
/// Bits of a function's kinds.
pub const PARAM_CUSTOM: u32 = 0x80;
pub const DEFAULTS: u32 = 0x1000;
pub const ORDINAL: u32 = 0x2000;
/// An import that is named by its GUID.
pub const BY_GUID: u32 = 0x1_0000;
pub const NONE: u32 = u32::MAX;
/// A value or a type that is in the word itself.
pub const HERE: u32 = 0x8000_0000;

fn opt(v: u32) -> Option<usize> {
    (v != NONE).then_some(v as usize)
}

fn halves(w: u32) -> [u16; 2] {
    [w as u16, (w >> 16) as u16]
}

/// The `N` words of `b` that begin at byte `at`.
fn words<const N: usize>(b: &[u8], at: usize) -> Result<[u32; N]> {
    let (all, _) = b.get(at..).ok_or(BAD)?.as_chunks::<4>();
    let mut out = [0; N];
    out.iter_mut().zip(all.get(..N).ok_or(BAD)?).for_each(|(o, &w)| *o = u32::from_le_bytes(w));
    Ok(out)
}

fn word(b: &[u8], at: usize) -> Result<u32> {
    words::<1>(b, at).map(|[w]| w)
}

fn scalar(t: u16, b: &[u8; 8]) -> Result<Val> {
    match Val::read(t, b).ok_or(BAD)? {
        // The oracle keeps only the low byte of a true one.
        Val::Bool(b) if b != 0 => Ok(Val::Bool(-1)),
        v => Ok(v),
    }
}

/// Whether `b` begins as a type library does.
pub fn is_library(b: &[u8]) -> bool {
    word(b, 0).is_ok_and(|w| w == SIGNATURE || w == OLD)
}

struct File<'a, A, C> {
    a: &'a A,
    page: &'a C,
    lcid: u32,
    b: &'a [u8],
    segments: [&'a [u8]; seg::COUNT],
    types: usize,
    pointer: u32,
    /// How much more the file may ask for: its parts can name each other's
    /// more than once, and a small file must not become a large library.
    left: Cell<usize>,
}

/// The type library in `b`.
pub fn read<A: Alloc, C: CodePage<A>>(a: &A, page: &C, b: &[u8]) -> Result<Library<A>> {
    match word(b, 0) {
        Ok(SIGNATURE) => {}
        Ok(OLD) => return Err(TYPE_E_UNSUPFORMAT),
        _ => return Err(TYPE_E_CANTLOADLIBRARY),
    }
    #[rustfmt::skip]
    let [
        _, version, guid, code_lcid, lcid, system, lib_version, flags, count, help, help_number, help_context,
        _, _, name, help_file, custom, ..
    ] = words::<HEAD>(b, 0)?;
    if version != VERSION {
        return Err(TYPE_E_UNSUPFORMAT);
    }
    let count = count as usize;
    let has_dll = system & HAS_HELP_DLL != 0;
    let after = size_of::<[u32; HEAD]>();
    let directory = count.checked_add(usize::from(has_dll)).and_then(|n| n.checked_mul(4)).ok_or(BAD)? + after;
    let mut segments = [&b[..0]; seg::COUNT];
    for (i, s) in segments.iter_mut().enumerate() {
        let [at, len, _, _] = words(b, directory.checked_add(16 * i).ok_or(BAD)?)?;
        if opt(at).is_some() && len != 0 {
            *s = b.get(at as usize..).and_then(|b| b.get(..len as usize)).ok_or(BAD)?;
        }
    }
    let mut l = Library::new(a, (system & 0xF) as u8);
    let f = File {
        a,
        page,
        lcid: code_lcid,
        b,
        segments,
        types: count,
        pointer: l.pointer(),
        left: Cell::new(b.len().saturating_mul(64).saturating_add(1 << 12)),
    };
    if segments[seg::TYPES].len() / size_of::<[u32; TYPE]>() < count {
        return Err(BAD);
    }
    l.name = f.name(name)?;
    l.guid = f.guid(guid)?;
    l.lcid = lcid;
    l.flags = flags as u16;
    l.version = halves(lib_version);
    l.doc = Doc { text: f.string(help)?, context: help_context, string: help_number };
    l.help_file = f.string(help_file)?;
    l.help_dll = if has_dll { f.string(word(b, after)?)? } else { None };
    l.custom = f.custom(custom)?;
    let imports = segments[seg::IMPORTS].as_chunks::<12>().0.len();
    for i in 0..imports {
        push(&mut l.imports, f.import(12 * i)?)?;
    }
    for i in 0..count {
        push(&mut l.types, f.type_info(i, imports)?)?;
    }
    Ok(l)
}

impl<A: Alloc, C: CodePage<A>> File<'_, A, C> {
    fn spend(&self, n: usize) -> Result<()> {
        self.left.set(self.left.get().checked_sub(n).ok_or(BAD)?);
        Ok(())
    }

    fn wide(&self, b: &[u8]) -> Result<Text<A>> {
        self.spend(b.len())?;
        self.page.wide(self.lcid, b)
    }

    fn name(&self, at: u32) -> Result<Option<Text<A>>> {
        let Some(at) = opt(at) else { return Ok(None) };
        let names = self.segments[seg::NAMES];
        let [_, _, len] = words(names, at)?;
        let text = names.get(at + 12..).and_then(|b| b.get(..usize::from(len as u8))).ok_or(BAD)?;
        self.wide(text).map(Some)
    }

    fn string(&self, at: u32) -> Result<Option<Text<A>>> {
        let Some(at) = opt(at) else { return Ok(None) };
        let b = self.segments[seg::STRINGS].get(at..).ok_or(BAD)?;
        let (len, b) = b.split_first_chunk::<2>().ok_or(BAD)?;
        self.wide(b.get(..u16::from_le_bytes(*len).into()).ok_or(BAD)?).map(Some)
    }

    fn guid(&self, at: u32) -> Result<Guid> {
        let Some(at) = opt(at) else { return Ok([0; 16]) };
        let b = self.segments[seg::GUIDS].get(at..).ok_or(BAD)?;
        b.first_chunk().copied().ok_or(BAD)
    }

    fn value(&self, v: u32) -> Result<Option<Const<A>>> {
        if v == NONE {
            return Ok(None);
        }
        if v & HERE != 0 {
            let [a, b, c, d] = (v & 0x03FF_FFFF).to_le_bytes();
            return scalar((v >> 26 & 0x1F) as u16, &[a, b, c, d, 0, 0, 0, 0]).map(|v| Some(Const::Val(v)));
        }
        let b = self.segments[seg::VALUES].get(v as usize..).ok_or(BAD)?;
        let (t, b) = b.split_first_chunk::<2>().ok_or(BAD)?;
        let t = u16::from_le_bytes(*t);
        Ok(Some(match t {
            vt::BSTR => {
                let (len, b) = b.split_first_chunk::<4>().ok_or(BAD)?;
                let len = u32::from_le_bytes(*len);
                // No text at all is an empty one.
                let len = if len == NONE { 0 } else { len as usize };
                Const::Text(self.wide(b.get(..len).ok_or(BAD)?)?)
            }
            // Values of eight bytes as the others are (inferred), and none of a
            // `DECIMAL`, which nothing we have writes.
            _ => {
                let n = com::variant::scalar_size(t).ok_or(TYPE_E_UNSUPFORMAT)?;
                let mut value = [0; 8];
                value[..n].copy_from_slice(b.get(..n).ok_or(BAD)?);
                Const::Val(scalar(t, &value)?)
            }
        }))
    }

    fn custom(&self, mut at: u32) -> Result<Vec<Custom<A>, A>> {
        let mut all = Vec::new_in(self.a.clone());
        while let Some(here) = opt(at) {
            self.spend(32)?;
            let [guid, value, next] = words(self.segments[seg::CUSTOM], here)?;
            if let Some(value) = self.value(value)? {
                push(&mut all, Custom { guid: self.guid(guid)?, value })?;
            }
            at = next;
        }
        // The last one given is the first in the file.
        all.reverse();
        Ok(all)
    }

    fn target(&self, href: u32) -> Result<Target> {
        let imports = self.segments[seg::IMPORTS].as_chunks::<12>().0.len();
        let (at, size, count) = match href & 3 {
            0 => (href, size_of::<[u32; TYPE]>(), self.types),
            1 => (href & !3, 12, imports),
            _ => return Err(BAD),
        };
        let at = at as usize;
        if !at.is_multiple_of(size) || at / size >= count {
            return Err(BAD);
        }
        Ok(if href & 1 == 0 { Target::Own(at / size) } else { Target::Import(at / size) })
    }

    fn shape(&self, mut v: u32) -> Result<Shape<A>> {
        let mut layers = Vec::new_in(self.a.clone());
        loop {
            if v & HERE != 0 {
                return Ok(Shape { layers, leaf: Leaf::Simple(v as u16) });
            }
            if layers.len() == DEEPEST {
                return Err(BAD);
            }
            self.spend(16)?;
            let [head, inner] = words(self.segments[seg::SHAPES], v as usize)?;
            v = inner;
            let layer = match head as u16 {
                ty::PTR => Layer::Ptr,
                ty::SAFEARRAY => Layer::SafeArray,
                ty::USERDEFINED => return Ok(Shape { layers, leaf: Leaf::Ref(self.target(inner)?) }),
                ty::CARRAY => {
                    let arrays = self.segments[seg::ARRAYS];
                    let [element, dims] = words(arrays, inner as usize)?;
                    let mut bounds = Vec::new_in(self.a.clone());
                    let [dims, _] = halves(dims);
                    self.spend(8 * usize::from(dims))?;
                    for i in 0..usize::from(dims) {
                        let [count, low] = words(arrays, inner as usize + 8 * (i + 1))?;
                        push(&mut bounds, (count, low as i32))?;
                    }
                    v = element;
                    Layer::Array(bounds)
                }
                _ => return Err(BAD),
            };
            push(&mut layers, layer)?;
        }
    }

    fn import(&self, at: usize) -> Result<Import<A>> {
        let [head, file, which] = words(self.segments[seg::IMPORTS], at)?;
        let files = self.segments[seg::FILES];
        let file = file as usize;
        let [library, lcid, version] = words(files, file)?;
        let rest = files.get(file + 12..).ok_or(BAD)?;
        let (len, rest) = rest.split_first_chunk::<2>().ok_or(BAD)?;
        let name = rest.get(..usize::from(u16::from_le_bytes(*len) >> 2)).ok_or(BAD)?;
        Ok(Import {
            library: self.guid(library)?,
            lcid,
            version: halves(version),
            file: self.wide(name)?,
            kind: (head >> 24) as u8,
            pick: if head & BY_GUID != 0 { Pick::Guid(self.guid(which)?) } else { Pick::Index(which) },
        })
    }

    fn type_info(&self, i: usize, imports: usize) -> Result<Type<A>> {
        #[rustfmt::skip]
        let [
            head, members, _, _, _, _, counts, _, _, _, _, guid, flags, name, version, doc, doc_number, doc_context,
            custom, sizes, size, data, ..
        ] = words::<TYPE>(self.segments[seg::TYPES], size_of::<[u32; TYPE]>() * i)?;
        self.spend(size_of::<Type<A>>())?;
        let mut t = Type::new(self.a, self.name(name)?.unwrap_or(Vec::new_in(self.a.clone())), head as u8 & 0xF);
        if t.kind > kind::UNION {
            return Err(BAD);
        }
        t.guid = self.guid(guid)?;
        t.flags = flags as u16;
        if t.flags & flag::DUAL != 0 && t.kind == kind::INTERFACE {
            t.kind = kind::DISPATCH;
        }
        t.version = halves(version);
        t.doc = Doc { text: self.string(doc)?, context: doc_context, string: doc_number };
        t.custom = self.custom(custom)?;
        t.size = size;
        t.align = (head >> 11 & 0x1F) as u16;
        let [bases, table] = halves(sizes);
        t.slots = table / self.pointer as u16;
        let [funcs, vars] = halves(counts);
        self.members(&mut t, members, funcs.into(), vars.into())?;
        let own = if t.kind == kind::INTERFACE || t.dual() { funcs } else { 0 };
        t.inherited = t.slots.saturating_sub(own);
        match t.kind {
            kind::ALIAS => t.alias = Some(self.shape(data)?),
            kind::MODULE => t.dll = self.string(data)?,
            kind::COCLASS => {
                let mut at = data;
                for _ in 0..bases {
                    self.spend(32)?;
                    let [href, flags, custom, next] = words(self.segments[seg::REFERENCES], opt(at).ok_or(BAD)?)?;
                    push(&mut t.bases, Base { target: self.target(href)?, flags, custom: self.custom(custom)? })?;
                    at = next;
                }
            }
            kind::INTERFACE | kind::DISPATCH if bases != 0 && data != NONE => {
                let base = Base { target: self.target(data)?, flags: 0, custom: Vec::new_in(self.a.clone()) };
                push(&mut t.bases, base)?;
            }
            _ => {}
        }
        debug_assert!(t.bases.iter().all(|b| !matches!(b.target, Target::Import(n) if n >= imports)));
        Ok(t)
    }

    fn members(&self, t: &mut Type<A>, table: u32, funcs: usize, vars: usize) -> Result<()> {
        let all = funcs + vars;
        if all == 0 {
            return Ok(());
        }
        let b = self.b.get(table as usize..).ok_or(BAD)?;
        let len = word(b, 0)? as usize;
        let b = b.get(4..).ok_or(BAD)?;
        let records = b.get(..len).ok_or(BAD)?;
        let lists = b.get(len..).and_then(|b| b.get(..12 * all)).ok_or(BAD)?;
        for i in 0..all {
            let id = word(lists, 4 * i)? as i32;
            let name = self.name(word(lists, 4 * (all + i))?)?;
            let record = records.get(word(lists, 4 * (2 * all + i))? as usize..).ok_or(BAD)?;
            let [size, _] = halves(word(record, 0)?);
            let record = record.get(..size.into()).ok_or(BAD)?;
            self.spend(size_of::<Func<A>>())?;
            if i < funcs {
                push(&mut t.funcs, self.func(record, id, name)?)?;
            } else {
                push(&mut t.vars, self.var(record, id, name)?)?;
            }
        }
        Ok(())
    }

    /// The first `N` words of what `b` has after a record's own words.
    fn more<const N: usize>(b: &[u8]) -> [u32; N] {
        let mut out = [NONE; N];
        out.iter_mut().zip(b.as_chunks().0).for_each(|(o, &w)| *o = u32::from_le_bytes(w));
        out
    }

    fn func(&self, b: &[u8], id: i32, name: Option<Text<A>>) -> Result<Func<A>> {
        let [_, result, flags, slot, kinds, counts] = words(b, 0)?;
        let [count, optional] = halves(counts);
        let n = usize::from(count);
        let columns = usize::from(kinds & PARAM_CUSTOM != 0) + usize::from(kinds & DEFAULTS != 0);
        let tail = 4 * n * (3 + columns);
        let start = b.len().checked_sub(tail).filter(|&s| s >= 24).ok_or(BAD)?;
        let (own, tail) = b.split_at(start);
        let [context, doc, entry, _, _, doc_number, custom] = Self::more::<FUNC_MORE>(&own[24..]);
        let given = |v: u32| if v == NONE { 0 } else { v };
        let mut params = Vec::new_in(self.a.clone());
        for i in 0..n {
            self.spend(size_of::<Param<A>>())?;
            let [shape, name, flags] = words(tail, 4 * (n * columns + 3 * i))?;
            let mut column = 0;
            let mut next = |there: u32| {
                if kinds & there == 0 {
                    return Ok(NONE);
                }
                column += 1;
                word(tail, 4 * (n * (column - 1) + i))
            };
            let custom = next(PARAM_CUSTOM)?;
            let default = next(DEFAULTS)?;
            let flags = flags as u16;
            let default = if flags & param::HAS_DEFAULT != 0 { self.value(default)? } else { None };
            push(
                &mut params,
                Param {
                    name: self.name(name)?,
                    shape: self.shape(shape)?,
                    flags,
                    default,
                    custom: self.custom(custom)?,
                },
            )?;
        }
        let entry = match opt(entry) {
            None => None,
            Some(_) if kinds & ORDINAL != 0 => Some(Entry::Ordinal(entry as u16)),
            Some(_) => self.string(entry)?.map(Entry::Name),
        };
        Ok(Func {
            name,
            id,
            kind: (kinds & 7) as u8,
            invoke: (kinds >> 3 & 0xF) as u8,
            conv: (kinds >> 8 & 0xF) as u8,
            flags: flags as u16,
            slot: halves(slot)[0] / self.pointer as u16,
            placed: false,
            optional: optional as i16,
            result: self.shape(result)?,
            params,
            doc: Doc { text: self.string(doc)?, context: given(context), string: given(doc_number) },
            entry,
            custom: self.custom(custom)?,
        })
    }

    fn var(&self, b: &[u8], id: i32, name: Option<Text<A>>) -> Result<Var<A>> {
        let [_, shape, flags, kinds, value] = words(b, 0)?;
        let [context, doc, _, custom, doc_number] = Self::more::<VAR_MORE>(&b[20..]);
        let given = |v: u32| if v == NONE { 0 } else { v };
        let kind = halves(kinds)[0] as u8 & 7;
        Ok(Var {
            name,
            id,
            kind,
            flags: flags as u16,
            shape: self.shape(shape)?,
            place: if kind == super::VAR_CONST { Place::Is(self.value(value)?.ok_or(BAD)?) } else { Place::At(value) },
            doc: Doc { text: self.string(doc)?, context: given(context), string: given(doc_number) },
            custom: self.custom(custom)?,
        })
    }
}
