//! Who debugs each member, and how a debugger asks to (D1326).
//!
//! A process answers its debugger over a socket the debugger listens on. A
//! child learns of it from its creator; a running member finds it here: the
//! debugger claims the member's entry, which only one can, and rings the bell
//! the member's owner thread sleeps on (`platform::service::Bell`).

use std::mem::{offset_of, size_of};
use std::sync::atomic::Ordering;
use std::time::Duration;

use nt_types::NtStatus;

use super::{Arena, DebugEntry, Family, LIVE, M_GEN, M_PID, M_STATE, MEMBER_CAP, MemberRef, ring, sleep_on};

const DEBUG: usize = offset_of!(Arena, debug);
const DB_BELL: usize = offset_of!(DebugEntry, bell);
const DB_STATE: usize = offset_of!(DebugEntry, state);
const DB_PID: usize = offset_of!(DebugEntry, pid);
const DB_HOST_PID: usize = offset_of!(DebugEntry, host_pid);
const DB_NONCE: usize = offset_of!(DebugEntry, nonce);

/// The member has no debugger.
const NONE: u32 = 0;
/// A debugger asks the member to come to it.
const ASKED: u32 = 1;
/// The member has a debugger, which its children get too.
const DEBUGGED: u32 = 2;
/// The member has a debugger, and its children none.
const DEBUGGED_ONLY: u32 = 3;

/// Where a debugger listens: its Windows and its host process id, and a
/// number nobody guesses, all in the socket's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebuggerPlace {
    pub pid: u32,
    pub host_pid: u32,
    pub nonce: u64,
}

impl Family {
    fn debug_off(&self, i: u32) -> usize {
        DEBUG + i as usize * size_of::<DebugEntry>()
    }

    /// The member in slot `i` is a new one.
    pub(super) fn clear_debugger(&self, i: u32) {
        self.put(self.debug_off(i) + DB_STATE, NONE);
    }

    fn put_place(&self, i: u32, p: &DebuggerPlace, state: u32) {
        let d = self.debug_off(i);
        self.put(d + DB_PID, p.pid);
        self.put(d + DB_HOST_PID, p.host_pid);
        self.w64(d + DB_NONCE).store(p.nonce, Ordering::Relaxed);
        self.w32(d + DB_STATE).store(state, Ordering::Release);
    }

    fn place(&self, i: u32) -> DebuggerPlace {
        let d = self.debug_off(i);
        DebuggerPlace {
            pid: self.get(d + DB_PID),
            host_pid: self.get(d + DB_HOST_PID),
            nonce: self.w64(d + DB_NONCE).load(Ordering::Relaxed),
        }
    }

    /// The count of this member's bell.
    pub fn owner_bell(&self) -> u32 {
        self.w32(self.debug_off(self.member) + DB_BELL).load(Ordering::Acquire)
    }

    pub fn ring_owner_bell(&self) {
        ring(self.w32(self.debug_off(self.member) + DB_BELL));
    }

    /// Sleep until this member's bell is rung, or for `timeout`.
    pub fn wait_owner_bell(&self, seen: u32, timeout: Duration) {
        sleep_on(self.w32(self.debug_off(self.member) + DB_BELL), seen, timeout, Duration::ZERO);
    }

    /// Ask the member `r` to come to the debugger at `p`.
    pub fn ask_to_debug(&self, r: &MemberRef, p: &DebuggerPlace) -> Result<(), NtStatus> {
        {
            let _g = self.lock();
            let m = self.member_off(r.index);
            if self.get(m + M_STATE) != LIVE || self.get(m + M_GEN) != r.generation {
                return Err(NtStatus::PROCESS_IS_TERMINATING);
            }
            if self.get(self.debug_off(r.index) + DB_STATE) != NONE {
                return Err(NtStatus::PORT_ALREADY_SET);
            }
            self.put_place(r.index, p, ASKED);
        }
        ring(self.w32(self.debug_off(r.index) + DB_BELL));
        Ok(())
    }

    /// Withdraw [`Family::ask_to_debug`]. False: the member has taken the
    /// request, or another one has its slot.
    pub fn withdraw_debug(&self, r: &MemberRef, p: &DebuggerPlace) -> bool {
        let _g = self.lock();
        let state = self.debug_off(r.index) + DB_STATE;
        let mine = self.get(self.member_off(r.index) + M_GEN) == r.generation
            && self.get(state) == ASKED
            && self.place(r.index) == *p;
        if mine {
            self.put(state, NONE);
        }
        mine
    }

    /// A debugger's request to this member, taken: the member counts as
    /// debugged from here on. Without one this is a single load.
    pub fn take_debug_request(&self) -> Option<DebuggerPlace> {
        if self.member as usize >= MEMBER_CAP {
            return None;
        }
        let state = self.debug_off(self.member) + DB_STATE;
        if self.w32(state).load(Ordering::Acquire) != ASKED {
            return None;
        }
        let _g = self.lock();
        if self.get(state) != ASKED {
            return None;
        }
        // As one created with DEBUG_ONLY_THIS_PROCESS (Learn's
        // `DebugActiveProcess`).
        self.put(state, DEBUGGED_ONLY);
        Some(self.place(self.member))
    }

    /// The reserved member `i`, a child about to be created, is debugged from
    /// its start; with `only`, its children are not.
    pub fn mark_debugged(&self, i: u32, p: &DebuggerPlace, only: bool) {
        if (i as usize) < MEMBER_CAP {
            let _g = self.lock();
            self.put_place(i, p, if only { DEBUGGED_ONLY } else { DEBUGGED });
        }
    }

    /// Where this member's children come to: its own debugger, unless that is
    /// for this process only.
    pub fn debugger_of_children(&self) -> Option<DebuggerPlace> {
        if self.member as usize >= MEMBER_CAP {
            return None;
        }
        let _g = self.lock();
        (self.get(self.debug_off(self.member) + DB_STATE) == DEBUGGED).then(|| self.place(self.member))
    }

    /// This member's debugger has let go of it.
    pub fn debugger_gone(&self) {
        if (self.member as usize) < MEMBER_CAP {
            let _g = self.lock();
            self.clear_debugger(self.member);
        }
    }

    /// Has the member with Windows process id `pid` a debugger, and is it for
    /// that process only?
    pub fn debugged(&self, pid: u32) -> Option<bool> {
        let _g = self.lock();
        let i = (0..self.used(super::T_MEMBERS) as u32).find(|&i| {
            let m = self.member_off(i);
            self.get(m + M_STATE) != super::FREE && self.get(m + M_PID) == pid
        })?;
        match self.get(self.debug_off(i) + DB_STATE) {
            DEBUGGED => Some(false),
            DEBUGGED_ONLY => Some(true),
            _ => None,
        }
    }
}
