//! Certificates that no chain may go through, whatever root it ends at
//! (D1635).

use crate::cert::Cert;
use crate::crypto::{Crypto, HashAlg};

/// A certificate's SHA-1 thumbprint.
type Thumbprint = [u8; 20];

/// The certificates that Microsoft Security Advisory 2718704 of June 2012 put in
/// Windows' store of untrusted certificates, with the thumbprints of its table
/// (<https://learn.microsoft.com/en-us/security-updates/securityadvisories/2012/2718704>).
/// The signer of the Flame malware's false Windows Update led through such an
/// authority to Microsoft Root Authority, one of the pinned roots.
const UNTRUSTED: [Thumbprint; 3] = [
    // Microsoft Enforced Licensing Intermediate PCA, of Microsoft Root Authority.
    [
        0x2a, 0x83, 0xe9, 0x02, 0x05, 0x91, 0xa5, 0x5f, 0xc6, 0xdd, 0xad, 0x3f, 0xb1, 0x02, 0x79, 0x4c, 0x52, 0xb2,
        0x4e, 0x70,
    ],
    // The other of that name.
    [
        0x3a, 0x85, 0x00, 0x44, 0xd8, 0xa1, 0x95, 0xcd, 0x40, 0x1a, 0x68, 0x0c, 0x01, 0x2c, 0xb0, 0xa3, 0xb5, 0xf8,
        0xdc, 0x08,
    ],
    // Microsoft Enforced Licensing Registration Authority CA (SHA1), of
    // Microsoft Root Certificate Authority.
    [
        0xfa, 0x66, 0x60, 0xa9, 0x4a, 0xb4, 0x5f, 0x6a, 0x88, 0xc0, 0xd7, 0x87, 0x4d, 0x89, 0xa8, 0x63, 0xd7, 0x4d,
        0xee, 0x97,
    ],
];

/// Is `cert` one of [`UNTRUSTED`]? One whose thumbprint cannot be made is.
pub(crate) fn is_untrusted(crypto: &mut impl Crypto, cert: &Cert<'_>) -> bool {
    crypto.digest(HashAlg::Sha1, &[cert.raw]).is_none_or(|d| {
        let listed = UNTRUSTED.iter().any(|t| t == d.as_bytes());
        #[cfg(test)]
        let listed = listed || crate::tests::distrust::is_listed(d.as_bytes());
        listed
    })
}
