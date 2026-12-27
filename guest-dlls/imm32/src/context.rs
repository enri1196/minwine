//! What can be done with an input context ([`HImc`]): the host's operations
//! (window-bridge operation 106), and the messages that a change sends.

use alloc::vec::Vec;
use core::mem::size_of;

use guest_common::message::{LParam, WParam};
use guest_common::ptr::{self, GuestPtr, start_of_mut};
use nt_types::window::{
    self as op,
    imm::{self as sel, LockedImc},
};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::handle::{HImc, Hkl, Hwnd};
use crate::imports::{self as im, HeapBlock, ProcessHeap};

pub(crate) const INVALID_HANDLE: u32 = 6;
const NOT_ENOUGH_MEMORY: u32 = 8;
const NOACCESS: u32 = 998;
const WM_IME_ENDCOMPOSITION: u32 = 0x10E;
const WM_IME_COMPOSITION: u32 = 0x10F;
const WM_IME_SETCONTEXT: u32 = 0x281;
const WM_IME_NOTIFY: u32 = 0x282;
/// GCS_RESULTSTR | GCS_RESULTCLAUSE | GCS_RESULTREADCLAUSE (D410).
const RESULT_FLAGS: u64 = 0x1C00;
const ISC_SHOWUIALL: u64 = 0xC000_000F;
const IMN_SETCANDIDATEPOS: u32 = 9;
/// The setters' notification bits (`imm::imn`): 6 to 0xC.
const IMN_FIRST: u32 = 6;
const IMN_LAST: u32 = 0xC;

/// ASSOCIATE's mode bits (`nt_types::window::imm::ASSOCIATE`).
pub(crate) const MODE_DEFAULT: u64 = 1;
pub(crate) const MODE_CHILDREN: u64 = 2;
pub(crate) const MODE_SKIP_NONE: u64 = 4;

/// One bridge call: the value, or the Win32 error.
fn bridge(selector: u64, args: &[u64]) -> Result<u64, u32> {
    let mut request = op::WindowCall::default();
    request.args[0] = selector;
    request.args[1..1 + args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::IMM), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    match result.error {
        _ if status != NtStatus::SUCCESS => Err(NOACCESS),
        0 => Ok(result.value),
        e => Err(e),
    }
}

/// What the host answers to an unlock or a destruction: false for a refusal
/// (0). Otherwise it is done, and an answer above 1 is the context's
/// `ImmLockIMC` block, which nobody uses any more: free it.
fn done(answer: u64) -> bool {
    if answer > 1 {
        drop(HeapBlock::from_raw(answer));
    }
    answer != 0
}

impl Hkl {
    /// Whether it is a loaded layout.
    pub(crate) fn is_loaded(self) -> bool {
        bridge(sel::IS_IME, &[self.wide()]).is_ok_and(|v| v != 0)
    }
}

impl HImc {
    /// The context of `window`; NULL for none.
    pub(crate) fn of(window: Hwnd) -> Result<HImc, u32> {
        bridge(sel::GET_CONTEXT, &[window.wide()]).map(HImc::from_wide)
    }

    pub(crate) fn create() -> Result<HImc, u32> {
        bridge(sel::CREATE, &[]).map(HImc::from_wide)
    }

    /// Ask the host the question `selector` about this context.
    fn ask(self, selector: u64, args: &[u64]) -> Result<u64, u32> {
        let mut all = [self.wide(), 0, 0, 0];
        all[1..1 + args.len()].copy_from_slice(args);
        bridge(selector, &all[..1 + args.len()])
    }

    /// Destroy it; false for a default context, which stays.
    pub(crate) fn destroy(self) -> Result<bool, u32> {
        self.ask(sel::DESTROY, &[]).map(done)
    }

    /// Whether it is a live context (no error touched).
    pub(crate) fn is_live(self) -> bool {
        !self.is_null() && self.ask(sel::LOCK_COUNT, &[]).is_ok()
    }

    /// The window its messages go to (D417).
    fn window(self) -> Option<Hwnd> {
        self.ask(sel::WINDOW, &[]).ok().map(Hwnd::from_wide).filter(|w| !w.is_null())
    }

    /// Make it the context of `window`, as `mode` says; the window's previous
    /// one. WM_IME_SETCONTEXT(0) then (1) go to the focus window when the call
    /// covers it, whether anything changed or not (r2 `imm-associateex-trace`).
    pub(crate) fn associate(self, window: Hwnd, mode: u64) -> Result<HImc, u32> {
        let previous = bridge(sel::ASSOCIATE, &[window.wide(), self.wide(), mode]).map(HImc::from_wide)?;
        let focus = im::GetFocus();
        let covered = focus == window || (mode & MODE_CHILDREN != 0 && im::IsChild(window, focus) != 0);
        if !focus.is_null() && covered {
            im::SendMessageW(focus, WM_IME_SETCONTEXT, WParam::number(0), LParam::number(ISC_SHOWUIALL));
            im::SendMessageW(focus, WM_IME_SETCONTEXT, WParam::number(1), LParam::number(ISC_SHOWUIALL));
        }
        Ok(previous)
    }

    /// Lock it: its INPUTCONTEXT, in a block of this process's heap that the
    /// host keeps current while locked (D417); NULL if it cannot be. D696: 608
    /// bytes, the host's to write, the program's to read.
    pub(crate) fn lock(self) -> GuestPtr<LockedImc> {
        let Some(offered) = HeapBlock::new_zeroed(size_of::<LockedImc>() as u64) else { return GuestPtr::null() };
        let Ok(used) = self.ask(sel::LOCK, &[offered.addr()]) else { return GuestPtr::null() };
        if used == offered.addr() {
            // The context's until its last unlock or its destruction.
            let _ = offered.into_raw();
        }
        GuestPtr::new(used)
    }

    /// Undo one lock; false if there is none.
    pub(crate) fn unlock(self) -> bool {
        self.ask(sel::UNLOCK, &[]).is_ok_and(done)
    }

    pub(crate) fn lock_count(self) -> u32 {
        self.ask(sel::LOCK_COUNT, &[]).map_or(0, |n| n as u32)
    }

    /// A getter (D417): a live context sets the last error to 0; a NULL or
    /// dead one leaves it.
    pub(crate) fn get(self, selector: u64, args: &[u64]) -> u32 {
        self.got(self.ask(selector, args).map(|v| v as u32))
    }

    /// The last error of a getter that ended in `r`, and its answer.
    pub(crate) fn got(self, r: Result<u32, u32>) -> u32 {
        match r {
            Ok(_) => ptr::set_last_error(0),
            Err(INVALID_HANDLE) => {}
            Err(e) => ptr::set_last_error(e),
        }
        r.unwrap_or(0)
    }

    /// A setter (D417): ERROR_INVALID_HANDLE for a NULL or dead context; a
    /// refusal (0) leaves the last error; else 0 and the notifications.
    pub(crate) fn set(self, selector: u64, args: &[u64]) -> u32 {
        self.set_candidate(selector, args, 0)
    }

    /// As [`set`](Self::set), for the candidate form `index`.
    pub(crate) fn set_candidate(self, selector: u64, args: &[u64], index: u32) -> u32 {
        match self.ask(selector, args) {
            Ok(0) => return 0,
            Ok(changes) => {
                self.notify(changes as u32, index);
                ptr::set_last_error(0);
            }
            Err(e) => {
                ptr::set_last_error(e);
                return 0;
            }
        }
        1
    }

    /// WM_IME_NOTIFY for each bit of a setter's answer, to the context's
    /// window (D410, D417).
    fn notify(self, changes: u32, candidate: u32) {
        if changes >> IMN_FIRST == 0 {
            return;
        }
        let Some(window) = self.window() else { return };
        for n in (IMN_FIRST..=IMN_LAST).filter(|n| changes & (1 << n) != 0) {
            let lp = if n == IMN_SETCANDIDATEPOS { 1 << candidate } else { 0 };
            im::SendMessageW(window, WM_IME_NOTIFY, WParam::number(u64::from(n)), LParam::number(lp));
        }
    }

    /// The whole composition string `index`, a GCS_*STR.
    pub(crate) fn string(self, index: u32) -> Result<Vec<u16, ProcessHeap>, u32> {
        let mut units = Vec::new_in(ProcessHeap::new());
        loop {
            let size = self.ask(sel::GET_STRING, &[u64::from(index), 0, 0])? as usize;
            // It can change until it is read. With room for one unit more, an
            // answer of the old size or less is the whole of the new one.
            let len = size / 2 + 1;
            units.clear();
            units.try_reserve(len).map_err(|_| NOT_ENOUGH_MEMORY)?;
            units.resize(len, 0);
            let room = start_of_mut(&mut units);
            let got = self.ask(sel::GET_STRING, &[u64::from(index), room.addr(), 2 * len as u64])? as usize;
            if got <= size {
                units.truncate(got / 2);
                return Ok(units);
            }
        }
    }

    /// End its running composition: the result (or nothing) as
    /// WM_IME_COMPOSITION, then WM_IME_ENDCOMPOSITION (D418).
    pub(crate) fn end_composition(self, complete: bool) {
        // 1 + the result's first unit, or 0 when none runs.
        let Ok(answer @ 1..) = self.ask(sel::END, &[u64::from(complete)]) else { return };
        let Some(window) = self.window() else { return };
        let first = answer - 1;
        let (wp, lp) = if complete && first != 0 { (first, RESULT_FLAGS) } else { (0, 0) };
        im::SendMessageW(window, WM_IME_COMPOSITION, WParam::number(wp), LParam::number(lp));
        im::SendMessageW(window, WM_IME_ENDCOMPOSITION, WParam::ZERO, LParam::ZERO);
    }
}
