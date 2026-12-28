//! Environment blocks (M4) over `rtl::env`: query, set, expand, create.
//! `Environment == NULL` means the process's block
//! (`RTL_USER_PROCESS_PARAMETERS.Environment`), used under the PEB lock. A
//! changed process block is a new allocation; the old one is freed.
//!
//! What the program gives is read before the lock is taken and what it gets is
//! written after, and memory is taken and given back without it
//! ([`hold_peb`], D1426).

use guest_common::field;
use nt_types::NtStatus;
use nt_types::Ptr;
use nt_types::abi::{RtlUserProcessParameters, UnicodeString};
use rtl::env;

use crate::convert::{RtlMultiByteToUnicodeN, RtlOemToUnicodeN};
use crate::heap::VirtualRegion;
use crate::process::hold_peb;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};
use crate::text::{self, Text, copied, copied_all, counted, gathered};

/// Longest block followed, in units (bounds a corrupt block).
const MAX_BLOCK_UNITS: usize = 1 << 20;

/// The block at `at`, up to and with the two NULs that end it. An empty one is
/// these alone.
fn ended<T: Pod + Default + PartialEq>(at: GuestPtr<T>) -> Option<GuestSlice<T>> {
    let mut before_is_nul = false;
    for i in 0..MAX_BLOCK_UNITS {
        let is_nul = at.add(i).read() == T::default();
        if is_nul && before_is_nul {
            return Some(GuestSlice::new(at, i + 1));
        }
        before_is_nul = is_nul;
    }
    None
}

/// The block at `at`, or its first [`MAX_BLOCK_UNITS`].
pub(crate) fn whole(at: GuestPtr<u16>) -> GuestSlice<u16> {
    ended(at).unwrap_or(GuestSlice::new(at, MAX_BLOCK_UNITS))
}

/// `block` as `rtl::env` reads it.
fn view<'a>(block: GuestSlice<u16>) -> &'a [u8] {
    ptr::bytes(block.ptr().addr(), block.byte_len()) // raw-address: `ptr::bytes` has numbers
}

/// `RTL_USER_PROCESS_PARAMETERS.Environment`: where the process's block is, for
/// the holder of the PEB lock.
fn process_environment() -> GuestPtr<GuestPtr<u16>> {
    field!(ptr::process_parameters(), RtlUserProcessParameters.environment).cast()
}

/// The process's block, for the holder of the PEB lock; an empty one if there is
/// none.
fn process_block() -> GuestSlice<u16> {
    static EMPTY: [u16; 2] = [0; 2];
    let at = process_environment().read();
    whole(if at.is_null() { ptr::start_of(&EMPTY) } else { at })
}

/// `RTL_USER_PROCESS_PARAMETERS.EnvironmentSize`, in bytes.
fn environment_size() -> GuestPtr<Ptr> {
    field!(ptr::process_parameters(), RtlUserProcessParameters.environment_size)
}

/// How many units the process's block has, as far as it can be said without the
/// PEB lock.
fn likely_units() -> usize {
    (environment_size().read() as usize / 2).clamp(2, MAX_BLOCK_UNITS)
}

/// The process's block, copied.
pub(crate) fn of_process() -> Result<Text, NtStatus> {
    gathered(|room| {
        let _peb = hold_peb();
        text::fit(process_block(), room)
    })
}

/// The value of the variable `name` in the process's block; `None` without one.
pub(crate) fn query(name: &[u16]) -> Result<Option<Text>, NtStatus> {
    let mut found = None;
    let value = gathered(|room| {
        let _peb = hold_peb();
        let block = process_block();
        found = env::find(view(block), name);
        let (start, len) = found.unwrap_or_default();
        text::fit(GuestSlice::new(block.ptr().add(start), len), room)
    })?;
    Ok(found.map(|_| value))
}

/// The value of the variable `name` in the block `environment`, or in the
/// process's for NULL.
fn value_in(environment: GuestPtr<u16>, name: Text) -> Result<Text, NtStatus> {
    let value = if environment.is_null() {
        query(&name)?
    } else {
        let find = |name: &mut Text| {
            env::find(view(whole(environment)), name)
                .map(|(start, len)| copied(GuestSlice::new(environment.add(start), len)))
        };
        ptr::keeping(name, find).1.transpose()?
    };
    value.ok_or(NtStatus::VARIABLE_NOT_FOUND)
}

/// `NTSTATUS RtlQueryEnvironmentVariable_U(PVOID Environment, PCUNICODE_STRING Name,
/// PUNICODE_STRING Value)`: `Value->Length` is the value's, 0 without one. A
/// buffer without room for the value and a NUL is `STATUS_BUFFER_TOO_SMALL`, and
/// has an empty text then (native run 52290304004).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryEnvironmentVariable_U(
    environment: GuestPtr<u16>,
    name: GuestPtr<UnicodeString>,
    value: GuestPtr<UnicodeString>,
) -> NtStatus {
    let found = copied(counted(name.read())).and_then(|name| value_in(environment, name));
    if found.is_err() {
        field!(value, UnicodeString.length).write(0);
    }
    let give = |text: &mut Text| {
        let to = value.read();
        let length = u16::try_from(2 * text.len()).map_err(|_| NtStatus::BUFFER_TOO_SMALL)?;
        field!(value, UnicodeString.length).write(length);
        give_text(to.buffer.into(), usize::from(to.maximum_length) / 2, text)
    };
    status(found.and_then(|text| ptr::keeping(text, give).1))
}

/// `NTSTATUS RtlQueryEnvironmentVariable(PVOID Environment, PCWSTR Name, SIZE_T NameLength,
/// PWSTR Value, SIZE_T ValueLength, PSIZE_T ReturnLength)`: lengths in
/// units; `ReturnLength` is the value's length without the NUL, or for a buffer
/// that is too small what it needs with it, or 0 without a value. A buffer that
/// is too small has an empty text then (native run 52278967522).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryEnvironmentVariable(
    environment: GuestPtr<u16>,
    name: GuestPtr<u16>,
    name_len: usize,
    value: GuestPtr<u16>,
    value_len: usize,
    ret: GuestPtr<usize>,
) -> NtStatus {
    let found = copied(GuestSlice::new(name, name_len)).and_then(|name| value_in(environment, name));
    if found.is_err() && !ret.is_null() {
        ret.write(0);
    }
    let give = |text: &mut Text| {
        let fits = text.len() < value_len;
        if !ret.is_null() {
            ret.write(text.len() + usize::from(!fits));
        }
        give_text(value, value_len, text)
    };
    status(found.and_then(|text| ptr::keeping(text, give).1))
}

/// Write `text` and a NUL to the `room` units at `to`; an empty text if they are
/// too few.
fn give_text(to: GuestPtr<u16>, room: usize, text: &[u16]) -> Result<(), NtStatus> {
    if text.len() < room {
        write_text(to, text);
        return Ok(());
    }
    if room != 0 {
        to.write(0);
    }
    Err(NtStatus::BUFFER_TOO_SMALL)
}

fn status(r: Result<(), NtStatus>) -> NtStatus {
    r.err().unwrap_or(NtStatus::SUCCESS)
}

/// A block of `units` units, all 0, in fresh pages, as Windows allocates
/// environments.
fn allocate(units: usize) -> Result<VirtualRegion, NtStatus> {
    VirtualRegion::commit(2 * units as u64).map_err(|_| NtStatus::NO_MEMORY)
}

/// The units of a block that [`allocate`] made.
fn start(block: &VirtualRegion) -> GuestPtr<u16> {
    GuestPtr::new(block.addr()) // raw-address: `VirtualRegion` has numbers
}

/// Release an environment block the caller or the PEB handed back.
fn release(block: GuestPtr<u16>) {
    drop(VirtualRegion::from_raw(block.addr())); // raw-address: as above
}

/// Give the program `block` at `out`, for `RtlDestroyEnvironment`.
fn give(out: GuestPtr<GuestPtr<u16>>, block: VirtualRegion) {
    let (block, ()) = ptr::keeping(block, |block| out.write(start(block)));
    let _ = block.into_raw();
}

/// `NTSTATUS RtlSetEnvironmentVariable(PVOID *Environment, PCUNICODE_STRING Name,
/// PCUNICODE_STRING Value)`: a NULL `Value` removes the variable.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetEnvironmentVariable(
    environment: GuestPtr<GuestPtr<u16>>,
    name: GuestPtr<UnicodeString>,
    value: GuestPtr<UnicodeString>,
) -> NtStatus {
    let text = (!value.is_null()).then(|| counted(value.read()));
    status(set_variable(environment, counted(name.read()), text))
}

/// `NTSTATUS RtlSetEnvironmentVar(PVOID *Environment, PCWSTR Name, SIZE_T
/// NameLength, PCWSTR Value, SIZE_T ValueLength)`: lengths in characters; a
/// NULL `Value` removes the variable.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetEnvironmentVar(
    environment: GuestPtr<GuestPtr<u16>>,
    name: GuestPtr<u16>,
    name_len: usize,
    value: GuestPtr<u16>,
    value_len: usize,
) -> NtStatus {
    if name_len > MAX_BLOCK_UNITS || (!value.is_null() && value_len > MAX_BLOCK_UNITS) {
        return NtStatus::INVALID_PARAMETER;
    }
    let value = (!value.is_null()).then_some(GuestSlice::new(value, value_len));
    status(set_variable(environment, GuestSlice::new(name, name_len), value))
}

/// Set the variable `name` to `value`, or remove it for `None`, in the block
/// `*environment`, or in the process's for NULL. A NUL in either is refused
/// (native run 52290304004, for a value).
fn set_variable(
    environment: GuestPtr<GuestPtr<u16>>,
    name: GuestSlice<u16>,
    value: Option<GuestSlice<u16>>,
) -> Result<(), NtStatus> {
    let is_set = value.is_some();
    let texts = copied_all([value.unwrap_or(GuestSlice::new(GuestPtr::null(), 0)), name])?;
    if !env::valid_name(&texts[1]) || texts[0].contains(&0) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if environment.is_null() {
        let [value, name] = &texts;
        return set_in_process(name, is_set.then_some(value));
    }
    let change = |[value, name]: &mut [Text; 2]| {
        let old = environment.read();
        let block = copy_of(old)?;
        let value = is_set.then_some(&**value);
        let mut new = allocate(env::set_len(text::bytes(&block), name, value))?;
        env::set(text::bytes(&block), name, value, new.as_mut_bytes());
        drop(block);
        give(environment, new);
        release(old);
        Ok(())
    };
    ptr::keeping(texts, change).1
}

/// The program's block at `at`, copied.
fn copy_of(at: GuestPtr<u16>) -> Result<Text, NtStatus> {
    let mut block = copied(whole(at))?;
    // It may have changed since its end was looked for.
    let end = block.len() - 2;
    block[end..].fill(0);
    Ok(block)
}

/// [`set_variable`] for the process's block.
fn set_in_process(name: &[u16], value: Option<&[u16]>) -> Result<(), NtStatus> {
    let mut units = env::set_len(&[], name, value) + likely_units();
    loop {
        let mut new = allocate(units)?;
        let mut swap = || {
            let _peb = hold_peb();
            let old = process_environment().read();
            let block = view(process_block());
            let needed = env::set_len(block, name, value);
            if needed > units {
                return Err(needed);
            }
            let used = env::set(block, name, value, new.as_mut_bytes());
            process_environment().write(start(&new));
            environment_size().write(2 * used as Ptr);
            Ok(old)
        };
        match swap() {
            Ok(old) => {
                // The process's now.
                let _ = new.into_raw();
                release(old);
                return Ok(());
            }
            Err(needed) => units = needed,
        }
    }
}

/// `source` with its `%NAME%` references replaced from the block `environment`,
/// or from the process's for NULL, as far as it goes in `room` units with a NUL
/// after it; and how many units all of it has.
fn expanded(environment: GuestPtr<u16>, source: GuestSlice<u16>, room: usize) -> Result<(Text, usize), NtStatus> {
    let source = copied(source)?;
    let expand = |source: &[u16], block: GuestSlice<u16>, out: &mut [u16]| {
        let block = view(block);
        env::expand(source, |name| env::find(block, name), block, out)
    };
    let out = text::zeroed(room.saturating_sub(1))?;
    let (mut out, (n, written)) = if environment.is_null() {
        let mut out = out;
        let _peb = hold_peb();
        let ends = expand(&source, process_block(), &mut out);
        (out, ends)
    } else {
        let expand = |(source, out): &mut (Text, Text)| expand(source, whole(environment), out);
        let ((_, out), ends) = ptr::keeping((source, out), expand);
        (out, ends)
    };
    out.truncate(written);
    Ok((out, n))
}

/// Give the program what [`expanded`] made, `room` units with the NUL at `to`: is
/// it all? A part of it stays there if not (native run 52290304004).
fn give_expanded(to: GuestPtr<u16>, room: usize, (out, n): (&[u16], usize)) -> Result<(), NtStatus> {
    if room != 0 && !to.is_null() {
        write_text(to, out);
    }
    if n < room && !to.is_null() { Ok(()) } else { Err(NtStatus::BUFFER_TOO_SMALL) }
}

/// `NTSTATUS RtlExpandEnvironmentStrings_U(PVOID Environment, PCUNICODE_STRING Source,
/// PUNICODE_STRING Destination, PULONG ReturnedLength)`: `ReturnedLength`
/// in bytes with the NUL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExpandEnvironmentStrings_U(
    environment: GuestPtr<u16>,
    source: GuestPtr<UnicodeString>,
    dest: GuestPtr<UnicodeString>,
    ret: GuestPtr<u32>,
) -> NtStatus {
    let (source, to) = (counted(source.read()), dest.read());
    let room = usize::from(to.maximum_length) / 2;
    let give = |(out, n): (Text, usize)| {
        let write = |out: &mut Text| {
            if !ret.is_null() {
                ret.write(2 * (n as u32 + 1));
            }
            give_expanded(to.buffer.into(), room, (out, n))?;
            field!(dest, UnicodeString.length).write(2 * n as u16);
            Ok(())
        };
        ptr::keeping(out, write).1
    };
    status(expanded(environment, source, room).and_then(give))
}

/// `NTSTATUS RtlExpandEnvironmentStrings(PVOID Environment, PCWSTR Source,
/// SIZE_T SourceLength, PWSTR Destination, SIZE_T DestinationLength,
/// PSIZE_T ReturnLength)`: `_U` with counted strings, lengths in units;
/// `ReturnLength` the units needed with the NUL (inferred from `_U`'s
/// bytes; phnt's prototype, not observed). A packed runtime (the PS PC SDK's
/// `runtime.dll`) finds it by walking ntdll's exports.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExpandEnvironmentStrings(
    environment: GuestPtr<u16>,
    source: GuestPtr<u16>,
    source_len: usize,
    dest: GuestPtr<u16>,
    dest_len: usize,
    ret: GuestPtr<usize>,
) -> NtStatus {
    if source_len > MAX_BLOCK_UNITS || (source.is_null() && source_len != 0) {
        return NtStatus::INVALID_PARAMETER;
    }
    let room = dest_len.min(MAX_BLOCK_UNITS);
    let give = |(out, n): (Text, usize)| {
        let write = |out: &mut Text| {
            if !ret.is_null() {
                ret.write(n + 1);
            }
            give_expanded(dest, room, (out, n))
        };
        ptr::keeping(out, write).1
    };
    status(expanded(environment, GuestSlice::new(source, source_len), room).and_then(give))
}

/// Write `text` and a NUL at `to`.
fn write_text(to: GuestPtr<u16>, text: &[u16]) {
    GuestSlice::new(to, text.len()).copy_from(text);
    to.add(text.len()).write(0);
}

/// `NTSTATUS RtlCreateEnvironment(BOOLEAN CloneCurrentEnvironment, PVOID *Environment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateEnvironment(clone: u8, environment: GuestPtr<GuestPtr<u16>>) -> NtStatus {
    RtlCreateEnvironmentEx(GuestPtr::null(), environment, if clone != 0 { 0 } else { CREATE_EMPTY })
}

/// `RTL_CREATE_ENVIRONMENT_TRANSLATE`: the source has ANSI characters.
const CREATE_TRANSLATE: u32 = 1;
/// `RTL_CREATE_ENVIRONMENT_TRANSLATE_FROM_OEM`: with it, OEM ones.
const CREATE_FROM_OEM: u32 = 2;
const CREATE_TRANSLATED_OEM: u32 = CREATE_TRANSLATE | CREATE_FROM_OEM;
/// `RTL_CREATE_ENVIRONMENT_EMPTY`.
const CREATE_EMPTY: u32 = 4;

/// `NTSTATUS RtlCreateEnvironmentEx(PVOID SourceEnvironment, PVOID
/// *Environment, ULONG Flags)`: a copy of the source, or of the process's
/// block for NULL. phnt has the flags. With a source, an unknown one,
/// `TRANSLATE_FROM_OEM` without `TRANSLATE` and `TRANSLATE` with `EMPTY` are
/// `STATUS_INVALID_PARAMETER_3`, `EMPTY` alone `STATUS_INVALID_PARAMETER_MIX`
/// (native run 52290304004). Without one they are taken (run 52106714478, D1416),
/// and change nothing (inferred): the process's own block is never translated.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateEnvironmentEx(
    source: GuestPtr<u16>,
    environment: GuestPtr<GuestPtr<u16>>,
    flags: u32,
) -> NtStatus {
    if !source.is_null() {
        match flags {
            0 | CREATE_TRANSLATE | CREATE_TRANSLATED_OEM => {}
            CREATE_EMPTY => return NtStatus::INVALID_PARAMETER_MIX,
            _ => return NtStatus::INVALID_PARAMETER_3,
        }
    }
    let made = if flags & CREATE_EMPTY != 0 {
        allocate(2)
    } else if source.is_null() {
        block_of_process()
    } else if flags & CREATE_TRANSLATE != 0 {
        translated(source.cast(), flags & CREATE_FROM_OEM != 0)
    } else {
        // Without its two NULs: the new pages have them, whatever becomes of
        // the source meanwhile.
        let units = whole(source).len() - 2;
        block_from(GuestSlice::new(source, units))
    };
    status(made.map(|block| give(environment, block)))
}

/// A block with the program's `units`, and the two NULs that end it.
fn block_from(units: GuestSlice<u16>) -> Result<VirtualRegion, NtStatus> {
    let block = allocate(units.len() + 2)?;
    // In place: the pages are not the program's yet.
    let copy = |block: &mut VirtualRegion| ptr::copy(block.addr(), units.ptr().addr(), units.byte_len() as u64); // raw-address: `ptr::copy` has numbers
    Ok(ptr::keeping(block, copy).0)
}

/// A new block like the process's.
fn block_of_process() -> Result<VirtualRegion, NtStatus> {
    let mut units = likely_units();
    loop {
        let new = allocate(units)?;
        let needed = {
            let _peb = hold_peb();
            let block = process_block();
            if block.len() <= units {
                ptr::copy(new.addr(), block.ptr().addr(), block.byte_len() as u64); // raw-address: as above
            }
            block.len()
        };
        if needed <= units {
            return Ok(new);
        }
        units = needed;
    }
}

/// The UTF-16 block of the ANSI, or OEM, block at `source`.
fn translated(source: GuestPtr<u8>, oem: bool) -> Result<VirtualRegion, NtStatus> {
    let bytes = ended(source).ok_or(NtStatus::NO_MEMORY)?;
    let n = bytes.len();
    let convert = if oem { RtlOemToUnicodeN } else { RtlMultiByteToUnicodeN };
    // A character of either code page is at most a unit a byte. Two units more
    // end the block, whatever becomes of the source meanwhile.
    let write = |block: &mut VirtualRegion| convert(start(block).arg(), 2 * n as u32, 0, source.arg(), n as u32);
    Ok(ptr::keeping(allocate(n + 2)?, write).0)
}

/// `NTSTATUS RtlSetEnvironmentStrings(PCWSTR NewEnvironment, SIZE_T
/// NewEnvironmentSize)`: a copy of the block becomes the process's. The size
/// is in bytes; Windows takes a block without its last NUL (run 52106714478,
/// D1416), which the copy then has.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetEnvironmentStrings(new: GuestPtr<u16>, size: usize) -> NtStatus {
    if new.is_null() || !size.is_multiple_of(2) || !(2..=2 * MAX_BLOCK_UNITS).contains(&size) {
        return NtStatus::INVALID_PARAMETER;
    }
    match block_from(GuestSlice::new(new, size / 2)) {
        Ok(copy) => RtlSetCurrentEnvironment(GuestPtr::new(copy.into_raw()), GuestPtr::null()), // raw-address: `VirtualRegion` has numbers
        Err(s) => s,
    }
}

/// `NTSTATUS RtlDestroyEnvironment(PVOID Environment)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyEnvironment(environment: GuestPtr<u16>) -> NtStatus {
    release(environment);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlSetCurrentEnvironment(PVOID Environment, PVOID *PreviousEnvironment)`:
/// the block becomes the process's; the one before is the program's then, or is
/// freed for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCurrentEnvironment(
    environment: GuestPtr<u16>,
    previous: GuestPtr<GuestPtr<u16>>,
) -> NtStatus {
    // Both pointers of the program's fault here or not at all.
    let size = whole(environment).byte_len();
    if !previous.is_null() {
        previous.probe_write();
    }
    let old = {
        let _peb = hold_peb();
        let old = process_environment().read();
        process_environment().write(environment);
        environment_size().write(size as Ptr);
        old
    };
    if previous.is_null() {
        release(old);
    } else {
        previous.write(old);
    }
    NtStatus::SUCCESS
}
