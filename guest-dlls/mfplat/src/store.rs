//! An attribute store: IMFAttributes' items, in the order they were first
//! set (GetItemByIndex's order).

use alloc::vec::Vec;

use guest_common::com::IUnknown;
use mfcore::{Guid, Value};

use crate::imports::ProcessHeap;
use crate::ptr::GuestPtr;

/// A value the store owns.
pub enum Owned {
    U32(u32),
    U64(u64),
    F64(f64),
    Guid(Guid),
    Str(Vec<u16, ProcessHeap>),
    Blob(Vec<u8, ProcessHeap>),
    /// An interface the store holds a reference on (or NULL).
    Unknown(GuestPtr<IUnknown>),
}

impl Owned {
    pub fn view(&self) -> Value<'_> {
        match self {
            Owned::U32(v) => Value::U32(*v),
            Owned::U64(v) => Value::U64(*v),
            Owned::F64(v) => Value::F64(*v),
            Owned::Guid(v) => Value::Guid(*v),
            Owned::Str(v) => Value::Str(v),
            Owned::Blob(v) => Value::Blob(v),
            Owned::Unknown(v) => Value::Unknown(v.addr()),
        }
    }

    /// An owned copy of `v`; `None` without memory.
    pub fn from_view(v: &Value<'_>) -> Option<Owned> {
        Some(match *v {
            Value::U32(x) => Owned::U32(x),
            Value::U64(x) => Owned::U64(x),
            Value::F64(x) => Owned::F64(x),
            Value::Guid(x) => Owned::Guid(x),
            Value::Str(s) => Owned::Str(copy(s)?),
            Value::Blob(b) => Owned::Blob(copy(b)?),
            Value::Unknown(p) => Owned::Unknown(GuestPtr::new(p)),
        })
    }
}

fn copy<T: Copy>(s: &[T]) -> Option<Vec<T, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(s.len()).ok()?;
    v.extend_from_slice(s);
    Some(v)
}

pub struct Store {
    pub items: Vec<(Guid, Owned), ProcessHeap>,
}

impl Store {
    pub fn get(&self, key: &Guid) -> Option<&Owned> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Set `key` to `v`: the interface the old value held (to release
    /// once the lock is dropped), or `None` without memory.
    pub fn set(&mut self, key: Guid, v: Owned) -> Option<GuestPtr<IUnknown>> {
        if let Some(slot) = self.items.iter_mut().find(|(k, _)| *k == key) {
            let old = core::mem::replace(&mut slot.1, v);
            return Some(held(&old));
        }
        self.items.try_reserve(1).ok()?;
        self.items.push((key, v));
        Some(GuestPtr::null())
    }

    /// Delete `key`: the interface it held, NULL for none.
    pub fn delete(&mut self, key: &Guid) -> GuestPtr<IUnknown> {
        match self.items.iter().position(|(k, _)| k == key) {
            Some(i) => held(&self.items.remove(i).1),
            None => GuestPtr::null(),
        }
    }

    /// Delete everything; `release` gets each interface held.
    pub fn clear(&mut self, mut release: impl FnMut(GuestPtr<IUnknown>)) {
        for (_, v) in self.items.iter() {
            let p = held(v);
            if !p.is_null() {
                release(p);
            }
        }
        self.items.clear();
    }
}

fn held(v: &Owned) -> GuestPtr<IUnknown> {
    if let Owned::Unknown(p) = v { *p } else { GuestPtr::null() }
}

impl Default for Store {
    fn default() -> Self {
        Store { items: Vec::new_in(ProcessHeap::new()) }
    }
}
