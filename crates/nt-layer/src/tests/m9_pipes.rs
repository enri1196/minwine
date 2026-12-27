//! M9 Task 15 step 1 (D282): anonymous pipes through the decoder over
//! `VecMemory`: `NtCreateNamedPipeFile` relative to `\Device\NamedPipe\`,
//! the client open, reads and writes with the observed statuses, the pipe
//! information classes, the nonblocking mode, `FSCTL_PIPE_PEEK`, and every
//! argument and object check the handlers make.

use std::sync::Mutex as StdMutex;

use nt_types::abi::{FilePipeInformation, FilePipePeekBuffer, Plain};
use nt_types::file::{info_class as ic, pipe};

use super::*;
use crate::pending::{AsyncJob, CancelTicket, CopyFault, CopyOut, Executor};

pub(super) const TIMEOUT: u64 = BUF + 0xA000;
pub(super) const PEEK: u64 = BUF + 0xB000;
pub(super) const READ_END: u32 = acc::GENERIC_READ | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE;
pub(super) const WRITE_END: u32 = acc::GENERIC_WRITE | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE;
pub(super) const SHARE: u64 = 3;

/// The parameters of one `NtCreateNamedPipeFile`.
#[derive(Clone, Copy)]
pub(super) struct Create {
    pub(super) access: u32,
    pub(super) disposition: u32,
    pub(super) options: u32,
    pub(super) pipe_type: u32,
    pub(super) read_mode: u32,
    pub(super) completion: u32,
    pub(super) max_instances: u32,
    pub(super) quota: u32,
}

impl Default for Create {
    fn default() -> Self {
        Create {
            access: READ_END,
            disposition: disp::FILE_CREATE,
            options: SYNC,
            pipe_type: 0,
            read_mode: 0,
            completion: 0,
            max_instances: 1,
            // CreatePipe's nSize 0 (D283: kernelbase makes it 4096).
            quota: 4096,
        }
    }
}

impl T {
    pub(super) fn pipe_root(&mut self) -> Handle {
        let (s, h) = self.create(0, r"\Device\NamedPipe\", acc::GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }

    pub(super) fn create_pipe(&mut self, root: u64, name: &str, c: Create) -> (NtStatus, Handle) {
        self.set_name(root, name);
        self.m.write_u64(OUT, 0).unwrap();
        self.m.write_u64(TIMEOUT, (-1_200_000_000i64) as u64).unwrap();
        let s = self.call(RawCall::new(
            Sysno::NtCreateNamedPipeFile,
            &[
                OUT,
                c.access as u64,
                OA,
                IOSB,
                SHARE,
                c.disposition as u64,
                c.options as u64,
                c.pipe_type as u64,
                c.read_mode as u64,
                c.completion as u64,
                c.max_instances as u64,
                c.quota as u64,
                c.quota as u64,
                TIMEOUT,
            ],
        ));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    pub(super) fn open_client(&mut self, server: Handle, access: u32, options: u32) -> (NtStatus, Handle) {
        self.set_name(server.0, "");
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(RawCall::new(
            Sysno::NtOpenFile,
            &[OUT, access as u64, OA, IOSB, SHARE, (options | opt::FILE_NON_DIRECTORY_FILE) as u64],
        ));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// `CreatePipe`'s sequence: (read end, write end).
    pub(super) fn anon(&mut self, c: Create) -> (Handle, Handle) {
        let root = self.pipe_root();
        let (s, r) = self.create_pipe(root.0, "", c);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!(self.info(), created::FILE_CREATED);
        let (s, w) = self.open_client(r, WRITE_END, c.options);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!(self.info(), created::FILE_OPENED);
        assert_eq!(self.close(root), NtStatus::SUCCESS);
        (r, w)
    }

    /// The first `n` `ULONG`s at `BUF`.
    pub(super) fn words(&self, n: usize) -> Vec<u32> {
        (0..n).map(|i| self.m.read_pod(GuestPtr::<u32>::new(BUF).add(i)).unwrap()).collect()
    }

    /// The `FILE_PIPE_PEEK_BUFFER` at `PEEK`.
    pub(super) fn peeked(&self) -> FilePipePeekBuffer {
        self.m.read_pod(GuestPtr::new(PEEK)).unwrap()
    }

    pub(super) fn set_pipe(&mut self, h: Handle, read_mode: u32, completion: u32, len: u64) -> NtStatus {
        let info = FilePipeInformation { read_mode, completion_mode: completion };
        self.m.write_pod(GuestPtr::new(BUF + 0x9000), &info).unwrap();
        self.call(RawCall::new(
            Sysno::NtSetInformationFile,
            &[h.0, IOSB, BUF + 0x9000, len, ic::FILE_PIPE_INFORMATION as u64],
        ))
    }

    pub(super) fn peek(&mut self, h: Handle, len: u64) -> NtStatus {
        self.call(RawCall::new(
            Sysno::NtFsControlFile,
            &[h.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_PEEK as u64, 0, 0, PEEK, len],
        ))
    }

    fn pdup(&mut self, src: Handle, access: u32, attrs: u32, options: u32) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let c = RawCall::new(
            Sysno::NtDuplicateObject,
            &[u64::MAX, src.0, u64::MAX, OUT, access as u64, attrs as u64, options as u64],
        );
        let s = self.call(c);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    pub(super) fn mark_iosb(&self) {
        self.m.write_u32(IOSB, 0x1234).unwrap();
        self.m.write_pod(information(IOSB), &0x5678).unwrap();
    }

    fn iosb_untouched(&self) -> bool {
        self.m.read_u32(IOSB).unwrap() == 0x1234 && self.m.read_pod(information(IOSB)).unwrap() == 0x5678
    }
}

#[test]
fn createpipe_s_sequence_moves_bytes_and_ends_with_the_observed_statuses() {
    let mut t = T::new("pipe-basic");
    let (r, w) = t.anon(Create::default());
    assert_eq!(t.write(w, b"hello", None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 5);
    // A read returns what is queued (observed: 100 asked, 5 read).
    let (s, data) = t.read(r, 100, None);
    assert_eq!((s, data.as_slice()), (NtStatus::SUCCESS, &b"hello"[..]));
    // Offsets mean nothing on a pipe.
    assert_eq!(t.write(w, b"ab", Some(12345)), NtStatus::SUCCESS);
    assert_eq!(t.read(r, 2, Some(999)), (NtStatus::SUCCESS, b"ab".to_vec()));
    // A zero-length write with a reader succeeds with 0.
    assert_eq!(t.write(w, b"", None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0);
    // Buffered bytes first, then the end of file: STATUS_PIPE_BROKEN, with
    // the IOSB not written.
    assert_eq!(t.write(w, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.close(w), NtStatus::SUCCESS);
    assert_eq!(t.read(r, 10, None), (NtStatus::SUCCESS, b"abc".to_vec()));
    t.mark_iosb();
    assert_eq!(t.read(r, 10, None).0, NtStatus::PIPE_BROKEN);
    assert!(t.iosb_untouched());
    assert_eq!(t.read(r, 0, None).0, NtStatus::PIPE_BROKEN, "zero length too");
    assert_eq!(t.close(r), NtStatus::SUCCESS);

    // A write whose reader has closed: STATUS_PIPE_CLOSING (232), for zero
    // length too, and with bytes still queued.
    let (r, w) = t.anon(Create::default());
    assert_eq!(t.write(w, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.close(r), NtStatus::SUCCESS);
    t.mark_iosb();
    assert_eq!(t.write(w, b"x", None), NtStatus::PIPE_CLOSING);
    assert!(t.iosb_untouched());
    assert_eq!(t.write(w, b"", None), NtStatus::PIPE_CLOSING);
    assert_eq!(rtl::error::dos_error(NtStatus::PIPE_CLOSING.to_raw()), 232);
    assert_eq!(rtl::error::dos_error(NtStatus::PIPE_EMPTY.to_raw()), 232);
    assert_eq!(rtl::error::dos_error(NtStatus::PIPE_BROKEN.to_raw()), 109);
}

#[test]
fn the_wrong_direction_and_the_wrong_object_are_refused() {
    let mut t = T::new("pipe-direction");
    let (r, w) = t.anon(Create::default());
    assert_eq!(t.write(r, b"x", None), NtStatus::ACCESS_DENIED);
    assert_eq!(t.read(w, 1, None).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.peek(w, 32), NtStatus::ACCESS_DENIED, "observed: 5 on the write end");
    // An event is no pipe; a file is not one either.
    let ev = {
        let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F0003, 0, 0, 0]);
        assert_eq!(t.call(c), NtStatus::SUCCESS);
        Handle(t.m.read_u64(OUT).unwrap())
    };
    assert_eq!(t.query_file(ev, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.peek(ev, 32), NtStatus::OBJECT_TYPE_MISMATCH);
    std::fs::write(t._dirs.path("work/f.txt"), b"x").unwrap();
    let f = t.open(r"\??\C:\work\f.txt", acc::GENERIC_READ | acc::GENERIC_WRITE);
    assert_eq!(t.query_file(f, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::INVALID_PARAMETER, "observed");
    assert_eq!(t.query_file(f, ic::FILE_PIPE_INFORMATION, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_pipe(f, 0, 1, 8), NtStatus::INVALID_PARAMETER, "observed: 87");
    assert_eq!(t.peek(f, 32), NtStatus::INVALID_DEVICE_REQUEST, "observed: 1");
    // Stale, bad and pseudo handles.
    assert_eq!(t.close(w), NtStatus::SUCCESS);
    assert_eq!(t.peek(w, 32), NtStatus::INVALID_HANDLE);
    assert_eq!(t.query_file(w, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::INVALID_HANDLE);
    assert_eq!(t.write(w, b"x", None), NtStatus::INVALID_HANDLE);
    assert_eq!(t.peek(Handle(0x7FF0), 32), NtStatus::INVALID_HANDLE);
    assert_eq!(t.peek(Handle::CURRENT_PROCESS, 32), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(
        t.query_file(Handle::CURRENT_THREAD, ic::FILE_PIPE_LOCAL_INFORMATION, 40),
        NtStatus::OBJECT_TYPE_MISMATCH
    );
    // A pipe end is no section backing, and has no byte ranges.
    let c = RawCall::new(Sysno::NtCreateSection, &[OUT, 0xF001F, 0, 0, 4, 0x0800_0000, r.0]);
    assert_eq!(t.call(c), NtStatus::INVALID_FILE_FOR_SECTION);
    let range = field!(buf(), Buf.info).cast::<LockRange>();
    t.m.write_pod(range, &LockRange { offset: 0, length: 1 }).unwrap();
    let (o, l) = (field!(range, LockRange.offset).addr(), field!(range, LockRange.length).addr());
    let c = RawCall::new(Sysno::NtLockFile, &[r.0, 0, 0, 0, IOSB, o, l, 0, 1, 1]);
    assert_eq!(t.call(c), NtStatus::INVALID_DEVICE_REQUEST);
}

#[test]
fn create_arguments_are_checked_and_named_pipes_are_not_yet() {
    let mut t = T::new("pipe-create-args");
    let root = t.pipe_root();
    let bad = |t: &mut T, c: Create| t.create_pipe(root.0, "", c).0;
    let d = Create::default();
    // Observed (D283): FILE_OPEN finds no anonymous instance, FILE_OPEN_IF
    // creates one, other dispositions are invalid.
    assert_eq!(bad(&mut t, Create { disposition: disp::FILE_OPEN, ..d }), NtStatus::OBJECT_NAME_NOT_FOUND);
    assert_eq!(bad(&mut t, Create { disposition: disp::FILE_OPEN_IF, ..d }), NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_CREATED);
    assert_eq!(bad(&mut t, Create { disposition: disp::FILE_OVERWRITE_IF, ..d }), NtStatus::INVALID_PARAMETER);
    assert_eq!(bad(&mut t, Create { max_instances: 0, ..d }), NtStatus::INVALID_PARAMETER);
    assert_eq!(bad(&mut t, Create { max_instances: 255, ..d }), NtStatus::INVALID_PARAMETER);
    assert_eq!(bad(&mut t, Create { pipe_type: 2, ..d }), NtStatus::INVALID_PARAMETER);
    assert_eq!(bad(&mut t, Create { read_mode: 1, ..d }), NtStatus::INVALID_PARAMETER, "message read, byte type");
    assert_eq!(bad(&mut t, Create { completion: 2, ..d }), NtStatus::INVALID_PARAMETER);
    assert_eq!(bad(&mut t, Create { options: opt::FILE_DIRECTORY_FILE, ..d }), NtStatus::INVALID_PARAMETER);
    assert_eq!(bad(&mut t, Create { options: opt::FILE_DELETE_ON_CLOSE, ..d }), NtStatus::INVALID_PARAMETER);
    let both = opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT;
    assert_eq!(bad(&mut t, Create { options: both, ..d }), NtStatus::INVALID_PARAMETER);
    assert_eq!(bad(&mut t, Create { access: acc::FILE_READ_DATA, ..d }), NtStatus::INVALID_PARAMETER, "SYNCHRONIZE");
    // Anonymous message and duplex instances stay refused (D283, D284).
    assert_eq!(bad(&mut t, Create { pipe_type: 1, read_mode: 1, ..d }), NtStatus::NOT_SUPPORTED);
    assert_eq!(bad(&mut t, Create { access: RW, ..d }), NtStatus::NOT_SUPPORTED);
    // Named pipes (D284): a name relative to the root, an absolute path to
    // the same name (FILE_CREATE: the first instance only), a root that is
    // not the pipe file system's.
    assert_eq!(t.create_pipe(root.0, "foo", d).0, NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_CREATED);
    assert_eq!(t.create_pipe(0, r"\Device\NamedPipe\FOO", d).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.create_pipe(0, r"\Device\NamedPipe\", d).0, NtStatus::OBJECT_NAME_INVALID, "observed");
    let dir = t.open(r"\??\C:\work", acc::GENERIC_READ);
    assert_eq!(t.create_pipe(dir.0, "", d).0, NtStatus::NOT_IMPLEMENTED);
    // Bad, stale and pseudo roots.
    assert_eq!(t.create_pipe(0x7FF0, "", d).0, NtStatus::INVALID_HANDLE);
    assert_eq!(t.create_pipe(Handle::CURRENT_PROCESS.0, "", d).0, NtStatus::OBJECT_TYPE_MISMATCH);
    // Bad pointers: the handle out, the IOSB, the attributes, the timeout.
    t.set_name(root.0, "");
    let args = |out: u64, oa: u64, iosb: u64, timeout: u64| {
        RawCall::new(
            Sysno::NtCreateNamedPipeFile,
            &[out, READ_END as u64, oa, iosb, SHARE, 2, SYNC as u64, 0, 0, 0, 1, 0, 0, timeout],
        )
    };
    assert_eq!(t.call(args(0, OA, IOSB, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(args(OUT, 0, IOSB, 0)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(args(OUT, OA, 0, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(args(OUT, OA, IOSB, RO)), NtStatus::ACCESS_VIOLATION);
    // A NULL default timeout is invalid (observed, D283).
    assert_eq!(t.call(args(OUT, OA, IOSB, 0)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(args(OUT, RO, IOSB, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(args(OUT + 1, OA, IOSB, TIMEOUT)), NtStatus::DATATYPE_MISALIGNMENT);
    // An unwritable handle output: the end is made and closed again.
    let before = t.b.handles().len();
    assert_eq!(t.call(args(RO, OA, IOSB, TIMEOUT)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.b.handles().len(), before, "no handle leaked");
    let before = t.b.handles().len();
    assert_eq!(t.call(args(OUT, OA, IOSB, TIMEOUT)), NtStatus::SUCCESS);
    assert_eq!(t.b.handles().len(), before + 1);
    // Share access 0 is invalid (observed, D283).
    let c = RawCall::new(
        Sysno::NtCreateNamedPipeFile,
        &[OUT, READ_END as u64, OA, IOSB, 0, 2, SYNC as u64, 0, 0, 0, 1, 0, 0, TIMEOUT],
    );
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
    // A huge argc is refused by the decoder.
    let mut c = args(OUT, OA, IOSB, TIMEOUT);
    c.argc = 13;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
}

#[test]
fn the_client_open_takes_the_other_end_once() {
    let mut t = T::new("pipe-client");
    let root = t.pipe_root();
    let (s, r) = t.create_pipe(root.0, "", Create::default());
    assert_eq!(s, NtStatus::SUCCESS);
    // Listening until the client opens (observed, D283).
    assert_eq!(t.query_file(r, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.words(10)[8], pipe::LISTENING_STATE);
    // Asking the client for the server's direction needs a duplex instance;
    // the refusal leaves the client end for a later open.
    assert_eq!(t.open_client(r, READ_END, SYNC).0, NtStatus::NOT_SUPPORTED);
    // A disposition that creates is refused.
    t.set_name(r.0, "");
    let c = RawCall::new(Sysno::NtCreateFile, &[OUT, WRITE_END as u64, OA, IOSB, 0, 0x80, SHARE, 2, SYNC as u64, 0, 0]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
    let (s, w) = t.open_client(r, WRITE_END, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.open_client(r, WRITE_END, SYNC).0, NtStatus::PIPE_NOT_AVAILABLE, "a second client");
    assert_eq!(t.open_client(w, WRITE_END, SYNC).0, NtStatus::PIPE_NOT_AVAILABLE, "relative to the client");
    // A name relative to a pipe end is no directory; relative to the root it
    // is a named pipe, here one that does not exist (D284).
    let (s, _) = t.create(r.0, "x", WRITE_END, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::NOT_A_DIRECTORY);
    let (s, _) = t.create(root.0, "x", WRITE_END, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
    // The server writes when it asks only to write: the client then reads.
    let (s, sw) = t.create_pipe(root.0, "", Create { access: WRITE_END, ..Create::default() });
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, cr) = t.open_client(sw, READ_END, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.write(sw, b"out", None), NtStatus::SUCCESS);
    assert_eq!(t.read(cr, 8, None), (NtStatus::SUCCESS, b"out".to_vec()));
    // A server whose client never opened: its close drops both.
    let (s, lone) = t.create_pipe(root.0, "", Create::default());
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.close(lone), NtStatus::SUCCESS);
}

#[test]
fn the_pipe_root_is_a_named_pipe_device_with_no_data() {
    let mut t = T::new("pipe-root");
    let root = t.pipe_root();
    let (s, root2) = t.create(0, r"\Device\NamedPipe", acc::GENERIC_WRITE | acc::SYNCHRONIZE, disp::FILE_OPEN, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.read(root, 4, Some(0)).0, NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.write(root2, b"x", Some(0)), NtStatus::INVALID_DEVICE_REQUEST);
    let c = RawCall::new(Sysno::NtQueryVolumeInformationFile, &[root.0, IOSB, BUF, 8, 4]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap(), nt_types::file::device::NAMED_PIPE);
    assert_eq!(t.query_file(root, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::INVALID_PARAMETER);
    // A named pipe with no instance is not found (observed, D284).
    let (s, _) = t.create(0, r"\Device\NamedPipe\x", WRITE_END, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
    let (s, _) = t.create(0, r"\??\pipe\x", WRITE_END, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn the_information_classes_answer_as_observed() {
    let mut t = T::new("pipe-info");
    let (r, w) = t.anon(Create::default());
    // FilePipeLocalInformation, read end (server) then write end (client).
    assert_eq!(t.query_file(r, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.info(), 40);
    assert_eq!(t.words(10), [0, 2, 1, 1, 4096, 0, 4096, 4096, 3, 1]);
    assert_eq!(t.query_file(w, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.words(10), [0, 2, 1, 1, 4096, 0, 4096, 4096, 3, 0]);
    assert_eq!(t.write(w, b"hello", None), NtStatus::SUCCESS);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!((t.words(10)[5], t.words(10)[7]), (5, 4096), "observed after five bytes");
    assert_eq!(t.query_file(w, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!((t.words(10)[5], t.words(10)[7]), (0, 4091));
    assert_eq!(t.query_file(r, ic::FILE_PIPE_LOCAL_INFORMATION, 39), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_REMOTE_INFORMATION, 16), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_INFORMATION, 7), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.words(2), [0, 0]);
    // The other classes (observed).
    assert_eq!(t.query_file(r, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    assert_eq!(t.words(6), [8192, 0, 5, 0, 1, 1], "allocation, end of file, links, delete pending");
    assert_eq!(t.query_file(r, ic::FILE_NAME_INFORMATION, 256), NtStatus::SUCCESS);
    assert_eq!((t.info(), t.words(1)[0]), (4, 0), "no name");
    assert_eq!(t.query_file(r, ic::FILE_MODE_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.words(1), [SYNC]);
    assert_eq!(t.query_file(w, ic::FILE_ACCESS_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.words(1), [0x120196], "observed write-end access");
    assert_eq!(t.query_file(r, ic::FILE_ACCESS_INFORMATION, 4), NtStatus::SUCCESS);
    assert_eq!(t.words(1), [0x120189], "observed read-end access");
    assert_eq!(t.query_file(r, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.words(10), [0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0]);
    assert_eq!(t.query_file(r, ic::FILE_POSITION_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.query_file(r, ic::FILE_LINK_INFORMATION, 8), NtStatus::INVALID_INFO_CLASS, "observed: class 11");
    // One id for both ends of an instance (observed, D283), another for
    // another instance.
    assert_eq!(t.query_file(r, ic::FILE_INTERNAL_INFORMATION, 8), NtStatus::SUCCESS);
    let id = t.m.read_u64(BUF).unwrap();
    assert_eq!(t.query_file(w, ic::FILE_INTERNAL_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(BUF).unwrap(), id);
    assert_eq!(t.query_file(r, ic::FILE_ALL_INFORMATION, 120), NtStatus::NOT_IMPLEMENTED);
    let c = RawCall::new(Sysno::NtQueryVolumeInformationFile, &[w.0, IOSB, BUF, 8, 4]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(BUF).unwrap(), nt_types::file::device::NAMED_PIPE, "GetFileType: FILE_TYPE_PIPE");
    let c = RawCall::new(Sysno::NtQueryVolumeInformationFile, &[w.0, IOSB, BUF, 64, 1]);
    assert_eq!(t.call(c), NtStatus::INVALID_DEVICE_REQUEST);
    // Times, names and dispositions are not implemented on a pipe end.
    t.m.write(BUF + 0x9000, &[1]).unwrap();
    let c = RawCall::new(Sysno::NtSetInformationFile, &[w.0, IOSB, BUF + 0x9000, 1, 13]);
    assert_eq!(t.call(c), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.set_position(w, 5), NtStatus::SUCCESS, "a position is ignored");
    // The closing state once the other end is gone.
    assert_eq!(t.close(w), NtStatus::SUCCESS);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.words(10)[8], pipe::CLOSING_STATE);
    // Quotas are reported as asked, 0 included (observed, D283).
    let (r2, _w2) = t.anon(Create { quota: 10000, ..Create::default() });
    assert_eq!(t.query_file(r2, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!((t.words(10)[4], t.words(10)[6]), (10000, 10000));
    assert_eq!(t.query_file(r2, ic::FILE_INTERNAL_INFORMATION, 8), NtStatus::SUCCESS);
    assert_ne!(t.m.read_u64(BUF).unwrap(), id, "another instance");
    let (r0, w0) = t.anon(Create { quota: 0, ..Create::default() });
    assert_eq!(t.query_file(r0, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!((t.words(10)[4], t.words(10)[6], t.words(10)[7]), (0, 0, 0));
    assert_eq!(t.query_file(r0, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    assert_eq!(t.words(2), [0, 0], "no allocation");
    // A nonblocking write into a zero quota writes nothing.
    assert_eq!(t.set_pipe(w0, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.write(w0, b"x", None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0);
}

#[test]
fn nonblocking_mode_completes_at_once_as_observed() {
    let mut t = T::new("pipe-nowait");
    let (r, w) = t.anon(Create::default());
    assert_eq!(t.set_pipe(r, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.words(2), [0, 1]);
    assert_eq!(t.read(r, 4, None).0, NtStatus::PIPE_EMPTY);
    assert_eq!(t.read(r, 0, None).0, NtStatus::PIPE_EMPTY, "zero length too");
    assert_eq!(t.write(w, b"hi", None), NtStatus::SUCCESS);
    assert_eq!(t.read(r, 4, None), (NtStatus::SUCCESS, b"hi".to_vec()));
    // Message read mode, a short buffer, unknown values.
    assert_eq!(t.set_pipe(r, 1, 0, 8), NtStatus::INVALID_PARAMETER, "observed");
    assert_eq!(t.set_pipe(r, 0, 2, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_pipe(r, 0, 1, 4), NtStatus::INFO_LENGTH_MISMATCH);
    let c = RawCall::new(Sysno::NtSetInformationFile, &[r.0, IOSB, BUF + 0x9000, 16, 25]);
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER, "observed: a collection count");
    assert_eq!(t.set_pipe(r, 0, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.words(2), [0, 0]);
    // A nonblocking write that does not fit writes nothing (observed).
    assert_eq!(t.set_pipe(w, 0, 1, 8), NtStatus::SUCCESS);
    let big = vec![7u8; 0x8000];
    assert_eq!(t.write(w, &big, None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0);
    assert_eq!(t.write(w, &[1u8; 16], None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 16);
    assert_eq!(t.write(w, &[1u8; 4090], None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0, "4,080 bytes free of 4,096");
    assert_eq!(t.write(w, &[1u8; 4080], None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 4080);
    // The flag lives in the description that a duplicate shares.
    let (s, dup) = t.pdup(w, 0, 0, nt_types::file::duplicate::SAME_ACCESS);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.query_file(dup, ic::FILE_PIPE_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.words(2), [0, 1]);
    // The access it needs.
    let (s, weak) = t.pdup(w, acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES, 0, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.set_pipe(weak, 0, 0, 8), NtStatus::ACCESS_DENIED);
}

#[test]
fn peek_copies_without_consuming() {
    let mut t = T::new("pipe-peek");
    let (r, w) = t.anon(Create::default());
    assert_eq!(t.peek(r, 15), NtStatus::INVALID_PARAMETER, "observed, D283");
    assert_eq!(t.peek(r, 32), NtStatus::SUCCESS);
    assert_eq!((t.info(), t.peeked().read_data_available), (16, 0), "empty");
    assert_eq!(t.write(w, b"hello", None), NtStatus::SUCCESS);
    assert_eq!(t.peek(r, 32), NtStatus::SUCCESS);
    assert_eq!(t.info(), 21);
    let p = t.peeked();
    let header = [p.named_pipe_state, p.read_data_available, p.number_of_messages, p.message_length];
    assert_eq!(header, [pipe::CONNECTED_STATE, 5, 0, 0]);
    assert_eq!(t.m.read_vec(PEEK + FilePipePeekBuffer::SIZE as u64, 5).unwrap(), b"hello");
    // The header alone with data queued (observed): overflow, 16 bytes.
    assert_eq!(t.peek(r, 16), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.info(), 16);
    // Less room than data: the room filled, STATUS_BUFFER_OVERFLOW.
    assert_eq!(t.peek(r, 19), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.info(), 19);
    assert_eq!(t.m.read_vec(PEEK + FilePipePeekBuffer::SIZE as u64, 3).unwrap(), b"hel");
    // Nothing was consumed.
    assert_eq!(t.read(r, 100, None), (NtStatus::SUCCESS, b"hello".to_vec()));
    // An event, an APC, another control code.
    let c = RawCall::new(Sysno::NtFsControlFile, &[r.0, 4, 0, 0, IOSB, pipe::FSCTL_PIPE_PEEK as u64, 0, 0, PEEK, 32]);
    assert_eq!(t.call(c), NtStatus::NOT_IMPLEMENTED);
    let c =
        RawCall::new(Sysno::NtFsControlFile, &[r.0, 0, 0x1000, 0, IOSB, pipe::FSCTL_PIPE_PEEK as u64, 0, 0, PEEK, 32]);
    assert_eq!(t.call(c), NtStatus::NOT_IMPLEMENTED);
    let c = RawCall::new(Sysno::NtFsControlFile, &[r.0, 0, 0, 0, IOSB, 0x0009_00C4, 0, 0, PEEK, 32]);
    assert_eq!(t.call(c), NtStatus::NOT_IMPLEMENTED);
    // Bad pointers and lengths.
    let c = RawCall::new(Sysno::NtFsControlFile, &[r.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_PEEK as u64, 0, 0, 0, 32]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtFsControlFile, &[r.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_PEEK as u64, 0, 8, 0, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c =
        RawCall::new(Sysno::NtFsControlFile, &[r.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_PEEK as u64, 0, 0, u64::MAX, 32]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(
        Sysno::NtFsControlFile,
        &[r.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_PEEK as u64, BUF, 1 << 30, PEEK, 32],
    );
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
    // No writer and nothing queued (observed: 109).
    assert_eq!(t.close(w), NtStatus::SUCCESS);
    assert_eq!(t.peek(r, 32), NtStatus::PIPE_BROKEN);
}

#[test]
fn a_duplicate_keeps_the_end_open_until_the_last_handle_closes() {
    let mut t = T::new("pipe-dup");
    let (r, w) = t.anon(Create::default());
    let (s, w2) = t.pdup(w, 0, 0, nt_types::file::duplicate::SAME_ACCESS);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.close(w), NtStatus::SUCCESS);
    assert_eq!(t.write(w2, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.query_file(r, ic::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
    assert_eq!(t.words(10)[8], pipe::CONNECTED_STATE, "the duplicate holds the end");
    assert_eq!(t.close(w2), NtStatus::SUCCESS);
    assert_eq!(t.read(r, 10, None), (NtStatus::SUCCESS, b"abc".to_vec()));
    assert_eq!(t.read(r, 10, None).0, NtStatus::PIPE_BROKEN);
    // Flush: the read end has no write access; an empty write end returns.
    let (r, w) = t.anon(Create::default());
    let flush = |t: &mut T, h: Handle| t.call(RawCall::new(Sysno::NtFlushBuffersFile, &[h.0, IOSB]));
    assert_eq!(flush(&mut t, r), NtStatus::ACCESS_DENIED);
    assert_eq!(flush(&mut t, w), NtStatus::SUCCESS);
    assert_eq!(t.close(r), NtStatus::SUCCESS);
    assert_eq!(t.write(w, b"x", None), NtStatus::PIPE_CLOSING);
}

#[test]
fn a_full_handle_table_rolls_the_create_back() {
    let mut t = T::new("pipe-rollback");
    let root = t.pipe_root();
    while t.b.handles().len() < crate::handles::HandleTable::DEFAULT_LIMIT {
        t.b.handles.insert(Object::NullDevice(crate::handles::DeviceFile::default()), Access(0)).unwrap();
    }
    assert_eq!(t.create_pipe(root.0, "", Create::default()).0, NtStatus::INSUFFICIENT_RESOURCES);
    assert_eq!(t.b.handles().len(), crate::handles::HandleTable::DEFAULT_LIMIT, "nothing published");
}

/// An injected executor that holds the jobs, as `m9_async` does.
#[derive(Debug, Default)]
pub(super) struct Fake {
    pub(super) jobs: StdMutex<Vec<AsyncJob>>,
    pub(super) tickets: StdMutex<Vec<CancelTicket>>,
}

impl Executor for Fake {
    fn ready(&self) -> Result<(), NtStatus> {
        Ok(())
    }
    fn submit(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        self.jobs.lock().unwrap().push(job);
        Ok(())
    }
    fn cancel(&self, ticket: CancelTicket) -> bool {
        self.tickets.lock().unwrap().push(ticket);
        true
    }
}

pub(super) struct Mem<'a>(pub(super) &'a VecMemory);
impl CopyOut for Mem<'_> {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault> {
        GuestMemory::write(self.0, addr, data).map_err(|_| CopyFault)
    }
}

#[test]
fn an_asynchronous_pipe_end_pends_without_an_offset_and_completes_in_pipe_terms() {
    let mut t = T::new("pipe-async");
    let fake = Arc::new(Fake::default());
    t.b.set_executor(fake.clone());
    let (r, w) = t.anon(Create { options: 0, ..Create::default() });
    // No ByteOffset: a pipe needs none (a file would be refused).
    let read = RawCall::new(Sysno::NtReadFile, &[r.0, 0, 0, 0, IOSB, BUF, 16, 0, 0]);
    assert_eq!(t.call(read), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    assert!(job.file.pipe.is_some());
    // The reactor's end of file for a stream read is STATUS_PIPE_BROKEN.
    let c = pending::Completion { id: job.job.id, result: Ok((NtStatus::END_OF_FILE, 0)), staging: Vec::new() };
    let report = t.b.complete_request(c, &mut Mem(&t.m)).unwrap();
    assert_eq!(report.status, NtStatus::PIPE_BROKEN);
    assert_eq!(t.m.read_u32(IOSB).unwrap(), NtStatus::PIPE_BROKEN.to_raw(), "a pended request's IOSB is written");
    // A begun write's broken pipe stays STATUS_PIPE_BROKEN (observed for a
    // pending write whose reader closed, D283).
    t.m.write(BUF, b"x").unwrap();
    let write = RawCall::new(Sysno::NtWriteFile, &[w.0, 0, 0, 0, IOSB, BUF, 1, 0, 0]);
    assert_eq!(t.call(write), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    let c = pending::Completion { id: job.job.id, result: Err(NtStatus::PIPE_BROKEN), staging: b"x".to_vec() };
    assert_eq!(t.b.complete_request(c, &mut Mem(&t.m)).unwrap().status, NtStatus::PIPE_BROKEN);
    // Data completes as data; a cancel reaches a pending pipe read.
    assert_eq!(t.call(read), NtStatus::PENDING);
    assert_eq!(t.call(RawCall::new(Sysno::NtCancelIoFileEx, &[r.0, IOSB, OUT])), NtStatus::SUCCESS);
    assert_eq!(fake.tickets.lock().unwrap().len(), 1);
    let job = fake.jobs.lock().unwrap().remove(0);
    let c = pending::Completion { id: job.job.id, result: Err(NtStatus::CANCELLED), staging: Vec::new() };
    assert_eq!(t.b.complete_request(c, &mut Mem(&t.m)).unwrap().status, NtStatus::CANCELLED);
    // A nonblocking asynchronous end completes at once, on the blocking
    // executor: nothing queued is STATUS_PIPE_EMPTY, not a pending read.
    assert_eq!(t.set_pipe(r, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.call(read), NtStatus::PIPE_EMPTY);
    assert!(fake.jobs.lock().unwrap().is_empty());
}

#[test]
fn a_client_open_refused_by_a_full_table_leaves_the_client_end() {
    let mut t = T::new("pipe-client-rollback");
    let root = t.pipe_root();
    let (s, r) = t.create_pipe(root.0, "", Create::default());
    assert_eq!(s, NtStatus::SUCCESS);
    let mut fillers = Vec::new();
    while t.b.handles().len() < crate::handles::HandleTable::DEFAULT_LIMIT {
        fillers.push(t.b.handles.insert(Object::NullDevice(crate::handles::DeviceFile::default()), Access(0)).unwrap());
    }
    assert_eq!(t.open_client(r, WRITE_END, SYNC).0, NtStatus::INSUFFICIENT_RESOURCES);
    t.b.handles.remove(fillers.pop().unwrap()).unwrap();
    let (s, w) = t.open_client(r, WRITE_END, SYNC);
    assert_eq!(s, NtStatus::SUCCESS, "the client end survived the refusal");
    assert_eq!(t.write(w, b"ok", None), NtStatus::SUCCESS);
    assert_eq!(t.read(r, 8, None), (NtStatus::SUCCESS, b"ok".to_vec()));
}

#[test]
fn an_asynchronous_request_that_cannot_begin_fails_at_once() {
    // Observed (D283): no pending, no IOSB, no executor job.
    let mut t = T::new("pipe-async-at-once");
    let fake = Arc::new(Fake::default());
    t.b.set_executor(fake.clone());
    let read = |h: Handle| RawCall::new(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, 16, 0, 0]);
    // No writer and nothing queued: STATUS_PIPE_BROKEN at once.
    let (r, w) = t.anon(Create { options: 0, ..Create::default() });
    assert_eq!(t.close(w), NtStatus::SUCCESS);
    t.mark_iosb();
    assert_eq!(t.call(read(r)), NtStatus::PIPE_BROKEN);
    assert!(t.iosb_untouched());
    assert!(fake.jobs.lock().unwrap().is_empty());
    // No writer but bytes queued: the read begins (and gets them).
    let (r3, w3) = t.anon(Create { options: 0, ..Create::default() });
    {
        let Object::File(f) = &t.b.handles().get(w3).unwrap().object else { panic!("a pipe end") };
        std::io::Write::write_all(&mut &f.file, b"ab").unwrap();
    }
    assert_eq!(t.close(w3), NtStatus::SUCCESS);
    assert_eq!(t.call(read(r3)), NtStatus::PENDING);
    assert_eq!(fake.jobs.lock().unwrap().len(), 1);
    // No reader: STATUS_PIPE_CLOSING at once.
    let (r2, w2) = t.anon(Create { options: 0, ..Create::default() });
    assert_eq!(t.close(r2), NtStatus::SUCCESS);
    t.mark_iosb();
    assert_eq!(t.call(RawCall::new(Sysno::NtWriteFile, &[w2.0, 0, 0, 0, IOSB, BUF, 2, 0, 0])), NtStatus::PIPE_CLOSING);
    assert!(t.iosb_untouched());
    assert_eq!(fake.jobs.lock().unwrap().len(), 1, "no new job");
}

/// D347 (Task 15 follow-up npipe-id probe runs r1/r2): the pipe attribute
/// requests on an anonymous pipe: names with their NUL, exact, 4 bytes out;
/// the pipe attribute refused; refusals written to the IO_STATUS_BLOCK;
/// other objects.
#[test]
fn pipe_attribute_requests_follow_run_r2() {
    let mut t = T::new("pipe-ids");
    let (r, w) = t.anon(Create::default());
    let attr = |t: &mut T, h: Handle, code: u32, name: &[u8], out: u64| {
        t.m.write(BUF + 0x8000, name).unwrap();
        t.mark_iosb();
        t.call(RawCall::new(
            Sysno::NtFsControlFile,
            &[h.0, 0, 0, 0, IOSB, code as u64, BUF + 0x8000, name.len() as u64, BUF, out],
        ))
    };
    let pid = t.b.process_id() as u32;
    for h in [r, w] {
        assert_eq!(
            attr(&mut t, h, pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE, b"ClientProcessId\0", 8),
            NtStatus::SUCCESS
        );
        assert_eq!((t.info(), t.m.read_u32(BUF).unwrap()), (4, pid));
        assert_eq!(
            attr(&mut t, h, pipe::FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE, b"ServerProcessId\0", 4),
            NtStatus::SUCCESS
        );
        assert_eq!(t.m.read_u32(BUF).unwrap(), pid);
        assert_eq!(
            attr(&mut t, h, pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE, b"ClientSessionId\0", 4),
            NtStatus::SUCCESS
        );
        assert_eq!(t.m.read_u32(BUF).unwrap(), nt_types::sync::SESSION_ID, "the PEB's session");
    }
    let c = pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE;
    assert_eq!(attr(&mut t, r, c, b"ClientProcessId", 4), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.m.read_u32(IOSB).unwrap(), NtStatus::INVALID_PARAMETER.to_raw(), "the refusal completes the block");
    assert_eq!(attr(&mut t, r, c, b"", 4), NtStatus::INVALID_PARAMETER);
    assert_eq!(attr(&mut t, r, c, b"clientprocessid\0", 4), NtStatus::NOT_FOUND);
    assert_eq!(attr(&mut t, r, c, b"ServerProcessId\0", 4), NtStatus::NOT_FOUND);
    assert_eq!(attr(&mut t, r, c, b"ClientProcessId\0", 3), NtStatus::BUFFER_TOO_SMALL);
    // Setting an attribute (D1121; the probe's `fsctl-pipe-attribute-*`).
    let set = pipe::FSCTL_PIPE_SET_PIPE_ATTRIBUTE;
    assert_eq!(attr(&mut t, r, set, b"ServerProcessId\0", 4), NtStatus::ACCESS_DENIED);
    assert_eq!(attr(&mut t, r, set, b"ServerProcessId\0\x01\0\0\0", 0), NtStatus::ACCESS_DENIED);
    assert_eq!(attr(&mut t, r, set, b"ServerProcessId", 4), NtStatus::INVALID_PARAMETER);
    assert_eq!(attr(&mut t, r, set, b"ClientProcessId\0", 4), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0);
    // Each kind keeps its own (native run 51756426351, D1261).
    let kinds = [
        (set, pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE, b'p'),
        (pipe::FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE, c, b'c'),
        (pipe::FSCTL_PIPE_SET_HANDLE_ATTRIBUTE, pipe::FSCTL_PIPE_GET_HANDLE_ATTRIBUTE, b'h'),
    ];
    for (set, get, v) in kinds {
        assert_eq!(attr(&mut t, r, get, b"Name\0", 8), NtStatus::NOT_FOUND);
        assert_eq!(attr(&mut t, r, set, b"Name\0old", 0), NtStatus::SUCCESS);
        assert_eq!(attr(&mut t, r, set, &[b"Name\0value".as_slice(), &[v]].concat(), 0), NtStatus::SUCCESS);
        assert_eq!(attr(&mut t, r, set, b"Name", 0), NtStatus::INVALID_PARAMETER);
        assert_eq!(attr(&mut t, r, set, b"ClientProcessId\0\x01\0\0\0", 0), NtStatus::ACCESS_DENIED);
    }
    for (_, get, v) in kinds {
        assert_eq!(attr(&mut t, r, get, b"Name\0", 8), NtStatus::SUCCESS);
        let mut got = [0; 6];
        t.m.read(BUF, &mut got).unwrap();
        assert_eq!((t.info(), &got[..5], got[5]), (6, b"value".as_slice(), v));
        assert_eq!(attr(&mut t, r, get, b"Name\0", 5), NtStatus::BUFFER_TOO_SMALL);
    }
    assert_eq!(attr(&mut t, r, pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE, b"ServerProcessId\0", 4), NtStatus::SUCCESS);
    assert_eq!((t.info(), t.m.read_u32(BUF).unwrap()), (4, pid));
    assert_eq!(attr(&mut t, r, pipe::FSCTL_PIPE_GET_HANDLE_ATTRIBUTE, b"ClientProcessId\0", 4), NtStatus::NOT_FOUND);
    // Not a pipe: a bad handle, a pseudo handle.
    assert_eq!(attr(&mut t, Handle(0x7770), c, b"ClientProcessId\0", 4), NtStatus::INVALID_HANDLE);
    assert_eq!(attr(&mut t, Handle::CURRENT_PROCESS, c, b"ClientProcessId\0", 4), NtStatus::OBJECT_TYPE_MISMATCH);
}
