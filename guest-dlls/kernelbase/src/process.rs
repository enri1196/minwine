//! The process and its handles: ids, exit, startup information, std
//! handles, handle functions, debugger stubs.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, write_u16, write_u32, write_u64};
use nt_types::Handle;
use nt_types::abi::{ClientId, ObjectHandleFlagInformation, Peb, RtlUserProcessParameters, StartupInfoW, Teb};
use nt_types::file::duplicate as dup;

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, TRUE, UnicodeString, bool_of, err, fail};
use crate::imports::{self, HeapBlock};

/// `HANDLE GetCurrentProcess(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcess() -> u64 {
    Handle::CURRENT_PROCESS.0
}

/// `HANDLE GetCurrentThread(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThread() -> u64 {
    Handle::CURRENT_THREAD.0
}

/// `DWORD GetCurrentProcessId(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcessId() -> u32 {
    field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_process).read() as u32
}

/// `DWORD GetCurrentThreadId(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadId() -> u32 {
    field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_thread).read() as u32
}

/// `void ExitProcess(UINT uExitCode)`: the DLLs are detached
/// (`RtlExitUserProcess`), then the process ends.
#[unsafe(no_mangle)]
pub extern "system" fn ExitProcess(code: u32) -> ! {
    imports::RtlExitUserProcess(code);
    guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR)
}

/// `BOOL TerminateProcess(HANDLE hProcess, UINT uExitCode)`
#[unsafe(no_mangle)]
pub extern "system" fn TerminateProcess(process: u64, code: u32) -> u32 {
    if process == 0 {
        return fail(err::INVALID_HANDLE);
    }
    bool_of(imports::NtTerminateProcess(process, code))
}

/// `void FatalExit(int ExitCode)`
#[unsafe(no_mangle)]
pub extern "system" fn FatalExit(code: u32) -> ! {
    imports::NtTerminateProcess(Handle::CURRENT_PROCESS.0, code);
    guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR)
}

/// `void FatalAppExitW(UINT uAction, LPCWSTR lpMessageText)`: Windows shows
/// the message in a box; a console process writes nothing and ends with
/// exit code 255.
#[unsafe(no_mangle)]
pub extern "system" fn FatalAppExitW(_action: u32, _message: u64) -> ! {
    FatalExit(255)
}

/// `void FatalAppExitA(UINT uAction, LPCSTR lpMessageText)`
#[unsafe(no_mangle)]
pub extern "system" fn FatalAppExitA(_action: u32, _message: u64) -> ! {
    FatalExit(255)
}

/// `STARTF_USESTDHANDLES`: the std handles are always explicit.
const STARTF_USESTDHANDLES: u32 = 0x100;

/// `void GetStartupInfoW(LPSTARTUPINFOW lpStartupInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStartupInfoW(si: u64) {
    type P = RtlUserProcessParameters;
    let p = base::params();
    let buffer = |s: GuestPtr<UnicodeString>| field!(s, UnicodeString.buffer).read().addr();
    // cbReserved2 and lpReserved2: the creator's C runtime data, from
    // RuntimeData (D674 item 7); 0 and NULL without it.
    let runtime_data = field!(p, P.runtime_data);
    let cb_reserved2 = field!(runtime_data, UnicodeString.length).read();
    let reserved2 = if cb_reserved2 != 0 { field!(runtime_data, UnicodeString.buffer).read().addr() } else { 0 };
    // All 104 bytes, `cb` included, the holes and unset members zero.
    GuestPtr::<StartupInfoW>::new(si).write(StartupInfoW {
        cb: size_of::<StartupInfoW>() as u32,
        // lpDesktop "" (the parameters' empty DesktopInfo) and lpTitle, the
        // image path, as the oracle reports.
        desktop: buffer(field!(p, P.desktop_info)),
        title: buffer(field!(p, P.window_title)),
        flags: field!(p, P.window_flags).read() | STARTF_USESTDHANDLES,
        show_window: field!(p, P.show_window_flags).read() as u16,
        cb_reserved2,
        reserved2,
        std_input: field!(p, P.standard_input).read(),
        std_output: field!(p, P.standard_output).read(),
        std_error: field!(p, P.standard_error).read(),
        ..StartupInfoW::default()
    });
}

/// ANSI copies of the startup strings, made once.
static STARTUP_A: [core::sync::atomic::AtomicU64; 2] =
    [core::sync::atomic::AtomicU64::new(0), core::sync::atomic::AtomicU64::new(0)];

/// `void GetStartupInfoA(LPSTARTUPINFOA lpStartupInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStartupInfoA(si: u64) {
    GetStartupInfoW(si);
    // STARTUPINFOA has STARTUPINFOW's layout.
    let si = GuestPtr::<StartupInfoW>::new(si);
    for (i, member) in [field!(si, StartupInfoW.desktop), field!(si, StartupInfoW.title)].into_iter().enumerate() {
        let mut a = STARTUP_A[i].load(Ordering::Relaxed);
        if a == 0 {
            let w = member.read();
            let n = if w == 0 { 0 } else { ptr::wcslen(w) };
            if let Some(copy) = HeapBlock::new(n as u64 + 1) {
                base::to_ansi(w, n, copy.addr(), n + 1);
                // Kept for the rest of the process.
                a = copy.into_raw();
                STARTUP_A[i].store(a, Ordering::Relaxed);
            }
        }
        member.write(a);
    }
}

/// `BOOL IsDebuggerPresent(void)`
#[unsafe(no_mangle)]
pub extern "system" fn IsDebuggerPresent() -> u32 {
    (field!(ptr::peb(), Peb.being_debugged).read() != 0) as u32
}

/// `void OutputDebugStringW(LPCWSTR lpOutputString)`: no debugger is ever
/// attached, so the string goes nowhere.
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringW(_s: u64) {}

/// `void OutputDebugStringA(LPCSTR lpOutputString)`
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringA(_s: u64) {}

/// `DWORD GetCurrentProcessorNumber(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcessorNumber() -> u32 {
    0
}

/// `void GetCurrentProcessorNumberEx(PPROCESSOR_NUMBER ProcNumber)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcessorNumberEx(n: u64) {
    if n != 0 {
        write_u32(n, 0);
    }
}

/// `BOOL IsWow64Process(HANDLE hProcess, PBOOL Wow64Process)`: never.
#[unsafe(no_mangle)]
pub extern "system" fn IsWow64Process(_process: u64, wow64: u64) -> u32 {
    if wow64 != 0 {
        write_u32(wow64, FALSE);
    }
    TRUE
}

/// `BOOL IsWow64Process2(HANDLE hProcess, USHORT *pProcessMachine, USHORT *pNativeMachine)`
#[unsafe(no_mangle)]
pub extern "system" fn IsWow64Process2(_process: u64, process_machine: u64, native: u64) -> u32 {
    if process_machine != 0 {
        write_u16(process_machine, 0);
    }
    if native != 0 {
        write_u16(native, 0x8664);
    }
    TRUE
}

/// `BOOL FlushInstructionCache(HANDLE hProcess, LPCVOID lpBaseAddress, SIZE_T dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushInstructionCache(process: u64, base: u64, size: u64) -> u32 {
    bool_of(imports::NtFlushInstructionCache(process, base, size))
}

/// `UINT SetHandleCount(UINT uNumber)`: a no-op since Win32.
#[unsafe(no_mangle)]
pub extern "system" fn SetHandleCount(n: u32) -> u32 {
    n
}

/// `int MulDiv(int nNumber, int nNumerator, int nDenominator)`: rounded,
/// -1 on division by zero or overflow.
#[unsafe(no_mangle)]
pub extern "system" fn MulDiv(n: i32, num: i32, den: i32) -> i32 {
    if den == 0 {
        return -1;
    }
    let p = n as i64 * num as i64;
    let half = (den as i64).abs() / 2;
    let r = if (p < 0) == (den < 0) {
        (p.abs() + half) / (den as i64).abs()
    } else {
        -((p.abs() + half) / (den as i64).abs())
    };
    i32::try_from(r).unwrap_or(-1)
}

// ------------------------------------------------------------ handles

/// `BOOL CloseHandle(HANDLE hObject)`
#[unsafe(no_mangle)]
pub extern "system" fn CloseHandle(h: u64) -> u32 {
    bool_of(imports::NtClose(h))
}

/// `BOOL DuplicateHandle(HANDLE hSourceProcessHandle, HANDLE hSourceHandle,
/// HANDLE hTargetProcessHandle, LPHANDLE lpTargetHandle, DWORD dwDesiredAccess,
/// BOOL bInheritHandle, DWORD dwOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn DuplicateHandle(
    sp: u64,
    source: u64,
    tp: u64,
    target: u64,
    access: u32,
    inherit: u32,
    options: u32,
) -> u32 {
    let attrs = if inherit != 0 { base::OBJ_INHERIT } else { 0 };
    let opts = options & (dup::CLOSE_SOURCE | dup::SAME_ACCESS);
    bool_of(imports::NtDuplicateObject(sp, source, tp, target, access, attrs, opts))
}

/// `ObjectHandleFlagInformation`.
const HANDLE_FLAG_CLASS: u32 = 4;
const HANDLE_FLAG_INHERIT: u32 = 1;
const HANDLE_FLAG_PROTECT_FROM_CLOSE: u32 = 2;

/// `BOOL GetHandleInformation(HANDLE hObject, LPDWORD lpdwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn GetHandleInformation(h: u64, flags: u64) -> u32 {
    let mut f = ObjectHandleFlagInformation::default();
    let size = size_of::<ObjectHandleFlagInformation>() as u32;
    let s = imports::NtQueryObject(h, HANDLE_FLAG_CLASS, addr_of(&mut f), size, 0);
    if s != 0 {
        return bool_of(s);
    }
    let v =
        ((f.inherit as u32) * HANDLE_FLAG_INHERIT) | ((f.protect_from_close as u32) * HANDLE_FLAG_PROTECT_FROM_CLOSE);
    write_u32(flags, v);
    TRUE
}

/// `BOOL SetHandleInformation(HANDLE hObject, DWORD dwMask, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SetHandleInformation(h: u64, mask: u32, flags: u32) -> u32 {
    let mut f = ObjectHandleFlagInformation::default();
    let size = size_of::<ObjectHandleFlagInformation>() as u32;
    let s = imports::NtQueryObject(h, HANDLE_FLAG_CLASS, addr_of(&mut f), size, 0);
    if s != 0 {
        return bool_of(s);
    }
    if mask & HANDLE_FLAG_INHERIT != 0 {
        f.inherit = (flags & HANDLE_FLAG_INHERIT != 0) as u8;
    }
    if mask & HANDLE_FLAG_PROTECT_FROM_CLOSE != 0 {
        f.protect_from_close = (flags & HANDLE_FLAG_PROTECT_FROM_CLOSE != 0) as u8;
    }
    bool_of(imports::NtSetInformationObject(h, HANDLE_FLAG_CLASS, addr_of(&mut f), size))
}

/// `HANDLE GetStdHandle(DWORD nStdHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStdHandle(which: u32) -> u64 {
    match base::std_handle_slot(which) {
        Some(slot) => slot.read(),
        None => {
            base::set_error(err::INVALID_HANDLE);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `BOOL SetStdHandle(DWORD nStdHandle, HANDLE hHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn SetStdHandle(which: u32, h: u64) -> u32 {
    match base::std_handle_slot(which) {
        Some(slot) => {
            slot.write(h);
            TRUE
        }
        None => fail(err::INVALID_HANDLE),
    }
}

/// `BOOL SetStdHandleEx(DWORD nStdHandle, HANDLE hHandle, PHANDLE phPrevValue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetStdHandleEx(which: u32, h: u64, prev: u64) -> u32 {
    match base::std_handle_slot(which) {
        Some(slot) => {
            if prev != 0 {
                write_u64(prev, slot.read());
            }
            slot.write(h);
            TRUE
        }
        None => fail(err::INVALID_HANDLE),
    }
}

// ------------------------------------------------------------ error modes

static ERROR_MODE: AtomicU32 = AtomicU32::new(0);

/// `UINT GetErrorMode(void)`: kept by kernelbase for the process.
#[unsafe(no_mangle)]
pub extern "system" fn GetErrorMode() -> u32 {
    ERROR_MODE.load(Ordering::Relaxed)
}

/// `UINT SetErrorMode(UINT uMode)`: returns the previous mode.
#[unsafe(no_mangle)]
pub extern "system" fn SetErrorMode(mode: u32) -> u32 {
    ERROR_MODE.swap(mode, Ordering::Relaxed)
}

// ------------------------------------------------------------ WER flags

static WER_FLAGS: AtomicU32 = AtomicU32::new(0);

/// `HRESULT_FROM_WIN32`.
fn hresult_of(e: u32) -> u32 {
    if e == 0 { 0 } else { 0x8007_0000 | (e & 0xFFFF) }
}

/// `HRESULT WerSetFlags(DWORD dwFlags)` (D738): the process's Windows
/// Error Reporting flags, kept by kernelbase as `SetErrorMode`'s mode is.
/// minwine has no error reporting, so they change nothing else. Every
/// value is kept (inferred). `S_OK`.
#[unsafe(no_mangle)]
pub extern "system" fn WerSetFlags(flags: u32) -> u32 {
    WER_FLAGS.store(flags, Ordering::Relaxed);
    0
}

/// `HRESULT WerGetFlags(HANDLE hProcess, PDWORD pdwFlags)` (D738): this
/// process's flags (0 until `WerSetFlags`). A NULL `pdwFlags` is
/// `E_INVALIDARG` and a handle that is not a process's the query's error as
/// an HRESULT (inferred). Another process's flags are in that process
/// only, so asking for them is `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`
/// (`limit wer-other-process`).
#[unsafe(no_mangle)]
pub extern "system" fn WerGetFlags(h: u64, flags: u64) -> u32 {
    if flags == 0 {
        return hresult_of(err::INVALID_PARAMETER);
    }
    let pid = crate::create::GetProcessId(h);
    if pid == 0 {
        return hresult_of(GetLastError());
    }
    if pid != GetCurrentProcessId() {
        return hresult_of(err::NOT_SUPPORTED);
    }
    write_u32(flags, WER_FLAGS.load(Ordering::Relaxed));
    0
}

/// `DWORD GetThreadErrorMode(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadErrorMode() -> u32 {
    sem_of_rtl(imports::RtlGetThreadErrorMode())
}

/// `SEM_FAILCRITICALERRORS`, `SEM_NOGPFAULTERRORBOX`,
/// `SEM_NOOPENFILEERRORBOX`: the thread error modes, which ntdll keeps as
/// `RTL_ERRORMODE_*` bits.
const SEM_THREAD: [(u32, u32); 3] = [(0x1, 0x10), (0x2, 0x20), (0x8000, 0x40)];

fn sem_of_rtl(rtl: u32) -> u32 {
    SEM_THREAD.iter().filter(|&&(_, r)| rtl & r != 0).fold(0, |m, &(s, _)| m | s)
}

/// `BOOL SetThreadErrorMode(DWORD dwNewMode, LPDWORD lpOldMode)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadErrorMode(mode: u32, old: u64) -> u32 {
    if mode & !SEM_THREAD.iter().fold(0, |m, &(s, _)| m | s) != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let rtl = SEM_THREAD.iter().filter(|&&(s, _)| mode & s != 0).fold(0, |m, &(_, r)| m | r);
    let mut previous = 0u32;
    let s = imports::RtlSetThreadErrorMode(rtl, addr_of(&mut previous));
    if s == 0 && old != 0 {
        write_u32(old, sem_of_rtl(previous));
    }
    bool_of(s)
}

/// `DWORD GetLastError(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLastError() -> u32 {
    ptr::last_error()
}

/// `void SetLastError(DWORD dwErrCode)`
#[unsafe(no_mangle)]
pub extern "system" fn SetLastError(code: u32) {
    ptr::set_last_error(code)
}

/// `void RestoreLastError(DWORD dwErrCode)`
#[unsafe(no_mangle)]
pub extern "system" fn RestoreLastError(code: u32) {
    ptr::set_last_error(code)
}
