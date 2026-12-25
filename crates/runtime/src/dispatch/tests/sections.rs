//! D170 in the dispatcher, over the mock host and the real NT layer: the
//! view bookkeeping of `NtMapViewOfSection`, `NtUnmapViewOfSection`,
//! `NtFlushVirtualMemory` and the existing memory calls on views, every
//! map status, placement and rollback, and view lifetime. The mock host
//! records mappings but cannot share pages: sharing, protections and
//! copy-on-write on real mappings are proven by `sys::mm`'s native tests
//! and the guest conformance cases, never here.

use nt_types::abi::{BuffPtr, MemoryBasicInformation, ObjectAttributes, UnicodeString};
use nt_types::file::{access as acc, disposition, options};
use nt_types::memory::*;
use nt_types::section::{self as s, sec};

use super::*;
use crate::testing::MockSource;

struct S {
    rt: Arc<Runtime<MockHost>>,
    mem: Arc<VmMemory>,
    /// A committed read-write page for RawCalls and arguments.
    page: u64,
    dir: PathBuf,
}

impl Drop for S {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// Argument slots in the page.
const BASE: u64 = 0x400;
const SIZE: u64 = 0x408;
const OFFSET: u64 = 0x410;
const OUT: u64 = 0x418;
const IOSB: u64 = 0x420;
const OA: u64 = 0x440;
const NAME: u64 = 0x480;
const MBI: u64 = 0x600;

impl S {
    fn new(name: &str) -> S {
        let dir = std::env::temp_dir().join(format!("minwine-views-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["system32", "work"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let vm = Arc::new(Mutex::new(Vm::new(MockHost::default(), GUEST_START, GUEST_END)));
        let mem = Arc::new(VmMemory(vm.clone()));
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir.join("system32")), work: None }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let b = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let gw = Arc::new(InProcessGateway::new(b, mem.clone(), Limits::default()));
        let rt = Runtime::new_in_process(vm, gw, CallCtx { pid: 8, tid: 12 });
        let page = rt
            .with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            })
            .unwrap();
        S { rt, mem, page, dir }
    }

    fn at(&self, slot: u64) -> u64 {
        self.page + slot
    }

    fn status(&self, call: RawCall) -> NtStatus {
        self.mem.write(self.page, &call.to_bytes()).unwrap();
        match self.rt.dispatch(self.page) {
            GateResult::Return(s) => NtStatus(s),
            other => panic!("{other:?}"),
        }
    }

    fn read(&self, slot: u64) -> u64 {
        self.mem.read_u64(self.at(slot)).unwrap()
    }

    fn handle(&self, call: RawCall) -> (NtStatus, Handle) {
        self.mem.write_u64(self.at(OUT), 0).unwrap();
        let st = self.status(call);
        (st, Handle(self.read(OUT)))
    }

    /// An OBJECT_ATTRIBUTES for `path` at OA.
    fn name(&self, path: &str) -> u64 {
        let units: Vec<u8> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let (o, n) = (self.at(OA), self.at(NAME));
        self.mem.write_pod(GuestPtr::new(o), &ObjectAttributes::new(n, 0x40)).unwrap();
        let (len, text) = (units.len() as u16, n + 16);
        let us = UnicodeString { length: len, maximum_length: len, buffer: BuffPtr::new(text) };
        self.mem.write_pod(GuestPtr::new(n), &us).unwrap();
        self.mem.write(text, &units).unwrap();
        o
    }

    fn file(&self, name: &str, data: &[u8], access: u32) -> Handle {
        std::fs::write(self.dir.join("work").join(name), data).unwrap();
        let o = self.name(&format!(r"\??\C:\work\{name}"));
        let c = RawCall::new(
            Sysno::NtCreateFile,
            &[
                self.at(OUT),
                (access | acc::SYNCHRONIZE) as u64,
                o,
                self.at(IOSB),
                0,
                0,
                7,
                disposition::FILE_OPEN as u64,
                options::FILE_SYNCHRONOUS_IO_NONALERT as u64,
                0,
                0,
            ],
        );
        let (st, h) = self.handle(c);
        assert_eq!(st, NtStatus::SUCCESS);
        h
    }

    fn section(&self, size: u64, prot: u32, file: Handle) -> Handle {
        self.mem.write_u64(self.at(SIZE), size).unwrap();
        let size_ptr = if size == 0 { 0 } else { self.at(SIZE) };
        let c = RawCall::new(
            Sysno::NtCreateSection,
            &[self.at(OUT), s::ALL_ACCESS as u64, 0, size_ptr, prot as u64, sec::COMMIT as u64, file.0],
        );
        let (st, h) = self.handle(c);
        assert_eq!(st, NtStatus::SUCCESS);
        h
    }

    #[allow(clippy::too_many_arguments)]
    fn map_raw(
        &self,
        h: Handle,
        base: u64,
        zero_bits: u64,
        offset: Option<u64>,
        size: u64,
        inherit: u64,
        alloc: u32,
        prot: u32,
    ) -> NtStatus {
        self.mem.write_u64(self.at(BASE), base).unwrap();
        self.mem.write_u64(self.at(SIZE), size).unwrap();
        let off = match offset {
            Some(o) => {
                self.mem.write_u64(self.at(OFFSET), o).unwrap();
                self.at(OFFSET)
            }
            None => 0,
        };
        let args = [h.0, u64::MAX, self.at(BASE), zero_bits, 0, off, self.at(SIZE), inherit, alloc as u64, prot as u64];
        self.status(RawCall::new(Sysno::NtMapViewOfSection, &args))
    }

    fn map(&self, h: Handle, base: u64, size: u64, prot: u32) -> NtStatus {
        self.map_raw(h, base, 0, None, size, 1, 0, prot)
    }

    fn unmap(&self, addr: u64) -> NtStatus {
        self.status(RawCall::new(Sysno::NtUnmapViewOfSection, &[u64::MAX, addr]))
    }

    fn flush(&self, base: u64, size: u64) -> NtStatus {
        self.mem.write_u64(self.at(BASE), base).unwrap();
        self.mem.write_u64(self.at(SIZE), size).unwrap();
        self.status(RawCall::new(Sysno::NtFlushVirtualMemory, &[u64::MAX, self.at(BASE), self.at(SIZE), self.at(IOSB)]))
    }

    fn protect(&self, base: u64, size: u64, prot: u32) -> NtStatus {
        self.mem.write_u64(self.at(BASE), base).unwrap();
        self.mem.write_u64(self.at(SIZE), size).unwrap();
        let a = [u64::MAX, self.at(BASE), self.at(SIZE), prot as u64, self.at(OUT)];
        self.status(RawCall::new(Sysno::NtProtectVirtualMemory, &a))
    }

    fn alloc(&self, base: u64, size: u64, ty: u32, prot: u32) -> NtStatus {
        self.mem.write_u64(self.at(BASE), base).unwrap();
        self.mem.write_u64(self.at(SIZE), size).unwrap();
        let a = [u64::MAX, self.at(BASE), 0, self.at(SIZE), ty as u64, prot as u64];
        self.status(RawCall::new(Sysno::NtAllocateVirtualMemory, &a))
    }

    fn free(&self, base: u64, size: u64, ty: u32) -> NtStatus {
        self.mem.write_u64(self.at(BASE), base).unwrap();
        self.mem.write_u64(self.at(SIZE), size).unwrap();
        self.status(RawCall::new(Sysno::NtFreeVirtualMemory, &[u64::MAX, self.at(BASE), self.at(SIZE), ty as u64]))
    }

    /// (AllocationBase, AllocationProtect, RegionSize, State, Protect, Type)
    /// of `addr`.
    fn query(&self, addr: u64) -> (u64, u32, u64, u32, u32, u32) {
        let c = RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, addr, 0, self.at(MBI), 48, 0]);
        assert_eq!(self.status(c), NtStatus::SUCCESS);
        let i = self.mem.read_pod(GuestPtr::<MemoryBasicInformation>::new(self.at(MBI))).unwrap();
        (i.allocation_base, i.allocation_protect, i.region_size, i.state, i.protect, i.type_)
    }

    fn views(&self) -> usize {
        self.rt.with_vm(|vm| vm.regions().filter(|r| vm.view_at(r.start).is_some()).count())
    }

    fn close(&self, h: Handle) -> NtStatus {
        self.status(RawCall::new(Sysno::NtClose, &[h.0]))
    }
}

#[test]
fn views_are_mapped_regions_of_their_own() {
    let t = S::new("map");
    let f = t.file("a", &[1u8; 0x2345], acc::GENERIC_READ | acc::GENERIC_WRITE);
    let h = t.section(0, PAGE_READWRITE, f);
    assert_eq!(t.map(h, 0, 0, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, size) = (t.read(BASE), t.read(SIZE));
    assert_eq!(size, 0x3000, "size 0: the section rounded up to a page");
    assert!(base.is_multiple_of(0x1_0000));
    // VirtualQuery: MEM_MAPPED, committed, its own allocation.
    assert_eq!(t.query(base + 0x1234), (base, PAGE_READWRITE, 0x3000 - 0x1000, MEM_COMMIT, PAGE_READWRITE, MEM_MAPPED));
    // The host mapped the section's backing, shared, from offset 0.
    let host = t.rt.with_vm(|vm| vm.host().views.clone());
    assert_eq!(host.len(), 1);
    let (addr, len, prot, _, off, shared) = host[0];
    assert_eq!((addr, len, prot, off, shared), (base, 0x3000, Protect::ReadWrite, 0, true));
    // A second, copy-on-write view at an offset, with an explicit size.
    assert_eq!(
        t.map_raw(h, 0, 0, Some(0x1_0000), 0, 1, 0, PAGE_WRITECOPY),
        NtStatus::INVALID_VIEW_SIZE,
        "offset past the section"
    );
    let big = t.section(0x2_1000, PAGE_READWRITE, Handle::NULL);
    assert_eq!(t.map_raw(big, 0, 0, Some(0x1_0000), 0x1001, 2, MEM_TOP_DOWN, PAGE_WRITECOPY), NtStatus::SUCCESS);
    let cow = t.read(BASE);
    assert_eq!((t.read(SIZE), t.read(OFFSET)), (0x2000, 0x1_0000));
    assert_eq!(t.query(cow), (cow, PAGE_WRITECOPY, 0x2000, MEM_COMMIT, PAGE_WRITECOPY, MEM_MAPPED));
    let last = *t.rt.with_vm(|vm| vm.host().views.clone()).last().unwrap();
    assert_eq!((last.4, last.5), (0x1_0000, false), "MAP_PRIVATE from the offset");
    // At a requested base.
    let want = 0x7000_0000;
    assert_eq!(t.map(big, want, 0x1000, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!(t.read(BASE), want);
    assert_eq!(t.map(big, want, 0x1000, PAGE_READONLY), NtStatus::CONFLICTING_ADDRESSES, "never replaced");
    assert_eq!(t.map(big, want - 0x1_0000, 0x1_1000, PAGE_READONLY), NtStatus::CONFLICTING_ADDRESSES, "overlaps it");
    assert_eq!(t.views(), 3);
    // Unmap by any address inside; the whole view goes.
    assert_eq!(t.unmap(base + 0x2fff), NtStatus::SUCCESS);
    assert_eq!(t.query(base).3, MEM_FREE);
    assert_eq!(t.unmap(base), NtStatus::NOT_MAPPED_VIEW, "already gone");
    for x in [cow, want] {
        assert_eq!(t.unmap(x), NtStatus::SUCCESS);
    }
    assert_eq!(t.views(), 0);
    assert!(t.rt.with_vm(|vm| vm.host().pages.range(want..want + 0x1000).next().is_none()), "host mapping gone");
}

#[test]
fn every_map_status() {
    let t = S::new("map-statuses");
    let p = t.section(0x3000, PAGE_READWRITE, Handle::NULL);
    let m = |base, zero_bits, offset: Option<u64>, size, inherit, alloc, prot| {
        t.map_raw(p, base, zero_bits, offset, size, inherit, alloc, prot)
    };
    let st = |c: RawCall| t.status(c);
    // 1. The process.
    let args = |process: u64| {
        RawCall::new(Sysno::NtMapViewOfSection, &[p.0, process, t.at(BASE), 0, 0, 0, t.at(SIZE), 1, 0, 2])
    };
    t.mem.write_u64(t.at(BASE), 0).unwrap();
    for process in [0, 4, u64::MAX - 1] {
        assert_eq!(st(args(process)), NtStatus::INVALID_HANDLE, "process {process:#x}");
    }
    // 2. The section handle.
    assert_eq!(t.map(Handle(0x4000), 0, 0, PAGE_READONLY), NtStatus::INVALID_HANDLE);
    assert_eq!(t.map(Handle::NULL, 0, 0, PAGE_READONLY), NtStatus::INVALID_HANDLE);
    assert_eq!(t.map(Handle::CURRENT_THREAD, 0, 0, PAGE_READONLY), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.map(Handle::STD_OUTPUT, 0, 0, PAGE_READONLY), NtStatus::OBJECT_TYPE_MISMATCH);
    // 3 to 7.
    assert_eq!(m(0, 0, None, 0, 0, 0, PAGE_READONLY), NtStatus::INVALID_PARAMETER);
    assert_eq!(m(0, 0, None, 0, 1, MEM_LARGE_PAGES, PAGE_READONLY), NtStatus::INVALID_PARAMETER);
    assert_eq!(m(0, 0, None, 0, 1, MEM_RESERVE, PAGE_READONLY), NtStatus::INVALID_PARAMETER);
    assert_eq!(m(0, 0, None, 0, 1, 0, PAGE_NOACCESS), NtStatus::SUCCESS);
    assert_eq!(t.unmap(t.read(BASE)), NtStatus::SUCCESS);
    // 8. Zero bits.
    for zero_bits in [22, 25, 32] {
        assert_eq!(m(0, zero_bits, None, 0, 1, 0, PAGE_READONLY), NtStatus::INVALID_PARAMETER);
    }
    // 9. Alignment.
    assert_eq!(m(0, 0, Some(0x1000), 0, 1, 0, PAGE_READONLY), NtStatus::MAPPED_ALIGNMENT, "offset");
    assert_eq!(m(0x7000_1000, 0, None, 0, 1, 0, PAGE_READONLY), NtStatus::MAPPED_ALIGNMENT, "base");
    // 10. The guest range.
    assert_eq!(m(GUEST_END, 0, None, 0, 1, 0, PAGE_READONLY), NtStatus::INVALID_PARAMETER);
    assert_eq!(
        m(GUEST_END - 0x1_0000, 0, None, 0x2_0000, 1, 0, PAGE_READWRITE),
        NtStatus::INVALID_VIEW_SIZE,
        "size first"
    );
    let big = t.section(0x2_0000, PAGE_READWRITE, Handle::NULL);
    assert_eq!(
        t.map_raw(big, GUEST_END - 0x1_0000, 0, None, 0, 1, 0, PAGE_READONLY),
        NtStatus::INVALID_PARAMETER,
        "end past the range"
    );
    // 11. Sizes.
    assert_eq!(m(0, 0, Some(0x1_0000), 0, 1, 0, PAGE_READONLY), NtStatus::INVALID_VIEW_SIZE, "offset at the end");
    assert_eq!(m(0, 0, None, 0x3001, 1, 0, PAGE_READONLY), NtStatus::INVALID_VIEW_SIZE, "past the section");
    assert_eq!(m(0, 0, None, u64::MAX, 1, 0, PAGE_READONLY), NtStatus::INVALID_PARAMETER, "huge size");
    // 12. Placement and the zero-bits limit, undone.
    assert_eq!(m(0x100_0000_0000, 1, None, 0, 1, 0, PAGE_READONLY), NtStatus::NO_MEMORY);
    assert_eq!(t.query(0x100_0000_0000).3, MEM_FREE, "the view placed above the limit is gone");
    assert_eq!(m(0, 1, None, 0, 1, 0, PAGE_READONLY), NtStatus::SUCCESS, "below the limit");
    assert!(t.read(BASE) + t.read(SIZE) - 1 <= 0x7FFF_FFFF);
    assert_eq!(t.unmap(t.read(BASE)), NtStatus::SUCCESS);
    // 13. Host failures change nothing.
    let before = t.rt.with_vm(|vm| vm.regions().count());
    t.rt.with_vm(|vm| vm.host_mut_for_tests().fail_map = Some(crate::vm::HostError::Denied));
    assert_eq!(m(0, 0, None, 0, 1, 0, PAGE_READONLY), NtStatus::ACCESS_DENIED);
    t.rt.with_vm(|vm| vm.host_mut_for_tests().fail_map = Some(crate::vm::HostError::Other("ENOMEM".into())));
    assert_eq!(m(0, 0, None, 0, 1, 0, PAGE_READONLY), NtStatus::NO_MEMORY);
    assert_eq!(t.rt.with_vm(|vm| vm.regions().count()), before, "a failed host map changes nothing");
    // The base, size and offset outputs keep the caller's values on failure.
    assert_eq!((t.read(BASE), t.read(SIZE)), (0, 0));
}

#[test]
fn a_faulting_output_maps_nothing() {
    let t = S::new("map-probe");
    let p = t.section(0x1000, PAGE_READWRITE, Handle::NULL);
    // In/out values in a read-only page: decode reads them, the probe
    // cannot write them back.
    let ro =
        t.rt.with_vm(|vm| {
            let r = vm.reserve(None, 0x1000, MemType::Private, Protect::ReadWrite)?;
            vm.commit(r, 0x1000, Protect::ReadWrite)?;
            vm.write(r + 8, &0u64.to_le_bytes())?;
            vm.protect(r, 0x1000, Protect::ReadOnly).map(|_| r)
        })
        .unwrap();
    let args = [p.0, u64::MAX, ro, 0, 0, 0, ro + 8, 1, 0, PAGE_READWRITE as u64];
    assert_eq!(t.status(RawCall::new(Sysno::NtMapViewOfSection, &args)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.views(), 0);
    assert!(t.rt.with_vm(|vm| vm.host().views.is_empty()), "the host never mapped");
    // A read-only SectionOffset alone also fails first.
    let args = [p.0, u64::MAX, t.at(BASE), 0, 0, ro, t.at(SIZE), 1, 0, PAGE_READWRITE as u64];
    t.mem.write_u64(t.at(BASE), 0).unwrap();
    t.mem.write_u64(t.at(SIZE), 0).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::NtMapViewOfSection, &args)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.views(), 0);
}

#[test]
fn rollback_removes_exactly_its_own_view() {
    let t = S::new("map-rollback");
    let p = t.section(0x1000, PAGE_READWRITE, Handle::NULL);
    assert_eq!(t.map(p, 0x7000_0000, 0, PAGE_READWRITE), NtStatus::SUCCESS);
    let first = t.rt.with_vm(|vm| vm.view_at(0x7000_0000).unwrap().2.id);
    // The view is unmapped and another one takes its place: a late
    // rollback of the first must not remove the second.
    assert_eq!(t.unmap(0x7000_0000), NtStatus::SUCCESS);
    assert_eq!(t.map(p, 0x7000_0000, 0, PAGE_READWRITE), NtStatus::SUCCESS);
    let second = t.rt.with_vm(|vm| vm.view_at(0x7000_0000).unwrap().2.id);
    assert_ne!(first, second);
    assert!(t.rt.with_vm(|vm| vm.unmap_view(0x7000_0000, Some(first))).is_err());
    assert_eq!(t.views(), 1);
    assert!(t.rt.with_vm(|vm| vm.unmap_view(0x7000_0000, Some(second))).is_ok());
    assert_eq!(t.views(), 0);
}

#[test]
fn unmap_and_flush_statuses() {
    let t = S::new("unmap-flush");
    let f = t.file("a", &[2u8; 0x5000], acc::GENERIC_READ | acc::GENERIC_WRITE);
    let h = t.section(0, PAGE_READWRITE, f);
    assert_eq!(t.map(h, 0, 0, PAGE_READWRITE), NtStatus::SUCCESS);
    let v = t.read(BASE);
    // Server 2025 K1: base rounded, input size preserved, Information 0.
    t.mem.write(t.at(IOSB), &[0xFF; 16]).unwrap();
    assert_eq!(t.flush(v + 0x1234, 0x10), NtStatus::SUCCESS);
    assert_eq!((t.read(BASE), t.read(SIZE)), (v + 0x1000, 0x10));
    assert_eq!((t.read(IOSB) as u32, t.read(IOSB + 8)), (0, 0));
    assert_eq!(t.flush(v + 0x1234, 0), NtStatus::SUCCESS, "0: to the end of the view");
    assert_eq!((t.read(BASE), t.read(SIZE)), (v + 0x1000, 0));
    assert_eq!(t.flush(v, 0x10_0000), NtStatus::NOT_MAPPED_VIEW, "range must fit one view");
    assert_eq!((t.read(BASE), t.read(SIZE)), (v, 0x10_0000));
    assert_eq!(t.flush(v, u64::MAX), NtStatus::NOT_MAPPED_VIEW);
    assert_eq!(t.read(SIZE), u64::MAX);
    // K3: Server 2025's observed huge-size/private-memory error.
    assert_eq!(t.flush(t.page, u64::MAX), NtStatus::INVALID_PARAMETER);
    assert_eq!((t.read(IOSB) as u32, t.read(IOSB + 8)), (NtStatus::INVALID_PARAMETER.to_raw(), 0));
    // A copy-on-write view and a pagefile view have nothing to write.
    let p = t.section(0x1000, PAGE_READWRITE, Handle::NULL);
    assert_eq!(t.map(p, 0, 0, PAGE_WRITECOPY), NtStatus::SUCCESS);
    let cow = t.read(BASE);
    assert_eq!(t.flush(cow, 0), NtStatus::NOT_MAPPED_DATA, "pagefile view");
    // Private, free and out-of-range memory.
    assert_eq!(t.flush(t.page, 0), NtStatus::NOT_MAPPED_VIEW, "private");
    assert_eq!(t.flush(0x3000_0000_0000, 0), NtStatus::NOT_MAPPED_VIEW, "free");
    assert_eq!(t.flush(0, 0), NtStatus::NOT_MAPPED_VIEW, "NULL");
    for out in [0x1000, GUEST_END, u64::MAX] {
        assert_eq!(t.flush(out, 0), NtStatus::INVALID_PARAMETER, "{out:#x}");
    }
    let c = RawCall::new(Sysno::NtFlushVirtualMemory, &[0, t.at(BASE), t.at(SIZE), t.at(IOSB)]);
    assert_eq!(t.status(c), NtStatus::INVALID_HANDLE);
    // An image region flushes nothing, successfully, and cannot be unmapped.
    let image = t.rt.with_vm(|vm| vm.reserve(Some(0x6000_0000), 0x2000, MemType::Image, Protect::ReadOnly)).unwrap();
    t.rt.with_vm(|vm| vm.commit(image, 0x2000, Protect::ReadOnly)).unwrap();
    assert_eq!(t.flush(image, 0), NtStatus::NOT_MAPPED_DATA);
    assert_eq!(t.unmap(image), NtStatus::NOT_SUPPORTED);
    // Unmap errors.
    for not_view in [t.page, 0, 0x3000_0000_0000, GUEST_END, u64::MAX] {
        assert_eq!(t.unmap(not_view), NtStatus::NOT_MAPPED_VIEW, "{not_view:#x}");
    }
    assert_eq!(t.status(RawCall::new(Sysno::NtUnmapViewOfSection, &[4, v])), NtStatus::INVALID_HANDLE);
    // A failed host unmap keeps the region: its range is never reused.
    t.rt.with_vm(|vm| vm.host_mut_for_tests().fail_release = true);
    assert_eq!(t.unmap(v), NtStatus::NO_MEMORY);
    assert_eq!(t.query(v).5, MEM_MAPPED, "still reserved");
    assert_eq!(t.unmap(v), NtStatus::SUCCESS);
    assert_eq!(t.unmap(cow), NtStatus::SUCCESS);
}

#[test]
fn exact_bounds_commit_size_and_separate_flush_views() {
    let t = S::new("exact-bounds");
    let f = t.file("unaligned", &[0; 0x20800], acc::GENERIC_READ | acc::GENERIC_WRITE);
    let h = t.section(0, PAGE_READWRITE, f);
    assert_eq!(t.map(h, 0, 0x21000, PAGE_READWRITE), NtStatus::INVALID_VIEW_SIZE);
    assert_eq!(t.map(h, 0, 0x20800, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.read(SIZE), 0x21000);
    assert_eq!(t.unmap(t.read(BASE)), NtStatus::SUCCESS);
    assert_eq!(t.map_raw(h, 0, 0, Some(0x20000), 0x1000, 1, 0, PAGE_READONLY), NtStatus::INVALID_VIEW_SIZE);
    assert_eq!(t.map_raw(h, 0, 0, Some(0x20000), 0, 1, 0, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!(t.read(SIZE), 0x1000);
    assert_eq!(t.unmap(t.read(BASE)), NtStatus::SUCCESS);
    t.mem.write_u64(t.at(BASE), 0).unwrap();
    t.mem.write_u64(t.at(SIZE), 0).unwrap();
    let args = [h.0, u64::MAX, t.at(BASE), 0, 0x22000, 0, t.at(SIZE), 1, 0, PAGE_READWRITE as u64];
    assert_eq!(t.status(RawCall::new(Sysno::NtMapViewOfSection, &args)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.views(), 0, "oversized CommitSize must not install a view");
    // Adjacent views of the same file are separate flush domains (format 2 group 25).
    assert_eq!(t.map(h, 0x7000_0000, 0x10000, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.map_raw(h, 0x7001_0000, 0, Some(0x10000), 0x10000, 1, 0, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.flush(0x7000_F800, 0x1000), NtStatus::NOT_MAPPED_VIEW);
    assert_eq!((t.read(BASE), t.read(SIZE)), (0x7000_F000, 0x1000));
    assert_eq!((t.read(IOSB) as u32, t.read(IOSB + 8)), (NtStatus::NOT_MAPPED_VIEW.to_raw(), 0));
    assert_eq!(t.flush(0x7000_F800, 0), NtStatus::SUCCESS);
    assert_eq!(t.map(h, 0, 0x1000, PAGE_NOACCESS), NtStatus::SUCCESS);
    let na = t.read(BASE);
    assert_eq!(t.protect(na, 0x1000, PAGE_READONLY), NtStatus::SECTION_PROTECTION);
    assert_eq!(t.read(OUT) as u32, PAGE_NOACCESS, "observed Win32 failure output; NT status is a subset choice");
    // Failure output still goes through GuestMemory; a bad pointer is an
    // access violation, never a direct write or a changed view.
    let args = [u64::MAX, t.at(BASE), t.at(SIZE), PAGE_READONLY as u64, GUEST_END];
    assert_eq!(t.status(RawCall::new(Sysno::NtProtectVirtualMemory, &args)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.query(na).4, PAGE_NOACCESS);
    assert_eq!(t.protect(na, 0x1000, PAGE_NOACCESS), NtStatus::SUCCESS);
}

#[test]
fn memory_calls_on_views_respect_the_maximum() {
    let t = S::new("views-protect");
    let p = t.section(0x3000, PAGE_EXECUTE_READWRITE, Handle::NULL);
    assert_eq!(t.map(p, 0, 0, PAGE_READWRITE), NtStatus::SUCCESS);
    let rw = t.read(BASE);
    assert_eq!(t.protect(rw + 0x1000, 0x1000, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!(t.read(OUT) as u32, PAGE_READWRITE, "the old protection");
    assert_eq!(
        t.query(rw),
        (rw, PAGE_READWRITE, 0x1000, MEM_COMMIT, PAGE_READWRITE, MEM_MAPPED),
        "runs per protection"
    );
    assert_eq!(t.query(rw + 0x1000).2, 0x1000);
    assert_eq!(t.protect(rw, 0x1000, PAGE_NOACCESS), NtStatus::SUCCESS);
    assert_eq!(t.protect(rw, 0x1000, PAGE_READWRITE), NtStatus::SUCCESS, "back up to the maximum");
    assert_eq!(t.protect(rw, 0x1000, PAGE_EXECUTE_READ), NtStatus::SECTION_PROTECTION, "beyond the view's maximum");
    assert_eq!(t.protect(rw, 0x1000, PAGE_WRITECOPY), NtStatus::NOT_SUPPORTED, "shared pages cannot become private");
    assert_eq!(t.protect(rw, 0x1000, PAGE_GUARD | PAGE_READONLY), NtStatus::INVALID_PAGE_PROTECTION);
    // A copy-on-write view.
    assert_eq!(t.map(p, 0, 0, PAGE_EXECUTE_WRITECOPY), NtStatus::SUCCESS);
    let cow = t.read(BASE);
    assert_eq!(t.protect(cow, 0x1000, PAGE_READWRITE), NtStatus::SECTION_PROTECTION);
    assert_eq!(t.protect(cow, 0x1000, PAGE_EXECUTE_READ), NtStatus::SUCCESS);
    assert_eq!(t.protect(cow, 0x1000, PAGE_WRITECOPY), NtStatus::SUCCESS);
    // A read-only view.
    assert_eq!(t.map(p, 0, 0x1000, PAGE_READONLY), NtStatus::SUCCESS);
    let ro = t.read(BASE);
    assert_eq!(t.protect(ro, 0x1000, PAGE_READWRITE), NtStatus::SECTION_PROTECTION);
    assert_eq!(t.protect(ro, 0x1000, PAGE_EXECUTE), NtStatus::SECTION_PROTECTION);
    // Free and decommit refuse views; MEM_COMMIT within the maximum is a
    // protection change; MEM_RESERVE conflicts.
    assert_eq!(t.free(rw, 0, MEM_RELEASE), NtStatus::UNABLE_TO_DELETE_SECTION);
    assert_eq!(t.free(rw + 0x1000, 0, MEM_RELEASE), NtStatus::FREE_VM_NOT_AT_BASE);
    assert_eq!(t.free(rw, 0x1000, MEM_DECOMMIT), NtStatus::UNABLE_TO_DELETE_SECTION);
    assert_eq!(t.alloc(ro, 0x1000, MEM_COMMIT, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!(t.alloc(ro, 0x1000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SECTION_PROTECTION);
    assert_eq!(t.alloc(rw, 0x1000, MEM_RESERVE, PAGE_READWRITE), NtStatus::CONFLICTING_ADDRESSES);
    assert_eq!(t.query(rw).5, MEM_MAPPED);
    for v in [rw, cow, ro] {
        assert_eq!(t.unmap(v), NtStatus::SUCCESS);
    }
}

#[test]
fn a_view_outlives_its_handles() {
    let t = S::new("views-lifetime");
    let f = t.file("a", &[3u8; 0x2000], acc::GENERIC_READ | acc::GENERIC_WRITE);
    let h = t.section(0, PAGE_READONLY, f);
    assert_eq!(t.map(h, 0, 0, PAGE_READONLY), NtStatus::SUCCESS);
    let v = t.read(BASE);
    let held = t.rt.with_vm(|vm| vm.view_at(v).unwrap().2.source.clone());
    let MockSource { held: Some(backing), .. } = held else { panic!("the view holds the backing") };
    // Close the creating file handle and the section handle.
    assert_eq!(t.close(f), NtStatus::SUCCESS);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.query(v).5, MEM_MAPPED, "the view is still there");
    assert_eq!(t.map(h, 0, 0, PAGE_READONLY), NtStatus::INVALID_HANDLE, "the handle is gone");
    // The view alone still marks the file as mapped: truncation fails.
    let f2 = t.file_reopen("a");
    let eof = |size: u64| {
        t.mem.write_u64(t.at(SIZE), size).unwrap();
        t.status(RawCall::new(Sysno::NtSetInformationFile, &[f2.0, t.at(IOSB), t.at(SIZE), 8, 20]))
    };
    assert_eq!(eof(0), NtStatus::USER_MAPPED_FILE);
    drop(backing);
    assert_eq!(t.unmap(v), NtStatus::SUCCESS);
    assert_eq!(eof(0), NtStatus::SUCCESS, "unmapped: the file can shrink");
}

impl S {
    fn file_reopen(&self, name: &str) -> Handle {
        let o = self.name(&format!(r"\??\C:\work\{name}"));
        let access = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
        let c = RawCall::new(
            Sysno::NtCreateFile,
            &[
                self.at(OUT),
                access as u64,
                o,
                self.at(IOSB),
                0,
                0,
                7,
                disposition::FILE_OPEN as u64,
                options::FILE_SYNCHRONOUS_IO_NONALERT as u64,
                0,
                0,
            ],
        );
        let (st, h) = self.handle(c);
        assert_eq!(st, NtStatus::SUCCESS);
        h
    }
}

// ------------------------------------------------------------ image views (D445)

/// A minimal image: headers 0x200 bytes, `.text` (RX) at 0x1000, `.data`
/// (RW, 0x1800 bytes) at 0x2000, SizeOfImage 0x4000; PE32 when `pe32`.
fn tiny_image(machine: u16, pe32: bool, base: u64, characteristics: u16) -> Vec<u8> {
    let mut f = vec![0u8; 0x600];
    let p16 = |f: &mut Vec<u8>, o: usize, v: u16| f[o..o + 2].copy_from_slice(&v.to_le_bytes());
    let p32 = |f: &mut Vec<u8>, o: usize, v: u32| f[o..o + 4].copy_from_slice(&v.to_le_bytes());
    f[0..2].copy_from_slice(b"MZ");
    p32(&mut f, 0x3C, 0x40);
    f[0x40..0x44].copy_from_slice(b"PE\0\0");
    let opt_size = if pe32 { 224 } else { 240 };
    p16(&mut f, 0x44, machine);
    p16(&mut f, 0x46, 2);
    p16(&mut f, 0x54, opt_size as u16);
    p16(&mut f, 0x56, characteristics);
    let o = 0x58;
    p16(&mut f, o, if pe32 { 0x10b } else { 0x20b });
    p32(&mut f, o + 16, 0x1000);
    if pe32 {
        p32(&mut f, o + 28, base as u32);
    } else {
        f[o + 24..o + 32].copy_from_slice(&base.to_le_bytes());
    }
    p32(&mut f, o + 32, 0x1000);
    p32(&mut f, o + 36, 0x200);
    p32(&mut f, o + 56, 0x4000);
    p32(&mut f, o + 60, 0x200);
    p32(&mut f, o + if pe32 { 92 } else { 108 }, 16);
    let t = o + opt_size;
    for (i, (name, rva, vsize, raw, chars)) in [
        (b".text\0\0\0", 0x1000u32, 0x10u32, 0x200u32, 0x6000_0020u32),
        (b".data\0\0\0", 0x2000, 0x1800, 0x400, 0xC000_0040),
    ]
    .into_iter()
    .enumerate()
    {
        let h = t + 40 * i;
        f[h..h + 8].copy_from_slice(name);
        p32(&mut f, h + 8, vsize);
        p32(&mut f, h + 12, rva);
        p32(&mut f, h + 16, 0x200);
        p32(&mut f, h + 20, raw);
        p32(&mut f, h + 36, chars);
    }
    f
}

impl S {
    fn image_section(&self, file: Handle) -> Handle {
        let c = RawCall::new(
            Sysno::NtCreateSection,
            &[self.at(OUT), s::ALL_ACCESS as u64, 0, 0, PAGE_READONLY as u64, sec::IMAGE as u64, file.0],
        );
        let (st, h) = self.handle(c);
        assert_eq!(st, NtStatus::SUCCESS);
        h
    }
}

#[test]
fn image_views_are_laid_out_at_their_base_page_by_page() {
    let t = S::new("image");
    let base = 0x1_8000_0000;
    let f = t.file("a.dll", &tiny_image(0x8664, false, base, 0x2022), acc::GENERIC_READ);
    let h = t.image_section(f);
    // The size asked is not used: the whole image is mapped.
    assert_eq!(t.map(h, 0, 0x1000, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!((t.read(BASE), t.read(SIZE)), (base, 0x4000));
    // VirtualQuery: MEM_IMAGE, PAGE_EXECUTE_WRITECOPY allocations, each
    // section's protection.
    assert_eq!(t.query(base), (base, PAGE_EXECUTE_WRITECOPY, 0x1000, MEM_COMMIT, PAGE_READONLY, MEM_IMAGE));
    assert_eq!(
        t.query(base + 0x1000),
        (base, PAGE_EXECUTE_WRITECOPY, 0x1000, MEM_COMMIT, PAGE_EXECUTE_READ, MEM_IMAGE)
    );
    assert_eq!(t.query(base + 0x2800), (base, PAGE_EXECUTE_WRITECOPY, 0x2000, MEM_COMMIT, PAGE_WRITECOPY, MEM_IMAGE));
    // One copy-on-write host mapping of the laid-out image, then the
    // protections.
    let host = t.rt.with_vm(|vm| vm.host().views.clone());
    let (addr, len, prot, _, off, shared) = host[0];
    assert_eq!((addr, len, prot, off, shared), (base, 0x4000, Protect::ReadOnly, 0, false));
    let protects = t.rt.with_vm(|vm| vm.host().protects.clone());
    assert!(protects.contains(&(base + 0x1000, 0x1000, Protect::ExecuteRead)));
    assert!(protects.contains(&(base + 0x2000, 0x2000, Protect::WriteCopy)));
    // The base is taken: elsewhere, unrelocated, STATUS_IMAGE_NOT_AT_BASE.
    assert_eq!(t.map(h, 0, 0, PAGE_READONLY), NtStatus::IMAGE_NOT_AT_BASE);
    let second = t.read(BASE);
    assert_ne!(second, base);
    assert_eq!(t.query(second + 0x1000).4, PAGE_EXECUTE_READ);
    // At a requested base.
    assert_eq!(t.map(h, 0x7000_0000, 0, PAGE_READONLY), NtStatus::IMAGE_NOT_AT_BASE);
    assert_eq!(t.read(BASE), 0x7000_0000);
    // Offsets: only 0.
    assert_eq!(t.map_raw(h, 0, 0, Some(0x1_0000), 0, 1, 0, PAGE_READONLY), NtStatus::INVALID_VIEW_SIZE);
    // The memory calls treat an image view as a module.
    assert_eq!(t.protect(second + 0x1000, 0x1000, PAGE_EXECUTE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.free(second, 0, MEM_RELEASE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.flush(second, 0), NtStatus::NOT_MAPPED_DATA);
    // Unmapped like any view, by any address inside it.
    assert_eq!(t.views(), 3);
    for v in [base + 0x3fff, second, 0x7000_0000] {
        assert_eq!(t.unmap(v), NtStatus::SUCCESS);
    }
    assert_eq!(t.query(base).3, MEM_FREE);
    // A module the loader mapped is not a view.
    let module = t.rt.with_vm(|vm| vm.reserve(None, 0x1_0000, MemType::Image, Protect::ReadOnly)).unwrap();
    assert_eq!(t.unmap(module), NtStatus::NOT_SUPPORTED);
}

#[test]
fn image_views_of_other_machines_and_stripped_images() {
    let t = S::new("image-kinds");
    let x86 = t.file("x86.dll", &tiny_image(0x14c, true, 0x1000_0000, 0x2102), acc::GENERIC_READ);
    let h = t.image_section(x86);
    assert_eq!(t.map(h, 0, 0, PAGE_READONLY), NtStatus::IMAGE_MACHINE_TYPE_MISMATCH, "mapped, with the warning");
    assert_eq!(t.read(BASE), 0x1000_0000);
    assert_eq!(t.query(0x1000_1000).5, MEM_IMAGE);
    // Relocations stripped: its base or nothing.
    let stripped = t.file("s.exe", &tiny_image(0x8664, false, 0x1_4000_0000, 0x0023), acc::GENERIC_READ);
    let h = t.image_section(stripped);
    assert_eq!(t.map(h, 0, 0, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!(t.read(BASE), 0x1_4000_0000);
    assert_eq!(t.map(h, 0, 0, PAGE_READONLY), NtStatus::CONFLICTING_ADDRESSES);
    assert_eq!(t.map(h, 0x7000_0000, 0, PAGE_READONLY), NtStatus::CONFLICTING_ADDRESSES);
    assert_eq!(t.views(), 2);
}

/// D1167: the ranges Vulkan's mapped memory takes in a 32-bit process.
#[test]
fn mapped_device_memory_is_an_allocation_below_the_limit() {
    use vulkan::low_memory::Space;
    let t = S::new("device-memory");
    t.rt.with_vm(|vm| vm.set_limit32(0x7FFF_0000));
    let space = crate::vulkan::x86::ProcessSpace(&*t.rt);
    assert_eq!((space.limit(), space.granularity()), (0x7FFF_0000, 0x1_0000));
    let base = space.take(0x3000).unwrap();
    assert!(base + 0x3000 <= 0x7FFF_0000 && base.is_multiple_of(0x1_0000));
    assert_eq!(t.query(base + 0x1000), (base, PAGE_READWRITE, 0x2000, MEM_COMMIT, PAGE_READWRITE, MEM_MAPPED));
    // The program neither frees it nor places anything over it.
    assert_eq!(t.free(base, 0, MEM_RELEASE), NtStatus::UNABLE_TO_DELETE_SECTION);
    assert_eq!(t.unmap(base), NtStatus::NOT_MAPPED_VIEW);
    assert_eq!(t.alloc(base, 0x1000, MEM_RESERVE, PAGE_READWRITE), NtStatus::CONFLICTING_ADDRESSES);
    assert_eq!(t.query(base).3, MEM_COMMIT);
    assert_eq!(space.take(0x8000_0000), None, "no room below the limit");
    space.give_back(base);
    assert_eq!(t.query(base).3, MEM_FREE);
    // 10,000 maps leave the address space as it was.
    let regions = || t.rt.with_vm(|vm| vm.regions().collect::<Vec<_>>());
    let before = regions();
    for _ in 0..10_000 {
        let at = space.take(0x8_0000).unwrap();
        assert_eq!(at, base);
        space.give_back(at);
    }
    assert_eq!(regions(), before);
}
