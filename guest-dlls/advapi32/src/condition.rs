//! Conditional access entries (M11, D1281), over `rtl::condition`; the access
//! check works a condition out (`rtl::access`, D1331).

use guest_common::ptr::{self, GuestPtr, write_ptr, write_u32};
use nt_types::{Ptr, wide};
use rtl::acl::{self, Ace};
use rtl::condition::{self, Scratch, WORDS};

use crate::aclentries::acl_at;
use crate::ansi::fail;
use crate::imports::{HeapBlock, LocalBlock};
use crate::security::read_sid;

const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const INVALID_SID: u32 = 1337;

/// `ACCESS_ALLOWED_CALLBACK_ACE_TYPE`, `ACCESS_DENIED_CALLBACK_ACE_TYPE`.
const ALLOWED_CALLBACK: u8 = 0x9;
const DENIED_CALLBACK: u8 = 0xA;

/// The entry's condition, on the heap.
fn condition(text: u64) -> Result<(HeapBlock, usize), u32> {
    let units = ptr::units(text, ptr::wcslen(text));
    let size = condition::parse(units, &mut |_, _| {}).map_err(rtl::sddl::Error::win32)?;
    let block = HeapBlock::new(size as u64).ok_or(NOT_ENOUGH_MEMORY)?;
    let put = &mut |at: usize, b: &[u8]| ptr::write_bytes(GuestPtr::new(block.addr() + at as u64), b);
    condition::parse(units, put).map_err(rtl::sddl::Error::win32)?;
    Ok((block, size))
}

/// The bytes of the ACL in use, or with `ERROR_INSUFFICIENT_BUFFER` the bytes
/// it would need, go to `length` when there is one; another failure stores 0.
/// A malformed condition is `ERROR_INVALID_ACL` (run 51923981536, D1331), a
/// SID in it that is none `ERROR_INVALID_SID` (inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn AddConditionalAce(
    acl: Ptr,
    revision: u32,
    flags: u32,
    ty: u8,
    mask: u32,
    sid: Ptr,
    text: Ptr,
    length: Ptr,
) -> u32 {
    let audit = if ty == acl::AUDIT_CALLBACK { acl::AUDIT_SUCCESS | acl::AUDIT_FAILURE } else { 0 };
    if acl == 0 || text == 0 || !(matches!(ty, ALLOWED_CALLBACK | DENIED_CALLBACK) || audit != 0) {
        return fail(INVALID_PARAMETER);
    }
    let done = (|| {
        let flags = acl::check_flags(flags, audit).map_err(acl::Error::win32)?;
        let sid = read_sid(wide(sid)).ok_or(INVALID_SID)?;
        let (tail, size) = condition(wide(text))?;
        let ace = Ace::plain(ty, flags, mask, &sid.0[..sid.1]).with_tail(ptr::bytes(tail.addr(), size));
        let there = acl_at(wide(acl))?;
        let used = acl::free_offset(there).ok_or(acl::Error::InvalidAcl.win32())?;
        if length != 0 && u16::try_from(ace.size()).is_ok() {
            write_u32(wide(length), (used + ace.size()) as u32);
        }
        let bytes = GuestPtr::<u8>::new(wide(acl));
        let put = &mut |at: usize, b: &[u8]| ptr::write_bytes(bytes.add(at), b);
        acl::add(&|at| bytes.add(at).read(), revision, &ace, put).map_err(|e| match e {
            acl::Error::AllottedSpaceExceeded => INSUFFICIENT_BUFFER,
            e => e.win32(),
        })
    })();
    done.map_or_else(
        |e| {
            if length != 0 && e != INSUFFICIENT_BUFFER {
                write_u32(wide(length), 0);
            }
            fail(e)
        },
        |()| 1,
    )
}

/// The numbers `rtl::condition` keeps while it writes a condition's text.
pub(crate) struct Words(HeapBlock);

impl Words {
    /// Enough for conditions of `size` bytes.
    pub(crate) fn new(size: usize) -> Option<Words> {
        HeapBlock::new(4 * (WORDS * size.max(1)) as u64).map(Words)
    }

    fn at(&self, i: usize) -> u64 {
        self.0.addr() + 4 * i as u64
    }
}

impl Scratch for Words {
    fn get(&self, i: usize) -> u32 {
        ptr::read_u32(self.at(i))
    }

    fn set(&mut self, i: usize, v: u32) -> Option<()> {
        write_u32(self.at(i), v);
        Some(())
    }
}

/// The text of the condition at `bytes` (its `artx` signature first) in a
/// `LocalAlloc` block. Learn has no page for this function: its errors, and
/// that `reserved` must be 0, are inferred. More bytes than an entry can
/// hold are no condition.
#[unsafe(no_mangle)]
pub extern "system" fn GetStringConditionFromBinary(bytes: Ptr, size: u32, reserved: u32, out: Ptr) -> u32 {
    if bytes == 0 || out == 0 || reserved != 0 || size > u16::MAX.into() {
        return fail(INVALID_PARAMETER);
    }
    let made = (|| {
        let bytes = ptr::bytes(wide(bytes), size as usize);
        let mut words = Words::new(size as usize).ok_or(NOT_ENOUGH_MEMORY)?;
        let mut units = 0u64;
        condition::format(bytes, &mut words, &mut |_| units += 1).map_err(rtl::sddl::Error::win32)?;
        let text = LocalBlock::new(2 * (units + 1)).ok_or(NOT_ENOUGH_MEMORY)?;
        let mut at = text.addr();
        let put = &mut |u| {
            ptr::write_u16(at, u);
            at += 2;
        };
        condition::format(bytes, &mut words, put).map_err(rtl::sddl::Error::win32)?;
        ptr::write_u16(at, 0);
        Ok(text)
    })();
    match made {
        Ok(text) => {
            write_ptr(wide(out), text.into_raw());
            1
        }
        Err(e) => fail(e),
    }
}
