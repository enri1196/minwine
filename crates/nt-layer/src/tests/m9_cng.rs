//! M9 Task 35 (D575): `\Device\CNG` and `NtDeviceIoControlFile`, checked
//! against native runs r1 (46387874448) and r2 (46387877928) of
//! `m9_bcrypt_probe`; the probe line each case follows is named. Calls go
//! through the real decoder over mock memory.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use nt_types::abi::{FileFsDeviceInformation, UnicodeString};
use nt_types::file::{device, fs_class, info_class as ic, ioctl};
use nt_types::sync::event;

use super::*;
use crate::cng::EntropySource;
use crate::sync::SyncBackend;

const OUTB: u64 = BUF + 0xB000; // up to 0x5000 bytes of output
const IN: u64 = BUF + 0xA000;
const BIG: u64 = 0x100_0000; // 1 MiB + 64 KiB, mapped by `big()`
const PAT: u8 = 0xA5;
const DEV: &str = r"\Device\CNG";
const READ: u32 = acc::SYNCHRONIZE | acc::FILE_READ_DATA;

impl T {
    /// `NtCreateFile` of `name` with `access` and `options`, share 3.
    fn cng_open(&mut self, name: &str, access: u32, options: u32) -> (NtStatus, Handle) {
        self.create(0, name, access, disp::FILE_OPEN, options)
    }

    /// The synchronous read handle `bcrypt.dll` opens (D574 item 8).
    fn cng(&mut self) -> Handle {
        let (s, h) = self.cng_open(DEV, READ, SYNC);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }

    /// `NtDeviceIoControlFile(h, event, apc, ctx, IOSB, code, input,
    /// in_len, output, out_len)` with the IOSB and `fill` bytes of the
    /// output set to a pattern first.
    #[allow(clippy::too_many_arguments)]
    fn ioctl_full(
        &mut self,
        h: Handle,
        event: u64,
        apc: (u64, u64),
        code: u32,
        input: u64,
        in_len: u64,
        output: u64,
        out_len: u64,
        fill: usize,
    ) -> NtStatus {
        self.m.write_u64(IOSB, u64::MAX).unwrap();
        self.m.write_pod(information(IOSB), &0x7777).unwrap();
        if output != 0 && fill > 0 {
            self.m.write(output, &vec![PAT; fill]).unwrap();
        }
        self.call(RawCall::new(
            Sysno::NtDeviceIoControlFile,
            &[h.0, event, apc.0, apc.1, IOSB, code as u64, input, in_len, output, out_len],
        ))
    }

    /// `code` with `len` bytes of output at `OUTB` (16 more patterned).
    fn ioctl(&mut self, h: Handle, code: u32, len: u64) -> NtStatus {
        self.ioctl_full(h, 0, (0, 0), code, 0, 0, if len == 0 { 0 } else { OUTB }, len, len as usize + 16)
    }

    fn cng_iosb_untouched(&self) -> bool {
        self.m.read_u64(IOSB).unwrap() == u64::MAX && self.m.read_pod(information(IOSB)).unwrap() == 0x7777
    }

    fn iosb_pair(&self) -> (NtStatus, u64) {
        (NtStatus(self.m.read_u32(IOSB).unwrap()), self.m.read_pod(information(IOSB)).unwrap())
    }

    fn big(&self) {
        self.m.map(BIG, (1 << 20) + 0x1_0000);
    }

    fn make_event(&mut self) -> Handle {
        let call = RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, event::NOTIFICATION as u64, 0]);
        assert_eq!(self.call(call), NtStatus::SUCCESS);
        Handle(self.m.read_u64(OUT).unwrap())
    }

    fn cng_event_set(&self, e: Handle) -> bool {
        let Ok(Object::Sync(s)) = self.b.handles().get(e).map(|x| x.object.clone()) else { panic!("an event") };
        self.b.engine().read_event(&s.obj).unwrap().1
    }
}

/// How many bytes of `[at, at + len)` still hold the pattern.
fn untouched(t: &T, at: u64, len: usize) -> usize {
    t.m.read_vec(at, len).unwrap().iter().filter(|&&b| b == PAT).count()
}

#[test]
fn the_device_opens_by_its_name_in_any_case_and_with_any_sub_path() {
    let mut t = T::new("cng-names");
    // cng-open-lower-ci, -upper-ci, -trailing, -subpath.
    for name in [DEV, r"\device\cng", r"\DEVICE\CNG", r"\Device\CNG\", r"\Device\CNG\x"] {
        let (s, h) = t.cng_open(name, READ, SYNC);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        assert_eq!(t.iosb_pair(), (NtStatus::SUCCESS, 0), "Information 0, not FILE_OPENED");
        assert_eq!(t.close(h), NtStatus::SUCCESS);
    }
    // cng-open-space, -dos, -global: not found (Windows: OBJECT_NAME_NOT_FOUND;
    // minwine keeps its namespace's answer, D575 item 1).
    for name in [r"\Device\CNG ", r"\??\CNG", r"\GLOBAL??\CNG", r"\Device\CNGX"] {
        let (s, _) = t.cng_open(name, READ, SYNC);
        assert!(matches!(s, NtStatus::OBJECT_PATH_NOT_FOUND | NtStatus::OBJECT_NAME_NOT_FOUND), "{name}: {s:?}");
    }
    // cng-create-disposition-0 to 5.
    for d in 0..=5u32 {
        let (s, h) = t.create(0, DEV, READ, d, SYNC);
        assert_eq!((s, t.iosb_pair()), (NtStatus::SUCCESS, (NtStatus::SUCCESS, 0)), "disposition {d}");
        t.close(h);
    }
    // cng-open-directory, -non-directory, -share0 (share is passed as 7 by
    // the helper; the options are what matters here).
    for o in [0x21, 0x60, SYNC | opt::FILE_DIRECTORY_FILE] {
        assert_eq!(t.cng_open(DEV, READ, o).0, NtStatus::SUCCESS, "{o:#x}");
    }
}

#[test]
fn the_device_grants_the_masks_windows_grants() {
    let mut t = T::new("cng-access");
    let granted = |t: &mut T, access: u32, options: u32| {
        let (s, h) = t.cng_open(DEV, access, options);
        assert_eq!(s, NtStatus::SUCCESS, "{access:#x}");
        t.b.handles().get(h).unwrap().access.0
    };
    // cng-open-sync-read, -read-async, -generic-read, -write-sync.
    assert_eq!(granted(&mut t, READ, SYNC), 0x0010_0001);
    assert_eq!(granted(&mut t, acc::FILE_READ_DATA, 0), 0x1);
    assert_eq!(granted(&mut t, acc::GENERIC_READ, 0), 0x0012_0089);
    assert_eq!(granted(&mut t, acc::SYNCHRONIZE | acc::FILE_WRITE_DATA, SYNC), 0x0010_0002);
    // cng-open-access0, -generic-rw, -maximum.
    assert_eq!(t.cng_open(DEV, 0, 0).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.cng_open(DEV, RW, SYNC).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.cng_open(DEV, acc::MAXIMUM_ALLOWED | acc::SYNCHRONIZE, SYNC).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.cng_open(DEV, READ | acc::DELETE, SYNC).0, NtStatus::INVALID_PARAMETER);
    // minwine's own option checks still run first.
    assert_eq!(t.cng_open(DEV, acc::FILE_READ_DATA, SYNC).0, NtStatus::INVALID_PARAMETER, "sync without SYNCHRONIZE");
}

#[test]
fn the_object_answers_its_queries_reads_writes_and_file_system_codes() {
    let mut t = T::new("cng-object");
    let h = t.cng();
    // cng-fs-device, cng-fs-volume.
    let q = |t: &mut T, class: u32, len: u64| {
        t.call(RawCall::new(Sysno::NtQueryVolumeInformationFile, &[h.0, IOSB, BUF, len, class as u64]))
    };
    assert_eq!(q(&mut t, fs_class::DEVICE, 8), NtStatus::SUCCESS);
    let fs = t.buf::<FileFsDeviceInformation>();
    assert_eq!((fs.device_type, fs.characteristics), (0x3F, 0x100));
    assert_eq!(device::CRYPT_PROVIDER, 0x3F);
    assert_eq!(q(&mut t, fs_class::VOLUME, 64), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(q(&mut t, fs_class::SIZE, 64), NtStatus::INVALID_INFO_CLASS);
    // cng-file-info-mode, -access, -standard, -position, -basic.
    assert_eq!(t.query_file(h, ic::FILE_MODE_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap(), 0x20);
    assert_eq!(t.query_file(h, ic::FILE_ACCESS_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap(), 0x0010_0001);
    assert_eq!(t.query_file(h, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, ic::FILE_POSITION_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, ic::FILE_BASIC_INFORMATION, 40), NtStatus::ACCESS_DENIED);
    let (_, a) = t.cng_open(DEV, acc::FILE_READ_DATA, 0);
    assert_eq!(t.query_file(a, ic::FILE_MODE_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap(), 0, "an asynchronous handle");
    // cng-read: STATUS_END_OF_FILE, the IO_STATUS_BLOCK untouched; cng-write.
    t.m.write_u64(IOSB, u64::MAX).unwrap();
    assert_eq!(t.read(h, 16, None).0, NtStatus::END_OF_FILE);
    assert_eq!(t.m.read_u64(IOSB).unwrap(), u64::MAX, "untouched");
    assert_eq!(t.write(h, b"x", None), NtStatus::ACCESS_DENIED);
    let (_, w) = t.cng_open(DEV, acc::SYNCHRONIZE | acc::FILE_WRITE_DATA, SYNC);
    assert_eq!(t.write(w, b"x", None), NtStatus::NOT_IMPLEMENTED, "not observed");
    // cng-fsctl-rng: every file system control code.
    for code in [ioctl::KSEC_RNG, 0x0009_00C4, 0x0011_C017] {
        let call = RawCall::new(Sysno::NtFsControlFile, &[h.0, 0, 0, 0, IOSB, code as u64, 0, 0, OUTB, 16]);
        t.m.write_u64(IOSB, u64::MAX).unwrap();
        assert_eq!(t.call(call), NtStatus::INVALID_DEVICE_REQUEST, "{code:#x}");
        assert_eq!(t.m.read_u64(IOSB).unwrap(), u64::MAX);
    }
    // cng-object-name, cng-object-type.
    let mut obj = |class: u64| {
        let s = t.call(RawCall::new(Sysno::NtQueryObject, &[h.0, class, BUF, 0x200, OUT]));
        assert_eq!(s, NtStatus::SUCCESS);
        let us = t.buf::<UnicodeString>();
        let (len, at) = (us.length as usize, us.buffer.addr());
        let units: Vec<u16> =
            t.m.read_vec(at, len).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16(&units).unwrap()
    };
    assert_eq!(obj(1), DEV);
    assert_eq!(obj(2), "File");
}

#[test]
fn rng_and_rekey_fill_the_output_and_set_information() {
    let mut t = T::new("cng-rng");
    let h = t.cng();
    for code in [ioctl::KSEC_RNG, ioctl::KSEC_RNG_REKEY] {
        // cng-ioctl out=1 to 4096 (65536 and 1 MiB below).
        for len in [1u64, 16, 48, 64, 256, 4096] {
            assert_eq!(t.ioctl(h, code, len), NtStatus::SUCCESS, "{code:#x} {len}");
            assert_eq!(t.iosb_pair(), (NtStatus::SUCCESS, len));
            assert_eq!(untouched(&t, OUTB + len, 16), 16, "nothing beyond");
            assert!(untouched(&t, OUTB, len as usize) < len as usize, "written");
        }
        // cng-ioctl-a/-b: two requests differ.
        assert_eq!(t.ioctl(h, code, 48), NtStatus::SUCCESS);
        let a = t.m.read_vec(OUTB, 48).unwrap();
        assert_eq!(t.ioctl(h, code, 48), NtStatus::SUCCESS);
        assert_ne!(a, t.m.read_vec(OUTB, 48).unwrap(), "{code:#x}");
    }
    // cng-ioctl out=65536 and out=1048576.
    t.big();
    for len in [0x1_0000u64, 1 << 20] {
        let s = t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 0, BIG, len, len as usize + 32);
        assert_eq!((s, t.iosb_pair()), (NtStatus::SUCCESS, (NtStatus::SUCCESS, len)));
        assert_eq!(untouched(&t, BIG + len, 32), 32);
        let tail = t.m.read_vec(BIG + len - 64, 64).unwrap();
        assert!(tail.iter().any(|&b| b != PAT), "the tail is written");
    }
    // cng-ioctl-input16: the input is ignored; cng-ioctl-input-len-no-buf.
    t.m.write(IN, &[1; 16]).unwrap();
    assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, IN, 16, OUTB, 16, 16), NtStatus::SUCCESS);
    assert_eq!(t.iosb_pair(), (NtStatus::SUCCESS, 16));
    assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 16, OUTB, 16, 16), NtStatus::SUCCESS);
    assert_eq!(t.iosb_pair(), (NtStatus::SUCCESS, 16));
    // cng-ioctl-input-only: no output, an input length: success, 0.
    assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, IN, 16, 0, 0, 0), NtStatus::SUCCESS);
    assert_eq!(t.iosb_pair(), (NtStatus::SUCCESS, 0));
    assert!(t.b.requests().is_empty(), "every request retired");
}

#[test]
fn rng_refusals_leave_the_iosb_and_the_output_untouched() {
    let mut t = T::new("cng-rng-bad");
    let h = t.cng();
    // cng-ioctl out=0 (no input either), cng-ioctl-null-out16.
    for code in [ioctl::KSEC_RNG, ioctl::KSEC_RNG_REKEY] {
        assert_eq!(t.ioctl_full(h, 0, (0, 0), code, 0, 0, OUTB, 0, 16), NtStatus::INVALID_PARAMETER);
        assert!(t.cng_iosb_untouched());
        assert_eq!(untouched(&t, OUTB, 16), 16);
        assert_eq!(t.ioctl_full(h, 0, (0, 0), code, 0, 0, 0, 16, 0), NtStatus::INVALID_PARAMETER);
        assert!(t.cng_iosb_untouched());
    }
    // cng-ioctl-null-iosb: an access violation before the handle.
    let c = RawCall::new(Sysno::NtDeviceIoControlFile, &[h.0, 0, 0, 0, 0, ioctl::KSEC_RNG as u64, 0, 0, OUTB, 16]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtDeviceIoControlFile, &[0x1234, 0, 0, 0, 0, ioctl::KSEC_RNG as u64, 0, 0, OUTB, 16]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION, "before the handle is looked at");
    // cng-ioctl-readonly-out: an output the guest cannot write (unmapped
    // here: VecMemory has no read-only pages), and one past the mapping.
    assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 0, RO, 16, 0), NtStatus::ACCESS_VIOLATION);
    assert!(t.cng_iosb_untouched());
    let s = t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 0, BUF + 0xFFF8, 16, 0);
    assert_eq!(s, NtStatus::ACCESS_VIOLATION);
    assert!(t.cng_iosb_untouched());
    // A wrapping output (decode), an unreadable or oversized input.
    let s = t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 0, u64::MAX - 4, 16, 0);
    assert_eq!(s, NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, RO, 8, OUTB, 16, 16), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, IN, 65, OUTB, 16, 16), NtStatus::INVALID_PARAMETER);
    // Huge lengths: minwine's bound (D575 item 5), before any allocation.
    for len in [(64u64 << 20) + 1, u32::MAX as u64] {
        assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 0, BIG, len, 0), NtStatus::INSUFFICIENT_RESOURCES);
        assert!(t.cng_iosb_untouched());
    }
    assert!(t.b.requests().is_empty());
}

#[test]
fn the_access_bits_and_the_other_ksec_codes() {
    let mut t = T::new("cng-codes");
    let r = t.cng();
    // cng-ioctl-variant: methods 1 to 3 of function 1, the access bits.
    for (code, want) in [
        (0x0039_0005, NtStatus::NOT_SUPPORTED),
        (0x0039_0006, NtStatus::NOT_SUPPORTED),
        (0x0039_0007, NtStatus::NOT_SUPPORTED),
        (0x0039_4004, NtStatus::NOT_SUPPORTED),
        (0x0039_8004, NtStatus::ACCESS_DENIED),
        (0x0039_C004, NtStatus::ACCESS_DENIED),
    ] {
        assert_eq!(t.ioctl(r, code, 16), want, "{code:#x}");
        assert!(t.cng_iosb_untouched());
        assert_eq!(untouched(&t, OUTB, 16), 16);
    }
    // A write-only handle: FILE_READ_ACCESS needs FILE_READ_DATA; the RNG
    // code needs nothing.
    let (_, w) = t.cng_open(DEV, acc::SYNCHRONIZE | acc::FILE_WRITE_DATA, SYNC);
    assert_eq!(t.ioctl(w, 0x0039_4004, 16), NtStatus::ACCESS_DENIED);
    assert_eq!(t.ioctl(w, 0x0039_8004, 16), NtStatus::NOT_SUPPORTED);
    assert_eq!(t.ioctl(w, ioctl::KSEC_RNG, 16), NtStatus::SUCCESS);
    // cng-sweep-*: the refusals, and the METHOD_OUT_DIRECT codes minwine
    // does not compute (Windows succeeds).
    for (code, want) in [
        (0x0039_0000, NtStatus::NOT_SUPPORTED),
        (0x0039_0024, NtStatus::ACCESS_DENIED),
        (0x0039_007E, NtStatus::ACCESS_DENIED),
        (0x0039_0073, NtStatus::INVALID_PARAMETER),
        (0x0039_0084, NtStatus::INVALID_PARAMETER),
        (0x0039_000E, NtStatus::NOT_IMPLEMENTED),
        (0x0039_007A, NtStatus::NOT_IMPLEMENTED),
        (0x0022_0004, NtStatus::NOT_SUPPORTED),
    ] {
        assert_eq!(t.ioctl(r, code, 64), want, "{code:#x}");
        assert!(t.cng_iosb_untouched());
    }
}

#[test]
fn other_handles_get_windows_answers() {
    let mut t = T::new("cng-other");
    let h = t.cng();
    // cng-other-null-handle, -invalid-handle, -current-process, -event.
    assert_eq!(t.ioctl(Handle::NULL, ioctl::KSEC_RNG, 16), NtStatus::INVALID_HANDLE);
    assert_eq!(t.ioctl(Handle(0x0012_3454), ioctl::KSEC_RNG, 16), NtStatus::INVALID_HANDLE);
    assert_eq!(t.ioctl(Handle(u64::MAX - 5), ioctl::KSEC_RNG, 16), NtStatus::INVALID_HANDLE);
    assert_eq!(t.ioctl(Handle::CURRENT_PROCESS, ioctl::KSEC_RNG, 16), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.ioctl(Handle::CURRENT_THREAD, ioctl::KSEC_RNG, 16), NtStatus::OBJECT_TYPE_MISMATCH);
    let e = t.make_event();
    assert_eq!(t.ioctl(e, ioctl::KSEC_RNG, 16), NtStatus::OBJECT_TYPE_MISMATCH);
    // cng-other-null-device: every code.
    let (_, n) = t.cng_open(r"\Device\Null", READ, SYNC);
    for code in [ioctl::KSEC_RNG, 0x0009_0000, 0] {
        assert_eq!(t.ioctl(n, code, 16), NtStatus::INVALID_DEVICE_REQUEST);
        assert!(t.cng_iosb_untouched());
    }
    // cng-other-disk-file, -disk-file-fs-code (and a redirected stdout that
    // is a disk file, cng-other-stdout).
    let f = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    for code in [ioctl::KSEC_RNG, 0x0009_0000] {
        assert_eq!(t.ioctl(f, code, 16), NtStatus::INVALID_PARAMETER);
        assert!(t.cng_iosb_untouched());
    }
    // Not observed: a directory, minwine's std streams.
    let d = t.open(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    assert_eq!(t.ioctl(d, ioctl::KSEC_RNG, 16), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.ioctl(STD_OUTPUT, ioctl::KSEC_RNG, 16), NtStatus::NOT_IMPLEMENTED);
    // A stale handle; a duplicate works as the original.
    let c = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0, 0, 2]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    let dup = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.ioctl(h, ioctl::KSEC_RNG, 16), NtStatus::INVALID_HANDLE, "stale");
    assert_eq!(t.ioctl(dup, ioctl::KSEC_RNG, 16), NtStatus::SUCCESS);
}

#[test]
fn completion_sets_the_event_and_queues_the_apc_even_on_an_asynchronous_handle() {
    let mut t = T::new("cng-notify");
    // cng-async-handle, cng-async-ioctl: status 0 at once, the event set.
    let (s, a) = t.cng_open(DEV, acc::FILE_READ_DATA, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let e = t.make_event();
    let s = t.ioctl_full(a, e.0, (0x7000_1000, 0x55), ioctl::KSEC_RNG, 0, 0, OUTB, 16, 16);
    assert_eq!((s, t.iosb_pair()), (NtStatus::SUCCESS, (NtStatus::SUCCESS, 16)));
    assert!(t.cng_event_set(e));
    let apc = t.b.next_user_apc(&CTX).expect("queued");
    assert_eq!(
        apc,
        threads::UserApc { routine: 0x7000_1000, context: 0x55, argument1: IOSB, argument2: 0 },
        "ApcRoutine(ApcContext, IoStatusBlock, 0)"
    );
    // A refusal sets nothing and queues nothing.
    let e2 = t.make_event();
    let s = t.ioctl_full(a, e2.0, (0x7000_1000, 0x56), ioctl::KSEC_RNG, 0, 0, 0, 16, 0);
    assert_eq!(s, NtStatus::INVALID_PARAMETER);
    assert!(!t.cng_event_set(e2));
    assert!(t.b.next_user_apc(&CTX).is_none());
    // A bad event handle.
    assert_eq!(t.ioctl_full(a, 0x5678, (0, 0), ioctl::KSEC_RNG, 0, 0, OUTB, 16, 16), NtStatus::INVALID_HANDLE);
    assert!(t.b.requests().is_empty());
}

/// A source that fails after `ok` bytes, counting its calls.
#[derive(Debug)]
struct Faulty {
    ok: usize,
    calls: AtomicUsize,
}

impl EntropySource for Faulty {
    fn fill(&self, buf: &mut [u8]) -> std::io::Result<()> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if buf.len() > self.ok {
            return Err(std::io::Error::from_raw_os_error(38));
        }
        buf.fill(0x11);
        Ok(())
    }
}

#[test]
fn an_entropy_failure_is_status_unsuccessful_with_nothing_written() {
    let mut t = T::new("cng-entropy");
    let lines = Capture::default();
    t.b.set_diagnostics(crate::Diagnostics::new(Box::new(lines.clone())));
    let src = Arc::new(Faulty { ok: 0, calls: AtomicUsize::new(0) });
    t.b.set_entropy_source(src.clone());
    let h = t.cng();
    for _ in 0..2 {
        assert_eq!(t.ioctl(h, ioctl::KSEC_RNG, 32), NtStatus::UNSUCCESSFUL);
        assert!(t.cng_iosb_untouched());
        assert_eq!(untouched(&t, OUTB, 48), 48, "no byte reaches the guest");
    }
    let log = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
    assert_eq!(log.lines().count(), 1, "the first failure only: {log}");
    assert!(log.contains("CNG: the host refused random bytes"), "{log}");
    // A failure after some chunks: still no byte and no success (the
    // source fills 64 KiB chunks; this one refuses any).
    t.big();
    let partial = Arc::new(Faulty { ok: 0x8000, calls: AtomicUsize::new(0) });
    t.b.set_entropy_source(partial.clone());
    assert_eq!(t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 0, BIG, 0x2_0000, 64), NtStatus::UNSUCCESSFUL);
    assert_eq!(untouched(&t, BIG, 64), 64);
    assert_eq!(partial.calls.load(Ordering::Relaxed), 1, "stops at the first failed chunk");
    // Small requests within the source's limit succeed with its bytes.
    assert_eq!(t.ioctl(h, ioctl::KSEC_RNG, 16), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(OUTB, 16).unwrap(), vec![0x11; 16]);
    assert!(t.b.requests().is_empty());
}

/// Records the length of each fill.
#[derive(Debug, Default)]
struct Counting(Mutex<Vec<usize>>);

impl EntropySource for Counting {
    fn fill(&self, buf: &mut [u8]) -> std::io::Result<()> {
        self.0.lock().unwrap().push(buf.len());
        buf.fill(0x22);
        Ok(())
    }
}

#[test]
fn large_requests_are_filled_in_64_kib_chunks() {
    let mut t = T::new("cng-chunks");
    let src = Arc::new(Counting::default());
    t.b.set_entropy_source(src.clone());
    t.big();
    let h = t.cng();
    let len = (1u64 << 20) + 5;
    let s = t.ioctl_full(h, 0, (0, 0), ioctl::KSEC_RNG, 0, 0, BIG, len, len as usize + 16);
    assert_eq!((s, t.iosb_pair()), (NtStatus::SUCCESS, (NtStatus::SUCCESS, len)));
    let calls = src.0.lock().unwrap().clone();
    assert_eq!(calls.len(), 17);
    assert!(calls[..16].iter().all(|&n| n == 0x1_0000) && calls[16] == 5);
    assert_eq!(t.m.read_vec(BIG + len - 5, 5).unwrap(), vec![0x22; 5]);
    assert_eq!(untouched(&t, BIG + len, 16), 16);
}
