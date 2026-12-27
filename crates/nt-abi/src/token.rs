//! The token calls of D1300, decoded: copying, changing and comparing
//! tokens, and the access checks by object type.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};

use nt_types::abi::{self, Acl, Plain, SidAndAttributes};
use nt_types::token::{MAX_GROUPS, MAX_OBJECT_TYPES, ObjectTypeList, class};
use nt_types::{Handle, NtStatus, Sysno};

use crate::{NtRequest, boolean, misaligned, opt_out_ptr, out_ptr, past};

/// A SID and its attributes, as a token holds a group.
pub type Group = (Vec<u8>, u32);

/// What `NtSetInformationToken` was given.
#[derive(Debug, PartialEq, Eq)]
pub enum TokenValue {
    /// `TokenOwner`, `TokenPrimaryGroup`.
    Sid(Vec<u8>),
    /// `TokenDefaultDacl`; none for a NULL pointer.
    Dacl(Option<Vec<u8>>),
    /// `TokenIntegrityLevel`.
    Label(Group),
    /// A `ULONG`.
    Number(u32),
    /// A class that is not set, or not known; its data is not read.
    Other,
}

/// `NtAccessCheckByType(ResultList)`'s arguments: `list` for the form that
/// answers for each node of `types`, (level, GUID), in order.
#[derive(Debug, PartialEq, Eq)]
pub struct CheckByType {
    pub list: bool,
    pub sd: Vec<u8>,
    pub principal: Option<Vec<u8>>,
    pub token: Handle,
    pub desired: u32,
    pub types: Vec<(u16, [u8; 16])>,
    pub mapping: [u32; 4],
    pub privileges: u64,
    pub privileges_length: GuestPtr<u32>,
    pub given_length: u32,
    pub granted: GuestPtr<u32>,
    pub status: GuestPtr<u32>,
}

/// A token call, decoded.
#[derive(Debug, PartialEq, Eq)]
pub enum TokenRequest {
    /// `level` is the quality of service's, when there is one.
    Duplicate {
        token: Handle,
        access: u32,
        attributes: u32,
        level: Option<u32>,
        effective_only: bool,
        token_type: u32,
        handle_out: GuestPtr<Handle>,
    },
    Set {
        token: Handle,
        class: u32,
        value: TokenValue,
    },
    Filter {
        token: Handle,
        flags: u32,
        disable: Vec<Group>,
        delete: Vec<(u64, u32)>,
        restrict: Vec<Group>,
        handle_out: GuestPtr<Handle>,
    },
    AdjustGroups {
        token: Handle,
        reset: bool,
        groups: Vec<Group>,
        length: u32,
        previous: u64,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `set` is the guest's `PRIVILEGE_SET`, `control` and `privileges` its
    /// contents.
    PrivilegeCheck {
        token: Handle,
        set: u64,
        control: u32,
        privileges: Vec<(u64, u32)>,
        result: GuestPtr<u8>,
    },
    CheckByType(Box<CheckByType>),
    Compare {
        first: Handle,
        second: Handle,
        equal: GuestPtr<u8>,
    },
    ImpersonateAnonymous {
        thread: Handle,
    },
}

/// The SID at `addr`, whole. NULL is an access violation.
pub fn read_sid(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u8>, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let mut head = [0u8; 2];
    mem.read(addr, &mut head)?;
    if head[0] != 1 || head[1] > 15 {
        return Err(NtStatus::INVALID_SID);
    }
    Ok(mem.read_vec(addr, 8 + 4 * usize::from(head[1]))?)
}

/// The descriptor of an access check: NULL is none that is valid (run
/// 51923981536 for `NtAccessCheck`, D1331).
pub(crate) fn checked_descriptor(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u8>, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::INVALID_SECURITY_DESCR);
    }
    crate::registry::read_security_descriptor(mem, addr)
}

/// The ACL at `addr`, whole.
fn read_acl(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u8>, NtStatus> {
    let head = mem.read_pod(GuestPtr::<Acl>::new(addr))?;
    if usize::from(head.acl_size) < Acl::SIZE {
        return Err(NtStatus::INVALID_ACL);
    }
    Ok(mem.read_vec(addr, usize::from(head.acl_size))?)
}

/// The structure at `addr`, which Windows probes at the alignment of a
/// `ULONG`.
fn read<P: Plain>(mem: &dyn GuestMemory, addr: u64) -> Result<P, NtStatus> {
    if misaligned(addr, 4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    Ok(mem.read_pod(GuestPtr::new(addr))?)
}

/// The `TOKEN_GROUPS` at `addr`: none for NULL.
fn read_groups(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<Group>, NtStatus> {
    if addr == 0 {
        return Ok(Vec::new());
    }
    let n = read::<u32>(mem, addr)?;
    if n > MAX_GROUPS {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let list = GuestPtr::<SidAndAttributes>::new(past(addr, 8)?);
    (0..n as usize)
        .map(|i| {
            let g = mem.read_pod(list.add(i))?;
            Ok((read_sid(mem, g.sid)?, g.attributes))
        })
        .collect()
}

/// The `n` `LUID_AND_ATTRIBUTES` at `addr`.
fn read_privileges(mem: &dyn GuestMemory, addr: u64, n: u32) -> Result<Vec<(u64, u32)>, NtStatus> {
    if n > MAX_GROUPS {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let b = mem.read_vec(addr, 12 * n as usize)?;
    Ok(b.as_chunks::<12>()
        .0
        .iter()
        .map(|p| {
            let [low, high, attributes] = <[u32; 3]>::read_from(p).expect("12 bytes");
            (u64::from(low) | u64::from(high) << 32, attributes)
        })
        .collect())
}

/// The value of a class's `length` bytes at `addr`; short ones are
/// `STATUS_INFO_LENGTH_MISMATCH` (inferred).
fn value(mem: &dyn GuestMemory, class: u32, addr: u64, length: u32) -> Result<TokenValue, NtStatus> {
    let size = match class {
        class::OWNER | class::PRIMARY_GROUP | class::DEFAULT_DACL => 8,
        class::INTEGRITY_LEVEL => SidAndAttributes::SIZE,
        class::SESSION_ID
        | class::ORIGIN
        | class::VIRTUALIZATION_ALLOWED
        | class::VIRTUALIZATION_ENABLED
        | class::UI_ACCESS
        | class::MANDATORY_POLICY
        | class::SANDBOX_INERT => 4,
        _ => return Ok(TokenValue::Other),
    };
    if (length as usize) < size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    Ok(match class {
        class::DEFAULT_DACL => match mem.read_u64(addr)? {
            0 => TokenValue::Dacl(None),
            acl => TokenValue::Dacl(Some(read_acl(mem, acl)?)),
        },
        class::OWNER | class::PRIMARY_GROUP => TokenValue::Sid(read_sid(mem, mem.read_u64(addr)?)?),
        class::INTEGRITY_LEVEL => {
            let g = mem.read_pod(GuestPtr::<SidAndAttributes>::new(addr))?;
            TokenValue::Label((read_sid(mem, g.sid)?, g.attributes))
        }
        _ => TokenValue::Number(mem.read_pod(GuestPtr::<u32>::new(addr))?),
    })
}

/// `NtDuplicateToken`'s `OBJECT_ATTRIBUTES`, which may be NULL: the handle's
/// attributes and the quality of service's level.
fn duplicate_attributes(mem: &dyn GuestMemory, addr: u64) -> Result<(u32, Option<u32>), NtStatus> {
    if addr == 0 {
        return Ok((0, None));
    }
    let oa: abi::ObjectAttributes = read(mem, addr)?;
    if oa.length as usize != abi::ObjectAttributes::SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let level = match oa.security_quality_of_service {
        0 => None,
        // SECURITY_QUALITY_OF_SERVICE: Length, ImpersonationLevel.
        qos => Some(read::<[u32; 2]>(mem, qos)?[1]),
    };
    Ok((oa.attributes, level))
}

/// `NtAccessCheckByType(ResultList)(SecurityDescriptor, PrincipalSelfSid,
/// ClientToken, DesiredAccess, ObjectTypeList, ObjectTypeListLength,
/// GenericMapping, PrivilegeSet, PrivilegeSetLength, GrantedAccess,
/// AccessStatus)`.
fn check_by_type(list: bool, a: &[u64], mem: &dyn GuestMemory) -> Result<TokenRequest, NtStatus> {
    let n = a[5] as u32;
    if n > MAX_OBJECT_TYPES {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let nodes = GuestPtr::<ObjectTypeList>::new(a[4]);
    let types = (0..n as usize)
        .map(|i| {
            let node = mem.read_pod(nodes.add(i))?;
            let mut guid = [0u8; 16];
            mem.read(node.object_type, &mut guid)?;
            Ok((node.level, guid))
        })
        .collect::<Result<_, NtStatus>>()?;
    let privileges_length = out_ptr(a[8], 4)?;
    Ok(TokenRequest::CheckByType(Box::new(CheckByType {
        list,
        sd: checked_descriptor(mem, a[0])?,
        principal: if a[1] == 0 { None } else { Some(read_sid(mem, a[1])?) },
        token: Handle(a[2]),
        desired: a[3] as u32,
        types,
        mapping: read(mem, a[6])?,
        privileges: a[7],
        privileges_length,
        given_length: mem.read_pod(privileges_length)?,
        granted: out_ptr(a[9], 4)?,
        status: out_ptr(a[10], 4)?,
    })))
}

/// Decode the token call `nr`.
pub(crate) fn decode(nr: Sysno, a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    Ok(NtRequest::Token(match nr {
        Sysno::NtDuplicateToken => {
            let handle_out = out_ptr(a[5], 8)?;
            let (attributes, level) = duplicate_attributes(mem, a[2])?;
            TokenRequest::Duplicate {
                token: Handle(a[0]),
                access: a[1] as u32,
                attributes,
                level,
                effective_only: boolean(a[3]),
                token_type: a[4] as u32,
                handle_out,
            }
        }
        Sysno::NtSetInformationToken => TokenRequest::Set {
            token: Handle(a[0]),
            class: a[1] as u32,
            value: value(mem, a[1] as u32, a[2], a[3] as u32)?,
        },
        Sysno::NtFilterToken => {
            let handle_out = out_ptr(a[5], 8)?;
            TokenRequest::Filter {
                token: Handle(a[0]),
                flags: a[1] as u32,
                disable: read_groups(mem, a[2])?,
                delete: match a[3] {
                    0 => Vec::new(),
                    p => read_privileges(mem, past(p, 4)?, read(mem, p)?)?,
                },
                restrict: read_groups(mem, a[4])?,
                handle_out,
            }
        }
        Sysno::NtAdjustGroupsToken => {
            let reset = boolean(a[1]);
            // Without a new state there is nothing to do (inferred).
            if !reset && a[2] == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if a[4] != 0 && misaligned(a[4], 8) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            TokenRequest::AdjustGroups {
                token: Handle(a[0]),
                reset,
                groups: if reset { Vec::new() } else { read_groups(mem, a[2])? },
                length: a[3] as u32,
                previous: a[4],
                return_length: opt_out_ptr(a[5], 4)?,
            }
        }
        Sysno::NtPrivilegeCheck => {
            // PRIVILEGE_SET: PrivilegeCount, Control, Privilege[].
            let [count, control] = read(mem, a[1])?;
            TokenRequest::PrivilegeCheck {
                token: Handle(a[0]),
                set: a[1],
                control,
                privileges: read_privileges(mem, past(a[1], 8)?, count)?,
                result: out_ptr(a[2], 1)?,
            }
        }
        Sysno::NtAccessCheckByType => check_by_type(false, a, mem)?,
        Sysno::NtAccessCheckByTypeResultList => check_by_type(true, a, mem)?,
        Sysno::NtCompareTokens => {
            TokenRequest::Compare { first: Handle(a[0]), second: Handle(a[1]), equal: out_ptr(a[2], 1)? }
        }
        Sysno::NtImpersonateAnonymousToken => TokenRequest::ImpersonateAnonymous { thread: Handle(a[0]) },
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    }))
}
