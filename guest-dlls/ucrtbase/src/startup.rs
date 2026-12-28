//! What an image's startup code asks of the CRT before `main` (D104):
//! argv, the environment copies, the initializer tables, the app type and
//! the default modes, and the onexit tables `exit` runs.

use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, Ordering};

use crt::argv;
use crt::fileinfo::oflag;
use crt_text::block::Block;
// argv and the environment, which this DLL shares with msvcrt.dll (D1329).
pub(crate) use crt_text::environ::*;
use crt_text::initterm::{self, Initializer, InitializerE};
use crt_text::invalid;
use crt_text::lock::holding;
use crt_text::math::MathErr;
use crt_text::names::{CP_ACP, MAX_PATH, NameUnit, narrow_text, searchenv_s_at};
use crt_text::unit::{Unit, copy_units};
use guest_common::atomic::{Atomic, variable};
use guest_common::field;
use guest_common::handle::HModule;
use guest_common::ptr::{FnPtr, GuestPtr};
use guest_common::sync::CriticalSectionStorage;

use crate::errno::{self, EINVAL, ENOMEM, State};
use crate::heap;
use crate::imports::{GetCommandLineA, GetCommandLineW, HeapBlock, RtlInitializeCriticalSection};

static APP_TYPE: AtomicI32 = AtomicI32::new(0);
/// `_fmode` of each CRT state ([`State::index`]). The OS state's is
/// its own and starts `_O_TEXT` (D888, r1 `fmode-os-initial`,
/// `fmode-p-fmode-twin-vs-plain`).
static FMODE: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(oflag::TEXT)];
static COMMODE: AtomicI32 = AtomicI32::new(0);
static USER_MATHERR: Atomic<FnPtr<MathErr>> = Atomic::zero();

static ARGC: AtomicI32 = AtomicI32::new(0);
static ARGV: TableSlot<u8> = Atomic::zero();
static WARGV: TableSlot<u16> = Atomic::zero();
static ENVIRON: TableSlot<u8> = Atomic::zero();
static WENVIRON: TableSlot<u16> = Atomic::zero();

/// The application's `_fmode` default for new descriptors and streams.
pub fn fmode() -> i32 {
    fmode_in(State::App)
}

/// `st`'s `_fmode` default for new descriptors and streams (D888).
pub fn fmode_in(st: State) -> i32 {
    FMODE[st.index()].load(Ordering::Relaxed)
}

/// `_commode`: whether a flush goes to the disk.
pub fn commode() -> i32 {
    COMMODE.load(Ordering::Relaxed)
}

/// `void _set_app_type(_crt_app_type type)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_app_type(kind: i32) {
    APP_TYPE.store(kind, Ordering::Relaxed);
}

/// Whether the program told `_set_app_type` that it is a console program.
pub fn is_console_program() -> bool {
    const CONSOLE: i32 = 1;
    APP_TYPE.load(Ordering::Relaxed) == CONSOLE
}

/// `_crt_app_type _query_app_type(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _query_app_type() -> i32 {
    APP_TYPE.load(Ordering::Relaxed)
}

fn p_fmode_in(st: State) -> GuestPtr<i32> {
    variable(&FMODE[st.index()])
}

twin! {
    /// `int *__p__fmode(void)`: the state's own `_fmode` (D888).
    __p__fmode, _o___p__fmode => p_fmode_in() -> GuestPtr<i32>
}

/// `int *__p__commode(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p__commode() -> GuestPtr<i32> {
    variable(&COMMODE)
}

fn set_fmode_in(st: State, mode: i32) -> i32 {
    if mode != oflag::TEXT && mode != oflag::BINARY && mode != 0x10000 {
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

fn get_fmode_in(st: State, mode: GuestPtr<i32>) -> i32 {
    if mode.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    mode.write(fmode_in(st));
    0
}

twin! {
    /// `errno_t _get_fmode(int *mode)`: the state's own `_fmode` (D888).
    _get_fmode, _o__get_fmode => get_fmode_in(mode: GuestPtr<i32>) -> i32
}

/// `void __setusermatherr(_UserMathErrorFunctionPointer f)`
#[unsafe(no_mangle)]
pub extern "C" fn __setusermatherr(f: FnPtr<MathErr>) {
    USER_MATHERR.store(f);
}

pub(crate) fn user_matherr() -> FnPtr<MathErr> {
    USER_MATHERR.load()
}

// ------------------------------------------------------------------ argv

/// `_crt_argv_unexpanded_arguments`, `_crt_argv_expanded_arguments`.
const ARGV_UNEXPANDED: i32 = 1;
const ARGV_EXPANDED: i32 = 2;

/// The one argument table of both CRT states (D888), built with the
/// errors of `st` (D154).
fn configure_argv<U: EnvUnit>(st: State, mode: i32, slot: &TableSlot<U>) -> i32 {
    match mode {
        0 => return 0,
        ARGV_UNEXPANDED => {}
        ARGV_EXPANDED => {}
        _ => return invalid::fail_in(st, EINVAL),
    }
    let built = build_argv::<_, U>(st);
    let built = if mode == ARGV_EXPANDED { built.and_then(|argv| expand(st, argv)) } else { built };
    let Some(argv) = built else {
        errno::set_in(st, ENOMEM);
        return ENOMEM;
    };
    ARGC.store(argv.count() as i32, Ordering::Relaxed);
    heap::release(slot.swap(argv.into_raw()).cast());
    0
}

fn configure_narrow_argv_in(st: State, mode: i32) -> i32 {
    configure_argv(st, mode, &ARGV)
}

twin! {
    /// `errno_t _configure_narrow_argv(_crt_argv_mode mode)`: the one shared
    /// table (r1 `process-o-configure-narrow-argv 0`,
    /// `process-app-argv-after-twin other`, D888); the twin's expansion
    /// widens with the file code page of the OS locale and reports in the OS
    /// state (D890).
    _configure_narrow_argv, _o__configure_narrow_argv => configure_narrow_argv_in(mode: i32) -> i32
}

fn configure_wide_argv_in(st: State, mode: i32) -> i32 {
    configure_argv(st, mode, &WARGV)
}

twin! {
    /// `errno_t _configure_wide_argv(_crt_argv_mode mode)`: the shared
    /// `__wargv` (D888).
    _configure_wide_argv, _o__configure_wide_argv => configure_wide_argv_in(mode: i32) -> i32
}

/// `int *__p___argc(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p___argc() -> GuestPtr<i32> {
    variable(&ARGC)
}

/// `char ***__p___argv(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p___argv() -> GuestPtr<Table<u8>> {
    ARGV.ptr()
}

/// `wchar_t ***__p___wargv(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __p___wargv() -> GuestPtr<Table<u16>> {
    WARGV.ptr()
}

/// `_acmdln`: the narrow command line, kernelbase's `GetCommandLineA`
/// buffer, set at the first `__p__acmdln` (UCRT sets it at startup; the
/// value is the same, and a program's own store into it is kept).
static ACMDLN: Atomic<GuestPtr<u8>> = Atomic::zero();

/// `char **__p__acmdln(void)` (D435)
#[unsafe(no_mangle)]
pub extern "C" fn __p__acmdln() -> GuestPtr<GuestPtr<u8>> {
    if ACMDLN.load().is_null() {
        let _ = ACMDLN.compare_exchange(GuestPtr::null(), GetCommandLineA());
    }
    ACMDLN.ptr()
}

/// `_wcmdln`: the wide command line, `GetCommandLineW`'s buffer, set at the
/// first `__p__wcmdln` as `_acmdln` (D894).
static WCMDLN: Atomic<GuestPtr<u16>> = Atomic::zero();

/// `wchar_t **__p__wcmdln(void)` (D894): `_wcmdln`'s address. Its twin is
/// an alias: the OS state shares the startup data (D888).
#[unsafe(no_mangle)]
pub extern "C" fn __p__wcmdln() -> GuestPtr<GuestPtr<u16>> {
    if WCMDLN.load().is_null() {
        let _ = WCMDLN.compare_exchange(GuestPtr::null(), GetCommandLineW());
    }
    WCMDLN.ptr()
}

/// `_pgmptr` and `_wpgmptr` (D894): the executable's full path,
/// `GetModuleFileNameW(NULL)`'s, and its ANSI form; built at the first use.
/// Inferred: Windows' UCRT sets one of them while it configures argv, and a
/// program with the other entry point may see NULL; ours are both set.
static PGMPTR: Atomic<GuestPtr<u8>> = Atomic::zero();
static WPGMPTR: Atomic<GuestPtr<u16>> = Atomic::zero();

fn wpgmptr() -> GuestPtr<u16> {
    let have = WPGMPTR.load();
    if !have.is_null() {
        return have;
    }
    module_path(State::App).map_or(GuestPtr::null(), |path| publish_path(&WPGMPTR, path))
}

fn pgmptr() -> GuestPtr<u8> {
    let have = PGMPTR.load();
    if !have.is_null() {
        return have;
    }
    let wide = wpgmptr();
    if wide.is_null() {
        return GuestPtr::null();
    }
    narrow_text(State::App, CP_ACP, wide).map_or(GuestPtr::null(), |path| publish_path(&PGMPTR, path))
}

/// `char **__p__pgmptr(void)` (D894): `_pgmptr`'s address. Its twin is an
/// alias (shared startup data, D888).
#[unsafe(no_mangle)]
pub extern "C" fn __p__pgmptr() -> GuestPtr<GuestPtr<u8>> {
    pgmptr();
    PGMPTR.ptr()
}

/// `wchar_t **__p__wpgmptr(void)` (D894): `_wpgmptr`'s address.
#[unsafe(no_mangle)]
pub extern "C" fn __p__wpgmptr() -> GuestPtr<GuestPtr<u16>> {
    wpgmptr();
    WPGMPTR.ptr()
}

fn get_pgmptr_in(st: State, out: GuestPtr<GuestPtr<u8>>) -> i32 {
    if out.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    pgmptr();
    out.write(PGMPTR.load());
    0
}

twin! {
    /// `errno_t _get_pgmptr(char **pValue)` (D894, Learn "_get_pgmptr"): a
    /// NULL `pValue` is an invalid parameter, `EINVAL`.
    _get_pgmptr, _o__get_pgmptr => get_pgmptr_in(out: GuestPtr<GuestPtr<u8>>) -> i32
}

fn get_wpgmptr_in(st: State, out: GuestPtr<GuestPtr<u16>>) -> i32 {
    if out.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    wpgmptr();
    out.write(WPGMPTR.load());
    0
}

twin! {
    /// `errno_t _get_wpgmptr(wchar_t **pValue)` (D894): as `_get_pgmptr`.
    _get_wpgmptr, _o__get_wpgmptr => get_wpgmptr_in(out: GuestPtr<GuestPtr<u16>>) -> i32
}

/// `line` past the program name and the blanks after it; NULL is NULL.
fn winmain_line<U: Unit>(line: GuestPtr<U>) -> GuestPtr<U> {
    if line.is_null() {
        return line;
    }
    line.add(argv::winmain_start(|i| line.add(i).read().code().into()))
}

/// `char *_get_narrow_winmain_command_line(void)` (D790): `_acmdln` past
/// the program name and the blanks after it, WinMain's `lpCmdLine`
/// (`crt::argv::winmain_start`).
#[unsafe(no_mangle)]
pub extern "C" fn _get_narrow_winmain_command_line() -> GuestPtr<u8> {
    winmain_line(__p__acmdln().read())
}

/// `wchar_t *_get_wide_winmain_command_line(void)` (D790): the wide
/// command line past the program name and the blanks after it.
#[unsafe(no_mangle)]
pub extern "C" fn _get_wide_winmain_command_line() -> GuestPtr<u16> {
    winmain_line(GetCommandLineW())
}

// ----------------------------------------------------------- environment

/// Held while an environment table is read or changed, of either state: a
/// change frees what it replaces.
pub(crate) static ENVIRONMENT_LOCK: CriticalSectionStorage = CriticalSectionStorage::new();

/// The tables `main` may have been given (D1461).
static FIRST: [FirstTables; 2] = [const { FirstTables::new() }; 2];

/// `st`'s environment tables: the application's, or the OS state's own (D888, r1
/// `env-environ-twin-vs-plain`).
pub(crate) fn environment(st: State) -> Environment {
    let first = &FIRST[st.index()];
    match st {
        State::App => Environment { narrow: &ENVIRON, wide: &WENVIRON, first },
        State::Os => Environment { narrow: &OS_ENVIRON, wide: &OS_WENVIRON, first },
    }
}

/// Make `st`'s table of the width `U` if there is none; whether there is one.
/// The caller holds [`ENVIRONMENT_LOCK`].
pub(crate) fn make_environment<U: EnvUnit>(st: State) -> bool {
    // Each state's narrow table exists from startup (D676; native runs C2 and C4,
    // D1461), so a wide change reaches it too.
    let (tables, snapshot) = (environment(st), SNAPSHOT.load());
    if tables.narrow.load().is_null() && !snapshot.is_null() {
        let Some(table) = build_environment::<_, u8>(st, snapshot) else { return false };
        table.publish(&tables);
    }
    make_from_os::<u8>(st) && make_from_os::<U>(st)
}

/// Make `st`'s table of the width if it is not there yet: 0, or -1.
fn initialize_environment_in<U: EnvUnit>(st: State) -> i32 {
    if table_of::<U>(st).is_null() { -1 } else { 0 }
}

fn initialize_narrow_in(st: State) -> i32 {
    initialize_environment_in::<u8>(st)
}

fn initialize_wide_in(st: State) -> i32 {
    initialize_environment_in::<u16>(st)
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
fn initial_narrow_in(_st: State) -> Table<u8> {
    table_of(State::App)
}

/// As [`initial_narrow_in`], wide: one for both states (inferred from the
/// narrow one; r1 compared only that).
fn initial_wide_in(_st: State) -> Table<u16> {
    table_of(State::App)
}

twin! {
    /// `char **_get_initial_narrow_environment(void)`
    _get_initial_narrow_environment, _o__get_initial_narrow_environment => initial_narrow_in() -> Table<u8>
}

twin! {
    /// `wchar_t **_get_initial_wide_environment(void)`
    _get_initial_wide_environment, _o__get_initial_wide_environment => initial_wide_in() -> Table<u16>
}

/// `st`'s `_environ`. The table exists from startup, a copy of the environment
/// then (D676; the application's too, native runs C2 and C4, D1461), so its
/// pointer is never NULL.
fn p_environ_in(st: State) -> GuestPtr<Table<u8>> {
    table_of::<u8>(st);
    environment(st).narrow.ptr()
}

/// `st`'s `_wenviron`: NULL until the table is first used (D676 item 3).
fn p_wenviron_in(st: State) -> GuestPtr<Table<u16>> {
    environment(st).wide.ptr()
}

twin! {
    /// `char ***__p__environ(void)`: the twin's is the OS state's own
    /// (D888, r1 `env-environ-twin-vs-plain other`, `process-p-environ`).
    __p__environ, _o___p__environ => p_environ_in() -> GuestPtr<Table<u8>>
}

twin! {
    /// `wchar_t ***__p__wenviron(void)`: the twin's is the OS state's own
    /// (D888, r1 `process-p-wenviron other`).
    __p__wenviron, _o___p__wenviron => p_wenviron_in() -> GuestPtr<Table<u16>>
}

// ------------------------------------------- the OS state's environment

/// A copy of the OS block taken at process attach, which each state's narrow
/// table is built from on first use.
static SNAPSHOT: Atomic<GuestPtr<u16>> = Atomic::zero();
/// The OS global state's own environment (D154, D676 item 3): its narrow table
/// from [`SNAPSHOT`], its wide one from the process environment on first use. The `_o_` process twins read `PATH` and
/// `SystemRoot` there; the OS-mode environment twins read and change them
/// (D888): `_o__putenv` reaches them and the process environment, never the
/// application's tables (r1 `env-after-os-putenv`).
static OS_ENVIRON: TableSlot<u8> = Atomic::zero();
static OS_WENVIRON: TableSlot<u16> = Atomic::zero();

/// Called from `DLL_PROCESS_ATTACH`, after the heap: make the locks, and copy
/// the OS block for the narrow tables (their strings as they are at startup).
pub fn init() {
    RtlInitializeCriticalSection(ENVIRONMENT_LOCK.ptr());
    RtlInitializeCriticalSection(TABLES_LOCK.ptr());
    let Some(os) = OsStrings::get() else { return };
    // The strings and the NUL that ends them, two for none.
    let units: usize = block_strings(os.ptr()).map(|s| u16::length(s) + 1).sum::<usize>().max(1) + 1;
    if let Some(copy) = HeapBlock::new_zeroed(2 * units as u64) {
        copy_units(copy.ptr(), os.ptr(), units - 1);
        SNAPSHOT.store(copy.into_ptr());
    }
}

twin! {
    /// `char *getenv(const char *name)`: the twin reads the OS state's
    /// narrow table, a copy of the environment at startup (D676, D888).
    getenv, _o_getenv => getenv_in(name: GuestPtr<u8>) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_wgetenv(const wchar_t *name)`: the twin reads the OS
    /// state's wide table, made from the process environment on first use
    /// (D676 item 3, r3 `osenv-getenv-*`).
    _wgetenv, _o__wgetenv => getenv_in(name: GuestPtr<u16>) -> GuestPtr<u16>
}

twin! {
    /// `errno_t getenv_s(size_t *required, char *buffer, size_t size, const
    /// char *name)`: the twin reads the OS state's table (D888).
    getenv_s, _o_getenv_s => getenv_s_in(required: GuestPtr<usize>, buffer: GuestPtr<u8>, size: usize, name: GuestPtr<u8>) -> i32
}

twin! {
    /// `errno_t _wgetenv_s(size_t *required, wchar_t *buffer, size_t size,
    /// const wchar_t *name)` (M10, D780): `getenv_s` in UTF-16 units;
    /// `required` and `size` count wide characters (Learn). The twin reads
    /// the OS state's table (D888).
    _wgetenv_s, _o__wgetenv_s => getenv_s_in(required: GuestPtr<usize>, buffer: GuestPtr<u16>, size: usize, name: GuestPtr<u16>) -> i32
}

twin! {
    /// `errno_t _dupenv_s(char **buffer, size_t *numberOfElements, const
    /// char *varname)`: the twin reads the OS state's table (D888).
    _dupenv_s, _o__dupenv_s => dupenv_s_in(buffer: GuestPtr<GuestPtr<u8>>, count: GuestPtr<usize>, name: GuestPtr<u8>) -> i32
}

twin! {
    /// `errno_t _wdupenv_s(wchar_t **buffer, size_t *numberOfElements, const
    /// wchar_t *varname)`: the twin reads the OS state's table (D888).
    _wdupenv_s, _o__wdupenv_s => dupenv_s_in(buffer: GuestPtr<GuestPtr<u16>>, count: GuestPtr<usize>, name: GuestPtr<u16>) -> i32
}

// ------------------------------------------------------------ initializers

/// `void _initterm(_PVFV *first, _PVFV *last)`: see [`initterm::run`].
#[unsafe(no_mangle)]
pub extern "C" fn _initterm(first: GuestPtr<FnPtr<Initializer>>, last: GuestPtr<FnPtr<Initializer>>) {
    initterm::run(first, last);
}

/// `int _initterm_e(_PIFV *first, _PIFV *last)`: stops at the first
/// non-zero result and returns it.
#[unsafe(no_mangle)]
pub extern "C" fn _initterm_e(first: GuestPtr<FnPtr<InitializerE>>, last: GuestPtr<FnPtr<InitializerE>>) -> i32 {
    initterm::run_e(first, last)
}

// --------------------------------------------------------- onexit tables

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 12, no_padding)]
    /// `_onexit_table_t` (`corecrt_startup.h`): the functions from `first` to
    /// `last`, in a block of `malloc`'s that ends at `end`. Its owner, a DLL's
    /// startup code or this one, keeps the structure.
    #[repr(C)]
    #[derive(Clone, Copy, PartialEq)]
    pub struct OnexitTable {
        first: GuestPtr<FnPtr<Initializer>> = 0 | 0,
        last: GuestPtr<FnPtr<Initializer>> = 8 | 4,
        end: GuestPtr<FnPtr<Initializer>> = 16 | 8,
    }
}

impl OnexitTable {
    /// Nothing registered, and no block.
    const EMPTY: OnexitTable = OnexitTable { first: GuestPtr::null(), last: GuestPtr::null(), end: GuestPtr::null() };
}

/// A table of this DLL's own.
pub struct OwnTable {
    first: Atomic<GuestPtr<FnPtr<Initializer>>>,
    _last: Atomic<GuestPtr<FnPtr<Initializer>>>,
    _end: Atomic<GuestPtr<FnPtr<Initializer>>>,
}

/// What `exit` runs, and what `quick_exit` does.
pub static ATEXIT: OwnTable = OwnTable::new();
pub static AT_QUICK_EXIT: OwnTable = OwnTable::new();

impl OwnTable {
    const fn new() -> OwnTable {
        OwnTable { first: Atomic::zero(), _last: Atomic::zero(), _end: Atomic::zero() }
    }

    fn ptr(&'static self) -> GuestPtr<OnexitTable> {
        self.first.ptr().cast()
    }

    /// Run what is registered: see [`run_table`].
    pub fn run(&'static self) {
        run_table(self.ptr());
    }
}

/// Held while a table is changed and while its functions run, as Windows does:
/// a second thread's `atexit`, `exit` and `_exit` wait (native run C8, D1463).
/// A function that is run may do all of them.
static TABLES_LOCK: CriticalSectionStorage = CriticalSectionStorage::new();

/// Run `f` with [`TABLES_LOCK`].
pub fn holding_tables<R>(f: impl FnOnce() -> R) -> R {
    holding(&TABLES_LOCK, f)
}

/// `int _initialize_onexit_table(_onexit_table_t *table)`
#[unsafe(no_mangle)]
pub extern "C" fn _initialize_onexit_table(table: GuestPtr<OnexitTable>) -> i32 {
    if table.is_null() {
        return -1;
    }
    if field!(table, OnexitTable.first).read() == field!(table, OnexitTable.end).read() {
        table.write(OnexitTable::EMPTY);
    }
    0
}

/// Append `f` to `table`, with the `ENOMEM` of a failure in `st` (D154). A
/// NULL table is -1 and sets no `errno`.
fn register_onexit_in(st: State, table: GuestPtr<OnexitTable>, f: FnPtr<Initializer>) -> i32 {
    if table.is_null() { -1 } else { holding_tables(|| append(st, table, f)) }
}

/// [`register_onexit_in`]'s work, with the tables held.
fn append(st: State, table: GuestPtr<OnexitTable>, f: FnPtr<Initializer>) -> i32 {
    loop {
        let now = table.read();
        if now.last != now.end {
            now.last.write(f);
            field!(table, OnexitTable.last).write(now.last.add(1));
            return 0;
        }
        let count = now.last.count_from(now.first);
        let room = (count * 2).max(32);
        let Some(grown) = Block::new(st, room) else { return -1 };
        // The allocation may have run the program's new handler, which may have
        // registered a function itself.
        if table.read() != now {
            continue;
        }
        for i in 0..count {
            grown.ptr().add(i).write(now.first.add(i).read());
        }
        let first = grown.into_raw();
        table.write(OnexitTable { first, last: first.add(count), end: first.add(room) });
        heap::release(now.first.cast());
    }
}

twin! {
    /// `int _register_onexit_function(_onexit_table_t *table, _onexit_t f)`:
    /// see [`register_onexit_in`]; the twin's errors are the OS state's (D886).
    _register_onexit_function, _o__register_onexit_function => register_onexit_in(table: GuestPtr<OnexitTable>, f: FnPtr<Initializer>) -> i32
}

/// Run the functions of `table`, last registered first, and give its block
/// back. Each leaves the table before it runs, so one that runs the table again
/// (`exit`, `_cexit`) runs the others, and one that registers another function
/// has it run next (native run C8, D1463).
fn run_table(table: GuestPtr<OnexitTable>) {
    holding_tables(|| {
        loop {
            let now = table.read();
            if now.last.count_from(now.first) == 0 {
                table.write(OnexitTable::EMPTY);
                heap::release(now.first.cast());
                return;
            }
            let last = now.last.sub(1);
            let f = last.read();
            field!(table, OnexitTable.last).write(last);
            if let Some(f) = f.get() {
                f.call(());
            }
        }
    });
}

/// `int _execute_onexit_table(_onexit_table_t *table)`: see [`run_table`].
#[unsafe(no_mangle)]
pub extern "C" fn _execute_onexit_table(table: GuestPtr<OnexitTable>) -> i32 {
    if table.is_null() {
        return -1;
    }
    run_table(table);
    0
}

fn crt_atexit_in(st: State, f: FnPtr<Initializer>) -> i32 {
    register_onexit_in(st, ATEXIT.ptr(), f)
}

twin! {
    /// `int _crt_atexit(_PVFV f)`: the one table `exit` runs for both CRT
    /// states (D888); the twin's growth reports in the OS `errno` (D886).
    _crt_atexit, _o__crt_atexit => crt_atexit_in(f: FnPtr<Initializer>) -> i32
}

/// `int _crt_at_quick_exit(_PVFV f)`
#[unsafe(no_mangle)]
pub extern "C" fn _crt_at_quick_exit(f: FnPtr<Initializer>) -> i32 {
    register_onexit_in(State::App, AT_QUICK_EXIT.ptr(), f)
}

/// `_tls_callback_type`: an image's TLS callback.
pub type TlsCallback = extern "system" fn(HModule, u32, GuestPtr<c_void>);

/// The executable's TLS callback, which destroys the thread's objects.
static TLS_EXIT_CALLBACK: Atomic<FnPtr<TlsCallback>> = Atomic::zero();

/// `void _register_thread_local_exe_atexit_callback(_tls_callback_type cb)`:
/// what `exit` calls first, as `cb(NULL, DLL_PROCESS_DETACH, NULL)`.
#[unsafe(no_mangle)]
pub extern "C" fn _register_thread_local_exe_atexit_callback(callback: FnPtr<TlsCallback>) {
    TLS_EXIT_CALLBACK.store(callback);
}

/// Call the executable's TLS callback, which each `_cexit` does again (native run C12).
pub fn run_tls_callback() {
    if let Some(callback) = TLS_EXIT_CALLBACK.load().get() {
        callback.call((HModule::NULL, crate::DLL_PROCESS_DETACH, GuestPtr::null()));
    }
}

twin! {
    /// `int _putenv(const char *envstring)`: the twin changes the OS
    /// state's tables and the process environment (D888).
    _putenv, _o__putenv => putenv_in(text: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wputenv(const wchar_t *envstring)`: the twin changes the OS
    /// state's tables and the process environment (D888).
    _wputenv, _o__wputenv => putenv_in(text: GuestPtr<u16>) -> i32
}

twin! {
    /// `errno_t _putenv_s(const char *varname, const char *value_string)`:
    /// the twin changes the OS state's tables and the process environment
    /// (D888).
    _putenv_s, _o__putenv_s => putenv_s_in(name: GuestPtr<u8>, value: GuestPtr<u8>) -> i32
}

twin! {
    /// `errno_t _wputenv_s(const wchar_t *varname, const wchar_t
    /// *value_string)`: the twin changes the OS state's tables and the
    /// process environment (D888).
    _wputenv_s, _o__wputenv_s => putenv_s_in(name: GuestPtr<u16>, value: GuestPtr<u16>) -> i32
}

// ------------------------------------------------------------- _searchenv

/// [`searchenv_s_at`] over the variable `var` of `st`'s own environment table
/// (D888), so the twin sees the OS state's.
fn searchenv_s_in<U: EnvUnit + NameUnit>(
    st: State,
    file: GuestPtr<U>,
    var: GuestPtr<U>,
    path: GuestPtr<U>,
    size: usize,
) -> i32 {
    let value = || if var.is_null() { Ok(None) } else { value_copy(st, var) };
    searchenv_s_at(st, file, value, path, size)
}

twin! {
    /// `errno_t _searchenv_s(const char *filename, const char *varname, char
    /// *pathname, size_t numberOfElements)`: see [`searchenv_s_at`].
    _searchenv_s, _o__searchenv_s => searchenv_s_in(file: GuestPtr<u8>, var: GuestPtr<u8>, path: GuestPtr<u8>, size: usize) -> i32
}

twin! {
    /// `errno_t _wsearchenv_s(const wchar_t *filename, const wchar_t
    /// *varname, wchar_t *pathname, size_t numberOfElements)`
    _wsearchenv_s, _o__wsearchenv_s => searchenv_s_in(file: GuestPtr<u16>, var: GuestPtr<u16>, path: GuestPtr<u16>, size: usize) -> i32
}

/// `_searchenv` and `_wsearchenv` (D893, Learn "_searchenv, _wsearchenv"):
/// the `_s` form into a buffer the caller sized `_MAX_PATH` (260).
fn searchenv_in<U: EnvUnit + NameUnit>(st: State, file: GuestPtr<U>, var: GuestPtr<U>, path: GuestPtr<U>) {
    searchenv_s_in(st, file, var, path, MAX_PATH);
}

twin! {
    /// `void _searchenv(const char *filename, const char *varname, char
    /// *pathname)`: see [`searchenv_in`].
    _searchenv, _o__searchenv => searchenv_in(file: GuestPtr<u8>, var: GuestPtr<u8>, path: GuestPtr<u8>)
}

twin! {
    /// `void _wsearchenv(const wchar_t *filename, const wchar_t *varname,
    /// wchar_t *pathname)`
    _wsearchenv, _o__wsearchenv => searchenv_in(file: GuestPtr<u16>, var: GuestPtr<u16>, path: GuestPtr<u16>)
}
