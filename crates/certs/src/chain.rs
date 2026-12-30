//! Chain building (D739 §4 step 7): from a certificate through a bag of
//! certificates to a trusted root, at a time, for a usage.

use crate::cert::Cert;
use crate::crypto::{Crypto, HashAlg, signature_kind, signed_by};
use crate::distrust::is_untrusted;
use crate::roots::Anchor;
use crate::status;

/// Certificates in a chain, the root included.
const MAX_DEPTH: usize = 8;
/// Signature checks one chain search may make.
const MAX_CHECKS: usize = 64;

/// What a chain is checked against.
#[derive(Clone, Copy, Debug)]
pub struct Want<'p> {
    /// Seconds since 1970.
    pub time: i64,
    /// The usage every certificate and the root must allow; `None` checks
    /// none.
    pub purpose: Option<&'p [u8]>,
}

/// A chain's failures, by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Errors {
    /// Through a certificate that is explicitly not trusted (D1635).
    distrusted: bool,
    signature: bool,
    untrusted: bool,
    expired: bool,
    usage: bool,
    partial: bool,
    constraints: bool,
}

impl Errors {
    /// The status to report: the first kind in D739's order, after an explicit
    /// distrust (D1635).
    fn status(self) -> u32 {
        if self.distrusted {
            status::TRUST_E_EXPLICIT_DISTRUST
        } else if self.signature {
            status::TRUST_E_CERT_SIGNATURE
        } else if self.untrusted {
            status::CERT_E_UNTRUSTEDROOT
        } else if self.expired {
            status::CERT_E_EXPIRED
        } else if self.usage {
            status::CERT_E_WRONG_USAGE
        } else if self.partial {
            status::CERT_E_CHAINING
        } else if self.constraints {
            status::TRUST_E_BASIC_CONSTRAINTS
        } else {
            status::ERROR_SUCCESS
        }
    }

    /// Lower is a better chain: one that reaches a root with good
    /// signatures beats one that does not, then fewer problems win.
    fn rank(self) -> (u8, u8) {
        let worst = if self.distrusted {
            6
        } else if self.signature {
            5
        } else if self.partial {
            4
        } else if self.untrusted {
            3
        } else if self.expired || self.constraints {
            2
        } else if self.usage {
            1
        } else {
            0
        };
        let all =
            [self.distrusted, self.signature, self.untrusted, self.expired, self.usage, self.partial, self.constraints];
        let count = all.iter().filter(|&&b| b).count() as u8;
        (worst, count)
    }
}

struct Search<'s, 'a, C: Crypto, B> {
    crypto: &'s mut C,
    bag: B,
    anchors: &'s [Anchor<'a>],
    want: Want<'s>,
    checks: usize,
    best: Option<Errors>,
    /// With `Some`, the best chain's elements are kept here too ([`build`]).
    built: Option<Built<'a>>,
    keep: bool,
}

/// `CERT_TRUST_STATUS` error bits (`wincrypt.h`) a built chain sets.
pub mod error {
    pub const NOT_TIME_VALID: u32 = 0x1;
    pub const REVOKED: u32 = 0x4;
    pub const NOT_SIGNATURE_VALID: u32 = 0x8;
    pub const NOT_VALID_FOR_USAGE: u32 = 0x10;
    pub const UNTRUSTED_ROOT: u32 = 0x20;
    pub const REVOCATION_STATUS_UNKNOWN: u32 = 0x40;
    pub const CYCLIC: u32 = 0x80;
    pub const INVALID_BASIC_CONSTRAINTS: u32 = 0x400;
    pub const PARTIAL_CHAIN: u32 = 0x1_0000;
    pub const HAS_WEAK_SIGNATURE: u32 = 0x10_0000;
    pub const OFFLINE_REVOCATION: u32 = 0x100_0000;
    pub const EXPLICIT_DISTRUST: u32 = 0x400_0000;
}

/// `CERT_TRUST_STATUS` information bits a built chain sets.
pub mod info {
    pub const HAS_KEY_MATCH_ISSUER: u32 = 0x2;
    pub const HAS_NAME_MATCH_ISSUER: u32 = 0x4;
    pub const IS_SELF_SIGNED: u32 = 0x8;
    pub const HAS_PREFERRED_ISSUER: u32 = 0x100;
    pub const IS_FROM_EXCLUSIVE_TRUST_STORE: u32 = 0x2000;
}

/// One certificate of a built chain and its trust status bits.
#[derive(Clone, Copy, Debug)]
pub struct Element<'a> {
    pub cert: Cert<'a>,
    pub error: u32,
    pub info: u32,
}

/// The chain [`build`] chose: the leaf first, the root (when one was
/// reached) last.
#[derive(Clone, Copy, Debug)]
pub struct Built<'a> {
    elements: [Element<'a>; MAX_DEPTH + 1],
    len: usize,
    /// The trusted root the chain ends at.
    pub anchor: Option<Anchor<'a>>,
}

impl<'a> Built<'a> {
    pub fn elements(&self) -> &[Element<'a>] {
        &self.elements[..self.len]
    }

    pub fn elements_mut(&mut self) -> &mut [Element<'a>] {
        &mut self.elements[..self.len]
    }

    /// The chain's error bits: every element's.
    pub fn error(&self) -> u32 {
        self.elements().iter().fold(0, |a, e| a | e.error)
    }

    /// The chain's information bits: `HAS_PREFERRED_ISSUER` when every
    /// element has it (inferred).
    pub fn info(&self) -> u32 {
        let all = self.elements().iter().all(|e| e.info & info::HAS_PREFERRED_ISSUER != 0);
        if all { info::HAS_PREFERRED_ISSUER } else { 0 }
    }
}

impl<'a, C: Crypto, B: Iterator<Item = Cert<'a>> + Clone> Search<'_, 'a, C, B> {
    fn signed(&mut self, cert: &Cert<'_>, issuer: &Cert<'_>) -> Option<bool> {
        if self.checks == MAX_CHECKS {
            return None;
        }
        self.checks += 1;
        Some(signed_by(self.crypto, cert, issuer))
    }

    /// Record a finished chain: `path` (leaf first) ending at `root`, an
    /// anchor (`trusted`) or an untrusted self-signed certificate, or no
    /// root (`partial`).
    fn finish(&mut self, path: &[Cert<'a>], root: Option<(&Cert<'a>, Option<&Anchor<'a>>)>, mut e: Errors) {
        let broken = e.signature;
        let t = self.want.time;
        // What is wrong with each certificate itself, the root last.
        let mut own = [0; MAX_DEPTH + 1];
        for (own, c) in own.iter_mut().zip(path.iter().chain(root.map(|r| r.0))) {
            if is_untrusted(self.crypto, c) {
                *own |= error::EXPLICIT_DISTRUST;
                e.distrusted = true;
            }
        }
        if root.and_then(|r| r.1).is_some_and(|a| a.is_public) {
            // The root's own signature says nothing.
            for (own, c) in own.iter_mut().zip(path) {
                if signature_kind(&c.signature_algorithm, None).is_some_and(|(_, h)| h == HashAlg::Md5) {
                    *own |= error::HAS_WEAK_SIGNATURE | error::NOT_SIGNATURE_VALID;
                    e.signature = true;
                }
            }
        }
        for (i, c) in path.iter().enumerate() {
            if !c.valid_at(t) {
                e.expired = true;
            }
            if let Some(p) = self.want.purpose
                && !c.allows(p).unwrap_or(false)
            {
                e.usage = true;
            }
            if i > 0 {
                match c.basic_constraints() {
                    Ok(Some((false, _))) | Err(_) => e.constraints = true,
                    Ok(Some((true, Some(len)))) => {
                        // Intermediate CAs below this one (self-issued ones
                        // do not count, RFC 5280 §4.2.1.9).
                        let below = path[1..i].iter().filter(|c| !c.is_self_issued()).count() as u64;
                        if below > len {
                            e.constraints = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        match root {
            Some((r, anchor)) => {
                if !r.valid_at(t) {
                    e.expired = true;
                }
                match anchor {
                    Some(a) => {
                        if let Some(p) = self.want.purpose
                            && (!a.usages.allows(p) || !r.allows(p).unwrap_or(false))
                        {
                            e.usage = true;
                        }
                    }
                    None => e.untrusted = true,
                }
            }
            None => e.partial = true,
        }
        if self.best.is_none_or(|b| e.rank() < b.rank()) {
            self.best = Some(e);
            if self.keep {
                self.built = self.elements_of(path, root, &own, broken);
            }
        }
    }

    /// The elements of a finished chain with their trust bits (D910): each
    /// failure on the certificate it belongs to, `own` what [`Self::finish`]
    /// found.
    fn elements_of(
        &self,
        path: &[Cert<'a>],
        root: Option<(&Cert<'a>, Option<&Anchor<'a>>)>,
        own: &[u32; MAX_DEPTH + 1],
        broken: bool,
    ) -> Option<Built<'a>> {
        let t = self.want.time;
        let first = match (path.first(), root) {
            (Some(c), _) | (None, Some((c, _))) => *c,
            (None, None) => return None,
        };
        let blank = Element { cert: first, error: 0, info: 0 };
        let mut b = Built { elements: [blank; MAX_DEPTH + 1], len: 0, anchor: root.and_then(|r| r.1.copied()) };
        for c in path.iter().chain(root.map(|r| r.0)) {
            b.elements[b.len] = Element { cert: *c, error: 0, info: 0 };
            b.len += 1;
        }
        let n = b.len;
        let has_root = root.is_some();
        for i in 0..n {
            let c = b.elements[i].cert;
            let mut err = own[i];
            if !c.valid_at(t) {
                err |= error::NOT_TIME_VALID;
            }
            if let Some(p) = self.want.purpose
                && !c.allows(p).unwrap_or(false)
            {
                err |= error::NOT_VALID_FOR_USAGE;
            }
            // The basic constraints of the path's issuers (as `finish`).
            if i > 0 && i < path.len() {
                match c.basic_constraints() {
                    Ok(Some((false, _))) | Err(_) => err |= error::INVALID_BASIC_CONSTRAINTS,
                    Ok(Some((true, Some(len)))) => {
                        let below = path[1..i].iter().filter(|c| !c.is_self_issued()).count() as u64;
                        if below > len {
                            err |= error::INVALID_BASIC_CONSTRAINTS;
                        }
                    }
                    _ => {}
                }
            }
            let mut inf = 0;
            if i + 1 < n {
                let issuer = b.elements[i + 1].cert;
                inf |= if c.authority_key_id().is_some() && issuer.subject_key_id().is_some() {
                    info::HAS_KEY_MATCH_ISSUER
                } else {
                    info::HAS_NAME_MATCH_ISSUER
                } | info::HAS_PREFERRED_ISSUER;
            } else if has_root {
                if c.is_self_issued() {
                    inf |= info::IS_SELF_SIGNED
                        | if c.subject_key_id().is_some() {
                            info::HAS_KEY_MATCH_ISSUER
                        } else {
                            info::HAS_NAME_MATCH_ISSUER
                        };
                }
                inf |= info::HAS_PREFERRED_ISSUER;
            }
            b.elements[i].error = err;
            b.elements[i].info = inf;
        }
        if let Some((_, anchor)) = root {
            let last = &mut b.elements[n - 1];
            match anchor {
                Some(a) => {
                    if let Some(p) = self.want.purpose
                        && !a.usages.allows(p)
                    {
                        last.error |= error::NOT_VALID_FOR_USAGE;
                    }
                }
                None => last.error |= error::UNTRUSTED_ROOT,
            }
            if broken {
                // A self-signed root whose own signature failed.
                last.error |= error::NOT_SIGNATURE_VALID;
            }
        } else {
            let last = &mut b.elements[n - 1];
            last.error |= error::PARTIAL_CHAIN;
            if broken {
                // The issuer found did not sign it.
                last.error |= error::NOT_SIGNATURE_VALID;
            }
        }
        Some(b)
    }

    /// Extend `path` (its last certificate unrooted so far).
    fn extend(&mut self, path: &mut [Cert<'a>; MAX_DEPTH], len: usize, e: Errors) {
        if self.best.is_some_and(|b| b.rank() == (0, 0)) {
            return;
        }
        let cur = path[len - 1];
        let mut found = false;
        // The certificate is a trusted root itself.
        let anchors = self.anchors;
        for a in anchors {
            if a.cert.subject == cur.subject && a.cert.spki == cur.spki {
                self.finish(&path[..len - 1], Some((&cur, Some(a))), e);
                found = true;
            }
        }
        // A trusted root issued it.
        for a in anchors {
            if a.cert.subject != cur.issuer || !key_ids_match(&cur, &a.cert) {
                continue;
            }
            match self.signed(&cur, &a.cert) {
                Some(true) => {
                    self.finish(&path[..len], Some((&a.cert, Some(a))), e);
                    found = true;
                }
                Some(false) => {
                    self.finish(&path[..len], None, Errors { signature: true, ..e });
                    found = true;
                }
                None => {}
            }
        }
        if self.best.is_some_and(|b| b.rank() == (0, 0)) {
            return;
        }
        // A self-signed certificate that no anchor matches.
        if !found && cur.is_self_issued() {
            match self.signed(&cur, &cur) {
                Some(true) => {
                    self.finish(&path[..len - 1], Some((&cur, None)), e);
                    return;
                }
                Some(false) => {
                    self.finish(&path[..len - 1], Some((&cur, None)), Errors { signature: true, ..e });
                    return;
                }
                None => {}
            }
        }
        // An issuer in the bag.
        if len < MAX_DEPTH {
            for c in self.bag.clone() {
                if c.subject != cur.issuer || path[..len].iter().any(|p| p.raw == c.raw) || !key_ids_match(&cur, &c) {
                    continue;
                }
                match self.signed(&cur, &c) {
                    Some(true) => {
                        path[len] = c;
                        self.extend(path, len + 1, e);
                        found = true;
                    }
                    Some(false) => {
                        self.finish(&path[..len], None, Errors { signature: true, ..e });
                        found = true;
                    }
                    None => {}
                }
            }
        }
        if !found {
            self.finish(&path[..len], None, e);
        }
    }
}

/// The subject key identifier of `issuer` matches the authority key
/// identifier of `cert`, when both are present.
fn key_ids_match(cert: &Cert<'_>, issuer: &Cert<'_>) -> bool {
    match (cert.authority_key_id(), issuer.subject_key_id()) {
        (Some(a), Some(s)) => a == s,
        _ => true,
    }
}

/// Verify `leaf`'s chain through `bag` to one of `anchors` at
/// `want.time`: 0, or the status of the best chain's first failure (D739
/// §4 step 7).
pub fn verify<'a>(
    crypto: &mut impl Crypto,
    leaf: &Cert<'a>,
    bag: impl Iterator<Item = Cert<'a>> + Clone,
    anchors: &[Anchor<'a>],
    want: Want<'_>,
) -> u32 {
    let mut path = [*leaf; MAX_DEPTH];
    let mut s = Search { crypto, bag, anchors, want, checks: 0, best: None, built: None, keep: false };
    s.extend(&mut path, 1, Errors::default());
    s.best.map_or(status::CERT_E_CHAINING, Errors::status)
}

/// `leaf`'s best chain through `bag` to one of `anchors` at `want.time`,
/// with each element's `CERT_TRUST_STATUS` bits (D910, for
/// `CertGetCertificateChain`): the same search and ranking as [`verify`].
pub fn build<'a>(
    crypto: &mut impl Crypto,
    leaf: &Cert<'a>,
    bag: impl Iterator<Item = Cert<'a>> + Clone,
    anchors: &[Anchor<'a>],
    want: Want<'_>,
) -> Built<'a> {
    let mut path = [*leaf; MAX_DEPTH];
    let mut s = Search { crypto, bag, anchors, want, checks: 0, best: None, built: None, keep: true };
    s.extend(&mut path, 1, Errors::default());
    s.built.unwrap_or_else(|| {
        let mut b =
            Built { elements: [Element { cert: *leaf, error: 0, info: 0 }; MAX_DEPTH + 1], len: 1, anchor: None };
        b.elements[0].error = error::PARTIAL_CHAIN;
        b
    })
}
