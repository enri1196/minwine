//! D3DKMT's resources, keyed mutexes and synchronization objects: the shared
//! GPU objects of the handle table (D938), through `MinwineGpuShare` (D1661).
//!
//! DXVK and vkd3d-proton share a texture so: the memory is Vulkan's, exported as a Win32
//! handle; the texture's description, which Vulkan knows nothing of, is the resource's
//! "private runtime data" here. An opener reads that first, then imports the
//! memory into an image of that description.
//!
//! The statuses are inferred: Learn names `STATUS_INVALID_PARAMETER` and
//! `STATUS_BUFFER_TOO_SMALL` among the values these functions return, without
//! saying which mistake gives which.

use nt_types::abi::{
    D3dkmtAcquireKeyedMutex, D3dkmtCreateKeyedMutex2, D3dkmtDestroyAllocation, D3dkmtOpenByGlobal, D3dkmtOpenResource,
    D3dkmtOpenResourceFromNtHandle, D3dkmtOpenSyncObjectFromNtHandle, D3dkmtQueryResourceInfo,
    D3dkmtQueryResourceInfoFromNtHandle, D3dkmtReleaseKeyedMutex, ObjectAttributes, UnicodeString,
};
use nt_types::gpushare::{SLOTS, by, kind, op};
use nt_types::{NtStatus, RawCall, Sysno, wide_s};

use super::{BUFFER_TOO_SMALL, INVALID_PARAMETER, SUCCESS, device, read, read_over, status, write};
use crate::handle::Handle;
use crate::imports as k;
use crate::ptr::{self, GuestPtr, place};

const ACCESS_VIOLATION: u32 = NtStatus::ACCESS_VIOLATION.0;
const PENDING: u32 = NtStatus::PENDING.0;
const TIMEOUT: u32 = NtStatus::TIMEOUT.0;

/// A D3DKMT handle is this bit and a handle of the process.
const LOCAL: u32 = 0x8000_0000;

/// The process's handle behind a D3DKMT one, which 0 is not.
fn inner(local: u32) -> Result<u64, u32> {
    if local & LOCAL != 0 { Ok(u64::from(local & !LOCAL)) } else { Err(INVALID_PARAMETER) }
}

/// The D3DKMT handle over a handle of the process; 0 for none.
fn local(h: u64) -> u32 {
    if h == 0 { 0 } else { LOCAL | h as u32 }
}

/// An address as the block holds it.
fn place_of<T>(p: GuestPtr<T>) -> u64 {
    p.addr() // raw-address: the block is 64-bit numbers in both widths
}

/// `MinwineGpuShare`: the block after the call, and the call's status.
fn call(operation: u32, args: &[u64]) -> ([u64; SLOTS], u32) {
    let mut block = [0; SLOTS];
    block[..args.len()].copy_from_slice(args);
    let at = place_of(GuestPtr::of(&mut block));
    let done = ptr::gate_call(&RawCall::new(Sysno::MinwineGpuShare, &[u64::from(operation), at]));
    // A pointer the program gave, as in the rest of D3DKMT (run C50).
    (block, if done.0 == ACCESS_VIOLATION { INVALID_PARAMETER } else { done.0 })
}

fn ask(operation: u32, args: &[u64]) -> Result<[u64; SLOTS], u32> {
    match call(operation, args) {
        (block, SUCCESS) => Ok(block),
        (_, e) => Err(e),
    }
}

/// An object as [`call`] names it.
type Source = (u64, u64);

/// A `HANDLE` in D3DKMT's structures.
type HandleBits = nt_types::SPtr; // raw-address: a number of pointer width

fn nt_handle(h: HandleBits) -> Source {
    (by::HANDLE, wide_s(h)) // raw-address: a handle
}

fn global(h: u32) -> Source {
    (by::GLOBAL, h.into())
}

/// New D3DKMT handles the program does not have yet, closed with this: an
/// object's, and for a resource its keyed mutex's and its synchronization
/// object's, 0 for none.
struct Opened {
    handles: [u32; 3],
}

impl Opened {
    fn new((how, value): Source, kind: u64) -> Result<Opened, u32> {
        let r = ask(op::OPEN, &[how, value, kind])?;
        Ok(Opened { handles: [local(r[0]), local(r[1]), local(r[2])] })
    }

    /// The program has them once `v` is at `to`.
    fn give<T: ptr::Pod>(mut self, to: GuestPtr<T>, v: T) -> Result<(), u32> {
        write(to, v)?;
        self.handles = [0; 3];
        Ok(())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        for h in self.handles.iter().filter_map(|&h| inner(h).ok()) {
            k::NtClose(Handle::from_wide(h));
        }
    }
}

fn close(h: u32, kind: u64) -> Result<(), u32> {
    let h = inner(h)?;
    // A handle of something else, or of nothing, is no D3DKMT one.
    ask(op::CLOSE, &[h, kind]).map(drop).map_err(|_| INVALID_PARAMETER)
}

/// The resource behind `h` has the description at `data` from now on.
pub(super) fn describe(h: u32, data: GuestPtr<u8>, size: u32) -> Result<(), u32> {
    ask(op::SET_INFO, &[inner(h)?, place_of(data), size.into()]).map(drop)
}

/// The description of a resource into `size` bytes at `data`; its length. With
/// no room asked for, the length alone. Too little room is the error, with the length.
fn description((how, value): Source, data: GuestPtr<u8>, size: u32) -> Result<u32, (u32, u32)> {
    let to = if size == 0 { 0 } else { place_of(data) };
    match call(op::INFO, &[how, value, to, size.into()]) {
        (r, SUCCESS) => Ok(r[0] as u32),
        (r, e) => Err((e, r[0] as u32)),
    }
}

/// Opens the resource for a program that left room for one allocation, and its
/// description in `size` bytes at `data` unless `size` is 0.
fn resource(
    source: Source,
    allocations: u32,
    info: GuestPtr<u8>,
    data: GuestPtr<u8>,
    size: u32,
) -> Result<Opened, u32> {
    if allocations != 1 || info.is_null() {
        return Err(INVALID_PARAMETER);
    }
    if size != 0 {
        description(source, data, size).map_err(|(e, _)| e)?;
    }
    Opened::new(source, kind::RESOURCE)
}

/// `NTSTATUS D3DKMTOpenResource2(D3DKMT_OPENRESOURCE *)`: the resource with
/// the global handle `hGlobalShare`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTOpenResource2(desc: GuestPtr<D3dkmtOpenResource>) -> u32 {
    let open = || {
        let d = read(desc)?;
        device(d.h_device)?;
        let source = global(d.h_global_share);
        let (data, size) = (place(d.private_runtime_data), d.private_runtime_data_size);
        let opened = resource(source, d.num_allocations, place(d.open_allocation_info), data, size)?;
        let out = D3dkmtOpenResource {
            resource_private_driver_data_size: 0,
            total_private_driver_data_buffer_size: 0,
            h_resource: opened.handles[0],
            ..d
        };
        opened.give(desc, out)
    };
    status(open())
}

/// `NTSTATUS D3DKMTOpenResourceFromNtHandle(D3DKMT_OPENRESOURCEFROMNTHANDLE *)`:
/// the resource of an NT handle, and the keyed mutex and synchronization object
/// it was shared with.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTOpenResourceFromNtHandle(desc: GuestPtr<D3dkmtOpenResourceFromNtHandle>) -> u32 {
    let open = || {
        let d = read(desc)?;
        device(d.h_device)?;
        let source = nt_handle(d.h_nt_handle);
        let (data, size) = (place(d.private_runtime_data), d.private_runtime_data_size);
        let opened = resource(source, d.num_allocations, place(d.open_allocation_info2), data, size)?;
        let [h_resource, h_keyed_mutex, h_sync_object] = opened.handles;
        let out = D3dkmtOpenResourceFromNtHandle {
            resource_private_driver_data_size: 0,
            total_private_driver_data_buffer_size: 0,
            keyed_mutex_private_runtime_data_size: 0,
            h_resource,
            h_keyed_mutex,
            h_sync_object,
            ..d
        };
        opened.give(desc, out)
    };
    status(open())
}

/// What the two queries answer alike: `put` gets the description's length, also
/// when there is too little room for it.
fn query(source: Source, data: GuestPtr<u8>, size: u32, put: impl FnOnce(u32) -> Result<(), u32>) -> Result<(), u32> {
    match description(source, data, size) {
        Ok(len) => put(len),
        Err((BUFFER_TOO_SMALL, len)) => put(len).and(Err(BUFFER_TOO_SMALL)),
        Err((e, _)) => Err(e),
    }
}

/// `NTSTATUS D3DKMTQueryResourceInfo(D3DKMT_QUERYRESOURCEINFO *)`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTQueryResourceInfo(desc: GuestPtr<D3dkmtQueryResourceInfo>) -> u32 {
    let ask = || {
        let d = read(desc)?;
        device(d.h_device)?;
        query(global(d.h_global_share), place(d.private_runtime_data), d.private_runtime_data_size, |len| {
            let out = D3dkmtQueryResourceInfo {
                private_runtime_data_size: len,
                total_private_driver_data_size: 0,
                resource_private_driver_data_size: 0,
                num_allocations: 1,
                ..d
            };
            write(desc, out)
        })
    };
    status(ask())
}

/// `NTSTATUS D3DKMTQueryResourceInfoFromNtHandle(D3DKMT_QUERYRESOURCEINFOFROMNTHANDLE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTQueryResourceInfoFromNtHandle(desc: GuestPtr<D3dkmtQueryResourceInfoFromNtHandle>) -> u32 {
    let ask = || {
        let d = read(desc)?;
        device(d.h_device)?;
        let source = nt_handle(d.h_nt_handle);
        query(source, place(d.private_runtime_data), d.private_runtime_data_size, |len| {
            let out = D3dkmtQueryResourceInfoFromNtHandle {
                private_runtime_data_size: len,
                total_private_driver_data_size: 0,
                resource_private_driver_data_size: 0,
                num_allocations: 1,
                ..d
            };
            write(desc, out)
        })
    };
    status(ask())
}

/// `NTSTATUS D3DKMTDestroyAllocation(const D3DKMT_DESTROYALLOCATION *)`: a
/// resource; an allocation has no handle here.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTDestroyAllocation(desc: GuestPtr<D3dkmtDestroyAllocation>) -> u32 {
    let destroy = || {
        let d = read(desc)?;
        device(d.h_device)?;
        close(d.h_resource, kind::RESOURCE)
    };
    status(destroy())
}

/// The object of `kind` with the global handle in the structure at `desc`, whose
/// handle goes beside it.
fn open_global(desc: GuestPtr<D3dkmtOpenByGlobal>, kind: u64) -> Result<(), u32> {
    let d = read(desc)?;
    let opened = Opened::new(global(d.h_shared_handle), kind)?;
    let out = D3dkmtOpenByGlobal { h_object: opened.handles[0], ..d };
    opened.give(desc, out)
}

/// `NTSTATUS D3DKMTOpenSynchronizationObject(D3DKMT_OPENSYNCHRONIZATIONOBJECT *)`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTOpenSynchronizationObject(desc: GuestPtr<D3dkmtOpenByGlobal>) -> u32 {
    status(open_global(desc, kind::SYNC))
}

/// `NTSTATUS D3DKMTOpenSyncObjectFromNtHandle(D3DKMT_OPENSYNCOBJECTFROMNTHANDLE *)`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTOpenSyncObjectFromNtHandle(desc: GuestPtr<D3dkmtOpenSyncObjectFromNtHandle>) -> u32 {
    let open = || {
        let d = read(desc)?;
        let opened = Opened::new(nt_handle(d.h_nt_handle), kind::SYNC)?;
        let out = D3dkmtOpenSyncObjectFromNtHandle { h_sync_object: opened.handles[0], ..d };
        opened.give(desc, out)
    };
    status(open())
}

/// `NTSTATUS D3DKMTDestroySynchronizationObject(const D3DKMT_DESTROYSYNCHRONIZATIONOBJECT *)`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTDestroySynchronizationObject(desc: GuestPtr<u32>) -> u32 {
    status(read(desc).and_then(|h| close(h, kind::SYNC)))
}

/// `NTSTATUS D3DKMTCreateKeyedMutex2(D3DKMT_CREATEKEYEDMUTEX2 *)`. One with
/// `NtSecuritySharing` has no global handle (Learn). Its private data is
/// given back to nobody: nothing that opens one here asks for it.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTCreateKeyedMutex2(desc: GuestPtr<D3dkmtCreateKeyedMutex2>) -> u32 {
    let create = || {
        let d = read(desc)?;
        let r = ask(op::CREATE_KEYED_MUTEX, &[d.initial_value])?;
        let made = Opened { handles: [local(r[0]), 0, 0] };
        let h_shared_handle = if d.flags & 1 != 0 { 0 } else { r[1] as u32 };
        let out = D3dkmtCreateKeyedMutex2 { h_shared_handle, h_keyed_mutex: made.handles[0], ..d };
        made.give(desc, out)
    };
    status(create())
}

/// `NTSTATUS D3DKMTOpenKeyedMutex(D3DKMT_OPENKEYEDMUTEX *)`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTOpenKeyedMutex(desc: GuestPtr<D3dkmtOpenByGlobal>) -> u32 {
    status(open_global(desc, kind::KEYED_MUTEX))
}

/// `NTSTATUS D3DKMTDestroyKeyedMutex(const D3DKMT_DESTROYKEYEDMUTEX *)`.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTDestroyKeyedMutex(desc: GuestPtr<u32>) -> u32 {
    status(read(desc).and_then(|h| close(h, kind::KEYED_MUTEX)))
}

/// An auto-reset event, closed with this.
struct Event(Handle);

impl Event {
    fn new() -> Result<Event, u32> {
        const EVENT_ALL_ACCESS: u32 = 0x001F_0003;
        const SYNCHRONIZATION_EVENT: u32 = 1;
        let mut h = Handle::NULL;
        let to = GuestPtr::of(&mut h);
        match k::NtCreateEvent(to, EVENT_ALL_ACCESS, GuestPtr::null(), SYNCHRONIZATION_EVENT, 0) {
            SUCCESS => Ok(Event(h)),
            e => Err(e),
        }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        k::NtClose(self.0);
    }
}

fn system_time() -> i64 {
    let mut now = 0;
    k::NtQuerySystemTime(GuestPtr::of(&mut now));
    now
}

/// The value the GPU's work reaches before the mutex with `key` is the caller's,
/// by the system time `until`, `None` for never.
fn acquire(mutex: u64, key: u64, until: Option<i64>) -> Result<u64, u32> {
    // Often it is free: no event then.
    match call(op::ACQUIRE, &[mutex, key, 0]) {
        (r, SUCCESS) => return Ok(r[0]),
        (_, PENDING) => {}
        (_, e) => return Err(e),
    }
    if until.is_some_and(|t| t <= system_time()) {
        return Err(TIMEOUT);
    }
    let released = Event::new()?;
    let event = released.0.wide(); // raw-address: a handle
    loop {
        // The host notes the event when the mutex is not free, in the same call: no release
        // is missed.
        match call(op::ACQUIRE, &[mutex, key, event]) {
            (r, SUCCESS) => return Ok(r[0]),
            (_, PENDING) => {}
            (_, e) => return Err(e),
        }
        let mut t = until.unwrap_or_default();
        let timeout = if until.is_some() { GuestPtr::of(&mut t) } else { GuestPtr::null() };
        match k::NtWaitForSingleObject(released.0, 0, timeout) {
            SUCCESS => {}
            e => return Err(e),
        }
    }
}

/// `NTSTATUS D3DKMTAcquireKeyedMutex(D3DKMT_ACQUIREKEYEDMUTEX *)`: waits until
/// the mutex was released with `Key`, at most until `*pTimeout` (an interval when
/// negative, as in `NtWaitForSingleObject`; NULL waits for good). `FenceValue` is the last
/// release's.
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTAcquireKeyedMutex(desc: GuestPtr<D3dkmtAcquireKeyedMutex>) -> u32 {
    let take = || {
        let d = read(desc)?;
        let mutex = inner(d.h_keyed_mutex)?;
        let until = match place::<i64>(d.timeout) {
            p if p.is_null() => None,
            p => match read(p)? {
                t if t < 0 => Some(system_time().saturating_sub(t)),
                t => Some(t),
            },
        };
        let fence_value = acquire(mutex, d.key, until)?;
        write(desc, D3dkmtAcquireKeyedMutex { fence_value, ..d })
    };
    status(take())
}

/// `NTSTATUS D3DKMTReleaseKeyedMutex(D3DKMT_RELEASEKEYEDMUTEX *)`: a mutex that
/// nobody has acquired is `STATUS_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTReleaseKeyedMutex(desc: GuestPtr<D3dkmtReleaseKeyedMutex>) -> u32 {
    let release = || {
        let d = read(desc)?;
        ask(op::RELEASE, &[inner(d.h_keyed_mutex)?, d.key, d.fence_value]).map(drop)
    };
    status(release())
}

/// `NTSTATUS D3DKMTShareObjects(UINT cObjects, const D3DKMT_HANDLE
/// *hObjects, POBJECT_ATTRIBUTES pObjectAttributes, DWORD dwDesiredAccess,
/// HANDLE *phSharedNtHandle)`: an NT handle to one object, or to a resource, its
/// keyed mutex and its synchronization object in that order. The attributes'
/// name, root and flags count; their security descriptor does not (D938).
#[unsafe(no_mangle)]
pub extern "system" fn D3DKMTShareObjects(
    count: u32,
    objects: GuestPtr<u32>,
    attributes: GuestPtr<ObjectAttributes>,
    access: u32,
    out: GuestPtr<Handle>,
) -> u32 {
    let share = || {
        let mut handles = [0u64; 3];
        let handles = handles.get_mut(..count as usize).filter(|h| !h.is_empty()).ok_or(INVALID_PARAMETER)?;
        for (i, h) in handles.iter_mut().enumerate() {
            *h = inner(read(objects.add(i))?)?;
        }
        let mut of = [0u64; 4];
        if !attributes.is_null() {
            let a = read_over(attributes, ObjectAttributes::new(0, 0))?;
            if a.length as usize != size_of::<ObjectAttributes>() {
                return Err(INVALID_PARAMETER);
            }
            let name = match place::<UnicodeString>(a.object_name) {
                p if p.is_null() => UnicodeString::default(),
                p => read(p)?,
            };
            let root = wide_s(a.root_directory); // raw-address: a handle
            let text = name.buffer.addr(); // raw-address: the block is 64-bit numbers
            of = [root, text, name.length.into(), a.attributes.into()];
        }
        let [root, name, bytes, flags] = of;
        let at = place_of(ptr::start_of_mut(handles));
        let r = ask(op::SHARE, &[at, count.into(), root, name, bytes, flags, access.into()])?;
        let h = Handle::from_wide(r[0]);
        write(out, h).inspect_err(|_| {
            k::NtClose(h);
        })
    };
    status(share())
}
