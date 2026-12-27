//! The communication functions' part without a device (D1305): the `DCB` and
//! what the serial device keeps of it, and `BuildCommDCB`'s strings.

use nt_types::serial::{
    ComStat, Dcb, SerialChars, SerialHandflow, SerialLineControl, SerialStatus, SerialTimeouts, comm_error, error,
    handflow as h,
};

/// `DCB`'s flags.
pub mod flag {
    pub const BINARY: u32 = 1;
    pub const PARITY: u32 = 1 << 1;
    pub const OUTX_CTS: u32 = 1 << 2;
    pub const OUTX_DSR: u32 = 1 << 3;
    /// `fDtrControl`: `DTR_CONTROL_*`, two bits.
    pub const DTR_SHIFT: u32 = 4;
    pub const DSR_SENSITIVITY: u32 = 1 << 6;
    pub const TX_CONTINUE: u32 = 1 << 7;
    pub const OUTX: u32 = 1 << 8;
    pub const INX: u32 = 1 << 9;
    pub const ERROR_CHAR: u32 = 1 << 10;
    pub const NULL: u32 = 1 << 11;
    /// `fRtsControl`: `RTS_CONTROL_*`, two bits.
    pub const RTS_SHIFT: u32 = 12;
    pub const ABORT_ON_ERROR: u32 = 1 << 14;
}
/// `DTR_CONTROL_*` and `RTS_CONTROL_*`.
pub const CONTROL_ENABLE: u32 = 1;
pub const CONTROL_HANDSHAKE: u32 = 2;
pub const RTS_TOGGLE: u32 = 3;

/// The flags of a DCB, the flags of the device's handshake, for those that are
/// one for one: in `SERIAL_HANDFLOW.ControlHandShake`, in `FlowReplace`.
const CONTROL: [(u32, u32); 4] = [
    (flag::OUTX_CTS, h::CTS_HANDSHAKE),
    (flag::OUTX_DSR, h::DSR_HANDSHAKE),
    (flag::DSR_SENSITIVITY, h::DSR_SENSITIVITY),
    (flag::ABORT_ON_ERROR, h::ERROR_ABORT),
];
const REPLACE: [(u32, u32); 5] = [
    (flag::TX_CONTINUE, h::XOFF_CONTINUE),
    (flag::OUTX, h::AUTO_TRANSMIT),
    (flag::INX, h::AUTO_RECEIVE),
    (flag::ERROR_CHAR, h::ERROR_CHAR),
    (flag::NULL, h::NULL_STRIPPING),
];

/// What the device keeps of a `DCB`, besides the speed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub line: SerialLineControl,
    pub chars: SerialChars,
    pub handflow: SerialHandflow,
}

/// `SetCommState`: the device's parts of `d`; `None` for a control of DTR that
/// is none.
pub fn parts(d: &Dcb) -> Option<Parts> {
    let pick = |map: &[(u32, u32)]| map.iter().filter(|m| d.flags & m.0 != 0).fold(0, |all, m| all | m.1);
    let dtr = match d.flags >> flag::DTR_SHIFT & 3 {
        3 => return None,
        dtr => dtr,
    };
    let mut replace = pick(&REPLACE) | (d.flags >> flag::RTS_SHIFT & 3) << 6;
    // Learn: bad characters are replaced only while parity is checked.
    if d.flags & flag::PARITY == 0 {
        replace &= !h::ERROR_CHAR;
    }
    Some(Parts {
        line: SerialLineControl { stop_bits: d.stop_bits, parity: d.parity, word_length: d.byte_size },
        chars: SerialChars { eof: d.eof, error: d.error, break_char: 0, event: d.event, xon: d.xon, xoff: d.xoff },
        handflow: SerialHandflow {
            control: pick(&CONTROL) | dtr,
            replace,
            xon_limit: d.xon_limit.into(),
            xoff_limit: d.xoff_limit.into(),
        },
    })
}

/// `GetCommState`.
pub fn dcb(baud: u32, p: &Parts) -> Dcb {
    let pick = |map: &[(u32, u32)], from: u32| map.iter().filter(|m| from & m.1 != 0).fold(0, |all, m| all | m.0);
    let limit = |l: i32| l.clamp(0, u16::MAX.into()) as u16;
    Dcb {
        length: size_of::<Dcb>() as u32,
        baud,
        flags: flag::BINARY
            | if p.line.parity != 0 { flag::PARITY } else { 0 }
            | pick(&CONTROL, p.handflow.control)
            | pick(&REPLACE, p.handflow.replace)
            | (p.handflow.control & h::DTR_MASK) << flag::DTR_SHIFT
            | (p.handflow.replace & h::RTS_MASK) >> 6 << flag::RTS_SHIFT,
        xon_limit: limit(p.handflow.xon_limit),
        xoff_limit: limit(p.handflow.xoff_limit),
        byte_size: p.line.word_length,
        parity: p.line.parity,
        stop_bits: p.line.stop_bits,
        xon: p.chars.xon,
        xoff: p.chars.xoff,
        error: p.chars.error,
        eof: p.chars.eof,
        event: p.chars.event,
        ..Dcb::default()
    }
}

/// `ClearCommError`: the `CE_*` errors and the `COMSTAT` of a status.
pub fn status(s: &SerialStatus) -> (u32, ComStat) {
    let errors = [
        (error::BREAK, comm_error::BREAK),
        (error::FRAMING, comm_error::FRAME),
        (error::OVERRUN, comm_error::OVERRUN),
        (error::QUEUE_OVERRUN, comm_error::RXOVER),
        (error::PARITY, comm_error::RXPARITY),
    ];
    // `fCtsHold`, `fDsrHold`, `fRlsdHold`, `fXoffHold` and `fXoffSent` are the
    // first five reasons; then come `fEof` and `fTxim`.
    let flags = s.hold_reasons & 0x1F
        | if s.eof_received != 0 { 1 << 5 } else { 0 }
        | if s.wait_for_immediate != 0 { 1 << 6 } else { 0 };
    (
        errors.iter().filter(|e| s.errors & e.0 != 0).fold(0, |all, e| all | e.1),
        ComStat { flags, in_queue: s.in_queue, out_queue: s.out_queue },
    )
}

/// The longest definition [`build`] reads.
const MAX: usize = 256;

fn number(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) { None } else { s.parse().ok() }
}

/// A speed, or its first two digits (Learn's `BuildCommDCBAndTimeouts`).
fn baud(s: &str) -> Option<u32> {
    Some(match number(s)? {
        0 => return None,
        11 => 110,
        15 => 150,
        30 => 300,
        60 => 600,
        12 => 1200,
        24 => 2400,
        48 => 4800,
        96 => 9600,
        19 => 19200,
        n => n,
    })
}

fn parity(s: &str) -> Option<u8> {
    Some(match s {
        "n" => 0,
        "o" => 1,
        "e" => 2,
        "m" => 3,
        "s" => 4,
        _ => return None,
    })
}

fn data(s: &str) -> Option<u8> {
    number(s).filter(|n| (5..=8).contains(n)).map(|n| n as u8)
}

fn stop(s: &str) -> Option<u8> {
    Some(match s {
        "1" => 0,
        "1.5" => 1,
        "2" => 2,
        _ => return None,
    })
}

fn switch(s: &str) -> Option<bool> {
    match s {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// `BuildCommDCBAndTimeouts` (Learn, and native run 52106714478 where it says
/// otherwise, D1416): `d` changed as the definition says, and the timeouts it
/// names. `None` for one that is not in either form of the `mode` command's
/// syntax; a device's name before it, a space before it and the `hs` and `tg`
/// that `mode` takes are not in it. An empty definition is one.
pub fn build(def: impl Iterator<Item = u16>, d: &Dcb) -> Option<(Dcb, Option<SerialTimeouts>)> {
    let mut buf = [0u8; MAX];
    let mut n = 0;
    for u in def {
        let c = u8::try_from(u).ok().filter(u8::is_ascii)?;
        *buf.get_mut(n)? = c.to_ascii_lowercase();
        n += 1;
    }
    let s = core::str::from_utf8(&buf[..n]).ok()?.trim_end();
    if s.starts_with(' ') {
        return None;
    }
    let mut out = *d;
    let (mut speed, mut stops, mut timeouts) = (None, None, None);
    let mut set = |mask: u32, value: u32| out.flags = out.flags & !mask | value;
    if s.is_empty() || s.contains('=') {
        // Only what is named changes.
        for item in s.split_ascii_whitespace() {
            let (key, value) = item.split_once('=')?;
            let mut switched = |mask: u32, bits: u32| switch(value).map(|on| set(mask, if on { bits } else { 0 }));
            match key {
                "baud" => speed = Some(baud(value)?),
                "parity" => out.parity = parity(value)?,
                "data" => out.byte_size = data(value)?,
                "stop" => stops = Some(stop(value)?),
                "to" => {
                    let write_constant = if switch(value)? { 60_000 } else { 0 };
                    timeouts = Some(SerialTimeouts { write_constant, ..SerialTimeouts::default() });
                }
                "xon" => switched(flag::OUTX | flag::INX, flag::OUTX | flag::INX)?,
                "odsr" => switched(flag::OUTX_DSR, flag::OUTX_DSR)?,
                "octs" => switched(flag::OUTX_CTS, flag::OUTX_CTS)?,
                "idsr" => switched(flag::DSR_SENSITIVITY, flag::DSR_SENSITIVITY)?,
                "dtr" => switched(3 << flag::DTR_SHIFT, CONTROL_ENABLE << flag::DTR_SHIFT)?,
                "rts" => switched(3 << flag::RTS_SHIFT, CONTROL_ENABLE << flag::RTS_SHIFT)?,
                _ => return None,
            }
        }
    } else {
        // The older form: `9600,n,8,1`, and `x` or `p` after it. An empty field
        // leaves its member; there is no flow control unless it is asked for.
        let lines = 3 << flag::DTR_SHIFT | 3 << flag::RTS_SHIFT;
        let raised = |c: u32| c << flag::DTR_SHIFT | c << flag::RTS_SHIFT;
        set(flag::OUTX_CTS | flag::OUTX_DSR | flag::OUTX | flag::INX | lines, raised(CONTROL_ENABLE));
        for (i, field) in s.split(',').map(str::trim).enumerate() {
            match (i, field) {
                (0..=4, "") => {}
                (0, f) => speed = Some(baud(f)?),
                (1, f) => out.parity = parity(f)?,
                (2, f) => out.byte_size = data(f)?,
                (3, f) => stops = Some(stop(f)?),
                (4, "x") => out.flags |= flag::OUTX | flag::INX,
                (4, "p") => {
                    out.flags = out.flags & !lines | raised(CONTROL_HANDSHAKE) | flag::OUTX_CTS | flag::OUTX_DSR;
                }
                _ => return None,
            }
        }
    }
    if let Some(b) = speed {
        out.baud = b;
    }
    // One stop bit, or two for 110 baud, unless the string says another number.
    out.stop_bits = stops.unwrap_or(if speed == Some(110) { 2 } else { 0 });
    Some((out, timeouts))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    fn built(s: &str) -> Option<(Dcb, Option<SerialTimeouts>)> {
        build(s.encode_utf16(), &Dcb { length: 28, baud: 1, flags: 0xFFFF_FFFF, xon: 7, ..Dcb::default() })
    }

    #[test]
    fn a_dcb_survives_the_device() {
        let d = Dcb {
            length: 28,
            baud: 9600,
            flags: flag::BINARY
                | flag::PARITY
                | flag::OUTX_CTS
                | flag::OUTX
                | flag::NULL
                | flag::ERROR_CHAR
                | CONTROL_ENABLE << flag::DTR_SHIFT
                | CONTROL_HANDSHAKE << flag::RTS_SHIFT,
            xon_limit: 100,
            xoff_limit: 200,
            byte_size: 7,
            parity: 2,
            stop_bits: 2,
            xon: 1,
            xoff: 2,
            error: 3,
            eof: 4,
            event: 5,
            ..Dcb::default()
        };
        let p = parts(&d).unwrap();
        assert_eq!(p.handflow.control, h::CTS_HANDSHAKE | h::DTR_CONTROL);
        assert_eq!(p.handflow.replace, h::AUTO_TRANSMIT | h::NULL_STRIPPING | h::ERROR_CHAR | h::RTS_HANDSHAKE);
        assert_eq!(dcb(9600, &p), d);
        // No parity, no replaced characters; a DTR control of 3 is none.
        let p = parts(&Dcb { flags: flag::ERROR_CHAR, ..d }).unwrap();
        assert_eq!(p.handflow.replace, 0);
        assert_eq!(parts(&Dcb { flags: 3 << flag::DTR_SHIFT, ..d }), None);
    }

    #[test]
    fn a_status_becomes_a_comstat() {
        let s = SerialStatus { errors: 0x1F, hold_reasons: 0x28, in_queue: 3, out_queue: 4, ..Default::default() };
        assert_eq!(status(&s), (0x1F, ComStat { flags: 8, in_queue: 3, out_queue: 4 }));
        assert_eq!(status(&SerialStatus { errors: error::FRAMING, ..Default::default() }).0, comm_error::FRAME);
        assert_eq!(status(&SerialStatus { errors: error::QUEUE_OVERRUN, ..Default::default() }).0, comm_error::RXOVER);
    }

    /// The members a definition may change, as the run prints them.
    type Told = (u32, u8, u8, u8, [u32; 7]);

    fn told(d: &Dcb) -> Told {
        let on = |f: u32| u32::from(d.flags & f != 0);
        let two = |shift: u32| d.flags >> shift & 3;
        let flow = [
            two(flag::DTR_SHIFT),
            two(flag::RTS_SHIFT),
            on(flag::OUTX_CTS),
            on(flag::OUTX_DSR),
            on(flag::DSR_SENSITIVITY),
            on(flag::OUTX),
            on(flag::INX),
        ];
        (d.baud, d.byte_size, d.parity, d.stop_bits, flow)
    }

    /// Native run 52106714478, `m11_waves_open_probe`, section `dcb`: into a
    /// structure of zeroes and into one with every member set.
    #[test]
    fn the_runs_definitions() {
        const SET: Told = (300, 5, 3, 1, [2, 3, 1, 1, 1, 1, 1]);
        let full = Dcb {
            length: 28,
            baud: 300,
            byte_size: 5,
            parity: 3,
            stop_bits: 1,
            flags: !(1 << flag::DTR_SHIFT),
            ..Dcb::default()
        };
        assert_eq!(told(&full), SET);
        let named = SET.4;
        let old = [1, 1, 0, 0, 1, 0, 0];
        for (def, want) in [
            ("baud=19", (19200, 5, 3, 0, named)),
            ("baud=96", (9600, 5, 3, 0, named)),
            ("baud=11", (110, 5, 3, 2, named)),
            ("baud=1", (1, 5, 3, 0, named)),
            ("baud=115", (115, 5, 3, 0, named)),
            ("baud=9600  ", (9600, 5, 3, 0, named)),
            ("BAUD=9600 PARITY=E", (9600, 5, 2, 0, named)),
            ("data=7", (300, 7, 3, 0, named)),
            ("stop=1.5", (300, 5, 3, 1, named)),
            ("baud=110 stop=1", (110, 5, 3, 0, named)),
            ("baud=9600 baud=1200", (1200, 5, 3, 0, named)),
            ("dtr=on", (300, 5, 3, 0, [1, 3, 1, 1, 1, 1, 1])),
            ("dtr=off", (300, 5, 3, 0, [0, 3, 1, 1, 1, 1, 1])),
            ("rts=on", (300, 5, 3, 0, [2, 1, 1, 1, 1, 1, 1])),
            ("rts=off", (300, 5, 3, 0, [2, 0, 1, 1, 1, 1, 1])),
            ("xon=off", (300, 5, 3, 0, [2, 3, 1, 1, 1, 0, 0])),
            ("to=on", (300, 5, 3, 0, named)),
            ("", (300, 5, 3, 0, named)),
            ("9600", (9600, 5, 3, 0, old)),
            ("9600,e", (9600, 5, 2, 0, old)),
            ("9600,n,8", (9600, 8, 0, 0, old)),
            ("9600,n,8,1.5", (9600, 8, 0, 1, old)),
            ("9600,n,8,1,", (9600, 8, 0, 0, old)),
            ("9600,,8,1", (9600, 8, 3, 0, old)),
            ("110,n,8", (110, 8, 0, 2, old)),
            ("19,n,8,1", (19200, 8, 0, 0, old)),
            ("9600,n,8,1,x", (9600, 8, 0, 0, [1, 1, 0, 0, 1, 1, 1])),
            ("9600,n,8,1,p", (9600, 8, 0, 0, [2, 2, 1, 1, 1, 0, 0])),
        ] {
            let (d, _) = build(def.encode_utf16(), &full).unwrap();
            assert_eq!(told(&d), want, "{def}");
            assert_eq!(d.flags & flag::PARITY, flag::PARITY, "{def}");
        }
        for (def, want) in [
            ("octs=on", [0, 0, 1, 0, 0, 0, 0]),
            ("odsr=on", [0, 0, 0, 1, 0, 0, 0]),
            ("idsr=on", [0, 0, 0, 0, 1, 0, 0]),
            ("xon=on", [0, 0, 0, 0, 0, 1, 1]),
            ("rts=on", [0, 1, 0, 0, 0, 0, 0]),
            ("parity=n", [0; 7]),
        ] {
            assert_eq!(told(&build(def.encode_utf16(), &Dcb::default()).unwrap().0).4, want, "{def}");
        }
    }

    #[test]
    fn the_timeouts_are_told() {
        let of = |s: &str| built(s).unwrap().1;
        assert_eq!(of("baud=1200"), None);
        assert_eq!(of("to=on"), Some(SerialTimeouts { write_constant: 60_000, ..Default::default() }));
        assert_eq!(of("to=off"), Some(SerialTimeouts::default()));
    }

    #[test]
    fn what_is_no_definition_is_refused() {
        for s in [
            // The run's.
            "COM1",
            "COM1:",
            "COM1: 9600,n,8,1",
            "COM1:9600,n,8,1",
            "COM1: baud=9600",
            "  9600,n,8,1",
            "  baud=9600",
            "baud = 9600",
            "dtr=hs",
            "rts=hs",
            "rts=tg",
            "9600,n,8,1 dtr=off",
            // Inferred, but for the data bits.
            "baud",
            "baud=",
            "baud=0",
            "baud=+9600",
            "baud=9600x",
            "baud=9600,n,8,1",
            "parity=q",
            "data=4",
            "data=9",
            "stop=3",
            "dtr=tg",
            "xon=yes",
            "9600,n,8,1,y",
            "9600,n,8,1,x,x",
            "hello",
            "baud=99999999999",
            "b\u{e4}ud=1",
        ] {
            assert_eq!(built(s), None, "{s}");
        }
        assert_eq!(built(&"x".repeat(5000)), None);
    }
}
