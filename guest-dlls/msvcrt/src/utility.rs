//! msvcrt's utility functions reached by the corpus (D178): `rand`,
//! `srand`, `qsort`, `bsearch`, `clock`, `signal`, `abort`, `_assert` and
//! `_beginthreadex`, over `crt::sort` and kernelbase. msvcrt has no
//! invalid-parameter handler ABI in this subset (D177): a bad argument sets
//! `errno` to `EINVAL` and fails.

use core::cmp::Ordering as Order;
use core::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use nt_types::Ptr;

use crt::sort;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, Ptd, RandState};
use crate::heap;
use crate::imports::{CreateThread, ExitThread, GetLastError, QueryPerformanceCounter, QueryPerformanceFrequency};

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

// ------------------------------------------------------------- sorting

fn swap(a: u64, b: u64, width: u64) {
    let mut tmp = [0u8; 256];
    let mut done = 0;
    while done < width {
        let k = (width - done).min(tmp.len() as u64);
        let t = ptr::addr_of(&mut tmp);
        ptr::copy(t, a + done, k);
        ptr::copy(a + done, b + done, k);
        ptr::copy(b + done, t, k);
        done += k;
    }
}

fn compare(f: u64, a: u64, b: u64) -> Order {
    (ptr::cdecl::call2(f, a, b) as i32).cmp(&0)
}

/// `void qsort(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(const void *, const void *))`
#[unsafe(no_mangle)]
pub extern "C" fn qsort(base: Ptr, number: Ptr, width: Ptr, cmp: Ptr) {
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    if number == 0 {
        return;
    }
    if base == 0 || width == 0 || cmp == 0 || number.checked_mul(width).is_none() {
        errno::set(EINVAL);
        return;
    }
    let at = |i: usize| base + i as u64 * width;
    sort::heapsort(number as usize, |i, j| compare(cmp, at(i), at(j)) == Order::Less, |i, j| swap(at(i), at(j), width));
}

/// `void *bsearch(const void *key, const void *base, size_t number, size_t
/// width, int (__cdecl *compare)(const void *, const void *))`
#[unsafe(no_mangle)]
pub extern "C" fn bsearch(key: Ptr, base: Ptr, number: Ptr, width: Ptr, cmp: Ptr) -> u64 {
    let key = nt_types::wide(key);
    let base = nt_types::wide(base);
    let number = nt_types::wide(number);
    let width = nt_types::wide(width);
    let cmp = nt_types::wide(cmp);
    if number == 0 {
        return 0;
    }
    if key == 0 || base == 0 || width == 0 || cmp == 0 || number.checked_mul(width).is_none() {
        errno::set(EINVAL);
        return 0;
    }
    let at = |i: usize| base + i as u64 * width;
    sort::bsearch(number as usize, |i| compare(cmp, key, at(i))).map_or(0, at)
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

const SIGINT: i32 = 2;
const SIGILL: i32 = 4;
const SIGABRT_COMPAT: i32 = 6;
const SIGFPE: i32 = 8;
const SIGSEGV: i32 = 11;
const SIGTERM: i32 = 15;
const SIGBREAK: i32 = 21;
const SIGABRT: i32 = 22;
const SIG_DFL: u64 = 0;
const SIG_IGN: u64 = 1;
const SIG_ERR: u64 = u64::MAX;
const SIGNALS: [i32; 7] = [SIGINT, SIGILL, SIGFPE, SIGSEGV, SIGTERM, SIGBREAK, SIGABRT];
static HANDLERS: [AtomicU64; 7] = [const { AtomicU64::new(SIG_DFL) }; 7];

fn slot(sig: i32) -> Option<&'static AtomicU64> {
    let sig = if sig == SIGABRT_COMPAT { SIGABRT } else { sig };
    SIGNALS.iter().position(|&s| s == sig).map(|i| &HANDLERS[i])
}

/// `void (*signal(int sig, void (*handler)(int)))(int)`: the previous
/// handler, or `SIG_ERR` with `EINVAL` for an unknown signal. Handlers are
/// recorded; `SIGINT` and `SIGBREAK` are not yet wired to console control
/// events, and faults reach them through no filter yet (D178).
#[unsafe(no_mangle)]
pub extern "C" fn signal(sig: i32, handler: Ptr) -> u64 {
    let handler = nt_types::wide(handler);
    let Some(s) = slot(sig) else {
        errno::set(EINVAL);
        return SIG_ERR;
    };
    if handler == SIG_ERR {
        errno::set(EINVAL);
        return SIG_ERR;
    }
    s.swap(handler, Ordering::AcqRel)
}

/// `void abort(void)`: a `SIGABRT` handler runs first (reset to `SIG_DFL`);
/// then the process ends with exit code 3 and no C termination
/// ("abort", Microsoft Learn).
#[unsafe(no_mangle)]
pub extern "C" fn abort() -> ! {
    let s = &HANDLERS[6];
    let h = s.swap(SIG_DFL, Ordering::AcqRel);
    if h != SIG_DFL && h != SIG_IGN {
        ptr::cdecl::call1(h, SIGABRT as u64);
    }
    crate::exit::_exit(3)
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

nt_types::abi_struct! {
    // Today's offsets (`block`, `block + 8`).
    #[layout(size = 16, x86 = 8, no_padding)]
    /// The start block `_beginthreadex` hands its start routine, which frees
    /// it: a 16-byte heap block (D688 rule 3).
    #[repr(C)]
    struct ThreadStart {
        func: Ptr = 0 | 0,
        arg: Ptr = 8 | 4,
    }
}

extern "system" fn start(block: Ptr) -> u32 {
    let block = nt_types::wide(block);
    let b = GuestPtr::<ThreadStart>::new(block);
    let (func, arg) = (field!(b, ThreadStart.func).read(), field!(b, ThreadStart.arg).read());
    heap::release(block);
    let code = ptr::call1(nt_types::wide(func), nt_types::wide(arg)) as u32;
    ExitThread(code)
}

/// `uintptr_t _beginthreadex(void *security, unsigned stack_size,
/// unsigned (__stdcall *start)(void *), void *arglist, unsigned initflag,
/// unsigned *thrdaddr)`: as ucrtbase's (D104, D178). The thread's
/// per-thread block is msvcrt's FLS block, freed when it ends.
#[unsafe(no_mangle)]
pub extern "C" fn _beginthreadex(
    security: Ptr,
    stack_size: u32,
    func: Ptr,
    arg: Ptr,
    initflag: u32,
    thrdaddr: Ptr,
) -> u64 {
    let security = nt_types::wide(security);
    let func = nt_types::wide(func);
    let arg = nt_types::wide(arg);
    let thrdaddr = nt_types::wide(thrdaddr);
    if func == 0 {
        errno::set(EINVAL);
        return 0;
    }
    let block = heap::alloc(size_of::<ThreadStart>() as u64, false);
    if block == 0 {
        errno::set(errno::ENOMEM);
        return 0;
    }
    let b = GuestPtr::<ThreadStart>::new(block);
    field!(b, ThreadStart.func).write(nt_types::narrow(func));
    field!(b, ThreadStart.arg).write(nt_types::narrow(arg));
    let h = CreateThread(security, u64::from(stack_size), start as *const () as u64, block, initflag, thrdaddr);
    if h == 0 {
        errno::set_os_error(GetLastError());
        heap::release(block);
    }
    h
}
