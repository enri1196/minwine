//! Boundary descriptors (M11, D1273): the process heap blocks a private
//! namespace is described by. The rules are `rtl::boundary`'s.

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;
use rtl::boundary;

use crate::copies::{self, built};
use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr};
use crate::secabi::{BoundaryHead, Sid};
use crate::secdesc::code;
use crate::sid::SidCopy;

/// NULL for a name or flags it does not take, or without memory.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateBoundaryDescriptor(
    name: GuestPtr<UnicodeString>,
    flags: u32,
) -> GuestPtr<BoundaryHead> {
    let create = || {
        if name.is_null() {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let name = name.read();
        if !name.length.is_multiple_of(2) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let name = copies::copied(ptr::GuestSlice::new(GuestPtr::<u16>::from(name.buffer).cast(), name.length.into()))?;
        let made = built(|put| boundary::create(&name, flags, put))?;
        HeapBlock::from_bytes(&made).ok_or(NtStatus::NO_MEMORY)
    };
    create().map_or(GuestPtr::null(), HeapBlock::into_ptr)
}

/// Add an entry: the descriptor at `*slot` moves to a new block. The program lets one
/// thread at a time change a descriptor.
fn add(slot: GuestPtr<GuestPtr<BoundaryHead>>, ty: u32, sid: GuestPtr<Sid>) -> NtStatus {
    code((|| {
        let old = if slot.is_null() { slot.cast() } else { slot.read() };
        if old.is_null() {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let sid = SidCopy::read(sid).ok_or(NtStatus::INVALID_PARAMETER)?;
        if old.read_once().total_size as usize > boundary::MAXIMUM {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let all = copies::whole(old)?;
        let new = built(|put| boundary::add(&all, ty, sid.bytes(), put))?;
        drop(all);
        copies::give(slot, new)?;
        drop(HeapBlock::from_ptr(old));
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddSIDToBoundaryDescriptor(
    slot: GuestPtr<GuestPtr<BoundaryHead>>,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    add(slot, boundary::SID, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddIntegrityLabelToBoundaryDescriptor(
    slot: GuestPtr<GuestPtr<BoundaryHead>>,
    sid: GuestPtr<Sid>,
) -> NtStatus {
    add(slot, boundary::INTEGRITY_LABEL, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteBoundaryDescriptor(p: GuestPtr<BoundaryHead>) {
    drop(HeapBlock::from_ptr(p));
}
