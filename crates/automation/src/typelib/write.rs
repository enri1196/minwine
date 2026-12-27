//! The writer of "MSFT" type library files. The values here are those of the
//! files that Windows' own `ICreateTypeLib2` and midl made in native run r2
//! (52106714478, `m11_waves_tlb_probe` and `m11_waves_tlb_midl`). The words in
//! brackets name the libraries of that run which show a value. The tests read
//! each file of the run and compare what is written of it byte by byte.

use alloc::vec::Vec;

use com::hr;
use com::variant::{Val, vt};

use super::msft::{
    ALWAYS, BY_GUID, DEFAULTS, FUNC_MORE, HAS_HELP_DLL, HAS_HELP_FILE, HEAD, HERE, NONE, ORDINAL, PARAM_CUSTOM,
    SIGNATURE, TYPE, VAR_MORE, VERSION, seg,
};
use super::{
    Alloc, CodePage, Const, Custom, DECIMAL_NEG, Entry, Func, Guid, Layer, Leaf, Library, Pick, Place, Result, Shape,
    Target, Type, Var, append, copied, kind, param, push, same_name, standard, ty,
};
use crate::hash;

/// What the space after a text is filled with (name, string).
const FILL: u8 = 0x57;
/// How many lists the two tables have (library/nothing).
const GUID_BUCKETS: usize = 32;
const NAME_BUCKETS: usize = 128;
/// The locale whose code page the texts are in when the library has none
/// (library/lcid-0).
const ENGLISH: u32 = 0x409;
/// The owner of the library's own GUID, and of an imported library's
/// (library/guid, import/std-GUID).
const LIBRARY: u32 = -2i32 as u32;
const IMPORTED: u32 = 2;
/// A name's flags: of a type, of a constant or a module's function, of a
/// field. That of a type is `OF_CONSTANT` and one bit more (kind, constant,
/// layout, name/of-members).
const OF_TYPE: u8 = 0x38;
const OF_CONSTANT: u8 = 0x30;
const OF_FIELD: u8 = 0x10;
/// The upper half of a type's word for one that no `VARTYPE` says: something
/// with a type of the library inside, and anything else.
const OWN: u16 = 0x7FFF;
const OTHER: u16 = 0x7FFE;

type Words<A> = Vec<u32, A>;

struct File<'a, A: Alloc, C> {
    a: &'a A,
    page: &'a C,
    l: &'a Library<A>,
    lcid: u32,
    pointer: u32,
    segments: [Vec<u8, A>; seg::COUNT],
    guid_hash: [u32; GUID_BUCKETS],
    name_hash: [u32; NAME_BUCKETS],
    names: [u32; 2],
    /// The offsets of the strings and of the values there are.
    strings: Words<A>,
    values: Words<A>,
    /// How many of the imports have their record.
    imported: usize,
}

fn add<A: Alloc>(v: &mut Vec<u8, A>, words: &[u32]) -> Result<()> {
    words.iter().try_for_each(|w| append(v, &w.to_le_bytes()))
}

fn len(v: &[u8]) -> Result<u32> {
    u32::try_from(v.len()).ok().filter(|&n| n < HERE).ok_or(hr::TYPE_E_SIZETOOBIG)
}

/// Fill `v` up to a multiple of 4.
fn fill<A: Alloc>(v: &mut Vec<u8, A>) -> Result<()> {
    while !v.len().is_multiple_of(4) {
        push(v, FILL)?;
    }
    Ok(())
}

fn word(b: &[u8], at: u32) -> u32 {
    b.get(at as usize..).and_then(|b| b.first_chunk()).map_or(NONE, |w| u32::from_le_bytes(*w))
}

fn small(n: usize) -> Result<u16> {
    u16::try_from(n).map_err(|_| hr::TYPE_E_SIZETOOBIG)
}

fn pair(low: u16, high: u16) -> u32 {
    u32::from(low) | u32::from(high) << 16
}

fn push_all<A: Alloc>(lists: &mut [Words<A>; 3], words: [u32; 3]) -> Result<()> {
    lists.iter_mut().zip(words).try_for_each(|(l, w)| push(l, w))
}

/// The number of the library's type `i`.
fn own(i: usize) -> u32 {
    size_of::<[u32; TYPE]>() as u32 * i as u32
}

/// A type as the upper half of its word says it (simple/field-*).
fn stored(t: u16) -> u16 {
    match t {
        vt::INT => vt::I4,
        vt::UINT => vt::UI4,
        ty::VOID => 0,
        ty::LPSTR | ty::LPWSTR => OTHER,
        t => t,
    }
}

/// The same of a pointer to such a type (simple/pointer-*, type/*-ptr).
fn pointer_to(above: u16) -> u16 {
    match above {
        OWN => OWN,
        t if t & vt::BYREF != 0 => OTHER,
        t => vt::BYREF | t,
    }
}

/// And of a `SAFEARRAY` (simple/safearray-*, type/array-*). One of pointers is
/// in no file of the run (inferred).
fn array_of(above: u16) -> u16 {
    match above {
        OWN => OWN,
        t if t & (vt::BYREF | vt::ARRAY) != 0 => OTHER,
        t => vt::ARRAY | t,
    }
}

/// `l` as a file.
pub fn write<A: Alloc, C: CodePage<A>>(a: &A, page: &C, l: &Library<A>) -> Result<Vec<u8, A>> {
    let mut f = File {
        a,
        page,
        l,
        lcid: if l.lcid == 0 { ENGLISH } else { l.lcid },
        pointer: l.pointer(),
        segments: core::array::from_fn(|_| Vec::new_in(a.clone())),
        guid_hash: [NONE; GUID_BUCKETS],
        name_hash: [NONE; NAME_BUCKETS],
        names: [0; 2],
        strings: Vec::new_in(a.clone()),
        values: Vec::new_in(a.clone()),
        imported: 0,
    };
    let library = f.guid(&l.guid, LIBRARY)?;
    let name = f.name(l.name.as_deref(), None)?;
    let help = f.string(l.doc.text.as_deref())?;
    let help_file = f.string(l.help_file.as_deref())?;
    let help_dll = f.string(l.help_dll.as_deref())?;
    // Type by type. What a program adds to an earlier type after a later one
    // comes after it in Windows' files, too (library/dll-and-type,
    // guid/order-and-key): a library does not say it, and no reader can tell.
    let mut members = Vec::new_in(a.clone());
    for (i, t) in l.types.iter().enumerate() {
        f.type_info(i, t, &mut members)?;
    }
    while f.imported < l.imports.len() {
        f.next_import()?;
    }
    // `IDispatch` (function/get, import/std-IDispatch).
    let target = f.dispatch();
    let dispatch = target.map_or(Ok(NONE), |t| f.href(t))?;
    let custom = f.custom(&l.custom)?;
    for (at, bucket) in [(seg::GUID_HASH, &f.guid_hash[..]), (seg::NAME_HASH, &f.name_hash[..])] {
        add(&mut f.segments[at], bucket)?;
    }

    let count = small(l.types.len())?;
    let mut system = u32::from(l.system) | ALWAYS;
    system |= if help_file != NONE { HAS_HELP_FILE } else { 0 } | if help_dll != NONE { HAS_HELP_DLL } else { 0 };
    let [names, letters] = f.names;
    #[rustfmt::skip]
    let head: [u32; HEAD] = [
        SIGNATURE, VERSION, library, f.lcid, l.lcid, system, pair(l.version[0], l.version[1]), l.flags.into(),
        count.into(), help, l.doc.string, l.doc.context, names, letters, name, help_file, custom,
        GUID_BUCKETS as u32, NAME_BUCKETS as u32, dispatch, small(l.imports.len())?.into(),
    ];
    let mut out = Vec::new_in(a.clone());
    add(&mut out, &head)?;
    if help_dll != NONE {
        add(&mut out, &[help_dll])?;
    }
    for i in 0..u32::from(count) {
        add(&mut out, &[own(i as usize)])?;
    }
    // The order they are in, which is not the directory's (custom/library-too).
    #[rustfmt::skip]
    let order = [
        seg::TYPES, seg::GUID_HASH, seg::GUIDS, seg::REFERENCES, seg::IMPORTS, seg::FILES, seg::NAME_HASH, seg::NAMES,
        seg::STRINGS, seg::SHAPES, seg::ARRAYS, seg::VALUES, seg::CUSTOM,
    ];
    // (library/nothing)
    let mut directory = [[NONE, 0, NONE, 0xF]; seg::COUNT];
    let mut at = len(&out)? + size_of_val(&directory) as u32;
    for s in order {
        let n = len(&f.segments[s])?;
        if n != 0 {
            directory[s] = [at, n, NONE, 0xF];
        }
        at = at.checked_add(n).filter(|&n| n < HERE).ok_or(hr::TYPE_E_SIZETOOBIG)?;
    }
    add(&mut out, directory.as_flattened())?;
    // Only now is it known where the members are.
    let (types, _) = f.segments[seg::TYPES].as_chunks_mut::<{ size_of::<[u32; TYPE]>() }>();
    for t in types {
        let [_, _, _, _, a, b, c, d, ..] = t;
        let mut place = [*a, *b, *c, *d];
        place = (u32::from_le_bytes(place) + at).to_le_bytes();
        [*a, *b, *c, *d] = place;
    }
    for s in order {
        append(&mut out, &f.segments[s])?;
    }
    append(&mut out, &members)?;
    len(&out)?;
    Ok(out)
}

impl<A: Alloc, C: CodePage<A>> File<'_, A, C> {
    fn guid(&mut self, g: &Guid, owner: u32) -> Result<u32> {
        if *g == [0; 16] {
            return Ok(NONE);
        }
        // (guid/bit-0 to guid/same-sum)
        let bucket = g.as_chunks().0.iter().fold(0, |h, &w| h ^ u16::from_le_bytes(w));
        let bucket = usize::from(bucket) % GUID_BUCKETS;
        let all = &mut self.segments[seg::GUIDS];
        let mut at = self.guid_hash[bucket];
        while at != NONE {
            if all[at as usize..].starts_with(g) {
                return Ok(at);
            }
            at = word(all, at + 20);
        }
        at = len(all)?;
        append(all, g)?;
        add(all, &[owner, self.guid_hash[bucket]])?;
        self.guid_hash[bucket] = at;
        Ok(at)
    }

    /// The place of a name, and to which type it belongs with which flags: a
    /// library's own and a parameter's do not (parameter/in).
    fn name(&mut self, name: Option<&[u16]>, of: Option<(u32, u8)>) -> Result<u32> {
        let Some(name) = name else { return Ok(NONE) };
        let text = self.page.narrow(self.lcid, name)?;
        // The length has one byte. What does not fit is in the flags
        // (name/260-letters).
        let size = small(text.len())?;
        let hash = hash::of_name(self.lcid, text.iter().copied()) as u16;
        let bucket = usize::from(hash) % NAME_BUCKETS;
        let all = &mut self.segments[seg::NAMES];
        let mut at = self.name_hash[bucket];
        while at != NONE {
            // An owner, the next of its list, its length, flags and hash, and
            // the text.
            let there = all.get_mut(at as usize..).and_then(|b| b.split_first_chunk_mut::<12>());
            let Some((head, rest)) = there else { return Err(hr::TYPE_E_INVALIDSTATE) };
            let [first, next, [letters, has, ..]] = head.as_chunks_mut::<4>().0 else {
                return Err(hr::TYPE_E_INVALIDSTATE);
            };
            // The letters' case makes no other name (name/other-case).
            if *letters == size as u8
                && let Some(t) = rest.get(..text.len())
                && same_name(&self.page.wide(self.lcid, t)?, name)
            {
                if let Some((owner, flags)) = of {
                    let before = u32::from_le_bytes(*first);
                    *has |= flags;
                    // Of two types it is no field's any more; the first keeps
                    // it, unless it is the other's own name (name/one-for-all,
                    // name/member-first). That a name nobody has is taken over
                    // is inferred.
                    if before != owner && before != NONE {
                        *has &= !OF_FIELD;
                    }
                    if before == NONE || flags == OF_TYPE {
                        *first = owner.to_le_bytes();
                    }
                }
                return Ok(at);
            }
            at = u32::from_le_bytes(*next);
        }
        at = len(all)?;
        let (owner, flags) = of.unwrap_or((NONE, 0));
        add(all, &[owner, self.name_hash[bucket], pair(size | u16::from(flags) << 8, hash)])?;
        append(all, &text)?;
        fill(all)?;
        self.name_hash[bucket] = at;
        let [names, letters] = &mut self.names;
        *names += 1;
        *letters = letters.checked_add(len(&text)?).ok_or(hr::TYPE_E_SIZETOOBIG)?;
        Ok(at)
    }

    /// An empty text is none (string/0).
    fn string(&mut self, s: Option<&[u16]>) -> Result<u32> {
        let Some(s) = s.filter(|s| !s.is_empty()) else { return Ok(NONE) };
        let text = self.page.narrow(self.lcid, s)?;
        let mut entry = copied(self.a, &small(text.len())?.to_le_bytes())?;
        append(&mut entry, &text)?;
        // Two words at least (string/1 to string/6).
        while entry.len() < 8 {
            push(&mut entry, FILL)?;
        }
        fill(&mut entry)?;
        Self::shared(&mut self.segments[seg::STRINGS], &mut self.strings, &entry)
    }

    /// The place of `entry`, one of those that begin at `starts`: the same is
    /// there once (string/same, constant/text-9-twice).
    fn shared(all: &mut Vec<u8, A>, starts: &mut Words<A>, entry: &[u8]) -> Result<u32> {
        if let Some(&at) = starts.iter().find(|&&at| all[at as usize..].starts_with(entry)) {
            return Ok(at);
        }
        let at = len(all)?;
        append(all, entry)?;
        push(starts, at)?;
        Ok(at)
    }

    /// The record of the first import that has none.
    fn next_import(&mut self) -> Result<()> {
        let (i, l) = (self.imported, self.l);
        let t = l.imports.get(i).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?;
        self.imported += 1;
        let library = self.guid(&t.library, IMPORTED)?;
        let name = self.page.narrow(self.lcid, &t.file)?;
        let mut entry = Vec::new_in(self.a.clone());
        add(&mut entry, &[library, t.lcid, pair(t.version[0], t.version[1])])?;
        // The two low bits are the system that this library is for
        // (import/std-GUID for win32 and win64).
        let size = name.len().checked_mul(4).ok_or(hr::TYPE_E_SIZETOOBIG)?;
        append(&mut entry, &(small(size)? | u16::from(self.l.system & 3)).to_le_bytes())?;
        append(&mut entry, &name)?;
        fill(&mut entry)?;
        // The same library before: one of its imports says where.
        let (infos, _) = self.segments[seg::IMPORTS].as_chunks::<12>();
        let files = &self.segments[seg::FILES];
        let there = infos.iter().map(|i| word(i, 4)).find(|&at| files[at as usize..].starts_with(&entry));
        let file = match there {
            Some(at) => at,
            None => {
                let at = len(files)?;
                append(&mut self.segments[seg::FILES], &entry)?;
                at
            }
        };
        let (how, which) = match t.pick {
            Pick::Guid(g) => (BY_GUID, self.guid(&g, (12 * i as u32) | 1)?),
            Pick::Index(n) => (0, n),
        };
        add(&mut self.segments[seg::IMPORTS], &[u32::from(t.kind) << 24 | how | u32::from(small(i)?), file, which])
    }

    /// The number of a type; an import gets its record first.
    fn href(&mut self, t: Target) -> Result<u32> {
        match t {
            Target::Own(i) => Ok(own(i)),
            Target::Import(i) => {
                while self.imported <= i {
                    self.next_import()?;
                }
                Ok((12 * i as u32) | 1)
            }
        }
    }

    /// Where `IDispatch` is, of which the file's head says it.
    fn dispatch(&self) -> Option<Target> {
        let import = self.l.imports.iter().position(|i| i.pick == Pick::Guid(standard::DISPATCH));
        // In stdole2 itself it is one of its own (inferred).
        let own = || self.l.types.iter().position(|t| t.guid == standard::DISPATCH);
        import.map(Target::Import).or_else(|| own().map(Target::Own))
    }

    fn value(&mut self, v: Option<&Const<A>>) -> Result<u32> {
        let mut entry = Vec::new_in(self.a.clone());
        match v {
            None => return Ok(NONE),
            // (constant/text-null)
            Some(Const::NoText) => {
                append(&mut entry, &vt::BSTR.to_le_bytes())?;
                append(&mut entry, &NONE.to_le_bytes())?;
            }
            Some(Const::Text(t)) => {
                let text = self.page.narrow(self.lcid, t)?;
                append(&mut entry, &vt::BSTR.to_le_bytes())?;
                append(&mut entry, &len(&text)?.to_le_bytes())?;
                append(&mut entry, &text)?;
            }
            // (constant/decimal-large)
            Some(Const::Val(Val::Dec(d))) => {
                append(&mut entry, &vt::DECIMAL.to_le_bytes())?;
                append(&mut entry, &[d.scale, if d.neg { DECIMAL_NEG } else { 0 }])?;
                append(&mut entry, &((d.mant >> 64) as u32).to_le_bytes())?;
                append(&mut entry, &(d.mant as u64).to_le_bytes())?;
            }
            Some(Const::Val(v)) => {
                let bits = match *v {
                    Val::Int(i, _) => i as u64,
                    Val::R4(x) => x.to_bits().into(),
                    Val::R8(x) | Val::Date(x) => x.to_bits(),
                    Val::Cy(i) => i as u64,
                    Val::Bool(b) => u64::from(b as u16),
                    Val::Error(e) => e.into(),
                    Val::Empty | Val::Null | Val::Dec(_) => return Err(hr::DISP_E_BADVARTYPE),
                };
                let t = v.vartype();
                let n = com::variant::scalar_size(t).ok_or(hr::DISP_E_BADVARTYPE)?;
                let bits = if n == 8 { bits } else { bits & ((1 << (8 * n)) - 1) };
                // (constant/i4-26-bits, constant/i8-small)
                if n < 8 && bits < 1 << 26 {
                    return Ok(HERE | u32::from(t) << 26 | bits as u32);
                }
                append(&mut entry, &t.to_le_bytes())?;
                append(&mut entry, &bits.to_le_bytes()[..n])?;
            }
        }
        fill(&mut entry)?;
        Self::shared(&mut self.segments[seg::VALUES], &mut self.values, &entry)
    }

    fn custom(&mut self, all: &[Custom<A>]) -> Result<u32> {
        let mut next = NONE;
        for c in all {
            let entry = [self.guid(&c.guid, NONE)?, self.value(Some(&c.value))?, next];
            next = len(&self.segments[seg::CUSTOM])?;
            add(&mut self.segments[seg::CUSTOM], &entry)?;
        }
        Ok(next)
    }

    fn shape(&mut self, s: &Shape<A>) -> Result<u32> {
        let (mut v, mut above) = match s.leaf {
            Leaf::Simple(t) => (HERE | pair(t, stored(t)), stored(t)),
            Leaf::Ref(t) => {
                let kind = match t {
                    Target::Own(i) => self.l.types.get(i).map(|t| t.kind),
                    Target::Import(i) => self.l.imports.get(i).map(|i| i.kind),
                };
                // An enumeration is a number (type/enum, midl's imports).
                let above = if kind == Some(kind::ENUM) { vt::I4 } else { OWN };
                let href = self.href(t)?;
                (self.entry(ty::USERDEFINED, above, href)?, above)
            }
        };
        for layer in s.layers.iter().rev() {
            (v, above) = match layer {
                Layer::Ptr => (self.entry(ty::PTR, pointer_to(above), v)?, pointer_to(above)),
                Layer::SafeArray => (self.entry(ty::SAFEARRAY, array_of(above), v)?, array_of(above)),
                Layer::Array(bounds) => {
                    let dims = small(bounds.len())?;
                    let mut entry = Vec::new_in(self.a.clone());
                    add(&mut entry, &[v, pair(dims, dims.checked_mul(8).ok_or(hr::TYPE_E_SIZETOOBIG)?)])?;
                    for &(count, low) in bounds {
                        add(&mut entry, &[count, low as u32])?;
                    }
                    let at = len(&self.segments[seg::ARRAYS])?;
                    append(&mut self.segments[seg::ARRAYS], &entry)?;
                    (self.entry(ty::CARRAY, OTHER, at)?, OTHER)
                }
            };
        }
        Ok(v)
    }

    fn entry(&mut self, t: u16, above: u16, inner: u32) -> Result<u32> {
        let mut entry = [0; 8];
        let (head, rest) = entry.split_at_mut(4);
        head.copy_from_slice(&pair(t, above).to_le_bytes());
        rest.copy_from_slice(&inner.to_le_bytes());
        let all = &mut self.segments[seg::SHAPES];
        if let Some(i) = all.as_chunks::<8>().0.iter().position(|e| *e == entry) {
            return Ok(8 * i as u32);
        }
        let at = len(all)?;
        append(all, &entry)?;
        Ok(at)
    }

    fn type_info(&mut self, i: usize, t: &Type<A>, members: &mut Vec<u8, A>) -> Result<()> {
        let href = own(i);
        let name = self.name(Some(&t.name), Some((href, OF_TYPE)))?;
        let guid = self.guid(&t.guid, href)?;
        let mut data = [NONE, 0];
        let mut slots = t.slots;
        match t.kind {
            kind::ALIAS => {
                if let Some(s) = &t.alias {
                    // Of an array midl has 0x14 in the second word, for two
                    // dimensions: once in the run, and what it is is not known.
                    data[0] = self.shape(s)?;
                }
            }
            kind::MODULE => data[0] = self.string(t.dll.as_deref())?,
            // Each names the next, which follows it (midl's class).
            kind::COCLASS if !t.bases.is_empty() => {
                let first = len(&self.segments[seg::REFERENCES])?;
                for (n, b) in t.bases.iter().enumerate() {
                    let next = if n + 1 < t.bases.len() { first + 16 * (n as u32 + 1) } else { NONE };
                    let entry = [self.href(b.target)?, b.flags, self.custom(&b.custom)?, next];
                    add(&mut self.segments[seg::REFERENCES], &entry)?;
                }
                data[0] = first;
            }
            // `IDispatch` under a dispinterface is not named, only counted
            // (function/dispatch); its table is that of its own functions. How
            // a file has another interface that one stands for, no file of the
            // run shows.
            kind::DISPATCH if !t.dual() => {
                if t.bases.len() > 1 || t.bases.first().is_some_and(|b| Some(b.target) != self.dispatch()) {
                    return Err(hr::TYPE_E_UNSUPFORMAT);
                }
                for b in &t.bases {
                    self.href(b.target)?;
                }
                slots = small(t.funcs.len())?;
            }
            kind::INTERFACE | kind::DISPATCH => {
                if t.bases.len() > 1 {
                    return Err(hr::TYPE_E_UNSUPFORMAT);
                }
                let base = t.bases.first().map_or(Ok(NONE), |b| self.href(b.target))?;
                data = [base, pair(t.depth, t.inherited)];
            }
            _ => {}
        }
        let (pack, align) = (u32::from(t.pack.min(0x1F)), u32::from(t.align.min(0x1F)));
        let dual = if t.dual() { 0x10 } else { 0 };
        let doc = self.string(t.doc.text.as_deref())?;
        let custom = self.custom(&t.custom)?;
        let table = u32::from(slots).checked_mul(self.pointer).and_then(|n| u16::try_from(n).ok());
        // Words 2 to 5, 7 to 10, 23 and 24, and the bit 0x20 are what is always
        // there (kind).
        #[rustfmt::skip]
        let words: [u32; TYPE] = [
            u32::from(t.kind) | dual | 0x20 | pack << 6 | align << 11 | u32::from(small(i)?) << 16,
            len(members)?, 0, 0, 3, 0, pair(small(t.funcs.len())?, small(t.vars.len())?), 0, 0, 0, 0,
            guid, t.flags.into(), name, pair(t.version[0], t.version[1]), doc, t.doc.string, t.doc.context, custom,
            pair(small(t.bases.len())?, table.ok_or(hr::TYPE_E_SIZETOOBIG)?), t.size, data[0], data[1], 0, NONE,
        ];
        add(&mut self.segments[seg::TYPES], &words)?;
        if t.funcs.is_empty() && t.vars.is_empty() {
            return Ok(());
        }
        let mut records = Vec::new_in(self.a.clone());
        let mut lists: [Words<A>; 3] = core::array::from_fn(|_| Vec::new_in(self.a.clone()));
        let of = match t.kind {
            kind::ENUM | kind::MODULE => (href, OF_CONSTANT),
            kind::RECORD | kind::UNION => (href, OF_FIELD),
            _ => (href, 0),
        };
        for (i, m) in t.funcs.iter().enumerate() {
            let name = self.name(m.name.as_deref(), Some(of))?;
            push_all(&mut lists, [m.id as u32, name, len(&records)?])?;
            // The next function with the same number, or the first, or itself
            // (function/get-and-put; of three it is inferred).
            let n = t.funcs.len();
            let next = (i + 1..n).chain(0..i).find(|&k| t.funcs[k].id == m.id).unwrap_or(i);
            self.func(i, small(next)?, m, &mut records)?;
        }
        for (i, m) in t.vars.iter().enumerate() {
            let name = self.name(m.name.as_deref(), Some(of))?;
            push_all(&mut lists, [m.id as u32, name, len(&records)?])?;
            // They are counted after the functions (function/dispatch-both).
            self.var(t.funcs.len() + i, m, &mut records)?;
        }
        let size = len(&records)?;
        add(members, &[size])?;
        append(members, &records)?;
        lists.iter().try_for_each(|l| add(members, l))
    }

    /// `b` without what it says by not being there.
    fn trim(b: &[u32], none: &[u32]) -> usize {
        b.iter().zip(none).rposition(|(b, n)| b != n).map_or(0, |i| i + 1)
    }

    fn func(&mut self, i: usize, next: u16, m: &Func<A>, out: &mut Vec<u8, A>) -> Result<()> {
        let (entry, ordinal) = match &m.entry {
            None => (NONE, 0),
            Some(Entry::Ordinal(n)) => (u32::from(*n), ORDINAL),
            Some(Entry::Name(n)) => (self.string(Some(n))?, 0),
        };
        let doc = self.string(m.doc.text.as_deref())?;
        let own = self.custom(&m.custom)?;
        // The fourth and the fifth are never set (function, entry, midl's
        // entries and member-help).
        let more: [u32; FUNC_MORE] = [m.doc.context, doc, entry, NONE, NONE, m.doc.string, own];
        let said = Self::trim(&more, &[0, NONE, NONE, NONE, NONE, 0, NONE]);
        let mut customs: Words<A> = Vec::new_in(self.a.clone());
        let mut defaults: Words<A> = Vec::new_in(self.a.clone());
        let mut params: Words<A> = Vec::new_in(self.a.clone());
        // What a FUNCDESC of 32 bits takes with all it points at (function,
        // parameter).
        let mut memory = 0x34 + 0x10 * m.params.len() + self.shape_memory(&m.result);
        for p in &m.params {
            push(&mut customs, self.custom(&p.custom)?)?;
            push(&mut defaults, self.value(p.default.as_ref())?)?;
            let name = self.name(p.name.as_deref(), None)?;
            append(&mut params, &[self.shape(&p.shape)?, name, p.flags.into()])?;
            memory += self.shape_memory(&p.shape) + if p.default.is_some() { 0x18 } else { 0 };
        }
        let mut kinds = u32::from(m.kind & 7) | u32::from(m.invoke & 0xF) << 3 | u32::from(m.conv & 0xF) << 8 | ordinal;
        // With any custom data all the words are there (custom/function,
        // custom/parameter-0).
        let more = if customs.iter().any(|&c| c != NONE) || own != NONE {
            kinds |= PARAM_CUSTOM;
            &more[..]
        } else {
            customs.clear();
            &more[..said]
        };
        if defaults.iter().any(|&d| d != NONE) {
            kinds |= DEFAULTS;
        } else {
            defaults.clear();
        }
        // How many of the parameters the caller of `Invoke` does not give
        // (parameter/retval, parameter/lcid-and-retval).
        let hidden = m.params.iter().filter(|p| p.flags & (param::RETVAL | param::LCID) != 0).count();
        kinds |= (hidden.min(3) as u32) << 14 | u32::from(next) << 16;
        let slot = u32::from(m.slot).checked_mul(self.pointer).and_then(|n| u16::try_from(n).ok());
        let head = [
            self.shape(&m.result)?,
            m.flags.into(),
            // The lowest bit says that the place was given (function/slot-5).
            pair(slot.ok_or(hr::TYPE_E_SIZETOOBIG)? | u16::from(m.placed), small(memory)?),
            kinds,
            pair(small(m.params.len())?, m.optional as u16),
        ];
        self.record(i, &[&head, more, &customs, &defaults, &params], out)
    }

    fn shape_memory(&self, s: &Shape<A>) -> usize {
        let of = |l: &Layer<A>| if let Layer::Array(b) = l { 12 + 8 * b.len() } else { 8 };
        s.layers.iter().map(of).sum()
    }

    fn var(&mut self, i: usize, m: &Var<A>, out: &mut Vec<u8, A>) -> Result<()> {
        let doc = self.string(m.doc.text.as_deref())?;
        // (layout/enum, custom/variable)
        let more: [u32; VAR_MORE] = [m.doc.context, doc, NONE, self.custom(&m.custom)?, m.doc.string];
        let more = &more[..Self::trim(&more, &[0, NONE, NONE, NONE, 0])];
        let (value, extra) = match &m.place {
            Place::At(n) => (*n, 0),
            Place::Is(v) => (self.value(Some(v))?, 0x10),
        };
        // (constant, layout)
        let memory = small(0x24 + extra + self.shape_memory(&m.shape))?;
        let head = [self.shape(&m.shape)?, m.flags.into(), pair(m.kind.into(), memory), value];
        self.record(i, &[&head, more], out)
    }

    fn record(&self, i: usize, parts: &[&[u32]], out: &mut Vec<u8, A>) -> Result<()> {
        let size = 4 * parts.iter().fold(1, |n, p| n + p.len());
        add(out, &[pair(small(size)?, small(i)?)])?;
        parts.iter().try_for_each(|p| add(out, p))
    }
}
