//! Shared GPU objects (D938): a host descriptor behind an NT handle, its
//! lifetime through `NtClose` and `NtDuplicateObject`, the namespace, and
//! the bad handles and wrong object types the Vulkan side meets.

use std::io::Read;
use std::os::fd::OwnedFd;

use nt_types::gpushare::{SLOTS, by, kind, op};

use crate::gpushare::{GpuKind, SharedGpuObject, access};

use super::*;

/// A pipe: the reader, and the writer as the descriptor an object owns.
fn pipe() -> (std::io::PipeReader, OwnedFd) {
    let (r, w) = std::io::pipe().unwrap();
    (r, OwnedFd::from(w))
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

const NAMED: &str = r"\Sessions\1\BaseNamedObjects\minwine-gpu";

#[test]
fn the_object_owns_its_descriptor_until_the_last_handle_closes() {
    let mut t = T::new("m11-gpu-lifetime");
    let (mut r, w) = pipe();
    let (h, obj) = t.b.create_gpu_shared(w, GpuKind::Resource, None, 0x1000_0000, false).unwrap();
    // GENERIC_ALL maps to every right of the type.
    assert_eq!(t.b.handles().get(h).unwrap().access.0, access::ALL_ACCESS);
    // A copy for a driver's import writes into the same payload.
    let mut copy = std::fs::File::from(obj.dup_fd().unwrap());
    std::io::Write::write_all(&mut copy, b"gpu").unwrap();
    drop(copy);
    let mut got = [0u8; 3];
    r.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"gpu");
    // A duplicate keeps the object.
    let dup = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0, 0, 2]);
    assert_eq!(t.call(dup), NtStatus::SUCCESS);
    let h2 = Handle(t.m.read_u64(OUT).unwrap());
    assert_ne!(h2, h);
    assert!(Arc::ptr_eq(&t.b.gpu_shared(h2, GpuKind::Resource).unwrap(), &obj));
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(Arc::strong_count(&obj), 2, "the duplicate and the test hold it");
    assert_eq!(t.b.gpu_shared(h, GpuKind::Resource).unwrap_err(), NtStatus::INVALID_HANDLE, "closed");
    assert_eq!(t.close(h2), NtStatus::SUCCESS);
    drop(obj);
    // The last reference closed the writer: the reader sees the end.
    assert_eq!(r.read(&mut got).unwrap(), 0);
}

#[test]
fn bad_handles_and_wrong_types_are_refused() {
    let mut t = T::new("m11-gpu-bad");
    let (_r, w) = pipe();
    let (h, _) = t.b.create_gpu_shared(w, GpuKind::Semaphore, None, access::ALL_ACCESS, true).unwrap();
    assert!(t.b.handles().get(h).unwrap().inherit);
    assert!(t.b.gpu_shared(h, GpuKind::Semaphore).is_ok());
    // Another kind of payload behind a shared GPU handle.
    assert_eq!(t.b.gpu_shared(h, GpuKind::Fence).unwrap_err(), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.b.gpu_shared(h, GpuKind::Resource).unwrap_err(), NtStatus::OBJECT_TYPE_MISMATCH);
    // Never a handle, NULL, a stale one, a pseudo-handle.
    assert_eq!(t.b.gpu_shared(Handle(0x7FFC), GpuKind::Semaphore).unwrap_err(), NtStatus::INVALID_HANDLE);
    assert_eq!(t.b.gpu_shared(Handle::NULL, GpuKind::Semaphore).unwrap_err(), NtStatus::INVALID_HANDLE);
    assert_eq!(
        t.b.gpu_shared(Handle::CURRENT_PROCESS, GpuKind::Semaphore).unwrap_err(),
        NtStatus::OBJECT_TYPE_MISMATCH
    );
    assert_eq!(t.b.gpu_shared(Handle::CURRENT_THREAD, GpuKind::Semaphore).unwrap_err(), NtStatus::OBJECT_TYPE_MISMATCH);
    // Another object type.
    assert_eq!(t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, 0, 0])), NtStatus::SUCCESS);
    let event = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.b.gpu_shared(event, GpuKind::Semaphore).unwrap_err(), NtStatus::OBJECT_TYPE_MISMATCH);
    // Waiting on it is not possible (inferred: not a dispatcher object).
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, 0])), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.b.gpu_shared(h, GpuKind::Semaphore).unwrap_err(), NtStatus::INVALID_HANDLE, "stale");
    assert_eq!(GpuKind::Resource.type_name(), "DxgkSharedResource");
    assert_eq!(GpuKind::Fence.type_name(), "DxgkSharedSyncObject");
}

#[test]
fn a_named_object_is_found_by_its_name_while_a_handle_holds_it() {
    let mut t = T::new("m11-gpu-named");
    let (_r, w) = pipe();
    let name = units(NAMED);
    let (h, obj) = t.b.create_gpu_shared(w, GpuKind::Resource, Some(&name), access::ALL_ACCESS, false).unwrap();
    assert_eq!(obj.name(), Some(NAMED));
    let found = t.b.gpu_shared_by_name(&name, GpuKind::Resource).unwrap();
    assert!(Arc::ptr_eq(&found, &obj));
    drop(found);
    // Open by name: another handle to the same object.
    let h2 = t.b.open_gpu_shared(&obj, 0x8000_0000, false).unwrap();
    assert_eq!(t.b.handles().get(h2).unwrap().access.0, access::MAPPING.read);
    assert_eq!(t.close(h2), NtStatus::SUCCESS);
    // Names are case-sensitive; another kind is a mismatch.
    let upper =
        units(&NAMED.to_uppercase().replace("SESSIONS", "Sessions").replace("BASENAMEDOBJECTS", "BaseNamedObjects"));
    assert_eq!(t.b.gpu_shared_by_name(&upper, GpuKind::Resource).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(t.b.gpu_shared_by_name(&name, GpuKind::Fence).unwrap_err(), NtStatus::OBJECT_TYPE_MISMATCH);
    // The name is taken, for a shared object and for an event alike.
    let (_r2, w2) = pipe();
    let again = t.b.create_gpu_shared(w2, GpuKind::Resource, Some(&name), access::ALL_ACCESS, false);
    assert_eq!(again.unwrap_err(), NtStatus::OBJECT_NAME_COLLISION);
    // Bad names.
    let (_r3, w3) = pipe();
    let bad = t.b.create_gpu_shared(w3, GpuKind::Resource, Some(&units("relative")), access::ALL_ACCESS, false);
    assert_eq!(bad.unwrap_err(), NtStatus::OBJECT_PATH_SYNTAX_BAD);
    assert_eq!(
        t.b.gpu_shared_by_name(&units(r"\Sessions\1\BaseNamedObjects\absent"), GpuKind::Resource).unwrap_err(),
        NtStatus::OBJECT_NAME_NOT_FOUND
    );
    // An event's name is not a shared GPU object's.
    let event_name = r"\Sessions\1\BaseNamedObjects\minwine-event";
    t.set_name(0, event_name);
    assert_eq!(t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, OA, 0, 0])), NtStatus::SUCCESS);
    assert_eq!(
        t.b.gpu_shared_by_name(&units(event_name), GpuKind::Resource).unwrap_err(),
        NtStatus::OBJECT_TYPE_MISMATCH
    );
    // The name goes with the object.
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    drop(obj);
    assert_eq!(t.b.gpu_shared_by_name(&name, GpuKind::Resource).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
}

// `MinwineGpuShare` (D1661): D3DKMT's calls on the same objects.

/// Bytes for the call to read or write, past its block at `BUF`.
const DATA: u64 = BUF + 0x100;
const EVENT: u64 = 0x1F_0003;

impl T {
    /// The call's status, and its block afterwards.
    fn gpu(&mut self, op: u32, args: &[u64]) -> (NtStatus, [u64; SLOTS]) {
        let block = GuestPtr::<u64>::new(BUF);
        for i in 0..SLOTS {
            self.m.write_pod(block.add(i), &args.get(i).copied().unwrap_or_default()).unwrap();
        }
        let s = self.call(RawCall::new(Sysno::MinwineGpuShare, &[op.into(), BUF]));
        (s, std::array::from_fn(|i| self.m.read_pod(block.add(i)).unwrap()))
    }

    /// What must work: the block after it.
    fn gpu_ok(&mut self, op: u32, args: &[u64]) -> [u64; SLOTS] {
        let (s, block) = self.gpu(op, args);
        assert_eq!(s, NtStatus::SUCCESS, "operation {op} of {args:x?}");
        block
    }

    fn gpu_err(&mut self, op: u32, args: &[u64]) -> NtStatus {
        self.gpu(op, args).0
    }

    /// A shared object of `kind` and the handle to it.
    fn payload(&mut self, kind: GpuKind) -> (u64, Arc<SharedGpuObject>) {
        let (h, o) = self.b.create_gpu_shared(pipe().1, kind, None, access::ALL_ACCESS, false).unwrap();
        (h.0, o)
    }

    fn gpu_event(&mut self) -> u64 {
        assert_eq!(self.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, EVENT, 0, 1, 0])), NtStatus::SUCCESS);
        self.m.read_u64(OUT).unwrap()
    }

    fn gpu_is_set(&mut self, event: u64) -> bool {
        self.m.write_u64(DATA, 0).unwrap();
        self.call(RawCall::new(Sysno::NtWaitForSingleObject, &[event, 0, DATA])) == NtStatus::SUCCESS
    }

    /// `[objects, count, root, name, name bytes, attributes, access]`.
    fn sharing(&mut self, objects: &[u64], name: &str) -> [u64; 7] {
        for (i, h) in objects.iter().enumerate() {
            self.m.write_pod(GuestPtr::new(DATA).add(i), h).unwrap();
        }
        let text: Vec<u8> = units(name).iter().flat_map(|u| u.to_le_bytes()).collect();
        self.m.write(NAME, &text).unwrap();
        [DATA, objects.len() as u64, 0, NAME, text.len() as u64, 0, 0x1000_0000]
    }
}

#[test]
fn a_description_is_the_payloads() {
    let mut t = T::new("m11-gpu-info");
    let (h, obj) = t.payload(GpuKind::Resource);
    let global: u64 = t.b.gpu_global(&obj).unwrap().into();
    // None yet.
    assert_eq!(t.gpu_ok(op::INFO, &[by::HANDLE, h, 0, 0])[0], 0);
    t.m.write(DATA, b"a texture").unwrap();
    t.gpu_ok(op::SET_INFO, &[h, DATA, 9]);
    // By handle, by number, and through another handle to the same memory.
    let opened = t.gpu_ok(op::OPEN, &[by::GLOBAL, global, kind::RESOURCE]);
    assert_eq!(opened[1..3], [0, 0], "shared alone");
    let to = DATA + 0x100;
    for (how, value) in [(by::HANDLE, h), (by::GLOBAL, global), (by::HANDLE, opened[0])] {
        assert_eq!(t.gpu_ok(op::INFO, &[how, value, 0, 0])[0], 9);
        t.m.write(to, &[0xEE; 16]).unwrap();
        let (s, block) = t.gpu(op::INFO, &[how, value, to, 8]);
        assert_eq!((s, block[0]), (NtStatus::BUFFER_TOO_SMALL, 9));
        let mut got = [0; 10];
        t.m.read(to, &mut got).unwrap();
        assert_eq!(got, [0xEE; 10], "nothing written");
        assert_eq!(t.gpu_ok(op::INFO, &[how, value, to, 16])[0], 9);
        t.m.read(to, &mut got).unwrap();
        assert_eq!(&got, b"a texture\xEE");
    }
    // The object outlives the handle it was made with.
    drop(obj);
    assert_eq!(t.close(Handle(h)), NtStatus::SUCCESS);
    assert_eq!(t.gpu_ok(op::INFO, &[by::GLOBAL, global, 0, 0])[0], 9);
    t.gpu_ok(op::CLOSE, &[opened[0], kind::RESOURCE]);
    assert_eq!(t.gpu_err(op::INFO, &[by::GLOBAL, global, 0, 0]), NtStatus::INVALID_PARAMETER);
}

#[test]
fn the_global_number_is_the_objects_and_never_anothers() {
    let mut t = T::new("m11-gpu-global");
    let (h, a) = t.payload(GpuKind::Resource);
    let (_, b) = t.payload(GpuKind::Semaphore);
    let (of_a, of_b) = (t.b.gpu_global(&a).unwrap(), t.b.gpu_global(&b).unwrap());
    assert_eq!((of_a, of_b), (0x4000_0004, 0x4000_0008));
    assert_eq!(t.b.gpu_global(&a).unwrap(), of_a, "the same each time");
    assert!(Arc::ptr_eq(&t.b.gpu_shared_of_global(of_a, GpuKind::Resource).unwrap(), &a));
    assert!(t.b.gpu_shared_of_global(of_a, GpuKind::Fence).is_none());
    drop(a);
    assert_eq!(t.close(Handle(h)), NtStatus::SUCCESS);
    assert!(t.b.gpu_shared_of_global(of_a, GpuKind::Resource).is_none());
    let (_, c) = t.payload(GpuKind::Resource);
    assert_eq!(t.b.gpu_global(&c).unwrap(), 0x4000_000C);
}

#[test]
fn a_resource_is_shared_with_its_mutex_and_its_sync_object() {
    let mut t = T::new("m11-gpu-bundle");
    let (r, resource) = t.payload(GpuKind::Resource);
    let (s, sync) = t.payload(GpuKind::Semaphore);
    let m = t.gpu_ok(op::CREATE_KEYED_MUTEX, &[3])[0];
    let args = t.sharing(&[r, m, s], NAMED);
    let shared = t.gpu_ok(op::SHARE, &args)[0];
    // The name is the shared object's; what Vulkan goes on with is the memory's own.
    let found = t.b.gpu_shared_by_name(&units(NAMED), GpuKind::Resource).unwrap();
    assert!(!Arc::ptr_eq(&found, &resource));
    assert!(Arc::ptr_eq(&found.plain(), &resource));
    assert_eq!(t.gpu_err(op::SHARE, &args), NtStatus::OBJECT_NAME_COLLISION);
    // One description for both.
    t.m.write(DATA, b"both").unwrap();
    t.gpu_ok(op::SET_INFO, &[r, DATA, 4]);
    assert_eq!(t.gpu_ok(op::INFO, &[by::HANDLE, shared, 0, 0])[0], 4);
    // An opener gets all three.
    let [r2, m2, s2, ..] = t.gpu_ok(op::OPEN, &[by::HANDLE, shared, kind::RESOURCE]);
    assert!(Arc::ptr_eq(&t.b.gpu_shared(Handle(s2), GpuKind::Semaphore).unwrap(), &sync));
    t.gpu_ok(op::ACQUIRE, &[m2, 3, 0]);
    assert_eq!(t.gpu_err(op::ACQUIRE, &[m, 3, 0]), NtStatus::PENDING, "one mutex");
    // Alone and without a name it is another handle to the object.
    let args = t.sharing(&[r], "");
    let plain = t.gpu_ok(op::SHARE, &args)[0];
    assert!(Arc::ptr_eq(&t.b.gpu_shared(Handle(plain), GpuKind::Resource).unwrap(), &resource));
    // The name goes with the last handle.
    for h in [shared, r2] {
        t.gpu_ok(op::CLOSE, &[h, kind::RESOURCE]);
    }
    assert!(t.b.gpu_shared_by_name(&units(NAMED), GpuKind::Resource).is_err());
}

#[test]
fn a_keyed_mutex_has_one_holder_and_goes_by_its_key() {
    let mut t = T::new("m11-gpu-mutex");
    let [m, global, ..] = t.gpu_ok(op::CREATE_KEYED_MUTEX, &[7]);
    let again = t.gpu_ok(op::OPEN, &[by::GLOBAL, global, kind::KEYED_MUTEX])[0];
    let event = t.gpu_event();
    assert_eq!(t.gpu_err(op::RELEASE, &[m, 7, 0]), NtStatus::INVALID_PARAMETER, "nobody holds it");
    assert_eq!(t.gpu_err(op::ACQUIRE, &[m, 8, 0]), NtStatus::PENDING, "another key");
    assert_eq!(t.gpu_ok(op::ACQUIRE, &[m, 7, 0])[0], 0);
    assert_eq!(t.gpu_err(op::ACQUIRE, &[again, 9, event]), NtStatus::PENDING);
    assert!(!t.gpu_is_set(event));
    t.gpu_ok(op::RELEASE, &[again, 9, 42]);
    assert!(t.gpu_is_set(event), "the release woke the waiter");
    assert_eq!(t.gpu_ok(op::ACQUIRE, &[again, 9, event])[0], 42);
    t.gpu_ok(op::RELEASE, &[m, 9, 43]);
    assert!(!t.gpu_is_set(event), "one that has the mutex waits no more");
    // A waiter that gave up.
    assert_eq!(t.gpu_err(op::ACQUIRE, &[m, 1, event]), NtStatus::PENDING);
    assert_eq!(t.close(Handle(event)), NtStatus::SUCCESS);
    t.gpu_ok(op::ACQUIRE, &[m, 9, 0]);
    t.gpu_ok(op::RELEASE, &[m, 1, 0]);
    assert!(t.b.gpu_shared(Handle(m), GpuKind::KeyedMutex).unwrap().dup_fd().is_none());
}

#[test]
fn bad_arguments_of_the_gpu_call() {
    let mut t = T::new("m11-gpu-bad-args");
    let (r, _resource) = t.payload(GpuKind::Resource);
    let (s, _sync) = t.payload(GpuKind::Fence);
    let m = t.gpu_ok(op::CREATE_KEYED_MUTEX, &[0])[0];
    let event = t.gpu_event();
    let no_handle = [0, 0x7FFC];
    let other_type = [event, u64::MAX, u64::MAX - 1, m, s];
    for (handles, want) in [(&no_handle[..], NtStatus::INVALID_HANDLE), (&other_type, NtStatus::OBJECT_TYPE_MISMATCH)] {
        for &h in handles {
            assert_eq!(t.gpu_err(op::OPEN, &[by::HANDLE, h, kind::RESOURCE]), want, "open {h:x}");
            assert_eq!(t.gpu_err(op::INFO, &[by::HANDLE, h, 0, 0]), want, "info {h:x}");
            assert_eq!(t.gpu_err(op::SET_INFO, &[h, 0, 0]), want, "set {h:x}");
            assert_eq!(t.gpu_err(op::CLOSE, &[h, kind::RESOURCE]), want, "close {h:x}");
        }
    }
    for h in [event, r, s, u64::MAX] {
        assert_eq!(t.gpu_err(op::ACQUIRE, &[h, 0, 0]), NtStatus::OBJECT_TYPE_MISMATCH);
        assert_eq!(t.gpu_err(op::RELEASE, &[h, 0, 0]), NtStatus::OBJECT_TYPE_MISMATCH);
    }
    // The event to wait with.
    assert_eq!(t.gpu_err(op::ACQUIRE, &[m, 1, r]), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.gpu_err(op::ACQUIRE, &[m, 1, 0x7FFC]), NtStatus::INVALID_HANDLE);
    // Numbers given to nobody, and another kind's.
    let of_mutex = t.gpu_ok(op::CREATE_KEYED_MUTEX, &[0])[1];
    for n in [0, 4, 0x4000_0000, 0xFFFF_FFFF, of_mutex] {
        assert_eq!(t.gpu_err(op::OPEN, &[by::GLOBAL, n, kind::RESOURCE]), NtStatus::INVALID_PARAMETER);
    }
    // Memory: the description's, both ways, and the objects'.
    t.m.write(DATA, b"text").unwrap();
    t.gpu_ok(op::SET_INFO, &[r, DATA, 4]);
    assert_eq!(t.gpu_err(op::INFO, &[by::HANDLE, r, RO, 4]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.gpu_err(op::INFO, &[by::HANDLE, r, BUF + 0xFFFE, 4]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.gpu_err(op::SET_INFO, &[r, RO, 4]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.gpu_err(op::SET_INFO, &[r, DATA, u64::MAX]), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.gpu_ok(op::INFO, &[by::HANDLE, r, 0, 0])[0], 4, "the old one stays");
    // Sharing: what does not go together, no object, bad names.
    for objects in [&[r, s][..], &[m, r, s], &[r, s, m]] {
        let args = t.sharing(objects, "");
        assert_eq!(t.gpu_err(op::SHARE, &args), NtStatus::INVALID_PARAMETER);
    }
    let args = t.sharing(&[event], "");
    assert_eq!(t.gpu_err(op::SHARE, &args), NtStatus::OBJECT_TYPE_MISMATCH);
    let args = t.sharing(&[r], "relative");
    assert_eq!(t.gpu_err(op::SHARE, &args), NtStatus::OBJECT_PATH_SYNTAX_BAD);
    let mut args = t.sharing(&[r], "");
    args[0] = RO;
    assert_eq!(t.gpu_err(op::SHARE, &args), NtStatus::ACCESS_VIOLATION);
    // The block itself.
    assert_eq!(t.call(RawCall::new(Sysno::MinwineGpuShare, &[op::INFO.into(), RO])), NtStatus::ACCESS_VIOLATION);
    // A stale handle.
    assert_eq!(t.close(Handle(s)), NtStatus::SUCCESS);
    assert_eq!(t.gpu_err(op::OPEN, &[by::HANDLE, s, kind::SYNC]), NtStatus::INVALID_HANDLE);
}

#[test]
fn a_child_process_has_the_memory_and_its_description() {
    let mut p = T::new("m11-gpu-child");
    let (mut reader, w) = pipe();
    let (r, _) = p.b.create_gpu_shared(w, GpuKind::Resource, Some(&units(NAMED)), access::WRITE, true).unwrap();
    let (s, _) = p.b.create_gpu_shared(pipe().1, GpuKind::Fence, None, access::ALL_ACCESS, false).unwrap();
    p.m.write(DATA, b"rgba").unwrap();
    p.gpu_ok(op::SET_INFO, &[r.0, DATA, 4]);
    let m = p.gpu_ok(op::CREATE_KEYED_MUTEX, &[0])[0];
    // Inherited, and as a duplicate for the child; a keyed mutex is the process's.
    let export = p.b.export_inheritable(None, 40, &[s, Handle(m)]).unwrap();
    let [Some(twin), None] = export.duplicates[..] else { panic!("{:?}", export.duplicates) };
    let mut c = super::inherit::child_of(&p, &export, "m11-gpu-child-c").unwrap();
    export.commit();
    assert!(c.b.gpu_shared(Handle(twin), GpuKind::Fence).is_ok());
    let o = c.b.gpu_shared(r, GpuKind::Resource).unwrap();
    assert_eq!((c.b.handles().get(r).unwrap().access.0, o.name()), (access::WRITE, Some(NAMED)));
    assert_eq!(c.gpu_ok(op::INFO, &[by::HANDLE, r.0, DATA, 16])[0], 4);
    let mut info = [0; 4];
    c.m.read(DATA, &mut info).unwrap();
    assert_eq!(&info, b"rgba");
    // One payload: what the child writes the parent has.
    std::fs::File::from(o.dup_fd().unwrap()).write_all(b"gpu").unwrap();
    let mut got = [0; 3];
    reader.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"gpu");
    // One with a keyed mutex does not cross, by either way.
    let (sync, _) = p.payload(GpuKind::Semaphore);
    let args = p.sharing(&[r.0, m, sync], "");
    let bundle = Handle(p.gpu_ok(op::SHARE, &args)[0]);
    assert_eq!(p.b.export_inheritable(None, 41, &[bundle]).unwrap().duplicates, [None]);
    p.b.handles.get_mut(bundle).unwrap().inherit = true;
    assert_eq!(p.b.export_inheritable(None, 42, &[]).unwrap_err(), NtStatus::NOT_SUPPORTED);
}
