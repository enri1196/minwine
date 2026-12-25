//! `NtQueryVirtualMemory`'s working-set and mapped-file-name classes
//! (D1118), which `K32QueryWorkingSet`, `K32QueryWorkingSetEx` and
//! `K32GetMappedFileName` ask.
//!
//! The working set is the guest's committed, accessible pages that the host
//! has in memory for this process (`/proc/self/pagemap`). The bits are
//! Learn's `PSAPI_WORKING_SET_BLOCK` and `PSAPI_WORKING_SET_EX_BLOCK`:
//!
//! - `Shared` is set for a file's page or a section's, which another process
//!   could map; a private page, or a private copy of an image's, is not
//!   shared. Only minwine's own DLLs are mapped from their files (D1064), so
//!   the program's images read as not shared.
//! - `ShareCount` is 0 for a page that is not shared (inferred), 1 when this
//!   process alone maps it, and 2 when others do. The host does not say how
//!   many without a privilege, so 2 is a lower bound.
//! - `Locked` is set for a page `VirtualLock` holds (D1111).
//! - `Node` and `LargePage` are 0: the host's huge pages are not the
//!   program's.
//!
//! A native run shows the statuses for short lengths and for memory without
//! a file (D1159); the check order is inferred.

use std::sync::Mutex;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, Plain, to_bytes};
use nt_abi::{NtReply, Output};
use nt_types::abi::{BuffPtr, UnicodeString};
use nt_types::layout::{GUEST_END, GUEST_START, PAGE_SIZE};
use nt_types::{Handle, NtStatus};
use sys::pagemap::PageState;

use crate::dispatch::lock;
use crate::vm::{Host, MemType, Protect, Vm, VmError};

/// `ShareCount`'s value for a page that others map too (a lower bound).
const SHARED_BY_OTHERS: u64 = 2;
/// The entries of an Ex array copied at once.
const EX_CHUNK: u64 = 256;
/// `sizeof(UNICODE_STRING)`.
const UNICODE_STRING: u64 = UnicodeString::SIZE as u64;

fn share_count(s: PageState) -> u64 {
    match (s.shareable, s.exclusive) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => SHARED_BY_OTHERS,
    }
}

/// `PSAPI_WORKING_SET_BLOCK`'s `Protection` (Learn's table).
fn block_protection(p: Protect) -> u64 {
    match p {
        Protect::NoAccess => 0,
        Protect::ReadOnly => 1,
        Protect::Execute => 2,
        Protect::ExecuteRead => 3,
        Protect::ReadWrite => 4,
        Protect::WriteCopy => 5,
        Protect::ExecuteReadWrite => 6,
        Protect::ExecuteWriteCopy => 7,
    }
}

/// `PSAPI_WORKING_SET_BLOCK`: Protection (5 bits), ShareCount (3), Shared
/// (1), Reserved (3), VirtualPage (52).
fn block(page: u64, p: Protect, s: PageState) -> u64 {
    block_protection(p) | share_count(s) << 5 | u64::from(s.shareable) << 8 | page
}

/// `PSAPI_WORKING_SET_EX_BLOCK` of a valid page: Valid (1 bit), ShareCount
/// (3), Win32Protection (11), Shared (1), Node (6), Locked (1).
fn ex_block(p: Protect, s: PageState, locked: bool) -> u64 {
    1 | share_count(s) << 1 | u64::from(p.to_win32()) << 4 | u64::from(s.shareable) << 15 | u64::from(locked) << 22
}

fn host_status(_: VmError) -> NtStatus {
    NtStatus::NOT_SUPPORTED
}

fn current(process: Handle) -> Result<(), NtStatus> {
    if process == Handle::CURRENT_PROCESS { Ok(()) } else { Err(NtStatus::INVALID_HANDLE) }
}

/// The size of the words a working-set query's caller sees: 32-bit code has
/// 4-byte blocks, the low half of the x64 ones, and only its own 4 GiB
/// (D1154).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    X64,
    X86,
}

impl Width {
    /// `sizeof(ULONG_PTR)`.
    fn word(self) -> usize {
        match self {
            Width::X64 => 8,
            Width::X86 => 4,
        }
    }

    /// The end of the memory the caller can address.
    fn end(self) -> u64 {
        match self {
            Width::X64 => GUEST_END,
            Width::X86 => 1 << 32,
        }
    }
}

/// Where a query answers: the buffer, its length and `ReturnLength`.
#[derive(Clone, Copy, Debug)]
pub struct Answer {
    pub buffer: u64,
    pub length: u64,
    pub return_length: Option<GuestPtr<u64>>,
}

impl Answer {
    /// `data` in the buffer, and `needed` in `ReturnLength`.
    fn reply(self, mem: &dyn GuestMemory, status: NtStatus, data: Vec<u8>, needed: u64) -> NtStatus {
        let mut outputs = vec![Output::new(self.buffer, data)];
        if let Some(rl) = self.return_length {
            outputs.push(Output::u64(rl, needed));
        }
        nt_abi::complete(&NtReply::Out { status, outputs }, mem).status
    }
}

/// `MemoryWorkingSetInformation`: the number of pages, then a block for
/// each, ascending. A buffer too short gets the number alone, with
/// `STATUS_INFO_LENGTH_MISMATCH` (`QueryWorkingSet`'s `ERROR_BAD_LENGTH`,
/// Learn) and no `ReturnLength` (D1159).
pub fn query<H: Host>(vm: &Mutex<Vm<H>>, mem: &dyn GuestMemory, process: Handle, w: Width, a: Answer) -> NtStatus {
    let word = w.word() as u64;
    let run = || -> Result<NtStatus, NtStatus> {
        current(process)?;
        if a.length < word {
            return Err(NtStatus::INFO_LENGTH_MISMATCH);
        }
        if !a.buffer.is_multiple_of(word) {
            return Err(NtStatus::DATATYPE_MISALIGNMENT);
        }
        let room = (a.length - word) / word;
        let mut count = 0u64;
        let mut blocks = Vec::new();
        lock(vm)
            .residents(GUEST_START..w.end(), |page, p, s| {
                count += 1;
                if count <= room {
                    blocks.push(block(page, p, s));
                }
            })
            .map_err(host_status)?;
        let status = if count <= room { NtStatus::SUCCESS } else { NtStatus::INFO_LENGTH_MISMATCH };
        let mut a = a;
        if !status.is_success() {
            blocks.clear();
            a.return_length = None;
        }
        let words = std::iter::once(count).chain(blocks);
        let data = words.flat_map(|v| v.to_le_bytes().into_iter().take(w.word())).collect();
        Ok(a.reply(mem, status, data, word + word * count))
    };
    run().unwrap_or_else(|s| s)
}

/// `MemoryWorkingSetExInformation`: the attributes of the page holding each
/// entry's address, 0 (not valid) for one that is not in the working set.
/// The length is of one entry at least, and what is left of it after the last
/// whole one is not used (D1159).
pub fn query_ex<H: Host>(vm: &Mutex<Vm<H>>, mem: &dyn GuestMemory, process: Handle, w: Width, a: Answer) -> NtStatus {
    // The address and the attributes.
    let entry = 2 * w.word() as u64;
    let run = || -> Result<NtStatus, NtStatus> {
        current(process)?;
        if a.length < entry {
            return Err(NtStatus::INFO_LENGTH_MISMATCH);
        }
        let length = a.length - a.length % entry;
        if !a.buffer.is_multiple_of(w.word() as u64) {
            return Err(NtStatus::DATATYPE_MISALIGNMENT);
        }
        let end = a.buffer.checked_add(length).ok_or(NtStatus::ACCESS_VIOLATION)?;
        let mut at = a.buffer;
        let mut chunk = Vec::new();
        while at < end {
            chunk.clear();
            chunk.resize((end - at).min(EX_CHUNK * entry) as usize, 0);
            mem.read(at, &mut chunk)?;
            {
                let vm = lock(vm);
                for entry in chunk.chunks_exact_mut(2 * w.word()) {
                    let (address, attributes) = entry.split_at_mut(w.word());
                    let mut wide = [0; 8];
                    wide[..address.len()].copy_from_slice(address);
                    let page = u64::from_le_bytes(wide) & !(PAGE_SIZE - 1);
                    let mut value = 0;
                    if (GUEST_START..GUEST_END).contains(&page) {
                        let locked = vm.is_locked(page);
                        vm.residents(page..page + PAGE_SIZE, |_, p, s| value = ex_block(p, s, locked))
                            .map_err(host_status)?;
                    }
                    attributes.copy_from_slice(&value.to_le_bytes()[..w.word()]);
                }
            }
            mem.write(at, &chunk)?;
            at += chunk.len() as u64;
        }
        if let Some(rl) = a.return_length {
            mem.write_u64(rl.addr(), length)?;
        }
        Ok(NtStatus::SUCCESS)
    };
    run().unwrap_or_else(|s| s)
}

/// What an address is mapped from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mapped {
    /// An image the loader mapped, at this base.
    Module(u64),
    /// A view of the file at this host path.
    File(Vec<u8>),
}

/// The file mapped at `address`: `STATUS_INVALID_ADDRESS` where nothing is
/// or for private memory, `STATUS_FILE_INVALID` for a view of a section
/// without a file, `STATUS_NOT_SUPPORTED` for a view of an image section,
/// whose file is not kept.
pub fn mapped<H: Host>(vm: &Vm<H>, address: u64) -> Result<Mapped, NtStatus> {
    match vm.region_at(address) {
        None | Some((_, _, MemType::Private)) => Err(NtStatus::INVALID_ADDRESS),
        Some((base, _, MemType::Image)) if vm.view_at(address).is_none() => Ok(Mapped::Module(base)),
        Some((_, _, MemType::Image)) => Err(NtStatus::NOT_SUPPORTED),
        Some((_, _, MemType::Mapped)) => {
            let (_, _, view) = vm.view_at(address).ok_or(NtStatus::INVALID_ADDRESS)?;
            H::source_path(&view.source).map(Mapped::File).ok_or(NtStatus::FILE_INVALID)
        }
    }
}

/// `MemoryMappedFilenameInformation`: `name`'s DOS path in device form, as a
/// `UNICODE_STRING` with its text, NUL-terminated, after it. A buffer short
/// of the structure is `STATUS_INFO_LENGTH_MISMATCH`, one short of the name
/// `STATUS_BUFFER_OVERFLOW`, both with nothing but the size written (D1159).
pub fn file_name<H: Host>(
    vm: &Mutex<Vm<H>>,
    mem: &dyn GuestMemory,
    (process, address): (Handle, u64),
    name: impl FnOnce(Mapped) -> Result<Vec<u16>, NtStatus>,
    a: Answer,
) -> NtStatus {
    let run = || -> Result<NtStatus, NtStatus> {
        current(process)?;
        if a.length >= UNICODE_STRING && !a.buffer.is_multiple_of(8) {
            return Err(NtStatus::DATATYPE_MISALIGNMENT);
        }
        let what = mapped(&lock(vm), address)?;
        name_answer(mem, &name(what)?, a)
    };
    run().unwrap_or_else(|s| s)
}

/// `MemoryMappedFilenameInformation`'s answer: the path `units`, behind its
/// `UNICODE_STRING`.
pub(crate) fn name_answer(mem: &dyn GuestMemory, units: &[u16], a: Answer) -> Result<NtStatus, NtStatus> {
        let bytes = u16::try_from(2 * units.len()).ok().filter(|n| *n < u16::MAX - 1).ok_or(NtStatus::NAME_TOO_LONG)?;
        let needed = UNICODE_STRING + u64::from(bytes) + 2;
        if a.length < needed {
            if let Some(rl) = a.return_length {
                mem.write_u64(rl.addr(), needed)?;
            }
            let short = a.length < UNICODE_STRING;
            return Err(if short { NtStatus::INFO_LENGTH_MISMATCH } else { NtStatus::BUFFER_OVERFLOW });
        }
        let mut data = to_bytes(&UnicodeString {
            length: bytes,
            maximum_length: bytes + 2,
            buffer: BuffPtr::new(a.buffer + UNICODE_STRING),
        });
        data.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        data.extend([0, 0]);
        Ok(a.reply(mem, NtStatus::SUCCESS, data, needed))
}

#[cfg(test)]
mod tests {
    use guest_mem::VecMemory;

    use super::*;
    use crate::testing::{MockHost, MockSource};

    const BUF: u64 = 0x1000_0000;
    /// The buffer as 8-byte words.
    const WORDS: GuestPtr<u64> = GuestPtr::new(BUF);
    const LEN: GuestPtr<u64> = GuestPtr::new(0x1001_0000);
    const ME: Handle = Handle::CURRENT_PROCESS;
    const PRIVATE: PageState = PageState { present: true, shareable: false, exclusive: true };
    const SHARED: PageState = PageState { present: true, shareable: true, exclusive: false };
    const ALONE: PageState = PageState { present: true, shareable: true, exclusive: true };

    /// Four committed pages (read-write, read-only, no access, read-write),
    /// all but the last in memory, and the reservation's base.
    fn setup() -> (Mutex<Vm<MockHost>>, VecMemory, u64) {
        let m = VecMemory::new();
        m.map(BUF, 0x3000).map(LEN.addr(), 8);
        let mut vm = Vm::new(MockHost::default(), GUEST_START, GUEST_END);
        let at = vm.reserve_committed(None, 4 * PAGE_SIZE, MemType::Private, Protect::ReadWrite).unwrap();
        vm.protect(at + PAGE_SIZE, PAGE_SIZE, Protect::ReadOnly).unwrap();
        vm.protect(at + 2 * PAGE_SIZE, PAGE_SIZE, Protect::NoAccess).unwrap();
        for (i, s) in [PRIVATE, SHARED, PRIVATE].into_iter().enumerate() {
            vm.host_mut_for_tests().resident.insert(at + i as u64 * PAGE_SIZE, s);
        }
        (Mutex::new(vm), m, at)
    }

    fn answer(buffer: u64, length: u64) -> Answer {
        Answer { buffer, length, return_length: Some(LEN) }
    }

    fn word(m: &VecMemory, i: usize) -> u64 {
        m.read_pod(WORDS.add(i)).unwrap()
    }

    #[test]
    fn the_working_set_lists_the_accessible_pages_in_memory() {
        let (vm, m, at) = setup();
        assert_eq!(query(&vm, &m, ME, Width::X64, answer(BUF, 24)), NtStatus::SUCCESS);
        assert_eq!(word(&m, 0), 2);
        assert_eq!(word(&m, 1), at | 4, "read-write, not shared");
        assert_eq!(word(&m, 2), (at + PAGE_SIZE) | 1 | 2 << 5 | 1 << 8, "read-only, shared by 2");
        assert_eq!(m.read_pod(LEN).unwrap(), 24);
        // Short of one page: the number alone.
        m.write(BUF + 8, &[0xAB; 8]).unwrap();
        assert_eq!(query(&vm, &m, ME, Width::X64, answer(BUF, 23)), NtStatus::INFO_LENGTH_MISMATCH);
        assert_eq!(m.read_pod(LEN).unwrap(), 24, "not written");
        assert_eq!((word(&m, 0), word(&m, 1)), (2, 0xABAB_ABAB_ABAB_ABAB));
    }

    #[test]
    fn the_working_set_refuses_bad_arguments() {
        let (vm, m, _) = setup();
        let q = |h, b, l| query(&vm, &m, h, Width::X64, answer(b, l));
        assert_eq!(q(Handle(0), BUF, 64), NtStatus::INVALID_HANDLE);
        assert_eq!(q(Handle::CURRENT_THREAD, BUF, 64), NtStatus::INVALID_HANDLE);
        assert_eq!(q(ME, BUF, 7), NtStatus::INFO_LENGTH_MISMATCH);
        assert_eq!(q(ME, BUF + 4, 64), NtStatus::DATATYPE_MISALIGNMENT);
        assert_eq!(q(ME, 0, u64::MAX), NtStatus::ACCESS_VIOLATION);
        assert_eq!(q(ME, BUF + 0x3000 - 8, 64), NtStatus::ACCESS_VIOLATION, "past the mapping");
    }

    #[test]
    fn the_ex_query_answers_each_address() {
        let (vm, m, at) = setup();
        let ask = [at + 5, at + PAGE_SIZE, at + 2 * PAGE_SIZE, at + 3 * PAGE_SIZE, 0, u64::MAX];
        for (i, a) in ask.iter().enumerate() {
            m.write_pod(WORDS.add(2 * i), a).unwrap();
            m.write_pod(WORDS.add(2 * i + 1), &u64::MAX).unwrap();
        }
        assert_eq!(query_ex(&vm, &m, ME, Width::X64, answer(BUF, 96)), NtStatus::SUCCESS);
        let got: Vec<u64> = (0..6).map(|i| word(&m, 2 * i + 1)).collect();
        assert_eq!(got, [1 | 4 << 4, 1 | 2 << 1 | 2 << 4 | 1 << 15, 0, 0, 0, 0]);
        assert_eq!(word(&m, 0), at + 5, "the address stays");
        vm.lock().unwrap().host_mut_for_tests().resident.insert(at, ALONE);
        assert_eq!(query_ex(&vm, &m, ME, Width::X64, answer(BUF, 16)), NtStatus::SUCCESS);
        assert_eq!(word(&m, 1), 1 | 1 << 1 | 4 << 4 | 1 << 15);
        vm.lock().unwrap().lock_pages(at, PAGE_SIZE, 1).unwrap();
        assert_eq!(query_ex(&vm, &m, ME, Width::X64, answer(BUF, 16)), NtStatus::SUCCESS);
        assert_eq!(word(&m, 1), 1 | 1 << 1 | 4 << 4 | 1 << 15 | 1 << 22, "locked");
        // More than one chunk.
        assert_eq!(query_ex(&vm, &m, ME, Width::X64, answer(BUF, 0x3000)), NtStatus::SUCCESS);
    }

    #[test]
    fn a_32_bit_caller_gets_4_byte_blocks_of_its_own_memory() {
        let (vm, m, at) = setup();
        assert!(at < 1 << 32);
        let high = {
            let mut vm = vm.lock().unwrap();
            let high =
                vm.reserve_committed(Some(0x2_0000_0000), PAGE_SIZE, MemType::Private, Protect::ReadWrite).unwrap();
            vm.host_mut_for_tests().resident.insert(high, PRIVATE);
            high
        };
        /// The buffer 4 bytes in: not 8-aligned.
        const AT: GuestPtr<u32> = GuestPtr::new(BUF + 4);
        let u32s = |n| (0..n).map(|i| m.read_pod(AT.add(i)).unwrap()).collect::<Vec<_>>();
        // Nothing past the length.
        m.write(BUF, &[0xAB; 32]).unwrap();
        assert_eq!(query(&vm, &m, ME, Width::X86, answer(AT.addr(), 12)), NtStatus::SUCCESS);
        let next = (at + PAGE_SIZE) as u32;
        assert_eq!(u32s(4), [2, at as u32 | 4, next | 1 | 2 << 5 | 1 << 8, 0xABAB_ABAB]);
        assert_eq!(m.read_pod(LEN).unwrap(), 12);
        assert_eq!(query(&vm, &m, ME, Width::X64, answer(BUF, 64)), NtStatus::SUCCESS);
        assert_eq!((word(&m, 0), word(&m, 3)), (3, high | 4), "64-bit code sees the page past 4 GiB");
        assert_eq!(query(&vm, &m, ME, Width::X86, answer(BUF, 11)), NtStatus::INFO_LENGTH_MISMATCH);
        assert_eq!(m.read_u32(BUF).unwrap(), 2);
        assert_eq!(query(&vm, &m, ME, Width::X86, answer(BUF, 3)), NtStatus::INFO_LENGTH_MISMATCH);
        assert_eq!(query(&vm, &m, ME, Width::X86, answer(BUF + 2, 12)), NtStatus::DATATYPE_MISALIGNMENT);
        // The Ex query: 8-byte entries.
        for (i, a) in [at as u32 + 5, 7, next, 7, u32::MAX, 7].into_iter().enumerate() {
            m.write_pod(AT.add(i), &a).unwrap();
        }
        assert_eq!(query_ex(&vm, &m, ME, Width::X86, answer(AT.addr(), 24)), NtStatus::SUCCESS);
        assert_eq!(u32s(6), [at as u32 + 5, 1 | 4 << 4, next, 1 | 2 << 1 | 2 << 4 | 1 << 15, u32::MAX, 0]);
        assert_eq!(m.read_pod(LEN).unwrap(), 24);
        assert_eq!(query_ex(&vm, &m, ME, Width::X86, answer(BUF, 7)), NtStatus::INFO_LENGTH_MISMATCH);
        assert_eq!(query_ex(&vm, &m, ME, Width::X86, answer(BUF, 12)), NtStatus::SUCCESS);
        assert_eq!(m.read_pod(LEN).unwrap(), 8);
        assert_eq!(query_ex(&vm, &m, ME, Width::X86, answer(BUF + 1, 8)), NtStatus::DATATYPE_MISALIGNMENT);
    }

    #[test]
    fn the_ex_query_refuses_bad_arguments() {
        let (vm, m, _) = setup();
        let q = |h, b, l| query_ex(&vm, &m, h, Width::X64, answer(b, l));
        assert_eq!(q(Handle(4), BUF, 16), NtStatus::INVALID_HANDLE);
        for l in [0, 1, 8, 15] {
            assert_eq!(q(ME, BUF, l), NtStatus::INFO_LENGTH_MISMATCH, "{l}");
        }
        m.write(BUF, &[0xAB; 40]).unwrap();
        for l in [16, 17, 24, 31] {
            assert_eq!(q(ME, BUF, l), NtStatus::SUCCESS, "{l}");
            assert_eq!((word(&m, 1), word(&m, 3)), (0, 0xABAB_ABAB_ABAB_ABAB), "one entry");
        }
        assert_eq!(q(ME, BUF + 1, 16), NtStatus::DATATYPE_MISALIGNMENT);
        assert_eq!(q(ME, 0, 16), NtStatus::ACCESS_VIOLATION);
        assert_eq!(q(ME, BUF, u64::MAX - 15), NtStatus::ACCESS_VIOLATION, "a huge length");
        assert_eq!(q(ME, BUF + 0x3000 - 16, 32), NtStatus::ACCESS_VIOLATION, "past the mapping");
    }

    #[test]
    fn a_mapped_file_is_named_in_device_form() {
        let (vm, m, private) = setup();
        let file = std::fs::File::open("/proc/self/exe").unwrap();
        let link = std::fs::read_link("/proc/self/exe").unwrap().into_os_string().into_encoded_bytes();
        let held = |b| MockSource { tag: 0, held: Some(std::sync::Arc::new(b)) };
        let (of_file, paged, image) = {
            let mut vm = vm.lock().unwrap();
            let f = held(sys::mm::Backing::of_file(&file).unwrap());
            let p = held(sys::mm::Backing::anonymous(PAGE_SIZE).unwrap());
            let f = vm.map_view(None, PAGE_SIZE, Protect::ReadOnly, f, 0, true).unwrap().0;
            let p = vm.map_view(None, PAGE_SIZE, Protect::ReadOnly, p, 0, true).unwrap().0;
            (f, p, vm.reserve(None, PAGE_SIZE, MemType::Image, Protect::ExecuteWriteCopy).unwrap())
        };
        let name = |w| {
            let dos = match w {
                Mapped::Module(b) => format!("C:\\m{}", u8::from(b == image)),
                Mapped::File(p) => format!("z:\\{}", p == link),
            };
            Ok(nt_layer::vfs::Root::device_path(&dos).unwrap().encode_utf16().collect())
        };
        let q = |h, at, b, l| file_name(&vm, &m, (h, at), name, answer(b, l));
        assert_eq!(q(ME, image + 9, BUF, 0x200), NtStatus::SUCCESS);
        let text = "\\Device\\HarddiskVolume1\\m1\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let mut got = vec![0; text.len()];
        m.read(BUF + 16, &mut got).unwrap();
        assert_eq!(got, text);
        assert_eq!(m.read_u32(BUF).unwrap(), 52 | 54 << 16);
        assert_eq!(word(&m, 1), BUF + 16);
        assert_eq!(m.read_pod(LEN).unwrap(), 16 + 54);
        assert_eq!(q(ME, image, BUF, 16 + 54), NtStatus::SUCCESS);
        assert_eq!(q(ME, of_file, BUF, 0x200), NtStatus::SUCCESS);
        assert_eq!(m.read_u32(BUF).unwrap() & 0xFFFF, 2 * "\\Device\\HarddiskVolume2\\true".len() as u32);
        // What has no file.
        assert_eq!(q(ME, private, BUF, 0x200), NtStatus::INVALID_ADDRESS);
        assert_eq!(q(ME, 0, BUF, 0x200), NtStatus::INVALID_ADDRESS);
        assert_eq!(q(ME, paged, BUF, 0x200), NtStatus::FILE_INVALID);
        // Bad arguments.
        assert_eq!(q(Handle(0), image, BUF, 0x200), NtStatus::INVALID_HANDLE);
        for l in [0, 15] {
            m.write(LEN.addr(), &[0; 8]).unwrap();
            assert_eq!(q(ME, image, BUF, l), NtStatus::INFO_LENGTH_MISMATCH);
            assert_eq!(m.read_pod(LEN).unwrap(), 16 + 54);
        }
        m.write(LEN.addr(), &[0; 8]).unwrap();
        assert_eq!(q(ME, image, BUF, 16 + 53), NtStatus::BUFFER_OVERFLOW);
        assert_eq!(m.read_pod(LEN).unwrap(), 16 + 54);
        assert_eq!(q(ME, image, BUF + 2, 0x200), NtStatus::DATATYPE_MISALIGNMENT);
        assert_eq!(q(ME, image, 0, 0x200), NtStatus::ACCESS_VIOLATION);
    }
}
