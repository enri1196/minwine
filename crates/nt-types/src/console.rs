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
//! `SMALL_RECT` four (Left, Top, Right, Bottom), as `nt_types::abi`'s
//! [`Coord`] and [`SmallRect`]. The blocks of more than one value are the
//! structs at the end of this module (D692).

use crate::abi::{CharInfo, Coord, InputRecord, KeyEventRecord, Plain, SmallRect};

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
    /// [`crate::abi::ConsoleScreenBufferInfoEx`] (96 bytes),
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
    /// `ReleasePseudoConsole` (D1122): input `u64` the `HPCON`. The
    /// pseudoconsole then closes by itself once every process that attached
    /// to it has left; the `HPCON` still takes [`CLOSE_PSEUDO`].
    pub const RELEASE_PSEUDO: u32 = 42;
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

/// A line read that Ctrl-C ended with processed input on (D652 item 3,
/// r1 `ctrl-read-c 1 995 n=0`): a success status (informational, customer
/// bit set: never a Windows status) that kernelbase turns into TRUE, no
/// characters and `ERROR_OPERATION_ABORTED`.
pub const STATUS_READ_ABORTED: u32 = 0x6000_03E3;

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

/// The `KEY_EVENT` and `WINDOW_BUFFER_SIZE_EVENT` records minwine makes
/// and reads.
impl InputRecord {
    pub fn key(k: KeyEvent) -> InputRecord {
        let arm = KeyEventRecord {
            key_down: u32::from(k.down),
            repeat_count: k.repeat,
            virtual_key_code: k.vk,
            virtual_scan_code: k.scan,
            char_: k.ch,
            control_key_state: k.state,
        };
        InputRecord::of(event::KEY, &arm)
    }

    /// A `WINDOW_BUFFER_SIZE_EVENT` of `cols`×`rows`.
    pub fn window_size(cols: i16, rows: i16) -> InputRecord {
        InputRecord::of(event::WINDOW_BUFFER_SIZE, &Coord { x: cols, y: rows })
    }

    /// The key fields of a key record.
    pub fn as_key(&self) -> Option<KeyEvent> {
        if self.event_type != event::KEY {
            return None;
        }
        let k = self.key_event();
        Some(KeyEvent {
            down: k.key_down != 0,
            repeat: k.repeat_count,
            vk: k.virtual_key_code,
            scan: k.virtual_scan_code,
            ch: k.char_,
            state: k.control_key_state,
        })
    }

    /// The same record with another character (the A forms' conversion):
    /// only `uChar` changes.
    pub fn with_char(mut self, ch: u16) -> InputRecord {
        if self.event_type == event::KEY {
            let mut k = self.key_event();
            k.char_ = ch;
            k.write_to(&mut self.event);
        }
        self
    }
}

// ------------------------------------------------------------ the request and reply blocks (D692)
//
// What kernelbase `console.rs` puts in `MinwineConsole`'s `Input` and what
// nt-layer's `console` module puts in its `Output`, one definition each
// for both sides (D688 rules 5 and 8). The offsets are the ones both sides
// used before these structs (named at each); none has a hole, and the
// host checks each block's length as before (exactly the struct's size, or
// the struct and the data after it).

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`input_op::READ`]'s header, then `initial` UTF-16 units. Written by
    /// kernelbase `read_console`; read by nt-layer `console/input.rs`
    /// `read`. Before: `read_header` (0, 4, 8, 16, size 24) and the
    /// unnamed word at 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ReadHeader {
        /// [`read_flag::ANSI`] or 0; any other bit is
        /// `STATUS_INVALID_PARAMETER`.
        pub flags: u32 = 0,
        /// `nInitialChars`: the units after the header.
        pub initial: u32 = 4,
        /// `dwCtrlWakeupMask`.
        pub wakeup_mask: u32 = 8,
        /// 0; anything else is `STATUS_INVALID_PARAMETER`.
        pub reserved: u32 = 12,
        /// The `IO_STATUS_BLOCK`'s address: non-NULL, 8-byte aligned.
        pub io_status: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`input_op::READ_INPUT`]'s input. Written by kernelbase
    /// `input_records` (before: a `[u64; 2]`, `flags` zero-extended over the
    /// reserved word); read by nt-layer `console/input.rs` `read_input`.
    /// Before: `input_header` (0, 8, size 16) and the word at 4.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InputHeader {
        /// [`read_flag::ANSI`], [`read_flag::NOREMOVE`],
        /// [`read_flag::NOWAIT`].
        pub flags: u32 = 0,
        /// 0; anything else is `STATUS_INVALID_PARAMETER`.
        pub reserved: u32 = 4,
        /// The `IO_STATUS_BLOCK`'s address: non-NULL, 8-byte aligned.
        pub io_status: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// [`input_op::WRITE_INPUT`]'s header, then whole `INPUT_RECORD`s.
    /// Written by kernelbase `write_input` (the records at `+ 4` before);
    /// read by nt-layer `console/input.rs` `write_input`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WriteInputHeader {
        /// [`read_flag::ANSI`] or 0.
        pub flags: u32 = 0,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// [`output_op::READ_CHARS`]'s input. Written by kernelbase
    /// `read_output` (a `[u32; 3]` before); read by nt-layer
    /// `console/output.rs` `request` (0, 4, 8).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ReadCharsRequest {
        pub at: Coord = 0,
        pub count: u32 = 4,
        /// [`read_flag::ANSI`] or 0.
        pub flags: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`output_op::READ_ATTRS`]'s input: [`ReadCharsRequest`] without
    /// `flags`. Written by kernelbase `read_output` (the first 8 bytes of
    /// its `[u32; 3]` before); read by nt-layer `console/output.rs`
    /// `request` (0, 4).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ReadAttrsRequest {
        pub at: Coord = 0,
        pub count: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`output_op::WRITE_CHARS`]'s header, then the units (W) or bytes
    /// (A). [`output_op::WRITE_ATTRS`]'s header is a bare [`Coord`], then
    /// the `u16` attributes. Written by kernelbase `write_output` (`head` 8
    /// or 4 before); read by nt-layer `console/output.rs` `request`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WriteCharsHeader {
        pub at: Coord = 0,
        /// [`read_flag::ANSI`] or 0.
        pub flags: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// [`output_op::FILL`]'s input. Written by kernelbase `fill_output` (a
    /// `[u32; 4]` before); read by nt-layer `console/output.rs` `request`
    /// (0, 4, 8, 12).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct FillRequest {
        pub at: Coord = 0,
        pub count: u32 = 4,
        /// [`output_op::fill`].
        pub kind: u32 = 8,
        /// The character or the attribute, zero-extended.
        pub value: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// [`output_op::READ_RECT`]'s input, and [`output_op::WRITE_RECT`]'s
    /// header, then the region's `CHAR_INFO`s row by row. Both replies are
    /// the region clipped to the buffer (a `SMALL_RECT`), READ_RECT's then
    /// its cells. Written by kernelbase `rect_io` (`write_rect` and `+ 8`
    /// before); read by nt-layer `console/output.rs` `request` (`rect_arg`,
    /// 8), which writes the replies (`rect_bytes`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RectRequest {
        pub region: SmallRect = 0,
        /// [`read_flag::ANSI`] or 0.
        pub flags: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// [`output_op::SCROLL`]'s input. Written by kernelbase `scroll` (a
    /// `[u32; 8]` before); read by nt-layer `console/output.rs` `request`
    /// (0, 8, 12, 20, 24, 26, 28).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ScrollRequest {
        pub source: SmallRect = 0,
        /// 1 if `clip` is the caller's, 0 for none (`clip` then zero).
        pub has_clip: u32 = 8,
        pub clip: SmallRect = 12,
        pub dest: Coord = 20,
        pub fill: CharInfo = 24,
        /// [`read_flag::ANSI`] or 0.
        pub flags: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// [`output_op::CREATE_SCREEN_BUFFER`]'s input; the reply is the new
    /// handle (`u64`). Written by kernelbase `CreateConsoleScreenBuffer` (a
    /// `[u32; 3]` before); read by nt-layer `console/output.rs`
    /// `create_screen_buffer`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CreateScreenBufferRequest {
        /// The access mask, generic rights mapped.
        pub access: u32 = 0,
        /// `OBJ_INHERIT` or 0.
        pub attributes: u32 = 4,
        /// [`CONSOLE_TEXTMODE_BUFFER`].
        pub flags: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`op::SET_CP`]'s input. Written by kernelbase `set_cp`; read by
    /// nt-layer `console.rs` `request`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SetCpRequest {
        /// 0 the input code page, 1 the output's.
        pub which: u32 = 0,
        pub code_page: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// [`op::SET_WINDOW_INFO`]'s input. Written by kernelbase
    /// `SetConsoleWindowInfo` (the rect as two `u32` halves before); read
    /// by nt-layer `console.rs` `request` (0, 4, 8).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WindowInfoRequest {
        /// `bAbsolute`.
        pub absolute: u32 = 0,
        pub window: SmallRect = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`ctrl_op::GENERATE`]'s input. Written by kernelbase
    /// `GenerateConsoleCtrlEvent`; read by nt-layer `console.rs` `request`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct GenerateRequest {
        pub event: u32 = 0,
        pub group: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`alloc_op::ALLOC`]'s input; the reply is an [`AllocReply`]. Written
    /// by kernelbase `alloc`; read by nt-layer `console.rs` `request`
    /// (`two_u32` before).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AllocRequest {
        /// [`alloc_flag`].
        pub flags: u32 = 0,
        /// The std slots that are NULL: bit 0 stdin, 1 stdout, 2 stderr.
        pub null_slots: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`alloc_op::ATTACH`]'s input; the reply is an [`AllocReply`] (result
    /// 0). Written by kernelbase `AttachConsole`; read by nt-layer
    /// `console.rs` `request` (`two_u32` before).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AttachRequest {
        /// The process id, or [`ATTACH_PARENT_PROCESS`].
        pub pid: u32 = 0,
        /// As [`AllocRequest::null_slots`].
        pub null_slots: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// [`alloc_op::ALLOC`]'s and [`alloc_op::ATTACH`]'s reply. Written by
    /// nt-layer `console.rs` `handles_reply`; read by kernelbase `alloc` and
    /// `AttachConsole` (a `[u64; 4]` before: the result in the low half of
    /// the first).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AllocReply {
        /// [`alloc_result`], 0 for ATTACH.
        pub result: u32 = 0,
        /// 0.
        pub reserved: u32 = 4,
        /// The console's new handle for each NULL std slot asked for
        /// (stdin, stdout, stderr), 0 for the others.
        pub handles: [u64; 3] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// [`alloc_op::CREATE_PSEUDO`]'s input; the reply is the `HPCON`
    /// (`u64`). Written by kernelbase `CreatePseudoConsole` (a `[u64; 3]`
    /// before, the size and flags packed in the first); read by nt-layer
    /// `console/pseudo.rs` `request` (0, 4, 8, 16).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CreatePseudoRequest {
        pub size: Coord = 0,
        /// [`PSEUDOCONSOLE_INHERIT_CURSOR`] or 0.
        pub flags: u32 = 4,
        /// The input pipe or file handle.
        pub input: u64 = 8,
        /// The output pipe or file handle.
        pub output: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// [`alloc_op::RESIZE_PSEUDO`]'s input: 12 bytes, which the host checks
    /// exactly, so packed to 4 (a `u64` then a `COORD` is 16 bytes
    /// unpacked). Written by kernelbase `ResizePseudoConsole` (the first 12
    /// bytes of a `[u64; 2]` before); read by nt-layer `console/pseudo.rs`
    /// `request` (0, 8).
    #[repr(C, packed(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ResizePseudoRequest {
        pub hpcon: u64 = 0,
        pub size: Coord = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// [`alloc_op::CLOSE_PSEUDO`]'s input. Written by kernelbase
    /// `ClosePseudoConsole`; read by nt-layer `console/pseudo.rs` `request`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ClosePseudoRequest {
        pub hpcon: u64 = 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_record_has_the_bytes_of_the_newtype_before_it() {
        let k = KeyEvent { down: true, repeat: 1, vk: 0x41, scan: 0x1E, ch: u16::from(b'a'), state: 0x10 };
        let b = InputRecord::key(k).bytes();
        // EventType at 0, the hole at 2, then bKeyDown, wRepeatCount,
        // wVirtualKeyCode, wVirtualScanCode, uChar, dwControlKeyState.
        assert_eq!(b, [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0x41, 0, 0x1E, 0, b'a', 0, 0x10, 0, 0, 0]);
        let r = InputRecord::read_from(&b).unwrap();
        assert_eq!(r.as_key(), Some(k));
        assert_eq!(r.with_char(0x82).bytes()[14..16], [0x82, 0]);
        let w = InputRecord::window_size(100, 30).bytes();
        assert_eq!(w, [4, 0, 0, 0, 100, 0, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(InputRecord::read_from(&w).unwrap().as_key(), None);
        assert_eq!(InputRecord::read_from(&w).unwrap().with_char(1).bytes(), w, "not a key record");
    }

    #[test]
    fn a_program_s_record_reads_back_byte_for_byte() {
        let b: [u8; 20] = core::array::from_fn(|i| 0xA0 + i as u8);
        assert_eq!(InputRecord::read_from(&b).unwrap().bytes(), b);
    }

    #[test]
    fn the_blocks_have_the_bytes_kernelbase_wrote_before() {
        // ResizePseudoConsole: `[pc, size]`, its first 12 bytes.
        let r = ResizePseudoRequest { hpcon: 0x0C0F_0000_0010, size: Coord::from_bits(0x001E_0050) };
        let mut b = [0u8; 12];
        r.write_to(&mut b);
        let mut want = [0u8; 12];
        want[..8].copy_from_slice(&0x0C0F_0000_0010u64.to_le_bytes());
        want[8..].copy_from_slice(&0x001E_0050u32.to_le_bytes());
        assert_eq!(b, want);
        // READ_INPUT: `[u64::from(flags), iosb]`.
        let h = InputHeader { flags: read_flag::NOREMOVE, reserved: 0, io_status: 0x1000 };
        let mut b = [0u8; 16];
        h.write_to(&mut b);
        let mut want = [0u8; 16];
        want[..8].copy_from_slice(&u64::from(read_flag::NOREMOVE).to_le_bytes());
        want[8..].copy_from_slice(&0x1000u64.to_le_bytes());
        assert_eq!(b, want);
        // CREATE_PSEUDO: `[size | flags << 32, input, output]`.
        let c = CreatePseudoRequest { size: Coord::from_bits(0x0019_0050), flags: 1, input: 8, output: 12 };
        let mut b = [0u8; 24];
        c.write_to(&mut b);
        assert_eq!(u64::read_from(&b), Some(0x0019_0050 | 1 << 32));
        assert_eq!((u64::read_from(&b[8..]), u64::read_from(&b[16..])), (Some(8), Some(12)));
        // A `COORD` by value: X low.
        assert_eq!(Coord::from_bits(0xFFFF_0005), Coord { x: 5, y: -1 });
        assert_eq!(Coord { x: 5, y: -1 }.to_bits(), 0xFFFF_0005);
    }
}
