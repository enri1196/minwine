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

/// `MemoryRegionInformation` (class 3, D997): the whole allocation, its type
/// bits and its committed bytes; 32 or 48 bytes written.
#[test]
fn region_information_describes_the_whole_allocation() {
    use crate::testing::MockSource;
    let mut t = T::new();
    let q = |addr, len| RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, addr, 3, MBI, len, RETURN_LENGTH.addr()]);
    let read = |t: &T| t.m.read_pod(GuestPtr::<MemoryRegionInformation>::new(MBI)).unwrap();
    let returned = |t: &T| t.m.read_pod(RETURN_LENGTH).unwrap();
    // Private: 0x4000 reserved, one page committed in the middle.
    assert_eq!(t.alloc(0, 0x4000, MEM_RESERVE, PAGE_READWRITE), NtStatus::SUCCESS);
    let (base, _) = t.out();
    assert_eq!(t.alloc(base + 0x2000, 0x1000, MEM_COMMIT, PAGE_READONLY), NtStatus::SUCCESS);
    t.m.write(MBI, &[0xAA; 0x40]).unwrap();
    assert_eq!(t.call(q(base + 0x3123, 0x30)), NtStatus::SUCCESS);
    assert_eq!(
        read(&t),
        MemoryRegionInformation {
            allocation_base: base,
            allocation_protect: PAGE_READWRITE,
            region_type: REGION_PRIVATE,
            region_size: 0x4000,
            commit_size: 0x1000,
            ..Default::default()
        }
    );
    assert_eq!(returned(&t), 0x30);
    // A 32-byte buffer gets the Win32 part only.
    t.m.write(MBI, &[0xAA; 0x40]).unwrap();
    assert_eq!(t.call(q(base, 0x2F)), NtStatus::SUCCESS);
    assert_eq!(returned(&t), 0x20);
    assert_eq!(t.m.read_vec(MBI + 0x20, 0x10).unwrap(), [0xAA; 0x10], "nothing past 32 bytes");
    assert_eq!(t.call(q(base, 0x1F)), NtStatus::INFO_LENGTH_MISMATCH);
    // An image, a file view and a pagefile view.
    let image = t.vm.reserve(Some(0x1_4000_0000), 0x3000, MemType::Image, Protect::ReadOnly).unwrap();
    t.vm.commit(image, 0x3000, Protect::ReadOnly).unwrap();
    assert_eq!(t.call(q(image + 0x1000, 0x30)), NtStatus::SUCCESS);
    let r = read(&t);
    assert_eq!(
        (r.allocation_base, r.allocation_protect, r.region_type, r.region_size, r.commit_size),
        (image, PAGE_EXECUTE_WRITECOPY, REGION_MAPPED_IMAGE, 0x3000, 0x3000)
    );
    let file = MockSource { tag: 1, held: None };
    let (view, _) = t.vm.map_view(None, 0x2000, Protect::ReadOnly, file, 0, true).unwrap();
    assert_eq!(t.call(q(view, 0x30)), NtStatus::SUCCESS);
    assert_eq!((read(&t).allocation_base, read(&t).region_type), (view, REGION_MAPPED_DATA_FILE));
    let memfd = std::sync::Arc::new(sys::mm::Backing::anonymous(0x2000).unwrap());
    let pagefile = MockSource { tag: 2, held: Some(memfd) };
    let (view, _) = t.vm.map_view(None, 0x2000, Protect::ReadWrite, pagefile, 0, true).unwrap();
    assert_eq!(t.call(q(view + 0x1000, 0x30)), NtStatus::SUCCESS);
    assert_eq!((read(&t).region_type, read(&t).region_size), (REGION_MAPPED_PAGE_FILE, 0x2000));
    // Free memory, below and above the guest range, a misaligned or
    // unmapped buffer.
    assert_eq!(t.call(q(0x5000_0000, 0x30)), NtStatus::INVALID_ADDRESS);
    assert_eq!(t.call(q(0x1000, 0x30)), NtStatus::INVALID_ADDRESS);
    assert_eq!(t.call(q(GUEST_END, 0x30)), NtStatus::INVALID_PARAMETER);
    let at = |buf| RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, base, 3, buf, 0x30, 0]);
    assert_eq!(t.call(at(MBI + 4)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(at(0x7000_0000)), NtStatus::ACCESS_VIOLATION);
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
    assert_eq!(t.alloc(0, 0x1000, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(0, 0x1000, MEM_RESERVE | MEM_PHYSICAL, PAGE_READWRITE), NtStatus::NOT_SUPPORTED);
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

// ---- write watches (D729, D730): the native runs' answers
// (docs/m9-evidence/task52-README.md, runs r1 to r3 of m9_write_watch_probe)

const RW_ALL: u32 = MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH;

impl T {
    /// Whether the reservation at `base` is watched.
    fn watched(&self, base: u64) -> bool {
        self.vm.watched_region(base, base + PAGE_SIZE).is_some()
    }

    fn reset(&mut self, process: u64, base: u64, size: u64) -> NtStatus {
        self.call(RawCall::new(Sysno::NtResetWriteWatch, &[process, base, size]))
    }

    fn written(&mut self, base: u64, pages: u64) -> Vec<u64> {
        let mut out = Vec::new();
        self.vm.written_pages(base, base + pages * PAGE_SIZE, 0, false, &mut out).unwrap();
        out.iter().map(|p| (p - base) / PAGE_SIZE).collect()
    }
}

#[test]
fn mem_write_watch_is_taken_only_with_mem_reserve() {
    let mut t = T::new();
    // Reserve only, any reservation protection (r1 `va-reserve-*`).
    for prot in [PAGE_READWRITE, PAGE_NOACCESS, PAGE_READONLY] {
        assert_eq!(t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_WRITE_WATCH, prot), NtStatus::SUCCESS, "{prot:#x}");
        let (base, size) = t.out();
        assert_eq!(size, 0x1_0000);
        assert!(t.watched(base));
        assert_eq!(t.query(base), NtStatus::SUCCESS);
        assert_eq!(
            (t.mbi().2, t.mbi().4, t.mbi().6),
            (prot, MEM_RESERVE, MEM_PRIVATE),
            "VirtualQuery shows nothing more"
        );
    }
    // Reserve and commit: every protection a private commit takes, the
    // same refusals as without the flag (r1 `va-reserve-commit-*`).
    for prot in [PAGE_READWRITE, PAGE_READONLY, PAGE_NOACCESS, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_READ, PAGE_EXECUTE]
    {
        assert_eq!(t.alloc(0, 0x1_0000, RW_ALL, prot), NtStatus::SUCCESS, "{prot:#x}");
        assert!(t.watched(t.out().0));
    }
    assert_eq!(t.alloc(0, 0x1_0000, RW_ALL | MEM_TOP_DOWN, PAGE_READWRITE), NtStatus::SUCCESS);
    for prot in [PAGE_WRITECOPY, 0] {
        assert_eq!(t.alloc(0, 0x1_0000, RW_ALL, prot), NtStatus::INVALID_PAGE_PROTECTION, "{prot:#x}");
    }
    for prot in [PAGE_READWRITE | PAGE_GUARD, PAGE_READWRITE | PAGE_NOCACHE, PAGE_READWRITE | PAGE_WRITECOMBINE] {
        let without = t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_COMMIT, prot);
        assert_eq!(t.alloc(0, 0x1_0000, RW_ALL, prot), without, "{prot:#x}: as without the flag");
    }
    // Without MEM_RESERVE, with the resets, large pages or an unknown bit:
    // STATUS_INVALID_PARAMETER (r1 `va-commit-only-rw`, `va-ww-alone-rw`,
    // `va-reserve-commit-reset`, `va-reserve-largepages`,
    // `va-reserve-commit-unknown-bit`).
    let regions = t.vm.regions().count();
    for ty in [
        MEM_COMMIT | MEM_WRITE_WATCH,
        MEM_WRITE_WATCH,
        RW_ALL | MEM_RESET,
        MEM_RESERVE | MEM_WRITE_WATCH | MEM_RESET_UNDO,
        MEM_RESERVE | MEM_WRITE_WATCH | MEM_LARGE_PAGES,
        RW_ALL | 0x0800_0000,
    ] {
        assert_eq!(t.alloc(0, 0x1_0000, ty, PAGE_READWRITE), NtStatus::INVALID_PARAMETER, "{ty:#x}");
    }
    // MEM_PHYSICAL stays refused (D730; Windows takes it, r2 `va-physical-ww`).
    assert_eq!(
        t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_PHYSICAL | MEM_WRITE_WATCH, PAGE_READWRITE),
        NtStatus::NOT_SUPPORTED
    );
    assert_eq!(t.vm.regions().count(), regions, "nothing reserved");
}

#[test]
fn commits_inside_reservations_and_a_host_without_watches() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x1_0000, MEM_RESERVE, PAGE_READWRITE), NtStatus::SUCCESS);
    let plain = t.out().0;
    assert_eq!(t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::SUCCESS);
    let ww = t.out().0;
    // MEM_COMMIT | MEM_WRITE_WATCH on a reservation, plain or watched, and
    // on committed pages (r1 `va-plain-reserve-commit-ww`,
    // `va-ww-reserve-commit-ww`, `va-ww-recommit-ww`).
    assert_eq!(t.alloc(plain, 0x1000, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(ww, 0x1000, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    // A plain commit inside a watched reservation is watched (r1
    // `gw-va-after-ww-reserve-commit`); one in a plain reservation is not.
    assert_eq!(t.alloc(ww, 0x1000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.alloc(ww, 0x1000, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    t.vm.write(ww + 8, &[1]).unwrap();
    assert_eq!(t.written(ww, 16), [0]);
    assert_eq!(t.alloc(plain, 0x1000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    assert!(!t.watched(plain));
    // A host without write watches refuses the allocation, reserving
    // nothing, rather than give an unwatched region.
    t.vm.host_mut_for_tests().no_write_watch = Some("userfaultfd: EPERM".into());
    let regions = t.vm.regions().count();
    assert_eq!(t.alloc(0, 0x1_0000, RW_ALL, PAGE_READWRITE), NtStatus::NOT_SUPPORTED);
    assert_eq!(t.alloc(0x7000_0000, 0x1_0000, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::NOT_SUPPORTED);
    assert_eq!(t.vm.regions().count(), regions);
    // Its argument errors come first.
    assert_eq!(t.alloc(0, 0x1_0000, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc(0, 0x1_0000, RW_ALL, PAGE_WRITECOPY), NtStatus::INVALID_PAGE_PROTECTION);
}

#[test]
fn mem_reset_decommit_and_release_of_watched_pages() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x1_0000, RW_ALL, PAGE_READWRITE), NtStatus::SUCCESS);
    let base = t.out().0;
    for p in [1, 3, 5, 11] {
        t.vm.write(base + p * PAGE_SIZE, &[1]).unwrap();
    }
    // Decommit clears a page's bit (r1 `after-decommit-3`).
    assert_eq!(t.free(base + 3 * PAGE_SIZE, PAGE_SIZE, MEM_DECOMMIT), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), [1, 5, 11]);
    assert_eq!(t.alloc(base + 3 * PAGE_SIZE, PAGE_SIZE, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), [1, 5, 11], "recommit alone reports nothing");
    // MEM_RESET clears it too; MEM_RESET_UNDO reports nothing (r1
    // `after-mem-reset-5`, `after-mem-reset-undo-5`).
    assert_eq!(t.alloc(base + 5 * PAGE_SIZE, PAGE_SIZE, MEM_RESET, PAGE_NOACCESS), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), [1, 11]);
    assert_eq!(t.alloc(base + 5 * PAGE_SIZE, PAGE_SIZE, MEM_RESET_UNDO, PAGE_NOACCESS), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), [1, 11]);
    // Protection changes keep the bits (r1 `protect`).
    assert_eq!(t.protect(base + PAGE_SIZE, PAGE_SIZE, PAGE_READONLY), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), [1, 11]);
    // Decommit of the whole region, then a recommit and a write: the watch
    // lasts (r1 `after-recommit-all-write-7`).
    assert_eq!(t.free(base, 0, MEM_DECOMMIT), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), Vec::<u64>::new());
    assert_eq!(t.alloc(base, 0x1_0000, MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    t.vm.write(base + 7 * PAGE_SIZE, &[1]).unwrap();
    assert_eq!(t.written(base, 16), [7]);
    // Release ends it; the range placed again is plain.
    assert_eq!(t.free(base, 0, MEM_RELEASE), NtStatus::SUCCESS);
    assert_eq!(t.reset(u64::MAX, base, PAGE_SIZE), NtStatus::INVALID_PARAMETER_1, "r1 `rw-after-release`");
    assert_eq!(t.alloc(base, 0x1_0000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    assert!(!t.watched(base));
}

#[test]
fn nt_reset_write_watch_checks_in_order() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x1_0000, RW_ALL, PAGE_READWRITE), NtStatus::SUCCESS);
    let base = t.out().0;
    assert_eq!(t.alloc(0, 0x1_0000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    let plain = t.out().0;
    for p in [2, 10, 11, 12, 13, 14] {
        t.vm.write(base + p * PAGE_SIZE, &[1]).unwrap();
    }
    const KERNEL: u64 = 0xFFFF_8000_0000_0000;
    // Size 0 `_3`, a kernel base `_2` (r2 `nrw-size0`, r1 `nrw-kernel-address`),
    // before the handle and the range.
    assert_eq!(t.reset(0, KERNEL, 0), NtStatus::INVALID_PARAMETER_3);
    assert_eq!(t.reset(0, KERNEL, PAGE_SIZE), NtStatus::INVALID_PARAMETER_2);
    // The handle (r1 `nrw-process-null`, r2 `nrw-process-thread-pseudo`).
    assert_eq!(t.reset(0, base, PAGE_SIZE), NtStatus::INVALID_HANDLE);
    assert_eq!(t.reset(u64::MAX - 1, base, PAGE_SIZE), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.reset(0x44, base, PAGE_SIZE), NtStatus::INVALID_HANDLE, "no other process handles (D730)");
    // The range: one watched allocation (r1 `nrw-plain`, `nrw-past-end`,
    // `nrw-before-start`; r2 `nrw-null-base`, `nrw-huge-size`).
    for (b, s) in [
        (plain, PAGE_SIZE),
        (base, 0x1_0000 + 1),
        (base - PAGE_SIZE, 2 * PAGE_SIZE),
        (0, PAGE_SIZE),
        (base, 1 << 46),
        (base, u64::MAX),
        (GUEST_END, PAGE_SIZE),
    ] {
        assert_eq!(t.reset(u64::MAX, b, s), NtStatus::INVALID_PARAMETER_1, "{b:#x} {s:#x}");
    }
    assert_eq!(t.written(base, 16), [2, 10, 11, 12, 13, 14], "nothing reset on failure");
    // Pages rounded outwards (r2 `nrw-unaligned`, r1 `rw-window-12-2`).
    assert_eq!(t.reset(u64::MAX, base + 2 * PAGE_SIZE + 5, 1), NtStatus::SUCCESS);
    assert_eq!(t.reset(u64::MAX, base + 12 * PAGE_SIZE, 2 * PAGE_SIZE), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), [10, 11, 14]);
    // Decommitted and reserved pages are allowed (r1 `rw-all-decommitted`,
    // `rw-reserved-only`).
    assert_eq!(t.free(base + 8 * PAGE_SIZE, 8 * PAGE_SIZE, MEM_DECOMMIT), NtStatus::SUCCESS);
    assert_eq!(t.reset(u64::MAX, base + 8 * PAGE_SIZE, 8 * PAGE_SIZE), NtStatus::SUCCESS);
    assert_eq!(t.reset(u64::MAX, base, 0x1_0000), NtStatus::SUCCESS);
    assert_eq!(t.written(base, 16), Vec::<u64>::new());
}

/// `NtGetWriteWatch` as the dispatcher runs it: the VA manager behind its
/// lock, the arguments in mock guest memory.
struct W {
    vm: Mutex<Vm<MockHost>>,
    m: VecMemory,
}

/// The address array, `*Entries` and `*Granularity` in mock memory.
const ADDRS: u64 = 0x2000_0000;
/// The array's entries, typed.
const ARRAY: GuestPtr<u64> = GuestPtr::new(ADDRS);
const COUNT: u64 = 0x2010_0000;
const GRAN: u64 = 0x2010_0008;
const UNTOUCHED: u64 = 0x5E5E_5E5E_5E5E_5E5E;

impl W {
    fn new() -> W {
        let m = VecMemory::new();
        m.map(ADDRS, 0x1000).map(COUNT, 0x10).map(ARGS, 0x100);
        W { vm: Mutex::new(Vm::new(MockHost::default(), GUEST_START, GUEST_END)), m }
    }

    fn watched(&self, pages: u64) -> u64 {
        self.vm.lock().unwrap().reserve_watched(None, pages * PAGE_SIZE, Protect::ReadWrite, true).unwrap()
    }

    fn write(&self, base: u64, pages: &[u64]) {
        for p in pages {
            self.vm.lock().unwrap().write(base + p * PAGE_SIZE + 3, &[1]).unwrap();
        }
    }

    /// The call through the decoder, with `*Entries` = `entries`, the array
    /// and `*Granularity` filled with markers first.
    fn call(&self, args: [u64; 7], entries: u64) -> NtStatus {
        self.m.write(ADDRS, &[0x5E; 0x1000]).unwrap();
        self.m.write_u64(COUNT, entries).unwrap();
        self.m.write_u32(GRAN, 777).unwrap();
        let c = RawCall::new(Sysno::NtGetWriteWatch, &args);
        match nt_abi::local::decode(&c, &self.m) {
            Ok(LocalRequest::GetWriteWatch { process, flags, base, size, addresses, count, granularity }) => {
                get_write_watch(&self.vm, &self.m, (process, flags, base, size), (addresses, count, granularity))
            }
            other => panic!("{other:?}"),
        }
    }

    fn get(&self, flags: u64, base: u64, size: u64, entries: u64) -> NtStatus {
        self.call([u64::MAX, flags, base, size, ADDRS, COUNT, GRAN], entries)
    }

    /// (*Entries, *Granularity, the pages returned as indices from `rel`).
    fn out(&self, rel: u64) -> (u64, u32, Vec<u64>) {
        let n = self.m.read_u64(COUNT).unwrap();
        let pages =
            (0..n.min(512)).map(|i| (self.m.read_pod(ARRAY.add(i as usize)).unwrap() - rel) / PAGE_SIZE).collect();
        (n, self.m.read_u32(GRAN).unwrap(), pages)
    }

    fn pages(&self, base: u64, size: u64, rel: u64) -> Vec<u64> {
        assert_eq!(self.get(0, base, size, 512), NtStatus::SUCCESS);
        self.out(rel).2
    }
}

#[test]
fn nt_get_write_watch_returns_written_pages_ascending() {
    let w = W::new();
    let r = w.watched(64);
    assert_eq!(w.get(0, r, 64 * PAGE_SIZE, 64), NtStatus::SUCCESS);
    assert_eq!(w.out(r), (0, 4096, vec![]), "r1 `ngw-untouched`");
    assert_eq!(w.m.read_u64(ADDRS).unwrap(), UNTOUCHED, "no entry written");
    w.write(r, &[63, 7, 4, 0]);
    assert_eq!(w.pages(r, 64 * PAGE_SIZE, r), [0, 4, 7, 63]);
    assert_eq!(w.pages(r, 64 * PAGE_SIZE, r), [0, 4, 7, 63], "no reset without the flag");
    // The range rounded outwards (r1 `base+1`, `base+4095`, `size1`,
    // `size4097`, `size-n-minus-1`, `window-4-4`, `window-63-1`).
    assert_eq!(w.pages(r + 1, 64 * PAGE_SIZE - 1, r), [0, 4, 7, 63]);
    assert_eq!(w.pages(r + 4095, 4 * PAGE_SIZE + 2, r), [0, 4]);
    assert_eq!(w.pages(r, 1, r), [0]);
    assert_eq!(w.pages(r, 4097, r), [0]);
    assert_eq!(w.pages(r + 4 * PAGE_SIZE, 4 * PAGE_SIZE, r), [4, 7]);
    assert_eq!(w.pages(r + 63 * PAGE_SIZE, PAGE_SIZE, r), [63]);
    // A short array: the first pages, and only those reset with the flag
    // (r1 `short-2`, `short-2-reset`).
    assert_eq!(w.get(0, r, 64 * PAGE_SIZE, 2), NtStatus::SUCCESS);
    assert_eq!(w.out(r), (2, 4096, vec![0, 4]));
    assert_eq!(w.m.read_pod(ARRAY.add(2)).unwrap(), UNTOUCHED, "entries past the count are left alone");
    assert_eq!(w.get(1, r, 64 * PAGE_SIZE, 2), NtStatus::SUCCESS);
    assert_eq!(w.out(r).2, [0, 4]);
    assert_eq!(w.pages(r, 64 * PAGE_SIZE, r), [7, 63]);
    assert_eq!(w.get(1, r, 64 * PAGE_SIZE, 64), NtStatus::SUCCESS);
    assert_eq!(w.pages(r, 64 * PAGE_SIZE, r), Vec::<u64>::new());
    // A huge count is fine: the probe stops at the range's page count.
    w.write(r, &[9]);
    assert_eq!(w.get(0, r, 64 * PAGE_SIZE, u64::MAX), NtStatus::SUCCESS);
    assert_eq!(w.out(r).0, 1);
}

/// 32-bit code's array, as its thunk marks it, has 4-byte addresses (D1152).
#[test]
fn a_32_bit_array_gets_4_byte_addresses() {
    let w = W::new();
    let r = w.watched(8);
    w.write(r, &[1, 5]);
    let array = nt_abi::iosb32(ADDRS as u32);
    assert_eq!(w.call([u64::MAX, 0, r, 8 * PAGE_SIZE, array, COUNT, GRAN], 8), NtStatus::SUCCESS);
    let want = (r + PAGE_SIZE) as u32 as u64 | ((r + 5 * PAGE_SIZE) as u32 as u64) << 32;
    assert_eq!((w.m.read_u64(ADDRS).unwrap(), w.m.read_pod(ARRAY.add(1)).unwrap()), (want, UNTOUCHED));
    assert_eq!(w.m.read_u64(COUNT).unwrap(), 2);
}

#[test]
fn nt_get_write_watch_checks_in_order_and_changes_nothing_on_failure() {
    let w = W::new();
    let r = w.watched(16);
    let plain = w.vm.lock().unwrap().reserve_committed(None, 0x1_0000, MemType::Private, Protect::ReadWrite).unwrap();
    w.write(r, &[2, 3]);
    const KERNEL: u64 = 0xFFFF_8000_0000_0000;
    let call = |process: u64, flags: u64, base: u64, size: u64, a: u64, c: u64, g: u64, entries: u64| {
        let st = w.call([process, flags, base, size, a, c, g], entries);
        // On failure nothing is written (r1: `count` and `gran` keep 4/777).
        if !st.is_success() && c == COUNT {
            assert_eq!((w.m.read_u64(COUNT).unwrap(), w.m.read_u32(GRAN).unwrap()), (entries, 777));
            assert_eq!(w.m.read_u64(ADDRS).unwrap(), UNTOUCHED);
        }
        st
    };
    let all = 16 * PAGE_SIZE;
    // Size 0 first, over everything else (r1 `size0`, `ngw-plain-size0`).
    assert_eq!(call(0, 7, KERNEL, 0, 0, 0, 0, 0), NtStatus::INVALID_PARAMETER_4);
    // Then the flags (r1 `flags2`, `flags3`, `flags-all`).
    for f in [2, 3, 0xFFFF_FFFF] {
        assert_eq!(call(0, f, KERNEL, all, 0, COUNT, 0, 0), NtStatus::INVALID_PARAMETER_2, "{f:#x}");
    }
    // `*Entries`: unreadable, then 0 (r1 `null-count`, `count0`,
    // `null-addrs-count0`, r2 `ngw-count0-reset`).
    assert_eq!(call(0, 0, KERNEL, all, 0, 0, 0, 4), NtStatus::ACCESS_VIOLATION);
    assert_eq!(call(0, 1, KERNEL, all, 0, COUNT, 0, 0), NtStatus::INVALID_PARAMETER_5);
    // A kernel base (r1 `kernel-address`).
    assert_eq!(call(0, 0, KERNEL, all, 0, COUNT, 0, 4), NtStatus::INVALID_PARAMETER_3);
    // The handle (r1 `ngw-process-null`, `ngw-process-thread-pseudo`).
    assert_eq!(call(0, 0, r, all, 0, COUNT, 0, 4), NtStatus::INVALID_HANDLE);
    assert_eq!(call(u64::MAX - 1, 0, r, all, 0, COUNT, 0, 4), NtStatus::OBJECT_TYPE_MISMATCH);
    // The range (r1 `plain`, `past-end-*`, `before-start`, `huge-size`,
    // `null-base`, `freed`; r1 `base+1-fullsize`).
    for (b, s) in [
        (plain, PAGE_SIZE),
        (r, all + PAGE_SIZE),
        (r, all + 1),
        (r - PAGE_SIZE, 2 * PAGE_SIZE),
        (r, 1 << 46),
        (0, 0x1_0000),
        (r + 1, all),
        (r, u64::MAX),
        (GUEST_END, PAGE_SIZE),
    ] {
        assert_eq!(call(u64::MAX, 1, b, s, 0, COUNT, 0, 4), NtStatus::INVALID_PARAMETER_1, "{b:#x} {s:#x}");
    }
    // Then the outputs: NULL or unwritable array, count or granularity
    // (r1 `null-addrs`, `null-gran`, `null-addrs-reset`).
    assert_eq!(call(u64::MAX, 1, r, all, 0, COUNT, GRAN, 4), NtStatus::ACCESS_VIOLATION);
    assert_eq!(call(u64::MAX, 1, r, all, ADDRS, COUNT, 0, 4), NtStatus::ACCESS_VIOLATION);
    assert_eq!(call(u64::MAX, 1, r, all, ADDRS + 0x1000 - 8, COUNT, GRAN, 2), NtStatus::ACCESS_VIOLATION);
    assert_eq!(call(u64::MAX, 1, r, all, u64::MAX - 7, COUNT, GRAN, 2), NtStatus::ACCESS_VIOLATION);
    // Nothing was reset by any of them.
    assert_eq!(w.pages(r, all, r), [2, 3]);
    // The array exactly as long as the pages returned.
    w.m.write(ADDRS, &[0x5E; 0x1000]).unwrap();
    w.m.write_u64(COUNT, 2).unwrap();
    let st = get_write_watch(&w.vm, &w.m, (Handle::CURRENT_PROCESS, 1, r, all), (ADDRS + 0x1000 - 16, COUNT, GRAN));
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(w.m.read_pod(ARRAY.add(511)).unwrap(), r + 3 * PAGE_SIZE);
    assert_eq!(w.pages(r, all, r), Vec::<u64>::new());
}

#[test]
fn nt_get_write_watch_over_decommitted_and_reserved_pages() {
    let w = W::new();
    let base = w.vm.lock().unwrap().reserve_watched(None, 0x1_0000, Protect::ReadWrite, false).unwrap();
    assert_eq!(w.pages(base, 0x1_0000, base), Vec::<u64>::new(), "r1 `reserved-only`");
    w.vm.lock().unwrap().commit(base + 2 * PAGE_SIZE, 3 * PAGE_SIZE, Protect::ReadWrite).unwrap();
    assert_eq!(w.pages(base, 0x1_0000, base), Vec::<u64>::new(), "r1 `after-commit-2-4`");
    w.write(base, &[3, 4]);
    w.vm.lock().unwrap().decommit(base + 4 * PAGE_SIZE, PAGE_SIZE).unwrap();
    assert_eq!(w.pages(base, 0x1_0000, base), [3], "r1 `after-commit-2-4-write-3`, decommit");
    assert_eq!(w.pages(base + 4 * PAGE_SIZE, PAGE_SIZE, base), Vec::<u64>::new(), "r1 `decommitted-only`");
}

// ------------------------------------------------------------ D838: NtAllocateVirtualMemoryEx

/// Where the tests put the extended parameters and the requirements.
const PARAMS: u64 = 0x1002_0000;
const REQUIREMENTS: u64 = 0x1003_0000;

impl T {
    /// `NtAllocateVirtualMemoryEx` with the `(type word, value)` parameters
    /// at [`PARAMS`].
    fn alloc_ex(&mut self, base: u64, size: u64, ty: u32, prot: u32, params: &[(u64, u64)]) -> NtStatus {
        self.set(base, size);
        for (i, (word, value)) in params.iter().enumerate() {
            let at = PARAMS + 16 * i as u64;
            self.m.write_pod(GuestPtr::<u64>::new(at), word).unwrap();
            self.m.write_pod(GuestPtr::<u64>::new(at + 8), value).unwrap();
        }
        let array = if params.is_empty() { 0 } else { PARAMS };
        self.call(RawCall::new(
            Sysno::NtAllocateVirtualMemoryEx,
            &[u64::MAX, ARGS, SIZE.addr(), ty as u64, prot as u64, array, params.len() as u64],
        ))
    }

    /// Write a `MEM_ADDRESS_REQUIREMENTS` at [`REQUIREMENTS`]; its parameter.
    fn requirements(&self, lowest: u64, highest: u64, alignment: u64) -> (u64, u64) {
        for (i, v) in [lowest, highest, alignment].iter().enumerate() {
            self.m.write_pod(GuestPtr::<u64>::new(REQUIREMENTS + 8 * i as u64), v).unwrap();
        }
        (1, REQUIREMENTS)
    }
}

fn t_ex() -> T {
    let t = T::new();
    t.m.map(PARAMS, 0x100).map(REQUIREMENTS, 0x100);
    t
}

// Native run 48995863837, m11_filemem_probe (D838).
#[test]
fn allocate_ex_without_parameters_is_allocate() {
    let mut t = t_ex();
    let rw = MEM_RESERVE | MEM_COMMIT;
    assert_eq!(t.alloc_ex(0, 0x1_0000, rw, PAGE_READWRITE, &[]), NtStatus::SUCCESS);
    let (base, size) = t.out();
    assert!(base.is_multiple_of(0x1_0000) && size == 0x1_0000);
    assert_eq!(t.alloc_ex(0, 0, rw, PAGE_READWRITE, &[]), NtStatus::INVALID_PARAMETER, "size 0");
    assert_eq!(t.alloc_ex(0, 0x1000, rw, 0, &[]), NtStatus::INVALID_PAGE_PROTECTION, "protect 0");
    assert_eq!(t.alloc_ex(0, 0x1000, 0, PAGE_READWRITE, &[]), NtStatus::INVALID_PARAMETER, "type 0");
    assert_eq!(t.alloc_ex(0, 0x1000, MEM_COMMIT, PAGE_READWRITE, &[]), NtStatus::SUCCESS, "commit-only, no base");
    assert_eq!(t.alloc_ex(0, 0x1000, rw, PAGE_READWRITE, &[(5, 0)]), NtStatus::SUCCESS, "AttributeFlags 0");
    assert_eq!(t.alloc_ex(0, 0x1000, rw, PAGE_READWRITE, &[(5, 1)]), NtStatus::NOT_SUPPORTED, "AttributeFlags");
    assert_eq!(t.alloc_ex(0, 0x1000, rw, PAGE_READWRITE, &[(3, 4)]), NtStatus::NOT_SUPPORTED, "a partition");
}

#[test]
fn allocate_ex_parameter_shapes() {
    let mut t = t_ex();
    let rw = MEM_RESERVE | MEM_COMMIT;
    // A count with a NULL array.
    t.set(0, 0x1000);
    let null_array = RawCall::new(
        Sysno::NtAllocateVirtualMemoryEx,
        &[u64::MAX, ARGS, SIZE.addr(), rw as u64, PAGE_READWRITE as u64, 0, 1],
    );
    assert_eq!(t.call(null_array), NtStatus::INVALID_PARAMETER);
    for (what, params) in [
        ("type 0", vec![(0, 0)]),
        ("type 7 (Max)", vec![(7, 0)]),
        ("type 200", vec![(200, 0)]),
        ("reserved bits", vec![(1 | 1 << 8, REQUIREMENTS)]),
        ("node past a ULONG", vec![(2, 0x8000_0000_0000_0000)]),
        ("two requirements", vec![(1, REQUIREMENTS), (1, REQUIREMENTS)]),
    ] {
        t.requirements(0, 0, 0);
        assert_eq!(t.alloc_ex(0, 0x1000, rw, PAGE_READWRITE, &params), NtStatus::INVALID_PARAMETER, "{what}");
    }
    assert_eq!(t.alloc_ex(0, 0x1000, rw, PAGE_READWRITE, &[(1, 0)]), NtStatus::ACCESS_VIOLATION, "NULL requirements");
    assert_eq!(t.alloc_ex(0, 0x1000, rw, PAGE_READWRITE, &[(2, 0)]), NtStatus::SUCCESS, "node 0");
    let all_zero = t.requirements(0, 0, 0);
    assert_eq!(t.alloc_ex(0, 0x1000, rw, PAGE_READWRITE, &[all_zero]), NtStatus::SUCCESS, "zero requirements");
    // The in/out pointers.
    let null_base = RawCall::new(
        Sysno::NtAllocateVirtualMemoryEx,
        &[u64::MAX, 0, SIZE.addr(), rw as u64, PAGE_READWRITE as u64, 0, 0],
    );
    assert_eq!(t.call(null_base), NtStatus::ACCESS_VIOLATION);
    let null_size =
        RawCall::new(Sysno::NtAllocateVirtualMemoryEx, &[u64::MAX, ARGS, 0, rw as u64, PAGE_READWRITE as u64, 0, 0]);
    assert_eq!(t.call(null_size), NtStatus::ACCESS_VIOLATION);
    let other_process = RawCall::new(
        Sysno::NtAllocateVirtualMemoryEx,
        &[0x44, ARGS, SIZE.addr(), rw as u64, PAGE_READWRITE as u64, 0, 0],
    );
    t.set(0, 0x1000);
    assert_eq!(t.call(other_process), NtStatus::INVALID_HANDLE);
}

#[test]
fn allocate_ex_address_requirements() {
    let mut t = t_ex();
    let rw = MEM_RESERVE | MEM_COMMIT;
    let p = PAGE_READWRITE;
    // Alignment: 1 MiB and 1 GiB bases.
    for align in [0x1_0000u64, 0x10_0000, 0x4000_0000] {
        let r = t.requirements(0, 0, align);
        assert_eq!(t.alloc_ex(0, 0x1_0000, rw, p, &[r]), NtStatus::SUCCESS, "{align:#x}");
        let (base, size) = t.out();
        assert!(base.is_multiple_of(align) && size == 0x1_0000, "{base:#x}");
    }
    // A window: lowest 16 TiB, 4 GiB wide; highest 0x7fffffff.
    let r = t.requirements(0x1000_0000_0000, 0x1000_FFFF_FFFF, 0);
    assert_eq!(t.alloc_ex(0, 0x2_0000, rw, p, &[r]), NtStatus::SUCCESS);
    let (base, _) = t.out();
    assert!((0x1000_0000_0000..=0x1000_FFFE_0000).contains(&base));
    let r = t.requirements(0, 0x7FFF_FFFF, 0);
    assert_eq!(t.alloc_ex(0, 0x1_0000, rw, p, &[r]), NtStatus::SUCCESS);
    assert!(t.out().0 + 0x1_0000 <= 0x8000_0000);
    // A window holding exactly the size, then nothing left in it.
    let r = t.requirements(0x2000_0000_0000, 0x2000_0001_FFFF, 0);
    assert_eq!(t.alloc_ex(0, 0x2_0000, MEM_RESERVE, p, &[r]), NtStatus::SUCCESS);
    assert_eq!(t.out().0, 0x2000_0000_0000);
    assert_eq!(t.alloc_ex(0, 0x2_0000, MEM_RESERVE, p, &[r]), NtStatus::NO_MEMORY);
    for (what, low, high, align) in [
        ("alignment 4K", 0, 0, 0x1000),
        ("alignment 192K", 0, 0, 0x3_0000),
        ("highest not ending a granule", 0, 0x7FFF_F000, 0),
        ("lowest off the granularity", 0x1000, 0, 0),
        ("lowest above highest", 0x2_0000, 0x1_FFFF, 0),
        ("a 64K window for 128K", 0x10_0000, 0x10_FFFF, 0),
        ("highest past the user range", 0, 0xFFFF_FFFF_FFFF, 0),
    ] {
        let r = t.requirements(low, high, align);
        assert_eq!(t.alloc_ex(0, 0x2_0000, rw, p, &[r]), NtStatus::INVALID_PARAMETER, "{what}");
    }
    let r = t.requirements(0, 0, 0);
    assert_eq!(t.alloc_ex(0x100_0000, 0x1000, rw, p, &[r]), NtStatus::INVALID_PARAMETER, "a base with requirements");
    assert_eq!(t.alloc_ex(0, 0x1000, rw | MEM_WRITE_WATCH, p, &[r]), NtStatus::NOT_SUPPORTED);
}

#[test]
fn allocate_ex_placeholders() {
    let mut t = t_ex();
    let ph = MEM_RESERVE | MEM_RESERVE_PLACEHOLDER;
    assert_eq!(t.alloc_ex(0, 0x1_0000, ph, PAGE_NOACCESS, &[]), NtStatus::NOT_SUPPORTED, "valid, not supported");
    assert_eq!(t.alloc_ex(0, 0x1_0000, ph, PAGE_READWRITE, &[]), NtStatus::INVALID_PARAMETER, "read-write");
    let no_reserve = MEM_RESERVE_PLACEHOLDER;
    assert_eq!(t.alloc_ex(0, 0x1_0000, no_reserve, PAGE_NOACCESS, &[]), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.alloc_ex(0, 0x1_0000, ph | MEM_COMMIT, PAGE_NOACCESS, &[]), NtStatus::INVALID_PARAMETER);
    let replace = MEM_RESERVE | MEM_REPLACE_PLACEHOLDER;
    assert_eq!(t.alloc_ex(0x100_0000, 0x1_0000, replace, PAGE_READWRITE, &[]), NtStatus::NOT_SUPPORTED);
}

/// `NtReadVirtualMemory` of the current process (D988), as native run
/// 50495258775 shows it: the regions in the VA manager and, at the same
/// addresses, in mock guest memory.
struct R {
    vm: Mutex<Vm<MockHost>>,
    m: VecMemory,
    src: u64,
    dst: u64,
}

/// `*NumberOfBytesRead`.
const READ: u64 = ARGS;

impl R {
    fn new() -> R {
        let vm = Vm::new(MockHost::default(), GUEST_START, GUEST_END);
        let mut r = R { vm: Mutex::new(vm), m: VecMemory::new(), src: 0, dst: 0 };
        r.src = r.region(0x2000, Protect::ReadOnly, true);
        r.dst = r.region(0x2000, Protect::ReadWrite, true);
        r.m.map(ARGS, 0x100);
        let data: Vec<u8> = (0..0x2000u32).map(|i| i as u8).collect();
        r.m.write(r.src, &data).unwrap();
        r
    }

    /// A region, committed or reserved, mapped in mock memory too.
    fn region(&self, size: u64, p: Protect, commit: bool) -> u64 {
        let mut vm = self.vm.lock().unwrap();
        let at = if commit {
            vm.reserve_committed(None, size, MemType::Private, p)
        } else {
            vm.reserve(None, size, MemType::Private, p)
        }
        .unwrap();
        self.m.map(at, size as usize);
        at
    }

    /// The call through the decoder, `*NumberOfBytesRead` marked first:
    /// the status and what it was left holding.
    fn read(&self, process: Result<(), NtStatus>, address: u64, buffer: u64, length: u64, out: u64) -> (NtStatus, u64) {
        self.m.write_u64(READ, UNTOUCHED).unwrap();
        let c = RawCall::new(Sysno::NtReadVirtualMemory, &[u64::MAX, address, buffer, length, out]);
        let s = match nt_abi::local::decode(&c, &self.m) {
            Ok(LocalRequest::ReadVirtualMemory { address, buffer, length, bytes_read, .. }) => {
                read_virtual_memory(&self.vm, &self.m, process, (address, buffer, length, bytes_read))
            }
            other => panic!("{other:?}"),
        };
        (s, self.m.read_u64(READ).unwrap())
    }

    fn dst_untouched(&self) -> bool {
        self.m.read_vec(self.dst, 0x2000).unwrap().iter().all(|&b| b == 0)
    }
}

#[test]
fn read_virtual_memory_copies_whole_ranges_only() {
    let r = R::new();
    // rvm.image: all of it, the count written.
    assert_eq!(r.read(Ok(()), r.src, r.dst, 0x1000, READ), (NtStatus::SUCCESS, 0x1000));
    assert_eq!(r.m.read_vec(r.dst, 0x1000).unwrap(), r.m.read_vec(r.src, 0x1000).unwrap());
    // rvm.null_read_count, rvm.length0.
    assert_eq!(r.read(Ok(()), r.src + 1, r.dst, 0x10, 0).0, NtStatus::SUCCESS);
    assert_eq!(r.m.read_vec(r.dst, 1).unwrap(), [1]);
    assert_eq!(r.read(Ok(()), 0, 0, 0, READ), (NtStatus::SUCCESS, 0));
    // Nothing copied, 0 read, STATUS_PARTIAL_COPY: a reserved source
    // (rvm.into_reserved, rvm.reserved), one running past its region
    // (rvm.straddle), address 0 (rvm.address0), a read-only destination
    // (rvm.bad_destination).
    let r = R::new();
    let reserved = r.region(0x1000, Protect::ReadWrite, false);
    for (what, src, dst) in [
        ("reserved", reserved, r.dst),
        ("into reserved", r.src, reserved),
        ("straddle", r.src + 0x1000, r.dst),
        ("address 0", 0, r.dst),
        ("read-only destination", r.dst, r.src),
    ] {
        assert_eq!(r.read(Ok(()), src, dst, 0x2000, READ), (NtStatus::PARTIAL_COPY, 0), "{what}");
    }
    assert!(r.dst_untouched());
    // A destination that runs past the pages to write takes what fits
    // (native run 52106714478, D1417), one whose source does not all read
    // nothing.
    let ends = r.dst + 0x1FF0;
    assert_eq!(r.read(Ok(()), r.src, ends, 0x20, READ), (NtStatus::PARTIAL_COPY, 0x10));
    assert_eq!(r.m.read_vec(ends, 0x10).unwrap(), r.m.read_vec(r.src, 0x10).unwrap());
    r.m.write(ends, &[0; 0x10]).unwrap();
    assert_eq!(r.read(Ok(()), r.src + 0x1FF0, ends, 0x20, READ), (NtStatus::PARTIAL_COPY, 0));
    assert!(r.dst_untouched());
    // Ranges past the user space, before the handle (inferred, ReactOS).
    let bad = Err(NtStatus::INVALID_HANDLE);
    assert_eq!(r.read(bad, 0xFFFF_8000_0000_0000, r.dst, 8, READ), (NtStatus::ACCESS_VIOLATION, UNTOUCHED));
    assert_eq!(r.read(bad, r.src, u64::MAX - 4, 8, READ), (NtStatus::ACCESS_VIOLATION, UNTOUCHED));
    assert_eq!(r.read(bad, r.src, r.dst, u64::MAX, READ), (NtStatus::ACCESS_VIOLATION, UNTOUCHED));
    // An unwritable count, then the handle's status.
    assert_eq!(r.read(bad, r.src, r.dst, 8, 0xdead_0000).0, NtStatus::ACCESS_VIOLATION);
    assert_eq!(
        r.read(Err(NtStatus::OBJECT_TYPE_MISMATCH), r.src, r.dst, 8, READ),
        (NtStatus::OBJECT_TYPE_MISMATCH, UNTOUCHED)
    );
    // A page the VA manager has but guest memory faults on: stops there.
    let gone = {
        let mut vm = r.vm.lock().unwrap();
        vm.reserve_committed(None, 0x1000, MemType::Private, Protect::ReadWrite).unwrap()
    };
    assert_eq!(r.read(Ok(()), gone, r.dst, 0x1000, READ), (NtStatus::PARTIAL_COPY, 0));
    assert!(r.dst_untouched());
}

/// D1143: a 32-bit process's image views stay below its limit, and an i386
/// image is its own machine's.
#[test]
fn an_image_view_of_a_32_bit_process_lies_below_its_limit() {
    let mut t = T::new();
    let mut map = |machine: u16, preferred_base: u64, limit32: bool| {
        if limit32 {
            t.vm.set_limit32(0x7FFF_0000);
        }
        let plan = ViewPlan { base: None, offset: 0, size: 0x2000, limit: None };
        let pages = vec![2; 2];
        let image = ImageViewPlan { pages, preferred_base, relocs_stripped: false, machine, different_base_ok: false };
        let source = crate::testing::MockSource { tag: 1, held: None };
        let (base, _, status) = map_image_view(&mut t.vm, &plan, &image, source).unwrap();
        (base, status)
    };
    let (i386, amd64) = (pe::MACHINE_I386, pe::MACHINE_AMD64);
    assert_eq!(map(amd64, 0x1_8000_0000, false), (0x1_8000_0000, NtStatus::SUCCESS));
    assert_eq!(map(i386, 0x1000_0000, false), (0x1000_0000, NtStatus::IMAGE_MACHINE_TYPE_MISMATCH));
    assert_eq!(map(i386, 0x2000_0000, true), (0x2000_0000, NtStatus::SUCCESS));
    let (base, status) = map(amd64, 0x1_9000_0000, true);
    assert!(base < 0x7FFF_0000, "{base:#x}");
    assert_eq!(status, NtStatus::IMAGE_MACHINE_TYPE_MISMATCH);
    let (base, status) = map(i386, 0x2000_0000, true);
    assert!(base != 0x2000_0000 && base < 0x7FFF_0000);
    assert_eq!(status, NtStatus::IMAGE_NOT_AT_BASE);
}

/// `NtWriteVirtualMemory` of the current process (D1111, D1156): the read's
/// rules the other way, and what lies before the first page it may not write.
#[test]
fn write_virtual_memory_writes_up_to_the_first_page_it_may_not() {
    let r = R::new();
    let write = |process, address, buffer, length, out| {
        r.m.write_u64(READ, UNTOUCHED).unwrap();
        let c = RawCall::new(Sysno::NtWriteVirtualMemory, &[u64::MAX, address, buffer, length, out]);
        let Ok(LocalRequest::WriteVirtualMemory { address, buffer, length, bytes_written, .. }) =
            nt_abi::local::decode(&c, &r.m)
        else {
            panic!()
        };
        let s = write_virtual_memory(&r.vm, &r.m, process, (address, buffer, length, bytes_written));
        (s, r.m.read_u64(READ).unwrap())
    };
    let before = r.m.read_vec(r.src, 0x2000).unwrap();
    // A read-only target, a bad source.
    for (what, to, from) in [("read-only", r.src, r.dst), ("null", 0, r.src), ("source", r.dst, 0)] {
        assert_eq!(write(Ok(()), to, from, 0x2000, READ), (NtStatus::PARTIAL_COPY, 0), "{what}");
    }
    assert!(r.dst_untouched() && r.m.read_vec(r.src, 0x2000).unwrap() == before);
    assert_eq!(write(Ok(()), r.dst, u64::MAX - 4, 8, READ), (NtStatus::ACCESS_VIOLATION, UNTOUCHED));
    assert_eq!(write(Err(NtStatus::NOT_SUPPORTED), r.dst, r.src, 8, READ), (NtStatus::NOT_SUPPORTED, UNTOUCHED));
    assert_eq!(write(Ok(()), r.dst, r.src, 8, 0xdead_0000).0, NtStatus::ACCESS_VIOLATION);
    // A partly free target: the bytes before the free page.
    assert_eq!(write(Ok(()), r.dst + 0x1FF0, r.src, 0x20, READ), (NtStatus::PARTIAL_COPY, 0x10));
    assert_eq!(r.m.read_vec(r.dst + 0x1FF0, 0x10).unwrap(), before[..0x10]);
    assert_eq!(write(Ok(()), r.dst, r.src, 0x1000, READ), (NtStatus::SUCCESS, 0x1000));
    assert_eq!(r.m.read_vec(r.dst, 0x1000).unwrap(), before[..0x1000]);
    assert_eq!(write(Ok(()), r.dst + 0x1000, r.src, 1, 0).0, NtStatus::SUCCESS, "no count wanted");
}

/// The lock calls (D1111), decoded, on the VA manager.
#[test]
fn lock_and_unlock_virtual_memory() {
    let mut t = T::new();
    assert_eq!(t.alloc(0, 0x4000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), NtStatus::SUCCESS);
    let base = t.out().0;
    let mut call = |on: bool, process: u64, base: u64, size: u64, map_type: u64| {
        t.set(base, size);
        let nr = if on { Sysno::NtLockVirtualMemory } else { Sysno::NtUnlockVirtualMemory };
        let c = RawCall::new(nr, &[process, ARGS, SIZE.addr(), map_type]);
        let Ok(LocalRequest::LockVirtualMemory { lock: l, process, base_ptr, base, size_ptr, size, map_type }) =
            nt_abi::local::decode(&c, &t.m)
        else {
            panic!()
        };
        let r = lock(&mut t.vm, (l, map_type, 2), process, (base_ptr, base), (size_ptr, size));
        (nt_abi::complete(&r, &t.m).status, t.out())
    };
    let me = u64::MAX;
    assert_eq!(call(true, me, base + 0x10, 0x1000, 1), (NtStatus::SUCCESS, (base, 0x2000)), "rounded");
    assert_eq!(call(true, me, base, 0x1000, 1).0, NtStatus::WAS_LOCKED);
    assert_eq!(call(true, me, base, 0x3000, 1).0, NtStatus::WORKING_SET_QUOTA);
    assert_eq!(call(false, me, base, 0x3000, 1).0, NtStatus::NOT_LOCKED);
    assert_eq!(call(false, me, base, 0x2000, 1).0, NtStatus::SUCCESS);
    assert_eq!(call(true, 0, base, 1, 1).0, NtStatus::INVALID_HANDLE);
    for (map_type, want) in
        [(0, NtStatus::INVALID_PARAMETER), (4, NtStatus::INVALID_PARAMETER), (2, NtStatus::PRIVILEGE_NOT_HELD)]
    {
        assert_eq!(call(true, me, base, 1, map_type).0, want, "MapType {map_type}");
    }
    assert_eq!(lock_limit(204_800), 44);
    assert_eq!(lock_limit(0), 0);
    assert_eq!(advise(&mut t.vm, 9, base, 0x1000), NtStatus::INVALID_PARAMETER_1);
    let bad = Err(NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(prefetch(&mut t.vm, bad, &[]), NtStatus::OBJECT_TYPE_MISMATCH);
    let range = |size| nt_types::procinfo::MemoryRange { address: base, size };
    assert_eq!(prefetch(&mut t.vm, Ok(()), &[range(1), range(0)]), NtStatus::INVALID_PARAMETER);
    assert_eq!(prefetch(&mut t.vm, Ok(()), &[range(1)]), NtStatus::SUCCESS);
}
