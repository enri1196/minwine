//! `_create_locale`. The native run r1 shows that msvcrt exports it (D1402);
//! what it does is ucrtbase's (inferred). Whether msvcrt exports a
//! `_free_locale` was not asked, so there is none here.

use core::sync::atomic::{AtomicU16, Ordering};

use crt::abi::LocaleObject;
use crt::locale::{Locale, State};
use crt_text::block::Block;
use crt_text::locale::LocalePtr;
use crt_text::ptr::cstr;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use super::Vc;

/// The class bits of -128 to 255 on code pages 0 ("C"), 1252 and 437, which a
/// `_locale_t`'s `_pctype` points into; those below 0 are 0.
static PCTYPE: [[AtomicU16; 384]; 3] = [const { [const { AtomicU16::new(0) }; 384] }; 3];

fn table_of(ctype: Locale) -> &'static [AtomicU16; 384] {
    &PCTYPE[match ctype {
        Locale::C | Locale::Utf8 => 0,
        Locale::Ansi => 1,
        Locale::Oem => 2,
    }]
}

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    for ctype in [Locale::C, Locale::Ansi, Locale::Oem] {
        for (c, entry) in (0..).zip(&table_of(ctype)[128..]) {
            entry.store(crt_text::string::narrow_at(Vc, ctype, c, 0x1ff) as u16, Ordering::Relaxed);
        }
    }
}

/// `_locale_t _create_locale(int category, const char *locale)`: the names
/// `setlocale` takes; any other, and NULL, no locale.
#[unsafe(no_mangle)]
pub extern "C" fn _create_locale(category: i32, name: GuestPtr<u8>) -> LocalePtr {
    if name.is_null() || !(0..=5).contains(&category) {
        return LocalePtr::null();
    }
    let name = cstr(name);
    crate::locale::looked_up(category, name);
    let Some(state) = State(0).set_old(category, name) else { return LocalePtr::null() };
    let Some(object) = Block::<_, LocaleObject>::zeroed(Vc, 1) else { return LocalePtr::null() };
    let ctype = state.get(2);
    let pctype: GuestPtr<u16> = ptr::start_of(&table_of(ctype)[128..]).cast();
    object.ptr().write(LocaleObject {
        locinfo: field!(object.ptr(), LocaleObject.pctype).arg(),
        pctype: pctype.arg(),
        mb_cur_max: ctype.mb_max(),
        lc_codepage: ctype.codepage(),
        state: state.0,
        ..LocaleObject::default()
    });
    object.into_raw()
}
