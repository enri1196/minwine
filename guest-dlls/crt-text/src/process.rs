//! Child processes for the calling runtime (D1329): the wide core of every
//! spawn and exec form, `_cwait`, and the command interpreter `system` and
//! `_popen` start (D674, D675, D676). ucrtbase's `process.rs` has the rules.

use alloc::vec::Vec;

use crt::spawn::{self, Kind, Text};
use guest_common::ptr::{self, GuestPtr, PTR_BYTES};
use nt_types::abi::{ProcessInformation, StartupInfoW};

use crate::environ::{self, table_slot};
use crate::errno::{self, ECHILD, ENOMEM};
use crate::imports::{
    CloseHandle, CreateProcessW, FreeEnvironmentStringsW, GetEnvironmentStringsW, GetExitCodeProcess,
    GetFileAttributesW, GetLastError, HeapBlock, MultiByteToWideChar, ProcessHeap, SetLastError, WaitForSingleObject,
};
use crate::invalid;
use crate::runtime::Runtime;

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
pub struct W {
    addr: u64,
    len: usize,
}

impl W {
    pub fn at(addr: u64) -> W {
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
fn block(state: impl Runtime, size: u64) -> Option<HeapBlock> {
    let b = HeapBlock::new(size.max(1));
    if b.is_none() {
        errno::set_in(state, ENOMEM);
    }
    b
}

/// `n` zeros in a `Vec` on the process heap, ucrtbase's own scratch (D688
/// rule 7), or `None` with `ENOMEM` in `state`.
fn zeros<T: Copy + Default>(state: impl Runtime, n: usize) -> Option<Vec<T, ProcessHeap>> {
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
fn fail_dos(state: impl Runtime, dos: u32) -> i64 {
    state.set_os_error(dos);
    -1
}

fn count(list: u64) -> usize {
    let mut n = 0;
    while table_slot(list, n as u64).read() != 0 {
        n += 1;
    }
    n
}

/// A UTF-16 heap copy of the narrow string `s` in the CRT's code page.
pub fn widen(state: impl Runtime, s: u64) -> Option<HeapBlock> {
    let cp = state.file_codepage();
    let n = MultiByteToWideChar(cp, 0, s, -1, 0, 0);
    if n <= 0 {
        state.set_os_error(GetLastError());
        return None;
    }
    let w = block(state, 2 * n as u64)?;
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
fn widen_list(state: impl Runtime, list: u64) -> Option<WideList> {
    if list == 0 {
        return Some(WideList(None));
    }
    let n = count(list) as u64;
    let wide = WideList(Some(block(state, PTR_BYTES * (n + 1))?));
    let table = wide.addr();
    for i in 0..n {
        let Some(w) = widen(state, table_slot(list, i).read()) else {
            // The table ends here: it frees the copies before this one.
            table_slot(table, i).write(0);
            return None;
        };
        // The table's from here.
        table_slot(table, i).write(w.into_raw());
    }
    table_slot(table, n).write(0);
    Some(wide)
}

/// The value of the ASCII `name` in `state`'s environment table of the
/// caller's width, as a UTF-16 heap copy (`None` when absent).
fn env_value(state: impl Runtime, narrow: bool, name: &[u8]) -> Option<HeapBlock> {
    let table = environ::table_of(state, !narrow);
    let v = environ::find_ascii(table, name, if narrow { 1 } else { 2 });
    if v == 0 {
        return None;
    }
    if narrow {
        return widen(state, v);
    }
    let n = ptr::wcslen(v) as u64 + 1;
    let copy = block(state, 2 * n)?;
    ptr::copy(copy.addr(), v, 2 * n);
    Some(copy)
}

/// The environment block for the wide `envp` (D676 items 1 and 6), or the
/// Win32 error.
fn environment_block(state: impl Runtime, envp: u64, narrow: bool) -> Result<HeapBlock, u32> {
    let n = count(envp);
    let entry = |i: usize| W::at(table_slot(envp, i as u64).read());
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
        let block = block(state, 2 * units as u64).ok_or(8u32)?;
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
fn descriptor_table(
    state: impl Runtime,
    mode: i32,
    std: Option<&[u64; 3]>,
) -> Option<(Option<Vec<u8, ProcessHeap>>, u16)> {
    if std.is_some() {
        return Some((None, 0));
    }
    let count = state.descriptors().clamp(crt::fdinherit::NATIVE_COUNT, crt::fdinherit::MAX_COUNT);
    let len = crt::fdinherit::encoded_len(count)?;
    let mut buf = zeros(state, len)?;
    let first = if mode == P_DETACH { 3 } else { 0 };
    crt::fdinherit::encode(count, |fd| if fd < first { None } else { state.inherited(fd) }, &mut buf)?;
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
fn spawn_wide(state: impl Runtime, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool, narrow: bool) -> i64 {
    launch(state, mode, name, argv, envp, use_path, narrow, None).unwrap_or(-1)
}

/// [`spawn_wide`], with `std` as the child's standard handles when given
/// (`_popen`): the mode's result, or `None` once `errno` is set in `state`
/// (a `_P_WAIT` child's exit code may itself be -1).
#[allow(clippy::too_many_arguments)]
fn launch(
    state: impl Runtime,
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
    let arg = |i: usize| W::at(table_slot(argv, i as u64).read());
    let mut units = 0usize;
    if let Err(e) = spawn::join(n, arg, |_| units += 1) {
        SetLastError(e);
        fail_dos(state, e);
        return None;
    }
    let line = block(state, 2 * units as u64)?;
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
            state.flush_all();
            state.exit_now(0)
        }
    })
}

/// The argument checks of the wide forms (D675 item 2), then the core.
pub fn spawn_w(state: impl Runtime, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool) -> i64 {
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
pub fn spawn_a(state: impl Runtime, mode: i32, name: u64, argv: u64, envp: u64, use_path: bool) -> i64 {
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
pub fn envp_after(va: u64) -> u64 {
    table_slot(va, count(va) as u64 + 1).read()
}

/// `_cwait` (D675 item 4): wait, store the exit code, close the handle and
/// return it. `action` is ignored, and the handle is not checked to be a
/// process (an event gives `*termstat` 0). A handle the wait refuses is
/// -1 with `*termstat` -1 and `ECHILD` (`_doserrno` 6), or the mapped
/// error (r2/r3 `modes-cwait-closed`, `modes-cwait-null`).
pub fn cwait(state: impl Runtime, termstat: u64, h: u64) -> i64 {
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

/// The ASCII `ComSpec`, as `find_ascii` compares names.
const COMSPEC: &[u8] = b"ComSpec";

/// `/c` and `cmd.exe` at fixed addresses, for the child's `argv`.
static SWITCH: [u16; 3] = spawn::SWITCH;

static INTERPRETER: [u16; 8] = spawn::INTERPRETER;

/// Start `<interp> /c <command>` (`command` wide) in `mode`, with `std`
/// as the standard handles when given (D676 item 2): `interp` is
/// started as the plain forms start a program (`.com`, `.exe`, `.bat`,
/// `.cmd` appended when it has no extension), or searched for on `PATH`
/// with `use_path`. The mode's result, or `None` with `errno` set.
fn run_interpreter(
    state: impl Runtime,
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
pub fn interpret(
    state: impl Runtime,
    narrow: bool,
    command: u64,
    mode: i32,
    std: Option<&[u64; 3]>,
    retry: bool,
) -> Option<i64> {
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
fn interpreter_present(state: impl Runtime, narrow: bool) -> i32 {
    let Some(comspec) = env_value(state, narrow, COMSPEC) else { return 0 };
    let a = GetFileAttributesW(comspec.addr());
    let e = GetLastError();
    drop(comspec);
    if a == u32::MAX {
        state.set_os_error(e);
        return 0;
    }
    1
}

/// `system` and `_wsystem` (D676 item 2): `<ComSpec> /c <command>` with
/// `_P_WAIT`, the descriptors and standard handles inherited; the exit
/// code, or -1 with `errno` (r3 `nocomspec-unset-system-x`: `ENOENT`,
/// `_doserrno` 2).
pub fn run_system(state: impl Runtime, command: u64, wide: bool) -> i32 {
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
