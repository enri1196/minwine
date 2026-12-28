//! `IDispatch` of the objects oleaut32 has itself: a table of their members
//! (D1320).

use com::hr;
use guest_common::object::{Answer, OK, read_guid};
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::{DispParams, Variant};
use nt_types::{Ptr, wide};

use crate::convert::How;
use crate::variant::Held;

const DISPATCH_METHOD: u16 = 1;
const DISPATCH_PROPERTYGET: u16 = 2;
const DISPATCH_PROPERTYPUT: u16 = 4;
const DISPATCH_PROPERTYPUTREF: u16 = 8;
const DISPID_UNKNOWN: u32 = 0xFFFF_FFFF;
const DISPID_PROPERTYPUT: i32 = -3;

/// One member of an object.
#[derive(Clone, Copy, Debug)]
pub struct Member {
    pub name: &'static str,
    pub id: i32,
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
    const MEMBERS: &'static [Member];
    fn get(&self, id: i32) -> Result<Held, u32>;
    /// `v` has the property's type.
    fn put(&self, id: i32, v: Held) -> Answer;
    /// The arguments are in their order.
    fn call(&self, id: i32, args: &mut dyn Iterator<Item = u64>, lcid: u32) -> Answer;
}

/// `GetIDsOfNames`: the first name is a member's, the others would be its
/// arguments', which have none here.
pub fn ids_of_names<T: Members>(iid: u64, names: u64, n: u32, ids: u64) -> Answer {
    if iid != 0 && read_guid(iid) != [0; 16] {
        return Err(hr::DISP_E_UNKNOWNINTERFACE);
    }
    if names == 0 || ids == 0 || n == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let ids = GuestPtr::<u32>::new(ids);
    let names = GuestSlice::<Ptr>::new(GuestPtr::new(names), n as usize);
    let mut answer = OK;
    for (i, name) in names.iter().enumerate() {
        let name = wide(name);
        let found = T::MEMBERS.iter().filter(|_| i == 0 && name != 0).find(|m| is_name(name, m.name));
        ids.add(i).write(found.map_or(DISPID_UNKNOWN, |m| m.id as u32));
        if found.is_none() {
            answer = Err(hr::DISP_E_UNKNOWNNAME);
        }
    }
    answer
}

fn is_name(p: u64, name: &str) -> bool {
    ptr::wcslen(p) == name.len()
        && GuestSlice::<u16>::new(GuestPtr::new(p), name.len())
            .iter()
            .zip(name.bytes())
            .all(|(a, b)| u8::try_from(a).is_ok_and(|a| a.eq_ignore_ascii_case(&b)))
}

/// `Invoke`.
pub fn invoke<T: Members>(o: &T, id: i32, iid: u64, lcid: u32, flags: u16, params: u64, result: u64) -> Answer {
    if iid != 0 && read_guid(iid) != [0; 16] {
        return Err(hr::DISP_E_UNKNOWNINTERFACE);
    }
    let member = T::MEMBERS.iter().find(|m| m.id == id).ok_or(hr::DISP_E_MEMBERNOTFOUND)?;
    let params = if params == 0 { DispParams::default() } else { GuestPtr::<DispParams>::new(params).read() };
    let args = GuestSlice::<Variant>::new(GuestPtr::new(wide(params.args)), params.arg_count as usize);
    if !args.is_empty() && params.args == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let at = |i: usize| args.ptr().add(i).addr();
    match member.what {
        What::Property(_, _) if flags & DISPATCH_PROPERTYGET != 0 => {
            if !args.is_empty() {
                return Err(hr::DISP_E_BADPARAMCOUNT);
            }
            if result == 0 {
                return Err(hr::E_POINTER);
            }
            o.get(id)?.give_to(result);
            OK
        }
        What::Property(t, true) if flags & (DISPATCH_PROPERTYPUT | DISPATCH_PROPERTYPUTREF) != 0 => {
            if args.len() != 1 {
                return Err(hr::DISP_E_BADPARAMCOUNT);
            }
            let named = GuestPtr::<i32>::new(wide(params.named));
            if params.named_count > 1
                || params.named_count == 1 && (named.is_null() || named.read() != DISPID_PROPERTYPUT)
            {
                return Err(hr::DISP_E_NONAMEDARGS);
            }
            let how = How { lcid, flags: 0, words: false };
            o.put(id, Held::copy_of(at(0))?.changed(&how, t)?)
        }
        What::Method(n) if flags & DISPATCH_METHOD != 0 => {
            if params.named_count != 0 {
                return Err(hr::DISP_E_NONAMEDARGS);
            }
            if args.len() != n {
                return Err(hr::DISP_E_BADPARAMCOUNT);
            }
            o.call(id, &mut (0..n).rev().map(at), lcid)
        }
        _ => Err(hr::DISP_E_MEMBERNOTFOUND),
    }
}

/// The argument at `p` as type `t`.
pub fn argument(p: u64, t: u16, lcid: u32) -> Result<Held, u32> {
    Held::copy_of(p)?.changed(&How { lcid, flags: 0, words: false }, t)
}

/// `IDispatch` as interface `$i` of a class with [`Members`], under the name
/// of the interface that programs ask for.
macro_rules! dispatch {
    ($name:ident for $class:ty[$i:literal]) => {
        guest_common::interface! {
            /// Its `IDispatch`.
            pub $name: IDispatchVtbl for $class[$i] {
                fn get_type_info_count(s, out: P) {
                    guest_common::ptr::write_u32($crate::base::place(out)?, 0);
                    guest_common::object::OK
                }
                fn get_type_info(s, index: u32, lcid: u32, out: P) {
                    $crate::base::clear(out)?;
                    Err(com::hr::DISP_E_BADINDEX)
                }
                fn get_ids_of_names(s, iid: P, names: P, n: u32, lcid: u32, ids: P) {
                    $crate::members::ids_of_names::<$class>(iid, names, n, ids)
                }
                fn invoke(
                    s, id: i32, iid: P, lcid: u32, flags: u16, params: P, result: P, exception: P, wrong: P,
                ) {
                    $crate::members::invoke::<$class>(&s, id, iid, lcid, flags, params, result)
                }
            }
        }
    };
}
pub(crate) use dispatch;
