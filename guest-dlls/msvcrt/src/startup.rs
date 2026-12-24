//! What a program's startup code asks of msvcrt before `main` (D118,
//! D119): `__set_app_type`, `__getmainargs` and the data it reads and
//! writes, `__initenv`, `__argv`, `_acmdln` and `_commode`, and
//! `_initterm`, which runs the image's initializers; and the environment:
//! `_environ`, `getenv` and `_putenv`.
//!
//! The narrow environment is msvcrt's own copy, built at process attach
//! from the OS environment without its `=C:`-style entries, as ucrtbase's
//! (D104) but in msvcrt's own storage (D115). argv is built from
//! `GetCommandLineA` by `crt::argv` on the first `__getmainargs`.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use nt_types::Ptr;

use crt::argv::{self, ArgSink};
use guest_common::ptr::{self, GuestPtr, PTR_BYTES};
use guest_common::sync::AtomicPointer;

use crate::errno::{self, EINVAL, ENOMEM};
use crate::heap;
use crate::imports::{
    FreeEnvironmentStringsW, GetCommandLineA, GetEnvironmentStringsW, MultiByteToWideChar, SetEnvironmentVariableW,
    WideCharToMultiByte,
};
use crate::lock;

const CP_ACP: u32 = 0;

/// `__initenv` (`char **`): the environment `main` received. msvcrt does
/// not set it; the program's startup code stores `envp` here after
/// `__getmainargs`.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __initenv: AtomicPointer = AtomicPointer::new(0);

/// `_commode` (`int`): the default commit mode of new streams, 0 (no
/// `_IOCOMMIT`). Startup code may overwrite it.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _commode: AtomicI32 = AtomicI32::new(0);

/// `__argv` (`char **`): the argv table, NULL until `__getmainargs`
/// builds it, as on Windows, whose msvcrt builds argv there too.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __argv: AtomicPointer = AtomicPointer::new(0);

/// `_acmdln` (`char *`): the command line, `GetCommandLineA`'s string
/// itself, stored at process attach as Windows' msvcrt does.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _acmdln: AtomicPointer = AtomicPointer::new(0);

/// `_UNKNOWN_APP` until the startup code says `_CONSOLE_APP` (1) or
/// `_GUI_APP` (2).
static APP_TYPE: AtomicI32 = AtomicI32::new(0);
/// `_startupinfo.newmode`, kept for `malloc`'s new-handler mode.
static NEW_MODE: AtomicI32 = AtomicI32::new(0);

static ARGC: AtomicI32 = AtomicI32::new(0);
static ARGV: AtomicU64 = AtomicU64::new(0);

/// `_environ` (`char **`): the environment table, `NAME=value` strings,
/// NULL-terminated. `_putenv` replaces the table; the one built at attach
/// (which `__getmainargs` hands to `main`) and its strings stay valid.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _environ: AtomicPointer = AtomicPointer::new(0);
/// The table built at process attach.
static INITIAL_ENVIRON: AtomicU64 = AtomicU64::new(0);
/// `_ENV_LOCK`, the lock-table entry around the environment.
const ENV_LOCK: i32 = 7;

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

/// Entry `k` of the NULL-terminated pointer table at `table` (`argv`,
/// `environ`).
fn table_slot(table: u64, k: u64) -> GuestPtr<Ptr> {
    GuestPtr::new(table).add(k as usize)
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
        table_slot(self.table, self.index).write(nt_types::narrow(self.start));
        self.index += 1;
        self.start = self.pos;
    }
}

/// Split `GetCommandLineA` into one block: the NULL-terminated pointer
/// table, then the strings. Returns (argc, table).
fn build_argv() -> Option<(u64, u64)> {
    let line = GetCommandLineA();
    let at = |i: usize| u32::from(GuestPtr::<u8>::new(line).add(i).read());
    let mut count = Count::default();
    argv::split(at, &mut count);
    let table_size = PTR_BYTES * (count.args + 1);
    let block = heap::alloc(table_size + count.bytes, false);
    if block == 0 {
        return None;
    }
    let mut fill = Fill { table: block, pos: block + table_size, start: block + table_size, index: 0 };
    argv::split(at, &mut fill);
    table_slot(block, count.args).write(0);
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
pub extern "C" fn __getmainargs(pargc: Ptr, pargv: Ptr, penvp: Ptr, _do_wildcard: i32, startinfo: Ptr) -> i32 {
    let pargc = nt_types::wide(pargc);
    let pargv = nt_types::wide(pargv);
    let penvp = nt_types::wide(penvp);
    let startinfo = nt_types::wide(startinfo);
    let built = argv_table();
    if let Some(table) = built {
        __argv.store(table, Ordering::Release);
    }
    ptr::write_u32(pargc, ARGC.load(Ordering::Acquire) as u32);
    ptr::write_ptr(pargv, built.unwrap_or(0));
    ptr::write_ptr(penvp, INITIAL_ENVIRON.load(Ordering::Acquire));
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

/// Free a NULL-terminated table of separately allocated strings.
fn free_table(table: u64) {
    let mut k = 0;
    loop {
        let s = table_slot(table, k).read();
        if s == 0 {
            break;
        }
        heap::release(nt_types::wide(s));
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
    let table = heap::alloc(PTR_BYTES * (n + 1), true);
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
        table_slot(table, i).write(nt_types::narrow(copy));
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
            INITIAL_ENVIRON.store(t, Ordering::Release);
            _environ.store(t, Ordering::Release);
            true
        }
        None => false,
    }
}

/// The index in `table` of the entry for `name` (`len` bytes, no `=`),
/// compared without ASCII case, or the number of entries if none.
fn find(table: u64, name: u64, len: u64) -> (u64, bool) {
    let mut k = 0;
    loop {
        let entry = table_slot(table, k).read();
        if entry == 0 {
            return (k, false);
        }
        let (e, n) = (GuestPtr::<u8>::new(nt_types::wide(entry)), GuestPtr::<u8>::new(name));
        let same = (0..len as usize).all(|i| e.add(i).read().eq_ignore_ascii_case(&n.add(i).read()));
        if same && e.add(len as usize).read() == b'=' {
            return (k, true);
        }
        k += 1;
    }
}

/// `char *getenv(const char *name)`: the value in msvcrt's copy, the
/// name compared without ASCII case; NULL if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn getenv(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        errno::set(EINVAL);
        return 0;
    }
    let len = ptr::strlen(name) as u64;
    lock::_lock(ENV_LOCK);
    let table = _environ.load(Ordering::Acquire);
    let r = match find(table, name, len) {
        (k, true) if table != 0 => table_slot(table, k).read() + nt_types::narrow(len) + 1,
        _ => 0,
    };
    lock::_unlock(ENV_LOCK);
    nt_types::wide(r)
}

/// Whether `s` is one of the strings of the table built at attach.
fn initial_string(s: u64) -> bool {
    let initial = INITIAL_ENVIRON.load(Ordering::Acquire);
    (0..).map(|k| table_slot(initial, k).read()).take_while(|&e| e != 0).any(|e| e == nt_types::narrow(s))
}

/// Set (or with an empty value, remove) the OS variable `NAME=value` at
/// `entry`, whose name is `len` bytes.
fn set_os_variable(entry: u64, len: u64) {
    let n = MultiByteToWideChar(CP_ACP, 0, entry, -1, 0, 0);
    if n <= 0 {
        return;
    }
    let w = heap::alloc(2 * n as u64, false);
    if w == 0 {
        return;
    }
    MultiByteToWideChar(CP_ACP, 0, entry, -1, w, n);
    GuestPtr::<u16>::new(w).add(len as usize).write(0);
    let value = w + 2 * (len + 1);
    SetEnvironmentVariableW(w, if ptr::read_u16(value) == 0 { 0 } else { value });
    heap::release(w);
}

/// `int _putenv(const char *envstring)`: `NAME=value` sets the variable
/// in msvcrt's copy and the OS environment; `NAME=` removes it. 0, or -1
/// for a string without a name or an `=`, or when memory runs out.
#[unsafe(no_mangle)]
pub extern "C" fn _putenv(text: Ptr) -> i32 {
    let text = nt_types::wide(text);
    if text == 0 {
        errno::set(EINVAL);
        return -1;
    }
    let n = ptr::strlen(text) as u64;
    let chars = GuestPtr::<u8>::new(text);
    let Some(len) = (0..n).find(|&i| chars.add(i as usize).read() == b'=').filter(|&i| i > 0) else { return -1 };
    let remove = len + 1 == n;
    let copy = if remove { 0 } else { heap::alloc(n + 1, false) };
    if !remove {
        if copy == 0 {
            errno::set(ENOMEM);
            return -1;
        }
        ptr::copy(copy, text, n + 1);
    }
    lock::_lock(ENV_LOCK);
    let old = _environ.load(Ordering::Acquire);
    let (k, found) = find(old, text, len);
    let count = (k..).take_while(|&i| table_slot(old, i).read() != 0).count() as u64 + k;
    // A new table each time, so the one at attach stays as main saw it.
    let size = count + if found || remove { 1 } else { 2 };
    let table = heap::alloc(PTR_BYTES * size, true);
    if table == 0 {
        lock::_unlock(ENV_LOCK);
        heap::release(copy);
        errno::set(ENOMEM);
        return -1;
    }
    let mut j = 0;
    for i in 0..count {
        let e = table_slot(old, i).read();
        if found && i == k {
            if !initial_string(nt_types::wide(e)) {
                heap::release(nt_types::wide(e));
            }
            if remove {
                continue;
            }
            table_slot(table, j).write(nt_types::narrow(copy));
        } else {
            table_slot(table, j).write(e);
        }
        j += 1;
    }
    if !found && !remove {
        table_slot(table, j).write(nt_types::narrow(copy));
    }
    _environ.store(table, Ordering::Release);
    if old != INITIAL_ENVIRON.load(Ordering::Acquire) {
        heap::release(old);
    }
    lock::_unlock(ENV_LOCK);
    set_os_variable(text, len);
    0
}
