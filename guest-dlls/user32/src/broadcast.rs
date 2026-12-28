//! BroadcastSystemMessage and BroadcastSystemMessageEx (D1314): a message to
//! the top-level windows of every program, one after the other. Of the
//! recipients Learn names only applications exist here: a broadcast to drivers
//! alone reaches nobody.
//!
//! Inferred where Learn says nothing: a recipient is each top-level window;
//! one that does not take the message (a pointer cannot cross processes) is
//! passed over; BSF_QUERY with BSF_POSTMESSAGE or BSF_SENDNOTIFYMESSAGE, which
//! Learn forbids, an unknown flag and a BSMINFO of the wrong size are 0 with
//! ERROR_INVALID_PARAMETER (native run r2 told nobody and did not answer -1,
//! D1419; the error is inferred); a recipient that times out ends the broadcast with
//! -1 and ERROR_TIMEOUT unless BSF_FORCEIFHUNG is given; without a flag that
//! speaks of time the broadcast waits as SendMessage does.

use crate::old::ptr::{self, GuestPtr};
use crate::old::state::foreign;
use crate::old::{
    PostMessageA, PostMessageW, SendMessageTimeoutA, SendMessageTimeoutW, SendNotifyMessageA, SendNotifyMessageW,
};
use nt_types::abi::BsmInfo;
use nt_types::{Ptr, SPtr, narrow, wide};

use guest_common::field;

const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_TIMEOUT: u32 = 1460;

const BSF_QUERY: u32 = 0x1;
const BSF_IGNORECURRENTTASK: u32 = 0x2;
const BSF_NOHANG: u32 = 0x8;
const BSF_POSTMESSAGE: u32 = 0x10;
const BSF_FORCEIFHUNG: u32 = 0x20;
const BSF_NOTIMEOUTIFNOTHUNG: u32 = 0x40;
const BSF_SENDNOTIFYMESSAGE: u32 = 0x100;
const BSF_LUID: u32 = 0x400;
/// BSF_FLUSHDISK, BSF_ALLOWSFW and BSF_RETURNHDESK too: files are written
/// through when they are written, SetForegroundWindow asks no such permission
/// of a recipient, and there is no desktop handle to return (NULL).
const BSF_ALL: u32 = 0x7FF;

const BSM_APPLICATIONS: u32 = 8;
const BSM_ALLDESKTOPS: u32 = 0x10;

const BROADCAST_QUERY_DENY: u64 = 0x424D_5144;

const SMTO_ABORTIFHUNG: u32 = 2;
const SMTO_NOTIMEOUTIFNOTHUNG: u32 = 8;
/// How long a recipient may take (the time after which Learn's
/// IsHungAppWindow calls it hung; inferred).
const PATIENCE: u32 = 5000;

/// What one recipient did.
enum Answer {
    /// It got the message, and answered this (1 when nobody waits for it).
    Took(u64),
    Missed,
    TimedOut,
}

struct Message {
    id: u32,
    wp: Ptr,
    lp: SPtr,
    ansi: bool,
}

fn tell(w: u64, m: &Message, flags: u32) -> Answer {
    let h = narrow(w);
    if flags & (BSF_POSTMESSAGE | BSF_SENDNOTIFYMESSAGE) != 0 {
        let go = match (flags & BSF_POSTMESSAGE != 0, m.ansi) {
            (true, false) => PostMessageW,
            (true, true) => PostMessageA,
            (false, false) => SendNotifyMessageW,
            (false, true) => SendNotifyMessageA,
        };
        return if go(h, m.id, m.wp, m.lp) != 0 { Answer::Took(1) } else { Answer::Missed };
    }
    let (how, ms) = if flags & BSF_NOTIMEOUTIFNOTHUNG != 0 {
        (SMTO_NOTIMEOUTIFNOTHUNG, PATIENCE)
    } else if flags & (BSF_NOHANG | BSF_FORCEIFHUNG) != 0 {
        (SMTO_ABORTIFHUNG, PATIENCE)
    } else {
        (0, u32::MAX)
    };
    let mut result: Ptr = 0;
    let send = if m.ansi { SendMessageTimeoutA } else { SendMessageTimeoutW };
    ptr::set_last_error(0);
    if send(h, m.id, m.wp, m.lp, how, ms, narrow(ptr::addr_of(&mut result))) != 0 {
        return Answer::Took(wide(result));
    }
    if ptr::last_error() == ERROR_TIMEOUT { Answer::TimedOut } else { Answer::Missed }
}

fn fail(error: u32) -> i32 {
    ptr::set_last_error(error);
    -1
}

/// A call whose arguments are wrong: nobody is told.
fn refuse() -> i32 {
    ptr::set_last_error(ERROR_INVALID_PARAMETER);
    0
}

fn broadcast(flags: u32, recipients: u64, m: &Message, info: u64) -> i32 {
    let answers = flags & BSF_QUERY != 0;
    if flags & !BSF_ALL != 0 || (answers && flags & (BSF_POSTMESSAGE | BSF_SENDNOTIFYMESSAGE) != 0) {
        return refuse();
    }
    let out = GuestPtr::<BsmInfo>::new(info);
    if info != 0 && field!(out, BsmInfo.cb_size).read() as usize != size_of::<BsmInfo>() {
        return refuse();
    }
    if flags & BSF_LUID != 0 {
        // Every program runs in one logon session; none is told apart by it.
        return fail(ERROR_NOT_SUPPORTED);
    }
    let asked = if recipients == 0 { 0 } else { GuestPtr::<u32>::new(recipients).read() };
    // BSM_ALLCOMPONENTS is 0.
    let to_applications = asked & !BSM_ALLDESKTOPS == 0 || asked & BSM_APPLICATIONS != 0;
    let Some((_block, list)) = crate::old::focus::top_level() else { return -1 };
    let mut reached = 0;
    let mut result = 1;
    for w in list.iter().filter(|_| to_applications) {
        if flags & BSF_IGNORECURRENTTASK != 0 && !foreign(w) {
            continue;
        }
        match tell(w, m, flags) {
            Answer::Took(answer) => {
                reached = BSM_APPLICATIONS;
                if answers && answer == BROADCAST_QUERY_DENY {
                    if info != 0 {
                        field!(out, BsmInfo.hwnd).write(narrow(w));
                        field!(out, BsmInfo.desktop).write(0);
                    }
                    result = 0;
                    break;
                }
                // Learn, BSF_QUERY: "sending to a subsequent recipient only
                // if the current recipient returns TRUE".
                if answers && answer == 0 {
                    break;
                }
            }
            Answer::Missed => {}
            Answer::TimedOut if flags & BSF_FORCEIFHUNG != 0 => {}
            Answer::TimedOut => {
                result = fail(ERROR_TIMEOUT);
                break;
            }
        }
    }
    if recipients != 0 {
        GuestPtr::<u32>::new(recipients).write(reached);
    }
    result
}

/// `long BroadcastSystemMessageExW(DWORD flags, LPDWORD recipients, UINT
/// message, WPARAM, LPARAM, PBSMINFO)`: positive when the message went out, 0
/// when a recipient denied a query (`info` names its window) or an argument is
/// wrong, -1 when the message could not go out.
#[unsafe(no_mangle)]
pub extern "system" fn BroadcastSystemMessageExW(flags: u32, to: Ptr, id: u32, wp: Ptr, lp: SPtr, info: Ptr) -> i32 {
    broadcast(flags, wide(to), &Message { id, wp, lp, ansi: false }, wide(info))
}

#[unsafe(no_mangle)]
pub extern "system" fn BroadcastSystemMessageExA(flags: u32, to: Ptr, id: u32, wp: Ptr, lp: SPtr, info: Ptr) -> i32 {
    broadcast(flags, wide(to), &Message { id, wp, lp, ansi: true }, wide(info))
}

#[unsafe(no_mangle)]
pub extern "system" fn BroadcastSystemMessageW(flags: u32, to: Ptr, id: u32, wp: Ptr, lp: SPtr) -> i32 {
    BroadcastSystemMessageExW(flags, to, id, wp, lp, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn BroadcastSystemMessageA(flags: u32, to: Ptr, id: u32, wp: Ptr, lp: SPtr) -> i32 {
    BroadcastSystemMessageExA(flags, to, id, wp, lp, 0)
}
