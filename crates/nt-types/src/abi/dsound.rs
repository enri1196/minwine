//! DirectSound's structures (`dsound.h`), for our dsound.dll
//! (D818): `DSBUFFERDESC`, `DSCAPS` and `DSBCAPS`, which programs pass by
//! address, and the vtables of `IDirectSound8` and `IDirectSoundBuffer8`,
//! which dsound.dll builds. `dsound.h` declares them with no `#pragma
//! pack`, so they have their natural layout; none has a hole.
//!
//! Each size and offset is a literal from the SDK header. The vtables'
//! slots are also the offsets Bink's `bink2w64.dll` calls through
//! (`CreateSoundBuffer` +0x18, `GetCaps` +0x20, `SetCooperativeLevel`
//! +0x30; a buffer's `GetCurrentPosition` +0x20, `GetStatus` +0x48, `Lock`
//! +0x58, `Play` +0x60, `SetCurrentPosition` +0x68, `SetFormat` +0x70,
//! `SetVolume` +0x78, `SetPan` +0x80, `SetFrequency` +0x88, `Stop` +0x90,
//! `Unlock` +0x98, `Restore` +0xA0), checked in the tests below.
//!
//! `IDirectSound`'s vtable is `IDirectSound8`'s without its last slot,
//! and `IDirectSoundBuffer`'s is `IDirectSoundBuffer8`'s without its last
//! three, so one vtable of each serves both interfaces.

use super::{Guid, IUnknownVtbl};

/// `sizeof(DSBUFFERDESC1)`, DirectX 6's form without `guid3DAlgorithm`
/// (Bink passes it).
pub const DSBUFFERDESC1_SIZE: u32 = crate::pick(24, 20) as u32;

crate::abi_struct! {
    #[layout(size = 40, x86 = 36, no_padding, plain)]
    /// `DSBUFFERDESC` (`dsound.h`). A program may pass DirectX 6's
    /// `DSBUFFERDESC1`, the first 24 bytes, with `dwSize` 24; then
    /// `guid_3d_algorithm` is not there to read.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DsBufferDesc {
        /// `dwSize`: 24 or 40.
        pub size: u32 = 0 | 0,
        /// `dwFlags` (`DSBCAPS_*`).
        pub flags: u32 = 4 | 4,
        /// `dwBufferBytes` (0 for the primary buffer).
        pub buffer_bytes: u32 = 8 | 8,
        /// `dwReserved`.
        pub reserved: u32 = 12 | 12,
        /// `lpwfxFormat` (NULL for the primary buffer).
        pub wfx_format: crate::Ptr = 16 | 16,
        /// `guid3DAlgorithm` (DirectX 7 and later).
        pub guid_3d_algorithm: Guid = 24 | 20,
    }
}

crate::abi_struct! {
    #[layout(size = 96, no_padding, plain)]
    /// `DSCAPS` (`dsound.h`): `IDirectSound8::GetCaps`'s answer, 24
    /// `DWORD`s.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DsCaps {
        /// `dwSize`: 96.
        pub size: u32 = 0,
        /// `dwFlags` (`DSCAPS_*`).
        pub flags: u32 = 4,
        pub min_secondary_sample_rate: u32 = 8,
        pub max_secondary_sample_rate: u32 = 12,
        pub primary_buffers: u32 = 16,
        pub max_hw_mixing_all_buffers: u32 = 20,
        pub max_hw_mixing_static_buffers: u32 = 24,
        pub max_hw_mixing_streaming_buffers: u32 = 28,
        pub free_hw_mixing_all_buffers: u32 = 32,
        pub free_hw_mixing_static_buffers: u32 = 36,
        pub free_hw_mixing_streaming_buffers: u32 = 40,
        pub max_hw_3d_all_buffers: u32 = 44,
        pub max_hw_3d_static_buffers: u32 = 48,
        pub max_hw_3d_streaming_buffers: u32 = 52,
        pub free_hw_3d_all_buffers: u32 = 56,
        pub free_hw_3d_static_buffers: u32 = 60,
        pub free_hw_3d_streaming_buffers: u32 = 64,
        pub total_hw_mem_bytes: u32 = 68,
        pub free_hw_mem_bytes: u32 = 72,
        pub max_contig_free_hw_mem_bytes: u32 = 76,
        pub unlock_transfer_rate_hw_buffers: u32 = 80,
        pub play_cpu_overhead_sw_buffers: u32 = 84,
        pub reserved1: u32 = 88,
        pub reserved2: u32 = 92,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// `DSBCAPS` (`dsound.h`): `IDirectSoundBuffer8::GetCaps`'s answer.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DsbCaps {
        /// `dwSize`: 20.
        pub size: u32 = 0,
        /// `dwFlags` (`DSBCAPS_*`).
        pub flags: u32 = 4,
        pub buffer_bytes: u32 = 8,
        pub unlock_transfer_rate: u32 = 12,
        pub play_cpu_overhead: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 96, x86 = 48, no_padding, plain)]
    /// `IDirectSound8Vtbl` (`dsound.h`); `IDirectSoundVtbl` is its first
    /// 88 bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IDirectSound8Vtbl {
        pub unknown: IUnknownVtbl = 0 | 0,
        pub create_sound_buffer: crate::Ptr = 24 | 12,
        pub get_caps: crate::Ptr = 32 | 16,
        pub duplicate_sound_buffer: crate::Ptr = 40 | 20,
        pub set_cooperative_level: crate::Ptr = 48 | 24,
        pub compact: crate::Ptr = 56 | 28,
        pub get_speaker_config: crate::Ptr = 64 | 32,
        pub set_speaker_config: crate::Ptr = 72 | 36,
        pub initialize: crate::Ptr = 80 | 40,
        /// `IDirectSound8` only.
        pub verify_certification: crate::Ptr = 88 | 44,
    }
}

crate::abi_struct! {
    #[layout(size = 192, x86 = 96, no_padding, plain)]
    /// `IDirectSoundBuffer8Vtbl` (`dsound.h`); `IDirectSoundBufferVtbl`
    /// is its first 168 bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IDirectSoundBuffer8Vtbl {
        pub unknown: IUnknownVtbl = 0 | 0,
        pub get_caps: crate::Ptr = 24 | 12,
        pub get_current_position: crate::Ptr = 32 | 16,
        pub get_format: crate::Ptr = 40 | 20,
        pub get_volume: crate::Ptr = 48 | 24,
        pub get_pan: crate::Ptr = 56 | 28,
        pub get_frequency: crate::Ptr = 64 | 32,
        pub get_status: crate::Ptr = 72 | 36,
        pub initialize: crate::Ptr = 80 | 40,
        pub lock: crate::Ptr = 88 | 44,
        pub play: crate::Ptr = 96 | 48,
        pub set_current_position: crate::Ptr = 104 | 52,
        pub set_format: crate::Ptr = 112 | 56,
        pub set_volume: crate::Ptr = 120 | 60,
        pub set_pan: crate::Ptr = 128 | 64,
        pub set_frequency: crate::Ptr = 136 | 68,
        pub stop: crate::Ptr = 144 | 72,
        pub unlock: crate::Ptr = 152 | 76,
        pub restore: crate::Ptr = 160 | 80,
        /// `IDirectSoundBuffer8` only, from here.
        pub set_fx: crate::Ptr = 168 | 84,
        pub acquire_resources: crate::Ptr = 176 | 88,
        pub get_object_in_path: crate::Ptr = 184 | 92,
    }
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use super::*;
    use crate::abi::Plain;

    #[test]
    fn the_vtables_slots_are_the_ones_bink_calls() {
        assert_eq!(offset_of!(IDirectSound8Vtbl, create_sound_buffer), 0x18);
        assert_eq!(offset_of!(IDirectSound8Vtbl, get_caps), 0x20);
        assert_eq!(offset_of!(IDirectSound8Vtbl, set_cooperative_level), 0x30);
        assert_eq!(offset_of!(IDirectSound8Vtbl, verify_certification), 88, "IDirectSound ends at 88");
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, get_current_position), 0x20);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, get_status), 0x48);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, lock), 0x58);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, play), 0x60);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, set_current_position), 0x68);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, set_format), 0x70);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, set_volume), 0x78);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, set_pan), 0x80);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, set_frequency), 0x88);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, stop), 0x90);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, unlock), 0x98);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, restore), 0xA0);
        assert_eq!(offset_of!(IDirectSoundBuffer8Vtbl, set_fx), 168, "IDirectSoundBuffer ends at 168");
    }

    #[test]
    fn a_buffer_description_has_dsound_hs_bytes() {
        // Bink's primary buffer description: DSBUFFERDESC1, the primary flag.
        let mut b = [0u8; 24];
        b[0] = 24;
        b[4] = 1;
        let d = DsBufferDesc::read_from(&[b.as_slice(), &[0; 16]].concat()).unwrap();
        assert_eq!((d.size, d.flags, d.buffer_bytes, d.wfx_format), (24, 1, 0, 0));
        // Every field distinct.
        let d = DsBufferDesc {
            size: 40,
            flags: 0x180E0,
            buffer_bytes: 0x1_2000,
            reserved: 7,
            wfx_format: 0x1122_3344_5566_7788,
            guid_3d_algorithm: Guid {
                data1: 0xC241_3340,
                data2: 0x1C1B,
                data3: 0x11D2,
                data4: [0x94, 0xF5, 0, 0xC0, 0x4F, 0xC2, 0x8A, 0xCA],
            },
        };
        let mut out = [0u8; 40];
        d.write_to(&mut out);
        assert_eq!(out[8..12], 0x1_2000u32.to_le_bytes());
        assert_eq!(out[16..24], 0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(out[24..28], 0xC241_3340u32.to_le_bytes());
        assert_eq!(DsBufferDesc::read_from(&out), Some(d));
    }

    #[test]
    fn the_caps_are_dwords_in_order() {
        let c = DsCaps { size: 96, flags: 0xF1F, reserved2: 9, ..Default::default() };
        let mut out = [0u8; 96];
        c.write_to(&mut out);
        assert_eq!(out[..4], 96u32.to_le_bytes());
        assert_eq!(out[4..8], 0xF1Fu32.to_le_bytes());
        assert_eq!(out[92..], 9u32.to_le_bytes());
        let b = DsbCaps { size: 20, flags: 8, buffer_bytes: 4096, ..Default::default() };
        let mut out = [0u8; 20];
        b.write_to(&mut out);
        assert_eq!(out[8..12], 4096u32.to_le_bytes());
    }
}
