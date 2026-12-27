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
pub mod locales;
pub mod multibyte;
pub mod numbers;
pub mod strings;
pub mod tables;

use core::sync::atomic::AtomicU8;

use crt::calendar::{Tm, Zone};
use crt::locale::State;
use crt_text::clock::ZoneName;
use crt_text::environ::Environment;
use crt_text::locale::LocalePtr;
use crt_text::math::MathErr;
use crt_text::signal::ThreadHandlers;
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::{self, FnPtr, GuestPtr};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::ExceptionPointers;

use crate::errno::{self, Ptd};
use crate::imports::{GetLocalTime, MultiByteToWideChar};

/// msvcrt's state, in the locale of the `_locale_t` it holds, or its own for
/// NULL. [`locales::_create_locale`] makes one; ucrtbase's have the same form
/// here ([`LocalePtr`]), though natively msvcrt faults on them (r1, D1402).
#[derive(Clone, Copy)]
pub struct Msvcrt(pub LocalePtr);

/// msvcrt in its own locale.
#[allow(non_upper_case_globals)]
pub const Vc: Msvcrt = Msvcrt(GuestPtr::null());

impl crt_text::Crt for Msvcrt {
    const LEGACY_TEXT: bool = true;
    const LEGACY_FLOATS: bool = true;
    const LEGACY_DATES: bool = true;
    const LEGACY_NAMES: bool = true;

    fn wide_class(c: u32) -> u32 {
        crt::classification::msvcrt_wide_class(c)
    }

    fn errno(self) -> GuestPtr<i32> {
        field!(errno::ptd(), Ptd.errno)
    }

    fn doserrno(self) -> GuestPtr<u32> {
        field!(errno::ptd(), Ptd.doserrno)
    }

    fn os_error(self, os: u32) {
        errno::set_os_error(os);
    }

    /// There is no handler to call (D177).
    fn invalid_parameter(self) {}

    fn index(self) -> usize {
        0
    }

    fn strtok_slot(self) -> GuestPtr<GuestPtr<u8>> {
        field!(errno::ptd(), Ptd.strtok).cast()
    }

    fn wcstok_slot(self) -> GuestPtr<GuestPtr<u16>> {
        field!(errno::ptd(), Ptd.wcstok).cast()
    }

    fn mbstok_slot(self) -> GuestPtr<GuestPtr<u8>> {
        field!(errno::ptd(), Ptd.mbstok).cast()
    }

    fn strerror_buf(self) -> GuestPtr<[u8; 136]> {
        field!(errno::ptd(), Ptd.strerror_buf)
    }

    fn wcserror_buf(self) -> GuestPtr<[u16; 136]> {
        field!(errno::ptd(), Ptd.wcserror_buf)
    }

    fn locale(self) -> State {
        if self.0.is_null() { crate::locale::state() } else { State(self.0.read().state) }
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

    fn alloc(self, size: usize, zero: bool) -> GuestPtr<u8> {
        let size = size as u64;
        GuestPtr::new(crate::heap::program_block(size, || crate::heap::alloc(size, zero)))
    }

    fn free(self, block: GuestPtr<u8>) {
        crate::heap::release(block.addr());
    }

    fn zone(self) -> (Zone, [ZoneName; 2]) {
        crt_text::clock::named_zone_in(self)
    }

    fn local_time(self) -> [u16; 6] {
        let mut now = nt_types::abi::SystemTime::default();
        GetLocalTime(ptr::addr_of(&mut now));
        let f = now.fields();
        [f.month, f.day, f.year, f.hour, f.minute, f.second]
    }

    fn ansi_to_wide(self, src: GuestPtr<u8>, n: i32, dst: GuestPtr<u16>, room: i32) -> i32 {
        MultiByteToWideChar(0, 0, src.addr(), n, dst.addr(), room)
    }
}

impl crt_text::runtime::Runtime for Msvcrt {
    const LEGACY: bool = true;

    fn user_matherr(self) -> FnPtr<MathErr> {
        crate::math::user_matherr()
    }

    fn zone_slots(self) -> crt_text::clock::ZoneSlots {
        crate::time::slots()
    }

    fn tm_buf(self) -> GuestPtr<Tm> {
        field!(errno::ptd(), Ptd.tm)
    }

    fn asctime_buf(self) -> GuestPtr<u8> {
        field!(errno::ptd(), Ptd.asctime).cast()
    }

    fn wasctime_buf(self) -> GuestPtr<u16> {
        field!(errno::ptd(), Ptd.wasctime).cast()
    }

    fn cvt_buf(self) -> GuestPtr<[u8; 352]> {
        field!(errno::ptd(), Ptd.cvt_buf)
    }

    fn realloc(self, block: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
        GuestPtr::new(crate::heap::realloc(block.arg(), nt_types::narrow(size as u64)))
    }

    fn environment(self) -> Environment {
        crate::startup::environment()
    }

    fn environment_lock(self) -> &'static CriticalSectionStorage {
        crate::lock::entry(crate::lock::ENV_LOCK)
    }

    fn file_codepage(self) -> u32 {
        crate::locale::file_codepage()
    }

    fn descriptors(self) -> usize {
        crate::lowio::top()
    }

    fn inherited(self, fd: usize) -> Option<crt::fdinherit::Entry> {
        crate::lowio::inherited(fd)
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

    fn thread_handle() -> GuestPtr<Handle> {
        field!(errno::ptd(), Ptd.thread_handle).cast()
    }

    fn thread_signals(self) -> GuestPtr<ThreadHandlers> {
        field!(errno::ptd(), Ptd.signals)
    }

    fn fpecode(self) -> GuestPtr<i32> {
        field!(errno::ptd(), Ptd.fpecode)
    }

    fn exception_pointers(self) -> GuestPtr<GuestPtr<ExceptionPointers>> {
        field!(errno::ptd(), Ptd.exception_pointers).cast()
    }
}
