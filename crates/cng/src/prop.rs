//! The property identifiers (`BCRYPT_*` property names, the list
//! `m9_bcrypt_probe` asks every handle for) and how an answer is written
//! into the caller's buffer.

use nt_types::abi::Plain;
use nt_types::{Ptr, narrow};

/// A property name `BCryptGetProperty` and `BCryptSetProperty` know. Names
/// compare exactly (D574 item 3, `props-neg-name-*`): another case or a
/// trailing space is an unknown property.
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    ObjectLength,
    AlgorithmName,
    ProviderHandle,
    BlockLength,
    HashDigestLength,
    HashBlockLength,
    KeyLengths,
    KeyLength,
    KeyObjectLength,
    KeyStrength,
    BlockSizeList,
    ChainingMode,
    AuthTagLength,
    EffectiveKeyLength,
    DHParameters,
    DSAParameters,
    ECCCurveName,
    ECCParameters,
    ECCCurveNameList,
    MessageBlockLength,
    PaddingSchemes,
    SignatureLength,
    PublicKeyLength,
    MultiObjectLength,
    IsKeyedHash,
    IsReusableHash,
    PrimitiveType,
    HashOIDList,
    IV,
    HkdfHashAlgorithm,
    HkdfSaltAndFinalize,
    HkdfPrkAndFinalize,
    FunctionNameString,
    CustomizationString,
    IsIfxTpmWeakKey,
    PCP_PLATFORM_TYPE,
    PCP_PROVIDER_VERSION,
    SecretAgreementParam,
    /// Documented by "Cryptography Primitive Property Identifiers"; asked
    /// from run r7 on (D588 item 4, D589 item 2).
    ParameterSetName,
    KEMSharedSecretLength,
    KEMCiphertextLength,
}

impl Prop {
    /// Every property, in the probe's order.
    pub const ALL: [Prop; 41] = [
        Prop::ObjectLength,
        Prop::AlgorithmName,
        Prop::ProviderHandle,
        Prop::BlockLength,
        Prop::HashDigestLength,
        Prop::HashBlockLength,
        Prop::KeyLengths,
        Prop::KeyLength,
        Prop::KeyObjectLength,
        Prop::KeyStrength,
        Prop::BlockSizeList,
        Prop::ChainingMode,
        Prop::AuthTagLength,
        Prop::EffectiveKeyLength,
        Prop::DHParameters,
        Prop::DSAParameters,
        Prop::ECCCurveName,
        Prop::ECCParameters,
        Prop::ECCCurveNameList,
        Prop::MessageBlockLength,
        Prop::PaddingSchemes,
        Prop::SignatureLength,
        Prop::PublicKeyLength,
        Prop::MultiObjectLength,
        Prop::IsKeyedHash,
        Prop::IsReusableHash,
        Prop::PrimitiveType,
        Prop::HashOIDList,
        Prop::IV,
        Prop::HkdfHashAlgorithm,
        Prop::HkdfSaltAndFinalize,
        Prop::HkdfPrkAndFinalize,
        Prop::FunctionNameString,
        Prop::CustomizationString,
        Prop::IsIfxTpmWeakKey,
        Prop::PCP_PLATFORM_TYPE,
        Prop::PCP_PROVIDER_VERSION,
        Prop::SecretAgreementParam,
        Prop::ParameterSetName,
        Prop::KEMSharedSecretLength,
        Prop::KEMCiphertextLength,
    ];

    /// The name a program passes.
    pub fn name(self) -> &'static str {
        match self {
            Prop::ObjectLength => "ObjectLength",
            Prop::AlgorithmName => "AlgorithmName",
            Prop::ProviderHandle => "ProviderHandle",
            Prop::BlockLength => "BlockLength",
            Prop::HashDigestLength => "HashDigestLength",
            Prop::HashBlockLength => "HashBlockLength",
            Prop::KeyLengths => "KeyLengths",
            Prop::KeyLength => "KeyLength",
            Prop::KeyObjectLength => "KeyObjectLength",
            Prop::KeyStrength => "KeyStrength",
            Prop::BlockSizeList => "BlockSizeList",
            Prop::ChainingMode => "ChainingMode",
            Prop::AuthTagLength => "AuthTagLength",
            Prop::EffectiveKeyLength => "EffectiveKeyLength",
            Prop::DHParameters => "DHParameters",
            Prop::DSAParameters => "DSAParameters",
            Prop::ECCCurveName => "ECCCurveName",
            Prop::ECCParameters => "ECCParameters",
            Prop::ECCCurveNameList => "ECCCurveNameList",
            Prop::MessageBlockLength => "MessageBlockLength",
            Prop::PaddingSchemes => "PaddingSchemes",
            Prop::SignatureLength => "SignatureLength",
            Prop::PublicKeyLength => "PublicKeyLength",
            Prop::MultiObjectLength => "MultiObjectLength",
            Prop::IsKeyedHash => "IsKeyedHash",
            Prop::IsReusableHash => "IsReusableHash",
            Prop::PrimitiveType => "PrimitiveType",
            Prop::HashOIDList => "HashOIDList",
            Prop::IV => "IV",
            Prop::HkdfHashAlgorithm => "HkdfHashAlgorithm",
            Prop::HkdfSaltAndFinalize => "HkdfSaltAndFinalize",
            Prop::HkdfPrkAndFinalize => "HkdfPrkAndFinalize",
            Prop::FunctionNameString => "FunctionNameString",
            Prop::CustomizationString => "CustomizationString",
            Prop::IsIfxTpmWeakKey => "IsIfxTpmWeakKey",
            Prop::PCP_PLATFORM_TYPE => "PCP_PLATFORM_TYPE",
            Prop::PCP_PROVIDER_VERSION => "PCP_PROVIDER_VERSION",
            Prop::SecretAgreementParam => "SecretAgreementParam",
            Prop::ParameterSetName => "ParameterSetName",
            Prop::KEMSharedSecretLength => "KEMSharedSecretLength",
            Prop::KEMCiphertextLength => "KEMCiphertextLength",
        }
    }

    /// The property named `name` exactly.
    pub fn from_name(name: &str) -> Option<Prop> {
        Prop::ALL.iter().copied().find(|p| p.name() == name)
    }
}

nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `BCRYPT_KEY_LENGTHS_STRUCT` (mingw-w64's `bcrypt.h`), also
    /// `BCRYPT_AUTH_TAG_LENGTHS_STRUCT`: an [`Answer::Triple`]. Built as
    /// bytes (D688 rule 12); bcrypt.dll copies them to the program.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KeyLengthsStruct {
        pub min_length: u32 = 0,
        pub max_length: u32 = 4,
        pub increment: u32 = 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `BCRYPT_MULTI_OBJECT_LENGTH_STRUCT` (mingw-w64's `bcrypt.h`): an
    /// [`Answer::Pair`], built as bytes.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MultiObjectLengthStruct {
        pub cb_per_object: u32 = 0,
        pub cb_per_element: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `BCRYPT_ECC_CURVE_NAMES` (mingw-w64's `bcrypt.h`): the head of an
    /// [`Answer::Curves`] block, built as bytes. `names` points into the
    /// same block, at the array of name pointers right after this head
    /// (D574 item 3, `arr-off:16`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EccCurveNames {
        pub count: u32 = 0 | 0x0,
        pub names: Ptr = 8 | 0x4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `BCRYPT_OID_LIST` (mingw-w64's `bcrypt.h`): the head of an
    /// [`Answer::Oids`] block, built as bytes; `oids` points at the array
    /// of [`Oid`]s right after it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct OidList {
        pub count: u32 = 0 | 0x0,
        pub oids: Ptr = 8 | 0x4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `BCRYPT_OID` (mingw-w64's `bcrypt.h`): one entry of an [`OidList`],
    /// its bytes in the same block.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Oid {
        pub cb_oid: u32 = 0 | 0x0,
        pub pb_oid: Ptr = 8 | 0x4,
    }
}

/// An answer of `BCryptGetProperty`: its size, and the bytes written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Dword(u32),
    /// A string padded with zeros to `size` bytes.
    Str(&'static str, u32),
    /// A curve name in the caller's spelling: unit `i` of the name with its
    /// ASCII case flipped where bit `i` of the mask is set (D576 item 2).
    Spelled(&'static str, u32),
    /// A handle value.
    Handle(u64),
    /// A [`KeyLengthsStruct`]: minimum, maximum, increment.
    Triple([u32; 3]),
    /// A [`MultiObjectLengthStruct`]: per object, per element.
    Pair([u32; 2]),
    Dwords(&'static [u32]),
    /// An [`EccCurveNames`] block.
    Curves(&'static [&'static str]),
    /// An [`OidList`] block.
    Oids(&'static [&'static [u8]], u32),
    Bytes(&'static [u8]),
}

fn put(out: &mut [u8], at: usize, b: &[u8]) {
    out[at..at + b.len()].copy_from_slice(b);
}

fn put_wide(out: &mut [u8], at: usize, s: &str) -> usize {
    let mut o = at;
    for u in s.encode_utf16().chain([0]) {
        put(out, o, &u.to_le_bytes());
        o += 2;
    }
    o
}

/// `c` with its ASCII case flipped.
pub fn flip(c: u16) -> u16 {
    match c {
        0x41..=0x5A | 0x61..=0x7A => c ^ 0x20,
        _ => c,
    }
}

impl Answer {
    /// `*pcbResult`.
    pub fn size(&self) -> u32 {
        let wide = |s: &str| 2 * (s.encode_utf16().count() as u32 + 1);
        match *self {
            Answer::Dword(_) => 4,
            Answer::Str(_, n) => n,
            Answer::Spelled(s, _) => wide(s),
            Answer::Handle(_) => Ptr::SIZE as u32,
            Answer::Triple(_) => KeyLengthsStruct::SIZE as u32,
            Answer::Pair(_) => MultiObjectLengthStruct::SIZE as u32,
            Answer::Dwords(d) => 4 * d.len() as u32,
            Answer::Curves(c) => {
                (EccCurveNames::SIZE + Ptr::SIZE * c.len()) as u32 + c.iter().map(|s| wide(s)).sum::<u32>()
            }
            Answer::Oids(o, outside) => {
                (OidList::SIZE + Oid::SIZE * (o.len() + outside as usize)) as u32
                    + o.iter().map(|b| b.len() as u32).sum::<u32>()
            }
            Answer::Bytes(b) => b.len() as u32,
        }
    }

    /// Write the answer into `out` (at least [`size`](Self::size) bytes),
    /// which the program sees at guest address `base`: the curve and OID
    /// lists hold pointers into their own buffer (D574 item 3's layout,
    /// `arr-off:16`).
    pub fn write(&self, base: u64, out: &mut [u8]) {
        let n = self.size() as usize;
        out[..n].fill(0);
        match *self {
            Answer::Dword(v) => put(out, 0, &v.to_le_bytes()),
            Answer::Str(s, _) => {
                put_wide(out, 0, s);
            }
            Answer::Spelled(s, mask) => {
                let mut o = 0;
                for (i, u) in s.encode_utf16().enumerate() {
                    let u = if i < 32 && mask >> i & 1 != 0 { flip(u) } else { u };
                    put(out, o, &u.to_le_bytes());
                    o += 2;
                }
            }
            Answer::Handle(h) => put(out, 0, &narrow(h).to_le_bytes()),
            Answer::Triple([min_length, max_length, increment]) => {
                KeyLengthsStruct { min_length, max_length, increment }.write_to(out)
            }
            Answer::Pair([cb_per_object, cb_per_element]) => {
                MultiObjectLengthStruct { cb_per_object, cb_per_element }.write_to(out)
            }
            Answer::Dwords(d) => d.iter().enumerate().for_each(|(i, v)| put(out, 4 * i, &v.to_le_bytes())),
            Answer::Curves(c) => {
                // The head, the name pointers after it, then the names.
                let array = EccCurveNames::SIZE;
                EccCurveNames { count: c.len() as u32, names: narrow(base + array as u64) }.write_to(out);
                let mut s = array + Ptr::SIZE * c.len();
                for (i, name) in c.iter().enumerate() {
                    narrow(base + s as u64).write_to(&mut out[array + Ptr::SIZE * i..]);
                    s = put_wide(out, s, name);
                }
            }
            Answer::Oids(o, outside) => {
                // The head, the entries after it, then the OIDs' bytes.
                let count = o.len() + outside as usize;
                let array = OidList::SIZE;
                OidList { count: count as u32, oids: narrow(base + array as u64) }.write_to(out);
                let mut d = array + Oid::SIZE * count;
                for (i, oid) in o.iter().enumerate() {
                    Oid { cb_oid: oid.len() as u32, pb_oid: narrow(base + d as u64) }
                        .write_to(&mut out[array + Oid::SIZE * i..]);
                    put(out, d, oid);
                    d += oid.len();
                }
                // An entry outside the buffer: length 0, NULL (D576 item 1).
            }
            Answer::Bytes(b) => put(out, 0, b),
        }
    }
}
