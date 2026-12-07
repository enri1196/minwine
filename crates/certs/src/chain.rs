//! Chain building (D739 §4 step 7): from a certificate through a bag of
//! certificates to a trusted root, at a time, for a usage.

use crate::cert::Cert;
use crate::crypto::{Crypto, signed_by};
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
    signature: bool,
    untrusted: bool,
    expired: bool,
    usage: bool,
    partial: bool,
    constraints: bool,
}

impl Errors {
    /// The status to report: the first kind in D739's order.
    fn status(self) -> u32 {
        if self.signature {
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
        let worst = if self.signature {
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
        let count = [self.signature, self.untrusted, self.expired, self.usage, self.partial, self.constraints]
            .iter()
            .filter(|&&b| b)
            .count() as u8;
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
        let t = self.want.time;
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
        }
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
    let mut s = Search { crypto, bag, anchors, want, checks: 0, best: None };
    s.extend(&mut path, 1, Errors::default());
    s.best.map_or(status::CERT_E_CHAINING, Errors::status)
}
