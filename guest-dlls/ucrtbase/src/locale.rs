//! D107 locale subset; independent categories and per-thread snapshots (D177).
use crate::errno::{self, field};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use crt::locale::{LconvGeneration, Locale, State};
use crt::secure::{EILSEQ, EINVAL, ERANGE, Pending, STRUNCATE, Step, TRUNCATE, utf8_step};
use guest_common::ptr;

static GLOBAL: AtomicU32 = AtomicU32::new(0);
static GENERATION: LconvGeneration = LconvGeneration::initial();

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
    if kind != 0 && (if kind == 1 { 1 } else { 2 }) != old {
        refresh_lconv(GENERATION.current());
    }
    old
}

#[unsafe(no_mangle)]
pub extern "C" fn setlocale(category: i32, name: u64) -> u64 {
    if !(0..=5).contains(&category) {
        return crate::invalid::fail(0);
    }
    if name != 0 {
        let Some(locale) = Locale::lookup_ucrt(crate::ptr::cstr(name)) else { return 0 };
        let ptd = errno::ptd();
        if ptr::read_u32(ptd + field::LOCALE_MODE) == 1 {
            let slot = ptd + field::LOCALE_STATE;
            ptr::write_u32(slot, State(ptr::read_u32(slot)).set(category, locale).0);
        } else if let Ok(previous) =
            GLOBAL.fetch_update(Ordering::AcqRel, Ordering::Acquire, |s| Some(State(s).set(category, locale).0))
            && matches!(category, 0 | 3 | 4)
            && previous != State(previous).set(category, locale).0
        {
            GENERATION.bump();
        }
    }
    if name != 0 && matches!(category, 0 | 3 | 4) {
        refresh_lconv(GENERATION.current());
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
    let ptd = errno::ptd();
    if let Some(generation) = GENERATION.refresh_generation(ptr::read_u32(ptd + field::LCONV_GENERATION)) {
        refresh_lconv(generation);
    }
    ptd + field::LCONV
}
fn refresh_lconv(generation: u32) {
    let ptd = errno::ptd();
    guest_common::locale::lconv(ptd + field::LCONV, state(), false);
    ptr::write_u32(ptd + field::LCONV_GENERATION, generation);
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

// ------------------------------------------------ restartable and bounded (D182)

/// The internal `mbstate_t` objects used for a NULL state argument, one
/// per function (Learn: "a static internal conversion state object").
static MBRTOWC_STATE: AtomicU64 = AtomicU64::new(0);
static MBRLEN_STATE: AtomicU64 = AtomicU64::new(0);
static WCRTOMB_STATE: AtomicU64 = AtomicU64::new(0);

fn state_at(ps: u64, internal: &AtomicU64) -> u64 {
    if ps != 0 { ps } else { internal.as_ptr() as u64 }
}

/// `mbstate_t` is `{ unsigned long _Wchar; unsigned short _Byte, _State; }`.
fn load_pending(ps: u64) -> Pending {
    Pending::unpack(ptr::read_u32(ps), ptr::read_u16(ps + 4))
}

fn store_pending(ps: u64, p: Pending) {
    let (w, n) = p.pack();
    ptr::write_u32(ps, w);
    ptr::write_u16(ps + 4, n);
    ptr::write_u16(ps + 6, 0);
}

fn mbrtowc_at(out: u64, src: u64, n: u64, ps: u64) -> u64 {
    let (src, n) = if src == 0 { (c"".as_ptr() as u64, 1) } else { (src, n) };
    let mut st = load_pending(ps);
    let mut used = 0u64;
    let ch = if state().get(2) == Locale::Utf8 {
        loop {
            if used == n {
                store_pending(ps, st);
                return u64::MAX - 1;
            }
            let b = ptr::read_u8(src + used);
            used += 1;
            match utf8_step(&mut st, &[b]) {
                Step::Done { ch, .. } => break ch,
                Step::Incomplete => {}
                Step::Invalid => {
                    store_pending(ps, Pending::default());
                    errno::set(EILSEQ);
                    return u64::MAX;
                }
            }
        }
    } else {
        if n == 0 {
            return u64::MAX - 1;
        }
        used = 1;
        let Some((units, _, _)) = mb_to_wide(&[ptr::read_u8(src)]) else {
            errno::set(EILSEQ);
            return u64::MAX;
        };
        u32::from(units[0])
    };
    store_pending(ps, Pending::default());
    if ch > 0xffff {
        errno::set(EILSEQ);
        return u64::MAX;
    }
    if out != 0 {
        ptr::write_u16(out, ch as u16);
    }
    if ch == 0 { 0 } else { used }
}

/// `size_t mbrtowc(wchar_t *wchar, const char *mbchar, size_t count, mbstate_t *mbstate)`
#[unsafe(no_mangle)]
pub extern "C" fn mbrtowc(out: u64, src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(out, src, n, state_at(ps, &MBRTOWC_STATE))
}

/// `size_t mbrlen(const char *str, size_t count, mbstate_t *mbstate)`:
/// `mbrtowc(NULL, str, count, mbstate)` with its own internal state.
#[unsafe(no_mangle)]
pub extern "C" fn mbrlen(src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(0, src, n, state_at(ps, &MBRLEN_STATE))
}

/// `size_t wcrtomb(char *mbchar, wchar_t wchar, mbstate_t *mbstate)`. In
/// UTF-8 a high surrogate waits in the state (0 bytes) for its low half.
#[unsafe(no_mangle)]
pub extern "C" fn wcrtomb(out: u64, wc: u16, ps: u64) -> u64 {
    let ps = state_at(ps, &WCRTOMB_STATE);
    let (out, wc) = if out == 0 { (0, 0) } else { (out, wc) };
    let pending = ptr::read_u32(ps);
    store_pending(ps, Pending::default());
    let utf8 = state().get(2) == Locale::Utf8;
    let c = match (pending, wc) {
        (0, 0xd800..=0xdbff) if utf8 => {
            ptr::write_u32(ps, u32::from(wc));
            return 0;
        }
        (0, 0xdc00..=0xdfff) if utf8 => None,
        (0, _) => Some(u32::from(wc)),
        (hi @ 0xd800..=0xdbff, 0xdc00..=0xdfff) => Some(0x10000 + ((hi - 0xd800) << 10) + (u32::from(wc) - 0xdc00)),
        _ => None,
    };
    let Some((b, k)) = c.and_then(wide_to_mb) else {
        errno::set(EILSEQ);
        return u64::MAX;
    };
    if out == 0 {
        return 1;
    }
    for (i, &v) in b[..k].iter().enumerate() {
        ptr::write_u8(out + i as u64, v);
    }
    k as u64
}

fn fail_s(ret: u64, dst: u64, size: u64, e: i32, unit: u64) -> i32 {
    if ret != 0 {
        ptr::write_u64(ret, 0);
    }
    if dst != 0 && size != 0 {
        if unit == 2 { ptr::write_u16(dst, 0) } else { ptr::write_u8(dst, 0) }
    }
    if e != EILSEQ {
        crate::invalid::parameter();
    }
    errno::set(e);
    e
}

/// The next character of the narrow string at `src`: its UTF-16 units and
/// bytes, or `None` if it is invalid in the locale.
fn next_narrow(src: u64) -> Option<([u16; 2], usize, usize)> {
    read_character(src, 4)
}

/// `errno_t mbstowcs_s(size_t *ret, wchar_t *wcstr, size_t size, const char *mbstr, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn mbstowcs_s(ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(ret, dst, size, EINVAL, 2);
    }
    let (mut bytes, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        let Some((units, n, used)) = next_narrow(src + bytes) else {
            return fail_s(ret, dst, size, EILSEQ, 2);
        };
        if units[0] == 0 {
            break;
        }
        let n = n as u64;
        if dst != 0 {
            if count != TRUNCATE && stored + n > count {
                break;
            }
            if stored + n > size - 1 {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(ret, dst, size, ERANGE, 2);
            }
            for (i, &u) in units[..n as usize].iter().enumerate() {
                ptr::write_u16(dst + 2 * (stored + i as u64), u);
            }
        }
        stored += n;
        bytes += used as u64;
    }
    if dst != 0 {
        ptr::write_u16(dst + 2 * stored, 0);
    }
    if ret != 0 {
        ptr::write_u64(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

/// The next character of the UTF-16 string at `src` (a surrogate pair is
/// one in UTF-8) in the locale's code page: its bytes and the units it
/// took, or `None`.
fn next_wide(src: u64) -> Option<([u8; 4], usize, u64)> {
    let u = ptr::read_u16(src);
    if (0xd800..=0xdbff).contains(&u) && state().get(2) == Locale::Utf8 {
        let low = ptr::read_u16(src + 2);
        if !(0xdc00..=0xdfff).contains(&low) {
            return None;
        }
        let c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
        return wide_to_mb(c).map(|(b, n)| (b, n, 2));
    }
    wide_to_mb(u32::from(u)).map(|(b, n)| (b, n, 1))
}

/// `errno_t wcstombs_s(size_t *ret, char *mbstr, size_t size, const wchar_t *wcstr, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcstombs_s(ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(ret, dst, size, EINVAL, 1);
    }
    let (mut units, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        if ptr::read_u16(src + 2 * units) == 0 {
            break;
        }
        let Some((b, n, used)) = next_wide(src + 2 * units) else {
            return fail_s(ret, dst, size, EILSEQ, 1);
        };
        let n = n as u64;
        if dst != 0 {
            if count != TRUNCATE && stored + n > count {
                break;
            }
            if stored + n > size - 1 {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(ret, dst, size, ERANGE, 1);
            }
            for (i, &v) in b[..n as usize].iter().enumerate() {
                ptr::write_u8(dst + stored + i as u64, v);
            }
        }
        stored += n;
        units += used;
    }
    if dst != 0 {
        ptr::write_u8(dst + stored, 0);
    }
    if ret != 0 {
        ptr::write_u64(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}
