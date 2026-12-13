//! PEM certificate bundles (D863): the host's CA bundle, as distributions
//! ship it, read by `minwine run` into the prefix's `AuthRoot` store.

/// Where distributions put their TLS bundle, in the order tried (the first
/// that exists wins, after `SSL_CERT_FILE`): Debian and Ubuntu (Arch links
/// it too); Fedora and RHEL; openSUSE; Arch; Alpine and others.
pub const HOST_BUNDLES: [&str; 5] = [
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ca-certificates/extracted/tls-ca-bundle.pem",
    "/etc/ssl/cert.pem",
];

const BEGIN: &[u8] = b"-----BEGIN CERTIFICATE-----";
const END: &[u8] = b"-----END CERTIFICATE-----";

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The base64 bodies of `text`'s `CERTIFICATE` blocks, in order. Other
/// blocks are skipped; an unterminated block ends the text.
pub fn certificate_blocks(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = text;
    core::iter::from_fn(move || {
        let b = find(rest, BEGIN)?;
        let body = &rest[b + BEGIN.len()..];
        let e = find(body, END)?;
        rest = &body[e + END.len()..];
        Some(&body[..e])
    })
}

/// The value of one base64 digit.
fn digit(c: u8) -> Option<u32> {
    Some(u32::from(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    }))
}

/// The bytes of RFC 4648 base64 `text` (whitespace between digits
/// allowed) into `out`: their length, or `None` if `text` is not base64 or
/// `out` is too small.
pub fn base64_decode(text: &[u8], out: &mut [u8]) -> Option<usize> {
    let (mut acc, mut bits, mut pad, mut n) = (0u32, 0u32, 0usize, 0usize);
    for &c in text.iter().filter(|c| !c.is_ascii_whitespace()) {
        if c == b'=' {
            pad += 1;
            continue;
        }
        if pad > 0 {
            return None;
        }
        acc = (acc << 6) | digit(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            *out.get_mut(n)? = (acc >> bits) as u8;
            n += 1;
            acc &= (1 << bits) - 1;
        }
    }
    (pad <= 2 && acc == 0).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(text: &[u8]) -> Option<std::vec::Vec<u8>> {
        let mut out = [0u8; 64];
        base64_decode(text, &mut out).map(|n| out[..n].to_vec())
    }

    #[test]
    fn base64_with_whitespace_and_padding() {
        assert_eq!(decode(b"TWFu\r\nTWE=").unwrap(), b"ManMa");
        assert_eq!(decode(b"TQ==").unwrap(), b"M");
        assert_eq!(decode(b"").unwrap(), b"");
        assert_eq!(decode(b"TQ==TQ=="), None, "data after the padding");
        assert_eq!(decode(b"T!=="), None);
        assert_eq!(decode(b"TR=="), None, "bits left over");
        assert_eq!(base64_decode(b"TWFu", &mut [0u8; 2]), None, "too small");
    }

    #[test]
    fn certificate_blocks_only() {
        let text = b"x\n-----BEGIN CERTIFICATE-----\nAA==\n-----END CERTIFICATE-----\n\
            -----BEGIN PRIVATE KEY-----\nBB==\n-----END PRIVATE KEY-----\n\
            -----BEGIN CERTIFICATE-----\nCC==\n-----END CERTIFICATE-----\n-----BEGIN CERTIFICATE-----\nDD";
        let got: std::vec::Vec<&[u8]> = certificate_blocks(text).collect();
        assert_eq!(got, [&b"\nAA==\n"[..], &b"\nCC==\n"[..]]);
    }
}
