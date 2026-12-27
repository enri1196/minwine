//! Reader/writer resources (`RtlInitializeResource`, ...): the counting of
//! the `RTL_RESOURCE` that phnt documents (D1275). The caller holds the
//! structure's critical section around each function, and waits on or
//! releases the semaphores as told.
//!
//! A release hands the resource over: the thread it wakes finds itself
//! counted already. Readers that wait go before writers that wait, all of them at
//! once (native run 52106714478, D1416).

use crate::field;
use crate::mem::{Memory, Value};

/// `RTL_CRITICAL_SECTION`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct CriticalSection<P> {
    pub debug_info: P,
    pub lock_count: i32,
    pub recursion_count: i32,
    pub owning_thread: P,
    pub lock_semaphore: P,
    pub spin_count: P,
}

/// `RTL_RESOURCE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Resource<P> {
    pub critical_section: CriticalSection<P>,
    pub shared_semaphore: P,
    pub number_of_waiting_shared: u32,
    pub exclusive_semaphore: P,
    pub number_of_waiting_exclusive: u32,
    /// Shared holds, or minus the owner's exclusive ones.
    pub number_of_active: u32,
    pub exclusive_owner_thread: P,
    pub flags: u32,
    pub debug_info: P,
}

const _: () = assert!(size_of::<Resource<u64>>() == 96 && size_of::<Resource<u32>>() == 56);

type Res<M> = Resource<<M as Memory>::Ptr>;

/// What a caller has to do after an acquisition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acquired {
    Yes,
    /// It would have to wait and does not want to.
    No,
    /// Wait on the shared semaphore; then it holds the resource.
    WaitShared,
    /// Wait on the exclusive semaphore, then call [`own`].
    WaitExclusive,
}

/// Semaphore counts to release.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wake {
    pub shared: u32,
    pub exclusive: u32,
}

fn active<M: Memory>(m: &M, r: u64) -> i32 {
    m.get(field!(r, Res<M>, number_of_active)) as i32
}

fn set_active<M: Memory>(m: &mut M, r: u64, n: i32) {
    m.set(field!(r, Res<M>, number_of_active), n as u32);
}

fn owner<M: Memory>(m: &M, r: u64) -> u64 {
    m.ptr(field!(r, Res<M>, exclusive_owner_thread))
}

/// `thread` is the exclusive owner.
pub fn own<M: Memory>(m: &mut M, r: u64, thread: u64) {
    m.set_ptr(field!(r, Res<M>, exclusive_owner_thread), thread);
}

/// Take what a field counts.
fn take<M: Memory>(m: &mut M, at: crate::mem::At<u32>, most: u32) -> u32 {
    let have = m.get(at);
    let n = have.min(most);
    (have - n).store(m, at.addr());
    n
}

/// `RtlAcquireResourceShared` by `thread`. The exclusive owner gets
/// another exclusive hold.
pub fn acquire_shared<M: Memory>(m: &mut M, r: u64, thread: u64, wait: bool) -> Acquired {
    match active(m, r) {
        n if n >= 0 => set_active(m, r, n + 1),
        n if owner(m, r) == thread => set_active(m, r, n - 1),
        _ if !wait => return Acquired::No,
        _ => {
            let waiting = field!(r, Res<M>, number_of_waiting_shared);
            m.set(waiting, m.get(waiting) + 1);
            return Acquired::WaitShared;
        }
    }
    Acquired::Yes
}

/// `RtlAcquireResourceExclusive` by `thread`.
pub fn acquire_exclusive<M: Memory>(m: &mut M, r: u64, thread: u64, wait: bool) -> Acquired {
    match active(m, r) {
        0 => {
            set_active(m, r, -1);
            own(m, r, thread);
        }
        n if n < 0 && owner(m, r) == thread => set_active(m, r, n - 1),
        _ if !wait => return Acquired::No,
        _ => {
            let waiting = field!(r, Res<M>, number_of_waiting_exclusive);
            m.set(waiting, m.get(waiting) + 1);
            return Acquired::WaitExclusive;
        }
    }
    Acquired::Yes
}

/// `RtlReleaseResource`. A resource nobody holds is held afterwards: run r1
/// shows that nobody gets it exclusively any more (D1400); that the count goes
/// up, as for an exclusive holder, is inferred.
pub fn release<M: Memory>(m: &mut M, r: u64) -> Wake {
    let left = match active(m, r) {
        n if n > 0 => n - 1,
        n => n + 1,
    };
    set_active(m, r, left);
    if left != 0 {
        return Wake::default();
    }
    own(m, r, 0);
    let shared = take(m, field!(r, Res<M>, number_of_waiting_shared), u32::MAX);
    if shared != 0 {
        set_active(m, r, shared as i32);
        return Wake { shared, exclusive: 0 };
    }
    let exclusive = take(m, field!(r, Res<M>, number_of_waiting_exclusive), 1);
    set_active(m, r, -(exclusive as i32));
    Wake { exclusive, shared: 0 }
}

/// `RtlConvertSharedToExclusive` by `thread`: at once for the only holder.
/// Otherwise the shared hold ends first.
pub fn to_exclusive<M: Memory>(m: &mut M, r: u64, thread: u64) -> Acquired {
    if active(m, r) > 0 {
        let left = active(m, r) - 1;
        set_active(m, r, left);
    }
    acquire_exclusive(m, r, thread, true)
}

/// `RtlConvertExclusiveToShared`: the holds become shared ones, and the
/// readers that wait join.
pub fn to_shared<M: Memory>(m: &mut M, r: u64) -> Wake {
    let n = active(m, r);
    if n >= 0 {
        return Wake::default();
    }
    own(m, r, 0);
    let shared = take(m, field!(r, Res<M>, number_of_waiting_shared), u32::MAX);
    set_active(m, r, -n + shared as i32);
    Wake { shared, exclusive: 0 }
}

/// `RtlDumpResource`: how many threads wait.
pub fn waiting<M: Memory>(m: &M, r: u64) -> u32 {
    m.get(field!(r, Res<M>, number_of_waiting_shared)) + m.get(field!(r, Res<M>, number_of_waiting_exclusive))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::testing::Fake;

    fn setup() -> (Fake<u32>, u64) {
        let mut m = Fake::<u32>::default();
        let r = m.alloc(56);
        m.fill(r, 56, 0);
        (m, r)
    }

    #[test]
    fn readers_share_and_writers_recurse() {
        let (mut m, r) = setup();
        for t in [1, 2, 1] {
            assert_eq!(acquire_shared(&mut m, r, t, false), Acquired::Yes);
        }
        assert_eq!(acquire_exclusive(&mut m, r, 1, false), Acquired::No);
        for _ in 0..3 {
            assert_eq!(release(&mut m, r), Wake::default());
        }
        assert_eq!(acquire_exclusive(&mut m, r, 1, false), Acquired::Yes);
        assert_eq!(acquire_exclusive(&mut m, r, 1, false), Acquired::Yes);
        assert_eq!(acquire_shared(&mut m, r, 1, false), Acquired::Yes);
        assert_eq!((active(&m, r), owner(&m, r)), (-3, 1));
        assert_eq!(acquire_shared(&mut m, r, 2, false), Acquired::No);
        assert_eq!(acquire_exclusive(&mut m, r, 2, false), Acquired::No);
        for _ in 0..3 {
            assert_eq!(release(&mut m, r), Wake::default());
        }
        assert_eq!((active(&m, r), owner(&m, r)), (0, 0));
        assert_eq!(release(&mut m, r), Wake::default());
        assert_eq!(acquire_exclusive(&mut m, r, 1, false), Acquired::No, "run r1");
    }

    #[test]
    fn a_release_hands_over_to_readers_then_writers() {
        let (mut m, r) = setup();
        acquire_exclusive(&mut m, r, 1, true);
        assert_eq!(acquire_shared(&mut m, r, 2, true), Acquired::WaitShared);
        assert_eq!(acquire_shared(&mut m, r, 3, true), Acquired::WaitShared);
        assert_eq!(acquire_exclusive(&mut m, r, 4, true), Acquired::WaitExclusive);
        assert_eq!(waiting(&m, r), 3);
        assert_eq!(release(&mut m, r), Wake { shared: 2, exclusive: 0 });
        assert_eq!((active(&m, r), waiting(&m, r)), (2, 1));
        assert_eq!(release(&mut m, r), Wake::default());
        assert_eq!(release(&mut m, r), Wake { shared: 0, exclusive: 1 });
        // Not yet marked as the owner, it is still counted.
        assert_eq!(acquire_exclusive(&mut m, r, 5, false), Acquired::No);
        own(&mut m, r, 4);
        assert_eq!(release(&mut m, r), Wake::default());
        assert_eq!((active(&m, r), waiting(&m, r)), (0, 0));
    }

    #[test]
    fn conversions() {
        let (mut m, r) = setup();
        acquire_shared(&mut m, r, 1, true);
        assert_eq!(to_exclusive(&mut m, r, 1), Acquired::Yes);
        assert_eq!((active(&m, r), owner(&m, r)), (-1, 1));
        assert_eq!(acquire_shared(&mut m, r, 2, true), Acquired::WaitShared);
        assert_eq!(to_shared(&mut m, r), Wake { shared: 1, exclusive: 0 });
        assert_eq!((active(&m, r), owner(&m, r)), (2, 0));
        // Two readers: one waits for the other.
        assert_eq!(to_exclusive(&mut m, r, 1), Acquired::WaitExclusive);
        assert_eq!(release(&mut m, r), Wake { shared: 0, exclusive: 1 });
        assert_eq!(to_shared(&mut m, r), Wake::default());
        assert_eq!(to_shared(&mut m, r), Wake::default());
        assert_eq!(active(&m, r), 1);
    }
}
