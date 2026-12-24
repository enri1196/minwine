//! `strtol`, `strtoul`, `_strtoi64`, `_strtoui64`, `atoi`, `atol`, `strtod` and `atof`
//! (M9 Task 46 step 2, D738): busybox's, over `crt::strto` as ucrtbase's
//! are (D106). `long` is 32 bits. Out-of-range values saturate with
//! `ERANGE`. msvcrt has no invalid-parameter handler ABI here (D177): a
//! NULL string or a bad base sets `EINVAL` and returns 0.

use crt::strto;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

use crate::errno::{self, EINVAL, ERANGE};

fn at8(s: u64) -> impl Fn(usize) -> u32 {
    move |i| u32::from(GuestPtr::<u8>::new(s).add(i).read())
}

fn integer(s: u64, end: u64, base: i32, signed: bool, bits: u32) -> u64 {
    if end != 0 {
        ptr::write_ptr(end, s);
    }
    if s == 0 || base == 1 || !(0..=36).contains(&base) {
        errno::set(EINVAL);
        return 0;
    }
    let r = strto::int(at8(s), base as u32, signed, bits);
    if end != 0 && r.end > 0 {
        ptr::write_ptr(end, s + r.end as u64);
    }
    if r.overflow {
        errno::set(ERANGE);
    }
    r.value
}

macro_rules! strtoi {
    ($($name:ident: $ret:ty, $signed:expr, $bits:expr;)*) => {$(
        #[doc = concat!("`", stringify!($name), "(s, end, base)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(s: Ptr, end: Ptr, base: i32) -> $ret {
            integer(nt_types::wide(s), nt_types::wide(end), base, $signed, $bits) as $ret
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
    let s = nt_types::wide(s);
    integer(s, 0, 10, true, 32) as i32
}

/// `double atof(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atof(s: Ptr) -> f64 {
    strtod(s, 0)
}

/// `long atol(const char *s)`
#[unsafe(no_mangle)]
pub extern "C" fn atol(s: Ptr) -> i32 {
    atoi(s)
}

/// `double strtod(const char *s, char **end)`: out of range is an infinity
/// or 0 with `ERANGE`.
#[unsafe(no_mangle)]
pub extern "C" fn strtod(s: Ptr, end: Ptr) -> f64 {
    let (s, end) = (nt_types::wide(s), nt_types::wide(end));
    if end != 0 {
        ptr::write_ptr(end, s);
    }
    if s == 0 {
        errno::set(EINVAL);
        return 0.0;
    }
    let r = strto::float(at8(s));
    if end != 0 && r.end > 0 {
        ptr::write_ptr(end, s + r.end as u64);
    }
    if r.range {
        errno::set(ERANGE);
    }
    r.value
}
