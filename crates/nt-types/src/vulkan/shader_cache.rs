//! vkd3d-proton's shader cache, one folder per GPU (D948).
//!
//! vkd3d-proton 3.2 keeps one cache file per program for every device it
//! creates, `<VKD3D_SHADER_CACHE_PATH>\vkd3d-proton.<exe>.cache`, and
//! deletes it when a device of another GPU finds it made by another driver.
//! It reads the variable (`GetEnvironmentVariableA`) while it creates each
//! device, on the creating thread, after that device's `vkCreateDevice` and
//! under its own lock over device creation. `vulkan-1.dll` points the
//! variable at the device's GPU's folder when its `vkCreateDevice` succeeds:
//! these are the rules, over UTF-16 units.

/// The variable.
pub const VARIABLE: &str = "VKD3D_SHADER_CACHE_PATH";

/// The longest value vkd3d-proton reads: its buffer is `MAX_PATH` (260)
/// characters with the NUL, and a longer value reads as unset.
pub const MAX_UNITS: usize = 259;

/// The longest folder name: two ids of 8 hex digits and a dash.
pub const FOLDER_UNITS: usize = 17;

const SLASH: u16 = b'/' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// A GPU's folder name, `<vendor>-<device>`: its Vulkan vendor and device
/// ids in lowercase hex, at least 4 digits each (`1002-7550`). Its length.
pub fn folder(vendor: u32, device: u32, out: &mut [u16; FOLDER_UNITS]) -> usize {
    let at = hex(vendor, out, 0);
    out[at] = b'-' as u16;
    hex(device, out, at + 1)
}

/// `v` in lowercase hex, at least 4 digits, at `out[at..]`; the end.
fn hex(v: u32, out: &mut [u16], at: usize) -> usize {
    let digits = (8 - v.leading_zeros() as usize / 4).max(4);
    for i in 0..digits {
        let d = (v >> (4 * (digits - 1 - i))) & 0xF;
        out[at + i] = u16::from(b"0123456789abcdef"[d as usize]);
    }
    at + digits
}

/// The base of the variable's value `current`: `base`, the base the value
/// set last (`set`) was made from, while `current` is still that value;
/// else `current` itself (the first device, or a value the program set
/// since).
pub fn base_of<'a>(current: &'a [u16], set: &[u16], base: &'a [u16]) -> &'a [u16] {
    if !set.is_empty() && current == set { base } else { current }
}

/// The GPU's cache folder into `out`: `base`, a separator unless `base`
/// ends with one (`/` for a base that starts with `/`, a host path as
/// vkd3d-proton takes one, else `\`), and the GPU's [`folder`]. Its
/// length; `None` for an empty base, a GPU without ids, or a path longer
/// than [`MAX_UNITS`] or than `out`.
pub fn join(base: &[u16], vendor: u32, device: u32, out: &mut [u16]) -> Option<usize> {
    if base.is_empty() || (vendor == 0 && device == 0) {
        return None;
    }
    let mut name = [0u16; FOLDER_UNITS];
    let n = folder(vendor, device, &mut name);
    let name = &name[..n];
    let ends = matches!(base.last(), Some(&SLASH | &BACKSLASH));
    let sep: &[u16] = match (ends, base[0] == SLASH) {
        (true, _) => &[],
        (false, true) => &[SLASH],
        (false, false) => &[BACKSLASH],
    };
    let len = base.len() + sep.len() + name.len();
    if len > MAX_UNITS || len > out.len() {
        return None;
    }
    out[..base.len()].copy_from_slice(base);
    out[base.len()..base.len() + sep.len()].copy_from_slice(sep);
    out[base.len() + sep.len()..len].copy_from_slice(name);
    Some(len)
}

/// `path` as Windows' file functions take it, NUL-terminated, into `out`:
/// a path that starts with `/` is `Z:` and the path, as vkd3d-proton opens
/// it, and every `/` is a `\`. Its length without the NUL; `None` when
/// `out` is too short.
pub fn dos_path(path: &[u16], out: &mut [u16]) -> Option<usize> {
    let drive: &[u16] = if path.first() == Some(&SLASH) { &[b'Z' as u16, b':' as u16] } else { &[] };
    let len = drive.len() + path.len();
    if len + 1 > out.len() {
        return None;
    }
    out[..drive.len()].copy_from_slice(drive);
    for (o, &c) in out[drive.len()..len].iter_mut().zip(path) {
        *o = if c == SLASH { BACKSLASH } else { c };
    }
    out[len] = 0;
    Some(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `s` as UTF-16 in a buffer, and its length.
    fn w(s: &str) -> ([u16; 300], usize) {
        let mut b = [0u16; 300];
        let mut n = 0;
        for c in s.encode_utf16() {
            b[n] = c;
            n += 1;
        }
        (b, n)
    }

    fn eq(units: &[u16], s: &str) -> bool {
        units.iter().copied().eq(s.encode_utf16())
    }

    fn joined(base: &str, vendor: u32, device: u32) -> Option<([u16; 300], usize)> {
        let (b, n) = w(base);
        let mut out = [0u16; 300];
        join(&b[..n], vendor, device, &mut out).map(|len| (out, len))
    }

    #[test]
    fn folders_are_the_ids_in_hex() {
        let mut f = [0u16; FOLDER_UNITS];
        let n = folder(0x1002, 0x7550, &mut f);
        assert!(eq(&f[..n], "1002-7550"));
        let n = folder(0x10de, 0x2684, &mut f);
        assert!(eq(&f[..n], "10de-2684"));
        // Short ids keep 4 digits; Khronos vendor ids (Mesa's) take 5.
        let n = folder(0x8086, 0x56a, &mut f);
        assert!(eq(&f[..n], "8086-056a"));
        let n = folder(0x10005, 0, &mut f);
        assert!(eq(&f[..n], "10005-0000"));
        let n = folder(u32::MAX, u32::MAX, &mut f);
        assert_eq!(n, FOLDER_UNITS);
        assert!(eq(&f[..n], "ffffffff-ffffffff"));
    }

    #[test]
    fn the_folder_joins_the_base_with_its_kind_of_separator() {
        let (o, n) = joined("Z:\\home\\u\\shadercache\\1903340\\vkd3d-proton", 0x10de, 0x2684).unwrap();
        assert!(eq(&o[..n], "Z:\\home\\u\\shadercache\\1903340\\vkd3d-proton\\10de-2684"));
        let (o, n) = joined("C:\\cache\\", 0x1002, 0x1681).unwrap();
        assert!(eq(&o[..n], "C:\\cache\\1002-1681"));
        let (o, n) = joined("/home/u/cache", 0x1002, 0x7550).unwrap();
        assert!(eq(&o[..n], "/home/u/cache/1002-7550"));
        let (o, n) = joined("/home/u/cache/", 0x1002, 0x7550).unwrap();
        assert!(eq(&o[..n], "/home/u/cache/1002-7550"));
        let (o, n) = joined("cache", 0x1002, 0x7550).unwrap();
        assert!(eq(&o[..n], "cache\\1002-7550"), "a relative base stays relative");
    }

    #[test]
    fn no_folder_without_a_base_an_id_or_room() {
        assert!(joined("", 0x1002, 0x7550).is_none(), "unset");
        assert!(joined("C:\\cache", 0, 0).is_none(), "no ids");
        // 249 units and `\1002-7550` are 259: the longest vkd3d-proton reads.
        let long = [u16::from(b'a'); 250];
        let mut out = [0u16; 300];
        assert_eq!(join(&long[..249], 0x1002, 0x7550, &mut out), Some(MAX_UNITS));
        assert_eq!(join(&long, 0x1002, 0x7550, &mut out), None);
        let (b, n) = w("C:\\cache");
        let mut short = [0u16; 12];
        assert_eq!(join(&b[..n], 0x1002, 0x7550, &mut short), None, "out too short");
    }

    #[test]
    fn the_base_is_kept_while_the_value_is_the_one_set() {
        let (base, bn) = w("C:\\cache");
        let (set, sn) = w("C:\\cache\\1002-7550");
        let (base, set) = (&base[..bn], &set[..sn]);
        // The first device: nothing set yet, the value is the base.
        assert_eq!(base_of(base, &[], &[]), base);
        // The next: the value is the one set, its base stands.
        assert_eq!(base_of(set, set, base), base);
        // The program set its own value since: that is the base now.
        let (own, on) = w("D:\\elsewhere");
        assert_eq!(base_of(&own[..on], set, base), &own[..on]);
    }

    #[test]
    fn dos_paths_take_drive_z_for_host_paths() {
        let mut out = [0u16; 64];
        let (p, n) = w("/home/u/cache/1002-7550");
        let len = dos_path(&p[..n], &mut out).unwrap();
        assert!(eq(&out[..len], "Z:\\home\\u\\cache\\1002-7550"));
        assert_eq!(out[len], 0);
        let (p, n) = w("C:/cache\\10de-2684");
        let len = dos_path(&p[..n], &mut out).unwrap();
        assert!(eq(&out[..len], "C:\\cache\\10de-2684"));
        let mut short = [0u16; 4];
        assert_eq!(dos_path(&p[..n], &mut short), None);
    }
}
