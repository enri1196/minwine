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
    fn LdrAccessResource(base: u64, entry: u64, data: u64, size: u64) -> u32;
    fn RtlActivateActivationContext(flags: u32, h: u64, cookie: u64) -> u32;
    fn RtlActivateActivationContextEx(flags: u32, teb: u64, h: u64, cookie: u64) -> u32;
    fn RtlAddRefActivationContext(h: u64) -> ();
    fn RtlCreateActivationContext(flags: u32, data: u64, extra: u32, notify: u64, context: u64, out: u64) -> u32;
    fn RtlDeactivateActivationContext(flags: u32, cookie: u64) -> ();
    fn RtlFindActivationContextSectionGuid(flags: u32, ext: u64, section: u32, guid: u64, data: u64) -> u32;
    fn RtlFindActivationContextSectionString(flags: u32, ext: u64, section: u32, name: u64, data: u64) -> u32;
    fn RtlGetActiveActivationContext(out: u64) -> u32;
    fn RtlQueryActivationContextApplicationSettings(flags: u32, h: u64, ns: u64, name: u64, buf: u64, size: u64, written: u64) -> u32;
    fn RtlQueryInformationActivationContext(flags: u32, h: u64, sub: u64, class: u32, buf: u64, len: u64, ret: u64) -> u32;
    fn RtlReleaseActivationContext(h: u64) -> ();
    fn RtlZombifyActivationContext(h: u64) -> u32;
    fn LdrFindResource_U(base: u64, info: u64, level: u32, out: u64) -> u32;
    fn LdrEnumResources(base: u64, info: u64, level: u32, count: u64, out: u64) -> u32;

    fn NtTerminateProcess(process: u64, status: u32) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtCreateFile(handle: u64, access: u32, oa: u64, iosb: u64, alloc: u64, attrs: u32, share: u32, disposition: u32, options: u32, ea: u64, ea_len: u32) -> u32;
    fn NtOpenFile(handle: u64, access: u32, oa: u64, iosb: u64, share: u32, options: u32) -> u32;
    fn NtReadFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, buffer: u64, length: u32, offset: u64, key: u64) -> u32;
    fn NtWriteFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, buffer: u64, length: u32, offset: u64, key: u64) -> u32;
    fn NtQueryInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtSetInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtQuerySystemInformation(class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtQuerySystemInformationEx(class: u32, input: u64, input_length: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtFlushProcessWriteBuffers() -> u32;
    fn NtAllocateVirtualMemory(process: u64, base: u64, zero_bits: u64, size: u64, kind: u32, protect: u32) -> u32;
    fn NtAllocateVirtualMemoryEx(process: u64, base: u64, size: u64, kind: u32, protect: u32, parameters: u64, count: u32) -> u32;
    fn NtFreeVirtualMemory(process: u64, base: u64, size: u64, kind: u32) -> u32;
    fn NtProtectVirtualMemory(process: u64, base: u64, size: u64, new: u32, old: u64) -> u32;
    fn NtQueryVirtualMemory(process: u64, address: u64, class: u32, info: u64, length: u64, ret: u64) -> u32;
    fn NtCreateSection(handle: u64, access: u32, oa: u64, maximum: u64, protect: u32, attributes: u32, file: u64) -> u32;
    fn NtOpenSection(handle: u64, access: u32, oa: u64) -> u32;
    fn NtMapViewOfSection(section: u64, process: u64, base: u64, zero_bits: u64, commit: u64, offset: u64, size: u64, inherit: u32, allocation: u32, protect: u32) -> u32;
    fn NtUnmapViewOfSection(process: u64, base: u64) -> u32;
    fn NtFlushVirtualMemory(process: u64, base: u64, size: u64, iosb: u64) -> u32;
    fn NtGetWriteWatch(process: u64, flags: u32, base: u64, size: u64, addresses: u64, count: u64, granularity: u64) -> u32;
    fn NtResetWriteWatch(process: u64, base: u64, size: u64) -> u32;
    fn NtQueryFullAttributesFile(oa: u64, info: u64) -> u32;
    fn NtQueryDirectoryFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, info: u64, length: u32, class: u32, single: u8, name: u64, restart: u8) -> u32;
    fn NtFlushBuffersFile(file: u64, iosb: u64) -> u32;
    fn NtCancelIoFileEx(file: u64, request: u64, iosb: u64) -> u32;
    fn NtCancelIoFile(file: u64, iosb: u64) -> u32;
    fn NtCancelSynchronousIoFile(thread: u64, request: u64, iosb: u64) -> u32;
    fn NtCreateNamedPipeFile(handle: u64, access: u32, oa: u64, iosb: u64, share: u32, disposition: u32, options: u32, pipe_type: u32, read_mode: u32, completion: u32, max_instances: u32, inbound: u32, outbound: u32, timeout: u64) -> u32;
    fn NtFsControlFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, code: u32, input: u64, input_len: u32, output: u64, output_len: u32) -> u32;
    fn NtNotifyChangeDirectoryFileEx(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, buffer: u64, length: u32, filter: u32, watch_tree: u8, class: u32) -> u32;
    fn NtCreateIoCompletion(handle: u64, access: u32, oa: u64, count: u32) -> u32;
    fn NtSetIoCompletion(port: u64, key: u64, context: u64, status: u32, information: u64) -> u32;
    fn NtRemoveIoCompletion(port: u64, key: u64, context: u64, iosb: u64, timeout: u64) -> u32;
    fn NtRemoveIoCompletionEx(port: u64, entries: u64, count: u32, removed: u64, timeout: u64, alertable: u8) -> u32;
    fn NtQueryVolumeInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtDuplicateObject(sp: u64, source: u64, tp: u64, target: u64, access: u32, attributes: u32, options: u32) -> u32;
    fn NtQueryObject(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtSetInformationObject(handle: u64, class: u32, info: u64, length: u32) -> u32;
    fn NtLockFile(file: u64, event: u64, apc: u64, ctx: u64, iosb: u64, offset: u64, length: u64, key: u32, fail: u8, exclusive: u8) -> u32;
    fn NtUnlockFile(file: u64, iosb: u64, offset: u64, length: u64, key: u32) -> u32;
    fn NtQueryPerformanceCounter(counter: u64, frequency: u64) -> u32;
    fn RtlQueryPerformanceCounter(counter: u64) -> u8;
    fn NtFlushInstructionCache(process: u64, base: u64, length: u64) -> u32;
    fn NtGetTickCount() -> u32;
    fn LdrLoadDll(path: u64, chars: u64, name: u64, handle: u64) -> u32;
    fn LdrSetDllDirectory(dir: u64) -> u32;
    fn LdrGetDllDirectory(dir: u64) -> u32;
    fn LdrUnloadDll(handle: u64) -> u32;
    fn LdrGetDllHandle(path: u64, chars: u64, name: u64, handle: u64) -> u32;
    fn LdrGetProcedureAddress(module: u64, name: u64, ordinal: u32, address: u64) -> u32;
    fn LdrAddRefDll(flags: u32, handle: u64) -> u32;
    fn LdrDisableThreadCalloutsForDll(handle: u64) -> u32;
    fn LdrFindEntryForAddress(address: u64, entry: u64) -> u32;
    fn LdrLockLoaderLock(flags: u32, state: u64, cookie: u64) -> u32;
    fn LdrUnlockLoaderLock(flags: u32, cookie: u64) -> u32;
    fn LdrResolveDelayLoadedAPI(base: u64, descriptor: u64, dll_hook: u64, sys_hook: u64, thunk: u64, flags: u32) -> u64;
    fn LdrResolveDelayLoadsFromDll(base: u64, name: u64, flags: u32) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlFindMessage(base: u64, kind: u32, language: u32, id: u32, out: u64) -> u32;
    fn RtlNormalizeString(form: u32, src: u64, len: i32, dst: u64, dst_len: u64) -> u32;
    fn RtlIsNormalizedString(form: u32, src: u64, len: i32, normalized: u64) -> u32;
    fn RtlIdnToAscii(flags: u32, src: u64, len: i32, dst: u64, dst_len: u64) -> u32;
    fn RtlIdnToNameprepUnicode(flags: u32, src: u64, len: i32, dst: u64, dst_len: u64) -> u32;
    fn RtlIdnToUnicode(flags: u32, src: u64, len: i32, dst: u64, dst_len: u64) -> u32;
    fn NtQueryDefaultUILanguage(out: u64) -> u32;
    fn NtAllocateLocallyUniqueId(luid: u64) -> u32;
    fn NtQueryInstallUILanguage(out: u64) -> u32;
    fn RtlGetFileMUIPath(flags: u32, path: u64, lang: u64, lcch: u64, out: u64, pcch: u64, en: u64) -> u32;
    fn RtlGetThreadPreferredUILanguages(flags: u32, num: u64, buf: u64, len: u64) -> u32;
    fn RtlGetProcessPreferredUILanguages(flags: u32, num: u64, buf: u64, len: u64) -> u32;
    fn RtlGetSystemPreferredUILanguages(flags: u32, locale: u64, num: u64, buf: u64, len: u64) -> u32;
    fn RtlGetUserPreferredUILanguages(flags: u32, locale: u64, num: u64, buf: u64, len: u64) -> u32;
    fn RtlGetUILanguageInfo(flags: u32, langs: u64, fallback: u64, num: u64, attrs: u64) -> u32;
    fn RtlSetThreadPreferredUILanguages(flags: u32, list: u64, num: u64) -> u32;
    fn RtlSetThreadPreferredUILanguages2(flags: u32, list: u64, num: u64, snapshot: u64) -> u32;
    fn RtlRestoreThreadPreferredUILanguages(snapshot: u64) -> u8;
    fn RtlSetProcessPreferredUILanguages(flags: u32, list: u64, num: u64) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlReAllocateHeap(heap: u64, flags: u32, ptr: u64, size: u64) -> u64;
    fn RtlSizeHeap(heap: u64, flags: u32, ptr: u64) -> u64;
    fn RtlCreateHeap(flags: u32, base: u64, reserve: u64, commit: u64, lock: u64, params: u64) -> u64;
    fn RtlDestroyHeap(heap: u64) -> u64;
    fn RtlValidateHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlLockHeap(heap: u64) -> u8;
    fn RtlUnlockHeap(heap: u64) -> u8;
    fn RtlWalkHeap(heap: u64, entry: u64) -> u32;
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
    fn RtlImageNtHeaderEx(flags: u32, base: u64, size: u64, out: u64) -> u32;
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
    // M6: synchronization objects, waits and threads.
    fn NtCreateEvent(handle: u64, access: u32, oa: u64, event_type: u32, initial: u8) -> u32;
    fn NtOpenEvent(handle: u64, access: u32, oa: u64) -> u32;
    fn NtSetEvent(handle: u64, previous: u64) -> u32;
    fn NtResetEvent(handle: u64, previous: u64) -> u32;
    fn NtPulseEvent(handle: u64, previous: u64) -> u32;
    fn NtCreateMutant(handle: u64, access: u32, oa: u64, owner: u8) -> u32;
    fn NtOpenMutant(handle: u64, access: u32, oa: u64) -> u32;
    fn NtReleaseMutant(handle: u64, previous: u64) -> u32;
    fn NtCreateSemaphore(handle: u64, access: u32, oa: u64, initial: i32, maximum: i32) -> u32;
    fn NtOpenSemaphore(handle: u64, access: u32, oa: u64) -> u32;
    fn NtReleaseSemaphore(handle: u64, count: i32, previous: u64) -> u32;
    fn NtWaitForSingleObject(handle: u64, alertable: u8, timeout: u64) -> u32;
    fn NtWaitForMultipleObjects(count: u32, handles: u64, wait_type: u32, alertable: u8, timeout: u64) -> u32;
    fn NtSignalAndWaitForSingleObject(signal: u64, wait: u64, alertable: u8, timeout: u64) -> u32;
    fn NtDelayExecution(alertable: u8, interval: u64) -> u32;
    fn NtQueueApcThread(thread: u64, routine: u64, a1: u64, a2: u64, a3: u64) -> u32;
    // M9 Task 08: waitable timers (D253).
    fn NtCreateTimer(handle: u64, access: u32, oa: u64, timer_type: u32) -> u32;
    fn NtCreateTimer2(handle: u64, reserved: u64, oa: u64, attributes: u32, access: u32) -> u32;
    fn NtOpenTimer(handle: u64, access: u32, oa: u64) -> u32;
    fn NtSetTimer(handle: u64, due: u64, routine: u64, context: u64, resume: u8, period: i32, previous: u64) -> u32;
    fn NtCancelTimer(handle: u64, current: u64) -> u32;
    fn NtYieldExecution() -> u32;
    fn NtCreateThreadEx(handle: u64, access: u32, oa: u64, process: u64, start: u64, argument: u64, flags: u32, zero_bits: u64, stack: u64, max_stack: u64, attributes: u64) -> u32;
    fn NtTerminateThread(thread: u64, status: u32) -> u32;
    fn NtResumeThread(thread: u64, previous: u64) -> u32;
    fn NtSuspendThread(thread: u64, previous: u64) -> u32;
    fn NtOpenThread(handle: u64, access: u32, oa: u64, client_id: u64) -> u32;
    fn NtOpenProcess(handle: u64, access: u32, oa: u64, client_id: u64) -> u32;
    fn NtQueryInformationProcess(process: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtSetInformationProcess(process: u64, class: u32, info: u64, length: u32) -> u32;
    fn NtOpenProcessToken(process: u64, access: u32, token: u64) -> u32;
    fn NtQueryInformationToken(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtAdjustPrivilegesToken(token: u64, disable_all: u8, new_state: u64, length: u32, previous: u64, ret: u64) -> u32;
    fn NtQueryInformationThread(thread: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtSetInformationThread(thread: u64, class: u32, info: u64, length: u32) -> u32;
    fn NtIsProcessInJob(process: u64, job: u64) -> u32;
    fn NtOpenThreadToken(thread: u64, access: u32, as_self: u8, token: u64) -> u32;
    fn NtImpersonateThread(server: u64, client: u64, qos: u64) -> u32;
    fn NtAccessCheck(sd: u64, token: u64, desired: u32, mapping: u64, privileges: u64, length: u64, granted: u64, status: u64) -> u32;
    fn NtQuerySecurityObject(handle: u64, info: u32, sd: u64, length: u32, needed: u64) -> u32;
    fn NtQueryEvent(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn RtlExitUserThread(status: u32) -> ();
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
    fn RtlSleepConditionVariableCS(cv: u64, cs: u64, timeout: u64) -> u32;
    fn RtlSleepConditionVariableSRW(cv: u64, lock: u64, timeout: u64, flags: u32) -> u32;
    fn RtlInitializeCriticalSectionAndSpinCount(cs: u64, spin: u32) -> u32;
    fn RtlInitializeCriticalSectionEx(cs: u64, spin: u32, flags: u32) -> u32;
    fn RtlRunOnceBeginInitialize(once: u64, flags: u32, context: u64) -> u32;
    fn RtlRunOnceComplete(once: u64, flags: u32, context: u64) -> u32;
    fn RtlRunOnceExecuteOnce(once: u64, init: u64, param: u64, context: u64) -> u32;
    fn RtlWaitOnAddress(address: u64, compare: u64, size: u64, timeout: u64) -> u32;
    fn RtlInitBarrier(barrier: u64, total: u32, spin: u32) -> u32;
    fn RtlBarrier(barrier: u64, flags: u32) -> u8;
    fn RtlFlsAlloc(callback: u64, index: u64) -> u32;
    fn RtlFlsFree(index: u32) -> u32;
    fn RtlFlsGetValue(index: u32, value: u64) -> u32;
    fn RtlFlsSetValue(index: u32, value: u64) -> u32;
    fn RtlProcessFlsData(data: u64, flags: u32) -> ();
    // Where a new fiber starts (D795): its address only, never called.
    fn RtlUserFiberStart() -> ();
    fn TpAllocPool(pool: u64, reserved: u64) -> u32;
    fn TpSetPoolMinThreads(pool: u64, min: u32) -> u32;
    fn TpSetPoolStackInformation(pool: u64, info: u64) -> u32;
    fn TpQueryPoolStackInformation(pool: u64, info: u64) -> u32;
    fn TpAllocWork(out: u64, callback: u64, context: u64, env: u64) -> u32;
    fn TpAllocTimer(out: u64, callback: u64, context: u64, env: u64) -> u32;
    fn TpAllocWait(out: u64, callback: u64, context: u64, env: u64) -> u32;
    fn TpAllocIoCompletion(out: u64, file: u64, callback: u64, context: u64, env: u64) -> u32;
    fn TpAllocCleanupGroup(out: u64) -> u32;
    fn TpSimpleTryPost(callback: u64, context: u64, env: u64) -> u32;
    fn RtlCreateTimerQueue(out: u64) -> u32;
    fn RtlCreateTimer(queue: u64, out: u64, callback: u64, context: u64, due: u32, period: u32, flags: u32) -> u32;
    fn RtlUpdateTimer(queue: u64, timer: u64, due: u32, period: u32) -> u32;
    fn RtlDeleteTimer(queue: u64, timer: u64, event: u64) -> u32;
    fn RtlDeleteTimerQueueEx(queue: u64, event: u64) -> u32;
    fn TpCallbackMayRunLong(instance: u64) -> u32;
    fn TpSetWait(wait: u64, handle: u64, timeout: u64) -> ();
    fn TpWaitForWait(wait: u64, cancel: u32) -> ();
    fn TpReleaseWait(wait: u64) -> ();
    fn RtlEncodePointer(ptr: u64) -> u64;
    fn RtlDecodePointer(ptr: u64) -> u64;
    fn RtlRaiseException(record: u64) -> ();
    fn RtlSetUnhandledExceptionFilter(filter: u64) -> ();
    // minwine's private export (D854): the MINWINE_EXIT_STACK report.
    fn minwine_report_unhandled(pointers: u64) -> ();
    fn NtGetContextThread(thread: u64, context: u64) -> u32;
    fn NtSetContextThread(thread: u64, context: u64) -> u32;
    fn RtlCopyContext(dst: u64, flags: u32, src: u64) -> u32;
    fn RtlGetEnabledExtendedFeatures(mask: u64) -> u64;
    fn RtlGetExtendedContextLength2(flags: u32, length: u64, mask: u64) -> u32;
    fn RtlInitializeExtendedContext2(buffer: u64, flags: u32, context_ex: u64, mask: u64) -> u32;
    fn RtlLocateLegacyContext(context_ex: u64, length: u64) -> u64;
    // M9 Task 19: the registry calls (D305 to D308).
    fn NtCreateKey(key: u64, access: u32, oa: u64, title: u32, class: u64, options: u32, disposition: u64) -> u32;
    fn NtOpenKeyEx(key: u64, access: u32, oa: u64, options: u32) -> u32;
    fn NtQueryKey(key: u64, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtEnumerateKey(key: u64, index: u32, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtEnumerateValueKey(key: u64, index: u32, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtSetValueKey(key: u64, name: u64, title: u32, ty: u32, data: u64, size: u32) -> u32;
    fn NtDeleteKey(key: u64) -> u32;
    fn NtDeleteValueKey(key: u64, name: u64) -> u32;
    fn NtFlushKey(key: u64) -> u32;
    fn NtSetInformationKey(key: u64, class: u32, info: u64, length: u32) -> u32;
    fn NtQueryMultipleValueKey(key: u64, entries: u64, count: u32, buffer: u64, length: u64, required: u64) -> u32;
    fn NtNotifyChangeKey(key: u64, event: u64, apc: u64, ctx: u64, iosb: u64, filter: u32, tree: u8, buffer: u64, size: u32, asynchronous: u8) -> u32;
    fn NtLoadKey(target: u64, file: u64) -> u32;
    fn NtLoadKeyEx(target: u64, file: u64, flags: u32, trust: u64, event: u64, access: u32, root: u64, iosb: u64) -> u32;
    fn NtSaveKeyEx(key: u64, file: u64, format: u32) -> u32;
    fn NtRestoreKey(key: u64, file: u64, flags: u32) -> u32;
    // M11: the memory calls of D1111.
    fn NtWriteVirtualMemory(process: u64, base: u64, buffer: u64, size: u64, written: u64) -> u32;
    fn NtLockVirtualMemory(process: u64, base: u64, size: u64, map: u32) -> u32;
    fn NtUnlockVirtualMemory(process: u64, base: u64, size: u64, map: u32) -> u32;
    fn NtSetInformationVirtualMemory(process: u64, class: u32, count: u64, ranges: u64, info: u64, length: u32) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);

/// The address of ntdll's `RtlUserFiberStart`, where a new fiber's first
/// switch lands (fiber.rs, D795).
pub fn user_fiber_start() -> u64 {
    #[cfg(windows)]
    {
        raw::RtlUserFiberStart as unsafe extern "system" fn() as usize as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

// The register switch of fiber.rs's assembly (D795).
#[cfg(windows)]
unsafe extern "system" {
    fn minwine_fiber_switch(save: u64, load: u64);
}

/// Save the caller's nonvolatile registers, MXCSR and the x87 control
/// word in the `FiberContext` at `save`, then load those at `load` and
/// continue where they were saved (fiber.rs, D795). Returns when another
/// switch loads `save` again.
pub fn fiber_switch(save: u64, load: u64) {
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
