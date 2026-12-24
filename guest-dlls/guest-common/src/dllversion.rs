//! `DllGetVersion`'s answer (shlwapi.h), which several DLLs export.

use nt_types::Ptr;
use nt_types::abi::{DllVersionInfo, DllVersionInfo2};

use crate::field;
use crate::ptr::GuestPtr;

const E_INVALIDARG: u32 = 0x8007_0057;

/// Answer `DllGetVersion(DLLVERSIONINFO *info)` with the version
/// `(major, minor, build)`, DLLVER_PLATFORM_NT; a DLLVERSIONINFO2 also gets
/// its packed version. Any other `cbSize` is `E_INVALIDARG`.
pub fn answer(info: Ptr, (major, minor, build): (u32, u32, u32)) -> u32 {
    let info = nt_types::wide(info);
    if info == 0 {
        return E_INVALIDARG;
    }
    // Field by field after cbSize, the tail only for the 32-byte form
    // (D688 rule 10).
    let v = GuestPtr::<DllVersionInfo>::new(info);
    let size = field!(v, DllVersionInfo.cb_size).read();
    let (v1, v2) = (size_of::<DllVersionInfo>() as u32, size_of::<DllVersionInfo2>() as u32);
    if size != v1 && size != v2 {
        return E_INVALIDARG;
    }
    field!(v, DllVersionInfo.major_version).write(major);
    field!(v, DllVersionInfo.minor_version).write(minor);
    field!(v, DllVersionInfo.build_number).write(build);
    field!(v, DllVersionInfo.platform_id).write(DllVersionInfo::PLATFORM_NT);
    if size == v2 {
        let v = v.cast::<DllVersionInfo2>();
        field!(v, DllVersionInfo2.flags).write(0);
        let packed = (u64::from(major) << 48) | (u64::from(minor) << 32) | (u64::from(build) << 16);
        field!(v, DllVersionInfo2.version).write(packed);
    }
    0
}
