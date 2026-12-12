// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 three games (target/game-analysis/report.md, item 7): an
// observation-only probe of the signature checks God of War Ragnarok's
// anti-tamper code and The Last of Us Part I's import (imagehlp's
// certificate table functions; crypt32's CryptVerifyMessageSignature,
// CryptDecodeObject, CertGetEnhancedKeyUsage, CertVerifyTimeValidity,
// CertOpenStore, CertAddStoreToCollection, CertGetNameStringA,
// CryptMemAlloc/Free, CertFreeCertificateContext; wintrust's WinVerifyTrust
// and WTHelperProvDataFromStateData, WTHelperGetProvSignerFromChain,
// WTHelperGetProvCertFromChain) and Hogwarts Legacy's
// (CertOpenSystemStoreW, CertEnumCertificatesInStore,
// CertDuplicateCertificateContext). No verdict and no golden: every line is
// "observe <family>-<name> <values>" and the program exits 0. imagehlp,
// crypt32, wintrust and bcrypt are loaded by name and every function is
// resolved at run time ("observe missing <name>" where it is absent).
//
// Files, each a family of its own (regprobe.h's runner, at most 60 s):
//   self       m11_signed.exe beside this program: hello.exe signed at
//              build time with a throwaway self-signed certificate
//              (tools/authenticode/sign.py; CN "minwine probe signer")
//   ossl       m11_signed_osslsigncode.exe, the same signed by osslsigncode
//              when the build job had it ("absent" otherwise)
//   unsigned   m11_unsigned.exe, hello.exe as built
//   code       m11_signed.exe with one code byte changed (made here)
//   sig        m11_signed.exe with one byte of the signature changed
//   tail       m11_signed.exe with 8 bytes appended after the table
//   ms-<name>  Windows files from a fixed list (embedded or catalog
//              signatures; only the first four with an embedded one get
//              the full treatment); their label, never their path
// For each: the certificate table through imagehlp (count per type
// filter, header, data, size protocol, bad indices) against the PE's own
// security directory; the PKCS #7 through CryptVerifyMessageSignature
// (sizes, the signer's names, EKU, time validity, errors: bad index,
// cbSize 0, PKCS_7 only, truncated, garbage), CryptDecodeObject of the
// signed content (SPC_INDIRECT_DATA) and of the signer's certificate, the
// embedded digest against the file's own Authenticode digest (bcrypt),
// stores (PKCS7, collection); WinVerifyTrust(WTD_UI_NONE) with no
// revocation, whole-chain revocation, cache-only retrieval, and the
// WTHelper walk of the signer's chain (names, self-signed, trusted root,
// errors). Then once: WinVerifyTrust's argument errors, the ROOT system
// store (CertOpenSystemStoreW, enumeration, duplication), CryptMem*.
//
// The names printed are the signers' and issuers' (Microsoft's or the
// throwaway certificate's own), never the runner's.

#include "m11probe.h"
#include <wincrypt.h>
#include <wintrust.h>
#include <imagehlp.h>

static HMODULE ih_, c32_, wt_, bc_;
static WCHAR dir_[MAX_PATH], work_[MAX_PATH];
static WCHAR p_[MAX_PATH + 64], q_[MAX_PATH + 64];

typedef BOOL(WINAPI *enumcert_fn)(HANDLE, WORD, PDWORD, PDWORD, DWORD);
typedef BOOL(WINAPI *certhdr_fn)(HANDLE, DWORD, LPWIN_CERTIFICATE);
typedef BOOL(WINAPI *certdata_fn)(HANDLE, DWORD, LPWIN_CERTIFICATE, PDWORD);
typedef BOOL(WINAPI *verifymsg_fn)(PCRYPT_VERIFY_MESSAGE_PARA, DWORD, const BYTE *, DWORD, BYTE *, DWORD *,
                                   PCCERT_CONTEXT *);
typedef BOOL(WINAPI *decode_fn)(DWORD, LPCSTR, const BYTE *, DWORD, DWORD, void *, DWORD *);
typedef BOOL(WINAPI *eku_fn)(PCCERT_CONTEXT, DWORD, PCERT_ENHKEY_USAGE, DWORD *);
typedef LONG(WINAPI *timevalid_fn)(LPFILETIME, PCERT_INFO);
typedef HCERTSTORE(WINAPI *openstore_fn)(LPCSTR, DWORD, HCRYPTPROV_LEGACY, DWORD, const void *);
typedef BOOL(WINAPI *addcoll_fn)(HCERTSTORE, HCERTSTORE, DWORD, DWORD);
typedef DWORD(WINAPI *namea_fn)(PCCERT_CONTEXT, DWORD, DWORD, void *, LPSTR, DWORD);
typedef LPVOID(WINAPI *memalloc_fn)(ULONG);
typedef LPVOID(WINAPI *memrealloc_fn)(LPVOID, ULONG);
typedef VOID(WINAPI *memfree_fn)(LPVOID);
typedef BOOL(WINAPI *freectx_fn)(PCCERT_CONTEXT);
typedef HCERTSTORE(WINAPI *opensys_fn)(HCRYPTPROV_LEGACY, LPCWSTR);
typedef PCCERT_CONTEXT(WINAPI *enumstore_fn)(HCERTSTORE, PCCERT_CONTEXT);
typedef PCCERT_CONTEXT(WINAPI *dup_fn)(PCCERT_CONTEXT);
typedef BOOL(WINAPI *closestore_fn)(HCERTSTORE, DWORD);
typedef LONG(WINAPI *wvt_fn)(HWND, GUID *, LPVOID);
typedef CRYPT_PROVIDER_DATA *(WINAPI *provdata_fn)(HANDLE);
typedef CRYPT_PROVIDER_SGNR *(WINAPI *provsgnr_fn)(CRYPT_PROVIDER_DATA *, DWORD, BOOL, DWORD);
typedef CRYPT_PROVIDER_CERT *(WINAPI *provcert_fn)(CRYPT_PROVIDER_SGNR *, DWORD);
typedef LONG(WINAPI *bopen_fn)(void **, LPCWSTR, LPCWSTR, ULONG);
typedef LONG(WINAPI *bcreate_fn)(void *, void **, PUCHAR, ULONG, PUCHAR, ULONG, ULONG);
typedef LONG(WINAPI *bdata_fn)(void *, PUCHAR, ULONG, ULONG);
typedef LONG(WINAPI *bfinish_fn)(void *, PUCHAR, ULONG, ULONG);
typedef LONG(WINAPI *bdestroy_fn)(void *);
typedef LONG(WINAPI *bclose_fn)(void *, ULONG);

static enumcert_fn enumcert_;
static certhdr_fn certhdr_;
static certdata_fn certdata_;
static verifymsg_fn verifymsg_;
static decode_fn decode_;
static eku_fn eku_;
static timevalid_fn timevalid_;
static openstore_fn openstore_;
static addcoll_fn addcoll_;
static namea_fn namea_;
static memalloc_fn memalloc_;
static memrealloc_fn memrealloc_;
static memfree_fn memfree_;
static freectx_fn freectx_;
static opensys_fn opensys_;
static enumstore_fn enumstore_;
static dup_fn dup_;
static closestore_fn closestore_;
static wvt_fn wvt_;
static provdata_fn provdata_;
static provsgnr_fn provsgnr_;
static provcert_fn provcert_;

static GUID generic_v2_ = {0x00AAC56B, 0xCD44, 0x11d0, {0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE}};
static GUID unknown_guid_ = {0x12345678, 0x1234, 0x1234, {1, 2, 3, 4, 5, 6, 7, 8}};

// ------------------------------------------------------------ files

static unsigned char *file_;
static DWORD file_size_;

/// The whole file in file_ (VirtualAlloc'd), or 0.
static int load(const WCHAR *path) {
    if (file_)
        VirtualFree(file_, 0, MEM_RELEASE), file_ = 0;
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    LARGE_INTEGER sz;
    GetFileSizeEx(h, &sz);
    if (sz.QuadPart > 512ll << 20 || sz.QuadPart <= 0) {
        CloseHandle(h);
        return 0;
    }
    file_size_ = (DWORD)sz.QuadPart;
    file_ = (unsigned char *)VirtualAlloc(0, file_size_ + 64, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD got = 0, at = 0;
    while (at < file_size_ && ReadFile(h, file_ + at, file_size_ - at, &got, 0) && got)
        at += got;
    CloseHandle(h);
    return at == file_size_;
}

static int save(const WCHAR *path, const unsigned char *b, DWORD n) {
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return 0;
    DWORD w = 0;
    BOOL ok = WriteFile(h, b, n, &w, 0);
    CloseHandle(h);
    return ok && w == n;
}

/// The PE's checksum and security-directory offsets, and the directory.
static int pe_dirs(DWORD *cks, DWORD *sec, DWORD *sec_at, DWORD *sec_size, DWORD *first_raw) {
    if (file_size_ < 0x200 || file_[0] != 'M' || file_[1] != 'Z')
        return 0;
    DWORD pe = *(DWORD *)(file_ + 0x3c);
    if (pe + 0x200 > file_size_ || *(DWORD *)(file_ + pe) != 0x4550)
        return 0;
    DWORD opt = pe + 24;
    WORD magic = *(WORD *)(file_ + opt);
    DWORD dd = opt + (magic == 0x20b ? 112 : 96);
    *cks = opt + 64;
    *sec = dd + 4 * 8;
    *sec_at = *(DWORD *)(file_ + *sec);
    *sec_size = *(DWORD *)(file_ + *sec + 4);
    WORD nsec = *(WORD *)(file_ + pe + 6), optsize = *(WORD *)(file_ + pe + 20);
    DWORD sh = opt + optsize;
    *first_raw = 0;
    for (WORD i = 0; i < nsec; i++) {
        DWORD raw = *(DWORD *)(file_ + sh + 40 * i + 20), rsz = *(DWORD *)(file_ + sh + 40 * i + 16);
        if (raw && rsz && (!*first_raw || raw < *first_raw))
            *first_raw = raw;
    }
    return 1;
}

// ------------------------------------------------------------ DER

static int memcmp_(const void *a, const void *b, unsigned n);

/// The element at *at (tag, content, its length); *at moves past it.
static int der(const unsigned char *b, DWORD end, DWORD *at, unsigned *tag, DWORD *cs, DWORD *cl) {
    if (*at + 2 > end)
        return 0;
    *tag = b[*at];
    DWORD n = b[*at + 1], p = *at + 2;
    if (n & 0x80) {
        unsigned k = n & 0x7f;
        if (k > 4 || p + k > end)
            return 0;
        n = 0;
        for (unsigned i = 0; i < k; i++)
            n = n << 8 | b[p + i];
        p += k;
    }
    if (p + n > end)
        return 0;
    *cs = p, *cl = n, *at = p + n;
    return 1;
}

/// The signature value's offset in a PKCS #7 ContentInfo (SignedData's
/// first SignerInfo's encryptedDigest), and its length.
static int signature_bytes(const unsigned char *b, DWORD n, DWORD *off, DWORD *len) {
    DWORD at = 0, cs, cl;
    unsigned tag;
    if (!der(b, n, &at, &tag, &cs, &cl))
        return 0;
    DWORD a = cs, e = cs + cl;
    if (!der(b, e, &a, &tag, &cs, &cl))  // OID
        return 0;
    if (!der(b, e, &a, &tag, &cs, &cl))  // [0]
        return 0;
    DWORD a2 = cs, e2 = cs + cl;
    if (!der(b, e2, &a2, &tag, &cs, &cl))  // SignedData
        return 0;
    DWORD a3 = cs, e3 = cs + cl, last_s = 0, last_l = 0;
    while (a3 < e3 && der(b, e3, &a3, &tag, &cs, &cl))
        last_s = cs, last_l = cl;  // the signerInfos SET is last
    DWORD a4 = last_s, e4 = last_s + last_l;
    if (!der(b, e4, &a4, &tag, &cs, &cl))  // first SignerInfo
        return 0;
    DWORD a5 = cs, e5 = cs + cl;
    last_s = 0;
    while (a5 < e5 && der(b, e5, &a5, &tag, &cs, &cl))
        if (tag == 0x04)
            last_s = cs, last_l = cl;
    if (!last_s)
        return 0;
    *off = last_s, *len = last_l;
    return 1;
}

/// SpcIndirectDataContent's digest algorithm (1 sha1, 256 sha256, 0
/// other) and digest.
static int indirect_digest(const unsigned char *b, DWORD n, int *alg, const unsigned char **dg, DWORD *dl) {
    DWORD at = 0, cs, cl;
    unsigned tag;
    if (!der(b, n, &at, &tag, &cs, &cl))
        return 0;
    DWORD a = cs, e = cs + cl;
    if (!der(b, e, &a, &tag, &cs, &cl))  // SpcAttributeTypeAndOptionalValue
        return 0;
    if (!der(b, e, &a, &tag, &cs, &cl))  // DigestInfo
        return 0;
    DWORD a2 = cs, e2 = cs + cl;
    if (!der(b, e2, &a2, &tag, &cs, &cl))  // AlgorithmIdentifier
        return 0;
    DWORD a3 = cs;
    DWORD os, ol;
    if (!der(b, cs + cl, &a3, &tag, &os, &ol) || tag != 6)
        return 0;
    static const unsigned char sha256[] = {0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01};
    static const unsigned char sha1[] = {0x2b, 0x0e, 0x03, 0x02, 0x1a};
    *alg = 0;
    if (ol == 9 && !memcmp_(b + os, sha256, 9))
        *alg = 256;
    if (ol == 5 && !memcmp_(b + os, sha1, 5))
        *alg = 1;
    if (!der(b, e2, &a2, &tag, &cs, &cl) || tag != 4)
        return 0;
    *dg = b + cs, *dl = cl;
    return 1;
}

static int memcmp_(const void *a, const void *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (((const unsigned char *)a)[i] != ((const unsigned char *)b)[i])
            return 1;
    return 0;
}

/// The file's own Authenticode digest (bcrypt), the certificate table left
/// out; 0 when bcrypt or the algorithm is missing.
static int file_digest(int alg, unsigned char *out, DWORD *n) {
    DWORD cks, sec, sat, ssz, fr;
    if (!bc_ || !pe_dirs(&cks, &sec, &sat, &ssz, &fr))
        return 0;
    bopen_fn op = (bopen_fn)(void *)GetProcAddress(bc_, "BCryptOpenAlgorithmProvider");
    bcreate_fn cr = (bcreate_fn)(void *)GetProcAddress(bc_, "BCryptCreateHash");
    bdata_fn hd = (bdata_fn)(void *)GetProcAddress(bc_, "BCryptHashData");
    bfinish_fn fi = (bfinish_fn)(void *)GetProcAddress(bc_, "BCryptFinishHash");
    bdestroy_fn ds = (bdestroy_fn)(void *)GetProcAddress(bc_, "BCryptDestroyHash");
    bclose_fn cl = (bclose_fn)(void *)GetProcAddress(bc_, "BCryptCloseAlgorithmProvider");
    if (!op || !cr || !hd || !fi)
        return 0;
    void *a = 0, *h = 0;
    if (op(&a, alg == 1 ? L"SHA1" : L"SHA256", 0, 0) != 0)
        return 0;
    cr(a, &h, 0, 0, 0, 0, 0);
    DWORD end = sat && sat <= file_size_ ? sat : file_size_;
    hd(h, file_, cks, 0);
    hd(h, file_ + cks + 4, sec - cks - 4, 0);
    hd(h, file_ + sec + 8, end - sec - 8, 0);
    *n = alg == 1 ? 20 : 32;
    fi(h, out, *n, 0);
    if (ds)
        ds(h);
    if (cl)
        cl(a, 0);
    return 1;
}

// ------------------------------------------------------------ imagehlp

static unsigned char cert_[1 << 20];
static DWORD cert_len_;

static void imagehlp_part(const char *fam_, const WCHAR *path) {
    cert_len_ = 0;
    if (!enumcert_ || !certhdr_ || !certdata_)
        return;
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) {
        obs(fam_, "open-error", GetLastError());
        return;
    }
    DWORD count = 0xcccc, idx[8];
    fill(idx, sizeof idx, 0xcc);
    SetLastError(12345);
    BOOL r = enumcert_(h, CERT_SECTION_TYPE_ANY, &count, idx, 8);
    head(fam_, "enum-any");
    dec(r), out(" "), dec(r ? 0 : (long long)GetLastError()), out(" count="), dec(count), out(" index0="), dec(idx[0]);
    out("\n");
    DWORD c2 = 0xcccc;
    r = enumcert_(h, WIN_CERT_TYPE_PKCS_SIGNED_DATA, &c2, 0, 0);
    head(fam_, "enum-pkcs-signed-data-no-indices");
    dec(r), out(" count="), dec(c2), out("\n");
    DWORD c3 = 0xcccc;
    r = enumcert_(h, WIN_CERT_TYPE_X509, &c3, 0, 0);
    head(fam_, "enum-x509");
    dec(r), out(" count="), dec(c3), out("\n");
    GRE(fam_, "enum-null-count", enumcert_(h, CERT_SECTION_TYPE_ANY, 0, 0, 0));
    DWORD cks, sec, sat, ssz, fr;
    int dirs = pe_dirs(&cks, &sec, &sat, &ssz, &fr);
    head(fam_, "security-directory");
    out("present="), out(yn(dirs && sat)), out(" at-8-aligned="), out(yn(sat % 8 == 0)), out(" ends-file=");
    out(yn(sat + ssz == file_size_)), out(" size-8-aligned="), out(yn(ssz % 8 == 0)), out("\n");
    WIN_CERTIFICATE hdr;
    fill(&hdr, sizeof hdr, 0xcc);
    SetLastError(12345);
    r = certhdr_(h, 0, &hdr);
    DWORD e = GetLastError();
    head(fam_, "header-0");
    dec(r), out(" "), dec(r ? 0 : (long long)e);
    if (r)
        out(" length-is-directory-size="), out(yn(hdr.dwLength == ssz)), out(" revision="), out(numx(hdr.wRevision)),
            out(" type="), dec(hdr.wCertificateType), out(" cert-byte-untouched="),
            out(yn(hdr.bCertificate[0] == 0xcc));
    out("\n");
    GRE(fam_, "header-past-count", certhdr_(h, count == 0xcccc ? 1 : count, &hdr));
    GRE(fam_, "header-null", certhdr_(h, 0, 0));
    if (!r) {
        CloseHandle(h);
        return;
    }
    DWORD need = 0;
    SetLastError(12345);
    r = certdata_(h, 0, 0, &need);
    head(fam_, "data-size");
    dec(r), out(" "), dec(r ? 0 : (long long)GetLastError()), out(" need-is-header-length="), out(yn(need == hdr.dwLength));
    out("\n");
    DWORD n = need - 1;
    fill(cert_, 16, 0xcc);
    SetLastError(12345);
    r = certdata_(h, 0, (LPWIN_CERTIFICATE)cert_, &n);
    head(fam_, "data-one-short");
    dec(r), out(" "), dec(r ? 0 : (long long)GetLastError()), out(" length-out-is-need="), out(yn(n == need));
    out(" untouched="), out(yn(cert_[0] == 0xcc)), out("\n");
    n = need <= sizeof cert_ ? need : sizeof cert_;
    SetLastError(12345);
    r = certdata_(h, 0, (LPWIN_CERTIFICATE)cert_, &n);
    head(fam_, "data");
    dec(r), out(" "), dec(r ? 0 : (long long)GetLastError());
    if (r) {
        WIN_CERTIFICATE *w = (WIN_CERTIFICATE *)cert_;
        DWORD at = 8, cs, cl;
        unsigned tag;
        int ok = der(cert_, n, &at, &tag, &cs, &cl);
        out(" header-same="), out(yn(w->dwLength == hdr.dwLength && w->wRevision == hdr.wRevision &&
                                     w->wCertificateType == hdr.wCertificateType));
        out(" length-out="), out(yn(n == need)), out(" der-sequence="), out(yn(ok && tag == 0x30));
        if (ok)
            out(" padding="), dec((long long)hdr.dwLength - (long long)at);
        out(" bytes-are-file="), out(yn(sat + n <= file_size_ && !memcmp_(cert_, file_ + sat, n)));
        cert_len_ = ok ? at - 8 : 0;
    }
    out("\n");
    n = sizeof cert_;
    GRE(fam_, "data-past-count", certdata_(h, count, (LPWIN_CERTIFICATE)cert_, &n));
    GRE(fam_, "data-null-length", certdata_(h, 0, (LPWIN_CERTIFICATE)cert_, 0));
    CloseHandle(h);
    GRE(fam_, "enum-closed-handle", enumcert_(h, CERT_SECTION_TYPE_ANY, &count, 0, 0));
}

// ------------------------------------------------------------ crypt32

static unsigned char decoded_[1 << 16];
static char name_[512];

static void names(const char *fam_, PCCERT_CONTEXT c, const char *who) {
    if (!namea_ || !c)
        return;
    static const struct {
        const char *label;
        DWORD type, flags;
        void *para;
    } kinds[] = {{"simple", CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0},
                 {"friendly", CERT_NAME_FRIENDLY_DISPLAY_TYPE, 0, 0},
                 {"cn", CERT_NAME_ATTR_TYPE, 0, (void *)szOID_COMMON_NAME},
                 {"o", CERT_NAME_ATTR_TYPE, 0, (void *)szOID_ORGANIZATION_NAME},
                 {"c", CERT_NAME_ATTR_TYPE, 0, (void *)szOID_COUNTRY_NAME},
                 {"rdn", CERT_NAME_RDN_TYPE, 0, 0},
                 {"issuer-simple", CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_NAME_ISSUER_FLAG, 0},
                 {"issuer-cn", CERT_NAME_ATTR_TYPE, CERT_NAME_ISSUER_FLAG, (void *)szOID_COMMON_NAME},
                 {"email", CERT_NAME_EMAIL_TYPE, 0, 0},
                 {"type-99", 99, 0, 0}};
    for (unsigned i = 0; i < sizeof kinds / sizeof kinds[0]; i++) {
        DWORD rdn = CERT_X500_NAME_STR;
        void *para = kinds[i].type == CERT_NAME_RDN_TYPE ? (void *)&rdn : kinds[i].para;
        SetLastError(12345);
        DWORD r = namea_(c, kinds[i].type, kinds[i].flags, para, name_, sizeof name_);
        head(fam_, who);
        out(kinds[i].label), out(" "), dec(r), out(" [");
        put_a(name_, 400), out("] length-is-strlen-plus-1="), out(yn(r == slen_(name_) + 1)), out("\n");
    }
    SetLastError(12345);
    DWORD need = namea_(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, 0, 0);
    head(fam_, who);
    out("size-query "), dec(need), out(" "), dec(GetLastError()), out("\n");
    fill(name_, 8, 'x');
    DWORD r = namea_(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name_, 1);
    head(fam_, who);
    out("one-char "), dec(r), out(" first-nul="), out(yn(name_[0] == 0)), out("\n");
    fill(name_, 8, 'x');
    r = namea_(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name_, 4);
    head(fam_, who);
    out("four-chars "), dec(r), out(" ["), put_a(name_, 8), out("]\n");
}

static void eku(const char *fam_, PCCERT_CONTEXT c, const char *who) {
    if (!eku_ || !c)
        return;
    static const DWORD flags[] = {0, CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG, CERT_FIND_PROP_ONLY_ENHKEY_USAGE_FLAG};
    static const char *const fl[] = {"eku-any", "eku-ext-only", "eku-prop-only"};
    static unsigned char buf[4096];
    for (unsigned i = 0; i < 3; i++) {
        DWORD cb = 0;
        SetLastError(12345);
        BOOL r = eku_(c, flags[i], 0, &cb);
        DWORD e = GetLastError();
        head(fam_, who);
        out(fl[i]), out(" size "), dec(r), out(" "), out(numx(r ? (unsigned)e : e)), out(" cb-positive="), out(yn(cb > 0));
        out("\n");
        if (!r)
            continue;
        DWORD cb2 = cb;
        SetLastError(12345);
        r = eku_(c, flags[i], (PCERT_ENHKEY_USAGE)buf, &cb2);
        e = GetLastError();
        PCERT_ENHKEY_USAGE u = (PCERT_ENHKEY_USAGE)buf;
        head(fam_, who);
        out(fl[i]), out(" "), dec(r), out(" "), out(numx(e)), out(" count="), dec(r ? u->cUsageIdentifier : 0);
        for (DWORD k = 0; r && k < u->cUsageIdentifier && k < 16; k++)
            out(" "), out(u->rgpszUsageIdentifier[k]);
        out("\n");
        if (cb > 8) {
            DWORD cb3 = cb - 1;
            SetLastError(12345);
            r = eku_(c, flags[i], (PCERT_ENHKEY_USAGE)buf, &cb3);
            head(fam_, who);
            out(fl[i]), out(" one-short "), dec(r), out(" "), dec(GetLastError()), out(" cb-is-need="), out(yn(cb3 == cb));
            out("\n");
        }
    }
}

static void times(const char *fam_, PCCERT_CONTEXT c, const char *who) {
    if (!timevalid_ || !c)
        return;
    PCERT_INFO ci = c->pCertInfo;
    ULARGE_INTEGER nb, na, t;
    nb.LowPart = ci->NotBefore.dwLowDateTime, nb.HighPart = ci->NotBefore.dwHighDateTime;
    na.LowPart = ci->NotAfter.dwLowDateTime, na.HighPart = ci->NotAfter.dwHighDateTime;
    FILETIME ft;
    head(fam_, who);
    out("time-now "), dec(timevalid_(0, ci));
    t.QuadPart = nb.QuadPart - 864000000000ull;
    ft.dwLowDateTime = t.LowPart, ft.dwHighDateTime = t.HighPart;
    out(" day-before="), dec(timevalid_(&ft, ci));
    ft = ci->NotBefore;
    out(" not-before="), dec(timevalid_(&ft, ci));
    ft = ci->NotAfter;
    out(" not-after="), dec(timevalid_(&ft, ci));
    t.QuadPart = na.QuadPart + 1;
    ft.dwLowDateTime = t.LowPart, ft.dwHighDateTime = t.HighPart;
    out(" not-after-plus-100ns="), dec(timevalid_(&ft, ci));
    t.QuadPart = na.QuadPart + 864000000000ull;
    ft.dwLowDateTime = t.LowPart, ft.dwHighDateTime = t.HighPart;
    out(" day-after="), dec(timevalid_(&ft, ci));
    out(" version="), dec(ci->dwVersion), out(" serial-bytes="), dec(ci->SerialNumber.cbData), out("\n");
}

static void verify_msg(const char *fam_, const char *label, const unsigned char *b, DWORD n, DWORD index,
                       DWORD para_size, DWORD enc, int keep_signer, PCCERT_CONTEXT *signer_out) {
    CRYPT_VERIFY_MESSAGE_PARA vp;
    zero(&vp, sizeof vp);
    vp.cbSize = para_size;
    vp.dwMsgAndCertEncodingType = enc;
    DWORD cb = 0;
    PCCERT_CONTEXT signer = 0;
    SetLastError(12345);
    BOOL r = 0;
    DWORD x = 0;
    __try {
        r = verifymsg_(&vp, index, b, n, 0, &cb, 0);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD e = GetLastError();
    head(fam_, label);
    if (x) {
        out("exception "), hex(x), out("\n");
        return;
    }
    out("size "), dec(r), out(" "), out(numx(r ? 0 : e)), out(" cb-positive="), out(yn(cb > 0));
    DWORD cb2 = cb;
    SetLastError(12345);
    x = 0;
    __try {
        r = verifymsg_(&vp, index, b, n, decoded_, &cb2, &signer);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    e = GetLastError();
    if (x) {
        out(" exception "), hex(x), out("\n");
        return;
    }
    out(" full "), dec(r), out(" "), out(numx(r ? 0 : e)), out(" cb-same="), out(yn(cb2 == cb)), out(" signer=");
    out(yn(signer != 0)), out(" content-is-sequence="), out(yn(r && decoded_[0] == 0x30)), out("\n");
    if (r && cb > 2) {
        DWORD cb3 = cb - 1;
        SetLastError(12345);
        BOOL r3 = verifymsg_(&vp, index, b, n, decoded_ + 32768, &cb3, 0);
        head(fam_, label);
        out("one-short "), dec(r3), out(" "), dec(GetLastError()), out(" cb-is-need="), out(yn(cb3 == cb)), out("\n");
    }
    if (signer && keep_signer && signer_out)
        *signer_out = signer;
    else if (signer && freectx_)
        freectx_(signer);
}

static void crypt_part(const char *fam_, int full) {
    if (!cert_len_ || !verifymsg_)
        return;
    const unsigned char *p7 = cert_ + 8;
    DWORD n = cert_len_;
    PCCERT_CONTEXT signer = 0;
    const DWORD enc = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;
    verify_msg(fam_, "verify", p7, n, 0, sizeof(CRYPT_VERIFY_MESSAGE_PARA), enc, 1, &signer);
    // The signed content's digest against the file's own.
    int alg = 0;
    const unsigned char *dg = 0;
    DWORD dl = 0;
    CRYPT_VERIFY_MESSAGE_PARA vp;
    zero(&vp, sizeof vp);
    vp.cbSize = sizeof vp, vp.dwMsgAndCertEncodingType = enc;
    DWORD cb = sizeof decoded_;
    if (verifymsg_(&vp, 0, p7, n, decoded_, &cb, 0) && indirect_digest(decoded_, cb, &alg, &dg, &dl)) {
        unsigned char mine[32];
        DWORD ml = 0;
        int have = file_digest(alg, mine, &ml);
        head(fam_, "content-digest");
        out("alg="), dec(alg), out(" length="), dec(dl), out(" matches-file="), out(have ? yn(ml == dl && !memcmp_(mine, dg, dl)) : "unknown");
        out("\n");
    }
    if (decode_ && cb && decoded_[0] == 0x30) {
        static unsigned char dbuf[8192];
        DWORD dn = 0;
        SetLastError(12345);
        BOOL r = decode_(enc, SPC_INDIRECT_DATA_OBJID, decoded_, cb, 0, 0, &dn);
        head(fam_, "decode-spc-indirect");
        dec(r), out(" "), out(numx(r ? 0 : GetLastError())), out(" size-positive="), out(yn(dn > 0));
        if (r && dn <= sizeof dbuf && decode_(enc, SPC_INDIRECT_DATA_OBJID, decoded_, cb, 0, dbuf, &dn)) {
            SPC_INDIRECT_DATA_CONTENT *s = (SPC_INDIRECT_DATA_CONTENT *)dbuf;
            out(" data-oid="), out(s->Data.pszObjId ? s->Data.pszObjId : "(null)"), out(" digest-oid=");
            out(s->DigestAlgorithm.pszObjId ? s->DigestAlgorithm.pszObjId : "(null)"), out(" digest-length=");
            dec(s->Digest.cbData);
        }
        out("\n");
    }
    if (signer) {
        names(fam_, signer, "signer");
        eku(fam_, signer, "signer");
        times(fam_, signer, "signer");
        if (decode_) {
            DWORD dn = 0;
            SetLastError(12345);
            BOOL r = decode_(X509_ASN_ENCODING, X509_CERT_TO_BE_SIGNED, signer->pbCertEncoded, signer->cbCertEncoded, 0, 0,
                             &dn);
            head(fam_, "decode-cert-to-be-signed");
            dec(r), out(" "), out(numx(r ? 0 : GetLastError())), out(" size-positive="), out(yn(dn > 0));
            if (r && dn > 16) {
                static unsigned char dbuf[16384];
                DWORD d2 = dn - 1;
                SetLastError(12345);
                BOOL r2 = decode_(X509_ASN_ENCODING, X509_CERT_TO_BE_SIGNED, signer->pbCertEncoded,
                                  signer->cbCertEncoded, 0, dbuf, &d2);
                out(" one-short="), dec(r2), out("/"), dec(GetLastError()), out(" cb-is-need="), out(yn(d2 == dn));
            }
            out("\n");
            DWORD d4 = 0;
            GREX(fam_, "decode-garbage", decode_(X509_ASN_ENCODING, X509_CERT_TO_BE_SIGNED, (const BYTE *)"\x01\x02\x03",
                                                 3, 0, 0, &d4));
            GREX(fam_, "decode-garbage-error", GetLastError());
        }
    }
    if (full) {
        verify_msg(fam_, "verify-index-1", p7, n, 1, sizeof(CRYPT_VERIFY_MESSAGE_PARA), enc, 0, 0);
        verify_msg(fam_, "verify-cbsize-0", p7, n, 0, 0, enc, 0, 0);
        verify_msg(fam_, "verify-pkcs7-only", p7, n, 0, sizeof(CRYPT_VERIFY_MESSAGE_PARA), PKCS_7_ASN_ENCODING, 0, 0);
        verify_msg(fam_, "verify-x509-only", p7, n, 0, sizeof(CRYPT_VERIFY_MESSAGE_PARA), X509_ASN_ENCODING, 0, 0);
        verify_msg(fam_, "verify-truncated", p7, n / 2, 0, sizeof(CRYPT_VERIFY_MESSAGE_PARA), enc, 0, 0);
        verify_msg(fam_, "verify-garbage", (const unsigned char *)"\x30\x03\x02\x01\x01", 5, 0,
                   sizeof(CRYPT_VERIFY_MESSAGE_PARA), enc, 0, 0);
        // Stores: the message's own, and a collection over it.
        if (openstore_ && enumstore_) {
            CRYPT_DATA_BLOB blob;
            blob.cbData = n, blob.pbData = (BYTE *)p7;
            SetLastError(12345);
            HCERTSTORE s = openstore_(CERT_STORE_PROV_PKCS7, enc, 0, 0, &blob);
            head(fam_, "store-pkcs7");
            out(yn(s != 0)), out(" "), out(numx(s ? 0 : GetLastError()));
            unsigned count = 0;
            PCCERT_CONTEXT c = 0, first = 0;
            while (s && (c = enumstore_(s, c)) != 0) {
                if (!count && dup_)
                    first = dup_(c);
                count++;
            }
            out(" count="), dec(count);
            if (first && dup_) {
                PCCERT_CONTEXT d = dup_(first);
                out(" duplicate-is-same-pointer="), out(yn(d == first));
                if (freectx_)
                    out(" free-dup="), dec(freectx_(d));
            }
            out("\n");
            if (s && addcoll_) {
                HCERTSTORE coll = openstore_(CERT_STORE_PROV_COLLECTION, 0, 0, 0, 0);
                SetLastError(12345);
                BOOL r = addcoll_(coll, s, 0, 0);
                head(fam_, "collection");
                out("open="), out(yn(coll != 0)), out(" add="), dec(r), out(" "), out(numx(r ? 0 : GetLastError()));
                unsigned cc = 0;
                c = 0;
                while (coll && (c = enumstore_(coll, c)) != 0)
                    cc++;
                out(" count-is-member="), out(yn(cc == count));
                SetLastError(12345);
                r = addcoll_(coll, 0, 0, 0);
                out(" add-null="), dec(r), out("/"), out(numx(GetLastError()));
                out("\n");
                if (closestore_ && coll)
                    closestore_(coll, 0);
            }
            if (first && freectx_)
                freectx_(first);
            if (s && closestore_) {
                SetLastError(12345);
                BOOL r = closestore_(s, CERT_CLOSE_STORE_CHECK_FLAG);
                obs2(fam_, "store-close-check", r, r ? 0 : GetLastError());
            }
        }
    }
    if (signer && freectx_) {
        SetLastError(12345);
        obs2(fam_, "free-signer", freectx_(signer), GetLastError());
    }
}

// ------------------------------------------------------------ wintrust

static void wvt_line(const char *fam_, const char *label, const WCHAR *path, DWORD revoke, DWORD prov, int walk) {
    if (!wvt_)
        return;
    WINTRUST_FILE_INFO fi;
    zero(&fi, sizeof fi);
    fi.cbStruct = sizeof fi;
    fi.pcwszFilePath = path;
    WINTRUST_DATA wd;
    zero(&wd, sizeof wd);
    wd.cbStruct = sizeof wd;
    wd.dwUIChoice = WTD_UI_NONE;
    wd.fdwRevocationChecks = revoke;
    wd.dwUnionChoice = WTD_CHOICE_FILE;
    wd.pFile = &fi;
    wd.dwStateAction = WTD_STATEACTION_VERIFY;
    wd.dwProvFlags = prov;
    LONG r = 0;
    DWORD x = 0;
    DWORD t0 = GetTickCount();
    __try {
        r = wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, &wd);
    } __except (x = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    DWORD ms = GetTickCount() - t0;
    head(fam_, label);
    if (x) {
        out("exception "), hex(x), out("\n");
        return;
    }
    out(numx((unsigned)r)), out(" state="), out(yn(wd.hWVTStateData != 0)), out(" over-5s="), out(yn(ms > 5000));
    out("\n");
    if (walk && wd.hWVTStateData && provdata_) {
        CRYPT_PROVIDER_DATA *pd = provdata_(wd.hWVTStateData);
        head(fam_, "walk");
        out("provider-data="), out(yn(pd != 0));
        if (pd) {
            out(" signers="), dec(pd->csSigners), out(" final-error="), out(numx(pd->dwFinalError));
            out(" ui-choice="), dec(pd->dwRegPolicySettings ? 1 : 0);
        }
        out("\n");
        CRYPT_PROVIDER_SGNR *sg = pd && provsgnr_ ? provsgnr_(pd, 0, FALSE, 0) : 0;
        if (pd && provsgnr_) {
            obs_yn(fam_, "walk-signer-1-null", provsgnr_(pd, 1, FALSE, 0) == 0);
            obs_yn(fam_, "walk-counter-0", provsgnr_(pd, 0, TRUE, 0) != 0);
        }
        if (sg) {
            head(fam_, "walk-signer");
            out("chain="), dec(sg->csCertChain), out(" error="), out(numx(sg->dwError)), out(" type="), dec(sg->dwSignerType);
            out(" counter-signers="), dec(sg->csCounterSigners), out(" chain-context="), out(yn(sg->pChainContext != 0));
            out("\n");
            for (DWORD i = 0; provcert_ && i < sg->csCertChain && i < 8; i++) {
                CRYPT_PROVIDER_CERT *pc = provcert_(sg, i);
                head(fam_, "walk-cert");
                dec(i);
                if (pc) {
                    if (namea_ && pc->pCert)
                        namea_(pc->pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, 0, name_, sizeof name_);
                    else
                        name_[0] = 0;
                    out(" ["), put_a(name_, 200), out("] self-signed="), dec(pc->fSelfSigned), out(" trusted-root=");
                    dec(pc->fTrustedRoot), out(" test="), dec(pc->fTestCert), out(" commercial="), dec(pc->fCommercial);
                    out(" error="), out(numx(pc->dwError)), out(" confidence="), out(numx(pc->dwConfidence));
                    out(" revoked-reason="), dec(pc->dwRevokedReason);
                } else {
                    out(" null");
                }
                out("\n");
            }
            if (provcert_)
                obs_yn(fam_, "walk-cert-past-chain-null", provcert_(sg, sg->csCertChain) == 0);
            if (sg->csCertChain && provcert_ && eku_) {
                CRYPT_PROVIDER_CERT *top = provcert_(sg, sg->csCertChain - 1);
                if (top && top->pCert)
                    eku(fam_, top->pCert, "chain-top");
            }
        }
    }
    wd.dwStateAction = WTD_STATEACTION_CLOSE;
    LONG rc = wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, &wd);
    if (rc)
        obs_hex(fam_, "close", (unsigned)rc);
}

static void wintrust_part(const char *fam_, const WCHAR *path, int full) {
    wvt_line(fam_, "wvt-revoke-none", path, WTD_REVOKE_NONE, 0, 1);
    wvt_line(fam_, "wvt-revocation-check-none-flag", path, WTD_REVOKE_NONE, WTD_REVOCATION_CHECK_NONE, 0);
    if (full) {
        wvt_line(fam_, "wvt-whole-chain-cache-only", path, WTD_REVOKE_WHOLECHAIN, WTD_CACHE_ONLY_URL_RETRIEVAL, 0);
        wvt_line(fam_, "wvt-whole-chain", path, WTD_REVOKE_WHOLECHAIN, 0, 0);
        wvt_line(fam_, "wvt-chain-exclude-root", path, WTD_REVOKE_NONE, WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT, 0);
    }
}

// ------------------------------------------------------------ families

static void one_file(const char *fam_, const WCHAR *path, int full) {
    if (!load(path)) {
        obs_s(fam_, "file", "absent");
        return;
    }
    obs_s(fam_, "file", "present");
    imagehlp_part(fam_, path);
    crypt_part(fam_, full);
    wintrust_part(fam_, path, full);
}

static void fam_self(void) {
    one_file("self", join_w(p_, dir_, L"m11_signed.exe"), 1);
}
static void fam_ossl(void) {
    one_file("ossl", join_w(p_, dir_, L"m11_signed_osslsigncode.exe"), 1);
}
static void fam_unsigned(void) {
    one_file("unsigned", join_w(p_, dir_, L"m11_unsigned.exe"), 0);
}

static void tampered(const char *fam_, int how) {
    if (!load(join_w(p_, dir_, L"m11_signed.exe"))) {
        obs_s(fam_, "file", "absent");
        return;
    }
    DWORD cks, sec, sat, ssz, fr;
    if (!pe_dirs(&cks, &sec, &sat, &ssz, &fr) || !sat) {
        obs_s(fam_, "file", "unsigned");
        return;
    }
    DWORD n = file_size_;
    if (how == 0) {
        file_[fr + 0x10] ^= 0xff;
    } else if (how == 1) {
        DWORD off = 0, len = 0;
        if (!signature_bytes(file_ + sat + 8, ssz - 8, &off, &len)) {
            obs_s(fam_, "file", "no-signature-found");
            return;
        }
        file_[sat + 8 + off + len / 2] ^= 0xff;
    } else {
        zero(file_ + n, 8);
        n += 8;
    }
    join_w(q_, work_, how == 0 ? L"code.exe" : how == 1 ? L"sig.exe" : L"tail.exe");
    if (!save(q_, file_, n)) {
        obs_s(fam_, "file", "not-written");
        return;
    }
    one_file(fam_, q_, 0);
    DeleteFileW(q_);
}

static void fam_code(void) {
    tampered("code", 0);
}
static void fam_sig(void) {
    tampered("sig", 1);
}
static void fam_tail(void) {
    tampered("tail", 2);
}

static const struct {
    const char *label;
    int base;  // 0 System32, 1 Windows, 2 Program Files (x86), 3 Program Files
    const WCHAR *rel;
} ms_[] = {
    {"ms-ntoskrnl", 0, L"ntoskrnl.exe"},
    {"ms-ntfs-sys", 0, L"drivers\\ntfs.sys"},
    {"ms-ci-dll", 0, L"ci.dll"},
    {"ms-clr-dll", 1, L"Microsoft.NET\\Framework64\\v4.0.30319\\clr.dll"},
    {"ms-msedge", 2, L"Microsoft\\Edge\\Application\\msedge.exe"},
    {"ms-defender-mpcmdrun", 3, L"Windows Defender\\MpCmdRun.exe"},
    {"ms-kernel32-catalog", 0, L"kernel32.dll"},
    {"ms-notepad-catalog", 0, L"notepad.exe"},
};
static unsigned ms_index_, ms_full_;

static void fam_ms(void) {
    WCHAR base[MAX_PATH];
    int b = ms_[ms_index_].base;
    if (b == 0)
        GetSystemDirectoryW(base, MAX_PATH);
    else if (b == 1)
        GetWindowsDirectoryW(base, MAX_PATH);
    else if (!GetEnvironmentVariableW(b == 2 ? L"ProgramFiles(x86)" : L"ProgramFiles", base, MAX_PATH))
        base[0] = 0;
    wput(base + wlen(base), L"\\");
    join_w(p_, base, ms_[ms_index_].rel);
    if (!load(p_)) {
        obs_s(ms_[ms_index_].label, "file", "absent");
        return;
    }
    DWORD cks, sec, sat, ssz, fr;
    int embedded = pe_dirs(&cks, &sec, &sat, &ssz, &fr) && sat != 0;
    obs_s(ms_[ms_index_].label, "file", embedded ? "embedded-signature" : "no-embedded-signature");
    int full = embedded && ms_full_ < 4;
    if (full)
        ms_full_++;
    imagehlp_part(ms_[ms_index_].label, p_);
    crypt_part(ms_[ms_index_].label, full);
    wintrust_part(ms_[ms_index_].label, p_, full);
}

static void fam_once(void) {
    if (wvt_) {
        WINTRUST_FILE_INFO fi;
        zero(&fi, sizeof fi);
        fi.cbStruct = sizeof fi;
        fi.pcwszFilePath = join_w(p_, dir_, L"m11_signed.exe");
        WINTRUST_DATA wd;
        zero(&wd, sizeof wd);
        wd.cbStruct = sizeof wd;
        wd.dwUIChoice = WTD_UI_NONE;
        wd.dwUnionChoice = WTD_CHOICE_FILE;
        wd.pFile = &fi;
        GREX("once", "wvt-unknown-action", (unsigned)wvt_((HWND)INVALID_HANDLE_VALUE, &unknown_guid_, &wd));
        wd.cbStruct = 0;
        GREX("once", "wvt-cbstruct-0", (unsigned)wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, &wd));
        wd.cbStruct = sizeof wd;
        wd.pFile = 0;
        GREX("once", "wvt-null-file-info", (unsigned)wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, &wd));
        wd.pFile = &fi;
        fi.pcwszFilePath = join_w(p_, dir_, L"no-such-file.exe");
        GREX("once", "wvt-missing-file", (unsigned)wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, &wd));
        fi.pcwszFilePath = join_w(p_, dir_, L"m11_signed.exe");
        GREX("once", "wvt-hwnd-null", (unsigned)wvt_(0, &generic_v2_, &wd));
        wd.dwUnionChoice = 99;
        GREX("once", "wvt-union-99", (unsigned)wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, &wd));
        GREX("once", "wvt-null-data", (unsigned)wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, 0));
        // A file that is not a PE.
        join_w(q_, work_, L"text.txt");
        save(q_, (const unsigned char *)"not a program", 13);
        wd.dwUnionChoice = WTD_CHOICE_FILE;
        fi.pcwszFilePath = q_;
        GREX("once", "wvt-text-file", (unsigned)wvt_((HWND)INVALID_HANDLE_VALUE, &generic_v2_, &wd));
        DeleteFileW(q_);
    }
    if (opensys_ && enumstore_) {
        SetLastError(12345);
        HCERTSTORE s = opensys_(0, L"ROOT");
        head("once", "system-root");
        out(yn(s != 0)), out(" "), out(numx(s ? 0 : GetLastError()));
        unsigned count = 0, self = 0;
        PCCERT_CONTEXT c = 0, first = 0;
        while (s && (c = enumstore_(s, c)) != 0) {
            if (!count && dup_)
                first = dup_(c);
            count++;
        }
        out(" count-positive="), out(yn(count > 0)), out(" count-ge-10="), out(yn(count >= 10));
        if (first && dup_) {
            PCCERT_CONTEXT d = dup_(first);
            out(" duplicate-is-same-pointer="), out(yn(d == first)), out(" store-of-dup-is-store="), out(yn(d->hCertStore == s));
            if (freectx_)
                freectx_(d), freectx_(first);
        }
        out("\n");
        (void)self;
        GREX("once", "enum-null-store", enumstore_(0, 0) != 0);
        if (closestore_ && s)
            obs2("once", "system-root-close", closestore_(s, 0), 0);
        SetLastError(12345);
        HCERTSTORE my = opensys_(0, L"MY");
        obs2("once", "system-my-opens", my != 0, my ? 0 : GetLastError());
        if (my && closestore_)
            closestore_(my, 0);
        SetLastError(12345);
        HCERTSTORE nx = opensys_(0, L"MinwineProbeNoSuchStore");
        obs2("once", "system-new-name-opens", nx != 0, nx ? 0 : GetLastError());
        if (nx && closestore_)
            closestore_(nx, 0);
        if (openstore_) {
            SetLastError(12345);
            HCERTSTORE r = openstore_(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_CURRENT_USER | CERT_STORE_READONLY_FLAG,
                                      L"ROOT");
            obs2("once", "openstore-system-root-readonly", r != 0, r ? 0 : GetLastError());
            if (r && closestore_)
                closestore_(r, 0);
            SetLastError(12345);
            HCERTSTORE m = openstore_(CERT_STORE_PROV_MEMORY, 0, 0, 0, 0);
            obs2("once", "openstore-memory", m != 0, m ? 0 : GetLastError());
            if (m && closestore_)
                closestore_(m, 0);
            GREX("once", "openstore-unknown-provider", openstore_((LPCSTR)(ULONG_PTR)9999, 0, 0, 0, 0) != 0);
        }
    }
    if (memalloc_ && memfree_) {
        void *a = memalloc_(16);
        obs_yn("once", "cryptmemalloc-16", a != 0);
        void *z = memalloc_(0);
        obs_yn("once", "cryptmemalloc-0-non-null", z != 0);
        if (memrealloc_ && a) {
            ((char *)a)[0] = 'k';
            void *b = memrealloc_(a, 4096);
            obs_yn("once", "cryptmemrealloc-keeps-data", b && ((char *)b)[0] == 'k');
            a = b;
        }
        memfree_(a);
        memfree_(z);
        memfree_(0);
        obs_yn("once", "cryptmemfree-null-returns", 1);
    }
}

void entry(void) {
    ih_ = LoadLibraryA("imagehlp.dll");
    c32_ = LoadLibraryA("crypt32.dll");
    wt_ = LoadLibraryA("wintrust.dll");
    bc_ = LoadLibraryA("bcrypt.dll");
    obs_yn("probe", "imagehlp-loaded", ih_ != 0);
    obs_yn("probe", "crypt32-loaded", c32_ != 0);
    obs_yn("probe", "wintrust-loaded", wt_ != 0);
    obs_yn("probe", "bcrypt-loaded", bc_ != 0);
    enumcert_ = OPT(enumcert_fn, ih_, "ImageEnumerateCertificates");
    certhdr_ = OPT(certhdr_fn, ih_, "ImageGetCertificateHeader");
    certdata_ = OPT(certdata_fn, ih_, "ImageGetCertificateData");
    verifymsg_ = OPT(verifymsg_fn, c32_, "CryptVerifyMessageSignature");
    decode_ = OPT(decode_fn, c32_, "CryptDecodeObject");
    eku_ = OPT(eku_fn, c32_, "CertGetEnhancedKeyUsage");
    timevalid_ = OPT(timevalid_fn, c32_, "CertVerifyTimeValidity");
    openstore_ = OPT(openstore_fn, c32_, "CertOpenStore");
    addcoll_ = OPT(addcoll_fn, c32_, "CertAddStoreToCollection");
    namea_ = OPT(namea_fn, c32_, "CertGetNameStringA");
    memalloc_ = OPT(memalloc_fn, c32_, "CryptMemAlloc");
    memrealloc_ = OPT(memrealloc_fn, c32_, "CryptMemRealloc");
    memfree_ = OPT(memfree_fn, c32_, "CryptMemFree");
    freectx_ = OPT(freectx_fn, c32_, "CertFreeCertificateContext");
    opensys_ = OPT(opensys_fn, c32_, "CertOpenSystemStoreW");
    enumstore_ = OPT(enumstore_fn, c32_, "CertEnumCertificatesInStore");
    dup_ = OPT(dup_fn, c32_, "CertDuplicateCertificateContext");
    closestore_ = OPT(closestore_fn, c32_, "CertCloseStore");
    wvt_ = OPT(wvt_fn, wt_, "WinVerifyTrust");
    provdata_ = OPT(provdata_fn, wt_, "WTHelperProvDataFromStateData");
    provsgnr_ = OPT(provsgnr_fn, wt_, "WTHelperGetProvSignerFromChain");
    provcert_ = OPT(provcert_fn, wt_, "WTHelperGetProvCertFromChain");
    own_dir(dir_, MAX_PATH);
    WCHAR *e = wput(work_, dir_);
    e = wput(e, L"m11sig-");
    e = wnum(e, GetCurrentProcessId());
    wput(e, L"\\");
    obs_yn("probe", "work-directory", CreateDirectoryW(work_, 0) != 0);
    fam("self", fam_self);
    fam("ossl", fam_ossl);
    fam("unsigned", fam_unsigned);
    fam("code", fam_code);
    fam("sig", fam_sig);
    fam("tail", fam_tail);
    for (ms_index_ = 0; ms_index_ < sizeof ms_ / sizeof ms_[0]; ms_index_++)
        if (!fam(ms_[ms_index_].label, fam_ms))
            break;
    fam("once", fam_once);
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(work_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
