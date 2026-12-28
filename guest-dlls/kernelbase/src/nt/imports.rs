//! Functions imported from our ntdll.dll, through the import library that
//! guest-build generates from `ntdll/exports.def`. Each gets a safe wrapper of the
//! same name, whose types are its parameters' meanings. On a host `cargo check`
//! there is nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_typed;
    fn NtClose(handle: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlNtStatusToDosError(status: (nt_types::NtStatus)) -> (crate::answer::Win32);
    fn RtlAcquirePebLock() -> ();
    fn RtlReleasePebLock() -> ();
    fn RtlQueryEnvironmentVariable_U(
        environment: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        value: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
    ) -> (nt_types::NtStatus);
    fn RtlSetEnvironmentVariable(
        environment: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
        name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        value: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
    ) -> (nt_types::NtStatus);
    fn RtlSetEnvironmentStrings(block: (crate::ptr::GuestPtr<u16>), bytes: usize) -> (nt_types::NtStatus);
    fn RtlExpandEnvironmentStrings_U(
        environment: (crate::ptr::GuestPtr<u16>), source: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        to: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), bytes: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn RtlDosPathNameToNtPathName_U_WithStatus(
        name: (crate::ptr::GuestPtr<u16>), nt: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        file_part: (crate::ptr::GuestPtr<u16>), relative: (crate::ptr::GuestPtr<u8>),
    ) -> (nt_types::NtStatus);
    fn RtlFreeUnicodeString(s: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> ();
    fn NtCreateFile(
        file: (crate::ptr::GuestPtr<crate::handle::FileHandle>), access: u32,
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), allocation: (crate::ptr::GuestPtr<u64>),
        attributes: u32, share: u32, disposition: u32, options: u32, ea: (crate::ptr::GuestPtr<u8>), ea_length: u32,
    ) -> (nt_types::NtStatus);
    fn NtOpenFile(
        file: (crate::ptr::GuestPtr<crate::handle::FileHandle>), access: u32,
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), share: u32, options: u32,
    ) -> (nt_types::NtStatus);
    fn NtReadFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        buffer: (crate::ptr::GuestPtr<u8>), length: u32, offset: (crate::ptr::GuestPtr<u64>),
        key: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtWriteFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        buffer: (crate::ptr::GuestPtr<u8>), length: u32, offset: (crate::ptr::GuestPtr<u64>),
        key: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtFsControlFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), code: u32,
        input: (crate::ptr::GuestPtr<u8>), input_length: u32, output: (crate::ptr::GuestPtr<u8>), output_length: u32,
    ) -> (nt_types::NtStatus);
    fn NtQueryInformationFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32,
    ) -> (nt_types::NtStatus);
    fn NtSetInformationFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32,
    ) -> (nt_types::NtStatus);
    fn NtQueryVolumeInformationFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32,
    ) -> (nt_types::NtStatus);
    fn NtQueryDirectoryFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32, single: u8,
        name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), restart: u8,
    ) -> (nt_types::NtStatus);
    fn NtQueryObject(
        object: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        needed: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtFlushBuffersFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
    ) -> (nt_types::NtStatus);
    fn NtLockFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        offset: (crate::ptr::GuestPtr<u64>), length: (crate::ptr::GuestPtr<u64>), key: u32, fail: u8, exclusive: u8,
    ) -> (nt_types::NtStatus);
    fn NtUnlockFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        offset: (crate::ptr::GuestPtr<u64>), length: (crate::ptr::GuestPtr<u64>), key: u32,
    ) -> (nt_types::NtStatus);
    fn NtCancelIoFileEx(
        file: (crate::handle::FileHandle), request: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
    ) -> (nt_types::NtStatus);
    fn NtCancelIoFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
    ) -> (nt_types::NtStatus);
    fn NtCancelSynchronousIoFile(
        thread: (crate::handle::Handle), request: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
    ) -> (nt_types::NtStatus);
    fn NtWaitForSingleObject(
        object: (crate::handle::Handle), alertable: u8, timeout: (crate::ptr::GuestPtr<i64>),
    ) -> (nt_types::NtStatus);
    fn NtDelayExecution(alertable: u8, interval: (crate::ptr::GuestPtr<i64>)) -> (nt_types::NtStatus);
    fn NtDeviceIoControlFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), code: u32,
        input: (crate::ptr::GuestPtr<u8>), input_length: u32, output: (crate::ptr::GuestPtr<u8>), output_length: u32,
    ) -> (nt_types::NtStatus);
    fn NtNotifyChangeDirectoryFileEx(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        buffer: (crate::ptr::GuestPtr<u8>), length: u32, filter: u32, watch_tree: u8, class: u32,
    ) -> (nt_types::NtStatus);
    fn NtCreateNamedPipeFile(
        file: (crate::ptr::GuestPtr<crate::handle::FileHandle>), access: u32,
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), share: u32, disposition: u32, options: u32,
        pipe_type: u32, read_mode: u32, completion_mode: u32, instances: u32, inbound: u32, outbound: u32,
        timeout: (crate::ptr::GuestPtr<i64>),
    ) -> (nt_types::NtStatus);
    fn NtCreateEvent(
        event: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32,
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), kind: u32, set: u8,
    ) -> (nt_types::NtStatus);
    fn NtCreateIoCompletion(
        port: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32,
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), threads: u32,
    ) -> (nt_types::NtStatus);
    fn NtSetIoCompletion(
        port: (crate::handle::Handle), key: (crate::nt::Key), context: (crate::nt::IoContext),
        status: (nt_types::NtStatus), information: usize,
    ) -> (nt_types::NtStatus);
    fn NtRemoveIoCompletion(
        port: (crate::handle::Handle), key: (crate::ptr::GuestPtr<crate::nt::Key>),
        context: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::Overlapped>>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), timeout: (crate::ptr::GuestPtr<i64>),
    ) -> (nt_types::NtStatus);
    fn NtRemoveIoCompletionEx(
        port: (crate::handle::Handle), entries: (crate::ptr::GuestPtr<crate::nt::OverlappedEntry>), count: u32,
        removed: (crate::ptr::GuestPtr<u32>), timeout: (crate::ptr::GuestPtr<i64>), alertable: u8,
    ) -> (nt_types::NtStatus);
    fn NtOpenProcessToken(
        process: (crate::handle::Handle), access: u32, token: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> (nt_types::NtStatus);
    fn NtAdjustPrivilegesToken(
        token: (crate::handle::Handle), disable_all: u8, new: (crate::ptr::GuestPtr<crate::nt::OnePrivilege>),
        length: u32, previous: (crate::ptr::GuestPtr<crate::nt::OnePrivilege>), needed: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtQueryInformationToken(
        token: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        needed: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn minwine_dos_devices(
        op: u32, name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        target: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), list: (crate::ptr::GuestPtr<u16>), length: u32,
        needed: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn minwine_dll_directories(
        name: (crate::ptr::GuestPtr<u16>), search: u32, list: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> (nt_types::NtStatus);
    fn LdrGetDllHandle(
        path: (crate::ptr::GuestPtr<u16>), characteristics: (crate::ptr::GuestPtr<u32>),
        name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        module: (crate::ptr::GuestPtr<crate::handle::HModule>),
    ) -> (nt_types::NtStatus);
    fn LdrAddRefDll(flags: u32, module: (crate::handle::HModule)) -> (nt_types::NtStatus);
    fn RtlImageNtHeaderEx(
        flags: u32, base: (crate::ptr::GuestPtr<u8>), size: u64,
        headers: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>),
    ) -> (nt_types::NtStatus);
    fn NtCreateSection(
        section: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32,
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), size: (crate::ptr::GuestPtr<u64>), protect: u32,
        attributes: u32, file: (crate::handle::FileHandle),
    ) -> (nt_types::NtStatus);
    fn NtMapViewOfSection(
        section: (crate::handle::Handle), process: (crate::handle::Handle),
        base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), zero_bits: usize, commit: usize,
        offset: (crate::ptr::GuestPtr<u64>), size: (crate::ptr::GuestPtr<usize>), inherit: u32, allocation: u32,
        protect: u32,
    ) -> (nt_types::NtStatus);
    fn NtUnmapViewOfSection(
        process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<u8>),
    ) -> (nt_types::NtStatus);
    fn NtQueryInformationByName(
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), info: (crate::ptr::GuestPtr<u8>), length: u32,
        class: u32,
    ) -> (nt_types::NtStatus);
    fn RtlDetermineDosPathNameType_U(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn NtQueryFullAttributesFile(
        name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), info: (crate::ptr::GuestPtr<crate::nt::NetworkOpen>),
    ) -> (nt_types::NtStatus);
    fn NtGetTickCount() -> u32;
    fn RtlGetFullPathName_U(
        name: (crate::ptr::GuestPtr<u16>), bytes: u32, to: (crate::ptr::GuestPtr<u16>),
        file_part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn RtlGetCurrentDirectory_U(bytes: u32, to: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RtlSetCurrentDirectory_U(name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> (nt_types::NtStatus);
    fn RtlGetSearchPath(path: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>)) -> (nt_types::NtStatus);
    fn RtlSetSearchPathMode(flags: u32) -> (nt_types::NtStatus);
    fn RtlReleasePath(path: (crate::ptr::GuestPtr<u16>)) -> ();
}
