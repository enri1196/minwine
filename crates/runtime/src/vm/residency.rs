//! Which pages a program locked in memory, and the operations on pages'
//! contents and residency (M11, D1111): `VirtualLock`,
//! `DiscardVirtualMemory`, `OfferVirtualMemory` and `PrefetchVirtualMemory`.
//!
//! Statuses are Windows' where a document names the error or native run
//! 51620172278 shows it (D1156); the rest is inferred and says so. Locks have
//! no count, as documented for `VirtualUnlock`: one unlock undoes any number
//! of locks.

use std::collections::BTreeMap;

use nt_types::NtStatus;
use nt_types::layout::PAGE_SIZE;

use super::{Host, MemType, Protect, State, Vm, VmError};

/// Committed pages of one kind: first address, end and type.
type Run = (u64, u64, MemType);

/// The parts of `[start, end)` that are in `ranges` (`inside`) or are not.
/// `ranges` are disjoint, start to end.
fn parts(ranges: &BTreeMap<u64, u64>, start: u64, end: u64, inside: bool) -> Vec<(u64, u64)> {
    let mut parts = Vec::new();
    let mut at = start;
    let from = ranges.range(..=start).next_back().map_or(start, |(&a, _)| a);
    for (&a, &b) in ranges.range(from..end) {
        let (a, b) = (a.max(start), b.min(end));
        if a >= b {
            continue;
        }
        if inside {
            parts.push((a, b));
        } else if at < a {
            parts.push((at, a));
        }
        at = b;
    }
    if !inside && at < end {
        parts.push((at, end));
    }
    parts
}

/// Take `[start, end)` out of `ranges`, the parts outside it kept.
fn forget(ranges: &mut BTreeMap<u64, u64>, start: u64, end: u64) {
    let from = ranges.range(..=start).next_back().map_or(start, |(&a, _)| a);
    let hit: Vec<(u64, u64)> = ranges.range(from..end).map(|(&a, &b)| (a, b)).filter(|&(_, b)| b > start).collect();
    for (a, b) in hit {
        ranges.remove(&a);
        if a < start {
            ranges.insert(a, start);
        }
        if b > end {
            ranges.insert(end, b);
        }
    }
}

impl<H: Host> Vm<H> {
    /// The runs of `[start, end)`, each committed and passing `ok`. The range
    /// may cross reservations.
    fn committed_runs(
        &self,
        start: u64,
        end: u64,
        ok: impl Fn(Protect) -> Result<(), NtStatus>,
    ) -> Result<Vec<Run>, NtStatus> {
        let mut runs = Vec::new();
        let mut at = start;
        while at < end {
            let info = self.query(at).map_err(|_| NtStatus::INVALID_PARAMETER)?;
            let (State::Committed(p), Some(kind)) = (info.state, info.kind) else {
                return Err(NtStatus::NOT_COMMITTED);
            };
            ok(p)?;
            let next = (info.base + info.region_size).min(end);
            runs.push((at, next, kind));
            at = next;
        }
        Ok(runs)
    }

    /// The parts of `[start, end)` that are locked (`locked`) or are not.
    fn lock_parts(&self, start: u64, end: u64, locked: bool) -> Vec<(u64, u64)> {
        parts(&self.locked, start, end, locked)
    }

    /// Whether the page at `page` is locked (D1118).
    pub fn is_locked(&self, page: u64) -> bool {
        self.locked.range(..=page).next_back().is_some_and(|(_, &end)| page < end)
    }

    /// Forget what was offered in `[start, end)`: its pages got another state
    /// or protection, or are gone (inferred).
    pub(super) fn forget_offer(&mut self, start: u64, end: u64) {
        if !self.offered.is_empty() {
            forget(&mut self.offered, start, end);
        }
    }

    /// Unlock whatever is locked in `[start, end)`, about to be decommitted
    /// or released: the host refuses to drop a locked page's contents.
    pub(super) fn drop_locks(&mut self, start: u64, end: u64) {
        if self.locked.is_empty() {
            return;
        }
        for (a, b) in self.lock_parts(start, end, true) {
            // The pages go next; a failure shows there.
            let _ = self.host.unlock(a, b - a);
        }
        forget(&mut self.locked, start, end);
    }

    /// `NtLockVirtualMemory`: the pages of `[addr, addr + size)` stay in
    /// memory, at most `max_pages` of the process's in all. Returns the page
    /// range and whether all of it was locked already.
    ///
    /// Documented: every page must be committed and not `PAGE_NOACCESS`, and
    /// the limit is `ERROR_WORKING_SET_QUOTA`. Inferred: an inaccessible page
    /// is `STATUS_ACCESS_VIOLATION`, checked before the limit, and the call
    /// locks all or nothing. The host's own limit (`RLIMIT_MEMLOCK`) is
    /// reported as the quota.
    ///
    /// Observed (docs/m9-evidence/task52-r3-windows): locking touched pages of
    /// a write watch records nothing. Windows records untouched ones, a first
    /// touch; here, as for a first read (D730), those are not recorded.
    pub fn lock_pages(&mut self, addr: u64, size: u64, max_pages: u64) -> Result<(u64, u64, bool), NtStatus> {
        let (start, end) = self.page_range(addr, size).map_err(|e| match e {
            VmError::OutOfRange { .. } => NtStatus::ACCESS_VIOLATION,
            _ => NtStatus::INVALID_PARAMETER,
        })?;
        let readable = |p: Protect| if p.readable() { Ok(()) } else { Err(NtStatus::ACCESS_VIOLATION) };
        self.committed_runs(start, end, readable).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
        let new = self.lock_parts(start, end, false);
        if new.is_empty() {
            return Ok((start, end, true));
        }
        let held: u64 = self.locked.iter().map(|(a, b)| b - a).sum();
        let added: u64 = new.iter().map(|(a, b)| b - a).sum();
        if (held + added) / PAGE_SIZE > max_pages {
            return Err(NtStatus::WORKING_SET_QUOTA);
        }
        let watched = self.regions.range(..end).rev().take_while(|(_, r)| r.end() > start).any(|(_, r)| r.watched);
        for (i, &(a, b)) in new.iter().enumerate() {
            if self.host.lock(a, b - a, watched).is_err() {
                // The host may have locked part of the last one.
                for &(a, b) in &new[..=i] {
                    let _ = self.host.unlock(a, b - a);
                }
                return Err(NtStatus::WORKING_SET_QUOTA);
            }
        }
        for (a, b) in new {
            self.locked.insert(a, b);
        }
        Ok((start, end, false))
    }

    /// `NtUnlockVirtualMemory`. A page that is not locked makes it
    /// `STATUS_NOT_LOCKED` (documented as `ERROR_NOT_LOCKED`); nothing is
    /// unlocked then (inferred).
    pub fn unlock_pages(&mut self, addr: u64, size: u64) -> Result<(u64, u64), NtStatus> {
        let (start, end) = self.page_range(addr, size).map_err(|e| match e {
            VmError::OutOfRange { .. } => NtStatus::NOT_LOCKED,
            _ => NtStatus::INVALID_PARAMETER,
        })?;
        if !self.lock_parts(start, end, false).is_empty() {
            return Err(NtStatus::NOT_LOCKED);
        }
        self.drop_locks(start, end);
        Ok((start, end))
    }

    /// `[base, base + size)` when it is whole pages, as the memory calls of
    /// D1111 require.
    fn whole_pages(&self, base: u64, size: u64) -> Result<(u64, u64), NtStatus> {
        if !base.is_multiple_of(PAGE_SIZE) || !size.is_multiple_of(PAGE_SIZE) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        self.page_range(base, size).map_err(|_| NtStatus::INVALID_PARAMETER)
    }

    /// The runs of the whole pages `[base, base + size)`, all committed and
    /// `PAGE_READWRITE`: what a discard and an offer need. Anything else is
    /// `STATUS_INVALID_PARAMETER` (observed).
    fn read_write_runs(&self, base: u64, size: u64) -> Result<(u64, u64, Vec<Run>), NtStatus> {
        let (start, end) = self.whole_pages(base, size)?;
        let rw = |p| if p == Protect::ReadWrite { Ok(()) } else { Err(NtStatus::INVALID_PARAMETER) };
        let runs = self.committed_runs(start, end, rw).map_err(|_| NtStatus::INVALID_PARAMETER)?;
        Ok((start, end, runs))
    }

    /// `DiscardVirtualMemory`: committed `PAGE_READWRITE` pages, whose
    /// contents are undefined afterwards. Here private pages read as zero
    /// and give their memory back; write-watched pages and views keep their
    /// contents, which "undefined" allows. Locked pages are discarded too and
    /// lose their lock; whether all of them were locked is returned (both
    /// observed, D1156).
    pub fn discard_pages(&mut self, base: u64, size: u64) -> Result<bool, NtStatus> {
        let (start, end, runs) = self.read_write_runs(base, size)?;
        let was_locked = self.lock_parts(start, end, false).is_empty();
        self.drop_locks(start, end);
        for (a, b, kind) in runs {
            if kind == MemType::Private && self.watched_region(a, b).is_none() {
                self.host.discard(a, b - a).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
            }
        }
        Ok(was_locked)
    }

    /// `OfferVirtualMemory`: the pages are unlocked (documented), become the
    /// first the host reclaims and are `PAGE_NOACCESS` until the program
    /// reclaims them (observed, D1156). The host keeps their contents, so a
    /// reclaim always finds them intact.
    pub fn offer_pages(&mut self, base: u64, size: u64) -> Result<(), NtStatus> {
        let (start, end, runs) = self.read_write_runs(base, size)?;
        self.drop_locks(start, end);
        for (a, b, kind) in runs {
            if kind == MemType::Private {
                // Advice: the offer holds without it.
                let _ = self.host.cold(a, b - a);
            }
            self.set_offered(a, b, true)?;
        }
        Ok(())
    }

    /// Close (`offered`) or open the pages `[start, end)` of one run.
    fn set_offered(&mut self, start: u64, end: u64, offered: bool) -> Result<(), NtStatus> {
        let to = if offered { Protect::NoAccess } else { Protect::ReadWrite };
        self.protect(start, end - start, to).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        if offered {
            self.offered.insert(start, end);
        }
        Ok(())
    }

    /// `ReclaimVirtualMemory` of pages that are all offered, or
    /// `STATUS_INVALID_PARAMETER` (observed): they are `PAGE_READWRITE`
    /// again, their contents intact.
    pub fn reclaim_pages(&mut self, base: u64, size: u64) -> Result<(), NtStatus> {
        let (start, end) = self.whole_pages(base, size)?;
        if !parts(&self.offered, start, end, false).is_empty() {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        for (a, b) in parts(&self.offered, start, end, true) {
            self.set_offered(a, b, false)?;
        }
        Ok(())
    }

    /// `PrefetchVirtualMemory` of one range: the host starts reading its
    /// committed pages in. A hint: a part with nothing to read is passed over.
    pub fn prefetch_pages(&mut self, base: u64, size: u64) {
        let Ok((start, end)) = self.page_range(base, size) else { return };
        let mut at = start;
        while at < end {
            let Ok(info) = self.query(at) else { return };
            let next = (info.base + info.region_size).min(end);
            if matches!(info.state, State::Committed(p) if p.readable()) {
                let _ = self.host.will_need(at, next - at);
            }
            at = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::MockHost;
    use nt_types::layout::{GUEST_END, GUEST_START};

    const P: u64 = PAGE_SIZE;

    fn vm() -> Vm<MockHost> {
        Vm::new(MockHost::default(), GUEST_START, GUEST_END)
    }

    fn rw(vm: &mut Vm<MockHost>, pages: u64) -> u64 {
        vm.reserve_committed(None, pages * P, MemType::Private, Protect::ReadWrite).unwrap()
    }

    #[test]
    fn locks_have_no_count_and_a_limit() {
        let mut vm = vm();
        let a = rw(&mut vm, 8);
        assert_eq!(vm.lock_pages(a + 1, P, 4), Ok((a, a + 2 * P, false)), "whole pages");
        assert_eq!(vm.lock_pages(a, 2 * P, 4), Ok((a, a + 2 * P, true)), "already locked");
        // Four pages of six: two are new, and the limit counts each once.
        assert_eq!(vm.lock_pages(a, 4 * P, 4), Ok((a, a + 4 * P, false)));
        assert_eq!(vm.lock_pages(a + 3 * P, 2 * P, 4), Err(NtStatus::WORKING_SET_QUOTA));
        assert_eq!(vm.host().locked.len(), 4);
        // Any part, once; then it is not locked, and a range over it neither.
        assert_eq!(vm.unlock_pages(a + P, P), Ok((a + P, a + 2 * P)));
        assert_eq!(vm.unlock_pages(a + P, P), Err(NtStatus::NOT_LOCKED));
        assert_eq!(vm.unlock_pages(a, 4 * P), Err(NtStatus::NOT_LOCKED));
        assert_eq!(vm.host().locked.iter().copied().collect::<Vec<_>>(), [a, a + 2 * P, a + 3 * P]);
        assert_eq!(vm.unlock_pages(a + 2 * P, 2 * P), Ok((a + 2 * P, a + 4 * P)));
        assert_eq!(vm.unlock_pages(a, P), Ok((a, a + P)));
        assert!(vm.locked.is_empty() && vm.host().locked.is_empty());
    }

    #[test]
    fn a_lock_is_no_write_to_a_watched_page() {
        let mut vm = vm();
        let a = vm.reserve_watched(None, 4 * P, Protect::ReadWrite, true).unwrap();
        vm.write(a + P, &[1]).unwrap();
        vm.lock_pages(a, 4 * P, 100).unwrap();
        let mut pages = Vec::new();
        vm.written_pages(a, a + 4 * P, 0, false, &mut pages).unwrap();
        assert_eq!(pages, [a + P]);
    }

    #[test]
    fn what_cannot_be_locked() {
        let mut vm = vm();
        let a = rw(&mut vm, 4);
        vm.decommit(a + 2 * P, P).unwrap();
        vm.protect(a + 3 * P, P, Protect::NoAccess).unwrap();
        let av = Err(NtStatus::ACCESS_VIOLATION);
        assert_eq!(vm.lock_pages(a, 3 * P, 100), av, "decommitted");
        assert_eq!(vm.lock_pages(a + 3 * P, 1, 100), av, "no access");
        assert_eq!(vm.lock_pages(0, 1, 100), av, "below the range");
        assert_eq!(vm.lock_pages(a, 0, 100), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(vm.lock_pages(a, u64::MAX, 100), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(vm.unlock_pages(a, 0), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(vm.unlock_pages(0, 1), Err(NtStatus::NOT_LOCKED));
        // The host's own limit undoes what the call locked.
        vm.host_mut_for_tests().fail_lock = true;
        assert_eq!(vm.lock_pages(a, 2 * P, 100), Err(NtStatus::WORKING_SET_QUOTA));
        assert!(vm.host().locked.is_empty() && vm.locked.is_empty());
    }

    #[test]
    fn freed_pages_lose_their_locks_first() {
        let mut vm = vm();
        let a = rw(&mut vm, 4);
        vm.lock_pages(a, 4 * P, 100).unwrap();
        vm.decommit(a + P, P).unwrap();
        assert_eq!(vm.lock_parts(a, a + 4 * P, true), [(a, a + P), (a + 2 * P, a + 4 * P)]);
        vm.release_range(a + 2 * P, P).unwrap();
        vm.release(a).unwrap();
        assert_eq!(vm.lock_parts(a, a + 4 * P, true), [(a + 3 * P, a + 4 * P)]);
        vm.release(a + 3 * P).unwrap();
        assert!(vm.locked.is_empty() && vm.host().locked.is_empty());
    }

    #[test]
    fn discard_offer_and_reclaim() {
        let mut vm = vm();
        let a = rw(&mut vm, 4);
        vm.write(a, &[7; 3 * PAGE_SIZE as usize]).unwrap();
        vm.lock_pages(a, P, 100).unwrap();
        assert_eq!(vm.discard_pages(a, P), Ok(true), "all of it locked");
        assert_eq!(vm.host().peek(a, 1), [0]);
        assert!(vm.host().locked.is_empty());
        vm.lock_pages(a, P, 100).unwrap();
        assert_eq!(vm.discard_pages(a, 2 * P), Ok(false), "one page locked");
        assert_eq!(vm.host().peek(a + P, 1), [0]);
        // Offered pages lose their lock and their access; a reclaim gives
        // the access back.
        let state = |vm: &Vm<MockHost>, at| vm.query(at).unwrap().state;
        vm.lock_pages(a, P, 100).unwrap();
        assert_eq!(vm.offer_pages(a, 3 * P), Ok(()));
        assert!(vm.host().locked.is_empty());
        assert_eq!(state(&vm, a), State::Committed(Protect::NoAccess));
        let refused = Err(NtStatus::INVALID_PARAMETER);
        assert_eq!(vm.offer_pages(a + P, P), refused, "offered already");
        assert_eq!(vm.discard_pages(a, P), refused.map(|()| true), "offered");
        assert_eq!(vm.reclaim_pages(a, 4 * P), refused, "one page was not offered");
        assert_eq!(vm.reclaim_pages(a + P, P), Ok(()));
        assert_eq!(state(&vm, a + P), State::Committed(Protect::ReadWrite));
        // Another protection, a decommit or a release ends the offer.
        vm.protect(a, P, Protect::NoAccess).unwrap();
        assert_eq!(vm.reclaim_pages(a, P), refused);
        vm.protect(a, P, Protect::ReadWrite).unwrap();
        assert_eq!(vm.reclaim_pages(a + 2 * P, P), Ok(()));
        assert_eq!(vm.host().peek(a + 2 * P, 1), [7]);
        assert!(vm.offered.is_empty());
        let b = rw(&mut vm, 4);
        vm.offer_pages(b, 4 * P).unwrap();
        vm.decommit(b, P).unwrap();
        vm.release_range(b + P, P).unwrap();
        assert_eq!(parts(&vm.offered, b, b + 4 * P, true), [(b + 2 * P, b + 4 * P)]);
        vm.release(b + 2 * P).unwrap();
        assert!(vm.offered.is_empty());
        // Refused with the contents kept: not whole pages, not read-write,
        // not committed, wrapping.
        for (what, base, size) in
            [("base", a + 1, P), ("size", a, P + 1), ("empty", a, 0), ("wraps", a, !(P - 1)), ("free", a + 4 * P, P)]
        {
            assert_eq!(vm.discard_pages(base, size), refused.map(|()| true), "{what}");
            assert_eq!(vm.offer_pages(base, size), refused, "{what}");
            assert_eq!(vm.reclaim_pages(base, size), refused, "{what}");
        }
        vm.protect(a + 3 * P, P, Protect::ReadOnly).unwrap();
        assert_eq!(vm.discard_pages(a + 2 * P, 2 * P), refused.map(|()| true));
        assert_eq!(vm.offer_pages(a + 2 * P, 2 * P), refused);
        assert_eq!(vm.host().peek(a + 2 * P, 1), [7]);
    }

    #[test]
    fn a_prefetch_takes_the_committed_parts() {
        let mut vm = vm();
        let a = rw(&mut vm, 4);
        vm.decommit(a + P, P).unwrap();
        vm.prefetch_pages(a, 8 * P);
        assert_eq!(vm.host().prefetched, [(a, P), (a + 2 * P, 2 * P)]);
        vm.prefetch_pages(0, P);
        vm.prefetch_pages(a, u64::MAX);
        assert_eq!(vm.host().prefetched.len(), 2);
    }
}
