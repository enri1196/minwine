//! Per-thread CRT data and `errno` (D104).
//!
//! Each thread's data is a zeroed heap block found through one FLS slot,
//! whose callback frees it, so threads the CRT did not create are covered
//! too. Looking it up preserves the thread's last error, as UCRT does: CRT
//! calls must not disturb `GetLastError`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;

use crt::abi::{Lconv, ThreadExceptionBlock, Tm};
use crt_text::environ::{EnvUnit, Environment};
use crt_text::math::MathErr;
use crt_text::names::CP_ACP;
use crt_text::signal::ThreadHandlers;
use guest_common::field;
use guest_common::handle::{HModule, Handle};
use guest_common::ptr::{FnPtr, GuestPtr};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::ExceptionPointers;
use vcruntime_eh::SeTranslator;

use crate::exit::TerminateHandler;
use crate::imports::{
    FlsAlloc, FlsFree, FlsGetValue, FlsSetValue, GetLastError, GetLocalTime, HeapBlock, MultiByteToWideChar,
    SetLastError,
};
use crate::invalid::{self, InvalidParameterHandler};

pub const ENOENT: i32 = 2;
pub const EBADF: i32 = 9;
pub const ECHILD: i32 = 10;
pub const ENOMEM: i32 = 12;
pub const EACCES: i32 = 13;
pub const EINVAL: i32 = 22;
pub const EMFILE: i32 = 24;
pub const ENOSPC: i32 = 28;
pub const ERANGE: i32 = 34;
pub const EILSEQ: i32 = 42;

nt_types::abi_struct! {
    #[layout(size = 5696, x86 = 5464, no_padding)]
    /// The per-thread block, minwine's own layout: a zeroed 5696-byte (5464 on x86) process-heap block a heap walk or `HeapSize`
    /// shows (D688 rule 3). The program holds interior pointers into it
    /// (`_errno`, `__doserrno`, `__fpecode`, `localeconv`, `gmtime`,
    /// `asctime`, `_wasctime`) and writes through them, so it is reached only
    /// through `GuestPtr<Ptd>` field projections, never a Rust reference
    /// (rule 1). The `os_` fields from 632 on are the OS CRT state's own
    /// copies that native run r1 shows (D888); they grew the block from 632.
    /// The buffers from 1208 on are D894's.
    #[repr(C)]
    pub struct Ptd {
        pub errno: i32 = 0 | 0,
        pub doserrno: u32 = 4 | 4,
        /// `strtok`'s and `wcstok`'s saved positions.
        pub strtok: GuestPtr<u8> = 8 | 8,
        pub wcstok: GuestPtr<u16> = 16 | 12,
        /// `rand`'s state (per thread in UCRT).
        pub rand: u32 = 24 | 16,
        /// The hole before `invalid_handler`; zero.
        pub _pad0: u32 = 28 | 20,
        /// The thread's invalid-parameter handler.
        pub invalid_handler: FnPtr<InvalidParameterHandler> = 32 | 24,
        /// `_configthreadlocale`'s setting: 0 default, 1 per thread, 2 global.
        pub locale_mode: u32 = 40 | 28,
        /// Last floating-point signal code, independently writable per thread.
        pub fpecode: i32 = 44 | 32,
        pub os_errno: i32 = 48 | 36,
        pub os_doserrno: u32 = 52 | 40,
        pub os_invalid_handler: FnPtr<InvalidParameterHandler> = 56 | 44,
        /// D157 checked large polynomial workspaces, including interrupted calls.
        pub polynomial_allocations: GuestPtr<Workspace> = 64 | 48,
        pub locale_state: u32 = 72 | 52,
        /// D192: generation of the public lconv object; zero means never built.
        pub lconv_generation: u32 = 76 | 56,
        /// guest-common's `lconv` writes all of it.
        pub lconv: Lconv = 80 | 60,
        pub locale_query: [u8; 256] = 232 | 140,
        /// The handle `_endthread` closes for a `_beginthread` thread (D178).
        pub thread_handle: Handle = 488 | 396,
        /// The `tm` that `gmtime`, `localtime` and `mktime` share (D178).
        pub tm: Tm = 496 | 400,
        /// The hole before `asctime`; zero.
        pub _pad1: u32 = 532 | 436,
        pub asctime: [u8; 32] = 536 | 440,
        pub wasctime: [u16; 28] = 568 | 472,
        /// The thread's terminate handler (`set_terminate`, D790); 0 none.
        pub terminate: FnPtr<TerminateHandler> = 624 | 528,
        /// The OS state's `strtok` and `wcstok` positions (r1 `token-*`).
        pub os_strtok: GuestPtr<u8> = 632 | 532,
        pub os_wcstok: GuestPtr<u16> = 640 | 536,
        /// The OS state's terminate handler (r1 `terminate-*`); 0 none. It
        /// starts NULL as the application's does here, where Windows
        /// starts both set (D888, the plain function's open defect).
        pub os_terminate: FnPtr<TerminateHandler> = 648 | 540,
        /// The OS state's `rand` state, seed 1 (r1 `rand-*`).
        pub os_rand: u32 = 656 | 544,
        /// The OS state's `gmtime` result and `asctime` texts (r1
        /// `buffers-*`).
        pub os_tm: Tm = 660 | 548,
        pub os_asctime: [u8; 32] = 696 | 584,
        pub os_wasctime: [u16; 28] = 728 | 616,
        /// The OS state's public `lconv`, its generation and its
        /// `setlocale(LC_ALL, NULL)` text (r1 `locale-*`: the OS locale is
        /// its own copy, D889).
        pub os_lconv_generation: u32 = 784 | 672,
        /// The hole before `os_lconv`; zero.
        pub _pad2: u32 = 788 | 676,
        pub os_lconv: Lconv = 792 | 680,
        pub os_locale_query: [u8; 256] = 944 | 760,
        /// The OS state's own `_configthreadlocale` setting and per-thread
        /// locale, as `locale_mode` and `locale_state` are the
        /// application's (D891, r2 `threadlocale-w-os-*`).
        pub os_locale_mode: u32 = 1200 | 1016,
        pub os_locale_state: u32 = 1204 | 1020,
        /// `_strerror`'s text and the `_wcserror`/`__wcserror` text, each
        /// state's own: Learn's "Global state in the CRT" lists the
        /// `strerror` buffers, and r1 `buffers-strerror-*` shows the OS
        /// state's apart (D888, D894).
        pub strerror_buf: [u8; 136] = 1208 | 1024,
        pub os_strerror_buf: [u8; 136] = 1344 | 1160,
        pub wcserror_buf: [u16; 136] = 1480 | 1296,
        pub os_wcserror_buf: [u16; 136] = 1752 | 1568,
        /// `_ecvt`'s and `_fcvt`'s digits (`_CVTBUFSIZE` 349 and padding),
        /// each state's own (Learn's page lists them, D894).
        pub cvt_buf: [u8; 352] = 2024 | 1840,
        pub os_cvt_buf: [u8; 352] = 2376 | 2192,
        /// `_wsetlocale`'s result text, each state's own (D894).
        pub wlocale: [u16; 512] = 2728 | 2544,
        pub os_wlocale: [u16; 512] = 3752 | 3568,
        /// `_mbstok`'s saved positions, each state's own, apart from
        /// `strtok`'s (D896).
        pub mbstok: GuestPtr<u8> = 4776 | 4592,
        pub os_mbstok: GuestPtr<u8> = 4784 | 4596,
        /// ucrtbase's own C++ exception block (D913), vcruntime140's layout:
        /// the current exception of a `_CxxThrowException` ucrtbase's
        /// `__CxxFrameHandler3` caught, its catch-record chain and its
        /// unwinding count (`__uncaught_exception`).
        pub cxx: ThreadExceptionBlock = 4792 | 4600,
        /// `_set_se_translator`'s function and `_pxcptinfoptrs` (D1271).
        pub se_translator: FnPtr<SeTranslator> = 4832 | 4640,
        pub exception_pointers: GuestPtr<ExceptionPointers> = 4840 | 4644,
        /// `tmpnam`'s and `_wtmpnam`'s own buffers (D1271): `L_tmpnam`
        /// characters and padding.
        pub tmpnam: [u8; 264] = 4848 | 4648,
        pub wtmpnam: [u16; 260] = 5112 | 4912,
        /// Each state's handlers of the thread's own signals, and the DLL that a
        /// thread of `_beginthreadex` keeps loaded (D1461).
        pub signals: ThreadHandlers = 5632 | 5432,
        pub os_signals: ThreadHandlers = 5656 | 5444,
        pub thread_module: HModule = 5680 | 5456,
        /// Keeps the block a multiple of 8 bytes on both; zero.
        pub _pad3: Ptr = 5688 | 5460,
    }
}

/// `FLS_OUT_OF_INDEXES`.
const NO_SLOT: u32 = u32::MAX;

static SLOT: AtomicU32 = AtomicU32::new(NO_SLOT);
/// Used when a thread's block cannot be allocated, so `errno` still has
/// somewhere to live: a [`Ptd`]'s size and alignment, in atomic words so
/// that it is writable through the pointers handed out.
static FALLBACK: [AtomicU64; FALLBACK_WORDS] = [const { AtomicU64::new(0) }; FALLBACK_WORDS];
const FALLBACK_WORDS: usize = size_of::<Ptd>() / 8;
const _: () = assert!(size_of::<[AtomicU64; FALLBACK_WORDS]>() == size_of::<Ptd>());
const _: () = assert!(align_of::<AtomicU64>() >= align_of::<Ptd>());

/// `PFLS_CALLBACK_FUNCTION`, of the slot's own values.
pub type FreeBlock = extern "system" fn(GuestPtr<Ptd>);

/// The head of a polynomial's workspace on the heap, whose words follow it
/// (D157): the thread's others.
#[repr(C, align(16))]
pub struct Workspace {
    pub next: GuestPtr<Workspace>,
}

/// The FLS callback: free the thread's block and the workspaces it still owns.
extern "system" fn free_block(block: GuestPtr<Ptd>) {
    if block == fallback() {
        return;
    }
    let Some(_block) = HeapBlock::from_raw(block.addr()) else { return };
    let mut workspace = field!(block, Ptd.polynomial_allocations).read();
    while !workspace.is_null() {
        let next = field!(workspace, Workspace.next).read();
        drop(HeapBlock::from_raw(workspace.addr()));
        workspace = next;
    }
}

fn fallback() -> GuestPtr<Ptd> {
    GuestPtr::new(FALLBACK.as_ptr() as u64)
}

/// Called from `DLL_PROCESS_ATTACH`, after the heap.
pub fn init() -> bool {
    let slot = FlsAlloc(FnPtr::of(free_block as FreeBlock));
    SLOT.store(slot, Ordering::Relaxed);
    slot != NO_SLOT
}

/// When the DLL is unloaded: give the slot back, and with it every thread's
/// block. A thread that ends later would call [`free_block`] where the DLL no
/// longer is (D1463).
pub fn detach() {
    let slot = SLOT.swap(NO_SLOT, Ordering::Relaxed);
    if slot != NO_SLOT {
        FlsFree(slot);
    }
}

/// This thread's block.
pub fn ptd() -> GuestPtr<Ptd> {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == NO_SLOT {
        return fallback();
    }
    let saved = GetLastError();
    let mut block = FlsGetValue(slot);
    if block.is_null() {
        block = new_block(slot).unwrap_or_else(fallback);
    }
    SetLastError(saved);
    block
}

/// The thread's first block, in the FLS slot `slot` until [`free_block`].
fn new_block(slot: u32) -> Option<GuestPtr<Ptd>> {
    let own = HeapBlock::new_zeroed(size_of::<Ptd>() as u64)?;
    let block = GuestPtr::<Ptd>::new(own.addr());
    if FlsSetValue(slot, block) == 0 {
        return None;
    }
    field!(block, Ptd.rand).write(1);
    field!(block, Ptd.os_rand).write(1);
    own.into_raw();
    Some(block)
}

/// This thread's C++ exception block (D913).
pub fn cxx_block() -> GuestPtr<ThreadExceptionBlock> {
    field!(ptd(), Ptd.cxx)
}

/// Explicit CRT state ownership; hardware floating state remains per thread.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    App,
    Os,
}

impl State {
    /// This thread's `errno` of the state.
    pub fn errno(self) -> GuestPtr<i32> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.errno) } else { field!(p, Ptd.os_errno) }
    }

    /// This thread's `_doserrno` of the state.
    pub fn doserrno(self) -> GuestPtr<u32> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.doserrno) } else { field!(p, Ptd.os_doserrno) }
    }

    /// This thread's invalid-parameter handler of the state.
    pub fn invalid_handler(self) -> GuestPtr<FnPtr<InvalidParameterHandler>> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.invalid_handler) } else { field!(p, Ptd.os_invalid_handler) }
    }

    /// The state's slot in a process-wide pair: 0 the application's, 1 the
    /// OS state's (D888).
    pub fn index(self) -> usize {
        usize::from(self == Self::Os)
    }

    /// This thread's `strtok` position of the state.
    pub fn strtok(self) -> GuestPtr<GuestPtr<u8>> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.strtok) } else { field!(p, Ptd.os_strtok) }
    }

    /// This thread's `wcstok` position of the state.
    pub fn wcstok(self) -> GuestPtr<GuestPtr<u16>> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.wcstok) } else { field!(p, Ptd.os_wcstok) }
    }

    /// This thread's `_mbstok` position of the state (D896).
    pub fn mbstok(self) -> GuestPtr<GuestPtr<u8>> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.mbstok) } else { field!(p, Ptd.os_mbstok) }
    }

    /// This thread's `rand` state of the state.
    pub fn rand(self) -> GuestPtr<u32> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.rand) } else { field!(p, Ptd.os_rand) }
    }

    /// This thread's terminate handler of the state.
    pub fn terminate(self) -> GuestPtr<FnPtr<TerminateHandler>> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.terminate) } else { field!(p, Ptd.os_terminate) }
    }

    /// This thread's `gmtime` result of the state.
    pub fn tm(self) -> GuestPtr<Tm> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.tm) } else { field!(p, Ptd.os_tm) }
    }

    /// This thread's `asctime` text buffer of the state.
    pub fn asctime(self) -> GuestPtr<[u8; 32]> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.asctime) } else { field!(p, Ptd.os_asctime) }
    }

    /// This thread's `_wasctime` text buffer of the state.
    pub fn wasctime(self) -> GuestPtr<[u16; 28]> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.wasctime) } else { field!(p, Ptd.os_wasctime) }
    }

    /// This thread's `_strerror` buffer of the state (136 bytes, D894).
    pub fn strerror_buf(self) -> GuestPtr<[u8; 136]> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.strerror_buf) } else { field!(p, Ptd.os_strerror_buf) }
    }

    /// This thread's `_wcserror` buffer of the state (136 units, D894).
    pub fn wcserror_buf(self) -> GuestPtr<[u16; 136]> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.wcserror_buf) } else { field!(p, Ptd.os_wcserror_buf) }
    }

    /// This thread's `_wsetlocale` result buffer of the state (512 units,
    /// D894).
    pub fn wlocale(self) -> GuestPtr<[u16; 512]> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.wlocale) } else { field!(p, Ptd.os_wlocale) }
    }
}

pub fn set_in(state: State, e: i32) {
    state.errno().write(e);
}

pub fn get_in(state: State) -> i32 {
    state.errno().read()
}

pub fn set(e: i32) {
    set_in(State::App, e);
}

pub fn get() -> i32 {
    get_in(State::App)
}

/// `int *_errno(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _errno() -> GuestPtr<i32> {
    State::App.errno()
}

/// `_errno`'s OS-mode twin (D154).
#[unsafe(no_mangle)]
pub extern "C" fn _o__errno() -> GuestPtr<i32> {
    State::Os.errno()
}

/// `unsigned long *__doserrno(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __doserrno() -> GuestPtr<u32> {
    State::App.doserrno()
}

/// Neither `errno` nor `_doserrno` changes for a NULL `value` (native run C2,
/// D1461).
fn get_errno_in(st: State, value: GuestPtr<i32>) -> i32 {
    if value.is_null() {
        invalid::parameter_for(st);
        return EINVAL;
    }
    value.write(st.errno().read());
    0
}

twin! {
    /// `errno_t _get_errno(int *value)`: see [`get_errno_in`].
    _get_errno, _o__get_errno => get_errno_in(value: GuestPtr<i32>) -> i32
}

fn set_errno_in(st: State, value: i32) -> i32 {
    set_in(st, value);
    0
}

twin! {
    /// `errno_t _set_errno(int value)`
    _set_errno, _o__set_errno => set_errno_in(value: i32) -> i32
}

/// As [`get_errno_in`].
fn get_doserrno_in(st: State, value: GuestPtr<u32>) -> i32 {
    if value.is_null() {
        invalid::parameter_for(st);
        return EINVAL;
    }
    value.write(st.doserrno().read());
    0
}

twin! {
    /// `errno_t _get_doserrno(unsigned long *value)`: see [`get_doserrno_in`].
    _get_doserrno, _o__get_doserrno => get_doserrno_in(value: GuestPtr<u32>) -> i32
}

fn set_doserrno_in(st: State, value: u32) -> i32 {
    st.doserrno().write(value);
    0
}

twin! {
    /// `errno_t _set_doserrno(unsigned long value)`
    _set_doserrno, _o__set_doserrno => set_doserrno_in(value: u32) -> i32
}

/// The state as the shared text functions see it (D1322).
impl crt_text::Crt for State {
    fn errno(self) -> GuestPtr<i32> {
        State::errno(self)
    }

    fn doserrno(self) -> GuestPtr<u32> {
        State::doserrno(self)
    }

    fn os_error(self, os: u32) {
        self.doserrno().write(os);
        set_in(self, crt::dosmap::errno_of(os));
    }

    fn invalid_parameter(self) {
        invalid::parameter_for(self);
    }

    fn index(self) -> usize {
        State::index(self)
    }

    fn strtok_slot(self) -> GuestPtr<GuestPtr<u8>> {
        self.strtok()
    }

    fn wcstok_slot(self) -> GuestPtr<GuestPtr<u16>> {
        self.wcstok()
    }

    fn mbstok_slot(self) -> GuestPtr<GuestPtr<u8>> {
        self.mbstok()
    }

    fn strerror_buf(self) -> GuestPtr<[u8; 136]> {
        State::strerror_buf(self)
    }

    fn wcserror_buf(self) -> GuestPtr<[u16; 136]> {
        State::wcserror_buf(self)
    }

    fn locale(self) -> crt::locale::State {
        crate::locale::state_in(self)
    }

    fn mbcp(self) -> u32 {
        crate::locale::mbcp_in(self)
    }

    fn mbctype(self) -> &'static [core::sync::atomic::AtomicU8; 257] {
        &crate::mbcs::MBCTYPE[State::index(self)]
    }

    fn casemap(self) -> &'static [core::sync::atomic::AtomicU8; 256] {
        crate::mbcs::casemap(self)
    }

    fn alloc(self, size: usize, zero: bool) -> GuestPtr<u8> {
        crate::heap::alloc_in(self, size, zero)
    }

    fn free(self, block: GuestPtr<u8>) {
        crate::heap::release(block);
    }

    fn zone(self) -> (crt::calendar::Zone, [crt_text::clock::ZoneName; 2]) {
        crt_text::clock::named_zone_in(self)
    }

    fn local_time(self) -> [u16; 6] {
        let mut s = nt_types::abi::SystemTime::default();
        GetLocalTime(GuestPtr::of(&mut s));
        let f = s.fields();
        [f.month, f.day, f.year, f.hour, f.minute, f.second]
    }

    fn ansi_to_wide(self, src: GuestPtr<u8>, n: i32, dst: GuestPtr<u16>, room: i32) -> i32 {
        MultiByteToWideChar(CP_ACP, 0, src, n, dst, room)
    }
}

/// The state as the shared runtime functions see it (D1329).
impl crt_text::runtime::Runtime for State {
    /// The OS state has none of its own to call (D154).
    fn user_matherr(self) -> FnPtr<MathErr> {
        if self == State::App { crate::startup::user_matherr() } else { FnPtr::null() }
    }

    fn zone_slots(self) -> crt_text::clock::ZoneSlots {
        crate::time::slots(self)
    }

    fn tm_buf(self) -> GuestPtr<Tm> {
        self.tm()
    }

    fn asctime_buf(self) -> GuestPtr<u8> {
        self.asctime().cast()
    }

    fn wasctime_buf(self) -> GuestPtr<u16> {
        self.wasctime().cast()
    }

    fn realloc(self, block: GuestPtr<u8>, size: usize) -> GuestPtr<u8> {
        crate::heap::realloc_in(self, block, size)
    }

    fn environment(self) -> Environment {
        crate::startup::environment(self)
    }

    fn environment_lock(self) -> &'static CriticalSectionStorage {
        &crate::startup::ENVIRONMENT_LOCK
    }

    fn make_environment<U: EnvUnit>(self) -> bool {
        crate::startup::make_environment::<U>(self)
    }

    fn file_codepage(self) -> u32 {
        crate::locale::file_codepage_in(self)
    }

    fn descriptors(self) -> usize {
        crate::lowio::top()
    }

    fn inherited(self, fd: usize) -> Option<crt::fdinherit::Entry> {
        crate::lowio::inherited(fd)
    }

    fn flush_all(self) {
        crt_text::stdio::flush_all(self);
    }

    fn exit_now(self, code: i32) -> ! {
        crate::exit::_exit(code)
    }

    fn abort(self) -> ! {
        crate::exit::abort_in(self)
    }

    fn thread_handle() -> GuestPtr<Handle> {
        field!(ptd(), Ptd.thread_handle)
    }

    fn thread_module() -> GuestPtr<HModule> {
        field!(ptd(), Ptd.thread_module)
    }

    fn thread_signals(self) -> GuestPtr<ThreadHandlers> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.signals) } else { field!(p, Ptd.os_signals) }
    }

    fn cvt_buf(self) -> GuestPtr<[u8; 352]> {
        let p = ptd();
        if self == Self::App { field!(p, Ptd.cvt_buf) } else { field!(p, Ptd.os_cvt_buf) }
    }

    fn fpecode(self) -> GuestPtr<i32> {
        field!(ptd(), Ptd.fpecode)
    }

    fn exception_pointers(self) -> GuestPtr<GuestPtr<ExceptionPointers>> {
        field!(ptd(), Ptd.exception_pointers)
    }
}
