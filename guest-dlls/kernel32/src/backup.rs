//! `BackupRead`, `BackupWrite` and `BackupSeek` (M11, D1304), over
//! `rtl::backup`. Native run 52106714478 decides what Learn leaves open
//! (D1416).
//!
//! What a file has in minwine's drives is read: its security, its reparse
//! point or its data, a sparse file's in blocks, and its extended attributes.
//! Drives have no named streams and no object identifiers.

use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{FileRenameInformation, IoStatusBlock};
use nt_types::file::{attribute as attrs, fsctl, info_class as ic};
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};
use rtl::backup::{self as streams, HEADER, Header, Restore, id};

use crate::imports::{self, HeapBlock};
use crate::nt::{NtPath, bool_of, err, fail};

/// `OWNER_`, `GROUP_` and `DACL_SECURITY_INFORMATION`: the audit list needs
/// `ACCESS_SYSTEM_SECURITY`, which no program has here.
const SECURITY: u32 = 7;
/// Mark a live context of `BackupRead` and of `BackupWrite`.
const READING: u64 = 0x5042_4E49_4D57_0001;
const WRITING: u64 = 0x5042_4E49_4D57_0002;

/// What a context, a block of the process heap, holds as words.
type Words = [u64; 10];

/// Where a transfer stands.
struct State {
    /// [`READING`] or [`WRITING`].
    magic: u64,
    /// `BackupRead`: the next stream to look for.
    step: u64,
    /// The header of this stream, and how much of it has moved.
    head: [u8; HEADER],
    have: u64,
    /// What is to come of its name and of its data, and the data gone.
    name: u64,
    left: u64,
    pos: u64,
    /// The data, when it is in memory: a block of the process heap, or 0.
    block: u64,
    /// `BackupWrite`: a [`Restore`] or [`REFUSED`], 0 before the header was
    /// judged. For either, [`SPARSE`] in a sparse block, and its offset.
    plan: u64,
    offset: u64,
}

/// [`State::plan`].
const DATA: u64 = 1;
const SPARSE: u64 = 2;
const WHOLE: u64 = 3;
const SKIP: u64 = 4;
const REFUSED: u64 = 5;

impl State {
    fn load(at: u64) -> State {
        let w = GuestPtr::<Words>::new(at).read();
        let mut head = [0; HEADER];
        for (i, b) in head.iter_mut().enumerate() {
            *b = (w[7 + i / 8] >> (8 * (i % 8))) as u8;
        }
        State {
            magic: w[0],
            step: w[1],
            have: w[2] & 0xFF,
            plan: w[2] >> 8 & 0xFF,
            name: w[2] >> 32,
            left: w[3],
            pos: w[4],
            block: w[5],
            offset: w[6],
            head,
        }
    }

    fn store(&self, at: u64) {
        let mut w: Words = [
            self.magic,
            self.step,
            self.have | self.plan << 8 | self.name << 32,
            self.left,
            self.pos,
            self.block,
            self.offset,
            0,
            0,
            0,
        ];
        for (i, b) in self.head.iter().enumerate() {
            w[7 + i / 8] |= u64::from(*b) << (8 * (i % 8));
        }
        GuestPtr::<Words>::new(at).write(w);
    }

    /// Free the data in memory.
    fn forget(&mut self) {
        drop(HeapBlock::from_raw(core::mem::take(&mut self.block)));
    }

    /// `n` bytes of the data are gone.
    fn gone(&mut self, n: u64) {
        self.pos += n;
        self.left -= n;
    }

    /// Past the header and the name.
    fn in_data(&self) -> bool {
        self.have == HEADER as u64 && self.name == 0
    }
}

/// The status and the bytes moved of a transfer of the file's data at `pos`: a
/// handle must be synchronous (Learn), and one that is not is waited for.
fn transfer(file: u64, write: bool, at: u64, n: u32, pos: u64) -> Result<u64, u32> {
    let mut iosb = IoStatusBlock { status: narrow(NtStatus::PENDING.to_raw().into()), information: 0 };
    let mut pos = pos;
    let (io, pos) = (addr_of(&mut iosb), addr_of(&mut pos));
    let mut s = if write {
        imports::NtWriteFile(file, 0, 0, 0, io, at, n, pos, 0)
    } else {
        imports::NtReadFile(file, 0, 0, 0, io, at, n, pos, 0)
    };
    if s == NtStatus::PENDING.to_raw() {
        let sleep = |time| {
            imports::NtDelayExecution(0, time);
        };
        s = guest_common::pended::settle(io, |time| imports::NtWaitForSingleObject(file, 0, time), sleep);
    }
    let moved = wide(GuestPtr::<IoStatusBlock>::new(io).read().information);
    if s != 0 { Err(s) } else { Ok(moved.min(n.into())) }
}

/// `FILE_STANDARD_INFORMATION`: the size of the file, `None` for a directory.
fn size_of_file(file: u64) -> Result<Option<u64>, u32> {
    let (mut iosb, mut info) = (IoStatusBlock::default(), [0u64; 3]);
    let class = ic::FILE_STANDARD_INFORMATION;
    let s = imports::NtQueryInformationFile(file, addr_of(&mut iosb), addr_of(&mut info), 24, class);
    if s != 0 {
        return Err(s);
    }
    Ok((info[2] >> 40 & 0xFF == 0).then_some(info[1]))
}

/// Is `file` a sparse one (`FILE_BASIC_INFORMATION`)?
fn is_sparse(file: u64) -> bool {
    let (mut iosb, mut info) = (IoStatusBlock::default(), [0u64; 5]);
    let class = ic::FILE_BASIC_INFORMATION;
    let s = imports::NtQueryInformationFile(file, addr_of(&mut iosb), addr_of(&mut info), 40, class);
    s == 0 && info[4] as u32 & attrs::SPARSE_FILE != 0
}

/// The first bytes of a sparse `file` that are kept from `from` to its end at
/// `size`: where, and how many. None is the end, with no bytes.
fn next_block(file: u64, from: u64, size: u64) -> Result<(u64, u64), u32> {
    if from >= size {
        return Ok((size, 0));
    }
    let (mut iosb, mut within, mut kept) = (IoStatusBlock::default(), [from, size - from], [0u64; 2]);
    let (input, output) = (addr_of(&mut within), addr_of(&mut kept));
    let code = fsctl::QUERY_ALLOCATED_RANGES;
    let s = imports::NtFsControlFile(file, 0, 0, 0, addr_of(&mut iosb), code, input, 16, output, 16);
    match NtStatus(s) {
        NtStatus::SUCCESS | NtStatus::BUFFER_OVERFLOW if kept[1] != 0 => Ok((kept[0], kept[1])),
        NtStatus::SUCCESS => Ok((size, 0)),
        _ => Err(s),
    }
}

/// What `ask` stores in a block of the size it takes, up to
/// [`streams::MAX_WHOLE`]: the block and the bytes used.
fn whole(ask: impl Fn(u64, u32) -> Result<u64, u32>) -> Result<(HeapBlock, u64), u32> {
    let short = |s: u32| {
        let s = NtStatus(s);
        s == NtStatus::BUFFER_TOO_SMALL || s == NtStatus::BUFFER_OVERFLOW
    };
    let mut size = 0x1000;
    loop {
        let block = HeapBlock::new(size).ok_or(NtStatus::NO_MEMORY.to_raw())?;
        match ask(block.addr(), size as u32) {
            Ok(n) => return Ok((block, n.min(size))),
            Err(s) if short(s) && size < streams::MAX_WHOLE => size *= 2,
            Err(s) => return Err(s),
        }
    }
}

/// The security descriptor of `file`.
fn security_of(file: u64) -> Result<(HeapBlock, u64), u32> {
    whole(|at, size| {
        let mut n = 0u32;
        let s = imports::NtQuerySecurityObject(file, SECURITY, at, size, addr_of(&mut n));
        if s != 0 { Err(s) } else { Ok(n.into()) }
    })
}

/// The extended attributes of `file`, as `FILE_FULL_EA_INFORMATION`.
fn attributes_of(file: u64) -> Result<(HeapBlock, u64), u32> {
    whole(|at, size| {
        let mut iosb = IoStatusBlock::default();
        let s = imports::NtQueryEaFile(file, addr_of(&mut iosb), at, size, 0, 0, 0, 0, 1);
        if s != 0 { Err(s) } else { Ok(wide(iosb.information)) }
    })
}

/// The reparse point of `file`, as `REPARSE_DATA_BUFFER`.
fn reparse_of(file: u64) -> Result<(HeapBlock, u64), u32> {
    whole(|at, size| {
        let mut iosb = IoStatusBlock::default();
        let code = fsctl::GET_REPARSE_POINT;
        let s = imports::NtFsControlFile(file, 0, 0, 0, addr_of(&mut iosb), code, 0, 0, at, size);
        if s != 0 { Err(s) } else { Ok(wide(iosb.information)) }
    })
}

/// Begin the next stream of `file`: false when there is none. The order is
/// Windows', a reparse point's inferred; an empty file has no data (D1416).
fn next_stream(st: &mut State, file: u64, security: bool) -> Result<bool, u32> {
    /// The step of the blocks of a sparse file.
    const BLOCKS: u64 = 3;
    st.forget();
    loop {
        let mut h = Header::default();
        let mut found = None;
        let mut step = st.step + 1;
        match st.step {
            0 if security => {
                (h.id, h.attributes) = (id::SECURITY_DATA, streams::CONTAINS_SECURITY);
                found = Some(security_of(file)?);
            }
            1 => match reparse_of(file) {
                // It is all a file opened as one has.
                Ok(data) => (h.id, found, step) = (id::REPARSE_DATA, Some(data), u64::MAX),
                Err(s) if has_none(s) => {}
                Err(s) => return Err(s),
            },
            2 => match size_of_file(file)? {
                // The blocks have a sparse file's data.
                Some(_) if is_sparse(file) => (h.id, h.attributes) = (id::DATA, streams::SPARSE),
                Some(size) if size != 0 => (h.id, h.size, step) = (id::DATA, size, BLOCKS + 1),
                _ => step = BLOCKS + 1,
            },
            BLOCKS => {
                let size = size_of_file(file)?.unwrap_or(0);
                let done = if st.plan == SPARSE { Header::from_bytes(&st.head).size - 8 } else { 0 };
                // A block of no data tells the size, and ends them.
                if size != 0 && (st.plan == 0 || done != 0) {
                    let (at, n) = next_block(file, st.offset + done, size)?;
                    (h.id, h.attributes, h.size) = (id::SPARSE_BLOCK, streams::SPARSE, 8 + n);
                    (st.plan, st.offset, step) = (SPARSE, at, BLOCKS);
                } else {
                    st.plan = 0;
                }
            }
            4 => match attributes_of(file) {
                Ok(list) => (h.id, found) = (id::EA_DATA, Some(list)),
                Err(s) if has_none(s) => {}
                Err(s) => return Err(s),
            },
            5.. => return Ok(false),
            _ => {}
        }
        st.step = step;
        if h.id == 0 {
            continue;
        }
        if let Some((block, size)) = found {
            (st.block, h.size) = (block.into_raw(), size);
        }
        (st.head, st.have, st.left, st.pos) = (h.to_bytes(), 0, h.size, 0);
        return Ok(true);
    }
}

/// Does the status say that a file has no such stream?
fn has_none(s: u32) -> bool {
    let s = NtStatus(s);
    s == NtStatus::NO_EAS_ON_FILE
        || s == NtStatus::EAS_NOT_SUPPORTED
        || s == NtStatus::NOT_A_REPARSE_POINT
        || s == NtStatus::INVALID_DEVICE_REQUEST
}

/// `BackupRead`: up to `n` bytes to `out`; `done` counts them.
fn read(st: &mut State, file: u64, out: u64, n: u64, security: bool, done: &mut u64) -> Result<(), u32> {
    while *done < n {
        let (at, room) = (out + *done, n - *done);
        let moved = if st.have < HEADER as u64 {
            let part = &st.head[st.have as usize..];
            let part = &part[..part.len().min(room as usize)];
            ptr::write_bytes(GuestPtr::new(at), part);
            st.have += part.len() as u64;
            part.len() as u64
        } else if st.left != 0 {
            let mut k = room.min(st.left);
            if st.block != 0 {
                ptr::copy(at, st.block + st.pos, k);
            } else if st.plan == SPARSE && st.pos < 8 {
                k = k.min(8 - st.pos);
                let bytes = &st.offset.to_le_bytes()[st.pos as usize..][..k as usize];
                ptr::write_bytes(GuestPtr::new(at), bytes);
            } else {
                let from = if st.plan == SPARSE { st.offset + st.pos - 8 } else { st.pos };
                k = transfer(file, false, at, k.min(1 << 30) as u32, from)?;
                if k == 0 {
                    // The file became shorter than its header says.
                    return Err(NtStatus::END_OF_FILE.to_raw());
                }
            }
            st.gone(k);
            k
        } else if next_stream(st, file, security)? {
            0
        } else {
            return Ok(());
        };
        *done += moved;
    }
    Ok(())
}

/// Judge the header just taken.
fn begin(st: &mut State, file: u64, security: bool) -> Result<(), u32> {
    let h = Header::from_bytes(&st.head);
    (st.left, st.pos, st.offset, st.name) = (h.size, 0, 0, 0);
    st.plan = match h.restore(security) {
        Ok(Restore::Data) => DATA,
        Ok(Restore::Sparse) => SPARSE,
        Ok(Restore::Whole) => WHOLE,
        Ok(Restore::Skip) => SKIP,
        Err(s) => {
            guest_common::log::log(&[b"BackupWrite: a stream this drive cannot take is refused"]);
            st.plan = REFUSED;
            return Err(s.to_raw());
        }
    };
    st.name = h.name.into();
    if st.plan == WHOLE {
        match HeapBlock::new(h.size.max(1)) {
            Some(b) => st.block = b.into_raw(),
            None => {
                st.plan = REFUSED;
                return Err(NtStatus::NO_MEMORY.to_raw());
            }
        }
    }
    if st.plan == DATA && h.attributes & streams::SPARSE != 0 {
        let mut iosb = IoStatusBlock::default();
        let s = imports::NtFsControlFile(file, 0, 0, 0, addr_of(&mut iosb), fsctl::SET_SPARSE, 0, 0, 0, 0);
        if s != 0 {
            return Err(s);
        }
    }
    Ok(())
}

/// Give `file` another name, the DOS path of `n` bytes at `path`.
fn link(file: u64, path: u64, n: u64) -> Result<(), u32> {
    let text = HeapBlock::new(n + 2).ok_or(NtStatus::NO_MEMORY.to_raw())?;
    ptr::copy(text.addr(), path, n);
    GuestPtr::<u16>::new(text.addr()).add(n as usize / 2).write(0);
    let to = NtPath::new(text.addr())?;
    let (head, n) = (size_of::<FileRenameInformation>() as u64, u64::from(to.us.length));
    let info = HeapBlock::new(head + n).ok_or(NtStatus::NO_MEMORY.to_raw())?;
    let link = FileRenameInformation { file_name_length: n as u32, ..Default::default() };
    GuestPtr::<FileRenameInformation>::new(info.addr()).write(link);
    ptr::copy(info.addr() + head, to.us.buffer.addr(), n);
    let mut iosb = IoStatusBlock::default();
    let class = ic::FILE_LINK_INFORMATION;
    let s = imports::NtSetInformationFile(file, addr_of(&mut iosb), info.addr(), (head + n) as u32, class);
    if s != 0 { Err(s) } else { Ok(()) }
}

/// The stream's data is all there: apply what is applied whole, and expect the
/// next header.
fn finish(st: &mut State, file: u64) -> Result<(), u32> {
    let (plan, h, at) = (st.plan, Header::from_bytes(&st.head), st.block);
    let data = HeapBlock::from_raw(core::mem::take(&mut st.block));
    (st.have, st.plan) = (0, 0);
    let mut iosb = IoStatusBlock::default();
    let s = match (plan, h.id) {
        // A block of no data is the file's end.
        (SPARSE, _) if h.size == 8 && size_of_file(file)?.is_some_and(|size| size < st.offset) => {
            let class = ic::FILE_END_OF_FILE_INFORMATION;
            imports::NtSetInformationFile(file, addr_of(&mut iosb), addr_of(&mut st.offset), 8, class)
        }
        (WHOLE, id::SECURITY_DATA) => imports::NtSetSecurityObject(file, SECURITY, at),
        (WHOLE, id::EA_DATA) => imports::NtSetEaFile(file, addr_of(&mut iosb), at, h.size as u32),
        (WHOLE, id::REPARSE_DATA) => {
            let code = fsctl::SET_REPARSE_POINT;
            imports::NtFsControlFile(file, 0, 0, 0, addr_of(&mut iosb), code, at, h.size as u32, 0, 0)
        }
        (WHOLE, _) => return link(file, at, h.size),
        _ => 0,
    };
    drop(data);
    if s != 0 { Err(s) } else { Ok(()) }
}

/// `BackupWrite`: the `n` bytes at `from`; `done` counts them.
fn write(st: &mut State, file: u64, from: u64, n: u64, security: bool, done: &mut u64) -> Result<(), u32> {
    while *done < n {
        settle(st, file)?;
        let (at, room) = (from + *done, n - *done);
        if st.have < HEADER as u64 {
            let k = room.min(HEADER as u64 - st.have);
            for i in 0..k {
                st.head[(st.have + i) as usize] = GuestPtr::<u8>::new(at + i).read();
            }
            st.have += k;
            *done += k;
            if st.have == HEADER as u64 {
                begin(st, file, security)?;
            }
        } else if st.name != 0 {
            let k = room.min(st.name);
            st.name -= k;
            *done += k;
        } else {
            let mut k = room.min(st.left);
            match st.plan {
                REFUSED => return Err(NtStatus::NOT_SUPPORTED.to_raw()),
                WHOLE => ptr::copy(st.block + st.pos, at, k),
                SPARSE if st.pos < 8 => {
                    k = k.min(8 - st.pos);
                    for i in 0..k {
                        st.offset |= u64::from(GuestPtr::<u8>::new(at + i).read()) << (8 * (st.pos + i));
                    }
                }
                DATA | SPARSE => {
                    let to = if st.plan == DATA { Some(st.pos) } else { st.offset.checked_add(st.pos - 8) };
                    let to = to.filter(|t| *t <= i64::MAX as u64).ok_or(NtStatus::INVALID_PARAMETER.to_raw())?;
                    k = transfer(file, true, at, k.min(1 << 30) as u32, to)?;
                    if k == 0 {
                        return Err(NtStatus::DISK_FULL.to_raw());
                    }
                }
                _ => {}
            }
            st.gone(k);
            *done += k;
        }
    }
    settle(st, file)
}

/// [`finish`] a stream that is all there.
fn settle(st: &mut State, file: u64) -> Result<(), u32> {
    if st.in_data() && st.left == 0 { finish(st, file) } else { Ok(()) }
}

/// The program's context: the state at the address `*context` holds, a new one
/// when that is NULL; `None` for what is no context of `magic`.
fn state(context: GuestPtr<Ptr>, magic: u64) -> Option<(u64, State)> {
    let at = wide(context.read());
    let st = at.is_multiple_of(8).then(|| State::load(at)).filter(|s| s.magic == magic)?;
    Some((at, st))
}

/// What both transfers share: the arguments, the context and its end.
#[allow(clippy::too_many_arguments)]
fn run(
    magic: u64,
    file: u64,
    buffer: u64,
    n: u32,
    moved: u64,
    abort: bool,
    context: Ptr,
    f: impl FnOnce(&mut State, &mut u64) -> Result<(), u32>,
) -> u32 {
    let context = GuestPtr::<Ptr>::new(wide(context));
    if context.is_null() {
        return fail(err::INVALID_PARAMETER);
    }
    if abort {
        if wide(context.read()) != 0 {
            let Some((at, mut st)) = state(context, magic) else { return fail(err::INVALID_PARAMETER) };
            // The program's pointer stays, as on Windows (D1416).
            st.forget();
            st.magic = 0;
            st.store(at);
            drop(HeapBlock::from_raw(at));
        }
        return 1;
    }
    if moved == 0 || buffer == 0 && n != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    ptr::write_u32(moved, 0);
    if wide(context.read()) == 0 {
        // A handle that is no file's is found out before anything is kept.
        if let Err(s) = size_of_file(file) {
            return bool_of(s);
        }
        let Some(block) = HeapBlock::new(size_of::<Words>() as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
        // A reader begins behind an empty stream, a writer before a header.
        let have = if magic == READING { HEADER as u64 } else { 0 };
        let new =
            State { magic, step: 0, head: [0; HEADER], have, name: 0, left: 0, pos: 0, block: 0, plan: 0, offset: 0 };
        new.store(block.addr());
        context.write(narrow(block.into_raw()));
    }
    let Some((at, mut st)) = state(context, magic) else { return fail(err::INVALID_PARAMETER) };
    let mut done = 0;
    let r = f(&mut st, &mut done);
    st.store(at);
    ptr::write_u32(moved, done as u32);
    match r {
        Ok(()) => 1,
        Err(s) => bool_of(s),
    }
}

/// `BOOL BackupRead(HANDLE hFile, LPBYTE lpBuffer, DWORD nNumberOfBytesToRead,
/// LPDWORD lpNumberOfBytesRead, BOOL bAbort, BOOL bProcessSecurity, LPVOID
/// *lpContext)`
#[unsafe(no_mangle)]
pub extern "system" fn BackupRead(
    file: SPtr,
    buffer: Ptr,
    n: u32,
    read_n: Ptr,
    abort: u32,
    security: u32,
    context: Ptr,
) -> u32 {
    let (file, buffer) = (wide_s(file), wide(buffer));
    run(READING, file, buffer, n, wide(read_n), abort != 0, context, |st, done| {
        read(st, file, buffer, n.into(), security != 0, done)
    })
}

/// `BOOL BackupWrite(HANDLE hFile, LPBYTE lpBuffer, DWORD
/// nNumberOfBytesToWrite, LPDWORD lpNumberOfBytesWritten, BOOL bAbort, BOOL
/// bProcessSecurity, LPVOID *lpContext)`: a `BACKUP_LINK` stream holds a path
/// that becomes another name of the file (Learn: it "lets you restore files
/// with hard links"; what it holds is Microsoft's KB article Q234727's).
#[unsafe(no_mangle)]
pub extern "system" fn BackupWrite(
    file: SPtr,
    buffer: Ptr,
    n: u32,
    written: Ptr,
    abort: u32,
    security: u32,
    context: Ptr,
) -> u32 {
    let (file, buffer) = (wide_s(file), wide(buffer));
    run(WRITING, file, buffer, n, wide(written), abort != 0, context, |st, done| {
        write(st, file, buffer, n.into(), security != 0, done)
    })
}

/// `BOOL BackupSeek(HANDLE hFile, DWORD dwLowBytesToSeek, DWORD
/// dwHighBytesToSeek, LPDWORD lpdwLowByteSeeked, LPDWORD lpdwHighByteSeeked,
/// LPVOID *lpContext)`: forward in the data of this stream; past its end FALSE,
/// with the next header to come (Learn), and `ERROR_SEEK`. Without a context it
/// fails, and so it does and goes nowhere in a sparse block that is written, or
/// one that is read before all of its offset is; these leave the last error
/// (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn BackupSeek(_file: SPtr, low: u32, high: u32, low_n: Ptr, high_n: Ptr, context: Ptr) -> u32 {
    let context = GuestPtr::<Ptr>::new(wide(context));
    if context.is_null() || low_n == narrow(0) || high_n == narrow(0) {
        return fail(err::INVALID_PARAMETER);
    }
    if wide(context.read()) == 0 {
        return 0;
    }
    let Some((at, mut st)) = state(context, READING).or_else(|| state(context, WRITING)) else {
        return fail(err::INVALID_PARAMETER);
    };
    let told = |n: u64| {
        ptr::write_u32(wide(low_n), n as u32);
        ptr::write_u32(wide(high_n), (n >> 32) as u32);
    };
    if st.plan == SPARSE && st.in_data() && (st.magic == WRITING || st.pos < 8) {
        told(0);
        return 0;
    }
    let left = if st.in_data() { st.left } else { 0 };
    let (n, all) = streams::seek(left, u64::from(low) | u64::from(high) << 32);
    if n != 0 {
        st.gone(n);
        if st.magic == WRITING {
            if st.plan == WHOLE {
                // Half of it is no use.
                st.forget();
                st.plan = SKIP;
            }
            if st.left == 0 {
                st.forget();
                (st.have, st.plan) = (0, 0);
            }
        }
        st.store(at);
    }
    told(n);
    if all { 1 } else { fail(err::SEEK) }
}
