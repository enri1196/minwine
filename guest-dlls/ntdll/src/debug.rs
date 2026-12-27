//! Debugging (D1326), the user-mode half of it.
//!
//! - The debuggee's: an exception goes to the debugger before the program's
//!   handlers see it and again when none took it ([`report`]); a new process
//!   stops at a breakpoint before its DLLs start ([`initial_breakpoint`]).
//!   What a program without a debugger pays is one load per exception
//!   ([`debugged`]).
//! - The debugger's: `DbgUi*` over the debug object of the calling thread,
//!   which `TEB.DbgSsReserved[1]` names.

use nt_types::abi::{ExceptionRecord, KuserSharedDataPage, Peb, Teb, ThreadBasicInformation};
use nt_types::debug::{self as dbg, DebugEvent, WaitStateChange, info, report as how, state};
use nt_types::layout::KUSER_SHARED_DATA;
use nt_types::{NtStatus, Ptr, SPtr, Sysno, narrow, wide, wide_s};

use guest_common::field;

use crate::ntbase::debugobj;
use crate::ptr::{self, GuestPtr, addr_of};
use crate::stubs::{self, call};

// ------------------------------------------------------------ the debuggee

/// Has the process a debugger?
#[inline(always)]
pub(crate) fn debugged() -> bool {
    let page = GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA);
    field!(page, KuserSharedDataPage.minwine_flags).read() & KuserSharedDataPage::DEBUGGED != 0
}

pub(crate) fn being_debugged() -> bool {
    field!(ptr::peb(), Peb.being_debugged).read() != 0
}

/// Report the exception to the debugger. True: it dealt with it, and the
/// thread goes on with `context` as it is now.
#[cold]
fn ask(record: u64, context: u64, flags: u32) -> bool {
    call(Sysno::MinwineDebugReport, &[record, context, flags.into()]) == NtStatus::DBG_CONTINUE.0
}

/// A fault's first chance, before any handler.
#[inline(always)]
pub(crate) fn fault(record: u64, context: u64) -> bool {
    if !debugged() {
        return false;
    }
    let code = field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_code).read();
    let after = if code == NtStatus::BREAKPOINT.0 { how::AFTER_BREAKPOINT } else { 0 };
    ask(record, context, how::FIRST_CHANCE | after)
}

/// The first chance of an exception that software raises. The 64-bit
/// `RtlRaiseException` asks the PEB, which a program can change;
/// `NtRaiseException` does not, and a 32-bit program's exceptions reach the
/// debugger whatever its PEB says (native run 52106714478, D1417).
#[inline(always)]
pub(crate) fn raised(record: u64, context: u64, by_nt: bool) -> bool {
    debugged() && (by_nt || NARROW || being_debugged()) && ask_raised(record, context, by_nt)
}

const NARROW: bool = cfg!(target_pointer_width = "32");

/// The debugger of a 64-bit program sees `EXCEPTION_SOFTWARE_ORIGINATE` in what
/// `RtlRaiseException` raises (the same run). That the program's handlers see
/// it too is not observed, so its own record stays as it is.
#[cold]
fn ask_raised(record: u64, context: u64, by_nt: bool) -> bool {
    const SOFTWARE_ORIGINATE: u32 = 0x80;
    if by_nt || NARROW {
        return ask(record, context, how::FIRST_CHANCE);
    }
    let mut r = GuestPtr::<ExceptionRecord>::new(record).read();
    r.exception_flags |= SOFTWARE_ORIGINATE;
    ask(addr_of(&mut r), context, how::FIRST_CHANCE)
}

/// The second chance: no handler took the exception.
pub(crate) fn unhandled(record: u64, context: u64) -> bool {
    context != 0 && debugged() && ask(record, context, 0)
}

/// The breakpoint a debugger finds a new process at: its DLLs are mapped, none
/// has run. A debugger that does not deal with it lets the process go on.
pub(crate) fn initial_breakpoint() {
    if being_debugged() {
        ptr::guarded_break();
    }
}

/// Raise the exception `code` with `parameters` for a debugger, and for the
/// vectored handlers if it does not take it, which see it without a debugger
/// too (native run 52106714478, D1417): true if one goes on. The caller is
/// the frame that handles it otherwise, so no other frame's handler is asked.
pub(crate) fn tell(code: u32, parameters: &[u64]) -> bool {
    if !debugged() && !crate::except::has_vectored() {
        return false;
    }
    let mut c = ptr::here();
    let mut r = ExceptionRecord {
        exception_code: code,
        exception_address: ptr::pc_of(&c),
        number_parameters: parameters.len() as u32,
        ..ExceptionRecord::default()
    };
    for (to, &p) in r.exception_information.iter_mut().zip(parameters) {
        *to = narrow(p);
    }
    let (record, context) = (addr_of(&mut r), addr_of(&mut c));
    raised(record, context, false) || crate::except::call_vectored_lists(record, context)
}

/// `BOOL minwine_debug_string(DWORD Code, PULONG_PTR Parameters, DWORD
/// Count)`: a private export (D1326) for kernelbase's `OutputDebugString`.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_debug_string(code: u32, parameters: Ptr, count: u32) -> u32 {
    let mut p = [0u64; 4];
    let n = (count as usize).min(p.len());
    for (i, p) in p[..n].iter_mut().enumerate() {
        *p = wide(GuestPtr::<Ptr>::new(wide(parameters)).add(i).read());
    }
    tell(code, &p[..n]).into()
}

// ------------------------------------------------------------ the debugger

/// `TEB.DbgSsReserved[1]`.
fn slot() -> GuestPtr<Ptr> {
    GuestPtr::<Ptr>::new(field!(ptr::this_teb(), Teb.dbg_ss_reserved).addr()).add(1)
}

/// `NTSTATUS DbgUiConnectToDbg(VOID)`: a debug object for the calling thread,
/// whose debuggees end with it, unless it has one.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiConnectToDbg() -> u32 {
    if slot().read() != 0 {
        return NtStatus::SUCCESS.0;
    }
    let mut handle: Ptr = 0;
    let s = debugobj::NtCreateDebugObject(narrow(addr_of(&mut handle)), dbg::ALL_ACCESS, 0, dbg::KILL_ON_CLOSE);
    if NtStatus(s).is_success() {
        slot().write(handle);
    }
    s
}

/// `HANDLE DbgUiGetThreadDebugObject(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiGetThreadDebugObject() -> u64 {
    wide_s(slot().read())
}

/// `VOID DbgUiSetThreadDebugObject(HANDLE DebugObject)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiSetThreadDebugObject(debug: SPtr) {
    slot().write(debug);
}

/// The debug object goes with its thread, as on Windows, but for a 32-bit
/// thread's, which stays until the process ends (native run 52106714478,
/// D1417).
pub(crate) fn thread_exits() {
    if cfg!(target_pointer_width = "32") {
        return;
    }
    let h = slot().read();
    if h != 0 {
        slot().write(0);
        stubs::NtClose(h);
    }
}

/// `NTSTATUS DbgUiWaitStateChange(PDBGUI_WAIT_STATE_CHANGE StateChange,
/// PLARGE_INTEGER Timeout)`: an alertable wait.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiWaitStateChange(change: Ptr, timeout: Ptr) -> u32 {
    debugobj::NtWaitForDebugEvent(slot().read(), 1, timeout, change)
}

/// `NTSTATUS DbgUiContinue(PCLIENT_ID AppClientId, NTSTATUS ContinueStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiContinue(client_id: Ptr, status: u32) -> u32 {
    debugobj::NtDebugContinue(slot().read(), client_id, status)
}

/// `NTSTATUS DbgUiStopDebugging(HANDLE Process)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiStopDebugging(process: SPtr) -> u32 {
    debugobj::NtRemoveProcessDebug(process, slot().read())
}

/// `NTSTATUS DbgUiDebugActiveProcess(HANDLE Process)`: the calling thread
/// debugs the process, which gets a thread that breaks.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiDebugActiveProcess(process: SPtr) -> u32 {
    let s = debugobj::NtDebugActiveProcess(process, slot().read());
    if !NtStatus(s).is_success() {
        return s;
    }
    let s = crate::thread::DbgUiIssueRemoteBreakin(process);
    if !NtStatus(s).is_success() {
        DbgUiStopDebugging(process);
    }
    s
}

/// The caller's `DBGUI_WAIT_STATE_CHANGE` as the x64 one.
fn change_at(change: Ptr) -> WaitStateChange {
    if cfg!(target_pointer_width = "64") {
        return GuestPtr::<WaitStateChange>::new(wide(change)).read();
    }
    rtl::debug::widen32(&GuestPtr::<[u32; rtl::debug::WORDS32]>::new(wide(change)).read())
}

fn convert(change: Ptr, event: Ptr, unicode: bool) -> u32 {
    /// `ThreadBasicInformation`.
    const THREAD_BASIC_INFORMATION: u32 = 0;
    let w = change_at(change);
    let thread = match w.new_state {
        state::CREATE_PROCESS => w.info[info::PROCESS_THREAD],
        _ => w.info[info::THREAD_HANDLE],
    };
    let local_base = || {
        let mut t = ThreadBasicInformation::default();
        let out = narrow(addr_of(&mut t));
        let size = size_of::<ThreadBasicInformation>() as u32;
        stubs::NtQueryInformationThread(narrow(thread), THREAD_BASIC_INFORMATION, out, size, 0);
        wide(t.teb_base_address)
    };
    match rtl::debug::event_of(&w, unicode, local_base) {
        Some(e) => {
            GuestPtr::<DebugEvent>::new(wide(event)).write(e);
            NtStatus::SUCCESS.0
        }
        None => NtStatus::UNSUCCESSFUL.0,
    }
}

/// `NTSTATUS DbgUiConvertStateChangeStructure(PDBGUI_WAIT_STATE_CHANGE
/// StateChange, LPDEBUG_EVENT DebugEvent)`: what `WaitForDebugEvent` gives.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiConvertStateChangeStructure(change: Ptr, event: Ptr) -> u32 {
    convert(change, event, false)
}

/// `NTSTATUS DbgUiConvertStateChangeStructureEx(PDBGUI_WAIT_STATE_CHANGE
/// StateChange, LPDEBUG_EVENT DebugEvent)`: what `WaitForDebugEventEx` gives,
/// with the strings of `OutputDebugStringW` in Unicode.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiConvertStateChangeStructureEx(change: Ptr, event: Ptr) -> u32 {
    convert(change, event, true)
}
