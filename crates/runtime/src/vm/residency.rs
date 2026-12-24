//! Which pages a program locked in memory, and the operations on pages'
//! contents and residency (M11, D1111): `VirtualLock`,
//! `DiscardVirtualMemory`, `OfferVirtualMemory` and `PrefetchVirtualMemory`.
//!
//! Statuses are Windows' where a document names the error; the rest is
//! inferred and says so. Locks have no count, as documented for
//! `VirtualUnlock`: one unlock undoes any number of locks.

use nt_types::NtStatus;
use nt_types::layout::PAGE_SIZE;

use super::{Host, MemType, Protect, State, Vm, VmError};

impl<H: Host> Vm<H> {
    /// The runs of `[start, end)`, each committed and passing `ok`: first
    /// address, end and type. The range may cross reservations.
    fn committed_runs(
        &self,
        start: u64,
        end: u64,
        ok: impl Fn(Protect) -> Result<(), NtStatus>,
    ) -> Result<Vec<(u64, u64, MemType)>, NtStatus> {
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
        let mut parts = Vec::new();
        let mut at = start;
        let from = self.locked.range(..=start).next_back().map_or(start, |(&a, _)| a);
        for (&a, &b) in self.locked.range(from..end) {
            let (a, b) = (a.max(start), b.min(end));
            if a >= b {
                continue;
            }
            if locked {
                parts.push((a, b));
            } else if at < a {
                parts.push((at, a));
            }
            at = b;
        }
        if !locked && at < end {
            parts.push((at, end));
        }
        parts
    }

    /// Whether the page at `page` is locked (D1118).
    pub fn is_locked(&self, page: u64) -> bool {
        self.locked.range(..=page).next_back().is_some_and(|(_, &end)| page < end)
    }

    /// Forget the locks of `[start, end)`, the parts outside it kept.
    fn forget_locks(&mut self, start: u64, end: u64) {
        let from = self.locked.range(..=start).next_back().map_or(start, |(&a, _)| a);
        let hit: Vec<(u64, u64)> =
            self.locked.range(from..end).map(|(&a, &b)| (a, b)).filter(|&(_, b)| b > start).collect();
        for (a, b) in hit {
            self.locked.remove(&a);
            if a < start {
                self.locked.insert(a, start);
            }
            if b > end {
                self.locked.insert(end, b);
            }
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
        self.forget_locks(start, end);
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

    /// `DiscardVirtualMemory`: documented to need committed `PAGE_READWRITE`
    /// pages, whose contents are undefined afterwards. Here private pages
    /// read as zero and give their memory back; locked and write-watched
    /// pages and views keep their contents, which "undefined" allows.
    pub fn discard_pages(&mut self, base: u64, size: u64) -> Result<(), NtStatus> {
        let (start, end) = self.whole_pages(base, size)?;
        let rw = |p| if p == Protect::ReadWrite { Ok(()) } else { Err(NtStatus::INVALID_PAGE_PROTECTION) };
        for (a, b, kind) in self.committed_runs(start, end, rw)? {
            if kind != MemType::Private || self.watched_region(a, b).is_some() {
                continue;
            }
            for (a, b) in self.lock_parts(a, b, false) {
                self.host.discard(a, b - a).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
            }
        }
        Ok(())
    }

    /// `OfferVirtualMemory`: the pages are unlocked (documented) and become
    /// the first the host reclaims. They keep their contents and stay
    /// accessible, unlike on Windows, so a reclaim always finds them intact.
    pub fn offer_pages(&mut self, base: u64, size: u64) -> Result<(), NtStatus> {
        let (start, end) = self.whole_pages(base, size)?;
        let runs = self.committed_runs(start, end, |_| Ok(()))?;
        self.drop_locks(start, end);
        for (a, b, kind) in runs {
            if kind == MemType::Private {
                // Advice: the offer holds without it.
                let _ = self.host.cold(a, b - a);
            }
        }
        Ok(())
    }

    /// `ReclaimVirtualMemory`: nothing offered was discarded.
    pub fn reclaim_pages(&self, base: u64, size: u64) -> Result<(), NtStatus> {
        let (start, end) = self.whole_pages(base, size)?;
        self.committed_runs(start, end, |_| Ok(())).map(drop)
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
        assert_eq!(vm.discard_pages(a, 2 * P), Ok(()));
        assert_eq!((vm.host().peek(a, 1), vm.host().peek(a + P, 1)), (vec![7], vec![0]), "the locked page stays");
        // Offered pages lose their lock and nothing else.
        assert_eq!(vm.offer_pages(a, 3 * P), Ok(()));
        assert!(vm.host().locked.is_empty());
        assert_eq!(vm.reclaim_pages(a, 3 * P), Ok(()));
        assert_eq!(vm.host().peek(a + 2 * P, 1), [7]);
        // Refused with the contents kept: not whole pages, not read-write,
        // not committed, wrapping.
        for (what, base, size, want) in [
            ("base", a + 1, P, NtStatus::INVALID_PARAMETER),
            ("size", a, P + 1, NtStatus::INVALID_PARAMETER),
            ("empty", a, 0, NtStatus::INVALID_PARAMETER),
            ("wraps", a, !(P - 1), NtStatus::INVALID_PARAMETER),
            ("free", a + 4 * P, P, NtStatus::NOT_COMMITTED),
        ] {
            assert_eq!(vm.discard_pages(base, size), Err(want), "{what}");
            assert_eq!(vm.offer_pages(base, size), Err(want), "{what}");
            assert_eq!(vm.reclaim_pages(base, size), Err(want), "{what}");
        }
        vm.protect(a + 3 * P, P, Protect::ReadOnly).unwrap();
        assert_eq!(vm.discard_pages(a + 2 * P, 2 * P), Err(NtStatus::INVALID_PAGE_PROTECTION));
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
