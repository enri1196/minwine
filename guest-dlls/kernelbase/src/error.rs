//! `FormatMessage`: messages from a string, a module's message table
//! (`FORMAT_MESSAGE_FROM_HMODULE`, through `RtlFindMessage`) or the system's
//! (`FORMAT_MESSAGE_FROM_SYSTEM`, the texts of the `win32-messages` crate,
//! D1115). `RtlFormatMessage` makes the text of them (D1451, run B43): the
//! W form writes into the program's buffer as it goes, the A form gives a whole
//! text or none.

use core::ffi::c_void;

use crate::answer::*;
use crate::handle::HModule;
use crate::imports::HeapBlock;
use crate::nt::{Param, imports as ntdll};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{self, Char, Text, Units};
use nt_types::NtStatus;

const ALLOCATE_BUFFER: u32 = 0x100;
const IGNORE_INSERTS: u32 = 0x200;
const FROM_STRING: u32 = 0x400;
const FROM_HMODULE: u32 = 0x800;
const FROM_SYSTEM: u32 = 0x1000;
const ARGUMENT_ARRAY: u32 = 0x2000;
const MAX_WIDTH_MASK: u32 = 0xFF;

const MR_MID_NOT_FOUND: Win32 = Win32(317);
/// `ERROR_NO_WORK_DONE`, of a message without a character.
const NO_WORK_DONE: Win32 = Win32(235);
const MUI_FILE_NOT_FOUND: Win32 = Win32(15100);
const MUI_FILE_NOT_LOADED: Win32 = Win32(15105);

/// `RT_MESSAGETABLE`.
const RT_MESSAGETABLE: u32 = 11;
/// The highest primary language [MS-LCID] assigns. `FormatMessage` calls 0x3FF,
/// 0x3333 and 0xFFFF invalid (D1262); that the limit lies here is inferred.
const LAST_LANGUAGE: u32 = 0x93;

/// The entry of message `id` of `module`'s message table (NULL: the program's, Learn).
/// Language 0 is any, in the loader's order; another one is only itself
/// (Learn). The errors are the status's: 1813 for no table, 1815 for no such
/// language, 317 for no such message.
fn module_message(module: HModule, id: u32, lang: u32) -> R<Text> {
    let module = if module.is_null() { crate::module::exe() } else { module };
    let mut entry = GuestPtr::null();
    check(ntdll::RtlFindMessage(module, RT_MESSAGETABLE, lang, id, GuestPtr::of(&mut entry)))?;
    // MESSAGE_RESOURCE_ENTRY: Length (with this header), Flags, the text,
    // NUL-padded; `RtlFindMessage` has checked that it is in the table.
    let head = entry.cast::<u16>();
    let bytes = usize::from(head.read()).saturating_sub(rtl::message_table::ENTRY_HEADER);
    let from = entry.add(rtl::message_table::ENTRY_HEADER);
    if head.add(1).read() == rtl::message_table::UNICODE {
        padded(GuestSlice::new(from.cast::<u16>(), bytes / 2))
    } else {
        padded(GuestSlice::new(from, bytes))
    }
}

/// The text of `entry` before its padding.
fn padded<T: Char>(entry: GuestSlice<T>) -> R<Text> {
    let n = entry.iter().position(|c| c == T::default()).unwrap_or(entry.len());
    Text::counted(GuestSlice::new(entry.ptr(), n))
}

/// The system's message `id` (D1115), which ends in a line break as Windows'
/// do. The texts are English (United States) only. A Windows with that
/// language alone answers for another one with the errors here, and not with
/// Learn's `ERROR_RESOURCE_LANG_NOT_FOUND` (D1159, a native run with 0x9,
/// 0x410, 0x7F, 0x809 and 0xFFFF, and D1262's with 0xC09 and 0x7; that they
/// stand for every English of another country and every other language is
/// inferred). The Italian of no country, 0x10, was `ERROR_MUI_FILE_NOT_LOADED`
/// in that run, for a reason that nothing shows; it is not followed here.
fn system_message(id: u32, lang: u32) -> R<Text> {
    match lang {
        0 | 0x409 => {}
        _ if lang & 0x3FF > LAST_LANGUAGE => return Err(Win32::INVALID_PARAMETER),
        9 => return Err(MUI_FILE_NOT_FOUND),
        _ if lang & 0x3FF == 9 => return Err(MUI_FILE_NOT_LOADED),
        _ => return Err(MUI_FILE_NOT_FOUND),
    }
    let message = win32_messages::text(id).ok_or(MR_MID_NOT_FOUND)?;
    let mut units = text::with_room(message.len() + 3)?;
    units.extend(message.encode_utf16().chain("\r\n".encode_utf16()));
    Ok(Text::ended(units))
}

/// The message a `FROM_HMODULE` or `FROM_SYSTEM` call names. With both, the
/// module's table first, then the system's (Learn).
fn table_message(flags: u32, module: HModule, id: u32, lang: u32) -> R<Text> {
    // Every sublanguage of LANG_NEUTRAL looks like 0 (inferred).
    let lang = if lang & 0x3FF == 0 { 0 } else { lang & 0xFFFF };
    if flags & FROM_HMODULE != 0 {
        let found = module_message(module, id, lang);
        if found.is_ok() || flags & FROM_SYSTEM == 0 {
            return found;
        }
    }
    system_message(id, lang)
}

/// The arguments of the inserts: a `va_list`, which is where the first one's address is, or
/// with `FORMAT_MESSAGE_ARGUMENT_ARRAY` the first one of an array.
type Arguments = GuestPtr<Param>;

/// How a message is made of its text, apart from the text itself.
#[derive(Clone, Copy)]
struct Form {
    flags: u32,
    /// The program's strings are bytes: `FormatMessageA`, also with a table's wide message
    /// (inferred).
    ansi: bool,
    arguments: Arguments,
}

impl Form {
    /// Format the text at `from` into `to`: how many units it has there, or `None` when they
    /// do not fit, and then as many as do.
    fn format(self, from: GuestPtr<u16>, to: GuestSlice<u16>) -> R<Option<usize>> {
        let Form { flags, ansi, arguments } = self;
        let is = |flag: u32| u8::from(flags & flag != 0);
        let mut written = 0u32;
        // More room than this is none that a message fills.
        let size = 2 * to.len().min(i32::MAX as usize) as u32;
        let status = ntdll::RtlFormatMessage(
            from,
            flags & MAX_WIDTH_MASK,
            is(IGNORE_INSERTS),
            ansi.into(),
            is(ARGUMENT_ARRAY),
            arguments,
            to.ptr(),
            size,
            GuestPtr::of(&mut written),
        );
        match status {
            NtStatus::BUFFER_OVERFLOW => Ok(None),
            // The length has the NUL in it.
            status => check(status).map(|()| Some(written as usize / 2 - 1)),
        }
    }

    /// The whole message, however long.
    fn whole(self, from: GuestPtr<u16>) -> R<Units> {
        let mut room = 500;
        loop {
            let (mut units, n) = ptr::keeping(text::zeroed(room)?, |units: &mut Units| {
                self.format(from, GuestSlice::new(ptr::start_of_mut(units), room))
            });
            if let Some(n) = n? {
                units.truncate(n);
                return Ok(units);
            }
            room *= 4;
        }
    }
}

/// A form of `FormatMessage`: what it does with its strings and with its answer.
trait Letter: Char {
    const ANSI: bool;
    /// `form` of the text at `from` to the program's `room`.
    fn give(form: Form, from: GuestPtr<u16>, room: GuestSlice<Self>) -> R<usize>;
    /// The program's text at `at`, for as long as `body` runs.
    fn source<S>(at: GuestPtr<Self>, body: impl FnOnce(GuestPtr<u16>) -> R<S>) -> R<S>;
    /// The units of the block that `FORMAT_MESSAGE_ALLOCATE_BUFFER` gives, when the text and
    /// its NUL have `n` and the program asks for `least`.
    fn block(n: usize, least: usize) -> usize;
}

impl Letter for u16 {
    const ANSI: bool = false;

    fn give(form: Form, from: GuestPtr<u16>, room: GuestSlice<u16>) -> R<usize> {
        if room.ptr().is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let n = form.format(from, room)?;
        if n.is_none() && !room.is_empty() {
            // What fits stays there.
            room.set(room.len() - 1, 0);
        }
        n.ok_or(Win32::INSUFFICIENT_BUFFER)
    }

    fn source<S>(at: GuestPtr<u16>, body: impl FnOnce(GuestPtr<u16>) -> R<S>) -> R<S> {
        body(at)
    }

    fn block(n: usize, least: usize) -> usize {
        n.max(least)
    }
}

impl Letter for u8 {
    const ANSI: bool = true;

    /// Windows counts in 16 bits here: the text, and the program's room (run B43).
    fn give(form: Form, from: GuestPtr<u16>, room: GuestSlice<u8>) -> R<usize> {
        let bytes = narrowed(&form.whole(from)?)?;
        if bytes.is_empty() {
            return Ok(0);
        }
        if bytes.len() >= usize::from(room.len() as u16) {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        let (bytes, ()) = ptr::keeping(bytes, |bytes| {
            text::put(room.ptr(), bytes);
            room.set(bytes.len(), 0);
        });
        Ok(bytes.len())
    }

    fn source<S>(at: GuestPtr<u8>, body: impl FnOnce(GuestPtr<u16>) -> R<S>) -> R<S> {
        let text = Text::new(at)?;
        if text.units().len() >= 0x7FFF {
            return Err(Win32::INVALID_PARAMETER);
        }
        ptr::keeping(text, |text| body(text.ptr())).1
    }

    fn block(n: usize, _least: usize) -> usize {
        n
    }
}

/// `units` in the ANSI code page: `ERROR_INVALID_PARAMETER` when they or their bytes, each
/// with a NUL, have no size of 16 bits.
fn narrowed(units: &[u16]) -> R<text::Bytes> {
    if units.len() >= 0x7FFF {
        return Err(Win32::INVALID_PARAMETER);
    }
    let bytes = text::narrowed(units)?;
    if bytes.len() >= 0xFFFF { Err(Win32::INVALID_PARAMETER) } else { Ok(bytes) }
}

/// The message of `form` and the text at `from` in a block for the program, which frees it.
fn allocated<T: Letter>(form: Form, from: GuestPtr<u16>, place: GuestPtr<GuestPtr<T>>, least: u32) -> R<usize> {
    let units = form.whole(from)?;
    if units.is_empty() {
        return Ok(0);
    }
    // Windows counts the bytes in 32 bits, and its room, in units, has one for the NUL.
    let least = least.wrapping_add(1);
    if least > u32::MAX / 2 {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    let n = if T::ANSI { narrowed(&units)?.len() } else { units.len() };
    let len = T::block(n + 1, least as usize);
    let block = HeapBlock::new((len * size_of::<T>()) as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    T::put(&units, block.ptr())?;
    block.ptr::<T>().add(n).write(T::default());
    let (block, ()) = ptr::keeping(block, |block| place.write(block.ptr()));
    // It is the program's now.
    block.into_ptr::<T>();
    Ok(n)
}

/// The shared body: the characters written without the NUL.
fn message<T: Letter>(
    source: GuestPtr<c_void>,
    [id, lang]: [u32; 2],
    buffer: GuestPtr<T>,
    size: u32,
    form: Form,
) -> R<u32> {
    let place = (form.flags & ALLOCATE_BUFFER != 0).then_some(buffer.cast::<GuestPtr<T>>());
    // The place has NULL whatever becomes of the call then (run B43).
    let begin = || place.map_or(Ok(()), |place| given(place).map(|place| place.write(GuestPtr::null())));
    let made = |from| match place {
        Some(place) => allocated(form, from, place, size),
        None => T::give(form, from, GuestSlice::new(buffer, size as usize)),
    };
    let n = if form.flags & FROM_STRING != 0 {
        T::source(source.cast(), |from| begin().and_then(|()| made(from)))
    } else {
        begin()?;
        if form.flags & (FROM_SYSTEM | FROM_HMODULE) == 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        let module = HModule::from_wide(source.addr()); // raw-address: the argument is a module or a text
        ptr::keeping(table_message(form.flags, module, id, lang)?, |text| made(text.ptr())).1
    }?;
    if n == 0 { Err(NO_WORK_DONE) } else { Ok(n as u32) }
}

/// `DWORD FormatMessageW(DWORD dwFlags, LPCVOID lpSource, DWORD dwMessageId,
/// DWORD dwLanguageId, LPWSTR lpBuffer, DWORD nSize, va_list *Arguments)`
#[unsafe(no_mangle)]
pub extern "system" fn FormatMessageW(
    flags: u32,
    source: GuestPtr<c_void>,
    id: u32,
    lang: u32,
    buffer: GuestPtr<u16>,
    size: u32,
    arguments: Arguments,
) -> u32 {
    or_zero(message(source, [id, lang], buffer, size, Form { flags, ansi: u16::ANSI, arguments }))
}

/// `DWORD FormatMessageA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FormatMessageA(
    flags: u32,
    source: GuestPtr<c_void>,
    id: u32,
    lang: u32,
    buffer: GuestPtr<u8>,
    size: u32,
    arguments: Arguments,
) -> u32 {
    or_zero(message(source, [id, lang], buffer, size, Form { flags, ansi: u8::ANSI, arguments }))
}
