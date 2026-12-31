//! The environment and the command line, over the Rtl environment functions
//! (D1444).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{RtlUserProcessParameters, UnicodeString};

use crate::answer::*;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::nt::PebLock;
use crate::nt::imports as ntdll;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::*;
use crate::touch;

const EQUALS: u16 = b'=' as u16;
/// The most units of a name, and of a value, that `SetEnvironmentStringsW` takes (run B27).
const MOST: usize = 0x7FFF;

/// The program's text at `at`, measured once; NULL is an empty one.
fn measured(at: GuestPtr<u16>) -> GuestSlice<u16> {
    GuestSlice::new(at, if at.is_null() { 0 } else { u16::length(at) })
}

/// The value of the variable `name`. It is as long as it was set (run B27): no counted
/// string holds one of more than 32,767 units.
fn value(name: GuestSlice<u16>) -> N<Units> {
    let mut room = 256;
    loop {
        let mut units = zeroed::<u16>(room).map_err(|_| NtStatus::NO_MEMORY)?;
        let (to, mut n) = (ptr::start_of_mut(&mut units), 0usize);
        let (none, length) = (GuestPtr::null(), GuestPtr::of(&mut n));
        match ntdll::RtlQueryEnvironmentVariable(none, name.ptr(), name.len(), to, room, length) {
            // Another thread may set a longer one before it is asked again.
            NtStatus::BUFFER_TOO_SMALL if n >= room => room = n + 1,
            status => {
                success(status)?;
                units.truncate(n);
                return Ok(units);
            }
        }
    }
}

/// The value of the variable `name`, one of our constants; `None` if it is not set.
pub(crate) fn setting(name: &str) -> Option<Units> {
    let mut units: Units = with_room(name.len()).ok()?;
    units.extend(name.encode_utf16());
    value(GuestSlice::new(ptr::start_of(&units), units.len())).ok()
}

/// [`setting`], `None` as well if it is set to nothing.
pub(crate) fn variable(name: &str) -> Option<Units> {
    setting(name).filter(|v| !v.is_empty())
}

/// The value of `name` to `room`: its length, or the size it needs.
fn get<T: Char>(name: GuestPtr<T>, room: GuestSlice<T>) -> R<u32> {
    touch!(name);
    touch_room(room);
    let name = Text::optional(name)?;
    let n = answer(&value(measured(ptr_of(&name))).map_err(of_status)?, room)?;
    set_last(Win32::SUCCESS);
    Ok(n)
}

/// `DWORD GetEnvironmentVariableW(LPCWSTR lpName, LPWSTR lpBuffer, DWORD nSize)`: the
/// length without the NUL, or the size needed with it.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableW(name: GuestPtr<u16>, buffer: GuestPtr<u16>, size: u32) -> u32 {
    // No place is one without room, but not in ANSI (run B30).
    or_zero(get(name, room_at(buffer, size)))
}

/// `DWORD GetEnvironmentVariableA(LPCSTR lpName, LPSTR lpBuffer, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableA(name: GuestPtr<u8>, buffer: GuestPtr<u8>, size: u32) -> u32 {
    or_zero(get(name, GuestSlice::new(buffer, size as usize)))
}

/// Set `name`; NULL for `value` removes it.
fn set<T: Char>(name: GuestPtr<T>, value: GuestPtr<T>) -> R<()> {
    touch!(name, value);
    let (name, value) = (Text::optional(name)?, Text::optional(value)?);
    let (name, value) = (measured(ptr_of(&name)), measured(ptr_of(&value)));
    check(ntdll::RtlSetEnvironmentVar(GuestPtr::null(), name.ptr(), name.len(), value.ptr(), value.len()))
}

/// `BOOL SetEnvironmentVariableW(LPCWSTR lpName, LPCWSTR lpValue)`: NULL removes it. No
/// name is error 87, where Windows raises an exception (run B27).
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableW(name: GuestPtr<u16>, value: GuestPtr<u16>) -> u32 {
    boolean(set(name, value))
}

/// `BOOL SetEnvironmentVariableA(LPCSTR lpName, LPCSTR lpValue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableA(name: GuestPtr<u8>, value: GuestPtr<u8>) -> u32 {
    boolean(set(name, value))
}

/// The process's block, its two NULs at the end among it, for as long as the PEB
/// lock is held.
pub(crate) fn block(_: &PebLock) -> GuestSlice<u16> {
    let at: GuestPtr<u16> =
        GuestPtr::new(nt_types::wide(field!(ptr::process_parameters(), RtlUserProcessParameters.environment).read()));
    let end = (0..).find(|&i| at.add(i).read() == 0 && at.add(i + 1).read() == 0).unwrap_or(0);
    GuestSlice::new(at, end + 2)
}

/// A copy of `text` that the program frees.
fn given_away<T: crate::ptr::Pod>(text: &[T]) -> R<GuestPtr<T>> {
    let block = HeapBlock::new(size_of_val(text) as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    let at = GuestPtr::new(block.into_raw());
    put(at, text);
    Ok(at)
}

/// A copy of the process's block. Nothing is allocated under the PEB lock: a thread that
/// has the process's heap locked may wait for it.
pub(crate) fn own_block() -> R<Units> {
    let mut copy: Units = zeroed(0)?;
    loop {
        let lock = PebLock::take();
        let block = block(&lock);
        if block.len() <= copy.len() {
            copy.truncate(block.len());
            block.read_into(&mut copy);
            return Ok(copy);
        }
        let needed = block.len();
        drop(lock);
        // Another thread may make it longer before it is looked at again.
        copy = zeroed(needed)?;
    }
}

/// `LPWCH GetEnvironmentStringsW(void)`: a copy, freed with
/// `FreeEnvironmentStringsW`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsW() -> GuestPtr<u16> {
    or(own_block().and_then(|block| given_away(&block)), GuestPtr::null())
}

/// `LPCH GetEnvironmentStringsA(void)` (also exported as
/// `GetEnvironmentStrings`): in the ANSI code page (D314), freed with
/// `FreeEnvironmentStringsA`.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentStringsA() -> GuestPtr<u8> {
    or(own_block().and_then(|block| given_away(&narrowed(&block)?)), GuestPtr::null())
}

/// `BOOL SetEnvironmentStringsW(LPWCH NewEnvironment)`: the block becomes the
/// environment. It is looked at first, and a bad one changes nothing (run B25): an
/// empty one, and an entry with no name or no equals sign, are refused. What comes
/// twice stays twice.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentStringsW(new: GuestPtr<u16>) -> u32 {
    let set = || {
        let at = given(new)?;
        let mut end = 0;
        while at.add(end).read() != 0 {
            end += u16::length(at.add(end)) + 1;
        }
        let mut block = copy_in(GuestSlice::new(at, end), 1)?;
        // Another thread may have written over the last entry's end since.
        if let Some(end) = block.last_mut() {
            *end = 0;
        }
        let entries = block.split(|&c| c == 0).take_while(|entry| !entry.is_empty());
        // The name of a drive's directory begins with an equals sign.
        let named = |entry: &[u16]| {
            let name = entry.iter().skip(1).position(|&c| c == EQUALS).map(|i| i + 1);
            name.is_some_and(|name| name <= MOST && entry.len() - name - 1 <= MOST)
        };
        if end == 0 || !entries.into_iter().all(named) {
            return Err(Win32::INVALID_PARAMETER);
        }
        block.push(0);
        check(ntdll::RtlSetEnvironmentStrings(ptr::start_of(&block), 2 * block.len()))
    };
    boolean(set())
}

/// `source` with the variables' values, if it fits `room`: the units that it takes
/// with the NUL.
fn expand(source: GuestSlice<u16>, room: GuestSlice<u16>) -> R<usize> {
    let mut needed = 0usize;
    let (none, count) = (GuestPtr::null(), GuestPtr::of(&mut needed));
    let status = ntdll::RtlExpandEnvironmentStrings(none, source.ptr(), source.len(), room.ptr(), room.len(), count);
    if status != NtStatus::BUFFER_TOO_SMALL {
        check(status)?;
    }
    Ok(needed)
}

/// `source` with the variables' values.
pub(crate) fn expanded(source: &[u16]) -> R<Text> {
    let source = GuestSlice::new(ptr::start_of(source), source.len());
    let mut units: Units = zeroed(256)?;
    loop {
        let n = expand(source, GuestSlice::new(ptr::start_of_mut(&mut units), units.len()))?;
        if n <= units.len() {
            units.truncate(n - 1);
            return Ok(Text::ended(units));
        }
        // Another thread may set a longer value before it is asked again.
        units = zeroed(n)?;
    }
}

/// `DWORD ExpandEnvironmentStringsW(LPCWSTR lpSrc, LPWSTR lpDst, DWORD nSize)`: the
/// units needed with the NUL, written or not. Neither text has a limit of 32,767
/// units (run B26).
#[unsafe(no_mangle)]
pub extern "system" fn ExpandEnvironmentStringsW(src: GuestPtr<u16>, dst: GuestPtr<u16>, size: u32) -> u32 {
    let length = if src.is_null() { 0 } else { u16::length(src) };
    or_zero(expand(GuestSlice::new(src, length), GuestSlice::new(dst, size as usize)).map(|n| n as u32))
}

/// `DWORD ExpandEnvironmentStringsA(LPCSTR lpSrc, LPSTR lpDst, DWORD nSize)`: the
/// bytes with the NUL, or as many and an empty text where they do not fit. Where not
/// even one more than the UTF-16 units would fit, it says one more (run B26, in 1252
/// and UTF-8).
#[unsafe(no_mangle)]
pub extern "system" fn ExpandEnvironmentStringsA(src: GuestPtr<u8>, dst: GuestPtr<u8>, size: u32) -> u32 {
    let room = GuestSlice::new(dst, size as usize);
    touch!(src);
    touch_room(room);
    let expanded = || {
        let source = Text::optional(src)?;
        let expanded = expanded(source.as_ref().map_or(&[], Text::units))?;
        let units = expanded.units();
        let bytes = u8::count(units) + 1;
        let one_more = room.len() <= units.len() + 1;
        if one_more || room.len() < bytes {
            if !room.is_empty() && !room.is_null() {
                room.set(0, 0);
            }
            return Ok(bytes as u32 + u32::from(one_more));
        }
        answer(units, room).map(|n| n + 1)
    };
    or_zero(expanded())
}

/// `LPWSTR GetCommandLineW(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineW() -> GuestPtr<u16> {
    field!(field!(ptr::process_parameters(), RtlUserProcessParameters.command_line), UnicodeString.buffer).read().into()
}

static COMMAND_LINE_A: AtomicU64 = AtomicU64::new(0);

/// `LPSTR GetCommandLineA(void)`: made once, in the ANSI code page. Every caller
/// gets the same address.
#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineA() -> GuestPtr<u8> {
    let make = || {
        let made = COMMAND_LINE_A.load(Ordering::Acquire);
        if made != 0 {
            return Ok(GuestPtr::new(made));
        }
        let line = Text::optional(GetCommandLineW())?;
        let mut line: Vec<u8, ProcessHeap> = narrowed(line.as_ref().map_or(&[], Text::units))?;
        line.push(0);
        let block = HeapBlock::new(line.len() as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        put(GuestPtr::new(block.addr()), &line);
        Ok(match COMMAND_LINE_A.compare_exchange(0, block.addr(), Ordering::AcqRel, Ordering::Acquire) {
            // Kept for the rest of the process.
            Ok(_) => GuestPtr::new(block.into_raw()),
            // Another thread's was first.
            Err(first) => GuestPtr::new(first),
        })
    };
    or(make(), GuestPtr::null())
}
