//! Functions imported from our ntdll.dll (D445, D774), through the import
//! library guest-build generates from its `exports.def`. Each import gets a
//! safe wrapper of the same name, whose arguments and result have the types of
//! what they are (D1358). On a host `cargo check` there is nothing to link, so
//! the wrappers fail fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlPcToFileHeader(
        pc: (crate::ptr::GuestPtr<u8>), base: (crate::ptr::GuestPtr<guest_common::handle::HModule>)
    ) -> guest_common::handle::HModule;
    fn RtlImageNtHeader(
        base: (guest_common::handle::HModule)
    ) -> crate::ptr::GuestPtr<pe_core::image::ImageNtHeaders64>;
    fn RtlImageDirectoryEntryToData(
        base: (guest_common::handle::HModule), mapped: u8, entry: u16, size: (crate::ptr::GuestPtr<u32>)
    ) -> crate::ptr::GuestPtr<pe_core::image::ImageExportDirectory>;
    fn LdrLockLoaderLock(
        flags: u32, disposition: (crate::ptr::GuestPtr<u32>), cookie: (crate::ptr::GuestPtr<crate::modules::Cookie>)
    ) -> u32;
    fn LdrUnlockLoaderLock(flags: u32, cookie: (crate::modules::Cookie)) -> u32;
    fn RtlUnicodeToMultiByteN(
        out: (crate::ptr::GuestPtr<u8>), out_len: u32, written: (crate::ptr::GuestPtr<u32>),
        input: (crate::ptr::GuestPtr<u16>), in_len: u32
    ) -> u32;
    fn NtWriteFile(
        file: (guest_common::handle::Handle), event: (guest_common::handle::Handle), apc: Ptr, context: Ptr,
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), buffer: (crate::ptr::GuestPtr<u8>), length: u32,
        offset: (crate::ptr::GuestPtr<i64>), key: (crate::ptr::GuestPtr<u32>)
    ) -> u32;
    fn NtReadVirtualMemory(
        process: (guest_common::handle::Handle), base: (crate::ptr::GuestPtr<u8>), buffer: (crate::ptr::GuestPtr<u8>),
        size: Ptr, read: (crate::ptr::GuestPtr<nt_types::Ptr>)
    ) -> u32;
    fn NtQueryVirtualMemory(
        process: (guest_common::handle::Handle), address: (crate::ptr::GuestPtr<u8>), class: u32,
        info: (crate::ptr::GuestPtr<nt_types::abi::MemoryBasicInformation>), length: Ptr,
        ret: (crate::ptr::GuestPtr<nt_types::Ptr>)
    ) -> u32;
    fn NtQuerySystemTime(time: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn NtDelayExecution(alertable: u8, interval: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn NtCreateEvent(
        event: (crate::ptr::GuestPtr<guest_common::handle::Handle>), access: u32, attributes: Ptr, event_type: u32,
        initial: u8
    ) -> u32;
    fn NtWaitForSingleObject(
        object: (guest_common::handle::Handle), alertable: u8, timeout: (crate::ptr::GuestPtr<i64>)
    ) -> u32;
    fn NtGetNextThread(
        process: (guest_common::handle::Handle), thread: (guest_common::handle::Handle), access: u32, attributes: u32,
        flags: u32, out: (crate::ptr::GuestPtr<guest_common::handle::Handle>)
    ) -> u32;
    fn NtQueryInformationThread(
        thread: (guest_common::handle::Handle), class: u32,
        info: (crate::ptr::GuestPtr<nt_types::abi::ThreadBasicInformation>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>)
    ) -> u32;
    fn NtSuspendThread(thread: (guest_common::handle::Handle), previous: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn NtResumeThread(thread: (guest_common::handle::Handle), previous: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn NtGetContextThread(
        thread: (guest_common::handle::Handle), context: (crate::ptr::GuestPtr<crate::walk::Context>)
    ) -> u32;
    fn NtClose(handle: (guest_common::handle::Handle)) -> u32;
    fn NtQueryInformationProcess(
        process: (guest_common::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>)
    ) -> u32;
}

// 32-bit code has no function tables (D1137).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll64;
    fn RtlLookupFunctionEntry(
        pc: (crate::ptr::GuestPtr<u8>), base: (crate::ptr::GuestPtr<guest_common::handle::HModule>), history: Ptr
    ) -> crate::ptr::GuestPtr<crate::walk::FunctionEntry>;
}

/// `NtCurrentProcess()`.
pub const CURRENT_PROCESS: guest_common::handle::Handle =
    guest_common::handle::Handle::from_wide(nt_types::Handle::CURRENT_PROCESS.0);

/// Copy `len` bytes of the program's memory from `from` to `into`; false where
/// not all of them can be read. For an address that nothing vouches for, such as
/// a register's after a crash: a direct read of one faults.
pub fn read_memory(from: crate::ptr::GuestPtr<u8>, into: crate::ptr::GuestPtr<u8>, len: usize) -> bool {
    NtReadVirtualMemory(CURRENT_PROCESS, from, into, len as u64, crate::ptr::GuestPtr::null()) == 0
}
