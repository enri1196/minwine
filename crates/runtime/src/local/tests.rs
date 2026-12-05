//! The virtual-memory calls, decoded from mock guest memory and run on a
//! VA manager over the mock host. Includes malicious arguments.

use guest_mem::{GuestMemoryExt, GuestPtr, VecMemory, field};
use nt_types::{RawCall, Sysno};

use super::*;
use crate::testing::MockHost;

const ARGS: u64 = 0x1000_0000;
const MBI: u64 = 0x1001_0000;

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// The calls' in-out arguments at `ARGS` (the tests' own layout).
    #[repr(C)]
    struct Args {
        base: u64 = 0,
        size: u64 = 8,
        old_protect: u32 = 16,
        _pad: u32 = 20,
        return_length: u64 = 24,
    }
}

const BASE: GuestPtr<u64> = field!(GuestPtr::<Args>::new(ARGS), Args.base);
const SIZE: GuestPtr<u64> = field!(GuestPtr::<Args>::new(ARGS), Args.size);
const OLD_PROTECT: GuestPtr<u32> = field!(GuestPtr::<Args>::new(ARGS), Args.old_protect);
const RETURN_LENGTH: GuestPtr<u64> = field!(GuestPtr::<Args>::new(ARGS), Args.return_length);

struct T {
    vm: Vm<MockHost>,
    m: VecMemory,
}

impl T {
    fn new() -> T {
        let m = VecMemory::new();
        m.map(ARGS, 0x100).map(MBI, 0x100);
        T { vm: Vm::new(MockHost::default(), GUEST_START, GUEST_END), m }
    }

    fn call(&mut self, c: RawCall) -> NtStatus {
        let req = match nt_abi::local::decode(&c, &self.m) {
            Ok(r) => r,
            Err(s) => return s,
        };
        nt_abi::complete(&handle(&mut self.vm, req), &self.m).status
    }

    fn set(&self, base: u64, size: u64) {
        self.m.write_pod(BASE, &base).unwrap();
        self.m.write_pod(SIZE, &size).unwrap();
    }

    fn out(&self) -> (u64, u64) {
        (self.m.read_pod(BASE).unwrap(), self.m.read_pod(SIZE).unwrap())
    }

    /// The `OldProtect` of the last `NtProtectVirtualMemory`.
    fn old_protect(&self) -> u32 {
        self.m.read_pod(OLD_PROTECT).unwrap()
    }

    fn alloc(&mut self, base: u64, size: u64, ty: u32, prot: u32) -> NtStatus {
        self.set(base, size);
        self.call(RawCall::new(
            Sysno::NtAllocateVirtualMemory,
            &[u64::MAX, ARGS, 0, SIZE.addr(), ty as u64, prot as u64],
        ))
    }

    fn free(&mut self, base: u64, size: u64, ty: u32) -> NtStatus {
        self.set(base, size);
        self.call(RawCall::new(Sysno::NtFreeVirtualMemory, &[u64::MAX, ARGS, SIZE.addr(), ty as u64]))
    }

    fn protect(&mut self, base: u64, size: u64, prot: u32) -> NtStatus {
        self.set(base, size);
        self.call(RawCall::new(
            Sysno::NtProtectVirtualMemory,
            &[u64::MAX, ARGS, SIZE.addr(), prot as u64, OLD_PROTECT.addr()],
        ))
    }

    fn query(&mut self, addr: u64) -> NtStatus {
        self.call(RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, addr, 0, MBI, 48, RETURN_LENGTH.addr()]))
    }

    /// (BaseAddress, AllocationBase, AllocationProtect, RegionSize, State,
    /// Protect, Type) of the last query.
    fn mbi(&self) -> (u64, u64, u32, u64, u32, u32, u32) {
        let i = self.m.read_pod(GuestPtr::<MemoryBasicInformation>::new(MBI)).unwrap();
        (i.base_address, i.allocation_base, i.allocation_protect, i.region_size, i.state, i.protect, i.type_)
    }
}

#[test]
fn reserve_commit_protect_query_free() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x1_8000, MEM_RESERVE, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, size) = t.out();
    assert_eq!((base, size), (GUEST_START, 0x1_8000));
    assert_eq!(t.alloc(base + 0x1234, 0x1000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.out(), (base + 0x1000, 0x2000), "page-rounded outwards");
    assert_eq!(t.query(base + 0x1800), NtStatus::SUCCESS);
    assert_eq!(t.mbi(), (base + 0x1000, base, PAGE_READWRITE, 0x2000, MEM_COMMIT, PAGE_READWRITE, MEM_PRIVATE));
    assert_eq!(t.m.read_pod(RETURN_LENGTH).unwrap(), 48, "ReturnLength");
    // Re-committing applies the new protection (D36, checked under the
    // oracle).
    assert_eq!(t.alloc(base + 0x1000, 0x1000, MEM_COMMIT, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!(t.query(base + 0x1000), NtStatus::SUCCESS);
    assert_eq!(t.mbi().5, PAGE_READONLY);
    assert_eq!(t.protect(base + 0x1000, 0x2000, PAGE_EXECUTE_READ), NtStatus::SUCCESS);
    assert_eq!(t.old_protect(), PAGE_READONLY, "old protection of the first page");
    assert_eq!(t.out(), (base + 0x1000, 0x2000));
    assert_eq!(t.query(base), NtStatus::SUCCESS);
    assert_eq!((t.mbi().4, t.mbi().5), (MEM_RESERVE, 0));
    assert_eq!(t.free(base + 0x1000, 0x1000, MEM_DECOMMIT), NtStatus::SUCCESS);
    assert_eq!(t.query(base + 0x1000), NtStatus::SUCCESS);
    assert_eq!(t.mbi().4, MEM_RESERVE);
    assert_eq!(t.free(base, 0, MEM_RELEASE), NtStatus::SUCCESS);
    assert_eq!(t.out(), (base, 0x1_8000));
    assert_eq!(t.query(base), NtStatus::SUCCESS);
    assert_eq!((t.mbi().1, t.mbi().4, t.mbi().5, t.mbi().6), (0, MEM_FREE, PAGE_NOACCESS, 0));
}

#[test]
fn commit_without_reserve() {
    let mut t = T::new();
    // NULL base: reserve and commit.
    assert_eq!(t.alloc(0, 0x2000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, size) = t.out();
    assert_eq!(size, 0x2000);
    assert_eq!(t.query(base), NtStatus::SUCCESS);
    assert_eq!(t.mbi().4, MEM_COMMIT);
    // In free memory, or running past the reservation (oracle).
    assert_eq!(t.alloc(0x5000_0000, 0x1000, MEM_COMMIT, PAGE_READWRITE), NtStatus::NOT_MAPPED_VIEW);
    assert_eq!(t.alloc(base + 0x1000, 0x2000, MEM_COMMIT, PAGE_READWRITE), NtStatus::NOT_MAPPED_VIEW);
}

#[test]
fn partial_release_and_decommit_to_the_end() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x4_0000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, _) = t.out();
    assert_eq!(t.free(base + 0x1_0000, 0x1_0000, MEM_RELEASE), NtStatus::SUCCESS);
    assert_eq!(t.query(base + 0x2_0000), NtStatus::SUCCESS);
    assert_eq!((t.mbi().1, t.mbi().3), (base + 0x2_0000, 0x2_0000), "the upper piece is its own allocation");
    assert_eq!(t.free(base + 0x2_1000, 0, MEM_DECOMMIT), NtStatus::SUCCESS);
    assert_eq!(t.out(), (base + 0x2_1000, 0x1_F000));
    assert_eq!(t.free(base + 0x2_1000, 0, MEM_RELEASE), NtStatus::FREE_VM_NOT_AT_BASE);
    assert_eq!(t.free(base + 0x1_0000, 0, MEM_RELEASE), NtStatus::MEMORY_NOT_ALLOCATED);
}

#[test]
fn write_copy_and_unsupported_protections_are_refused_for_private_memory() {
    let mut t = T::new();
    for p in [
        PAGE_EXECUTE_WRITECOPY,
        PAGE_WRITECOPY,
        PAGE_GUARD | PAGE_READWRITE,
        PAGE_GUARD | PAGE_EXECUTE_READWRITE,
        0,
        0x3,
    ] {
        assert_eq!(t.alloc(0, 0x1000, MEM_RESERVE | MEM_COMMIT, p), NtStatus::INVALID_PAGE_PROTECTION, "{p:#x}");
    }
    assert!(t.vm.regions().next().is_none(), "nothing reserved by a refused call");
    assert_eq!(t.alloc(0, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, _) = t.out();
    for p in [PAGE_EXECUTE_WRITECOPY, PAGE_WRITECOPY, 0x41] {
        assert_eq!(t.protect(base, 0x1000, p), NtStatus::INVALID_PAGE_PROTECTION, "{p:#x}");
    }
    assert_eq!(t.query(base), NtStatus::SUCCESS);
    assert_eq!(t.mbi().5, PAGE_READWRITE, "a refused change keeps the protection");
}

#[test]
fn execute_read_write_allocation_protection_and_query() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x3000, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE), NtStatus::SUCCESS);
    let (base, size) = t.out();
    assert_eq!(size, 0x3000);
    assert_eq!(t.query(base), NtStatus::SUCCESS);
    let (_, alloc_base, alloc_prot, region, state, prot, kind) = t.mbi();
    assert_eq!(
        (alloc_base, alloc_prot, region, state, prot, kind),
        (base, PAGE_EXECUTE_READWRITE, 0x3000, MEM_COMMIT, PAGE_EXECUTE_READWRITE, MEM_PRIVATE)
    );
    assert_eq!(t.vm.host().prot(base), Some(Some(Protect::ExecuteReadWrite)), "host-mapped RWX");
    // RWX -> RX -> RWX on the middle page, each returning the old protection.
    assert_eq!(t.protect(base + 0x1000, 0x1000, PAGE_EXECUTE_READ), NtStatus::SUCCESS);
    assert_eq!(t.old_protect(), PAGE_EXECUTE_READWRITE);
    assert_eq!(t.query(base), NtStatus::SUCCESS);
    assert_eq!(t.mbi().3, 0x1000, "the protection change splits the run");
    assert_eq!(t.protect(base + 0x1000, 1, PAGE_EXECUTE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.old_protect(), PAGE_EXECUTE_READ);
    // RW -> RWX inside a reservation committed later.
    assert_eq!(t.alloc(0, 0x1000, MEM_RESERVE, PAGE_READWRITE), NtStatus::SUCCESS);
    let (rw, _) = t.out();
    assert_eq!(t.alloc(rw, 0x1000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.protect(rw, 0x1000, PAGE_EXECUTE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.old_protect(), PAGE_READWRITE);
    assert_eq!(t.query(rw), NtStatus::SUCCESS);
    assert_eq!((t.mbi().2, t.mbi().5), (PAGE_READWRITE, PAGE_EXECUTE_READWRITE), "allocation protection is kept");
    // The old failures are unchanged for RWX requests.
    assert_eq!(t.protect(GUEST_END - 0x1000, 0x1000, PAGE_EXECUTE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(rw, 0x1000, MEM_COMMIT, PAGE_EXECUTE_READWRITE), NtStatus::SUCCESS, "recommit applies RWX");
    assert_eq!(t.free(rw, 0, MEM_DECOMMIT), NtStatus::SUCCESS);
    assert_eq!(t.protect(rw, 0x1000, PAGE_EXECUTE_READWRITE), NtStatus::NOT_COMMITTED);
}

#[test]
fn image_writecopy_is_allowed_and_image_views_cannot_be_freed() {
    let mut t = T::new();
    let base = t.vm.reserve(Some(0x1_4000_0000), 0x2000, MemType::Image, Protect::ReadOnly).unwrap();
    t.vm.commit(base, 0x2000, Protect::ReadOnly).unwrap();
    assert_eq!(t.protect(base + 0x1000, 0x1000, PAGE_WRITECOPY), NtStatus::SUCCESS);
    assert_eq!(t.protect(base + 0x1000, 0x1000, PAGE_EXECUTE_WRITECOPY), NtStatus::SUCCESS);
    assert_eq!(t.old_protect(), PAGE_WRITECOPY);
    assert_eq!(t.query(base + 0x1000), NtStatus::SUCCESS);
    assert_eq!((t.mbi().2, t.mbi().5, t.mbi().6), (PAGE_EXECUTE_WRITECOPY, PAGE_EXECUTE_WRITECOPY, MEM_IMAGE));
    assert_eq!(t.vm.host().prot(base + 0x1000), Some(Some(Protect::ExecuteWriteCopy)));
    assert_eq!(t.free(base, 0, MEM_RELEASE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.free(base + 0x1000, 0x1000, MEM_DECOMMIT), NtStatus::INVALID_PARAMETER);
}

#[test]
fn zero_bits() {
    assert_eq!(zero_bits_limit(0), Ok(None));
    assert_eq!(zero_bits_limit(1), Ok(Some(0x7FFF_FFFF)));
    assert_eq!(zero_bits_limit(21), Ok(Some(0x7FF)));
    assert_eq!(zero_bits_limit(22), Err(STATUS_INVALID_PARAMETER_3));
    assert_eq!(zero_bits_limit(0x7FFF_FFFF), Ok(Some(0x7FFF_FFFF)));
    assert_eq!(zero_bits_limit(0x0000_7FFF_0000_0000), Ok(Some(0x0000_7FFF_FFFF_FFFF)));
    let mut t = T::new();
    t.set(0, 0x1000);
    let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[u64::MAX, ARGS, 25, SIZE.addr(), 0x3000, 4]);
    assert_eq!(t.call(c), STATUS_INVALID_PARAMETER_3);
    let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[u64::MAX, ARGS, 1, SIZE.addr(), 0x3000, 4]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert!(t.out().0 + t.out().1 - 1 <= 0x7FFF_FFFF);
    // A limit nothing fits below.
    t.set(0, 0x1_0000);
    let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[u64::MAX, ARGS, 21, SIZE.addr(), 0x3000, 4]);
    assert_eq!(t.call(c), NtStatus::NO_MEMORY);
}

#[test]
fn mem_reset_is_a_no_op_on_committed_pages() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x2000, MEM_RESERVE, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, _) = t.out();
    assert_eq!(t.alloc(base, 0x1000, MEM_RESET, PAGE_READWRITE), NtStatus::NOT_COMMITTED);
    assert_eq!(t.alloc(base, 0x1000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.alloc(base, 0x1000, MEM_RESET, PAGE_NOACCESS), NtStatus::SUCCESS);
    assert_eq!(t.alloc(base, 0x1000, MEM_RESET_UNDO, PAGE_NOACCESS), NtStatus::SUCCESS);
    assert_eq!(t.alloc(base, 0x1000, MEM_RESET | MEM_COMMIT, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
}

#[test]
fn query_outside_the_guest_range() {
    let mut t = T::new();
    assert_eq!(t.query(0x1234), NtStatus::SUCCESS);
    assert_eq!(t.mbi(), (0x1000, 0, 0, GUEST_START - 0x1000, MEM_FREE, PAGE_NOACCESS, 0));
    assert_eq!(t.query(GUEST_END - 1), NtStatus::SUCCESS);
    assert_eq!(t.query(GUEST_END), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.query(u64::MAX), NtStatus::INVALID_PARAMETER);
}

#[test]
fn malicious_arguments() {
    let mut t = T::new();
    // Other processes, forged handles.
    for h in [0, 4, 0x1234, u64::MAX - 1, u64::MAX - 2] {
        t.set(0, 0x1000);
        let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[h, ARGS, 0, SIZE.addr(), 0x3000, 4]);
        assert_eq!(t.call(c), NtStatus::INVALID_HANDLE, "{h:#x}");
        let c = RawCall::new(Sysno::NtQueryVirtualMemory, &[h, 0x1_0000, 0, MBI, 48, 0]);
        assert_eq!(t.call(c), NtStatus::INVALID_HANDLE, "{h:#x}");
    }
    // Sizes: zero, huge, wrapping.
    assert_eq!(t.alloc(0, 0, MEM_RESERVE, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(0, u64::MAX, MEM_RESERVE, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(0, GUEST_END, MEM_RESERVE, PAGE_READWRITE), NtStatus::NO_MEMORY);
    assert_eq!(t.alloc(u64::MAX - 0xFFF, 0x2000, MEM_RESERVE, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(GUEST_END, 0x1000, MEM_RESERVE, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(0x1000, 0x1000, MEM_RESERVE, PAGE_READWRITE), NtStatus::INVALID_PARAMETER, "below the range");
    assert_eq!(t.alloc(u64::MAX - 0xFFF, 0x2000, MEM_COMMIT, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    // Types.
    assert_eq!(t.alloc(0, 0x1000, 0, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(0, 0x1000, MEM_DECOMMIT, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(0, 0x1000, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::NOT_SUPPORTED);
    assert_eq!(t.free(0x1_0000, 0, MEM_RELEASE | MEM_DECOMMIT), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.free(0x1_0000, 0, 0), NtStatus::INVALID_PARAMETER);
    // Free and protect of memory that is not allocated.
    assert_eq!(t.free(0x5000_0000, 0, MEM_RELEASE), NtStatus::MEMORY_NOT_ALLOCATED);
    assert_eq!(t.free(u64::MAX, 0x1000, MEM_DECOMMIT), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.protect(0x5000_0000, 0x1000, PAGE_READONLY), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.protect(u64::MAX - 0x10, 0x1000, PAGE_READONLY), NtStatus::INVALID_PARAMETER);
    // Protect of reserved memory, and a size of 0 (one page).
    assert_eq!(t.alloc(0, 0x2000, MEM_RESERVE, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, _) = t.out();
    assert_eq!(t.protect(base, 0, PAGE_READONLY), NtStatus::NOT_COMMITTED);
    assert_eq!(t.protect(base, 0x3000, PAGE_READONLY), NtStatus::INVALID_PARAMETER, "past the reservation");
    // Query: short buffer, misaligned buffer, unknown classes, unmapped
    // output.
    let q = |buf, len, class| RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, base, class, buf, len, 0]);
    assert_eq!(t.call(q(MBI, 47, 0)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(MBI + 4, 48, 0)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(MBI, 48, 1)), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.call(q(MBI, 48, 0x40)), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.call(q(0, 48, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(0x7000_0000, 48, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(q(u64::MAX - 7, 48, 0)), NtStatus::ACCESS_VIOLATION);
    // In/out pointers: null, misaligned, unmapped, unwritable result.
    let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[u64::MAX, 0, 0, SIZE.addr(), 0x3000, 4]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtFreeVirtualMemory, &[u64::MAX, ARGS + 1, SIZE.addr(), 0x8000]);
    assert_eq!(t.call(c), NtStatus::DATATYPE_MISALIGNMENT);
    let c = RawCall::new(Sysno::NtProtectVirtualMemory, &[u64::MAX, ARGS, SIZE.addr(), 2, 0]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    // Wrong argc.
    let mut c = RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, base, 0, MBI, 48, 0]);
    c.argc = 5;
    assert_eq!(t.call(c), NtStatus::INVALID_PARAMETER);
}

#[test]
fn loader_calls_are_not_handled_here() {
    let mut t = T::new();
    let req = LocalRequest::GetDllHandle { name: vec![], handle_out: GuestPtr::new(ARGS) };
    assert_eq!(handle(&mut t.vm, req), NtReply::Status(NtStatus::NOT_IMPLEMENTED));
}
