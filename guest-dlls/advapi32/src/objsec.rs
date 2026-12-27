//! The security descriptors of the service control manager's and the LSA's
//! objects (M11, D1308): kept in the registry value `Security` once they are
//! set, a default until then. Nothing is checked against them: every program
//! is the prefix's administrator (D89).

use rtl::descriptor::{self, Parts};
use rtl::secdesc::Mapping;

use crate::descriptor::SdCopy;
use crate::error::Win32;
use crate::handle::HKey;
use crate::store::{self, Bytes, Key, Part};

/// The parts a caller may name.
pub const PARTS: u32 = descriptor::OWNER | descriptor::GROUP | descriptor::DACL | descriptor::SACL;

/// An object with a descriptor.
pub struct Secured<'a> {
    /// The key below `HKLM` that has it.
    pub key: &'a [Part<'a>],
    /// Its first descriptor, in SDDL.
    pub default: &'a str,
    pub mapping: &'a Mapping,
}

impl Secured<'_> {
    fn current(&self) -> Result<Bytes, Win32> {
        let stored = match Key::open(HKey::LOCAL_MACHINE, self.key, false) {
            Ok(k) => k.binary("Security")?,
            Err(Win32::NOT_ENOUGH_MEMORY) => return Err(Win32::NOT_ENOUGH_MEMORY),
            Err(_) => None,
        };
        if let Some(b) = stored.filter(|b| Parts::of_relative(b).is_some_and(|p| p.valid())) {
            return Ok(b);
        }
        let s = self.default.as_bytes();
        store::collect(|put| rtl::sddl::convert(&|i| s[i].into(), s.len(), put).map_err(|_| Win32::INVALID_PARAMETER))
    }

    /// The parts `info` names, a self-relative descriptor.
    pub fn query(&self, info: u32) -> Result<Bytes, Win32> {
        let whole = self.current()?;
        let parts = Parts::of_relative(&whole).ok_or(Win32::INVALID_PARAMETER)?;
        store::collect(|put| rtl::object_security::query(&parts, info, put).map_err(|_| Win32::INVALID_PARAMETER))
    }

    /// Take the parts `info` names from the program's descriptor. The caller
    /// holds the stores' lock: what is written is what is there, changed.
    pub fn change(&self, info: u32, given: &SdCopy) -> Result<(), Win32> {
        let change = Parts::of_relative(given.bytes()).filter(Parts::valid).ok_or(Win32::INVALID_PARAMETER)?;
        let whole = self.current()?;
        let set = rtl::object_security::Set {
            info,
            change,
            current: Parts::of_relative(&whole).ok_or(Win32::INVALID_PARAMETER)?,
            flags: rtl::object_security::AVOID_OWNER_CHECK,
            mapping: self.mapping,
            has_token: false,
            may_own: &|_| true,
        };
        let made = |put: &mut dyn FnMut(usize, &[u8])| {
            rtl::object_security::set_object(&set, put).map_err(|_| Win32::INVALID_PARAMETER)
        };
        let b = store::collect(made)?;
        Key::create(HKey::LOCAL_MACHINE, self.key)?.0.set("Security", store::REG_BINARY, &b)
    }
}
