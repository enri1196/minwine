//! `ConvertStringSecurityDescriptorToSecurityDescriptorA/W` (M11, D793):
//! a security descriptor string (SDDL) turned into a self-relative
//! security descriptor in `LocalAlloc` memory, which the caller frees with
//! `LocalFree` (Learn). God of War Ragnarok's crash client asks for one
//! before it creates its objects. The grammar and what it leaves out are
//! `rtl::sddl`'s. On Windows the function is sechost's, which advapi32
//! forwards to; minwine has no sechost.dll, so advapi32 holds it.

use guest_common::ptr::{GuestPtr, write_u32, write_u64};

use crate::imports::{self as k, LocalBlock};

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_UNKNOWN_REVISION: u32 = 1305;
/// `SDDL_REVISION_1`.
const SDDL_REVISION_1: u32 = 1;

fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    FALSE
}

/// The descriptor of the `len` units `at` gives, into `*out` and its size
/// into `*size` (if given).
fn convert(at: &dyn Fn(usize) -> u16, len: usize, revision: u32, out: u64, size: u64) -> u32 {
    if out == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if revision != SDDL_REVISION_1 {
        return fail(ERROR_UNKNOWN_REVISION);
    }
    let n = match rtl::sddl::convert(at, len, &mut |_, _| {}) {
        Ok(n) => n,
        Err(e) => return fail(e.win32()),
    };
    let Some(block) = LocalBlock::new(n as u64) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let dst = GuestPtr::<u8>::new(block.addr());
    let wrote = rtl::sddl::convert(at, len, &mut |o, b| {
        for (i, &v) in b.iter().enumerate() {
            dst.add(o + i).write(v);
        }
    });
    debug_assert_eq!(wrote, Ok(n));
    write_u64(out, block.into_raw());
    if size != 0 {
        write_u32(size, n as u32);
    }
    TRUE
}

/// `BOOL ConvertStringSecurityDescriptorToSecurityDescriptorW(LPCWSTR
/// StringSecurityDescriptor, DWORD StringSDRevision, PSECURITY_DESCRIPTOR
/// *SecurityDescriptor, PULONG SecurityDescriptorSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
    s: u64,
    revision: u32,
    out: u64,
    size: u64,
) -> u32 {
    if s == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let len = guest_common::ptr::wcslen(s);
    let units = GuestPtr::<u16>::new(s);
    convert(&|i| units.add(i).read(), len, revision, out, size)
}

/// `ConvertStringSecurityDescriptorToSecurityDescriptorA`: the same over
/// an ANSI string. SDDL is ASCII, so each byte is its own unit; a byte
/// above 0x7F matches nothing and is refused as the W form refuses it.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorA(
    s: u64,
    revision: u32,
    out: u64,
    size: u64,
) -> u32 {
    if s == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let len = guest_common::ptr::strlen(s);
    let bytes = GuestPtr::<u8>::new(s);
    convert(&|i| u16::from(bytes.add(i).read()), len, revision, out, size)
}
