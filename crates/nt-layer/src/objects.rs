//! Handles as objects (plan M4): `NtDuplicateObject`, `NtQueryObject` and
//! `NtSetInformationObject`.
//!
//! - Only the current process exists, so both process arguments of a
//!   duplicate must name it (`-1`, or a handle duplicated from it).
//! - D58's source-access bound applies except to sections: Windows permits
//!   a section duplicate to widen access (D173). `DUPLICATE_CLOSE_SOURCE`
//!   closes the source even when the duplicate fails, as Windows documents.
//! - Duplicating `-1` or `-2` gives a real handle to the process or the
//!   main thread.

use guest_mem::GuestPtr;
use nt_abi::NtReply;
use nt_types::file::{OBJ_INHERIT, access as acc, duplicate as dup, object_class as oc};
use nt_types::layout::{object_basic_information as obi, object_handle_flag_information as ohf};
use nt_types::{Handle, NtStatus};

use crate::handles::{Entry, PROCESS_ALL_ACCESS, THREAD_ALL_ACCESS};
use crate::{Access, CallCtx, NtLayer, Object, StdStream, files};

/// Is `h` the current process: `-1`, or a real handle to it?
fn is_own_process(b: &NtLayer, h: Handle) -> Result<(), NtStatus> {
    if h == Handle::CURRENT_PROCESS {
        return Ok(());
    }
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    match b.handles.get(h)?.object {
        Object::Process => Ok(()),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn duplicate(
    b: &mut NtLayer,
    ctx: &CallCtx,
    source_process: Handle,
    source: Handle,
    target_process: Handle,
    target_out: Option<GuestPtr<Handle>>,
    access: u32,
    attributes: u32,
    options: u32,
) -> Result<NtReply, NtStatus> {
    is_own_process(b, source_process)?;
    let (object, granted, inherit) = match source {
        Handle::CURRENT_PROCESS => (Object::Process, PROCESS_ALL_ACCESS, false),
        Handle::CURRENT_THREAD => (Object::Thread(b.threads.current(ctx)?), THREAD_ALL_ACCESS, false),
        h => {
            let e = b.handles.get(h)?;
            (e.object.clone(), e.access.0, e.inherit)
        }
    };
    let close_source = options & dup::CLOSE_SOURCE != 0 && !source.is_pseudo();
    let r = (|| {
        is_own_process(b, target_process)?;
        let Some(out) = target_out else {
            return if options & dup::CLOSE_SOURCE != 0 { Ok(None) } else { Err(NtStatus::INVALID_PARAMETER) };
        };
        let new_access = if options & dup::SAME_ACCESS != 0 {
            granted
        } else {
            let want = match &object {
                Object::Process | Object::Child(_) => nt_types::sync::process::MAPPING.map(access),
                Object::ChildThread(_) => nt_types::sync::thread::MAPPING.map(access),
                // A duplicate cannot add rights to a key (D305).
                Object::Key(_) => {
                    let want = nt_types::registry::MAPPING.map(access & !nt_types::registry::access::WOW64_RES);
                    if want & !granted != 0 {
                        return Err(NtStatus::ACCESS_DENIED);
                    }
                    want
                }
                Object::Thread(_) => nt_types::sync::thread::MAPPING.map(access),
                Object::Sync(s) => crate::waits::mapping(s.kind).map(access),
                Object::IoCompletion(_) => nt_types::sync::io_completion::MAPPING.map(access),
                Object::Token => crate::tokens::map(access),
                // Sections have their own rights; the file fallback below
                // would map the generic rights wrongly (D170/D173).
                // Duplicate MAXIMUM_ALLOWED grants zero, unlike create/open.
                Object::Section(_) => {
                    nt_types::section::MAPPING.map(access & !acc::MAXIMUM_ALLOWED) & nt_types::section::VALID_ACCESS
                }
                _ => nt_types::file::access::map_generic(access),
            };
            // D173: Windows permits a section duplicate to widen access.
            if !matches!(object, Object::Section(_)) && want & !granted != 0 {
                return Err(NtStatus::ACCESS_DENIED);
            }
            want
        };
        let inherit = if options & dup::SAME_ATTRIBUTES != 0 { inherit } else { attributes & OBJ_INHERIT != 0 };
        let entry = Entry { object: object.clone(), access: Access(new_access), inherit, protect: false };
        Ok(Some((b.handles.insert_entry(entry)?, out)))
    })();
    if close_source && b.handles.get(source).is_ok_and(|e| !e.protect) {
        let _ = b.drop_handle(source);
    }
    match r? {
        Some((handle, handle_out)) => {
            Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
        }
        None => Ok(NtReply::Status(NtStatus::SUCCESS)),
    }
}

/// The entry for a handle, pseudo-handles included (as `Process` and
/// `Thread` with all access).
fn lookup(b: &NtLayer, ctx: &CallCtx, h: Handle) -> Result<(Object, u32, bool, bool), NtStatus> {
    match h {
        Handle::CURRENT_PROCESS => Ok((Object::Process, PROCESS_ALL_ACCESS, false, false)),
        Handle::CURRENT_THREAD => Ok((Object::Thread(b.threads.current(ctx)?), THREAD_ALL_ACCESS, false, false)),
        h => {
            let e = b.handles.get(h)?;
            Ok((e.object.clone(), e.access.0, e.inherit, e.protect))
        }
    }
}

fn type_name(o: &Object) -> &'static str {
    match o {
        Object::File(_)
        | Object::StdStream(_)
        | Object::NullDevice
        | Object::NamedPipeRoot
        | Object::CngDevice(_)
        | Object::Console(_) => "File",
        Object::Process | Object::Child(_) => "Process",
        Object::Thread(_) | Object::ChildThread(_) => "Thread",
        Object::Key(_) => "Key",
        Object::Token => "Token",
        Object::Sync(s) => match s.kind {
            nt_abi::SyncKind::Event => "Event",
            nt_abi::SyncKind::Mutant => "Mutant",
            nt_abi::SyncKind::Semaphore => "Semaphore",
            nt_abi::SyncKind::Timer if crate::timers::is_timer2(s) => "IRTimer",
            nt_abi::SyncKind::Timer => "Timer",
        },
        Object::Section(_) => "Section",
        Object::IoCompletion(_) => "IoCompletion",
    }
}

/// `OBJECT_TYPE_INFORMATION` (x64): `TypeName`, then counters; the name
/// follows.
const TYPE_INFO_SIZE: usize = 0x68;

/// `NtQueryObject`: returns the status, the bytes for the buffer, and the
/// `ReturnLength`.
pub(crate) fn query(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Result<(NtStatus, Vec<u8>, u32), NtStatus> {
    let (object, granted, inherit, protect) = lookup(b, ctx, h)?;
    let unicode = |name: &str, at: usize| -> Vec<u8> {
        // UNICODE_STRING { Length, MaximumLength, Buffer } then the units.
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut v = vec![0u8; 16];
        v[0..2].copy_from_slice(&(units.len() as u16).to_le_bytes());
        v[2..4].copy_from_slice(&(units.len() as u16 + 2).to_le_bytes());
        if !units.is_empty() {
            v[8..16].copy_from_slice(&(buffer + at as u64).to_le_bytes());
        }
        v.extend(units);
        v.extend([0, 0]);
        v
    };
    let data = match class {
        oc::BASIC => {
            if length as usize != obi::SIZE {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            let mut v = vec![0u8; obi::SIZE];
            let attrs = ((inherit as u32) * OBJ_INHERIT) | ((protect as u32) * nt_types::file::OBJ_PROTECT_CLOSE);
            v[obi::ATTRIBUTES..obi::ATTRIBUTES + 4].copy_from_slice(&attrs.to_le_bytes());
            v[obi::GRANTED_ACCESS..obi::GRANTED_ACCESS + 4].copy_from_slice(&granted.to_le_bytes());
            v[obi::HANDLE_COUNT..obi::HANDLE_COUNT + 4].copy_from_slice(&1u32.to_le_bytes());
            v[obi::POINTER_COUNT..obi::POINTER_COUNT + 4].copy_from_slice(&1u32.to_le_bytes());
            return Ok((NtStatus::SUCCESS, v, obi::SIZE as u32));
        }
        oc::NAME => {
            let name = match &object {
                // An anonymous pipe end has no name (D282, a default: not
                // observed natively).
                Object::File(f) if f.pipe.is_some() => String::new(),
                Object::NamedPipeRoot => r"\Device\NamedPipe\".to_string(),
                Object::File(f) => {
                    let path = f.nt_path();
                    let crate::NtPath::File { root, .. } = &path else { unreachable!("file path") };
                    format!("{}{}", root.device_prefix(), files::volume_path(&path))
                }
                Object::NullDevice => r"\Device\Null".to_string(),
                Object::CngDevice(_) => r"\Device\CNG".to_string(),
                // `handles-object-name-*` (D651 item 3).
                Object::Console(_) => r"\Device\ConDrv".to_string(),
                Object::StdStream(StdStream::Stdin | StdStream::Stdout | StdStream::Stderr) => String::new(),
                Object::Process | Object::Thread(_) | Object::Child(_) | Object::ChildThread(_) => String::new(),
                Object::Sync(s) => s.name.clone().unwrap_or_default(),
                Object::Section(s) => s.name.clone().unwrap_or_default(),
                Object::IoCompletion(p) => p.name.clone().unwrap_or_default(),
                Object::Key(k) => b.registry.key_name(k).unwrap_or_default(),
                Object::Token => String::new(),
            };
            unicode(&name, 16)
        }
        oc::TYPE => {
            let mut v = unicode(type_name(&object), TYPE_INFO_SIZE);
            // The name goes after the whole structure.
            let name = v.split_off(16);
            v.resize(TYPE_INFO_SIZE, 0);
            v.extend(name);
            v
        }
        oc::HANDLE_FLAG => {
            if (length as usize) < ohf::SIZE {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            return Ok((NtStatus::SUCCESS, vec![inherit as u8, protect as u8], ohf::SIZE as u32));
        }
        c if c < oc::MAXIMUM => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if !buffer.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let needed = data.len() as u32;
    if (length as usize) < data.len() {
        // Too small: only the needed length is returned.
        return Ok((NtStatus::INFO_LENGTH_MISMATCH, Vec::new(), needed));
    }
    Ok((NtStatus::SUCCESS, data, needed))
}

/// `NtSetInformationObject`: the handle flags only.
pub(crate) fn set(b: &mut NtLayer, h: Handle, class: u32, data: &[u8]) -> Result<(), NtStatus> {
    match class {
        oc::HANDLE_FLAG => {}
        c if c < oc::MAXIMUM => return Err(NtStatus::INVALID_INFO_CLASS),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    }
    if data.len() != ohf::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if h.is_pseudo() {
        return Err(NtStatus::INVALID_HANDLE);
    }
    let e = b.handles.get_mut(h)?;
    e.inherit = data[ohf::INHERIT] != 0;
    e.protect = data[ohf::PROTECT_FROM_CLOSE] != 0;
    Ok(())
}
