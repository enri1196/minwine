//! `RtlDosApplyFileIsolationRedirection_Ustr` (D1277): the file a DLL name
//! stands for in the active activation context.
//!
//! What each argument is, is phnt's description of it, corrected by run
//! 52106714478 (D1416). Inferred: that the flags given back are 0, that the
//! sizes are 0 when there is no file, and the status without a string for the
//! name. Known from ReactOS's tests of Windows and not observed by us: that
//! with flag 1 the names in the system directory are redirected as well. The
//! private DLL path of a `.local` file (flag 1's other meaning) is not looked
//! at: no process here has one.

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;
use rtl::case::upcase;

use crate::actctx::dll_file;
use crate::pathextra::{Output, status};
use crate::ptr::{self, GuestPtr};
use crate::searchpath::{has_extension, separates, system_root};
use crate::text::{self, Text, copied, counted, optional};

const KEY_NOT_FOUND: NtStatus = NtStatus(0xC015_0008);

/// The part of `name` that can be redirected: all of a bare name, and with
/// `system` the file of one in the system directory.
fn redirectable(name: &[u16], system: bool) -> Option<&[u16]> {
    let at = name.iter().rposition(|&u| separates(u) || u == u16::from(b':')).map_or(0, |i| i + 1);
    let (directory, file) = name.split_at(at);
    let place = system_root().iter().chain(r"\System32\".encode_utf16());
    let ours = directory.is_empty() || system && directory.iter().map(|&u| upcase(u)).eq(place.map(upcase));
    (ours && !file.is_empty()).then_some(file)
}

/// The path of the file that `name` with the extension `extension` stands for.
fn redirected(name: &[u16], extension: &[u16], system: bool) -> Result<Text, NtStatus> {
    let file = redirectable(name, system).ok_or(KEY_NOT_FOUND)?;
    dll_file(file.iter().chain(extension).copied()).ok_or(KEY_NOT_FOUND)?
}

/// `NTSTATUS RtlDosApplyFileIsolationRedirection_Ustr(ULONG Flags,
/// PCUNICODE_STRING OriginalName, PCUNICODE_STRING Extension, PUNICODE_STRING
/// StaticString, PUNICODE_STRING DynamicString, PUNICODE_STRING *NewName,
/// PULONG NewFlags, PSIZE_T FilePartPrefixCch, PSIZE_T BytesRequired)`: the
/// redirected name goes to the static string, or to a new one in the dynamic
/// string when it does not fit; `NewName` says which. `FilePartPrefixCch` is
/// the characters before its file part, and `BytesRequired` says `MAX_PATH`
/// characters however short the name (run 52106714478, D1416); that a longer
/// one's own size is said is inferred.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlDosApplyFileIsolationRedirection_Ustr(
    flags: u32,
    original: GuestPtr<UnicodeString>,
    extension: GuestPtr<UnicodeString>,
    fixed: GuestPtr<UnicodeString>,
    dynamic: GuestPtr<UnicodeString>,
    new_name: GuestPtr<GuestPtr<UnicodeString>>,
    new_flags: GuestPtr<u32>,
    size: GuestPtr<usize>,
    required: GuestPtr<usize>,
) -> NtStatus {
    const RESPECT_DOT_LOCAL: u32 = 1;
    const MAX_PATH: usize = 260;
    let sizes = |prefix: usize, room: usize| {
        for (at, n) in [(size, prefix), (required, room)] {
            if !at.is_null() {
                at.write(n);
            }
        }
    };
    let out = Output::new(fixed, dynamic, new_name, GuestPtr::null());
    sizes(0, 0);
    if !new_flags.is_null() {
        new_flags.write(0);
    }
    // With two places the caller must be able to learn which one has the name.
    // Without any, `put` finds no room.
    if original.is_null() || (!fixed.is_null() && !dynamic.is_null() && new_name.is_null()) {
        return NtStatus::INVALID_PARAMETER;
    }
    let path = copied(counted(original.read())).and_then(|name| {
        let (name, default) = ptr::keeping(name, |name| match has_extension(name) {
            true => text::with_room(0),
            false => copied(optional(extension)),
        });
        redirected(&name, &default?, flags & RESPECT_DOT_LOCAL != 0)
    });
    status(path.and_then(|path| {
        let file = path.iter().rposition(|&u| separates(u)).map_or(0, |i| i + 1);
        out.put_with(path, |path| sizes(file, 2 * MAX_PATH.max(path.len() + 1)))
    }))
}
