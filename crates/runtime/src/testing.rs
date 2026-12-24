//! A mock [`Host`] for unit tests: pages in a map, with simulated host
//! mappings that make `MAP_FIXED_NOREPLACE` fail.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use nt_types::layout::PAGE_SIZE;

use crate::vm::{Host, HostError, Protect};

/// The mock's view source: a tag, and the backing a production view would
/// hold (so its lifetime can be observed).
#[derive(Clone, Debug, Default)]
pub struct MockSource {
    pub tag: u64,
    pub held: Option<std::sync::Arc<sys::mm::Backing>>,
}

#[derive(Debug, Default)]
pub struct MockHost {
    /// Every `map_view` call: address, length, protection, source tag,
    /// offset, shared.
    pub views: Vec<(u64, u64, Protect, u64, u64, bool)>,
    /// Make the next `map_view` fail with this.
    pub fail_map: Option<HostError>,
    /// Make the next `release` fail.
    pub fail_release: bool,
    /// Mapped pages: protection (`None` = reserved, `PROT_NONE`) and bytes.
    pub pages: BTreeMap<u64, (Option<Protect>, Vec<u8>)>,
    /// Ranges where the "host" already has mappings.
    pub occupied: Vec<Range<u64>>,
    /// Every `protect` call, in order, to check that the runtime's own
    /// memory is never W+X and to count transitions.
    pub protects: Vec<(u64, u64, Protect)>,
    /// Why write watches are unavailable, if they are (D730).
    pub no_write_watch: Option<String>,
    /// Make the next `watch` fail with this.
    pub fail_watch: Option<HostError>,
    /// Watched pages (D730), and those of them written since their reset.
    /// As on the real host, a decommit leaves a watched page reading as
    /// written until [`Host::rewatch`].
    pub watched: BTreeSet<u64>,
    pub written: BTreeSet<u64>,
    /// Every `written` call: address, length, max, reset.
    pub scans: Vec<(u64, u64, u64, bool)>,
    /// Locked pages (D1111), and whether the next `lock` fails, half done.
    pub locked: BTreeSet<u64>,
    pub fail_lock: bool,
    /// Every `will_need` call.
    pub prefetched: Vec<(u64, u64)>,
    /// The pages in memory (D1118); the others read as absent.
    pub resident: BTreeMap<u64, sys::pagemap::PageState>,
}

impl MockHost {
    fn each_page(addr: u64, len: u64) -> impl Iterator<Item = u64> {
        (addr..addr + len).step_by(PAGE_SIZE as usize)
    }

    fn page(&self, addr: u64) -> Result<&(Option<Protect>, Vec<u8>), HostError> {
        self.pages.get(&(addr & !(PAGE_SIZE - 1))).ok_or(HostError::Other(format!("{addr:#x} unmapped")))
    }

    /// The protection the host has for the page at `addr`.
    pub fn prot(&self, addr: u64) -> Option<Option<Protect>> {
        self.page(addr).ok().map(|p| p.0)
    }

    /// Read regardless of protection, as a test inspecting the result.
    pub fn peek(&self, addr: u64, len: usize) -> Vec<u8> {
        (0..len)
            .map(|i| {
                let a = addr + i as u64;
                self.page(a).expect("mapped").1[(a % PAGE_SIZE) as usize]
            })
            .collect()
    }

    pub fn peek_u64(&self, addr: u64) -> u64 {
        u64::from_le_bytes(self.peek(addr, 8).try_into().unwrap())
    }
}

impl Host for MockHost {
    type Source = MockSource;

    fn source(backing: std::sync::Arc<sys::mm::Backing>) -> MockSource {
        MockSource { tag: std::sync::Arc::as_ptr(&backing) as u64, held: Some(backing) }
    }

    fn source_is_anonymous(source: &MockSource) -> bool {
        source.held.as_ref().is_some_and(|b| b.is_anonymous())
    }

    fn source_path(source: &MockSource) -> Option<Vec<u8>> {
        crate::LinuxHost::source_path(source.held.as_ref()?)
    }

    fn page_states(&self, addr: u64, out: &mut [sys::pagemap::PageState]) -> Result<(), HostError> {
        for (p, s) in Self::each_page(addr, out.len() as u64 * PAGE_SIZE).zip(out) {
            *s = self.resident.get(&p).copied().unwrap_or_default();
        }
        Ok(())
    }

    /// Bookkeeping only: the pages start zeroed. A byte array cannot share
    /// pages, so sharing is proven natively, never here.
    fn map_view(
        &mut self,
        addr: u64,
        len: u64,
        prot: Protect,
        source: &MockSource,
        offset: u64,
        shared: bool,
    ) -> Result<(), HostError> {
        if let Some(e) = self.fail_map.take() {
            return Err(e);
        }
        self.reserve(addr, len)?;
        for p in Self::each_page(addr, len) {
            self.pages.get_mut(&p).unwrap().0 = Some(prot);
        }
        self.views.push((addr, len, prot, source.tag, offset, shared));
        Ok(())
    }

    /// The bytes of the backing a production source holds, copied: the
    /// pages are private either way.
    fn map_over(&mut self, source: &MockSource, pieces: &[(u64, u64, u64, Protect)]) -> Result<(), HostError> {
        if let Some(e) = self.fail_map.take() {
            return Err(e);
        }
        let held = source.held.as_ref().ok_or(HostError::Other("no backing".into()))?;
        for &(addr, len, offset, prot) in pieces {
            for (i, p) in Self::each_page(addr, len).enumerate() {
                let page = self.pages.get_mut(&p).ok_or(HostError::Other(format!("{p:#x} unmapped")))?;
                held.read_at(offset + i as u64 * PAGE_SIZE, &mut page.1)
                    .map_err(|e| HostError::Other(e.to_string()))?;
                page.0 = Some(prot);
            }
            self.views.push((addr, len, prot, source.tag, offset, false));
        }
        Ok(())
    }

    fn sync_view(_: &MockSource, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }

    fn reserve(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        let end = addr + len;
        if self.occupied.iter().any(|r| r.start < end && addr < r.end)
            || Self::each_page(addr, len).any(|p| self.pages.contains_key(&p))
        {
            return Err(HostError::Occupied);
        }
        for p in Self::each_page(addr, len) {
            self.pages.insert(p, (None, vec![0; PAGE_SIZE as usize]));
        }
        Ok(())
    }

    fn conflict_end(&self, addr: u64, len: u64) -> Option<u64> {
        let end = addr.saturating_add(len);
        let occ = self.occupied.iter().filter(|r| r.start < end && addr < r.end).map(|r| r.end).max();
        let page = self.pages.range(addr..end).next_back().map(|(&p, _)| p + PAGE_SIZE);
        match (occ, page) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }

    fn protect(&mut self, addr: u64, len: u64, prot: Protect) -> Result<(), HostError> {
        for p in Self::each_page(addr, len) {
            self.page(p)?;
        }
        for p in Self::each_page(addr, len) {
            self.pages.get_mut(&p).unwrap().0 = Some(prot);
        }
        self.protects.push((addr, len, prot));
        Ok(())
    }

    fn decommit(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        if self.locked.range(addr..addr + len).next().is_some() {
            return Err(HostError::Other("a locked page".into()));
        }
        for p in Self::each_page(addr, len) {
            self.page(p)?;
        }
        for p in Self::each_page(addr, len) {
            *self.pages.get_mut(&p).unwrap() = (None, vec![0; PAGE_SIZE as usize]);
            // The host's `MADV_DONTNEED` drops the write-protect markers.
            if self.watched.contains(&p) {
                self.written.insert(p);
            }
        }
        Ok(())
    }

    fn release(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        if std::mem::take(&mut self.fail_release) {
            return Err(HostError::Other("munmap failed".into()));
        }
        for p in Self::each_page(addr, len) {
            self.pages.remove(&p).ok_or(HostError::Other(format!("{p:#x} unmapped")))?;
            self.watched.remove(&p);
            self.written.remove(&p);
        }
        Ok(())
    }

    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), HostError> {
        for (i, b) in data.iter().enumerate() {
            let a = addr + i as u64;
            let page = self.pages.get_mut(&(a & !(PAGE_SIZE - 1))).ok_or(HostError::Other("unmapped".into()))?;
            if !page.0.is_some_and(Protect::writable) {
                return Err(HostError::Other(format!("{a:#x} not writable")));
            }
            page.1[(a % PAGE_SIZE) as usize] = *b;
            let p = a & !(PAGE_SIZE - 1);
            if self.watched.contains(&p) {
                self.written.insert(p);
            }
        }
        Ok(())
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), HostError> {
        for (i, b) in buf.iter_mut().enumerate() {
            let a = addr + i as u64;
            let page = self.page(a)?;
            if !page.0.is_some_and(Protect::readable) {
                return Err(HostError::Other(format!("{a:#x} not readable")));
            }
            *b = page.1[(a % PAGE_SIZE) as usize];
        }
        Ok(())
    }

    fn write_watch_ready(&mut self) -> Result<(), String> {
        self.no_write_watch.clone().map_or(Ok(()), Err)
    }

    fn watch(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        if let Some(e) = self.fail_watch.take() {
            return Err(e);
        }
        for p in Self::each_page(addr, len) {
            self.page(p)?;
        }
        for p in Self::each_page(addr, len) {
            self.watched.insert(p);
            self.written.remove(&p);
        }
        Ok(())
    }

    fn rewatch(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        for p in Self::each_page(addr, len) {
            if !self.watched.contains(&p) {
                return Err(HostError::Other(format!("{p:#x} is not watched")));
            }
            self.written.remove(&p);
        }
        Ok(())
    }

    fn unwatch(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        for p in Self::each_page(addr, len) {
            self.watched.remove(&p);
            self.written.remove(&p);
        }
        Ok(())
    }

    fn written(&mut self, addr: u64, len: u64, max: u64, reset: bool, pages: &mut Vec<u64>) -> Result<(), HostError> {
        self.scans.push((addr, len, max, reset));
        if let Some(p) = Self::each_page(addr, len).find(|p| !self.watched.contains(p)) {
            // The real scan's PM_SCAN_CHECK_WPASYNC refuses it (EPERM).
            return Err(HostError::Other(format!("{p:#x} is not watched")));
        }
        let found: Vec<u64> = self
            .written
            .range(addr..addr + len)
            .copied()
            .take(if max == 0 { usize::MAX } else { max as usize })
            .collect();
        if reset {
            for p in &found {
                self.written.remove(p);
            }
        }
        pages.extend(found);
        Ok(())
    }

    /// As the real host, a lock that ignores the watch writes the pages.
    fn lock(&mut self, addr: u64, len: u64, watched: bool) -> Result<(), HostError> {
        if !watched {
            self.written.extend(Self::each_page(addr, len).filter(|p| self.watched.contains(p)));
        }
        self.locked.extend(Self::each_page(addr, len));
        if std::mem::take(&mut self.fail_lock) { Err(HostError::Denied) } else { Ok(()) }
    }

    fn unlock(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        self.locked.retain(|p| !(addr..addr + len).contains(p));
        Ok(())
    }

    /// As the real host, a locked page refuses it.
    fn discard(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        if self.locked.range(addr..addr + len).next().is_some() {
            return Err(HostError::Denied);
        }
        for p in Self::each_page(addr, len) {
            self.page(p)?;
            self.pages.get_mut(&p).unwrap().1.fill(0);
        }
        Ok(())
    }

    fn will_need(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        self.prefetched.push((addr, len));
        Ok(())
    }
}

/// Guest memory over a VA manager on the mock host, honouring its
/// protections, as guarded direct copies do over the real one.
#[derive(Debug)]
pub struct VmMemory(pub std::sync::Arc<std::sync::Mutex<crate::vm::Vm<MockHost>>>);

impl guest_mem::GuestMemory for VmMemory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), guest_mem::MemError> {
        let fault = guest_mem::MemError::Fault { addr, len: buf.len() as u64 };
        self.0.lock().unwrap().read(addr, buf).map_err(|_| fault)
    }
    fn write(&self, addr: u64, data: &[u8]) -> Result<(), guest_mem::MemError> {
        let fault = guest_mem::MemError::Fault { addr, len: data.len() as u64 };
        self.0.lock().unwrap().write(addr, data).map_err(|_| fault)
    }
}
