//! `ICreateTypeInfo::LayOut`: where fields and functions are, how large a
//! type is, and the member numbers nobody gave. The alignments are those that
//! Windows' files have (native run r2, `layout` and `kind` of
//! `m11_waves_tlb_probe`).

use alloc::vec::Vec;

use com::hr;
use com::variant::vt;

use super::{Alloc, Layer, Leaf, Library, Place, Result, Shape, Target, flag, kind, standard, ty};

/// `MEMBERID_NIL`.
pub const NO_ID: i32 = -1;
/// The numbers of fields, and of functions.
const VARS: i32 = 0x4000_0000;
const FUNCS: i32 = 0x6000_0000;
/// `IDispatch`: how many functions it has, how many it derives from, and the
/// numbers of them all.
pub const DISPATCH: Known = Known {
    size: 0,
    align: 0,
    slots: 7,
    depth: 1,
    dispatch: true,
    ids: &[FUNCS, FUNCS + 1, FUNCS + 2, FUNCS | 0x1_0000, FUNCS | 0x1_0001, FUNCS | 0x1_0002, FUNCS | 0x1_0003],
};
/// How far types may be one in the other.
const DEEPEST: usize = 64;

/// What there is to know of a type in another library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known<'a> {
    pub size: u32,
    pub align: u16,
    pub slots: u16,
    pub depth: u16,
    /// Whether it is `IDispatch` or derives from it.
    pub dispatch: bool,
    /// Of an interface: the numbers of its functions, inherited ones included.
    pub ids: &'a [i32],
}

/// The size of a value of type `t`, and on what it is aligned; `None` for a
/// type without values.
pub fn simple(t: u16, pointer: u32) -> Option<(u32, u16)> {
    let p = pointer as u16;
    Some(match t {
        vt::I1 | vt::UI1 => (1, 1),
        vt::I2 | vt::UI2 | vt::BOOL => (2, 2),
        vt::I4 | vt::UI4 | vt::R4 | vt::INT | vt::UINT | vt::ERROR | ty::HRESULT => (4, 4),
        vt::I8 | vt::UI8 | vt::R8 | vt::CY | vt::DATE => (8, 8),
        vt::DECIMAL => (16, 8),
        vt::VARIANT => (8 + 2 * pointer, 8),
        vt::BSTR | vt::DISPATCH | vt::UNKNOWN | ty::LPSTR | ty::LPWSTR | ty::PTR | ty::SAFEARRAY => (pointer, p),
        // A field may be nothing.
        ty::VOID => (0, 1),
        _ => return None,
    })
}

/// What is in a value of a type, and how often.
fn by_value<A: Alloc>(s: &Shape<A>) -> Result<(u32, Leaf)> {
    let mut times = 1u32;
    for layer in &s.layers {
        let Layer::Array(bounds) = layer else {
            return Ok((times, Leaf::Simple(ty::PTR)));
        };
        for &(n, _) in bounds {
            times = too_big(times.checked_mul(n))?;
        }
    }
    Ok((times, s.leaf))
}

struct Work<'a, A: Alloc> {
    l: &'a mut Library<A>,
    known: &'a [Known<'a>],
    /// The types that wait for the one at hand.
    open: Vec<usize, A>,
    /// Whether a type has its layout. The size does not say it: a record
    /// without fields has none, and one that was changed has an old one.
    done: Vec<bool, A>,
}

/// Lay out type `i`, and first what it needs. `known[n]` is about import `n`.
pub fn lay_out<A: Alloc>(a: &A, l: &mut Library<A>, i: usize, known: &[Known<'_>]) -> Result<()> {
    Work::new(a, l, known)?.visit(i)
}

/// Lay out every type.
pub fn lay_out_all<A: Alloc>(a: &A, l: &mut Library<A>, known: &[Known<'_>]) -> Result<()> {
    let mut w = Work::new(a, l, known)?;
    (0..w.done.len()).try_for_each(|i| if w.done[i] { Ok(()) } else { w.visit(i) })
}

/// Give the types of a library that was read, and was made for pointers of
/// the other size, the sizes that they have with `system`'s. A type that needs
/// one whose size is not known (0 in `known`) keeps what the file says, and is
/// marked [`other_width`](super::Type::other_width).
///
/// Windows counts the packing 4 of a library for 32-bit systems, which is what
/// one has that says nothing of it, as 8 where pointers have 8 bytes, and that
/// of a library for 64-bit ones as it is (`reading/older` and `reading/other`
/// of the run). That other packings stay what they are is inferred.
pub fn adapt<A: Alloc>(a: &A, l: &mut Library<A>, system: u8, known: &[Known<'_>]) -> Result<()> {
    let system = core::mem::replace(&mut l.system, system);
    let mut w = Work::new(a, l, known)?;
    let pointer = w.l.pointer();
    for (t, done) in w.l.types.iter_mut().zip(&mut w.done) {
        if t.pack == 4 && pointer == 8 {
            t.pack = 8;
        }
        *done = match t.kind {
            kind::RECORD | kind::UNION | kind::ALIAS => false,
            // The functions keep their places.
            kind::INTERFACE | kind::DISPATCH | kind::COCLASS => {
                (t.size, t.align) = (pointer, packed(t.pack, pointer as u16));
                true
            }
            _ => true,
        };
    }
    for i in 0..w.done.len() {
        if !w.done[i]
            && let Err(e) = w.visit(i)
        {
            if e == hr::E_OUTOFMEMORY {
                return Err(e);
            }
            w.open.clear();
            w.l.types[i].other_width = true;
        }
    }
    l.system = system;
    Ok(())
}

/// `align` in a type that is packed so. That 0 is no limit is inferred.
fn packed(pack: u16, align: u16) -> u16 {
    if pack == 0 { align } else { align.min(pack) }
}

fn too_big<T>(v: Option<T>) -> Result<T> {
    v.ok_or(hr::TYPE_E_SIZETOOBIG)
}

impl<'a, A: Alloc> Work<'a, A> {
    fn new(a: &A, l: &'a mut Library<A>, known: &'a [Known<'a>]) -> Result<Self> {
        let mut done = Vec::new_in(a.clone());
        for _ in &l.types {
            super::push(&mut done, false)?;
        }
        Ok(Work { l, known, open: Vec::new_in(a.clone()), done })
    }

    fn visit(&mut self, i: usize) -> Result<()> {
        if self.open.contains(&i) {
            return Err(hr::TYPE_E_CIRCULARTYPE);
        }
        if self.open.len() == DEEPEST {
            return Err(hr::TYPE_E_SIZETOOBIG);
        }
        super::push(&mut self.open, i)?;
        let pointer = self.l.pointer();
        match self.l.types.get(i).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?.kind {
            kind::RECORD | kind::UNION => self.fields(i)?,
            kind::ENUM => self.sized(i, 4, 4),
            kind::ALIAS => {
                let shape = self.l.types[i].alias.as_ref().ok_or(hr::TYPE_E_INVALIDSTATE)?;
                let what = by_value(shape)?;
                let (size, align) = self.measure(what)?;
                self.sized(i, size, align);
            }
            kind::INTERFACE | kind::DISPATCH => {
                // A dispinterface stands for an interface or has functions of its
                // own (native run D32).
                let t = &self.l.types[i];
                if t.kind == kind::DISPATCH && !t.dual() && t.bases.len() > 1 && !t.funcs.is_empty() {
                    return Err(hr::TYPE_E_BADMODULEKIND);
                }
                // So does the interface that a dispinterface stands for
                // (`import/stands-for`).
                self.bases(i, 1)?;
                self.table(i)?;
                self.sized(i, pointer, pointer as u16);
            }
            kind::COCLASS => {
                // Its interfaces have to be right.
                self.bases(i, 0)?;
                self.sized(i, pointer, pointer as u16);
            }
            _ => {
                let t = &mut self.l.types[i];
                number(t.funcs.iter_mut().map(|f| &mut f.id), FUNCS);
                self.sized(i, 2, 1);
            }
        }
        number(self.l.types[i].vars.iter_mut().map(|v| &mut v.id), VARS);
        self.open.pop();
        self.done[i] = true;
        Ok(())
    }

    /// Lay out the interfaces of type `i` that are in this library, from the
    /// one with the number `first` on.
    fn bases(&mut self, i: usize, first: usize) -> Result<()> {
        for n in first..self.l.types[i].bases.len() {
            if let Target::Own(n) = self.l.types[i].bases[n].target {
                self.need(n)?;
            }
        }
        Ok(())
    }

    fn need(&mut self, i: usize) -> Result<()> {
        if self.done.get(i) == Some(&true) { Ok(()) } else { self.visit(i) }
    }

    fn sized(&mut self, i: usize, size: u32, align: u16) {
        let t = &mut self.l.types[i];
        t.size = size;
        t.align = packed(t.pack, align);
    }

    /// What so many values of a type take: the size and the alignment.
    fn measure(&mut self, (times, leaf): (u32, Leaf)) -> Result<(u32, u16)> {
        let pointer = self.l.pointer();
        let (size, align) = match leaf {
            Leaf::Simple(t) => simple(t, pointer).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?,
            Leaf::Ref(Target::Import(n)) => {
                // One without a size is one whose size is not known.
                let k = self.known.get(n).filter(|k| k.size != 0).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?;
                (k.size, k.align.max(1))
            }
            Leaf::Ref(Target::Own(n)) => {
                self.need(n)?;
                (self.l.types[n].size, self.l.types[n].align.max(1))
            }
        };
        Ok((too_big(size.checked_mul(times))?, align))
    }

    fn fields(&mut self, i: usize) -> Result<()> {
        let pack = self.l.types[i].pack;
        let (mut size, mut widest, mut at) = (0u32, 1u16, 0u32);
        // Set when all are known: a layout that fails changes nothing.
        let mut places = Vec::new_in(self.open.allocator().clone());
        for n in 0..self.l.types[i].vars.len() {
            // A constant takes no room.
            if let Place::Is(_) = self.l.types[i].vars[n].place {
                continue;
            }
            let what = by_value(&self.l.types[i].vars[n].shape)?;
            let (len, align) = self.measure(what)?;
            let align = packed(pack, align);
            if self.l.types[i].kind == kind::UNION {
                at = 0;
            }
            at = too_big(at.checked_next_multiple_of(align.into()))?;
            super::push(&mut places, (n, at))?;
            at = too_big(at.checked_add(len))?;
            size = size.max(at);
            widest = widest.max(align);
        }
        size = too_big(size.checked_next_multiple_of(widest.into()))?;
        for (n, at) in places {
            self.l.types[i].vars[n].place = Place::At(at);
        }
        self.sized(i, size, widest);
        Ok(())
    }

    fn table(&mut self, i: usize) -> Result<()> {
        let t = &self.l.types[i];
        let base = match t.bases.first().map(|b| b.target) {
            Some(Target::Import(n)) => Some(*self.known.get(n).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?),
            Some(Target::Own(n)) => {
                self.need(n)?;
                let b = &self.l.types[n];
                let dispatch = b.flags & flag::DISPATCHABLE != 0 || b.guid == standard::DISPATCH;
                Some(Known { slots: b.slots, depth: b.depth, dispatch, ..Known::default() })
            }
            None if t.kind == kind::DISPATCH => Some(DISPATCH),
            None => None,
        };
        let t = &mut self.l.types[i];
        (t.inherited, t.depth) = base.map_or((0, 0), |b| (b.slots, b.depth + 1));
        t.slots = t.inherited;
        // "This flag is computed": `ICreateTypeInfo::SetTypeFlags` does not
        // have to say it. It is not there without a base (kind/dispatch).
        if !t.bases.is_empty() && base.is_some_and(|b| b.dispatch) {
            t.flags |= flag::DISPATCHABLE;
        }
        number(t.funcs.iter_mut().map(|f| &mut f.id), FUNCS | i32::from(t.depth) << 16);
        if t.kind == kind::INTERFACE || t.dual() {
            for f in &mut t.funcs {
                if !f.placed {
                    f.slot = t.slots;
                }
                t.slots = t.slots.max(too_big(f.slot.checked_add(1))?);
            }
            // No function may have the number of one that is inherited: what
            // all the probe's interfaces on `IUnknown` were refused for.
            let t = &self.l.types[i];
            if t.funcs.iter().any(|f| self.inherits(t.bases.first().map(|b| b.target), f.id)) {
                return Err(hr::TYPE_E_DUPLICATEID);
            }
        }
        Ok(())
    }

    /// Whether the interface `base`, which is laid out, or one of its bases has
    /// a function with the number `id`.
    fn inherits(&self, mut base: Option<Target>, id: i32) -> bool {
        // They are no more than there are types: a circle has no layout.
        loop {
            match base {
                None => return false,
                Some(Target::Import(n)) => return self.known.get(n).is_some_and(|k| k.ids.contains(&id)),
                Some(Target::Own(n)) => {
                    let Some(t) = self.l.types.get(n) else { return false };
                    if t.funcs.iter().any(|f| f.id == id) {
                        return true;
                    }
                    base = t.bases.first().map(|b| b.target);
                }
            }
        }
    }
}

/// Number the members that have no number yet.
fn number<'a>(ids: impl Iterator<Item = &'a mut i32>, first: i32) {
    for (n, id) in ids.enumerate().filter(|(_, id)| **id == NO_ID) {
        *id = first + n as i32;
    }
}
