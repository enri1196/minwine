//! The debugger's functions (D1326), over `DbgUi*` of ntdll: a thread's debug
//! object is made by its first `CreateProcess` with a debug flag or
//! `DebugActiveProcess`, and its debuggees end with it unless
//! `DebugSetProcessKillOnExit` says otherwise. And `OutputDebugString`.
//!
//! The process and thread handles of the create events are the system's
//! (Learn): kernelbase keeps them in a list at `TEB.DbgSsReserved[0]` and
//! closes them when the matching exit event is continued, or the debugger lets
//! the process go. The file handles are the debugger's to close.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u16};
use nt_types::abi::{ClientId, Peb, Teb};
use nt_types::debug::{self as dbg, DebugEvent, Kept, WaitStateChange, event};
use nt_types::sync::process as pr;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};

use crate::base::{self, FALSE, TRUE, err, fail};
use crate::imports::{self, HeapBlock};

/// `ERROR_SEM_TIMEOUT`, `WaitForDebugEvent`'s when no event comes.
const SEM_TIMEOUT: u32 = 121;
const INFINITE: u32 = u32::MAX;

// ------------------------------------------------------------ the handles

fn list() -> GuestPtr<Ptr> {
    field!(ptr::this_teb(), Teb.dbg_ss_reserved).cast::<Ptr>()
}

fn keep(handle: Ptr, process_id: u32, thread_id: u32) {
    if handle == 0 {
        return;
    }
    // Without memory the handle stays open.
    let Some(block) = HeapBlock::new(size_of::<Kept>() as u64) else { return };
    let kept = Kept { next: wide(list().read()), handle: wide_s(handle), process_id, thread_id, ended: 0, _pad: 0 };
    GuestPtr::<Kept>::new(block.addr()).write(kept);
    list().write(narrow(block.into_raw()));
}

/// Look at each handle: `ended` says whether its thread or process ended with
/// the event of this thread.
fn mark(mut ended: impl FnMut(&Kept) -> bool) {
    let mut at = wide(list().read());
    while at != 0 {
        let p = GuestPtr::<Kept>::new(at);
        let mut k = p.read();
        if ended(&k) {
            k.ended = 1;
            p.write(k);
        }
        at = k.next;
    }
}

/// Close the handles that `gone` says are done with.
fn close(gone: impl Fn(&Kept) -> bool) {
    let (mut before, mut at) = (0u64, wide(list().read()));
    while at != 0 {
        let k = GuestPtr::<Kept>::new(at).read();
        if gone(&k) {
            match before {
                0 => list().write(narrow(k.next)),
                b => field!(GuestPtr::<Kept>::new(b), Kept.next).write(k.next),
            }
            imports::NtClose(k.handle);
            drop(HeapBlock::from_raw(at));
        } else {
            before = at;
        }
        at = k.next;
    }
}

/// Remember, or mark, the handles that go with the event `e`.
fn follow(e: &DebugEvent) {
    let (process, thread) = (e.process_id, e.thread_id);
    match e.code {
        event::CREATE_PROCESS => {
            keep(e.u[1], process, 0);
            keep(e.u[2], process, thread);
        }
        event::CREATE_THREAD => keep(e.u[0], process, thread),
        event::EXIT_THREAD => mark(|k| k.process_id == process && k.thread_id == thread),
        // Its last thread has no exit event of its own.
        event::EXIT_PROCESS => mark(|k| k.process_id == process && (k.thread_id == 0 || k.thread_id == thread)),
        _ => {}
    }
}

// ------------------------------------------------------------ the events

fn wait(out: Ptr, milliseconds: u32, unicode: bool) -> u32 {
    let mut left = -(i64::from(milliseconds) * 10_000);
    let timeout = if milliseconds == INFINITE { 0 } else { addr_of(&mut left) };
    let mut change = WaitStateChange::default();
    let status = loop {
        // Alertable; an APC does not end the wait, which starts again (Learn
        // has no such result of the function).
        match NtStatus(imports::DbgUiWaitStateChange(addr_of(&mut change), timeout)) {
            NtStatus::ALERTED | NtStatus::USER_APC => {}
            s => break s,
        }
    };
    if status == NtStatus::TIMEOUT {
        return fail(SEM_TIMEOUT);
    }
    if !status.is_success() {
        return base::bool_of(status.to_raw());
    }
    let mut e = DebugEvent::default();
    let (from, to) = (addr_of(&mut change), addr_of(&mut e));
    let s = if unicode {
        imports::DbgUiConvertStateChangeStructureEx(from, to)
    } else {
        imports::DbgUiConvertStateChangeStructure(from, to)
    };
    if !NtStatus(s).is_success() {
        return base::bool_of(s);
    }
    let e = GuestPtr::<DebugEvent>::new(to).read();
    follow(&e);
    GuestPtr::<DebugEvent>::new(wide(out)).write(e);
    TRUE
}

/// `BOOL WaitForDebugEvent(LPDEBUG_EVENT lpDebugEvent, DWORD
/// dwMilliseconds)`: the strings of `OutputDebugStringW` come in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn WaitForDebugEvent(e: Ptr, milliseconds: u32) -> u32 {
    wait(e, milliseconds, false)
}

/// `BOOL WaitForDebugEventEx(LPDEBUG_EVENT lpDebugEvent, DWORD
/// dwMilliseconds)`: they come in Unicode.
#[unsafe(no_mangle)]
pub extern "system" fn WaitForDebugEventEx(e: Ptr, milliseconds: u32) -> u32 {
    wait(e, milliseconds, true)
}

/// `BOOL ContinueDebugEvent(DWORD dwProcessId, DWORD dwThreadId, DWORD
/// dwContinueStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn ContinueDebugEvent(process_id: u32, thread_id: u32, status: u32) -> u32 {
    let mut id = ClientId { unique_process: narrow(process_id.into()), unique_thread: narrow(thread_id.into()) };
    let s = imports::DbgUiContinue(addr_of(&mut id), status);
    // One to be replied to later comes again.
    if NtStatus(s).is_success() && NtStatus(status) != NtStatus::DBG_REPLY_LATER {
        // What ended with the thread whose event it was.
        let of = |k: &Kept| k.process_id == process_id && (k.thread_id == 0 || k.thread_id == thread_id);
        close(|k| k.ended != 0 && of(k));
    }
    base::bool_of(s)
}

// ------------------------------------------------------------ attaching

/// `f` of a handle to the process `pid` with what debugging it needs.
fn with_process(pid: u32, f: impl FnOnce(u64) -> u32) -> u32 {
    const ACCESS: u32 =
        pr::CREATE_THREAD | pr::VM_OPERATION | pr::VM_READ | pr::VM_WRITE | pr::QUERY_INFORMATION | pr::SUSPEND_RESUME;
    let h = wide_s(crate::create::OpenProcess(ACCESS, FALSE, pid) as SPtr);
    if h == 0 {
        return FALSE;
    }
    let s = f(h);
    imports::NtClose(h);
    base::bool_of(s)
}

/// `BOOL DebugActiveProcess(DWORD dwProcessId)`
#[unsafe(no_mangle)]
pub extern "system" fn DebugActiveProcess(pid: u32) -> u32 {
    let s = imports::DbgUiConnectToDbg();
    if !NtStatus(s).is_success() {
        return base::bool_of(s);
    }
    with_process(pid, imports::DbgUiDebugActiveProcess)
}

/// `BOOL DebugActiveProcessStop(DWORD dwProcessId)`: no exit event of the
/// process comes any more, so the handles its events gave go here. A process
/// the calling thread does not debug is `ERROR_ACCESS_DENIED` (both native run
/// 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn DebugActiveProcessStop(pid: u32) -> u32 {
    let stopped = with_process(pid, |h| match NtStatus(imports::DbgUiStopDebugging(h)) {
        NtStatus::PORT_NOT_SET => NtStatus::ACCESS_DENIED.to_raw(),
        s => s.to_raw(),
    });
    if stopped != FALSE {
        close(|k| k.process_id == pid);
    }
    stopped
}

// ------------------------------------------------------------ strings

pub(crate) fn being_debugged() -> bool {
    field!(ptr::peb(), Peb.being_debugged).read() != 0
}

/// Give the string of `n` bytes at `s`, its NUL included, to a debugger. One
/// that nothing took is `DbgPrint`ed, which raises it again if the PEB says
/// that the process is debugged (native run 52106714478, D1417).
fn output_ansi(s: u64, n: usize) {
    const UNFILTERED: u32 = u32::MAX;
    let mut p = [narrow(n as u64), narrow(s)];
    if imports::minwine_debug_string(dbg::PRINT_EXCEPTION, addr_of(&mut p), 2) == 0 && being_debugged() {
        let nothing = c"".as_ptr() as usize as u64;
        imports::vDbgPrintExWithPrefix(s, UNFILTERED, 0, nothing, 0);
    }
}

/// `void OutputDebugStringA(LPCSTR lpOutputString)`: an exception for a
/// debugger and the vectored handlers; nothing else listens (D1326, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringA(s: Ptr) {
    let s = if s == 0 { c"".as_ptr() as usize as u64 } else { wide(s) };
    output_ansi(s, ptr::strlen(s) + 1);
}

/// `void OutputDebugStringW(LPCWSTR lpOutputString)`: with its ANSI form, for
/// a debugger that does not take Unicode.
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringW(s: Ptr) {
    let empty = [0u16; 1];
    let s = if s == 0 { empty.as_ptr() as usize as u64 } else { wide(s) };
    let n = ptr::wcslen(s);
    let need = if read_u16(s) == 0 { 1 } else { base::to_ansi(s, n, 0, 0) };
    let Some(ansi) = HeapBlock::new(need as u64) else { return };
    base::to_ansi(s, n, ansi.addr(), need);
    let mut p = [narrow(n as u64 + 1), narrow(s), narrow(need as u64), narrow(ansi.addr())];
    if imports::minwine_debug_string(dbg::PRINT_EXCEPTION_WIDE, addr_of(&mut p), 4) == 0 {
        output_ansi(ansi.addr(), need);
    }
}

/// The last-error code of what a `CreateProcess` with a debug flag cannot
/// make: its debug object.
pub(crate) fn connect() -> Result<u32, u32> {
    let s = imports::DbgUiConnectToDbg();
    if !NtStatus(s).is_success() {
        return Err(imports::RtlNtStatusToDosError(s));
    }
    u32::try_from(imports::DbgUiGetThreadDebugObject()).map_err(|_| err::INVALID_HANDLE)
}
