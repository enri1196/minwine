//! What oleaut32 asks of an `IDispatch`.

use com::hr;
use guest_common::ptr;
use nt_types::abi::{DispParams, IDispatchVtbl};

use crate::variant::Held;

pub const DISPID_VALUE: i32 = 0;
pub const DISPATCH_PROPERTYGET: u16 = 2;

/// The object's default property. Learn's list of errors has none for an
/// object without one, so whatever its `Invoke` says is a type mismatch.
pub fn default_value(obj: u64, lcid: u32) -> Result<Held, u32> {
    if obj == 0 {
        return Err(hr::DISP_E_BADVARTYPE);
    }
    let mut none = DispParams::default();
    let mut iid_null = [0u8; 16];
    let mut v = Held::new();
    guest_common::invoke!(
        obj,
        IDispatchVtbl.invoke(
            DISPID_VALUE,
            ptr::addr_of(&mut iid_null),
            lcid,
            DISPATCH_PROPERTYGET,
            ptr::addr_of(&mut none),
            v.addr(),
            0u64,
            0u64
        )
    )
    .map_err(|_| hr::DISP_E_TYPEMISMATCH)?;
    Ok(v)
}
