//! M11 (D989, D990): `NtGetNextThread` and `NtSetInformationProcess`'s
//! `ProcessInstrumentationCallback` through the decoder over mock guest
//! memory, as native run 50495258775 of `m11_pspc_ntcalls_probe` shows them
//! on Windows 26100.

use nt_types::abi::{Plain, ThreadBasicInformation};
use nt_types::memory::{PROCESS_COOKIE, PROCESS_INSTRUMENTATION_CALLBACK};
use nt_types::sync::thread as th;

use super::*;

const QBUF: u64 = BUF + 0x800; // query and set buffers
const INFO: u64 = BUF + 0x900; // NtSetInformationProcess's buffer

impl T {
    /// `NtGetNextThread(process, thread, access, attributes, flags, out)`:
    /// the status and the handle written.
    fn next_thread(
        &mut self,
        process: u64,
        thread: u64,
        access: u32,
        attributes: u32,
        flags: u32,
        out: u64,
    ) -> (NtStatus, Handle) {
        if out == OUT {
            self.m.write_u64(OUT, 0).unwrap();
        }
        let a = [process, thread, access as u64, attributes as u64, flags as u64, out];
        let s = self.call(RawCall::new(Sysno::NtGetNextThread, &a));
        (s, Handle(if out == OUT { self.m.read_u64(OUT).unwrap() } else { 0 }))
    }

    /// The thread id behind thread handle `h`.
    fn tid_of(&mut self, h: Handle) -> u64 {
        let s = self.call(RawCall::new(
            Sysno::NtQueryInformationThread,
            &[h.0, th::BASIC_INFORMATION as u64, QBUF, ThreadBasicInformation::SIZE as u64, 0],
        ));
        assert_eq!(s, NtStatus::SUCCESS);
        self.m.read_pod(GuestPtr::<ThreadBasicInformation>::new(QBUF)).unwrap().client_id.unique_thread
    }

    fn second_thread(&mut self) -> u32 {
        let r = self.b.register_thread(th::ALL_ACCESS, 0, 0, 0x1234).unwrap();
        assert_eq!(self.close(r.handle), NtStatus::SUCCESS);
        r.tid
    }

    fn set_process(&mut self, process: u64, class: u32, buffer: u64, length: u32) -> NtStatus {
        self.call(RawCall::new(Sysno::NtSetInformationProcess, &[process, class as u64, buffer, length as u64]))
    }
}

#[test]
fn next_thread_walks_the_live_threads_in_creation_order() {
    let mut t = T::new("gnt-walk");
    let second = t.second_thread();
    let mut seen = Vec::new();
    let mut cur = Handle::NULL;
    loop {
        let (s, h) = t.next_thread(u64::MAX, cur.0, 0x802, 0, 0, OUT);
        if s == NtStatus::NO_MORE_ENTRIES {
            assert_eq!(h, Handle::NULL, "nothing written at the end");
            break;
        }
        assert_eq!(s, NtStatus::SUCCESS);
        seen.push(t.tid_of(h));
        if cur != Handle::NULL {
            assert_eq!(t.close(cur), NtStatus::SUCCESS);
        }
        cur = h;
    }
    // The first is the main thread, then the second (gnt.forward.*).
    assert_eq!(seen, [u64::from(CTX.tid), u64::from(second)]);
    // -2 as the start: the caller's next (gnt.pseudo_thread_as_start).
    let (s, h) = t.next_thread(u64::MAX, Handle::CURRENT_THREAD.0, 0x802, 0, 0, OUT);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.tid_of(h), u64::from(second));
    // OBJ_INHERIT (gnt.inherit_attr).
    assert_eq!(t.next_thread(u64::MAX, 0, 0x802, 2, 0, OUT).0, NtStatus::SUCCESS);
}

#[test]
fn next_thread_refuses_as_windows_does() {
    let mut t = T::new("gnt-bad");
    t.second_thread();
    // Flags: 1 too (gnt.reverse.end), and 2 (gnt.flags2).
    assert_eq!(t.next_thread(u64::MAX, 0, 0x802, 0, 1, OUT), (NtStatus::INVALID_PARAMETER, Handle::NULL));
    assert_eq!(t.next_thread(u64::MAX, 0, 0x802, 0, 2, OUT).0, NtStatus::INVALID_PARAMETER);
    // A thread handle as the process (gnt.thread_as_process).
    assert_eq!(t.next_thread(u64::MAX - 1, 0, 0x802, 0, 0, OUT).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // NULL output (gnt.null_out).
    assert_eq!(t.next_thread(u64::MAX, 0, 0x802, 0, 0, 0).0, NtStatus::ACCESS_VIOLATION);
    // Access 0 (gnt.access0): no handle, NO_MORE_ENTRIES.
    assert_eq!(t.next_thread(u64::MAX, 0, 0, 0, 0, OUT), (NtStatus::NO_MORE_ENTRIES, Handle::NULL));
    // Attributes past the valid ones; a stale, a file and a NULL handle.
    assert_eq!(t.next_thread(u64::MAX, 0, 0x802, 0x1_0000, 0, OUT).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.next_thread(u64::MAX, 0x1230, 0x802, 0, 0, OUT).0, NtStatus::INVALID_HANDLE);
    assert_eq!(t.next_thread(STD_OUTPUT.0, 0, 0x802, 0, 0, OUT).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.next_thread(0, 0, 0x802, 0, 0, OUT).0, NtStatus::INVALID_HANDLE);
    // The current process as the start thread.
    assert_eq!(t.next_thread(u64::MAX, u64::MAX, 0x802, 0, 0, OUT).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // The last thread's next.
    let (_, first) = t.next_thread(u64::MAX, 0, 0x802, 0, 0, OUT);
    let (_, last) = t.next_thread(u64::MAX, first.0, 0x802, 0, 0, OUT);
    assert_eq!(t.next_thread(u64::MAX, last.0, 0x802, 0, 0, OUT), (NtStatus::NO_MORE_ENTRIES, Handle::NULL));
    // Wrong argument count.
    let mut c = RawCall::new(Sysno::NtGetNextThread, &[u64::MAX, 0, 0x802, 0, 0, OUT]);
    c.argc = 5;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
}

#[test]
fn the_instrumentation_callback_is_set_only() {
    let mut t = T::new("icb");
    let cb = 0x7FF6_1234_5000u64;
    // The address alone and the 16-byte form (icb.set8, icb.set16).
    t.m.write_u64(INFO, cb).unwrap();
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 8), NtStatus::SUCCESS);
    // {Version 0, Reserved 0, Callback}.
    let v16: Vec<u8> = [0u64, cb].iter().flat_map(|v| v.to_le_bytes()).collect();
    t.m.write(INFO, &v16).unwrap();
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 16), NtStatus::SUCCESS);
    // Cleared with NULL (icb.clear8).
    t.m.write_u64(INFO, 0).unwrap();
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 8), NtStatus::SUCCESS);
    // A ULONG: misaligned before its length (icb.set_len4 0x80000002).
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, INFO + 4, 4), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 4), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 12), NtStatus::INFO_LENGTH_MISMATCH);
    // A thread handle (icb.thread_handle), a NULL buffer (icb.null_buffer).
    assert_eq!(t.set_process(u64::MAX - 1, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 8), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, 0, 8), NtStatus::ACCESS_VIOLATION);
    // A buffer past the mapping, a stale handle, a file handle.
    assert_eq!(
        t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, BUF + 0x1_0000 - 8, 16),
        NtStatus::ACCESS_VIOLATION
    );
    assert_eq!(t.set_process(0x1230, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 8), NtStatus::INVALID_HANDLE);
    assert_eq!(t.set_process(STD_OUTPUT.0, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 8), NtStatus::OBJECT_TYPE_MISMATCH);
    // The 16-byte form's version must be 0 (inferred).
    t.m.write_u64(INFO, 1).unwrap();
    assert_eq!(t.set_process(u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK, INFO, 16), NtStatus::INVALID_PARAMETER);
    // A query is an invalid class (icb.query8, icb.query16).
    for len in [8u64, 16] {
        let q = RawCall::new(
            Sysno::NtQueryInformationProcess,
            &[u64::MAX, PROCESS_INSTRUMENTATION_CALLBACK as u64, QBUF, len, 0],
        );
        assert_eq!(t.call(q), NtStatus::INVALID_INFO_CLASS);
    }
    // Other classes: not implemented, or invalid past the last.
    assert_eq!(t.set_process(u64::MAX, PROCESS_COOKIE, INFO, 4), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.set_process(u64::MAX, 0x1000, INFO, 4), NtStatus::INVALID_INFO_CLASS);
}
