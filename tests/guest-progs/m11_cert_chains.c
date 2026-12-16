// level: kernel32-only
// link: crypt32 ncrypt
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, Clair Obscur's msquic.dll (D910): crypt32's chains and writable
// memory stores, and ncrypt.dll.
//
// - CertCreateContext makes a certificate context (bad encoding type
//   E_INVALIDARG, garbage CRYPT_E_ASN1_BADTAG, a CRL ERROR_NOT_SUPPORTED).
// - CertAddCertificateContextToStore into a memory store: ALWAYS, NEW of
//   a match CRYPT_E_EXISTS, USE_EXISTING gives the existing one,
//   REPLACE_EXISTING keeps one, ALWAYS again makes two; a property set on
//   the source is copied; a system store refuses (E_ACCESSDENIED).
// - CertSetCertificateContextProperty: a friendly name read back through
//   CertGetCertificateContextProperty and deleted; the key provider
//   property ERROR_NOT_SUPPORTED.
// - CertGetCertificateChain of a leaf (www.example.test, *.example.test,
//   serverAuth) issued by a test root: with the root only in the
//   additional store, two elements and an untrusted root (base policy
//   CERT_E_UNTRUSTEDROOT at element 1; ALLOW_UNKNOWN_CA passes); through
//   an engine whose exclusive root store holds the root, no error, and
//   the SSL policy's name check (www.example.test passes, other.test
//   CERT_E_CN_NO_MATCH, IGNORE_CERT_CN_INVALID passes); a code-signing
//   request CERT_E_WRONG_USAGE; no issuer CERT_E_CHAINING; the year 2200
//   CERT_E_EXPIRED; a revocation check CRYPT_E_REVOCATION_OFFLINE (limit
//   crypt32-revocation), ignored with IGNORE_END_REV_UNKNOWN.
// - No certificate has a key: CryptAcquireCertificatePrivateKey
//   CRYPT_E_NO_KEY_PROPERTY, PFXExportCertStoreEx ERROR_NOT_SUPPORTED
//   (REPORT_NO_PRIVATE_KEY CRYPT_E_NO_KEY_PROPERTY); NCryptFreeObject and
//   NCryptGetProperty NTE_INVALID_HANDLE.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference, the failure count as the exit code. The test certificates
// were made with OpenSSL (EC P-256, 2026-01-01 to 2125-12-31). Where D910
// says inferred, the expected values are minwine's; no native run yet.

#include "k32.h"
#include <wincrypt.h>
#include <ncrypt.h>

// <wininet.h>'s value, which fdwChecks takes.
#ifndef SECURITY_FLAG_IGNORE_CERT_CN_INVALID
#define SECURITY_FLAG_IGNORE_CERT_CN_INVALID 0x00001000
#endif

static int failures;

static void expect(const char *name, long long got, long long want) {
    if ((DWORD)got != (DWORD)want) {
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

static const BYTE root_der[] = {
    0x30, 0x82, 0x01, 0x77, 0x30, 0x82, 0x01, 0x1e, 0xa0, 0x03, 0x02, 0x01, 0x02, 0x02, 0x02, 0x51,
    0x51, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02, 0x30, 0x22, 0x31,
    0x20, 0x30, 0x1e, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x17, 0x6d, 0x69, 0x6e, 0x77, 0x69, 0x6e,
    0x65, 0x20, 0x63, 0x68, 0x61, 0x69, 0x6e, 0x20, 0x74, 0x65, 0x73, 0x74, 0x20, 0x72, 0x6f, 0x6f,
    0x74, 0x30, 0x20, 0x17, 0x0d, 0x32, 0x36, 0x30, 0x31, 0x30, 0x31, 0x30, 0x30, 0x30, 0x30, 0x30,
    0x30, 0x5a, 0x18, 0x0f, 0x32, 0x31, 0x32, 0x35, 0x31, 0x32, 0x33, 0x31, 0x30, 0x30, 0x30, 0x30,
    0x30, 0x30, 0x5a, 0x30, 0x22, 0x31, 0x20, 0x30, 0x1e, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x17,
    0x6d, 0x69, 0x6e, 0x77, 0x69, 0x6e, 0x65, 0x20, 0x63, 0x68, 0x61, 0x69, 0x6e, 0x20, 0x74, 0x65,
    0x73, 0x74, 0x20, 0x72, 0x6f, 0x6f, 0x74, 0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48,
    0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42,
    0x00, 0x04, 0x6d, 0xee, 0x19, 0xdc, 0xfd, 0xb3, 0xf1, 0x01, 0x71, 0x5d, 0x30, 0xfd, 0x95, 0x07,
    0x18, 0xc1, 0x1c, 0xa9, 0x0b, 0xa2, 0xfb, 0xb8, 0x10, 0x5f, 0x54, 0xa6, 0xd4, 0x55, 0xb5, 0x88,
    0xa9, 0x3f, 0xde, 0x39, 0x3a, 0x00, 0xab, 0x0e, 0x76, 0xee, 0x3c, 0xe2, 0xc3, 0x57, 0x56, 0x4f,
    0x0b, 0x82, 0x76, 0x9f, 0x60, 0x6e, 0x0b, 0xcd, 0xa9, 0x8e, 0x1c, 0xec, 0xe6, 0xb8, 0xe3, 0xf5,
    0x8d, 0x10, 0xa3, 0x42, 0x30, 0x40, 0x30, 0x0f, 0x06, 0x03, 0x55, 0x1d, 0x13, 0x01, 0x01, 0xff,
    0x04, 0x05, 0x30, 0x03, 0x01, 0x01, 0xff, 0x30, 0x0e, 0x06, 0x03, 0x55, 0x1d, 0x0f, 0x01, 0x01,
    0xff, 0x04, 0x04, 0x03, 0x02, 0x01, 0x06, 0x30, 0x1d, 0x06, 0x03, 0x55, 0x1d, 0x0e, 0x04, 0x16,
    0x04, 0x14, 0x4f, 0xc0, 0xac, 0x79, 0x4d, 0x09, 0xdc, 0x73, 0xe6, 0xef, 0x9d, 0xdb, 0x6f, 0x16,
    0x8b, 0xc1, 0xb8, 0x3c, 0xa9, 0x18, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04,
    0x03, 0x02, 0x03, 0x47, 0x00, 0x30, 0x44, 0x02, 0x20, 0x25, 0x1e, 0xdb, 0xb2, 0xab, 0xb0, 0x7e,
    0x83, 0xf8, 0xab, 0xbf, 0x9a, 0xd3, 0x57, 0x0b, 0xdd, 0x58, 0x69, 0x6f, 0xc3, 0xda, 0x33, 0x61,
    0x3a, 0xe4, 0x9f, 0xc9, 0xf3, 0x24, 0x2a, 0x53, 0xeb, 0x02, 0x20, 0x1f, 0x17, 0x88, 0xa2, 0x2b,
    0x52, 0x94, 0xc5, 0xcb, 0x27, 0xbb, 0xa1, 0xed, 0x18, 0x08, 0x9b, 0x08, 0xe1, 0x0b, 0x57, 0xee,
    0x5b, 0xf5, 0x28, 0xe1, 0xbc, 0x0d, 0xbb, 0x75, 0x73, 0xbb, 0x58
};
static const BYTE leaf_der[] = {
    0x30, 0x82, 0x01, 0xcd, 0x30, 0x82, 0x01, 0x75, 0xa0, 0x03, 0x02, 0x01, 0x02, 0x02, 0x02, 0x62,
    0x62, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02, 0x30, 0x22, 0x31,
    0x20, 0x30, 0x1e, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x17, 0x6d, 0x69, 0x6e, 0x77, 0x69, 0x6e,
    0x65, 0x20, 0x63, 0x68, 0x61, 0x69, 0x6e, 0x20, 0x74, 0x65, 0x73, 0x74, 0x20, 0x72, 0x6f, 0x6f,
    0x74, 0x30, 0x20, 0x17, 0x0d, 0x32, 0x36, 0x30, 0x31, 0x30, 0x31, 0x30, 0x30, 0x30, 0x30, 0x30,
    0x30, 0x5a, 0x18, 0x0f, 0x32, 0x31, 0x32, 0x35, 0x31, 0x32, 0x33, 0x31, 0x30, 0x30, 0x30, 0x30,
    0x30, 0x30, 0x5a, 0x30, 0x1b, 0x31, 0x19, 0x30, 0x17, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x10,
    0x77, 0x77, 0x77, 0x2e, 0x65, 0x78, 0x61, 0x6d, 0x70, 0x6c, 0x65, 0x2e, 0x74, 0x65, 0x73, 0x74,
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04, 0x90, 0x3e, 0xdf, 0x59, 0xe8,
    0x59, 0x0a, 0x2f, 0xd6, 0x5c, 0xfc, 0xad, 0x27, 0x83, 0x53, 0x47, 0x36, 0x51, 0x94, 0x6d, 0xe8,
    0x9d, 0xda, 0x14, 0x56, 0x34, 0x8c, 0x85, 0x57, 0x63, 0x44, 0xd4, 0xb4, 0xe1, 0xcb, 0x4f, 0xcc,
    0xb5, 0xfd, 0x54, 0x77, 0x34, 0xd1, 0x28, 0x99, 0x2c, 0xc4, 0x2a, 0xc2, 0x47, 0xf4, 0x10, 0x01,
    0x9d, 0x4d, 0xb7, 0x2b, 0x6c, 0x32, 0xd2, 0x7c, 0x81, 0xb8, 0xe8, 0xa3, 0x81, 0x9f, 0x30, 0x81,
    0x9c, 0x30, 0x0c, 0x06, 0x03, 0x55, 0x1d, 0x13, 0x01, 0x01, 0xff, 0x04, 0x02, 0x30, 0x00, 0x30,
    0x0e, 0x06, 0x03, 0x55, 0x1d, 0x0f, 0x01, 0x01, 0xff, 0x04, 0x04, 0x03, 0x02, 0x07, 0x80, 0x30,
    0x13, 0x06, 0x03, 0x55, 0x1d, 0x25, 0x04, 0x0c, 0x30, 0x0a, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05,
    0x05, 0x07, 0x03, 0x01, 0x30, 0x27, 0x06, 0x03, 0x55, 0x1d, 0x11, 0x04, 0x20, 0x30, 0x1e, 0x82,
    0x0e, 0x2a, 0x2e, 0x65, 0x78, 0x61, 0x6d, 0x70, 0x6c, 0x65, 0x2e, 0x74, 0x65, 0x73, 0x74, 0x82,
    0x0c, 0x65, 0x78, 0x61, 0x6d, 0x70, 0x6c, 0x65, 0x2e, 0x74, 0x65, 0x73, 0x74, 0x30, 0x1d, 0x06,
    0x03, 0x55, 0x1d, 0x0e, 0x04, 0x16, 0x04, 0x14, 0x37, 0xb1, 0x11, 0x28, 0xa5, 0x87, 0x35, 0xc4,
    0xcd, 0xa7, 0x55, 0x1f, 0xc7, 0x6e, 0x1e, 0x6c, 0xff, 0x8d, 0x95, 0x16, 0x30, 0x1f, 0x06, 0x03,
    0x55, 0x1d, 0x23, 0x04, 0x18, 0x30, 0x16, 0x80, 0x14, 0x4f, 0xc0, 0xac, 0x79, 0x4d, 0x09, 0xdc,
    0x73, 0xe6, 0xef, 0x9d, 0xdb, 0x6f, 0x16, 0x8b, 0xc1, 0xb8, 0x3c, 0xa9, 0x18, 0x30, 0x0a, 0x06,
    0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02, 0x03, 0x46, 0x00, 0x30, 0x43, 0x02, 0x1f,
    0x3f, 0x2a, 0xb4, 0xa2, 0x24, 0x99, 0x97, 0x96, 0x4f, 0xc9, 0x50, 0x76, 0x14, 0x99, 0x31, 0xa3,
    0xad, 0x1e, 0x9d, 0x7c, 0xce, 0xcc, 0xb2, 0x67, 0xa3, 0x58, 0xa8, 0x50, 0x33, 0x1d, 0x65, 0x02,
    0x20, 0x08, 0x33, 0xd7, 0x47, 0x69, 0x4c, 0xaf, 0x08, 0x6e, 0xa8, 0x76, 0x8a, 0x8b, 0x55, 0xad,
    0xac, 0x81, 0xac, 0xc6, 0x72, 0x81, 0x60, 0x67, 0xb5, 0x1e, 0xf8, 0x19, 0x32, 0x61, 0xb6, 0x03,
    0x52
};

static const char server_auth[] = "1.3.6.1.5.5.7.3.1";
static const char code_signing[] = "1.3.6.1.5.5.7.3.3";

static long long count(HCERTSTORE s) {
    long long n = 0;
    PCCERT_CONTEXT c = NULL;
    while ((c = CertEnumCertificatesInStore(s, c)) != NULL)
        n++;
    return n;
}

static PCCERT_CONTEXT make(const BYTE *der, DWORD len) {
    return (PCCERT_CONTEXT)CertCreateContext(CERT_STORE_CERTIFICATE_CONTEXT,
                                             X509_ASN_ENCODING | PKCS_7_ASN_ENCODING, der, len, 0, NULL);
}

static void contexts_and_stores(void) {
    PCCERT_CONTEXT root = make(root_der, sizeof root_der);
    expect("create", root != NULL, 1);
    if (!root)
        return;
    expect("create size", root->cbCertEncoded, sizeof root_der);
    expect("create serial", root->pCertInfo->SerialNumber.cbData, 2);
    expect("bad encoding", CertCreateContext(CERT_STORE_CERTIFICATE_CONTEXT, PKCS_7_ASN_ENCODING, root_der,
                                             sizeof root_der, 0, NULL) == NULL, 1);
    expect("bad encoding error", GetLastError(), E_INVALIDARG);
    static const BYTE junk[] = {1, 2, 3, 4};
    expect("junk", make(junk, sizeof junk) == NULL, 1);
    expect("junk error", GetLastError(), CRYPT_E_ASN1_BADTAG);
    expect("crl", CertCreateContext(CERT_STORE_CRL_CONTEXT, X509_ASN_ENCODING, junk, sizeof junk, 0, NULL) == NULL, 1);
    expect("crl error", GetLastError(), ERROR_NOT_SUPPORTED);

    static const WCHAR name[] = L"chain root";
    CRYPT_DATA_BLOB fn = {sizeof name, (BYTE *)name};
    expect("set name", CertSetCertificateContextProperty(root, CERT_FRIENDLY_NAME_PROP_ID, 0, &fn), 1);
    BYTE buf[64];
    DWORD cb = sizeof buf;
    expect("get name", CertGetCertificateContextProperty(root, CERT_FRIENDLY_NAME_PROP_ID, buf, &cb), 1);
    expect("get name size", cb, sizeof name);
    expect("get name text", ((WCHAR *)buf)[6], L'r');
    CRYPT_KEY_PROV_INFO info = {0};
    expect("key prov info", CertSetCertificateContextProperty(root, CERT_KEY_PROV_INFO_PROP_ID, 0, &info), 0);
    expect("key prov info error", GetLastError(), ERROR_NOT_SUPPORTED);

    HCERTSTORE mem = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, NULL);
    PCCERT_CONTEXT added = NULL;
    expect("add always", CertAddCertificateContextToStore(mem, root, CERT_STORE_ADD_ALWAYS, &added), 1);
    expect("added store", added && added->hCertStore == mem, 1);
    cb = sizeof buf;
    expect("added name", CertGetCertificateContextProperty(added, CERT_FRIENDLY_NAME_PROP_ID, buf, &cb), 1);
    expect("count 1", count(mem), 1);
    PCCERT_CONTEXT again = (PCCERT_CONTEXT)1;
    expect("add new", CertAddCertificateContextToStore(mem, root, CERT_STORE_ADD_NEW, &again), 0);
    expect("add new error", GetLastError(), CRYPT_E_EXISTS);
    expect("add new out", again == NULL, 1);
    expect("use existing", CertAddCertificateContextToStore(mem, root, CERT_STORE_ADD_USE_EXISTING, &again), 1);
    expect("use existing same", again == added, 1);
    CertFreeCertificateContext(again);
    expect("replace", CertAddCertificateContextToStore(mem, root, CERT_STORE_ADD_REPLACE_EXISTING, NULL), 1);
    expect("count after replace", count(mem), 1);
    expect("old context lives", added->cbCertEncoded, sizeof root_der);
    expect("add always 2", CertAddCertificateContextToStore(mem, root, CERT_STORE_ADD_ALWAYS, NULL), 1);
    expect("count 2", count(mem), 2);
    expect("bad disposition", CertAddCertificateContextToStore(mem, root, 99, NULL), 0);
    expect("bad disposition error", GetLastError(), E_INVALIDARG);
    CertFreeCertificateContext(added);

    expect("delete name", CertSetCertificateContextProperty(root, CERT_FRIENDLY_NAME_PROP_ID, 0, NULL), 1);
    cb = sizeof buf;
    expect("name gone", CertGetCertificateContextProperty(root, CERT_FRIENDLY_NAME_PROP_ID, buf, &cb), 0);
    expect("name gone error", GetLastError(), CRYPT_E_NOT_FOUND);

    HCERTSTORE sys = CertOpenSystemStoreW(0, L"CA");
    expect("system add", CertAddCertificateContextToStore(sys, root, CERT_STORE_ADD_ALWAYS, NULL), 0);
    expect("system add error", GetLastError(), E_ACCESSDENIED);
    CertCloseStore(sys, 0);

    // No certificate has a key.
    HCRYPTPROV_OR_NCRYPT_KEY_HANDLE key = 0;
    DWORD spec = 0;
    BOOL free_key = FALSE;
    expect("acquire", CryptAcquireCertificatePrivateKey(root, CRYPT_ACQUIRE_SILENT_FLAG | CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG,
                                                        NULL, &key, &spec, &free_key), 0);
    expect("acquire error", GetLastError(), CRYPT_E_NO_KEY_PROPERTY);
    expect("acquire untouched", key, 0);
    CRYPT_DATA_BLOB pfx = {0, NULL};
    expect("pfx no key", PFXExportCertStoreEx(mem, &pfx, L"", NULL, EXPORT_PRIVATE_KEYS | REPORT_NO_PRIVATE_KEY), 0);
    expect("pfx no key error", GetLastError(), CRYPT_E_NO_KEY_PROPERTY);
    expect("pfx", PFXExportCertStoreEx(mem, &pfx, L"", NULL, 0), 0);
    expect("pfx error", GetLastError(), ERROR_NOT_SUPPORTED);
    expect("pfx null", PFXExportCertStoreEx(mem, NULL, L"", NULL, 0), 0);
    expect("pfx null error", GetLastError(), E_INVALIDARG);
    expect("ncrypt free", NCryptFreeObject(0x1234), NTE_INVALID_HANDLE);
    DWORD got = 0;
    expect("ncrypt property", NCryptGetProperty(0x1234, NCRYPT_ALGORITHM_GROUP_PROPERTY, NULL, 0, &got, 0),
           NTE_INVALID_HANDLE);

    CertCloseStore(mem, 0);
    CertFreeCertificateContext(root);
}

// A chain of `leaf` through `engine` and `extra`, requesting `usage`
// (NULL: none) with `and` matching, at `time` (NULL: now), with `flags`.
static PCCERT_CHAIN_CONTEXT chain_of(HCERTCHAINENGINE engine, PCCERT_CONTEXT leaf, HCERTSTORE extra, const char *usage,
                                     FILETIME *time, DWORD flags) {
    CERT_CHAIN_PARA para = {0};
    para.cbSize = sizeof para;
    LPSTR ids[1] = {(LPSTR)usage};
    para.RequestedUsage.dwType = USAGE_MATCH_TYPE_OR;
    para.RequestedUsage.Usage.cUsageIdentifier = usage ? 1 : 0;
    para.RequestedUsage.Usage.rgpszUsageIdentifier = usage ? ids : NULL;
    PCCERT_CHAIN_CONTEXT c = NULL;
    expect("get chain", CertGetCertificateChain(engine, leaf, time, extra, &para, flags, NULL, &c), 1);
    return c;
}

// The policy's dwError and element index.
static void policy(const char *name, LPCSTR oid, PCCERT_CHAIN_CONTEXT c, DWORD flags, const WCHAR *server,
                   DWORD checks, DWORD want, LONG element) {
    SSL_EXTRA_CERT_CHAIN_POLICY_PARA ssl = {0};
    ssl.cbSize = sizeof ssl;
    ssl.dwAuthType = AUTHTYPE_SERVER;
    ssl.fdwChecks = checks;
    ssl.pwszServerName = (WCHAR *)server;
    CERT_CHAIN_POLICY_PARA para = {sizeof para, flags, server ? &ssl : NULL};
    CERT_CHAIN_POLICY_STATUS st = {sizeof st, 0xDEAD, 7, 7, NULL};
    expect(name, CertVerifyCertificateChainPolicy(oid, c, &para, &st), 1);
    expect(name, st.dwError, want);
    expect(name, st.lChainIndex, want ? 0 : -1);
    expect(name, st.lElementIndex, element);
}

static void chains(void) {
    PCCERT_CONTEXT leaf = make(leaf_der, sizeof leaf_der);
    PCCERT_CONTEXT root = make(root_der, sizeof root_der);
    expect("chain contexts", leaf && root, 1);
    if (!leaf || !root)
        return;
    HCERTSTORE extra = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, NULL);
    CertAddCertificateContextToStore(extra, root, CERT_STORE_ADD_ALWAYS, NULL);

    // The root is not trusted.
    PCCERT_CHAIN_CONTEXT c = chain_of(NULL, leaf, extra, server_auth, NULL, 0);
    if (c) {
        expect("untrusted size", c->cbSize, sizeof(CERT_CHAIN_CONTEXT));
        expect("untrusted chains", c->cChain, 1);
        expect("untrusted elements", c->rgpChain[0]->cElement, 2);
        expect("untrusted status", c->TrustStatus.dwErrorStatus, CERT_TRUST_IS_UNTRUSTED_ROOT);
        PCERT_CHAIN_ELEMENT *el = c->rgpChain[0]->rgpElement;
        expect("element size", el[0]->cbSize, sizeof(CERT_CHAIN_ELEMENT));
        expect("leaf is the context", el[0]->pCertContext == leaf, 1);
        expect("root element", el[1]->pCertContext->cbCertEncoded, sizeof root_der);
        expect("root self-signed", (el[1]->TrustStatus.dwInfoStatus & CERT_TRUST_IS_SELF_SIGNED) != 0, 1);
        expect("root untrusted", el[1]->TrustStatus.dwErrorStatus, CERT_TRUST_IS_UNTRUSTED_ROOT);
        expect("leaf usage", el[0]->pApplicationUsage && el[0]->pApplicationUsage->cUsageIdentifier == 1, 1);
        policy("base untrusted", CERT_CHAIN_POLICY_BASE, c, 0, NULL, 0, CERT_E_UNTRUSTEDROOT, 1);
        policy("base unknown ca", CERT_CHAIN_POLICY_BASE, c, CERT_CHAIN_POLICY_ALLOW_UNKNOWN_CA_FLAG, NULL, 0, 0, -1);
        CERT_CHAIN_POLICY_STATUS st = {sizeof st};
        expect("authenticode", CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_AUTHENTICODE, c, NULL, &st), 0);
        expect("authenticode error", GetLastError(), ERROR_NOT_SUPPORTED);
        CertFreeCertificateChain(c);
    }

    // An engine that trusts the root alone.
    HCERTSTORE roots = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, NULL);
    CertAddCertificateContextToStore(roots, root, CERT_STORE_ADD_ALWAYS, NULL);
    CERT_CHAIN_ENGINE_CONFIG cfg = {0};
    cfg.cbSize = sizeof cfg;
    cfg.hExclusiveRoot = roots;
    HCERTCHAINENGINE engine = NULL;
    expect("engine", CertCreateCertificateChainEngine(&cfg, &engine), 1);
    cfg.cbSize = 8;
    HCERTCHAINENGINE bad = NULL;
    expect("engine small", CertCreateCertificateChainEngine(&cfg, &bad), 0);
    expect("engine small error", GetLastError(), E_INVALIDARG);
    CertCloseStore(roots, 0);

    c = chain_of(engine, leaf, NULL, server_auth, NULL, 0);
    if (c) {
        expect("trusted status", c->TrustStatus.dwErrorStatus, 0);
        expect("trusted elements", c->rgpChain[0]->cElement, 2);
        policy("base trusted", CERT_CHAIN_POLICY_BASE, c, 0, NULL, 0, 0, -1);
        policy("ssl www", CERT_CHAIN_POLICY_SSL, c, 0, L"www.example.test", 0, 0, -1);
        policy("ssl bare", CERT_CHAIN_POLICY_SSL, c, 0, L"example.test", 0, 0, -1);
        policy("ssl other", CERT_CHAIN_POLICY_SSL, c, 0, L"other.test", 0, CERT_E_CN_NO_MATCH, 0);
        policy("ssl ignore cn", CERT_CHAIN_POLICY_SSL, c, 0, L"other.test", SECURITY_FLAG_IGNORE_CERT_CN_INVALID, 0, -1);
        CertFreeCertificateChain(c);
    }
    c = chain_of(engine, leaf, NULL, code_signing, NULL, 0);
    if (c) {
        expect("usage status", c->TrustStatus.dwErrorStatus, CERT_TRUST_IS_NOT_VALID_FOR_USAGE);
        policy("base usage", CERT_CHAIN_POLICY_BASE, c, 0, NULL, 0, CERT_E_WRONG_USAGE, 0);
        CertFreeCertificateChain(c);
    }
    c = chain_of(NULL, leaf, NULL, NULL, NULL, 0);
    if (c) {
        expect("partial status", c->TrustStatus.dwErrorStatus, CERT_TRUST_IS_PARTIAL_CHAIN);
        expect("partial elements", c->rgpChain[0]->cElement, 1);
        policy("base partial", CERT_CHAIN_POLICY_BASE, c, 0, NULL, 0, CERT_E_CHAINING, 0);
        CertFreeCertificateChain(c);
    }
    SYSTEMTIME y2200 = {2200, 1, 0, 1, 0, 0, 0, 0};
    FILETIME later;
    SystemTimeToFileTime(&y2200, &later);
    c = chain_of(engine, leaf, NULL, NULL, &later, 0);
    if (c) {
        expect("expired status", c->TrustStatus.dwErrorStatus & CERT_TRUST_IS_NOT_TIME_VALID, CERT_TRUST_IS_NOT_TIME_VALID);
        policy("base expired", CERT_CHAIN_POLICY_BASE, c, 0, NULL, 0, CERT_E_EXPIRED, 0);
        CertFreeCertificateChain(c);
    }
    c = chain_of(engine, leaf, NULL, NULL, NULL, CERT_CHAIN_REVOCATION_CHECK_END_CERT);
    if (c) {
        policy("base revocation", CERT_CHAIN_POLICY_BASE, c, 0, NULL, 0, CRYPT_E_REVOCATION_OFFLINE, 0);
        policy("base revocation ignored", CERT_CHAIN_POLICY_BASE, c, CERT_CHAIN_POLICY_IGNORE_END_REV_UNKNOWN_FLAG,
               NULL, 0, 0, -1);
        CertFreeCertificateChain(c);
    }
    CertFreeCertificateChainEngine(engine);
    CertFreeCertificateChain(NULL);
    CertCloseStore(extra, 0);
    CertFreeCertificateContext(leaf);
    CertFreeCertificateContext(root);
}

void entry(void) {
    contexts_and_stores();
    chains();
    out(failures ? "m11_cert_chains: failed\n" : "m11_cert_chains: ok\n");
    ExitProcess(failures);
}
