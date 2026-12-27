//! Names: the hash a type library looks them up by, and the second names of
//! months (D1320).

use automation::hash;
use com::hr;
use guest_common::ptr::{self, GuestPtr, GuestSlice, write_ptr};
use nt_types::{Ptr, narrow, wide};

use crate::imports::{self as k, HeapBlock};

/// `ULONG LHashValOfNameSysA(SYSKIND syskind, LCID lcid, LPCSTR szName)`. The
/// system makes no difference ([MS-OAUT] 2.2.51 has none); no name is 0.
pub extern "system" fn LHashValOfNameSysA(_system: u32, lcid: u32, name: Ptr) -> u32 {
    let name = wide(name);
    if name == 0 {
        return 0;
    }
    hash::of_name(lcid, GuestSlice::<u8>::new(GuestPtr::new(name), ptr::strlen(name)).iter())
}

/// `ULONG LHashValOfNameSys(SYSKIND syskind, LCID lcid, const OLECHAR
/// *szName)`: of the name in the ANSI code page ([MS-OAUT] 2.2.50.2).
pub extern "system" fn LHashValOfNameSys(system: u32, lcid: u32, name: Ptr) -> u32 {
    if name == 0 {
        return 0;
    }
    let n = k::WideCharToMultiByte(0, 0, wide(name), -1, 0, 0, 0, 0);
    let Some(block) = u64::try_from(n).ok().filter(|&n| n > 0).and_then(HeapBlock::new) else { return 0 };
    k::WideCharToMultiByte(0, 0, wide(name), -1, block.addr(), n, 0, 0);
    LHashValOfNameSysA(system, lcid, narrow(block.addr()))
}

/// One character of `s` from byte `i`, and where the next begins. All of
/// these names are in the basic plane, in one or two bytes each.
const fn unit(s: &[u8], i: usize) -> (u16, usize) {
    match s[i] {
        b @ 0..0x80 => (b as u16, i + 1),
        b @ 0xC0..0xE0 => ((b as u16 & 0x1F) << 6 | s[i + 1] as u16 & 0x3F, i + 2),
        _ => panic!("a character of more than two bytes"),
    }
}

const fn utf16_len(s: &str) -> usize {
    let (mut n, mut i) = (0, 0);
    while i < s.len() {
        i = unit(s.as_bytes(), i).1;
        n += 1;
    }
    n
}

const fn units<const N: usize>(s: &str) -> [u16; N] {
    let (mut out, mut n, mut i) = ([0; N], 0, 0);
    while i < s.len() {
        (out[n], i) = unit(s.as_bytes(), i);
        n += 1;
    }
    out
}

/// The names of a language's months, as pointers to NUL-terminated text, and
/// a NULL.
type Months = [Option<&'static u16>; 13];

macro_rules! months {
    ($($name:literal)*) => {
        [$({
            const LEN: usize = utf16_len($name);
            static TEXT: [u16; LEN + 1] = units($name);
            Some(&TEXT[0])
        },)* None]
    };
}

/// The months of the Hijri calendar.
static ARABIC: Months = months!["محرم" "صفر" "ربيع الأول" "ربيع الثاني" "جمادى الأولى" "جمادى الثانية" "رجب" "شعبان"
    "رمضان" "شوال" "ذو القعدة" "ذو الحجة"];
/// The names after a day's number, which Polish and Russian put in the
/// genitive: "5 maja".
static POLISH: Months = months!["stycznia" "lutego" "marca" "kwietnia" "maja" "czerwca" "lipca" "sierpnia" "września"
    "października" "listopada" "grudnia"];
static RUSSIAN: Months = months!["января" "февраля" "марта" "апреля" "мая" "июня" "июля" "августа" "сентября"
    "октября" "ноября" "декабря"];

/// `HRESULT GetAltMonthNames(LCID lcid, LPOLESTR **prgp)`: the "secondary
/// (alternate) month names", which Learn calls "useful for Hijri, Polish and
/// Russian": an array of the names and a NULL, which stays the DLL's. TRUE,
/// or FALSE and NULL for any other language, as Learn says though the
/// prototype has an `HRESULT`. The locale data of `GetCalendarInfoW` has none
/// of these languages, so the names are here.
pub extern "system" fn GetAltMonthNames(lcid: u32, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let names = match lcid & 0x3FF {
        0x01 => &ARABIC,
        0x15 => &POLISH,
        0x19 => &RUSSIAN,
        _ => {
            write_ptr(wide(out), 0);
            return 0;
        }
    };
    write_ptr(wide(out), names.as_ptr() as u64);
    1
}
