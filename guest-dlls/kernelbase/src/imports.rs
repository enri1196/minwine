//! Functions imported from our ntdll.dll, through the import library that
//! guest-build generates from `ntdll/exports.def` (a function missing there
//! is a link error).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers), ntdll validates nothing and the
//! broker validates everything (plan §8). On a host `cargo check` there is
//! no ntdll to link, so the wrappers are compiled to a fail-fast there.

macro_rules! ntdll {
    ($( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty; )*) => {
        #[cfg(windows)]
        mod raw {
            #[link(name = "minwine_ntdll", kind = "dylib")]
            unsafe extern "system" {
                $( pub fn $name($($arg: $ty),*) -> $ret; )*
            }
        }
        $(
            #[allow(clippy::too_many_arguments)]
            pub fn $name($($arg: $ty),*) -> $ret {
                #[cfg(windows)]
                {
                    // SAFETY: an ntdll export with this exact signature
                    // (see the ntdll source); every argument is a plain
                    // integer or a guest pointer passed through.
                    unsafe { raw::$name($($arg),*) }
                }
                #[cfg(not(windows))]
                {
                    let _ = ($($arg,)*);
                    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
                }
            }
        )*
    };
}

ntdll! {
    fn NtTerminateProcess(process: u64, status: u32) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtCreateFile(handle: u64, access: u32, oa: u64, iosb: u64, alloc: u64, attrs: u32, share: u32, disposition: u32, options: u32, ea: u64, ea_len: u32) -> u32;
    fn NtOpenFile(handle: u64, access: u32, oa: u64, iosb: u64, share: u32, options: u32) -> u32;
    fn NtReadFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, buffer: u64, length: u32, offset: u64, key: u64) -> u32;
    fn NtWriteFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, buffer: u64, length: u32, offset: u64, key: u64) -> u32;
    fn NtQueryInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtSetInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtQuerySystemInformation(class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtAllocateVirtualMemory(process: u64, base: u64, zero_bits: u64, size: u64, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: u64, base: u64, size: u64, kind: u32) -> u32;
    fn NtProtectVirtualMemory(process: u64, base: u64, size: u64, new: u32, old: u64) -> u32;
    fn NtQueryVirtualMemory(process: u64, address: u64, class: u32, info: u64, length: u64, ret: u64) -> u32;
    fn NtQueryFullAttributesFile(oa: u64, info: u64) -> u32;
    fn NtQueryDirectoryFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, info: u64, length: u32, class: u32, single: u8, name: u64, restart: u8) -> u32;
    fn NtFlushBuffersFile(file: u64, iosb: u64) -> u32;
    fn NtQueryVolumeInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtDuplicateObject(sp: u64, source: u64, tp: u64, target: u64, access: u32, attributes: u32, options: u32) -> u32;
    fn NtQueryObject(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtSetInformationObject(handle: u64, class: u32, info: u64, length: u32) -> u32;
    fn NtLockFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, offset: u64, length: u64, key: u32, fail: u8, exclusive: u8) -> u32;
    fn NtUnlockFile(file: u64, iosb: u64, offset: u64, length: u64, key: u32) -> u32;
    fn NtQueryPerformanceCounter(counter: u64, frequency: u64) -> u32;
    fn NtFlushInstructionCache(process: u64, base: u64, length: u64) -> u32;
    fn NtGetTickCount() -> u32;
    fn LdrLoadDll(path: u64, chars: u64, name: u64, handle: u64) -> u32;
    fn LdrUnloadDll(handle: u64) -> u32;
    fn LdrGetDllHandle(path: u64, chars: u64, name: u64, handle: u64) -> u32;
    fn LdrGetProcedureAddress(module: u64, name: u64, ordinal: u32, address: u64) -> u32;
    fn LdrAddRefDll(flags: u32, handle: u64) -> u32;
    fn LdrDisableThreadCalloutsForDll(handle: u64) -> u32;
    fn LdrFindEntryForAddress(address: u64, entry: u64) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlReAllocateHeap(heap: u64, flags: u32, ptr: u64, size: u64) -> u64;
    fn RtlSizeHeap(heap: u64, flags: u32, ptr: u64) -> u64;
    fn RtlCreateHeap(flags: u32, base: u64, reserve: u64, commit: u64, lock: u64, params: u64) -> u64;
    fn RtlDestroyHeap(heap: u64) -> u64;
    fn RtlValidateHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlLockHeap(heap: u64) -> u8;
    fn RtlUnlockHeap(heap: u64) -> u8;
    fn RtlGetProcessHeaps(count: u32, heaps: u64) -> u32;
    fn RtlQueryHeapInformation(heap: u64, class: u32, info: u64, length: u64, ret: u64) -> u32;
    fn RtlSetHeapInformation(heap: u64, class: u32, info: u64, length: u64) -> u32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(name: u64, nt: u64, file_part: u64, rel: u64) -> u32;
    fn RtlGetFullPathName_U(name: u64, size: u32, buffer: u64, file_part: u64) -> u32;
    fn RtlGetCurrentDirectory_U(size: u32, buffer: u64) -> u32;
    fn RtlSetCurrentDirectory_U(name: u64) -> u32;
    fn RtlDetermineDosPathNameType_U(path: u64) -> u32;
    fn RtlQueryEnvironmentVariable_U(env: u64, name: u64, value: u64) -> u32;
    fn RtlSetEnvironmentVariable(env: u64, name: u64, value: u64) -> u32;
    fn RtlExpandEnvironmentStrings_U(env: u64, source: u64, dest: u64, ret: u64) -> u32;
    fn RtlExitUserProcess(status: u32) -> ();
    fn RtlFreeUnicodeString(s: u64) -> ();
    fn RtlAcquirePebLock() -> ();
    fn RtlReleasePebLock() -> ();
    fn RtlIsProcessorFeaturePresent(feature: u32) -> u8;
    fn RtlGetThreadErrorMode() -> u32;
    fn RtlSetThreadErrorMode(mode: u32, old: u64) -> u32;
    fn RtlGetSystemTimePrecise() -> u64;
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
}
