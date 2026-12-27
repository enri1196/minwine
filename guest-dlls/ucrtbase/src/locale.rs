//! D107 locale subset; independent categories and per-thread snapshots (D177).
use crate::errno::{self, Ptd};
use crate::imports::{RtlInitializeCriticalSection, RtlLeaveCriticalSection};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use crt::abi::{Lconv, LocaleObject, MbState};
use crt::locale::{LconvGeneration, Locale, Name, Spellings, State};
use crt::secure::{EILSEQ, EINVAL, Pending, Step, utf8_step};
// The cores this DLL shares with msvcrt.dll (D1322).
use crt_text::block::Block;
use crt_text::invalid;
pub(crate) use crt_text::locale::*;
use crt_text::lock;
use crt_text::ptr::cstr;
use guest_common::atomic::Atomic;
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
        _ => return invalid::fail_in(st, -1),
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
    RtlInitializeCriticalSection(LOCALE_LOCK.ptr());
}

/// `void _lock_locales(void)`: hold the global locale's lock.
#[unsafe(no_mangle)]
pub extern "C" fn _lock_locales() {
    core::mem::forget(lock::hold(&LOCALE_LOCK));
}

/// `void _unlock_locales(void)`: release what `_lock_locales` took.
#[unsafe(no_mangle)]
pub extern "C" fn _unlock_locales() {
    RtlLeaveCriticalSection(LOCALE_LOCK.ptr());
}

twin! {
    /// `char *setlocale(int category, const char *locale)`: the twin sets
    /// and queries the OS state's own locale, with the same names accepted
    /// (D889).
    setlocale, _o_setlocale => setlocale_in(category: i32, name: GuestPtr<u8>) -> GuestPtr<u8>
}

/// The names that programs gave and that `setlocale` gives back as they were
/// written, `en-US` for one (native run C11, D1463): both CRT states'.
static SPELLINGS: Spellings = Spellings::new();

/// The handler runs and the name is read without the lock: both are the
/// program's.
fn setlocale_in(st: errno::State, category: i32, name: GuestPtr<u8>) -> GuestPtr<u8> {
    if !(0..=5).contains(&category) {
        return invalid::fail_in(st, GuestPtr::null());
    }
    if name.is_null() {
        let _held = lock::hold(&LOCALE_LOCK);
        return query(st, category);
    }
    let given = cstr(name);
    let mut text = [0; 64];
    if let Some(text) = text.get_mut(..given.len()) {
        text.copy_from_slice(given);
        let _held = lock::hold(&LOCALE_LOCK);
        return set(st, category, text);
    }
    // One that names every category may be of any length (native run C13).
    let Some(copy) = Block::<_, u8>::zeroed(st, given.len() + 1) else { return GuestPtr::null() };
    ptr::write_bytes(copy.ptr(), given);
    let _held = lock::hold(&LOCALE_LOCK);
    set(st, category, cstr(copy.ptr()))
}

/// `category` of `st`'s locale to `name`'s, and what `setlocale` answers.
/// [`LOCALE_LOCK`] is held, so nothing else changes the global locale.
fn set(st: errno::State, category: i32, name: &[u8]) -> GuestPtr<u8> {
    let old = state_in(st);
    let Some(new) = old.set_ucrt(category, name, &SPELLINGS) else { return GuestPtr::null() };
    let (mode, own) = thread_slots(st);
    let numbers = matches!(category, 0 | 3 | 4);
    if mode.read() == 1 {
        own.write(new.0);
    } else {
        global_of(st).store(new.0, Ordering::Release);
        if numbers && new != old {
            generation_of(st).bump();
        }
    }
    if numbers {
        refresh_lconv_in(st, generation_of(st).current());
    }
    query(st, category)
}

/// The name of `category` of `st`'s locale. One name for all categories stays
/// where it is; the others are written into a buffer of the thread's.
fn query(st: errno::State, category: i32) -> GuestPtr<u8> {
    let s = state_in(st);
    if category != 0 || s.has_one_name() {
        return match s.name(category.max(1), &SPELLINGS) {
            Name::Long(name) => ptr::start_of(name),
            Name::Kept(name) => ptr::start_of(name).cast(),
        };
    }
    let p = errno::ptd();
    let buf = if st == errno::State::Os { field!(p, Ptd.os_locale_query) } else { field!(p, Ptd.locale_query) };
    let mut text = [0; 256];
    let n = s.describe_kept(&SPELLINGS, &mut text);
    ptr::write_bytes(buf.cast(), &text[..n]);
    buf.cast()
}

fn generation_of(st: errno::State) -> &'static LconvGeneration {
    if st == errno::State::Os { &OS_GENERATION } else { &GENERATION }
}

/// `L"en-US"`: the Windows name of the locales with a long name
/// (`English_United States.1252` and `.utf8`).
static EN_US: [u16; 6] = [b'e' as u16, b'n' as u16, b'-' as u16, b'U' as u16, b'S' as u16, 0];
/// `___lc_locale_name_func`'s arrays, by category (`LC_ALL` first): the
/// application's and the OS state's (D889).
static LOCALE_NAMES: [[Atomic<GuestPtr<u16>>; 6]; 2] = [const { [const { Atomic::zero() }; 6] }; 2];

twin! {
    /// `wchar_t **___lc_locale_name_func(void)`: the current locale's Windows
    /// name per category, NULL for a category in the "C" locale (UCRT's
    /// `locale_name` array): `en-us` of `en-us.utf8`, as `setlocale` was given it (native
    /// run C13; not of `english`, whose name is `en` there). Partial: one array per
    /// process and state, rewritten from the calling thread's locale at each call.
    ___lc_locale_name_func, _o____lc_locale_name_func => locale_name_in() -> GuestPtr<GuestPtr<u16>>
}

fn locale_name_in(st: errno::State) -> GuestPtr<GuestPtr<u16>> {
    let s = state_in(st);
    let names = &LOCALE_NAMES[st.index()];
    for (category, slot) in names.iter().enumerate().skip(1) {
        let category = category as i32;
        let name = match s.windows_name(category, &SPELLINGS) {
            _ if s.get(category) == Locale::C => GuestPtr::null(),
            Some(kept) => ptr::start_of(kept).cast(),
            None => ptr::start_of(&EN_US),
        };
        slot.store(name);
    }
    names[0].ptr()
}

twin! {
    /// `struct lconv *localeconv(void)`: the thread's object, rebuilt when
    /// its state's locale changed; the OS state has its own (D889).
    localeconv, _o_localeconv => localeconv_in() -> GuestPtr<Lconv>
}

fn localeconv_in(st: errno::State) -> GuestPtr<Lconv> {
    let (lconv, recorded) = lconv_slots(st);
    if let Some(generation) = generation_of(st).refresh_generation(recorded.read()) {
        refresh_lconv_in(st, generation);
    }
    lconv
}

/// State `st`'s `lconv` in this thread's block, and its generation.
fn lconv_slots(st: errno::State) -> (GuestPtr<Lconv>, GuestPtr<u32>) {
    let ptd = errno::ptd();
    match st {
        errno::State::App => (field!(ptd, Ptd.lconv), field!(ptd, Ptd.lconv_generation)),
        errno::State::Os => (field!(ptd, Ptd.os_lconv), field!(ptd, Ptd.os_lconv_generation)),
    }
}

fn refresh_lconv_in(st: errno::State, generation: u32) {
    let (lconv, recorded) = lconv_slots(st);
    crt_text::locale::fill_lconv(lconv, state_in(st), UNSIGNED_CHAR.load(Ordering::Acquire));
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
pub extern "C" fn ___mb_cur_max_l_func(locale: LocalePtr) -> i32 {
    ctype_of(errno::State::App, locale).mb_max()
}

/// CRT paths use ACP for C and ANSI, UTF-8 only when explicitly selected.
pub fn file_codepage() -> u32 {
    file_codepage_in(errno::State::App)
}

/// [`file_codepage`] of CRT state `st`'s locale: a twin's narrow names
/// convert in the OS locale (D888, D890).
pub fn file_codepage_in(st: errno::State) -> u32 {
    crt_text::locale::file_codepage_in(st)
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

pub fn wide_to_mb(c: u32) -> Option<([u8; 4], usize)> {
    wide_to_mb_in(errno::State::App, c)
}

// The conversions over the locale's code page: each twin converts in the OS
// state's locale and reports through its errno and handler (D889). Each
// `_l` form (D895) is its plain function's core in the `_locale_t`'s
// `LC_CTYPE` locale, or in the calling state's for NULL; the plain function
// is that core with NULL.
twin! {
    /// `int mbtowc(wchar_t *wchar, const char *mbchar, size_t count)`
    mbtowc, _o_mbtowc => mbtowc_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize) -> i32
}

twin! {
    /// `int _mbtowc_l(wchar_t *wchar, const char *mbchar, size_t count,
    /// _locale_t locale)` (D895)
    _mbtowc_l, _o__mbtowc_l => mbtowc_l_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> i32
}

twin! {
    /// `int wctomb(char *mbchar, wchar_t wchar)`
    wctomb, _o_wctomb => wctomb_in(out: GuestPtr<u8>, unit: u16) -> i32
}

twin! {
    /// `int _wctomb_l(char *mbchar, wchar_t wchar, _locale_t locale)` (D895)
    _wctomb_l, _o__wctomb_l => wctomb_l_in(out: GuestPtr<u8>, unit: u16, locale: LocalePtr) -> i32
}

twin! {
    /// `size_t mbstowcs(wchar_t *wcstr, const char *mbstr, size_t count)`
    mbstowcs, _o_mbstowcs => mbstowcs_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize) -> usize
}

twin! {
    /// `size_t _mbstowcs_l(wchar_t *wcstr, const char *mbstr, size_t count,
    /// _locale_t locale)` (D895)
    _mbstowcs_l, _o__mbstowcs_l => mbstowcs_l_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> usize
}

twin! {
    /// `size_t wcstombs(char *mbstr, const wchar_t *wcstr, size_t count)`
    wcstombs, _o_wcstombs => wcstombs_in(out: GuestPtr<u8>, src: GuestPtr<u16>, max: usize) -> usize
}

twin! {
    /// `size_t _wcstombs_l(char *mbstr, const wchar_t *wcstr, size_t count,
    /// _locale_t locale)` (D895)
    _wcstombs_l, _o__wcstombs_l => wcstombs_l_in(out: GuestPtr<u8>, src: GuestPtr<u16>, max: usize, locale: LocalePtr) -> usize
}

twin! {
    /// `size_t _mbstrlen(const char *str)` (D892): the characters before the
    /// terminator in the state's `LC_CTYPE` locale (Learn "strlen, ...,
    /// _mbstrlen": not the `_setmbcp` page): every byte in "C" and code page
    /// 1252, a UTF-8 sequence in a UTF-8 locale. An invalid sequence is
    /// `(size_t)-1` with `EILSEQ`; NULL is an invalid parameter, -1 with
    /// `EINVAL` (inferred, as `mbstowcs` here).
    _mbstrlen, _o__mbstrlen => mbstrlen_in(s: GuestPtr<u8>) -> usize
}

twin! {
    /// `size_t _mbstrlen_l(const char *str, _locale_t locale)` (D896):
    /// `_mbstrlen` in the `_locale_t`'s `LC_CTYPE` locale, the calling
    /// state's for NULL (D895).
    _mbstrlen_l, _o__mbstrlen_l => mbstrlen_l_in(s: GuestPtr<u8>, locale: LocalePtr) -> usize
}

twin! {
    /// `size_t _mbstrnlen(const char *str, size_t numberOfElements)`
    /// (D896), Learn "strnlen, ..., _mbstrnlen": the characters of the
    /// state's `LC_CTYPE` locale before the terminator, `numberOfElements`
    /// when no terminator comes within that many bytes; NULL or a count
    /// above `INT_MAX` is the invalid parameter, -1 with `EINVAL`; an
    /// invalid character -1 with `EILSEQ`.
    _mbstrnlen, _o__mbstrnlen => mbstrnlen_in(s: GuestPtr<u8>, max: usize) -> usize
}

twin! {
    /// `size_t _mbstrnlen_l(const char *str, size_t numberOfElements,
    /// _locale_t locale)` (D896)
    _mbstrnlen_l, _o__mbstrnlen_l => mbstrnlen_l_in(s: GuestPtr<u8>, max: usize, locale: LocalePtr) -> usize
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
    _create_locale, _o__create_locale => create_locale_in(category: i32, name: GuestPtr<u8>) -> LocalePtr
}

fn create_locale_in(st: errno::State, category: i32, name: GuestPtr<u8>) -> LocalePtr {
    if name.is_null() {
        return LocalePtr::null();
    }
    let Some(state) = crt::locale::create(category, crate::ptr::cstr(name), &SPELLINGS) else {
        return LocalePtr::null();
    };
    locale_object(st, state)
}

/// `_locale_t _get_current_locale(void)` (D1271, Learn
/// "_get_current_locale"): a new [`LocaleObject`] of the thread's locale,
/// freed with `_free_locale`.
#[unsafe(no_mangle)]
pub extern "C" fn _get_current_locale() -> LocalePtr {
    locale_object(errno::State::App, state())
}

/// A [`LocaleObject`] of `state`, allocated in CRT state `st`; NULL if it
/// cannot be.
fn locale_object(st: errno::State, state: State) -> LocalePtr {
    let Some(object) = Block::<_, LocaleObject>::zeroed(st, 1) else { return LocalePtr::null() };
    let ctype = state.get(2);
    object.ptr().write(LocaleObject {
        locinfo: field!(object.ptr(), LocaleObject.pctype).arg(),
        mbcinfo: 0,
        pctype: crate::string::pctype_of(ctype).arg(),
        mb_cur_max: ctype.mb_max(),
        lc_codepage: ctype.codepage(),
        state: state.0,
        _pad0: [0; nt_types::pick(1, 0)],
    });
    object.into_raw()
}

/// `_wcreate_locale` (D893, Learn "_create_locale, _wcreate_locale"): the
/// wide name as the narrow one `_create_locale` takes. Every name
/// `setlocale` accepts is ASCII, so a name with any other character is no
/// locale: NULL, as an unknown name is. The twin allocates in the OS state.
fn wcreate_locale_in(st: errno::State, category: i32, name: GuestPtr<u16>) -> LocalePtr {
    if name.is_null() {
        return LocalePtr::null();
    }
    let len = <u16 as crt_text::unit::Unit>::length(name);
    let Some(narrow) = Block::<_, u8>::zeroed(st, len + 1) else { return LocalePtr::null() };
    for i in 0..len {
        let unit = name.add(i).read();
        if unit >= 0x80 {
            return LocalePtr::null();
        }
        narrow.ptr().add(i).write(unit as u8);
    }
    create_locale_in(st, category, narrow.ptr())
}

twin! {
    /// `_locale_t _wcreate_locale(int category, const wchar_t *locale)`: see
    /// [`wcreate_locale_in`].
    _wcreate_locale, _o__wcreate_locale => wcreate_locale_in(category: i32, name: GuestPtr<u16>) -> LocalePtr
}

/// `void _free_locale(_locale_t locale)` (D892): frees a block
/// `_create_locale` made; NULL does nothing. Its twin is an alias: no CRT
/// state.
#[unsafe(no_mangle)]
pub extern "C" fn _free_locale(locale: LocalePtr) {
    crate::heap::release(locale.cast());
}

// ------------------------------------------------ restartable and bounded (D182)

twin! {
    /// `size_t mbrtowc(wchar_t *wchar, const char *mbchar, size_t count,
    /// mbstate_t *mbstate)`: the twin converts in the OS locale and reports
    /// in the OS state; the internal `mbstate_t` is the plain function's
    /// (r1 `locale-mbrtowc-split`, D890).
    mbrtowc, _o_mbrtowc => mbrtowc_in(out: GuestPtr<u16>, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize
}

twin! {
    /// `size_t mbsrtowcs(wchar_t *wcstr, const char **mbstr, size_t count,
    /// mbstate_t *mbstate)` (D764): `mbrtowc` character by character from
    /// `*mbstr`. At the terminator `*mbstr` becomes NULL; when `count` wide
    /// characters are stored first it points past the last one converted. A
    /// NULL `wcstr` only counts (and leaves `*mbstr`). `(size_t)-1` and
    /// `EILSEQ` for a sequence that does not convert. The twin was an alias;
    /// it converts in the OS locale and reports in the OS state now, over
    /// the one internal `mbstate_t` (inferred from r1's `mbrtowc`, D890).
    mbsrtowcs, _o_mbsrtowcs => mbsrtowcs_in(out: GuestPtr<u16>, src: GuestPtr<GuestPtr<u8>>, count: usize, ps: GuestPtr<MbState>) -> usize
}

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
    wcsrtombs, _o_wcsrtombs => wcsrtombs_in(out: GuestPtr<u8>, src: GuestPtr<GuestPtr<u16>>, count: usize, ps: GuestPtr<MbState>) -> usize
}

twin! {
    /// `size_t mbrlen(const char *str, size_t count, mbstate_t *mbstate)`:
    /// `mbrtowc(NULL, str, count, mbstate)` with its own internal state,
    /// which the twin shares (r1 `locale-mbrlen-split plain=-2 twin=1`,
    /// D890).
    mbrlen, _o_mbrlen => mbrlen_in(src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize
}

twin! {
    /// `size_t wcrtomb(char *mbchar, wchar_t wchar, mbstate_t *mbstate)`.
    /// D204 / run 42213276670: a lone surrogate is EILSEQ, without pending state.
    wcrtomb, _o_wcrtomb => wcrtomb_in(out: GuestPtr<u8>, wc: u16, ps: GuestPtr<MbState>) -> usize
}

twin! {
    /// `errno_t mbstowcs_s(size_t *ret, wchar_t *wcstr, size_t size, const char *mbstr, size_t count)`
    mbstowcs_s, _o_mbstowcs_s => mbstowcs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u16>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

twin! {
    /// `errno_t _mbstowcs_s_l(size_t *ret, wchar_t *wcstr, size_t size, const
    /// char *mbstr, size_t count, _locale_t locale)` (D895)
    _mbstowcs_s_l, _o__mbstowcs_s_l => mbstowcs_s_l_in(ret: GuestPtr<usize>, dst: GuestPtr<u16>, size: usize, src: GuestPtr<u8>, count: usize, locale: LocalePtr) -> i32
}

twin! {
    /// `errno_t wcstombs_s(size_t *ret, char *mbstr, size_t size, const wchar_t *wcstr, size_t count)`
    wcstombs_s, _o_wcstombs_s => wcstombs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u8>, size: usize, src: GuestPtr<u16>, count: usize) -> i32
}

twin! {
    /// `errno_t _wcstombs_s_l(size_t *ret, char *mbstr, size_t size, const
    /// wchar_t *wcstr, size_t count, _locale_t locale)` (D895)
    _wcstombs_s_l, _o__wcstombs_s_l => wcstombs_s_l_in(ret: GuestPtr<usize>, dst: GuestPtr<u8>, size: usize, src: GuestPtr<u16>, count: usize, locale: LocalePtr) -> i32
}

// ------------------------------------------------------------------ D894

twin! {
    /// `wint_t btowc(int c)` (D894): the wide character of the single byte
    /// `c` in the state's `LC_CTYPE` locale, or `WEOF` for `EOF` and for a
    /// byte that is not a whole character (a UTF-8 lead byte).
    btowc, _o_btowc => btowc_in(c: i32) -> u16
}

twin! {
    /// `int wctob(wint_t c)` (D894): the single byte of `c` in the state's
    /// `LC_CTYPE` locale, or `EOF` when it has none or needs more bytes.
    wctob, _o_wctob => wctob_in(c: u16) -> i32
}

twin! {
    /// `int mblen(const char *mbstr, size_t count)` (D894): the bytes of the
    /// character at `mbstr`, 0 for the terminator or a NULL string (no
    /// locale minwine has a state-dependent encoding), -1 when it is not a
    /// valid character within `count` bytes; as `mbtowc` with no output.
    mblen, _o_mblen => mblen_in(src: GuestPtr<u8>, max: usize) -> i32
}

twin! {
    /// `int _mblen_l(const char *mbstr, size_t count, _locale_t locale)`
    /// (D895)
    _mblen_l, _o__mblen_l => mblen_l_in(src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> i32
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
fn utf8_char(cs: errno::State, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> Result<(u32, usize), usize> {
    let mut st = load_pending(ps);
    let mut used = 0;
    loop {
        if used == n {
            store_pending(ps, st);
            return Err(usize::MAX - 1);
        }
        let b = src.add(used).read();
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
                return Err(usize::MAX);
            }
        }
    }
}

/// `mbrtoc16`'s and `mbrtoc32`'s arguments: a NULL `s` is "" with `n` 1 and
/// nothing stored.
fn mbrtoc_arguments<T>(out: GuestPtr<T>, src: GuestPtr<u8>, n: usize) -> (GuestPtr<T>, GuestPtr<u8>, usize) {
    if src.is_null() { (GuestPtr::null(), ptr::start_of(b"\0"), 1) } else { (out, src, n) }
}

/// `size_t mbrtoc16(char16_t *pc16, const char *s, size_t n, mbstate_t
/// *state)` (D894, Learn "mbrtoc16, mbrtoc32"): one UTF-8 character, in every
/// locale. A character above U+FFFF stores its high surrogate and returns
/// its bytes; the next call stores the low one and returns -3 without
/// reading. -2 for an incomplete sequence (kept in the state), -1 with
/// `EILSEQ` for an invalid one. A NULL `s` is "" with `n` 1. The twin
/// shares the internal state and sets the OS state's `errno` (D897, r3
/// `mbrtoc-c16-then-c32-twin second=-1:-:e0`: the application's untouched).
fn mbrtoc16_in(st: errno::State, out: GuestPtr<u16>, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize {
    let ps = state_at(ps, &MBRTOC16_STATE);
    let (out, src, n) = mbrtoc_arguments(out, src, n);
    if field!(ps, MbState.state).read() == LOW_PENDING {
        let low = field!(ps, MbState.wchar).read() as u16;
        store_pending(ps, Pending::default());
        if !out.is_null() {
            out.write(low);
        }
        return usize::MAX - 2;
    }
    let (ch, used) = match utf8_char(st, src, n, ps) {
        Ok(r) => r,
        Err(ret) => return ret,
    };
    let unit = if ch > 0xffff {
        let v = ch - 0x10000;
        field!(ps, MbState.wchar).write(0xdc00 + (v & 0x3ff));
        field!(ps, MbState.byte).write(0);
        field!(ps, MbState.state).write(LOW_PENDING);
        (0xd800 + (v >> 10)) as u16
    } else {
        ch as u16
    };
    if !out.is_null() {
        out.write(unit);
    }
    if ch == 0 { 0 } else { used }
}

twin! {
    /// `size_t mbrtoc16(char16_t *pc16, const char *s, size_t n, mbstate_t
    /// *state)`: see [`mbrtoc16_in`].
    mbrtoc16, _o_mbrtoc16 => mbrtoc16_in(out: GuestPtr<u16>, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize
}

/// `mbrtoc32` (D894): `mbrtoc16` storing the whole code point; the twin
/// shares the internal state, as `mbrtoc16`'s (D897).
fn mbrtoc32_in(st: errno::State, out: GuestPtr<u32>, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize {
    let ps = state_at(ps, &MBRTOC32_STATE);
    let (out, src, n) = mbrtoc_arguments(out, src, n);
    let (ch, used) = match utf8_char(st, src, n, ps) {
        Ok(r) => r,
        Err(ret) => return ret,
    };
    if !out.is_null() {
        out.write(ch);
    }
    if ch == 0 { 0 } else { used }
}

twin! {
    /// `size_t mbrtoc32(char32_t *pc32, const char *s, size_t n, mbstate_t
    /// *state)`: see [`mbrtoc32_in`].
    mbrtoc32, _o_mbrtoc32 => mbrtoc32_in(out: GuestPtr<u32>, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize
}

/// `c16rtomb`'s and `c32rtomb`'s internal `mbstate_t` objects (D1271), one
/// per function as `mbrtoc16`'s and `mbrtoc32`'s are.
static C16RTOMB_STATE: AtomicU64 = AtomicU64::new(0);
static C32RTOMB_STATE: AtomicU64 = AtomicU64::new(0);

/// `size_t c16rtomb(char *mbstr, char16_t c16, mbstate_t *mbstate)` (D1271,
/// Learn "c16rtomb, c32rtomb"): UTF-8 in every locale. A high surrogate is
/// kept in the state and stores nothing (0); the low one after it stores the
/// character. Any other surrogate, or anything else after a high one, is -1
/// with `EILSEQ`, the state reset: a NUL as well, against Learn (run
/// 52106714478). A NULL `mbstr` is a NUL to a buffer of the function's own.
#[unsafe(no_mangle)]
pub extern "C" fn c16rtomb(out: GuestPtr<u8>, c: u16, ps: GuestPtr<MbState>) -> usize {
    let ps = state_at(ps, &C16RTOMB_STATE);
    let c = if out.is_null() { 0 } else { c };
    let kept = field!(ps, MbState.wchar);
    let high = kept.read();
    let ch = match (high, c) {
        (0, 0xd800..=0xdbff) => {
            kept.write(c.into());
            return 0;
        }
        (0, _) => c.into(),
        (_, 0xdc00..=0xdfff) => 0x10000 + ((high & 0x3ff) << 10) + (u32::from(c) & 0x3ff),
        _ => u32::MAX,
    };
    utf8_out(out, ch, ps)
}

/// `size_t c32rtomb(char *mbstr, char32_t c32, mbstate_t *mbstate)` (D1271):
/// the UTF-8 of `c32`; see [`c16rtomb`].
#[unsafe(no_mangle)]
pub extern "C" fn c32rtomb(out: GuestPtr<u8>, c: u32, ps: GuestPtr<MbState>) -> usize {
    let ps = state_at(ps, &C32RTOMB_STATE);
    utf8_out(out, if out.is_null() { 0 } else { c }, ps)
}

/// `ch` in UTF-8 at `out` (nowhere for NULL) and its length, or -1 with
/// `EILSEQ` when it is no character; the state at `ps` reset.
fn utf8_out(out: GuestPtr<u8>, ch: u32, ps: GuestPtr<MbState>) -> usize {
    store_pending(ps, Pending::default());
    let Some(ch) = char::from_u32(ch) else {
        errno::set_in(errno::State::App, EILSEQ);
        return usize::MAX;
    };
    let mut buf = [0u8; 4];
    let text = ch.encode_utf8(&mut buf).as_bytes();
    if !out.is_null() {
        ptr::write_bytes(out, text);
    }
    text.len()
}

twin! {
    /// `errno_t mbsrtowcs_s(size_t *pReturnValue, wchar_t *wcstr, size_t
    /// sizeInWords, const char **mbstr, size_t count, mbstate_t *mbstate)`
    /// (D894, Learn "mbsrtowcs_s"): `mbsrtowcs` with `mbstowcs_s`'s checks.
    /// The count includes the terminator; a NULL destination ignores
    /// `count` and measures. With a destination, `*mbstr` becomes NULL at
    /// the terminator, else points past the last converted character.
    mbsrtowcs_s, _o_mbsrtowcs_s => mbsrtowcs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u16>, size: usize, src: GuestPtr<GuestPtr<u8>>, count: usize, ps: GuestPtr<MbState>) -> i32
}

twin! {
    /// `errno_t wcsrtombs_s(size_t *pReturnValue, char *mbstr, size_t
    /// sizeInBytes, const wchar_t **wcstr, size_t count, mbstate_t
    /// *mbstate)` (D894, Learn "wcsrtombs_s"): `wcsrtombs` with
    /// `wcstombs_s`'s checks, `count` in bytes; `*wcstr` as `mbsrtowcs_s`
    /// sets `*mbstr`.
    wcsrtombs_s, _o_wcsrtombs_s => wcsrtombs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u8>, size: usize, src: GuestPtr<GuestPtr<u16>>, count: usize, ps: GuestPtr<MbState>) -> i32
}

twin! {
    /// `errno_t wcrtomb_s(size_t *pReturnValue, char *mbchar, size_t
    /// sizeOfmbchar, wchar_t wchar, mbstate_t *mbstate)` (D894, Learn
    /// "wcrtomb_s"): `wcrtomb` into a sized buffer. A character the locale
    /// cannot spell: -1 and `EILSEQ`. Inferred: a NULL `mbchar` converts
    /// L'\0' to an internal buffer (1); a size of 0, or one too small,
    /// `EINVAL` with the handler, as `wctomb_s`.
    wcrtomb_s, _o_wcrtomb_s => wcrtomb_s_in(ret: GuestPtr<usize>, out: GuestPtr<u8>, size: usize, wc: u16, ps: GuestPtr<MbState>) -> i32
}

twin! {
    /// `errno_t wctomb_s(int *pRetValue, char *mbchar, size_t sizeInBytes,
    /// wchar_t wchar)` (D894, Learn "wctomb_s"'s error table): a NULL
    /// `mbchar` with a size, a size above `INT_MAX` or one too small is
    /// `EINVAL` with the handler, `*pRetValue` untouched; a NULL `mbchar`
    /// with size 0 stores 0; a character the locale cannot spell stores -1
    /// and returns `EILSEQ`.
    wctomb_s, _o_wctomb_s => wctomb_s_in(ret: GuestPtr<i32>, out: GuestPtr<u8>, size: usize, wc: u16) -> i32
}

twin! {
    /// `errno_t _wctomb_s_l(int *ret, char *mbchar, size_t size, wchar_t
    /// wchar, _locale_t locale)` (D895)
    _wctomb_s_l, _o__wctomb_s_l => wctomb_s_l_in(ret: GuestPtr<i32>, out: GuestPtr<u8>, size: usize, wc: u16, locale: LocalePtr) -> i32
}

twin! {
    /// `wchar_t *_wsetlocale(int category, const wchar_t *locale)` (D894):
    /// `setlocale` in the calling state's locale (D889) with the name and
    /// the result in UTF-16; the result in the state's own buffer of the
    /// thread. A name with a unit above 0x7F, or longer than 255 units,
    /// names no locale minwine has: NULL (inferred).
    _wsetlocale, _o__wsetlocale => wsetlocale_in(category: i32, name: GuestPtr<u16>) -> GuestPtr<u16>
}

fn wsetlocale_in(st: errno::State, category: i32, name: GuestPtr<u16>) -> GuestPtr<u16> {
    crt_text::locale::wsetlocale(category, name, st.wlocale(), |name| setlocale_in(st, category, name))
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
