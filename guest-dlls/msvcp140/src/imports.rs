//! Functions imported from our ntdll.dll, ucrtbase.dll and vcruntime140.dll
//! (D103, D166, D169),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name: the
//! arguments are integers and guest pointers. On a host `cargo check`
//! there is nothing to link, so the wrappers fail fast there.

use nt_types::Ptr;

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlInitializeCriticalSection(cs: Ptr) -> u32;
    fn RtlEnterCriticalSection(cs: Ptr) -> u32;
    fn RtlLeaveCriticalSection(cs: Ptr) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn NtWaitForSingleObject(handle: SPtr, alertable: SPtr, timeout: Ptr) -> u32;
    fn NtQueryInformationThread(handle: SPtr, class: u32, info: Ptr, len: u32, ret: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn RtlTryAcquireSRWLockExclusive(lock: Ptr) -> u8;
    fn RtlSleepConditionVariableSRW(cv: Ptr, lock: Ptr, timeout: Ptr, flags: u32) -> u32;
    fn RtlWakeConditionVariable(cv: Ptr) -> ();
    fn RtlWakeAllConditionVariable(cv: Ptr) -> ();
    fn RtlQueryPerformanceCounter(counter: Ptr) -> u8;
    fn RtlQueryPerformanceFrequency(frequency: Ptr) -> u8;
    fn RtlGetSystemTimePrecise() -> i64;
    fn NtYieldExecution() -> u32;
    fn NtDelayExecution(alertable: u8, interval: Ptr) -> u32;
    // D906: exception_ptr's image bases and rethrow, `_Execute_once`,
    // `_XGetLastError`.
    fn RtlPcToFileHeader(pc: Ptr, base: Ptr) -> Ptr;
    fn RtlRaiseException(record: Ptr) -> ();
    fn RtlRunOnceExecuteOnce(once: Ptr, init: Ptr, param: Ptr, context: Ptr) -> u32;
    fn RtlGetLastWin32Error() -> u32;
}

// Before ucrtbase, which has functions of these names too (D913): the first
// library given to the linker with a name gets the import, and the state behind
// these is vcruntime140's, whose frame handler programs use.
guest_common::imports! { "minwine_vcruntime140", raw_throw;
    fn _CxxThrowException(object: Ptr, info: Ptr) -> ();
}

guest_common::imports! { cdecl "minwine_vcruntime140", raw_vcruntime140;
    fn __std_exception_copy(from: Ptr, to: Ptr) -> ();
    fn __std_exception_destroy(data: Ptr) -> ();
    // D796: `std::uncaught_exception`.
    fn __uncaught_exception() -> u8;
    // D906: `current_exception`, and the pure virtual slots of
    // `_Facet_base`'s vftable.
    fn __current_exception() -> Ptr;
    fn _purecall() -> ();
}

guest_common::imports! { cdecl "minwine_ucrtbase", raw_ucrtbase;
    fn malloc(size: Ptr) -> Ptr;
    fn free(ptr: Ptr) -> ();
    fn __acrt_iob_func(index: u32) -> Ptr;
    fn fopen(path: Ptr, mode: Ptr) -> Ptr;
    fn _wfsopen(path: Ptr, mode: Ptr, shflag: i32) -> Ptr;
    fn fclose(file: Ptr) -> i32;
    fn fflush(file: Ptr) -> i32;
    fn fwrite(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> Ptr;
    fn fread(buffer: Ptr, size: Ptr, count: Ptr, file: Ptr) -> Ptr;
    fn fputc(c: i32, file: Ptr) -> i32;
    fn fgetc(file: Ptr) -> i32;
    fn ungetc(c: i32, file: Ptr) -> i32;
    fn _fseeki64(file: Ptr, offset: i64, origin: i32) -> i32;
    fn _ftelli64(file: Ptr) -> i64;
    fn setvbuf(file: Ptr, buffer: Ptr, mode: i32, size: Ptr) -> i32;
    fn _lock_file(file: Ptr) -> ();
    fn _unlock_file(file: Ptr) -> ();
    // D796: the current locale's LC_CTYPE for `_Getcvt`, and `errno`.
    fn ___lc_codepage_func() -> u32;
    fn ___mb_cur_max_func() -> i32;
    fn ___lc_locale_name_func() -> Ptr;
    fn _errno() -> Ptr;
    // D881: `_Locinfo`'s locale switch, `_Getlconv`, the classic
    // `ctype<char>` table, `random_device` and `time_put`.
    fn setlocale(category: i32, locale: Ptr) -> Ptr;
    fn localeconv() -> Ptr;
    fn __pctype_func() -> Ptr;
    fn rand_s(value: Ptr) -> i32;
    fn strftime(buffer: Ptr, max: Ptr, format: Ptr, tm: Ptr) -> Ptr;
    // D906: locale building, `_Getcoll` and `_Getctype`.
    fn realloc(ptr: Ptr, size: Ptr) -> Ptr;
    fn ___lc_collate_cp_func() -> u32;
    fn _wcsdup(s: Ptr) -> Ptr;
    // D911: `_Thrd_start`, and `exp` and `sinh` for the `xmath` helpers.
    fn _beginthreadex(security: Ptr, stack: u32, start: Ptr, arg: Ptr, flags: u32, id: Ptr) -> Ptr;
    fn exp(x: f64) -> f64;
    fn sinh(x: f64) -> f64;
}

// D906: `system_category().message()`, and `_Strcoll` and `_Strxfrm` of a
// named locale.
guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn FormatMessageA(flags: u32, source: Ptr, id: u32, lang: u32, buffer: Ptr, size: u32, args: Ptr) -> u32;
    fn LocaleNameToLCID(name: Ptr, flags: u32) -> u32;
    fn CompareStringA(lcid: u32, flags: u32, s1: Ptr, n1: i32, s2: Ptr, n2: i32) -> i32;
    fn LCMapStringA(lcid: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32;
    // D911: the Concurrency runtime's chores on the thread pool, and
    // `_Thrd_hardware_concurrency`.
    fn CreateThreadpoolWork(callback: Ptr, context: Ptr, env: Ptr) -> Ptr;
    fn SubmitThreadpoolWork(work: Ptr) -> ();
    fn CloseThreadpoolWork(work: Ptr) -> ();
    fn GetModuleHandleExW(flags: u32, name: Ptr, module: Ptr) -> u32;
    fn FreeLibraryWhenCallbackReturns(instance: Ptr, module: Ptr) -> ();
    fn GetLogicalProcessorInformationEx(relation: u32, buffer: Ptr, length: Ptr) -> u32;
}
