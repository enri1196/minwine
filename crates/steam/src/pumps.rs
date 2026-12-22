//! The limits of the pumps on a thread (D1044): a pump is a guest thread's
//! run of the client's queued calls, from `Steam_BGetCallback` or a method
//! that pumps. The guest function it calls may pump again (a callback that
//! calls `RunFrame`), so the pumps of a thread nest.
//!
//! A pump is known by its buffer's address, which is on the guest's stack: a
//! nested one's is lower. So a pump at the same address or above says that the
//! ones below it are over, which is how one that an exception left is
//! forgotten.

use std::cell::RefCell;

/// The most pumps inside each other on a thread. One past it runs nothing:
/// the calls stay queued for the pumps around it.
const MAX_DEPTH: usize = 4;

/// The most calls run between a pump's first and its end, those of the pumps
/// inside it included. A guest function that makes the client call again then
/// cannot keep its thread here (D788).
const MAX_CALLS: u32 = 256;

thread_local! {
    /// The thread's pumps, outermost first: the buffer and the calls run.
    static PUMPS: RefCell<Vec<(u64, u32)>> = const { RefCell::new(Vec::new()) };
}

/// Whether the pump with its buffer at `addr` may take a call; `first` for
/// its first question. The pump is over when not.
pub fn enter(addr: u64, first: bool) -> bool {
    PUMPS.with_borrow_mut(|p| {
        p.retain(|&(a, _)| a > addr || (a == addr && !first));
        if first {
            let room = p.len() < MAX_DEPTH;
            if room {
                p.push((addr, 0));
            }
            return room;
        }
        let ran = p.last().filter(|&&(a, _)| a == addr).map(|&(_, ran)| ran);
        let more = ran.is_some_and(|ran| ran < MAX_CALLS);
        if !more {
            p.retain(|&(a, _)| a > addr);
        }
        more
    })
}

/// The thread's innermost pump took a call.
pub fn took() {
    PUMPS.with_borrow_mut(|p| p.iter_mut().for_each(|(_, ran)| *ran += 1));
}

/// The pump with its buffer at `addr` is over.
pub fn leave(addr: u64) {
    PUMPS.with_borrow_mut(|p| p.retain(|&(a, _)| a > addr));
}
