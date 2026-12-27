//! The family arena (M9 Task 13, D272): the state a process and its
//! descendants share. One memfd, mapped `MAP_SHARED` by every member, holds
//! the authoritative state of every exported event, mutex and semaphore, the
//! family's process/thread id allocator, its member table and its name
//! catalog (D273). One process-shared robust mutex guards it.
//!
//! - **Locking.** [`Family::lock`] takes the arena lock; a dead owner's
//!   `EOWNERDEAD` makes the lock consistent and runs a sweep first. The arena
//!   lock comes before an engine lock, never after (D272).
//! - **Wakeup.** A change to an object pokes every waiter slot registered on
//!   it: the slot's word is incremented and woken with a shared futex. The
//!   waiter takes what it needs itself, under the lock ([`crate::sync`]).
//! - **Liveness.** Each member holds an OFD write lock on its liveness byte
//!   through a private description of the arena; a parent holds a reserved
//!   child's reservation byte until the child is up. A member with neither
//!   byte locked is dead, and [`Family::sweep`] reaps it: its mutexes are
//!   abandoned, its references dropped, its waiter slots freed.
//! - **References.** Each object slot has one reference bit per member; a
//!   slot is freed (and its generation advanced) when none is left.
//!
//! The arena holds no descriptor number but one kind: each member's console
//! record and terminal descriptors, which `AttachConsole` opens again
//! through `/proc` (D655 item 3).

use std::collections::HashSet;
use std::io;
use std::mem::{offset_of, size_of};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use nt_types::NtStatus;
use sys::shm::SharedMap;

use crate::sync::{MutexState, SyncError};

/// `MWFAMLYA`: the arena with the window table (D538), the members' image
/// paths (D543), inbox lists (D548), inbox doorbells (D600), the members'
/// console descriptors (D655), the tables' marks (D1067) and the members'
/// debuggers (D1326).
const MAGIC: u64 = u64::from_le_bytes(*b"MWFAMLYA");
/// The arena layout version (D272; 2 since D276/D277, 3 since D538, 4 since
/// D543, 5 since D548, 6 since D600, 7 since D655, 8 since D1067, 9 since a
/// member names its creator by id, 10 since D1326).
pub const VERSION: u32 = 10;
/// Windows in the prefix at once (D538): the window table's entries.
pub const WINDOW_CAP: usize = 16384;
/// The window slot never allocated: slot 15 with generation 1 is
/// `0x0001_0010`, the desktop window's HWND (Windows' value, D538).
pub const DESKTOP_SLOT: usize = 15;
/// The highest window generation: HWNDs never have bit 31 set, so a
/// sign-extended copy is the same window (D538).
pub const WINDOW_GEN_MAX: u32 = 0x7FFF;

/// Live members at once (D276).
pub const MEMBER_CAP: usize = 1024;
pub const OBJECT_CAP: usize = 4096;
pub const WAITER_CAP: usize = 1024;
pub const NAME_CAP: usize = 4096;
/// Completion packets queued on all family ports at once (D277).
pub const PACKET_CAP: usize = 65536;
/// Thread-to-port association entries, one per (member, port) (D277).
pub const ASSOC_CAP: usize = 4096;
/// 64-bit words of a bitmap with one bit per member or per waiter slot.
const BITMAP_WORDS: usize = 16;
const _: () = assert!(MEMBER_CAP == 64 * BITMAP_WORDS && WAITER_CAP == 64 * BITMAP_WORDS);
/// Most UTF-16 units of a catalog name, its directory included (D273: 255
/// units of the name after a directory of at most 29).
pub const NAME_UNITS: usize = 300;

nt_types::abi_struct! {
    #[layout(size = 4096, no_padding)]
    /// The arena's head, page 0 (D272, D703): its identity and
    /// capacities, the id allocator, the sweep's state, the lock and its
    /// holder, and the pools' free lists. Its fields are words of the
    /// mapping, reached by `offset_of!` (the `H_*` constants) through
    /// `SharedMap`'s atomic accessors, never as a Rust value or reference.
    #[repr(C)]
    struct Header {
        magic: u64 = 0,
        version: u32 = 8,
        members: u32 = 12,
        objects: u32 = 16,
        waiters: u32 = 20,
        names: u32 = 24,
        windows: u32 = 28,
        next_id: u64 = 32,
        last_sweep: u64 = 40,
        sweeps: u64 = 48,
        _r0: [u8; 8] = 56,
        lock: [u8; 48] = 64,
        free_packet: u32 = 112,
        seq: u32 = 116,
        timer_gen: u64 = 120,
        holder_pid: u32 = 128,
        holder_tid: u32 = 132,
        texts: u32 = 136,
        posts: u32 = 140,
        post_seq: u64 = 144,
        images: u32 = 152,
        free_post: u32 = 156,
        members_mark: u32 = 160,
        objects_mark: u32 = 164,
        waiters_mark: u32 = 168,
        assocs_mark: u32 = 172,
        names_mark: u32 = 176,
        windows_mark: u32 = 180,
        posts_mark: u32 = 184,
        _r1: [u8; 3908] = 188,
    }
}

nt_types::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// A member's entry (D272).
    #[repr(C)]
    struct Member {
        state: u32 = 0,
        generation: u32 = 4,
        pid: u32 = 8,
        host_pid: u32 = 12,
        /// The Windows process id of its creator, 0 for a root member. An id,
        /// not the creator's slot: ids are never used again, so it names the
        /// same process after that one has ended and its slot has another.
        parent: u32 = 16,
        exit_code: u32 = 20,
        exit_set: u32 = 24,
        console_record: u32 = 28,
        console_tty: u32 = 32,
        /// A 32-bit member's PEB32, or [`WOW64_STARTING`] (D1152); 0 for a
        /// 64-bit one.
        wow64_peb: u32 = 36,
    }
}

nt_types::abi_struct! {
    #[layout(size = 512, no_padding)]
    /// An object's slot (D272, D277, D532). `a` to `d` are the kind's state
    /// words; `x0` and `x1` are a timer's set generation and due time, a
    /// port's packet list (head, tail) and queued count, or a section's
    /// file id and size.
    #[repr(C)]
    struct Object {
        generation: u32 = 0,
        kind: u32 = 4,
        a: u32 = 8,
        b: u32 = 12,
        c: u32 = 16,
        d: u32 = 20,
        name: u32 = 24,
        flags: u32 = 28,
        x0: u64 = 32,
        x1: u64 = 40,
        period: u32 = 48,
        driver: u32 = 52,
        apc_tid: u32 = 56,
        _r0: u32 = 60,
        refs: [u64; BITMAP_WORDS] = 64,
        waiters: [u64; BITMAP_WORDS] = 192,
        handles: [u64; BITMAP_WORDS] = 320,
        _r1: [u8; 64] = 448,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A waiter slot (D272, D600).
    #[repr(C)]
    struct Waiter {
        state: u32 = 0,
        member: u32 = 4,
        word: u32 = 8,
        tid: u32 = 12,
        port: u32 = 16,
        seq: u32 = 20,
        _r0: [u8; 8] = 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A thread-to-port association (D277).
    #[repr(C)]
    struct Assoc {
        state: u32 = 0,
        port: u32 = 4,
        member: u32 = 8,
        count: u32 = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A queued completion packet (D277).
    #[repr(C)]
    struct Packet {
        key: u64 = 0,
        context: u64 = 8,
        info: u64 = 16,
        status: u32 = 24,
        next: u32 = 28,
    }
}

nt_types::abi_struct! {
    #[layout(size = 632, no_padding)]
    /// A catalog name (D273).
    #[repr(C)]
    struct NameEntry {
        state: u32 = 0,
        object: u32 = 4,
        generation: u32 = 8,
        hash: u32 = 12,
        len: u32 = 16,
        _r0: [u8; 12] = 20,
        units: [u16; NAME_UNITS] = 32,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A window's entry (D538): one per window of the prefix.
    #[repr(C)]
    struct WindowEntry {
        state: u32 = 0,
        generation: u32 = 4,
        member: u32 = 8,
        pid: u32 = 12,
        tid: u32 = 16,
        parent: u32 = 20,
        style: u32 = 24,
        text: u32 = 28,
    }
}

nt_types::abi_struct! {
    #[layout(size = 1056, no_padding)]
    /// A top-level window's class name and title, as other processes see
    /// them (D538).
    #[repr(C)]
    struct TextEntry {
        state: u32 = 0,
        class_len: u32 = 4,
        title_len: u32 = 8,
        _r0: [u8; 20] = 12,
        class: [u16; TEXT_UNITS] = 32,
        title: [u16; TEXT_UNITS] = 544,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// A member's inbox (D539) and its doorbell (D600).
    #[repr(C)]
    struct Inbox {
        state: u32 = 0,
        _r0: [u8; 8] = 4,
        head: u32 = 12,
        tail: u32 = 16,
        bell: u32 = 20,
    }
}

nt_types::abi_struct! {
    #[layout(size = 88, no_padding)]
    /// A message posted or sent to another member's window, or a reply
    /// (D539, D540).
    #[repr(C)]
    struct PostRecord {
        state: u32 = 0,
        member: u32 = 4,
        tid: u32 = 8,
        hwnd: u32 = 12,
        msg: u32 = 16,
        kind: u32 = 20,
        seq: u64 = 24,
        wparam: u64 = 32,
        lparam: u64 = 40,
        key: u64 = 48,
        from: u32 = 56,
        from_tid: u32 = 60,
        data: u32 = 64,
        data_len: u32 = 68,
        result: u64 = 72,
        next: u32 = 80,
        _r0: u32 = 84,
    }
}

nt_types::abi_struct! {
    #[layout(size = 2056, no_padding)]
    /// A member's image path (D543), written by its creator (D1220) and by the
    /// member itself as it starts, for `QueryFullProcessImageNameW` from other
    /// processes.
    #[repr(C)]
    struct ImageEntry {
        len: u32 = 0,
        long: u32 = 4,
        units: [u16; IMAGE_UNITS + 1] = 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// A member's debugger and the doorbell of its owner thread (D1326,
    /// `family/debug.rs`).
    #[repr(C)]
    struct DebugEntry {
        bell: u32 = 0,
        state: u32 = 4,
        pid: u32 = 8,
        host_pid: u32 = 12,
        nonce: u64 = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 18_849_792, no_padding)]
    /// The whole arena (D272, D703), as every member of every family of the
    /// prefix maps it from `run/objects`. Never a Rust value or reference:
    /// its offsets address `SharedMap`'s atomic words. A different offset or
    /// capacity needs a new [`VERSION`] (D688 rule 11).
    #[repr(C)]
    struct Arena {
        header: Header = 0,
        members: [Member; MEMBER_CAP] = 0x1000,
        objects: [Object; OBJECT_CAP] = 0xB000,
        waiters: [Waiter; WAITER_CAP] = 0x20_B000,
        assocs: [Assoc; ASSOC_CAP] = 0x21_3000,
        packets: [Packet; PACKET_CAP] = 0x22_3000,
        names: [NameEntry; NAME_CAP] = 0x42_3000,
        windows: [WindowEntry; WINDOW_CAP] = 0x69_B000,
        texts: [TextEntry; TEXT_CAP] = 0x71_B000,
        inboxes: [Inbox; MEMBER_CAP] = 0xB3_B000,
        posts: [PostRecord; POST_CAP] = 0xB4_1000,
        data_map: [u32; DATA_SLOTS] = 0xBF_1000,
        _r0: [u8; 3840] = 0xBF_1100,
        data: [[u8; DATA_SLOT_SIZE]; DATA_SLOTS] = 0xBF_2000,
        images: [ImageEntry; MEMBER_CAP] = 0xFF_2000,
        debug: [DebugEntry; MEMBER_CAP] = 0x11F_4000,
    }
}

// Header (page 0).
const H_MAGIC: usize = offset_of!(Header, magic);
const H_VERSION: usize = offset_of!(Header, version);
const H_MEMBERS: usize = offset_of!(Header, members);
const H_OBJECTS: usize = offset_of!(Header, objects);
const H_WAITERS: usize = offset_of!(Header, waiters);
const H_NAMES: usize = offset_of!(Header, names);
/// The window table's capacity (D538).
const H_WINDOWS: usize = offset_of!(Header, windows);
/// The window text table's capacity (D538), after the timer generation.
const H_TEXTS: usize = offset_of!(Header, texts);
/// The posted-record ring's capacity (D539) and its next sequence number.
const H_POSTS: usize = offset_of!(Header, posts);
const H_POST_SEQ: usize = offset_of!(Header, post_seq);
/// The image path array's units per member (D543).
const H_IMAGES: usize = offset_of!(Header, images);
/// Free posted records (D548): the first one's index + 1 (0: none).
const H_FREE_POST: usize = offset_of!(Header, free_post);
const H_NEXT_ID: usize = offset_of!(Header, next_id);
const H_LAST_SWEEP: usize = offset_of!(Header, last_sweep);
const H_SWEEPS: usize = offset_of!(Header, sweeps);
const H_LOCK: usize = offset_of!(Header, lock);
/// Free packets: the first one's index + 1 (0: none).
const H_FREE_PACKET: usize = offset_of!(Header, free_packet);
/// The next remover registration sequence number.
const H_SEQ: usize = offset_of!(Header, seq);
/// The next family timer generation, above every local one (D277).
const H_TIMER_GEN: usize = offset_of!(Header, timer_gen);
/// The host pid and thread id of the lock's holder, 0 when free (D537): for
/// the diagnostic of a waiter that waits too long.
const H_HOLDER_PID: usize = offset_of!(Header, holder_pid);
const H_HOLDER_TID: usize = offset_of!(Header, holder_tid);
// sys's robust mutex fits its field (D688 rule 11).
const _: () = assert!(H_LOCK + sys::shm::MUTEX_SIZE <= H_FREE_PACKET);
/// How long a lock waits before it reports its holder (D537).
const LOCK_REPORT_AFTER: Duration = Duration::from_secs(5);
const FIRST_TIMER_GEN: u64 = 1 << 40;

// Members.
const MEMBERS: usize = offset_of!(Arena, members);
const MEMBER_SIZE: usize = size_of::<Member>();
const M_STATE: usize = offset_of!(Member, state);
const M_GEN: usize = offset_of!(Member, generation);
const M_PID: usize = offset_of!(Member, pid);
const M_HOST_PID: usize = offset_of!(Member, host_pid);
const M_PARENT: usize = offset_of!(Member, parent);
/// The member's exit code, written by the member itself as it ends (D534).
const M_EXIT_CODE: usize = offset_of!(Member, exit_code);
/// 1 once `M_EXIT_CODE` holds the code (D534); 0 in a slot version-1 code wrote.
const M_EXIT_SET: usize = offset_of!(Member, exit_set);
/// The member's console (D655 item 3): its record's descriptor number + 1
/// (0: no console), and its terminal's + 1 (0: headless). `AttachConsole`
/// opens them again through `/proc/<host pid>/fd/<n>`.
const M_CONSOLE_RECORD: usize = offset_of!(Member, console_record);
const M_CONSOLE_TTY: usize = offset_of!(Member, console_tty);
/// The PEB32 of a 32-bit member that has not built it yet: not 0, and no
/// address (D1152).
pub const WOW64_STARTING: u32 = 1;
const M_WOW64_PEB: usize = offset_of!(Member, wow64_peb);

// Objects.
const OBJECTS: usize = offset_of!(Arena, objects);
const OBJECT_SIZE: usize = size_of::<Object>();
const O_GEN: usize = offset_of!(Object, generation);
const O_KIND: usize = offset_of!(Object, kind);
const O_A: usize = offset_of!(Object, a);
const O_B: usize = offset_of!(Object, b);
const O_C: usize = offset_of!(Object, c);
const O_D: usize = offset_of!(Object, d);
const O_NAME: usize = offset_of!(Object, name);
/// Timer flags (`TF_*`).
const O_FLAGS: usize = offset_of!(Object, flags);
/// Timer: the set generation (u64). Port: the packet list's head and tail
/// (packet index + 1).
const O_X0: usize = offset_of!(Object, x0);
/// Timer: the due time (u64). Port: the queued packet count.
const O_X1: usize = offset_of!(Object, x1);
/// Timer: the period in milliseconds.
const O_PERIOD: usize = offset_of!(Object, period);
/// Timer: the driver member.
const O_DRIVER: usize = offset_of!(Object, driver);
/// Timer: the thread an APC goes to.
const O_APC_TID: usize = offset_of!(Object, apc_tid);
const O_REFS: usize = offset_of!(Object, refs);
const O_WAITERS: usize = offset_of!(Object, waiters);
/// Ports: the members holding a handle.
const O_HANDLES: usize = offset_of!(Object, handles);
const WAITER_WORDS: usize = BITMAP_WORDS;

const TF_TIMER: u32 = 1;
const TF_ARMED: u32 = 2;
const TF_REALTIME: u32 = 4;
const TF_APC: u32 = 8;

// Waiters.
const WAITERS: usize = offset_of!(Arena, waiters);
const WAITER_SIZE: usize = size_of::<Waiter>();
const W_STATE: usize = offset_of!(Waiter, state);
const W_MEMBER: usize = offset_of!(Waiter, member);
const W_WORD: usize = offset_of!(Waiter, word);
const W_TID: usize = offset_of!(Waiter, tid);
/// A remover's port slot + 1 (0: not a remover).
const W_PORT: usize = offset_of!(Waiter, port);
/// A remover's registration sequence (LIFO release: highest first).
const W_SEQ: usize = offset_of!(Waiter, seq);
/// Bit 31 of a waiter's word: the waiter sleeps, or is about to, in the
/// futex, so a poke must wake it (D600). Bits 0 to 30 count the pokes.
const W_SLEEPING: u32 = 1 << 31;

// Thread-to-port associations (D277).
const ASSOCS: usize = offset_of!(Arena, assocs);
const ASSOC_SIZE: usize = size_of::<Assoc>();
const A_STATE: usize = offset_of!(Assoc, state);
const A_PORT: usize = offset_of!(Assoc, port);
const A_MEMBER: usize = offset_of!(Assoc, member);
const A_COUNT: usize = offset_of!(Assoc, count);

// The packet pool (D277).
const PACKETS: usize = offset_of!(Arena, packets);
const PACKET_SIZE: usize = size_of::<Packet>();
const P_KEY: usize = offset_of!(Packet, key);
const P_CONTEXT: usize = offset_of!(Packet, context);
const P_INFO: usize = offset_of!(Packet, info);
const P_STATUS: usize = offset_of!(Packet, status);
const P_NEXT: usize = offset_of!(Packet, next);

// Names.
const NAMES: usize = offset_of!(Arena, names);
const NAME_SIZE: usize = size_of::<NameEntry>();
const N_STATE: usize = offset_of!(NameEntry, state);
const N_OBJECT: usize = offset_of!(NameEntry, object);
const N_GEN: usize = offset_of!(NameEntry, generation);
const N_HASH: usize = offset_of!(NameEntry, hash);
const N_LEN: usize = offset_of!(NameEntry, len);
const N_UNITS: usize = offset_of!(NameEntry, units);

/// The arena's size in bytes.
// The window table (D538): one entry per window of the prefix.
const WINDOWS: usize = offset_of!(Arena, windows);
const WINDOW_SIZE: usize = size_of::<WindowEntry>();
const WN_STATE: usize = offset_of!(WindowEntry, state);
const WN_GEN: usize = offset_of!(WindowEntry, generation);
const WN_MEMBER: usize = offset_of!(WindowEntry, member);
const WN_PID: usize = offset_of!(WindowEntry, pid);
const WN_TID: usize = offset_of!(WindowEntry, tid);
const WN_PARENT: usize = offset_of!(WindowEntry, parent);
const WN_STYLE: usize = offset_of!(WindowEntry, style);
/// The entry's text slot + 1, for a top-level window (0: none).
const WN_TEXT: usize = offset_of!(WindowEntry, text);
/// `WN_STYLE` bits, which [`Family::publish_window_as`] takes but for
/// `WS_PUB_TOP`.
pub const WS_PUB_VISIBLE: u32 = 1;
const WS_PUB_TOP: u32 = 2;
/// A message-only window (D543): published with its text, like a top-level
/// window, but not one.
pub const WS_PUB_MESSAGE: u32 = 4;
/// `IsWindowUnicode` (D1316).
pub const WS_PUB_UNICODE: u32 = 8;

// The text table (D538): the class name and title of top-level windows, as
// other processes see them.
pub const TEXT_CAP: usize = 4096;
/// The most UTF-16 units of a class name or title other processes see.
pub const TEXT_UNITS: usize = 256;
const TEXTS: usize = offset_of!(Arena, texts);
const TEXT_SIZE: usize = size_of::<TextEntry>();
const TX_STATE: usize = offset_of!(TextEntry, state);
const TX_CLASS_LEN: usize = offset_of!(TextEntry, class_len);
const TX_TITLE_LEN: usize = offset_of!(TextEntry, title_len);
const TX_CLASS: usize = offset_of!(TextEntry, class);
const TX_TITLE: usize = offset_of!(TextEntry, title);

// The inboxes (D539): one per member, with its doorbell (D600). Bytes 4 to
// 11 held the family event of layout 5 and are unused.
const INBOXES: usize = offset_of!(Arena, inboxes);
const INBOX_SIZE: usize = size_of::<Inbox>();
const IB_STATE: usize = offset_of!(Inbox, state);
/// The member's waiting records, a FIFO list (D548): the first and last
/// record's index + 1 (0: none).
const IB_HEAD: usize = offset_of!(Inbox, head);
const IB_TAIL: usize = offset_of!(Inbox, tail);
/// The doorbell (D600): rung whenever a record joins the member's list;
/// its inbox thread polls it and sleeps on it. Bit 31 ([`W_SLEEPING`]) says
/// the thread sleeps, so only then does a ring make the system call.
const IB_BELL: usize = offset_of!(Inbox, bell);
// Messages posted to another member's windows (D539).
pub const POST_CAP: usize = 8192;
const POSTS: usize = offset_of!(Arena, posts);
const POST_SIZE: usize = size_of::<PostRecord>();
const PR_STATE: usize = offset_of!(PostRecord, state);
/// The member whose inbox the record is in.
const PR_MEMBER: usize = offset_of!(PostRecord, member);
const PR_TID: usize = offset_of!(PostRecord, tid);
const PR_HWND: usize = offset_of!(PostRecord, hwnd);
const PR_MSG: usize = offset_of!(PostRecord, msg);
const PR_KIND: usize = offset_of!(PostRecord, kind);
const PR_SEQ: usize = offset_of!(PostRecord, seq);
const PR_WPARAM: usize = offset_of!(PostRecord, wparam);
const PR_LPARAM: usize = offset_of!(PostRecord, lparam);
/// A send's reply key, the sender's own id for it (D540).
const PR_KEY: usize = offset_of!(PostRecord, key);
/// The sending member and thread (D540).
const PR_FROM: usize = offset_of!(PostRecord, from);
const PR_FROM_TID: usize = offset_of!(PostRecord, from_tid);
/// A data slot + 1 and the data's length (WM_COPYDATA, D540).
const PR_DATA: usize = offset_of!(PostRecord, data);
const PR_DATA_LEN: usize = offset_of!(PostRecord, data_len);
/// A reply's result (D540).
const PR_RESULT: usize = offset_of!(PostRecord, result);
/// The next record's index + 1 in its inbox list or the free list (D548).
const PR_NEXT: usize = offset_of!(PostRecord, next);
/// Record kinds (D539, D540).
const K_POST: u32 = 0;
const K_SEND: u32 = 1;
const K_NOTIFY: u32 = 2;
const K_REPLY: u32 = 3;
/// A reply whose receiver died before answering (D540).
const K_REPLY_DEAD: u32 = 4;
/// A send record its receiver took and has not answered yet.
const TAKEN: u32 = 3;
/// A taken send record whose sender stopped waiting (a timeout): the
/// receiver withdraws it if its procedure has not started (D540).
const WITHDRAWN: u32 = 4;
// The data pool (D540): WM_COPYDATA data between members, one slot each.
pub const DATA_SLOTS: usize = 64;
pub const DATA_SLOT_SIZE: usize = 64 * 1024;
const DATA_MAP: usize = offset_of!(Arena, data_map);
const DATA: usize = offset_of!(Arena, data);

// The members' image paths (D543): one entry per member slot, written by
// its creator (D1220) and by the member itself as it starts, for
// QueryFullProcessImageNameW from other processes.
/// Most UTF-16 units of a stored path, its NUL not counted.
pub const IMAGE_UNITS: usize = 1023;
const IMAGES: usize = offset_of!(Arena, images);
const IMAGE_SIZE: usize = size_of::<ImageEntry>();
const IM_LEN: usize = offset_of!(ImageEntry, len);
/// 1 when the member's path was longer than [`IMAGE_UNITS`] (not stored).
const IM_LONG: usize = offset_of!(ImageEntry, long);
const IM_UNITS: usize = offset_of!(ImageEntry, units);

pub const SIZE: usize = size_of::<Arena>();

/// A table with a mark in the header (D1067): no entry at or past the mark is
/// in use, so a walk of the table stops there and does not touch the rest.
/// The mark is raised before an entry past it is taken and lowered by the
/// sweep, both under the arena lock.
#[derive(Clone, Copy)]
struct Table {
    mark: usize,
    cap: usize,
    /// The table's place and entry size, and the state word of an entry.
    base: usize,
    entry: usize,
    state: usize,
}

const T_MEMBERS: Table = Table {
    mark: offset_of!(Header, members_mark),
    cap: MEMBER_CAP,
    base: MEMBERS,
    entry: MEMBER_SIZE,
    state: M_STATE,
};
const T_OBJECTS: Table =
    Table { mark: offset_of!(Header, objects_mark), cap: OBJECT_CAP, base: OBJECTS, entry: OBJECT_SIZE, state: O_KIND };
const T_WAITERS: Table = Table {
    mark: offset_of!(Header, waiters_mark),
    cap: WAITER_CAP,
    base: WAITERS,
    entry: WAITER_SIZE,
    state: W_STATE,
};
const T_ASSOCS: Table =
    Table { mark: offset_of!(Header, assocs_mark), cap: ASSOC_CAP, base: ASSOCS, entry: ASSOC_SIZE, state: A_STATE };
const T_NAMES: Table =
    Table { mark: offset_of!(Header, names_mark), cap: NAME_CAP, base: NAMES, entry: NAME_SIZE, state: N_STATE };
const T_WINDOWS: Table = Table {
    mark: offset_of!(Header, windows_mark),
    cap: WINDOW_CAP,
    base: WINDOWS,
    entry: WINDOW_SIZE,
    state: WN_STATE,
};
const T_POSTS: Table =
    Table { mark: offset_of!(Header, posts_mark), cap: POST_CAP, base: POSTS, entry: POST_SIZE, state: PR_STATE };
const TABLES: [Table; 7] = [T_MEMBERS, T_OBJECTS, T_WAITERS, T_ASSOCS, T_NAMES, T_WINDOWS, T_POSTS];

/// What a member's inbox holds (D539, D540).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    Post(Posted),
    /// A send from another member; `reply` names the record to answer
    /// ([`Family::reply`]), `None` for a notify send.
    Send {
        message: Posted,
        data: Option<Vec<u8>>,
        reply: Option<(u32, u64)>,
    },
    /// The sender of the taken send in record `.0` (sequence `.1`) stopped
    /// waiting: withdraw it if its procedure has not started, else answer
    /// as usual (D540).
    Withdrawn(u32, u64),
    /// The answer to this member's send `key`; `dead` when its receiver
    /// died first.
    Reply {
        key: u64,
        result: u64,
        dead: bool,
    },
}

/// A message another member posted to one of this member's windows (D539).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posted {
    pub tid: u32,
    pub hwnd: u64,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
}

/// Another member's window as the window table describes it (D538).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignWindow {
    pub hwnd: u64,
    pub pid: u32,
    pub tid: u32,
    /// The parent HWND, 0 for a top-level window.
    pub parent: u64,
    pub visible: bool,
    pub top_level: bool,
    /// A message-only window (D543): its parent is 0 and it is not
    /// top-level.
    pub message_only: bool,
    pub unicode: bool,
    /// For a top-level or message-only window: at most [`TEXT_UNITS`] units
    /// each.
    pub class: Vec<u16>,
    pub title: Vec<u16>,
}

/// Liveness bytes, far past the end of the file (OFD locks need no data).
const LIVENESS: u64 = 1 << 40;
/// The prefix region's init byte (D537): held while a process initialises or
/// checks it.
const INIT_BYTE: u64 = LIVENESS - 1;
/// The first process id of a fresh region (D40, D537).
const FIRST_ID: u64 = 8;

const FREE: u32 = 0;
const RESERVED: u32 = 1;
const LIVE: u32 = 2;

/// `d` of an unowned mutex.
const NO_MEMBER: u32 = u32::MAX;

/// Windows ids are 32-bit values in a pointer-sized field (`ClientIds`).
const LAST_ID: u64 = u32::MAX as u64 & !3;

/// How often a sweep runs at most, per family.
const SWEEP_INTERVAL_NS: u64 = 100_000_000;

/// The longest a family waiter sleeps before it looks again (and sweeps).
pub const MAX_SLEEP: Duration = Duration::from_millis(250);

/// The kind of a family object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjKind {
    Semaphore = 1,
    Mutex = 2,
    Event = 3,
    /// A completion port (D277).
    Port = 4,
    /// A named pagefile section, backed by a file of the prefix's
    /// `run/sections/` (D532): not a sync object.
    Section = 5,
}

impl ObjKind {
    fn of(v: u32) -> Option<ObjKind> {
        match v {
            1 => Some(ObjKind::Semaphore),
            2 => Some(ObjKind::Mutex),
            3 => Some(ObjKind::Event),
            4 => Some(ObjKind::Port),
            5 => Some(ObjKind::Section),
            _ => None,
        }
    }
}

/// A family timer's arming (D277), beside its event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimerArm {
    pub generation: u64,
    pub armed: bool,
    /// The due time is on the realtime clock (else monotonic).
    pub realtime: bool,
    /// 100 ns units on its clock.
    pub due: u64,
    /// Milliseconds; 0 for one expiry.
    pub period: u32,
    /// The thread an APC goes to, if the set gave a routine.
    pub apc_tid: Option<u32>,
    /// The member whose scheduler fires it; `None` while orphaned.
    pub driver: Option<u32>,
}

/// A family object's state, as an engine object's is (`sync::Kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjState {
    Semaphore {
        count: u32,
        max: u32,
    },
    Mutex {
        owner: u32,
        count: u32,
        dead: bool,
    },
    Event {
        manual: bool,
        signaled: bool,
    },
    /// A completion port: its concurrency value and whether it is closed
    /// (D277). Its packets and active count are separate.
    Port {
        concurrency: u32,
        closed: bool,
    },
}

/// A family object: its slot and generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjId {
    pub slot: u32,
    pub generation: u32,
}

/// The arena of a family, as one member maps it.
#[derive(Debug)]
pub struct Family {
    fd: OwnedFd,
    map: SharedMap,
    /// A private open file description of the arena: the liveness locks.
    live: OwnedFd,
    member: u32,
    /// Children's reservation bytes this member's description holds.
    reserved: Mutex<HashSet<u32>>,
    /// The prefix's `run/sections/` directory (D532): a section's file is
    /// unlinked there when its last reference goes.
    sections_dir: std::sync::OnceLock<OwnedFd>,
    /// Where a lock that waits too long is reported (D537).
    reporter: std::sync::OnceLock<Reporter>,
    /// The creator's Windows process id, read once: it is fixed when the
    /// member's slot is set up, and kept after the creator exits and its
    /// slot is reused. `ProcessBasicInformation` reads it without the
    /// region's lock.
    parent: std::sync::OnceLock<Option<u32>>,
}

/// A diagnostic sink for the region (D537).
pub struct Reporter(pub Box<dyn Fn(&str) + Send + Sync>);

impl std::fmt::Debug for Reporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reporter")
    }
}

/// A family section (D532): its backing file's id (the file name in
/// `run/sections/`, [`section_file_name`]), its exact size and `PAGE_*`
/// protection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionInfo {
    pub file_id: u64,
    pub size: u64,
    pub protection: u32,
}

/// The file name of section file `id` in `run/sections/` (D532).
pub fn section_file_name(id: u64) -> String {
    format!("{id:016x}")
}

/// The arena lock, held.
#[derive(Debug)]
pub struct Guard<'a> {
    f: &'a Family,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.f.map.u32_at(H_HOLDER_TID).store(0, Ordering::Relaxed);
        self.f.map.u32_at(H_HOLDER_PID).store(0, Ordering::Release);
        self.f.map.mutex_unlock(H_LOCK);
    }
}

/// Every header and pool field of a new arena but the magic, which the
/// caller writes last.
fn init_layout(map: &SharedMap, next_id: u64) -> io::Result<()> {
    map.u32_at(H_VERSION).store(VERSION, Ordering::Relaxed);
    map.u32_at(H_MEMBERS).store(MEMBER_CAP as u32, Ordering::Relaxed);
    map.u32_at(H_OBJECTS).store(OBJECT_CAP as u32, Ordering::Relaxed);
    map.u32_at(H_WAITERS).store(WAITER_CAP as u32, Ordering::Relaxed);
    map.u32_at(H_NAMES).store(NAME_CAP as u32, Ordering::Relaxed);
    map.u32_at(H_WINDOWS).store(WINDOW_CAP as u32, Ordering::Relaxed);
    map.u32_at(H_TEXTS).store(TEXT_CAP as u32, Ordering::Relaxed);
    map.u32_at(H_POSTS).store(POST_CAP as u32, Ordering::Relaxed);
    map.u32_at(H_IMAGES).store(IMAGE_UNITS as u32, Ordering::Relaxed);
    map.u64_at(H_NEXT_ID).store(next_id, Ordering::Relaxed);
    map.mutex_init(H_LOCK)?;
    map.u64_at(H_TIMER_GEN).store(FIRST_TIMER_GEN, Ordering::Relaxed);
    // The packet pool's free list: 1 -> 2 -> ... -> PACKET_CAP -> none.
    for i in 0..PACKET_CAP {
        let next = if i + 1 < PACKET_CAP { i as u32 + 2 } else { 0 };
        map.u32_at(PACKETS + i * PACKET_SIZE + P_NEXT).store(next, Ordering::Relaxed);
    }
    map.u32_at(H_FREE_PACKET).store(1, Ordering::Relaxed);
    // The posted records' free list (D548), as the packets'.
    for i in 0..POST_CAP {
        let next = if i + 1 < POST_CAP { i as u32 + 2 } else { 0 };
        map.u32_at(POSTS + i * POST_SIZE + PR_NEXT).store(next, Ordering::Relaxed);
    }
    map.u32_at(H_FREE_POST).store(1, Ordering::Relaxed);
    Ok(())
}

/// Change a waiter's word or a doorbell (D600): its count goes up and its
/// sleeping bit is cleared, and only a sleeper costs the system call.
fn ring(word: &AtomicU32) {
    let bump = |v: u32| Some(v.wrapping_add(1) & !W_SLEEPING);
    let old = word.try_update(Ordering::SeqCst, Ordering::SeqCst, bump).unwrap_or(W_SLEEPING);
    if old & W_SLEEPING != 0 {
        sys::shm::futex_wake(word, u32::MAX);
    }
}

/// Wait for a [`ring`] of `word`, which was `seen` (D600): poll it for up
/// to `spin`, then announce the sleep and sleep for at most `timeout`. False
/// when the sleep timed out.
fn sleep_on(word: &AtomicU32, seen: u32, timeout: Duration, spin: Duration) -> bool {
    if !spin.is_zero() {
        let start = std::time::Instant::now();
        loop {
            for _ in 0..32 {
                if word.load(Ordering::Acquire) != seen {
                    return true;
                }
                std::hint::spin_loop();
            }
            if start.elapsed() >= spin {
                break;
            }
        }
    }
    // From here a ring sees the bit and makes the system call; a ring before
    // it changed the word, and the sleep does not start.
    if word.compare_exchange(seen, seen | W_SLEEPING, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return true;
    }
    sys::shm::futex_wait(word, seen | W_SLEEPING, timeout)
}

/// Is `map` an arena of this layout (magic, version and capacities)?
fn header_ok(map: &SharedMap) -> bool {
    let header = [
        (H_VERSION, VERSION),
        (H_MEMBERS, MEMBER_CAP as u32),
        (H_OBJECTS, OBJECT_CAP as u32),
        (H_WAITERS, WAITER_CAP as u32),
        (H_NAMES, NAME_CAP as u32),
        (H_WINDOWS, WINDOW_CAP as u32),
        (H_TEXTS, TEXT_CAP as u32),
        (H_POSTS, POST_CAP as u32),
        (H_IMAGES, IMAGE_UNITS as u32),
    ];
    map.u64_at(H_MAGIC).load(Ordering::Acquire) == MAGIC
        && header.iter().all(|&(off, v)| map.u32_at(off).load(Ordering::Relaxed) == v)
}

/// Does any process hold a member's liveness byte of the region `file`
/// (D272)? An error answers yes: a region is never cleared on doubt.
fn anyone_alive(file: &std::fs::File) -> Result<bool, NtStatus> {
    let mine = sys::shm::reopen(file.as_fd()).map_err(|_| NtStatus::DEVICE_NOT_READY)?;
    Ok((0..2 * MEMBER_CAP as u64).any(|b| sys::shm::ofd_locked_elsewhere(mine.as_fd(), LIVENESS + b).unwrap_or(true)))
}

fn io_status(e: io::Error) -> NtStatus {
    match e.raw_os_error() {
        Some(12) => NtStatus::NO_MEMORY,
        Some(23 | 24) => NtStatus::TOO_MANY_OPENED_FILES,
        _ => NtStatus::INSUFFICIENT_RESOURCES,
    }
}

/// The upcased hash of a name (FNV-1a over upcased units).
fn name_hash(units: &[u16]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &u in units {
        let u = rtl::case::upcase(u);
        h = (h ^ u as u32).wrapping_mul(0x0100_0193);
    }
    h
}

/// A member of the family, as `NtOpenProcess` found it (D534).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberRef {
    pub index: u32,
    pub generation: u32,
    pub host_pid: i32,
    pub parent_pid: u32,
}

impl Family {
    /// A new arena with this process as member 0. `pid` is its Windows
    /// process id; `next_id` the next id its own allocator would give.
    pub fn create(pid: u32, next_id: u64) -> Result<Family, NtStatus> {
        let (fd, map) = SharedMap::create("minwine-family", SIZE).map_err(io_status)?;
        init_layout(&map, next_id).map_err(io_status)?;
        map.u64_at(H_MAGIC).store(MAGIC, Ordering::Release);
        let live = sys::shm::reopen(fd.as_fd()).map_err(io_status)?;
        let f = Family {
            fd,
            map,
            live,
            member: 0,
            reserved: Mutex::new(HashSet::new()),
            sections_dir: Default::default(),
            reporter: Default::default(),
            parent: std::sync::OnceLock::from(None),
        };
        f.take_liveness(0)?;
        let m = f.member_off(0);
        f.raise(T_MEMBERS, 0);
        f.map.u32_at(m + M_PID).store(pid, Ordering::Relaxed);
        f.map.u32_at(m + M_HOST_PID).store(sys::shm::host_pid(), Ordering::Relaxed);
        f.map.u32_at(m + M_PARENT).store(0, Ordering::Relaxed);
        f.map.u32_at(m + M_STATE).store(LIVE, Ordering::Release);
        Ok(f)
    }

    /// Join the prefix object region (D537): the file `objects` in `run`
    /// (the prefix's `run/`), made or initialised again if nobody uses it.
    /// This process becomes a root member with no parent; the result holds
    /// its process and main-thread ids from the region's allocator.
    /// `sections` is `run/sections/`: emptied when this process initialises
    /// the region, since then no file there is referenced.
    /// `STATUS_DEVICE_NOT_READY` for a region of another layout in use, or a
    /// file that cannot be made.
    pub fn join_prefix(run: BorrowedFd<'_>, sections: Option<OwnedFd>) -> Result<(Family, u32, u32), NtStatus> {
        use sys::fs::flags::{O_CLOEXEC, O_CREAT, O_RDWR};
        let not_ready = |_| NtStatus::DEVICE_NOT_READY;
        let fd = sys::fs::open_at(run, b"objects", O_RDWR | O_CREAT | O_CLOEXEC, 0o600).map_err(not_ready)?;
        let file = std::fs::File::from(fd);
        // One process initialises or checks at a time (the catalog's way,
        // D294): an OFD lock on the init byte of a private description.
        let guard = sys::shm::reopen(file.as_fd()).map_err(not_ready)?;
        let start = std::time::Instant::now();
        while !sys::shm::ofd_lock(guard.as_fd(), INIT_BYTE, true).map_err(not_ready)? {
            if start.elapsed() > Duration::from_secs(10) {
                return Err(NtStatus::DEVICE_NOT_READY);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let len = file.metadata().map_err(not_ready)?.len();
        let current = (len == SIZE as u64).then(|| SharedMap::map(file.as_fd(), SIZE).ok()).flatten().filter(header_ok);
        let (map, fresh) = match current {
            Some(map) => (map, false),
            None => {
                // Empty, damaged or another layout: initialised again only if
                // no member is alive (D532, D537).
                if len != 0 && anyone_alive(&file)? {
                    return Err(NtStatus::DEVICE_NOT_READY);
                }
                file.set_len(0).and_then(|()| file.set_len(SIZE as u64)).map_err(not_ready)?;
                let map = SharedMap::map(file.as_fd(), SIZE).map_err(not_ready)?;
                init_layout(&map, FIRST_ID).map_err(not_ready)?;
                // The magic last: a reader that sees it sees a whole region.
                map.u64_at(H_MAGIC).store(MAGIC, Ordering::Release);
                (map, true)
            }
        };
        let live = sys::shm::reopen(file.as_fd()).map_err(not_ready)?;
        let mut f = Family {
            fd: file.into(),
            map,
            live,
            member: NO_MEMBER,
            reserved: Mutex::new(HashSet::new()),
            sections_dir: Default::default(),
            reporter: Default::default(),
            parent: std::sync::OnceLock::from(None),
        };
        if let Some(dir) = sections {
            if fresh {
                for name in sys::fs::list_dir(dir.as_fd()).unwrap_or_default() {
                    let _ = sys::fs::unlink_in(dir.as_fd(), &name, false);
                }
            }
            f.set_sections_dir(dir);
        }
        let (i, pid, tid) = {
            let g = f.lock();
            f.reap_dead(&g);
            let i = (0..MEMBER_CAP as u32)
                .find(|&i| f.get(f.member_off(i) + M_STATE) == FREE)
                .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
            if !sys::shm::ofd_lock(f.live.as_fd(), LIVENESS + 2 * i as u64 + 1, true).map_err(io_status)? {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            let next = f.w64(H_NEXT_ID).load(Ordering::Relaxed);
            if next + 4 > LAST_ID {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            f.w64(H_NEXT_ID).store(next + 8, Ordering::Relaxed);
            let m = f.member_off(i);
            f.raise(T_MEMBERS, i as usize);
            f.put(m + M_PID, next as u32);
            f.put(m + M_HOST_PID, sys::shm::host_pid());
            f.put(m + M_PARENT, 0);
            f.put(m + M_EXIT_CODE, 0);
            f.put(m + M_EXIT_SET, 0);
            f.put(m + M_CONSOLE_RECORD, 0);
            f.put(m + M_CONSOLE_TTY, 0);
            // The slot's last member may have been a 32-bit process.
            f.put(m + M_WOW64_PEB, 0);
            f.clear_image(i);
            f.clear_debugger(i);
            f.w32(m + M_STATE).store(LIVE, Ordering::Release);
            drop(g);
            (i, next as u32, next as u32 + 4)
        };
        f.member = i;
        let _ = sys::shm::ofd_lock(guard.as_fd(), INIT_BYTE, false);
        Ok((f, pid, tid))
    }

    /// Map an arena a parent sent, as the member it reserved (`member`).
    /// Refuses anything that is not a version-1 arena with that member
    /// reserved.
    pub fn attach(fd: OwnedFd, member: u32) -> Result<Family, NtStatus> {
        let bad = NtStatus::INVALID_PARAMETER;
        if member as usize >= MEMBER_CAP {
            return Err(bad);
        }
        let map = SharedMap::map(fd.as_fd(), SIZE).map_err(|_| bad)?;
        let header = [
            (H_VERSION, VERSION),
            (H_MEMBERS, MEMBER_CAP as u32),
            (H_OBJECTS, OBJECT_CAP as u32),
            (H_WAITERS, WAITER_CAP as u32),
            (H_NAMES, NAME_CAP as u32),
            (H_WINDOWS, WINDOW_CAP as u32),
            (H_TEXTS, TEXT_CAP as u32),
            (H_POSTS, POST_CAP as u32),
            (H_IMAGES, IMAGE_UNITS as u32),
        ];
        if map.u64_at(H_MAGIC).load(Ordering::Acquire) != MAGIC
            || header.iter().any(|&(off, v)| map.u32_at(off).load(Ordering::Relaxed) != v)
        {
            return Err(bad);
        }
        let live = sys::shm::reopen(fd.as_fd()).map_err(io_status)?;
        let f = Family {
            fd,
            map,
            live,
            member,
            reserved: Mutex::new(HashSet::new()),
            sections_dir: Default::default(),
            reporter: Default::default(),
            parent: Default::default(),
        };
        f.take_liveness(member)?;
        let g = f.lock();
        let m = f.member_off(member);
        if f.map.u32_at(m + M_STATE).load(Ordering::Relaxed) != RESERVED {
            drop(g);
            return Err(bad);
        }
        // A job that ended its creator meanwhile ended it too (`end_tree`).
        if f.get(m + M_EXIT_SET) != 0 {
            drop(g);
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        let _ = f.parent.set(f.parent_pid_locked(&g));
        f.map.u32_at(m + M_HOST_PID).store(sys::shm::host_pid(), Ordering::Relaxed);
        f.map.u32_at(m + M_STATE).store(LIVE, Ordering::Release);
        drop(g);
        Ok(f)
    }

    fn take_liveness(&self, member: u32) -> Result<(), NtStatus> {
        match sys::shm::ofd_lock(self.live.as_fd(), LIVENESS + 2 * member as u64 + 1, true) {
            Ok(true) => Ok(()),
            Ok(false) => Err(NtStatus::INVALID_PARAMETER),
            Err(e) => Err(io_status(e)),
        }
    }

    /// The arena descriptor, to send to a child (D271 tag 8).
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    /// This process's member index.
    pub fn member(&self) -> u32 {
        self.member
    }

    fn member_off(&self, i: u32) -> usize {
        MEMBERS + i as usize * MEMBER_SIZE
    }

    fn obj_off(&self, slot: u32) -> usize {
        OBJECTS + slot as usize * OBJECT_SIZE
    }

    fn waiter_off(&self, w: u32) -> usize {
        WAITERS + w as usize * WAITER_SIZE
    }

    fn name_off(&self, n: u32) -> usize {
        NAMES + n as usize * NAME_SIZE
    }

    fn w32(&self, off: usize) -> &AtomicU32 {
        self.map.u32_at(off)
    }

    fn w64(&self, off: usize) -> &AtomicU64 {
        self.map.u64_at(off)
    }

    fn get(&self, off: usize) -> u32 {
        self.w32(off).load(Ordering::Relaxed)
    }

    fn put(&self, off: usize, v: u32) {
        self.w32(off).store(v, Ordering::Relaxed)
    }

    /// How many entries of `t` a walk looks at (D1067): the mark, never past
    /// the table whatever a damaged region says (D537).
    fn used(&self, t: Table) -> usize {
        (self.w32(t.mark).load(Ordering::SeqCst) as usize).min(t.cap)
    }

    /// Entry `i` of `t` is about to be taken (D1067), under the arena lock.
    /// `SeqCst`, because [`release_removers`](Self::release_removers) reads
    /// the waiters' mark without the lock: a call that misses the raise
    /// comes before the remover's own look at the port.
    fn raise(&self, t: Table, i: usize) {
        if self.get(t.mark) as usize <= i {
            self.w32(t.mark).store(i as u32 + 1, Ordering::SeqCst);
        }
    }

    /// Lower every mark past the free entries at its table's end (D1067).
    fn lower_marks(&self, _g: &Guard<'_>) {
        for t in TABLES {
            let was = self.used(t);
            let mut n = was;
            while n > 0 && self.get(t.base + (n - 1) * t.entry + t.state) == FREE {
                n -= 1;
            }
            if n != was {
                self.w32(t.mark).store(n as u32, Ordering::SeqCst);
            }
        }
    }

    /// Take the arena lock. If its last owner died holding it, the lock is
    /// made consistent and every dead member is reaped before this returns.
    pub fn lock(&self) -> Guard<'_> {
        let mut reported = false;
        let died = loop {
            match self.map.mutex_lock_for(H_LOCK, LOCK_REPORT_AFTER).expect("the family lock is initialised") {
                Some(died) => break died,
                // Held too long: say by whom, once, and keep waiting (D537).
                None if !reported => {
                    reported = true;
                    let pid = self.map.u32_at(H_HOLDER_PID).load(Ordering::Acquire);
                    let tid = self.map.u32_at(H_HOLDER_TID).load(Ordering::Relaxed);
                    self.report(&format!(
                        "the prefix object region's lock has been held for {} s by host process {pid} thread {tid}; \
                         waiting (a stopped or debugged minwine process holds it)",
                        LOCK_REPORT_AFTER.as_secs()
                    ));
                }
                None => {}
            }
        };
        // For the diagnostic above; asked once, not at every lock (D600).
        self.map.u32_at(H_HOLDER_TID).store(sys::thread::gettid_cached(), Ordering::Relaxed);
        self.map.u32_at(H_HOLDER_PID).store(sys::shm::host_pid_cached(), Ordering::Release);
        let g = Guard { f: self };
        if died {
            self.map.mutex_consistent(H_LOCK).expect("the family lock is held");
            self.reap_dead(&g);
        }
        g
    }

    // ----- members and ids -----

    /// Reserve a member slot for a child about to be created, with its
    /// Windows process id. This member's description holds the child's
    /// reservation byte until [`release_reservation`](Self::release_reservation)
    /// or [`abort_member`](Self::abort_member). A member that
    /// [`end_tree`](Self::end_tree) marked creates no more:
    /// `STATUS_PROCESS_IS_TERMINATING`.
    pub fn reserve_member(&self, pid: u32) -> Result<u32, NtStatus> {
        let g = self.lock();
        let own = self.member_off(self.member);
        if self.get(own + M_EXIT_SET) != 0 {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        let i = (0..MEMBER_CAP as u32)
            .find(|&i| self.get(self.member_off(i) + M_STATE) == FREE)
            .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        match sys::shm::ofd_lock(self.live.as_fd(), LIVENESS + 2 * i as u64, true) {
            Ok(true) => {}
            Ok(false) => return Err(NtStatus::INSUFFICIENT_RESOURCES),
            Err(e) => return Err(io_status(e)),
        }
        self.reserved.lock().unwrap_or_else(|p| p.into_inner()).insert(i);
        let m = self.member_off(i);
        self.raise(T_MEMBERS, i as usize);
        self.put(m + M_PID, pid);
        self.put(m + M_HOST_PID, 0);
        self.put(m + M_PARENT, self.get(own + M_PID));
        self.put(m + M_EXIT_CODE, 0);
        self.put(m + M_EXIT_SET, 0);
        self.put(m + M_CONSOLE_RECORD, 0);
        self.put(m + M_CONSOLE_TTY, 0);
        self.put(m + M_WOW64_PEB, 0);
        self.clear_image(i);
        self.clear_debugger(i);
        self.w32(m + M_STATE).store(RESERVED, Ordering::Release);
        drop(g);
        Ok(i)
    }

    /// Name member `parent` as the creator of the reserved member `i`
    /// (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`, D1110): what the child, its
    /// console attach and the process list report from then on.
    pub fn set_parent(&self, i: u32, parent: &MemberRef) -> Result<(), NtStatus> {
        let _g = self.lock();
        let p = self.member_off(parent.index);
        if self.get(self.member_off(i) + M_STATE) != RESERVED
            || self.get(p + M_GEN) != parent.generation
            || self.get(p + M_EXIT_SET) != 0
        {
            return Err(NtStatus::PROCESS_IS_TERMINATING);
        }
        self.put(self.member_off(i) + M_PARENT, self.get(p + M_PID));
        Ok(())
    }

    /// The members, reserved ones included, whose creator has the Windows
    /// process id `pid`: their slots.
    fn children_slots(&self, _g: &Guard<'_>, pid: u32) -> impl Iterator<Item = u32> {
        (0..self.used(T_MEMBERS) as u32).filter(move |&i| {
            let m = self.member_off(i);
            pid != 0 && self.get(m + M_STATE) != FREE && self.get(m + M_PARENT) == pid
        })
    }

    /// The member in slot `i`.
    fn member_ref(&self, _g: &Guard<'_>, i: u32) -> MemberRef {
        let m = self.member_off(i);
        MemberRef {
            index: i,
            generation: self.get(m + M_GEN),
            host_pid: self.get(m + M_HOST_PID) as i32,
            parent_pid: self.get(m + M_PARENT),
        }
    }

    /// The live members the process `pid` created (D1113).
    pub fn children_of(&self, pid: u32) -> Vec<MemberRef> {
        let g = self.lock();
        self.children_slots(&g, pid)
            .filter(|&i| self.get(self.member_off(i) + M_STATE) == LIVE)
            .map(|i| self.member_ref(&g, i))
            .collect()
    }

    /// The processes `roots` (Windows process ids) and all that descend from
    /// them are being ended with `code` (D1113): mark them so, and return the
    /// live ones to kill, the roots left out. `spared` and what those created
    /// are not touched, nor is this process.
    ///
    /// Under one hold of the lock, before anything is killed. A creator needs
    /// the lock to reserve its child's slot, and once marked it is refused, so
    /// no child appears after it was looked for; and a creator that is dead
    /// has its slot freed by whichever member sweeps first. A child still on
    /// its way (its slot reserved) is marked too: [`attach`](Self::attach)
    /// refuses it.
    pub fn end_tree(&self, roots: &[u32], spared: &[MemberRef], code: u32) -> Vec<MemberRef> {
        let g = self.lock();
        let mark = |i: u32| {
            let m = self.member_off(i);
            if self.get(m + M_EXIT_SET) == 0 {
                self.put(m + M_EXIT_CODE, code);
                self.w32(m + M_EXIT_SET).store(1, Ordering::Release);
            }
        };
        let of_pid = |pid: &u32| {
            (0..self.used(T_MEMBERS) as u32).find(|&i| {
                let m = self.member_off(i);
                i != self.member && self.get(m + M_STATE) != FREE && self.get(m + M_PID) == *pid
            })
        };
        // Every member met, the roots first; each one's children are looked
        // for once.
        let mut met: Vec<u32> = roots.iter().filter_map(of_pid).collect();
        let of_roots = met.len();
        let mut at = 0;
        while let Some(&i) = met.get(at) {
            mark(i);
            for c in self.children_slots(&g, self.get(self.member_off(i) + M_PID)) {
                let kept = spared.iter().any(|s| (s.index, s.generation) == (c, self.get(self.member_off(c) + M_GEN)));
                if c != self.member && !kept && !met.contains(&c) {
                    met.push(c);
                }
            }
            at += 1;
        }
        met[of_roots..]
            .iter()
            .filter(|&&i| self.get(self.member_off(i) + M_STATE) == LIVE)
            .map(|&i| self.member_ref(&g, i))
            .collect()
    }

    /// End member `r`, which [`end_tree`](Self::end_tree) marked with its
    /// exit code: only while it still holds its slot, and never this process.
    pub fn kill_member(&self, r: &MemberRef) {
        let Ok(pidfd) = sys::process::pidfd_open(r.host_pid) else { return };
        if r.host_pid == std::process::id() as i32 || r.index == self.member || !self.member_still_live(r) {
            return;
        }
        let _ = sys::process::pidfd_kill(pidfd.as_fd());
    }

    fn drop_reservation_lock(&self, i: u32) {
        let _ = sys::shm::ofd_lock(self.live.as_fd(), LIVENESS + 2 * i as u64, false);
        self.reserved.lock().unwrap_or_else(|p| p.into_inner()).remove(&i);
    }

    /// The child of member `i` is up (its ack arrived): its own liveness lock
    /// keeps it alive from now on.
    pub fn release_reservation(&self, i: u32) {
        self.drop_reservation_lock(i);
    }

    /// Roll back a reservation whose child never came up (D271): every
    /// reference reserved for it is dropped and the slot is freed.
    pub fn abort_member(&self, i: u32) {
        let g = self.lock();
        if self.get(self.member_off(i) + M_STATE) == RESERVED {
            self.reap(&g, i);
        }
        drop(g);
        self.drop_reservation_lock(i);
    }

    /// The member state of `i` (`None` if free): its Windows process id and
    /// whether it is up.
    pub fn member_info(&self, i: u32) -> Option<(u32, bool)> {
        if i as usize >= MEMBER_CAP {
            return None;
        }
        let m = self.member_off(i);
        match self.w32(m + M_STATE).load(Ordering::Acquire) {
            FREE => None,
            s => Some((self.get(m + M_PID), s == LIVE)),
        }
    }

    fn image_off(&self, i: u32) -> usize {
        IMAGES + i as usize * IMAGE_SIZE
    }

    fn clear_image(&self, i: u32) {
        let o = self.image_off(i);
        self.put(o + IM_LEN, 0);
        self.put(o + IM_LONG, 0);
    }

    /// Record this member's image path (D543), as the guest sees it, for
    /// other members' `QueryFullProcessImageNameW`. A path longer than
    /// [`IMAGE_UNITS`] is not stored, only marked as too long.
    pub fn set_image_path(&self, units: &[u16]) {
        self.set_member_image_path(self.member, units);
    }

    /// Record the image path of the reserved member `i` for the child that
    /// will be it (D1220): its creator, and anyone else, may ask as soon as
    /// the process exists, before it has recorded its own.
    pub fn set_member_image_path(&self, i: u32, units: &[u16]) {
        if i as usize >= MEMBER_CAP {
            return;
        }
        let _g = self.lock();
        let o = self.image_off(i);
        if units.len() > IMAGE_UNITS {
            self.put(o + IM_LEN, 0);
            self.put(o + IM_LONG, 1);
            return;
        }
        for (k, pair) in units.chunks(2).enumerate() {
            let w = u32::from(pair[0]) | u32::from(*pair.get(1).unwrap_or(&0)) << 16;
            self.put(o + IM_UNITS + 4 * k, w);
        }
        self.put(o + IM_LONG, 0);
        self.put(o + IM_LEN, units.len() as u32);
    }

    /// The image path the member with Windows process id `pid` recorded
    /// (D543): `Ok(None)` when it recorded none yet, `Err(NAME_TOO_LONG)`
    /// for one too long to store, and `Err(INVALID_PARAMETER)` for no such
    /// member.
    pub fn image_path_of_pid(&self, pid: u32) -> Result<Option<Vec<u16>>, NtStatus> {
        let _g = self.lock();
        let i = (0..self.used(T_MEMBERS) as u32)
            .find(|&i| self.get(self.member_off(i) + M_STATE) != FREE && self.get(self.member_off(i) + M_PID) == pid)
            .ok_or(NtStatus::INVALID_PARAMETER)?;
        let o = self.image_off(i);
        if self.get(o + IM_LONG) != 0 {
            return Err(NtStatus::NAME_TOO_LONG);
        }
        let n = (self.get(o + IM_LEN) as usize).min(IMAGE_UNITS);
        if n == 0 {
            return Ok(None);
        }
        Ok(Some(
            (0..n)
                .map(|k| {
                    let w = self.get(o + IM_UNITS + 4 * (k / 2));
                    if k % 2 == 0 { w as u16 } else { (w >> 16) as u16 }
                })
                .collect(),
        ))
    }

    /// The reserved member `i` will be a 32-bit process (D1152): its creator
    /// may ask before it has built its PEB32.
    pub fn mark_wow64(&self, i: u32) {
        if (i as usize) < MEMBER_CAP {
            self.put(self.member_off(i) + M_WOW64_PEB, WOW64_STARTING);
        }
    }

    /// Record this member's PEB32 (D1152): it is a 32-bit process.
    pub fn set_wow64_peb(&self, peb32: u32) {
        if (self.member as usize) < MEMBER_CAP {
            self.put(self.member_off(self.member) + M_WOW64_PEB, peb32);
        }
    }

    /// The PEB32 of the member with Windows process id `pid`: 0 for a 64-bit
    /// one and for one no longer in the table, [`WOW64_STARTING`] for one
    /// that has not built it yet.
    pub fn wow64_peb_of_pid(&self, pid: u32) -> u32 {
        self.member_of_pid(pid).map_or(0, |i| self.get(self.member_off(i) + M_WOW64_PEB))
    }

    /// The member with Windows process id `pid`, if one is in the table.
    pub fn member_of_pid(&self, pid: u32) -> Option<u32> {
        let _g = self.lock();
        (0..self.used(T_MEMBERS) as u32)
            .find(|&i| self.get(self.member_off(i) + M_STATE) != FREE && self.get(self.member_off(i) + M_PID) == pid)
    }

    /// A live member other than this one, by Windows process id, for
    /// `NtOpenProcess` (D534): its index, slot generation, host pid and
    /// parent's Windows process id (0 for the root).
    pub fn live_member_of_pid(&self, pid: u32) -> Option<MemberRef> {
        let g = self.lock();
        let i = (0..self.used(T_MEMBERS) as u32).find(|&i| {
            let m = self.member_off(i);
            i != self.member && self.get(m + M_STATE) == LIVE && self.get(m + M_PID) == pid
        })?;
        Some(self.member_ref(&g, i))
    }

    /// Is the member `r` names still in its slot and alive (holding its
    /// liveness lock)? Checked after the opener made its pidfd (D534).
    pub fn member_still_live(&self, r: &MemberRef) -> bool {
        let _g = self.lock();
        let m = self.member_off(r.index);
        self.get(m + M_STATE) == LIVE && self.get(m + M_GEN) == r.generation && self.alive(r.index)
    }

    /// Record this member's console descriptors (D655 item 3): the
    /// record's and the terminal's numbers, or `None` once it has no
    /// console.
    pub fn set_console_fds(&self, fds: Option<(u32, Option<u32>)>) {
        if self.member as usize >= MEMBER_CAP {
            return;
        }
        let _g = self.lock();
        let m = self.member_off(self.member);
        let (record, tty) = match fds {
            Some((r, t)) => (r.saturating_add(1), t.map_or(0, |t| t.saturating_add(1))),
            None => (0, 0),
        };
        self.put(m + M_CONSOLE_TTY, tty);
        self.put(m + M_CONSOLE_RECORD, record);
    }

    /// The console of the live member with Windows process id `pid` (D655
    /// item 3): its host pid, record descriptor and terminal descriptor
    /// (`None`: headless). `Ok(None)` for a member without a console;
    /// `Err(STATUS_INVALID_PARAMETER)` for no such member.
    pub fn console_of_pid(&self, pid: u32) -> Result<Option<(u32, u32, Option<u32>)>, NtStatus> {
        let _g = self.lock();
        let i = (0..self.used(T_MEMBERS) as u32)
            .find(|&i| {
                let m = self.member_off(i);
                self.get(m + M_STATE) == LIVE && self.get(m + M_PID) == pid
            })
            .ok_or(NtStatus::INVALID_PARAMETER)?;
        let m = self.member_off(i);
        let (record, tty) = (self.get(m + M_CONSOLE_RECORD), self.get(m + M_CONSOLE_TTY));
        if record == 0 {
            return Ok(None);
        }
        Ok(Some((self.get(m + M_HOST_PID), record - 1, tty.checked_sub(1))))
    }

    /// The Windows process id of this member's creator, if it is a member
    /// (`ATTACH_PARENT_PROCESS`, D655 item 3); `None` for a root member.
    pub fn parent_pid(&self) -> Option<u32> {
        if self.member as usize >= MEMBER_CAP {
            return None;
        }
        *self.parent.get_or_init(|| self.parent_pid_locked(&self.lock()))
    }

    /// [`Family::parent_pid`] read from the region, its lock held.
    fn parent_pid_locked(&self, _g: &Guard<'_>) -> Option<u32> {
        Some(self.get(self.member_off(self.member) + M_PARENT)).filter(|&pid| pid != 0)
    }

    /// The live members, this one included, in slot order (D832, for
    /// `SystemProcessInformation`): each one's Windows process id, its
    /// creator's (0 for a root member) and the image path it recorded
    /// (empty when none, or one too long to store).
    pub fn live_members(&self) -> Vec<(u32, u32, Vec<u16>)> {
        let _g = self.lock();
        let mut out = Vec::new();
        for i in 0..self.used(T_MEMBERS) as u32 {
            let m = self.member_off(i);
            if self.get(m + M_STATE) != LIVE {
                continue;
            }
            let parent_pid = self.get(m + M_PARENT);
            let o = self.image_off(i);
            let n = if self.get(o + IM_LONG) != 0 { 0 } else { (self.get(o + IM_LEN) as usize).min(IMAGE_UNITS) };
            let image = (0..n)
                .map(|k| {
                    let w = self.get(o + IM_UNITS + 4 * (k / 2));
                    if k % 2 == 0 { w as u16 } else { (w >> 16) as u16 }
                })
                .collect();
            out.push((self.get(m + M_PID), parent_pid, image));
        }
        out
    }

    /// This member is ending with `code` (D534): other members holding a
    /// handle to it read the code once its pidfd fires.
    pub fn record_exit_code(&self, code: u32) {
        let _g = self.lock();
        let m = self.member_off(self.member);
        self.put(m + M_EXIT_CODE, code);
        self.w32(m + M_EXIT_SET).store(1, Ordering::Release);
    }

    /// The exit code the member `r` names wrote, if its slot still has the
    /// same generation and it wrote one (D534).
    pub fn member_exit_code(&self, r: &MemberRef) -> Option<u32> {
        let _g = self.lock();
        let m = self.member_off(r.index);
        (self.get(m + M_GEN) == r.generation && self.get(m + M_EXIT_SET) == 1).then(|| self.get(m + M_EXIT_CODE))
    }

    // ----- windows (D538) -----

    /// A window table entry for a new window of thread `tid` of this
    /// member: its slot and generation, from which the HWND is made. A slot
    /// whose generation reached [`WINDOW_GEN_MAX`] is retired.
    /// `STATUS_INSUFFICIENT_RESOURCES` with a full table.
    pub fn alloc_window(&self, tid: u32) -> Result<(u32, u32), NtStatus> {
        let _g = self.lock();
        let slot = (0..WINDOW_CAP)
            .find(|&w| {
                let o = WINDOWS + w * WINDOW_SIZE;
                w != DESKTOP_SLOT && self.get(o + WN_STATE) == FREE && self.get(o + WN_GEN) < WINDOW_GEN_MAX
            })
            .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        let o = WINDOWS + slot * WINDOW_SIZE;
        let generation = self.get(o + WN_GEN).max(1);
        self.raise(T_WINDOWS, slot);
        let pid = self.get(self.member_off(self.member) + M_PID);
        self.put(o + WN_GEN, generation);
        self.put(o + WN_MEMBER, self.member);
        self.put(o + WN_PID, pid);
        self.put(o + WN_TID, tid);
        self.put(o + WN_PARENT, 0);
        self.put(o + WN_STYLE, 0);
        self.put(o + WN_TEXT, 0);
        self.w32(o + WN_STATE).store(LIVE, Ordering::Release);
        Ok((slot as u32, generation))
    }

    /// This member's window at `slot` with `generation` is destroyed.
    pub fn free_window(&self, slot: u32, generation: u32) {
        if slot as usize >= WINDOW_CAP {
            return;
        }
        let _g = self.lock();
        let o = WINDOWS + slot as usize * WINDOW_SIZE;
        if self.get(o + WN_STATE) == LIVE
            && self.get(o + WN_GEN) == generation
            && self.get(o + WN_MEMBER) == self.member
        {
            self.free_window_at(o);
        }
    }

    fn free_window_at(&self, o: usize) {
        self.free_text(o);
        self.put(o + WN_GEN, self.get(o + WN_GEN).saturating_add(1).min(WINDOW_GEN_MAX));
        self.w32(o + WN_STATE).store(FREE, Ordering::Release);
    }

    fn free_text(&self, o: usize) {
        let t = self.get(o + WN_TEXT);
        if t != 0 && t as usize <= TEXT_CAP {
            self.put(TEXTS + (t as usize - 1) * TEXT_SIZE + TX_STATE, FREE);
        }
        self.put(o + WN_TEXT, 0);
    }

    /// Publish this member's window `slot`/`generation` for other processes
    /// (D538): its parent, visibility and, for a top-level window, its class
    /// name and title (cut at [`TEXT_UNITS`]). Without a free text entry a
    /// top-level window is published without text.
    pub fn publish_window(&self, slot: u32, generation: u32, parent: u64, visible: bool, class: &[u16], title: &[u16]) {
        self.publish_window_as(slot, generation, parent, if visible { WS_PUB_VISIBLE } else { 0 }, class, title)
    }

    /// [`Family::publish_window`] for a window that may be message-only
    /// (D543): one is published with its class name and title, as a
    /// top-level window is, and marked so that it is not listed as one.
    pub fn publish_window_as(&self, slot: u32, generation: u32, parent: u64, flags: u32, class: &[u16], title: &[u16]) {
        if slot as usize >= WINDOW_CAP {
            return;
        }
        let _g = self.lock();
        let o = WINDOWS + slot as usize * WINDOW_SIZE;
        if self.get(o + WN_STATE) != LIVE
            || self.get(o + WN_GEN) != generation
            || self.get(o + WN_MEMBER) != self.member
        {
            return;
        }
        let top = parent == 0 && flags & WS_PUB_MESSAGE == 0;
        let style = flags & !WS_PUB_TOP | if top { WS_PUB_TOP } else { 0 };
        self.put(o + WN_PARENT, parent as u32);
        self.put(o + WN_STYLE, style);
        if parent != 0 {
            self.free_text(o);
            return;
        }
        let mut t = self.get(o + WN_TEXT);
        if t == 0 || t as usize > TEXT_CAP {
            let Some(free) = (0..TEXT_CAP).find(|&i| self.get(TEXTS + i * TEXT_SIZE + TX_STATE) == FREE) else {
                self.put(o + WN_TEXT, 0);
                return;
            };
            self.put(TEXTS + free * TEXT_SIZE + TX_STATE, LIVE);
            t = free as u32 + 1;
            self.put(o + WN_TEXT, t);
        }
        let x = TEXTS + (t as usize - 1) * TEXT_SIZE;
        let write = |at: usize, len_at: usize, units: &[u16]| {
            let n = units.len().min(TEXT_UNITS);
            for (k, pair) in units[..n].chunks(2).enumerate() {
                let w = u32::from(pair[0]) | u32::from(*pair.get(1).unwrap_or(&0)) << 16;
                self.put(x + at + 4 * k, w);
            }
            self.put(x + len_at, n as u32);
        };
        write(TX_CLASS, TX_CLASS_LEN, class);
        write(TX_TITLE, TX_TITLE_LEN, title);
    }

    fn read_units(&self, x: usize, at: usize, len_at: usize) -> Vec<u16> {
        let n = (self.get(x + len_at) as usize).min(TEXT_UNITS);
        (0..n)
            .map(|i| {
                let w = self.get(x + at + 4 * (i / 2));
                if i % 2 == 0 { w as u16 } else { (w >> 16) as u16 }
            })
            .collect()
    }

    fn foreign_at(&self, slot: usize) -> Option<ForeignWindow> {
        let o = WINDOWS + slot * WINDOW_SIZE;
        if self.get(o + WN_STATE) != LIVE {
            return None;
        }
        let style = self.get(o + WN_STYLE);
        let t = self.get(o + WN_TEXT);
        let (class, title) = if t != 0 && t as usize <= TEXT_CAP {
            let x = TEXTS + (t as usize - 1) * TEXT_SIZE;
            (self.read_units(x, TX_CLASS, TX_CLASS_LEN), self.read_units(x, TX_TITLE, TX_TITLE_LEN))
        } else {
            (Vec::new(), Vec::new())
        };
        Some(ForeignWindow {
            hwnd: (u64::from(self.get(o + WN_GEN) & WINDOW_GEN_MAX) << 16) | (slot as u64 + 1),
            pid: self.get(o + WN_PID),
            tid: self.get(o + WN_TID),
            parent: u64::from(self.get(o + WN_PARENT)),
            visible: style & WS_PUB_VISIBLE != 0,
            top_level: style & WS_PUB_TOP != 0,
            message_only: style & WS_PUB_MESSAGE != 0,
            unicode: style & WS_PUB_UNICODE != 0,
            class,
            title,
        })
    }

    /// Reap the dead members that own windows among `slots`: a process's
    /// windows are gone when a wait for it returns, not at the next sweep
    /// (D1316).
    fn reap_owners(&self, g: &Guard<'_>, slots: std::ops::Range<usize>) {
        let mut living = [0u64; BITMAP_WORDS];
        let mut reaped = false;
        for w in slots {
            let o = WINDOWS + w * WINDOW_SIZE;
            let i = self.get(o + WN_MEMBER);
            if self.get(o + WN_STATE) != LIVE || i as usize >= MEMBER_CAP {
                continue;
            }
            let (word, bit) = (i as usize / 64, 1 << (i % 64));
            if living[word] & bit != 0 {
                continue;
            }
            if self.alive(i) {
                living[word] |= bit;
            } else {
                self.reap(g, i);
                reaped = true;
            }
        }
        if reaped {
            self.lower_marks(g);
        }
    }

    /// Another member's live window `slot`/`generation`, if there is one
    /// (D538). This member's own windows are `None`: its local state
    /// answers for them.
    pub fn foreign_window(&self, slot: u32, generation: u32) -> Option<ForeignWindow> {
        if slot as usize >= WINDOW_CAP {
            return None;
        }
        let g = self.lock();
        let o = WINDOWS + slot as usize * WINDOW_SIZE;
        if self.get(o + WN_GEN) != generation || self.get(o + WN_MEMBER) == self.member {
            return None;
        }
        self.reap_owners(&g, slot as usize..slot as usize + 1);
        self.foreign_at(slot as usize)
    }

    /// Is `slot`/`generation` another member's live window (D538)? The
    /// table's owner field only, without the texts (D548).
    pub fn is_foreign_window(&self, slot: u32, generation: u32) -> bool {
        if slot as usize >= WINDOW_CAP {
            return false;
        }
        let _g = self.lock();
        let o = WINDOWS + slot as usize * WINDOW_SIZE;
        self.get(o + WN_STATE) == LIVE && self.get(o + WN_GEN) == generation && self.get(o + WN_MEMBER) != self.member
    }

    /// Every other member's published top-level window, in table order
    /// (D538): what `FindWindow` and `EnumWindows` add to this process's.
    pub fn foreign_top_level(&self) -> Vec<ForeignWindow> {
        let g = self.lock();
        self.reap_owners(&g, 0..self.used(T_WINDOWS));
        (0..self.used(T_WINDOWS))
            .filter(|&w| self.get(WINDOWS + w * WINDOW_SIZE + WN_MEMBER) != self.member)
            .filter_map(|w| self.foreign_at(w))
            .filter(|f| f.top_level)
            .collect()
    }

    /// Every other member's message-only window, in table order (D543):
    /// what `FindWindow` and `FindWindowEx(HWND_MESSAGE, …)` add to this
    /// process's.
    pub fn foreign_message_only(&self) -> Vec<ForeignWindow> {
        let g = self.lock();
        self.reap_owners(&g, 0..self.used(T_WINDOWS));
        (0..self.used(T_WINDOWS))
            .filter(|&w| self.get(WINDOWS + w * WINDOW_SIZE + WN_MEMBER) != self.member)
            .filter_map(|w| self.foreign_at(w))
            .filter(|f| f.message_only)
            .collect()
    }

    /// The live window at `slot` with `generation`: its owner's Windows
    /// process id and thread id (D538).
    pub fn window_owner(&self, slot: u32, generation: u32) -> Option<(u32, u32)> {
        if slot as usize >= WINDOW_CAP {
            return None;
        }
        let _g = self.lock();
        let o = WINDOWS + slot as usize * WINDOW_SIZE;
        (self.get(o + WN_STATE) == LIVE && self.get(o + WN_GEN) == generation)
            .then(|| (self.get(o + WN_PID), self.get(o + WN_TID)))
    }

    // ----- posted messages (D539) -----

    /// Open this member's inbox at the first call: from then on other
    /// members can post and send to its windows, and its doorbell rings
    /// for each record (D539, D600).
    pub fn ensure_inbox(&self) {
        let _g = self.lock();
        let o = INBOXES + self.member as usize * INBOX_SIZE;
        if self.get(o + IB_STATE) != LIVE {
            self.w32(o + IB_STATE).store(LIVE, Ordering::Release);
        }
    }

    fn bell(&self, member: u32) -> &AtomicU32 {
        self.w32(INBOXES + member as usize * INBOX_SIZE + IB_BELL)
    }

    /// Ring `member`'s doorbell: a record joined its list (D600).
    fn ring_inbox(&self, member: u32) {
        ring(self.bell(member));
    }

    /// Ring this member's own doorbell, so its inbox thread looks again
    /// (D600): its proxy queue has work for it.
    pub fn ring_own_inbox(&self) {
        self.ring_inbox(self.member);
    }

    /// This member's doorbell now: read before [`take_inbox`](Self::take_inbox),
    /// it is what [`wait_inbox`](Self::wait_inbox) waits to change (D600).
    pub fn inbox_bell(&self) -> u32 {
        self.bell(self.member).load(Ordering::Acquire)
    }

    /// Wait until this member's doorbell rings after it read `seen`:
    /// polled for up to `spin`, then slept on for at most `timeout`. False
    /// when the sleep timed out (D600).
    pub fn wait_inbox(&self, seen: u32, timeout: Duration, spin: Duration) -> bool {
        sleep_on(self.bell(self.member), seen, timeout, spin)
    }

    /// Post a message to another member's window `slot`/`generation`
    /// (D539): a record for its owner's inbox, whose doorbell rings (D600).
    /// `ERROR_INVALID_WINDOW_HANDLE` for no such window or an owner with no
    /// inbox, `ERROR_NOT_ENOUGH_QUOTA` with a full ring (as a full queue on
    /// Windows).
    pub fn post_to_window(
        &self,
        slot: u32,
        generation: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
    ) -> Result<(), u32> {
        self.to_window(slot, generation, K_POST, message, wparam, lparam, 0, 0, None).map(|_| ())
    }

    /// Send a message to another member's window (D540): `key` is the
    /// sender's own id for the reply, which comes back to its inbox as
    /// [`Incoming::Reply`]; `notify` sends want no reply. `data` (at most
    /// [`DATA_SLOT_SIZE`]) is copied through the data pool for WM_COPYDATA;
    /// a full pool is `ERROR_NOT_ENOUGH_QUOTA`. The record and its sequence
    /// number, which a withdrawal names (D548).
    #[allow(clippy::too_many_arguments)]
    pub fn send_to_window(
        &self,
        slot: u32,
        generation: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        key: u64,
        from_tid: u32,
        notify: bool,
        data: Option<&[u8]>,
    ) -> Result<(u32, u64), u32> {
        let kind = if notify { K_NOTIFY } else { K_SEND };
        self.to_window(slot, generation, kind, message, wparam, lparam, key, from_tid, data)
    }

    #[allow(clippy::too_many_arguments)]
    fn to_window(
        &self,
        slot: u32,
        generation: u32,
        kind: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        key: u64,
        from_tid: u32,
        data: Option<&[u8]>,
    ) -> Result<(u32, u64), u32> {
        if slot as usize >= WINDOW_CAP {
            return Err(1400);
        }
        if data.is_some_and(|d| d.len() > DATA_SLOT_SIZE) {
            return Err(87);
        }
        let g = self.lock();
        let w = WINDOWS + slot as usize * WINDOW_SIZE;
        if self.get(w + WN_STATE) != LIVE || self.get(w + WN_GEN) != generation {
            return Err(1400);
        }
        let member = self.get(w + WN_MEMBER);
        if member as usize >= MEMBER_CAP {
            return Err(1400);
        }
        let ib = INBOXES + member as usize * INBOX_SIZE;
        if self.get(ib + IB_STATE) != LIVE {
            return Err(1400);
        }
        let ds = match data {
            Some(_) => Some((0..DATA_SLOTS).find(|&i| self.get(DATA_MAP + 4 * i) == FREE).ok_or(1816u32)?),
            None => None,
        };
        let r = self.alloc_record().ok_or(1816u32)?;
        let o = POSTS + r * POST_SIZE;
        let (dslot, dlen) = match (data, ds) {
            (Some(d), Some(ds)) => {
                self.put(DATA_MAP + 4 * ds, LIVE);
                for (k, chunk) in d.chunks(4).enumerate() {
                    let mut b = [0u8; 4];
                    b[..chunk.len()].copy_from_slice(chunk);
                    self.put(DATA + ds * DATA_SLOT_SIZE + 4 * k, u32::from_le_bytes(b));
                }
                (ds as u32 + 1, d.len() as u32)
            }
            _ => (0, 0),
        };
        let seq = self.w64(H_POST_SEQ).fetch_add(1, Ordering::Relaxed);
        self.put(o + PR_KIND, kind);
        self.w64(o + PR_KEY).store(key, Ordering::Relaxed);
        self.put(o + PR_FROM, self.member);
        self.put(o + PR_FROM_TID, from_tid);
        self.put(o + PR_DATA, dslot);
        self.put(o + PR_DATA_LEN, dlen);
        self.put(o + PR_MEMBER, member);
        self.put(o + PR_TID, self.get(w + WN_TID));
        self.put(o + PR_HWND, (u64::from(generation & WINDOW_GEN_MAX) << 16 | (slot as u64 + 1)) as u32);
        self.put(o + PR_MSG, message);
        self.w64(o + PR_SEQ).store(seq, Ordering::Relaxed);
        self.w64(o + PR_WPARAM).store(wparam, Ordering::Relaxed);
        self.w64(o + PR_LPARAM).store(lparam, Ordering::Relaxed);
        self.w32(o + PR_STATE).store(LIVE, Ordering::Release);
        self.push_inbox(member, r);
        self.ring_inbox(member);
        drop(g);
        Ok((r as u32, seq))
    }

    /// A free record, taken from the free list (D548).
    fn alloc_record(&self) -> Option<usize> {
        let first = self.get(H_FREE_POST);
        if first == 0 || first as usize > POST_CAP {
            return None;
        }
        let r = first as usize - 1;
        self.raise(T_POSTS, r);
        self.put(H_FREE_POST, self.get(POSTS + r * POST_SIZE + PR_NEXT));
        self.put(POSTS + r * POST_SIZE + PR_NEXT, 0);
        Some(r)
    }

    /// Record `r` is free again: onto the free list (D548). It is on no
    /// inbox list.
    fn free_record(&self, r: usize) {
        let o = POSTS + r * POST_SIZE;
        self.put(o + PR_STATE, FREE);
        self.put(o + PR_NEXT, self.get(H_FREE_POST));
        self.put(H_FREE_POST, r as u32 + 1);
    }

    /// Append record `r` to `member`'s inbox list (D548); its
    /// [`PR_MEMBER`] is `member`.
    fn push_inbox(&self, member: u32, r: usize) {
        let ib = INBOXES + member as usize * INBOX_SIZE;
        self.put(POSTS + r * POST_SIZE + PR_NEXT, 0);
        match self.get(ib + IB_TAIL) {
            0 => self.put(ib + IB_HEAD, r as u32 + 1),
            t => self.put(POSTS + (t as usize - 1) * POST_SIZE + PR_NEXT, r as u32 + 1),
        }
        self.put(ib + IB_TAIL, r as u32 + 1);
    }

    /// Take record `r` out of `member`'s inbox list (D548): true if it was
    /// there.
    fn unlink_inbox(&self, member: u32, r: usize) -> bool {
        let ib = INBOXES + member as usize * INBOX_SIZE;
        let want = r as u32 + 1;
        let mut prev = 0u32;
        let mut cur = self.get(ib + IB_HEAD);
        while cur != 0 && cur as usize <= POST_CAP {
            let next = self.get(POSTS + (cur as usize - 1) * POST_SIZE + PR_NEXT);
            if cur == want {
                match prev {
                    0 => self.put(ib + IB_HEAD, next),
                    p => self.put(POSTS + (p as usize - 1) * POST_SIZE + PR_NEXT, next),
                }
                if self.get(ib + IB_TAIL) == want {
                    self.put(ib + IB_TAIL, prev);
                }
                return true;
            }
            prev = cur;
            cur = next;
        }
        false
    }

    /// Everything in this member's inbox, in the order it came, taken from
    /// the ring (D539, D540, D548). Read the doorbell first: what joins the
    /// list after this step rings it again, so nothing is missed (D600). A
    /// send that wants a reply stays in the ring, taken, until
    /// [`reply`](Self::reply), so that its sender learns of a receiver that
    /// dies first.
    pub fn take_inbox(&self) -> Vec<Incoming> {
        let _g = self.lock();
        let mut out: Vec<Incoming> = Vec::new();
        let ib = INBOXES + self.member as usize * INBOX_SIZE;
        let mut next = self.get(ib + IB_HEAD);
        self.put(ib + IB_HEAD, 0);
        self.put(ib + IB_TAIL, 0);
        while next != 0 && next as usize <= POST_CAP {
            let r = next as usize - 1;
            let o = POSTS + r * POST_SIZE;
            next = self.get(o + PR_NEXT);
            self.put(o + PR_NEXT, 0);
            let state = self.get(o + PR_STATE);
            let seq = self.w64(o + PR_SEQ).load(Ordering::Relaxed);
            if state == WITHDRAWN {
                self.put(o + PR_STATE, TAKEN);
                out.push(Incoming::Withdrawn(r as u32, seq));
                continue;
            }
            if state != LIVE {
                continue;
            }
            let message = Posted {
                tid: self.get(o + PR_TID),
                hwnd: u64::from(self.get(o + PR_HWND)),
                message: self.get(o + PR_MSG),
                wparam: self.w64(o + PR_WPARAM).load(Ordering::Relaxed),
                lparam: self.w64(o + PR_LPARAM).load(Ordering::Relaxed),
            };
            let item = match self.get(o + PR_KIND) {
                kind @ (K_SEND | K_NOTIFY) => {
                    let data = self.take_data(o);
                    if kind == K_SEND {
                        self.put(o + PR_STATE, TAKEN);
                    } else {
                        self.free_record(r);
                    }
                    Incoming::Send { message, data, reply: (kind == K_SEND).then_some((r as u32, seq)) }
                }
                kind @ (K_REPLY | K_REPLY_DEAD) => {
                    let item = Incoming::Reply {
                        key: self.w64(o + PR_KEY).load(Ordering::Relaxed),
                        result: self.w64(o + PR_RESULT).load(Ordering::Relaxed),
                        dead: kind == K_REPLY_DEAD,
                    };
                    self.free_record(r);
                    item
                }
                _ => {
                    self.free_record(r);
                    Incoming::Post(message)
                }
            };
            out.push(item);
        }
        out
    }

    /// The posted messages of [`take_inbox`](Self::take_inbox) only (tests).
    pub fn take_posts(&self) -> Vec<Posted> {
        self.take_inbox().into_iter().filter_map(|i| if let Incoming::Post(p) = i { Some(p) } else { None }).collect()
    }

    fn take_data(&self, o: usize) -> Option<Vec<u8>> {
        let ds = self.get(o + PR_DATA);
        if ds == 0 || ds as usize > DATA_SLOTS {
            return None;
        }
        let base = DATA + (ds as usize - 1) * DATA_SLOT_SIZE;
        let len = (self.get(o + PR_DATA_LEN) as usize).min(DATA_SLOT_SIZE);
        let mut data = Vec::with_capacity(len);
        for k in 0..len.div_ceil(4) {
            data.extend_from_slice(&self.get(base + 4 * k).to_le_bytes());
        }
        data.truncate(len);
        self.free_data(o);
        Some(data)
    }

    /// Answer the send in record `r` (sequence `seq`) with `result` (D540):
    /// the record becomes a reply in its sender's inbox. Nothing if the
    /// record was answered or swept meanwhile.
    pub fn reply(&self, r: u32, seq: u64, result: u64) {
        if r as usize >= POST_CAP {
            return;
        }
        let g = self.lock();
        let o = POSTS + r as usize * POST_SIZE;
        let state = self.get(o + PR_STATE);
        if !matches!(state, TAKEN | WITHDRAWN) || self.w64(o + PR_SEQ).load(Ordering::Relaxed) != seq {
            return;
        }
        // A withdrawal mark not taken yet is still on this member's list.
        if state == WITHDRAWN {
            self.unlink_inbox(self.get(o + PR_MEMBER), r as usize);
        }
        self.reply_at(&g, o, result, K_REPLY);
    }

    /// This member's send `key` in record `r` (sequence `seq`, as
    /// [`send_to_window`](Self::send_to_window) returned them) timed out
    /// (D540, D548; native run r3: a send its sender gave up on never
    /// reaches the procedure if it has not started). A record not taken yet
    /// is freed; a taken one is marked for its receiver, whose doorbell
    /// rings (D600). Any reply that still comes finds no outgoing envelope and is
    /// dropped. Nothing if the record is no longer that send.
    pub fn withdraw(&self, r: u32, seq: u64, key: u64) {
        if r as usize >= POST_CAP {
            return;
        }
        let r = r as usize;
        let g = self.lock();
        let o = POSTS + r * POST_SIZE;
        let state = self.get(o + PR_STATE);
        if !matches!(state, LIVE | TAKEN)
            || self.get(o + PR_KIND) != K_SEND
            || self.get(o + PR_FROM) != self.member
            || self.w64(o + PR_SEQ).load(Ordering::Relaxed) != seq
            || self.w64(o + PR_KEY).load(Ordering::Relaxed) != key
        {
            return;
        }
        let member = self.get(o + PR_MEMBER);
        if (member as usize) >= MEMBER_CAP {
            return;
        }
        if state == LIVE {
            self.unlink_inbox(member, r);
            self.free_data(o);
            self.free_record(r);
            return;
        }
        let ib = INBOXES + member as usize * INBOX_SIZE;
        if self.get(ib + IB_STATE) != LIVE {
            return;
        }
        self.put(o + PR_STATE, WITHDRAWN);
        self.push_inbox(member, r);
        self.ring_inbox(member);
        drop(g);
    }

    /// Turn the send record at `o`, on no inbox list, into a reply of
    /// `kind` for its sender, or free it if the sender has no inbox any
    /// more.
    fn reply_at(&self, _g: &Guard<'_>, o: usize, result: u64, kind: u32) {
        self.free_data(o);
        let r = (o - POSTS) / POST_SIZE;
        let from = self.get(o + PR_FROM);
        let ib = INBOXES + from as usize * INBOX_SIZE;
        if from as usize >= MEMBER_CAP || self.get(ib + IB_STATE) != LIVE {
            self.free_record(r);
            return;
        }
        self.put(o + PR_KIND, kind);
        self.put(o + PR_MEMBER, from);
        self.w64(o + PR_RESULT).store(result, Ordering::Relaxed);
        self.w32(o + PR_STATE).store(LIVE, Ordering::Release);
        self.push_inbox(from, r);
        self.ring_inbox(from);
    }

    fn free_data(&self, o: usize) {
        let ds = self.get(o + PR_DATA);
        if ds != 0 && ds as usize <= DATA_SLOTS {
            self.put(DATA_MAP + 4 * (ds as usize - 1), FREE);
        }
        self.put(o + PR_DATA, 0);
    }

    /// Windows in the table (for tests).
    pub fn windows_in_use(&self) -> usize {
        let _g = self.lock();
        (0..WINDOW_CAP).filter(|&w| self.get(WINDOWS + w * WINDOW_SIZE + WN_STATE) == LIVE).count()
    }

    /// A new process or thread id (D272): never reused within the family.
    pub fn allocate_id(&self) -> Result<u64, NtStatus> {
        let _g = self.lock();
        let next = self.w64(H_NEXT_ID).load(Ordering::Relaxed);
        if next > LAST_ID {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        self.w64(H_NEXT_ID).store(next + 4, Ordering::Relaxed);
        Ok(next)
    }

    // ----- liveness and the sweep -----

    fn alive(&self, i: u32) -> bool {
        if i == self.member || self.reserved.lock().unwrap_or_else(|p| p.into_inner()).contains(&i) {
            return true;
        }
        let byte = LIVENESS + 2 * i as u64;
        // An error answers "alive": a member is never reaped on doubt.
        let held = |b| sys::shm::ofd_locked_elsewhere(self.live.as_fd(), b).unwrap_or(true);
        held(byte) || held(byte + 1)
    }

    /// Reap every dead member now (D272), whatever the interval.
    pub fn sweep(&self) {
        let g = self.lock();
        self.reap_dead(&g);
    }

    /// Reap dead members, at most once per sweep interval per family.
    pub fn sweep_if_due(&self) {
        let now = sys::shm::monotonic_ns();
        let last = self.w64(H_LAST_SWEEP).load(Ordering::Relaxed);
        if now.saturating_sub(last) < SWEEP_INTERVAL_NS {
            return;
        }
        let g = self.lock();
        let last = self.w64(H_LAST_SWEEP).load(Ordering::Relaxed);
        if now.saturating_sub(last) >= SWEEP_INTERVAL_NS {
            self.reap_dead(&g);
        }
    }

    /// Sweeps run so far (for tests).
    pub fn sweeps(&self) -> u64 {
        self.w64(H_SWEEPS).load(Ordering::Relaxed)
    }

    fn reap_dead(&self, g: &Guard<'_>) {
        self.w64(H_LAST_SWEEP).store(sys::shm::monotonic_ns(), Ordering::Relaxed);
        self.w64(H_SWEEPS).fetch_add(1, Ordering::Relaxed);
        let mut reaped = false;
        for i in 0..self.used(T_MEMBERS) as u32 {
            if self.get(self.member_off(i) + M_STATE) != FREE && !self.alive(i) {
                self.reap(g, i);
                reaped = true;
            }
        }
        if reaped {
            self.lower_marks(g);
        }
    }

    /// Member `i` is gone: abandon its mutexes, drop its references and
    /// waiter slots, free its slot.
    fn reap(&self, g: &Guard<'_>, i: u32) {
        for w in 0..self.used(T_WAITERS) as u32 {
            let off = self.waiter_off(w);
            if self.get(off + W_STATE) != FREE && self.get(off + W_MEMBER) == i {
                self.free_waiter_slot(g, w);
            }
        }
        for slot in 0..self.used(T_OBJECTS) as u32 {
            let o = self.obj_off(slot);
            if self.get(o + O_KIND) == 0 {
                continue;
            }
            if self.get(o + O_KIND) == ObjKind::Mutex as u32 && self.get(o + O_D) == i && self.get(o + O_A) != 0 {
                self.put(o + O_A, 0);
                self.put(o + O_B, 0);
                self.put(o + O_C, 1);
                self.put(o + O_D, NO_MEMBER);
                self.poke_object(g, slot);
            }
            // A timer it drove: cancelled if its APC thread died with it,
            // else orphaned for another member to adopt (D277).
            let flags = self.get(o + O_FLAGS);
            if flags & TF_TIMER != 0 && self.get(o + O_DRIVER) == i {
                if flags & TF_ARMED != 0 && flags & TF_APC != 0 {
                    self.put(o + O_FLAGS, flags & !TF_ARMED);
                }
                self.put(o + O_DRIVER, NO_MEMBER);
            }
            if self.get(o + O_KIND) == ObjKind::Port as u32 {
                self.drop_handle_bit(g, slot, i);
            }
            self.drop_ref(g, slot, i);
        }
        // Its threads no longer count as active on any port.
        for e in 0..self.used(T_ASSOCS) {
            let a = ASSOCS + e * ASSOC_SIZE;
            if self.get(a + A_STATE) != FREE && self.get(a + A_MEMBER) == i {
                let n = self.w32(a + A_COUNT).swap(0, Ordering::SeqCst);
                let slot = self.get(a + A_PORT);
                self.put(a + A_STATE, FREE);
                if (slot as usize) < OBJECT_CAP {
                    let port = self.obj_off(slot);
                    let _ = self
                        .w32(port + O_B)
                        .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| Some(v.saturating_sub(n)));
                    self.release_removers(slot);
                }
            }
        }
        // Its inbox and the records for it go (D539); a send to it that
        // waits for an answer is answered as dead, so its sender wakes
        // (D540).
        // Its list goes with it: every record on it is the member's, and is
        // answered or freed below (D548).
        let ib = INBOXES + i as usize * INBOX_SIZE;
        self.put(ib + IB_STATE, FREE);
        self.put(ib + IB_HEAD, 0);
        self.put(ib + IB_TAIL, 0);
        for r in 0..self.used(T_POSTS) {
            let o = POSTS + r * POST_SIZE;
            let state = self.get(o + PR_STATE);
            if matches!(state, LIVE | TAKEN | WITHDRAWN) && self.get(o + PR_MEMBER) == i {
                if self.get(o + PR_KIND) == K_SEND {
                    self.reply_at(g, o, 0, K_REPLY_DEAD);
                } else {
                    self.free_data(o);
                    self.free_record(r);
                }
            }
        }
        // Its windows go (D538).
        for w in 0..self.used(T_WINDOWS) {
            let o = WINDOWS + w * WINDOW_SIZE;
            if self.get(o + WN_STATE) == LIVE && self.get(o + WN_MEMBER) == i {
                self.free_window_at(o);
            }
        }
        let m = self.member_off(i);
        self.put(m + M_GEN, self.get(m + M_GEN).wrapping_add(1));
        self.put(m + M_PID, 0);
        self.w32(m + M_STATE).store(FREE, Ordering::Release);
    }

    // ----- objects -----

    /// A new family object with `state`, referenced by this member.
    pub fn create_object(&self, g: &Guard<'_>, state: ObjState) -> Result<ObjId, NtStatus> {
        let slot = (0..OBJECT_CAP as u32)
            .find(|&s| self.get(self.obj_off(s) + O_KIND) == 0)
            .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        let o = self.obj_off(slot);
        self.raise(T_OBJECTS, slot as usize);
        for w in 0..BITMAP_WORDS {
            for base in [O_REFS, O_WAITERS, O_HANDLES] {
                self.w64(o + base + 8 * w).store(0, Ordering::Relaxed);
            }
        }
        for off in [O_FLAGS, O_X0, O_X0 + 4, O_X1, O_X1 + 4, O_PERIOD, O_DRIVER, O_APC_TID] {
            self.put(o + off, 0);
        }
        self.put(o + O_NAME, 0);
        self.bit_set(o + O_REFS, self.member);
        if matches!(state, ObjState::Port { .. }) {
            self.bit_set(o + O_HANDLES, self.member);
        }
        self.write_state(g, slot, state);
        Ok(ObjId { slot, generation: self.get(o + O_GEN) })
    }

    fn bit_set(&self, base: usize, i: u32) {
        self.w64(base + 8 * (i as usize / 64)).fetch_or(1 << (i % 64), Ordering::SeqCst);
    }

    /// Clear bit `i`; true if the bitmap is empty afterwards.
    fn bit_clear(&self, base: usize, i: u32) -> bool {
        self.w64(base + 8 * (i as usize / 64)).fetch_and(!(1 << (i % 64)), Ordering::SeqCst);
        (0..BITMAP_WORDS).all(|w| self.w64(base + 8 * w).load(Ordering::SeqCst) == 0)
    }

    fn bit_test(&self, base: usize, i: u32) -> bool {
        self.w64(base + 8 * (i as usize / 64)).load(Ordering::SeqCst) & (1 << (i % 64)) != 0
    }

    fn write_state(&self, _g: &Guard<'_>, slot: u32, state: ObjState) {
        let o = self.obj_off(slot);
        let (kind, a, b, c, d) = match state {
            ObjState::Semaphore { count, max } => (ObjKind::Semaphore, count, max, 0, NO_MEMBER),
            ObjState::Mutex { owner, count, dead } => {
                let d = if owner == 0 { NO_MEMBER } else { self.member };
                (ObjKind::Mutex, owner, count, dead as u32, d)
            }
            ObjState::Event { manual, signaled } => (ObjKind::Event, manual as u32, signaled as u32, 0, NO_MEMBER),
            // The active count (b) changes only atomically, never here.
            ObjState::Port { concurrency, closed } => {
                (ObjKind::Port, concurrency, self.get(o + O_B), closed as u32, NO_MEMBER)
            }
        };
        self.put(o + O_A, a);
        self.put(o + O_B, b);
        self.put(o + O_C, c);
        self.put(o + O_D, d);
        self.put(o + O_KIND, kind as u32);
    }

    /// The live object `id`, or `None` if its slot was freed or reused.
    fn valid(&self, id: ObjId) -> Option<usize> {
        if id.slot as usize >= OBJECT_CAP {
            return None;
        }
        let o = self.obj_off(id.slot);
        (self.get(o + O_KIND) != 0 && self.get(o + O_GEN) == id.generation).then_some(o)
    }

    /// The state of `id`.
    pub fn state(&self, _g: &Guard<'_>, id: ObjId) -> Result<ObjState, SyncError> {
        let o = self.valid(id).ok_or(SyncError::Invalid)?;
        let (a, b, c) = (self.get(o + O_A), self.get(o + O_B), self.get(o + O_C));
        Ok(match ObjKind::of(self.get(o + O_KIND)).ok_or(SyncError::Invalid)? {
            ObjKind::Semaphore => ObjState::Semaphore { count: a, max: b },
            ObjKind::Mutex => ObjState::Mutex { owner: a, count: b, dead: c != 0 },
            ObjKind::Event => ObjState::Event { manual: a != 0, signaled: b != 0 },
            ObjKind::Port => ObjState::Port { concurrency: a, closed: c != 0 },
            // Sections have no sync state ([`section`](Self::section)).
            ObjKind::Section => return Err(SyncError::Invalid),
        })
    }

    /// Replace the state of `id` and poke its waiters.
    pub fn set_state(&self, g: &Guard<'_>, id: ObjId, state: ObjState) -> Result<(), SyncError> {
        self.valid(id).ok_or(SyncError::Invalid)?;
        self.write_state(g, id.slot, state);
        self.poke_object(g, id.slot);
        Ok(())
    }

    /// Replace the state of `id` without poking (a change no waiter can use).
    pub fn set_state_quiet(&self, g: &Guard<'_>, id: ObjId, state: ObjState) -> Result<(), SyncError> {
        self.valid(id).ok_or(SyncError::Invalid)?;
        self.write_state(g, id.slot, state);
        Ok(())
    }

    /// Does `id` satisfy a wait by `owner` now?
    pub fn signaled(&self, g: &Guard<'_>, id: ObjId, owner: u32) -> bool {
        match self.state(g, id) {
            Ok(ObjState::Semaphore { count, .. }) => count > 0,
            Ok(ObjState::Mutex { owner: o, count, .. }) => (o == 0 || o == owner) && count < u32::MAX,
            Ok(ObjState::Event { signaled, .. }) => signaled,
            // A wait observes a port while a packet is queued (D267).
            Ok(ObjState::Port { .. }) => self.valid(id).is_some_and(|o| self.get(o + O_X1) > 0),
            Err(_) => false,
        }
    }

    /// Take `id` (signalled for `owner`) for `owner`; true if it was an
    /// abandoned mutex. A mutex's owner member becomes this member.
    pub fn acquire(&self, g: &Guard<'_>, id: ObjId, owner: u32) -> bool {
        let Ok(s) = self.state(g, id) else { return false };
        let (next, abandoned) = match s {
            ObjState::Semaphore { count, max } => (ObjState::Semaphore { count: count - 1, max }, false),
            ObjState::Mutex { count, dead, .. } => (ObjState::Mutex { owner, count: count + 1, dead: false }, dead),
            ObjState::Event { manual, signaled } => (ObjState::Event { manual, signaled: signaled && manual }, false),
            // A wait takes nothing from a port.
            ObjState::Port { .. } => return false,
        };
        // Taking never satisfies anybody else.
        let _ = self.set_state_quiet(g, id, next);
        abandoned
    }

    /// Abandon every family mutex thread `tid` owns (its exit, D272).
    pub fn abandon_owner(&self, tid: u32) {
        let g = self.lock();
        for slot in 0..self.used(T_OBJECTS) as u32 {
            let o = self.obj_off(slot);
            if self.get(o + O_KIND) == ObjKind::Mutex as u32 && self.get(o + O_A) == tid {
                self.put(o + O_A, 0);
                self.put(o + O_B, 0);
                self.put(o + O_C, 1);
                self.put(o + O_D, NO_MEMBER);
                self.poke_object(&g, slot);
            }
        }
    }

    /// The read side of a mutex, for `NtQueryMutant`.
    pub fn mutex_state(&self, g: &Guard<'_>, id: ObjId) -> Result<MutexState, SyncError> {
        match self.state(g, id)? {
            ObjState::Mutex { owner, count, dead } => Ok(MutexState { owner, count, abandoned: dead }),
            _ => Err(SyncError::Invalid),
        }
    }

    /// Give `member` a reference to `id` (an export to a child, or an open by
    /// name). False if `id` is gone.
    pub fn add_ref(&self, _g: &Guard<'_>, id: ObjId, member: u32) -> bool {
        let Some(o) = self.valid(id) else { return false };
        self.bit_set(o + O_REFS, member);
        true
    }

    /// Does `member` hold a reference to `id`?
    pub fn has_ref(&self, _g: &Guard<'_>, id: ObjId, member: u32) -> bool {
        self.valid(id).is_some_and(|o| self.bit_test(o + O_REFS, member))
    }

    /// This member's last proxy of `id` is gone.
    pub fn release(&self, id: ObjId) {
        let g = self.lock();
        if self.valid(id).is_some() {
            self.drop_ref(&g, id.slot, self.member);
        }
    }

    /// As [`release`](Self::release), under a lock the caller holds.
    pub fn release_with(&self, g: &Guard<'_>, id: ObjId) {
        if self.valid(id).is_some() {
            self.drop_ref(g, id.slot, self.member);
        }
    }

    fn drop_ref(&self, g: &Guard<'_>, slot: u32, member: u32) {
        let o = self.obj_off(slot);
        if self.bit_clear(o + O_REFS, member) && self.get(o + O_KIND) != 0 {
            if self.get(o + O_KIND) == ObjKind::Port as u32 {
                self.discard_packets(g, slot);
                for e in 0..self.used(T_ASSOCS) {
                    let a = ASSOCS + e * ASSOC_SIZE;
                    if self.get(a + A_STATE) != FREE && self.get(a + A_PORT) == slot {
                        self.put(a + A_STATE, FREE);
                    }
                }
            }
            if self.get(o + O_KIND) == ObjKind::Section as u32 {
                // The last reference: its file goes (D532). A member without
                // the directory leaves it; a running view keeps its pages.
                let file = section_file_name(self.w64(o + O_X0).load(Ordering::Relaxed));
                if let Some(dir) = self.sections_dir() {
                    let _ = sys::fs::unlink_in(dir, file.as_bytes(), false);
                }
            }
            self.put(o + O_FLAGS, 0);
            let name = self.get(o + O_NAME);
            if name != 0 && (name as usize) <= NAME_CAP {
                self.put(self.name_off(name - 1) + N_STATE, FREE);
            }
            self.put(o + O_KIND, 0);
            self.put(o + O_GEN, self.get(o + O_GEN).wrapping_add(1));
            self.put(o + O_NAME, 0);
        }
    }

    /// Where this member reports a lock that waits too long (D537). Set once.
    pub fn set_reporter(&self, r: Reporter) {
        let _ = self.reporter.set(r);
    }

    fn report(&self, message: &str) {
        if let Some(r) = self.reporter.get() {
            (r.0)(message)
        }
    }

    /// The prefix's `run/sections/` directory, for this member (D532). Set
    /// once; a member without one cannot create or open family sections.
    pub fn set_sections_dir(&self, dir: OwnedFd) {
        let _ = self.sections_dir.set(dir);
    }

    /// The `run/sections/` directory, if set.
    pub fn sections_dir(&self) -> Option<BorrowedFd<'_>> {
        self.sections_dir.get().map(|d| d.as_fd())
    }

    /// A new family section, referenced by this member (D532).
    pub fn create_section(&self, g: &Guard<'_>, info: SectionInfo) -> Result<ObjId, NtStatus> {
        // An event in the slot first, so that every field is reset as for
        // any object; then the kind and the section's fields.
        let id = self.create_object(g, ObjState::Event { manual: true, signaled: false })?;
        let o = self.obj_off(id.slot);
        self.put(o + O_A, info.protection);
        self.w64(o + O_X0).store(info.file_id, Ordering::Relaxed);
        self.w64(o + O_X1).store(info.size, Ordering::Relaxed);
        self.put(o + O_KIND, ObjKind::Section as u32);
        Ok(id)
    }

    /// The section `id`, if it is one and still live (D532).
    pub fn section(&self, _g: &Guard<'_>, id: ObjId) -> Option<SectionInfo> {
        let o = self.valid(id)?;
        (self.get(o + O_KIND) == ObjKind::Section as u32).then(|| SectionInfo {
            file_id: self.w64(o + O_X0).load(Ordering::Relaxed),
            size: self.w64(o + O_X1).load(Ordering::Relaxed),
            protection: self.get(o + O_A),
        })
    }

    /// Objects in use (for tests).
    pub fn objects_in_use(&self) -> usize {
        let _g = self.lock();
        (0..OBJECT_CAP as u32).filter(|&s| self.get(self.obj_off(s) + O_KIND) != 0).count()
    }

    // ----- waiters -----

    /// A waiter slot for thread `tid` of this member, or `None` if all are
    /// in use.
    pub fn register_waiter(&self, _g: &Guard<'_>, tid: u32) -> Option<u32> {
        let w = (0..WAITER_CAP as u32).find(|&w| self.get(self.waiter_off(w) + W_STATE) == FREE)?;
        let off = self.waiter_off(w);
        self.raise(T_WAITERS, w as usize);
        self.put(off + W_MEMBER, self.member);
        self.put(off + W_TID, tid);
        self.w32(off + W_PORT).store(0, Ordering::SeqCst);
        self.put(off + W_STATE, LIVE);
        Some(w)
    }

    /// Waiter `w` waits on `id`: a change of `id` pokes it.
    pub fn watch(&self, _g: &Guard<'_>, w: u32, id: ObjId) {
        if let Some(o) = self.valid(id) {
            self.w64(o + O_WAITERS + 8 * (w as usize / 64)).fetch_or(1 << (w % 64), Ordering::Relaxed);
        }
    }

    /// Free waiter slot `w`, which watched `ids` (its wait is over).
    pub fn unregister_waiter(&self, _g: &Guard<'_>, w: u32, ids: &[ObjId]) {
        for id in ids {
            self.unwatch(id.slot, w);
        }
        self.w32(self.waiter_off(w) + W_PORT).store(0, Ordering::SeqCst);
        self.put(self.waiter_off(w) + W_STATE, FREE);
    }

    fn unwatch(&self, slot: u32, w: u32) {
        let o = self.obj_off(slot);
        self.w64(o + O_WAITERS + 8 * (w as usize / 64)).fetch_and(!(1 << (w % 64)), Ordering::Relaxed);
    }

    /// A dead member's waiter slot: its objects are unknown, so every
    /// object forgets it.
    fn free_waiter_slot(&self, _g: &Guard<'_>, w: u32) {
        for slot in 0..self.used(T_OBJECTS) as u32 {
            self.unwatch(slot, w);
        }
        self.w32(self.waiter_off(w) + W_PORT).store(0, Ordering::SeqCst);
        self.put(self.waiter_off(w) + W_STATE, FREE);
    }

    /// The word waiter `w` sleeps on.
    pub fn waiter_word(&self, w: u32) -> &AtomicU32 {
        self.w32(self.waiter_off(w) + W_WORD)
    }

    /// Wake waiter `w` to look again. Needs no lock. The system call is
    /// made only for a waiter that announced its sleep ([`W_SLEEPING`],
    /// D600): one that still polls sees the count change by itself.
    pub fn poke(&self, w: u32) {
        ring(self.waiter_word(w));
    }

    /// Wait for a poke of waiter `w`, whose word was `seq` under the lock
    /// (D600): poll the word for up to `spin`, then announce the sleep and
    /// sleep for at most `timeout`. False when the sleep timed out.
    pub fn sleep_waiter(&self, w: u32, seq: u32, timeout: Duration, spin: Duration) -> bool {
        sleep_on(self.waiter_word(w), seq, timeout, spin)
    }

    fn poke_object(&self, _g: &Guard<'_>, slot: u32) {
        let o = self.obj_off(slot);
        for i in 0..WAITER_WORDS {
            let mut bits = self.w64(o + O_WAITERS + 8 * i).load(Ordering::Relaxed);
            while bits != 0 {
                let b = bits.trailing_zeros();
                bits &= bits - 1;
                self.poke((i * 64) as u32 + b);
            }
        }
    }

    /// Waiter slots in use (for tests).
    pub fn waiters_in_use(&self) -> usize {
        let _g = self.lock();
        (0..WAITER_CAP as u32).filter(|&w| self.get(self.waiter_off(w) + W_STATE) != FREE).count()
    }

    // ----- timers (D277) -----

    /// A new family timer generation, above every process's local one.
    pub fn next_timer_generation(&self, _g: &Guard<'_>) -> u64 {
        self.w64(H_TIMER_GEN).fetch_add(1, Ordering::Relaxed)
    }

    /// The arming of timer `id` (an event slot made a timer), if it is one.
    pub fn timer(&self, _g: &Guard<'_>, id: ObjId) -> Option<TimerArm> {
        let o = self.valid(id)?;
        let flags = self.get(o + O_FLAGS);
        if flags & TF_TIMER == 0 {
            return None;
        }
        let driver = self.get(o + O_DRIVER);
        Some(TimerArm {
            generation: self.w64(o + O_X0).load(Ordering::Relaxed),
            armed: flags & TF_ARMED != 0,
            realtime: flags & TF_REALTIME != 0,
            due: self.w64(o + O_X1).load(Ordering::Relaxed),
            period: self.get(o + O_PERIOD),
            apc_tid: (flags & TF_APC != 0).then(|| self.get(o + O_APC_TID)),
            driver: (driver != NO_MEMBER).then_some(driver),
        })
    }

    /// Make event `id` a timer, or change its arming.
    pub fn set_timer(&self, _g: &Guard<'_>, id: ObjId, t: TimerArm) -> Result<(), SyncError> {
        let o = self.valid(id).ok_or(SyncError::Invalid)?;
        if self.get(o + O_KIND) != ObjKind::Event as u32 {
            return Err(SyncError::Invalid);
        }
        self.w64(o + O_X0).store(t.generation, Ordering::Relaxed);
        self.w64(o + O_X1).store(t.due, Ordering::Relaxed);
        self.put(o + O_PERIOD, t.period);
        self.put(o + O_APC_TID, t.apc_tid.unwrap_or(0));
        self.put(o + O_DRIVER, t.driver.unwrap_or(NO_MEMBER));
        let flags = TF_TIMER
            | if t.armed { TF_ARMED } else { 0 }
            | if t.realtime { TF_REALTIME } else { 0 }
            | if t.apc_tid.is_some() { TF_APC } else { 0 };
        self.put(o + O_FLAGS, flags);
        Ok(())
    }

    // ----- ports (D277) -----

    fn packet_off(i: u32) -> usize {
        PACKETS + (i as usize - 1) * PACKET_SIZE
    }

    /// Is `i` a packet index (1-based)? Every index read from the region is
    /// checked before use, and every chain walk is bounded by the pool's
    /// size, so a damaged region ends a walk instead of looping (D537).
    fn packet_ok(i: u32) -> bool {
        (1..=PACKET_CAP as u32).contains(&i)
    }

    /// Queue `packet` on port `id`: refused when closed (`Abandoned`) or the
    /// pool is empty (`Overflow`). Pokes the most recent remover if the port
    /// allows another active thread, and the port's plain waiters.
    pub fn post(&self, g: &Guard<'_>, id: ObjId, packet: crate::sync::Packet) -> Result<(), SyncError> {
        let o = self.valid(id).ok_or(SyncError::Invalid)?;
        if self.get(o + O_KIND) != ObjKind::Port as u32 {
            return Err(SyncError::Invalid);
        }
        if self.get(o + O_C) != 0 {
            return Err(SyncError::Abandoned);
        }
        let i = self.get(H_FREE_PACKET);
        if !Self::packet_ok(i) {
            return Err(SyncError::Overflow);
        }
        let p = Self::packet_off(i);
        self.put(H_FREE_PACKET, self.get(p + P_NEXT));
        self.w64(p + P_KEY).store(packet.key, Ordering::Relaxed);
        self.w64(p + P_CONTEXT).store(packet.context, Ordering::Relaxed);
        self.w64(p + P_INFO).store(packet.information, Ordering::Relaxed);
        self.put(p + P_STATUS, packet.status);
        self.put(p + P_NEXT, 0);
        let tail = self.get(o + O_X0 + 4);
        if !Self::packet_ok(tail) {
            self.put(o + O_X0, i);
        } else {
            self.put(Self::packet_off(tail) + P_NEXT, i);
        }
        self.put(o + O_X0 + 4, i);
        self.put(o + O_X1, self.get(o + O_X1) + 1);
        self.release_removers(id.slot);
        self.poke_object(g, id.slot);
        Ok(())
    }

    /// Packets queued on port `id`.
    pub fn port_depth(&self, _g: &Guard<'_>, id: ObjId) -> Result<usize, SyncError> {
        let o = self.valid(id).ok_or(SyncError::Invalid)?;
        Ok(self.get(o + O_X1) as usize)
    }

    /// `(active, concurrency)` of port `id`.
    pub fn port_counts(&self, id: ObjId) -> Option<(u32, u32)> {
        let o = self.valid(id)?;
        Some((self.w32(o + O_B).load(Ordering::SeqCst), self.get(o + O_A)))
    }

    /// Take up to `max` packets FIFO from port `id` for a thread that will
    /// count as active, if the port is open, has packets, and allows another
    /// active thread. The caller adds the thread to the active count.
    pub fn take_packets(&self, _g: &Guard<'_>, id: ObjId, max: usize) -> Option<Vec<crate::sync::Packet>> {
        let o = self.valid(id)?;
        let count = self.get(o + O_X1) as usize;
        if self.get(o + O_C) != 0 || count == 0 || self.w32(o + O_B).load(Ordering::SeqCst) >= self.get(o + O_A) {
            return None;
        }
        let n = max.clamp(1, crate::sync::MAX_REMOVE).min(count);
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let i = self.get(o + O_X0);
            if !Self::packet_ok(i) {
                break;
            }
            let p = Self::packet_off(i);
            out.push(crate::sync::Packet {
                key: self.w64(p + P_KEY).load(Ordering::Relaxed),
                context: self.w64(p + P_CONTEXT).load(Ordering::Relaxed),
                status: self.get(p + P_STATUS),
                information: self.w64(p + P_INFO).load(Ordering::Relaxed),
            });
            let next = self.get(p + P_NEXT);
            self.put(o + O_X0, next);
            if next == 0 {
                self.put(o + O_X0 + 4, 0);
            }
            self.put(p + P_NEXT, self.get(H_FREE_PACKET));
            self.put(H_FREE_PACKET, i);
        }
        self.put(o + O_X1, (count - out.len()) as u32);
        Some(out)
    }

    fn discard_packets(&self, _g: &Guard<'_>, slot: u32) {
        let o = self.obj_off(slot);
        let mut i = self.get(o + O_X0);
        for _ in 0..PACKET_CAP {
            if !Self::packet_ok(i) {
                break;
            }
            let p = Self::packet_off(i);
            let next = self.get(p + P_NEXT);
            self.put(p + P_NEXT, self.get(H_FREE_PACKET));
            self.put(H_FREE_PACKET, i);
            i = next;
        }
        self.put(o + O_X0, 0);
        self.put(o + O_X0 + 4, 0);
        self.put(o + O_X1, 0);
    }

    /// Free packets in the pool (for tests).
    pub fn free_packets(&self) -> usize {
        let _g = self.lock();
        let mut n = 0;
        let mut i = self.get(H_FREE_PACKET);
        while Self::packet_ok(i) && n < PACKET_CAP {
            n += 1;
            i = self.get(Self::packet_off(i) + P_NEXT);
        }
        n
    }

    /// This member's association entry for port `id`, allocated on first
    /// use (a thread of this member associates with the port).
    pub fn assoc_entry(&self, _g: &Guard<'_>, id: ObjId) -> Result<u32, SyncError> {
        self.valid(id).ok_or(SyncError::Invalid)?;
        let mut free = None;
        for e in 0..self.used(T_ASSOCS) {
            let a = ASSOCS + e * ASSOC_SIZE;
            if self.get(a + A_STATE) == FREE {
                free = free.or(Some(e));
            } else if self.get(a + A_PORT) == id.slot && self.get(a + A_MEMBER) == self.member {
                return Ok(e as u32);
            }
        }
        // None in the part that was ever used: the first one past it.
        let next = || Some(self.used(T_ASSOCS)).filter(|&e| e < ASSOC_CAP);
        let e = free.or_else(next).ok_or(SyncError::Resources)?;
        self.raise(T_ASSOCS, e);
        let a = ASSOCS + e * ASSOC_SIZE;
        self.put(a + A_PORT, id.slot);
        self.put(a + A_MEMBER, self.member);
        self.w32(a + A_COUNT).store(0, Ordering::SeqCst);
        self.put(a + A_STATE, LIVE);
        Ok(e as u32)
    }

    /// A thread of this member starts (`+1`) or stops (`-1`) counting as
    /// active on the port of association entry `e`. Atomic only: callable
    /// under an engine lock, without the arena lock (D277). A decrement that
    /// lets a packet go pokes the most recent remover.
    pub fn active_add(&self, e: u32, delta: i32) {
        if e as usize >= ASSOC_CAP {
            return;
        }
        let a = ASSOCS + e as usize * ASSOC_SIZE;
        if self.get(a + A_STATE) == FREE {
            return;
        }
        let slot = self.get(a + A_PORT);
        if slot as usize >= OBJECT_CAP {
            return;
        }
        let port = self.obj_off(slot);
        let sat = |v: u32| {
            Some(if delta >= 0 { v.saturating_add(delta as u32) } else { v.saturating_sub(delta.unsigned_abs()) })
        };
        let _ = self.w32(a + A_COUNT).try_update(Ordering::SeqCst, Ordering::SeqCst, sat);
        let _ = self.w32(port + O_B).try_update(Ordering::SeqCst, Ordering::SeqCst, sat);
        if delta < 0 {
            self.release_removers(slot);
        }
    }

    /// Register waiter slot `w` as a remover of port `id` (LIFO: the newest
    /// registration is released first).
    pub fn register_remover(&self, _g: &Guard<'_>, w: u32, id: ObjId) {
        let seq = self.w32(H_SEQ).fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        let off = self.waiter_off(w);
        self.w32(off + W_SEQ).store(seq, Ordering::SeqCst);
        self.w32(off + W_PORT).store(id.slot + 1, Ordering::SeqCst);
    }

    /// Poke the most recent remover of port `slot` if the port has packets
    /// and allows another active thread. Reads without the lock: a poke is
    /// only a hint, and the remover checks again under the lock.
    fn release_removers(&self, slot: u32) {
        let o = self.obj_off(slot);
        if self.get(o + O_X1) == 0 || self.w32(o + O_B).load(Ordering::SeqCst) >= self.get(o + O_A) {
            return;
        }
        let mut best: Option<(u32, u32)> = None;
        for w in 0..self.used(T_WAITERS) as u32 {
            let off = self.waiter_off(w);
            if self.w32(off + W_PORT).load(Ordering::SeqCst) == slot + 1 && self.get(off + W_STATE) != FREE {
                let seq = self.w32(off + W_SEQ).load(Ordering::SeqCst);
                if best.is_none_or(|(s, _)| seq.wrapping_sub(s) as i32 > 0) {
                    best = Some((seq, w));
                }
            }
        }
        if let Some((_, w)) = best {
            self.poke(w);
        }
    }

    /// A remover left without a packet: the next most recent may take one.
    pub fn remover_left(&self, _g: &Guard<'_>, id: ObjId) {
        self.release_removers(id.slot);
    }

    /// `member` holds a handle to port `id`.
    pub fn add_handle(&self, _g: &Guard<'_>, id: ObjId, member: u32) {
        if let Some(o) = self.valid(id) {
            self.bit_set(o + O_HANDLES, member);
        }
    }

    /// This member's last handle to port `id` closed; the port closes when
    /// no member holds one (D277).
    pub fn close_port_handle(&self, id: ObjId) {
        let g = self.lock();
        if self.valid(id).is_some() {
            self.drop_handle_bit(&g, id.slot, self.member);
        }
    }

    /// Member `member` no longer holds a handle to port `id` (tests, and
    /// the sweep's own path).
    pub fn close_port_handle_with(&self, g: &Guard<'_>, id: ObjId, member: u32) {
        if self.valid(id).is_some() {
            self.drop_handle_bit(g, id.slot, member);
        }
    }

    fn drop_handle_bit(&self, g: &Guard<'_>, slot: u32, member: u32) {
        let o = self.obj_off(slot);
        if self.bit_test(o + O_HANDLES, member) && self.bit_clear(o + O_HANDLES, member) && self.get(o + O_C) == 0 {
            self.put(o + O_C, 1);
            self.discard_packets(g, slot);
            self.poke_object(g, slot);
            for w in 0..self.used(T_WAITERS) as u32 {
                let off = self.waiter_off(w);
                if self.get(off + W_STATE) != FREE && self.w32(off + W_PORT).load(Ordering::SeqCst) == slot + 1 {
                    self.poke(w);
                }
            }
        }
    }

    // ----- names (D273) -----

    /// The family object named `name` (a full NT name), with a reference
    /// for this member. `case_insensitive` compares upcased units.
    pub fn find_name(&self, g: &Guard<'_>, name: &[u16], case_insensitive: bool) -> Option<ObjId> {
        let id = self.lookup_name(g, name, case_insensitive)?;
        self.add_ref(g, id, self.member).then_some(id)
    }

    /// The family object named `name`, without taking a reference.
    pub fn lookup_name(&self, _g: &Guard<'_>, name: &[u16], case_insensitive: bool) -> Option<ObjId> {
        if name.len() > NAME_UNITS {
            return None;
        }
        let hash = name_hash(name);
        for n in 0..self.used(T_NAMES) as u32 {
            let off = self.name_off(n);
            if self.get(off + N_STATE) == FREE
                || self.get(off + N_HASH) != hash
                || self.get(off + N_LEN) as usize != name.len()
            {
                continue;
            }
            let same = name.iter().enumerate().all(|(i, &u)| {
                let v = self.unit(off, i);
                if case_insensitive { rtl::case::upcase(u) == rtl::case::upcase(v) } else { u == v }
            });
            if !same {
                continue;
            }
            let id = ObjId { slot: self.get(off + N_OBJECT), generation: self.get(off + N_GEN) };
            if self.valid(id).is_some() {
                return Some(id);
            }
        }
        None
    }

    fn unit(&self, off: usize, i: usize) -> u16 {
        let w = self.get(off + N_UNITS + (i & !1) * 2);
        if i.is_multiple_of(2) { w as u16 } else { (w >> 16) as u16 }
    }

    /// Enter `name` for `id` in the catalog. `STATUS_INSUFFICIENT_RESOURCES`
    /// for a name that does not fit or a full catalog (D273).
    pub fn insert_name(&self, _g: &Guard<'_>, name: &[u16], id: ObjId) -> Result<(), NtStatus> {
        if name.len() > NAME_UNITS {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let o = self.valid(id).ok_or(NtStatus::INVALID_HANDLE)?;
        if self.get(o + O_NAME) != 0 {
            // Named already (a second export of a named object).
            return Ok(());
        }
        let n = (0..NAME_CAP as u32)
            .find(|&n| self.get(self.name_off(n) + N_STATE) == FREE)
            .ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        let off = self.name_off(n);
        self.raise(T_NAMES, n as usize);
        for (i, pair) in name.chunks(2).enumerate() {
            let w = pair[0] as u32 | (pair.get(1).copied().unwrap_or(0) as u32) << 16;
            self.put(off + N_UNITS + 4 * i, w);
        }
        self.put(off + N_LEN, name.len() as u32);
        self.put(off + N_HASH, name_hash(name));
        self.put(off + N_OBJECT, id.slot);
        self.put(off + N_GEN, id.generation);
        self.put(off + N_STATE, LIVE);
        self.put(o + O_NAME, n + 1);
        Ok(())
    }

    /// [`insert_name`](Self::insert_name) for the event `id` that stands for
    /// something else than an event: `mark`, not 0, says for what, and `text`
    /// is kept with the name, both together at most [`NAME_UNITS`] (D1300).
    pub fn insert_marked(
        &self,
        g: &Guard<'_>,
        name: &[u16],
        id: ObjId,
        mark: u64,
        text: &[u16],
    ) -> Result<(), NtStatus> {
        if name.len() + text.len() > NAME_UNITS {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        self.insert_name(g, name, id)?;
        let o = self.valid(id).ok_or(NtStatus::INVALID_HANDLE)?;
        self.w64(o + O_X0).store(mark, Ordering::Relaxed);
        self.w64(o + O_X1).store(text.len() as u64, Ordering::Relaxed);
        let entry = self.name_off(self.get(o + O_NAME) - 1);
        for (i, &u) in (name.len()..).zip(text) {
            let at = entry + N_UNITS + (i & !1) * 2;
            let (w, u) = (self.get(at), u32::from(u));
            self.put(at, if i.is_multiple_of(2) { w & 0xFFFF_0000 | u } else { w & 0xFFFF | u << 16 });
        }
        Ok(())
    }

    /// What the event `id` stands for: 0 for itself.
    pub fn mark(&self, _g: &Guard<'_>, id: ObjId) -> u64 {
        match self.valid(id) {
            // A timer is an event too, with a use of its own for the word.
            Some(o) if self.get(o + O_KIND) == ObjKind::Event as u32 && self.get(o + O_FLAGS) & TF_TIMER == 0 => {
                self.w64(o + O_X0).load(Ordering::Relaxed)
            }
            _ => 0,
        }
    }

    /// The name of `id` as it was given, and the text kept with it.
    pub fn name_and_text(&self, g: &Guard<'_>, id: ObjId) -> (Vec<u16>, Vec<u16>) {
        let Some(o) = self.valid(id) else { return Default::default() };
        let n = self.get(o + O_NAME) as usize;
        if n == 0 || n > NAME_CAP {
            return Default::default();
        }
        let off = self.name_off(n as u32 - 1);
        let len = (self.get(off + N_LEN) as usize).min(NAME_UNITS);
        let extra = if self.mark(g, id) == 0 { 0 } else { self.w64(o + O_X1).load(Ordering::Relaxed) as usize };
        let units = |r: std::ops::Range<usize>| r.map(|i| self.unit(off, i)).collect();
        (units(0..len), units(len..len.saturating_add(extra).min(NAME_UNITS)))
    }

    /// The object named `name` with this `mark` stays, but no name finds it
    /// any more (D1300).
    pub fn remove_marked(&self, g: &Guard<'_>, name: &[u16], mark: u64) {
        let there = self.lookup_name(g, name, false).filter(|&id| self.mark(g, id) == mark);
        let Some(o) = there.and_then(|id| self.valid(id)) else { return };
        let n = self.get(o + O_NAME);
        if n != 0 && n as usize <= NAME_CAP {
            self.put(self.name_off(n - 1) + N_STATE, FREE);
        }
        self.put(o + O_NAME, 0);
    }
}

mod debug;
pub use debug::DebuggerPlace;

#[cfg(test)]
mod tests;
