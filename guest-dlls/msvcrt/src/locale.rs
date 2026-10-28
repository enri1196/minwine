//! The "C" locale's `struct lconv` (D118); the rest of the locale work is
//! Task 18 (D107).
//!
//! msvcrt's x64 `lconv` is ten `char *` fields (`decimal_point` to
//! `negative_sign`) and eight `char` fields (`int_frac_digits` to
//! `n_sign_posn`): 88 bytes. In the "C" locale `decimal_point` is `"."`,
//! the other strings are empty and the `char` fields are `CHAR_MAX`.
//! `__lconv_init` is what startup code compiled with unsigned `char`
//! (`/J`) calls: it turns those fields to `UCHAR_MAX`, which is what
//! `CHAR_MAX` is in such a program.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

const STRINGS: usize = 10;
/// The eight `char` fields, in the word after the strings.
const CHARS: usize = STRINGS;
const CHAR_MAX: u64 = 0x7F7F_7F7F_7F7F_7F7F;
const UCHAR_MAX: u64 = u64::MAX;

/// `__mb_cur_max` (`int`): the most bytes of a multibyte character in
/// the current locale, 1 in the "C" locale (D107).
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __mb_cur_max: AtomicI32 = AtomicI32::new(1);

static DOT: [u8; 2] = *b".\0";
static EMPTY: [u8; 1] = [0];

static LCONV: [AtomicU64; STRINGS + 1] = [const { AtomicU64::new(0) }; STRINGS + 1];

/// Called from `DLL_PROCESS_ATTACH`: fill in the "C" locale.
pub fn init() {
    LCONV[0].store(DOT.as_ptr() as u64, Ordering::Relaxed);
    for field in &LCONV[1..STRINGS] {
        field.store(EMPTY.as_ptr() as u64, Ordering::Relaxed);
    }
    LCONV[CHARS].store(CHAR_MAX, Ordering::Relaxed);
}

/// The address of the "C" locale's `lconv`, for `localeconv`.
pub fn lconv() -> u64 {
    LCONV.as_ptr() as u64
}

/// `int __lconv_init(void)`: always 0.
#[unsafe(no_mangle)]
pub extern "C" fn __lconv_init() -> i32 {
    LCONV[CHARS].store(UCHAR_MAX, Ordering::Relaxed);
    0
}
