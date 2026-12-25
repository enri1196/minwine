//! The token calls of D1300 from 32-bit code: the group lists, the object
//! type list and the values set hold pointers. The SIDs, ACLs and GUIDs they
//! point to are the same in both widths and stay where they are.

use nt_types::NtStatus;
use nt_types::abi::{Plain, SidAndAttributes, SidAndAttributes32, Wow64Struct};
use nt_types::token::{MAX_GROUPS, MAX_OBJECT_TYPES, ObjectTypeList, class as tc};

use super::info::{Fix, Shape, TokenHead, out};
use super::{A, Thunk};

/// `SID_AND_ATTRIBUTES` widened.
fn wide(g: SidAndAttributes32) -> Vec<u8> {
    let g = SidAndAttributes { sid: u64::from(g.sid), attributes: g.attributes, ..Default::default() };
    guest_mem::to_bytes(&g)
}

/// The `TOKEN_GROUPS` at argument `i`, widened. A list the thunk cannot read
/// passes on as it is, for the decoder to refuse.
fn groups(t: &mut Thunk<'_>, i: usize) -> Result<(), NtStatus> {
    let p = t.call.args[i];
    let Some(n) = t.read::<u32>(p) else { return Ok(()) };
    if n > MAX_GROUPS {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut list = u64::from(n).to_le_bytes().to_vec();
    for i in 0..u64::from(n) {
        let g = t.read(p + 4 + i * SidAndAttributes32::SIZE as u64).ok_or(NtStatus::ACCESS_VIOLATION)?;
        list.extend(wide(g));
    }
    t.call.args[i] = t.put(&list)?;
    Ok(())
}

/// `NtFilterToken` (`ExistingTokenHandle, Flags, SidsToDisable,
/// PrivilegesToDelete, RestrictedSids, NewTokenHandle`).
pub(super) fn filter(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    groups(t, 2)?;
    groups(t, 4)?;
    t.arg(5, A::H)
}

/// `NtAdjustGroupsToken` (`TokenHandle, ResetToDefault, NewState,
/// BufferLength, PreviousState, ReturnLength`).
pub(super) fn adjust_groups(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    if t.call.args[1] as u8 == 0 {
        groups(t, 2)?;
    }
    if t.call.args[4] == 0 {
        return Ok(());
    }
    out(t, Shape::Token(TokenHead::Groups), Fix::None, [4, 3, 5], false)
}

/// `NtSetInformationToken` (`TokenHandle, Class, Buffer, Length`).
pub(super) fn set(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    let (p, length) = (t.call.args[2], t.call.args[3] as u32 as usize);
    let x64 = match t.call.args[1] as u32 {
        tc::OWNER | tc::PRIMARY_GROUP | tc::DEFAULT_DACL if length >= u32::SIZE => {
            let Some(v) = t.read::<u32>(p) else { return Ok(()) };
            u64::from(v).to_le_bytes().to_vec()
        }
        tc::INTEGRITY_LEVEL if length >= SidAndAttributes32::SIZE => {
            let Some(g) = t.read(p) else { return Ok(()) };
            wide(g)
        }
        // Too short for the class: the decoder must not take it for the x64
        // form.
        tc::OWNER | tc::PRIMARY_GROUP | tc::DEFAULT_DACL | tc::INTEGRITY_LEVEL => {
            t.call.args[3] = 0;
            return Ok(());
        }
        _ => return Ok(()),
    };
    t.call.args[3] = x64.len() as u64;
    t.call.args[2] = t.put(&x64)?;
    Ok(())
}

/// `NtAccessCheckByType(ResultList)` (`SecurityDescriptor, PrincipalSelfSid,
/// ClientToken, DesiredAccess, ObjectTypeList, ObjectTypeListLength, ...`).
pub(super) fn check_by_type(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    t.arg(0, A::Sd)?;
    let (p, n) = (t.call.args[4], t.call.args[5] as u32);
    if n > MAX_OBJECT_TYPES {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut list = Vec::with_capacity(n as usize * ObjectTypeList::SIZE);
    for i in 0..u64::from(n) {
        let x86 = t
            .read::<[u8; ObjectTypeList::X86_SIZE]>(p + i * ObjectTypeList::X86_SIZE as u64)
            .ok_or(NtStatus::ACCESS_VIOLATION)?;
        let mut x64 = [0u8; ObjectTypeList::SIZE];
        ObjectTypeList::convert(true, &x86, &mut x64, &mut |v| v);
        list.extend(x64);
    }
    if n != 0 {
        t.call.args[4] = t.put(&list)?;
    }
    Ok(())
}
