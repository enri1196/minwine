//! `IsTextUnicode` (M11, D1281) over `rtl::textuni`.

use guest_common::ptr;
use nt_types::{Ptr, wide};

/// Without `result` every test is applied (Learn). A size below 0 is no text
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IsTextUnicode(text: Ptr, size: i32, result: Ptr) -> u32 {
    let text = ptr::bytes(wide(text), if text == 0 { 0 } else { usize::try_from(size).unwrap_or(0) });
    let asked = (result != 0).then(|| ptr::read_u32(wide(result)));
    let (yes, passed) = rtl::textuni::is_unicode(text, asked);
    if result != 0 {
        ptr::write_u32(wide(result), passed);
    }
    yes.into()
}
