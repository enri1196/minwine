//! The native calls 32-bit code had no conversion for until D1222:
//! `NtCreateUserProcess`, `NtSetTimerEx`, `NtQueryDirectoryObject` and
//! `NtQueryOpenSubKeysEx`.
//!
//! The last two answer with records that point into the caller's buffer,
//! behind which their strings follow. How many records there are shows only
//! once the handler has written them, so it writes them to all that is left
//! of the thunk area, and [`Native::finish`] builds the x86 form of those
//! that fit the caller's buffer.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::NtStatus;
use nt_types::abi::{
    KeyOpenSubkeysInformation, KeyPidArray, Plain, RtlUserProcessParameters, TimerSetCoalescableTimerInfo,
    UnicodeString, UnicodeString32, Wow64Struct,
};
use nt_types::create_process::{self as cp, user};

use super::A::{H, Oa, V};
use super::{Fixup, Thunk, handle64};

/// What to write back after one of these calls.
#[derive(Clone, Copy, Debug)]
pub enum Native {
    /// `NtQueryDirectoryObject`'s entries, and its `Context` (`ULONG`s at
    /// `context`, the thunk area's and the caller's).
    Directory { list: List, context: (u64, u64) },
    /// `NtQueryOpenSubKeysEx`'s `KEY_OPEN_SUBKEYS_INFORMATION`.
    OpenSubKeys(List),
    /// `NtCreateUserProcess`'s `PS_CREATE_INFO`, on success.
    CreateInfo { scratch: u64, guest: u64 },
}

/// A list of records with their strings: where the handler writes it, the
/// caller's buffer and its length, and the needed length's two places (the
/// caller's 0 if it wants none).
#[derive(Clone, Copy, Debug)]
pub struct List {
    scratch: u64,
    guest: u64,
    len32: u32,
    needed: (u64, u64),
}

fn av<E>(_: E) -> NtStatus {
    NtStatus::ACCESS_VIOLATION
}

impl List {
    /// Send arguments `buf`, `len` and `ret` of the call to the thunk area,
    /// all that is left of it: the last thing a conversion allocates.
    fn route(t: &mut Thunk<'_>, [buf, len, ret]: [usize; 3]) -> Result<List, NtStatus> {
        let a = t.call.args;
        let needed = t.put(&[0u8; 8])?;
        let room = u32::try_from(t.room()).unwrap_or(u32::MAX);
        let scratch = t.alloc(u64::from(room))?;
        t.call.args[buf] = scratch;
        t.call.args[len] = u64::from(room);
        t.call.args[ret] = needed;
        Ok(List { scratch, guest: a[buf], len32: a[len] as u32, needed: (needed, a[ret]) })
    }

    fn write_needed(&self, mem: &dyn GuestMemory, n: u32) -> Result<(), NtStatus> {
        if self.needed.1 == 0 { Ok(()) } else { mem.write_u32(self.needed.1, n).map_err(av) }
    }

    /// The handler found the thunk area itself too small: its x64 length,
    /// which is more than the x86 form needs.
    fn too_small(&self, mem: &dyn GuestMemory) -> Result<(), NtStatus> {
        self.write_needed(mem, mem.read_u32(self.needed.0).map_err(av)?)
    }
}

/// A string of a record, with `nul` bytes after its text.
fn text(mem: &dyn GuestMemory, s: UnicodeString, nul: usize) -> Result<Vec<u8>, NtStatus> {
    mem.read_vec(s.buffer.addr(), usize::from(s.length) + nul).map_err(av)
}

/// `s` with its text at `at` in 32-bit memory.
fn moved(s: UnicodeString, at: u64) -> Vec<u8> {
    guest_mem::to_bytes(&UnicodeString32 { length: s.length, maximum_length: s.maximum_length, buffer: at as u32 })
}

impl Native {
    pub(super) fn finish(&self, status: NtStatus, mem: &dyn GuestMemory) -> Result<(), NtStatus> {
        match self {
            Native::Directory { list, .. } | Native::OpenSubKeys(list) if status == NtStatus::BUFFER_TOO_SMALL => {
                list.too_small(mem)
            }
            _ if !status.is_success() => Ok(()),
            Native::Directory { list, context } => directory(list, *context, mem),
            Native::OpenSubKeys(list) => open_sub_keys(list, mem),
            Native::CreateInfo { scratch, guest } => {
                // The state, and the success state's union: `OutputFlags`,
                // then handles and addresses that minwine reports as 0
                // (D991).
                const fn word(offset: u64) -> usize {
                    offset as usize / 4
                }
                let done: [u32; word(user::CREATE_INFO_SIZE)] = mem.read_pod(GuestPtr::new(*scratch)).map_err(av)?;
                let guest = GuestPtr::<[u32; word(user::CREATE_INFO_SIZE_X86)]>::new(*guest);
                let mut info = mem.read_pod(guest).map_err(av)?;
                info[word(user::STATE_OFFSET_X86)] = done[word(user::STATE_OFFSET)];
                info[word(user::UNION_OFFSET_X86)..].fill(0);
                info[word(user::UNION_OFFSET_X86)] = done[word(user::UNION_OFFSET)];
                mem.write_pod(guest, &info).map_err(av)
            }
        }
    }
}

/// `OBJECT_DIRECTORY_INFORMATION` entries (D984's layout): as many as fit
/// the caller's buffer in their x86 form. The scan goes on after the last one
/// given.
fn directory(list: &List, context: (u64, u64), mem: &dyn GuestMemory) -> Result<(), NtStatus> {
    const ENTRY86: usize = 2 * UnicodeString32::SIZE;
    let mut entries: Vec<[(UnicodeString, Vec<u8>); 2]> = Vec::new();
    let at = GuestPtr::<UnicodeString>::new(list.scratch);
    loop {
        let i = 2 * entries.len();
        let (name, ty) = (mem.read_pod(at.add(i)).map_err(av)?, mem.read_pod(at.add(i + 1)).map_err(av)?);
        // The zeroed entry that ends the list.
        if name.buffer.addr() == 0 {
            break;
        }
        entries.push([(name, text(mem, name, 2)?), (ty, text(mem, ty, 2)?)]);
    }
    let size_of = |n: usize| -> usize {
        let texts: usize = entries[..n].iter().map(|[name, ty]| name.1.len() + ty.1.len()).sum();
        (n + 1) * ENTRY86 + texts
    };
    let fit = (1..=entries.len()).take_while(|&n| size_of(n) <= list.len32 as usize).last().unwrap_or(0);
    if fit == 0 {
        list.write_needed(mem, size_of(entries.len().min(1)) as u32)?;
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let (mut head, mut strings) = (Vec::new(), Vec::<u8>::new());
    let texts = list.guest + ((fit + 1) * ENTRY86) as u64;
    for (s, text) in entries[..fit].iter().flatten() {
        head.extend(moved(*s, texts + strings.len() as u64));
        strings.extend(text);
    }
    head.resize((fit + 1) * ENTRY86, 0);
    head.extend(strings);
    mem.write(list.guest, &head).map_err(av)?;
    let next = mem.read_u32(context.0).map_err(av)?;
    mem.write_u32(context.1, next - (entries.len() - fit) as u32).map_err(av)?;
    list.write_needed(mem, head.len() as u32)?;
    if fit < entries.len() { Err(NtStatus::MORE_ENTRIES) } else { Ok(()) }
}

/// `KEY_OPEN_SUBKEYS_INFORMATION`: all of it, or its length.
fn open_sub_keys(list: &List, mem: &dyn GuestMemory) -> Result<(), NtStatus> {
    // The array follows `Count` at the pointer alignment.
    const HEAD86: usize = u32::SIZE;
    let count = mem.read_u32(list.scratch).map_err(av)? as usize;
    let array = GuestPtr::<KeyPidArray>::new(list.scratch + KeyOpenSubkeysInformation::SIZE as u64);
    let texts = HEAD86 + count * KeyPidArray::X86_SIZE;
    let (mut x86, mut names) = ((count as u32).to_le_bytes().to_vec(), Vec::<u8>::new());
    for i in 0..count {
        let key = mem.read_pod(array.add(i)).map_err(av)?;
        let name = text(mem, key.key_name, 0)?;
        x86.extend((key.process_id as u32).to_le_bytes());
        x86.extend(moved(key.key_name, list.guest + (texts + names.len()) as u64));
        names.extend(name);
    }
    x86.extend(names);
    list.write_needed(mem, x86.len() as u32)?;
    if x86.len() > list.len32 as usize {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    mem.write(list.guest, &x86).map_err(av)
}

/// A `ULONG` output the decoder will take.
fn ulong_out(p: u64) -> bool {
    p != 0 && p.is_multiple_of(4)
}

/// `NtQueryDirectoryObject` (`DirectoryHandle, Buffer, Length,
/// ReturnSingleEntry, RestartScan, Context, ReturnLength`). Arguments the
/// decoder refuses pass on as they are.
pub(super) fn query_directory(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    let a = t.call.args;
    let aligned = a[2] as u32 == 0 || a[1].is_multiple_of(4);
    let Some(start) = t.read::<u32>(a[5]).filter(|_| aligned && a[6].is_multiple_of(4)) else { return Ok(()) };
    let context = t.put(&start.to_le_bytes())?;
    let list = List::route(t, [1, 2, 6])?;
    t.call.args[5] = context;
    t.fixups.push(Fixup::Native(Native::Directory { list, context: (context, a[5]) }));
    Ok(())
}

/// `NtQueryOpenSubKeysEx` (`TargetKey, BufferLength, Buffer,
/// RequiredSize`).
pub(super) fn open_subkeys(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    t.args(&[Oa, V, V, V])?;
    let a = t.call.args;
    let aligned = a[1] as u32 == 0 || a[2].is_multiple_of(4);
    if aligned && ulong_out(a[3]) {
        let list = List::route(t, [2, 1, 3])?;
        t.fixups.push(Fixup::Native(Native::OpenSubKeys(list)));
    }
    Ok(())
}

/// `NtSetTimerEx` (`TimerHandle, Class, Information, Length`): the one
/// class's structure. Its routine runs as `NtSetTimer`'s does (D1143), and
/// `WakeContext`'s head is the same in both widths.
pub(super) fn set_timer_ex(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    type Info = TimerSetCoalescableTimerInfo;
    if t.call.args[1] as u32 != 0 {
        return Ok(());
    }
    // A length of neither width is the decoder's to refuse, and so is the
    // x64 one.
    let x86 = t.call.args[3] as u32 as usize == Info::X86_SIZE;
    t.call.args[3] = if x86 { Info::SIZE as u64 } else { 0 };
    if let Some(info) = t.read::<[u8; Info::X86_SIZE]>(t.call.args[2]).filter(|_| x86) {
        t.call.args[2] = widened::<Info>(t, &info)?;
    }
    Ok(())
}

/// `x86` as a `T`, in the thunk area.
fn widened<T: Wow64Struct + Plain>(t: &mut Thunk<'_>, x86: &[u8]) -> Result<u64, NtStatus> {
    let mut x64 = vec![0u8; T::SIZE];
    T::convert(true, x86, &mut x64, &mut |p| p);
    t.put(&x64)
}

/// `NtCreateUserProcess` (`ProcessHandle, ThreadHandle, ProcessAccess,
/// ThreadAccess, ProcessAttributes, ThreadAttributes, ProcessFlags,
/// ThreadFlags, ProcessParameters, CreateInfo, AttributeList`): the
/// parameters, the `PS_CREATE_INFO` and the attribute list widened. The
/// strings they name stay where they are.
pub(super) fn create_user_process(t: &mut Thunk<'_>) -> Result<(), NtStatus> {
    t.args(&[H, H, V, V, Oa, Oa, V, V, V, V, V])?;
    let a = t.call.args;
    if let Some(p) = t.read::<[u8; RtlUserProcessParameters::X86_SIZE]>(a[8]) {
        t.call.args[8] = widened::<RtlUserProcessParameters>(t, &p)?;
    }
    if let Some(size) = t.read::<u32>(a[9]) {
        // Another size passes as 0, which the decoder refuses.
        let known = u64::from(size) == user::CREATE_INFO_SIZE_X86;
        let mut x64 = [0u8; user::CREATE_INFO_SIZE as usize];
        if known { user::CREATE_INFO_SIZE } else { 0 }.write_to(&mut x64);
        let scratch = t.put(&x64)?;
        t.call.args[9] = scratch;
        t.fixups.push(Fixup::Native(Native::CreateInfo { scratch, guest: a[9] }));
    }
    process_attributes(t, 10)
}

/// The most attributes the decoder reads.
const MAX_ATTRIBUTES: usize = 64;

/// `NtCreateUserProcess`'s `PS_ATTRIBUTE_LIST` at argument `i`.
fn process_attributes(t: &mut Thunk<'_>, i: usize) -> Result<(), NtStatus> {
    use nt_types::abi::PsAttribute;
    let list = t.call.args[i];
    let Some(total) = t.read::<u32>(list) else { return Ok(()) };
    // `TotalLength`, then the attributes, 4 and 16 bytes each in x86.
    let count = (total as usize).saturating_sub(u32::SIZE) / PsAttribute::X86_SIZE;
    let mut x64 = (user::ATTRIBUTE_LIST_HEADER + count as u64 * user::ATTRIBUTE_SIZE).to_le_bytes().to_vec();
    // The decoder refuses a longer list by its length alone.
    if count <= MAX_ATTRIBUTES {
        let raw = t.mem.read_vec(list + u32::SIZE as u64, count * PsAttribute::X86_SIZE).map_err(av)?;
        for x86 in raw.as_chunks::<{ PsAttribute::X86_SIZE }>().0 {
            let mut one = [0u8; PsAttribute::SIZE];
            PsAttribute::convert(true, x86, &mut one, &mut |p| p);
            let mut attr = PsAttribute::read_from(&one).expect("the struct's size");
            let value = attr.value;
            match attr.attribute {
                user::ATTRIBUTE_CLIENT_ID if attr.size >= 8 => {
                    attr.size = 16;
                    if value != 0 {
                        attr.value = t.put(&[0u8; 16])?;
                        t.fixups.push(Fixup::ClientId { scratch: attr.value, guest: value });
                    }
                }
                // Handles, 4 bytes each; an array past the decoder's bound is
                // its to refuse.
                user::ATTRIBUTE_HANDLE_LIST => {
                    let n = attr.size / 4;
                    attr.size = 8 * n;
                    if n != 0 && n <= u64::from(cp::MAX_HANDLES) {
                        let handles = t.mem.read_vec(value, 4 * n as usize).map_err(av)?;
                        let wide = handles.as_chunks::<4>().0.iter().map(|h| handle64(u32::from_le_bytes(*h)));
                        attr.value = t.put(&wide.flat_map(u64::to_le_bytes).collect::<Vec<u8>>())?;
                    }
                }
                user::ATTRIBUTE_PARENT_PROCESS => attr.value = handle64(value as u32),
                _ => {}
            }
            x64.extend(guest_mem::to_bytes(&attr));
        }
    }
    t.call.args[i] = t.put(&x64)?;
    Ok(())
}
