//! Requests of files, pipes and devices with the program's `OVERLAPPED`, or with a
//! status block of our own (D260, D1444).
//!
//! `OVERLAPPED.Internal` and `InternalHigh` are the request's `IO_STATUS_BLOCK`,
//! `Offset`/`OffsetHigh` its byte offset, and `hEvent` what is set. The structure is
//! the program's, and once a request has ended, another thread may have freed it: it
//! is read after the call only for a count that the caller wants.

use guest_common::field;
use guest_common::pended;
use nt_types::abi::{IoStatusBlock, Overlapped};
use nt_types::file::device;
use nt_types::{NtStatus, Ptr, wide, wide_s};

use crate::answer::*;
use crate::handle::{FileHandle, Handle};
use crate::nt::{IoContext, imports as ntdll};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice};

const PENDING: Ptr = NtStatus::PENDING.to_raw() as Ptr;

/// Make the request `call` with the program's `OVERLAPPED`: the call gets the event,
/// the context of the completion packet and the status block. An event whose low bit
/// is set asks for no packet.
pub fn overlapped(
    ov: GuestPtr<Overlapped>,
    call: impl FnOnce(Handle, IoContext, GuestPtr<IoStatusBlock>) -> NtStatus,
) -> NtStatus {
    let event = event(ov);
    let context = if event.wide() & 1 != 0 { IoContext::NONE } else { IoContext::packet(ov) };
    begin(ov);
    call(event, context, ov.cast())
}

/// `hEvent`.
pub fn event(ov: GuestPtr<Overlapped>) -> Handle {
    Handle::from_wide(wide_s(field!(ov, Overlapped.event).read()))
}

/// Nothing has ended yet: another thread may watch the status, so it is one store.
pub fn begin(ov: GuestPtr<Overlapped>) {
    field!(ov, Overlapped.internal).store(PENDING);
}

/// The status, as another thread publishes it.
pub fn status(ov: GuestPtr<Overlapped>) -> NtStatus {
    NtStatus(wide(field!(ov, Overlapped.internal).load()) as u32)
}

/// The bytes of a request that has ended.
pub fn count(ov: GuestPtr<Overlapped>) -> u32 {
    wide(field!(ov, Overlapped.internal_high).read()) as u32
}

/// Make the request `call` of `file` with a status block of our own, and wait until
/// it has ended: its status and count. Only a pipe or a device opened for overlapped
/// requests leaves something to wait for (D1415).
pub fn waited(file: FileHandle, call: impl FnOnce(GuestPtr<IoStatusBlock>) -> NtStatus) -> (NtStatus, u32) {
    let mut iosb = IoStatusBlock { status: PENDING, information: 0 };
    let at = GuestPtr::of(&mut iosb);
    let mut status = call(at);
    if status == NtStatus::PENDING {
        let wait = |time| ntdll::NtWaitForSingleObject(file.into(), 0, GuestPtr::new(time)).to_raw();
        let sleep = |time| {
            ntdll::NtDelayExecution(0, GuestPtr::new(time));
        };
        status = NtStatus(pended::settle(at.addr(), wait, sleep));
    }
    (status, wide(at.read().information) as u32)
}

/// A control request of a file, a pipe or a device: its code, what it takes and
/// where it answers.
#[derive(Clone, Copy)]
pub struct Control {
    pub file: FileHandle,
    pub code: u32,
    pub input: GuestSlice<u8>,
    pub output: GuestSlice<u8>,
}

impl Control {
    /// One that takes and gives nothing.
    pub fn new(file: FileHandle, code: u32) -> Control {
        let nothing = GuestSlice::new(GuestPtr::null(), 0);
        Control { file, code, input: nothing, output: nothing }
    }

    fn ask(&self, event: Handle, context: IoContext, iosb: GuestPtr<IoStatusBlock>) -> NtStatus {
        // The device type of the code. A pipe's codes are for `NtFsControlFile` too.
        let ask = match self.code >> 16 {
            device::SERIAL_PORT => ntdll::NtDeviceIoControlFile,
            _ => ntdll::NtFsControlFile,
        };
        let (input, output) = (self.input, self.output);
        let (given, room) = (input.len() as u32, output.len() as u32);
        ask(self.file, event, FnPtr::null(), context, iosb, self.code, input.ptr(), given, output.ptr(), room)
    }

    /// Make it and wait until it has ended ([`waited`]).
    pub fn wait(&self) -> (NtStatus, u32) {
        waited(self.file, |iosb| self.ask(Handle::NULL, IoContext::NONE, iosb))
    }

    /// Make it with the program's `OVERLAPPED` ([`overlapped`]).
    pub fn begin(&self, ov: GuestPtr<Overlapped>) -> NtStatus {
        overlapped(ov, |event, context, iosb| self.ask(event, context, iosb))
    }

    /// Make it with the program's `OVERLAPPED`, or wait when there is none:
    /// `ERROR_IO_PENDING` for one that has not ended.
    pub fn run(&self, ov: GuestPtr<Overlapped>) -> R<()> {
        match if ov.is_null() { self.wait().0 } else { self.begin(ov) } {
            NtStatus::PENDING => Err(IO_PENDING),
            status => check(status),
        }
    }
}

/// The APC routine of `ReadFileEx` and the others that take a completion routine: on
/// the initiating thread at an alertable wait, with the program's routine as the
/// context and the `OVERLAPPED` as the block.
pub extern "system" fn completed(routine: IoContext, iosb: GuestPtr<IoStatusBlock>, _reserved: u32) {
    let ov = iosb.cast();
    let (error, bytes) = (of_status(status(ov)), count(ov));
    if let Some(routine) = routine.as_routine().get() {
        routine.call((error, bytes, ov));
    }
}
