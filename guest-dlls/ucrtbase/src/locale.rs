//! D107 locale subset; independent categories and per-thread snapshots (D177).
use crate::errno::{self, Ptd};
use crate::imports::{RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use crt::abi::MbState;
use crt::locale::{LconvGeneration, Locale, State};
use crt::secure::{EILSEQ, EINVAL, ERANGE, Pending, STRUNCATE, Step, TRUNCATE, utf8_step};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::CriticalSectionStorage;

static GLOBAL: AtomicU32 = AtomicU32::new(0);
static GENERATION: LconvGeneration = LconvGeneration::initial();

pub fn state() -> State {
    let ptd = errno::ptd();
    if field!(ptd, Ptd.locale_mode).read() == 1 {
        State(field!(ptd, Ptd.locale_state).read())
    } else {
        State(GLOBAL.load(Ordering::Acquire))
    }
}

pub fn configure(kind: i32) -> i32 {
    let ptd = errno::ptd();
    let slot = field!(ptd, Ptd.locale_mode);
    let old = if slot.read() == 1 { 1 } else { 2 };
    match kind {
        0 => {}
        1 => {
            if old != 1 {
                field!(ptd, Ptd.locale_state).write(GLOBAL.load(Ordering::Acquire));
            }
            slot.write(1);
        }
        2 | -1 => slot.write(2),
        _ => return crate::invalid::fail(-1),
    }
    if kind != 0 && (if kind == 1 { 1 } else { 2 }) != old {
        refresh_lconv(GENERATION.current());
    }
    old
}

/// The global locale's lock: `_lock_locales` holds it, and `setlocale`
/// takes it, so the global locale does not change while it is held. A
/// `CRITICAL_SECTION`: recursive, per thread.
static LOCALE_LOCK: CriticalSectionStorage = CriticalSectionStorage::new();

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    RtlInitializeCriticalSection(LOCALE_LOCK.addr());
}

/// `void _lock_locales(void)`: hold the global locale's lock.
#[unsafe(no_mangle)]
pub extern "C" fn _lock_locales() {
    RtlEnterCriticalSection(LOCALE_LOCK.addr());
}

/// `void _unlock_locales(void)`: release what `_lock_locales` took.
#[unsafe(no_mangle)]
pub extern "C" fn _unlock_locales() {
    RtlLeaveCriticalSection(LOCALE_LOCK.addr());
}

#[unsafe(no_mangle)]
pub extern "C" fn setlocale(category: i32, name: u64) -> u64 {
    _lock_locales();
    let r = set_or_query(category, name);
    _unlock_locales();
    r
}

fn set_or_query(category: i32, name: u64) -> u64 {
    if !(0..=5).contains(&category) {
        return crate::invalid::fail(0);
    }
    if name != 0 {
        let Some(locale) = Locale::lookup_ucrt(crate::ptr::cstr(name)) else { return 0 };
        let ptd = errno::ptd();
        if field!(ptd, Ptd.locale_mode).read() == 1 {
            let slot = field!(ptd, Ptd.locale_state);
            slot.write(State(slot.read()).set(category, locale).0);
        } else if let Ok(previous) =
            GLOBAL.try_update(Ordering::AcqRel, Ordering::Acquire, |s| Some(State(s).set(category, locale).0))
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
    if name != 0 && category == 0 {
        // D203 setter result; the unobserved LC_ALL query representation is unchanged.
        s.get(1).ucrt_set_name(crate::ptr::cstr(name)).as_ptr() as u64
    } else if category == 0 {
        guest_common::locale::describe(field!(errno::ptd(), Ptd.locale_query).addr(), s)
    } else {
        s.get(category).name().as_ptr() as u64
    }
}

/// `L"en-US"`: the Windows locale name of minwine's non-"C" locales
/// (`English_United States.1252` and `.utf8`).
static EN_US: [u16; 6] = [b'e' as u16, b'n' as u16, b'-' as u16, b'U' as u16, b'S' as u16, 0];
#[allow(clippy::declare_interior_mutable_const)]
const NO_NAME: AtomicU64 = AtomicU64::new(0);
/// `___lc_locale_name_func`'s array, by category (`LC_ALL` first).
static LOCALE_NAMES: [AtomicU64; 6] = [NO_NAME; 6];

/// `wchar_t **___lc_locale_name_func(void)`: the current locale's Windows
/// name per category, NULL for a category in the "C" locale (UCRT's
/// `locale_name` array). Partial: one array per process, rewritten from
/// the calling thread's locale at each call.
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_locale_name_func() -> u64 {
    let s = state();
    for (category, slot) in LOCALE_NAMES.iter().enumerate().skip(1) {
        let name = if s.get(category as i32) == Locale::C { 0 } else { EN_US.as_ptr() as u64 };
        slot.store(name, Ordering::Relaxed);
    }
    LOCALE_NAMES.as_ptr() as u64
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
    guest_common::locale::lconv(field!(ptd, Ptd.lconv).addr(), state(), false);
    field!(ptd, Ptd.lconv_generation).write(generation);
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
        *byte = GuestPtr::<u8>::new(src).add(i).read();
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
    if out != 0 {
        ptr::write_u16(out, if count == 1 { units[0] } else { 0xfffd });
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
        GuestPtr::<u8>::new(out).add(i).write(v);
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
                GuestPtr::<u16>::new(out).add(written + i).write(u);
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
        let u = GuestPtr::<u16>::new(src).add(units).read();
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && state().get(2) == Locale::Utf8 {
            let low = GuestPtr::<u16>::new(src).add(units + 1).read();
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
                GuestPtr::<u8>::new(out).add(written + i).write(v);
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

/// `mbstate_t` ([`MbState`]): `_Wchar` and `_Byte` hold the pending
/// sequence, `_State` is zero.
fn load_pending(ps: u64) -> Pending {
    let ps = GuestPtr::<MbState>::new(ps);
    Pending::unpack(field!(ps, MbState.wchar).read(), field!(ps, MbState.byte).read())
}

fn store_pending(ps: u64, p: Pending) {
    let ps = GuestPtr::<MbState>::new(ps);
    let (w, n) = p.pack();
    field!(ps, MbState.wchar).write(w);
    field!(ps, MbState.byte).write(n);
    field!(ps, MbState.state).write(0);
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
            let b = GuestPtr::<u8>::new(src).add(used as usize).read();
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
    let ch = crt::secure::single_wchar(ch);
    if out != 0 {
        ptr::write_u16(out, ch);
    }
    if ch == 0 { 0 } else { used }
}

/// `size_t mbrtowc(wchar_t *wchar, const char *mbchar, size_t count, mbstate_t *mbstate)`
#[unsafe(no_mangle)]
pub extern "C" fn mbrtowc(out: u64, src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(out, src, n, state_at(ps, &MBRTOWC_STATE))
}

static MBSRTOWCS_STATE: AtomicU64 = AtomicU64::new(0);

/// `size_t mbsrtowcs(wchar_t *wcstr, const char **mbstr, size_t count,
/// mbstate_t *mbstate)` (D764): `mbrtowc` character by character from
/// `*mbstr`. At the terminator `*mbstr` becomes NULL; when `count` wide
/// characters are stored first it points past the last one converted. A
/// NULL `wcstr` only counts (and leaves `*mbstr`). `(size_t)-1` and
/// `EILSEQ` for a sequence that does not convert.
#[unsafe(no_mangle)]
pub extern "C" fn mbsrtowcs(out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail(u64::MAX);
    }
    let ps = state_at(ps, &MBSRTOWCS_STATE);
    let mut at = ptr::read_u64(src);
    if at == 0 {
        return crate::invalid::fail(u64::MAX);
    }
    let mut n = 0u64;
    while out == 0 || n < count {
        let mut unit = 0u16;
        let used = mbrtowc_at(ptr::addr_of(&mut unit), at, u64::MAX, ps);
        if used == u64::MAX {
            if out != 0 {
                ptr::write_u64(src, at);
            }
            return u64::MAX;
        }
        if out != 0 {
            GuestPtr::<u16>::new(out).add(n as usize).write(unit);
        }
        if unit == 0 {
            if out != 0 {
                ptr::write_u64(src, 0);
            }
            return n;
        }
        at += used;
        n += 1;
    }
    ptr::write_u64(src, at);
    n
}

static WCSRTOMBS_STATE: AtomicU64 = AtomicU64::new(0);

/// `size_t wcsrtombs(char *mbstr, const wchar_t **wcstr, size_t count,
/// mbstate_t *mbstate)` (D796), Learn "wcsrtombs": `wcstombs`'s
/// conversion, character by character from `*wcstr`. At the terminator a
/// 0 byte is stored and `*wcstr` becomes NULL; a character whose bytes
/// would pass `count` is not stored and `*wcstr` points at it. A NULL
/// `mbstr` only counts the bytes and leaves `*wcstr`. A character with no
/// multibyte form is `(size_t)-1` and `EILSEQ`, `*wcstr` at it. A NULL
/// `mbstate` is an internal state of this function's own; the state stays
/// initial, as `wcrtomb`'s here. A NULL `wcstr` or `*wcstr` is an invalid
/// parameter, as `mbsrtowcs` here.
#[unsafe(no_mangle)]
pub extern "C" fn wcsrtombs(out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail(u64::MAX);
    }
    let ps = state_at(ps, &WCSRTOMBS_STATE);
    let at = GuestPtr::<u64>::new(src).read();
    if at == 0 {
        return crate::invalid::fail(u64::MAX);
    }
    store_pending(ps, Pending::default());
    let units = GuestPtr::<u16>::new(at);
    let dst = GuestPtr::<u8>::new(out);
    let (mut i, mut n) = (0usize, 0u64);
    loop {
        let u = units.add(i).read();
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && state().get(2) == Locale::Utf8 {
            let low = units.add(i + 1).read();
            if (0xdc00..=0xdfff).contains(&low) {
                c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
                used = 2;
            }
        }
        let Some((b, k)) = wide_to_mb(c).filter(|_| !(0xd800..=0xdfff).contains(&c)) else {
            if out != 0 {
                GuestPtr::<u64>::new(src).write(units.add(i).addr());
            }
            errno::set(EILSEQ);
            return u64::MAX;
        };
        if out != 0 && n + k as u64 > count {
            GuestPtr::<u64>::new(src).write(units.add(i).addr());
            return n;
        }
        if out != 0 {
            for (j, &v) in b[..k].iter().enumerate() {
                dst.add(n as usize + j).write(v);
            }
        }
        if u == 0 {
            if out != 0 {
                GuestPtr::<u64>::new(src).write(0);
            }
            return n;
        }
        n += k as u64;
        i += used;
    }
}

/// `size_t mbrlen(const char *str, size_t count, mbstate_t *mbstate)`:
/// `mbrtowc(NULL, str, count, mbstate)` with its own internal state.
#[unsafe(no_mangle)]
pub extern "C" fn mbrlen(src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(0, src, n, state_at(ps, &MBRLEN_STATE))
}

/// `size_t wcrtomb(char *mbchar, wchar_t wchar, mbstate_t *mbstate)`.
/// D204 / run 42213276670: a lone surrogate is EILSEQ, without pending state.
#[unsafe(no_mangle)]
pub extern "C" fn wcrtomb(out: u64, wc: u16, ps: u64) -> u64 {
    let ps = state_at(ps, &WCRTOMB_STATE);
    let (out, wc) = if out == 0 { (0, 0) } else { (out, wc) };
    store_pending(ps, Pending::default());
    let Some((b, k)) = wide_to_mb(u32::from(wc)) else {
        errno::set(EILSEQ);
        return u64::MAX;
    };
    if out == 0 {
        return 1;
    }
    for (i, &v) in b[..k].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(v);
    }
    k as u64
}

fn fail_s(ret: u64, dst: u64, size: u64, e: i32, unit: u64) -> i32 {
    if ret != 0 && e != EINVAL {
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
                GuestPtr::<u16>::new(dst).add(stored as usize + i).write(u);
            }
        }
        stored += n;
        bytes += used as u64;
    }
    if dst != 0 {
        GuestPtr::<u16>::new(dst).add(stored as usize).write(0);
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
        let low = GuestPtr::<u16>::new(src).add(1).read();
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
        if GuestPtr::<u16>::new(src).add(units as usize).read() == 0 {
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
            let capacity = if count == TRUNCATE { size } else { size - 1 };
            if !crt::secure::conversion_fits(capacity, stored, n) {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(ret, dst, size, ERANGE, 1);
            }
            for (i, &v) in b[..n as usize].iter().enumerate() {
                GuestPtr::<u8>::new(dst).add(stored as usize + i).write(v);
            }
        }
        stored += n;
        units += used;
    }
    if dst != 0 {
        if stored == size {
            stored -= 1;
            truncated = true;
        }
        GuestPtr::<u8>::new(dst).add(stored as usize).write(0);
    }
    if ret != 0 {
        ptr::write_u64(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}
