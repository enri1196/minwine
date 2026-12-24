//! msvcrt-owned global locales and per-thread public lconv buffers (D177).
use crate::errno::{self, Ptd};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use crt::locale::{LconvGeneration, Locale, State};
use guest_common::{field, ptr};
use nt_types::Ptr;

#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __mb_cur_max: AtomicI32 = AtomicI32::new(1);
static GLOBAL: AtomicU32 = AtomicU32::new(0);
static GENERATION: LconvGeneration = LconvGeneration::initial();
static UNSIGNED: AtomicBool = AtomicBool::new(false);
pub fn init() {}
pub fn state() -> State {
    State(GLOBAL.load(Ordering::Acquire))
}
pub fn file_codepage() -> u32 {
    if state().get(2) == Locale::Utf8 { 65001 } else { 0 }
}
#[unsafe(no_mangle)]
pub extern "C" fn setlocale(category: i32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if !(0..=5).contains(&category) {
        errno::set(errno::EINVAL);
        return 0;
    }
    if name != 0 {
        let bytes = ptr::bytes(name, ptr::strlen(name));
        let Some(locale) = Locale::lookup(bytes) else {
            return 0;
        };
        if let Ok(previous) =
            GLOBAL.try_update(Ordering::AcqRel, Ordering::Acquire, |s| Some(State(s).set(category, locale).0))
            && matches!(category, 0 | 3 | 4)
            && previous != State(previous).set(category, locale).0
        {
            GENERATION.bump();
        }
        __mb_cur_max.store(state().get(2).mb_max(), Ordering::Release);
    }
    if name != 0 && matches!(category, 0 | 3 | 4) {
        refresh_lconv(GENERATION.current());
    }
    let s = state();
    if category == 0 {
        guest_common::locale::describe(field!(errno::ptd(), Ptd.locale_query).addr(), s)
    } else {
        s.get(category).name().as_ptr() as u64
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn localeconv() -> u64 {
    let ptd = errno::ptd();
    if let Some(generation) = GENERATION.refresh_generation(field!(ptd, Ptd.lconv_generation).read()) {
        refresh_lconv(generation);
    }
    field!(ptd, Ptd.lconv).addr()
}
fn refresh_lconv(generation: u32) {
    let ptd = errno::ptd();
    guest_common::locale::lconv(field!(ptd, Ptd.lconv).addr(), state(), UNSIGNED.load(Ordering::Acquire));
    field!(ptd, Ptd.lconv_generation).write(generation);
}
#[unsafe(no_mangle)]
pub extern "C" fn __lconv_init() -> i32 {
    UNSIGNED.store(true, Ordering::Release);
    GENERATION.bump();
    refresh_lconv(GENERATION.current());
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_codepage_func() -> u32 {
    state().get(2).codepage()
}
#[unsafe(no_mangle)]
pub extern "C" fn ___mb_cur_max_func() -> i32 {
    state().get(2).mb_max()
}

/// Stateless encoding adapters use this DLL's selected code page, never UCRT state.
pub fn mb_to_wide(bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    let b = *bytes.first()?;
    if state().get(2) == Locale::C {
        return Some(([u16::from(b), 0], 1, 1));
    }
    let cp = file_codepage();
    let n = if cp == 65001 {
        match b {
            0..=0x7f => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return None,
        }
    } else {
        1
    };
    let input = bytes.get(..n)?;
    let mut out = [0u16; 2];
    let count = crate::imports::MultiByteToWideChar(cp, 8, input.as_ptr() as u64, n as i32, out.as_mut_ptr() as u64, 2);
    (count > 0).then_some((out, count as usize, n))
}
pub fn wide_to_mb(c: u32) -> Option<([u8; 4], usize)> {
    if state().get(2) == Locale::C {
        return (c < 256).then_some(([c as u8, 0, 0, 0], 1));
    }
    let mut units = [0; 2];
    let n = char::from_u32(c)?.encode_utf16(&mut units).len();
    let mut bytes = [0; 4];
    let mut used = 0u32;
    let cp = file_codepage();
    let count = crate::imports::WideCharToMultiByte(
        cp,
        if cp == 65001 { 0x80 } else { 0 },
        units.as_ptr() as u64,
        n as i32,
        bytes.as_mut_ptr() as u64,
        4,
        0,
        if cp == 65001 { 0 } else { &mut used as *mut u32 as u64 },
    );
    (count > 0 && used == 0).then_some((bytes, count as usize))
}
