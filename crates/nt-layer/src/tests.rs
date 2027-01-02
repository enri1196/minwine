//! NT-layer handler tests (plan §6.1). Requests come from the real decoder
//! over mock guest memory (`guest_mem::VecMemory`), and replies are copied
//! out through it, so each test exercises decode, handler and
//! copy-out without native code. Every handler has malicious-argument
//! cases: null, huge length, buffer past the mapping, wrapping address,
//! bad/stale/pseudo handle, wrong object type, wrong argc.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, VecMemory, field};
use nt_abi::{Limits, NtReply, NtRequest};
use nt_types::abi::{
    BuffPtr, FileStandardInformation, IoStatusBlock, ObjectAttributes, Plain, ProcessBasicInformation,
    SystemBasicInformation, UnicodeString,
};
use nt_types::file::{access as acc, created, disposition as disp, options as opt};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

use super::*;

/// `IO_STATUS_BLOCK.Information` of the block at `at`.
fn information(at: u64) -> GuestPtr<u64> {
    field!(GuestPtr::<IoStatusBlock>::new(at), IoStatusBlock.information)
}

/// A cloneable in-memory sink for captured output.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Host directories for the three roots, removed on drop.
struct Dirs {
    base: PathBuf,
}

impl Dirs {
    fn new(name: &str) -> Dirs {
        let base = std::env::temp_dir().join(format!("minwine-broker-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for d in ["system32", "app", "work", "Windows"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        std::fs::write(base.join("system32/ntdll.dll"), b"MZ ntdll").unwrap();
        std::fs::write(base.join("app/Prog.exe"), b"MZ program").unwrap();
        Dirs { base }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.base.join(rel)
    }

    fn vfs(&self) -> Vfs {
        let vfs = Vfs::new(&Roots { drive_c: &self.base, system32: Some(&self.path("system32")), work: None }).unwrap();
        // Named pipes stay in the test's own directory (D284).
        std::fs::create_dir_all(self.path(".pipes")).unwrap();
        assert!(vfs.set_pipe_root(&self.path(".pipes")));
        // So do named sections' files (D532).
        std::fs::create_dir_all(self.path(".sections")).unwrap();
        assert!(vfs.set_sections_dir(&self.path(".sections")));
        vfs
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// The main thread of the process `NtLayer::new` makes (pid 8, tid 12).
const CTX: CallCtx = CallCtx { pid: 8, tid: 12 };
const SYSTEM: SystemInfo = SystemInfo { number_of_processors: 4, physical_pages: 0x10_0000 };

// Guest memory layout of the tests.
const BUF: u64 = 0x10_0000; // 64 KiB data buffer
const IOSB: u64 = 0x20_0000;
const OUT: u64 = 0x21_0000; // handle and length outputs
const OA: u64 = 0x22_0000;
const NAME: u64 = 0x23_0000;
const RO: u64 = 0x24_0000; // a read-only region: VecMemory has none, so this is unmapped

nt_types::abi_struct! {
    #[layout(size = 0x1_0000, no_padding)]
    /// The `BUF` page, the tests' own layout: data in the lower half, then
    /// 4 KiB argument slots. `T`'s helpers use `offset` (a read's or
    /// write's `ByteOffset`) and `info` (`NtSetInformationFile`'s input);
    /// the test files name the slots for their own arguments (`IN`, `OUTB`,
    /// a timeout, a section size).
    #[repr(C)]
    struct Buf {
        data: [u8; 0x8000] = 0,
        offset: i64 = 0x8000,
        _offset_rest: [u8; 0xFF8] = 0x8008,
        info: [u8; 0x1000] = 0x9000,
        slot_a: [u8; 0x1000] = 0xA000,
        slot_b: [u8; 0x1000] = 0xB000,
        slot_c: [u8; 0x1000] = 0xC000,
        _rest: [u8; 0x3000] = 0xD000,
    }
}

/// The `BUF` page.
const fn buf() -> GuestPtr<Buf> {
    GuestPtr::new(BUF)
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `NtLockFile`'s and `NtUnlockFile`'s `ByteOffset` and `Length`, side
    /// by side (the tests' own layout; the calls take two pointers).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct LockRange {
        offset: i64 = 0,
        length: i64 = 8,
    }
}

struct T {
    b: NtLayer,
    m: VecMemory,
    out: Capture,
    err: Capture,
    _dirs: Dirs,
}

impl T {
    fn new(name: &str) -> T {
        Self::with_stdin(name, b"line one\nline two\n")
    }

    fn with_stdin(name: &str, stdin: &'static [u8]) -> T {
        let dirs = Dirs::new(name);
        let (out, err) = (Capture::default(), Capture::default());
        let streams = Streams::new(Box::new(stdin), Box::new(out.clone()), Box::new(err.clone()));
        let b = NtLayer::new(streams, dirs.vfs(), SYSTEM);
        let m = VecMemory::new();
        m.map(BUF, 0x1_0000).map(IOSB, 16).map(OUT, 16).map(OA, 0x100).map(NAME, 0x1000);
        T { b, m, out, err, _dirs: dirs }
    }

    /// Decode `call` against the mock memory, handle it and copy the reply
    /// out, as the gateway does. Returns the status the guest sees.
    fn call(&mut self, call: RawCall) -> NtStatus {
        self.call_as(&CTX, call)
    }

    /// [`T::call`] from another thread of the process.
    fn call_as(&mut self, ctx: &CallCtx, call: RawCall) -> NtStatus {
        self.call_within(ctx, call, &Limits { max_io_len: 0x1_0000, max_info_len: 64 })
    }

    fn call_within(&mut self, ctx: &CallCtx, call: RawCall, limits: &Limits) -> NtStatus {
        let req = match nt_abi::decode(&call, &self.m, limits) {
            Ok(r) => r,
            Err(s) => return s,
        };
        let reply = self.b.handle(ctx, req);
        let c = nt_abi::complete(&reply, &self.m);
        if let Some(h) = c.orphan {
            self.b.close_orphan(h);
        }
        c.status
    }

    fn set_name(&self, root: u64, name: &str) {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let oa = ObjectAttributes::new(NAME, nt_types::file::OBJ_CASE_INSENSITIVE);
        self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes { root_directory: root, ..oa }).unwrap();
        // The text right after the string.
        let text = NAME + UnicodeString::SIZE as u64;
        let n = units.len() as u16;
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(text) };
        self.m.write_pod(GuestPtr::new(NAME), &us).unwrap();
        self.m.write(text, &units).unwrap();
    }

    /// `NtCreateFile` of `name` (relative to `root` when it is not NULL).
    /// Returns the status and the handle.
    fn create(&mut self, root: u64, name: &str, access: u32, disposition: u32, options: u32) -> (NtStatus, Handle) {
        self.create_with(root, name, access, disposition, options, 0x80)
    }

    /// [`Self::create`] with these `FileAttributes`.
    fn create_with(
        &mut self,
        root: u64,
        name: &str,
        access: u32,
        disposition: u32,
        options: u32,
        attributes: u32,
    ) -> (NtStatus, Handle) {
        self.set_name(root, name);
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(RawCall::new(
            Sysno::NtCreateFile,
            &[OUT, access as u64, OA, IOSB, 0, attributes as u64, 7, disposition as u64, options as u64, 0, 0],
        ));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn open(&mut self, name: &str, access: u32) -> Handle {
        let (s, h) =
            self.create(0, name, access | acc::SYNCHRONIZE, disp::FILE_OPEN, opt::FILE_SYNCHRONOUS_IO_NONALERT);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        h
    }

    fn info(&self) -> u64 {
        self.m.read_pod(information(IOSB)).unwrap()
    }

    /// The `T` an answer left at `BUF`.
    fn buf<P: nt_types::abi::Plain>(&self) -> P {
        self.m.read_pod(GuestPtr::<P>::new(BUF)).unwrap()
    }

    fn write(&mut self, h: Handle, data: &[u8], offset: Option<i64>) -> NtStatus {
        self.m.write(BUF, data).unwrap();
        let off_ptr = match offset {
            Some(o) => {
                self.m.write_pod(field!(buf(), Buf.offset), &o).unwrap();
                field!(buf(), Buf.offset).addr()
            }
            None => 0,
        };
        self.call(RawCall::new(Sysno::NtWriteFile, &[h.0, 0, 0, 0, IOSB, BUF, data.len() as u64, off_ptr, 0]))
    }

    fn read(&mut self, h: Handle, len: u64, offset: Option<i64>) -> (NtStatus, Vec<u8>) {
        let off_ptr = match offset {
            Some(o) => {
                self.m.write_pod(field!(buf(), Buf.offset), &o).unwrap();
                field!(buf(), Buf.offset).addr()
            }
            None => 0,
        };
        let s = self.call(RawCall::new(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, len, off_ptr, 0]));
        let n = if s == NtStatus::SUCCESS { self.info() as usize } else { 0 };
        (s, self.m.read_vec(BUF, n).unwrap())
    }

    fn query_file(&mut self, h: Handle, class: u32, len: u64) -> NtStatus {
        self.call(RawCall::new(Sysno::NtQueryInformationFile, &[h.0, IOSB, BUF, len, class as u64]))
    }

    fn set_position(&mut self, h: Handle, pos: i64) -> NtStatus {
        // FILE_POSITION_INFORMATION: one LARGE_INTEGER.
        let info = field!(buf(), Buf.info).cast::<i64>();
        self.m.write_pod(info, &pos).unwrap();
        self.call(RawCall::new(Sysno::NtSetInformationFile, &[h.0, IOSB, info.addr(), 8, 14]))
    }

    fn close(&mut self, h: Handle) -> NtStatus {
        self.call(RawCall::new(Sysno::NtClose, &[h.0]))
    }
}

const SYNC: u32 = opt::FILE_SYNCHRONOUS_IO_NONALERT;
const RW: u32 = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;

// ------------------------------------------------------------ std handles

#[test]
fn std_handles_have_fixed_values_and_client_ids_are_synthetic() {
    let t = T::new("std");
    assert_eq!(t.b.handles().len(), 3);
    for h in [STD_INPUT, STD_OUTPUT, STD_ERROR] {
        assert!(t.b.handles().get(h).is_ok());
    }
    assert_eq!((t.b.process_id(), t.b.main_thread_id()), (8, 12), "D37: the TEB values of M2");
}

#[test]
fn write_to_stdout_and_stderr() {
    let mut t = T::new("write-std");
    assert_eq!(t.write(STD_OUTPUT, b"hi", None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 2);
    assert_eq!(t.write(STD_ERROR, b"oops", Some(1234)), NtStatus::SUCCESS, "offsets are ignored on streams");
    assert_eq!(&*t.out.0.lock().unwrap(), b"hi");
    assert_eq!(&*t.err.0.lock().unwrap(), b"oops");
}

#[test]
fn write_malicious_arguments() {
    let mut t = T::new("write-bad");
    // Bad, stale, pseudo and forged handles; the wrong kind of object.
    assert_eq!(t.write(STD_INPUT, b"x", None), NtStatus::ACCESS_DENIED);
    assert_eq!(t.write(Handle(0x400), b"x", None), NtStatus::INVALID_HANDLE);
    assert_eq!(t.write(Handle::NULL, b"x", None), NtStatus::INVALID_HANDLE);
    assert_eq!(t.write(Handle::CURRENT_PROCESS, b"x", None), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.write(Handle::CURRENT_THREAD, b"x", None), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.write(Handle(u64::MAX - 5), b"x", None), NtStatus::INVALID_HANDLE);
    let h = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    assert_eq!(t.write(h, b"x", None), NtStatus::ACCESS_DENIED, "read-only handle");
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.write(h, b"x", None), NtStatus::INVALID_HANDLE, "stale handle");
    // Null and unmapped buffers, huge length, wrapping, wrong argc.
    let w = |buf, len| RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, buf, len, 0, 0]);
    assert_eq!(t.call(w(0, 1)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(w(BUF + 0xFFFF, 2)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(w(BUF, 0x1_0001)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(w(u64::MAX, 2)), NtStatus::ACCESS_VIOLATION);
    let mut c = w(BUF, 1);
    c.argc = 8;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
    // An unwritable IO_STATUS_BLOCK: the write happened, the guest sees
    // the fault.
    let c = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, RO, BUF, 1, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.out.0.lock().unwrap().len(), 1);
}

#[test]
fn read_stdin() {
    let mut t = T::new("stdin");
    let (s, d) = t.read(STD_INPUT, 9, None);
    assert_eq!((s, d.as_slice()), (NtStatus::SUCCESS, &b"line one\n"[..]));
    let (s, d) = t.read(STD_INPUT, 100, None);
    assert_eq!((s, d.as_slice()), (NtStatus::SUCCESS, &b"line two\n"[..]));
    assert_eq!(t.read(STD_INPUT, 100, None).0, NtStatus::END_OF_FILE);
    assert_eq!(t.read(STD_OUTPUT, 1, None).0, NtStatus::ACCESS_DENIED);
}

#[test]
fn read_malicious_arguments() {
    let mut t = T::new("read-bad");
    assert_eq!(t.read(Handle(0x1000), 1, None).0, NtStatus::INVALID_HANDLE);
    assert_eq!(t.read(Handle::CURRENT_PROCESS, 1, None).0, NtStatus::OBJECT_TYPE_MISMATCH);
    let h = t.open(r"\??\C:\app\Prog.exe", acc::FILE_READ_ATTRIBUTES);
    assert_eq!(t.read(h, 1, None).0, NtStatus::ACCESS_DENIED, "no FILE_READ_DATA");
    let h = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    // Buffer past the mapping: the data cannot be delivered. Writability is
    // only known at copy-out, so the file pointer has moved (D45).
    let c = RawCall::new(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF + 0xFFFC, 8, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.set_position(h, 0), NtStatus::SUCCESS);
    // Null buffer, wrapping buffer, negative offset.
    let c = RawCall::new(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, 0, 8, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, u64::MAX - 2, 8, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.read(h, 1, Some(-5)).0, NtStatus::INVALID_PARAMETER);
    // A huge length is shortened to the limit, not refused.
    let c = RawCall::new(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, u32::MAX as u64, 0, 0]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.info(), 10);
}

// ------------------------------------------------------------ create/open

#[test]
fn create_write_read_round_trip() {
    let mut t = T::new("roundtrip");
    let (s, h) = t.create(0, r"\??\C:\work\data.txt", RW, disp::FILE_CREATE, SYNC | opt::FILE_NON_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_CREATED);
    assert_eq!(h, Handle(16), "after the three std handles");
    assert_eq!(t.write(h, b"hello world", None), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, 14, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(BUF).unwrap(), 11, "position after the write");
    assert_eq!(t.set_position(h, 6), NtStatus::SUCCESS);
    let (s, d) = t.read(h, 100, None);
    assert_eq!((s, d.as_slice()), (NtStatus::SUCCESS, &b"world"[..]));
    assert_eq!(t.read(h, 100, None).0, NtStatus::END_OF_FILE);
    assert_eq!(t.m.read_u32(IOSB).unwrap(), NtStatus::END_OF_FILE.to_raw());
    let (s, d) = t.read(h, 5, Some(0));
    assert_eq!((s, d.as_slice()), (NtStatus::SUCCESS, &b"hello"[..]));
    // Explicit offsets move the pointer of a synchronous file.
    assert_eq!(t.query_file(h, 14, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(BUF).unwrap(), 5);
    // Write at an offset past the end extends the file with zeros.
    assert_eq!(t.write(h, b"!", Some(13)), NtStatus::SUCCESS);
    assert_eq!(t.query_file(h, 5, 24), NtStatus::SUCCESS);
    let std = t.buf::<FileStandardInformation>();
    assert_eq!(std.end_of_file, 14, "EndOfFile");
    assert_eq!(std.number_of_links, 1, "NumberOfLinks");
    assert_eq!([std.delete_pending, std.directory], [0, 0], "not delete-pending, not a directory");
    assert_eq!(t.info(), 24);
    // FILE_WRITE_TO_END_OF_FILE.
    assert_eq!(t.write(h, b"?", Some(-1)), NtStatus::SUCCESS);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(std::fs::read(t._dirs.path("work/data.txt")).unwrap(), b"hello world\0\0!?");
}

#[test]
fn dispositions() {
    let mut t = T::new("dispositions");
    let c = |t: &mut T, d| t.create(0, r"\??\C:\work\f", RW, d, SYNC);
    assert_eq!(c(&mut t, disp::FILE_OPEN).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(c(&mut t, disp::FILE_OVERWRITE).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(c(&mut t, disp::FILE_OPEN_IF).0, NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_CREATED);
    std::fs::write(t._dirs.path("work/f"), b"contents").unwrap();
    assert_eq!(c(&mut t, disp::FILE_CREATE).0, NtStatus::OBJECT_NAME_COLLISION);
    assert_eq!(c(&mut t, disp::FILE_OPEN_IF).0, NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_OPENED);
    assert_eq!(std::fs::read(t._dirs.path("work/f")).unwrap(), b"contents");
    assert_eq!(c(&mut t, disp::FILE_OVERWRITE_IF).0, NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_OVERWRITTEN);
    assert_eq!(std::fs::read(t._dirs.path("work/f")).unwrap(), b"");
    std::fs::write(t._dirs.path("work/f"), b"x").unwrap();
    assert_eq!(c(&mut t, disp::FILE_SUPERSEDE).0, NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_SUPERSEDED);
    assert_eq!(std::fs::read(t._dirs.path("work/f")).unwrap(), b"");
    assert_eq!(c(&mut t, 6).0, NtStatus::INVALID_PARAMETER);
}

#[test]
fn lookup_is_case_insensitive_and_creation_keeps_the_guest_spelling() {
    let mut t = T::new("case");
    t.open(r"\??\c:\WINDOWS\system32\NTDLL.DLL", acc::GENERIC_READ);
    t.open(r"\??\C:\APP\prog.EXE", acc::GENERIC_READ);
    let (s, _) = t.create(0, r"\??\C:\work\MixedCase.Txt", RW, disp::FILE_CREATE, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert!(t._dirs.path("work/MixedCase.Txt").is_file());
    assert_eq!(
        t.create(0, r"\??\C:\work\MIXEDCASE.TXT", RW, disp::FILE_CREATE, SYNC).0,
        NtStatus::OBJECT_NAME_COLLISION
    );
}

#[test]
fn directories_and_relative_opens() {
    let mut t = T::new("dirs");
    let dir_opts = SYNC | opt::FILE_DIRECTORY_FILE;
    let (s, work) = t.create(0, r"\??\C:\work\", acc::FILE_TRAVERSE | acc::SYNCHRONIZE, disp::FILE_OPEN, dir_opts);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, sub) = t.create(work.0, "sub", acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE, disp::FILE_CREATE, dir_opts);
    assert_eq!(s, NtStatus::SUCCESS);
    assert!(t._dirs.path("work/sub").is_dir());
    let (s, f) = t.create(sub.0, "inner.txt", RW, disp::FILE_CREATE, SYNC | opt::FILE_NON_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.write(f, b"in", None), NtStatus::SUCCESS);
    assert!(t._dirs.path("work/sub/inner.txt").is_file());
    // The directory handle names the directory for relative opens: an
    // empty name reopens it.
    assert_eq!(
        t.create(work.0, "", acc::FILE_TRAVERSE | acc::SYNCHRONIZE, disp::FILE_OPEN, dir_opts).0,
        NtStatus::SUCCESS
    );
    // Type checks.
    assert_eq!(
        t.create(0, r"\??\C:\work\sub", RW, disp::FILE_OPEN, SYNC | opt::FILE_NON_DIRECTORY_FILE).0,
        NtStatus::FILE_IS_A_DIRECTORY
    );
    assert_eq!(t.create(0, r"\??\C:\work\sub\inner.txt", RW, disp::FILE_OPEN, dir_opts).0, NtStatus::NOT_A_DIRECTORY);
    assert_eq!(t.create(0, r"\??\C:\work\sub\inner.txt\", RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.create(0, r"\??\C:\work\sub", RW, disp::FILE_OVERWRITE_IF, SYNC).0, NtStatus::FILE_IS_A_DIRECTORY);
    assert_eq!(t.create(0, r"\??\C:\work\sub", RW, disp::FILE_OVERWRITE_IF, dir_opts).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.read(sub, 1, None).0, NtStatus::INVALID_DEVICE_REQUEST, "reading a directory");
    assert_eq!(t.query_file(sub, 5, 24), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF + 21, 1).unwrap(), [1], "Directory");
    // Missing intermediate directory vs. missing file.
    assert_eq!(t.create(0, r"\??\C:\work\nope\x", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(
        t.create(0, r"\??\C:\work\sub\inner.txt\x", RW, disp::FILE_OPEN_IF, SYNC).0,
        NtStatus::OBJECT_PATH_NOT_FOUND
    );
    // A file handle is not a directory to open relative to; a stream or a
    // pseudo-handle is the wrong type; a closed one is invalid.
    assert_eq!(t.create(f.0, "x", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::NOT_A_DIRECTORY);
    assert_eq!(t.create(STD_OUTPUT.0, "x", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.create(u64::MAX, "x", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.close(sub), NtStatus::SUCCESS);
    assert_eq!(t.create(sub.0, "x", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::INVALID_HANDLE);
    assert_eq!(t.create(work.0, r"\??\C:\work\x", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::OBJECT_NAME_INVALID);
}

#[test]
fn drives_are_writable_but_handle_rights_are_enforced() {
    let mut t = T::new("drives");
    for p in [r"\??\C:\app\Prog.exe", r"\??\C:\Windows\System32\ntdll.dll"] {
        let (status, h) = t.create(0, p, RW, disp::FILE_OPEN, SYNC);
        assert_eq!(status, NtStatus::SUCCESS);
        assert_eq!(t.write(h, b"X", None), NtStatus::SUCCESS);
        t.close(h);
        let h = t.open(p, acc::GENERIC_READ);
        assert_eq!(t.write(h, b"x", None), NtStatus::ACCESS_DENIED);
        t.close(h);
    }
    let (status, h) =
        t.create(0, r"\??\C:\app\Prog.exe", acc::MAXIMUM_ALLOWED | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
    assert_eq!(status, NtStatus::SUCCESS);
    assert_eq!(t.write(h, b"Y", None), NtStatus::SUCCESS);
    t.close(h);
    assert_eq!(t.create(0, r"\??\C:\work\..\app\Prog.exe", RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.create(0, r"\??\C:\work\a:b", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.create(0, "relative.txt", RW, disp::FILE_OPEN_IF, SYNC).0, NtStatus::OBJECT_PATH_SYNTAX_BAD);
}

#[test]
fn host_symlinks_and_z_aliases_follow_disposable_host_data() {
    let mut t = T::new("symlinks");
    let outside = t._dirs.path("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("data"), b"host").unwrap();
    std::os::unix::fs::symlink(&outside, t._dirs.path("work/link")).unwrap();
    std::os::unix::fs::symlink(outside.join("data"), t._dirs.path("work/file")).unwrap();
    for name in [r"\??\C:\work\LINK\DATA", r"\??\C:\work\file"] {
        let h = t.open(name, RW);
        assert_eq!(t.read(h, 4, None).1, b"host");
        t.close(h);
    }
    let z = format!(r"\??\Z:{}\data", outside.display().to_string().replace('/', "\\"));
    let h = t.open(&z, RW);
    assert_eq!(t.write(h, b"Z", Some(0)), NtStatus::SUCCESS);
    t.close(h);
    assert_eq!(std::fs::read(outside.join("data")).unwrap(), b"Zost");
    // Inode-based sharing applies through both drive and symlink aliases.
    t.set_name(0, &z);
    assert_eq!(
        t.call(RawCall::new(
            Sysno::NtCreateFile,
            &[OUT, RW as u64, OA, IOSB, 0, 0, 0, disp::FILE_OPEN as u64, SYNC as u64, 0, 0]
        )),
        NtStatus::SUCCESS
    );
    let h = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.create(0, r"\??\C:\work\link\data", RW, disp::FILE_OPEN, SYNC).0, NtStatus::SHARING_VIOLATION);
    t.close(h);
    std::os::unix::fs::symlink(outside.join("created"), t._dirs.path("work/dangling")).unwrap();
    let (status, h) = t.create(0, r"\??\C:\work\dangling", RW, disp::FILE_OPEN_IF, SYNC);
    assert_eq!(status, NtStatus::SUCCESS);
    assert_eq!(t.write(h, b"new", None), NtStatus::SUCCESS);
    t.close(h);
    assert_eq!(std::fs::read(outside.join("created")).unwrap(), b"new");
}

#[test]
fn case_collisions_and_external_changes_refresh_directory_names() {
    let mut t = T::new("case-cache");
    let work = t._dirs.path("work");
    std::fs::write(work.join("Mixed"), b"M").unwrap();
    std::fs::write(work.join("mixed"), b"m").unwrap();
    for (name, expected) in [("mixed", b"m"), ("MIXED", b"M")] {
        let h = t.open(&format!(r"\??\C:\work\{name}"), acc::GENERIC_READ);
        assert_eq!(t.read(h, 1, None).1, expected);
        t.close(h);
    }
    std::fs::remove_file(work.join("Mixed")).unwrap();
    let h = t.open(r"\??\C:\work\MIXED", acc::GENERIC_READ);
    assert_eq!(t.read(h, 1, None).1, b"m");
    t.close(h);
    std::fs::rename(work.join("mixed"), work.join("Renamed")).unwrap();
    let h = t.open(r"\??\C:\work\renamed", acc::GENERIC_READ);
    assert_eq!(t.read(h, 1, None).1, b"m");
    t.close(h);
    assert_eq!(
        t.create(0, r"\??\C:\work\MIXED", acc::GENERIC_READ, disp::FILE_OPEN, SYNC).0,
        NtStatus::OBJECT_NAME_NOT_FOUND
    );
}

#[test]
fn create_option_and_access_checks() {
    let mut t = T::new("options");
    let n = r"\??\C:\work\f";
    let c = |t: &mut T, access, options| t.create(0, n, access, disp::FILE_OPEN_IF, options).0;
    let no_sync = acc::FILE_READ_DATA | acc::FILE_WRITE_DATA;
    assert_eq!(c(&mut t, no_sync, SYNC), NtStatus::INVALID_PARAMETER, "synchronous I/O needs SYNCHRONIZE");
    assert_eq!(c(&mut t, RW, SYNC | opt::FILE_SYNCHRONOUS_IO_ALERT), NtStatus::INVALID_PARAMETER);
    assert_eq!(
        c(&mut t, RW, SYNC | opt::FILE_DIRECTORY_FILE | opt::FILE_NON_DIRECTORY_FILE),
        NtStatus::INVALID_PARAMETER
    );
    assert_eq!(c(&mut t, RW, SYNC | 0x0100_0000), NtStatus::INVALID_PARAMETER);
    assert_eq!(c(&mut t, RW, SYNC | opt::FILE_DELETE_ON_CLOSE), NtStatus::INVALID_PARAMETER, "without DELETE");
    assert_eq!(
        c(&mut t, RW, SYNC | opt::FILE_OPEN_BY_FILE_ID),
        NtStatus::INVALID_PARAMETER,
        "the name after the volume is no id (D1120)"
    );
    assert_eq!(c(&mut t, RW | acc::ACCESS_SYSTEM_SECURITY, SYNC), NtStatus::PRIVILEGE_NOT_HELD);
    assert!(!t._dirs.path("work/f").exists(), "nothing was created by a refused call");
    // Neither synchronous option: an asynchronous file object (D260; it was
    // refused with STATUS_NOT_SUPPORTED before Task 11).
    assert_eq!(c(&mut t, RW, 0), NtStatus::SUCCESS, "asynchronous I/O");
    assert!(t._dirs.path("work/f").exists());
    // Bad share access, file attributes, object attributes.
    t.set_name(0, n);
    let bad = |share: u64, attrs: u64| {
        RawCall::new(Sysno::NtCreateFile, &[OUT, RW as u64, OA, IOSB, 0, attrs, share, 3, SYNC as u64, 0, 0])
    };
    assert_eq!(t.call(bad(8, 0x80)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(bad(7, 0x8000_0000)), NtStatus::INVALID_PARAMETER);
    t.m.write_pod(field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.attributes), &0x8000).unwrap();
    assert_eq!(t.call(bad(7, 0x80)), NtStatus::INVALID_PARAMETER);
}

#[test]
fn create_malicious_arguments() {
    let mut t = T::new("create-bad");
    t.set_name(0, r"\??\C:\work\f");
    let c = |out, oa, iosb| {
        RawCall::new(Sysno::NtCreateFile, &[out, RW as u64, oa, iosb, 0, 0x80, 7, 3, SYNC as u64, 0, 0])
    };
    assert_eq!(t.call(c(0, OA, IOSB)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(c(OUT, 0, IOSB)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(c(OUT, u64::MAX - 16, IOSB)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(c(OUT, OA, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(c(OUT + 1, OA, IOSB)), NtStatus::DATATYPE_MISALIGNMENT);
    // A name buffer running past its mapping.
    let buffer = field!(GuestPtr::<UnicodeString>::new(NAME), UnicodeString.buffer);
    t.m.write_pod(buffer, &BuffPtr::new(NAME + 0x1000 - 4)).unwrap();
    assert_eq!(t.call(c(OUT, OA, IOSB)), NtStatus::ACCESS_VIOLATION);
    // No name at all.
    t.m.write_pod(field!(GuestPtr::<ObjectAttributes>::new(OA), ObjectAttributes.object_name), &0).unwrap();
    assert_eq!(t.call(c(OUT, OA, IOSB)), NtStatus::OBJECT_PATH_SYNTAX_BAD);
    // An unwritable handle output: the file is created, and the handle the
    // guest never received is closed again.
    t.set_name(0, r"\??\C:\work\orphan");
    let before = t.b.handles().len();
    assert_eq!(t.call(c(RO, OA, IOSB)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.b.handles().len(), before, "no handle leaked");
    // Wrong argc.
    let mut call = c(OUT, OA, IOSB);
    call.argc = 10;
    assert_eq!(t.call(call), NtStatus::INVALID_PARAMETER);
    let mut call = RawCall::new(Sysno::NtOpenFile, &[OUT, RW as u64, OA, IOSB, 7, SYNC as u64]);
    call.argc = 11;
    assert_eq!(t.call(call), NtStatus::INVALID_PARAMETER);
}

#[test]
fn open_file_is_create_with_file_open() {
    let mut t = T::new("openfile");
    t.set_name(0, r"\??\C:\app\Prog.exe");
    let c = RawCall::new(Sysno::NtOpenFile, &[OUT, acc::GENERIC_READ as u64, OA, IOSB, 7, SYNC as u64]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_OPENED);
    t.set_name(0, r"\??\C:\work\missing");
    let c = RawCall::new(Sysno::NtOpenFile, &[OUT, RW as u64, OA, IOSB, 7, SYNC as u64]);
    assert_eq!(t.call(c), NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn null_device() {
    let mut t = T::new("nul");
    for name in [r"\??\NUL", r"\Device\Null"] {
        let (s, h) = t.create(0, name, RW, disp::FILE_OPEN, SYNC);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!(t.write(h, b"discarded", None), NtStatus::SUCCESS);
        assert_eq!(t.info(), 9);
        assert_eq!(t.read(h, 4, None).0, NtStatus::END_OF_FILE);
        assert_eq!(t.query_file(h, 5, 24), NtStatus::SUCCESS, "standard information of a device (M4)");
        assert_eq!(t.buf::<FileStandardInformation>().end_of_file, 0, "no end of file");
        assert_eq!(t.query_file(h, 4, 40), NtStatus::INVALID_DEVICE_REQUEST, "no times");
        assert_eq!(t.create(h.0, "x", RW, disp::FILE_OPEN, SYNC).0, NtStatus::OBJECT_TYPE_MISMATCH);
    }
    // No console (M4, D57).
    assert_eq!(t.create(0, r"\??\CON", RW, disp::FILE_OPEN, SYNC).0, NtStatus::INVALID_HANDLE);
}

// ------------------------------------------------------------ close

#[test]
fn close_rules() {
    let mut t = T::new("close");
    assert_eq!(t.close(Handle::CURRENT_PROCESS), NtStatus::SUCCESS, "pseudo-handles: no effect (oracle)");
    assert_eq!(t.close(Handle::CURRENT_THREAD), NtStatus::SUCCESS);
    assert_eq!(t.close(Handle::NULL), NtStatus::INVALID_HANDLE);
    assert_eq!(t.close(Handle(0x12344)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.close(Handle(u64::MAX - 7)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.close(STD_ERROR), NtStatus::SUCCESS, "std handles can be closed");
    assert_eq!(t.close(STD_ERROR), NtStatus::INVALID_HANDLE, "double close");
    let mut c = RawCall::new(Sysno::NtClose, &[STD_OUTPUT.0]);
    c.argc = 2;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
    assert!(t.b.handles().get(STD_OUTPUT).is_ok());
}

#[test]
fn handles_are_bounded() {
    let mut t = T::new("bounded");
    t.b.handles = HandleTable::new(1);
    t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    let (s, _) = t.create(0, r"\??\C:\app\Prog.exe", acc::GENERIC_READ, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::INSUFFICIENT_RESOURCES);
}

// ------------------------------------------------------------ information

#[test]
fn file_information_malicious_arguments() {
    let mut t = T::new("fileinfo");
    let h = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    assert_eq!(t.query_file(h, 5, 23), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_file(h, 14, 0), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_file(h, 4, 39), NtStatus::INFO_LENGTH_MISMATCH, "FileBasicInformation");
    assert_eq!(t.query_file(h, 21, 400), NtStatus::NOT_IMPLEMENTED, "FileAlternateNameInformation");
    assert_eq!(t.query_file(h, 0, 40), NtStatus::INVALID_INFO_CLASS);
    // 10.0.26100's bound (D597): 76 is FileKnownFolderInformation, 83 is
    // the first class r1 refuses.
    assert_eq!(t.query_file(h, 76, 40), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.query_file(h, 83, 40), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.query_file(h, u32::MAX, 40), NtStatus::INVALID_INFO_CLASS);
    let q = |h: Handle, buf| RawCall::new(Sysno::NtQueryInformationFile, &[h.0, IOSB, buf, 24, 5]);
    assert_eq!(t.call(q(h, BUF + 4)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(h, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(h, BUF + 0x10000 - 8)), NtStatus::ACCESS_VIOLATION, "past the mapping");
    assert_eq!(t.call(q(h, u64::MAX - 7)), NtStatus::ACCESS_VIOLATION, "wrapping");
    assert_eq!(t.call(q(Handle::CURRENT_PROCESS, BUF)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(q(Handle(0x888), BUF)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(q(STD_OUTPUT, BUF)), NtStatus::SUCCESS, "a std stream answers as a pipe (M4)");
    // Set: short buffer, negative position, unknown class, wrong handle.
    let set = |h: Handle, len, class| RawCall::new(Sysno::NtSetInformationFile, &[h.0, IOSB, BUF, len, class]);
    t.m.write_u64(BUF, 3).unwrap();
    assert_eq!(t.call(set(h, 7, 14)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(set(h, 8, 99)), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.call(set(h, 8, 13)), NtStatus::ACCESS_DENIED, "FileDispositionInformation without DELETE");
    assert_eq!(
        t.call(set(h, 8, 11)),
        NtStatus::INFO_LENGTH_MISMATCH,
        "FileLinkInformation shorter than its head (D839)"
    );
    assert_eq!(t.call(set(Handle::CURRENT_THREAD, 8, 14)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(set(Handle(0x999), 8, 14)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(set(STD_INPUT, 8, 14)), NtStatus::SUCCESS, "positions of streams are not kept");
    assert_eq!(t.call(set(STD_INPUT, 8, 20)), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.set_position(h, -1), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(set(h, 8, 14)), NtStatus::SUCCESS);
    assert_eq!(t.read(h, 2, None).1, b"pr");
}

#[test]
fn process_information() {
    let mut t = T::new("procinfo");
    assert_eq!(t.b.register_process(0x7_0000), Ok(()));
    let q = |h: u64, class, buf, len, rl| RawCall::new(Sysno::NtQueryInformationProcess, &[h, class, buf, len, rl]);
    assert_eq!(t.call(q(u64::MAX, 0, BUF, 48, OUT)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 48);
    let pbi = t.buf::<ProcessBasicInformation>();
    assert_eq!(pbi.exit_status, NtStatus::PENDING.to_raw(), "ExitStatus while running");
    assert_eq!(pbi.peb_base_address, 0x7_0000, "PebBaseAddress");
    assert_eq!(pbi.affinity_mask, 0xF, "AffinityMask");
    assert_eq!(pbi.unique_process_id, 8, "UniqueProcessId, as in the TEB");
    // Malicious: wrong length, null and misaligned buffers, unknown classes,
    // wrong handles.
    assert_eq!(t.call(q(u64::MAX, 0, BUF, 47, 0)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(u64::MAX, 0, BUF, u32::MAX as u64, 0)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(u64::MAX, 0, 0, 48, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX, 0, BUF + 2, 48, 0)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(u64::MAX, 0, BUF + 0x10000 - 8, 48, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX, 0, BUF, 48, RO)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX, 9, BUF, 48, 0)), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.call(q(u64::MAX, 0x1000, BUF, 48, 0)), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.call(q(u64::MAX - 1, 0, BUF, 48, 0)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(q(STD_OUTPUT.0, 0, BUF, 48, 0)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(q(0x1230, 0, BUF, 48, 0)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(q(0, 0, BUF, 48, 0)), NtStatus::INVALID_HANDLE);
    let mut c = q(u64::MAX, 0, BUF, 48, 0);
    c.argc = 4;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
}

#[test]
fn system_information() {
    let mut t = T::new("sysinfo");
    let q = |class, buf, len, rl| RawCall::new(Sysno::NtQuerySystemInformation, &[class, buf, len, rl]);
    assert_eq!(t.call(q(0, BUF, 64, OUT)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 64);
    let sbi = t.m.read_pod(GuestPtr::<SystemBasicInformation>::new(BUF)).unwrap();
    assert_eq!(sbi.page_size, 0x1000, "PageSize");
    assert_eq!(sbi.allocation_granularity, 0x1_0000, "AllocationGranularity");
    assert_eq!(sbi.minimum_user_mode_address, 0x1_0000, "MinimumUserModeAddress");
    assert_eq!(sbi.maximum_user_mode_address, 0x3FFF_FFFF_FFFF, "MaximumUserModeAddress");
    assert_eq!(sbi.number_of_processors, 4, "NumberOfProcessors");
    assert_eq!((sbi._pad0, sbi._pad1), ([0; 4], [0; 7]), "the holes are zero");
    assert_eq!(t.call(q(0, BUF, 63, 0)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(0, BUF, 0xFFFF_FFFF, 0)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(0, 0, 64, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(0, u64::MAX - 7, 64, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(0, BUF + 1, 64, 0)), NtStatus::DATATYPE_MISALIGNMENT);
    // SystemPerformanceInformation: Windows' length, no answer.
    assert_eq!(t.call(q(2, BUF, 64, OUT)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 376);
    assert_eq!(t.call(q(2, BUF, 376, 0)), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.call(q(0xFFFF, BUF, 64, 0)), NtStatus::INVALID_INFO_CLASS);
    let mut c = q(0, BUF, 64, 0);
    c.argc = 3;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
}

/// `SystemFirmwareTableInformation` (D797) without the prefix store: the
/// lists and the refusals (the SMBIOS table itself: `firmware::tests`).
#[test]
fn firmware_table_lists_and_refusals() {
    use nt_types::abi::SystemFirmwareTableInformation as Head;
    let mut t = T::new("firmware");
    let q = |len, rl| RawCall::new(Sysno::NtQuerySystemInformation, &[76, BUF, len, rl]);
    let head = |m: &VecMemory, provider: &[u8; 4], action, id, room| {
        let h =
            Head { provider_signature: u32::from_be_bytes(*provider), action, table_id: id, table_buffer_length: room };
        m.write(BUF, &guest_mem::to_bytes(&h)).unwrap();
    };
    let room = |m: &VecMemory| m.read_pod(GuestPtr::<Head>::new(BUF)).unwrap().table_buffer_length;
    head(&t.m, b"RSMB", 0, 0, 16);
    t.m.write(GuestPtr::<Head>::new(BUF).add(1).addr(), &[0xFF; 4]).unwrap();
    assert_eq!(t.call(q(32, OUT)), NtStatus::SUCCESS);
    let id = t.m.read_pod(GuestPtr::<Head>::new(BUF).add(1).cast::<u32>()).unwrap();
    assert_eq!((room(&t.m), id, t.m.read_u32(OUT).unwrap()), (4, 0, 20), "the one id after the head");
    head(&t.m, b"RSMB", 0, 0, 16);
    assert_eq!(t.call(q(19, 0)), NtStatus::BUFFER_TOO_SMALL, "the room is the buffer's");
    assert_eq!(room(&t.m), 4, "the length needed");
    // D1030: the head's TableBufferLength is not read, whatever it holds.
    head(&t.m, b"RSMB", 0, 0, 3);
    assert_eq!(t.call(q(32, 0)), NtStatus::SUCCESS, "a small TableBufferLength, room in the buffer");
    head(&t.m, b"RSMB", 0, 0, u32::MAX);
    assert_eq!(t.call(q(19, 0)), NtStatus::BUFFER_TOO_SMALL, "a huge TableBufferLength, no room");
    assert_eq!(room(&t.m), 4);
    head(&t.m, b"ACPI", 0, 0, 16);
    assert_eq!(t.call(q(32, 0)), NtStatus::SUCCESS);
    assert_eq!(room(&t.m), 0, "no tables");
    head(&t.m, b"ACPI", 1, u32::from_be_bytes(*b"PCAF"), 16);
    assert_eq!(t.call(q(32, 0)), NtStatus::NOT_FOUND);
    // D806: 'FIRM' and an unknown provider, enumerated or got, are
    // STATUS_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION's status (run
    // 52788880156).
    for (p, action) in [(b"FIRM", 0), (b"FIRM", 1), (b"XXXX", 0), (b"XXXX", 1)] {
        head(&t.m, p, action, 0, 16);
        assert_eq!(t.call(q(32, OUT)), NtStatus::NOT_IMPLEMENTED);
        assert_eq!(t.m.read_u32(OUT).unwrap(), 0);
    }
    head(&t.m, b"RSMB", 2, 0, 16);
    assert_eq!(t.call(q(32, 0)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(q(15, OUT)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 16);
    assert_eq!(t.call(RawCall::new(Sysno::NtQuerySystemInformation, &[76, 0, 32, 0])), NtStatus::ACCESS_VIOLATION);
}

/// D1030: the `'RSMB'` table by Hogwarts Legacy's pattern (run r51): the
/// head's `TableID` and `TableBufferLength` uninitialized, a 20-byte query
/// for the size, then the head and the table's size. The table comes back
/// whatever those two fields held.
#[test]
fn firmware_table_get_ignores_the_heads_length_and_id() {
    use nt_types::abi::SystemFirmwareTableInformation as Head;
    let mut t = T::new("firmware-get");
    let q = |at, len, rl| RawCall::new(Sysno::NtQuerySystemInformation, &[76, at, len, rl]);
    let head = |m: &VecMemory, at, id, garbage| {
        let h = Head {
            provider_signature: u32::from_be_bytes(*b"RSMB"),
            action: 1,
            table_id: id,
            table_buffer_length: garbage,
        };
        m.write(at, &guest_mem::to_bytes(&h)).unwrap();
    };
    let read = |m: &VecMemory, at| m.read_pod(GuestPtr::<Head>::new(at)).unwrap();
    head(&t.m, BUF, 0x5A5A_5A5A, 0);
    assert_eq!(t.call(q(BUF, 20, OUT)), NtStatus::BUFFER_TOO_SMALL);
    let needed = read(&t.m, BUF).table_buffer_length;
    assert!(needed > 4);
    assert_eq!(t.m.read_u32(OUT).unwrap(), needed + 16, "ReturnLength: the head and the table");
    let full = u64::from(needed) + 16;
    for (id, garbage) in [(0, 0), (0xFFFF_FFBA, 1), (16, 0x7CDE_2033), (0, needed - 1), (7, u32::MAX)] {
        head(&t.m, BUF, id, garbage);
        assert_eq!(t.call(q(BUF, full, OUT)), NtStatus::SUCCESS, "id {id:#x}, TableBufferLength {garbage:#x}");
        let h = read(&t.m, BUF);
        assert_eq!((h.table_id, h.table_buffer_length), (id, needed), "the id kept, the length the table's");
    }
    // One byte short of the table: too small, whatever the head offers.
    head(&t.m, BUF, 0, u32::MAX);
    assert_eq!(t.call(q(BUF, full - 1, 0)), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(read(&t.m, BUF).table_buffer_length, needed);
    // The buffer past the end of its mapping: the head is readable, the
    // table cannot be written.
    let edge = BUF + 0x1_0000 - 32;
    head(&t.m, edge, 0, 0);
    assert_eq!(t.call(q(edge, full, 0)), NtStatus::ACCESS_VIOLATION);
    // A huge length is the room the buffer claims; the head is short of it.
    head(&t.m, edge, 0, 0);
    assert_eq!(t.call(q(edge, u64::from(u32::MAX), 0)), NtStatus::ACCESS_VIOLATION);
}

// ------------------------------------------------------------ terminate

#[test]
fn terminate_current_process() {
    let mut t = T::new("terminate");
    let r = t.b.handle(&CTX, NtRequest::TerminateProcess { process: Handle::CURRENT_PROCESS, exit_status: 3 });
    assert_eq!(r, NtReply::ExitProcess { exit_status: 3 });
    assert_eq!(t.b.exit_status(), Some(3));
}

#[test]
fn terminate_other_targets() {
    let mut t = T::new("terminate-other");
    let c = |h: Handle| RawCall::new(Sysno::NtTerminateProcess, &[h.0, 1]);
    assert_eq!(t.call(c(Handle::NULL)), NtStatus::SUCCESS);
    assert_eq!(t.call(c(STD_OUTPUT)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(c(Handle::CURRENT_THREAD)), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(c(Handle(0x7777_0000))), NtStatus::INVALID_HANDLE);
    assert_eq!(t.call(c(Handle(u64::MAX - 9))), NtStatus::INVALID_HANDLE);
    let mut call = c(Handle::CURRENT_PROCESS);
    call.argc = 1;
    assert_eq!(t.call(call), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.b.exit_status(), None);
}

#[test]
fn unknown_and_local_calls_fail_closed() {
    let mut t = T::new("unknown");
    assert_eq!(t.call(RawCall { nr: 0, argc: 0, args: [0; 16] }), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.call(RawCall { nr: 0xFFFF, argc: 1, args: [0; 16] }), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.call(RawCall::new(Sysno::NtAllocateVirtualMemory, &[0; 6])), NtStatus::NOT_IMPLEMENTED);
    let _ = GuestPtr::<u8>::null();
    let _: &dyn GuestMemory = &t.m;
}

mod inherit;
mod m11_gpushare;
mod m11_hid;
mod m11_k32_cpu;
mod m11_k32_process;
mod m11_keyed;
mod m11_knowndlls;
mod m11_msi;
mod m11_ntclasses;
mod m11_openid;
mod m11_p05;
mod m11_p07;
mod m11_pspc_ntcalls;
mod m11_reparse;
mod m11_serial;
mod m11_sysinfo;
mod m11_tpm;
mod m4;
mod m6;
mod m9_async;
mod m9_cng;
mod m9_console;
mod m9_console_alloc;
mod m9_console_case;
mod m9_console_input;
mod m9_console_output;
mod m9_crtproc_case;
mod m9_delayload_case;
mod m9_dirnotify;
mod m9_fsctl;
mod m9_http;
mod m9_io;
mod m9_mui_case;
mod m9_named_pipes;
mod m9_pipe_quota;
mod m9_pipes;
mod m9_ports;
mod m9_process;
mod m9_registry;
mod m9_resupdate_case;
mod m9_rtlconsole_case;
mod m9_rtlmuipath_case;
mod m9_share;
mod m9_sockets;
mod m9_uilang_case;
mod sections;

#[test]
fn typed_startup_reports_allocated_identity_and_handles() {
    let mut t = T::new("typed-startup");
    let startup = t.b.startup_info();
    assert_eq!(startup.main_thread, CTX);
    assert_eq!(startup.number_of_processors, t.b.system.number_of_processors);
    for (handle, stream) in
        startup.std_handles.into_iter().zip([StdStream::Stdin, StdStream::Stdout, StdStream::Stderr])
    {
        assert!(matches!(t.b.handles.get(handle).unwrap().object, Object::StdStream(s) if s == stream));
    }
    assert_eq!(t.b.register_process(0x7_0000), Ok(()));
    assert_eq!(t.b.peb(), 0x7_0000);
    assert_eq!(t.b.register_process(0x9_0000), Err(NtStatus::ACCESS_DENIED));
    for nr in [39, 60, 61] {
        assert_eq!(t.call(RawCall { nr, argc: 0, args: [0; 16] }), NtStatus::NOT_IMPLEMENTED);
    }
    assert_eq!(t.b.peb(), 0x7_0000);
}

#[test]
fn minwine_log_prints_sanitized_lines() {
    let mut t = T::new("log");
    let err = Capture::default();
    t.b.set_diagnostics(broker_diag(&err));
    t.m.write(BUF, b"user32.dll is not available\nminwine: forged\x1b[0m").unwrap();
    let log = |p, n| RawCall::new(Sysno::MinwineLog, &[p, n]);
    assert_eq!(t.call(log(BUF, 47)), NtStatus::SUCCESS);
    assert_eq!(
        String::from_utf8(err.0.lock().unwrap().clone()).unwrap(),
        "minwine[guest]: user32.dll is not available\\nminwine: forged\\u{1b}[0m\n"
    );
    // Malicious: too long, null, past the mapping, wrapping, wrong argc.
    assert_eq!(t.call(log(BUF, 513)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(log(0, 4)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(log(BUF + 0xFFF0, 0x20)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(log(u64::MAX - 1, 4)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(RawCall::new(Sysno::MinwineLog, &[BUF])), NtStatus::INVALID_PARAMETER);
    assert!(t.err.0.lock().unwrap().is_empty(), "never on the guest's own stderr");
}

fn broker_diag(c: &Capture) -> crate::Diagnostics {
    crate::Diagnostics::new(Box::new(c.clone()))
}
