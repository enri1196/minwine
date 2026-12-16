//! The trust bits `CertGetCertificateChain` adds to a built chain (the
//! requested usages, revocation it cannot check) and
//! `CertVerifyCertificateChainPolicy`'s base and SSL policies (D910).

use crate::asn1::{self, Children, Tlv, tag};
use crate::cert::Cert;
use crate::chain::{Built, error};
use crate::name::{self, Para};
use crate::roots::Usages;
use crate::status;

/// `CERT_CHAIN_REVOCATION_CHECK_END_CERT`.
pub const REVOCATION_CHECK_END_CERT: u32 = 0x1000_0000;
/// `CERT_CHAIN_REVOCATION_CHECK_CHAIN`.
pub const REVOCATION_CHECK_CHAIN: u32 = 0x2000_0000;
/// `CERT_CHAIN_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT`.
pub const REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT: u32 = 0x4000_0000;

/// `CERT_CHAIN_POLICY_PARA.dwFlags` bits the policies read.
pub mod flags {
    pub const IGNORE_NOT_TIME_VALID: u32 = 0x1;
    pub const IGNORE_INVALID_BASIC_CONSTRAINTS: u32 = 0x8;
    pub const ALLOW_UNKNOWN_CA: u32 = 0x10;
    pub const IGNORE_WRONG_USAGE: u32 = 0x20;
    pub const IGNORE_END_REV_UNKNOWN: u32 = 0x100;
    pub const IGNORE_CA_REV_UNKNOWN: u32 = 0x400;
    pub const IGNORE_ROOT_REV_UNKNOWN: u32 = 0x800;
    pub const IGNORE_ALL_REV_UNKNOWN: u32 = 0xF00;
}

/// `SSL_EXTRA_CERT_CHAIN_POLICY_PARA.fdwChecks` bits (`SECURITY_FLAG_*`).
pub mod ssl_checks {
    pub const IGNORE_REVOCATION: u32 = 0x80;
    pub const IGNORE_UNKNOWN_CA: u32 = 0x100;
    pub const IGNORE_WRONG_USAGE: u32 = 0x200;
    pub const IGNORE_CERT_CN_INVALID: u32 = 0x1000;
    pub const IGNORE_CERT_DATE_INVALID: u32 = 0x2000;
}

pub const CRYPT_E_REVOKED: u32 = 0x8009_2010;
pub const CRYPT_E_NO_REVOCATION_CHECK: u32 = 0x8009_2012;
pub const CRYPT_E_REVOCATION_OFFLINE: u32 = 0x8009_2013;
pub const CERT_E_CN_NO_MATCH: u32 = 0x800B_010F;
pub const TRUST_E_EXPLICIT_DISTRUST: u32 = 0x800B_0111;

/// Whether cert `c`'s own extended key usage allows `p` (absent: yes; a
/// malformed one allows nothing).
fn cert_allows(c: &Cert<'_>, p: &[u8]) -> bool {
    c.allows(p).unwrap_or(false)
}

/// Whether purpose `p` holds for element `i` and every issuer above it,
/// the trusted root's usages included.
fn allowed_from(b: &Built<'_>, i: usize, p: &[u8]) -> bool {
    b.elements()[i..].iter().all(|e| cert_allows(&e.cert, p)) && b.anchor.is_none_or(|a| a.usages.allows(p))
}

/// Mark the elements that do not allow the requested usages
/// (`CERT_TRUST_IS_NOT_VALID_FOR_USAGE`): `wanted` are the OIDs' content
/// octets, `or` is `USAGE_MATCH_TYPE_OR` (any one), else all of them. An
/// element is marked when its own extension (or the root's usages) refuses
/// them; when the chain as a whole does (no requested usage on every
/// certificate) and no element is, the leaf is (inferred).
pub fn apply_usage(b: &mut Built<'_>, wanted: &[&[u8]], or: bool) {
    if wanted.is_empty() || b.elements().is_empty() {
        return;
    }
    let ok = |allows: &dyn Fn(&[u8]) -> bool| {
        if or { wanted.iter().any(|p| allows(p)) } else { wanted.iter().all(|p| allows(p)) }
    };
    let n = b.elements().len();
    let anchor = b.anchor;
    let mut marked = false;
    for (i, e) in b.elements_mut().iter_mut().enumerate() {
        let cert = e.cert;
        let mut fine = ok(&|p| cert_allows(&cert, p));
        if i == n - 1
            && let Some(a) = anchor
        {
            fine &= ok(&|p| a.usages.allows(p));
        }
        if !fine {
            e.error |= error::NOT_VALID_FOR_USAGE;
            marked = true;
        }
    }
    let whole = {
        let b: &Built<'_> = b;
        ok(&|p| allowed_from(b, 0, p))
    };
    if !whole && !marked {
        b.elements_mut()[0].error |= error::NOT_VALID_FOR_USAGE;
    }
}

/// The OIDs of a `SEQUENCE OF OID` encoding.
fn sequence_oids(e: &[u8]) -> impl Iterator<Item = &[u8]> + Clone {
    let content = Tlv::whole(e).and_then(|t| t.expect(tag::SEQUENCE)).map(|t| t.value).unwrap_or(&[]);
    Children::new(content).filter_map(|t| t.ok().and_then(|t| asn1::oid(t).ok()))
}

/// Element `i`'s application usage (`pApplicationUsage`): the purposes its
/// own and every issuer's extended key usage, and the root's usages, all
/// allow, each passed to `f`. `false` when none of them restricts usage
/// (the pointer is NULL: any usage, Learn).
pub fn app_usage<'a>(b: &Built<'a>, i: usize, f: &mut impl FnMut(&'a [u8])) -> bool {
    let els = &b.elements()[i..];
    let source = els.iter().find_map(|e| match e.cert.ext_key_usage() {
        Ok(Some(c)) => Some(Some(c)),
        Ok(None) => None,
        // A malformed extension allows nothing.
        Err(_) => Some(None),
    });
    let mut emit = |p: &'a [u8]| {
        if allowed_from(b, i, p) {
            f(p);
        }
    };
    match source {
        Some(Some(c)) => {
            c.filter_map(|t| t.ok()).for_each(|t| emit(t.value));
            true
        }
        Some(None) => true,
        None => match b.anchor.map(|a| a.usages) {
            Some(Usages::List(l)) => {
                l.iter().for_each(|p| emit(p));
                true
            }
            Some(Usages::Encoded(e)) => {
                sequence_oids(e).for_each(&mut emit);
                true
            }
            Some(Usages::All) | None => false,
        },
    }
}

/// Mark what a revocation check asked by `chain_flags` would read: minwine
/// fetches no CRL and asks no OCSP responder, so each certificate checked
/// is `CERT_TRUST_REVOCATION_STATUS_UNKNOWN | CERT_TRUST_IS_OFFLINE_REVOCATION`
/// (`limit crypt32-revocation`). `END_CERT` checks the leaf, `CHAIN` every
/// certificate, `CHAIN_EXCLUDE_ROOT` all but a reached root.
pub fn apply_revocation(b: &mut Built<'_>, chain_flags: u32) {
    let n = b.elements().len();
    if n == 0 {
        return;
    }
    let reached_root = b.elements()[n - 1].error & error::PARTIAL_CHAIN == 0;
    let upto = if chain_flags & REVOCATION_CHECK_CHAIN != 0 {
        n
    } else if chain_flags & REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT != 0 {
        if reached_root && n > 1 { n - 1 } else { n }
    } else if chain_flags & REVOCATION_CHECK_END_CERT != 0 {
        1
    } else {
        0
    };
    for e in &mut b.elements_mut()[..upto] {
        e.error |= error::REVOCATION_STATUS_UNKNOWN | error::OFFLINE_REVOCATION;
    }
}

/// The base policy's verdict over the elements' error bits (leaf first):
/// `(dwError, element index)` of the first failure, `None` when the chain
/// passes. The order of the checks is inferred (D739's order, then
/// revocation); `policy_flags` are `CERT_CHAIN_POLICY_PARA.dwFlags`.
pub fn base(errors: &[u32], policy_flags: u32) -> Option<(u32, usize)> {
    let f = |bit: u32| policy_flags & bit != 0;
    let find = |bit: u32| errors.iter().position(|e| e & bit != 0);
    let checks: [(u32, bool, u32); 9] = [
        (error::NOT_SIGNATURE_VALID, false, status::TRUST_E_CERT_SIGNATURE),
        (error::REVOKED, false, CRYPT_E_REVOKED),
        (error::EXPLICIT_DISTRUST, false, TRUST_E_EXPLICIT_DISTRUST),
        (error::UNTRUSTED_ROOT, f(flags::ALLOW_UNKNOWN_CA), status::CERT_E_UNTRUSTEDROOT),
        (error::PARTIAL_CHAIN, false, status::CERT_E_CHAINING),
        (error::CYCLIC, false, status::CERT_E_CHAINING),
        (error::NOT_TIME_VALID, f(flags::IGNORE_NOT_TIME_VALID), status::CERT_E_EXPIRED),
        (error::NOT_VALID_FOR_USAGE, f(flags::IGNORE_WRONG_USAGE), status::CERT_E_WRONG_USAGE),
        (
            error::INVALID_BASIC_CONSTRAINTS,
            f(flags::IGNORE_INVALID_BASIC_CONSTRAINTS),
            status::TRUST_E_BASIC_CONSTRAINTS,
        ),
    ];
    for (bit, ignored, code) in checks {
        if !ignored && let Some(i) = find(bit) {
            return Some((code, i));
        }
    }
    let n = errors.len();
    for (i, e) in errors.iter().enumerate() {
        if e & error::REVOCATION_STATUS_UNKNOWN == 0 {
            continue;
        }
        // The leaf is the end certificate, a reached root the last one;
        // the rest are CAs.
        let reached_root = errors[n - 1] & error::PARTIAL_CHAIN == 0;
        let ignore = if i == 0 {
            flags::IGNORE_END_REV_UNKNOWN
        } else if i == n - 1 && reached_root {
            flags::IGNORE_ROOT_REV_UNKNOWN
        } else {
            flags::IGNORE_CA_REV_UNKNOWN
        };
        if !f(ignore) {
            let code = if e & error::OFFLINE_REVOCATION != 0 {
                CRYPT_E_REVOCATION_OFFLINE
            } else {
                CRYPT_E_NO_REVOCATION_CHECK
            };
            return Some((code, i));
        }
    }
    None
}

/// The policy flags an SSL policy's `fdwChecks` adds (inferred: each
/// `SECURITY_FLAG_IGNORE_*` as the base policy's ignore flag of the same
/// failure).
pub fn ssl_flags(fdw_checks: u32) -> u32 {
    let mut f = 0;
    if fdw_checks & ssl_checks::IGNORE_REVOCATION != 0 {
        f |= flags::IGNORE_ALL_REV_UNKNOWN;
    }
    if fdw_checks & ssl_checks::IGNORE_UNKNOWN_CA != 0 {
        f |= flags::ALLOW_UNKNOWN_CA;
    }
    if fdw_checks & ssl_checks::IGNORE_WRONG_USAGE != 0 {
        f |= flags::IGNORE_WRONG_USAGE;
    }
    if fdw_checks & ssl_checks::IGNORE_CERT_DATE_INVALID != 0 {
        f |= flags::IGNORE_NOT_TIME_VALID;
    }
    f
}

/// The longest DNS name compared, in units.
const MAX_DNS: usize = 255;

fn lower(u: u16) -> u16 {
    if (u16::from(b'A')..=u16::from(b'Z')).contains(&u) { u + 32 } else { u }
}

/// Whether the certificate name `pattern` matches the host name `host`
/// (both without a trailing dot, case ignored in ASCII): equal, or
/// `*.rest` with `*` standing for the host's whole first label and `rest`
/// having at least two labels (RFC 6125 §6.4.3; the two-label rule is
/// inferred).
fn dns_match(pattern: &[u16], host: &[u16]) -> bool {
    let eq = |a: &[u16], b: &[u16]| a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| lower(x) == lower(y));
    let dot = u16::from(b'.');
    if let [star, d, rest @ ..] = pattern
        && *star == u16::from(b'*')
        && *d == dot
    {
        if !rest.contains(&dot) || rest.is_empty() {
            return false;
        }
        return match host.iter().position(|&u| u == dot) {
            Some(at) if at > 0 => eq(rest, &host[at + 1..]),
            _ => false,
        };
    }
    eq(pattern, host)
}

/// Whether the SSL policy's `pwszServerName` names `cert`: one of the
/// subject alternative name's DNS names, or its subject's common name when
/// it has none (`CertGetNameString`'s DNS type with all names, D739 §3).
/// IP addresses are compared as text with the same names
/// (`limit crypt32-ssl-names`).
pub fn ssl_name_matches(cert: &Cert<'_>, server: &[u16]) -> bool {
    let host = match server {
        [h @ .., last] if *last == u16::from(b'.') => h,
        h => h,
    };
    if host.is_empty() {
        return false;
    }
    let mut buf = [0u16; MAX_DNS];
    let mut len = 0usize;
    let mut long = false;
    let mut hit = false;
    name::get_name_string(
        cert,
        name::CERT_NAME_DNS_TYPE,
        name::CERT_NAME_SEARCH_ALL_NAMES_FLAG,
        Para::None,
        &mut |u| {
            if u == 0 {
                let n = match &buf[..len] {
                    [h @ .., last] if *last == u16::from(b'.') => h,
                    h => h,
                };
                if !long && !n.is_empty() && dns_match(n, host) {
                    hit = true;
                }
                len = 0;
                long = false;
            } else if len < MAX_DNS {
                buf[len] = u;
                len += 1;
            } else {
                long = true;
            }
        },
    );
    hit
}
