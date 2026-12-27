//! What oleaut32 asks of an `IDispatch`.

use com::hr;
use guest_common::com::{IDispatch, guid_at};
use guest_common::ptr::GuestPtr;
use nt_types::abi::DispParams;

use crate::variant::Held;

pub const DISPID_VALUE: i32 = 0;
pub const DISPATCH_PROPERTYGET: u16 = 2;

/// The object's default property. Learn's list of errors has none for an
/// object without one, so whatever its `Invoke` says is a type mismatch.
pub fn default_value(object: GuestPtr<IDispatch>, lcid: u32) -> Result<Held, u32> {
    if object.is_null() {
        return Err(hr::DISP_E_BADVARTYPE);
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
    if answer & 0x8000_0000 != 0 {
        // What a call that failed leaves there is nobody's (COM's rule for
        // out-parameters).
        v.forgotten();
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    Ok(v)
}
