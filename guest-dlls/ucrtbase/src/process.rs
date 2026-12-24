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

use guest_common::ptr::PTR_BYTES;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{ProcessInformation, SecurityAttributes, StartupInfoW};
use nt_types::{Ptr, SPtr};

use crate::errno::{self, EBADF, ECHILD, EMFILE, ENOMEM, State};
use crate::imports::{
    CloseHandle, CreatePipe, CreateProcessW, DuplicateHandle, FreeEnvironmentStringsW, FreeLibrary, GetCurrentProcess,
    GetEnvironmentStringsW, GetExitCodeProcess, GetFileAttributesW, GetLastError, GetProcAddress, GetStdHandle,
    HeapBlock, LoadLibraryA, MultiByteToWideChar, ProcessHeap, SetLastError, WaitForSingleObject,
};
use crate::{exit, invalid, locale, lowio, startup, stdio};
use ::alloc::vec::Vec;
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
const STARTF_USESTDHANDLES: u32 = 0x100;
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
        GuestPtr::<u16>::new(self.addr).add(i).read()
    }
}

/// A heap block of `size` bytes, or `None` with `ENOMEM` in `state`.
fn alloc(state: State, size: u64) -> Option<HeapBlock> {
    let b = HeapBlock::new(size.max(1));
    if b.is_none() {
        errno::set_in(state, ENOMEM);
    }
    b
}

/// `n` zeros in a `Vec` on the process heap, ucrtbase's own scratch (D688
/// rule 7), or `None` with `ENOMEM` in `state`.
fn zeros<T: Copy + Default>(state: State, n: usize) -> Option<Vec<T, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    if v.try_reserve_exact(n).is_err() {
        errno::set_in(state, ENOMEM);
        return None;
    }
    v.resize(n, T::default());
    Some(v)
}

/// Record the Win32 error `dos` in `state` (`_doserrno` and `errno`) and
/// as the thread's last error.
fn fail_dos(state: State, dos: u32) -> i64 {
    lowio::set_os_error_in(state, dos);
    -1
}

fn count(list: u64) -> usize {
    let mut n = 0;
    while startup::table_slot(list, n as u64).read() != 0 {
        n += 1;
    }
    n
}

/// A UTF-16 heap copy of the narrow string `s` in the CRT's code page.
fn widen(state: State, s: u64) -> Option<HeapBlock> {
    let cp = locale::file_codepage();
    let n = MultiByteToWideChar(cp, 0, s, -1, 0, 0);
    if n <= 0 {
        lowio::set_os_error_in(state, GetLastError());
        return None;
    }
    let w = alloc(state, 2 * n as u64)?;
    MultiByteToWideChar(cp, 0, s, -1, w.addr(), n);
    Some(w)
}

/// A NULL-terminated table of UTF-16 heap copies, which owns its copies up
/// to the first NULL entry (no table for a NULL list).
struct WideList(Option<HeapBlock>);

impl WideList {
    /// The table's address, 0 for none.
    fn addr(&self) -> u64 {
        self.0.as_ref().map_or(0, HeapBlock::addr)
    }
}

impl Drop for WideList {
    fn drop(&mut self) {
        let mut at = self.addr();
        if at == 0 {
            return;
        }
        // The copies, then the table itself (the field).
        while let Some(copy) = HeapBlock::from_raw(ptr::read_ptr(at)) {
            drop(copy);
            at += PTR_BYTES;
        }
    }
}

/// A NULL-terminated table of UTF-16 copies of the narrow table `list`
/// (0 stays 0).
fn widen_list(state: State, list: u64) -> Option<WideList> {
    if list == 0 {
        return Some(WideList(None));
    }
    let n = count(list) as u64;
    let wide = WideList(Some(alloc(state, PTR_BYTES * (n + 1))?));
    let table = wide.addr();
    for i in 0..n {
        let Some(w) = widen(state, startup::table_slot(list, i).read()) else {
            // The table ends here: it frees the copies before this one.
            startup::table_slot(table, i).write(0);
            return None;
        };
        // The table's from here.
        startup::table_slot(table, i).write(w.into_raw());
    }
    startup::table_slot(table, n).write(0);
    Some(wide)
}

/// The value of the ASCII `name` in `state`'s environment table of the
/// caller's width, as a UTF-16 heap copy (`None` when absent).
fn env_value(state: State, narrow: bool, name: &[u8]) -> Option<HeapBlock> {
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
    ptr::copy(copy.addr(), v, 2 * n);
    Some(copy)
}

/// The environment block for the wide `envp` (D676 items 1 and 6), or the
/// Win32 error.
fn environment_block(state: State, envp: u64, narrow: bool) -> Result<HeapBlock, u32> {
    let n = count(envp);
    let entry = |i: usize| W::at(startup::table_slot(envp, i as u64).read());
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
    let root_text = root.as_ref().map(|r| W::at(r.addr()));
    let result = (|| {
        let mut units = 0usize;
        spawn::env_block(n, entry, nd, drive, root_text.as_ref(), |_| units += 1)?;
        let block = alloc(state, 2 * units as u64).ok_or(8u32)?;
        let mut at = block.addr();
        let _ = spawn::env_block(n, entry, nd, drive, root_text.as_ref(), |u| {
            ptr::write_u16(at, u);
            at += 2;
        });
        Ok(block)
    })();
    if os != 0 {
        FreeEnvironmentStringsW(os);
    }
    drop(root);
    result
}

/// The descriptor table a child gets (D675 item 8): 64 entries, or as many
/// as the open descriptors need. A `_P_DETACH` child gets 0 to 2 as closed
/// (r3 `modes-detach`: the detached child's stdout reached nothing). A
/// `_popen` child, whose standard handles are explicit, gets none (D679).
/// `(bytes, length)`.
fn descriptor_table(state: State, mode: i32, std: Option<&[u64; 3]>) -> Option<(Option<Vec<u8, ProcessHeap>>, u16)> {
    if std.is_some() {
        return Some((None, 0));
    }
    let count = lowio::top().clamp(crt::fdinherit::NATIVE_COUNT, crt::fdinherit::MAX_COUNT);
    let len = crt::fdinherit::encoded_len(count)?;
    let mut buf = zeros(state, len)?;
    let first = if mode == P_DETACH { 3 } else { 0 };
    crt::fdinherit::encode(count, |fd| if fd < first { None } else { lowio::inherited(fd) }, &mut buf)?;
    Some((Some(buf), len as u16))
}

/// What a search candidate is.
fn kind(candidate: &[u16]) -> Kind {
    match GetFileAttributesW(candidate.as_ptr() as u64) {
        u32::MAX => Kind::Missing,
        a if a & FILE_ATTRIBUTE_DIRECTORY != 0 => Kind::Directory,
        _ => Kind::File,
    }
}

/// `CreateProcessW` of `app` with the prepared line, block and table, and
/// `std` as the standard handles when given (`STARTF_USESTDHANDLES`): the
/// process and thread handles, or the Win32 error.
fn create(
    app: &[u16],
    line: u64,
    block: u64,
    table: (u64, u16),
    mode: i32,
    std: Option<&[u64; 3]>,
) -> Result<(u64, u64), u32> {
    let mut si = StartupInfoW {
        cb: size_of::<StartupInfoW>() as u32,
        cb_reserved2: table.1,
        reserved2: nt_types::narrow(table.0),
        ..StartupInfoW::default()
    };
    if let Some(&[input, output, error]) = std {
        si.flags = STARTF_USESTDHANDLES;
        si.std_input = nt_types::narrow(input);
        si.std_output = nt_types::narrow(output);
        si.std_error = nt_types::narrow(error);
    }
    let s = ptr::addr_of(&mut si);
    let mut pi = ProcessInformation::default();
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
    Ok((nt_types::wide_s(pi.process), nt_types::wide_s(pi.thread)))
}

/// The wide core of every spawn and exec form, after the argument checks.
/// `narrow` says which width of the state's environment `PATH` and
/// `SystemRoot` come from (the caller's).
fn spawn_wide(state: State, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool, narrow: bool) -> i64 {
    launch(state, mode, name, argv, envp, use_path, narrow, None).unwrap_or(-1)
}

/// [`spawn_wide`], with `std` as the child's standard handles when given
/// (`_popen`): the mode's result, or `None` once `errno` is set in `state`
/// (a `_P_WAIT` child's exit code may itself be -1).
#[allow(clippy::too_many_arguments)]
fn launch(
    state: State,
    mode: i32,
    name: u64,
    argv: u64,
    envp: u64,
    use_path: bool,
    narrow: bool,
    std: Option<&[u64; 3]>,
) -> Option<i64> {
    if !(P_WAIT..=P_DETACH).contains(&mode) {
        return invalid::fail_in(state, None);
    }
    let saved = GetLastError();
    let n = count(argv);
    let arg = |i: usize| W::at(startup::table_slot(argv, i as u64).read());
    let mut units = 0usize;
    if let Err(e) = spawn::join(n, arg, |_| units += 1) {
        SetLastError(e);
        fail_dos(state, e);
        return None;
    }
    let line = alloc(state, 2 * units as u64)?;
    let mut at = line.addr();
    let _ = spawn::join(n, arg, |u| {
        ptr::write_u16(at, u);
        at += 2;
    });
    let block = if envp == 0 {
        None
    } else {
        match environment_block(state, envp, narrow) {
            Ok(b) => Some(b),
            Err(e) => {
                drop(line);
                SetLastError(e);
                fail_dos(state, e);
                return None;
            }
        }
    };
    let block_addr = block.as_ref().map_or(0, HeapBlock::addr);
    let path = if use_path { env_value(state, narrow, b"PATH") } else { None };
    let path_text = path.as_ref().map(|p| W::at(p.addr()));
    let table = descriptor_table(state, mode, std);
    let mut candidates = zeros::<u16>(state, CANDIDATE_UNITS);
    let result = match (&table, &mut candidates) {
        (Some((t, len)), Some(c)) => spawn::search(&W::at(name), path_text.as_ref(), use_path, c, kind, |app| {
            create(app, line.addr(), block_addr, (t.as_ref().map_or(0, |t| t.as_ptr() as u64), *len), mode, std)
        }),
        _ => Err(8),
    };
    // Freed before the child is waited for or the process ends (exec).
    drop((line, block, path, table, candidates));
    let (process, thread) = match result {
        Ok(h) => h,
        Err(e) => {
            fail_dos(state, e);
            return None;
        }
    };
    CloseHandle(thread);
    SetLastError(saved);
    Some(match mode {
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
    })
}

/// The argument checks of the wide forms (D675 item 2), then the core.
fn spawn_w(state: State, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool) -> i64 {
    if name == 0 || ptr::read_u16(name) == 0 || argv == 0 {
        return invalid::fail_in(state, -1);
    }
    let a0 = ptr::read_ptr(argv);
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
    let a0 = ptr::read_ptr(argv);
    if a0 == 0 || ptr::read_u8(a0) == 0 {
        return invalid::fail_in(state, -1);
    }
    let Some(wname) = widen(state, name) else { return -1 };
    let Some(wargv) = widen_list(state, argv) else { return -1 };
    let Some(wenvp) = widen_list(state, envp) else {
        drop((wname, wargv));
        return -1;
    };
    let r = spawn_wide(state, mode, wname.addr(), wargv.addr(), wenvp.addr(), use_path, true);
    drop((wname, wargv, wenvp));
    r
}

/// The `envp` after the NULL that ends a variadic list at `va`.
fn envp_after(va: u64) -> u64 {
    startup::table_slot(va, count(va) as u64 + 1).read()
}

// ------------------------------------------------------------- exports

/// The `v` forms: `(mode, name, argv[, envp])`; each plain name with its
/// `_o_` twin (D154).
macro_rules! spawn_v {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: Ptr, argv: Ptr) -> i64 {
            $core(State::App, mode, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: Ptr, argv: Ptr) -> i64 {
            $core(State::Os, mode, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
    )*};
}

macro_rules! spawn_ve {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::App, mode, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::Os, mode, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
    )*};
}

/// The exec forms: `_P_OVERLAY` spawns.
macro_rules! exec_v {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: Ptr, argv: Ptr) -> i64 {
            $core(State::App, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: Ptr, argv: Ptr) -> i64 {
            $core(State::Os, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
    )*};
}

macro_rules! exec_ve {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::App, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::Os, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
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

pub extern "C" fn spawnl_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, 0, false)
}
pub extern "C" fn spawnle_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, envp_after(va), false)
}
pub extern "C" fn spawnlp_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, 0, true)
}
pub extern "C" fn spawnlpe_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, envp_after(va), true)
}
pub extern "C" fn wspawnl_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, 0, false)
}
pub extern "C" fn wspawnle_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, envp_after(va), false)
}
pub extern "C" fn wspawnlp_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, 0, true)
}
pub extern "C" fn wspawnlpe_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, envp_after(va), true)
}
pub extern "C" fn execl_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, 0, false)
}
pub extern "C" fn execle_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, envp_after(va), false)
}
pub extern "C" fn execlp_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, 0, true)
}
pub extern "C" fn execlpe_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, envp_after(va), true)
}
pub extern "C" fn wexecl_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, P_OVERLAY, name, va, 0, false)
}
pub extern "C" fn wexecle_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, P_OVERLAY, name, va, envp_after(va), false)
}
pub extern "C" fn wexeclp_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, P_OVERLAY, name, va, 0, true)
}
pub extern "C" fn wexeclpe_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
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
            state.doserrno().write(e);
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
pub extern "C" fn _cwait(termstat: Ptr, h: Ptr, _action: i32) -> i64 {
    let termstat = nt_types::wide(termstat);
    let h = nt_types::wide(h);
    cwait(State::App, termstat, h)
}

/// `_cwait` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__cwait(termstat: Ptr, h: Ptr, _action: i32) -> i64 {
    let termstat = nt_types::wide(termstat);
    let h = nt_types::wide(h);
    cwait(State::Os, termstat, h)
}

// ------------------------------------------------------------- _pipe

/// `_pipe` (D675 item 8): `pfds` is set to -1, -1 first; the mode is
/// checked (`crt::spawn::pipe_mode`); `CreatePipe` makes the handles,
/// inheritable unless `_O_NOINHERIT`; the read end and the write end take
/// the two lowest free descriptors, `FPIPE`, `FTEXT` in text mode (0 takes
/// `state`'s `_fmode`, D888) and `FNOINHERIT`. A full table is `EMFILE`,
/// and both handles are closed again.
fn pipe(state: State, pfds: u64, size: u32, textmode: i32) -> i32 {
    if pfds == 0 {
        return invalid::fail_in(state, -1);
    }
    let fds = GuestPtr::<i32>::new(pfds);
    fds.write(-1);
    fds.add(1).write(-1);
    let Some(mode) = spawn::pipe_mode(textmode) else { return invalid::fail_in(state, -1) };
    let text = mode.text.unwrap_or(startup::fmode_in(state) & lowio::O_BINARY == 0);
    let mut sa = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(mode.inherit),
        ..SecurityAttributes::default()
    };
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
    fds.write(fd0);
    fds.add(1).write(fd1);
    0
}

/// `int _pipe(int *pfds, unsigned size, int textmode)`
#[unsafe(no_mangle)]
pub extern "C" fn _pipe(pfds: Ptr, size: u32, textmode: i32) -> i32 {
    let pfds = nt_types::wide(pfds);
    pipe(State::App, pfds, size, textmode)
}

/// `_pipe` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__pipe(pfds: Ptr, size: u32, textmode: i32) -> i32 {
    let pfds = nt_types::wide(pfds);
    pipe(State::Os, pfds, size, textmode)
}

// ------------------------------------------------------------- the interpreter

/// The ASCII `ComSpec`, as `find_ascii` compares names.
const COMSPEC: &[u8] = b"ComSpec";
/// `/c` and `cmd.exe` at fixed addresses, for the child's `argv`.
static SWITCH: [u16; 3] = spawn::SWITCH;
static INTERPRETER: [u16; 8] = spawn::INTERPRETER;
/// `DUPLICATE_CLOSE_SOURCE | DUPLICATE_SAME_ACCESS`.
const DUPLICATE_MOVE: u32 = 3;
const DUPLICATE_SAME_ACCESS: u32 = 2;
const STD_INPUT_HANDLE: u32 = 0xFFFF_FFF6;

/// Start `<interp> /c <command>` (`command` wide) in `mode`, with `std`
/// as the standard handles when given (D676 item 2): `interp` is
/// started as the plain forms start a program (`.com`, `.exe`, `.bat`,
/// `.cmd` appended when it has no extension), or searched for on `PATH`
/// with `use_path`. The mode's result, or `None` with `errno` set.
fn run_interpreter(
    state: State,
    interp: u64,
    command: u64,
    mode: i32,
    use_path: bool,
    narrow: bool,
    std: Option<&[u64; 3]>,
) -> Option<i64> {
    let mut argv = [interp, SWITCH.as_ptr() as u64, command, 0].map(nt_types::narrow);
    launch(state, mode, interp, ptr::addr_of(&mut argv), 0, use_path, narrow, std)
}

/// Run `command` through the interpreter (D674 item 2, D676 item 2):
/// `ComSpec` from `state`'s table of the caller's width; when it is unset,
/// or its start fails with `ENOENT` or `EACCES`, `cmd.exe` searched for on
/// `PATH` (which no minwine prefix holds, so `ENOENT`). `errno` and
/// `_doserrno` are restored before the search. `retry` false (`_popen`,
/// native run r1 of m9_crtshell and r2 `nocomspec-missing-popen`): a
/// `ComSpec` that fails to start is the result; only an unset one falls
/// back.
fn interpret(state: State, narrow: bool, command: u64, mode: i32, std: Option<&[u64; 3]>, retry: bool) -> Option<i64> {
    let (errno_slot, dos_slot) = (state.errno(), state.doserrno());
    let saved = (errno_slot.read(), dos_slot.read());
    if let Some(comspec) = env_value(state, narrow, COMSPEC) {
        let r = run_interpreter(state, comspec.addr(), command, mode, false, narrow, std);
        drop(comspec);
        if r.is_some() || !retry || !spawn::interpreter_fallback(errno::get_in(state)) {
            return r;
        }
        errno_slot.write(saved.0);
        dos_slot.write(saved.1);
    }
    run_interpreter(state, INTERPRETER.as_ptr() as u64, command, mode, true, narrow, std)
}

/// `system(NULL)` (r3 `interp-system-null`, `nocomspec-*-system-null`):
/// 1 when `ComSpec` names an existing file; 0 when it is unset (`errno`
/// untouched); 0 with the OS error (`ENOENT`, `_doserrno` 2 or 3) when it
/// names nothing. No search on `PATH`.
fn interpreter_present(state: State, narrow: bool) -> i32 {
    let Some(comspec) = env_value(state, narrow, COMSPEC) else { return 0 };
    let a = GetFileAttributesW(comspec.addr());
    let e = GetLastError();
    drop(comspec);
    if a == u32::MAX {
        lowio::set_os_error_in(state, e);
        return 0;
    }
    1
}

/// `system` and `_wsystem` (D676 item 2): `<ComSpec> /c <command>` with
/// `_P_WAIT`, the descriptors and standard handles inherited; the exit
/// code, or -1 with `errno` (r3 `nocomspec-unset-system-x`: `ENOENT`,
/// `_doserrno` 2).
fn run_system(state: State, command: u64, wide: bool) -> i32 {
    if command == 0 {
        return interpreter_present(state, !wide);
    }
    // The narrow command's UTF-16 copy, freed on return.
    let copy = if wide {
        None
    } else {
        let Some(w) = widen(state, command) else { return -1 };
        Some(w)
    };
    let w = copy.as_ref().map_or(command, HeapBlock::addr);
    let r = interpret(state, !wide, w, P_WAIT, None, true);
    drop(copy);
    r.map_or(-1, |code| code as i32)
}

/// `int system(const char *command)`
#[unsafe(no_mangle)]
pub extern "C" fn system(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::App, command, false)
}

/// `int _wsystem(const wchar_t *command)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsystem(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::App, command, true)
}

/// `system` with the OS CRT state: its errno and its environment tables,
/// whose narrow one is the startup snapshot (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o_system(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::Os, command, false)
}

/// `_wsystem` with the OS CRT state (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o__wsystem(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::Os, command, true)
}

/// A narrow string in guest memory, as [`Text`].
struct A {
    addr: u64,
    len: usize,
}

impl Text for A {
    fn len(&self) -> usize {
        self.len
    }
    fn unit(&self, i: usize) -> u16 {
        u16::from(GuestPtr::<u8>::new(self.addr).add(i).read())
    }
}

/// An inheritable duplicate of descriptor `fd`'s handle (the standard
/// handle `which` when `fd` is not open), or the handle itself when it
/// cannot be duplicated. `(handle, duplicated)`.
fn inheritable_std(fd: i32, which: u32) -> (u64, bool) {
    let h = if lowio::flags(fd) & lowio::FOPEN != 0 { lowio::handle(fd) } else { GetStdHandle(which) };
    if h == 0 || h == u64::MAX {
        return (h, false);
    }
    let me = GetCurrentProcess();
    let mut dup = 0u64;
    if DuplicateHandle(me, h, me, ptr::addr_of(&mut dup), 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
        return (h, false);
    }
    (dup, true)
}

/// The invalid parameter `_popen` reports when no interpreter starts (r3
/// `nocomspec-*-popen`: NULL, `EBADF`, `_doserrno` 0, the handler run).
fn no_interpreter(state: State) -> u64 {
    invalid::parameter_for(state);
    errno::set_in(state, EBADF);
    state.doserrno().write(0);
    0
}

/// `_popen` and `_wpopen` (D674 item 9, D675 item 8): a pipe whose parent
/// end is not inheritable, the interpreter started on the other end as
/// its standard output (`r`) or input (`w`) with the other standard
/// handles inherited, and a stream over the parent end in the mode's text
/// or binary mode (`state`'s `_fmode` when it names neither, D888) that remembers the
/// child for `_pclose`.
fn popen(state: State, command: u64, mode: u64, wide: bool) -> u64 {
    if command == 0 || mode == 0 {
        return invalid::fail_in(state, 0);
    }
    let parsed = if wide {
        spawn::popen_mode(&W::at(mode))
    } else {
        spawn::popen_mode(&A { addr: mode, len: ptr::strlen(mode) })
    };
    let Some(m) = parsed else { return invalid::fail_in(state, 0) };
    if m.stray {
        // r3 popen-rplus: the handler runs, and the stream is still made.
        invalid::fail_in(state, ());
    }
    let text = m.text.unwrap_or(startup::fmode_in(state) & lowio::O_BINARY == 0);
    // The narrow command's UTF-16 copy, freed on return.
    let copy = if wide {
        None
    } else {
        let Some(w) = widen(state, command) else { return 0 };
        Some(w)
    };
    let w = copy.as_ref().map_or(command, HeapBlock::addr);
    let r = popen_wide(state, w, m.write, text, !wide);
    drop(copy);
    r
}

fn popen_wide(state: State, command: u64, write: bool, text: bool, narrow: bool) -> u64 {
    let (mut read_end, mut write_end) = (0u64, 0u64);
    if CreatePipe(ptr::addr_of(&mut read_end), ptr::addr_of(&mut write_end), 0, 0) == 0 {
        lowio::set_os_error_in(state, GetLastError());
        return 0;
    }
    let (parent, child_end) = if write { (write_end, read_end) } else { (read_end, write_end) };
    // The child's end becomes inheritable; the parent's stays private, so
    // no child holds it and the reader sees the end of the pipe.
    let me = GetCurrentProcess();
    let mut child = 0u64;
    if DuplicateHandle(me, child_end, me, ptr::addr_of(&mut child), 0, 1, DUPLICATE_MOVE) == 0 {
        lowio::set_os_error_in(state, GetLastError());
        CloseHandle(child_end);
        CloseHandle(parent);
        return 0;
    }
    let mut f = lowio::FPIPE | lowio::FNOINHERIT;
    if text {
        f |= lowio::FTEXT;
    }
    let fd = lowio::allocate_in(state, parent, f);
    if fd < 0 {
        CloseHandle(child);
        CloseHandle(parent);
        return 0;
    }
    let file = stdio::open_child_stream(fd, write);
    if file == 0 {
        lowio::_close(fd);
        CloseHandle(child);
        errno::set_in(state, EMFILE);
        return 0;
    }
    // The child's standard input (`w`) or output (`r`) is the pipe.
    let piped = if write { 0 } else { 1 };
    let mut std = [0u64; 3];
    let mut owned = [false; 3];
    for i in 0..3 {
        if i == piped {
            std[i] = child;
        } else {
            (std[i], owned[i]) = inheritable_std(i as i32, STD_INPUT_HANDLE - i as u32);
        }
    }
    let process = interpret(state, narrow, command, P_NOWAIT, Some(&std), false);
    CloseHandle(child);
    for i in 0..3 {
        if owned[i] {
            CloseHandle(std[i]);
        }
    }
    match process {
        Some(h) => {
            stdio::set_child(file, h as u64);
            file
        }
        None => {
            stdio::fclose(nt_types::narrow(file));
            no_interpreter(state)
        }
    }
}

/// `FILE *_popen(const char *command, const char *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _popen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::App, command, mode, false)
}

/// `FILE *_wpopen(const wchar_t *command, const wchar_t *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _wpopen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::App, command, mode, true)
}

/// `_popen` with the OS CRT state (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o__popen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::Os, command, mode, false)
}

/// `_wpopen` with the OS CRT state (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o__wpopen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::Os, command, mode, true)
}

/// `_pclose` (D675 item 8): close the stream, wait for its child and give
/// its full exit status. NULL is an invalid parameter (`EINVAL`); a
/// stream `_popen` did not make is -1 with `EBADF` and stays open (r3
/// `interp-pclose-fopen`). A failed wait is `_cwait`'s -1.
fn pclose(state: State, file: u64) -> i32 {
    if file == 0 {
        return invalid::fail_in(state, -1);
    }
    let Some(h) = stdio::close_child_stream(file) else {
        errno::set_in(state, EBADF);
        return -1;
    };
    let mut code = 0u32;
    if cwait(state, ptr::addr_of(&mut code), h) == -1 {
        return -1;
    }
    code as i32
}

/// `int _pclose(FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn _pclose(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    pclose(State::App, file)
}

/// `_pclose` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__pclose(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    pclose(State::Os, file)
}

// ------------------------------------------------------------- modules

/// `intptr_t _loaddll(char *name)`: `LoadLibraryA`; `errno` untouched
/// (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _loaddll(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    LoadLibraryA(name)
}

/// `int _unloaddll(intptr_t handle)`: 0, or `GetLastError` when
/// `FreeLibrary` fails (r2: 126 for a bad handle).
#[unsafe(no_mangle)]
pub extern "C" fn _unloaddll(h: Ptr) -> i32 {
    let h = nt_types::wide(h);
    if FreeLibrary(h) != 0 { 0 } else { GetLastError() as i32 }
}

/// `int (*_getdllprocaddr(intptr_t handle, char *name, intptr_t
/// ordinal))(void)`: a name with ordinal -1, or an ordinal (0 to 65,535)
/// with a NULL name; any other combination is NULL (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _getdllprocaddr(h: Ptr, name: Ptr, ordinal: SPtr) -> u64 {
    let h = nt_types::wide(h);
    let name = nt_types::wide(name);
    let ordinal = nt_types::wide_s(ordinal) as i64;
    match (name, ordinal) {
        (0, 0..=0xFFFF) => GetProcAddress(h, ordinal as u64),
        (0, _) => 0,
        (_, -1) => GetProcAddress(h, name),
        _ => 0,
    }
}
