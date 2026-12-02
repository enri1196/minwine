//! The console's private call (M9 Task 40 slices 2 to 5, D651 to D654;
//! the input operations in [`input_op`], the screen buffer's in
//! [`output_op`], the control events' in [`ctrl_op`]):
//! `MinwineConsole(Handle, Operation, Input, InputLength, Output,
//! OutputLength, ReturnLength)`, syscall 154, broker class.
//!
//! Windows' kernelbase talks to the console driver (`\Device\ConDrv`) with
//! undocumented `IOCTL_CONDRV_*` requests on a connection handle. minwine
//! keeps the guest side as thin: kernelbase validates nothing it cannot
//! know, copies its arguments into one small record per operation, and the
//! NT layer's `console` module answers. A private call rather than
//! `NtDeviceIoControlFile` because most console calls name no handle (code
//! pages, title), and the reply needs no `IO_STATUS_BLOCK`, event or APC.
//!
//! - `Handle` is the console handle an operation acts on, or NULL for the
//!   operations of the console itself.
//! - `Input` holds `InputLength` bytes (at most [`MAX_TRANSFER`]); NULL with
//!   a nonzero length is an access violation.
//! - `Output` receives at most `OutputLength` bytes (at most
//!   [`MAX_TRANSFER`]); a reply longer than that is
//!   `STATUS_BUFFER_TOO_SMALL`, unless the operation says otherwise.
//! - `ReturnLength`, optional, receives a `ULONG` the operation names.
//! - Without a console every operation is `STATUS_INVALID_HANDLE` (D651
//!   item 6); a handle that is not a console handle is
//!   `STATUS_INVALID_HANDLE` too, as Windows' console calls answer 6 for a
//!   file, pipe or NUL handle (`modes-file`, `-pipe-*`, `-nul`).
//!
//! All integers are little-endian; a `COORD` is two `i16` (X then Y), a
//! `SMALL_RECT` four (Left, Top, Right, Bottom).

/// The most bytes an operation's input or output carries.
pub const MAX_TRANSFER: u32 = 0x1_0000;

/// `RTL_USER_PROCESS_PARAMETERS.ConsoleHandle` of a process attached to a
/// console (D651 item 1). Windows stores a handle to the console
/// connection there; minwine has no connection object and stores this
/// marker, which is never a handle: its tag bits are set and, masked, it is
/// past every handle table's limit, so any call given it answers
/// `STATUS_INVALID_HANDLE`. It differs from the creation markers kernelbase
/// uses (`-1`, `-2`, `-3`). A process without a console has NULL.
pub const CONNECTION_MARKER: u64 = 0x434F_4E53;

/// The longest title the console keeps, in UTF-16 units: Windows documents
/// a title buffer "less than 64K" bytes. A longer title is cut to this
/// length (minwine's choice; to check, D651 item 6).
pub const MAX_TITLE: usize = 32_767;

/// The operations.
pub mod op {
    /// `GetConsoleMode`: output `u32` mode.
    pub const GET_MODE: u32 = 1;
    /// `SetConsoleMode`: input `u32` mode.
    pub const SET_MODE: u32 = 2;
    /// `GetConsoleCP` (input `u32` 0) or `GetConsoleOutputCP` (1): output
    /// `u32` code page.
    pub const GET_CP: u32 = 3;
    /// `SetConsoleCP` (input `u32` 0, `u32` code page) or
    /// `SetConsoleOutputCP` (1, code page).
    pub const SET_CP: u32 = 4;
    /// `GetConsoleTitleW` (input `u32` 0) or `GetConsoleOriginalTitleW`
    /// (1): output the title's units, as many as fit, no NUL;
    /// `ReturnLength` the whole title's length in units.
    pub const GET_TITLE: u32 = 5;
    /// `SetConsoleTitleW`: input the title's units, no NUL.
    pub const SET_TITLE: u32 = 6;
    /// `GetConsoleScreenBufferInfoEx` on an output handle: output a
    /// `CONSOLE_SCREEN_BUFFER_INFOEX` of [`SCREEN_INFO_SIZE`] bytes,
    /// `cbSize` set.
    pub const GET_SCREEN_INFO: u32 = 7;
    /// `SetConsoleCursorPosition`: input a `COORD`.
    pub const SET_CURSOR_POSITION: u32 = 8;
    /// `GetConsoleCursorInfo`: output `u32` size, `u32` visible.
    pub const GET_CURSOR_INFO: u32 = 9;
    /// `SetConsoleCursorInfo`: input `u32` size, `u32` visible.
    pub const SET_CURSOR_INFO: u32 = 10;
    /// `SetConsoleScreenBufferSize`: input a `COORD`.
    pub const SET_BUFFER_SIZE: u32 = 11;
    /// `SetConsoleWindowInfo`: input `u32` absolute, then a `SMALL_RECT`.
    pub const SET_WINDOW_INFO: u32 = 12;
    /// `GetLargestConsoleWindowSize`: output a `COORD`.
    pub const GET_LARGEST_WINDOW: u32 = 13;
    /// Which buffer a console handle is, whatever its access: output
    /// `u32` 0 for the input buffer, 1 for a screen buffer
    /// (`WriteConsoleW` on an input handle is 6, r1 `write-input-handle`).
    pub const HANDLE_KIND: u32 = 14;
}

/// `sizeof(CONSOLE_SCREEN_BUFFER_INFOEX)`.
pub const SCREEN_INFO_SIZE: usize = 96;

/// `CONSOLE_SCREEN_BUFFER_INFOEX` offsets.
pub mod screen_info {
    pub const CB_SIZE: usize = 0;
    pub const SIZE: usize = 4;
    pub const CURSOR: usize = 8;
    pub const ATTRIBUTES: usize = 12;
    pub const WINDOW: usize = 14;
    pub const MAXIMUM_WINDOW: usize = 22;
    pub const POPUP_ATTRIBUTES: usize = 26;
    pub const FULLSCREEN: usize = 28;
    pub const COLOR_TABLE: usize = 32;
}

/// `sizeof(CONSOLE_SCREEN_BUFFER_INFO)`.
pub const SCREEN_INFO_BASIC_SIZE: usize = 22;

/// The console modes (`consoleapi.h`).
pub mod mode {
    pub const ENABLE_PROCESSED_INPUT: u32 = 0x1;
    pub const ENABLE_LINE_INPUT: u32 = 0x2;
    pub const ENABLE_ECHO_INPUT: u32 = 0x4;
    pub const ENABLE_WINDOW_INPUT: u32 = 0x8;
    pub const ENABLE_MOUSE_INPUT: u32 = 0x10;
    pub const ENABLE_INSERT_MODE: u32 = 0x20;
    pub const ENABLE_QUICK_EDIT_MODE: u32 = 0x40;
    pub const ENABLE_EXTENDED_FLAGS: u32 = 0x80;
    pub const ENABLE_AUTO_POSITION: u32 = 0x100;
    pub const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x200;
    /// The input bits Windows 11 defines.
    pub const INPUT_VALID: u32 = 0x3FF;

    pub const ENABLE_PROCESSED_OUTPUT: u32 = 0x1;
    pub const ENABLE_WRAP_AT_EOL_OUTPUT: u32 = 0x2;
    pub const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x4;
    pub const DISABLE_NEWLINE_AUTO_RETURN: u32 = 0x8;
    pub const ENABLE_LVB_GRID_WORLDWIDE: u32 = 0x10;
    /// The output bits Windows 11 defines.
    pub const OUTPUT_VALID: u32 = 0x1F;
}

/// Slice 3's input operations (M9 Task 40, D652).
pub mod input_op {
    /// `ReadConsoleW`/`ReadConsoleA` (and a console `ReadFile`'s cooked
    /// read, which `NtReadFile` makes itself): input a [`super::ReadHeader`]
    /// then the `nInitialChars` units; output the buffer (units for W, bytes
    /// for A), its length the caller's buffer in bytes. The reply and the
    /// `IO_STATUS_BLOCK` the header names: the status (`STATUS_SUCCESS`,
    /// [`super::STATUS_READ_ABORTED`] for a line ended by Ctrl-C,
    /// `STATUS_CANCELLED` for a cancel) and `Information` the bytes written.
    pub const READ: u32 = 15;
    /// `GetNumberOfConsoleInputEvents`: output `u32` the records queued.
    pub const GET_EVENT_COUNT: u32 = 16;
    /// `PeekConsoleInput*`, `ReadConsoleInput*` and their `Ex` forms: input
    /// a [`super::InputHeader`]; output whole `INPUT_RECORD`s; the
    /// `IO_STATUS_BLOCK`'s `Information` the bytes written. Waits for one
    /// record unless it peeks or `flags` has `CONSOLE_READ_NOWAIT`.
    pub const READ_INPUT: u32 = 17;
    /// `FlushConsoleInputBuffer`.
    pub const FLUSH_INPUT: u32 = 18;
    /// `WriteConsoleInputW`/`A`: input `u32` flags ([`super::read_flag::ANSI`])
    /// then whole `INPUT_RECORD`s; `ReturnLength` the records written.
    pub const WRITE_INPUT: u32 = 19;
}

/// Slice 4's output and screen-buffer operations (M9 Task 40, D653, D658).
/// On an output handle; `COORD`s and `SMALL_RECT`s as the module says,
/// cells as `CHAR_INFO` (a `u16` character, a `u16` attribute). The A
/// forms' characters go through the output code page.
pub mod output_op {
    /// `WriteConsoleW`: input the units; `ReturnLength` the units written
    /// (all of them).
    pub const WRITE: u32 = 20;
    /// `WriteConsoleA`: input the bytes, through the output code page (an
    /// unfinished UTF-8 character kept for the next write); `ReturnLength`
    /// the bytes written.
    pub const WRITE_A: u32 = 21;
    /// `ReadConsoleOutputCharacterW`/`A`: input a `COORD`, `u32` count,
    /// `u32` flags ([`super::read_flag::ANSI`]); output units (W) or bytes
    /// (A); `ReturnLength` the characters read.
    pub const READ_CHARS: u32 = 22;
    /// `ReadConsoleOutputAttribute`: input a `COORD`, `u32` count; output
    /// the `u16` attributes; `ReturnLength` their count.
    pub const READ_ATTRS: u32 = 23;
    /// `WriteConsoleOutputCharacterW`/`A`: input a `COORD`, `u32` flags,
    /// then the units or bytes; `ReturnLength` the characters written.
    pub const WRITE_CHARS: u32 = 24;
    /// `WriteConsoleOutputAttribute`: input a `COORD` then the `u16`
    /// attributes; `ReturnLength` their count.
    pub const WRITE_ATTRS: u32 = 25;
    /// `FillConsoleOutputCharacterW`/`A` and `FillConsoleOutputAttribute`:
    /// input a `COORD`, `u32` count, `u32` [`fill`] kind, `u32` value;
    /// `ReturnLength` the cells filled.
    pub const FILL: u32 = 26;
    /// `ReadConsoleOutputW`/`A`: input a `SMALL_RECT` region, `u32` flags;
    /// output the region clipped to the buffer (a `SMALL_RECT`), then its
    /// cells row by row.
    pub const READ_RECT: u32 = 27;
    /// `WriteConsoleOutputW`/`A`: input a `SMALL_RECT` region, `u32` flags,
    /// then the region's cells row by row; output the region clipped to the
    /// buffer (a `SMALL_RECT`).
    pub const WRITE_RECT: u32 = 28;
    /// `ScrollConsoleScreenBufferW`/`A`: input the source `SMALL_RECT`,
    /// `u32` 1 if a clip follows, the clip `SMALL_RECT`, the destination
    /// `COORD`, the fill `CHAR_INFO`, `u32` flags.
    pub const SCROLL: u32 = 29;
    /// `SetConsoleTextAttribute`: input `u32` attribute.
    pub const SET_TEXT_ATTRIBUTE: u32 = 30;
    /// `SetConsoleActiveScreenBuffer` of the handle.
    pub const SET_ACTIVE: u32 = 31;
    /// `CreateConsoleScreenBuffer`: no handle; input `u32` access, `u32`
    /// handle attributes (`OBJ_INHERIT`), `u32` flags
    /// (`CONSOLE_TEXTMODE_BUFFER`); output the new handle (`u64`).
    pub const CREATE_SCREEN_BUFFER: u32 = 32;
    pub const FIRST: u32 = WRITE;
    pub const LAST: u32 = SET_ACTIVE;

    /// Does `op` need write access (else read access) on its handle?
    /// Windows documents `GENERIC_WRITE` for the writes and fills,
    /// `GENERIC_READ` for the others.
    pub fn needs_write(op: u32) -> bool {
        matches!(op, WRITE | WRITE_A | WRITE_CHARS | WRITE_ATTRS | FILL | WRITE_RECT)
    }

    /// [`FILL`]'s kinds.
    pub mod fill {
        pub const CHAR_W: u32 = 0;
        pub const CHAR_A: u32 = 1;
        pub const ATTRIBUTE: u32 = 2;
    }
}

/// Slice 5's control-event operations (M9 Task 40, D654). Neither names a
/// handle.
pub mod ctrl_op {
    /// `GenerateConsoleCtrlEvent`: input `u32` event, `u32` process group
    /// id (0: every process attached to the console, the caller included).
    /// An event other than [`super::ctrl_event::C`] and
    /// [`super::ctrl_event::BREAK`], or a group no attached process is in,
    /// is `STATUS_INVALID_PARAMETER`.
    pub const GENERATE: u32 = 33;
    /// kernelbase's `CtrlRoutine`: input `u64` its address, in a loaded
    /// image. For each event this process receives, the runtime starts a
    /// new thread there whose argument is the event (D654 item 4).
    pub const REGISTER_ROUTINE: u32 = 34;
}

/// Slice 6's allocation, attachment and pseudoconsole operations (M9 Task
/// 40, D655, D658 item 5). None names a handle, and each works in a
/// process without a console.
pub mod alloc_op {
    /// `AllocConsole` and `AllocConsoleWithOptions`: input `u32` flags
    /// ([`super::alloc_flag`]), `u32` the std slots that are NULL (bit 0
    /// stdin, 1 stdout, 2 stderr); output `u32` the result (1 a new
    /// console, 2 the existing one), `u32` 0, then three `u64` handles:
    /// the new console's handle for each NULL slot asked for (0 for the
    /// others), inheritable. While attached, `STATUS_ACCESS_DENIED`
    /// without [`super::alloc_flag::OPTIONS`], result 2 with it.
    pub const ALLOC: u32 = 35;
    /// `AttachConsole`: input `u32` the process id
    /// ([`super::ATTACH_PARENT_PROCESS`] for the creator), `u32` the NULL
    /// std slots; output the three `u64` handles as [`ALLOC`]'s. While
    /// attached `STATUS_ACCESS_DENIED`; an id no process has
    /// `STATUS_INVALID_PARAMETER`; a process without a console
    /// `STATUS_INVALID_HANDLE`.
    pub const ATTACH: u32 = 36;
    /// `FreeConsole`: the process's console handles close and it detaches;
    /// succeeds without a console too.
    pub const FREE: u32 = 37;
    /// `GetConsoleProcessList`: output the attached processes' ids
    /// (`u32`), newest first, only if all fit; `ReturnLength` their count.
    pub const PROCESS_LIST: u32 = 38;
    /// `CreatePseudoConsole`: input a `COORD` size, `u32` flags, `u64` the
    /// input pipe handle, `u64` the output pipe handle (24 bytes); output
    /// the `HPCON` (`u64`).
    pub const CREATE_PSEUDO: u32 = 39;
    /// `ResizePseudoConsole`: input `u64` the `HPCON`, a `COORD`.
    pub const RESIZE_PSEUDO: u32 = 40;
    /// `ClosePseudoConsole`: input `u64` the `HPCON`. Returns once the
    /// pseudoconsole is closed (its output drained, at most 5 s).
    pub const CLOSE_PSEUDO: u32 = 41;
}

/// [`alloc_op::ALLOC`]'s flags.
pub mod alloc_flag {
    /// `AllocConsoleWithOptions`: attached is result 2, not a failure.
    pub const OPTIONS: u32 = 0x1;
    /// `ALLOC_CONSOLE_MODE_NO_WINDOW`: as `CREATE_NO_WINDOW`, output mode
    /// `0x3` and no terminal launched.
    pub const NO_WINDOW: u32 = 0x2;
}

/// `ALLOC_CONSOLE_RESULT`.
pub mod alloc_result {
    pub const NEW: u32 = 1;
    pub const EXISTING: u32 = 2;
}

/// `ATTACH_PARENT_PROCESS`.
pub const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;

/// `PSEUDOCONSOLE_INHERIT_CURSOR`.
pub const PSEUDOCONSOLE_INHERIT_CURSOR: u32 = 0x1;

/// The control events (`CTRL_*_EVENT`).
pub mod ctrl_event {
    pub const C: u32 = 0;
    pub const BREAK: u32 = 1;
    pub const CLOSE: u32 = 2;
    pub const LOGOFF: u32 = 5;
    pub const SHUTDOWN: u32 = 6;
}

/// `CONSOLE_TEXTMODE_BUFFER`.
pub const CONSOLE_TEXTMODE_BUFFER: u32 = 1;

/// `ReadHeader.flags` and `InputHeader.flags`.
pub mod read_flag {
    /// The A form: characters through the input code page.
    pub const ANSI: u32 = 0x1;
    /// `ReadFile`'s cooked read: bytes through the input code page, and a
    /// line that starts with Ctrl-Z returns 0 bytes (D652 item 3).
    pub const FILE: u32 = 0x2;
    /// `CONSOLE_READ_NOREMOVE` (the peek).
    pub const NOREMOVE: u32 = 0x1_0000;
    /// `CONSOLE_READ_NOWAIT`.
    pub const NOWAIT: u32 = 0x2_0000;
}

/// The header of [`input_op::READ`]'s input (24 bytes): `u32` flags,
/// `u32` `nInitialChars`, `u32` `dwCtrlWakeupMask`, `u32` reserved 0, `u64`
/// the `IO_STATUS_BLOCK`'s address (8-byte aligned).
pub mod read_header {
    pub const FLAGS: usize = 0;
    pub const INITIAL: usize = 4;
    pub const WAKEUP_MASK: usize = 8;
    pub const IO_STATUS: usize = 16;
    pub const SIZE: usize = 24;
}

/// The header of [`input_op::READ_INPUT`]'s input (16 bytes): `u32`
/// flags, `u32` reserved 0, `u64` the `IO_STATUS_BLOCK`'s address.
pub mod input_header {
    pub const FLAGS: usize = 0;
    pub const IO_STATUS: usize = 8;
    pub const SIZE: usize = 16;
}

/// A line read that Ctrl-C ended with processed input on (D652 item 3,
/// r1 `ctrl-read-c 1 995 n=0`): a success status (informational, customer
/// bit set: never a Windows status) that kernelbase turns into TRUE, no
/// characters and `ERROR_OPERATION_ABORTED`.
pub const STATUS_READ_ABORTED: u32 = 0x6000_03E3;

/// `sizeof(INPUT_RECORD)`.
pub const INPUT_RECORD_SIZE: usize = 20;

/// `INPUT_RECORD.EventType`.
pub mod event {
    pub const KEY: u16 = 0x1;
    pub const MOUSE: u16 = 0x2;
    pub const WINDOW_BUFFER_SIZE: u16 = 0x4;
    pub const MENU: u16 = 0x8;
    pub const FOCUS: u16 = 0x10;
}

/// `KEY_EVENT_RECORD.dwControlKeyState`.
pub mod key_state {
    pub const RIGHT_ALT_PRESSED: u32 = 0x1;
    pub const LEFT_ALT_PRESSED: u32 = 0x2;
    pub const RIGHT_CTRL_PRESSED: u32 = 0x4;
    pub const LEFT_CTRL_PRESSED: u32 = 0x8;
    pub const SHIFT_PRESSED: u32 = 0x10;
    pub const ENHANCED_KEY: u32 = 0x100;
}

/// A key record's fields (`KEY_EVENT_RECORD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct KeyEvent {
    pub down: bool,
    pub repeat: u16,
    pub vk: u16,
    pub scan: u16,
    pub ch: u16,
    pub state: u32,
}

/// An `INPUT_RECORD`, as its 20 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputRecord(pub [u8; INPUT_RECORD_SIZE]);

impl InputRecord {
    pub fn key(k: KeyEvent) -> InputRecord {
        let mut b = [0u8; INPUT_RECORD_SIZE];
        b[0..2].copy_from_slice(&event::KEY.to_le_bytes());
        b[4..8].copy_from_slice(&u32::from(k.down).to_le_bytes());
        b[8..10].copy_from_slice(&k.repeat.to_le_bytes());
        b[10..12].copy_from_slice(&k.vk.to_le_bytes());
        b[12..14].copy_from_slice(&k.scan.to_le_bytes());
        b[14..16].copy_from_slice(&k.ch.to_le_bytes());
        b[16..20].copy_from_slice(&k.state.to_le_bytes());
        InputRecord(b)
    }

    /// A `WINDOW_BUFFER_SIZE_EVENT` of `cols`×`rows`.
    pub fn window_size(cols: i16, rows: i16) -> InputRecord {
        let mut b = [0u8; INPUT_RECORD_SIZE];
        b[0..2].copy_from_slice(&event::WINDOW_BUFFER_SIZE.to_le_bytes());
        b[4..6].copy_from_slice(&cols.to_le_bytes());
        b[6..8].copy_from_slice(&rows.to_le_bytes());
        InputRecord(b)
    }

    pub fn event_type(&self) -> u16 {
        u16::from_le_bytes([self.0[0], self.0[1]])
    }

    /// The key fields of a key record.
    pub fn as_key(&self) -> Option<KeyEvent> {
        if self.event_type() != event::KEY {
            return None;
        }
        let w = |at: usize| u16::from_le_bytes([self.0[at], self.0[at + 1]]);
        Some(KeyEvent {
            down: u32::from_le_bytes(self.0[4..8].try_into().expect("4 bytes")) != 0,
            repeat: w(8),
            vk: w(10),
            scan: w(12),
            ch: w(14),
            state: u32::from_le_bytes(self.0[16..20].try_into().expect("4 bytes")),
        })
    }

    /// The same record with another character (the A forms' conversion).
    pub fn with_char(mut self, ch: u16) -> InputRecord {
        if self.event_type() == event::KEY {
            self.0[14..16].copy_from_slice(&ch.to_le_bytes());
        }
        self
    }
}
