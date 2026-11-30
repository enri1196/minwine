//! The frozen 26100 matrix's tables (D574 item 3, D589 item 1), as
//! `build.rs` writes them from `docs/m9-cng-matrix.tsv` (D576 item 1).

use crate::prop::Prop;

/// One algorithm of `BCryptEnumAlgorithms(0)`, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alg {
    /// The name exactly as Windows spells it.
    pub name: &'static str,
    /// `BCRYPT_ALGORITHM_IDENTIFIER.dwClass` ([`crate::class`]).
    pub class: u32,
    /// `BCRYPT_ALGORITHM_IDENTIFIER.dwFlags`.
    pub flags: u32,
}

/// A property value as the matrix records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Dword(u32),
    /// A NUL-terminated UTF-16 string, padded with zeros to the row's size.
    Str(&'static str),
    /// The handle itself (`ProviderHandle`).
    Handle,
    Triple([u32; 3]),
    Pair([u32; 2]),
    Dwords(&'static [u32]),
    /// `BCRYPT_ECC_CURVE_NAMES`: the names, after the array of pointers.
    Curves(&'static [&'static str]),
    /// `BCRYPT_OID_LIST`: the OIDs whose bytes are in the buffer, then this
    /// many entries outside it (D576 item 1).
    Oids(&'static [&'static [u8]], u32),
    /// `ECCParameters`: its length and FNV-1a hash ([`crate::curves`]).
    Ecc(u32, u64),
}

/// One `prop` record of a plain (`hmac: false`) or HMAC open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub hmac: bool,
    pub alg: usize,
    pub prop: Prop,
    pub size: u32,
    /// The size a buffer one byte short reports: `size`, except where the
    /// record says otherwise (`short=`, D589 item 1).
    pub short: u32,
    pub value: Value,
}

/// One `prop-status` record: the properties an algorithm refuses, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub hmac: bool,
    pub alg: usize,
    pub status: u32,
    pub props: &'static [Prop],
    /// What the refusal leaves in `*pcbResult`: untouched (`None`), or the
    /// size written (0 on the post-quantum algorithms, D589 item 4).
    pub wrote: Option<u32>,
}

include!(concat!(env!("OUT_DIR"), "/tables.rs"));

/// The index of the algorithm named exactly `name`.
pub fn alg_index(name: &str) -> Option<usize> {
    ALGS.iter().position(|a| a.name == name)
}

/// The `prop` record of `alg`'s property `prop`, for a plain or HMAC open.
pub fn row(hmac: bool, alg: usize, prop: Prop) -> Option<&'static Row> {
    PROPS.iter().find(|r| r.hmac == hmac && r.alg == alg && r.prop == prop)
}

/// The status `alg` refuses property `prop` with, if a record says so.
pub fn refusal(hmac: bool, alg: usize, prop: Prop) -> Option<u32> {
    REFUSED.iter().find(|r| r.hmac == hmac && r.alg == alg && r.props.contains(&prop)).map(|r| r.status)
}

/// Does `alg` write 0 to `*pcbResult` before its argument checks (the
/// post-quantum algorithms, D589 item 4)? Its `prop-status` records say so.
pub fn writes_zero_size(alg: usize) -> bool {
    REFUSED.iter().any(|r| r.alg == alg && r.wrote == Some(0))
}
