//! Anonymous pipes (M9 Task 15 step 1, D282) and what anonymous and named
//! pipe ends share (step 2, D284; the named part is `named`).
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

use guest_mem::to_bytes;
use nt_abi::{CreateFile, CreateNamedPipe, IoStatusBlock, NtReply};
use nt_types::abi::{
    FileBasicInformation, FileNameInformation, FilePipeInformation, FilePipeLocalInformation, FilePipePeekBuffer,
    FileStandardInformation, Plain,
};
use nt_types::file::{access as acc, info_class as ic, options as opt, pipe, share};
use nt_types::{Handle, NtStatus};

use crate::files::ReadResult;
use crate::handles::{Entry, FileObject, PipeAttribute, PipeState};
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
    // An anonymous instance: a pipe-root handle and an empty name. A name
    // under the pipe file system is a named pipe (D284); the root itself is
    // no pipe name (observed, D283).
    let name = cp.object.name.clone().unwrap_or_default();
    if cp.object.root == Handle::NULL {
        if let Some(n) = crate::named::absolute_pipe_name(&name) {
            if n.is_empty() {
                return Err(NtStatus::OBJECT_NAME_INVALID);
            }
            return crate::named::create(b, &cp, n, access);
        }
        let text = crate::vfs::utf16_name(&name)?;
        return Err(match crate::vfs::normalize_absolute(&text) {
            Ok(_) => NtStatus::OBJECT_NAME_INVALID,
            // `\??\pipex`: no such device name (observed 2).
            Err(NtStatus::OBJECT_PATH_NOT_FOUND)
                if text.get(..4).is_some_and(|p| p == r"\??\") && !text[4..].contains('\\') =>
            {
                NtStatus::OBJECT_NAME_NOT_FOUND
            }
            Err(s) => s,
        });
    }
    if cp.object.root.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match &b.handles.get(cp.object.root)?.object {
        Object::NamedPipeRoot(_) if !name.is_empty() => return crate::named::create(b, &cp, &name, access),
        Object::NamedPipeRoot(_) => {}
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    }
    // An anonymous instance cannot be opened, only created (observed).
    if cp.disposition == d::FILE_OPEN {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    // An anonymous instance stays a byte stream with one direction (D282,
    // D283: recorded differences); named pipes have both (D284).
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
        named: None,
        ids: crate::handles::PipeIds { server: b.process_id() as u32, client: b.process_id() as u32 },
        attributes: Mutex::default(),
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
pub(crate) fn new_end(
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
        Object::NamedPipeRoot(_) if empty => None,
        Object::NamedPipeRoot(_) => {
            let name = cf.object.name.clone().unwrap_or_default();
            Some(crate::named::open_client(b, cf, &name, access))
        }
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
    if !p.server || p.named.is_some() {
        return Err(NtStatus::PIPE_NOT_AVAILABLE);
    }
    // A taken client end first: reopening the read end of a connected pair
    // is ERROR_PIPE_BUSY, not a direction error (run 48995863837
    // `reopen-anonymous-pipe no 231`, D833).
    if p.client.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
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
        named: None,
        ids: p.ids,
        attributes: Mutex::default(),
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
    if let Some(ne) = &p.named {
        return crate::named::read(f, ne, length).map(|(s, data)| {
            if s == NtStatus::BUFFER_OVERFLOW { ReadResult::Partial(data) } else { ReadResult::Data(data) }
        });
    }
    if length == 0 {
        // It waits for data or the writer's end (observed, D284).
        loop {
            match read_now(f, p, 0) {
                Some(r) => return r.map(|_| ReadResult::Data(Vec::new())),
                None if sys::pipe::is_nonblocking(&f.file).unwrap_or(false) => return Err(NtStatus::PIPE_EMPTY),
                None => {
                    let _ = sys::socket::readable(&f.file, None);
                }
            }
        }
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
    if !p.writes() {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if let Some(ne) = &p.named {
        return crate::named::write(f, ne, data);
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
    if !p.writes() {
        return Ok(());
    }
    // A named end waits for its direction's bytes in flight (D285).
    if let Some(ne) = &p.named {
        return crate::named::flush(f, ne);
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
    f: &FileObject,
    result: Result<(NtStatus, u64), NtStatus>,
    is_read: bool,
    is_listen: bool,
) -> Result<(NtStatus, u64), NtStatus> {
    if let Some(ne) = f.pipe.as_ref().and_then(|p| p.named.as_ref()) {
        return crate::named::completion_result(ne, result, is_read, is_listen);
    }
    match result {
        Ok((NtStatus::END_OF_FILE, 0)) if is_read => Err(NtStatus::PIPE_BROKEN),
        r => r,
    }
}

/// What fails at once, before a pipe request begins (D283): a read with no
/// writer and nothing queued, a write with no reader.
pub(crate) fn fails_at_once(f: &FileObject, is_write: bool, length: usize) -> Option<NtStatus> {
    let p = f.pipe.as_ref()?;
    if let Some(ne) = &p.named {
        return crate::named::fails_at_once(f, ne, is_write, length);
    }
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
/// (D283), closing once the other end is gone, else connected; a named
/// end's own states (D284).
fn state(f: &FileObject, p: &PipeState) -> Result<u32, NtStatus> {
    if let Some(ne) = &p.named {
        return ne.state(f);
    }
    Ok(if p.server && p.client.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        pipe::LISTENING_STATE
    } else if closing(f) {
        pipe::CLOSING_STATE
    } else {
        pipe::CONNECTED_STATE
    })
}

/// The bytes queued for the read end; 0 for the write end.
fn read_available(f: &FileObject, p: &PipeState) -> u32 {
    if let Some(ne) = &p.named {
        return ne.queued(f).0.min(u32::MAX as u64) as u32;
    }
    if p.reads() { sys::pipe::available(&f.file).unwrap_or(0).min(u32::MAX as u64) as u32 } else { 0 }
}

/// `FILE_PIPE_LOCAL_INFORMATION` (observed layout and values, D282, D284).
fn local_information(f: &FileObject, p: &PipeState) -> Result<Vec<u8>, NtStatus> {
    let state = state(f, p)?;
    let write_quota = if let Some(ne) = &p.named {
        // The quota less the bytes in flight of the end's direction (D285).
        crate::named::write_quota_available(f, ne)
    } else if p.reads() {
        // The end's own outbound direction is unused.
        if p.server { p.outbound_quota } else { p.inbound_quota }
    } else {
        let queued = sys::pipe::available(&f.file).unwrap_or(0);
        (p.flow_quota() as u64).saturating_sub(queued) as u32
    };
    let (kind, config, instances) = match &p.named {
        Some(ne) => (ne.message as u32, ne.config, ne.instances()),
        None => (pipe::BYTE_STREAM_TYPE, pipe::FULL_DUPLEX, 1),
    };
    Ok(to_bytes(&FilePipeLocalInformation {
        named_pipe_type: kind,
        named_pipe_configuration: config,
        maximum_instances: p.max_instances,
        current_instances: instances,
        inbound_quota: p.inbound_quota,
        read_data_available: read_available(f, p),
        outbound_quota: p.outbound_quota,
        write_quota_available: write_quota,
        named_pipe_state: state,
        named_pipe_end: if p.server { pipe::SERVER_END } else { pipe::CLIENT_END },
    }))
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
    let e = b.handles.get(h)?;
    let (object, granted) = (e.object.clone(), e.access.0);
    let f = match &object {
        Object::File(f) if f.pipe.is_some() => f.clone(),
        Object::File(_)
        | Object::StdStream(_)
        | Object::NullDevice(_)
        | Object::NamedPipeRoot(_)
        | Object::CngDevice(_)
        | Object::Console(_) => {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    let p = f.pipe.as_ref().expect("a pipe end");
    // An outbound server end has no FILE_READ_ATTRIBUTES (observed, D284).
    if matches!(class, ic::FILE_PIPE_INFORMATION | ic::FILE_PIPE_LOCAL_INFORMATION)
        && granted & acc::FILE_READ_ATTRIBUTES == 0
    {
        return Err(NtStatus::ACCESS_DENIED);
    }
    match class {
        ic::FILE_PIPE_INFORMATION => {
            if (length as usize) < FilePipeInformation::SIZE {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            let nowait = sys::pipe::is_nonblocking(&f.file).unwrap_or(false)
                || p.named.as_ref().is_some_and(|n| n.nowait.load(std::sync::atomic::Ordering::Relaxed));
            let completion = if nowait { pipe::COMPLETE_OPERATION } else { pipe::QUEUE_OPERATION };
            let mode = p.named.as_ref().map_or(pipe::BYTE_STREAM_MODE, crate::named::read_mode);
            Ok(to_bytes(&FilePipeInformation { read_mode: mode, completion_mode: completion }))
        }
        ic::FILE_PIPE_LOCAL_INFORMATION => {
            if (length as usize) < FilePipeLocalInformation::SIZE {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            local_information(&f, p)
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
        ic::FILE_STANDARD_INFORMATION => to_bytes(&FileStandardInformation {
            allocation_size: (p.inbound_quota as u64 + p.outbound_quota as u64) as i64,
            end_of_file: read_available(f, p) as i64,
            number_of_links: 1,
            delete_pending: 1,
            ..Default::default()
        }),
        ic::FILE_NAME_INFORMATION | ic::FILE_NORMALIZED_NAME_INFORMATION => {
            // An anonymous pipe has no name: success, length 0.
            let _ = length;
            to_bytes(&FileNameInformation { file_name_length: 0 })
        }
        ic::FILE_POSITION_INFORMATION => vec![0; 8],
        ic::FILE_MODE_INFORMATION => f.mode.to_le_bytes().to_vec(),
        ic::FILE_ACCESS_INFORMATION => granted.to_le_bytes().to_vec(),
        ic::FILE_BASIC_INFORMATION => {
            to_bytes(&FileBasicInformation { file_attributes: nt_types::file::attribute::NORMAL, ..Default::default() })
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

/// `NtSetInformationFile(FilePipeInformation)` (observed, D282, D284):
/// byte read mode only on an anonymous end; message read mode on a named
/// message pipe; completion mode 1 is `PIPE_NOWAIT`, the end's open file
/// description's `O_NONBLOCK`.
pub(crate) fn set_information(f: &FileObject, granted: u32, data: &[u8]) -> Result<(), NtStatus> {
    let Some(info) = FilePipeInformation::read_from(data) else {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    };
    if granted & acc::FILE_WRITE_ATTRIBUTES == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let (read_mode, completion) = (info.read_mode, info.completion_mode);
    if let Some(ne) = f.pipe.as_ref().and_then(|p| p.named.as_ref()) {
        return crate::named::set_modes(f, ne, read_mode, completion);
    }
    if read_mode != pipe::BYTE_STREAM_MODE || completion > pipe::COMPLETE_OPERATION {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    sys::pipe::set_nonblocking(&f.file, completion == pipe::COMPLETE_OPERATION).map_err(|_| NtStatus::UNSUCCESSFUL)
}

/// `FSCTL_PIPE_IMPERSONATE` (D1281): the calling thread impersonates the
/// pipe's client. Every client is the same user (D798), and the level it
/// asked for is not carried, so it is `SecurityImpersonation`, the level
/// Learn gives a client that asks for none.
pub(crate) fn impersonate(
    b: &mut NtLayer,
    ctx: &crate::CallCtx,
    h: Handle,
    io_status: guest_mem::GuestPtr<IoStatusBlock>,
) -> Result<NtReply, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match &b.handles.get(h)?.object {
        Object::File(f) if f.pipe.is_some() => crate::named::may_impersonate(f)?,
        Object::File(_)
        | Object::StdStream(_)
        | Object::NullDevice(_)
        | Object::NamedPipeRoot(_)
        | Object::Console(_)
        | Object::CngDevice(_) => return Err(NtStatus::INVALID_DEVICE_REQUEST),
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
    let client = crate::tokens::of_client(b, crate::tokens::IMPERSONATION)?;
    crate::threads::set_impersonation(b, ctx, Handle::CURRENT_THREAD, 0, Some(client))?;
    Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status))
}

/// `NtFsControlFile` (D282, D284): `FSCTL_PIPE_PEEK` on a pipe end and
/// `FSCTL_PIPE_DISCONNECT` on a named server end; `FSCTL_PIPE_LISTEN` and
/// `FSCTL_PIPE_WAIT` are dispatched before this (they can wait). Every other
/// control code is `STATUS_NOT_IMPLEMENTED` (Task 17 owns the rest).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fs_control(
    b: &mut NtLayer,
    h: Handle,
    notify: nt_abi::IoNotify,
    io_status: guest_mem::GuestPtr<IoStatusBlock>,
    code: u32,
    input: &[u8],
    output: guest_mem::GuestPtr<u8>,
    output_length: u32,
) -> Result<NtReply, NtStatus> {
    let attribute = matches!(
        code,
        pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE
            | pipe::FSCTL_PIPE_SET_PIPE_ATTRIBUTE
            | pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE
            | pipe::FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE
            | pipe::FSCTL_PIPE_GET_HANDLE_ATTRIBUTE
            | pipe::FSCTL_PIPE_SET_HANDLE_ATTRIBUTE
            | pipe::FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE
    );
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
        // Every file system control code on `\Device\CNG` (`cng-fsctl-rng`, D575).
        Object::CngDevice(_) => return Err(NtStatus::INVALID_DEVICE_REQUEST),
        Object::File(_)
        | Object::StdStream(_)
        | Object::NullDevice(_)
        | Object::NamedPipeRoot(_)
        | Object::Console(_) => {
            return Err(if attribute || matches!(code, pipe::FSCTL_PIPE_PEEK | pipe::FSCTL_PIPE_DISCONNECT) {
                NtStatus::INVALID_DEVICE_REQUEST
            } else {
                NtStatus::NOT_IMPLEMENTED
            });
        }
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    let p = f.pipe.as_ref().expect("a pipe end");
    if attribute {
        // A refusal completes the request too: the IO_STATUS_BLOCK holds it
        // (npipe-id probe run r2, fsctl-*-on-client).
        return Ok(match attribute_of(&f, p, code, input, output_length) {
            Ok(Some(v)) => NtReply::io_data(NtStatus::SUCCESS, output, v, io_status),
            Ok(None) => NtReply::io(NtStatus::SUCCESS, 0, io_status),
            Err(s) => NtReply::io(s, 0, io_status),
        });
    }
    if code == pipe::FSCTL_PIPE_DISCONNECT {
        // A client end, or an anonymous end: an illegal function (observed
        // for a named client, default for an anonymous end).
        crate::named::disconnect(&f)?;
        // The connection's attributes end with it (inferred, D1261).
        p.attributes.lock().unwrap_or_else(|e| e.into_inner()).retain(|a| a.kind != 1);
        return Ok(NtReply::io(NtStatus::SUCCESS, 0, io_status));
    }
    if code != pipe::FSCTL_PIPE_PEEK {
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    // Shorter than the header: an invalid parameter (observed, D283).
    if (output_length as usize) < FilePipePeekBuffer::SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if !p.reads() || !granted.contains(Access::READ) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let room = output_length as usize - FilePipePeekBuffer::SIZE;
    let (state, queued, message_length, data) = match &p.named {
        Some(ne) => crate::named::peek(&f, ne, room)?,
        None => {
            let queued = sys::pipe::available(&f.file).unwrap_or(0);
            if queued == 0 && closing(&f) {
                return Err(NtStatus::PIPE_BROKEN);
            }
            let data = sys::pipe::peek(f.file.as_fd(), room).map_err(|_| NtStatus::UNSUCCESSFUL)?;
            (state(&f, p)?, queued, 0, data)
        }
    };
    let header = FilePipePeekBuffer {
        named_pipe_state: state,
        read_data_available: queued.min(u32::MAX as u64) as u32,
        number_of_messages: u32::from(message_length > 0),
        message_length: message_length.min(u32::MAX as u64) as u32,
    };
    let mut out = vec![0; FilePipePeekBuffer::SIZE];
    header.write_to(&mut out);
    let status = if (data.len() as u64) < queued.max(message_length) && data.len() == room {
        NtStatus::BUFFER_OVERFLOW
    } else {
        NtStatus::SUCCESS
    };
    out.extend(data);
    Ok(NtReply::io_data(status, output, out, io_status))
}

/// The pipe attribute requests (D347, D1121, D1261; Task 15 follow-up npipe-id
/// probe runs r1 and r2): a GET's name must end with its NUL (else
/// `STATUS_INVALID_PARAMETER`) and is matched exactly; the output takes the
/// 4-byte value (`STATUS_BUFFER_TOO_SMALL` below that). The connection
/// attribute knows `ClientProcessId` and `ClientSessionId`
/// (`STATUS_NOT_FOUND` with no client connected), the pipe attribute
/// `ServerProcessId` (native run 51756426351, D1261) and `ServerSessionId`
/// (inferred). The server's ids come by minwine's private request too, from
/// either end. The session is 0, the PEB's.
///
/// A program may set attributes of its own of each kind (observed there).
/// They are kept with the end they were set through and read back through it;
/// whether Windows shows a pipe's or a connection's to other ends is not
/// observed. The names above stay the system's: `STATUS_ACCESS_DENIED`
/// (inferred). A pipe attribute without a value is `STATUS_ACCESS_DENIED`,
/// and with the connection attributes' names success and nothing, both as the
/// npipe-id runs show for `0x11002C` (their `fsctl-pipe-attribute-*` lines,
/// which took the code for the GET one); one of the other kinds is
/// `STATUS_NOT_SUPPORTED` (not observed).
fn attribute_of(
    f: &FileObject,
    p: &PipeState,
    code: u32,
    input: &[u8],
    output_length: u32,
) -> Result<Option<Vec<u8>>, NtStatus> {
    const SYSTEM: [&[u8]; 4] = [b"ClientProcessId", b"ClientSessionId", b"ServerProcessId", b"ServerSessionId"];
    let kind = match code {
        pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE | pipe::FSCTL_PIPE_SET_PIPE_ATTRIBUTE => 0,
        pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE | pipe::FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE => 1,
        _ => 2,
    };
    // A SET's value follows the name's NUL.
    if matches!(
        code,
        pipe::FSCTL_PIPE_SET_PIPE_ATTRIBUTE
            | pipe::FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE
            | pipe::FSCTL_PIPE_SET_HANDLE_ATTRIBUTE
    ) {
        let end = input.iter().position(|&b| b == 0).ok_or(NtStatus::INVALID_PARAMETER)?;
        let (name, value) = (&input[..end], &input[end + 1..]);
        if value.is_empty() {
            return match (kind, name) {
                (0, b"ClientProcessId" | b"ClientSessionId") => Ok(None),
                (0, _) => Err(NtStatus::ACCESS_DENIED),
                _ => Err(NtStatus::NOT_SUPPORTED),
            };
        }
        if SYSTEM.contains(&name) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let mut kept = p.attributes.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|a| a.kind != kind || a.name != name);
        kept.push(PipeAttribute { kind, name: name.to_vec(), value: value.to_vec() });
        return Ok(None);
    }
    let Some((&0, name)) = input.split_last() else { return Err(NtStatus::INVALID_PARAMETER) };
    let (server, client) = match &p.named {
        Some(ne) => crate::named::connection_ids(f, ne, p.ids),
        None => ((p.ids.server != 0).then_some(p.ids.server), (p.ids.client != 0).then_some(p.ids.client)),
    };
    let (id, session) = match (code, name) {
        (pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE, b"ClientProcessId") => (client, false),
        (pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE, b"ClientSessionId") => (client, true),
        (pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE | pipe::FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE, b"ServerProcessId") => {
            (server, false)
        }
        (pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE | pipe::FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE, b"ServerSessionId") => {
            (server, true)
        }
        (pipe::FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE, _) => return Err(NtStatus::NOT_FOUND),
        _ => {
            let kept = p.attributes.lock().unwrap_or_else(|e| e.into_inner());
            let a = kept.iter().find(|a| a.kind == kind && a.name == name).ok_or(NtStatus::NOT_FOUND)?;
            return if (output_length as usize) < a.value.len() {
                Err(NtStatus::BUFFER_TOO_SMALL)
            } else {
                Ok(Some(a.value.clone()))
            };
        }
    };
    if output_length < 4 {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let id = id.ok_or(NtStatus::NOT_FOUND)?;
    Ok(Some(if session { nt_types::sync::SESSION_ID } else { id }.to_le_bytes().to_vec()))
}

/// A read that never blocks (D284): `None` when it has to wait. The
/// zero-length read of an anonymous end waits for data or the writer's end
/// and leaves the data queued.
pub(crate) fn read_now(f: &FileObject, p: &PipeState, length: usize) -> Option<Result<(NtStatus, Vec<u8>), NtStatus>> {
    if let Some(ne) = &p.named {
        return crate::named::read_now(f, ne, length);
    }
    let queued = sys::pipe::available(&f.file).unwrap_or(0);
    if queued == 0 {
        return closing(f).then_some(Err(NtStatus::PIPE_BROKEN));
    }
    if length == 0 {
        return Some(Ok((NtStatus::SUCCESS, Vec::new())));
    }
    let mut buf = vec![0u8; length];
    match (&f.file).read(&mut buf) {
        Ok(0) => Some(Err(NtStatus::PIPE_BROKEN)),
        Ok(n) => {
            buf.truncate(n);
            Some(Ok((NtStatus::SUCCESS, buf)))
        }
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => None,
        Err(e) => Some(Err(host_status(&e))),
    }
}

/// Would a readiness request of `f` complete now (data, a message, the
/// other end gone, or a named instance that refuses I/O)? It then completes
/// before its call returns, as on Windows (observed, D284). Consumes nothing.
/// A message held in part waits for its continuation unless what is held
/// already answers a read of `length` (D285).
pub(crate) fn ready(f: &FileObject, length: usize) -> bool {
    // A HID collection's report (D942).
    if f.hid.is_some() {
        return crate::hid::ready(f);
    }
    // A mailslot's message, or a read that does not wait for one (D1301).
    if f.mailslot.is_some() {
        return crate::base::mailslot::ready(f);
    }
    let Some(p) = &f.pipe else { return false };
    if let Some(ne) = &p.named {
        if !matches!(ne.settle(f), None | Some(crate::named::ServerState::Connected)) {
            return true;
        }
        if let Some(r) = ne.rest.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            && (r.left == 0 || r.data.len() >= length.max(1))
        {
            return true;
        }
    }
    sys::socket::readable(&f.file, Some(0)).unwrap_or(false)
}

pub use crate::named::{PipeWrite, WriteStep};

/// Is this request a write of a named pipe end the reactor runs step by
/// step (D285: it pends until the quota allows it)?
pub fn write_op(f: &FileObject, op: &crate::pending::Operation) -> bool {
    matches!(op, crate::pending::Operation::Write { .. }) && f.pipe.as_ref().is_some_and(|p| p.named.is_some())
}

/// One step of a named pipe write (D285); never blocks.
pub fn write_step(f: &FileObject, w: &mut PipeWrite) -> WriteStep {
    crate::named::write_step(f, w)
}

/// A cancel of a named pipe write in progress (D285).
pub fn write_cancel(f: &FileObject, w: &mut PipeWrite) -> crate::pending::IoResult {
    crate::named::write_cancel(f, w)
}

/// A request the reactor completes on readiness, not with a ring read
/// (D284): a zero-length pipe read, a read of a named pipe end (every byte
/// it delivers is counted for the writer's quota, D285), a listen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollOp {
    Read(usize),
    Listen,
    /// A directory change-notification request (D297): its descriptor is
    /// the watch's inotify instance.
    Notify(usize),
}

/// The descriptor a readiness request of `f` polls: the watch's inotify
/// instance for a notify request (D297), else the file's own.
pub fn poll_fd(f: &Arc<FileObject>, op: PollOp) -> sys::uring::Holder {
    match op {
        PollOp::Notify(_) => crate::dirnotify::holder(f).unwrap_or_else(|| f.clone()),
        _ => f.clone(),
    }
}

/// Does this request of `f` complete on readiness?
pub fn poll_op(f: &FileObject, op: &crate::pending::Operation) -> Option<PollOp> {
    if let crate::pending::Operation::Notify { length } = op {
        return Some(PollOp::Notify(*length));
    }
    // A HID collection's read waits for a report (D942), a mailslot's for a
    // message (D1301).
    if f.hid.is_some() || f.mailslot.is_some() {
        return match op {
            crate::pending::Operation::Read { length, .. } => Some(PollOp::Read(*length)),
            _ => None,
        };
    }
    let p = f.pipe.as_ref()?;
    match op {
        crate::pending::Operation::Listen => Some(PollOp::Listen),
        crate::pending::Operation::Read { length, .. } if *length == 0 || p.named.is_some() => {
            Some(PollOp::Read(*length))
        }
        _ => None,
    }
}

/// How long a readiness request of `f` waits before it ends with
/// `STATUS_IO_TIMEOUT`: a mailslot's read has a bound (D1301).
pub fn poll_bound(f: &FileObject, op: PollOp) -> Option<std::time::Duration> {
    matches!(op, PollOp::Read(_)).then(|| crate::base::mailslot::bound(f)).flatten()
}

/// The outcome of a readiness request once its descriptor is ready, or
/// `None` to wait again. Never blocks; called on the reactor thread
/// without the NT-layer lock.
pub fn poll_ready(f: &FileObject, op: PollOp) -> Option<(crate::pending::IoResult, Vec<u8>)> {
    match op {
        PollOp::Listen => crate::named::listen_ready(f).map(|r| (r, Vec::new())),
        PollOp::Notify(length) => crate::dirnotify::poll_ready(f, length),
        PollOp::Read(length) if f.hid.is_some() => match crate::hid::read_now(f, length)? {
            Ok((s, data)) => Some((Ok((s, data.len() as u64)), data)),
            Err(e) => Some((Err(e), Vec::new())),
        },
        PollOp::Read(length) if f.mailslot.is_some() => match crate::base::mailslot::read_now(f, length)? {
            Ok(data) => Some((Ok((NtStatus::SUCCESS, data.len() as u64)), data)),
            Err(e) => Some((Err(e), Vec::new())),
        },
        PollOp::Read(length) => match read_now(f, f.pipe.as_ref()?, length)? {
            Ok((s, data)) => Some((Ok((s, data.len() as u64)), data)),
            Err(e) => Some((Err(e), Vec::new())),
        },
    }
}
