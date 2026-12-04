//! The key and value information classes (D305), laid out as Windows 10
//! does (native runs r3 and r4 of M9 Task 19).

use nt_types::NtStatus;
use nt_types::abi::{
    KeyBasicInformation, KeyFullInformation, KeyNameInformation, KeyNodeInformation, KeyValueBasicInformation,
    KeyValueFullInformation, KeyValuePartialInformation, Plain,
};
use nt_types::registry::{key_class as kc, value_class as vc};

/// What a key's information classes report.
#[derive(Clone, Debug, Default)]
pub(crate) struct KeyView {
    pub name: Vec<u16>,
    pub class: Option<Vec<u16>>,
    pub last_write: u64,
    pub subkeys: u32,
    pub values: u32,
    /// High-water marks, in units (names, classes) and bytes (data).
    pub max_name: u32,
    pub max_class: u32,
    pub max_value_name: u32,
    pub max_value_data: u32,
    pub volatile: bool,
    pub link: bool,
    pub user_flags: u32,
    pub control_flags: u32,
    pub tags: u32,
    /// The full NT name (`KeyNameInformation`).
    pub full_name: Vec<u16>,
}

/// A class's whole reply and the size of its fixed part: below the fixed
/// part `STATUS_BUFFER_TOO_SMALL`, below the whole `STATUS_BUFFER_OVERFLOW`
/// with a partial copy (D305).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Info {
    pub data: Vec<u8>,
    pub fixed: usize,
}

impl Info {
    /// The status, and the bytes to copy for a buffer of `length`.
    pub fn fit(&self, length: u32) -> (NtStatus, &[u8]) {
        let length = length as usize;
        if length < self.fixed {
            (NtStatus::BUFFER_TOO_SMALL, &[])
        } else if length < self.data.len() {
            (NtStatus::BUFFER_OVERFLOW, &self.data[..length])
        } else {
            (NtStatus::SUCCESS, &self.data)
        }
    }
}

fn u32le(o: &mut Vec<u8>, v: u32) {
    o.extend(v.to_le_bytes());
}

/// Append a class's fixed part `h` (D688 rule 9); its size, which is the
/// shortest buffer the class accepts.
fn fixed_part<T: Plain>(o: &mut Vec<u8>, h: &T) -> usize {
    let at = o.len();
    o.resize(at + T::SIZE, 0);
    h.write_to(&mut o[at..]);
    T::SIZE
}

fn units(o: &mut Vec<u8>, s: &[u16]) {
    for c in s {
        o.extend(c.to_le_bytes());
    }
}

fn bytes(n: usize) -> u32 {
    u32::try_from(n * 2).unwrap_or(u32::MAX)
}

fn align(n: usize, a: usize) -> usize {
    n.div_ceil(a) * a
}

/// `NtQueryKey`/`NtEnumerateKey` information of class `class`.
pub(crate) fn key(v: &KeyView, class: u32) -> Result<Info, NtStatus> {
    let mut o = Vec::new();
    let fixed = match class {
        kc::BASIC => {
            let n = fixed_part(
                &mut o,
                &KeyBasicInformation {
                    last_write_time: v.last_write as i64,
                    title_index: 0,
                    name_length: bytes(v.name.len()),
                },
            );
            units(&mut o, &v.name);
            n
        }
        kc::NODE => {
            // The class at the name's end aligned to 4 (r4, `fullinfo-key`).
            let class_at = align(KeyNodeInformation::SIZE + v.name.len() * 2, 4);
            let n = fixed_part(
                &mut o,
                &KeyNodeInformation {
                    last_write_time: v.last_write as i64,
                    title_index: 0,
                    class_offset: if v.class.is_some() { class_at as u32 } else { u32::MAX },
                    class_length: v.class.as_ref().map_or(0, |c| bytes(c.len())),
                    name_length: bytes(v.name.len()),
                },
            );
            units(&mut o, &v.name);
            if let Some(c) = &v.class {
                o.resize(class_at, 0);
                units(&mut o, c);
            }
            n
        }
        kc::FULL => {
            // The class right after the fixed part.
            let n = fixed_part(
                &mut o,
                &KeyFullInformation {
                    last_write_time: v.last_write as i64,
                    title_index: 0,
                    class_offset: if v.class.is_some() { KeyFullInformation::SIZE as u32 } else { u32::MAX },
                    class_length: v.class.as_ref().map_or(0, |c| bytes(c.len())),
                    sub_keys: v.subkeys,
                    max_name_len: v.max_name * 2,
                    max_class_len: v.max_class * 2,
                    values: v.values,
                    max_value_name_len: v.max_value_name * 2,
                    max_value_data_len: v.max_value_data,
                },
            );
            if let Some(c) = &v.class {
                units(&mut o, c);
            }
            n
        }
        kc::NAME => {
            let n = fixed_part(&mut o, &KeyNameInformation { name_length: bytes(v.full_name.len()) });
            units(&mut o, &v.full_name);
            n
        }
        kc::CACHED => {
            o.extend(v.last_write.to_le_bytes());
            u32le(&mut o, 0);
            u32le(&mut o, v.subkeys);
            u32le(&mut o, v.max_name * 2);
            u32le(&mut o, v.values);
            u32le(&mut o, v.max_value_name * 2);
            u32le(&mut o, v.max_value_data);
            u32le(&mut o, bytes(v.name.len()));
            u32le(&mut o, 0);
            40
        }
        kc::FLAGS => {
            u32le(&mut o, v.user_flags);
            let flags = if v.volatile { nt_types::registry::key_flags::VOLATILE } else { 0 }
                | if v.link { nt_types::registry::key_flags::SYM_LINK } else { 0 };
            u32le(&mut o, flags);
            u32le(&mut o, v.control_flags);
            12
        }
        kc::VIRTUALIZATION | kc::TRUST => {
            u32le(&mut o, 0);
            4
        }
        kc::HANDLE_TAGS => {
            u32le(&mut o, v.tags);
            4
        }
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    Ok(Info { data: o, fixed })
}

/// `NtQueryValueKey`/`NtEnumerateValueKey` information of class `class`.
pub(crate) fn value(name: &[u16], ty: u32, data: &[u8], class: u32) -> Result<Info, NtStatus> {
    let mut o = Vec::new();
    let len32 = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let fixed = match class {
        vc::BASIC => {
            let n = fixed_part(
                &mut o,
                &KeyValueBasicInformation { title_index: 0, type_: ty, name_length: bytes(name.len()) },
            );
            units(&mut o, name);
            n
        }
        vc::FULL | vc::FULL_ALIGN64 => {
            // The data at the name's end aligned to 8 (r4, `fullinfo`).
            let at = align(KeyValueFullInformation::SIZE + name.len() * 2, 8);
            let n = fixed_part(
                &mut o,
                &KeyValueFullInformation {
                    title_index: 0,
                    type_: ty,
                    data_offset: at as u32,
                    data_length: len32(data.len()),
                    name_length: bytes(name.len()),
                },
            );
            units(&mut o, name);
            o.resize(at, 0);
            o.extend(data);
            n
        }
        vc::PARTIAL => {
            let n = fixed_part(
                &mut o,
                &KeyValuePartialInformation { title_index: 0, type_: ty, data_length: len32(data.len()) },
            );
            o.extend(data);
            n
        }
        vc::PARTIAL_ALIGN64 => {
            u32le(&mut o, ty);
            u32le(&mut o, len32(data.len()));
            o.extend(data);
            8
        }
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    Ok(Info { data: o, fixed })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn value_classes_match_the_native_bytes() {
        // r3 `buf-ntqueryvalue`, the value "sz" = "hello" (REG_SZ).
        let data: Vec<u8> = u("hello\0").iter().flat_map(|c| c.to_le_bytes()).collect();
        let basic = value(&u("sz"), 1, &data, vc::BASIC).unwrap();
        assert_eq!(hex(&basic.data), "00000000010000000400000073007a00");
        assert_eq!(basic.fit(12), (NtStatus::BUFFER_OVERFLOW, &basic.data[..12]));
        assert_eq!(basic.fit(8).0, NtStatus::BUFFER_TOO_SMALL);
        let full = value(&u("sz"), 1, &data, vc::FULL).unwrap();
        assert_eq!(hex(&full.data), "0000000001000000180000000c0000000400000073007a00680065006c006c006f000000");
        assert_eq!(full.fit(16).0, NtStatus::BUFFER_TOO_SMALL);
        assert_eq!(full.fit(20).0, NtStatus::BUFFER_OVERFLOW);
        let partial = value(&u("sz"), 1, &data, vc::PARTIAL).unwrap();
        assert_eq!(hex(&partial.data), "00000000010000000c000000680065006c006c006f000000");
        let a64 = value(&u("sz"), 1, &data, vc::PARTIAL_ALIGN64).unwrap();
        assert_eq!(hex(&a64.data), "010000000c000000680065006c006c006f000000");
        assert_eq!(a64.fit(12).0, NtStatus::BUFFER_OVERFLOW);
        // r4 `fullinfo`: the data offset for names of 0 to 5 units.
        for (n, off) in [(0, 24), (1, 24), (2, 24), (3, 32), (4, 32), (5, 32)] {
            let i = value(&vec![b'a' as u16; n], 4, &[0x44, 0x33, 0x22, 0x11], vc::FULL).unwrap();
            assert_eq!(u32::from_le_bytes(i.data[8..12].try_into().unwrap()), off, "{n}");
            assert_eq!(i.data.len(), off as usize + 4);
        }
        assert_eq!(value(&[], 1, &[], 5), Err(NtStatus::INVALID_PARAMETER));
    }

    #[test]
    fn key_classes_match_the_native_sizes() {
        let v = KeyView {
            name: u("buf"),
            last_write: 0,
            values: 4,
            max_value_name: 5,
            max_value_data: 12,
            ..Default::default()
        };
        // r3 `buf-ntquerykey`: basic 22, node 30, full 44, cached 40, flags 12.
        assert_eq!(key(&v, kc::BASIC).unwrap().data.len(), 22);
        let node = key(&v, kc::NODE).unwrap();
        assert_eq!(hex(&node.data[8..]), "00000000ffffffff0000000006000000620075006600");
        let full = key(&v, kc::FULL).unwrap();
        assert_eq!(hex(&full.data[8..]), "00000000ffffffff00000000000000000000000000000000040000000a0000000c000000");
        assert_eq!(full.fit(24).0, NtStatus::BUFFER_TOO_SMALL);
        let cached = key(&v, kc::CACHED).unwrap();
        assert_eq!(hex(&cached.data[8..]), "000000000000000000000000040000000a0000000c0000000600000000000000");
        assert_eq!(key(&v, kc::FLAGS).unwrap().data.len(), 12);
        assert_eq!(key(&v, 9), Err(NtStatus::INVALID_PARAMETER));
        // r4 `fullinfo-key`: the class offset of node information.
        for (n, off) in [(1usize, 28u32), (2, 28), (3, 32), (4, 32), (5, 36)] {
            let w = KeyView { name: vec![b'a' as u16; n], class: Some(vec![b'a' as u16; n]), ..Default::default() };
            let i = key(&w, kc::NODE).unwrap();
            assert_eq!(u32::from_le_bytes(i.data[12..16].try_into().unwrap()), off, "{n}");
            let f = key(&w, kc::FULL).unwrap();
            assert_eq!(u32::from_le_bytes(f.data[12..16].try_into().unwrap()), 44);
        }
    }
}
