//! gdi32's guest-pointer boundary: guest_common's helpers.

pub use guest_common::ptr::*;
use nt_types::Ptr;

/// The place that a pointer in one of `nt_types::abi`'s structures names.
pub const fn place<T>(p: Ptr) -> GuestPtr<T> {
    GuestPtr::new(nt_types::wide(p))
}

/// The function to call, which is there for a NULL as well: calling it is the
/// program's access violation, as on Windows.
pub const fn called<F: Signature>(f: FnPtr<F>) -> GuestFn<F> {
    GuestFn::new(f.addr())
}

macro_rules! pods {
    ($($t:ident)*) => { $(
        // SAFETY: a `#[repr(transparent)]` pointer-sized word, of which any value is
        // one.
        unsafe impl Pod for crate::handle::$t {}
    )* };
}
pods! { HDc HGdiObj HBitmap HBrush HPen HFont HPalette HRgn HColorSpace HEnhMetafile HMetafile HFontMemory }
