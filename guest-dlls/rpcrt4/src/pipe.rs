//! The named pipe that carries `ncalrpc` (D964): an owned end of one, which
//! sends and receives PDUs.

use rpc::pdu;
use rpc::status::*;

use crate::handle::Handle;
use crate::imports as k;
use crate::ptr::{GuestPtr, start_of, start_of_mut};
use crate::text::Bytes;

/// `INVALID_HANDLE_VALUE`.
const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);
/// `GENERIC_READ | GENERIC_WRITE`, `OPEN_EXISTING`.
const GENERIC_RW: u32 = 0xC000_0000;
const OPEN_EXISTING: u32 = 3;
const ERROR_PIPE_BUSY: u32 = 231;

/// One end of a pipe, closed when dropped.
#[derive(Debug)]
pub(crate) struct Pipe(Handle);

impl Drop for Pipe {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

impl Pipe {
    fn opened(h: Handle) -> Option<Pipe> {
        // `then`, not `then_some`: that would close the invalid handle.
        (!h.is_null() && h != INVALID_HANDLE_VALUE).then(|| Pipe(h))
    }

    /// The client's end of a new connection to the endpoint's pipe (D964).
    pub(crate) fn connect(endpoint: &[u16]) -> Result<Pipe, u32> {
        let name = rpc::strbind::pipe_name(endpoint, &crate::heap())?;
        for _ in 0..20 {
            let h = k::CreateFileW(start_of(&name), GENERIC_RW, 0, GuestPtr::null(), OPEN_EXISTING, 0, Handle::NULL);
            if let Some(pipe) = Pipe::opened(h) {
                return Ok(pipe);
            }
            if k::GetLastError() != ERROR_PIPE_BUSY {
                return Err(RPC_S_SERVER_UNAVAILABLE);
            }
            k::WaitNamedPipeW(start_of(&name), 1000);
        }
        Err(RPC_S_SERVER_TOO_BUSY)
    }

    /// Send one PDU fragment; false when the other end is gone.
    pub(crate) fn send(&self, mut fragment: &[u8]) -> bool {
        while !fragment.is_empty() {
            let mut n = 0;
            let ok = k::WriteFile(self.0, start_of(fragment), fragment.len() as u32, GuestPtr::of(&mut n), 0);
            if ok == 0 || n == 0 {
                return false;
            }
            fragment = &fragment[n as usize..];
        }
        true
    }

    /// Receive one PDU fragment: the common header, then the rest its
    /// `frag_length` gives. `None` when the pipe ends, the length is bad, or
    /// there is no memory for it.
    pub(crate) fn recv(&self) -> Option<Bytes> {
        let mut fragment = Bytes::new_in(crate::heap());
        self.fill(&mut fragment, pdu::HEADER)?;
        let len = pdu::frag_len(&fragment)?;
        if len < pdu::HEADER {
            return None;
        }
        self.fill(&mut fragment, len)?;
        Some(fragment)
    }

    /// Receive the bytes that `buffer` lacks to be `len` long.
    fn fill(&self, buffer: &mut Bytes, len: usize) -> Option<()> {
        let mut at = buffer.len();
        buffer.try_reserve(len - at).ok()?;
        buffer.resize(len, 0);
        while at < len {
            let mut n = 0;
            let left = &mut buffer[at..];
            let ok = k::ReadFile(self.0, start_of_mut(left), left.len() as u32, GuestPtr::of(&mut n), 0);
            if ok == 0 || n == 0 {
                return None;
            }
            at += n as usize;
        }
        Some(())
    }
}

/// The server's end. The i686 build has no server (D1148).
#[cfg(not(target_arch = "x86"))]
impl Pipe {
    /// A new instance of the pipe `name`, for a client to connect to. `first`:
    /// there must be no other one; else the error.
    pub(crate) fn instance(name: &[u16], first: bool) -> Result<Pipe, u32> {
        /// `PIPE_ACCESS_DUPLEX`, `FILE_FLAG_FIRST_PIPE_INSTANCE`,
        /// `PIPE_UNLIMITED_INSTANCES`.
        const DUPLEX: u32 = 3;
        const FIRST: u32 = 0x8_0000;
        const UNLIMITED: u32 = 255;
        const BUFFER: u32 = 0x1_0000;
        let mode = DUPLEX | if first { FIRST } else { 0 };
        let h = k::CreateNamedPipeW(start_of(name), mode, 0, UNLIMITED, BUFFER, BUFFER, 0, GuestPtr::null());
        Pipe::opened(h).ok_or_else(k::GetLastError)
    }

    /// Wait for a client; false when it was gone again at once.
    pub(crate) fn accept(&self) -> bool {
        const ERROR_PIPE_CONNECTED: u32 = 535;
        k::ConnectNamedPipe(self.0, 0) != 0 || k::GetLastError() == ERROR_PIPE_CONNECTED
    }

    /// Its handle, valid while this lives.
    pub(crate) fn handle(&self) -> Handle {
        self.0
    }

    /// Hand the pipe to another thread, which takes it with
    /// [`from_raw`](Self::from_raw).
    pub(crate) fn into_raw(self) -> Handle {
        let h = self.0;
        core::mem::forget(self);
        h
    }

    pub(crate) fn from_raw(h: Handle) -> Pipe {
        Pipe(h)
    }
}

/// The process id of the client on the server's end `pipe`; 0 when it is not
/// known.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn client_pid(pipe: Handle) -> u32 {
    const FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE: u32 = 0x0011_0030;
    let mut status = [0u64; 2];
    let mut pid = 0u32;
    let name = b"ClientProcessId\0";
    let failed = k::NtFsControlFile(
        pipe,
        Handle::NULL,
        0,
        0,
        GuestPtr::of(&mut status),
        FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE,
        start_of(name),
        name.len() as u32,
        GuestPtr::of(&mut pid).cast(),
        4,
    );
    if failed == 0 { pid } else { 0 }
}
