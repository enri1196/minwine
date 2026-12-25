//! `RtlDosApplyFileIsolationRedirection_Ustr` (D1167): the file a DLL name
//! stands for in the active activation context.
//!
//! phnt declares the function without a rule. That a name with nothing to
//! redirect is `STATUS_SXS_KEY_NOT_FOUND`, that only its last component is
//! looked up and gets the extension, and that which string is used is stored,
//! are known from ReactOS's `dll/ntdll/rtl/libsupp.c`. The private DLL path of
//! a `.local` file (flag 1) is not looked at: no process here has one.

use nt_types::abi::UnicodeString;
use nt_types::{NtStatus, Ptr, wide};

use crate::actctx::dll_file;
use crate::path::copy_string;
use crate::pathextra::{Output, raw};
use crate::ptr::{GuestPtr, write_ptr, write_u32};

const KEY_NOT_FOUND: NtStatus = NtStatus(0xC015_0008);

/// `NTSTATUS RtlDosApplyFileIsolationRedirection_Ustr(ULONG Flags,
/// PCUNICODE_STRING OriginalName, PCUNICODE_STRING Extension, PUNICODE_STRING
/// StaticString, PUNICODE_STRING DynamicString, PUNICODE_STRING *NewName,
/// PULONG NewFlags, PSIZE_T FileNameSize, PSIZE_T RequiredLength)`: the
/// characters before the file name go to `FileNameSize`, and `NewFlags` gets 0
/// (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosApplyFileIsolationRedirection_Ustr(
    _flags: u32,
    name: Ptr,
    extension: Ptr,
    fixed: Ptr,
    dynamic: Ptr,
    out: Ptr,
    new_flags: Ptr,
    prefix: Ptr,
    required: Ptr,
) -> u32 {
    if name == 0 || (fixed == 0 && dynamic == 0) || (fixed != 0 && dynamic != 0 && out == 0) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let out = Output::new(fixed, dynamic, out, required);
    let read = |at: Ptr| {
        copy_string(if at == 0 { UnicodeString::default() } else { GuestPtr::<UnicodeString>::new(wide(at)).read() })
    };
    let (Some(name), Some(extension)) = (read(name), read(extension)) else { return NtStatus::NO_MEMORY.to_raw() };
    let file = &name[name.iter().rposition(|&u| u == u16::from(b'\\')).map_or(0, |at| at + 1)..];
    let extension = if file.contains(&u16::from(b'.')) { &[][..] } else { &extension[..] };
    raw((|| {
        if file.is_empty() {
            return Err(KEY_NOT_FOUND);
        }
        let (path, file) = dll_file(file.iter().chain(extension).copied()).ok_or(KEY_NOT_FOUND)??;
        out.put(&path)?;
        if prefix != 0 {
            write_ptr(wide(prefix), file as u64);
        }
        if new_flags != 0 {
            write_u32(wide(new_flags), 0);
        }
        Ok(())
    })())
}
