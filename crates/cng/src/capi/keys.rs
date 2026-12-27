//! The CryptoAPI's session keys (M11, D1309): the algorithms each Microsoft
//! provider has with their key lengths, `CryptGenKey` and `CryptDeriveKey`'s
//! rules, salts, the key parameters and the ciphers' state. RSA keys are
//! [`super::blob`]s that bcrypt.dll works with.
//!
//! The lengths, flags and defaults are Learn's (`CryptGenKey`, "Salt Value
//! Functionality", `CryptDeriveKey`, `CryptSetKeyParam`); what Learn leaves
//! open is said to be inferred where it is decided.

use super::*;
use crate::cipher::{self, BlockCipher, Cipher, Rc4};
use crate::state;

pub use crate::cipher::Dir;

pub const CALG_DES: u32 = 0x6601;
pub const CALG_RC2: u32 = 0x6602;
pub const CALG_3DES: u32 = 0x6603;
pub const CALG_3DES_112: u32 = 0x6609;
pub const CALG_AES_128: u32 = 0x660E;
pub const CALG_AES_192: u32 = 0x660F;
pub const CALG_AES_256: u32 = 0x6610;
pub const CALG_RC4: u32 = 0x6801;
pub const CALG_RSA_SIGN: u32 = 0x2400;
pub const CALG_RSA_KEYX: u32 = 0xA400;

pub const CRYPT_EXPORTABLE: u32 = 1;
pub const CRYPT_USER_PROTECTED: u32 = 2;
pub const CRYPT_CREATE_SALT: u32 = 4;
pub const CRYPT_UPDATE_KEY: u32 = 8;
pub const CRYPT_NO_SALT: u32 = 0x10;
pub const CRYPT_PREGEN: u32 = 0x40;
pub const CRYPT_ARCHIVABLE: u32 = 0x4000;
pub const CRYPT_FORCE_KEY_PROTECTION_HIGH: u32 = 0x8000;
/// The flags of `CryptGenKey` and `CryptDeriveKey` (the low 16 bits).
pub const KEY_FLAGS: u32 = CRYPT_EXPORTABLE
    | CRYPT_USER_PROTECTED
    | CRYPT_CREATE_SALT
    | CRYPT_UPDATE_KEY
    | CRYPT_NO_SALT
    | CRYPT_PREGEN
    | CRYPT_ARCHIVABLE
    | CRYPT_FORCE_KEY_PROTECTION_HIGH;

pub const KP_IV: u32 = 1;
pub const KP_SALT: u32 = 2;
pub const KP_PADDING: u32 = 3;
pub const KP_MODE: u32 = 4;
pub const KP_MODE_BITS: u32 = 5;
pub const KP_PERMISSIONS: u32 = 6;
pub const KP_ALGID: u32 = 7;
pub const KP_BLOCKLEN: u32 = 8;
pub const KP_KEYLEN: u32 = 9;
pub const KP_SALT_EX: u32 = 10;
pub const KP_EFFECTIVE_KEYLEN: u32 = 19;

pub const PKCS5_PADDING: u32 = 1;
pub const CRYPT_MODE_CBC: u32 = 1;
pub const CRYPT_MODE_ECB: u32 = 2;
pub const CRYPT_MODE_CFB: u32 = 4;

pub const PERM_ENCRYPT: u32 = 1;
pub const PERM_DECRYPT: u32 = 2;
pub const PERM_EXPORT: u32 = 4;
pub const PERM_MAC: u32 = 0x20;
/// Every permission but `CRYPT_EXPORT` (read, write, MAC, export and import
/// of other keys): a new key's (inferred).
pub const PERM_ALL: u32 = 0xFB;

/// The longest session key kept: RC2's 1024 bits, and an HMAC key imported
/// with `CRYPT_IPSEC_HMAC_KEY` (longer ones are `limit capi-long-hmac-key`).
pub const MAX_KEY: usize = 1024;
/// The longest salt: a 40-bit key's 11 bytes make 128 bits with it.
pub const MAX_SALT: usize = 16;
/// The salt of a 40-bit key (Learn, "Salt Value Functionality").
const SALT_40: usize = 11;
/// The largest block.
pub const MAX_BLOCK: usize = 16;

const fn info(alg: u32, d: [u32; 3], name: &'static str, long: &'static str) -> AlgInfo {
    AlgInfo { alg, bits: d[0], min: d[1], max: d[2], protocols: 0, name, long }
}

/// A hash: one length, and with `signing` `CRYPT_FLAG_SIGNING`.
const fn hash(alg: u32, bits: u32, signing: bool, name: &'static str, long: &'static str) -> AlgInfo {
    let protocols = if signing { CRYPT_FLAG_SIGNING } else { 0 };
    AlgInfo { protocols, ..info(alg, [bits; 3], name, long) }
}

/// An RSA algorithm, `CRYPT_FLAG_SIGNING | CRYPT_FLAG_IPSEC`.
const fn public(alg: u32, d: [u32; 3], name: &'static str, long: &'static str) -> AlgInfo {
    AlgInfo { protocols: CRYPT_FLAG_SIGNING | CRYPT_FLAG_IPSEC, ..info(alg, d, name, long) }
}

/// `PROV_ENUMALGS_EX`'s `dwProtocols`.
const CRYPT_FLAG_SIGNING: u32 = 0x20;
const CRYPT_FLAG_IPSEC: u32 = 0x10;

// The algorithms of the providers: the order, lengths, names and protocols
// are those the four providers of Windows Server 2025 list (native run
// 51923981536, `m11_waves_token_probe`, section `providers`). `CALG_MAC` is
// listed too, though no hash of it can be made here (`limit
// crypt-hash-algs`).
const RC2_LONG: &str = "RSA Data Security's RC2";
const RC4_LONG: &str = "RSA Data Security's RC4";
const DES: AlgInfo = info(CALG_DES, [56; 3], "DES", "Data Encryption Standard (DES)");
const TDES_112: AlgInfo = info(CALG_3DES_112, [112; 3], "3DES TWO KEY", "Two Key Triple DES");
const TDES: AlgInfo = info(CALG_3DES, [168; 3], "3DES", "Three Key Triple DES");
const SHA1: AlgInfo = hash(CALG_SHA1, 160, true, "SHA-1", "Secure Hash Algorithm (SHA-1)");
const MD2: AlgInfo = hash(CALG_MD2, 128, true, "MD2", "Message Digest 2 (MD2)");
const MD4: AlgInfo = hash(CALG_MD4, 128, true, "MD4", "Message Digest 4 (MD4)");
const MD5: AlgInfo = hash(CALG_MD5, 128, true, "MD5", "Message Digest 5 (MD5)");
const SHAMD5: AlgInfo = hash(CALG_SSL3_SHAMD5, 288, false, "SSL3 SHAMD5", "SSL3 SHAMD5");
const MAC: AlgInfo = hash(CALG_MAC, 0, false, "MAC", "Message Authentication Code");
const HMAC: AlgInfo = hash(CALG_HMAC, 0, false, "HMAC", "Hugo's MAC (HMAC)");
const SIGN: &str = "RSA Signature";
const KEYX: &str = "RSA Key Exchange";

const BASE: [AlgInfo; 12] = [
    info(CALG_RC2, [40, 40, 56], "RC2", RC2_LONG),
    info(CALG_RC4, [40, 40, 56], "RC4", RC4_LONG),
    DES,
    SHA1,
    MD2,
    MD4,
    MD5,
    SHAMD5,
    MAC,
    public(CALG_RSA_SIGN, [512, 384, 16384], "RSA_SIGN", SIGN),
    public(CALG_RSA_KEYX, [512, 384, 1024], "RSA_KEYX", KEYX),
    HMAC,
];
const RC2_128: AlgInfo = info(CALG_RC2, [128, 40, 128], "RC2", RC2_LONG);
const RC4_128: AlgInfo = info(CALG_RC4, [128, 40, 128], "RC4", RC4_LONG);
const RSA_SIGN: AlgInfo = public(CALG_RSA_SIGN, [1024, 384, 16384], "RSA_SIGN", SIGN);
const RSA_KEYX: AlgInfo = public(CALG_RSA_KEYX, [1024, 384, 16384], "RSA_KEYX", KEYX);
/// The Enhanced and the Strong provider.
const STRONG: [AlgInfo; 14] =
    [RC2_128, RC4_128, DES, TDES_112, TDES, SHA1, MD2, MD4, MD5, SHAMD5, MAC, RSA_SIGN, RSA_KEYX, HMAC];
const AES: [AlgInfo; 20] = [
    RC2_128,
    RC4_128,
    DES,
    TDES_112,
    TDES,
    SHA1,
    hash(CALG_SHA_256, 256, true, "SHA-256", "Secure Hash Algorithm 256 (SHA-256)"),
    hash(CALG_SHA_384, 384, true, "SHA-384", "Secure Hash Algorithm 384 (SHA-384)"),
    hash(CALG_SHA_512, 512, true, "SHA-512", "Secure Hash Algorithm 512 (SHA-512)"),
    MD2,
    MD4,
    MD5,
    SHAMD5,
    MAC,
    RSA_SIGN,
    RSA_KEYX,
    HMAC,
    info(CALG_AES_128, [128; 3], "AES 128", "Advanced Encryption Standard 128-bit"),
    info(CALG_AES_192, [192; 3], "AES 192", "Advanced Encryption Standard 192-bit"),
    info(CALG_AES_256, [256; 3], "AES 256", "Advanced Encryption Standard 256-bit"),
];

/// The index of the Base provider in the providers' table.
const BASE_PROVIDER: usize = 0;
/// The index of the Strong provider.
const STRONG_PROVIDER: usize = 2;
/// The index of the AES provider.
const AES_PROVIDER: usize = 3;

/// Algorithm `at` of provider `provider` (an index into [`PROVIDERS`]).
pub fn provider_algs(provider: usize, at: usize) -> Option<AlgInfo> {
    let list: &[AlgInfo] = match provider {
        BASE_PROVIDER => &BASE,
        AES_PROVIDER => &AES,
        _ => &STRONG,
    };
    list.get(at).copied()
}

fn find(provider: usize, alg: u32) -> Option<AlgInfo> {
    (0..).map_while(|i| provider_algs(provider, i)).find(|a| a.alg == alg)
}

/// Is `alg` a cipher (a session key's algorithm)?
pub const fn is_cipher(alg: u32) -> bool {
    matches!(
        alg,
        CALG_DES | CALG_RC2 | CALG_3DES | CALG_3DES_112 | CALG_AES_128 | CALG_AES_192 | CALG_AES_256 | CALG_RC4
    )
}

/// The block length of a cipher, 0 for RC4.
pub const fn block_len(alg: u32) -> usize {
    match alg {
        CALG_AES_128 | CALG_AES_192 | CALG_AES_256 => 16,
        CALG_RC4 => 0,
        _ => 8,
    }
}

/// The bytes a new session key of `alg` has on `provider` when the call asks
/// for `bits` (0: the default): `NTE_BAD_ALGID` for an algorithm the
/// provider does not have, `NTE_BAD_FLAGS` for a length it does not take
/// (inferred from RSA's, [`rsa_bits`]). The DES family's keys have 8, 16 or 24
/// bytes with their parity bits, and take their length with or without them.
pub fn key_bytes(provider: usize, alg: u32, bits: u32) -> Result<usize, u32> {
    let a = find(provider, alg).filter(|_| is_cipher(alg)).ok_or(NTE_BAD_ALGID)?;
    let with_parity = match alg {
        CALG_DES => 64,
        CALG_3DES_112 => 128,
        CALG_3DES => 192,
        _ => 0,
    };
    if with_parity != 0 {
        let ok = bits == 0 || bits == a.bits || bits == with_parity;
        return if ok { Ok(with_parity as usize / 8) } else { Err(NTE_BAD_FLAGS) };
    }
    let bits = if bits == 0 { a.bits } else { bits };
    if !(a.min..=a.max).contains(&bits) || !bits.is_multiple_of(8) {
        return Err(NTE_BAD_FLAGS);
    }
    Ok(bits as usize / 8)
}

/// The length of `n` bytes once they are padded to blocks of `block` (0 for
/// RC4, which has none): at least one byte is added. `ERROR_INTERNAL_ERROR`
/// when it is no `DWORD` (native run 52106714478, D1417).
pub fn padded_len(n: u32, block: u32) -> Result<u32, u32> {
    if block == 0 {
        return Ok(n);
    }
    (n / block).checked_add(1).and_then(|blocks| blocks.checked_mul(block)).ok_or(ERROR_INTERNAL_ERROR)
}

/// The modulus bits of a new RSA key of `alg` on `provider` when the call
/// asks for `bits` (0: the default): from the least to the most that
/// `PP_ENUMALGS_EX` lists, in steps of 8. Any other is `NTE_BAD_FLAGS` (native
/// run 51923981536, `provider-keys`: 256 and 376 bits, while 384, 392, 512
/// and 520 are made; the most is inferred).
pub fn rsa_bits(provider: usize, alg: u32, bits: u32) -> Result<u32, u32> {
    let a = find(provider, alg).ok_or(NTE_BAD_ALGID)?;
    let bits = if bits == 0 { a.bits } else { bits };
    if (a.min..=a.max).contains(&bits) && bits.is_multiple_of(8) { Ok(bits) } else { Err(NTE_BAD_FLAGS) }
}

/// The flags of `CryptGenKey`, `CryptDeriveKey` and `CryptImportKey` other
/// than the length: `NTE_BAD_FLAGS` for an unknown one, and for a key `pair`
/// the user must confirm `NTE_SILENT_CONTEXT` on a context that may show
/// nothing (Learn). minwine has no such dialog, so elsewhere it is
/// `ERROR_NOT_SUPPORTED` (`limit capi-user-protected`). A session key is made
/// without asking, on a silent context too (native run 52106714478, D1417).
pub fn check_flags(flags: u32, silent: bool, pair: bool) -> Result<(), u32> {
    if flags & 0xFFFF & !KEY_FLAGS != 0 {
        return Err(NTE_BAD_FLAGS);
    }
    if pair && flags & (CRYPT_USER_PROTECTED | CRYPT_FORCE_KEY_PROTECTION_HIGH) != 0 {
        return Err(if silent { NTE_SILENT_CONTEXT } else { ERROR_NOT_SUPPORTED });
    }
    Ok(())
}

/// A session key: its bytes, salt and settings, and the state a run of
/// `CryptEncrypt` or `CryptDecrypt` calls carries on.
pub struct Session {
    alg: u32,
    key: [u8; MAX_KEY],
    len: usize,
    salt: [u8; MAX_SALT],
    salt_len: usize,
    iv: [u8; MAX_BLOCK],
    chain: [u8; MAX_BLOCK],
    mode: u32,
    effective: u32,
    perms: u32,
    /// Is the provider the Base one (its RC2 takes 1 to 40 effective bits)?
    base: bool,
    stream: Option<Rc4>,
    /// The bytes of keystream `stream` has given.
    used: u64,
}

/// `CryptDuplicateKey`: "an exact copy of a key and the state of the key"
/// (Learn). RC4's state is its key and how far it has run.
impl Clone for Session {
    fn clone(&self) -> Session {
        let mut s = Session { stream: None, used: 0, ..*self };
        let mut left = self.used;
        let mut skip = [0u8; 1024];
        while left > 0 && self.stream.is_some() {
            let n = left.min(skip.len() as u64) as usize;
            if s.run(Dir::Encrypt, &mut skip[..n]).is_err() {
                break;
            }
            left -= n as u64;
        }
        skip.zeroize();
        s
    }
}

impl core::fmt::Debug for Session {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Session").field("alg", &self.alg).field("len", &self.len).finish_non_exhaustive()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.key.zeroize();
        self.salt.zeroize();
        self.chain.zeroize();
        self.stream = None;
    }
}

/// A key parameter's value: at most [`MAX_SALT`] bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyValue {
    pub bytes: [u8; MAX_SALT],
    pub len: usize,
}

impl KeyValue {
    pub fn dword(v: u32) -> KeyValue {
        Self::of(&v.to_le_bytes())
    }

    fn of(b: &[u8]) -> KeyValue {
        let mut bytes = [0; MAX_SALT];
        bytes[..b.len()].copy_from_slice(b);
        KeyValue { bytes, len: b.len() }
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Session {
    /// A key of `alg` made of `key`, `flags` those of `CryptGenKey`. A
    /// 40-bit RC2 or RC4 key without a salt flag has 11 zero bytes of salt,
    /// with `CRYPT_NO_SALT` none, a longer one none. `CRYPT_CREATE_SALT` gives
    /// an RC2 or RC4 key of the Base and the Strong provider `salt`,
    /// `CRYPT_NO_SALT` or not; with the Enhanced and the AES provider it gives
    /// none, to a 40-bit key either. RC2's effective length starts as the
    /// key's. All as native run 51923981536 has it (`provider-keys`: 40 and
    /// 128 bits; other lengths are inferred).
    pub fn new(provider: usize, alg: u32, key: &[u8], flags: u32, salt: &[u8; SALT_40]) -> Result<Session, u32> {
        if key.is_empty() || key.len() > MAX_KEY {
            return Err(NTE_BAD_LEN);
        }
        let mut s = Session {
            alg,
            key: [0; MAX_KEY],
            len: key.len(),
            salt: [0; MAX_SALT],
            salt_len: 0,
            iv: [0; MAX_BLOCK],
            chain: [0; MAX_BLOCK],
            mode: CRYPT_MODE_CBC,
            effective: (key.len() * 8).min(1024) as u32,
            perms: PERM_ALL | if flags & (CRYPT_EXPORTABLE | CRYPT_ARCHIVABLE) != 0 { PERM_EXPORT } else { 0 },
            base: provider == BASE_PROVIDER,
            stream: None,
            used: 0,
        };
        s.key[..key.len()].copy_from_slice(key);
        if matches!(alg, CALG_RC2 | CALG_RC4) {
            if flags & CRYPT_CREATE_SALT != 0 && matches!(provider, BASE_PROVIDER | STRONG_PROVIDER) {
                s.salt_len = SALT_40;
                s.salt[..SALT_40].copy_from_slice(salt);
            } else if flags & (CRYPT_CREATE_SALT | CRYPT_NO_SALT) == 0 && key.len() == 5 {
                s.salt_len = SALT_40;
            }
        }
        Ok(s)
    }

    /// `CryptGenKey` for a cipher: `random` fills the key and the salt.
    pub fn generate(provider: usize, alg: u32, flags: u32, random: impl Fn(&mut [u8])) -> Result<Session, u32> {
        let n = key_bytes(provider, alg, flags >> 16)?;
        let (mut key, mut salt) = ([0u8; 32], [0u8; SALT_40]);
        random(&mut key[..n]);
        random(&mut salt);
        odd_parity(alg, &mut key[..n]);
        let s = Session::new(provider, alg, &key[..n], flags, &salt);
        key.zeroize();
        s
    }

    /// `CryptDeriveKey` from the finished value of a hash of `hash_alg`
    /// (Learn's steps): the value's first bytes; or, for 3DES and AES keys
    /// from a hash outside the SHA-2 family, and for any key longer than the
    /// value, the first bytes of `Hash(0x36.. ^ value) || Hash(0x5C.. ^
    /// value)`. `CRYPT_CREATE_SALT` takes the salt from the bytes after the
    /// key's, and zeros where none are left (native run 51923981536). A key of
    /// the DES family gets its parity bits: native run 52106714478 shows that a
    /// 3DES key is not those bytes as they are; that the parity is the
    /// difference is inferred (D1417).
    pub fn derive(provider: usize, alg: u32, flags: u32, hash_alg: u32, value: &[u8]) -> Result<Session, u32> {
        let n = key_bytes(provider, alg, flags >> 16)?;
        let sha2 = matches!(hash_alg, CALG_SHA_256 | CALG_SHA_384 | CALG_SHA_512);
        let long = matches!(alg, CALG_3DES | CALG_AES_128 | CALG_AES_192 | CALG_AES_256);
        let mut out = [0u8; 2 * MAX_HASH];
        let have = if n > value.len() || (long && !sha2) {
            let mut have = 0;
            for pad in [0x36u8, 0x5C] {
                let mut b = [pad; 64];
                b.iter_mut().zip(value).for_each(|(b, v)| *b ^= v);
                let mut r = Running::new(hash_alg).ok_or(NTE_BAD_HASH)?;
                r.update(&b);
                b.zeroize();
                let mut v = [0u8; MAX_HASH];
                let k = r.finish(&mut v);
                out[have..have + k].copy_from_slice(&v[..k]);
                v.zeroize();
                have += k;
            }
            have
        } else {
            out[..value.len()].copy_from_slice(value);
            value.len()
        };
        if n > have {
            return Err(NTE_BAD_HASH);
        }
        let mut salt = [0u8; SALT_40];
        let m = (have - n).min(SALT_40);
        salt[..m].copy_from_slice(&out[n..n + m]);
        odd_parity(alg, &mut out[..n]);
        let s = Session::new(provider, alg, &out[..n], flags, &salt);
        out.zeroize();
        s
    }

    pub fn alg(&self) -> u32 {
        self.alg
    }

    /// The key's bytes, without its salt.
    pub fn key(&self) -> &[u8] {
        &self.key[..self.len]
    }

    pub fn permits(&self, p: u32) -> bool {
        self.perms & p != 0
    }

    /// The bytes a call's data must be a multiple of, 0 for a stream cipher.
    pub fn block(&self) -> usize {
        block_len(self.alg)
    }

    /// `CryptGetKeyParam` (Learn): `NTE_BAD_TYPE` for a parameter the key
    /// does not have, but `NTE_BAD_KEY` for the effective length of a key
    /// that is not RC2's (native run 51923981536, an RC4 key; the others
    /// inferred).
    pub fn param(&self, param: u32) -> Result<KeyValue, u32> {
        let block = self.block();
        Ok(match param {
            KP_ALGID => KeyValue::dword(self.alg),
            KP_BLOCKLEN => KeyValue::dword(block as u32 * 8),
            KP_KEYLEN => KeyValue::dword(self.len as u32 * 8),
            KP_SALT => KeyValue::of(&self.salt[..self.salt_len]),
            KP_PERMISSIONS => KeyValue::dword(self.perms),
            KP_IV if block != 0 => KeyValue::of(&self.iv[..block]),
            KP_PADDING if block != 0 => KeyValue::dword(PKCS5_PADDING),
            KP_MODE if block != 0 => KeyValue::dword(self.mode),
            KP_MODE_BITS if block != 0 => KeyValue::dword(8),
            KP_EFFECTIVE_KEYLEN if self.alg == CALG_RC2 => KeyValue::dword(self.effective),
            KP_EFFECTIVE_KEYLEN => return Err(NTE_BAD_KEY),
            _ => return Err(NTE_BAD_TYPE),
        })
    }

    /// The bytes `CryptSetKeyParam` reads for `param` (Learn: it takes no
    /// length): a DWORD, a block or the salt.
    pub fn param_len(&self, param: u32) -> Result<usize, u32> {
        Ok(match param {
            KP_IV if self.block() != 0 => self.block(),
            KP_SALT => self.salt_len,
            KP_PADDING | KP_MODE | KP_MODE_BITS if self.block() != 0 => 4,
            KP_PERMISSIONS => 4,
            KP_EFFECTIVE_KEYLEN if self.alg == CALG_RC2 => 4,
            _ => return Err(NTE_BAD_TYPE),
        })
    }

    /// `CryptSetKeyParam` with the bytes [`Session::param_len`] asks for. A
    /// mode the Microsoft providers do not take, OFB and CTS (Learn: "not
    /// supported"), is `ERROR_INTERNAL_ERROR` (native run 52106714478 for OFB,
    /// D1417). Another value is `NTE_BAD_DATA` (inferred): another padding,
    /// and a feedback of other than 8 bits (`limit capi-cfb-bits`). A new IV
    /// or mode starts the chain again. An export right the key was made
    /// without cannot be added (inferred).
    pub fn set_param(&mut self, param: u32, v: &[u8]) -> Result<(), u32> {
        if v.len() != self.param_len(param)? {
            return Err(NTE_BAD_DATA);
        }
        let dword = || v.iter().rev().fold(0u32, |a, &b| a << 8 | u32::from(b));
        match param {
            KP_IV => {
                self.iv[..v.len()].copy_from_slice(v);
                self.reset();
            }
            KP_SALT => return self.set_salt(v),
            KP_PADDING if dword() == PKCS5_PADDING => {}
            KP_MODE if matches!(dword(), CRYPT_MODE_CBC | CRYPT_MODE_ECB | CRYPT_MODE_CFB) => {
                self.mode = dword();
                self.reset();
            }
            KP_MODE => return Err(ERROR_INTERNAL_ERROR),
            KP_MODE_BITS if dword() == 8 => {}
            KP_PERMISSIONS => {
                if dword() & PERM_EXPORT != 0 && !self.permits(PERM_EXPORT) {
                    return Err(NTE_BAD_DATA);
                }
                self.perms = dword();
            }
            KP_EFFECTIVE_KEYLEN if (1..=if self.base { 40 } else { 1024 }).contains(&dword()) => {
                self.effective = dword();
            }
            _ => return Err(NTE_BAD_DATA),
        }
        Ok(())
    }

    /// `KP_SALT` and `KP_SALT_EX`: the salt after the key's bytes, for RC2
    /// and RC4 (the others' keys have one length: `NTE_BAD_TYPE`,
    /// inferred).
    pub fn set_salt(&mut self, salt: &[u8]) -> Result<(), u32> {
        if !matches!(self.alg, CALG_RC2 | CALG_RC4) {
            return Err(NTE_BAD_TYPE);
        }
        if salt.len() > MAX_SALT {
            return Err(NTE_BAD_DATA);
        }
        self.salt = [0; MAX_SALT];
        self.salt[..salt.len()].copy_from_slice(salt);
        self.salt_len = salt.len();
        self.reset();
        Ok(())
    }

    /// The next call starts a new message.
    pub fn reset(&mut self) {
        self.chain = self.iv;
        self.stream = None;
        self.used = 0;
    }

    /// Encrypt or decrypt the next piece of the message in place, for a
    /// block cipher a multiple of its block.
    pub fn run(&mut self, dir: Dir, data: &mut [u8]) -> Result<(), u32> {
        let (n, total) = (self.len, self.len + self.salt_len);
        // RC2 and RC4 take at most 128 and 256 bytes; the rest are exact.
        let mut k = [0u8; 256];
        if total > k.len() {
            return Err(NTE_BAD_KEY);
        }
        k[..n].copy_from_slice(&self.key[..n]);
        k[n..total].copy_from_slice(&self.salt[..self.salt_len]);
        let r = self.run_with(&k[..total], dir, data);
        k.zeroize();
        r
    }

    fn run_with(&mut self, key: &[u8], dir: Dir, data: &mut [u8]) -> Result<(), u32> {
        if self.alg == CALG_RC4 {
            if self.stream.is_none() {
                self.stream = cipher::rc4_new(key);
            }
            let stream = self.stream.as_mut().ok_or(NTE_BAD_KEY)?;
            let mut pad = [0u8; 256];
            for part in data.chunks_mut(pad.len()) {
                cipher::rc4_keystream(stream, &mut pad[..part.len()]);
                part.iter_mut().zip(&pad).for_each(|(d, p)| *d ^= p);
            }
            pad.zeroize();
            self.used += data.len() as u64;
            return Ok(());
        }
        let c = match self.alg {
            CALG_DES => Cipher::Des,
            CALG_3DES => Cipher::Tdes,
            CALG_3DES_112 => Cipher::Tdes112,
            CALG_RC2 => Cipher::Rc2,
            _ => Cipher::Aes,
        };
        let engine = if c == Cipher::Rc2 {
            if key.len() > 128 {
                return Err(NTE_BAD_KEY);
            }
            Some(BlockCipher::Rc2(rc2::Rc2::new_with_eff_key_len(key, self.effective as usize)))
        } else {
            let k = cipher::Key {
                cipher: c,
                mode: state::CBC,
                segment: 1,
                effective: 0,
                unit: 0,
                key_len: self.len as u32,
            };
            BlockCipher::new(&k, key)
        };
        let engine = engine.ok_or(NTE_BAD_KEY)?;
        let (mode, segment) = match self.mode {
            CRYPT_MODE_ECB => (state::ECB, 0),
            CRYPT_MODE_CFB => (state::CFB, 1),
            _ => (state::CBC, 0),
        };
        engine.run(mode, segment, dir, &mut self.chain, data);
        Ok(())
    }
}

/// FIPS 46-3: the low bit of each byte of a DES key makes its parity odd.
fn odd_parity(alg: u32, key: &mut [u8]) {
    if matches!(alg, CALG_DES | CALG_3DES | CALG_3DES_112) {
        key.iter_mut().for_each(|b| *b = (*b & 0xFE) | u8::from((*b & 0xFE).count_ones().is_multiple_of(2)));
    }
}

/// PKCS #5 padding of the last `len` bytes in `block` (a whole block of
/// `block.len()` bytes): `block[len..]` set to the pad count.
pub fn pad(block: &mut [u8], len: usize) {
    let n = (block.len() - len) as u8;
    block[len..].fill(n);
}

/// The data bytes of the last decrypted block, or `NTE_BAD_DATA` for a
/// padding that is not PKCS #5's.
pub fn unpad(block: &[u8]) -> Result<usize, u32> {
    let p = usize::from(*block.last().ok_or(NTE_BAD_DATA)?);
    let ok = (1..=block.len()).contains(&p) && block[block.len() - p..].iter().all(|&b| usize::from(b) == p);
    if ok { Ok(block.len() - p) } else { Err(NTE_BAD_DATA) }
}

#[cfg(test)]
mod tests;
