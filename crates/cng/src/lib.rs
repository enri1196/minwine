//! bcrypt's provider and object model's pure logic (M9 Task 35, D568 to
//! D576, re-based on build 26100 by D588 and D589).
//!
//! `no_std`, no `unsafe` (the RustCrypto crates are its only dependencies,
//! D580, D586, D590, D609, D617, besides `nt-types` for `abi_struct!`, D688); [`asym`]'s RSA allocates through `alloc`,
//! which bcrypt.dll serves from its zeroizing process heap (D623, D624):
//! `guest-dlls/bcrypt`
//! reads the program's arguments out of guest memory, asks this crate what
//! Windows answers, and writes the answer back. The pieces:
//!
//! - [`tables`]: the Windows 11 24H2 (build 26100) algorithms, provider and
//!   property values, built at compile time from `docs/m9-cng-matrix.tsv`
//!   (D574 item 3, D576 item 1, D589 item 1);
//! - [`names`]: the string comparisons, reading a guest string unit by unit
//!   only as far as a comparison would;
//! - [`open`]: `BCryptOpenAlgorithmProvider`'s, `BCryptEnumAlgorithms`' and
//!   `BCryptEnumProviders`' rules and buffer layouts (D574 items 3 to 5);
//! - [`prop`]: the property identifiers and how each answer is written;
//! - [`state`]: an algorithm handle's state, `BCryptGetProperty`'s and
//!   `BCryptSetProperty`'s rules (D574 item 3, D576 items 2 and 3);
//! - [`pseudo`]: the pseudo-handles and the handle classification (D574
//!   items 6 and 7);
//! - [`curves`]: the elliptic curves an algorithm handle can name (D576
//!   item 2);
//! - [`random`]: `BCryptGenRandom`'s argument rules and request size (D574
//!   item 8, D576 item 5);
//! - [`fips`]: `BCryptGetFipsAlgorithmMode`'s answer (D572, D574 item 9);
//! - [`hash`], [`gmac`], [`xof`]: hash objects (M9 Task 36, D579 to D592):
//!   the states over the RustCrypto crates, their layout in an object
//!   buffer, and the argument rules of the hash exports;
//! - [`kdf`]: key derivation and KDF keys (M9 Task 36, D582, D585, D592,
//!   D593): the compositions, `BCryptBufferDesc`'s rules, PBKDF2's and
//!   DeriveKeyCapi's arguments, the KDF key layout and properties;
//! - [`asym`]: asymmetric keys, blobs, signatures, RSA encryption, secret
//!   agreement and `BCryptDeriveKey` (M9 Task 38, D616 to D621, D624);
//! - [`config`]: the CNG configuration in the prefix registry, its 20
//!   exports' rules, the resolution and the query blocks (M9 Task 39, D630
//!   to D637), tested against native run r1 of `m9_bcrypt_config_probe`;
//! - [`router`]: driving a registered provider's image through its
//!   `Get*Interface` tables (M9 Task 39 slice 3, D636, D641).
//!
//! Every answer is Windows' as native probe run r7 (GitHub run 46426602169,
//! Windows Server 2025, build 26100) shows it (D589), unless an item of D576
//! or D589 names a recorded difference or an inference.

#![no_std]

pub mod aead;
pub mod asym;
pub mod cipher;
pub mod config;
pub mod curves;
pub mod fips;
pub mod gmac;
pub mod hash;
pub mod kdf;
pub mod key;
pub mod names;
pub mod open;
pub mod prop;
pub mod pseudo;
pub mod random;
pub mod router;
pub mod state;
pub mod tables;
pub mod xof;

#[cfg(test)]
extern crate std;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod hash_tests;

#[cfg(test)]
mod kdf_tests;

#[cfg(test)]
mod cipher_tests;

#[cfg(test)]
mod aead_tests;

#[cfg(test)]
mod vectors;

#[cfg(test)]
mod asym_tests;

#[cfg(test)]
mod asym_r2_tests;

#[cfg(test)]
mod asym_r3_tests;

#[cfg(test)]
mod asym_case_r1_tests;

#[cfg(test)]
mod asym_r4_tests;

#[cfg(test)]
mod asym_curve_tests;

#[cfg(test)]
mod asym_ffc_tests;

#[cfg(test)]
#[rustfmt::skip]
mod asym_ffc_vectors;

#[cfg(test)]
#[rustfmt::skip]
mod asym_vectors;

#[cfg(test)]
mod asym_pq_tests;

#[cfg(test)]
mod asym_composite_tests;

#[cfg(test)]
mod asym_case_tests;

#[cfg(test)]
#[rustfmt::skip]
mod asym_pq_vectors;

#[cfg(test)]
mod config_tests;

#[cfg(test)]
mod router_tests;

#[cfg(test)]
mod router_case_tests;

/// The NTSTATUS values bcrypt answers.
pub mod status {
    pub const SUCCESS: u32 = 0;
    pub const UNSUCCESSFUL: u32 = 0xC000_0001;
    pub const NOT_IMPLEMENTED: u32 = 0xC000_0002;
    pub const ACCESS_VIOLATION: u32 = 0xC000_0005;
    pub const INVALID_HANDLE: u32 = 0xC000_0008;
    pub const INVALID_PARAMETER: u32 = 0xC000_000D;
    pub const NO_MEMORY: u32 = 0xC000_0017;
    pub const ACCESS_DENIED: u32 = 0xC000_0022;
    pub const OBJECT_NAME_COLLISION: u32 = 0xC000_0035;
    pub const DATA_ERROR: u32 = 0xC000_003E;
    pub const PRIVILEGE_NOT_HELD: u32 = 0xC000_0061;
    pub const BUFFER_TOO_SMALL: u32 = 0xC000_0023;
    pub const NOT_SUPPORTED: u32 = 0xC000_00BB;
    pub const INVALID_BUFFER_SIZE: u32 = 0xC000_0206;
    pub const INTERNAL_ERROR: u32 = 0xC000_00E5;
    pub const REQUEST_OUT_OF_SEQUENCE: u32 = 0xC000_042A;
    pub const NOT_FOUND: u32 = 0xC000_0225;
}

/// The algorithm classes (`BCRYPT_*_INTERFACE`), as `dwClass` reports them.
pub mod class {
    pub const CIPHER: u32 = 1;
    pub const HASH: u32 = 2;
    pub const ASYMMETRIC_ENCRYPTION: u32 = 3;
    pub const SECRET_AGREEMENT: u32 = 4;
    pub const SIGNATURE: u32 = 5;
    pub const RNG: u32 = 6;
    pub const KEY_DERIVATION: u32 = 7;
    /// ML-KEM and Composite-ML-KEM (build 26100, D588 item 1).
    pub const KEY_ENCAPSULATION: u32 = 8;
}

/// The first 32-bit field of every bcrypt object (D569 item 2, D576 item 4):
/// minwine's own values, since Windows' layout is undocumented. Closing an
/// object clears its tag before anything else.
pub mod tag {
    /// An algorithm provider handle.
    pub const ALGORITHM: u32 = u32::from_le_bytes(*b"cALG");
    /// A hash object (Task 36).
    pub const HASH: u32 = u32::from_le_bytes(*b"cHSH");
    /// A key object (Tasks 37 and 38).
    pub const KEY: u32 = u32::from_le_bytes(*b"cKEY");
    /// A secret object (Task 38).
    pub const SECRET: u32 = u32::from_le_bytes(*b"cSEC");
    /// The static provider object a pseudo-handle's `ProviderHandle` names.
    pub const PROVIDER: u32 = u32::from_le_bytes(*b"cPRV");
    /// A wrapper of a third-party provider's object (Task 39, D641 item 3).
    pub const ROUTED: u32 = u32::from_le_bytes(*b"cRTE");
    /// The forwarder a routed object leaves in a caller's object buffer
    /// (Task 39, D645 item 3).
    pub const ROUTED_REF: u32 = u32::from_le_bytes(*b"cRTF");
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// The first two words of every bcrypt object (D569 item 2, D576 item
    /// 4): the algorithm object, the 48-byte header of hash, KDF-key,
    /// cipher-key, asymmetric-key and secret objects ([`hash::field`]), the
    /// router's wrapper and the forwarder it leaves in a caller's buffer
    /// ([`router::wrapper`], [`router::forwarder`]). bcrypt.dll's `tag_at`
    /// reads `tag` of whatever handle a program passes, through this struct,
    /// before it knows which object it is.
    ///
    /// `word1` is the object's second word, named for its place rather than
    /// its meaning, because the tag decides the meaning: the algorithm's
    /// [`tables::ALGS`] index in an [`AlgorithmObject`], the object kind
    /// ([`hash::object_kind`]) in a hash/key/secret header, the
    /// [`router::Kind`] in a wrapper, and padding in a forwarder. Every object
    /// struct starts with an `ObjectHead`, so the tag sits at 0 in all of
    /// them.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectHead {
        /// A [`tag`] value: written last and cleared first.
        pub tag: u32 = 0,
        pub word1: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// An algorithm object in the process heap, the algorithm handle (D576
    /// item 4): one aligned word per field, so a racing `BCryptSetProperty`
    /// is seen whole. bcrypt.dll reaches each field through its address
    /// with atomics; the tag is written last and cleared first. Its 32
    /// bytes are what the heap shows a program.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AlgorithmObject {
        /// `tag` is [`tag::ALGORITHM`]; `word1` the [`tables::ALGS`] index.
        pub head: ObjectHead = 0,
        pub flags: u32 = 8,
        pub mode: u32 = 12,
        pub message_block: u32 = 16,
        pub effective_key: u32 = 20,
        pub curve: u64 = 24,
    }
}

// The objects not yet typed start with an `ObjectHead` too: their tag and
// second word sit where its fields do.
const _: () = {
    use core::mem::offset_of;
    let (tag, word1) = (offset_of!(ObjectHead, tag) as u64, offset_of!(ObjectHead, word1) as u64);
    assert!(hash::field::TAG == tag && hash::field::KIND == word1);
    assert!(router::wrapper::TAG == tag && router::wrapper::KIND == word1);
    assert!(router::forwarder::TAG == tag);
};
