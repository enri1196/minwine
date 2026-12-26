//! Custom data as `ITypeLib2` and `ITypeInfo2` give it.

use automation::typelib::Custom;
use com::hr;
use guest_common::object::{Answer, OK, read_guid};
use guest_common::ptr::GuestPtr;
use nt_types::abi::{CustData, CustDataItem};
use nt_types::{Ptr, narrow, wide};

use super::desc;
use crate::base::{HEAP, Vector, push};
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::variant::{Held, VariantClear, VariantInit};

/// The value of the GUID at `guid`; `VT_EMPTY` when it has none ([MS-OAUT]
/// 3.9.4.5).
pub fn one(all: &[Custom<ProcessHeap>], guid: &[u8; 16]) -> Result<Held, u32> {
    all.iter().find(|c| c.guid == *guid).map_or(Ok(Held::new()), |c| desc::value(&c.value))
}

/// The GUID that is asked for, and the program's VARIANT, empty.
pub fn asked(guid: u64, out: u64) -> Result<[u8; 16], u32> {
    if out == 0 || guid == 0 {
        return Err(hr::E_INVALIDARG);
    }
    VariantInit(narrow(out));
    Ok(read_guid(guid))
}

/// All of them, still ours.
pub fn all(all: &[Custom<ProcessHeap>]) -> Result<Vector<([u8; 16], Held)>, u32> {
    let mut v = Vector::new_in(HEAP);
    for c in all {
        push(&mut v, (c.guid, desc::value(&c.value)?))?;
    }
    Ok(v)
}

/// Give them to the program, which frees them with `ClearCustData`.
pub fn give(all: Vector<([u8; 16], Held)>, out: u64) -> Answer {
    let mut head = CustData { count: all.len() as u32, ..Default::default() };
    if !all.is_empty() {
        let room = CoTaskBlock::new((all.len() * size_of::<CustDataItem>()) as u64).ok_or(hr::E_OUTOFMEMORY)?;
        head.items = narrow(room.into_raw());
    }
    let to = GuestPtr::<CustDataItem>::new(wide(head.items));
    for (i, (g, v)) in all.into_iter().enumerate() {
        let at = to.add(i);
        at.write(CustDataItem { guid: desc::guid(&g), ..Default::default() });
        v.give(guest_common::field!(at, CustDataItem.value).addr());
    }
    GuestPtr::<CustData>::new(out).write(head);
    OK
}

/// `void ClearCustData(LPCUSTDATA pCustData)`: free what [`give`] gave.
pub extern "system" fn ClearCustData(data: Ptr) {
    if data == 0 {
        return;
    }
    let head = GuestPtr::<CustData>::new(wide(data));
    let d = head.read();
    let items = GuestPtr::<CustDataItem>::new(wide(d.items));
    if d.items != 0 {
        for i in 0..d.count as usize {
            VariantClear(narrow(guest_common::field!(items.add(i), CustDataItem.value).addr()));
        }
        drop(CoTaskBlock::from_raw(wide(d.items)));
    }
    head.write(CustData::default());
}
