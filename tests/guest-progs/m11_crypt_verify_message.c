// level: kernel32-only
// link: crypt32 wintrust advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, God of War Ragnarök's signature checks (D954): crypt32's signed
// messages and the helpers the game imports, and the WinTrust state its
// checks read.
//
// - CryptVerifyMessageSignature on a fixed signed message (CMS, EC P-256,
//   SHA-256, the signer's self-signed certificate in it, made once with
//   OpenSSL; the content "minwine signed message"): the size protocol (NULL
//   buffer, short buffer ERROR_MORE_DATA, exact buffer), the content, the
//   signer's certificate context (its name, CertFreeCertificateContext);
//   CRYPT_E_NO_SIGNER for signer index 1; CRYPT_E_HASH_VALUE for a changed
//   content byte; NTE_BAD_SIGNATURE for a changed signature byte;
//   E_INVALIDARG for a wrong cbSize or a message encoding without PKCS #7;
//   CRYPT_E_ASN1_BADTAG for garbage and CRYPT_E_ASN1_EOD for a cut message
//   (both inferred, D954); on a failure *pcbDecoded 0 and *ppSignerCert
//   NULL (inferred, D954).
// - CryptDecodeObject of PKCS_UTC_TIME and szOID_RSA_signingTime (a
//   FILETIME, the size protocol), CertVerifyTimeValidity (before, inside,
//   after), CryptMemAlloc and CryptMemFree.
// - CertAddStoreToCollection: a memory store's certificates, the one there
//   and one added later, are found through the collection.
// - WinVerifyTrust(WTD_STATEACTION_VERIFY) on t46_trust's stamped image
//   (an RFC 3161 timestamp; the test root trusted through the machine's
//   root store in the registry, as t46_trust does), then
//   WTHelperProvDataFromStateData, WTHelperGetProvSignerFromChain (the
//   signer, its timestamp as countersigner 0 with SGNR_TYPE_TIMESTAMP,
//   inferred, D954) and WTHelperGetProvCertFromChain (the chains, NULL past
//   their ends).
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference, the failure count as the exit code. Where D954 says
// inferred, the expected values are minwine's; no native run yet. Writing
// HKLM needs an administrator on Windows.

#include "k32.h"
#include <wincrypt.h>
#include <wintrust.h>
#include <softpub.h>

#ifndef SGNR_TYPE_TIMESTAMP
#define SGNR_TYPE_TIMESTAMP 0x00000010
#endif

static int failures;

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

static void copy(BYTE *to, const BYTE *from, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        to[i] = from[i];
}

static int bytes_same(const BYTE *a, const char *b, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        if (a[i] != (BYTE)b[i])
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

// The signed message (OpenSSL `cms -sign -nodetach -binary -md sha256`).
static const BYTE message[732] = {
    0x30, 0x82, 0x02, 0xd8, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02, 0xa0,
    0x82, 0x02, 0xc9, 0x30, 0x82, 0x02, 0xc5, 0x02, 0x01, 0x01, 0x31, 0x0d, 0x30, 0x0b, 0x06, 0x09,
    0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x30, 0x25, 0x06, 0x09, 0x2a, 0x86, 0x48,
    0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01, 0xa0, 0x18, 0x04, 0x16, 0x6d, 0x69, 0x6e, 0x77, 0x69, 0x6e,
    0x65, 0x20, 0x73, 0x69, 0x67, 0x6e, 0x65, 0x64, 0x20, 0x6d, 0x65, 0x73, 0x73, 0x61, 0x67, 0x65,
    0xa0, 0x82, 0x01, 0x78, 0x30, 0x82, 0x01, 0x74, 0x30, 0x82, 0x01, 0x1a, 0xa0, 0x03, 0x02, 0x01,
    0x02, 0x02, 0x14, 0x54, 0x92, 0x43, 0x49, 0x16, 0x2b, 0xfa, 0x79, 0xdb, 0x2f, 0x6f, 0xfe, 0x50,
    0x56, 0xa1, 0x12, 0x71, 0x61, 0xc1, 0x20, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d,
    0x04, 0x03, 0x02, 0x30, 0x1f, 0x31, 0x1d, 0x30, 0x1b, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x14,
    0x6d, 0x69, 0x6e, 0x77, 0x69, 0x6e, 0x65, 0x20, 0x6d, 0x65, 0x73, 0x73, 0x61, 0x67, 0x65, 0x20,
    0x74, 0x65, 0x73, 0x74, 0x30, 0x20, 0x17, 0x0d, 0x32, 0x36, 0x30, 0x31, 0x30, 0x31, 0x30, 0x30,
    0x30, 0x30, 0x30, 0x30, 0x5a, 0x18, 0x0f, 0x32, 0x31, 0x32, 0x35, 0x31, 0x32, 0x33, 0x31, 0x32,
    0x33, 0x35, 0x39, 0x35, 0x39, 0x5a, 0x30, 0x1f, 0x31, 0x1d, 0x30, 0x1b, 0x06, 0x03, 0x55, 0x04,
    0x03, 0x0c, 0x14, 0x6d, 0x69, 0x6e, 0x77, 0x69, 0x6e, 0x65, 0x20, 0x6d, 0x65, 0x73, 0x73, 0x61,
    0x67, 0x65, 0x20, 0x74, 0x65, 0x73, 0x74, 0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48,
    0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42,
    0x00, 0x04, 0xe7, 0x9a, 0x61, 0x01, 0x8b, 0x5f, 0x4a, 0x77, 0xa3, 0xa5, 0x8f, 0xf8, 0xed, 0x61,
    0xf5, 0xc7, 0xd6, 0x13, 0x7d, 0xb9, 0x66, 0x90, 0xcf, 0xbf, 0x0c, 0xf4, 0xb7, 0xb8, 0x3f, 0xe7,
    0xb4, 0x6a, 0x88, 0x9f, 0x43, 0x80, 0xc4, 0x56, 0x4f, 0xc0, 0xac, 0x20, 0xa0, 0x63, 0x0e, 0xa8,
    0x80, 0x20, 0x11, 0xa2, 0x03, 0x2f, 0xfd, 0x95, 0x37, 0xfd, 0xaa, 0x4a, 0x40, 0xd2, 0xd4, 0x72,
    0x28, 0x1f, 0xa3, 0x32, 0x30, 0x30, 0x30, 0x1d, 0x06, 0x03, 0x55, 0x1d, 0x0e, 0x04, 0x16, 0x04,
    0x14, 0x3d, 0x13, 0x9f, 0x6f, 0x21, 0x0e, 0x30, 0xec, 0xbe, 0x10, 0x1b, 0x13, 0x06, 0xc4, 0x80,
    0x4d, 0x48, 0x2b, 0x25, 0x14, 0x30, 0x0f, 0x06, 0x03, 0x55, 0x1d, 0x13, 0x01, 0x01, 0xff, 0x04,
    0x05, 0x30, 0x03, 0x01, 0x01, 0xff, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04,
    0x03, 0x02, 0x03, 0x48, 0x00, 0x30, 0x45, 0x02, 0x20, 0x6c, 0x4d, 0x3b, 0x82, 0x1b, 0x2b, 0x2e,
    0xf2, 0xd6, 0xe1, 0x87, 0x29, 0xc3, 0xca, 0x98, 0x13, 0xc6, 0x08, 0x7a, 0x7a, 0xa2, 0xaf, 0xbc,
    0xe6, 0x06, 0xb9, 0x9e, 0x59, 0xba, 0x82, 0xc3, 0x6f, 0x02, 0x21, 0x00, 0xf3, 0x4e, 0xc4, 0x61,
    0x36, 0xaa, 0x13, 0xbf, 0x96, 0xe9, 0x77, 0xcc, 0xb9, 0xcd, 0x8a, 0xbb, 0x15, 0xb1, 0xf5, 0xff,
    0x02, 0xc9, 0x32, 0xa0, 0xcf, 0x48, 0xb2, 0x82, 0x77, 0x82, 0x6b, 0x77, 0x31, 0x82, 0x01, 0x0c,
    0x30, 0x82, 0x01, 0x08, 0x02, 0x01, 0x01, 0x30, 0x37, 0x30, 0x1f, 0x31, 0x1d, 0x30, 0x1b, 0x06,
    0x03, 0x55, 0x04, 0x03, 0x0c, 0x14, 0x6d, 0x69, 0x6e, 0x77, 0x69, 0x6e, 0x65, 0x20, 0x6d, 0x65,
    0x73, 0x73, 0x61, 0x67, 0x65, 0x20, 0x74, 0x65, 0x73, 0x74, 0x02, 0x14, 0x54, 0x92, 0x43, 0x49,
    0x16, 0x2b, 0xfa, 0x79, 0xdb, 0x2f, 0x6f, 0xfe, 0x50, 0x56, 0xa1, 0x12, 0x71, 0x61, 0xc1, 0x20,
    0x30, 0x0b, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0xa0, 0x69, 0x30,
    0x18, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x03, 0x31, 0x0b, 0x06, 0x09,
    0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01, 0x30, 0x1c, 0x06, 0x09, 0x2a, 0x86, 0x48,
    0x86, 0xf7, 0x0d, 0x01, 0x09, 0x05, 0x31, 0x0f, 0x17, 0x0d, 0x32, 0x36, 0x31, 0x32, 0x31, 0x37,
    0x32, 0x32, 0x30, 0x37, 0x32, 0x32, 0x5a, 0x30, 0x2f, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7,
    0x0d, 0x01, 0x09, 0x04, 0x31, 0x22, 0x04, 0x20, 0xf3, 0x54, 0xed, 0x31, 0x03, 0x71, 0xf9, 0x18,
    0xb9, 0x7e, 0xae, 0xfa, 0x76, 0x24, 0x5e, 0x1d, 0xde, 0xc8, 0x10, 0x54, 0xcc, 0x71, 0x91, 0x28,
    0x7f, 0x28, 0xda, 0xc7, 0xff, 0xc4, 0x29, 0xe5, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce,
    0x3d, 0x04, 0x03, 0x02, 0x04, 0x46, 0x30, 0x44, 0x02, 0x20, 0x67, 0xa1, 0xb4, 0x31, 0x37, 0x0d,
    0xeb, 0xc1, 0x52, 0x3d, 0x98, 0xad, 0xf4, 0x84, 0xa6, 0x18, 0x2c, 0xc1, 0x8f, 0xa2, 0x01, 0x75,
    0x94, 0x1d, 0x3b, 0x77, 0x9b, 0x14, 0x04, 0xbb, 0xb1, 0xae, 0x02, 0x20, 0x7d, 0x38, 0x8e, 0xa2,
    0xe5, 0xf9, 0x29, 0xa6, 0x92, 0x30, 0xb5, 0x71, 0x64, 0x20, 0xb0, 0x0c, 0x31, 0x66, 0x32, 0xf9,
    0xe3, 0xf5, 0x02, 0xd6, 0xf8, 0x04, 0xd6, 0x81, 0x8b, 0x8b, 0xd0, 0x4a,
};

static const char content[] = "minwine signed message";
#define CONTENT_LEN 22

static BYTE scratch[1024];
static BYTE out_buf[64];

static void para_of(CRYPT_VERIFY_MESSAGE_PARA *p) {
    BYTE *b = (BYTE *)p;
    for (DWORD i = 0; i < sizeof *p; i++)
        b[i] = 0;
    p->cbSize = sizeof *p;
    p->dwMsgAndCertEncodingType = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;
}

/// A failed call's result, last error, *pcbDecoded and *ppSignerCert.
static void fails(const char *name, CRYPT_VERIFY_MESSAGE_PARA *p, DWORD index, const BYTE *blob, DWORD n,
                  DWORD want) {
    DWORD cb = sizeof out_buf;
    PCCERT_CONTEXT signer = (PCCERT_CONTEXT)1;
    SetLastError(0);
    BOOL ok = CryptVerifyMessageSignature(p, index, blob, n, out_buf, &cb, &signer);
    DWORD e = GetLastError();
    out(name);
    out("\n");
    expect("result", ok, 0);
    expect("error", e, want);
    expect("size", cb, 0);
    expect("signer", signer == 0, 1);
}

static PCCERT_CONTEXT signer_cert;

static void message_checks(void) {
    CRYPT_VERIFY_MESSAGE_PARA p;
    para_of(&p);
    // The size, then a short buffer, then the content.
    DWORD cb = 0;
    expect("size-query", CryptVerifyMessageSignature(&p, 0, message, sizeof message, 0, &cb, 0), 1);
    expect("size", cb, CONTENT_LEN);
    cb = 4;
    SetLastError(0);
    expect("short", CryptVerifyMessageSignature(&p, 0, message, sizeof message, out_buf, &cb, 0), 0);
    expect("short-error", GetLastError(), ERROR_MORE_DATA);
    expect("short-size", cb, CONTENT_LEN);
    cb = CONTENT_LEN;
    PCCERT_CONTEXT signer = 0;
    expect("verify", CryptVerifyMessageSignature(&p, 0, message, sizeof message, out_buf, &cb, &signer), 1);
    expect("verify-size", cb, CONTENT_LEN);
    expect("content", bytes_same(out_buf, content, CONTENT_LEN), 1);
    expect("signer-cert", signer != 0, 1);
    if (signer) {
        char name[64];
        DWORD n = CertGetNameStringA(signer, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name, sizeof name);
        expect("signer-name-len", n, 21);
        expect("signer-name", same(name, "minwine message test"), 1);
        signer_cert = signer;
    }
    // No buffer size wanted: only the check.
    expect("no-size", CryptVerifyMessageSignature(&p, 0, message, sizeof message, 0, 0, 0), 1);

    fails("index-1", &p, 1, message, sizeof message, CRYPT_E_NO_SIGNER);
    copy(scratch, message, sizeof message);
    scratch[56 + 2] ^= 1; // the content's first byte
    fails("content-changed", &p, 0, scratch, sizeof message, CRYPT_E_HASH_VALUE);
    copy(scratch, message, sizeof message);
    scratch[sizeof message - 1] ^= 1; // the signature's last byte
    fails("signature-changed", &p, 0, scratch, sizeof message, NTE_BAD_SIGNATURE);
    fails("cut", &p, 0, message, sizeof message - 40, CRYPT_E_ASN1_EOD);
    static const BYTE garbage[] = {0x04, 0x03, 1, 2, 3};
    fails("garbage", &p, 0, garbage, sizeof garbage, CRYPT_E_ASN1_BADTAG);
    p.cbSize = sizeof p - 8;
    fails("cbsize", &p, 0, message, sizeof message, E_INVALIDARG);
    para_of(&p);
    p.dwMsgAndCertEncodingType = X509_ASN_ENCODING;
    fails("encoding", &p, 0, message, sizeof message, E_INVALIDARG);
}

static void decode_checks(void) {
    // 250308021043Z: 2025-03-08 02:10:43 UTC.
    static const BYTE utc[] = {0x17, 0x0d, '2', '5', '0', '3', '0', '8', '0', '2', '1', '0', '4', '3', 'Z'};
    FILETIME ft = {0};
    DWORD cb = 0;
    expect("utc-size-query", CryptDecodeObject(X509_ASN_ENCODING, PKCS_UTC_TIME, utc, sizeof utc, 0, 0, &cb), 1);
    expect("utc-size", cb, sizeof ft);
    cb = 4;
    SetLastError(0);
    expect("utc-short", CryptDecodeObject(X509_ASN_ENCODING, PKCS_UTC_TIME, utc, sizeof utc, 0, &ft, &cb), 0);
    expect("utc-short-error", GetLastError(), ERROR_MORE_DATA);
    expect("utc-short-size", cb, sizeof ft);
    cb = sizeof ft;
    expect("utc", CryptDecodeObject(X509_ASN_ENCODING, PKCS_UTC_TIME, utc, sizeof utc, 0, &ft, &cb), 1);
    expect("utc-high", ft.dwHighDateTime, 0x01db8fcf);
    expect("utc-low", ft.dwLowDateTime, 0x4bc89380);
    ft.dwLowDateTime = ft.dwHighDateTime = 0;
    cb = sizeof ft;
    expect("signing-time",
           CryptDecodeObject(X509_ASN_ENCODING | PKCS_7_ASN_ENCODING, szOID_RSA_signingTime, utc, sizeof utc, 0, &ft,
                             &cb),
           1);
    expect("signing-time-low", ft.dwLowDateTime, 0x4bc89380);
    static const BYTE bad[] = {0x04, 0x01, 0x00};
    cb = sizeof ft;
    SetLastError(0);
    expect("utc-bad", CryptDecodeObject(X509_ASN_ENCODING, PKCS_UTC_TIME, bad, sizeof bad, 0, &ft, &cb), 0);
    expect("utc-bad-error", GetLastError(), CRYPT_E_ASN1_BADTAG);
}

static void time_checks(void) {
    if (!signer_cert)
        return;
    PCERT_INFO info = signer_cert->pCertInfo;
    // 2025-03-08 (before 2026-01-01), 2030, 2200.
    FILETIME before = {0x4bc89380, 0x01db8fcf};
    FILETIME inside = {0, 0x01e00000};
    FILETIME after = {0, 0x03000000};
    expect("time-before", CertVerifyTimeValidity(&before, info), -1);
    expect("time-inside", CertVerifyTimeValidity(&inside, info), 0);
    expect("time-after", CertVerifyTimeValidity(&after, info), 1);
    expect("time-now", CertVerifyTimeValidity(0, info), 0);
}

static void memory_checks(void) {
    BYTE *b = CryptMemAlloc(16);
    expect("alloc", b != 0, 1);
    if (b) {
        b[15] = 7;
        CryptMemFree(b);
    }
    CryptMemFree(0);
}

static DWORD count(HCERTSTORE s) {
    DWORD n = 0;
    PCCERT_CONTEXT c = 0;
    while ((c = CertEnumCertificatesInStore(s, c)) != 0)
        n++;
    return n;
}

static void collection_checks(void) {
    HCERTSTORE coll = CertOpenStore(CERT_STORE_PROV_COLLECTION, 0, 0, 0, 0);
    HCERTSTORE mem = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, 0);
    expect("collection", coll != 0 && mem != 0, 1);
    if (!coll || !mem || !signer_cert)
        return;
    expect("empty", count(coll), 0);
    expect("add-cert", CertAddCertificateContextToStore(mem, signer_cert, CERT_STORE_ADD_ALWAYS, 0), 1);
    expect("add-store", CertAddStoreToCollection(coll, mem, 0, 0), 1);
    expect("one", count(coll), 1);
    PCCERT_CONTEXT found = CertFindCertificateInStore(coll, X509_ASN_ENCODING, 0, CERT_FIND_ANY, 0, 0);
    expect("found", found != 0, 1);
    if (found)
        CertFreeCertificateContext(found);
    expect("add-cert-later", CertAddCertificateContextToStore(mem, signer_cert, CERT_STORE_ADD_ALWAYS, 0), 1);
    expect("two", count(coll), 2);
    expect("close-collection", CertCloseStore(coll, 0), 1);
    expect("close-memory", CertCloseStore(mem, 0), 1);
}

#define ROOT_KEY L"SOFTWARE\\Microsoft\\SystemCertificates\\ROOT\\Certificates\\91E3EF8A71AE0B8B172192D746B49465138ED711"

static BYTE root_blob[4096];

static int install_root(void) {
    DWORD n = read_all("root.cer", root_blob + 12, sizeof root_blob - 12);
    expect("root-read", n > 100, 1);
    DWORD head[3] = {32, 1, n};
    copy(root_blob, (const BYTE *)head, 12);
    HKEY k;
    LONG r = RegCreateKeyExW(HKEY_LOCAL_MACHINE, ROOT_KEY, 0, 0, 0, KEY_WRITE, 0, &k, 0);
    expect("root-key", r, 0);
    if (r != 0)
        return 0;
    expect("root-blob", RegSetValueExW(k, L"Blob", 0, REG_BINARY, root_blob, n + 12), 0);
    RegCloseKey(k);
    return 1;
}

static int cert_named(CRYPT_PROVIDER_CERT *c, const char *want) {
    char name[64];
    if (!c || !c->pCert)
        return 0;
    CertGetNameStringA(c->pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name, sizeof name);
    return same(name, want);
}

static void wintrust_checks(void) {
    if (!install_root())
        return;
    GUID action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    WINTRUST_FILE_INFO fi = {0};
    fi.cbStruct = sizeof fi;
    fi.pcwszFilePath = L"stamped.exe";
    WINTRUST_DATA wd = {0};
    wd.cbStruct = sizeof wd;
    wd.dwUIChoice = WTD_UI_NONE;
    wd.fdwRevocationChecks = WTD_REVOKE_NONE;
    wd.dwUnionChoice = WTD_CHOICE_FILE;
    wd.dwStateAction = WTD_STATEACTION_VERIFY;
    wd.pFile = &fi;
    expect("verify", WinVerifyTrust(0, &action, &wd), 0);
    CRYPT_PROVIDER_DATA *pd = WTHelperProvDataFromStateData(wd.hWVTStateData);
    expect("prov-data", pd != 0, 1);
    if (pd) {
        expect("prov-size", pd->cbStruct >= sizeof *pd, 1);
        expect("prov-wintrust-data", pd->pWintrustData == &wd, 1);
        expect("prov-action", pd->pgActionID && pd->pgActionID->Data1 == action.Data1, 1);
        expect("prov-signers", pd->csSigners, 1);
        expect("prov-final-error", pd->dwFinalError, 0);
        CRYPT_PROVIDER_SGNR *s = WTHelperGetProvSignerFromChain(pd, 0, FALSE, 0);
        expect("signer", s != 0, 1);
        expect("signer-1", WTHelperGetProvSignerFromChain(pd, 1, FALSE, 0) == 0, 1);
        if (s) {
            expect("signer-type", s->dwSignerType, 0);
            expect("signer-error", s->dwError, 0);
            expect("signer-info", s->psSigner != 0 && s->psSigner->dwVersion == 1, 1);
            expect("signer-chain", s->csCertChain, 2);
            expect("signer-cert-root", cert_named(WTHelperGetProvCertFromChain(s, 1), "minwine Test Root"), 1);
            CRYPT_PROVIDER_CERT *root = WTHelperGetProvCertFromChain(s, 1);
            expect("signer-root-trusted", root && root->fTrustedRoot && root->fSelfSigned, 1);
            expect("signer-cert-2", WTHelperGetProvCertFromChain(s, 2) == 0, 1);
            expect("counter-signers", s->csCounterSigners, 1);
            CRYPT_PROVIDER_SGNR *t = WTHelperGetProvSignerFromChain(pd, 0, TRUE, 0);
            expect("counter", t != 0, 1);
            expect("counter-1", WTHelperGetProvSignerFromChain(pd, 0, TRUE, 1) == 0, 1);
            if (t) {
                // 2020-06-01 12:00:00 UTC, the timestamp's time; the
                // signer's chain is checked at it too.
                expect("counter-type", t->dwSignerType, SGNR_TYPE_TIMESTAMP);
                expect("counter-time-high", t->sftVerifyAsOf.dwHighDateTime, 0x01d6380c);
                expect("counter-time-low", t->sftVerifyAsOf.dwLowDateTime, 0x2d03e000);
                expect("signer-time", s->sftVerifyAsOf.dwLowDateTime, 0x2d03e000);
                expect("counter-chain", t->csCertChain >= 1, 1);
                expect("counter-cert", cert_named(WTHelperGetProvCertFromChain(t, 0), "minwine Test TSA"), 1);
            }
        }
    }
    wd.dwStateAction = WTD_STATEACTION_CLOSE;
    expect("close", WinVerifyTrust(0, &action, &wd), 0);
    expect("root-delete", RegDeleteKeyW(HKEY_LOCAL_MACHINE, ROOT_KEY), 0);
}

void entry(void) {
    message_checks();
    decode_checks();
    time_checks();
    memory_checks();
    collection_checks();
    wintrust_checks();
    if (signer_cert)
        CertFreeCertificateContext(signer_cert);
    out(failures ? "m11 crypt verify message: failures\n" : "m11 crypt verify message: ok\n");
    ExitProcess(failures);
}
