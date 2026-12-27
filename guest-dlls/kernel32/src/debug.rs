//! The two debugger's functions Windows' kernel32 has code of its own for
//! (D1326); the others are kernelbase's.

use nt_types::debug::{KILL_ON_CLOSE, KILL_PROCESS_ON_EXIT_INFORMATION};

use crate::error::*;
use crate::handle::Handle;
use crate::imports;
use crate::ptr::GuestPtr;

/// `BOOL DebugBreakProcess(HANDLE Process)`: a thread in the process that
/// breaks.
#[unsafe(no_mangle)]
pub extern "system" fn DebugBreakProcess(process: Handle) -> u32 {
    boolean(check(imports::DbgUiIssueRemoteBreakin(process)))
}

/// `BOOL DebugSetProcessKillOnExit(BOOL KillOnExit)`: of the calling thread's
/// debuggees; it fails if the thread has not debugged any.
#[unsafe(no_mangle)]
pub extern "system" fn DebugSetProcessKillOnExit(kill: u32) -> u32 {
    let mut flags: u32 = if kill != 0 { KILL_ON_CLOSE } else { 0 };
    let object = imports::DbgUiGetThreadDebugObject();
    let (class, flags) = (KILL_PROCESS_ON_EXIT_INFORMATION, GuestPtr::of(&mut flags).cast());
    boolean(check(imports::NtSetInformationDebugObject(object, class, flags, 4, GuestPtr::null())))
}
