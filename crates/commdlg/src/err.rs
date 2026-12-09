//! `CommDlgExtendedError`'s codes (SDK `cderr.h`) that comdlg32 sets
//! (D753).

pub const CDERR_DIALOGFAILURE: u32 = 0xFFFF;
pub const CDERR_STRUCTSIZE: u32 = 0x0001;
pub const CDERR_INITIALIZATION: u32 = 0x0002;
pub const CDERR_MEMALLOCFAILURE: u32 = 0x0009;
pub const PDERR_RETDEFFAILURE: u32 = 0x1003;
pub const PDERR_NODEFAULTPRN: u32 = 0x1008;
pub const CFERR_NOFONTS: u32 = 0x2001;
pub const CFERR_MAXLESSTHANMIN: u32 = 0x2002;
pub const FNERR_INVALIDFILENAME: u32 = 0x3002;
pub const FNERR_BUFFERTOOSMALL: u32 = 0x3003;
