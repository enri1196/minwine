//! `_create_locale` and `_free_locale`. The native run r1 shows that msvcrt
//! exports the first (D1332); the second goes with it, and what both do is
//! ucrtbase's (inferred).

use core::mem::offset_of;
use core::sync::atomic::{AtomicU16, Ordering};

use crt::abi::LocaleObject;
use crt::locale::{Locale, State};
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

use super::Vc;

/// The class bits of -128 to 255 on code pages 0 ("C") and 1252, which a
/// `_locale_t`'s `_pctype` points into; those below 0 are 0.
static PCTYPE: [[AtomicU16; 384]; 2] = [const { [const { AtomicU16::new(0) }; 384] }; 2];

fn pctype(locale: Locale) -> u64 {
    let table = &PCTYPE[usize::from(locale.codepage() == 1252)];
    for c in 0..256 {
        let bits = crt_text::string::narrow_at(Vc, locale, c, 0x1ff);
        table[128 + c as usize].store(bits as u16, Ordering::Relaxed);
    }
    table[128].as_ptr() as u64
}

/// `_locale_t _create_locale(int category, const char *locale)`: the names
/// `setlocale` takes; any other, and NULL, no locale.
#[unsafe(no_mangle)]
pub extern "C" fn _create_locale(category: i32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 || !(0..=5).contains(&category) {
        return 0;
    }
    let Some(state) = State(0).set_old(category, ptr::bytes(name, ptr::strlen(name))) else { return 0 };
    let block = crate::heap::alloc(size_of::<LocaleObject>() as u64, true);
    if block != 0 {
        let ctype = state.get(2);
        GuestPtr::<LocaleObject>::new(block).write(LocaleObject {
            locinfo: nt_types::narrow(block + offset_of!(LocaleObject, pctype) as u64),
            pctype: nt_types::narrow(pctype(ctype)),
            mb_cur_max: ctype.mb_max(),
            lc_codepage: ctype.codepage(),
            state: state.0,
            ..LocaleObject::default()
        });
    }
    block
}

/// `void _free_locale(_locale_t locale)`: NULL does nothing.
#[unsafe(no_mangle)]
pub extern "C" fn _free_locale(locale: Ptr) {
    crate::heap::release(nt_types::wide(locale));
}
