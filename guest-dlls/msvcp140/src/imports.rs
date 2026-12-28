//! Functions imported from our ntdll.dll, ucrtbase.dll and vcruntime140.dll
//! (D103, D166, D169),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name, whose
//! arguments say what they point at (D1349). On a host `cargo check` there is
//! nothing to link, so the wrappers fail fast there.

use nt_types::Ptr;

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlInitializeCriticalSection(cs: Ptr) -> u32;
    fn RtlEnterCriticalSection(cs: Ptr) -> u32;
    fn RtlLeaveCriticalSection(cs: Ptr) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: (crate::ptr::GuestPtr<crate::layout::SrwLock>)) -> ();
    fn RtlReleaseSRWLockExclusive(lock: (crate::ptr::GuestPtr<crate::layout::SrwLock>)) -> ();
    fn NtWaitForSingleObject(handle: (guest_common::handle::Handle), alertable: u8, timeout: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn NtQueryInformationThread(
        handle: (guest_common::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<nt_types::abi::ThreadBasicInformation>), len: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtClose(handle: (guest_common::handle::Handle)) -> u32;
    fn RtlTryAcquireSRWLockExclusive(lock: (crate::ptr::GuestPtr<crate::layout::SrwLock>)) -> u8;
    fn RtlSleepConditionVariableSRW(cv: (crate::ptr::GuestPtr<crate::layout::ConditionVariable>), lock: (crate::ptr::GuestPtr<crate::layout::SrwLock>), timeout: (crate::ptr::GuestPtr<i64>), flags: u32) -> u32;
    fn RtlWakeConditionVariable(cv: (crate::ptr::GuestPtr<crate::layout::ConditionVariable>)) -> ();
    fn RtlWakeAllConditionVariable(cv: (crate::ptr::GuestPtr<crate::layout::ConditionVariable>)) -> ();
    fn RtlQueryPerformanceCounter(counter: (crate::ptr::GuestPtr<i64>)) -> u8;
    fn RtlQueryPerformanceFrequency(frequency: (crate::ptr::GuestPtr<i64>)) -> u8;
    fn RtlGetSystemTimePrecise() -> i64;
    fn NtYieldExecution() -> u32;
    fn NtDelayExecution(alertable: u8, interval: (crate::ptr::GuestPtr<i64>)) -> u32;
    // D906: exception_ptr's image bases and rethrow, `_Execute_once`,
    // `_XGetLastError`.
    fn RtlPcToFileHeader(pc: Ptr, base: (crate::ptr::GuestPtr<Ptr>)) -> Ptr;
    fn RtlRaiseException(record: (crate::ptr::GuestPtr<nt_types::abi::ExceptionRecord>)) -> ();
    fn RtlRunOnceExecuteOnce(
        once: (crate::ptr::GuestPtr<crate::layout::RunOnce>), init: (crate::ptr::Function<crate::layout::InitOnce>),
        param: (crate::ptr::GuestPtr<core::ffi::c_void>), context: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<core::ffi::c_void>>),
    ) -> u32;
    fn RtlGetLastWin32Error() -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

// Before ucrtbase, which has functions of these names too (D913): the first
// library given to the linker with a name gets the import, and the state behind
// these is vcruntime140's, whose frame handler programs use.
guest_common::imports! { "minwine_vcruntime140", raw_throw;
    fn _CxxThrowException(object: (crate::ptr::GuestPtr<core::ffi::c_void>), info: (crate::ptr::GuestPtr<crt::abi::ThrowInfo>)) -> ();
}

guest_common::imports! { cdecl "minwine_vcruntime140", raw_vcruntime140;
    fn __std_exception_copy(from: (crate::ptr::GuestPtr<crt::abi::StdExceptionData>), to: (crate::ptr::GuestPtr<crt::abi::StdExceptionData>)) -> ();
    fn __std_exception_destroy(data: (crate::ptr::GuestPtr<crt::abi::StdExceptionData>)) -> ();
    // D796: `std::uncaught_exception`.
    fn __uncaught_exception() -> u8;
    // D906: `current_exception`, and the pure virtual slots of
    // `_Facet_base`'s vftable.
    fn __current_exception() -> crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::ExceptionRecord>>;
    fn _purecall() -> ();
}

guest_common::imports! { cdecl "minwine_ucrtbase", raw_ucrtbase;
    fn malloc(size: usize) -> crate::ptr::GuestPtr<core::ffi::c_void>;
    fn free(ptr: (crate::ptr::GuestPtr<core::ffi::c_void>)) -> ();
    fn __acrt_iob_func(index: u32) -> crate::ptr::GuestPtr<crate::layout::File>;
    fn fopen(path: (crate::ptr::GuestPtr<u8>), mode: (crate::ptr::GuestPtr<u8>)) -> crate::ptr::GuestPtr<crate::layout::File>;
    fn _wfsopen(path: (crate::ptr::GuestPtr<u16>), mode: (crate::ptr::GuestPtr<u16>), shflag: i32) -> crate::ptr::GuestPtr<crate::layout::File>;
    fn fclose(file: (crate::ptr::GuestPtr<crate::layout::File>)) -> i32;
    fn fflush(file: (crate::ptr::GuestPtr<crate::layout::File>)) -> i32;
    fn fwrite(buffer: (crate::ptr::GuestPtr<u8>), size: usize, count: usize, file: (crate::ptr::GuestPtr<crate::layout::File>)) -> usize;
    fn fread(buffer: (crate::ptr::GuestPtr<u8>), size: usize, count: usize, file: (crate::ptr::GuestPtr<crate::layout::File>)) -> usize;
    fn fputc(c: i32, file: (crate::ptr::GuestPtr<crate::layout::File>)) -> i32;
    fn fgetc(file: (crate::ptr::GuestPtr<crate::layout::File>)) -> i32;
    fn ungetc(c: i32, file: (crate::ptr::GuestPtr<crate::layout::File>)) -> i32;
    fn _fseeki64(file: (crate::ptr::GuestPtr<crate::layout::File>), offset: i64, origin: i32) -> i32;
    fn _ftelli64(file: (crate::ptr::GuestPtr<crate::layout::File>)) -> i64;
    fn setvbuf(file: (crate::ptr::GuestPtr<crate::layout::File>), buffer: (crate::ptr::GuestPtr<u8>), mode: i32, size: usize) -> i32;
    fn _lock_file(file: (crate::ptr::GuestPtr<crate::layout::File>)) -> ();
    fn _unlock_file(file: (crate::ptr::GuestPtr<crate::layout::File>)) -> ();
    // D796: the current locale's LC_CTYPE for `_Getcvt`, and `errno`.
    fn ___lc_codepage_func() -> u32;
    fn ___mb_cur_max_func() -> i32;
    fn ___lc_locale_name_func() -> crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>;
    fn _errno() -> crate::ptr::GuestPtr<i32>;
    // D881: `_Locinfo`'s locale switch, `_Getlconv`, the classic
    // `ctype<char>` table, `random_device` and `time_put`.
    fn setlocale(category: i32, locale: (crate::ptr::GuestPtr<u8>)) -> crate::ptr::GuestPtr<u8>;
    fn localeconv() -> crate::ptr::GuestPtr<crate::layout::Lconv>;
    fn __pctype_func() -> crate::ptr::GuestPtr<u16>;
    fn rand_s(value: (crate::ptr::GuestPtr<u32>)) -> i32;
    fn strftime(buffer: (crate::ptr::GuestPtr<u8>), max: usize, format: (crate::ptr::GuestPtr<u8>), tm: (crate::ptr::GuestPtr<crt::calendar::Tm>)) -> usize;
    // D906: locale building, `_Getcoll` and `_Getctype`.
    fn realloc(ptr: (crate::ptr::GuestPtr<core::ffi::c_void>), size: usize) -> crate::ptr::GuestPtr<core::ffi::c_void>;
    fn ___lc_collate_cp_func() -> u32;
    fn _wcsdup(s: (crate::ptr::GuestPtr<u16>)) -> crate::ptr::GuestPtr<u16>;
    // D911: `_Thrd_start`, and `exp` and `sinh` for the `xmath` helpers.
    fn _beginthreadex(
        security: (crate::ptr::GuestPtr<core::ffi::c_void>), stack: u32, start: (crate::ptr::Function<crate::layout::ThreadStart>), arg: (crate::ptr::GuestPtr<core::ffi::c_void>),
        flags: u32, id: (crate::ptr::GuestPtr<u32>),
    ) -> guest_common::handle::Handle;
    fn exp(x: f64) -> f64;
    fn sinh(x: f64) -> f64;
}

// D906: `system_category().message()`, and `_Strcoll` and `_Strxfrm` of a
// named locale.
guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn FormatMessageA(
        flags: u32, source: (crate::ptr::GuestPtr<core::ffi::c_void>), id: u32, lang: u32, buffer: (crate::ptr::GuestPtr<u8>), size: u32, args: (crate::ptr::GuestPtr<core::ffi::c_void>),
    ) -> u32;
    fn LocaleNameToLCID(name: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn CompareStringA(lcid: u32, flags: u32, s1: (crate::ptr::GuestPtr<u8>), n1: i32, s2: (crate::ptr::GuestPtr<u8>), n2: i32) -> i32;
    fn LCMapStringA(lcid: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), n: i32, dst: (crate::ptr::GuestPtr<u8>), cap: i32) -> i32;
    // D911: the Concurrency runtime's chores on the thread pool, and
    // `_Thrd_hardware_concurrency`.
    fn CreateThreadpoolWork(
        callback: (crate::ptr::Function<crate::ppl::WorkCallback>), context: (crate::ptr::GuestPtr<crate::layout::ThreadpoolChore>),
        env: (crate::ptr::GuestPtr<core::ffi::c_void>),
    ) -> crate::ptr::GuestPtr<crate::layout::TpWork>;
    fn SubmitThreadpoolWork(work: (crate::ptr::GuestPtr<crate::layout::TpWork>)) -> ();
    fn CloseThreadpoolWork(work: (crate::ptr::GuestPtr<crate::layout::TpWork>)) -> ();
    fn GetModuleHandleExW(
        flags: u32, address: Ptr, module: (crate::ptr::GuestPtr<guest_common::handle::HModule>),
    ) -> u32;
    fn FreeLibraryWhenCallbackReturns(
        instance: (crate::ptr::GuestPtr<crate::layout::TpInstance>), module: (guest_common::handle::HModule),
    ) -> ();
    fn GetLogicalProcessorInformationEx(relation: u32, buffer: (crate::ptr::GuestPtr<core::ffi::c_void>), length: (crate::ptr::GuestPtr<u32>)) -> u32;
}
