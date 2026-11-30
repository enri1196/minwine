//! The extendable-output hash objects (M9 Task 36, D590, D591, D592):
//! SHAKE128/256 over the `shake` crate, CSHAKE128/256 over `cshake`, and
//! KMAC128/256 composed over `cshake` (NIST SP 800-185 §4.3). Only SP
//! 800-185's encodings (§2.3: `left_encode`, `right_encode`,
//! `encode_string`, `bytepad`) are written here, for KMAC's key block and
//! its `L`; Keccak, the sponge and cSHAKE's own encoding of N and S are the
//! crates'.
//!
//! Each object holds its running state, absorbing or squeezing (D592 item
//! 4): an output starts the squeeze, a partial output
//! (`BCRYPT_HASH_DONT_RESET_FLAG`) keeps it, and data after a partial
//! output restarts the object from its initial state. cSHAKE and KMAC also
//! keep that initial state (N, S and KMAC's key absorbed), which a reset,
//! new data after a squeeze, and a new N or S (D592 item 5) return to.

use crate::hash::Engine;
use digest::{ExtendableOutput, Update, XofReader};

/// A sponge that is taking input or giving output.
#[derive(Clone)]
enum Run<H, R> {
    Absorbing(H),
    Squeezing(R),
}

/// SHAKE128 (`RATE` 168) or SHAKE256 (`RATE` 136).
#[derive(Clone)]
pub struct Shake<const RATE: usize> {
    run: Run<shake::Shake<RATE>, shake::ShakeReader<RATE>>,
}

impl<const RATE: usize> core::fmt::Debug for Shake<RATE> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Shake")
    }
}

impl<const RATE: usize> Engine for Shake<RATE> {
    fn new(_secret: &[u8]) -> Self {
        Shake { run: Run::Absorbing(shake::Shake::default()) }
    }

    fn update(&mut self, data: &[u8]) {
        if let Run::Squeezing(_) = self.run {
            self.reset();
        }
        if let Run::Absorbing(h) = &mut self.run {
            h.update(data);
        }
    }

    fn finish_into(mut self, out: &mut [u8]) {
        self.start_output(Some(out.len() as u64));
        self.read(out);
    }

    fn reset(&mut self) {
        self.run = Run::Absorbing(shake::Shake::default());
    }

    fn start_output(&mut self, _final_len: Option<u64>) {
        if let Run::Absorbing(h) = &self.run {
            self.run = Run::Squeezing(h.clone().finalize_xof());
        }
    }

    fn read(&mut self, out: &mut [u8]) {
        if let Run::Squeezing(r) = &mut self.run {
            r.read(out);
        }
    }
}

/// CSHAKE128/256 (`KMAC` false) or KMAC128/256 (`KMAC` true), `RATE` 168
/// or 136.
#[derive(Clone)]
pub struct CShake<const RATE: usize, const KMAC: bool> {
    /// N and S (and KMAC's key block) absorbed, nothing else.
    initial: cshake::CShake<RATE>,
    run: Run<cshake::CShake<RATE>, cshake::CShakeReader<RATE>>,
}

impl<const RATE: usize, const KMAC: bool> core::fmt::Debug for CShake<RATE, KMAC> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(if KMAC { "Kmac" } else { "CShake" })
    }
}

/// SP 800-185 §2.3.1 `left_encode(x)` into `b`; the encoding.
pub fn left_encode(x: u64, b: &mut [u8; 9]) -> &[u8] {
    b[1..].copy_from_slice(&x.to_be_bytes());
    let zeros = b[1..8].iter().take_while(|&&v| v == 0).count();
    b[zeros] = (8 - zeros) as u8;
    &b[zeros..]
}

/// SP 800-185 §2.3.1 `right_encode(x)` into `b`; the encoding.
pub fn right_encode(x: u64, b: &mut [u8; 9]) -> &[u8] {
    b[..8].copy_from_slice(&x.to_be_bytes());
    let zeros = b[..7].iter().take_while(|&&v| v == 0).count();
    b[8] = (8 - zeros) as u8;
    &b[zeros..]
}

/// Absorb SP 800-185's `bytepad(encode_string(key), RATE)` (§2.3.2, §2.3.3):
/// KMAC's key block (§4.3.1).
fn absorb_key<const RATE: usize>(h: &mut cshake::CShake<RATE>, key: &[u8]) {
    let mut b = [0u8; 9];
    let w = left_encode(RATE as u64, &mut b);
    let mut n = w.len();
    h.update(w);
    let mut b2 = [0u8; 9];
    let bits = left_encode(8 * key.len() as u64, &mut b2);
    n += bits.len();
    h.update(bits);
    h.update(key);
    n = (n + key.len()) % RATE;
    if n != 0 {
        let zeros = [0u8; RATE];
        h.update(&zeros[..RATE - n]);
    }
}

impl<const RATE: usize, const KMAC: bool> CShake<RATE, KMAC> {
    /// The initial state for function name `n` (KMAC's is always "KMAC"),
    /// customization `s` and, for KMAC, `key`.
    fn initial(n: &[u8], s: &[u8], key: &[u8]) -> cshake::CShake<RATE> {
        if KMAC {
            let mut h = cshake::CShake::<RATE>::new_with_function_name(b"KMAC", s);
            absorb_key(&mut h, key);
            h
        } else {
            cshake::CShake::<RATE>::new_with_function_name(n, s)
        }
    }
}

impl<const RATE: usize, const KMAC: bool> Engine for CShake<RATE, KMAC> {
    fn new(secret: &[u8]) -> Self {
        let initial = Self::initial(b"", b"", secret);
        CShake { run: Run::Absorbing(initial.clone()), initial }
    }

    fn update(&mut self, data: &[u8]) {
        if let Run::Squeezing(_) = self.run {
            self.reset();
        }
        if let Run::Absorbing(h) = &mut self.run {
            h.update(data);
        }
    }

    fn finish_into(mut self, out: &mut [u8]) {
        self.start_output(Some(out.len() as u64));
        self.read(out);
    }

    fn reset(&mut self) {
        self.run = Run::Absorbing(self.initial.clone());
    }

    /// KMAC ends its input with `right_encode(L)`: `L` the output's length
    /// in bits for an output that ends the message, 0 (KMACXOF) for a
    /// partial one (D592 item 4).
    fn start_output(&mut self, final_len: Option<u64>) {
        if let Run::Absorbing(h) = &self.run {
            let mut h = h.clone();
            if KMAC {
                let mut b = [0u8; 9];
                h.update(right_encode(final_len.map_or(0, |n| n.wrapping_mul(8)), &mut b));
            }
            self.run = Run::Squeezing(h.finalize_xof());
        }
    }

    fn read(&mut self, out: &mut [u8]) {
        if let Run::Squeezing(r) = &mut self.run {
            r.read(out);
        }
    }

    fn customize(&mut self, n: &[u8], s: &[u8], key: &[u8]) {
        self.initial = Self::initial(n, s, key);
        self.reset();
    }
}
