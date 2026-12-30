//! What the counters are read from: the processors' times and the process
//! list, as ntdll gives them, copied before any lock is taken.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::SystemProcessInformation;
use nt_types::procinfo::{ProcessorPerformance, SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION};
use nt_types::{NtStatus, wide_s};

use crate::PdhStatus;
use crate::imports::{self, ProcessHeap};
use crate::path::{Count, Part, Text, What, copied, same};

/// The most processors of a group.
const PROCESSORS: usize = 64;

/// One reading of a counter.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// 100 ns of the time that is asked for, or a count.
    pub value: i64,
    /// When: 100 ns.
    pub at: i64,
}

/// This process in the process list.
struct Own {
    name: Text,
    user: i64,
    kernel: i64,
    threads: u32,
    handles: u32,
    id: u32,
}

/// Everything, at one time.
pub struct Snapshot {
    at: i64,
    processors: [ProcessorPerformance; PROCESSORS],
    count: usize,
    processes: u32,
    threads: u32,
    own: Option<Own>,
}

impl Snapshot {
    pub fn take() -> Result<Snapshot, PdhStatus> {
        let mut now = 0u64;
        imports::RtlQueryUnbiasedInterruptTime(GuestPtr::of(&mut now));
        let mut all = Snapshot {
            at: now as i64,
            processors: [ProcessorPerformance::default(); PROCESSORS],
            count: 0,
            processes: 0,
            threads: 0,
            own: None,
        };
        let (class, mut got) = (SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION, 0);
        let (to, size) = (GuestPtr::of(&mut all.processors).cast(), size_of_val(&all.processors) as u32);
        if imports::NtQuerySystemInformation(class, to, size, GuestPtr::of(&mut got)).is_success() {
            all.count = (got as usize / size_of::<ProcessorPerformance>()).min(PROCESSORS);
        }
        all.read_processes()?;
        Ok(all)
    }

    fn read_processes(&mut self) -> Result<(), PdhStatus> {
        const CLASS: u32 = nt_types::memory::SYSTEM_PROCESS_INFORMATION;
        let mut size = 0;
        imports::NtQuerySystemInformation(CLASS, GuestPtr::null(), 0, GuestPtr::of(&mut size));
        let mut list: Vec<u64, ProcessHeap> = Vec::new_in(ProcessHeap::new());
        // A few tries: the list can grow between the two calls.
        for _ in 0..4 {
            let room = (size.saturating_add(4096) / 8) as usize;
            list.clear();
            list.try_reserve_exact(room).map_err(|_| PdhStatus::MEMORY_ALLOCATION_FAILURE)?;
            list.resize(room, 0);
            let to = ptr::start_of_mut(&mut list).cast();
            let status = imports::NtQuerySystemInformation(CLASS, to, 8 * room as u32, GuestPtr::of(&mut size));
            if status == NtStatus::SUCCESS {
                return self.note_processes(ptr::start_of(&list).cast());
            }
        }
        Err(PdhStatus::NO_DATA)
    }

    fn note_processes(&mut self, first: GuestPtr<SystemProcessInformation>) -> Result<(), PdhStatus> {
        let me = imports::GetCurrentProcessId();
        let mut at = first;
        loop {
            let entry = at.read();
            self.processes += 1;
            self.threads += entry.number_of_threads;
            let id = wide_s(entry.unique_process_id) as u32;
            if id == me {
                let name = GuestPtr::from(entry.image_name.buffer);
                let name = without_extension(ptr::units(name.addr(), usize::from(entry.image_name.length) / 2));
                self.own = Some(Own {
                    name: copied(name).ok_or(PdhStatus::MEMORY_ALLOCATION_FAILURE)?,
                    user: entry.user_time as i64,
                    kernel: entry.kernel_time as i64,
                    threads: entry.number_of_threads,
                    handles: entry.handle_count,
                    id,
                });
            }
            if entry.next_entry_offset == 0 {
                return Ok(());
            }
            at = at.cast::<u8>().add(entry.next_entry_offset as usize).cast();
        }
    }

    fn processor(&self, which: Option<u32>, part: Part) -> Option<i64> {
        let all = &self.processors[..self.count];
        let these = match which {
            Some(n) => all.get(n as usize..)?.get(..1)?,
            None => all,
        };
        let value = |p: &ProcessorPerformance| match part {
            // The kernel time has the idle time in it.
            Part::Busy => p.kernel_time - p.idle_time + p.user_time,
            Part::User => p.user_time,
            Part::Privileged => p.kernel_time - p.idle_time,
            Part::Idle => p.idle_time,
        };
        Some(these.iter().map(value).sum::<i64>() / i64::try_from(these.len()).ok().filter(|&n| n != 0)?)
    }

    fn own(&self, name: &[u16]) -> Option<&Own> {
        self.own.as_ref().filter(|own| same(&own.name, name))
    }

    /// The counter now; `None` when its instance is not there. No memory of
    /// the program's is touched.
    pub fn of(&self, what: &What) -> Option<Sample> {
        let value = match what {
            What::Processor(which, part) => self.processor(*which, *part)?,
            What::ProcessTime(name, part) => {
                let own = self.own(name)?;
                match part {
                    Part::User => own.user,
                    Part::Privileged => own.kernel,
                    _ => own.user + own.kernel,
                }
            }
            What::ProcessCount(name, count) => {
                let own = self.own(name)?;
                match count {
                    Count::Threads => own.threads.into(),
                    Count::Handles => own.handles.into(),
                    Count::Id => own.id.into(),
                }
            }
            What::SystemProcesses => self.processes.into(),
            What::SystemThreads => self.threads.into(),
            What::NoInstance => return None,
        };
        Some(Sample { value, at: self.at })
    }
}

/// An instance of `Process` is the image's name without its extension.
fn without_extension(name: &[u16]) -> &[u16] {
    &name[..name.iter().rposition(|&c| c == u16::from(b'.')).unwrap_or(name.len())]
}
