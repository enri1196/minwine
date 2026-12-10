//! Functions imported from our ntdll.dll (D445, D774), through the import
//! library guest-build generates from its `exports.def`. Each import gets a
//! safe wrapper of the same name: the arguments are integers and guest
//! pointers. On a host `cargo check` there is nothing to link, so the
//! wrappers fail fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
    fn RtlLookupFunctionEntry(pc: u64, base: u64, history: u64) -> u64;
    fn RtlVirtualUnwind(
        kind: u32,
        base: u64,
        pc: u64,
        function: u64,
        context: u64,
        handler_data: u64,
        establisher: u64,
        pointers: u64,
    ) -> u64;
    fn RtlImageDirectoryEntryToData(base: u64, mapped: u8, entry: u16, size: u64) -> u64;
    fn LdrLockLoaderLock(flags: u32, state: u64, cookie: u64) -> u32;
    fn LdrUnlockLoaderLock(flags: u32, cookie: u64) -> u32;
    fn RtlUnicodeToMultiByteN(out: u64, out_len: u32, written: u64, input: u64, in_len: u32) -> u32;
    fn NtWriteFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, buffer: u64, length: u32, offset: u64, key: u64) -> u32;
    fn NtQueryVirtualMemory(process: u64, address: u64, class: u32, info: u64, length: u64, ret: u64) -> u32;
    fn NtQuerySystemTime(time: u64) -> u32;
    fn RtlCaptureContext(context: u64) -> ();
    fn NtQueryInformationProcess(process: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
}
