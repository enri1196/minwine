//! `strtol`, `strtoul`, `_strtoi64`, `_strtoui64`, `atoi` and `atof`
//! (M9 Task 46 step 2, D738): busybox's, over the cores
//! ucrtbase uses (D106, D1191). `long` is 32 bits. Out-of-range values saturate with
//! `ERANGE`. msvcrt has no invalid-parameter handler ABI here (D177): a
//! NULL string or a bad base sets `EINVAL` and returns 0.

use crt_text::convert::{atof_in, atoi_in, integer};
use nt_types::Ptr;

use crate::text::Vc;

macro_rules! strtoi {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: Ptr, end: Ptr, base: i32) -> $ret {
            integer(Vc, nt_types::wide(s), nt_types::wide(end), base, $signed, $bits, false) as $ret
        }
    )*};
}

strtoi! {
    strtol: i32, true, 32;
    strtoul: u32, false, 32;
    _strtoi64: i64, true, 64;
    _strtoui64: u64, false, 64;
}

/// `int atoi(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atoi(s: Ptr) -> i32 {
    atoi_in(Vc, nt_types::wide(s))
}

/// `double atof(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atof(s: Ptr) -> f64 {
    atof_in(Vc, nt_types::wide(s))
}
