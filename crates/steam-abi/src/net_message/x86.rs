//! Networking messages for a 32-bit game (D1180).
//!
//! The client's message is a 64-bit struct above 4 GiB, so the game cannot have it
//! as an x64 game has (D1053). It gets one of its own instead, in its heap, with
//! the data behind it, and the client's is released as soon as it is copied. A
//! message the game sends is copied into one the client allocates for it.

use super::{DATA, FREE_DATA, NOT_SENT, RECEIVE_CHUNK, RELEASE, SEND_CHUNK};

/// The struct's size on x64 Windows in bytes, and on Linux, where it ends 4 bytes
/// earlier and the client's object goes on behind it.
const SIZE_64: usize = 8 * super::WORDS;
const SIZE_LINUX: usize = SIZE_64 - 4;
/// The struct's size on x86.
pub const SIZE: usize = 208;
/// `m_pData`, `m_cbSize`, `m_pfnFreeData` and `m_pfnRelease` on x86.
pub const DATA_32: u64 = 0;
pub const LENGTH_32: u64 = 4;
pub const FREE_DATA_32: u64 = 176;
pub const RELEASE_32: u64 = 180;

/// The members that are no pointers: x64 offset, x86 offset, size. The size and
/// the connection; the peer's identity, which has no alignment of its own; the
/// connection's user data, the time and the number; the channel and the flags; the
/// message's user data; the lane.
const MEMBERS: [(usize, usize, usize); 6] =
    [(8, 4, 8), (16, 12, 136), (152, 152, 24), (192, 184, 8), (200, 192, 8), (208, 200, 4)];
/// Of those, what the game sets in a message it sends: all but the size, which
/// the client has from its allocation, and the time and the number.
const SENT: [(usize, usize, usize); 6] =
    [(12, 8, 4), (16, 12, 136), (152, 152, 8), (192, 184, 8), (200, 192, 8), (208, 200, 4)];

/// What the conversion needs of the 32-bit DLL. `u64` addresses are the client's,
/// `u32` ones the game's.
pub trait Guest {
    /// Copy the client's memory at `from` into `to`; false when it was not.
    fn read(&self, from: u64, to: &mut [u8]) -> bool;
    /// Copy `len` bytes of the client's memory into the game's.
    fn read_to(&self, from: u64, to: u32, len: u32) -> bool;
    /// Copy `from` into the client's memory at `to`.
    fn write(&self, to: u64, from: &[u8]) -> bool;
    /// Copy `len` bytes of the game's memory into the client's.
    fn write_from(&self, to: u64, from: u32, len: u32) -> bool;
    /// A new block of the game's heap, zeroed; 0 without memory.
    fn alloc(&self, len: u32) -> u32;
    fn free(&self, block: u32);
    fn load(&self, at: u32, to: &mut [u8]);
    fn store(&self, at: u32, from: &[u8]);
    /// The DLL's functions for `m_pfnRelease`, which calls [`release`], and for
    /// `m_pfnFreeData` of data behind the message, which does nothing: the data
    /// goes with it.
    fn release_fn(&self) -> u32;
    fn free_fn(&self) -> u32;
    /// Call the game's `function` with `message` (cdecl).
    fn call_game(&self, function: u32, message: u32);
    /// Call the client's `function` with its `message`.
    fn call_client(&self, function: u64, message: u64);
    /// A message of the client's with `len` bytes of data, 0 for none.
    fn allocate(&self, len: u32) -> u64;
}

fn word(g: &impl Guest, at: u32) -> u32 {
    let mut b = [0u8; 4];
    g.load(at, &mut b);
    u32::from_le_bytes(b)
}

fn word64(b: &[u8; SIZE_64], at: u64) -> u64 {
    let at = at as usize;
    core::array::from_fn::<u8, 8, _>(|i| b[at + i]).iter().rev().fold(0, |v, &b| v << 8 | u64::from(b))
}

/// A message of the game's with room for `len` bytes, which are zero; 0 without
/// memory.
pub fn allocate(g: &impl Guest, len: u32) -> u32 {
    let Some(size) = len.checked_add(SIZE as u32) else { return 0 };
    let m = g.alloc(size);
    if m != 0 {
        if len != 0 {
            g.store(m + DATA_32 as u32, &(m + SIZE as u32).to_le_bytes());
            g.store(m + FREE_DATA_32 as u32, &g.free_fn().to_le_bytes());
        }
        g.store(m + LENGTH_32 as u32, &len.to_le_bytes());
        g.store(m + RELEASE_32 as u32, &g.release_fn().to_le_bytes());
    }
    m
}

/// The game's copy of the client's `message`, which is released; 0 when it cannot
/// be made.
fn take(g: &impl Guest, message: u64) -> u32 {
    let mut theirs = [0u8; SIZE_64];
    if !g.read(message, &mut theirs[..SIZE_LINUX]) {
        return 0;
    }
    let len = word64(&theirs, 8) as u32;
    let data = word64(&theirs, DATA);
    let len = if data == 0 || len > i32::MAX as u32 { 0 } else { len };
    let mut m = allocate(g, len);
    if m != 0 {
        for (x64, x86, size) in MEMBERS {
            g.store(m + x86 as u32, &theirs[x64..x64 + size]);
        }
        if len != 0 && !g.read_to(data, m + SIZE as u32, len) {
            g.free(m);
            m = 0;
        }
    }
    g.call_client(word64(&theirs, RELEASE), message);
    m
}

/// A receive method: at most `max` messages into the game's `array`, the method's
/// result returned; `ask` calls the client, as for [`super::Messages::receive`]. A
/// message there is no memory for is lost, and the count is of those given.
pub fn receive(g: &impl Guest, array: u32, max: i32, mut ask: impl FnMut(&mut [u64], i32) -> i32) -> i32 {
    let mut chunk = [0u64; RECEIVE_CHUNK];
    if max <= 0 {
        return ask(&mut chunk, max);
    }
    let (mut asked, mut got) = (0i32, 0i32);
    while asked < max {
        let room = (max - asked).min(RECEIVE_CHUNK as i32);
        let n = ask(&mut chunk[..room as usize], room).min(room);
        if n < 0 && asked == 0 {
            return n;
        }
        asked += room;
        for &message in chunk.iter().take(n.max(0) as usize) {
            let m = if message == 0 { 0 } else { take(g, message) };
            if m != 0 {
                g.store(array + 4 * got as u32, &m.to_le_bytes());
                got += 1;
            }
        }
        if n < room {
            break;
        }
    }
    got
}

/// The game calls `m_pfnRelease`: its own function frees its own data, then the
/// message goes. Memory released is not read again, so a second call is the
/// heap's to notice, as on Windows.
pub fn release(g: &impl Guest, message: u32) {
    let free = word(g, message + FREE_DATA_32 as u32);
    if free != 0 && free != g.free_fn() && word(g, message + DATA_32 as u32) != 0 {
        g.call_game(free, message);
    }
    g.free(message);
}

/// The client's copy of the game's `message`, 0 when it has none.
fn give(g: &impl Guest, message: u32) -> u64 {
    let mut ours = [0u8; SIZE];
    g.load(message, &mut ours);
    let at = |o: u64| u32::from_le_bytes(core::array::from_fn(|i| ours[o as usize + i]));
    let (data, len) = (at(DATA_32), at(LENGTH_32));
    // A longer one the client refuses by its length alone.
    if u64::from(len) > super::MAX_SEND || (data == 0 && len != 0) {
        return 0;
    }
    let m = g.allocate(len);
    let mut theirs = [0u8; 8];
    if m == 0 || !g.read(m + DATA, &mut theirs) {
        return 0;
    }
    let sent = SENT.iter().all(|&(x64, x86, size)| g.write(m + x64 as u64, &ours[x86..x86 + size]))
        && (len == 0 || g.write_from(u64::from_le_bytes(theirs), data, len));
    debug_assert!(sent, "the client's own message is written");
    m
}

/// `SendMessages(nMessages, pMessages, pOutMessageNumberOrResult[,
/// bDeleteFailedMessages])`, as [`super::Messages::send`]: `ask` gives the client a
/// run of messages, which it owns from then on, sent or not, and room for their
/// results. A message the client did not take stays the game's unless `delete`.
pub fn send(
    g: &impl Guest,
    (count, array, results): (i32, u32, u32),
    delete: bool,
    mut ask: impl FnMut(&mut [u64], &mut [u64]),
) {
    let mut done = 0i32;
    while done < count {
        let n = (count - done).min(SEND_CHUNK as i32) as usize;
        let mut given = [0u32; SEND_CHUNK];
        let mut entries = [0u64; SEND_CHUNK];
        let mut numbers = [NOT_SENT; SEND_CHUNK];
        for i in 0..n {
            given[i] = word(g, array + 4 * (done as u32 + i as u32));
            entries[i] = if given[i] == 0 { 0 } else { give(g, given[i]) };
        }
        ask(&mut entries[..n], &mut numbers[..n]);
        for i in 0..n {
            if given[i] != 0 && entries[i] == 0 {
                // What the client says of a NULL entry is not about this message.
                numbers[i] = NOT_SENT;
            }
            let at = done as u32 + i as u32;
            if given[i] != 0 && (delete || numbers[i] as i64 >= 0) {
                release(g, given[i]);
                if !delete {
                    g.store(array + 4 * at, &[0; 4]);
                }
            }
            if results != 0 {
                g.store(results + 8 * at, &numbers[i].to_le_bytes());
            }
        }
        done += n as i32;
    }
}

const _: () = assert!(FREE_DATA == 176 && RELEASE == 184, "the x64 offsets MEMBERS goes around");

#[cfg(test)]
mod tests {
    extern crate std;

    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::vec::Vec;
    use std::{assert_eq, vec};

    use super::*;

    const RELEASE_FN: u32 = 0x100;
    const FREE_FN: u32 = 0x200;
    const GAME_FREE: u32 = 0x300;
    const CLIENT_RELEASE: u64 = 0x7F00_0000_0100;
    const ARRAY: u32 = 0x1000;
    const RESULTS: u32 = 0x2000;

    /// Both memories by byte, what is allocated in each, and the calls made.
    #[derive(Default)]
    struct Model {
        low: RefCell<BTreeMap<u32, u8>>,
        high: RefCell<BTreeMap<u64, u8>>,
        next: Cell<u32>,
        blocks: RefCell<Vec<u32>>,
        released: RefCell<Vec<(u64, u64)>>,
        game: RefCell<Vec<(u32, u32)>>,
        full: Cell<bool>,
    }

    impl Model {
        fn put(&self, at: u64, bytes: &[u8]) {
            self.high.borrow_mut().extend((at..).zip(bytes.iter().copied()));
        }
        fn get(&self, at: u64, len: usize) -> Vec<u8> {
            (at..).take(len).map(|a| self.high.borrow().get(&a).copied().unwrap_or(0)).collect()
        }
        fn low(&self, at: u32, len: usize) -> Vec<u8> {
            let mut v = vec![0; len];
            self.load(at, &mut v);
            v
        }
        /// A message of the client's: member `x64` offset `n` holds `n` and up.
        fn message(&self, m: u64, data: &[u8]) -> u64 {
            self.put(m, &(0..SIZE_LINUX as u8).collect::<Vec<_>>());
            self.put(m, &(m + 0x1000).to_le_bytes());
            self.put(m + 8, &(data.len() as u32).to_le_bytes());
            self.put(m + RELEASE, &CLIENT_RELEASE.to_le_bytes());
            self.put(m + 0x1000, data);
            m
        }
    }

    impl Guest for Model {
        fn read(&self, from: u64, to: &mut [u8]) -> bool {
            to.copy_from_slice(&self.get(from, to.len()));
            true
        }
        fn read_to(&self, from: u64, to: u32, len: u32) -> bool {
            self.store(to, &self.get(from, len as usize));
            true
        }
        fn write(&self, to: u64, from: &[u8]) -> bool {
            self.put(to, from);
            true
        }
        fn write_from(&self, to: u64, from: u32, len: u32) -> bool {
            self.put(to, &self.low(from, len as usize));
            true
        }
        fn alloc(&self, _len: u32) -> u32 {
            if self.full.get() {
                return 0;
            }
            self.next.set(self.next.get() + 1);
            let b = 0x10_0000 + 0x1000 * self.next.get();
            self.blocks.borrow_mut().push(b);
            b
        }
        fn free(&self, block: u32) {
            let mut blocks = self.blocks.borrow_mut();
            let i = blocks.iter().position(|&b| b == block).expect("a live block");
            blocks.remove(i);
        }
        fn load(&self, at: u32, to: &mut [u8]) {
            for (a, b) in (at..).zip(to) {
                *b = self.low.borrow().get(&a).copied().unwrap_or(0);
            }
        }
        fn store(&self, at: u32, from: &[u8]) {
            self.low.borrow_mut().extend((at..).zip(from.iter().copied()));
        }
        fn release_fn(&self) -> u32 {
            RELEASE_FN
        }
        fn free_fn(&self) -> u32 {
            FREE_FN
        }
        fn call_game(&self, function: u32, message: u32) {
            self.game.borrow_mut().push((function, message));
        }
        fn call_client(&self, function: u64, message: u64) {
            self.released.borrow_mut().push((function, message));
        }
        fn allocate(&self, len: u32) -> u64 {
            self.next.set(self.next.get() + 1);
            let m = 0x7F10_0000_0000 + 0x10000 * u64::from(self.next.get());
            self.put(m + DATA, &(m + 0x1000).to_le_bytes());
            self.put(m + 8, &len.to_le_bytes());
            m
        }
    }

    #[test]
    fn a_received_message_is_copied_and_the_clients_released() {
        let g = Model::default();
        let a = g.message(0x7F00_0001_0000, b"hello");
        let b = g.message(0x7F00_0002_0000, b"");
        let n = receive(&g, ARRAY, 200, |room, max| {
            assert_eq!((room.len(), max), (RECEIVE_CHUNK, RECEIVE_CHUNK as i32));
            room[0] = a;
            room[1] = b;
            2
        });
        assert_eq!(n, 2);
        assert_eq!(*g.released.borrow(), [(CLIENT_RELEASE, a), (CLIENT_RELEASE, b)]);
        let (m, empty) = (word(&g, ARRAY), word(&g, ARRAY + 4));
        assert_eq!(word(&g, m), m + SIZE as u32);
        assert_eq!(g.low(m + SIZE as u32, 5), b"hello");
        assert_eq!((word(&g, m + 4), word(&g, m + 176), word(&g, m + 180)), (5, FREE_FN, RELEASE_FN));
        // Each member where the 32-bit compiler has it, from where the 64-bit has.
        for (x86, x64) in
            [(8, 12), (12, 16), (147, 151), (152, 152), (168, 168), (184, 192), (188, 196), (192, 200), (200, 208)]
        {
            assert_eq!(g.low(m + x86, 1), [x64], "{x86}");
        }
        assert_eq!((word(&g, empty), word(&g, empty + 176), word(&g, empty + 180)), (0, 0, RELEASE_FN));
        release(&g, m);
        release(&g, empty);
        assert!(g.blocks.borrow().is_empty() && g.game.borrow().is_empty());

        assert_eq!(receive(&g, ARRAY, 0, |_, max| 40 + max), 40, "the client's own answer to no room");
        assert_eq!(receive(&g, ARRAY, 5, |_, _| -1), -1);
        g.full.set(true);
        assert_eq!(
            receive(&g, ARRAY, 1, |room, _| {
                room[0] = a;
                1
            }),
            0,
            "no memory: lost, and released"
        );
        assert_eq!(g.released.borrow().len(), 3);
    }

    #[test]
    fn a_sent_message_is_the_clients_copy() {
        let g = Model::default();
        let own = allocate(&g, 3);
        g.store(word(&g, own), b"abc");
        g.store(own + 8, &77u32.to_le_bytes());
        g.store(own + 192, &0x1122_3344_5566_7788u64.to_le_bytes());
        // The second has data of the game's, with its own function.
        let other = allocate(&g, 0);
        g.store(0x9000, b"theirs");
        g.store(other, &0x9000u32.to_le_bytes());
        g.store(other + 4, &6u32.to_le_bytes());
        g.store(other + 176, &GAME_FREE.to_le_bytes());
        let long = allocate(&g, 0);
        g.store(long + 4, &(super::super::MAX_SEND as u32 + 1).to_le_bytes());
        for (i, m) in [own, other, 0, long].into_iter().enumerate() {
            g.store(ARRAY + 4 * i as u32, &m.to_le_bytes());
        }
        send(&g, (4, ARRAY, RESULTS), false, |messages, results| {
            assert_eq!(messages[2..], [0, 0]);
            assert_eq!(g.get(messages[0] + 0x1000, 3), b"abc");
            assert_eq!(g.get(messages[0] + 12, 4), 77u32.to_le_bytes());
            assert_eq!(g.get(messages[0] + 200, 8), 0x1122_3344_5566_7788u64.to_le_bytes());
            assert_eq!(g.get(messages[1] + 0x1000, 6), b"theirs");
            // The first is sent, the second refused: the client frees both.
            results.copy_from_slice(&[5, -8i64 as u64, -8i64 as u64, 0]);
        });
        assert_eq!(*g.blocks.borrow(), [other, long], "a sent message is gone, the others are the game's");
        let entries: Vec<u32> = (0..4).map(|i| word(&g, ARRAY + 4 * i)).collect();
        assert_eq!(entries, [0, other, 0, long]);
        let results: Vec<u8> = [5i64, -8, -8, -2].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(g.low(RESULTS, 32), results);
        assert!(g.game.borrow().is_empty());

        send(&g, (4, ARRAY, 0), true, |_, results| results.fill(-8i64 as u64));
        assert!(g.blocks.borrow().is_empty(), "failed messages are deleted");
        assert_eq!(*g.game.borrow(), [(GAME_FREE, other)], "its function runs once");
    }
}
