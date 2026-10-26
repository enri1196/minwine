//! Broker calls the runtime makes on its own behalf: reading the exe and
//! DLL images, opening the current directory (D46), and its diagnostics
//! (`MinwineLog`, D66).
//!
//! They are ordinary `RawCall`s through the gateway, with their arguments
//! in a scratch region of guest memory, exactly as a guest would make them.
//! So the runtime never opens host files itself, and policy and the virtual
//! FS apply to it (plan M5: "the loader gets the exe and DLL bytes through
//! ordinary broker file requests").

use gateway::{CallCtx, Completion, NtGateway};
use guest_mem::{GuestMemory, GuestMemoryExt};
use nt_types::file::{access, options, share};
use nt_types::layout::{file_standard_information as fsi, object_attributes as oa};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

/// Size of the scratch region the caller provides.
pub const SCRATCH_SIZE: u64 = 0x1_0000;

const HANDLE_OUT: u64 = 0x00;
const IOSB: u64 = 0x10;
const INFO: u64 = 0x20;
const OA: u64 = 0x40;
const NAME: u64 = 0x80;
const NAME_BUF: u64 = 0x100;
const NAME_MAX: u64 = 0xF00;
const DATA: u64 = 0x1000;
const DATA_MAX: u64 = SCRATCH_SIZE - DATA;

/// Largest file the runtime reads (an image), so a hostile file cannot
/// make it allocate without bound.
pub const MAX_FILE: u64 = 256 << 20;

/// Makes broker calls with arguments in guest memory at `scratch`
/// (committed read-write, [`SCRATCH_SIZE`] bytes).
pub struct Client<'a> {
    pub gw: &'a dyn NtGateway,
    pub mem: &'a dyn GuestMemory,
    pub ctx: CallCtx,
    pub scratch: u64,
}

impl std::fmt::Debug for Client<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("scratch", &self.scratch).finish_non_exhaustive()
    }
}

impl Client<'_> {
    fn call(&self, nr: Sysno, args: &[u64]) -> NtStatus {
        match self.gw.call(self.ctx, &RawCall::new(nr, args)) {
            Completion::Return(s) => s,
            // The runtime never asks the broker to exit.
            Completion::ExitProcess(_) | Completion::ExitThread(_) => NtStatus::INTERNAL_ERROR,
            // The process is exiting: this thread goes no further (D72).
            Completion::Park => sys::park::park_now(),
        }
    }

    fn ok(s: NtStatus) -> Result<(), NtStatus> {
        if s.is_success() { Ok(()) } else { Err(s) }
    }

    /// `NtOpenFile` of an absolute NT path, synchronous, all sharing.
    pub fn open(&self, path: &str, desired: u32, open_options: u32) -> Result<Handle, NtStatus> {
        let name: Vec<u8> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
        if name.len() as u64 > NAME_MAX {
            return Err(NtStatus::NAME_TOO_LONG);
        }
        let s = self.scratch;
        let mut attrs = [0u8; oa::SIZE];
        attrs[oa::LENGTH..oa::LENGTH + 4].copy_from_slice(&(oa::SIZE as u32).to_le_bytes());
        attrs[oa::OBJECT_NAME..oa::OBJECT_NAME + 8].copy_from_slice(&(s + NAME).to_le_bytes());
        attrs[oa::ATTRIBUTES..oa::ATTRIBUTES + 4].copy_from_slice(&nt_types::file::OBJ_CASE_INSENSITIVE.to_le_bytes());
        let mut us = [0u8; 16];
        us[0..2].copy_from_slice(&(name.len() as u16).to_le_bytes());
        us[2..4].copy_from_slice(&(name.len() as u16).to_le_bytes());
        us[8..16].copy_from_slice(&(s + NAME_BUF).to_le_bytes());
        self.mem.write(s + OA, &attrs)?;
        self.mem.write(s + NAME, &us)?;
        self.mem.write(s + NAME_BUF, &name)?;
        let opts = open_options | options::FILE_SYNCHRONOUS_IO_NONALERT;
        Self::ok(self.call(
            Sysno::NtOpenFile,
            &[
                s + HANDLE_OUT,
                (desired | access::SYNCHRONIZE) as u64,
                s + OA,
                s + IOSB,
                share::VALID as u64,
                opts as u64,
            ],
        ))?;
        Ok(Handle(self.mem.read_u64(s + HANDLE_OUT)?))
    }

    pub fn close(&self, h: Handle) -> Result<(), NtStatus> {
        Self::ok(self.call(Sysno::NtClose, &[h.0]))
    }

    /// `MinwineCreateThread` (M6, D75): the new thread's handle, id and
    /// slot.
    pub fn create_thread(
        &self,
        access: u32,
        attributes: u32,
        flags: u32,
        start: u64,
    ) -> Result<(Handle, u32, u32), NtStatus> {
        let s = self.scratch;
        let args = [s + HANDLE_OUT, access as u64, attributes as u64, flags as u64, start, s + INFO];
        Self::ok(self.call(Sysno::MinwineCreateThread, &args))?;
        let h = Handle(self.mem.read_u64(s + HANDLE_OUT)?);
        let tid = self.mem.read_u64(s + INFO)?;
        let slot = self.mem.read_u32(s + INFO + 8)?;
        Ok((h, tid as u32, slot))
    }

    /// `NtTerminateThread` of a thread that has not started (to undo a
    /// creation).
    pub fn terminate_thread(&self, h: Handle, code: NtStatus) -> Result<(), NtStatus> {
        Self::ok(self.call(Sysno::NtTerminateThread, &[h.0, code.to_raw() as u64]))
    }

    /// The `EndOfFile` of an open file.
    pub fn size(&self, h: Handle) -> Result<u64, NtStatus> {
        let s = self.scratch;
        Self::ok(self.call(Sysno::NtQueryInformationFile, &[h.0, s + IOSB, s + INFO, fsi::SIZE as u64, 5]))?;
        Ok(self.mem.read_u64(s + INFO + fsi::END_OF_FILE as u64)?)
    }

    /// Read a whole regular file, at most [`MAX_FILE`] bytes.
    pub fn read_file(&self, path: &str) -> Result<Vec<u8>, NtStatus> {
        let h = self.open(path, access::FILE_GENERIC_READ, options::FILE_NON_DIRECTORY_FILE)?;
        let r = self.read_all(h);
        let _ = self.close(h);
        r
    }

    fn read_all(&self, h: Handle) -> Result<Vec<u8>, NtStatus> {
        let size = self.size(h)?;
        if size > MAX_FILE {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let s = self.scratch;
        let mut out = Vec::with_capacity(size as usize);
        while (out.len() as u64) < size {
            let want = (size - out.len() as u64).min(DATA_MAX);
            let st = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, s + IOSB, s + DATA, want, 0, 0]);
            if st == NtStatus::END_OF_FILE {
                break;
            }
            Self::ok(st)?;
            let n = self.mem.read_u64(s + IOSB + 8)?.min(want);
            out.extend(self.mem.read_vec(s + DATA, n as usize)?);
        }
        Ok(out)
    }

    /// Send a diagnostic line through `MinwineLog`, cut to the broker's
    /// limit at a character boundary.
    pub fn log(&self, msg: &str) -> Result<(), NtStatus> {
        let mut n = msg.len().min(nt_abi::MAX_LOG_LEN);
        while !msg.is_char_boundary(n) {
            n -= 1;
        }
        let s = self.scratch;
        self.mem.write(s + DATA, &msg.as_bytes()[..n])?;
        Self::ok(self.call(Sysno::MinwineLog, &[s + DATA, n as u64]))
    }

    /// Open a directory for use as the current directory, as
    /// `RtlSetCurrentDirectory_U` does.
    pub fn open_directory(&self, path: &str) -> Result<Handle, NtStatus> {
        self.open(path, access::FILE_TRAVERSE, options::FILE_DIRECTORY_FILE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway::InProcessGateway;
    use guest_mem::VecMemory;
    use nt_abi::Limits;
    use nt_layer::{AllowAll, NtLayer, Roots, Streams, SystemInfo, Vfs};
    use std::sync::Arc;

    const SCRATCH: u64 = 0x10_0000;

    fn setup(name: &str) -> (InProcessGateway, Arc<VecMemory>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("minwine-client-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["s", "a", "w"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let vfs = Vfs::new(&Roots { system32: &dir.join("s"), app: &dir.join("a"), work: &dir.join("w") }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let b =
            NtLayer::new(Box::new(AllowAll), streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let mem = Arc::new(VecMemory::new());
        mem.map(SCRATCH, SCRATCH_SIZE as usize);
        (InProcessGateway::new(b, mem.clone(), Limits::default()), mem, dir)
    }

    #[test]
    fn reads_files_in_chunks_and_opens_directories() {
        let (gw, mem, dir) = setup("read");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7) as u8).collect();
        std::fs::write(dir.join("s/Big.dll"), &data).unwrap();
        let c = Client { gw: &gw, mem: &*mem, ctx: CallCtx { pid: 1, tid: 1 }, scratch: SCRATCH };
        assert_eq!(c.read_file(r"\??\C:\Windows\System32\big.DLL").unwrap(), data);
        assert_eq!(c.read_file(r"\??\C:\Windows\System32\missing.dll"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        assert_eq!(c.read_file(r"\??\C:\work"), Err(NtStatus::FILE_IS_A_DIRECTORY));
        let h = c.open_directory(r"\??\C:\work\").unwrap();
        assert_eq!(h, Handle(16), "the first handle after the std handles");
        assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 4, "read_file closed its handles");
        let long = format!(r"\??\C:\work\{}", "x".repeat(4000));
        assert_eq!(c.open(&long, access::FILE_GENERIC_READ, 0), Err(NtStatus::NAME_TOO_LONG));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
