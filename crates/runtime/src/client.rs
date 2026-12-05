//! Broker calls the runtime makes on its own behalf: reading the exe and
//! DLL images, opening the current directory (D46), and its diagnostics
//! (`MinwineLog`, D66).
//!
//! They are ordinary `RawCall`s through the gateway, with their arguments
//! in a scratch region of guest memory, exactly as a guest would make them.
//! So the runtime never opens host files itself, and NT access checks and the virtual
//! FS apply to it (plan M5: "the loader gets the exe and DLL bytes through
//! ordinary broker file requests").

use core::mem::offset_of;

use gateway::{CallCtx, Completion, NtGateway};
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, field};
use nt_types::abi::{BuffPtr, FileStandardInformation, IoStatusBlock, ObjectAttributes, Plain, UnicodeString};
use nt_types::file::{access, options, share};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

/// Size of the scratch region the caller provides.
pub const SCRATCH_SIZE: u64 = 0x1_0000;

nt_types::abi_struct! {
    #[layout(size = 0x1_0000, no_padding)]
    /// The scratch region, minwine's own: each call's arguments and
    /// outputs at the offsets the client has always used (`HANDLE_OUT`
    /// 0x00, `IOSB` 0x10, `INFO` 0x20, `OA` 0x40, `NAME` 0x80, `NAME_BUF`
    /// 0x100, `DATA` 0x1000), the holes between them unused. Reached by
    /// address only.
    #[repr(C)]
    struct Scratch {
        handle: u64 = 0x00,
        _hole0: u64 = 0x08,
        iosb: IoStatusBlock = 0x10,
        info: FileStandardInformation = 0x20,
        _hole1: u64 = 0x38,
        oa: ObjectAttributes = 0x40,
        _hole2: [u8; 0x10] = 0x70,
        name: UnicodeString = 0x80,
        _hole3: [u8; 0x70] = 0x90,
        /// The name's UTF-16 text.
        name_buf: [u8; 0xF00] = 0x100,
        /// File data and log text.
        data: [u8; 0xF000] = 0x1000,
    }
}

const NAME_MAX: u64 = (offset_of!(Scratch, data) - offset_of!(Scratch, name_buf)) as u64;
const DATA_MAX: u64 = SCRATCH_SIZE - offset_of!(Scratch, data) as u64;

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
        let s = GuestPtr::<Scratch>::new(self.scratch);
        let (oa, us, buf) = (field!(s, Scratch.oa), field!(s, Scratch.name), field!(s, Scratch.name_buf));
        let n = name.len() as u16;
        let attrs = ObjectAttributes::new(us.addr(), nt_types::file::OBJ_CASE_INSENSITIVE);
        self.mem.write_pod(oa, &attrs)?;
        self.mem.write_pod(us, &UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(buf.addr()) })?;
        self.mem.write(buf.addr(), &name)?;
        let opts = open_options | options::FILE_SYNCHRONOUS_IO_NONALERT;
        let handle = field!(s, Scratch.handle);
        Self::ok(self.call(
            Sysno::NtOpenFile,
            &[
                handle.addr(),
                (desired | access::SYNCHRONIZE) as u64,
                oa.addr(),
                field!(s, Scratch.iosb).addr(),
                share::VALID as u64,
                opts as u64,
            ],
        ))?;
        Ok(Handle(self.mem.read_pod(handle)?))
    }

    pub fn close(&self, h: Handle) -> Result<(), NtStatus> {
        Self::ok(self.call(Sysno::NtClose, &[h.0]))
    }

    /// The `EndOfFile` of an open file.
    pub fn size(&self, h: Handle) -> Result<u64, NtStatus> {
        let s = GuestPtr::<Scratch>::new(self.scratch);
        let (iosb, info) = (field!(s, Scratch.iosb), field!(s, Scratch.info));
        let size = FileStandardInformation::SIZE as u64;
        Self::ok(self.call(Sysno::NtQueryInformationFile, &[h.0, iosb.addr(), info.addr(), size, 5]))?;
        Ok(self.mem.read_pod(field!(info, FileStandardInformation.end_of_file))? as u64)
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
        let s = GuestPtr::<Scratch>::new(self.scratch);
        let (iosb, data) = (field!(s, Scratch.iosb), field!(s, Scratch.data).addr());
        let mut out = Vec::with_capacity(size as usize);
        while (out.len() as u64) < size {
            let want = (size - out.len() as u64).min(DATA_MAX);
            let st = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, iosb.addr(), data, want, 0, 0]);
            if st == NtStatus::END_OF_FILE {
                break;
            }
            Self::ok(st)?;
            let n = self.mem.read_pod(field!(iosb, IoStatusBlock.information))?.min(want);
            out.extend(self.mem.read_vec(data, n as usize)?);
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
        let data = field!(GuestPtr::<Scratch>::new(self.scratch), Scratch.data).addr();
        self.mem.write(data, &msg.as_bytes()[..n])?;
        Self::ok(self.call(Sysno::MinwineLog, &[data, n as u64]))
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
    use nt_layer::{NtLayer, Roots, Streams, SystemInfo, Vfs};
    use std::sync::Arc;

    const SCRATCH: u64 = 0x10_0000;

    fn setup(name: &str) -> (InProcessGateway, Arc<VecMemory>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("minwine-client-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["s", "a", "w"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let vfs =
            Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir.join("s")), work: Some(&dir.join("w")) }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let b = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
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
