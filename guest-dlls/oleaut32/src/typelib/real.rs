//! What a described type is in memory, once the names in it are followed:
//! what `Invoke` passes and what a record's fields are.

use automation::typelib::{Layer, Leaf, Shape, kind, standard, ty};
use com::hr;
use com::variant::{scalar_size, vt};
use guest_common::com::{Guid, IUnknown, Identified};
use guest_common::object::{Object, Shared};
use nt_types::Ptr;
use nt_types::abi::Variant;

use super::{Info, Open, Which};
use crate::base::{HEAP, Vector, copied, push};
use crate::imports::ProcessHeap;

/// How many names may stand for each other.
const DEEPEST: usize = 32;

/// A `SAFEARRAY`'s elements or a value.
#[derive(Clone)]
pub enum Kind {
    /// A scalar, a `BSTR`, a `DECIMAL` or a `VARIANT`.
    Value(u16),
    /// A pointer to an interface: `VT_DISPATCH` or `VT_UNKNOWN`, and which.
    Object(u16, Guid),
    /// A record or a union.
    Record(Shared<Info>),
}

impl Kind {
    pub fn vartype(&self) -> u16 {
        match self {
            Kind::Value(t) | Kind::Object(t, _) => *t,
            Kind::Record(_) => vt::RECORD,
        }
    }

    /// The bytes of one.
    pub fn size(&self) -> Result<u32, u32> {
        match self {
            Kind::Value(t) => size_of_value(*t).ok_or(hr::DISP_E_BADVARTYPE),
            Kind::Object(..) => Ok(size_of::<Ptr>() as u32),
            Kind::Record(i) => i.read(|l, t| if l.is_here(t) { Ok(t.size) } else { Err(hr::TYPE_E_UNSUPFORMAT) }),
        }
    }
}

pub fn size_of_value(t: u16) -> Option<u32> {
    Some(match t {
        vt::VARIANT => size_of::<Variant>() as u32,
        vt::DECIMAL => 16,
        vt::BSTR | vt::UNKNOWN | vt::DISPATCH => size_of::<Ptr>() as u32,
        t => scalar_size(t)? as u32,
    })
}

/// A type, from the outside in: how many of it there are, whether it is a
/// pointer to one, and whether that is a `SAFEARRAY`.
#[derive(Clone)]
pub struct Real {
    /// The elements of a field that is a C array; 1 of anything else.
    pub times: u32,
    /// The bounds of that array.
    pub bounds: Vector<(u32, i32)>,
    pub byref: bool,
    pub array: bool,
    pub kind: Kind,
}

impl Real {
    /// The `VARTYPE` of a VARIANT that holds it.
    pub fn vartype(&self) -> u16 {
        self.kind.vartype() | if self.array { vt::ARRAY } else { 0 } | if self.byref { vt::BYREF } else { 0 }
    }
}

/// A described type, to look at when the library is not locked: what it names has a
/// number, as its place may be another's by then.
#[derive(Clone)]
pub struct Shown {
    layers: Vector<Layer<ProcessHeap>>,
    leaf: Named,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    Simple(u16),
    Ref(Which),
}

impl Shown {
    pub fn of(l: &Open, s: &Shape<ProcessHeap>) -> Result<Shown, u32> {
        let mut layers = Vector::new_in(HEAP);
        add(&mut layers, &s.layers)?;
        let leaf = match s.leaf {
            Leaf::Simple(t) => Named::Simple(t),
            Leaf::Ref(t) => Named::Ref(l.which(t)),
        };
        Ok(Shown { layers, leaf })
    }

    /// Whether it is a value of type `t`.
    pub fn is(&self, t: u16) -> bool {
        self.layers.is_empty() && self.leaf == Named::Simple(t)
    }
}

fn add(to: &mut Vector<Layer<ProcessHeap>>, from: &[Layer<ProcessHeap>]) -> Result<(), u32> {
    if to.len() + from.len() > DEEPEST {
        return Err(hr::TYPE_E_CIRCULARTYPE);
    }
    from.iter().try_for_each(|l| {
        push(
            to,
            match l {
                Layer::Ptr => Layer::Ptr,
                Layer::SafeArray => Layer::SafeArray,
                Layer::Array(b) => Layer::Array(copied(b)?),
            },
        )
    })
}

/// Where a type is asked for. They do not take the same ones (native run D28).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// A parameter or a result, which is no C array (native run D29): `int` and `long`
    /// are one there.
    Call,
    /// A record's field, which is no pointer to a class.
    Field,
}

/// What a name stands for.
enum Meant {
    /// Another type of the same library.
    Alias(Shown, Shared<Info>),
    Is(Kind),
    /// An interface: what there is is a pointer to it.
    Interface(Kind),
}

fn meant(i: Shared<Info>, usage: Use) -> Result<Meant, u32> {
    Ok(match i.kind()? {
        kind::ALIAS => {
            let s = i.read(|l, t| t.alias.as_ref().map(|s| Shown::of(l, s)).transpose())?;
            Meant::Alias(s.ok_or(hr::TYPE_E_INVALIDSTATE)?, i)
        }
        kind::ENUM => Meant::Is(Kind::Value(vt::I4)),
        kind::RECORD | kind::UNION => Meant::Is(Kind::Record(i)),
        kind::INTERFACE | kind::DISPATCH => Meant::Interface(object(&i)?),
        kind::COCLASS if usage == Use::Call => Meant::Interface(match i.default_interface()? {
            Some(d) => object(&d)?,
            None => Kind::Object(vt::UNKNOWN, IUnknown::IID),
        }),
        _ => return Err(hr::DISP_E_BADVARTYPE),
    })
}

/// A pointer to interface `i`.
fn object(i: &Object<Info>) -> Result<Kind, u32> {
    let iid = i.read(|_, t| Ok(t.guid))?;
    let is_dispatch = |t: &super::Type| (t.guid == standard::DISPATCH).then_some(());
    let dispatch = i.kind()? == kind::DISPATCH || i.view()?.find(|_, t| Ok(is_dispatch(t)))?.is_some();
    Ok(Kind::Object(if dispatch { vt::DISPATCH } else { vt::UNKNOWN }, iid))
}

/// What a type is that one in `owner`'s library names. `DISP_E_BADVARTYPE` for
/// what no VARIANT holds.
pub fn real(owner: &Shared<Info>, shown: Shown, usage: Use) -> Result<Real, u32> {
    let mut owner = owner.clone();
    let Shown { mut layers, mut leaf } = shown;
    let mut names = 0;
    let kind = loop {
        match leaf {
            Named::Simple(t) => {
                break match t {
                    vt::DISPATCH => Kind::Object(t, standard::DISPATCH),
                    vt::UNKNOWN => Kind::Object(t, IUnknown::IID),
                    vt::INT if usage == Use::Call => Kind::Value(vt::I4),
                    vt::UINT if usage == Use::Call => Kind::Value(vt::UI4),
                    ty::HRESULT => Kind::Value(vt::ERROR),
                    t if size_of_value(t).is_some() => Kind::Value(t),
                    _ => return Err(hr::DISP_E_BADVARTYPE),
                };
            }
            Named::Ref(which) => match meant(owner.follow(which, false)?, usage)? {
                Meant::Is(k) => break k,
                Meant::Interface(k) => match layers.pop() {
                    Some(Layer::Ptr) => break k,
                    _ => return Err(hr::DISP_E_BADVARTYPE),
                },
                Meant::Alias(s, i) => {
                    add(&mut layers, &s.layers)?;
                    (leaf, owner) = (s.leaf, i);
                    names += 1;
                    if names > DEEPEST {
                        return Err(hr::TYPE_E_CIRCULARTYPE);
                    }
                }
            },
        }
    };
    let (mut times, mut bounds) = (1u32, Vector::new_in(HEAP));
    let mut rest = &layers[..];
    while let [Layer::Array(b), inner @ ..] = rest {
        if usage == Use::Call {
            return Err(hr::DISP_E_BADVARTYPE);
        }
        for &(n, low) in b {
            times = times.checked_mul(n).ok_or(hr::TYPE_E_SIZETOOBIG)?;
            push(&mut bounds, (n, low))?;
        }
        rest = inner;
    }
    let (byref, array) = match rest {
        [] => (false, false),
        [Layer::Ptr] => (true, false),
        [Layer::SafeArray] => (false, true),
        [Layer::Ptr, Layer::SafeArray] => (true, true),
        _ => return Err(hr::DISP_E_BADVARTYPE),
    };
    Ok(Real { times, bounds, byref, array, kind })
}
