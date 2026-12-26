//! msvcrt's strings, character classes, multibyte and number-text functions
//! (D1322): the cores of `crt-text`, which ucrtbase uses too, over msvcrt's
//! own state (D115, D119).
//!
//! What msvcrt does differently is in its [`crt_text::Crt`] and in the
//! exports: a bad argument sets `EINVAL` and calls no handler (D177);
//! floating-point text has the old grammar; `wcstok` and `swprintf` have
//! their old prototypes.

pub mod classes;
pub mod format;
pub mod multibyte;
pub mod numbers;
pub mod strings;
pub mod tables;

use core::sync::atomic::AtomicU8;

use crt::abi::LocaleObject;
use crt::calendar::Zone;
use crt::locale::State;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, Ptd};
use crate::imports::{GetLocalTime, MultiByteToWideChar};

/// msvcrt's state, in the locale of the `_locale_t` it holds, or its own for
/// NULL. msvcrt exports no `_create_locale`; a `_locale_t` a program has is
/// one of ucrtbase's ([`LocaleObject`]).
#[derive(Clone, Copy)]
pub struct Msvcrt(pub u64);

/// msvcrt in its own locale.
#[allow(non_upper_case_globals)]
pub const Vc: Msvcrt = Msvcrt(0);

impl crt_text::Crt for Msvcrt {
    const LEGACY_FLOATS: bool = true;
    const LEGACY_DATES: bool = true;

    fn wide_class(c: u32) -> u32 {
        crt::classification::msvcrt_wide_class(c)
    }

    fn errno(self) -> GuestPtr<i32> {
        field!(errno::ptd(), Ptd.errno)
    }

    /// There is no handler to call (D177).
    fn invalid_parameter(self) {}

    fn index(self) -> usize {
        0
    }

    fn strtok_slot(self) -> u64 {
        field!(errno::ptd(), Ptd.strtok).addr()
    }

    fn wcstok_slot(self) -> u64 {
        field!(errno::ptd(), Ptd.wcstok).addr()
    }

    fn mbstok_slot(self) -> u64 {
        field!(errno::ptd(), Ptd.mbstok).addr()
    }

    fn strerror_buf(self) -> u64 {
        field!(errno::ptd(), Ptd.strerror_buf).addr()
    }

    fn wcserror_buf(self) -> u64 {
        field!(errno::ptd(), Ptd.wcserror_buf).addr()
    }

    fn locale(self) -> State {
        match self.0 {
            0 => crate::locale::state(),
            at => State(GuestPtr::<LocaleObject>::new(at).read().state),
        }
    }

    /// `_setmbcp`'s. It starts as the system's ANSI one (Learn, "_setmbcp");
    /// ucrtbase starts with none (D890).
    fn mbcp(self) -> u32 {
        multibyte::page()
    }

    fn mbctype(self) -> &'static [AtomicU8; 257] {
        &multibyte::_mbctype
    }

    fn casemap(self) -> &'static [AtomicU8; 256] {
        &multibyte::_mbcasemap
    }

    fn alloc(self, size: u64, zero: bool) -> u64 {
        crate::heap::program_block(size, || crate::heap::alloc(size, zero))
    }

    fn zone(self) -> Zone {
        crate::time::zone()
    }

    fn zone_name(self, daylight: usize) -> u64 {
        crate::time::name_addr(daylight)
    }

    fn local_time(self) -> [u16; 6] {
        let mut now = nt_types::abi::SystemTime::default();
        GetLocalTime(ptr::addr_of(&mut now));
        let f = now.fields();
        [f.month, f.day, f.year, f.hour, f.minute, f.second]
    }

    fn ansi_to_wide(self, src: u64, n: i32, dst: u64, room: i32) -> i32 {
        MultiByteToWideChar(0, 0, src, n, dst, room)
    }
}

impl crt_text::runtime::Runtime for Msvcrt {
    const LEGACY: bool = true;

    fn user_matherr(self) -> u64 {
        crate::math::user_matherr()
    }

    fn doserrno(self) -> GuestPtr<u32> {
        field!(errno::ptd(), Ptd.doserrno)
    }

    fn set_os_error(self, os: u32) {
        errno::set_os_error(os);
    }

    fn zone_slots(self) -> crt_text::clock::ZoneSlots {
        crate::time::slots()
    }

    fn getenv(self, name: u64) -> u64 {
        crate::startup::getenv(nt_types::narrow(name))
    }

    fn tm_buf(self) -> u64 {
        field!(errno::ptd(), Ptd.tm).addr()
    }

    fn asctime_buf(self) -> u64 {
        field!(errno::ptd(), Ptd.asctime).addr()
    }

    fn wasctime_buf(self) -> u64 {
        field!(errno::ptd(), Ptd.wasctime).addr()
    }

    fn cvt_buf(self) -> u64 {
        field!(errno::ptd(), Ptd.cvt_buf).addr()
    }

    fn release(self, block: u64) {
        crate::heap::release(block);
    }

    fn realloc(self, block: u64, size: u64) -> u64 {
        crate::heap::realloc(nt_types::narrow(block), nt_types::narrow(size))
    }

    fn env_slot(self, wide: bool) -> &'static guest_common::sync::AtomicPointer {
        crate::startup::env_slot(wide)
    }

    fn make_environment(self, wide: bool) -> i32 {
        crate::startup::make_environment(wide)
    }

    fn drop_environment(self, block: u64) {
        crate::startup::drop_environment(block);
    }

    fn file_codepage(self) -> u32 {
        crate::locale::file_codepage()
    }

    /// The standard descriptors only: `lowio` does not say yet which of the
    /// others a child may have.
    fn descriptors(self) -> usize {
        3
    }

    fn inherited(self, fd: usize) -> Option<crt::fdinherit::Entry> {
        let (handle, flags) = crate::lowio::info(i32::try_from(fd).ok()?)?;
        Some(crt::fdinherit::Entry { flags: flags as u8, handle })
    }

    fn flush_all(self) {
        crate::stdio::flush_all();
    }

    fn exit_now(self, code: i32) -> ! {
        crate::exit::_exit(code)
    }

    fn abort(self) -> ! {
        crate::utility::abort()
    }

    fn thread_handle() -> GuestPtr<u64> {
        field!(errno::ptd(), Ptd.thread_handle)
    }

    fn fpecode(self) -> GuestPtr<i32> {
        field!(errno::ptd(), Ptd.fpecode)
    }

    fn exception_pointers(self) -> GuestPtr<u64> {
        field!(errno::ptd(), Ptd.exception_pointers)
    }
}
