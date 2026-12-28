//! The untyped forms that the controls and the type libraries still use, until
//! they are converted too (D1489).

use guest_common::com::{Com, IUnknown};
use guest_common::field;
use guest_common::object;
use guest_common::ptr::GuestPtr;
use nt_types::abi::Variant;

use crate::bstr::Bstr;
use crate::imports::HeapBlock;
use crate::variant::{Arms, Held};

pub fn typed(c: object::Com) -> Com<IUnknown> {
    Com::from_raw(GuestPtr::new(c.into_raw())).expect("an object's address")
}

fn at(v: u64) -> GuestPtr<Variant> {
    GuestPtr::new(v)
}

pub fn vt_of(v: u64) -> u16 {
    field!(at(v), Variant.vt).read()
}

pub fn set_vt(v: u64, t: u16) {
    field!(at(v), Variant.vt).write(t);
}

/// A pointer in the union.
pub fn ptr_value(v: u64) -> u64 {
    at(v).read().pointer::<u8>().addr()
}

pub fn record_info(v: u64) -> u64 {
    at(v).read().description().addr()
}

pub fn free(p: u64) {
    drop(Bstr::from_raw(GuestPtr::new(p)));
}

pub fn byte_len(p: u64) -> u32 {
    crate::bstr::byte_len(GuestPtr::new(p))
}

impl Bstr {
    pub fn take(p: u64) -> Option<Bstr> {
        Bstr::from_raw(GuestPtr::new(p))
    }

    pub fn addr(&self) -> u64 {
        self.ptr().addr()
    }

    pub fn into_addr(self) -> u64 {
        self.into_raw().addr()
    }
}

impl Held {
    pub fn addr(&mut self) -> u64 {
        self.at().addr()
    }

    pub fn copy_of(v: u64) -> Result<Held, u32> {
        Held::copy(at(v))
    }

    pub fn give_to(self, v: u64) {
        self.give(at(v));
    }

    /// A record in a block of its own, and a reference to its description.
    pub fn record_of(record: u64, info: object::Com) -> Held {
        let info = Com::from_raw(GuestPtr::new(info.into_raw())).expect("an object's address");
        Held::record(HeapBlock::from_raw(record).expect("a record's block"), info)
    }
}
