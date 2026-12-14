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
}

guest_common::imports! { "minwine_vcruntime140", raw_vcruntime140;
    fn _CxxThrowException(object: u64, info: u64) -> ();
    fn __std_exception_copy(from: u64, to: u64) -> ();
    fn __std_exception_destroy(data: u64) -> ();
    // D796: `std::uncaught_exception`.
    fn __uncaught_exception() -> u8;
}
