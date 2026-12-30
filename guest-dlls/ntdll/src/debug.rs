//! Debugging (D1326), the user-mode half of it.
//!
//! - The debuggee's: an exception goes to the debugger before the program's
//!   handlers see it and again when none took it ([`report`]); a new process
//!   stops at a breakpoint before its DLLs start ([`initial_breakpoint`]).
//!   What a program without a debugger pays is one load per exception
//!   ([`debugged`]).
//! - The debugger's: `DbgUi*` over the debug object of the calling thread,
//!   which `TEB.DbgSsReserved[1]` names.

use nt_types::abi::{ClientId, ExceptionRecord, KuserSharedDataPage, Peb, Teb, ThreadBasicInformation};
use nt_types::debug::{self as dbg, DebugEvent, WaitStateChange, info, report as how, state};
use nt_types::layout::KUSER_SHARED_DATA;
use nt_types::{NtStatus, Ptr, Sysno, narrow, wide};

use guest_common::field;
use guest_common::handle::Handle;

use crate::except::{ExceptionPointers, ThreadContext};
use crate::ntbase::debugobj;
use crate::ownhandle::OwnedHandle;
use crate::ptr::{self, GuestPtr};
use crate::stubs::{self, Slot, call};
use crate::vectored;

// ------------------------------------------------------------ the debuggee

/// Has the process a debugger?
#[inline(always)]
pub(crate) fn debugged() -> bool {
    let page = GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA); // raw-address: a fixed address (docs/abi.md)
    field!(page, KuserSharedDataPage.minwine_flags).read() & KuserSharedDataPage::DEBUGGED != 0
}

pub(crate) fn being_debugged() -> bool {
    field!(ptr::peb(), Peb.being_debugged).read() != 0
}

/// Report the exception to the debugger. True: it dealt with it, and the
/// thread goes on with `context` as it is now.
#[cold]
fn ask(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>, flags: u32) -> bool {
    call(Sysno::MinwineDebugReport, &[record.slot(), context.slot(), flags.slot()]) == NtStatus::DBG_CONTINUE
}

/// A fault's first chance, before any handler.
#[inline(always)]
pub(crate) fn fault(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>) -> bool {
    if !debugged() {
        return false;
    }
    let code = field!(record, ExceptionRecord.exception_code).read();
    let after = if code == NtStatus::BREAKPOINT.0 { how::AFTER_BREAKPOINT } else { 0 };
    ask(record, context, how::FIRST_CHANCE | after)
}

/// The first chance of an exception that software raises. The 64-bit
/// `RtlRaiseException` asks the PEB, which a program can change;
/// `NtRaiseException` does not, and a 32-bit program's exceptions reach the
/// debugger whatever its PEB says (native run 52106714478, D1417).
#[inline(always)]
pub(crate) fn raised(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>, by_nt: bool) -> bool {
    debugged() && (by_nt || NARROW || being_debugged()) && ask_raised(record, context, by_nt)
}

const NARROW: bool = cfg!(target_pointer_width = "32");

/// `EXCEPTION_SOFTWARE_ORIGINATE`.
const SOFTWARE_ORIGINATE: u32 = 0x80;

/// The debugger of a 64-bit program sees `EXCEPTION_SOFTWARE_ORIGINATE` in what
/// `RtlRaiseException` raises (the same run).
#[cold]
fn ask_raised(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>, by_nt: bool) -> bool {
    if by_nt || NARROW {
        return ask(record, context, how::FIRST_CHANCE);
    }
    let mut r = record.read();
    r.exception_flags |= SOFTWARE_ORIGINATE;
    ask(GuestPtr::of(&mut r), context, how::FIRST_CHANCE)
}

/// The second chance: no handler took the exception.
pub(crate) fn unhandled(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>) -> bool {
    !context.is_null() && debugged() && ask(record, context, 0)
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
/// too (native run 52106714478, D1417), in a 64-bit program with
/// `EXCEPTION_SOFTWARE_ORIGINATE` (native run A31): true if one goes on. The caller is
/// the frame that handles it otherwise, so no other frame's handler is asked.
pub(crate) fn tell(code: u32, parameters: &[u64]) -> bool {
    if !debugged() && !vectored::any() {
        return false;
    }
    let mut c = ptr::here();
    let mut r = ExceptionRecord {
        exception_code: code,
        exception_flags: if NARROW { 0 } else { SOFTWARE_ORIGINATE },
        exception_address: ptr::pc_of(&c),
        number_parameters: parameters.len() as u32,
        ..ExceptionRecord::default()
    };
    for (to, &p) in r.exception_information.iter_mut().zip(parameters) {
        *to = narrow(p);
    }
    let e = ExceptionPointers { record: GuestPtr::of(&mut r), context: GuestPtr::of(&mut c) };
    raised(e.record, e.context, false) || vectored::handled(e)
}

/// A parameter of an exception.
type Parameter = Ptr; // raw-address: any number of the program's

/// `BOOL minwine_debug_string(DWORD Code, PULONG_PTR Parameters, DWORD
/// Count)`: a private export (D1326) for kernelbase's `OutputDebugString`.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_debug_string(code: u32, parameters: GuestPtr<Parameter>, count: u32) -> u32 {
    let mut p = [0u64; 4];
    let n = (count as usize).min(p.len());
    for (i, p) in p[..n].iter_mut().enumerate() {
        *p = wide(parameters.add(i).read()); // raw-address: the exception's parameters are numbers
    }
    tell(code, &p[..n]).into()
}

// ------------------------------------------------------------ the debugger

/// `TEB.DbgSsReserved[1]`.
fn slot() -> GuestPtr<Handle> {
    field!(ptr::this_teb(), Teb.dbg_ss_reserved).cast().add(1)
}

/// `NTSTATUS DbgUiConnectToDbg(VOID)`: a debug object for the calling thread,
/// whose debuggees end with it, unless it has one.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiConnectToDbg() -> NtStatus {
    if !slot().read().is_null() {
        return NtStatus::SUCCESS;
    }
    match OwnedHandle::made(|out| {
        debugobj::NtCreateDebugObject(out, dbg::ALL_ACCESS, GuestPtr::null(), dbg::KILL_ON_CLOSE)
    }) {
        // The thread's, until `thread_exits`.
        Ok(debug) => slot().write(debug.into_raw()),
        Err(status) => return status,
    }
    NtStatus::SUCCESS
}

/// `HANDLE DbgUiGetThreadDebugObject(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiGetThreadDebugObject() -> Handle {
    slot().read()
}

/// `VOID DbgUiSetThreadDebugObject(HANDLE DebugObject)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiSetThreadDebugObject(debug: Handle) {
    slot().write(debug);
}

/// The debug object goes with its thread, as on Windows, but for a 32-bit
/// thread's, which stays until the process ends (native run 52106714478,
/// D1417).
pub(crate) fn thread_exits() {
    if cfg!(target_pointer_width = "32") {
        return;
    }
    let debug = slot().read();
    if !debug.is_null() {
        slot().write(Handle::NULL);
        stubs::NtClose(debug);
    }
}

/// `NTSTATUS DbgUiWaitStateChange(PDBGUI_WAIT_STATE_CHANGE StateChange,
/// PLARGE_INTEGER Timeout)`: an alertable wait.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiWaitStateChange(change: GuestPtr<WaitStateChange>, timeout: GuestPtr<i64>) -> NtStatus {
    debugobj::NtWaitForDebugEvent(slot().read(), 1, timeout, change.cast())
}

/// `NTSTATUS DbgUiContinue(PCLIENT_ID AppClientId, NTSTATUS ContinueStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiContinue(client_id: GuestPtr<ClientId>, status: NtStatus) -> NtStatus {
    debugobj::NtDebugContinue(slot().read(), client_id, status)
}

/// `NTSTATUS DbgUiStopDebugging(HANDLE Process)`
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiStopDebugging(process: Handle) -> NtStatus {
    debugobj::NtRemoveProcessDebug(process, slot().read())
}

/// `NTSTATUS DbgUiDebugActiveProcess(HANDLE Process)`: the calling thread
/// debugs the process, which gets a thread that breaks.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiDebugActiveProcess(process: Handle) -> NtStatus {
    let status = debugobj::NtDebugActiveProcess(process, slot().read());
    if !status.is_success() {
        return status;
    }
    let status = crate::thread::DbgUiIssueRemoteBreakin(process);
    if !status.is_success() {
        DbgUiStopDebugging(process);
    }
    status
}

/// The caller's `DBGUI_WAIT_STATE_CHANGE` as the x64 one.
fn change_at(change: GuestPtr<WaitStateChange>) -> WaitStateChange {
    if NARROW { rtl::debug::widen32(&change.cast::<[u32; rtl::debug::WORDS32]>().read()) } else { change.read() }
}

fn convert(change: GuestPtr<WaitStateChange>, event: GuestPtr<DebugEvent>, unicode: bool) -> NtStatus {
    /// `ThreadBasicInformation`.
    const THREAD_BASIC_INFORMATION: u32 = 0;
    let w = change_at(change);
    let thread = match w.new_state {
        state::CREATE_PROCESS => w.info[info::PROCESS_THREAD],
        _ => w.info[info::THREAD_HANDLE],
    };
    let local_base = || {
        let mut t = ThreadBasicInformation::default();
        let out = GuestPtr::of(&mut t).cast();
        let size = size_of::<ThreadBasicInformation>() as u32;
        stubs::NtQueryInformationThread(
            Handle::from_wide(thread),
            THREAD_BASIC_INFORMATION,
            out,
            size,
            GuestPtr::null(),
        );
        wide(t.teb_base_address) // raw-address: `rtl` has numbers
    };
    match rtl::debug::event_of(&w, unicode, local_base) {
        Some(e) => {
            event.write(e);
            NtStatus::SUCCESS
        }
        None => NtStatus::UNSUCCESSFUL,
    }
}

/// `NTSTATUS DbgUiConvertStateChangeStructure(PDBGUI_WAIT_STATE_CHANGE
/// StateChange, LPDEBUG_EVENT DebugEvent)`: what `WaitForDebugEvent` gives.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiConvertStateChangeStructure(
    change: GuestPtr<WaitStateChange>,
    event: GuestPtr<DebugEvent>,
) -> NtStatus {
    convert(change, event, false)
}

/// `NTSTATUS DbgUiConvertStateChangeStructureEx(PDBGUI_WAIT_STATE_CHANGE
/// StateChange, LPDEBUG_EVENT DebugEvent)`: what `WaitForDebugEventEx` gives,
/// with the strings of `OutputDebugStringW` in Unicode.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiConvertStateChangeStructureEx(
    change: GuestPtr<WaitStateChange>,
    event: GuestPtr<DebugEvent>,
) -> NtStatus {
    convert(change, event, true)
}
