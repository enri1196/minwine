//! The writer of "MSFT" type library files: records as the oracle's
//! `ICreateTypeLib2` and llvm-mingw's widl write them. Words whose
//! meaning is not known are what those two write.

use alloc::vec::Vec;

use com::hr;
use com::variant::{Val, vt};

use super::msft::{
    ALWAYS, BY_GUID, DEFAULTS, FUNC_MORE, HAS_HELP_DLL, HAS_HELP_FILE, HEAD, HERE, NONE, ORDINAL, PARAM_CUSTOM,
    SIGNATURE, TYPE, VAR_MORE, VERSION, seg,
};
use super::{
    Alloc, CodePage, Const, Custom, Entry, Func, Guid, Import, Layer, Leaf, Library, Pick, Place, Result, Shape,
    Target, Type, Var, append, copied, kind, param, push, ty,
};
use crate::hash;

/// What the space after a text is filled with.
const FILL: u8 = 0x57;
const GUID_BUCKETS: usize = 32;
const NAME_BUCKETS: usize = 128;
/// The locale whose code page the texts are in when the library has none.
const ENGLISH: u32 = 0x409;
/// The owner of a library's GUIDs.
const LIBRARY: u32 = -2i32 as u32;
const IMPORTED: u32 = 2;
/// A name's flags: of a type, of a constant or a module's function, of a
/// field.
const OF_TYPE: u8 = 0x38;
const OF_CONSTANT: u8 = 0x30;
const OF_FIELD: u8 = 0x10;

type Words<A> = Vec<u32, A>;

struct File<'a, A: Alloc, C> {
    a: &'a A,
    page: &'a C,
    lcid: u32,
    pointer: u32,
    segments: [Vec<u8, A>; seg::COUNT],
    guid_hash: [u32; GUID_BUCKETS],
    name_hash: [u32; NAME_BUCKETS],
    names: [u32; 2],
    /// The offsets of the strings there are.
    strings: Words<A>,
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

/// A type as the upper half of a type's word says it.
fn stored(t: u16) -> u16 {
    match t {
        vt::INT => vt::I4,
        vt::UINT => vt::UI4,
        ty::VOID => 0,
        ty::LPSTR | ty::LPWSTR => 0x7FFE,
        t => t,
    }
}

/// `l` as a file.
pub fn write<A: Alloc, C: CodePage<A>>(a: &A, page: &C, l: &Library<A>) -> Result<Vec<u8, A>> {
    let mut f = File {
        a,
        page,
        lcid: if l.lcid == 0 { ENGLISH } else { l.lcid },
        pointer: l.pointer(),
        segments: core::array::from_fn(|_| Vec::new_in(a.clone())),
        guid_hash: [NONE; GUID_BUCKETS],
        name_hash: [NONE; NAME_BUCKETS],
        names: [0; 2],
        strings: Vec::new_in(a.clone()),
    };
    let library = f.guid(&l.guid, LIBRARY)?;
    let name = f.name(l.name.as_deref(), None)?;
    let help = f.string(l.doc.text.as_deref())?;
    let help_file = f.string(l.help_file.as_deref())?;
    let help_dll = f.string(l.help_dll.as_deref())?;
    let mut dispatch = NONE;
    for (i, import) in l.imports.iter().enumerate() {
        if import.pick == Pick::Guid(com::guid::ole(0x0002_0400)) {
            dispatch = f.href(Target::Import(i));
        }
        f.import(i, import)?;
    }
    // The types first, so that every name of one has its owner.
    let mut heads = Vec::new_in(a.clone());
    for (i, t) in l.types.iter().enumerate() {
        let href = size_of::<[u32; TYPE]>() as u32 * i as u32;
        push(&mut heads, [f.name(Some(&t.name), Some((href, OF_TYPE)))?, f.guid(&t.guid, href)?])?;
    }
    let mut members = Vec::new_in(a.clone());
    for (i, (t, head)) in l.types.iter().zip(&heads).enumerate() {
        f.type_info(i, t, *head, &mut members)?;
    }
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
        add(&mut out, &[size_of::<[u32; TYPE]>() as u32 * i])?;
    }
    // The order they are in, which is not the directory's.
    #[rustfmt::skip]
    let order = [
        seg::TYPES, seg::GUID_HASH, seg::GUIDS, seg::REFERENCES, seg::IMPORTS, seg::FILES, seg::NAME_HASH, seg::NAMES,
        seg::STRINGS, seg::SHAPES, seg::ARRAYS, seg::VALUES, seg::CUSTOM,
    ];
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

    /// The place of a name. A type owns its name.
    fn name(&mut self, name: Option<&[u16]>, of: Option<(u32, u8)>) -> Result<u32> {
        let Some(name) = name else { return Ok(NONE) };
        let text = self.page.narrow(self.lcid, name)?;
        let size = u8::try_from(text.len()).map_err(|_| hr::TYPE_E_SIZETOOBIG)?;
        let hash = hash::of_name(self.lcid, text.iter().copied()) as u16;
        let (owner, flags) = of.unwrap_or((NONE, 0));
        let bucket = &mut self.name_hash[usize::from(hash) % NAME_BUCKETS];
        let all = &mut self.segments[seg::NAMES];
        let mut at = *bucket;
        while at != NONE {
            let there = &mut all[at as usize..];
            if word(there, 8) as u8 == size && there[12..].starts_with(&text) {
                // Who has the name first keeps it; only its flags add up.
                there[9] |= flags & !(OF_TYPE & !OF_CONSTANT);
                return Ok(at);
            }
            at = word(there, 4);
        }
        at = len(all)?;
        let [low, high] = hash.to_le_bytes();
        add(all, &[owner, *bucket, u32::from_le_bytes([size, flags, low, high])])?;
        append(all, &text)?;
        fill(all)?;
        *bucket = at;
        let [names, letters] = &mut self.names;
        *names += 1;
        *letters += u32::from(size);
        Ok(at)
    }

    fn string(&mut self, s: Option<&[u16]>) -> Result<u32> {
        let Some(s) = s else { return Ok(NONE) };
        let text = self.page.narrow(self.lcid, s)?;
        let mut entry = copied(self.a, &small(text.len())?.to_le_bytes())?;
        append(&mut entry, &text)?;
        fill(&mut entry)?;
        while entry.len() < 8 {
            push(&mut entry, FILL)?;
        }
        let all = &mut self.segments[seg::STRINGS];
        if let Some(&at) = self.strings.iter().find(|&&at| all[at as usize..].starts_with(&entry)) {
            return Ok(at);
        }
        let at = len(all)?;
        append(all, &entry)?;
        push(&mut self.strings, at)?;
        Ok(at)
    }

    fn import(&mut self, i: usize, t: &Import<A>) -> Result<()> {
        let library = self.guid(&t.library, IMPORTED)?;
        let name = self.page.narrow(self.lcid, &t.file)?;
        let mut entry = Vec::new_in(self.a.clone());
        add(&mut entry, &[library, t.lcid, pair(t.version[0], t.version[1])])?;
        append(&mut entry, &(small(4 * name.len())? | 1).to_le_bytes())?;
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
            Pick::Guid(g) => (BY_GUID, self.guid(&g, self.href(Target::Import(i)))?),
            Pick::Index(n) => (0, n),
        };
        add(&mut self.segments[seg::IMPORTS], &[u32::from(t.kind) << 24 | how | u32::from(small(i)?), file, which])
    }

    fn href(&self, t: Target) -> u32 {
        match t {
            Target::Own(i) => (size_of::<[u32; TYPE]>() * i) as u32,
            Target::Import(i) => (12 * i) as u32 | 1,
        }
    }

    fn value(&mut self, v: Option<&Const<A>>) -> Result<u32> {
        let mut entry = Vec::new_in(self.a.clone());
        match v {
            None => return Ok(NONE),
            Some(Const::Text(t)) => {
                let text = self.page.narrow(self.lcid, t)?;
                append(&mut entry, &vt::BSTR.to_le_bytes())?;
                append(&mut entry, &u32::try_from(text.len()).map_err(|_| hr::TYPE_E_SIZETOOBIG)?.to_le_bytes())?;
                append(&mut entry, &text)?;
            }
            Some(Const::Val(v)) => {
                let bits = match *v {
                    Val::Empty | Val::Null => 0,
                    Val::Int(i, _) => i as u64,
                    Val::R4(x) => x.to_bits().into(),
                    Val::R8(x) | Val::Date(x) => x.to_bits(),
                    Val::Cy(i) => i as u64,
                    Val::Bool(b) => u64::from(b as u16),
                    Val::Error(e) => e.into(),
                    // Not seen in any file.
                    Val::Dec(_) => return Err(hr::TYPE_E_UNSUPFORMAT),
                };
                let t = match v.vartype() {
                    vt::INT => vt::I4,
                    vt::UINT => vt::UI4,
                    t => t,
                };
                let n = com::variant::scalar_size(t).unwrap_or(0);
                let bits = if n == 8 { bits } else { bits & ((1 << (8 * n)) - 1) };
                if n < 8 && bits < 1 << 26 {
                    return Ok(HERE | u32::from(t) << 26 | bits as u32);
                }
                append(&mut entry, &t.to_le_bytes())?;
                append(&mut entry, &bits.to_le_bytes()[..n])?;
            }
        }
        fill(&mut entry)?;
        let all = &mut self.segments[seg::VALUES];
        let at = len(all)?;
        append(all, &entry)?;
        Ok(at)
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
        let (mut v, mut inner) = match s.leaf {
            Leaf::Simple(t) => (HERE | pair(t, stored(t)), Some(stored(t))),
            Leaf::Ref(t) => (self.entry(ty::USERDEFINED, 0x7FFF, self.href(t))?, None),
        };
        if let Leaf::Simple(ty::LPSTR | ty::LPWSTR) = s.leaf {
            inner = None;
        }
        for layer in s.layers.iter().rev() {
            v = match layer {
                Layer::Ptr => self.entry(ty::PTR, inner.map_or(0x7FFF, |t| 0x4000 | t), v)?,
                Layer::SafeArray => self.entry(ty::SAFEARRAY, inner.map_or(0x7FFF, |t| 0x2000 | t), v)?,
                Layer::Array(bounds) => {
                    let dims = small(bounds.len())?;
                    let mut entry = Vec::new_in(self.a.clone());
                    add(&mut entry, &[v, pair(dims, dims.checked_mul(8).ok_or(hr::TYPE_E_SIZETOOBIG)?)])?;
                    for &(count, low) in bounds {
                        add(&mut entry, &[count, low as u32])?;
                    }
                    let at = len(&self.segments[seg::ARRAYS])?;
                    append(&mut self.segments[seg::ARRAYS], &entry)?;
                    self.entry(ty::CARRAY, 0x7FFE, at)?
                }
            };
            inner = None;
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

    fn type_info(&mut self, i: usize, t: &Type<A>, [name, guid]: [u32; 2], members: &mut Vec<u8, A>) -> Result<()> {
        let mut data = [NONE, 0];
        match t.kind {
            kind::ALIAS => {
                if let Some(s) = &t.alias {
                    data[0] = self.shape(s)?;
                }
            }
            kind::MODULE => data[0] = self.string(t.dll.as_deref())?,
            kind::COCLASS => {
                let mut next = NONE;
                for b in t.bases.iter().rev() {
                    let entry = [self.href(b.target), b.flags, self.custom(&b.custom)?, next];
                    next = len(&self.segments[seg::REFERENCES])?;
                    add(&mut self.segments[seg::REFERENCES], &entry)?;
                }
                data[0] = next;
            }
            // How a file has the interface that a dispinterface stands for,
            // besides `IDispatch`, is not known.
            kind::INTERFACE | kind::DISPATCH if t.bases.len() > 1 => return Err(hr::TYPE_E_UNSUPFORMAT),
            kind::INTERFACE | kind::DISPATCH => {
                data = [t.bases.first().map_or(NONE, |b| self.href(b.target)), pair(t.depth, t.inherited)];
            }
            _ => {}
        }
        let align = u32::from(t.align.min(0x1F));
        let dual = if t.dual() { 0x10 } else { 0 };
        let doc = self.string(t.doc.text.as_deref())?;
        let custom = self.custom(&t.custom)?;
        let table = u32::from(t.slots).checked_mul(self.pointer).and_then(|n| u16::try_from(n).ok());
        #[rustfmt::skip]
        let words: [u32; TYPE] = [
            u32::from(t.kind) | dual | 0x20 | align << 6 | align << 11 | u32::from(small(i)?) << 16,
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
        let named = match t.kind {
            kind::ENUM | kind::MODULE => OF_CONSTANT,
            kind::RECORD | kind::UNION => OF_FIELD,
            _ => 0,
        };
        for (i, m) in t.funcs.iter().enumerate() {
            let at = len(&records)?;
            self.func(i, m, &mut records)?;
            self.list(&mut lists, m.id, m.name.as_deref(), named, at)?;
        }
        for (i, m) in t.vars.iter().enumerate() {
            let at = len(&records)?;
            self.var(i, m, &mut records)?;
            self.list(&mut lists, m.id, m.name.as_deref(), named, at)?;
        }
        let size = len(&records)?;
        add(members, &[size])?;
        append(members, &records)?;
        lists.iter().try_for_each(|l| add(members, l))
    }

    fn list(&mut self, lists: &mut [Words<A>; 3], id: i32, name: Option<&[u16]>, named: u8, at: u32) -> Result<()> {
        let name = self.name(name, (named != 0).then_some((NONE, named)))?;
        lists.iter_mut().zip([id as u32, name, at]).try_for_each(|(l, w)| push(l, w))
    }

    /// `b` without what it says by not being there.
    fn trim(b: &[u32], none: &[u32]) -> usize {
        b.iter().zip(none).rposition(|(b, n)| b != n).map_or(0, |i| i + 1)
    }

    fn func(&mut self, i: usize, m: &Func<A>, out: &mut Vec<u8, A>) -> Result<()> {
        let (entry, ordinal) = match &m.entry {
            None => (NONE, 0),
            Some(Entry::Ordinal(n)) => (u32::from(*n), ORDINAL),
            Some(Entry::Name(n)) => (self.string(Some(n))?, 0),
        };
        let doc = self.string(m.doc.text.as_deref())?;
        let own = self.custom(&m.custom)?;
        let more: [u32; FUNC_MORE] = [m.doc.context, doc, entry, NONE, NONE, m.doc.string, own];
        let more = &more[..Self::trim(&more, &[0, NONE, NONE, NONE, NONE, 0, NONE])];
        let mut customs: Words<A> = Vec::new_in(self.a.clone());
        let mut defaults: Words<A> = Vec::new_in(self.a.clone());
        let mut params: Words<A> = Vec::new_in(self.a.clone());
        // What a FUNCDESC of 32 bits takes with all it points at.
        let mut memory = 0x34 + 0x10 * m.params.len() + self.shape_memory(&m.result);
        for p in &m.params {
            push(&mut customs, self.custom(&p.custom)?)?;
            push(&mut defaults, self.value(p.default.as_ref())?)?;
            let name = self.name(p.name.as_deref(), None)?;
            append(&mut params, &[self.shape(&p.shape)?, name, p.flags.into()])?;
            memory += self.shape_memory(&p.shape) + if p.default.is_some() { 0x18 } else { 0 };
        }
        let mut kinds = u32::from(m.kind & 7) | u32::from(m.invoke & 0xF) << 3 | u32::from(m.conv & 0xF) << 8 | ordinal;
        if customs.iter().any(|&c| c != NONE) || own != NONE {
            kinds |= PARAM_CUSTOM;
        } else {
            customs.clear();
        }
        if defaults.iter().any(|&d| d != NONE) {
            kinds |= DEFAULTS;
        } else {
            defaults.clear();
        }
        if m.params.last().is_some_and(|p| p.flags & (param::RETVAL | param::LCID) != 0) {
            kinds |= 0x4000;
        }
        let slot = u32::from(m.slot).checked_mul(self.pointer).and_then(|n| u16::try_from(n).ok());
        let head = [
            self.shape(&m.result)?,
            m.flags.into(),
            pair(slot.ok_or(hr::TYPE_E_SIZETOOBIG)?, small(memory)?),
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
        let more: [u32; VAR_MORE] = [m.doc.context, doc, NONE, self.custom(&m.custom)?, m.doc.string];
        let more = &more[..Self::trim(&more, &[0, NONE, NONE, NONE, 0])];
        let (value, extra) = match &m.place {
            Place::At(n) => (*n, 0),
            Place::Is(v) => (self.value(Some(v))?, 0x10),
        };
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
