//! What an image's startup code asks of the CRT before `main` (D104):
//! argv, the environment copies, the initializer tables, the app type and
//! the default modes, and the onexit tables `exit` runs.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use guest_common::ptr::PTR_BYTES;
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;

use crt::abi::OnexitTable;
use crt::argv::{self, ArgSink};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::Win32FindDataW;

use crate::errno::{self, EINVAL, ENOMEM, ERANGE};
use crate::heap;
use crate::imports::{
    FindClose, FindFirstFileW, FindNextFileW, FreeEnvironmentStringsW, GetCommandLineA, GetCommandLineW,
    GetEnvironmentStringsW, WideCharToMultiByte,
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

/// Entry `k` of the NULL-terminated pointer table at `table` (`argv`,
/// `environ`).
pub(crate) fn table_slot(table: u64, k: u64) -> Slot {
    Slot(table + PTR_BYTES * k)
}

/// One pointer of a table a program can see: as wide as its own (D1150).
#[derive(Clone, Copy)]
pub(crate) struct Slot(u64);

impl Slot {
    pub(crate) fn read(self) -> u64 {
        ptr::read_ptr(self.0)
    }

    pub(crate) fn write(self, v: u64) {
        ptr::write_ptr(self.0, v);
    }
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

#[derive(Default)]
struct Count {
    args: usize,
    units: usize,
}

impl ArgSink for Count {
    fn unit(&mut self, _c: u32) {
        self.units += 1;
    }
    fn end(&mut self) {
        self.args += 1;
        self.units += 1;
    }
}

struct Fill {
    table: u64,
    pos: u64,
    start: u64,
    index: u64,
    unit: u64,
}

impl ArgSink for Fill {
    fn unit(&mut self, c: u32) {
        if self.unit == 2 {
            ptr::write_u16(self.pos, c as u16)
        } else {
            ptr::write_u8(self.pos, c as u8)
        }
        self.pos += self.unit;
    }
    fn end(&mut self) {
        self.unit(0);
        table_slot(self.table, self.index).write(self.start);
        self.index += 1;
        self.start = self.pos;
    }
}

/// Split the command line at `line` (units of `unit` bytes) into one
/// block: the pointer table, then the strings. Returns (argc, table).
/// An allocation failure is `ENOMEM` in `st` (D154).
fn build_argv(st: errno::State, line: u64, unit: u64) -> Option<(usize, u64)> {
    let at = |i: usize| unit_at(line, i as u64, unit);
    let mut count = Count::default();
    argv::split(at, &mut count);
    let table_size = PTR_BYTES * (count.args as u64 + 1);
    let block = heap::alloc_in(st, table_size + unit * count.units as u64, false);
    if block == 0 {
        return None;
    }
    let mut fill = Fill { table: block, pos: block + table_size, start: block + table_size, index: 0, unit };
    argv::split(at, &mut fill);
    table_slot(block, count.args as u64).write(0);
    Some((count.args, block))
}

/// `_crt_argv_unexpanded_arguments`, `_crt_argv_expanded_arguments`.
const ARGV_UNEXPANDED: i32 = 1;
const ARGV_EXPANDED: i32 = 2;

/// A growable table of pointers on the heap; its growth fails with
/// `ENOMEM` in `st` (D154).
struct List {
    st: errno::State,
    p: u64,
    len: u64,
    cap: u64,
}

impl List {
    fn push(&mut self, v: u64) -> bool {
        if self.len == self.cap {
            let cap = (self.cap * 2).max(16);
            let p = if self.p == 0 {
                heap::alloc_in(self.st, PTR_BYTES * cap, false)
            } else {
                heap::realloc_in(self.st, self.p, PTR_BYTES * cap)
            };
            if p == 0 {
                return false;
            }
            self.p = p;
            self.cap = cap;
        }
        table_slot(self.p, self.len).write(v);
        self.len += 1;
        true
    }
}

/// Unit `i` of the string at `s` of `unit`-byte units.
fn unit_at(s: u64, i: u64, unit: u64) -> u32 {
    let i = i as usize;
    if unit == 2 {
        u32::from(GuestPtr::<u16>::new(s).add(i).read())
    } else {
        u32::from(GuestPtr::<u8>::new(s).add(i).read())
    }
}

fn has_wildcard(s: u64, unit: u64) -> bool {
    let mut i = 0;
    loop {
        match unit_at(s, i, unit) {
            0 => return false,
            0x2a | 0x3f => return true,
            _ => i += 1,
        }
    }
}

/// Case-insensitive (ASCII) order of two strings, for sorting matches.
fn less(a: u64, b: u64, unit: u64) -> bool {
    let f = |c: u32| if (0x41..=0x5a).contains(&c) { c + 0x20 } else { c };
    let mut i = 0;
    loop {
        let (x, y) = (f(unit_at(a, i, unit)), f(unit_at(b, i, unit)));
        if x != y || x == 0 {
            return x < y;
        }
        i += 1;
    }
}

/// Append to `out` the files matching the wildcard argument `arg`, each
/// with the pattern's directory part, sorted. Returns how many. A narrow
/// pattern is widened with the application locale's file code page, so
/// only the plain `_configure_narrow_argv` comes here with narrow units:
/// its OS-mode twin waits for the OS locale (D888).
fn matches(arg: u64, unit: u64, out: &mut List) -> Option<u64> {
    // A narrow pattern widens with the file code page of the calling
    // state's locale (D888, D890).
    let pattern = if unit == 2 { arg } else { crate::stdio::widen_in(out.st, arg) };
    if pattern == 0 {
        return None;
    }
    let n = ptr::wcslen(pattern) as u64;
    let units = GuestPtr::<u16>::new(pattern);
    let prefix =
        (0..n).rev().find(|&i| matches!(units.add(i as usize).read(), 0x5c | 0x2f | 0x3a)).map_or(0, |i| i + 1);
    let mut data = Win32FindDataW::default();
    let h = FindFirstFileW(pattern, ptr::addr_of(&mut data));
    let start = out.len;
    let mut ok = true;
    if h != u64::MAX {
        loop {
            let name = field!(GuestPtr::of(&mut data), Win32FindDataW.file_name).addr();
            let len = ptr::wcslen(name) as u64;
            let dot = ptr::read_u16(name) == 0x2e;
            let skip = dot && (len == 1 || (len == 2 && GuestPtr::<u16>::new(name).add(1).read() == 0x2e));
            if !skip {
                // The wide path: the pattern's directory, then the name.
                let wide = heap::alloc_in(out.st, 2 * (prefix + len + 1), false);
                if wide == 0 {
                    ok = false;
                    break;
                }
                ptr::copy(wide, pattern, 2 * prefix);
                ptr::copy(wide + 2 * prefix, name, 2 * (len + 1));
                let entry = if unit == 2 {
                    wide
                } else {
                    let size = WideCharToMultiByte(CP_ACP, 0, wide, -1, 0, 0, 0, 0);
                    let narrow = if size > 0 { heap::alloc_in(out.st, size as u64, false) } else { 0 };
                    if narrow != 0 {
                        WideCharToMultiByte(CP_ACP, 0, wide, -1, narrow, size, 0, 0);
                    }
                    heap::release(wide);
                    narrow
                };
                if entry == 0 || !out.push(entry) {
                    ok = false;
                    break;
                }
            }
            if FindNextFileW(h, ptr::addr_of(&mut data)) == 0 {
                break;
            }
        }
        FindClose(h);
    }
    if unit != 2 {
        heap::release(pattern);
    }
    // Insertion sort of this argument's matches.
    for i in start + 1..out.len {
        let v = table_slot(out.p, i).read();
        let mut j = i;
        while j > start && less(v, table_slot(out.p, j - 1).read(), unit) {
            table_slot(out.p, j).write(table_slot(out.p, j - 1).read());
            j -= 1;
        }
        table_slot(out.p, j).write(v);
    }
    ok.then_some(out.len - start)
}

/// `_crt_argv_expanded_arguments`: each argument after the program name
/// with `*` or `?` becomes the files it matches (sorted, with its
/// directory part), or stays as it is if none match ("Expanding wildcard
/// arguments", Microsoft Learn).
fn expand(st: errno::State, argc: usize, table: u64, unit: u64) -> Option<(usize, u64)> {
    if !(1..argc).any(|i| has_wildcard(table_slot(table, i as u64).read(), unit)) {
        return Some((argc, table));
    }
    let mut out = List { st, p: 0, len: 0, cap: 0 };
    for i in 0..argc {
        let arg = table_slot(table, i as u64).read();
        let found = if i > 0 && has_wildcard(arg, unit) { matches(arg, unit, &mut out)? } else { 0 };
        if found == 0 && !out.push(arg) {
            return None;
        }
    }
    if !out.push(0) {
        return None;
    }
    // The original strings stay in use; only the old table could go, and
    // it shares their block, so it is kept.
    Some((out.len as usize - 1, out.p))
}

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

/// The wide path in a block of its own, or 0.
fn module_path() -> u64 {
    let mut size = 260u32;
    loop {
        let block = heap::alloc_in(errno::State::App, 2 * u64::from(size), true);
        if block == 0 {
            return 0;
        }
        let n = crate::imports::GetModuleFileNameW(0, block, size);
        if n == 0 {
            heap::release(block);
            return 0;
        }
        if n < size {
            return block;
        }
        heap::release(block);
        if size >= 32768 {
            return 0;
        }
        size *= 4;
    }
}

/// Store `value` in `slot` unless another thread did first; the slot's value.
fn publish_path(slot: &AtomicPointer, value: u64) -> u64 {
    match slot.compare_exchange(0, value, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => value,
        Err(other) => {
            heap::release(value);
            other
        }
    }
}

fn wpgmptr() -> u64 {
    let have = WPGMPTR.load(Ordering::Acquire);
    if have != 0 {
        return have;
    }
    let path = module_path();
    if path == 0 { 0 } else { publish_path(&WPGMPTR, path) }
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
    publish_path(&PGMPTR, copy)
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

/// The OS environment block's strings, without the `=C:`-style entries,
/// as (address, length in units) of each.
fn for_each_os_string(block: u64, mut f: impl FnMut(u64, usize) -> bool) -> bool {
    let mut p = block;
    loop {
        let n = ptr::wcslen(p);
        if n == 0 {
            return true;
        }
        if ptr::read_u16(p) != u16::from(b'=') && !f(p, n) {
            return false;
        }
        p += 2 * (n as u64 + 1);
    }
}

/// Build the narrow (`wide == false`) or wide copy of the environment: a
/// NULL-terminated table of separately allocated strings.
fn build_environment(wide: bool) -> Option<u64> {
    let block = GetEnvironmentStringsW();
    if block == 0 {
        return None;
    }
    let table = build_environment_from(block, wide);
    FreeEnvironmentStringsW(block);
    table
}

/// [`build_environment`] from the OS block `block`, which stays the
/// caller's.
fn build_environment_from(block: u64, wide: bool) -> Option<u64> {
    let mut n = 0u64;
    for_each_os_string(block, |_, _| {
        n += 1;
        true
    });
    let table = heap::alloc(PTR_BYTES * (n + 1), true);
    if table == 0 {
        return None;
    }
    let mut i = 0u64;
    let ok = for_each_os_string(block, |s, len| {
        let copy = if wide {
            let c = heap::alloc(2 * (len as u64 + 1), false);
            if c != 0 {
                ptr::copy(c, s, 2 * (len as u64 + 1));
            }
            c
        } else {
            let size = WideCharToMultiByte(CP_ACP, 0, s, -1, 0, 0, 0, 0);
            let c = if size > 0 { heap::alloc(size as u64, false) } else { 0 };
            if c != 0 {
                WideCharToMultiByte(CP_ACP, 0, s, -1, c, size, 0, 0);
            }
            c
        };
        if copy == 0 {
            return false;
        }
        table_slot(table, i).write(copy);
        i += 1;
        true
    });
    if !ok {
        for k in 0..i {
            heap::release(table_slot(table, k).read());
        }
        heap::release(table);
        return None;
    }
    Some(table)
}

fn initialize_environment(wide: bool) -> i32 {
    let slot = if wide { &WENVIRON } else { &ENVIRON };
    if slot.load(Ordering::Acquire) != 0 {
        return 0;
    }
    match build_environment(wide) {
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
fn env_slot(st: errno::State, wide: bool) -> &'static AtomicPointer {
    match (st, wide) {
        (errno::State::App, false) => &ENVIRON,
        (errno::State::App, true) => &WENVIRON,
        (errno::State::Os, false) => &OS_ENVIRON,
        (errno::State::Os, true) => &OS_WENVIRON,
    }
}

/// Make `st`'s table of the width if it is not there yet: 0, or -1.
fn initialize_environment_in(st: errno::State, wide: bool) -> i32 {
    match st {
        errno::State::App => initialize_environment(wide),
        errno::State::Os => {
            if table_of(st, wide) != 0 {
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

fn publish(slot: &AtomicPointer, table: Option<u64>) -> u64 {
    let Some(t) = table else { return slot.load(Ordering::Acquire) };
    match slot.compare_exchange(0, t, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => t,
        Err(theirs) => {
            let mut k = 0;
            while table_slot(t, k).read() != 0 {
                heap::release(table_slot(t, k).read());
                k += 1;
            }
            heap::release(t);
            theirs
        }
    }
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
            let built = if snapshot != 0 { build_environment_from(snapshot, false) } else { build_environment(false) };
            publish(&OS_ENVIRON, built)
        }
        (errno::State::Os, true) => {
            let t = OS_WENVIRON.load(Ordering::Acquire);
            if t != 0 {
                return t;
            }
            publish(&OS_WENVIRON, build_environment(true))
        }
    }
}

/// The value of the ASCII `name` in the environment table `table` of
/// `unit`-byte strings, compared without ASCII case; 0 if absent.
pub fn find_ascii(table: u64, name: &[u8], unit: u64) -> u64 {
    if table == 0 {
        return 0;
    }
    let get = |a: u64| -> u32 { if unit == 2 { u32::from(ptr::read_u16(a)) } else { u32::from(ptr::read_u8(a)) } };
    let len = name.len() as u64;
    let mut k = 0;
    loop {
        let entry = table_slot(table, k).read();
        if entry == 0 {
            return 0;
        }
        k += 1;
        let same = name.iter().enumerate().all(|(i, &c)| {
            let u = get(entry + unit * i as u64);
            u < 0x80 && (u as u8).eq_ignore_ascii_case(&c)
        });
        if same && get(entry + unit * len) == u32::from(b'=') {
            return entry + unit * (len + 1);
        }
    }
}

/// The value of `name` (`len` units of `unit` bytes, no `=`) in the
/// environment copy `table`, compared without ASCII case.
fn find(table: u64, name: u64, len: usize, unit: u64) -> u64 {
    if table == 0 {
        return 0;
    }
    let get = |a: u64| -> u32 { if unit == 2 { u32::from(ptr::read_u16(a)) } else { u32::from(ptr::read_u8(a)) } };
    let upper = |c: u32| if (u32::from(b'a')..=u32::from(b'z')).contains(&c) { c - 32 } else { c };
    let mut k = 0;
    loop {
        let entry = table_slot(table, k).read();
        if entry == 0 {
            return 0;
        }
        k += 1;
        let same = (0..len as u64).all(|i| upper(get(entry + unit * i)) == upper(get(name + unit * i)));
        if same && get(entry + unit * len as u64) == u32::from(b'=') {
            return entry + unit * (len as u64 + 1);
        }
    }
}

/// The value of `name` in `st`'s table of the width (D888: the OS state
/// reads its own, r1 `env-after-app-putenv`, `env-after-os-putenv`).
fn getenv_impl(st: errno::State, name: u64, wide: bool) -> u64 {
    if name == 0 {
        return invalid::fail_in(st, 0);
    }
    initialize_environment_in(st, wide);
    let len = if wide { ptr::wcslen(name) } else { ptr::strlen(name) };
    find(env_slot(st, wide).load(Ordering::Acquire), name, len, if wide { 2 } else { 1 })
}

/// `getenv` in `st`: its narrow table (the OS state's `_tzset` reads `TZ`
/// there, D888).
pub fn getenv_in(st: errno::State, name: u64) -> u64 {
    getenv_impl(st, name, false)
}

pub(crate) fn wgetenv_in(st: errno::State, name: u64) -> u64 {
    getenv_impl(st, name, true)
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

fn getenv_s_impl(st: errno::State, required: u64, buffer: u64, size: u64, name: u64, wide: bool) -> i32 {
    if required == 0 || name == 0 || (buffer == 0 && size != 0) {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_ptr(required, 0);
    if buffer != 0 && size > 0 {
        if wide { ptr::write_u16(buffer, 0) } else { ptr::write_u8(buffer, 0) }
    }
    let v = getenv_impl(st, name, wide);
    if v == 0 {
        return 0;
    }
    let unit = if wide { 2 } else { 1 };
    let need = if wide { ptr::wcslen(v) } else { ptr::strlen(v) } as u64 + 1;
    ptr::write_ptr(required, need);
    if buffer == 0 {
        return 0;
    }
    if size < need {
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    ptr::copy(buffer, v, need * unit);
    0
}

fn getenv_s_in(st: errno::State, required: u64, buffer: u64, size: u64, name: u64) -> i32 {
    getenv_s_impl(st, required, buffer, size, name, false)
}

fn wgetenv_s_in(st: errno::State, required: u64, buffer: u64, size: u64, name: u64) -> i32 {
    getenv_s_impl(st, required, buffer, size, name, true)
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

/// Build an updated pointer table without publishing until both encodings are
/// ready. Unchanged strings retain their allocation; replaced strings are freed
/// only after publication. getenv/putenv require caller synchronization (Learn).
fn update_environment(st: errno::State, old: u64, text: u64, name_len: usize, wide: bool) -> Option<(u64, u64)> {
    let unit = if wide { 2 } else { 1 };
    let len = if wide { ptr::wcslen(text) } else { ptr::strlen(text) };
    let found = find(old, text, name_len, unit);
    let replaced = if found == 0 { 0 } else { found - unit * (name_len as u64 + 1) };
    let remove = len == name_len + 1;
    let mut count = 0;
    while old != 0 && table_slot(old, count).read() != 0 {
        count += 1;
    }
    let table = heap::alloc_in(st, PTR_BYTES * (count + 2), true);
    if table == 0 {
        return None;
    }
    let copy = if remove {
        0
    } else {
        let p = heap::alloc_in(st, unit * (len as u64 + 1), false);
        if p == 0 {
            heap::release(table);
            return None;
        }
        ptr::copy(p, text, unit * (len as u64 + 1));
        p
    };
    let mut at = 0;
    for i in 0..count {
        let s = table_slot(old, i).read();
        if s == replaced {
            continue;
        }
        table_slot(table, at).write(s);
        at += 1;
    }
    if copy != 0 {
        table_slot(table, at).write(copy);
    }
    Some((table, copy))
}
/// Set through existing kernelbase/ntdll environment calls, including deletion.
/// Copy the name so the caller's name=value string is never modified.
fn set_os_environment(st: errno::State, text: u64, name_len: usize, len: usize, wide: bool) -> bool {
    let unit = if wide { 2 } else { 1 };
    let name_bytes = unit * name_len as u64;
    let name = heap::alloc_in(st, name_bytes + unit, true);
    if name == 0 {
        return false;
    }
    ptr::copy(name, text, name_bytes);
    let value = if len == name_len + 1 { 0 } else { text + name_bytes + unit };
    let ok = if wide {
        crate::imports::SetEnvironmentVariableW(name, value)
    } else {
        crate::imports::SetEnvironmentVariableA(name, value)
    };
    if ok == 0 {
        crate::lowio::set_os_error_in(st, crate::imports::GetLastError());
    }
    heap::release(name);
    ok != 0
}

/// The table update shared by `_putenv` and `_wputenv` (D181, D182):
/// `text` ("name=value") goes into the table of its own width first; the
/// other width's table, if it was created, gets the ACP conversion. In
/// `st` (D888): the OS state's `_o__putenv` changes the OS state's tables
/// and the process environment, never the application's tables, and the
/// application's `_putenv` never the OS state's (r1 `env-after-app-putenv`,
/// `env-after-os-putenv`).
fn putenv_impl(st: errno::State, text: u64, wide: bool) -> i32 {
    if text == 0 {
        return invalid::fail_in(st, -1);
    }
    let (unit, len) = if wide { (2u64, ptr::wcslen(text)) } else { (1u64, ptr::strlen(text)) };
    let at = |i: usize| unit_at(text, i as u64, unit);
    let Some(name_len) = (0..len).find(|i| at(*i) == u32::from(b'=')) else {
        return invalid::fail_in(st, -1);
    };
    if name_len == 0 {
        return invalid::fail_in(st, -1);
    }
    // The OS state's narrow table exists from startup (D676), so a wide
    // change reaches it too.
    if st == errno::State::Os && initialize_environment_in(st, false) != 0 {
        return -1;
    }
    if initialize_environment_in(st, wide) != 0 {
        return -1;
    }
    let (own, other) = (env_slot(st, wide), env_slot(st, !wide));
    let old = own.load(Ordering::Acquire);
    let other_old = other.load(Ordering::Acquire);
    let Some((table, copy)) = update_environment(st, old, text, name_len, wide) else {
        return -1;
    };
    let mut other_update = None;
    if other_old != 0 {
        // The other width: convert, then update its table the same way.
        let (need, ounit) = if wide {
            (crate::imports::WideCharToMultiByte(0, 0, text, -1, 0, 0, 0, 0), 1u64)
        } else {
            (crate::imports::MultiByteToWideChar(0, 0, text, -1, 0, 0), 2u64)
        };
        let t = if need > 0 { heap::alloc_in(st, ounit * need as u64, false) } else { 0 };
        if t == 0 {
            heap::release(copy);
            heap::release(table);
            return -1;
        }
        if wide {
            crate::imports::WideCharToMultiByte(0, 0, text, -1, t, need, 0, 0);
        } else {
            crate::imports::MultiByteToWideChar(0, 0, text, -1, t, need);
        }
        let olen = if wide { ptr::strlen(t) } else { ptr::wcslen(t) };
        let oat = |i: usize| unit_at(t, i as u64, ounit);
        let sep = (0..olen).find(|i| oat(*i) == u32::from(b'=')).unwrap_or(olen);
        let updated = update_environment(st, other_old, t, sep, !wide);
        let replaced = find(other_old, t, sep, ounit);
        let replaced = if replaced == 0 { 0 } else { replaced - ounit * (sep as u64 + 1) };
        heap::release(t);
        let Some((ot, ocopy)) = updated else {
            heap::release(copy);
            heap::release(table);
            return -1;
        };
        other_update = Some((ot, ocopy, replaced));
    }
    // D104/D211: prepare both CRT tables, then update the OS before publishing.
    // A failed OS update must leave both published tables intact.
    if !set_os_environment(st, text, name_len, len, wide) {
        if let Some((ot, ocopy, _)) = other_update {
            heap::release(ocopy);
            heap::release(ot);
        }
        heap::release(copy);
        heap::release(table);
        return -1;
    }
    if let Some((ot, _, replaced)) = other_update {
        other.store(ot, Ordering::Release);
        heap::release(replaced);
        heap::release(other_old);
    }
    let replaced = find(old, text, name_len, unit);
    let replaced = if replaced == 0 { 0 } else { replaced - unit * (name_len as u64 + 1) };
    own.store(table, Ordering::Release);
    heap::release(replaced);
    heap::release(old);
    0
}

fn putenv_in(st: errno::State, text: u64) -> i32 {
    putenv_impl(st, text, false)
}

fn wputenv_in(st: errno::State, text: u64) -> i32 {
    putenv_impl(st, text, true)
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

/// `_putenv_s` and `_wputenv_s` (D883): a NULL `varname` or `value_string`
/// is the invalid parameter, `EINVAL` returned and set (Learn's table); an
/// empty value removes the variable (Learn), as `_putenv("name=")` does.
/// An empty name or one holding `=` is `EINVAL` too (inferred: Learn does
/// not say). The "name=value" text goes through `putenv_impl`, so both CRT
/// tables and the OS block change together (D211). A failure that set no
/// errno (an allocation) is `ENOMEM` (inferred).
fn putenv_s_impl(st: errno::State, name: u64, value: u64, wide: bool) -> i32 {
    if name == 0 || value == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let unit = if wide { 2 } else { 1 };
    let len = |s: u64| if wide { ptr::wcslen(s) } else { ptr::strlen(s) } as u64;
    let (n, v) = (len(name), len(value));
    if n == 0 || (0..n).any(|i| unit_at(name, i, unit) == u32::from(b'=')) {
        return invalid::fail_in(st, EINVAL);
    }
    let text = heap::alloc_in(st, unit * (n + v + 2), false);
    if text == 0 {
        errno::set_in(st, ENOMEM);
        return ENOMEM;
    }
    ptr::copy(text, name, unit * n);
    ptr::copy(text + unit * (n + 1), value, unit * v);
    if wide {
        let units = GuestPtr::<u16>::new(text);
        units.add(n as usize).write(u16::from(b'='));
        units.add((n + 1 + v) as usize).write(0);
    } else {
        let bytes = GuestPtr::<u8>::new(text);
        bytes.add(n as usize).write(b'=');
        bytes.add((n + 1 + v) as usize).write(0);
    }
    let saved = errno::get_in(st);
    errno::set_in(st, 0);
    let r = putenv_impl(st, text, wide);
    heap::release(text);
    let e = errno::get_in(st);
    if r == 0 {
        errno::set_in(st, saved);
        return 0;
    }
    if e != 0 {
        return e;
    }
    errno::set_in(st, ENOMEM);
    ENOMEM
}

fn putenv_s_in(st: errno::State, name: u64, value: u64) -> i32 {
    putenv_s_impl(st, name, value, false)
}

fn wputenv_s_in(st: errno::State, name: u64, value: u64) -> i32 {
    putenv_s_impl(st, name, value, true)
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
