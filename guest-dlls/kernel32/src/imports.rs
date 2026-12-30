//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`. Each gets a
//! safe wrapper of the same name, whose types are its parameters' meanings. On a
//! host `cargo check` there is nothing to link, so the wrappers are compiled to a
//! fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide; // raw-address: guest-common's process_heap! passes numbers
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u8; // raw-address: guest-common's process_heap! passes numbers
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
    fn RtlAcquireSRWLockShared(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
    fn RtlReleaseSRWLockShared(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
    fn NtFsControlFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: Ptr, // raw-address: kernel32 has no routine and passes 0
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), code: u32, input: (crate::ptr::GuestPtr<u8>),
        input_length: u32, output: (crate::ptr::GuestPtr<u8>), output_length: u32,
    ) -> (nt_types::NtStatus);
    fn NtReadFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: Ptr, // raw-address: kernel32 has no routine and passes 0
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), buffer: (crate::ptr::GuestPtr<u8>), length: u32,
        offset: (crate::ptr::GuestPtr<u64>), key: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtWriteFile(
        file: (crate::handle::FileHandle), event: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::nt::IoApc>),
        context: Ptr, // raw-address: kernel32 has no routine and passes 0
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), buffer: (crate::ptr::GuestPtr<u8>), length: u32,
        offset: (crate::ptr::GuestPtr<u64>), key: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn RtlNtStatusToDosError(status: (nt_types::NtStatus)) -> (crate::win32::Win32);
    fn RtlUpcaseUnicodeChar(c: u16) -> u16;
    fn LdrLockLoaderLock(
        flags: u32, disposition: (crate::ptr::GuestPtr<u32>), cookie: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> (nt_types::NtStatus);
    fn LdrUnlockLoaderLock(flags: u32, cookie: Ptr) -> (nt_types::NtStatus); // raw-address: ntdll's cookie for the lock, a number
    fn NtClose(handle: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn NtQuerySystemInformation(
        class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32, ret: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtCreateJobObject(
        job: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32,
        attributes: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
    ) -> (nt_types::NtStatus);
    fn NtOpenJobObject(
        job: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32,
        attributes: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
    ) -> (nt_types::NtStatus);
    fn NtAssignProcessToJobObject(
        job: (crate::handle::Handle), process: (crate::handle::Handle),
    ) -> (nt_types::NtStatus);
    fn NtSetInformationJobObject(
        job: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
    ) -> (nt_types::NtStatus);
    fn NtQueryInformationJobObject(
        job: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtTerminateJobObject(job: (crate::handle::Handle), code: u32) -> (nt_types::NtStatus);
    fn NtQueryInformationProcess(
        process: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn DbgUiGetThreadDebugObject() -> (crate::handle::Handle);
    fn DbgUiIssueRemoteBreakin(process: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn NtSetInformationDebugObject(
        debug: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtCreateMailslotFile(
        file: (crate::ptr::GuestPtr<crate::handle::FileHandle>), access: u32,
        oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), options: u32, quota: u32, max_message: u32,
        timeout: (crate::ptr::GuestPtr<i64>),
    ) -> (nt_types::NtStatus);
    fn NtQueryInformationFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32,
    ) -> (nt_types::NtStatus);
    fn NtSetInformationFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32,
    ) -> (nt_types::NtStatus);
    fn RtlDosPathNameToNtPathName_U_WithStatus(
        name: (crate::ptr::GuestPtr<u16>), nt: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        file_part: (crate::ptr::GuestPtr<u16>), relative: (crate::ptr::GuestPtr<u8>),
    ) -> (nt_types::NtStatus);
    fn RtlFreeUnicodeString(s: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> ();
    fn RtlRegisterSecureMemoryCacheCallback(
        callback: (crate::ptr::FnPtr<crate::program::SecureMemoryCache>),
    ) -> (nt_types::NtStatus);
    fn RtlDeregisterSecureMemoryCacheCallback(callback: (crate::ptr::FnPtr<crate::program::SecureMemoryCache>)) -> u8;
    fn NtOpenFile(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32,
        oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), share: u32, options: u32,
    ) -> (nt_types::NtStatus);
    fn NtOpenProcessToken(
        process: (crate::handle::Handle), access: u32, token: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> (nt_types::NtStatus);
    fn NtQueryInformationToken(
        token: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtSetVolumeInformationFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        info: (crate::ptr::GuestPtr<u8>), length: u32, class: u32,
    ) -> (nt_types::NtStatus);
    fn NtWaitForSingleObject(
        handle: (crate::handle::Handle), alertable: u8, timeout: (crate::ptr::GuestPtr<i64>),
    ) -> (nt_types::NtStatus);
    fn NtDelayExecution(alertable: u8, interval: (crate::ptr::GuestPtr<i64>)) -> (nt_types::NtStatus);
    fn NtQueryObject(
        handle: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtQueryEaFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        buffer: (crate::ptr::GuestPtr<u8>), length: u32, single: u8, names: (crate::ptr::GuestPtr<u8>),
        names_length: u32, index: (crate::ptr::GuestPtr<u32>), restart: u8,
    ) -> (nt_types::NtStatus);
    fn NtSetEaFile(
        file: (crate::handle::FileHandle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        buffer: (crate::ptr::GuestPtr<u8>), length: u32,
    ) -> (nt_types::NtStatus);
    fn NtQuerySecurityObject(
        handle: (crate::handle::Handle), info: u32, sd: (crate::ptr::GuestPtr<u8>), length: u32,
        needed: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
    fn NtSetSecurityObject(
        handle: (crate::handle::Handle), info: u32, sd: (crate::ptr::GuestPtr<u8>),
    ) -> (nt_types::NtStatus);
    fn RtlValidAcl(acl: (crate::ptr::GuestPtr<u8>)) -> u8;
    fn RtlInitUnicodeString(
        s: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), text: (crate::ptr::GuestPtr<u16>),
    ) -> ();
    fn RtlExitUserThread(status: (nt_types::NtStatus)) -> ();
    fn minwine_thread_init_thunk(thunk: (crate::ptr::GuestPtr<core::ffi::c_void>)) -> ();
    fn RtlIsNameLegalDOS8Dot3(
        name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        oem: (crate::ptr::GuestPtr<nt_types::abi::AnsiString>), spaces: (crate::ptr::GuestPtr<u8>),
    ) -> u8;
    fn minwine_dos_devices(
        op: u32, name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        target: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), list: (crate::ptr::GuestPtr<u8>), length: u32,
        needed: (crate::ptr::GuestPtr<u32>),
    ) -> (nt_types::NtStatus);
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetLastError() -> (crate::win32::Win32);
    fn SetLastError(e: (crate::win32::Win32)) -> ();
    fn CreateWaitableTimerExW(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), name: (crate::ptr::GuestPtr<u16>), flags: u32,
        access: u32,
    ) -> (crate::handle::Handle);
    fn OpenWaitableTimerW(access: u32, inherit: u32, name: (crate::ptr::GuestPtr<u16>)) -> (crate::handle::Handle);
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), len: i32, dst: (crate::ptr::GuestPtr<u16>), dstlen: i32,
    ) -> i32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), len: i32, dst: (crate::ptr::GuestPtr<u8>), dstlen: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn GetStringTypeW(
        kind: u32, src: (crate::ptr::GuestPtr<u16>), count: i32, out: (crate::ptr::GuestPtr<u16>),
    ) -> u32;
    fn GetACP() -> u32;
    fn GetWindowsDirectoryW(to: (crate::ptr::GuestPtr<u16>), n: u32) -> u32;
    fn EnumUILanguagesW(
        each: (crate::ptr::FnPtr<crate::uilang::Languages<u16, crate::uilang::OfLanguages>>), flags: u32,
        param: (crate::uilang::OfLanguages),
    ) -> u32;
    fn EnumLanguageGroupLocalesW(
        each: (crate::ptr::FnPtr<crate::uilang::Locales<u16, crate::uilang::OfLocales>>), group: u32, flags: u32,
        param: (crate::uilang::OfLocales),
    ) -> u32;
    fn FindResourceExW(
        module: (crate::handle::HModule), kind: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>),
        lang: u16,
    ) -> (crate::uilang::Resource);
    fn LoadResource(
        module: (crate::handle::HModule), resource: (crate::uilang::Resource),
    ) -> (crate::ptr::GuestPtr<u16>);
    fn SizeofResource(module: (crate::handle::HModule), resource: (crate::uilang::Resource)) -> u32;
    fn DefineDosDeviceW(flags: u32, name: (crate::ptr::GuestPtr<u16>), target: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn DeleteVolumeMountPointW(mount: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn FindFirstVolumeW(out: (crate::ptr::GuestPtr<u16>), size: u32) -> (crate::volumes::VolumeSearch);
    fn FindNextVolumeW(search: (crate::volumes::VolumeSearch), out: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetCurrentDirectoryW(size: u32, out: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetVolumeNameForVolumeMountPointW(
        mount: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<u16>), size: u32,
    ) -> u32;
    fn GetVolumePathNameW(name: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetVolumePathNamesForVolumeNameW(
        name: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<u16>), size: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), disposition: u32, flags: u32,
        template: (crate::handle::Handle),
    ) -> (crate::handle::FileHandle);
    fn CreateFileA(
        name: (crate::ptr::GuestPtr<u8>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), disposition: u32, flags: u32,
        template: (crate::handle::Handle),
    ) -> (crate::handle::FileHandle);
    fn ReadFile(
        file: (crate::handle::FileHandle), to: (crate::ptr::GuestPtr<u8>), n: u32, done: (crate::ptr::GuestPtr<u32>),
        overlapped: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn WriteFile(
        file: (crate::handle::FileHandle), from: (crate::ptr::GuestPtr<u8>), n: u32,
        done: (crate::ptr::GuestPtr<u32>), overlapped: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn SetFilePointerEx(
        file: (crate::handle::FileHandle), distance: i64, new: (crate::ptr::GuestPtr<u64>), method: u32,
    ) -> u32;
    fn SetEndOfFile(file: (crate::handle::FileHandle)) -> u32;
    fn GetFileSizeEx(file: (crate::handle::FileHandle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn FlushFileBuffers(file: (crate::handle::FileHandle)) -> u32;
    fn LockFileEx(
        file: (crate::handle::FileHandle), flags: u32, reserved: u32, low: u32, high: u32,
        overlapped: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn CloseHandle(handle: (crate::handle::Handle)) -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetFullPathNameW(
        name: (crate::ptr::GuestPtr<u16>), n: u32, to: (crate::ptr::GuestPtr<u16>),
        part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn GetFullPathNameA(
        name: (crate::ptr::GuestPtr<u8>), n: u32, to: (crate::ptr::GuestPtr<u8>),
        part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>),
    ) -> u32;
    fn GetTempFileNameW(
        path: (crate::ptr::GuestPtr<u16>), prefix: (crate::ptr::GuestPtr<u16>), unique: u32,
        out: (crate::ptr::GuestPtr<u16>),
    ) -> u32;
    fn MoveFileExW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn DeleteFileW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn DeleteFileA(name: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn ReplaceFileW(
        replaced: (crate::ptr::GuestPtr<u16>), replacement: (crate::ptr::GuestPtr<u16>),
        backup: (crate::ptr::GuestPtr<u16>), flags: u32, exclude: (crate::ptr::GuestPtr<u8>),
        reserved: (crate::ptr::GuestPtr<u8>),
    ) -> u32;
    fn SearchPathA(
        path: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<u8>), extension: (crate::ptr::GuestPtr<u8>),
        n: u32, to: (crate::ptr::GuestPtr<u8>), part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>),
    ) -> u32;
    fn GetDriveTypeA(root: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn GetFileTime(
        file: (crate::handle::FileHandle), created: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
        accessed: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
        written: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn FileTimeToLocalFileTime(
        from: (crate::ptr::GuestPtr<nt_types::abi::FileTime>), to: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn FileTimeToDosDateTime(
        time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>), date: (crate::ptr::GuestPtr<u16>),
        dos_time: (crate::ptr::GuestPtr<u16>),
    ) -> u32;
    fn GetFileType(file: (crate::handle::FileHandle)) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> (crate::handle::Handle);
    fn ReadProcessMemory(
        process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<u8>), buffer: (crate::ptr::GuestPtr<u8>),
        size: (usize), read: (crate::ptr::GuestPtr<usize>),
    ) -> u32;
    fn GetActiveProcessorCount(group: u32) -> u32;
    fn GetProcessAffinityMask(
        process: (crate::handle::Handle), of_process: (crate::ptr::GuestPtr<usize>),
        of_system: (crate::ptr::GuestPtr<usize>),
    ) -> u32;
    fn GetLogicalProcessorInformationEx(
        relationship: u32, to: (crate::ptr::GuestPtr<u8>), length: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn GetNumaProcessorNodeEx(processor: (crate::ptr::GuestPtr<u32>), node: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetNumaHighestNodeNumber(highest: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn GetNumaProximityNodeEx(proximity: u32, node: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetProcessMitigationPolicy(
        process: (crate::handle::Handle), policy: u32, to: (crate::ptr::GuestPtr<u8>), length: (usize),
    ) -> u32;
    fn GlobalMemoryStatusEx(status: (crate::ptr::GuestPtr<nt_types::abi::MemoryStatusEx>)) -> u32;
    fn CreateFileMappingW(
        file: (crate::handle::FileHandle), sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        protect: u32, high: u32, low: u32, name: (crate::ptr::GuestPtr<u16>),
    ) -> (crate::handle::Handle);
    fn CreateFileMappingNumaW(
        file: (crate::handle::FileHandle), sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        protect: u32, high: u32, low: u32, name: (crate::ptr::GuestPtr<u16>), node: u32,
    ) -> (crate::handle::Handle);
    fn MapViewOfFile(
        section: (crate::handle::Handle), access: u32, high: u32, low: u32, size: (usize),
    ) -> (crate::ptr::GuestPtr<u8>);
    fn UnmapViewOfFile(view: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn CreateTimerQueueTimer(
        out: (crate::ptr::GuestPtr<crate::legacy::HTimer>), queue: (crate::legacy::HTimerQueue),
        callback: (crate::ptr::FnPtr<crate::legacy::TimerCallback>),
        parameter: Ptr, // raw-address: the program's own value, which its callback gets back
        due: u32, period: u32, flags: u32,
    ) -> u32;
    fn DeleteTimerQueueTimer(
        queue: (crate::legacy::HTimerQueue), timer: (crate::legacy::HTimer), event: (crate::handle::Handle),
    ) -> u32;
    fn GetNamedPipeHandleStateW(
        pipe: (crate::handle::FileHandle), state: (crate::ptr::GuestPtr<u32>), instances: (crate::ptr::GuestPtr<u32>),
        max_count: (crate::ptr::GuestPtr<u32>), collect_timeout: (crate::ptr::GuestPtr<u32>),
        user: (crate::ptr::GuestPtr<u16>), user_size: u32,
    ) -> u32;
    fn GetNamedPipeClientComputerNameW(
        pipe: (crate::handle::FileHandle), out: (crate::ptr::GuestPtr<u16>), length: u32,
    ) -> u32;
    fn SetEnvironmentStringsW(new: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn LoadLibraryExW(
        name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32,
    ) -> (crate::handle::HModule);
    fn GetProcAddress(
        module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>),
    ) -> (crate::ptr::GuestPtr<u8>);
    fn GetProcessHeap() -> (crate::toolhelp::HeapId);
    fn GetProcessHeaps(n: u32, heaps: (crate::ptr::GuestPtr<crate::toolhelp::HeapId>)) -> u32;
    fn HeapWalk(
        heap: (crate::toolhelp::HeapId), entry: (crate::ptr::GuestPtr<nt_types::abi::ProcessHeapEntry>),
    ) -> u32;
    fn CreateProcessA(
        app: (crate::ptr::GuestPtr<u8>), command: (crate::ptr::GuestPtr<u8>),
        process: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        thread: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), inherit: u32, flags: u32,
        environment: (crate::ptr::GuestPtr<u8>), directory: (crate::ptr::GuestPtr<u8>),
        startup: (crate::ptr::GuestPtr<nt_types::abi::StartupInfoW>),
        out: (crate::ptr::GuestPtr<nt_types::abi::ProcessInformation>),
    ) -> u32;
    fn GetLocaleInfoW(lcid: u32, kind: u32, to: (crate::ptr::GuestPtr<u16>), cch: i32) -> i32;
    fn LocaleNameToLCID(name: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn LCIDToLocaleName(lcid: u32, name: (crate::ptr::GuestPtr<u16>), cch: i32, flags: u32) -> i32;
    fn EnumCalendarInfoExEx(
        each: (crate::ptr::FnPtr<crate::nls_a::CalendarInfoEx>), name: (crate::ptr::GuestPtr<u16>), calendar: u32,
        reserved: (crate::ptr::GuestPtr<u16>), kind: u32, param: (crate::ptr::GuestPtr<crate::nls_a::Caller>),
    ) -> u32;
    fn EnumDateFormatsExEx(
        each: (crate::ptr::FnPtr<crate::nls_a::DateFormatEx>), name: (crate::ptr::GuestPtr<u16>), flags: u32,
        param: (crate::ptr::GuestPtr<crate::nls_a::Caller>),
    ) -> u32;
    fn EnumTimeFormatsEx(
        each: (crate::ptr::FnPtr<crate::nls_a::TimeFormatEx>), name: (crate::ptr::GuestPtr<u16>), flags: u32,
        param: (crate::ptr::GuestPtr<crate::nls_a::Caller>),
    ) -> u32;
    fn GetCalendarInfoW(
        lcid: u32, calendar: u32, kind: u32, to: (crate::ptr::GuestPtr<u16>), cch: i32,
        value: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn SetCalendarInfoW(lcid: u32, calendar: u32, kind: u32, data: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn SetLocaleInfoW(lcid: u32, kind: u32, data: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetGeoInfoW(location: i32, kind: u32, to: (crate::ptr::GuestPtr<u16>), cch: i32, language: u16) -> i32;
    fn GetNumberFormatW(
        lcid: u32, flags: u32, value: (crate::ptr::GuestPtr<u16>),
        format: (crate::ptr::GuestPtr<nt_types::abi::NumberFmtW>), to: (crate::ptr::GuestPtr<u16>), cch: i32,
    ) -> i32;
    fn GetCurrencyFormatW(
        lcid: u32, flags: u32, value: (crate::ptr::GuestPtr<u16>),
        format: (crate::ptr::GuestPtr<nt_types::abi::CurrencyFmtW>), to: (crate::ptr::GuestPtr<u16>), cch: i32,
    ) -> i32;
    fn GetDurationFormatEx(
        name: (crate::ptr::GuestPtr<u16>), flags: u32, time: (crate::ptr::GuestPtr<nt_types::abi::SystemTime>),
        total: u64, format: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), cch: i32,
    ) -> i32;
    fn RegCreateKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), reserved: u32,
        class: (crate::ptr::GuestPtr<u16>), options: u32, access: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        out: (crate::ptr::GuestPtr<crate::handle::HKey>), disposition: (crate::ptr::GuestPtr<u32>),
    ) -> (crate::win32::Win32);
    fn RegQueryValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: (crate::ptr::GuestPtr<u32>),
        kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> (crate::win32::Win32);
    fn RegSetValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32, kind: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> (crate::win32::Win32);
    fn RegCloseKey(key: (crate::handle::HKey)) -> (crate::win32::Win32);
    fn GetComputerNameExW(format: u32, to: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn SetComputerNameExW(format: u32, name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn DnsHostnameToComputerNameExW(
        host: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn minwine_application_recovery(
        callback: (crate::ptr::FnPtr<crate::program::Recovery>),
        parameter: Ptr, // raw-address: the program's own value, which its callback gets back
        ping: u32, flags: u32,
    ) -> ();
}

// kernel32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
