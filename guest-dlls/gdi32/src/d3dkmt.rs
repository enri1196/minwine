//! The D3DKMT thunks DXVK 3.2.1 imports (D764), answered from what minwine
//! has: one display adapter (`nt_types::window::ADAPTER_LUID`), the host's
//! other graphics cards on the LUIDs after it (D825), and no kernel-mode
//! display driver.
//!
//! - An adapter opened by that LUID and the devices created on it are
//!   handles of a table in this DLL, which close and destroy take back.
//! - Shared resources, keyed mutexes, synchronization objects, allocations
//!   and GDI DCs over memory are features minwine does not have: a call
//!   that names an object fails with `STATUS_INVALID_PARAMETER` (no handle
//!   it could name exists), one that would make one with
//!   `STATUS_NOT_SUPPORTED`.
//! - `D3DKMTEscape` reaches no driver: `STATUS_NOT_SUPPORTED` for minwine's
//!   adapter, `STATUS_INVALID_PARAMETER` for any other handle.
//!
//! The layouts are `d3dkmthk.h`'s. Every status here is inferred (Windows
//! answers from its display driver); `m10_dxvk_imports` records what Windows
//! returns for the same calls.

use guest_common::sync::SpinLock;
use nt_types::abi::{D3dkmtCreateDevice, D3dkmtOpenAdapterFromLuid};
use nt_types::window::is_adapter_luid;

use crate::ptr::{self, GuestPtr};

const SUCCESS: u32 = 0;
const INVALID_PARAMETER: u32 = 0xC000_000D;
const NOT_SUPPORTED: u32 = 0xC000_00BB;
const NO_MEMORY: u32 = 0xC000_0017;

const SLOTS: usize = 64;
/// A handle is this bit and its slot plus 1, shifted by 6 (the low bits
/// of Windows' D3DKMT handles are 0; minwine's values are its own).
const HANDLE_BASE: u32 = 0x4000_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Free,
    Adapter,
    /// A device and its adapter's slot.
    Device(usize),
}

static TABLE: SpinLock<[Slot; SLOTS]> = SpinLock::new([Slot::Free; SLOTS]);

fn handle_of(slot: usize) -> u32 {
    HANDLE_BASE | ((slot as u32 + 1) << 6)
}

fn slot_of(h: u32) -> Option<usize> {
    if h & HANDLE_BASE == 0 || h & 0x3f != 0 {
        return None;
    }
    let s = ((h & !HANDLE_BASE) >> 6) as usize;
    (1..=SLOTS).contains(&s).then(|| s - 1)
}

/// Put `slot` in a free entry; its handle, or `None` when the table is full.
fn insert(t: &mut [Slot; SLOTS], slot: Slot) -> Option<u32> {
    let i = t.iter().position(|&s| s == Slot::Free)?;
    t[i] = slot;
    Some(handle_of(i))
}

/// `NTSTATUS D3DKMTOpenAdapterFromLuid(D3DKMT_OPENADAPTERFROMLUID *)`:
/// `AdapterLuid` at 0, `hAdapter` out at 8.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTOpenAdapterFromLuid(desc: u64) -> u32 {
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let p = GuestPtr::<D3dkmtOpenAdapterFromLuid>::new(desc);
    let mut d = p.read();
    // The display adapter's LUID, or another card's (D825).
    if !is_adapter_luid(d.adapter_luid.to_u64()) {
        return INVALID_PARAMETER;
    }
    let Some(h) = insert(&mut TABLE.lock(), Slot::Adapter) else { return NO_MEMORY };
    d.h_adapter = h;
    p.write(d);
    SUCCESS
}

/// `NTSTATUS D3DKMTCloseAdapter(const D3DKMT_CLOSEADAPTER *)`: `hAdapter`
/// at 0. Its devices stay until destroyed.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTCloseAdapter(desc: u64) -> u32 {
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let mut t = TABLE.lock();
    match slot_of(ptr::read_u32(desc)) {
        Some(i) if t[i] == Slot::Adapter => {
            t[i] = Slot::Free;
            SUCCESS
        }
        _ => INVALID_PARAMETER,
    }
}

/// `NTSTATUS D3DKMTCreateDevice(D3DKMT_CREATEDEVICE *)`: `hAdapter` at 0
/// (an open adapter's), `hDevice` out at 12. No command buffer or lists:
/// their pointers and sizes (16 to 56) are written 0.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTCreateDevice(desc: u64) -> u32 {
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let mut t = TABLE.lock();
    let Some(a) = slot_of(ptr::read_u32(desc)).filter(|&i| t[i] == Slot::Adapter) else {
        return INVALID_PARAMETER;
    };
    let Some(h) = insert(&mut t, Slot::Device(a)) else { return NO_MEMORY };
    let p = GuestPtr::<D3dkmtCreateDevice>::new(desc);
    let d = p.read();
    p.write(D3dkmtCreateDevice {
        h_adapter: d.h_adapter,
        _pad0: d._pad0,
        flags: d.flags,
        h_device: h,
        ..D3dkmtCreateDevice::default()
    });
    SUCCESS
}

/// `NTSTATUS D3DKMTDestroyDevice(const D3DKMT_DESTROYDEVICE *)`: `hDevice`
/// at 0.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTDestroyDevice(desc: u64) -> u32 {
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let mut t = TABLE.lock();
    match slot_of(ptr::read_u32(desc)) {
        Some(i) if matches!(t[i], Slot::Device(_)) => {
            t[i] = Slot::Free;
            SUCCESS
        }
        _ => INVALID_PARAMETER,
    }
}

/// `NTSTATUS D3DKMTEscape(const D3DKMT_ESCAPE *)`: `hAdapter` at 0. No
/// driver takes the escape.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTEscape(desc: u64) -> u32 {
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let t = TABLE.lock();
    match slot_of(ptr::read_u32(desc)) {
        Some(i) if t[i] == Slot::Adapter => NOT_SUPPORTED,
        _ => INVALID_PARAMETER,
    }
}

/// The calls that would make an object minwine does not have.
macro_rules! not_supported {
    ($($(#[$m:meta])* $name:ident;)*) => {$(
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(_desc: u64) -> u32 {
            NOT_SUPPORTED
        }
    )*};
}

/// The calls that name an object no handle of minwine's can be.
macro_rules! invalid {
    ($($(#[$m:meta])* $name:ident;)*) => {$(
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(_desc: u64) -> u32 {
            INVALID_PARAMETER
        }
    )*};
}

not_supported! {
    /// `NTSTATUS D3DKMTCreateKeyedMutex2(D3DKMT_CREATEKEYEDMUTEX2 *)`.
    D3DKMTCreateKeyedMutex2;
    /// `NTSTATUS D3DKMTCreateDCFromMemory(D3DKMT_CREATEDCFROMMEMORY *)`.
    D3DKMTCreateDCFromMemory;
}

invalid! {
    /// `NTSTATUS D3DKMTDestroyDCFromMemory(const D3DKMT_DESTROYDCFROMMEMORY *)`.
    D3DKMTDestroyDCFromMemory;
    /// `NTSTATUS D3DKMTDestroyAllocation(const D3DKMT_DESTROYALLOCATION *)`.
    D3DKMTDestroyAllocation;
    /// `NTSTATUS D3DKMTDestroyKeyedMutex(const D3DKMT_DESTROYKEYEDMUTEX *)`.
    D3DKMTDestroyKeyedMutex;
    /// `NTSTATUS D3DKMTDestroySynchronizationObject(const D3DKMT_DESTROYSYNCHRONIZATIONOBJECT *)`.
    D3DKMTDestroySynchronizationObject;
    /// `NTSTATUS D3DKMTOpenKeyedMutex(D3DKMT_OPENKEYEDMUTEX *)`.
    D3DKMTOpenKeyedMutex;
    /// `NTSTATUS D3DKMTOpenResource2(D3DKMT_OPENRESOURCE *)`.
    D3DKMTOpenResource2;
    /// `NTSTATUS D3DKMTOpenResourceFromNtHandle(D3DKMT_OPENRESOURCEFROMNTHANDLE *)`.
    D3DKMTOpenResourceFromNtHandle;
    /// `NTSTATUS D3DKMTOpenSynchronizationObject(D3DKMT_OPENSYNCHRONIZATIONOBJECT *)`.
    D3DKMTOpenSynchronizationObject;
    /// `NTSTATUS D3DKMTOpenSyncObjectFromNtHandle(D3DKMT_OPENSYNCOBJECTFROMNTHANDLE *)`.
    D3DKMTOpenSyncObjectFromNtHandle;
    /// `NTSTATUS D3DKMTQueryResourceInfo(D3DKMT_QUERYRESOURCEINFO *)`.
    D3DKMTQueryResourceInfo;
    /// `NTSTATUS D3DKMTQueryResourceInfoFromNtHandle(D3DKMT_QUERYRESOURCEINFOFROMNTHANDLE *)`.
    D3DKMTQueryResourceInfoFromNtHandle;
}

/// `NTSTATUS D3DKMTShareObjects(UINT cObjects, const D3DKMT_HANDLE
/// *hObjects, POBJECT_ATTRIBUTES pObjectAttributes, DWORD dwDesiredAccess,
/// HANDLE *phSharedNtHandle)`: no object of minwine's can be shared.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTShareObjects(
    _count: u32,
    _objects: u64,
    _attributes: u64,
    _access: u32,
    _out: u64,
) -> u32 {
    INVALID_PARAMETER
}
