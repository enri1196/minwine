//! M11 slice 3a (D832): `NtQuerySystemInformation(SystemProcessInformation)`
//! and `NtQueryInformationProcess(ProcessHandleCount)` through the decoder
//! over mock guest memory: the list's entries and their threads, the
//! length protocol, and the bad-argument cases.

use nt_types::abi::{SystemProcessInformation, SystemThreadInformation};

use super::*;

const PROCESSES: u64 = 5;
const HANDLE_COUNT: u64 = 20;

fn processes(buffer: u64, length: u64, rl: u64) -> RawCall {
    RawCall::new(Sysno::NtQuerySystemInformation, &[PROCESSES, buffer, length, rl])
}

/// One walked entry: pid, parent, thread ids, handle count, image name.
type Walked = (u64, u64, Vec<u64>, u32, String);

fn walk(m: &VecMemory, at: u64) -> Vec<Walked> {
    let mut out = Vec::new();
    let mut at = at;
    loop {
        let p: SystemProcessInformation = m.read_pod(GuestPtr::new(at)).unwrap();
        let threads = (0..p.number_of_threads as u64)
            .map(|i| {
                let t: SystemThreadInformation =
                    m.read_pod(GuestPtr::new(at + (SystemProcessInformation::SIZE + i as usize * 80) as u64)).unwrap();
                assert_eq!(t.client_id.unique_process, p.unique_process_id, "the thread's ClientId names the process");
                assert_eq!(t.base_priority, t.priority, "no boost");
                t.client_id.unique_thread
            })
            .collect();
        let mut name = vec![0u8; p.image_name.length as usize];
        if !name.is_empty() {
            m.read(p.image_name.buffer.addr(), &mut name).unwrap();
            assert_eq!(p.image_name.maximum_length, p.image_name.length + 2, "the name is NUL-terminated");
            let nul = p.image_name.buffer.addr() + u64::from(p.image_name.length);
            assert_eq!(m.read_u16(nul).unwrap(), 0);
            let end = at + u64::from(if p.next_entry_offset == 0 { 0x8000 } else { p.next_entry_offset });
            assert!(p.image_name.buffer.addr() > at && nul < end, "the name is inside its own entry");
        }
        let units: Vec<u16> = name.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        out.push((
            p.unique_process_id,
            p.inherited_from_unique_process_id,
            threads,
            p.handle_count,
            String::from_utf16(&units).unwrap(),
        ));
        if p.next_entry_offset == 0 {
            return out;
        }
        assert_eq!(p.next_entry_offset % 8, 0, "entries are 8-aligned");
        at += u64::from(p.next_entry_offset);
    }
}

#[test]
fn the_process_list_holds_idle_system_and_this_process_with_its_threads() {
    let mut t = T::new("m11-processes");
    t.b.set_image_path("C:\\app\\Prog.exe");
    // The size query: NULL with no room, the needed length out.
    assert_eq!(t.call(processes(0, 0, OUT)), NtStatus::INFO_LENGTH_MISMATCH);
    let need = t.m.read_u32(OUT).unwrap();
    assert_eq!(need % 8, 0);
    assert!(need as usize >= 3 * SystemProcessInformation::SIZE + SystemThreadInformation::SIZE);
    // One byte short: the same status and length, nothing written.
    t.m.write(BUF, &[0xAB; 8]).unwrap();
    assert_eq!(t.call(processes(BUF, u64::from(need) - 1, OUT)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.m.read_u32(OUT).unwrap(), need);
    assert_eq!(t.m.read_u64(BUF).unwrap(), 0xABAB_ABAB_ABAB_ABAB, "nothing written");
    // Exactly enough, then more: success, ReturnLength the bytes used.
    assert_eq!(t.call(processes(BUF, u64::from(need), OUT)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), need);
    assert_eq!(t.call(processes(BUF, 0x8000, OUT)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), need);
    let list = walk(&t.m, BUF);
    assert_eq!(list.len(), 3, "no family in the tests: idle, System, this process");
    assert_eq!((list[0].0, list[0].1, list[0].2.len(), list[0].4.as_str()), (0, 0, 0, ""), "the idle process");
    assert_eq!((list[1].0, list[1].1, list[1].2.len(), list[1].4.as_str()), (4, 0, 0, "System"));
    let own = &list[2];
    assert_eq!(own.0, CTX.pid as u64, "UniqueProcessId");
    assert_eq!(own.1, 0, "a root process has no parent");
    assert_eq!(own.2, vec![CTX.tid as u64], "the main thread");
    assert_eq!(own.3, t.b.handles().len() as u32, "HandleCount");
    assert_eq!(own.4, "Prog.exe", "the base name, no path");
    let own_at = BUF + walk_offset(&t.m, BUF, 2);
    let p: SystemProcessInformation = t.m.read_pod(GuestPtr::new(own_at)).unwrap();
    assert_eq!(p.base_priority, 8, "normal priority");
    assert_eq!(p.session_id, nt_types::sync::SESSION_ID);
    // No ReturnLength: still served.
    assert_eq!(t.call(processes(BUF, 0x8000, 0)), NtStatus::SUCCESS);
}

/// The offset of entry `n` of the list at `at`.
fn walk_offset(m: &VecMemory, at: u64, n: usize) -> u64 {
    let mut off = 0;
    for _ in 0..n {
        let p: SystemProcessInformation = m.read_pod(GuestPtr::new(at + off)).unwrap();
        off += u64::from(p.next_entry_offset);
    }
    off
}

#[test]
fn the_process_list_refuses_bad_arguments() {
    let mut t = T::new("m11-processes-bad");
    assert_eq!(t.call(processes(0, 0, OUT)), NtStatus::INFO_LENGTH_MISMATCH);
    let need = u64::from(t.m.read_u32(OUT).unwrap());
    // A misaligned buffer with room.
    assert_eq!(t.call(processes(BUF + 2, need, 0)), NtStatus::DATATYPE_MISALIGNMENT);
    // NULL, unmapped and past-the-mapping buffers with room.
    assert_eq!(t.call(processes(0, need, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(processes(RO, need, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(processes(BUF + 0x1_0000 - 8, need, 0)), NtStatus::ACCESS_VIOLATION);
    // A ReturnLength that is unwritable or misaligned.
    assert_eq!(t.call(processes(BUF, need, RO)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(processes(BUF, need, OUT + 1)), NtStatus::DATATYPE_MISALIGNMENT);
    // A huge length is room enough.
    assert_eq!(t.call(processes(BUF, u64::from(u32::MAX), 0)), NtStatus::SUCCESS);
    let mut c = processes(BUF, need, 0);
    c.argc = 3;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
}

#[test]
fn the_handle_count_follows_created_and_closed_handles() {
    let mut t = T::new("m11-handle-count");
    let q = |h: u64, len, buf| RawCall::new(Sysno::NtQueryInformationProcess, &[h, HANDLE_COUNT, buf, len, OUT]);
    assert_eq!(t.call(q(u64::MAX, 4, BUF)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 4);
    let before = t.m.read_u32(BUF).unwrap();
    assert_eq!(before, t.b.handles().len() as u32);
    let h = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    assert_eq!(t.call(q(u64::MAX, 4, BUF)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap(), before + 1, "one created");
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.call(q(u64::MAX, 4, BUF)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap(), before, "and closed");
    // PROCESS_HANDLE_INFORMATION: the count and the high watermark.
    assert_eq!(t.call(q(u64::MAX, 8, BUF)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 4, "the short form's length (run 52788880156)");
    assert_eq!(t.m.read_u64(BUF).unwrap(), u64::from(before) | u64::from(before) << 32, "the count twice");
    // Bad lengths, buffers and handles.
    for len in [0, 3, 5, 12, u32::MAX as u64] {
        assert_eq!(t.call(q(u64::MAX, len, BUF)), NtStatus::INFO_LENGTH_MISMATCH, "length {len}");
    }
    assert_eq!(t.call(q(u64::MAX, 4, BUF + 2)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(u64::MAX, 4, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX, 4, RO)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX - 1, 4, BUF)), NtStatus::OBJECT_TYPE_MISMATCH, "the thread pseudo handle");
    assert_eq!(t.call(q(STD_OUTPUT.0, 4, BUF)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(q(0x1230, 4, BUF)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(q(0, 4, BUF)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(q(h.0, 4, BUF)), NtStatus::INVALID_HANDLE, "a stale handle");
}

/// D1118: `ProcessImageFileName` is `ProcessImageFileNameWin32`'s path in
/// device form.
#[test]
fn the_image_file_name_is_the_path_in_device_form() {
    let mut t = T::new("m11-image-name");
    t.b.set_image_path("C:\\app\\Prog.exe");
    let q = |h: u64, class: u32, len, buf| {
        RawCall::new(Sysno::NtQueryInformationProcess, &[h, u64::from(class), buf, len, OUT])
    };
    const DEVICE: u32 = nt_types::memory::PROCESS_IMAGE_FILE_NAME;
    let text = |t: &T| {
        let mut b = vec![0; usize::from(t.m.read_u16(BUF).unwrap())];
        t.m.read(BUF + 16, &mut b).unwrap();
        String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
    };
    assert_eq!(t.call(q(u64::MAX, nt_types::memory::PROCESS_IMAGE_FILE_NAME_WIN32, 0x200, BUF)), NtStatus::SUCCESS);
    assert_eq!(text(&t), r"C:\app\Prog.exe");
    assert_eq!(t.call(q(u64::MAX, DEVICE, 0x200, BUF)), NtStatus::SUCCESS);
    assert_eq!(text(&t), r"\Device\HarddiskVolume1\app\Prog.exe");
    let need = 16 + 2 * text(&t).len() as u64 + 2;
    assert_eq!(u64::from(t.m.read_u32(OUT).unwrap()), need);
    assert_eq!(t.call(q(u64::MAX, DEVICE, need, BUF)), NtStatus::SUCCESS);
    // Bad lengths, buffers and handles.
    for len in [0, 15, need - 1] {
        t.m.write(OUT, &[0; 4]).unwrap();
        assert_eq!(t.call(q(u64::MAX, DEVICE, len, BUF)), NtStatus::INFO_LENGTH_MISMATCH, "length {len}");
        assert_eq!(u64::from(t.m.read_u32(OUT).unwrap()), need, "the size needed");
    }
    assert_eq!(t.call(q(u64::MAX, DEVICE, u32::MAX.into(), BUF)), NtStatus::SUCCESS, "a huge length");
    assert_eq!(t.call(q(u64::MAX, DEVICE, 0x200, BUF + 2)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(u64::MAX, DEVICE, 0x200, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX, DEVICE, 0x200, RO)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX - 1, DEVICE, 0x200, BUF)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(q(STD_OUTPUT.0, DEVICE, 0x200, BUF)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(q(0x1230, DEVICE, 0x200, BUF)), NtStatus::INVALID_HANDLE);
    // A path with no volume behind it.
    t.b.set_image_path(r"\\server\share\Prog.exe");
    assert_eq!(t.call(q(u64::MAX, DEVICE, 0x200, BUF)), NtStatus::UNSUCCESSFUL);
}
