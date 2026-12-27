//! msvcrt's utility functions (D178, D1329): random numbers, sorting and
//! searching, `clock`, signals, `abort`, `_assert` and threads, over
//! `crt::sort`, crt-text and kernelbase. msvcrt has no invalid-parameter
//! handler ABI in this subset (D177): a bad argument sets `errno` to `EINVAL`
//! and fails.

use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, AtomicI64, Ordering};
use nt_types::Ptr;
use nt_types::abi::{ExceptionPointers, SecurityAttributes};

use crt::sort;
use crt_text::runtime::Runtime;
use crt_text::search::{
    Compare, CompareWith, bsearch_in, bsearch_s_in, lfind_in, lfind_s_in, lsearch_in, lsearch_s_in, qsort_in,
    qsort_s_in,
};
use crt_text::signal::{EXCEPTION_CONTINUE_SEARCH, Handler, raise_abort_in, raise_in, seh_filter_exe_in, signal_in};
use crt_text::thread::{Start, StartEx, beginthread_in, beginthreadex_in, end_thread};
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::{self, FnPtr, GuestPtr};

use crate::errno::{self, Ptd, RandState};
use crate::imports::{QueryPerformanceCounter, QueryPerformanceFrequency, RaiseException};
use crate::text::{Msvcrt, Vc};

// ------------------------------------------------------------- rand

/// `int rand(void)`: 0 to 0x7FFF, per thread; a thread starts at seed 1.
#[unsafe(no_mangle)]
pub extern "C" fn rand() -> i32 {
    let slot = field!(errno::ptd(), Ptd.rand);
    // The block is zeroed: 0 stands for the initial seed 1.
    let state = match field!(slot, RandState.seeded).read() {
        0 => 1,
        _ => field!(slot, RandState.state).read(),
    };
    let (next, r) = sort::rand_step(state);
    field!(slot, RandState.state).write(next);
    field!(slot, RandState.seeded).write(1);
    r
}

/// `void srand(unsigned seed)`
#[unsafe(no_mangle)]
pub extern "C" fn srand(seed: u32) {
    let slot = field!(errno::ptd(), Ptd.rand);
    field!(slot, RandState.state).write(seed);
    field!(slot, RandState.seeded).write(1);
}

// ------------------------------------------------------------- sorting and searching

text! {
    qsort => qsort_in(base: GuestPtr<c_void>, number: usize, width: usize, compare: FnPtr<Compare>);
    qsort_s => qsort_s_in(base: GuestPtr<c_void>, number: usize, width: usize, compare: FnPtr<CompareWith>, context: GuestPtr<c_void>);
    bsearch => bsearch_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: usize, width: usize, compare: FnPtr<Compare>) -> GuestPtr<c_void>;
    bsearch_s => bsearch_s_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: usize, width: usize, compare: FnPtr<CompareWith>, context: GuestPtr<c_void>) -> GuestPtr<c_void>;
    _lfind => lfind_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: GuestPtr<u32>, width: u32, compare: FnPtr<Compare>) -> GuestPtr<c_void>;
    _lfind_s => lfind_s_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: GuestPtr<u32>, width: usize, compare: FnPtr<CompareWith>, context: GuestPtr<c_void>) -> GuestPtr<c_void>;
    _lsearch => lsearch_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: GuestPtr<u32>, width: u32, compare: FnPtr<Compare>) -> GuestPtr<c_void>;
    _lsearch_s => lsearch_s_in(key: GuestPtr<c_void>, base: GuestPtr<c_void>, number: GuestPtr<u32>, width: usize, compare: FnPtr<CompareWith>, context: GuestPtr<c_void>) -> GuestPtr<c_void>;
}

// ------------------------------------------------------------- clock

/// The performance counter when msvcrt was attached.
static START: AtomicI64 = AtomicI64::new(0);

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    let mut now = 0i64;
    QueryPerformanceCounter(ptr::addr_of(&mut now));
    START.store(now, Ordering::Relaxed);
}

/// `clock_t clock(void)`: the wall-clock time since the CRT started, in
/// `CLOCKS_PER_SEC` (1000) units; -1 when it is not available ("clock",
/// Microsoft Learn).
#[unsafe(no_mangle)]
pub extern "C" fn clock() -> i32 {
    let (mut now, mut freq) = (0i64, 0i64);
    if QueryPerformanceCounter(ptr::addr_of(&mut now)) == 0
        || QueryPerformanceFrequency(ptr::addr_of(&mut freq)) == 0
        || freq <= 0
    {
        return -1;
    }
    let ticks = i128::from(now - START.load(Ordering::Relaxed));
    let ms = ticks * 1000 / i128::from(freq);
    if ms > i128::from(i32::MAX) { -1 } else { ms as i32 }
}

// ------------------------------------------------------------- signals and abort

text! {
    // Handlers are recorded; `SIGINT` and `SIGBREAK` are not yet wired to
    // console control events (D178).
    signal => signal_in(sig: i32, handler: Handler) -> Handler;
    raise => raise_in(sig: i32) -> i32;
}

/// `int _XcptFilter(unsigned long code, struct _EXCEPTION_POINTERS *info)`:
/// the startup code's filter around `main` (Learn, "_XcptFilter"), over
/// msvcrt's own handlers: see [`seh_filter_exe_in`].
#[unsafe(no_mangle)]
pub extern "C" fn _XcptFilter(code: u32, info: GuestPtr<ExceptionPointers>) -> i32 {
    seh_filter_exe_in(Vc, code, info)
}

/// `int __CppXcptFilter(unsigned long code, struct _EXCEPTION_POINTERS
/// *info)`: [`_XcptFilter`] for a C++ exception, which has no signal; the
/// search goes on for every other (undocumented, inferred).
#[unsafe(no_mangle)]
pub extern "C" fn __CppXcptFilter(code: u32, info: GuestPtr<ExceptionPointers>) -> i32 {
    const CXX_EXCEPTION: u32 = 0xe06d_7363;
    if code == CXX_EXCEPTION { _XcptFilter(code, info) } else { EXCEPTION_CONTINUE_SEARCH }
}

/// `void **__pxcptinfoptrs(void)`: where `_pxcptinfoptrs` is, the
/// `EXCEPTION_POINTERS` while a signal handler runs for an exception (Learn,
/// "signal").
#[unsafe(no_mangle)]
pub extern "C" fn __pxcptinfoptrs() -> GuestPtr<GuestPtr<ExceptionPointers>> {
    Vc.exception_pointers()
}

/// `void abort(void)`: a `SIGABRT` handler runs first (reset to `SIG_DFL`);
/// then the process ends with exit code 3 and no C termination
/// ("abort", Microsoft Learn).
#[unsafe(no_mangle)]
pub extern "C" fn abort() -> ! {
    raise_abort_in(Vc);
    crate::exit::_exit(3)
}

const STATUS_NOT_IMPLEMENTED: u32 = 0xc000_0002;
const EXCEPTION_NONCONTINUABLE: u32 = 1;

/// `int _purecall(void)`: a pure virtual function was called (Learn,
/// "_purecall"). The program ends with `STATUS_NOT_IMPLEMENTED` (native run
/// 52106714478, both widths); that it is an exception nobody handles is inferred
/// (D1418).
#[unsafe(no_mangle)]
pub extern "C" fn _purecall() -> i32 {
    RaiseException(STATUS_NOT_IMPLEMENTED, EXCEPTION_NONCONTINUABLE, 0, 0);
    abort()
}

/// `_set_error_mode`'s mode; 0, `_OUT_TO_DEFAULT`, at first.
static ERROR_MODE: AtomicI32 = AtomicI32::new(0);

/// `int _set_error_mode(int mode)` (Learn, "_set_error_mode"): where the
/// runtime reports a fatal error, `_OUT_TO_DEFAULT` to `_OUT_TO_MSGBOX`; the
/// previous mode, or the current one for `_REPORT_ERRMODE` (3). Any other is
/// -1 with `EINVAL`. `_assert` writes to stderr in every mode.
#[unsafe(no_mangle)]
pub extern "C" fn _set_error_mode(mode: i32) -> i32 {
    match mode {
        0..=2 => ERROR_MODE.swap(mode, Ordering::Relaxed),
        3 => ERROR_MODE.load(Ordering::Relaxed),
        _ => crt_text::invalid::fail_in(Vc, -1),
    }
}

/// `void _assert(const char *message, const char *file, unsigned line)`:
/// "Assertion failed: message, file file, line line" on stderr, then
/// `abort` ("_assert, _wassert", Microsoft Learn).
#[unsafe(no_mangle)]
pub extern "C" fn _assert(message: Ptr, file: Ptr, line: u32) -> ! {
    let message = nt_types::wide(message);
    let file = nt_types::wide(file);
    let err = crate::stdio::stderr();
    crate::stdio::with(err, (), |s| {
        let put = |t: &[u8]| {
            s.write(t.as_ptr() as u64, t.len() as u64);
        };
        put(b"Assertion failed: ");
        if message != 0 {
            s.write(message, ptr::strlen(message) as u64);
        }
        put(b", file ");
        if file != 0 {
            s.write(file, ptr::strlen(file) as u64);
        }
        put(b", line ");
        let mut digits = [0u8; 10];
        let mut i = digits.len();
        let mut v = line;
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        put(&digits[i..]);
        put(b"\n");
        s.flush();
    });
    abort()
}

// ------------------------------------------------------------- threads

/// `uintptr_t _beginthreadex(void *security, unsigned stack_size,
/// unsigned (__stdcall *start)(void *), void *arglist, unsigned initflag,
/// unsigned *thrdaddr)`: as ucrtbase's (D104, D178). The thread's
/// per-thread block is msvcrt's FLS block, freed when it ends.
#[unsafe(no_mangle)]
pub extern "C" fn _beginthreadex(
    security: GuestPtr<SecurityAttributes>,
    stack_size: u32,
    func: FnPtr<StartEx>,
    arg: GuestPtr<c_void>,
    initflag: u32,
    thrdaddr: GuestPtr<u32>,
) -> Handle {
    beginthreadex_in(Vc, security, stack_size, func, arg, initflag, thrdaddr)
}

/// `uintptr_t _beginthread(void (__cdecl *start)(void *), unsigned
/// stack_size, void *arglist)`: the thread's handle, which closes when the
/// thread ends, or -1 with `errno` set.
#[unsafe(no_mangle)]
pub extern "C" fn _beginthread(func: FnPtr<Start>, stack_size: u32, arg: GuestPtr<c_void>) -> Handle {
    beginthread_in(Vc, func, stack_size, arg)
}

/// `void _endthread(void)`: the handle of a thread `_beginthread` made is
/// closed first.
#[unsafe(no_mangle)]
pub extern "C" fn _endthread() -> ! {
    end_thread::<Msvcrt>(0, true)
}

/// `void _endthreadex(unsigned retval)`: closes no handle (Learn, "_endthread,
/// _endthreadex"). A native run shows ucrtbase's closing a `_beginthread`
/// thread's (D891); msvcrt's is unobserved, so it follows Learn.
#[unsafe(no_mangle)]
pub extern "C" fn _endthreadex(code: u32) -> ! {
    end_thread::<Msvcrt>(code, false)
}
