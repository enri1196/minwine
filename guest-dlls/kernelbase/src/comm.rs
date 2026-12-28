//! The communication functions (D1305): `ntddser.h`'s codes to the port a
//! handle is, and what `rtl::comm` makes of their records. A handle to
//! something else has the error of a device that does not know the code.

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::Overlapped;
use nt_types::serial::{
    ComStat, CommConfig, CommProp, Dcb, SerialChars, SerialHandflow, SerialLineControl, SerialQueueSize, SerialStatus,
    SerialTimeouts, escape, handflow, ioctl, line, prop,
};
use rtl::comm::{self as rules, Parts};

use crate::answer::*;
use crate::handle::FileHandle;
use crate::io::Control;
use crate::ptr::{GuestPtr, GuestSlice, Pod};

/// Do what `code` says: none of these codes waits but `WAIT_ON_MASK`, which pends if
/// the file is an asynchronous one.
fn request(port: FileHandle, code: u32, input: GuestSlice<u8>, output: GuestSlice<u8>) -> R<()> {
    check(Control { file: port, code, input, output }.wait().0)
}

/// The bytes of `v`.
fn bytes_of<T: Pod>(v: &mut T) -> GuestSlice<u8> {
    GuestSlice::new(GuestPtr::of(v).cast(), size_of::<T>())
}

fn nothing() -> GuestSlice<u8> {
    GuestSlice::new(GuestPtr::null(), 0)
}

fn get<T: Pod + Default>(port: FileHandle, code: u32) -> R<T> {
    let mut v = T::default();
    request(port, code, nothing(), bytes_of(&mut v))?;
    Ok(v)
}

fn set<T: Pod>(port: FileHandle, code: u32, mut v: T) -> R<()> {
    request(port, code, bytes_of(&mut v), nothing())
}

/// Copy a `T` of the port to the program.
fn give<T: Pod + Default>(port: FileHandle, code: u32, to: GuestPtr<T>) -> u32 {
    boolean(get(port, code).map(|v| to.write(v)))
}

fn parts_of(port: FileHandle) -> R<(u32, Parts)> {
    Ok((
        get(port, ioctl::GET_BAUD_RATE)?,
        Parts {
            line: get(port, ioctl::GET_LINE_CONTROL)?,
            chars: get(port, ioctl::GET_CHARS)?,
            handflow: get(port, ioctl::GET_HANDFLOW)?,
        },
    ))
}

fn set_parts(port: FileHandle, baud: u32, p: &Parts) -> R<()> {
    set(port, ioctl::SET_BAUD_RATE, baud)?;
    set::<SerialLineControl>(port, ioctl::SET_LINE_CONTROL, p.line)?;
    // XON and XOFF have to be characters while they are in use: they come
    // before the flow control that starts to use them, after one that stops.
    if p.handflow.replace & (handflow::AUTO_TRANSMIT | handflow::AUTO_RECEIVE) != 0 {
        set::<SerialChars>(port, ioctl::SET_CHARS, p.chars)?;
        return set::<SerialHandflow>(port, ioctl::SET_HANDFLOW, p.handflow);
    }
    set::<SerialHandflow>(port, ioctl::SET_HANDFLOW, p.handflow)?;
    set::<SerialChars>(port, ioctl::SET_CHARS, p.chars)
}

/// `BOOL GetCommState(HANDLE hFile, LPDCB lpDCB)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommState(port: FileHandle, dcb: GuestPtr<Dcb>) -> u32 {
    boolean(parts_of(port).map(|(baud, p)| dcb.write(rules::dcb(baud, &p))))
}

fn set_state(port: FileHandle, dcb: &Dcb) -> R<()> {
    let (baud, was) = parts_of(port)?;
    let p = rules::parts(dcb).ok_or(Win32::INVALID_PARAMETER)?;
    set_parts(port, dcb.baud, &p).inspect_err(|_| {
        // What failed is the first error; the way back is one the port has been at.
        let _ = set_parts(port, baud, &was);
    })
}

/// `BOOL SetCommState(HANDLE hFile, LPDCB lpDCB)`: all of it, or on failure
/// the port as it was. `DCBlength` and `fBinary` are not looked at (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetCommState(port: FileHandle, dcb: GuestPtr<Dcb>) -> u32 {
    boolean(set_state(port, &dcb.read()))
}

/// `BOOL GetCommTimeouts(HANDLE hFile, LPCOMMTIMEOUTS lpCommTimeouts)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommTimeouts(port: FileHandle, timeouts: GuestPtr<SerialTimeouts>) -> u32 {
    give(port, ioctl::GET_TIMEOUTS, timeouts)
}

/// `BOOL SetCommTimeouts(HANDLE hFile, LPCOMMTIMEOUTS lpCommTimeouts)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCommTimeouts(port: FileHandle, timeouts: GuestPtr<SerialTimeouts>) -> u32 {
    boolean(set(port, ioctl::SET_TIMEOUTS, timeouts.read()))
}

/// `BOOL GetCommMask(HANDLE hFile, LPDWORD lpEvtMask)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommMask(port: FileHandle, mask: GuestPtr<u32>) -> u32 {
    give(port, ioctl::GET_WAIT_MASK, mask)
}

/// `BOOL SetCommMask(HANDLE hFile, DWORD dwEvtMask)`: a pending
/// `WaitCommEvent` ends with no event.
#[unsafe(no_mangle)]
pub extern "system" fn SetCommMask(port: FileHandle, mask: u32) -> u32 {
    boolean(set(port, ioctl::SET_WAIT_MASK, mask))
}

/// `BOOL GetCommModemStatus(HANDLE hFile, LPDWORD lpModemStat)`: the lines the
/// other end drives. A device without any (a pseudoterminal) is an error.
#[unsafe(no_mangle)]
pub extern "system" fn GetCommModemStatus(port: FileHandle, lines: GuestPtr<u32>) -> u32 {
    let inputs = line::CTS | line::DSR | line::RING | line::DCD;
    boolean(get::<u32>(port, ioctl::GET_MODEMSTATUS).map(|v| lines.write(v & inputs)))
}

/// `BOOL GetCommProperties(HANDLE hFile, LPCOMMPROP lpCommProp)`: a
/// `COMMPROP`, of which `wPacketLength` bytes are the program's if
/// `dwProvSpec1` says so (Learn); fewer than there are to give is
/// `ERROR_INSUFFICIENT_BUFFER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetCommProperties(port: FileHandle, properties: GuestPtr<CommProp>) -> u32 {
    /// `COMMPROP_INITIALIZED`.
    const INITIALIZED: u32 = 0xE73C_F52E;
    if field!(properties, CommProp.specific1).read() == INITIALIZED
        && usize::from(field!(properties, CommProp.packet_length).read()) < size_of::<CommProp>()
    {
        return boolean(Err(Win32::INSUFFICIENT_BUFFER));
    }
    give(port, ioctl::GET_PROPERTIES, properties)
}

/// `BOOL GetCommConfig(HANDLE hCommDev, LPCOMMCONFIG lpCC, LPDWORD lpdwSize)`:
/// a serial port has nothing of a provider's in it.
#[unsafe(no_mangle)]
pub extern "system" fn GetCommConfig(port: FileHandle, config: GuestPtr<CommConfig>, size: GuestPtr<u32>) -> u32 {
    const SIZE: u32 = size_of::<CommConfig>() as u32;
    boolean(parts_of(port).and_then(|(baud, p)| {
        let room = size.read();
        size.write(SIZE);
        if config.is_null() || room < SIZE {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        config.write(CommConfig {
            size: SIZE,
            version: 1,
            dcb: rules::dcb(baud, &p),
            subtype: prop::RS232,
            ..CommConfig::default()
        });
        Ok(())
    }))
}

/// `BOOL SetCommConfig(HANDLE hCommDev, LPCOMMCONFIG lpCC, DWORD dwSize)`: its
/// DCB. A size that ends before that one does is `ERROR_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetCommConfig(port: FileHandle, config: GuestPtr<CommConfig>, size: u32) -> u32 {
    let end = core::mem::offset_of!(CommConfig, dcb) + size_of::<Dcb>();
    if config.is_null() || (size as usize) < end {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    SetCommState(port, field!(config, CommConfig.dcb))
}

/// `BOOL ClearCommError(HANDLE hFile, LPDWORD lpErrors, LPCOMSTAT lpStat)`
#[unsafe(no_mangle)]
pub extern "system" fn ClearCommError(port: FileHandle, errors: GuestPtr<u32>, stat: GuestPtr<ComStat>) -> u32 {
    boolean(get::<SerialStatus>(port, ioctl::GET_COMMSTATUS).map(|s| {
        let (found, now) = rules::status(&s);
        if !errors.is_null() {
            errors.write(found);
        }
        if !stat.is_null() {
            stat.write(now);
        }
    }))
}

/// `BOOL EscapeCommFunction(HANDLE hFile, DWORD dwFunc)`
#[unsafe(no_mangle)]
pub extern "system" fn EscapeCommFunction(port: FileHandle, function: u32) -> u32 {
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
        _ => return boolean(Err(Win32::INVALID_PARAMETER)),
    };
    boolean(request(port, code, nothing(), nothing()))
}

/// `BOOL SetCommBreak(HANDLE hFile)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCommBreak(port: FileHandle) -> u32 {
    EscapeCommFunction(port, escape::SETBREAK)
}

/// `BOOL ClearCommBreak(HANDLE hFile)`
#[unsafe(no_mangle)]
pub extern "system" fn ClearCommBreak(port: FileHandle) -> u32 {
    EscapeCommFunction(port, escape::CLRBREAK)
}

/// `BOOL PurgeComm(HANDLE hFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PurgeComm(port: FileHandle, flags: u32) -> u32 {
    boolean(set(port, ioctl::PURGE, flags))
}

/// `BOOL SetupComm(HANDLE hFile, DWORD dwInQueue, DWORD dwOutQueue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetupComm(port: FileHandle, input: u32, output: u32) -> u32 {
    boolean(set(port, ioctl::SET_QUEUE_SIZE, SerialQueueSize { input, output }))
}

/// `BOOL TransmitCommChar(HANDLE hFile, char cChar)`
#[unsafe(no_mangle)]
pub extern "system" fn TransmitCommChar(port: FileHandle, c: u32) -> u32 {
    boolean(set(port, ioctl::IMMEDIATE_CHAR, c as u8))
}

/// `BOOL WaitCommEvent(HANDLE hFile, LPDWORD lpEvtMask, LPOVERLAPPED
/// lpOverlapped)`: the mask is 0 when it fails (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn WaitCommEvent(port: FileHandle, mask: GuestPtr<u32>, ov: GuestPtr<Overlapped>) -> u32 {
    let output = GuestSlice::new(mask.cast(), size_of::<u32>());
    let wait = Control { output, ..Control::new(port, ioctl::WAIT_ON_MASK) };
    // Its own members are the request's status block and event, as `ReadFile`'s (D260).
    let status = if ov.is_null() { wait.wait().0 } else { wait.begin(ov) };
    if status == NtStatus::PENDING {
        return boolean(Err(IO_PENDING));
    }
    if !status.is_success() && !mask.is_null() {
        mask.write(0);
    }
    boolean(check(status))
}
