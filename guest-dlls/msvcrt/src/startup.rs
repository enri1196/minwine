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

use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use crt_text::environ::*;
use crt_text::names::{CP_ACP, narrow_text};
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES, Pod};
use nt_types::Ptr;
use nt_types::abi::OsVersionInfoExW;

use crate::errno::{self, EINVAL};
use crate::heap;
use crate::imports::{GetCommandLineA, GetCommandLineW, GetVersionExW};
use crate::text::Vc;

/// The variables startup code and programs read, and may write.
macro_rules! data {
    ($($(#[$doc:meta])* $name:ident: $t:ty = $v:expr;)*) => {$(
        $(#[$doc])*
        #[allow(non_upper_case_globals)]
        #[unsafe(no_mangle)]
        pub static $name: $t = $v;
    )*};
}

data! {
    /// `__initenv` (`char **`): the environment `main` received, set at process
    /// attach. The program's startup code stores `envp` here too.
    __initenv: TableSlot<u8> = Atomic::zero();
    /// `__winitenv` (`wchar_t **`): the same for `wmain`, NULL until
    /// `__wgetmainargs` (both known only from Wine).
    __winitenv: TableSlot<u16> = Atomic::zero();
    /// `_commode` (`int`): the default commit mode of new streams, 0 (no
    /// `_IOCOMMIT`). Startup code may overwrite it.
    _commode: AtomicI32 = AtomicI32::new(0);
    /// `__argc` (`int`).
    __argc: AtomicI32 = AtomicI32::new(0);
    /// `__argv` (`char **`): the argv table, NULL until `__getmainargs`
    /// builds it, as on Windows, whose msvcrt builds argv there too.
    __argv: TableSlot<u8> = Atomic::zero();
    /// `__wargv` (`wchar_t **`): `__wgetmainargs`'.
    __wargv: TableSlot<u16> = Atomic::zero();
    /// `_acmdln` (`char *`): the command line, `GetCommandLineA`'s string
    /// itself, stored at process attach as Windows' msvcrt does.
    _acmdln: Atomic<GuestPtr<u8>> = Atomic::zero();
    /// `_wcmdln` (`wchar_t *`): `GetCommandLineW`'s.
    _wcmdln: Atomic<GuestPtr<u16>> = Atomic::zero();
    /// `_environ` (`char **`): the environment table, `NAME=value` strings,
    /// NULL-terminated. `_putenv` replaces the table; the one built at attach
    /// (which `__getmainargs` hands to `main`) and its strings stay valid.
    _environ: TableSlot<u8> = Atomic::zero();
    /// `_wenviron` (`wchar_t **`): NULL until `__wgetmainargs`, `_wgetenv` or
    /// `_wputenv` makes the wide table (Learn, "_environ, _wenviron").
    _wenviron: TableSlot<u16> = Atomic::zero();
    /// `_pgmptr` and `_wpgmptr`: the executable's path, both set at process
    /// attach (Learn, "_pgmptr": one of them is NULL, by `main`'s width;
    /// ours are both set, as in D894).
    _pgmptr: Atomic<GuestPtr<u8>> = Atomic::zero();
    _wpgmptr: Atomic<GuestPtr<u16>> = Atomic::zero();
    /// `_osplatform`, `_osver`, `_winmajor`, `_winminor` and `_winver`
    /// (`unsigned int`): what `GetVersionEx` tells this program: the platform
    /// id, the build, the version's halves and `_winmajor << 8 | _winminor`.
    _osplatform: AtomicU32 = AtomicU32::new(0);
    _osver: AtomicU32 = AtomicU32::new(0);
    _winmajor: AtomicU32 = AtomicU32::new(0);
    _winminor: AtomicU32 = AtomicU32::new(0);
    _winver: AtomicU32 = AtomicU32::new(0);
}

/// `_UNKNOWN_APP` until the startup code says `_CONSOLE_APP` (1) or
/// `_GUI_APP` (2).
static APP_TYPE: AtomicI32 = AtomicI32::new(0);

/// argc and argv as `__getmainargs` first made them.
struct Built<U> {
    argc: AtomicI32,
    argv: TableSlot<U>,
}

/// [`Built`] without and with the wildcards expanded.
type Tables<U> = [Built<U>; 2];

static ARGS: Tables<u8> = [const { Built { argc: AtomicI32::new(0), argv: Atomic::zero() } }; 2];
static WARGS: Tables<u16> = [const { Built { argc: AtomicI32::new(0), argv: Atomic::zero() } }; 2];

/// The first environment tables: `main` was given them.
static FIRST: FirstTables = FirstTables::new();

/// The environment's tables, for `crt-text`.
pub fn environment() -> Environment {
    Environment { narrow: &_environ, wide: &_wenviron, first: &FIRST }
}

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
fn argv_table<U: EnvUnit>(tables: &'static Tables<U>, wildcards: bool) -> Option<(Table<U>, i32)> {
    let built = &tables[usize::from(wildcards)];
    let have = built.argv.load();
    if !have.is_null() {
        return Some((have, built.argc.load(Ordering::Acquire)));
    }
    let mut argv = build_argv::<_, U>(Vc)?;
    if wildcards {
        argv = expand(Vc, argv)?;
    }
    let count = argv.count() as i32;
    // Every racer parses the same command line, so argc can go first.
    built.argc.store(count, Ordering::Release);
    let table = argv.into_raw();
    match built.argv.compare_exchange(GuestPtr::null(), table) {
        Ok(()) => Some((table, count)),
        Err(other) => {
            heap::release(table.addr());
            Some((other, count))
        }
    }
}

/// Where `__getmainargs` puts what it has for `main`.
struct MainArgs<U> {
    argc: GuestPtr<i32>,
    argv: GuestPtr<Table<U>>,
    envp: GuestPtr<Table<U>>,
}

/// `variable` is `__argv` or `__wargv`; `start` a `_startupinfo`, which is one
/// `int`: `newmode`, malloc's new-handler mode.
fn main_args<U: EnvUnit>(
    (tables, variable): (&'static Tables<U>, &'static TableSlot<U>),
    environ: Table<U>,
    out: MainArgs<U>,
    wildcards: bool,
    start: GuestPtr<i32>,
) -> i32 {
    let built = argv_table(tables, wildcards);
    let (table, argc) = built.unwrap_or((GuestPtr::null(), 0));
    if built.is_some() {
        __argc.store(argc, Ordering::Release);
        variable.store(table);
    }
    out.argc.write(argc);
    out.argv.write(table);
    out.envp.write(environ);
    if built.is_none() || environ.is_null() {
        return -1;
    }
    if !start.is_null() && start.read() != 0 {
        heap::set_new_mode(1);
    }
    0
}

/// `int __getmainargs(int *argc, char ***argv, char ***envp, int
/// doWildCard, _startupinfo *startinfo)`: 0, or -1 when argv cannot be
/// allocated. With `doWildCard` an argument with `*` or `?` becomes the
/// files it matches (Learn, "__getmainargs"). A later call may ask otherwise, and
/// gets the environment as it is then (both known only from Wine).
#[unsafe(no_mangle)]
pub extern "C" fn __getmainargs(
    argc: GuestPtr<i32>,
    argv: GuestPtr<Table<u8>>,
    envp: GuestPtr<Table<u8>>,
    do_wildcard: i32,
    startinfo: GuestPtr<i32>,
) -> i32 {
    let environ = table_of::<u8>(Vc);
    main_args((&ARGS, &__argv), environ, MainArgs { argc, argv, envp }, do_wildcard != 0, startinfo)
}

/// `int __wgetmainargs(int *argc, wchar_t ***argv, wchar_t ***envp, int
/// doWildCard, _startupinfo *startinfo)`: the same for `wmain`.
#[unsafe(no_mangle)]
pub extern "C" fn __wgetmainargs(
    argc: GuestPtr<i32>,
    argv: GuestPtr<Table<u16>>,
    envp: GuestPtr<Table<u16>>,
    do_wildcard: i32,
    startinfo: GuestPtr<i32>,
) -> i32 {
    let environ = table_of::<u16>(Vc);
    let _ = __winitenv.compare_exchange(GuestPtr::null(), environ);
    main_args((&WARGS, &__wargv), environ, MainArgs { argc, argv, envp }, do_wildcard != 0, startinfo)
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

/// Called from `DLL_PROCESS_ATTACH`, last; false when the environment
/// copy cannot be made.
pub fn init() -> bool {
    _acmdln.store(GuestPtr::new(GetCommandLineA()));
    _wcmdln.store(GuestPtr::new(GetCommandLineW()));
    if let Some(path) = module_path(Vc) {
        if let Some(narrow) = narrow_text(Vc, CP_ACP, path.ptr()) {
            _pgmptr.store(narrow.into_raw());
        }
        _wpgmptr.store(path.into_raw());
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
    let environ = table_of::<u8>(Vc);
    __initenv.store(environ);
    !environ.is_null()
}

// Exports over `crt_text::environ`'s functions, which take the lock around the
// environment.
text! {
    /// `char *getenv(const char *name)`: the value in msvcrt's copy, the
    /// name compared without ASCII case; NULL if there is none.
    getenv => getenv_in(name: GuestPtr<u8>) -> GuestPtr<u8>;
    /// `wchar_t *_wgetenv(const wchar_t *name)`
    _wgetenv => getenv_in(name: GuestPtr<u16>) -> GuestPtr<u16>;
    /// `errno_t _wgetenv_s(size_t *needed, wchar_t *buffer, size_t size, const
    /// wchar_t *name)`
    _wgetenv_s => getenv_s_in(needed: GuestPtr<usize>, buffer: GuestPtr<u16>, size: usize, name: GuestPtr<u16>) -> i32;
    /// `int _putenv(const char *envstring)`: `NAME=value` sets the variable
    /// in msvcrt's copies and the OS environment; `NAME=` removes it. 0, or -1
    /// for a string without a name or an `=`, or when memory runs out.
    _putenv => putenv_in(text: GuestPtr<u8>) -> i32;
    /// `int _wputenv(const wchar_t *envstring)`
    _wputenv => putenv_in(text: GuestPtr<u16>) -> i32;
    /// `errno_t _putenv_s(const char *name, const char *value)`
    _putenv_s => putenv_s_in(name: GuestPtr<u8>, value: GuestPtr<u8>) -> i32;
    /// `errno_t _wputenv_s(const wchar_t *name, const wchar_t *value)`
    _wputenv_s => putenv_s_in(name: GuestPtr<u16>, value: GuestPtr<u16>) -> i32;
}

/// The value of an exported variable, whichever kind of atomic it is.
trait Variable<T> {
    fn value(&self) -> T;
}

impl Variable<u32> for AtomicU32 {
    fn value(&self) -> u32 {
        self.load(Ordering::Acquire)
    }
}

impl<U> Variable<Table<U>> for TableSlot<U> {
    fn value(&self) -> Table<U> {
        self.load()
    }
}

fn store_to<T: Pod>(out: GuestPtr<T>, value: T) -> i32 {
    if out.is_null() {
        errno::set(EINVAL);
        return EINVAL;
    }
    out.write(value);
    0
}

/// Functions that store a variable's value: `EINVAL` for a NULL pointer
/// (Learn, "_get_osver" and its kin).
macro_rules! getter {
    ($($name:ident => $var:ident: $t:ty;)*) => {$(
        #[doc = concat!("`errno_t ", stringify!($name), "(out)`: `", stringify!($var), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(out: GuestPtr<$t>) -> i32 {
            store_to(out, $var.value())
        }
    )*};
}

getter! {
    _get_environ => _environ: Table<u8>;
    _get_wenviron => _wenviron: Table<u16>;
    _get_osplatform => _osplatform: u32;
    _get_osver => _osver: u32;
    _get_winmajor => _winmajor: u32;
    _get_winminor => _winminor: u32;
    _get_winver => _winver: u32;
}
