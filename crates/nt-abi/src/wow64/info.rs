//! Information classes from 32-bit code (D1132): the classes whose
//! structures hold pointer-sized fields are converted, through the thunk
//! area; the others pass as they are. A class with pointer-sized fields
//! not converted yet fails with `STATUS_NOT_IMPLEMENTED`.
//!
//! An output is written by the 64-bit handler into the thunk area, then
//! narrowed into the caller's buffer by [`Out::finish`]: a structure
//! declared with both layouts (D1127) through its generated
//! [`Wow64Struct`] conversion, the rest here. Lengths are converted both
//! ways: the handler is given the room the x64 form needs for the caller's
//! x86 length, and the caller is told the x86 length of what the handler
//! reports.

use guest_mem::{GuestMemory, GuestMemoryExt};
use nt_types::NtStatus;
use nt_types::abi::{
    CacheRelationship, FileCompletionInformation, FileRenameInformation, GroupAffinity, GroupRelationship,
    JobObjectBasicLimitInformation, JobObjectExtendedLimitInformation, MemoryBasicInformation, MemoryRegionInformation,
    NumaNodeRelationship, ObjectTypeInformation, Plain, ProcessBasicInformation, ProcessorRelationship,
    SectionBasicInformation, SectionBasicInformation32, SectionImageInformation, SidAndAttributes, SidAndAttributes32,
    SystemBasicInformation, SystemLogicalProcessorInformation, SystemProcessInformation, SystemThreadInformation,
    ThreadBasicInformation, UnicodeString, UnicodeString32, Win32MemoryRegionInformation, Wow64Convert, Wow64Struct,
};
use nt_types::classes::{Call, Fit, Then, row, unknown};
use nt_types::procinfo::ProcessExtendedBasicInformation;
use nt_types::token::TokenGroupsAndPrivileges;

use super::{A, Ctx, Fixup, Thunk, handle64, redirect_system32};

/// The shape of an output, x64 and x86.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    /// One dual-layout structure.
    Struct { convert: Wow64Convert, size64: usize, size86: usize },
    /// An array of them.
    Array { convert: Wow64Convert, size64: usize, size86: usize },
    /// A `UNICODE_STRING` at the start of a head of `head64` (x64) or
    /// `head86` (x86) bytes, the rest of the head the same in both, then
    /// the string's characters.
    Unicode { head64: usize, head86: usize },
    /// One pointer-sized value (a handle's low half is the handle).
    Ptr,
    /// `SECTION_BASIC_INFORMATION`.
    SectionBasic,
    /// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` records, each with its own
    /// size.
    ProcessorRecords,
    /// A token class: a head with SID or ACL pointers into the data after
    /// it.
    Token(TokenHead),
}

/// The heads of the token classes converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenHead {
    /// `TOKEN_USER`, `TOKEN_MANDATORY_LABEL`: one `SID_AND_ATTRIBUTES`.
    SidAndAttributes,
    /// `TOKEN_OWNER`, `TOKEN_PRIMARY_GROUP`, `TOKEN_DEFAULT_DACL`: one
    /// pointer.
    Pointer,
    /// `TOKEN_GROUPS`: a count, then that many `SID_AND_ATTRIBUTES`.
    Groups,
    /// `TOKEN_GROUPS_AND_PRIVILEGES`, then its two lists of
    /// `SID_AND_ATTRIBUTES` (D1300).
    GroupsAndPrivileges,
}

/// A value 32-bit code sees differently from 64-bit code, set in the x64
/// form before it is narrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    None,
    /// `PebBaseAddress`: the PEB32.
    Peb,
    /// The same in the extended form, whose size is the x86 one.
    PebExtended,
    /// `TebBaseAddress`: the TEB32.
    Teb,
    /// `MaximumUserModeAddress`: the 32-bit limit.
    SystemBasic,
    /// A region reaching past the 32-bit limit ends there.
    Memory,
}

/// An information class's output, converted once the handler returns.
#[derive(Clone, Copy, Debug)]
pub struct Out {
    shape: Shape,
    fix: Fix,
    /// The handler's buffer in the thunk area, and its length.
    scratch: u64,
    len64: u32,
    /// The caller's buffer and its length.
    guest: u64,
    len32: u32,
    /// The handler's return length (an 8-byte slot), and the caller's
    /// (`ULONG` or `SIZE_T`: 4 bytes either way), or 0.
    ret_scratch: u64,
    ret_guest: u64,
    /// The handler's return length is a `SIZE_T`.
    ret_wide: bool,
}

/// `TOKEN_GROUPS.Groups`: after the count, at the pointer alignment.
const GROUPS64: usize = 8;
const GROUPS86: usize = 4;

/// Room for the processor records of 64 processors: a core, a module and
/// four caches each, and the package, node and group records.
const PROCESSOR_RECORDS: u32 = 64 * 6 * 56 + 0x1000;

fn grow(shape: Shape, len32: u32) -> u32 {
    let delta = |a: usize, b: usize| (a - b) as u32;
    match shape {
        Shape::Struct { size64, size86, .. } if len32 as usize >= size86 => size64 as u32,
        Shape::Struct { .. } => len32,
        Shape::Array { size64, size86, .. } => (len32 as usize / size86 * size64) as u32,
        Shape::Unicode { head64, head86 } if len32 as usize >= head86 => len32.saturating_add(delta(head64, head86)),
        Shape::Unicode { .. } => len32,
        Shape::Ptr if len32 == 4 => 8,
        Shape::Ptr => len32,
        Shape::SectionBasic if len32 as usize >= SectionBasicInformation32::SIZE => {
            SectionBasicInformation::SIZE as u32
        }
        Shape::SectionBasic => len32,
        // The handler gets room for every record: how many there are, and so
        // the x86 length, shows only once it has written them.
        Shape::ProcessorRecords => PROCESSOR_RECORDS,
        // The head of TOKEN_GROUPS doubles: room for twice the length.
        Shape::Token(_) => len32.saturating_mul(2).saturating_add(GROUPS64 as u32),
    }
}

/// The x86 length of an x64 return length.
fn shrink(shape: Shape, ret64: u64) -> u64 {
    match shape {
        Shape::Struct { size64, size86, .. } if ret64 == size64 as u64 => size86 as u64,
        Shape::Array { size64, size86, .. } => ret64.div_ceil(size64 as u64) * size86 as u64,
        Shape::Unicode { head64, head86 } if ret64 >= head64 as u64 => ret64 - (head64 - head86) as u64,
        Shape::Ptr if ret64 == 8 => 4,
        Shape::SectionBasic if ret64 == SectionBasicInformation::SIZE as u64 => SectionBasicInformation32::SIZE as u64,
        // A pointer without what it leads to (`TokenProcessTrustLevel`).
        Shape::Token(TokenHead::Pointer) if ret64 == 8 => 4,
        // Another token class's x86 form is the smaller: its x64 length is enough.
        _ => ret64,
    }
}

impl Out {
    /// Narrow the handler's output into the caller's buffer and give the
    /// caller the x86 return length. `Err` is the status the caller
    /// receives instead of `status`.
    pub(super) fn finish(&self, status: NtStatus, ctx: &Ctx, mem: &dyn GuestMemory) -> Result<(), NtStatus> {
        let av = |_| NtStatus::ACCESS_VIOLATION;
        let ret64 = if self.ret_wide {
            mem.read_u64(self.ret_scratch).map_err(av)?
        } else {
            u64::from(mem.read_u32(self.ret_scratch).map_err(av)?)
        };
        let mut ret86 = shrink(self.shape, ret64);
        let mut result = Ok(());
        if status.is_success() || status == NtStatus::BUFFER_OVERFLOW {
            let mut b = mem.read_vec(self.scratch, self.len64 as usize).map_err(av)?;
            let valid = match ret64 {
                0 => b.len(),
                n => (n as usize).min(b.len()),
            };
            self.fixup(&mut b, ctx);
            let x86 = self.narrow(&b[..valid]);
            let whole = self.shape_cuts() || x86.len() <= self.len32 as usize;
            if self.guest != 0 && whole {
                let n = x86.len().min(self.len32 as usize);
                mem.write(self.guest, &x86[..n]).map_err(av)?;
            }
            if self.guest == 0 && !self.shape_cuts() && whole {
                result = Err(NtStatus::ACCESS_VIOLATION);
            }
            if x86.len() > self.len32 as usize {
                result = Err(match self.shape {
                    Shape::ProcessorRecords => NtStatus::INFO_LENGTH_MISMATCH,
                    _ => NtStatus::BUFFER_TOO_SMALL,
                });
            }
            if matches!(self.shape, Shape::Token(_) | Shape::Unicode { .. } | Shape::ProcessorRecords) {
                ret86 = x86.len() as u64;
            }
        }
        if self.ret_guest != 0 {
            mem.write_u32(self.ret_guest, ret86 as u32).map_err(av)?;
        }
        result
    }

    /// Set the values 32-bit code sees differently in the x64 form `b`.
    fn fixup(&self, b: &mut [u8], ctx: &Ctx) {
        match self.fix {
            Fix::None => {}
            Fix::Peb => {
                if let Some(mut v) = ProcessBasicInformation::read_from(b) {
                    if v.peb_base_address == ctx.peb64 {
                        v.peb_base_address = ctx.peb32;
                    }
                    v.write_to(b);
                }
            }
            Fix::PebExtended => {
                if let Some(mut v) = ProcessExtendedBasicInformation::read_from(b) {
                    if v.basic.peb_base_address == ctx.peb64 {
                        v.basic.peb_base_address = ctx.peb32;
                    }
                    v.size = ProcessExtendedBasicInformation::X86_SIZE as u64;
                    v.write_to(b);
                }
            }
            Fix::Teb => {
                if let Some(mut v) = ThreadBasicInformation::read_from(b) {
                    if v.teb_base_address != 0 {
                        v.teb_base_address += ctx.teb32_delta;
                    }
                    v.write_to(b);
                }
            }
            Fix::SystemBasic => {
                if let Some(mut v) = SystemBasicInformation::read_from(b) {
                    v.maximum_user_mode_address = ctx.user_max;
                    v.write_to(b);
                }
            }
            Fix::Memory => {
                if let Some(mut v) = MemoryBasicInformation::read_from(b) {
                    let end = ctx.user_max + 1;
                    if v.base_address.saturating_add(v.region_size) > end {
                        v.region_size = end.saturating_sub(v.base_address);
                    }
                    v.write_to(b);
                }
            }
        }
    }

    /// Rebase a pointer of the x64 output (`head64` bytes of head) to the
    /// x86 one (`head86`): pointers into the data after the head move with
    /// it, NULL stays NULL.
    fn rebase(&self, p: u64, head64: usize, head86: usize) -> u32 {
        let data = self.scratch + head64 as u64;
        let end = self.scratch + u64::from(self.len64);
        if p >= data && p < end { (self.guest + head86 as u64 + (p - data)) as u32 } else { p as u32 }
    }

    /// The x86 form of the x64 output `b`.
    fn narrow(&self, b: &[u8]) -> Vec<u8> {
        match self.shape {
            Shape::Struct { convert, size64, size86 } => {
                let mut x86 = vec![0u8; size86];
                if b.len() >= size64 {
                    convert(false, b, &mut x86, &mut |p| p);
                }
                x86
            }
            Shape::Array { convert, size64, size86 } => {
                let n = b.len() / size64;
                let mut x86 = vec![0u8; n * size86];
                for (s, d) in b.chunks_exact(size64).zip(x86.chunks_exact_mut(size86)) {
                    convert(false, s, d, &mut |p| p);
                }
                x86
            }
            Shape::Unicode { head64, head86 } => {
                let Some(s) = UnicodeString::read_from(b) else { return b.to_vec() };
                let mut x86 = vec![0u8; head86];
                let s32 = UnicodeString32 {
                    length: s.length,
                    maximum_length: s.maximum_length,
                    buffer: self.rebase(s.buffer.addr(), head64, head86),
                };
                s32.write_to(&mut x86);
                if let (Some(from), Some(to)) =
                    (b.get(UnicodeString::SIZE..head64), x86.get_mut(UnicodeString32::SIZE..head86))
                {
                    to.copy_from_slice(from);
                }
                x86.extend_from_slice(b.get(head64..).unwrap_or_default());
                x86
            }
            Shape::Ptr => match u64::read_from(b) {
                Some(v) => (v as u32).to_le_bytes().to_vec(),
                None => b.to_vec(),
            },
            Shape::SectionBasic => {
                let Some(v) = SectionBasicInformation::read_from(b) else { return b.to_vec() };
                let x86 = SectionBasicInformation32 {
                    base_address: v.base_address as u32,
                    allocation_attributes: v.allocation_attributes,
                    maximum_size: v.maximum_size,
                };
                guest_mem::to_bytes(&x86)
            }
            Shape::ProcessorRecords => narrow_records(b),
            Shape::Token(head) => self.narrow_token(head, b),
        }
    }

    /// Whether an output too long for the caller is cut to its buffer.
    fn shape_cuts(&self) -> bool {
        !matches!(self.shape, Shape::ProcessorRecords)
    }

    fn narrow_token(&self, head: TokenHead, b: &[u8]) -> Vec<u8> {
        let sa = |me: &Self, at: usize, head64: usize, head86: usize| {
            let s = b.get(at..).and_then(SidAndAttributes::read_from).unwrap_or_default();
            SidAndAttributes32 { sid: me.rebase(s.sid, head64, head86), attributes: s.attributes }
        };
        let (head64, head86, mut x86) = match head {
            TokenHead::SidAndAttributes => {
                let (h64, h86) = (SidAndAttributes::SIZE, SidAndAttributes32::SIZE);
                (h64, h86, guest_mem::to_bytes(&sa(self, 0, h64, h86)))
            }
            TokenHead::Pointer => {
                let (h64, h86) = (u64::SIZE, u32::SIZE);
                let p = u64::read_from(b).unwrap_or_default();
                (h64, h86, self.rebase(p, h64, h86).to_le_bytes().to_vec())
            }
            TokenHead::Groups => {
                let n = u32::read_from(b).unwrap_or_default() as usize;
                let n = n.min(b.len().saturating_sub(GROUPS64) / SidAndAttributes::SIZE);
                let (h64, h86) = (GROUPS64 + n * SidAndAttributes::SIZE, GROUPS86 + n * SidAndAttributes32::SIZE);
                let mut x86 = (n as u32).to_le_bytes().to_vec();
                for i in 0..n {
                    x86.extend(guest_mem::to_bytes(&sa(self, GROUPS64 + i * SidAndAttributes::SIZE, h64, h86)));
                }
                (h64, h86, x86)
            }
            TokenHead::GroupsAndPrivileges => {
                let mut info = TokenGroupsAndPrivileges::read_from(b).unwrap_or_default();
                let (at64, at86) = (TokenGroupsAndPrivileges::SIZE, TokenGroupsAndPrivileges::X86_SIZE);
                let room = b.len().saturating_sub(at64) / SidAndAttributes::SIZE;
                let n = (info.sid_count as usize).saturating_add(info.restricted_sid_count as usize).min(room);
                let (h64, h86) = (at64 + n * SidAndAttributes::SIZE, at86 + n * SidAndAttributes32::SIZE);
                // The lists are the head's end: each entry halves.
                let list = |p: u64| match p {
                    0 => 0,
                    p => {
                        let entry = (p - self.scratch - at64 as u64) / SidAndAttributes::SIZE as u64;
                        self.guest + (at86 as u64) + entry * SidAndAttributes32::SIZE as u64
                    }
                };
                (info.sids, info.restricted_sids) = (list(info.sids), list(info.restricted_sids));
                info.privileges = u64::from(self.rebase(info.privileges, h64, h86));
                let mut x86 = vec![0u8; at86];
                TokenGroupsAndPrivileges::convert(false, &guest_mem::to_bytes(&info), &mut x86, &mut |p| p);
                for i in 0..n {
                    x86.extend(guest_mem::to_bytes(&sa(self, at64 + i * SidAndAttributes::SIZE, h64, h86)));
                }
                (h64, h86, x86)
            }
        };
        x86.resize(head86, 0);
        x86.extend_from_slice(b.get(head64..).unwrap_or_default());
        x86
    }
}

/// `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` records in the x86 layout.
fn narrow_records(b: &[u8]) -> Vec<u8> {
    fn one<T: Wow64Struct + Plain>(b: &[u8], x86: &mut Vec<u8>, set_size: impl Fn(&mut T, u32)) {
        let Some(mut v) = T::read_from(b) else { return };
        set_size(&mut v, T::X86_SIZE as u32);
        let at = x86.len();
        x86.resize(at + T::X86_SIZE, 0);
        T::convert(false, &guest_mem::to_bytes(&v), &mut x86[at..], &mut |p| p);
    }
    let (mut x86, mut at) = (Vec::new(), 0);
    // `Relationship`, `Size`.
    while let Some([relationship, size]) = b.get(at..).and_then(<[u32; 2]>::read_from) {
        let r = &b[at..];
        match relationship {
            // RelationNumaNode, RelationNumaNodeEx.
            1 | 6 => one::<NumaNodeRelationship>(r, &mut x86, |v, n| v.size = n),
            // RelationCache.
            2 => one::<CacheRelationship>(r, &mut x86, |v, n| v.size = n),
            // RelationGroup.
            4 => one::<GroupRelationship>(r, &mut x86, |v, n| v.size = n),
            _ => one::<ProcessorRelationship>(r, &mut x86, |v, n| v.size = n),
        }
        if size == 0 {
            break;
        }
        at += size as usize;
    }
    x86
}

/// The `SYSTEM_PROCESS_INFORMATION` records in the `len` bytes at `guest`,
/// x64 to x86 in place: each entry's threads and its name follow it, and
/// the entries are padded to 8 bytes in both.
pub(super) fn narrow_processes(mem: &dyn GuestMemory, guest: u64, len: u32, ret: u64) -> Result<(), NtStatus> {
    let av = |_| NtStatus::ACCESS_VIOLATION;
    let used = if ret == 0 { len } else { mem.read_u32(ret).map_err(av)?.min(len) };
    let b = mem.read_vec(guest, used as usize).map_err(av)?;
    let (mut x86, mut at) = (Vec::new(), 0usize);
    while let Some(e) = b.get(at..).and_then(SystemProcessInformation::read_from) {
        let start = x86.len();
        let threads = e.number_of_threads as usize;
        let name_at = at + SystemProcessInformation::SIZE + threads * SystemThreadInformation::SIZE;
        let name_to = start + SystemProcessInformation::X86_SIZE + threads * SystemThreadInformation::X86_SIZE;
        let name = b.get(name_at..name_at + usize::from(e.image_name.length)).unwrap_or_default();
        let end = (name_to + name.len() + 2).next_multiple_of(8);
        x86.resize(end, 0);
        let mut head = e;
        head.next_entry_offset = if e.next_entry_offset == 0 { 0 } else { (end - start) as u32 };
        SystemProcessInformation::convert(false, &guest_mem::to_bytes(&head), &mut x86[start..], &mut |p| p);
        let image_name = UnicodeString32 {
            length: e.image_name.length,
            maximum_length: e.image_name.maximum_length,
            buffer: if e.image_name.buffer.addr() == 0 { 0 } else { (guest + name_to as u64) as u32 },
        };
        image_name.write_to(&mut x86[start + SystemProcessInformation::x86_offset("image_name")..]);
        for i in 0..threads {
            let from = at + SystemProcessInformation::SIZE + i * SystemThreadInformation::SIZE;
            let to = start + SystemProcessInformation::X86_SIZE + i * SystemThreadInformation::X86_SIZE;
            let Some(from) = b.get(from..from + SystemThreadInformation::SIZE) else { break };
            SystemThreadInformation::convert(false, from, &mut x86[to..], &mut |p| p);
        }
        x86[name_to..name_to + name.len()].copy_from_slice(name);
        if e.next_entry_offset == 0 {
            break;
        }
        at += e.next_entry_offset as usize;
    }
    mem.write(guest, &x86).map_err(av)?;
    if ret != 0 {
        mem.write_u32(ret, x86.len() as u32).map_err(av)?;
    }
    Ok(())
}

/// Route an output of `shape` through the thunk area: arguments `buf`,
/// `len` and `ret` are the call's buffer, length and return length.
pub(super) fn out(
    t: &mut Thunk<'_>,
    shape: Shape,
    fix: Fix,
    [buf, len, ret]: [usize; 3],
    ret_wide: bool,
) -> Result<(), NtStatus> {
    let a = t.call.args;
    let len32 = a[len] as u32;
    let ret_scratch = t.put(&[0u8; 8])?;
    let len64 = grow(shape, len32).min(u32::try_from(t.room()).unwrap_or(u32::MAX));
    let scratch = t.alloc(u64::from(len64))?;
    t.mem.write(scratch, &vec![0u8; len64 as usize]).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    // Processor records are counted even when only their length is asked.
    let asks_size = a[buf] == 0 && !matches!(shape, Shape::ProcessorRecords);
    t.call.args[buf] = if asks_size { 0 } else { scratch };
    // No buffer and no length is a question for the length, also of a class
    // short enough for what `grow` adds.
    t.call.args[len] = if asks_size && len32 == 0 { 0 } else { u64::from(len64) };
    t.call.args[ret] = ret_scratch;
    t.fixups.push(Fixup::Out(Out {
        shape,
        fix,
        scratch,
        len64,
        guest: a[buf],
        len32,
        ret_scratch,
        ret_guest: a[ret],
        ret_wide,
    }));
    Ok(())
}

fn of<T: Wow64Struct + Plain>() -> Shape {
    Shape::Struct { convert: T::convert, size64: T::SIZE, size86: T::X86_SIZE }
}

fn array_of<T: Wow64Struct + Plain>() -> Shape {
    Shape::Array { convert: T::convert, size64: T::SIZE, size86: T::X86_SIZE }
}

const UNICODE: Shape = Shape::Unicode { head64: UnicodeString::SIZE, head86: UnicodeString32::SIZE };

/// The checks of the class in argument `class`, as 32-bit code has them
/// (D1645): `Ok(true)` if they end the call, with [`Thunk::answer`] and the
/// return length set. What a class of both widths checks alike is the
/// handler's, and so are the handle's checks: a class that only 32-bit code
/// is refused, or that only the x86 form's length tells apart, is answered
/// here without a look at the handle.
fn checked(t: &mut Thunk<'_>, call: Call, class: usize, [buf, len, ret]: [usize; 3]) -> Result<bool, NtStatus> {
    let a = t.call.args;
    let (class, length) = (a[class] as u32, a[len] as u32);
    let Some(r) = row(call, class, true) else { return Err(unknown(call, true, a[buf], length)) };
    let wide = row(call, class, false);
    if call == Call::SystemEx {
        let input = a[2] as u32;
        if input == 0 && r.input.0 > 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        r.check_align(a[buf], length).map_err(|(s, _)| s)?;
        if !(r.input.0..=r.input.1).contains(&input) {
            return Err(r.bad_input);
        }
    } else {
        r.check_align(a[buf], length).map_err(|(s, _)| s)?;
    }
    let same = wide.is_some_and(|w| w == r || (w.then == r.then && w.fit == Fit::Any));
    // How many processors there are is the handler's to know.
    let counted = matches!(r.fit, Fit::Own | Fit::PerProcessor(_));
    if same || counted {
        return Ok(false);
    }
    let (status, told) = match (r.check_length(call, length, 0), r.then) {
        (Err(refusal), _) => refusal,
        (Ok(()), Then::Lacks) => (NtStatus::NOT_IMPLEMENTED, None),
        (Ok(()), Then::Refuses(status, told)) => (status, told),
        (Ok(()), Then::Answers) => return Ok(false),
    };
    answer(t, status, told, ret)?;
    Ok(true)
}

/// End the call with `status`, and `told` at the return length of argument
/// `ret`.
fn answer(t: &mut Thunk<'_>, status: NtStatus, told: Option<u32>, ret: usize) -> Result<(), NtStatus> {
    if let Some(n) = told
        && t.call.args[ret] != 0
    {
        t.mem.write_u32(t.call.args[ret], n).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
    }
    t.answer = Some(status);
    Ok(())
}

/// `NtQueryInformationProcess` (`ProcessHandle, Class, Buffer, Length,
/// ReturnLength`).
pub(super) fn process(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::memory as m;
    use nt_types::procinfo as p;
    const PLACE: [usize; 3] = [2, 3, 4];
    if checked(t, Call::Process, 1, PLACE)? {
        return Ok(());
    }
    let a = t.call.args;
    let length = a[3] as u32 as usize;
    let (shape, fix) = match a[1] as u32 {
        m::PROCESS_BASIC_INFORMATION if length == p::ProcessExtendedBasicInformation::X86_SIZE => {
            (of::<p::ProcessExtendedBasicInformation>(), Fix::PebExtended)
        }
        m::PROCESS_BASIC_INFORMATION => (of::<ProcessBasicInformation>(), Fix::Peb),
        // ProcessDebugPort, ProcessDebugObjectHandle.
        7 | 30 | m::PROCESS_WOW64_INFORMATION => (Shape::Ptr, Fix::None),
        // ProcessImageFileName, ...Win32, ProcessCommandLineInformation.
        27 | m::PROCESS_IMAGE_FILE_NAME_WIN32 | 60 => (UNICODE, Fix::None),
        p::PROCESS_QUOTA_LIMITS if length == p::QuotaLimits::X86_SIZE => (of::<p::QuotaLimits>(), Fix::None),
        p::PROCESS_QUOTA_LIMITS => (of::<p::QuotaLimitsEx>(), Fix::None),
        // ProcessImageInformation.
        37 => (of::<SectionImageInformation>(), Fix::None),
        _ => return Ok(()),
    };
    out(t, shape, fix, PLACE, false)
}

/// `NtSetInformationProcess` (`ProcessHandle, Class, Buffer, Length`).
pub(super) fn set_process(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::procinfo as p;
    match t.call.args[1] as u32 {
        p::PROCESS_QUOTA_LIMITS if t.call.args[3] as u32 as usize == p::QuotaLimits::X86_SIZE => {
            widen_struct::<p::QuotaLimits>(t, [2, 3])
        }
        p::PROCESS_QUOTA_LIMITS => widen_struct::<p::QuotaLimitsEx>(t, [2, 3]),
        nt_types::memory::PROCESS_INSTRUMENTATION_CALLBACK => super::icb::set(t),
        _ => Ok(()),
    }
}

/// `NtSetInformationVirtualMemory` (`ProcessHandle, Class, NumberOfEntries,
/// VirtualAddresses, ...`): each `MEMORY_RANGE_ENTRY` widened.
pub(super) fn memory_ranges(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::procinfo::{MemoryRange, VM_MAX_RANGES};
    let (count, list) = (t.call.args[2], t.call.args[3]);
    if count == 0 || count > VM_MAX_RANGES {
        return Ok(());
    }
    let Ok(x86) = t.mem.read_vec(list, count as usize * MemoryRange::X86_SIZE) else { return Ok(()) };
    let mut x64 = vec![0u8; count as usize * MemoryRange::SIZE];
    let to = x64.as_chunks_mut::<{ MemoryRange::SIZE }>().0;
    for (from, to) in x86.as_chunks::<{ MemoryRange::X86_SIZE }>().0.iter().zip(to) {
        MemoryRange::convert(true, from, to, &mut |p| p);
    }
    t.call.args[3] = t.put(&x64)?;
    Ok(())
}

/// `NtQuerySystemInformation` (`Class, Buffer, Length, ReturnLength`).
pub(super) fn system(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::memory as m;
    use nt_types::procinfo as p;
    const PLACE: [usize; 3] = [1, 2, 3];
    let class = t.call.args[0] as u32;
    // The table's own request says what its buffer needs (D797).
    if class == m::SYSTEM_FIRMWARE_TABLE_INFORMATION || checked(t, Call::System, 0, PLACE)? {
        return Ok(());
    }
    let (shape, fix) = match class {
        m::SYSTEM_BASIC_INFORMATION => (of::<SystemBasicInformation>(), Fix::SystemBasic),
        p::SYSTEM_REGISTRY_QUOTA_INFORMATION => (of::<p::RegistryQuota>(), Fix::None),
        // SystemEmulationBasicInformation: what 32-bit code is given.
        62 => {
            t.call.args[0] = u64::from(m::SYSTEM_BASIC_INFORMATION);
            (of::<SystemBasicInformation>(), Fix::SystemBasic)
        }
        // SystemVerifierInformation: nothing is written, in a length that is
        // the x86 form's.
        51 => return answer(t, NtStatus::SUCCESS, Some(0), PLACE[2]),
        // SystemNumaProcessorMap, with a node from the x64 form's length on.
        55 if t.call.args[2] as u32 as usize >= p::NumaProcessorMap::SIZE => (of::<p::NumaProcessorMap>(), Fix::None),
        // SystemBasicPerformanceInformation.
        123 => (of::<p::BasicPerformance>(), Fix::None),
        p::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION => {
            whole_records(t, PLACE[1]);
            return Ok(());
        }
        // The x64 records go to the caller's buffer, which a caller sizes by
        // the length returned; there is no knowing beforehand how much room
        // the x86 ones take.
        m::SYSTEM_PROCESS_INFORMATION => {
            let a = t.call.args;
            t.fixups.push(Fixup::Processes { guest: a[1], len: a[2] as u32, ret: a[3] });
            return Ok(());
        }
        _ => return Ok(()),
    };
    out(t, shape, fix, PLACE, false)
}

/// The processors' times from 32-bit code: as many whole records as the
/// length of argument `len` holds, where 64-bit code must say a whole number.
fn whole_records(t: &mut Thunk<'_>, len: usize) {
    let (length, record) = (t.call.args[len] as u32, nt_types::procinfo::ProcessorPerformance::SIZE as u32);
    if length >= record {
        t.call.args[len] = u64::from(length / record * record);
    }
}

/// `NtQuerySystemInformationEx` (`Class, Input, InputLength, Buffer,
/// Length, ReturnLength`).
pub(super) fn system_ex(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::memory as m;
    const PLACE: [usize; 3] = [3, 4, 5];
    if checked(t, Call::SystemEx, 0, PLACE)? {
        return Ok(());
    }
    match t.call.args[0] as u32 {
        m::SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION => out(t, Shape::ProcessorRecords, Fix::None, PLACE, false),
        // SystemLogicalProcessorInformation.
        73 => out(t, array_of::<SystemLogicalProcessorInformation>(), Fix::None, PLACE, false),
        nt_types::procinfo::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION => {
            whole_records(t, PLACE[1]);
            Ok(())
        }
        // The process handle it asks about: 4 bytes, or none in an input
        // that is too short for one.
        m::SYSTEM_CPU_SET_INFORMATION | 181 | 230 => {
            let h = match t.call.args[2] as u32 {
                4.. => t.mem.read_u32(t.call.args[1]).map_err(|_| NtStatus::ACCESS_VIOLATION)?,
                _ => 0,
            };
            t.call.args[1] = t.put(&handle64(h).to_le_bytes())?;
            t.call.args[2] = u64::SIZE as u64;
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `NtQueryInformationJobObject` (`JobHandle, Class, Buffer, Length,
/// ReturnLength`).
pub(super) fn job(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::sync::job as j;
    let shape = match t.call.args[1] as u32 {
        j::BASIC_LIMIT_INFORMATION => of::<JobObjectBasicLimitInformation>(),
        j::EXTENDED_LIMIT_INFORMATION => of::<JobObjectExtendedLimitInformation>(),
        _ => return Ok(()),
    };
    out(t, shape, Fix::None, [2, 3, 4], false)
}

/// `NtSetInformationJobObject` (`JobHandle, Class, Buffer, Length`).
pub(super) fn set_job(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::sync::job as j;
    match t.call.args[1] as u32 {
        j::BASIC_LIMIT_INFORMATION => widen_struct::<JobObjectBasicLimitInformation>(t, [2, 3]),
        j::EXTENDED_LIMIT_INFORMATION => widen_struct::<JobObjectExtendedLimitInformation>(t, [2, 3]),
        _ => Ok(()),
    }
}

/// The dual-layout structure arguments `buf` and `len` give, widened; the
/// x64 size from 32-bit code passes as 0, which the handler refuses.
pub(super) fn widen_struct<T: Wow64Struct + Plain>(t: &mut Thunk<'_>, [buf, len]: [usize; 2]) -> Result<(), NtStatus> {
    let len32 = t.call.args[len] as u32 as usize;
    if len32 != T::X86_SIZE {
        if len32 == T::SIZE {
            t.call.args[len] = 0;
        }
        return Ok(());
    }
    let Ok(x86) = t.mem.read_vec(t.call.args[buf], T::X86_SIZE) else { return Ok(()) };
    let mut x64 = vec![0u8; T::SIZE];
    T::convert(true, &x86, &mut x64, &mut |p| p);
    t.call.args[buf] = t.put(&x64)?;
    t.call.args[len] = T::SIZE as u64;
    Ok(())
}

/// `NtQueryVirtualMemory` (`ProcessHandle, BaseAddress, Class, Buffer,
/// Length, ReturnLength`): an address past the 32-bit limit is refused as
/// Windows refuses it.
pub(super) fn memory(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    if t.call.args[1] > t.ctx.user_max {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let (shape, fix) = match t.call.args[2] as u32 {
        nt_types::memory::MEMORY_BASIC_INFORMATION => (of::<MemoryBasicInformation>(), Fix::Memory),
        // MemoryMappedFilenameInformation.
        2 => (UNICODE, Fix::None),
        // How long a working set is, is not known beforehand, so the handler
        // writes the x86 blocks itself (D1154). The return length is a slot.
        c
        @ (nt_types::memory::MEMORY_WORKING_SET_INFORMATION | nt_types::memory::MEMORY_WORKING_SET_EX_INFORMATION) => {
            t.call.args[2] = u64::from(c | nt_types::memory::MEMORY_WORKING_SET_X86);
            t.call.args[4] &= 0xFFFF_FFFF;
            if let guest @ 1.. = t.call.args[5] {
                let scratch = t.put(&[0u8; 8])?;
                t.call.args[5] = scratch;
                t.fixups.push(Fixup::Slot { scratch, guest, before: 0 });
            }
            return Ok(());
        }
        // A buffer too short for all of it gets the documented part (D997).
        nt_types::memory::MEMORY_REGION_INFORMATION
            if t.call.args[4] as u32 as usize >= MemoryRegionInformation::X86_SIZE =>
        {
            (of::<MemoryRegionInformation>(), Fix::None)
        }
        nt_types::memory::MEMORY_REGION_INFORMATION => (of::<Win32MemoryRegionInformation>(), Fix::None),
        // minwine's own bit is no class of a program's.
        c if c & nt_types::memory::MEMORY_WORKING_SET_X86 != 0 => return Err(NtStatus::INVALID_INFO_CLASS),
        // The others are the handler's to refuse.
        _ => return Ok(()),
    };
    out(t, shape, fix, [3, 4, 5], true)
}

/// `NtQueryObject` (`Handle, Class, Buffer, Length, ReturnLength`).
pub(super) fn object(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    let shape = match t.call.args[1] as u32 {
        // ObjectNameInformation.
        1 => UNICODE,
        // ObjectTypeInformation: its name, then 32-bit fields only.
        2 => Shape::Unicode {
            head64: ObjectTypeInformation::SIZE,
            head86: ObjectTypeInformation::SIZE - (UnicodeString::SIZE - UnicodeString32::SIZE),
        },
        // ObjectTypesInformation.
        3 => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Ok(()),
    };
    out(t, shape, Fix::None, [2, 3, 4], false)
}

/// `NtQueryInformationThread` (`ThreadHandle, Class, Buffer, Length,
/// ReturnLength`).
pub(super) fn thread(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::sync::thread as c;
    const PLACE: [usize; 3] = [2, 3, 4];
    if checked(t, Call::Thread, 1, PLACE)? {
        return Ok(());
    }
    let (shape, fix) = match t.call.args[1] as u32 {
        c::BASIC_INFORMATION => (of::<ThreadBasicInformation>(), Fix::Teb),
        c::QUERY_SET_WIN32_START_ADDRESS => (Shape::Ptr, Fix::None),
        c::NAME_INFORMATION => (UNICODE, Fix::None),
        // ThreadGroupInformation, ThreadSystemThreadInformation.
        30 => (of::<GroupAffinity>(), Fix::None),
        40 => (of::<SystemThreadInformation>(), Fix::None),
        _ => return Ok(()),
    };
    out(t, shape, fix, PLACE, false)
}

/// `NtQueryMutant` (`MutantHandle, Class, Buffer, Length, ReturnLength`):
/// MutantOwnerInformation is a `CLIENT_ID`.
pub(super) fn mutant(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    match t.call.args[1] as u32 {
        1 => out(t, of::<nt_types::abi::ClientId>(), Fix::None, [2, 3, 4], false),
        _ => Ok(()),
    }
}

/// `NtSetInformationThread` (`ThreadHandle, Class, Buffer, Length`).
pub(super) fn set_thread(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::sync::thread as c;
    match t.call.args[1] as u32 {
        c::AFFINITY_MASK | c::QUERY_SET_WIN32_START_ADDRESS => widen_ptr(t, [2, 3], false),
        // ThreadImpersonationToken.
        5 => widen_ptr(t, [2, 3], true),
        c::NAME_INFORMATION => {
            if t.call.args[3] as usize == UnicodeString32::SIZE {
                t.arg(2, A::Us)?;
                t.call.args[3] = UnicodeString::SIZE as u64;
            }
            Ok(())
        }
        30 => Err(NtStatus::NOT_IMPLEMENTED),
        _ => Ok(()),
    }
}

/// A class's one pointer-sized input value, widened.
pub(super) fn widen_ptr(t: &mut Thunk<'_>, [buf, len]: [usize; 2], signed: bool) -> Result<(), NtStatus> {
    let (p, n) = (t.call.args[buf], t.call.args[len] as u32);
    if n != 4 {
        return Ok(());
    }
    let Some(v) = t.read::<u32>(p) else { return Ok(()) };
    let v = if signed { handle64(v) } else { u64::from(v) };
    t.call.args[buf] = t.put(&v.to_le_bytes())?;
    t.call.args[len] = 8;
    Ok(())
}

/// `NtQuerySection` (`SectionHandle, Class, Buffer, Length,
/// ReturnLength`).
pub(super) fn section(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    match t.call.args[1] as u32 {
        // SectionBasicInformation.
        0 => out(t, Shape::SectionBasic, Fix::None, [2, 3, 4], true),
        // SectionImageInformation.
        1 => out(t, of::<SectionImageInformation>(), Fix::None, [2, 3, 4], true),
        // SectionOriginalBaseInformation.
        3 => out(t, Shape::Ptr, Fix::None, [2, 3, 4], true),
        // The others are the handler's to refuse.
        _ => Ok(()),
    }
}

/// `NtQueryInformationToken` (`TokenHandle, Class, Buffer, Length,
/// ReturnLength`).
pub(super) fn token(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::token::class as tc;
    let shape = match t.call.args[1] as u32 {
        // TokenUser, TokenIntegrityLevel.
        1 | 25 => Shape::Token(TokenHead::SidAndAttributes),
        // TokenOwner, TokenPrimaryGroup, TokenDefaultDacl.
        4..=6 => Shape::Token(TokenHead::Pointer),
        tc::APP_CONTAINER_SID | tc::PROCESS_TRUST_LEVEL => Shape::Token(TokenHead::Pointer),
        tc::GROUPS
        | tc::RESTRICTED_SIDS
        | tc::LOGON_SID
        | tc::CAPABILITIES
        | tc::DEVICE_GROUPS
        | tc::RESTRICTED_DEVICE_GROUPS => Shape::Token(TokenHead::Groups),
        tc::GROUPS_AND_PRIVILEGES => Shape::Token(TokenHead::GroupsAndPrivileges),
        tc::LINKED_TOKEN => Shape::Ptr,
        // Windows' 32-bit code does not have this class (run 51923981536,
        // D1401).
        tc::IS_RESTRICTED => return Err(NtStatus::INVALID_INFO_CLASS),
        // TokenAccessInformation, and the claims (attribute lists).
        22 | 33..=36 | 39 => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Ok(()),
    };
    out(t, shape, Fix::None, [2, 3, 4], false)
}

/// `NtSetInformationFile` (`FileHandle, IoStatusBlock, Buffer, Length,
/// Class`): the rename and link classes (a root directory handle) and the
/// completion classes (a port and a key) are widened.
pub(super) fn set_file(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    use nt_types::file::info_class as c;
    t.arg(1, A::Io)?;
    let (p, len32) = (t.call.args[2], t.call.args[3] as u32 as usize);
    match t.call.args[4] as u32 {
        c::FILE_RENAME_INFORMATION | c::FILE_LINK_INFORMATION | c::FILE_RENAME_INFORMATION_EX | 72 => {
            const HEAD86: usize = FileRenameInformation::X86_SIZE;
            if len32 < HEAD86 {
                return Ok(());
            }
            let Some(head) = t.read::<[u8; HEAD86]>(p) else { return Ok(()) };
            let Ok(name) = t.mem.read_vec(p + HEAD86 as u64, len32 - HEAD86) else { return Ok(()) };
            let mut x64 = vec![0u8; FileRenameInformation::SIZE];
            FileRenameInformation::convert(true, &head, &mut x64, &mut |v| v);
            let mut new = FileRenameInformation::read_from(&x64).expect("the struct's size");
            // The new name is redirected as an opened one is (D1128).
            let units = (new.file_name_length as usize).min(name.len()) / 2;
            let text: Vec<u16> = name.as_chunks::<2>().0[..units].iter().map(|c| u16::from_le_bytes(*c)).collect();
            let name = match redirect_system32(&text, t.ctx.fs_redirect) {
                Some(n) if new.root_directory == 0 => {
                    new.file_name_length = 2 * n.len() as u32;
                    n.iter().flat_map(|c| c.to_le_bytes()).collect()
                }
                _ => name,
            };
            x64 = guest_mem::to_bytes(&new).to_vec();
            x64.extend_from_slice(&name);
            t.call.args[3] = x64.len() as u64;
            t.call.args[2] = t.put(&x64)?;
        }
        c::FILE_MAILSLOT_SET_INFORMATION => {
            if len32 < size_of::<u32>() {
                return Ok(());
            }
            let Some(at) = t.read::<[u8; 4]>(p) else { return Ok(()) };
            t.call.args[3] = size_of::<u64>() as u64;
            t.call.args[2] = t.put(&u64::from(u32::from_le_bytes(at)).to_le_bytes())?;
        }
        c::FILE_COMPLETION_INFORMATION | 61 => {
            const X86: usize = FileCompletionInformation::X86_SIZE;
            if len32 != X86 {
                return Ok(());
            }
            let Some(head) = t.read::<[u8; X86]>(p) else { return Ok(()) };
            let mut x64 = [0u8; FileCompletionInformation::SIZE];
            FileCompletionInformation::convert(true, &head, &mut x64, &mut |v| v);
            t.call.args[3] = x64.len() as u64;
            t.call.args[2] = t.put(&x64)?;
        }
        _ => {}
    }
    Ok(())
}
