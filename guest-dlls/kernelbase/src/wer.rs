//! What a program tells Windows Error Reporting to add to its error reports,
//! and its recovery callback (D1305). Both are kept for the process and told
//! back; minwine makes no error reports, so nothing is collected and the
//! callback is not called (`limit wer-service`).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::ptr::{self, GuestPtr, GuestSlice, write_ptr, write_u32};
use guest_common::sync::SpinLock;
use nt_types::{Ptr, SPtr, wide};
use rtl::wer::{self as rules, Kind};

use crate::base::err;
use crate::imports::ProcessHeap;
use crate::process::{E_INVALIDARG, GetCurrentProcessId, GetLastError, hresult_of};

const S_OK: u32 = 0;
const E_FAIL: u32 = 0x8000_4005;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
/// `WER_E_NOT_FOUND`, of `ERROR_NOT_FOUND`.
const WER_E_NOT_FOUND: u32 = 0x8007_0490;
/// `WER_E_INVALID_STATE`, of `ERROR_INVALID_STATE`.
const WER_E_INVALID_STATE: u32 = 0x8007_139F;
const ERROR_FILENAME_EXCED_RANGE: u32 = 206;
const MAX_PATH: usize = 260;

type Text = Vec<u16, ProcessHeap>;

/// What tells an entry from the others of its kind.
#[derive(PartialEq)]
enum Id {
    Number(u64),
    Text(Text),
}

static ENTRIES: SpinLock<Option<Vec<(Kind, Id), ProcessHeap>>> = SpinLock::new(None);

/// One more entry. One registered already stays once (D1416). Only what
/// tells an entry from another is kept, since nothing reads the rest.
fn add(kind: Kind, id: Id) -> u32 {
    let mut entries = ENTRIES.lock();
    let entries = entries.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
    if entries.iter().any(|(k, i)| *k == kind && *i == id) {
        return S_OK;
    }
    if !rules::fits(entries.iter().map(|e| e.0), kind) {
        return hresult_of(err::INSUFFICIENT_BUFFER);
    }
    if entries.try_reserve(1).is_err() {
        return E_OUTOFMEMORY;
    }
    entries.push((kind, id));
    S_OK
}

fn remove(kind: Kind, id: Id) -> u32 {
    let mut entries = ENTRIES.lock();
    let found = entries.as_mut().and_then(|entries| {
        let at = entries.iter().position(|(k, i)| *k == kind && *i == id)?;
        Some(entries.swap_remove(at))
    });
    if found.is_some() { S_OK } else { WER_E_NOT_FOUND }
}

/// The string at `at`: `E_INVALIDARG` for NULL and for more than `most`
/// characters.
fn text(at: Ptr, most: usize) -> Result<Text, u32> {
    let at = wide(at);
    if at == 0 {
        return Err(E_INVALIDARG);
    }
    let units = GuestSlice::new(GuestPtr::<u16>::new(at), ptr::wcslen(at));
    if units.len() > most {
        return Err(E_INVALIDARG);
    }
    let mut t = Vec::new_in(ProcessHeap::new());
    t.try_reserve_exact(units.len()).map_err(|_| E_OUTOFMEMORY)?;
    t.extend(units.iter());
    Ok(t)
}

/// A path, compared without case (inferred), as it is given: a name alone is
/// not the file's path (D1416).
fn path(at: Ptr) -> Result<Id, u32> {
    let mut t = text(at, usize::MAX)?;
    t.iter_mut().for_each(|c| *c = rtl::case::upcase(*c));
    Ok(Id::Text(t))
}

/// `HRESULT WerRegisterMemoryBlock(PVOID pvAddress, DWORD dwSize)`: at most
/// `WER_MAX_MEM_BLOCK_SIZE` bytes (Learn). More, none and NULL are
/// `E_INVALIDARG` (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterMemoryBlock(address: Ptr, size: u32) -> u32 {
    if address == 0 || size == 0 || size > rules::BLOCK_SIZE {
        return E_INVALIDARG;
    }
    add(Kind::Memory, Id::Number(wide(address)))
}

/// `HRESULT WerUnregisterMemoryBlock(PVOID pvAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterMemoryBlock(address: Ptr) -> u32 {
    remove(Kind::Memory, Id::Number(wide(address)))
}

/// `HRESULT WerRegisterExcludedMemoryBlock(const void *address, DWORD size)`
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterExcludedMemoryBlock(address: Ptr, size: u32) -> u32 {
    if address == 0 || size == 0 {
        return E_INVALIDARG;
    }
    add(Kind::Excluded, Id::Number(wide(address)))
}

/// `HRESULT WerUnregisterExcludedMemoryBlock(const void *address)`: one that
/// is not registered is `WER_E_NOT_FOUND`, as in the other lists.
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterExcludedMemoryBlock(address: Ptr) -> u32 {
    remove(Kind::Excluded, Id::Number(wide(address)))
}

/// `HRESULT WerRegisterFile(PCWSTR pwzFile, WER_REGISTER_FILE_TYPE
/// regFileType, DWORD dwFlags)`: a user's document or another file. What is
/// outside of that is `E_INVALIDARG`, and a path that is `MAX_PATH` characters
/// long without its NUL `ERROR_FILENAME_EXCED_RANGE`; whether the file is there
/// is not looked at, nor whether it has a name (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterFile(file: Ptr, kind: u32, flags: u32) -> u32 {
    /// `WER_FILE_DELETE_WHEN_DONE | WER_FILE_ANONYMOUS_DATA`.
    const FLAGS: u32 = 3;
    if !(1..=2).contains(&kind) || flags & !FLAGS != 0 {
        return E_INVALIDARG;
    }
    if file != 0 && ptr::wcslen(wide(file)) >= MAX_PATH {
        return hresult_of(ERROR_FILENAME_EXCED_RANGE);
    }
    FILES.store(true, Ordering::Release);
    path(file).map_or_else(|e| e, |id| add(Kind::File, id))
}

/// Has the program registered a file? Before that, taking one back is `E_FAIL`
/// rather than `WER_E_NOT_FOUND` (D1416).
static FILES: AtomicBool = AtomicBool::new(false);

/// `HRESULT WerUnregisterFile(PCWSTR pwzFilePath)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterFile(file: Ptr) -> u32 {
    if file != 0 && !FILES.load(Ordering::Acquire) {
        return E_FAIL;
    }
    path(file).map_or_else(|e| e, |id| remove(Kind::File, id))
}

/// `HRESULT WerRegisterCustomMetadata(PCWSTR key, PCWSTR value)`
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterCustomMetadata(key: Ptr, value: Ptr) -> u32 {
    let given = text(key, MAX_PATH).and_then(|k| Ok((k, text(value, MAX_PATH)?)));
    match given {
        Ok((k, v)) if rules::key(&k) && rules::value(&v) => add(Kind::Metadata, Id::Text(k)),
        Ok(_) => E_INVALIDARG,
        Err(e) => e,
    }
}

/// `HRESULT WerUnregisterCustomMetadata(PCWSTR key)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterCustomMetadata(key: Ptr) -> u32 {
    text(key, MAX_PATH).map_or_else(|e| e, |k| remove(Kind::Metadata, Id::Text(k)))
}

/// `HRESULT WerRegisterAdditionalProcess(DWORD processId, DWORD
/// captureExtraInfoForThreadId)`: whether there is such a process or thread is
/// not looked at (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterAdditionalProcess(process: u32, _thread: u32) -> u32 {
    if process == 0 { E_INVALIDARG } else { add(Kind::Process, Id::Number(process.into())) }
}

/// `HRESULT WerUnregisterAdditionalProcess(DWORD processId)`
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterAdditionalProcess(process: u32) -> u32 {
    remove(Kind::Process, Id::Number(process.into()))
}

/// `HRESULT WerRegisterAppLocalDump(PCWSTR localAppDataRelativePath)`: for
/// packaged programs, which minwine has none of. Another has no place for the
/// dump, which is `WER_E_INVALID_STATE` (inferred from that code's text).
#[unsafe(no_mangle)]
pub extern "system" fn WerRegisterAppLocalDump(at: Ptr) -> u32 {
    text(at, rules::DUMP_PATH - 1).err().unwrap_or(WER_E_INVALID_STATE)
}

/// `HRESULT WerUnregisterAppLocalDump(void)`: there is none to cancel (`S_OK`
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WerUnregisterAppLocalDump() -> u32 {
    S_OK
}

/// The callback `RegisterApplicationRecoveryCallback` keeps: its address, its
/// parameter, the ping interval in milliseconds and the flags; zeroes for one
/// that was taken back.
static RECOVERY: SpinLock<Option<(u64, u64, u32, u32)>> = SpinLock::new(None);

/// minwine's private export behind kernel32's two registering functions,
/// which are code of kernel32's own on Windows: 0 takes the callback away.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_application_recovery(callback: Ptr, parameter: Ptr, ping: u32, flags: u32) {
    let mut kept = RECOVERY.lock();
    if callback != 0 {
        *kept = Some((wide(callback), wide(parameter), ping, flags));
    } else if kept.is_some() {
        *kept = Some((0, 0, 0, 0));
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
    process: SPtr,
    callback: Ptr,
    parameter: Ptr,
    ping: Ptr,
    flags: Ptr,
) -> u32 {
    if callback == 0 || parameter == 0 {
        return E_INVALIDARG;
    }
    match crate::create::GetProcessId(process) {
        0 => return hresult_of(GetLastError()),
        id if id != GetCurrentProcessId() => return hresult_of(err::NOT_SUPPORTED),
        _ => {}
    }
    let Some((at, with, interval, kept)) = *RECOVERY.lock() else { return WER_E_NOT_FOUND };
    write_ptr(wide(callback), at);
    write_ptr(wide(parameter), with);
    if ping != 0 {
        write_u32(wide(ping), interval);
    }
    if flags != 0 {
        write_u32(wide(flags), kept);
    }
    S_OK
}
