#!/usr/bin/env python3
"""Sign a PE file with a throwaway self-signed certificate (Authenticode).

For the M11 three-games native run (.github/workflows/m11-three-games-windows.yml,
tests/guest-progs/m11_signature_probe.c): the probe needs a file with an
embedded signature whose certificate is known and not Microsoft's. This
script makes one with the Python standard library and the `openssl` command
only (no new dependency):

  sign.py <unsigned.exe> <signed.exe> <work dir>

It writes into <work dir> a 2048-bit RSA key and a self-signed certificate
(CN "minwine probe signer", O "minwine probe", extended key usage code
signing, valid from now for 30 days), then <signed.exe>: the input padded to
8 bytes, with a WIN_CERTIFICATE (revision 0x200, type PKCS_SIGNED_DATA)
holding a PKCS #7 SignedData over an SpcIndirectDataContent with the
file's SHA-256 Authenticode digest (the PE checksum field, the certificate
table directory entry and the certificate table left out), signed
attributes contentType, messageDigest, SpcSpOpusInfo and SpcStatementType
(individual), and the PE checksum recomputed. It then checks its own work:
the digest of the signed file against the one it signed, and the RSA
signature over the attributes with `openssl dgst -verify`.

Written from the Authenticode PE format specification (Microsoft) and
PKCS #7 (RFC 2315); no code from other signers.
"""

import hashlib
import os
import struct
import subprocess
import sys

OID_SHA256 = "2.16.840.1.101.3.4.2.1"
OID_RSA = "1.2.840.113549.1.1.1"
OID_SIGNED_DATA = "1.2.840.113549.1.7.2"
OID_CONTENT_TYPE = "1.2.840.113549.1.9.3"
OID_MESSAGE_DIGEST = "1.2.840.113549.1.9.4"
OID_SPC_INDIRECT = "1.3.6.1.4.1.311.2.1.4"
OID_SPC_PE_IMAGE = "1.3.6.1.4.1.311.2.1.15"
OID_SPC_OPUS = "1.3.6.1.4.1.311.2.1.12"
OID_SPC_STATEMENT = "1.3.6.1.4.1.311.2.1.11"
OID_SPC_INDIVIDUAL = "1.3.6.1.4.1.311.2.1.21"


def length(n):
    if n < 0x80:
        return bytes([n])
    b = n.to_bytes((n.bit_length() + 7) // 8, "big")
    return bytes([0x80 | len(b)]) + b


def tlv(tag, content):
    return bytes([tag]) + length(len(content)) + content


def seq(*parts):
    return tlv(0x30, b"".join(parts))


def set_of(*parts):
    return tlv(0x31, b"".join(sorted(parts)))


def oid(dotted):
    v = [int(x) for x in dotted.split(".")]
    out = bytes([40 * v[0] + v[1]])
    for n in v[2:]:
        chunk = [n & 0x7F]
        n >>= 7
        while n:
            chunk.append(0x80 | (n & 0x7F))
            n >>= 7
        out += bytes(reversed(chunk))
    return tlv(0x06, out)


def integer(n):
    b = n.to_bytes(max(1, (n.bit_length() + 8) // 8), "big")
    return tlv(0x02, b)


def octets(b):
    return tlv(0x04, b)


def explicit(n, content):
    return tlv(0xA0 | n, content)


NULL = b"\x05\x00"


def read_tlv(data, at):
    """(tag, content start, content end, next) of the element at `at`."""
    tag = data[at]
    n = data[at + 1]
    at += 2
    if n & 0x80:
        k = n & 0x7F
        n = int.from_bytes(data[at : at + k], "big")
        at += k
    return tag, at, at + n, at + n


def children(data, start, end):
    out = []
    at = start
    while at < end:
        tag, s, e, nxt = read_tlv(data, at)
        out.append((tag, at, s, e, nxt))
        at = nxt
    return out


def issuer_and_serial(cert):
    _, s, e, _ = read_tlv(cert, 0)
    tbs = children(cert, s, e)[0]
    parts = children(cert, tbs[2], tbs[3])
    i = 1 if parts[0][0] == 0xA0 else 0
    serial = parts[i]
    issuer = parts[i + 2]
    return cert[issuer[1] : issuer[4]], cert[serial[1] : serial[4]]


def pe_offsets(data):
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe : pe + 4] != b"PE\0\0":
        sys.exit("not a PE file")
    opt = pe + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    if magic != 0x20B:
        sys.exit("not PE32+")
    checksum = opt + 64
    secdir = opt + 112 + 4 * 8
    return checksum, secdir


def authenticode_digest(data, checksum, secdir, end):
    h = hashlib.sha256()
    h.update(data[:checksum])
    h.update(data[checksum + 4 : secdir])
    h.update(data[secdir + 8 : end])
    return h.digest()


def pe_checksum(data, checksum_at):
    total = 0
    n = len(data)
    padded = data + (b"\0" if n % 2 else b"")
    for i in range(0, len(padded), 2):
        if i == checksum_at or i == checksum_at + 2:
            continue
        total += padded[i] | padded[i + 1] << 8
        total = (total & 0xFFFF) + (total >> 16)
    total = (total & 0xFFFF) + (total >> 16)
    return (total + n) & 0xFFFFFFFF


def openssl(*args, **kw):
    subprocess.run(["openssl", *args], check=True, **kw)


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    src, dst, work = sys.argv[1:]
    os.makedirs(work, exist_ok=True)
    key = os.path.join(work, "key.pem")
    cert_pem = os.path.join(work, "cert.pem")
    cert_der = os.path.join(work, "cert.der")
    openssl(
        "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256", "-days", "30",
        "-keyout", key, "-out", cert_pem,
        "-subj", "/CN=minwine probe signer/O=minwine probe",
        "-addext", "extendedKeyUsage=codeSigning",
        "-addext", "keyUsage=critical,digitalSignature",
        stderr=subprocess.DEVNULL,
    )
    openssl("x509", "-in", cert_pem, "-outform", "DER", "-out", cert_der)
    cert = open(cert_der, "rb").read()

    data = bytearray(open(src, "rb").read())
    checksum, secdir = pe_offsets(data)
    if struct.unpack_from("<II", data, secdir) != (0, 0):
        sys.exit("input is already signed")
    data += b"\0" * ((8 - len(data) % 8) % 8)
    digest = authenticode_digest(bytes(data), checksum, secdir, len(data))

    # SpcIndirectDataContent: SpcPeImageData (flags empty, file
    # <<<Obsolete>>> as a BMPString) and the digest.
    obsolete = "<<<Obsolete>>>".encode("utf-16-be")
    pe_image = seq(tlv(0x03, b"\x00"), explicit(0, explicit(2, tlv(0x80, obsolete))))
    indirect = seq(seq(oid(OID_SPC_PE_IMAGE), pe_image), seq(seq(oid(OID_SHA256), NULL), octets(digest)))
    _, ind_s, ind_e, _ = read_tlv(indirect, 0)
    message_digest = hashlib.sha256(indirect[ind_s:ind_e]).digest()

    attrs = [
        seq(oid(OID_CONTENT_TYPE), set_of(oid(OID_SPC_INDIRECT))),
        seq(oid(OID_MESSAGE_DIGEST), set_of(octets(message_digest))),
        seq(oid(OID_SPC_OPUS), set_of(seq())),
        seq(oid(OID_SPC_STATEMENT), set_of(seq(oid(OID_SPC_INDIVIDUAL)))),
    ]
    signed_attrs = set_of(*attrs)
    attrs_path = os.path.join(work, "attrs.der")
    sig_path = os.path.join(work, "attrs.sig")
    open(attrs_path, "wb").write(signed_attrs)
    openssl("dgst", "-sha256", "-sign", key, "-out", sig_path, attrs_path)
    signature = open(sig_path, "rb").read()

    issuer, serial = issuer_and_serial(cert)
    # [0] IMPLICIT: the SET's tag replaced, its content kept.
    _, sa_s, sa_e, _ = read_tlv(signed_attrs, 0)
    signer_info = seq(
        integer(1),
        seq(issuer, serial),
        seq(oid(OID_SHA256), NULL),
        tlv(0xA0, signed_attrs[sa_s:sa_e]),
        seq(oid(OID_RSA), NULL),
        octets(signature),
    )
    signed_data = seq(
        integer(1),
        set_of(seq(oid(OID_SHA256), NULL)),
        seq(oid(OID_SPC_INDIRECT), explicit(0, indirect)),
        tlv(0xA0, cert),
        set_of(signer_info),
    )
    pkcs7 = seq(oid(OID_SIGNED_DATA), explicit(0, signed_data))

    pad = (8 - len(pkcs7) % 8) % 8
    win_cert = struct.pack("<IHH", 8 + len(pkcs7) + pad, 0x0200, 0x0002) + pkcs7 + b"\0" * pad
    struct.pack_into("<II", data, secdir, len(data), len(win_cert))
    data += win_cert
    struct.pack_into("<I", data, checksum, pe_checksum(bytes(data), checksum))
    open(dst, "wb").write(data)

    # Self-checks: the digest again over the signed file, and the signature.
    at, size = struct.unpack_from("<II", data, secdir)
    again = authenticode_digest(bytes(data), checksum, secdir, at)
    if again != digest or at + size != len(data):
        sys.exit("self-check failed: the signed file's digest differs")
    pub = os.path.join(work, "pub.pem")
    openssl("x509", "-in", cert_pem, "-pubkey", "-noout", stdout=open(pub, "wb"))
    openssl("dgst", "-sha256", "-verify", pub, "-signature", sig_path, attrs_path, stdout=subprocess.DEVNULL)
    print(f"signed {dst}: digest {digest.hex()}, PKCS #7 {len(pkcs7)} bytes, certificate table {len(win_cert)} bytes")


if __name__ == "__main__":
    main()
