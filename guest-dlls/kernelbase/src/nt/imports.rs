//! Functions imported from our ntdll.dll, through the import library that
//! guest-build generates from `ntdll/exports.def`. Each gets a safe wrapper of the
//! same name, whose types are its parameters' meanings. On a host `cargo check`
//! there is nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_typed;
    fn NtClose(handle: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlNtStatusToDosError(status: (nt_types::NtStatus)) -> (crate::answer::Win32);
    fn RtlAcquirePebLock() -> ();
    fn RtlReleasePebLock() -> ();
    fn RtlQueryEnvironmentVariable(
        environment: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), name_len: usize,
        value: (crate::ptr::GuestPtr<u16>), room: usize, value_len: (crate::ptr::GuestPtr<usize>),
    ) -> (nt_types::NtStatus);
    fn RtlSetEnvironmentVar(
        environment: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>), name: (crate::ptr::GuestPtr<u16>),
        name_len: usize, value: (crate::ptr::GuestPtr<u16>), value_len: usize,
    ) -> (nt_types::NtStatus);
    fn RtlSetEnvironmentStrings(block: (crate::ptr::GuestPtr<u16>), bytes: usize) -> (nt_types::NtStatus);
    fn RtlExpandEnvironmentStrings(
        environment: (crate::ptr::GuestPtr<u16>), source: (crate::ptr::GuestPtr<u16>), source_len: usize,
        to: (crate::ptr::GuestPtr<u16>), to_len: usize, needed: (crate::ptr::GuestPtr<usize>),
    ) -> (nt_types::NtStatus);
    fn RtlDosPathNameToNtPathName_U_WithStatus(
        name: (crate::ptr::GuestPtr<u16>), nt: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        file_part: (crate::ptr::GuestPtr<u16>), relative: (crate::ptr::GuestPtr<u8>),
    ) -> (nt_types::NtStatus);
    fn RtlIsDosDeviceName_U(name: (crate::ptr::GuestPtr<u16>)) -> u32;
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
        token: (crate::handle::Handle), disable_all: u8, new: (crate::ptr::GuestPtr<crate::nt::TokenPrivileges>),
        length: u32, previous: (crate::ptr::GuestPtr<crate::nt::TokenPrivileges>), needed: (crate::ptr::GuestPtr<u32>),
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
    fn NtAllocateVirtualMemory(
        process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), zero_bits: usize, size: (crate::ptr::GuestPtr<usize>), kind: u32, protect: u32,
    ) -> (nt_types::NtStatus);
    fn NtAllocateVirtualMemoryEx(
        process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: (crate::ptr::GuestPtr<usize>), kind: u32, protect: u32,
        parameters: (crate::ptr::GuestPtr<crate::memory::ExtendedParameter>), count: u32,
    ) -> (nt_types::NtStatus);
    fn NtFreeVirtualMemory(process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: (crate::ptr::GuestPtr<usize>), kind: u32) -> (nt_types::NtStatus);
    fn NtProtectVirtualMemory(
        process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: (crate::ptr::GuestPtr<usize>), new: u32, old: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtQueryVirtualMemory(
        process: (crate::handle::Handle), at: (crate::ptr::GuestPtr<u8>), class: u32, info: (crate::ptr::GuestPtr<u8>), length: usize, written: (crate::ptr::GuestPtr<usize>),
    ) -> (nt_types::NtStatus);
    fn NtReadVirtualMemory(
        process: (crate::handle::Handle), at: (crate::ptr::GuestPtr<u8>), to: (crate::ptr::GuestPtr<u8>), length: usize, done: (crate::ptr::GuestPtr<usize>),
    ) -> (nt_types::NtStatus);
    fn NtGetWriteWatch(
        process: (crate::handle::Handle), flags: u32, base: (crate::ptr::GuestPtr<u8>), size: usize, addresses: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), count: (crate::ptr::GuestPtr<usize>), granularity: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtResetWriteWatch(process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<u8>), size: usize) -> (nt_types::NtStatus);
    fn RtlAllocateHeap(heap: (guest_common::handle::HHeap), flags: u32, size: usize) -> (crate::ptr::GuestPtr<u8>);
    fn RtlReAllocateHeap(heap: (guest_common::handle::HHeap), flags: u32, block: (crate::ptr::GuestPtr<u8>), size: usize) -> (crate::ptr::GuestPtr<u8>);
    fn RtlFreeHeap(heap: (guest_common::handle::HHeap), flags: u32, block: (crate::ptr::GuestPtr<u8>)) -> u8;
    fn RtlSizeHeap(heap: (guest_common::handle::HHeap), flags: u32, block: (crate::ptr::GuestPtr<u8>)) -> usize;
    fn RtlCreateHeap(
        flags: u32, base: (crate::ptr::GuestPtr<u8>), reserve: usize, commit: usize, lock: (crate::ptr::GuestPtr<u8>), parameters: (crate::ptr::GuestPtr<u8>),
    ) -> (guest_common::handle::HHeap);
    fn RtlDestroyHeap(heap: (guest_common::handle::HHeap)) -> (guest_common::handle::HHeap);
    fn RtlValidateHeap(heap: (guest_common::handle::HHeap), flags: u32, block: (crate::ptr::GuestPtr<u8>)) -> u8;
    fn RtlCompactHeap(heap: (guest_common::handle::HHeap), flags: u32) -> usize;
    fn RtlLockHeap(heap: (guest_common::handle::HHeap)) -> u8;
    fn RtlUnlockHeap(heap: (guest_common::handle::HHeap)) -> u8;
    fn RtlWalkHeap(heap: (guest_common::handle::HHeap), entry: (crate::ptr::GuestPtr<nt_types::abi::RtlHeapWalkEntry>)) -> (nt_types::NtStatus);
    fn RtlGetProcessHeaps(room: u32, heaps: (crate::ptr::GuestPtr<guest_common::handle::HHeap>)) -> u32;
    fn RtlQueryHeapInformation(
        heap: (guest_common::handle::HHeap), class: u32, info: (crate::ptr::GuestPtr<u8>), length: usize, needed: (crate::ptr::GuestPtr<usize>),
    ) -> (nt_types::NtStatus);
    fn RtlSetHeapInformation(heap: (guest_common::handle::HHeap), class: u32, info: (crate::ptr::GuestPtr<u8>), length: usize) -> (nt_types::NtStatus);
    fn NtQuerySystemInformation(class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtQueryEvent(event: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtOpenEvent(handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>)) -> (nt_types::NtStatus);
    fn NtOpenTimer(handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>)) -> (nt_types::NtStatus);
    fn NtOpenMutant(handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>)) -> (nt_types::NtStatus);
    fn NtOpenSemaphore(handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>)) -> (nt_types::NtStatus);
    fn NtOpenSection(handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>)) -> (nt_types::NtStatus);
    fn NtSetEvent(event: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtResetEvent(event: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtPulseEvent(event: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtCreateMutant(mutant: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), owned: u8) -> (nt_types::NtStatus);
    fn NtReleaseMutant(mutant: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<i32>)) -> (nt_types::NtStatus);
    fn NtCreateSemaphore(semaphore: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), initial: i32, most: i32) -> (nt_types::NtStatus);
    fn NtReleaseSemaphore(semaphore: (crate::handle::Handle), count: i32, previous: (crate::ptr::GuestPtr<i32>)) -> (nt_types::NtStatus);
    fn NtCreateTimer(timer: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), kind: u32) -> (nt_types::NtStatus);
    fn NtCreateTimer2(timer: (crate::ptr::GuestPtr<crate::handle::Handle>), reserved: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), attributes: u32, access: u32) -> (nt_types::NtStatus);
    fn NtSetTimer(timer: (crate::handle::Handle), due: (crate::ptr::GuestPtr<i64>), routine: (crate::ptr::FnPtr<crate::sync::TimerRoutine>), argument: (crate::nt::Param), resume: u8, period: i32, previous: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn NtCancelTimer(timer: (crate::handle::Handle), was_set: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn NtWaitForMultipleObjects(count: u32, objects: (crate::ptr::GuestPtr<crate::handle::Handle>), kind: u32, alertable: u8, timeout: (crate::ptr::GuestPtr<i64>)) -> (nt_types::NtStatus);
    fn NtSignalAndWaitForSingleObject(signal: (crate::handle::Handle), wait: (crate::handle::Handle), alertable: u8, timeout: (crate::ptr::GuestPtr<i64>)) -> (nt_types::NtStatus);
    fn NtYieldExecution() -> (nt_types::NtStatus);
    fn RtlInitializeCriticalSectionAndSpinCount(section: (crate::ptr::GuestPtr<nt_types::abi::RtlCriticalSection>), spin: u32) -> (nt_types::NtStatus);
    fn RtlInitializeCriticalSectionEx(section: (crate::ptr::GuestPtr<nt_types::abi::RtlCriticalSection>), spin: u32, flags: u32) -> (nt_types::NtStatus);
    fn RtlSleepConditionVariableCS(variable: (crate::ptr::GuestPtr<crate::sync::ConditionVariable>), section: (crate::ptr::GuestPtr<nt_types::abi::RtlCriticalSection>), timeout: (crate::ptr::GuestPtr<i64>)) -> (nt_types::NtStatus);
    fn RtlSleepConditionVariableSRW(variable: (crate::ptr::GuestPtr<crate::sync::ConditionVariable>), lock: (crate::ptr::GuestPtr<crate::sync::SrwLock>), timeout: (crate::ptr::GuestPtr<i64>), flags: u32) -> (nt_types::NtStatus);
    fn RtlRunOnceBeginInitialize(once: (crate::ptr::GuestPtr<crate::sync::InitOnce>), flags: u32, context: (crate::ptr::GuestPtr<crate::nt::Param>)) -> (nt_types::NtStatus);
    fn RtlRunOnceComplete(once: (crate::ptr::GuestPtr<crate::sync::InitOnce>), flags: u32, context: (crate::nt::Param)) -> (nt_types::NtStatus);
    fn RtlRunOnceExecuteOnce(once: (crate::ptr::GuestPtr<crate::sync::InitOnce>), init: (crate::ptr::FnPtr<crate::sync::InitRoutine>), parameter: (crate::nt::Param), context: (crate::ptr::GuestPtr<crate::nt::Param>)) -> (nt_types::NtStatus);
    fn RtlWaitOnAddress(at: (crate::ptr::GuestPtr<u8>), compare: (crate::ptr::GuestPtr<u8>), size: usize, timeout: (crate::ptr::GuestPtr<i64>)) -> (nt_types::NtStatus);
    fn RtlInitBarrier(barrier: (crate::ptr::GuestPtr<crate::sync::Barrier>), threads: u32, spin: u32) -> (nt_types::NtStatus);
    fn RtlBarrier(barrier: (crate::ptr::GuestPtr<crate::sync::Barrier>), flags: u32) -> u8;
    fn RtlRaiseStatus(status: (nt_types::NtStatus)) -> ();
    fn NtFlushVirtualMemory(process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: (crate::ptr::GuestPtr<usize>), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>)) -> (nt_types::NtStatus);
    fn NtCreatePrivateNamespace(namespace: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), boundary: (crate::ptr::GuestPtr<crate::namespace::Boundary>)) -> (nt_types::NtStatus);
    fn NtOpenPrivateNamespace(namespace: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), boundary: (crate::ptr::GuestPtr<crate::namespace::Boundary>)) -> (nt_types::NtStatus);
    fn NtDeletePrivateNamespace(namespace: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlCreateBoundaryDescriptor(name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), flags: u32) -> (crate::ptr::GuestPtr<crate::namespace::Boundary>);
    fn RtlAddSIDToBoundaryDescriptor(descriptor: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::namespace::Boundary>>), sid: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> (nt_types::NtStatus);
    fn RtlAddIntegrityLabelToBoundaryDescriptor(descriptor: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::namespace::Boundary>>), sid: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> (nt_types::NtStatus);
    fn RtlDeleteBoundaryDescriptor(descriptor: (crate::ptr::GuestPtr<crate::namespace::Boundary>)) -> ();
    fn NtQueryInformationThread(thread: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtSetInformationThread(thread: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32) -> (nt_types::NtStatus);
    fn NtCreateThreadEx(thread: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, attributes: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), process: (crate::handle::Handle), start: (crate::ptr::FnPtr<crate::thread::Start>), parameter: (crate::nt::Param), flags: u32, zero_bits: usize, commit: usize, reserve: usize, list: (crate::ptr::GuestPtr<nt_types::abi::PsAttributeList<2>>)) -> (nt_types::NtStatus);
    fn NtTerminateThread(thread: (crate::handle::Handle), code: u32) -> (nt_types::NtStatus);
    fn NtResumeThread(thread: (crate::handle::Handle), before: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtSuspendThread(thread: (crate::handle::Handle), before: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtOpenThread(thread: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, attributes: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), id: (crate::ptr::GuestPtr<nt_types::abi::ClientId>)) -> (nt_types::NtStatus);
    fn NtQueueApcThread(thread: (crate::handle::Handle), dispatcher: (crate::ptr::FnPtr<crate::thread::Dispatcher>), routine: (crate::ptr::FnPtr<crate::thread::ApcRoutine>), data: (crate::nt::Param), context: (crate::actctx::HActCtx)) -> (nt_types::NtStatus);
    fn RtlExitUserThread(code: u32) -> ();
    fn RtlGetActiveActivationContext(context: (crate::ptr::GuestPtr<crate::actctx::HActCtx>)) -> (nt_types::NtStatus);
    fn RtlReleaseActivationContext(context: (crate::actctx::HActCtx)) -> ();
    fn RtlActivateActivationContext(flags: u32, context: (crate::actctx::HActCtx), cookie: (crate::ptr::GuestPtr<crate::actctx::Cookie>)) -> (nt_types::NtStatus);
    fn RtlActivateActivationContextEx(flags: u32, teb: (crate::ptr::GuestPtr<nt_types::abi::Teb>), context: (crate::actctx::HActCtx), cookie: (crate::ptr::GuestPtr<crate::actctx::Cookie>)) -> (nt_types::NtStatus);
    fn RtlDeactivateActivationContext(flags: u32, cookie: (crate::actctx::Cookie)) -> ();
    fn RtlFlsAlloc(callback: (crate::ptr::FnPtr<crate::tls::FlsCallback>), index: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlFlsFree(index: u32) -> (nt_types::NtStatus);
    fn RtlFlsGetValue(index: u32, value: (crate::ptr::GuestPtr<crate::nt::Param>)) -> (nt_types::NtStatus);
    fn RtlFlsSetValue(index: u32, value: (crate::nt::Param)) -> (nt_types::NtStatus);
    fn RtlProcessFlsData(data: (crate::ptr::GuestPtr<crate::tls::FlsData>), flags: u32) -> ();
    fn NtQueryInformationProcess(process: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtSetInformationProcess(process: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32) -> (nt_types::NtStatus);
    fn NtQuerySystemInformationEx(class: u32, input: (crate::ptr::GuestPtr<u8>), input_length: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtTerminateProcess(process: (crate::handle::Handle), status: u32) -> (nt_types::NtStatus);
    fn NtGetContextThread(thread: (crate::handle::Handle), context: (crate::ptr::GuestPtr<crate::except::Context>)) -> (nt_types::NtStatus);
    fn NtSetContextThread(thread: (crate::handle::Handle), context: (crate::ptr::GuestPtr<crate::except::Context>)) -> (nt_types::NtStatus);
    fn RtlRaiseException(record: (crate::ptr::GuestPtr<nt_types::abi::ExceptionRecord>)) -> ();
    fn RtlEncodePointer(filter: (crate::ptr::FnPtr<crate::except::TopFilter>)) -> (crate::except::Encoded);
    fn RtlDecodePointer(filter: (crate::except::Encoded)) -> (crate::ptr::FnPtr<crate::except::TopFilter>);
    fn RtlSetUnhandledExceptionFilter(filter: (crate::ptr::FnPtr<crate::except::TopFilter>)) -> ();
    fn minwine_report_unhandled(pointers: (crate::ptr::GuestPtr<nt_types::abi::ExceptionPointers>)) -> ();
    fn RtlCopyContext(to: (crate::ptr::GuestPtr<crate::except::Context>), flags: u32, from: (crate::ptr::GuestPtr<crate::except::Context>)) -> (nt_types::NtStatus);
    fn RtlGetEnabledExtendedFeatures(mask: u64) -> u64;
    fn RtlGetExtendedContextLength2(flags: u32, length: (crate::ptr::GuestPtr<u32>), mask: u64) -> (nt_types::NtStatus);
    fn RtlInitializeExtendedContext2(
        buffer: (crate::ptr::GuestPtr<u8>), flags: u32, context: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::except::ContextEx>>), mask: u64,
    ) -> (nt_types::NtStatus);
    fn RtlLocateLegacyContext(context: (crate::ptr::GuestPtr<crate::except::ContextEx>), length: (crate::ptr::GuestPtr<u32>)) -> (crate::ptr::GuestPtr<crate::except::Context>);
    fn NtDuplicateObject(source_process: (crate::handle::Handle), source: (crate::handle::Handle), target_process: (crate::handle::Handle), target: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, attributes: u32, options: u32) -> (nt_types::NtStatus);
    fn NtSetInformationObject(handle: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32) -> (nt_types::NtStatus);
    fn NtFlushInstructionCache(process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<u8>), length: usize) -> (nt_types::NtStatus);
    fn RtlExitUserProcess(status: u32) -> ();
    fn RtlWow64EnableFsRedirectionEx(off: (crate::process::Redirection), old: (crate::ptr::GuestPtr<crate::process::Redirection>)) -> (nt_types::NtStatus);
    fn RtlWow64EnableFsRedirection(enable: u8) -> (nt_types::NtStatus);
    fn NtIsProcessInJob(process: (crate::handle::Handle), job: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlGetThreadErrorMode() -> u32;
    fn RtlSetThreadErrorMode(mode: u32, old: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn DbgUiConnectToDbg() -> (nt_types::NtStatus);
    fn DbgUiContinue(client_id: (crate::ptr::GuestPtr<nt_types::abi::ClientId>), status: u32) -> (nt_types::NtStatus);
    fn DbgUiConvertStateChangeStructure(change: (crate::ptr::GuestPtr<nt_types::debug::WaitStateChange>), event: (crate::ptr::GuestPtr<nt_types::debug::DebugEvent>)) -> (nt_types::NtStatus);
    fn DbgUiConvertStateChangeStructureEx(change: (crate::ptr::GuestPtr<nt_types::debug::WaitStateChange>), event: (crate::ptr::GuestPtr<nt_types::debug::DebugEvent>)) -> (nt_types::NtStatus);
    fn DbgUiDebugActiveProcess(process: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn DbgUiGetThreadDebugObject() -> (crate::handle::Handle);
    fn DbgUiStopDebugging(process: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn DbgUiWaitStateChange(change: (crate::ptr::GuestPtr<nt_types::debug::WaitStateChange>), timeout: (crate::ptr::GuestPtr<i64>)) -> (nt_types::NtStatus);
    fn minwine_debug_string(code: u32, parameters: (crate::ptr::GuestPtr<nt_types::Ptr>), count: u32) -> u32;
    fn vDbgPrintExWithPrefix(prefix: (crate::ptr::GuestPtr<u8>), component: u32, level: u32, format: (crate::ptr::GuestPtr<u8>), arguments: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn NtOpenProcess(process: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, attributes: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), id: (crate::ptr::GuestPtr<nt_types::abi::ClientId>)) -> (nt_types::NtStatus);
    fn NtWriteVirtualMemory(process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<u8>), buffer: (crate::ptr::GuestPtr<u8>), size: usize, written: (crate::ptr::GuestPtr<usize>)) -> (nt_types::NtStatus);
    fn NtLockVirtualMemory(process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: (crate::ptr::GuestPtr<usize>), map: u32) -> (nt_types::NtStatus);
    fn NtUnlockVirtualMemory(process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: (crate::ptr::GuestPtr<usize>), map: u32) -> (nt_types::NtStatus);
    fn NtSetInformationVirtualMemory(process: (crate::handle::Handle), class: u32, count: usize, ranges: (crate::ptr::GuestPtr<crate::nt::MemoryRange>), info: (crate::ptr::GuestPtr<u32>), length: u32) -> (nt_types::NtStatus);
    fn NtQueryMutant(mutant: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtQuerySection(section: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: usize, needed: (crate::ptr::GuestPtr<usize>)) -> (nt_types::NtStatus);
    fn NtQuerySemaphore(semaphore: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtGetNextThread(process: (crate::handle::Handle), thread: (crate::handle::Handle), access: u32, attributes: u32, flags: u32, next: (crate::ptr::GuestPtr<crate::handle::Handle>)) -> (nt_types::NtStatus);
    fn NtQueryPerformanceCounter(counter: (crate::ptr::GuestPtr<u64>), frequency: (crate::ptr::GuestPtr<u64>)) -> (nt_types::NtStatus);
    fn TpAllocPool(pool: (crate::ptr::GuestPtr<crate::pool::HPool>), reserved: (crate::nt::Param)) -> (nt_types::NtStatus);
    fn TpSetPoolMinThreads(pool: (crate::pool::HPool), min: u32) -> (nt_types::NtStatus);
    fn TpSetPoolStackInformation(pool: (crate::pool::HPool), info: (crate::ptr::GuestPtr<crate::pool::StackInformation>)) -> (nt_types::NtStatus);
    fn TpQueryPoolStackInformation(pool: (crate::pool::HPool), info: (crate::ptr::GuestPtr<crate::pool::StackInformation>)) -> (nt_types::NtStatus);
    fn TpAllocWork(work: (crate::ptr::GuestPtr<crate::pool::HWork>), callback: (crate::ptr::FnPtr<crate::pool::WorkCallback>), context: (crate::nt::Param), environment: (crate::ptr::GuestPtr<crate::pool::CallbackEnviron>)) -> (nt_types::NtStatus);
    fn TpAllocTimer(timer: (crate::ptr::GuestPtr<crate::pool::HPoolTimer>), callback: (crate::ptr::FnPtr<crate::pool::TimerCallback>), context: (crate::nt::Param), environment: (crate::ptr::GuestPtr<crate::pool::CallbackEnviron>)) -> (nt_types::NtStatus);
    fn TpAllocWait(wait: (crate::ptr::GuestPtr<crate::pool::HPoolWait>), callback: (crate::ptr::FnPtr<crate::pool::WaitCallback>), context: (crate::nt::Param), environment: (crate::ptr::GuestPtr<crate::pool::CallbackEnviron>)) -> (nt_types::NtStatus);
    fn TpAllocIoCompletion(io: (crate::ptr::GuestPtr<crate::pool::HPoolIo>), file: (crate::handle::FileHandle), callback: (crate::ptr::FnPtr<crate::pool::IoCallback>), context: (crate::nt::Param), environment: (crate::ptr::GuestPtr<crate::pool::CallbackEnviron>)) -> (nt_types::NtStatus);
    fn TpAllocCleanupGroup(group: (crate::ptr::GuestPtr<crate::pool::HCleanupGroup>)) -> (nt_types::NtStatus);
    fn TpSimpleTryPost(callback: (crate::ptr::FnPtr<crate::pool::SimpleCallback>), context: (crate::nt::Param), environment: (crate::ptr::GuestPtr<crate::pool::CallbackEnviron>)) -> (nt_types::NtStatus);
    fn TpCallbackMayRunLong(instance: (crate::pool::HInstance)) -> (nt_types::NtStatus);
    fn RtlQueueWorkItem(function: (crate::ptr::FnPtr<crate::pool::WorkItem>), context: (crate::nt::Param), flags: u32) -> (nt_types::NtStatus);
    fn RtlRegisterWait(wait: (crate::ptr::GuestPtr<crate::pool::HRegisteredWait>), object: (crate::handle::Handle), callback: (crate::ptr::FnPtr<crate::pool::WaitOrTimerCallback>), context: (crate::nt::Param), ms: u32, flags: u32) -> (nt_types::NtStatus);
    fn RtlDeregisterWaitEx(wait: (crate::pool::HRegisteredWait), event: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlCreateTimerQueue(queue: (crate::ptr::GuestPtr<crate::pool::HTimerQueue>)) -> (nt_types::NtStatus);
    fn RtlCreateTimer(queue: (crate::pool::HTimerQueue), timer: (crate::ptr::GuestPtr<crate::pool::HQueueTimer>), callback: (crate::ptr::FnPtr<crate::pool::WaitOrTimerCallback>), parameter: (crate::nt::Param), due: u32, period: u32, flags: u32) -> (nt_types::NtStatus);
    fn RtlUpdateTimer(queue: (crate::pool::HTimerQueue), timer: (crate::pool::HQueueTimer), due: u32, period: u32) -> (nt_types::NtStatus);
    fn RtlDeleteTimer(queue: (crate::pool::HTimerQueue), timer: (crate::pool::HQueueTimer), event: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlDeleteTimerQueueEx(queue: (crate::pool::HTimerQueue), event: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlGetSystemTimePrecise() -> u64;
    fn RtlQueryPerformanceCounter(counter: (crate::ptr::GuestPtr<u64>)) -> u8;
    fn RtlQueryUnbiasedInterruptTime(time: (crate::ptr::GuestPtr<u64>)) -> u8;
    fn RtlQueryTimeZoneInformation(zone: (crate::ptr::GuestPtr<nt_types::abi::TimeZoneInformation>)) -> (nt_types::NtStatus);
    fn RtlQueryDynamicTimeZoneInformation(zone: (crate::ptr::GuestPtr<nt_types::abi::DynamicTimeZoneInformation>)) -> (nt_types::NtStatus);
    fn RtlSetTimeZoneInformation(zone: (crate::ptr::GuestPtr<nt_types::abi::TimeZoneInformation>)) -> (nt_types::NtStatus);
    fn RtlSetDynamicTimeZoneInformation(zone: (crate::ptr::GuestPtr<nt_types::abi::DynamicTimeZoneInformation>)) -> (nt_types::NtStatus);
    fn LdrLoadDll(path: (crate::module::DllPath), characteristics: (crate::ptr::GuestPtr<u32>), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), module: (crate::ptr::GuestPtr<crate::handle::HModule>)) -> (nt_types::NtStatus);
    fn LdrUnloadDll(module: (crate::handle::HModule)) -> (nt_types::NtStatus);
    fn RtlPcToFileHeader(address: (crate::ptr::GuestPtr<u8>), module: (crate::ptr::GuestPtr<crate::handle::HModule>)) -> (crate::handle::HModule);
    fn LdrGetProcedureAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<nt_types::abi::AnsiString>), ordinal: u32, address: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>)) -> (nt_types::NtStatus);
    fn LdrDisableThreadCalloutsForDll(module: (crate::handle::HModule)) -> (nt_types::NtStatus);
    fn LdrSetDefaultDllDirectories(flags: u32) -> (nt_types::NtStatus);
    fn LdrAddDllDirectory(name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), cookie: (crate::ptr::GuestPtr<crate::module::DllDirectory>)) -> (nt_types::NtStatus);
    fn LdrRemoveDllDirectory(cookie: (crate::module::DllDirectory)) -> (nt_types::NtStatus);
    fn LdrSetDllDirectory(name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> (nt_types::NtStatus);
    fn LdrGetDllDirectory(name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> (nt_types::NtStatus);
    fn LdrResolveDelayLoadedAPI(parent: (crate::handle::HModule), descriptor: (crate::ptr::GuestPtr<crate::module::DelayLoad>), dll_hook: (crate::ptr::FnPtr<crate::module::FailureDll>), system_hook: (crate::ptr::FnPtr<crate::module::FailureSystem>), thunk: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), flags: u32) -> (crate::ptr::GuestPtr<u8>);
    fn LdrResolveDelayLoadsFromDll(parent: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>), flags: u32) -> (nt_types::NtStatus);
    fn NtAllocateLocallyUniqueId(luid: (crate::ptr::GuestPtr<nt_types::abi::Luid>)) -> (nt_types::NtStatus);
    fn NtPrivilegeCheck(token: (crate::handle::Handle), set: (crate::ptr::GuestPtr<crate::security::PrivilegeSet>), held: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn NtDuplicateToken(token: (crate::handle::Handle), access: u32, attributes: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), effective_only: u8, kind: u32, new: (crate::ptr::GuestPtr<crate::handle::Handle>)) -> (nt_types::NtStatus);
    fn NtSetInformationToken(token: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32) -> (nt_types::NtStatus);
    fn NtAdjustGroupsToken(token: (crate::handle::Handle), reset: u8, new: (crate::ptr::GuestPtr<crate::tokens::TokenGroups>), length: u32, previous: (crate::ptr::GuestPtr<crate::tokens::TokenGroups>), needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtFilterToken(token: (crate::handle::Handle), flags: u32, disable: (crate::ptr::GuestPtr<crate::tokens::TokenGroups>), delete: (crate::ptr::GuestPtr<crate::nt::TokenPrivileges>), restrict: (crate::ptr::GuestPtr<crate::tokens::TokenGroups>), new: (crate::ptr::GuestPtr<crate::handle::Handle>)) -> (nt_types::NtStatus);
    fn NtImpersonateAnonymousToken(thread: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn NtAccessCheck(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), token: (crate::handle::Handle), desired: u32, mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>), privileges: (crate::ptr::GuestPtr<crate::security::PrivilegeSet>), length: (crate::ptr::GuestPtr<u32>), granted: (crate::ptr::GuestPtr<u32>), verdict: (crate::ptr::GuestPtr<nt_types::NtStatus>)) -> (nt_types::NtStatus);
    fn NtAccessCheckByType(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), principal: (crate::ptr::GuestPtr<crate::nt::Sid>), token: (crate::handle::Handle), desired: u32, types: (crate::ptr::GuestPtr<nt_types::token::ObjectTypeList>), count: u32, mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>), privileges: (crate::ptr::GuestPtr<crate::security::PrivilegeSet>), length: (crate::ptr::GuestPtr<u32>), granted: (crate::ptr::GuestPtr<u32>), verdict: (crate::ptr::GuestPtr<nt_types::NtStatus>)) -> (nt_types::NtStatus);
    fn NtAccessCheckByTypeResultList(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), principal: (crate::ptr::GuestPtr<crate::nt::Sid>), token: (crate::handle::Handle), desired: u32, types: (crate::ptr::GuestPtr<nt_types::token::ObjectTypeList>), count: u32, mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>), privileges: (crate::ptr::GuestPtr<crate::security::PrivilegeSet>), length: (crate::ptr::GuestPtr<u32>), granted: (crate::ptr::GuestPtr<u32>), verdicts: (crate::ptr::GuestPtr<nt_types::NtStatus>)) -> (nt_types::NtStatus);
    fn NtOpenThreadToken(thread: (crate::handle::Handle), access: u32, as_self: u8, token: (crate::ptr::GuestPtr<crate::handle::Handle>)) -> (nt_types::NtStatus);
    fn NtImpersonateThread(server: (crate::handle::Handle), client: (crate::handle::Handle), qos: (crate::ptr::GuestPtr<crate::tokens::QualityOfService>)) -> (nt_types::NtStatus);
    fn NtQuerySecurityObject(handle: (crate::handle::Handle), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtSetSecurityObject(handle: (crate::handle::Handle), info: u32, sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>)) -> (nt_types::NtStatus);
    fn RtlCheckTokenMembershipEx(token: (crate::handle::Handle), sid: (crate::ptr::GuestPtr<crate::nt::Sid>), flags: u32, member: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn RtlCheckSandboxedToken(token: (crate::handle::Handle), sandboxed: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn RtlAddResourceAttributeAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, mask: u32, sid: (crate::ptr::GuestPtr<crate::nt::Sid>), info: (crate::ptr::GuestPtr<crate::security::ClaimAttributes>), length: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlAddAccessAllowedAceEx(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, mask: u32, sid: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> (nt_types::NtStatus);
    fn RtlAddAccessDeniedAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, mask: u32, sid: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> (nt_types::NtStatus);
    fn RtlAddAccessDeniedAceEx(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, mask: u32, sid: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> (nt_types::NtStatus);
    fn RtlAddAuditAccessAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, mask: u32, sid: (crate::ptr::GuestPtr<crate::nt::Sid>), success: u8, failure: u8) -> (nt_types::NtStatus);
    fn RtlAddAuditAccessAceEx(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, mask: u32, sid: (crate::ptr::GuestPtr<crate::nt::Sid>), success: u8, failure: u8) -> (nt_types::NtStatus);
    fn RtlAddAccessAllowedObjectAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, mask: u32, ty: (crate::ptr::GuestPtr<nt_types::abi::Guid>), inherited: (crate::ptr::GuestPtr<nt_types::abi::Guid>), sid: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> (nt_types::NtStatus);
    fn RtlAddAccessDeniedObjectAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, mask: u32, ty: (crate::ptr::GuestPtr<nt_types::abi::Guid>), inherited: (crate::ptr::GuestPtr<nt_types::abi::Guid>), sid: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> (nt_types::NtStatus);
    fn RtlAddAuditAccessObjectAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, mask: u32, ty: (crate::ptr::GuestPtr<nt_types::abi::Guid>), inherited: (crate::ptr::GuestPtr<nt_types::abi::Guid>), sid: (crate::ptr::GuestPtr<crate::nt::Sid>), success: u8, failure: u8) -> (nt_types::NtStatus);
    fn RtlAddMandatoryAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, flags: u32, label: (crate::ptr::GuestPtr<crate::nt::Sid>), ty: u8, policy: u32) -> (nt_types::NtStatus);
    fn RtlAddAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), revision: u32, index: u32, list: (crate::ptr::GuestPtr<nt_types::abi::AceHeader>), length: u32) -> (nt_types::NtStatus);
    fn RtlDeleteAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), index: u32) -> (nt_types::NtStatus);
    fn RtlGetAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), index: u32, ace: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::AceHeader>>)) -> (nt_types::NtStatus);
    fn RtlFirstFreeAce(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), ace: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::AceHeader>>)) -> u8;
    fn RtlQueryInformationAcl(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32) -> (nt_types::NtStatus);
    fn RtlSetInformationAcl(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32) -> (nt_types::NtStatus);
    fn RtlValidAcl(acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>)) -> u8;
    fn RtlAreAllAccessesGranted(granted: u32, desired: u32) -> u8;
    fn RtlAreAnyAccessesGranted(granted: u32, desired: u32) -> u8;
    fn RtlEqualPrefixSid(a: (crate::ptr::GuestPtr<crate::nt::Sid>), b: (crate::ptr::GuestPtr<crate::nt::Sid>)) -> u8;
    fn RtlInitializeSid(sid: (crate::ptr::GuestPtr<crate::nt::Sid>), authority: (crate::ptr::GuestPtr<crate::security::Authority>), count: u8) -> (nt_types::NtStatus);
    fn RtlGetOwnerSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), owner: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::nt::Sid>>), defaulted: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn RtlGetGroupSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), group: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::nt::Sid>>), defaulted: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn RtlGetDaclSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), present: (crate::ptr::GuestPtr<u8>), acl: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::Acl>>), defaulted: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn RtlGetSaclSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), present: (crate::ptr::GuestPtr<u8>), acl: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::Acl>>), defaulted: (crate::ptr::GuestPtr<u8>)) -> (nt_types::NtStatus);
    fn RtlSetSaclSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), present: u8, acl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), defaulted: u8) -> (nt_types::NtStatus);
    fn RtlGetControlSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), control: (crate::ptr::GuestPtr<u16>), revision: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlSetControlSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), of_interest: u16, bits: u16) -> (nt_types::NtStatus);
    fn RtlGetSecurityDescriptorRMControl(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), byte: (crate::ptr::GuestPtr<u8>)) -> u8;
    fn RtlSetSecurityDescriptorRMControl(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), byte: (crate::ptr::GuestPtr<u8>)) -> ();
    fn RtlValidSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>)) -> u8;
    fn RtlLengthSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>)) -> u32;
    fn RtlAbsoluteToSelfRelativeSD(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), relative: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), length: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlSelfRelativeToAbsoluteSD(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), absolute: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), size: (crate::ptr::GuestPtr<u32>), dacl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), dacl_size: (crate::ptr::GuestPtr<u32>), sacl: (crate::ptr::GuestPtr<nt_types::abi::Acl>), sacl_size: (crate::ptr::GuestPtr<u32>), owner: (crate::ptr::GuestPtr<crate::nt::Sid>), owner_size: (crate::ptr::GuestPtr<u32>), group: (crate::ptr::GuestPtr<crate::nt::Sid>), group_size: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlSelfRelativeToAbsoluteSD2(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), size: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlValidRelativeSecurityDescriptor(sd: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), length: u32, required: u32) -> u8;
    fn RtlNewSecurityObject(parent: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), creator: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), new: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>>), container: u8, token: (crate::handle::Handle), mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>)) -> (nt_types::NtStatus);
    fn RtlNewSecurityObjectEx(parent: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), creator: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), new: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>>), ty: (crate::ptr::GuestPtr<nt_types::abi::Guid>), container: u8, flags: u32, token: (crate::handle::Handle), mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>)) -> (nt_types::NtStatus);
    fn RtlNewSecurityObjectWithMultipleInheritance(parent: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), creator: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), new: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>>), types: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::Guid>>), count: u32, container: u8, flags: u32, token: (crate::handle::Handle), mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>)) -> (nt_types::NtStatus);
    fn RtlConvertToAutoInheritSecurityObject(parent: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), current: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), new: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>>), ty: (crate::ptr::GuestPtr<nt_types::abi::Guid>), container: u8, mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>)) -> (nt_types::NtStatus);
    fn RtlDeleteSecurityObject(object: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>>)) -> (nt_types::NtStatus);
    fn RtlQuerySecurityObject(object: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), info: u32, out: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlSetSecurityObject(info: u32, change: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), object: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>>), mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>), token: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlSetSecurityObjectEx(info: u32, change: (crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>), object: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::SecurityDescriptor>>), flags: u32, mapping: (crate::ptr::GuestPtr<crate::security::GenericMapping>), token: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn RtlAddRefActivationContext(context: (crate::actctx::HActCtx)) -> ();
    fn RtlCreateActivationContext(flags: u32, data: (crate::ptr::GuestPtr<u8>), extra: u32, notify: (crate::ptr::GuestPtr<u8>), notify_context: (crate::ptr::GuestPtr<u8>), context: (crate::ptr::GuestPtr<crate::actctx::HActCtx>)) -> (nt_types::NtStatus);
    fn RtlZombifyActivationContext(context: (crate::actctx::HActCtx)) -> (nt_types::NtStatus);
    fn RtlQueryInformationActivationContext(flags: u32, context: (crate::actctx::HActCtx), part: (crate::ptr::GuestPtr<u32>), class: u32, buffer: (crate::ptr::GuestPtr<u8>), size: usize, needed: (crate::ptr::GuestPtr<usize>)) -> (nt_types::NtStatus);
    fn RtlQueryActivationContextApplicationSettings(flags: u32, context: (crate::actctx::HActCtx), namespace: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), buffer: (crate::ptr::GuestPtr<u16>), size: usize, needed: (crate::ptr::GuestPtr<usize>)) -> (nt_types::NtStatus);
    fn RtlFindActivationContextSectionString(flags: u32, extension: (crate::ptr::GuestPtr<nt_types::abi::Guid>), section: u32, name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), data: (crate::ptr::GuestPtr<nt_types::abi::ActCtxSectionKeyedData>)) -> (nt_types::NtStatus);
    fn RtlFindActivationContextSectionGuid(flags: u32, extension: (crate::ptr::GuestPtr<nt_types::abi::Guid>), section: u32, guid: (crate::ptr::GuestPtr<nt_types::abi::Guid>), data: (crate::ptr::GuestPtr<nt_types::abi::ActCtxSectionKeyedData>)) -> (nt_types::NtStatus);
    fn LdrFindResource_U(module: (crate::handle::HModule), what: (crate::ptr::GuestPtr<nt_types::abi::LdrResourceInfo>), levels: u32, entry: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::resource::DataEntry>>)) -> (nt_types::NtStatus);
    fn LdrAccessResource(module: (crate::handle::HModule), entry: (crate::ptr::GuestPtr<crate::resource::DataEntry>), data: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn LdrEnumResources(module: (crate::handle::HModule), what: (crate::ptr::GuestPtr<nt_types::abi::LdrResourceInfo>), level: u32, count: (crate::ptr::GuestPtr<u32>), entries: (crate::ptr::GuestPtr<nt_types::abi::LdrEnumResourceEntry>)) -> (nt_types::NtStatus);
    fn RtlGetFileMUIPath(flags: u32, path: (crate::ptr::GuestPtr<u16>), language: (crate::ptr::GuestPtr<u16>), language_size: (crate::ptr::GuestPtr<u32>), out: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>), enumerator: (crate::ptr::GuestPtr<u64>)) -> (nt_types::NtStatus);
    fn RtlGetThreadPreferredUILanguages(flags: u32, count: (crate::ptr::GuestPtr<u32>), list: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlGetProcessPreferredUILanguages(flags: u32, count: (crate::ptr::GuestPtr<u32>), list: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlGetSystemPreferredUILanguages(flags: u32, locale: (crate::ptr::GuestPtr<u16>), count: (crate::ptr::GuestPtr<u32>), list: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlGetUserPreferredUILanguages(flags: u32, locale: (crate::ptr::GuestPtr<u16>), count: (crate::ptr::GuestPtr<u32>), list: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlGetUILanguageInfo(flags: u32, languages: (crate::ptr::GuestPtr<u16>), fallback: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>), attributes: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlSetThreadPreferredUILanguages(flags: u32, list: (crate::ptr::GuestPtr<u16>), count: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn RtlSetThreadPreferredUILanguages2(flags: u32, list: (crate::ptr::GuestPtr<u16>), count: (crate::ptr::GuestPtr<u32>), snapshot: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<crate::uilang::SavedLanguages>>)) -> (nt_types::NtStatus);
    fn RtlRestoreThreadPreferredUILanguages(snapshot: (crate::ptr::GuestPtr<crate::uilang::SavedLanguages>)) -> u8;
    fn RtlSetProcessPreferredUILanguages(flags: u32, list: (crate::ptr::GuestPtr<u16>), count: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtQueryDefaultUILanguage(language: (crate::ptr::GuestPtr<u16>)) -> (nt_types::NtStatus);
    fn NtQueryInstallUILanguage(language: (crate::ptr::GuestPtr<u16>)) -> (nt_types::NtStatus);
    fn RtlGetProductInfo(major: u32, minor: u32, sp_major: u32, sp_minor: u32, product: (crate::ptr::GuestPtr<u32>)) -> u8;
    fn RtlIsProcessorFeaturePresent(feature: u32) -> u8;
    fn NtCreateKey(key: (crate::ptr::GuestPtr<crate::handle::HKey>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), title: u32, class: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), options: u32, disposition: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtOpenKeyEx(key: (crate::ptr::GuestPtr<crate::handle::HKey>), access: u32, name: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), options: u32) -> (nt_types::NtStatus);
    fn NtQueryKey(key: (crate::handle::HKey), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtEnumerateKey(key: (crate::handle::HKey), index: u32, class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtQueryValueKey(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtEnumerateValueKey(key: (crate::handle::HKey), index: u32, class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtSetValueKey(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), title: u32, kind: u32, data: (crate::ptr::GuestPtr<u8>), size: u32) -> (nt_types::NtStatus);
    fn NtDeleteKey(key: (crate::handle::HKey)) -> (nt_types::NtStatus);
    fn NtDeleteValueKey(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> (nt_types::NtStatus);
    fn NtFlushKey(key: (crate::handle::HKey)) -> (nt_types::NtStatus);
    fn NtSetInformationKey(key: (crate::handle::HKey), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32) -> (nt_types::NtStatus);
    fn NtQueryMultipleValueKey(key: (crate::handle::HKey), entries: (crate::ptr::GuestPtr<nt_types::abi::KeyValueEntry>), count: u32, buffer: (crate::ptr::GuestPtr<u8>), length: (crate::ptr::GuestPtr<u32>), needed: (crate::ptr::GuestPtr<u32>)) -> (nt_types::NtStatus);
    fn NtNotifyChangeKey(key: (crate::handle::HKey), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>), context: (crate::nt::IoContext), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), filter: u32, tree: u8, buffer: (crate::ptr::GuestPtr<u8>), size: u32, asynchronous: u8) -> (nt_types::NtStatus);
    fn NtLoadKey(target: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), file: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>)) -> (nt_types::NtStatus);
    fn NtUnloadKey(target: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>)) -> (nt_types::NtStatus);
    fn NtLoadKeyEx(target: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), file: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), flags: u32, trust: (crate::handle::HKey), event: (crate::handle::Handle), access: u32, root: (crate::ptr::GuestPtr<crate::handle::HKey>), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>)) -> (nt_types::NtStatus);
    fn NtSaveKeyEx(key: (crate::handle::HKey), file: (crate::handle::FileHandle), format: u32) -> (nt_types::NtStatus);
    fn NtRestoreKey(key: (crate::handle::HKey), file: (crate::handle::FileHandle), flags: u32) -> (nt_types::NtStatus);
    fn RtlFormatMessage(
        format: (crate::ptr::GuestPtr<u16>), width: u32, ignore_inserts: u8, ansi: u8, array: u8,
        arguments: (crate::ptr::GuestPtr<crate::nt::Param>), buffer: (crate::ptr::GuestPtr<u16>), size: u32,
        written: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn RtlFindMessage(
        module: (crate::handle::HModule), table: u32, language: u32, id: u32,
        entry: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>),
    ) -> (nt_types::NtStatus);
    fn RtlNormalizeString(
        form: (crate::nls::NormForm), from: (crate::ptr::GuestPtr<u16>), len: i32, to: (crate::ptr::GuestPtr<u16>),
        to_len: (crate::ptr::GuestPtr<i32>),
    ) -> (nt_types::NtStatus);
    fn RtlIsNormalizedString(
        form: (crate::nls::NormForm), text: (crate::ptr::GuestPtr<u16>), len: i32, yes: (crate::ptr::GuestPtr<u8>),
    ) -> (nt_types::NtStatus);
    fn RtlIdnToAscii(
        flags: u32, from: (crate::ptr::GuestPtr<u16>), len: i32, to: (crate::ptr::GuestPtr<u16>),
        to_len: (crate::ptr::GuestPtr<i32>),
    ) -> (nt_types::NtStatus);
    fn RtlIdnToNameprepUnicode(
        flags: u32, from: (crate::ptr::GuestPtr<u16>), len: i32, to: (crate::ptr::GuestPtr<u16>),
        to_len: (crate::ptr::GuestPtr<i32>),
    ) -> (nt_types::NtStatus);
    fn RtlIdnToUnicode(
        flags: u32, from: (crate::ptr::GuestPtr<u16>), len: i32, to: (crate::ptr::GuestPtr<u16>),
        to_len: (crate::ptr::GuestPtr<i32>),
    ) -> (nt_types::NtStatus);
}

// x86 has no RtlUnwindEx (D1131).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_typed_x64;
    fn RtlUnwindEx(
        frame: (crate::ptr::GuestPtr<u8>), target: (crate::ptr::GuestPtr<u8>),
        record: (crate::ptr::GuestPtr<nt_types::abi::ExceptionRecord>), value: (crate::ptr::GuestPtr<u8>),
        context: (crate::ptr::GuestPtr<u8>), history: (crate::ptr::GuestPtr<u8>),
    ) -> ();
}
