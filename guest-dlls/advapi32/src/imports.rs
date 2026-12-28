//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//! advapi32's registry functions of `api-ms-win-core-registry-l2` are built
//! on kernelbase's l1 ones, as Windows' are (D307).
//!
//! Each import gets a safe wrapper of the same name, with the type of what
//! each argument is (D1421). On a host `cargo check` there is nothing to link,
//! so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlLockHeap(heap: (guest_common::handle::HHeap)) -> u8;
    fn RtlUnlockHeap(heap: (guest_common::handle::HHeap)) -> u8;
    fn RtlNtStatusToDosError(status: (nt_types::NtStatus)) -> crate::Win32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(
        name: (crate::ptr::GuestPtr<u16>), nt: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        file_part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>), rel: Ptr,
    ) -> nt_types::NtStatus;
    fn RtlFreeUnicodeString(s: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> ();
    fn NtReplaceKey(
        new_file: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), key: (crate::handle::HKey),
        old_file: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
    ) -> nt_types::NtStatus;
    fn NtOpenProcessToken(
        process: (crate::handle::Handle), access: u32, token: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> nt_types::NtStatus;
    fn NtQueryInformationToken(
        token: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> nt_types::NtStatus;
    fn NtClose(handle: (crate::handle::Handle)) -> nt_types::NtStatus;
    fn NtQuerySecurityObject(
        handle: (crate::handle::Handle), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
        length: u32, needed: (crate::ptr::GuestPtr<u32>),
    ) -> nt_types::NtStatus;
    fn NtSetSecurityObject(
        handle: (crate::handle::Handle), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
    ) -> nt_types::NtStatus;
    fn NtFsControlFile(
        file: (crate::handle::Handle), event: (crate::handle::Handle), apc: Ptr, ctx: Ptr,
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), code: u32, input: (crate::ptr::GuestPtr<u8>),
        input_len: u32, output: (crate::ptr::GuestPtr<u8>), output_len: u32,
    ) -> nt_types::NtStatus;
    fn NtRenameKey(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
    ) -> nt_types::NtStatus;
    fn EtwRegisterTraceGuidsW(
        request: (crate::ptr::FnPtr<crate::ptr::TraceRequest>), context: Ptr, control: (crate::ptr::GuestPtr<nt_types::abi::Guid>),
        count: u32, guids: (crate::ptr::GuestPtr<crate::ptr::TraceGuidRegistration>),
        image: (crate::ptr::GuestPtr<u16>), resource: (crate::ptr::GuestPtr<u16>),
        out: (crate::ptr::GuestPtr<crate::handle::TraceHandle>),
    ) -> (guest_common::win32::Win32);
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameW(out: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn RegOpenKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32,
        out: (crate::ptr::GuestPtr<crate::handle::HKey>),
    ) -> crate::Win32;
    fn RegCreateKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), reserved: u32, class: (crate::ptr::GuestPtr<u16>),
        options: u32, sam: u32, sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        out: (crate::ptr::GuestPtr<crate::handle::HKey>), disposition: (crate::ptr::GuestPtr<u32>),
    ) -> crate::Win32;
    fn RegCloseKey(key: (crate::handle::HKey)) -> crate::Win32;
    fn RegDeleteKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), sam: u32, reserved: u32,
    ) -> crate::Win32;
    fn RegDeleteKeyExA(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u8>), sam: u32, reserved: u32,
    ) -> crate::Win32;
    fn RegEnumKeyExW(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u16>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: Ptr, class: (crate::ptr::GuestPtr<u16>), cch_class: (crate::ptr::GuestPtr<u32>),
        time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::Win32;
    fn RegEnumKeyExA(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u8>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: Ptr, class: (crate::ptr::GuestPtr<u8>), cch_class: (crate::ptr::GuestPtr<u32>),
        time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::Win32;
    fn RegQueryValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: Ptr, ty: (crate::ptr::GuestPtr<u32>),
        data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::Win32;
    fn RegQueryValueExA(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u8>), reserved: Ptr, ty: (crate::ptr::GuestPtr<u32>),
        data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::Win32;
    fn RegSetValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32, ty: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> crate::Win32;
    fn RegSetValueExA(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u8>), reserved: u32, ty: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> crate::Win32;
    fn RegQueryInfoKeyW(
        key: (crate::handle::HKey), class: (crate::ptr::GuestPtr<u16>), cch_class: (crate::ptr::GuestPtr<u32>),
        reserved: Ptr, subkeys: (crate::ptr::GuestPtr<u32>), max_sub: (crate::ptr::GuestPtr<u32>),
        max_class: (crate::ptr::GuestPtr<u32>), values: (crate::ptr::GuestPtr<u32>),
        max_name: (crate::ptr::GuestPtr<u32>), max_data: (crate::ptr::GuestPtr<u32>), sd: (crate::ptr::GuestPtr<u32>),
        time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::Win32;
    fn RegCopyTreeW(
        src: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), dst: (crate::handle::HKey),
    ) -> crate::Win32;
    fn RegSaveKeyExW(
        key: (crate::handle::HKey), file: (crate::ptr::GuestPtr<u16>),
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), flags: u32,
    ) -> crate::Win32;
    fn RegSaveKeyExA(
        key: (crate::handle::HKey), file: (crate::ptr::GuestPtr<u8>),
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), flags: u32,
    ) -> crate::Win32;
    fn SetLastError(e: (crate::Win32)) -> ();
    fn RegDeleteValueW(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>)) -> crate::Win32;
    fn RegDeleteTreeW(key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>)) -> crate::Win32;
    fn ExpandEnvironmentStringsW(src: (crate::ptr::GuestPtr<u16>), dst: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn DuplicateHandle(
        from: (crate::handle::Handle), h: (crate::handle::Handle), to: (crate::handle::Handle),
        out: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, inherit: u32, options: u32,
    ) -> u32;
    fn OpenThread(access: u32, inherit: u32, id: u32) -> crate::handle::Handle;
    fn GetCurrentThreadId() -> u32;
    fn QueueUserAPC(
        apc: (crate::ptr::FnPtr<crate::ptr::NotifyApc>), thread: (crate::handle::Handle),
        param: (crate::ptr::GuestPtr<crate::ptr::Notice>),
    ) -> u32;
    fn CloseHandle(h: (crate::handle::Handle)) -> u32;
    fn WaitForSingleObject(h: (crate::handle::Handle), ms: u32) -> u32;
    fn CreateMutexW(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), owner: u32, name: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::Handle;
    fn ReleaseMutex(mutex: (crate::handle::Handle)) -> u32;
    fn Sleep(ms: u32) -> ();
    fn LoadLibraryExW(
        name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32,
    ) -> crate::handle::HModule;
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
    fn GetEnvironmentVariableW(name: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, w: (crate::ptr::GuestPtr<u16>), wn: i32, out: (crate::ptr::GuestPtr<u8>), n: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn RegGetKeySecurity(
        key: (crate::handle::HKey), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
        size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::Win32;
    fn RegSetKeySecurity(
        key: (crate::handle::HKey), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
    ) -> crate::Win32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), disposition: u32, flags: u32,
        template: (crate::handle::Handle),
    ) -> crate::handle::Handle;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn CreateProcessW(
        app: (crate::ptr::GuestPtr<u16>), command: (crate::ptr::GuestPtr<u16>),
        process: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        thread: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), inherit: u32, flags: u32, env: Ptr,
        dir: (crate::ptr::GuestPtr<u16>), startup: Ptr, info: (crate::ptr::GuestPtr<nt_types::abi::ProcessInformation>),
    ) -> u32;
    fn CreateProcessA(
        app: (crate::ptr::GuestPtr<u8>), command: (crate::ptr::GuestPtr<u8>),
        process: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        thread: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), inherit: u32, flags: u32, env: Ptr,
        dir: (crate::ptr::GuestPtr<u8>), startup: Ptr, info: (crate::ptr::GuestPtr<nt_types::abi::ProcessInformation>),
    ) -> u32;
    fn GetFullPathNameW(
        name: (crate::ptr::GuestPtr<u16>), size: u32, out: (crate::ptr::GuestPtr<u16>),
        file_part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn GetLastError() -> crate::Win32;
    fn GetSystemTimeAsFileTime(out: (crate::ptr::GuestPtr<nt_types::abi::FileTime>)) -> ();
    fn GetSystemWindowsDirectoryW(out: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn CreateDirectoryW(
        name: (crate::ptr::GuestPtr<u16>), sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
    ) -> u32;
    fn GetFileSizeEx(file: (crate::handle::Handle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn SetFilePointerEx(file: (crate::handle::Handle), to: u64, now: (crate::ptr::GuestPtr<u64>), from: u32) -> u32;
    fn ReadFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), size: u32, got: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn WriteFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), size: u32, done: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn FlushFileBuffers(file: (crate::handle::Handle)) -> u32;
    fn MoveFileExW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn PulseEvent(event: (crate::handle::Handle)) -> u32;
    fn FindFirstFileW(
        name: (crate::ptr::GuestPtr<u16>), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> crate::handle::Handle;
    fn FindNextFileW(find: (crate::handle::Handle), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>)) -> u32;
    fn FindClose(find: (crate::handle::Handle)) -> u32;
    fn GetFileSecurityW(
        name: (crate::ptr::GuestPtr<u16>), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
        length: u32, needed: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn SetFileSecurityW(
        name: (crate::ptr::GuestPtr<u16>), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
    ) -> u32;
    fn AccessCheckAndAuditAlarmW(
        subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), type_name: (crate::ptr::GuestPtr<u16>),
        name: (crate::ptr::GuestPtr<u16>), sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), desired: u32,
        mapping: (crate::ptr::GuestPtr<crate::ptr::GenericMapping>), creation: u32,
        granted: (crate::ptr::GuestPtr<u32>), status: (crate::ptr::GuestPtr<u32>),
        on_close: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn AccessCheckByTypeAndAuditAlarmW(
        subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), type_name: (crate::ptr::GuestPtr<u16>),
        name: (crate::ptr::GuestPtr<u16>), sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
        principal: (crate::ptr::GuestPtr<crate::ptr::Sid>), desired: u32, audit: u32, flags: u32,
        types: (crate::ptr::GuestPtr<crate::ptr::ObjectTypeEntry>), count: u32,
        mapping: (crate::ptr::GuestPtr<crate::ptr::GenericMapping>), creation: u32,
        granted: (crate::ptr::GuestPtr<u32>), status: (crate::ptr::GuestPtr<u32>),
        on_close: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn AccessCheckByTypeResultListAndAuditAlarmW(
        subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), type_name: (crate::ptr::GuestPtr<u16>),
        name: (crate::ptr::GuestPtr<u16>), sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
        principal: (crate::ptr::GuestPtr<crate::ptr::Sid>), desired: u32, audit: u32, flags: u32,
        types: (crate::ptr::GuestPtr<crate::ptr::ObjectTypeEntry>), count: u32,
        mapping: (crate::ptr::GuestPtr<crate::ptr::GenericMapping>), creation: u32,
        granted: (crate::ptr::GuestPtr<u32>), status: (crate::ptr::GuestPtr<u32>),
        on_close: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn AccessCheckByTypeResultListAndAuditAlarmByHandleW(
        subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), token: (crate::handle::Handle),
        type_name: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>),
        sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
        principal: (crate::ptr::GuestPtr<crate::ptr::Sid>), desired: u32, audit: u32, flags: u32,
        types: (crate::ptr::GuestPtr<crate::ptr::ObjectTypeEntry>), count: u32,
        mapping: (crate::ptr::GuestPtr<crate::ptr::GenericMapping>), creation: u32,
        granted: (crate::ptr::GuestPtr<u32>), status: (crate::ptr::GuestPtr<u32>),
        on_close: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn ObjectOpenAuditAlarmW(
        subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), type_name: (crate::ptr::GuestPtr<u16>),
        name: (crate::ptr::GuestPtr<u16>), sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>),
        token: (crate::handle::Handle), desired: u32, granted: u32,
        privileges: (crate::ptr::GuestPtr<crate::ptr::PrivilegeSet>), creation: u32, allowed: u32,
        on_close: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn ObjectCloseAuditAlarmW(subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), on_close: u32) -> u32;
    fn ObjectDeleteAuditAlarmW(subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), on_close: u32) -> u32;
    fn ObjectPrivilegeAuditAlarmW(
        subsystem: (crate::ptr::GuestPtr<u16>), id: (crate::handle::HandleId), token: (crate::handle::Handle), desired: u32,
        privileges: (crate::ptr::GuestPtr<crate::ptr::PrivilegeSet>), allowed: u32,
    ) -> u32;
}

// D738 item 6: the random-number part of the CryptoAPI and RtlGenRandom
// take their bytes from bcryptprimitives (D737's `\Device\CNG` path).
guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: (crate::ptr::GuestPtr<u8>), len: Ptr) -> u32;
}

// advapi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// The descriptors of `ConvertStringSecurityDescriptorToSecurityDescriptorW`,
// which the caller frees with `LocalFree` (D793).
guest_common::local_mem!(LocalAlloc, LocalFree);
