//! M9 Task 15 step 2 (D284): named pipes and the zero-length pipe read
//! through the decoder over `VecMemory`: instances and their settings,
//! client opens, `FSCTL_PIPE_LISTEN`/`_DISCONNECT`/`_WAIT`/`_PEEK`, message
//! mode, readiness requests on an injected executor, the namespace reach of
//! two NT layers on one prefix, and the argument, handle, type and access
//! checks with the statuses observed natively (run r1).

use nt_types::file::{info_class as ic, pipe};

use super::m9_pipes::{Create, Fake, Mem, PEEK, READ_END, WRITE_END};
use super::*;
use crate::pipes::PollOp;

const INPUT: u64 = BUF + 0xC000;
const DUPLEX: u32 = RW | acc::FILE_READ_ATTRIBUTES | acc::FILE_WRITE_ATTRIBUTES;
const MSG: u32 = pipe::MESSAGE_TYPE;

fn dup(max: u32) -> Create {
    Create { access: DUPLEX, disposition: disp::FILE_OPEN_IF, max_instances: max, ..Create::default() }
}

impl T {
    fn server(&mut self, name: &str, c: Create) -> (NtStatus, Handle) {
        self.create_pipe(0, &format!(r"\??\pipe\{name}"), c)
    }

    fn client(&mut self, name: &str, access: u32, options: u32) -> (NtStatus, Handle) {
        self.create(0, &format!(r"\??\pipe\{name}"), access, disp::FILE_OPEN, options)
    }

    fn fsctl(&mut self, h: Handle, code: u32, input: &[u8], out_len: u64) -> NtStatus {
        self.m.write(INPUT, input).unwrap();
        let inp = if input.is_empty() { 0 } else { INPUT };
        let out = if out_len > 0 { PEEK } else { 0 };
        self.call(RawCall::new(
            Sysno::NtFsControlFile,
            &[h.0, 0, 0, 0, IOSB, code as u64, inp, input.len() as u64, out, out_len],
        ))
    }

    fn listen(&mut self, h: Handle) -> NtStatus {
        self.fsctl(h, pipe::FSCTL_PIPE_LISTEN, &[], 0)
    }

    fn disconnect(&mut self, h: Handle) -> NtStatus {
        self.fsctl(h, pipe::FSCTL_PIPE_DISCONNECT, &[], 0)
    }

    fn wait_pipe(&mut self, root: Handle, name: &str, timeout_100ns: Option<i64>) -> NtStatus {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut input = Vec::new();
        input.extend(timeout_100ns.unwrap_or(0).to_le_bytes());
        input.extend((units.len() as u32).to_le_bytes());
        input.push(timeout_100ns.is_some() as u8);
        input.push(0);
        input.extend(units);
        self.fsctl(root, pipe::FSCTL_PIPE_WAIT, &input, 0)
    }

    /// The local information's words after a query.
    fn local(&mut self, h: Handle) -> (NtStatus, Vec<u32>) {
        let s = self.query_file(h, ic::FILE_PIPE_LOCAL_INFORMATION, 40);
        (s, self.words(10))
    }

    /// A read whose data comes back with a warning status too.
    pub(super) fn read_any(&mut self, h: Handle, len: u64) -> (NtStatus, Vec<u8>) {
        self.m.write_pod(information(IOSB), &0).unwrap();
        let s = self.call(RawCall::new(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, len, 0, 0]));
        let n = if s.is_error() { 0 } else { self.info() as usize };
        (s, self.m.read_vec(BUF, n).unwrap())
    }

    fn file_object(&self, h: Handle) -> Arc<FileObject> {
        match &self.b.handles.get(h).unwrap().object {
            Object::File(f) => f.clone(),
            _ => panic!("a file"),
        }
    }
}

#[test]
fn instances_names_and_settings_follow_the_observed_rules() {
    let mut t = T::new("npipe-instances");
    let (s, a) = t.server("p", dup(2));
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.info(), created::FILE_CREATED, "the first instance");
    let (s, b) = t.server("P", dup(2));
    assert_eq!(s, NtStatus::SUCCESS, "names are not case sensitive");
    assert_eq!(t.info(), created::FILE_OPENED, "a later instance (kernelbase: 183)");
    assert_eq!(t.server("p", dup(2)).0, NtStatus::INSTANCE_NOT_AVAILABLE, "one too many");
    assert_eq!(t.server("p", Create { disposition: disp::FILE_CREATE, ..dup(2) }).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.server("p", Create { access: READ_END, ..dup(2) }).0, NtStatus::ACCESS_DENIED, "another direction");
    // Another type or maximum is taken; the pipe keeps the first's (default).
    assert_eq!(t.close(b), NtStatus::SUCCESS);
    let (s, b) = t.server("p", Create { pipe_type: MSG, max_instances: 9, ..dup(2) });
    assert_eq!(s, NtStatus::SUCCESS, "the closed instance's slot is free again");
    let (_, w) = t.local(b);
    assert_eq!((w[0], w[1], w[2], w[3]), (0, pipe::FULL_DUPLEX, 2, 2), "byte type, duplex, max 2, two alive");
    // FILE_OPEN needs an instance.
    assert_eq!(
        t.server("absent", Create { disposition: disp::FILE_OPEN, ..dup(1) }).0,
        NtStatus::OBJECT_NAME_NOT_FOUND
    );
    // Names: empty, too long, not under the pipe file system.
    assert_eq!(t.create_pipe(0, r"\??\pipe\", dup(1)).0, NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.create_pipe(0, r"\??\C:\work\p", dup(1)).0, NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.create_pipe(0, r"\??\foo\x", dup(1)).0, NtStatus::OBJECT_PATH_NOT_FOUND);
    assert_eq!(t.create_pipe(0, r"\??\pipex", dup(1)).0, NtStatus::OBJECT_NAME_NOT_FOUND);
    let long = "x".repeat(crate::named::MAX_NAME + 1);
    assert_eq!(t.server(&long, dup(1)).0, NtStatus::OBJECT_NAME_INVALID);
    // A backslash is part of a name, relative names work under the root.
    assert_eq!(t.server(r"a\b", dup(1)).0, NtStatus::SUCCESS);
    let root = t.pipe_root();
    assert_eq!(t.client(r"A\B", RW, SYNC).0, NtStatus::SUCCESS);
    assert_eq!(t.create_pipe(root.0, "rel", dup(1)).0, NtStatus::SUCCESS);
    assert_eq!(t.client("REL", RW, SYNC).0, NtStatus::SUCCESS);
    // Neither direction, an unlimited pipe, the max of 254.
    assert_eq!(t.server("none", Create { access: acc::SYNCHRONIZE, ..dup(1) }).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.server("u", dup(pipe::UNLIMITED_INSTANCES)).0, NtStatus::SUCCESS);
    let (_, w) = t.local(a);
    assert_eq!(w[8], pipe::LISTENING_STATE);
    assert_eq!(w[9], pipe::SERVER_END);
}

#[test]
fn a_client_connects_at_once_or_finds_the_pipe_busy_or_absent() {
    let mut t = T::new("npipe-clients");
    assert_eq!(t.client("p", RW, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND, "no server (observed 2)");
    let (_, s) = t.server("p", dup(1));
    let (st, c) = t.client("p", RW, SYNC);
    assert_eq!(st, NtStatus::SUCCESS, "no ConnectNamedPipe needed (observed)");
    assert_eq!(t.local(c).1[8], pipe::CONNECTED_STATE);
    assert_eq!(t.local(c).1[9], pipe::CLIENT_END);
    assert_eq!(t.local(s).1[8], pipe::CONNECTED_STATE, "the server sees it before connecting (observed)");
    assert_eq!(t.client("p", RW, SYNC).0, NtStatus::PIPE_NOT_AVAILABLE, "busy (observed 231)");
    // Data both ways before ConnectNamedPipe (observed).
    assert_eq!(t.write(c, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.read(s, 10, None), (NtStatus::SUCCESS, b"abc".to_vec()));
    assert_eq!(t.write(s, b"xy", None), NtStatus::SUCCESS);
    assert_eq!(t.read(c, 10, None), (NtStatus::SUCCESS, b"xy".to_vec()));
    assert_eq!(t.listen(s), NtStatus::PIPE_CONNECTED, "observed 535");
    // The client direction of an inbound and an outbound pipe (observed).
    let (_, _i) = t.server("in", Create { access: READ_END, ..dup(1) });
    assert_eq!(t.client("in", READ_END, SYNC).0, NtStatus::ACCESS_DENIED);
    let (st, ic_) = t.client("in", WRITE_END, SYNC);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.local(ic_).1[1], pipe::INBOUND);
    assert_eq!(t.read(ic_, 1, None).0, NtStatus::ACCESS_DENIED);
    let (_, o) = t.server("out", Create { access: acc::GENERIC_WRITE | acc::SYNCHRONIZE, ..dup(1) });
    assert_eq!(t.client("out", WRITE_END, SYNC).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.local(o).0, NtStatus::ACCESS_DENIED, "no FILE_READ_ATTRIBUTES (observed)");
    // A directory open of a pipe name, bad dispositions.
    assert_eq!(t.client("in", WRITE_END, SYNC | opt::FILE_DIRECTORY_FILE).0, NtStatus::NOT_A_DIRECTORY);
}

#[test]
fn connect_disconnect_and_close_follow_the_observed_states() {
    let mut t = T::new("npipe-connect");
    let (_, s) = t.server("p", dup(1));
    // A listening instance (observed).
    assert_eq!(t.read(s, 4, None).0, NtStatus::PIPE_LISTENING);
    assert_eq!(t.write(s, b"x", None), NtStatus::PIPE_LISTENING);
    assert_eq!(t.peek(s, 32), NtStatus::INVALID_PIPE_STATE);
    // Disconnect of a listening instance leaves it disconnected.
    assert_eq!(t.disconnect(s), NtStatus::SUCCESS);
    assert_eq!(t.local(s).1[8], pipe::DISCONNECTED_STATE);
    assert_eq!(t.client("p", RW, SYNC).0, NtStatus::PIPE_NOT_AVAILABLE, "a disconnected instance is busy");
    let root = t.pipe_root();
    assert_eq!(t.wait_pipe(root, "p", Some(-200_000)), NtStatus::IO_TIMEOUT, "not available (observed 121)");
    // Nonblocking: listening again, no client yet (observed 536).
    assert_eq!(t.set_pipe(s, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.listen(s), NtStatus::PIPE_LISTENING);
    assert_eq!(t.local(s).1[8], pipe::LISTENING_STATE);
    let (_, c) = t.client("p", RW, SYNC);
    assert_eq!(t.listen(s), NtStatus::PIPE_CONNECTED);
    assert_eq!(t.read(s, 4, None).0, NtStatus::PIPE_EMPTY, "nonblocking, nothing queued");
    assert_eq!(t.set_pipe(s, 0, 0, 8), NtStatus::SUCCESS);
    // Disconnect of a connected instance: data discarded, both ends 233.
    assert_eq!(t.write(c, b"lost", None), NtStatus::SUCCESS);
    assert_eq!(t.disconnect(s), NtStatus::SUCCESS);
    assert_eq!(t.read(c, 4, None).0, NtStatus::PIPE_DISCONNECTED);
    assert_eq!(t.write(c, b"x", None), NtStatus::PIPE_DISCONNECTED);
    assert_eq!(t.peek(c, 32), NtStatus::PIPE_DISCONNECTED);
    assert_eq!(t.local(c).0, NtStatus::PIPE_DISCONNECTED, "observed");
    assert_eq!(t.read(s, 4, None).0, NtStatus::PIPE_DISCONNECTED);
    assert_eq!(t.write(s, b"x", None), NtStatus::PIPE_DISCONNECTED);
    assert_eq!(t.disconnect(s), NtStatus::PIPE_DISCONNECTED, "twice (observed 233)");
    // A client end cannot listen or disconnect (observed 1).
    assert_eq!(t.listen(c), NtStatus::ILLEGAL_FUNCTION);
    assert_eq!(t.disconnect(c), NtStatus::ILLEGAL_FUNCTION);
    assert_eq!(t.close(c), NtStatus::SUCCESS);
    // Listening again: the old data is gone.
    assert_eq!(t.set_pipe(s, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.listen(s), NtStatus::PIPE_LISTENING);
    assert_eq!(t.set_pipe(s, 0, 0, 8), NtStatus::SUCCESS);
    let (_, c) = t.client("p", RW, SYNC);
    assert_eq!(t.peek(s, 32), NtStatus::SUCCESS);
    assert_eq!(t.peeked().read_data_available, 0, "nothing queued");
    // The client writes and closes before the server connects (observed):
    // the bytes stay readable, the connect is 232, then 109.
    assert_eq!(t.write(c, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.close(c), NtStatus::SUCCESS);
    assert_eq!(t.local(s).1[8], pipe::CLOSING_STATE);
    assert_eq!(t.listen(s), NtStatus::PIPE_CLOSING);
    assert_eq!(t.read(s, 10, None), (NtStatus::SUCCESS, b"abc".to_vec()));
    assert_eq!(t.read(s, 10, None).0, NtStatus::PIPE_BROKEN);
    assert_eq!(t.write(s, b"x", None), NtStatus::PIPE_CLOSING, "observed 232");
    assert_eq!(t.peek(s, 32), NtStatus::PIPE_BROKEN, "observed 109");
    // The server closes a connected instance: the client reads the queued
    // bytes, then 109.
    assert_eq!(t.disconnect(s), NtStatus::SUCCESS);
    assert_eq!(t.set_pipe(s, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.listen(s), NtStatus::PIPE_LISTENING);
    let (_, c) = t.client("p", RW, SYNC);
    assert_eq!(t.write(s, b"bye", None), NtStatus::SUCCESS);
    assert_eq!(t.close(s), NtStatus::SUCCESS);
    assert_eq!(t.read(c, 10, None), (NtStatus::SUCCESS, b"bye".to_vec()));
    assert_eq!(t.read(c, 10, None).0, NtStatus::PIPE_BROKEN);
    assert_eq!(t.client("p", RW, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND, "the last instance is gone");
    // Wrong objects and handles.
    assert_eq!(t.listen(root), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.listen(Handle(0x7FF0)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.listen(Handle::CURRENT_PROCESS), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.disconnect(Handle(0x7FF0)), NtStatus::INVALID_HANDLE);
    let f = t.open(r"\??\C:\work", acc::GENERIC_READ);
    assert_eq!(t.disconnect(f), NtStatus::INVALID_DEVICE_REQUEST);
    let (r, _w) = t.anon(Create::default());
    assert_eq!(t.disconnect(r), NtStatus::ILLEGAL_FUNCTION, "an anonymous end (default)");
    assert_eq!(t.fsctl(r, pipe::FSCTL_PIPE_TRANSCEIVE, b"x", 16), NtStatus::NOT_IMPLEMENTED);
}

/// D1281.
#[test]
fn a_server_impersonates_the_client_it_has_read_from() {
    let mut t = T::new("npipe-impersonate");
    let imp = pipe::FSCTL_PIPE_IMPERSONATE;
    let level = |t: &T| crate::threads::impersonation(&t.b, &CTX, Handle::CURRENT_THREAD, 0).unwrap().map(|t| t.kind);
    let (_, s) = t.server("p", dup(1));
    assert_eq!(t.fsctl(s, imp, &[], 0), NtStatus::CANNOT_IMPERSONATE, "no client");
    let (_, c) = t.client("p", RW, SYNC);
    assert_eq!(t.fsctl(c, imp, &[], 0), NtStatus::ILLEGAL_FUNCTION, "a client end");
    assert_eq!(t.write(c, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.fsctl(s, imp, &[], 0), NtStatus::CANNOT_IMPERSONATE, "nothing read yet");
    assert_eq!(level(&t), None);
    assert_eq!(t.read(s, 10, None), (NtStatus::SUCCESS, b"abc".to_vec()));
    assert_eq!(t.fsctl(s, imp, &[], 0), NtStatus::SUCCESS);
    assert_eq!(level(&t), Some(crate::tokens::TokenKind::Impersonation(crate::tokens::IMPERSONATION)));
    assert_eq!(t.disconnect(s), NtStatus::SUCCESS);
    assert_eq!(t.fsctl(s, imp, &[], 0), NtStatus::PIPE_DISCONNECTED);
    // A new connection has to be read from again.
    assert_eq!(t.set_pipe(s, 0, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.listen(s), NtStatus::PIPE_LISTENING);
    assert_eq!(t.client("p", RW, SYNC).0, NtStatus::SUCCESS);
    assert_eq!(t.fsctl(s, imp, &[], 0), NtStatus::CANNOT_IMPERSONATE);
    let (r, _w) = t.anon(Create::default());
    let bad = [
        (Handle(0x7FF0), NtStatus::INVALID_HANDLE),
        (Handle::CURRENT_PROCESS, NtStatus::OBJECT_TYPE_MISMATCH),
        (t.pipe_root(), NtStatus::INVALID_DEVICE_REQUEST),
        (r, NtStatus::ILLEGAL_FUNCTION),
    ];
    for (h, want) in bad {
        assert_eq!(t.fsctl(h, imp, &[], 0), want);
    }
}

#[test]
fn an_overlapped_listen_pends_until_a_client_and_cancels_cleanly() {
    let mut t = T::new("npipe-listen-async");
    let fake = Arc::new(Fake::default());
    t.b.set_executor(fake.clone());
    let (_, s) = t.server("p", Create { options: 0, ..dup(1) });
    let listen =
        RawCall::new(Sysno::NtFsControlFile, &[s.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_LISTEN as u64, 0, 0, 0, 0]);
    assert_eq!(t.call(listen), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    assert_eq!(job.job.operation, pending::Operation::Listen);
    assert_eq!(crate::pipes::poll_op(&job.file, &job.job.operation), Some(PollOp::Listen));
    assert!(crate::pipes::poll_ready(&job.file, PollOp::Listen).is_none(), "no client yet");
    let (_, c) = t.client("p", RW, SYNC);
    let (result, staging) = crate::pipes::poll_ready(&job.file, PollOp::Listen).expect("a client came");
    assert_eq!(result, Ok((NtStatus::SUCCESS, 0)));
    let report = t.b.complete_request(pending::Completion { id: job.job.id, result, staging }, &mut Mem(&t.m)).unwrap();
    assert_eq!(report.status, NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(IOSB).unwrap(), 0, "the IOSB is written");
    assert_eq!(t.listen(s), NtStatus::PIPE_CONNECTED);
    assert_eq!(t.close(c), NtStatus::SUCCESS);
    // A cancelled listen: 995, and the instance keeps listening (observed).
    assert_eq!(t.disconnect(s), NtStatus::SUCCESS);
    assert_eq!(t.call(listen), NtStatus::PENDING);
    assert_eq!(t.call(RawCall::new(Sysno::NtCancelIoFileEx, &[s.0, IOSB, OUT])), NtStatus::SUCCESS);
    assert_eq!(fake.tickets.lock().unwrap().len(), 1);
    let job = fake.jobs.lock().unwrap().remove(0);
    let c = pending::Completion { id: job.job.id, result: Err(NtStatus::CANCELLED), staging: Vec::new() };
    assert_eq!(t.b.complete_request(c, &mut Mem(&t.m)).unwrap().status, NtStatus::CANCELLED);
    assert_eq!(t.local(s).1[8], pipe::LISTENING_STATE);
    // A listen pending when the server's last handle closes ends
    // STATUS_PIPE_BROKEN (observed).
    assert_eq!(t.call(listen), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    assert_eq!(t.close(s), NtStatus::SUCCESS);
    let r = crate::pipes::poll_ready(&job.file, PollOp::Listen).map(|r| r.0);
    assert_eq!(r, Some(Err(NtStatus::PIPE_BROKEN)));
    let c = pending::Completion { id: job.job.id, result: Err(NtStatus::CANCELLED), staging: Vec::new() };
    assert_eq!(t.b.complete_request(c, &mut Mem(&t.m)).unwrap().status, NtStatus::PIPE_BROKEN);
    assert_eq!(t.client("p", RW, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND);
}

#[test]
fn message_mode_keeps_boundaries_and_the_rest_of_a_long_message() {
    let mut t = T::new("npipe-message");
    let (_, s) = t.server("m", Create { pipe_type: MSG, read_mode: pipe::MESSAGE_MODE, ..dup(1) });
    let (_, c) = t.client("m", DUPLEX, SYNC);
    assert_eq!(t.query_file(c, ic::FILE_PIPE_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.words(2), vec![pipe::BYTE_STREAM_MODE, 0], "a client starts in byte read mode (observed)");
    assert_eq!(t.local(c).1[0], MSG);
    assert_eq!(t.set_pipe(c, pipe::MESSAGE_MODE, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.write(c, b"hello", None), NtStatus::SUCCESS);
    assert_eq!(t.write(c, b"world!!", None), NtStatus::SUCCESS);
    assert_eq!(t.peek(s, 16 + 3), NtStatus::BUFFER_OVERFLOW);
    let p = t.peeked();
    let w = (p.read_data_available, p.number_of_messages, p.message_length);
    assert_eq!(w, (12, 1, 5), "all queued bytes, one message of 5 first (observed avail 12)");
    assert_eq!(t.read_any(s, 100), (NtStatus::SUCCESS, b"hello".to_vec()));
    assert_eq!(t.read_any(s, 3), (NtStatus::BUFFER_OVERFLOW, b"wor".to_vec()), "observed 234 with 3");
    assert_eq!(t.peek(s, 32), NtStatus::SUCCESS);
    assert_eq!((t.peeked().read_data_available, t.peeked().message_length), (4, 4), "the rest");
    assert_eq!(t.read_any(s, 100), (NtStatus::SUCCESS, b"ld!!".to_vec()));
    // A zero-length message is a message (observed).
    assert_eq!(t.write(c, b"", None), NtStatus::SUCCESS);
    assert_eq!(t.read_any(s, 100), (NtStatus::SUCCESS, Vec::new()));
    // A zero-length read with a message queued: 234 with 0, the message stays.
    assert_eq!(t.write(c, b"five!", None), NtStatus::SUCCESS);
    assert_eq!(t.read_any(s, 0), (NtStatus::BUFFER_OVERFLOW, Vec::new()));
    assert_eq!(t.read_any(s, 100), (NtStatus::SUCCESS, b"five!".to_vec()));
    // Byte read mode reads across messages; a partly read message's rest
    // reads as a message again (observed).
    assert_eq!(t.set_pipe(s, pipe::BYTE_STREAM_MODE, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.write(c, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.write(c, b"defgh", None), NtStatus::SUCCESS);
    assert_eq!(t.read_any(s, 100), (NtStatus::SUCCESS, b"abcdefgh".to_vec()));
    assert_eq!(t.write(c, b"abc", None), NtStatus::SUCCESS);
    assert_eq!(t.write(c, b"defgh", None), NtStatus::SUCCESS);
    assert_eq!(t.read_any(s, 2), (NtStatus::SUCCESS, b"ab".to_vec()));
    assert_eq!(t.set_pipe(s, pipe::MESSAGE_MODE, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.read_any(s, 100), (NtStatus::SUCCESS, b"c".to_vec()));
    assert_eq!(t.read_any(s, 100), (NtStatus::SUCCESS, b"defgh".to_vec()));
    // The server writes messages to the client in message read mode.
    assert_eq!(t.write(s, b"one", None), NtStatus::SUCCESS);
    assert_eq!(t.write(s, b"three", None), NtStatus::SUCCESS);
    assert_eq!(t.read_any(c, 100), (NtStatus::SUCCESS, b"one".to_vec()));
    // Message read mode on a byte pipe, and bad modes (observed 87).
    let (_, bs) = t.server("b", dup(1));
    let (_, bc) = t.client("b", DUPLEX, SYNC);
    assert_eq!(t.set_pipe(bc, pipe::MESSAGE_MODE, 0, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_pipe(bs, pipe::MESSAGE_MODE, 0, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_pipe(c, 2, 0, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_pipe(c, 0, 2, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_pipe(c, 0, 0, 4), NtStatus::INFO_LENGTH_MISMATCH);
    // A message of any size, and one larger than the quota: D285, in
    // `m9_pipe_quota`.
}

#[test]
fn a_zero_length_read_waits_for_data_and_leaves_it_queued() {
    // Observed (D284): it pends; data completes it with 0 and stays; a
    // zero-length write does not; the writer's close ends it 109; with data
    // queued it completes at once.
    let mut t = T::new("npipe-zero");
    let fake = Arc::new(Fake::default());
    t.b.set_executor(fake.clone());
    let (r, w) = t.anon(Create { options: 0, ..Create::default() });
    let zero = RawCall::new(Sysno::NtReadFile, &[r.0, 0, 0, 0, IOSB, BUF, 0, 0, 0]);
    assert_eq!(t.call(zero), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    assert_eq!(crate::pipes::poll_op(&job.file, &job.job.operation), Some(PollOp::Read(0)));
    assert!(crate::pipes::poll_ready(&job.file, PollOp::Read(0)).is_none(), "nothing queued: it waits");
    t.m.write(BUF + 0x100, b"").unwrap();
    let zero_write = RawCall::new(Sysno::NtWriteFile, &[w.0, 0, 0, 0, OUT, BUF + 0x100, 0, 0, 0]);
    assert_eq!(t.call(zero_write), NtStatus::SUCCESS, "a zero-length write completes at once (D264)");
    assert!(crate::pipes::poll_ready(&job.file, PollOp::Read(0)).is_none(), "a zero-length write does not end it");
    t.m.write(BUF + 0x100, b"hello").unwrap();
    let write5 = RawCall::new(Sysno::NtWriteFile, &[w.0, 0, 0, 0, OUT, BUF + 0x100, 5, 0, 0]);
    assert_eq!(t.call(write5), NtStatus::PENDING);
    let wjob = fake.jobs.lock().unwrap().remove(0);
    let wfile = wjob.file.clone();
    (&wfile.file).write_all(b"hello").unwrap();
    let (result, staging) = crate::pipes::poll_ready(&job.file, PollOp::Read(0)).expect("data came");
    assert_eq!(result, Ok((NtStatus::SUCCESS, 0)));
    let c = pending::Completion { id: job.job.id, result, staging };
    assert_eq!(t.b.complete_request(c, &mut Mem(&t.m)).unwrap().status, NtStatus::SUCCESS);
    let c = pending::Completion { id: wjob.job.id, result: Ok((NtStatus::SUCCESS, 5)), staging: b"hello".to_vec() };
    t.b.complete_request(c, &mut Mem(&t.m)).unwrap();
    assert_eq!(t.local(r).1[5], 5, "the bytes stay queued");
    // With data queued: complete before the call returns, nothing consumed.
    assert_eq!(t.call(zero), NtStatus::SUCCESS);
    assert!(fake.jobs.lock().unwrap().is_empty());
    assert_eq!(t.local(r).1[5], 5);
    // A pending zero read when the writer closes: 109.
    let f = t.file_object(r);
    let mut buf = [0u8; 8];
    (&f.file).read_exact(&mut buf[..5]).unwrap();
    assert_eq!(t.call(zero), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    assert_eq!(t.close(w), NtStatus::SUCCESS);
    drop((wfile, wjob));
    let r_ = crate::pipes::poll_ready(&job.file, PollOp::Read(0)).map(|r| r.0);
    assert_eq!(r_, Some(Err(NtStatus::PIPE_BROKEN)));
    // After the close it fails at once.
    assert_eq!(t.call(zero), NtStatus::PIPE_BROKEN);
}

#[test]
fn a_blocking_zero_length_read_blocks_until_data() {
    // Observed: still blocked at 500 ms, then TRUE with 0, the data queued.
    let mut t = T::new("npipe-zero-sync");
    let (r, w) = t.anon(Create::default());
    let f = t.file_object(r);
    let reader = std::thread::spawn(move || crate::pipes::read(&f, 0).map(|_| ()));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(!reader.is_finished(), "it waits");
    assert_eq!(t.write(w, b"ab", None), NtStatus::SUCCESS);
    assert_eq!(reader.join().unwrap(), Ok(()));
    assert_eq!(t.local(r).1[5], 2, "nothing consumed");
    // The same through a named byte pipe and a message pipe's empty message.
    let (_, s) = t.server("z", Create { pipe_type: MSG, read_mode: pipe::MESSAGE_MODE, ..dup(1) });
    let (_, c) = t.client("z", DUPLEX, SYNC);
    assert_eq!(t.set_pipe(c, pipe::MESSAGE_MODE, 0, 8), NtStatus::SUCCESS);
    let fc = t.file_object(c);
    let reader = std::thread::spawn(move || crate::pipes::read(&fc, 0).map(|_| ()));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(!reader.is_finished());
    assert_eq!(t.write(s, b"", None), NtStatus::SUCCESS, "an empty message");
    assert_eq!(reader.join().unwrap(), Ok(()), "an empty message completes it with 0 (observed)");
}

#[test]
fn wait_named_pipe_answers_as_observed() {
    let mut t = T::new("npipe-wait");
    let root = t.pipe_root();
    assert_eq!(t.wait_pipe(root, "w", Some(-100_000)), NtStatus::OBJECT_NAME_NOT_FOUND, "no pipe: at once");
    let (_, s) = t.server("w", Create { access: DUPLEX, ..dup(1) });
    assert_eq!(t.wait_pipe(root, "W", Some(-100_000)), NtStatus::SUCCESS, "listening");
    let (_, _c) = t.client("w", RW, SYNC);
    let start = std::time::Instant::now();
    assert_eq!(t.wait_pipe(root, "w", Some(-500_000)), NtStatus::IO_TIMEOUT, "busy: 121 after the timeout");
    assert!(start.elapsed() >= std::time::Duration::from_millis(45));
    // The pipe's default timeout, from its first instance (kernelbase
    // passes 50 ms for nDefaultTimeOut 0, documented).
    t.set_name(0, r"\??\pipe\d");
    t.m.write_u64(super::m9_pipes::TIMEOUT, (-800_000i64) as u64).unwrap();
    let c = RawCall::new(
        Sysno::NtCreateNamedPipeFile,
        &[
            OUT,
            DUPLEX as u64,
            OA,
            IOSB,
            3,
            disp::FILE_OPEN_IF as u64,
            SYNC as u64,
            0,
            0,
            0,
            1,
            0,
            0,
            super::m9_pipes::TIMEOUT,
        ],
    );
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    let (_, _dc) = t.client("d", RW, SYNC);
    let start = std::time::Instant::now();
    assert_eq!(t.wait_pipe(root, "d", None), NtStatus::IO_TIMEOUT);
    let took = start.elapsed();
    assert!(took >= std::time::Duration::from_millis(75) && took < std::time::Duration::from_secs(5), "{took:?}");
    // Bad input, the wrong object, an event.
    assert_eq!(t.fsctl(root, pipe::FSCTL_PIPE_WAIT, &[0; 8], 0), NtStatus::INVALID_PARAMETER);
    let mut odd = vec![0u8; 14];
    odd[8] = 3;
    odd.extend([b'w', 0, 0]);
    assert_eq!(t.fsctl(root, pipe::FSCTL_PIPE_WAIT, &odd, 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.wait_pipe(root, "", Some(-1)), NtStatus::OBJECT_NAME_INVALID);
    assert_eq!(t.wait_pipe(s, "w", Some(-1)), NtStatus::INVALID_PARAMETER, "not the pipe root");
    assert_eq!(t.wait_pipe(Handle(0x7FF0), "w", Some(-1)), NtStatus::INVALID_HANDLE);
    let ev = RawCall::new(
        Sysno::NtFsControlFile,
        &[root.0, 0x7FF4, 0, 0, IOSB, pipe::FSCTL_PIPE_WAIT as u64, INPUT, 16, 0, 0],
    );
    assert_eq!(t.call(ev), NtStatus::NOT_IMPLEMENTED);
    // Bad pointers: the input past the mapping.
    let bad =
        RawCall::new(Sysno::NtFsControlFile, &[root.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_WAIT as u64, RO, 16, 0, 0]);
    assert_eq!(t.call(bad), NtStatus::ACCESS_VIOLATION);
    let huge = RawCall::new(
        Sysno::NtFsControlFile,
        &[root.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_WAIT as u64, INPUT, 1 << 40, 0, 0],
    );
    assert_eq!(t.call(huge), NtStatus::INVALID_PARAMETER);
    let null_iosb =
        RawCall::new(Sysno::NtFsControlFile, &[root.0, 0, 0, 0, 0, pipe::FSCTL_PIPE_WAIT as u64, INPUT, 16, 0, 0]);
    assert_ne!(t.call(null_iosb), NtStatus::SUCCESS);
}

#[test]
fn two_layers_on_one_prefix_share_names_and_another_prefix_does_not() {
    // Independent roots in one prefix see one pipe namespace; a name is not
    // found from another prefix (D284).
    let mut a = T::new("npipe-reach-a");
    let mut b = T::new("npipe-reach-b");
    let shared = a._dirs.path(".pipes");
    let mut c = {
        let dirs = Dirs::new("npipe-reach-c");
        let vfs = Vfs::new(&Roots { drive_c: &dirs.base, system32: None, work: None }).unwrap();
        assert!(vfs.set_pipe_root(&shared));
        let streams = Streams::new(Box::new(&b""[..]), Box::new(Capture::default()), Box::new(Capture::default()));
        let m = VecMemory::new();
        m.map(BUF, 0x1_0000).map(IOSB, 16).map(OUT, 16).map(OA, 0x100).map(NAME, 0x1000);
        T { b: NtLayer::new(streams, vfs, SYSTEM), m, out: Capture::default(), err: Capture::default(), _dirs: dirs }
    };
    let (_, s) = a.server("reach", dup(1));
    let (st, cl) = c.client("reach", RW, SYNC);
    assert_eq!(st, NtStatus::SUCCESS, "the same prefix");
    assert_eq!(c.write(cl, b"across", None), NtStatus::SUCCESS);
    assert_eq!(a.read(s, 16, None), (NtStatus::SUCCESS, b"across".to_vec()));
    assert_eq!(b.client("reach", RW, SYNC).0, NtStatus::OBJECT_NAME_NOT_FOUND, "another prefix");
}

#[test]
fn a_full_handle_table_rolls_back_a_named_create_and_open() {
    let mut t = T::new("npipe-rollback");
    let mut fillers = Vec::new();
    while t.b.handles().len() < crate::handles::HandleTable::DEFAULT_LIMIT {
        fillers.push(t.b.handles.insert(Object::NullDevice(crate::handles::DeviceFile::default()), Access(0)).unwrap());
    }
    assert_eq!(t.server("r", dup(1)).0, NtStatus::INSUFFICIENT_RESOURCES);
    t.b.handles.remove(fillers.pop().unwrap()).unwrap();
    let (st, _s) = t.server("r", dup(1));
    assert_eq!(st, NtStatus::SUCCESS, "the refused instance left no slot behind");
    assert_eq!(t.client("r", RW, SYNC).0, NtStatus::INSUFFICIENT_RESOURCES);
    t.b.handles.remove(fillers.pop().unwrap()).unwrap();
    let (st, c) = t.client("r", RW, SYNC);
    assert_eq!(st, NtStatus::SUCCESS, "a refused client left the instance listening");
    assert_eq!(t.write(c, b"ok", None), NtStatus::SUCCESS);
}
