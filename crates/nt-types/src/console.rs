//! The console's private call (M9 Task 40 slice 2, D651):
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
