//! Spawn, exec, `_cwait`, `_pipe` and the module helpers (M9 Task 42
//! slice 3; D674, as native probe runs r1 to r3 corrected it in D675 and
//! D676).
//!
//! Every spawn and exec form runs one wide core, [`spawn_wide`]:
//! - the command line is `argv` joined with single spaces, unquoted, at
//!   most 32,766 units (`crt::spawn::join`, D675 item 2);
//! - an `envp` becomes a UTF-16 block: the process's `=` variables, the
//!   list as given, then `SystemRoot` from the calling state's table when
//!   the list lacks it (`crt::spawn::env_block`, D676 items 1 and 6);
//!   `envp` NULL passes the process environment;
//! - the program is found by `crt::spawn::search` (D675 item 6): `.com`,
//!   `.exe`, `.bat`, `.cmd` for a name without an extension, and for the
//!   `p` forms the working directory, then `PATH` from the calling state's
//!   environment table of the caller's width (D676 items 2 and 3);
//! - `CreateProcessW` gets `bInheritHandles` TRUE and the descriptor table
//!   in `STARTUPINFO.lpReserved2` (`crt::fdinherit`, at least 64 entries,
//!   D675 item 8);
//! - the mode (D675 item 4): `_P_WAIT` waits and returns the full exit
//!   code, `_P_NOWAIT` and `_P_NOWAITO` return the process handle,
//!   `_P_DETACH` starts the child with `DETACHED_PROCESS` and returns 0,
//!   `_P_OVERLAY` is exec (D676 item 4): on success every stream is
//!   flushed and the process ends with code 0, without the on-exit tables.
//!
//! Failures set `_doserrno` to the Win32 error and `errno` from the CRT's
//! table (`crt::dosmap`, D675 item 7); a batch file fails with
//! `CreateProcessW`'s 216 (`EINVAL`), since no `cmd.exe` ships (D674 item
//! 2, D676 item 5). Invalid parameters (a NULL or empty name, a NULL
//! `argv`, a NULL or empty `argv[0]`, a bad mode) go through the
//! invalid-parameter handler with `EINVAL`. Narrow forms convert with the
//! CRT's code page (ACP, or UTF-8 under a UTF-8 locale) and run the wide
//! core.
//!
//! Each `_o_` twin that touches CRT state is its own export running the
//! same core with `errno::State::Os`: the OS `errno`, `_doserrno`,
//! invalid-parameter handler and environment tables (D154, D674 item 4,
//! D676 item 3). The module helpers touch no CRT state, so their twins are
//! `exports.def` aliases.

use guest_common::ptr;

use crate::errno::{self, ECHILD, EMFILE, ENOMEM, State};
use crate::imports::{
    CloseHandle, CreatePipe, CreateProcessW, FreeEnvironmentStringsW, FreeLibrary, GetEnvironmentStringsW,
    GetExitCodeProcess, GetFileAttributesW, GetLastError, GetProcAddress, LoadLibraryA, MultiByteToWideChar,
    RtlAllocateHeap, RtlFreeHeap, SetLastError, WaitForSingleObject,
};
use crate::{exit, heap, invalid, locale, lowio, startup, stdio};
use crt::spawn::{self, Kind, Text};

pub const P_WAIT: i32 = 0;
pub const P_NOWAIT: i32 = 1;
pub const P_OVERLAY: i32 = 2;
pub const P_NOWAITO: i32 = 3;
pub const P_DETACH: i32 = 4;

const INFINITE: u32 = u32::MAX;
const WAIT_FAILED: u32 = u32::MAX;
const DETACHED_PROCESS: u32 = 0x8;
const CREATE_UNICODE_ENVIRONMENT: u32 = 0x400;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const ERROR_INVALID_HANDLE: u32 = 6;
/// Units of the buffer a search builds its candidates in.
const CANDIDATE_UNITS: usize = 32_768;

/// A wide string in guest memory (read a unit at a time: it may be
/// unaligned).
#[derive(Clone, Copy)]
struct W {
    addr: u64,
    len: usize,
}

impl W {
    fn at(addr: u64) -> W {
        W { addr, len: if addr == 0 { 0 } else { ptr::wcslen(addr) } }
    }
}

impl Text for W {
    fn len(&self) -> usize {
        self.len
    }
    fn unit(&self, i: usize) -> u16 {
        ptr::read_u16(self.addr + 2 * i as u64)
    }
}

/// A heap block of `size` bytes, or `None` with `ENOMEM` in `state`.
fn alloc(state: State, size: u64) -> Option<u64> {
    let p = RtlAllocateHeap(heap::heap(), 0, size.max(1));
    if p == 0 {
        errno::set_in(state, ENOMEM);
        return None;
    }
    Some(p)
}

fn release(p: u64) {
    if p != 0 {
        RtlFreeHeap(heap::heap(), 0, p);
    }
}

/// Record the Win32 error `dos` in `state` (`_doserrno` and `errno`) and
/// as the thread's last error.
fn fail_dos(state: State, dos: u32) -> i64 {
    lowio::set_os_error_in(state, dos);
    -1
}

fn count(list: u64) -> usize {
    let mut n = 0;
    while ptr::read_u64(list + 8 * n as u64) != 0 {
        n += 1;
    }
    n
}

/// A UTF-16 heap copy of the narrow string `s` in the CRT's code page.
fn widen(state: State, s: u64) -> Option<u64> {
    let cp = locale::file_codepage();
    let n = MultiByteToWideChar(cp, 0, s, -1, 0, 0);
    if n <= 0 {
        lowio::set_os_error_in(state, GetLastError());
        return None;
    }
    let w = alloc(state, 2 * n as u64)?;
    MultiByteToWideChar(cp, 0, s, -1, w, n);
    Some(w)
}

/// A NULL-terminated table of UTF-16 copies of the narrow table `list`
/// (0 stays 0).
fn widen_list(state: State, list: u64) -> Option<u64> {
    if list == 0 {
        return Some(0);
    }
    let n = count(list) as u64;
    let table = alloc(state, 8 * (n + 1))?;
    for i in 0..n {
        let Some(w) = widen(state, ptr::read_u64(list + 8 * i)) else {
            ptr::write_u64(table + 8 * i, 0);
            free_list(table);
            return None;
        };
        ptr::write_u64(table + 8 * i, w);
    }
    ptr::write_u64(table + 8 * n, 0);
    Some(table)
}

fn free_list(table: u64) {
    if table == 0 {
        return;
    }
    let mut i = 0;
    loop {
        let s = ptr::read_u64(table + 8 * i);
        if s == 0 {
            break;
        }
        release(s);
        i += 1;
    }
    release(table);
}

/// The value of the ASCII `name` in `state`'s environment table of the
/// caller's width, as a UTF-16 heap copy (`None` when absent).
fn env_value(state: State, narrow: bool, name: &[u8]) -> Option<u64> {
    let table = startup::table_of(state, !narrow);
    let v = startup::find_ascii(table, name, if narrow { 1 } else { 2 });
    if v == 0 {
        return None;
    }
    if narrow {
        return widen(state, v);
    }
    let n = ptr::wcslen(v) as u64 + 1;
    let copy = alloc(state, 2 * n)?;
    ptr::copy(copy, v, 2 * n);
    Some(copy)
}

/// The environment block for the wide `envp` (D676 items 1 and 6), or the
/// Win32 error.
fn environment_block(state: State, envp: u64, narrow: bool) -> Result<u64, u32> {
    let n = count(envp);
    let entry = |i: usize| W::at(ptr::read_u64(envp + 8 * i as u64));
    // The process's own "=" variables come first: copied from the OS block.
    let os = GetEnvironmentStringsW();
    let mut drives = [0u64; 64];
    let mut nd = 0;
    let mut p = os;
    while p != 0 {
        let len = ptr::wcslen(p);
        if len == 0 {
            break;
        }
        if ptr::read_u16(p) == u16::from(b'=') && nd < drives.len() {
            drives[nd] = p;
            nd += 1;
        }
        p += 2 * (len as u64 + 1);
    }
    let drive = |i: usize| W::at(drives[i]);
    let root = env_value(state, narrow, b"SystemRoot");
    let root_text = root.map(W::at);
    let result = (|| {
        let mut units = 0usize;
        spawn::env_block(n, entry, nd, drive, root_text.as_ref(), |_| units += 1)?;
        let block = alloc(state, 2 * units as u64).ok_or(8u32)?;
        let mut at = block;
        let _ = spawn::env_block(n, entry, nd, drive, root_text.as_ref(), |u| {
            ptr::write_u16(at, u);
            at += 2;
        });
        Ok(block)
    })();
    if os != 0 {
        FreeEnvironmentStringsW(os);
    }
    if let Some(r) = root {
        release(r);
    }
    result
}

/// The descriptor table a child gets (D675 item 8): 64 entries, or as many
/// as the open descriptors need. A `_P_DETACH` child gets 0 to 2 as closed
/// (r3 `modes-detach`: the detached child's stdout reached nothing).
/// `(bytes, length)`.
fn descriptor_table(state: State, mode: i32) -> Option<(u64, u16)> {
    let count = lowio::top().clamp(crt::fdinherit::NATIVE_COUNT, crt::fdinherit::MAX_COUNT);
    let len = crt::fdinherit::encoded_len(count)?;
    let buf = alloc(state, len as u64)?;
    let first = if mode == P_DETACH { 3 } else { 0 };
    crt::fdinherit::encode(count, |fd| if fd < first { None } else { lowio::inherited(fd) }, ptr::bytes_mut(buf, len))?;
    Some((buf, len as u16))
}

/// What a search candidate is.
fn kind(candidate: &[u16]) -> Kind {
    match GetFileAttributesW(candidate.as_ptr() as u64) {
        u32::MAX => Kind::Missing,
        a if a & FILE_ATTRIBUTE_DIRECTORY != 0 => Kind::Directory,
        _ => Kind::File,
    }
}

/// `CreateProcessW` of `app` with the prepared line, block and table: the
/// process and thread handles, or the Win32 error.
fn create(app: &[u16], line: u64, block: u64, table: (u64, u16), mode: i32) -> Result<(u64, u64), u32> {
    // STARTUPINFOW (104 bytes): cb, then cbReserved2 at 66, lpReserved2 at 72.
    let mut si = [0u64; 13];
    let s = ptr::addr_of(&mut si);
    ptr::write_u32(s, 104);
    ptr::write_u16(s + 66, table.1);
    ptr::write_u64(s + 72, table.0);
    let mut pi = [0u64; 3];
    let mut flags = 0;
    if block != 0 {
        flags |= CREATE_UNICODE_ENVIRONMENT;
    }
    if mode == P_DETACH {
        flags |= DETACHED_PROCESS;
    }
    if CreateProcessW(app.as_ptr() as u64, line, 0, 0, 1, flags, block, 0, s, ptr::addr_of(&mut pi)) == 0 {
        return Err(GetLastError());
    }
    Ok((pi[0], pi[1]))
}

/// The wide core of every spawn and exec form, after the argument checks.
/// `narrow` says which width of the state's environment `PATH` and
/// `SystemRoot` come from (the caller's).
fn spawn_wide(state: State, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool, narrow: bool) -> i64 {
    if !(P_WAIT..=P_DETACH).contains(&mode) {
        return invalid::fail_in(state, -1);
    }
    let saved = GetLastError();
    let n = count(argv);
    let arg = |i: usize| W::at(ptr::read_u64(argv + 8 * i as u64));
    let mut units = 0usize;
    if let Err(e) = spawn::join(n, arg, |_| units += 1) {
        SetLastError(e);
        return fail_dos(state, e);
    }
    let Some(line) = alloc(state, 2 * units as u64) else { return -1 };
    let mut at = line;
    let _ = spawn::join(n, arg, |u| {
        ptr::write_u16(at, u);
        at += 2;
    });
    let block = if envp == 0 {
        0
    } else {
        match environment_block(state, envp, narrow) {
            Ok(b) => b,
            Err(e) => {
                release(line);
                SetLastError(e);
                return fail_dos(state, e);
            }
        }
    };
    let path = if use_path { env_value(state, narrow, b"PATH") } else { None };
    let path_text = path.map(W::at);
    let table = descriptor_table(state, mode);
    let candidates = alloc(state, 2 * CANDIDATE_UNITS as u64);
    let result = match (table, candidates) {
        (Some(t), Some(c)) => spawn::search(
            &W::at(name),
            path_text.as_ref(),
            use_path,
            ptr::u16_slice_mut(c, CANDIDATE_UNITS),
            kind,
            |app| create(app, line, block, t, mode),
        ),
        _ => Err(8),
    };
    release(line);
    release(block);
    if let Some(p) = path {
        release(p);
    }
    if let Some((t, _)) = table {
        release(t);
    }
    if let Some(c) = candidates {
        release(c);
    }
    let (process, thread) = match result {
        Ok(h) => h,
        Err(e) => return fail_dos(state, e),
    };
    CloseHandle(thread);
    SetLastError(saved);
    match mode {
        P_WAIT => {
            WaitForSingleObject(process, INFINITE);
            let mut code = 0u32;
            GetExitCodeProcess(process, ptr::addr_of(&mut code));
            CloseHandle(process);
            SetLastError(saved);
            i64::from(code as i32)
        }
        P_NOWAIT | P_NOWAITO => process as i64,
        P_DETACH => {
            CloseHandle(process);
            SetLastError(saved);
            0
        }
        _ => {
            // P_OVERLAY (D676 item 4): the streams are flushed, the
            // on-exit tables are not run, and the exit code is 0.
            CloseHandle(process);
            stdio::flush_all();
            exit::_exit(0)
        }
    }
}

/// The argument checks of the wide forms (D675 item 2), then the core.
fn spawn_w(state: State, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool) -> i64 {
    if name == 0 || ptr::read_u16(name) == 0 || argv == 0 {
        return invalid::fail_in(state, -1);
    }
    let a0 = ptr::read_u64(argv);
    if a0 == 0 || ptr::read_u16(a0) == 0 {
        return invalid::fail_in(state, -1);
    }
    spawn_wide(state, mode, name, argv, envp, use_path, false)
}

/// The argument checks of the narrow forms, the conversion, then the core.
fn spawn_a(state: State, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool) -> i64 {
    if name == 0 || ptr::read_u8(name) == 0 || argv == 0 {
        return invalid::fail_in(state, -1);
    }
    let a0 = ptr::read_u64(argv);
    if a0 == 0 || ptr::read_u8(a0) == 0 {
        return invalid::fail_in(state, -1);
    }
    let Some(wname) = widen(state, name) else { return -1 };
    let Some(wargv) = widen_list(state, argv) else {
        release(wname);
        return -1;
    };
    let Some(wenvp) = widen_list(state, envp) else {
        release(wname);
        free_list(wargv);
        return -1;
    };
    let r = spawn_wide(state, mode, wname, wargv, wenvp, use_path, true);
    release(wname);
    free_list(wargv);
    free_list(wenvp);
    r
}

/// The `envp` after the NULL that ends a variadic list at `va`.
fn envp_after(va: u64) -> u64 {
    ptr::read_u64(va + 8 * (count(va) as u64 + 1))
}

// ------------------------------------------------------------- exports

/// The `v` forms: `(mode, name, argv[, envp])`; each plain name with its
/// `_o_` twin (D154).
macro_rules! spawn_v {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: u64, argv: u64) -> i64 {
            $core(State::App, mode, name, argv, 0, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: u64, argv: u64) -> i64 {
            $core(State::Os, mode, name, argv, 0, $path)
        }
    )*};
}

macro_rules! spawn_ve {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: u64, argv: u64, envp: u64) -> i64 {
            $core(State::App, mode, name, argv, envp, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: u64, argv: u64, envp: u64) -> i64 {
            $core(State::Os, mode, name, argv, envp, $path)
        }
    )*};
}

/// The exec forms: `_P_OVERLAY` spawns.
macro_rules! exec_v {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: u64, argv: u64) -> i64 {
            $core(State::App, P_OVERLAY, name, argv, 0, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: u64, argv: u64) -> i64 {
            $core(State::Os, P_OVERLAY, name, argv, 0, $path)
        }
    )*};
}

macro_rules! exec_ve {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: u64, argv: u64, envp: u64) -> i64 {
            $core(State::App, P_OVERLAY, name, argv, envp, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: u64, argv: u64, envp: u64) -> i64 {
            $core(State::Os, P_OVERLAY, name, argv, envp, $path)
        }
    )*};
}

spawn_v! {
    _spawnv, _o__spawnv, spawn_a, false;
    _spawnvp, _o__spawnvp, spawn_a, true;
    _wspawnv, _o__wspawnv, spawn_w, false;
    _wspawnvp, _o__wspawnvp, spawn_w, true;
}

spawn_ve! {
    _spawnve, _o__spawnve, spawn_a, false;
    _spawnvpe, _o__spawnvpe, spawn_a, true;
    _wspawnve, _o__wspawnve, spawn_w, false;
    _wspawnvpe, _o__wspawnvpe, spawn_w, true;
}

exec_v! {
    _execv, _o__execv, spawn_a, false;
    _execvp, _o__execvp, spawn_a, true;
    _wexecv, _o__wexecv, spawn_w, false;
    _wexecvp, _o__wexecvp, spawn_w, true;
}

exec_ve! {
    _execve, _o__execve, spawn_a, false;
    _execvpe, _o__execvpe, spawn_a, true;
    _wexecve, _o__wexecve, spawn_w, false;
    _wexecvpe, _o__wexecvpe, spawn_w, true;
}

// The variadic forms: `ptr.rs`'s entry thunks pass the address of the
// list (the slot of `arg0`) as `va` (D103). They have no `_o_` twins.

pub extern "C" fn spawnl_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_a(State::App, mode, name, va, 0, false)
}
pub extern "C" fn spawnle_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_a(State::App, mode, name, va, envp_after(va), false)
}
pub extern "C" fn spawnlp_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_a(State::App, mode, name, va, 0, true)
}
pub extern "C" fn spawnlpe_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_a(State::App, mode, name, va, envp_after(va), true)
}
pub extern "C" fn wspawnl_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_w(State::App, mode, name, va, 0, false)
}
pub extern "C" fn wspawnle_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_w(State::App, mode, name, va, envp_after(va), false)
}
pub extern "C" fn wspawnlp_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_w(State::App, mode, name, va, 0, true)
}
pub extern "C" fn wspawnlpe_va(mode: i32, name: u64, va: u64) -> i64 {
    spawn_w(State::App, mode, name, va, envp_after(va), true)
}
pub extern "C" fn execl_va(name: u64, va: u64) -> i64 {
    spawn_a(State::App, P_OVERLAY, name, va, 0, false)
}
pub extern "C" fn execle_va(name: u64, va: u64) -> i64 {
    spawn_a(State::App, P_OVERLAY, name, va, envp_after(va), false)
}
pub extern "C" fn execlp_va(name: u64, va: u64) -> i64 {
    spawn_a(State::App, P_OVERLAY, name, va, 0, true)
}
pub extern "C" fn execlpe_va(name: u64, va: u64) -> i64 {
    spawn_a(State::App, P_OVERLAY, name, va, envp_after(va), true)
}
pub extern "C" fn wexecl_va(name: u64, va: u64) -> i64 {
    spawn_w(State::App, P_OVERLAY, name, va, 0, false)
}
pub extern "C" fn wexecle_va(name: u64, va: u64) -> i64 {
    spawn_w(State::App, P_OVERLAY, name, va, envp_after(va), false)
}
pub extern "C" fn wexeclp_va(name: u64, va: u64) -> i64 {
    spawn_w(State::App, P_OVERLAY, name, va, 0, true)
}
pub extern "C" fn wexeclpe_va(name: u64, va: u64) -> i64 {
    spawn_w(State::App, P_OVERLAY, name, va, envp_after(va), true)
}

// ------------------------------------------------------------- _cwait

/// `_cwait` (D675 item 4): wait, store the exit code, close the handle and
/// return it. `action` is ignored, and the handle is not checked to be a
/// process (an event gives `*termstat` 0). A handle the wait refuses is
/// -1 with `*termstat` -1 and `ECHILD` (`_doserrno` 6), or the mapped
/// error (r2/r3 `modes-cwait-closed`, `modes-cwait-null`).
fn cwait(state: State, termstat: u64, h: u64) -> i64 {
    if WaitForSingleObject(h, INFINITE) == WAIT_FAILED {
        let e = GetLastError();
        if termstat != 0 {
            ptr::write_u32(termstat, u32::MAX);
        }
        if e == ERROR_INVALID_HANDLE {
            ptr::write_u32(errno::ptd() + state.doserrno_field(), e);
            errno::set_in(state, ECHILD);
            return -1;
        }
        return fail_dos(state, e);
    }
    let mut code = 0u32;
    GetExitCodeProcess(h, ptr::addr_of(&mut code));
    if termstat != 0 {
        ptr::write_u32(termstat, code);
    }
    CloseHandle(h);
    h as i64
}

/// `intptr_t _cwait(int *termstat, intptr_t handle, int action)`
#[unsafe(no_mangle)]
pub extern "C" fn _cwait(termstat: u64, h: u64, _action: i32) -> i64 {
    cwait(State::App, termstat, h)
}

/// `_cwait` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__cwait(termstat: u64, h: u64, _action: i32) -> i64 {
    cwait(State::Os, termstat, h)
}

// ------------------------------------------------------------- _pipe

/// `_pipe` (D675 item 8): `pfds` is set to -1, -1 first; the mode is
/// checked (`crt::spawn::pipe_mode`); `CreatePipe` makes the handles,
/// inheritable unless `_O_NOINHERIT`; the read end and the write end take
/// the two lowest free descriptors, `FPIPE`, `FTEXT` in text mode (0 takes
/// `_fmode`) and `FNOINHERIT`. A full table is `EMFILE`, and both handles
/// are closed again.
fn pipe(state: State, pfds: u64, size: u32, textmode: i32) -> i32 {
    if pfds == 0 {
        return invalid::fail_in(state, -1);
    }
    ptr::write_u32(pfds, u32::MAX);
    ptr::write_u32(pfds + 4, u32::MAX);
    let Some(mode) = spawn::pipe_mode(textmode) else { return invalid::fail_in(state, -1) };
    let text = mode.text.unwrap_or(startup::fmode() & lowio::O_BINARY == 0);
    // SECURITY_ATTRIBUTES: nLength, lpSecurityDescriptor, bInheritHandle.
    let mut sa = [24u64, 0, u64::from(mode.inherit)];
    let (mut r, mut w) = (0u64, 0u64);
    if CreatePipe(ptr::addr_of(&mut r), ptr::addr_of(&mut w), ptr::addr_of(&mut sa), size) == 0 {
        lowio::set_os_error_in(state, GetLastError());
        return -1;
    }
    let mut f = lowio::FPIPE;
    if text {
        f |= lowio::FTEXT;
    }
    if !mode.inherit {
        f |= lowio::FNOINHERIT;
    }
    let fd0 = lowio::allocate_in(state, r, f);
    if fd0 < 0 {
        CloseHandle(r);
        CloseHandle(w);
        return -1;
    }
    let fd1 = lowio::allocate_in(state, w, f);
    if fd1 < 0 {
        lowio::_close(fd0);
        CloseHandle(w);
        errno::set_in(state, EMFILE);
        return -1;
    }
    ptr::write_u32(pfds, fd0 as u32);
    ptr::write_u32(pfds + 4, fd1 as u32);
    0
}

/// `int _pipe(int *pfds, unsigned size, int textmode)`
#[unsafe(no_mangle)]
pub extern "C" fn _pipe(pfds: u64, size: u32, textmode: i32) -> i32 {
    pipe(State::App, pfds, size, textmode)
}

/// `_pipe` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__pipe(pfds: u64, size: u32, textmode: i32) -> i32 {
    pipe(State::Os, pfds, size, textmode)
}

// ------------------------------------------------------------- modules

/// `intptr_t _loaddll(char *name)`: `LoadLibraryA`; `errno` untouched
/// (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _loaddll(name: u64) -> u64 {
    LoadLibraryA(name)
}

/// `int _unloaddll(intptr_t handle)`: 0, or `GetLastError` when
/// `FreeLibrary` fails (r2: 126 for a bad handle).
#[unsafe(no_mangle)]
pub extern "C" fn _unloaddll(h: u64) -> i32 {
    if FreeLibrary(h) != 0 { 0 } else { GetLastError() as i32 }
}

/// `int (*_getdllprocaddr(intptr_t handle, char *name, intptr_t
/// ordinal))(void)`: a name with ordinal -1, or an ordinal (0 to 65,535)
/// with a NULL name; any other combination is NULL (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _getdllprocaddr(h: u64, name: u64, ordinal: i64) -> u64 {
    match (name, ordinal) {
        (0, 0..=0xFFFF) => GetProcAddress(h, ordinal as u64),
        (0, _) => 0,
        (_, -1) => GetProcAddress(h, name),
        _ => 0,
    }
}
