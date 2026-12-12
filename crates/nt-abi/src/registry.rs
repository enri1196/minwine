//! The registry calls (M9 Task 19, D305 to D308), decoded. The argument
//! rules are Windows' as native runs r3 to r6 measured them: a NULL
//! `OBJECT_ATTRIBUTES` or object name is `STATUS_ACCESS_VIOLATION`, a NULL
//! `ResultLength` too, a misaligned value buffer
//! `STATUS_DATATYPE_MISALIGNMENT`.

use core::mem::offset_of;
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, field};

use nt_types::abi::{Acl, KeyValueEntry, Plain, SecurityDescriptor, SecurityDescriptorRelative, Sid};
use nt_types::{Handle, NtStatus, Sysno};

use crate::IoStatusBlock;
use crate::{IoNotify, NtRequest, ObjectAttributes, boolean, io_status_ptr, misaligned, opt_out_ptr, out_ptr};

/// The most value data a call copies in (D305: 1 GiB).
pub const MAX_VALUE_DATA: usize = 1 << 30;
/// The most entries `NtQueryMultipleValueKey` and `NtCompactKeys` take.
pub const MAX_ENTRIES: usize = 4096;

/// A registry call, decoded.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyRequest {
    /// `NtCreateKey`, `NtCreateKeyTransacted` (`transaction` its handle).
    Create {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
        title_index: u32,
        class: Option<Vec<u16>>,
        options: u32,
        disposition: Option<GuestPtr<u32>>,
        transaction: Option<Handle>,
    },
    /// `NtOpenKey` (options 0) and `NtOpenKeyEx`.
    Open {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
        options: u32,
    },
    /// `NtQueryKey`.
    Query {
        key: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        result_length: GuestPtr<u32>,
    },
    /// `NtEnumerateKey`.
    Enumerate {
        key: Handle,
        index: u32,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        result_length: GuestPtr<u32>,
    },
    /// `NtQueryValueKey`.
    QueryValue {
        key: Handle,
        name: Vec<u16>,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        result_length: GuestPtr<u32>,
    },
    /// `NtEnumerateValueKey`.
    EnumerateValue {
        key: Handle,
        index: u32,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        result_length: GuestPtr<u32>,
    },
    /// `NtSetValueKey`.
    SetValue {
        key: Handle,
        name: Vec<u16>,
        ty: u32,
        data: Vec<u8>,
    },
    Delete {
        key: Handle,
    },
    DeleteValue {
        key: Handle,
        name: Vec<u16>,
    },
    Flush {
        key: Handle,
    },
    Rename {
        key: Handle,
        name: Vec<u16>,
    },
    /// `NtSetInformationKey`: `length` the caller's, `data` its first bytes
    /// (every class takes 4 or 8).
    SetInformation {
        key: Handle,
        class: u32,
        length: u32,
        data: Vec<u8>,
    },
    /// `NtQueryMultipleValueKey`: each entry's name and the guest address
    /// of its `KEY_VALUE_ENTRY` (for its length, offset and type).
    QueryMultipleValues {
        key: Handle,
        entries: Vec<(Vec<u16>, u64)>,
        buffer: GuestPtr<u8>,
        length_ptr: GuestPtr<u32>,
        length: u32,
        required: Option<GuestPtr<u32>>,
    },
    /// `NtNotifyChangeKey` and `NtNotifyChangeMultipleKeys` (`subordinate`
    /// the one subordinate key's attributes, `count` the caller's count).
    Notify {
        key: Handle,
        notify: IoNotify,
        io_status: GuestPtr<IoStatusBlock>,
        filter: u32,
        watch_tree: bool,
        asynchronous: bool,
        count: u32,
        subordinate: Option<ObjectAttributes>,
    },
    /// `NtLoadKey` (flags 0) and `NtLoadKeyEx`.
    Load {
        target: ObjectAttributes,
        file: ObjectAttributes,
        flags: u32,
        trust_class: Handle,
        event: Handle,
        access: u32,
        root_out: Option<GuestPtr<Handle>>,
    },
    /// `NtUnloadKey` and `NtUnloadKeyEx`.
    Unload {
        target: ObjectAttributes,
        event: Handle,
    },
    /// `NtSaveKey` (format 1) and `NtSaveKeyEx`.
    Save {
        key: Handle,
        file: Handle,
        format: u32,
    },
    Restore {
        key: Handle,
        file: Handle,
        flags: u32,
    },
    Replace {
        new_file: ObjectAttributes,
        key: Handle,
        old_file: ObjectAttributes,
    },
    Compact {
        keys: Vec<Handle>,
    },
    Compress {
        key: Handle,
    },
    /// `NtQueryOpenSubKeys` (`buffer` None) and `NtQueryOpenSubKeysEx`.
    QueryOpenSubKeys {
        target: ObjectAttributes,
        count_out: Option<GuestPtr<u32>>,
        buffer: Option<(GuestPtr<u8>, u32)>,
        required: Option<GuestPtr<u32>>,
    },
    /// `MinwineQueryKeySecurity` (D307) and `NtQuerySecurityObject` (D844,
    /// a key's, a file's or a directory's): `NtQuerySecurityObject`'s
    /// arguments.
    QuerySecurity {
        key: Handle,
        info: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        needed: GuestPtr<u32>,
    },
    /// `MinwineSetKeySecurity` (D307) and `NtSetSecurityObject` (D844): the
    /// descriptor made self-relative.
    SetSecurity {
        key: Handle,
        info: u32,
        descriptor: Vec<u8>,
    },
}

/// A key call's `OBJECT_ATTRIBUTES`: NULL, or a NULL name, is an access
/// violation (r3).
fn key_object(mem: &dyn GuestMemory, addr: u64) -> Result<ObjectAttributes, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let oa = crate::read_object_attributes(mem, addr)?;
    if oa.name.is_none() {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    Ok(oa)
}

/// A `PUNICODE_STRING` value or key name: NULL is an access violation.
fn name(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u16>, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    crate::read_unicode_string(mem, addr)
}

/// A query's output buffer: 4-aligned when it holds anything (r3).
fn out_buffer(addr: u64, length: u32) -> Result<GuestPtr<u8>, NtStatus> {
    if length != 0 && misaligned(addr, 4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    Ok(GuestPtr::new(addr))
}

/// The bytes of a SID read first: its revision and sub-authority count.
const SID_HEAD: usize = offset_of!(Sid, identifier_authority);
/// The bytes of an ACL read first: through `AclSize`.
const ACL_HEAD: usize = offset_of!(Acl, ace_count);

/// Read a security descriptor, absolute or self-relative, and return it
/// self-relative (owner, group, SACL, DACL, in that order).
pub fn read_security_descriptor(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u8>, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    // Both forms start with the revision and the control; the
    // self-relative head is the first 20 bytes of either.
    let head = mem.read_pod(GuestPtr::<SecurityDescriptorRelative>::new(addr))?;
    if head.revision != 1 {
        return Err(NtStatus::INVALID_SECURITY_DESCR);
    }
    let control = head.control;
    const SELF_RELATIVE: u16 = 0x8000;
    const DACL_PRESENT: u16 = 0x0004;
    const SACL_PRESENT: u16 = 0x0010;
    // (owner, group, sacl, dacl) addresses.
    let parts: [u64; 4] = if control & SELF_RELATIVE != 0 {
        let at = |o: u32| if o == 0 { 0 } else { addr + u64::from(o) };
        [at(head.owner), at(head.group), at(head.sacl), at(head.dacl)]
    } else {
        // The absolute `SECURITY_DESCRIPTOR`: its parts as pointers.
        let abs = mem.read_pod(GuestPtr::<SecurityDescriptor>::new(addr))?;
        [abs.owner, abs.group, abs.sacl, abs.dacl]
    };
    // A SID's revision and count, then its 8-byte head and count
    // sub-authorities; an ACL's first 4 bytes for its size, then all of it:
    // the bytes read before, at the structs' offsets.
    let sid = |a: u64| -> Result<Vec<u8>, NtStatus> {
        let mut head = [0u8; SID_HEAD];
        mem.read(a, &mut head)?;
        let (revision, count) = (head[offset_of!(Sid, revision)], head[offset_of!(Sid, sub_authority_count)]);
        if revision != 1 || count > 15 {
            return Err(NtStatus::INVALID_SID);
        }
        mem.read_vec(a, offset_of!(Sid, sub_authority) + u32::SIZE * usize::from(count)).map_err(Into::into)
    };
    let acl = |a: u64| -> Result<Vec<u8>, NtStatus> {
        let mut head = [0u8; ACL_HEAD];
        mem.read(a, &mut head)?;
        let size = u16::read_from(&head[offset_of!(Acl, acl_size)..]).expect("in the head") as usize;
        if size < Acl::SIZE {
            return Err(NtStatus::INVALID_ACL);
        }
        mem.read_vec(a, size).map_err(Into::into)
    };
    let owner = if parts[0] != 0 { Some(sid(parts[0])?) } else { None };
    let group = if parts[1] != 0 { Some(sid(parts[1])?) } else { None };
    let sacl = if control & SACL_PRESENT != 0 && parts[2] != 0 { Some(acl(parts[2])?) } else { None };
    let dacl = if control & DACL_PRESENT != 0 && parts[3] != 0 { Some(acl(parts[3])?) } else { None };
    // The answer: a self-relative head (revision 1, `Sbz1` 0), then the
    // parts in this order, each offset its place.
    let mut out = SecurityDescriptorRelative { revision: 1, control: control | SELF_RELATIVE, ..Default::default() };
    let mut tail = Vec::new();
    let mut put = |part: Option<Vec<u8>>| match part {
        Some(p) => {
            let off = (SecurityDescriptorRelative::SIZE + tail.len()) as u32;
            tail.extend(p);
            off
        }
        None => 0,
    };
    out.owner = put(owner);
    out.group = put(group);
    out.sacl = put(sacl);
    out.dacl = put(dacl);
    let mut bytes = vec![0u8; SecurityDescriptorRelative::SIZE];
    out.write_to(&mut bytes);
    bytes.extend(tail);
    Ok(bytes)
}

/// Decode one of the registry calls.
pub(crate) fn decode(nr: Sysno, a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    let k = |r: KeyRequest| Ok(NtRequest::Key(r));
    match nr {
        Sysno::NtCreateKey | Sysno::NtCreateKeyTransacted => {
            // (KeyHandle, DesiredAccess, ObjectAttributes, TitleIndex, Class,
            //  CreateOptions, Disposition[, TransactionHandle])
            let handle_out = out_ptr(a[0], 8)?;
            let object = key_object(mem, a[2])?;
            let class = if a[4] == 0 { None } else { Some(crate::read_unicode_string(mem, a[4])?) };
            k(KeyRequest::Create {
                handle_out,
                access: a[1] as u32,
                object,
                title_index: a[3] as u32,
                class,
                options: a[5] as u32,
                disposition: opt_out_ptr(a[6], 4)?,
                transaction: (nr == Sysno::NtCreateKeyTransacted).then_some(Handle(a[7])),
            })
        }
        Sysno::NtOpenKey | Sysno::NtOpenKeyEx => {
            let handle_out = out_ptr(a[0], 8)?;
            let object = key_object(mem, a[2])?;
            let options = if nr == Sysno::NtOpenKeyEx { a[3] as u32 } else { 0 };
            k(KeyRequest::Open { handle_out, access: a[1] as u32, object, options })
        }
        Sysno::NtQueryKey => {
            // (KeyHandle, KeyInformationClass, KeyInformation, Length, ResultLength)
            let length = a[3] as u32;
            k(KeyRequest::Query {
                key: Handle(a[0]),
                class: a[1] as u32,
                buffer: out_buffer(a[2], length)?,
                length,
                result_length: out_ptr(a[4], 4)?,
            })
        }
        Sysno::NtEnumerateKey | Sysno::NtEnumerateValueKey => {
            // (KeyHandle, Index, Class, Buffer, Length, ResultLength)
            let length = a[4] as u32;
            let (key, index, class) = (Handle(a[0]), a[1] as u32, a[2] as u32);
            let (buffer, result_length) = (out_buffer(a[3], length)?, out_ptr(a[5], 4)?);
            k(if nr == Sysno::NtEnumerateKey {
                KeyRequest::Enumerate { key, index, class, buffer, length, result_length }
            } else {
                KeyRequest::EnumerateValue { key, index, class, buffer, length, result_length }
            })
        }
        Sysno::NtQueryValueKey => {
            // (KeyHandle, ValueName, Class, Buffer, Length, ResultLength)
            let length = a[4] as u32;
            k(KeyRequest::QueryValue {
                key: Handle(a[0]),
                name: name(mem, a[1])?,
                class: a[2] as u32,
                buffer: out_buffer(a[3], length)?,
                length,
                result_length: out_ptr(a[5], 4)?,
            })
        }
        Sysno::NtSetValueKey => {
            // (KeyHandle, ValueName, TitleIndex, Type, Data, DataSize)
            let size = a[5] as u32 as usize;
            if size > MAX_VALUE_DATA {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            if a[4] == 0 && size != 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            let data = if size == 0 { Vec::new() } else { mem.read_vec(a[4], size)? };
            k(KeyRequest::SetValue { key: Handle(a[0]), name: name(mem, a[1])?, ty: a[3] as u32, data })
        }
        Sysno::NtDeleteKey => k(KeyRequest::Delete { key: Handle(a[0]) }),
        Sysno::NtDeleteValueKey => k(KeyRequest::DeleteValue { key: Handle(a[0]), name: name(mem, a[1])? }),
        Sysno::NtFlushKey => k(KeyRequest::Flush { key: Handle(a[0]) }),
        Sysno::NtRenameKey => k(KeyRequest::Rename { key: Handle(a[0]), name: name(mem, a[1])? }),
        Sysno::NtSetInformationKey => {
            // (KeyHandle, Class, Information, Length)
            let length = a[3] as u32;
            let n = (length as usize).min(8);
            let data = if n == 0 { Vec::new() } else { mem.read_vec(a[2], n)? };
            k(KeyRequest::SetInformation { key: Handle(a[0]), class: a[1] as u32, length, data })
        }
        Sysno::NtQueryMultipleValueKey => {
            // (KeyHandle, ValueEntries, EntryCount, ValueBuffer, BufferLength,
            //  RequiredBufferLength)
            let count = a[2] as u32 as usize;
            if count > MAX_ENTRIES {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            if count != 0 && misaligned(a[1], 8) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let mut entries = Vec::with_capacity(count);
            for i in 0..count as u64 {
                let at = a[1].checked_add(i * KeyValueEntry::SIZE as u64).ok_or(NtStatus::ACCESS_VIOLATION)?;
                let value_name = mem.read_pod(field!(GuestPtr::<KeyValueEntry>::new(at), KeyValueEntry.value_name))?;
                entries.push((name(mem, value_name)?, at));
            }
            let length_ptr = out_ptr(a[4], 4)?;
            let mut l = [0u8; 4];
            mem.read(a[4], &mut l)?;
            let length = u32::from_le_bytes(l);
            k(KeyRequest::QueryMultipleValues {
                key: Handle(a[0]),
                entries,
                buffer: GuestPtr::new(a[3]),
                length_ptr,
                length,
                required: opt_out_ptr(a[5], 4)?,
            })
        }
        Sysno::NtNotifyChangeKey => {
            // (KeyHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
            //  CompletionFilter, WatchTree, Buffer, BufferSize, Asynchronous)
            k(KeyRequest::Notify {
                key: Handle(a[0]),
                notify: IoNotify { event: Handle(a[1]), apc_routine: a[2], apc_context: a[3] },
                io_status: io_status_ptr(a[4])?,
                filter: a[5] as u32,
                watch_tree: boolean(a[6]),
                asynchronous: boolean(a[9]),
                count: 0,
                subordinate: None,
            })
        }
        Sysno::NtNotifyChangeMultipleKeys => {
            // (MasterKeyHandle, Count, SubordinateObjects, Event, ApcRoutine,
            //  ApcContext, IoStatusBlock, CompletionFilter, WatchTree, Buffer,
            //  BufferSize, Asynchronous)
            let count = a[1] as u32;
            let subordinate = if count == 1 { Some(key_object(mem, a[2])?) } else { None };
            k(KeyRequest::Notify {
                key: Handle(a[0]),
                notify: IoNotify { event: Handle(a[3]), apc_routine: a[4], apc_context: a[5] },
                io_status: io_status_ptr(a[6])?,
                filter: a[7] as u32,
                watch_tree: boolean(a[8]),
                asynchronous: boolean(a[11]),
                count,
                subordinate,
            })
        }
        Sysno::NtLoadKey | Sysno::NtLoadKeyEx => {
            let ex = nr == Sysno::NtLoadKeyEx;
            k(KeyRequest::Load {
                target: key_object(mem, a[0])?,
                file: key_object(mem, a[1])?,
                flags: if ex { a[2] as u32 } else { 0 },
                trust_class: if ex { Handle(a[3]) } else { Handle::NULL },
                event: if ex { Handle(a[4]) } else { Handle::NULL },
                access: if ex { a[5] as u32 } else { 0 },
                root_out: if ex { opt_out_ptr(a[6], 8)? } else { None },
            })
        }
        Sysno::NtUnloadKey | Sysno::NtUnloadKeyEx => k(KeyRequest::Unload {
            target: key_object(mem, a[0])?,
            event: if nr == Sysno::NtUnloadKeyEx { Handle(a[1]) } else { Handle::NULL },
        }),
        Sysno::NtSaveKey | Sysno::NtSaveKeyEx => k(KeyRequest::Save {
            key: Handle(a[0]),
            file: Handle(a[1]),
            format: if nr == Sysno::NtSaveKeyEx { a[2] as u32 } else { 1 },
        }),
        Sysno::NtRestoreKey => k(KeyRequest::Restore { key: Handle(a[0]), file: Handle(a[1]), flags: a[2] as u32 }),
        Sysno::NtReplaceKey => k(KeyRequest::Replace {
            new_file: key_object(mem, a[0])?,
            key: Handle(a[1]),
            old_file: key_object(mem, a[2])?,
        }),
        Sysno::NtCompactKeys => {
            let count = a[0] as u32 as usize;
            if count > MAX_ENTRIES {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            let raw = if count == 0 { Vec::new() } else { mem.read_vec(a[1], count * 8)? };
            let keys = raw.as_chunks::<8>().0.iter().map(|&c| Handle(u64::from_le_bytes(c))).collect();
            k(KeyRequest::Compact { keys })
        }
        Sysno::NtCompressKey => k(KeyRequest::Compress { key: Handle(a[0]) }),
        Sysno::NtQueryOpenSubKeys => k(KeyRequest::QueryOpenSubKeys {
            target: key_object(mem, a[0])?,
            count_out: Some(out_ptr(a[1], 4)?),
            buffer: None,
            required: None,
        }),
        Sysno::NtQueryOpenSubKeysEx => {
            // (TargetKey, BufferLength, Buffer, RequiredSize)
            let length = a[1] as u32;
            k(KeyRequest::QueryOpenSubKeys {
                target: key_object(mem, a[0])?,
                count_out: None,
                buffer: Some((out_buffer(a[2], length)?, length)),
                required: Some(out_ptr(a[3], 4)?),
            })
        }
        Sysno::MinwineQueryKeySecurity | Sysno::NtQuerySecurityObject => {
            // (Handle, SecurityInformation, SecurityDescriptor, Length, LengthNeeded)
            k(KeyRequest::QuerySecurity {
                key: Handle(a[0]),
                info: a[1] as u32,
                buffer: GuestPtr::new(a[2]),
                length: a[3] as u32,
                needed: out_ptr(a[4], 4)?,
            })
        }
        Sysno::MinwineSetKeySecurity | Sysno::NtSetSecurityObject => k(KeyRequest::SetSecurity {
            key: Handle(a[0]),
            info: a[1] as u32,
            descriptor: read_security_descriptor(mem, a[2])?,
        }),
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}
