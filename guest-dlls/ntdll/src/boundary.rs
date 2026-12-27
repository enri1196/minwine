//! Boundary descriptors (M11, D1273): the process heap blocks a private
//! namespace is described by. The rules are `rtl::boundary`'s.

use nt_types::abi::UnicodeString;
use nt_types::{NtStatus, Ptr, wide};
use rtl::boundary;

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr};
use crate::secabi::BoundaryHead;
use crate::secdesc::{block, code};

/// NULL for a name or flags it does not take, or without memory.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateBoundaryDescriptor(name: Ptr, flags: u32) -> u64 {
    if name == 0 {
        return 0;
    }
    let name = GuestPtr::<UnicodeString>::new(wide(name)).read();
    let name = ptr::bytes(name.buffer.addr(), name.length.into());
    block(&|put| boundary::create(name, flags, put)).map_or(0, |(b, _)| b.into_raw())
}

/// Add an entry: the descriptor at `*slot` moves to a new block.
fn add(slot: Ptr, ty: u32, sid: Ptr) -> u32 {
    code((|| {
        let old = if slot == 0 { 0 } else { ptr::read_ptr(wide(slot)) };
        if old == 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let sid = crate::sid::at(wide(sid)).ok_or(NtStatus::INVALID_PARAMETER)?;
        let size = GuestPtr::<BoundaryHead>::new(old).read().total_size as usize;
        let bytes = ptr::bytes(old, size.max(boundary::HEADER));
        let (new, _) = block(&|put| boundary::add(bytes, ty, sid, put))?;
        ptr::write_ptr(wide(slot), new.into_raw());
        drop(HeapBlock::from_raw(old));
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddSIDToBoundaryDescriptor(slot: Ptr, sid: Ptr) -> u32 {
    add(slot, boundary::SID, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddIntegrityLabelToBoundaryDescriptor(slot: Ptr, sid: Ptr) -> u32 {
    add(slot, boundary::INTEGRITY_LABEL, sid)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteBoundaryDescriptor(p: Ptr) {
    drop(HeapBlock::from_raw(wide(p)));
}
