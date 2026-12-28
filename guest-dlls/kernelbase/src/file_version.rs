//! Version-file APIs (D181): raw PE reads, never load/execute the target.

// Shared with the host through `pe_core` (D682 item 5).
use pe_core::resource_file;

use crate::ansi;
use crate::answer::*;
use crate::file;
use crate::fileops::GetFileAttributesW;
use crate::owned::File;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::search;
use crate::text::*;
use crate::touch;

/// Open the file `name` for reading. With `search`, a bare name (no `\`, `/` or
/// drive) is looked for in the standard search order and is
/// `ERROR_FILE_NOT_FOUND` when no directory has it (D902); any other name,
/// and every name without `search`, is opened as it is.
fn open(name: Text, search: bool) -> R<File> {
    if name.units().is_empty() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let search = search && rtl::path::is_bare_name(name.units().iter().copied());
    let name = if search { search::standard(name.units())? } else { name };
    file::open_to_read(name.ptr())
}

/// The first bytes of an image read for its headers, and the most read
/// when its section table ends past them (D834).
const HEAD: u64 = 64 * 1024;
const HEAD_MAX: u64 = 16 * 1024 * 1024;
/// The most raw data of the resource section read (D834): a bound on
/// kernelbase's heap, not a Windows limit (`ERROR_NOT_ENOUGH_MEMORY`).
const RESOURCE_MAX: u32 = 256 * 1024 * 1024;

/// What the version lookup reads of the image `h` (D834): its headers
/// and the raw data of its resource section, as one buffer in which that
/// section's `PointerToRawData` names where the data now is
/// ([`resource_file::resource_ranges`]). Windows maps the file as a data
/// file and touches only these pages, so the file's size does not matter:
/// an image of any size, or with an overlay past 4 GiB, is read in a few
/// KiB (native run 48995863837). Headers that do not parse come back as
/// read, for `resource_file::version` to fail on as it fails on the whole
/// file.
fn resources(h: &File) -> R<Bytes> {
    let len = file::size(h.handle())?;
    let mut want = HEAD;
    loop {
        let n = len.min(want) as usize;
        let mut head = zeroed(n)?;
        file::read_at(h, 0, &mut head)?;
        let r = match resource_file::resource_ranges(&head) {
            Err(resource_file::PeError::Truncated) if (n as u64) < len && want < HEAD_MAX => {
                want = HEAD_MAX;
                continue;
            }
            Err(_) => return Ok(head),
            Ok(r) => r,
        };
        let Some(s) = r.section else {
            head.truncate(r.headers);
            return Ok(head);
        };
        if s.size > RESOURCE_MAX {
            return Err(Win32::NOT_ENOUGH_MEMORY);
        }
        // The data the file has; a section cut short stays short, and
        // the lookup fails on it as on the whole file.
        let data = len.saturating_sub(u64::from(s.offset)).min(u64::from(s.size)) as usize;
        let mut b: Bytes = zeroed(r.headers + data)?;
        b[..r.headers].copy_from_slice(&head[..r.headers]);
        file::read_at(h, u64::from(s.offset), &mut b[r.headers..])?;
        b[s.pointer_at..s.pointer_at + 4].copy_from_slice(&(r.headers as u32).to_le_bytes());
        return Ok(b);
    }
}

/// The file's bytes in a `Vec` of kernelbase's, which `ReadFile` fills in
/// place and the parsers then borrow (D688 rule 7: no view of guest memory).
/// No search: `CreateActCtx` (D315) and `GetFileMUIInfo` open the name as
/// given.
pub(crate) fn read_whole(name: Text) -> R<Bytes> {
    let file = open(name, false)?;
    let len = file::size(file.handle())?;
    // An explicit implementation limit, not a Windows file-size limit.
    if len > 256 * 1024 * 1024 {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    let mut bytes = zeroed(len as usize)?;
    file::read_at(&file, 0, &mut bytes)?;
    Ok(bytes)
}

/// `f` of the file's `VS_VERSIONINFO` block (its `wLength` bytes), or
/// the error. A file with no resource directory is
/// `ERROR_RESOURCE_TYPE_NOT_FOUND` (1813: observed, native run 48995863837,
/// D834); one without RT_VERSION `ERROR_RESOURCE_NAME_NOT_FOUND` (1814,
/// D197, not observed).
fn with_version<V>(name: Text, flags: u32, f: impl FnOnce(&[u8]) -> R<V>) -> R<V> {
    if flags & !7 != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let file = resources(&open(name, true)?)?;
    f(resource_file::version(&file).map_err(|e| {
        Win32(match e {
            resource_file::PeError::MissingResource => 1813,
            resource_file::PeError::MissingVersion => 1814,
            _ => 13,
        })
    })?)
}

/// The 4 bytes `GetFileVersionInfo(Ex)A` writes right after the block's
/// `wLength` bytes when the buffer has the room `GetFileVersionInfoSizeA`
/// asks for (D767). The ANSI copies of the strings follow them, each at its
/// wide value's offset in the block, so each has the wide value's own bytes
/// of room. These bytes are minwine's own mark: what Windows writes in the
/// room besides the strings is not observed (inferred).
const ANSI_ROOM: [u8; 4] = *b"ANSI";

/// The string of `n` units at `at` of `block` in the ANSI code page (D314), its NUL
/// among them when it has one. `None` when that, with a NUL, needs more than the `2n`
/// bytes the wide value has (UTF-8 can: inferred to fail).
fn ansi_value(block: &[u8], at: usize, n: u32) -> R<Option<Bytes>> {
    let room = 2 * n as usize;
    let Some(wide) = block.get(at..at + room) else { return Ok(None) };
    let units = || wide.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c));
    let nul = units().next_back() != Some(0);
    if ansi::encode_len(units()) + usize::from(nul) > room {
        return Ok(None);
    }
    let mut bytes = with_room(room)?;
    ansi::encode(units(), |b| bytes.push(b));
    Ok(Some(bytes))
}

/// How much room there is asked for a block of `n` bytes.
fn wanted(n: usize) -> usize {
    2 * n + 4
}

/// Copy the block `v` to `out` for the ANSI functions (D767).
/// With room for the 2n + 4 bytes `GetFileVersionInfoSizeA` gave, the room
/// after the block gets [`ANSI_ROOM`] and each `\StringFileInfo` string in
/// the ANSI code page, NUL-terminated, at its wide value's offset; the rest
/// of the room is zero. A shorter buffer gets the block as the wide
/// functions copy it, and no mark.
fn ansi_block(v: &[u8], out: GuestSlice<u8>) -> R<()> {
    if out.len() < wanted(v.len()) {
        wide_block(v, out)?;
        if out.len() >= v.len() + ANSI_ROOM.len() {
            put(out.ptr().add(v.len()), &[0; ANSI_ROOM.len()]);
        }
        return Ok(());
    }
    let mut all: Bytes = zeroed(wanted(v.len()))?;
    let (block, room) = all.split_at_mut(v.len());
    block.copy_from_slice(v);
    let (mark, strings) = room.split_at_mut(ANSI_ROOM.len());
    mark.copy_from_slice(&ANSI_ROOM);
    let mut done = Ok(());
    resource_file::string_values(v, |at, n| match ansi_value(v, at, n) {
        Ok(Some(value)) => strings[at..at + value.len()].copy_from_slice(&value),
        Ok(None) => {}
        Err(e) => done = Err(e),
    });
    done?;
    put(out.ptr(), &all);
    Ok(())
}

/// Copy the block `v` to `out`, as much as there is room for, for the wide functions
/// (D768).
fn wide_block(v: &[u8], out: GuestSlice<u8>) -> R<()> {
    put(out.ptr(), &v[..v.len().min(out.len())]);
    if out.len() >= wanted(v.len()) {
        GuestSlice::new(out.ptr().add(v.len()), wanted(v.len()) - v.len()).fill(0);
    }
    Ok(())
}

fn info_size<T: Char>(flags: u32, name: GuestPtr<T>, handle: GuestPtr<u32>) -> R<u32> {
    if !handle.is_null() {
        handle.write(0);
    }
    let name = Text::new(given(name)?)?;
    with_version(name, flags, |v| Ok(wanted(v.len()) as u32))
}

fn info<T: Char>(
    flags: u32,
    name: GuestPtr<T>,
    out: GuestSlice<u8>,
    copied: impl FnOnce(&[u8], GuestSlice<u8>) -> R<()>,
) -> u32 {
    let info = || {
        if out.is_null() || out.is_empty() {
            return Err(Win32::INVALID_PARAMETER);
        }
        touch_room(out);
        with_version(Text::new(given(name)?)?, flags, |v| copied(v, out))
    };
    boolean(info())
}

/// The room a program says it has at `out`.
fn room(out: GuestPtr<u8>, size: u32) -> GuestSlice<u8> {
    GuestSlice::new(out, size as usize)
}

/// The flags of the functions without them: `FILE_VER_GET_NEUTRAL`.
const NEUTRAL: u32 = 2;

/// `DWORD GetFileVersionInfoSizeExW(DWORD dwFlags, LPCWSTR lpwstrFilename,
/// LPDWORD lpdwHandle)`: twice the block's size plus 4, as the A size is
/// (D767); Windows answered the W size equal to the A size in native run
/// 48503769901 (D768). 0 when there is no block.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeExW(flags: u32, name: GuestPtr<u16>, handle: GuestPtr<u32>) -> u32 {
    or_zero(info_size(flags, name, handle))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeW(name: GuestPtr<u16>, handle: GuestPtr<u32>) -> u32 {
    or_zero(info_size(NEUTRAL, name, handle))
}

/// `BOOL GetFileVersionInfoExW(DWORD dwFlags, LPCWSTR lpwstrFilename, DWORD
/// dwHandle, DWORD dwLen, LPVOID lpData)`: the block, truncated to `dwLen`.
/// With the 2n + 4 bytes `GetFileVersionInfoSizeExW` asks for, the n + 4
/// bytes of room after the block are zero (D768): what Windows writes there
/// is not observed (inferred), and with no [`ANSI_ROOM`] mark
/// `VerQueryValueA` fails a string on this block, as D767 has it. A
/// shorter buffer gets the block alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoExW(
    flags: u32,
    name: GuestPtr<u16>,
    _handle: u32,
    size: u32,
    out: GuestPtr<u8>,
) -> u32 {
    info(flags, name, room(out, size), wide_block)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoW(name: GuestPtr<u16>, _handle: u32, size: u32, out: GuestPtr<u8>) -> u32 {
    info(NEUTRAL, name, room(out, size), wide_block)
}

/// `DWORD GetFileVersionInfoSizeExA(DWORD dwFlags, LPCSTR lptstrFilename,
/// LPDWORD lpdwHandle)`: twice the block's size plus 4, room for the ANSI
/// copies of its strings (D767; Windows answered 2n + 4 in native run
/// 48496565596). The wide size, which is the same (D768).
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeExA(flags: u32, name: GuestPtr<u8>, handle: GuestPtr<u32>) -> u32 {
    or_zero(info_size(flags, name, handle))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeA(name: GuestPtr<u8>, handle: GuestPtr<u32>) -> u32 {
    or_zero(info_size(NEUTRAL, name, handle))
}

/// `BOOL GetFileVersionInfoExA(DWORD dwFlags, LPCSTR lpwstrFilename, DWORD
/// dwHandle, DWORD dwLen, LPVOID lpData)`: the block, and with the room
/// `GetFileVersionInfoSizeExA` asks for, the ANSI copies of its strings
/// that `VerQueryValueA` answers (D767, [`ansi_block`]).
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoExA(
    flags: u32,
    name: GuestPtr<u8>,
    _handle: u32,
    size: u32,
    out: GuestPtr<u8>,
) -> u32 {
    info(flags, name, room(out, size), ansi_block)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoA(name: GuestPtr<u8>, _handle: u32, size: u32, out: GuestPtr<u8>) -> u32 {
    info(NEUTRAL, name, room(out, size), ansi_block)
}

// Private app-file placement only. Shared-system policy and in-use detection
// are still unsupported; the public status is partial, never a success stub.

/// `VFF_BUFFTOOSMALL`, which every failure is.
const BUFFER_TOO_SMALL: u32 = 4;

/// `path` to the room at `to`, whose size is at `size`: how much it needs, with the
/// NUL, is stored there. Whether it is all there.
fn answer_directory<T: Char>(path: &[u16], to: GuestPtr<T>, size: GuestPtr<u32>) -> R<bool> {
    let have = size.read();
    let room = room_at(to, have);
    if let Some(most) = room.len().checked_sub(1) {
        let part = T::start_of(path, most);
        T::put(part, room.ptr())?;
        room.set(T::count(part), T::default());
    }
    let needed = T::count(path) as u32 + 1;
    size.write(needed);
    Ok(have >= needed)
}

/// What `VerFindFile` is asked: where the file `name` is now and where it should go.
struct Find<T> {
    flags: u32,
    name: GuestPtr<T>,
    app: GuestPtr<T>,
    now: GuestPtr<T>,
    now_size: GuestPtr<u32>,
    there: GuestPtr<T>,
    there_size: GuestPtr<u32>,
}

fn find_file<T: Char>(asked: &Find<T>) -> R<u32> {
    if asked.flags != 0 {
        return Err(Win32::CALL_NOT_IMPLEMENTED);
    }
    let (now_size, there_size) = (given(asked.now_size)?, given(asked.there_size)?);
    let (name, app) = (given(asked.name)?, given(asked.app)?);
    for (to, size) in [(asked.now, now_size), (asked.there, there_size)] {
        touch_out(size);
        touch_room(room_at(to, size.read()));
    }
    touch!(name, app);
    let (name, app) = (Text::new(name)?, Text::new(app)?);
    let mut path = units_with(app.units(), name.units().len() + 2)?;
    path.push(u16::from(b'\\'));
    path.extend_from_slice(name.units());
    let exists = GetFileAttributesW(Text::ended(path).ptr()) != u32::MAX;
    let now = answer_directory(if exists { app.units() } else { &[] }, asked.now, now_size)?;
    let there = answer_directory(app.units(), asked.there, there_size)?;
    Ok(if now && there { 0 } else { BUFFER_TOO_SMALL })
}

/// `DWORD VerFindFileW(DWORD uFlags, LPCWSTR szFileName, LPCWSTR szWinDir, LPCWSTR szAppDir,
/// LPWSTR szCurDir, PUINT puCurDirLen, LPWSTR szDestDir, PUINT puDestDirLen)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn VerFindFileW(
    flags: u32,
    name: GuestPtr<u16>,
    _windows: GuestPtr<u16>,
    app: GuestPtr<u16>,
    now: GuestPtr<u16>,
    now_size: GuestPtr<u32>,
    there: GuestPtr<u16>,
    there_size: GuestPtr<u32>,
) -> u32 {
    or(find_file(&Find { flags, name, app, now, now_size, there, there_size }), BUFFER_TOO_SMALL)
}

/// `DWORD VerFindFileA(DWORD uFlags, LPCSTR szFileName, LPCSTR szWinDir, LPCSTR szAppDir,
/// LPSTR szCurDir, PUINT puCurDirLen, LPSTR szDestDir, PUINT puDestDirLen)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn VerFindFileA(
    flags: u32,
    name: GuestPtr<u8>,
    _windows: GuestPtr<u8>,
    app: GuestPtr<u8>,
    now: GuestPtr<u8>,
    now_size: GuestPtr<u32>,
    there: GuestPtr<u8>,
    there_size: GuestPtr<u32>,
) -> u32 {
    or(find_file(&Find { flags, name, app, now, now_size, there, there_size }), BUFFER_TOO_SMALL)
}

/// A block of `GetFileVersionInfo`'s, which begins with its length as a `u16`. ANSI
/// strings may be behind it ([`ANSI_ROOM`]).
pub enum VersionBlock {}

/// A value of a block: a copy of the block, where the value is in it, and its
/// `wValueLength`.
struct Value {
    block: Bytes,
    at: usize,
    length: u32,
}

impl Value {
    /// The one that `path` names, if it is there.
    fn find(block: GuestPtr<VersionBlock>, path: &[u16]) -> R<Option<Value>> {
        let size = block.cast::<u16>().read();
        let mut copy = copy_in(GuestSlice::new(block.cast::<u8>(), size.into()), 0)?;
        // The length was read before: the copy says the same.
        if let Some(head) = copy.get_mut(..2) {
            head.copy_from_slice(&size.to_le_bytes());
        }
        let found = resource_file::query_value(&copy, path);
        Ok(found.map(|(at, length)| Value { block: copy, at, length }))
    }
}

/// Does `path` name one of the strings, `\StringFileInfo\...`?
fn names_string(path: &[u16]) -> bool {
    let key = b"StringFileInfo";
    let start = path.iter().take_while(|&&c| c == u16::from(b'\\')).count();
    path[start..].len() >= key.len()
        && path[start..].iter().zip(key).all(|(&c, k)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(k)))
}

/// `VerQueryValue`: where the value is, to `out`, and its length, to `length`. FALSE
/// with the last error as it was when the block does not have it.
fn query<T: Char>(
    block: GuestPtr<VersionBlock>,
    path: GuestPtr<T>,
    out: GuestPtr<GuestPtr<u8>>,
    length: GuestPtr<u32>,
    value: impl FnOnce(&Value, &[u16]) -> R<Option<(usize, u32)>>,
) -> u32 {
    let query = || {
        touch_out(out);
        touch_out(length);
        let path = Text::new(path)?;
        let Some(found) = Value::find(block, path.units())? else { return Ok(None) };
        value(&found, path.units())
    };
    if block.is_null() || path.is_null() {
        return 0;
    }
    or_zero(query().map(|found| {
        let Some((at, n)) = found else { return 0 };
        if !out.is_null() {
            out.write(block.cast::<u8>().add(at));
        }
        if !length.is_null() {
            length.write(n);
        }
        1
    }))
}

/// `BOOL VerQueryValueW(LPCVOID pBlock, LPCWSTR lpSubBlock, LPVOID
/// *lplpBuffer, PUINT puLen)` (D740 item 1): the value of the node the
/// path names, as a pointer into the block and its `wValueLength`.
#[unsafe(no_mangle)]
pub extern "system" fn VerQueryValueW(
    block: GuestPtr<VersionBlock>,
    path: GuestPtr<u16>,
    out: GuestPtr<GuestPtr<u8>>,
    length: GuestPtr<u32>,
) -> u32 {
    query(block, path, out, length, |value, _| Ok(Some((value.at, value.length))))
}

/// `BOOL VerQueryValueA(LPCVOID pBlock, LPCSTR lpSubBlock, LPVOID
/// *lplpBuffer, PUINT puLen)`: the path through the ANSI code page, then
/// `VerQueryValueW` (D764). The binary values (`\`, the
/// `VS_FIXEDFILEINFO`, and `\VarFileInfo\...`) are the same in both. A
/// `\StringFileInfo\...` string is its ANSI copy in the room after the
/// block (D767, [`ansi_block`]; Windows answered the string in ANSI in
/// native run 48496565596), its length the copy's bytes; a block without
/// the mark in that room (from the wide functions, whose room is zero
/// (D768), or a short buffer) fails. A node there with no value (a table)
/// answers as in `VerQueryValueW`.
#[unsafe(no_mangle)]
pub extern "system" fn VerQueryValueA(
    block: GuestPtr<VersionBlock>,
    path: GuestPtr<u8>,
    out: GuestPtr<GuestPtr<u8>>,
    length: GuestPtr<u32>,
) -> u32 {
    query(block, path, out, length, |value, path| {
        if !names_string(path) || value.length == 0 {
            return Ok(Some((value.at, value.length)));
        }
        // The mark that `GetFileVersionInfo(Ex)A` leaves behind the block.
        let strings = value.block.len() + ANSI_ROOM.len();
        let mut mark = [0; ANSI_ROOM.len()];
        GuestSlice::new(block.cast::<u8>().add(value.block.len()), mark.len()).read_into(&mut mark);
        if mark != ANSI_ROOM {
            return Ok(None);
        }
        let text = ansi_value(&value.block, value.at, value.length)?;
        Ok(text.map(|text| (strings + value.at, text.len() as u32)))
    })
}
