//! `IsTextUnicode` (M11, D1281) over `rtl::textuni`.

use crate::ptr::{self, GuestPtr};

/// Without `result` every test is applied (Learn). A size below 0 is no text
/// (inferred). The text is read in place and may be large: a program that
/// changes it meanwhile gets the answer for some of both.
#[unsafe(no_mangle)]
pub extern "system" fn IsTextUnicode(text: GuestPtr<u8>, size: i32, result: GuestPtr<u32>) -> u32 {
    let size = if text.is_null() { 0 } else { usize::try_from(size).unwrap_or(0) };
    let asked = (!result.is_null()).then(|| result.read());
    let (yes, passed) = rtl::textuni::is_unicode(ptr::bytes(text.addr(), size), asked);
    if !result.is_null() {
        result.write(passed);
    }
    yes.into()
}
