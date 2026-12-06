//! D730 in the dispatcher, from `RawCall`s in guest memory over the mock
//! host: `MEM_WRITE_WATCH`, `NtGetWriteWatch` and `NtResetWriteWatch` end to
//! end, guest writes through the copy-out path recorded, the address array
//! inside the watched region itself, and the diagnostic of a host without
//! write watches. Real kernel writes are `sys::write_watch`'s tests.

use nt_types::memory::*;

use super::*;

struct W {
    rt: Arc<Runtime<MockHost>>,
    mem: Arc<VmMemory>,
    diag: Capture,
    /// A committed read-write page for RawCalls and arguments.
    page: u64,
    dir: PathBuf,
}

impl Drop for W {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// Argument slots in the page.
const BASE: u64 = 0x400;
const SIZE: u64 = 0x408;
const COUNT: u64 = 0x410;
const GRAN: u64 = 0x418;
const ADDRS: u64 = 0x800;

impl W {
    fn new(name: &str, host: MockHost) -> W {
        let dir = std::env::temp_dir().join(format!("minwine-ww-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("system32")).unwrap();
        let vm = Arc::new(Mutex::new(Vm::new(host, GUEST_START, GUEST_END)));
        let mem = Arc::new(VmMemory(vm.clone()));
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir.join("system32")), work: None }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let mut b = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let diag = Capture::default();
        b.set_diagnostics(nt_layer::Diagnostics::new(Box::new(diag.clone())));
        let gw = Arc::new(InProcessGateway::new(b, mem.clone(), Limits::default()));
        let rt = Runtime::new_in_process(vm, gw, CallCtx { pid: 8, tid: 12 });
        let page = rt
            .with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            })
            .unwrap();
        W { rt, mem, diag, page, dir }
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

    fn alloc(&self, base: u64, size: u64, ty: u32, prot: u32) -> (NtStatus, u64) {
        self.mem.write_u64(self.at(BASE), base).unwrap();
        self.mem.write_u64(self.at(SIZE), size).unwrap();
        let c = RawCall::new(
            Sysno::NtAllocateVirtualMemory,
            &[u64::MAX, self.at(BASE), 0, self.at(SIZE), ty as u64, prot as u64],
        );
        let st = self.status(c);
        (st, self.mem.read_u64(self.at(BASE)).unwrap())
    }

    /// `NtGetWriteWatch` with the array at `addrs`; the status and the
    /// pages returned, as indices from `rel`.
    fn get_at(&self, flags: u32, base: u64, size: u64, addrs: u64, entries: u64, rel: u64) -> (NtStatus, Vec<u64>) {
        self.mem.write_u64(self.at(COUNT), entries).unwrap();
        self.mem.write_u32(self.at(GRAN), 777).unwrap();
        let c = RawCall::new(
            Sysno::NtGetWriteWatch,
            &[u64::MAX, flags as u64, base, size, addrs, self.at(COUNT), self.at(GRAN)],
        );
        let st = self.status(c);
        if !st.is_success() {
            return (st, vec![]);
        }
        assert_eq!(self.mem.read_u32(self.at(GRAN)).unwrap(), 4096);
        let n = self.mem.read_u64(self.at(COUNT)).unwrap();
        let entry = |i: u64| self.mem.read_pod(GuestPtr::<u64>::new(addrs).add(i as usize)).unwrap();
        (st, (0..n).map(|i| (entry(i) - rel) / 0x1000).collect())
    }

    fn get(&self, flags: u32, base: u64, size: u64) -> Vec<u64> {
        let (st, pages) = self.get_at(flags, base, size, self.at(ADDRS), 64, base);
        assert_eq!(st, NtStatus::SUCCESS);
        pages
    }

    fn reset(&self, base: u64, size: u64) -> NtStatus {
        self.status(RawCall::new(Sysno::NtResetWriteWatch, &[u64::MAX, base, size]))
    }

    fn diagnostics(&self) -> String {
        String::from_utf8_lossy(&self.diag.0.lock().unwrap()).into_owned()
    }
}

#[test]
fn guest_writes_are_listed_and_reset_through_the_gate() {
    let t = W::new("basic", MockHost::default());
    let (st, r) = t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.get(0, r, 0x1_0000), Vec::<u64>::new());
    // Guest writes, through the same copy path the NT layer's outputs take.
    for p in [9, 1, 4] {
        t.mem.write(r + p * 0x1000, &[1, 2]).unwrap();
    }
    assert_eq!(t.get(0, r, 0x1_0000), [1, 4, 9]);
    assert_eq!(t.get(WRITE_WATCH_FLAG_RESET, r, 0x1_0000), [1, 4, 9]);
    assert_eq!(t.get(0, r, 0x1_0000), Vec::<u64>::new());
    t.mem.write(r + 0x3000, &[1]).unwrap();
    t.mem.write(r + 0x5000, &[1]).unwrap();
    assert_eq!(t.reset(r + 0x3000, 1), NtStatus::SUCCESS);
    assert_eq!(t.get(0, r, 0x1_0000), [5]);
    // MEM_RESET clears the bit (r1 `after-mem-reset-5`).
    assert_eq!(t.alloc(r + 0x5000, 0x1000, MEM_RESET, PAGE_NOACCESS).0, NtStatus::SUCCESS);
    assert_eq!(t.get(0, r, 0x1_0000), Vec::<u64>::new());
    // A failing call changes nothing (r1 `count0-reset`, `null-addrs-reset`).
    t.mem.write(r + 0x2000, &[1]).unwrap();
    assert_eq!(t.get_at(1, r, 0x1_0000, t.at(ADDRS), 0, r).0, NtStatus::INVALID_PARAMETER_5);
    assert_eq!(t.get_at(1, r, 0x1_0000, 0, 4, r).0, NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.mem.read_u64(t.at(COUNT)).unwrap(), 4, "*Count not written");
    assert_eq!(t.mem.read_u32(t.at(GRAN)).unwrap(), 777, "*Granularity not written");
    assert_eq!(t.get(0, r, 0x1_0000), [2]);
    assert_eq!(t.reset(r, 0), NtStatus::INVALID_PARAMETER_3);
    assert_eq!(t.reset(t.page, 0x1000), NtStatus::INVALID_PARAMETER_1, "a plain region");
}

#[test]
fn the_address_array_inside_the_watched_region() {
    // r2/r3 `gw-array-in-region`: the array at page 5 of the region, page 7
    // written, with reset: pages 5 and 7 come back (the array is probed for
    // writing before the scan) and page 5 is written again by the call
    // (`after-array-in-region`).
    let t = W::new("array", MockHost::default());
    let (st, r) = t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    assert_eq!(st, NtStatus::SUCCESS);
    t.mem.write(r + 0x7000, &[1]).unwrap();
    let (st, pages) = t.get_at(WRITE_WATCH_FLAG_RESET, r, 0x1_0000, r + 0x5000, 4, r);
    assert_eq!((st, pages), (NtStatus::SUCCESS, vec![5, 7]));
    assert_eq!(t.get(0, r, 0x1_0000), [5]);
}

#[test]
fn a_host_without_write_watches_refuses_and_says_why() {
    let host = MockHost { no_write_watch: Some("userfaultfd: Operation not permitted".into()), ..Default::default() };
    let t = W::new("absent", host);
    let regions = t.rt.with_vm(|vm| vm.regions().count());
    let (st, _) = t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE);
    assert_eq!(st, NtStatus::NOT_SUPPORTED);
    assert_eq!(t.rt.with_vm(|vm| vm.regions().count()), regions, "no unwatched region instead");
    let d = t.diagnostics();
    assert!(
        d.contains("MEM_WRITE_WATCH refused with STATUS_NOT_SUPPORTED")
            && d.contains("userfaultfd: Operation not permitted"),
        "{d}"
    );
    // Other allocations and their errors are unaffected and say nothing.
    let before = t.diagnostics().len();
    assert_eq!(t.alloc(0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE).0, NtStatus::SUCCESS);
    assert_eq!(t.alloc(0, 0x1_0000, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.diagnostics().len(), before);
}
