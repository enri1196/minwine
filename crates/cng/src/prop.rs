//! The property identifiers (`BCRYPT_*` property names, the list
//! `m9_bcrypt_probe` asks every handle for) and how an answer is written
//! into the caller's buffer.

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
    Triple([u32; 3]),
    Pair([u32; 2]),
    Dwords(&'static [u32]),
    Curves(&'static [&'static str]),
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
            Answer::Handle(_) => 8,
            Answer::Triple(_) => 12,
            Answer::Pair(_) => 8,
            Answer::Dwords(d) => 4 * d.len() as u32,
            Answer::Curves(c) => 16 + 8 * c.len() as u32 + c.iter().map(|s| wide(s)).sum::<u32>(),
            Answer::Oids(o, outside) => {
                16 + 16 * (o.len() as u32 + outside) + o.iter().map(|b| b.len() as u32).sum::<u32>()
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
            Answer::Handle(h) => put(out, 0, &h.to_le_bytes()),
            Answer::Triple(t) => t.iter().enumerate().for_each(|(i, v)| put(out, 4 * i, &v.to_le_bytes())),
            Answer::Pair(p) => p.iter().enumerate().for_each(|(i, v)| put(out, 4 * i, &v.to_le_bytes())),
            Answer::Dwords(d) => d.iter().enumerate().for_each(|(i, v)| put(out, 4 * i, &v.to_le_bytes())),
            Answer::Curves(c) => {
                put(out, 0, &(c.len() as u32).to_le_bytes());
                put(out, 8, &(base + 16).to_le_bytes());
                let mut s = 16 + 8 * c.len();
                for (i, name) in c.iter().enumerate() {
                    put(out, 16 + 8 * i, &(base + s as u64).to_le_bytes());
                    s = put_wide(out, s, name);
                }
            }
            Answer::Oids(o, outside) => {
                let count = o.len() + outside as usize;
                put(out, 0, &(count as u32).to_le_bytes());
                put(out, 8, &(base + 16).to_le_bytes());
                let mut d = 16 + 16 * count;
                for (i, oid) in o.iter().enumerate() {
                    put(out, 16 + 16 * i, &(oid.len() as u32).to_le_bytes());
                    put(out, 24 + 16 * i, &(base + d as u64).to_le_bytes());
                    put(out, d, oid);
                    d += oid.len();
                }
                // An entry outside the buffer: length 0, NULL (D576 item 1).
            }
            Answer::Bytes(b) => put(out, 0, b),
        }
    }
}
