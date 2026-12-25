//! The client's networking messages in a game's hands (D1053).
//!
//! A `SteamNetworkingMessage_t` has the same member offsets on both sides, so
//! the game gets the client's own message, not a copy: only its two function
//! pointers, which the game calls with the Windows convention, are the guest's
//! while the game has it. [`Messages`] puts them in when a message goes to the
//! game and the client's back when one returns, and says when the game's own
//! `m_pfnFreeData` runs. The guest DLL gives it the memory, the functions and
//! the host's calls through [`Guest`]; the host's tests give it a model.
//!
//! The client has one release function and a function for each way it holds a
//! message's data (two were seen, D1053), which are learnt from the messages it
//! gives; none of them needs the interface, the connection or the pipe the
//! message came from.

pub mod x86;

use core::sync::atomic::{AtomicU64, Ordering};

/// `m_pData`.
pub const DATA: u64 = 0;
/// `m_cbSize` (i32), and `m_conn` after it.
pub const LENGTH: u64 = 8;
/// `m_pfnFreeData`, `void (*)(SteamNetworkingMessage_t *)`; NULL when the
/// client frees nothing.
pub const FREE_DATA: u64 = 0xB0;
/// `m_pfnRelease`, the same type.
pub const RELEASE: u64 = 0xB8;
/// The struct's size on Windows in words. On Linux it ends 4 bytes earlier,
/// and the client's object goes on 8-byte aligned behind it: a game may write
/// all of it.
pub const WORDS: usize = 27;

/// The most messages [`Messages::receive`] asks the client for at a time.
pub const RECEIVE_CHUNK: usize = 64;
/// The most messages [`Messages::send`] gives the client at a time.
pub const SEND_CHUNK: usize = 16;
/// The largest message the client sends, `k_cbMaxSteamNetworkingSocketsMessageSizeSend`:
/// it refuses a longer one by its length alone.
pub const MAX_SEND: u64 = 512 * 1024;
/// The client's functions for a message's data that are told apart.
pub const FREE_FUNCTIONS: usize = 8;
/// The result of a message the client was not asked about: minus
/// `k_EResultFail`.
pub const NOT_SENT: u64 = -2i64 as u64;

/// What went wrong with a message, for one log line each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The client uses more functions for a message's data than
    /// [`FREE_FUNCTIONS`]: the data of this message is never freed.
    TooManyFunctions,
    /// The client uses a second release function; the first one is called.
    AnotherRelease,
    /// `Release` was called for a message that is released already.
    ReleasedTwice,
    /// The game sends a message although the client never gave it one.
    NotTheClients,
    /// The host has no memory for the data of a message.
    NoMemory,
}

/// What [`Messages`] needs of the guest DLL. Addresses are the guest's; a bad
/// one faults in the guest.
pub trait Guest {
    fn read(&self, at: u64) -> u64;
    fn write(&self, at: u64, value: u64);
    fn copy(&self, to: u64, from: u64, len: u64);
    /// The guest function for `m_pfnRelease`, which calls [`Messages::release`].
    fn release_fn(&self) -> u64;
    /// Guest function `k`, below [`FREE_FUNCTIONS`], for `m_pfnFreeData`, which
    /// calls [`Messages::free_data`] with `k`.
    fn free_fn(&self, k: usize) -> u64;
    /// The address of a message's copy.
    fn lend(&self, copy: &mut [u64; WORDS]) -> u64;
    /// Call the game's `function` with `message`.
    fn call_game(&self, function: u64, message: u64);
    /// Call the client's `function` with `message`
    /// ([`crate::op::MESSAGE_FUNCTION`]).
    fn call_client(&self, function: u64, message: u64);
    /// A host buffer of `len` bytes, not 0, and the host function that frees it
    /// as a message's data ([`crate::op::MESSAGE_BUFFER`]).
    fn buffer(&self, len: u64) -> Option<(u64, u64)>;
    fn report(&self, problem: Problem);
}

/// The functions the client's messages came with: one for the process.
#[derive(Debug)]
pub struct Messages {
    release: AtomicU64,
    free: [AtomicU64; FREE_FUNCTIONS],
}

impl Default for Messages {
    fn default() -> Messages {
        Messages::new()
    }
}

impl Messages {
    pub const fn new() -> Messages {
        Messages { release: AtomicU64::new(0), free: [const { AtomicU64::new(0) }; FREE_FUNCTIONS] }
    }

    /// The number of the client's function `f` for a message's data.
    fn number(&self, f: u64) -> Option<usize> {
        self.free.iter().position(|known| {
            known.load(Ordering::Acquire) == f
                || match known.compare_exchange(0, f, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => true,
                    Err(now) => now == f,
                }
        })
    }

    /// The client's function behind the guest's `f`, `None` when `f` is not one
    /// of [`Guest::free_fn`]'s.
    fn clients(&self, g: &impl Guest, f: u64) -> Option<u64> {
        (0..FREE_FUNCTIONS).find(|&k| g.free_fn(k) == f).map(|k| self.free[k].load(Ordering::Acquire))
    }

    /// Give the game `message`, which the client gave: nothing for NULL.
    pub fn give(&self, g: &impl Guest, message: u64) {
        if message == 0 {
            return;
        }
        let release = g.read(message + RELEASE);
        if let Err(first) = self.release.compare_exchange(0, release, Ordering::AcqRel, Ordering::Acquire)
            && first != release
        {
            g.report(Problem::AnotherRelease);
        }
        let free = g.read(message + FREE_DATA);
        if free != 0 {
            let f = self.number(free).map(|k| g.free_fn(k));
            if f.is_none() {
                g.report(Problem::TooManyFunctions);
            }
            g.write(message + FREE_DATA, f.unwrap_or(0));
        }
        g.write(message + RELEASE, g.release_fn());
    }

    /// The game calls `m_pfnRelease`: its own function frees its own data, on
    /// this thread, and the client frees the rest. A second call for a message
    /// whose memory is not used again finds no function there and does nothing.
    pub fn release(&self, g: &impl Guest, message: u64) {
        if g.read(message + RELEASE) == 0 {
            return g.report(Problem::ReleasedTwice);
        }
        let free = g.read(message + FREE_DATA);
        if free != 0 {
            let client = self.clients(g, free);
            if client.is_none() && g.read(message + DATA) != 0 {
                g.call_game(free, message);
                g.write(message + DATA, 0);
            }
            g.write(message + FREE_DATA, client.unwrap_or(0));
        }
        g.write(message + RELEASE, 0);
        g.call_client(self.release.load(Ordering::Acquire), message);
    }

    /// The game calls the client's `m_pfnFreeData`, guest function `k`.
    pub fn free_data(&self, g: &impl Guest, k: usize, message: u64) {
        if let Some(f) = self.free.get(k).map(|f| f.load(Ordering::Acquire)).filter(|&f| f != 0) {
            g.call_client(f, message);
        }
    }

    /// A receive method: at most `max` messages into the game's `array`, the
    /// method's result returned. `ask` calls the client for as many as it is
    /// given room for. What the client says to no room is its own answer.
    pub fn receive(&self, g: &impl Guest, array: u64, max: i32, mut ask: impl FnMut(&mut [u64], i32) -> i32) -> i32 {
        let mut chunk = [0u64; RECEIVE_CHUNK];
        if max <= 0 {
            return ask(&mut chunk, max);
        }
        let mut got = 0i32;
        while got < max {
            let room = (max - got).min(RECEIVE_CHUNK as i32);
            let n = ask(&mut chunk[..room as usize], room).min(room);
            if n < 0 && got == 0 {
                return n;
            }
            for (i, &message) in chunk.iter().take(n.max(0) as usize).enumerate() {
                self.give(g, message);
                g.write(array + 8 * (got as u64 + i as u64), message);
            }
            got += n.max(0);
            if n < room {
                break;
            }
        }
        got
    }

    /// `SendMessages(nMessages, pMessages, pOutMessageNumberOrResult[,
    /// bDeleteFailedMessages])`: `count` messages of the game's `array`, their
    /// numbers or results to `results` unless it is NULL. `ask` gives the client
    /// a run of them and room for as many results; the client sets the entry of
    /// a sent message to 0 when `delete` is false. A message the client did not
    /// take is then the game's again, as it was, and the entries of the others
    /// are NULL in the game's array.
    ///
    /// Data the game gave with its own function is copied for the client, which
    /// frees it on a thread of its own and could not call that function there.
    /// The game's function runs here instead, once, as soon as the client has
    /// the message, with a copy of it: the message is the client's by then.
    pub fn send(
        &self,
        g: &impl Guest,
        (count, array, results): (i32, u64, u64),
        delete: bool,
        mut ask: impl FnMut(&mut [u64], &mut [u64]),
    ) {
        let release = self.release.load(Ordering::Acquire);
        let mut done = 0i32;
        while done < count {
            let n = (count - done).min(SEND_CHUNK as i32) as usize;
            let first = 8 * done as u64;
            let mut given = [0u64; SEND_CHUNK];
            let mut entries = [0u64; SEND_CHUNK];
            let mut numbers = [NOT_SENT; SEND_CHUNK];
            // The messages with a function of the game's, as the game gave them.
            let mut own = [[0u64; WORDS]; SEND_CHUNK];
            for i in 0..n {
                given[i] = g.read(array + first + 8 * i as u64);
                entries[i] = self.take(g, release, given[i], &mut own[i]);
            }
            ask(&mut entries[..n], &mut numbers[..n]);
            for i in 0..n {
                let at = first + 8 * i as u64;
                let refused = entries[i] == 0 && own[i][RELEASE as usize / 8] == REFUSED;
                let gone = !refused && (delete || entries[i] == 0);
                if refused && delete && release != 0 {
                    // The client never saw it: free it as it would have.
                    self.release(g, given[i]);
                } else if !gone && !refused {
                    self.take_back(g, entries[i], &own[i]);
                }
                if !delete && gone {
                    g.write(array + at, 0);
                }
                if results != 0 {
                    g.write(results + at, numbers[i]);
                }
                if gone && own[i][FREE_DATA as usize / 8] != 0 && own[i][DATA as usize / 8] != 0 {
                    let copy = g.lend(&mut own[i]);
                    g.call_game(own[i][FREE_DATA as usize / 8], copy);
                }
            }
            done += n as i32;
        }
    }

    /// `message` as the client may have it, and what it was in `own` when its
    /// `m_pfnFreeData` is the game's. 0, which the client answers as it answers
    /// NULL, for one it may not have; `own` says so when that is not NULL.
    fn take(&self, g: &impl Guest, release: u64, message: u64, own: &mut [u64; WORDS]) -> u64 {
        if message == 0 {
            return 0;
        }
        if release == 0 {
            g.report(Problem::NotTheClients);
            own[RELEASE as usize / 8] = REFUSED;
            return 0;
        }
        let free = g.read(message + FREE_DATA);
        if free != 0 {
            let client = self.clients(g, free);
            let mut f = client.unwrap_or(0);
            if client.is_none() {
                let data = g.read(message + DATA);
                if data != 0 {
                    let len = g.read(message + LENGTH) & 0xFFFF_FFFF;
                    let len = if len <= MAX_SEND { len } else { 0 };
                    let Some((buffer, host)) = g.buffer(len.max(1)) else {
                        g.report(Problem::NoMemory);
                        own[RELEASE as usize / 8] = REFUSED;
                        return 0;
                    };
                    g.copy(buffer, data, len);
                    f = host;
                    for (w, i) in own.iter_mut().zip(0u64..) {
                        *w = g.read(message + 8 * i);
                    }
                    g.write(message + DATA, buffer);
                } else {
                    own[FREE_DATA as usize / 8] = free;
                }
            }
            g.write(message + FREE_DATA, f);
        }
        g.write(message + RELEASE, release);
        message
    }

    /// `message`, which the client did not take, for the game again.
    fn take_back(&self, g: &impl Guest, message: u64, own: &[u64; WORDS]) {
        let (data, free) = (own[DATA as usize / 8], own[FREE_DATA as usize / 8]);
        if free == 0 {
            return self.give(g, message);
        }
        if data != 0 {
            // The copy made for the client.
            g.call_client(g.read(message + FREE_DATA), message);
        }
        g.write(message + DATA, data);
        g.write(message + FREE_DATA, free);
        g.write(message + RELEASE, g.release_fn());
    }
}

/// In a message's record: the client was not given it.
const REFUSED: u64 = u64::MAX;

#[cfg(test)]
mod tests {
    extern crate std;

    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::vec::Vec;
    use std::{assert_eq, vec};

    use super::*;

    const CLIENT_RELEASE: u64 = 0xC000;
    const CLIENT_FREE: u64 = 0xC100;
    const OTHER_FREE: u64 = 0xC200;
    const HOST_FREE: u64 = 0xC300;
    const GUEST_RELEASE: u64 = 0x6000;
    const GUEST_FREE: u64 = 0x6100;
    const GAME_FREE: u64 = 0x6F00;
    /// Where the model puts messages, buffers and copies, 256 bytes apart.
    const HEAP: u64 = 0x10000;

    /// Memory by byte, the client's functions, and what was called.
    #[derive(Default)]
    struct Model {
        bytes: RefCell<BTreeMap<u64, u8>>,
        next: Cell<u64>,
        client: RefCell<Vec<(u64, u64)>>,
        /// The game's free function's calls: the message's data address, its
        /// first byte then, and `m_nUserData`.
        game: RefCell<Vec<(u64, u8, u64)>>,
        problems: RefCell<Vec<Problem>>,
        full: Cell<bool>,
        freed: RefCell<Vec<u64>>,
    }

    impl Model {
        fn alloc(&self) -> u64 {
            let n = self.next.get();
            self.next.set(n + 1);
            HEAP + 256 * n
        }
        /// A message as the client gives it.
        fn message(&self, data: u64, len: u64, free: u64) -> u64 {
            let m = self.alloc();
            for (at, v) in [(DATA, data), (LENGTH, len | 7 << 32), (FREE_DATA, free), (RELEASE, CLIENT_RELEASE)] {
                self.write(m + at, v);
            }
            self.write(m + 0xC8, 0xAB00 + m);
            m
        }
        fn byte(&self, at: u64) -> u8 {
            self.bytes.borrow().get(&at).copied().unwrap_or(0)
        }
        fn functions(&self, m: u64) -> (u64, u64) {
            (self.read(m + FREE_DATA), self.read(m + RELEASE))
        }
    }

    impl Guest for Model {
        fn read(&self, at: u64) -> u64 {
            u64::from_le_bytes(core::array::from_fn(|i| self.byte(at + i as u64)))
        }
        fn write(&self, at: u64, value: u64) {
            self.bytes.borrow_mut().extend((at..).zip(value.to_le_bytes()));
        }
        fn copy(&self, to: u64, from: u64, len: u64) {
            for i in 0..len {
                let b = self.byte(from + i);
                self.bytes.borrow_mut().insert(to + i, b);
            }
        }
        fn release_fn(&self) -> u64 {
            GUEST_RELEASE
        }
        fn free_fn(&self, k: usize) -> u64 {
            GUEST_FREE + k as u64
        }
        fn lend(&self, copy: &mut [u64; WORDS]) -> u64 {
            let m = self.alloc();
            for (at, w) in (m..).step_by(8).zip(copy.iter()) {
                self.write(at, *w);
            }
            m
        }
        fn call_game(&self, function: u64, message: u64) {
            assert_eq!(function, GAME_FREE);
            let data = self.read(message + DATA);
            self.game.borrow_mut().push((data, self.byte(data), self.read(message + 0xC8)));
        }
        fn call_client(&self, function: u64, message: u64) {
            self.client.borrow_mut().push((function, message));
            // The client's release calls the function that is there itself.
            let free = if function == CLIENT_RELEASE { self.read(message + FREE_DATA) } else { function };
            assert!(
                [0, CLIENT_FREE, OTHER_FREE, HOST_FREE].contains(&free),
                "{free:#x} is no function of the client's"
            );
            if self.read(message + DATA) != 0 && free != 0 {
                self.freed.borrow_mut().push(self.read(message + DATA));
            }
        }
        fn buffer(&self, _len: u64) -> Option<(u64, u64)> {
            (!self.full.get()).then(|| (self.alloc(), HOST_FREE))
        }
        fn report(&self, problem: Problem) {
            self.problems.borrow_mut().push(problem);
        }
    }

    #[test]
    fn a_received_message_is_the_clients_own_with_the_guests_functions() {
        let (g, all) = (Model::default(), Messages::new());
        let sent: Vec<u64> =
            (0..130).map(|i| g.message(0x900_0000 + i, 1, if i == 1 { OTHER_FREE } else { CLIENT_FREE })).collect();
        let array = 0x100;
        let mut left = sent.clone().into_iter();
        let mut asked = Vec::new();
        let n = all.receive(&g, array, 200, |room, max| {
            asked.push(max);
            assert_eq!(room.len(), max as usize);
            let mut n = 0;
            for (slot, m) in room.iter_mut().zip(left.by_ref().take(max as usize)) {
                *slot = m;
                n += 1;
            }
            n
        });
        assert_eq!((n, asked), (130, vec![64, 64, 64]), "until the client has no more");
        for (i, &m) in (0u64..).zip(&sent) {
            assert_eq!(g.read(array + 8 * i), m);
            assert_eq!(g.functions(m), (GUEST_FREE + u64::from(i == 1), GUEST_RELEASE));
        }
        assert_eq!(g.read(array + 8 * 130), 0, "nothing behind them");

        all.release(&g, sent[1]);
        all.release(&g, sent[0]);
        assert_eq!(*g.client.borrow(), [(CLIENT_RELEASE, sent[1]), (CLIENT_RELEASE, sent[0])]);
        assert_eq!(*g.freed.borrow(), [0x900_0001, 0x900_0000]);
        assert_eq!(g.functions(sent[1]), (OTHER_FREE, 0), "the client's function was back");
        all.release(&g, sent[1]);
        assert_eq!(g.client.borrow().len(), 2);
        assert_eq!(*g.problems.borrow(), [Problem::ReleasedTwice]);
        // The game calls the client's function itself.
        all.free_data(&g, 1, sent[2]);
        all.free_data(&g, 5, sent[2]);
        all.free_data(&g, FREE_FUNCTIONS, sent[2]);
        assert_eq!(g.client.borrow()[2..], [(OTHER_FREE, sent[2])]);
    }

    #[test]
    fn the_clients_own_answers_to_a_receive_pass() {
        let (g, all) = (Model::default(), Messages::new());
        for (max, answer) in [(5, -1), (5, 0), (0, 0), (-3, -1)] {
            let mut asked = Vec::new();
            let r = all.receive(&g, 0x100, max, |_, n| {
                asked.push(n);
                answer
            });
            assert_eq!((r, asked), (answer, vec![max]));
        }
        assert!(g.bytes.borrow().is_empty(), "no word of the game's array is written");
        // An error after the first messages does not take them back.
        let mut turn = 0;
        let r = all.receive(&g, 0x100, 100, |room, _| {
            turn += 1;
            for r in room.iter_mut() {
                *r = g.message(1, 1, CLIENT_FREE);
            }
            if turn == 1 { 64 } else { -1 }
        });
        assert_eq!(r, 64);
    }

    #[test]
    fn more_client_functions_than_the_table_holds() {
        let (g, all) = (Model::default(), Messages::new());
        for k in 0..=FREE_FUNCTIONS as u64 {
            let m = g.message(1, 1, 0xD000 + k);
            all.give(&g, m);
            let want = if k < FREE_FUNCTIONS as u64 { GUEST_FREE + k } else { 0 };
            assert_eq!(g.functions(m), (want, GUEST_RELEASE));
        }
        assert_eq!(*g.problems.borrow(), [Problem::TooManyFunctions]);
        all.give(&g, 0);
        let m = g.message(0, 0, 0);
        g.write(m + RELEASE, 0xC008);
        all.give(&g, m);
        assert_eq!(g.functions(m), (0, GUEST_RELEASE), "no data, no function");
        assert_eq!(g.problems.borrow()[1..], [Problem::AnotherRelease]);
    }

    #[test]
    fn a_game_owned_buffer_is_freed_by_the_game_when_it_releases_the_message() {
        let (g, all) = (Model::default(), Messages::new());
        let m = g.message(0, 0, 0);
        all.give(&g, m);
        g.write(m + DATA, 0x500);
        g.write(m + FREE_DATA, GAME_FREE);
        all.release(&g, m);
        assert_eq!(*g.game.borrow(), [(0x500, 0, 0xAB00 + m)]);
        assert_eq!(*g.client.borrow(), [(CLIENT_RELEASE, m)]);
        assert!(g.freed.borrow().is_empty());
        // Without data its function is not called, as the client's rule is.
        let m = g.message(0, 0, 0);
        all.give(&g, m);
        g.write(m + FREE_DATA, GAME_FREE);
        all.release(&g, m);
        assert_eq!(g.game.borrow().len(), 1);
    }

    /// Four messages from AllocateMessage: the client's data, the game's own
    /// with its function, the game's without one, and none; then NULL.
    fn batch(g: &Model, all: &Messages) -> [u64; 5] {
        let m = [g.message(0x900_0000, 3, CLIENT_FREE), g.message(0, 0, 0), g.message(0, 0, 0), g.message(0, 0, 0)];
        for m in m {
            all.give(g, m);
        }
        g.write(m[1] + DATA, 0x500);
        g.write(m[1] + LENGTH, 9 | 7 << 32);
        g.write(m[1] + FREE_DATA, GAME_FREE);
        g.bytes.borrow_mut().extend((0x500..).zip(*b"game data"));
        g.write(m[2] + DATA, 0x600);
        for (i, m) in (0..).zip(m) {
            g.write(0x100 + 8 * i, m);
        }
        g.write(0x100 + 8 * 4, 0);
        [m[0], m[1], m[2], m[3], 0]
    }

    #[test]
    fn sent_messages_are_the_clients_and_the_games_function_runs_once() {
        for delete in [true, false] {
            let (g, all) = (Model::default(), Messages::new());
            let m = batch(&g, &all);
            all.send(&g, (5, 0x100, 0x200), delete, |entries, numbers| {
                assert_eq!(*entries, m);
                for &m in &m[..4] {
                    assert_eq!(g.read(m + RELEASE), CLIENT_RELEASE);
                }
                assert_eq!(g.functions(m[0]).0, CLIENT_FREE);
                assert_eq!(g.functions(m[1]).0, HOST_FREE);
                assert_eq!(g.functions(m[2]).0, 0);
                assert_eq!(g.read(m[2] + DATA), 0x600, "memory the game never takes back is used in place");
                let copy = g.read(m[1] + DATA);
                assert_ne!(copy, 0x500);
                assert!((0..9).all(|i| g.byte(copy + i) == b"game data"[i as usize]));
                assert!(g.game.borrow().is_empty(), "not before the client has it");
                for (i, n) in (1u64..).zip(numbers.iter_mut()) {
                    *n = i;
                }
                if !delete {
                    entries.fill(0);
                }
            });
            assert_eq!(*g.game.borrow(), [(0x500, b'g', 0xAB00 + m[1])], "delete {delete}");
            assert!((0..5).all(|i| g.read(0x200 + 8 * i) == i + 1));
            let left: Vec<u64> = (0..5).map(|i| g.read(0x100 + 8 * i)).collect();
            assert_eq!(left, if delete { m.to_vec() } else { vec![0; 5] });
            assert!(g.client.borrow().is_empty() && g.problems.borrow().is_empty());
        }
    }

    #[test]
    fn a_message_the_client_did_not_take_is_the_games_again() {
        let (g, all) = (Model::default(), Messages::new());
        let m = batch(&g, &all);
        all.send(&g, (5, 0x100, 0), false, |_, _| {});
        assert!(g.game.borrow().is_empty());
        assert_eq!(g.functions(m[0]), (GUEST_FREE, GUEST_RELEASE));
        assert_eq!((g.functions(m[1]), g.read(m[1] + DATA)), ((GAME_FREE, GUEST_RELEASE), 0x500));
        assert_eq!(g.functions(m[2]), (0, GUEST_RELEASE));
        assert_eq!(g.client.borrow().len(), 1, "the client's copy of the data is freed");
        assert_eq!(g.client.borrow()[0], (HOST_FREE, m[1]));
        assert!((0..4).all(|i| g.read(0x100 + 8 * i) == m[i as usize]));
        // Sent again, or released: once either way.
        all.release(&g, m[1]);
        assert_eq!(g.game.borrow().len(), 1);
    }

    #[test]
    fn sends_go_in_runs_and_keep_their_order() {
        let (g, all) = (Model::default(), Messages::new());
        let m: Vec<u64> = (0..40).map(|_| g.message(0, 0, 0)).collect();
        for (i, &m) in (0..).zip(&m) {
            all.give(&g, m);
            g.write(0x100 + 8 * i, m);
        }
        let mut seen = Vec::new();
        let mut runs = Vec::new();
        all.send(&g, (40, 0x100, 0x400), true, |entries, numbers| {
            runs.push(entries.len());
            assert!(numbers.iter().all(|&n| n == NOT_SENT));
            seen.extend_from_slice(entries);
        });
        assert_eq!((seen, runs), (m, vec![16, 16, 8]));
        assert_eq!(g.read(0x400 + 8 * 39), NOT_SENT, "what a call that did not run leaves");
        for count in [0, -1, i32::MIN] {
            all.send(&g, (count, 0, 0), true, |_, _| panic!("no message to send"));
        }
    }

    #[test]
    fn a_message_the_client_may_not_have() {
        // The client never gave one, so no function of its own is known.
        let (g, all) = (Model::default(), Messages::new());
        let m = g.message(0, 0, 0);
        g.write(0x100, m);
        for delete in [true, false] {
            all.send(&g, (1, 0x100, 0), delete, |entries, _| assert_eq!(*entries, [0]));
            assert_eq!(g.read(0x100), m);
        }
        assert_eq!(*g.problems.borrow(), [Problem::NotTheClients; 2]);
        assert!(g.client.borrow().is_empty());

        // No memory for the game's data.
        for delete in [false, true] {
            let (g, all) = (Model::default(), Messages::new());
            let m = batch(&g, &all);
            g.full.set(true);
            all.send(&g, (2, 0x100, 0), delete, |entries, _| {
                assert_eq!(*entries, [m[0], 0]);
                entries[0] = 0;
            });
            assert_eq!(*g.problems.borrow(), [Problem::NoMemory]);
            if delete {
                assert_eq!(*g.game.borrow(), [(0x500, b'g', 0xAB00 + m[1])]);
                assert_eq!(*g.client.borrow(), [(CLIENT_RELEASE, m[1])]);
            } else {
                assert_eq!((g.read(0x100), g.read(0x108)), (0, m[1]));
                assert_eq!((g.functions(m[1]), g.read(m[1] + DATA)), ((GAME_FREE, GUEST_RELEASE), 0x500));
            }
        }
    }

    #[test]
    fn a_length_the_client_refuses_is_not_read() {
        let (g, all) = (Model::default(), Messages::new());
        for len in [MAX_SEND + 1, 0xFFFF_FFFF, 0] {
            let m = batch(&g, &all);
            g.write(m[1] + LENGTH, len);
            g.write(0x100, m[1]);
            all.send(&g, (1, 0x100, 0), true, |entries, _| {
                assert_eq!(g.read(entries[0] + LENGTH), len, "the client sees what the game asked for");
                assert_eq!(g.byte(g.read(entries[0] + DATA)), 0, "nothing was copied");
            });
        }
        assert_eq!(g.game.borrow().len(), 3);
    }
}
