//! What a program's startup code asks of msvcrt before `main` (D118,
//! D119): `__set_app_type`, `__getmainargs` and the data it reads and
//! writes, `__initenv`, `__argv`, `_acmdln` and `_commode`, and
//! `_initterm`, which runs the image's initializers.
//!
//! The narrow environment is msvcrt's own copy, built at process attach
//! from the OS environment without its `=C:`-style entries, as ucrtbase's
//! (D104) but in msvcrt's own storage (D115). argv is built from
//! `GetCommandLineA` by `crt::argv` on the first `__getmainargs`.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use crt::argv::{self, ArgSink};
use guest_common::ptr;

use crate::heap;
use crate::imports::{FreeEnvironmentStringsW, GetCommandLineA, GetEnvironmentStringsW, WideCharToMultiByte};

const CP_ACP: u32 = 0;

/// `__initenv` (`char **`): the environment `main` received. msvcrt does
/// not set it; the program's startup code stores `envp` here after
/// `__getmainargs`.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __initenv: AtomicU64 = AtomicU64::new(0);

/// `_commode` (`int`): the default commit mode of new streams, 0 (no
/// `_IOCOMMIT`). Startup code may overwrite it.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _commode: AtomicI32 = AtomicI32::new(0);

/// `__argv` (`char **`): the argv table, NULL until `__getmainargs`
/// builds it, as on Windows, whose msvcrt builds argv there too.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __argv: AtomicU64 = AtomicU64::new(0);

/// `_acmdln` (`char *`): the command line, `GetCommandLineA`'s string
/// itself, stored at process attach as Windows' msvcrt does.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _acmdln: AtomicU64 = AtomicU64::new(0);

/// `_UNKNOWN_APP` until the startup code says `_CONSOLE_APP` (1) or
/// `_GUI_APP` (2).
static APP_TYPE: AtomicI32 = AtomicI32::new(0);
/// `_startupinfo.newmode`, kept for `malloc`'s new-handler mode.
static NEW_MODE: AtomicI32 = AtomicI32::new(0);

static ARGC: AtomicI32 = AtomicI32::new(0);
static ARGV: AtomicU64 = AtomicU64::new(0);
static ENVIRON: AtomicU64 = AtomicU64::new(0);

/// The app type `__set_app_type` stored.
pub fn app_type() -> i32 {
    APP_TYPE.load(Ordering::Relaxed)
}

/// The new-handler mode the startup code asked for.
pub fn new_mode() -> i32 {
    NEW_MODE.load(Ordering::Relaxed)
}

/// `void __set_app_type(int type)`
#[unsafe(no_mangle)]
pub extern "C" fn __set_app_type(kind: i32) {
    APP_TYPE.store(kind, Ordering::Relaxed);
}

// ------------------------------------------------------------------ argv

#[derive(Default)]
struct Count {
    args: u64,
    bytes: u64,
}

impl ArgSink for Count {
    fn unit(&mut self, _c: u32) {
        self.bytes += 1;
    }
    fn end(&mut self) {
        self.args += 1;
        self.bytes += 1;
    }
}

struct Fill {
    table: u64,
    pos: u64,
    start: u64,
    index: u64,
}

impl ArgSink for Fill {
    fn unit(&mut self, c: u32) {
        ptr::write_u8(self.pos, c as u8);
        self.pos += 1;
    }
    fn end(&mut self) {
        self.unit(0);
        ptr::write_u64(self.table + 8 * self.index, self.start);
        self.index += 1;
        self.start = self.pos;
    }
}

/// Split `GetCommandLineA` into one block: the NULL-terminated pointer
/// table, then the strings. Returns (argc, table).
fn build_argv() -> Option<(u64, u64)> {
    let line = GetCommandLineA();
    let at = |i: usize| u32::from(ptr::read_u8(line + i as u64));
    let mut count = Count::default();
    argv::split(at, &mut count);
    let table_size = 8 * (count.args + 1);
    let block = heap::alloc(table_size + count.bytes, false);
    if block == 0 {
        return None;
    }
    let mut fill = Fill { table: block, pos: block + table_size, start: block + table_size, index: 0 };
    argv::split(at, &mut fill);
    ptr::write_u64(block + 8 * count.args, 0);
    Some((count.args, block))
}

/// argv, built once; a thread that loses the race frees its copy.
fn argv_table() -> Option<u64> {
    let have = ARGV.load(Ordering::Acquire);
    if have != 0 {
        return Some(have);
    }
    let (argc, table) = build_argv()?;
    // Every racer parses the same command line, so argc can go first.
    ARGC.store(argc as i32, Ordering::Release);
    match ARGV.compare_exchange(0, table, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Some(table),
        Err(other) => {
            heap::release(table);
            Some(other)
        }
    }
}

/// `int __getmainargs(int *argc, char ***argv, char ***envp, int
/// doWildCard, _startupinfo *startinfo)`: 0, or -1 when argv cannot be
/// allocated. `doWildCard` is accepted; wildcard expansion is not done
/// yet (Task 19), so the arguments are always unexpanded.
#[unsafe(no_mangle)]
pub extern "C" fn __getmainargs(pargc: u64, pargv: u64, penvp: u64, _do_wildcard: i32, startinfo: u64) -> i32 {
    let built = argv_table();
    if let Some(table) = built {
        __argv.store(table, Ordering::Release);
    }
    ptr::write_u32(pargc, ARGC.load(Ordering::Acquire) as u32);
    ptr::write_u64(pargv, built.unwrap_or(0));
    ptr::write_u64(penvp, ENVIRON.load(Ordering::Acquire));
    if built.is_none() {
        return -1;
    }
    if startinfo != 0 {
        let mode = ptr::read_u32(startinfo) as i32;
        if mode != 0 {
            NEW_MODE.store(mode, Ordering::Relaxed);
        }
    }
    0
}

// ------------------------------------------------------------ initializers

/// `void _initterm(_PVFV *first, _PVFV *last)`: each non-NULL entry of
/// `first..last`, in order.
#[unsafe(no_mangle)]
pub extern "C" fn _initterm(first: u64, last: u64) {
    let mut p = first;
    while p < last {
        let f = ptr::read_u64(p);
        if f != 0 {
            ptr::call0(f);
        }
        p += 8;
    }
}

// ----------------------------------------------------------- environment

/// Free a NULL-terminated table of separately allocated strings.
fn free_table(table: u64) {
    let mut k = 0;
    loop {
        let s = ptr::read_u64(table + 8 * k);
        if s == 0 {
            break;
        }
        heap::release(s);
        k += 1;
    }
    heap::release(table);
}

/// Each string of the OS environment block, without the entries that
/// start with `=`.
fn for_each_os_string(block: u64, mut f: impl FnMut(u64) -> bool) -> bool {
    let mut p = block;
    loop {
        let n = ptr::wcslen(p);
        if n == 0 {
            return true;
        }
        if ptr::read_u16(p) != u16::from(b'=') && !f(p) {
            return false;
        }
        p += 2 * (n as u64 + 1);
    }
}

/// The narrow environment copy: a zeroed table, so it is NULL-terminated
/// and can be freed at any point while it is filled.
fn build_environment() -> Option<u64> {
    let block = GetEnvironmentStringsW();
    if block == 0 {
        return None;
    }
    let mut n = 0u64;
    for_each_os_string(block, |_| {
        n += 1;
        true
    });
    let table = heap::alloc(8 * (n + 1), true);
    if table == 0 {
        FreeEnvironmentStringsW(block);
        return None;
    }
    let mut i = 0u64;
    let ok = for_each_os_string(block, |s| {
        let size = WideCharToMultiByte(CP_ACP, 0, s, -1, 0, 0, 0, 0);
        let copy = if size > 0 { heap::alloc(size as u64, false) } else { 0 };
        if copy == 0 {
            return false;
        }
        WideCharToMultiByte(CP_ACP, 0, s, -1, copy, size, 0, 0);
        ptr::write_u64(table + 8 * i, copy);
        i += 1;
        true
    });
    FreeEnvironmentStringsW(block);
    if !ok {
        free_table(table);
        return None;
    }
    Some(table)
}

/// Called from `DLL_PROCESS_ATTACH`, last; false when the environment
/// copy cannot be made.
pub fn init() -> bool {
    _acmdln.store(GetCommandLineA(), Ordering::Relaxed);
    match build_environment() {
        Some(t) => {
            ENVIRON.store(t, Ordering::Release);
            true
        }
        None => false,
    }
}
