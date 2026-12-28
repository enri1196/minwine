//! Streams: msvcrt's table of `FILE`s (D105, D119, `docs/m8b-msvcrt-subset.md`, "FILE
//! contract"). What the functions do is [`crt_text::stdio`]; the exports are in
//! [`crate::streams`].
//!
//! Programs built against msvcrt read a `FILE`'s fields directly: the legacy `getc`
//! macro takes `*_ptr++` while `--_cnt >= 0` and calls `_filbuf` otherwise, and
//! `feof` and `ferror` test `_flag`.
//!
//! The first three streams are [`_iob`], the others process-heap blocks ([`HeapStream`]),
//! whose `FILE` a program gets. A block stays in the table when `fclose` closes its
//! stream, for a later one: the `FILE` of a closed stream is one that is not open, whose
//! lock can be taken, as an entry of Windows' `_iob`.
//!
//! What a stream still holds is written at `exit` and `_cexit` ("exit, _Exit, _exit,
//! quick_exit", Microsoft Learn), and at the process detach for a process that ended
//! another way, unless `_exit` or `_amsg_exit` ended it.

use core::mem::offset_of;
use core::sync::atomic::{AtomicUsize, Ordering};

use crt::abi::Iobuf;
use crt_text::stdio::{FilePtr, FileStorage, STANDARD, Streams};
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::GuestPtr;
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::RtlCriticalSection;

use crate::errno::{self, ENOMEM};
use crate::imports::{HeapBlock, RtlDeleteCriticalSection, RtlInitializeCriticalSection};
use crate::lock::{self, IOB_SCAN_LOCK};
use crate::lowio::MAX_DESCRIPTORS;
use crate::text::{Msvcrt, Vc};

/// `_iob` (`FILE[3]`): stdin, stdout and stderr, which never move; [`__iob_func`] gives
/// its address.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _iob: [FileStorage; STANDARD] = [const { FileStorage::new() }; STANDARD];

/// The lock of each stream of [`_iob`].
static STD_LOCKS: [CriticalSectionStorage; STANDARD] = [const { CriticalSectionStorage::new() }; STANDARD];

nt_types::abi_struct! {
    #[layout(size = 96, x86 = 60, no_padding)]
    /// A stream that is not one of [`_iob`]'s: minwine's own layout, in a zeroed block.
    #[repr(C)]
    struct HeapStream {
        lock: RtlCriticalSection = 0 | 0,
        /// [`Owner`](crt_text::stdio::Owner)
        owner: Handle = 40 | 24,
        file: Iobuf = 48 | 28,
    }
}

/// The streams after [`_iob`]'s, in the order in which they were made; NULL for one that is
/// not there yet. None ever goes.
static MADE: [Atomic<FilePtr>; MAX_DESCRIPTORS - STANDARD] = [const { Atomic::zero() }; MAX_DESCRIPTORS - STANDARD];

/// `_setmaxstdio`'s limit: 512 streams, the three standard ones included
/// (Learn, "_setmaxstdio").
pub static MAX_STREAMS: AtomicUsize = AtomicUsize::new(512);

/// The block of `file`, which is none of [`_iob`]'s.
fn block_of(file: FilePtr) -> GuestPtr<HeapStream> {
    file.cast::<u8>().sub(offset_of!(HeapStream, file)).cast()
}

impl Streams for Msvcrt {
    fn file(self, i: usize) -> Option<FilePtr> {
        match _iob.get(i) {
            Some(file) => Some(file.ptr()),
            None => MADE.get(i - STANDARD).map(Atomic::load).filter(|file| !file.is_null()),
        }
    }

    fn grow(self) -> Option<FilePtr> {
        let made = MADE.iter().find(|file| file.load().is_null());
        let block = HeapBlock::new_zeroed(size_of::<HeapStream>() as u64);
        let Some((made, block)) = made.zip(block) else {
            errno::set(ENOMEM);
            return None;
        };
        let block = block.into_ptr::<HeapStream>();
        RtlInitializeCriticalSection(field!(block, HeapStream.lock));
        let file = field!(block, HeapStream.file);
        made.store(file);
        Some(file)
    }

    /// Any `FILE` but NULL is taken for one of the table's, as on Windows.
    fn section(self, file: FilePtr) -> Option<GuestPtr<RtlCriticalSection>> {
        if file.is_null() {
            return None;
        }
        Some(match FileStorage::index_in(&_iob, file) {
            Some(i) => STD_LOCKS[i].ptr(),
            None => field!(block_of(file), HeapStream.lock),
        })
    }

    fn owner(self, file: FilePtr) -> Option<GuestPtr<Handle>> {
        let standard = FileStorage::index_in(&_iob, file).is_some();
        (!standard).then(|| field!(block_of(file), HeapStream.owner))
    }

    fn table(self) -> &'static CriticalSectionStorage {
        lock::entry(IOB_SCAN_LOCK)
    }

    fn max_streams(self) -> usize {
        MAX_STREAMS.load(Ordering::Relaxed)
    }

    fn commode(self) -> i32 {
        crate::startup::_commode.load(Ordering::Relaxed)
    }
}

/// Called from `DLL_PROCESS_ATTACH`, after the descriptors.
pub fn init() {
    for lock in &STD_LOCKS {
        RtlInitializeCriticalSection(lock.ptr());
    }
    crt_text::stdio::init(Vc);
}

/// Undo [`init`] when a later part of the attach fails.
pub fn rollback() {
    for lock in &STD_LOCKS {
        RtlDeleteCriticalSection(lock.ptr());
    }
}

/// `FILE *__iob_func(void)`: `_iob`.
#[unsafe(no_mangle)]
pub extern "C" fn __iob_func() -> FilePtr {
    _iob[0].ptr()
}
