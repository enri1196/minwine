//! Calls about the system and files that ntdll can make of others (D1301).

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{ClientId, IoStatusBlock, Teb};
use nt_types::file::{access, fs_class, info_class as ic, options as opt, share};
use nt_types::{Handle, NtStatus, Ptr, SPtr, Sysno, narrow, wide, wide_s};

use super::{code, put};
use crate::ptr::{addr_of, this_teb};
use crate::stubs::call;

/// `NtFlushBuffersFileEx`'s flags: file data only, no synchronisation, file
/// data synchronised only, and the flush of a volume without its metadata.
const FLUSH_FLAGS: u32 = 0xF;
/// The one locale (D107).
const EN_US: u32 = 0x0409;
/// 15 October 1582, where a version 1 UUID counts from, to 1601.
const UUID_EPOCH: u64 = 0x01B2_1DD2_1381_4000;
/// The most UUIDs one `NtAllocateUuids` hands out: a second's.
const UUID_RANGE: u64 = 10_000_000;

/// The end of the last range handed out.
static UUIDS: AtomicU64 = AtomicU64::new(0);

/// The information of `class` about the file `oa` names, itself and not what a
/// link leads to, as the bytes of `FILE_STAT_INFORMATION` and the like:
/// `FileId`, the creation, access, write and change times, `AllocationSize`,
/// `EndOfFile`, `FileAttributes`, `ReparseTag`, `NumberOfLinks`, then what each
/// class has of its own.
///
/// Seen through `GetFileInformationByName` (D1158): `EffectiveAccess` is every
/// right, and the case sensitivity of a directory and a file alike is
/// `STATUS_ACCESS_DENIED`. Inferred: the `Lx*` members are 0 (no WSL metadata),
/// and a missing file's error comes before that refusal.
fn stat(oa: u64, class: u32) -> Result<[u64; 13], NtStatus> {
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let options = opt::FILE_OPEN_REPARSE_POINT | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    let rights = access::FILE_READ_ATTRIBUTES;
    let args = [addr_of(&mut h), rights.into(), oa, addr_of(&mut iosb), share::VALID.into(), options.into()];
    match call(Sysno::NtOpenFile, &args) {
        0 => {}
        s => return Err(NtStatus(s)),
    }
    let r = described(h, class);
    call(Sysno::NtClose, &[h]);
    r
}

fn described(h: u64, class: u32) -> Result<[u64; 13], NtStatus> {
    let query = |nr: Sysno, class: u32, out: u64, len: u64| {
        let mut iosb = IoStatusBlock::default();
        match call(nr, &[h, addr_of(&mut iosb), out, len, class.into()]) {
            // FileAllInformation's name is cut.
            s if s == 0 || s == NtStatus::BUFFER_OVERFLOW.0 => Ok(()),
            s => Err(NtStatus(s)),
        }
    };
    if class == ic::FILE_CASE_SENSITIVE_INFORMATION {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let file = Sysno::NtQueryInformationFile;
    let pair = |low: u32, high: u32| u64::from(low) | u64::from(high) << 32;
    // FILE_ALL_INFORMATION: the four times, the attributes, the allocation,
    // the size, the links and the file id, 8 bytes apart.
    let mut all = [0u64; 16];
    query(file, ic::FILE_ALL_INFORMATION, addr_of(&mut all), 128)?;
    let mut tag = [0u32; 2];
    query(file, ic::FILE_ATTRIBUTE_TAG_INFORMATION, addr_of(&mut tag), 8)?;
    let mut out = [0u64; 13];
    out[0] = all[8];
    out[1..5].copy_from_slice(&all[..4]);
    out[5..7].copy_from_slice(&all[5..7]);
    out[7] = pair(tag[0], tag[1]);
    let links = all[7] as u32;
    if class != ic::FILE_STAT_BASIC_INFORMATION {
        out[8] = pair(links, access::FILE_ALL_ACCESS);
        return Ok(out);
    }
    let mut device = [0u32; 2];
    query(Sysno::NtQueryVolumeInformationFile, fs_class::DEVICE, addr_of(&mut device), 8)?;
    out[8] = pair(links, device[0]);
    out[9] = device[1].into();
    // FILE_ID_INFORMATION: the volume's serial number, the 128-bit id.
    let mut id = [0u64; 3];
    query(file, ic::FILE_ID_INFORMATION, addr_of(&mut id), 24)?;
    out[10..].copy_from_slice(&id);
    Ok(out)
}

/// The size of what `NtQueryInformationByName` writes for a class it has.
fn by_name_size(class: u32) -> Option<usize> {
    Some(match class {
        ic::FILE_STAT_INFORMATION => 72,
        ic::FILE_STAT_LX_INFORMATION => 96,
        ic::FILE_CASE_SENSITIVE_INFORMATION => 4,
        ic::FILE_STAT_BASIC_INFORMATION => 104,
        _ => return None,
    })
}

fn by_name(oa: u64, iosb: u64, info: u64, length: u32, class: u32) -> Result<(), NtStatus> {
    let need = by_name_size(class).ok_or(NtStatus::INVALID_PARAMETER)?;
    if (length as usize) < need {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let mut bytes = [0u8; 104];
    for (to, v) in bytes.as_chunks_mut().0.iter_mut().zip(stat(oa, class)?) {
        *to = v.to_le_bytes();
    }
    put(info, &bytes[..need])?;
    let mut done = [0u8; 2 * size_of::<Ptr>()];
    done[size_of::<Ptr>()] = need as u8;
    put(iosb, &done)
}

/// The next version 1 UUIDs of this process: their first time, their number.
/// It never hands out a time the clock has not reached: asked again within
/// the same 100 ns, it answers `STATUS_RETRY` (inferred).
fn uuids() -> Result<(u64, u32), NtStatus> {
    let mut now = 0u64;
    call(Sysno::NtQuerySystemTime, &[addr_of(&mut now)]);
    let now = now.wrapping_add(UUID_EPOCH);
    let last = UUIDS.fetch_max(now, Ordering::Relaxed);
    if last >= now {
        return Err(NtStatus::RETRY);
    }
    let from = last.max(now.saturating_sub(UUID_RANGE));
    Ok((from, (now - from) as u32))
}

fn allocate_uuids(time: u64, range: u64, sequence: u64, seed: u64) -> Result<(), NtStatus> {
    let (from, count) = uuids()?;
    // The clock sequence and the node keep one process's UUIDs apart from
    // another's. The node is random with its multicast bit set, which no
    // network card's address has (RFC 4122, 4.5).
    let [a, b, c, d] = crate::process::cookie().to_le_bytes();
    let pid = field!(field!(this_teb(), Teb.client_id), ClientId.unique_process).read() as u16;
    let [e, f] = pid.to_le_bytes();
    let node = [a | 1, b, c, d, e, f];
    put(time, &from.to_le_bytes())?;
    put(range, &count.to_le_bytes())?;
    put(sequence, &u32::from(u16::from_le_bytes([d, b]) & 0x3FFF).to_le_bytes())?;
    put(seed, &node)
}

/// `NtSetSystemInformation`'s answer for a class. The settable ones that ask
/// for a privilege, and those only the kernel may set, are refused; a user's
/// token has none of them enabled here. Which class asks for one is phnt's
/// list.
fn set_system(class: u32) -> NtStatus {
    match class {
        21
        | 24
        | 26..=28
        | 34
        | 37..=41
        | 46
        | 51
        | 71
        | 75
        | 80..=82
        | 89
        | 94
        | 95
        | 97
        | 104
        | 106
        | 111
        | 119
        | 120
        | 151
        | 155
        | 161
        | 191
        | 194
        | 206
        | 207
        | 217
        | 218
        | 226 => NtStatus::PRIVILEGE_NOT_HELD,
        110 | 130 | 152 | 168 | 177 | 186 | 187 | 210 | 212 => NtStatus::NOT_IMPLEMENTED,
        _ => NtStatus::INVALID_INFO_CLASS,
    }
}

super::calls! {
    /// `NTSTATUS NtFlushBuffersFileEx(HANDLE FileHandle, ULONG Flags, PVOID
    /// Parameters, ULONG ParametersSize, PIO_STATUS_BLOCK IoStatusBlock)`. The
    /// flags ask for less than a whole flush, which is what is done.
    fn NtFlushBuffersFileEx raw_NtFlushBuffersFileEx(file: SPtr, flags: u32, list: Ptr, size: u32, iosb: Ptr) {
        // An unknown flag: inferred.
        if list != 0 || size != 0 || flags & !FLUSH_FLAGS != 0 {
            return NtStatus::INVALID_PARAMETER.0;
        }
        call(Sysno::NtFlushBuffersFile, &[wide_s(file), wide(iosb)])
    }
    /// `NTSTATUS NtFlushWriteBuffer(VOID)`: Windows' own does nothing (phnt).
    fn NtFlushWriteBuffer raw_NtFlushWriteBuffer() {
        NtStatus::SUCCESS.0
    }
    /// `ULONG NtGetCurrentProcessorNumber(VOID)`
    fn NtGetCurrentProcessorNumber raw_NtGetCurrentProcessorNumber() {
        crate::process::RtlGetCurrentProcessorNumber()
    }
    /// `NTSTATUS NtGetCurrentProcessorNumberEx(PPROCESSOR_NUMBER
    /// ProcessorNumber)`
    fn NtGetCurrentProcessorNumberEx raw_NtGetCurrentProcessorNumberEx(number: Ptr) {
        let mut n = [0u8; 4];
        crate::process::RtlGetCurrentProcessorNumberEx(narrow(addr_of(&mut n)));
        code(put(wide(number), &n))
    }
    /// `NTSTATUS NtQueryInformationByName(POBJECT_ATTRIBUTES ObjectAttributes,
    /// PIO_STATUS_BLOCK IoStatusBlock, PVOID FileInformation, ULONG Length,
    /// FILE_INFORMATION_CLASS FileInformationClass)`
    fn NtQueryInformationByName raw_NtQueryInformationByName(oa: Ptr, iosb: Ptr, info: Ptr, length: u32, class: u32) {
        code(by_name(wide(oa), wide(iosb), wide(info), length, class))
    }
    /// `NTSTATUS NtQueryDefaultLocale(BOOLEAN UserProfile, PLCID
    /// DefaultLocaleId)`
    fn NtQueryDefaultLocale raw_NtQueryDefaultLocale(_user: u8, locale: Ptr) {
        code(put(wide(locale), &EN_US.to_le_bytes()))
    }
    /// `NTSTATUS NtSetDefaultLocale(BOOLEAN UserProfile, LCID
    /// DefaultLocaleId)`: the locale is the one there is (D107), so only that
    /// one can be set.
    fn NtSetDefaultLocale raw_NtSetDefaultLocale(_user: u8, locale: u32) {
        if locale == EN_US { NtStatus::SUCCESS.0 } else { NtStatus::NOT_SUPPORTED.0 }
    }
    /// `NTSTATUS NtAllocateUuids(PULARGE_INTEGER Time, PULONG Range, PULONG
    /// Sequence, PCHAR Seed)`: `Seed` is the 6 bytes of a UUID's node.
    fn NtAllocateUuids raw_NtAllocateUuids(time: Ptr, range: Ptr, sequence: Ptr, seed: Ptr) {
        code(allocate_uuids(wide(time), wide(range), wide(sequence), wide(seed)))
    }
    /// `NTSTATUS NtSetUuidSeed(PCHAR Seed)`: for the system's own account
    /// (inferred).
    fn NtSetUuidSeed raw_NtSetUuidSeed(_seed: Ptr) {
        NtStatus::ACCESS_DENIED.0
    }
    /// `NTSTATUS NtQueryAuxiliaryCounterFrequency(PULONG64
    /// AuxiliaryCounterFrequency)`: no auxiliary counter, as on most machines.
    fn NtQueryAuxiliaryCounterFrequency raw_NtQueryAuxiliaryCounterFrequency(_frequency: Ptr) {
        NtStatus::NOT_SUPPORTED.0
    }
    /// `NTSTATUS NtConvertBetweenAuxiliaryCounterAndPerformanceCounter(BOOLEAN
    /// ConvertAuxiliaryToPerformanceCounter, PULONG64
    /// PerformanceOrAuxiliaryCounterValue, PULONG64 ConvertedValue, PULONG64
    /// ConversionError)`
    fn NtConvertBetweenAuxiliaryCounterAndPerformanceCounter raw_NtConvertBetweenAuxiliaryCounterAndPerformanceCounter(
        _to_performance: u8, _value: Ptr, _converted: Ptr, _error: Ptr
    ) {
        NtStatus::NOT_SUPPORTED.0
    }
    /// `NTSTATUS NtSetSystemInformation(SYSTEM_INFORMATION_CLASS
    /// SystemInformationClass, PVOID SystemInformation, ULONG
    /// SystemInformationLength)`
    fn NtSetSystemInformation raw_NtSetSystemInformation(class: u32, _info: Ptr, _length: u32) {
        set_system(class).0
    }
    /// `NTSTATUS NtCreateJobSet(ULONG NumJob, PJOB_SET_ARRAY UserJobSet, ULONG
    /// Flags)`: Windows no longer has job sets (phnt).
    fn NtCreateJobSet raw_NtCreateJobSet(_count: u32, _set: Ptr, _flags: u32) {
        NtStatus::NOT_SUPPORTED.0
    }
    /// `NTSTATUS NtRegisterProtocolAddressInformation(HANDLE ResourceManager,
    /// PCRM_PROTOCOL_ID ProtocolId, ULONG ProtocolInformationSize, PVOID
    /// ProtocolInformation, ULONG CreateOptions)`: no resource manager can
    /// exist (D307), so any handle is another object's or none.
    fn NtRegisterProtocolAddressInformation raw_NtRegisterProtocolAddressInformation(
        manager: SPtr, _protocol: Ptr, _size: u32, _info: Ptr, _options: u32
    ) {
        let mut h = 0u64;
        let me = Handle::CURRENT_PROCESS.0;
        // DUPLICATE_SAME_ACCESS: is it a handle at all?
        match call(Sysno::NtDuplicateObject, &[me, wide_s(manager), me, addr_of(&mut h), 0, 0, 2]) {
            0 => {
                call(Sysno::NtClose, &[h]);
                NtStatus::OBJECT_TYPE_MISMATCH.0
            }
            s => s,
        }
    }
}
