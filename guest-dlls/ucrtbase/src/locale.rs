//! D107 locale subset; independent categories and per-thread snapshots (D177).
use crate::errno::{self, field};
use core::sync::atomic::{AtomicU32, Ordering};
use crt::locale::{Locale, State};
use guest_common::ptr;

static GLOBAL: AtomicU32 = AtomicU32::new(0);

pub fn state() -> State {
    let ptd = errno::ptd();
    if ptr::read_u32(ptd + field::LOCALE_MODE) == 1 {
        State(ptr::read_u32(ptd + field::LOCALE_STATE))
    } else {
        State(GLOBAL.load(Ordering::Acquire))
    }
}

pub fn configure(kind: i32) -> i32 {
    let ptd = errno::ptd();
    let slot = ptd + field::LOCALE_MODE;
    let old = if ptr::read_u32(slot) == 1 { 1 } else { 2 };
    match kind {
        0 => {}
        1 => {
            if old != 1 {
                ptr::write_u32(ptd + field::LOCALE_STATE, GLOBAL.load(Ordering::Acquire));
            }
            ptr::write_u32(slot, 1);
        }
        2 | -1 => ptr::write_u32(slot, 2),
        _ => return crate::invalid::fail(-1),
    }
    old
}

#[unsafe(no_mangle)]
pub extern "C" fn setlocale(category: i32, name: u64) -> u64 {
    if !(0..=5).contains(&category) {
        return crate::invalid::fail(0);
    }
    if name != 0 {
        let Some(locale) = Locale::lookup(crate::ptr::cstr(name)) else { return 0 };
        let ptd = errno::ptd();
        if ptr::read_u32(ptd + field::LOCALE_MODE) == 1 {
            let slot = ptd + field::LOCALE_STATE;
            ptr::write_u32(slot, State(ptr::read_u32(slot)).set(category, locale).0);
        } else {
            let _ =
                GLOBAL.fetch_update(Ordering::AcqRel, Ordering::Acquire, |s| Some(State(s).set(category, locale).0));
        }
    }
    if name != 0 && matches!(category, 0 | 3 | 4) {
        localeconv();
    }
    let s = state();
    if category == 0 {
        guest_common::locale::describe(errno::ptd() + field::LOCALE_QUERY, s)
    } else {
        s.get(category).name().as_ptr() as u64
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn localeconv() -> u64 {
    guest_common::locale::lconv(errno::ptd() + field::LCONV, state(), false)
}
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_codepage_func() -> u32 {
    state().get(2).codepage()
}
#[unsafe(no_mangle)]
pub extern "C" fn ___mb_cur_max_func() -> i32 {
    state().get(2).mb_max()
}
/// CRT paths use ACP for C and ANSI, UTF-8 only when explicitly selected.
pub fn file_codepage() -> u32 {
    if state().get(2) == Locale::Utf8 { 65001 } else { 0 }
}

pub fn mb_to_wide(bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    let first = *bytes.first()?;
    match state().get(2) {
        Locale::C => Some(([u16::from(first), 0], 1, 1)),
        Locale::Ansi => Some(([rtl::cp1252::to_unicode(first), 0], 1, 1)),
        Locale::Utf8 => {
            let n = match first {
                0..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return None,
            };
            let ch = core::str::from_utf8(bytes.get(..n)?).ok()?.chars().next()?;
            let mut buf = [0; 2];
            let units = ch.encode_utf16(&mut buf).len();
            Some((buf, units, n))
        }
    }
}
pub fn wide_to_mb(c: u32) -> Option<([u8; 4], usize)> {
    match state().get(2) {
        Locale::C => (c < 256).then_some(([c as u8, 0, 0, 0], 1)),
        Locale::Ansi => Some(([rtl::cp1252::from_unicode(u16::try_from(c).ok()?)?, 0, 0, 0], 1)),
        Locale::Utf8 => {
            let mut b = [0; 4];
            let n = char::from_u32(c)?.encode_utf8(&mut b).len();
            Some((b, n))
        }
    }
}
fn read_character(src: u64, max: usize) -> Option<([u16; 2], usize, usize)> {
    if max == 0 {
        return None;
    }
    let mut bytes = [0; 4];
    bytes[0] = ptr::read_u8(src);
    let n = if state().get(2) == Locale::Utf8 {
        match bytes[0] {
            0..=0x7f => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return None,
        }
    } else {
        1
    };
    if max < n {
        return None;
    }
    for (i, byte) in bytes.iter_mut().enumerate().take(n).skip(1) {
        *byte = ptr::read_u8(src + i as u64);
        if *byte == 0 {
            return None;
        }
    }
    mb_to_wide(&bytes[..n])
}
#[unsafe(no_mangle)]
pub extern "C" fn mbtowc(out: u64, src: u64, max: usize) -> i32 {
    if src == 0 {
        return 0;
    }
    let Some((units, count, bytes)) = read_character(src, max) else {
        errno::set(errno::EILSEQ);
        return -1;
    };
    if count != 1 {
        errno::set(errno::EILSEQ);
        return -1;
    }
    if out != 0 {
        ptr::write_u16(out, units[0]);
    }
    if units[0] == 0 { 0 } else { bytes as i32 }
}
#[unsafe(no_mangle)]
pub extern "C" fn wctomb(out: u64, unit: u16) -> i32 {
    if out == 0 {
        return 0;
    }
    let Some((b, n)) = wide_to_mb(u32::from(unit)) else {
        errno::set(errno::EILSEQ);
        return -1;
    };
    for (i, &v) in b[..n].iter().enumerate() {
        ptr::write_u8(out + i as u64, v);
    }
    n as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn mbstowcs(out: u64, src: u64, max: usize) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail(usize::MAX);
    }
    let (mut bytes, mut written) = (0, 0);
    while out == 0 || written < max {
        let Some((units, n, used)) = read_character(src + bytes, 4) else {
            errno::set(errno::EILSEQ);
            return usize::MAX;
        };
        if out != 0 && n > max - written {
            break;
        }
        if out != 0 {
            for (i, &u) in units[..n].iter().enumerate() {
                ptr::write_u16(out + 2 * (written + i) as u64, u);
            }
        }
        if units[0] == 0 {
            break;
        }
        written += n;
        bytes += used as u64;
    }
    written
}
#[unsafe(no_mangle)]
pub extern "C" fn wcstombs(out: u64, src: u64, max: usize) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail(usize::MAX);
    }
    let (mut units, mut written) = (0, 0);
    while out == 0 || written < max {
        let u = ptr::read_u16(src + 2 * units);
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && state().get(2) == Locale::Utf8 {
            let low = ptr::read_u16(src + 2 * units + 2);
            if !(0xdc00..=0xdfff).contains(&low) {
                errno::set(errno::EILSEQ);
                return usize::MAX;
            }
            c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
            used = 2;
        }
        let Some((b, n)) = wide_to_mb(c) else {
            errno::set(errno::EILSEQ);
            return usize::MAX;
        };
        if out != 0 && n > max - written {
            break;
        }
        if out != 0 {
            for (i, &v) in b[..n].iter().enumerate() {
                ptr::write_u8(out + (written + i) as u64, v);
            }
        }
        if u == 0 {
            break;
        }
        written += n;
        units += used;
    }
    written
}
