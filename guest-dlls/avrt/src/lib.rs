//! Our avrt.dll (M10 target program, D770): a thread's association with a
//! Multimedia Class Scheduler Service task, as `xaudio2_9redist.dll`
//! makes one for its audio thread.
//!
//! minwine has no MMCSS: an association is recorded and answered, but the
//! thread's scheduling does not change (a limit of minwine's). The task
//! names are the subkeys of Windows' `SystemProfile\Tasks` key (observed,
//! native run 48516471360; minwine's registry seeds the same keys, D778);
//! another name is `ERROR_INVALID_TASK_NAME` (Learn).
//!
//! What an association is to its thread was observed (native runs L1 and B1, D1442). A
//! thread has one at most. It is not the thread's own: any thread sets its
//! priority and ends it, once, also after the thread has ended. But its index is
//! good for others only while its thread lives.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, Pod};
use nt_types::Ptr;

use imports::{ProcessHeap, RwLock};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);
guest_common::explicit_allocators_only!();

// Export each function at its `exports.def` ordinal: rustc would export a
// `#[no_mangle]` function at an ordinal of its own choosing, so each export
// is an assembly label that jumps to the Rust function (as xinput1_4's,
// D453).
guest_common::own_entry! {
    AvRevertMmThreadCharacteristics,
    AvSetMmThreadCharacteristicsA,
    AvSetMmThreadCharacteristicsW,
    AvSetMmThreadPriority,
}

guest_common::handle_types! {
    /// The handle of a thread's association with a task: a number that no other
    /// has.
    HAvrt;
}

impl HAvrt {
    /// `INVALID_HANDLE_VALUE`, whose end succeeds and ends nothing (observed).
    const INVALID: HAvrt = HAvrt::from_wide(u64::MAX);

    /// The `n`th, from 1.
    fn number(n: u32) -> HAvrt {
        HAvrt::from_wide(u64::from(n) * 4)
    }
}

/// Why a function fails (`winerror.h`).
#[derive(Clone, Copy)]
#[repr(u32)]
enum Error {
    InvalidHandle = 6,
    NotEnoughMemory = 8,
    InvalidParameter = 87,
    InvalidTaskName = 1550,
    InvalidTaskIndex = 1551,
    ThreadAlreadyInTask = 1552,
}

/// `AVRT_PRIORITY_VERYLOW` (-2) to `AVRT_PRIORITY_CRITICAL` (2).
const PRIORITIES: core::ops::RangeInclusive<i32> = -2..=2;

/// The default task names, compared without case.
const TASKS: [&[u8]; 8] = [
    b"Audio",
    b"Capture",
    b"DisplayPostProcessing",
    b"Distribution",
    b"Games",
    b"Playback",
    b"Pro Audio",
    b"Window Manager",
];

/// Which of [`TASKS`] the NUL-terminated `name` names.
fn task_of<T: Pod + Into<u32>>(name: GuestPtr<T>) -> Option<usize> {
    let at = |i: usize| -> u32 { name.add(i).read().into() };
    let is = |task: &[u8]| {
        task.iter().enumerate().all(|(i, b)| u8::try_from(at(i)).is_ok_and(|c| c.eq_ignore_ascii_case(b)))
            && at(task.len()) == 0
    };
    TASKS.iter().position(|task| is(task))
}

/// A `TaskIndex`: what threads that work on one thing share.
#[derive(Clone, Copy, PartialEq, Eq)]
struct TaskIndex(u32);

impl TaskIndex {
    /// A program asks for a new one with 0 (Learn), or with this (observed).
    fn is_new(self) -> bool {
        matches!(self.0, 0 | u32::MAX)
    }
}

/// A thread's association with a task.
struct Association {
    handle: HAvrt,
    /// Which of [`TASKS`].
    task: usize,
    /// `None` once the thread has ended: a new one may have its number.
    thread: Option<u32>,
    index: TaskIndex,
}

/// What the service knows about this process. An association that nobody ends
/// stays, as its handle does on Windows.
struct Service {
    live: Vec<Association, ProcessHeap>,
    /// The number of the last handle, and the last index.
    last: u32,
}

static SERVICE: RwLock<Option<Service>> = RwLock::new(None);

impl Service {
    fn find(&self, h: HAvrt) -> Option<usize> {
        self.live.iter().position(|a| a.handle == h)
    }

    /// Whether a thread that lives has `index` for `task` (observed).
    fn has(&self, task: usize, index: TaskIndex) -> bool {
        self.live.iter().any(|a| a.index == index && a.task == task && a.thread.is_some())
    }

    /// Associate `thread` with `task`, with a new index unless it is one that is in
    /// use.
    fn associate(&mut self, thread: u32, task: usize, index: TaskIndex) -> Result<(HAvrt, TaskIndex), Error> {
        if !index.is_new() && !self.has(task, index) {
            return Err(Error::InvalidTaskIndex);
        }
        if self.live.iter().any(|a| a.thread == Some(thread)) {
            return Err(Error::ThreadAlreadyInTask);
        }
        self.live.try_reserve(1).map_err(|_| Error::NotEnoughMemory)?;
        self.last += 1;
        let handle = HAvrt::number(self.last);
        let index = if index.is_new() { TaskIndex(self.last) } else { index };
        self.live.push(Association { handle, task, thread: Some(thread), index });
        Ok((handle, index))
    }
}

const DLL_THREAD_DETACH: u32 = 3;

extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    if reason == DLL_THREAD_DETACH {
        let me = Some(ptr::thread_id());
        let mut service = SERVICE.write();
        if let Some(service) = service.as_mut() {
            service.live.iter_mut().filter(|a| a.thread == me).for_each(|a| a.thread = None);
        }
    }
    1
}

/// TRUE, or FALSE with the last error.
fn answer(r: Result<(), Error>) -> u32 {
    match r {
        Ok(()) => 1,
        Err(e) => {
            ptr::set_last_error(e as u32);
            0
        }
    }
}

/// Associate the calling thread with the task `name`. A bad pointer faults, a
/// NULL too (observed).
fn set<T: Pod + Into<u32>>(name: GuestPtr<T>, index: GuestPtr<u32>) -> Result<HAvrt, Error> {
    let task = task_of(name).ok_or(Error::InvalidTaskName)?;
    // The program's memory is touched only without the lock, and a word that
    // cannot be written faults here, before there is an association. (Windows
    // faults after it: the thread has one then, whose handle nobody knows.)
    index.probe_write();
    let given = TaskIndex(index.read());
    let thread = ptr::thread_id();
    let mut service = SERVICE.write();
    let made = service
        .get_or_insert_with(|| Service { live: Vec::new_in(ProcessHeap::new()), last: 0 })
        .associate(thread, task, given);
    drop(service);
    let (h, new) = made?;
    index.write(new.0);
    Ok(h)
}

/// The handle, or NULL with the last error.
fn handle(r: Result<HAvrt, Error>) -> HAvrt {
    r.unwrap_or_else(|e| {
        ptr::set_last_error(e as u32);
        HAvrt::NULL
    })
}

/// `HANDLE AvSetMmThreadCharacteristicsA(LPCSTR TaskName, LPDWORD
/// TaskIndex)`: an association handle; NULL on failure. `*TaskIndex` is 0 on
/// the first call, or an index that another thread has for this task: another value is
/// `ERROR_INVALID_TASK_INDEX` (Learn). It gets the task's index. A thread that
/// has an association already is `ERROR_THREAD_ALREADY_IN_TASK` (observed).
pub extern "system" fn AvSetMmThreadCharacteristicsA(name: GuestPtr<u8>, index: GuestPtr<u32>) -> HAvrt {
    handle(set(name, index))
}

/// `HANDLE AvSetMmThreadCharacteristicsW(LPCWSTR TaskName, LPDWORD
/// TaskIndex)`.
pub extern "system" fn AvSetMmThreadCharacteristicsW(name: GuestPtr<u16>, index: GuestPtr<u32>) -> HAvrt {
    handle(set(name, index))
}

/// `BOOL AvSetMmThreadPriority(HANDLE AvrtHandle, AVRT_PRIORITY
/// Priority)`: a priority outside the enumeration is
/// `ERROR_INVALID_PARAMETER` (observed).
pub extern "system" fn AvSetMmThreadPriority(h: HAvrt, priority: i32) -> u32 {
    let service = SERVICE.read();
    let live = service.as_ref().is_some_and(|s| s.find(h).is_some());
    drop(service);
    answer(match live {
        false => Err(Error::InvalidHandle),
        true if !PRIORITIES.contains(&priority) => Err(Error::InvalidParameter),
        true => Ok(()),
    })
}

/// `BOOL AvRevertMmThreadCharacteristics(HANDLE AvrtHandle)`: the
/// association ends, whichever thread asks. (Learn: the function "must be called
/// from the same thread"; "otherwise, the function will fail". Windows does not
/// fail it, L1.)
pub extern "system" fn AvRevertMmThreadCharacteristics(h: HAvrt) -> u32 {
    if h == HAvrt::INVALID {
        return 1;
    }
    let mut service = SERVICE.write();
    let ended = service.as_mut().and_then(|s| {
        let i = s.find(h)?;
        Some(s.live.swap_remove(i))
    });
    drop(service);
    answer(ended.map(drop).ok_or(Error::InvalidHandle))
}
