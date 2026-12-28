//! The rest of ntdll's path functions (D1277), over `rtl::pathtext`,
//! `rtl::strbuf` and [`crate::path`].

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, Peb, RtlUserProcessParameters, UnicodeString};
use pe_core::image::Infallibly as _;
use rtl::path::{PathType, path_type};
use rtl::pathtext;

use crate::heap::HeapBlock;
use crate::image::{RtlImageNtHeaderEx, headers};
use crate::path::{
    self, FullPath, RelativeName, RtlDosPathNameToNtPathName_U_WithStatus,
    RtlDosPathNameToRelativeNtPathName_U_WithStatus,
};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::resource::View;
use crate::searchpath::{self, system_root};
use crate::strings::set;
use crate::text::{Text, collected, copied, copied_all, counted, optional};

/// Where a counted path goes: the caller's own buffer when it fits there,
/// else a new one for `RtlFreeUnicodeString`.
#[derive(Clone, Copy)]
pub(crate) struct Output {
    fixed: GuestPtr<UnicodeString>,
    dynamic: GuestPtr<UnicodeString>,
    /// The string used is stored here.
    used: GuestPtr<GuestPtr<UnicodeString>>,
    /// The bytes needed are stored here when no string has them, 0 otherwise:
    /// with the terminator, but for a path of up to `MAX_PATH` and a call without a
    /// string (native runs 52290304004 and 52296322397).
    required: GuestPtr<usize>,
}

const MAX_PATH: usize = 260;
const SPACE: u16 = b' ' as u16;

impl Output {
    /// NULL arguments are none; with neither string only `required` is an
    /// answer *(inferred)*.
    pub(crate) fn new(
        fixed: GuestPtr<UnicodeString>,
        dynamic: GuestPtr<UnicodeString>,
        used: GuestPtr<GuestPtr<UnicodeString>>,
        required: GuestPtr<usize>,
    ) -> Output {
        if !used.is_null() {
            used.write(GuestPtr::null());
        }
        if !required.is_null() {
            required.write(0);
        }
        Output { fixed, dynamic, used, required }
    }

    pub(crate) fn put(self, text: Text) -> Result<(), NtStatus> {
        self.put_with(text, |_| ())
    }

    /// [`Output::put`] after `first`, which writes the call's other answers.
    pub(crate) fn put_with(self, text: Text, first: impl FnOnce(&[u16])) -> Result<(), NtStatus> {
        let write = |text: &mut Text| {
            first(text);
            self.write(text)
        };
        ptr::keeping(text, write).1
    }

    /// [`Output::put_with`] of a path, with its prefix ([`give_prefix`]).
    fn put_path(self, path: FullPath, prefix: GuestPtr<usize>, first: impl FnOnce()) -> Result<(), NtStatus> {
        self.put_with(path.text, |_| first())?;
        give_prefix(prefix, path.file_part.unwrap_or(0));
        Ok(())
    }

    fn write(self, text: &[u16]) -> Result<(), NtStatus> {
        let bytes = 2 * (text.len() + 1);
        let refuse = |s: NtStatus| {
            if !self.required.is_null() {
                let no_string = self.fixed.is_null() && self.dynamic.is_null() && bytes <= 2 * MAX_PATH;
                self.required.write(if no_string { bytes - 2 } else { bytes });
            }
            Err(s)
        };
        let Ok(maximum_length) = u16::try_from(bytes) else { return refuse(NtStatus::NAME_TOO_LONG) };
        let write = |to: GuestPtr<u16>| {
            GuestSlice::new(to, text.len()).copy_from(text);
            to.add(text.len()).write(0);
        };
        let use_string = |string: GuestPtr<UnicodeString>| {
            if !self.used.is_null() {
                self.used.write(string);
            }
        };
        let own = if self.fixed.is_null() { UnicodeString::default() } else { self.fixed.read() };
        if own.maximum_length >= maximum_length {
            write(own.buffer.into());
            field!(self.fixed, UnicodeString.length).write(maximum_length - 2);
            use_string(self.fixed);
            return Ok(());
        }
        if self.dynamic.is_null() {
            return refuse(NtStatus::BUFFER_TOO_SMALL);
        }
        let block = HeapBlock::new(bytes as u64).ok_or(NtStatus::NO_MEMORY)?;
        write(block.start());
        let give = |block: &mut HeapBlock| {
            use_string(self.dynamic);
            // The buffer last: the program has it then.
            set(
                self.dynamic,
                UnicodeString { length: maximum_length - 2, maximum_length, buffer: BuffPtr::new(block.addr()) }, // raw-address: `BuffPtr` has numbers
            );
        };
        let (block, ()) = ptr::keeping(block, give);
        let _ = block.into_raw();
        Ok(())
    }
}

pub(crate) fn status(r: Result<(), NtStatus>) -> NtStatus {
    r.err().unwrap_or(NtStatus::SUCCESS)
}

/// `NTSTATUS RtlGetFullPathName_UstrEx(PCUNICODE_STRING FileName,
/// PUNICODE_STRING StaticString, PUNICODE_STRING DynamicString,
/// PUNICODE_STRING *StringUsed, SIZE_T *FilePartPrefixCch, PBOOLEAN
/// NameInvalid, RTL_PATH_TYPE *InputPathType, SIZE_T *BytesRequired)`: a
/// short buffer without a dynamic string is `STATUS_BUFFER_TOO_SMALL`. The prefix
/// is 0 on a failure and without a file part, and so is `BytesRequired` when the
/// path fits. A device has no type, and neither has a name that is none. Only a
/// device in a directory that is not there is said to be invalid; a path that is
/// too long is `STATUS_OBJECT_NAME_INVALID` as well (native runs 52290304004 and
/// 52296322397).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlGetFullPathName_UstrEx(
    name: GuestPtr<UnicodeString>,
    fixed: GuestPtr<UnicodeString>,
    dynamic: GuestPtr<UnicodeString>,
    used: GuestPtr<GuestPtr<UnicodeString>>,
    prefix: GuestPtr<usize>,
    invalid: GuestPtr<u8>,
    kind: GuestPtr<u32>,
    required: GuestPtr<usize>,
) -> NtStatus {
    let out = Output::new(fixed, dynamic, used, required);
    give_prefix(prefix, 0);
    if !invalid.is_null() {
        invalid.write(0);
    }
    let name = match copied(counted(name.read())) {
        Ok(name) => name,
        Err(s) => return s,
    };
    let path = FullPath::new(&name);
    let has_type = match &path {
        Ok(path) => !path.device,
        Err(_) => name.iter().any(|&u| u != SPACE),
    };
    let type_of_name = if has_type { path_type(&name) } else { PathType::Unknown };
    let missing = path.as_ref().is_ok_and(|path| path.device) && !path::device_has_directory(&name);
    // A store that faults would leave it.
    drop(name);
    let answers = || {
        if missing && !invalid.is_null() {
            invalid.write(1);
        }
        if !kind.is_null() {
            kind.write(type_of_name as u32);
        }
    };
    let failure = match path {
        Ok(path) if !missing => return status(out.put_path(path, prefix, answers)),
        Ok(path) => {
            drop(path);
            NtStatus::OBJECT_NAME_INVALID
        }
        Err(s) => s,
    };
    answers();
    failure
}

/// Store where the file part starts, `FilePartPrefixCch`, if the program asks.
fn give_prefix(prefix: GuestPtr<usize>, at: usize) {
    if !prefix.is_null() {
        prefix.write(at);
    }
}

/// `NTSTATUS RtlDosSearchPath_Ustr(ULONG Flags, PCUNICODE_STRING Path,
/// PCUNICODE_STRING FileName, PCUNICODE_STRING DefaultExtension,
/// PUNICODE_STRING StaticString, PUNICODE_STRING DynamicString,
/// PCUNICODE_STRING *FullFileNameOut, SIZE_T *FilePartPrefixCch, SIZE_T
/// *BytesRequired)`: `RtlDosSearchPath_U` with counted strings. Flag 1 asks
/// for the activation context's redirection, which finds no file here; with 2 a
/// name that starts with `.\` or `..\` is one of the current directory. Such a
/// name, and one that is no relative one, is tried as it is, then with the
/// extension if it has none or 4 asks for it all the same (native run
/// 52290304004, but for the last).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlDosSearchPath_Ustr(
    flags: u32,
    path: GuestPtr<UnicodeString>,
    name: GuestPtr<UnicodeString>,
    extension: GuestPtr<UnicodeString>,
    fixed: GuestPtr<UnicodeString>,
    dynamic: GuestPtr<UnicodeString>,
    used: GuestPtr<GuestPtr<UnicodeString>>,
    prefix: GuestPtr<usize>,
    required: GuestPtr<usize>,
) -> NtStatus {
    let out = Output::new(fixed, dynamic, used, required);
    give_prefix(prefix, 0);
    // With two places the program must learn which one has the name.
    let unknown = !fixed.is_null() && !dynamic.is_null() && used.is_null();
    if flags & !7 != 0 || path.is_null() || name.is_null() || unknown {
        return NtStatus::INVALID_PARAMETER;
    }
    let found = copied_all([path, name, extension].map(optional))
        .and_then(|[path, name, extension]| search(flags, &path, &name, &extension));
    status(found.and_then(|found| out.put_path(found, prefix, || ())))
}

/// The full path of the file `name` that `RtlDosSearchPath_Ustr` finds along
/// `path`.
fn search(flags: u32, path: &[u16], name: &[u16], extension: &[u16]) -> Result<FullPath, NtStatus> {
    const DOTS_ARE_CURRENT: u32 = 2;
    const ALWAYS_EXTEND: u32 = 4;
    let dotted = || {
        let dots = name.iter().take_while(|&&u| u == u16::from(b'.')).count();
        (1..=2).contains(&dots) && name.get(dots).is_some_and(|&u| searchpath::separates(u))
    };
    if name.is_empty() {
        return Err(NtStatus::NO_SUCH_FILE);
    }
    let along_path = path_type(name) == PathType::Relative && !(flags & DOTS_ARE_CURRENT != 0 && dotted());
    let found = if along_path {
        let extension = if searchpath::has_extension(name) { &[] } else { extension };
        searchpath::find(path, name, extension)?
    } else {
        match searchpath::exists(&[], name, &[])? {
            None if flags & ALWAYS_EXTEND != 0 || !searchpath::has_extension(name) => {
                searchpath::exists(&[], name, extension)?
            }
            found => found,
        }
    };
    FullPath::new(&found.ok_or(NtStatus::NO_SUCH_FILE)?)
}

/// `NTSTATUS RtlDosLongPathNameToNtPathName_U_WithStatus(PCWSTR DosFileName,
/// PUNICODE_STRING NtFileName, PWSTR *FilePart, PRTL_RELATIVE_NAME_U
/// RelativeName)`: every path may be long here, so it is the function without
/// `Long`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosLongPathNameToNtPathName_U_WithStatus(
    name: GuestPtr<u16>,
    nt: GuestPtr<UnicodeString>,
    file_part: GuestPtr<GuestPtr<u16>>,
    relative: GuestPtr<RelativeName>,
) -> NtStatus {
    RtlDosPathNameToNtPathName_U_WithStatus(name, nt, file_part, relative)
}

/// `NTSTATUS RtlDosLongPathNameToRelativeNtPathName_U_WithStatus(PCWSTR
/// DosFileName, PUNICODE_STRING NtFileName, PWSTR *FilePart,
/// PRTL_RELATIVE_NAME_U RelativeName)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosLongPathNameToRelativeNtPathName_U_WithStatus(
    name: GuestPtr<u16>,
    nt: GuestPtr<UnicodeString>,
    file_part: GuestPtr<GuestPtr<u16>>,
    relative: GuestPtr<RelativeName>,
) -> NtStatus {
    RtlDosPathNameToRelativeNtPathName_U_WithStatus(name, nt, file_part, relative)
}

/// `BOOLEAN RtlAreLongPathsEnabled(VOID)`: the PEB's
/// `IsLongPathAwareProcess`. minwine's own functions take long paths whether
/// it is set or not.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAreLongPathsEnabled() -> u8 {
    const LONG_PATH_AWARE: u8 = 0x80;
    // `BitField` is the first byte of the hole.
    (field!(ptr::peb(), Peb._r1).read()[0] & LONG_PATH_AWARE != 0).into()
}

/// Store what `length` says of the units of `path` at `out`; `None` is a path
/// it does not take.
fn length(
    flags: u32,
    path: GuestPtr<UnicodeString>,
    out: GuestPtr<u32>,
    length: impl Fn(&[u16]) -> Option<usize>,
) -> NtStatus {
    if out.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    out.write(0);
    if flags != 0 || path.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    match copied(counted(path.read())).map(|units| length(&units)) {
        Ok(Some(n)) => {
            out.write(n as u32);
            NtStatus::SUCCESS
        }
        Ok(None) => NtStatus::INVALID_PARAMETER,
        Err(s) => s,
    }
}

/// `NTSTATUS RtlGetLengthWithoutLastFullDosOrNtPathElement(ULONG Flags,
/// PCUNICODE_STRING PathString, PULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLengthWithoutLastFullDosOrNtPathElement(
    flags: u32,
    path: GuestPtr<UnicodeString>,
    out: GuestPtr<u32>,
) -> NtStatus {
    length(flags, path, out, pathtext::without_last_element)
}

/// `NTSTATUS RtlGetLengthWithoutTrailingPathSeperators(ULONG Flags,
/// PCUNICODE_STRING PathString, PULONG Length)`: "the output is initialized
/// to zero before invalid-argument rejection" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLengthWithoutTrailingPathSeperators(
    flags: u32,
    path: GuestPtr<UnicodeString>,
    out: GuestPtr<u32>,
) -> NtStatus {
    length(flags, path, out, |p| Some(pathtext::without_trailing_separators(p)))
}

/// `NTSTATUS RtlNtPathNameToDosPathName(ULONG Flags,
/// PRTL_UNICODE_STRING_BUFFER Path, PULONG Disposition, PWSTR *FilePart)`: the
/// DOS form takes the NT path's place in the buffer, which it never outgrows.
/// The disposition is no `RTL_PATH_TYPE`: what each number says is inferred,
/// from what Wine expects. `FilePart` goes in as well: Windows refused every
/// call whose `FilePart` pointed elsewhere (run 52106714478, D1416), and leaves a
/// NULL there as it is. A `\??\` alone, whose part is asked for, is refused
/// (native run 52290304004).
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtPathNameToDosPathName(
    flags: u32,
    // The buffer starts with its UNICODE_STRING.
    buffer: GuestPtr<UnicodeString>,
    disposition: GuestPtr<u32>,
    file_part: GuestPtr<GuestPtr<u16>>,
) -> NtStatus {
    const UNCHANGED: u32 = 1;
    const FROM_UNC: u32 = 2;
    const FROM_NT: u32 = 3;
    const WAS_DOS: u32 = 4;
    if flags != 0 || buffer.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    if !disposition.is_null() {
        disposition.write(0);
    }
    let s = buffer.read();
    let part = if file_part.is_null() { GuestPtr::null() } else { file_part.read_once() };
    let (at, start) = (part.addr(), s.buffer.addr()); // raw-address: compared as numbers
    if at != 0 && at.wrapping_sub(start) > u64::from(s.length) {
        return NtStatus::INVALID_PARAMETER;
    }
    let convert = |text: &mut Text| {
        let mut was = match path_type(text) {
            PathType::DriveAbsolute | PathType::UncAbsolute | PathType::LocalDevice => WAS_DOS,
            _ => UNCHANGED,
        };
        if let Some((slash, rest)) = pathtext::dos_form(text) {
            was = if slash { FROM_UNC } else { FROM_NT };
            let (n, from) = (rest.len(), text.len() - rest.len());
            if n == 0 && !part.is_null() {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let lead = usize::from(slash);
            text.copy_within(from.., lead);
            if slash {
                text[0] = b'\\'.into();
            }
            text.truncate(lead + n);
            let to = GuestPtr::<u16>::from(s.buffer);
            GuestSlice::new(to, text.len()).copy_from(text);
            to.add(text.len()).write(0);
            set(buffer, UnicodeString { length: 2 * text.len() as u16, ..s });
        }
        if !disposition.is_null() {
            disposition.write(was);
        }
        if !part.is_null() {
            let at = text.iter().rposition(|&u| searchpath::separates(u)).map_or(0, |i| i + 1);
            file_part.write(if at < text.len() { s.buffer.add(at).into() } else { GuestPtr::null() });
        }
        Ok(())
    };
    status(copied(counted(s)).and_then(|text| ptr::keeping(text, convert).1))
}

/// `NTSTATUS RtlReplaceSystemDirectoryInPath(PUNICODE_STRING Destination, USHORT
/// Machine, USHORT TargetMachine, BOOLEAN IncludePathSeperator)`: `Machine`'s
/// system directory in the path becomes `TargetMachine`'s. A path that is not
/// there stays, with success too: phnt says the result is a length, and it is
/// 0 either way (run 52106714478, D1416).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReplaceSystemDirectoryInPath(
    path: GuestPtr<UnicodeString>,
    machine: u16,
    target: u16,
    separator: u8,
) -> NtStatus {
    let s = path.read();
    let replaced = copied_all([counted(s), system_root()]).map(|[mut text, windows]| {
        pathtext::replace_system_directory(&mut text, &windows, machine, target, separator != 0).then_some(text)
    });
    let write = |text: &mut Text| GuestSlice::new(GuestPtr::from(s.buffer), text.len()).copy_from(text);
    match replaced {
        Ok(Some(text)) => drop(ptr::keeping(text, write)),
        Ok(None) => {}
        Err(s) => return s,
    }
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlComputePrivatizedDllName_U(PCUNICODE_STRING DllName,
/// PUNICODE_STRING RealName, PUNICODE_STRING LocalName)`: Learn's DLL
/// redirection: `RealName` is the DLL beside the program, `LocalName` the one
/// in `<program>.Local`; a name without an extension gets `.DLL`, and a dot
/// that begins the name begins none (inferred, from what Wine expects). The strings
/// are new when their buffers are NULL or short (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlComputePrivatizedDllName_U(
    name: GuestPtr<UnicodeString>,
    real: GuestPtr<UnicodeString>,
    local: GuestPtr<UnicodeString>,
) -> NtStatus {
    let image = field!(ptr::process_parameters(), RtlUserProcessParameters.image_path_name);
    let names =
        copied_all([counted(name.read()), counted(image.read())]).and_then(|[name, image]| privatized(&name, &image));
    let put =
        |at: GuestPtr<UnicodeString>, text: Text| Output::new(at, at, GuestPtr::null(), GuestPtr::null()).put(text);
    status(names.and_then(|(beside, below)| {
        let (below, first) = ptr::keeping(below, |_| put(real, beside));
        first.and_then(|()| put(local, below))
    }))
}

/// The DLL `name` beside the program `image`, and below its `.Local` directory.
fn privatized(name: &[u16], image: &[u16]) -> Result<(Text, Text), NtStatus> {
    let after_separator = |path: &[u16]| path.iter().rposition(|&u| searchpath::separates(u)).map_or(0, |i| i + 1);
    let name = &name[after_separator(name)..];
    let extension = if name.iter().skip(1).any(|&u| u == u16::from(b'.')) { "" } else { ".DLL" };
    let below = |directory: &[u16], middle: &str| {
        let units = directory.iter().copied().chain(middle.encode_utf16());
        collected(units.chain(name.iter().copied()).chain(extension.encode_utf16()))
    };
    Ok((below(&image[..after_separator(image)], "")?, below(image, r".Local\")?))
}

/// `NTSTATUS RtlGetImageFileMachines(PCWSTR FileName, IMAGE_FILE_MACHINES
/// *MachineTypeFlags)`: the bit of the machine in the file's header. A CLR
/// image that runs on every machine has only its header's (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetImageFileMachines(name: GuestPtr<u16>, out: GuestPtr<u32>) -> NtStatus {
    let view = match View::of_path(name) {
        Ok(view) => view,
        Err(status) => return status,
    };
    let mut nt = GuestPtr::null();
    let found = RtlImageNtHeaderEx(0, view.module(), view.bytes().len() as u64, GuestPtr::of(&mut nt));
    let machine = (found == NtStatus::SUCCESS).then(|| headers(nt).machine().infallible());
    drop(view);
    // MachineX86, MachineAmd64, MachineArm, MachineArm64.
    let bit = match machine {
        Some(0x14C) => 1,
        Some(0x8664) => 2,
        Some(0x1C4) => 4,
        Some(0xAA64) => 8,
        _ => return NtStatus::INVALID_IMAGE_FORMAT,
    };
    out.write(bit);
    NtStatus::SUCCESS
}

/// `BOOLEAN RtlIsNonEmptyDirectoryReparsePointAllowed(ULONG ReparseTag)`: "a
/// tag with bit 0x10000000 or the specific tag 0x80000018" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNonEmptyDirectoryReparsePointAllowed(tag: u32) -> u8 {
    (tag & 0x1000_0000 != 0 || tag == 0x8000_0018).into()
}
