//! Networking messages on x64 (D1053): the game gets the client's own message,
//! with two functions of this DLL in it; [`net_message`] has the rules.

use guest_common::log::Once;
use guest_common::ptr;
use steam_abi::{
    BLOCK_SLOTS,
    net_message::{self, Messages, Problem},
    op,
};

use crate::{call, forward, handle_of};

static MESSAGES: Messages = Messages::new();

/// `m_pfnRelease` of a message the game has.
extern "C" fn release_message(message: u64) {
    MESSAGES.release(&Game, message);
}

/// `m_pfnFreeData` of a message whose data the client's function `K` frees.
extern "C" fn free_message_data<const K: usize>(message: u64) {
    MESSAGES.free_data(&Game, K, message);
}

type MessageFn = extern "C" fn(u64);
static RELEASE_MESSAGE: MessageFn = release_message;
static FREE_MESSAGE_DATA: [MessageFn; net_message::FREE_FUNCTIONS] = [
    free_message_data::<0>,
    free_message_data::<1>,
    free_message_data::<2>,
    free_message_data::<3>,
    free_message_data::<4>,
    free_message_data::<5>,
    free_message_data::<6>,
    free_message_data::<7>,
];

static MESSAGE_LINES: Once = Once::new();

/// The process as [`Messages`] needs it.
struct Game;

impl net_message::Guest for Game {
    fn read(&self, at: u64) -> u64 {
        ptr::read_u64(at)
    }
    fn write(&self, at: u64, value: u64) {
        ptr::write_u64(at, value);
    }
    fn copy(&self, to: u64, from: u64, len: u64) {
        ptr::copy(to, from, len);
    }
    fn release_fn(&self) -> u64 {
        RELEASE_MESSAGE as usize as u64
    }
    fn free_fn(&self, k: usize) -> u64 {
        FREE_MESSAGE_DATA[k] as usize as u64
    }
    fn lend(&self, copy: &mut [u64; net_message::WORDS]) -> u64 {
        ptr::addr_of(copy)
    }
    fn call_game(&self, function: u64, message: u64) {
        ptr::call1(function, message);
    }
    fn call_client(&self, function: u64, message: u64) {
        let _ = call(op::MESSAGE_FUNCTION, &[function, message]);
    }
    fn buffer(&self, len: u64) -> Option<(u64, u64)> {
        let mut free = 0u64;
        let buffer = call(op::MESSAGE_BUFFER, &[len, ptr::addr_of(&mut free)]).ok()?;
        (buffer != 0).then_some((buffer, free))
    }
    fn report(&self, problem: Problem) {
        let (bit, line): (u64, &[u8]) = match problem {
            Problem::TooManyFunctions => {
                (1, b"the client frees messages in more ways than 8; some data is never freed")
            }
            Problem::AnotherRelease => (2, b"the client has a second release function; the first is used"),
            Problem::ReleasedTwice => (4, b"the game released a message twice; the second time does nothing"),
            Problem::NotTheClients => (8, b"the game sends a message that is not the client's; it is not sent"),
            Problem::NoMemory => (16, b"no memory for a message's data; it is not sent"),
        };
        MESSAGE_LINES.log(bit, &[b"steamclient64: networking messages: ", line, b" (D1053)"]);
    }
}

/// A method that gives the game messages: its last two arguments are the
/// game's array and the array's length.
pub(crate) fn receive_messages(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    let mut given = [0u64; BLOCK_SLOTS - 2];
    given[..args.len()].copy_from_slice(args);
    let at = args.len() - 2;
    let (array, max) = (args[at], args[at + 1] as i32);
    let n = MESSAGES.receive(&Game, array, max, |room, n| {
        given[at] = ptr::addr_of(&mut room[0]);
        given[at + 1] = n as u32 as u64;
        forward(index, slot, this, &given[..args.len()]) as i32
    });
    n as u32 as u64
}

/// `SendMessages(nMessages, pMessages, pOutMessageNumberOrResult[,
/// bDeleteFailedMessages])`; without the last argument failed messages are
/// deleted.
pub(crate) fn send_messages(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    if handle_of(index, this).is_none() {
        return forward(index, slot, this, args);
    }
    let delete = args.get(3).is_none_or(|v| v & 0xff != 0);
    MESSAGES.send(&Game, (args[0] as i32, args[1], args[2]), delete, |messages, results| {
        let part =
            [messages.len() as u64, ptr::addr_of(&mut messages[0]), ptr::addr_of(&mut results[0]), delete.into()];
        forward(index, slot, this, &part[..args.len()]);
    });
    0
}

/// `ISteamNetworkingUtils::AllocateMessage(int cbAllocateBuffer)`. The client
/// gives a negative size to its allocator, so it is not asked for one.
pub(crate) fn allocate_message(index: u16, slot: u16, this: u64, args: &[u64]) -> u64 {
    if (args[0] as i32) < 0 {
        return 0;
    }
    let message = forward(index, slot, this, args);
    MESSAGES.give(&Game, message);
    message
}
