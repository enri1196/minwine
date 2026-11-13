//! Anonymous pipes (M9 Task 15 step 1, D282).
//!
//! An anonymous pipe is one host pipe and two file objects: the server end,
//! which `NtCreateNamedPipeFile` creates relative to a `\Device\NamedPipe\`
//! handle with an empty name, and the client end, which an open relative to
//! the server end with an empty name takes. Each end is an ordinary
//! [`Object::File`] whose [`FileObject::pipe`] is set, so duplication, waits,
//! the reactor (D257), completion ports (D267) and inheritance (D271) treat
//! it as a file. What differs is here: creation, the byte-stream reads and
//! writes with the statuses Windows returns (observed, D282), the pipe
//! information classes, the nonblocking mode and `FSCTL_PIPE_PEEK`.
//!
//! Every host call that could block (a read, a write, a flush) runs on the
//! blocking executor outside the NT-layer lock (D95); the queries and the
//! peek never block and run under it.

use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};

use nt_abi::{CreateFile, CreateNamedPipe, IoStatusBlock, NtReply};
use nt_types::file::{access as acc, info_class as ic, options as opt, pipe, share};
use nt_types::layout::file_standard_information as fsi;
use nt_types::{Handle, NtStatus};

use crate::files::ReadResult;
use crate::handles::{Entry, FileObject, PipeState};
use crate::vfs::NtPath;
use crate::{Access, NtLayer, Object};

/// The options an anonymous pipe end keeps (`FileModeInformation`).
const KEPT_OPTIONS: u32 = opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_WRITE_THROUGH;

/// The options `NtCreateNamedPipeFile` accepts for an anonymous pipe.
const PIPE_OPTIONS: u32 = KEPT_OPTIONS | opt::FILE_NON_DIRECTORY_FILE;

/// The largest finite `MaximumInstances` (`PIPE_UNLIMITED_INSTANCES` - 1).
const MAX_INSTANCES: u32 = 254;

/// Is `object` a pipe end?
pub(crate) fn end_of(object: &Object) -> Option<&Arc<FileObject>> {
    match object {
        Object::File(f) if f.pipe.is_some() => Some(f),
        _ => None,
    }
}

/// `NtCreateNamedPipeFile` (D282): an anonymous instance's server end, or
/// `STATUS_NOT_IMPLEMENTED` for a named pipe (Task 15 step 2).
pub(crate) fn create(b: &mut NtLayer, cp: CreateNamedPipe) -> Result<NtReply, NtStatus> {
    use nt_types::file::disposition as d;
    let o = cp.options;
    let sync = o & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT);
    let mut access = acc::map_generic(cp.access);
    if access & acc::MAXIMUM_ALLOWED != 0 {
        access = (access & !acc::MAXIMUM_ALLOWED) | acc::FILE_ALL_ACCESS;
    }
    if o & !PIPE_OPTIONS != 0
        || sync == opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT
        || sync != 0 && access & acc::SYNCHRONIZE == 0
        || !matches!(cp.disposition, d::FILE_CREATE | d::FILE_OPEN_IF | d::FILE_OPEN)
        || cp.share_access & !share::VALID != 0
        || cp.share_access == 0
        || cp.default_timeout.is_none()
        || cp.pipe_type > pipe::MESSAGE_TYPE
        || cp.read_mode > pipe::MESSAGE_MODE
        || cp.completion_mode > pipe::COMPLETE_OPERATION
        || cp.read_mode == pipe::MESSAGE_MODE && cp.pipe_type == pipe::BYTE_STREAM_TYPE
        || cp.max_instances == 0
        || cp.max_instances > MAX_INSTANCES && cp.max_instances != pipe::UNLIMITED_INSTANCES
        || cp.object.attributes & !nt_types::file::OBJ_VALID_ATTRIBUTES != 0
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // Only an anonymous instance: a pipe-root handle and an empty name.
    // Anything else names a named pipe (step 2).
    // The pipe file system's root itself is no pipe name (observed, D283).
    if cp.object.root == Handle::NULL
        && cp
            .object
            .name
            .as_deref()
            .map(crate::vfs::utf16_name)
            .and_then(Result::ok)
            .is_some_and(|n| matches!(crate::vfs::normalize_absolute(&n), Ok(NtPath::NamedPipeRoot)))
    {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    if cp.object.root == Handle::NULL || cp.object.name.as_ref().is_some_and(|n| !n.is_empty()) {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if cp.object.root.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match &b.handles.get(cp.object.root)?.object {
        Object::NamedPipeRoot => {}
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    }
    // An anonymous instance cannot be opened, only created (observed).
    if cp.disposition == d::FILE_OPEN {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    // Message mode needs framing (step 2).
    if cp.pipe_type == pipe::MESSAGE_TYPE {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let reads = access & acc::FILE_READ_DATA != 0;
    let writes = access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0;
    if reads && writes {
        // A duplex instance needs a socket pair (step 2).
        return Err(NtStatus::NOT_SUPPORTED);
    }
    // Quotas are kept as asked, 0 included (observed, D283); CreatePipe
    // turns its nSize 0 into 4096 itself.
    let quota = |q: u32| q;
    let state = PipeState {
        server: true,
        server_reads: !writes,
        inbound_quota: quota(cp.inbound_quota),
        outbound_quota: quota(cp.outbound_quota),
        max_instances: cp.max_instances,
        client: Mutex::new(None),
        instance: crate::handles::next_pipe_instance(),
    };
    let (r, w) = sys::pipe::create(state.flow_quota()).map_err(|e| match e.raw_os_error() {
        Some(23 | 24) => NtStatus::TOO_MANY_OPENED_FILES,
        _ => NtStatus::INSUFFICIENT_RESOURCES,
    })?;
    let (mine, theirs) = if state.server_reads { (r, w) } else { (w, r) };
    *state.client.lock().unwrap_or_else(|p| p.into_inner()) = Some(theirs);
    let file = std::fs::File::from(mine);
    if cp.completion_mode == pipe::COMPLETE_OPERATION {
        sys::pipe::set_nonblocking(&file, true).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    }
    let object = new_end(b, file, o, access, cp.share_access, state)?;
    let entry = Entry {
        object: Object::File(Arc::new(object)),
        access: Access(access),
        inherit: cp.object.attributes & nt_types::file::OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Created {
        handle,
        handle_out: cp.handle_out,
        io_status: cp.io_status,
        information: nt_types::file::created::FILE_CREATED,
    })
}

/// A pipe end's file object: its own I/O mutex (the two ends share one
/// pipefs inode, so the per-inode lock would join them), and its own event
/// if it is asynchronous.
fn new_end(
    b: &NtLayer,
    file: std::fs::File,
    options: u32,
    access: u32,
    share_access: u32,
    state: PipeState,
) -> Result<FileObject, NtStatus> {
    let mut object = FileObject::new(file, NtPath::NamedPipeRoot, false, options & KEPT_OPTIONS, None);
    object.opened_access = access;
    object.share_access = share_access;
    if options & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT) == 0 {
        object.signal = Some(b.file_signal()?);
    }
    object.pipe = Some(state);
    Ok(object)
}

/// An `NtCreateFile`/`NtOpenFile` whose `RootDirectory` is a pipe end or
/// the pipe root: `None` if it is neither (the ordinary path goes on).
/// Relative to a server end with an empty name it opens the client end
/// (D282); a name relative to the pipe root is a named pipe (step 2).
pub(crate) fn open_relative(b: &mut NtLayer, cf: &CreateFile, access: u32) -> Option<Result<NtReply, NtStatus>> {
    if cf.object.root == Handle::NULL || cf.object.root.is_pseudo() {
        return None;
    }
    let root = b.handles.get(cf.object.root).ok()?.object.clone();
    let empty = cf.object.name.as_ref().is_none_or(|n| n.is_empty());
    match &root {
        Object::NamedPipeRoot if empty => None,
        Object::NamedPipeRoot => Some(Err(NtStatus::NOT_IMPLEMENTED)),
        Object::File(f) if f.pipe.is_some() && empty => Some(open_client(b, f, cf, access)),
        _ => None,
    }
}

fn open_client(b: &mut NtLayer, server: &Arc<FileObject>, cf: &CreateFile, access: u32) -> Result<NtReply, NtStatus> {
    use nt_types::file::disposition as d;
    let p = server.pipe.as_ref().expect("a pipe end");
    if !matches!(cf.disposition, d::FILE_OPEN | d::FILE_OPEN_IF) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if cf.options & opt::FILE_DIRECTORY_FILE != 0 {
        return Err(NtStatus::NOT_A_DIRECTORY);
    }
    if cf.options & !(PIPE_OPTIONS | opt::FILE_SEQUENTIAL_ONLY) != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if !p.server {
        return Err(NtStatus::PIPE_NOT_AVAILABLE);
    }
    // The client end has the other direction; the data right of the
    // server's direction would need a duplex instance (step 2).
    let wants_read = access & acc::FILE_READ_DATA != 0;
    let wants_write = access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0;
    let client_reads = !p.server_reads;
    if (wants_read && !client_reads) || (wants_write && client_reads) {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let fd = p.client.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or(NtStatus::PIPE_NOT_AVAILABLE)?;
    // A failure below leaves the client end for a later open (rollback).
    let keep = fd.try_clone().map_err(|_| NtStatus::TOO_MANY_OPENED_FILES);
    let restore = |keep: Result<std::os::fd::OwnedFd, NtStatus>| {
        if let Ok(k) = keep {
            *p.client.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
        }
    };
    let state = PipeState {
        server: false,
        server_reads: p.server_reads,
        inbound_quota: p.inbound_quota,
        outbound_quota: p.outbound_quota,
        max_instances: p.max_instances,
        client: Mutex::new(None),
        instance: p.instance,
    };
    let object = match new_end(b, std::fs::File::from(fd), cf.options, access, cf.share_access, state) {
        Ok(o) => o,
        Err(s) => {
            restore(keep);
            return Err(s);
        }
    };
    let entry = Entry {
        object: Object::File(Arc::new(object)),
        access: Access(access),
        inherit: cf.object.attributes & nt_types::file::OBJ_INHERIT != 0,
        protect: false,
    };
    match b.handles.insert_entry(entry) {
        Ok(handle) => Ok(NtReply::Created {
            handle,
            handle_out: cf.handle_out,
            io_status: cf.io_status,
            information: nt_types::file::created::FILE_OPENED,
        }),
        Err(s) => {
            restore(keep);
            Err(s)
        }
    }
}

/// A read on the blocking executor (D282): what one host read returns;
/// `STATUS_PIPE_BROKEN` when no writer is left and nothing is queued,
/// `STATUS_PIPE_EMPTY` in nonblocking mode with nothing queued.
pub(crate) fn read(f: &FileObject, length: usize) -> Result<ReadResult, NtStatus> {
    let p = f.pipe.as_ref().expect("a pipe end");
    if !p.reads() {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if length == 0 {
        let queued = sys::pipe::available(&f.file).unwrap_or(0);
        if queued == 0 && sys::pipe::peer_closed(&f.file).unwrap_or(false) {
            return Err(NtStatus::PIPE_BROKEN);
        }
        if queued == 0 && sys::pipe::is_nonblocking(&f.file).unwrap_or(false) {
            return Err(NtStatus::PIPE_EMPTY);
        }
        return Ok(ReadResult::Data(Vec::new()));
    }
    let mut buf = vec![0u8; length];
    loop {
        match (&f.file).read(&mut buf) {
            Ok(0) => return Err(NtStatus::PIPE_BROKEN),
            Ok(n) => {
                buf.truncate(n);
                return Ok(ReadResult::Data(buf));
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Err(NtStatus::PIPE_EMPTY),
            Err(e) => return Err(host_status(&e)),
        }
    }
}

/// A write on the blocking executor (D282): whole, or in nonblocking mode
/// whole if it fits in the free quota and else nothing (success, 0);
/// `STATUS_PIPE_CLOSING` when no reader is left.
pub(crate) fn write(f: &FileObject, data: &[u8]) -> Result<usize, NtStatus> {
    let p = f.pipe.as_ref().expect("a pipe end");
    if p.reads() {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if sys::pipe::peer_closed(&f.file).unwrap_or(false) {
        return Err(NtStatus::PIPE_CLOSING);
    }
    if data.is_empty() {
        return Ok(0);
    }
    if sys::pipe::is_nonblocking(&f.file).unwrap_or(false) {
        let queued = sys::pipe::available(&f.file).unwrap_or(0);
        let free = (p.flow_quota() as u64).saturating_sub(queued);
        if data.len() as u64 > free {
            return Ok(0);
        }
        return loop {
            match (&f.file).write(data) {
                Ok(n) => break Ok(n),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break Ok(0),
                Err(e) => break Err(host_status(&e)),
            }
        };
    }
    (&f.file).write_all(data).map_err(|e| host_status(&e))?;
    Ok(data.len())
}

/// `NtFlushBuffersFile` on a pipe end: the write end waits, outside the
/// NT-layer lock, until the reader has read everything or is gone.
pub(crate) fn flush(f: &FileObject) -> Result<(), NtStatus> {
    let p = f.pipe.as_ref().expect("a pipe end");
    if p.reads() {
        return Ok(());
    }
    loop {
        if sys::pipe::available(&f.file).map_err(|e| host_status(&e))? == 0 {
            return Ok(());
        }
        if sys::pipe::peer_closed(&f.file).unwrap_or(false) {
            return Err(NtStatus::PIPE_BROKEN);
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// A host error of a request that had begun: a broken pipe then is
/// `STATUS_PIPE_BROKEN` (observed for a pending write, D283); the check
/// before a write begins gives `STATUS_PIPE_CLOSING`.
fn host_status(e: &std::io::Error) -> NtStatus {
    match e.kind() {
        ErrorKind::BrokenPipe => NtStatus::PIPE_BROKEN,
        ErrorKind::WouldBlock => NtStatus::PIPE_EMPTY,
        _ => match e.raw_os_error() {
            Some(9) => NtStatus::ACCESS_DENIED,
            _ => NtStatus::UNSUCCESSFUL,
        },
    }
}

/// An executor's result for a pipe end (D282, D283): a stream read's end of
/// file is `STATUS_PIPE_BROKEN`; a begun write's `EPIPE` stays
/// `STATUS_PIPE_BROKEN`.
pub(crate) fn completion_result(
    result: Result<(NtStatus, u64), NtStatus>,
    is_read: bool,
) -> Result<(NtStatus, u64), NtStatus> {
    match result {
        Ok((NtStatus::END_OF_FILE, 0)) if is_read => Err(NtStatus::PIPE_BROKEN),
        r => r,
    }
}

/// What fails at once, before a pipe request begins (D283): a read with no
/// writer and nothing queued, a write with no reader.
pub(crate) fn fails_at_once(f: &FileObject, is_write: bool) -> Option<NtStatus> {
    let p = f.pipe.as_ref()?;
    if p.reads() == is_write || !closing(f) {
        return None;
    }
    if is_write {
        return Some(NtStatus::PIPE_CLOSING);
    }
    (sys::pipe::available(&f.file).unwrap_or(0) == 0).then_some(NtStatus::PIPE_BROKEN)
}

/// Is the other end gone? (`FILE_PIPE_CLOSING_STATE`).
fn closing(f: &FileObject) -> bool {
    sys::pipe::peer_closed(&f.file).unwrap_or(false)
}

/// `NamedPipeState`: listening while a server's client has not opened
/// (D283), closing once the other end is gone, else connected.
fn state(f: &FileObject, p: &PipeState) -> u32 {
    if p.server && p.client.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        pipe::LISTENING_STATE
    } else if closing(f) {
        pipe::CLOSING_STATE
    } else {
        pipe::CONNECTED_STATE
    }
}

/// The bytes queued for the read end; 0 for the write end.
fn read_available(f: &FileObject, p: &PipeState) -> u32 {
    if p.reads() { sys::pipe::available(&f.file).unwrap_or(0).min(u32::MAX as u64) as u32 } else { 0 }
}

/// `FILE_PIPE_LOCAL_INFORMATION` (observed layout and values, D282).
fn local_information(f: &FileObject, p: &PipeState) -> Vec<u8> {
    let write_quota = if p.reads() {
        // The end's own outbound direction is unused.
        if p.server { p.outbound_quota } else { p.inbound_quota }
    } else {
        let queued = sys::pipe::available(&f.file).unwrap_or(0);
        (p.flow_quota() as u64).saturating_sub(queued) as u32
    };
    let words = [
        pipe::BYTE_STREAM_TYPE,
        pipe::FULL_DUPLEX,
        p.max_instances,
        1,
        p.inbound_quota,
        read_available(f, p),
        p.outbound_quota,
        write_quota,
        state(f, p),
        if p.server { pipe::SERVER_END } else { pipe::CLIENT_END },
    ];
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// `FilePipeInformation`, `FilePipeLocalInformation` and
/// `FilePipeRemoteInformation` queries (classes 23 to 25), on any handle.
pub(crate) fn query_class(
    b: &mut NtLayer,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Result<Vec<u8>, NtStatus> {
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let object = b.handles.get(h)?.object.clone();
    let f = match &object {
        Object::File(f) if f.pipe.is_some() => f.clone(),
        Object::File(_) | Object::StdStream(_) | Object::NullDevice | Object::NamedPipeRoot => {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    let p = f.pipe.as_ref().expect("a pipe end");
    match class {
        ic::FILE_PIPE_INFORMATION => {
            if length < 8 {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            let nowait = sys::pipe::is_nonblocking(&f.file).unwrap_or(false);
            let completion = if nowait { pipe::COMPLETE_OPERATION } else { pipe::QUEUE_OPERATION };
            Ok([pipe::BYTE_STREAM_MODE, completion].iter().flat_map(|w| w.to_le_bytes()).collect())
        }
        ic::FILE_PIPE_LOCAL_INFORMATION => {
            if (length as usize) < pipe::LOCAL_INFORMATION_SIZE {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            Ok(local_information(&f, p))
        }
        // A local pipe has no remote information (observed).
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

/// The ordinary classes of a pipe end (observed, D282). `length` has
/// passed the class's size check.
pub(crate) fn query_end(
    f: &FileObject,
    class: u32,
    granted: u32,
    length: u32,
) -> Result<(NtStatus, Vec<u8>), NtStatus> {
    let p = f.pipe.as_ref().expect("a pipe end");
    let v = match class {
        ic::FILE_STANDARD_INFORMATION => {
            let mut v = vec![0u8; fsi::SIZE];
            let alloc = p.inbound_quota as u64 + p.outbound_quota as u64;
            v[fsi::ALLOCATION_SIZE..fsi::ALLOCATION_SIZE + 8].copy_from_slice(&alloc.to_le_bytes());
            let eof = read_available(f, p) as u64;
            v[fsi::END_OF_FILE..fsi::END_OF_FILE + 8].copy_from_slice(&eof.to_le_bytes());
            v[fsi::NUMBER_OF_LINKS..fsi::NUMBER_OF_LINKS + 4].copy_from_slice(&1u32.to_le_bytes());
            v[fsi::DELETE_PENDING] = 1;
            v
        }
        ic::FILE_NAME_INFORMATION | ic::FILE_NORMALIZED_NAME_INFORMATION => {
            // An anonymous pipe has no name: success, length 0.
            let _ = length;
            vec![0; 4]
        }
        ic::FILE_POSITION_INFORMATION => vec![0; 8],
        ic::FILE_MODE_INFORMATION => f.mode.to_le_bytes().to_vec(),
        ic::FILE_ACCESS_INFORMATION => granted.to_le_bytes().to_vec(),
        ic::FILE_BASIC_INFORMATION => {
            let mut v = vec![0u8; nt_types::layout::file_basic_information::SIZE];
            let at = nt_types::layout::file_basic_information::FILE_ATTRIBUTES;
            v[at..at + 4].copy_from_slice(&nt_types::file::attribute::NORMAL.to_le_bytes());
            v
        }
        // One id per instance (observed, D283).
        ic::FILE_INTERNAL_INFORMATION => p.instance.to_le_bytes().to_vec(),
        ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION => {
            f.completion_modes.load(std::sync::atomic::Ordering::Relaxed).to_le_bytes().to_vec()
        }
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    };
    Ok((NtStatus::SUCCESS, v))
}

/// `NtSetInformationFile(FilePipeInformation)` (observed, D282): byte read
/// mode only; completion mode 1 is `PIPE_NOWAIT`, the end's open file
/// description's `O_NONBLOCK`.
pub(crate) fn set_information(f: &FileObject, granted: u32, data: &[u8]) -> Result<(), NtStatus> {
    if data.len() < 8 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if granted & acc::FILE_WRITE_ATTRIBUTES == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let read_mode = u32::from_le_bytes(data[0..4].try_into().expect("4 bytes"));
    let completion = u32::from_le_bytes(data[4..8].try_into().expect("4 bytes"));
    if read_mode != pipe::BYTE_STREAM_MODE || completion > pipe::COMPLETE_OPERATION {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    sys::pipe::set_nonblocking(&f.file, completion == pipe::COMPLETE_OPERATION).map_err(|_| NtStatus::UNSUCCESSFUL)
}

/// `NtFsControlFile` (D282): `FSCTL_PIPE_PEEK` on a pipe end; every other
/// control code is `STATUS_NOT_IMPLEMENTED` (Task 17 owns the rest).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fs_control(
    b: &mut NtLayer,
    h: Handle,
    notify: nt_abi::IoNotify,
    io_status: guest_mem::GuestPtr<IoStatusBlock>,
    code: u32,
    output: guest_mem::GuestPtr<u8>,
    output_length: u32,
) -> Result<NtReply, NtStatus> {
    if notify.event != Handle::NULL || notify.apc_routine != 0 {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let (object, granted) = (e.object.clone(), e.access);
    let f = match &object {
        Object::File(f) if f.pipe.is_some() => f.clone(),
        Object::File(_) | Object::StdStream(_) | Object::NullDevice | Object::NamedPipeRoot => {
            return Err(if code == pipe::FSCTL_PIPE_PEEK {
                NtStatus::INVALID_DEVICE_REQUEST
            } else {
                NtStatus::NOT_IMPLEMENTED
            });
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    if code != pipe::FSCTL_PIPE_PEEK {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    let p = f.pipe.as_ref().expect("a pipe end");
    // Shorter than the header: an invalid parameter (observed, D283).
    if (output_length as usize) < pipe::PEEK_HEADER {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if !p.reads() || !granted.contains(Access::READ) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let queued = sys::pipe::available(&f.file).unwrap_or(0);
    let gone = closing(&f);
    if queued == 0 && gone {
        return Err(NtStatus::PIPE_BROKEN);
    }
    let room = output_length as usize - pipe::PEEK_HEADER;
    let data = sys::pipe::peek(f.file.as_fd(), room).map_err(|_| NtStatus::UNSUCCESSFUL)?;
    let state = state(&f, p);
    let mut out: Vec<u8> =
        [state, queued.min(u32::MAX as u64) as u32, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
    let status = if (data.len() as u64) < queued { NtStatus::BUFFER_OVERFLOW } else { NtStatus::SUCCESS };
    out.extend(data);
    Ok(NtReply::io_data(status, output, out, io_status))
}
