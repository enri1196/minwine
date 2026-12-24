//! The console object (M9 Task 40 slices 2 to 4, D650 to D653, D658,
//! D660): the console record every attached process maps, console
//! handles, the console names, the input side (the terminal's state, the
//! input queue, reads and waits), the output side and its shadow screen
//! buffers ([`output`], [`screen`]), and the operations of
//! `MinwineConsole` (`nt_types::console`).
//!
//! **The guest side.** kernelbase's console calls reach this module through
//! the private call `MinwineConsole` (syscall 154, broker class), one
//! operation per call (`nt_types::console::op`, `input_op`, `output_op`);
//! reads and writes of a console handle are also ordinary
//! `NtReadFile`/`NtWriteFile` calls. A private call rather than
//! `NtDeviceIoControlFile` on `\Device\ConDrv`: most console calls name no
//! handle (code pages, title), and Windows' own `IOCTL_CONDRV_*` protocol
//! is undocumented. The guest side stays a copy of arguments.
//!
//! **The record** (D651 item 1). A console's state lives in one memfd that
//! every attached process maps `MAP_SHARED`, under one process-shared
//! robust mutex, as the family arena does (D272). It outlives any one
//! process: each holds the memfd and a descriptor of the console's TTY,
//! and a child gets both through its bootstrap. Layout ([`RecordLayout`],
//! D702; little-endian words, offsets in bytes):
//!
//! | offset | field |
//! |---|---|
//! | 0 | magic `MWCONSL1` |
//! | 8 | version ([`VERSION`]) |
//! | 12 | record size ([`RECORD_SIZE`]) |
//! | 64 | the mutex (`pthread_mutex_t`) |
//! | 128.. | the input mode, the active screen buffer, code pages, the output side's owner flag, the terminal's SGR state, the cursor-known flag, the input side's owner flag, the next attach sequence number, a new console's flags (pending title, owned PTY), the terminal's last known size, title lengths, termios saved and owner, attached count |
//! | 196.. | the input queue's head and length, the Ctrl-C count, parked cursor reports, the VT parser's pending bytes (D652) |
//! | 320 | the saved termios (64 bytes) |
//! | 512 | the attached processes: [`MAX_LISTED`] pairs (Windows id, host id) |
//! | 2560 | their start times (`u64` clock ticks), [`MAX_LISTED`] |
//! | 4608 | their console process groups (`u32`), [`MAX_LISTED`] (D654 item 3) |
//! | 5632 | their pending control events (`u32`, bit `1 << event`; a futex word), [`MAX_LISTED`] (D654 item 4) |
//! | 6656 | their attach sequence numbers (`u32`), [`MAX_LISTED`] (D655 item 3) |
//! | 8192 | the title, [`MAX_TITLE`] UTF-16 units |
//! | 8192 + 65536 | the original title, [`MAX_TITLE`] units |
//! | 8192 + 131072 | the input queue: [`QUEUE_CAP`] `INPUT_RECORD`s (20 bytes) |
//! | 221184 | [`MAX_SCREENS`] screen-buffer slots of 256 bytes (D653 item 3: mode, size, window, cursor, attribute, the VT parser's and an A write's carried state) |
//! | 225280 | their cells: [`MAX_CELLS`] words (`u16` character, `u16` attribute) per slot |
//!
//! The cells take most of the record (64 MiB of address space) but the
//! memfd is sparse: only the pages a buffer of its size uses are ever
//! touched.
//! A title longer than [`MAX_TITLE`] units is cut to it (minwine's choice;
//! Windows documents a title "less than 64K" bytes). More than
//! [`MAX_LISTED`] attached processes are counted but not listed.
//!
//! **The terminal's state** (D652 item 1). Nothing changes the terminal
//! until a process first uses console input ([`Console::take_input`]):
//! then the termios is saved once in the record and the input side is
//! made raw (`Termios::raw_input`). Each process that did so arms its
//! fatal paths (the fatal-signal `_exit` and the panic hook) to put the
//! saved state back (`sys::tty::arm_restore`), and the last process to
//! detach (exit, or drop its NT layer) restores it. A process that died
//! without detaching is pruned from the attached list (its host id and
//! start time no longer name a live process). Another process that finds
//! the terminal cooked again makes it raw again at its next input call.
//!
//! **Input** ([`input`], D652 items 2 to 4): the VT parser ([`vt`]) turns
//! the terminal's bytes into `INPUT_RECORD`s in the record's queue, under
//! the record's lock, in whichever attached process reads. Reads block
//! without the NT-layer lock as pending requests (D255) that
//! `CancelSynchronousIo`/`CancelIoEx` reach. A short read's remainder
//! belongs to the handle object ([`ConsoleHandle::remainder`]): in-process
//! duplicates share it; a fresh `CONIN$` open and a child's inherited copy
//! are other objects (r3 `pending-*`, D660).
//!
//! **Control events** (D654): each listed process has a console process
//! group and a word of pending events in the record. A process raises an
//! event ([`Console::raise`]) by setting the bit in the target processes'
//! words and waking each word's futex; the runtime's control watcher of
//! each process waits on its own word ([`Console::take_events`]) and
//! starts a guest thread at kernelbase's `CtrlRoutine` for each event. A
//! dead or free slot's events are dropped: its word is cleared when the
//! slot is freed or taken again.

use std::collections::HashSet;
use std::io::Write;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::abi::{ConsoleCursorInfo, ConsoleScreenBufferInfoEx, Coord, InputRecord, Plain};
use nt_types::console::{
    self as con, AllocReply, AllocRequest, AttachRequest, GenerateRequest, MAX_TITLE, SetCpRequest, WindowInfoRequest,
    mode, op,
};
use nt_types::file::access as acc;
use nt_types::{Handle, NtStatus};
use sys::shm::SharedMap;

use crate::handles::{Access, Entry, Object};
use crate::{CallCtx, NtLayer};

pub mod input;
pub mod output;
pub mod pseudo;
pub mod screen;
pub mod vt;

/// What opens a terminal for a new console when the user named one
/// (`--new-console-terminal`, D655 item 2): a PTY slave whose master the
/// named terminal relays, or `None` when it could not be started (the
/// console is then headless). The runtime makes it.
#[derive(Clone)]
pub struct TerminalLauncher(pub Arc<dyn Fn() -> Option<OwnedFd> + Send + Sync>);

impl std::fmt::Debug for TerminalLauncher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TerminalLauncher")
    }
}

/// `MWCONSL1`.
pub const MAGIC: [u8; 8] = *b"MWCONSL1";
/// The record's layout version; a child refuses another (2 since D652's
/// input queue, parser state and attached start times; 3 since D653's
/// screen buffers; 4 since D654's process groups, pending control events
/// and input-owner flag; 5 since D655's attach order and pending title).
pub const VERSION: u32 = 5;
/// The most attached processes the record lists.
pub const MAX_LISTED: usize = 256;
/// The most records the input queue holds (D652 item 2).
pub const QUEUE_CAP: usize = 4096;

nt_types::abi_struct! {
    #[layout(size = 512, no_padding)]
    /// The record's head (D651 item 1, D702): its identity, its lock and
    /// the console's words. Every field is reached through `SharedMap`'s
    /// atomic word accessors at its `offset_of!` ([`at`]), never as a Rust
    /// value or reference over the mapping.
    #[repr(C)]
    struct RecordHeader {
        /// [`MAGIC`], stored last by the creator (release), loaded first by
        /// an attaching process (acquire).
        magic: u64 = 0,
        /// [`VERSION`].
        version: u32 = 8,
        /// [`RECORD_SIZE`].
        size: u32 = 12,
        _r0: [u8; 48] = 16,
        /// `sys::shm`'s process-shared robust mutex (a `pthread_mutex_t`).
        lock: [u8; 64] = 64,
        input_mode: u32 = 128,
        /// The active screen buffer's slot (D653 item 4).
        active: u32 = 132,
        input_cp: u32 = 136,
        output_cp: u32 = 140,
        /// minwine owns the terminal's output side (`OPOST` cleared, D653
        /// item 2).
        output_owned: u32 = 144,
        /// The terminal's SGR state as an attribute, and the main screen's
        /// while the alternate screen is shown (D653 items 3 and 4).
        term_attr: u32 = 148,
        term_attr_main: u32 = 152,
        /// The active buffer's cursor matches the terminal's: a console on a
        /// user's terminal starts without it (D653 item 3).
        cursor_known: u32 = 156,
        /// minwine owns the terminal's input side (`ISIG` off, D652 item 1):
        /// a Ctrl-C reaches it as a byte only, so the console watchers read
        /// the terminal for it while nothing else does (D654 item 3).
        input_owned: u32 = 160,
        /// The next attach sequence number (D655 item 3: the process list is
        /// newest first).
        seq_next: u32 = 164,
        /// A new console's flags ([`new_flag`], D655).
        new_flags: u32 = 168,
        /// The terminal's last known size, packed (columns low, rows high).
        terminal: u32 = 172,
        title_len: u32 = 176,
        original_len: u32 = 180,
        termios_saved: u32 = 184,
        termios_owner: u32 = 188,
        attached_count: u32 = 192,
        /// The input queue's first record and length (D652 item 2).
        queue_head: u32 = 196,
        queue_len: u32 = 200,
        /// Ctrl-C presses with processed input (a line read they end).
        ctrl_c: u32 = 204,
        /// Cursor position reports parked for D653: how many came, the last
        /// (row low, column high).
        cpr_count: u32 = 208,
        cpr_last: u32 = 212,
        /// The parser's pending bytes: count, when the first came, the
        /// bytes ([`vt::MAX_PENDING`] of them used).
        parser_len: u32 = 216,
        /// The records queued ahead of the last Ctrl-C: they were typed before
        /// it, into the line it ends.
        ctrl_c_ahead: u32 = 220,
        parser_since: u64 = 224,
        parser_buf: [u8; 88] = 232,
        /// The saved termios (`sys::tty::TERMIOS_SIZE` bytes used).
        termios: [u8; 64] = 320,
        _r1: [u8; 128] = 384,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// A listed process's ids: Windows id, host id (0: a free entry).
    #[repr(C)]
    struct ListedIds {
        windows_id: u32 = 0,
        host_id: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 67_334_144, no_padding)]
    /// The whole record (D651 item 1, D702), as every attached process maps
    /// it: the head, the attached processes' lists, the titles, the input
    /// queue, the screen buffers' slots and their cells. Never a Rust value
    /// or reference: its offsets ([`at`]) address `SharedMap`'s atomic words.
    /// A different offset needs a new [`VERSION`] (D688 rule 11).
    #[repr(C)]
    struct RecordLayout {
        header: RecordHeader = 0,
        /// [`MAX_LISTED`] processes' ids.
        attached: [ListedIds; MAX_LISTED] = 512,
        /// Each listed process's start time in clock ticks: with the host
        /// id, an identity a reused pid does not match.
        starts: [u64; MAX_LISTED] = 2560,
        /// Each listed process's console process group (D654 item 3): the
        /// Windows id of the group's leader, a process created with
        /// `CREATE_NEW_PROCESS_GROUP`, or 0 for the console's first process
        /// and those that inherit its group.
        groups: [u32; MAX_LISTED] = 4608,
        /// Each listed process's pending control events, bit `1 << event`
        /// ([`events`]); a futex word its control watcher waits on (D654
        /// item 4).
        events: [u32; MAX_LISTED] = 5632,
        /// Each listed process's attach sequence number (D655 item 3).
        seqs: [u32; MAX_LISTED] = 6656,
        _r0: [u8; 512] = 7680,
        /// The title, [`MAX_TITLE`] UTF-16 units and room for one more.
        title: [u16; MAX_TITLE + 1] = 8192,
        original: [u16; MAX_TITLE + 1] = 73728,
        /// The input queue, a ring of [`QUEUE_CAP`] records.
        queue: [InputRecord; QUEUE_CAP] = 139_264,
        screens: [Slot; MAX_SCREENS] = 221_184,
        _r1: [u8; 2048] = 223_232,
        /// Each slot's cells, page-aligned so that the memfd stays sparse.
        cells: [[u32; MAX_CELLS]; MAX_SCREENS] = 225_280,
    }
}

/// The record's offsets, from [`RecordLayout`]'s fields.
mod at {
    use core::mem::{offset_of, size_of};

    use super::{ListedIds, RecordLayout as R};

    pub const MAGIC: usize = offset_of!(R, header.magic);
    pub const VERSION: usize = offset_of!(R, header.version);
    pub const SIZE: usize = offset_of!(R, header.size);
    pub const LOCK: usize = offset_of!(R, header.lock);
    pub const INPUT_MODE: usize = offset_of!(R, header.input_mode);
    pub const ACTIVE: usize = offset_of!(R, header.active);
    pub const INPUT_CP: usize = offset_of!(R, header.input_cp);
    pub const OUTPUT_CP: usize = offset_of!(R, header.output_cp);
    pub const OUTPUT_OWNED: usize = offset_of!(R, header.output_owned);
    pub const TERM_ATTR: usize = offset_of!(R, header.term_attr);
    pub const TERM_ATTR_MAIN: usize = offset_of!(R, header.term_attr_main);
    pub const CURSOR_KNOWN: usize = offset_of!(R, header.cursor_known);
    pub const INPUT_OWNED: usize = offset_of!(R, header.input_owned);
    pub const SEQ_NEXT: usize = offset_of!(R, header.seq_next);
    pub const NEW_FLAGS: usize = offset_of!(R, header.new_flags);
    pub const TERMINAL: usize = offset_of!(R, header.terminal);
    pub const TITLE_LEN: usize = offset_of!(R, header.title_len);
    pub const ORIGINAL_LEN: usize = offset_of!(R, header.original_len);
    pub const TERMIOS_SAVED: usize = offset_of!(R, header.termios_saved);
    pub const TERMIOS_OWNER: usize = offset_of!(R, header.termios_owner);
    pub const ATTACHED_COUNT: usize = offset_of!(R, header.attached_count);
    pub const QUEUE_HEAD: usize = offset_of!(R, header.queue_head);
    pub const QUEUE_LEN: usize = offset_of!(R, header.queue_len);
    pub const CTRL_C: usize = offset_of!(R, header.ctrl_c);
    pub const CPR_COUNT: usize = offset_of!(R, header.cpr_count);
    pub const CPR_LAST: usize = offset_of!(R, header.cpr_last);
    pub const PARSER_LEN: usize = offset_of!(R, header.parser_len);
    pub const CTRL_C_AHEAD: usize = offset_of!(R, header.ctrl_c_ahead);
    pub const PARSER_SINCE: usize = offset_of!(R, header.parser_since);
    pub const PARSER_BUF: usize = offset_of!(R, header.parser_buf);
    pub const TERMIOS: usize = offset_of!(R, header.termios);
    pub const TITLE: usize = offset_of!(R, title);
    pub const ORIGINAL: usize = offset_of!(R, original);
    pub const QUEUE: usize = offset_of!(R, queue);
    pub const SCREENS: usize = offset_of!(R, screens);
    pub const CELLS: usize = offset_of!(R, cells);

    /// Listed process `i`'s Windows id.
    pub const fn windows_id(i: usize) -> usize {
        offset_of!(R, attached) + size_of::<ListedIds>() * i + offset_of!(ListedIds, windows_id)
    }

    /// Listed process `i`'s host id (0: the entry is free).
    pub const fn host_id(i: usize) -> usize {
        offset_of!(R, attached) + size_of::<ListedIds>() * i + offset_of!(ListedIds, host_id)
    }

    /// Listed process `i`'s start time (`u64`).
    pub const fn start(i: usize) -> usize {
        offset_of!(R, starts) + size_of::<u64>() * i
    }

    /// Listed process `i`'s console process group.
    pub const fn group(i: usize) -> usize {
        offset_of!(R, groups) + size_of::<u32>() * i
    }

    /// Listed process `i`'s pending-events word.
    pub const fn events(i: usize) -> usize {
        offset_of!(R, events) + size_of::<u32>() * i
    }

    /// Listed process `i`'s attach sequence number.
    pub const fn seq(i: usize) -> usize {
        offset_of!(R, seqs) + size_of::<u32>() * i
    }
}

/// [`at::NEW_FLAGS`] (D655).
mod new_flag {
    /// The titles wait for the first process to attach (a pseudoconsole's
    /// record, made before its first client, item 4).
    pub const TITLE_PENDING: u32 = 0x1;
    /// Its terminal is a PTY minwine owns (a pseudoconsole, a launched
    /// terminal): both sides are minwine's for good, its last process does
    /// not give them back.
    pub const OWNED_TTY: u32 = 0x2;
}

nt_types::abi_struct! {
    #[layout(size = 256, no_padding)]
    /// A screen buffer's slot (D653 item 3, D702): its state beside its
    /// cells. Slot 0 is the console's first buffer, which never goes. Its
    /// fields are words of the record ([`slot`]).
    #[repr(C)]
    struct Slot {
        /// [`flag`] bits.
        flags: u32 = 0,
        /// Handle objects naming it, in every attached process.
        refs: u32 = 4,
        mode: u32 = 8,
        /// `COORD`s packed: X low, Y high.
        buffer: u32 = 12,
        window_lt: u32 = 16,
        window_rb: u32 = 20,
        cursor: u32 = 24,
        cursor_size: u32 = 28,
        cursor_visible: u32 = 32,
        attributes: u32 = 36,
        /// `DECSC`'s cursor and attribute.
        saved_cursor: u32 = 40,
        saved_attr: u32 = 44,
        /// An A write's unfinished character (D653 item 1): count, bytes.
        carry_len: u32 = 48,
        carry: [u8; 4] = 52,
        /// The VT parser: state, units kept, the units.
        vt_state: u32 = 56,
        vt_len: u32 = 60,
        /// The row the grid's row 0 is stored in (a whole-buffer scroll turns
        /// the rows instead of moving them).
        top: u32 = 64,
        vt_buf: [u16; screen::VT_MAX] = 68,
        _r0: [u8; 60] = 196,
    }
}

/// A slot's field offsets, from [`Slot`].
mod slot {
    use core::mem::{offset_of, size_of};

    use super::Slot as S;

    pub const SIZE: usize = size_of::<S>();
    pub const FLAGS: usize = offset_of!(S, flags);
    pub const REFS: usize = offset_of!(S, refs);
    pub const MODE: usize = offset_of!(S, mode);
    pub const BUFFER: usize = offset_of!(S, buffer);
    pub const WINDOW_LT: usize = offset_of!(S, window_lt);
    pub const WINDOW_RB: usize = offset_of!(S, window_rb);
    pub const CURSOR: usize = offset_of!(S, cursor);
    pub const CURSOR_SIZE: usize = offset_of!(S, cursor_size);
    pub const CURSOR_VISIBLE: usize = offset_of!(S, cursor_visible);
    pub const ATTRIBUTES: usize = offset_of!(S, attributes);
    pub const SAVED_CURSOR: usize = offset_of!(S, saved_cursor);
    pub const SAVED_ATTR: usize = offset_of!(S, saved_attr);
    pub const CARRY_LEN: usize = offset_of!(S, carry_len);
    pub const CARRY: usize = offset_of!(S, carry);
    pub const VT_STATE: usize = offset_of!(S, vt_state);
    pub const VT_LEN: usize = offset_of!(S, vt_len);
    pub const TOP: usize = offset_of!(S, top);
    pub const VT_BUF: usize = offset_of!(S, vt_buf);
}

/// [`slot::FLAGS`].
mod flag {
    pub const IN_USE: u32 = 0x1;
    pub const PENDING_WRAP: u32 = 0x2;
    pub const SAVED: u32 = 0x4;
    /// Its cells changed while it was not active: shown again when it is.
    pub const DIRTY: u32 = 0x8;
}

/// The most screen buffers a console holds at once (D653 item 4); a
/// `CreateConsoleScreenBuffer` past it fails with `STATUS_NO_MEMORY`.
pub const MAX_SCREENS: usize = 8;
/// The most cells a screen buffer holds (8 MiB of the record each, only
/// the cells used are ever touched): `SetConsoleScreenBufferSize` past it
/// fails with `STATUS_NO_MEMORY` (`ERROR_NOT_ENOUGH_MEMORY`), and a
/// terminal larger than it gives a buffer of fewer rows (D653 item 3).
pub const MAX_CELLS: usize = 1 << 21;

/// A listed process's pending-events word (D654 item 4).
pub mod events {
    /// The events' bits, `1 << event`, `CTRL_C_EVENT` (0) to
    /// `CTRL_SHUTDOWN_EVENT` (6).
    pub const MASK: u32 = 0x7F;
    /// No event: wakes the process's control watcher (a `CtrlRoutine`
    /// registered, the process detaching).
    pub const WAKE: u32 = 1 << 31;

    /// The bit of `event`, 0 for an event past [`MASK`].
    pub const fn bit(event: u32) -> u32 {
        if event < 7 { 1 << event } else { 0 }
    }
}

/// The record's size in bytes.
pub const RECORD_SIZE: usize = core::mem::size_of::<RecordLayout>();

// What the head embeds fits its field (D688 rule 11): sys's mutex, the
// parser's bytes and the termios.
const _: () = assert!(at::LOCK + sys::shm::MUTEX_SIZE <= at::INPUT_MODE);
const _: () = assert!(at::PARSER_BUF + vt::MAX_PENDING <= at::TERMIOS);
const _: () = assert!(at::TERMIOS + sys::tty::TERMIOS_SIZE <= core::mem::offset_of!(RecordHeader, _r1));
const _: () = assert!(at::CELLS.is_multiple_of(4096));
const _: () = assert!(RECORD_SIZE <= u32::MAX as usize);

/// The defaults of a new console (D651 items 4, 5, 7).
pub mod defaults {
    /// `ENABLE_PROCESSED_INPUT | LINE | ECHO | INSERT | QUICK_EDIT |
    /// EXTENDED_FLAGS | AUTO_POSITION` (`modes-default-*`).
    pub const INPUT_MODE: u32 = 0x1F7;
    /// `ENABLE_PROCESSED_OUTPUT | WRAP_AT_EOL | VIRTUAL_TERMINAL_PROCESSING`:
    /// minwine's terminal is a VT terminal, as a pseudoconsole's is.
    pub const OUTPUT_MODE: u32 = 0x7;
    /// `GetOEMCP()`'s value in minwine (D314).
    pub const CODE_PAGE: u32 = 437;
    /// A terminal that reports no size (0×0) is taken as 80×25, conhost's
    /// default buffer.
    pub const COLUMNS: u16 = 80;
    pub const ROWS: u16 = 25;
    /// `GetConsoleCursorInfo` (`size-cursor-info`).
    pub const CURSOR_SIZE: u32 = 25;
    /// Light grey on black (`size-csbi attr=0x7`).
    pub const ATTRIBUTES: u32 = 0x7;
    /// `size-csbiex popup=0xf5`.
    pub const POPUP_ATTRIBUTES: u16 = 0xF5;
    /// The console's documented default colour table, as r1 prints it
    /// (`size-csbiex colors=`).
    pub const COLOR_TABLE: [u32; 16] = [
        0x0C0C0C, 0xDA3700, 0x0EA113, 0xDD963A, 0x1F0FC5, 0x981788, 0x009CC1, 0xCCCCCC, 0x767676, 0xFF783B, 0x0CC616,
        0xD6D661, 0x5648E7, 0x9E00B4, 0xA5F1F9, 0xF2F2F2,
    ];
}

/// The code pages `SetConsoleCP` and `SetConsoleOutputCP` accept: those
/// minwine's `IsValidCodePage` accepts (kernelbase `string.rs`, D651
/// item 5). Keep the two lists equal.
pub const VALID_CODE_PAGES: [u32; 4] = [437, 1252, 20127, 65001];

/// Slot `i`'s offset.
const fn slot_off(i: usize) -> usize {
    at::SCREENS + slot::SIZE * i
}

/// Slot `i`'s cells' offset.
const fn cells_off(i: usize) -> usize {
    at::CELLS + core::mem::size_of::<[u32; MAX_CELLS]>() * i
}

fn pack(x: i16, y: i16) -> u32 {
    (x as u16 as u32) | (y as u16 as u32) << 16
}

fn unpack(v: u32) -> (i16, i16) {
    (v as u16 as i16, (v >> 16) as u16 as i16)
}

/// The shared record, as one process maps it.
#[derive(Debug)]
pub(crate) struct Record {
    fd: OwnedFd,
    map: SharedMap,
}

/// The record's lock, held.
pub(crate) struct Guard<'a>(&'a Record);

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.map.mutex_unlock(at::LOCK);
    }
}

impl Record {
    fn create() -> std::io::Result<Record> {
        let (fd, map) = SharedMap::create("minwine-console", RECORD_SIZE)?;
        map.mutex_init(at::LOCK)?;
        map.u32_at(at::VERSION).store(VERSION, Ordering::Relaxed);
        map.u32_at(at::SIZE).store(RECORD_SIZE as u32, Ordering::Relaxed);
        map.u64_at(at::MAGIC).store(u64::from_le_bytes(MAGIC), Ordering::Release);
        Ok(Record { fd, map })
    }

    fn attach(fd: OwnedFd) -> Result<Record, NtStatus> {
        let map = SharedMap::map(fd.as_fd(), RECORD_SIZE).map_err(|_| NtStatus::INVALID_PARAMETER)?;
        if map.u64_at(at::MAGIC).load(Ordering::Acquire) != u64::from_le_bytes(MAGIC)
            || map.u32_at(at::VERSION).load(Ordering::Relaxed) != VERSION
            || map.u32_at(at::SIZE).load(Ordering::Relaxed) != RECORD_SIZE as u32
        {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        Ok(Record { fd, map })
    }

    /// Take the lock. A holder that died leaves plain words: the record is
    /// made consistent as it is (a queue in the middle of a change keeps
    /// its bounds: [`Record::queue_len`] clamps them).
    pub(crate) fn lock(&self) -> Guard<'_> {
        if self.map.mutex_lock(at::LOCK).expect("the console lock is initialised") {
            self.map.mutex_consistent(at::LOCK).expect("the console lock is held");
        }
        Guard(self)
    }

    pub(crate) fn get(&self, _g: &Guard<'_>, off: usize) -> u32 {
        self.map.u32_at(off).load(Ordering::Relaxed)
    }

    pub(crate) fn set(&self, _g: &Guard<'_>, off: usize, v: u32) {
        self.map.u32_at(off).store(v, Ordering::Relaxed);
    }

    fn get64(&self, _g: &Guard<'_>, off: usize) -> u64 {
        self.map.u64_at(off).load(Ordering::Relaxed)
    }

    fn set64(&self, _g: &Guard<'_>, off: usize, v: u64) {
        self.map.u64_at(off).store(v, Ordering::Relaxed);
    }

    /// `n` bytes at `off` (a multiple of 4), through the words.
    fn bytes(&self, g: &Guard<'_>, off: usize, n: usize) -> Vec<u8> {
        (0..n).map(|i| self.get(g, off + 4 * (i / 4)).to_le_bytes()[i % 4]).collect()
    }

    fn set_bytes(&self, g: &Guard<'_>, off: usize, bytes: &[u8]) {
        for (i, w) in bytes.chunks(4).enumerate() {
            let mut b = [0u8; 4];
            b[..w.len()].copy_from_slice(w);
            self.set(g, off + 4 * i, u32::from_le_bytes(b));
        }
    }

    fn units(&self, g: &Guard<'_>, off: usize, n: usize) -> Vec<u16> {
        (0..n)
            .map(|i| {
                let w = self.get(g, off + 4 * (i / 2));
                if i % 2 == 0 { w as u16 } else { (w >> 16) as u16 }
            })
            .collect()
    }

    fn set_units(&self, g: &Guard<'_>, off: usize, units: &[u16]) {
        for (i, pair) in units.chunks(2).enumerate() {
            let w = pair[0] as u32 | (pair.get(1).copied().unwrap_or(0) as u32) << 16;
            self.set(g, off + 4 * i, w);
        }
    }

    fn title(&self, g: &Guard<'_>, original: bool) -> Vec<u16> {
        let (len, off) = if original { (at::ORIGINAL_LEN, at::ORIGINAL) } else { (at::TITLE_LEN, at::TITLE) };
        let n = (self.get(g, len) as usize).min(MAX_TITLE);
        self.units(g, off, n)
    }

    fn set_title(&self, g: &Guard<'_>, original: bool, units: &[u16]) {
        let (len, off) = if original { (at::ORIGINAL_LEN, at::ORIGINAL) } else { (at::TITLE_LEN, at::TITLE) };
        let units = &units[..units.len().min(MAX_TITLE)];
        self.set_units(g, off, units);
        self.set(g, len, units.len() as u32);
    }

    // ------------------------------------------------------------ the queue

    /// The records queued (D652 item 2).
    pub(crate) fn queue_len(&self, g: &Guard<'_>) -> usize {
        (self.get(g, at::QUEUE_LEN) as usize).min(QUEUE_CAP)
    }

    fn slot_off(&self, g: &Guard<'_>, i: usize) -> usize {
        let head = self.get(g, at::QUEUE_HEAD) as usize % QUEUE_CAP;
        at::QUEUE + InputRecord::SIZE * ((head + i) % QUEUE_CAP)
    }

    /// The `i`th record queued.
    pub(crate) fn queue_at(&self, g: &Guard<'_>, i: usize) -> InputRecord {
        let b = self.bytes(g, self.slot_off(g, i), InputRecord::SIZE);
        InputRecord::read_from(&b).expect("a record's bytes")
    }

    fn queue_put(&self, g: &Guard<'_>, i: usize, r: &InputRecord) {
        let off = self.slot_off(g, i);
        self.set_bytes(g, off, &r.bytes());
    }

    /// Queue `r`. A full queue drops its oldest key record first (D652
    /// item 2), or its oldest record if none is a key.
    pub(crate) fn queue_push(&self, g: &Guard<'_>, r: InputRecord) {
        let n = self.queue_len(g);
        if n == QUEUE_CAP {
            let oldest_key = (0..n).find(|&i| self.queue_at(g, i).as_key().is_some()).unwrap_or(0);
            self.queue_remove(g, oldest_key);
        }
        let n = self.queue_len(g);
        self.queue_put(g, n, &r);
        self.set(g, at::QUEUE_LEN, n as u32 + 1);
    }

    /// Drop the first `k` records.
    pub(crate) fn queue_pop(&self, g: &Guard<'_>, k: usize) {
        let n = self.queue_len(g);
        let k = k.min(n);
        let head = self.get(g, at::QUEUE_HEAD) as usize % QUEUE_CAP;
        self.set(g, at::QUEUE_HEAD, ((head + k) % QUEUE_CAP) as u32);
        self.set(g, at::QUEUE_LEN, (n - k) as u32);
    }

    /// Drop the `i`th record.
    fn queue_remove(&self, g: &Guard<'_>, i: usize) {
        let n = self.queue_len(g);
        for j in i..n.saturating_sub(1) {
            let next = self.queue_at(g, j + 1);
            self.queue_put(g, j, &next);
        }
        self.set(g, at::QUEUE_LEN, n.saturating_sub(1) as u32);
    }

    pub(crate) fn queue_clear(&self, g: &Guard<'_>) {
        self.set(g, at::QUEUE_HEAD, 0);
        self.set(g, at::QUEUE_LEN, 0);
    }

    /// The VT parser's state (D652 item 2).
    pub(crate) fn parser(&self, g: &Guard<'_>) -> vt::State {
        let n = (self.get(g, at::PARSER_LEN) as usize).min(vt::MAX_PENDING);
        vt::State { pending: self.bytes(g, at::PARSER_BUF, n), since: self.get64(g, at::PARSER_SINCE) }
    }

    pub(crate) fn set_parser(&self, g: &Guard<'_>, s: &vt::State) {
        let n = s.pending.len().min(vt::MAX_PENDING);
        self.set_bytes(g, at::PARSER_BUF, &s.pending[..n]);
        self.set(g, at::PARSER_LEN, n as u32);
        self.set64(g, at::PARSER_SINCE, s.since);
    }

    /// The word at `off` of the record (a cell, under the record's lock).
    pub(crate) fn word(&self, _g: &Guard<'_>, off: usize) -> &std::sync::atomic::AtomicU32 {
        self.map.u32_at(off)
    }

    /// Slot `i`'s field at `field`.
    pub(crate) fn slot_get(&self, g: &Guard<'_>, i: usize, field: usize) -> u32 {
        self.get(g, slot_off(i) + field)
    }

    pub(crate) fn slot_set(&self, g: &Guard<'_>, i: usize, field: usize, v: u32) {
        self.set(g, slot_off(i) + field, v);
    }

    /// Is slot `i` a screen buffer?
    pub(crate) fn slot_in_use(&self, g: &Guard<'_>, i: usize) -> bool {
        i < MAX_SCREENS && self.slot_get(g, i, slot::FLAGS) & flag::IN_USE != 0
    }

    /// A new screen buffer in slot `i` of `size` (D651 item 4, D658 item
    /// 4): mode 0x7, cursor 0,0 visible, attribute 0x7, blank cells, no
    /// handle yet.
    pub(crate) fn init_slot(&self, g: &Guard<'_>, i: usize, size: (i16, i16)) {
        for f in (0..slot::SIZE).step_by(4) {
            self.slot_set(g, i, f, 0);
        }
        self.slot_set(g, i, slot::FLAGS, flag::IN_USE);
        self.slot_set(g, i, slot::MODE, defaults::OUTPUT_MODE);
        self.slot_set(g, i, slot::CURSOR_SIZE, defaults::CURSOR_SIZE);
        self.slot_set(g, i, slot::CURSOR_VISIBLE, 1);
        self.slot_set(g, i, slot::ATTRIBUTES, defaults::ATTRIBUTES);
        // A size of 0×0 waits for the terminal's (`refresh_size`).
        if size.0 > 0 && size.1 > 0 {
            output::resize(self, g, i, size);
        }
    }

    /// Set `bits` in attached slot `i`'s pending events and wake its
    /// watcher (D654 item 4). The word is atomic: the watcher takes it
    /// without the lock.
    fn signal_events(&self, i: usize, bits: u32) {
        let w = self.map.u32_at(at::events(i));
        w.fetch_or(bits, Ordering::AcqRel);
        sys::shm::futex_wake(w, u32::MAX);
    }

    /// Free attached slot `i`: its process, start time, group and pending
    /// events go (D654 item 4: a dead slot's events are dropped).
    fn free_slot(&self, g: &Guard<'_>, i: usize) {
        self.set(g, at::windows_id(i), 0);
        self.set(g, at::host_id(i), 0);
        self.set64(g, at::start(i), 0);
        self.set(g, at::group(i), 0);
        self.set(g, at::events(i), 0);
        self.set(g, at::seq(i), 0);
    }

    /// The saved termios, if one is saved.
    fn saved_termios(&self, g: &Guard<'_>) -> Option<sys::tty::Termios> {
        if self.get(g, at::TERMIOS_SAVED) == 0 {
            return None;
        }
        let bytes = self.bytes(g, at::TERMIOS, sys::tty::TERMIOS_SIZE);
        Some(sys::tty::Termios::from_bytes(&bytes.try_into().expect("a termios's bytes")))
    }
}

/// A process's attachment to a console: the shared record and the
/// console's terminal. Dropped when the process detaches (its NT layer
/// goes): it leaves the attached list, and the last process to leave
/// restores the terminal's state ([`Console::detach`]).
///
/// A console has no terminal when it is headless (D655 item 2): a new
/// console nobody named a terminal for. Its output changes only the
/// shadow, its input comes only from `WriteConsoleInput`. A
/// pseudoconsole's creator holds its console without being attached to it
/// ([`Console::is_listed`] false, D655 item 4).
pub struct Console {
    pub(crate) record: Record,
    tty: Option<OwnedFd>,
    /// Attached: in the record's process list. A pseudoconsole's holder is
    /// not.
    listed: bool,
    /// The terminal device (`st_rdev`): which of the std descriptors are
    /// this console's terminal.
    device: Option<u64>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    /// This process in the attached list: (Windows id, host id).
    ids: (u32, u32),
    /// Its slot in the list, if it is listed: the terminal state's owner
    /// is named by slot (`TERMIOS_OWNER` is the slot plus 1).
    slot: Option<usize>,
    detached: AtomicBool,
    /// This process armed its fatal paths to restore the terminal.
    armed: AtomicBool,
    /// The layout `VkKeyScanW` answers from (D652 item 2): a terminal
    /// console has no compositor keymap, so the default layout, US, as a
    /// thread's layout is before one is reported (D407).
    pub(crate) layout: &'static keyboard::layout::Layout,
    /// The eventfds this process's console waiters sleep on beside the
    /// terminal; [`Console::wake_local`] signals them all.
    wakers: Mutex<Vec<Arc<OwnedFd>>>,
    /// The watcher thread's eventfd (also `SIGWINCH`'s, D652 item 4).
    watch_wake: Arc<OwnedFd>,
    watcher: std::sync::OnceLock<()>,
    /// A wait on an input handle happened: the watcher then looks every
    /// [`input::TICK`], else every [`input::IDLE_TICK`].
    waited: AtomicBool,
    /// Reads asked to cancel (`RequestId::to_raw`), until they end.
    cancels: Mutex<HashSet<u64>>,
    /// This process's console process group (D654 item 3).
    group: std::sync::atomic::AtomicU32,
    /// kernelbase's `CtrlRoutine`, once registered (D654 item 4); 0
    /// before.
    routine: AtomicU64,
}

impl std::fmt::Debug for Console {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Console").field("device", &self.device).field("ids", &self.ids).finish_non_exhaustive()
    }
}

impl Console {
    /// A new console over the terminal `tty`, with `original_title` (the
    /// image path the process was started with, D651 item 6), and process
    /// `pid` attached.
    /// It is the console's first process: its group is 0, no group's
    /// (D654 item 3).
    pub fn create(tty: OwnedFd, original_title: &[u16], pid: u32) -> std::io::Result<Console> {
        let record = Self::new_record(original_title, defaults::OUTPUT_MODE)?;
        let c = Self::with_record(record, Some(tty), pid, 0, true)?;
        {
            // A console on a user's terminal: until a call asks, the shadow
            // assumes D653's fallback start, column 0 of the last row
            // (D653 item 3); writes never ask.
            let g = c.record.lock();
            let (_, h) = unpack(c.record.slot_get(&g, 0, slot::BUFFER));
            c.record.slot_set(&g, 0, slot::CURSOR, pack(0, (h - 1).max(0)));
        }
        Ok(c)
    }

    /// Attach process `pid` to the console whose record is `record`, over
    /// its terminal `tty` (a child's bootstrap, D651 item 1), in console
    /// process group `group` (D654 item 3).
    pub fn attach(record: OwnedFd, tty: Option<OwnedFd>, pid: u32, group: u32) -> Result<Console, NtStatus> {
        let record = Record::attach(record)?;
        Self::with_record(record, tty, pid, group, true).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)
    }

    /// A new console (D655 item 2): `CREATE_NEW_CONSOLE`, `CREATE_NO_WINDOW`
    /// (`output_mode` 0x3), `AllocConsole`, or a pseudoconsole (`listed`
    /// false: its creator holds it without attaching, and its titles wait
    /// for its first process). Its terminal is `tty`, a PTY minwine owns
    /// (the input and output sides are minwine's from the start), or none:
    /// headless. It starts as conhost starts one ([`Console::start_pseudoconsole`]):
    /// blank, the cursor at 0,0, unless `inherit_cursor`
    /// (`PSEUDOCONSOLE_INHERIT_CURSOR`), which leaves the cursor to the
    /// first call that asks the terminal (D653 item 3).
    pub fn new_console(
        tty: Option<OwnedFd>,
        original_title: &[u16],
        pid: u32,
        output_mode: u32,
        listed: bool,
        inherit_cursor: bool,
    ) -> std::io::Result<Console> {
        let record = Self::new_record(original_title, output_mode)?;
        {
            let g = record.lock();
            let mut flags = if listed { 0 } else { new_flag::TITLE_PENDING };
            if tty.is_some() {
                flags |= new_flag::OWNED_TTY;
                record.set(&g, at::INPUT_OWNED, 1);
                record.set(&g, at::OUTPUT_OWNED, 1);
            }
            record.set(&g, at::NEW_FLAGS, flags);
        }
        let c = Self::with_record(record, tty, pid, 0, listed)?;
        if inherit_cursor {
            let g = c.record.lock();
            let (_, h) = unpack(c.record.slot_get(&g, 0, slot::BUFFER));
            c.record.slot_set(&g, 0, slot::CURSOR, pack(0, (h - 1).max(0)));
        } else {
            c.start_pseudoconsole();
        }
        Ok(c)
    }

    fn new_record(original_title: &[u16], output_mode: u32) -> std::io::Result<Record> {
        let record = Record::create()?;
        {
            let g = record.lock();
            record.set(&g, at::INPUT_MODE, defaults::INPUT_MODE);
            record.set(&g, at::INPUT_CP, defaults::CODE_PAGE);
            record.set(&g, at::OUTPUT_CP, defaults::CODE_PAGE);
            record.set(&g, at::TERM_ATTR, defaults::ATTRIBUTES);
            record.set(&g, at::ACTIVE, 0);
            // Slot 0, sized by the first `refresh_size`.
            record.init_slot(&g, 0, (0, 0));
            record.slot_set(&g, 0, slot::MODE, output_mode);
            record.set_title(&g, true, original_title);
            record.set_title(&g, false, original_title);
        }
        Ok(record)
    }

    fn with_record(
        record: Record,
        tty: Option<OwnedFd>,
        pid: u32,
        group: u32,
        listed: bool,
    ) -> std::io::Result<Console> {
        let writer: Box<dyn Write + Send> = match &tty {
            Some(t) => Box::new(std::fs::File::from(t.try_clone()?)),
            None => Box::new(std::io::sink()),
        };
        let device = tty.as_ref().and_then(|t| sys::tty::device_id(t.as_fd()));
        let host = sys::shm::host_pid();
        let start = sys::process::live_start_ticks(host as i32).unwrap_or(0);
        let mut c = Console {
            record,
            tty,
            listed,
            device,
            writer: Arc::new(Mutex::new(writer)),
            ids: (pid, host),
            slot: None,
            detached: AtomicBool::new(false),
            armed: AtomicBool::new(false),
            layout: keyboard::keymap::Keymap::us().layout,
            wakers: Mutex::new(Vec::new()),
            watch_wake: Arc::new(sys::notify::wake_eventfd()?),
            watcher: std::sync::OnceLock::new(),
            waited: AtomicBool::new(false),
            cancels: Mutex::new(HashSet::new()),
            group: std::sync::atomic::AtomicU32::new(group),
            routine: AtomicU64::new(0),
        };
        let slot = {
            let g = c.record.lock();
            c.prune(&g);
            c.refresh_size(&g);
            if listed {
                let n = c.record.get(&g, at::ATTACHED_COUNT);
                c.record.set(&g, at::ATTACHED_COUNT, n.saturating_add(1));
            }
            // A free slot has host id 0 (no process has it).
            let slot = (0..MAX_LISTED).filter(|_| listed).find(|&i| c.record.get(&g, at::host_id(i)) == 0);
            if let Some(i) = slot {
                c.record.set(&g, at::windows_id(i), c.ids.0);
                c.record.set(&g, at::host_id(i), c.ids.1);
                c.record.set64(&g, at::start(i), start);
                c.record.set(&g, at::group(i), group);
                // Events raised for the slot's last holder are not this
                // process's.
                c.record.set(&g, at::events(i), 0);
                let seq = c.record.get(&g, at::SEQ_NEXT).wrapping_add(1);
                c.record.set(&g, at::SEQ_NEXT, seq);
                c.record.set(&g, at::seq(i), seq);
            }
            slot
        };
        c.slot = slot;
        Ok(c)
    }

    /// Forget the listed processes that died without detaching: a slot
    /// whose host id and start time name no live process (D652 item 1).
    fn prune(&self, g: &Guard<'_>) {
        let r = &self.record;
        for i in 0..MAX_LISTED {
            let host = r.get(g, at::host_id(i));
            if host == 0 {
                continue;
            }
            let start = r.get64(g, at::start(i));
            if sys::process::live_start_ticks(host as i32) == Some(start) {
                continue;
            }
            r.free_slot(g, i);
            let n = r.get(g, at::ATTACHED_COUNT);
            r.set(g, at::ATTACHED_COUNT, n.saturating_sub(1));
        }
    }

    /// The record's memfd, for a child's bootstrap.
    pub fn record_fd(&self) -> BorrowedFd<'_> {
        self.record.fd.as_fd()
    }

    /// This process's descriptor of the console's terminal; `None` for a
    /// headless console (D655 item 2).
    pub fn tty(&self) -> Option<BorrowedFd<'_>> {
        self.tty.as_ref().map(|t| t.as_fd())
    }

    /// Is this process in the console's process list (attached), rather
    /// than a pseudoconsole's holder?
    pub fn is_listed(&self) -> bool {
        self.listed
    }

    /// The record's and the terminal's descriptor numbers in this process,
    /// for the family's member table (D655 item 3: `AttachConsole` reopens
    /// them through `/proc`).
    pub fn descriptor_numbers(&self) -> (u32, Option<u32>) {
        use std::os::fd::AsRawFd;
        (self.record.fd.as_raw_fd() as u32, self.tty.as_ref().map(|t| t.as_raw_fd() as u32))
    }

    /// The first process of a pseudoconsole's record names its titles: its
    /// image path, once (D651 item 6, D655 item 4).
    pub fn claim_title(&self, original_title: &[u16]) {
        let g = self.record.lock();
        let flags = self.record.get(&g, at::NEW_FLAGS);
        if flags & new_flag::TITLE_PENDING != 0 {
            self.record.set_title(&g, true, original_title);
            self.record.set_title(&g, false, original_title);
            self.record.set(&g, at::NEW_FLAGS, flags & !new_flag::TITLE_PENDING);
        }
    }

    /// Is `fd` this console's terminal?
    pub fn is_terminal(&self, fd: BorrowedFd<'_>) -> bool {
        sys::tty::isatty(fd) && self.device.is_some() && sys::tty::device_id(fd) == self.device
    }

    pub(crate) fn writer(&self) -> Arc<Mutex<Box<dyn Write + Send>>> {
        self.writer.clone()
    }

    /// Write `bytes` to the terminal (an echo); a terminal that refuses
    /// them fails nothing.
    pub(crate) fn write_terminal(&self, bytes: &[u8]) {
        let mut out = self.writer.lock().unwrap_or_else(|p| p.into_inner());
        let _ = out.write_all(bytes).and_then(|()| out.flush());
    }

    /// How many processes are attached, and the Windows ids of those
    /// listed, newest first (`GetConsoleProcessList`, D655 item 3). The
    /// dead are pruned first.
    pub fn processes(&self) -> (u32, Vec<u32>) {
        let g = self.record.lock();
        self.prune(&g);
        let mut listed: Vec<(u32, u32)> = (0..MAX_LISTED)
            .filter(|&i| self.record.get(&g, at::host_id(i)) != 0)
            .map(|i| (self.record.get(&g, at::seq(i)), self.record.get(&g, at::windows_id(i))))
            .collect();
        listed.sort_by_key(|&(seq, _)| std::cmp::Reverse(seq));
        (self.record.get(&g, at::ATTACHED_COUNT), listed.into_iter().map(|(_, id)| id).collect())
    }

    /// Has a process ever attached to the console (listed or not)?
    pub(crate) fn had_processes(&self) -> bool {
        let g = self.record.lock();
        self.record.get(&g, at::SEQ_NEXT) != 0
    }

    /// Save the terminal's state, unless it is saved already, and own it:
    /// what a process does before it first changes the terminal (D650
    /// item 1). Whether this call saved it.
    pub fn save_termios(&self) -> std::io::Result<bool> {
        let g = self.record.lock();
        self.save_locked(&g)
    }

    fn save_locked(&self, g: &Guard<'_>) -> std::io::Result<bool> {
        if self.record.get(g, at::TERMIOS_SAVED) != 0 {
            return Ok(false);
        }
        let tty = self.tty().ok_or_else(|| std::io::Error::other("a headless console"))?;
        let bytes = sys::tty::tcgetattr(tty)?.to_bytes();
        let mut padded = [0u8; 64];
        padded[..bytes.len()].copy_from_slice(&bytes);
        self.record.set_bytes(g, at::TERMIOS, &padded);
        self.record.set(g, at::TERMIOS_OWNER, self.slot.map_or(0, |s| s as u32 + 1));
        self.record.set(g, at::TERMIOS_SAVED, 1);
        Ok(true)
    }

    /// Take the terminal's input side (D652 item 1): on the first use of
    /// console input by any attached process the termios is saved in the
    /// record; whenever the terminal is not in raw input mode it is put
    /// there; this process's fatal paths are armed to restore the saved
    /// state. Best effort: a terminal that refuses leaves input cooked.
    pub fn take_input(&self) {
        let g = self.record.lock();
        self.take_input_locked(&g);
    }

    pub(crate) fn take_input_locked(&self, g: &Guard<'_>) {
        if self.detached.load(Ordering::Acquire) || self.save_locked(g).is_err() {
            return;
        }
        // The output side goes with it (D653 item 2).
        self.record.set(g, at::OUTPUT_OWNED, 1);
        self.record.set(g, at::INPUT_OWNED, 1);
        let Some(fd) = self.tty() else { return };
        if let Ok(now) = sys::tty::tcgetattr(fd) {
            let raw = now.raw_input().raw_output();
            let input_was_cooked = now.raw_input() != now;
            if raw != now && sys::tty::tcsetattr(fd, &raw).is_ok() && input_was_cooked {
                // The bytes the cooked terminal holds now went through its
                // line discipline: a `LF` there was Return when the saved
                // state maps it (`ICRNL`, D662 item 4).
                let icrnl = self.record.saved_termios(g).is_some_and(|t| t.maps_cr_to_nl());
                input::take_typeahead(self, g, icrnl);
            }
        }
        self.arm_locked(g);
    }

    /// Take the terminal's output side (D653 item 2): the termios saved as
    /// for input, `OPOST` cleared, minwine writes every movement itself.
    /// At the first output `SetConsoleMode` (which `DISABLE_NEWLINE_AUTO_RETURN`
    /// needs) and with the input side.
    pub(crate) fn take_output_locked(&self, g: &Guard<'_>) {
        if self.detached.load(Ordering::Acquire) || self.save_locked(g).is_err() {
            return;
        }
        self.record.set(g, at::OUTPUT_OWNED, 1);
        let Some(fd) = self.tty() else { return };
        if let Ok(now) = sys::tty::tcgetattr(fd) {
            let raw = now.raw_output();
            if raw != now {
                let _ = sys::tty::tcsetattr(fd, &raw);
            }
        }
        self.arm_locked(g);
    }

    /// Arm this process's fatal paths to put the saved state back.
    pub(crate) fn arm_locked(&self, g: &Guard<'_>) {
        let Some(fd) = self.tty() else { return };
        if !self.armed.load(Ordering::Acquire)
            && let Some(saved) = self.record.saved_termios(g)
            && sys::tty::arm_restore(fd, &saved).is_ok()
        {
            self.armed.store(true, Ordering::Release);
        }
    }

    /// Does minwine own the terminal's output side?
    pub(crate) fn output_owned(&self, g: &Guard<'_>) -> bool {
        self.record.get(g, at::OUTPUT_OWNED) != 0
    }

    /// Leave the console (D652 item 1): out of the attached list, the dead
    /// pruned; the last process restores the saved terminal state. Once;
    /// the process's exit and its NT layer's drop both call it.
    pub fn detach(&self) {
        if self.detached.swap(true, Ordering::AcqRel) {
            return;
        }
        if !self.listed {
            self.wake_local();
            return;
        }
        let r = &self.record;
        let g = r.lock();
        let n = r.get(&g, at::ATTACHED_COUNT);
        r.set(&g, at::ATTACHED_COUNT, n.saturating_sub(1));
        if let Some(i) = self.slot {
            r.free_slot(&g, i);
        }
        self.prune(&g);
        if r.get(&g, at::ATTACHED_COUNT) == 0
            && let Some(saved) = r.saved_termios(&g)
            && let Some(tty) = self.tty()
        {
            let _ = sys::tty::tcsetattr(tty, &saved);
            r.set(&g, at::TERMIOS_SAVED, 0);
            r.set(&g, at::TERMIOS_OWNER, 0);
            if r.get(&g, at::NEW_FLAGS) & new_flag::OWNED_TTY == 0 {
                r.set(&g, at::OUTPUT_OWNED, 0);
                r.set(&g, at::INPUT_OWNED, 0);
            }
        }
        drop(g);
        // This process's control watcher ends (it sees the detach).
        if let Some(i) = self.slot {
            let w = self.record.map.u32_at(at::events(i));
            w.fetch_or(events::WAKE, Ordering::AcqRel);
            sys::shm::futex_wake(w, u32::MAX);
        }
        if self.armed.swap(false, Ordering::AcqRel) {
            sys::tty::disarm_restore();
        }
        self.wake_local();
    }

    /// The terminal's size, `TIOCGWINSZ`; a terminal that reports none,
    /// and a headless console, is 80×25.
    fn terminal_size(&self) -> (i16, i16) {
        let Some(tty) = self.tty() else { return (defaults::COLUMNS as i16, defaults::ROWS as i16) };
        match sys::tty::window_size(tty) {
            Ok(w) if w.cols > 0 && w.rows > 0 => {
                (w.cols.min(i16::MAX as u16) as i16, w.rows.min(i16::MAX as u16) as i16)
            }
            _ => (defaults::COLUMNS as i16, defaults::ROWS as i16),
        }
    }

    /// Bring the record up to the terminal's size (D651 item 7: on
    /// `SIGWINCH` or at a query): a new size is the buffer's and the
    /// window's, and with `ENABLE_WINDOW_INPUT` a `WINDOW_BUFFER_SIZE_EVENT`
    /// of it is queued (D652 item 4, r1 `size-resize-rec-0`).
    ///
    /// The shadow follows (D653 item 3): every screen buffer whose size was
    /// the terminal's takes the new size, its cells kept by coordinate
    /// (rows and columns past the new size go, new ones are blank) and its
    /// cursor kept, moved inside if it is now outside (r1
    /// `size-screen-csbi-after-resize-cursor 79,24`). A buffer the program
    /// sized itself keeps its size. A terminal that reflows its own text
    /// on a resize may then show other cells than the shadow holds: a
    /// recorded difference.
    pub(crate) fn refresh_size(&self, g: &Guard<'_>) {
        let (cols, rows) = self.terminal_size();
        let r = &self.record;
        let before = r.get(g, at::TERMINAL);
        if before == pack(cols, rows) {
            return;
        }
        r.set(g, at::TERMINAL, pack(cols, rows));
        for i in 0..MAX_SCREENS {
            if !r.slot_in_use(g, i) {
                continue;
            }
            let size = r.slot_get(g, i, slot::BUFFER);
            if size == before || size == 0 {
                output::resize(r, g, i, (cols, rows));
                let (w, h) = unpack(r.slot_get(g, i, slot::BUFFER));
                r.slot_set(g, i, slot::WINDOW_LT, pack(0, 0));
                r.slot_set(g, i, slot::WINDOW_RB, pack(w - 1, h - 1));
            }
        }
        if before != 0 && r.get(g, at::INPUT_MODE) & mode::ENABLE_WINDOW_INPUT != 0 {
            r.queue_push(g, InputRecord::window_size(cols, rows));
        }
    }

    /// Wake this process's console waiters (reads and the watcher): the
    /// queue changed here, a read was cancelled, the process is ending.
    /// Another process's change reaches them at their next tick
    /// ([`input::TICK`]).
    pub fn wake_local(&self) {
        for w in self.wakers.lock().unwrap_or_else(|p| p.into_inner()).iter() {
            let _ = sys::notify::signal(w);
        }
        let _ = sys::notify::signal(&self.watch_wake);
    }

    /// A waiter's eventfd, signalled by [`Console::wake_local`] until
    /// [`Console::unregister_waker`].
    pub(crate) fn register_waker(&self) -> std::io::Result<Arc<OwnedFd>> {
        let w = Arc::new(sys::notify::wake_eventfd()?);
        self.wakers.lock().unwrap_or_else(|p| p.into_inner()).push(w.clone());
        Ok(w)
    }

    pub(crate) fn unregister_waker(&self, w: &Arc<OwnedFd>) {
        self.wakers.lock().unwrap_or_else(|p| p.into_inner()).retain(|x| !Arc::ptr_eq(x, w));
    }

    /// The watcher's eventfd, which `SIGWINCH` signals (D652 item 4).
    pub fn watch_fd(&self) -> BorrowedFd<'_> {
        self.watch_wake.as_fd()
    }

    /// Ask the read of request `id` to end with `STATUS_CANCELLED`.
    pub(crate) fn cancel_read(&self, id: crate::pending::RequestId) {
        self.cancels.lock().unwrap_or_else(|p| p.into_inner()).insert(id.to_raw());
        self.wake_local();
    }

    /// Was the read of `id` asked to cancel? Forgets it.
    pub(crate) fn take_cancel(&self, id: crate::pending::RequestId) -> bool {
        self.cancels.lock().unwrap_or_else(|p| p.into_inner()).remove(&id.to_raw())
    }

    /// Has this process left the console?
    pub fn is_detached(&self) -> bool {
        self.detached.load(Ordering::Acquire)
    }

    /// Does minwine own the terminal's input side (D652 item 1)?
    pub(crate) fn input_owned(&self, g: &Guard<'_>) -> bool {
        self.record.get(g, at::INPUT_OWNED) != 0
    }

    // ------------------------------------------------------------ control events

    /// This process's console process group (D654 item 3).
    pub fn group(&self) -> u32 {
        self.group.load(Ordering::Acquire)
    }

    /// Put this process in console process group `group` (a new console's
    /// first process that leads a group, D655 item 1).
    pub(crate) fn set_group(&self, group: u32) {
        self.group.store(group, Ordering::Release);
        if let Some(i) = self.slot {
            let g = self.record.lock();
            self.record.set(&g, at::group(i), group);
        }
    }

    /// Raise `event` in the processes attached to the console whose group
    /// is `group`, or in all of them for group 0, the caller included
    /// (`GenerateConsoleCtrlEvent`, a Ctrl-C byte; D654 item 3). A group
    /// no live attached process is in is `STATUS_INVALID_PARAMETER`, as is
    /// an event past `CTRL_SHUTDOWN_EVENT`.
    pub fn raise(&self, event: u32, group: u32) -> Result<(), NtStatus> {
        let g = self.record.lock();
        self.raise_locked(&g, event, group)
    }

    pub(crate) fn raise_locked(&self, g: &Guard<'_>, event: u32, group: u32) -> Result<(), NtStatus> {
        let bit = events::bit(event);
        if bit == 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // A dead process's slot is freed first: its events would be dropped.
        self.prune(g);
        let r = &self.record;
        let targets: Vec<usize> = (0..MAX_LISTED)
            .filter(|&i| r.get(g, at::host_id(i)) != 0)
            .filter(|&i| group == 0 || r.get(g, at::group(i)) == group)
            .collect();
        if targets.is_empty() {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        for i in targets {
            r.signal_events(i, bit);
        }
        Ok(())
    }

    /// Raise `event` in this process alone: a `SIGINT` or `SIGHUP` it
    /// caught (D654 item 3).
    pub fn raise_here(&self, event: u32) {
        if let Some(i) = self.slot {
            self.record.signal_events(i, events::bit(event));
        }
    }

    /// Take this process's pending events ([`events`] bits), waiting at
    /// most `timeout` for one: what its control watcher does (D654 item
    /// 4). 0 when none came; [`events::WAKE`] alone when the watcher is
    /// only woken (a registration, the detach). A process the record does
    /// not list (past [`MAX_LISTED`]) never gets one.
    pub fn take_events(&self, timeout: std::time::Duration) -> u32 {
        let Some(i) = self.slot else {
            std::thread::sleep(timeout);
            return 0;
        };
        let w = self.record.map.u32_at(at::events(i));
        let v = w.swap(0, Ordering::AcqRel);
        if v != 0 || self.is_detached() {
            return v;
        }
        sys::shm::futex_wait(w, 0, timeout);
        w.swap(0, Ordering::AcqRel)
    }

    /// kernelbase's `CtrlRoutine`, 0 before it registered (D654 item 4).
    pub fn routine(&self) -> u64 {
        self.routine.load(Ordering::Acquire)
    }

    /// Register kernelbase's `CtrlRoutine` (or forget it, 0); the control
    /// watcher wakes to deliver what waited for it.
    pub fn set_routine(&self, entry: u64) {
        self.routine.store(entry, Ordering::Release);
        self.raise_here_bits(events::WAKE);
    }

    fn raise_here_bits(&self, bits: u32) {
        if let Some(i) = self.slot {
            self.record.signal_events(i, bits);
        }
    }

    /// The last cursor position report the terminal sent (row, column),
    /// and how many came: what D653's cursor query takes.
    pub fn cursor_reports(&self) -> (u32, Option<(u16, u16)>) {
        let g = self.record.lock();
        let n = self.record.get(&g, at::CPR_COUNT);
        let last = self.record.get(&g, at::CPR_LAST);
        (n, (n > 0).then_some((last as u16, (last >> 16) as u16)))
    }
}

#[cfg(test)]
impl Console {
    /// List a process (Windows id `pid`, host id `host`, start `start`) as
    /// attached in group `group`, as a process that died without detaching
    /// left it.
    pub(crate) fn list_for_test(&self, pid: u32, host: u32, start: u64, group: u32) {
        let r = &self.record;
        let g = r.lock();
        let i = (0..MAX_LISTED).find(|&i| r.get(&g, at::host_id(i)) == 0).expect("a free slot");
        r.set(&g, at::windows_id(i), pid);
        r.set(&g, at::host_id(i), host);
        r.set64(&g, at::start(i), start);
        r.set(&g, at::group(i), group);
        r.set(&g, at::ATTACHED_COUNT, r.get(&g, at::ATTACHED_COUNT) + 1);
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.detach();
    }
}

/// A console handle's object: one per `CONIN$`/`CONOUT$`/`CON` open and
/// per std handle a process starts with or inherits; in-process duplicates
/// share it (r3 `pending-*`, D660).
#[derive(Debug, Default)]
pub struct HandleObject {
    /// A short read's remainder (D652 item 3).
    remainder: Mutex<input::Remainder>,
    /// The screen buffer an output handle names, counted in its slot's
    /// references until the object goes (D653 item 4).
    screen: Option<ScreenRef>,
}

/// A reference to a screen buffer's slot.
#[derive(Debug)]
struct ScreenRef {
    console: Arc<Console>,
    slot: usize,
}

impl Drop for ScreenRef {
    fn drop(&mut self) {
        output::release(&self.console, self.slot);
    }
}

/// A console handle's object: the input buffer or the screen buffer of
/// the console it was opened on. `None` is a console handle a process
/// inherited without attaching to its console (a child started with
/// `DETACHED_PROCESS` and inherited handles): every console call on it
/// answers `STATUS_INVALID_HANDLE`.
#[derive(Clone, Debug)]
pub struct ConsoleHandle {
    pub output: bool,
    pub console: Option<Arc<Console>>,
    pub object: Arc<HandleObject>,
}

impl ConsoleHandle {
    /// A new handle object of `console`: its input buffer, or (`output`)
    /// its active screen buffer.
    pub fn new(output: bool, console: Option<Arc<Console>>) -> ConsoleHandle {
        let slot = match (&console, output) {
            (Some(c), true) => {
                let g = c.record.lock();
                c.record.get(&g, at::ACTIVE) as usize
            }
            _ => 0,
        };
        Self::of_slot(output, console, slot)
    }

    /// A new handle object of `console`'s input buffer, or (`output`) its
    /// screen buffer in `slot` (an inherited handle, D653 item 4; a slot
    /// that is no buffer is the first one).
    pub fn of_slot(output: bool, console: Option<Arc<Console>>, slot: usize) -> ConsoleHandle {
        let screen = match (&console, output) {
            (Some(c), true) => {
                let slot = output::retain(c, slot);
                Some(ScreenRef { console: c.clone(), slot })
            }
            _ => None,
        };
        ConsoleHandle { output, console, object: Arc::new(HandleObject { remainder: Mutex::default(), screen }) }
    }

    /// The screen buffer's slot of an output handle (0 for another).
    pub fn screen(&self) -> usize {
        self.object.screen.as_ref().map_or(0, |s| s.slot)
    }

    /// Where a short read's remainder is kept (D652 item 3): the handle
    /// object's. The one place that decides the remainder's scope (r3
    /// `pending-*`, D660).
    pub(crate) fn remainder(&self) -> &Mutex<input::Remainder> {
        &self.object.remainder
    }

    /// Is `other` the same handle object (the I/O a cancel of this handle
    /// reaches)?
    pub(crate) fn same_object(&self, other: &Object) -> bool {
        matches!(other, Object::Console(c) if Arc::ptr_eq(&c.object, &self.object))
    }
}

/// The access a console std handle has: read and write, as Windows' console
/// std handles have.
pub const STD_ACCESS: u32 = acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE;

/// A console name (D651 item 2), after normalization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Name {
    /// `\??\CON` and `\Device\ConDrv\Console`: the buffer the access picks.
    Con,
    /// `\??\CONIN$` and `\Device\ConDrv\CurrentIn`.
    Input,
    /// `\??\CONOUT$` and `\Device\ConDrv\CurrentOut`.
    Output,
}

/// The `\Device\ConDrv\` names (case-insensitive, no sub-path).
pub(crate) fn condrv_name(lower: &str) -> Option<Name> {
    match lower.strip_prefix(r"\device\condrv\")? {
        "currentin" => Some(Name::Input),
        "currentout" => Some(Name::Output),
        "console" => Some(Name::Con),
        _ => None,
    }
}

/// `NtCreateFile`/`NtOpenFile` of a console name: any disposition, share
/// mode and access open `CONIN$` and `CONOUT$` (the active screen buffer,
/// r2 `screen-conout-*`); `CON` takes the input for read access and the
/// screen buffer for write access, and refuses both or neither
/// (`STATUS_INVALID_PARAMETER`). Without a console every name is
/// `STATUS_INVALID_HANDLE` (D57, r1 `nocons-open`).
pub(crate) fn open(b: &NtLayer, name: Name, access: u32) -> Result<Object, NtStatus> {
    let console = b.console.clone().ok_or(NtStatus::INVALID_HANDLE)?;
    let output = match name {
        Name::Input => false,
        Name::Output => true,
        Name::Con => {
            let read = access & acc::FILE_READ_DATA != 0;
            let write = access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0;
            match (read, write) {
                (true, false) => false,
                (false, true) => true,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            }
        }
    };
    Ok(Object::Console(ConsoleHandle::new(output, Some(console))))
}

/// Work on the console's terminal that runs without the NT-layer lock (a
/// title's `OSC 0`, output and its rendering, the cursor query), then the
/// reply.
pub struct TerminalWrite {
    job: Box<dyn FnOnce() -> NtReply + Send>,
}

impl std::fmt::Debug for TerminalWrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalWrite").finish_non_exhaustive()
    }
}

impl TerminalWrite {
    /// Run `job`.
    pub(crate) fn job(job: impl FnOnce() -> NtReply + Send + 'static) -> TerminalWrite {
        TerminalWrite { job: Box::new(job) }
    }

    /// Write `bytes`, then answer `reply`. A terminal that refuses the
    /// bytes does not fail the call: the record is already changed.
    pub(crate) fn bytes(console: &Arc<Console>, bytes: Vec<u8>, reply: NtReply) -> TerminalWrite {
        let c = console.clone();
        Self::job(move || {
            c.write_terminal(&bytes);
            reply
        })
    }

    pub fn run(self) -> NtReply {
        (self.job)()
    }
}

/// What an operation answers.
pub(crate) enum Done {
    Reply(NtReply),
    Write(TerminalWrite),
    /// A read that blocks without the NT-layer lock (D652 item 3).
    Read(crate::files::IoOp),
}

/// `ESC ] 0 ; <title in UTF-8> BEL` (D651 item 6), the pseudoconsole's
/// sequence. Control characters are left out of the payload so that it
/// cannot end the sequence early or start another.
pub fn title_sequence(units: &[u16]) -> Vec<u8> {
    let text: String = char::decode_utf16(units.iter().copied())
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .filter(|c| !c.is_control())
        .collect();
    let mut v = b"\x1b]0;".to_vec();
    v.extend(text.as_bytes());
    v.push(0x07);
    v
}

/// An operation's input block `T` (D692): exactly its size, else
/// `STATUS_INVALID_PARAMETER`.
pub(crate) fn arg<T: Plain>(input: &[u8]) -> Result<T, NtStatus> {
    if input.len() != T::SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    T::read_from(input).ok_or(NtStatus::INVALID_PARAMETER)
}

/// `ALLOC`'s and `ATTACH`'s reply, an [`AllocReply`].
fn handles_reply(
    result: u32,
    handles: [Handle; 3],
    output: GuestPtr<u8>,
    output_length: u32,
) -> Result<Done, NtStatus> {
    if (output_length as usize) < AllocReply::SIZE {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let reply = AllocReply { result, reserved: 0, handles: handles.map(|h| h.0) };
    Ok(Done::Reply(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::of(output.cast(), &reply)] }))
}

fn u32_arg(input: &[u8]) -> Result<u32, NtStatus> {
    Ok(u32::from_le_bytes(input.try_into().map_err(|_| NtStatus::INVALID_PARAMETER)?))
}

fn coord_arg(input: &[u8]) -> Result<(i16, i16), NtStatus> {
    let c: Coord = arg(input)?;
    Ok((c.x, c.y))
}

/// The console handle `h` names, and whether it is an output handle. Any
/// other handle, a stale console handle and a handle of another console
/// are `STATUS_INVALID_HANDLE` (r1 `modes-file`, `-pipe-*`, `-nul`,
/// `handles-dup-closed-*`). Every operation on a handle needs read access,
/// as Windows documents for each of them (`GENERIC_READ`); r1's
/// `handles-open ... kind=none` lines are handles without it.
fn handle_of(b: &NtLayer, console: &Arc<Console>, h: Handle) -> Result<bool, NtStatus> {
    let output = kind_of(b, console, h)?;
    if !b.handles.get(h)?.access.contains(Access::READ) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(output)
}

/// A console handle of `console`, whatever its access: whether it is an
/// output handle.
fn kind_of(b: &NtLayer, console: &Arc<Console>, h: Handle) -> Result<bool, NtStatus> {
    Ok(console_handle(b, console, h)?.output)
}

/// The console handle object `h` names.
fn console_handle(b: &NtLayer, console: &Arc<Console>, h: Handle) -> Result<ConsoleHandle, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::INVALID_HANDLE);
    }
    match &b.handles.get(h)?.object {
        Object::Console(c @ ConsoleHandle { console: Some(cc), .. }) if Arc::ptr_eq(cc, console) => Ok(c.clone()),
        _ => Err(NtStatus::INVALID_HANDLE),
    }
}

/// The input handle `h` names, needing `need` access (read or write
/// data); an output handle is `STATUS_INVALID_HANDLE`.
pub(crate) fn input_of(
    b: &NtLayer,
    console: &Arc<Console>,
    h: Handle,
    need: Access,
) -> Result<(ConsoleHandle, Access), NtStatus> {
    if kind_of(b, console, h)? {
        return Err(NtStatus::INVALID_HANDLE);
    }
    let e = b.handles.get(h)?;
    if !e.access.intersects(need) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    match &e.object {
        Object::Console(c) => Ok((c.clone(), e.access)),
        _ => Err(NtStatus::INVALID_HANDLE),
    }
}

/// The screen buffer slot of the output handle `h`, needing `need`
/// access; an input handle is `STATUS_INVALID_HANDLE` (a screen-buffer
/// call on an input handle, r1 `write-input-handle`).
fn output_of(b: &NtLayer, console: &Arc<Console>, h: Handle, need: Access) -> Result<usize, NtStatus> {
    let c = console_handle(b, console, h)?;
    if !c.output {
        return Err(NtStatus::INVALID_HANDLE);
    }
    if !b.handles.get(h)?.access.intersects(need) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(c.screen())
}

/// `MinwineConsole` (D651; `nt_types::console`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn request(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    operation: u32,
    input: &[u8],
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<Done, NtStatus> {
    // Slice 6's operations work in a process without a console (D655).
    match operation {
        con::alloc_op::ALLOC => {
            let AllocRequest { flags, null_slots: null } = arg(input)?;
            if (output_length as usize) < AllocReply::SIZE {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            let (result, handles) = b.alloc_console_op(flags, null)?;
            return handles_reply(result, handles, output, output_length);
        }
        con::alloc_op::ATTACH => {
            let AttachRequest { pid, null_slots: null } = arg(input)?;
            if (output_length as usize) < AllocReply::SIZE {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            let handles = b.attach_console_op(pid, null)?;
            return handles_reply(0, handles, output, output_length);
        }
        con::alloc_op::FREE => {
            b.free_console();
            return Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)));
        }
        con::alloc_op::CREATE_PSEUDO
        | con::alloc_op::RESIZE_PSEUDO
        | con::alloc_op::CLOSE_PSEUDO
        | con::alloc_op::RELEASE_PSEUDO => {
            return pseudo::request(b, operation, input, output, output_length);
        }
        _ => {}
    }
    let console = b.console.clone().ok_or(NtStatus::INVALID_HANDLE)?;
    let r = &console.record;
    // The output bytes and the return length, or the bytes to write.
    let mut data: Vec<u8> = Vec::new();
    let mut ret: Option<u32> = None;
    let mut write: Option<Vec<u8>> = None;
    match operation {
        op::GET_MODE => {
            let out = handle_of(b, &console, h)?;
            let i = console_handle(b, &console, h)?.screen();
            let g = r.lock();
            let v = if out { r.slot_get(&g, i, slot::MODE) } else { r.get(&g, at::INPUT_MODE) };
            data = v.to_le_bytes().to_vec();
        }
        op::SET_MODE => {
            let out = handle_of(b, &console, h)?;
            let v = u32_arg(input)?;
            if out {
                // An undefined bit fails, the mode unchanged (`modes-set-out-0x20`).
                if v & !mode::OUTPUT_VALID != 0 {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                let i = console_handle(b, &console, h)?.screen();
                let g = r.lock();
                // The first output mode change takes the terminal's output
                // side (D653 item 2).
                console.take_output_locked(&g);
                write = Some(output::set_mode(&console, &g, i, v));
            } else {
                let g = r.lock();
                // An input mode change takes the terminal (D652 item 1).
                console.take_input_locked(&g);
                // Stored first, then checked (`modes-set-in-0x4`, `-0x400`);
                // insert, quick edit and auto position bring the extended
                // flag with them (`-0x20 now=0xa0`).
                let insert = mode::ENABLE_INSERT_MODE | mode::ENABLE_QUICK_EDIT_MODE | mode::ENABLE_AUTO_POSITION;
                let stored = if v & insert != 0 { v | mode::ENABLE_EXTENDED_FLAGS } else { v };
                r.set(&g, at::INPUT_MODE, stored);
                let echo_alone = v & mode::ENABLE_ECHO_INPUT != 0 && v & mode::ENABLE_LINE_INPUT == 0;
                if v & !mode::INPUT_VALID != 0 || echo_alone {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
            }
        }
        op::GET_CP => {
            let which = u32_arg(input)?;
            let g = r.lock();
            data = match which {
                0 => r.get(&g, at::INPUT_CP),
                1 => r.get(&g, at::OUTPUT_CP),
                _ => return Err(NtStatus::INVALID_PARAMETER),
            }
            .to_le_bytes()
            .to_vec();
        }
        op::SET_CP => {
            let SetCpRequest { which, code_page: cp } = arg(input)?;
            let field = match which {
                0 => at::INPUT_CP,
                1 => at::OUTPUT_CP,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            if !VALID_CODE_PAGES.contains(&cp) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let g = r.lock();
            r.set(&g, field, cp);
        }
        op::GET_TITLE => {
            let original = match u32_arg(input)? {
                0 => false,
                1 => true,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            let g = r.lock();
            let title = r.title(&g, original);
            drop(g);
            ret = Some(title.len() as u32);
            let fit = (output_length as usize / 2).min(title.len());
            data = title[..fit].iter().flat_map(|u| u.to_le_bytes()).collect();
        }
        op::SET_TITLE => {
            if !input.len().is_multiple_of(2) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let units: Vec<u16> = input.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let units = &units[..units.len().min(MAX_TITLE)];
            let g = r.lock();
            r.set_title(&g, false, units);
            drop(g);
            write = Some(title_sequence(units));
        }
        op::GET_SCREEN_INFO => {
            let i = output_of(b, &console, h, Access::READ)?;
            if (output_length as usize) < ConsoleScreenBufferInfoEx::SIZE {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            // The cursor of a console on a user's terminal is asked for
            // first, once (D653 item 3), without the NT-layer lock.
            let c = console.clone();
            let job = move || {
                output::ensure_cursor(&c);
                let g = c.record.lock();
                c.refresh_size(&g);
                let v = output::screen_info(&c, &g, i);
                NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::new(output.addr(), v)] }
            };
            if output::cursor_known(&console) {
                return Ok(Done::Reply(job()));
            }
            return Ok(Done::Write(TerminalWrite::job(job)));
        }
        op::SET_CURSOR_POSITION => {
            let i = output_of(b, &console, h, Access::READ)?;
            let (x, y) = coord_arg(input)?;
            let g = r.lock();
            let (bx, by) = unpack(r.slot_get(&g, i, slot::BUFFER));
            if x < 0 || y < 0 || x >= bx || y >= by {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            // The terminal's cursor follows (D653 item 3: CUP).
            write = Some(output::set_cursor(&console, &g, i, x, y));
        }
        op::GET_CURSOR_INFO => {
            let i = output_of(b, &console, h, Access::READ)?;
            let g = r.lock();
            let info = ConsoleCursorInfo {
                size: r.slot_get(&g, i, slot::CURSOR_SIZE),
                visible: r.slot_get(&g, i, slot::CURSOR_VISIBLE),
            };
            data = guest_mem::to_bytes(&info);
        }
        op::SET_CURSOR_INFO => {
            let i = output_of(b, &console, h, Access::READ)?;
            let ConsoleCursorInfo { size, visible } = arg(input)?;
            if !(1..=100).contains(&size) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let g = r.lock();
            r.slot_set(&g, i, slot::CURSOR_SIZE, size);
            r.slot_set(&g, i, slot::CURSOR_VISIBLE, (visible != 0) as u32);
            // DECTCEM (D653 item 3), for the active buffer.
            if r.get(&g, at::ACTIVE) as usize == i {
                write = Some(if visible != 0 { b"\x1b[?25h".to_vec() } else { b"\x1b[?25l".to_vec() });
            }
        }
        op::SET_BUFFER_SIZE => {
            let i = output_of(b, &console, h, Access::READ)?;
            let (x, y) = coord_arg(input)?;
            let g = r.lock();
            let (l, t) = unpack(r.slot_get(&g, i, slot::WINDOW_LT));
            let (rr, bb) = unpack(r.slot_get(&g, i, slot::WINDOW_RB));
            let (w, hgt) = (rr as i32 - l as i32 + 1, bb as i32 - t as i32 + 1);
            // Smaller than the window fails (`set-buffer-size-smaller`).
            if x <= 0 || y <= 0 || (x as i32) < w || (y as i32) < hgt {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            // The shadow's cells are bounded (D653 item 3).
            if x as usize * y as usize > MAX_CELLS {
                return Err(NtStatus::NO_MEMORY);
            }
            output::resize(r, &g, i, (x, y));
        }
        op::SET_WINDOW_INFO => {
            let i = output_of(b, &console, h, Access::READ)?;
            let WindowInfoRequest { absolute, window } = arg(input)?;
            let absolute = absolute != 0;
            let (l, t, rr, bb) = (window.left, window.top, window.right, window.bottom);
            let g = r.lock();
            let (cl, ct) = unpack(r.slot_get(&g, i, slot::WINDOW_LT));
            let (cr, cb) = unpack(r.slot_get(&g, i, slot::WINDOW_RB));
            let rect = if absolute {
                [l as i32, t as i32, rr as i32, bb as i32]
            } else {
                [cl as i32 + l as i32, ct as i32 + t as i32, cr as i32 + rr as i32, cb as i32 + bb as i32]
            };
            if rect[0] < 0 || rect[1] < 0 || rect[2] < rect[0] || rect[3] < rect[1] || rect.iter().any(|&v| v > 0x7FFF)
            {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            // Only the record changes, never the user's terminal (D651
            // item 7); r1 accepts a window larger than the buffer.
            r.slot_set(&g, i, slot::WINDOW_LT, pack(rect[0] as i16, rect[1] as i16));
            r.slot_set(&g, i, slot::WINDOW_RB, pack(rect[2] as i16, rect[3] as i16));
        }
        op::HANDLE_KIND => data = (kind_of(b, &console, h)? as u32).to_le_bytes().to_vec(),
        con::alloc_op::PROCESS_LIST => {
            // Newest first; nothing written unless all fit (D655 item 3).
            let (count, ids) = console.processes();
            if ids.len() * 4 <= output_length as usize {
                data = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
            }
            ret = Some(count.max(ids.len() as u32));
        }
        con::ctrl_op::GENERATE => {
            let GenerateRequest { event, group } = arg(input)?;
            // Only Ctrl-C and Ctrl-Break are generated (r1 `gen-undefined`
            // 87).
            if event != con::ctrl_event::C && event != con::ctrl_event::BREAK {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            console.raise(event, group)?;
        }
        con::ctrl_op::REGISTER_ROUTINE => {
            let entry = u64::from_le_bytes(input.try_into().map_err(|_| NtStatus::INVALID_PARAMETER)?);
            if entry == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            console.set_routine(entry);
        }
        con::input_op::READ => {
            let (handle, access) = input_of(b, &console, h, Access::READ)?;
            return input::read(b, ctx, &console, handle, access, input, output, output_length);
        }
        con::input_op::READ_INPUT => {
            let (handle, access) = input_of(b, &console, h, Access::READ)?;
            return input::read_input(b, ctx, &console, handle, access, input, output, output_length);
        }
        con::input_op::GET_EVENT_COUNT => {
            input_of(b, &console, h, Access::READ)?;
            data = (input::event_count(&console) as u32).to_le_bytes().to_vec();
        }
        con::input_op::FLUSH_INPUT => {
            let (handle, _) = input_of(b, &console, h, Access::WRITE)?;
            input::flush(&console, &handle);
        }
        con::input_op::WRITE_INPUT => {
            input_of(b, &console, h, Access::WRITE)?;
            ret = Some(input::write_input(&console, input)?);
        }
        op::GET_LARGEST_WINDOW => {
            output_of(b, &console, h, Access::READ)?;
            let g = r.lock();
            console.refresh_size(&g);
            // The terminal's size, not a display's (D651 item 7, D607).
            data = r.get(&g, at::TERMINAL).to_le_bytes().to_vec();
        }
        con::output_op::CREATE_SCREEN_BUFFER => {
            return output::create_screen_buffer(b, &console, input, output, output_length);
        }
        o if (con::output_op::FIRST..=con::output_op::LAST).contains(&o) => {
            let need = if con::output_op::needs_write(o) { Access::WRITE } else { Access::READ };
            let i = output_of(b, &console, h, need)?;
            return output::request(&console, i, o, input, output, output_length, return_length);
        }
        _ => return Err(NtStatus::INVALID_PARAMETER),
    }
    if data.len() > output_length as usize {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let mut outputs = Vec::new();
    if !data.is_empty() {
        outputs.push(Output::new(output.addr(), data));
    }
    if let (Some(p), Some(v)) = (return_length, ret) {
        outputs.push(Output::u32(p, v));
    }
    let reply = NtReply::Out { status: NtStatus::SUCCESS, outputs };
    Ok(match write {
        Some(bytes) if !bytes.is_empty() => Done::Write(TerminalWrite::bytes(&console, bytes, reply)),
        _ => Done::Reply(reply),
    })
}

impl NtLayer {
    /// The console this process is attached to.
    pub fn console(&self) -> Option<&Arc<Console>> {
        self.console.as_ref()
    }

    /// Give this process a console if one of its host std descriptors is a
    /// terminal (D650 item 1, D651 item 1). The first terminal among fds
    /// 0, 1 and 2 is the console's; each std handle whose descriptor is
    /// that terminal becomes a console handle (input for 0, output for 1
    /// and 2), inheritable, read and write; every other std handle stays
    /// the std stream it is. Whether a console was made.
    pub fn attach_host_console(&mut self, original_title: &[u16]) -> std::io::Result<bool> {
        let Some(first) = self.streams.files.iter().flatten().find(|f| sys::tty::isatty(f.as_fd())) else {
            return Ok(false);
        };
        let tty = sys::tty::reopen(first.as_fd()).or_else(|_| first.as_fd().try_clone_to_owned())?;
        let device = sys::tty::device_id(tty.as_fd());
        let std = [0, 1, 2].map(|i| {
            self.streams.files[i].as_ref().is_some_and(|f| {
                sys::tty::isatty(f.as_fd()) && device.is_some() && sys::tty::device_id(f.as_fd()) == device
            })
        });
        self.create_console(tty, original_title, std)?;
        Ok(true)
    }

    /// The terminal launcher for new consoles (D655 item 2), the runtime's.
    pub fn set_console_terminal(&mut self, launcher: Option<TerminalLauncher>) {
        self.console_terminal = launcher;
    }

    /// Give this process a new console (D655 item 2): `CREATE_NEW_CONSOLE`
    /// or `CREATE_NO_WINDOW` at its start, `AllocConsole`. Its terminal is
    /// the one the launcher opens, unless `no_window` (`CREATE_NO_WINDOW`,
    /// `ALLOC_CONSOLE_MODE_NO_WINDOW`: no terminal, output mode 0x3, r1
    /// `grand-nowindow-std-out mode=0x3`) or no launcher is set: then it is
    /// headless. This process is its first, in its own console process
    /// group (0 unless it leads one, D654 item 3).
    pub fn new_console(&mut self, original_title: &[u16], no_window: bool) -> Result<(), NtStatus> {
        if self.console.is_some() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let tty = if no_window { None } else { self.console_terminal.as_ref().and_then(|l| (l.0)()) };
        let mode = if no_window { 0x3 } else { defaults::OUTPUT_MODE };
        let c = Console::new_console(tty, original_title, self.process_id as u32, mode, true, false)
            .map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let c = Arc::new(c);
        if self.console_group != 0 {
            c.set_group(self.console_group);
        }
        self.set_console(c);
        Ok(())
    }

    /// Give each NULL std handle this console's handle of its kind (D655
    /// item 3, D658 item 5): an input handle for stdin, output handles for
    /// stdout and stderr, each its own, inheritable. A process's start on a
    /// new console (a pseudoconsole's child started with NULL handles,
    /// r1 `*-io in=std`).
    pub fn fill_null_std_handles(&mut self) -> Result<(), NtStatus> {
        let mask = (0..3).filter(|&i| self.std_handles[i] == Handle::NULL).fold(0, |m, i| m | 1 << i);
        let made = self.console_std_handles(mask)?;
        for i in 0..3 {
            if mask & 1 << i != 0 {
                self.std_handles[i] = made[i];
            }
        }
        Ok(())
    }

    /// New console handles for the std slots in `mask` (bit 0 stdin, 1
    /// stdout, 2 stderr; NULL for the others): input for stdin, output for
    /// the others, read and write, inheritable, as a console's std handles
    /// are (r1 `handles-std-* hflags=0x1`). All or none.
    fn console_std_handles(&mut self, mask: u32) -> Result<[Handle; 3], NtStatus> {
        let console = self.console.clone().ok_or(NtStatus::INVALID_HANDLE)?;
        let mut made = [Handle::NULL; 3];
        for i in 0..3 {
            if mask & 1 << i == 0 {
                continue;
            }
            let entry = Entry {
                object: Object::Console(ConsoleHandle::new(i > 0, Some(console.clone()))),
                access: Access(STD_ACCESS),
                inherit: true,
                protect: false,
            };
            match self.handles.insert_entry(entry) {
                Ok(h) => made[i] = h,
                Err(s) => {
                    for h in made.into_iter().filter(|h| *h != Handle::NULL) {
                        let _ = self.handles.remove(h);
                    }
                    return Err(s);
                }
            }
        }
        Ok(made)
    }

    /// `AllocConsole` and `AllocConsoleWithOptions` (D655 items 2 and 3):
    /// while attached, `STATUS_ACCESS_DENIED` (`alloc-attached` 5), or with
    /// options result 2 and nothing else (`alloc-options-attached`); else a
    /// new console, result 1, and the NULL std slots' new handles.
    fn alloc_console_op(&mut self, flags: u32, null: u32) -> Result<(u32, [Handle; 3]), NtStatus> {
        use con::{alloc_flag, alloc_result};
        if self.console.is_some() {
            return if flags & alloc_flag::OPTIONS != 0 {
                Ok((alloc_result::EXISTING, [Handle::NULL; 3]))
            } else {
                Err(NtStatus::ACCESS_DENIED)
            };
        }
        let title = self.image_path.clone();
        self.new_console(&title, flags & alloc_flag::NO_WINDOW != 0)?;
        let handles = self.console_std_handles(null & 7)?;
        Ok((alloc_result::NEW, handles))
    }

    /// `AttachConsole(pid)` (D655 item 3): `ATTACH_PARENT_PROCESS` is the
    /// creator. The target's console record and terminal open again through
    /// `/proc/<host pid>/fd/<n>`, the numbers its member slot records. While
    /// attached `STATUS_ACCESS_DENIED`; an id no family member has
    /// `STATUS_INVALID_PARAMETER` (`attach-bogus` 87); a member without a
    /// console, and a root process's creator (the host's, which has no
    /// console minwine knows), `STATUS_INVALID_HANDLE` (6). Then the NULL
    /// std slots' new handles (D658 item 5).
    fn attach_console_op(&mut self, pid: u32, null: u32) -> Result<[Handle; 3], NtStatus> {
        if self.console.is_some() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let family = self.engine.family().cloned().ok_or(NtStatus::INVALID_HANDLE)?;
        let target =
            if pid == con::ATTACH_PARENT_PROCESS { family.parent_pid().ok_or(NtStatus::INVALID_HANDLE)? } else { pid };
        if target == self.process_id as u32 {
            return Err(NtStatus::INVALID_HANDLE);
        }
        let (host, record, tty) = family.console_of_pid(target)?.ok_or(NtStatus::INVALID_HANDLE)?;
        let open = |fd: u32| sys::tty::open_proc_fd(host, fd).map_err(|_| NtStatus::INVALID_HANDLE);
        let record = open(record)?;
        let tty = tty.map(open).transpose()?;
        let group = self.console_group;
        // A reused descriptor number is no console record: refused.
        self.attach_console(record, tty, group).map_err(|_| NtStatus::INVALID_HANDLE)?;
        self.console_std_handles(null & 7)
    }

    /// `FreeConsole` (D655 item 3): every console handle of this process
    /// closes, it leaves the process list (the last process to leave a
    /// terminal restores its state, D652 item 1), and it has no console:
    /// every console call is 6. Without a console, nothing.
    pub fn free_console(&mut self) {
        let Some(c) = self.console.take() else { return };
        let console_handles: Vec<Handle> = self
            .handles
            .values()
            .into_iter()
            .filter(|&h| matches!(self.handles.get(h).map(|e| &e.object), Ok(Object::Console(_))))
            .collect();
        for h in console_handles {
            let _ = self.drop_handle(h);
        }
        if let Some(f) = self.engine.family() {
            f.set_console_fds(None);
        }
        c.detach();
        self.console_ready = None;
    }

    /// Make a console over the terminal `tty` and attach this process to
    /// it; the std handles `std` names become its console handles (input
    /// for 0, output for 1 and 2). [`NtLayer::attach_host_console`]'s
    /// second half, and the tests' way to a console on an owned PTY.
    pub fn create_console(&mut self, tty: OwnedFd, original_title: &[u16], std: [bool; 3]) -> std::io::Result<()> {
        let console = Arc::new(Console::create(tty, original_title, self.process_id as u32)?);
        for i in 0..3 {
            if !std[i] || self.std_handles[i] == Handle::NULL {
                continue;
            }
            let entry = Entry {
                object: Object::Console(ConsoleHandle::new(i > 0, Some(console.clone()))),
                access: Access(STD_ACCESS),
                inherit: true,
                protect: false,
            };
            *self.handles.get_mut(self.std_handles[i]).map_err(|_| std::io::Error::other("a std handle"))? = entry;
        }
        self.set_console(console);
        Ok(())
    }

    fn set_console(&mut self, console: Arc<Console>) {
        use crate::sync::SyncBackend;
        self.console_ready = self.engine.create_event(true, false).ok();
        // Its descriptors, for another member's AttachConsole (D655 item 3).
        if let Some(f) = self.engine.family() {
            f.set_console_fds(Some(console.descriptor_numbers()));
        }
        self.console_group = console.group();
        self.console = Some(console);
    }

    /// Start the console's watcher (D652 item 4) and give the console, for
    /// the runtime's `SIGWINCH` ([`Console::watch_fd`]) and its exit paths
    /// ([`Console::detach`]). `None` without a console.
    pub fn start_console_watcher(&self) -> Option<Arc<Console>> {
        let c = self.console.clone()?;
        input::start_watcher(&c, self.engine.clone(), self.console_ready.clone()?);
        Some(c)
    }

    /// Attach this process to its creator's console (a child's bootstrap,
    /// D651 item 1), in console process group `group` (D654 item 3).
    /// Before its inherited handles are imported.
    pub fn attach_console(&mut self, record: OwnedFd, tty: Option<OwnedFd>, group: u32) -> Result<(), NtStatus> {
        let c = Arc::new(Console::attach(record, tty, self.process_id as u32, group)?);
        self.set_console(c);
        Ok(())
    }

    /// This process's console process group outside a console (D654 item
    /// 3): what a console it attaches to or allocates later lists it in.
    /// A child's bootstrap sets it (`CREATE_NEW_PROCESS_GROUP`).
    pub fn set_console_group(&mut self, group: u32) {
        self.console_group = group;
    }

    /// Attach this process to `console`, in its group (tests: one console,
    /// two processes).
    pub fn attach_existing_console(&mut self, console: &Console) -> Result<(), NtStatus> {
        self.attach_existing_console_in(console, console.group())
    }

    /// Attach this process to `console` in group `group` (tests: a
    /// `CREATE_NEW_PROCESS_GROUP` child).
    pub fn attach_existing_console_in(&mut self, console: &Console, group: u32) -> Result<(), NtStatus> {
        let record = console.record_fd().try_clone_to_owned().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let tty = match console.tty() {
            Some(t) => Some(t.try_clone_to_owned().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?),
            None => None,
        };
        self.attach_console(record, tty, group)
    }
}
