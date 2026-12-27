//! The security descriptors of the service control manager's and the LSA's
//! objects (M11, D1308): kept in the registry value `Security` once they are
//! set, a default until then. Nothing is checked against them: every program
//! is the prefix's administrator (D89).

use rtl::descriptor::{self, Parts};
use rtl::secdesc::Mapping;

use crate::old::store::Part;
use crate::old::store::{self, Bytes, HKLM, Key, NO_MEMORY};
use crate::security;

const ERROR_INVALID_PARAMETER: u32 = 87;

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

/// Collect what `f` writes piece by piece.
fn collect(f: impl FnOnce(&mut dyn FnMut(usize, &[u8])) -> bool) -> Result<Bytes, u32> {
    let mut v = store::new_bytes();
    let mut full = true;
    let ok = f(&mut |at: usize, b: &[u8]| {
        let end = at + b.len();
        if v.len() < end {
            if v.try_reserve(end - v.len()).is_err() {
                full = false;
                return;
            }
            v.resize(end, 0);
        }
        v[at..end].copy_from_slice(b);
    });
    match (full, ok) {
        (false, _) => Err(NO_MEMORY),
        (_, false) => Err(ERROR_INVALID_PARAMETER),
        _ => Ok(v),
    }
}

impl Secured<'_> {
    fn current(&self) -> Result<Bytes, u32> {
        let stored = Key::open(HKLM, self.key, false).ok().and_then(|k| k.binary("Security"));
        if let Some(b) = stored.filter(|b| Parts::of_relative(b).is_some_and(|p| p.valid())) {
            return Ok(b);
        }
        let s = self.default.as_bytes();
        collect(|put| rtl::sddl::convert(&|i| s[i].into(), s.len(), put).is_ok())
    }

    /// The parts `info` names, a self-relative descriptor.
    pub fn query(&self, info: u32) -> Result<Bytes, u32> {
        let whole = self.current()?;
        let parts = Parts::of_relative(&whole).ok_or(ERROR_INVALID_PARAMETER)?;
        collect(|put| rtl::object_security::query(&parts, info, put).is_ok())
    }

    /// Take the parts `info` names from the program's descriptor at `sd`.
    pub fn change(&self, info: u32, sd: u64) -> Result<(), u32> {
        let given = security::relative_copy(sd).ok_or(NO_MEMORY)?;
        let given = store::bytes(given.addr(), given.size())?;
        let change = Parts::of_relative(&given).filter(Parts::valid).ok_or(ERROR_INVALID_PARAMETER)?;
        let whole = self.current()?;
        let set = rtl::object_security::Set {
            info,
            change,
            current: Parts::of_relative(&whole).ok_or(ERROR_INVALID_PARAMETER)?,
            flags: rtl::object_security::AVOID_OWNER_CHECK,
            mapping: self.mapping,
            has_token: false,
            may_own: &|_| true,
        };
        let b = collect(|put| rtl::object_security::set_object(&set, put).is_ok())?;
        Key::create(HKLM, self.key)?.0.set("Security", store::REG_BINARY, &b)
    }
}
