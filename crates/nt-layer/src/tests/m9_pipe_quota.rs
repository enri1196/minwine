//! M9 Task 15 fix (D285, D286): the quota of a named pipe write, its
//! pending, and message fragments, over `VecMemory` and on the file objects
//! the blocking executor and the reactor use: a write that fits completes at
//! once, a larger one waits for the reader with every byte visible, the
//! reader's close, a disconnect and a cancel end it, `PIPE_NOWAIT` writes
//! nothing that does not fit, a message above the old cap and above 65,536
//! bytes reads as one message with `STATUS_BUFFER_OVERFLOW` for a short
//! buffer, a cut message ends early, and two writers never interleave.

use std::time::{Duration, Instant};

use nt_types::file::pipe;

use nt_types::abi::{FilePipePeekBuffer, Plain};

use super::m9_pipes::{Create, Fake, Mem, PEEK};
use super::*;
use crate::pipes::{PipeWrite, WriteStep};

const DUPLEX: u32 = RW | acc::FILE_READ_ATTRIBUTES | acc::FILE_WRITE_ATTRIBUTES;
const MSG: u32 = pipe::MESSAGE_TYPE;

fn dup(quota: u32, message: bool) -> Create {
    Create {
        access: DUPLEX,
        disposition: disp::FILE_OPEN_IF,
        quota,
        pipe_type: if message { MSG } else { 0 },
        read_mode: if message { pipe::MESSAGE_MODE } else { 0 },
        ..Create::default()
    }
}

fn pattern(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u32).wrapping_mul(7).wrapping_add(seed as u32 + (i as u32 >> 8)) as u8).collect()
}

impl T {
    fn qserver(&mut self, name: &str, c: Create) -> Handle {
        let (s, h) = self.create_pipe(0, &format!(r"\??\pipe\{name}"), c);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }

    fn qclient(&mut self, name: &str, options: u32) -> Handle {
        let (s, h) = self.create(0, &format!(r"\??\pipe\{name}"), DUPLEX, disp::FILE_OPEN, options);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }

    fn fo(&self, h: Handle) -> Arc<FileObject> {
        match &self.b.handles.get(h).unwrap().object {
            Object::File(f) => f.clone(),
            _ => panic!("a file"),
        }
    }

    fn lwords(&mut self, h: Handle) -> Vec<u32> {
        assert_eq!(self.query_file(h, nt_types::file::info_class::FILE_PIPE_LOCAL_INFORMATION, 40), NtStatus::SUCCESS);
        self.words(10)
    }
}

/// A blocking write on another thread, as the blocking executor runs it.
fn write_on_thread(f: Arc<FileObject>, data: Vec<u8>) -> std::thread::JoinHandle<Result<usize, NtStatus>> {
    std::thread::spawn(move || crate::pipes::write(&f, &data))
}

fn read_all(f: &FileObject, mut want: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while want > 0 {
        match crate::pipes::read(f, want).unwrap() {
            crate::files::ReadResult::Data(d) | crate::files::ReadResult::Partial(d) => {
                want -= d.len();
                out.extend(d);
            }
            crate::files::ReadResult::EndOfFile => break,
        }
    }
    out
}

fn finished_within<T>(h: &std::thread::JoinHandle<T>, d: Duration) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if h.is_finished() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    h.is_finished()
}

#[test]
fn a_write_that_fits_completes_at_once_and_a_larger_one_waits_for_the_reader() {
    let mut t = T::new("quota-byte");
    let s = t.qserver("q", dup(4096, false));
    let c = t.qclient("q", SYNC);
    // Fits: 4,096 into an empty 4,096-byte pipe completes at once (observed).
    let first = pattern(4096, 1);
    assert_eq!(t.write(c, &first, None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 4096);
    assert_eq!(t.lwords(c)[7], 0, "WriteQuotaAvailable: the quota less the bytes in flight (observed 0)");
    // Larger than the free quota: it waits, every byte already visible.
    let second = pattern(5000, 2);
    let w = write_on_thread(t.fo(c), second.clone());
    assert!(!finished_within(&w, Duration::from_millis(150)), "it waits for the reader");
    assert_eq!(t.peek(s, 16), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.peeked().read_data_available, 9096, "all of it is available (observed 4,097 of 4,097)");
    assert_eq!(t.lwords(s)[5], 9096, "ReadDataAvailable");
    let fs = t.fo(s);
    assert_eq!(read_all(&fs, 4096), first);
    assert!(!finished_within(&w, Duration::from_millis(100)), "5,000 unread is more than the quota");
    let got = read_all(&fs, 904);
    assert!(finished_within(&w, Duration::from_secs(2)), "4,096 unread fits: it completes");
    assert_eq!(w.join().unwrap(), Ok(5000), "its whole count");
    let mut rest = got;
    rest.extend(read_all(&fs, 4096));
    assert_eq!(rest, second, "every byte in order");
    assert_eq!(t.lwords(c)[7], 4096);
}

#[test]
fn a_zero_quota_buffers_nothing() {
    let mut t = T::new("quota-zero");
    let s = t.qserver("z", dup(0, false));
    let c = t.qclient("z", SYNC);
    let w = write_on_thread(t.fo(c), b"0123456789".to_vec());
    assert!(!finished_within(&w, Duration::from_millis(100)));
    assert_eq!(read_all(&t.fo(s), 5), b"01234");
    assert!(!finished_within(&w, Duration::from_millis(100)), "5 still unread");
    assert_eq!(read_all(&t.fo(s), 5), b"56789");
    assert!(finished_within(&w, Duration::from_secs(2)));
    assert_eq!(w.join().unwrap(), Ok(10));
}

#[test]
fn a_large_message_pends_and_reads_as_one_message() {
    let mut t = T::new("quota-message");
    let s = t.qserver("m", dup(4096, true));
    let c = t.qclient("m", SYNC);
    let msg = pattern(10_000, 3);
    let w = write_on_thread(t.fo(c), msg.clone());
    assert!(!finished_within(&w, Duration::from_millis(150)), "observed pending at 300 ms");
    assert_eq!(t.peek(s, 16 + 3), NtStatus::BUFFER_OVERFLOW);
    let p = t.peeked();
    let words = (p.read_data_available, p.number_of_messages, p.message_length);
    assert_eq!(words, (10_000, 1, 10_000), "observed: 10,000 available, one message");
    assert_eq!(t.m.read_vec(PEEK + FilePipePeekBuffer::SIZE as u64, 3).unwrap(), msg[..3]);
    // A short read: ERROR_MORE_DATA with the buffer filled, still pending.
    let (st, head) = t.read_any(s, 3);
    assert_eq!((st, head.as_slice()), (NtStatus::BUFFER_OVERFLOW, &msg[..3]));
    assert!(!finished_within(&w, Duration::from_millis(100)), "9,997 unread");
    let (st, rest) = t.read_any(s, 10_000);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(rest, msg[3..]);
    assert!(finished_within(&w, Duration::from_secs(2)));
    assert_eq!(w.join().unwrap(), Ok(10_000), "observed: success, 10,000");
    // Messages of any size round the old cap: 0, CAP and CAP + 1 bytes.
    for n in [0, crate::named::CAP, crate::named::CAP + 1] {
        let data = pattern(n, 4);
        let w = write_on_thread(t.fo(c), data.clone());
        let fs = t.fo(s);
        let got = match crate::pipes::read(&fs, n + 10) {
            Ok(crate::files::ReadResult::Data(d)) => d,
            other => panic!("{other:?}"),
        };
        assert_eq!(got, data, "{n} bytes as one message");
        assert_eq!(w.join().unwrap(), Ok(n));
    }
}

#[test]
fn a_message_above_the_socket_buffer_and_the_old_cap_reads_whole() {
    // D284 capped a message at the sender's socket buffer (wmem_max,
    // doubled); D285 takes any size.
    let mut t = T::new("quota-huge");
    let s = t.qserver("h", dup(4096, true));
    let c = t.qclient("h", SYNC);
    let cap = sys::socket::send_buffer(&t.fo(c).file).unwrap();
    let n = cap + 3 * crate::named::CAP + 17;
    let msg = pattern(n, 5);
    let w = write_on_thread(t.fo(c), msg.clone());
    let fs = t.fo(s);
    // A short read of a fragmented message: 234 with the buffer filled.
    let head = match crate::pipes::read(&fs, 70_000).unwrap() {
        crate::files::ReadResult::Partial(d) => d,
        other => panic!("{other:?}"),
    };
    assert_eq!(head, msg[..70_000]);
    assert_eq!(t.peek(s, 16), NtStatus::BUFFER_OVERFLOW);
    assert_eq!(t.peeked().message_length as usize, n - 70_000, "the rest of the message");
    let rest = match crate::pipes::read(&fs, n).unwrap() {
        crate::files::ReadResult::Data(d) => d,
        other => panic!("{other:?}"),
    };
    assert!(rest == msg[70_000..], "one message, every byte in order");
    assert!(finished_within(&w, Duration::from_secs(5)));
    assert_eq!(w.join().unwrap(), Ok(n));
    // Byte read mode strips the records' headers across messages.
    assert_eq!(t.set_pipe(s, pipe::BYTE_STREAM_MODE, 0, 8), NtStatus::SUCCESS);
    let a = pattern(crate::named::CAP + 5, 6);
    let w = write_on_thread(t.fo(c), a.clone());
    let got = read_all(&fs, a.len());
    assert!(got == a);
    assert_eq!(w.join().unwrap(), Ok(a.len()));
}

#[test]
fn pipe_nowait_writes_whole_what_fits_and_else_nothing() {
    for message in [false, true] {
        let mut t = T::new(if message { "quota-nowait-m" } else { "quota-nowait-b" });
        let s = t.qserver("n", dup(4096, message));
        let c = t.qclient("n", SYNC);
        assert_eq!(t.set_pipe(c, 0, 1, 8), NtStatus::SUCCESS);
        assert_eq!(t.write(c, &pattern(1000, 7), None), NtStatus::SUCCESS);
        assert_eq!(t.info(), 1000);
        assert_eq!(t.write(c, &pattern(3097, 7), None), NtStatus::SUCCESS);
        assert_eq!(t.info(), 0, "one more than free: nothing (observed for anonymous ends)");
        assert_eq!(t.write(c, &pattern(3096, 7), None), NtStatus::SUCCESS);
        assert_eq!(t.info(), 3096, "exactly free: whole");
        assert_eq!(t.write(c, b"x", None), NtStatus::SUCCESS);
        assert_eq!(t.info(), 0, "full");
        assert_eq!(t.write(c, &pattern(8192, 7), None), NtStatus::SUCCESS);
        assert_eq!(t.info(), 0);
        assert_eq!(t.lwords(s)[5], 4096);
    }
}

#[test]
fn the_readers_close_and_a_disconnect_end_a_waiting_write() {
    let mut t = T::new("quota-ends");
    let s = t.qserver("e", dup(4096, false));
    let c = t.qclient("e", SYNC);
    let w = write_on_thread(t.fo(c), pattern(10_000, 8));
    assert!(!finished_within(&w, Duration::from_millis(100)));
    let _ = read_all(&t.fo(s), 1000);
    assert_eq!(t.close(s), NtStatus::SUCCESS);
    assert!(finished_within(&w, Duration::from_secs(2)), "woken by the close");
    assert_eq!(w.join().unwrap(), Err(NtStatus::PIPE_BROKEN), "observed for an anonymous end (D283)");
    // A disconnect: STATUS_PIPE_DISCONNECTED.
    let s = t.qserver("d", dup(4096, true));
    let c = t.qclient("d", SYNC);
    let w = write_on_thread(t.fo(c), pattern(10_000, 9));
    assert!(!finished_within(&w, Duration::from_millis(100)));
    assert_eq!(
        t.call(RawCall::new(
            Sysno::NtFsControlFile,
            &[s.0, 0, 0, 0, IOSB, pipe::FSCTL_PIPE_DISCONNECT as u64, 0, 0, 0, 0],
        )),
        NtStatus::SUCCESS
    );
    assert!(finished_within(&w, Duration::from_secs(2)));
    assert_eq!(w.join().unwrap(), Err(NtStatus::PIPE_DISCONNECTED));
}

#[test]
fn an_overlapped_write_pends_on_the_reactor_and_steps_to_its_end() {
    let mut t = T::new("quota-async");
    let fake = Arc::new(Fake::default());
    t.b.set_executor(fake.clone());
    let s = t.qserver("a", dup(4096, false));
    let c = t.qclient("a", 0);
    let data = pattern(10_000, 10);
    t.m.write(BUF, &data).unwrap();
    let write = RawCall::new(Sysno::NtWriteFile, &[c.0, 0, 0, 0, IOSB, BUF, 10_000, 0, 0]);
    assert_eq!(t.call(write), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    assert!(crate::pipes::write_op(&job.file, &job.job.operation));
    let pending::Operation::Write { data: staged, .. } = &job.job.operation else { panic!() };
    let staged = staged.clone();
    let mut pw = PipeWrite::new(staged);
    let step = crate::pipes::write_step(&job.file, &mut pw);
    let WriteStep::Drain { map, offset, val } = step else { panic!("{step:?}") };
    assert!(pw.fully_sent(), "every byte in the socket");
    assert_eq!(map.u32_at(offset).load(std::sync::atomic::Ordering::SeqCst), val);
    let fs = t.fo(s);
    let _ = read_all(&fs, 5000);
    assert_ne!(map.u32_at(offset).load(std::sync::atomic::Ordering::SeqCst), val, "a read changes the word");
    assert!(matches!(crate::pipes::write_step(&job.file, &mut pw), WriteStep::Drain { .. }), "5,000 unread");
    let _ = read_all(&fs, 904);
    let WriteStep::Done(result) = crate::pipes::write_step(&job.file, &mut pw) else { panic!() };
    assert_eq!(result, Ok((NtStatus::SUCCESS, 10_000)));
    let c = pending::Completion { id: job.job.id, result, staging: pw.into_data() };
    assert_eq!(t.b.complete_request(c, &mut Mem(&t.m)).unwrap().status, NtStatus::SUCCESS);
    assert_eq!(t.info(), 10_000);
    // A cancel of a waiting write: STATUS_CANCELLED; what was sent stays.
    let _ = read_all(&fs, 4096);
    assert_eq!(t.call(write), NtStatus::PENDING);
    let job = fake.jobs.lock().unwrap().remove(0);
    let pending::Operation::Write { data: staged, .. } = &job.job.operation else { panic!() };
    let staged = staged.clone();
    let mut pw = PipeWrite::new(staged);
    assert!(matches!(crate::pipes::write_step(&job.file, &mut pw), WriteStep::Drain { .. }));
    assert_eq!(crate::pipes::write_cancel(&job.file, &mut pw), Err(NtStatus::CANCELLED));
    assert_eq!(t.lwords(s)[5], 10_000, "the bytes sent stay readable (D285)");
}

#[test]
fn a_cancel_in_the_middle_of_a_message_cuts_it_and_the_next_message_reads() {
    let mut t = T::new("quota-cut");
    let s = t.qserver("x", dup(4096, true));
    let c = t.qclient("x", 0);
    let fc = t.fo(c);
    // Larger than the socket takes: the write stops on a full socket.
    let n = sys::socket::send_buffer(&fc.file).unwrap() + 4 * crate::named::CAP;
    let mut pw = PipeWrite::new(pattern(n, 11));
    let step = crate::pipes::write_step(&fc, &mut pw);
    assert!(matches!(step, WriteStep::Writable), "{step:?}");
    assert!(pw.sending());
    assert_eq!(crate::pipes::write_cancel(&fc, &mut pw), Err(NtStatus::CANCELLED));
    // The reader gets the part that was sent as the message, then the next.
    let fs = t.fo(s);
    let next = pattern(100, 12);
    let w = write_on_thread(t.fo(c), next.clone());
    let cut = match crate::pipes::read(&fs, n).unwrap() {
        crate::files::ReadResult::Data(d) => d,
        other => panic!("{other:?}"),
    };
    assert!(cut.len() < n && cut.len() >= crate::named::CAP, "{}", cut.len());
    assert!(cut[..] == pattern(n, 11)[..cut.len()]);
    match crate::pipes::read(&fs, 1000).unwrap() {
        crate::files::ReadResult::Data(d) => assert_eq!(d, next),
        other => panic!("{other:?}"),
    }
    assert_eq!(w.join().unwrap(), Ok(100));
    assert_eq!(t.lwords(s)[5], 0, "nothing left in flight");
}

#[test]
fn two_writers_of_one_end_never_interleave_a_messages_records() {
    // Two file objects on one connection, as a transferred end makes in
    // another process (D285, D286): each sends large and small messages.
    let mut t = T::new("quota-interleave");
    let s = t.qserver("i", dup(1 << 20, true));
    let c = t.qclient("i", SYNC);
    let fc = t.fo(c);
    let ne = fc.pipe.as_ref().unwrap().named.as_ref().unwrap();
    let (key, slot, generation) = ne.flow_identity().expect("a client's flow block");
    let root = t.b.vfs.pipe_root().unwrap();
    let twin_end =
        crate::named::NamedEnd::transferred(true, false, ne.config, Some((root, &key, slot, generation))).unwrap();
    let mut twin = FileObject::new(fc.file.try_clone().unwrap(), crate::vfs::NtPath::NamedPipeRoot, false, SYNC, None);
    let p = fc.pipe.as_ref().unwrap();
    twin.pipe = Some(crate::handles::PipeState {
        server: false,
        server_reads: p.server_reads,
        inbound_quota: p.inbound_quota,
        outbound_quota: p.outbound_quota,
        max_instances: p.max_instances,
        client: std::sync::Mutex::new(None),
        instance: 0,
        named: Some(twin_end),
        ids: crate::handles::PipeIds::default(),
        attributes: std::sync::Mutex::default(),
    });
    let twin = Arc::new(twin);
    let sizes = [3 * crate::named::CAP + 11, 10, crate::named::CAP + 1, 0, 2 * crate::named::CAP];
    let spawn = |f: Arc<FileObject>, fill: u8| {
        std::thread::spawn(move || {
            for round in 0..10 {
                for n in sizes {
                    crate::pipes::write(&f, &vec![fill.wrapping_add(round); n]).unwrap();
                }
            }
        })
    };
    let a = spawn(fc.clone(), 0x10);
    let b = spawn(twin, 0x80);
    let fs = t.fo(s);
    let mut seen = 0;
    while seen < 2 * 10 * sizes.len() {
        let d = match crate::pipes::read(&fs, 4 * crate::named::CAP).unwrap() {
            crate::files::ReadResult::Data(d) => d,
            other => panic!("{other:?}"),
        };
        assert!(sizes.contains(&d.len()), "a whole message: {}", d.len());
        assert!(d.iter().all(|&x| x == d.first().copied().unwrap_or(0)), "one writer's bytes");
        seen += 1;
    }
    a.join().unwrap();
    b.join().unwrap();
}

#[test]
fn flush_waits_for_the_reader() {
    let mut t = T::new("quota-flush");
    let s = t.qserver("f", dup(4096, false));
    let c = t.qclient("f", SYNC);
    assert_eq!(t.write(c, b"abc", None), NtStatus::SUCCESS);
    let fc = t.fo(c);
    let flush = std::thread::spawn(move || crate::pipes::flush(&fc));
    assert!(!finished_within(&flush, Duration::from_millis(100)), "3 bytes unread");
    let _ = read_all(&t.fo(s), 3);
    assert!(finished_within(&flush, Duration::from_secs(2)));
    assert_eq!(flush.join().unwrap(), Ok(()));
}
