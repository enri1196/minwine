//! The multimedia structures of `mmsystem.h` (D688 rules 5 and 6; the step
//! 7 audit's part 2 §J unit 9): `WAVEHDR` and `MIDIHDR` and
//! `WAVEOUTCAPSW`/`WAVEOUTCAPSA` (`mmeapi.h`), `MMTIME` (`mmsyscom.h`) and
//! `TIMECAPS` (`timeapi.h`), on x64, which winmm's answers build
//! (`crates/winmm`) and our winmm.dll reads and writes in the program's
//! memory. `mmsystem.h` includes them under `#pragma pack(1)`, so they are
//! packed (`msacm.h` packs `ACMSTREAMHEADER` the same way, D1189): a plain `#[repr(C)]` would put `MIDIHDR` at 120 bytes, its
//! `lpNext` at 32 instead of 28. The others have no hole either way.
//! Fields are copied out by value, never borrowed.
//!
//! Each size and offset is a literal from the SDK header (checked with
//! `offsetof` against mingw-w64's), cross-checked against the constants and
//! offsets `crates/winmm` used before (named at each struct). None has a
//! hole.

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x20, no_padding, plain)]
    /// `WAVEHDR` (`mmeapi.h`, packed 1). Before: `crates/winmm` `wave.rs`'s
    /// `HDR_DATA` 0, `HDR_LENGTH` 8, `HDR_FLAGS` 24, `HDR_LOOPS` 28 and
    /// `HDR_RESERVED` 40, `mme.rs`'s `HDR_FLAGS_OFFSET` 24 and
    /// `WAVEHDR_SIZE` 48.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WaveHdr {
        /// `lpData`.
        pub data: crate::Ptr = 0 | 0x0,
        /// `dwBufferLength`.
        pub buffer_length: u32 = 8 | 0x4,
        /// `dwBytesRecorded`.
        pub bytes_recorded: u32 = 12 | 0x8,
        /// `dwUser`, the program's.
        pub user: crate::Ptr = 16 | 0xC,
        /// `dwFlags` (`WHDR_*`).
        pub flags: u32 = 24 | 0x10,
        /// `dwLoops`.
        pub loops: u32 = 28 | 0x14,
        /// `lpNext`, reserved: winmm leaves it as the program wrote it.
        pub next: crate::Ptr = 32 | 0x18,
        /// `reserved`: winmm's queue link while the header is queued (D514
        /// item 1).
        pub reserved: crate::Ptr = 40 | 0x1C,
    }
}

crate::abi_struct! {
    #[layout(size = 112, x86 = 0x40, no_padding, plain)]
    /// `MIDIHDR` (`mmeapi.h`, packed 1: `lpNext` at 28, not 32). Before:
    /// `crates/winmm` `mme.rs`'s `MIDIHDR_SIZE` 112 (Windows accepted 112,
    /// r1 `midi-handle-*-long 64`) and `HDR_FLAGS_OFFSET` 24.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MidiHdr {
        /// `lpData`.
        pub data: crate::Ptr = 0 | 0x0,
        /// `dwBufferLength`.
        pub buffer_length: u32 = 8 | 0x4,
        /// `dwBytesRecorded`.
        pub bytes_recorded: u32 = 12 | 0x8,
        /// `dwUser`.
        pub user: crate::Ptr = 16 | 0xC,
        /// `dwFlags` (`MHDR_*`), at 24 as `WAVEHDR`'s.
        pub flags: u32 = 24 | 0x10,
        /// `lpNext`.
        pub next: crate::Ptr = 28 | 0x14,
        /// `reserved`.
        pub reserved: crate::Ptr = 36 | 0x18,
        /// `dwOffset`.
        pub offset: u32 = 44 | 0x1C,
        /// `dwReserved[8]`.
        pub reserved_tail: [crate::Ptr; 8] = 48 | 0x20,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `MMTIME` (`mmsyscom.h`, packed 1): `wType`, then the 8-byte union.
    /// Before: `crates/winmm` `time.rs`'s and `wave.rs`'s `MMTIME_SIZE` 12,
    /// and our winmm.dll's writes at `mmt` and `mmt + 4`
    /// (`timeGetSystemTime`, `waveOutGetPosition`).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MmTime {
        /// `wType` (`TIME_*`).
        pub kind: u32 = 0,
        /// The union's first `DWORD`: `u.ms`, `u.sample`, `u.cb`,
        /// `u.ticks` and `u.midi.songptrpos`.
        pub value: u32 = 4,
        /// The union's last 4 bytes, which only `u.smpte` reaches (`fps`,
        /// `dummy`, `pad`); winmm never writes them.
        pub smpte_tail: [u8; 4] = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `TIMECAPS` (`timeapi.h`, packed 1 within `mmsystem.h`). Before:
    /// `crates/winmm` `time.rs`'s `TIMECAPS_SIZE` 8, and our winmm.dll's
    /// writes at `caps` and `caps + 4` (`timeGetDevCaps`).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TimeCaps {
        /// `wPeriodMin`.
        pub period_min: u32 = 0,
        /// `wPeriodMax`.
        pub period_max: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 84, no_padding, plain)]
    /// `WAVEOUTCAPSW` (`mmeapi.h`, packed 1). Before: `crates/winmm`
    /// `wave.rs`'s `WAVEOUTCAPSW_SIZE` 84 and `caps`' puts (`wPid` 2,
    /// `vDriverVersion` 4, the name at 8, then 72, 76 and 80).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WaveOutCapsW {
        /// `wMid`.
        pub mid: u16 = 0,
        /// `wPid`.
        pub pid: u16 = 2,
        /// `vDriverVersion`.
        pub driver_version: u32 = 4,
        /// `szPname`: 31 characters and the NUL.
        pub name: [u16; 32] = 8,
        /// `dwFormats` (`WAVE_FORMAT_*` bits).
        pub formats: u32 = 72,
        /// `wChannels`.
        pub channels: u16 = 76,
        /// `wReserved1`.
        pub reserved1: u16 = 78,
        /// `dwSupport` (`WAVECAPS_*`).
        pub support: u32 = 80,
    }
}

crate::abi_struct! {
    #[layout(size = 52, no_padding, plain)]
    /// `WAVEOUTCAPSA` (`mmeapi.h`, packed 1): [`WaveOutCapsW`] with a
    /// 32-byte name. Before: `crates/winmm` `wave.rs`'s
    /// `WAVEOUTCAPSA_SIZE` 52 and `caps`' puts (the name at 8, then 40, 44
    /// and 48).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WaveOutCapsA {
        /// `wMid`.
        pub mid: u16 = 0,
        /// `wPid`.
        pub pid: u16 = 2,
        /// `vDriverVersion`.
        pub driver_version: u32 = 4,
        /// `szPname`: 31 characters and the NUL.
        pub name: [u8; 32] = 8,
        /// `dwFormats`.
        pub formats: u32 = 40,
        /// `wChannels`.
        pub channels: u16 = 44,
        /// `wReserved1`.
        pub reserved1: u16 = 46,
        /// `dwSupport`.
        pub support: u32 = 48,
    }
}

// The multimedia file, chunk, ACM and MCI blocks (D1189). Offsets checked
// with `offsetof` against mingw-w64's headers for both architectures.
crate::abi_struct! {
    #[layout(size = 100, x86 = 0x48, no_padding, plain)]
    /// `MMIOINFO` (`mmiscapi.h`, packed 1): an open multimedia file as its
    /// I/O procedure and a program that works on the buffer itself see it.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MmioInfo {
        /// `dwFlags` (`MMIO_*`).
        pub flags: u32 = 0 | 0x0,
        /// `fccIOProc`.
        pub proc_code: u32 = 4 | 0x4,
        /// `pIOProc`.
        pub proc: crate::Ptr = 8 | 0x8,
        /// `wErrorRet`.
        pub error: u32 = 16 | 0xC,
        /// `htask`.
        pub task: crate::Ptr = 20 | 0x10,
        /// `cchBuffer`.
        pub buffer_len: i32 = 28 | 0x14,
        /// `pchBuffer`.
        pub buffer: crate::Ptr = 32 | 0x18,
        /// `pchNext`.
        pub next: crate::Ptr = 40 | 0x1C,
        /// `pchEndRead`.
        pub end_read: crate::Ptr = 48 | 0x20,
        /// `pchEndWrite`.
        pub end_write: crate::Ptr = 56 | 0x24,
        /// `lBufOffset`: the file position of the buffer's first byte.
        pub buffer_offset: i32 = 64 | 0x28,
        /// `lDiskOffset`: the I/O procedure's position.
        pub disk_offset: i32 = 68 | 0x2C,
        /// `adwInfo`: the I/O procedure's own words.
        pub info: [u32; 3] = 72 | 0x30,
        /// `dwReserved1`.
        pub reserved1: u32 = 84 | 0x3C,
        /// `dwReserved2`.
        pub reserved2: u32 = 88 | 0x40,
        /// `hmmio`.
        pub handle: crate::Ptr = 92 | 0x44,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `MMCKINFO` (`mmiscapi.h`, packed 1): a RIFF chunk.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MmCkInfo {
        /// `ckid`.
        pub id: u32 = 0,
        /// `cksize`.
        pub size: u32 = 4,
        /// `fccType`.
        pub kind: u32 = 8,
        /// `dwDataOffset`: the file position of the chunk's data.
        pub data_offset: u32 = 12,
        /// `dwFlags`: 0 or `MMIO_DIRTY`.
        pub flags: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 36, x86 = 0x14, no_padding, plain)]
    /// `MCI_OPEN_PARMSA`/`W` (`mciapi.h`, packed 1).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MciOpenParms {
        /// `dwCallback`.
        pub callback: crate::Ptr = 0 | 0x0,
        /// `wDeviceID`, returned.
        pub device_id: u32 = 8 | 0x4,
        /// `lpstrDeviceType`: a name, or with `MCI_OPEN_TYPE_ID` a number.
        pub device_type: crate::Ptr = 12 | 0x8,
        /// `lpstrElementName`.
        pub element: crate::Ptr = 20 | 0xC,
        /// `lpstrAlias`.
        pub alias: crate::Ptr = 28 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 28, x86 = 0x14, no_padding, plain)]
    /// `MCI_SYSINFO_PARMSA`/`W` (`mciapi.h`, packed 1).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MciSysinfoParms {
        /// `dwCallback`.
        pub callback: crate::Ptr = 0 | 0x0,
        /// `lpstrReturn`.
        pub ret: crate::Ptr = 8 | 0x4,
        /// `dwRetSize`.
        pub ret_size: u32 = 16 | 0x8,
        /// `dwNumber`.
        pub number: u32 = 20 | 0xC,
        /// `wDeviceType`.
        pub device_type: u32 = 24 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 124, x86 = 0x54, no_padding, plain)]
    /// `ACMSTREAMHEADER` (`msacm.h`, packed 1): one conversion's buffers.
    /// Its driver's part is 15 `DWORD`s on x64 and 10 on x86; the first
    /// ten are enough for msacm32.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AcmStreamHeader {
        /// `cbStruct`.
        pub size: u32 = 0 | 0x0,
        /// `fdwStatus` (`ACMSTREAMHEADER_STATUSF_*`).
        pub status: u32 = 4 | 0x4,
        /// `dwUser`.
        pub user: crate::Ptr = 8 | 0x8,
        /// `pbSrc`.
        pub src: crate::Ptr = 16 | 0xC,
        /// `cbSrcLength`.
        pub src_len: u32 = 24 | 0x10,
        /// `cbSrcLengthUsed`.
        pub src_used: u32 = 28 | 0x14,
        /// `dwSrcUser`.
        pub src_user: crate::Ptr = 32 | 0x18,
        /// `pbDst`.
        pub dst: crate::Ptr = 40 | 0x1C,
        /// `cbDstLength`.
        pub dst_len: u32 = 48 | 0x20,
        /// `cbDstLengthUsed`.
        pub dst_used: u32 = 52 | 0x24,
        /// `dwDstUser`.
        pub dst_user: crate::Ptr = 56 | 0x28,
        /// `dwReservedDriver`.
        pub driver: AcmDriverWords = 64 | 0x2C,
    }
}

/// `ACMSTREAMHEADER::dwReservedDriver`: 15 words on x64, 10 on x86.
#[cfg(target_pointer_width = "64")]
pub type AcmDriverWords = [u32; 15];
#[cfg(target_pointer_width = "32")]
pub type AcmDriverWords = [u32; 10];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn a_wave_header_has_mmeapis_bytes() {
        let h = WaveHdr {
            data: 0x1122_3344_5566_7788,
            buffer_length: 0x100,
            bytes_recorded: 0x200,
            user: 0x99AA,
            flags: 0x13,
            loops: 7,
            next: 0xBBCC,
            reserved: 0xDDEE,
        };
        let mut b = [0u8; 48];
        h.write_to(&mut b);
        assert_eq!(&b[0..8], &0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(&b[8..12], &[0, 1, 0, 0]);
        assert_eq!(&b[24..28], &[0x13, 0, 0, 0]);
        assert_eq!(&b[28..32], &[7, 0, 0, 0]);
        assert_eq!(&b[32..34], &[0xCC, 0xBB]);
        assert_eq!(&b[40..42], &[0xEE, 0xDD]);
        assert_eq!(WaveHdr::read_from(&b), Some(h));
    }

    #[test]
    fn a_midi_header_is_packed() {
        let h = MidiHdr { flags: 2, next: 0x55, reserved: 0x66, offset: 9, ..Default::default() };
        let mut b = [0u8; 112];
        h.write_to(&mut b);
        assert_eq!(&b[24..28], &[2, 0, 0, 0]);
        assert_eq!(b[28], 0x55, "lpNext right after dwFlags");
        assert_eq!(b[36], 0x66);
        assert_eq!(b[44], 9);
    }

    #[test]
    fn a_multimedia_file_has_mmiscapis_bytes() {
        let i =
            MmioInfo { error: 7, task: 0x11, buffer_len: 8192, disk_offset: -1, handle: 0x22, ..Default::default() };
        let mut b = [0u8; 100];
        i.write_to(&mut b);
        assert_eq!((b[16], b[20], b[92]), (7, 0x11, 0x22));
        assert_eq!(&b[28..32], &[0, 0x20, 0, 0]);
        assert_eq!(&b[68..72], &[0xFF; 4]);
    }
}
