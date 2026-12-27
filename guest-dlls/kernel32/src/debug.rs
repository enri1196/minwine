//! The two debugger's functions Windows' kernel32 has code of its own for
//! (D1326); the others are kernelbase's.

use guest_common::ptr::addr_of;
use nt_types::debug::{KILL_ON_CLOSE, KILL_PROCESS_ON_EXIT_INFORMATION};
use nt_types::{SPtr, wide_s};

use crate::imports;
use crate::jobs::bool_of;

/// `BOOL DebugBreakProcess(HANDLE Process)`: a thread in the process that
/// breaks.
#[unsafe(no_mangle)]
pub extern "system" fn DebugBreakProcess(process: SPtr) -> u32 {
    bool_of(imports::DbgUiIssueRemoteBreakin(wide_s(process)))
}

/// `BOOL DebugSetProcessKillOnExit(BOOL KillOnExit)`: of the calling thread's
/// debuggees; it fails if the thread has not debugged any.
#[unsafe(no_mangle)]
pub extern "system" fn DebugSetProcessKillOnExit(kill: u32) -> u32 {
    let mut flags = if kill != 0 { KILL_ON_CLOSE } else { 0 };
    let object = imports::DbgUiGetThreadDebugObject();
    let class = KILL_PROCESS_ON_EXIT_INFORMATION;
    bool_of(imports::NtSetInformationDebugObject(object, class, addr_of(&mut flags), 4, 0))
}
