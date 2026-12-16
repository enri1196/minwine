//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def` (the pattern of user32's
//! imports). On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtFsControlFile(
        file: u64,
        event: u64,
        apc: u64,
        context: u64,
        iosb: u64,
        code: u32,
        input: u64,
        input_length: u32,
        output: u64,
        output_length: u32,
    ) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlUpcaseUnicodeChar(c: u16) -> u16;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn LdrLockLoaderLock(flags: u32, disposition: Ptr, cookie: Ptr) -> u32;
    fn LdrUnlockLoaderLock(flags: u32, cookie: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtQuerySystemInformation(class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtCreateJobObject(job: Ptr, access: u32, attributes: Ptr) -> u32;
    fn NtOpenJobObject(job: Ptr, access: u32, attributes: Ptr) -> u32;
    fn NtAssignProcessToJobObject(job: SPtr, process: SPtr) -> u32;
    fn NtSetInformationJobObject(job: SPtr, class: u32, info: Ptr, length: u32) -> u32;
    fn NtQueryInformationJobObject(job: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateWaitableTimerExW(sa: Ptr, name: Ptr, flags: u32, access: u32) -> u64;
    fn OpenWaitableTimerW(access: u32, inherit: u32, name: Ptr) -> u64;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn GetWindowsDirectoryW(buf: Ptr, n: u32) -> u32;
    fn GetStringTypeW(kind: u32, src: Ptr, count: i32, out: Ptr) -> u32;
    fn GetACP() -> u32;
    fn SetLastError(e: u32) -> ();
    fn EnumUILanguagesW(proc_: Ptr, flags: u32, lparam: SPtr) -> u32;
    fn EnumLanguageGroupLocalesW(proc_: Ptr, group: u32, flags: u32, lparam: SPtr) -> u32;
    fn FindResourceExW(module: Ptr, kind: Ptr, name: Ptr, lang: u16) -> u64;
    fn LoadResource(module: Ptr, res: Ptr) -> u64;
    fn SizeofResource(module: Ptr, res: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn ReadFile(file: SPtr, buf: Ptr, n: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn WriteFile(file: SPtr, buf: Ptr, n: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn SetFilePointerEx(file: SPtr, distance: i64, new: Ptr, method: u32) -> u32;
    fn SetEndOfFile(file: SPtr) -> u32;
    fn WideCharToMultiByte(
        cp: u32,
        flags: u32,
        src: u64,
        len: i32,
        dst: u64,
        dstlen: i32,
        default: u64,
        used: u64,
    ) -> i32;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn FlushFileBuffers(file: SPtr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, n: u32, buf: Ptr, part: Ptr) -> u32;
    fn GetTempFileNameW(path: Ptr, prefix: Ptr, unique: u32, out: Ptr) -> u32;
    fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32;
    fn DeleteFileW(name: Ptr) -> u32;
    fn ReplaceFileW(replaced: Ptr, replacement: Ptr, backup: Ptr, flags: u32, exclude: Ptr, reserved: Ptr) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> u64;
    fn GetActiveProcessorCount(group: u32) -> u32;
    fn GetProcessAffinityMask(process: SPtr, process_mask: Ptr, system_mask: Ptr) -> u32;
    fn GetLogicalProcessorInformationEx(relationship: u32, buffer: Ptr, length: Ptr) -> u32;
    fn GetNumaProcessorNodeEx(processor: Ptr, node: Ptr) -> u32;
    fn CreateFileMappingW(file: SPtr, sa: Ptr, protect: u32, hi: u32, lo: u32, name: Ptr) -> u64;
    fn MapViewOfFile(section: SPtr, access: u32, hi: u32, lo: u32, size: Ptr) -> u64;
    fn UnmapViewOfFile(address: Ptr) -> u32;
}

// kernel32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
