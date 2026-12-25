//! What user32's Dynamic Data Exchange computes (M11, P13, D1316), without
//! any call to Windows. The protocol is Microsoft Learn's "About Dynamic
//! Data Exchange", its WM_DDE_* pages and "Dynamic Data Exchange Management
//! Library"; what those leave open says so where it is decided.
//!
//! - this module: the messages, how they pack their `lParam`, their status
//!   and option words, the transaction types and error codes;
//! - [`wire`]: a message as a record for another process;
//! - [`ledger`]: which copies of a block are left when a message crossed to
//!   another process, and when each is freed;
//! - [`xact`]: a client's transactions and their answers;
//! - [`links`]: a conversation's advise loops;
//! - [`gate`]: which callbacks a conversation may make (DdeEnableCallback);
//! - [`names`]: the service names of an instance and its filters.
//!
//! `no_std` with `alloc`, generic over the allocator. No collection grows
//! without asking first: without memory a call answers so ([`push`]).

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod gate;
pub mod ledger;
pub mod links;
pub mod names;
pub mod wire;
pub mod xact;

#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use core::alloc::Allocator;

/// An allocator each collection can clone.
pub trait Alloc: Allocator + Clone {}
impl<T: Allocator + Clone> Alloc for T {}

/// `v.push(value)`; false, and nothing changed, without memory.
#[must_use]
pub fn push<T, A: Allocator>(v: &mut Vec<T, A>, value: T) -> bool {
    if v.try_reserve(1).is_err() {
        return false;
    }
    v.push(value);
    true
}

/// The window messages.
pub mod msg {
    pub const INITIATE: u32 = 0x3E0;
    pub const TERMINATE: u32 = 0x3E1;
    pub const ADVISE: u32 = 0x3E2;
    pub const UNADVISE: u32 = 0x3E3;
    pub const ACK: u32 = 0x3E4;
    pub const DATA: u32 = 0x3E5;
    pub const REQUEST: u32 = 0x3E6;
    pub const POKE: u32 = 0x3E7;
    pub const EXECUTE: u32 = 0x3E8;
}

/// `m` is one of the WM_DDE_* messages.
pub const fn is_dde(m: u32) -> bool {
    m >= msg::INITIATE && m <= msg::EXECUTE
}

/// How a message carries its two values in `lParam` (PackDDElParam).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    /// In a global memory block of two pointer-sized values.
    Block,
    /// The high value alone (WM_DDE_EXECUTE's handle of the commands).
    High,
    /// The low and high words.
    Words,
}

/// [`Pack`] of message `m`. Learn names the four packed messages: "the
/// WM_DDE_ACK, WM_DDE_ADVISE, WM_DDE_DATA, and WM_DDE_POKE messages".
pub const fn packing(m: u32) -> Pack {
    match m {
        msg::ADVISE | msg::DATA | msg::POKE | msg::ACK => Pack::Block,
        msg::EXECUTE => Pack::High,
        _ => Pack::Words,
    }
}

/// `MAKELONG(lo, hi)`, sign-extended as an LPARAM is.
pub const fn words(lo: u64, hi: u64) -> u64 {
    (((lo & 0xFFFF) | (hi & 0xFFFF) << 16) as u32) as i32 as i64 as u64
}

/// The status word of WM_DDE_ACK and the option words of the other
/// messages (DDEACK, DDEADVISE, DDEDATA, DDEPOKE).
pub mod bits {
    /// WM_DDE_ACK: accepted.
    pub const ACK: u16 = 0x8000;
    /// WM_DDE_ACK: busy.
    pub const BUSY: u16 = 0x4000;
    /// WM_DDE_ACK: the application's own code.
    pub const APP: u16 = 0x00FF;
    /// WM_DDE_ADVISE, WM_DDE_DATA: an acknowledgement is asked for.
    pub const ACK_REQ: u16 = 0x8000;
    /// WM_DDE_ADVISE: tell of changes without the data.
    pub const DEFER: u16 = 0x4000;
    /// WM_DDE_DATA, WM_DDE_POKE: the receiver frees the block.
    pub const RELEASE: u16 = 0x2000;
    /// WM_DDE_DATA: the answer to a WM_DDE_REQUEST.
    pub const RESPONSE: u16 = 0x1000;
}

/// Transaction types of DDEML (`XTYP_*`), with their class and flags.
pub mod xtyp {
    pub const NOBLOCK: u32 = 0x0002;
    pub const NODATA: u32 = 0x0004;
    pub const ACKREQ: u32 = 0x0008;
    pub const ADVDATA: u32 = 0x4010;
    pub const ADVREQ: u32 = 0x2022;
    pub const ADVSTART: u32 = 0x1030;
    pub const ADVSTOP: u32 = 0x8040;
    pub const EXECUTE: u32 = 0x4050;
    pub const CONNECT: u32 = 0x1062;
    pub const CONNECT_CONFIRM: u32 = 0x8072;
    pub const XACT_COMPLETE: u32 = 0x8080;
    pub const POKE: u32 = 0x4090;
    pub const REGISTER: u32 = 0x80A2;
    pub const REQUEST: u32 = 0x20B0;
    pub const DISCONNECT: u32 = 0x80C2;
    pub const UNREGISTER: u32 = 0x80D2;
    pub const WILDCONNECT: u32 = 0x20E2;
}

/// DDEML's error codes (`DMLERR_*`).
pub mod err {
    pub const NONE: u32 = 0;
    pub const ADVACKTIMEOUT: u32 = 0x4000;
    pub const BUSY: u32 = 0x4001;
    pub const DATAACKTIMEOUT: u32 = 0x4002;
    pub const DLL_NOT_INITIALIZED: u32 = 0x4003;
    pub const DLL_USAGE: u32 = 0x4004;
    pub const EXECACKTIMEOUT: u32 = 0x4005;
    pub const INVALIDPARAMETER: u32 = 0x4006;
    pub const MEMORY_ERROR: u32 = 0x4008;
    pub const NOTPROCESSED: u32 = 0x4009;
    pub const NO_CONV_ESTABLISHED: u32 = 0x400A;
    pub const POKEACKTIMEOUT: u32 = 0x400B;
    pub const POSTMSG_FAILED: u32 = 0x400C;
    pub const REENTRANCY: u32 = 0x400D;
    pub const SERVER_DIED: u32 = 0x400E;
    pub const SYS_ERROR: u32 = 0x400F;
    pub const UNADVACKTIMEOUT: u32 = 0x4010;
    pub const UNFOUND_QUEUE_ID: u32 = 0x4011;
}

/// The error of a synchronous transaction of type `kind` whose answer did
/// not come in time.
pub const fn timeout_error(kind: u32) -> u32 {
    match kind & 0xF0 {
        0x30 => err::ADVACKTIMEOUT,
        0x40 => err::UNADVACKTIMEOUT,
        0x50 => err::EXECACKTIMEOUT,
        0x90 => err::POKEACKTIMEOUT,
        _ => err::DATAACKTIMEOUT,
    }
}

/// The error a WM_DDE_ACK's status word stands for: none when it accepts.
pub const fn ack_error(status: u16) -> u32 {
    if status & bits::ACK != 0 {
        err::NONE
    } else if status & bits::BUSY != 0 {
        err::BUSY
    } else {
        err::NOTPROCESSED
    }
}
