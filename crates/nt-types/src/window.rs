//! Private user32 bridge (D233). Fixed 12 scalar slots; never native pointers.
pub const REGISTER: u32 = 1;
pub const UNREGISTER: u32 = 2;
pub const CREATE: u32 = 3;
pub const DESTROY: u32 = 4;
pub const SHOW: u32 = 5;
pub const POST: u32 = 6;
pub const QUIT: u32 = 7;
pub const PEEK: u32 = 8;
pub const GET: u32 = 9;
pub const DISPATCH: u32 = 10;
pub const DEFAULT: u32 = 11;
pub const LONG: u32 = 12;
pub const CLASS_LONG: u32 = 13;
pub const TRANSLATE: u32 = 14;
pub const ARG_BYTES: usize = 96;
pub const RESULT_BYTES: usize = 16;
