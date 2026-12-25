//! What an image's startup code asks of the CRT before `main` (D104):
//! argv, the environment copies, the initializer tables, the app type and
//! the default modes, and the onexit tables `exit` runs.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use guest_common::ptr::PTR_BYTES;
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;

use crt::abi::OnexitTable;
use crt::argv;
// argv and the environment, which this DLL shares with msvcrt.dll (D1329).
pub(crate) use crt_text::environ::*;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ENOMEM, ERANGE};
use crate::heap;
use crate::imports::{
    FreeEnvironmentStringsW, GetCommandLineA, GetCommandLineW, GetEnvironmentStringsW, WideCharToMultiByte,
};
use crate::invalid;
use crate::lowio::{O_BINARY, O_TEXT};

const CP_ACP: u32 = 0;

static APP_TYPE: AtomicI32 = AtomicI32::new(0);
/// `_fmode` of each CRT state ([`errno::State::index`]). The OS state's is
/// its own and starts `_O_TEXT` (D888, r1 `fmode-os-initial`,
/// `fmode-p-fmode-twin-vs-plain`).
static FMODE: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(O_TEXT)];
static COMMODE: AtomicI32 = AtomicI32::new(0);
static USER_MATHERR: AtomicU64 = AtomicU64::new(0);

static ARGC: AtomicI32 = AtomicI32::new(0);
static ARGV: AtomicPointer = AtomicPointer::new(0);
static WARGV: AtomicPointer = AtomicPointer::new(0);
static ENVIRON: AtomicPointer = AtomicPointer::new(0);
static WENVIRON: AtomicPointer = AtomicPointer::new(0);

/// The application's `_fmode` default for new descriptors and streams.
pub fn fmode() -> i32 {
    fmode_in(errno::State::App)
}

/// `st`'s `_fmode` default for new descriptors and streams (D888).
pub fn fmode_in(st: errno::State) -> i32 {
    FMODE[st.index()].load(Ordering::Relaxed)
}

fn addr<T>(v: &T) -> u64 {
    v as *const T as u64
}

/// `void _set_app_type(_crt_app_type type)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_app_type(kind: i32) {
    APP_TYPE.store(kind, Ordering::Relaxed);
}

/// `_crt_app_type _query_app_type(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _query_app_type() -> i32 {
    APP_TYPE.load(Ordering::Relaxed)
}

fn p_fmode_in(st: errno::State) -> u64 {
    addr(&FMODE[st.index()])
}

twin! {
    /// `int *__p__fmode(void)`: the state's own `_fmode` (D888).
    __p__fmode, _o___p__fmode => p_fmode_in() -> u64
}

/// `int *__p__commode(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p__commode() -> u64 {
    addr(&COMMODE)
}

fn set_fmode_in(st: errno::State, mode: i32) -> i32 {
    if mode != O_TEXT && mode != O_BINARY && mode != 0x10000 {
        return invalid::fail_in(st, EINVAL);
    }
    FMODE[st.index()].store(mode, Ordering::Relaxed);
    0
}

twin! {
    /// `errno_t _set_fmode(int mode)`: the state's own `_fmode`; neither
    /// reaches the other (D888, r1 `fmode-os-after-app-binary`,
    /// `fmode-app-after-os-binary`).
    _set_fmode, _o__set_fmode => set_fmode_in(mode: i32) -> i32
}

fn get_fmode_in(st: errno::State, mode: u64) -> i32 {
    if mode == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_u32(mode, fmode_in(st) as u32);
    0
}

twin! {
    /// `errno_t _get_fmode(int *mode)`: the state's own `_fmode` (D888).
    _get_fmode, _o__get_fmode => get_fmode_in(mode: Ptr) -> i32
}

/// `void __setusermatherr(_UserMathErrorFunctionPointer f)`
#[unsafe(no_mangle)]
pub extern "C" fn __setusermatherr(f: Ptr) {
    let f = nt_types::wide(f);
    USER_MATHERR.store(f, Ordering::Relaxed);
}

pub(crate) fn user_matherr() -> u64 {
    USER_MATHERR.load(Ordering::Relaxed)
}

// ------------------------------------------------------------------ argv

/// `_crt_argv_unexpanded_arguments`, `_crt_argv_expanded_arguments`.
const ARGV_UNEXPANDED: i32 = 1;
const ARGV_EXPANDED: i32 = 2;

/// The one argument table of both CRT states (D888), built with the
/// errors of `st` (D154).
fn configure_argv(st: errno::State, mode: i32, wide: bool) -> i32 {
    match mode {
        0 => return 0,
        ARGV_UNEXPANDED => {}
        ARGV_EXPANDED => {}
        _ => return invalid::fail_in(st, EINVAL),
    }
    let (line, unit, slot) = if wide { (GetCommandLineW(), 2, &WARGV) } else { (GetCommandLineA(), 1, &ARGV) };
    let built = build_argv(st, line, unit);
    let built = if mode == ARGV_EXPANDED { built.and_then(|(argc, t)| expand(st, argc, t, unit)) } else { built };
    match built {
        Some((argc, table)) => {
            ARGC.store(argc as i32, Ordering::Relaxed);
            let old = slot.swap(table, Ordering::AcqRel);
            heap::release(old);
            0
        }
        None => {
            errno::set_in(st, ENOMEM);
            ENOMEM
        }
    }
}

fn configure_narrow_argv_in(st: errno::State, mode: i32) -> i32 {
    configure_argv(st, mode, false)
}

twin! {
    /// `errno_t _configure_narrow_argv(_crt_argv_mode mode)`: the one shared
    /// table (r1 `process-o-configure-narrow-argv 0`,
    /// `process-app-argv-after-twin other`, D888); the twin's expansion
    /// widens with the file code page of the OS locale and reports in the OS
    /// state (D890).
    _configure_narrow_argv, _o__configure_narrow_argv => configure_narrow_argv_in(mode: i32) -> i32
}

fn configure_wide_argv_in(st: errno::State, mode: i32) -> i32 {
    configure_argv(st, mode, true)
}

twin! {
    /// `errno_t _configure_wide_argv(_crt_argv_mode mode)`: the shared
    /// `__wargv` (D888).
    _configure_wide_argv, _o__configure_wide_argv => configure_wide_argv_in(mode: i32) -> i32
}

/// `int *__p___argc(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p___argc() -> u64 {
    addr(&ARGC)
}

/// `char ***__p___argv(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p___argv() -> u64 {
    ARGV.addr()
}

/// `wchar_t ***__p___wargv(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p___wargv() -> u64 {
    WARGV.addr()
}

/// `_acmdln`: the narrow command line, kernelbase's `GetCommandLineA`
/// buffer, set at the first `__p__acmdln` (UCRT sets it at startup; the
/// value is the same, and a program's own store into it is kept).
static ACMDLN: AtomicPointer = AtomicPointer::new(0);

/// `char **__p__acmdln(void)` (D435)
#[unsafe(no_mangle)]
pub extern "C" fn __p__acmdln() -> u64 {
    if ACMDLN.load(Ordering::Acquire) == 0 {
        let _ = ACMDLN.compare_exchange(0, GetCommandLineA(), Ordering::AcqRel, Ordering::Acquire);
    }
    ACMDLN.addr()
}

/// `_wcmdln`: the wide command line, `GetCommandLineW`'s buffer, set at the
/// first `__p__wcmdln` as `_acmdln` (D894).
static WCMDLN: AtomicPointer = AtomicPointer::new(0);

/// `wchar_t **__p__wcmdln(void)` (D894): `_wcmdln`'s address. Its twin is
/// an alias: the OS state shares the startup data (D888).
#[unsafe(no_mangle)]
pub extern "C" fn __p__wcmdln() -> u64 {
    if WCMDLN.load(Ordering::Acquire) == 0 {
        let _ = WCMDLN.compare_exchange(0, GetCommandLineW(), Ordering::AcqRel, Ordering::Acquire);
    }
    WCMDLN.addr()
}

/// `_pgmptr` and `_wpgmptr` (D894): the executable's full path,
/// `GetModuleFileNameW(NULL)`'s, and its ANSI form; built at the first use.
/// Inferred: Windows' UCRT sets one of them while it configures argv, and a
/// program with the other entry point may see NULL; ours are both set.
static PGMPTR: AtomicPointer = AtomicPointer::new(0);
static WPGMPTR: AtomicPointer = AtomicPointer::new(0);

fn wpgmptr() -> u64 {
    let have = WPGMPTR.load(Ordering::Acquire);
    if have != 0 {
        return have;
    }
    let path = module_path(errno::State::App);
    if path == 0 { 0 } else { publish_path(errno::State::App, &WPGMPTR, path) }
}

fn pgmptr() -> u64 {
    let have = PGMPTR.load(Ordering::Acquire);
    if have != 0 {
        return have;
    }
    let wide = wpgmptr();
    if wide == 0 {
        return 0;
    }
    let size = WideCharToMultiByte(CP_ACP, 0, wide, -1, 0, 0, 0, 0);
    let copy = if size > 0 { heap::alloc_in(errno::State::App, size as u64, true) } else { 0 };
    if copy == 0 {
        return 0;
    }
    WideCharToMultiByte(CP_ACP, 0, wide, -1, copy, size, 0, 0);
    publish_path(errno::State::App, &PGMPTR, copy)
}

/// `char **__p__pgmptr(void)` (D894): `_pgmptr`'s address. Its twin is an
/// alias (shared startup data, D888).
#[unsafe(no_mangle)]
pub extern "C" fn __p__pgmptr() -> u64 {
    pgmptr();
    PGMPTR.addr()
}

/// `wchar_t **__p__wpgmptr(void)` (D894): `_wpgmptr`'s address.
#[unsafe(no_mangle)]
pub extern "C" fn __p__wpgmptr() -> u64 {
    wpgmptr();
    WPGMPTR.addr()
}

fn get_pgmptr_in(st: errno::State, out: u64) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    pgmptr();
    ptr::write_ptr(out, PGMPTR.load(Ordering::Acquire));
    0
}

twin! {
    /// `errno_t _get_pgmptr(char **pValue)` (D894, Learn "_get_pgmptr"): a
    /// NULL `pValue` is an invalid parameter, `EINVAL`.
    _get_pgmptr, _o__get_pgmptr => get_pgmptr_in(out: Ptr) -> i32
}

fn get_wpgmptr_in(st: errno::State, out: u64) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    wpgmptr();
    ptr::write_ptr(out, WPGMPTR.load(Ordering::Acquire));
    0
}

twin! {
    /// `errno_t _get_wpgmptr(wchar_t **pValue)` (D894): as `_get_pgmptr`.
    _get_wpgmptr, _o__get_wpgmptr => get_wpgmptr_in(out: Ptr) -> i32
}

/// `char *_get_narrow_winmain_command_line(void)` (D790): `_acmdln` past
/// the program name and the blanks after it, WinMain's `lpCmdLine`
/// (`crt::argv::winmain_start`).
#[unsafe(no_mangle)]
pub extern "C" fn _get_narrow_winmain_command_line() -> u64 {
    let line = ptr::read_ptr(__p__acmdln());
    if line == 0 {
        return 0;
    }
    let units = GuestPtr::<u8>::new(line);
    line + argv::winmain_start(|i| u32::from(units.add(i).read())) as u64
}

/// `wchar_t *_get_wide_winmain_command_line(void)` (D790): the wide
/// command line past the program name and the blanks after it.
#[unsafe(no_mangle)]
pub extern "C" fn _get_wide_winmain_command_line() -> u64 {
    let line = GetCommandLineW();
    if line == 0 {
        return 0;
    }
    let units = GuestPtr::<u16>::new(line);
    line + 2 * argv::winmain_start(|i| u32::from(units.add(i).read())) as u64
}

// ----------------------------------------------------------- environment

fn initialize_environment(wide: bool) -> i32 {
    let slot = if wide { &WENVIRON } else { &ENVIRON };
    if slot.load(Ordering::Acquire) != 0 {
        return 0;
    }
    match build_environment(errno::State::App, wide) {
        Some(t) => {
            if slot.compare_exchange(0, t, Ordering::AcqRel, Ordering::Acquire).is_err() {
                // Another thread got there first; keep its copy.
                let mut k = 0;
                while table_slot(t, k).read() != 0 {
                    heap::release(table_slot(t, k).read());
                    k += 1;
                }
                heap::release(t);
            }
            0
        }
        None => -1,
    }
}

/// `st`'s narrow (`wide == false`) or wide environment table slot: the
/// application's, or the OS state's own (D888, r1 `env-environ-twin-vs-plain`).
pub(crate) fn env_slot(st: errno::State, wide: bool) -> &'static AtomicPointer {
    match (st, wide) {
        (errno::State::App, false) => &ENVIRON,
        (errno::State::App, true) => &WENVIRON,
        (errno::State::Os, false) => &OS_ENVIRON,
        (errno::State::Os, true) => &OS_WENVIRON,
    }
}

/// Make `st`'s table of the width if it is not there yet: 0, or -1.
pub(crate) fn initialize_environment_in(st: errno::State, wide: bool) -> i32 {
    match st {
        errno::State::App => initialize_environment(wide),
        errno::State::Os => {
            // The narrow table exists from startup (D676), so a wide change
            // reaches it too.
            if wide && table_of(st, false) == 0 {
                -1
            } else if table_of(st, wide) != 0 {
                0
            } else {
                -1
            }
        }
    }
}

fn initialize_narrow_in(st: errno::State) -> i32 {
    initialize_environment_in(st, false)
}

fn initialize_wide_in(st: errno::State) -> i32 {
    initialize_environment_in(st, true)
}

twin! {
    /// `int _initialize_narrow_environment(void)`: the twin makes the OS
    /// state's own table, from the environment at startup (D676, D888; r1
    /// `env-o-initialize-narrow 0`).
    _initialize_narrow_environment, _o__initialize_narrow_environment => initialize_narrow_in() -> i32
}

twin! {
    /// `int _initialize_wide_environment(void)`: the twin makes the OS
    /// state's own wide table, from the process environment (D676 item 3).
    _initialize_wide_environment, _o__initialize_wide_environment => initialize_wide_in() -> i32
}

/// The initial table, one for both states (D888, r1
/// `env-initial-table-twin-vs-plain same`).
fn initial_narrow_in(_st: errno::State) -> u64 {
    initialize_environment(false);
    ENVIRON.load(Ordering::Acquire)
}

/// As [`initial_narrow_in`], wide: one for both states (inferred from the
/// narrow one; r1 compared only that).
fn initial_wide_in(_st: errno::State) -> u64 {
    initialize_environment(true);
    WENVIRON.load(Ordering::Acquire)
}

twin! {
    /// `char **_get_initial_narrow_environment(void)`
    _get_initial_narrow_environment, _o__get_initial_narrow_environment => initial_narrow_in() -> u64
}

twin! {
    /// `wchar_t **_get_initial_wide_environment(void)`
    _get_initial_wide_environment, _o__get_initial_wide_environment => initial_wide_in() -> u64
}

/// `st`'s `_environ`. The OS state's table exists from startup (D676: a
/// copy of the environment then), so its pointer is never NULL; the
/// application's is made by the program's CRT startup.
fn p_environ_in(st: errno::State) -> u64 {
    if st == errno::State::Os {
        table_of(st, false);
    }
    addr(env_slot(st, false))
}

/// `st`'s `_wenviron`: NULL until the table is first used (D676 item 3).
fn p_wenviron_in(st: errno::State) -> u64 {
    addr(env_slot(st, true))
}

twin! {
    /// `char ***__p__environ(void)`: the twin's is the OS state's own
    /// (D888, r1 `env-environ-twin-vs-plain other`, `process-p-environ`).
    __p__environ, _o___p__environ => p_environ_in() -> u64
}

twin! {
    /// `wchar_t ***__p__wenviron(void)`: the twin's is the OS state's own
    /// (D888, r1 `process-p-wenviron other`).
    __p__wenviron, _o___p__wenviron => p_wenviron_in() -> u64
}

// ------------------------------------------- the OS state's environment

/// The OS global state's own environment (D154, D676 item 3): a copy of
/// the OS block taken at process attach, its narrow table built from that
/// copy on first use, and its wide table built from the process
/// environment on first use. The `_o_` process twins read `PATH` and
/// `SystemRoot` there; the OS-mode environment twins read and change them
/// (D888): `_o__putenv` reaches them and the process environment, never the
/// application's tables (r1 `env-after-os-putenv`).
static OS_SNAPSHOT: AtomicU64 = AtomicU64::new(0);
static OS_ENVIRON: AtomicPointer = AtomicPointer::new(0);
static OS_WENVIRON: AtomicPointer = AtomicPointer::new(0);

/// Called from `DLL_PROCESS_ATTACH`, after the heap: copy the OS block for
/// the OS state's narrow table (its strings as they are at startup).
pub fn init() {
    let block = GetEnvironmentStringsW();
    if block == 0 {
        return;
    }
    let mut units = 0u64;
    loop {
        let n = ptr::wcslen(block + 2 * units) as u64;
        units += n + 1;
        if n == 0 {
            break;
        }
    }
    let copy = heap::alloc(2 * units.max(2), true);
    if copy != 0 {
        ptr::copy(copy, block, 2 * units);
        OS_SNAPSHOT.store(copy, Ordering::Release);
    }
    FreeEnvironmentStringsW(block);
}

/// The narrow (`wide == false`) or wide environment table of `state`
/// (D676 items 2 and 3), made on first use; 0 if it cannot be made.
pub fn table_of(state: errno::State, wide: bool) -> u64 {
    match (state, wide) {
        (errno::State::App, _) => {
            initialize_environment(wide);
            if wide { WENVIRON.load(Ordering::Acquire) } else { ENVIRON.load(Ordering::Acquire) }
        }
        (errno::State::Os, false) => {
            let t = OS_ENVIRON.load(Ordering::Acquire);
            if t != 0 {
                return t;
            }
            let snapshot = OS_SNAPSHOT.load(Ordering::Acquire);
            let built = if snapshot != 0 {
                build_environment_from(state, snapshot, false)
            } else {
                build_environment(state, false)
            };
            publish(state, &OS_ENVIRON, built)
        }
        (errno::State::Os, true) => {
            let t = OS_WENVIRON.load(Ordering::Acquire);
            if t != 0 {
                return t;
            }
            publish(state, &OS_WENVIRON, build_environment(state, true))
        }
    }
}

twin! {
    /// `char *getenv(const char *name)`: the twin reads the OS state's
    /// narrow table, a copy of the environment at startup (D676, D888).
    getenv, _o_getenv => getenv_in(name: Ptr) -> u64
}

twin! {
    /// `wchar_t *_wgetenv(const wchar_t *name)`: the twin reads the OS
    /// state's wide table, made from the process environment on first use
    /// (D676 item 3, r3 `osenv-getenv-*`).
    _wgetenv, _o__wgetenv => wgetenv_in(name: Ptr) -> u64
}

twin! {
    /// `errno_t getenv_s(size_t *required, char *buffer, size_t size, const
    /// char *name)`: the twin reads the OS state's table (D888).
    getenv_s, _o_getenv_s => getenv_s_in(required: Ptr, buffer: Ptr, size: Ptr, name: Ptr) -> i32
}

twin! {
    /// `errno_t _wgetenv_s(size_t *required, wchar_t *buffer, size_t size,
    /// const wchar_t *name)` (M10, D780): `getenv_s` in UTF-16 units;
    /// `required` and `size` count wide characters (Learn). The twin reads
    /// the OS state's table (D888).
    _wgetenv_s, _o__wgetenv_s => wgetenv_s_in(required: Ptr, buffer: Ptr, size: Ptr, name: Ptr) -> i32
}

/// `_dupenv_s` and `_wdupenv_s` (M10, D780): the value copied into a
/// `malloc` block the caller frees, and its length in elements with the
/// terminator (inferred: Learn says "size"); not found is NULL, 0 and
/// success; NULL `buffer` or `varname` is the invalid parameter (Learn).
/// On EINVAL a given `buffer` and `numberOfElements` are NULL and 0
/// (inferred).
/// In `st` (D154): its table, its `errno` and handler, and its `malloc`
/// (the OS new mode and handler, D888).
fn dupenv(st: errno::State, buffer: u64, count: u64, name: u64, wide: bool) -> i32 {
    let put = |p: u64, n: u64| {
        if buffer != 0 {
            ptr::write_ptr(buffer, p);
        }
        if count != 0 {
            ptr::write_ptr(count, n);
        }
    };
    put(0, 0);
    if buffer == 0 || name == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let v = getenv_impl(st, name, wide);
    if v == 0 {
        return 0;
    }
    let unit = if wide { 2 } else { 1 };
    let n = if wide { ptr::wcslen(v) } else { ptr::strlen(v) } as u64 + 1;
    let p = heap::alloc_in(st, n * unit, false);
    if p == 0 {
        errno::set_in(st, ENOMEM);
        return ENOMEM;
    }
    ptr::copy(p, v, n * unit);
    put(p, n);
    0
}

fn dupenv_s_in(st: errno::State, buffer: u64, count: u64, name: u64) -> i32 {
    dupenv(st, buffer, count, name, false)
}

fn wdupenv_s_in(st: errno::State, buffer: u64, count: u64, name: u64) -> i32 {
    dupenv(st, buffer, count, name, true)
}

twin! {
    /// `errno_t _dupenv_s(char **buffer, size_t *numberOfElements, const
    /// char *varname)`: the twin reads the OS state's table (D888).
    _dupenv_s, _o__dupenv_s => dupenv_s_in(buffer: Ptr, count: Ptr, name: Ptr) -> i32
}

twin! {
    /// `errno_t _wdupenv_s(wchar_t **buffer, size_t *numberOfElements, const
    /// wchar_t *varname)`: the twin reads the OS state's table (D888).
    _wdupenv_s, _o__wdupenv_s => wdupenv_s_in(buffer: Ptr, count: Ptr, name: Ptr) -> i32
}

// ------------------------------------------------------------ initializers

/// `void _initterm(_PVFV *first, _PVFV *last)`
#[unsafe(no_mangle)]
pub extern "C" fn _initterm(first: Ptr, last: Ptr) {
    let first = nt_types::wide(first);
    let last = nt_types::wide(last);
    let mut p = first;
    while p < last {
        let f = ptr::read_ptr(p);
        if f != 0 {
            ptr::cdecl::call0(f);
        }
        p += PTR_BYTES;
    }
}

/// `int _initterm_e(_PIFV *first, _PIFV *last)`: stops at the first
/// non-zero result and returns it.
#[unsafe(no_mangle)]
pub extern "C" fn _initterm_e(first: Ptr, last: Ptr) -> i32 {
    let first = nt_types::wide(first);
    let last = nt_types::wide(last);
    let mut p = first;
    while p < last {
        let f = ptr::read_ptr(p);
        if f != 0 {
            let r = ptr::cdecl::call0(f) as i32;
            if r != 0 {
                return r;
            }
        }
        p += PTR_BYTES;
    }
    0
}

// --------------------------------------------------------- onexit tables

/// ucrtbase's own `_onexit_table_t`s ([`OnexitTable`]: first, last, end),
/// in atomic words.
pub static EXE_ATEXIT: [AtomicU64; ONEXIT_WORDS] = [const { AtomicU64::new(0) }; ONEXIT_WORDS];
pub static EXE_QUICK_EXIT: [AtomicU64; ONEXIT_WORDS] = [const { AtomicU64::new(0) }; ONEXIT_WORDS];
pub static TLS_EXIT_CALLBACK: AtomicU64 = AtomicU64::new(0);
const ONEXIT_WORDS: usize = size_of::<OnexitTable>().div_ceil(8);
const _: () = assert!(size_of::<[AtomicU64; ONEXIT_WORDS]>() >= size_of::<OnexitTable>());
const _: () = assert!(align_of::<AtomicU64>() >= align_of::<OnexitTable>());

pub fn table_addr(t: &[AtomicU64; ONEXIT_WORDS]) -> u64 {
    t.as_ptr() as u64
}

/// `int _initialize_onexit_table(_onexit_table_t *table)`
#[unsafe(no_mangle)]
pub extern "C" fn _initialize_onexit_table(table: Ptr) -> i32 {
    let table = nt_types::wide(table);
    if table == 0 {
        return -1;
    }
    let t = GuestPtr::<OnexitTable>::new(table);
    if field!(t, OnexitTable.first).read() == field!(t, OnexitTable.end).read() {
        field!(t, OnexitTable.first).write(0);
        field!(t, OnexitTable.last).write(0);
        field!(t, OnexitTable.end).write(0);
    }
    0
}

/// `int _register_onexit_function(_onexit_table_t *table, _onexit_t f)`
#[unsafe(no_mangle)]
pub extern "C" fn _register_onexit_function(table: Ptr, f: Ptr) -> i32 {
    let table = nt_types::wide(table);
    let f = nt_types::wide(f);
    register_onexit_in(errno::State::App, table, f)
}

/// `_register_onexit_function`'s OS-mode twin (D154, D886): the table's
/// growth reports `ENOMEM` in the OS `errno`.
#[unsafe(no_mangle)]
pub extern "C" fn _o__register_onexit_function(table: Ptr, f: Ptr) -> i32 {
    let table = nt_types::wide(table);
    let f = nt_types::wide(f);
    register_onexit_in(errno::State::Os, table, f)
}

/// Append `f` to `table`, growing it with the `ENOMEM` of a failure in
/// `state` (D154). A NULL table is -1 and sets no `errno`.
fn register_onexit_in(state: errno::State, table: u64, f: u64) -> i32 {
    if table == 0 {
        return -1;
    }
    crate::exit::lock();
    let t = GuestPtr::<OnexitTable>::new(table);
    let first = nt_types::wide(field!(t, OnexitTable.first).read());
    let mut last = nt_types::wide(field!(t, OnexitTable.last).read());
    let end = nt_types::wide(field!(t, OnexitTable.end).read());
    if last == end {
        let count = (last - first) / PTR_BYTES;
        let grown = (count * 2).max(32);
        let block = if first == 0 {
            heap::alloc_in(state, PTR_BYTES * grown, false)
        } else {
            heap::realloc_in(state, first, PTR_BYTES * grown)
        };
        if block == 0 {
            crate::exit::unlock();
            return -1;
        }
        last = block + PTR_BYTES * count;
        field!(t, OnexitTable.first).write(nt_types::narrow(block));
        field!(t, OnexitTable.end).write(nt_types::narrow(block + PTR_BYTES * grown));
    }
    ptr::write_ptr(last, f);
    field!(t, OnexitTable.last).write(nt_types::narrow(last + PTR_BYTES));
    crate::exit::unlock();
    0
}

/// `int _execute_onexit_table(_onexit_table_t *table)`: last registered
/// first. Functions registered while it runs run too.
#[unsafe(no_mangle)]
pub extern "C" fn _execute_onexit_table(table: Ptr) -> i32 {
    let table = nt_types::wide(table);
    if table == 0 {
        return -1;
    }
    let t = GuestPtr::<OnexitTable>::new(table);
    loop {
        crate::exit::lock();
        let first = nt_types::wide(field!(t, OnexitTable.first).read());
        let last = nt_types::wide(field!(t, OnexitTable.last).read());
        if last <= first {
            field!(t, OnexitTable.first).write(0);
            field!(t, OnexitTable.last).write(0);
            field!(t, OnexitTable.end).write(0);
            crate::exit::unlock();
            heap::release(first);
            return 0;
        }
        // The entry before `last`.
        let slot = last - PTR_BYTES;
        let f = ptr::read_ptr(slot);
        field!(t, OnexitTable.last).write(nt_types::narrow(slot));
        crate::exit::unlock();
        if f != 0 {
            ptr::cdecl::call0(f);
        }
    }
}

fn crt_atexit_in(st: errno::State, f: u64) -> i32 {
    register_onexit_in(st, table_addr(&EXE_ATEXIT), f)
}

twin! {
    /// `int _crt_atexit(_PVFV f)`: the one table `exit` runs for both CRT
    /// states (D888); the twin's growth reports in the OS `errno` (D886).
    _crt_atexit, _o__crt_atexit => crt_atexit_in(f: Ptr) -> i32
}

/// `int _crt_at_quick_exit(_PVFV f)`
#[unsafe(no_mangle)]
pub extern "C" fn _crt_at_quick_exit(f: Ptr) -> i32 {
    let f = nt_types::wide(f);
    register_onexit_in(errno::State::App, table_addr(&EXE_QUICK_EXIT), f)
}

/// `void _register_thread_local_exe_atexit_callback(_tls_callback_type cb)`:
/// the exe's TLS destructor callback, called as `cb(0, DLL_PROCESS_DETACH,
/// 0)` when `exit` starts.
#[unsafe(no_mangle)]
pub extern "C" fn _register_thread_local_exe_atexit_callback(cb: Ptr) {
    let cb = nt_types::wide(cb);
    TLS_EXIT_CALLBACK.store(cb, Ordering::Release);
}

twin! {
    /// `int _putenv(const char *envstring)`: the twin changes the OS
    /// state's tables and the process environment (D888).
    _putenv, _o__putenv => putenv_in(text: Ptr) -> i32
}

twin! {
    /// `int _wputenv(const wchar_t *envstring)`: the twin changes the OS
    /// state's tables and the process environment (D888).
    _wputenv, _o__wputenv => wputenv_in(text: Ptr) -> i32
}

twin! {
    /// `errno_t _putenv_s(const char *varname, const char *value_string)`:
    /// the twin changes the OS state's tables and the process environment
    /// (D888).
    _putenv_s, _o__putenv_s => putenv_s_in(name: Ptr, value: Ptr) -> i32
}

twin! {
    /// `errno_t _wputenv_s(const wchar_t *varname, const wchar_t
    /// *value_string)`: the twin changes the OS state's tables and the
    /// process environment (D888).
    _wputenv_s, _o__wputenv_s => wputenv_s_in(name: Ptr, value: Ptr) -> i32
}

// ------------------------------------------------------------- _searchenv

/// The longest path `_searchenv` composes, in UTF-16 units.
const SEARCH_MAX: usize = 1024;

/// What a search for a file found.
enum Search {
    /// The path, its length without the terminator in the buffer.
    Found(usize),
    /// Not in the current directory, and the variable is not defined.
    NoVariable,
    NotFound,
}

const INVALID_ATTRIBUTES: u32 = u32::MAX;

/// Look for the wide name `file` (D893, Learn "_searchenv_s"): first in
/// the current directory (its full path), then in each `;`-separated
/// directory of the wide list `dirs` (that directory, a `\` when it has no
/// separator at its end, and the name). `dirs` is 0 when the variable is
/// not defined.
fn search_wide(file: u64, dirs: u64, out: &mut [u16; SEARCH_MAX]) -> Search {
    let at = ptr::addr_of(out);
    let n = crate::imports::GetFullPathNameW(file, SEARCH_MAX as u32, at, 0) as usize;
    if n > 0 && n < SEARCH_MAX && crate::imports::GetFileAttributesW(at) != INVALID_ATTRIBUTES {
        return Search::Found(n);
    }
    if dirs == 0 {
        return Search::NoVariable;
    }
    let flen = ptr::wcslen(file);
    let list = GuestPtr::<u16>::new(dirs);
    let mut i = 0usize;
    loop {
        let start = i;
        while !matches!(list.add(i).read(), 0 | 0x3b) {
            i += 1;
        }
        let end = i;
        if end > start {
            let last = list.add(end - 1).read();
            let sep = usize::from(last != u16::from(b'\\') && last != u16::from(b'/'));
            let len = end - start + sep + flen;
            if len < SEARCH_MAX {
                for k in start..end {
                    out[k - start] = list.add(k).read();
                }
                if sep == 1 {
                    out[end - start] = u16::from(b'\\');
                }
                for k in 0..flen {
                    out[end - start + sep + k] = GuestPtr::<u16>::new(file).add(k).read();
                }
                out[len] = 0;
                if crate::imports::GetFileAttributesW(at) != INVALID_ATTRIBUTES {
                    return Search::Found(len);
                }
            }
        }
        if list.add(i).read() == 0 {
            return Search::NotFound;
        }
        i += 1;
    }
}

/// `_searchenv_s` and `_wsearchenv_s` in `st` (D893, Learn "_searchenv_s,
/// _wsearchenv_s"). A NULL `pathname` or `filename`, or a size of 0, is an
/// invalid parameter (`EINVAL`, the buffer unchanged). An empty `filename`
/// is `errno::ENOENT`. The variable is read from `st`'s own environment table
/// (D888), so the twin sees the OS state's; a variable that is not defined
/// leaves `pathname` unchanged and returns 0 (Learn). A file found nowhere
/// leaves an empty string and returns `errno::ENOENT` (inferred: Learn says only
/// the empty string). A path too long for `pathname` leaves an empty
/// string and is `ERANGE` through the handler (inferred, as `_wmakepath_s`).
/// Narrow names convert with the file code page of `st`'s locale (D890).
fn searchenv_s_at(st: errno::State, file: u64, var: u64, path: u64, size: u64, wide: bool) -> i32 {
    if path == 0 || file == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let unit = if wide { 2 } else { 1 };
    let empty = |p: u64| if wide { ptr::write_u16(p, 0) } else { ptr::write_u8(p, 0) };
    if unit_at(file, 0, unit) == 0 {
        empty(path);
        errno::set_in(st, errno::ENOENT);
        return errno::ENOENT;
    }
    let value = if var == 0 { 0 } else { getenv_impl(st, var, wide) };
    let mut out = [0u16; SEARCH_MAX];
    let found = if wide {
        search_wide(file, value, &mut out)
    } else {
        crate::files::with_wide_in(st, file, None, |wf| {
            Some(if value == 0 {
                search_wide(wf, 0, &mut out)
            } else {
                crate::files::with_wide_in(st, value, None, |wv| Some(search_wide(wf, wv, &mut out)))?
            })
        })
        .unwrap_or(Search::NotFound)
    };
    let n = match found {
        Search::Found(n) => n,
        Search::NoVariable => return 0,
        Search::NotFound => {
            empty(path);
            errno::set_in(st, errno::ENOENT);
            return errno::ENOENT;
        }
    };
    let fits = if wide {
        if (n as u64) < size {
            ptr::copy(path, ptr::addr_of(&mut out), 2 * (n as u64 + 1));
            true
        } else {
            false
        }
    } else {
        let cp = crate::locale::file_codepage_in(st);
        let cap = i32::try_from(size).unwrap_or(i32::MAX);
        WideCharToMultiByte(cp, 0, ptr::addr_of(&mut out), -1, path, cap, 0, 0) > 0
    };
    if !fits {
        empty(path);
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    0
}

fn searchenv_s_in(st: errno::State, file: u64, var: u64, path: u64, size: u64) -> i32 {
    searchenv_s_at(st, file, var, path, size, false)
}

fn wsearchenv_s_in(st: errno::State, file: u64, var: u64, path: u64, size: u64) -> i32 {
    searchenv_s_at(st, file, var, path, size, true)
}

twin! {
    /// `errno_t _searchenv_s(const char *filename, const char *varname, char
    /// *pathname, size_t numberOfElements)`: see [`searchenv_s_at`].
    _searchenv_s, _o__searchenv_s => searchenv_s_in(file: Ptr, var: Ptr, path: Ptr, size: Ptr) -> i32
}

twin! {
    /// `errno_t _wsearchenv_s(const wchar_t *filename, const wchar_t
    /// *varname, wchar_t *pathname, size_t numberOfElements)`
    _wsearchenv_s, _o__wsearchenv_s => wsearchenv_s_in(file: Ptr, var: Ptr, path: Ptr, size: Ptr) -> i32
}

/// `_searchenv` and `_wsearchenv` (D893, Learn "_searchenv, _wsearchenv"):
/// the `_s` form into a buffer the caller sized `_MAX_PATH` (260).
fn searchenv_in(st: errno::State, file: u64, var: u64, path: u64) {
    searchenv_s_at(st, file, var, path, 260, false);
}

fn wsearchenv_in(st: errno::State, file: u64, var: u64, path: u64) {
    searchenv_s_at(st, file, var, path, 260, true);
}

twin! {
    /// `void _searchenv(const char *filename, const char *varname, char
    /// *pathname)`: see [`searchenv_in`].
    _searchenv, _o__searchenv => searchenv_in(file: Ptr, var: Ptr, path: Ptr)
}

twin! {
    /// `void _wsearchenv(const wchar_t *filename, const wchar_t *varname,
    /// wchar_t *pathname)`
    _wsearchenv, _o__wsearchenv => wsearchenv_in(file: Ptr, var: Ptr, path: Ptr)
}
