//! `ICreateTypeInfo::LayOut`: where fields and functions are, how large a
//! type is, and the member numbers nobody gave.

use alloc::vec::Vec;

use com::hr;
use com::variant::vt;

use super::{Alloc, Layer, Leaf, Library, Place, Result, Shape, Target, flag, kind, ty};

/// `MEMBERID_NIL`.
pub const NO_ID: i32 = -1;
/// The numbers of fields, and of functions.
const VARS: i32 = 0x4000_0000;
const FUNCS: i32 = 0x6000_0000;
/// How many functions `IDispatch` has, and how many it derives from.
pub const DISPATCH: Known = Known { size: 0, align: 0, slots: 7, depth: 1, dispatch: true };
/// How far types may be one in the other.
const DEEPEST: usize = 64;

/// What there is to know of a type in another library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub size: u32,
    pub align: u16,
    pub slots: u16,
    pub depth: u16,
    /// Whether it is `IDispatch` or derives from it.
    pub dispatch: bool,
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
        // INT_PTR and UINT_PTR are 37 and 38.
        vt::BSTR | vt::DISPATCH | vt::UNKNOWN | ty::LPSTR | ty::LPWSTR | ty::PTR | ty::SAFEARRAY | 37 | 38 => {
            (pointer, p)
        }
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
    known: &'a [Known],
    /// The types that wait for the one at hand.
    open: Vec<usize, A>,
}

/// Lay out type `i`, and first what it needs and has no layout yet.
/// `known[n]` is about import `n`.
pub fn lay_out<A: Alloc>(a: &A, l: &mut Library<A>, i: usize, known: &[Known]) -> Result<()> {
    Work { l, known, open: Vec::new_in(a.clone()) }.visit(i)
}

fn too_big<T>(v: Option<T>) -> Result<T> {
    v.ok_or(hr::TYPE_E_SIZETOOBIG)
}

impl<A: Alloc> Work<'_, A> {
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
                self.table(i)?;
                self.sized(i, pointer, pointer as u16);
            }
            kind::COCLASS => self.sized(i, pointer, pointer as u16),
            _ => {
                let t = &mut self.l.types[i];
                number(t.funcs.iter_mut().map(|f| &mut f.id), FUNCS);
                self.sized(i, 2, 2);
            }
        }
        number(self.l.types[i].vars.iter_mut().map(|v| &mut v.id), VARS);
        self.open.pop();
        Ok(())
    }

    fn sized(&mut self, i: usize, size: u32, align: u16) {
        let t = &mut self.l.types[i];
        t.size = size;
        t.align = align;
    }

    /// What so many values of a type take: the size and the alignment.
    fn measure(&mut self, (times, leaf): (u32, Leaf)) -> Result<(u32, u16)> {
        let pointer = self.l.pointer();
        let (size, align) = match leaf {
            Leaf::Simple(t) => simple(t, pointer).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?,
            Leaf::Ref(Target::Import(n)) => {
                let k = self.known.get(n).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?;
                (k.size, k.align.max(1))
            }
            Leaf::Ref(Target::Own(n)) => {
                if self.l.types.get(n).is_none_or(|t| t.size == 0) {
                    self.visit(n)?;
                }
                (self.l.types[n].size, self.l.types[n].align.max(1))
            }
        };
        Ok((too_big(size.checked_mul(times))?, align))
    }

    fn fields(&mut self, i: usize) -> Result<()> {
        // What `SetAlignment` said, until now, or no limit.
        let most = match self.l.types[i].align {
            n @ (1 | 2 | 4 | 8 | 16) => n,
            _ => u16::MAX,
        };
        let (mut size, mut widest, mut at) = (0u32, 1u16, 0u32);
        for n in 0..self.l.types[i].vars.len() {
            let what = by_value(&self.l.types[i].vars[n].shape)?;
            let (len, align) = self.measure(what)?;
            let align = align.min(most);
            if self.l.types[i].kind == kind::UNION {
                at = 0;
            }
            at = too_big(at.checked_next_multiple_of(align.into()))?;
            self.l.types[i].vars[n].place = Place::At(at);
            at = too_big(at.checked_add(len))?;
            size = size.max(at);
            widest = widest.max(align);
        }
        size = too_big(size.checked_next_multiple_of(widest.into()))?;
        self.sized(i, size, widest);
        Ok(())
    }

    fn table(&mut self, i: usize) -> Result<()> {
        let t = &self.l.types[i];
        let base = match t.bases.first().map(|b| b.target) {
            Some(Target::Import(n)) => Some(*self.known.get(n).ok_or(hr::TYPE_E_UNDEFINEDTYPE)?),
            Some(Target::Own(n)) => {
                if self.l.types.get(n).is_none_or(|t| t.slots == 0) {
                    self.visit(n)?;
                }
                let b = &self.l.types[n];
                let dispatch = b.flags & flag::DISPATCHABLE != 0;
                Some(Known { slots: b.slots, depth: b.depth, dispatch, ..Known::default() })
            }
            None if t.kind == kind::DISPATCH => Some(DISPATCH),
            None => None,
        };
        let t = &mut self.l.types[i];
        (t.inherited, t.depth) = base.map_or((0, 0), |b| (b.slots, b.depth + 1));
        t.slots = t.inherited;
        // "This flag is computed": `ICreateTypeInfo::SetTypeFlags` does not
        // have to say it.
        if t.kind == kind::DISPATCH || base.is_some_and(|b| b.dispatch) {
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
        }
        Ok(())
    }
}

/// Number the members that have no number yet.
fn number<'a>(ids: impl Iterator<Item = &'a mut i32>, first: i32) {
    for (n, id) in ids.enumerate().filter(|(_, id)| **id == NO_ID) {
        *id = first + n as i32;
    }
}
