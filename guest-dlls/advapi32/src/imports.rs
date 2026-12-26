//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//! advapi32's registry functions of `api-ms-win-core-registry-l2` are built
//! on kernelbase's l1 ones, as Windows' are (D307).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(name: Ptr, nt: Ptr, file_part: Ptr, rel: Ptr) -> u32;
    fn RtlFreeUnicodeString(s: Ptr) -> ();
    fn NtReplaceKey(new_file: Ptr, key: SPtr, old_file: Ptr) -> u32;
    fn NtOpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32;
    fn NtQueryInformationToken(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtQuerySecurityObject(handle: SPtr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32;
    fn NtSetSecurityObject(handle: SPtr, info: u32, sd: Ptr) -> u32;
    fn NtFsControlFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, code: u32, input: Ptr, input_len: u32, output: Ptr, output_len: u32) -> u32;
    fn NtRenameKey(key: SPtr, name: Ptr) -> u32;
    fn EtwRegisterTraceGuidsW(request: Ptr, context: Ptr, control: Ptr, count: u32, guids: Ptr, image: Ptr, resource: Ptr, out: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameW(out: Ptr, size: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, sam: u32, sa: Ptr, out: Ptr, disposition: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegDeleteKeyExW(key: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegDeleteKeyExA(key: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegEnumKeyExW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegEnumKeyExA(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegQueryValueExA(key: SPtr, name: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, size: u32) -> u32;
    fn RegSetValueExA(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, size: u32) -> u32;
    fn RegQueryInfoKeyW(key: SPtr, class: Ptr, cch_class: Ptr, reserved: Ptr, subkeys: Ptr, max_sub: Ptr, max_class: Ptr, values: Ptr, max_name: Ptr, max_data: Ptr, sd: Ptr, time: Ptr) -> u32;
    fn RegCopyTreeW(src: SPtr, sub: Ptr, dst: SPtr) -> u32;
    fn RegSaveKeyExW(key: SPtr, file: Ptr, sa: Ptr, flags: u32) -> u32;
    fn RegSaveKeyExA(key: SPtr, file: Ptr, sa: Ptr, flags: u32) -> u32;
    fn SetLastError(e: u32) -> ();
    fn RegDeleteValueW(key: SPtr, name: Ptr) -> u32;
    fn RegDeleteTreeW(key: SPtr, sub: Ptr) -> u32;
    fn ExpandEnvironmentStringsW(src: Ptr, dst: Ptr, size: u32) -> u32;
    fn OpenThread(access: u32, inherit: u32, id: u32) -> u64;
    fn GetCurrentThreadId() -> u32;
    fn QueueUserAPC(apc: Ptr, thread: SPtr, param: Ptr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn WaitForSingleObject(h: SPtr, ms: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn LocalAlloc(flags: u32, size: Ptr) -> u64;
    fn LocalFree(mem: Ptr) -> u64;
    fn GetEnvironmentVariableW(name: Ptr, out: Ptr, size: u32) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, w: Ptr, wn: i32, out: Ptr, n: i32, default: Ptr, used: Ptr) -> i32;
    fn RegGetKeySecurity(key: SPtr, info: u32, sd: Ptr, size: Ptr) -> u32;
    fn RegSetKeySecurity(key: SPtr, info: u32, sd: Ptr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn CreateProcessW(app: Ptr, command: Ptr, process: Ptr, thread: Ptr, inherit: u32, flags: u32, env: Ptr, dir: Ptr, startup: Ptr, info: Ptr) -> u32;
    fn CreateProcessA(app: Ptr, command: Ptr, process: Ptr, thread: Ptr, inherit: u32, flags: u32, env: Ptr, dir: Ptr, startup: Ptr, info: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, size: u32, out: Ptr, file_part: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn GetSystemTimeAsFileTime(out: Ptr) -> ();
    fn GetSystemWindowsDirectoryW(out: Ptr, size: u32) -> u32;
    fn CreateDirectoryW(name: Ptr, sa: Ptr) -> u32;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn SetFilePointerEx(file: SPtr, to: u64, now: Ptr, from: u32) -> u32;
    fn ReadFile(file: SPtr, buf: Ptr, size: u32, got: Ptr, overlapped: Ptr) -> u32;
    fn WriteFile(file: SPtr, buf: Ptr, size: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn FlushFileBuffers(file: SPtr) -> u32;
    fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32;
    fn PulseEvent(event: SPtr) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(find: SPtr, data: Ptr) -> u32;
    fn FindClose(find: SPtr) -> u32;
    fn GetFileSecurityW(name: Ptr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32;
    fn SetFileSecurityW(name: Ptr, info: u32, sd: Ptr) -> u32;
    fn AccessCheckAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, desired: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn AccessCheckByTypeAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn AccessCheckByTypeResultListAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn AccessCheckByTypeResultListAndAuditAlarmByHandleW(subsystem: Ptr, id: Ptr, token: SPtr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) -> u32;
    fn ObjectOpenAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, token: SPtr, desired: u32, granted: u32, privileges: Ptr, creation: u32, allowed: u32, on_close: Ptr) -> u32;
    fn ObjectCloseAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32) -> u32;
    fn ObjectDeleteAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32) -> u32;
    fn ObjectPrivilegeAuditAlarmW(subsystem: Ptr, id: Ptr, token: SPtr, desired: u32, privileges: Ptr, allowed: u32) -> u32;
}

// D738 item 6: the random-number part of the CryptoAPI and RtlGenRandom
// take their bytes from bcryptprimitives (D737's `\Device\CNG` path).
guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: Ptr, len: Ptr) -> u32;
}

// advapi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// The descriptors of `ConvertStringSecurityDescriptorToSecurityDescriptorW`,
// which the caller frees with `LocalFree` (D793).
guest_common::local_mem!(LocalAlloc, LocalFree);
