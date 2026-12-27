//! Our bcryptprimitives.dll (M9 Task 46, D736, D737, D1420): `ProcessPrng`,
//! which the Rust standard library and Go take their random seeds from. Its
//! bytes come from `\Device\CNG` through `IOCTL_KSEC_RNG`, the path our
//! `BCryptGenRandom` takes (D571): nothing is buffered or generated here.
//! Windows keeps a per-process generator seeded from the kernel (inferred,
//! D737); every byte here is the device's. The other exports of Windows'
//! DLL are absent.

#![no_std]
#![allow(non_snake_case)]

mod imports;

use cng::random;
use guest_common::atomic::Atomic;
use guest_common::handle::Handle;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use imports as im;
use nt_types::NtStatus;
use nt_types::Ptr;
use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// cng links `alloc`; nothing here allocates (D682 item 3).
guest_common::explicit_allocators_only!();

const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const SYNCHRONIZE_READ_DATA: u32 = 0x0010_0001;
const FILE_SHARE_READ_WRITE: u32 = 0x3;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;

/// `\Device\CNG` as UTF-16.
static CNG_DEVICE: [u16; 11] = {
    let b = br"\Device\CNG";
    let mut out = [0u16; 11];
    let mut i = 0;
    while i < 11 {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
};

/// `\Device\CNG`, open for the life of the process.
#[derive(Clone, Copy)]
struct Generator(Handle);

impl Generator {
    /// The process's, opened at the first use as bcrypt opens it (D574 item
    /// 8); a thread that loses the race closes its own.
    fn of_process() -> Result<Generator, NtStatus> {
        static DEVICE: Atomic<Handle> = Atomic::zero();
        let h = DEVICE.load();
        if !h.is_null() {
            return Ok(Generator(h));
        }
        let mut name = UnicodeString::counted(BuffPtr::of(&CNG_DEVICE), CNG_DEVICE.len());
        let mut oa = ObjectAttributes::new(GuestPtr::of(&mut name).addr(), OBJ_CASE_INSENSITIVE);
        let mut iosb = IoStatusBlock::default();
        let mut opened = Handle::NULL;
        let status = im::NtOpenFile(
            GuestPtr::of(&mut opened),
            SYNCHRONIZE_READ_DATA,
            GuestPtr::of(&mut oa),
            GuestPtr::of(&mut iosb),
            FILE_SHARE_READ_WRITE,
            FILE_SYNCHRONOUS_IO_NONALERT,
        );
        if status != NtStatus::SUCCESS {
            return Err(status);
        }
        match DEVICE.compare_exchange(Handle::NULL, opened) {
            Ok(()) => Ok(Generator(opened)),
            Err(winner) => {
                im::NtClose(opened);
                Ok(Generator(winner))
            }
        }
    }

    /// Fill `out`, of at most [`random::MAX_REQUEST`] bytes, by one request.
    fn request(self, out: GuestSlice<u8>) -> Result<(), NtStatus> {
        let mut iosb = IoStatusBlock::default();
        let status = im::NtDeviceIoControlFile(
            self.0,
            Handle::NULL,
            0,
            0,
            GuestPtr::of(&mut iosb),
            random::IOCTL_KSEC_RNG,
            GuestPtr::null(),
            0,
            out.ptr(),
            out.len() as u32,
        );
        if status == NtStatus::SUCCESS { Ok(()) } else { Err(status) }
    }

    /// Fill `out` by writes of this thread's own. One that faults raises the
    /// exception of that write, as Windows' own do, and goes on once a handler
    /// has made the memory writable.
    fn write_through(self, out: GuestSlice<u8>) -> Result<(), NtStatus> {
        let mut bytes = [0u8; 1024];
        for part in out.chunks(bytes.len()) {
            self.request(GuestSlice::new(ptr::start_of_mut(&mut bytes), part.len()))?;
            part.copy_from(&bytes[..part.len()]);
        }
        GuestSlice::from(GuestPtr::of(&mut bytes)).wipe();
        Ok(())
    }

    fn fill(self, out: GuestSlice<u8>) -> Result<(), NtStatus> {
        match self.request(out) {
            Err(NtStatus::ACCESS_VIOLATION) => self.write_through(out),
            r => r,
        }
    }
}

/// `BOOL ProcessPrng(PBYTE pbData, SIZE_T cbData)`: always TRUE (Learn).
/// `cbData` 0 touches nothing. A buffer that cannot be written faults, as on
/// Windows; a failure of the device ends the process, since the call may not
/// fail (D737).
#[unsafe(no_mangle)]
pub extern "system" fn ProcessPrng(data: GuestPtr<u8>, len: Ptr) -> u32 {
    let filled = || {
        if len == 0 {
            return Ok(());
        }
        let generator = Generator::of_process()?;
        for (offset, n) in random::requests_sized(nt_types::wide(len)) {
            generator.fill(GuestSlice::new(data.add(offset as usize), n as usize))?;
        }
        Ok::<(), NtStatus>(())
    };
    if filled().is_err() {
        guest_common::rt::fail_fast(NtStatus::STACK_BUFFER_OVERRUN);
    }
    1
}
