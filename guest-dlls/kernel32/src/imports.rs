//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def` (the pattern of user32's
//! imports). On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtFsControlFile(file: SPtr, event: SPtr, apc: Ptr, context: Ptr, iosb: Ptr, code: u32, input: Ptr, input_length: u32, output: Ptr, output_length: u32) -> u32;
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
    fn NtTerminateJobObject(job: SPtr, status: u32) -> u32;
    fn NtQueryInformationProcess(process: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn DbgUiGetThreadDebugObject() -> u64;
    fn DbgUiIssueRemoteBreakin(process: SPtr) -> u32;
    fn NtSetInformationDebugObject(debug: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtCreateMailslotFile(file: Ptr, access: u32, oa: Ptr, iosb: Ptr, options: u32, quota: u32, max_message: u32, timeout: Ptr) -> u32;
    fn NtQueryInformationFile(file: SPtr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn NtSetInformationFile(file: SPtr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(name: Ptr, nt: Ptr, file_part: Ptr, rel: Ptr) -> u32;
    fn RtlFreeUnicodeString(s: Ptr) -> ();
    fn RtlRegisterSecureMemoryCacheCallback(callback: Ptr) -> u32;
    fn RtlDeregisterSecureMemoryCacheCallback(callback: Ptr) -> u8;
    fn NtOpenFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, share: u32, options: u32) -> u32;
    fn NtOpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32;
    fn NtQueryInformationToken(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtSetVolumeInformationFile(file: SPtr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn NtReadFile(file: SPtr, event: SPtr, apc: Ptr, context: Ptr, iosb: Ptr, buffer: Ptr, length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtWriteFile(file: SPtr, event: SPtr, apc: Ptr, context: Ptr, iosb: Ptr, buffer: Ptr, length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtWaitForSingleObject(handle: SPtr, alertable: u8, timeout: Ptr) -> u32;
    fn NtDelayExecution(alertable: u8, interval: Ptr) -> u32;
    fn NtQueryObject(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtQueryEaFile(file: SPtr, iosb: Ptr, buffer: Ptr, length: u32, single: u8, names: Ptr, names_length: u32, index: Ptr, restart: u8) -> u32;
    fn NtSetEaFile(file: SPtr, iosb: Ptr, buffer: Ptr, length: u32) -> u32;
    fn NtQuerySecurityObject(handle: SPtr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32;
    fn NtSetSecurityObject(handle: SPtr, info: u32, sd: Ptr) -> u32;
    fn RtlInitUnicodeString(s: Ptr, text: Ptr) -> ();
    fn RtlIsNameLegalDOS8Dot3(name: Ptr, oem: Ptr, spaces: Ptr) -> u8;
    fn minwine_dos_devices(op: u32, name: Ptr, target: Ptr, list: Ptr, length: u32, needed: Ptr) -> u32;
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
    fn DefineDosDeviceW(flags: u32, name: Ptr, target: Ptr) -> u32;
    fn DeleteVolumeMountPointW(mount: Ptr) -> u32;
    fn FindFirstVolumeW(out: Ptr, size: u32) -> u64;
    fn FindNextVolumeW(h: SPtr, out: Ptr, size: u32) -> u32;
    fn GetCurrentDirectoryW(size: u32, out: Ptr) -> u32;
    fn GetVolumeNameForVolumeMountPointW(mount: Ptr, out: Ptr, size: u32) -> u32;
    fn GetVolumePathNameW(name: Ptr, out: Ptr, size: u32) -> u32;
    fn GetVolumePathNamesForVolumeNameW(name: Ptr, out: Ptr, size: u32, ret: Ptr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn ReadFile(file: SPtr, buf: Ptr, n: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn WriteFile(file: SPtr, buf: Ptr, n: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn SetFilePointerEx(file: SPtr, distance: i64, new: Ptr, method: u32) -> u32;
    fn SetEndOfFile(file: SPtr) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32, default: Ptr, used: Ptr) -> i32;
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
    fn ReadProcessMemory(process: SPtr, base: Ptr, buffer: Ptr, size: Ptr, read: Ptr) -> u32;
    fn GetActiveProcessorCount(group: u32) -> u32;
    fn GetProcessAffinityMask(process: SPtr, process_mask: Ptr, system_mask: Ptr) -> u32;
    fn GetLogicalProcessorInformationEx(relationship: u32, buffer: Ptr, length: Ptr) -> u32;
    fn GetNumaProcessorNodeEx(processor: Ptr, node: Ptr) -> u32;
    fn CreateFileMappingW(file: SPtr, sa: Ptr, protect: u32, hi: u32, lo: u32, name: Ptr) -> u64;
    fn MapViewOfFile(section: SPtr, access: u32, hi: u32, lo: u32, size: Ptr) -> u64;
    fn UnmapViewOfFile(address: Ptr) -> u32;
    fn CreateFileA(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn SearchPathA(path: Ptr, name: Ptr, ext: Ptr, n: u32, buf: Ptr, part: Ptr) -> u32;
    fn GetFullPathNameA(name: Ptr, n: u32, buf: Ptr, part: Ptr) -> u32;
    fn DeleteFileA(name: Ptr) -> u32;
    fn GetDriveTypeA(root: Ptr) -> u32;
    fn GetFileTime(file: SPtr, created: Ptr, accessed: Ptr, written: Ptr) -> u32;
    fn FileTimeToLocalFileTime(from: Ptr, to: Ptr) -> u32;
    fn FileTimeToDosDateTime(time: Ptr, date: Ptr, dos_time: Ptr) -> u32;
    fn CreateTimerQueueTimer(
        out: Ptr,
        queue: Ptr,
        callback: Ptr,
        parameter: Ptr,
        due: u32,
        period: u32,
        flags: u32,
    ) -> u32;
    fn DeleteTimerQueueTimer(queue: Ptr, timer: Ptr, event: Ptr) -> u32;
    fn GetNamedPipeHandleStateW(
        h: SPtr,
        state: Ptr,
        cur: Ptr,
        max_count: Ptr,
        collect_timeout: Ptr,
        user: Ptr,
        user_size: u32,
    ) -> u32;
    fn SetEnvironmentStringsW(new: Ptr) -> u32;
    fn GetProcessHeap() -> u64;
    fn GetProcessHeaps(n: u32, heaps: Ptr) -> u32;
    fn HeapWalk(heap: Ptr, entry: Ptr) -> u32;
    fn CreateFileMappingNumaW(file: SPtr, sa: Ptr, protect: u32, hi: u32, lo: u32, name: Ptr, node: u32) -> u64;
    fn CreateProcessA(
        app: Ptr,
        cmd: Ptr,
        pa: Ptr,
        ta: Ptr,
        inherit: u32,
        flags: u32,
        env: Ptr,
        cwd: Ptr,
        si: Ptr,
        pi: Ptr,
    ) -> u32;
    fn GetFileType(file: SPtr) -> u32;
    fn GetProcessMitigationPolicy(process: SPtr, policy: u32, buffer: Ptr, length: Ptr) -> u32;
    fn GetNumaHighestNodeNumber(highest: Ptr) -> u32;
    fn GetNumaProximityNodeEx(proximity: u32, node: Ptr) -> u32;
    fn GlobalMemoryStatusEx(status: Ptr) -> u32;
    fn GetLocaleInfoW(lcid: u32, lctype: u32, buf: Ptr, cch: i32) -> i32;
    fn LocaleNameToLCID(name: Ptr, flags: u32) -> u32;
    fn LCIDToLocaleName(lcid: u32, name: Ptr, cch: i32, flags: u32) -> i32;
    fn EnumCalendarInfoExEx(callback: Ptr, name: Ptr, calendar: u32, reserved: Ptr, kind: u32, lparam: SPtr) -> u32;
    fn EnumDateFormatsExEx(callback: Ptr, name: Ptr, flags: u32, lparam: SPtr) -> u32;
    fn EnumTimeFormatsEx(callback: Ptr, name: Ptr, flags: u32, lparam: SPtr) -> u32;
    fn GetCalendarInfoW(lcid: u32, calendar: u32, kind: u32, buf: Ptr, cch: i32, value: Ptr) -> i32;
    fn SetCalendarInfoW(lcid: u32, calendar: u32, kind: u32, data: Ptr) -> u32;
    fn SetLocaleInfoW(lcid: u32, lctype: u32, data: Ptr) -> u32;
    fn GetGeoInfoW(location: i32, kind: u32, buf: Ptr, cch: i32, langid: u16) -> i32;
    fn GetNumberFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32;
    fn GetCurrencyFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, access: u32, sa: Ptr, out: Ptr, disposition: Ptr) -> u32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, kind: u32, data: Ptr, size: u32) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn GetComputerNameExW(format: u32, buf: Ptr, size: Ptr) -> u32;
    fn SetComputerNameExW(format: u32, name: Ptr) -> u32;
    fn DnsHostnameToComputerNameExW(host: Ptr, out: Ptr, size: Ptr) -> u32;
    fn minwine_application_recovery(callback: Ptr, parameter: Ptr, ping: u32, flags: u32) -> ();
    fn GetNamedPipeClientComputerNameW(pipe: SPtr, out: Ptr, length: u32) -> u32;
    fn GetDurationFormatEx(name: Ptr, flags: u32, time: Ptr, total: u64, fmt: Ptr, buf: Ptr, cch: i32) -> i32;
}

// kernel32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
