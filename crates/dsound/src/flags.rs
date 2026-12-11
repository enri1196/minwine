//! `dsound.h`'s flags and limits.

// ------------------------------------------------------------ DSBCAPS_*

pub const DSBCAPS_PRIMARYBUFFER: u32 = 0x1;
pub const DSBCAPS_STATIC: u32 = 0x2;
pub const DSBCAPS_LOCHARDWARE: u32 = 0x4;
pub const DSBCAPS_LOCSOFTWARE: u32 = 0x8;
pub const DSBCAPS_CTRL3D: u32 = 0x10;
pub const DSBCAPS_CTRLFREQUENCY: u32 = 0x20;
pub const DSBCAPS_CTRLPAN: u32 = 0x40;
pub const DSBCAPS_CTRLVOLUME: u32 = 0x80;
pub const DSBCAPS_CTRLPOSITIONNOTIFY: u32 = 0x100;
pub const DSBCAPS_CTRLFX: u32 = 0x200;
pub const DSBCAPS_STICKYFOCUS: u32 = 0x4000;
pub const DSBCAPS_GLOBALFOCUS: u32 = 0x8000;
pub const DSBCAPS_GETCURRENTPOSITION2: u32 = 0x1_0000;
pub const DSBCAPS_MUTE3DATMAXDISTANCE: u32 = 0x2_0000;
pub const DSBCAPS_LOCDEFER: u32 = 0x4_0000;
/// Windows Vista and later.
pub const DSBCAPS_TRUEPLAYPOSITION: u32 = 0x8_0000;
/// Every `DSBCAPS_*` flag `dsound.h` defines.
pub const DSBCAPS_ALL: u32 = 0x3FF
    | DSBCAPS_STICKYFOCUS
    | DSBCAPS_GLOBALFOCUS
    | DSBCAPS_GETCURRENTPOSITION2
    | DSBCAPS_MUTE3DATMAXDISTANCE
    | DSBCAPS_LOCDEFER
    | DSBCAPS_TRUEPLAYPOSITION;

// ------------------------------------------------------------ Play, Lock, GetStatus

pub const DSBPLAY_LOOPING: u32 = 0x1;
pub const DSBPLAY_LOCHARDWARE: u32 = 0x2;
pub const DSBPLAY_LOCSOFTWARE: u32 = 0x4;
pub const DSBPLAY_TERMINATEBY_TIME: u32 = 0x8;
pub const DSBPLAY_TERMINATEBY_DISTANCE: u32 = 0x10;
pub const DSBPLAY_TERMINATEBY_PRIORITY: u32 = 0x20;
/// The flags only a `DSBCAPS_LOCDEFER` buffer may pass.
pub const DSBPLAY_DEFER_ONLY: u32 = 0x3E;

pub const DSBLOCK_FROMWRITECURSOR: u32 = 0x1;
pub const DSBLOCK_ENTIREBUFFER: u32 = 0x2;

pub const DSBSTATUS_PLAYING: u32 = 0x1;
pub const DSBSTATUS_BUFFERLOST: u32 = 0x2;
pub const DSBSTATUS_LOOPING: u32 = 0x4;
pub const DSBSTATUS_LOCHARDWARE: u32 = 0x8;
pub const DSBSTATUS_LOCSOFTWARE: u32 = 0x10;
pub const DSBSTATUS_TERMINATED: u32 = 0x20;

// ------------------------------------------------------------ SetCooperativeLevel

pub const DSSCL_NORMAL: u32 = 1;
pub const DSSCL_PRIORITY: u32 = 2;
/// "For DirectX 8.0 and later, has the same effect as `DSSCL_PRIORITY`"
/// (Microsoft's `SetCooperativeLevel` page).
pub const DSSCL_EXCLUSIVE: u32 = 3;
pub const DSSCL_WRITEPRIMARY: u32 = 4;

// ------------------------------------------------------------ DSCAPS_*

pub const DSCAPS_PRIMARYMONO: u32 = 0x1;
pub const DSCAPS_PRIMARYSTEREO: u32 = 0x2;
pub const DSCAPS_PRIMARY8BIT: u32 = 0x4;
pub const DSCAPS_PRIMARY16BIT: u32 = 0x8;
pub const DSCAPS_CONTINUOUSRATE: u32 = 0x10;
/// Bink reads this bit of `GetCaps`' flags (`bink2w64.dll`).
pub const DSCAPS_EMULDRIVER: u32 = 0x20;
pub const DSCAPS_CERTIFIED: u32 = 0x40;
pub const DSCAPS_SECONDARYMONO: u32 = 0x100;
pub const DSCAPS_SECONDARYSTEREO: u32 = 0x200;
pub const DSCAPS_SECONDARY8BIT: u32 = 0x400;
pub const DSCAPS_SECONDARY16BIT: u32 = 0x800;

// ------------------------------------------------------------ speakers

pub const DSSPEAKER_HEADPHONE: u32 = 1;
pub const DSSPEAKER_MONO: u32 = 2;
pub const DSSPEAKER_QUAD: u32 = 3;
pub const DSSPEAKER_STEREO: u32 = 4;
pub const DSSPEAKER_SURROUND: u32 = 5;
pub const DSSPEAKER_5POINT1_BACK: u32 = 6;
pub const DSSPEAKER_7POINT1_WIDE: u32 = 7;
pub const DSSPEAKER_7POINT1_SURROUND: u32 = 8;
pub const DSSPEAKER_5POINT1_SURROUND: u32 = 9;

/// `VerifyCertification`'s answers.
pub const DS_CERTIFIED: u32 = 0;
pub const DS_UNCERTIFIED: u32 = 1;

// ------------------------------------------------------------ limits

pub const DSBSIZE_MIN: u32 = 4;
pub const DSBSIZE_MAX: u32 = 0x0FFF_FFFF;
/// The shortest buffer with `DSBCAPS_CTRLFX`, in milliseconds.
pub const DSBSIZE_FX_MIN_MS: u32 = 150;
pub const DSBPAN_LEFT: i32 = -10_000;
pub const DSBPAN_RIGHT: i32 = 10_000;
pub const DSBVOLUME_MIN: i32 = -10_000;
pub const DSBVOLUME_MAX: i32 = 0;
pub const DSBFREQUENCY_MIN: u32 = 100;
/// DirectX 8.0 and later (DirectX 7's was 100000).
pub const DSBFREQUENCY_MAX: u32 = 200_000;
pub const DSBFREQUENCY_ORIGINAL: u32 = 0;
