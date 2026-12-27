//! Serial ports (D1305): the device's control codes and their records
//! (`ntddser.h`), and the Win32 records of `winbase.h` that kernelbase's
//! communication functions make of them.

/// `IOCTL_SERIAL_*`: `CTL_CODE(FILE_DEVICE_SERIAL_PORT, n, METHOD_BUFFERED,
/// FILE_ANY_ACCESS)`.
pub mod ioctl {
    const fn code(function: u32) -> u32 {
        (crate::file::device::SERIAL_PORT << 16) | (function << 2)
    }
    pub const SET_BAUD_RATE: u32 = code(1);
    pub const SET_QUEUE_SIZE: u32 = code(2);
    pub const SET_LINE_CONTROL: u32 = code(3);
    pub const SET_BREAK_ON: u32 = code(4);
    pub const SET_BREAK_OFF: u32 = code(5);
    pub const IMMEDIATE_CHAR: u32 = code(6);
    pub const SET_TIMEOUTS: u32 = code(7);
    pub const GET_TIMEOUTS: u32 = code(8);
    pub const SET_DTR: u32 = code(9);
    pub const CLR_DTR: u32 = code(10);
    pub const RESET_DEVICE: u32 = code(11);
    pub const SET_RTS: u32 = code(12);
    pub const CLR_RTS: u32 = code(13);
    pub const SET_XOFF: u32 = code(14);
    pub const SET_XON: u32 = code(15);
    pub const GET_WAIT_MASK: u32 = code(16);
    pub const SET_WAIT_MASK: u32 = code(17);
    pub const WAIT_ON_MASK: u32 = code(18);
    pub const PURGE: u32 = code(19);
    pub const GET_BAUD_RATE: u32 = code(20);
    pub const GET_LINE_CONTROL: u32 = code(21);
    pub const GET_CHARS: u32 = code(22);
    pub const SET_CHARS: u32 = code(23);
    pub const GET_HANDFLOW: u32 = code(24);
    pub const SET_HANDFLOW: u32 = code(25);
    pub const GET_MODEMSTATUS: u32 = code(26);
    pub const GET_COMMSTATUS: u32 = code(27);
    pub const GET_PROPERTIES: u32 = code(29);
    pub const GET_DTRRTS: u32 = code(30);
}

/// `SERIAL_EV_*` (`EV_*`).
pub mod event {
    pub const RXCHAR: u32 = 0x0001;
    pub const RXFLAG: u32 = 0x0002;
    pub const TXEMPTY: u32 = 0x0004;
    pub const CTS: u32 = 0x0008;
    pub const DSR: u32 = 0x0010;
    pub const RLSD: u32 = 0x0020;
    pub const BREAK: u32 = 0x0040;
    pub const ERR: u32 = 0x0080;
    pub const RING: u32 = 0x0100;
    pub const RX80FULL: u32 = 0x0400;
    /// Every bit `ntddser.h` names, a printer's and a provider's too.
    pub const VALID: u32 = 0x1FFF;
}

/// `SERIAL_PURGE_*` (`PURGE_*`).
pub mod purge {
    pub const TXABORT: u32 = 1;
    pub const RXABORT: u32 = 2;
    pub const TXCLEAR: u32 = 4;
    pub const RXCLEAR: u32 = 8;
}

/// `SERIAL_ERROR_*`, in [`SerialStatus::errors`].
pub mod error {
    pub const BREAK: u32 = 1;
    pub const FRAMING: u32 = 2;
    pub const OVERRUN: u32 = 4;
    pub const QUEUE_OVERRUN: u32 = 8;
    pub const PARITY: u32 = 0x10;
}

/// `CE_*`, in `ClearCommError`'s first result.
pub mod comm_error {
    pub const RXOVER: u32 = 1;
    pub const OVERRUN: u32 = 2;
    pub const RXPARITY: u32 = 4;
    pub const FRAME: u32 = 8;
    pub const BREAK: u32 = 0x10;
}

/// `SERIAL_*_STATE`: the modem lines (`MS_*` are the inputs of them).
pub mod line {
    pub const DTR: u32 = 1;
    pub const RTS: u32 = 2;
    pub const CTS: u32 = 0x10;
    pub const DSR: u32 = 0x20;
    pub const RING: u32 = 0x40;
    pub const DCD: u32 = 0x80;
}

/// [`SerialHandflow`]'s flags.
pub mod handflow {
    /// `control`: what drives DTR.
    pub const DTR_MASK: u32 = 3;
    pub const DTR_CONTROL: u32 = 1;
    pub const DTR_HANDSHAKE: u32 = 2;
    pub const CTS_HANDSHAKE: u32 = 8;
    pub const DSR_HANDSHAKE: u32 = 0x10;
    pub const DCD_HANDSHAKE: u32 = 0x20;
    pub const DSR_SENSITIVITY: u32 = 0x40;
    pub const ERROR_ABORT: u32 = 0x8000_0000;
    pub const CONTROL_INVALID: u32 = 0x7FFF_FF84;
    /// `replace`.
    pub const AUTO_TRANSMIT: u32 = 1;
    pub const AUTO_RECEIVE: u32 = 2;
    pub const ERROR_CHAR: u32 = 4;
    pub const NULL_STRIPPING: u32 = 8;
    pub const BREAK_CHAR: u32 = 0x10;
    /// What drives RTS.
    pub const RTS_MASK: u32 = 0xC0;
    pub const RTS_CONTROL: u32 = 0x40;
    pub const RTS_HANDSHAKE: u32 = 0x80;
    pub const TRANSMIT_TOGGLE: u32 = 0xC0;
    pub const XOFF_CONTINUE: u32 = 0x8000_0000;
    pub const REPLACE_INVALID: u32 = 0x7FFF_FF20;
}

/// `SERIAL_TX_WAITING_*`, in [`SerialStatus::hold_reasons`].
pub mod hold {
    pub const TX_XON: u32 = 8;
    pub const TX_BREAK: u32 = 0x20;
}

/// `EscapeCommFunction`'s functions.
pub mod escape {
    pub const SETXOFF: u32 = 1;
    pub const SETXON: u32 = 2;
    pub const SETRTS: u32 = 3;
    pub const CLRRTS: u32 = 4;
    pub const SETDTR: u32 = 5;
    pub const CLRDTR: u32 = 6;
    pub const RESETDEV: u32 = 7;
    pub const SETBREAK: u32 = 8;
    pub const CLRBREAK: u32 = 9;
}

crate::abi_struct! {
    #[layout(size = 3, no_padding, plain)]
    /// `SERIAL_LINE_CONTROL`: `STOP_BIT*` (0 one, 1 one and a half, 2 two),
    /// `*_PARITY` (0 none, odd, even, mark, 4 space), and the data bits.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SerialLineControl {
        pub stop_bits: u8 = 0,
        pub parity: u8 = 1,
        pub word_length: u8 = 2,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `SERIAL_TIMEOUTS`, which is `COMMTIMEOUTS`: milliseconds.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SerialTimeouts {
        pub read_interval: u32 = 0,
        pub read_multiplier: u32 = 4,
        pub read_constant: u32 = 8,
        pub write_multiplier: u32 = 12,
        pub write_constant: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `SERIAL_QUEUE_SIZE`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SerialQueueSize {
        pub input: u32 = 0,
        pub output: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 6, no_padding, plain)]
    /// `SERIAL_CHARS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SerialChars {
        pub eof: u8 = 0,
        pub error: u8 = 1,
        pub break_char: u8 = 2,
        pub event: u8 = 3,
        pub xon: u8 = 4,
        pub xoff: u8 = 5,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `SERIAL_HANDFLOW` ([`handflow`]).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SerialHandflow {
        pub control: u32 = 0,
        pub replace: u32 = 4,
        pub xon_limit: i32 = 8,
        pub xoff_limit: i32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `SERIAL_STATUS`, with its padding.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SerialStatus {
        /// [`error`].
        pub errors: u32 = 0,
        /// [`hold`], which are also `COMSTAT`'s first seven flags' values.
        pub hold_reasons: u32 = 4,
        pub in_queue: u32 = 8,
        pub out_queue: u32 = 12,
        pub eof_received: u8 = 16,
        pub wait_for_immediate: u8 = 17,
        pub _reserved: u16 = 18,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `COMSTAT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ComStat {
        pub flags: u32 = 0,
        pub in_queue: u32 = 4,
        pub out_queue: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `SERIAL_COMMPROP`, which is `COMMPROP`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CommProp {
        pub packet_length: u16 = 0,
        pub packet_version: u16 = 2,
        pub service_mask: u32 = 4,
        pub _reserved: u32 = 8,
        pub max_tx_queue: u32 = 12,
        pub max_rx_queue: u32 = 16,
        pub max_baud: u32 = 20,
        pub subtype: u32 = 24,
        pub capabilities: u32 = 28,
        pub settable_params: u32 = 32,
        pub settable_baud: u32 = 36,
        pub settable_data: u16 = 40,
        pub settable_stop_parity: u16 = 42,
        pub tx_queue: u32 = 44,
        pub rx_queue: u32 = 48,
        pub specific1: u32 = 52,
        pub specific2: u32 = 56,
        pub char0: u16 = 60,
        pub _padding: u16 = 62,
    }
}

/// [`CommProp`]'s constants.
pub mod prop {
    pub const SERIALCOMM: u32 = 1;
    pub const RS232: u32 = 1;
    /// `PCF_*`.
    pub const DTRDSR: u32 = 1;
    pub const RTSCTS: u32 = 2;
    pub const CD: u32 = 4;
    pub const PARITY_CHECK: u32 = 8;
    pub const XONXOFF: u32 = 0x10;
    pub const SETXCHAR: u32 = 0x20;
    pub const TOTALTIMEOUTS: u32 = 0x40;
    pub const INTTIMEOUTS: u32 = 0x80;
    /// `SP_PARITY`, `SP_BAUD`, `SP_DATABITS`, `SP_STOPBITS`, `SP_HANDSHAKING`
    /// and `SP_PARITY_CHECK`; `SP_RLSD` is a modem's.
    pub const SETTABLE: u32 = 0x3F;
    pub const SETTABLE_CD: u32 = 0x40;
    /// `BAUD_USER`, and every `BAUD_*`.
    pub const BAUD_USER: u32 = 0x1000_0000;
    pub const BAUD_ALL: u32 = 0x1007_FFFF;
    /// `DATABITS_5` to `DATABITS_8`.
    pub const DATA_ALL: u16 = 0xF;
    /// `STOPBITS_*` and `PARITY_*`, all.
    pub const STOP_PARITY_ALL: u16 = 0x1F07;
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// `DCB`; `rtl::comm` reads and writes its flags.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Dcb {
        pub length: u32 = 0,
        pub baud: u32 = 4,
        /// `fBinary` in bit 0 to `fAbortOnError` in bit 14.
        pub flags: u32 = 8,
        pub _reserved: u16 = 12,
        pub xon_limit: u16 = 14,
        pub xoff_limit: u16 = 16,
        pub byte_size: u8 = 18,
        pub parity: u8 = 19,
        pub stop_bits: u8 = 20,
        pub xon: u8 = 21,
        pub xoff: u8 = 22,
        pub error: u8 = 23,
        pub eof: u8 = 24,
        pub event: u8 = 25,
        pub _reserved1: u16 = 26,
    }
}

crate::abi_struct! {
    #[layout(size = 52, no_padding, plain)]
    /// `COMMCONFIG`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CommConfig {
        pub size: u32 = 0,
        pub version: u16 = 4,
        pub _reserved: u16 = 6,
        pub dcb: Dcb = 8,
        pub subtype: u32 = 36,
        pub provider_offset: u32 = 40,
        pub provider_size: u32 = 44,
        pub provider_data: u16 = 48,
        pub _padding: u16 = 50,
    }
}
