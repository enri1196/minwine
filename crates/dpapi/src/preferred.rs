//! The `Preferred` file beside the master keys: the GUID of the key new
//! blobs use, then a `FILETIME` after which Windows makes a new one
//! (inferred, D959). minwine writes the expiry Windows would (90 days on)
//! and keeps using the key after it (D961).

use crate::Error;
use crate::cursor::{Reader, Writer};
use crate::text::Guid;

/// The file's length.
pub const LEN: usize = 16 + 8;
/// 90 days in `FILETIME` units.
pub const LIFETIME: u64 = 90 * 24 * 3600 * 10_000_000;

/// The file for `guid`, made at `now` (a `FILETIME`).
pub fn write(guid: &Guid, now: u64) -> [u8; LEN] {
    let mut b = [0u8; LEN];
    let mut w = Writer::new(&mut b);
    guid.write(&mut w);
    w.u64(now.saturating_add(LIFETIME));
    b
}

/// The GUID and the expiry; anything but 24 bytes is
/// [`Error::Malformed`].
pub fn parse(b: &[u8]) -> Result<(Guid, u64), Error> {
    if b.len() != LEN {
        return Err(Error::Malformed);
    }
    let mut r = Reader::new(b);
    Ok((Guid::read(&mut r)?, r.u64()?))
}
