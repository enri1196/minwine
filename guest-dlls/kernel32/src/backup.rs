//! `BackupRead`, `BackupWrite` and `BackupSeek` (M11, D1304), over
//! `rtl::backup`. Native run 52106714478 decides what Learn leaves open
//! (D1416).
//!
//! What a file has in minwine's drives is read: its security, its reparse
//! point or its data, a sparse file's in blocks, and its extended attributes.
//! Drives have no named streams and no object identifiers.
//!
//! The program's context names a [`State`] in [`CONTEXTS`] (D1443). Every piece
//! that moves is a step of its own: the state goes on once the piece is in the
//! program's memory, so a pointer that faults leaves it where it was.

use core::mem::take;

use nt_types::abi::{FileRenameInformation, IoStatusBlock, SecurityDescriptorRelative};
use nt_types::file::{attribute as attrs, fsctl, info_class as ic};
use nt_types::{NtStatus, narrow, wide};
use rtl::backup::{self as streams, HEADER, Header, Restore, id};

use crate::error::*;
use crate::handle::{FileHandle, Handle};
use crate::imports;
use crate::nt::{self, NtPath};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::slots::{Gone, Lent, Slots};
use crate::text::{Bytes, Text, zeroed};

/// `OWNER_`, `GROUP_` and `DACL_SECURITY_INFORMATION`: the audit list needs
/// `ACCESS_SYSTEM_SECURITY`, which no program has here.
const SECURITY: u32 = 7;
/// The most bytes of a piece that is not the file's data.
const PIECE: usize = 1024;
/// The most bytes of the file's data in a piece.
const DATA_PIECE: usize = 1 << 30;

type Nt<T> = Result<T, NtStatus>;

guest_common::handle_types! {
    /// A context of `BackupRead` or `BackupWrite`, a `PVOID` of the program's.
    Context;
}

static CONTEXTS: Slots<State, Context> = Slots::new(Slots::<State, Context>::MANY);

/// Which function a context is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Reading,
    Writing,
}

/// What `BackupRead` looks for next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Security,
    Reparse,
    Data,
    /// The blocks of a sparse file.
    Blocks,
    Attributes,
    End,
}

/// What becomes of a stream's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    /// The file's, from its beginning.
    Data,
    /// A sparse block: its offset, then the file's from there.
    Sparse,
    /// Gathered in memory.
    Whole,
    Skip,
    Refused,
}

/// Where a transfer stands.
struct State {
    kind: Kind,
    /// How often it changed.
    turn: u32,
    step: Step,
    /// The header of this stream, and how much of it has moved.
    head: [u8; HEADER],
    have: usize,
    /// What is to come of its name and of its data, and the data gone.
    name: u64,
    left: u64,
    pos: u64,
    /// The data, when it is in memory.
    data: Option<Bytes>,
    /// `BackupWrite`: once the header was judged. For either, `Sparse` in a sparse
    /// block, and its offset.
    plan: Option<Plan>,
    offset: u64,
}

impl State {
    fn new(kind: Kind) -> State {
        // A reader begins behind an empty stream, a writer before a header.
        let have = if kind == Kind::Reading { HEADER } else { 0 };
        let (step, head) = (Step::Security, [0; HEADER]);
        State { kind, turn: 0, step, head, have, name: 0, left: 0, pos: 0, data: None, plan: None, offset: 0 }
    }

    fn header(&self) -> Header {
        Header::from_bytes(&self.head)
    }

    /// `n` bytes of the data are gone.
    fn gone(&mut self, n: u64) {
        self.turn = self.turn.wrapping_add(1);
        self.pos += n;
        self.left -= n;
    }

    /// `n` bytes of the header are gone.
    fn head_gone(&mut self, n: usize) {
        self.turn = self.turn.wrapping_add(1);
        self.have += n;
    }

    /// Past the header and the name.
    fn in_data(&self) -> bool {
        self.have == HEADER && self.name == 0
    }

    /// What is next to read, when it is in memory: the header or data of ours, as
    /// much as `to` takes.
    fn in_memory(&self, to: &mut [u8]) -> Option<usize> {
        let offset = self.offset.to_le_bytes();
        let from = match &self.data {
            _ if self.have < HEADER => &self.head[self.have..],
            Some(data) => &data[self.pos as usize..][..self.left as usize],
            None if self.plan == Some(Plan::Sparse) && self.pos < 8 => {
                &offset[self.pos as usize..][..self.left.min(8 - self.pos) as usize]
            }
            None => return None,
        };
        let n = from.len().min(to.len());
        to[..n].copy_from_slice(&from[..n]);
        Some(n)
    }

    /// Where in the file the next byte of the data is.
    fn place(&self) -> Option<u64> {
        let at = if self.plan == Some(Plan::Sparse) { self.offset.checked_add(self.pos - 8) } else { Some(self.pos) };
        at.filter(|at| *at <= i64::MAX as u64)
    }
}

/// Take the state of `context` out. One that another call has out, or that is
/// closed, is a wrong argument.
fn lend(context: Context) -> Nt<Lent<'static, State, Context>> {
    CONTEXTS.lend(context).map_err(|_: Gone| NtStatus::INVALID_PARAMETER)
}

/// As [`lend`], for the state that a piece was made of at `turn`.
fn lend_again(context: Context, turn: u32) -> Nt<Lent<'static, State, Context>> {
    let state = lend(context)?;
    if state.turn == turn { Ok(state) } else { Err(NtStatus::INVALID_PARAMETER) }
}

/// The bytes moved of a transfer of the file's data at `pos`: a handle must be
/// synchronous (Learn), and one that is not is waited for. The program's `buffer`
/// is the host's to touch, which refuses a bad one.
fn transfer(file: FileHandle, write: bool, buffer: GuestSlice<u8>, pos: u64) -> Nt<usize> {
    let mut iosb = IoStatusBlock { status: narrow(NtStatus::PENDING.to_raw().into()), information: 0 };
    let mut pos = pos;
    let (io, pos) = (GuestPtr::of(&mut iosb), GuestPtr::of(&mut pos));
    let call = if write { imports::NtWriteFile } else { imports::NtReadFile };
    let (apc, key) = (FnPtr::null(), GuestPtr::null());
    let mut status = call(file, Handle::NULL, apc, 0, io, buffer.ptr(), buffer.len() as u32, pos, key);
    if status == NtStatus::PENDING {
        let wait = |time| imports::NtWaitForSingleObject(file.into(), 0, GuestPtr::new(time)).to_raw();
        let sleep = |time| {
            imports::NtDelayExecution(0, GuestPtr::new(time));
        };
        status = NtStatus(guest_common::pended::settle(io.addr(), wait, sleep));
    }
    if status != NtStatus::SUCCESS {
        return Err(status);
    }
    Ok((wide(io.read_once().information) as usize).min(buffer.len()))
}

/// Ask for a structure of `file`.
fn query<T: Default>(file: FileHandle, class: u32, size: usize) -> Nt<T> {
    let (mut iosb, mut info) = (IoStatusBlock::default(), T::default());
    let to = GuestPtr::of(&mut info).cast();
    let status = imports::NtQueryInformationFile(file, GuestPtr::of(&mut iosb), to, size as u32, class);
    if status == NtStatus::SUCCESS { Ok(info) } else { Err(status) }
}

/// `FILE_STANDARD_INFORMATION`: the size of the file, `None` for a directory.
fn size_of_file(file: FileHandle) -> Nt<Option<u64>> {
    let [_, size, rest]: [u64; 3] = query(file, ic::FILE_STANDARD_INFORMATION, 24)?;
    Ok((rest >> 40 & 0xFF == 0).then_some(size))
}

/// Is `file` a sparse one (`FILE_BASIC_INFORMATION`)?
fn is_sparse(file: FileHandle) -> bool {
    let basic: Nt<[u64; 5]> = query(file, ic::FILE_BASIC_INFORMATION, 40);
    basic.is_ok_and(|basic| basic[4] as u32 & attrs::SPARSE_FILE != 0)
}

/// The first bytes of a sparse `file` that are kept from `from` to its end at
/// `size`: where, and how many. None is the end, with no bytes.
fn next_block(file: FileHandle, from: u64, size: u64) -> Nt<(u64, u64)> {
    if from >= size {
        return Ok((size, 0));
    }
    let (mut within, mut kept) = ([from, size - from], [0u64; 2]);
    let input = GuestSlice::new(GuestPtr::of(&mut within).cast(), 16);
    let output = GuestSlice::new(GuestPtr::of(&mut kept).cast(), 16);
    match nt::control(file, fsctl::QUERY_ALLOCATED_RANGES, input, output) {
        NtStatus::SUCCESS | NtStatus::BUFFER_OVERFLOW if kept[1] != 0 => Ok((kept[0], kept[1])),
        NtStatus::SUCCESS => Ok((size, 0)),
        status => Err(status),
    }
}

/// What `ask` stores in a buffer of the size it takes, up to
/// [`streams::MAX_WHOLE`].
fn whole(ask: impl Fn(GuestSlice<u8>) -> Nt<usize>) -> Nt<Bytes> {
    let mut size = 0x1000;
    loop {
        let mut data: Bytes = zeroed(size).map_err(|_| NtStatus::NO_MEMORY)?;
        match ask(GuestSlice::new(ptr::start_of_mut(&mut data), size)) {
            Ok(n) => {
                data.truncate(n);
                return Ok(data);
            }
            Err(NtStatus::BUFFER_TOO_SMALL | NtStatus::BUFFER_OVERFLOW) if (size as u64) < streams::MAX_WHOLE => {
                size *= 2;
            }
            Err(status) => return Err(status),
        }
    }
}

/// The bytes that `ask` says in an `IO_STATUS_BLOCK`.
fn told(ask: impl FnOnce(GuestPtr<IoStatusBlock>) -> NtStatus) -> Nt<usize> {
    let mut iosb = IoStatusBlock::default();
    match ask(GuestPtr::of(&mut iosb)) {
        NtStatus::SUCCESS => Ok(wide(iosb.information) as usize),
        status => Err(status),
    }
}

/// The security descriptor of `file`.
fn security_of(file: FileHandle) -> Nt<Bytes> {
    whole(|to| {
        let (mut n, size) = (0u32, to.len() as u32);
        match imports::NtQuerySecurityObject(file.into(), SECURITY, to.ptr(), size, GuestPtr::of(&mut n)) {
            NtStatus::SUCCESS => Ok(n as usize),
            status => Err(status),
        }
    })
}

/// The extended attributes of `file`, as `FILE_FULL_EA_INFORMATION`.
fn attributes_of(file: FileHandle) -> Nt<Bytes> {
    whole(|to| {
        let null = GuestPtr::null();
        let size = to.len() as u32;
        told(|iosb| imports::NtQueryEaFile(file, iosb, to.ptr(), size, 0, null, 0, GuestPtr::null(), 1))
    })
}

/// The reparse point of `file`, as `REPARSE_DATA_BUFFER`.
fn reparse_of(file: FileHandle) -> Nt<Bytes> {
    whole(|to| {
        let (null, size) = (GuestPtr::null(), to.len() as u32);
        let (event, apc, code) = (Handle::NULL, FnPtr::null(), fsctl::GET_REPARSE_POINT);
        told(|iosb| imports::NtFsControlFile(file, event, apc, 0, iosb, code, null, 0, to.ptr(), size))
    })
}

/// Does the status say that a file has no such stream?
fn has_none(status: NtStatus) -> bool {
    [
        NtStatus::NO_EAS_ON_FILE,
        NtStatus::EAS_NOT_SUPPORTED,
        NtStatus::NOT_A_REPARSE_POINT,
        NtStatus::INVALID_DEVICE_REQUEST,
    ]
    .contains(&status)
}

/// The data of a stream that a file may not have.
fn if_any(data: Nt<Bytes>) -> Nt<Option<Bytes>> {
    match data {
        Ok(data) => Ok(Some(data)),
        Err(status) if has_none(status) => Ok(None),
        Err(status) => Err(status),
    }
}

impl State {
    /// Begin the next stream of `file`: false when there is none. The order is
    /// Windows', a reparse point's inferred; an empty file has no data (D1416).
    fn next_stream(&mut self, file: FileHandle, security: bool) -> Nt<bool> {
        self.data = None;
        loop {
            let mut h = Header::default();
            let mut found = None;
            let next = match self.step {
                Step::Security => {
                    if security {
                        (h.id, h.attributes) = (id::SECURITY_DATA, streams::CONTAINS_SECURITY);
                        found = Some(security_of(file)?);
                    }
                    Step::Reparse
                }
                Step::Reparse => {
                    found = if_any(reparse_of(file))?;
                    // It is all a file opened as one has.
                    if found.is_some() {
                        h.id = id::REPARSE_DATA;
                        Step::End
                    } else {
                        Step::Data
                    }
                }
                Step::Data => match size_of_file(file)? {
                    // The blocks have a sparse file's data.
                    Some(_) if is_sparse(file) => {
                        (h.id, h.attributes) = (id::DATA, streams::SPARSE);
                        Step::Blocks
                    }
                    Some(size) if size != 0 => {
                        (h.id, h.size) = (id::DATA, size);
                        Step::Attributes
                    }
                    _ => Step::Attributes,
                },
                Step::Blocks => {
                    let size = size_of_file(file)?.unwrap_or(0);
                    let done = if self.plan.is_some() { self.header().size - 8 } else { 0 };
                    // A block of no data tells the size, and ends them.
                    if size != 0 && (self.plan.is_none() || done != 0) {
                        let (at, n) = next_block(file, self.offset + done, size)?;
                        (h.id, h.attributes, h.size) = (id::SPARSE_BLOCK, streams::SPARSE, 8 + n);
                        (self.plan, self.offset) = (Some(Plan::Sparse), at);
                        Step::Blocks
                    } else {
                        self.plan = None;
                        Step::Attributes
                    }
                }
                Step::Attributes => {
                    found = if_any(attributes_of(file))?;
                    if found.is_some() {
                        h.id = id::EA_DATA;
                    }
                    Step::End
                }
                Step::End => return Ok(false),
            };
            self.step = next;
            self.turn = self.turn.wrapping_add(1);
            if h.id == 0 {
                continue;
            }
            if let Some(data) = &found {
                h.size = data.len() as u64;
            }
            (self.data, self.head, self.have, self.left, self.pos) = (found, h.to_bytes(), 0, h.size, 0);
            return Ok(true);
        }
    }

    /// Judge the header just taken.
    fn begin(&mut self, file: FileHandle, security: bool) -> Nt<()> {
        let h = self.header();
        (self.left, self.pos, self.offset, self.name) = (h.size, 0, 0, 0);
        self.plan = Some(Plan::Refused);
        let plan = match h.restore(security) {
            Ok(Restore::Data) => Plan::Data,
            Ok(Restore::Sparse) => Plan::Sparse,
            Ok(Restore::Whole) => Plan::Whole,
            Ok(Restore::Skip) => Plan::Skip,
            Err(status) => {
                guest_common::log::log(&[b"BackupWrite: a stream this drive cannot take is refused"]);
                return Err(status);
            }
        };
        self.name = h.name.into();
        if plan == Plan::Whole {
            self.data = Some(zeroed(h.size as usize).map_err(|_| NtStatus::NO_MEMORY)?);
        }
        self.plan = Some(plan);
        if plan == Plan::Data && h.attributes & streams::SPARSE != 0 {
            let none = GuestSlice::new(GuestPtr::null(), 0);
            return match nt::control(file, fsctl::SET_SPARSE, none, none) {
                NtStatus::SUCCESS => Ok(()),
                status => Err(status),
            };
        }
        Ok(())
    }

    /// If the stream's data is all there, apply what is applied whole, and expect
    /// the next header.
    fn settle(&mut self, file: FileHandle) -> Nt<()> {
        if !self.in_data() || self.left != 0 {
            return Ok(());
        }
        let (plan, h, data) = (self.plan.take(), self.header(), take(&mut self.data));
        self.have = 0;
        self.turn = self.turn.wrapping_add(1);
        // A block of no data is the file's end.
        if plan == Some(Plan::Sparse) && h.size == 8 {
            let grows = size_of_file(file)?.is_some_and(|size| size < self.offset);
            let end = GuestSlice::new(GuestPtr::of(&mut self.offset).cast(), 8);
            return if grows { set(file, ic::FILE_END_OF_FILE_INFORMATION, end) } else { Ok(()) };
        }
        let Some(mut data) = data else { return Ok(()) };
        let from = GuestSlice::new(ptr::start_of_mut(&mut data), data.len());
        success_only(match h.id {
            id::SECURITY_DATA => return secure(file, data),
            id::EA_DATA => {
                let mut iosb = IoStatusBlock::default();
                imports::NtSetEaFile(file, GuestPtr::of(&mut iosb), from.ptr(), from.len() as u32)
            }
            id::REPARSE_DATA => nt::control(file, fsctl::SET_REPARSE_POINT, from, GuestSlice::new(GuestPtr::null(), 0)),
            _ => return link(file, from),
        })
    }
}

/// Give `file` the security descriptor in `data`, which a program may have damaged.
/// The errors are those of native run 52188316749; there too an access list may
/// say that it is longer than the data. `NtSetSecurityObject` is told no length,
/// so the data has zeros behind it, as many as an access list or a security
/// identifier can say it has bytes.
fn secure(file: FileHandle, mut data: Bytes) -> Nt<()> {
    const UNKNOWN_REVISION: NtStatus = NtStatus(0xC000_0058);
    const MOST: usize = 1 << 16;
    const DACL_PRESENT: u16 = 4;
    const SACL_PRESENT: u16 = 0x10;
    const SELF_RELATIVE: u16 = 0x8000;
    let len = data.len();
    data.try_reserve_exact(MOST).map_err(|_| NtStatus::NO_MEMORY)?;
    data.resize(len + MOST, 0);
    let at = ptr::start_of_mut(&mut data);
    let d = at.cast::<SecurityDescriptorRelative>().read();
    if len < size_of::<SecurityDescriptorRelative>() {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if d.revision != 1 {
        return Err(UNKNOWN_REVISION);
    }
    let list = |present, offset| if d.control & present != 0 { offset } else { 0 };
    let lists = [list(SACL_PRESENT, d.sacl), list(DACL_PRESENT, d.dacl)];
    let far = [d.owner, d.group].iter().chain(&lists).any(|&offset| offset as usize > len);
    if d.control & SELF_RELATIVE == 0 || far {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if lists.iter().any(|&offset| offset != 0 && imports::RtlValidAcl(at.add(offset as usize)) == 0) {
        return Err(NtStatus::INVALID_ACL);
    }
    success_only(imports::NtSetSecurityObject(file.into(), SECURITY, at))
}

/// Every other status than `STATUS_SUCCESS` is a failure.
fn success_only(status: NtStatus) -> Nt<()> {
    if status == NtStatus::SUCCESS { Ok(()) } else { Err(status) }
}

/// Set a structure of `file`.
fn set(file: FileHandle, class: u32, info: GuestSlice<u8>) -> Nt<()> {
    let mut iosb = IoStatusBlock::default();
    let size = info.len() as u32;
    success_only(imports::NtSetInformationFile(file, GuestPtr::of(&mut iosb), info.ptr(), size, class))
}

/// Give `file` another name, the DOS path in `path`.
fn link(file: FileHandle, path: GuestSlice<u8>) -> Nt<()> {
    let no_memory = |_| NtStatus::NO_MEMORY;
    let units = GuestSlice::new(path.ptr().cast::<u16>(), path.len() / 2);
    let to = NtPath::new(Text::counted(units).map_err(no_memory)?.ptr())?;
    let head = size_of::<FileRenameInformation>();
    let name = to.text();
    let mut info: Bytes = zeroed(head + name.byte_len()).map_err(no_memory)?;
    let info = GuestSlice::new(ptr::start_of_mut(&mut info), info.len());
    let link = FileRenameInformation { file_name_length: name.byte_len() as u32, ..Default::default() };
    info.ptr().cast().write(link);
    let to = info.ptr().add(head).cast::<u16>();
    name.iter().enumerate().for_each(|(i, unit)| to.add(i).write(unit));
    set(file, ic::FILE_LINK_INFORMATION, info)
}

/// The arguments of a transfer.
struct Transfer {
    kind: Kind,
    file: FileHandle,
    buffer: GuestSlice<u8>,
    moved: GuestPtr<u32>,
    security: bool,
    context: GuestPtr<Context>,
}

impl Transfer {
    /// `BackupRead`: `done` counts the bytes.
    fn read(&self, context: Context, done: &mut usize) -> Nt<()> {
        let mut piece = [0u8; PIECE];
        while *done < self.buffer.len() {
            let to = GuestSlice::new(self.buffer.ptr().add(*done), self.buffer.len() - *done);
            let mut state = lend(context)?;
            if state.in_data() && state.left == 0 {
                if !state.next_stream(self.file, self.security)? {
                    return Ok(());
                }
                continue;
            }
            let room = to.len().min(PIECE);
            let Some(n) = state.in_memory(&mut piece[..room]) else {
                let room = to.len().min(DATA_PIECE).min(usize::try_from(state.left).unwrap_or(usize::MAX));
                let from = state.place().ok_or(NtStatus::INVALID_PARAMETER)?;
                match transfer(self.file, false, GuestSlice::new(to.ptr(), room), from)? {
                    // The file became shorter than its header says.
                    0 => return Err(NtStatus::END_OF_FILE),
                    n => {
                        state.gone(n as u64);
                        *done += n;
                    }
                }
                continue;
            };
            let turn = state.turn;
            drop(state);
            ptr::write_bytes(to.ptr(), &piece[..n]);
            let mut state = lend_again(context, turn)?;
            if state.have < HEADER {
                state.head_gone(n)
            } else {
                state.gone(n as u64)
            }
            *done += n;
        }
        Ok(())
    }

    /// `BackupWrite`: `done` counts the bytes.
    fn write(&self, context: Context, done: &mut usize) -> Nt<()> {
        let mut piece = [0u8; PIECE];
        while *done < self.buffer.len() {
            let from = GuestSlice::new(self.buffer.ptr().add(*done), self.buffer.len() - *done);
            let mut state = lend(context)?;
            state.settle(self.file)?;
            let within = |n: u64| from.len().min(usize::try_from(n).unwrap_or(usize::MAX));
            let n = if state.have < HEADER {
                within((HEADER - state.have) as u64)
            } else if state.name != 0 {
                let n = within(state.name);
                state.name -= n as u64;
                state.turn = state.turn.wrapping_add(1);
                *done += n;
                continue;
            } else {
                match state.plan {
                    Some(Plan::Refused) => return Err(NtStatus::NOT_SUPPORTED),
                    Some(Plan::Whole) => within(state.left),
                    Some(Plan::Sparse) if state.pos < 8 => within(state.left.min(8 - state.pos)),
                    Some(Plan::Data | Plan::Sparse) => {
                        let to = state.place().ok_or(NtStatus::INVALID_PARAMETER)?;
                        let n = within(state.left).min(DATA_PIECE);
                        match transfer(self.file, true, GuestSlice::new(from.ptr(), n), to)? {
                            0 => return Err(NtStatus::DISK_FULL),
                            n => {
                                state.gone(n as u64);
                                *done += n;
                            }
                        }
                        continue;
                    }
                    Some(Plan::Skip) | None => {
                        let n = within(state.left);
                        state.gone(n as u64);
                        *done += n;
                        continue;
                    }
                }
            };
            let piece = &mut piece[..n.min(PIECE)];
            let turn = state.turn;
            drop(state);
            ptr::read_bytes_into(from.ptr(), piece);
            let mut state = lend_again(context, turn)?;
            *done += piece.len();
            if state.have < HEADER {
                let have = state.have;
                state.head[have..][..piece.len()].copy_from_slice(piece);
                state.head_gone(piece.len());
                if state.have == HEADER {
                    state.begin(self.file, self.security)?;
                }
                continue;
            }
            let pos = state.pos as usize;
            match &mut state.data {
                Some(data) => data[pos..][..piece.len()].copy_from_slice(piece),
                None => {
                    let mut offset = state.offset.to_le_bytes();
                    offset[pos..][..piece.len()].copy_from_slice(piece);
                    state.offset = u64::from_le_bytes(offset);
                }
            }
            state.gone(piece.len() as u64);
        }
        lend(context)?.settle(self.file)
    }

    /// End the program's context, if there is one. Its pointer stays, as on Windows
    /// (D1416).
    fn abort(&self) -> R<()> {
        let context = given(self.context)?.read();
        if context.is_null() {
            return Ok(());
        }
        self.check(context)?;
        CONTEXTS.close(context).map(drop).map_err(|_| Win32::INVALID_PARAMETER)
    }

    /// Is `context` one of this function's?
    fn check(&self, context: Context) -> R<()> {
        match CONTEXTS.with(context, |state| state.kind) {
            Ok(kind) if kind == self.kind => Ok(()),
            _ => Err(Win32::INVALID_PARAMETER),
        }
    }

    /// The program's context, a new one when it has none.
    fn context(&self) -> R<Context> {
        let context = self.context.read();
        if !context.is_null() {
            return self.check(context).map(|()| context);
        }
        self.context.probe_write();
        // A handle that is no file's is found out before anything is kept.
        size_of_file(self.file).map_err(imports::RtlNtStatusToDosError)?;
        let context = CONTEXTS.insert(State::new(self.kind)).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        self.context.write(context);
        Ok(context)
    }

    fn run(&self, abort: bool) -> R<()> {
        if abort {
            return self.abort();
        }
        if self.context.is_null() || self.moved.is_null() || self.buffer.is_null() && !self.buffer.is_empty() {
            return Err(Win32::INVALID_PARAMETER);
        }
        self.moved.write(0);
        let context = self.context()?;
        let mut done = 0;
        let moved = match self.kind {
            Kind::Reading => self.read(context, &mut done),
            Kind::Writing => self.write(context, &mut done),
        };
        self.moved.write(done as u32);
        moved.map_err(imports::RtlNtStatusToDosError)
    }
}

/// `BOOL BackupRead(HANDLE hFile, LPBYTE lpBuffer, DWORD nNumberOfBytesToRead,
/// LPDWORD lpNumberOfBytesRead, BOOL bAbort, BOOL bProcessSecurity, LPVOID
/// *lpContext)`
#[unsafe(no_mangle)]
pub extern "system" fn BackupRead(
    file: FileHandle,
    buffer: GuestPtr<u8>,
    n: u32,
    read: GuestPtr<u32>,
    abort: u32,
    security: u32,
    context: GuestPtr<Context>,
) -> u32 {
    let (kind, buffer) = (Kind::Reading, GuestSlice::new(buffer, n as usize));
    boolean(Transfer { kind, file, buffer, moved: read, security: security != 0, context }.run(abort != 0))
}

/// `BOOL BackupWrite(HANDLE hFile, LPBYTE lpBuffer, DWORD
/// nNumberOfBytesToWrite, LPDWORD lpNumberOfBytesWritten, BOOL bAbort, BOOL
/// bProcessSecurity, LPVOID *lpContext)`: a `BACKUP_LINK` stream holds a path
/// that becomes another name of the file (Learn: it "lets you restore files
/// with hard links"; what it holds is Microsoft's KB article Q234727's).
#[unsafe(no_mangle)]
pub extern "system" fn BackupWrite(
    file: FileHandle,
    buffer: GuestPtr<u8>,
    n: u32,
    written: GuestPtr<u32>,
    abort: u32,
    security: u32,
    context: GuestPtr<Context>,
) -> u32 {
    let (kind, buffer) = (Kind::Writing, GuestSlice::new(buffer, n as usize));
    boolean(Transfer { kind, file, buffer, moved: written, security: security != 0, context }.run(abort != 0))
}

/// What a seek did.
enum Sought {
    /// It is not possible here, which sets no error.
    Not,
    /// So many bytes are gone, and whether that is all of them.
    Gone(u64, bool),
}

impl State {
    fn seek(&mut self, wanted: u64) -> Sought {
        let sparse = self.plan == Some(Plan::Sparse) && self.in_data();
        if sparse && (self.kind == Kind::Writing || self.pos < 8) {
            return Sought::Not;
        }
        let left = if self.in_data() { self.left } else { 0 };
        let (n, all) = streams::seek(left, wanted);
        if n != 0 {
            self.gone(n);
            if self.kind == Kind::Writing {
                if self.plan == Some(Plan::Whole) {
                    // Half of it is no use.
                    (self.data, self.plan) = (None, Some(Plan::Skip));
                }
                if self.left == 0 {
                    (self.data, self.have, self.plan) = (None, 0, None);
                }
            }
        }
        Sought::Gone(n, all)
    }
}

/// `BOOL BackupSeek(HANDLE hFile, DWORD dwLowBytesToSeek, DWORD
/// dwHighBytesToSeek, LPDWORD lpdwLowByteSeeked, LPDWORD lpdwHighByteSeeked,
/// LPVOID *lpContext)`: forward in the data of this stream; past its end FALSE,
/// with the next header to come (Learn), and `ERROR_SEEK`. Without a context it
/// fails, and so it does and goes nowhere in a sparse block that is written, or
/// one that is read before all of its offset is; these leave the last error
/// (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn BackupSeek(
    _file: FileHandle,
    low: u32,
    high: u32,
    low_n: GuestPtr<u32>,
    high_n: GuestPtr<u32>,
    context: GuestPtr<Context>,
) -> u32 {
    if context.is_null() || low_n.is_null() || high_n.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let context = context.read();
    if context.is_null() {
        return 0;
    }
    low_n.probe_write();
    high_n.probe_write();
    let Ok(mut state) = lend(context) else { return boolean(Err(Win32::INVALID_PARAMETER)) };
    let sought = state.seek(u64::from(low) | u64::from(high) << 32);
    drop(state);
    let n = if let Sought::Gone(n, _) = sought { n } else { 0 };
    low_n.write(n as u32);
    high_n.write((n >> 32) as u32);
    match sought {
        Sought::Not => 0,
        Sought::Gone(_, all) => boolean(if all { Ok(()) } else { Err(SEEK) }),
    }
}
