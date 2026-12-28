//! Custom data as `ITypeLib2` and `ITypeInfo2` give it.

use automation::typelib::Custom;
use com::hr;
use guest_common::com::Guid;
use guest_common::field;
use guest_common::object::{Answer, OK};
use guest_common::ptr::GuestPtr;
use nt_types::abi::{self, CustData, CustDataItem, Variant};
use nt_types::wide;

use super::{desc, there};
use crate::base::{HEAP, Vector, push};
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::variant::{Held, VariantClear, VariantInit};

/// The value of a GUID; `VT_EMPTY` when it has none ([MS-OAUT] 3.9.4.5).
pub fn one(all: &[Custom<ProcessHeap>], guid: &Guid) -> Result<Held, u32> {
    all.iter().find(|c| c.guid == *guid).map_or(Ok(Held::new()), |c| desc::value(&c.value))
}

/// The GUID that is asked for, and the program's VARIANT, empty.
pub fn asked(guid: GuestPtr<Guid>, out: GuestPtr<Variant>) -> Result<Guid, u32> {
    let out = there(out)?;
    let guid = there(guid)?.read();
    VariantInit(out);
    Ok(guid)
}

/// All of them, still ours.
pub fn all(all: &[Custom<ProcessHeap>]) -> Result<Vector<(Guid, Held)>, u32> {
    let mut v = Vector::new_in(HEAP);
    for c in all {
        push(&mut v, (c.guid, desc::value(&c.value)?))?;
    }
    Ok(v)
}

/// Give them to the program, which frees them with `ClearCustData`. `out` was
/// touched before they were made.
pub fn give(all: Vector<(Guid, Held)>, out: GuestPtr<CustData>) -> Answer {
    let mut head = CustData { count: all.len() as u32, ..Default::default() };
    if !all.is_empty() {
        let room = CoTaskBlock::new((all.len() * size_of::<CustDataItem>()) as u64).ok_or(hr::E_OUTOFMEMORY)?;
        let to = GuestPtr::<CustDataItem>::new(room.into_raw());
        for (i, (g, v)) in all.into_iter().enumerate() {
            let at = to.add(i);
            at.write(CustDataItem { guid: abi::Guid::from_bytes(g), ..Default::default() });
            v.give(field!(at, CustDataItem.value));
        }
        head.items = to.arg();
    }
    out.write(head);
    OK
}

/// `void ClearCustData(LPCUSTDATA pCustData)`: free what [`give`] gave. The
/// program's structure is empty before anything is freed.
pub extern "system" fn ClearCustData(data: GuestPtr<CustData>) {
    if data.is_null() {
        return;
    }
    let d = data.read();
    data.write(CustData::default());
    if let Some(room) = CoTaskBlock::from_raw(wide(d.items)) {
        let items = GuestPtr::<CustDataItem>::new(room.addr());
        for i in 0..d.count as usize {
            VariantClear(field!(items.add(i), CustDataItem.value));
        }
    }
}
