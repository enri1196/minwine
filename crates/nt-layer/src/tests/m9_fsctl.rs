//! M9 Task 17 (D302): `NtFsControlFile` on files (the sparse flag, zeroed
//! and allocated ranges, the reparse and compression queries, the private
//! range copy), the sparse attribute in the information classes, listings
//! and opens, and `FileValidDataLengthInformation`. Calls go through the
//! real decoder over mock memory.

use nt_types::abi::{
    DuplicateExtentsData, FileAllocatedRangeBuffer, FileAttributeTagInformation, FileBasicInformation,
    FileDirectoryInformation, FileNetworkOpenInformation, FileZeroDataInformation, Plain,
};
use nt_types::file::{attribute as attr, fsctl, info_class as ic};
use nt_types::sync::event;

use super::*;
use crate::sync::SyncBackend;

const IN: u64 = BUF + 0xA000;
const OUTB: u64 = BUF + 0xB000;
const U: u64 = fsctl::SPARSE_UNIT;
const FILE: &str = r"\??\C:\work\sp.bin";

impl T {
    /// `NtFsControlFile` with `input` at `IN`, `out_len` bytes at `OUTB`.
    fn control(&mut self, h: Handle, code: u32, input: &[u8], out_len: u64) -> NtStatus {
        self.fsctl_with(h, 0, code, input, out_len)
    }

    fn fsctl_with(&mut self, h: Handle, event: u64, code: u32, input: &[u8], out_len: u64) -> NtStatus {
        self.m.write(IN, input).unwrap();
        let input_ptr = if input.is_empty() { 0 } else { IN };
        self.m.write_u64(IOSB, u64::MAX).unwrap();
        self.m.write_pod(information(IOSB), &u64::MAX).unwrap();
        self.call(RawCall::new(
            Sysno::NtFsControlFile,
            &[
                h.0,
                event,
                0,
                0,
                IOSB,
                code as u64,
                input_ptr,
                input.len() as u64,
                if out_len == 0 { 0 } else { OUTB },
                out_len,
            ],
        ))
    }

    /// A file of `units` 64 KiB units of nonzero data, open read/write.
    fn data_file(&mut self, units: u64) -> Handle {
        let (s, h) = self.create(0, FILE, RW, disp::FILE_OVERWRITE_IF, SYNC | opt::FILE_NON_DIRECTORY_FILE);
        assert_eq!(s, NtStatus::SUCCESS);
        let chunk: Vec<u8> = (0..U).map(|i| (i % 251) as u8 + 1).collect();
        for u in 0..units {
            assert_eq!(self.write(h, &chunk, Some((u * U) as i64)), NtStatus::SUCCESS);
        }
        h
    }

    /// Set the flag; false if the host filesystem has no user xattrs.
    fn make_sparse(&mut self, h: Handle) -> bool {
        match self.control(h, fsctl::SET_SPARSE, &[], 0) {
            NtStatus::SUCCESS => true,
            NtStatus::INVALID_DEVICE_REQUEST => false,
            s => panic!("FSCTL_SET_SPARSE: {s:?}"),
        }
    }

    fn attributes_of(&mut self, h: Handle) -> u32 {
        assert_eq!(self.query_file(h, ic::FILE_BASIC_INFORMATION, 40), NtStatus::SUCCESS);
        self.buf::<FileBasicInformation>().file_attributes
    }

    fn ranges(&mut self, h: Handle, off: i64, len: i64, out_len: u64) -> (NtStatus, Vec<(i64, i64)>) {
        let input = guest_mem::to_bytes(&FileAllocatedRangeBuffer { file_offset: off, length: len });
        let s = self.control(h, fsctl::QUERY_ALLOCATED_RANGES, &input, out_len);
        let n = if s.is_error() { 0 } else { self.info() as usize / FileAllocatedRangeBuffer::SIZE };
        let v = (0..n)
            .map(|i| {
                let r = self.m.read_pod(GuestPtr::<FileAllocatedRangeBuffer>::new(OUTB).add(i)).unwrap();
                (r.file_offset, r.length)
            })
            .collect();
        (s, v)
    }

    fn zero(&mut self, h: Handle, from: i64, beyond: i64) -> NtStatus {
        let input = guest_mem::to_bytes(&FileZeroDataInformation { file_offset: from, beyond_final_zero: beyond });
        self.control(h, fsctl::SET_ZERO_DATA, &input, 0)
    }
}

fn host(t: &T) -> std::path::PathBuf {
    t._dirs.path("work/sp.bin")
}

#[test]
fn the_sparse_flag_needs_write_access_and_shows_in_every_attribute_query() {
    let mut t = T::new("fsctl-flag");
    let h = t.data_file(2);
    assert_eq!(t.attributes_of(h), attr::ARCHIVE);
    // A read-only handle may not set it; one with write-attributes may.
    let ro = t.open(FILE, acc::FILE_READ_DATA | acc::FILE_READ_ATTRIBUTES);
    assert_eq!(t.control(ro, fsctl::SET_SPARSE, &[], 0), NtStatus::ACCESS_DENIED);
    let wa = t.open(FILE, acc::FILE_WRITE_ATTRIBUTES);
    if !t.make_sparse(wa) {
        return; // no user xattrs on this host filesystem
    }
    assert_eq!(t.info(), 0, "no output");
    assert_eq!(t.attributes_of(h), attr::ARCHIVE | attr::SPARSE_FILE, "every handle sees it");
    assert_eq!(t.control(h, fsctl::SET_SPARSE, &[1], 0), NtStatus::SUCCESS, "again");
    // FileAttributeTagInformation, network-open, the path query.
    assert_eq!(t.query_file(h, ic::FILE_ATTRIBUTE_TAG_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileAttributeTagInformation>().file_attributes, attr::ARCHIVE | attr::SPARSE_FILE);
    t.set_name(0, FILE);
    assert_eq!(t.call(RawCall::new(Sysno::NtQueryFullAttributesFile, &[OA, BUF])), NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileNetworkOpenInformation>().file_attributes, attr::ARCHIVE | attr::SPARSE_FILE);
    // A listing.
    let d = t.open(r"\??\C:\work", acc::FILE_LIST_DIRECTORY);
    t.set_name(0, "sp.bin");
    let s = t.call(RawCall::new(
        Sysno::NtQueryDirectoryFile,
        &[d.0, 0, 0, 0, IOSB, BUF, 0x1000, ic::FILE_DIRECTORY_INFORMATION as u64, 1, NAME, 1],
    ));
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.buf::<FileDirectoryInformation>().file_attributes, attr::ARCHIVE | attr::SPARSE_FILE, "listed");
    // FileBasicInformation's attributes neither set nor clear it.
    let basic = FileBasicInformation { file_attributes: attr::NORMAL, ..Default::default() };
    t.m.write_pod(GuestPtr::new(BUF + 0x9000), &basic).unwrap();
    let call =
        RawCall::new(Sysno::NtSetInformationFile, &[h.0, IOSB, BUF + 0x9000, 40, ic::FILE_BASIC_INFORMATION as u64]);
    assert_eq!(t.call(call), NtStatus::SUCCESS);
    assert_eq!(t.attributes_of(h) & attr::SPARSE_FILE, attr::SPARSE_FILE);
    // A first input byte of 0 clears it.
    assert_eq!(t.control(h, fsctl::SET_SPARSE, &[0], 0), NtStatus::SUCCESS);
    assert_eq!(t.attributes_of(h), attr::ARCHIVE);
    // A directory.
    assert_eq!(t.control(d, fsctl::SET_SPARSE, &[], 0), NtStatus::INVALID_PARAMETER);
}

#[test]
fn overwrites_that_may_create_clear_the_flag_and_renames_keep_it() {
    let mut t = T::new("fsctl-opens");
    let h = t.data_file(1);
    if !t.make_sparse(h) {
        return;
    }
    t.close(h);
    for (disposition, kept) in [
        (disp::FILE_OPEN, true),
        (disp::FILE_OPEN_IF, true),
        (disp::FILE_OVERWRITE, true),
        (disp::FILE_OVERWRITE_IF, false),
    ] {
        let h = t.data_file(1);
        assert!(t.make_sparse(h));
        t.close(h);
        let (s, h) = t.create(0, FILE, RW, disposition, SYNC | opt::FILE_NON_DIRECTORY_FILE);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!(t.attributes_of(h) & attr::SPARSE_FILE != 0, kept, "disposition {disposition}");
        t.close(h);
    }
    let h = t.data_file(1);
    assert!(t.make_sparse(h));
    t.close(h);
    let (s, h) = t.create(0, FILE, RW, disp::FILE_SUPERSEDE, SYNC | opt::FILE_NON_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.attributes_of(h), attr::ARCHIVE, "superseded");
    assert!(t.make_sparse(h));
    t.close(h);
    std::fs::rename(host(&t), t._dirs.path("work/moved.bin")).unwrap();
    let m = t.open(r"\??\C:\work\moved.bin", acc::FILE_READ_ATTRIBUTES);
    assert_eq!(t.attributes_of(m), attr::ARCHIVE | attr::SPARSE_FILE, "the inode keeps it");
}

#[test]
fn zeroing_frees_whole_units_of_a_sparse_file_only_and_ranges_report_them() {
    let mut t = T::new("fsctl-zero");
    let h = t.data_file(8);
    // An ordinary file: zeros, still one range.
    assert_eq!(t.zero(h, U as i64, 2 * U as i64), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0);
    let (s, d) = t.read(h, 16, Some(U as i64));
    assert_eq!((s, d), (NtStatus::SUCCESS, vec![0; 16]));
    assert_eq!(t.ranges(h, 0, 8 * U as i64, 64), (NtStatus::SUCCESS, vec![(0, 8 * U as i64)]));
    let h = t.data_file(8);
    if !t.make_sparse(h) {
        return;
    }
    let before = std::fs::metadata(host(&t)).map(|m| std::os::unix::fs::MetadataExt::blocks(&m)).unwrap();
    // Inside one unit: zeros written, nothing freed.
    assert_eq!(t.zero(h, 100, 5000), NtStatus::SUCCESS);
    assert_eq!(t.ranges(h, 0, 8 * U as i64, 64), (NtStatus::SUCCESS, vec![(0, 8 * U as i64)]));
    assert_eq!(t.read(h, 4900, Some(100)).1, vec![0; 4900]);
    // [U/2, 3U + 100): only [U, 3U) is freed (r2's rule).
    assert_eq!(t.zero(h, (U / 2) as i64, (3 * U + 100) as i64), NtStatus::SUCCESS);
    let (s, r) = t.ranges(h, 0, 8 * U as i64, 64);
    assert_eq!(s, NtStatus::SUCCESS);
    if r.len() == 1 {
        return; // no punch-hole support on this host filesystem
    }
    assert_eq!(r, vec![(0, U as i64), (3 * U as i64, 5 * U as i64)]);
    let after = std::fs::metadata(host(&t)).map(|m| std::os::unix::fs::MetadataExt::blocks(&m)).unwrap();
    assert!(after < before, "blocks freed");
    assert_eq!(t.read(h, 16, Some((U / 2) as i64)).1, vec![0; 16]);
    assert_eq!(t.read(h, 16, Some((2 * U) as i64)).1, vec![0; 16]);
    assert_eq!(t.read(h, 1, Some((3 * U + 100) as i64)).1, vec![101], "the pattern restarts each unit");
    // The allocation size follows the host's blocks, in units.
    assert_eq!(t.query_file(h, ic::FILE_STANDARD_INFORMATION, 24), NtStatus::SUCCESS);
    let alloc = t.m.read_u64(BUF).unwrap();
    assert_eq!(alloc % U, 0);
    assert!(alloc <= 6 * U, "{alloc}");
    // Queries are cut to the range and the end of file; a query inside a
    // hole is empty.
    assert_eq!(t.ranges(h, 1000, 3000, 64).1, vec![(1000, 3000)]);
    assert_eq!(t.ranges(h, (U + 5) as i64, 100, 64), (NtStatus::SUCCESS, vec![]));
    assert_eq!(t.ranges(h, (2 * U) as i64, i64::MAX - (2 * U) as i64, 64).1, vec![(3 * U as i64, 5 * U as i64)]);
    assert_eq!(t.ranges(h, 100 * U as i64, 10, 64), (NtStatus::SUCCESS, vec![]), "past the end");
    // More ranges than fit: the first, STATUS_BUFFER_OVERFLOW.
    assert_eq!(t.ranges(h, 0, 8 * U as i64, 16), (NtStatus::BUFFER_OVERFLOW, vec![(0, U as i64)]));
    assert_eq!(t.ranges(h, 0, 8 * U as i64, 24), (NtStatus::BUFFER_OVERFLOW, vec![(0, U as i64)]));
    // A write into the hole allocates its unit.
    assert_eq!(t.write(h, b"data", Some((U + 100) as i64)), NtStatus::SUCCESS);
    assert_eq!(t.ranges(h, 0, 8 * U as i64, 64).1, vec![(0, 2 * U as i64), (3 * U as i64, 5 * U as i64)]);
    // Extending allocates nothing.
    let mut eof = (64 * U).to_le_bytes().to_vec();
    t.m.write(BUF + 0x9000, &eof).unwrap();
    let call = RawCall::new(
        Sysno::NtSetInformationFile,
        &[h.0, IOSB, BUF + 0x9000, 8, ic::FILE_END_OF_FILE_INFORMATION as u64],
    );
    assert_eq!(t.call(call), NtStatus::SUCCESS);
    assert_eq!(t.ranges(h, 0, 64 * U as i64, 64).1, vec![(0, 2 * U as i64), (3 * U as i64, 5 * U as i64)]);
    // Zeroing past the end changes no size.
    assert_eq!(t.zero(h, 100 * U as i64, 200 * U as i64), NtStatus::SUCCESS);
    assert_eq!(std::fs::metadata(host(&t)).unwrap().len(), 64 * U);
    eof.clear();
    // Clearing the flag allocates the holes; the data reads the same.
    assert_eq!(t.control(h, fsctl::SET_SPARSE, &[0], 0), NtStatus::SUCCESS);
    assert_eq!(t.ranges(h, 0, 64 * U as i64, 64).1, vec![(0, 64 * U as i64)]);
    assert_eq!(t.read(h, 16, Some((2 * U) as i64)).1, vec![0; 16]);
}

#[test]
fn control_codes_refuse_bad_arguments_with_the_statuses_windows_gives() {
    let mut t = T::new("fsctl-args");
    let h = t.data_file(1);
    // Both inputs: FILE_ALLOCATED_RANGE_BUFFER has the same two `i64`s.
    let range = |a: i64, b: i64| guest_mem::to_bytes(&FileZeroDataInformation { file_offset: a, beyond_final_zero: b });
    // FSCTL_SET_ZERO_DATA.
    assert_eq!(t.zero(h, 5000, 100), NtStatus::INVALID_PARAMETER, "reversed");
    assert_eq!(t.zero(h, -5, 100), NtStatus::INVALID_PARAMETER, "negative");
    assert_eq!(t.zero(h, 100, 100), NtStatus::SUCCESS, "empty");
    assert_eq!(t.control(h, fsctl::SET_ZERO_DATA, &range(0, 1)[..8], 0), NtStatus::INVALID_PARAMETER, "short");
    assert_eq!(t.control(h, fsctl::SET_ZERO_DATA, &[range(0, 1), vec![0; 8]].concat(), 0), NtStatus::SUCCESS, "long");
    let ro = t.open(FILE, acc::FILE_READ_DATA);
    assert_eq!(t.zero(ro, 0, 10), NtStatus::ACCESS_DENIED);
    // FSCTL_QUERY_ALLOCATED_RANGES.
    assert_eq!(t.ranges(ro, 0, 10, 16).0, NtStatus::SUCCESS, "read access suffices");
    let wa = t.open(FILE, acc::FILE_WRITE_ATTRIBUTES);
    assert_eq!(t.ranges(wa, 0, 10, 16).0, NtStatus::ACCESS_DENIED);
    assert_eq!(t.ranges(h, -1, 10, 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ranges(h, 0, -1, 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ranges(h, i64::MAX - 10, 100, 16).0, NtStatus::INVALID_PARAMETER, "overflow");
    assert_eq!(t.ranges(h, 0, 10, 8).0, NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.control(h, fsctl::QUERY_ALLOCATED_RANGES, &range(0, 10)[..8], 16), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ranges(h, 0, 0, 16), (NtStatus::SUCCESS, vec![]));
    let d = t.open(r"\??\C:\work", acc::FILE_LIST_DIRECTORY | acc::FILE_READ_DATA);
    assert_eq!(t.ranges(d, 0, 10, 16).0, NtStatus::INVALID_PARAMETER, "a directory");
    assert_eq!(t.zero(d, 0, 10), NtStatus::INVALID_PARAMETER);
    // The output buffer outside the mapping faults at publication.
    t.m.write(IN, &range(0, 10)).unwrap();
    let call = RawCall::new(
        Sysno::NtFsControlFile,
        &[h.0, 0, 0, 0, IOSB, fsctl::QUERY_ALLOCATED_RANGES as u64, IN, 16, RO, 16],
    );
    assert_eq!(t.call(call), NtStatus::ACCESS_VIOLATION);
    // An unmapped input fails at decode.
    let call = RawCall::new(Sysno::NtFsControlFile, &[h.0, 0, 0, 0, IOSB, fsctl::SET_ZERO_DATA as u64, RO, 16, 0, 0]);
    assert_eq!(t.call(call), NtStatus::ACCESS_VIOLATION);
    // Other codes.
    assert_eq!(t.control(h, fsctl::GET_REPARSE_POINT, &[], 64), NtStatus::NOT_A_REPARSE_POINT);
    assert_eq!(t.control(h, fsctl::GET_COMPRESSION, &[], 2), NtStatus::SUCCESS);
    assert_eq!((t.info(), t.m.read_vec(OUTB, 2).unwrap()), (2, vec![0, 0]));
    assert_eq!(t.control(h, fsctl::GET_COMPRESSION, &[], 1), NtStatus::BUFFER_TOO_SMALL);
    for code in [0x0009_8344 /* FSCTL_DUPLICATE_EXTENTS_TO_FILE */, 0x0009_3C00, 0] {
        assert_eq!(t.control(h, code, &[], 0), NtStatus::INVALID_DEVICE_REQUEST, "{code:#x}");
    }
    // Handles: a bad one, a pseudo-handle, an event.
    assert_eq!(t.control(Handle(0x1234), fsctl::SET_SPARSE, &[], 0), NtStatus::INVALID_HANDLE);
    assert_eq!(t.control(Handle::CURRENT_PROCESS, fsctl::SET_SPARSE, &[], 0), NtStatus::OBJECT_TYPE_MISMATCH);
}

#[test]
fn a_control_request_with_an_event_sets_it_and_completes_at_once() {
    let mut t = T::new("fsctl-event");
    let h = t.data_file(1);
    let call = RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, event::NOTIFICATION as u64, 0]);
    assert_eq!(t.call(call), NtStatus::SUCCESS);
    let e = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.fsctl_with(h, e.0, fsctl::GET_COMPRESSION, &[], 2), NtStatus::SUCCESS);
    let Ok(Object::Sync(s)) = t.b.handles().get(e).map(|x| x.object.clone()) else { panic!("an event") };
    assert!(t.b.engine().read_event(&s.obj).unwrap().1, "set");
    assert_eq!(t.m.read_u32(IOSB).unwrap(), 0);
    assert_eq!(t.fsctl_with(h, 0x5678, fsctl::GET_COMPRESSION, &[], 2), NtStatus::INVALID_HANDLE, "a bad event");
}

#[test]
fn the_private_range_copy_checks_both_files_and_copies_exactly() {
    let mut t = T::new("fsctl-copy");
    let src = t.data_file(3);
    let (s, dst) = t.create(0, r"\??\C:\work\dst.bin", RW, disp::FILE_CREATE, SYNC | opt::FILE_NON_DIRECTORY_FILE);
    assert_eq!(s, NtStatus::SUCCESS);
    let input = |h: Handle, from: u64, to: u64, len: u64| {
        guest_mem::to_bytes(&DuplicateExtentsData {
            file_handle: h.0,
            _pad0: Default::default(),
            source_file_offset: from as i64,
            target_file_offset: to as i64,
            byte_count: len as i64,
        })
    };
    assert_eq!(t.control(dst, fsctl::MINWINE_COPY_RANGE, &input(src, 0, 0, 2 * U), 0), NtStatus::SUCCESS);
    assert_eq!(t.info(), 2 * U);
    assert_eq!(t.control(dst, fsctl::MINWINE_COPY_RANGE, &input(src, 2 * U, 2 * U, 2 * U), 0), NtStatus::SUCCESS);
    assert_eq!(t.info(), U, "short at the source's end");
    assert_eq!(std::fs::read(t._dirs.path("work/dst.bin")).unwrap(), std::fs::read(host(&t)).unwrap());
    // The position of neither handle moved.
    assert_eq!(t.query_file(dst, ic::FILE_POSITION_INFORMATION, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(BUF).unwrap(), 0);
    // Refusals.
    assert_eq!(t.control(dst, fsctl::MINWINE_COPY_RANGE, &input(src, 0, 0, 1)[..24], 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(
        t.control(dst, fsctl::MINWINE_COPY_RANGE, &input(src, 0, 0, fsctl::MAX_COPY_RANGE + 1), 0),
        NtStatus::INVALID_PARAMETER,
        "longer than one chunk"
    );
    assert_eq!(t.control(dst, fsctl::MINWINE_COPY_RANGE, &input(Handle(0x1234), 0, 0, 1), 0), NtStatus::INVALID_HANDLE);
    let wa = t.open(FILE, acc::FILE_WRITE_ATTRIBUTES);
    assert_eq!(t.control(dst, fsctl::MINWINE_COPY_RANGE, &input(wa, 0, 0, 1), 0), NtStatus::ACCESS_DENIED, "source");
    let ro = t.open(r"\??\C:\work\dst.bin", acc::FILE_READ_DATA);
    assert_eq!(
        t.control(ro, fsctl::MINWINE_COPY_RANGE, &input(src, 0, 0, 1), 0),
        NtStatus::ACCESS_DENIED,
        "destination"
    );
    let d = t.open(r"\??\C:\work", acc::FILE_LIST_DIRECTORY | acc::FILE_READ_DATA);
    assert_eq!(t.control(dst, fsctl::MINWINE_COPY_RANGE, &input(d, 0, 0, 1), 0), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.control(d, fsctl::MINWINE_COPY_RANGE, &input(src, 0, 0, 1), 0), NtStatus::INVALID_DEVICE_REQUEST);
}

#[test]
fn valid_data_length_needs_write_data_then_a_privilege_no_handle_holds() {
    let mut t = T::new("fsctl-vdl");
    let h = t.data_file(1);
    let set = |t: &mut T, h: Handle, len: u64| {
        // FILE_VALID_DATA_LENGTH_INFORMATION: one LARGE_INTEGER.
        let info = field!(buf(), Buf.info).cast::<i64>();
        t.m.write_pod(info, &4096).unwrap();
        t.call(RawCall::new(
            Sysno::NtSetInformationFile,
            &[h.0, IOSB, info.addr(), len, ic::FILE_VALID_DATA_LENGTH_INFORMATION as u64],
        ))
    };
    assert_eq!(set(&mut t, h, 8), NtStatus::PRIVILEGE_NOT_HELD);
    assert_eq!(set(&mut t, h, 4), NtStatus::INFO_LENGTH_MISMATCH);
    let ro = t.open(FILE, acc::FILE_READ_DATA);
    assert_eq!(set(&mut t, ro, 8), NtStatus::ACCESS_DENIED);
    assert_eq!(set(&mut t, Handle(0x1234), 8), NtStatus::INVALID_HANDLE);
}
