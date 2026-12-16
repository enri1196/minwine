//! D107 locale subset; independent categories and per-thread snapshots (D177).
use crate::errno::{self, Ptd};
use crate::imports::{RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use crt::abi::{LocaleObject, MbState};
use crt::locale::{LconvGeneration, Locale, State};
use crt::secure::{EILSEQ, EINVAL, ERANGE, Pending, STRUNCATE, Step, TRUNCATE, utf8_step};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::CriticalSectionStorage;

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
    setlocale, _o_setlocale => setlocale_in(category: i32, name: u64) -> u64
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
    guest_common::locale::lconv(lconv, state_in(st), false);
    recorded.write(generation);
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
    let first = *bytes.first()?;
    match state_in(st).get(2) {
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
    match state_in(st).get(2) {
        Locale::C => (c < 256).then_some(([c as u8, 0, 0, 0], 1)),
        Locale::Ansi => Some(([rtl::cp1252::from_unicode(u16::try_from(c).ok()?)?, 0, 0, 0], 1)),
        Locale::Utf8 => {
            let mut b = [0; 4];
            let n = char::from_u32(c)?.encode_utf8(&mut b).len();
            Some((b, n))
        }
    }
}
fn read_character(st: errno::State, src: u64, max: usize) -> Option<([u16; 2], usize, usize)> {
    if max == 0 {
        return None;
    }
    let mut bytes = [0; 4];
    bytes[0] = ptr::read_u8(src);
    let n = if state_in(st).get(2) == Locale::Utf8 {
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
    mb_to_wide_in(st, &bytes[..n])
}

// The conversions over the locale's code page: each twin converts in the OS
// state's locale and reports through its errno and handler (D889).
twin! {
    /// `int mbtowc(wchar_t *wchar, const char *mbchar, size_t count)`
    mbtowc, _o_mbtowc => mbtowc_in(out: u64, src: u64, max: usize) -> i32
}

fn mbtowc_in(st: errno::State, out: u64, src: u64, max: usize) -> i32 {
    if src == 0 {
        return 0;
    }
    let Some((units, count, bytes)) = read_character(st, src, max) else {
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
    wctomb, _o_wctomb => wctomb_in(out: u64, unit: u16) -> i32
}

fn wctomb_in(st: errno::State, out: u64, unit: u16) -> i32 {
    if out == 0 {
        return 0;
    }
    let Some((b, n)) = wide_to_mb_in(st, u32::from(unit)) else {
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
    mbstowcs, _o_mbstowcs => mbstowcs_in(out: u64, src: u64, max: usize) -> usize
}

fn mbstowcs_in(st: errno::State, out: u64, src: u64, max: usize) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail_in(st, usize::MAX);
    }
    let (mut bytes, mut written) = (0, 0);
    while out == 0 || written < max {
        let Some((units, n, used)) = read_character(st, src + bytes, 4) else {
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
    wcstombs, _o_wcstombs => wcstombs_in(out: u64, src: u64, max: usize) -> usize
}

fn wcstombs_in(st: errno::State, out: u64, src: u64, max: usize) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail_in(st, usize::MAX);
    }
    let (mut units, mut written) = (0, 0);
    while out == 0 || written < max {
        let u = GuestPtr::<u16>::new(src).add(units).read();
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && state_in(st).get(2) == Locale::Utf8 {
            let low = GuestPtr::<u16>::new(src).add(units + 1).read();
            if !(0xdc00..=0xdfff).contains(&low) {
                errno::set_in(st, errno::EILSEQ);
                return usize::MAX;
            }
            c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
            used = 2;
        }
        let Some((b, n)) = wide_to_mb_in(st, c) else {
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
    _mbstrlen, _o__mbstrlen => mbstrlen_in(s: u64) -> u64
}

fn mbstrlen_in(st: errno::State, s: u64) -> u64 {
    if s == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let (mut n, mut at) = (0u64, s);
    while ptr::read_u8(at) != 0 {
        let Some((_, _, used)) = read_character(st, at, 4) else {
            errno::set_in(st, EILSEQ);
            return u64::MAX;
        };
        n += 1;
        at += used as u64;
    }
    n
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
    _create_locale, _o__create_locale => create_locale_in(category: i32, name: u64) -> u64
}

fn create_locale_in(st: errno::State, category: i32, name: u64) -> u64 {
    if name == 0 {
        return 0;
    }
    let Some(state) = crt::locale::create(category, crate::ptr::cstr(name)) else { return 0 };
    let block = crate::heap::alloc_in(st, size_of::<LocaleObject>() as u64, true);
    if block == 0 {
        return 0;
    }
    let ctype = state.get(2);
    GuestPtr::<LocaleObject>::new(block).write(LocaleObject {
        locinfo: block + core::mem::offset_of!(LocaleObject, pctype) as u64,
        mbcinfo: 0,
        pctype: crate::string::pctype_of(ctype.codepage()),
        mb_cur_max: ctype.mb_max(),
        lc_codepage: ctype.codepage(),
        state: state.0,
        _pad0: 0,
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
    _wcreate_locale, _o__wcreate_locale => wcreate_locale_in(category: i32, name: u64) -> u64
}

/// `void _free_locale(_locale_t locale)` (D892): frees a block
/// `_create_locale` made; NULL does nothing. Its twin is an alias: no CRT
/// state.
#[unsafe(no_mangle)]
pub extern "C" fn _free_locale(locale: u64) {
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
    mbrtowc, _o_mbrtowc => mbrtowc_in(out: u64, src: u64, n: u64, ps: u64) -> u64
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
    mbsrtowcs, _o_mbsrtowcs => mbsrtowcs_in(out: u64, src: u64, count: u64, ps: u64) -> u64
}

fn mbsrtowcs_in(st: errno::State, out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let ps = state_at(ps, &MBSRTOWCS_STATE);
    let mut at = ptr::read_u64(src);
    if at == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let mut n = 0u64;
    while out == 0 || n < count {
        let mut unit = 0u16;
        let used = mbrtowc_at(st, ptr::addr_of(&mut unit), at, u64::MAX, ps);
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
    wcsrtombs, _o_wcsrtombs => wcsrtombs_in(out: u64, src: u64, count: u64, ps: u64) -> u64
}

fn wcsrtombs_in(st: errno::State, out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let ps = state_at(ps, &WCSRTOMBS_STATE[st.index()]);
    let at = GuestPtr::<u64>::new(src).read();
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
                GuestPtr::<u64>::new(src).write(units.add(i).addr());
            }
            errno::set_in(st, EILSEQ);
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

twin! {
    /// `size_t mbrlen(const char *str, size_t count, mbstate_t *mbstate)`:
    /// `mbrtowc(NULL, str, count, mbstate)` with its own internal state,
    /// which the twin shares (r1 `locale-mbrlen-split plain=-2 twin=1`,
    /// D890).
    mbrlen, _o_mbrlen => mbrlen_in(src: u64, n: u64, ps: u64) -> u64
}

fn mbrlen_in(st: errno::State, src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(st, 0, src, n, state_at(ps, &MBRLEN_STATE))
}

twin! {
    /// `size_t wcrtomb(char *mbchar, wchar_t wchar, mbstate_t *mbstate)`.
    /// D204 / run 42213276670: a lone surrogate is EILSEQ, without pending state.
    wcrtomb, _o_wcrtomb => wcrtomb_in(out: u64, wc: u16, ps: u64) -> u64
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
        ptr::write_u64(ret, 0);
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
fn next_narrow(st: errno::State, src: u64) -> Option<([u16; 2], usize, usize)> {
    read_character(st, src, 4)
}

twin! {
    /// `errno_t mbstowcs_s(size_t *ret, wchar_t *wcstr, size_t size, const char *mbstr, size_t count)`
    mbstowcs_s, _o_mbstowcs_s => mbstowcs_s_in(ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32
}

fn mbstowcs_s_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 2);
    }
    let (mut bytes, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        let Some((units, n, used)) = next_narrow(st, src + bytes) else {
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
        ptr::write_u64(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

/// The next character of the UTF-16 string at `src` (a surrogate pair is
/// one in UTF-8) in the locale's code page: its bytes and the units it
/// took, or `None`.
fn next_wide(st: errno::State, src: u64) -> Option<([u8; 4], usize, u64)> {
    let u = ptr::read_u16(src);
    if (0xd800..=0xdbff).contains(&u) && state_in(st).get(2) == Locale::Utf8 {
        let low = GuestPtr::<u16>::new(src).add(1).read();
        if !(0xdc00..=0xdfff).contains(&low) {
            return None;
        }
        let c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
        return wide_to_mb_in(st, c).map(|(b, n)| (b, n, 2));
    }
    wide_to_mb_in(st, u32::from(u)).map(|(b, n)| (b, n, 1))
}

twin! {
    /// `errno_t wcstombs_s(size_t *ret, char *mbstr, size_t size, const wchar_t *wcstr, size_t count)`
    wcstombs_s, _o_wcstombs_s => wcstombs_s_in(ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32
}

fn wcstombs_s_in(st: errno::State, ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 1);
    }
    let (mut units, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        if GuestPtr::<u16>::new(src).add(units as usize).read() == 0 {
            break;
        }
        let Some((b, n, used)) = next_wide(st, src + 2 * units) else {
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
        ptr::write_u64(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}
