//! What a program's startup code asks of msvcrt before `main` (D118,
//! D119, D1329): `__set_app_type`, `__getmainargs` and `__wgetmainargs`, and
//! the data they and the program read and write; `_initterm`, which runs the
//! image's initializers; and the environment.
//!
//! argv and the environment are `crt_text::environ`'s, which ucrtbase uses
//! too, in msvcrt's own tables (D115). The narrow environment is copied at
//! process attach from the OS environment without its `=C:`-style entries; the
//! wide one when something first needs it. The tables `main` was given stay
//! valid after `_putenv`.

use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};

use crt_text::environ::{self, table_slot};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES};
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;
use nt_types::abi::OsVersionInfoExW;

use crate::errno::{self, EINVAL};
use crate::heap;
use crate::imports::{GetCommandLineA, GetCommandLineW, GetVersionExW, WideCharToMultiByte};
use crate::lock;
use crate::text::Vc;

/// The variables startup code and programs read, and may write.
macro_rules! data {
    ($($(#[$doc:meta])* $name:ident: $t:ty = $v:expr;)*) => {$(
        $(#[$doc])*
        #[allow(non_upper_case_globals)]
        #[unsafe(no_mangle)]
        pub static $name: $t = <$t>::new($v);
    )*};
}

data! {
    /// `__initenv` (`char **`): the environment `main` received, set at process
    /// attach. The program's startup code stores `envp` here too.
    __initenv: AtomicPointer = 0;
    /// `__winitenv` (`wchar_t **`): the same for `wmain`, NULL until
    /// `__wgetmainargs` (both known only from Wine).
    __winitenv: AtomicPointer = 0;
    /// `_commode` (`int`): the default commit mode of new streams, 0 (no
    /// `_IOCOMMIT`). Startup code may overwrite it.
    _commode: AtomicI32 = 0;
    /// `__argc` (`int`).
    __argc: AtomicI32 = 0;
    /// `__argv` (`char **`): the argv table, NULL until `__getmainargs`
    /// builds it, as on Windows, whose msvcrt builds argv there too.
    __argv: AtomicPointer = 0;
    /// `__wargv` (`wchar_t **`): `__wgetmainargs`'.
    __wargv: AtomicPointer = 0;
    /// `_acmdln` (`char *`): the command line, `GetCommandLineA`'s string
    /// itself, stored at process attach as Windows' msvcrt does.
    _acmdln: AtomicPointer = 0;
    /// `_wcmdln` (`wchar_t *`): `GetCommandLineW`'s.
    _wcmdln: AtomicPointer = 0;
    /// `_environ` (`char **`): the environment table, `NAME=value` strings,
    /// NULL-terminated. `_putenv` replaces the table; the one built at attach
    /// (which `__getmainargs` hands to `main`) and its strings stay valid.
    _environ: AtomicPointer = 0;
    /// `_wenviron` (`wchar_t **`): NULL until `__wgetmainargs`, `_wgetenv` or
    /// `_wputenv` makes the wide table (Learn, "_environ, _wenviron").
    _wenviron: AtomicPointer = 0;
    /// `_pgmptr` and `_wpgmptr`: the executable's path, both set at process
    /// attach (Learn, "_pgmptr": one of them is NULL, by `main`'s width;
    /// ours are both set, as in D894).
    _pgmptr: AtomicPointer = 0;
    _wpgmptr: AtomicPointer = 0;
    /// `_osplatform`, `_osver`, `_winmajor`, `_winminor` and `_winver`
    /// (`unsigned int`): what `GetVersionEx` tells this program: the platform
    /// id, the build, the version's halves and `_winmajor << 8 | _winminor`.
    _osplatform: AtomicU32 = 0;
    _osver: AtomicU32 = 0;
    _winmajor: AtomicU32 = 0;
    _winminor: AtomicU32 = 0;
    _winver: AtomicU32 = 0;
}

/// `_UNKNOWN_APP` until the startup code says `_CONSOLE_APP` (1) or
/// `_GUI_APP` (2).
static APP_TYPE: AtomicI32 = AtomicI32::new(0);

/// argc and argv of each width, without and with the wildcards expanded, as
/// `__getmainargs` first made them.
static ARGC: [[AtomicI32; 2]; 2] = [const { [const { AtomicI32::new(0) }; 2] }; 2];
static ARGV: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];

/// The first environment table of each width.
static INITIAL_ENVIRON: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// `_ENV_LOCK`, the lock-table entry around the environment.
const ENV_LOCK: i32 = 7;

/// The app type `__set_app_type` stored.
pub fn app_type() -> i32 {
    APP_TYPE.load(Ordering::Relaxed)
}

/// `void __set_app_type(int type)`
#[unsafe(no_mangle)]
pub extern "C" fn __set_app_type(kind: i32) {
    APP_TYPE.store(kind, Ordering::Relaxed);
}

// ------------------------------------------------------------------ argv

/// argv of a width and argc, its wildcards expanded or not, each built once; a
/// thread that loses the race frees its copy.
fn argv_table(wide: bool, wildcards: bool) -> Option<(u64, i32)> {
    let (w, x) = (usize::from(wide), usize::from(wildcards));
    let (slot, argc) = (&ARGV[w][x], &ARGC[w][x]);
    let have = slot.load(Ordering::Acquire);
    if have != 0 {
        return Some((have, argc.load(Ordering::Acquire)));
    }
    let (line, unit) = if wide { (GetCommandLineW(), 2) } else { (GetCommandLineA(), 1) };
    let (mut n, mut table) = environ::build_argv(Vc, line, unit)?;
    if wildcards {
        (n, table) = environ::expand(Vc, n, table, unit)?;
    }
    // Every racer parses the same command line, so argc can go first.
    argc.store(n as i32, Ordering::Release);
    match slot.compare_exchange(0, table, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Some((table, n as i32)),
        Err(other) => {
            heap::release(table);
            Some((other, n as i32))
        }
    }
}

fn main_args(wide: bool, pargc: u64, pargv: u64, penvp: u64, wildcards: bool, startinfo: u64) -> i32 {
    let built = argv_table(wide, wildcards);
    let (table, argc) = built.unwrap_or_default();
    if built.is_some() {
        __argc.store(argc, Ordering::Release);
        (if wide { &__wargv } else { &__argv }).store(table, Ordering::Release);
    }
    let environment = !wide || locked(|| make_environment(true)) == 0;
    let environ = env_slot(wide).load(Ordering::Acquire);
    if wide {
        let _ = __winitenv.compare_exchange(0, environ, Ordering::AcqRel, Ordering::Acquire);
    }
    ptr::write_u32(pargc, argc as u32);
    ptr::write_ptr(pargv, table);
    ptr::write_ptr(penvp, environ);
    if built.is_none() || !environment {
        return -1;
    }
    if startinfo != 0 {
        // `_startupinfo.newmode`: malloc's new-handler mode.
        if ptr::read_u32(startinfo) != 0 {
            heap::set_new_mode(1);
        }
    }
    0
}

/// `int __getmainargs(int *argc, char ***argv, char ***envp, int
/// doWildCard, _startupinfo *startinfo)`: 0, or -1 when argv cannot be
/// allocated. With `doWildCard` an argument with `*` or `?` becomes the
/// files it matches (Learn, "__getmainargs"). A later call may ask otherwise, and
/// gets the environment as it is then (both known only from Wine).
#[unsafe(no_mangle)]
pub extern "C" fn __getmainargs(pargc: Ptr, pargv: Ptr, penvp: Ptr, do_wildcard: i32, startinfo: Ptr) -> i32 {
    let wide = nt_types::wide;
    main_args(false, wide(pargc), wide(pargv), wide(penvp), do_wildcard != 0, wide(startinfo))
}

/// `int __wgetmainargs(int *argc, wchar_t ***argv, wchar_t ***envp, int
/// doWildCard, _startupinfo *startinfo)`: the same for `wmain`.
#[unsafe(no_mangle)]
pub extern "C" fn __wgetmainargs(pargc: Ptr, pargv: Ptr, penvp: Ptr, do_wildcard: i32, startinfo: Ptr) -> i32 {
    let wide = nt_types::wide;
    main_args(true, wide(pargc), wide(pargv), wide(penvp), do_wildcard != 0, wide(startinfo))
}

// ------------------------------------------------------------ initializers

/// `void _initterm(_PVFV *first, _PVFV *last)`: each non-NULL entry of
/// `first..last`, in order.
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

// ----------------------------------------------------------- environment

/// Run `f` with the environment to itself.
fn locked<T>(f: impl FnOnce() -> T) -> T {
    lock::_lock(ENV_LOCK);
    let r = f();
    lock::_unlock(ENV_LOCK);
    r
}

/// The table of a width.
pub fn env_slot(wide: bool) -> &'static AtomicPointer {
    if wide { &_wenviron } else { &_environ }
}

/// Make the table of a width from the OS environment if there is none: 0, or
/// -1 when memory runs out.
pub fn make_environment(wide: bool) -> i32 {
    let slot = env_slot(wide);
    if slot.load(Ordering::Acquire) != 0 {
        return 0;
    }
    let table = environ::publish(Vc, slot, environ::build_environment(Vc, wide));
    if table == 0 {
        return -1;
    }
    let _ = INITIAL_ENVIRON[usize::from(wide)].compare_exchange(0, table, Ordering::AcqRel, Ordering::Acquire);
    0
}

/// Free a table or a string `_putenv` replaced, unless `main` was given it.
pub fn drop_environment(block: u64) {
    let given = INITIAL_ENVIRON
        .iter()
        .map(|t| t.load(Ordering::Acquire))
        .filter(|&t| t != 0)
        .any(|t| t == block || (0..).map(|k| table_slot(t, k).read()).take_while(|&s| s != 0).any(|s| s == block));
    if !given {
        heap::release(block);
    }
}

/// Called from `DLL_PROCESS_ATTACH`, last; false when the environment
/// copy cannot be made.
pub fn init() -> bool {
    _acmdln.store(GetCommandLineA(), Ordering::Relaxed);
    _wcmdln.store(GetCommandLineW(), Ordering::Relaxed);
    let path = environ::module_path(Vc);
    if path != 0 {
        _wpgmptr.store(path, Ordering::Relaxed);
        let size = WideCharToMultiByte(0, 0, path, -1, 0, 0, 0, 0);
        let narrow = if size > 0 { heap::alloc(size as u64, true) } else { 0 };
        if narrow != 0 {
            WideCharToMultiByte(0, 0, path, -1, narrow, size, 0, 0);
            _pgmptr.store(narrow, Ordering::Relaxed);
        }
    }
    let mut room = [0u32; size_of::<OsVersionInfoExW>() / 4];
    let v = GuestPtr::<OsVersionInfoExW>::new(ptr::addr_of(&mut room));
    field!(v, OsVersionInfoExW.os_version_info_size).write(size_of::<OsVersionInfoExW>() as u32);
    if GetVersionExW(v.addr()) != 0 {
        let major = field!(v, OsVersionInfoExW.major_version).read();
        let minor = field!(v, OsVersionInfoExW.minor_version).read();
        _osplatform.store(field!(v, OsVersionInfoExW.platform_id).read(), Ordering::Relaxed);
        _osver.store(field!(v, OsVersionInfoExW.build_number).read(), Ordering::Relaxed);
        _winmajor.store(major, Ordering::Relaxed);
        _winminor.store(minor, Ordering::Relaxed);
        _winver.store(major << 8 | minor, Ordering::Relaxed);
    }
    let made = make_environment(false) == 0;
    __initenv.store(_environ.load(Ordering::Relaxed), Ordering::Relaxed);
    made
}

/// Exports over `crt_text::environ`'s functions, the environment to
/// themselves.
macro_rules! environment {
    ($($(#[$doc:meta])* $name:ident => $core:ident($($a:ident),*) -> $r:ty;)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: Ptr),*) -> $r {
            locked(|| environ::$core(Vc $(, nt_types::wide($a))*))
        }
    )*};
}

environment! {
    /// `char *getenv(const char *name)`: the value in msvcrt's copy, the
    /// name compared without ASCII case; NULL if there is none.
    getenv => getenv_in(name) -> u64;
    /// `wchar_t *_wgetenv(const wchar_t *name)`
    _wgetenv => wgetenv_in(name) -> u64;
    /// `errno_t _wgetenv_s(size_t *needed, wchar_t *buffer, size_t size, const
    /// wchar_t *name)`
    _wgetenv_s => wgetenv_s_in(needed, buffer, size, name) -> i32;
    /// `int _putenv(const char *envstring)`: `NAME=value` sets the variable
    /// in msvcrt's copies and the OS environment; `NAME=` removes it. 0, or -1
    /// for a string without a name or an `=`, or when memory runs out.
    _putenv => putenv_in(text) -> i32;
    /// `int _wputenv(const wchar_t *envstring)`
    _wputenv => wputenv_in(text) -> i32;
    /// `errno_t _putenv_s(const char *name, const char *value)`
    _putenv_s => putenv_s_in(name, value) -> i32;
    /// `errno_t _wputenv_s(const wchar_t *name, const wchar_t *value)`
    _wputenv_s => wputenv_s_in(name, value) -> i32;
}

/// Functions that store a variable's value: `EINVAL` for a NULL pointer
/// (Learn, "_get_osver" and its kin).
macro_rules! getter {
    ($($name:ident => $var:ident, $write:path;)*) => {$(
        #[doc = concat!("`errno_t ", stringify!($name), "(out)`: `", stringify!($var), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(out: Ptr) -> i32 {
            let out = nt_types::wide(out);
            if out == 0 {
                errno::set(EINVAL);
                return EINVAL;
            }
            $write(out, $var.load(Ordering::Acquire));
            0
        }
    )*};
}

getter! {
    _get_environ => _environ, ptr::write_ptr;
    _get_wenviron => _wenviron, ptr::write_ptr;
    _get_osplatform => _osplatform, ptr::write_u32;
    _get_osver => _osver, ptr::write_u32;
    _get_winmajor => _winmajor, ptr::write_u32;
    _get_winminor => _winminor, ptr::write_u32;
    _get_winver => _winver, ptr::write_u32;
}
