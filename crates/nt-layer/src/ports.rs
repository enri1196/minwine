//! Completion ports (M9 Task 12, D267): the NT `IoCompletion` object over
//! the engine's port ([`crate::sync`]), its calls, and a file object's
//! association.
//!
//! - A handle holds a [`PortObject`]: the engine port and its NT name. The
//!   last handle closes the port (its removers get
//!   `STATUS_ABANDONED_WAIT_0`); a file's association keeps the engine
//!   object, not the port open.
//! - A removal blocks outside the NT-layer lock as a [`RemoveOp`], like a
//!   wait (D69), and writes its packets when it returns.
//! - Association ([`associate`]) is stored on the file object, so every
//!   handle to it posts to the port with the same full-width key.

use std::sync::Arc;

use guest_mem::to_bytes;
use nt_abi::{NtReply, ObjectAttributes, Output, RemoveOutputs};
use nt_types::abi::{FileIoCompletionInformation, IoCompletionBasicInformation, IoStatusBlock, Plain};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::sync::{OBJ_OPENIF, io_completion as ioc};
use nt_types::{Handle, NtStatus};

use crate::sync::{Engine, Packet, RemoveSpec, SyncError, SyncObject, Timeout};
use crate::waits::{Named, Use, new_entry, object_name};
use crate::{CallCtx, NtLayer, Object};

/// A completion port, as handles see it.
#[derive(Debug)]
pub struct PortObject {
    pub obj: SyncObject,
    /// The full NT name, for a named port.
    pub name: Option<String>,
}

/// A file object's port and key (D267 item 3).
#[derive(Clone, Debug)]
pub struct Association {
    pub port: SyncObject,
    pub key: u64,
}

/// `NtCreateIoCompletion`.
pub(crate) fn create(
    b: &mut NtLayer,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
    concurrency: u32,
) -> Result<NtReply, NtStatus> {
    let attributes = object.map_or(0, |o| o.attributes);
    let name = match object {
        Some(o) => object_name(b, o, Use::Create)?,
        None => None,
    };
    let granted = ioc::MAPPING.map(access);
    if let Some(n) = &name
        && let Some(existing) = b.names.find(n, attributes & OBJ_CASE_INSENSITIVE != 0)
    {
        if attributes & OBJ_OPENIF == 0 {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        let Named::Port(p) = existing else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let handle = b.handles.insert_entry(new_entry(Object::IoCompletion(p), granted, attributes))?;
        return Ok(NtReply::Handle { status: NtStatus::OBJECT_NAME_EXISTS, handle, handle_out, extra: Vec::new() });
    }
    // 0: as many as there are processors (documented).
    let concurrency = if concurrency == 0 { b.system.number_of_processors.max(1) } else { concurrency };
    let p = Arc::new(PortObject { obj: b.engine.create_port(concurrency), name: name.clone() });
    let handle = b.handles.insert_entry(new_entry(Object::IoCompletion(p.clone()), granted, attributes))?;
    if let Some(n) = &name
        && let Err(s) = b.names.insert(n, Named::Port(p.clone()))
    {
        let _ = b.handles.remove(handle);
        b.engine.close_port(&p.obj);
        return Err(s);
    }
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// `NtOpenIoCompletion`.
pub(crate) fn open(
    b: &mut NtLayer,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    let name = object_name(b, object, Use::Open)?.ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
    let found =
        b.names.find(&name, object.attributes & OBJ_CASE_INSENSITIVE != 0).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let Named::Port(p) = found else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let granted = ioc::MAPPING.map(access);
    let handle = b.handles.insert_entry(new_entry(Object::IoCompletion(p), granted, object.attributes))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The port behind `h`, with `needed` access.
pub(crate) fn port_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Arc<PortObject>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::IoCompletion(p) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(p.clone())
}

/// `NtSetIoCompletion(Ex)` (D267 item 6): a user packet, bounded.
pub(crate) fn set(b: &mut NtLayer, port: Handle, reserve: Handle, packet: Packet) -> Result<NtReply, NtStatus> {
    let p = port_of(b, port, ioc::MODIFY_STATE)?;
    if reserve != Handle::NULL {
        // D1301.
        return crate::base::reserve::post(b, &p.obj, reserve, packet).map(|()| NtReply::Status(NtStatus::SUCCESS));
    }
    match b.engine.post(&p.obj, packet, true) {
        Ok(()) => Ok(NtReply::Status(NtStatus::SUCCESS)),
        Err(SyncError::Overflow) => Err(NtStatus::INSUFFICIENT_RESOURCES),
        Err(_) => Err(NtStatus::INVALID_HANDLE),
    }
}

/// `NtQueryIoCompletion`: `IoCompletionBasicInformation` {Depth}.
pub(crate) fn query(
    b: &NtLayer,
    port: Handle,
    class: u32,
    buffer: u64,
    length: u32,
    return_length: Option<guest_mem::GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    if class != ioc::BASIC_INFORMATION {
        return Err(NtStatus::INVALID_INFO_CLASS);
    }
    if length as usize != IoCompletionBasicInformation::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if buffer == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let p = port_of(b, port, ioc::QUERY_STATE)?;
    let depth = b.engine.port_depth(&p.obj).map_err(|_| NtStatus::INVALID_HANDLE)?;
    let depth = i32::try_from(depth).unwrap_or(i32::MAX);
    let mut outputs = vec![Output::new(buffer, to_bytes(&IoCompletionBasicInformation { depth }))];
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, IoCompletionBasicInformation::SIZE as u32));
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// A removal that blocks outside the NT-layer lock (D267 item 7).
#[derive(Debug)]
pub struct RemoveOp {
    engine: Engine,
    port: SyncObject,
    owner: u32,
    max: usize,
    timeout: Timeout,
    alertable: bool,
    outputs: RemoveOutputs,
}

/// `NtRemoveIoCompletion(Ex)`: resolve the port now, remove later.
pub(crate) fn remove(
    b: &NtLayer,
    ctx: &CallCtx,
    port: Handle,
    outputs: RemoveOutputs,
    max: usize,
    timeout: Option<i64>,
    alertable: bool,
) -> Result<RemoveOp, NtStatus> {
    let p = port_of(b, port, ioc::MODIFY_STATE)?;
    Ok(RemoveOp {
        engine: b.engine.clone(),
        port: p.obj.clone(),
        owner: ctx.tid,
        max,
        timeout: crate::waits::timeout(timeout),
        alertable,
        outputs,
    })
}

impl RemoveOp {
    /// Remove; `None` if the thread's waits were cancelled (process exit).
    pub fn run(&self) -> Option<NtReply> {
        let spec = RemoveSpec {
            port: &self.port,
            owner: self.owner,
            max: self.max,
            timeout: self.timeout,
            alertable: self.alertable,
        };
        let status = match self.engine.remove(spec) {
            Ok(packets) => return Some(self.reply(&packets)),
            Err(SyncError::Cancelled) => return None,
            Err(SyncError::Timeout) => NtStatus::TIMEOUT,
            Err(SyncError::Alerted) => NtStatus::ALERTED,
            Err(SyncError::Abandoned) => NtStatus::ABANDONED_WAIT_0,
            Err(_) => NtStatus::INVALID_HANDLE,
        };
        // Nothing removed: `NtRemoveIoCompletionEx` reports 0 entries.
        Some(match self.outputs {
            RemoveOutputs::Many { removed, .. } => NtReply::Out { status, outputs: vec![Output::u32(removed, 0)] },
            RemoveOutputs::One { .. } => NtReply::Status(status),
        })
    }

    /// The packets as the call writes them.
    fn reply(&self, packets: &[Packet]) -> NtReply {
        match self.outputs {
            RemoveOutputs::One { key, context, io_status } => {
                let p = packets.first().copied().unwrap_or_default();
                NtReply::Out {
                    status: NtStatus::SUCCESS,
                    outputs: vec![
                        Output::u64(key, p.key),
                        Output::u64(context, p.context),
                        Output::io_status(io_status, NtStatus(p.status), p.information),
                    ],
                }
            }
            RemoveOutputs::Many { entries, removed } => {
                let mut data = Vec::with_capacity(packets.len() * FileIoCompletionInformation::SIZE);
                for p in packets {
                    data.extend(to_bytes(&FileIoCompletionInformation {
                        key_context: p.key,
                        apc_context: p.context,
                        // The status zero-extended, as `Output::io_status`.
                        io_status_block: IoStatusBlock { status: u64::from(p.status), information: p.information },
                    }));
                }
                NtReply::Out {
                    status: NtStatus::SUCCESS,
                    outputs: vec![Output::new(entries.addr(), data), Output::u32(removed, packets.len() as u32)],
                }
            }
        }
    }
}

/// `NtSetInformationFile(FileCompletionInformation)` (D267 item 3): the object
/// of `cell`, opened in `mode`, gets `port` (needs `MODIFY_STATE`) and `key`,
/// once; a synchronous file object none (D269).
pub(crate) fn associate(
    b: &NtLayer,
    cell: &std::sync::Mutex<Option<Association>>,
    mode: u32,
    port: Handle,
    key: u64,
) -> Result<(), NtStatus> {
    let p = port_of(b, port, ioc::MODIFY_STATE)?;
    // A synchronous file object takes no port, observed natively (D269).
    use nt_types::file::options::{FILE_SYNCHRONOUS_IO_ALERT, FILE_SYNCHRONOUS_IO_NONALERT};
    if mode & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut slot = cell.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    *slot = Some(Association { port: p.obj.clone(), key });
    Ok(())
}

/// The last handle of a port closed (D267 item 8).
pub(crate) fn closed(b: &NtLayer, p: &PortObject) {
    b.engine.close_port(&p.obj);
}
