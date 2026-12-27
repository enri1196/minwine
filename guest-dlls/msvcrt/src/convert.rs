//! `strtol`, `strtoul`, `_strtoi64`, `_strtoui64`, `atoi` and `atof`
//! (M9 Task 46 step 2, D738): busybox's, over the cores
//! ucrtbase uses (D106, D1322). `long` is 32 bits. Out-of-range values saturate with
//! `ERANGE`. msvcrt has no invalid-parameter handler ABI here (D177): a
//! NULL string or a bad base sets `EINVAL` and returns 0.

use crt_text::convert::{atof_in, atoi_in, integer};
use guest_common::ptr::GuestPtr;

use crate::text::Vc;

macro_rules! strtoi {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr, $unit:ty;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: GuestPtr<$unit>, end: GuestPtr<GuestPtr<$unit>>, base: i32) -> $ret {
            integer(Vc, s, end, base, $signed, $bits) as $ret
        }
    )*};
}

strtoi! {
    strtol: i32, true, 32, u8;
    strtoul: u32, false, 32, u8;
    _strtoi64: i64, true, 64, u8;
    _strtoui64: u64, false, 64, u8;
}

/// `int atoi(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atoi(s: GuestPtr<u8>) -> i32 {
    atoi_in(Vc, s)
}

/// `double atof(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atof(s: GuestPtr<u8>) -> f64 {
    atof_in(Vc, s)
}
