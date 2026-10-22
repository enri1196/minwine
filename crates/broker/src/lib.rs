//! The broker: the trusted side of the gateway.
//!
//! It owns every resource the guest can name (handles, objects, files) and
//! receives only decoded, owned [`NtRequest`]s. It never touches guest memory
//! and never parses guest-supplied formats beyond what `nt-abi` decoded
//! (plan §8, invariant 8).
//!
//! Present (M0): handle table with the M3 rules, std stream objects,
//! `NtWriteFile` and `NtTerminateProcess` handlers, the policy hook.
//! Next (M3): file objects behind `openat2`, the virtual FS (plan §4.4),
//! `NtReadFile`, `NtCreateFile`, `NtClose`, information classes.

use std::io::Write;

use nt_abi::{NtReply, NtRequest};
use nt_types::{Handle, NtStatus};

pub mod handles;
pub mod policy;

pub use handles::{Access, HandleTable, Object, StdStream};
pub use policy::{AllowAll, Policy};

/// Identity of the calling guest thread. Set by the gateway from the channel
/// the call arrived on, never from guest data (plan §8, invariant 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallCtx {
    pub pid: u32,
    pub tid: u32,
}

/// Where the guest's std streams go on the host.
pub struct Streams {
    pub stdout: Box<dyn Write + Send>,
    pub stderr: Box<dyn Write + Send>,
}

impl std::fmt::Debug for Streams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Streams { .. }")
    }
}

impl Streams {
    /// The host process's own stdout and stderr.
    pub fn host() -> Self {
        Self { stdout: Box::new(std::io::stdout()), stderr: Box::new(std::io::stderr()) }
    }
}

/// Fixed handle values of the std streams, stored in the guest's
/// `RTL_USER_PROCESS_PARAMETERS` (plan §4.4).
pub const STD_INPUT: Handle = Handle(4);
pub const STD_OUTPUT: Handle = Handle(8);
pub const STD_ERROR: Handle = Handle(12);

/// Broker state for one guest process.
#[derive(Debug)]
pub struct Broker {
    handles: HandleTable,
    policy: Box<dyn Policy>,
    streams: Streams,
    exit_status: Option<u32>,
}

impl Broker {
    pub fn new(policy: Box<dyn Policy>, streams: Streams) -> Self {
        let mut handles = HandleTable::new(HandleTable::DEFAULT_LIMIT);
        let std = [
            (StdStream::Stdin, Access::READ, STD_INPUT),
            (StdStream::Stdout, Access::WRITE, STD_OUTPUT),
            (StdStream::Stderr, Access::WRITE, STD_ERROR),
        ];
        for (s, access, expected) in std {
            let h = handles.insert(Object::StdStream(s), access).expect("fresh table");
            debug_assert_eq!(h, expected);
        }
        Self { handles, policy, streams, exit_status: None }
    }

    /// The exit status recorded by `NtTerminateProcess`, if any.
    pub fn exit_status(&self) -> Option<u32> {
        self.exit_status
    }

    pub fn handles(&self) -> &HandleTable {
        &self.handles
    }

    /// Run policy and the handler for one request.
    pub fn handle(&mut self, ctx: &CallCtx, req: NtRequest) -> NtReply {
        if let Err(s) = self.policy.check(ctx, &req) {
            return NtReply::Status(s);
        }
        match req {
            NtRequest::TerminateProcess { process, exit_status } => self.terminate_process(process, exit_status),
            NtRequest::WriteFile { file, io_status, data, byte_offset: _, key: _ } => {
                match self.write_file(file, &data) {
                    Ok(n) => NtReply::Io { status: NtStatus::SUCCESS, information: n as u64, io_status },
                    Err(s) => NtReply::Status(s),
                }
            }
        }
    }

    fn terminate_process(&mut self, process: Handle, exit_status: u32) -> NtReply {
        if process == Handle::CURRENT_PROCESS {
            self.exit_status = Some(exit_status);
            return NtReply::ExitProcess { exit_status };
        }
        if process == Handle::NULL {
            // NtTerminateProcess(NULL, ...) terminates every other thread of
            // the current process and returns. With one thread, a no-op.
            return NtReply::Status(NtStatus::SUCCESS);
        }
        // Other processes are a non-goal (plan §1): any real handle is the
        // wrong object type, and anything else is invalid.
        match self.handles.get(process) {
            Ok(_) => NtReply::Status(NtStatus::OBJECT_TYPE_MISMATCH),
            Err(s) => NtReply::Status(s),
        }
    }

    fn write_file(&mut self, file: Handle, data: &[u8]) -> Result<usize, NtStatus> {
        if file.is_pseudo() {
            // A process or thread is not a file.
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        let entry = self.handles.get(file)?;
        if !entry.access.intersects(Access::WRITE) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let sink = match &entry.object {
            Object::StdStream(StdStream::Stdout) => &mut self.streams.stdout,
            Object::StdStream(StdStream::Stderr) => &mut self.streams.stderr,
            Object::StdStream(StdStream::Stdin) => return Err(NtStatus::ACCESS_DENIED),
        };
        // Synchronous I/O only (plan §1); the byte offset is meaningless on
        // a stream and ignored, as Windows does for pipes and consoles.
        sink.write_all(data).and_then(|()| sink.flush()).map_err(|e| match e.kind() {
            std::io::ErrorKind::BrokenPipe => NtStatus::PIPE_BROKEN,
            _ => NtStatus::INTERNAL_ERROR,
        })?;
        Ok(data.len())
    }
}

#[cfg(test)]
mod tests;
