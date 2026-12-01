//! Finite-field domain parameters (D617 item 3's composition, D624 items 2
//! and 9): FIPS 186 generation and validation of p, q and g over the `sha1`
//! and `sha2` crates, `crypto-bigint`'s arithmetic and `crypto-primes`'
//! primality tests, and the helpers DH and DSA share.
//!
//! Windows' DSA keys (native run r1, re-checked on r2) carry parameters made
//! by exactly these procedures; a host test regenerates every printed
//! fixture's p and q from its Seed and Count:
//! - `BCRYPT_DSA_KEY_BLOB` (keys up to 1024 bits, r1 `fixture-dsa1024`,
//!   `gen-dsa576`): FIPS 186-2 (with change notice 1) Appendix 2.2, SHA-1, a
//!   20-byte seed, N = 160, the counter big-endian in `Count`; g by Appendix
//!   4 (FIPS 186-3 §A.2.1) from a random h (no small h and no canonical index
//!   reproduces r1's g).
//! - `BCRYPT_DSA_KEY_BLOB_V2` (above 1024 bits, r1 `fixture-dsa2048`,
//!   `slowgen-dsa3072`: `hash=1 version=1 cbseed=32 cbgroup=32`): FIPS 186-3
//!   §A.1.1.2 with SHA-256, a 32-byte seed and N = 256; g by §A.2.3
//!   (verifiable canonical generation) with index 1 and the first count.
//!
//! DH groups below 2048 bits (r1 `slowgen-dh-default bits=512` to `1536`:
//! fresh groups, p prime and not safe, g of a subgroup; D624 item 2) are made
//! the same way: FIPS 186-2 for up to 1024 bits, FIPS 186-3 with SHA-256 and
//! N = 256 above (how Windows makes them is not observable: only p and g
//! are exported).

extern crate alloc;

use super::Rng;
use alloc::vec;
use alloc::vec::Vec;
use crypto_bigint::modular::{BoxedMontyForm, BoxedMontyParams};
use crypto_bigint::{BoxedUint, NonZero, Odd, RandomMod, Resize};
use digest::Digest;

/// `STATUS_INTERNAL_ERROR`: a generation that did not converge.
pub const INTERNAL_ERROR: u32 = 0xC000_00E5;

/// A hash FIPS 186-3 §A.1.1.2 may use (the CAVP files exercise all five;
/// Windows' V2 blobs use SHA-256).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hash {
    Sha1,
    Sha224,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    /// The output length in bytes.
    pub fn out_len(self) -> usize {
        match self {
            Hash::Sha1 => 20,
            Hash::Sha224 => 28,
            Hash::Sha256 => 32,
            Hash::Sha384 => 48,
            Hash::Sha512 => 64,
        }
    }

    fn digest(self, parts: &[&[u8]]) -> Vec<u8> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut d = D::new();
            for p in parts {
                d.update(p);
            }
            d.finalize().to_vec()
        }
        match self {
            Hash::Sha1 => run::<sha1::Sha1>(parts),
            Hash::Sha224 => run::<sha2::Sha224>(parts),
            Hash::Sha256 => run::<sha2::Sha256>(parts),
            Hash::Sha384 => run::<sha2::Sha384>(parts),
            Hash::Sha512 => run::<sha2::Sha512>(parts),
        }
    }
}

/// Which procedure made (or validates) p and q.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// FIPS 186-2 Appendix 2.2: SHA-1, q from SHA-1(SEED) XOR
    /// SHA-1(SEED + 1), the p candidates from offset 2.
    Fips186_2,
    /// FIPS 186-3 §A.1.1.2: q from Hash(seed) mod 2^(N-1), the p candidates
    /// from offset 1.
    Fips186_3(Hash),
}

/// Domain parameters with their generation record, big-endian: p at
/// ceil(L/8) bytes, q at N/8, g at p's width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Domain {
    pub p: Vec<u8>,
    pub q: Vec<u8>,
    pub g: Vec<u8>,
    pub seed: Vec<u8>,
    pub counter: u32,
}

// ------------------------------------------------------------ integers

/// The precision (a multiple of 64 bits) for integers of `bytes` bytes.
pub fn prec(bytes: usize) -> u32 {
    (8 * bytes as u32).max(64).next_multiple_of(64)
}

/// Big-endian bytes as an integer of `prec` bits (leading zero bytes
/// dropped; longer values are cut to the low bits, which callers rule out).
pub fn int(be: &[u8], prec: u32) -> BoxedUint {
    let start = be.iter().position(|&b| b != 0).unwrap_or(be.len());
    BoxedUint::from_be_slice_truncated(&be[start..], prec)
}

/// `v` big-endian at exactly `width` bytes (high bytes beyond it dropped).
pub fn be(v: &BoxedUint, width: usize) -> Vec<u8> {
    let b = v.to_be_bytes();
    let mut out = vec![0u8; width];
    let n = b.len().min(width);
    out[width - n..].copy_from_slice(&b[b.len() - n..]);
    out
}

/// The bit length of big-endian `b`.
pub fn bit_len(b: &[u8]) -> u32 {
    match b.iter().position(|&x| x != 0) {
        Some(i) => 8 * (b.len() - i) as u32 - b[i].leading_zeros(),
        None => 0,
    }
}

/// An odd modulus for Montgomery arithmetic, or `None` (even or zero).
pub fn modulus(p: &[u8]) -> Option<Odd<BoxedUint>> {
    Odd::new(int(p, prec(p.len()))).into_option()
}

/// base^exp mod p through `crypto-bigint`'s Montgomery exponentiation (its
/// `pow` is constant-time in the exponent; p is public).
pub fn pow_mod(base: &[u8], exp: &[u8], p: &Odd<BoxedUint>) -> BoxedUint {
    let pp = p.bits_precision();
    let nz = p.as_nz_ref();
    let b = int(base, prec(base.len()).max(pp)).rem(nz).resize_unchecked(pp);
    let params = BoxedMontyParams::new_vartime(p.clone());
    BoxedMontyForm::new(b, &params).pow(&int(exp, prec(exp.len()))).retrieve()
}

/// A random integer in [lo, hi) from `rng` (`hi > lo`), through
/// `crypto-bigint`'s `RandomMod`.
pub fn random_in(rng: &mut Rng, lo: u64, hi: &BoxedUint) -> Result<BoxedUint, u32> {
    let span = hi.wrapping_sub(BoxedUint::from(lo).resize_unchecked(hi.bits_precision()));
    let span = NonZero::new(span).into_option().ok_or(INTERNAL_ERROR)?;
    let r = BoxedUint::try_random_mod_vartime(rng, &span).map_err(|e| e.0)?;
    Ok(r.wrapping_add(BoxedUint::from(lo).resize_unchecked(span.bits_precision())))
}

// ------------------------------------------------------------ primality

/// The primality test generation uses (FIPS 186-4 Appendix C.3, Table C.1's
/// "M-R tests when followed by one Lucas test": 19 rounds for a 160-bit q,
/// 27 for a 256-bit one, 3 for p up to 2048 bits, 2 above) through
/// `crypto-primes`' FIPS test, after its trial division. `rounds` 0 selects
/// the count for the length.
pub fn probably_prime(rng: &mut Rng, n: &BoxedUint, rounds: usize) -> bool {
    use crypto_primes::fips::{FipsOptions, is_prime};
    let bits = n.bit_width();
    let rounds = match rounds {
        0 if bits <= 160 => 19,
        0 if bits <= 224 => 24,
        0 if bits <= 256 => 27,
        0 if bits < 3072 => 3,
        0 => 2,
        r => r,
    };
    let options = FipsOptions::with_mr_iterations(rounds).with_lucas_test().with_trial_division_test();
    let mut bases = Bases(rng);
    is_prime(&mut bases, crypto_primes::Flavor::Any, n, options)
}

/// The deterministic test validation uses (no random source at import):
/// `crypto-primes`' Baillie-PSW (Miller-Rabin base 2 and a strong Lucas
/// test).
pub fn bpsw(n: &BoxedUint) -> bool {
    crypto_primes::is_prime(crypto_primes::Flavor::Any, n)
}

/// The Miller-Rabin bases' source: Task 35's generator through [`Rng`]; a
/// failure is kept in the generator (the caller answers with it) and the
/// bases become zero, which only makes the test weaker for a result that
/// is discarded.
struct Bases<'r, 'a>(&'r mut Rng<'a>);

impl rand_core::TryRng for Bases<'_, '_> {
    type Error = core::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut b = [0u8; 4];
        self.try_fill_bytes(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut b = [0u8; 8];
        self.try_fill_bytes(&mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        if self.0.bytes(dst).is_err() {
            dst.fill(0);
        }
        Ok(())
    }
}

impl rand_core::TryCryptoRng for Bases<'_, '_> {}

// ------------------------------------------------------------ p and q

/// `(seed + k) mod 2^seedlen`, big-endian.
fn seed_plus(seed: &[u8], k: u64) -> Vec<u8> {
    let mut out = seed.to_vec();
    let mut carry = k as u128;
    for b in out.iter_mut().rev() {
        if carry == 0 {
            break;
        }
        let s = *b as u128 + (carry & 0xFF);
        *b = s as u8;
        carry = (carry >> 8) + (s >> 8);
    }
    out
}

impl Method {
    fn hash(self) -> Hash {
        match self {
            Method::Fips186_2 => Hash::Sha1,
            Method::Fips186_3(h) => h,
        }
    }

    /// The first offset of the p candidates (FIPS 186-2 step 6: 2; FIPS
    /// 186-3 §A.1.1.2 step 10: 1).
    fn first_offset(self) -> u64 {
        match self {
            Method::Fips186_2 => 2,
            Method::Fips186_3(_) => 1,
        }
    }

    /// The largest counter (FIPS 186-2 step 14: 4096 tries; §A.1.1.2 step
    /// 11: 4L).
    fn counters(self, l: u32) -> u32 {
        match self {
            Method::Fips186_2 => 4096,
            Method::Fips186_3(_) => 4 * l,
        }
    }
}

/// q from `seed`, big-endian at N/8 bytes: FIPS 186-2 steps 2 and 3 (U =
/// SHA-1(SEED) XOR SHA-1((SEED + 1) mod 2^g), q = U OR 2^159 OR 1), or
/// §A.1.1.2 steps 6 and 7 (U = Hash(seed) mod 2^(N-1), q = 2^(N-1) + U + 1
/// - (U mod 2): the same top and low bits set).
fn q_of(method: Method, seed: &[u8], n_bits: u32) -> Vec<u8> {
    let h = method.hash();
    let mut u = h.digest(&[seed]);
    if method == Method::Fips186_2 {
        let v = h.digest(&[&seed_plus(seed, 1)]);
        u.iter_mut().zip(v).for_each(|(a, b)| *a ^= b);
    }
    let n = (n_bits / 8) as usize;
    let mut q = u[u.len() - n..].to_vec();
    q[0] |= 0x80;
    q[n - 1] |= 1;
    q
}

/// The p candidate at `offset` for an L-bit p and q (FIPS 186-2 steps 7
/// to 9, §A.1.1.2 steps 11.1 to 11.5): V_j = Hash((seed + offset + j) mod
/// 2^seedlen) for j = 0..=n with n = ceil(L/outlen) - 1 (FIPS 186-2's
/// floor((L-1)/160) is the same number), W the low L - 1 bits of V_n ‖ ...
/// ‖ V_0, X = W + 2^(L-1), p = X - (X mod 2q - 1). `None` when p < 2^(L-1).
fn p_candidate(method: Method, seed: &[u8], offset: u64, l: u32, q: &BoxedUint) -> Option<BoxedUint> {
    let h = method.hash();
    let outlen = 8 * h.out_len() as u32;
    let blocks = l.div_ceil(outlen) as u64;
    let mut w = Vec::with_capacity(blocks as usize * h.out_len());
    for j in (0..blocks).rev() {
        w.extend_from_slice(&h.digest(&[&seed_plus(seed, offset + j)]));
    }
    let width = l.div_ceil(8) as usize;
    let mut x = w[w.len() - width..].to_vec();
    // Keep bits 0 to L - 2 (W) and set bit L - 1.
    let top = (l - 1) % 8;
    x[0] &= (1u8 << top).wrapping_sub(1);
    x[0] |= 1u8 << top;
    let pr = prec(width + 8);
    let x = int(&x, pr);
    let two_q = NonZero::new(q.clone().resize_unchecked(pr).shl(1)).into_option()?;
    let c = x.rem(&two_q);
    let p = x.wrapping_sub(&c).wrapping_add(BoxedUint::one_with_precision(pr));
    (p.bit_width() == l).then_some(p)
}

/// FIPS 186 generation of p and q for an L-bit p and N-bit q with a fresh
/// `seed_len`-byte seed per try (FIPS 186-2 Appendix 2.2 steps 1 to 15,
/// §A.1.1.2 steps 5 to 12). Returns (p, q, seed, counter).
fn generate_pq(
    method: Method,
    l: u32,
    n: u32,
    seed_len: usize,
    rng: &mut Rng,
) -> Result<(BoxedUint, BoxedUint, Vec<u8>, u32), u32> {
    let blocks = l.div_ceil(8 * method.hash().out_len() as u32) as u64;
    for _ in 0..1_000_000u32 {
        let mut seed = vec![0u8; seed_len];
        rng.bytes(&mut seed)?;
        let qb = q_of(method, &seed, n);
        let q = int(&qb, prec(qb.len()));
        if !probably_prime(rng, &q, 0) {
            check(rng)?;
            continue;
        }
        let mut offset = method.first_offset();
        for counter in 0..method.counters(l) {
            if let Some(p) = p_candidate(method, &seed, offset, l, &q)
                && probably_prime(rng, &p, 0)
            {
                check(rng)?;
                return Ok((p, q, seed, counter));
            }
            check(rng)?;
            offset += blocks;
        }
    }
    Err(INTERNAL_ERROR)
}

fn check(rng: &Rng) -> Result<(), u32> {
    match rng.failure {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// e = (p - 1) / q.
fn cofactor(p: &BoxedUint, q: &BoxedUint) -> Option<BoxedUint> {
    let pm1 = p.wrapping_sub(BoxedUint::one_with_precision(p.bits_precision()));
    let qn = NonZero::new(q.clone().resize_unchecked(p.bits_precision())).into_option()?;
    Some(pm1.wrapping_div(&qn))
}

/// g by FIPS 186-3 §A.2.1 (FIPS 186-2 Appendix 4): h random in (1, p - 1),
/// g = h^((p-1)/q) mod p, until g ≠ 1.
fn g_unverifiable(p: &Odd<BoxedUint>, q: &BoxedUint, width: usize, rng: &mut Rng) -> Result<Vec<u8>, u32> {
    let e = cofactor(p, q).ok_or(INTERNAL_ERROR)?;
    let pm1 = p.wrapping_sub(BoxedUint::one_with_precision(p.bits_precision()));
    let eb = be(&e, width);
    for _ in 0..1000 {
        let h = random_in(rng, 2, &pm1)?;
        let g = pow_mod(&be(&h, width), &eb, p);
        if g > BoxedUint::one() {
            return Ok(be(&g, width));
        }
    }
    Err(INTERNAL_ERROR)
}

/// g by FIPS 186-3 §A.2.3 with `index`: U = seed ‖ "ggen" ‖ index ‖ count
/// (16 bits), W = Hash(U), g = W^((p-1)/q) mod p, the first count giving g
/// ≥ 2.
pub fn g_canonical(h: Hash, p: &[u8], q: &[u8], seed: &[u8], index: u8) -> Option<Vec<u8>> {
    let pm = modulus(p)?;
    let e = cofactor(&pm, &int(q, prec(q.len())))?;
    let eb = be(&e, p.len());
    for count in 1..=u16::MAX {
        let w = h.digest(&[seed, b"ggen", &[index], &count.to_be_bytes()]);
        let g = pow_mod(&w, &eb, &pm);
        if g >= BoxedUint::from(2u64) {
            return Some(be(&g, p.len()));
        }
    }
    None
}

/// Fresh domain parameters for an `l`-bit p (DSA's and DH's default groups,
/// see the module comment): FIPS 186-2 up to 1024 bits (N = 160, a 20-byte
/// seed, g by §A.2.1), FIPS 186-3 with SHA-256 above (N = 256, a 32-byte
/// seed, g by §A.2.3 with index 1).
pub fn generate(l: u32, rng: &mut Rng) -> Result<Domain, u32> {
    let width = l.div_ceil(8) as usize;
    let (method, n, seed_len) =
        if l <= 1024 { (Method::Fips186_2, 160, 20) } else { (Method::Fips186_3(Hash::Sha256), 256, 32) };
    let (p, q, seed, counter) = generate_pq(method, l, n, seed_len, rng)?;
    let qb = be(&q, (n / 8) as usize);
    let pb = be(&p, width);
    let g = match method {
        Method::Fips186_2 => {
            let pm = Odd::new(p).into_option().ok_or(INTERNAL_ERROR)?;
            g_unverifiable(&pm, &q, width, rng)?
        }
        Method::Fips186_3(h) => g_canonical(h, &pb, &qb, &seed, 1).ok_or(INTERNAL_ERROR)?,
    };
    Ok(Domain { p: pb, q: qb, g, seed, counter })
}

// ------------------------------------------------------------ validation

/// FIPS 186 validation of p and q from `seed` and `counter` (FIPS 186-2
/// Appendix 2.2 run again, FIPS 186-3 §A.1.1.3): the seed is at least N
/// bits, the counter in range, q = the q the seed gives and prime, p = the
/// candidate at `counter` and prime. `prime` decides primality. With
/// `full`, every earlier candidate is tested too and none may be prime
/// (§A.1.1.3 steps 13 and 14); without it only the candidate at `counter`
/// is computed (what an import can afford: r2's `Count` reaches 1454),
/// which still ties p and q to the seed.
pub fn validate(
    method: Method,
    p: &[u8],
    q: &[u8],
    seed: &[u8],
    counter: u32,
    full: bool,
    prime: &mut dyn FnMut(&BoxedUint) -> bool,
) -> bool {
    let (l, n) = (bit_len(p), bit_len(q));
    if l < 2 || n < 2 || !n.is_multiple_of(8) || 8 * seed.len() < n as usize || counter >= method.counters(l) {
        return false;
    }
    if method == Method::Fips186_2 && n != 160 {
        return false;
    }
    if (n as usize) > 8 * method.hash().out_len() {
        return false;
    }
    let qc = q_of(method, seed, n);
    let qq = int(q, prec(q.len()));
    if int(&qc, prec(qc.len())) != qq || !prime(&qq) {
        return false;
    }
    let blocks = l.div_ceil(8 * method.hash().out_len() as u32) as u64;
    let pp = int(p, prec(p.len() + 8));
    let start = if full { 0 } else { counter };
    for i in start..=counter {
        let offset = method.first_offset() + u64::from(i) * blocks;
        let c = p_candidate(method, seed, offset, l, &qq);
        if i < counter {
            if c.is_some_and(|c| prime(&c)) {
                return false;
            }
            continue;
        }
        return match c {
            Some(c) => c == pp && prime(&c),
            None => false,
        };
    }
    false
}

/// FIPS 186-3 §A.2.2's partial validation of g: 2 ≤ g ≤ p - 1 and g^q = 1
/// mod p.
pub fn g_valid(p: &[u8], q: &[u8], g: &[u8]) -> bool {
    let Some(pm) = modulus(p) else { return false };
    let pr = pm.bits_precision().max(prec(g.len()));
    let gi = int(g, pr);
    let pi = int(p, pr);
    if gi < BoxedUint::from(2u64) || gi >= pi {
        return false;
    }
    pow_mod(g, q, &pm) == BoxedUint::one_with_precision(pm.bits_precision())
}
