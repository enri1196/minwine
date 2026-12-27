//! The rest of ntdll's path functions (D1277), over `rtl::pathtext`,
//! `rtl::strbuf` and [`crate::path`].

use guest_common::field;
use nt_types::abi::{BuffPtr, Peb, RtlUserProcessParameters, UnicodeString};
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide};
use pe_core::image::Infallibly as _;
use rtl::path::{PathType, path_type};
use rtl::pathtext;

use crate::heap::HeapBlock;
use crate::image::{RtlImageNtHeader, headers};
use crate::path::{
    self, RtlDosPathNameToNtPathName_U_WithStatus, RtlDosPathNameToRelativeNtPathName_U_WithStatus, copy_string, full,
    scratch,
};
use crate::ptr::{self, GuestPtr, GuestSlice, read_ptr, write_ptr, write_u8, write_u32};
use crate::resource::map_file;
use crate::searchpath::{self, RtlGetNtSystemRoot};
use crate::strings::set;
use crate::stubs;

/// Where a counted path goes: the caller's own buffer when it fits there,
/// else a new one for `RtlFreeUnicodeString`.
pub(crate) struct Output {
    fixed: GuestPtr<UnicodeString>,
    dynamic: GuestPtr<UnicodeString>,
    /// The string used is stored here.
    used: u64,
    /// The bytes needed, with the terminator, are stored here when no string
    /// has them; 0 otherwise.
    required: u64,
}

impl Output {
    /// NULL arguments are none; with neither string only `required` is an
    /// answer *(inferred)*.
    pub(crate) fn new(fixed: Ptr, dynamic: Ptr, used: Ptr, required: Ptr) -> Output {
        let (used, required) = (wide(used), wide(required));
        for at in [used, required].into_iter().filter(|&at| at != 0) {
            write_ptr(at, 0);
        }
        Output { fixed: GuestPtr::new(wide(fixed)), dynamic: GuestPtr::new(wide(dynamic)), used, required }
    }

    pub(crate) fn put(&self, text: &[u16]) -> Result<(), NtStatus> {
        let bytes = 2 * (text.len() + 1);
        let refuse = |s: NtStatus| {
            if self.required != 0 {
                write_ptr(self.required, bytes as u64);
            }
            Err(s)
        };
        if bytes > 0xFFFE {
            return refuse(NtStatus::NAME_TOO_LONG);
        }
        let (string, buffer) = if !self.fixed.is_null() && usize::from(self.fixed.read().maximum_length) >= bytes {
            (self.fixed, self.fixed.read().buffer.addr())
        } else if !self.dynamic.is_null() {
            (self.dynamic, HeapBlock::new(bytes as u64).ok_or(NtStatus::NO_MEMORY)?.into_raw())
        } else {
            return refuse(NtStatus::BUFFER_TOO_SMALL);
        };
        let to = GuestPtr::<u16>::new(buffer);
        GuestSlice::new(to, text.len()).copy_from(text);
        to.add(text.len()).write(0);
        let maximum_length = if string == self.fixed { string.read().maximum_length } else { bytes as u16 };
        set(string, UnicodeString { length: bytes as u16 - 2, maximum_length, buffer: BuffPtr::new(buffer) });
        if self.used != 0 {
            write_ptr(self.used, string.addr());
        }
        Ok(())
    }
}

pub(crate) fn raw(r: Result<(), NtStatus>) -> u32 {
    r.err().unwrap_or(NtStatus::SUCCESS).to_raw()
}

/// `NTSTATUS RtlGetFullPathName_UstrEx(PCUNICODE_STRING FileName,
/// PUNICODE_STRING StaticString, PUNICODE_STRING DynamicString,
/// PUNICODE_STRING *StringUsed, SIZE_T *FilePartPrefixCch, PBOOLEAN
/// NameInvalid, RTL_PATH_TYPE *InputPathType, SIZE_T *BytesRequired)`: a
/// short buffer without a dynamic string is `STATUS_BUFFER_TOO_SMALL`
/// (inferred). The prefix of a name without a file part, and `BytesRequired`
/// of one that fits, are 0: inferred, from what Wine expects.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlGetFullPathName_UstrEx(
    name: Ptr,
    fixed: Ptr,
    dynamic: Ptr,
    used: Ptr,
    prefix: Ptr,
    invalid: Ptr,
    kind: Ptr,
    required: Ptr,
) -> u32 {
    let out = Output::new(fixed, dynamic, used, required);
    let name = GuestPtr::<UnicodeString>::new(wide(name)).read();
    let Some(units) = copy_string(name) else { return NtStatus::NO_MEMORY.to_raw() };
    if kind != 0 {
        write_u32(wide(kind), path_type(&units) as u32);
    }
    let made = full(name.buffer.addr(), units.len());
    if invalid != 0 {
        write_u8(wide(invalid), matches!(made, Err(NtStatus::OBJECT_NAME_INVALID)).into());
    }
    raw(made.and_then(|(text, f)| {
        if prefix != 0 {
            write_ptr(wide(prefix), f.file_part.unwrap_or(0) as u64);
        }
        out.put(&text[..f.len])
    }))
}

/// `NTSTATUS RtlDosSearchPath_Ustr(ULONG Flags, PCUNICODE_STRING Path,
/// PCUNICODE_STRING FileName, PCUNICODE_STRING DefaultExtension,
/// PUNICODE_STRING StaticString, PUNICODE_STRING DynamicString,
/// PCUNICODE_STRING *FullFileNameOut, SIZE_T *FilePartPrefixCch, SIZE_T
/// *BytesRequired)`: `RtlDosSearchPath_U` with counted strings. Flag 1 asks
/// for the activation context's redirection, which finds no file here; 2
/// refuses a name that starts with `.` or `..` as a relative one. A name that
/// is no relative one is tried as it is, then with the extension if it has
/// none (inferred, from what Wine expects) or 4 asks for it all the same. A
/// file that is not there is `STATUS_NO_SUCH_FILE` (inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlDosSearchPath_Ustr(
    flags: u32,
    path: Ptr,
    name: Ptr,
    extension: Ptr,
    fixed: Ptr,
    dynamic: Ptr,
    out: Ptr,
    prefix: Ptr,
    required: Ptr,
) -> u32 {
    const NO_DOT_RELATIVE: u32 = 2;
    const ALWAYS_EXTEND: u32 = 4;
    let out = Output::new(fixed, dynamic, out, required);
    if flags & !7 != 0 || path == 0 || name == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let read = |at: Ptr| {
        copy_string(if at == 0 { UnicodeString::default() } else { GuestPtr::<UnicodeString>::new(wide(at)).read() })
    };
    let (Some(path), Some(name), Some(extension)) = (read(path), read(name), read(extension)) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    let relative = path_type(&name) == PathType::Relative;
    let dotted = |name: &[u16]| {
        let dots = name.iter().take_while(|&&u| u == u16::from(b'.')).count();
        (1..=2).contains(&dots) && name.get(dots).is_some_and(|&u| searchpath::separates(u))
    };
    raw((|| {
        if name.is_empty() || (relative && flags & NO_DOT_RELATIVE != 0 && dotted(&name)) {
            return Err(NtStatus::NO_SUCH_FILE);
        }
        let found = if relative {
            searchpath::find(&path, &name, &extension)?
        } else {
            match searchpath::exists(&[], &name, &[])? {
                None if flags & ALWAYS_EXTEND != 0 || !searchpath::has_extension(&name) => {
                    searchpath::exists(&[], &name, &extension)?
                }
                found => found,
            }
        };
        let found = found.ok_or(NtStatus::NO_SUCH_FILE)?;
        let (text, f) = full(found.as_ptr() as u64, found.len() - 1)?;
        if prefix != 0 {
            write_ptr(wide(prefix), f.file_part.unwrap_or(0) as u64);
        }
        out.put(&text[..f.len])
    })())
}

/// `NTSTATUS RtlDosLongPathNameToNtPathName_U_WithStatus(PCWSTR DosFileName,
/// PUNICODE_STRING NtFileName, PWSTR *FilePart, PRTL_RELATIVE_NAME_U
/// RelativeName)`: every path may be long here, so it is the function without
/// `Long`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosLongPathNameToNtPathName_U_WithStatus(
    name: Ptr,
    nt: Ptr,
    file_part: Ptr,
    relative: Ptr,
) -> u32 {
    RtlDosPathNameToNtPathName_U_WithStatus(name, nt, file_part, relative)
}

/// `NTSTATUS RtlDosLongPathNameToRelativeNtPathName_U_WithStatus(PCWSTR
/// DosFileName, PUNICODE_STRING NtFileName, PWSTR *FilePart,
/// PRTL_RELATIVE_NAME_U RelativeName)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosLongPathNameToRelativeNtPathName_U_WithStatus(
    name: Ptr,
    nt: Ptr,
    file_part: Ptr,
    relative: Ptr,
) -> u32 {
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
fn length(flags: u32, path: Ptr, out: Ptr, length: impl Fn(&[u16]) -> Option<usize>) -> u32 {
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    write_u32(wide(out), 0);
    if flags != 0 || path == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(units) = copy_string(GuestPtr::<UnicodeString>::new(wide(path)).read()) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    let Some(n) = length(&units) else { return NtStatus::INVALID_PARAMETER.to_raw() };
    write_u32(wide(out), n as u32);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlGetLengthWithoutLastFullDosOrNtPathElement(ULONG Flags,
/// PCUNICODE_STRING PathString, PULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLengthWithoutLastFullDosOrNtPathElement(flags: u32, path: Ptr, out: Ptr) -> u32 {
    length(flags, path, out, pathtext::without_last_element)
}

/// `NTSTATUS RtlGetLengthWithoutTrailingPathSeperators(ULONG Flags,
/// PCUNICODE_STRING PathString, PULONG Length)`: "the output is initialized
/// to zero before invalid-argument rejection" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLengthWithoutTrailingPathSeperators(flags: u32, path: Ptr, out: Ptr) -> u32 {
    length(flags, path, out, |p| Some(pathtext::without_trailing_separators(p)))
}

/// `NTSTATUS RtlNtPathNameToDosPathName(ULONG Flags,
/// PRTL_UNICODE_STRING_BUFFER Path, PULONG Disposition, PWSTR *FilePart)`: the
/// DOS form takes the NT path's place in the buffer, which it never outgrows.
/// The disposition is no `RTL_PATH_TYPE`: what each number says is inferred,
/// from what Wine expects. `FilePart` goes in as well: Windows refused every
/// call whose `FilePart` pointed elsewhere (run 52106714478, D1416). That it is
/// this, and that NULL there is taken, is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNtPathNameToDosPathName(flags: u32, buffer: Ptr, disposition: Ptr, file_part: Ptr) -> u32 {
    const UNCHANGED: u32 = 1;
    const FROM_UNC: u32 = 2;
    const FROM_NT: u32 = 3;
    const WAS_DOS: u32 = 4;
    if flags != 0 || buffer == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    // The buffer starts with its UNICODE_STRING.
    let string = GuestPtr::<UnicodeString>::new(wide(buffer));
    let s = string.read();
    if file_part != 0 {
        let at = read_ptr(wide(file_part));
        let start = s.buffer.addr();
        if at != 0 && !(start..=start + u64::from(s.length)).contains(&at) {
            return NtStatus::INVALID_PARAMETER.to_raw();
        }
    }
    let Some(mut text) = copy_string(s) else { return NtStatus::NO_MEMORY.to_raw() };
    let mut was = match path_type(&text) {
        PathType::DriveAbsolute | PathType::UncAbsolute | PathType::LocalDevice => WAS_DOS,
        _ => UNCHANGED,
    };
    if let Some((slash, rest)) = pathtext::dos_form(&text) {
        was = if slash { FROM_UNC } else { FROM_NT };
        let (n, from) = (rest.len(), text.len() - rest.len());
        let lead = usize::from(slash);
        text.copy_within(from.., lead);
        if slash {
            text[0] = b'\\'.into();
        }
        text.truncate(lead + n);
        let to = GuestPtr::<u16>::from(s.buffer);
        GuestSlice::new(to, text.len()).copy_from(&text);
        to.add(text.len()).write(0);
        set(string, UnicodeString { length: 2 * text.len() as u16, ..s });
    }
    if disposition != 0 {
        write_u32(wide(disposition), was);
    }
    if file_part != 0 {
        let at = text.iter().rposition(|&u| searchpath::separates(u)).map_or(0, |i| i + 1);
        write_ptr(wide(file_part), if at < text.len() { s.buffer.add(at).addr() } else { 0 });
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlReplaceSystemDirectoryInPath(PUNICODE_STRING Destination, USHORT
/// Machine, USHORT TargetMachine, BOOLEAN IncludePathSeperator)`: `Machine`'s
/// system directory in the path becomes `TargetMachine`'s. A path that is not
/// there stays, with success too: phnt says the result is a length, and it is
/// 0 either way (run 52106714478, D1416).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReplaceSystemDirectoryInPath(path: Ptr, machine: u16, target: u16, separator: u8) -> u32 {
    let s = GuestPtr::<UnicodeString>::new(wide(path)).read();
    let root = wide(RtlGetNtSystemRoot());
    let (Some(mut text), Some(windows)) = (copy_string(s), path::copy_in(root, ptr::wcslen(root))) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    if pathtext::replace_system_directory(&mut text, &windows, machine, target, separator != 0) {
        GuestSlice::new(GuestPtr::<u16>::from(s.buffer), text.len()).copy_from(&text);
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlComputePrivatizedDllName_U(PCUNICODE_STRING DllName,
/// PUNICODE_STRING RealName, PUNICODE_STRING LocalName)`: Learn's DLL
/// redirection: `RealName` is the DLL beside the program, `LocalName` the one
/// in `<program>.Local`; a name without an extension gets `.DLL`, and a dot
/// that begins the name begins none (inferred, from what Wine expects). The strings
/// are new when their buffers are NULL or short (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlComputePrivatizedDllName_U(name: Ptr, real: Ptr, local: Ptr) -> u32 {
    let name = GuestPtr::<UnicodeString>::new(wide(name)).read();
    let image = field!(ptr::process_parameters(), RtlUserProcessParameters.image_path_name);
    let (Some(name), Some(image)) = (copy_string(name), copy_string(image.read())) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    let base = name.iter().rposition(|&u| searchpath::separates(u)).map_or(0, |i| i + 1);
    let name = &name[base..];
    let extension = if name.iter().skip(1).any(|&u| u == u16::from(b'.')) { "" } else { ".DLL" };
    let dir = image.iter().rposition(|&u| searchpath::separates(u)).map_or(0, |i| i + 1);
    let put = |out: Ptr, dir: &[u16], middle: &str| {
        let n = dir.len() + middle.len() + name.len() + extension.len();
        let mut text = scratch(n).ok_or(NtStatus::NO_MEMORY)?;
        let units = dir.iter().copied().chain(middle.encode_utf16()).chain(name.iter().copied());
        for (o, u) in text.iter_mut().zip(units.chain(extension.encode_utf16())) {
            *o = u;
        }
        Output::new(out, out, 0, 0).put(&text)
    };
    raw(put(real, &image[..dir], "").and_then(|()| put(local, &image, r".Local\")))
}

/// `NTSTATUS RtlGetImageFileMachines(PCWSTR FileName, IMAGE_FILE_MACHINES
/// *MachineTypeFlags)`: the bit of the machine in the file's header. A CLR
/// image that runs on every machine has only its header's (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetImageFileMachines(name: Ptr, out: Ptr) -> u32 {
    let (view, size) = match map_file(wide(name)) {
        Ok(v) => v,
        Err(s) => return s,
    };
    let nt = RtlImageNtHeader(narrow(view));
    let machine = (nt != 0 && nt - view < size).then(|| headers(nt).machine().infallible());
    stubs::NtUnmapViewOfSection(SPtr::MAX, narrow(view));
    // MachineX86, MachineAmd64, MachineArm, MachineArm64.
    let bit = match machine {
        Some(0x14C) => 1,
        Some(0x8664) => 2,
        Some(0x1C4) => 4,
        Some(0xAA64) => 8,
        _ => return NtStatus::INVALID_IMAGE_FORMAT.to_raw(),
    };
    write_u32(wide(out), bit);
    NtStatus::SUCCESS.to_raw()
}

/// `BOOLEAN RtlIsNonEmptyDirectoryReparsePointAllowed(ULONG ReparseTag)`: "a
/// tag with bit 0x10000000 or the specific tag 0x80000018" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNonEmptyDirectoryReparsePointAllowed(tag: u32) -> u8 {
    (tag & 0x1000_0000 != 0 || tag == 0x8000_0018).into()
}
