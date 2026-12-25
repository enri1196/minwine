//! Which callbacks a conversation may make now (DdeEnableCallback,
//! CBR_BLOCK).

use crate::xtyp;

/// EC_ENABLEONE.
pub const ENABLE_ONE: u32 = 0x80;
/// EC_DISABLE.
pub const DISABLE: u32 = 0x08;
/// EC_QUERYWAITING.
pub const QUERY_WAITING: u32 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gate {
    #[default]
    Open,
    /// The next transaction, then none.
    One,
    Shut,
}

impl Gate {
    /// EC_ENABLEALL (0), EC_ENABLEONE or EC_DISABLE; `None` for another
    /// value.
    pub const fn from_command(c: u32) -> Option<Gate> {
        match c {
            0 => Some(Gate::Open),
            ENABLE_ONE => Some(Gate::One),
            DISABLE => Some(Gate::Shut),
            _ => None,
        }
    }

    /// A transaction of `kind` may go to the callback; the one EC_ENABLEONE
    /// allows is used up.
    pub fn pass(&mut self, kind: u32) -> bool {
        if kind & xtyp::NOBLOCK != 0 {
            return true;
        }
        match self {
            Gate::Open => true,
            Gate::One => {
                *self = Gate::Shut;
                true
            }
            Gate::Shut => false,
        }
    }

    /// The conversation state bits DdeQueryConvInfo shows: ST_BLOCKED,
    /// ST_BLOCKNEXT.
    pub const fn status(self) -> u32 {
        match self {
            Gate::Open => 0,
            Gate::One => 0x80,
            Gate::Shut => 0x08,
        }
    }
}
