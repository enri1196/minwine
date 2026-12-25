//! D107 locale subset; independent categories and per-thread snapshots (D177).
use crate::errno::{self, Ptd};
use crate::imports::{RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use crt::abi::{LocaleObject, MbState};
use crt::locale::{LconvGeneration, Locale, State};
use crt::secure::{EILSEQ, EINVAL, ERANGE, Pending, STRUNCATE, Step, TRUNCATE, utf8_step};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::CriticalSectionStorage;
use nt_types::Ptr;

static GLOBAL: AtomicU32 = AtomicU32::new(0);
static GENERATION: LconvGeneration = LconvGeneration::initial();

/// The OS CRT state's global locale (D888, D889): its own copy, "C" at
/// start (r1 `locale-os-initial`), changed only by `_o_setlocale`. The OS
/// state has its own `_configthreadlocale` mode too (D891, r2
/// `threadlocale-*`): under it, `_o_setlocale` changes the thread's OS
/// locale only.
static OS_GLOBAL: AtomicU32 = AtomicU32::new(0);
static OS_GENERATION: LconvGeneration = LconvGeneration::initial();

/// The application's locale: the thread's under `_configthreadlocale`'s
/// per-thread mode, else the global one.
pub fn state() -> State {
    state_in(errno::State::App)
}

/// State `st`'s global locale.
fn global_of(st: errno::State) -> &'static AtomicU32 {
    if st == errno::State::Os { &OS_GLOBAL } else { &GLOBAL }
}

/// State `st`'s `_configthreadlocale` setting and per-thread locale in this
/// thread's block.
fn thread_slots(st: errno::State) -> (GuestPtr<u32>, GuestPtr<u32>) {
    let ptd = errno::ptd();
    match st {
        errno::State::App => (field!(ptd, Ptd.locale_mode), field!(ptd, Ptd.locale_state)),
        errno::State::Os => (field!(ptd, Ptd.os_locale_mode), field!(ptd, Ptd.os_locale_state)),
    }
}

/// The locale of CRT state `st` on this thread: the thread's own under the
/// state's per-thread mode, else the state's global one (D889, D891).
pub fn state_in(st: errno::State) -> State {
    let (mode, local) = thread_slots(st);
    if mode.read() == 1 { State(local.read()) } else { State(global_of(st).load(Ordering::Acquire)) }
}

/// The locale a `_locale_t` argument gives (D892, D895): the categories of
/// the block `_create_locale` made, or CRT state `st`'s locale on this
/// thread when it is NULL. A passed locale wins over either state's.
pub fn locale_of(st: errno::State, locale: u64) -> State {
    if locale == 0 { state_in(st) } else { State(GuestPtr::<LocaleObject>::new(locale).read().state) }
}

/// The `LC_CTYPE` locale of [`locale_of`].
pub fn ctype_of(st: errno::State, locale: u64) -> Locale {
    locale_of(st, locale).get(2)
}

twin! {
    /// `int _configthreadlocale(int type)`: per-thread enable, disable or
    /// query (D177). The twin sets the OS state's own mode, which neither
    /// reaches nor follows the application's (D891, r2
    /// `threadlocale-w-os-worker-app-query 2`, `-worker-os-query 1`).
    _configthreadlocale, _o__configthreadlocale => configure_in(kind: i32) -> i32
}

fn configure_in(st: errno::State, kind: i32) -> i32 {
    let (slot, local) = thread_slots(st);
    let old = if slot.read() == 1 { 1 } else { 2 };
    match kind {
        0 => {}
        1 => {
            if old != 1 {
                local.write(global_of(st).load(Ordering::Acquire));
            }
            slot.write(1);
        }
        2 | -1 => slot.write(2),
        _ => return crate::invalid::fail_in(st, -1),
    }
    if kind != 0 && (if kind == 1 { 1 } else { 2 }) != old {
        refresh_lconv_in(st, generation_of(st).current());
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

twin! {
    /// `char *setlocale(int category, const char *locale)`: the twin sets
    /// and queries the OS state's own locale, with the same names accepted
    /// (D889).
    setlocale, _o_setlocale => setlocale_in(category: i32, name: Ptr) -> u64
}

fn setlocale_in(st: errno::State, category: i32, name: u64) -> u64 {
    _lock_locales();
    let r = set_or_query(st, category, name);
    _unlock_locales();
    r
}

fn set_or_query(st: errno::State, category: i32, name: u64) -> u64 {
    if !(0..=5).contains(&category) {
        return crate::invalid::fail_in(st, 0);
    }
    let generation = generation_of(st);
    if name != 0 {
        let Some(locale) = Locale::lookup_ucrt(crate::ptr::cstr(name)) else { return 0 };
        let (mode, slot) = thread_slots(st);
        if mode.read() == 1 {
            slot.write(State(slot.read()).set(category, locale).0);
        } else if let Ok(previous) =
            global_of(st).try_update(Ordering::AcqRel, Ordering::Acquire, |s| Some(State(s).set(category, locale).0))
            && matches!(category, 0 | 3 | 4)
            && previous != State(previous).set(category, locale).0
        {
            generation.bump();
        }
    }
    if name != 0 && matches!(category, 0 | 3 | 4) {
        refresh_lconv_in(st, generation.current());
    }
    let s = state_in(st);
    if name != 0 && category == 0 {
        // D203 setter result; the unobserved LC_ALL query representation is unchanged.
        s.get(1).ucrt_set_name(crate::ptr::cstr(name)).as_ptr() as u64
    } else if category == 0 {
        let p = errno::ptd();
        let query = if st == errno::State::Os { field!(p, Ptd.os_locale_query) } else { field!(p, Ptd.locale_query) };
        guest_common::locale::describe(query.addr(), s)
    } else {
        s.get(category).name().as_ptr() as u64
    }
}

fn generation_of(st: errno::State) -> &'static LconvGeneration {
    if st == errno::State::Os { &OS_GENERATION } else { &GENERATION }
}

/// `L"en-US"`: the Windows locale name of minwine's non-"C" locales
/// (`English_United States.1252` and `.utf8`).
static EN_US: [u16; 6] = [b'e' as u16, b'n' as u16, b'-' as u16, b'U' as u16, b'S' as u16, 0];
#[allow(clippy::declare_interior_mutable_const)]
const NO_NAME: AtomicU64 = AtomicU64::new(0);
/// `___lc_locale_name_func`'s arrays, by category (`LC_ALL` first): the
/// application's and the OS state's (D889).
static LOCALE_NAMES: [[AtomicU64; 6]; 2] = [[NO_NAME; 6], [NO_NAME; 6]];

twin! {
    /// `wchar_t **___lc_locale_name_func(void)`: the current locale's Windows
    /// name per category, NULL for a category in the "C" locale (UCRT's
    /// `locale_name` array). Partial: one array per process and state,
    /// rewritten from the calling thread's locale at each call.
    ___lc_locale_name_func, _o____lc_locale_name_func => locale_name_in() -> u64
}

fn locale_name_in(st: errno::State) -> u64 {
    let s = state_in(st);
    let names = &LOCALE_NAMES[st.index()];
    for (category, slot) in names.iter().enumerate().skip(1) {
        let name = if s.get(category as i32) == Locale::C { 0 } else { EN_US.as_ptr() as u64 };
        slot.store(name, Ordering::Relaxed);
    }
    names.as_ptr() as u64
}

twin! {
    /// `struct lconv *localeconv(void)`: the thread's object, rebuilt when
    /// its state's locale changed; the OS state has its own (D889).
    localeconv, _o_localeconv => localeconv_in() -> u64
}

fn localeconv_in(st: errno::State) -> u64 {
    let (lconv, recorded) = lconv_slots(st);
    if let Some(generation) = generation_of(st).refresh_generation(recorded.read()) {
        refresh_lconv_in(st, generation);
    }
    lconv
}

/// State `st`'s `lconv` in this thread's block, and its generation.
fn lconv_slots(st: errno::State) -> (u64, GuestPtr<u32>) {
    let ptd = errno::ptd();
    match st {
        errno::State::App => (field!(ptd, Ptd.lconv).addr(), field!(ptd, Ptd.lconv_generation)),
        errno::State::Os => (field!(ptd, Ptd.os_lconv).addr(), field!(ptd, Ptd.os_lconv_generation)),
    }
}

fn refresh_lconv_in(st: errno::State, generation: u32) {
    let (lconv, recorded) = lconv_slots(st);
    guest_common::locale::lconv(lconv, state_in(st), UNSIGNED_CHAR.load(Ordering::Acquire));
    recorded.write(generation);
}

/// Set by `__initialize_lconv_for_unsigned_char`: the "C" locale's lconv
/// char fields are `UCHAR_MAX`, not `CHAR_MAX` (D903). One flag for the
/// DLL, so both CRT states' "C" lconv (inferred, D903).
static UNSIGNED_CHAR: AtomicBool = AtomicBool::new(false);

/// `int __initialize_lconv_for_unsigned_char(void)` (D903): the startup
/// of an MSVC `/J` (unsigned `char`) program calls it. The "C" locale's
/// eight lconv char fields become 255, from now on in every thread and in
/// both CRT states; a non-"C" `LC_MONETARY` keeps its own values. This
/// thread's objects are rebuilt at once, so a pointer `localeconv` already
/// returned shows the change; other threads' at their next `localeconv`.
/// Always 0. No `_o_` twin exists.
#[unsafe(no_mangle)]
pub extern "C" fn __initialize_lconv_for_unsigned_char() -> i32 {
    UNSIGNED_CHAR.store(true, Ordering::Release);
    for st in [errno::State::App, errno::State::Os] {
        let generation = generation_of(st);
        generation.bump();
        refresh_lconv_in(st, generation.current());
    }
    0
}

twin! {
    /// `UINT ___lc_codepage_func(void)`: the `LC_CTYPE` code page, 0 in "C".
    ___lc_codepage_func, _o____lc_codepage_func => codepage_in() -> u32
}

/// State `st`'s `LC_CTYPE` code page: 0 in "C" (r1 `locale-os-codepage`).
pub fn codepage_in(st: errno::State) -> u32 {
    state_in(st).get(2).codepage()
}

twin! {
    /// `int ___mb_cur_max_func(void)`: `MB_CUR_MAX` of the `LC_CTYPE` locale.
    ___mb_cur_max_func, _o____mb_cur_max_func => mb_cur_max_in() -> i32
}

fn mb_cur_max_in(st: errno::State) -> i32 {
    state_in(st).get(2).mb_max()
}

/// `int ___mb_cur_max_l_func(_locale_t locale)` (D1271): `MB_CUR_MAX` of the
/// `_locale_t`'s `LC_CTYPE`, or of the application's for NULL.
#[unsafe(no_mangle)]
pub extern "C" fn ___mb_cur_max_l_func(locale: Ptr) -> i32 {
    ctype_of(errno::State::App, nt_types::wide(locale)).mb_max()
}

/// CRT paths use ACP for C and ANSI, UTF-8 only when explicitly selected.
pub fn file_codepage() -> u32 {
    file_codepage_in(errno::State::App)
}

/// [`file_codepage`] of CRT state `st`'s locale: a twin's narrow names
/// convert in the OS locale (D888, D890).
pub fn file_codepage_in(st: errno::State) -> u32 {
    if state_in(st).get(2) == Locale::Utf8 { 65001 } else { 0 }
}

// ------------------------------------------------ the multibyte code page (D888, D890)

/// `_setmbcp`'s code page of each CRT state ([`errno::State::index`]): 0
/// (single-byte) at start in both (r1 `settings-app-mbcp 0`,
/// `settings-os-mbcp 0`); neither state's `_setmbcp` reaches the other (r1
/// `settings-os-mbcp-after-app-932 0`, `settings-app-mbcp-after-os-932`).
static MBCP: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// State `st`'s multibyte code page: 0, or a page `_setmbcp` accepted.
pub fn mbcp_in(st: errno::State) -> u32 {
    MBCP[st.index()].load(Ordering::Acquire)
}

/// `_MB_CP_SBCS`, `_MB_CP_OEM`, `_MB_CP_ANSI`, `_MB_CP_LOCALE`.
const MB_CP_SBCS: i32 = 0;
const MB_CP_OEM: i32 = -2;
const MB_CP_ANSI: i32 = -3;
const MB_CP_LOCALE: i32 = -4;

twin! {
    /// `int _setmbcp(int codepage)` (D890): `_MB_CP_SBCS`, `_MB_CP_OEM`,
    /// `_MB_CP_ANSI`, `_MB_CP_LOCALE` (the state's `LC_CTYPE` page, 0 in
    /// "C"), or a code page whose lead bytes minwine has (D210's double-byte
    /// pages and its single-byte and UTF-8 pages); 0. Any other page is -1
    /// with `EINVAL` and the setting unchanged. The twin sets the OS state's
    /// own page (r1 `settings-os-setmbcp-932 0`).
    _setmbcp, _o__setmbcp => setmbcp_in(codepage: i32) -> i32
}

fn setmbcp_in(st: errno::State, codepage: i32) -> i32 {
    let cp = match codepage {
        MB_CP_SBCS => 0,
        MB_CP_OEM => crate::imports::GetOEMCP(),
        MB_CP_ANSI => crate::imports::GetACP(),
        MB_CP_LOCALE => codepage_in(st),
        cp if cp > 3 && crt::classification::dbcs_lead_byte(cp as u32, 0).is_some() => cp as u32,
        _ => {
            errno::set_in(st, EINVAL);
            return -1;
        }
    };
    MBCP[st.index()].store(cp, Ordering::Release);
    crate::mbcs::refresh(st);
    0
}

twin! {
    /// `int _getmbcp(void)`: the state's multibyte code page, 0 for
    /// single-byte (r1 `settings-app-mbcp 0`, `settings-os-mbcp 0`).
    _getmbcp, _o__getmbcp => getmbcp_in() -> i32
}

fn getmbcp_in(st: errno::State) -> i32 {
    mbcp_in(st) as i32
}

pub fn mb_to_wide(bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    mb_to_wide_in(errno::State::App, bytes)
}

/// [`mb_to_wide`] in state `st`'s `LC_CTYPE` locale.
pub fn mb_to_wide_in(st: errno::State, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    mb_to_wide_at(state_in(st).get(2), bytes)
}

/// [`mb_to_wide`] in the `LC_CTYPE` locale `ctype` (D895: a `_locale_t`'s).
fn mb_to_wide_at(ctype: Locale, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    let first = *bytes.first()?;
    match ctype {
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
    wide_to_mb_in(errno::State::App, c)
}

/// [`wide_to_mb`] in state `st`'s `LC_CTYPE` locale.
pub fn wide_to_mb_in(st: errno::State, c: u32) -> Option<([u8; 4], usize)> {
    wide_to_mb_at(state_in(st).get(2), c)
}

/// [`wide_to_mb`] in the `LC_CTYPE` locale `ctype` (D895: a `_locale_t`'s).
fn wide_to_mb_at(ctype: Locale, c: u32) -> Option<([u8; 4], usize)> {
    match ctype {
        Locale::C => (c < 256).then_some(([c as u8, 0, 0, 0], 1)),
        Locale::Ansi => Some(([rtl::cp1252::from_unicode(u16::try_from(c).ok()?)?, 0, 0, 0], 1)),
        Locale::Utf8 => {
            let mut b = [0; 4];
            let n = char::from_u32(c)?.encode_utf8(&mut b).len();
            Some((b, n))
        }
    }
}
/// The character at `src`, at most `max` bytes, in the `LC_CTYPE` locale
/// `ctype`: its UTF-16 units and bytes, or `None` if it is invalid there.
fn read_character(ctype: Locale, src: u64, max: usize) -> Option<([u16; 2], usize, usize)> {
    if max == 0 {
        return None;
    }
    let mut bytes = [0; 4];
    bytes[0] = ptr::read_u8(src);
    let n = if ctype == Locale::Utf8 {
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
    mb_to_wide_at(ctype, &bytes[..n])
}

// The conversions over the locale's code page: each twin converts in the OS
// state's locale and reports through its errno and handler (D889). Each
// `_l` form (D895) is its plain function's core in the `_locale_t`'s
// `LC_CTYPE` locale, or in the calling state's for NULL; the plain function
// is that core with NULL.
twin! {
    /// `int mbtowc(wchar_t *wchar, const char *mbchar, size_t count)`
    mbtowc, _o_mbtowc => mbtowc_in(out: Ptr, src: Ptr, max: usize) -> i32
}

fn mbtowc_in(st: errno::State, out: u64, src: u64, max: usize) -> i32 {
    mbtowc_l_in(st, out, src, max, 0)
}

twin! {
    /// `int _mbtowc_l(wchar_t *wchar, const char *mbchar, size_t count,
    /// _locale_t locale)` (D895)
    _mbtowc_l, _o__mbtowc_l => mbtowc_l_in(out: Ptr, src: Ptr, max: usize, locale: Ptr) -> i32
}

fn mbtowc_l_in(st: errno::State, out: u64, src: u64, max: usize, locale: u64) -> i32 {
    if src == 0 {
        return 0;
    }
    let Some((units, count, bytes)) = read_character(ctype_of(st, locale), src, max) else {
        errno::set_in(st, errno::EILSEQ);
        return -1;
    };
    if out != 0 {
        ptr::write_u16(out, if count == 1 { units[0] } else { 0xfffd });
    }
    if units[0] == 0 { 0 } else { bytes as i32 }
}

twin! {
    /// `int wctomb(char *mbchar, wchar_t wchar)`
    wctomb, _o_wctomb => wctomb_in(out: Ptr, unit: u16) -> i32
}

fn wctomb_in(st: errno::State, out: u64, unit: u16) -> i32 {
    wctomb_l_in(st, out, unit, 0)
}

twin! {
    /// `int _wctomb_l(char *mbchar, wchar_t wchar, _locale_t locale)` (D895)
    _wctomb_l, _o__wctomb_l => wctomb_l_in(out: Ptr, unit: u16, locale: Ptr) -> i32
}

fn wctomb_l_in(st: errno::State, out: u64, unit: u16, locale: u64) -> i32 {
    if out == 0 {
        return 0;
    }
    let Some((b, n)) = wide_to_mb_at(ctype_of(st, locale), u32::from(unit)) else {
        errno::set_in(st, errno::EILSEQ);
        return -1;
    };
    for (i, &v) in b[..n].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(v);
    }
    n as i32
}

twin! {
    /// `size_t mbstowcs(wchar_t *wcstr, const char *mbstr, size_t count)`
    mbstowcs, _o_mbstowcs => mbstowcs_in(out: Ptr, src: Ptr, max: usize) -> usize
}

fn mbstowcs_in(st: errno::State, out: u64, src: u64, max: usize) -> usize {
    mbstowcs_l_in(st, out, src, max, 0)
}

twin! {
    /// `size_t _mbstowcs_l(wchar_t *wcstr, const char *mbstr, size_t count,
    /// _locale_t locale)` (D895)
    _mbstowcs_l, _o__mbstowcs_l => mbstowcs_l_in(out: Ptr, src: Ptr, max: usize, locale: Ptr) -> usize
}

fn mbstowcs_l_in(st: errno::State, out: u64, src: u64, max: usize, locale: u64) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail_in(st, usize::MAX);
    }
    let ctype = ctype_of(st, locale);
    let (mut bytes, mut written) = (0, 0);
    while out == 0 || written < max {
        let Some((units, n, used)) = read_character(ctype, src + bytes, 4) else {
            errno::set_in(st, errno::EILSEQ);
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
twin! {
    /// `size_t wcstombs(char *mbstr, const wchar_t *wcstr, size_t count)`
    wcstombs, _o_wcstombs => wcstombs_in(out: Ptr, src: Ptr, max: usize) -> usize
}

fn wcstombs_in(st: errno::State, out: u64, src: u64, max: usize) -> usize {
    wcstombs_l_in(st, out, src, max, 0)
}

twin! {
    /// `size_t _wcstombs_l(char *mbstr, const wchar_t *wcstr, size_t count,
    /// _locale_t locale)` (D895)
    _wcstombs_l, _o__wcstombs_l => wcstombs_l_in(out: Ptr, src: Ptr, max: usize, locale: Ptr) -> usize
}

fn wcstombs_l_in(st: errno::State, out: u64, src: u64, max: usize, locale: u64) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail_in(st, usize::MAX);
    }
    let ctype = ctype_of(st, locale);
    let (mut units, mut written) = (0, 0);
    while out == 0 || written < max {
        let u = GuestPtr::<u16>::new(src).add(units).read();
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && ctype == Locale::Utf8 {
            let low = GuestPtr::<u16>::new(src).add(units + 1).read();
            if !(0xdc00..=0xdfff).contains(&low) {
                errno::set_in(st, errno::EILSEQ);
                return usize::MAX;
            }
            c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
            used = 2;
        }
        let Some((b, n)) = wide_to_mb_at(ctype, c) else {
            errno::set_in(st, errno::EILSEQ);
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

twin! {
    /// `size_t _mbstrlen(const char *str)` (D892): the characters before the
    /// terminator in the state's `LC_CTYPE` locale (Learn "strlen, ...,
    /// _mbstrlen": not the `_setmbcp` page): every byte in "C" and code page
    /// 1252, a UTF-8 sequence in a UTF-8 locale. An invalid sequence is
    /// `(size_t)-1` with `EILSEQ`; NULL is an invalid parameter, -1 with
    /// `EINVAL` (inferred, as `mbstowcs` here).
    _mbstrlen, _o__mbstrlen => mbstrlen_in(s: Ptr) -> u64
}

fn mbstrlen_in(st: errno::State, s: u64) -> u64 {
    mbstrlen_l_in(st, s, 0)
}

twin! {
    /// `size_t _mbstrlen_l(const char *str, _locale_t locale)` (D896):
    /// `_mbstrlen` in the `_locale_t`'s `LC_CTYPE` locale, the calling
    /// state's for NULL (D895).
    _mbstrlen_l, _o__mbstrlen_l => mbstrlen_l_in(s: Ptr, locale: Ptr) -> u64
}

fn mbstrlen_l_in(st: errno::State, s: u64, locale: u64) -> u64 {
    if s == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    mb_characters(st, ctype_of(st, locale), s, u64::MAX)
}

/// The characters of `s` in the `LC_CTYPE` locale `ctype` before the
/// terminator or byte `max`, whichever comes first: `max` when no
/// terminator ends a whole character within `max` bytes (Learn "strnlen,
/// ..., _mbstrnlen"); an invalid character is -1 with `EILSEQ`.
fn mb_characters(st: errno::State, ctype: Locale, s: u64, max: u64) -> u64 {
    let (mut n, mut at) = (0u64, s);
    while at - s < max && ptr::read_u8(at) != 0 {
        let room = (max - (at - s)).min(4) as usize;
        let Some((_, _, used)) = read_character(ctype, at, room) else {
            if room < 4 && read_character(ctype, at, 4).is_some() {
                // A whole character does not fit before `max`.
                return max;
            }
            errno::set_in(st, EILSEQ);
            return u64::MAX;
        };
        n += 1;
        at += used as u64;
    }
    if at - s >= max { max } else { n }
}

twin! {
    /// `size_t _mbstrnlen(const char *str, size_t numberOfElements)`
    /// (D896), Learn "strnlen, ..., _mbstrnlen": the characters of the
    /// state's `LC_CTYPE` locale before the terminator, `numberOfElements`
    /// when no terminator comes within that many bytes; NULL or a count
    /// above `INT_MAX` is the invalid parameter, -1 with `EINVAL`; an
    /// invalid character -1 with `EILSEQ`.
    _mbstrnlen, _o__mbstrnlen => mbstrnlen_in(s: Ptr, max: Ptr) -> u64
}

fn mbstrnlen_in(st: errno::State, s: u64, max: u64) -> u64 {
    mbstrnlen_l_in(st, s, max, 0)
}

twin! {
    /// `size_t _mbstrnlen_l(const char *str, size_t numberOfElements,
    /// _locale_t locale)` (D896)
    _mbstrnlen_l, _o__mbstrnlen_l => mbstrnlen_l_in(s: Ptr, max: Ptr, locale: Ptr) -> u64
}

fn mbstrnlen_l_in(st: errno::State, s: u64, max: u64, locale: u64) -> u64 {
    if s == 0 || max > i32::MAX as u64 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    mb_characters(st, ctype_of(st, locale), s, max)
}

// ------------------------------------------------ locale objects (D892)

twin! {
    /// `_locale_t _create_locale(int category, const char *locale)` (D892):
    /// a new [`LocaleObject`] with `locale` in `category` (`LC_ALL` all five)
    /// and "C" in the others, for the names `setlocale` accepts (D889);
    /// NULL for any other name, a NULL name or a category outside `LC_ALL`
    /// to `LC_TIME`, with no `errno` and no handler (inferred: Learn names
    /// no error). The caller frees it with `_free_locale`; the twin
    /// allocates in the OS state (its new handler, its `ENOMEM`).
    _create_locale, _o__create_locale => create_locale_in(category: i32, name: Ptr) -> u64
}

fn create_locale_in(st: errno::State, category: i32, name: u64) -> u64 {
    if name == 0 {
        return 0;
    }
    let Some(state) = crt::locale::create(category, crate::ptr::cstr(name)) else { return 0 };
    locale_object(st, state)
}

/// `_locale_t _get_current_locale(void)` (D1271, Learn
/// "_get_current_locale"): a new [`LocaleObject`] of the thread's locale,
/// freed with `_free_locale`.
#[unsafe(no_mangle)]
pub extern "C" fn _get_current_locale() -> u64 {
    locale_object(errno::State::App, state())
}

/// A [`LocaleObject`] of `state`, allocated in CRT state `st`; 0 if it
/// cannot be.
fn locale_object(st: errno::State, state: State) -> u64 {
    let block = crate::heap::alloc_in(st, size_of::<LocaleObject>() as u64, true);
    if block == 0 {
        return 0;
    }
    let ctype = state.get(2);
    GuestPtr::<LocaleObject>::new(block).write(LocaleObject {
        locinfo: nt_types::narrow(block + core::mem::offset_of!(LocaleObject, pctype) as u64),
        mbcinfo: 0,
        pctype: nt_types::narrow(crate::string::pctype_of(ctype.codepage())),
        mb_cur_max: ctype.mb_max(),
        lc_codepage: ctype.codepage(),
        state: state.0,
        _pad0: [0; nt_types::pick(1, 0)],
    });
    block
}

/// `_wcreate_locale` (D893, Learn "_create_locale, _wcreate_locale"): the
/// wide name as the narrow one `_create_locale` takes. Every name
/// `setlocale` accepts is ASCII, so a name with any other character is no
/// locale: NULL, as an unknown name is. The twin allocates in the OS state.
fn wcreate_locale_in(st: errno::State, category: i32, name: u64) -> u64 {
    if name == 0 {
        return 0;
    }
    let len = guest_common::ptr::wcslen(name);
    let w = GuestPtr::<u16>::new(name);
    if (0..len).any(|i| w.add(i).read() >= 0x80) {
        return 0;
    }
    let narrow = crate::heap::alloc_in(st, len as u64 + 1, false);
    if narrow == 0 {
        return 0;
    }
    let n = GuestPtr::<u8>::new(narrow);
    for i in 0..len {
        n.add(i).write(w.add(i).read() as u8);
    }
    n.add(len).write(0);
    let r = create_locale_in(st, category, narrow);
    crate::heap::release(narrow);
    r
}

twin! {
    /// `_locale_t _wcreate_locale(int category, const wchar_t *locale)`: see
    /// [`wcreate_locale_in`].
    _wcreate_locale, _o__wcreate_locale => wcreate_locale_in(category: i32, name: Ptr) -> u64
}

/// `void _free_locale(_locale_t locale)` (D892): frees a block
/// `_create_locale` made; NULL does nothing. Its twin is an alias: no CRT
/// state.
#[unsafe(no_mangle)]
pub extern "C" fn _free_locale(locale: Ptr) {
    let locale = nt_types::wide(locale);
    crate::heap::release(locale);
}

// ------------------------------------------------ restartable and bounded (D182)

/// The internal `mbstate_t` objects used for a NULL state argument, one
/// per function (Learn: "a static internal conversion state object"),
/// shared by the plain function and its twin: the twin completes a UTF-8
/// sequence the application's call left incomplete (r1 `locale-mbrtowc-split
/// plain=-2 twin=1 char=0xe4`: C3 then A4 is U+00E4; `locale-mbrlen-split
/// plain=-2 twin=1`; D890 corrects D888's reading). Each call converts in
/// its own state's locale.
static MBRTOWC_STATE: AtomicU64 = AtomicU64::new(0);
static MBRLEN_STATE: AtomicU64 = AtomicU64::new(0);
/// `wcrtomb`'s, by CRT state: the OS state has its own `mbstate_t`
/// objects (r1 `locale-mbrtowc-split`, D888).
static WCRTOMB_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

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

/// `mbrtowc` in CRT state `cs`: its `LC_CTYPE` locale, its `errno`.
fn mbrtowc_at(cs: errno::State, out: u64, src: u64, n: u64, ps: u64) -> u64 {
    let (src, n) = if src == 0 { (c"".as_ptr() as u64, 1) } else { (src, n) };
    let mut st = load_pending(ps);
    let mut used = 0u64;
    let ch = if state_in(cs).get(2) == Locale::Utf8 {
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
                    errno::set_in(cs, EILSEQ);
                    return u64::MAX;
                }
            }
        }
    } else {
        if n == 0 {
            return u64::MAX - 1;
        }
        used = 1;
        let Some((units, _, _)) = mb_to_wide_in(cs, &[ptr::read_u8(src)]) else {
            errno::set_in(cs, EILSEQ);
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

twin! {
    /// `size_t mbrtowc(wchar_t *wchar, const char *mbchar, size_t count,
    /// mbstate_t *mbstate)`: the twin converts in the OS locale and reports
    /// in the OS state; the internal `mbstate_t` is the plain function's
    /// (r1 `locale-mbrtowc-split`, D890).
    mbrtowc, _o_mbrtowc => mbrtowc_in(out: Ptr, src: Ptr, n: Ptr, ps: Ptr) -> u64
}

fn mbrtowc_in(st: errno::State, out: u64, src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(st, out, src, n, state_at(ps, &MBRTOWC_STATE))
}

static MBSRTOWCS_STATE: AtomicU64 = AtomicU64::new(0);

twin! {
    /// `size_t mbsrtowcs(wchar_t *wcstr, const char **mbstr, size_t count,
    /// mbstate_t *mbstate)` (D764): `mbrtowc` character by character from
    /// `*mbstr`. At the terminator `*mbstr` becomes NULL; when `count` wide
    /// characters are stored first it points past the last one converted. A
    /// NULL `wcstr` only counts (and leaves `*mbstr`). `(size_t)-1` and
    /// `EILSEQ` for a sequence that does not convert. The twin was an alias;
    /// it converts in the OS locale and reports in the OS state now, over
    /// the one internal `mbstate_t` (inferred from r1's `mbrtowc`, D890).
    mbsrtowcs, _o_mbsrtowcs => mbsrtowcs_in(out: Ptr, src: Ptr, count: Ptr, ps: Ptr) -> u64
}

fn mbsrtowcs_in(st: errno::State, out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let ps = state_at(ps, &MBSRTOWCS_STATE);
    let mut at = ptr::read_ptr(src);
    if at == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let mut n = 0u64;
    while out == 0 || n < count {
        let mut unit = 0u16;
        let used = mbrtowc_at(st, ptr::addr_of(&mut unit), at, u64::MAX, ps);
        if used == u64::MAX {
            if out != 0 {
                ptr::write_ptr(src, at);
            }
            return u64::MAX;
        }
        if out != 0 {
            GuestPtr::<u16>::new(out).add(n as usize).write(unit);
        }
        if unit == 0 {
            if out != 0 {
                ptr::write_ptr(src, 0);
            }
            return n;
        }
        at += used;
        n += 1;
    }
    ptr::write_ptr(src, at);
    n
}

/// `wcsrtombs`'s, by CRT state (D888).
static WCSRTOMBS_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

twin! {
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
    wcsrtombs, _o_wcsrtombs => wcsrtombs_in(out: Ptr, src: Ptr, count: Ptr, ps: Ptr) -> u64
}

fn wcsrtombs_in(st: errno::State, out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let ps = state_at(ps, &WCSRTOMBS_STATE[st.index()]);
    let at = ptr::read_ptr(src);
    if at == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    store_pending(ps, Pending::default());
    let units = GuestPtr::<u16>::new(at);
    let dst = GuestPtr::<u8>::new(out);
    let (mut i, mut n) = (0usize, 0u64);
    loop {
        let u = units.add(i).read();
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && state_in(st).get(2) == Locale::Utf8 {
            let low = units.add(i + 1).read();
            if (0xdc00..=0xdfff).contains(&low) {
                c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
                used = 2;
            }
        }
        let Some((b, k)) = wide_to_mb_in(st, c).filter(|_| !(0xd800..=0xdfff).contains(&c)) else {
            if out != 0 {
                ptr::write_ptr(src, units.add(i).addr());
            }
            errno::set_in(st, EILSEQ);
            return u64::MAX;
        };
        if out != 0 && n + k as u64 > count {
            ptr::write_ptr(src, units.add(i).addr());
            return n;
        }
        if out != 0 {
            for (j, &v) in b[..k].iter().enumerate() {
                dst.add(n as usize + j).write(v);
            }
        }
        if u == 0 {
            if out != 0 {
                ptr::write_ptr(src, 0);
            }
            return n;
        }
        n += k as u64;
        i += used;
    }
}

twin! {
    /// `size_t mbrlen(const char *str, size_t count, mbstate_t *mbstate)`:
    /// `mbrtowc(NULL, str, count, mbstate)` with its own internal state,
    /// which the twin shares (r1 `locale-mbrlen-split plain=-2 twin=1`,
    /// D890).
    mbrlen, _o_mbrlen => mbrlen_in(src: Ptr, n: Ptr, ps: Ptr) -> u64
}

fn mbrlen_in(st: errno::State, src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(st, 0, src, n, state_at(ps, &MBRLEN_STATE))
}

twin! {
    /// `size_t wcrtomb(char *mbchar, wchar_t wchar, mbstate_t *mbstate)`.
    /// D204 / run 42213276670: a lone surrogate is EILSEQ, without pending state.
    wcrtomb, _o_wcrtomb => wcrtomb_in(out: Ptr, wc: u16, ps: Ptr) -> u64
}

fn wcrtomb_in(st: errno::State, out: u64, wc: u16, ps: u64) -> u64 {
    let ps = state_at(ps, &WCRTOMB_STATE[st.index()]);
    let (out, wc) = if out == 0 { (0, 0) } else { (out, wc) };
    store_pending(ps, Pending::default());
    let Some((b, k)) = wide_to_mb_in(st, u32::from(wc)) else {
        errno::set_in(st, EILSEQ);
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

fn fail_s(st: errno::State, ret: u64, dst: u64, size: u64, e: i32, unit: u64) -> i32 {
    if ret != 0 && e != EINVAL {
        ptr::write_ptr(ret, 0);
    }
    if dst != 0 && size != 0 {
        if unit == 2 { ptr::write_u16(dst, 0) } else { ptr::write_u8(dst, 0) }
    }
    if e != EILSEQ {
        crate::invalid::parameter_for(st);
    }
    errno::set_in(st, e);
    e
}

/// The next character of the narrow string at `src`: its UTF-16 units and
/// bytes, or `None` if it is invalid in the locale.
fn next_narrow(ctype: Locale, src: u64) -> Option<([u16; 2], usize, usize)> {
    read_character(ctype, src, 4)
}

twin! {
    /// `errno_t mbstowcs_s(size_t *ret, wchar_t *wcstr, size_t size, const char *mbstr, size_t count)`
    mbstowcs_s, _o_mbstowcs_s => mbstowcs_s_in(ret: Ptr, dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

fn mbstowcs_s_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    mbstowcs_s_l_in(st, ret, dst, size, src, count, 0)
}

twin! {
    /// `errno_t _mbstowcs_s_l(size_t *ret, wchar_t *wcstr, size_t size, const
    /// char *mbstr, size_t count, _locale_t locale)` (D895)
    _mbstowcs_s_l, _o__mbstowcs_s_l => mbstowcs_s_l_in(ret: Ptr, dst: Ptr, size: Ptr, src: Ptr, count: Ptr, locale: Ptr) -> i32
}

fn mbstowcs_s_l_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 2);
    }
    let ctype = ctype_of(st, locale);
    let (mut bytes, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        let Some((units, n, used)) = next_narrow(ctype, src + bytes) else {
            return fail_s(st, ret, dst, size, EILSEQ, 2);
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
                return fail_s(st, ret, dst, size, ERANGE, 2);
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
        ptr::write_ptr(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

/// The next character of the UTF-16 string at `src` (a surrogate pair is
/// one in UTF-8) in the locale's code page: its bytes and the units it
/// took, or `None`.
fn next_wide(ctype: Locale, src: u64) -> Option<([u8; 4], usize, u64)> {
    let u = ptr::read_u16(src);
    if (0xd800..=0xdbff).contains(&u) && ctype == Locale::Utf8 {
        let low = GuestPtr::<u16>::new(src).add(1).read();
        if !(0xdc00..=0xdfff).contains(&low) {
            return None;
        }
        let c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
        return wide_to_mb_at(ctype, c).map(|(b, n)| (b, n, 2));
    }
    wide_to_mb_at(ctype, u32::from(u)).map(|(b, n)| (b, n, 1))
}

twin! {
    /// `errno_t wcstombs_s(size_t *ret, char *mbstr, size_t size, const wchar_t *wcstr, size_t count)`
    wcstombs_s, _o_wcstombs_s => wcstombs_s_in(ret: Ptr, dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

fn wcstombs_s_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    wcstombs_s_l_in(st, ret, dst, size, src, count, 0)
}

twin! {
    /// `errno_t _wcstombs_s_l(size_t *ret, char *mbstr, size_t size, const
    /// wchar_t *wcstr, size_t count, _locale_t locale)` (D895)
    _wcstombs_s_l, _o__wcstombs_s_l => wcstombs_s_l_in(ret: Ptr, dst: Ptr, size: Ptr, src: Ptr, count: Ptr, locale: Ptr) -> i32
}

fn wcstombs_s_l_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 1);
    }
    let ctype = ctype_of(st, locale);
    let (mut units, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        if GuestPtr::<u16>::new(src).add(units as usize).read() == 0 {
            break;
        }
        let Some((b, n, used)) = next_wide(ctype, src + 2 * units) else {
            return fail_s(st, ret, dst, size, EILSEQ, 1);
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
                return fail_s(st, ret, dst, size, ERANGE, 1);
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
        ptr::write_ptr(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

// ------------------------------------------------------------------ D894

twin! {
    /// `wint_t btowc(int c)` (D894): the wide character of the single byte
    /// `c` in the state's `LC_CTYPE` locale, or `WEOF` for `EOF` and for a
    /// byte that is not a whole character (a UTF-8 lead byte).
    btowc, _o_btowc => btowc_in(c: i32) -> u16
}

fn btowc_in(st: errno::State, c: i32) -> u16 {
    if !(0..=255).contains(&c) {
        return 0xffff;
    }
    match mb_to_wide_in(st, &[c as u8]) {
        Some((units, 1, 1)) => units[0],
        _ => 0xffff,
    }
}

twin! {
    /// `int wctob(wint_t c)` (D894): the single byte of `c` in the state's
    /// `LC_CTYPE` locale, or `EOF` when it has none or needs more bytes.
    wctob, _o_wctob => wctob_in(c: u16) -> i32
}

fn wctob_in(st: errno::State, c: u16) -> i32 {
    if c == 0xffff {
        return -1;
    }
    match wide_to_mb_in(st, u32::from(c)) {
        Some((b, 1)) => i32::from(b[0]),
        _ => -1,
    }
}

twin! {
    /// `int mblen(const char *mbstr, size_t count)` (D894): the bytes of the
    /// character at `mbstr`, 0 for the terminator or a NULL string (no
    /// locale minwine has a state-dependent encoding), -1 when it is not a
    /// valid character within `count` bytes; as `mbtowc` with no output.
    mblen, _o_mblen => mblen_in(src: Ptr, max: usize) -> i32
}

fn mblen_in(st: errno::State, src: u64, max: usize) -> i32 {
    mblen_l_in(st, src, max, 0)
}

twin! {
    /// `int _mblen_l(const char *mbstr, size_t count, _locale_t locale)`
    /// (D895)
    _mblen_l, _o__mblen_l => mblen_l_in(src: Ptr, max: usize, locale: Ptr) -> i32
}

fn mblen_l_in(st: errno::State, src: u64, max: usize, locale: u64) -> i32 {
    mbtowc_l_in(st, 0, src, max, locale)
}

/// `mbrtoc16`'s and `mbrtoc32`'s internal `mbstate_t` objects (D894), one
/// per function, each shared by the plain function and its twin (D897, r3
/// `mbrtoc-c16-2byte-plain-twin` and the other crossings continue;
/// `mbrtoc-c16-then-c32-plain second=-1`: the two functions' are apart).
static MBRTOC16_STATE: AtomicU64 = AtomicU64::new(0);
static MBRTOC32_STATE: AtomicU64 = AtomicU64::new(0);

/// `MbState.state` while `mbrtoc16` holds the low surrogate of a character
/// in `MbState.wchar`.
const LOW_PENDING: u16 = 1;

/// One UTF-8 character from `src` (at most `n` bytes) through the pending
/// state at `ps`: `Ok((ch, used))`, or `Err(ret)` with -2 (incomplete,
/// state kept) or -1 (`EILSEQ`, state reset).
fn utf8_char(cs: errno::State, src: u64, n: u64, ps: u64) -> Result<(u32, u64), u64> {
    let mut st = load_pending(ps);
    let mut used = 0u64;
    loop {
        if used == n {
            store_pending(ps, st);
            return Err(u64::MAX - 1);
        }
        let b = GuestPtr::<u8>::new(src).add(used as usize).read();
        used += 1;
        match utf8_step(&mut st, &[b]) {
            Step::Done { ch, .. } => {
                store_pending(ps, Pending::default());
                return Ok((ch, used));
            }
            Step::Incomplete => {}
            Step::Invalid => {
                store_pending(ps, Pending::default());
                errno::set_in(cs, EILSEQ);
                return Err(u64::MAX);
            }
        }
    }
}

/// `size_t mbrtoc16(char16_t *pc16, const char *s, size_t n, mbstate_t
/// *state)` (D894, Learn "mbrtoc16, mbrtoc32"): one UTF-8 character, in every
/// locale. A character above U+FFFF stores its high surrogate and returns
/// its bytes; the next call stores the low one and returns -3 without
/// reading. -2 for an incomplete sequence (kept in the state), -1 with
/// `EILSEQ` for an invalid one. A NULL `s` is "" with `n` 1. The twin
/// shares the internal state and sets the OS state's `errno` (D897, r3
/// `mbrtoc-c16-then-c32-twin second=-1:-:e0`: the application's untouched).
fn mbrtoc16_in(st: errno::State, out: u64, src: u64, n: u64, ps: u64) -> u64 {
    let ps = state_at(ps, &MBRTOC16_STATE);
    let (out, src, n) = if src == 0 { (0, c"".as_ptr() as u64, 1) } else { (out, src, n) };
    let state = GuestPtr::<MbState>::new(ps);
    if field!(state, MbState.state).read() == LOW_PENDING {
        let low = field!(state, MbState.wchar).read() as u16;
        store_pending(ps, Pending::default());
        if out != 0 {
            ptr::write_u16(out, low);
        }
        return u64::MAX - 2;
    }
    let (ch, used) = match utf8_char(st, src, n, ps) {
        Ok(r) => r,
        Err(ret) => return ret,
    };
    let unit = if ch > 0xffff {
        let v = ch - 0x10000;
        field!(state, MbState.wchar).write(0xdc00 + (v & 0x3ff));
        field!(state, MbState.byte).write(0);
        field!(state, MbState.state).write(LOW_PENDING);
        (0xd800 + (v >> 10)) as u16
    } else {
        ch as u16
    };
    if out != 0 {
        ptr::write_u16(out, unit);
    }
    if ch == 0 { 0 } else { used }
}

twin! {
    /// `size_t mbrtoc16(char16_t *pc16, const char *s, size_t n, mbstate_t
    /// *state)`: see [`mbrtoc16_in`].
    mbrtoc16, _o_mbrtoc16 => mbrtoc16_in(out: Ptr, src: Ptr, n: Ptr, ps: Ptr) -> u64
}

/// `mbrtoc32` (D894): `mbrtoc16` storing the whole code point; the twin
/// shares the internal state, as `mbrtoc16`'s (D897).
fn mbrtoc32_in(st: errno::State, out: u64, src: u64, n: u64, ps: u64) -> u64 {
    let ps = state_at(ps, &MBRTOC32_STATE);
    let (out, src, n) = if src == 0 { (0, c"".as_ptr() as u64, 1) } else { (out, src, n) };
    let (ch, used) = match utf8_char(st, src, n, ps) {
        Ok(r) => r,
        Err(ret) => return ret,
    };
    if out != 0 {
        ptr::write_u32(out, ch);
    }
    if ch == 0 { 0 } else { used }
}

twin! {
    /// `size_t mbrtoc32(char32_t *pc32, const char *s, size_t n, mbstate_t
    /// *state)`: see [`mbrtoc32_in`].
    mbrtoc32, _o_mbrtoc32 => mbrtoc32_in(out: Ptr, src: Ptr, n: Ptr, ps: Ptr) -> u64
}

/// `c16rtomb`'s and `c32rtomb`'s internal `mbstate_t` objects (D1271), one
/// per function as `mbrtoc16`'s and `mbrtoc32`'s are.
static C16RTOMB_STATE: AtomicU64 = AtomicU64::new(0);
static C32RTOMB_STATE: AtomicU64 = AtomicU64::new(0);

/// `size_t c16rtomb(char *mbstr, char16_t c16, mbstate_t *mbstate)` (D1271,
/// Learn "c16rtomb, c32rtomb"): UTF-8 in every locale. A high surrogate is
/// kept in the state and stores nothing (0); the low one after it stores the
/// character. Any other surrogate, or anything else after a high one, is -1
/// with `EILSEQ`, the state reset. A NULL `mbstr` is a NUL to a buffer of the
/// function's own.
#[unsafe(no_mangle)]
pub extern "C" fn c16rtomb(out: Ptr, c: u16, ps: Ptr) -> u64 {
    let ps = state_at(nt_types::wide(ps), &C16RTOMB_STATE);
    let c = if nt_types::wide(out) == 0 { 0 } else { c };
    let kept = field!(GuestPtr::<MbState>::new(ps), MbState.wchar);
    // A null character ends in the initial state, whatever was kept (Learn).
    let high = if c == 0 { 0 } else { kept.read() };
    let ch = match (high, c) {
        (0, 0xd800..=0xdbff) => {
            kept.write(c.into());
            return 0;
        }
        (0, _) => c.into(),
        (_, 0xdc00..=0xdfff) => 0x10000 + ((high & 0x3ff) << 10) + (u32::from(c) & 0x3ff),
        _ => u32::MAX,
    };
    utf8_out(nt_types::wide(out), ch, ps)
}

/// `size_t c32rtomb(char *mbstr, char32_t c32, mbstate_t *mbstate)` (D1271):
/// the UTF-8 of `c32`; see [`c16rtomb`].
#[unsafe(no_mangle)]
pub extern "C" fn c32rtomb(out: Ptr, c: u32, ps: Ptr) -> u64 {
    let ps = state_at(nt_types::wide(ps), &C32RTOMB_STATE);
    utf8_out(nt_types::wide(out), if nt_types::wide(out) == 0 { 0 } else { c }, ps)
}

/// `ch` in UTF-8 at `out` (nowhere for NULL) and its length, or -1 with
/// `EILSEQ` when it is no character; the state at `ps` reset.
fn utf8_out(out: u64, ch: u32, ps: u64) -> u64 {
    store_pending(ps, Pending::default());
    let Some(ch) = char::from_u32(ch) else {
        errno::set_in(errno::State::App, EILSEQ);
        return u64::MAX;
    };
    let mut buf = [0u8; 4];
    let text = ch.encode_utf8(&mut buf).as_bytes();
    if out != 0 {
        ptr::copy(out, text.as_ptr() as u64, text.len() as u64);
    }
    text.len() as u64
}

/// `mbsrtowcs_s`'s internal state, shared by the twin as `mbsrtowcs`'s
/// (D894, inferred from D890's restartable rule).
static MBSRTOWCS_S_STATE: AtomicU64 = AtomicU64::new(0);
/// `wcrtomb_s`'s and `wcsrtombs_s`'s, by CRT state as `wcrtomb`'s (D888).
static WCRTOMB_S_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static WCSRTOMBS_S_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// An `EILSEQ` of a restartable `_s` conversion (Learn): the count -1, the
/// destination emptied, no handler.
fn ilseq_s(st: errno::State, ret: u64, dst: u64, size: u64, unit: u64) -> i32 {
    if ret != 0 {
        ptr::write_ptr(ret, u64::MAX);
    }
    fail_s(st, 0, dst, size, EILSEQ, unit)
}

twin! {
    /// `errno_t mbsrtowcs_s(size_t *pReturnValue, wchar_t *wcstr, size_t
    /// sizeInWords, const char **mbstr, size_t count, mbstate_t *mbstate)`
    /// (D894, Learn "mbsrtowcs_s"): `mbsrtowcs` with `mbstowcs_s`'s checks.
    /// The count includes the terminator; a NULL destination ignores
    /// `count` and measures. With a destination, `*mbstr` becomes NULL at
    /// the terminator, else points past the last converted character.
    mbsrtowcs_s, _o_mbsrtowcs_s => mbsrtowcs_s_in(ret: Ptr, dst: Ptr, size: Ptr, src: Ptr, count: Ptr, ps: Ptr) -> i32
}

fn mbsrtowcs_s_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64, ps: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 || ptr::read_ptr(src) == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 2);
    }
    let ps = state_at(ps, &MBSRTOWCS_S_STATE);
    let mut at = ptr::read_ptr(src);
    let (mut n, mut truncated) = (0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && n == count {
            break;
        }
        let mut unit = 0u16;
        let used = mbrtowc_at(st, ptr::addr_of(&mut unit), at, u64::MAX, ps);
        if used == u64::MAX {
            return ilseq_s(st, ret, dst, size, 2);
        }
        if unit == 0 {
            if dst != 0 {
                GuestPtr::<u16>::new(dst).add(n as usize).write(0);
                ptr::write_ptr(src, 0);
            }
            if ret != 0 {
                ptr::write_ptr(ret, n + 1);
            }
            return 0;
        }
        if dst != 0 {
            if n + 1 >= size {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE, 2);
            }
            GuestPtr::<u16>::new(dst).add(n as usize).write(unit);
        }
        n += 1;
        at += used;
    }
    GuestPtr::<u16>::new(dst).add(n as usize).write(0);
    ptr::write_ptr(src, at);
    if ret != 0 {
        ptr::write_ptr(ret, n + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

twin! {
    /// `errno_t wcsrtombs_s(size_t *pReturnValue, char *mbstr, size_t
    /// sizeInBytes, const wchar_t **wcstr, size_t count, mbstate_t
    /// *mbstate)` (D894, Learn "wcsrtombs_s"): `wcsrtombs` with
    /// `wcstombs_s`'s checks, `count` in bytes; `*wcstr` as `mbsrtowcs_s`
    /// sets `*mbstr`.
    wcsrtombs_s, _o_wcsrtombs_s => wcsrtombs_s_in(ret: Ptr, dst: Ptr, size: Ptr, src: Ptr, count: Ptr, ps: Ptr) -> i32
}

fn wcsrtombs_s_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64, ps: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 || ptr::read_ptr(src) == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 1);
    }
    store_pending(state_at(ps, &WCSRTOMBS_S_STATE[st.index()]), Pending::default());
    let mut at = ptr::read_ptr(src);
    let (mut n, mut truncated) = (0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && n == count {
            break;
        }
        if ptr::read_u16(at) == 0 {
            if dst != 0 {
                GuestPtr::<u8>::new(dst).add(n as usize).write(0);
                ptr::write_ptr(src, 0);
            }
            if ret != 0 {
                ptr::write_ptr(ret, n + 1);
            }
            return 0;
        }
        let Some((b, k, used)) = next_wide(state_in(st).get(2), at) else {
            return ilseq_s(st, ret, dst, size, 1);
        };
        let k = k as u64;
        if dst != 0 {
            if count != TRUNCATE && n + k > count {
                break;
            }
            if n + k >= size {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE, 1);
            }
            for (i, &v) in b[..k as usize].iter().enumerate() {
                GuestPtr::<u8>::new(dst).add(n as usize + i).write(v);
            }
        }
        n += k;
        at += 2 * used;
    }
    GuestPtr::<u8>::new(dst).add(n as usize).write(0);
    ptr::write_ptr(src, at);
    if ret != 0 {
        ptr::write_ptr(ret, n + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

twin! {
    /// `errno_t wcrtomb_s(size_t *pReturnValue, char *mbchar, size_t
    /// sizeOfmbchar, wchar_t wchar, mbstate_t *mbstate)` (D894, Learn
    /// "wcrtomb_s"): `wcrtomb` into a sized buffer. A character the locale
    /// cannot spell: -1 and `EILSEQ`. Inferred: a NULL `mbchar` converts
    /// L'\0' to an internal buffer (1); a size of 0, or one too small,
    /// `EINVAL` with the handler, as `wctomb_s`.
    wcrtomb_s, _o_wcrtomb_s => wcrtomb_s_in(ret: Ptr, out: Ptr, size: Ptr, wc: u16, ps: Ptr) -> i32
}

fn wcrtomb_s_in(st: errno::State, ret: u64, out: u64, size: u64, wc: u16, ps: u64) -> i32 {
    store_pending(state_at(ps, &WCRTOMB_S_STATE[st.index()]), Pending::default());
    if out == 0 {
        if ret != 0 {
            ptr::write_ptr(ret, 1);
        }
        return 0;
    }
    let Some((b, k)) = wide_to_mb_in(st, u32::from(wc)).filter(|_| !(0xd800..=0xdfff).contains(&wc)) else {
        if ret != 0 {
            ptr::write_ptr(ret, u64::MAX);
        }
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    if size == 0 || (k as u64) > size {
        return crate::invalid::fail_in(st, EINVAL);
    }
    for (i, &v) in b[..k].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(v);
    }
    if ret != 0 {
        ptr::write_ptr(ret, k as u64);
    }
    0
}

twin! {
    /// `errno_t wctomb_s(int *pRetValue, char *mbchar, size_t sizeInBytes,
    /// wchar_t wchar)` (D894, Learn "wctomb_s"'s error table): a NULL
    /// `mbchar` with a size, a size above `INT_MAX` or one too small is
    /// `EINVAL` with the handler, `*pRetValue` untouched; a NULL `mbchar`
    /// with size 0 stores 0; a character the locale cannot spell stores -1
    /// and returns `EILSEQ`.
    wctomb_s, _o_wctomb_s => wctomb_s_in(ret: Ptr, out: Ptr, size: Ptr, wc: u16) -> i32
}

fn wctomb_s_in(st: errno::State, ret: u64, out: u64, size: u64, wc: u16) -> i32 {
    wctomb_s_l_in(st, ret, out, size, wc, 0)
}

twin! {
    /// `errno_t _wctomb_s_l(int *ret, char *mbchar, size_t size, wchar_t
    /// wchar, _locale_t locale)` (D895)
    _wctomb_s_l, _o__wctomb_s_l => wctomb_s_l_in(ret: Ptr, out: Ptr, size: Ptr, wc: u16, locale: Ptr) -> i32
}

fn wctomb_s_l_in(st: errno::State, ret: u64, out: u64, size: u64, wc: u16, locale: u64) -> i32 {
    if (out == 0 && size > 0) || size > i32::MAX as u64 {
        return crate::invalid::fail_in(st, EINVAL);
    }
    if out == 0 {
        if ret != 0 {
            ptr::write_u32(ret, 0);
        }
        return 0;
    }
    let Some((b, k)) = wide_to_mb_at(ctype_of(st, locale), u32::from(wc)) else {
        if ret != 0 {
            ptr::write_u32(ret, u32::MAX);
        }
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    if (k as u64) > size {
        return crate::invalid::fail_in(st, EINVAL);
    }
    for (i, &v) in b[..k].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(v);
    }
    if ret != 0 {
        ptr::write_u32(ret, k as u32);
    }
    0
}

twin! {
    /// `wchar_t *_wsetlocale(int category, const wchar_t *locale)` (D894):
    /// `setlocale` in the calling state's locale (D889) with the name and
    /// the result in UTF-16; the result in the state's own buffer of the
    /// thread. A name with a unit above 0x7F, or longer than 255 units,
    /// names no locale minwine has: NULL (inferred).
    _wsetlocale, _o__wsetlocale => wsetlocale_in(category: i32, name: Ptr) -> u64
}

fn wsetlocale_in(st: errno::State, category: i32, name: u64) -> u64 {
    let mut narrow = [0u8; 256];
    let arg = if name == 0 {
        0
    } else {
        let w = GuestPtr::<u16>::new(name);
        let mut i = 0;
        loop {
            let u = w.add(i).read();
            if u == 0 {
                break;
            }
            if u >= 0x80 || i == narrow.len() - 1 {
                // An invalid category reports as `setlocale` reports it.
                if !(0..=5).contains(&category) {
                    setlocale_in(st, category, 0);
                }
                return 0;
            }
            narrow[i] = u as u8;
            i += 1;
        }
        ptr::addr_of(&mut narrow)
    };
    let r = setlocale_in(st, category, arg);
    if r == 0 {
        return 0;
    }
    let out = GuestPtr::<u16>::new(st.wlocale());
    let mut i = 0;
    while i < 511 {
        let b = GuestPtr::<u8>::new(r).add(i).read();
        if b == 0 {
            break;
        }
        out.add(i).write(u16::from(b));
        i += 1;
    }
    out.add(i).write(0);
    out.addr()
}

twin! {
    /// `UINT ___lc_collate_cp_func(void)` (D894): the code page of the
    /// state's `LC_COLLATE` locale, 0 in "C" as `___lc_codepage_func`'s
    /// (inferred).
    ___lc_collate_cp_func, _o____lc_collate_cp_func => lc_collate_cp_in() -> u32
}

fn lc_collate_cp_in(st: errno::State) -> u32 {
    state_in(st).get(1).codepage()
}
