//! A synchronous file object's reads and writes take the gateway's own path
//! (D312) when nothing about them is unusual. Each scenario runs twice: as
//! is, and with a `Key` pointer, which sends every call down the ordinary
//! decode and dispatch. The guest sees the same either way.
use super::*;

nt_types::abi_struct! {
    #[layout(size = 0x28, no_padding)]
    /// The end of the `OA` page (these tests' own layout): a `Key`, a
    /// `ByteOffset` and the lock `Length` after it, then a handle output.
    #[repr(C)]
    struct Tail {
        key: u64 = 0,
        offset: i64 = 8,
        length: i64 = 0x10,
        handle_out: u64 = 0x18,
        _end: u64 = 0x20,
    }
}

const TAIL: GuestPtr<Tail> = GuestPtr::new(OA + 0x1D8);
const HANDLE_OUT: u64 = field!(TAIL, Tail.handle_out).addr();
const OFFSET: u64 = field!(TAIL, Tail.offset).addr();
const KEY: u64 = field!(TAIL, Tail.key).addr();
const UNMAPPED: u64 = 0x7000_0000;
const SYNC_NON_DIRECTORY: u64 = 0x20 | 0x40;

/// A file under `C:\work` with `access`, created or opened.
fn create(gw: &InProcessGateway, mem: &VecMemory, name: &str, access: u64, disposition: u64) -> u64 {
    let name: Vec<u8> = format!("\\??\\C:\\work\\{name}").encode_utf16().flat_map(u16::to_le_bytes).collect();
    put_oa(mem, &name);
    let c = RawCall::new(
        Sysno::NtCreateFile,
        &[HANDLE_OUT, access, OA, IOSB, 0, 0x80, 7, disposition, SYNC_NON_DIRECTORY, 0, 0],
    );
    assert_eq!(gw.call(CTX, &c), Completion::Return(NtStatus::SUCCESS));
    mem.read_u64(HANDLE_OUT).unwrap()
}

/// A gateway and its memory; `key` passes a `Key` pointer with each call.
struct Rig<'a> {
    gw: &'a InProcessGateway,
    mem: &'a VecMemory,
    key: bool,
}

impl Rig<'_> {
    /// One read or write: what it returned, the IO_STATUS_BLOCK (which
    /// starts as 0xCC bytes) and the first bytes of the buffer.
    fn transfer(&self, write: bool, h: u64, buffer: u64, length: u64, offset: Option<i64>) -> Outcome {
        let mem = self.mem;
        mem.write(IOSB, &[0xCC; 16]).unwrap();
        let offset_ptr = match offset {
            Some(o) => {
                mem.write_u64(OFFSET, o as u64).unwrap();
                OFFSET
            }
            None => 0,
        };
        let key_ptr = if self.key { KEY } else { 0 };
        let nr = if write { Sysno::NtWriteFile } else { Sysno::NtReadFile };
        let c = self.gw.call(CTX, &RawCall::new(nr, &[h, 0, 0, 0, IOSB, buffer, length, offset_ptr, key_ptr]));
        (c, mem.read_vec(IOSB, 16).unwrap(), mem.read_vec(BUF, 12).unwrap())
    }
}

type Outcome = (Completion, Vec<u8>, Vec<u8>);

/// The scenario's observable trace, with or without the `Key` pointer.
fn scenario(key: bool) -> Vec<Outcome> {
    let (gw, mem, _, dir) = setup(if key { "transfer-key" } else { "transfer" });
    std::fs::create_dir_all(dir.join("work")).unwrap();
    let rw = 0xC010_0000;
    let h = create(&gw, &mem, "f", rw, 5);
    let mut trace = Vec::new();
    let rig = Rig { gw: &gw, mem: &mem, key };
    let mut go = |write, h, buffer, length, offset| {
        let r = rig.transfer(write, h, buffer, length, offset);
        trace.push(r.clone());
        r
    };
    mem.write(BUF, b"hello world!").unwrap();
    // A write at an offset, then the file position's.
    let (c, iosb, _) = go(true, h, BUF, 5, Some(3));
    assert_eq!(c, Completion::Return(NtStatus::SUCCESS));
    assert_eq!(iosb, [0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(go(true, h, BUF + 6, 6, None).0, Completion::Return(NtStatus::SUCCESS));
    // Read it back from 0: three zero bytes, "hello", "world!".
    mem.write(BUF, &[0xEE; 12]).unwrap();
    let (c, iosb, data) = go(false, h, BUF, 12, Some(0));
    assert_eq!(c, Completion::Return(NtStatus::SUCCESS));
    assert_eq!(iosb[8], 12);
    assert_eq!(&data[..], b"\0\0\0helloworl");
    // Past the end: END_OF_FILE, reported in the IO_STATUS_BLOCK too.
    let (c, iosb, _) = go(false, h, BUF, 4, Some(100));
    assert_eq!(c, Completion::Return(NtStatus::END_OF_FILE));
    assert_eq!(&iosb[..4], &NtStatus::END_OF_FILE.to_raw().to_le_bytes());
    // Bad buffers: an access violation and no IO_STATUS_BLOCK.
    let (c, iosb, _) = go(false, h, UNMAPPED, 4, Some(0));
    assert_eq!(c, Completion::Return(NtStatus::ACCESS_VIOLATION));
    assert_eq!(iosb, [0xCC; 16]);
    let (c, iosb, _) = go(true, h, UNMAPPED, 4, Some(0));
    assert_eq!(c, Completion::Return(NtStatus::ACCESS_VIOLATION));
    assert_eq!(iosb, [0xCC; 16]);
    // A read-only handle cannot write.
    let ro = create(&gw, &mem, "f", 0x8010_0000, 1);
    assert_eq!(go(true, ro, BUF, 4, Some(0)).0, Completion::Return(NtStatus::ACCESS_DENIED));
    // Another handle's exclusive byte-range lock stops both directions (D288).
    let other = create(&gw, &mem, "f", rw, 1);
    let length = field!(TAIL, Tail.length);
    mem.write_u64(OFFSET, 0).unwrap();
    mem.write_pod(length, &4).unwrap();
    let lock = RawCall::new(Sysno::NtLockFile, &[other, 0, 0, 0, IOSB, OFFSET, length.addr(), 0, 1, 1]);
    assert_eq!(gw.call(CTX, &lock), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(go(true, h, BUF, 4, Some(2)).0, Completion::Return(NtStatus::FILE_LOCK_CONFLICT));
    assert_eq!(go(false, h, BUF, 4, Some(0)).0, Completion::Return(NtStatus::FILE_LOCK_CONFLICT));
    // Outside the locked range both work.
    assert_eq!(go(false, h, BUF, 4, Some(4)).0, Completion::Return(NtStatus::SUCCESS));
    assert_eq!(go(true, h, BUF, 4, Some(8)).0, Completion::Return(NtStatus::SUCCESS));
    // An invalid handle.
    assert_eq!(go(false, 0x7FFC, BUF, 4, Some(0)).0, Completion::Return(NtStatus::INVALID_HANDLE));
    std::fs::remove_dir_all(dir).unwrap();
    trace
}

#[test]
fn synchronous_transfers_report_what_the_ordinary_path_reports() {
    assert_eq!(scenario(false), scenario(true));
}

#[test]
fn only_a_plain_read_or_write_takes_the_fast_decode() {
    let limits = Limits::default();
    let call = |nr, key| RawCall::new(nr, &[4, 0, 0, 0, IOSB, BUF, 8, OFFSET, key]);
    let t = nt_abi::decode_transfer(&call(Sysno::NtReadFile, 0), &limits).expect("a plain read");
    assert!(!t.write && t.byte_offset_ptr == OFFSET && t.length == 8);
    assert!(nt_abi::decode_transfer(&call(Sysno::NtWriteFile, 0), &limits).is_some_and(|t| t.write));
    assert!(nt_abi::decode_transfer(&call(Sysno::NtReadFile, KEY), &limits).is_none(), "a key pointer");
    assert!(nt_abi::decode_transfer(&call(Sysno::NtClose, 0), &limits).is_none(), "another call");
    // A read or write keeps its whole length and runs in rounds of the
    // bound (D983, D985).
    for nr in [Sysno::NtReadFile, Sysno::NtWriteFile] {
        let long = RawCall::new(nr, &[4, 0, 0, 0, IOSB, BUF, u32::MAX as u64, 0, 0]);
        let t = nt_abi::decode_transfer(&long, &limits).expect("a long transfer");
        assert_eq!((t.length, t.round), (u32::MAX as usize, limits.max_io_len));
    }
    let misaligned = RawCall::new(Sysno::NtReadFile, &[4, 0, 0, 0, IOSB + 1, BUF, 8, 0, 0]);
    assert!(nt_abi::decode_transfer(&misaligned, &limits).is_none(), "a misaligned IO_STATUS_BLOCK");
}

/// A synchronous read of a regular file longer than one round returns every
/// byte asked for up to the end of the file, as on Windows (D983): with
/// 8-byte rounds, a 30-byte file comes back whole in one call, a read past
/// its end stops at the end, and a buffer that ends inside a later round is
/// an access violation with no IO_STATUS_BLOCK.
#[test]
fn a_read_longer_than_a_round_returns_every_byte() {
    let (gw, mem, _, dir) = setup_with("rounds", Limits { max_io_len: 8, ..Limits::default() });
    std::fs::create_dir_all(dir.join("work")).unwrap();
    let text = b"abcdefghijklmnopqrstuvwxyz0123";
    let h = create(&gw, &mem, "r", 0xC010_0000, 5);
    const BIG: u64 = 0x70_0000;
    mem.map(BIG, 64);
    mem.write(BIG, text).unwrap();
    let rig = Rig { gw: &gw, mem: &mem, key: false };
    // A write is one call too (D985).
    assert_eq!(rig.transfer(true, h, BIG, 30, Some(0)).0, Completion::Return(NtStatus::SUCCESS));
    mem.write(BIG, &[0; 64]).unwrap();
    let read = |buffer, length, offset| {
        let (c, iosb, _) = rig.transfer(false, h, buffer, length, offset);
        (c, u64::from_le_bytes(iosb[8..].try_into().unwrap()), iosb)
    };
    let (c, n, _) = read(BIG, 30, Some(0));
    assert_eq!((c, n), (Completion::Return(NtStatus::SUCCESS), 30));
    assert_eq!(mem.read_vec(BIG, 30).unwrap(), text);
    // From the file position (now 30, the end): END_OF_FILE.
    assert_eq!(read(BIG, 30, None).0, Completion::Return(NtStatus::END_OF_FILE));
    // 20 bytes asked from 13: the 17 the file holds, in three rounds.
    mem.write(BIG, &[0; 64]).unwrap();
    let (c, n, _) = read(BIG, 20, Some(13));
    assert_eq!((c, n), (Completion::Return(NtStatus::SUCCESS), 17));
    assert_eq!(mem.read_vec(BIG, 17).unwrap(), &text[13..]);
    // Exactly two rounds, then from the file position the next byte.
    let (c, n, _) = read(BIG, 16, Some(0));
    assert_eq!((c, n), (Completion::Return(NtStatus::SUCCESS), 16));
    let (c, n, _) = read(BIG, 1, None);
    assert_eq!((c, n), (Completion::Return(NtStatus::SUCCESS), 1));
    assert_eq!(mem.read_vec(BIG, 1).unwrap(), b"q");
    // BUF holds 21 mapped bytes: the third round's copy faults.
    let (c, _, iosb) = read(BUF, 30, Some(0));
    assert_eq!(c, Completion::Return(NtStatus::ACCESS_VIOLATION));
    assert_eq!(iosb, [0xCC; 16]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A synchronous write of a regular file longer than one round writes every
/// byte in one call (D985), on the gateway's own path and on the ordinary
/// one (`Key`): with 8-byte rounds, 30 bytes at an offset, then 30 more from
/// the file position; a buffer that ends inside a later round is an access
/// violation with no IO_STATUS_BLOCK, and the rounds before it stay written.
#[test]
fn a_write_longer_than_a_round_writes_every_byte() {
    for key in [false, true] {
        let (gw, mem, _, dir) =
            setup_with(if key { "wrounds-key" } else { "wrounds" }, Limits { max_io_len: 8, ..Limits::default() });
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let text = b"abcdefghijklmnopqrstuvwxyz0123";
        let h = create(&gw, &mem, "w", 0xC010_0000, 5);
        const BIG: u64 = 0x70_0000;
        mem.map(BIG, 64);
        mem.write(BIG, text).unwrap();
        let rig = Rig { gw: &gw, mem: &mem, key };
        let (c, iosb, _) = rig.transfer(true, h, BIG, 30, Some(2));
        assert_eq!(c, Completion::Return(NtStatus::SUCCESS), "key {key}");
        assert_eq!(u64::from_le_bytes(iosb[8..].try_into().unwrap()), 30);
        let (c, iosb, _) = rig.transfer(true, h, BIG, 30, None);
        assert_eq!(c, Completion::Return(NtStatus::SUCCESS));
        assert_eq!(u64::from_le_bytes(iosb[8..].try_into().unwrap()), 30);
        // `C:\work` is the test directory itself.
        let path = dir.join("w");
        let mut want = vec![0u8, 0];
        want.extend_from_slice(text);
        want.extend_from_slice(text);
        assert_eq!(std::fs::read(&path).unwrap(), want);
        // BUF holds 21 mapped bytes: the third round's copy faults, after
        // two rounds were written at 100.
        let (c, iosb, _) = rig.transfer(true, h, BUF, 30, Some(100));
        assert_eq!(c, Completion::Return(NtStatus::ACCESS_VIOLATION));
        assert_eq!(iosb, [0xCC; 16]);
        let file = std::fs::read(&path).unwrap();
        assert_eq!((file.len(), &file[100..]), (116, &b"hello from the g"[..]));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
