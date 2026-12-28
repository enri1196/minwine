//! The environment and the command line, over the Rtl environment functions
//! (D1444).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, RtlUserProcessParameters, UnicodeString};

use crate::answer::*;
use crate::base;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::nt::PebLock;
use crate::nt::imports as ntdll;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::*;
use crate::touch;

/// `BOOL`'s 1.
const TRUE: u32 = 1;
const EQUALS: u16 = b'=' as u16;
/// The most units that a counted string has, a NUL among them.
const MOST: usize = 0x7FFF;

/// The program's text at `at`, where it is, as ntdll takes it: it is measured
/// once, and NULL is an empty one.
fn counted(at: GuestPtr<u16>) -> UnicodeString {
    if at.is_null() {
        return UnicodeString::default();
    }
    UnicodeString::terminated(BuffPtr::new(at.addr()), u16::length(at))
}

/// `room`, as ntdll takes a buffer for a string.
fn space(room: GuestSlice<u16>) -> UnicodeString {
    let bytes = (2 * room.len()).min(2 * MOST) as u16;
    UnicodeString { length: 0, maximum_length: bytes, buffer: BuffPtr::new(room.ptr().addr()) }
}

/// The value of the variable `name`.
fn value(name: &mut UnicodeString) -> N<Units> {
    let mut room = 256;
    loop {
        let mut units = zeroed::<u16>(room).map_err(|_| NtStatus::NO_MEMORY)?;
        let mut to = space(GuestSlice::new(ptr::start_of_mut(&mut units), room));
        let status = ntdll::RtlQueryEnvironmentVariable_U(GuestPtr::null(), GuestPtr::of(name), GuestPtr::of(&mut to));
        let n = usize::from(to.length) / 2;
        match status {
            // Another thread may set a longer one before it is asked again.
            NtStatus::BUFFER_TOO_SMALL if n >= room => room = n + 1,
            _ => {
                success(status)?;
                units.truncate(n);
                return Ok(units);
            }
        }
    }
}

/// The value of the variable `name`, one of our constants; `None` if it is not set,
/// or to nothing.
pub(crate) fn variable(name: &str) -> Option<Units> {
    let mut units: Units = with_room(name.len()).ok()?;
    units.extend(name.encode_utf16());
    value(&mut UnicodeString::counted(BuffPtr::of(&units), units.len())).ok().filter(|v| !v.is_empty())
}

/// `DWORD GetEnvironmentVariableW(LPCWSTR lpName, LPWSTR lpBuffer, DWORD nSize)`: the
/// length without the NUL, or the size needed with it.
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableW(name: GuestPtr<u16>, buffer: GuestPtr<u16>, size: u32) -> u32 {
    let mut name = counted(name);
    let room = GuestSlice::new(buffer, size as usize);
    let mut to = space(room);
    let status = ntdll::RtlQueryEnvironmentVariable_U(GuestPtr::null(), GuestPtr::of(&mut name), GuestPtr::of(&mut to));
    let n = usize::from(to.length) / 2;
    if status == NtStatus::BUFFER_TOO_SMALL || status == NtStatus::SUCCESS && n >= room.len() {
        return n as u32 + 1;
    }
    or_zero(check(status).map(|()| {
        room.set(n, 0);
        set_last(Win32::SUCCESS);
        n as u32
    }))
}

/// `DWORD GetEnvironmentVariableA(LPCSTR lpName, LPSTR lpBuffer, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetEnvironmentVariableA(name: GuestPtr<u8>, buffer: GuestPtr<u8>, size: u32) -> u32 {
    let room = GuestSlice::new(buffer, size as usize);
    touch!(name);
    touch_room(room);
    let get = || {
        let name = Text::optional(name)?;
        let value = value(&mut counted(ptr_of(&name))).map_err(of_status)?;
        let n = answer(&value, room)?;
        set_last(Win32::SUCCESS);
        Ok(n)
    };
    or_zero(get())
}

/// `BOOL SetEnvironmentVariableW(LPCWSTR lpName, LPCWSTR lpValue)`: NULL removes it.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableW(name: GuestPtr<u16>, value: GuestPtr<u16>) -> u32 {
    let (mut name, mut to) = (counted(name), counted(value));
    let to = if value.is_null() { GuestPtr::null() } else { GuestPtr::of(&mut to) };
    boolean(check(ntdll::RtlSetEnvironmentVariable(GuestPtr::null(), GuestPtr::of(&mut name), to)))
}

/// `BOOL SetEnvironmentVariableA(LPCSTR lpName, LPCSTR lpValue)`
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentVariableA(name: GuestPtr<u8>, value: GuestPtr<u8>) -> u32 {
    touch!(name, value);
    let set = || {
        let (name, value) = (Text::optional(name)?, Text::optional(value)?);
        if SetEnvironmentVariableW(ptr_of(&name), ptr_of(&value)) == TRUE { Ok(()) } else { Err(last()) }
    };
    boolean(set())
}

/// The process's block, its two NULs at the end among it, for as long as the PEB
/// lock is held.
pub(crate) fn block(_: &PebLock) -> GuestSlice<u16> {
    let at: GuestPtr<u16> =
        GuestPtr::new(nt_types::wide(field!(base::params(), RtlUserProcessParameters.environment).read()));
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

/// A copy of the process's block.
fn own_block() -> R<Units> {
    let lock = PebLock::take();
    copy_in(block(&lock), 0)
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
        let entries = block.split(|&c| c == 0).take_while(|entry| !entry.is_empty());
        // The name of a drive's directory begins with an equals sign.
        let named = |entry: &[u16]| entry.iter().skip(1).position(|&c| c == EQUALS).is_some_and(|i| i < MOST);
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
        let source = source.as_ref().map_or(&[][..], Text::units);
        let source = GuestSlice::new(ptr::start_of(source), source.len());
        let mut units: Units = zeroed(256)?;
        loop {
            let n = expand(source, GuestSlice::new(ptr::start_of_mut(&mut units), units.len()))?;
            if n <= units.len() {
                units.truncate(n - 1);
                break;
            }
            // Another thread may set a longer value before it is asked again.
            units = zeroed(n)?;
        }
        let bytes = u8::count(&units) + 1;
        let one_more = room.len() <= units.len() + 1;
        if one_more || room.len() < bytes {
            if !room.is_empty() {
                room.set(0, 0);
            }
            return Ok(bytes as u32 + u32::from(one_more));
        }
        answer(&units, room).map(|n| n + 1)
    };
    or_zero(expanded())
}

/// `LPWSTR GetCommandLineW(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCommandLineW() -> GuestPtr<u16> {
    field!(field!(base::params(), RtlUserProcessParameters.command_line), UnicodeString.buffer).read().into()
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
