//! ANSI and UTF-16 arguments (M11, D1324).

use crate::imports::{self as k, LocalBlock};

pub const CP_ACP: u32 = 0;

/// A string argument in UTF-16: its own text, NULL too, or a copy of an ANSI
/// one. `None` without memory.
pub fn widened(p: u64, wide: bool) -> Option<(u64, Option<LocalBlock>)> {
    if wide || p == 0 {
        return Some((p, None));
    }
    let n = k::MultiByteToWideChar(CP_ACP, 0, p, -1, 0, 0);
    let b = LocalBlock::new(2 * n.max(1) as u64)?;
    k::MultiByteToWideChar(CP_ACP, 0, p, -1, b.addr(), n);
    Some((b.addr(), Some(b)))
}
