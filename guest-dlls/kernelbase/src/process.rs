//! The process and its handles: ids, exit, startup information, std
//! handles, handle functions, error modes.

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::abi::{
    ClientId, ObjectHandleFlagInformation, RtlUserProcessParameters, StartupInfoW, Teb, UnicodeString,
};
use nt_types::file::duplicate as dup;

use crate::answer::{HResult, R, Win32, boolean, check, of_status, or, set_last};
use crate::handle::Handle;
use crate::imports::HeapBlock;
use crate::nt::{self, CURRENT_PROCESS, CURRENT_THREAD, OBJ_INHERIT, imports as ntdll};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{Text, Units, narrowed, put, units_of};

/// `HANDLE GetCurrentProcess(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentProcess() -> Handle {
    CURRENT_PROCESS
}

/// `HANDLE GetCurrentThread(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThread() -> Handle {
    CURRENT_THREAD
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

/// `Ok` if `process` is a handle of this process; `ERROR_NOT_SUPPORTED` for another's, of
/// which kernelbase knows nothing it keeps itself.
pub(crate) fn of_this_process(process: Handle) -> R<()> {
    let id = crate::create::process_id(process)?;
    if id == GetCurrentProcessId() { Ok(()) } else { Err(Win32::NOT_SUPPORTED) }
}

/// `void ExitProcess(UINT uExitCode)`: the DLLs are detached
/// (`RtlExitUserProcess`), then the process ends.
#[unsafe(no_mangle)]
pub extern "system" fn ExitProcess(code: u32) -> ! {
    ntdll::RtlExitUserProcess(code);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `BOOL TerminateProcess(HANDLE hProcess, UINT uExitCode)`
#[unsafe(no_mangle)]
pub extern "system" fn TerminateProcess(process: Handle, code: u32) -> u32 {
    if process.is_null() {
        return boolean(Err(Win32::INVALID_HANDLE));
    }
    boolean(check(ntdll::NtTerminateProcess(process, code)))
}

/// `void FatalExit(int ExitCode)`
#[unsafe(no_mangle)]
pub extern "system" fn FatalExit(code: u32) -> ! {
    ntdll::NtTerminateProcess(CURRENT_PROCESS, code);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `void FatalAppExitW(UINT uAction, LPCWSTR lpMessageText)`: Windows shows
/// the message in a box; a console process writes nothing and ends with
/// exit code 255.
#[unsafe(no_mangle)]
pub extern "system" fn FatalAppExitW(_action: u32, _message: GuestPtr<u16>) -> ! {
    FatalExit(255)
}

/// `void FatalAppExitA(UINT uAction, LPCSTR lpMessageText)`
#[unsafe(no_mangle)]
pub extern "system" fn FatalAppExitA(_action: u32, _message: GuestPtr<u8>) -> ! {
    FatalExit(255)
}

/// Where a text of the process parameters is.
fn parameter(text: GuestPtr<UnicodeString>) -> GuestPtr<u16> {
    GuestPtr::from(text.read().buffer)
}

/// `void GetStartupInfoW(LPSTARTUPINFOW lpStartupInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStartupInfoW(si: GuestPtr<StartupInfoW>) {
    type P = RtlUserProcessParameters;
    let p = ptr::process_parameters();
    // cbReserved2 and lpReserved2: the creator's C runtime data, from
    // RuntimeData (D674 item 7); 0 and NULL without it.
    let runtime_data = field!(p, P.runtime_data);
    let cb_reserved2 = field!(runtime_data, UnicodeString.length).read();
    let reserved2 = if cb_reserved2 != 0 { parameter(runtime_data) } else { GuestPtr::null() };
    // All of it, `cb` included, the holes and unset members zero.
    si.write(StartupInfoW {
        cb: size_of::<StartupInfoW>() as u32,
        // lpDesktop "" (the parameters' empty DesktopInfo) and lpTitle, the
        // image path, as the oracle reports.
        desktop: parameter(field!(p, P.desktop_info)).arg(),
        title: parameter(field!(p, P.window_title)).arg(),
        flags: field!(p, P.window_flags).read(),
        show_window: field!(p, P.show_window_flags).read() as u16,
        cb_reserved2,
        reserved2: reserved2.arg(),
        std_input: field!(p, P.standard_input).read(),
        std_output: field!(p, P.standard_output).read(),
        std_error: field!(p, P.standard_error).read(),
        ..StartupInfoW::default()
    });
}

/// ANSI copies of the startup strings, made once and kept.
static DESKTOP_A: AtomicUsize = AtomicUsize::new(0);
static TITLE_A: AtomicUsize = AtomicUsize::new(0);

/// The ANSI copy of `text` that `kept` is, made by the first who asks. Two threads that are the
/// first both make one, and both get the one that came first.
fn startup_text(kept: &AtomicUsize, text: GuestPtr<u16>) -> R<GuestPtr<u8>> {
    let there = |at: usize| GuestPtr::new(at as u64);
    match kept.load(Ordering::Acquire) {
        0 => {}
        at => return Ok(there(at)),
    }
    let bytes = narrowed(Text::optional(text)?.as_ref().map_or(&[], Text::units))?;
    let copy = HeapBlock::new_zeroed(bytes.len() as u64 + 1).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    put(GuestPtr::new(copy.addr()), &bytes);
    match kept.compare_exchange(0, copy.addr() as usize, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(GuestPtr::new(copy.into_raw())),
        Err(at) => Ok(there(at)),
    }
}

/// `void GetStartupInfoA(LPSTARTUPINFOA lpStartupInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStartupInfoA(si: GuestPtr<StartupInfoW>) {
    // STARTUPINFOA has STARTUPINFOW's layout.
    GetStartupInfoW(si);
    let p = ptr::process_parameters();
    let text = |kept, text| startup_text(kept, parameter(text)).unwrap_or(GuestPtr::null()).arg();
    let desktop = text(&DESKTOP_A, field!(p, RtlUserProcessParameters.desktop_info));
    let title = text(&TITLE_A, field!(p, RtlUserProcessParameters.window_title));
    field!(si, StartupInfoW.desktop).write(desktop);
    field!(si, StartupInfoW.title).write(title);
}

/// `BOOL IsDebuggerPresent(void)`
#[unsafe(no_mangle)]
pub extern "system" fn IsDebuggerPresent() -> u32 {
    crate::debug::being_debugged().into()
}

/// `BOOL IsWow64Process(HANDLE hProcess, PBOOL Wow64Process)`: whether
/// `ProcessWow64Information` gives the process a PEB32 (D1128, D1152).
#[unsafe(no_mangle)]
pub extern "system" fn IsWow64Process(process: Handle, wow64: GuestPtr<u32>) -> u32 {
    boolean(is_wow64(process).map(|is| {
        if !wow64.is_null() {
            wow64.write(is.into());
        }
    }))
}

/// Whether `process` is a WoW64 one.
pub(crate) fn is_wow64(process: Handle) -> R<bool> {
    /// `ProcessWow64Information`: where its PEB32 is.
    const PROCESS_WOW64_INFORMATION: u32 = 26;
    let peb32: usize = nt::process_information(process, PROCESS_WOW64_INFORMATION).map_err(of_status)?;
    Ok(peb32 != 0)
}

/// `IMAGE_FILE_MACHINE_I386` and `IMAGE_FILE_MACHINE_AMD64`.
const MACHINE_I386: u16 = 0x014C;
const MACHINE_AMD64: u16 = 0x8664;

/// `BOOL IsWow64Process2(HANDLE hProcess, USHORT *pProcessMachine, USHORT *pNativeMachine)`:
/// the process machine is `IMAGE_FILE_MACHINE_UNKNOWN` for a native process,
/// `IMAGE_FILE_MACHINE_I386` for a WoW64 one (D1128).
#[unsafe(no_mangle)]
pub extern "system" fn IsWow64Process2(process: Handle, process_machine: GuestPtr<u16>, native: GuestPtr<u16>) -> u32 {
    boolean(is_wow64(process).map(|wow64| {
        if !process_machine.is_null() {
            process_machine.write(if wow64 { MACHINE_I386 } else { 0 });
        }
        if !native.is_null() {
            native.write(MACHINE_AMD64);
        }
    }))
}

/// What `Wow64DisableWow64FsRedirection` saves: ntdll's word for whether the thread's
/// file-system redirection is off.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Redirection(usize);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Redirection {}

impl Redirection {
    const ON: Redirection = Redirection(0);
    const OFF: Redirection = Redirection(1);
}

/// `BOOL Wow64DisableWow64FsRedirection(PVOID *OldValue)`: the calling
/// thread's file-system redirection off (D1128). A 64-bit process has none:
/// `ERROR_INVALID_FUNCTION`, from `STATUS_NOT_IMPLEMENTED`.
#[unsafe(no_mangle)]
pub extern "system" fn Wow64DisableWow64FsRedirection(old: GuestPtr<Redirection>) -> u32 {
    boolean(check(ntdll::RtlWow64EnableFsRedirectionEx(Redirection::OFF, old)))
}

/// `BOOL Wow64RevertWow64FsRedirection(PVOID OlValue)`: the value
/// `Wow64DisableWow64FsRedirection` saved, back.
#[unsafe(no_mangle)]
pub extern "system" fn Wow64RevertWow64FsRedirection(value: Redirection) -> u32 {
    let mut old = Redirection::ON;
    boolean(check(ntdll::RtlWow64EnableFsRedirectionEx(value, GuestPtr::of(&mut old))))
}

/// `BOOLEAN Wow64EnableWow64FsRedirection(BOOLEAN Wow64FsEnableRedirection)`:
/// kernel32's older switch.
#[unsafe(no_mangle)]
pub extern "system" fn Wow64EnableWow64FsRedirection(enable: u8) -> u8 {
    boolean(check(ntdll::RtlWow64EnableFsRedirection(enable))) as u8
}

/// `BOOL FlushInstructionCache(HANDLE hProcess, LPCVOID lpBaseAddress, SIZE_T dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushInstructionCache(process: Handle, base: GuestPtr<u8>, size: usize) -> u32 {
    boolean(check(ntdll::NtFlushInstructionCache(process, base, size)))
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
pub extern "system" fn CloseHandle(h: Handle) -> u32 {
    boolean(check(ntdll::NtClose(h)))
}

/// `BOOL DuplicateHandle(HANDLE hSourceProcessHandle, HANDLE hSourceHandle,
/// HANDLE hTargetProcessHandle, LPHANDLE lpTargetHandle, DWORD dwDesiredAccess,
/// BOOL bInheritHandle, DWORD dwOptions)`: no place for the new handle is fine, and nobody
/// has it then (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn DuplicateHandle(
    source_process: Handle,
    source: Handle,
    target_process: Handle,
    target: GuestPtr<Handle>,
    access: u32,
    inherit: u32,
    options: u32,
) -> u32 {
    let attributes = if inherit != 0 { OBJ_INHERIT } else { 0 };
    let options = options & (dup::CLOSE_SOURCE | dup::SAME_ACCESS);
    let mut untold = Handle::NULL;
    let to = if target.is_null() { GuestPtr::of(&mut untold) } else { target };
    boolean(check(ntdll::NtDuplicateObject(source_process, source, target_process, to, access, attributes, options)))
}

/// `ObjectHandleFlagInformation`.
const HANDLE_FLAG_CLASS: u32 = 4;
const HANDLE_FLAG_INHERIT: u32 = 1;
const HANDLE_FLAG_PROTECT_FROM_CLOSE: u32 = 2;

fn handle_flags(h: Handle) -> R<ObjectHandleFlagInformation> {
    let mut f = ObjectHandleFlagInformation::default();
    let (at, size) = (GuestPtr::of(&mut f).cast(), size_of::<ObjectHandleFlagInformation>() as u32);
    check(ntdll::NtQueryObject(h, HANDLE_FLAG_CLASS, at, size, GuestPtr::null()))?;
    Ok(f)
}

/// `BOOL GetHandleInformation(HANDLE hObject, LPDWORD lpdwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn GetHandleInformation(h: Handle, flags: GuestPtr<u32>) -> u32 {
    boolean(handle_flags(h).map(|f| {
        let inherit = u32::from(f.inherit) * HANDLE_FLAG_INHERIT;
        flags.write(inherit | (u32::from(f.protect_from_close) * HANDLE_FLAG_PROTECT_FROM_CLOSE));
    }))
}

/// `BOOL SetHandleInformation(HANDLE hObject, DWORD dwMask, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SetHandleInformation(h: Handle, mask: u32, flags: u32) -> u32 {
    boolean(handle_flags(h).and_then(|mut f| {
        if mask & HANDLE_FLAG_INHERIT != 0 {
            f.inherit = (flags & HANDLE_FLAG_INHERIT != 0) as u8;
        }
        if mask & HANDLE_FLAG_PROTECT_FROM_CLOSE != 0 {
            f.protect_from_close = (flags & HANDLE_FLAG_PROTECT_FROM_CLOSE != 0) as u8;
        }
        let (at, size) = (GuestPtr::of(&mut f).cast(), size_of::<ObjectHandleFlagInformation>() as u32);
        check(ntdll::NtSetInformationObject(h, HANDLE_FLAG_CLASS, at, size))
    }))
}

/// Where the process parameters have the handle `STD_INPUT_HANDLE`, `STD_OUTPUT_HANDLE` or
/// `STD_ERROR_HANDLE`; `ERROR_INVALID_HANDLE` for another number.
pub(crate) fn std_handle(which: u32) -> R<GuestPtr<Handle>> {
    let p = ptr::process_parameters();
    let slot = match which {
        0xFFFF_FFF6 => field!(p, RtlUserProcessParameters.standard_input),
        0xFFFF_FFF5 => field!(p, RtlUserProcessParameters.standard_output),
        0xFFFF_FFF4 => field!(p, RtlUserProcessParameters.standard_error),
        _ => return Err(Win32::INVALID_HANDLE),
    };
    Ok(slot.cast())
}

/// `HANDLE GetStdHandle(DWORD nStdHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStdHandle(which: u32) -> Handle {
    or(std_handle(which).map(GuestPtr::read), CURRENT_PROCESS) // INVALID_HANDLE_VALUE, the same number
}

/// `BOOL SetStdHandle(DWORD nStdHandle, HANDLE hHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn SetStdHandle(which: u32, h: Handle) -> u32 {
    SetStdHandleEx(which, h, GuestPtr::null())
}

/// `BOOL SetStdHandleEx(DWORD nStdHandle, HANDLE hHandle, PHANDLE phPrevValue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetStdHandleEx(which: u32, h: Handle, previous: GuestPtr<Handle>) -> u32 {
    boolean(std_handle(which).map(|slot| {
        if !previous.is_null() {
            previous.write(slot.read());
        }
        slot.write(h);
    }))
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

// ------------------------------------------------------------ jobs and restarts

/// `BOOL IsProcessInJob(HANDLE ProcessHandle, HANDLE JobHandle, PBOOL
/// Result)` (D907): `NtIsProcessInJob`'s two success statuses as TRUE and
/// FALSE; its errors as the last error.
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessInJob(process: Handle, job: Handle, result: GuestPtr<u32>) -> u32 {
    let status = ntdll::NtIsProcessInJob(process, job);
    boolean(check(status).map(|()| result.write((status == NtStatus::PROCESS_IN_JOB).into())))
}

/// `RESTART_MAX_CMD_LINE`, the NUL counted (D1416).
const RESTART_MAX_CMD_LINE: usize = 1024;
/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`.
const NOT_FOUND: HResult = HResult(0x8007_0490);

/// This process's restart registration (D740 item 3). minwine has no Restart Manager or
/// error reporting to act on it, so it is only kept and reported.
struct Restart {
    line: Units,
    flags: u32,
}

static RESTART: SpinLock<Option<Restart>> = SpinLock::new(None);

/// `HRESULT RegisterApplicationRestart(PCWSTR pwzCommandline, DWORD
/// dwFlags)` (D740 item 3): kept for the process. A command line that does not
/// fit `RESTART_MAX_CMD_LINE` characters with its NUL is `E_INVALIDARG`; all flags are
/// taken, those without a name too (native run 52289337856). NULL is an empty
/// command line (doc).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterApplicationRestart(line: GuestPtr<u16>, flags: u32) -> HResult {
    let line = Text::optional(line).and_then(|line| units_of(line.as_ref().map_or(&[], Text::units)));
    match line {
        Ok(line) if line.len() < RESTART_MAX_CMD_LINE => {
            let before = RESTART.lock().replace(Restart { line, flags });
            drop(before);
            HResult::OK
        }
        Ok(_) => HResult::INVALID_ARG,
        Err(e) => e.into(),
    }
}

/// `HRESULT UnregisterApplicationRestart(void)` (D740 item 3): `S_OK`,
/// registered or not (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterApplicationRestart() -> HResult {
    let before = RESTART.lock().take();
    drop(before);
    set_last(Win32::SUCCESS);
    HResult::OK
}

/// `HRESULT GetApplicationRestartSettings(HANDLE hProcess, PWSTR
/// pwzCommandline, PDWORD pcchSize, PDWORD pdwFlags)` (D740 item 3): this
/// process's registration. Not registered: `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`
/// (doc), and nothing is written. A buffer smaller than the line and its NUL:
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)` with the size needed (doc),
/// the flags, and an empty string even for a size of 0. No buffer asks for the
/// size: a success if the size said 0 (D1416), else `E_INVALIDARG`, the size
/// written too (native run 52289337856). No place for the size and no process are
/// `E_INVALIDARG`.
/// Another process's registration is in that process only:
/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)` (`limit restart-other-process`).
#[unsafe(no_mangle)]
pub extern "system" fn GetApplicationRestartSettings(
    process: Handle,
    line: GuestPtr<u16>,
    size: GuestPtr<u32>,
    flags: GuestPtr<u32>,
) -> HResult {
    if size.is_null() || process.is_null() {
        return HResult::INVALID_ARG;
    }
    if let Err(e) = of_this_process(process) {
        return e.into();
    }
    // The program's memory is written after the lock is given back.
    let mut copy = [0; RESTART_MAX_CMD_LINE];
    let kept = RESTART.lock().as_ref().map(|r| {
        copy[..r.line.len()].copy_from_slice(&r.line);
        (r.line.len(), r.flags)
    });
    let Some((length, registered)) = kept else { return NOT_FOUND };
    // The NUL is in the copy already.
    let (told, room) = (&copy[..=length], size.read() as usize);
    size.write(told.len() as u32);
    if !flags.is_null() {
        flags.write(registered);
    }
    if line.is_null() {
        return if room == 0 { HResult::OK } else { HResult::INVALID_ARG };
    }
    if room < told.len() {
        line.write(0);
        return Win32::INSUFFICIENT_BUFFER.into();
    }
    GuestSlice::new(line, told.len()).copy_from(told);
    HResult::OK
}

/// `DWORD GetThreadErrorMode(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadErrorMode() -> u32 {
    sem_of_rtl(ntdll::RtlGetThreadErrorMode())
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
pub extern "system" fn SetThreadErrorMode(mode: u32, old: GuestPtr<u32>) -> u32 {
    if mode & !SEM_THREAD.iter().fold(0, |m, &(s, _)| m | s) != 0 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let rtl = SEM_THREAD.iter().filter(|&&(s, _)| mode & s != 0).fold(0, |m, &(_, r)| m | r);
    let mut previous = 0;
    boolean(check(ntdll::RtlSetThreadErrorMode(rtl, GuestPtr::of(&mut previous))).map(|()| {
        if !old.is_null() {
            old.write(sem_of_rtl(previous));
        }
    }))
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
