//! The console object (M9 Task 40 slice 2, D650, D651): the console record
//! every attached process maps, console handles, the console names, and
//! the operations of `MinwineConsole` (`nt_types::console`).
//!
//! **The guest side.** kernelbase's console calls reach this module through
//! the private call `MinwineConsole` (syscall 154, broker class), one
//! operation per call (`nt_types::console::op`); reads and writes of a
//! console handle are ordinary `NtReadFile`/`NtWriteFile` calls. A private
//! call rather than `NtDeviceIoControlFile` on `\Device\ConDrv`: most
//! console calls name no handle (code pages, title), the replies need no
//! `IO_STATUS_BLOCK`, event or APC, and Windows' own `IOCTL_CONDRV_*`
//! protocol is undocumented. The guest side stays a copy of arguments.
//!
//! **The record** (D651 item 1). A console's state lives in one memfd that
//! every attached process maps `MAP_SHARED`, under one process-shared
//! robust mutex, as the family arena does (D272). It outlives any one
//! process: each holds the memfd and a descriptor of the console's TTY,
//! and a child gets both through its bootstrap. Layout (little-endian
//! words, offsets in bytes):
//!
//! | offset | field |
//! |---|---|
//! | 0 | magic `MWCONSL1` |
//! | 8 | version ([`VERSION`]) |
//! | 12 | record size ([`RECORD_SIZE`]) |
//! | 64 | the mutex (`pthread_mutex_t`) |
//! | 128.. | modes, code pages, buffer, window, cursor, attributes, the terminal's last known size, title lengths, termios owner, attached count |
//! | 256 | the saved termios (64 bytes) |
//! | 512 | the attached processes: [`MAX_LISTED`] pairs (Windows id, host id) |
//! | 4096 | the title, [`MAX_TITLE`] UTF-16 units |
//! | 4096 + 65536 | the original title, [`MAX_TITLE`] units |
//!
//! A title longer than [`MAX_TITLE`] units is cut to it (minwine's choice;
//! Windows documents a title "less than 64K" bytes). More than
//! [`MAX_LISTED`] attached processes are counted but not listed.
//!
//! **The terminal's state.** The record saves the termios once, when a
//! process first changes it, and names that process (its slot in the
//! attached list) as its owner; the owner restores it when it detaches
//! (drop). A process that dies without detaching leaves the state saved:
//! TODO(D652) the fatal and exit paths restore it once slice 3 changes it. Slice 2 changes no terminal
//! setting: raw input is slice 3's (D652), so in this slice nothing is
//! saved outside tests.

use std::io::{Read, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::console::{self as con, MAX_TITLE, mode, op, screen_info as si};
use nt_types::file::access as acc;
use nt_types::{Handle, NtStatus};
use sys::shm::SharedMap;

use crate::NtLayer;
use crate::handles::{Access, Entry, Object};

/// `MWCONSL1`.
pub const MAGIC: [u8; 8] = *b"MWCONSL1";
/// The record's layout version; a child refuses another.
pub const VERSION: u32 = 1;
/// The most attached processes the record lists.
pub const MAX_LISTED: usize = 256;

mod at {
    pub const MAGIC: usize = 0;
    pub const VERSION: usize = 8;
    pub const SIZE: usize = 12;
    pub const LOCK: usize = 64;
    pub const INPUT_MODE: usize = 128;
    pub const OUTPUT_MODE: usize = 132;
    pub const INPUT_CP: usize = 136;
    pub const OUTPUT_CP: usize = 140;
    /// `COORD` packed: X low, Y high.
    pub const BUFFER: usize = 144;
    pub const WINDOW_LT: usize = 148;
    pub const WINDOW_RB: usize = 152;
    pub const CURSOR: usize = 156;
    pub const CURSOR_SIZE: usize = 160;
    pub const CURSOR_VISIBLE: usize = 164;
    pub const ATTRIBUTES: usize = 168;
    pub const TERMINAL: usize = 172;
    pub const TITLE_LEN: usize = 176;
    pub const ORIGINAL_LEN: usize = 180;
    pub const TERMIOS_SAVED: usize = 184;
    pub const TERMIOS_OWNER: usize = 188;
    pub const ATTACHED_COUNT: usize = 192;
    pub const TERMIOS: usize = 256;
    pub const ATTACHED: usize = 512;
    pub const TITLE: usize = 4096;
    pub const ORIGINAL: usize = TITLE + 2 * super::MAX_TITLE + 2;
}

/// The record's size in bytes.
pub const RECORD_SIZE: usize = at::ORIGINAL + 2 * MAX_TITLE + 2;

const _: () = assert!(at::ATTACHED + 8 * MAX_LISTED <= at::TITLE);
const _: () = assert!(sys::tty::TERMIOS_SIZE <= 64);
const _: () = assert!(at::LOCK + sys::shm::MUTEX_SIZE <= at::INPUT_MODE);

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

fn pack(x: i16, y: i16) -> u32 {
    (x as u16 as u32) | (y as u16 as u32) << 16
}

fn unpack(v: u32) -> (i16, i16) {
    (v as u16 as i16, (v >> 16) as u16 as i16)
}

/// The shared record, as one process maps it.
#[derive(Debug)]
struct Record {
    fd: OwnedFd,
    map: SharedMap,
}

/// The record's lock, held.
struct Guard<'a>(&'a Record);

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
    /// made consistent as it is.
    fn lock(&self) -> Guard<'_> {
        if self.map.mutex_lock(at::LOCK).expect("the console lock is initialised") {
            self.map.mutex_consistent(at::LOCK).expect("the console lock is held");
        }
        Guard(self)
    }

    fn get(&self, _g: &Guard<'_>, off: usize) -> u32 {
        self.map.u32_at(off).load(Ordering::Relaxed)
    }

    fn set(&self, _g: &Guard<'_>, off: usize, v: u32) {
        self.map.u32_at(off).store(v, Ordering::Relaxed);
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
}

/// A process's attachment to a console: the shared record and the
/// console's terminal. Dropped when the process detaches (its NT layer
/// goes): it leaves the attached list, and restores the terminal's state
/// if it owns it.
pub struct Console {
    record: Record,
    tty: OwnedFd,
    /// The terminal device (`st_rdev`): which of the std descriptors are
    /// this console's terminal.
    device: Option<u64>,
    reader: Arc<Mutex<Box<dyn Read + Send>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    /// This process in the attached list: (Windows id, host id).
    ids: (u32, u32),
    /// Its slot in the list, if it is listed: the terminal state's owner
    /// is named by slot (`TERMIOS_OWNER` is the slot plus 1).
    slot: Option<usize>,
}

impl std::fmt::Debug for Console {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Console").field("device", &self.device).field("ids", &self.ids).finish_non_exhaustive()
    }
}

fn stream(tty: &OwnedFd) -> std::io::Result<(Box<dyn Read + Send>, Box<dyn Write + Send>)> {
    let r = std::fs::File::from(tty.try_clone()?);
    let w = std::fs::File::from(tty.try_clone()?);
    Ok((Box::new(r), Box::new(w)))
}

impl Console {
    /// A new console over the terminal `tty`, with `original_title` (the
    /// image path the process was started with, D651 item 6), and process
    /// `pid` attached.
    pub fn create(tty: OwnedFd, original_title: &[u16], pid: u32) -> std::io::Result<Console> {
        let record = Record::create()?;
        {
            let g = record.lock();
            record.set(&g, at::INPUT_MODE, defaults::INPUT_MODE);
            record.set(&g, at::OUTPUT_MODE, defaults::OUTPUT_MODE);
            record.set(&g, at::INPUT_CP, defaults::CODE_PAGE);
            record.set(&g, at::OUTPUT_CP, defaults::CODE_PAGE);
            record.set(&g, at::CURSOR_SIZE, defaults::CURSOR_SIZE);
            record.set(&g, at::CURSOR_VISIBLE, 1);
            record.set(&g, at::ATTRIBUTES, defaults::ATTRIBUTES);
            record.set_title(&g, true, original_title);
            record.set_title(&g, false, original_title);
        }
        Self::with_record(record, tty, pid)
    }

    /// Attach process `pid` to the console whose record is `record`, over
    /// its terminal `tty` (a child's bootstrap, D651 item 1).
    pub fn attach(record: OwnedFd, tty: OwnedFd, pid: u32) -> Result<Console, NtStatus> {
        let record = Record::attach(record)?;
        Self::with_record(record, tty, pid).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)
    }

    fn with_record(record: Record, tty: OwnedFd, pid: u32) -> std::io::Result<Console> {
        let (r, w) = stream(&tty)?;
        let device = sys::tty::device_id(tty.as_fd());
        let ids = (pid, sys::shm::host_pid());
        let mut c = Console {
            record,
            tty,
            device,
            reader: Arc::new(Mutex::new(r)),
            writer: Arc::new(Mutex::new(w)),
            ids,
            slot: None,
        };
        let slot = {
            let g = c.record.lock();
            c.refresh_size(&g);
            let n = c.record.get(&g, at::ATTACHED_COUNT);
            c.record.set(&g, at::ATTACHED_COUNT, n.saturating_add(1));
            // A free slot has host id 0 (no process has it).
            let slot = (0..MAX_LISTED).find(|&i| c.record.get(&g, at::ATTACHED + 8 * i + 4) == 0);
            if let Some(i) = slot {
                c.record.set(&g, at::ATTACHED + 8 * i, ids.0);
                c.record.set(&g, at::ATTACHED + 8 * i + 4, ids.1);
            }
            slot
        };
        c.slot = slot;
        Ok(c)
    }

    /// The record's memfd, for a child's bootstrap.
    pub fn record_fd(&self) -> BorrowedFd<'_> {
        self.record.fd.as_fd()
    }

    /// This process's descriptor of the console's terminal.
    pub fn tty(&self) -> BorrowedFd<'_> {
        self.tty.as_fd()
    }

    /// Is `fd` this console's terminal?
    pub fn is_terminal(&self, fd: BorrowedFd<'_>) -> bool {
        sys::tty::isatty(fd) && self.device.is_some() && sys::tty::device_id(fd) == self.device
    }

    pub(crate) fn reader(&self) -> Arc<Mutex<Box<dyn Read + Send>>> {
        self.reader.clone()
    }

    pub(crate) fn writer(&self) -> Arc<Mutex<Box<dyn Write + Send>>> {
        self.writer.clone()
    }

    /// How many processes are attached, and the Windows ids of those listed.
    pub fn processes(&self) -> (u32, Vec<u32>) {
        let g = self.record.lock();
        let ids = (0..MAX_LISTED)
            .filter(|&i| self.record.get(&g, at::ATTACHED + 8 * i + 4) != 0)
            .map(|i| self.record.get(&g, at::ATTACHED + 8 * i))
            .collect();
        (self.record.get(&g, at::ATTACHED_COUNT), ids)
    }

    /// Save the terminal's state, unless it is saved already, and own it:
    /// what a process does before it first changes the terminal (D650
    /// item 1). Whether this call saved it. A process past the list's
    /// [`MAX_LISTED`] cannot own the state and saves nothing.
    pub fn save_termios(&self) -> std::io::Result<bool> {
        let Some(slot) = self.slot else { return Ok(false) };
        let g = self.record.lock();
        if self.record.get(&g, at::TERMIOS_SAVED) != 0 {
            return Ok(false);
        }
        let bytes = sys::tty::tcgetattr(self.tty.as_fd())?.to_bytes();
        let mut padded = [0u8; 64];
        padded[..bytes.len()].copy_from_slice(&bytes);
        for (i, w) in padded.chunks(4).enumerate() {
            self.record.set(&g, at::TERMIOS + 4 * i, u32::from_le_bytes(w.try_into().expect("4 bytes")));
        }
        self.record.set(&g, at::TERMIOS_OWNER, slot as u32 + 1);
        self.record.set(&g, at::TERMIOS_SAVED, 1);
        Ok(true)
    }

    /// Restore the saved terminal state if this process owns it, and forget
    /// it. Whether this call restored it.
    pub fn restore_termios(&self) -> std::io::Result<bool> {
        let Some(slot) = self.slot else { return Ok(false) };
        let g = self.record.lock();
        if self.record.get(&g, at::TERMIOS_SAVED) == 0 || self.record.get(&g, at::TERMIOS_OWNER) != slot as u32 + 1 {
            return Ok(false);
        }
        let mut bytes = [0u8; sys::tty::TERMIOS_SIZE];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = self.record.get(&g, at::TERMIOS + 4 * (i / 4)).to_le_bytes()[i % 4];
        }
        sys::tty::tcsetattr(self.tty.as_fd(), &sys::tty::Termios::from_bytes(&bytes))?;
        self.record.set(&g, at::TERMIOS_SAVED, 0);
        self.record.set(&g, at::TERMIOS_OWNER, 0);
        Ok(true)
    }

    /// The terminal's size, `TIOCGWINSZ`; a terminal that reports none is
    /// 80×25.
    fn terminal_size(&self) -> (i16, i16) {
        match sys::tty::window_size(self.tty.as_fd()) {
            Ok(w) if w.cols > 0 && w.rows > 0 => {
                (w.cols.min(i16::MAX as u16) as i16, w.rows.min(i16::MAX as u16) as i16)
            }
            _ => (defaults::COLUMNS as i16, defaults::ROWS as i16),
        }
    }

    /// Bring the record up to the terminal's size (D651 item 7: at each
    /// query): a new size is the buffer's and the window's.
    fn refresh_size(&self, g: &Guard<'_>) {
        let (cols, rows) = self.terminal_size();
        if self.record.get(g, at::TERMINAL) == pack(cols, rows) {
            return;
        }
        self.record.set(g, at::TERMINAL, pack(cols, rows));
        self.record.set(g, at::BUFFER, pack(cols, rows));
        self.record.set(g, at::WINDOW_LT, pack(0, 0));
        self.record.set(g, at::WINDOW_RB, pack(cols - 1, rows - 1));
        // TODO(D652): with ENABLE_WINDOW_INPUT, queue a
        // WINDOW_BUFFER_SIZE_EVENT of the new size (`size-resize-rec-0`);
        // the input queue is slice 3's.
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        let _ = self.restore_termios();
        let g = self.record.lock();
        let n = self.record.get(&g, at::ATTACHED_COUNT);
        self.record.set(&g, at::ATTACHED_COUNT, n.saturating_sub(1));
        if let Some(i) = self.slot {
            self.record.set(&g, at::ATTACHED + 8 * i, 0);
            self.record.set(&g, at::ATTACHED + 8 * i + 4, 0);
        }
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
/// mode and access open `CONIN$` and `CONOUT$`; `CON` takes the input for
/// read access and the screen buffer for write access, and refuses both or
/// neither (`STATUS_INVALID_PARAMETER`). Without a console every name is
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
    Ok(Object::Console(ConsoleHandle { output, console: Some(console) }))
}

/// A write to the console's terminal that runs without the NT-layer lock
/// (the title's `OSC 0`), then the reply.
pub struct TerminalWrite {
    out: Arc<Mutex<Box<dyn Write + Send>>>,
    bytes: Vec<u8>,
    reply: NtReply,
}

impl std::fmt::Debug for TerminalWrite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalWrite").field("bytes", &self.bytes.len()).finish_non_exhaustive()
    }
}

impl TerminalWrite {
    /// Write, then answer. A terminal that refuses the bytes does not fail
    /// the call: the record is already changed.
    pub fn run(self) -> NtReply {
        let mut out = self.out.lock().unwrap_or_else(|p| p.into_inner());
        let _ = out.write_all(&self.bytes).and_then(|()| out.flush());
        self.reply
    }
}

/// What an operation answers.
pub(crate) enum Done {
    Reply(NtReply),
    Write(TerminalWrite),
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

fn u32_arg(input: &[u8]) -> Result<u32, NtStatus> {
    Ok(u32::from_le_bytes(input.try_into().map_err(|_| NtStatus::INVALID_PARAMETER)?))
}

fn coord_arg(input: &[u8]) -> Result<(i16, i16), NtStatus> {
    let b: [u8; 4] = input.try_into().map_err(|_| NtStatus::INVALID_PARAMETER)?;
    Ok((i16::from_le_bytes([b[0], b[1]]), i16::from_le_bytes([b[2], b[3]])))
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
    if h.is_pseudo() {
        return Err(NtStatus::INVALID_HANDLE);
    }
    match &b.handles.get(h)?.object {
        Object::Console(ConsoleHandle { output, console: Some(c) }) if Arc::ptr_eq(c, console) => Ok(*output),
        _ => Err(NtStatus::INVALID_HANDLE),
    }
}

/// An output handle, or `STATUS_INVALID_HANDLE` (a screen-buffer call on
/// an input handle).
fn output_of(b: &NtLayer, console: &Arc<Console>, h: Handle) -> Result<(), NtStatus> {
    if handle_of(b, console, h)? { Ok(()) } else { Err(NtStatus::INVALID_HANDLE) }
}

/// `MinwineConsole` (D651; `nt_types::console`).
pub(crate) fn request(
    b: &mut NtLayer,
    h: Handle,
    operation: u32,
    input: &[u8],
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<Done, NtStatus> {
    let console = b.console.clone().ok_or(NtStatus::INVALID_HANDLE)?;
    let r = &console.record;
    // The output bytes and the return length, or the bytes to write.
    let mut data: Vec<u8> = Vec::new();
    let mut ret: Option<u32> = None;
    let mut write: Option<Vec<u8>> = None;
    match operation {
        op::GET_MODE => {
            let out = handle_of(b, &console, h)?;
            let g = r.lock();
            data = r.get(&g, if out { at::OUTPUT_MODE } else { at::INPUT_MODE }).to_le_bytes().to_vec();
        }
        op::SET_MODE => {
            let out = handle_of(b, &console, h)?;
            let v = u32_arg(input)?;
            let g = r.lock();
            if out {
                // An undefined bit fails, the mode unchanged (`modes-set-out-0x20`).
                if v & !mode::OUTPUT_VALID != 0 {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                r.set(&g, at::OUTPUT_MODE, v);
            } else {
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
            if input.len() != 8 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (which, cp) = (u32_arg(&input[..4])?, u32_arg(&input[4..])?);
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
            output_of(b, &console, h)?;
            let g = r.lock();
            console.refresh_size(&g);
            let (bx, by) = unpack(r.get(&g, at::BUFFER));
            let (tx, ty) = unpack(r.get(&g, at::TERMINAL));
            let mut v = vec![0u8; con::SCREEN_INFO_SIZE];
            let mut put = |off: usize, bytes: &[u8]| v[off..off + bytes.len()].copy_from_slice(bytes);
            put(si::CB_SIZE, &(con::SCREEN_INFO_SIZE as u32).to_le_bytes());
            put(si::SIZE, &r.get(&g, at::BUFFER).to_le_bytes());
            put(si::CURSOR, &r.get(&g, at::CURSOR).to_le_bytes());
            put(si::ATTRIBUTES, &(r.get(&g, at::ATTRIBUTES) as u16).to_le_bytes());
            put(si::WINDOW, &r.get(&g, at::WINDOW_LT).to_le_bytes());
            put(si::WINDOW + 4, &r.get(&g, at::WINDOW_RB).to_le_bytes());
            // The largest window the buffer and the terminal allow.
            put(si::MAXIMUM_WINDOW, &pack(bx.min(tx), by.min(ty)).to_le_bytes());
            put(si::POPUP_ATTRIBUTES, &defaults::POPUP_ATTRIBUTES.to_le_bytes());
            put(si::FULLSCREEN, &0u32.to_le_bytes());
            for (i, c) in defaults::COLOR_TABLE.iter().enumerate() {
                put(si::COLOR_TABLE + 4 * i, &c.to_le_bytes());
            }
            data = v;
        }
        op::SET_CURSOR_POSITION => {
            output_of(b, &console, h)?;
            let (x, y) = coord_arg(input)?;
            let g = r.lock();
            let (bx, by) = unpack(r.get(&g, at::BUFFER));
            if x < 0 || y < 0 || x >= bx || y >= by {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            // TODO(D652): the terminal's cursor follows (slice 3's escape).
            r.set(&g, at::CURSOR, pack(x, y));
        }
        op::GET_CURSOR_INFO => {
            output_of(b, &console, h)?;
            let g = r.lock();
            data = r.get(&g, at::CURSOR_SIZE).to_le_bytes().to_vec();
            data.extend(r.get(&g, at::CURSOR_VISIBLE).to_le_bytes());
        }
        op::SET_CURSOR_INFO => {
            output_of(b, &console, h)?;
            if input.len() != 8 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (size, visible) = (u32_arg(&input[..4])?, u32_arg(&input[4..])?);
            if !(1..=100).contains(&size) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let g = r.lock();
            r.set(&g, at::CURSOR_SIZE, size);
            r.set(&g, at::CURSOR_VISIBLE, (visible != 0) as u32);
        }
        op::SET_BUFFER_SIZE => {
            output_of(b, &console, h)?;
            let (x, y) = coord_arg(input)?;
            let g = r.lock();
            let (l, t) = unpack(r.get(&g, at::WINDOW_LT));
            let (rr, bb) = unpack(r.get(&g, at::WINDOW_RB));
            let (w, hgt) = (rr as i32 - l as i32 + 1, bb as i32 - t as i32 + 1);
            // Smaller than the window fails (`set-buffer-size-smaller`).
            if x <= 0 || y <= 0 || (x as i32) < w || (y as i32) < hgt {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            r.set(&g, at::BUFFER, pack(x, y));
        }
        op::SET_WINDOW_INFO => {
            output_of(b, &console, h)?;
            if input.len() != 12 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let absolute = u32_arg(&input[..4])? != 0;
            let (l, t) = coord_arg(&input[4..8])?;
            let (rr, bb) = coord_arg(&input[8..])?;
            let g = r.lock();
            let (cl, ct) = unpack(r.get(&g, at::WINDOW_LT));
            let (cr, cb) = unpack(r.get(&g, at::WINDOW_RB));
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
            r.set(&g, at::WINDOW_LT, pack(rect[0] as i16, rect[1] as i16));
            r.set(&g, at::WINDOW_RB, pack(rect[2] as i16, rect[3] as i16));
        }
        op::HANDLE_KIND => data = (kind_of(b, &console, h)? as u32).to_le_bytes().to_vec(),
        op::GET_LARGEST_WINDOW => {
            output_of(b, &console, h)?;
            let g = r.lock();
            console.refresh_size(&g);
            // The terminal's size, not a display's (D651 item 7, D607).
            data = r.get(&g, at::TERMINAL).to_le_bytes().to_vec();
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
        Some(bytes) => Done::Write(TerminalWrite { out: console.writer(), bytes, reply }),
        None => Done::Reply(reply),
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
                object: Object::Console(ConsoleHandle { output: i > 0, console: Some(console.clone()) }),
                access: Access(STD_ACCESS),
                inherit: true,
                protect: false,
            };
            *self.handles.get_mut(self.std_handles[i]).map_err(|_| std::io::Error::other("a std handle"))? = entry;
        }
        self.console = Some(console);
        Ok(())
    }

    /// Attach this process to its creator's console (a child's bootstrap,
    /// D651 item 1). Before its inherited handles are imported.
    pub fn attach_console(&mut self, record: OwnedFd, tty: OwnedFd) -> Result<(), NtStatus> {
        self.console = Some(Arc::new(Console::attach(record, tty, self.process_id as u32)?));
        Ok(())
    }

    /// Attach this process to `console` (tests: one console, two processes).
    pub fn attach_existing_console(&mut self, console: &Console) -> Result<(), NtStatus> {
        let record = console.record_fd().try_clone_to_owned().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let tty = console.tty().try_clone_to_owned().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        self.attach_console(record, tty)
    }
}
