//! The legacy CryptoAPI blobs bcrypt.dll still answers (D618 item 1, D624
//! items 5 and 9): `CAPIPUBLICBLOB`/`CAPIPRIVATEBLOB` for RSA,
//! `CAPIDHPUBLICBLOB`/`CAPIDHPRIVATEBLOB` for DH, and `CAPIDSAPUBLICBLOB`,
//! `CAPIDSAPRIVATEBLOB`, `V2CAPIDSAPUBLICBLOB`, `V2CAPIDSAPRIVATEBLOB` for
//! DSA. Every byte layout is the one Windows exported in native run r1 (and
//! r2), which matches Microsoft Learn's `BLOBHEADER` (`PUBLICKEYSTRUC`),
//! `RSAPUBKEY`, "Base Provider Key BLOBs", `DHPUBKEY_VER3`/`DHPRIVKEY_VER3`,
//! "Diffie-Hellman Version 3 Public/Private Key BLOBs", "DSS Version 3
//! Public/Private Key BLOBs", "DSS Provider Key BLOBs" and `DSSSEED` pages
//! (fetched 2026-12-01 into `target/m9/task-38/s2b/docs/`): a BLOBHEADER
//! (bType `PUBLICKEYBLOB` 6 or `PRIVATEKEYBLOB` 7, bVersion, reserved 0,
//! aiKeyAlg), a key header, then every integer little-endian.
//!
//! Recorded difference: for the DH and DSA names, r1 shows Windows writing
//! 14 or 15 bytes past the size it reports (`dhblob-dh-CAPIDHPUBLICBLOB
//! larger-res=432 ... wrote=446`, `dsablob-dsa1024-CAPIDSAPUBLICBLOB
//! larger-res=452 ... wrote=466`, `V2CAPIDSAPRIVATEBLOB larger-res=336 ...
//! wrote=351`); minwine writes exactly the reported size.

extern crate alloc;

use super::{NTE_BAD_DATA, NTE_NOT_SUPPORTED, dh, dsa, rsa};
use crate::status::*;
use alloc::vec::Vec;
use zeroize::Zeroize;

/// `NTE_BUFFER_TOO_SMALL`: a CAPI name's short buffer (r1
/// `rsablob-rsa1024-CAPIPUBLICBLOB-export short=0x80090028 short-res=148`).
pub const NTE_BUFFER_TOO_SMALL: u32 = 0x8009_0028;

const PUBLICKEYBLOB: u8 = 6;
const PRIVATEKEYBLOB: u8 = 7;
/// `CALG_RSA_KEYX` (r1 `rsablob-rsa1024-CAPIPUBLICBLOB-export
/// blob=0602000000a40000...` from an `RSA` key).
const CALG_RSA_KEYX: u32 = 0xA400;
/// `CALG_RSA_SIGN`: an `RSA_SIGN` key's (not observed; r1 exported only an
/// `RSA` key).
const CALG_RSA_SIGN: u32 = 0x2400;
/// `CALG_DH_SF` (r1 `dhblob-dh-CAPIDHPUBLICBLOB-export blob=0603000001aa0000`).
const CALG_DH_SF: u32 = 0xAA01;
/// `CALG_DH_EPHEM`, accepted at import.
const CALG_DH_EPHEM: u32 = 0xAA02;
/// `CALG_DSS_SIGN` (r1 `dsablob-dsa1024-CAPIDSAPUBLICBLOB-export
/// blob=0603000000220000`).
const CALG_DSS_SIGN: u32 = 0x2200;

const RSA1: u32 = 0x3141_5352;
const RSA2: u32 = 0x3241_5352;
/// "DH3" and "DH4" (`0x33484400`, `0x34484400`).
const DH3: u32 = 0x3348_4400;
const DH4: u32 = 0x3448_4400;
/// "DSS1" to "DSS4".
const DSS1: u32 = 0x3153_5344;
const DSS2: u32 = 0x3253_5344;
const DSS3: u32 = 0x3353_5344;
const DSS4: u32 = 0x3453_5344;

fn header(out: &mut Vec<u8>, private: bool, version: u8, alg: u32) {
    out.extend_from_slice(&[if private { PRIVATEKEYBLOB } else { PUBLICKEYBLOB }, version, 0, 0]);
    out.extend_from_slice(&alg.to_le_bytes());
}

fn dword(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Big-endian `be` little-endian at `width` bytes, or `None` if it does not
/// fit (leading zero bytes are dropped first).
fn le(be: &[u8], width: usize) -> Option<Vec<u8>> {
    let start = be.iter().position(|&b| b != 0).unwrap_or(be.len());
    let v = &be[start..];
    if v.len() > width {
        return None;
    }
    let mut out: Vec<u8> = v.iter().rev().copied().collect();
    out.resize(width, 0);
    Some(out)
}

fn push_le(out: &mut Vec<u8>, be: &[u8], width: usize) -> Result<(), u32> {
    let mut v = le(be, width).ok_or(NTE_NOT_SUPPORTED)?;
    out.extend_from_slice(&v);
    v.zeroize();
    Ok(())
}

/// Little-endian `le` big-endian at `width` bytes, or `None` if it does not
/// fit.
fn be_of(le: &[u8], width: usize) -> Option<Vec<u8>> {
    let end = le.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    if end > width {
        return None;
    }
    let mut out = alloc::vec![0u8; width - end];
    out.extend(le[..end].iter().rev());
    Some(out)
}

fn word(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// A reader over an input blob that refuses to run past it.
struct Reader<'a> {
    b: &'a [u8],
    o: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.o..self.o.checked_add(n)?)?;
        self.o += n;
        Some(s)
    }

    fn dword(&mut self) -> Option<u32> {
        self.take(4).map(|b| word(b, 0))
    }

    fn done(&self) -> bool {
        self.o == self.b.len()
    }
}

// ------------------------------------------------------------ RSA

/// `CAPIPUBLICBLOB` or `CAPIPRIVATEBLOB` of RSA material (r1
/// `rsablob-rsa1024-CAPIPUBLICBLOB-export`, `-CAPIPRIVATEBLOB-export`):
/// BLOBHEADER (bVersion 2, `CALG_RSA_KEYX`, or `CALG_RSA_SIGN` for
/// `RSA_SIGN`), `RSAPUBKEY` ("RSA1"/"RSA2", bitlen, pubexp), then the
/// modulus at bitlen/8 bytes and, for a private key, p, q, dp, dq, qInv at
/// bitlen/16 and d at bitlen/8 (148 and 596 bytes for 1024 bits). An
/// exponent over 32 bits does not fit `pubexp`: `NTE_NOT_SUPPORTED` (not
/// observed).
pub fn rsa_export(material: &[u8], private: bool, sign_only: bool) -> Result<Vec<u8>, u32> {
    let form = if private { rsa::Form::Full } else { rsa::Form::Public };
    let mut blob = rsa::export(material, form)?;
    let r = rsa_layout(&blob, private);
    blob.zeroize();
    r.map(|mut v| {
        let alg = if sign_only { CALG_RSA_SIGN } else { CALG_RSA_KEYX };
        v[4..8].copy_from_slice(&alg.to_le_bytes());
        v
    })
}

fn rsa_layout(blob: &[u8], private: bool) -> Result<Vec<u8>, u32> {
    let w = |i: usize| word(blob, 4 * i) as usize;
    let (bits, ce, cm, cp, cq) = (w(1), w(2), w(3), w(4), w(5));
    let mut o = rsa::HEADER;
    let mut next = |n: usize| {
        let s = &blob[o..o + n];
        o += n;
        s
    };
    let e = next(ce);
    let n = next(cm);
    let exp = le(e, 4).ok_or(NTE_NOT_SUPPORTED)?;
    let (b8, b16) = (bits.div_ceil(8), bits.div_ceil(16));
    let mut out = Vec::new();
    header(&mut out, private, 2, CALG_RSA_KEYX);
    dword(&mut out, if private { RSA2 } else { RSA1 });
    dword(&mut out, bits as u32);
    out.extend_from_slice(&exp);
    push_le(&mut out, n, b8)?;
    if private {
        let (p, q) = (next(cp), next(cq));
        let (dp, dq, qinv, d) = (next(cp), next(cq), next(cp), next(cm));
        for (v, width) in [(p, b16), (q, b16), (dp, b16), (dq, b16), (qinv, b16), (d, b8)] {
            push_le(&mut out, v, width)?;
        }
    }
    Ok(out)
}

/// `BCryptImportKeyPair` of a `CAPIPRIVATEBLOB` (r1
/// `rsablob-rsa1024-CAPIPRIVATEBLOB-export reimport=0x0
/// reexport-same=yes`): BLOBHEADER `PRIVATEKEYBLOB` version 2 with an RSA
/// algorithm, "RSA2", and exactly the integers bitlen gives; the key is p
/// and q (the CRT values and d are recomputed, as for `RSAPRIVATEBLOB`).
/// Malformed blobs are `NTE_BAD_DATA` (not observed; the RSA blobs'
/// status). A `CAPIPUBLICBLOB` is `STATUS_NOT_SUPPORTED`
/// (`-CAPIPUBLICBLOB-export reimport=0xc00000bb`). The `RSAPRIVATEBLOB`
/// equivalent, for [`rsa::import`].
pub fn rsa_import(input: &[u8]) -> Result<Vec<u8>, u32> {
    let mut r = Reader { b: input, o: 0 };
    let hdr = r.take(8).ok_or(NTE_BAD_DATA)?;
    let alg = word(hdr, 4);
    if hdr[0] != PRIVATEKEYBLOB || hdr[1] != 2 || !matches!(alg, CALG_RSA_KEYX | CALG_RSA_SIGN) {
        return Err(NTE_BAD_DATA);
    }
    let (magic, bits, exp) = (r.dword(), r.dword(), r.take(4));
    let (Some(RSA2), Some(bits), Some(exp)) = (magic, bits, exp) else { return Err(NTE_BAD_DATA) };
    let bits = bits as usize;
    let (b8, b16) = (bits.div_ceil(8), bits.div_ceil(16));
    if bits == 0 || bits > 16384 {
        return Err(NTE_BAD_DATA);
    }
    let n = r.take(b8).ok_or(NTE_BAD_DATA)?;
    let p = r.take(b16).ok_or(NTE_BAD_DATA)?;
    let q = r.take(b16).ok_or(NTE_BAD_DATA)?;
    // dp, dq, qInv and d: recomputed from p and q.
    r.take(3 * b16 + b8).ok_or(NTE_BAD_DATA)?;
    if !r.done() {
        return Err(NTE_BAD_DATA);
    }
    let e = be_of(exp, 4).ok_or(NTE_BAD_DATA)?;
    let e: Vec<u8> = e.iter().skip_while(|&&b| b == 0).copied().collect();
    if e.is_empty() {
        return Err(NTE_BAD_DATA);
    }
    let n = be_of(n, b8).ok_or(NTE_BAD_DATA)?;
    let mut pv = be_of(p, b16).ok_or(NTE_BAD_DATA)?;
    let mut qv = be_of(q, b16).ok_or(NTE_BAD_DATA)?;
    let mut out = Vec::new();
    for v in [RSA2, bits as u32, e.len() as u32, n.len() as u32, pv.len() as u32, qv.len() as u32] {
        dword(&mut out, v);
    }
    out.extend_from_slice(&e);
    out.extend_from_slice(&n);
    out.extend_from_slice(&pv);
    out.extend_from_slice(&qv);
    pv.zeroize();
    qv.zeroize();
    Ok(out)
}

// ------------------------------------------------------------ DH

/// `CAPIDHPUBLICBLOB` or `CAPIDHPRIVATEBLOB` of DH material (r1
/// `dhblob-dh-CAPIDHPUBLICBLOB-export`, `-CAPIDHPRIVATEBLOB-export`, 432 and
/// 564 bytes for 1024 bits): BLOBHEADER (bVersion 3, `CALG_DH_SF`),
/// `DHPUBKEY_VER3` ("DH3", bitlenP, bitlenQ 0, bitlenJ 0, `DSSSEED` with
/// counter 0xFFFFFFFF and a zero seed: a DH key has no q) or
/// `DHPRIVKEY_VER3` ("DH4", the same with bitlenX = bitlenP), then p, g, y
/// and, for a private key, x, each at bitlenP/8 bytes.
pub fn dh_export(material: &[u8], private: bool) -> Result<Vec<u8>, u32> {
    let p = dh::parts(material)?;
    let y = p.y.ok_or(INVALID_HANDLE)?;
    if private && p.x.is_none() {
        return Err(INVALID_PARAMETER);
    }
    let bits = 8 * p.cb as u32;
    let mut out = Vec::new();
    header(&mut out, private, 3, CALG_DH_SF);
    dword(&mut out, if private { DH4 } else { DH3 });
    for v in [bits, 0, 0] {
        dword(&mut out, v);
    }
    if private {
        dword(&mut out, bits);
    }
    dword(&mut out, 0xFFFF_FFFF);
    out.extend_from_slice(&[0u8; 20]);
    for v in [p.p, p.g, y] {
        push_le(&mut out, v, p.cb)?;
    }
    if let (true, Some(x)) = (private, p.x) {
        push_le(&mut out, x, p.cb)?;
    }
    Ok(out)
}

/// `BCryptImportKeyPair` of a `CAPIDHPRIVATEBLOB` (r1
/// `-CAPIDHPRIVATEBLOB-export reimport=0x0 reexport-same=yes`): BLOBHEADER
/// `PRIVATEKEYBLOB` version 3 with a DH algorithm, "DH4", then p, q, g, j,
/// y, x at the lengths the header gives (q and j skipped: DH keeps p and g);
/// x no longer than p. Malformed blobs are `STATUS_INVALID_PARAMETER` (the
/// DH blobs' status; not observed). A `CAPIDHPUBLICBLOB` is
/// `STATUS_INVALID_PARAMETER` (`-CAPIDHPUBLICBLOB-export
/// reimport=0xc000000d`). The `DHPRIVATEBLOB` equivalent, for
/// [`dh::import`].
pub fn dh_import(input: &[u8]) -> Result<Vec<u8>, u32> {
    let bad = INVALID_PARAMETER;
    let mut r = Reader { b: input, o: 0 };
    let hdr = r.take(8).ok_or(bad)?;
    if hdr[0] != PRIVATEKEYBLOB || hdr[1] != 3 || !matches!(word(hdr, 4), CALG_DH_SF | CALG_DH_EPHEM) {
        return Err(bad);
    }
    let f: Option<[u32; 5]> = (|| Some([r.dword()?, r.dword()?, r.dword()?, r.dword()?, r.dword()?]))();
    let [magic, bp, bq, bj, bx] = f.ok_or(bad)?;
    r.take(24).ok_or(bad)?;
    if magic != DH4 || bp == 0 || bx > bp {
        return Err(bad);
    }
    let [cp, cq, cj, cx] = [bp, bq, bj, bx].map(|b| b.div_ceil(8) as usize);
    let p = r.take(cp).ok_or(bad)?;
    r.take(cq).ok_or(bad)?;
    let g = r.take(cp).ok_or(bad)?;
    r.take(cj).ok_or(bad)?;
    let y = r.take(cp).ok_or(bad)?;
    let x = r.take(cx).ok_or(bad)?;
    if !r.done() {
        return Err(bad);
    }
    let mut out = Vec::new();
    dword(&mut out, dh::DHPV);
    dword(&mut out, cp as u32);
    for v in [p, g, y, x] {
        let mut b = be_of(v, cp).ok_or(bad)?;
        out.extend_from_slice(&b);
        b.zeroize();
    }
    Ok(out)
}

// ------------------------------------------------------------ DSA

/// Which DSA CAPI layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dss {
    /// `CAPIDSAPUBLICBLOB`/`CAPIDSAPRIVATEBLOB`: version 3.
    V3,
    /// `V2CAPIDSAPUBLICBLOB`/`V2CAPIDSAPRIVATEBLOB`: version 2.
    V2,
}

/// A DSA CAPI blob of DSA material (r1 `dsablob-dsa1024-CAPIDSA*-export`,
/// `-V2CAPIDSA*-export`); only keys of a `BCRYPT_DSA_KEY_BLOB` (up to 1024
/// bits, a 20-byte q) have one: a V2 key's is `NTE_NOT_SUPPORTED` (r1
/// `dsablob-dsa2048-CAPIDSAPUBLICBLOB-export query=0x80090029`, every name).
/// BLOBHEADER (`CALG_DSS_SIGN`), then:
/// - V3 (452 and 476 bytes for 1024 bits): `DSSPUBKEY_VER3` ("DSS3",
///   bitlenP, bitlenQ 160, bitlenJ 0, `DSSSEED`) or `DSSPRIVKEY_VER3`
///   ("DSS4", the same with bitlenX 160), then p, q, g, y [, x];
/// - V2 (444 and 336 bytes): `DSSPUBKEY` ("DSS1"/"DSS2", bitlen), then p,
///   q, g and y (public) or x (private: no y), then `DSSSEED`.
///
/// `DSSSEED` is the counter as a little-endian DWORD and the seed reversed
/// (r1: `Count` 00000085 and the seed `ebc869...` give `85000000` and
/// `72314d...`): every value little-endian.
pub fn dsa_export(material: &[u8], private: bool, layout: Dss) -> Result<Vec<u8>, u32> {
    let p = dsa::parts(material)?;
    if p.v2 || p.group() != 20 || p.seed.len() != 20 {
        return Err(NTE_NOT_SUPPORTED);
    }
    let y = p.y.ok_or(INVALID_HANDLE)?;
    if private && p.x.is_none() {
        return Err(INVALID_PARAMETER);
    }
    let x = p.x.unwrap_or(&[]);
    let bits = 8 * p.cb as u32;
    let mut seed = Vec::with_capacity(24);
    dword(&mut seed, p.counter);
    seed.extend(p.seed.iter().rev());
    let mut out = Vec::new();
    match layout {
        Dss::V3 => {
            header(&mut out, private, 3, CALG_DSS_SIGN);
            dword(&mut out, if private { DSS4 } else { DSS3 });
            for v in [bits, 160, 0] {
                dword(&mut out, v);
            }
            if private {
                dword(&mut out, 160);
            }
            out.extend_from_slice(&seed);
            push_le(&mut out, p.p, p.cb)?;
            push_le(&mut out, p.q, 20)?;
            push_le(&mut out, p.g, p.cb)?;
            push_le(&mut out, y, p.cb)?;
            if private {
                push_le(&mut out, x, 20)?;
            }
        }
        Dss::V2 => {
            header(&mut out, private, 2, CALG_DSS_SIGN);
            dword(&mut out, if private { DSS2 } else { DSS1 });
            dword(&mut out, bits);
            push_le(&mut out, p.p, p.cb)?;
            push_le(&mut out, p.q, 20)?;
            push_le(&mut out, p.g, p.cb)?;
            if private {
                push_le(&mut out, x, 20)?;
            } else {
                push_le(&mut out, y, p.cb)?;
            }
            out.extend_from_slice(&seed);
        }
    }
    Ok(out)
}

/// `BCryptImportKeyPair` of a `CAPIDSAPRIVATEBLOB` or
/// `V2CAPIDSAPRIVATEBLOB` (r1 `-CAPIDSAPRIVATEBLOB-export reimport=0x0
/// reexport-same=yes`, `-V2CAPIDSAPRIVATEBLOB-export` too): the layouts of
/// [`dsa_export`] with the header's lengths (V3: q of bitlenQ, j of bitlenJ
/// skipped; q must be 20 bytes, x at most 20); a V2 blob's y is g^x mod p.
/// Malformed blobs are `STATUS_INVALID_PARAMETER` (the DSA blobs' status;
/// not observed). The public names are `STATUS_INVALID_PARAMETER`
/// (`-CAPIDSAPUBLICBLOB-export reimport=0xc000000d`). The
/// `DSAPRIVATEBLOB` equivalent, for [`dsa::import`].
pub fn dsa_import(input: &[u8], layout: Dss) -> Result<Vec<u8>, u32> {
    let bad = INVALID_PARAMETER;
    let mut r = Reader { b: input, o: 0 };
    let hdr = r.take(8).ok_or(bad)?;
    let version = if layout == Dss::V3 { 3 } else { 2 };
    if hdr[0] != PRIVATEKEYBLOB || hdr[1] != version || word(hdr, 4) != CALG_DSS_SIGN {
        return Err(bad);
    }
    let (cb, p, q, g, y, x, counter, seed);
    match layout {
        Dss::V3 => {
            let f: Option<[u32; 5]> = (|| Some([r.dword()?, r.dword()?, r.dword()?, r.dword()?, r.dword()?]))();
            let [magic, bp, bq, bj, bx] = f.ok_or(bad)?;
            if magic != DSS4 || bq != 160 || bx > 160 || bp == 0 || bp > 1024 {
                return Err(bad);
            }
            let s = r.take(24).ok_or(bad)?;
            (counter, seed) = (word(s, 0), &s[4..]);
            cb = bp.div_ceil(8) as usize;
            p = r.take(cb).ok_or(bad)?;
            q = r.take(20).ok_or(bad)?;
            g = r.take(cb).ok_or(bad)?;
            r.take(bj.div_ceil(8) as usize).ok_or(bad)?;
            y = Some(r.take(cb).ok_or(bad)?);
            x = r.take(bx.div_ceil(8) as usize).ok_or(bad)?;
        }
        Dss::V2 => {
            let (magic, bits) = (r.dword().ok_or(bad)?, r.dword().ok_or(bad)?);
            if magic != DSS2 || bits == 0 || bits > 1024 {
                return Err(bad);
            }
            cb = bits.div_ceil(8) as usize;
            p = r.take(cb).ok_or(bad)?;
            q = r.take(20).ok_or(bad)?;
            g = r.take(cb).ok_or(bad)?;
            y = None;
            x = r.take(20).ok_or(bad)?;
            let s = r.take(24).ok_or(bad)?;
            (counter, seed) = (word(s, 0), &s[4..]);
        }
    }
    if !r.done() {
        return Err(bad);
    }
    let pb = be_of(p, cb).ok_or(bad)?;
    let gb = be_of(g, cb).ok_or(bad)?;
    let mut xb = be_of(x, 20).ok_or(bad)?;
    let yb = match y {
        Some(y) => be_of(y, cb).ok_or(bad)?,
        None => {
            let pm = super::fips186::modulus(&pb).ok_or(bad)?;
            super::fips186::be(&super::fips186::pow_mod(&gb, &xb, &pm), cb)
        }
    };
    let mut out = Vec::new();
    dword(&mut out, dsa::DSPV);
    dword(&mut out, cb as u32);
    out.extend_from_slice(&counter.to_be_bytes());
    out.extend(seed.iter().rev());
    out.extend_from_slice(&be_of(q, 20).ok_or(bad)?);
    out.extend_from_slice(&pb);
    out.extend_from_slice(&gb);
    out.extend_from_slice(&yb);
    out.extend_from_slice(&xb);
    xb.zeroize();
    Ok(out)
}
