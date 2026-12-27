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
        if State(0).set_old(category, bytes).is_none() {
            return 0;
        }
        let set = |s: u32| State(s).set_old(category, bytes).map(|s| s.0);
        if let Ok(previous) = GLOBAL.try_update(Ordering::AcqRel, Ordering::Acquire, set)
            && matches!(category, 0 | 3 | 4)
            && Some(previous) != set(previous)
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
