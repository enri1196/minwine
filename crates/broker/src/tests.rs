use std::io::Write;
use std::sync::{Arc, Mutex};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, NtRequest};
use nt_types::{Handle, NtStatus};

use super::*;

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

fn broker() -> (Broker, Capture, Capture) {
    let (out, err) = (Capture::default(), Capture::default());
    let b = Broker::new(Box::new(AllowAll), Streams { stdout: Box::new(out.clone()), stderr: Box::new(err.clone()) });
    (b, out, err)
}

const CTX: CallCtx = CallCtx { pid: 1, tid: 1 };

fn write(file: Handle, data: &[u8]) -> NtRequest {
    NtRequest::WriteFile { file, io_status: GuestPtr::new(0x1000), data: data.to_vec(), byte_offset: None, key: None }
}

#[test]
fn std_handles_have_fixed_values() {
    let (b, _, _) = broker();
    assert_eq!(b.handles().len(), 3);
    for h in [STD_INPUT, STD_OUTPUT, STD_ERROR] {
        assert!(b.handles().get(h).is_ok());
    }
}

#[test]
fn write_to_stdout_and_stderr() {
    let (mut b, out, err) = broker();
    let r = b.handle(&CTX, write(STD_OUTPUT, b"hi"));
    assert_eq!(r, NtReply::Io { status: NtStatus::SUCCESS, information: 2, io_status: GuestPtr::new(0x1000) });
    b.handle(&CTX, write(STD_ERROR, b"oops"));
    assert_eq!(&*out.0.lock().unwrap(), b"hi");
    assert_eq!(&*err.0.lock().unwrap(), b"oops");
}

#[test]
fn write_errors() {
    let (mut b, out, _) = broker();
    assert_eq!(b.handle(&CTX, write(STD_INPUT, b"x")), NtReply::Status(NtStatus::ACCESS_DENIED));
    assert_eq!(b.handle(&CTX, write(Handle(0x400), b"x")), NtReply::Status(NtStatus::INVALID_HANDLE));
    assert_eq!(b.handle(&CTX, write(Handle::CURRENT_PROCESS, b"x")), NtReply::Status(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(b.handle(&CTX, write(Handle(u64::MAX - 5), b"x")), NtReply::Status(NtStatus::INVALID_HANDLE));
    assert!(out.0.lock().unwrap().is_empty());
}

#[test]
fn terminate_current_process() {
    let (mut b, _, _) = broker();
    let r = b.handle(&CTX, NtRequest::TerminateProcess { process: Handle::CURRENT_PROCESS, exit_status: 3 });
    assert_eq!(r, NtReply::ExitProcess { exit_status: 3 });
    assert_eq!(b.exit_status(), Some(3));
}

#[test]
fn terminate_other_targets() {
    let (mut b, _, _) = broker();
    let t = |b: &mut Broker, h| b.handle(&CTX, NtRequest::TerminateProcess { process: h, exit_status: 1 });
    assert_eq!(t(&mut b, Handle::NULL), NtReply::Status(NtStatus::SUCCESS));
    assert_eq!(t(&mut b, STD_OUTPUT), NtReply::Status(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(t(&mut b, Handle(0x7777_0000)), NtReply::Status(NtStatus::INVALID_HANDLE));
    assert_eq!(b.exit_status(), None);
}

#[derive(Debug)]
struct DenyWrites;
impl Policy for DenyWrites {
    fn check(&self, _: &CallCtx, req: &NtRequest) -> Result<(), NtStatus> {
        match req {
            NtRequest::WriteFile { .. } => Err(NtStatus::ACCESS_DENIED),
            _ => Ok(()),
        }
    }
}

#[test]
fn policy_runs_before_handler() {
    let out = Capture::default();
    let mut b =
        Broker::new(Box::new(DenyWrites), Streams { stdout: Box::new(out.clone()), stderr: Box::new(std::io::sink()) });
    assert_eq!(b.handle(&CTX, write(STD_OUTPUT, b"x")), NtReply::Status(NtStatus::ACCESS_DENIED));
    assert!(out.0.lock().unwrap().is_empty());
}
