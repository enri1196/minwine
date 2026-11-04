//! Functions imported from our ntdll.dll, ucrtbase.dll and vcruntime140.dll
//! (D103, D166, D169),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name: the
//! arguments are integers and guest pointers. On a host `cargo check`
//! there is nothing to link, so the wrappers fail fast there.

macro_rules! imports {
    ($lib:literal, $raw:ident; $( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty; )*) => {
        #[cfg(windows)]
        mod $raw {
            #[link(name = $lib, kind = "dylib")]
            unsafe extern "system" {
                $( pub fn $name($($arg: $ty),*) -> $ret; )*
            }
        }
        $(
            #[allow(clippy::too_many_arguments, clippy::unused_unit)]
            pub fn $name($($arg: $ty),*) -> $ret {
                #[cfg(windows)]
                {
                    // SAFETY: an export of our own DLL with this exact
                    // signature (see its source); every argument is a
                    // plain integer or a guest pointer passed through.
                    unsafe { $raw::$name($($arg),*) }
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

imports! { "minwine_ntdll", raw_ntdll;
    fn RtlInitializeCriticalSection(cs: u64) -> u32;
    fn RtlEnterCriticalSection(cs: u64) -> u32;
    fn RtlLeaveCriticalSection(cs: u64) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
    fn NtWaitForSingleObject(handle: u64, alertable: u64, timeout: u64) -> u32;
    fn NtQueryInformationThread(handle: u64, class: u32, info: u64, len: u32, ret: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
}

// ucrtbase's are `extern "C"`, which is the same convention on x64.
imports! { "minwine_ucrtbase", raw_ucrtbase;
    fn malloc(size: u64) -> u64;
    fn free(ptr: u64) -> ();
    fn __acrt_iob_func(index: u32) -> u64;
    fn fopen(path: u64, mode: u64) -> u64;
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
}

imports! { "minwine_vcruntime140", raw_vcruntime140;
    fn _CxxThrowException(object: u64, info: u64) -> ();
    fn __std_exception_copy(from: u64, to: u64) -> ();
    fn __std_exception_destroy(data: u64) -> ();
}
