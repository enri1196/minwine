//! What oleaut32 asks of an `IDispatch`.

use com::hr;
use guest_common::com::{IDispatch, guid_at};
use guest_common::ptr::GuestPtr;
use nt_types::abi::DispParams;

use crate::variant::Held;

pub const DISPID_VALUE: i32 = 0;
pub const DISPATCH_PROPERTYGET: u16 = 2;

/// What a default property that failed is to a caller: `Invoke`'s answer and what
/// it left in the result.
pub type Failure = fn(u32, Held) -> u32;

/// `VariantChangeType`'s way: the result is cleared, and the answer is always the
/// same (native run D16).
pub fn mismatch(_answer: u32, left: Held) -> u32 {
    drop(left);
    hr::DISP_E_TYPEMISMATCH
}

/// The way of `VarAdd` and its kin: the answer is `Invoke`'s, and what it left is
/// nobody's, as COM has it of the out-parameters of a call that failed (native run
/// D16).
pub fn own_answer(answer: u32, left: Held) -> u32 {
    left.forgotten();
    answer
}

/// The object's default property; none has none (native run D17).
pub fn default_value(object: GuestPtr<IDispatch>, lcid: u32, failed: Failure) -> Result<Held, u32> {
    if object.is_null() {
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    let mut none = DispParams::default();
    let mut v = Held::new();
    let answer = object.invoke(
        DISPID_VALUE,
        guid_at(&[0; 16]),
        lcid,
        DISPATCH_PROPERTYGET,
        GuestPtr::of(&mut none),
        v.at(),
        GuestPtr::null(),
        GuestPtr::null(),
    );
    if answer & 0x8000_0000 != 0 { Err(failed(answer, v)) } else { Ok(v) }
}
