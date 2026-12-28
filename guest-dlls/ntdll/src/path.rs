//! DOS paths and the current directory (M4, D56) over `rtl::path`:
//! `RtlGetFullPathName_U`, `RtlDosPathNameToNtPathName_U` and friends,
//! `RtlGetCurrentDirectory_U`, `RtlSetCurrentDirectory_U`, and the name
//! expression matching of `rtl::wildcard`.
//!
//! The rtl functions work on aligned slices of ntdll's own ([`crate::text`]):
//! guest buffers may be unaligned.

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::abi::{BuffPtr, Curdir, IoStatusBlock, ObjectAttributes, RtlUserProcessParameters, UnicodeString};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, options, share};
use nt_types::{NtStatus, pick};
use rtl::path::{self, PathError, PathType};

use crate::heap::HeapBlock;
use crate::process::hold_peb;
use crate::ptr::{self, GuestPtr, GuestSlice, wide_str};
use crate::stubs;
use crate::text::{self, Text, copied, copied_all, counted, gathered};

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const COLON: u16 = b':' as u16;

/// `RTL_RELATIVE_NAME_U`: the name below a directory that is open. It is empty
/// here always, for the NT path is absolute.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RelativeName {
    pub relative_name: UnicodeString,
    pub containing_directory: Handle,
    /// A reference of the current directory's, for `RtlReleaseRelativeName`.
    pub current_directory: GuestPtr<u8>,
}
const _: () = assert!(size_of::<RelativeName>() == pick(32, 16));

impl RelativeName {
    const NONE: RelativeName = RelativeName {
        relative_name: UnicodeString { length: 0, maximum_length: 0, buffer: BuffPtr::null() },
        containing_directory: Handle::NULL,
        current_directory: GuestPtr::null(),
    };
}

/// An NT path, as `RtlDosPathNameToNtPathName_U*` makes one: the
/// `UNICODE_STRING` and the process-heap block that is its buffer, freed
/// when the path is dropped (a program frees it with
/// `RtlFreeUnicodeString`).
pub(crate) struct NtPath {
    string: UnicodeString,
    buffer: HeapBlock,
}

impl NtPath {
    /// The NT path of the DOS path `name`, and the index of its file part.
    fn new(name: &[u16]) -> Result<(NtPath, Option<usize>), NtStatus> {
        let directory = directory_for(name)?;
        let mut units = text::zeroed(path::scratch_len(name, &directory))?;
        let (len, file_part) = path::nt_path(name, &directory, &mut units).map_err(status)?;
        if len <= LONGEST_DEVICE && !device_has_directory(name) {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        let bytes = 2 * (len + 1);
        let buffer = HeapBlock::new(bytes as u64).ok_or(NtStatus::NO_MEMORY)?;
        let to = buffer.start::<u16>();
        GuestSlice::new(to, len).copy_from(&units[..len]);
        to.add(len).write(0);
        let string = UnicodeString {
            length: bytes as u16 - 2,
            maximum_length: bytes as u16,
            buffer: BuffPtr::new(to.addr()), // raw-address: `BuffPtr` has numbers
        };
        Ok((NtPath { string, buffer }, file_part))
    }

    /// The NT path of the NUL-terminated DOS path at `dos`.
    pub(crate) fn of_dos(dos: GuestPtr<u16>) -> Result<NtPath, NtStatus> {
        NtPath::new(&copied(text::terminated(dos))?).map(|(path, _)| path)
    }

    /// The attributes that name this path, case-insensitively, for an
    /// open or a query while the path lives.
    pub(crate) fn attributes(&mut self) -> ObjectAttributes {
        ObjectAttributes::new(GuestPtr::of(&mut self.string).addr(), OBJ_CASE_INSENSITIVE) // raw-address: `ObjectAttributes` has numbers
    }

    /// Hand the string to the program, which frees its buffer.
    fn into_raw(self) -> UnicodeString {
        let _ = self.buffer.into_raw();
        self.string
    }
}

/// The units of `\??\CONOUT$`: no device's NT path is longer.
const LONGEST_DEVICE: usize = 11;

/// Is the directory there that `name` puts its device in, if it is one
/// (`C:\x\NUL`)? Without it Windows takes the name for none, but for
/// `RtlGetFullPathName_U` (native run 52296322397). A file will do for the
/// directory (native run 52300446164).
pub(crate) fn device_has_directory(name: &[u16]) -> bool {
    let Some((start, _)) = path::dos_device(name) else { return true };
    let mut directory = &name[..start];
    // Without the separators at its end, but for a root's.
    while let [rest @ .., last, BACKSLASH | SLASH] = directory
        && *last != COLON
    {
        directory = &directory[..rest.len() + 1];
    }
    directory.is_empty() || directory.ends_with(&[COLON]) || exists(directory)
}

/// The process parameters' `CurrentDirectory`, for the holder of the PEB lock.
fn current_directory() -> GuestPtr<Curdir> {
    field!(ptr::process_parameters(), RtlUserProcessParameters.current_directory)
}

/// The current directory's DOS path (with its trailing `\`), and its handle.
pub(crate) fn directory() -> Result<(Text, Handle), NtStatus> {
    let mut handle = Handle::NULL;
    let text = gathered(|room| {
        let _peb = hold_peb();
        let at = current_directory();
        handle = field!(at, Curdir.handle).cast::<Handle>().read();
        text::fit(counted(field!(at, Curdir.dos_path).read()), room)
    })?;
    Ok((text, handle))
}

/// The current directory, if the full path of `name` depends on it; else
/// nothing.
fn directory_for(name: &[u16]) -> Result<Text, NtStatus> {
    match path::path_type(name) {
        PathType::DriveRelative | PathType::Rooted | PathType::Relative => directory().map(|(text, _)| text),
        _ => text::with_room(0),
    }
}

/// The current directory without its trailing `\`, which only a root (`C:\`)
/// keeps.
pub(crate) fn directory_name() -> Result<Text, NtStatus> {
    let (mut text, _) = directory()?;
    if text.len() > 3 && text.last() == Some(&BACKSLASH) {
        text.pop();
    }
    Ok(text)
}

fn status(e: PathError) -> NtStatus {
    match e {
        PathError::Invalid => NtStatus::OBJECT_NAME_INVALID,
        PathError::TooLong => NtStatus::NAME_TOO_LONG,
        PathError::Scratch => NtStatus::NO_MEMORY,
    }
}

/// `RTL_PATH_TYPE RtlDetermineDosPathNameType_U(PCWSTR Path)`: reads no more of
/// the path than its type depends on, as Windows (native run 52278967522).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDetermineDosPathNameType_U(p: GuestPtr<u16>) -> PathType {
    path::type_of((0..).map(|i| p.add(i).read()))
}

/// `ULONG RtlIsDosDeviceName_U(PCWSTR DosFileName)`: the device name's
/// byte offset in the high word and its byte length in the low word, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsDosDeviceName_U(p: GuestPtr<u16>) -> u32 {
    let Ok(name) = copied(wide_str(p)) else { return 0 };
    match path::dos_device(&name) {
        Some((off, len)) => ((2 * off as u32) << 16) | (2 * len as u32),
        None => 0,
    }
}

/// A full path.
pub(crate) struct FullPath {
    pub text: Text,
    /// Where the file name starts, if the path names one.
    pub file_part: Option<usize>,
    /// The path is a DOS device (`\\.\NUL`).
    pub device: bool,
}

impl FullPath {
    /// Of the DOS path `name`.
    pub(crate) fn new(name: &[u16]) -> Result<FullPath, NtStatus> {
        let directory = directory_for(name)?;
        let mut text = text::zeroed(path::scratch_len(name, &directory))?;
        let full = path::full_path(name, &directory, &mut text).map_err(status)?;
        text.truncate(full.len);
        Ok(FullPath { text, file_part: full.file_part, device: full.device })
    }

    /// `RtlGetFullPathName_U`'s answer: [`FullPath::put`]'s, and an empty text for a
    /// path that does not fit if there is any room (native run 52300446164).
    pub(crate) fn give(self, size: u32, buffer: GuestPtr<u16>, file_part: GuestPtr<GuestPtr<u16>>) -> u32 {
        let n = self.put(size, buffer, file_part);
        if n > size && size != 0 {
            buffer.write(0);
        }
        n
    }

    /// The path in the program's `buffer` of `size` bytes, and where its file name
    /// is there at `file_part`: its bytes; the size needed if it does not fit.
    fn put(self, size: u32, buffer: GuestPtr<u16>, file_part: GuestPtr<GuestPtr<u16>>) -> u32 {
        let n = self.text.len();
        let bytes = 2 * n as u32;
        let fits = bytes + 2 <= size;
        let part = if fits { self.file_part.map(|at| buffer.add(at)) } else { None };
        ptr::keeping(self.text, |text| {
            if fits {
                GuestSlice::new(buffer, n).copy_from(text);
                buffer.add(n).write(0);
            }
            if !file_part.is_null() {
                file_part.write(part.unwrap_or_default());
            }
        });
        if fits { bytes } else { bytes + 2 }
    }
}

/// `ULONG RtlGetFullPathName_U(PCWSTR FileName, ULONG BufferLength, PWSTR Buffer,
/// PWSTR *FilePart)`: bytes written without the NUL, the bytes needed with it
/// if the buffer is too small, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFullPathName_U(
    name: GuestPtr<u16>,
    size: u32,
    buffer: GuestPtr<u16>,
    file_part: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    full_path(name, size, buffer, file_part).unwrap_or(0)
}

fn full_path(
    name: GuestPtr<u16>,
    size: u32,
    buffer: GuestPtr<u16>,
    file_part: GuestPtr<GuestPtr<u16>>,
) -> Result<u32, NtStatus> {
    if !file_part.is_null() {
        file_part.write(GuestPtr::null());
    }
    let path = FullPath::new(&copied(text::terminated(name))?)?;
    Ok(path.give(size, buffer, file_part))
}

/// `NTSTATUS RtlGetFullPathName_UEx(PCWSTR FileName, ULONG BufferLength, PWSTR
/// Buffer, PWSTR *FilePart, ULONG *BytesRequired)`: `RtlGetFullPathName_U` with a
/// status, which is a success for a short buffer too, and its answer at
/// `BytesRequired` (native runs 52296322397 and 52300446164, as phnt declares it).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFullPathName_UEx(
    name: GuestPtr<u16>,
    size: u32,
    buffer: GuestPtr<u16>,
    file_part: GuestPtr<GuestPtr<u16>>,
    required: GuestPtr<u32>,
) -> NtStatus {
    let (n, s) = match full_path(name, size, buffer, file_part) {
        Ok(n) => (n, NtStatus::SUCCESS),
        Err(s) => (0, s),
    };
    if !required.is_null() {
        required.write(n);
    }
    s
}

/// The NT path of the DOS path at `name`, as a heap `UNICODE_STRING` in `nt`
/// (the caller's, freed with `RtlFreeUnicodeString`), with the file part's
/// address. The path is always absolute, so `relative` is empty. A failure
/// leaves both as they were (native run 52278967522).
fn to_nt(
    name: GuestPtr<u16>,
    nt: GuestPtr<UnicodeString>,
    file_part: GuestPtr<GuestPtr<u16>>,
    relative: GuestPtr<RelativeName>,
) -> Result<(), NtStatus> {
    if !file_part.is_null() {
        file_part.write(GuestPtr::null());
    }
    let (path, part) = NtPath::new(&copied(text::terminated(name))?)?;
    let write = |path: &mut NtPath| {
        if !relative.is_null() {
            relative.write(RelativeName::NONE);
        }
        nt.write(path.string);
    };
    let (path, ()) = ptr::keeping(path, write);
    let string = path.into_raw();
    if let Some(at) = part
        && !file_part.is_null()
    {
        file_part.write(GuestPtr::from(string.buffer.add(at)));
    }
    Ok(())
}

/// `NTSTATUS RtlDosPathNameToNtPathName_U_WithStatus(PCWSTR DosFileName,
/// PUNICODE_STRING NtFileName, PWSTR *FilePart, PRTL_RELATIVE_NAME_U RelativeName)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToNtPathName_U_WithStatus(
    name: GuestPtr<u16>,
    nt: GuestPtr<UnicodeString>,
    file_part: GuestPtr<GuestPtr<u16>>,
    relative: GuestPtr<RelativeName>,
) -> NtStatus {
    to_nt(name, nt, file_part, relative).err().unwrap_or(NtStatus::SUCCESS)
}

/// `BOOLEAN RtlDosPathNameToNtPathName_U(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToNtPathName_U(
    name: GuestPtr<u16>,
    nt: GuestPtr<UnicodeString>,
    file_part: GuestPtr<GuestPtr<u16>>,
    relative: GuestPtr<RelativeName>,
) -> u8 {
    to_nt(name, nt, file_part, relative).is_ok().into()
}

/// `NTSTATUS RtlDosPathNameToRelativeNtPathName_U_WithStatus(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToRelativeNtPathName_U_WithStatus(
    name: GuestPtr<u16>,
    nt: GuestPtr<UnicodeString>,
    file_part: GuestPtr<GuestPtr<u16>>,
    relative: GuestPtr<RelativeName>,
) -> NtStatus {
    RtlDosPathNameToNtPathName_U_WithStatus(name, nt, file_part, relative)
}

/// `BOOLEAN RtlDosPathNameToRelativeNtPathName_U(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToRelativeNtPathName_U(
    name: GuestPtr<u16>,
    nt: GuestPtr<UnicodeString>,
    file_part: GuestPtr<GuestPtr<u16>>,
    relative: GuestPtr<RelativeName>,
) -> u8 {
    RtlDosPathNameToNtPathName_U(name, nt, file_part, relative)
}

/// `VOID RtlReleaseRelativeName(PRTL_RELATIVE_NAME_U RelativeName)`: a
/// [`RelativeName`] refers to nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseRelativeName(_relative: GuestPtr<RelativeName>) {}

/// `ULONG RtlGetLongestNtPathLength(VOID)`: `MAX_PATH` with the longest
/// prefix (`\??\UNC\`) and the NUL, 277, as on Windows; longer paths are
/// fine anyway.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLongestNtPathLength() -> u32 {
    260 + 16 + 1
}

/// `ULONG RtlGetCurrentDirectory_U(ULONG BufferLength, PWSTR Buffer)`: the
/// current directory without its trailing `\` (except a root), in bytes;
/// the size needed with the NUL if the buffer is too small.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentDirectory_U(size: u32, buffer: GuestPtr<u16>) -> u32 {
    let Ok(text) = directory_name() else { return 0 };
    FullPath { text, file_part: None, device: false }.put(size, buffer, GuestPtr::null())
}

/// `NTSTATUS RtlSetCurrentDirectory_U(PUNICODE_STRING PathName)`: open the
/// directory (so it must exist and be one), then replace the handle and
/// the path in the process parameters.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCurrentDirectory_U(name: GuestPtr<UnicodeString>) -> NtStatus {
    set_directory(counted(name.read())).err().unwrap_or(NtStatus::SUCCESS)
}

fn set_directory(name: GuestSlice<u16>) -> Result<(), NtStatus> {
    let path = FullPath::new(&copied(name)?)?;
    if path.device {
        return Err(NtStatus::NOT_A_DIRECTORY);
    }
    let separator: &[u16] = if path.text.last() == Some(&BACKSLASH) { &[] } else { &[BACKSLASH] };
    let dos = text::joined([&path.text, separator])?;
    // Open it by its NT path, without the separator (but a root's), so a
    // missing directory is a missing name.
    let handle = open_directory(&dos[..if dos.len() > 3 { dos.len() - 1 } else { dos.len() }])?;
    let set = || {
        let _peb = hold_peb();
        let at = current_directory();
        let string = field!(at, Curdir.dos_path);
        let s = string.read();
        if 2 * dos.len() + 2 > usize::from(s.maximum_length) {
            return Err(NtStatus::NAME_TOO_LONG);
        }
        let to = GuestPtr::from(s.buffer);
        GuestSlice::new(to, dos.len()).copy_from(&dos);
        to.add(dos.len()).write(0);
        field!(string, UnicodeString.length).write(2 * dos.len() as u16);
        let slot = field!(at, Curdir.handle).cast::<Handle>();
        let old = slot.read();
        slot.write(handle);
        Ok(old)
    };
    // The handle that is not the directory's any more, or did not become it.
    let (unused, r) = match set() {
        Ok(old) => (old, Ok(())),
        Err(s) => (handle, Err(s)),
    };
    if !unused.is_null() {
        stubs::NtClose(nt_types::narrow(unused.wide())); // raw-address: the stub has numbers
    }
    r
}

/// The directory `dos`, open to be traversed.
fn open_directory(dos: &[u16]) -> Result<Handle, NtStatus> {
    let (mut nt, _) = NtPath::new(dos)?;
    let mut attributes = nt.attributes();
    let (mut handle, mut iosb) = (Handle::NULL, IoStatusBlock::default());
    let s = stubs::NtOpenFile(
        GuestPtr::of(&mut handle).arg(),
        access::FILE_TRAVERSE | access::SYNCHRONIZE,
        GuestPtr::of(&mut attributes).arg(),
        GuestPtr::of(&mut iosb).arg(),
        share::READ | share::WRITE,
        options::FILE_DIRECTORY_FILE | options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_OPEN_FOR_BACKUP_INTENT,
    );
    match NtStatus(s) {
        NtStatus::SUCCESS => Ok(handle),
        s => Err(s),
    }
}

/// `BOOLEAN RtlDoesFileExists_U(PCWSTR FileName)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDoesFileExists_U(name: GuestPtr<u16>) -> u8 {
    copied(text::terminated(name)).is_ok_and(|name| exists(&name)).into()
}

/// Is there a file `name`?
pub(crate) fn exists(name: &[u16]) -> bool {
    is_there(name).is_ok()
}

/// [`exists`], with why not.
pub(crate) fn is_there(name: &[u16]) -> Result<(), NtStatus> {
    let (mut nt, _) = NtPath::new(name)?;
    let mut attributes = nt.attributes();
    // A `FILE_BASIC_INFORMATION`, which is not looked at.
    let mut basic = [0u64; 5];
    let s = stubs::NtQueryAttributesFile(GuestPtr::of(&mut attributes).arg(), GuestPtr::of(&mut basic).arg());
    if s == 0 { Ok(()) } else { Err(NtStatus(s)) }
}

/// `BOOLEAN RtlIsNameInExpression(PUNICODE_STRING Expression, PUNICODE_STRING Name,
/// BOOLEAN IgnoreCase, PWCH UpcaseTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNameInExpression(
    expression: GuestPtr<UnicodeString>,
    name: GuestPtr<UnicodeString>,
    ignore_case: u8,
    _upcase: GuestPtr<u16>,
) -> u8 {
    let Ok([expression, name]) = copied_all([counted(expression.read()), counted(name.read())]) else { return 0 };
    rtl::wildcard::matches(&expression, &name, ignore_case != 0).into()
}

/// `BOOLEAN RtlDoesNameContainWildCards(PUNICODE_STRING Expression)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDoesNameContainWildCards(expression: GuestPtr<UnicodeString>) -> u8 {
    copied(counted(expression.read())).is_ok_and(|s| rtl::wildcard::has_wildcards(&s)).into()
}
