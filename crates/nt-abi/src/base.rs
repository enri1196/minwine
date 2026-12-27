//! The object calls of D1300, decoded: object directories, symbolic links,
//! private namespaces, and whether two handles are one object's.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};

use nt_types::{Handle, NtStatus, Sysno};

use crate::{
    IoStatusBlock, NtRequest, ObjectAttributes, io_status_ptr, misaligned, opt_out_ptr, out_ptr,
    read_object_attributes, read_unicode_string,
};

/// The largest boundary descriptor read (`rtl::boundary`'s, inferred).
const MAX_BOUNDARY: u32 = 0x7FFF;

/// The longest list of extended attributes read: twice what a file can have,
/// so one too long for a file is refused by its own count.
const MAX_EA_LIST: u32 = 0x2_0000;

/// More than any class of `NtSetVolumeInformationFile` has.
const MAX_VOLUME_DATA: u32 = 0x1_0000;

/// An object call, decoded.
#[derive(Debug, PartialEq, Eq)]
pub enum BaseRequest {
    /// `NtCreateDirectoryObjectEx`.
    CreateDirectory {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
        shadow: Handle,
        flags: u32,
    },
    CreateLink {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
        target: Vec<u16>,
    },
    /// `NtSetInformationSymbolicLink`; what it would set is not read.
    SetLink {
        link: Handle,
        class: u32,
        length: u32,
    },
    MakeTemporary {
        object: Handle,
    },
    MakePermanent {
        object: Handle,
    },
    /// `NtCreatePrivateNamespace` and, with `create` false,
    /// `NtOpenPrivateNamespace`.
    PrivateNamespace {
        create: bool,
        handle_out: GuestPtr<Handle>,
        access: u32,
        attributes: u32,
        boundary: Vec<u8>,
    },
    DeletePrivateNamespace {
        namespace: Handle,
    },
    Compare {
        first: Handle,
        second: Handle,
    },
    /// `NtSuspendProcess` and, with `resume`, `NtResumeProcess`.
    SuspendProcess {
        process: Handle,
        resume: bool,
    },
    /// `NtCreateProcessStateChange` or `NtCreateThreadStateChange`.
    CreateStateChange {
        process: bool,
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
        target: Handle,
    },
    /// `NtChangeProcessState` or `NtChangeThreadState`.
    ChangeState {
        process: bool,
        state_change: Handle,
        target: Handle,
        action: u32,
    },
    QueryEa(QueryEa),
    /// `NtSetEaFile`: the `FILE_FULL_EA_INFORMATION` list, not checked yet.
    SetEa {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        list: Vec<u8>,
    },
    CreateMailslot(CreateMailslot),
    /// `NtAllocateReserveObject`.
    CreateReserve {
        handle_out: GuestPtr<Handle>,
        object: Option<ObjectAttributes>,
        kind: u32,
    },
    ExtendSection {
        section: Handle,
        /// Where the size came from, and the new one goes.
        size_out: GuestPtr<i64>,
        size: i64,
    },
    OpenSession {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
    },
    /// `NtNotifyChangeSession`; what it would tell is not read.
    NotifySession {
        session: Handle,
        payload: u32,
    },
    /// `NtAcquireProcessActivityReference`.
    AcquireActivity {
        handle_out: GuestPtr<Handle>,
        process: Handle,
        kind: u32,
    },
    /// `NtSetVolumeInformationFile`: the class's bytes.
    SetVolume {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        class: u32,
        data: Vec<u8>,
    },
    DosDevices(DosDevices),
}

/// `MinwineDosDevices` (`nt_types::volume`), decoded.
#[derive(Debug, PartialEq, Eq)]
pub struct DosDevices {
    pub op: u32,
    pub name: Vec<u16>,
    pub target: Vec<u16>,
    pub buffer: GuestPtr<u8>,
    pub length: u32,
    pub return_length: Option<GuestPtr<u32>>,
}

/// `NtCreateMailslotFile`, decoded.
#[derive(Debug, PartialEq, Eq)]
pub struct CreateMailslot {
    pub handle_out: GuestPtr<Handle>,
    pub access: u32,
    pub object: ObjectAttributes,
    pub io_status: GuestPtr<IoStatusBlock>,
    pub options: u32,
    pub quota: u32,
    pub max_message: u32,
    /// `None` when the pointer is NULL.
    pub read_timeout: Option<i64>,
}

/// `NtQueryEaFile`, decoded.
#[derive(Debug, PartialEq, Eq)]
pub struct QueryEa {
    pub file: Handle,
    pub io_status: GuestPtr<IoStatusBlock>,
    pub buffer: GuestPtr<u8>,
    pub length: u32,
    pub single: bool,
    /// The `FILE_GET_EA_INFORMATION` list of the names asked for, not checked
    /// yet; empty for all.
    pub names: Vec<u8>,
    /// The entry to begin at, from 1.
    pub index: Option<u32>,
    pub restart: bool,
}

/// Optional `OBJECT_ATTRIBUTES`.
fn opt_attributes(mem: &dyn GuestMemory, addr: u64) -> Result<Option<ObjectAttributes>, NtStatus> {
    if addr == 0 { Ok(None) } else { read_object_attributes(mem, addr).map(Some) }
}

/// The boundary descriptor at `addr`: as many bytes as its `TotalSize` says.
fn boundary(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u8>, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if misaligned(addr, 4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    // Version, Items, TotalSize, Flags.
    let [_, _, total, _] = mem.read_pod(GuestPtr::<[u32; 4]>::new(addr))?;
    if !(16..=MAX_BOUNDARY).contains(&total) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(mem.read_vec(addr, total as usize)?)
}

/// The bytes of a list of extended attributes, or of their names.
pub(crate) fn ea_list(mem: &dyn GuestMemory, addr: u64, length: u32) -> Result<Vec<u8>, NtStatus> {
    if misaligned(addr, 4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    if length > MAX_EA_LIST {
        return Err(NtStatus::EA_TOO_LARGE);
    }
    Ok(mem.read_vec(addr, length as usize)?)
}

/// The string at `addr`, or none.
fn opt_string(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u16>, NtStatus> {
    if addr == 0 { Ok(Vec::new()) } else { read_unicode_string(mem, addr) }
}

/// Decode the object call `nr`.
pub(crate) fn decode(nr: Sysno, a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    Ok(NtRequest::Base(match nr {
        Sysno::NtCreateDirectoryObjectEx => BaseRequest::CreateDirectory {
            handle_out: out_ptr(a[0], 8)?,
            access: a[1] as u32,
            object: opt_attributes(mem, a[2])?,
            shadow: Handle(a[3]),
            flags: a[4] as u32,
        },
        Sysno::NtCreateSymbolicLinkObject => BaseRequest::CreateLink {
            handle_out: out_ptr(a[0], 8)?,
            access: a[1] as u32,
            object: opt_attributes(mem, a[2])?,
            target: match a[3] {
                0 => return Err(NtStatus::ACCESS_VIOLATION),
                p => read_unicode_string(mem, p)?,
            },
        },
        Sysno::NtSetInformationSymbolicLink => {
            BaseRequest::SetLink { link: Handle(a[0]), class: a[1] as u32, length: a[3] as u32 }
        }
        Sysno::NtMakeTemporaryObject => BaseRequest::MakeTemporary { object: Handle(a[0]) },
        Sysno::NtMakePermanentObject => BaseRequest::MakePermanent { object: Handle(a[0]) },
        Sysno::NtCreatePrivateNamespace | Sysno::NtOpenPrivateNamespace => BaseRequest::PrivateNamespace {
            create: nr == Sysno::NtCreatePrivateNamespace,
            handle_out: out_ptr(a[0], 8)?,
            access: a[1] as u32,
            // The namespace has no name but its boundary (inferred: one given
            // is not looked at).
            attributes: opt_attributes(mem, a[2])?.map_or(0, |o| o.attributes),
            boundary: boundary(mem, a[3])?,
        },
        Sysno::NtDeletePrivateNamespace => BaseRequest::DeletePrivateNamespace { namespace: Handle(a[0]) },
        Sysno::NtCompareObjects => BaseRequest::Compare { first: Handle(a[0]), second: Handle(a[1]) },
        Sysno::NtSuspendProcess | Sysno::NtResumeProcess => {
            BaseRequest::SuspendProcess { process: Handle(a[0]), resume: nr == Sysno::NtResumeProcess }
        }
        Sysno::NtCreateProcessStateChange | Sysno::NtCreateThreadStateChange => {
            // Reserved.
            if a[4] as u32 != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            BaseRequest::CreateStateChange {
                process: nr == Sysno::NtCreateProcessStateChange,
                handle_out: out_ptr(a[0], 8)?,
                access: a[1] as u32,
                object: opt_attributes(mem, a[2])?,
                target: Handle(a[3]),
            }
        }
        Sysno::NtChangeProcessState | Sysno::NtChangeThreadState => {
            // No action has extended information; Reserved.
            if a[3] != 0 || a[4] != 0 || a[5] as u32 != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            BaseRequest::ChangeState {
                process: nr == Sysno::NtChangeProcessState,
                state_change: Handle(a[0]),
                target: Handle(a[1]),
                action: a[2] as u32,
            }
        }
        Sysno::NtQueryEaFile => BaseRequest::QueryEa(QueryEa {
            file: Handle(a[0]),
            io_status: io_status_ptr(a[1])?,
            buffer: out_ptr(a[2], 4)?,
            length: a[3] as u32,
            single: a[4] as u8 != 0,
            names: if a[5] == 0 { Vec::new() } else { ea_list(mem, a[5], a[6] as u32)? },
            index: if a[7] == 0 { None } else { Some(mem.read_u32(a[7])?) },
            restart: a[8] as u8 != 0,
        }),
        Sysno::NtSetEaFile => BaseRequest::SetEa {
            file: Handle(a[0]),
            io_status: io_status_ptr(a[1])?,
            list: match a[2] {
                // Not a fault (run 51923981536, D1401).
                0 => return Err(NtStatus::INVALID_USER_BUFFER),
                list => ea_list(mem, list, a[3] as u32)?,
            },
        },
        Sysno::NtCreateMailslotFile => BaseRequest::CreateMailslot(CreateMailslot {
            handle_out: out_ptr(a[0], 8)?,
            access: a[1] as u32,
            object: read_object_attributes(mem, a[2])?,
            io_status: io_status_ptr(a[3])?,
            options: a[4] as u32,
            quota: a[5] as u32,
            max_message: a[6] as u32,
            read_timeout: match a[7] {
                0 => None,
                p => Some(mem.read_u64(p)? as i64),
            },
        }),
        Sysno::NtAllocateReserveObject => BaseRequest::CreateReserve {
            handle_out: out_ptr(a[0], 8)?,
            object: opt_attributes(mem, a[1])?,
            kind: a[2] as u32,
        },
        Sysno::NtExtendSection => {
            // Probed at 4 bytes, as phnt has it.
            let size_out = out_ptr(a[1], 4)?;
            BaseRequest::ExtendSection { section: Handle(a[0]), size_out, size: mem.read_u64(a[1])? as i64 }
        }
        Sysno::NtOpenSession => BaseRequest::OpenSession {
            handle_out: out_ptr(a[0], 8)?,
            access: a[1] as u32,
            object: read_object_attributes(mem, a[2])?,
        },
        Sysno::NtNotifyChangeSession => BaseRequest::NotifySession { session: Handle(a[0]), payload: a[7] as u32 },
        Sysno::NtAcquireProcessActivityReference => {
            BaseRequest::AcquireActivity { handle_out: out_ptr(a[0], 8)?, process: Handle(a[1]), kind: a[2] as u32 }
        }
        Sysno::NtSetVolumeInformationFile => {
            // (FileHandle, IoStatusBlock, FsInformation, Length,
            // FsInformationClass)
            if a[3] as u32 > MAX_VOLUME_DATA {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if misaligned(a[2], 4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            BaseRequest::SetVolume {
                file: Handle(a[0]),
                io_status: io_status_ptr(a[1])?,
                class: a[4] as u32,
                data: mem.read_vec(a[2], a[3] as u32 as usize)?,
            }
        }
        Sysno::MinwineDosDevices => BaseRequest::DosDevices(DosDevices {
            op: a[0] as u32,
            name: opt_string(mem, a[1])?,
            target: opt_string(mem, a[2])?,
            buffer: GuestPtr::new(a[3]),
            length: a[4] as u32,
            return_length: opt_out_ptr(a[5], 4)?,
        }),
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    }))
}
