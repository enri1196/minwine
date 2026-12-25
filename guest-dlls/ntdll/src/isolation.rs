//! `RtlDosApplyFileIsolationRedirection_Ustr` (D1277): the file a DLL name
//! stands for in the active activation context.
//!
//! What each argument is, is phnt's description of it. Inferred, since phnt
//! gives no rules: which arguments are refused, that the flags given back are
//! 0, and that the sizes are 0 when there is no file. Known from ReactOS's
//! tests of Windows and not observed by us: that a name with nothing to
//! redirect is `STATUS_SXS_KEY_NOT_FOUND`, and that of the names with a
//! directory only those in the system directory are redirected. The private DLL
//! path of a `.local` file (flag 1) is not looked at: no process here has one.

use nt_types::abi::UnicodeString;
use nt_types::{NtStatus, Ptr, wide};
use rtl::case::upcase;

use crate::actctx::dll_file;
use crate::path::copy_string;
use crate::pathextra::{Output, raw};
use crate::ptr::{self, GuestPtr, write_ptr, write_u32};
use crate::searchpath::{RtlGetNtSystemRoot, has_extension, separates};
use crate::strings::units;

const KEY_NOT_FOUND: NtStatus = NtStatus(0xC015_0008);

/// The part of `name` that can be redirected: all of a bare name, and the file
/// of one in the system directory.
fn redirectable(name: &[u16]) -> Option<&[u16]> {
    let at = name.iter().rposition(|&u| separates(u) || u == u16::from(b':')).map_or(0, |i| i + 1);
    let (directory, file) = name.split_at(at);
    let root = wide(RtlGetNtSystemRoot());
    let system = units(root, ptr::wcslen(root)).chain(r"\System32\".encode_utf16());
    let ours = directory.is_empty() || directory.iter().map(|&u| upcase(u)).eq(system.map(upcase));
    (ours && !file.is_empty()).then_some(file)
}

/// `NTSTATUS RtlDosApplyFileIsolationRedirection_Ustr(ULONG Flags,
/// PCUNICODE_STRING OriginalName, PCUNICODE_STRING Extension, PUNICODE_STRING
/// StaticString, PUNICODE_STRING DynamicString, PUNICODE_STRING *NewName,
/// PULONG NewFlags, PSIZE_T FileNameSize, PSIZE_T RequiredLength)`: the
/// redirected name goes to the static string, or to a new one in the dynamic
/// string when it does not fit; `NewName` says which. `FileNameSize` is its
/// size in bytes and `RequiredLength` what a buffer for it needs, with the
/// terminator.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosApplyFileIsolationRedirection_Ustr(
    _flags: u32,
    original: Ptr,
    extension: Ptr,
    fixed: Ptr,
    dynamic: Ptr,
    new_name: Ptr,
    new_flags: Ptr,
    size: Ptr,
    required: Ptr,
) -> u32 {
    let sizes = |bytes: usize, room: usize| {
        for (at, n) in [(size, bytes), (required, room)] {
            if at != 0 {
                write_ptr(wide(at), n as u64);
            }
        }
    };
    let out = Output::new(fixed, dynamic, new_name, 0);
    sizes(0, 0);
    if new_flags != 0 {
        write_u32(wide(new_flags), 0);
    }
    // The name must have somewhere to go, and with two places the caller must
    // be able to learn which one has it.
    let answerable = match [fixed, dynamic].iter().filter(|&&at| at != 0).count() {
        0 => false,
        1 => true,
        _ => new_name != 0,
    };
    if !answerable || original == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let read = |at: Ptr| copy_string(GuestPtr::<UnicodeString>::new(wide(at)).read());
    let Some(name) = read(original) else { return NtStatus::NO_MEMORY.to_raw() };
    let default =
        if extension == 0 || has_extension(&name) { copy_string(UnicodeString::default()) } else { read(extension) };
    let Some(default) = default else { return NtStatus::NO_MEMORY.to_raw() };
    raw((|| {
        let file = redirectable(&name).ok_or(KEY_NOT_FOUND)?;
        let path = dll_file(file.iter().chain(&*default).copied()).ok_or(KEY_NOT_FOUND)??;
        sizes(2 * path.len(), 2 * (path.len() + 1));
        out.put(&path)
    })())
}
