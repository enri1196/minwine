//! Functions imported from our ntdll.dll (D445, D774), through the import
//! library guest-build generates from its `exports.def`. Each import gets a
//! safe wrapper of the same name: the arguments are integers and guest
//! pointers. On a host `cargo check` there is nothing to link, so the
//! wrappers fail fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlPcToFileHeader(pc: Ptr, base: Ptr) -> u64;
    fn RtlImageNtHeader(base: Ptr) -> u64;
    fn RtlImageDirectoryEntryToData(base: Ptr, mapped: u8, entry: u16, size: Ptr) -> u64;
    fn LdrLockLoaderLock(flags: u32, state: Ptr, cookie: Ptr) -> u32;
    fn LdrUnlockLoaderLock(flags: u32, cookie: Ptr) -> u32;
    fn RtlUnicodeToMultiByteN(out: Ptr, out_len: u32, written: Ptr, input: Ptr, in_len: u32) -> u32;
    fn NtWriteFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, buffer: Ptr, length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtQueryVirtualMemory(process: SPtr, address: Ptr, class: u32, info: Ptr, length: Ptr, ret: Ptr) -> u32;
    fn NtQuerySystemTime(time: Ptr) -> u32;
    fn NtGetNextThread(process: SPtr, thread: SPtr, access: u32, attributes: u32, flags: u32, out: Ptr) -> u32;
    fn NtQueryInformationThread(thread: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtSuspendThread(thread: SPtr, previous: Ptr) -> u32;
    fn NtResumeThread(thread: SPtr, previous: Ptr) -> u32;
    fn NtGetContextThread(thread: SPtr, context: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtQueryInformationProcess(process: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
}

// The x64 unwinder: 32-bit code has no function tables (D1137).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll64;
    fn RtlLookupFunctionEntry(pc: Ptr, base: Ptr, history: Ptr) -> u64;
    fn RtlVirtualUnwind(kind: u32, base: Ptr, pc: Ptr, function: Ptr, context: Ptr, handler_data: Ptr, establisher: Ptr, pointers: Ptr) -> u64;
}

// The x86 frame walk reads a chain that ends in anything (D1137).
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll32;
    fn NtReadVirtualMemory(process: SPtr, base: Ptr, buffer: Ptr, size: Ptr, read: Ptr) -> u32;
}
