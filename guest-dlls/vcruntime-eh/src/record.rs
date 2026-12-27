//! An exception's record as the frame handlers read it, for both widths: which
//! exception it is, and what a C++ one throws (D165).

use core::ffi::c_void;

use crt::abi::ThrowInfo;
use crt::cxxeh;
use guest_common::field;
use guest_common::handle::HModule;
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::NtStatus;
use nt_types::abi::ExceptionRecord;

/// `NumberParameters` of a C++ exception: the magic number, the object, its
/// `ThrowInfo`, and on x64 the base of the image that holds it.
pub(crate) const CXX_PARAMETERS: u32 =
    nt_types::pick(cxxeh::CXX_PARAMETERS as usize, cxxeh::x86::CXX_PARAMETERS as usize) as u32;

/// A raised exception, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raised(GuestPtr<ExceptionRecord>);

impl Raised {
    pub const fn at(record: GuestPtr<ExceptionRecord>) -> Raised {
        Raised(record)
    }

    pub const fn record(self) -> GuestPtr<ExceptionRecord> {
        self.0
    }

    pub const fn is_none(self) -> bool {
        self.0.is_null()
    }

    pub fn code(self) -> u32 {
        field!(self.0, ExceptionRecord.exception_code).read()
    }

    pub(crate) fn flags(self) -> u32 {
        field!(self.0, ExceptionRecord.exception_flags).read()
    }

    /// Whether a handler is told that its frame ends, not asked.
    pub(crate) fn is_unwind(self) -> bool {
        self.flags() & ExceptionRecord::UNWIND != 0
    }

    pub(crate) fn parameter_count(self) -> u32 {
        field!(self.0, ExceptionRecord.number_parameters).read()
    }

    /// What a C++ exception throws; `None` for a structured one and for none.
    pub fn throw(self) -> Option<Throw> {
        if self.is_none() || self.code() != cxxeh::CXX_CODE || self.parameter_count() != CXX_PARAMETERS {
            return None;
        }
        let words = GuestSlice::from(field!(self.0, ExceptionRecord.exception_information));
        let word = |i| nt_types::wide(words.get(i));
        if !(cxxeh::MAGIC_FIRST..=cxxeh::MAGIC_LAST).contains(&word(0)) {
            return None;
        }
        Some(Throw { object: GuestPtr::new(word(1)), info: GuestPtr::new(word(2)), image: HModule::from_wide(word(3)) })
    }

    /// Whether a frame compiled with `/EHs` runs its unwind actions for it: for
    /// a C++ exception by its code alone, a `longjmp` and the unwind to a catch
    /// block. The compiler promises nothing about its objects at any other
    /// exception, and Windows runs none (native runs C1 and C2, D1462).
    pub(crate) fn unwinds_ehs(self) -> bool {
        [cxxeh::CXX_CODE, NtStatus::LONGJUMP.to_raw(), NtStatus::UNWIND_CONSOLIDATE.to_raw()].contains(&self.code())
    }

    /// The thrown object; `None` for a `throw;`, a structured exception and
    /// none.
    pub fn object(self) -> Option<GuestPtr<c_void>> {
        self.throw().filter(|t| !t.is_rethrow()).map(|t| t.object)
    }
}

/// The operands of a `throw`.
#[derive(Clone, Copy, Debug)]
pub struct Throw {
    pub object: GuestPtr<c_void>,
    pub info: GuestPtr<ThrowInfo>,
    /// The image that holds `info`. Meaningless on x86, whose tables hold
    /// addresses.
    pub image: HModule,
}

impl Throw {
    /// `throw;`, of the current exception.
    pub fn is_rethrow(self) -> bool {
        self.info.is_null()
    }

    /// The record that raises it.
    pub(crate) fn to_record(self) -> ExceptionRecord {
        let mut r = ExceptionRecord {
            exception_code: cxxeh::CXX_CODE,
            exception_flags: ExceptionRecord::NONCONTINUABLE,
            number_parameters: CXX_PARAMETERS,
            ..ExceptionRecord::default()
        };
        let words = [cxxeh::MAGIC_FIRST, self.object.addr(), self.info.addr(), self.image.wide()];
        for (to, from) in r.exception_information.iter_mut().zip(&words[..CXX_PARAMETERS as usize]) {
            *to = nt_types::narrow(*from);
        }
        r
    }
}
