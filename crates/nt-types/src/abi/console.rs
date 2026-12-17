//! The console structures of `wincontypes.h` and `consoleapi2.h` (x64):
//! what the console functions take from and give to programs, and what
//! minwine's private console call carries inside its request and reply
//! blocks (`nt_types::console`, D692).
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets minwine used before these structs: the
//! `nt_types::console::screen_info` module (`CONSOLE_SCREEN_BUFFER_INFOEX`),
//! the 20-byte `InputRecord` newtype's literals (`INPUT_RECORD`), and
//! kernelbase `console.rs` and nt-layer `console/output.rs` (`COORD`,
//! `SMALL_RECT`, `CHAR_INFO` at `[0, 2, 4, 6]` and `+ 2`). None has a hole.

use super::Plain;

crate::abi_struct! {
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `COORD` (`wincontypes.h`): a cell's column and row, or a size in
    /// cells. Passed by value as its 32 bits, `X` low
    /// ([`from_bits`](Self::from_bits)).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Coord {
        pub x: i16 = 0 | 0x0,
        pub y: i16 = 2 | 0x2,
    }
}

impl Coord {
    /// The `COORD` a by-value argument's low 32 bits hold: `X` in bits 0
    /// to 15, `Y` in 16 to 31.
    pub const fn from_bits(v: u32) -> Coord {
        Coord { x: v as u16 as i16, y: (v >> 16) as u16 as i16 }
    }

    /// The 32 bits a by-value `COORD` is passed as.
    pub const fn to_bits(self) -> u32 {
        (self.x as u16 as u32) | (self.y as u16 as u32) << 16
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `SMALL_RECT` (`wincontypes.h`): inclusive cell coordinates. Before:
    /// kernelbase `read_rect`/`write_rect` (`[0, 2, 4, 6]`) and its two
    /// `u32` halves at 0 and 4; nt-layer `output.rs` `rect_arg` and
    /// `rect_bytes`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SmallRect {
        pub left: i16 = 0 | 0x0,
        pub top: i16 = 2 | 0x2,
        pub right: i16 = 4 | 0x4,
        pub bottom: i16 = 6 | 0x6,
    }
}

crate::abi_struct! {
    #[layout(size = 4, x86 = 0x4, no_padding, plain)]
    /// `CHAR_INFO` (`wincontypes.h`): a cell. `Char` is a union of the
    /// `WCHAR UnicodeChar` and the `CHAR AsciiChar` in its low byte; the
    /// A forms use the low byte. Before: nt-layer `output.rs` (the
    /// character at 0, the attribute at 2) and kernelbase's 4-byte copies.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CharInfo {
        /// `Char.UnicodeChar` (`Char.AsciiChar` its low byte).
        pub char_: u16 = 0 | 0x0,
        pub attributes: u16 = 2 | 0x2,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `CONSOLE_CURSOR_INFO` (`consoleapi2.h`). kernelbase passes the
    /// program's pointer straight to the console call; nt-layer reads it
    /// (`SET_CURSOR_INFO`) and writes it (`GET_CURSOR_INFO`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ConsoleCursorInfo {
        /// `DWORD dwSize`: 1 to 100.
        pub size: u32 = 0 | 0x0,
        /// `BOOL bVisible`.
        pub visible: u32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x10, no_padding, plain)]
    /// `CONSOLE_READCONSOLE_CONTROL` (`consoleapi.h`), `ReadConsoleW`'s
    /// last argument. kernelbase reads `nInitialChars` and
    /// `dwCtrlWakeupMask` (4, 8 before) and writes `dwControlKeyState`
    /// (12); `nLength` is never read.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ConsoleReadConsoleControl {
        pub length: u32 = 0 | 0x0,
        pub initial_chars: u32 = 4 | 0x4,
        pub ctrl_wakeup_mask: u32 = 8 | 0x8,
        pub control_key_state: u32 = 12 | 0xC,
    }
}

crate::abi_struct! {
    #[layout(size = 22, x86 = 0x16, no_padding, plain)]
    /// `CONSOLE_SCREEN_BUFFER_INFO` (`consoleapi2.h`): the fields of
    /// [`ConsoleScreenBufferInfoEx`] from `dwSize` to
    /// `dwMaximumWindowSize`, in the same order (the Ex structure's bytes 4
    /// to 26, which kernelbase copied before).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ConsoleScreenBufferInfo {
        pub size: Coord = 0 | 0x0,
        pub cursor_position: Coord = 4 | 0x4,
        pub attributes: u16 = 8 | 0x8,
        pub window: SmallRect = 10 | 0xA,
        pub maximum_window_size: Coord = 18 | 0x12,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 0x60, no_padding, plain)]
    /// `CONSOLE_SCREEN_BUFFER_INFOEX` (`consoleapi2.h`): `GET_SCREEN_INFO`'s
    /// reply, which nt-layer `output.rs` `screen_info` writes whole with
    /// `cbSize` set, and kernelbase reads (`GetConsoleScreenBufferInfo`,
    /// `buffer_width`) or lets the console write into the program's
    /// structure (`GetConsoleScreenBufferInfoEx`). Before: the
    /// `console::screen_info` offsets (0, 4, 8, 12, 14, 22, 26, 28, 32) and
    /// `SCREEN_INFO_SIZE` 96.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ConsoleScreenBufferInfoEx {
        /// `ULONG cbSize`: 96.
        pub cb_size: u32 = 0 | 0x0,
        pub size: Coord = 4 | 0x4,
        pub cursor_position: Coord = 8 | 0x8,
        pub attributes: u16 = 12 | 0xC,
        pub window: SmallRect = 14 | 0xE,
        pub maximum_window_size: Coord = 22 | 0x16,
        pub popup_attributes: u16 = 26 | 0x1A,
        /// `BOOL bFullscreenSupported`.
        pub fullscreen_supported: u32 = 28 | 0x1C,
        /// `COLORREF ColorTable[16]`.
        pub color_table: [u32; 16] = 32 | 0x20,
    }
}

impl ConsoleScreenBufferInfoEx {
    /// The `CONSOLE_SCREEN_BUFFER_INFO` these fields make.
    pub const fn basic(&self) -> ConsoleScreenBufferInfo {
        ConsoleScreenBufferInfo {
            size: self.size,
            cursor_position: self.cursor_position,
            attributes: self.attributes,
            window: self.window,
            maximum_window_size: self.maximum_window_size,
        }
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `KEY_EVENT_RECORD` (`wincontypes.h`), the `KeyEvent` arm of
    /// [`InputRecord`]'s `Event`. Before: the record's bytes 4 to 20.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyEventRecord {
        /// `BOOL bKeyDown`.
        pub key_down: u32 = 0,
        pub repeat_count: u16 = 4,
        pub virtual_key_code: u16 = 6,
        pub virtual_scan_code: u16 = 8,
        /// `uChar.UnicodeChar` (`uChar.AsciiChar` its low byte).
        pub char_: u16 = 10,
        pub control_key_state: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 0x14, no_padding, plain)]
    /// `INPUT_RECORD` (`wincontypes.h`): `EventType`, the two bytes before
    /// the union (kept as they came, so a record a program writes reads
    /// back byte for byte), and the 16-byte `Event` union, whose arm
    /// `EventType` names: [`KeyEventRecord`] for `KEY_EVENT`, a [`Coord`]
    /// for `WINDOW_BUFFER_SIZE_EVENT`; the others are queued as their
    /// bytes. 4-aligned as the SDK's (the union holds `DWORD`s). Before: a
    /// `[u8; 20]` newtype with literal offsets 4 to 16. Written by nt-layer
    /// (`vt.rs`, `refresh_size`, `WRITE_INPUT`) into the console record's
    /// queue and read back from it as its 20 bytes; kernelbase copies whole
    /// records.
    #[repr(C, align(4))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InputRecord {
        pub event_type: u16 = 0 | 0x0,
        /// The hole before the union: zero in what minwine makes, as the
        /// program wrote it otherwise.
        pub _pad0: u16 = 2 | 0x2,
        /// `Event`, as its bytes; [`InputRecord::key_event`] and
        /// [`InputRecord::window_buffer_size`] read its arms.
        pub event: [u8; 16] = 4 | 0x4,
    }
}

impl InputRecord {
    /// The `KeyEvent` arm (whatever `EventType` says).
    pub fn key_event(&self) -> KeyEventRecord {
        KeyEventRecord::read_from(&self.event).expect("the union holds a KEY_EVENT_RECORD")
    }

    /// The `WindowBufferSizeEvent` arm's `dwSize` (whatever `EventType`
    /// says).
    pub fn window_buffer_size(&self) -> Coord {
        Coord::read_from(&self.event).expect("the union holds a COORD")
    }

    /// A record of `event_type` whose union is `arm`, the rest of it zero.
    pub fn of<T: Plain>(event_type: u16, arm: &T) -> InputRecord {
        let mut event = [0u8; 16];
        arm.write_to(&mut event);
        InputRecord { event_type, _pad0: 0, event }
    }

    /// The record's 20 bytes, as the console record's queue keeps them.
    pub fn bytes(&self) -> [u8; 20] {
        let mut b = [0u8; 20];
        self.write_to(&mut b);
        b
    }
}
