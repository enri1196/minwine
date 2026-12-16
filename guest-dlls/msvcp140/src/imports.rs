//! Functions imported from our ntdll.dll, ucrtbase.dll and vcruntime140.dll
//! (D103, D166, D169),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name: the
//! arguments are integers and guest pointers. On a host `cargo check`
//! there is nothing to link, so the wrappers fail fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlInitializeCriticalSection(cs: u64) -> u32;
    fn RtlEnterCriticalSection(cs: u64) -> u32;
    fn RtlLeaveCriticalSection(cs: u64) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
    fn NtWaitForSingleObject(handle: u64, alertable: u64, timeout: u64) -> u32;
    fn NtQueryInformationThread(handle: u64, class: u32, info: u64, len: u32, ret: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn RtlTryAcquireSRWLockExclusive(lock: u64) -> u8;
    fn RtlSleepConditionVariableSRW(cv: u64, lock: u64, timeout: u64, flags: u32) -> u32;
    fn RtlWakeConditionVariable(cv: u64) -> ();
    fn RtlWakeAllConditionVariable(cv: u64) -> ();
    fn RtlQueryPerformanceCounter(counter: u64) -> u8;
    fn RtlQueryPerformanceFrequency(frequency: u64) -> u8;
    fn RtlGetSystemTimePrecise() -> i64;
    fn NtYieldExecution() -> u32;
    fn NtDelayExecution(alertable: u8, interval: u64) -> u32;
    // D906: exception_ptr's image bases and rethrow, `_Execute_once`,
    // `_XGetLastError`.
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
    fn RtlRaiseException(record: u64) -> ();
    fn RtlRunOnceExecuteOnce(once: u64, init: u64, param: u64, context: u64) -> u32;
    fn RtlGetLastWin32Error() -> u32;
}

// ucrtbase's are `extern "C"`, which is the same convention on x64.
guest_common::imports! { "minwine_ucrtbase", raw_ucrtbase;
    fn malloc(size: u64) -> u64;
    fn free(ptr: u64) -> ();
    fn __acrt_iob_func(index: u32) -> u64;
    fn fopen(path: u64, mode: u64) -> u64;
    fn _wfsopen(path: u64, mode: u64, shflag: i32) -> u64;
    fn fclose(file: u64) -> i32;
    fn fflush(file: u64) -> i32;
    fn fwrite(buffer: u64, size: u64, count: u64, file: u64) -> u64;
    fn fread(buffer: u64, size: u64, count: u64, file: u64) -> u64;
    fn fputc(c: i32, file: u64) -> i32;
    fn fgetc(file: u64) -> i32;
    fn ungetc(c: i32, file: u64) -> i32;
    fn _fseeki64(file: u64, offset: i64, origin: i32) -> i32;
    fn _ftelli64(file: u64) -> i64;
    fn setvbuf(file: u64, buffer: u64, mode: i32, size: u64) -> i32;
    fn _lock_file(file: u64) -> ();
    fn _unlock_file(file: u64) -> ();
    // D796: the current locale's LC_CTYPE for `_Getcvt`, and `errno`.
    fn ___lc_codepage_func() -> u32;
    fn ___mb_cur_max_func() -> i32;
    fn ___lc_locale_name_func() -> u64;
    fn _errno() -> u64;
    // D881: `_Locinfo`'s locale switch, `_Getlconv`, the classic
    // `ctype<char>` table, `random_device` and `time_put`.
    fn setlocale(category: i32, locale: u64) -> u64;
    fn localeconv() -> u64;
    fn __pctype_func() -> u64;
    fn rand_s(value: u64) -> i32;
    fn strftime(buffer: u64, max: u64, format: u64, tm: u64) -> u64;
    // D906: locale building, `_Getcoll` and `_Getctype`.
    fn realloc(ptr: u64, size: u64) -> u64;
    fn ___lc_collate_cp_func() -> u32;
    fn _wcsdup(s: u64) -> u64;
    // D911: `_Thrd_start`, and `exp` and `sinh` for the `xmath` helpers.
    fn _beginthreadex(security: u64, stack: u32, start: u64, arg: u64, flags: u32, id: u64) -> u64;
    fn exp(x: f64) -> f64;
    fn sinh(x: f64) -> f64;
}

// D906: `system_category().message()`, and `_Strcoll` and `_Strxfrm` of a
// named locale.
guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn FormatMessageA(flags: u32, source: u64, id: u32, lang: u32, buffer: u64, size: u32, args: u64) -> u32;
    fn LocaleNameToLCID(name: u64, flags: u32) -> u32;
    fn CompareStringA(lcid: u32, flags: u32, s1: u64, n1: i32, s2: u64, n2: i32) -> i32;
    fn LCMapStringA(lcid: u32, flags: u32, src: u64, n: i32, dst: u64, cap: i32) -> i32;
    // D911: the Concurrency runtime's chores on the thread pool, and
    // `_Thrd_hardware_concurrency`.
    fn CreateThreadpoolWork(callback: u64, context: u64, env: u64) -> u64;
    fn SubmitThreadpoolWork(work: u64) -> ();
    fn CloseThreadpoolWork(work: u64) -> ();
    fn GetModuleHandleExW(flags: u32, name: u64, module: u64) -> u32;
    fn FreeLibraryWhenCallbackReturns(instance: u64, module: u64) -> ();
    fn GetLogicalProcessorInformationEx(relation: u32, buffer: u64, length: u64) -> u32;
}

guest_common::imports! { "minwine_vcruntime140", raw_vcruntime140;
    fn _CxxThrowException(object: u64, info: u64) -> ();
    fn __std_exception_copy(from: u64, to: u64) -> ();
    fn __std_exception_destroy(data: u64) -> ();
    // D796: `std::uncaught_exception`.
    fn __uncaught_exception() -> u8;
    // D906: `current_exception`, and the pure virtual slots of
    // `_Facet_base`'s vftable.
    fn __current_exception() -> u64;
    fn _purecall() -> ();
}
