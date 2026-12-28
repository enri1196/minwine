//! Functions imported from our ntdll.dll, through the import library that
//! guest-build generates from `ntdll/exports.def` (a function missing there
//! is a link error).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers), ntdll validates nothing and the
//! broker validates everything (plan §8). On a host `cargo check` there is
//! no ntdll to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! {
    "minwine_ntdll", raw;
    fn LdrAccessResource(base: Ptr, entry: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RtlActivateActivationContext(flags: u32, h: Ptr, cookie: Ptr) -> u32;
    fn RtlActivateActivationContextEx(flags: u32, teb: Ptr, h: Ptr, cookie: Ptr) -> u32;
    fn RtlAddRefActivationContext(h: Ptr) -> ();
    fn RtlCreateActivationContext(flags: u32, data: Ptr, extra: u32, notify: Ptr, context: Ptr, out: Ptr) -> u32;
    fn RtlDeactivateActivationContext(flags: u32, cookie: Ptr) -> ();
    fn RtlFindActivationContextSectionGuid(flags: u32, ext: Ptr, section: u32, guid: Ptr, data: Ptr) -> u32;
    fn RtlFindActivationContextSectionString(flags: u32, ext: Ptr, section: u32, name: Ptr, data: Ptr) -> u32;
    fn RtlGetActiveActivationContext(out: Ptr) -> u32;
    fn RtlQueryActivationContextApplicationSettings(flags: u32, h: Ptr, ns: Ptr, name: Ptr, buf: Ptr, size: Ptr, written: Ptr) -> u32;
    fn RtlQueryInformationActivationContext(flags: u32, h: Ptr, sub: Ptr, class: u32, buf: Ptr, len: Ptr, ret: Ptr) -> u32;
    fn RtlReleaseActivationContext(h: Ptr) -> ();
    fn RtlZombifyActivationContext(h: Ptr) -> u32;
    fn RtlQueryTimeZoneInformation(tz: Ptr) -> u32;
    fn RtlQueryDynamicTimeZoneInformation(tz: Ptr) -> u32;
    fn RtlSetTimeZoneInformation(tz: Ptr) -> u32;
    fn RtlSetDynamicTimeZoneInformation(tz: Ptr) -> u32;
    fn RtlQueryUnbiasedInterruptTime(t: Ptr) -> u8;
    fn RtlGetProductInfo(major: u32, minor: u32, sp_major: u32, sp_minor: u32, out: Ptr) -> u8;
    fn LdrFindResource_U(base: Ptr, info: Ptr, level: u32, out: Ptr) -> u32;
    fn LdrEnumResources(base: Ptr, info: Ptr, level: u32, count: Ptr, out: Ptr) -> u32;

    fn NtTerminateProcess(process: SPtr, status: u32) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtCreateFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, alloc: Ptr, attrs: u32, share: u32, disposition: u32, options: u32, ea: Ptr, ea_len: u32) -> u32;
    fn NtOpenFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, share: u32, options: u32) -> u32;
    fn NtReadFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, buffer: Ptr, length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtWriteFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, buffer: Ptr, length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtQueryInformationFile(file: SPtr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn NtQueryInformationByName(oa: Ptr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn RtlAddResourceAttributeAce(acl: Ptr, revision: u32, flags: u32, mask: u32, sid: Ptr, info: Ptr, length: Ptr) -> u32;
    fn NtSetInformationFile(file: SPtr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn NtQuerySystemInformation(class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtQuerySystemInformationEx(class: u32, input: Ptr, input_length: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtFlushProcessWriteBuffers() -> u32;
    fn NtAllocateVirtualMemory(process: SPtr, base: Ptr, zero_bits: Ptr, size: Ptr, kind: u32, protect: u32) -> u32;
    fn NtAllocateVirtualMemoryEx(process: SPtr, base: Ptr, size: Ptr, kind: u32, protect: u32, parameters: Ptr, count: u32) -> u32;
    fn NtFreeVirtualMemory(process: SPtr, base: Ptr, size: Ptr, kind: u32) -> u32;
    fn NtProtectVirtualMemory(process: SPtr, base: Ptr, size: Ptr, new: u32, old: Ptr) -> u32;
    fn NtQueryVirtualMemory(process: SPtr, address: Ptr, class: u32, info: Ptr, length: Ptr, ret: Ptr) -> u32;
    fn NtCreateSection(handle: Ptr, access: u32, oa: Ptr, maximum: Ptr, protect: u32, attributes: u32, file: SPtr) -> u32;
    fn NtOpenSection(handle: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtMapViewOfSection(section: SPtr, process: SPtr, base: Ptr, zero_bits: Ptr, commit: Ptr, offset: Ptr, size: Ptr, inherit: u32, allocation: u32, protect: u32) -> u32;
    fn NtUnmapViewOfSection(process: SPtr, base: Ptr) -> u32;
    fn NtFlushVirtualMemory(process: SPtr, base: Ptr, size: Ptr, iosb: Ptr) -> u32;
    fn NtGetWriteWatch(process: SPtr, flags: u32, base: Ptr, size: Ptr, addresses: Ptr, count: Ptr, granularity: Ptr) -> u32;
    fn NtResetWriteWatch(process: SPtr, base: Ptr, size: Ptr) -> u32;
    fn NtQueryFullAttributesFile(oa: Ptr, info: Ptr) -> u32;
    fn NtQueryDirectoryFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, info: Ptr, length: u32, class: u32, single: u8, name: Ptr, restart: u8) -> u32;
    fn NtFlushBuffersFile(file: SPtr, iosb: Ptr) -> u32;
    fn NtCancelIoFileEx(file: SPtr, request: Ptr, iosb: Ptr) -> u32;
    fn NtCancelIoFile(file: SPtr, iosb: Ptr) -> u32;
    fn NtCancelSynchronousIoFile(thread: SPtr, request: Ptr, iosb: Ptr) -> u32;
    fn NtCreateNamedPipeFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, share: u32, disposition: u32, options: u32, pipe_type: u32, read_mode: u32, completion: u32, max_instances: u32, inbound: u32, outbound: u32, timeout: Ptr) -> u32;
    fn NtFsControlFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, code: u32, input: Ptr, input_len: u32, output: Ptr, output_len: u32) -> u32;
    fn NtDeviceIoControlFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, code: u32, input: Ptr, input_len: u32, output: Ptr, output_len: u32) -> u32;
    fn NtNotifyChangeDirectoryFileEx(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, buffer: Ptr, length: u32, filter: u32, watch_tree: u8, class: u32) -> u32;
    fn NtCreateIoCompletion(handle: Ptr, access: u32, oa: Ptr, count: u32) -> u32;
    fn NtSetIoCompletion(port: SPtr, key: Ptr, context: Ptr, status: u32, information: Ptr) -> u32;
    fn NtRemoveIoCompletion(port: SPtr, key: Ptr, context: Ptr, iosb: Ptr, timeout: Ptr) -> u32;
    fn NtRemoveIoCompletionEx(port: SPtr, entries: Ptr, count: u32, removed: Ptr, timeout: Ptr, alertable: u8) -> u32;
    fn NtQueryVolumeInformationFile(file: SPtr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn NtDuplicateObject(sp: SPtr, source: SPtr, tp: SPtr, target: Ptr, access: u32, attributes: u32, options: u32) -> u32;
    fn NtQueryObject(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtSetInformationObject(handle: SPtr, class: u32, info: Ptr, length: u32) -> u32;
    fn NtLockFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, offset: Ptr, length: Ptr, key: u32, fail: u8, exclusive: u8) -> u32;
    fn NtUnlockFile(file: SPtr, iosb: Ptr, offset: Ptr, length: Ptr, key: u32) -> u32;
    fn NtQueryPerformanceCounter(counter: Ptr, frequency: Ptr) -> u32;
    fn RtlQueryPerformanceCounter(counter: Ptr) -> u8;
    fn NtFlushInstructionCache(process: SPtr, base: Ptr, length: Ptr) -> u32;
    fn NtGetTickCount() -> u32;
    fn LdrLoadDll(path: Ptr, chars: Ptr, name: Ptr, handle: Ptr) -> u32;
    fn LdrSetDllDirectory(dir: Ptr) -> u32;
    fn LdrGetDllDirectory(dir: Ptr) -> u32;
    fn LdrAddDllDirectory(dir: Ptr, cookie: Ptr) -> u32;
    fn LdrRemoveDllDirectory(cookie: Ptr) -> u32;
    fn LdrSetDefaultDllDirectories(flags: u32) -> u32;
    fn RtlCompactHeap(h: SPtr, flags: u32) -> Ptr as wide;
    fn minwine_dos_devices(op: u32, name: Ptr, target: Ptr, list: Ptr, length: u32, needed: Ptr) -> u32;
    fn minwine_dll_directories(name: Ptr, flags: u32, out: Ptr) -> u32;
    fn LdrGetDllPath(name: Ptr, flags: u32, path: Ptr, rest: Ptr) -> u32;
    fn RtlGetSearchPath(path: Ptr) -> u32;
    fn RtlSetSearchPathMode(flags: u32) -> u32;
    fn RtlReleasePath(path: Ptr) -> ();
    fn LdrUnloadDll(handle: Ptr) -> u32;
    fn LdrGetDllHandle(path: Ptr, chars: Ptr, name: Ptr, handle: Ptr) -> u32;
    fn LdrGetProcedureAddress(module: Ptr, name: Ptr, ordinal: u32, address: Ptr) -> u32;
    fn LdrAddRefDll(flags: u32, handle: Ptr) -> u32;
    fn LdrDisableThreadCalloutsForDll(handle: Ptr) -> u32;
    fn LdrFindEntryForAddress(address: Ptr, entry: Ptr) -> u32;
    fn LdrLockLoaderLock(flags: u32, state: Ptr, cookie: Ptr) -> u32;
    fn LdrUnlockLoaderLock(flags: u32, cookie: Ptr) -> u32;
    fn LdrResolveDelayLoadedAPI(base: Ptr, descriptor: Ptr, dll_hook: Ptr, sys_hook: Ptr, thunk: Ptr, flags: u32) -> Ptr as wide;
    fn LdrResolveDelayLoadsFromDll(base: Ptr, name: Ptr, flags: u32) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn NtQueryDefaultUILanguage(out: Ptr) -> u32;
    fn NtAllocateLocallyUniqueId(luid: Ptr) -> u32;
    fn NtQueryInstallUILanguage(out: Ptr) -> u32;
    fn RtlGetFileMUIPath(flags: u32, path: Ptr, lang: Ptr, lcch: Ptr, out: Ptr, pcch: Ptr, en: Ptr) -> u32;
    fn RtlGetThreadPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, len: Ptr) -> u32;
    fn RtlGetProcessPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, len: Ptr) -> u32;
    fn RtlGetSystemPreferredUILanguages(flags: u32, locale: Ptr, num: Ptr, buf: Ptr, len: Ptr) -> u32;
    fn RtlGetUserPreferredUILanguages(flags: u32, locale: Ptr, num: Ptr, buf: Ptr, len: Ptr) -> u32;
    fn RtlGetUILanguageInfo(flags: u32, langs: Ptr, fallback: Ptr, num: Ptr, attrs: Ptr) -> u32;
    fn RtlSetThreadPreferredUILanguages(flags: u32, list: Ptr, num: Ptr) -> u32;
    fn RtlSetThreadPreferredUILanguages2(flags: u32, list: Ptr, num: Ptr, snapshot: Ptr) -> u32;
    fn RtlRestoreThreadPreferredUILanguages(snapshot: Ptr) -> u8;
    fn RtlSetProcessPreferredUILanguages(flags: u32, list: Ptr, num: Ptr) -> u32;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: SPtr, flags: u32, ptr: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlSizeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> Ptr as wide;
    fn RtlCreateHeap(flags: u32, base: Ptr, reserve: Ptr, commit: Ptr, lock: Ptr, params: Ptr) -> Ptr as wide;
    fn RtlDestroyHeap(heap: SPtr) -> Ptr as wide;
    fn RtlValidateHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlLockHeap(heap: SPtr) -> u8;
    fn RtlUnlockHeap(heap: SPtr) -> u8;
    fn RtlWalkHeap(heap: SPtr, entry: Ptr) -> u32;
    fn RtlGetProcessHeaps(count: u32, heaps: Ptr) -> u32;
    fn RtlQueryHeapInformation(heap: Ptr, class: u32, info: Ptr, length: Ptr, ret: Ptr) -> u32;
    fn RtlSetHeapInformation(heap: Ptr, class: u32, info: Ptr, length: Ptr) -> u32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(name: Ptr, nt: Ptr, file_part: Ptr, rel: Ptr) -> u32;
    fn RtlGetFullPathName_U(name: Ptr, size: u32, buffer: Ptr, file_part: Ptr) -> u32;
    fn RtlGetCurrentDirectory_U(size: u32, buffer: Ptr) -> u32;
    fn RtlSetCurrentDirectory_U(name: Ptr) -> u32;
    fn RtlDetermineDosPathNameType_U(path: Ptr) -> u32;
    fn RtlQueryEnvironmentVariable_U(env: Ptr, name: Ptr, value: Ptr) -> u32;
    fn RtlSetEnvironmentVariable(env: Ptr, name: Ptr, value: Ptr) -> u32;
    fn RtlExpandEnvironmentStrings_U(env: Ptr, source: Ptr, dest: Ptr, ret: Ptr) -> u32;
    fn RtlFindMessage(base: Ptr, kind: u32, language: u32, id: u32, out: Ptr) -> u32;
    fn RtlNormalizeString(form: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32;
    fn RtlIsNormalizedString(form: u32, src: Ptr, len: i32, normalized: Ptr) -> u32;
    fn RtlIdnToAscii(flags: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32;
    fn RtlIdnToNameprepUnicode(flags: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32;
    fn RtlIdnToUnicode(flags: u32, src: Ptr, len: i32, dst: Ptr, dst_len: Ptr) -> u32;
    fn RtlExitUserProcess(status: u32) -> ();
    fn RtlFreeUnicodeString(s: Ptr) -> ();
    fn RtlAcquirePebLock() -> ();
    fn RtlReleasePebLock() -> ();
    fn RtlIsProcessorFeaturePresent(feature: u32) -> u8;
    fn RtlGetThreadErrorMode() -> u32;
    fn RtlSetThreadErrorMode(mode: u32, old: Ptr) -> u32;
    fn RtlGetSystemTimePrecise() -> u64;
    fn RtlPcToFileHeader(pc: Ptr, base: Ptr) -> Ptr as wide;
    fn RtlImageNtHeaderEx(flags: u32, base: Ptr, size: u64, out: Ptr) -> u32;
    // M6: synchronization objects, waits and threads.
    fn NtCreateEvent(handle: Ptr, access: u32, oa: Ptr, event_type: u32, initial: u8) -> u32;
    fn NtOpenEvent(handle: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtSetEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtResetEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtPulseEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtCreateMutant(handle: Ptr, access: u32, oa: Ptr, owner: u8) -> u32;
    fn NtOpenMutant(handle: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtReleaseMutant(handle: SPtr, previous: Ptr) -> u32;
    fn NtCreateSemaphore(handle: Ptr, access: u32, oa: Ptr, initial: i32, maximum: i32) -> u32;
    fn NtOpenSemaphore(handle: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtReleaseSemaphore(handle: SPtr, count: i32, previous: Ptr) -> u32;
    fn NtWaitForSingleObject(handle: SPtr, alertable: u8, timeout: Ptr) -> u32;
    fn NtWaitForMultipleObjects(count: u32, handles: Ptr, wait_type: u32, alertable: u8, timeout: Ptr) -> u32;
    fn NtSignalAndWaitForSingleObject(signal: SPtr, wait: SPtr, alertable: u8, timeout: Ptr) -> u32;
    fn NtDelayExecution(alertable: u8, interval: Ptr) -> u32;
    fn NtQueueApcThread(thread: SPtr, routine: Ptr, a1: Ptr, a2: Ptr, a3: Ptr) -> u32;
    // M9 Task 08: waitable timers (D253).
    fn NtCreateTimer(handle: Ptr, access: u32, oa: Ptr, timer_type: u32) -> u32;
    fn NtCreateTimer2(handle: Ptr, reserved: Ptr, oa: Ptr, attributes: u32, access: u32) -> u32;
    fn NtOpenTimer(handle: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtSetTimer(handle: SPtr, due: Ptr, routine: Ptr, context: Ptr, resume: u8, period: i32, previous: Ptr) -> u32;
    fn NtCancelTimer(handle: SPtr, current: Ptr) -> u32;
    fn NtYieldExecution() -> u32;
    fn NtCreateThreadEx(handle: Ptr, access: u32, oa: Ptr, process: SPtr, start: Ptr, argument: Ptr, flags: u32, zero_bits: Ptr, stack: Ptr, max_stack: Ptr, attributes: Ptr) -> u32;
    fn NtTerminateThread(thread: SPtr, status: u32) -> u32;
    fn NtResumeThread(thread: SPtr, previous: Ptr) -> u32;
    fn NtSuspendThread(thread: SPtr, previous: Ptr) -> u32;
    fn NtOpenThread(handle: Ptr, access: u32, oa: Ptr, client_id: Ptr) -> u32;
    fn NtOpenProcess(handle: Ptr, access: u32, oa: Ptr, client_id: Ptr) -> u32;
    fn NtQueryInformationProcess(process: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn RtlWow64EnableFsRedirection(enable: u8) -> u32;
    fn RtlWow64EnableFsRedirectionEx(disable: Ptr, old: Ptr) -> u32;
    fn NtOpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32;
    fn NtQueryInformationToken(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtAdjustPrivilegesToken(token: SPtr, disable_all: u8, new_state: Ptr, length: u32, previous: Ptr, ret: Ptr) -> u32;
    fn NtPrivilegeCheck(token: SPtr, set: Ptr, result: Ptr) -> u32;
    fn NtDuplicateToken(token: SPtr, access: u32, attributes: Ptr, effective_only: u8, kind: u32, new: Ptr) -> u32;
    fn NtSetInformationToken(token: SPtr, class: u32, info: Ptr, length: u32) -> u32;
    fn NtAdjustGroupsToken(token: SPtr, reset: u8, new: Ptr, length: u32, previous: Ptr, need: Ptr) -> u32;
    fn NtFilterToken(token: SPtr, flags: u32, disable: Ptr, delete: Ptr, restrict: Ptr, new: Ptr) -> u32;
    fn NtImpersonateAnonymousToken(thread: SPtr) -> u32;
    fn NtAccessCheckByType(sd: Ptr, principal: Ptr, token: SPtr, desired: u32, types: Ptr, count: u32, mapping: Ptr, privileges: Ptr, length: Ptr, granted: Ptr, status: Ptr) -> u32;
    fn NtAccessCheckByTypeResultList(sd: Ptr, principal: Ptr, token: SPtr, desired: u32, types: Ptr, count: u32, mapping: Ptr, privileges: Ptr, length: Ptr, granted: Ptr, status: Ptr) -> u32;
    fn NtQueryInformationThread(thread: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtSetInformationThread(thread: SPtr, class: u32, info: Ptr, length: u32) -> u32;
    fn NtIsProcessInJob(process: SPtr, job: SPtr) -> u32;
    fn NtOpenThreadToken(thread: SPtr, access: u32, as_self: u8, token: SPtr) -> u32;
    fn NtImpersonateThread(server: SPtr, client: SPtr, qos: Ptr) -> u32;
    fn NtAccessCheck(sd: Ptr, token: SPtr, desired: u32, mapping: Ptr, privileges: Ptr, length: Ptr, granted: Ptr, status: Ptr) -> u32;
    fn NtQuerySecurityObject(handle: Ptr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32;
    fn NtQueryEvent(handle: Ptr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtSetInformationProcess(process: SPtr, class: u32, info: Ptr, length: u32) -> u32;
    fn RtlExitUserThread(status: u32) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlSleepConditionVariableCS(cv: Ptr, cs: Ptr, timeout: Ptr) -> u32;
    fn RtlSleepConditionVariableSRW(cv: Ptr, lock: Ptr, timeout: Ptr, flags: u32) -> u32;
    fn RtlInitializeCriticalSectionAndSpinCount(cs: Ptr, spin: u32) -> u32;
    fn RtlInitializeCriticalSectionEx(cs: Ptr, spin: u32, flags: u32) -> u32;
    fn RtlRunOnceBeginInitialize(once: Ptr, flags: u32, context: Ptr) -> u32;
    fn RtlRunOnceComplete(once: Ptr, flags: u32, context: Ptr) -> u32;
    fn RtlRunOnceExecuteOnce(once: Ptr, init: Ptr, param: Ptr, context: Ptr) -> u32;
    fn RtlWaitOnAddress(address: Ptr, compare: Ptr, size: Ptr, timeout: Ptr) -> u32;
    fn RtlInitBarrier(barrier: Ptr, total: u32, spin: u32) -> u32;
    fn RtlBarrier(barrier: Ptr, flags: u32) -> u8;
    fn RtlFlsAlloc(callback: Ptr, index: Ptr) -> u32;
    fn RtlFlsFree(index: u32) -> u32;
    fn RtlFlsGetValue(index: u32, value: Ptr) -> u32;
    fn RtlFlsSetValue(index: u32, value: Ptr) -> u32;
    fn RtlProcessFlsData(data: Ptr, flags: u32) -> ();
    // Where a new fiber starts (D795): its address only, never called.
    fn RtlUserFiberStart() -> ();
    fn TpAllocPool(pool: Ptr, reserved: Ptr) -> u32;
    fn TpSetPoolMinThreads(pool: SPtr, min: u32) -> u32;
    fn TpSetPoolStackInformation(pool: SPtr, info: Ptr) -> u32;
    fn TpQueryPoolStackInformation(pool: SPtr, info: Ptr) -> u32;
    fn TpAllocWork(out: Ptr, callback: Ptr, context: Ptr, env: Ptr) -> u32;
    fn TpAllocTimer(out: Ptr, callback: Ptr, context: Ptr, env: Ptr) -> u32;
    fn TpAllocWait(out: Ptr, callback: Ptr, context: Ptr, env: Ptr) -> u32;
    fn TpAllocIoCompletion(out: Ptr, file: SPtr, callback: Ptr, context: Ptr, env: Ptr) -> u32;
    fn TpAllocCleanupGroup(out: Ptr) -> u32;
    fn TpSimpleTryPost(callback: Ptr, context: Ptr, env: Ptr) -> u32;
    fn RtlCreateTimerQueue(out: Ptr) -> u32;
    fn RtlCreateTimer(queue: SPtr, out: Ptr, callback: Ptr, context: Ptr, due: u32, period: u32, flags: u32) -> u32;
    fn RtlUpdateTimer(queue: SPtr, timer: SPtr, due: u32, period: u32) -> u32;
    fn RtlDeleteTimer(queue: SPtr, timer: SPtr, event: SPtr) -> u32;
    fn RtlRegisterWait(out: Ptr, handle: SPtr, callback: Ptr, context: Ptr, ms: u32, flags: u32) -> u32;
    fn RtlDeregisterWait(wait: SPtr) -> u32;
    fn RtlDeregisterWaitEx(wait: SPtr, event: SPtr) -> u32;
    fn RtlQueueWorkItem(function: Ptr, context: Ptr, flags: u32) -> u32;
    fn RtlDeleteTimerQueueEx(queue: SPtr, event: SPtr) -> u32;
    fn TpCallbackMayRunLong(instance: Ptr) -> u32;
    fn TpSetWait(wait: Ptr, handle: SPtr, timeout: Ptr) -> ();
    fn TpWaitForWait(wait: Ptr, cancel: u32) -> ();
    fn TpReleaseWait(wait: Ptr) -> ();
    fn RtlEncodePointer(ptr: Ptr) -> Ptr as wide;
    fn RtlDecodePointer(ptr: Ptr) -> Ptr as wide;
    fn RtlRaiseException(record: Ptr) -> ();
    fn RtlSetUnhandledExceptionFilter(filter: Ptr) -> ();
    // minwine's private export (D854): the MINWINE_EXIT_STACK report.
    fn minwine_report_unhandled(pointers: Ptr) -> ();
    fn NtGetContextThread(thread: SPtr, context: Ptr) -> u32;
    fn NtSetContextThread(thread: SPtr, context: Ptr) -> u32;
    fn RtlCopyContext(dst: Ptr, flags: u32, src: Ptr) -> u32;
    fn RtlGetEnabledExtendedFeatures(mask: u64) -> u64;
    fn RtlGetExtendedContextLength2(flags: u32, length: Ptr, mask: u64) -> u32;
    fn RtlInitializeExtendedContext2(buffer: Ptr, flags: u32, context_ex: Ptr, mask: u64) -> u32;
    fn RtlLocateLegacyContext(context_ex: Ptr, length: Ptr) -> Ptr as wide;
    // M9 Task 19: the registry calls (D305 to D308).
    fn NtCreateKey(key: Ptr, access: u32, oa: Ptr, title: u32, class: Ptr, options: u32, disposition: Ptr) -> u32;
    fn NtOpenKeyEx(key: Ptr, access: u32, oa: Ptr, options: u32) -> u32;
    fn NtQueryKey(key: SPtr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtEnumerateKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtQueryValueKey(key: SPtr, name: Ptr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtEnumerateValueKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtSetValueKey(key: SPtr, name: Ptr, title: u32, ty: u32, data: Ptr, size: u32) -> u32;
    fn NtDeleteKey(key: SPtr) -> u32;
    fn NtDeleteValueKey(key: SPtr, name: Ptr) -> u32;
    fn NtFlushKey(key: SPtr) -> u32;
    fn NtSetInformationKey(key: SPtr, class: u32, info: Ptr, length: u32) -> u32;
    fn NtQueryMultipleValueKey(key: SPtr, entries: Ptr, count: u32, buffer: Ptr, length: Ptr, required: Ptr) -> u32;
    fn NtNotifyChangeKey(key: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, filter: u32, tree: u8, buffer: Ptr, size: u32, asynchronous: u8) -> u32;
    fn NtLoadKey(target: Ptr, file: Ptr) -> u32;
    fn NtUnloadKey(target: Ptr) -> u32;
    fn NtLoadKeyEx(target: Ptr, file: Ptr, flags: u32, trust: SPtr, event: SPtr, access: u32, root: Ptr, iosb: Ptr) -> u32;
    fn NtSaveKeyEx(key: SPtr, file: SPtr, format: u32) -> u32;
    fn NtRestoreKey(key: SPtr, file: SPtr, flags: u32) -> u32;
    // P05 (D1300).
    fn RtlCheckTokenMembershipEx(token: SPtr, sid: Ptr, flags: u32, member: Ptr) -> u32;
    fn NtCreatePrivateNamespace(handle: Ptr, access: u32, oa: Ptr, boundary: Ptr) -> u32;
    fn NtOpenPrivateNamespace(handle: Ptr, access: u32, oa: Ptr, boundary: Ptr) -> u32;
    fn NtDeletePrivateNamespace(handle: SPtr) -> u32;
    fn RtlCreateBoundaryDescriptor(name: Ptr, flags: u32) -> Ptr as wide;
    fn RtlAddSIDToBoundaryDescriptor(slot: Ptr, sid: Ptr) -> u32;
    fn RtlAddIntegrityLabelToBoundaryDescriptor(slot: Ptr, sid: Ptr) -> u32;
    fn RtlDeleteBoundaryDescriptor(p: Ptr) -> ();
    // D1326: what a process snapshot holds.
    fn NtGetNextThread(process: SPtr, thread: SPtr, access: u32, attributes: u32, flags: u32, out: Ptr) -> u32;
    fn NtQueryMutant(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn NtQuerySection(section: SPtr, class: u32, info: Ptr, length: Ptr, ret: Ptr) -> u32;
    fn NtQuerySemaphore(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    // M11: the memory calls of D1111.
    fn NtReadVirtualMemory(process: SPtr, base: Ptr, buffer: Ptr, size: Ptr, read: Ptr) -> u32;
    fn NtWriteVirtualMemory(process: SPtr, base: Ptr, buffer: Ptr, size: Ptr, written: Ptr) -> u32;
    fn NtLockVirtualMemory(process: SPtr, base: Ptr, size: Ptr, map: u32) -> u32;
    fn NtUnlockVirtualMemory(process: SPtr, base: Ptr, size: Ptr, map: u32) -> u32;
    fn NtSetInformationVirtualMemory(process: SPtr, class: u32, count: Ptr, ranges: Ptr, info: Ptr, length: u32) -> u32;
    // M11 (D1281): access control, security descriptors, private objects.
    fn RtlAddAccessAllowedAceEx(acl: Ptr, revision: u32, flags: u32, mask: u32, sid: Ptr) -> u32;
    fn RtlAddAccessDeniedAce(acl: Ptr, revision: u32, mask: u32, sid: Ptr) -> u32;
    fn RtlAddAccessDeniedAceEx(acl: Ptr, revision: u32, flags: u32, mask: u32, sid: Ptr) -> u32;
    fn RtlAddAuditAccessAce(acl: Ptr, revision: u32, mask: u32, sid: Ptr, success: u8, failure: u8) -> u32;
    fn RtlAddAuditAccessAceEx(acl: Ptr, revision: u32, flags: u32, mask: u32, sid: Ptr, success: u8, failure: u8) -> u32;
    fn RtlAddAccessAllowedObjectAce(acl: Ptr, revision: u32, flags: u32, mask: u32, ty: Ptr, inherited: Ptr, sid: Ptr) -> u32;
    fn RtlAddAccessDeniedObjectAce(acl: Ptr, revision: u32, flags: u32, mask: u32, ty: Ptr, inherited: Ptr, sid: Ptr) -> u32;
    fn RtlAddAuditAccessObjectAce(acl: Ptr, revision: u32, flags: u32, mask: u32, ty: Ptr, inherited: Ptr, sid: Ptr, success: u8, failure: u8) -> u32;
    fn RtlAddMandatoryAce(acl: Ptr, revision: u32, flags: u32, sid: Ptr, ty: u8, mask: u32) -> u32;
    fn RtlAddAce(acl: Ptr, revision: u32, index: u32, list: Ptr, length: u32) -> u32;
    fn RtlDeleteAce(acl: Ptr, index: u32) -> u32;
    fn RtlGetAce(acl: Ptr, index: u32, out: Ptr) -> u32;
    fn RtlFirstFreeAce(acl: Ptr, out: Ptr) -> u8;
    fn RtlQueryInformationAcl(acl: Ptr, out: Ptr, length: u32, class: u32) -> u32;
    fn RtlSetInformationAcl(acl: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn RtlValidAcl(acl: Ptr) -> u8;
    fn RtlAreAllAccessesGranted(granted: u32, desired: u32) -> u8;
    fn RtlAreAnyAccessesGranted(granted: u32, desired: u32) -> u8;
    fn RtlEqualPrefixSid(a: Ptr, b: Ptr) -> u8;
    fn RtlInitializeSid(sid: Ptr, authority: Ptr, count: u8) -> u32;
    fn RtlGetOwnerSecurityDescriptor(sd: Ptr, owner: Ptr, defaulted: Ptr) -> u32;
    fn RtlGetGroupSecurityDescriptor(sd: Ptr, group: Ptr, defaulted: Ptr) -> u32;
    fn RtlGetDaclSecurityDescriptor(sd: Ptr, present: Ptr, dacl: Ptr, defaulted: Ptr) -> u32;
    fn RtlGetSaclSecurityDescriptor(sd: Ptr, present: Ptr, sacl: Ptr, defaulted: Ptr) -> u32;
    fn RtlSetSaclSecurityDescriptor(sd: Ptr, present: u8, sacl: Ptr, defaulted: u8) -> u32;
    fn RtlGetControlSecurityDescriptor(sd: Ptr, control: Ptr, revision: Ptr) -> u32;
    fn RtlSetControlSecurityDescriptor(sd: Ptr, of_interest: u16, bits: u16) -> u32;
    fn RtlGetSecurityDescriptorRMControl(sd: Ptr, byte: Ptr) -> u8;
    fn RtlSetSecurityDescriptorRMControl(sd: Ptr, byte: Ptr) -> ();
    fn RtlValidSecurityDescriptor(sd: Ptr) -> u8;
    fn RtlLengthSecurityDescriptor(sd: Ptr) -> u32;
    fn RtlAbsoluteToSelfRelativeSD(sd: Ptr, out: Ptr, length: Ptr) -> u32;
    fn RtlSelfRelativeToAbsoluteSD2(sd: Ptr, size: Ptr) -> u32;
    fn RtlValidRelativeSecurityDescriptor(sd: Ptr, length: u32, required: u32) -> u8;
    fn RtlCheckSandboxedToken(token: Ptr, sandboxed: Ptr) -> u32;
    fn RtlSelfRelativeToAbsoluteSD(sd: Ptr, out: Ptr, size: Ptr, dacl: Ptr, dacl_size: Ptr, sacl: Ptr, sacl_size: Ptr, owner: Ptr, owner_size: Ptr, group: Ptr, group_size: Ptr) -> u32;
    fn RtlNewSecurityObject(parent: Ptr, creator: Ptr, out: Ptr, container: u8, token: Ptr, mapping: Ptr) -> u32;
    fn RtlNewSecurityObjectEx(parent: Ptr, creator: Ptr, out: Ptr, ty: Ptr, container: u8, flags: u32, token: Ptr, mapping: Ptr) -> u32;
    fn RtlNewSecurityObjectWithMultipleInheritance(parent: Ptr, creator: Ptr, out: Ptr, types: Ptr, count: u32, container: u8, flags: u32, token: Ptr, mapping: Ptr) -> u32;
    fn RtlConvertToAutoInheritSecurityObject(parent: Ptr, current: Ptr, out: Ptr, ty: Ptr, container: u8, mapping: Ptr) -> u32;
    fn RtlDeleteSecurityObject(object: Ptr) -> u32;
    fn RtlQuerySecurityObject(object: Ptr, info: u32, out: Ptr, length: u32, needed: Ptr) -> u32;
    fn RtlSetSecurityObject(info: u32, change: Ptr, object: Ptr, mapping: Ptr, token: Ptr) -> u32;
    fn RtlSetSecurityObjectEx(info: u32, change: Ptr, object: Ptr, flags: u32, mapping: Ptr, token: Ptr) -> u32;
    fn NtSetSecurityObject(handle: SPtr, info: u32, sd: Ptr) -> u32;
    fn DbgUiConnectToDbg() -> u32;
    fn DbgUiContinue(client_id: Ptr, status: u32) -> u32;
    fn DbgUiConvertStateChangeStructure(change: Ptr, event: Ptr) -> u32;
    fn DbgUiConvertStateChangeStructureEx(change: Ptr, event: Ptr) -> u32;
    fn DbgUiDebugActiveProcess(process: SPtr) -> u32;
    fn DbgUiGetThreadDebugObject() -> SPtr as wide_s;
    fn DbgUiStopDebugging(process: SPtr) -> u32;
    fn DbgUiWaitStateChange(change: Ptr, timeout: Ptr) -> u32;
    fn minwine_debug_string(code: u32, parameters: Ptr, count: u32) -> u32;
    fn vDbgPrintExWithPrefix(prefix: Ptr, component: u32, level: u32, format: Ptr, args: Ptr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);

/// The address of ntdll's `RtlUserFiberStart`, where a new fiber's first
/// switch lands (fiber.rs, D795).
pub fn user_fiber_start() -> crate::ptr::GuestPtr<u8> {
    #[cfg(windows)]
    {
        crate::ptr::GuestPtr::new(raw::RtlUserFiberStart as unsafe extern "system" fn() as usize as u64)
    }
    #[cfg(not(windows))]
    {
        crate::ptr::GuestPtr::null()
    }
}

// The register switch of fiber.rs's assembly (D795).
#[cfg(windows)]
unsafe extern "system" {
    fn minwine_fiber_switch(
        save: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
        load: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
    );
}

/// Save the caller's nonvolatile registers, MXCSR and the x87 control
/// word in the `FiberContext` at `save`, then load those at `load` and
/// continue where they were saved (fiber.rs, D795). Returns when another
/// switch loads `save` again.
pub fn fiber_switch(
    save: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
    load: crate::ptr::GuestPtr<crate::fiber::FiberContext>,
) {
    #[cfg(windows)]
    // SAFETY: `minwine_fiber_switch` writes only the `FiberContext` at
    // `save` and reads the one at `load`, which kernelbase allocated and
    // filled (a saved switch, or a new fiber's start at
    // `RtlUserFiberStart` on its own committed stack). Every register the
    // Win64 convention keeps is as it was when this call returns, which
    // happens when a later switch loads `save`.
    unsafe {
        minwine_fiber_switch(save, load)
    }
    #[cfg(not(windows))]
    {
        let _ = (save, load);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}
