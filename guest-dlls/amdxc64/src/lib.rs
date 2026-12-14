//! Our amdxc64.dll (M11, D857): the extension entry point of AMD's D3D12
//! user-mode driver, `AmdExtD3DCreateInterface`, as AMD GPU Services 6.1
//! finds it. AGS asks D3DKMT for the adapter's D3D12 user-mode driver
//! (`KMTQAITYPE_UMDRIVERNAME`, which gdi32 answers with this DLL's path for
//! an AMD card), loads it, and asks it for its extension interfaces; when it
//! has none, AGS creates the device with `D3D12CreateDevice` and reports no
//! extension (docs/m11-evidence/target-ags/ags-dx12-createdevice.txt).
//!
//! minwine implements none of AMD's extension interfaces: every interface id
//! is answered `E_NOINTERFACE` with a NULL object, and logged once through
//! minwine's log (D66). The function's signature is AMD's public header's
//! (`AmdExtD3D.h`, GPUOpen-Tools/common_src_amddxext, MIT). The statuses for
//! a NULL `riid` or `ppvObject` are COM's conventions (inferred: no native
//! AMD run).
//!
//! The DLL is in `System32` only on a host with an AMD card (D848, D857).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
const E_INVALIDARG: u32 = 0x8007_0057;

/// The interface ids already logged.
static ASKED: SpinLock<([[u8; 16]; 16], usize)> = SpinLock::new(([[0; 16]; 16], 0));

/// `iid` in the registry form, `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
fn guid_text(iid: &[u8; 16]) -> [u8; 38] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    // Data1, Data2 and Data3 are little-endian; Data4 is bytes in order.
    let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut t = [b'-'; 38];
    t[0] = b'{';
    t[37] = b'}';
    let mut at = 1;
    for (i, &b) in order.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            at += 1;
        }
        t[at] = HEX[usize::from(iid[b] >> 4)];
        t[at + 1] = HEX[usize::from(iid[b] & 15)];
        at += 2;
    }
    t
}

/// Log an interface id, the first time it is asked for.
fn log_asked(iid: &[u8; 16]) {
    let mut seen = ASKED.lock();
    let (ids, n) = &mut *seen;
    if ids[..*n].contains(iid) || *n == ids.len() {
        return;
    }
    ids[*n] = *iid;
    *n += 1;
    drop(seen);
    guest_common::log::log(&[
        b"amdxc64: AmdExtD3DCreateInterface(",
        &guid_text(iid),
        b") has no such extension: E_NOINTERFACE (D857)",
    ]);
}

/// `HRESULT AmdExtD3DCreateInterface(IUnknown *pOuter, REFIID riid, void
/// **ppvObject)`: no AMD extension interface is implemented, so every
/// `riid` is `E_NOINTERFACE` with `*ppvObject` NULL. `pOuter` (a D3D12
/// device, or NULL) is not used. A NULL `ppvObject` is `E_POINTER`, a NULL
/// `riid` `E_INVALIDARG` (with `*ppvObject` NULL).
#[unsafe(no_mangle)]
pub extern "system" fn AmdExtD3DCreateInterface(_outer: u64, riid: u64, object: u64) -> u32 {
    if object == 0 {
        return E_POINTER;
    }
    ptr::write_u64(object, 0);
    if riid == 0 {
        return E_INVALIDARG;
    }
    let mut iid = [0u8; 16];
    ptr::read_bytes_into(GuestPtr::new(riid), &mut iid);
    log_asked(&iid);
    E_NOINTERFACE
}
