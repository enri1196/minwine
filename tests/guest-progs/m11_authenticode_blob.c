// level: kernel32-only
// link: crypt32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, D1027: Hogwarts Legacy's check of steam_api64.dll's Authenticode
// signature, as its Proton trace shows it, on t46_trust's signed image
// (valid.bin, made by `cargo test -p certs fixtures`; its leaf signs with
// P-256 under an RSA root).
//
// - The crypt32 functions it calls, resolved with GetProcAddress, then its
//   walk: the image's WIN_CERTIFICATE read by hand and passed as a blob,
//   padding and all, to CryptQueryObject(CERT_QUERY_OBJECT_BLOB,
//   CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED); CryptMsgGetParam's signer count
//   and signer; CertFindCertificateInStore(CERT_FIND_SUBJECT_CERT);
//   CryptMsgControl(CMSG_CTRL_VERIFY_SIGNATURE_EX); CMSG_CONTENT_PARAM; and
//   CryptDecodeObjectEx(SPC_INDIRECT_DATA_OBJID, CRYPT_DECODE_ALLOC_FLAG).
// - Then the file query it makes after (CERT_QUERY_OBJECT_FILE with the
//   embedded and the plain flags), CryptMsgControl's other signer types and
//   CMSG_CTRL_VERIFY_SIGNATURE, a changed signature, CertFindExtension and
//   CryptHashCertificate2.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Learn's rules; the
// ones D1027 calls inferred (the statuses of bad arguments, of an index past
// the last signer, of an unknown control type, of a blob that is no
// message, of a key that does not match, CryptHashCertificate2's size
// protocol) are minwine's reading, and no native run has been made, so there
// are no goldens.

#include "k32.h"
#include <wincrypt.h>
#include <wintrust.h>
#include <mssip.h>

#define ENC (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING)

static int failures;

// Values compare as 32-bit words (BOOL, DWORD, LONG and HRESULT alike).
static void expect(const char *name, long long got, long long want) {
    got = (unsigned)got;
    want = (unsigned)want;
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static int asame(const char *a, const char *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

static int bsame(const BYTE *a, const BYTE *b, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static DWORD read_all(const char *name, BYTE *buf, DWORD cap) {
    HANDLE h = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD got = 0;
    ReadFile(h, buf, cap, &got, 0);
    CloseHandle(h);
    return got;
}

static void resolved(void) {
    static const char *const names[] = {
        "CryptQueryObject",  "CryptMsgGetParam",    "CryptMsgControl",  "CryptMsgClose",
        "CertFindCertificateInStore", "CertFreeCertificateContext", "CertCloseStore", "CryptDecodeObjectEx",
        "CertGetNameStringW", "CertFindExtension", "CryptHashCertificate2",
    };
    HMODULE m = LoadLibraryExW(L"crypt32.dll", 0, LOAD_LIBRARY_SEARCH_SYSTEM32);
    expect("crypt32", m != 0, 1);
    for (unsigned i = 0; i < sizeof names / sizeof *names; i++) {
        if (!m || !GetProcAddress(m, names[i])) {
            failures++;
            out("FAIL resolve ");
            out(names[i]);
            out("\n");
        }
    }
}

static BYTE file[16384];
static DWORD file_len;
// The WIN_CERTIFICATE's bCertificate: its length with the padding the
// directory entry counts, and the DER's own.
static BYTE *sig;
static DWORD sig_padded, sig_der;

static void find_signature(void) {
    file_len = read_all("valid.exe", file, sizeof file);
    expect("read", file_len > 1024, 1);
    DWORD pe = *(DWORD *)(file + 0x3C);
    WORD magic = *(WORD *)(file + pe + 24);
    expect("pe32plus", magic, 0x20B);
    IMAGE_DATA_DIRECTORY *dir = (IMAGE_DATA_DIRECTORY *)(file + pe + 24 + 112 + 4 * 8);
    WIN_CERTIFICATE *wc = (WIN_CERTIFICATE *)(file + dir->VirtualAddress);
    expect("cert-type", wc->wCertificateType, WIN_CERT_TYPE_PKCS_SIGNED_DATA);
    sig = wc->bCertificate;
    sig_padded = dir->Size - 8;
    sig_der = 4 + (sig[2] << 8 | sig[3]);
    expect("der-head", sig[0] == 0x30 && sig[1] == 0x82, 1);
    expect("der-in-entry", sig_der <= sig_padded && sig_der <= wc->dwLength - 8, 1);
}

static BOOL query_blob(BYTE *pb, DWORD cb, DWORD flags, DWORD *ct, HCERTSTORE *store, HCRYPTMSG *msg) {
    CRYPT_DATA_BLOB blob = {cb, pb};
    DWORD enc = 0, fmt = 0;
    BOOL ok = CryptQueryObject(CERT_QUERY_OBJECT_BLOB, &blob, flags, CERT_QUERY_FORMAT_FLAG_BINARY, 0, &enc, ct, &fmt,
                               store, msg, 0);
    if (ok) {
        expect("query-enc", enc, ENC);
        expect("query-fmt", fmt, CERT_QUERY_FORMAT_BINARY);
    }
    return ok;
}

static BOOL control_ex(HCRYPTMSG msg, DWORD index, DWORD type, void *signer) {
    CMSG_CTRL_VERIFY_SIGNATURE_EX_PARA p = {0};
    p.cbSize = sizeof p;
    p.dwSignerIndex = index;
    p.dwSignerType = type;
    p.pvSigner = signer;
    return CryptMsgControl(msg, 0, CMSG_CTRL_VERIFY_SIGNATURE_EX, &p);
}

static void check_indirect(SIP_INDIRECT_DATA *d, BYTE *content, DWORD n) {
    expect("indirect-type", asame(d->Data.pszObjId, SPC_PE_IMAGE_DATA_OBJID), 1);
    expect("indirect-value", d->Data.Value.cbData > 0 && d->Data.Value.pbData[0] == 0x30, 1);
    expect("indirect-alg", asame(d->DigestAlgorithm.pszObjId, szOID_NIST_sha256), 1);
    expect("indirect-digest-len", d->Digest.cbData, 32);
    // The digest is the content's last element's octets.
    expect("indirect-digest", d->Digest.cbData == 32 && bsame(d->Digest.pbData, content + n - 32, 32), 1);
}

static void the_game_walk(void) {
    find_signature();
    DWORD ct = 0;
    HCERTSTORE store = 0;
    HCRYPTMSG msg = 0;
    // As the game passes it: the entry's length, padding included.
    expect("query-blob", query_blob(sig, sig_padded, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED, &ct, &store, &msg), 1);
    if (!msg)
        return;
    expect("query-blob-type", ct, CERT_QUERY_CONTENT_PKCS7_SIGNED);
    DWORD count = 0, size = sizeof count;
    expect("signer-count", CryptMsgGetParam(msg, CMSG_SIGNER_COUNT_PARAM, 0, &count, &size), 1);
    expect("signer-count-n", count, 1);
    size = 0;
    expect("signer-size", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &size), 1);
    CMSG_SIGNER_INFO *si = HeapAlloc(GetProcessHeap(), 0, size);
    expect("signer", CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, si, &size), 1);
    CERT_INFO ci = {0};
    ci.Issuer = si->Issuer;
    ci.SerialNumber = si->SerialNumber;
    PCCERT_CONTEXT ctx = CertFindCertificateInStore(store, ENC, 0, CERT_FIND_SUBJECT_CERT, &ci, 0);
    expect("find", ctx != 0, 1);
    if (!ctx)
        return;

    // CMSG_CTRL_VERIFY_SIGNATURE_EX with each signer type.
    expect("verify-cert", control_ex(msg, 0, CMSG_VERIFY_SIGNER_CERT, (void *)ctx), 1);
    expect("verify-pubkey", control_ex(msg, 0, CMSG_VERIFY_SIGNER_PUBKEY, &ctx->pCertInfo->SubjectPublicKeyInfo), 1);
    CERT_CHAIN_ELEMENT el = {0};
    el.cbSize = sizeof el;
    el.pCertContext = ctx;
    PCERT_CHAIN_ELEMENT els[1] = {&el};
    CERT_SIMPLE_CHAIN sc = {0};
    sc.cbSize = sizeof sc;
    sc.cElement = 1;
    sc.rgpElement = els;
    PCERT_SIMPLE_CHAIN chains[1] = {&sc};
    CERT_CHAIN_CONTEXT cc = {0};
    cc.cbSize = sizeof cc;
    cc.cChain = 1;
    cc.rgpChain = chains;
    expect("verify-chain", control_ex(msg, 0, CMSG_VERIFY_SIGNER_CHAIN, &cc), 1);
    // CMSG_CTRL_VERIFY_SIGNATURE: the signer's CERT_INFO.
    expect("verify-info", CryptMsgControl(msg, 0, CMSG_CTRL_VERIFY_SIGNATURE, ctx->pCertInfo), 1);

    // Another key: the root's (RSA, for a P-256 signature).
    PCCERT_CONTEXT other = 0, c = 0;
    while ((c = CertEnumCertificatesInStore(store, c)) != 0)
        if (c->cbCertEncoded != ctx->cbCertEncoded || !bsame(c->pbCertEncoded, ctx->pbCertEncoded, c->cbCertEncoded))
            other = CertDuplicateCertificateContext(c);
    expect("other", other != 0, 1);
    if (other) {
        SetLastError(0);
        expect("verify-other", control_ex(msg, 0, CMSG_VERIFY_SIGNER_CERT, (void *)other), 0);
        expect("verify-other-error", GetLastError() != 0, 1);
        // Its CERT_INFO names no signer (Learn: CRYPT_E_SIGNER_NOT_FOUND).
        SetLastError(0);
        expect("verify-info-other", CryptMsgControl(msg, 0, CMSG_CTRL_VERIFY_SIGNATURE, other->pCertInfo), 0);
        expect("verify-info-other-error", GetLastError(), CRYPT_E_SIGNER_NOT_FOUND);
        CertFreeCertificateContext(other);
    }

    // Bad arguments (inferred).
    SetLastError(0);
    expect("verify-index", control_ex(msg, 1, CMSG_VERIFY_SIGNER_CERT, (void *)ctx), 0);
    expect("verify-index-error", GetLastError(), CRYPT_E_INVALID_INDEX);
    SetLastError(0);
    expect("verify-type", control_ex(msg, 0, 9, (void *)ctx), 0);
    expect("verify-type-error", GetLastError(), E_INVALIDARG);
    SetLastError(0);
    expect("verify-null-para", CryptMsgControl(msg, 0, CMSG_CTRL_VERIFY_SIGNATURE_EX, 0), 0);
    expect("verify-null-para-error", GetLastError(), E_INVALIDARG);
    CMSG_CTRL_VERIFY_SIGNATURE_EX_PARA small = {0};
    small.dwSignerType = CMSG_VERIFY_SIGNER_CERT;
    small.pvSigner = (void *)ctx;
    SetLastError(0);
    expect("verify-cbsize", CryptMsgControl(msg, 0, CMSG_CTRL_VERIFY_SIGNATURE_EX, &small), 0);
    expect("verify-cbsize-error", GetLastError(), E_INVALIDARG);
    SetLastError(0);
    expect("control-unknown", CryptMsgControl(msg, 0, 99, ctx->pCertInfo), 0);
    expect("control-unknown-error", GetLastError(), CRYPT_E_CONTROL_TYPE);

    // The content: Authenticode's SpcIndirectDataContent, whole.
    size = 0;
    expect("content-size", CryptMsgGetParam(msg, CMSG_CONTENT_PARAM, 0, 0, &size), 1);
    BYTE *content = HeapAlloc(GetProcessHeap(), 0, size);
    DWORD n = size;
    expect("content", CryptMsgGetParam(msg, CMSG_CONTENT_PARAM, 0, content, &n), 1);
    expect("content-n", n, size);
    expect("content-seq", content[0], 0x30);
    char inner[64];
    n = sizeof inner;
    expect("inner-type", CryptMsgGetParam(msg, CMSG_INNER_CONTENT_TYPE_PARAM, 0, inner, &n), 1);
    expect("inner-type-n", n, sizeof SPC_INDIRECT_DATA_OBJID);
    expect("inner-type-oid", asame(inner, SPC_INDIRECT_DATA_OBJID), 1);

    // Decoded as the game does, into a LocalAlloc block.
    SIP_INDIRECT_DATA *d = 0;
    DWORD cb = 0;
    expect("decode", CryptDecodeObjectEx(ENC, SPC_INDIRECT_DATA_OBJID, content, size, CRYPT_DECODE_ALLOC_FLAG, 0, &d, &cb),
           1);
    expect("decode-size", cb >= sizeof *d, 1);
    if (d) {
        check_indirect(d, content, size);
        expect("decode-free", LocalFree(d) == 0, 1);
    }
    // By struct number, in the size protocol: the pointers lie in the buffer.
    cb = 0;
    expect("decode-2003-size", CryptDecodeObjectEx(ENC, SPC_INDIRECT_DATA_CONTENT_STRUCT, content, size, 0, 0, 0, &cb), 1);
    BYTE *buf = HeapAlloc(GetProcessHeap(), 0, cb);
    DWORD have = cb - 1;
    SetLastError(0);
    expect("decode-2003-short", CryptDecodeObject(ENC, SPC_INDIRECT_DATA_CONTENT_STRUCT, content, size, 0, buf, &have), 0);
    expect("decode-2003-short-error", GetLastError(), ERROR_MORE_DATA);
    expect("decode-2003-short-n", have, cb);
    expect("decode-2003", CryptDecodeObject(ENC, SPC_INDIRECT_DATA_CONTENT_STRUCT, content, size, 0, buf, &have), 1);
    d = (SIP_INDIRECT_DATA *)buf;
    check_indirect(d, content, size);
    expect("decode-2003-inside",
           (BYTE *)d->Digest.pbData > buf && (BYTE *)d->Digest.pbData + 32 <= buf + cb &&
               (BYTE *)d->Data.pszObjId > buf && (BYTE *)d->Data.pszObjId < buf + cb,
           1);
    // Not an SpcIndirectDataContent (inferred: CRYPT_E_ASN1_BADTAG).
    BYTE junk[] = {0x04, 0x01, 0x00};
    SetLastError(0);
    expect("decode-junk", CryptDecodeObjectEx(ENC, SPC_INDIRECT_DATA_OBJID, junk, sizeof junk, 0, 0, 0, &cb), 0);
    expect("decode-junk-error", GetLastError(), CRYPT_E_ASN1_BADTAG);
    HeapFree(GetProcessHeap(), 0, buf);
    HeapFree(GetProcessHeap(), 0, content);
    HeapFree(GetProcessHeap(), 0, si);

    // CertFindExtension on the leaf's extensions.
    PCERT_INFO info = ctx->pCertInfo;
    PCERT_EXTENSION eku = CertFindExtension(szOID_ENHANCED_KEY_USAGE, info->cExtension, info->rgExtension);
    expect("ext-eku", eku != 0, 1);
    expect("ext-eku-oid", eku && asame(eku->pszObjId, szOID_ENHANCED_KEY_USAGE), 1);
    expect("ext-eku-in-array", eku >= info->rgExtension && eku < info->rgExtension + info->cExtension, 1);
    expect("ext-ski", CertFindExtension(szOID_SUBJECT_KEY_IDENTIFIER, info->cExtension, info->rgExtension) != 0, 1);
    expect("ext-absent", CertFindExtension("1.2.3.4", info->cExtension, info->rgExtension) == 0, 1);
    expect("ext-prefix", CertFindExtension("2.5.29", info->cExtension, info->rgExtension) == 0, 1);
    expect("ext-none", CertFindExtension(szOID_ENHANCED_KEY_USAGE, 0, info->rgExtension) == 0, 1);

    // CryptHashCertificate2: the certificate's SHA-1 is its hash property.
    BYTE h[64], p[64];
    DWORD hn = 0, pn = sizeof p;
    expect("hash2-size", CryptHashCertificate2(L"SHA1", 0, 0, ctx->pbCertEncoded, ctx->cbCertEncoded, 0, &hn), 1);
    expect("hash2-size-n", hn, 20);
    hn = sizeof h;
    expect("hash2-sha1", CryptHashCertificate2(L"SHA1", 0, 0, ctx->pbCertEncoded, ctx->cbCertEncoded, h, &hn), 1);
    expect("hash2-sha1-n", hn, 20);
    expect("hash-prop", CertGetCertificateContextProperty(ctx, CERT_SHA1_HASH_PROP_ID, p, &pn), 1);
    expect("hash2-sha1-same", pn == 20 && bsame(h, p, 20), 1);
    static const BYTE abc256[32] = {0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40,
                                    0xde, 0x5d, 0xae, 0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17,
                                    0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad};
    hn = sizeof h;
    expect("hash2-sha256", CryptHashCertificate2(L"SHA256", 0, 0, (const BYTE *)"abc", 3, h, &hn), 1);
    expect("hash2-sha256-n", hn, 32);
    expect("hash2-sha256-kat", bsame(h, abc256, 32), 1);
    hn = 31;
    SetLastError(0);
    expect("hash2-short", CryptHashCertificate2(L"SHA256", 0, 0, (const BYTE *)"abc", 3, h, &hn), 0);
    expect("hash2-short-error", GetLastError(), ERROR_MORE_DATA);
    expect("hash2-short-n", hn, 32);
    hn = sizeof h;
    SetLastError(0);
    expect("hash2-unknown", CryptHashCertificate2(L"NOT-A-HASH", 0, 0, (const BYTE *)"abc", 3, h, &hn), 0);
    expect("hash2-unknown-error", GetLastError() != 0, 1);

    CertFreeCertificateContext(ctx);
    expect("msg-close", CryptMsgClose(msg), 1);
    expect("store-close", CertCloseStore(store, 0), 1);
}

static void queries(void) {
    DWORD ct = 0;
    HCERTSTORE store = 0;
    HCRYPTMSG msg = 0;
    // The DER alone, and with both flags: the plain message.
    expect("query-exact", query_blob(sig, sig_der, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED, &ct, &store, &msg), 1);
    if (msg) {
        CryptMsgClose(msg);
        CertCloseStore(store, 0);
    }
    msg = 0;
    DWORD both = CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED | CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED;
    expect("query-both", query_blob(sig, sig_padded, both, &ct, &store, &msg), 1);
    expect("query-both-type", ct, CERT_QUERY_CONTENT_PKCS7_SIGNED);
    if (msg) {
        CryptMsgClose(msg);
        CertCloseStore(store, 0);
    }
    // The file, as the game queries it after: the embedded signature.
    DWORD enc = 0, fmt = 0;
    msg = 0;
    BOOL ok = CryptQueryObject(CERT_QUERY_OBJECT_FILE, L"valid.exe", both, CERT_QUERY_FORMAT_FLAG_BINARY, 0, &enc, &ct,
                               &fmt, &store, &msg, 0);
    expect("query-file", ok, 1);
    expect("query-file-type", ct, CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED);
    if (ok) {
        DWORD count = 0, size = sizeof count;
        expect("file-signer-count", CryptMsgGetParam(msg, CMSG_SIGNER_COUNT_PARAM, 0, &count, &size), 1);
        expect("file-signer-count-n", count, 1);
        CryptMsgClose(msg);
        CertCloseStore(store, 0);
    }
    // A PE is not a PKCS #7 message (inferred: CRYPT_E_NO_MATCH).
    SetLastError(0);
    ok = CryptQueryObject(CERT_QUERY_OBJECT_FILE, L"valid.exe", CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED,
                          CERT_QUERY_FORMAT_FLAG_BINARY, 0, 0, 0, 0, 0, 0, 0);
    expect("query-file-plain", ok, 0);
    expect("query-file-plain-error", GetLastError(), CRYPT_E_NO_MATCH);
    BYTE junk[] = {'j', 'u', 'n', 'k'};
    SetLastError(0);
    expect("query-junk", query_blob(junk, sizeof junk, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED, &ct, 0, 0), 0);
    expect("query-junk-error", GetLastError(), CRYPT_E_NO_MATCH);
    CRYPT_DATA_BLOB null_data = {16, 0};
    SetLastError(0);
    ok = CryptQueryObject(CERT_QUERY_OBJECT_BLOB, &null_data, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED,
                          CERT_QUERY_FORMAT_FLAG_BINARY, 0, 0, 0, 0, 0, 0, 0);
    expect("query-null-data", ok, 0);
    expect("query-null-data-error", GetLastError(), E_INVALIDARG);
}

// The signature's last octet changed: the message still decodes, and its
// check fails (Learn: the signature's status).
static void changed_signature(void) {
    static BYTE copy[8192];
    if (sig_padded > sizeof copy)
        return;
    for (DWORD i = 0; i < sig_padded; i++)
        copy[i] = sig[i];
    copy[sig_der - 1] ^= 1;
    DWORD ct = 0;
    HCERTSTORE store = 0;
    HCRYPTMSG msg = 0;
    expect("changed-query", query_blob(copy, sig_padded, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED, &ct, &store, &msg), 1);
    if (!msg)
        return;
    CMSG_SIGNER_INFO *si = 0;
    DWORD size = 0;
    CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, 0, &size);
    si = HeapAlloc(GetProcessHeap(), 0, size);
    CryptMsgGetParam(msg, CMSG_SIGNER_INFO_PARAM, 0, si, &size);
    CERT_INFO ci = {0};
    ci.Issuer = si->Issuer;
    ci.SerialNumber = si->SerialNumber;
    PCCERT_CONTEXT ctx = CertFindCertificateInStore(store, ENC, 0, CERT_FIND_SUBJECT_CERT, &ci, 0);
    expect("changed-find", ctx != 0, 1);
    if (ctx) {
        SetLastError(0);
        expect("changed-verify", control_ex(msg, 0, CMSG_VERIFY_SIGNER_CERT, (void *)ctx), 0);
        expect("changed-verify-error", GetLastError(), NTE_BAD_SIGNATURE);
        CertFreeCertificateContext(ctx);
    }
    HeapFree(GetProcessHeap(), 0, si);
    CryptMsgClose(msg);
    CertCloseStore(store, 0);
}

void entry(void) {
    resolved();
    the_game_walk();
    queries();
    changed_signature();
    out(failures ? "m11 authenticode blob: failures\n" : "m11 authenticode blob: ok\n");
    ExitProcess(failures);
}
