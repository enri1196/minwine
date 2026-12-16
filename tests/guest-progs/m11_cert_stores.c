// level: kernel32-only
// link: crypt32 advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, Clair Obscur (D904): crypt32's certificate stores.
//
// - A current-user system store written into the prefix's registry the
//   way Windows keeps one (Software\Microsoft\SystemCertificates\<name>\
//   Certificates\<SHA-1>\Blob, a serialized element: the certificate,
//   CERT_CERT_PROP_ID 32, and an EKU property, CERT_ENHKEY_USAGE_PROP_ID
//   9) opens through CertOpenSystemStoreW, CertOpenSystemStoreA and
//   CertOpenStore, and enumerates its one certificate; past the last,
//   NULL with CRYPT_E_NOT_FOUND.
// - CertGetEnhancedKeyUsage: the extension (server and client
//   authentication) with flag 2, the property (client authentication and
//   code signing) with flag 4, and with 0 the purposes on both lists
//   (client authentication), as Learn describes; the size query and
//   ERROR_MORE_DATA.
// - CertGetIntendedKeyUsage of the context's CERT_INFO: the key usage
//   bits (digitalSignature | keyCertSign = 0x84), the rest zeroed.
// - CertDuplicateCertificateContext: the same context, freed twice.
// - A missing store: ERROR_FILE_NOT_FOUND with CERT_STORE_OPEN_EXISTING_FLAG,
//   else an empty store. A memory store, by number and by "Memory", is
//   empty. An unknown provider is ERROR_FILE_NOT_FOUND (inferred).
// - ROOT: the current user's view holds at least the local machine's,
//   and the local machine's at least its AuthRoot store's (Learn's
//   physical stores: Root includes .LocalMachine and .AuthRoot). Every
//   context has X509_ASN_ENCODING | PKCS_7_ASN_ENCODING and its store.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference, the failure count as the exit code. No counts are printed
// (the roots come from the host's CA bundle, D863). No native run yet.

#include "k32.h"
#include <wincrypt.h>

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

static int asame(const char *a, const char *b) {
    while (*b)
        if (*a++ != *b++)
            return 0;
    return *a == 0;
}

// The test certificate: EC P-256, self-signed, "CN=minwine store test",
// extendedKeyUsage serverAuth, clientAuth; keyUsage digitalSignature,
// keyCertSign; SHA-1 eaab9f6b4e12c61be1edd0ac7867d7156c985357.
static const BYTE cert[] = {
    0x30, 0x82, 0x01, 0xa0, 0x30, 0x82, 0x01, 0x45, 0xa0, 0x03, 0x02, 0x01, 0x02, 0x02, 0x14, 0x3d,
    0xeb, 0xc5, 0x16, 0x49, 0x02, 0xc8, 0xb8, 0xdf, 0x95, 0x2e, 0x03, 0x4d, 0x9f, 0x11, 0x2a, 0xf2,
    0x5d, 0x4e, 0x4a, 0x30, 0x0a, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02, 0x30,
    0x1d, 0x31, 0x1b, 0x30, 0x19, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x12, 0x6d, 0x69, 0x6e, 0x77,
    0x69, 0x6e, 0x65, 0x20, 0x73, 0x74, 0x6f, 0x72, 0x65, 0x20, 0x74, 0x65, 0x73, 0x74, 0x30, 0x20,
    0x17, 0x0d, 0x32, 0x36, 0x31, 0x32, 0x31, 0x36, 0x31, 0x35, 0x30, 0x37, 0x33, 0x34, 0x5a, 0x18,
    0x0f, 0x32, 0x31, 0x32, 0x36, 0x31, 0x31, 0x32, 0x32, 0x31, 0x35, 0x30, 0x37, 0x33, 0x34, 0x5a,
    0x30, 0x1d, 0x31, 0x1b, 0x30, 0x19, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x12, 0x6d, 0x69, 0x6e,
    0x77, 0x69, 0x6e, 0x65, 0x20, 0x73, 0x74, 0x6f, 0x72, 0x65, 0x20, 0x74, 0x65, 0x73, 0x74, 0x30,
    0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86,
    0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04, 0x88, 0xcc, 0x8f, 0x61, 0x74, 0x86,
    0xa7, 0x2a, 0x36, 0xcd, 0xd5, 0xe4, 0x64, 0xbb, 0xc2, 0x25, 0xc7, 0x4c, 0x26, 0x6e, 0xf1, 0xa9,
    0x0f, 0x37, 0x49, 0xf5, 0x2b, 0x8d, 0xc8, 0xfc, 0x5d, 0x51, 0x4e, 0x3f, 0x80, 0xeb, 0xb4, 0x38,
    0x53, 0x90, 0xb6, 0x5b, 0x5b, 0x37, 0x19, 0x54, 0x11, 0x7c, 0x6c, 0x7c, 0x82, 0x4c, 0x12, 0xeb,
    0xf7, 0x68, 0x75, 0xe9, 0x98, 0x1a, 0xac, 0x9f, 0xe1, 0x13, 0xa3, 0x61, 0x30, 0x5f, 0x30, 0x1d,
    0x06, 0x03, 0x55, 0x1d, 0x0e, 0x04, 0x16, 0x04, 0x14, 0x53, 0x1e, 0x00, 0xa7, 0x18, 0xe3, 0x43,
    0xfe, 0xb5, 0x1d, 0x88, 0x08, 0xe9, 0x8c, 0x8b, 0x1d, 0xa7, 0x5b, 0xb5, 0x9d, 0x30, 0x1d, 0x06,
    0x03, 0x55, 0x1d, 0x25, 0x04, 0x16, 0x30, 0x14, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07,
    0x03, 0x01, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02, 0x30, 0x0e, 0x06, 0x03,
    0x55, 0x1d, 0x0f, 0x01, 0x01, 0xff, 0x04, 0x04, 0x03, 0x02, 0x02, 0x84, 0x30, 0x0f, 0x06, 0x03,
    0x55, 0x1d, 0x13, 0x01, 0x01, 0xff, 0x04, 0x05, 0x30, 0x03, 0x01, 0x01, 0xff, 0x30, 0x0a, 0x06,
    0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02, 0x03, 0x49, 0x00, 0x30, 0x46, 0x02, 0x21,
    0x00, 0xf9, 0xf0, 0x73, 0x25, 0x59, 0x7c, 0x5d, 0x75, 0x02, 0xd2, 0xd5, 0x38, 0x48, 0x60, 0xdf,
    0x9b, 0xb3, 0xd1, 0x2b, 0xbd, 0xb5, 0xec, 0xad, 0xa9, 0xe2, 0x3e, 0xb4, 0xa4, 0x60, 0x57, 0xce,
    0x2f, 0x02, 0x21, 0x00, 0xce, 0xbb, 0x6c, 0x7a, 0xfd, 0x9d, 0x39, 0x17, 0x39, 0x14, 0x2c, 0x45,
    0xc2, 0x59, 0x84, 0x4e, 0xbf, 0xfb, 0x39, 0x88, 0x2f, 0xb7, 0xb9, 0x71, 0x5b, 0xa9, 0x1a, 0x23,
    0xde, 0x1f, 0x21, 0x49
};

// SEQUENCE { clientAuth, codeSigning }.
static const BYTE eku_prop[] = {0x30, 0x14, 0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02,
                                0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x03};

static const WCHAR store_key[] = L"Software\\Microsoft\\SystemCertificates\\minwineStoreTest";

static BYTE blob[1024];

static DWORD put(DWORD at, DWORD id, const BYTE *data, DWORD len) {
    DWORD head[3] = {id, 1, len};
    for (DWORD i = 0; i < 12; i++)
        blob[at + i] = ((const BYTE *)head)[i];
    for (DWORD i = 0; i < len; i++)
        blob[at + 12 + i] = data[i];
    return at + 12 + len;
}

static void write_store(void) {
    HKEY k;
    DWORD n = put(0, 9, eku_prop, sizeof eku_prop);
    n = put(n, 32, cert, sizeof cert);
    LONG r = RegCreateKeyExW(HKEY_CURRENT_USER,
                             L"Software\\Microsoft\\SystemCertificates\\minwineStoreTest\\Certificates\\"
                             L"EAAB9F6B4E12C61BE1EDD0AC7867D7156C985357",
                             0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    expect("create key", r, 0);
    expect("set blob", RegSetValueExW(k, L"Blob", 0, REG_BINARY, blob, n), 0);
    RegCloseKey(k);
}

static long long count(HCERTSTORE s, const char *name) {
    long long n = 0;
    PCCERT_CONTEXT c = NULL;
    while ((c = CertEnumCertificatesInStore(s, c)) != NULL) {
        n++;
        if (c->dwCertEncodingType != (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING) || c->hCertStore != s) {
            expect(name, 0, 1);
        }
    }
    expect("enum end error", GetLastError(), CRYPT_E_NOT_FOUND);
    return n;
}

static void usages(PCCERT_CONTEXT c) {
    BYTE buf[256];
    CERT_ENHKEY_USAGE *u = (CERT_ENHKEY_USAGE *)buf;
    DWORD cb = 0;
    expect("eku size ok", CertGetEnhancedKeyUsage(c, 0, NULL, &cb), 1);
    DWORD size = cb;
    expect("eku size nonzero", size > sizeof(CERT_ENHKEY_USAGE), 1);
    cb = 4;
    expect("eku short", CertGetEnhancedKeyUsage(c, 0, u, &cb), 0);
    expect("eku short error", GetLastError(), ERROR_MORE_DATA);
    expect("eku short size", cb, size);
    cb = sizeof buf;
    expect("eku both", CertGetEnhancedKeyUsage(c, 0, u, &cb), 1);
    expect("eku both count", u->cUsageIdentifier, 1);
    expect("eku both oid", asame(u->rgpszUsageIdentifier[0], "1.3.6.1.5.5.7.3.2"), 1);
    cb = sizeof buf;
    expect("eku ext", CertGetEnhancedKeyUsage(c, CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG, u, &cb), 1);
    expect("eku ext count", u->cUsageIdentifier, 2);
    expect("eku ext 0", asame(u->rgpszUsageIdentifier[0], "1.3.6.1.5.5.7.3.1"), 1);
    expect("eku ext 1", asame(u->rgpszUsageIdentifier[1], "1.3.6.1.5.5.7.3.2"), 1);
    cb = sizeof buf;
    expect("eku prop", CertGetEnhancedKeyUsage(c, CERT_FIND_PROP_ONLY_ENHKEY_USAGE_FLAG, u, &cb), 1);
    expect("eku prop count", u->cUsageIdentifier, 2);
    expect("eku prop 0", asame(u->rgpszUsageIdentifier[0], "1.3.6.1.5.5.7.3.2"), 1);
    expect("eku prop 1", asame(u->rgpszUsageIdentifier[1], "1.3.6.1.5.5.7.3.3"), 1);

    BYTE bits[4] = {0xEE, 0xEE, 0xEE, 0xEE};
    expect("intended", CertGetIntendedKeyUsage(X509_ASN_ENCODING, c->pCertInfo, bits, 2), 1);
    expect("intended 0", bits[0], 0x84);
    expect("intended 1", bits[1], 0);
    expect("intended untouched", bits[2], 0xEE);
}

static void own_store(void) {
    write_store();
    HCERTSTORE s = CertOpenSystemStoreW(0, L"minwineStoreTest");
    expect("open w", s != NULL, 1);
    PCCERT_CONTEXT c = CertEnumCertificatesInStore(s, NULL);
    expect("first", c != NULL, 1);
    if (c) {
        expect("encoded size", c->cbCertEncoded, sizeof cert);
        int same = 1;
        for (DWORD i = 0; i < sizeof cert; i++)
            same &= c->pbCertEncoded[i] == cert[i];
        expect("encoded same", same, 1);
        expect("store", c->hCertStore == s, 1);
        usages(c);
        PCCERT_CONTEXT d = CertDuplicateCertificateContext(c);
        expect("duplicate same", d == c, 1);
        expect("free duplicate", CertFreeCertificateContext(d), 1);
        SetLastError(0);
        expect("past last", CertEnumCertificatesInStore(s, c) == NULL, 1);
        expect("past last error", GetLastError(), CRYPT_E_NOT_FOUND);
    }
    expect("close w", CertCloseStore(s, 0), 1);

    s = CertOpenSystemStoreA(0, "minwineStoreTest");
    expect("open a", s != NULL, 1);
    expect("count a", count(s, "a context"), 1);
    CertCloseStore(s, 0);
    s = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_CURRENT_USER | CERT_STORE_READONLY_FLAG,
                      L"minwinestoretest");
    expect("open store", s != NULL, 1);
    expect("count store", count(s, "a context"), 1);
    CertCloseStore(s, 0);
    // The local machine has no such store.
    s = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0,
                      CERT_SYSTEM_STORE_LOCAL_MACHINE | CERT_STORE_OPEN_EXISTING_FLAG, L"minwineStoreTest");
    expect("machine missing", s == NULL, 1);
    expect("machine missing error", GetLastError(), ERROR_FILE_NOT_FOUND);
    expect("delete", RegDeleteTreeW(HKEY_CURRENT_USER, store_key), 0);
}

static void other_stores(void) {
    HCERTSTORE s = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0,
                                 CERT_SYSTEM_STORE_CURRENT_USER | CERT_STORE_OPEN_EXISTING_FLAG, L"minwineNoSuchStore");
    expect("missing", s == NULL, 1);
    expect("missing error", GetLastError(), ERROR_FILE_NOT_FOUND);
    s = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_CURRENT_USER, L"minwineNoSuchStore");
    expect("missing opened", s != NULL, 1);
    expect("missing empty", count(s, "a context"), 0);
    CertCloseStore(s, 0);
    s = CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, NULL);
    expect("memory", s != NULL, 1);
    expect("memory empty", count(s, "a context"), 0);
    CertCloseStore(s, 0);
    s = CertOpenStore("Memory", 0, 0, 0, NULL);
    expect("memory by name", s != NULL, 1);
    CertCloseStore(s, 0);
    s = CertOpenStore((LPCSTR)99, 0, 0, 0, NULL);
    expect("unknown provider", s == NULL, 1);
    expect("unknown provider error", GetLastError(), ERROR_FILE_NOT_FOUND);

    HCERTSTORE user = CertOpenSystemStoreW(0, L"ROOT");
    HCERTSTORE machine =
        CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_LOCAL_MACHINE | CERT_STORE_READONLY_FLAG, L"Root");
    HCERTSTORE auth = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0,
                                    CERT_SYSTEM_STORE_LOCAL_MACHINE | CERT_STORE_READONLY_FLAG, L"AuthRoot");
    expect("roots open", user && machine && auth, 1);
    long long nu = count(user, "a user root"), nm = count(machine, "a machine root"), na = count(auth, "an auth root");
    expect("user root covers machine", nu >= nm, 1);
    expect("machine root covers auth", nm >= na, 1);
    CertCloseStore(user, 0);
    CertCloseStore(machine, 0);
    CertCloseStore(auth, 0);
}

void entry(void) {
    own_store();
    other_stores();
    out(failures ? "m11_cert_stores: failed\n" : "m11_cert_stores: ok\n");
    ExitProcess(failures);
}
