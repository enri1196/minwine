//! The thread pool's Win32 face (M6, D75). The pool is ntdll's (`Tp*`):
//! the functions whose signatures match are forwarders (`exports.def`);
//! these wrap the rest, turning statuses into the last error, and build
//! `QueueUserWorkItem` and `RegisterWaitForSingleObject` on the pool.

use guest_common::pool::TP_IO_WIN32_CALLBACK;
use guest_common::ptr::{addr_of, call1, call2, call6, read_u32, read_u64, write_u64};

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, TRUE, err};
use crate::imports;

/// A pointer for an `NTSTATUS` and its object: the object, or NULL with
/// the last error set.
fn object(s: u32, o: u64) -> u64 {
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    o
}

/// `PTP_POOL CreateThreadpool(PVOID reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpool(reserved: u64) -> u64 {
    let mut p = 0u64;
    object(imports::TpAllocPool(addr_of(&mut p), reserved), p)
}

/// `BOOL SetThreadpoolThreadMinimum(PTP_POOL ptpp, DWORD cthrdMic)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadpoolThreadMinimum(p: u64, min: u32) -> u32 {
    base::bool_of(imports::TpSetPoolMinThreads(p, min))
}

/// `BOOL SetThreadpoolStackInformation(PTP_POOL ptpp, PTP_POOL_STACK_INFORMATION ptpsi)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadpoolStackInformation(p: u64, info: u64) -> u32 {
    base::bool_of(imports::TpSetPoolStackInformation(p, info))
}

/// `BOOL QueryThreadpoolStackInformation(PTP_POOL ptpp, PTP_POOL_STACK_INFORMATION ptpsi)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryThreadpoolStackInformation(p: u64, info: u64) -> u32 {
    base::bool_of(imports::TpQueryPoolStackInformation(p, info))
}

/// `PTP_WORK CreateThreadpoolWork(PTP_WORK_CALLBACK pfnwk, PVOID pv, PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolWork(callback: u64, context: u64, env: u64) -> u64 {
    let mut o = 0u64;
    object(imports::TpAllocWork(addr_of(&mut o), callback, context, env), o)
}

/// `PTP_TIMER CreateThreadpoolTimer(PTP_TIMER_CALLBACK pfnti, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolTimer(callback: u64, context: u64, env: u64) -> u64 {
    let mut o = 0u64;
    object(imports::TpAllocTimer(addr_of(&mut o), callback, context, env), o)
}

/// `PTP_WAIT CreateThreadpoolWait(PTP_WAIT_CALLBACK pfnwa, PVOID pv, PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolWait(callback: u64, context: u64, env: u64) -> u64 {
    let mut o = 0u64;
    object(imports::TpAllocWait(addr_of(&mut o), callback, context, env), o)
}

/// The native I/O callback kernelbase gives ntdll (D268): it calls the
/// application's `IoCompletionCallback(Instance, Context, Overlapped,
/// IoResult, NumberOfBytesTransferred, Io)`, stored in the object's reserved
/// word, with the status as a system error code (NO_ERROR on success).
extern "system" fn io_callback(instance: u64, context: u64, overlapped: u64, iosb: u64, io: u64) {
    let status = read_u32(iosb);
    let result = if status == 0 { 0 } else { imports::RtlNtStatusToDosError(status) };
    let callback = read_u64(io + TP_IO_WIN32_CALLBACK);
    call6(callback, instance, context, overlapped, result as u64, read_u64(iosb + 8), io);
}

/// `PTP_IO CreateThreadpoolIo(HANDLE fl, PTP_WIN32_IO_CALLBACK pfnio, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`: the file is associated with the thread pool's port.
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolIo(file: u64, callback: u64, context: u64, env: u64) -> u64 {
    if callback == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let mut o = 0u64;
    let s = imports::TpAllocIoCompletion(addr_of(&mut o), file, io_callback as *const () as u64, context, env);
    let o = object(s, o);
    if o != 0 {
        write_u64(o + TP_IO_WIN32_CALLBACK, callback);
    }
    o
}

/// `PTP_CLEANUP_GROUP CreateThreadpoolCleanupGroup(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolCleanupGroup() -> u64 {
    let mut g = 0u64;
    object(imports::TpAllocCleanupGroup(addr_of(&mut g)), g)
}

/// `BOOL TrySubmitThreadpoolCallback(PTP_SIMPLE_CALLBACK pfns, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn TrySubmitThreadpoolCallback(callback: u64, context: u64, env: u64) -> u32 {
    base::bool_of(imports::TpSimpleTryPost(callback, context, env))
}

/// `BOOL CallbackMayRunLong(PTP_CALLBACK_INSTANCE pci)`
#[unsafe(no_mangle)]
pub extern "system" fn CallbackMayRunLong(instance: u64) -> u32 {
    base::bool_of(imports::TpCallbackMayRunLong(instance))
}

// ------------------------------------------------------------ the legacy pool

/// The simple callback behind `QueueUserWorkItem`: `Function(Context)`,
/// then the closure ([function, context] on the process heap) goes.
extern "system" fn work_item(_instance: u64, c: u64) {
    let (f, ctx) = (read_u64(c), read_u64(c + 8));
    base::free(c);
    call1(f, ctx);
}

/// `BOOL QueueUserWorkItem(LPTHREAD_START_ROUTINE Function, PVOID Context, ULONG Flags)`: on
/// the default pool; the flags are hints.
#[unsafe(no_mangle)]
pub extern "system" fn QueueUserWorkItem(f: u64, ctx: u64, _flags: u32) -> u32 {
    let c = base::alloc(16);
    if c == 0 {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    }
    write_u64(c, f);
    write_u64(c + 8, ctx);
    let s = imports::TpSimpleTryPost(work_item as *const () as u64, c, 0);
    if s != 0 {
        base::free(c);
        base::nt_error(s);
        return FALSE;
    }
    TRUE
}

/// `WT_EXECUTEONLYONCE`.
const WT_EXECUTEONLYONCE: u64 = 0x8;
const WAIT_TIMEOUT: u64 = 258;

/// A registered wait, on the process heap: the callback, its context,
/// the flags, the pool wait, the handle, the timeout (ms), the thread
/// running its callback (0 when none) and whether that callback frees the
/// registration when it returns. It is the wait handle
/// `RegisterWaitForSingleObject` returns.
mod reg {
    pub const CALLBACK: u64 = 0;
    pub const CONTEXT: u64 = 8;
    pub const FLAGS: u64 = 16;
    pub const WAIT: u64 = 24;
    pub const HANDLE: u64 = 32;
    pub const MS: u64 = 40;
    pub const RUNNING: u64 = 48;
    pub const FREE_AFTER: u64 = 56;
    pub const SIZE: u64 = 64;
}

fn thread_id() -> u64 {
    crate::process::GetCurrentThreadId() as u64
}

/// Arm a registered wait's pool wait again.
fn arm(r: u64) {
    let ms = read_u64(r + reg::MS) as u32;
    let mut li = -(ms as i64) * 10_000;
    let t = if ms == u32::MAX { 0 } else { addr_of(&mut li) };
    imports::TpSetWait(read_u64(r + reg::WAIT), read_u64(r + reg::HANDLE), t);
}

/// The pool callback behind a registered wait: `Callback(Context, TimedOut)`, then the wait
/// is armed again unless it runs once.
extern "system" fn wait_item(_instance: u64, r: u64, _wait: u64, result: u64) {
    write_u64(r + reg::RUNNING, thread_id());
    call2(read_u64(r + reg::CALLBACK), read_u64(r + reg::CONTEXT), (result == WAIT_TIMEOUT) as u64);
    write_u64(r + reg::RUNNING, 0);
    if read_u64(r + reg::FREE_AFTER) != 0 {
        // Unregistered from inside the callback.
        base::free(r);
    } else if read_u64(r + reg::FLAGS) & WT_EXECUTEONLYONCE == 0 {
        arm(r);
    }
}

/// `BOOL RegisterWaitForSingleObject(PHANDLE phNewWaitObject, HANDLE hObject,
/// WAITORTIMERCALLBACK Callback, PVOID Context, ULONG dwMilliseconds, ULONG dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RegisterWaitForSingleObject(
    out: u64,
    h: u64,
    callback: u64,
    ctx: u64,
    ms: u32,
    flags: u32,
) -> u32 {
    if out == 0 || callback == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let r = imports::RtlAllocateHeap(base::process_heap(), 0x8, reg::SIZE);
    if r == 0 {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    }
    write_u64(r + reg::CALLBACK, callback);
    write_u64(r + reg::CONTEXT, ctx);
    write_u64(r + reg::FLAGS, flags as u64);
    write_u64(r + reg::HANDLE, h);
    write_u64(r + reg::MS, ms as u64);
    let mut w = 0u64;
    let s = imports::TpAllocWait(addr_of(&mut w), wait_item as *const () as u64, r, 0);
    if s != 0 {
        base::free(r);
        base::nt_error(s);
        return FALSE;
    }
    write_u64(r + reg::WAIT, w);
    write_u64(out, r);
    arm(r);
    TRUE
}

/// `BOOL UnregisterWaitEx(HANDLE WaitHandle, HANDLE CompletionEvent)`: no more callbacks.
/// Running ones are waited for (unless this is one of them, which then
/// frees the registration itself); an event is set once they are done.
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterWaitEx(r: u64, event: u64) -> u32 {
    if r == 0 {
        return base::fail(err::INVALID_HANDLE);
    }
    // A callback still running must not arm the wait again.
    write_u64(r + reg::FLAGS, read_u64(r + reg::FLAGS) | WT_EXECUTEONLYONCE);
    let w = read_u64(r + reg::WAIT);
    imports::TpSetWait(w, 0, 0);
    let inside = read_u64(r + reg::RUNNING) == thread_id();
    if !inside {
        imports::TpWaitForWait(w, TRUE);
    }
    if event != 0 && event != INVALID_HANDLE_VALUE {
        imports::NtSetEvent(event, 0);
    }
    imports::TpReleaseWait(w);
    if inside {
        write_u64(r + reg::FREE_AFTER, 1);
    } else {
        base::free(r);
    }
    TRUE
}

/// `BOOL UnregisterWait(HANDLE WaitHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterWait(r: u64) -> u32 {
    UnregisterWaitEx(r, 0)
}
