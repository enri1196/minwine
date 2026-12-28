//! What a program tells Windows Error Reporting to add to its error reports,
//! and its recovery callback (D1305). Both are kept for the process and told
//! back; minwine makes no error reports, so nothing is collected and the
//! callback is not called (`limit wer-service`).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use guest_common::sync::SpinLock;
use rtl::wer::{self as rules, Kind};

use crate::answer::{FILENAME_EXCED_RANGE, HResult, Win32};
use crate::handle::Handle;
use crate::list::{List, Node};
use crate::nt::Param;
use crate::process::of_this_process;
use crate::ptr::{FnPtr, GuestPtr};
use crate::text::{Char, Text, Units, units_of};

type H<T> = Result<T, HResult>;

const E_FAIL: HResult = HResult(0x8000_4005);
/// `WER_E_NOT_FOUND`, of `ERROR_NOT_FOUND`.
const NOT_FOUND: HResult = HResult(0x8007_0490);
/// `WER_E_INVALID_STATE`, of `ERROR_INVALID_STATE`.
const INVALID_STATE: HResult = HResult(0x8007_139F);
const MAX_PATH: usize = 260;

fn hresult(r: H<()>) -> HResult {
    r.err().unwrap_or(HResult::OK)
}

/// What tells an entry from the others of its kind.
#[derive(PartialEq)]
enum Id {
    /// The first byte of a block.
    Address(GuestPtr<u8>),
    Process(u32),
    Text(Units),
}

static ENTRIES: SpinLock<List<(Kind, Id)>> = SpinLock::new(List::new());

/// One more entry. One registered already stays once (D1416). Only what
/// tells an entry from another is kept, since nothing reads the rest.
fn add(kind: Kind, id: Id) -> H<()> {
    let node = Node::new((kind, id))?;
    let mut entries = ENTRIES.lock();
    if entries.iter().any(|there| *there == node.value) {
        return Ok(());
    }
    if !rules::fits(entries.iter().map(|e| e.0), kind) {
        return Err(Win32::INSUFFICIENT_BUFFER.into());
    }
    entries.push(node);
    Ok(())
}

fn remove(kind: Kind, id: Id) -> H<()> {
    let entry = (kind, id);
    let found = ENTRIES.lock().take(|there| *there == entry);
    found.map(drop).ok_or(NOT_FOUND)
}

/// The string at `at`: `E_INVALIDARG` for NULL and for more than `most`
/// characters.
fn text(at: GuestPtr<u16>, most: usize) -> H<Units> {
    let text = Text::optional(at)?.filter(|t| t.units().len() <= most).ok_or(HResult::INVALID_ARG)?;
    Ok(units_of(text.units())?)
}

/// A path, compared without case (inferred), as it is given: a name alone is
/// not the file's path (D1416).
fn path(at: GuestPtr<u16>) -> H<Id> {
    let mut t = text(at, usize::MAX)?;
    t.iter_mut().for_each(|c| *c = rtl::case::upcase(*c));
    Ok(Id::Text(t))
}

/// `HRESULT WerRegisterMemoryBlock(PVOID pvAddress, DWORD dwSize)`: at most
/// `WER_MAX_MEM_BLOCK_SIZE` bytes (Learn). More, none and NULL are
/// `E_INVALIDARG` (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterMemoryBlock(address: GuestPtr<u8>, size: u32) -> HResult {
    if address.is_null() || size == 0 || size > rules::BLOCK_SIZE {
        return HResult::INVALID_ARG;
    }
    hresult(add(Kind::Memory, Id::Address(address)))
}

/// `HRESULT WerUnregisterMemoryBlock(PVOID pvAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterMemoryBlock(address: GuestPtr<u8>) -> HResult {
    hresult(remove(Kind::Memory, Id::Address(address)))
}

/// `HRESULT WerRegisterExcludedMemoryBlock(const void *address, DWORD size)`
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterExcludedMemoryBlock(address: GuestPtr<u8>, size: u32) -> HResult {
    if address.is_null() || size == 0 {
        return HResult::INVALID_ARG;
    }
    hresult(add(Kind::Excluded, Id::Address(address)))
}

/// `HRESULT WerUnregisterExcludedMemoryBlock(const void *address)`: one that
/// is not registered is `WER_E_NOT_FOUND`, as in the other lists.
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterExcludedMemoryBlock(address: GuestPtr<u8>) -> HResult {
    hresult(remove(Kind::Excluded, Id::Address(address)))
}

/// `HRESULT WerRegisterFile(PCWSTR pwzFile, WER_REGISTER_FILE_TYPE
/// regFileType, DWORD dwFlags)`: a user's document or another file. What is
/// outside of that is `E_INVALIDARG`, and a path that is `MAX_PATH` characters
/// long without its NUL `ERROR_FILENAME_EXCED_RANGE`; whether the file is there
/// is not looked at, nor whether it has a name (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterFile(file: GuestPtr<u16>, kind: u32, flags: u32) -> HResult {
    /// `WER_FILE_DELETE_WHEN_DONE | WER_FILE_ANONYMOUS_DATA`.
    const FLAGS: u32 = 3;
    if !(1..=2).contains(&kind) || flags & !FLAGS != 0 {
        return HResult::INVALID_ARG;
    }
    if !file.is_null() && u16::length(file) >= MAX_PATH {
        return FILENAME_EXCED_RANGE.into();
    }
    FILES.store(true, Ordering::Release);
    hresult(path(file).and_then(|id| add(Kind::File, id)))
}

/// Has the program registered a file? Before that, taking one back is `E_FAIL`
/// rather than `WER_E_NOT_FOUND` (D1416).
static FILES: AtomicBool = AtomicBool::new(false);

/// `HRESULT WerUnregisterFile(PCWSTR pwzFilePath)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterFile(file: GuestPtr<u16>) -> HResult {
    if !file.is_null() && !FILES.load(Ordering::Acquire) {
        return E_FAIL;
    }
    hresult(path(file).and_then(|id| remove(Kind::File, id)))
}

/// `HRESULT WerRegisterCustomMetadata(PCWSTR key, PCWSTR value)`
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterCustomMetadata(key: GuestPtr<u16>, value: GuestPtr<u16>) -> HResult {
    crate::touch!(key, value);
    let given = text(key, MAX_PATH).and_then(|k| Ok((k, text(value, MAX_PATH)?)));
    hresult(given.and_then(|(key, value)| {
        let valid = rules::key(&key) && rules::value(&value);
        if valid { add(Kind::Metadata, Id::Text(key)) } else { Err(HResult::INVALID_ARG) }
    }))
}

/// `HRESULT WerUnregisterCustomMetadata(PCWSTR key)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterCustomMetadata(key: GuestPtr<u16>) -> HResult {
    hresult(text(key, MAX_PATH).and_then(|key| remove(Kind::Metadata, Id::Text(key))))
}

/// `HRESULT WerRegisterAdditionalProcess(DWORD processId, DWORD
/// captureExtraInfoForThreadId)`: whether there is such a process or thread is
/// not looked at (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterAdditionalProcess(process: u32, _thread: u32) -> HResult {
    hresult(if process == 0 { Err(HResult::INVALID_ARG) } else { add(Kind::Process, Id::Process(process)) })
}

/// `HRESULT WerUnregisterAdditionalProcess(DWORD processId)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterAdditionalProcess(process: u32) -> HResult {
    hresult(remove(Kind::Process, Id::Process(process)))
}

/// `HRESULT WerRegisterAppLocalDump(PCWSTR localAppDataRelativePath)`: for
/// packaged programs, which minwine has none of. Another has no place for the
/// dump, which is `WER_E_INVALID_STATE` (inferred from that code's text).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterAppLocalDump(at: GuestPtr<u16>) -> HResult {
    text(at, rules::DUMP_PATH - 1).err().unwrap_or(INVALID_STATE)
}

/// `HRESULT WerUnregisterAppLocalDump(void)`: there is none to cancel (`S_OK`
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterAppLocalDump() -> HResult {
    HResult::OK
}

// ------------------------------------------------------------ flags and modules

static FLAGS: AtomicU32 = AtomicU32::new(0);

/// `HRESULT WerSetFlags(DWORD dwFlags)` (D738): the process's Windows
/// Error Reporting flags, kept by kernelbase as `SetErrorMode`'s mode is.
/// minwine has no error reporting, so they change nothing else. Every
/// value is kept (inferred). `S_OK`.
#[unsafe(no_mangle)]
pub extern "system" fn WerSetFlags(flags: u32) -> HResult {
    FLAGS.store(flags, Ordering::Relaxed);
    HResult::OK
}

/// `HRESULT WerGetFlags(HANDLE hProcess, PDWORD pdwFlags)` (D738): this
/// process's flags (0 until `WerSetFlags`). A NULL `pdwFlags` is
/// `E_INVALIDARG` and a handle that is not a process's the query's error as
/// an HRESULT (inferred). Another process's flags are in that process
/// only, so asking for them is `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`
/// (`limit wer-other-process`).
#[unsafe(no_mangle)]
pub extern "system" fn WerGetFlags(process: Handle, flags: GuestPtr<u32>) -> HResult {
    if flags.is_null() {
        return HResult::INVALID_ARG;
    }
    match of_this_process(process) {
        Ok(()) => {
            flags.write(FLAGS.load(Ordering::Relaxed));
            HResult::OK
        }
        Err(e) => e.into(),
    }
}

/// `WER_MAX_REGISTERED_RUNTIME_EXCEPTION_MODULES`.
const MAX_MODULES: usize = 16;

/// A runtime exception module: its name as it was given, and the program's context.
#[derive(PartialEq)]
struct Module {
    name: Units,
    context: Param,
}

static MODULES: SpinLock<List<Module>> = SpinLock::new(List::new());

fn module(name: GuestPtr<u16>, context: Param) -> H<Module> {
    Ok(Module { name: text(name, usize::MAX)?, context })
}

/// `HRESULT WerRegisterRuntimeExceptionModule(PCWSTR
/// pwszOutOfProcessCallbackDll, PVOID pContext)` (D907): kept, once
/// for a name and a context, up to `WER_MAX_REGISTERED_RUNTIME_EXCEPTION_MODULES` (16),
/// past which it is `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)` (Learn).
/// minwine has no WER service, so a module is never loaded or called, as
/// `WerSetFlags`' flags change nothing (`limit wer-service`). NULL for the name
/// is `E_INVALIDARG`, any other name is taken (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterRuntimeExceptionModule(dll: GuestPtr<u16>, context: Param) -> HResult {
    hresult(module(dll, context).and_then(|module| {
        let node = Node::new(module)?;
        let mut modules = MODULES.lock();
        if modules.iter().any(|there| *there == node.value) {
            return Ok(());
        }
        if modules.iter().count() >= MAX_MODULES {
            return Err(Win32::INSUFFICIENT_BUFFER.into());
        }
        modules.push(node);
        Ok(())
    }))
}

/// `HRESULT WerUnregisterRuntimeExceptionModule(PCWSTR
/// pwszOutOfProcessCallbackDll, PVOID pContext)`: the module of this name
/// and context, else `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)` (native run
/// 52289337856; a name in capitals is another).
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterRuntimeExceptionModule(dll: GuestPtr<u16>, context: Param) -> HResult {
    hresult(module(dll, context).and_then(|module| {
        let found = MODULES.lock().take(|there| *there == module);
        found.map(drop).ok_or(Win32::FILE_NOT_FOUND.into())
    }))
}

// ------------------------------------------------------------ the recovery callback

/// `APPLICATION_RECOVERY_CALLBACK`.
pub type RecoveryCallback = extern "system" fn(Param) -> u32;

/// What `RegisterApplicationRecoveryCallback` keeps, the interval in milliseconds;
/// no callback for one that was taken back.
#[derive(Clone, Copy)]
struct Recovery {
    callback: FnPtr<RecoveryCallback>,
    parameter: Param,
    ping: u32,
    flags: u32,
}

static RECOVERY: SpinLock<Option<Recovery>> = SpinLock::new(None);

/// minwine's private export behind kernel32's two registering functions,
/// which are code of kernel32's own on Windows: 0 takes the callback away.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_application_recovery(
    callback: FnPtr<RecoveryCallback>,
    parameter: Param,
    ping: u32,
    flags: u32,
) {
    let mut kept = RECOVERY.lock();
    if !callback.is_null() {
        *kept = Some(Recovery { callback, parameter, ping, flags });
    } else if kept.is_some() {
        *kept = Some(Recovery { callback, parameter: Param::NONE, ping: 0, flags: 0 });
    }
}

/// `HRESULT GetApplicationRecoveryCallback(HANDLE hProcess,
/// APPLICATION_RECOVERY_CALLBACK *pRecoveryCallback, PVOID *ppvParameter, PDWORD
/// pdwPingInterval, PDWORD pdwFlags)`: this process's callback, its interval in
/// milliseconds as it was given (D1416; Learn says 100-nanosecond units).
/// Without one it is `ERROR_NOT_FOUND`'s, where Learn has `S_FALSE`; once one
/// was taken back it is `S_OK`, with NULL for the callback (that is inferred).
/// NULL for the callback is `E_INVALIDARG`; for the parameter too, and the other
/// two may be NULL (inferred); another process is as for
/// `GetApplicationRestartSettings`.
#[unsafe(no_mangle)]
pub extern "system" fn GetApplicationRecoveryCallback(
    process: Handle,
    callback: GuestPtr<FnPtr<RecoveryCallback>>,
    parameter: GuestPtr<Param>,
    ping: GuestPtr<u32>,
    flags: GuestPtr<u32>,
) -> HResult {
    if callback.is_null() || parameter.is_null() {
        return HResult::INVALID_ARG;
    }
    if let Err(e) = of_this_process(process) {
        return e.into();
    }
    let kept = *RECOVERY.lock();
    let Some(kept) = kept else { return NOT_FOUND };
    callback.write(kept.callback);
    parameter.write(kept.parameter);
    if !ping.is_null() {
        ping.write(kept.ping);
    }
    if !flags.is_null() {
        flags.write(kept.flags);
    }
    HResult::OK
}
