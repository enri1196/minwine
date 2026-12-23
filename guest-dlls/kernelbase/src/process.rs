//! The process and its handles: ids, exit, startup information, std
//! handles, handle functions, debugger stubs.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, write_u16, write_u32};
use nt_types::abi::{ClientId, ObjectHandleFlagInformation, Peb, RtlUserProcessParameters, StartupInfoW, Teb};
use nt_types::file::duplicate as dup;
use nt_types::{Handle, NtStatus, Ptr, SPtr};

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
pub extern "system" fn TerminateProcess(process: SPtr, code: u32) -> u32 {
    let process = nt_types::wide_s(process);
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
pub extern "system" fn FatalAppExitW(_action: u32, _message: Ptr) -> ! {
    let _message = nt_types::wide(_message);
    FatalExit(255)
}

/// `void FatalAppExitA(UINT uAction, LPCSTR lpMessageText)`
#[unsafe(no_mangle)]
pub extern "system" fn FatalAppExitA(_action: u32, _message: Ptr) -> ! {
    let _message = nt_types::wide(_message);
    FatalExit(255)
}

/// `STARTF_USESTDHANDLES`: the std handles are always explicit.
const STARTF_USESTDHANDLES: u32 = 0x100;

/// `void GetStartupInfoW(LPSTARTUPINFOW lpStartupInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStartupInfoW(si: Ptr) {
    let si = nt_types::wide(si);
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
        desktop: nt_types::narrow(buffer(field!(p, P.desktop_info))),
        title: nt_types::narrow(buffer(field!(p, P.window_title))),
        flags: field!(p, P.window_flags).read() | STARTF_USESTDHANDLES,
        show_window: field!(p, P.show_window_flags).read() as u16,
        cb_reserved2,
        reserved2: nt_types::narrow(reserved2),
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
pub extern "system" fn GetStartupInfoA(si: Ptr) {
    let si = nt_types::wide(si);
    GetStartupInfoW(nt_types::narrow(si));
    // STARTUPINFOA has STARTUPINFOW's layout.
    let si = GuestPtr::<StartupInfoW>::new(si);
    for (i, member) in [field!(si, StartupInfoW.desktop), field!(si, StartupInfoW.title)].into_iter().enumerate() {
        let mut a = STARTUP_A[i].load(Ordering::Relaxed);
        if a == 0 {
            let w = nt_types::wide(member.read());
            let n = if w == 0 { 0 } else { ptr::wcslen(w) };
            if let Some(copy) = HeapBlock::new(n as u64 + 1) {
                base::to_ansi(w, n, copy.addr(), n + 1);
                // Kept for the rest of the process.
                a = copy.into_raw();
                STARTUP_A[i].store(a, Ordering::Relaxed);
            }
        }
        member.write(nt_types::narrow(a));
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
pub extern "system" fn OutputDebugStringW(_s: Ptr) {
    let _s = nt_types::wide(_s);
}

/// `void OutputDebugStringA(LPCSTR lpOutputString)`
#[unsafe(no_mangle)]
pub extern "system" fn OutputDebugStringA(_s: Ptr) {
    let _s = nt_types::wide(_s);
}

/// `BOOL IsWow64Process(HANDLE hProcess, PBOOL Wow64Process)`: never in a
/// 64-bit process; from 32-bit code, whether `ProcessWow64Information`
/// gives the process a PEB32 (D1110).
#[unsafe(no_mangle)]
pub extern "system" fn IsWow64Process(process: SPtr, wow64: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let wow64 = nt_types::wide(wow64);
    let Some(is) = is_wow64(process) else { return FALSE };
    if wow64 != 0 {
        write_u32(wow64, u32::from(is));
    }
    TRUE
}

/// Whether `process` is a WoW64 one; `None` with the last error set if it
/// cannot be asked.
fn is_wow64(process: u64) -> Option<bool> {
    #[cfg(target_arch = "x86")]
    {
        /// `ProcessWow64Information`.
        const PROCESS_WOW64_INFORMATION: u32 = 26;
        let mut peb32: u32 = 0;
        let s = imports::NtQueryInformationProcess(process, PROCESS_WOW64_INFORMATION, addr_of(&mut peb32), 4, 0);
        (bool_of(s) != FALSE).then_some(peb32 != 0)
    }
    #[cfg(not(target_arch = "x86"))]
    {
        let _ = process;
        Some(false)
    }
}

/// `IMAGE_FILE_MACHINE_I386` and `IMAGE_FILE_MACHINE_AMD64`.
const MACHINE_I386: u16 = 0x014C;
const MACHINE_AMD64: u16 = 0x8664;

/// `BOOL IsWow64Process2(HANDLE hProcess, USHORT *pProcessMachine, USHORT *pNativeMachine)`:
/// the process machine is `IMAGE_FILE_MACHINE_UNKNOWN` for a native process,
/// `IMAGE_FILE_MACHINE_I386` for a WoW64 one (D1110).
#[unsafe(no_mangle)]
pub extern "system" fn IsWow64Process2(process: SPtr, process_machine: Ptr, native: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let process_machine = nt_types::wide(process_machine);
    let native = nt_types::wide(native);
    let Some(wow64) = is_wow64(process) else { return FALSE };
    if process_machine != 0 {
        write_u16(process_machine, if wow64 { MACHINE_I386 } else { 0 });
    }
    if native != 0 {
        write_u16(native, MACHINE_AMD64);
    }
    TRUE
}

/// `BOOL Wow64DisableWow64FsRedirection(PVOID *OldValue)`: the calling
/// thread's file-system redirection off (D1110). A 64-bit process has none:
/// `ERROR_INVALID_FUNCTION`, from `STATUS_NOT_IMPLEMENTED`.
#[unsafe(no_mangle)]
pub extern "system" fn Wow64DisableWow64FsRedirection(old: Ptr) -> u32 {
    let old = nt_types::wide(old);
    bool_of(imports::RtlWow64EnableFsRedirectionEx(1, old))
}

/// `BOOL Wow64RevertWow64FsRedirection(PVOID OlValue)`: the value
/// `Wow64DisableWow64FsRedirection` saved, back.
#[unsafe(no_mangle)]
pub extern "system" fn Wow64RevertWow64FsRedirection(value: Ptr) -> u32 {
    let value = nt_types::wide(value);
    let mut old: Ptr = 0;
    bool_of(imports::RtlWow64EnableFsRedirectionEx(value, addr_of(&mut old)))
}

/// `BOOLEAN Wow64EnableWow64FsRedirection(BOOLEAN Wow64FsEnableRedirection)`:
/// kernel32's older switch.
#[unsafe(no_mangle)]
pub extern "system" fn Wow64EnableWow64FsRedirection(enable: u8) -> u8 {
    u8::from(bool_of(imports::RtlWow64EnableFsRedirection(enable)) != FALSE)
}

/// `BOOL FlushInstructionCache(HANDLE hProcess, LPCVOID lpBaseAddress, SIZE_T dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushInstructionCache(process: SPtr, base: Ptr, size: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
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
pub extern "system" fn CloseHandle(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    bool_of(imports::NtClose(h))
}

/// `BOOL DuplicateHandle(HANDLE hSourceProcessHandle, HANDLE hSourceHandle,
/// HANDLE hTargetProcessHandle, LPHANDLE lpTargetHandle, DWORD dwDesiredAccess,
/// BOOL bInheritHandle, DWORD dwOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn DuplicateHandle(
    sp: SPtr,
    source: SPtr,
    tp: SPtr,
    target: Ptr,
    access: u32,
    inherit: u32,
    options: u32,
) -> u32 {
    let sp = nt_types::wide_s(sp);
    let source = nt_types::wide_s(source);
    let tp = nt_types::wide_s(tp);
    let target = nt_types::wide(target);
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
pub extern "system" fn GetHandleInformation(h: SPtr, flags: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let flags = nt_types::wide(flags);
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
pub extern "system" fn SetHandleInformation(h: SPtr, mask: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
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
        Some(slot) => nt_types::wide_s(slot.read()),
        None => {
            base::set_error(err::INVALID_HANDLE);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `BOOL SetStdHandle(DWORD nStdHandle, HANDLE hHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn SetStdHandle(which: u32, h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    match base::std_handle_slot(which) {
        Some(slot) => {
            slot.write(nt_types::narrow(h));
            TRUE
        }
        None => fail(err::INVALID_HANDLE),
    }
}

/// `BOOL SetStdHandleEx(DWORD nStdHandle, HANDLE hHandle, PHANDLE phPrevValue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetStdHandleEx(which: u32, h: SPtr, prev: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let prev = nt_types::wide(prev);
    match base::std_handle_slot(which) {
        Some(slot) => {
            if prev != 0 {
                // A HANDLE: 4 bytes in the i686 build (D1109).
                GuestPtr::<SPtr>::new(prev).write(slot.read());
            }
            slot.write(nt_types::narrow(h));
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
pub extern "system" fn WerGetFlags(h: SPtr, flags: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let flags = nt_types::wide(flags);
    if flags == 0 {
        return hresult_of(err::INVALID_PARAMETER);
    }
    let pid = crate::create::GetProcessId(nt_types::narrow(h));
    if pid == 0 {
        return hresult_of(GetLastError());
    }
    if pid != GetCurrentProcessId() {
        return hresult_of(err::NOT_SUPPORTED);
    }
    write_u32(flags, WER_FLAGS.load(Ordering::Relaxed));
    0
}

/// `WER_MAX_REGISTERED_RUNTIME_EXCEPTION_MODULES`.
const WER_MAX_RUNTIME_MODULES: u32 = 16;
/// Runtime exception modules registered.
static WER_RUNTIME_MODULES: AtomicU32 = AtomicU32::new(0);

/// `HRESULT WerRegisterRuntimeExceptionModule(PCWSTR
/// pwszOutOfProcessCallbackDll, PVOID pContext)` (D907): counted as
/// registered, up to `WER_MAX_REGISTERED_RUNTIME_EXCEPTION_MODULES` (16),
/// past which it is `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)` (Learn).
/// minwine has no WER service, so a module is never loaded or called, as
/// `WerSetFlags`' flags change nothing (`limit wer-service`). A NULL name
/// is `E_INVALIDARG` (inferred); the name is not checked against WER's
/// registry list, which Learn requires only for the crash-time load
/// (inferred). `WerUnregisterRuntimeExceptionModule` is not exported.
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterRuntimeExceptionModule(dll: Ptr, _context: Ptr) -> u32 {
    let dll = nt_types::wide(dll);
    if dll == 0 {
        return hresult_of(err::INVALID_PARAMETER);
    }
    let r = WER_RUNTIME_MODULES
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < WER_MAX_RUNTIME_MODULES).then_some(n + 1));
    if r.is_err() { hresult_of(err::INSUFFICIENT_BUFFER) } else { 0 }
}

/// `BOOL IsProcessInJob(HANDLE ProcessHandle, HANDLE JobHandle, PBOOL
/// Result)` (D907): `NtIsProcessInJob`'s two success statuses as TRUE and
/// FALSE; its errors as the last error.
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessInJob(process: SPtr, job: SPtr, result: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let job = nt_types::wide_s(job);
    let result = nt_types::wide(result);
    let s = imports::NtIsProcessInJob(process, job);
    let v = match NtStatus(s) {
        NtStatus::PROCESS_IN_JOB => 1,
        NtStatus::PROCESS_NOT_IN_JOB => 0,
        st if st.is_success() => 0,
        _ => {
            base::nt_error(s);
            return 0;
        }
    };
    write_u32(result, v);
    1
}

/// `RESTART_MAX_CMD_LINE`.
const RESTART_MAX_CMD_LINE: usize = 1024;
/// `RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_PATCH | RESTART_NO_REBOOT`.
const RESTART_FLAGS: u32 = 0xF;
const E_INVALIDARG: u32 = 0x8007_0057;
const ERROR_NOT_FOUND: u32 = 1168;

/// This process's restart registration (D740 item 3): the command line
/// (its units and length) and the flags. minwine has no Restart Manager or
/// error reporting to act on it, so it is only kept and reported.
struct Restart {
    registered: bool,
    flags: u32,
    len: usize,
    line: [u16; RESTART_MAX_CMD_LINE],
}

static RESTART: guest_common::sync::SpinLock<Restart> =
    guest_common::sync::SpinLock::new(Restart { registered: false, flags: 0, len: 0, line: [0; RESTART_MAX_CMD_LINE] });

/// `HRESULT RegisterApplicationRestart(PCWSTR pwzCommandline, DWORD
/// dwFlags)` (D740 item 3): kept for the process. A command line longer
/// than `RESTART_MAX_CMD_LINE` characters is `E_INVALIDARG` (doc), as are
/// other flags (inferred). NULL is an empty command line (doc).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterApplicationRestart(line: Ptr, flags: u32) -> u32 {
    let line = nt_types::wide(line);
    let units =
        if line == 0 { ptr::GuestSlice::new(GuestPtr::<u16>::new(0), 0) } else { ptr::wide_str(GuestPtr::new(line)) };
    if units.len() > RESTART_MAX_CMD_LINE || flags & !RESTART_FLAGS != 0 {
        return E_INVALIDARG;
    }
    let mut copy = [0u16; RESTART_MAX_CMD_LINE];
    units.read_into(&mut copy[..units.len()]);
    let mut r = RESTART.lock();
    r.registered = true;
    r.flags = flags;
    r.len = units.len();
    r.line = copy;
    0
}

/// `HRESULT UnregisterApplicationRestart(void)` (D740 item 3): `S_OK`,
/// registered or not (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterApplicationRestart() -> u32 {
    RESTART.lock().registered = false;
    0
}

/// `HRESULT GetApplicationRestartSettings(HANDLE hProcess, PWSTR
/// pwzCommandline, PDWORD pcchSize, PDWORD pdwFlags)` (D740 item 3): this
/// process's registration. Not registered: `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`
/// (doc). A buffer smaller than the line and its NUL (NULL included):
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)` with the size needed
/// (doc; NULL inferred). A NULL `pcchSize` is `E_INVALIDARG` (inferred).
/// Another process's registration is in that process only:
/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)` (`limit restart-other-process`).
#[unsafe(no_mangle)]
pub extern "system" fn GetApplicationRestartSettings(h: SPtr, out: Ptr, size: Ptr, flags: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    let flags = nt_types::wide(flags);
    if size == 0 {
        return E_INVALIDARG;
    }
    let pid = crate::create::GetProcessId(nt_types::narrow(h));
    if pid == 0 {
        return hresult_of(GetLastError());
    }
    if pid != GetCurrentProcessId() {
        return hresult_of(err::NOT_SUPPORTED);
    }
    let r = RESTART.lock();
    if !r.registered {
        return hresult_of(ERROR_NOT_FOUND);
    }
    let need = r.len + 1;
    let have = ptr::read_u32(size) as usize;
    write_u32(size, need as u32);
    if out == 0 || have < need {
        return hresult_of(err::INSUFFICIENT_BUFFER);
    }
    let p = GuestPtr::<u16>::new(out);
    ptr::GuestSlice::new(p, r.len).copy_from(&r.line[..r.len]);
    p.add(r.len).write(0);
    if flags != 0 {
        write_u32(flags, r.flags);
    }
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
pub extern "system" fn SetThreadErrorMode(mode: u32, old: Ptr) -> u32 {
    let old = nt_types::wide(old);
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
