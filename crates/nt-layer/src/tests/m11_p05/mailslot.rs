//! Mailslots (D1301).

use super::*;
use nt_types::abi::{FileFsDeviceInformation, FileMailslotQueryInformation};

const READS: u32 = acc::GENERIC_READ | acc::SYNCHRONIZE;
const WRITES: u32 = acc::GENERIC_WRITE | acc::SYNCHRONIZE;
/// `FILE_SYNCHRONOUS_IO_NONALERT`.
const SYNCED: u32 = 0x20;
const NONE: u32 = u32::MAX;
const QUERY: u64 = 26;
const SET: u64 = 27;

impl T {
    /// `NtCreateMailslotFile`, with a quota of 77.
    fn slot(&mut self, name: &str, (access, options): (u32, u32), max: u32, timeout: Option<i64>) -> (NtStatus, u64) {
        self.oa_under(0, name, 0);
        self.m.write_u64(OUT, 0).unwrap();
        let time = timeout.map_or(0, |t| self.poke(RESULT, &t.to_le_bytes()));
        let a = [OUT, access.into(), OA, IOSB, options.into(), 77, max.into(), time];
        (self.nt(Sysno::NtCreateMailslotFile, &a), self.m.read_u64(OUT).unwrap())
    }

    fn a_slot(&mut self, name: &str, max: u32, timeout: i64) -> u64 {
        let (s, h) = self.slot(name, (READS, SYNCED), max, Some(timeout));
        assert_eq!((s, self.info()), (NtStatus::SUCCESS, 2));
        h
    }

    /// A client's handle.
    fn slot_client(&mut self, name: &str) -> (NtStatus, u64) {
        self.oa_under(0, name, 0);
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.nt(Sysno::NtCreateFile, &[OUT, WRITES.into(), OA, IOSB, 0, 0, 3, 1, SYNCED.into(), 0, 0]);
        (s, self.m.read_u64(OUT).unwrap())
    }

    fn send(&mut self, h: u64, data: &[u8]) -> NtStatus {
        self.poke(IN, data);
        self.nt(Sysno::NtWriteFile, &[h, 0, 0, 0, IOSB, IN, data.len() as u64, 0, 0])
    }

    /// The status and message of a read of `room` bytes.
    fn receive(&mut self, h: u64, room: u64) -> (NtStatus, Vec<u8>) {
        let s = self.nt(Sysno::NtReadFile, &[h, 0, 0, 0, IOSB, INFO, room, 0, 0]);
        let n = if s.is_error() { 0 } else { self.info() as usize };
        (s, self.m.read_vec(INFO, n).unwrap())
    }

    /// `[MaximumMessageSize, MailslotQuota, NextMessageSize, MessagesAvailable]`
    /// and the time.
    pub(super) fn slot_state(&mut self, h: u64) -> ([u32; 4], i64) {
        assert_eq!(self.nt(Sysno::NtQueryInformationFile, &[h, IOSB, INFO, 24, QUERY]), NtStatus::SUCCESS);
        let i = self.m.read_pod(GuestPtr::<FileMailslotQueryInformation>::new(INFO)).unwrap();
        ([i.maximum_message_size, i.mailslot_quota, i.next_message_size, i.messages_available], i.read_timeout)
    }

    fn set_wait(&mut self, h: u64, time: i64) -> NtStatus {
        self.poke(RESULT, &time.to_le_bytes());
        self.poke(IN, &RESULT.to_le_bytes());
        self.nt(Sysno::NtSetInformationFile, &[h, IOSB, IN, 8, SET])
    }
}

#[test]
fn a_queue_gives_back_what_it_got() {
    let mut t = T::new("ms-order");
    let r = t.a_slot(r"\??\MAILSLOT\dir\one", 0, 0);
    assert_eq!(t.slot_state(r), ([0, 77, NONE, 0], 0));
    assert_eq!(t.receive(r, 64), (NtStatus::IO_TIMEOUT, vec![]));
    // The name is one whatever its case and its spelling.
    let (s, a) = t.slot_client(r"\??\mailslot\DIR\One");
    assert_eq!((s, t.info()), (NtStatus::SUCCESS, 1));
    let (s, b) = t.slot_client(r"\Device\Mailslot\dir\one");
    assert_eq!(s, NtStatus::SUCCESS);
    // A model beside it: message k has k * 37 % 251 bytes of the value k, and
    // one is read for every two written until all 40 are, then the rest. Every
    // seventh read tries a buffer one byte short first.
    let mut model = std::collections::VecDeque::new();
    let mut read = 0;
    let mut take = |t: &mut T, model: &mut std::collections::VecDeque<Vec<u8>>| {
        let want: Vec<u8> = model.pop_front().unwrap();
        read += 1;
        if read % 7 == 0 && !want.is_empty() {
            assert_eq!(t.receive(r, want.len() as u64 - 1), (NtStatus::BUFFER_TOO_SMALL, vec![]));
        }
        assert_eq!(t.receive(r, want.len() as u64), (NtStatus::SUCCESS, want));
    };
    for k in 0..40_u8 {
        let message = vec![k; usize::from(k) * 37 % 251];
        let writer = if k % 3 == 0 { a } else { b };
        assert_eq!((t.send(writer, &message), t.info()), (NtStatus::SUCCESS, message.len() as u64));
        model.push_back(message);
        if k % 2 == 1 {
            take(&mut t, &mut model);
        }
        let next = model.front().map_or(NONE, |m| m.len() as u32);
        assert_eq!(t.slot_state(r).0, [0, 77, next, model.len() as u32], "{k}");
    }
    // What was written stays when its writers go.
    assert_eq!((t.nt(Sysno::NtClose, &[a]), t.nt(Sysno::NtClose, &[b])), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    while !model.is_empty() {
        take(&mut t, &mut model);
    }
    assert_eq!(t.slot_state(r).0, [0, 77, NONE, 0]);
}

#[test]
fn a_read_waits_as_long_as_it_is_told() {
    let mut t = T::new("ms-time");
    let r = t.a_slot(r"\??\mailslot\time", 0, -300_000);
    let start = std::time::Instant::now();
    assert_eq!(t.receive(r, 8), (NtStatus::IO_TIMEOUT, vec![]));
    assert!(start.elapsed() >= std::time::Duration::from_millis(30));
    assert_eq!((t.set_wait(r, 0), t.slot_state(r).1), (NtStatus::SUCCESS, 0));
    assert_eq!((t.set_wait(r, 1), t.slot_state(r).1), (NtStatus::INVALID_PARAMETER, 0));
    // None is forever.
    let (s, h) = t.slot(r"\??\mailslot\forever", (READS, SYNCED), 0, None);
    assert_eq!((s, t.slot_state(h).1), (NtStatus::SUCCESS, -1));
}

#[test]
fn a_mailslot_is_there_until_its_last_handle_goes() {
    let mut t = T::new("ms-there");
    let name = r"\??\mailslot\there";
    assert_eq!(t.slot_client(name).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let r = t.a_slot(name, 4, 0);
    assert_eq!(t.slot(name, (READS, SYNCED), 0, Some(0)).0, NtStatus::OBJECT_NAME_COLLISION);
    let c = t.slot_client(name).1;
    assert_eq!((t.send(c, b"four"), t.send(c, b"fives")), (NtStatus::SUCCESS, NtStatus::INVALID_PARAMETER));
    assert_eq!(t.slot_state(r).0, [4, 77, 4, 1]);
    assert_eq!(t.nt(Sysno::NtClose, &[r]), NtStatus::SUCCESS);
    assert_eq!(t.send(c, b"x"), NtStatus::FILE_CLOSED);
    assert_eq!(t.slot_client(name).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    // A new one has none of the old one's messages, and the old client is not
    // its.
    let r = t.a_slot(name, 0, 0);
    assert_eq!(t.slot_state(r).0, [0, 77, NONE, 0]);
    assert_eq!(t.send(c, b"x"), NtStatus::FILE_CLOSED);
    assert_eq!(t.slot_state(r).0, [0, 77, NONE, 0]);
}

#[test]
fn an_end_has_one_direction() {
    let mut t = T::new("ms-ends");
    let name = r"\??\mailslot\ends";
    let (s, r) = t.slot(name, (READS | WRITES, SYNCED), 0, Some(0));
    assert_eq!(s, NtStatus::SUCCESS);
    let c = t.slot_client(name).1;
    assert_eq!(t.send(r, b"x"), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.receive(c, 8).0, NtStatus::ACCESS_DENIED);
    // Both are told of the mailslot, only its own handle changes it.
    assert_eq!(t.slot_state(c), ([0, 77, NONE, 0], 0));
    assert_eq!((t.send(c, b"abc"), t.send(c, b"")), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    assert_eq!((t.set_wait(c, -5), t.set_wait(r, -7)), (NtStatus::INVALID_PARAMETER, NtStatus::SUCCESS));
    assert_eq!((t.slot_state(c), t.slot_state(r)), (([0, 77, 3, 2], -7), ([0, 77, 3, 2], -7)));
    let null = {
        let oa = t.oa_under(0, r"\Device\Null", 0);
        t.new_handle(Sysno::NtOpenFile, &[OUT, 0x0010_0001, oa, IOSB, 7, 0x20])
    };
    assert_eq!(t.nt(Sysno::NtQueryInformationFile, &[null, IOSB, INFO, 24, QUERY]), NtStatus::INVALID_PARAMETER);
    // What else a file object tells.
    assert_eq!(t.nt(Sysno::NtQueryVolumeInformationFile, &[c, IOSB, INFO, 8, 4]), NtStatus::SUCCESS);
    let d = t.m.read_pod(GuestPtr::<FileFsDeviceInformation>::new(INFO)).unwrap();
    assert_eq!(d.device_type, nt_types::file::device::MAILSLOT);
    assert_eq!(t.nt(Sysno::NtQueryInformationFile, &[r, IOSB, INFO, 64, 9]), NtStatus::SUCCESS);
    let want: Vec<u8> = r"\ends".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!((t.word(INFO), t.m.read_vec(INFO + 4, 10).unwrap()), (10, want));
}

#[test]
fn mailslot_malicious_arguments() {
    let mut t = T::new("ms-bad");
    let name = r"\??\mailslot\bad";
    for (rights, max, time, want) in [
        ((READS, 0x40), 0, 0, NtStatus::INVALID_PARAMETER),
        ((READS, 0x30), 0, 0, NtStatus::INVALID_PARAMETER),
        ((READS, SYNCED), 0, 5, NtStatus::INVALID_PARAMETER),
        ((acc::FILE_READ_DATA, SYNCED), 0, 0, NtStatus::INVALID_PARAMETER),
    ] {
        assert_eq!(t.slot(name, rights, max, Some(time)).0, want, "{rights:x?}");
    }
    for wrong in ["", r"\??\mailslot\", r"\??\C:\work\x", "relative", r"\??\mailslotx\y"] {
        assert_eq!(t.slot(wrong, (READS, SYNCED), 0, Some(0)).0, NtStatus::OBJECT_NAME_INVALID, "{wrong}");
    }
    t.oa_under(0, name, 0);
    let good = [OUT, READS.into(), OA, IOSB, SYNCED.into(), 0, 0, 0];
    for (i, bad, want) in [
        (0, 0, NtStatus::ACCESS_VIOLATION),
        (0, UNMAPPED, NtStatus::ACCESS_VIOLATION),
        (2, 0, NtStatus::INVALID_PARAMETER),
        (2, UNMAPPED, NtStatus::ACCESS_VIOLATION),
        (3, 0, NtStatus::ACCESS_VIOLATION),
        (7, UNMAPPED, NtStatus::ACCESS_VIOLATION),
    ] {
        let mut a = good;
        a[i] = bad;
        assert_eq!(t.nt(Sysno::NtCreateMailslotFile, &a), want, "argument {i} {bad:#x}");
    }
    let r = t.a_slot(name, 0, 0);
    let event = t.an_event();
    for (h, want) in [
        (STALE, NtStatus::INVALID_HANDLE),
        (ME, NtStatus::OBJECT_TYPE_MISMATCH),
        (event, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        assert_eq!(t.nt(Sysno::NtQueryInformationFile, &[h, IOSB, INFO, 24, QUERY]), want);
        assert_eq!(t.set_wait(h, 0), want);
    }
    assert_eq!(t.nt(Sysno::NtQueryInformationFile, &[r, IOSB, INFO, 23, QUERY]), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.nt(Sysno::NtQueryInformationFile, &[r, IOSB, INFO + 2, 24, QUERY]), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.nt(Sysno::NtQueryInformationFile, &[r, IOSB, PAST, 24, QUERY]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.nt(Sysno::NtSetInformationFile, &[r, IOSB, IN, 7, SET]), NtStatus::INFO_LENGTH_MISMATCH);
    for at in [0, UNMAPPED] {
        t.poke(IN, &at.to_le_bytes());
        assert_eq!(t.nt(Sysno::NtSetInformationFile, &[r, IOSB, IN, 8, SET]), NtStatus::ACCESS_VIOLATION);
    }
    let long = format!(r"\??\mailslot\{}", "n".repeat(257));
    assert_eq!(t.slot(&long, (READS, SYNCED), 0, Some(0)).0, NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.slot_client(&long).0, NtStatus::OBJECT_NAME_INVALID);
}
