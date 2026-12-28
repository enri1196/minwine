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
use nt_types::abi::{ClientId, Peb, Teb};
use nt_types::debug::{self as dbg, DebugEvent, Kept, WaitStateChange, event};
use nt_types::sync::process as pr;
use nt_types::{NtStatus, Ptr, narrow};

use crate::answer::{R, Win32, boolean, check};
use crate::handle::Handle;
use crate::imports::HeapBlock;
use crate::nt::{Timeout, imports as ntdll};
use crate::owned::Owned;
use crate::ptr::{self, GuestPtr};
use crate::text::{Bytes, Text, narrowed};
use crate::time::GetTickCount64;

/// `ERROR_SEM_TIMEOUT`, `WaitForDebugEvent`'s when no event comes.
const SEM_TIMEOUT: Win32 = Win32(121);
const INFINITE: u32 = u32::MAX;

// ------------------------------------------------------------ the handles

/// The calling thread's list; no other thread has it.
fn list() -> GuestPtr<GuestPtr<Kept>> {
    field!(ptr::this_teb(), Teb.dbg_ss_reserved).cast()
}

fn next(kept: &Kept) -> GuestPtr<Kept> {
    GuestPtr::new(kept.next)
}

fn keep(handle: Handle, process_id: u32, thread_id: u32) {
    if handle.is_null() {
        return;
    }
    // Without memory the handle stays open.
    let Some(block) = HeapBlock::new(size_of::<Kept>() as u64) else { return };
    let next = list().read().addr();
    let at = GuestPtr::new(block.into_raw());
    at.write(Kept { next, handle: handle.wide(), process_id, thread_id, ended: 0, _pad: 0 });
    list().write(at);
}

/// Look at each handle: `ended` says whether its thread or process ended with
/// the event of this thread.
fn mark(mut ended: impl FnMut(&Kept) -> bool) {
    let mut at = list().read();
    while !at.is_null() {
        let k = at.read();
        if ended(&k) {
            field!(at, Kept.ended).write(1);
        }
        at = next(&k);
    }
}

/// Close the handles that `gone` says are done with.
fn close(gone: impl Fn(&Kept) -> bool) {
    let (mut before, mut at) = (GuestPtr::<Kept>::null(), list().read());
    while !at.is_null() {
        let k = at.read();
        if gone(&k) {
            if before.is_null() {
                list().write(next(&k));
            } else {
                field!(before, Kept.next).write(k.next);
            }
            ntdll::NtClose(Handle::from_wide(k.handle));
            drop(HeapBlock::from_raw(at.addr()));
        } else {
            before = at;
        }
        at = next(&k);
    }
}

/// Remember, or mark, the handles that go with the event `e`.
fn follow(e: &DebugEvent) {
    let (process, thread) = (e.process_id, e.thread_id);
    let handle = |i: usize| Handle::from_wide(nt_types::wide_s(e.u[i] as _));
    match e.code {
        event::CREATE_PROCESS => {
            keep(handle(1), process, 0);
            keep(handle(2), process, thread);
        }
        event::CREATE_THREAD => keep(handle(0), process, thread),
        event::EXIT_THREAD => mark(|k| k.process_id == process && k.thread_id == thread),
        // Its last thread has no exit event of its own.
        event::EXIT_PROCESS => mark(|k| k.process_id == process && (k.thread_id == 0 || k.thread_id == thread)),
        _ => {}
    }
}

// ------------------------------------------------------------ the events

fn wait(out: GuestPtr<DebugEvent>, milliseconds: u32, unicode: bool) -> R<()> {
    // An event that has no place, NULL too, would be lost, and its handles with it. A
    // thread that debugs nothing is told so whatever the place (run B30).
    if !ntdll::DbgUiGetThreadDebugObject().is_null() {
        out.probe_write();
    }
    let begun = GetTickCount64();
    let mut change = WaitStateChange::default();
    let at = GuestPtr::of(&mut change);
    let status = loop {
        let gone = u32::try_from(GetTickCount64() - begun).unwrap_or(INFINITE);
        let left = if milliseconds == INFINITE { INFINITE } else { milliseconds.saturating_sub(gone) };
        // Alertable; an APC does not end the wait, which goes on for the rest of its time (Learn
        // has no such result of the function).
        match ntdll::DbgUiWaitStateChange(at, Timeout::new(left).arg()) {
            NtStatus::ALERTED | NtStatus::USER_APC => {}
            status => break status,
        }
    };
    if status == NtStatus::TIMEOUT {
        return Err(SEM_TIMEOUT);
    }
    check(status)?;
    let mut e = DebugEvent::default();
    let to = GuestPtr::of(&mut e);
    check(if unicode {
        ntdll::DbgUiConvertStateChangeStructureEx(at, to)
    } else {
        ntdll::DbgUiConvertStateChangeStructure(at, to)
    })?;
    let e = to.read();
    follow(&e);
    out.write(e);
    Ok(())
}

/// `BOOL WaitForDebugEvent(LPDEBUG_EVENT lpDebugEvent, DWORD
/// dwMilliseconds)`: the strings of `OutputDebugStringW` come in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn WaitForDebugEvent(e: GuestPtr<DebugEvent>, milliseconds: u32) -> u32 {
    boolean(wait(e, milliseconds, false))
}

/// `BOOL WaitForDebugEventEx(LPDEBUG_EVENT lpDebugEvent, DWORD
/// dwMilliseconds)`: they come in Unicode.
#[unsafe(no_mangle)]
pub extern "system" fn WaitForDebugEventEx(e: GuestPtr<DebugEvent>, milliseconds: u32) -> u32 {
    boolean(wait(e, milliseconds, true))
}

/// `BOOL ContinueDebugEvent(DWORD dwProcessId, DWORD dwThreadId, DWORD
/// dwContinueStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn ContinueDebugEvent(process_id: u32, thread_id: u32, status: u32) -> u32 {
    let mut id = ClientId { unique_process: narrow(process_id.into()), unique_thread: narrow(thread_id.into()) };
    let continued = check(ntdll::DbgUiContinue(GuestPtr::of(&mut id), status));
    // One to be replied to later comes again.
    if continued.is_ok() && NtStatus(status) != NtStatus::DBG_REPLY_LATER {
        // What ended with the thread whose event it was.
        let of = |k: &Kept| k.process_id == process_id && (k.thread_id == 0 || k.thread_id == thread_id);
        close(|k| k.ended != 0 && of(k));
    }
    boolean(continued)
}

// ------------------------------------------------------------ attaching

/// The process `pid`, open for what debugging it needs.
fn debuggee(pid: u32) -> R<Owned> {
    const ACCESS: u32 =
        pr::CREATE_THREAD | pr::VM_OPERATION | pr::VM_READ | pr::VM_WRITE | pr::QUERY_INFORMATION | pr::SUSPEND_RESUME;
    crate::create::open_process(ACCESS, false, pid)
}

/// `BOOL DebugActiveProcess(DWORD dwProcessId)`
#[unsafe(no_mangle)]
pub extern "system" fn DebugActiveProcess(pid: u32) -> u32 {
    boolean(check(ntdll::DbgUiConnectToDbg()).and_then(|()| {
        let process = debuggee(pid)?;
        check(ntdll::DbgUiDebugActiveProcess(process.handle()))
    }))
}

/// `BOOL DebugActiveProcessStop(DWORD dwProcessId)`: no exit event of the
/// process comes any more, so the handles its events gave go here. A process
/// the calling thread does not debug is `ERROR_ACCESS_DENIED` (both native run
/// 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn DebugActiveProcessStop(pid: u32) -> u32 {
    boolean(debuggee(pid).and_then(|process| {
        check(match ntdll::DbgUiStopDebugging(process.handle()) {
            NtStatus::PORT_NOT_SET => NtStatus::ACCESS_DENIED,
            status => status,
        })?;
        close(|k| k.process_id == pid);
        Ok(())
    }))
}

// ------------------------------------------------------------ strings

pub(crate) fn being_debugged() -> bool {
    field!(ptr::peb(), Peb.being_debugged).read() != 0
}

/// Give the string of `n` bytes at `s`, its NUL included, to a debugger. One
/// that nothing took is `DbgPrint`ed, which raises it again if the PEB says
/// that the process is debugged (native run 52106714478, D1417).
fn output(s: GuestPtr<u8>, n: usize) {
    const UNFILTERED: u32 = u32::MAX;
    let mut parameters: [Ptr; 2] = [n as Ptr, s.arg()];
    if ntdll::minwine_debug_string(dbg::PRINT_EXCEPTION, GuestPtr::of(&mut parameters).cast(), 2) == 0
        && being_debugged()
    {
        ntdll::vDbgPrintExWithPrefix(s, UNFILTERED, 0, ptr::start_of(&NOTHING), GuestPtr::null());
    }
}

/// An empty text.
static NOTHING: [u8; 1] = [0];

/// `void OutputDebugStringA(LPCSTR lpOutputString)`: an exception for a
/// debugger and the vectored handlers; nothing else listens (D1326, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringA(s: GuestPtr<u8>) {
    let s = if s.is_null() { ptr::start_of(&NOTHING) } else { s };
    output(s, ptr::strlen(s.addr()) + 1);
}

/// `void OutputDebugStringW(LPCWSTR lpOutputString)`: with its ANSI form, for
/// a debugger that does not take Unicode.
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringW(s: GuestPtr<u16>) {
    let empty = [0u16];
    let s = if s.is_null() { ptr::start_of(&empty) } else { s };
    let ansi = Text::new(s).and_then(|text| {
        let mut bytes: Bytes = narrowed(text.units())?;
        bytes.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        bytes.push(0);
        Ok((text.units().len() + 1, bytes))
    });
    let Ok((n, ansi)) = ansi else { return };
    let bytes = ptr::start_of(&ansi);
    let mut parameters: [Ptr; 4] = [n as Ptr, s.arg(), ansi.len() as Ptr, bytes.arg()];
    if ntdll::minwine_debug_string(dbg::PRINT_EXCEPTION_WIDE, GuestPtr::of(&mut parameters).cast(), 4) == 0 {
        output(bytes, ansi.len());
    }
}

/// The calling thread's debug object, made now if it has none; the thread keeps it.
pub(crate) fn connect() -> R<Handle> {
    check(ntdll::DbgUiConnectToDbg())?;
    Ok(ntdll::DbgUiGetThreadDebugObject())
}
