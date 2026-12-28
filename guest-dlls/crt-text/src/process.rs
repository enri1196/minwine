//! Child processes for the calling runtime (D1329): the wide core of every
//! spawn and exec form, `_cwait`, and the command interpreter `system` and
//! `_popen` start (D674, D675, D676). ucrtbase's `process.rs` has the rules.

use alloc::vec::Vec;

use crt::spawn::{self, Kind, Text};
use guest_common::handle::Handle;
use guest_common::ptr::{GuestPtr, start_of, start_of_mut};
use nt_types::abi::{ProcessInformation, StartupInfoW};

use crate::block::Block;
use crate::environ::{self, EnvUnit, OsStrings, Table};
use crate::errno::{self, ECHILD, ENOMEM};
use crate::imports::{
    CloseHandle, CreateProcessW, GetExitCodeProcess, GetFileAttributesW, GetLastError, ProcessHeap, SetLastError,
    WaitForSingleObject,
};
use crate::invalid;
use crate::runtime::Runtime;
use crate::unit::{Unit, answer, touch};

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

/// A wide string and its length, measured once.
#[derive(Clone, Copy)]
struct W {
    at: GuestPtr<u16>,
    len: usize,
}

impl W {
    fn at(at: GuestPtr<u16>) -> W {
        W { at, len: u16::length(at) }
    }
}

impl Text for W {
    fn len(&self) -> usize {
        self.len
    }
    fn unit(&self, i: usize) -> u16 {
        self.at.add(i).read()
    }
}

/// Scratch of the runtime's own, on the process heap (D688 rule 7).
type Scratch<T> = Vec<T, ProcessHeap>;

/// `v` at the end of `list`, or `None` with `ENOMEM` in `state`.
fn push<T>(state: impl Runtime, list: &mut Scratch<T>, v: T) -> Option<()> {
    if list.try_reserve(1).is_err() {
        errno::set_in(state, ENOMEM);
        return None;
    }
    list.push(v);
    Some(())
}

/// `n` zeros, or `None` with `ENOMEM` in `state`.
fn zeros<T: Copy + Default>(state: impl Runtime, n: usize) -> Option<Scratch<T>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    if v.try_reserve_exact(n).is_err() {
        errno::set_in(state, ENOMEM);
        return None;
    }
    v.resize(n, T::default());
    Some(v)
}

/// Text that is made a unit at a time. It grows as it is made: the program's
/// strings behind it may change length meanwhile (D1461).
struct Growing {
    text: Scratch<u16>,
    /// There was no memory for a unit.
    failed: bool,
}

impl Growing {
    fn new() -> Growing {
        Growing { text: Vec::new_in(ProcessHeap::new()), failed: false }
    }

    fn put(&mut self, u: u16) {
        self.failed |= self.text.try_reserve(1).is_err();
        if !self.failed {
            self.text.push(u);
        }
    }

    /// The text, or `None` with `ENOMEM` in `state`.
    fn finish(self, state: impl Runtime) -> Option<Scratch<u16>> {
        if self.failed {
            errno::set_in(state, ENOMEM);
            return None;
        }
        Some(self.text)
    }
}

/// Record the Win32 error `dos` in `state` (`_doserrno` and `errno`).
fn fail_dos(state: impl Runtime, dos: u32) -> isize {
    state.os_error(dos);
    -1
}

/// A UTF-16 copy of the string `s`, a narrow one in the CRT's code page.
pub fn widen<S: Runtime, U: EnvUnit>(state: S, s: GuestPtr<U>) -> Option<Block<S, u16>> {
    U::to_wide(state, state.file_codepage(), s)
}

/// UTF-16 copies of a program's table of strings, which it may change
/// meanwhile.
struct WideList<S: Runtime>(Scratch<Block<S, u16>>);

impl<S: Runtime> WideList<S> {
    fn new<U: EnvUnit>(state: S, list: Table<U>) -> Option<WideList<S>> {
        let mut copies = WideList(Vec::new_in(ProcessHeap::new()));
        for i in 0.. {
            let s = list.add(i).read();
            if s.is_null() {
                break;
            }
            push(state, &mut copies.0, widen(state, s)?)?;
        }
        Some(copies)
    }

    fn get(&self, i: usize) -> W {
        W::at(self.0[i].ptr())
    }
}

/// The value of the ASCII `name` in `state`'s environment table of the
/// caller's width `U`, as a UTF-16 copy (`None` when absent).
fn env_value<U: EnvUnit, S: Runtime>(state: S, name: &[u8]) -> Option<Block<S, u16>> {
    environ::with_value::<U, _>(state, name, |value| widen(state, value?))
}

/// The environment block for the `envp` copied to `entries` (D676 items 1 and
/// 6), or the Win32 error.
fn environment_block<S: Runtime>(state: S, value: Value<S>, entries: &WideList<S>) -> Result<Scratch<u16>, u32> {
    const NO_MEMORY: u32 = 8;
    // The process's own "=" variables come first: copied from the OS block.
    let os = OsStrings::get();
    let mut drives = Vec::new_in(ProcessHeap::new());
    for s in os.iter().flat_map(|os| environ::block_strings(os.ptr())).filter(|&s| environ::is_drive(s)) {
        push(state, &mut drives, W::at(s)).ok_or(NO_MEMORY)?;
    }
    let root = value(state, b"SystemRoot");
    let root = root.as_ref().map(|r| W::at(r.ptr()));
    let mut block = Growing::new();
    let (n, nd) = (entries.0.len(), drives.len());
    spawn::env_block(n, |i| entries.get(i), nd, |i| drives[i], root.as_ref(), |u| block.put(u))?;
    block.finish(state).ok_or(NO_MEMORY)
}

/// The descriptor table a child gets (D675 item 8): 64 entries, or as many
/// as the open descriptors need. A `_P_DETACH` child gets 0 to 2 as closed
/// (r3 `modes-detach`: the detached child's stdout reached nothing). A
/// `_popen` child, whose standard handles are explicit, gets none (D679).
/// `None` when it cannot be made.
fn descriptor_table(state: impl Runtime, mode: i32, std: Option<&[Handle; 3]>) -> Option<Scratch<u8>> {
    if std.is_some() {
        return Some(Vec::new_in(ProcessHeap::new()));
    }
    let count = state.descriptors().clamp(crt::fdinherit::NATIVE_COUNT, crt::fdinherit::MAX_COUNT);
    let len = crt::fdinherit::encoded_len(count)?;
    let mut buf = zeros(state, len)?;
    let first = if mode == P_DETACH { 3 } else { 0 };
    crt::fdinherit::encode(count, |fd| if fd < first { None } else { state.inherited(fd) }, &mut buf)?;
    Some(buf)
}

/// What a search candidate is.
fn kind(candidate: &[u16]) -> Kind {
    match GetFileAttributesW(start_of(candidate)) {
        u32::MAX => Kind::Missing,
        a if a & FILE_ATTRIBUTE_DIRECTORY != 0 => Kind::Directory,
        _ => Kind::File,
    }
}

/// A child's process or thread, closed when this goes.
struct Owned(Handle);

impl Owned {
    /// The handle for the program, which closes it itself.
    fn into_raw(self) -> Handle {
        let h = self.0;
        core::mem::forget(self);
        h
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        CloseHandle(self.0);
    }
}

/// `CreateProcessW` of `app` with the prepared line, block and table, and
/// `std` as the standard handles when given (`STARTF_USESTDHANDLES`): the
/// process, or the Win32 error.
fn create(
    app: &[u16],
    line: &mut [u16],
    block: Option<&[u16]>,
    table: &[u8],
    mode: i32,
    std: Option<&[Handle; 3]>,
) -> Result<Owned, u32> {
    let mut si = StartupInfoW { cb: size_of::<StartupInfoW>() as u32, ..StartupInfoW::default() };
    if !table.is_empty() {
        si.cb_reserved2 = table.len() as u16;
        si.reserved2 = nt_types::narrow(start_of(table).addr());
    }
    if let Some(std) = std {
        let [input, output, error] = std.map(|h| nt_types::narrow(h.wide()));
        si.flags = STARTF_USESTDHANDLES;
        si.std_input = input;
        si.std_output = output;
        si.std_error = error;
    }
    let mut pi = ProcessInformation::default();
    let mut flags = 0;
    if block.is_some() {
        flags |= CREATE_UNICODE_ENVIRONMENT;
    }
    if mode == P_DETACH {
        flags |= DETACHED_PROCESS;
    }
    if CreateProcessW(
        start_of(app),
        start_of_mut(line),
        GuestPtr::null(),
        GuestPtr::null(),
        1,
        flags,
        block.map_or(GuestPtr::null(), start_of),
        GuestPtr::null(),
        GuestPtr::of(&mut si),
        GuestPtr::of(&mut pi),
    ) == 0
    {
        return Err(GetLastError());
    }
    let [process, thread] = [pi.process, pi.thread].map(|h| Owned(Handle::from_wide(nt_types::wide_s(h))));
    drop(thread);
    Ok(process)
}

/// How a child is started: [`P_WAIT`] to [`P_DETACH`], whether the name is
/// searched for on `PATH`, and the standard handles it gets when given
/// (`_popen`).
#[derive(Clone, Copy)]
struct How<'a> {
    mode: i32,
    use_path: bool,
    std: Option<&'a [Handle; 3]>,
}

/// A variable of the state's environment, in the caller's width ([`env_value`]).
type Value<S> = fn(S, &[u8]) -> Option<Block<S, u16>>;

/// The core of every spawn and exec form, after the argument checks. `PATH` and
/// `SystemRoot` are what `value` gives. The mode's result, or `None` once `errno` is set in `state`
/// (a `_P_WAIT` child's exit code may itself be -1).
fn launch<S: Runtime>(
    state: S,
    value: Value<S>,
    how: How<'_>,
    name: W,
    args: (usize, &dyn Fn(usize) -> W),
    envp: Option<&WideList<S>>,
) -> Option<isize> {
    let How { mode, use_path, std } = how;
    if !(P_WAIT..=P_DETACH).contains(&mode) {
        return invalid::fail_in(state, None);
    }
    let saved = GetLastError();
    let refuse = |e| {
        SetLastError(e);
        fail_dos(state, e);
    };
    let mut line = Growing::new();
    spawn::join(args.0, args.1, |u| line.put(u)).map_err(refuse).ok()?;
    let mut line = line.finish(state)?;
    let block = match envp {
        None => None,
        Some(entries) => Some(environment_block(state, value, entries).map_err(refuse).ok()?),
    };
    let path = if use_path { value(state, b"PATH") } else { None };
    let path_text = path.as_ref().map(|p| W::at(p.ptr()));
    let table = descriptor_table(state, mode, std);
    let mut candidates = zeros::<u16>(state, CANDIDATE_UNITS);
    let result = match (&table, &mut candidates) {
        (Some(table), Some(candidates)) => {
            spawn::search(&name, path_text.as_ref(), use_path, candidates, kind, |app| {
                create(app, &mut line, block.as_deref(), table, mode, std)
            })
        }
        _ => Err(8),
    };
    // Freed before the child is waited for or the process ends (exec).
    drop((line, block, path, table, candidates));
    let process = match result {
        Ok(process) => process,
        Err(e) => {
            fail_dos(state, e);
            return None;
        }
    };
    SetLastError(saved);
    if std.is_none() {
        // Native run C22.
        state.doserrno().write(0);
    }
    Some(match mode {
        P_WAIT => {
            WaitForSingleObject(process.0, INFINITE);
            let mut code = 0u32;
            GetExitCodeProcess(process.0, GuestPtr::of(&mut code));
            drop(process);
            SetLastError(saved);
            code as i32 as isize
        }
        P_NOWAIT | P_NOWAITO => process.into_raw().wide() as isize,
        P_DETACH => {
            drop(process);
            SetLastError(saved);
            0
        }
        _ => {
            // P_OVERLAY (D676 item 4): the streams are flushed, the
            // on-exit tables are not run, and the exit code is 0.
            drop(process);
            state.flush_all();
            state.exit_now(0)
        }
    })
}

/// The spawn and exec forms: the argument checks (D675 item 2), then the core
/// over copies of the program's strings. A process's handle or its exit code, or
/// -1.
pub fn spawn_in<U: EnvUnit>(
    state: impl Runtime,
    mode: i32,
    name: GuestPtr<U>,
    argv: Table<U>,
    envp: Table<U>,
    use_path: bool,
) -> isize {
    let empty = |s: GuestPtr<U>| s.is_null() || U::length(s) == 0;
    if empty(name) || argv.is_null() || empty(argv.read()) {
        return invalid::fail_in(state, -1);
    }
    environ::entries(argv).chain(environ::entries(envp)).for_each(touch);
    let Some(name) = widen(state, name) else { return -1 };
    let Some(args) = WideList::new(state, argv) else { return -1 };
    let envp = if envp.is_null() {
        None
    } else {
        let Some(entries) = WideList::new(state, envp) else { return -1 };
        Some(entries)
    };
    let how = How { mode, use_path, std: None };
    launch(state, env_value::<U, _>, how, W::at(name.ptr()), (args.0.len(), &|i| args.get(i)), envp.as_ref())
        .unwrap_or(-1)
}

/// The `envp` after the NULL that ends the arguments `args` of a variadic
/// form.
pub fn envp_after<U>(args: Table<U>) -> Table<U> {
    args.add(environ::entries(args).count() + 1).read().cast()
}

/// `_cwait` (D675 item 4): wait, store the exit code, close the handle and
/// return it. `action` is ignored, and the handle is not checked to be a
/// process (an event gives `*termstat` 0). A handle the wait refuses is
/// -1 with `*termstat` -1 and `ECHILD` (`_doserrno` 6), or the mapped
/// error (r2/r3 `modes-cwait-closed`, `modes-cwait-null`). -1 and -2, the
/// calling process and thread, would never end: `ECHILD` at once, and nothing
/// else (native runs C2 and C4, D1461).
pub fn cwait<R: Runtime>(state: R, termstat: GuestPtr<i32>, h: Handle) -> isize {
    if [-1, -2].map(|h: i64| Handle::from_wide(h as u64)).contains(&h) {
        // ucrtbase's code is -1 by now, msvcrt's as it was (native run C4).
        if !R::LEGACY {
            answer(termstat, -1);
        }
        errno::set_in(state, ECHILD);
        return -1;
    }
    if WaitForSingleObject(h, INFINITE) == WAIT_FAILED {
        let e = GetLastError();
        answer(termstat, -1);
        if e == ERROR_INVALID_HANDLE {
            state.doserrno().write(e);
            errno::set_in(state, ECHILD);
            return -1;
        }
        return fail_dos(state, e);
    }
    let mut code = 0u32;
    GetExitCodeProcess(h, GuestPtr::of(&mut code));
    answer(termstat, code as i32);
    CloseHandle(h);
    h.wide() as isize
}

/// The variable that names the interpreter.
const COMSPEC: &[u8] = b"ComSpec";

/// `/c` and `cmd.exe`.
static SWITCH: [u16; 3] = spawn::SWITCH;

static INTERPRETER: [u16; 8] = spawn::INTERPRETER;

/// Start `<interp> /c <command>` (D676 item 2): `interp` is
/// started as the plain forms start a program (`.com`, `.exe`, `.bat`,
/// `.cmd` appended when it has no extension), or searched for on `PATH`
/// with `use_path`. The mode's result, or `None` with `errno` set.
fn run_interpreter<S: Runtime>(state: S, value: Value<S>, how: How<'_>, interp: W, command: W) -> Option<isize> {
    let args = [interp, W::at(start_of(&SWITCH)), command];
    launch(state, value, how, interp, (args.len(), &|i| args[i]), None)
}

/// Run `command` through the interpreter (D674 item 2, D676 item 2):
/// `ComSpec` from `state`'s table of the caller's width `U`; when it is unset,
/// or its start fails with `ENOENT` or `EACCES`, `cmd.exe` searched for on
/// `PATH` (which no minwine prefix holds, so `ENOENT`). `errno` and
/// `_doserrno` are restored before the search. `retry` false (`_popen`,
/// native run r1 of m9_crtshell and r2 `nocomspec-missing-popen`): a
/// `ComSpec` that fails to start is the result; only an unset one falls
/// back.
pub fn interpret<U: EnvUnit>(
    state: impl Runtime,
    command: GuestPtr<u16>,
    mode: i32,
    std: Option<&[Handle; 3]>,
    retry: bool,
) -> Option<isize> {
    interpret_with(state, env_value::<U, _>, W::at(command), mode, std, retry)
}

fn interpret_with<S: Runtime>(
    state: S,
    value: Value<S>,
    command: W,
    mode: i32,
    std: Option<&[Handle; 3]>,
    retry: bool,
) -> Option<isize> {
    let (errno_slot, dos_slot) = (state.errno(), state.doserrno());
    let saved = (errno_slot.read(), dos_slot.read());
    if let Some(comspec) = value(state, COMSPEC) {
        let r = run_interpreter(state, value, How { mode, use_path: false, std }, W::at(comspec.ptr()), command);
        drop(comspec);
        if r.is_some() || !retry || !spawn::interpreter_fallback(errno::get_in(state)) {
            return r;
        }
        errno_slot.write(saved.0);
        dos_slot.write(saved.1);
    }
    run_interpreter(state, value, How { mode, use_path: true, std }, W::at(start_of(&INTERPRETER)), command)
}

/// `system(NULL)` (r3 `interp-system-null`, `nocomspec-*-system-null`):
/// 1 when `ComSpec` names an existing file; 0 when it is unset (`errno`
/// untouched); 0 with the OS error (`ENOENT`, `_doserrno` 2 or 3) when it
/// names nothing. No search on `PATH`.
fn interpreter_present<U: EnvUnit>(state: impl Runtime) -> i32 {
    let Some(comspec) = env_value::<U, _>(state, COMSPEC) else { return 0 };
    let a = GetFileAttributesW(comspec.ptr());
    let e = GetLastError();
    drop(comspec);
    if a == u32::MAX {
        state.os_error(e);
        return 0;
    }
    1
}

/// `system` and `_wsystem` (D676 item 2): `<ComSpec> /c <command>` with
/// `_P_WAIT`, the descriptors and standard handles inherited; the exit
/// code, or -1 with `errno` (r3 `nocomspec-unset-system-x`: `ENOENT`,
/// `_doserrno` 2).
pub fn run_system<U: EnvUnit>(state: impl Runtime, command: GuestPtr<U>) -> i32 {
    if command.is_null() {
        return interpreter_present::<U>(state);
    }
    let Some(command) = widen(state, command) else { return -1 };
    interpret::<U>(state, command.ptr(), P_WAIT, None, true).map_or(-1, |code| code as i32)
}
