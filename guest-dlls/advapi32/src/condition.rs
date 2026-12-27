//! Conditional access entries (M11, D1281), over `rtl::condition`; the access
//! check works a condition out (`rtl::access`, D1401). The text, the binary
//! form and the ACL are each copied once (D1421).

use alloc::vec::Vec;

use rtl::acl::{self, Ace};
use rtl::condition::{self, Scratch, WORDS};

use crate::descriptor::{AclCopy, sid_bytes, valid_sid};
use crate::error::{Win32, done, fail};
use crate::imports::ProcessHeap;
use crate::ptr::{self, Acl, GuestPtr, GuestSlice, Sid};
use crate::store::{self, Bytes, Text};

/// `ACCESS_ALLOWED_CALLBACK_ACE_TYPE`, `ACCESS_DENIED_CALLBACK_ACE_TYPE`.
const ALLOWED_CALLBACK: u8 = 0x9;
const DENIED_CALLBACK: u8 = 0xA;

/// The binary form of the condition `text`.
fn condition(text: GuestPtr<u16>) -> Result<Bytes, Win32> {
    let units = Text::from(text).copy(usize::MAX, Win32::INVALID_PARAMETER)?.ok_or(Win32::INVALID_PARAMETER)?;
    store::collect(|put| condition::parse(&units, put).map_err(|e| Win32(e.win32())))
}

/// The bytes of the ACL in use, or with `ERROR_INSUFFICIENT_BUFFER` the bytes
/// it would need, go to `length` when there is one; another failure stores 0.
/// A malformed condition is `ERROR_INVALID_ACL` (run 51923981536, D1401), a
/// SID in it that is none `ERROR_INVALID_SID` (native run 52146788941, D1421).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn AddConditionalAce(
    acl: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    ty: u8,
    mask: u32,
    sid: GuestPtr<Sid>,
    text: GuestPtr<u16>,
    length: GuestPtr<u32>,
) -> u32 {
    let audit = if ty == acl::AUDIT_CALLBACK { acl::AUDIT_SUCCESS | acl::AUDIT_FAILURE } else { 0 };
    if acl.is_null() || text.is_null() || !(matches!(ty, ALLOWED_CALLBACK | DENIED_CALLBACK) || audit != 0) {
        return fail(Win32::INVALID_PARAMETER);
    }
    let win32 = |e: acl::Error| Win32(e.win32());
    let added = (|| {
        let flags = acl::check_flags(flags, audit).map_err(win32)?;
        let sid = valid_sid(sid)?;
        let tail = condition(text)?;
        let ace = Ace::plain(ty, flags, mask, sid_bytes(&sid)).with_tail(&tail);
        let there = AclCopy::sized(acl)?;
        let used = acl::free_offset(there.bytes()).ok_or(win32(acl::Error::InvalidAcl))?;
        if !length.is_null() && u16::try_from(ace.size()).is_ok() {
            length.write((used + ace.size()) as u32);
        }
        let put = &mut |at: usize, b: &[u8]| ptr::write_bytes(acl.cast::<u8>().add(at), b);
        acl::add(&there.at(), revision, &ace, put).map_err(|e| match e {
            acl::Error::AllottedSpaceExceeded => Win32::INSUFFICIENT_BUFFER,
            e => win32(e),
        })
    })();
    if !length.is_null() && !matches!(added, Ok(()) | Err(Win32::INSUFFICIENT_BUFFER)) {
        length.write(0);
    }
    done(added)
}

/// The numbers `rtl::condition` keeps while it writes a condition's text.
pub struct Words(Vec<u32, ProcessHeap>);

impl Words {
    /// Enough for conditions of `size` bytes.
    pub fn new(size: usize) -> Result<Words, Win32> {
        let (mut v, n) = (Vec::new_in(ProcessHeap::new()), WORDS * size.max(1));
        v.try_reserve_exact(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.resize(n, 0);
        Ok(Words(v))
    }
}

impl Scratch for Words {
    fn get(&self, i: usize) -> u32 {
        self.0[i]
    }

    fn set(&mut self, i: usize, v: u32) -> Option<()> {
        self.0.get_mut(i).map(|w| *w = v)
    }
}

/// The text of the condition at `bytes` (its `artx` signature first) in a
/// `LocalAlloc` block. Learn has no page for this function. The reserved
/// argument is not looked at (native run 52152108655, D1421); the errors are
/// inferred. More bytes than an entry can hold are no condition.
#[unsafe(no_mangle)]
pub extern "system" fn GetStringConditionFromBinary(
    bytes: GuestPtr<u8>,
    size: u32,
    _reserved: u32,
    out: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    if bytes.is_null() || out.is_null() || size > u16::MAX.into() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let text = (|| {
        let bytes = store::bytes(GuestSlice::new(bytes, size as usize))?;
        let mut words = Words::new(bytes.len())?;
        store::collect_text(|put| condition::format(&bytes, &mut words, put).map_err(|e| Win32(e.win32())))
    })();
    done(text.and_then(|(text, ())| store::local(&text)).map(|b| store::hand(out, b)))
}
