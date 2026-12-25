//! The object calls of D1300, decoded: object directories, symbolic links,
//! private namespaces, and whether two handles are one object's.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};

use nt_types::{Handle, NtStatus, Sysno};

use crate::{NtRequest, ObjectAttributes, misaligned, out_ptr, read_object_attributes, read_unicode_string};

/// The largest boundary descriptor read (`rtl::boundary`'s, inferred).
const MAX_BOUNDARY: u32 = 0x7FFF;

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
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    }))
}
