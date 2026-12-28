//! `IDispatch` of the objects oleaut32 has itself: a table of their members
//! (D1320, D1491). What `Invoke` makes of its flags and names is native run D24's.

use com::hr;
use guest_common::com::{Guid, ITypeInfo};
use guest_common::object::{Answer, OK};
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::abi::{DispParams, Variant};
use nt_types::wide;

use crate::base::{cleared, there, touch};
use crate::convert::How;
use crate::variant::Held;

const DISPATCH_METHOD: u16 = 1;
const DISPATCH_PROPERTYGET: u16 = 2;
const DISPATCH_PROPERTYPUT: u16 = 4;
const DISPID_UNKNOWN: i32 = -1;

/// One member of an object.
#[derive(Clone, Copy, Debug)]
pub struct Member<Id> {
    pub name: &'static str,
    pub id: Id,
    pub what: What,
}

#[derive(Clone, Copy, Debug)]
pub enum What {
    /// A property of a type, and whether it can be put.
    Property(u16, bool),
    /// A method with so many arguments.
    Method(usize),
}

/// An object whose members are [`Member`]s.
pub trait Members {
    /// What a member is called by: a `DISPID`.
    type Id: Copy + Into<i32> + 'static;
    const MEMBERS: &'static [Member<Self::Id>];
    fn get(&self, id: Self::Id) -> Result<Held, u32>;
    /// `v` has the property's type.
    fn put(&self, id: Self::Id, v: Held) -> Answer;
    fn call(&self, id: Self::Id, args: Arguments) -> Answer;
}

/// The arguments of a call, which `DISPPARAMS` has with the last one first.
#[derive(Debug)]
pub struct Arguments {
    /// Those that are left.
    all: GuestSlice<Variant>,
    /// How many of them have names.
    named: u32,
    lcid: u32,
}

impl Arguments {
    fn of(c: &Call) -> Result<Arguments, u32> {
        let params = if c.params.is_null() { DispParams::default() } else { c.params.read() };
        let all = GuestSlice::new(GuestPtr::new(wide(params.args)), params.arg_count as usize);
        if all.is_null() && !all.is_empty() {
            return Err(hr::E_INVALIDARG);
        }
        Ok(Arguments { all, named: params.named_count, lcid: c.lcid })
    }

    /// `DISP_E_BADPARAMCOUNT` when they are not `n`.
    fn are(self, n: usize) -> Result<Arguments, u32> {
        if self.all.len() == n { Ok(self) } else { Err(hr::DISP_E_BADPARAMCOUNT) }
    }

    /// The next one, as type `t`.
    pub fn next(&mut self, t: u16) -> Result<Held, u32> {
        let left = self.all.len().checked_sub(1).ok_or(hr::DISP_E_BADPARAMCOUNT)?;
        let first = self.all.ptr();
        self.all = GuestSlice::new(first, left);
        Held::copy(first.add(left))?.changed(&How { lcid: self.lcid, flags: 0, words: false }, t)
    }
}

/// The IID that is reserved has to be null.
fn reserved(iid: GuestPtr<Guid>) -> Result<(), u32> {
    if iid.is_null() || iid.read() == Guid::default() { Ok(()) } else { Err(hr::DISP_E_UNKNOWNINTERFACE) }
}

/// `GetTypeInfoCount`: 0, as this DLL has no description of its own objects.
/// Windows has one (native run D24).
pub fn type_info_count(out: GuestPtr<u32>) -> Answer {
    there(out)?.write(0);
    OK
}

/// `GetTypeInfo`.
pub fn type_info(out: GuestPtr<GuestPtr<ITypeInfo>>) -> Answer {
    cleared(out)?;
    Err(hr::DISP_E_BADINDEX)
}

/// `GetIDsOfNames`: the first name is a member's, the others would be its
/// arguments', which have none here. That is no error.
pub fn ids_of_names<T: Members>(
    iid: GuestPtr<Guid>,
    names: GuestPtr<GuestPtr<u16>>,
    n: u32,
    ids: GuestPtr<i32>,
) -> Answer {
    reserved(iid)?;
    if names.is_null() || ids.is_null() || n == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let name = names.read_once();
    let found = T::MEMBERS.iter().find(|m| is_name(name, m.name));
    ids.write(found.map_or(DISPID_UNKNOWN, |m| m.id.into()));
    (1..n as usize).for_each(|i| ids.add(i).write(DISPID_UNKNOWN));
    if found.is_some() { OK } else { Err(hr::DISP_E_UNKNOWNNAME) }
}

/// Whether the program's text at `p` is `name`, in capitals or not. Each unit is
/// read once.
fn is_name(p: GuestPtr<u16>, name: &str) -> bool {
    !p.is_null()
        && name.bytes().chain([0]).enumerate().all(|(i, b)| {
            let unit = p.add(i).read_once();
            u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&b))
        })
}

/// What `Invoke` is called with.
#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub id: i32,
    pub iid: GuestPtr<Guid>,
    pub lcid: u32,
    pub flags: u16,
    pub params: GuestPtr<DispParams>,
    pub result: GuestPtr<Variant>,
}

/// `Invoke`.
pub fn invoke<T: Members>(o: &T, c: &Call) -> Answer {
    reserved(c.iid)?;
    let member = T::MEMBERS.iter().find(|m| m.id.into() == c.id).ok_or(hr::DISP_E_MEMBERNOTFOUND)?;
    let asks = |flag| c.flags & flag != 0;
    match member.what {
        // The arguments are not looked at, nor what else is asked for.
        What::Property(..) if asks(DISPATCH_PROPERTYGET) => {
            touch(there(c.result)?);
            o.get(member.id)?.give(c.result);
            OK
        }
        // The one argument is the value, whatever its name.
        What::Property(t, true) if asks(DISPATCH_PROPERTYPUT) => {
            let mut args = Arguments::of(c)?.are(1)?;
            o.put(member.id, args.next(t)?)
        }
        What::Method(n) if asks(DISPATCH_METHOD) => {
            let args = Arguments::of(c)?;
            if args.named != 0 {
                return Err(hr::DISP_E_NONAMEDARGS);
            }
            o.call(member.id, args.are(n)?)
        }
        _ => Err(hr::DISP_E_MEMBERNOTFOUND),
    }
}

/// `IDispatch` of a class with [`Members`], as the interface that programs ask for.
macro_rules! dispatch {
    ($iface:ident for $class:ident) => {
        guest_common::implement! {
            /// Its properties.
            $iface for $class {
                IDispatch {
                    fn get_type_info_count(s, out: GuestPtr<u32>) { $crate::members::type_info_count(out) }
                    fn get_type_info(
                        s, index: u32, lcid: u32, out: GuestPtr<GuestPtr<guest_common::com::ITypeInfo>>,
                    ) {
                        $crate::members::type_info(out)
                    }
                    fn get_ids_of_names(
                        s, iid: GuestPtr<Guid>, names: GuestPtr<GuestPtr<u16>>, n: u32, lcid: u32, ids: GuestPtr<i32>,
                    ) {
                        $crate::members::ids_of_names::<$class>(iid, names, n, ids)
                    }
                    fn invoke(
                        s, id: i32, iid: GuestPtr<Guid>, lcid: u32, flags: u16,
                        params: GuestPtr<nt_types::abi::DispParams>, result: GuestPtr<nt_types::abi::Variant>,
                        exception: GuestPtr<nt_types::abi::ExcepInfo>, wrong: GuestPtr<u32>,
                    ) {
                        $crate::members::invoke::<$class>(
                            s, &$crate::members::Call { id, iid, lcid, flags, params, result },
                        )
                    }
                }
                $iface {}
            }
        }
    };
}
pub(crate) use dispatch;
