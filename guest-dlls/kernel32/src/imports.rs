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
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn LdrLockLoaderLock(flags: u32, disposition: u64, cookie: u64) -> u32;
    fn LdrUnlockLoaderLock(flags: u32, cookie: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtQuerySystemInformation(class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtCreateJobObject(job: u64, access: u32, attributes: u64) -> u32;
    fn NtOpenJobObject(job: u64, access: u32, attributes: u64) -> u32;
    fn NtAssignProcessToJobObject(job: u64, process: u64) -> u32;
    fn NtSetInformationJobObject(job: u64, class: u32, info: u64, length: u32) -> u32;
    fn NtQueryInformationJobObject(job: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtTerminateJobObject(job: u64, status: u32) -> u32;
    fn NtQueryInformationProcess(process: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateWaitableTimerExW(sa: u64, name: u64, flags: u32, access: u32) -> u64;
    fn OpenWaitableTimerW(access: u32, inherit: u32, name: u64) -> u64;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32) -> i32;
    fn GetWindowsDirectoryW(buf: u64, n: u32) -> u32;
    fn GetStringTypeW(kind: u32, src: u64, count: i32, out: u64) -> u32;
    fn GetACP() -> u32;
    fn SetLastError(e: u32) -> ();
    fn EnumUILanguagesW(proc_: u64, flags: u32, lparam: u64) -> u32;
    fn EnumLanguageGroupLocalesW(proc_: u64, group: u32, flags: u32, lparam: u64) -> u32;
    fn FindResourceExW(module: u64, kind: u64, name: u64, lang: u16) -> u64;
    fn LoadResource(module: u64, res: u64) -> u64;
    fn SizeofResource(module: u64, res: u64) -> u32;
    fn GetLastError() -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buf: u64, n: u32, done: u64, overlapped: u64) -> u32;
    fn WriteFile(file: u64, buf: u64, n: u32, done: u64, overlapped: u64) -> u32;
    fn SetFilePointerEx(file: u64, distance: i64, new: u64, method: u32) -> u32;
    fn SetEndOfFile(file: u64) -> u32;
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
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn FlushFileBuffers(file: u64) -> u32;
    fn CloseHandle(h: u64) -> u32;
    fn GetFileAttributesW(name: u64) -> u32;
    fn GetFullPathNameW(name: u64, n: u32, buf: u64, part: u64) -> u32;
    fn GetTempFileNameW(path: u64, prefix: u64, unique: u32, out: u64) -> u32;
    fn MoveFileExW(from: u64, to: u64, flags: u32) -> u32;
    fn DeleteFileW(name: u64) -> u32;
    fn ReplaceFileW(replaced: u64, replacement: u64, backup: u64, flags: u32, exclude: u64, reserved: u64) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> u64;
    fn ReadProcessMemory(process: u64, base: u64, buffer: u64, size: u64, read: u64) -> u32;
    fn GetActiveProcessorCount(group: u32) -> u32;
    fn GetProcessAffinityMask(process: u64, process_mask: u64, system_mask: u64) -> u32;
    fn GetLogicalProcessorInformationEx(relationship: u32, buffer: u64, length: u64) -> u32;
    fn GetNumaProcessorNodeEx(processor: u64, node: u64) -> u32;
    fn CreateFileMappingW(file: u64, sa: u64, protect: u32, hi: u32, lo: u32, name: u64) -> u64;
    fn MapViewOfFile(section: u64, access: u32, hi: u32, lo: u32, size: u64) -> u64;
    fn UnmapViewOfFile(address: u64) -> u32;
    fn CreateFileA(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CreateTimerQueueTimer(
        out: u64,
        queue: u64,
        callback: u64,
        parameter: u64,
        due: u32,
        period: u32,
        flags: u32,
    ) -> u32;
    fn DeleteTimerQueueTimer(queue: u64, timer: u64, event: u64) -> u32;
    fn GetNamedPipeHandleStateW(
        h: u64,
        state: u64,
        cur: u64,
        max_count: u64,
        collect_timeout: u64,
        user: u64,
        user_size: u32,
    ) -> u32;
    fn SetEnvironmentStringsW(new: u64) -> u32;
    fn GetProcessHeap() -> u64;
    fn GetProcessHeaps(n: u32, heaps: u64) -> u32;
    fn HeapWalk(heap: u64, entry: u64) -> u32;
    fn CreateFileMappingNumaW(file: u64, sa: u64, protect: u32, hi: u32, lo: u32, name: u64, node: u32) -> u64;
    fn CreateProcessA(
        app: u64,
        cmd: u64,
        pa: u64,
        ta: u64,
        inherit: u32,
        flags: u32,
        env: u64,
        cwd: u64,
        si: u64,
        pi: u64,
    ) -> u32;
    fn GetFileType(file: u64) -> u32;
    fn GetNumaHighestNodeNumber(highest: u64) -> u32;
    fn GetNumaProximityNodeEx(proximity: u32, node: u64) -> u32;
    fn GlobalMemoryStatusEx(status: u64) -> u32;
}

// kernel32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
