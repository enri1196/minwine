//! The interface and device identifiers DirectSound answers or is asked
//! for (Microsoft's `dsound.h`, `unknwn.h` and `ksmedia.h` values), as the
//! 16 bytes a `GUID` has in memory.

pub type Guid = [u8; 16];

/// A GUID from its text fields.
pub const fn of(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    nt_types::abi::Guid { data1: d1, data2: d2, data3: d3, data4: d4 }.to_bytes()
}

const fn ds1(d1: u32) -> Guid {
    of(d1, 0x4981, 0x11CE, [0xA5, 0x21, 0x00, 0x20, 0xAF, 0x0B, 0xE5, 0x60])
}

const fn devid(d1: u32) -> Guid {
    of(d1, 0x9C6D, 0x47ED, [0xAA, 0xF1, 0x4D, 0xDA, 0x8F, 0x2B, 0x5C, 0x03])
}

pub const GUID_NULL: Guid = [0; 16];
pub const IID_IUNKNOWN: Guid = of(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const IID_ICLASSFACTORY: Guid = of(1, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const CLSID_DIRECTSOUND: Guid = of(0x47D4_D946, 0x62E8, 0x11CF, [0x93, 0xBC, 0x44, 0x45, 0x53, 0x54, 0, 0]);
pub const CLSID_DIRECTSOUND8: Guid = of(0x3901_CC3F, 0x84B5, 0x4FA4, [0xBA, 0x35, 0xAA, 0x81, 0x72, 0xB8, 0xA0, 0x9B]);
pub const IID_IDIRECTSOUND: Guid = ds1(0x279A_FA83);
pub const IID_IDIRECTSOUND8: Guid = of(0xC50A_7E93, 0xF395, 0x4834, [0x9E, 0xF6, 0x7F, 0xA9, 0x9D, 0xE5, 0x09, 0x66]);
pub const IID_IDIRECTSOUNDBUFFER: Guid = ds1(0x279A_FA85);
pub const IID_IDIRECTSOUNDBUFFER8: Guid =
    of(0x6825_A449, 0x7524, 0x4D82, [0x92, 0x0F, 0x50, 0xE3, 0x6A, 0xB3, 0xAB, 0x1E]);
pub const IID_IDIRECTSOUND3DLISTENER: Guid = ds1(0x279A_FA84);
pub const IID_IDIRECTSOUND3DBUFFER: Guid = ds1(0x279A_FA86);
pub const IID_IDIRECTSOUNDNOTIFY: Guid =
    of(0xB021_0783, 0x89CD, 0x11D0, [0xAF, 0x08, 0x00, 0xA0, 0xC9, 0x25, 0xCD, 0x16]);

pub const DSDEVID_DEFAULT_PLAYBACK: Guid = devid(0xDEF0_0000);
pub const DSDEVID_DEFAULT_CAPTURE: Guid = devid(0xDEF0_0001);
pub const DSDEVID_DEFAULT_VOICE_PLAYBACK: Guid = devid(0xDEF0_0002);
pub const DSDEVID_DEFAULT_VOICE_CAPTURE: Guid = devid(0xDEF0_0003);

/// `KSDATAFORMAT_SUBTYPE_*` for a `WAVE_FORMAT_*` tag.
pub const fn subtype(tag: u16) -> Guid {
    of(tag as u32, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71])
}

/// The device `DirectSoundCreate`'s `lpcGuidDevice` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// The default render endpoint: NULL, `GUID_NULL` (inferred: what
    /// `DirectSoundEnumerate` gives the primary driver),
    /// `DSDEVID_DefaultPlayback` or `DSDEVID_DefaultVoicePlayback`
    /// (minwine has one default for every role, D480).
    Default,
    /// Any other GUID: no device of minwine's has it, so `DSERR_NODRIVER`
    /// (inferred), the capture defaults included.
    Unknown,
}

/// The device `guid` (None for NULL) names.
pub fn device(guid: Option<&Guid>) -> Device {
    match guid {
        None => Device::Default,
        Some(g) if *g == GUID_NULL || *g == DSDEVID_DEFAULT_PLAYBACK || *g == DSDEVID_DEFAULT_VOICE_PLAYBACK => {
            Device::Default
        }
        Some(_) => Device::Unknown,
    }
}
