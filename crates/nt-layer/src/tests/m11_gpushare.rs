//! Shared GPU objects (D938): a host descriptor behind an NT handle, its
//! lifetime through `NtClose` and `NtDuplicateObject`, the namespace, and
//! the bad handles and wrong object types the Vulkan side meets.

use std::io::Read;
use std::os::fd::OwnedFd;

use crate::gpushare::{GpuKind, access};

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
