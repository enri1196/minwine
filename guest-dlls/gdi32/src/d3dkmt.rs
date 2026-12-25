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
//! - `D3DKMTEnumAdapters`, `D3DKMTEnumAdapters2` and
//!   `D3DKMTQueryAdapterInfo` (D849) answer from the display driver
//!   identity: the adapters with a class key (D845), in adapter LUID order,
//!   each found through the runtime's record of the card behind its LUID.
//!   `KMTQAITYPE_UMDRIVERNAME` names an AMD card's D3D12 user-mode driver,
//!   minwine's `System32\amdxc64.dll` (D857), and nothing in a 32-bit
//!   program, for which there is none (D1171); `KMTQAITYPE_UMDRIVERPRIVATE`
//!   answers AMD's private record with the card's GPU family and revision
//!   (D1021).
//!
//! The layouts are `d3dkmthk.h`'s; the x86 ones are its declarations at
//! i686's alignment (D1171). Every status here is inferred (Windows
//! answers from its display driver); `m10_dxvk_imports` records what Windows
//! returns for the same calls.

use core::fmt::Write;

use gpu_driver::{Text, kmt};
use guest_common::field;
use guest_common::log::{Once, log};
use guest_common::sync::SpinLock;
use nt_types::abi::{
    AmdUmdPrivateIds, D3dkmtAdapterInfo, D3dkmtCreateDevice, D3dkmtEnumAdapters, D3dkmtEnumAdapters2,
    D3dkmtOpenAdapterFromLuid, D3dkmtQueryAdapterInfo, KuserSharedData, Plain, SystemBasicInformation,
};
use nt_types::window::{self as op, ADAPTER_BOOT_VGA, ADAPTER_LUIDS, AdapterRecord, is_adapter_luid};

use crate::ptr::{self, GuestPtr, GuestSlice};

use kmt::{BUFFER_TOO_SMALL, INVALID_PARAMETER, NO_MEMORY, NOT_SUPPORTED, SUCCESS};
use nt_types::Ptr;

const SLOTS: usize = 64;
/// A handle is this bit and its slot plus 1, shifted by 6 (the low bits
/// of Windows' D3DKMT handles are 0; minwine's values are its own).
const HANDLE_BASE: u32 = 0x4000_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Free,
    /// An adapter and its LUID.
    Adapter(u64),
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
/// `AdapterLuid` at 0, `hAdapter` out at 8, 12 bytes in both widths.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTOpenAdapterFromLuid(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let p = GuestPtr::<D3dkmtOpenAdapterFromLuid>::new(desc);
    let mut d = p.read();
    // The display adapter's LUID, or another card's (D825).
    if !is_adapter_luid(d.adapter_luid.to_u64()) {
        return INVALID_PARAMETER;
    }
    let Some(h) = insert(&mut TABLE.lock(), Slot::Adapter(d.adapter_luid.to_u64())) else { return NO_MEMORY };
    d.h_adapter = h;
    p.write(d);
    SUCCESS
}

/// `NTSTATUS D3DKMTCloseAdapter(const D3DKMT_CLOSEADAPTER *)`: `hAdapter`
/// at 0. Its devices stay until destroyed.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTCloseAdapter(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let mut t = TABLE.lock();
    match slot_of(ptr::read_u32(desc)) {
        Some(i) if matches!(t[i], Slot::Adapter(_)) => {
            t[i] = Slot::Free;
            SUCCESS
        }
        _ => INVALID_PARAMETER,
    }
}

/// `NTSTATUS D3DKMTCreateDevice(D3DKMT_CREATEDEVICE *)`: `hAdapter` at 0
/// (an open adapter's), `hDevice` out at 12 (x86: 8). No command buffer
/// or lists: their pointers and sizes (16 to 56; x86: 12 to 32) are written 0.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTCreateDevice(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let mut t = TABLE.lock();
    let Some(a) = slot_of(ptr::read_u32(desc)).filter(|&i| matches!(t[i], Slot::Adapter(_))) else {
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
pub extern "system" fn D3DKMTDestroyDevice(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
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
pub extern "system" fn D3DKMTEscape(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let t = TABLE.lock();
    match slot_of(ptr::read_u32(desc)) {
        Some(i) if matches!(t[i], Slot::Adapter(_)) => NOT_SUPPORTED,
        _ => INVALID_PARAMETER,
    }
}

/// The bridge's record of display adapter `index`, in adapter LUID order
/// (D849); `None` past the last.
fn host_adapter(index: u64) -> Option<AdapterRecord> {
    let mut r = AdapterRecord::default();
    (crate::call_e(op::ADAPTER, &[index, ptr::addr_of(&mut r)]).0 == 1).then_some(r)
}

/// An adapter D3DKMT lists: its LUID, the bridge's record of its card and
/// its class key.
#[derive(Clone, Copy)]
struct Listed {
    rec: AdapterRecord,
    key: display_class::Adapter,
}

/// The class key (D845) of the card `rec` describes: the one at its PCI
/// address with its ids.
fn class_key(rec: &AdapterRecord) -> Option<display_class::Adapter> {
    for index in 0..64 {
        let a = display_class::adapter(index)?;
        if (a.bus, a.slot, a.function) == (rec.bus, rec.slot, rec.function)
            && (a.id.vendor, a.id.device) == (rec.vendor, rec.device)
        {
            return Some(a);
        }
    }
    None
}

/// The adapter of LUID `luid`, when its card has a class key.
fn adapter_of(luid: u64) -> Option<Listed> {
    (0..ADAPTER_LUIDS)
        .map_while(host_adapter)
        .find(|r| r.luid == luid)
        .and_then(|rec| Some(Listed { rec, key: class_key(&rec)? }))
}

/// The adapters D3DKMT lists (D849): the cards with a class key, the
/// cards a driver of minwine's describes, in adapter LUID order.
fn listed(out: &mut [Option<Listed>; kmt::MAX_ENUM_ADAPTERS]) -> usize {
    let mut n = 0;
    for rec in (0..ADAPTER_LUIDS).map_while(host_adapter) {
        if n < out.len()
            && let Some(key) = class_key(&rec)
        {
            out[n] = Some(Listed { rec, key });
            n += 1;
        }
    }
    n
}

/// Open a handle on each of the `n` listed adapters and write their
/// `D3DKMT_ADAPTERINFO` records into `out`; `STATUS_NO_MEMORY`, opening
/// none, when the table is full.
fn open_listed(list: &[Option<Listed>; kmt::MAX_ENUM_ADAPTERS], n: usize, out: GuestPtr<D3dkmtAdapterInfo>) -> u32 {
    let mut handles = [0u32; kmt::MAX_ENUM_ADAPTERS];
    {
        let mut t = TABLE.lock();
        for (i, l) in list.iter().take(n).enumerate() {
            let luid = l.map_or(0, |l| l.rec.luid);
            match insert(&mut t, Slot::Adapter(luid)) {
                Some(h) => handles[i] = h,
                None => {
                    for h in &handles[..i] {
                        if let Some(s) = slot_of(*h) {
                            t[s] = Slot::Free;
                        }
                    }
                    return NO_MEMORY;
                }
            }
        }
    }
    for (i, l) in list.iter().take(n).enumerate() {
        let Some(l) = l else { continue };
        out.add(i).write(kmt::adapter_info(handles[i], l.rec.luid, l.rec.sources));
    }
    SUCCESS
}

/// The lines logged once: bit 0 `D3DKMTEnumAdapters`, bit 1
/// `D3DKMTEnumAdapters2`, bit 2 an adapter without a class key.
static NOTED: Once = Once::new();
/// `D3DKMTQueryAdapterInfo`'s types logged: bit `Type` (63 for 63 and
/// above), the first time each is asked for.
static TYPES: Once = Once::new();

fn note_enum(bit: u64, name: &str, n: usize) {
    if NOTED.first(1 << bit) {
        let mut t = Text::<96>::default();
        let _ = write!(t, "gdi32: {name} lists {n} adapter(s) (D849)");
        log(&[t.as_bytes()]);
    }
}

fn note_type(ty: u32, status: u32) {
    if TYPES.first(1 << ty.min(63)) {
        let mut t = Text::<128>::default();
        let what = match status {
            SUCCESS => "answered",
            NOT_SUPPORTED => "not supported",
            _ => "refused",
        };
        let _ = write!(t, "gdi32: D3DKMTQueryAdapterInfo type {ty} {what} ({status:#010x}, D849)");
        log(&[t.as_bytes()]);
    }
}

/// `NTSTATUS D3DKMTEnumAdapters2(const D3DKMT_ENUMADAPTERS2 *)`:
/// `NumAdapters` at 0, `pAdapters` at 8 (x86: 4, D849). A NULL `pAdapters` asks
/// for the count (Learn's remarks; its table lists it as
/// `STATUS_INVALID_PARAMETER`, which the remarks' first call contradicts);
/// an array short of them is `STATUS_BUFFER_TOO_SMALL` with the count
/// written (inferred: Learn leaves `NumAdapters` undefined). Each record's
/// handle is a new one, which `D3DKMTCloseAdapter` closes (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTEnumAdapters2(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let p = GuestPtr::<D3dkmtEnumAdapters2>::new(desc);
    let d = p.read();
    let mut list = [None; kmt::MAX_ENUM_ADAPTERS];
    let n = listed(&mut list);
    note_enum(1, "D3DKMTEnumAdapters2", n);
    let count = D3dkmtEnumAdapters2 { num_adapters: n as u32, ..d };
    let adapters = nt_types::wide(d.adapters);
    if adapters != 0 {
        if (d.num_adapters as usize) < n {
            p.write(count);
            return BUFFER_TOO_SMALL;
        }
        let st = open_listed(&list, n, GuestPtr::new(adapters));
        if st != SUCCESS {
            return st;
        }
    }
    p.write(count);
    SUCCESS
}

/// `NTSTATUS D3DKMTEnumAdapters(D3DKMT_ENUMADAPTERS *)`: `NumAdapters` at
/// 0, then 16 `D3DKMT_ADAPTERINFO` records (D849): the same adapters as
/// `D3DKMTEnumAdapters2`, each with a new handle.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTEnumAdapters(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let mut list = [None; kmt::MAX_ENUM_ADAPTERS];
    let n = listed(&mut list);
    note_enum(0, "D3DKMTEnumAdapters", n);
    let p = GuestPtr::<D3dkmtEnumAdapters>::new(desc);
    let st = open_listed(&list, n, GuestSlice::from(field!(p, D3dkmtEnumAdapters.adapters)).ptr());
    if st != SUCCESS {
        return st;
    }
    field!(p, D3dkmtEnumAdapters.num_adapters).write(n as u32);
    SUCCESS
}

/// The physical memory the system has, in bytes (`SYSTEM_BASIC_INFORMATION`).
fn physical_memory() -> u64 {
    let mut b = SystemBasicInformation::default();
    let size = core::mem::size_of::<SystemBasicInformation>() as u32;
    if crate::imports::NtQuerySystemInformation(0, ptr::addr_of(&mut b), size, 0) != 0 {
        return 0;
    }
    u64::from(b.page_size) * u64::from(b.number_of_physical_pages)
}

/// `NTSTATUS D3DKMTQueryAdapterInfo(const D3DKMT_QUERYADAPTERINFO *)`:
/// `hAdapter` at 0, `Type` at 4, `pPrivateDriverData` at 8,
/// `PrivateDriverDataSize` at 16 (x86: 12, D849). The types `gpu_driver::kmt`
/// answers, from the adapter's class key and card; any other type is
/// `STATUS_NOT_SUPPORTED`. Each type is logged the first time it is asked
/// for. A NULL descriptor or buffer, a handle that is no open adapter's
/// and a buffer of another size than the type's are
/// `STATUS_INVALID_PARAMETER` (Learn: "Parameters were validated and
/// determined to be incorrect").
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTQueryAdapterInfo(desc: Ptr) -> u32 {
    let desc = nt_types::wide(desc);
    if desc == 0 {
        return INVALID_PARAMETER;
    }
    let d = GuestPtr::<D3dkmtQueryAdapterInfo>::new(desc).read();
    let (ty, data, size) = (d.ty, nt_types::wide(d.private_driver_data), d.private_driver_data_size as usize);
    let luid = {
        let t = TABLE.lock();
        match slot_of(d.h_adapter).map(|i| t[i]) {
            Some(Slot::Adapter(luid)) => luid,
            _ => return INVALID_PARAMETER,
        }
    };
    let st = query(luid, ty, data, size);
    note_type(ty, st);
    st
}

fn query(luid: u64, ty: u32, data: u64, size: usize) -> u32 {
    if data == 0 {
        return INVALID_PARAMETER;
    }
    let Some(expected) = kmt::size_of(ty) else { return NOT_SUPPORTED };
    // UMDRIVERPRIVATE's size is AMD's, checked once the card is known
    // (another vendor's is not supported whatever its size, D1021).
    if size != expected && ty != kmt::qai::UMDRIVERPRIVATE {
        return INVALID_PARAMETER;
    }
    let Some(l) = adapter_of(luid) else {
        // An adapter LUID without a card, or a card without a driver
        // identity (D848): nothing to answer from.
        if NOTED.first(1 << 2) {
            log(&[b"gdi32: D3DKMTQueryAdapterInfo on an adapter without a class key: STATUS_NOT_SUPPORTED (D849)"]);
        }
        return NOT_SUPPORTED;
    };
    // The Windows directory, which begins a user-mode driver's path (D857).
    let root = field!(ptr::kuser_shared_data(), KuserSharedData.nt_system_root).read();
    let a = kmt::Adapter {
        id: l.key.id,
        bus: l.key.bus,
        slot: l.key.slot,
        function: l.key.function,
        pci_class: l.rec.class,
        boot_vga: l.rec.flags & ADAPTER_BOOT_VGA != 0,
        name: l.key.name.as_str(),
        driver_version: l.key.driver_version.as_str(),
        memory: l.key.memory,
        // Windows lets an adapter share half of the system's memory
        // (inferred, D849).
        shared_memory: physical_memory() / 2,
        system_root: &root[..root.iter().position(|&u| u == 0).unwrap_or(root.len())],
        amd_family: l.rec.amd_family,
        amd_revision: l.rec.amd_revision,
    };
    if ty == kmt::qai::UMDRIVERPRIVATE {
        return umd_private(&a, data, size);
    }
    let mut buf = [0u8; 2080];
    let b = &mut buf[..expected];
    ptr::read_bytes_into(GuestPtr::new(data), b);
    let st = kmt::query(&a, ty, b);
    if st == SUCCESS {
        ptr::write_bytes(GuestPtr::new(data), b);
    }
    st
}

/// `KMTQAITYPE_UMDRIVERPRIVATE` (D1021) into the caller's `size` bytes at
/// `data`: AMD's record, zero but for the card's ids
/// (`kmt::umd_private`). Written in place: the record is larger
/// than the other answers' stack buffer.
fn umd_private(a: &kmt::Adapter<'_>, data: u64, size: usize) -> u32 {
    let ids = match kmt::umd_private(a, size) {
        Ok(v) => v,
        Err(st) => return st,
    };
    let zero = [0u8; 512];
    let mut at = 0;
    while at < size {
        let n = (size - at).min(zero.len());
        ptr::write_bytes(GuestPtr::new(data + at as u64), &zero[..n]);
        at += n;
    }
    let mut b = [0u8; <AmdUmdPrivateIds as Plain>::SIZE];
    ids.write_to(&mut b);
    ptr::write_bytes(GuestPtr::new(data + kmt::AMD_UMD_PRIVATE_IDS as u64), &b);
    SUCCESS
}

/// The calls that would make an object minwine does not have.
macro_rules! not_supported {
    ($($(#[$m:meta])* $name:ident;)*) => {$(
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(_desc: Ptr) -> u32 {
            NOT_SUPPORTED
        }
    )*};
}

/// The calls that name an object no handle of minwine's can be.
macro_rules! invalid {
    ($($(#[$m:meta])* $name:ident;)*) => {$(
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(_desc: Ptr) -> u32 {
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
    _objects: Ptr,
    _attributes: Ptr,
    _access: u32,
    _out: Ptr,
) -> u32 {
    INVALID_PARAMETER
}
