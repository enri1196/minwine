//! The communication functions (D1305): `ntddser.h`'s codes to the port a
//! handle is, and what `rtl::comm` makes of their records. A handle to
//! something else has the error of a device that does not know the code.

use guest_common::field;
use guest_common::ptr::{GuestPtr, Pod, addr_of, write_u32};
use nt_types::abi::Overlapped;
use nt_types::serial::{
    CommConfig, CommProp, Dcb, SerialChars, SerialHandflow, SerialLineControl, SerialQueueSize, SerialStatus,
    SerialTimeouts, escape, handflow, ioctl, line, prop,
};
use nt_types::{Ptr, SPtr, wide, wide_s};
use rtl::comm::{self as rules, Parts};

use crate::base::{FALSE, IoStatusBlock, TRUE, bool_of, err, fail};
use crate::file::STATUS_PENDING;
use crate::imports;

const ERROR_IO_PENDING: u32 = 997;

/// `NtDeviceIoControlFile` without an `OVERLAPPED`: none of these codes waits
/// but `WAIT_ON_MASK`, which waits on the file if it is an asynchronous one.
fn request(h: u64, code: u32, input: (u64, usize), output: (u64, usize)) -> u32 {
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtDeviceIoControlFile(
        h,
        0,
        0,
        0,
        addr_of(&mut iosb),
        code,
        input.0,
        input.1 as u32,
        output.0,
        output.1 as u32,
    );
    if s != STATUS_PENDING {
        return s;
    }
    imports::NtWaitForSingleObject(h, 0, 0);
    wide(iosb.status) as u32
}

fn get<T: Pod + Default>(h: u64, code: u32) -> Result<T, u32> {
    let mut v = T::default();
    match request(h, code, (0, 0), (addr_of(&mut v), size_of::<T>())) {
        0 => Ok(v),
        s => Err(s),
    }
}

fn set<T: Pod>(h: u64, code: u32, mut v: T) -> Result<(), u32> {
    match request(h, code, (addr_of(&mut v), size_of::<T>()), (0, 0)) {
        0 => Ok(()),
        s => Err(s),
    }
}

/// TRUE, or FALSE with the error of the status.
fn done(r: Result<(), u32>) -> u32 {
    r.map_or_else(bool_of, |()| TRUE)
}

/// Copy a `T` of the port to the program.
fn give<T: Pod + Default>(h: SPtr, code: u32, to: Ptr) -> u32 {
    done(get::<T>(wide_s(h), code).map(|v| GuestPtr::new(wide(to)).write(v)))
}

fn parts_of(h: u64) -> Result<(u32, Parts), u32> {
    Ok((
        get(h, ioctl::GET_BAUD_RATE)?,
        Parts {
            line: get(h, ioctl::GET_LINE_CONTROL)?,
            chars: get(h, ioctl::GET_CHARS)?,
            handflow: get(h, ioctl::GET_HANDFLOW)?,
        },
    ))
}

fn set_parts(h: u64, baud: u32, p: &Parts) -> Result<(), u32> {
    set(h, ioctl::SET_BAUD_RATE, baud)?;
    set::<SerialLineControl>(h, ioctl::SET_LINE_CONTROL, p.line)?;
    // XON and XOFF have to be characters while they are in use: they come
    // before the flow control that starts to use them, after one that stops.
    if p.handflow.replace & (handflow::AUTO_TRANSMIT | handflow::AUTO_RECEIVE) != 0 {
        set::<SerialChars>(h, ioctl::SET_CHARS, p.chars)?;
        return set::<SerialHandflow>(h, ioctl::SET_HANDFLOW, p.handflow);
    }
    set::<SerialHandflow>(h, ioctl::SET_HANDFLOW, p.handflow)?;
    set::<SerialChars>(h, ioctl::SET_CHARS, p.chars)
}

/// `BOOL GetCommState(HANDLE hFile, LPDCB lpDCB)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommState(h: SPtr, d: Ptr) -> u32 {
    done(parts_of(wide_s(h)).map(|(baud, p)| GuestPtr::<Dcb>::new(wide(d)).write(rules::dcb(baud, &p))))
}

/// `BOOL SetCommState(HANDLE hFile, LPDCB lpDCB)`: all of it, or on failure
/// the port as it was. `DCBlength` and `fBinary` are not looked at (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetCommState(h: SPtr, d: Ptr) -> u32 {
    let h = wide_s(h);
    let d = GuestPtr::<Dcb>::new(wide(d)).read();
    let (baud, was) = match parts_of(h) {
        Ok(v) => v,
        Err(s) => return bool_of(s),
    };
    let Some(p) = rules::parts(&d) else { return fail(err::INVALID_PARAMETER) };
    match set_parts(h, d.baud, &p) {
        Ok(()) => TRUE,
        Err(s) => {
            // What failed is the first error; the way back is one the port
            // has been at.
            let _ = set_parts(h, baud, &was);
            bool_of(s)
        }
    }
}

/// `BOOL GetCommTimeouts(HANDLE hFile, LPCOMMTIMEOUTS lpCommTimeouts)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommTimeouts(h: SPtr, t: Ptr) -> u32 {
    give::<SerialTimeouts>(h, ioctl::GET_TIMEOUTS, t)
}

/// `BOOL SetCommTimeouts(HANDLE hFile, LPCOMMTIMEOUTS lpCommTimeouts)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCommTimeouts(h: SPtr, t: Ptr) -> u32 {
    done(set(wide_s(h), ioctl::SET_TIMEOUTS, GuestPtr::<SerialTimeouts>::new(wide(t)).read()))
}

/// `BOOL GetCommMask(HANDLE hFile, LPDWORD lpEvtMask)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommMask(h: SPtr, mask: Ptr) -> u32 {
    give::<u32>(h, ioctl::GET_WAIT_MASK, mask)
}

/// `BOOL SetCommMask(HANDLE hFile, DWORD dwEvtMask)`: a pending
/// `WaitCommEvent` ends with no event.
#[unsafe(no_mangle)]
pub extern "system" fn SetCommMask(h: SPtr, mask: u32) -> u32 {
    done(set(wide_s(h), ioctl::SET_WAIT_MASK, mask))
}

/// `BOOL GetCommModemStatus(HANDLE hFile, LPDWORD lpModemStat)`: the lines the
/// other end drives. A device without any (a pseudoterminal) is an error.
#[unsafe(no_mangle)]
pub extern "system" fn GetCommModemStatus(h: SPtr, lines: Ptr) -> u32 {
    let inputs = line::CTS | line::DSR | line::RING | line::DCD;
    done(get::<u32>(wide_s(h), ioctl::GET_MODEMSTATUS).map(|v| write_u32(wide(lines), v & inputs)))
}

/// `BOOL GetCommProperties(HANDLE hFile, LPCOMMPROP lpCommProp)`: a
/// `COMMPROP`, of which `wPacketLength` bytes are the program's if
/// `dwProvSpec1` says so (Learn); fewer than there are to give is
/// `ERROR_INSUFFICIENT_BUFFER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetCommProperties(h: SPtr, properties: Ptr) -> u32 {
    /// `COMMPROP_INITIALIZED`.
    const INITIALIZED: u32 = 0xE73C_F52E;
    let to = GuestPtr::<CommProp>::new(wide(properties));
    if field!(to, CommProp.specific1).read() == INITIALIZED
        && usize::from(field!(to, CommProp.packet_length).read()) < size_of::<CommProp>()
    {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    give::<CommProp>(h, ioctl::GET_PROPERTIES, properties)
}

/// `BOOL GetCommConfig(HANDLE hCommDev, LPCOMMCONFIG lpCC, LPDWORD lpdwSize)`:
/// a serial port has nothing of a provider's in it.
#[unsafe(no_mangle)]
pub extern "system" fn GetCommConfig(h: SPtr, config: Ptr, size: Ptr) -> u32 {
    const SIZE: u32 = size_of::<CommConfig>() as u32;
    let (baud, p) = match parts_of(wide_s(h)) {
        Ok(v) => v,
        Err(s) => return bool_of(s),
    };
    let size = GuestPtr::<u32>::new(wide(size));
    let room = size.read();
    size.write(SIZE);
    if config == 0 || room < SIZE {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    GuestPtr::<CommConfig>::new(wide(config)).write(CommConfig {
        size: SIZE,
        version: 1,
        dcb: rules::dcb(baud, &p),
        subtype: prop::RS232,
        ..CommConfig::default()
    });
    TRUE
}

/// `BOOL SetCommConfig(HANDLE hCommDev, LPCOMMCONFIG lpCC, DWORD dwSize)`: its
/// DCB. A size that ends before that one does is `ERROR_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetCommConfig(h: SPtr, config: Ptr, size: u32) -> u32 {
    let dcb = field!(GuestPtr::<CommConfig>::new(wide(config)), CommConfig.dcb);
    if config == 0 || u64::from(size) < dcb.add(1).addr() - wide(config) {
        return fail(err::INVALID_PARAMETER);
    }
    SetCommState(h, dcb.arg())
}

/// `BOOL ClearCommError(HANDLE hFile, LPDWORD lpErrors, LPCOMSTAT lpStat)`
#[unsafe(no_mangle)]
pub extern "system" fn ClearCommError(h: SPtr, errors: Ptr, stat: Ptr) -> u32 {
    done(get::<SerialStatus>(wide_s(h), ioctl::GET_COMMSTATUS).map(|s| {
        let (found, now) = rules::status(&s);
        if errors != 0 {
            write_u32(wide(errors), found);
        }
        if stat != 0 {
            GuestPtr::new(wide(stat)).write(now);
        }
    }))
}

/// `BOOL EscapeCommFunction(HANDLE hFile, DWORD dwFunc)`
#[unsafe(no_mangle)]
pub extern "system" fn EscapeCommFunction(h: SPtr, function: u32) -> u32 {
    let code = match function {
        escape::SETXOFF => ioctl::SET_XOFF,
        escape::SETXON => ioctl::SET_XON,
        escape::SETRTS => ioctl::SET_RTS,
        escape::CLRRTS => ioctl::CLR_RTS,
        escape::SETDTR => ioctl::SET_DTR,
        escape::CLRDTR => ioctl::CLR_DTR,
        escape::RESETDEV => ioctl::RESET_DEVICE,
        escape::SETBREAK => ioctl::SET_BREAK_ON,
        escape::CLRBREAK => ioctl::SET_BREAK_OFF,
        _ => return fail(err::INVALID_PARAMETER),
    };
    bool_of(request(wide_s(h), code, (0, 0), (0, 0)))
}

/// `BOOL SetCommBreak(HANDLE hFile)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCommBreak(h: SPtr) -> u32 {
    EscapeCommFunction(h, escape::SETBREAK)
}

/// `BOOL ClearCommBreak(HANDLE hFile)`
#[unsafe(no_mangle)]
pub extern "system" fn ClearCommBreak(h: SPtr) -> u32 {
    EscapeCommFunction(h, escape::CLRBREAK)
}

/// `BOOL PurgeComm(HANDLE hFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PurgeComm(h: SPtr, flags: u32) -> u32 {
    done(set(wide_s(h), ioctl::PURGE, flags))
}

/// `BOOL SetupComm(HANDLE hFile, DWORD dwInQueue, DWORD dwOutQueue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupComm(h: SPtr, input: u32, output: u32) -> u32 {
    done(set(wide_s(h), ioctl::SET_QUEUE_SIZE, SerialQueueSize { input, output }))
}

/// `BOOL TransmitCommChar(HANDLE hFile, char cChar)`
#[unsafe(no_mangle)]
pub extern "system" fn TransmitCommChar(h: SPtr, c: u32) -> u32 {
    done(set(wide_s(h), ioctl::IMMEDIATE_CHAR, c as u8))
}

/// `BOOL WaitCommEvent(HANDLE hFile, LPDWORD lpEvtMask, LPOVERLAPPED
/// lpOverlapped)`: the mask is 0 when it fails (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn WaitCommEvent(h: SPtr, mask: Ptr, overlapped: Ptr) -> u32 {
    let (h, mask, ov) = (wide_s(h), wide(mask), wide(overlapped));
    let s = if ov == 0 {
        request(h, ioctl::WAIT_ON_MASK, (0, 0), (mask, 4))
    } else {
        // Its own members are the request's status block and event, as
        // `ReadFile`'s (D260).
        let o = GuestPtr::<Overlapped>::new(ov);
        let event = wide_s(field!(o, Overlapped.event).read());
        let ctx = if event & 1 != 0 { 0 } else { ov };
        field!(o, Overlapped.internal).write(nt_types::narrow(STATUS_PENDING.into()));
        imports::NtDeviceIoControlFile(h, event, 0, ctx, ov, ioctl::WAIT_ON_MASK, 0, 0, mask, 4)
    };
    match s {
        0 => TRUE,
        STATUS_PENDING => fail(ERROR_IO_PENDING),
        s => {
            if mask != 0 {
                write_u32(mask, 0);
            }
            bool_of(s);
            FALSE
        }
    }
}
