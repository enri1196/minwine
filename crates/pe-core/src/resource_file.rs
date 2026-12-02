//! Bounded PE32+ file resource extraction, shared with kernelbase through
//! this crate (D673 item 5).
//! No allocation, std, guest pointers or unsafe; offsets are checked slices.
//! The public version subset is RT_VERSION/ID 1 without MUI merging (D181);
//! `named_resource` finds the `RT_MUI` configuration (M9 Task 41, D667 item 6).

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
/// A raw file's section table, for mapping RVAs to file ranges.
struct Raw<'a> {
    file: &'a [u8],
    sections: usize,
    count: usize,
    /// The resource directory's RVA and size (0 when absent).
    res: (u32, u32),
}

impl<'a> Raw<'a> {
    fn new(file: &'a [u8]) -> Result<Self, PeError> {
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
        Ok(Raw { file, sections, count, res: (u32at(file, opt + 128)?, u32at(file, opt + 132)?) })
    }

    fn raw(&self, rva: u32, n: u32) -> Result<&'a [u8], PeError> {
        for i in 0..self.count {
            let s = self.sections + 40 * i;
            let start = u32at(self.file, s + 12)?;
            let size = u32at(self.file, s + 16)?;
            if rva >= start && rva - start <= size && n <= size - (rva - start) {
                let offset = u32at(self.file, s + 20)? as usize + (rva - start) as usize;
                return span(self.file, offset, n as usize);
            }
        }
        Err(PeError::InvalidResource)
    }
}

/// The data of resource type `kind`, ID `id`, its first language, from a
/// raw file; `None` when the file has no such resource. An exe's manifest
/// is `RT_MANIFEST` (24) ID 1 in any language (D314, run r1).
pub fn resource(file: &[u8], kind: u32, id: u32) -> Result<Option<&[u8]>, PeError> {
    lookup(file, kind, Some(id))
}

/// The data of the first resource of type `kind` (the directory's first
/// entry, its first language): an exe's first RT_GROUP_ICON is its icon
/// (M9 Task 26, D375).
pub fn first_resource(file: &[u8], kind: u32) -> Result<Option<&[u8]>, PeError> {
    lookup(file, kind, None)
}

fn lookup(file: &[u8], kind: u32, id: Option<u32>) -> Result<Option<&[u8]>, PeError> {
    let img = Raw::new(file)?;
    let (rva, size) = img.res;
    if rva == 0 || size == 0 {
        return Ok(None);
    }
    let res = img.raw(rva, size)?;
    let found = |r: Result<usize, PeError>| match r {
        Ok(p) => Ok(Some(p)),
        Err(PeError::MissingVersion) => Ok(None),
        Err(e) => Err(e),
    };
    let Some(names) = found(child(res, 0, Some(kind), true))? else { return Ok(None) };
    let Some(langs) = found(child(res, names, id, true))? else { return Ok(None) };
    let Some(entry) = found(child(res, langs, None, false))? else { return Ok(None) };
    Ok(Some(img.raw(u32at(res, entry)?, u32at(res, entry + 4)?)?))
}

/// Does the raw file have a resource directory?
pub fn has_resources(file: &[u8]) -> Result<bool, PeError> {
    let img = Raw::new(file)?;
    Ok(img.res.0 != 0 && img.res.1 != 0)
}

/// The entry of directory `dir` whose key is the name `name` (ASCII,
/// compared without regard to case, as resource names are).
fn named_child(b: &[u8], dir: usize, name: &str) -> Result<Option<usize>, PeError> {
    let named = u16at(b, dir + 12)? as usize;
    span(b, dir + 16, named * 8)?;
    'entries: for i in 0..named {
        let p = dir + 16 + 8 * i;
        let key = u32at(b, p)?;
        if key >> 31 == 0 {
            continue;
        }
        let at = (key & 0x7fff_ffff) as usize;
        let n = u16at(b, at)? as usize;
        if n != name.len() {
            continue;
        }
        for (j, c) in name.bytes().enumerate() {
            let u = u16at(b, at + 2 + 2 * j)?;
            if u >= 0x80 || !(u as u8).eq_ignore_ascii_case(&c) {
                continue 'entries;
            }
        }
        let v = u32at(b, p + 4)?;
        if v >> 31 == 0 {
            return Err(PeError::InvalidResource);
        }
        let q = (v & 0x7fff_ffff) as usize;
        span(b, q, 16)?;
        return Ok(Some(q));
    }
    Ok(None)
}

/// The data of the resource of the named type `kind`, ID `id`, its first
/// language, from a raw file: `RT_MUI` is type "MUI", ID 1 (M9 Task 41,
/// D667 item 6).
pub fn named_resource<'a>(file: &'a [u8], kind: &str, id: u32) -> Result<Option<&'a [u8]>, PeError> {
    let img = Raw::new(file)?;
    let (rva, size) = img.res;
    if rva == 0 || size == 0 {
        return Ok(None);
    }
    let res = img.raw(rva, size)?;
    let Some(names) = named_child(res, 0, kind)? else { return Ok(None) };
    let langs = match child(res, names, Some(id), true) {
        Ok(p) => p,
        Err(PeError::MissingVersion) => return Ok(None),
        Err(e) => return Err(e),
    };
    let entry = match child(res, langs, None, false) {
        Ok(p) => p,
        Err(PeError::MissingVersion) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Some(img.raw(u32at(res, entry)?, u32at(res, entry + 4)?)?))
}

/// Return the root VS_VERSION_INFO block directly from a raw file. Headers,
/// section raw ranges, directory offsets, payload and root value are bounded.
pub fn version(file: &[u8]) -> Result<&[u8], PeError> {
    let img = Raw::new(file)?;
    let raw = |rva, n| img.raw(rva, n);
    let (rva, size) = img.res;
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
    fn resource_lookups_bound_hostile_headers() {
        for n in 0..200 {
            assert!(resource(&[0u8; 200][..n], 24, 1).is_err());
        }
        let mut b = [0u8; 200];
        b[..2].copy_from_slice(&0x5a4du16.to_le_bytes());
        for off in [0, 1, 0x80, u32::MAX] {
            b[60..64].copy_from_slice(&off.to_le_bytes());
            assert!(resource(&b, 24, 1).is_err());
        }
    }
    #[test]
    fn named_lookups_bound_hostile_input() {
        for n in 0..200 {
            assert!(named_resource(&[0u8; 200][..n], "MUI", 1).is_err());
            assert!(has_resources(&[0u8; 200][..n]).is_err());
        }
        // A directory of one named entry "mui" (case differs) whose child
        // offset points past the data.
        let mut b = [0u8; 64];
        b[12] = 1;
        b[16..20].copy_from_slice(&0x8000_0020u32.to_le_bytes());
        b[20..24].copy_from_slice(&0x8000_0030u32.to_le_bytes());
        b[32..34].copy_from_slice(&3u16.to_le_bytes());
        for (i, c) in "mui".bytes().enumerate() {
            b[34 + 2 * i] = c;
        }
        assert_eq!(named_child(&b, 0, "MUI"), Ok(Some(0x30)));
        assert_eq!(named_child(&b, 0, "MUX"), Ok(None));
        b[20..24].copy_from_slice(&0x8000_0040u32.to_le_bytes());
        assert_eq!(named_child(&b, 0, "MUI"), Err(PeError::Truncated));
        b[20..24].copy_from_slice(&0x30u32.to_le_bytes());
        assert_eq!(named_child(&b, 0, "MUI"), Err(PeError::InvalidResource));
        b[16..20].copy_from_slice(&0x8000_FFF0u32.to_le_bytes());
        assert_eq!(named_child(&b, 0, "MUI"), Err(PeError::Truncated));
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
