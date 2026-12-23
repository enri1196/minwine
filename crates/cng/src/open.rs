//! `BCryptOpenAlgorithmProvider`, `BCryptEnumAlgorithms` and
//! `BCryptEnumProviders` (D574 items 3 to 5, D589 items 3 and 6).

extern crate alloc;

use crate::class;
use crate::names::{self, Matched};
use crate::status::*;
use crate::tables::{self, ALGS, PROPS};
use nt_types::abi::Plain;
use nt_types::{Ptr, narrow};

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0xc, no_padding, plain)]
    /// `BCRYPT_ALGORITHM_IDENTIFIER` (mingw-w64's `bcrypt.h`): one entry of
    /// `BCryptEnumAlgorithms`' block, built as bytes (D688 rule 12);
    /// `name` points at the name in the same block.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AlgorithmIdentifier {
        pub name: Ptr = 0 | 0x0,
        pub class: u32 = 8 | 0x4,
        pub flags: u32 = 12 | 0x8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, x86 = 0x4, no_padding, plain)]
    /// `BCRYPT_PROVIDER_NAME` (mingw-w64's `bcrypt.h`): the entry of
    /// `BCryptEnumProviders`' block, built as bytes; `name` points at the
    /// name in the same block.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ProviderName {
        pub name: Ptr = 0 | 0x0,
    }
}

/// `BCryptOpenAlgorithmProvider`'s flags.
pub mod flags {
    /// `BCRYPT_PROV_DISPATCH`: refused for every algorithm (D574 item 5).
    pub const PROV_DISPATCH: u32 = 0x1;
    /// 4: refused on hashes with `STATUS_NOT_SUPPORTED`.
    pub const HASH_4: u32 = 0x4;
    /// `BCRYPT_ALG_HANDLE_HMAC_FLAG`.
    pub const HMAC: u32 = 0x8;
    /// `BCRYPT_HASH_REUSABLE_FLAG`.
    pub const REUSABLE: u32 = 0x20;
    /// 0x40 (`BCRYPT_MULTI_FLAG`): opens ciphers and hashes, as a plain open,
    /// but for [`super::NO_MULTI`].
    pub const MULTI: u32 = 0x40;
}

/// The hashes that refuse 0x40 with `STATUS_NOT_SUPPORTED` (`open-alg-CSHAKE128
/// f40=0xc00000bb` and the other three, D589 item 6): no property tells them
/// from SHAKE, which takes it.
pub const NO_MULTI: [&str; 4] = ["CSHAKE128", "CSHAKE256", "KMAC128", "KMAC256"];

/// The algorithm names in table order.
pub fn algorithm_names() -> [&'static str; ALGS.len()] {
    core::array::from_fn(|i| ALGS[i].name)
}

/// `BCryptOpenAlgorithmProvider`'s pointers: a NULL output or algorithm
/// name is `STATUS_INVALID_PARAMETER`, the output untouched.
pub fn open_args(out_null: bool, name_null: bool) -> Result<(), u32> {
    if out_null || name_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The algorithm a program names (D574 item 5): only the exact spelling
/// opens; a listed name in another case is `STATUS_NOT_SUPPORTED`, any other
/// `STATUS_NOT_FOUND`, the empty name `STATUS_INVALID_PARAMETER`.
pub fn find_algorithm(read: impl FnMut(usize) -> u16) -> Result<usize, u32> {
    match names::compare(&algorithm_names(), read) {
        Matched::Exact(i) => Ok(i),
        Matched::OtherCase(..) => Err(NOT_SUPPORTED),
        Matched::None => Err(NOT_FOUND),
        Matched::Empty => Err(INVALID_PARAMETER),
    }
}

/// Is the provider name acceptable? The empty name and `Microsoft Primitive
/// Provider` in any case are (NULL is too, before this is asked); any other
/// is `STATUS_NOT_FOUND`.
pub fn provider_ok(read: impl FnMut(usize) -> u16) -> bool {
    !matches!(names::compare(&[tables::PROVIDER], read), Matched::None)
}

/// Does `alg` open with `BCRYPT_ALG_HANDLE_HMAC_FLAG`? The hashes the run
/// opened that way have `hmac` records; AES-GMAC has none.
pub fn has_hmac(alg: usize) -> bool {
    PROPS.iter().any(|r| r.hmac && r.alg == alg)
}

/// `dwFlags` for `alg` (the `open` records): ciphers take
/// `BCRYPT_ALG_HANDLE_HMAC_FLAG` and 0x40, hashes also
/// `BCRYPT_HASH_REUSABLE_FLAG` (4 is `STATUS_NOT_SUPPORTED`, as are the HMAC
/// flag on a hash without `hmac` records and 0x40 on [`NO_MULTI`]), the
/// other classes none; anything else is `STATUS_INVALID_PARAMETER`.
pub fn check_flags(alg: usize, f: u32) -> Result<(), u32> {
    match ALGS[alg].class {
        class::CIPHER if f & !(flags::HMAC | flags::MULTI) == 0 => Ok(()),
        class::HASH if f & !(flags::HASH_4 | flags::HMAC | flags::REUSABLE | flags::MULTI) == 0 => {
            let no_multi = f & flags::MULTI != 0 && NO_MULTI.contains(&ALGS[alg].name);
            if f & flags::HASH_4 != 0 || (f & flags::HMAC != 0 && !has_hmac(alg)) || no_multi {
                Err(NOT_SUPPORTED)
            } else {
                Ok(())
            }
        }
        _ if f == 0 => Ok(()),
        _ => Err(INVALID_PARAMETER),
    }
}

// ------------------------------------------------------------ enumeration

/// The operation bits of 26100 (`BCRYPT_CIPHER_OPERATION` to the
/// key-encapsulation bit 0x80, D589 item 3); bit `i` lists class `i + 1`.
pub const OPERATIONS: u32 = 0xFF;

/// `BCryptEnumAlgorithms`' argument checks (D574 item 4): an unknown
/// operation bit, nonzero flags, a NULL count or list are
/// `STATUS_INVALID_PARAMETER` and nothing is written.
pub fn enum_check(mask: u32, flags: u32, count_null: bool, list_null: bool) -> Result<(), u32> {
    if mask & !OPERATIONS != 0 || flags != 0 || count_null || list_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The algorithms listed for `mask`, in table order (mask 0 lists all).
pub fn enumerated(mask: u32) -> impl Iterator<Item = usize> {
    (0..ALGS.len()).filter(move |&i| mask == 0 || mask >> (ALGS[i].class - 1) & 1 != 0)
}

fn wide_len(s: &str) -> usize {
    2 * (s.encode_utf16().count() + 1)
}

/// The size of the block for `mask`: the [`AlgorithmIdentifier`]s, then
/// the names in the same order (D574 item 3, `enum-mask*-layout`).
pub fn enum_size(mask: u32) -> usize {
    enumerated(mask).map(|i| AlgorithmIdentifier::SIZE + wide_len(ALGS[i].name)).sum()
}

/// Write the block for `mask` into `out` ([`enum_size`] bytes), which the
/// program sees at `base`; returns the count.
pub fn enum_write(mask: u32, base: u64, out: &mut [u8]) -> u32 {
    const ID: usize = AlgorithmIdentifier::SIZE;
    let n = enumerated(mask).count();
    let mut s = ID * n;
    for (k, i) in enumerated(mask).enumerate() {
        let a = ALGS[i];
        AlgorithmIdentifier { name: narrow(base + s as u64), class: a.class, flags: a.flags }
            .write_to(&mut out[ID * k..]);
        for u in a.name.encode_utf16().chain([0]) {
            out[s..s + 2].copy_from_slice(&u.to_le_bytes());
            s += 2;
        }
    }
    n as u32
}

/// [`enum_size`] with `extra` algorithms (name, class) after the table's
/// (Task 39, D645 item 8: those registered providers list), each with
/// flags 0.
pub fn enum_size_with(mask: u32, extra: &[(&[u16], u32)]) -> usize {
    enum_size(mask) + extra.iter().map(|(n, _)| AlgorithmIdentifier::SIZE + 2 * (n.len() + 1)).sum::<usize>()
}

/// [`enum_write`] with `extra`: each after the last of the table's
/// algorithms of its class, in `extra`'s order, flags 0 (D647 item 4:
/// router probe r4 `enumalg-registered-all … CHACHA20_POLY1305:0x1:0x0,
/// MinwineToyCipher:0x1:0x0,MinwineEnumCipher:0x1:0x0,SHA256:0x2:0x0…`).
/// The identifiers of all, then the names of all; the count.
pub fn enum_write_with(mask: u32, extra: &[(&[u16], u32)], base: u64, out: &mut [u8]) -> u32 {
    const ID: usize = AlgorithmIdentifier::SIZE;
    let order = enum_order(mask, extra);
    let total = order.len();
    let mut s = ID * total;
    for (k, (units, class, flags)) in order.iter().enumerate() {
        AlgorithmIdentifier { name: narrow(base + s as u64), class: *class, flags: *flags }
            .write_to(&mut out[ID * k..]);
        for &u in units.iter().chain(&[0]) {
            out[s..s + 2].copy_from_slice(&u.to_le_bytes());
            s += 2;
        }
    }
    total as u32
}

/// The entries [`enum_write_with`] lists, in order: (name, class, flags).
pub fn enum_order(mask: u32, extra: &[(&[u16], u32)]) -> alloc::vec::Vec<(alloc::vec::Vec<u16>, u32, u32)> {
    let table: alloc::vec::Vec<usize> = enumerated(mask).collect();
    let mut out = alloc::vec::Vec::new();
    let mut emitted: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
    for (k, &i) in table.iter().enumerate() {
        let a = ALGS[i];
        out.push((a.name.encode_utf16().collect(), a.class, a.flags));
        let last_of_class = table.get(k + 1).is_none_or(|&n| ALGS[n].class != a.class);
        if last_of_class && !emitted.contains(&a.class) {
            emitted.push(a.class);
            out.extend(extra.iter().filter(|(_, c)| *c == a.class).map(|(n, c)| (n.to_vec(), *c, 0)));
        }
    }
    out.extend(extra.iter().filter(|(_, c)| !emitted.contains(c)).map(|(n, c)| (n.to_vec(), *c, 0)));
    out
}

// ------------------------------------------------------------ providers

/// `BCryptEnumProviders`' algorithm (D574 item 4): compared
/// case-insensitively; an unknown one is `STATUS_NOT_FOUND` (with the count
/// 0 and the list NULL written), the empty one `STATUS_INVALID_PARAMETER`.
pub fn provider_algorithm(read: impl FnMut(usize) -> u16) -> Result<usize, u32> {
    match names::compare(&algorithm_names(), read) {
        Matched::Exact(i) | Matched::OtherCase(i, _) => Ok(i),
        Matched::None => Err(NOT_FOUND),
        Matched::Empty => Err(INVALID_PARAMETER),
    }
}

/// `BCryptEnumProviders`' other checks: a NULL algorithm, nonzero flags, a
/// NULL count or list are `STATUS_INVALID_PARAMETER`, nothing written.
pub fn providers_check(name_null: bool, flags: u32, count_null: bool, list_null: bool) -> Result<(), u32> {
    if name_null || flags != 0 || count_null || list_null { Err(INVALID_PARAMETER) } else { Ok(()) }
}

/// The size of `BCryptEnumProviders`' block: one [`ProviderName`], then
/// the name (66 bytes, `providers-lower-aes heapsize=66`).
pub fn providers_size() -> usize {
    ProviderName::SIZE + wide_len(tables::PROVIDER)
}

/// Write that block into `out`, seen at `base`; returns the count (1).
pub fn providers_write(base: u64, out: &mut [u8]) -> u32 {
    let mut s = ProviderName::SIZE;
    ProviderName { name: narrow(base + s as u64) }.write_to(out);
    for u in tables::PROVIDER.encode_utf16().chain([0]) {
        out[s..s + 2].copy_from_slice(&u.to_le_bytes());
        s += 2;
    }
    1
}
