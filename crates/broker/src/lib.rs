//! The broker: the trusted side of the gateway.
//!
//! It owns every resource the guest can name (handles, objects, files) and
//! receives only decoded, owned [`NtRequest`]s. It never touches guest memory
//! and never parses guest-supplied formats beyond what `nt-abi` decoded
//! (plan §8, invariant 8).
//!
//! M3: the handle table, std streams, the virtual FS ([`vfs`]) with file
//! objects, the null device, `NtCreateFile`/`NtOpenFile`, `NtReadFile`,
//! `NtWriteFile`, `NtClose`, the standard and position information classes,
//! `NtQueryInformationProcess` (basic) and `NtQuerySystemInformation`
//! (basic), and the process's client ids (D37, D40).

use std::io::{Read, Write};

use nt_abi::{CreateFile, NtReply, NtRequest, Output};
use nt_types::file::{access as acc, info_class, options as opt};
use nt_types::{Handle, NtStatus};

mod files;
pub mod handles;
mod info;
pub mod policy;
pub mod vfs;

pub use handles::{Access, FileObject, HandleTable, Object, StdStream};
pub use policy::{AllowAll, Policy, Request};
pub use vfs::{NtPath, Roots, Vfs};

/// Identity of the calling guest thread. Set by the gateway from the channel
/// the call arrived on, never from guest data (plan §8, invariant 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallCtx {
    pub pid: u32,
    pub tid: u32,
}

/// Where the guest's std streams go on the host.
pub struct Streams {
    pub stdin: Box<dyn Read + Send>,
    pub stdout: Box<dyn Write + Send>,
    pub stderr: Box<dyn Write + Send>,
}

impl std::fmt::Debug for Streams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Streams { .. }")
    }
}

impl Streams {
    /// The host process's own stdin, stdout and stderr.
    pub fn host() -> Self {
        Self {
            stdin: Box::new(std::io::stdin()),
            stdout: Box::new(std::io::stdout()),
            stderr: Box::new(std::io::stderr()),
        }
    }
}

/// Fixed handle values of the std streams, stored in the guest's
/// `RTL_USER_PROCESS_PARAMETERS` (plan §4.4).
pub const STD_INPUT: Handle = Handle::STD_INPUT;
pub const STD_OUTPUT: Handle = Handle::STD_OUTPUT;
pub const STD_ERROR: Handle = Handle::STD_ERROR;

/// What `NtQuerySystemInformation` reports about the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemInfo {
    pub number_of_processors: u32,
    /// Physical memory in pages, as the guest sees it (D45).
    pub physical_pages: u32,
}

impl SystemInfo {
    /// The memory the guest is told it has: 8 GiB. M9 ties this to the
    /// sandbox's memory limit.
    pub const DEFAULT_PHYSICAL_PAGES: u32 = (8u64 << 30 >> 12) as u32;
}

/// Synthetic client ids (D37): processes and threads share one namespace of
/// multiples of 4, never 0 (Idle) or 4 (System), and never host ids.
#[derive(Debug)]
struct ClientIds {
    next: u64,
}

impl ClientIds {
    const FIRST: u64 = 8;
    /// Windows ids are 32-bit values in a pointer-sized field.
    const LAST: u64 = u32::MAX as u64 & !3;

    fn new() -> Self {
        ClientIds { next: Self::FIRST }
    }

    fn allocate(&mut self) -> Result<u64, NtStatus> {
        if self.next > Self::LAST {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let id = self.next;
        self.next += 4;
        Ok(id)
    }
}

/// Broker state for one guest process.
#[derive(Debug)]
pub struct Broker {
    handles: HandleTable,
    policy: Box<dyn Policy>,
    streams: Streams,
    vfs: Vfs,
    system: SystemInfo,
    exit_status: Option<u32>,
    process_id: u64,
    main_thread_id: u64,
    peb: u64,
}

impl Broker {
    pub fn new(policy: Box<dyn Policy>, streams: Streams, vfs: Vfs, system: SystemInfo) -> Self {
        let mut handles = HandleTable::new(HandleTable::DEFAULT_LIMIT);
        let std = [
            (StdStream::Stdin, acc::FILE_GENERIC_READ, STD_INPUT),
            (StdStream::Stdout, acc::FILE_GENERIC_WRITE, STD_OUTPUT),
            (StdStream::Stderr, acc::FILE_GENERIC_WRITE, STD_ERROR),
        ];
        for (s, access, expected) in std {
            let h = handles.insert(Object::StdStream(s), Access(access)).expect("fresh table");
            debug_assert_eq!(h, expected);
        }
        let mut ids = ClientIds::new();
        let process_id = ids.allocate().expect("first id");
        let main_thread_id = ids.allocate().expect("second id");
        Self { handles, policy, streams, vfs, system, exit_status: None, process_id, main_thread_id, peb: 0 }
    }

    /// The exit status recorded by `NtTerminateProcess`, if any.
    pub fn exit_status(&self) -> Option<u32> {
        self.exit_status
    }

    pub fn handles(&self) -> &HandleTable {
        &self.handles
    }

    /// The guest-visible process id (`ClientId.UniqueProcess`).
    pub fn process_id(&self) -> u64 {
        self.process_id
    }

    /// The guest-visible id of the main thread.
    pub fn main_thread_id(&self) -> u64 {
        self.main_thread_id
    }

    /// Process setup, before guest code runs: where the PEB is, for
    /// `ProcessBasicInformation`. Not reachable from guest calls (D40).
    pub fn set_peb(&mut self, peb: u64) {
        self.peb = peb;
    }

    /// Close a handle the guest never received (see
    /// `nt_abi::Completion::orphan`).
    pub fn close_orphan(&mut self, h: Handle) {
        let _ = self.handles.remove(h);
    }

    /// Run policy and the handler for one request.
    pub fn handle(&mut self, ctx: &CallCtx, req: NtRequest) -> NtReply {
        if let NtRequest::CreateFile(cf) = req {
            return self.create_file(ctx, cf).unwrap_or_else(NtReply::Status);
        }
        if let Err(s) = self.policy.check(ctx, &Request::Call(&req)) {
            return NtReply::Status(s);
        }
        let r = match req {
            NtRequest::TerminateProcess { process, exit_status } => self.terminate_process(process, exit_status),
            NtRequest::WriteFile { file, io_status, data, byte_offset, key: _ } => {
                files::write(self, file, &data, byte_offset)
                    .map(|n| NtReply::io(NtStatus::SUCCESS, n as u64, io_status))
            }
            NtRequest::ReadFile { file, io_status, buffer, length, byte_offset, key: _ } => {
                files::read(self, file, length, byte_offset).map(|r| match r {
                    files::ReadResult::Data(data) => NtReply::io_data(NtStatus::SUCCESS, buffer, data, io_status),
                    files::ReadResult::EndOfFile => NtReply::io(NtStatus::END_OF_FILE, 0, io_status),
                })
            }
            NtRequest::CreateFile(_) => unreachable!("handled above"),
            NtRequest::Close { handle } => self.close(handle),
            NtRequest::QueryInformationFile { file, io_status, buffer, length, class } => {
                files::query_information(self, file, class, length, buffer.addr())
                    .map(|data| NtReply::io_data(NtStatus::SUCCESS, buffer, data, io_status))
            }
            NtRequest::SetInformationFile { file, io_status, data, class } => {
                files::set_information(self, file, class, &data).map(|()| NtReply::io(NtStatus::SUCCESS, 0, io_status))
            }
            NtRequest::QueryInformationProcess { process, class, buffer, length, return_length } => {
                info::query_process(self, process, class, length, buffer.addr())
                    .map(|data| query_reply(buffer.addr(), data, return_length))
            }
            NtRequest::QuerySystemInformation { class, buffer, length, return_length } => {
                info::query_system(self, class, length, buffer.addr())
                    .map(|data| query_reply(buffer.addr(), data, return_length))
            }
        };
        r.unwrap_or_else(NtReply::Status)
    }

    fn terminate_process(&mut self, process: Handle, exit_status: u32) -> Result<NtReply, NtStatus> {
        if process == Handle::CURRENT_PROCESS {
            self.exit_status = Some(exit_status);
            return Ok(NtReply::ExitProcess { exit_status });
        }
        if process == Handle::NULL {
            // NtTerminateProcess(NULL, ...) terminates every other thread of
            // the current process and returns. With one thread, a no-op.
            return Ok(NtReply::Status(NtStatus::SUCCESS));
        }
        if process == Handle::CURRENT_THREAD {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        // Other processes are a non-goal (plan §1): any real handle is the
        // wrong object type, and anything else is invalid.
        self.handles.get(process)?;
        Err(NtStatus::OBJECT_TYPE_MISMATCH)
    }

    fn close(&mut self, handle: Handle) -> Result<NtReply, NtStatus> {
        // Closing a pseudo-handle has no effect (checked under the oracle).
        if handle.is_pseudo() {
            return Ok(NtReply::Status(NtStatus::SUCCESS));
        }
        self.handles.remove(handle)?;
        Ok(NtReply::Status(NtStatus::SUCCESS))
    }

    /// Normalize the name of an open: absolute, or relative to a directory
    /// handle.
    fn normalize(&self, cf: &CreateFile) -> Result<NtPath, NtStatus> {
        let name = cf.object.name.as_deref().map(vfs::utf16_name).transpose()?;
        if cf.object.root == Handle::NULL {
            return match name {
                None => Err(NtStatus::OBJECT_PATH_SYNTAX_BAD),
                Some(n) if n.is_empty() => Err(NtStatus::OBJECT_NAME_INVALID),
                Some(n) => vfs::normalize_absolute(&n),
            };
        }
        if cf.object.root.is_pseudo() {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        let base = match &self.handles.get(cf.object.root)?.object {
            Object::File(f) if f.is_dir => &f.path,
            Object::File(_) => return Err(NtStatus::NOT_A_DIRECTORY),
            Object::StdStream(_) | Object::NullDevice => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        };
        vfs::normalize_relative(base, name.as_deref().unwrap_or(""))
    }

    fn create_file(&mut self, ctx: &CallCtx, cf: CreateFile) -> Result<NtReply, NtStatus> {
        use nt_types::file::{FILE_ATTRIBUTE_VALID_FLAGS, OBJ_VALID_ATTRIBUTES, share};
        let o = cf.options;
        let sync = o & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT);
        let mut access = acc::map_generic(cf.access);
        if o & !opt::VALID != 0
            || o & opt::FILE_DIRECTORY_FILE != 0 && o & opt::FILE_NON_DIRECTORY_FILE != 0
            || sync == opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT
            || sync != 0 && access & acc::SYNCHRONIZE == 0
            || cf.disposition > nt_types::file::disposition::FILE_OVERWRITE_IF
            || cf.share_access & !share::VALID != 0
            || cf.file_attributes & !FILE_ATTRIBUTE_VALID_FLAGS != 0
            || cf.object.attributes & !OBJ_VALID_ATTRIBUTES != 0
        {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // Asynchronous I/O is a non-goal (plan §1, M3).
        if sync == 0 {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        if o & (opt::FILE_DELETE_ON_CLOSE | opt::FILE_OPEN_BY_FILE_ID) != 0 {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        if access & acc::ACCESS_SYSTEM_SECURITY != 0 {
            return Err(NtStatus::PRIVILEGE_NOT_HELD);
        }
        let path = self.normalize(&cf)?;
        let writable = match &path {
            NtPath::File { root, .. } => root.writable(),
            NtPath::NullDevice => true,
        };
        if access & acc::MAXIMUM_ALLOWED != 0 {
            access &= !acc::MAXIMUM_ALLOWED;
            access |= if writable { acc::FILE_ALL_ACCESS } else { acc::FILE_GENERIC_READ | acc::FILE_GENERIC_EXECUTE };
        }
        if !writable && access & acc::MODIFYING != 0 {
            return Err(NtStatus::ACCESS_DENIED);
        }
        self.policy.check(ctx, &Request::Open { path: &path, access, disposition: cf.disposition })?;

        let (object, information) = match path {
            NtPath::NullDevice => (Object::NullDevice, nt_types::file::created::FILE_OPENED),
            path => {
                let mode = vfs::OpenMode {
                    disposition: cf.disposition,
                    directory: o & opt::FILE_DIRECTORY_FILE != 0,
                    non_directory: o & opt::FILE_NON_DIRECTORY_FILE != 0,
                    read: access & (acc::FILE_READ_DATA | acc::FILE_EXECUTE) != 0,
                    write: access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0,
                };
                let opened = self.vfs.open(&path, &mode)?;
                let object = FileObject { file: opened.file, path, is_dir: opened.is_dir, position: 0 };
                (Object::File(object), opened.information)
            }
        };
        let handle = self.handles.insert(object, Access(access))?;
        Ok(NtReply::Created { handle, handle_out: cf.handle_out, io_status: cf.io_status, information })
    }
}

/// The reply of a query with a `ReturnLength`: the data, then its length.
fn query_reply(buffer: u64, data: Vec<u8>, return_length: Option<guest_mem::GuestPtr<u32>>) -> NtReply {
    let n = data.len() as u32;
    let mut outputs = vec![Output::new(buffer, data)];
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, n));
    }
    NtReply::Out { status: NtStatus::SUCCESS, outputs }
}

/// Is `class` a `FILE_INFORMATION_CLASS` 10.0.19045 defines? Valid but
/// unimplemented classes fail with `STATUS_NOT_IMPLEMENTED`, others with
/// `STATUS_INVALID_INFO_CLASS`.
fn known_file_class(class: u32) -> bool {
    (1..info_class::FILE_MAXIMUM_INFORMATION).contains(&class)
}

#[cfg(test)]
mod tests;
