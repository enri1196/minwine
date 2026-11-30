// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 36 (D583 item 1; runs r1 to r3, D584): an observation-only probe of
// bcrypt.dll's hashes, HMAC, AES-CMAC and AES-GMAC, multi-hash objects,
// PBKDF2, DeriveKeyCapi and the seven key derivation algorithms on native
// Windows, for the points D579 to D582 mark "to check (probe, <family>)":
// object buffers (sizes, alignment, the shortest buffer accepted, the bytes
// used and wiped), secrets and flags, state transitions after finish and
// duplicate, the properties of hash and KDF key handles, AES-GMAC's nonce,
// BCRYPT_MULTI_HASH_OPERATION arrays, the BCryptBufferDesc parameter lists
// of every KDF, output sizes and error precedence. No verdict and no golden:
// every line is "observe <family>-<key> <values...>" and the program exits 0.
//
// Line conventions (as m9_bcrypt_probe's, D573 item 1):
// - NTSTATUSes and flags print in hex ("st=0x..."), an exception as
//   "exc:<code>"; counts and sizes in decimal.
// - Pointers and handles never print. An out-pointer is filled with a
//   pattern before the call and prints as "null", "untouched" or "set"; a
//   handle inside a caller's buffer prints as its offset ("in-buffer:15");
//   a handle compared with another prints "same-as-alg", "other" and so on.
// - Digests, MACs and derived keys print in full ("v=<hex>") only for the
//   fixed public inputs below (FIPS 180-4, RFC 1319/1320/1321, RFC 2202,
//   RFC 4231, RFC 4493, the GCM specification and NIST CAVP GCM, RFC 6070,
//   RFC 7914, RFC 5869 and the TLS PRF test inputs) or for fixed patterns
//   the program builds; random data never prints, only "same"/"differs".
// - Buffer effects print as counts of bytes that differ from the fill
//   pattern 0xCC ("used=", "cc-after=", "zero-after=") and "beyond=none".
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught): kat, create, data, finish, dup, destroy, oneshot,
// hprops, gmac, cmac, multi, pbkdf2, capi, kdfkey, kdf, hkdf, prec, hazard
// (last: stale handles and unmapped memory; it may end the process, so
// "done" may be missing). bcrypt.dll is loaded and its functions resolved
// at run time, so the probe also runs where they are missing (a family that
// needs one prints "skipped").
//
// Runs (D583 item 1): m9-iocp-windows with programs=m9_bcrypt_hash_probe and
// runner=windows-2022 (build 20348, the nearer build to 19045).
//
// Slice 2a (D587, target build 26100; D591 item 7): run on
// runner=windows-2025. The families x3kat, x3create, x3xof, x3custom,
// x3reuse, x3oneshot, x3props, x3multi and x3kdf observe the SHA-3 family
// 26100 adds (SHA3-256/384/512, SHAKE128/256, CSHAKE128/256, KMAC128/256):
// object buffers, secrets, XOF
// output sizes and BCRYPT_HASH_DONT_RESET_FLAG, FunctionNameString and
// CustomizationString on hash handles, reuse and duplication, BCryptHash,
// properties, multi-hash objects and pseudo-handles, and SHA-3 names in
// PBKDF2, the KDF lists, HKDF and DeriveKeyCapi. Family gaps asks what D584
// and D585 left "not observed". They run before hazard; multi-late (now
// opening SHA256 with BCRYPT_MULTI_FLAG, as hazard's multi-ops case does)
// stays last. Every line of runs r1 to r3 keeps its key and meaning.

#include "m9probe.h"

#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wunused-variable"

void *memset(void *dst, int v, size_t n) {
    volatile unsigned char *d = dst;
    for (size_t i = 0; i < n; i++)
        d[i] = (unsigned char)v;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    volatile unsigned char *d = dst;
    const volatile unsigned char *s = src;
    for (size_t i = 0; i < n; i++)
        d[i] = s[i];
    return dst;
}

#define N(a) (sizeof(a) / sizeof((a)[0]))

// ------------------------------------------------------------ declarations

// bcrypt.h's types, declared here so no NTDDI_VERSION guard hides them.
typedef void *BH;
typedef struct {
    ULONG cbBuffer;
    ULONG BufferType;
    void *pvBuffer;
} BB_;
typedef struct {
    ULONG ulVersion;
    ULONG cBuffers;
    BB_ *pBuffers;
} BD_;
// BCRYPT_MULTI_HASH_OPERATION: iHash at 0, hashOperation at 4, pbBuffer at
// 8, cbBuffer at 16, 24 bytes (mingw-w64's bcrypt.h).
typedef struct {
    ULONG iHash;
    ULONG hashOperation;
    UCHAR *pbBuffer;
    ULONG cbBuffer;
} MOP_;

typedef NTSTATUS(WINAPI *open_fn)(BH *, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *close_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *getp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *setp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *chash_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *hdata_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *fin_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *dup_fn)(BH, BH *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *destroy_fn)(BH);
typedef NTSTATUS(WINAPI *hash1_fn)(BH, UCHAR *, ULONG, UCHAR *, ULONG, UCHAR *, ULONG);
typedef NTSTATUS(WINAPI *cmulti_fn)(BH, BH *, ULONG, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *pmulti_fn)(BH, ULONG, void *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *pbkdf2_fn)(BH, UCHAR *, ULONG, UCHAR *, ULONG, ULONGLONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *capi_fn)(BH, BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *gsk_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *kdf_fn)(BH, BD_ *, UCHAR *, ULONG, ULONG *, ULONG);

static HMODULE hb;
static open_fn pOpen;
static close_fn pClose;
static getp_fn pGet;
static setp_fn pSet;
static chash_fn pCreateHash;
static hdata_fn pHashData;
static fin_fn pFinish;
static dup_fn pDup;
static destroy_fn pDestroyHash;
static hash1_fn pHash;
static cmulti_fn pCreateMulti;
static pmulti_fn pProcessMulti;
static pbkdf2_fn pPbkdf2;
static capi_fn pCapi;
static gsk_fn pGenKey;
static destroy_fn pDestroyKey;
static kdf_fn pKdf;

static int have_core;  // open, close, get, set, create, data, finish, destroy

#define PAT_PTR ((void *)0x5A5A5A5A5A5A5A5Aull)
#define PAT_U32 0xA5A5A5A5u

#define ST_BUFFER_TOO_SMALL 0xC0000023u

#define F_HMAC 0x8u
#define F_CAPI_AES 0x10u
#define F_REUSABLE 0x20u
#define F_MULTI 0x40u

#define KDF_HASH_ALGORITHM 0x0
#define KDF_TLS_PRF_LABEL 0x4
#define KDF_TLS_PRF_SEED 0x5
#define KDF_ALGORITHMID 0x8
#define KDF_PARTYUINFO 0x9
#define KDF_PARTYVINFO 0xa
#define KDF_SUPPPUBINFO 0xb
#define KDF_SUPPPRIVINFO 0xc
#define KDF_LABEL 0xd
#define KDF_CONTEXT 0xe
#define KDF_SALT 0xf
#define KDF_ITERATION_COUNT 0x10
#define KDF_GENERIC_PARAMETER 0x11
#define KDF_KEYBITLENGTH 0x12
#define KDF_HKDF_SALT 0x13
#define KDF_HKDF_INFO 0x14

// ------------------------------------------------------------ output

static NTSTATUS gs;
static DWORD ge;

/// Run `expr` with any exception caught: gs holds its result, ge the
/// exception code (0 when none).
#define G(expr)                                                                                                        \
    do {                                                                                                               \
        ge = 0;                                                                                                        \
        gs = (NTSTATUS)0xEEEEEEEE;                                                                                     \
        __try {                                                                                                        \
            gs = (NTSTATUS)(expr);                                                                                     \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
            ge = GetExceptionCode();                                                                                   \
        }                                                                                                              \
    } while (0)

static int ok(void) {
    return !ge && gs == 0;
}

static void nl(void) {
    out("\n");
}

static void sp(const char *k) {
    out(" ");
    out(k);
    out("=");
}

static void kd(const char *k, long long v) {
    sp(k);
    dec(v);
}

static void kx(const char *k, unsigned long long v) {
    sp(k);
    hex(v);
}

static void ks(const char *k, const char *v) {
    sp(k);
    out(v);
}

static void kyn(const char *k, int v) {
    ks(k, v ? "yes" : "no");
}

/// The last call's status: "k=0x..." or "k=exc:0x...".
static void kst(const char *k) {
    sp(k);
    if (ge) {
        out("exc:");
        hex(ge);
    } else {
        hex((ULONG)gs);
    }
}

/// Bytes in hex ("-" when empty).
static void kv(const char *k, const unsigned char *p, unsigned n) {
    sp(k);
    if (!n)
        out("-");
    put_hexbytes(p, n);
}

/// "observe <fam>[-<a>][-<w>][-<b>]" with no trailing space.
static void line(const char *fam, const char *a, const WCHAR *w, const char *b) {
    out("observe ");
    out(fam);
    if (a && *a) {
        out("-");
        out(a);
    }
    if (w) {
        out("-");
        put_name(w, wlen(w));
    }
    if (b && *b) {
        out("-");
        out(b);
    }
}

static void kptr(const char *k, void *p) {
    ks(k, p == PAT_PTR ? "untouched" : p ? "set" : "null");
}

static void kcb(const char *k, ULONG cb) {
    if (cb == PAT_U32)
        ks(k, "untouched");
    else
        kd(k, cb);
}

/// A string of at most `n` units: the units before the first NUL, then
/// "nul=<index>" or "nul=none".
static void kwz(const char *k, const WCHAR *s, unsigned n) {
    unsigned z = 0;
    while (z < n && s[z])
        z++;
    sp(k);
    put_name(s, z);
    if (z < n)
        kd("nul", z);
    else
        ks("nul", "none");
}

static unsigned changed_count(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = 0;
    for (unsigned i = 0; i < n; i++)
        c += p[i] != v;
    return c;
}

static unsigned zero_count(const unsigned char *p, unsigned n) {
    unsigned c = 0;
    for (unsigned i = 0; i < n; i++)
        c += p[i] == 0;
    return c;
}

static int bytes_eq(const unsigned char *a, const unsigned char *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// "none", "some" or "all" of `n` bytes differ from fill `v`.
static const char *written(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = changed_count(p, n, v);
    return c == 0 ? "none" : c == n ? "all" : "some";
}

static ULONG u32at(const unsigned char *p) {
    return (ULONG)p[0] | (ULONG)p[1] << 8 | (ULONG)p[2] << 16 | (ULONG)p[3] << 24;
}

static ULONG_PTR ptrat(const unsigned char *p) {
    ULONG_PTR v = 0;
    for (int i = 7; i >= 0; i--)
        v = v << 8 | p[i];
    return v;
}

static unsigned wbytes(const WCHAR *s) {
    return 2 * (wlen(s) + 1);
}

static unsigned slen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

/// Is `p` a block of the process heap: "heap=process", "heap=other" or
/// "heap=none", and its size.
static void kheap(void *p) {
    static HANDLE heaps[64];
    DWORD n = GetProcessHeaps(64, heaps);
    int found = -1;
    for (DWORD i = 0; i < n && i < 64 && found < 0; i++) {
        BOOL v = FALSE;
        __try {
            v = HeapValidate(heaps[i], 0, p);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            v = FALSE;
        }
        if (v)
            found = (int)i;
    }
    sp("heap");
    if (found < 0) {
        out("none");
        return;
    }
    out(heaps[found] == GetProcessHeap() ? "process" : "other");
    SIZE_T sz = HeapSize(heaps[found], 0, p);
    kd("heapsize", sz == (SIZE_T)-1 ? -1 : (long long)sz);
}

/// Where a handle is relative to a caller's buffer.
static void kin(const char *k, BH h, unsigned char *buf, ULONG size) {
    sp(k);
    if (h == PAT_PTR)
        out("untouched");
    else if (!h)
        out("null");
    else if ((ULONG_PTR)h >= (ULONG_PTR)buf && (ULONG_PTR)h < (ULONG_PTR)buf + size) {
        out("in-buffer:");
        dec((long long)((ULONG_PTR)h - (ULONG_PTR)buf));
    } else
        out("outside");
}

// ------------------------------------------------------------ loading

static FARPROC gp(const char *n) {
    FARPROC p = hb ? GetProcAddress(hb, n) : 0;
    if (!p) {
        out("observe missing ");
        out(n);
        out("\n");
    }
    return p;
}

static void load_bcrypt(void) {
    SetLastError(0);
    hb = LoadLibraryW(L"bcrypt.dll");
    line("load", "bcrypt", 0, 0);
    ks("module", hb ? "set" : "null");
    kd("error", hb ? 0 : (long long)GetLastError());
    nl();
    pOpen = (open_fn)(void *)gp("BCryptOpenAlgorithmProvider");
    pClose = (close_fn)(void *)gp("BCryptCloseAlgorithmProvider");
    pGet = (getp_fn)(void *)gp("BCryptGetProperty");
    pSet = (setp_fn)(void *)gp("BCryptSetProperty");
    pCreateHash = (chash_fn)(void *)gp("BCryptCreateHash");
    pHashData = (hdata_fn)(void *)gp("BCryptHashData");
    pFinish = (fin_fn)(void *)gp("BCryptFinishHash");
    pDup = (dup_fn)(void *)gp("BCryptDuplicateHash");
    pDestroyHash = (destroy_fn)(void *)gp("BCryptDestroyHash");
    pHash = (hash1_fn)(void *)gp("BCryptHash");
    pCreateMulti = (cmulti_fn)(void *)gp("BCryptCreateMultiHash");
    pProcessMulti = (pmulti_fn)(void *)gp("BCryptProcessMultiOperations");
    pPbkdf2 = (pbkdf2_fn)(void *)gp("BCryptDeriveKeyPBKDF2");
    pCapi = (capi_fn)(void *)gp("BCryptDeriveKeyCapi");
    pGenKey = (gsk_fn)(void *)gp("BCryptGenerateSymmetricKey");
    pDestroyKey = (destroy_fn)(void *)gp("BCryptDestroyKey");
    pKdf = (kdf_fn)(void *)gp("BCryptKeyDerivation");
    have_core = pOpen && pClose && pGet && pSet && pCreateHash && pHashData && pFinish && pDestroyHash;
}

static int need(const char *fam, int have) {
    if (have_core && have)
        return 1;
    line(fam, "skipped", 0, 0);
    out(" missing-export\n");
    return 0;
}

// ------------------------------------------------------------ algorithms and fixed inputs

static const WCHAR *hashes[] = {L"SHA1", L"SHA256", L"SHA384", L"SHA512", L"MD5",
                                L"MD4",  L"MD2",    L"AES-GMAC", L"AES-CMAC"};
#define NPLAIN 7  // the first seven are plain hashes
static const WCHAR *kdfs[] = {L"SP800_108_CTR_HMAC", L"SP800_56A_CONCAT", L"PBKDF2", L"CAPI_KDF",
                              L"TLS1_1_KDF",         L"TLS1_2_KDF",       L"HKDF"};

static BH open_alg(const WCHAR *n, ULONG flags) {
    BH h = 0;
    G(pOpen(&h, n, 0, flags));
    return ok() ? h : 0;
}

static ULONG get_u32(BH h, const WCHAR *prop) {
    static unsigned char b[8];
    ULONG cb = 0;
    G(pGet(h, prop, b, 4, &cb, 0));
    return ok() && cb == 4 ? u32at(b) : PAT_U32;
}

static void close_alg(BH h) {
    if (h)
        pClose(h, 0);
}

// FIPS 180-4 / RFC 1321 inputs.
static const char *kat_in[] = {
    "",
    "a",
    "abc",
    "message digest",
    "abcdefghijklmnopqrstuvwxyz",
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
    "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
    "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
    "abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
};

static unsigned char key16[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
static unsigned char pattern[4096];  // pattern[i] = i & 0xFF, built in entry
static unsigned char hbuf[256];      // one digest or MAC
static unsigned char hbuf2[256];
static unsigned char ref[256];  // a reference digest
static __attribute__((aligned(16))) unsigned char obuf[8192 + 64];
static __attribute__((aligned(16))) unsigned char obuf2[8192 + 64];

// RFC 4493 / SP 800-38B.
static unsigned char cmac_k128[16] = {0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6,
                                      0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c};
static unsigned char cmac_k192[24] = {0x8e, 0x73, 0xb0, 0xf7, 0xda, 0x0e, 0x64, 0x52, 0xc8, 0x10, 0xf3, 0x2b,
                                      0x80, 0x90, 0x79, 0xe5, 0x62, 0xf8, 0xea, 0xd2, 0x52, 0x2c, 0x6b, 0x7b};
static unsigned char cmac_k256[32] = {0x60, 0x3d, 0xeb, 0x10, 0x15, 0xca, 0x71, 0xbe, 0x2b, 0x73, 0xae,
                                      0xf0, 0x85, 0x7d, 0x77, 0x81, 0x1f, 0x35, 0x2c, 0x07, 0x3b, 0x61,
                                      0x08, 0xd7, 0x2d, 0x98, 0x10, 0xa3, 0x09, 0x14, 0xdf, 0xf4};
static unsigned char cmac_msg[64] = {
    0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93, 0x17, 0x2a,
    0xae, 0x2d, 0x8a, 0x57, 0x1e, 0x03, 0xac, 0x9c, 0x9e, 0xb7, 0x6f, 0xac, 0x45, 0xaf, 0x8e, 0x51,
    0x30, 0xc8, 0x1c, 0x46, 0xa3, 0x5c, 0xe4, 0x11, 0xe5, 0xfb, 0xc1, 0x19, 0x1a, 0x0a, 0x52, 0xef,
    0xf6, 0x9f, 0x24, 0x45, 0xdf, 0x4f, 0x9b, 0x17, 0xad, 0x2b, 0x41, 0x7b, 0xe6, 0x6c, 0x37, 0x10};

// NIST CAVP gcmEncryptExtIV128.rsp, a PTlen=0 AADlen=128 record (a GMAC).
static unsigned char gmac_k[16] = {0x77, 0xbe, 0x63, 0x70, 0x89, 0x71, 0xc4, 0xe2,
                                   0x40, 0xd1, 0xcb, 0x79, 0xe8, 0xd7, 0x7f, 0xeb};
static unsigned char gmac_iv[12] = {0xe0, 0xe0, 0x0f, 0x19, 0xfe, 0xd7, 0xba, 0x01, 0x36, 0xa7, 0x97, 0xf3};
static unsigned char gmac_aad[16] = {0x7a, 0x43, 0xec, 0x1d, 0x9c, 0x0a, 0x5a, 0x78,
                                     0xa0, 0xb1, 0x65, 0x33, 0xa6, 0x21, 0x3c, 0xab};
static unsigned char zero32[64];

/// One hash or MAC of `in` with a provider-allocated object: the status of
/// the first failing step (in gs/ge) and the value in `out` (`*n` bytes).
static int digest(BH alg, const unsigned char *secret, ULONG cbs, ULONG cflags, const void *in, ULONG len,
                  unsigned char *outp, ULONG *n) {
    BH h = 0;
    *n = 0;
    G(pCreateHash(alg, &h, 0, 0, (UCHAR *)secret, cbs, cflags));
    if (!ok())
        return 0;
    ULONG dl = get_u32(alg, L"HashDigestLength");
    if (dl == PAT_U32 || dl > 128)
        dl = get_u32(h, L"HashDigestLength");
    G(pHashData(h, (UCHAR *)in, len, 0));
    if (ok() && dl != PAT_U32 && dl <= 128)
        G(pFinish(h, outp, dl, 0));
    int r = ok();
    if (r)
        *n = dl;
    NTSTATUS s = gs;
    DWORD e = ge;
    pDestroyHash(h);
    gs = s;
    ge = e;
    return r;
}

/// " st=... v=<hex>" for `digest`.
static void kdig(BH alg, const unsigned char *secret, ULONG cbs, ULONG cflags, const void *in, ULONG len) {
    ULONG n = 0;
    digest(alg, secret, cbs, cflags, in, len, hbuf, &n);
    kst("st");
    if (ok())
        kv("v", hbuf, n);
}

// ------------------------------------------------------------ kat

// RFC 2202 (HMAC-MD5 with 16-byte keys, HMAC-SHA1 with 20-byte keys) and
// RFC 4231 test cases 1 to 7: key byte (or 0 for "Jefe" / the 0x01..0x19
// key), key length, data.
static unsigned char hk[200], hd[200];
static const char *hmac_case_data(int set, int c, unsigned *len) {
    static const char *d6 = "Test Using Larger Than Block-Size Key - Hash Key First";
    static const char *d7a = "Test Using Larger Than Block-Size Key and Larger Than One Block-Size Data";
    static const char *d7b = "This is a test using a larger than block-size key and a larger than block-size data. The "
                             "key needs to be hashed before being used by the HMAC algorithm.";
    switch (c) {
    case 1:
        *len = 8;
        return "Hi There";
    case 2:
        *len = 28;
        return "what do ya want for nothing?";
    case 3:
        fill(hd, 50, 0xdd);
        *len = 50;
        return (const char *)hd;
    case 4:
        fill(hd, 50, 0xcd);
        *len = 50;
        return (const char *)hd;
    case 5:
        *len = 20;
        return "Test With Truncation";
    case 6:
        *len = slen(d6);
        return d6;
    default:
        *len = set == 2 ? slen(d7b) : slen(d7a);
        return set == 2 ? d7b : d7a;
    }
}

/// The key of case `c` of set 0 (RFC 2202 MD5), 1 (RFC 2202 SHA1) or 2
/// (RFC 4231) in `hk`; its length.
static unsigned hmac_case_key(int set, int c) {
    unsigned shortk = set == 0 ? 16 : 20, longk = set == 2 ? 131 : 80;
    switch (c) {
    case 1:
        fill(hk, shortk, 0x0b);
        return shortk;
    case 2:
        hk[0] = 'J', hk[1] = 'e', hk[2] = 'f', hk[3] = 'e';
        return 4;
    case 3:
        fill(hk, shortk, 0xaa);
        return shortk;
    case 4:
        for (unsigned i = 0; i < 25; i++)
            hk[i] = (unsigned char)(i + 1);
        return 25;
    case 5:
        fill(hk, shortk, 0x0c);
        return shortk;
    default:
        fill(hk, longk, 0xaa);
        return longk;
    }
}

static unsigned char *million;  // 1,000,000 bytes of 'a'

static void fam_kat(void) {
    if (!need("kat", 1))
        return;
    for (unsigned a = 0; a < NPLAIN; a++) {
        BH h = open_alg(hashes[a], 0);
        if (!h) {
            line("kat", "open", hashes[a], 0);
            kst("st");
            nl();
            continue;
        }
        for (unsigned i = 0; i < N(kat_in); i++) {
            line("kat", "plain", hashes[a], num(i));
            kd("len", slen(kat_in[i]));
            kdig(h, 0, 0, 0, kat_in[i], slen(kat_in[i]));
            nl();
        }
        // One million 'a', in 1000 calls of 1000 bytes.
        BH hh = 0;
        G(pCreateHash(h, &hh, 0, 0, 0, 0, 0));
        line("kat", "plain", hashes[a], "million");
        if (ok()) {
            for (unsigned k = 0; k < 1000 && ok(); k++)
                G(pHashData(hh, million + 1000 * k, 1000, 0));
            ULONG dl = get_u32(h, L"HashDigestLength");
            if (ok())
                G(pFinish(hh, hbuf, dl, 0));
            kst("st");
            if (ok())
                kv("v", hbuf, dl);
            pDestroyHash(hh);
        } else
            kst("st");
        nl();
        // "abc" split as "a" + "bc", and the 448-bit message byte by byte.
        ULONG dl = get_u32(h, L"HashDigestLength");
        ULONG n = 0;
        digest(h, 0, 0, 0, "abc", 3, ref, &n);
        hh = 0;
        G(pCreateHash(h, &hh, 0, 0, 0, 0, 0));
        if (ok()) {
            pHashData(hh, (UCHAR *)"a", 1, 0);
            pHashData(hh, (UCHAR *)"", 0, 0);
            pHashData(hh, (UCHAR *)"bc", 2, 0);
            G(pFinish(hh, hbuf, dl, 0));
            line("kat", "split", hashes[a], "abc");
            kst("st");
            kyn("same", ok() && n == dl && bytes_eq(hbuf, ref, dl));
            nl();
            pDestroyHash(hh);
        }
        const char *m = kat_in[7];
        digest(h, 0, 0, 0, m, slen(m), ref, &n);
        hh = 0;
        G(pCreateHash(h, &hh, 0, 0, 0, 0, 0));
        if (ok()) {
            for (unsigned k = 0; m[k]; k++)
                pHashData(hh, (UCHAR *)m + k, 1, 0);
            G(pFinish(hh, hbuf, dl, 0));
            line("kat", "split", hashes[a], "448-bytewise");
            kst("st");
            kyn("same", ok() && n == dl && bytes_eq(hbuf, ref, dl));
            nl();
            pDestroyHash(hh);
        }
        close_alg(h);
        // HMAC: RFC 2202 (both key sets) and RFC 4231 inputs.
        BH hm = open_alg(hashes[a], F_HMAC);
        if (!hm) {
            line("kat", "hmac-open", hashes[a], 0);
            kst("st");
            nl();
            continue;
        }
        static const char *sets[] = {"rfc2202md5", "rfc2202sha1", "rfc4231"};
        for (int s = 0; s < 3; s++) {
            for (int c = 1; c <= 7; c++) {
                unsigned kl = hmac_case_key(s, c), dlen = 0;
                const char *d = hmac_case_data(s, c, &dlen);
                line("kat", "hmac", hashes[a], sets[s]);
                out("-");
                dec(c);
                kdig(hm, hk, kl, 0, d, dlen);
                nl();
            }
        }
        close_alg(hm);
    }
    // AES-CMAC: RFC 4493 (AES-128) and SP 800-38B (AES-192, AES-256).
    BH hc = open_alg(L"AES-CMAC", 0);
    if (hc) {
        static const unsigned lens[] = {0, 16, 40, 64};
        unsigned char *keys[] = {cmac_k128, cmac_k192, cmac_k256};
        static const unsigned kls[] = {16, 24, 32};
        for (unsigned k = 0; k < 3; k++)
            for (unsigned i = 0; i < N(lens); i++) {
                line("kat", "cmac", 0, num(kls[k] * 8));
                out("-");
                dec(lens[i]);
                kdig(hc, keys[k], kls[k], 0, cmac_msg, lens[i]);
                nl();
            }
        close_alg(hc);
    } else {
        line("kat", "cmac-open", 0, 0);
        kst("st");
        nl();
    }
}

// ------------------------------------------------------------ create

/// The open-flag variant of the current create line (plain, hmac,
/// reusable, hmac-reusable), part of each line's key.
static const char *var_buffer = "buffer-plain", *var_min = "min-plain";

/// The secret a variant needs: none for a plain hash, `key16` otherwise.
static int keyed(unsigned a, ULONG oflags) {
    return a >= NPLAIN || (oflags & F_HMAC);
}

/// Create into a caller's buffer of `size` bytes at `obuf + off`; prints
/// the status, the handle's place, the bytes used, and after destroy the
/// bytes zeroed and left alone, and whether anything past the buffer moved.
static void create_buf(const char *k, BH alg, unsigned a, ULONG oflags, ULONG off, ULONG size, int nullbuf) {
    fill(obuf, sizeof obuf, 0xCC);
    unsigned char *b = nullbuf ? 0 : obuf + off;
    BH h = PAT_PTR;
    int kk = keyed(a, oflags);
    G(pCreateHash(alg, &h, b, size, kk ? key16 : 0, kk ? 16 : 0, 0));
    line("create", var_buffer, hashes[a], k);
    kd("size", size);
    kst("st");
    if (nullbuf) {
        kptr("out", h);
        if (ok() && h && h != PAT_PTR)
            pDestroyHash(h);
        nl();
        return;
    }
    kin("handle", h, b, size + 64);
    if (ok() && h != PAT_PTR && h) {
        kd("used", changed_count(b, size, 0xCC));
        // The last byte the object wrote, from the buffer's start.
        long last = -1;
        for (ULONG i = 0; i < size; i++)
            if (b[i] != 0xCC)
                last = (long)i;
        kd("last", last);
        G(pDestroyHash(h));
        kst("destroy");
        kd("zero-after", zero_count(b, size));
        kd("cc-after", (long long)(size - changed_count(b, size, 0xCC)));
        ks("beyond", written(b + size, 32, 0xCC));
    }
    nl();
}

/// The shortest caller buffer accepted at offset `off`, scanning down from
/// `start`: "min=<size>" and the status of the first size refused.
static void create_min(BH alg, unsigned a, ULONG oflags, ULONG off, ULONG start) {
    int kk = keyed(a, oflags);
    ULONG min = PAT_U32, refused_st = 0, s;
    for (s = start + 1; s-- > 0;) {
        BH h = 0;
        G(pCreateHash(alg, &h, obuf + off, s, kk ? key16 : 0, kk ? 16 : 0, 0));
        if (!ok()) {
            refused_st = ge ? ge : (ULONG)gs;
            break;
        }
        min = s;
        pDestroyHash(h);
    }
    line("create", var_min, hashes[a], num(off));
    kcb("min", min);
    kx("refused-st", refused_st);
    nl();
}

static void fam_create(void) {
    if (!need("create", 1))
        return;
    static const ULONG oflags[] = {0, F_HMAC, F_REUSABLE, F_HMAC | F_REUSABLE};
    static const char *vb[] = {"buffer-plain", "buffer-hmac", "buffer-reusable", "buffer-hmac-reusable"};
    static const char *vm[] = {"min-plain", "min-hmac", "min-reusable", "min-hmac-reusable"};
    static const char *vp[] = {"provider-plain", "provider-hmac", "provider-reusable", "provider-hmac-reusable"};
    static const char *vo[] = {"open-plain", "open-hmac", "open-reusable", "open-hmac-reusable"};
    for (unsigned a = 0; a < N(hashes); a++) {
        for (unsigned v = 0; v < N(oflags); v++) {
            var_buffer = vb[v];
            var_min = vm[v];
            BH alg = open_alg(hashes[a], oflags[v]);
            if (!alg) {
                line("create", vo[v], hashes[a], 0);
                kst("st");
                nl();
                continue;
            }
            ULONG olen = get_u32(alg, L"ObjectLength");
            int kk = keyed(a, oflags[v]);
            BH h = PAT_PTR;
            G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, 0));
            line("create", vp[v], hashes[a], 0);
            kd("objlen", olen);
            kst("st");
            kptr("out", h);
            if (ok() && h && h != PAT_PTR) {
                kyn("align16", ((ULONG_PTR)h & 15) == 0);
                kheap(h);
                G(pDestroyHash(h));
                kst("destroy");
            }
            nl();
            if (olen != PAT_U32 && olen <= 4096) {
                create_buf("exact", alg, a, oflags[v], 0, olen, 0);
                create_buf("plus64", alg, a, oflags[v], 0, olen + 64, 0);
                create_buf("short1", alg, a, oflags[v], 0, olen - 1, 0);
                create_buf("offset1", alg, a, oflags[v], 1, olen, 0);
                create_buf("offset8", alg, a, oflags[v], 8, olen, 0);
                create_buf("offset15", alg, a, oflags[v], 15, olen, 0);
                create_buf("len0", alg, a, oflags[v], 0, 0, 0);
                create_buf("null-with-len", alg, a, oflags[v], 0, olen, 1);
                create_min(alg, a, oflags[v], 0, olen);
                create_min(alg, a, oflags[v], 1, olen);
                create_min(alg, a, oflags[v], 15, olen);
            }
            close_alg(alg);
        }
    }
    // Secrets (D581 item 3): plain, HMAC, CMAC and GMAC handles.
    static const struct {
        const char *k;
        int null;
        ULONG len;
    } secrets[] = {{"null0", 1, 0},   {"empty", 0, 0},  {"len1", 0, 1},     {"len16", 0, 16},  {"len24", 0, 24},
                   {"len32", 0, 32},  {"len64", 0, 64}, {"len65", 0, 65},   {"len128", 0, 128}, {"len129", 0, 129},
                   {"len200", 0, 200}, {"null16", 1, 16}};
    static const struct {
        const WCHAR *alg;
        ULONG flags;
        const char *k;
    } sv[] = {{L"SHA256", 0, "secret-plain"},  {L"SHA256", F_HMAC, "secret-hmac"}, {L"SHA512", F_HMAC, "secret-hmac"},
              {L"MD2", F_HMAC, "secret-hmac"},  {L"AES-CMAC", 0, "secret-mac"},   {L"AES-GMAC", 0, "secret-mac"},
              {L"MD5", F_HMAC, "secret-hmac"}};
    for (unsigned v = 0; v < N(sv); v++) {
        BH alg = open_alg(sv[v].alg, sv[v].flags);
        if (!alg)
            continue;
        for (unsigned s = 0; s < N(secrets); s++) {
            line("create", sv[v].k, sv[v].alg, secrets[s].k);
            kdig(alg, secrets[s].null ? 0 : pattern, secrets[s].len, 0, "abc", 3);
            nl();
        }
        close_alg(alg);
    }
    // Flags at create, on a plain and an HMAC SHA256 handle.
    static const ULONG cf[] = {0, 1, 2, 4, 8, 0x10, F_REUSABLE, 0x40, 0x80, 0x100, 0x21, 0x80000000u};
    for (int hm = 0; hm < 2; hm++) {
        BH alg = open_alg(L"SHA256", hm ? F_HMAC : 0);
        if (!alg)
            continue;
        for (unsigned i = 0; i < N(cf); i++) {
            BH h = PAT_PTR;
            G(pCreateHash(alg, &h, 0, 0, hm ? key16 : 0, hm ? 16 : 0, cf[i]));
            line("create", hm ? "flags-hmac" : "flags-plain", L"SHA256", numx(cf[i]));
            kst("st");
            kptr("out", h);
            if (ok() && h && h != PAT_PTR) {
                kd("reusable-prop", get_u32(h, L"IsReusableHash"));
                pDestroyHash(h);
            }
            nl();
        }
        close_alg(alg);
    }
    // A reusable algorithm handle with create flags 0: is the hash reusable?
    BH ra = open_alg(L"SHA256", F_REUSABLE);
    if (ra) {
        BH h = 0;
        G(pCreateHash(ra, &h, 0, 0, 0, 0, 0));
        line("create", "reusable-handle", L"SHA256", "flags0");
        kst("st");
        if (ok()) {
            kd("reusable-prop", get_u32(h, L"IsReusableHash"));
            pHashData(h, (UCHAR *)"abc", 3, 0);
            G(pFinish(h, hbuf, 32, 0));
            kst("finish");
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            kst("data-after");
            G(pFinish(h, hbuf2, 32, 0));
            kst("finish-after");
            kyn("same", ok() && bytes_eq(hbuf, hbuf2, 32));
            pDestroyHash(h);
        }
        nl();
        close_alg(ra);
    }
    // Wrong handles.
    BH sha = open_alg(L"SHA256", 0);
    BH hh = 0;
    if (sha)
        pCreateHash(sha, &hh, 0, 0, 0, 0, 0);
    BH pbk = open_alg(L"PBKDF2", 0), aes = open_alg(L"AES", 0), rng = open_alg(L"RNG", 0);
    BH kdfkey = 0;
    if (pbk && pGenKey)
        pGenKey(pbk, &kdfkey, 0, 0, key16, 16, 0);
    static __attribute__((aligned(16))) unsigned char garbage[256];
    fill(garbage, sizeof garbage, 0);
    const struct {
        const char *k;
        BH h;
        int secret;
    } wh[] = {{"null", 0, 0},
              {"hash-handle", hh, 0},
              {"pbkdf2-alg", pbk, 0},
              {"aes-alg", aes, 0},
              {"rng-alg", rng, 0},
              {"kdf-key", kdfkey, 0},
              {"zeroed-block", (BH)garbage, 0},
              {"pseudo-sha256", (BH)(ULONG_PTR)0x41, 0},
              {"pseudo-sha256-secret", (BH)(ULONG_PTR)0x41, 1},
              {"pseudo-hmac-sha256", (BH)(ULONG_PTR)0xB1, 1},
              {"pseudo-hmac-sha256-nosecret", (BH)(ULONG_PTR)0xB1, 0},
              {"pseudo-aes-cmac", (BH)(ULONG_PTR)0x101, 1},
              {"pseudo-aes-gmac", (BH)(ULONG_PTR)0x111, 1},
              {"pseudo-hmac-md2", (BH)(ULONG_PTR)0x121, 1},
              {"pseudo-aes-cbc", (BH)(ULONG_PTR)0x1A1, 0},
              {"pseudo-pbkdf2", (BH)(ULONG_PTR)0x331, 0},
              {"pseudo-unknown", (BH)(ULONG_PTR)0x3A1, 0}};
    for (unsigned i = 0; i < N(wh); i++) {
        BH h = PAT_PTR;
        G(pCreateHash(wh[i].h, &h, 0, 0, wh[i].secret ? key16 : 0, wh[i].secret ? 16 : 0, 0));
        line("create", "handle", 0, wh[i].k);
        kst("st");
        kptr("out", h);
        if (ok() && h && h != PAT_PTR) {
            ULONG pcb = 0;
            static unsigned char pb[8];
            G(pGet(h, L"ProviderHandle", pb, 8, &pcb, 0));
            kst("prov-st");
            if (ok())
                ks("prov", ptrat(pb) == (ULONG_PTR)wh[i].h ? "same-as-alg" : ptrat(pb) ? "other" : "null");
            ULONG n = 0;
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            ULONG dl = get_u32(h, L"HashDigestLength");
            if (ok() && dl <= 128) {
                G(pFinish(h, hbuf, dl, 0));
                kst("finish");
                if (ok())
                    kv("v", hbuf, dl);
            }
            pDestroyHash(h);
        }
        nl();
    }
    if (sha) {
        G(pCreateHash(sha, 0, 0, 0, 0, 0, 0));
        line("create", "null-out", 0, 0);
        kst("st");
        nl();
    }
    if (hh)
        pDestroyHash(hh);
    if (kdfkey && pDestroyKey)
        pDestroyKey(kdfkey);
    close_alg(sha);
    close_alg(pbk);
    close_alg(aes);
    close_alg(rng);
}

// ------------------------------------------------------------ data

static void fam_data(void) {
    if (!need("data", 1))
        return;
    static const struct {
        const char *k;
        ULONG oflags, cflags;
    } vs[] = {{"plain", 0, 0}, {"hmac", F_HMAC, 0}, {"reusable", 0, F_REUSABLE}, {"hmac-reusable", F_HMAC, F_REUSABLE}};
    for (unsigned v = 0; v < N(vs); v++) {
        BH alg = open_alg(L"SHA256", vs[v].oflags);
        if (!alg)
            continue;
        int kk = vs[v].oflags & F_HMAC;
        BH h = 0;
        G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, vs[v].cflags));
        if (!ok()) {
            close_alg(alg);
            continue;
        }
        line("data", vs[v].k, 0, "cases");
        G(pHashData(h, 0, 0, 0));
        kst("null0");
        G(pHashData(h, (UCHAR *)"x", 0, 0));
        kst("buf0");
        G(pHashData(h, 0, 3, 0));
        kst("null3");
        G(pHashData(h, (UCHAR *)"abc", 3, 1));
        kst("flags1");
        G(pHashData(h, (UCHAR *)"abc", 3, 0x80000000u));
        kst("flags80000000");
        G(pHashData(h, (UCHAR *)"abc", 3, 0));
        kst("abc");
        G(pFinish(h, hbuf, 32, 0));
        kst("finish");
        if (ok())
            kv("v", hbuf, 32);
        // After a finish.
        G(pHashData(h, (UCHAR *)"abc", 3, 0));
        kst("data-after-finish");
        G(pFinish(h, hbuf2, 32, 0));
        kst("finish-after-finish");
        if (ok())
            kyn("same-as-abc", bytes_eq(hbuf, hbuf2, 32));
        G(pHashData(h, (UCHAR *)"abc", 3, 0));
        kst("data-again");
        nl();
        pDestroyHash(h);
        close_alg(alg);
    }
    // One 1 MiB call against 1024 calls of 1 KiB.
    BH alg = open_alg(L"SHA256", 0);
    if (alg) {
        ULONG n = 0;
        digest(alg, 0, 0, 0, million, 1 << 20, ref, &n);
        line("data", "large", 0, 0);
        kst("st");
        BH h = 0;
        G(pCreateHash(alg, &h, 0, 0, 0, 0, 0));
        if (ok()) {
            for (unsigned k = 0; k < 1024; k++)
                pHashData(h, million + 1024 * k, 1024, 0);
            G(pFinish(h, hbuf, 32, 0));
            kyn("same", ok() && n == 32 && bytes_eq(hbuf, ref, 32));
            pDestroyHash(h);
        }
        nl();
        // Wrong handles.
        BH dead = 0;
        pCreateHash(alg, &dead, 0, 0, 0, 0, 0);
        pDestroyHash(dead);
        line("data", "handles", 0, 0);
        G(pHashData(0, (UCHAR *)"abc", 3, 0));
        kst("null");
        G(pHashData(alg, (UCHAR *)"abc", 3, 0));
        kst("alg");
        G(pHashData((BH)(ULONG_PTR)0x41, (UCHAR *)"abc", 3, 0));
        kst("pseudo");
        BH pbk = open_alg(L"PBKDF2", 0), k = 0;
        if (pbk && pGenKey && pGenKey(pbk, &k, 0, 0, key16, 16, 0) == 0) {
            G(pHashData(k, (UCHAR *)"abc", 3, 0));
            kst("kdf-key");
            pDestroyKey(k);
        }
        close_alg(pbk);
        nl();
        close_alg(alg);
    }
}

// ------------------------------------------------------------ finish

static void fam_finish(void) {
    if (!need("finish", 1))
        return;
    static const struct {
        const WCHAR *alg;
        ULONG oflags, cflags;
        const char *k;
    } vs[] = {{L"SHA256", 0, 0, "plain"},          {L"SHA1", 0, 0, "plain"},
              {L"SHA256", 0, F_REUSABLE, "reusable"}, {L"SHA256", F_HMAC, 0, "hmac"},
              {L"AES-CMAC", 0, 0, "cmac"},          {L"MD2", 0, 0, "plain"}};
    for (unsigned v = 0; v < N(vs); v++) {
        BH alg = open_alg(vs[v].alg, vs[v].oflags);
        if (!alg)
            continue;
        int kk = (vs[v].oflags & F_HMAC) || vs[v].alg[0] == 'A';
        ULONG dl = get_u32(alg, L"HashDigestLength");
        ULONG n = 0;
        digest(alg, kk ? key16 : 0, kk ? 16 : 0, 0, "abc", 3, ref, &n);
        static const struct {
            const char *k;
            int delta;
            int nullbuf;
        } sizes[] = {{"short1", -1, 0}, {"long1", 1, 0}, {"double", 1000, 0}, {"zero", -1000, 0},
                     {"null-len", 0, 1}, {"null-zero", -1000, 1}};
        for (unsigned s = 0; s < N(sizes); s++) {
            BH h = 0;
            G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, vs[v].cflags));
            if (!ok())
                break;
            pHashData(h, (UCHAR *)"abc", 3, 0);
            ULONG cb = sizes[s].delta == 1000 ? 2 * dl : sizes[s].delta == -1000 ? 0 : dl + sizes[s].delta;
            fill(hbuf, sizeof hbuf, 0xCC);
            G(pFinish(h, sizes[s].nullbuf ? 0 : hbuf, cb, 0));
            line("finish", vs[v].k, vs[v].alg, sizes[s].k);
            kd("cb", cb);
            kst("st");
            if (!sizes[s].nullbuf)
                ks("written", written(hbuf, cb ? cb : 1, 0xCC));
            // Is the state intact after the failed (or odd) call?
            G(pFinish(h, hbuf2, dl, 0));
            kst("then-exact");
            if (ok())
                kyn("same-as-abc", n == dl && bytes_eq(hbuf2, ref, dl));
            nl();
            pDestroyHash(h);
        }
        static const ULONG ff[] = {1, 2, 0x10, 0x80000000u};
        for (unsigned f = 0; f < N(ff); f++) {
            BH h = 0;
            G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, vs[v].cflags));
            if (!ok())
                break;
            pHashData(h, (UCHAR *)"abc", 3, 0);
            G(pFinish(h, hbuf, dl, ff[f]));
            line("finish", vs[v].k, vs[v].alg, "flags");
            out("-");
            hex(ff[f]);
            kst("st");
            if (ok())
                kyn("same-as-abc", bytes_eq(hbuf, ref, dl));
            nl();
            pDestroyHash(h);
        }
        // Twice, and data after.
        BH h = 0;
        G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, vs[v].cflags));
        if (ok()) {
            pHashData(h, (UCHAR *)"abc", 3, 0);
            line("finish", vs[v].k, vs[v].alg, "twice");
            G(pFinish(h, hbuf, dl, 0));
            kst("first");
            G(pFinish(h, hbuf2, dl, 0));
            kst("second");
            if (ok()) {
                ULONG m = 0;
                static unsigned char e[128];
                digest(alg, kk ? key16 : 0, kk ? 16 : 0, 0, "", 0, e, &m);
                kyn("second-is-empty-input", m == dl && bytes_eq(hbuf2, e, dl));
            }
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            kst("data");
            G(pFinish(h, hbuf2, dl, 0));
            kst("third");
            if (ok())
                kyn("third-same-as-abc", bytes_eq(hbuf2, ref, dl));
            nl();
            pDestroyHash(h);
        }
        close_alg(alg);
    }
    line("finish", "handles", 0, 0);
    G(pFinish(0, hbuf, 32, 0));
    kst("null");
    BH alg = open_alg(L"SHA256", 0);
    G(pFinish(alg, hbuf, 32, 0));
    kst("alg");
    G(pFinish((BH)(ULONG_PTR)0x41, hbuf, 32, 0));
    kst("pseudo");
    nl();
    close_alg(alg);
}

// ------------------------------------------------------------ dup

static void fam_dup(void) {
    if (!need("dup", pDup != 0))
        return;
    static const struct {
        const WCHAR *alg;
        ULONG oflags, cflags;
        const char *k;
    } vs[] = {{L"SHA256", 0, 0, "plain"},     {L"SHA256", 0, F_REUSABLE, "reusable"}, {L"SHA256", F_HMAC, 0, "hmac"},
              {L"SHA512", F_HMAC, F_REUSABLE, "hmac-reusable"}, {L"AES-CMAC", 0, 0, "cmac"}, {L"MD4", 0, 0, "plain"}};
    for (unsigned v = 0; v < N(vs); v++) {
        BH alg = open_alg(vs[v].alg, vs[v].oflags);
        if (!alg)
            continue;
        int kk = (vs[v].oflags & F_HMAC) || vs[v].alg[0] == 'A';
        ULONG dl = get_u32(alg, L"HashDigestLength"), olen = get_u32(alg, L"ObjectLength");
        ULONG n = 0;
        digest(alg, kk ? key16 : 0, kk ? 16 : 0, 0, "abc", 3, ref, &n);
        static const struct {
            const char *k;
            ULONG off;
            int delta;
        } bufs[] = {{"provider", 0, -2000}, {"exact", 0, 0},   {"short1", 0, -1}, {"offset1", 1, 0},
                    {"len0", 0, -1000},     {"null-len", 0, 1000}};
        for (unsigned b = 0; b < N(bufs); b++) {
            BH h = 0;
            G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, vs[v].cflags));
            if (!ok())
                break;
            pHashData(h, (UCHAR *)"ab", 2, 0);
            fill(obuf2, sizeof obuf2, 0xCC);
            BH d = PAT_PTR;
            ULONG size = bufs[b].delta == -2000 || bufs[b].delta == -1000 ? 0 : bufs[b].delta == 1000 ? olen
                                                                                                       : olen + bufs[b].delta;
            UCHAR *ob = bufs[b].delta == -2000 || bufs[b].delta == 1000 ? 0 : obuf2 + bufs[b].off;
            G(pDup(h, &d, ob, size, 0));
            line("dup", vs[v].k, vs[v].alg, bufs[b].k);
            kd("size", size);
            kst("st");
            if (ob)
                kin("handle", d, ob, size + 64);
            else
                kptr("out", d);
            if (ok() && d && d != PAT_PTR) {
                if (ob)
                    kd("used", changed_count(ob, size, 0xCC));
                else
                    kheap(d);
                kd("reusable-prop", get_u32(d, L"IsReusableHash"));
                // Both continue independently.
                pHashData(h, (UCHAR *)"c", 1, 0);
                G(pFinish(h, hbuf, dl, 0));
                kst("orig-finish");
                kyn("orig-same", ok() && bytes_eq(hbuf, ref, dl));
                pDestroyHash(h);
                h = 0;
                pHashData(d, (UCHAR *)"c", 1, 0);
                G(pFinish(d, hbuf2, dl, 0));
                kst("dup-finish");
                kyn("dup-same", ok() && bytes_eq(hbuf2, ref, dl));
                G(pHashData(d, (UCHAR *)"abc", 3, 0));
                kst("dup-data-after-finish");
                G(pDestroyHash(d));
                kst("dup-destroy");
                if (ob)
                    kd("zero-after", zero_count(ob, size));
            }
            nl();
            if (h)
                pDestroyHash(h);
        }
        // After a finish; flags; NULL out.
        BH h = 0;
        G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, vs[v].cflags));
        if (ok()) {
            line("dup", vs[v].k, vs[v].alg, "cases");
            BH d = PAT_PTR;
            G(pDup(h, &d, 0, 0, 1));
            kst("flags1");
            if (ok() && d && d != PAT_PTR)
                pDestroyHash(d);
            d = PAT_PTR;
            G(pDup(h, &d, 0, 0, 0x80000000u));
            kst("flags80000000");
            if (ok() && d && d != PAT_PTR)
                pDestroyHash(d);
            G(pDup(h, 0, 0, 0, 0));
            kst("null-out");
            pFinish(h, hbuf, dl, 0);
            d = PAT_PTR;
            G(pDup(h, &d, 0, 0, 0));
            kst("after-finish");
            if (ok() && d && d != PAT_PTR) {
                G(pHashData(d, (UCHAR *)"abc", 3, 0));
                kst("after-finish-dup-data");
                G(pFinish(d, hbuf2, dl, 0));
                kst("after-finish-dup-finish");
                if (ok())
                    kyn("after-finish-dup-same-as-abc", bytes_eq(hbuf2, ref, dl));
                pDestroyHash(d);
            }
            nl();
            pDestroyHash(h);
        }
        // The shortest duplicate buffer.
        h = 0;
        G(pCreateHash(alg, &h, 0, 0, kk ? key16 : 0, kk ? 16 : 0, vs[v].cflags));
        if (ok() && olen != PAT_U32 && olen <= 4096) {
            ULONG min = PAT_U32, refused = 0;
            for (ULONG s = olen + 1; s-- > 0;) {
                BH d = 0;
                G(pDup(h, &d, obuf2, s, 0));
                if (!ok()) {
                    refused = ge ? ge : (ULONG)gs;
                    break;
                }
                min = s;
                pDestroyHash(d);
            }
            line("dup", vs[v].k, vs[v].alg, "min");
            kcb("min", min);
            kx("refused-st", refused);
            nl();
        }
        if (h)
            pDestroyHash(h);
        close_alg(alg);
    }
    line("dup", "handles", 0, 0);
    BH d = PAT_PTR;
    G(pDup(0, &d, 0, 0, 0));
    kst("null");
    BH alg = open_alg(L"SHA256", 0);
    d = PAT_PTR;
    G(pDup(alg, &d, 0, 0, 0));
    kst("alg");
    kptr("out", d);
    nl();
    close_alg(alg);
}

// ------------------------------------------------------------ destroy

static void fam_destroy(void) {
    if (!need("destroy", 1))
        return;
    BH alg = open_alg(L"SHA256", 0);
    if (!alg)
        return;
    BH h = 0;
    G(pCreateHash(alg, &h, 0, 0, 0, 0, 0));
    line("destroy", "twice", 0, 0);
    G(pDestroyHash(h));
    kst("first");
    G(pDestroyHash(h));
    kst("second");
    nl();
    ULONG olen = get_u32(alg, L"ObjectLength");
    fill(obuf, sizeof obuf, 0xCC);
    h = 0;
    G(pCreateHash(alg, &h, obuf, olen, 0, 0, 0));
    if (ok()) {
        pHashData(h, (UCHAR *)"abc", 3, 0);
        line("destroy", "buffer", 0, 0);
        kd("used", changed_count(obuf, olen, 0xCC));
        G(pDestroyHash(h));
        kst("st");
        kd("zero-after", zero_count(obuf, olen));
        kd("cc-after", (long long)(olen - changed_count(obuf, olen, 0xCC)));
        G(pHashData(h, (UCHAR *)"abc", 3, 0));
        kst("data-after");
        G(pDestroyHash(h));
        kst("again");
        nl();
    }
    line("destroy", "handles", 0, 0);
    G(pDestroyHash(0));
    kst("null");
    G(pDestroyHash(alg));
    kst("alg");
    G(pDestroyHash((BH)(ULONG_PTR)0x41));
    kst("pseudo");
    BH pbk = open_alg(L"PBKDF2", 0), k = 0;
    if (pbk && pGenKey && pGenKey(pbk, &k, 0, 0, key16, 16, 0) == 0) {
        G(pDestroyHash(k));
        kst("kdf-key");
        G(pDestroyKey(k));
        kst("kdf-key-destroykey");
    }
    close_alg(pbk);
    static __attribute__((aligned(16))) unsigned char z[256];
    G(pDestroyHash((BH)z));
    kst("zeroed-block");
    nl();
    close_alg(alg);
}

// ------------------------------------------------------------ oneshot

static void fam_oneshot(void) {
    if (!need("oneshot", pHash != 0))
        return;
    for (unsigned a = 0; a < N(hashes); a++) {
        for (int hm = 0; hm < 2; hm++) {
            BH alg = open_alg(hashes[a], hm ? F_HMAC : 0);
            if (!alg)
                continue;
            ULONG dl = get_u32(alg, L"HashDigestLength");
            int kk = keyed(a, hm ? F_HMAC : 0);
            line("oneshot", hm ? "hmac" : "plain", hashes[a], 0);
            G(pHash(alg, kk ? key16 : 0, kk ? 16 : 0, (UCHAR *)"abc", 3, hbuf, dl));
            kst("st");
            if (ok()) {
                kv("v", hbuf, dl);
                ULONG n = 0;
                digest(alg, kk ? key16 : 0, kk ? 16 : 0, 0, "abc", 3, ref, &n);
                kyn("same-as-create", n == dl && bytes_eq(hbuf, ref, dl));
            }
            G(pHash(alg, kk ? 0 : key16, kk ? 0 : 16, (UCHAR *)"abc", 3, hbuf, dl));
            kst(kk ? "nosecret" : "secret");
            if (ok())
                kv("v2", hbuf, dl);
            nl();
            close_alg(alg);
        }
    }
    BH alg = open_alg(L"SHA256", 0);
    if (alg) {
        line("oneshot", "cases", L"SHA256", 0);
        fill(hbuf, sizeof hbuf, 0xCC);
        G(pHash(alg, 0, 0, (UCHAR *)"abc", 3, hbuf, 31));
        kst("out31");
        ks("w31", written(hbuf, 31, 0xCC));
        G(pHash(alg, 0, 0, (UCHAR *)"abc", 3, hbuf, 33));
        kst("out33");
        G(pHash(alg, 0, 0, (UCHAR *)"abc", 3, hbuf, 0));
        kst("out0");
        G(pHash(alg, 0, 0, (UCHAR *)"abc", 3, 0, 32));
        kst("outnull");
        G(pHash(alg, 0, 0, 0, 0, hbuf, 32));
        kst("in-null0");
        if (ok())
            kv("v", hbuf, 32);
        G(pHash(alg, 0, 0, 0, 3, hbuf, 32));
        kst("in-null3");
        G(pHash(alg, 0, 16, (UCHAR *)"abc", 3, hbuf, 32));
        kst("secret-null16");
        nl();
        close_alg(alg);
    }
    BH ra = open_alg(L"SHA256", F_REUSABLE), aes = open_alg(L"AES", 0), pbk = open_alg(L"PBKDF2", 0);
    line("oneshot", "handles", 0, 0);
    G(pHash(ra, 0, 0, (UCHAR *)"abc", 3, hbuf, 32));
    kst("reusable");
    G(pHash(0, 0, 0, (UCHAR *)"abc", 3, hbuf, 32));
    kst("null");
    G(pHash(aes, key16, 16, (UCHAR *)"abc", 3, hbuf, 16));
    kst("aes");
    G(pHash(pbk, key16, 16, (UCHAR *)"abc", 3, hbuf, 32));
    kst("pbkdf2");
    G(pHash((BH)(ULONG_PTR)0x41, 0, 0, (UCHAR *)"abc", 3, hbuf, 32));
    kst("pseudo-sha256");
    G(pHash((BH)(ULONG_PTR)0xB1, key16, 16, (UCHAR *)"abc", 3, hbuf, 32));
    kst("pseudo-hmac-sha256");
    if (ok())
        kv("v", hbuf, 32);
    G(pHash((BH)(ULONG_PTR)0x101, key16, 16, (UCHAR *)"abc", 3, hbuf, 16));
    kst("pseudo-aes-cmac");
    G(pHash((BH)(ULONG_PTR)0x111, key16, 16, (UCHAR *)"abc", 3, hbuf, 16));
    kst("pseudo-aes-gmac");
    if (ok())
        kv("v", hbuf, 16);
    nl();
    close_alg(ra);
    close_alg(aes);
    close_alg(pbk);
}

// ------------------------------------------------------------ hprops

enum { T_DW, T_STR, T_HANDLE, T_TRIPLE, T_DWLIST, T_BLOB, T_MULTI };

static const struct {
    const WCHAR *name;
    int type;
} props[] = {
    {L"ObjectLength", T_DW},       {L"AlgorithmName", T_STR},      {L"ProviderHandle", T_HANDLE},
    {L"BlockLength", T_DW},        {L"HashDigestLength", T_DW},    {L"HashBlockLength", T_DW},
    {L"KeyLengths", T_TRIPLE},     {L"KeyLength", T_DW},           {L"KeyObjectLength", T_DW},
    {L"KeyStrength", T_DW},        {L"BlockSizeList", T_DWLIST},   {L"ChainingMode", T_STR},
    {L"AuthTagLength", T_TRIPLE},  {L"EffectiveKeyLength", T_DW},  {L"MessageBlockLength", T_DW},
    {L"MultiObjectLength", T_MULTI}, {L"IsKeyedHash", T_DW},       {L"IsReusableHash", T_DW},
    {L"PrimitiveType", T_DW},      {L"HashOIDList", T_BLOB},       {L"IV", T_BLOB},
    {L"HkdfHashAlgorithm", T_STR}, {L"HkdfSaltAndFinalize", T_BLOB}, {L"HkdfPrkAndFinalize", T_BLOB},
    {L"PaddingSchemes", T_DW},     {L"SignatureLength", T_DW},     {L"PublicKeyLength", T_DW},
};

static __attribute__((aligned(16))) unsigned char pbuf[4096];

/// The value of a property in `pbuf[0..cb]`, decoded by its type; a handle
/// compares with `self` (the object) and `alg` (its algorithm handle).
static void put_value(int type, ULONG cb, BH self, BH alg) {
    out(" v=");
    switch (type) {
    case T_DW:
        if (cb == 4) {
            dec(u32at(pbuf));
            return;
        }
        break;
    case T_STR:
        if (cb % 2 == 0) {
            unsigned z = 0;
            while (z < cb / 2 && ((const WCHAR *)pbuf)[z])
                z++;
            put_name((const WCHAR *)pbuf, z);
            out(z < cb / 2 ? " nul=" : " nul=none");
            if (z < cb / 2)
                dec(z);
            return;
        }
        break;
    case T_HANDLE:
        if (cb == 8) {
            ULONG_PTR v = ptrat(pbuf);
            out(v == 0 ? "null" : v == (ULONG_PTR)alg ? "same-as-alg" : v == (ULONG_PTR)self ? "same-as-self" : "other");
            return;
        }
        break;
    case T_TRIPLE:
        if (cb == 12) {
            dec(u32at(pbuf));
            out(",");
            dec(u32at(pbuf + 4));
            out(",");
            dec(u32at(pbuf + 8));
            return;
        }
        break;
    case T_MULTI:
        if (cb == 8) {
            dec(u32at(pbuf));
            out(",");
            dec(u32at(pbuf + 4));
            return;
        }
        break;
    default:
        break;
    }
    put_bytes(pbuf, cb);
}

/// One property: the size query, the exact buffer, one byte short, 16
/// bytes larger, and the value; refusals print their status only.
static void prop_line(const char *fam, const char *tag, unsigned pi, BH h, BH alg) {
    ULONG qcb = PAT_U32;
    G(pGet(h, props[pi].name, 0, 0, &qcb, 0));
    line(fam, tag, props[pi].name, 0);
    kst("q");
    out(":");
    if (qcb == PAT_U32)
        out("untouched");
    else
        dec(qcb);
    if (ok() && qcb != PAT_U32 && qcb <= sizeof pbuf - 32) {
        fill(pbuf, sizeof pbuf, 0xCC);
        ULONG xcb = PAT_U32;
        G(pGet(h, props[pi].name, pbuf, qcb, &xcb, 0));
        int xok = ok();
        kst("x");
        out(":");
        if (xcb == PAT_U32)
            out("untouched");
        else
            dec(xcb);
        static unsigned char keep[4096];
        for (ULONG i = 0; i < qcb; i++)
            keep[i] = pbuf[i];
        if (qcb > 0) {
            fill(pbuf, sizeof pbuf, 0xCC);
            ULONG scb = PAT_U32;
            G(pGet(h, props[pi].name, pbuf, qcb - 1, &scb, 0));
            kst("s");
            out(":");
            if (scb == PAT_U32)
                out("untouched");
            else
                dec(scb);
            out(":");
            out(written(pbuf, qcb - 1, 0xCC));
        }
        fill(pbuf, sizeof pbuf, 0xCC);
        ULONG bcb = PAT_U32;
        G(pGet(h, props[pi].name, pbuf, qcb + 16, &bcb, 0));
        kst("b");
        out(":");
        if (bcb == PAT_U32)
            out("untouched");
        else
            dec(bcb);
        if (ok())
            ks("b-past", written(pbuf + qcb, 16, 0xCC));
        for (ULONG i = 0; i < qcb; i++)
            pbuf[i] = keep[i];
        if (xok && xcb != PAT_U32 && xcb <= qcb)
            put_value(props[pi].type, xcb, h, alg);
    }
    nl();
}

/// Every property of `h` under family `fam` (hprops, or x3props for the
/// SHA-3 family's handles).
static void props_all_f(const char *fam, const char *tag, BH h, BH alg) {
    for (unsigned p = 0; p < N(props); p++)
        prop_line(fam, tag, p, h, alg);
    // Negative cases.
    ULONG cb = PAT_U32;
    line(fam, tag, 0, "neg");
    G(pGet(h, L"HashDigestLength", pbuf, 4, &cb, 1));
    kst("flags1");
    G(pGet(h, L"HashDigestLength", pbuf, 4, 0, 0));
    kst("null-cb");
    G(pGet(h, 0, pbuf, 4, &cb, 0));
    kst("null-name");
    G(pGet(h, L"hashdigestlength", pbuf, 4, &cb, 0));
    kst("lowercase");
    G(pGet(h, L"NoSuchProperty", pbuf, 4, &cb, 0));
    kst("unknown");
    nl();
    static unsigned char v16[16] = {16, 0, 0, 0};
    static const WCHAR *sets[] = {L"ChainingMode", L"ObjectLength", L"HashDigestLength", L"AlgorithmName",
                                  L"IsReusableHash", L"NoSuchProperty", L"MessageBlockLength"};
    line(fam, tag, 0, "set");
    for (unsigned i = 0; i < N(sets); i++) {
        G(pSet(h, sets[i], v16, 4, 0));
        out(" ");
        put_name(sets[i], wlen(sets[i]));
        out("=");
        if (ge) {
            out("exc:");
            hex(ge);
        } else
            hex((ULONG)gs);
    }
    G(pSet(h, L"ChainingMode", (UCHAR *)L"ChainingModeECB", wbytes(L"ChainingModeECB"), 0));
    kst("ChainingModeECB");
    nl();
}

static void props_all(const char *tag, BH h, BH alg) {
    props_all_f("hprops", tag, h, alg);
}

static void fam_hprops(void) {
    if (!need("hprops", 1))
        return;
    static const struct {
        const char *tag;
        const WCHAR *alg;
        ULONG oflags, cflags;
        int buffer;
    } vs[] = {{"sha256", L"SHA256", 0, 0, 0},         {"sha256-buffer", L"SHA256", 0, 0, 1},
              {"sha256-hmac", L"SHA256", F_HMAC, 0, 0}, {"sha256-reusable", L"SHA256", 0, F_REUSABLE, 0},
              {"sha512-hmac", L"SHA512", F_HMAC, 0, 0}, {"md2", L"MD2", 0, 0, 0},
              {"md4-hmac", L"MD4", F_HMAC, 0, 0},       {"aes-cmac", L"AES-CMAC", 0, 0, 0},
              {"aes-gmac", L"AES-GMAC", 0, 0, 0}};
    for (unsigned v = 0; v < N(vs); v++) {
        BH alg = open_alg(vs[v].alg, vs[v].oflags);
        if (!alg)
            continue;
        int kk = (vs[v].oflags & F_HMAC) || vs[v].alg[0] == 'A';
        ULONG olen = get_u32(alg, L"ObjectLength");
        BH h = 0;
        G(pCreateHash(alg, &h, vs[v].buffer ? obuf : 0, vs[v].buffer ? olen : 0, kk ? key16 : 0, kk ? 16 : 0,
                      vs[v].cflags));
        if (!ok()) {
            line("hprops", vs[v].tag, 0, "create");
            kst("st");
            nl();
            close_alg(alg);
            continue;
        }
        props_all(vs[v].tag, h, alg);
        pDestroyHash(h);
        close_alg(alg);
    }
    // A hash made from a pseudo-handle, and a duplicate.
    BH h = 0;
    G(pCreateHash((BH)(ULONG_PTR)0x41, &h, 0, 0, 0, 0, 0));
    if (ok()) {
        props_all("pseudo-sha256", h, (BH)(ULONG_PTR)0x41);
        pDestroyHash(h);
    }
    BH alg = open_alg(L"SHA1", 0);
    h = 0;
    if (alg && pDup && pCreateHash(alg, &h, 0, 0, 0, 0, 0) == 0) {
        BH d = 0;
        if (pDup(h, &d, 0, 0, 0) == 0) {
            props_all("sha1-dup", d, alg);
            pDestroyHash(d);
        }
        pDestroyHash(h);
    }
    close_alg(alg);
}

// ------------------------------------------------------------ gmac

/// A GMAC through a fresh object: key, IV (NULL for none), AAD.
static void gmac_run(const char *k, BH alg, const unsigned char *key, ULONG kl, const unsigned char *iv, ULONG ivl,
                     int iv_after_data) {
    BH h = 0;
    G(pCreateHash(alg, &h, 0, 0, (UCHAR *)key, kl, 0));
    line("gmac", k, 0, 0);
    kd("keylen", kl);
    kst("create");
    if (ok()) {
        if (iv && !iv_after_data) {
            G(pSet(h, L"IV", (UCHAR *)iv, ivl, 0));
            kst("setiv");
        }
        G(pHashData(h, gmac_aad, 16, 0));
        kst("data");
        if (iv && iv_after_data) {
            G(pSet(h, L"IV", (UCHAR *)iv, ivl, 0));
            kst("setiv-after-data");
        }
        fill(hbuf, 16, 0xCC);
        G(pFinish(h, hbuf, 16, 0));
        kst("finish");
        if (ok())
            kv("v", hbuf, 16);
        pDestroyHash(h);
    }
    nl();
}

static void fam_gmac(void) {
    if (!need("gmac", 1))
        return;
    BH alg = open_alg(L"AES-GMAC", 0);
    if (!alg) {
        line("gmac", "open", 0, 0);
        kst("st");
        nl();
        return;
    }
    // The documented nonce property, read and set on the hash handle.
    BH h = 0;
    G(pCreateHash(alg, &h, 0, 0, gmac_k, 16, 0));
    if (ok()) {
        line("gmac", "iv-prop", 0, 0);
        ULONG cb = PAT_U32;
        G(pGet(h, L"IV", 0, 0, &cb, 0));
        kst("get-q");
        kcb("cb", cb);
        static const ULONG lens[] = {12, 16, 8, 0, 1, 13, 32, 64};
        for (unsigned i = 0; i < N(lens); i++) {
            G(pSet(h, L"IV", pattern, lens[i], 0));
            out(" set");
            dec(lens[i]);
            out("=");
            if (ge) {
                out("exc:");
                hex(ge);
            } else
                hex((ULONG)gs);
        }
        G(pSet(h, L"IV", 0, 12, 0));
        kst("set-null12");
        G(pSet(h, L"IV", gmac_iv, 12, 1));
        kst("set-flags1");
        cb = PAT_U32;
        fill(pbuf, 64, 0xCC);
        G(pGet(h, L"IV", pbuf, 64, &cb, 0));
        kst("get-after");
        kcb("cb-after", cb);
        nl();
        pDestroyHash(h);
    }
    // The CAVP record, with and without the nonce, and the GCM specification's
    // test case 1 (K = 0, IV = 0, nothing authenticated).
    gmac_run("cavp", alg, gmac_k, 16, gmac_iv, 12, 0);
    gmac_run("no-iv", alg, gmac_k, 16, 0, 0, 0);
    gmac_run("iv-after-data", alg, gmac_k, 16, gmac_iv, 12, 1);
    gmac_run("iv16", alg, gmac_k, 16, pattern, 16, 0);
    gmac_run("iv8", alg, gmac_k, 16, pattern, 8, 0);
    gmac_run("iv1", alg, gmac_k, 16, pattern, 1, 0);
    gmac_run("iv0", alg, gmac_k, 16, pattern, 0, 0);
    gmac_run("key24", alg, cmac_k192, 24, gmac_iv, 12, 0);
    gmac_run("key32", alg, cmac_k256, 32, gmac_iv, 12, 0);
    static const ULONG badk[] = {0, 1, 15, 17, 33, 64};
    static const char *badn[] = {"badkey0", "badkey1", "badkey15", "badkey17", "badkey33", "badkey64"};
    for (unsigned i = 0; i < N(badk); i++)
        gmac_run(badn[i], alg, pattern, badk[i], gmac_iv, 12, 0);
    h = 0;
    G(pCreateHash(alg, &h, 0, 0, zero32, 16, 0));
    line("gmac", "spec-tc1", 0, 0);
    kst("create");
    if (ok()) {
        G(pSet(h, L"IV", zero32, 12, 0));
        kst("setiv");
        G(pFinish(h, hbuf, 16, 0));
        kst("finish");
        if (ok())
            kv("v", hbuf, 16);
        pDestroyHash(h);
    }
    nl();
    // Reusable: is the nonce kept after a finish?
    h = 0;
    G(pCreateHash(alg, &h, 0, 0, gmac_k, 16, F_REUSABLE));
    line("gmac", "reusable", 0, 0);
    kst("create");
    if (ok()) {
        G(pSet(h, L"IV", gmac_iv, 12, 0));
        kst("setiv");
        pHashData(h, gmac_aad, 16, 0);
        G(pFinish(h, hbuf, 16, 0));
        kst("finish1");
        G(pHashData(h, gmac_aad, 16, 0));
        kst("data2");
        G(pFinish(h, hbuf2, 16, 0));
        kst("finish2-no-iv");
        if (ok())
            kyn("same", bytes_eq(hbuf, hbuf2, 16));
        G(pSet(h, L"IV", gmac_iv, 12, 0));
        kst("setiv3");
        pHashData(h, gmac_aad, 16, 0);
        G(pFinish(h, hbuf2, 16, 0));
        kst("finish3");
        if (ok())
            kyn("same3", bytes_eq(hbuf, hbuf2, 16));
        pDestroyHash(h);
    }
    nl();
    // The nonce on the algorithm handle, a duplicate, and split data.
    line("gmac", "alg-iv", 0, 0);
    G(pSet(alg, L"IV", gmac_iv, 12, 0));
    kst("set");
    nl();
    h = 0;
    if (pDup && pCreateHash(alg, &h, 0, 0, gmac_k, 16, 0) == 0) {
        pSet(h, L"IV", gmac_iv, 12, 0);
        pHashData(h, gmac_aad, 5, 0);
        BH d = 0;
        G(pDup(h, &d, 0, 0, 0));
        line("gmac", "dup", 0, 0);
        kst("st");
        if (ok()) {
            pHashData(d, gmac_aad + 5, 11, 0);
            G(pFinish(d, hbuf, 16, 0));
            kst("finish");
            if (ok())
                kv("v", hbuf, 16);
            pDestroyHash(d);
        }
        nl();
        pDestroyHash(h);
    }
    if (pHash) {
        line("gmac", "oneshot", 0, 0);
        G(pHash(alg, gmac_k, 16, gmac_aad, 16, hbuf, 16));
        kst("st");
        if (ok())
            kv("v", hbuf, 16);
        nl();
    }
    close_alg(alg);
    BH r = open_alg(L"AES-GMAC", F_REUSABLE);
    line("gmac", "open-reusable", 0, 0);
    kst("st");
    nl();
    close_alg(r);
}

// ------------------------------------------------------------ cmac

static void fam_cmac(void) {
    if (!need("cmac", 1))
        return;
    static const ULONG of[] = {0, F_HMAC};
    for (unsigned v = 0; v < N(of); v++) {
        BH alg = open_alg(L"AES-CMAC", of[v]);
        if (!alg)
            continue;
        static const ULONG kls[] = {0, 1, 8, 15, 16, 17, 23, 24, 25, 31, 32, 33, 64};
        for (unsigned i = 0; i < N(kls); i++) {
            line("cmac", v ? "key-hmacflag" : "key", 0, num(kls[i]));
            kdig(alg, cmac_k256, kls[i], 0, cmac_msg, 40);
            nl();
        }
        line("cmac", v ? "key-null16-hmacflag" : "key-null16", 0, 0);
        kdig(alg, 0, 16, 0, cmac_msg, 40);
        nl();
        // RFC 4493's 64-byte message split 1 + 15 + 17 + 31.
        BH h = 0;
        G(pCreateHash(alg, &h, 0, 0, cmac_k128, 16, F_REUSABLE));
        line("cmac", v ? "split-reusable-hmacflag" : "split-reusable", 0, 0);
        kst("create");
        if (ok()) {
            pHashData(h, cmac_msg, 1, 0);
            pHashData(h, cmac_msg + 1, 15, 0);
            pHashData(h, cmac_msg + 16, 17, 0);
            pHashData(h, cmac_msg + 33, 31, 0);
            G(pFinish(h, hbuf, 16, 0));
            kst("finish");
            if (ok())
                kv("v", hbuf, 16);
            G(pFinish(h, hbuf, 16, 0));
            kst("finish-empty");
            if (ok())
                kv("v-empty", hbuf, 16);
            pDestroyHash(h);
        }
        nl();
        close_alg(alg);
    }
}

// ------------------------------------------------------------ multi

static __attribute__((aligned(16))) unsigned char mbuf[65536 + 64];
static MOP_ ops[64];
static unsigned char mout[16][64];

static void kops(const char *k, BH h, unsigned n, ULONG cb) {
    G(pProcessMulti(h, 1, ops, cb == PAT_U32 ? n * (ULONG)sizeof(MOP_) : cb, 0));
    kst(k);
}

static void op(unsigned i, ULONG iHash, ULONG kind, void *b, ULONG cb) {
    ops[i].iHash = iHash;
    ops[i].hashOperation = kind;
    ops[i].pbBuffer = b;
    ops[i].cbBuffer = cb;
}

// ProcessMultiOperations' error cases on a 4-element SHA256 multi-hash `h`;
// `late` runs only the out-of-range hash indexes (family multi-late).
static void multi_bad(BH h, const unsigned char *e, int late) {
    // Error cases. Each is followed by finishing element 0, to see whether
    // operations before the bad one were applied ("e0=abc", "empty" or
    // "other").
    static const struct {
        const char *k;
        ULONG iHash, kind, cb;
        int nullbuf;
    } bad[] = {{"ihash4", 4, 1, 3, 0},       {"ihash-ffffffff", 0xFFFFFFFFu, 1, 3, 0}, {"kind0", 1, 0, 3, 0},
               {"kind3", 1, 3, 3, 0},        {"finish31", 1, 2, 31, 0},             {"finish33", 1, 2, 33, 0},
               {"finish0", 1, 2, 0, 0},      {"finish-null", 1, 2, 32, 1},          {"data-null3", 1, 1, 3, 1},
               {"data-null0", 1, 1, 0, 1}};
    for (unsigned b = 0; b < N(bad); b++) {
        // An index past the object's 4 elements ends the process on build
        // 20348 (native run r1, 0xC0000409), so those run in the last
        // family, multi-late, after hazard.
        if ((bad[b].iHash >= 4) != late)
            continue;
        op(0, 0, 1, (UCHAR *)"abc", 3);
        op(1, bad[b].iHash, bad[b].kind, bad[b].nullbuf ? 0 : (bad[b].kind == 2 ? mout[5] : (UCHAR *)"abc"),
           bad[b].cb);
        op(2, 2, 1, (UCHAR *)"abc", 3);
        line("multi", "process-bad", 0, bad[b].k);
        kops("st", h, 3, PAT_U32);
        op(0, 0, 2, mout[0], 32);
        op(1, 2, 2, mout[2], 32);
        op(2, 1, 2, mout[1], 32);
        G(pProcessMulti(h, 1, ops, 3 * sizeof(MOP_), 0));
        kst("then-finish");
        if (ok()) {
            ks("e0", bytes_eq(mout[0], ref, 32) ? "abc" : bytes_eq(mout[0], e, 32) ? "empty" : "other");
            ks("e2", bytes_eq(mout[2], ref, 32) ? "abc" : bytes_eq(mout[2], e, 32) ? "empty" : "other");
        }
        nl();
    }
}

static void fam_multi(void) {
    if (!need("multi", pCreateMulti && pProcessMulti))
        return;
    line("multi", "struct", 0, 0);
    kd("size", sizeof(MOP_));
    nl();
    // Which algorithms and open flags.
    static const ULONG of[] = {0, F_MULTI, F_HMAC | F_MULTI, F_HMAC, F_REUSABLE | F_MULTI};
    for (unsigned a = 0; a < N(hashes); a++) {
        for (unsigned v = 0; v < N(of); v++) {
            BH alg = open_alg(hashes[a], of[v]);
            line("multi", "alg", hashes[a], numx(of[v]));
            kst("open");
            if (alg) {
                ULONG cb = 0;
                G(pGet(alg, L"MultiObjectLength", pbuf, 8, &cb, 0));
                kst("mol-st");
                ULONG per = ok() ? u32at(pbuf) : 0, el = ok() ? u32at(pbuf + 4) : 0;
                if (ok()) {
                    kd("per-object", per);
                    kd("per-element", el);
                }
                int kk = keyed(a, of[v]);
                BH h = PAT_PTR;
                G(pCreateMulti(alg, &h, 4, 0, 0, kk ? key16 : 0, kk ? 16 : 0, 0));
                kst("provider");
                if (ok() && h && h != PAT_PTR) {
                    kheap(h);
                    for (unsigned i = 0; i < 4; i++)
                        op(i, i, 1, (UCHAR *)"abc", 3);
                    ULONG dl = get_u32(alg, L"HashDigestLength");
                    for (unsigned i = 0; i < 4; i++)
                        op(4 + i, i, 2, mout[i], dl);
                    kops("process", h, 8, PAT_U32);
                    if (ok()) {
                        kv("v0", mout[0], dl);
                        kyn("all-same", bytes_eq(mout[0], mout[1], dl) && bytes_eq(mout[0], mout[3], dl));
                    }
                    G(pDestroyHash(h));
                    kst("destroy");
                }
                if (per && per + 4 * el <= 65536) {
                    ULONG size = per + 4 * el;
                    fill(mbuf, size + 64, 0xCC);
                    h = PAT_PTR;
                    G(pCreateMulti(alg, &h, 4, mbuf, size, kk ? key16 : 0, kk ? 16 : 0, 0));
                    kst("buffer");
                    kin("handle", h, mbuf, size + 64);
                    if (ok() && h && h != PAT_PTR) {
                        kd("used", changed_count(mbuf, size, 0xCC));
                        G(pDestroyHash(h));
                        kst("destroy");
                        kd("zero-after", zero_count(mbuf, size));
                        ks("beyond", written(mbuf + size, 32, 0xCC));
                    }
                }
                close_alg(alg);
            }
            nl();
        }
    }
    // Sizes, counts and flags on SHA256 with BCRYPT_MULTI_FLAG.
    BH alg = open_alg(L"SHA256", F_MULTI);
    if (!alg)
        return;
    ULONG cb = 0;
    pGet(alg, L"MultiObjectLength", pbuf, 8, &cb, 0);
    ULONG per = u32at(pbuf), el = u32at(pbuf + 4);
    static const ULONG counts[] = {0, 1, 2, 8, 100, 0x10000000u, 0xFFFFFFFFu};
    for (unsigned i = 0; i < N(counts); i++) {
        BH h = PAT_PTR;
        G(pCreateMulti(alg, &h, counts[i], 0, 0, 0, 0, 0));
        line("multi", "count", 0, numx(counts[i]));
        kst("st");
        kptr("out", h);
        if (ok() && h && h != PAT_PTR)
            pDestroyHash(h);
        nl();
    }
    static const struct {
        const char *k;
        ULONG off;
        int delta;
    } bufs[] = {{"exact", 0, 0}, {"short1", 0, -1}, {"plus64", 0, 64}, {"offset1", 1, 0}, {"len0", 0, -100000}};
    for (unsigned b = 0; b < N(bufs); b++) {
        ULONG size = bufs[b].delta == -100000 ? 0 : (ULONG)((long)(per + 4 * el) + bufs[b].delta);
        BH h = PAT_PTR;
        fill(mbuf, sizeof mbuf, 0xCC);
        G(pCreateMulti(alg, &h, 4, mbuf + bufs[b].off, size, 0, 0, 0));
        line("multi", "buffer", 0, bufs[b].k);
        kd("size", size);
        kst("st");
        kin("handle", h, mbuf + bufs[b].off, size + 64);
        if (ok() && h && h != PAT_PTR) {
            kd("used", changed_count(mbuf + bufs[b].off, size, 0xCC));
            pDestroyHash(h);
        }
        nl();
    }
    {
        BH h = PAT_PTR;
        G(pCreateMulti(alg, &h, 4, 0, per + 4 * el, 0, 0, 0));
        line("multi", "buffer", 0, "null-with-len");
        kst("st");
        kptr("out", h);
        nl();
        // The shortest buffer for 4 elements.
        ULONG min = PAT_U32, refused = 0;
        for (ULONG s = per + 4 * el + 1; s-- > 0;) {
            BH m = 0;
            G(pCreateMulti(alg, &m, 4, mbuf, s, 0, 0, 0));
            if (!ok()) {
                refused = ge ? ge : (ULONG)gs;
                break;
            }
            min = s;
            pDestroyHash(m);
        }
        line("multi", "min4", 0, 0);
        kcb("min", min);
        kx("refused-st", refused);
        nl();
    }
    static const ULONG cf[] = {F_REUSABLE, 1, 8, 0x80000000u};
    for (unsigned i = 0; i < N(cf); i++) {
        BH h = PAT_PTR;
        G(pCreateMulti(alg, &h, 2, 0, 0, 0, 0, cf[i]));
        line("multi", "flags", 0, numx(cf[i]));
        kst("st");
        if (ok() && h && h != PAT_PTR)
            pDestroyHash(h);
        nl();
    }
    {
        BH h = PAT_PTR;
        G(pCreateMulti(alg, &h, 2, 0, 0, key16, 16, 0));
        line("multi", "secret-on-plain", 0, 0);
        kst("st");
        if (ok() && h && h != PAT_PTR)
            pDestroyHash(h);
        nl();
        G(pCreateMulti(alg, 0, 2, 0, 0, 0, 0, 0));
        line("multi", "null-out", 0, 0);
        kst("st");
        nl();
    }
    // ProcessMultiOperations on 4 elements.
    BH h = 0;
    G(pCreateMulti(alg, &h, 4, 0, 0, 0, 0, 0));
    if (!ok()) {
        close_alg(alg);
        return;
    }
    ULONG n = 0;
    BH plain = open_alg(L"SHA256", 0);
    digest(plain, 0, 0, 0, "abc", 3, ref, &n);
    static unsigned char e[32];
    digest(plain, 0, 0, 0, "", 0, e, &n);
    close_alg(plain);
    // Interleaved: 0 gets "a", 1 gets "abc", 0 gets "bc"; finish both.
    op(0, 0, 1, (UCHAR *)"a", 1);
    op(1, 1, 1, (UCHAR *)"abc", 3);
    op(2, 0, 1, (UCHAR *)"bc", 2);
    op(3, 0, 2, mout[0], 32);
    op(4, 1, 2, mout[1], 32);
    op(5, 2, 2, mout[2], 32);
    line("multi", "process", 0, "interleaved");
    kops("st", h, 6, PAT_U32);
    if (ok()) {
        kyn("e0-abc", bytes_eq(mout[0], ref, 32));
        kyn("e1-abc", bytes_eq(mout[1], ref, 32));
        kyn("e2-empty", bytes_eq(mout[2], e, 32));
    }
    nl();
    multi_bad(h, e, 0);
    op(0, 0, 1, (UCHAR *)"abc", 3);
    op(1, 0, 2, mout[0], 32);
    line("multi", "process-args", 0, 0);
    G(pProcessMulti(h, 0, ops, 2 * sizeof(MOP_), 0));
    kst("type0");
    G(pProcessMulti(h, 2, ops, 2 * sizeof(MOP_), 0));
    kst("type2");
    G(pProcessMulti(h, 1, ops, 0, 0));
    kst("cb0");
    G(pProcessMulti(h, 1, 0, 0, 0));
    kst("null0");
    G(pProcessMulti(h, 1, 0, sizeof(MOP_), 0));
    kst("null24");
    G(pProcessMulti(h, 1, ops, sizeof(MOP_) - 1, 0));
    kst("cb23");
    G(pProcessMulti(h, 1, ops, sizeof(MOP_) + 1, 0));
    kst("cb25");
    G(pProcessMulti(h, 1, ops, 2 * sizeof(MOP_) - 8, 0));
    kst("cb40");
    G(pProcessMulti(h, 1, ops, 2 * sizeof(MOP_), 1));
    kst("flags1");
    G(pProcessMulti(h, 1, ops, 2 * sizeof(MOP_), 0));
    kst("good");
    if (ok())
        kyn("e0-abc", bytes_eq(mout[0], ref, 32));
    nl();
    line("multi", "other-calls", 0, 0);
    G(pHashData(h, (UCHAR *)"abc", 3, 0));
    kst("hashdata");
    G(pFinish(h, hbuf, 32, 0));
    kst("finish");
    if (pDup) {
        BH d = PAT_PTR;
        G(pDup(h, &d, 0, 0, 0));
        kst("dup");
        if (ok() && d && d != PAT_PTR)
            pDestroyHash(d);
    }
    G(pGet(h, L"HashDigestLength", pbuf, 4, &cb, 0));
    kst("prop-digest");
    G(pGet(h, L"MultiObjectLength", pbuf, 8, &cb, 0));
    kst("prop-mol");
    if (pCapi) {
        G(pCapi(h, 0, hbuf, 16, 0));
        kst("capi");
    }
    nl();
    pDestroyHash(h);
    // ProcessMultiOperations on a single hash, an algorithm and NULL.
    BH single = 0;
    pCreateHash(alg, &single, 0, 0, 0, 0, 0);
    op(0, 0, 1, (UCHAR *)"abc", 3);
    line("multi", "process-handles", 0, 0);
    kops("single", single, 1, PAT_U32);
    kops("alg", alg, 1, PAT_U32);
    kops("null", 0, 1, PAT_U32);
    nl();
    if (single)
        pDestroyHash(single);
    close_alg(alg);
    // HMAC-SHA256 with RFC 4231 case 2, and AES-CMAC with RFC 4493.
    static const struct {
        const WCHAR *alg;
        ULONG flags;
        const char *k;
    } km[] = {{L"SHA256", F_HMAC | F_MULTI, "hmac-sha256"}, {L"SHA512", F_HMAC | F_MULTI, "hmac-sha512"},
              {L"AES-CMAC", F_MULTI, "aes-cmac"}};
    for (unsigned i = 0; i < N(km); i++) {
        BH a = open_alg(km[i].alg, km[i].flags);
        if (!a)
            continue;
        int cm = km[i].alg[0] == 'A';
        unsigned kl = cm ? 16 : hmac_case_key(2, 2);
        const unsigned char *key = cm ? cmac_k128 : hk;
        const char *msg = cm ? (const char *)cmac_msg : "what do ya want for nothing?";
        ULONG ml = cm ? 64 : 28;
        ULONG dl = get_u32(a, L"HashDigestLength");
        h = 0;
        G(pCreateMulti(a, &h, 3, 0, 0, (UCHAR *)key, kl, 0));
        line("multi", "keyed", 0, km[i].k);
        kst("create");
        if (ok()) {
            op(0, 0, 1, (UCHAR *)msg, ml);
            op(1, 1, 1, (UCHAR *)msg, 7);
            op(2, 1, 1, (UCHAR *)msg + 7, ml - 7);
            op(3, 0, 2, mout[0], dl);
            op(4, 1, 2, mout[1], dl);
            op(5, 2, 2, mout[2], dl);
            kops("process", h, 6, PAT_U32);
            if (ok()) {
                kv("v0", mout[0], dl);
                kyn("e1-same", bytes_eq(mout[0], mout[1], dl));
                kv("v2-empty", mout[2], dl);
            }
            pDestroyHash(h);
        }
        nl();
        close_alg(a);
    }
}

// ------------------------------------------------------------ pbkdf2

static void pbk(const char *k, BH prf, const void *pw, ULONG pwl, const void *salt, ULONG sl, ULONGLONG it, ULONG dk,
                ULONG flags) {
    fill(pbuf, sizeof pbuf, 0xCC);
    G(pPbkdf2(prf, (UCHAR *)pw, pwl, (UCHAR *)salt, sl, it, dk == PAT_U32 ? 0 : pbuf, dk == PAT_U32 ? 32 : dk, flags));
    line("pbkdf2", k, 0, 0);
    kd("iter", (long long)it);
    kd("dk", dk == PAT_U32 ? -1 : (long long)dk);
    kst("st");
    if (ok() && dk != PAT_U32 && dk <= 128)
        kv("v", pbuf, dk);
    else if (ok() && dk != PAT_U32)
        ks("v", "long");
    if (dk != PAT_U32 && dk < 64)
        ks("beyond", written(pbuf + dk, 16, 0xCC));
    nl();
}

static void fam_pbkdf2(void) {
    if (!need("pbkdf2", pPbkdf2 != 0))
        return;
    BH s1 = open_alg(L"SHA1", F_HMAC);
    if (s1) {
        // RFC 6070.
        pbk("rfc6070-1", s1, "password", 8, "salt", 4, 1, 20, 0);
        pbk("rfc6070-2", s1, "password", 8, "salt", 4, 2, 20, 0);
        pbk("rfc6070-4096", s1, "password", 8, "salt", 4, 4096, 20, 0);
        pbk("rfc6070-long", s1, "passwordPASSWORDpassword", 24, "saltSALTsaltSALTsaltSALTsaltSALTsalt", 36, 4096, 25,
            0);
        pbk("rfc6070-nul", s1, "pass\0word", 9, "sa\0lt", 5, 4096, 16, 0);
        // Edges.
        pbk("iter0", s1, "password", 8, "salt", 4, 0, 20, 0);
        pbk("iter100000", s1, "password", 8, "salt", 4, 100000, 20, 0);
        // Counts above 2^32 - 1 are not tried: a run could exceed the
        // family's time limit (D582 item 5 records them as not observed).
        pbk("dk0", s1, "password", 8, "salt", 4, 1, 0, 0);
        pbk("dk1", s1, "password", 8, "salt", 4, 1, 1, 0);
        pbk("dk21", s1, "password", 8, "salt", 4, 1, 21, 0);
        pbk("dk1000", s1, "password", 8, "salt", 4, 1, 1000, 0);
        pbk("dk-null32", s1, "password", 8, "salt", 4, 1, PAT_U32, 0);
        pbk("salt-null0", s1, "password", 8, 0, 0, 1, 20, 0);
        pbk("salt-buf0", s1, "password", 8, "salt", 0, 1, 20, 0);
        pbk("salt-null4", s1, "password", 8, 0, 4, 1, 20, 0);
        pbk("pw-null0", s1, 0, 0, "salt", 4, 1, 20, 0);
        pbk("pw-buf0", s1, "password", 0, "salt", 4, 1, 20, 0);
        pbk("pw-null8", s1, 0, 8, "salt", 4, 1, 20, 0);
        pbk("pw-200", s1, pattern, 200, "salt", 4, 1, 20, 0);
        pbk("flags1", s1, "password", 8, "salt", 4, 1, 20, 1);
        pbk("flags80000000", s1, "password", 8, "salt", 4, 1, 20, 0x80000000u);
        close_alg(s1);
    }
    static const WCHAR *others[] = {L"SHA256", L"SHA384", L"SHA512", L"MD5", L"MD4", L"MD2"};
    for (unsigned i = 0; i < N(others); i++) {
        BH h = open_alg(others[i], F_HMAC);
        if (!h)
            continue;
        line("pbkdf2", "alg", others[i], 0);
        fill(pbuf, 64, 0xCC);
        G(pPbkdf2(h, (UCHAR *)"password", 8, (UCHAR *)"salt", 4, 2, pbuf, 64, 0));
        kst("st");
        if (ok())
            kv("v", pbuf, 64);
        if (others[i][3] == '2' && others[i][4] == '5') {
            // RFC 7914 §11.
            G(pPbkdf2(h, (UCHAR *)"passwd", 6, (UCHAR *)"salt", 4, 1, pbuf, 64, 0));
            kst("rfc7914-st");
            if (ok())
                kv("rfc7914-v", pbuf, 64);
        }
        nl();
        close_alg(h);
    }
    // Handles that are not HMAC providers.
    static const struct {
        const char *k;
        const WCHAR *alg;
        ULONG flags;
        ULONG_PTR pseudo;
    } hs[] = {{"plain-sha256", L"SHA256", 0, 0},     {"hmac-reusable", L"SHA256", F_HMAC | F_REUSABLE, 0},
              {"aes-cmac", L"AES-CMAC", 0, 0},       {"aes-gmac", L"AES-GMAC", 0, 0},
              {"aes", L"AES", 0, 0},                  {"pbkdf2-alg", L"PBKDF2", 0, 0},
              {"pseudo-hmac-sha1", 0, 0, 0xA1},        {"pseudo-sha1", 0, 0, 0x31},
              {"pseudo-hmac-md4", 0, 0, 0x131},        {"null", 0, 0, 0}};
    for (unsigned i = 0; i < N(hs); i++) {
        BH h = hs[i].alg ? open_alg(hs[i].alg, hs[i].flags) : (BH)hs[i].pseudo;
        if (hs[i].alg && !h)
            continue;
        pbk(hs[i].k, h, "password", 8, "salt", 4, 1, 20, 0);
        if (hs[i].alg)
            close_alg(h);
    }
}

// ------------------------------------------------------------ capi

static void fam_capi(void) {
    if (!need("capi", pCapi != 0))
        return;
    for (unsigned a = 0; a < NPLAIN; a++) {
        BH alg = open_alg(hashes[a], 0);
        if (!alg)
            continue;
        ULONG dl = get_u32(alg, L"HashDigestLength");
        ULONG sizes[] = {0, 1, dl - 1, dl, dl + 1, 2 * dl, 2 * dl + 1};
        for (unsigned s = 0; s < N(sizes); s++) {
            BH h = 0;
            if (pCreateHash(alg, &h, 0, 0, 0, 0, 0) != 0)
                break;
            pHashData(h, (UCHAR *)"abc", 3, 0);
            fill(pbuf, 300, 0xCC);
            G(pCapi(h, 0, pbuf, sizes[s], 0));
            line("capi", "size", hashes[a], num(sizes[s]));
            kst("st");
            if (ok())
                kv("v", pbuf, sizes[s]);
            ks("beyond", written(pbuf + sizes[s], 16, 0xCC));
            // Is the hash finished or consumed?
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            kst("data-after");
            G(pFinish(h, hbuf, dl, 0));
            kst("finish-after");
            G(pCapi(h, 0, pbuf, sizes[s] ? sizes[s] : 1, 0));
            kst("capi-again");
            nl();
            pDestroyHash(h);
        }
        close_alg(alg);
    }
    // Target algorithms, on SHA1 and SHA256 hashes of "abc".
    static const WCHAR *targets[] = {L"AES", L"3DES", L"3DES_112", L"DES", L"DESX", L"RC2", L"RC4", L"SHA256", L"RNG"};
    static const WCHAR *bases[] = {L"SHA1", L"SHA256", L"MD5"};
    for (unsigned b = 0; b < N(bases); b++) {
        BH alg = open_alg(bases[b], 0);
        if (!alg)
            continue;
        for (unsigned t = 0; t <= N(targets); t++) {
            BH tg = t < N(targets) ? open_alg(targets[t], 0) : (BH)(ULONG_PTR)0x1A1;
            static const ULONG sz[] = {8, 16, 24, 32};
            for (unsigned s = 0; s < N(sz); s++) {
                BH h = 0;
                if (pCreateHash(alg, &h, 0, 0, 0, 0, 0) != 0)
                    break;
                pHashData(h, (UCHAR *)"abc", 3, 0);
                G(pCapi(h, tg, pbuf, sz[s], 0));
                line("capi", "target", bases[b], 0);
                out("-");
                if (t < N(targets))
                    put_name(targets[t], wlen(targets[t]));
                else
                    out("pseudo-aes-cbc");
                out("-");
                dec(sz[s]);
                kst("st");
                if (ok())
                    kv("v", pbuf, sz[s]);
                nl();
                pDestroyHash(h);
            }
            if (t < N(targets))
                close_alg(tg);
        }
        close_alg(alg);
    }
    // States, keyed hashes, flags and handles.
    BH alg = open_alg(L"SHA1", 0);
    if (alg) {
        BH h = 0;
        pCreateHash(alg, &h, 0, 0, 0, 0, 0);
        pHashData(h, (UCHAR *)"abc", 3, 0);
        pFinish(h, hbuf, 20, 0);
        line("capi", "state", 0, 0);
        G(pCapi(h, 0, pbuf, 16, 0));
        kst("finished");
        pDestroyHash(h);
        h = 0;
        pCreateHash(alg, &h, 0, 0, 0, 0, F_REUSABLE);
        pHashData(h, (UCHAR *)"abc", 3, 0);
        pFinish(h, hbuf, 20, 0);
        G(pCapi(h, 0, pbuf, 16, 0));
        kst("reusable-finished");
        if (ok())
            kv("v", pbuf, 16);
        pDestroyHash(h);
        h = 0;
        pCreateHash(alg, &h, 0, 0, 0, 0, 0);
        G(pCapi(h, 0, pbuf, 16, 0));
        kst("fresh");
        if (ok())
            kv("v-fresh", pbuf, 16);
        G(pCapi(h, 0, pbuf, 16, 1));
        kst("flags1");
        G(pCapi(h, 0, pbuf, 16, 0x10));
        kst("flags10");
        G(pCapi(h, 0, 0, 16, 0));
        kst("out-null");
        G(pCapi(h, alg, pbuf, 16, 0));
        kst("target-sha1-self");
        pDestroyHash(h);
        G(pCapi(0, 0, pbuf, 16, 0));
        kst("null");
        G(pCapi(alg, 0, pbuf, 16, 0));
        kst("alg");
        nl();
        close_alg(alg);
    }
    static const struct {
        const char *k;
        const WCHAR *alg;
        ULONG flags;
    } kh[] = {{"hmac-sha1", L"SHA1", F_HMAC}, {"aes-cmac", L"AES-CMAC", 0}, {"aes-gmac", L"AES-GMAC", 0}};
    for (unsigned i = 0; i < N(kh); i++) {
        BH a = open_alg(kh[i].alg, kh[i].flags);
        BH h = 0;
        if (!a || pCreateHash(a, &h, 0, 0, key16, 16, 0) != 0) {
            close_alg(a);
            continue;
        }
        pHashData(h, (UCHAR *)"abc", 3, 0);
        G(pCapi(h, 0, pbuf, 16, 0));
        line("capi", "keyed", 0, kh[i].k);
        kst("st");
        if (ok())
            kv("v", pbuf, 16);
        nl();
        pDestroyHash(h);
        close_alg(a);
    }
}

// ------------------------------------------------------------ kdfkey

static void fam_kdfkey(void) {
    if (!need("kdfkey", pGenKey && pDestroyKey))
        return;
    for (unsigned a = 0; a < N(kdfs); a++) {
        BH alg = open_alg(kdfs[a], 0);
        if (!alg) {
            line("kdfkey", "open", kdfs[a], 0);
            kst("st");
            nl();
            continue;
        }
        ULONG olen = get_u32(alg, L"ObjectLength");
        BH k = PAT_PTR;
        G(pGenKey(alg, &k, 0, 0, key16, 16, 0));
        line("kdfkey", "provider", kdfs[a], 0);
        kd("objlen", olen);
        kst("st");
        kptr("out", k);
        if (ok() && k && k != PAT_PTR) {
            kyn("align16", ((ULONG_PTR)k & 15) == 0);
            kheap(k);
            nl();
            if (a == 0 || a == 6)
                for (unsigned p = 0; p < N(props); p++)
                    prop_line("kdfkey", "prop", p, k, alg);
            G(pDestroyKey(k));
            line("kdfkey", "destroy", kdfs[a], 0);
            kst("st");
            G(pDestroyKey(k));
            kst("again");
        }
        nl();
        // Object buffers.
        static const struct {
            const char *k;
            ULONG off;
            int delta;
        } bufs[] = {{"exact", 0, 0}, {"short1", 0, -1}, {"offset1", 1, 0}, {"len0", 0, -100000}, {"null-len", 0, 0}};
        for (unsigned b = 0; b < N(bufs) && olen != PAT_U32 && olen <= 4096; b++) {
            ULONG size = bufs[b].delta == -100000 ? 0 : (ULONG)((long)olen + bufs[b].delta);
            int nullbuf = b == 4;
            fill(obuf, sizeof obuf, 0xCC);
            k = PAT_PTR;
            G(pGenKey(alg, &k, nullbuf ? 0 : obuf + bufs[b].off, size, pattern, 64, 0));
            line("kdfkey", "buffer", kdfs[a], bufs[b].k);
            kd("size", size);
            kst("st");
            kin("handle", k, obuf + bufs[b].off, size + 64);
            if (ok() && k && k != PAT_PTR) {
                kd("used", changed_count(obuf + bufs[b].off, size, 0xCC));
                G(pDestroyKey(k));
                kst("destroy");
                kd("zero-after", zero_count(obuf + bufs[b].off, size));
                kd("cc-after", (long long)(size - changed_count(obuf + bufs[b].off, size, 0xCC)));
            }
            nl();
        }
        if (olen != PAT_U32 && olen <= 4096) {
            ULONG min = PAT_U32, refused = 0;
            for (ULONG s = olen + 1; s-- > 0;) {
                BH kk = 0;
                G(pGenKey(alg, &kk, obuf, s, pattern, 64, 0));
                if (!ok()) {
                    refused = ge ? ge : (ULONG)gs;
                    break;
                }
                min = s;
                pDestroyKey(kk);
            }
            line("kdfkey", "min", kdfs[a], 0);
            kcb("min", min);
            kx("refused-st", refused);
            nl();
        }
        // Secrets and flags.
        static const struct {
            const char *k;
            int null;
            ULONG len;
            ULONG flags;
        } ss[] = {{"null0", 1, 0, 0},   {"empty", 0, 0, 0},   {"len1", 0, 1, 0},       {"len2048", 0, 2048, 0},
                  {"len2049", 0, 2049, 0}, {"len4096", 0, 4096, 0}, {"null16", 1, 16, 0}, {"flags1", 0, 16, 1},
                  {"flags80000000", 0, 16, 0x80000000u}};
        for (unsigned s = 0; s < N(ss); s++) {
            k = PAT_PTR;
            G(pGenKey(alg, &k, 0, 0, ss[s].null ? 0 : pattern, ss[s].len, ss[s].flags));
            line("kdfkey", "secret", kdfs[a], ss[s].k);
            kst("st");
            if (ok() && k && k != PAT_PTR) {
                kd("keylen", get_u32(k, L"KeyLength"));
                pDestroyKey(k);
            }
            nl();
        }
        close_alg(alg);
    }
    // Pseudo-handles, other algorithms and wrong handles.
    static const ULONG_PTR ph[] = {0x321, 0x331, 0x341, 0x351, 0x361, 0x371, 0x391};
    for (unsigned i = 0; i < N(ph); i++) {
        BH k = PAT_PTR;
        G(pGenKey((BH)ph[i], &k, 0, 0, key16, 16, 0));
        line("kdfkey", "pseudo", 0, numx(ph[i]));
        kst("st");
        if (ok() && k && k != PAT_PTR) {
            ULONG cb = 0;
            G(pGet(k, L"ProviderHandle", pbuf, 8, &cb, 0));
            kst("prov-st");
            if (ok())
                ks("prov", ptrat(pbuf) == ph[i] ? "same-as-alg" : "other");
            pDestroyKey(k);
        }
        nl();
    }
    line("kdfkey", "handles", 0, 0);
    BH sha = open_alg(L"SHA256", 0);
    BH k = PAT_PTR;
    G(pGenKey(sha, &k, 0, 0, key16, 16, 0));
    kst("sha256");
    G(pGenKey(0, &k, 0, 0, key16, 16, 0));
    kst("null");
    BH pb = open_alg(L"PBKDF2", 0);
    G(pGenKey(pb, 0, 0, 0, key16, 16, 0));
    kst("null-out");
    BH hh = 0;
    if (sha && pCreateHash(sha, &hh, 0, 0, 0, 0, 0) == 0) {
        G(pDestroyKey(hh));
        kst("destroykey-on-hash");
        pDestroyHash(hh);
    }
    G(pDestroyKey(0));
    kst("destroykey-null");
    G(pDestroyKey(pb));
    kst("destroykey-alg");
    nl();
    close_alg(sha);
    close_alg(pb);
}

// ------------------------------------------------------------ kdf

static BB_ bb[16];
static BD_ bd;

static void bd_reset(void) {
    bd.ulVersion = 0;
    bd.cBuffers = 0;
    bd.pBuffers = bb;
}

static void bd_add(ULONG type, const void *p, ULONG cb) {
    bb[bd.cBuffers].cbBuffer = cb;
    bb[bd.cBuffers].BufferType = type;
    bb[bd.cBuffers].pvBuffer = (void *)p;
    bd.cBuffers++;
}

static void bd_hash(const WCHAR *name) {
    bd_add(KDF_HASH_ALGORITHM, name, wbytes(name));
}

static unsigned char kout[8192 + 64];
static unsigned char kref[8192];

/// BCryptKeyDerivation on `k` with the current list (or `list`): status,
/// result size and value; "same=" against `kref` when `cmp` bytes.
static void derive(const char *fam, const char *a, const WCHAR *w, const char *b, BH k, BD_ *list, ULONG cb,
                   ULONG flags, unsigned cmp) {
    fill(kout, sizeof kout, 0xCC);
    ULONG res = PAT_U32;
    G(pKdf(k, list, cb == PAT_U32 ? 0 : kout, cb == PAT_U32 ? 32 : cb, &res, flags));
    line(fam, a, w, b);
    kd("cb", cb == PAT_U32 ? -1 : (long long)cb);
    kst("st");
    kcb("res", res);
    if (ok() && cb != PAT_U32) {
        if (cb <= 128)
            kv("v", kout, cb);
        else
            kx("fnv", fnv(kout, cb));
        if (cmp)
            kyn("same", bytes_eq(kout, kref, cmp));
    }
    if (cb != PAT_U32 && cb < 8192)
        ks("beyond", written(kout + cb, 16, 0xCC));
    nl();
}

static BH kdf_key(const WCHAR *alg_name, const void *secret, ULONG len) {
    BH alg = open_alg(alg_name, 0);
    BH k = 0;
    if (alg) {
        G(pGenKey(alg, &k, 0, 0, (UCHAR *)secret, len, 0));
        if (!ok())
            k = 0;
        close_alg(alg);  // the key outlives its algorithm handle (D574 item 7)
    }
    if (!k) {
        line("kdf", "key", alg_name, 0);
        kst("st");
        nl();
    }
    return k;
}

static unsigned char tls_secret[48], tls_seed[64];
// The TLS 1.2 PRF (SHA-256) inputs of the IETF TLS list vector.
static unsigned char t12_secret[16] = {0x9b, 0xbe, 0x43, 0x6b, 0xa9, 0x40, 0xf0, 0x17,
                                       0xb1, 0x76, 0x52, 0x84, 0x9a, 0x71, 0xdb, 0x35};
static unsigned char t12_seed[16] = {0xa0, 0xba, 0x9f, 0x93, 0x6c, 0xda, 0x31, 0x18,
                                     0x27, 0xa6, 0xf7, 0x96, 0xff, 0xd5, 0x19, 0x8c};
static unsigned char generic[256];

/// The common negative cases on a key whose valid list is built by `fill_list`.
static void kdf_negative(const WCHAR *name, BH k, void (*fill_list)(void)) {
    static const WCHAR *hnames[] = {L"NOPE", L"sha256", L"AES", L"HMAC", L"SHA256 ", L"", L"MD5", L"MD4", L"MD2",
                                    L"AES-CMAC", L"SHA1", L"SHA384", L"SHA512"};
    for (unsigned i = 0; i < N(hnames); i++) {
        bd_reset();
        fill_list();
        int has_hash = 0;
        for (unsigned j = 0; j < bd.cBuffers; j++)
            if (bb[j].BufferType == KDF_HASH_ALGORITHM) {
                bb[j].pvBuffer = (void *)hnames[i];
                bb[j].cbBuffer = wbytes(hnames[i]);
                has_hash = 1;
            }
        if (!has_hash)
            break;
        line("kdf", "hashname", name, 0);
        out("-");
        put_name(hnames[i][0] ? hnames[i] : L"(empty)", wlen(hnames[i][0] ? hnames[i] : L"(empty)"));
        ULONG res = PAT_U32;
        G(pKdf(k, &bd, kout, 32, &res, 0));
        kst("st");
        if (ok())
            kv("v", kout, 32);
        nl();
    }
    // The hash name's size without the NUL, odd, and larger.
    static const int deltas[] = {-2, -1, 2, 1};
    static const char *dnames[] = {"minus2", "minus1", "plus2", "plus1"};
    for (unsigned i = 0; i < N(deltas); i++) {
        bd_reset();
        fill_list();
        int found = 0;
        for (unsigned j = 0; j < bd.cBuffers; j++)
            if (bb[j].BufferType == KDF_HASH_ALGORITHM) {
                static WCHAR padded[16] = L"SHA256";
                bb[j].pvBuffer = padded;
                bb[j].cbBuffer = (ULONG)((int)wbytes(L"SHA256") + deltas[i]);
                found = 1;
            }
        if (!found)
            break;
        derive("kdf", "hashsize", name, dnames[i], k, &bd, 32, 0, 0);
    }
    // Structure cases.
    bd_reset();
    fill_list();
    derive("kdf", "list", name, "valid", k, &bd, 32, 0, 0);
    for (unsigned i = 0; i < 32; i++)
        kref[i] = kout[i];
    derive("kdf", "list", name, "null", k, 0, 32, 0, 0);
    bd_reset();
    derive("kdf", "list", name, "empty", k, &bd, 32, 0, 0);
    bd_reset();
    fill_list();
    bd.ulVersion = 1;
    derive("kdf", "list", name, "version1", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bd.pBuffers = 0;
    derive("kdf", "list", name, "pbuffers-null", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bd_add(0x15, "x", 1);
    derive("kdf", "list", name, "unknown-type15", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bd_add(0xFF, "x", 1);
    derive("kdf", "list", name, "unknown-typeff", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bd_add(KDF_SALT, "salt", 4);
    derive("kdf", "list", name, "extra-salt", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bd_add(KDF_LABEL, "label", 5);
    derive("kdf", "list", name, "extra-label", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bd_add(KDF_HKDF_INFO, "info", 4);
    derive("kdf", "list", name, "extra-hkdf-info", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bd_add(KDF_KEYBITLENGTH, "\x00\x01\x00\x00", 4);
    derive("kdf", "list", name, "extra-keybitlength", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bb[bd.cBuffers - 1].pvBuffer = 0;
    derive("kdf", "list", name, "last-pv-null", k, &bd, 32, 0, 32);
    bd_reset();
    fill_list();
    bb[bd.cBuffers - 1].cbBuffer = 0;
    derive("kdf", "list", name, "last-cb0", k, &bd, 32, 0, 32);
    // Each buffer left out in turn.
    BB_ saved[16];
    bd_reset();
    fill_list();
    unsigned n = bd.cBuffers;
    for (unsigned i = 0; i < n; i++)
        saved[i] = bb[i];
    for (unsigned drop = 0; drop < n; drop++) {
        bd_reset();
        for (unsigned i = 0; i < n; i++)
            if (i != drop)
                bb[bd.cBuffers++] = saved[i];
        derive("kdf", "drop", name, num(saved[drop].BufferType), k, &bd, 32, 0, 32);
    }
    // Reversed order, and every buffer twice.
    bd_reset();
    for (unsigned i = 0; i < n; i++)
        bb[bd.cBuffers++] = saved[n - 1 - i];
    derive("kdf", "order", name, "reversed", k, &bd, 32, 0, 32);
    bd_reset();
    for (unsigned i = 0; i < n; i++) {
        bb[bd.cBuffers++] = saved[i];
        bb[bd.cBuffers++] = saved[i];
    }
    derive("kdf", "order", name, "doubled", k, &bd, 32, 0, 32);
    // Output and flags.
    bd_reset();
    fill_list();
    derive("kdf", "out", name, "cb0", k, &bd, 0, 0, 0);
    derive("kdf", "out", name, "null32", k, &bd, PAT_U32, 0, 0);
    derive("kdf", "out", name, "cb1", k, &bd, 1, 0, 1);
    derive("kdf", "out", name, "cb1000", k, &bd, 1000, 0, 32);
    derive("kdf", "out", name, "cb8192", k, &bd, 8192, 0, 32);
    ULONG res = PAT_U32;
    G(pKdf(k, &bd, kout, 32, 0, 0));
    line("kdf", "out", name, "pcb-null");
    kst("st");
    nl();
    derive("kdf", "flags", name, "1", k, &bd, 32, 1, 32);
    derive("kdf", "flags", name, "capi-aes", k, &bd, 32, F_CAPI_AES, 32);
    derive("kdf", "flags", name, "80000000", k, &bd, 32, 0x80000000u, 32);
}

static void list_108(void) {
    bd_add(KDF_LABEL, "label", 5);
    bd_add(KDF_CONTEXT, "context", 7);
    bd_hash(L"SHA256");
}
static void list_56a(void) {
    bd_add(KDF_ALGORITHMID, "algid", 5);
    bd_add(KDF_PARTYUINFO, "Alice", 5);
    bd_add(KDF_PARTYVINFO, "Bob", 3);
    bd_hash(L"SHA256");
}
static ULONGLONG it2 = 2;
static void list_pbkdf2(void) {
    bd_hash(L"SHA1");
    bd_add(KDF_SALT, "salt", 4);
    bd_add(KDF_ITERATION_COUNT, &it2, 8);
}
static void list_capi(void) {
    bd_hash(L"SHA1");
}
static void list_tls11(void) {
    bd_add(KDF_TLS_PRF_LABEL, "PRF Testvector", 14);
    bd_add(KDF_TLS_PRF_SEED, tls_seed, 64);
}
static void list_tls12(void) {
    bd_add(KDF_TLS_PRF_LABEL, "test label", 10);
    bd_add(KDF_TLS_PRF_SEED, tls_seed, 64);
    bd_hash(L"SHA256");
}

static void fam_kdf(void) {
    if (!need("kdf", pGenKey && pDestroyKey && pKdf))
        return;
    fill(tls_secret, 48, 0xab);
    fill(tls_seed, 64, 0xcd);
    // SP800_108_CTR_HMAC.
    BH k = kdf_key(L"SP800_108_CTR_HMAC", pattern, 32);
    if (k) {
        static const WCHAR *hs[] = {L"SHA1", L"SHA256", L"SHA384", L"SHA512"};
        static const ULONG lens[] = {16, 20, 32, 42, 64, 100};
        for (unsigned h = 0; h < N(hs); h++)
            for (unsigned l = 0; l < N(lens); l++) {
                bd_reset();
                bd_add(KDF_LABEL, "label", 5);
                bd_add(KDF_CONTEXT, "context", 7);
                bd_hash(hs[h]);
                derive("kdf", "sp800-108", hs[h], num(lens[l]), k, &bd, lens[l], 0, 0);
            }
        bd_reset();
        list_108();
        derive("kdf", "sp800-108", 0, "ref64", k, &bd, 64, 0, 0);
        for (unsigned i = 0; i < 64; i++)
            kref[i] = kout[i];
        cp_(generic, "label\0context", 13);
        bd_reset();
        bd_add(KDF_GENERIC_PARAMETER, generic, 13);
        bd_hash(L"SHA256");
        derive("kdf", "sp800-108", 0, "generic", k, &bd, 64, 0, 64);
        bd_reset();
        bd_add(KDF_GENERIC_PARAMETER, "labelcontext", 12);
        bd_hash(L"SHA256");
        derive("kdf", "sp800-108", 0, "generic-no-nul", k, &bd, 64, 0, 64);
        bd_reset();
        list_108();
        bd_add(KDF_GENERIC_PARAMETER, generic, 13);
        derive("kdf", "sp800-108", 0, "generic-and-parts", k, &bd, 64, 0, 64);
        static ULONG kbl4 = 256;
        static ULONGLONG kbl8 = 256;
        bd_reset();
        list_108();
        bd_add(KDF_KEYBITLENGTH, &kbl4, 4);
        derive("kdf", "sp800-108", 0, "keybitlength4", k, &bd, 64, 0, 64);
        bd_reset();
        list_108();
        bd_add(KDF_KEYBITLENGTH, &kbl8, 8);
        derive("kdf", "sp800-108", 0, "keybitlength8", k, &bd, 64, 0, 64);
        bd_reset();
        bd_add(KDF_LABEL, "label", 5);
        bd_add(KDF_LABEL, "label", 5);
        bd_add(KDF_CONTEXT, "context", 7);
        bd_hash(L"SHA256");
        derive("kdf", "sp800-108", 0, "label-twice", k, &bd, 64, 0, 64);
        bd_reset();
        bd_add(KDF_LABEL, "", 0);
        bd_add(KDF_CONTEXT, "", 0);
        bd_hash(L"SHA256");
        derive("kdf", "sp800-108", 0, "empty-parts", k, &bd, 32, 0, 0);
        kdf_negative(L"SP800_108_CTR_HMAC", k, list_108);
        pDestroyKey(k);
    }
    // SP800_56A_CONCAT.
    k = kdf_key(L"SP800_56A_CONCAT", pattern, 32);
    if (k) {
        static const ULONG lens[] = {16, 32, 48, 100};
        for (unsigned l = 0; l < N(lens); l++) {
            bd_reset();
            list_56a();
            derive("kdf", "sp800-56a", 0, num(lens[l]), k, &bd, lens[l], 0, 0);
        }
        bd_reset();
        list_56a();
        bd_add(KDF_SUPPPUBINFO, "pub", 3);
        bd_add(KDF_SUPPPRIVINFO, "priv", 4);
        derive("kdf", "sp800-56a", 0, "supp", k, &bd, 64, 0, 0);
        for (unsigned i = 0; i < 64; i++)
            kref[i] = kout[i];
        cp_(generic, "algidAliceBobpubpriv", 20);
        bd_reset();
        bd_add(KDF_GENERIC_PARAMETER, generic, 20);
        bd_hash(L"SHA256");
        derive("kdf", "sp800-56a", 0, "generic", k, &bd, 64, 0, 64);
        bd_reset();
        bd_add(KDF_SUPPPRIVINFO, "priv", 4);
        bd_add(KDF_SUPPPUBINFO, "pub", 3);
        bd_add(KDF_PARTYVINFO, "Bob", 3);
        bd_add(KDF_PARTYUINFO, "Alice", 5);
        bd_add(KDF_ALGORITHMID, "algid", 5);
        bd_hash(L"SHA256");
        derive("kdf", "sp800-56a", 0, "supp-reversed", k, &bd, 64, 0, 64);
        static const WCHAR *hs[] = {L"SHA1", L"SHA384", L"SHA512"};
        for (unsigned h = 0; h < N(hs); h++) {
            bd_reset();
            bd_add(KDF_ALGORITHMID, "algid", 5);
            bd_add(KDF_PARTYUINFO, "Alice", 5);
            bd_add(KDF_PARTYVINFO, "Bob", 3);
            bd_hash(hs[h]);
            derive("kdf", "sp800-56a", hs[h], "64", k, &bd, 64, 0, 0);
        }
        kdf_negative(L"SP800_56A_CONCAT", k, list_56a);
        pDestroyKey(k);
    }
    // PBKDF2 (RFC 6070 inputs through the KDF interface).
    k = kdf_key(L"PBKDF2", "password", 8);
    if (k) {
        static ULONGLONG its[] = {1, 2, 4096, 10000, 0};
        for (unsigned i = 0; i < N(its); i++) {
            bd_reset();
            bd_hash(L"SHA1");
            bd_add(KDF_SALT, "salt", 4);
            bd_add(KDF_ITERATION_COUNT, &its[i], 8);
            derive("kdf", "pbkdf2", 0, num((long long)its[i]), k, &bd, 20, 0, 0);
            if (its[i] == 10000)
                for (unsigned j = 0; j < 20; j++)
                    kref[j] = kout[j];
        }
        bd_reset();
        bd_hash(L"SHA1");
        bd_add(KDF_SALT, "salt", 4);
        derive("kdf", "pbkdf2", 0, "default-count", k, &bd, 20, 0, 20);
        static ULONG it4 = 2;
        bd_reset();
        bd_hash(L"SHA1");
        bd_add(KDF_SALT, "salt", 4);
        bd_add(KDF_ITERATION_COUNT, &it4, 4);
        derive("kdf", "pbkdf2", 0, "count4bytes", k, &bd, 20, 0, 0);
        bd_reset();
        list_pbkdf2();
        derive("kdf", "pbkdf2", 0, "ref", k, &bd, 20, 0, 0);
        for (unsigned j = 0; j < 20; j++)
            kref[j] = kout[j];
        bd_reset();
        bd_hash(L"SHA1");
        bd_add(KDF_GENERIC_PARAMETER, "salt", 4);
        bd_add(KDF_ITERATION_COUNT, &it2, 8);
        derive("kdf", "pbkdf2", 0, "generic-salt", k, &bd, 20, 0, 20);
        bd_reset();
        bd_hash(L"SHA256");
        bd_add(KDF_SALT, "salt", 4);
        bd_add(KDF_ITERATION_COUNT, &it2, 8);
        derive("kdf", "pbkdf2", L"SHA256", "32", k, &bd, 32, 0, 0);
        kdf_negative(L"PBKDF2", k, list_pbkdf2);
        pDestroyKey(k);
    }
    // CAPI_KDF.
    k = kdf_key(L"CAPI_KDF", "password", 8);
    if (k) {
        static const WCHAR *hs[] = {L"SHA1", L"MD5", L"SHA256", L"SHA512"};
        static const ULONG lens[] = {8, 16, 20, 24, 32, 40, 41, 64, 128, 129};
        for (unsigned h = 0; h < N(hs); h++)
            for (unsigned l = 0; l < N(lens); l++)
                for (int f = 0; f < 2; f++) {
                    bd_reset();
                    bd_hash(hs[h]);
                    derive("kdf", f ? "capi-aesflag" : "capi", hs[h], num(lens[l]), k, &bd, lens[l],
                           f ? F_CAPI_AES : 0, 0);
                }
        kdf_negative(L"CAPI_KDF", k, list_capi);
        pDestroyKey(k);
    }
    // TLS1_1_KDF.
    k = kdf_key(L"TLS1_1_KDF", tls_secret, 48);
    if (k) {
        bd_reset();
        list_tls11();
        derive("kdf", "tls11", 0, "104", k, &bd, 104, 0, 0);
        static const ULONG seeds[] = {16, 32, 63, 65, 0};
        for (unsigned s = 0; s < N(seeds); s++) {
            bd_reset();
            bd_add(KDF_TLS_PRF_LABEL, "PRF Testvector", 14);
            bd_add(KDF_TLS_PRF_SEED, tls_seed, seeds[s]);
            derive("kdf", "tls11-seed", 0, num(seeds[s]), k, &bd, 32, 0, 0);
        }
        bd_reset();
        bd_add(KDF_TLS_PRF_LABEL, "PRF Testvector", 15);
        bd_add(KDF_TLS_PRF_SEED, tls_seed, 64);
        derive("kdf", "tls11", 0, "label-with-nul", k, &bd, 32, 0, 0);
        bd_reset();
        list_tls11();
        bd_hash(L"SHA256");
        derive("kdf", "tls11", 0, "with-hash", k, &bd, 32, 0, 0);
        kdf_negative(L"TLS1_1_KDF", k, list_tls11);
        pDestroyKey(k);
        // An odd-length secret (the halves share the middle byte).
        k = kdf_key(L"TLS1_1_KDF", pattern, 47);
        if (k) {
            bd_reset();
            list_tls11();
            derive("kdf", "tls11", 0, "secret47", k, &bd, 64, 0, 0);
            pDestroyKey(k);
        }
    }
    // TLS1_2_KDF.
    k = kdf_key(L"TLS1_2_KDF", t12_secret, 16);
    if (k) {
        bd_reset();
        bd_add(KDF_TLS_PRF_LABEL, "test label", 10);
        bd_add(KDF_TLS_PRF_SEED, t12_seed, 16);
        bd_hash(L"SHA256");
        derive("kdf", "tls12", 0, "ietf-seed16", k, &bd, 100, 0, 0);
        static const WCHAR *hs[] = {L"SHA256", L"SHA384", L"SHA512", L"SHA1", L"MD5"};
        for (unsigned h = 0; h < N(hs); h++) {
            bd_reset();
            list_tls12();
            bb[2].pvBuffer = (void *)hs[h];
            bb[2].cbBuffer = wbytes(hs[h]);
            derive("kdf", "tls12", hs[h], "seed64", k, &bd, 100, 0, 0);
        }
        bd_reset();
        bd_add(KDF_TLS_PRF_LABEL, "test label", 10);
        bd_add(KDF_TLS_PRF_SEED, tls_seed, 64);
        derive("kdf", "tls12", 0, "no-hash", k, &bd, 32, 0, 0);
        kdf_negative(L"TLS1_2_KDF", k, list_tls12);
        pDestroyKey(k);
    }
    // Wrong key handles.
    bd_reset();
    list_108();
    BH sha = open_alg(L"SHA256", 0), hh = 0;
    if (sha)
        pCreateHash(sha, &hh, 0, 0, 0, 0, 0);
    derive("kdf", "handle", 0, "null", 0, &bd, 32, 0, 0);
    derive("kdf", "handle", 0, "alg", sha, &bd, 32, 0, 0);
    derive("kdf", "handle", 0, "hash", hh, &bd, 32, 0, 0);
    derive("kdf", "handle", 0, "pseudo", (BH)(ULONG_PTR)0x341, &bd, 32, 0, 0);
    if (hh)
        pDestroyHash(hh);
    close_alg(sha);
}

// ------------------------------------------------------------ hkdf

// RFC 5869 Appendix A, test cases 1 (SHA-256), 3 (SHA-256, no salt or info)
// and 4 (SHA-1).
static unsigned char hk_salt[13], hk_info[10], hk_prk1[32] = {
                                                  0x07, 0x77, 0x09, 0x36, 0x2c, 0x2e, 0x32, 0xdf, 0x0d, 0xdc, 0x3f,
                                                  0x0d, 0xc4, 0x7b, 0xba, 0x63, 0x90, 0xb6, 0xc7, 0x3b, 0xb5, 0x0f,
                                                  0x9c, 0x31, 0x22, 0xec, 0x84, 0x4a, 0xd7, 0xc2, 0xb3, 0xe5};

static void kset(const char *k, BH key, const WCHAR *prop, const void *v, ULONG cb) {
    G(pSet(key, prop, (UCHAR *)v, cb, 0));
    kst(k);
}

static void fam_hkdf(void) {
    if (!need("hkdf", pGenKey && pDestroyKey && pKdf))
        return;
    static unsigned char ikm[22];
    fill(ikm, 22, 0x0b);
    for (unsigned i = 0; i < 13; i++)
        hk_salt[i] = (unsigned char)i;
    for (unsigned i = 0; i < 10; i++)
        hk_info[i] = (unsigned char)(0xf0 + i);
    // Case 1: hash, then salt and finalize, then expand with info.
    BH k = kdf_key(L"HKDF", ikm, 22);
    if (k) {
        line("hkdf", "tc1", 0, "setup");
        kset("hash", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        ULONG cb = PAT_U32;
        fill(pbuf, 64, 0xCC);
        G(pGet(k, L"HkdfHashAlgorithm", pbuf, 64, &cb, 0));
        kst("get-hash");
        if (ok())
            kwz("hash", (const WCHAR *)pbuf, cb / 2);
        kset("salt", k, L"HkdfSaltAndFinalize", hk_salt, 13);
        kset("hash-after", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        kset("salt-again", k, L"HkdfSaltAndFinalize", hk_salt, 13);
        kset("prk-after", k, L"HkdfPrkAndFinalize", hk_prk1, 32);
        nl();
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("hkdf", "tc1", 0, "42", k, &bd, 42, 0, 0);
        derive("hkdf", "tc1", 0, "8160", k, &bd, 8160, 0, 0);
        derive("hkdf", "tc1", 0, "8161", k, &bd, 8161, 0, 0);
        derive("hkdf", "tc1", 0, "no-list", k, 0, 42, 0, 0);
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 5);
        bd_add(KDF_HKDF_INFO, hk_info + 5, 5);
        derive("hkdf", "tc1", 0, "info-split", k, &bd, 42, 0, 0);
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        bd_add(KDF_HKDF_SALT, hk_salt, 13);
        derive("hkdf", "tc1", 0, "with-salt-param", k, &bd, 42, 0, 0);
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        bd_hash(L"SHA256");
        derive("hkdf", "tc1", 0, "with-hash-param", k, &bd, 42, 0, 0);
        bd_reset();
        bd_add(KDF_GENERIC_PARAMETER, hk_info, 10);
        derive("hkdf", "tc1", 0, "generic", k, &bd, 42, 0, 0);
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("hkdf", "tc1", 0, "flags1", k, &bd, 42, 1, 0);
        pDestroyKey(k);
    }
    // PRK and finalize with case 1's PRK.
    k = kdf_key(L"HKDF", hk_prk1, 32);
    if (k) {
        line("hkdf", "prk", 0, "setup");
        kset("hash", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        kset("prk", k, L"HkdfPrkAndFinalize", 0, 0);
        nl();
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("hkdf", "prk", 0, "42", k, &bd, 42, 0, 0);
        pDestroyKey(k);
    }
    k = kdf_key(L"HKDF", hk_prk1, 32);
    if (k) {
        line("hkdf", "prk-value", 0, "setup");
        kset("hash", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        kset("prk", k, L"HkdfPrkAndFinalize", hk_prk1, 32);
        nl();
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("hkdf", "prk-value", 0, "42", k, &bd, 42, 0, 0);
        pDestroyKey(k);
    }
    // A PRK shorter than the hash.
    k = kdf_key(L"HKDF", hk_prk1, 16);
    if (k) {
        line("hkdf", "prk16", 0, "setup");
        kset("hash", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        kset("prk", k, L"HkdfPrkAndFinalize", 0, 0);
        nl();
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("hkdf", "prk16", 0, "42", k, &bd, 42, 0, 0);
        pDestroyKey(k);
    }
    // Case 3: no salt, no info.
    k = kdf_key(L"HKDF", ikm, 22);
    if (k) {
        line("hkdf", "tc3", 0, "setup");
        kset("hash", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        kset("salt-null", k, L"HkdfSaltAndFinalize", 0, 0);
        nl();
        derive("hkdf", "tc3", 0, "42", k, 0, 42, 0, 0);
        pDestroyKey(k);
    }
    // Case 4: SHA-1.
    k = kdf_key(L"HKDF", ikm, 11);
    if (k) {
        line("hkdf", "tc4", 0, "setup");
        kset("hash", k, L"HkdfHashAlgorithm", L"SHA1", wbytes(L"SHA1"));
        kset("salt", k, L"HkdfSaltAndFinalize", hk_salt, 13);
        nl();
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("hkdf", "tc4", 0, "42", k, &bd, 42, 0, 0);
        pDestroyKey(k);
    }
    // Order and value errors.
    k = kdf_key(L"HKDF", ikm, 22);
    if (k) {
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("hkdf", "order", 0, "derive-unfinalized", k, &bd, 42, 0, 0);
        line("hkdf", "order", 0, "props");
        kset("salt-no-hash", k, L"HkdfSaltAndFinalize", hk_salt, 13);
        nl();
        derive("hkdf", "order", 0, "derive-after-salt-no-hash", k, &bd, 42, 0, 0);
        pDestroyKey(k);
    }
    k = kdf_key(L"HKDF", ikm, 22);
    if (k) {
        line("hkdf", "hashnames", 0, 0);
        static const WCHAR *hn[] = {L"sha256", L"NOPE", L"AES", L"MD5", L"MD2", L"SHA384", L"SHA512", L"AES-CMAC",
                                    L"SHA256"};
        for (unsigned i = 0; i < N(hn); i++) {
            G(pSet(k, L"HkdfHashAlgorithm", (UCHAR *)hn[i], wbytes(hn[i]), 0));
            out(" ");
            put_name(hn[i], wlen(hn[i]));
            out("=");
            if (ge) {
                out("exc:");
                hex(ge);
            } else
                hex((ULONG)gs);
        }
        kset("no-nul", k, L"HkdfHashAlgorithm", L"SHA256", 12);
        kset("odd", k, L"HkdfHashAlgorithm", L"SHA256", 13);
        kset("null", k, L"HkdfHashAlgorithm", 0, 14);
        kset("flags1-salt", k, L"HkdfSaltAndFinalize", hk_salt, 13);
        nl();
        pDestroyKey(k);
    }
    // HKDF properties on the other KDF keys.
    k = kdf_key(L"PBKDF2", ikm, 22);
    if (k) {
        line("hkdf", "on-pbkdf2-key", 0, 0);
        kset("hash", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        kset("salt", k, L"HkdfSaltAndFinalize", hk_salt, 13);
        nl();
        pDestroyKey(k);
    }
    // On the algorithm handle.
    BH alg = open_alg(L"HKDF", 0);
    if (alg) {
        line("hkdf", "on-alg", 0, 0);
        kset("hash", alg, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        nl();
        close_alg(alg);
    }
}

// ------------------------------------------------------------ prec

static void fam_prec(void) {
    if (!need("prec", 1))
        return;
    BH sha = open_alg(L"SHA256", 0), hm = open_alg(L"SHA256", F_HMAC), aes = open_alg(L"AES", 0);
    BH multi = open_alg(L"SHA256", 0);
    ULONG olen = get_u32(sha, L"ObjectLength");
    line("prec", "create", 0, 0);
    G(pCreateHash(0, 0, 0, 0, 0, 0, 0));
    kst("nullalg-nullout");
    G(pCreateHash(sha, 0, obuf, 1, 0, 0, 0));
    kst("nullout-short");
    BH h = PAT_PTR;
    G(pCreateHash(sha, &h, obuf, 0, 0, 0, 1));
    kst("len0-flags1");
    G(pCreateHash(aes, &h, 0, 0, 0, 0, 1));
    kst("aes-flags1");
    G(pCreateHash(sha, &h, 0, olen, 0, 16, 1));
    kst("nullbuf-nullsecret-flags1");
    G(pCreateHash(0, &h, obuf, 1, 0, 0, 1));
    kst("nullalg-short-flags1");
    nl();
    BH x = 0;
    pCreateHash(sha, &x, 0, 0, 0, 0, 0);
    line("prec", "data-finish", 0, 0);
    G(pHashData(0, 0, 5, 1));
    kst("data-null-null-flags");
    G(pHashData(x, 0, 5, 1));
    kst("data-nullin-flags");
    G(pFinish(0, hbuf, 31, 0));
    kst("finish-null-short");
    G(pFinish(x, hbuf, 31, 1));
    kst("finish-short-flags");
    G(pFinish(x, 0, 31, 1));
    kst("finish-nullout-short-flags");
    pFinish(x, hbuf, 32, 0);
    if (pDup) {
        G(pDup(x, 0, 0, 0, 1));
        kst("dup-finished-nullout-flags");
    }
    if (pCapi) {
        G(pCapi(x, 0, pbuf, 100, 1));
        kst("capi-finished-big-flags");
    }
    nl();
    if (x)
        pDestroyHash(x);
    if (pPbkdf2) {
        line("prec", "pbkdf2", 0, 0);
        G(pPbkdf2(sha, (UCHAR *)"p", 1, (UCHAR *)"s", 1, 0, pbuf, 20, 0));
        kst("plain-iter0");
        G(pPbkdf2(hm, (UCHAR *)"p", 1, (UCHAR *)"s", 1, 0, pbuf, 0, 0));
        kst("iter0-dk0");
        G(pPbkdf2(hm, (UCHAR *)"p", 1, (UCHAR *)"s", 1, 1, 0, 32, 1));
        kst("nullout-flags1");
        G(pPbkdf2(0, (UCHAR *)"p", 1, (UCHAR *)"s", 1, 0, 0, 32, 1));
        kst("null-iter0-nullout-flags1");
        nl();
    }
    if (pKdf && pGenKey) {
        BH k = kdf_key(L"SP800_108_CTR_HMAC", pattern, 32);
        line("prec", "kdf", 0, 0);
        ULONG res = 0;
        G(pKdf(k, 0, kout, 32, &res, 1));
        kst("nulllist-flags1");
        G(pKdf(sha, 0, kout, 32, &res, 0));
        kst("alg-nulllist");
        bd_reset();
        bd_add(KDF_LABEL, "label", 5);
        bd.ulVersion = 1;
        G(pKdf(k, &bd, kout, 32, &res, 0));
        kst("version1-missing");
        G(pKdf(k, &bd, kout, 32, 0, 1));
        kst("version1-nullpcb-flags1");
        bd_reset();
        list_108();
        G(pKdf(k, &bd, 0, 32, 0, 0));
        kst("nullout-nullpcb");
        nl();
        if (k)
            pDestroyKey(k);
    }
    if (pCreateMulti && pProcessMulti) {
        line("prec", "multi", 0, 0);
        h = PAT_PTR;
        G(pCreateMulti(multi, &h, 0, 0, 0, 0, 0, 1));
        kst("nomultiflag-n0-flags1");
        G(pProcessMulti(0, 2, ops, 23, 1));
        kst("null-type2-cb23-flags1");
        nl();
    }
    if (pHash) {
        line("prec", "oneshot", 0, 0);
        G(pHash(sha, key16, 16, (UCHAR *)"abc", 3, hbuf, 31));
        kst("secret-short");
        G(pHash(hm, 0, 0, 0, 3, hbuf, 31));
        kst("nullin-short");
        nl();
    }
    close_alg(sha);
    close_alg(hm);
    close_alg(aes);
    close_alg(multi);
}

// ------------------------------------------------------------ SHA-3 family (slice 2a, D587)

// Build 26100 advertises nine more hash-interface algorithms (D588 item 1):
// SHA3-256/384/512 (FIPS 202), the XOFs SHAKE128/256 (FIPS 202) and
// CSHAKE128/256, and KMAC128/256 (NIST SP 800-185). Families x3kat to x3kdf
// observe what Task 36 needs of them. Inputs are the published examples
// (NIST CSRC "Examples with Intermediate Values": SHA3-*_Msg0 and _Msg1600,
// SHAKE*_Msg0 and _Msg1600 with 4096-bit outputs, HMAC_SHA3-*,
// cSHAKE_samples, KMAC_samples), the FIPS 180-4 / RFC 1321 inputs above, or
// fixed patterns; their values print in full ("v=", or length and FNV-1a
// past 512 bytes).

static const WCHAR *x3[] = {L"SHA3-256",  L"SHA3-384",  L"SHA3-512", L"SHAKE128", L"SHAKE256",
                            L"CSHAKE128", L"CSHAKE256", L"KMAC128",  L"KMAC256"};
// Build 26100's pseudo-handles for them (D588 item 3), and HMAC-SHA3-*'s.
static const ULONG x3_pseudo[] = {0x3B1, 0x3C1, 0x3D1, 0x451, 0x461, 0x411, 0x421, 0x431, 0x441};
static const ULONG x3_hmac_pseudo[] = {0x3E1, 0x3F1, 0x401};

static int x3_sha3(unsigned a) {
    return a < 3;
}
static int x3_cshake(unsigned a) {
    return a == 5 || a == 6;
}
static int x3_kmac(unsigned a) {
    return a >= 7;
}
// The algorithms SP 800-185 customizes (S and N).
static int x3_custom(unsigned a) {
    return a >= 5;
}

static unsigned char kmac_key[32];  // KMAC_samples' key, 0x40 to 0x5F
static unsigned char a3[200];       // FIPS 202's 1600-bit message, 200 bytes of 0xA3
static const char *s_email = "Email Signature";         // cSHAKE_samples' S
static const char *s_tagged = "My Tagged Application";  // KMAC_samples' S
static unsigned char *xbig;                              // (1 << 20) + 64 bytes, for long outputs
static __attribute__((aligned(16))) unsigned char xout[8192 + 64];
static unsigned char xref[8192];
static WCHAR xw[64];

static void x3_init(void) {
    for (unsigned i = 0; i < 32; i++)
        kmac_key[i] = (unsigned char)(0x40 + i);
    fill(a3, sizeof a3, 0xA3);
    if (!xbig)
        xbig = VirtualAlloc(0, (1 << 20) + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
}

/// `s` as UTF-16 in `xw`; its size in bytes without a NUL.
static ULONG x3_wide(const char *s) {
    unsigned n = 0;
    while (s[n] && n < 63) {
        xw[n] = (WCHAR)(unsigned char)s[n];
        n++;
    }
    xw[n] = 0;
    return 2 * n;
}

/// `w` narrowed into a static buffer, for a line key.
static const char *narrow(const WCHAR *w) {
    static char b[4][48];
    static unsigned next;
    char *t = b[next++ & 3];
    unsigned i = 0;
    while (w[i] && i < 47) {
        t[i] = (char)w[i];
        i++;
    }
    t[i] = 0;
    return t;
}

/// " <k>-<sub>=": a field that belongs to field k.
static void ksub(const char *k, const char *sub) {
    out(" ");
    out(k);
    out("-");
    out(sub);
    out("=");
}

/// A value: in full up to 512 bytes, else its length and FNV-1a.
static void kval(const char *k, const unsigned char *p, ULONG n) {
    if (n <= 512) {
        kv(k, p, n);
        return;
    }
    sp(k);
    out("len=");
    dec(n);
    kx("fnv", fnv(p, n));
}

/// The secret an object of `x3[a]` gets: KMAC's sample key, `key16` for an
/// HMAC open, none otherwise.
static ULONG x3_secret(unsigned a, ULONG oflags, const unsigned char **s) {
    if (x3_kmac(a)) {
        *s = kmac_key;
        return 32;
    }
    if (oflags & F_HMAC) {
        *s = key16;
        return 16;
    }
    *s = 0;
    return 0;
}

/// A string property value (bytes), or NULL in x3_run for "not set".
typedef struct {
    const void *p;
    ULONG cb;
} XS_;

static const char *x3_step;

/// Create a provider-allocated object on `alg` (create flags `cf`), set
/// FunctionNameString `n` and CustomizationString `s` when given, hash `in`,
/// finish `cb` bytes into `o` with flags 0. On failure gs/ge hold the
/// failing step's status and x3_step names it.
static int x3_run(BH alg, const unsigned char *sec, ULONG sl, const XS_ *n, const XS_ *s, const void *in, ULONG len,
                  ULONG cb, unsigned char *o, ULONG cf) {
    BH h = 0;
    x3_step = "create";
    G(pCreateHash(alg, &h, 0, 0, (UCHAR *)sec, sl, cf));
    if (!ok())
        return 0;
    int r = 1;
    if (n) {
        x3_step = "fn";
        G(pSet(h, L"FunctionNameString", (UCHAR *)n->p, n->cb, 0));
        r = ok();
    }
    if (r && s) {
        x3_step = "cs";
        G(pSet(h, L"CustomizationString", (UCHAR *)s->p, s->cb, 0));
        r = ok();
    }
    if (r) {
        x3_step = "data";
        G(pHashData(h, (UCHAR *)in, len, 0));
        r = ok();
    }
    if (r) {
        x3_step = "finish";
        G(pFinish(h, o, cb, 0));
        r = ok();
    }
    NTSTATUS st = gs;
    DWORD e = ge;
    pDestroyHash(h);
    gs = st;
    ge = e;
    return r;
}

/// " st=... [step=...] [v=...]" for x3_run into `xout` (`cb` at most 8192).
static int kx3(BH alg, const unsigned char *sec, ULONG sl, const XS_ *n, const XS_ *s, const void *in, ULONG len,
               ULONG cb) {
    fill(xout, sizeof xout, 0xCC);
    int r = x3_run(alg, sec, sl, n, s, in, len, cb, xout, 0);
    kst("st");
    if (!r)
        ks("step", x3_step);
    else
        kval("v", xout, cb);
    return r;
}

/// A property of `h` as bytes: "k=<status>:<size>" and, when read,
/// "k-v=<hex>".
static void x3_get(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    G(pGet(h, prop, 0, 0, &cb, 0));
    kst(k);
    out(":");
    if (cb == PAT_U32)
        out("untouched");
    else
        dec(cb);
    if (ok() && cb != PAT_U32 && cb <= 4096) {
        fill(pbuf, sizeof pbuf, 0xCC);
        ULONG cb2 = PAT_U32;
        G(pGet(h, prop, pbuf, cb, &cb2, 0));
        if (ok() && cb2 <= cb) {
            ksub(k, "v");
            put_bytes(pbuf, cb2);
        }
    }
}

static ULONG x3_dl(BH alg) {
    ULONG dl = get_u32(alg, L"HashDigestLength");
    return dl == PAT_U32 || dl > 512 ? 32 : dl;
}

// ------------------------------------------------------------ x3kat

static void fam_x3kat(void) {
    if (!need("x3kat", 1))
        return;
    x3_init();
    for (unsigned a = 0; a < N(x3); a++) {
        BH alg = open_alg(x3[a], 0);
        line("x3kat", "open", x3[a], 0);
        kst("st");
        if (alg) {
            kd("hashlen", get_u32(alg, L"HashDigestLength"));
            kd("block", get_u32(alg, L"HashBlockLength"));
        }
        nl();
        if (!alg)
            continue;
        ULONG dl = x3_dl(alg);
        const unsigned char *sec;
        ULONG sl = x3_secret(a, 0, &sec);
        // FIPS 180-4 / RFC 1321 inputs at the default length (KMAC keyed
        // with the KMAC samples' key).
        for (unsigned i = 0; i < N(kat_in); i++) {
            line("x3kat", "default", x3[a], num(i));
            kd("len", slen(kat_in[i]));
            kd("cb", dl);
            kx3(alg, sec, sl, 0, 0, kat_in[i], slen(kat_in[i]), dl);
            nl();
        }
        // FIPS 202's byte-oriented examples; the XOFs at NIST's 4096 bits.
        ULONG xl = x3_sha3(a) ? dl : 512;
        line("x3kat", "fips202", x3[a], "msg0");
        kd("cb", xl);
        kx3(alg, sec, sl, 0, 0, "", 0, xl);
        nl();
        line("x3kat", "fips202", x3[a], "msg1600");
        kd("cb", xl);
        kx3(alg, sec, sl, 0, 0, a3, 200, xl);
        nl();
        // One million 'a' in 1000 calls of 1000 bytes.
        BH hh = 0;
        G(pCreateHash(alg, &hh, 0, 0, (UCHAR *)sec, sl, 0));
        line("x3kat", "default", x3[a], "million");
        if (ok() && million) {
            for (unsigned k = 0; k < 1000 && ok(); k++)
                G(pHashData(hh, million + 1000 * k, 1000, 0));
            if (ok())
                G(pFinish(hh, hbuf, dl, 0));
            kst("st");
            if (ok())
                kv("v", hbuf, dl);
            pDestroyHash(hh);
        } else
            kst("st");
        nl();
        // "abc" as "a" + "" + "bc" against one call.
        x3_run(alg, sec, sl, 0, 0, "abc", 3, dl, ref, 0);
        hh = 0;
        G(pCreateHash(alg, &hh, 0, 0, (UCHAR *)sec, sl, 0));
        if (ok()) {
            pHashData(hh, (UCHAR *)"a", 1, 0);
            pHashData(hh, (UCHAR *)"", 0, 0);
            pHashData(hh, (UCHAR *)"bc", 2, 0);
            G(pFinish(hh, hbuf, dl, 0));
            line("x3kat", "split", x3[a], "abc");
            kst("st");
            kyn("same", ok() && bytes_eq(hbuf, ref, dl));
            nl();
            pDestroyHash(hh);
        }
        // SP 800-185's samples: data 00010203 and 00..C7, S none, as ASCII
        // bytes and as UTF-16 (which one Windows takes is the point), at the
        // default length; KMAC keyed with 0x40..0x5F, N not set.
        if (x3_custom(a)) {
            const char *sname = x3_cshake(a) ? s_email : s_tagged;
            static const unsigned dlen[] = {4, 200};
            static const char *dk[] = {"d4", "d200"};
            static const char *sk[] = {"none", "ascii", "utf16"};
            for (unsigned d = 0; d < 2; d++)
                for (unsigned v = 0; v < 3; v++) {
                    XS_ s;
                    if (v == 1) {
                        s.p = sname;
                        s.cb = slen(sname);
                    } else {
                        s.cb = x3_wide(sname);
                        s.p = xw;
                    }
                    line("x3kat", "sp800-185", x3[a], dk[d]);
                    out("-");
                    out(sk[v]);
                    kd("cb", dl);
                    kx3(alg, sec, sl, 0, v ? &s : 0, pattern, dlen[d], dl);
                    nl();
                }
        }
        close_alg(alg);
        if (!x3_sha3(a))
            continue;
        // HMAC-SHA3: NIST's HMAC_SHA3-* samples (key 00 01 02 ... of the
        // digest length, the block length, and both; sample 4's tag is the
        // first half) and RFC 4231's inputs (no published HMAC-SHA3 value).
        BH hm = open_alg(x3[a], F_HMAC);
        line("x3kat", "hmac-open", x3[a], 0);
        kst("st");
        nl();
        if (!hm)
            continue;
        ULONG blk = get_u32(hm, L"HashBlockLength");
        if (blk == PAT_U32 || blk > 200)
            blk = 136;
        static const char *msgs[] = {"Sample message for keylen<blocklen", "Sample message for keylen=blocklen",
                                     "Sample message for keylen>blocklen",
                                     "Sample message for keylen<blocklen, with truncated tag"};
        ULONG kls[] = {dl, blk, blk + dl, dl};
        for (unsigned i = 0; i < 4; i++) {
            line("x3kat", "hmac-nist", x3[a], num(i + 1));
            kd("keylen", kls[i]);
            kx3(hm, pattern, kls[i], 0, 0, msgs[i], slen(msgs[i]), dl);
            nl();
        }
        for (int c = 1; c <= 7; c++) {
            unsigned kl = hmac_case_key(2, c), dlen = 0;
            const char *d = hmac_case_data(2, c, &dlen);
            line("x3kat", "hmac-rfc4231", x3[a], num(c));
            kx3(hm, hk, kl, 0, 0, d, dlen, dl);
            nl();
        }
        close_alg(hm);
    }
}

// ------------------------------------------------------------ x3create

static void x3_buf(const char *var, const char *k, BH alg, unsigned a, ULONG of, ULONG off, ULONG size,
                   int nullbuf) {
    fill(obuf, sizeof obuf, 0xCC);
    unsigned char *b = nullbuf ? 0 : obuf + off;
    BH h = PAT_PTR;
    const unsigned char *sec;
    ULONG sl = x3_secret(a, of, &sec);
    G(pCreateHash(alg, &h, b, size, (UCHAR *)sec, sl, 0));
    line("x3create", var, x3[a], k);
    kd("size", size);
    kst("st");
    if (nullbuf) {
        kptr("out", h);
        if (ok() && h && h != PAT_PTR)
            pDestroyHash(h);
        nl();
        return;
    }
    kin("handle", h, b, size + 64);
    if (ok() && h != PAT_PTR && h) {
        kd("used", changed_count(b, size, 0xCC));
        ULONG dl = x3_dl(alg);
        G(pHashData(h, (UCHAR *)"abc", 3, 0));
        if (ok())
            G(pFinish(h, hbuf, dl, 0));
        kst("use");
        if (ok())
            kv("v", hbuf, dl);
        kd("used-after", changed_count(b, size, 0xCC));
        G(pDestroyHash(h));
        kst("destroy");
        kd("zero-after", zero_count(b, size));
        kd("cc-after", (long long)(size - changed_count(b, size, 0xCC)));
        ks("beyond", written(b + size, 32, 0xCC));
    }
    nl();
}

/// The shortest caller buffer accepted at offset `off`, scanning down from
/// `start`.
static void x3_min(const char *var, BH alg, unsigned a, ULONG of, ULONG off, ULONG start) {
    const unsigned char *sec;
    ULONG sl = x3_secret(a, of, &sec);
    ULONG min = PAT_U32, refused_st = 0, s;
    for (s = start + 1; s-- > 0;) {
        BH h = 0;
        G(pCreateHash(alg, &h, obuf + off, s, (UCHAR *)sec, sl, 0));
        if (!ok()) {
            refused_st = ge ? ge : (ULONG)gs;
            break;
        }
        min = s;
        pDestroyHash(h);
    }
    line("x3create", var, x3[a], num(off));
    kcb("min", min);
    kx("refused-st", refused_st);
    nl();
}

static void fam_x3create(void) {
    if (!need("x3create", 1))
        return;
    x3_init();
    static const ULONG oflags[] = {0, F_REUSABLE, F_MULTI, F_HMAC, F_HMAC | F_REUSABLE};
    static const char *vn[] = {"plain", "reusable", "multi", "hmac", "hmac-reusable"};
    static char vb[32], vm[32];
    for (unsigned a = 0; a < N(x3); a++) {
        for (unsigned v = 0; v < N(oflags); v++) {
            if ((oflags[v] & F_HMAC) && !x3_sha3(a))
                continue;
            BH alg = open_alg(x3[a], oflags[v]);
            line("x3create", "open", x3[a], vn[v]);
            kst("st");
            ULONG olen = alg ? get_u32(alg, L"ObjectLength") : PAT_U32;
            kcb("objlen", olen);
            if (alg)
                kcb("reusable", get_u32(alg, L"IsReusableHash"));
            nl();
            if (!alg)
                continue;
            if (olen == PAT_U32 || olen > 4096) {
                close_alg(alg);
                continue;
            }
            unsigned i = 0;
            for (const char *p = "buffer-"; *p; p++)
                vb[i++] = *p;
            for (const char *p = vn[v]; *p; p++)
                vb[i++] = *p;
            vb[i] = 0;
            i = 0;
            for (const char *p = "min-"; *p; p++)
                vm[i++] = *p;
            for (const char *p = vn[v]; *p; p++)
                vm[i++] = *p;
            vm[i] = 0;
            // Provider-allocated.
            const unsigned char *sec;
            ULONG sl = x3_secret(a, oflags[v], &sec);
            BH h = PAT_PTR;
            G(pCreateHash(alg, &h, 0, 0, (UCHAR *)sec, sl, 0));
            line("x3create", "provider", x3[a], vn[v]);
            kst("st");
            if (ok() && h && h != PAT_PTR) {
                ks("align16", ((ULONG_PTR)h & 15) ? "no" : "yes");
                kheap(h);
                kcb("hash-reusable", get_u32(h, L"IsReusableHash"));
                pDestroyHash(h);
            } else
                kptr("out", h);
            nl();
            x3_buf(vb, "exact", alg, a, oflags[v], 0, olen, 0);
            x3_buf(vb, "short1", alg, a, oflags[v], 0, olen - 1, 0);
            x3_buf(vb, "offset1", alg, a, oflags[v], 1, olen, 0);
            x3_buf(vb, "len0", alg, a, oflags[v], 0, 0, 0);
            x3_buf(vb, "null-with-len", alg, a, oflags[v], 0, olen, 1);
            x3_min(vm, alg, a, oflags[v], 0, olen + 16);
            x3_min(vm, alg, a, oflags[v], 1, olen + 16);
            x3_min(vm, alg, a, oflags[v], 15, olen + 16);
            close_alg(alg);
        }
        BH alg = open_alg(x3[a], 0);
        if (!alg)
            continue;
        ULONG dl = x3_dl(alg);
        // Create flags, each with the algorithm's usual secret.
        const unsigned char *sec;
        ULONG sl = x3_secret(a, 0, &sec);
        static const ULONG cf[] = {0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x10000, 0x80000000u};
        line("x3create", "flags", x3[a], 0);
        for (unsigned f = 0; f < N(cf); f++) {
            BH h = 0;
            G(pCreateHash(alg, &h, 0, 0, (UCHAR *)sec, sl, cf[f]));
            kst(numx(cf[f]));
            if (ok() && h)
                pDestroyHash(h);
        }
        nl();
        // Secrets: none, NULL with a length, and lengths 0 to 4096 from the
        // pattern; a refused secret prints its status, an accepted one the
        // value of "abc" (KMAC's key matters).
        static const ULONG lens[] = {0, 1, 4, 16, 32, 64, 136, 168, 200, 256, 1000, 4096};
        line("x3create", "secret", x3[a], "none");
        kx3(alg, 0, 0, 0, 0, "abc", 3, dl);
        nl();
        line("x3create", "secret", x3[a], "null16");
        kx3(alg, 0, 16, 0, 0, "abc", 3, dl);
        nl();
        for (unsigned i = 0; i < N(lens); i++) {
            line("x3create", "secret", x3[a], "len");
            out(num(lens[i]));
            kx3(alg, pattern, lens[i], 0, 0, "abc", 3, dl);
            nl();
        }
        close_alg(alg);
        // The pseudo-handle.
        BH ph = (BH)(ULONG_PTR)x3_pseudo[a];
        line("x3create", "pseudo", x3[a], numx(x3_pseudo[a]));
        BH h = 0;
        G(pCreateHash(ph, &h, 0, 0, (UCHAR *)sec, sl, 0));
        kst("st");
        if (ok() && h) {
            ULONG cb = 0;
            G(pGet(h, L"ProviderHandle", pbuf, 8, &cb, 0));
            kst("prov-st");
            if (ok())
                ks("prov", ptrat(pbuf) == (ULONG_PTR)ph ? "same-as-pseudo" : "other");
            kcb("reusable", get_u32(h, L"IsReusableHash"));
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            if (ok())
                G(pFinish(h, hbuf, dl, 0));
            kst("use");
            if (ok())
                kv("v", hbuf, dl);
            pDestroyHash(h);
        }
        nl();
        if (x3_sha3(a)) {
            ph = (BH)(ULONG_PTR)x3_hmac_pseudo[a];
            line("x3create", "pseudo-hmac", x3[a], numx(x3_hmac_pseudo[a]));
            h = 0;
            G(pCreateHash(ph, &h, 0, 0, key16, 16, 0));
            kst("st");
            if (ok() && h) {
                G(pHashData(h, (UCHAR *)"abc", 3, 0));
                if (ok())
                    G(pFinish(h, hbuf, dl, 0));
                kst("use");
                if (ok())
                    kv("v", hbuf, dl);
                pDestroyHash(h);
            }
            nl();
        }
    }
}

// ------------------------------------------------------------ x3xof

// BCryptFinishHash's output size for the XOFs ("Extendable-output functions
// (XOFs), such as SHAKE256 may support a variable output size") and
// BCRYPT_HASH_DONT_RESET_FLAG ("further BCryptFinishHash calls can be made
// to extract additional output"; Learn, "BCryptFinishHash function", read
// 2026-11-30; 0x1 in Microsoft's SDK, absent from mingw-w64's bcrypt.h, so
// every single bit is tried too).
#define F_DONT_RESET 0x1u

/// A provider object of `x3[a]` with "abc" hashed, or 0.
static BH x3_abc(BH alg, unsigned a, ULONG cf) {
    const unsigned char *sec;
    ULONG sl = x3_secret(a, 0, &sec);
    BH h = 0;
    if (pCreateHash(alg, &h, 0, 0, (UCHAR *)sec, sl, cf) != 0)
        return 0;
    pHashData(h, (UCHAR *)"abc", 3, 0);
    return h;
}

static void fam_x3xof(void) {
    if (!need("x3xof", 1))
        return;
    x3_init();
    for (unsigned a = 0; a < N(x3); a++) {
        BH alg = open_alg(x3[a], 0);
        if (!alg)
            continue;
        ULONG dl = x3_dl(alg);
        const unsigned char *sec;
        ULONG sl = x3_secret(a, 0, &sec);
        // 8192 bytes of "abc"'s output, which the shorter ones are compared with.
        fill(xref, sizeof xref, 0xCC);
        int have_ref = x3_run(alg, sec, sl, 0, 0, "abc", 3, 8192, xref, 0);
        line("x3xof", "ref", x3[a], 0);
        kst("st");
        if (have_ref)
            kx("fnv", fnv(xref, 8192));
        nl();
        ULONG sizes[] = {0, 1, dl - 1, dl, dl + 1, 2 * dl, 200, 512, 4096, 65536, 1u << 20};
        for (unsigned s = 0; s < N(sizes); s++) {
            ULONG cb = sizes[s];
            unsigned char *o = cb + 64 <= sizeof xout ? xout : xbig;
            if (!o)
                continue;
            fill(o, cb + 64, 0xCC);
            int r = x3_run(alg, sec, sl, 0, 0, "abc", 3, cb, o, 0);
            line("x3xof", "size", x3[a], num(cb));
            kst("st");
            if (!r)
                ks("step", x3_step);
            if (r) {
                kval("v", o, cb);
                if (have_ref && cb <= 8192)
                    kyn("prefix-of-ref", bytes_eq(o, xref, cb));
            }
            ks("beyond", written(o + cb, 16, 0xCC));
            nl();
        }
        // NULL output with 0 and with the default length.
        line("x3xof", "null-out", x3[a], 0);
        x3_run(alg, sec, sl, 0, 0, "abc", 3, 0, 0, 0);
        kst("cb0");
        x3_run(alg, sec, sl, 0, 0, "abc", 3, dl, 0, 0);
        kst("cbdl");
        nl();
        // Each finish flag bit alone, at the default length.
        line("x3xof", "flags", x3[a], 0);
        for (unsigned b = 0; b < 32; b++) {
            BH h = x3_abc(alg, a, 0);
            if (!h)
                break;
            G(pFinish(h, hbuf, dl, 1u << b));
            kst(numx(1u << b));
            pDestroyHash(h);
        }
        nl();
        // Incremental output: 16 + 16 bytes with the flag, then 32 without.
        BH h = x3_abc(alg, a, 0);
        if (h) {
            line("x3xof", "incr", x3[a], 0);
            fill(xout, 128, 0xCC);
            G(pFinish(h, xout, 16, F_DONT_RESET));
            kst("f1");
            G(pFinish(h, xout + 16, 16, F_DONT_RESET));
            kst("f2");
            G(pFinish(h, xout + 32, 32, 0));
            kst("f3");
            kv("v", xout, 64);
            if (have_ref) {
                kyn("first16-is-ref", bytes_eq(xout, xref, 16));
                kyn("all64-is-ref", bytes_eq(xout, xref, 64));
            }
            G(pFinish(h, hbuf, dl, 0));
            kst("after");
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            kst("data-after");
            nl();
            pDestroyHash(h);
        }
        // Data after a partial output.
        h = x3_abc(alg, a, 0);
        if (h) {
            line("x3xof", "incr-data", x3[a], 0);
            G(pFinish(h, xout, 16, F_DONT_RESET));
            kst("f1");
            G(pHashData(h, (UCHAR *)"def", 3, 0));
            kst("data");
            fill(xout, 128, 0xCC);
            G(pFinish(h, xout, dl, 0));
            kst("f2");
            if (ok()) {
                kv("v", xout, dl);
                if (have_ref)
                    kyn("continues-ref", bytes_eq(xout, xref + 16, dl));
                x3_run(alg, sec, sl, 0, 0, "abcdef", 6, dl, hbuf2, 0);
                kyn("is-abcdef", bytes_eq(xout, hbuf2, dl));
            }
            nl();
            pDestroyHash(h);
        }
        // Duplicate after a partial output; a zero-length partial output.
        h = x3_abc(alg, a, 0);
        if (h) {
            line("x3xof", "incr-dup", x3[a], 0);
            G(pFinish(h, xout, 16, F_DONT_RESET));
            kst("f1");
            BH d = 0;
            G(pDup(h, &d, 0, 0, 0));
            kst("dup");
            if (ok() && d) {
                G(pFinish(d, hbuf, 16, 0));
                kst("dup-f");
                if (ok() && have_ref)
                    kyn("dup-continues", bytes_eq(hbuf, xref + 16, 16));
                pDestroyHash(d);
            }
            G(pFinish(h, hbuf2, 16, 0));
            kst("orig-f");
            if (ok() && have_ref)
                kyn("orig-continues", bytes_eq(hbuf2, xref + 16, 16));
            nl();
            pDestroyHash(h);
        }
        h = x3_abc(alg, a, 0);
        if (h) {
            line("x3xof", "incr-zero", x3[a], 0);
            G(pFinish(h, xout, 0, F_DONT_RESET));
            kst("f0");
            G(pFinish(h, 0, 0, F_DONT_RESET));
            kst("f0-null");
            G(pFinish(h, xout, 16, 0));
            kst("f16");
            if (ok() && have_ref)
                kyn("is-ref", bytes_eq(xout, xref, 16));
            nl();
            pDestroyHash(h);
        }
        // Reusable: after a partial and a final output, the next message
        // starts afresh.
        h = x3_abc(alg, a, F_REUSABLE);
        if (h) {
            line("x3xof", "incr-reusable", x3[a], 0);
            G(pFinish(h, xout, 16, F_DONT_RESET));
            kst("f1");
            G(pFinish(h, xout, 16, 0));
            kst("f2");
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            kst("data");
            G(pFinish(h, xout, dl, 0));
            kst("f3");
            if (ok() && have_ref)
                kyn("fresh", bytes_eq(xout, xref, dl));
            nl();
            pDestroyHash(h);
        }
        // The flag with an unknown bit.
        h = x3_abc(alg, a, 0);
        if (h) {
            line("x3xof", "incr-flags", x3[a], 0);
            G(pFinish(h, xout, 16, F_DONT_RESET | 0x80000000u));
            kst("f1-80000001");
            G(pFinish(h, xout, 16, F_DONT_RESET | F_REUSABLE));
            kst("f1-21");
            nl();
            pDestroyHash(h);
        }
        close_alg(alg);
    }
}

// ------------------------------------------------------------ x3custom

// FunctionNameString (N) and CustomizationString (S), D588 item 4: refused
// on algorithm handles (matrix setprop-custom-*); here on hash handles.

static void x3_set(const char *k, BH h, const WCHAR *prop, const void *v, ULONG cb, ULONG flags) {
    G(pSet(h, prop, (UCHAR *)v, cb, flags));
    kst(k);
}

/// A fresh provider object of `x3[a]`, or 0 (status printed as "create").
static BH x3_new(BH alg, unsigned a, ULONG cf) {
    const unsigned char *sec;
    ULONG sl = x3_secret(a, 0, &sec);
    BH h = 0;
    G(pCreateHash(alg, &h, 0, 0, (UCHAR *)sec, sl, cf));
    if (!ok()) {
        kst("create");
        return 0;
    }
    return h;
}

/// Finish `h` at `dl` into hbuf: " k=<st>" and " k-v=<hex>"; compares
/// with `cmp` when given ("k-same").
static void x3_fin(const char *k, BH h, ULONG dl, const unsigned char *cmp) {
    fill(hbuf, sizeof hbuf, 0xCC);
    G(pFinish(h, hbuf, dl, 0));
    kst(k);
    if (ok()) {
        ksub(k, "v");
        put_hexbytes(hbuf, dl);
        if (cmp) {
            ksub(k, "same");
            out(bytes_eq(hbuf, cmp, dl) ? "yes" : "no");
        }
    }
}

static void fam_x3custom(void) {
    if (!need("x3custom", 1))
        return;
    x3_init();
    static const unsigned which[] = {5, 6, 7, 8, 0, 3};
    static const WCHAR *FN = L"FunctionNameString", *CS = L"CustomizationString";
    static unsigned char none_v[128], s_v[128];
    for (unsigned w = 0; w < N(which); w++) {
        unsigned a = which[w];
        BH alg = open_alg(x3[a], 0);
        if (!alg)
            continue;
        ULONG dl = x3_dl(alg);
        const unsigned char *sec;
        ULONG sl = x3_secret(a, 0, &sec);
        const char *sname = x3_cshake(a) ? s_email : s_tagged;
        ULONG sn = slen(sname);
        // References: data 00010203 with no S, and with S (ASCII) set first.
        XS_ s = {sname, sn};
        int have_none = x3_run(alg, sec, sl, 0, 0, pattern, 4, dl, none_v, 0);
        int have_s = x3_run(alg, sec, sl, 0, &s, pattern, 4, dl, s_v, 0);
        // On the algorithm handle.
        line("x3custom", "alg", x3[a], 0);
        x3_set("cs-set", alg, CS, sname, sn, 0);
        x3_set("fn-set", alg, FN, "KMAC", 4, 0);
        x3_get("cs-get", alg, CS);
        x3_get("fn-get", alg, FN);
        nl();
        // Set before data, read back, use.
        BH h;
        line("x3custom", "before", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_get("cs-get0", h, CS);
            x3_get("fn-get0", h, FN);
            x3_set("cs-set", h, CS, sname, sn, 0);
            x3_get("cs-get", h, CS);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin", h, dl, 0);
            pDestroyHash(h);
        }
        nl();
        // Set after data.
        line("x3custom", "after-data", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            pHashData(h, pattern, 4, 0);
            x3_set("cs-set", h, CS, sname, sn, 0);
            x3_fin("fin", h, dl, have_s ? s_v : 0);
            if (have_none && ok())
                kyn("fin-is-none", bytes_eq(hbuf, none_v, dl));
            pDestroyHash(h);
        }
        nl();
        // Set twice (the second replaces the first?), and set to empty.
        line("x3custom", "twice", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("cs1", h, CS, "x", 1, 0);
            x3_set("cs2", h, CS, sname, sn, 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin", h, dl, have_s ? s_v : 0);
            pDestroyHash(h);
        }
        nl();
        line("x3custom", "empty", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("cs-null0", h, CS, 0, 0, 0);
            x3_set("cs-ptr0", h, CS, sname, 0, 0);
            x3_get("cs-get", h, CS);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin", h, dl, have_none ? none_v : 0);
            pDestroyHash(h);
        }
        nl();
        line("x3custom", "reset-to-empty", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("cs-set", h, CS, sname, sn, 0);
            x3_set("cs-null0", h, CS, 0, 0, 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin", h, dl, have_none ? none_v : 0);
            pDestroyHash(h);
        }
        nl();
        // UTF-16 S, an S with its NUL, NULL with a length, flags.
        line("x3custom", "forms", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            ULONG wn = x3_wide(sname);
            x3_set("cs-utf16", h, CS, xw, wn, 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin-utf16", h, dl, have_s ? s_v : 0);
            pDestroyHash(h);
        }
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("cs-with-nul", h, CS, sname, sn + 1, 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin-with-nul", h, dl, have_s ? s_v : 0);
            pDestroyHash(h);
        }
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("cs-null4", h, CS, 0, 4, 0);
            x3_set("cs-flags1", h, CS, sname, sn, 1);
            x3_set("cs-flags80000000", h, CS, sname, sn, 0x80000000u);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin", h, dl, have_none ? none_v : 0);
            pDestroyHash(h);
        }
        nl();
        // Sizes: the largest S accepted.
        static const ULONG szs[] = {1, 255, 256, 257, 1000, 4096, 65535, 65536, 1u << 20};
        line("x3custom", "size", x3[a], 0);
        for (unsigned i = 0; i < N(szs); i++) {
            const unsigned char *src = szs[i] <= sizeof pattern ? pattern : xbig;
            if (!src)
                continue;
            if ((h = x3_new(alg, a, 0)) == 0)
                break;
            G(pSet(h, CS, (UCHAR *)src, szs[i], 0));
            kst(num(szs[i]));
            if (ok()) {
                pHashData(h, pattern, 4, 0);
                G(pFinish(h, hbuf, dl, 0));
                if (ok())
                    kx("fnv", fnv(hbuf, dl));
            }
            pDestroyHash(h);
        }
        nl();
        // N: "KMAC" with no S, "" explicitly, and 1000 bytes.
        line("x3custom", "fn", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("fn-kmac", h, FN, "KMAC", 4, 0);
            x3_get("fn-get", h, FN);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin-kmac", h, dl, have_none ? none_v : 0);
            pDestroyHash(h);
        }
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("fn-empty", h, FN, 0, 0, 0);
            x3_set("cs", h, CS, sname, sn, 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin-empty-s", h, dl, have_s ? s_v : 0);
            pDestroyHash(h);
        }
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("fn-1000", h, FN, pattern, 1000, 0);
            x3_set("fn-utf16", h, FN, L"KMAC", 8, 0);
            nl();
            pDestroyHash(h);
        } else
            nl();
        // After a finish (non-reusable and reusable), after a partial
        // output, and whether S survives a reusable object's reset.
        line("x3custom", "after-finish", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            pHashData(h, pattern, 4, 0);
            G(pFinish(h, hbuf, dl, 0));
            x3_set("cs-set", h, CS, sname, sn, 0);
            pDestroyHash(h);
        }
        if ((h = x3_new(alg, a, 0)) != 0) {
            pHashData(h, pattern, 4, 0);
            G(pFinish(h, hbuf, 16, F_DONT_RESET));
            kst("partial");
            x3_set("cs-after-partial", h, CS, sname, sn, 0);
            pDestroyHash(h);
        }
        if ((h = x3_new(alg, a, F_REUSABLE)) != 0) {
            x3_set("cs-reusable", h, CS, sname, sn, 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin1", h, dl, have_s ? s_v : 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin2", h, dl, have_s ? s_v : 0);
            if (have_none && ok())
                kyn("fin2-is-none", bytes_eq(hbuf, none_v, dl));
            x3_set("cs-reusable-after", h, CS, sname, sn, 0);
            pDestroyHash(h);
        }
        nl();
        // A duplicate keeps S?
        line("x3custom", "dup", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            x3_set("cs-set", h, CS, sname, sn, 0);
            pHashData(h, pattern, 4, 0);
            BH d = 0;
            G(pDup(h, &d, 0, 0, 0));
            kst("dup");
            if (ok() && d) {
                x3_get("dup-cs-get", d, CS);
                x3_fin("dup-fin", d, dl, have_s ? s_v : 0);
                pDestroyHash(d);
            }
            pDestroyHash(h);
        }
        nl();
        // A hash made from the pseudo-handle.
        line("x3custom", "pseudo", x3[a], 0);
        h = 0;
        G(pCreateHash((BH)(ULONG_PTR)x3_pseudo[a], &h, 0, 0, (UCHAR *)sec, sl, 0));
        kst("create");
        if (ok() && h) {
            x3_set("cs-set", h, CS, sname, sn, 0);
            pHashData(h, pattern, 4, 0);
            x3_fin("fin", h, dl, have_s ? s_v : 0);
            pDestroyHash(h);
        }
        nl();
        close_alg(alg);
    }
}

// ------------------------------------------------------------ x3reuse

static void fam_x3reuse(void) {
    if (!need("x3reuse", pDup != 0))
        return;
    x3_init();
    static unsigned char e_v[128], abc_v[128];
    for (unsigned a = 0; a < N(x3); a++) {
        BH alg = open_alg(x3[a], 0);
        if (!alg)
            continue;
        ULONG dl = x3_dl(alg);
        const unsigned char *sec;
        ULONG sl = x3_secret(a, 0, &sec);
        int have = x3_run(alg, sec, sl, 0, 0, "", 0, dl, e_v, 0) && x3_run(alg, sec, sl, 0, 0, "abc", 3, dl, abc_v, 0);
        // Reusable by the create flag: "abc", then nothing, then "abc".
        BH h;
        line("x3reuse", "create-flag", x3[a], 0);
        if ((h = x3_new(alg, a, F_REUSABLE)) != 0) {
            kcb("is-reusable", get_u32(h, L"IsReusableHash"));
            pHashData(h, (UCHAR *)"abc", 3, 0);
            x3_fin("f1", h, dl, have ? abc_v : 0);
            x3_fin("f2", h, dl, have ? e_v : 0);
            pHashData(h, (UCHAR *)"abc", 3, 0);
            x3_fin("f3", h, dl, have ? abc_v : 0);
            pDestroyHash(h);
        }
        nl();
        // Reusable by the open flag.
        BH ralg = open_alg(x3[a], F_REUSABLE);
        line("x3reuse", "open-flag", x3[a], 0);
        if (ralg && (h = x3_new(ralg, a, 0)) != 0) {
            kcb("is-reusable", get_u32(h, L"IsReusableHash"));
            pHashData(h, (UCHAR *)"abc", 3, 0);
            x3_fin("f1", h, dl, have ? abc_v : 0);
            x3_fin("f2", h, dl, have ? e_v : 0);
            pDestroyHash(h);
        }
        close_alg(ralg);
        nl();
        // Non-reusable after its finish.
        line("x3reuse", "finished", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            pHashData(h, (UCHAR *)"abc", 3, 0);
            G(pFinish(h, hbuf, dl, 0));
            kst("f1");
            G(pHashData(h, (UCHAR *)"abc", 3, 0));
            kst("data");
            G(pFinish(h, hbuf, dl, 0));
            kst("f2");
            BH d = 0;
            G(pDup(h, &d, 0, 0, 0));
            kst("dup");
            if (ok() && d) {
                G(pFinish(d, hbuf, dl, 0));
                kst("dup-f");
                pDestroyHash(d);
            }
            pDestroyHash(h);
        }
        nl();
        // Duplicate mid-message: both finish "abc".
        line("x3reuse", "dup-mid", x3[a], 0);
        if ((h = x3_new(alg, a, 0)) != 0) {
            pHashData(h, (UCHAR *)"ab", 2, 0);
            BH d = 0;
            G(pDup(h, &d, 0, 0, 0));
            kst("dup");
            if (ok() && d) {
                pHashData(d, (UCHAR *)"c", 1, 0);
                x3_fin("dup-f", d, dl, have ? abc_v : 0);
                kcb("dup-reusable", get_u32(d, L"IsReusableHash"));
                pDestroyHash(d);
            }
            pHashData(h, (UCHAR *)"c", 1, 0);
            x3_fin("orig-f", h, dl, have ? abc_v : 0);
            pDestroyHash(h);
        }
        nl();
        // Duplicate into a caller's buffer: the shortest accepted.
        ULONG olen = get_u32(alg, L"ObjectLength");
        if ((h = x3_new(alg, a, 0)) != 0 && olen != PAT_U32 && olen <= 4096) {
            ULONG min = PAT_U32, refused = 0;
            for (ULONG s = olen + 1; s-- > 0;) {
                BH d = 0;
                G(pDup(h, &d, obuf, s, 0));
                if (!ok()) {
                    refused = ge ? ge : (ULONG)gs;
                    break;
                }
                min = s;
                pDestroyHash(d);
            }
            line("x3reuse", "dup-min", x3[a], 0);
            kd("objlen", olen);
            kcb("min", min);
            kx("refused-st", refused);
            BH d = 0;
            G(pDup(h, &d, 0, 0, 1));
            kst("dup-flags1");
            if (ok() && d)
                pDestroyHash(d);
            nl();
            pDestroyHash(h);
        }
        close_alg(alg);
    }
}

// ------------------------------------------------------------ x3oneshot

static void x3_one(const char *k, BH alg, const unsigned char *sec, ULONG sl, ULONG cb, const unsigned char *cmp) {
    fill(xout, sizeof xout, 0xCC);
    G(pHash(alg, (UCHAR *)sec, sl, (UCHAR *)"abc", 3, cb == PAT_U32 ? 0 : xout, cb == PAT_U32 ? 32 : cb));
    kst(k);
    if (ok() && cb != PAT_U32) {
        ksub(k, "v");
        put_bytes(xout, cb);
        if (cmp) {
            ksub(k, "same");
            out(bytes_eq(xout, cmp, cb) ? "yes" : "no");
        }
    }
}

static void fam_x3oneshot(void) {
    if (!need("x3oneshot", pHash != 0))
        return;
    x3_init();
    for (unsigned a = 0; a < N(x3); a++) {
        BH alg = open_alg(x3[a], 0);
        if (!alg)
            continue;
        ULONG dl = x3_dl(alg);
        const unsigned char *sec;
        ULONG sl = x3_secret(a, 0, &sec);
        fill(xref, 256, 0xCC);
        int have = x3_run(alg, sec, sl, 0, 0, "abc", 3, 200, xref, 0);
        line("x3oneshot", "sizes", x3[a], 0);
        x3_one("dl", alg, sec, sl, dl, have ? xref : 0);
        x3_one("cb0", alg, sec, sl, 0, 0);
        x3_one("cb1", alg, sec, sl, 1, have ? xref : 0);
        x3_one("dl+1", alg, sec, sl, dl + 1, have ? xref : 0);
        x3_one("cb200", alg, sec, sl, 200, have ? xref : 0);
        x3_one("null-out", alg, sec, sl, PAT_U32, 0);
        nl();
        line("x3oneshot", "secret", x3[a], 0);
        x3_one("none", alg, 0, 0, dl, 0);
        x3_one("key16", alg, key16, 16, dl, 0);
        x3_one("nonnull0", alg, key16, 0, dl, 0);
        nl();
        line("x3oneshot", "pseudo", x3[a], 0);
        x3_one("dl", (BH)(ULONG_PTR)x3_pseudo[a], sec, sl, dl, have ? xref : 0);
        nl();
        BH ralg = open_alg(x3[a], F_REUSABLE);
        line("x3oneshot", "reusable", x3[a], 0);
        if (ralg)
            x3_one("dl", ralg, sec, sl, dl, have ? xref : 0);
        nl();
        close_alg(ralg);
        if (x3_sha3(a)) {
            BH hm = open_alg(x3[a], F_HMAC);
            line("x3oneshot", "hmac", x3[a], 0);
            static unsigned char hv[128];
            int hh = hm && x3_run(hm, key16, 16, 0, 0, "abc", 3, dl, hv, 0);
            if (hm)
                x3_one("dl", hm, key16, 16, dl, hh ? hv : 0);
            x3_one("pseudo", (BH)(ULONG_PTR)x3_hmac_pseudo[a], key16, 16, dl, hh ? hv : 0);
            nl();
            close_alg(hm);
        }
        close_alg(alg);
    }
}

// ------------------------------------------------------------ x3props

static void fam_x3props(void) {
    if (!need("x3props", 1))
        return;
    x3_init();
    static const struct {
        const char *tag;
        unsigned a;
        ULONG oflags, cflags;
        int set_s;
    } vs[] = {{"sha3-256", 0, 0, 0, 0},        {"sha3-256-hmac", 0, F_HMAC, 0, 0}, {"sha3-512-reusable", 2, 0, F_REUSABLE, 0},
              {"shake128", 3, 0, 0, 0},        {"shake256", 4, 0, 0, 0},           {"cshake128", 5, 0, 0, 0},
              {"cshake128-s", 5, 0, 0, 1},     {"kmac128", 7, 0, 0, 0},            {"kmac256-reusable-s", 8, 0, F_REUSABLE, 1}};
    for (unsigned v = 0; v < N(vs); v++) {
        unsigned a = vs[v].a;
        BH alg = open_alg(x3[a], vs[v].oflags);
        if (!alg)
            continue;
        const unsigned char *sec;
        ULONG sl = x3_secret(a, vs[v].oflags, &sec);
        BH h = 0;
        G(pCreateHash(alg, &h, 0, 0, (UCHAR *)sec, sl, vs[v].cflags));
        if (!ok()) {
            line("x3props", vs[v].tag, 0, "create");
            kst("st");
            nl();
            close_alg(alg);
            continue;
        }
        if (vs[v].set_s)
            pSet(h, L"CustomizationString", (UCHAR *)"abc", 3, 0);
        props_all_f("x3props", vs[v].tag, h, alg);
        line("x3props", vs[v].tag, 0, "sp800-185");
        x3_get("FunctionNameString", h, L"FunctionNameString");
        x3_get("CustomizationString", h, L"CustomizationString");
        nl();
        pDestroyHash(h);
        close_alg(alg);
    }
    BH h = 0;
    G(pCreateHash((BH)(ULONG_PTR)0x461, &h, 0, 0, 0, 0, 0));
    if (ok()) {
        props_all_f("x3props", "pseudo-shake256", h, (BH)(ULONG_PTR)0x461);
        pDestroyHash(h);
    }
    BH malg = open_alg(L"SHA3-256", F_MULTI);
    if (malg && pCreateMulti) {
        h = 0;
        G(pCreateMulti(malg, &h, 2, 0, 0, 0, 0, 0));
        if (ok()) {
            props_all_f("x3props", "multi-sha3-256", h, malg);
            pDestroyHash(h);
        }
    }
    close_alg(malg);
}

// ------------------------------------------------------------ x3multi

static void fam_x3multi(void) {
    if (!need("x3multi", pCreateMulti && pProcessMulti))
        return;
    x3_init();
    static const ULONG of[] = {F_MULTI, F_MULTI | F_REUSABLE, F_HMAC | F_MULTI, 0};
    for (unsigned a = 0; a < N(x3); a++) {
        for (unsigned v = 0; v < N(of); v++) {
            if ((of[v] & F_HMAC) && !x3_sha3(a))
                continue;
            BH alg = open_alg(x3[a], of[v]);
            line("x3multi", "alg", x3[a], numx(of[v]));
            kst("open");
            if (!alg) {
                nl();
                continue;
            }
            ULONG cb = 0;
            G(pGet(alg, L"MultiObjectLength", pbuf, 8, &cb, 0));
            kst("mol-st");
            ULONG per = ok() ? u32at(pbuf) : 0, el = ok() ? u32at(pbuf + 4) : 0;
            if (ok()) {
                kd("per-object", per);
                kd("per-element", el);
            }
            ULONG dl = x3_dl(alg);
            const unsigned char *sec;
            ULONG sl = x3_secret(a, of[v], &sec);
            BH h = PAT_PTR;
            G(pCreateMulti(alg, &h, 4, 0, 0, (UCHAR *)sec, sl, 0));
            kst("provider");
            if (ok() && h && h != PAT_PTR) {
                for (unsigned i = 0; i < 4; i++)
                    op(i, i, 1, (UCHAR *)"abc", 3);
                for (unsigned i = 0; i < 4; i++)
                    op(4 + i, i, 2, mout[i], dl);
                kops("process", h, 8, PAT_U32);
                if (ok()) {
                    kv("v0", mout[0], dl);
                    kyn("all-same", bytes_eq(mout[0], mout[1], dl) && bytes_eq(mout[0], mout[3], dl));
                }
                // An element finished at other lengths (the XOFs).
                ULONG lens[] = {dl + 1, 1, 0, 2 * dl};
                static const char *ln[] = {"fin-dl+1", "fin-1", "fin-0", "fin-2dl"};
                for (unsigned i = 0; i < N(lens); i++) {
                    op(0, 0, 1, (UCHAR *)"abc", 3);
                    op(1, 0, 2, mout[0], lens[i]);
                    kops(ln[i], h, 2, PAT_U32);
                }
                G(pDestroyHash(h));
                kst("destroy");
            }
            if (per && per + 4 * el <= 65536) {
                ULONG size = per + 4 * el;
                fill(mbuf, size + 64, 0xCC);
                h = PAT_PTR;
                G(pCreateMulti(alg, &h, 4, mbuf, size, (UCHAR *)sec, sl, 0));
                kst("buffer");
                kin("handle", h, mbuf, size + 64);
                if (ok() && h && h != PAT_PTR) {
                    kd("used", changed_count(mbuf, size, 0xCC));
                    G(pDestroyHash(h));
                    kst("destroy");
                    kd("zero-after", zero_count(mbuf, size));
                    ks("beyond", written(mbuf + size, 32, 0xCC));
                }
                // The shortest buffer for 4 elements.
                ULONG min = PAT_U32, refused = 0;
                for (ULONG s = size + 1; s-- > 0;) {
                    BH m = 0;
                    G(pCreateMulti(alg, &m, 4, mbuf, s, (UCHAR *)sec, sl, 0));
                    if (!ok()) {
                        refused = ge ? ge : (ULONG)gs;
                        break;
                    }
                    min = s;
                    pDestroyHash(m);
                }
                kcb("min4", min);
                kx("refused-st", refused);
            }
            nl();
            close_alg(alg);
        }
    }
    // Pseudo-handles in BCryptCreateMultiHash (D584 item 9 left them open).
    static const struct {
        ULONG ph;
        int key;  // 0 none, 1 key16, 2 the KMAC key
    } ps[] = {{0x41, 0},  {0xB1, 1},  {0x101, 1}, {0x111, 1}, {0x121, 1}, {0x131, 1},
              {0x3B1, 0}, {0x3E1, 1}, {0x411, 0}, {0x431, 2}, {0x451, 0}};
    for (unsigned i = 0; i < N(ps); i++) {
        BH ph = (BH)(ULONG_PTR)ps[i].ph;
        const unsigned char *sec = ps[i].key == 1 ? key16 : ps[i].key == 2 ? kmac_key : 0;
        ULONG sl = ps[i].key == 1 ? 16 : ps[i].key == 2 ? 32 : 0;
        BH h = PAT_PTR;
        G(pCreateMulti(ph, &h, 2, 0, 0, (UCHAR *)sec, sl, 0));
        line("x3multi", "pseudo", 0, numx(ps[i].ph));
        kst("st");
        if (ok() && h && h != PAT_PTR) {
            ULONG dl = x3_dl(ph);
            op(0, 0, 1, (UCHAR *)"abc", 3);
            op(1, 0, 2, mout[0], dl);
            kops("process", h, 2, PAT_U32);
            if (ok())
                kv("v0", mout[0], dl);
            pDestroyHash(h);
        }
        nl();
    }
}

// ------------------------------------------------------------ x3kdf

static void fam_x3kdf(void) {
    if (!need("x3kdf", 1))
        return;
    x3_init();
    // PBKDF2 with SHA-3 family PRFs: password "password", salt "salt", 2
    // iterations, 32 and 100 bytes.
    if (pPbkdf2) {
        static const struct {
            const char *k;
            const WCHAR *alg;
            ULONG flags, pseudo;
        } prfs[] = {{"hmac-sha3-256", L"SHA3-256", F_HMAC, 0}, {"hmac-sha3-512", L"SHA3-512", F_HMAC, 0},
                    {"pseudo-hmac-sha3-256", 0, 0, 0x3E1},     {"sha3-256", L"SHA3-256", 0, 0},
                    {"shake128", L"SHAKE128", 0, 0},          {"cshake128", L"CSHAKE128", 0, 0},
                    {"kmac128", L"KMAC128", 0, 0},            {"kmac256", L"KMAC256", 0, 0},
                    {"pseudo-kmac128", 0, 0, 0x431}};
        for (unsigned i = 0; i < N(prfs); i++) {
            BH prf = prfs[i].alg ? open_alg(prfs[i].alg, prfs[i].flags) : (BH)(ULONG_PTR)prfs[i].pseudo;
            line("x3kdf", "pbkdf2", 0, prfs[i].k);
            static const ULONG dks[] = {32, 100};
            for (unsigned d = 0; d < 2; d++) {
                fill(pbuf, 256, 0xCC);
                G(pPbkdf2(prf, (UCHAR *)"password", 8, (UCHAR *)"salt", 4, 2, pbuf, dks[d], 0));
                kst(num(dks[d]));
                if (ok()) {
                    ksub(num(dks[d]), "v");
                    put_hexbytes(pbuf, dks[d]);
                }
            }
            nl();
            if (prfs[i].alg)
                close_alg(prf);
        }
    }
    if (!pGenKey || !pKdf)
        return;
    // KDF_HASH_ALGORITHM naming each SHA-3 family algorithm.
    fill(tls_secret, 48, 0xab);
    fill(tls_seed, 64, 0xcd);
    static const struct {
        const WCHAR *name;
        void (*fill_list)(void);
        const void *secret;
        ULONG len;
    } kd_[] = {{L"SP800_108_CTR_HMAC", list_108, pattern, 32}, {L"SP800_56A_CONCAT", list_56a, pattern, 32},
               {L"PBKDF2", list_pbkdf2, "password", 8},       {L"CAPI_KDF", list_capi, pattern, 32},
               {L"TLS1_2_KDF", list_tls12, tls_secret, 48}};
    for (unsigned k = 0; k < N(kd_); k++) {
        BH key = kdf_key(kd_[k].name, kd_[k].secret, kd_[k].len);
        if (!key)
            continue;
        for (unsigned a = 0; a < N(x3); a++) {
            bd_reset();
            kd_[k].fill_list();
            for (unsigned j = 0; j < bd.cBuffers; j++)
                if (bb[j].BufferType == KDF_HASH_ALGORITHM) {
                    bb[j].pvBuffer = (void *)x3[a];
                    bb[j].cbBuffer = wbytes(x3[a]);
                }
            derive("x3kdf", "hashname", kd_[k].name, narrow(x3[a]), key, &bd, 32, 0, 0);
            // CAPI_KDF past the digest length (the 0x36/0x5C expansion).
            if (k == 3 && x3_sha3(a)) {
                ULONG dl = a == 0 ? 32 : a == 1 ? 48 : 64;
                derive("x3kdf", "capi-size", 0, narrow(x3[a]), key, &bd, dl + 1, 0, 0);
                derive("x3kdf", "capi-size2", 0, narrow(x3[a]), key, &bd, 2 * dl, 0, 0);
            }
        }
        pDestroyKey(key);
    }
    // HKDF with HkdfHashAlgorithm naming each (RFC 5869 case 1's IKM, salt
    // and info, 42 bytes).
    static unsigned char ikm[22];
    fill(ikm, 22, 0x0b);
    for (unsigned i = 0; i < 13; i++)
        hk_salt[i] = (unsigned char)i;
    for (unsigned i = 0; i < 10; i++)
        hk_info[i] = (unsigned char)(0xf0 + i);
    for (unsigned a = 0; a < N(x3); a++) {
        BH key = kdf_key(L"HKDF", ikm, 22);
        if (!key)
            continue;
        line("x3kdf", "hkdf", x3[a], "setup");
        kset("hash", key, L"HkdfHashAlgorithm", x3[a], wbytes(x3[a]));
        kset("salt", key, L"HkdfSaltAndFinalize", hk_salt, 13);
        nl();
        bd_reset();
        bd_add(KDF_HKDF_INFO, hk_info, 10);
        derive("x3kdf", "hkdf", x3[a], "derive", key, &bd, 42, 0, 0);
        pDestroyKey(key);
    }
    // BCryptDeriveKeyCapi on SHA-3 family objects.
    if (pCapi) {
        static const unsigned which[] = {0, 2, 3, 7};
        for (unsigned w = 0; w < N(which); w++) {
            unsigned a = which[w];
            BH alg = open_alg(x3[a], 0);
            if (!alg)
                continue;
            ULONG dl = x3_dl(alg);
            ULONG sizes[] = {1, dl, dl + 1, 2 * dl, 2 * dl + 1};
            line("x3kdf", "capi", x3[a], 0);
            for (unsigned s = 0; s < N(sizes); s++) {
                BH h = x3_abc(alg, a, 0);
                if (!h)
                    break;
                fill(pbuf, 300, 0xCC);
                G(pCapi(h, 0, pbuf, sizes[s], 0));
                kst(num(sizes[s]));
                if (ok()) {
                    ksub(num(sizes[s]), "v");
                    put_hexbytes(pbuf, sizes[s]);
                }
                pDestroyHash(h);
            }
            nl();
            close_alg(alg);
        }
        BH hm = open_alg(L"SHA3-256", F_HMAC);
        if (hm) {
            line("x3kdf", "capi-hmac", L"SHA3-256", 0);
            static const ULONG sz[] = {32, 33, 64};
            for (unsigned s = 0; s < N(sz); s++) {
                BH h = 0;
                if (pCreateHash(hm, &h, 0, 0, key16, 16, 0) != 0)
                    break;
                pHashData(h, (UCHAR *)"abc", 3, 0);
                fill(pbuf, 300, 0xCC);
                G(pCapi(h, 0, pbuf, sz[s], 0));
                kst(num(sz[s]));
                if (ok()) {
                    ksub(num(sz[s]), "v");
                    put_hexbytes(pbuf, sz[s]);
                }
                pDestroyHash(h);
            }
            nl();
            close_alg(hm);
        }
    }
}

// ------------------------------------------------------------ gaps

// Points D584 and D585 recorded as minwine's choice without an observation
// ("not observed"), asked on build 26100.
static void fam_gaps(void) {
    if (!need("gaps", 1))
        return;
    // D585 item 2: AES-GMAC as PBKDF2's PRF with a password of a valid key
    // length.
    BH gm = open_alg(L"AES-GMAC", 0);
    if (gm && pPbkdf2) {
        line("gaps", "pbkdf2-gmac", 0, 0);
        static const ULONG pl[] = {16, 24, 32, 12};
        for (unsigned i = 0; i < N(pl); i++) {
            G(pPbkdf2(gm, pattern, pl[i], (UCHAR *)"salt", 4, 2, pbuf, 32, 0));
            kst(num(pl[i]));
        }
        nl();
    }
    close_alg(gm);
    // D585 item 3: DeriveKeyCapi on AES-CMAC past 16 bytes, and on HMAC
    // objects past the digest length.
    if (pCapi) {
        static const struct {
            const char *k;
            const WCHAR *alg;
            ULONG flags;
            const unsigned char *key;
            ULONG kl;
            ULONG sizes[4];
        } cs[] = {{"cmac", L"AES-CMAC", 0, cmac_k128, 16, {16, 17, 32, 33}},
                  {"hmac-sha1", L"SHA1", F_HMAC, key16, 16, {20, 21, 40, 41}},
                  {"hmac-sha256", L"SHA256", F_HMAC, key16, 16, {32, 33, 64, 65}},
                  {"hmac-md5", L"MD5", F_HMAC, key16, 16, {16, 17, 32, 33}}};
        for (unsigned c = 0; c < N(cs); c++) {
            BH alg = open_alg(cs[c].alg, cs[c].flags);
            if (!alg)
                continue;
            line("gaps", "capi", 0, cs[c].k);
            for (unsigned s = 0; s < 4; s++) {
                BH h = 0;
                if (pCreateHash(alg, &h, 0, 0, (UCHAR *)cs[c].key, cs[c].kl, 0) != 0)
                    break;
                pHashData(h, (UCHAR *)"abc", 3, 0);
                fill(pbuf, 300, 0xCC);
                G(pCapi(h, 0, pbuf, cs[c].sizes[s], 0));
                kst(num(cs[c].sizes[s]));
                if (ok()) {
                    ksub(num(cs[c].sizes[s]), "v");
                    put_hexbytes(pbuf, cs[c].sizes[s]);
                }
                pDestroyHash(h);
            }
            nl();
            close_alg(alg);
        }
    }
    if (!pGenKey || !pKdf)
        return;
    // D585 item 5: SP800_108's KDF_KEYBITLENGTH of 0, not a whole byte, and
    // past cbDerivedKey (32).
    BH k = kdf_key(L"SP800_108_CTR_HMAC", pattern, 32);
    if (k) {
        static ULONG bits[] = {0, 7, 8, 9, 256, 264, 0x80000000u};
        for (unsigned i = 0; i < N(bits); i++) {
            bd_reset();
            list_108();
            bd_add(KDF_KEYBITLENGTH, &bits[i], 4);
            derive("gaps", "keybitlength", 0, num(bits[i]), k, &bd, 32, 0, 0);
        }
        // A generic parameter with a label (D585: STATUS_INVALID_PARAMETER),
        // and with only the hash.
        bd_reset();
        bd_hash(L"SHA256");
        bd_add(KDF_GENERIC_PARAMETER, generic, 16);
        derive("gaps", "108-generic-only", 0, 0, k, &bd, 32, 0, 0);
        pDestroyKey(k);
    }
    // SP800_56A_CONCAT with a generic parameter and the parts; with the
    // generic parameter only.
    k = kdf_key(L"SP800_56A_CONCAT", pattern, 32);
    if (k) {
        bd_reset();
        list_56a();
        bd_add(KDF_GENERIC_PARAMETER, generic, 16);
        derive("gaps", "56a-generic-and-parts", 0, 0, k, &bd, 32, 0, 0);
        bd_reset();
        bd_hash(L"SHA256");
        bd_add(KDF_GENERIC_PARAMETER, generic, 16);
        derive("gaps", "56a-generic-only", 0, 0, k, &bd, 32, 0, 0);
        // The hash name's size on build 26100: 1, 2 and 4 bytes of "SHA256".
        static const ULONG cbs[] = {1, 2, 4, 6, 8};
        for (unsigned i = 0; i < N(cbs); i++) {
            bd_reset();
            list_56a();
            bb[bd.cBuffers - 1].cbBuffer = cbs[i];
            derive("gaps", "56a-hash-cb", 0, num(cbs[i]), k, &bd, 32, 0, 0);
        }
        pDestroyKey(k);
    }
    // D585 item 6: HKDF finalized without a hash. 26100 raised an access
    // violation for HkdfSaltAndFinalize with a 13-byte salt (r2
    // hkdf-order-props); here an empty salt, the PRK form, and a salt
    // after a refused hash.
    static unsigned char ikm2[22];
    fill(ikm2, 22, 0x0b);
    static const struct {
        const char *k;
        int bad_hash, prk;
        ULONG cb;
    } hc[] = {{"salt-null0", 0, 0, 0}, {"salt13", 0, 0, 13}, {"prk-null0", 0, 1, 0}, {"prk32", 0, 1, 32},
              {"salt13-after-bad-hash", 1, 0, 13}};
    for (unsigned i = 0; i < N(hc); i++) {
        k = kdf_key(L"HKDF", ikm2, 22);
        if (!k)
            break;
        line("gaps", "hkdf-no-hash", 0, hc[i].k);
        if (hc[i].bad_hash)
            kset("hash", k, L"HkdfHashAlgorithm", L"NOPE", wbytes(L"NOPE"));
        kset("final", k, hc[i].prk ? L"HkdfPrkAndFinalize" : L"HkdfSaltAndFinalize",
             hc[i].cb ? (hc[i].prk ? pattern : hk_salt) : 0, hc[i].cb);
        kset("hash-after", k, L"HkdfHashAlgorithm", L"SHA256", wbytes(L"SHA256"));
        nl();
        pDestroyKey(k);
    }
    // PBKDF2 with a salt and a generic parameter.
    k = kdf_key(L"PBKDF2", "password", 8);
    if (k) {
        bd_reset();
        list_pbkdf2();
        bd_add(KDF_GENERIC_PARAMETER, "salt", 4);
        derive("gaps", "pbkdf2-generic-and-salt", 0, 0, k, &bd, 32, 0, 0);
        pDestroyKey(k);
    }
}

// ------------------------------------------------------------ hazard

// The out-of-range hash indexes of multi's error cases, last because build
// 20348 ends the process on them (native run r1).
static void fam_multi_late(void) {
    if (!need("multi-late", pCreateMulti && pProcessMulti))
        return;
    // Opened with BCRYPT_MULTI_FLAG (0x40): without it CreateMultiHash is
    // STATUS_NOT_SUPPORTED (multi-alg-SHA256-0x0), which emptied this family
    // in runs r1 to r3 (D584).
    BH alg = open_alg(L"SHA256", F_MULTI);
    if (!alg)
        return;
    BH h = 0;
    G(pCreateMulti(alg, &h, 4, 0, 0, 0, 0, 0));
    if (!ok()) {
        close_alg(alg);
        return;
    }
    ULONG n = 0;
    digest(alg, 0, 0, 0, "abc", 3, ref, &n);
    static unsigned char e[32];
    digest(alg, 0, 0, 0, "", 0, e, &n);
    multi_bad(h, e, 1);
    pDestroyHash(h);
    close_alg(alg);
}

static void fam_hazard(void) {
    if (!need("hazard", 1))
        return;
    BH alg = open_alg(L"SHA256", 0);
    if (!alg)
        return;
    unsigned char *res = VirtualAlloc(0, 0x20000, MEM_RESERVE, PAGE_NOACCESS);
    unsigned char *page = res ? VirtualAlloc(res, 0x1000, MEM_COMMIT, PAGE_READWRITE) : 0;
    unsigned char *unmapped = res ? res + 0x10000 : 0;
    BH h = 0;
    pCreateHash(alg, &h, 0, 0, 0, 0, 0);
    pDestroyHash(h);
    line("hazard", "stale", 0, 0);
    G(pHashData(h, (UCHAR *)"abc", 3, 0));
    kst("data");
    G(pFinish(h, hbuf, 32, 0));
    kst("finish");
    nl();
    if (unmapped) {
        // Made before the line starts: kdf_key prints its own line on failure.
        BH k = pKdf && pGenKey ? kdf_key(L"SP800_108_CTR_HMAC", pattern, 32) : 0;
        line("hazard", "unmapped", 0, 0);
        G(pHashData((BH)unmapped, (UCHAR *)"abc", 3, 0));
        kst("data-handle");
        G(pDestroyHash((BH)unmapped));
        kst("destroy-handle");
        BH x = PAT_PTR;
        G(pCreateHash(alg, &x, unmapped, 326, 0, 0, 0));
        kst("create-buffer");
        x = 0;
        if (pCreateHash(alg, &x, 0, 0, 0, 0, 0) == 0) {
            G(pHashData(x, unmapped, 16, 0));
            kst("data-input");
            G(pFinish(x, unmapped, 32, 0));
            kst("finish-output");
            G(pFinish(x, hbuf, 32, 0));
            kst("finish-after");
            pDestroyHash(x);
        }
        // An object buffer ending one byte into the reserved page.
        if (page) {
            x = PAT_PTR;
            G(pCreateHash(alg, &x, page + 0x1000 - 100, 326, 0, 0, 0));
            kst("create-buffer-edge");
        }
        if (k) {
            ULONG r = 0;
            G(pKdf(k, (BD_ *)unmapped, kout, 32, &r, 0));
            kst("kdf-list");
            bd_reset();
            bd_add(KDF_LABEL, unmapped, 5);
            bd_add(KDF_CONTEXT, "context", 7);
            bd_hash(L"SHA256");
            G(pKdf(k, &bd, kout, 32, &r, 0));
            kst("kdf-buffer");
            pDestroyKey(k);
        }
        if (pCreateMulti && pProcessMulti) {
            // Its own handle opened with BCRYPT_MULTI_FLAG (runs r1 to r3
            // used `alg`, opened without it, so "multi-ops" never printed).
            BH malg = open_alg(L"SHA256", F_MULTI);
            BH m = 0;
            if (malg && pCreateMulti(malg, &m, 2, 0, 0, 0, 0, 0) == 0) {
                G(pProcessMulti(m, 1, unmapped, 24, 0));
                kst("multi-ops");
                pDestroyHash(m);
            }
            close_alg(malg);
        }
        nl();
    }
    close_alg(alg);
}

// ------------------------------------------------------------ main

void entry(void) {
    out("m9 bcrypt hash probe: start\n");
    for (unsigned i = 0; i < sizeof pattern; i++)
        pattern[i] = (unsigned char)i;
    million = VirtualAlloc(0, 1 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (million)
        fill(million, 1 << 20, 'a');
    load_bcrypt();
    static const struct {
        const char *name;
        void (*fn)(void);
    } fams[] = {{"kat", fam_kat},       {"create", fam_create}, {"data", fam_data},     {"finish", fam_finish},
                {"dup", fam_dup},       {"destroy", fam_destroy}, {"oneshot", fam_oneshot}, {"hprops", fam_hprops},
                {"gmac", fam_gmac},     {"cmac", fam_cmac},     {"multi", fam_multi},   {"pbkdf2", fam_pbkdf2},
                {"capi", fam_capi},     {"kdfkey", fam_kdfkey}, {"kdf", fam_kdf},       {"hkdf", fam_hkdf},
                {"prec", fam_prec},
                // Slice 2a (D587): the SHA-3 family and the points D584 to D586 leave open.
                {"x3kat", fam_x3kat},   {"x3create", fam_x3create}, {"x3xof", fam_x3xof}, {"x3custom", fam_x3custom},
                {"x3reuse", fam_x3reuse}, {"x3oneshot", fam_x3oneshot}, {"x3props", fam_x3props},
                {"x3multi", fam_x3multi}, {"x3kdf", fam_x3kdf}, {"gaps", fam_gaps},
                {"hazard", fam_hazard}, {"multi-late", fam_multi_late}};
    for (unsigned i = 0; i < N(fams); i++)
        if (!fam(fams[i].name, fams[i].fn))
            break;
    out("m9 bcrypt hash probe: done\n");
    ExitProcess(0);
}
