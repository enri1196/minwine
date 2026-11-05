//! Bounded PE32+ file resource extraction, shared verbatim with kernelbase.
//! No allocation, std, guest pointers or unsafe; offsets are checked slices.
//! The public version subset is RT_VERSION/ID 1 without MUI merging (D181).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeError {
    Truncated,
    InvalidHeader,
    MissingResource,
    InvalidResource,
    MissingVersion,
}
fn span(b: &[u8], p: usize, n: usize) -> Result<&[u8], PeError> {
    b.get(p..p.checked_add(n).ok_or(PeError::Truncated)?).ok_or(PeError::Truncated)
}
fn u16at(b: &[u8], p: usize) -> Result<u16, PeError> {
    let a = span(b, p, 2)?;
    Ok(u16::from_le_bytes([a[0], a[1]]))
}
fn u32at(b: &[u8], p: usize) -> Result<u32, PeError> {
    let a = span(b, p, 4)?;
    Ok(u32::from_le_bytes([a[0], a[1], a[2], a[3]]))
}
fn child(b: &[u8], dir: usize, id: Option<u32>, directory: bool) -> Result<usize, PeError> {
    let count = u16at(b, dir + 12)? as usize + u16at(b, dir + 14)? as usize;
    span(b, dir + 16, count * 8)?;
    for i in 0..count {
        let p = dir + 16 + 8 * i;
        if id.is_some_and(|id| u32at(b, p) != Ok(id)) {
            continue;
        }
        let v = u32at(b, p + 4)?;
        if (v >> 31 != 0) != directory {
            return Err(PeError::InvalidResource);
        }
        let p = (v & 0x7fff_ffff) as usize;
        span(b, p, 16)?;
        return Ok(p);
    }
    Err(PeError::MissingVersion)
}
/// Return the root VS_VERSION_INFO block directly from a raw file. Headers,
/// section raw ranges, directory offsets, payload and root value are bounded.
pub fn version(file: &[u8]) -> Result<&[u8], PeError> {
    if u16at(file, 0)? != 0x5a4d {
        return Err(PeError::InvalidHeader);
    }
    let nt = u32at(file, 0x3c)? as usize;
    if u32at(file, nt)? != 0x4550 || u16at(file, nt + 4)? != 0x8664 {
        return Err(PeError::InvalidHeader);
    }
    let opt = nt + 24;
    let opts = u16at(file, nt + 20)? as usize;
    if opts < 136 || u16at(file, opt)? != 0x20b || u32at(file, opt + 108)? < 3 {
        return Err(PeError::InvalidHeader);
    }
    span(file, opt, opts)?;
    let sections = opt + opts;
    let count = u16at(file, nt + 6)? as usize;
    if count == 0 || count > 96 {
        return Err(PeError::InvalidHeader);
    }
    span(file, sections, 40 * count)?;
    let raw = |rva: u32, n: u32| -> Result<&[u8], PeError> {
        for i in 0..count {
            let s = sections + 40 * i;
            let start = u32at(file, s + 12)?;
            let size = u32at(file, s + 16)?;
            if rva >= start && rva - start <= size && n <= size - (rva - start) {
                let offset = u32at(file, s + 20)? as usize + (rva - start) as usize;
                return span(file, offset, n as usize);
            }
        }
        Err(PeError::InvalidResource)
    };
    let rva = u32at(file, opt + 128)?;
    let size = u32at(file, opt + 132)?;
    if rva == 0 || size == 0 {
        return Err(PeError::MissingResource);
    }
    let res = raw(rva, size)?;
    let names = child(res, 0, Some(16), true)?;
    let langs = child(res, names, Some(1), true)?;
    let entry = child(res, langs, Some(0), false)
        .or_else(|e| if e == PeError::MissingVersion { child(res, langs, Some(0x409), false) } else { Err(e) })
        .or_else(|e| if e == PeError::MissingVersion { child(res, langs, None, false) } else { Err(e) })?;
    let value = raw(u32at(res, entry)?, u32at(res, entry + 4)?)?;
    let len = u16at(value, 0)? as usize;
    let value = span(value, 0, len)?;
    if u16at(value, 2)? != 52 || u16at(value, 4)? != 0 {
        return Err(PeError::InvalidResource);
    }
    for (i, c) in "VS_VERSION_INFO".encode_utf16().chain(core::iter::once(0)).enumerate() {
        if u16at(value, 6 + 2 * i)? != c {
            return Err(PeError::InvalidResource);
        }
    }
    if u32at(value, 40)? != 0xfeef04bd {
        return Err(PeError::InvalidResource);
    }
    span(value, 40, 52)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncated_and_hostile_headers_are_errors() {
        for n in 0..200 {
            assert!(version(&[0u8; 200][..n]).is_err());
        }
        let mut b = [0u8; 200];
        b[..2].copy_from_slice(&0x5a4du16.to_le_bytes());
        for off in [0, 1, 0x80, u32::MAX] {
            b[60..64].copy_from_slice(&off.to_le_bytes());
            assert!(version(&b).is_err());
        }
    }
    #[test]
    fn directory_count_child_kind_and_offsets_are_checked() {
        let mut b = [0u8; 64];
        b[14] = 1;
        b[20..24].copy_from_slice(&0x80000020u32.to_le_bytes());
        assert_eq!(child(&b, 0, Some(0), true), Ok(32));
        assert_eq!(child(&b, 0, Some(0), false), Err(PeError::InvalidResource));
        b[14] = 255;
        assert_eq!(child(&b, 0, None, true), Err(PeError::Truncated));
        b[14] = 1;
        b[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(child(&b, 0, None, true), Err(PeError::Truncated));
    }
}
