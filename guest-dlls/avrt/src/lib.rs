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
//! An association is its thread's (D1440): only that thread ends it, and it
//! ends with the thread.

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr, Pod};
use guest_common::sync::SpinLock;
use nt_types::Ptr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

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
    /// The handle of a thread's association with a task: the address of its
    /// slot's marker.
    HAvrt;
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

/// A task: its place in [`TASKS`].
#[derive(Clone, Copy)]
struct Task(usize);

impl Task {
    /// The task that the NUL-terminated `name` names.
    fn named<T: Pod + Into<u32>>(name: GuestPtr<T>) -> Option<Task> {
        if name.is_null() {
            return None;
        }
        let at = |i: usize| -> u32 { name.add(i).read().into() };
        let is = |task: &[u8]| {
            task.iter().enumerate().all(|(i, b)| u8::try_from(at(i)).is_ok_and(|c| c.eq_ignore_ascii_case(b)))
                && at(task.len()) == 0
        };
        TASKS.iter().position(|task| is(task)).map(Task)
    }

    /// Its `TaskIndex`; 0 is the program's "none yet".
    fn index(self) -> u32 {
        self.0 as u32 + 1
    }
}

const SLOTS: usize = 256;

/// What the handles point to.
static MARKERS: [u64; SLOTS] = [0; SLOTS];

/// A thread's association with a task.
#[derive(Clone, Copy)]
struct Association {
    /// The thread that made it, and the only one that ends it.
    thread: u32,
}

/// What the service knows about this process.
struct Service {
    live: [Option<Association>; SLOTS],
    /// The tasks whose index a program was given.
    given: [bool; TASKS.len()],
}

static SERVICE: SpinLock<Service> = SpinLock::new(Service { live: [None; SLOTS], given: [false; TASKS.len()] });

impl Service {
    /// The association that `h` names.
    fn slot(&mut self, h: HAvrt) -> Option<&mut Option<Association>> {
        let i = MARKERS.iter().position(|m| &raw const *m as u64 == h.wide())?;
        self.live.get_mut(i).filter(|slot| slot.is_some())
    }

    /// `TaskIndex` is 0, or an index given before (Learn). That it may be
    /// another task's is inferred.
    fn knows(&self, index: u32) -> bool {
        index == 0 || (0..TASKS.len()).any(|i| self.given[i] && Task(i).index() == index)
    }

    fn associate(&mut self, thread: u32, task: Task, index: u32) -> Result<HAvrt, Error> {
        if !self.knows(index) {
            return Err(Error::InvalidTaskIndex);
        }
        let i = self.live.iter().position(Option::is_none).ok_or(Error::NotEnoughMemory)?;
        self.live[i] = Some(Association { thread });
        self.given[task.0] = true;
        Ok(HAvrt::from_wide(&raw const MARKERS[i] as u64))
    }

    /// End the association that `h` names, if it is `thread`'s.
    fn revert(&mut self, thread: u32, h: HAvrt) -> Result<(), Error> {
        let slot = self.slot(h).filter(|slot| slot.is_some_and(|a| a.thread == thread)).ok_or(Error::InvalidHandle)?;
        *slot = None;
        Ok(())
    }

    /// `thread` ends, and its associations with it.
    fn forget(&mut self, thread: u32) {
        for slot in self.live.iter_mut().filter(|slot| slot.is_some_and(|a| a.thread == thread)) {
            *slot = None;
        }
    }
}

const DLL_THREAD_DETACH: u32 = 3;

extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    if reason == DLL_THREAD_DETACH {
        let mut service = SERVICE.lock();
        service.forget(ptr::thread_id());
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

/// Associate the calling thread with the task `name`.
fn set<T: Pod + Into<u32>>(name: GuestPtr<T>, index: GuestPtr<u32>) -> Result<HAvrt, Error> {
    if index.is_null() {
        return Err(Error::InvalidParameter);
    }
    let task = Task::named(name).ok_or(Error::InvalidTaskName)?;
    // The program's memory is touched only without the lock, and a word that
    // cannot be written faults here, before there is an association.
    index.probe_write();
    let given = index.read();
    let thread = ptr::thread_id();
    let mut service = SERVICE.lock();
    let h = service.associate(thread, task, given);
    drop(service);
    let h = h?;
    index.write(task.index());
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
/// the first call, or an index given before: another value is
/// `ERROR_INVALID_TASK_INDEX` (Learn). It gets the task's index.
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
/// `ERROR_INVALID_PARAMETER`.
pub extern "system" fn AvSetMmThreadPriority(h: HAvrt, priority: i32) -> u32 {
    let mut service = SERVICE.lock();
    let live = service.slot(h).is_some();
    drop(service);
    answer(match live {
        false => Err(Error::InvalidHandle),
        true if !PRIORITIES.contains(&priority) => Err(Error::InvalidParameter),
        true => Ok(()),
    })
}

/// `BOOL AvRevertMmThreadCharacteristics(HANDLE AvrtHandle)`: the
/// association ends. The function "must be called from the same thread" that
/// made it; "otherwise, the function will fail" (Learn), here with
/// `ERROR_INVALID_HANDLE` (inferred, D1440).
pub extern "system" fn AvRevertMmThreadCharacteristics(h: HAvrt) -> u32 {
    let thread = ptr::thread_id();
    let mut service = SERVICE.lock();
    let r = service.revert(thread, h);
    drop(service);
    answer(r)
}
