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
use nt_types::abi::{
    BuffPtr, FileNamesInformation, FileStandardInformation, IoStatusBlock, ObjectAttributes, Plain, UnicodeString,
};
use nt_types::file::{access, info_class, options, share};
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

/// Largest file [`Client::read_file`] reads whole: the files that are not
/// images, application manifests (D314), of which the runtime needs a few
/// KiB. A bigger one is `STATUS_INSUFFICIENT_RESOURCES` rather than read
/// into host memory; it is no limit of Windows'. Images have their own
/// reader, [`Client::read_image`], without this bound (D831).
pub const MAX_FILE: u64 = 256 << 20;

/// The longest image file [`Client::read_image`] reads: a file of 4 GiB or
/// more is `STATUS_INVALID_FILE_FOR_SECTION`, as Windows refuses an image
/// section of it (193 for a load or a process; native run 48995863837,
/// `overlay-4g`, D840 amending D831). The PE format addresses file data
/// with 32-bit offsets, so no image needs more; how large an image may be
/// is `pe`'s `SizeOfImage` check (`MAX_IMAGE_SIZE`).
pub const MAX_IMAGE_FILE: u64 = u32::MAX as u64;

/// How much of an image file of `size` bytes is read: all of it, or none
/// past [`MAX_IMAGE_FILE`].
fn image_len(size: u64) -> Result<u64, NtStatus> {
    if size > MAX_IMAGE_FILE { Err(NtStatus::INVALID_FILE_FOR_SECTION) } else { Ok(size) }
}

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
            // The process is exiting: this thread goes no further (D72); or
            // another thread ends it, once it leaves host code (D1106).
            Completion::Park => {
                sys::park::killed_or_park();
                NtStatus::THREAD_IS_TERMINATING
            }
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

    /// Read a whole regular file that is not an image, at most [`MAX_FILE`]
    /// bytes.
    pub fn read_file(&self, path: &str) -> Result<Vec<u8>, NtStatus> {
        self.read_with(path, |size| if size > MAX_FILE { Err(NtStatus::INSUFFICIENT_RESOURCES) } else { Ok(size) })
    }

    /// Read an open image file (an exe or a DLL) for the loader: the whole
    /// file, at most [`MAX_IMAGE_FILE`] bytes (D831, D840).
    pub fn read_image(&self, h: Handle) -> Result<Vec<u8>, NtStatus> {
        self.size(h).and_then(image_len).and_then(|size| self.read_all(h, size))
    }

    /// Open the file `path` to read, run `f` on it, close.
    pub fn with_file<R>(&self, path: &str, f: impl FnOnce(Handle) -> Result<R, NtStatus>) -> Result<R, NtStatus> {
        let h = self.open(path, access::FILE_GENERIC_READ, options::FILE_NON_DIRECTORY_FILE)?;
        let r = f(h);
        let _ = self.close(h);
        r
    }

    /// Open `path`, read the number of bytes `len` makes of its size, close.
    fn read_with(&self, path: &str, len: impl FnOnce(u64) -> Result<u64, NtStatus>) -> Result<Vec<u8>, NtStatus> {
        self.with_file(path, |h| self.size(h).and_then(len).and_then(|size| self.read_all(h, size)))
    }

    /// The first `size` bytes of `h`, fewer if it ends first.
    fn read_all(&self, h: Handle, size: u64) -> Result<Vec<u8>, NtStatus> {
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

    /// The names in the directory `path`, `.` and `..` left out.
    pub fn list_directory(&self, path: &str) -> Result<Vec<String>, NtStatus> {
        let h = self.open(path, access::FILE_LIST_DIRECTORY, options::FILE_DIRECTORY_FILE)?;
        let r = self.names(h);
        let _ = self.close(h);
        r
    }

    fn names(&self, h: Handle) -> Result<Vec<String>, NtStatus> {
        let s = GuestPtr::<Scratch>::new(self.scratch);
        let (iosb, data) = (field!(s, Scratch.iosb), field!(s, Scratch.data).addr());
        let class = info_class::FILE_NAMES_INFORMATION.into();
        let mut out = Vec::new();
        loop {
            let args = [h.0, 0, 0, 0, iosb.addr(), data, DATA_MAX, class, 0, 0, 0];
            match self.call(Sysno::NtQueryDirectoryFile, &args) {
                NtStatus::NO_MORE_FILES => return Ok(out),
                st => Self::ok(st)?,
            }
            let mut at = data;
            loop {
                let entry: FileNamesInformation = self.mem.read_pod(GuestPtr::new(at))?;
                let name =
                    self.mem.read_vec(at + FileNamesInformation::SIZE as u64, entry.file_name_length as usize)?;
                let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)).collect();
                match String::from_utf16_lossy(&units) {
                    n if n == "." || n == ".." => {}
                    n => out.push(n),
                }
                if entry.next_entry_offset == 0 {
                    break;
                }
                at += u64::from(entry.next_entry_offset);
            }
        }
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
        // A read stops at the length asked for (an image's first 4 GiB).
        let prefix = c.read_with(r"\??\C:\Windows\System32\big.dll", |_| Ok(70_000)).unwrap();
        assert_eq!(prefix, data[..70_000]);
        // More names than one call's buffer holds.
        let names: Vec<String> = (0..700).map(|i| format!("{i:03}{}", "n".repeat(100))).collect();
        for n in &names {
            std::fs::write(dir.join("a").join(n), b"").unwrap();
        }
        let mut listed = c.list_directory(r"\??\C:\a").unwrap();
        listed.sort();
        assert_eq!(listed, names);
        assert_eq!(c.list_directory(r"\??\C:\missing"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 4, "list_directory closed its handles");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A sparse x64 exe of `0x600 + n` bytes: `.text` (`mov eax, 42; ret`)
    /// and a read-write `.big` section of `n` raw bytes ending in
    /// `BIGIMAGE`.
    fn sparse_image(path: &std::path::Path, n: u32) {
        let mut h = vec![0u8; 0x600];
        let put = |h: &mut Vec<u8>, at: usize, v: &[u8]| h[at..at + v.len()].copy_from_slice(v);
        put(&mut h, 0, b"MZ");
        put(&mut h, 0x3C, &0x40u32.to_le_bytes());
        put(&mut h, 0x40, b"PE\0\0");
        put(&mut h, 0x44, &0x8664u16.to_le_bytes());
        put(&mut h, 0x46, &2u16.to_le_bytes());
        put(&mut h, 0x54, &240u16.to_le_bytes());
        put(&mut h, 0x56, &0x22u16.to_le_bytes());
        let o = 0x58;
        put(&mut h, o, &0x20Bu16.to_le_bytes());
        put(&mut h, o + 16, &0x1000u32.to_le_bytes());
        put(&mut h, o + 24, &0x1_4000_0000u64.to_le_bytes());
        put(&mut h, o + 32, &0x1000u32.to_le_bytes());
        put(&mut h, o + 36, &0x200u32.to_le_bytes());
        put(&mut h, o + 40, &6u16.to_le_bytes());
        put(&mut h, o + 48, &6u16.to_le_bytes());
        put(&mut h, o + 56, &((0x2000 + n).div_ceil(0x1000) * 0x1000).to_le_bytes());
        put(&mut h, o + 60, &0x400u32.to_le_bytes());
        put(&mut h, o + 68, &3u16.to_le_bytes());
        put(&mut h, o + 108, &16u32.to_le_bytes());
        let sections =
            [(b".text", 0x10, 0x1000, 0x200, 0x400, 0x6000_0020u32), (b".big\0", n, 0x2000, n, 0x600, 0xC000_0040)];
        for (i, (name, vsize, rva, raw_size, raw, chars)) in sections.into_iter().enumerate() {
            let t = o + 240 + 40 * i;
            put(&mut h, t, name);
            for (k, v) in [vsize, rva, raw_size, raw].into_iter().enumerate() {
                put(&mut h, t + 8 + 4 * k, &v.to_le_bytes());
            }
            put(&mut h, t + 36, &chars.to_le_bytes());
        }
        put(&mut h, 0x400, &[0xB8, 0x2A, 0, 0, 0, 0xC3]);
        let f = std::fs::File::create(path).unwrap();
        use std::os::unix::fs::FileExt;
        f.write_all_at(&h, 0).unwrap();
        f.write_all_at(b"BIGIMAGE", 0x600 + u64::from(n) - 8).unwrap();
    }

    /// D831: an image over the old 256 MiB bound is read whole and parses;
    /// a file that is not an image keeps [`MAX_FILE`].
    #[test]
    fn images_past_256_mib_are_read_whole() {
        let (gw, mem, dir) = setup("image");
        let n = (256 << 20) + 0x1000;
        sparse_image(&dir.join("a/Big.exe"), n);
        let c = Client { gw: &gw, mem: &*mem, ctx: CallCtx { pid: 1, tid: 1 }, scratch: SCRATCH };
        let bytes = c.with_file(r"\??\C:\a\big.exe", |h| c.read_image(h)).unwrap();
        assert_eq!(bytes.len() as u64, 0x600 + u64::from(n));
        assert!(bytes.len() as u64 > MAX_FILE);
        assert_eq!(&bytes[bytes.len() - 8..], b"BIGIMAGE");
        let image = pe::parse(&bytes).unwrap();
        assert_eq!(image.size_of_image, 0x2000 + n);
        drop(bytes);
        assert_eq!(c.read_file(r"\??\C:\a\big.exe"), Err(NtStatus::INSUFFICIENT_RESOURCES), "not as a manifest");
        assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 3, "both reads closed their handles");
        // D840: an image file of 4 GiB or more (an overlay past the
        // sections) is refused without being read, as native run
        // 48995863837's `overlay-4g`; one byte less would be read.
        sparse_image(&dir.join("a/Over.exe"), 0x1000);
        let f = std::fs::OpenOptions::new().write(true).open(dir.join("a/Over.exe")).unwrap();
        f.set_len(1 << 32).unwrap();
        assert_eq!(c.with_file(r"\??\C:\a\over.exe", |h| c.read_image(h)), Err(NtStatus::INVALID_FILE_FOR_SECTION));
        drop(f);
        assert_eq!(super::image_len(MAX_IMAGE_FILE), Ok(MAX_IMAGE_FILE));
        assert_eq!(super::image_len(MAX_IMAGE_FILE + 1), Err(NtStatus::INVALID_FILE_FOR_SECTION));
        assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 3, "the refused read closed its handle");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
