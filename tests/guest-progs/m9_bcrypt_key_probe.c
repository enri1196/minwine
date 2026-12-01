// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 37 (D612 item 1): an observation-only probe of bcrypt.dll's
// symmetric keys and ciphers on native Windows, for the points D608 to D611
// mark "to check (probe, <family>)": key objects (buffers, the shortest
// accepted, the bytes used and wiped), secrets and key lengths, key-handle
// properties and mode selection, KEY_DATA, OPAQUE and AES-wrap blobs,
// duplication and destruction, BCryptEncrypt/BCryptDecrypt (IV, padding,
// sizes, short and larger outputs, in place and overlap), CFB's message
// block length, RC4's stream, GCM/CCM/ChaCha20-Poly1305 with
// BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO and chained calls, XTS-AES's data
// unit and tweak, DESX's key layout, Task 36's KDF keys and asymmetric
// handles at the boundary with Task 38, and error precedence. No verdict and
// no golden: every line is "observe <family>-<key> <values...>" and the
// program exits 0.
//
// Line conventions (as m9_bcrypt_hash_probe's, D583 item 1):
// - NTSTATUSes and flags print in hex ("st=0x..."), an exception as
//   "exc:<code>"; counts and sizes in decimal.
// - Pointers and handles never print. An out-pointer is filled with a
//   pattern before the call and prints as "null", "untouched" or "set"; a
//   handle inside a caller's buffer prints as its offset ("in-buffer:15").
// - Ciphertexts, IVs, tags, MAC contexts and blobs print in hex ("out=",
//   "iv=", "tag=", "mac=") only for fixed public inputs: the inputs of NIST
//   SP 800-38A, SP 800-38C, FIPS 81, SP 800-67, RFC 2268, RFC 6229, RFC
//   3394, RFC 8439, IEEE 1619 (as in NIST CAVP XTS) and the GCM
//   specification, or patterns the program builds (D612 item 3). Above 96
//   bytes a value prints as "len=<n> fnv=<hash>".
// - Output buffers sit inside a guard area filled with 0xCC: "before=" and
//   "past=" count changed guard bytes before and after the buffer,
//   "wrote=" changed bytes inside it.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught), output flushed around each: kgen, kprops, kmode,
// kblob, kwrap, kdup, kdestroy, kat, desx, enc, pad, cfb, rc4, auth, chain,
// xts, kdfkey, asym, prec, thread, then (added for run r2, D613 item 12)
// chain2, kopaque, kmore, (for run r3, D614 items 4 and 6) chain3 and
// kopiv, and hazard (last: stale handles and unmapped memory; it may end
// the process, so "done" may be missing).
// "--skip-<family>" on the command line leaves a family out. bcrypt.dll is
// loaded and its functions resolved at run time.
//
// Run (D612 item 1): m9-iocp-windows with programs=m9_bcrypt_key_probe and
// runner=windows-2025 (build 26100).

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

typedef void *BH;

// BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO (Learn and mingw-w64's bcrypt.h).
typedef struct {
    ULONG cbSize;
    ULONG dwInfoVersion;
    UCHAR *pbNonce;
    ULONG cbNonce;
    UCHAR *pbAuthData;
    ULONG cbAuthData;
    UCHAR *pbTag;
    ULONG cbTag;
    UCHAR *pbMacContext;
    ULONG cbMacContext;
    ULONG cbAAD;
    ULONGLONG cbData;
    ULONG dwFlags;
} AI_;
_Static_assert(sizeof(AI_) == 88, "BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO is 88 bytes on x64");

typedef NTSTATUS(WINAPI *open_fn)(BH *, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *close_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *getp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *setp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *gsk_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *destroy_fn)(BH);
typedef NTSTATUS(WINAPI *crypt_fn)(BH, UCHAR *, ULONG, void *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *export_fn)(BH, BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *import_fn)(BH, BH, const WCHAR *, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *dup_fn)(BH, BH *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *chash_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *gkp_fn)(BH, BH *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *fkp_fn)(BH, ULONG);

static HMODULE hb;
static open_fn pOpen;
static close_fn pClose;
static getp_fn pGet;
static setp_fn pSet;
static gsk_fn pGenKey;
static destroy_fn pDestroyKey;
static crypt_fn pEnc;
static crypt_fn pDec;
static export_fn pExport;
static import_fn pImport;
static dup_fn pDup;
static chash_fn pCreateHash;
static destroy_fn pDestroyHash;
static gkp_fn pGenKeyPair;
static fkp_fn pFinalizeKeyPair;

static int have_core;  // open, close, get, set, genkey, destroykey, encrypt, decrypt

#define PAT_PTR ((void *)0x5A5A5A5A5A5A5A5Aull)
#define PAT_U32 0xA5A5A5A5u

#define F_BLOCK_PADDING 0x1u
#define F_CHAIN 0x1u
#define F_IN_PROGRESS 0x2u

#define KEY_DATA_BLOB_ L"KeyDataBlob"
#define OPAQUE_BLOB L"OpaqueKeyBlob"
#define AES_WRAP_BLOB L"Rfc3565KeyWrapBlob"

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

/// Bytes: hex up to 96 bytes, else "len=<n> fnv=<hash>" ("-" when empty).
static void kv(const char *k, const unsigned char *p, unsigned n) {
    sp(k);
    put_bytes(p, n);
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

/// " <name>=" for a UTF-16 key.
static void kname(const WCHAR *w) {
    out(" ");
    put_name(w, wlen(w));
    out("=");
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

/// "ok=<list>" of the values in [lo, hi] for which bit `i` of `m` is set,
/// as ranges ("16,24-32").
static void klist(const char *k, const unsigned char *okv, unsigned lo, unsigned hi) {
    sp(k);
    int any = 0;
    for (unsigned i = lo; i <= hi; i++) {
        if (!okv[i])
            continue;
        unsigned j = i;
        while (j + 1 <= hi && okv[j + 1])
            j++;
        if (any)
            out(",");
        dec(i);
        if (j > i) {
            out("-");
            dec(j);
        }
        any = 1;
        i = j;
    }
    if (!any)
        out("none");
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
    pGenKey = (gsk_fn)(void *)gp("BCryptGenerateSymmetricKey");
    pDestroyKey = (destroy_fn)(void *)gp("BCryptDestroyKey");
    pEnc = (crypt_fn)(void *)gp("BCryptEncrypt");
    pDec = (crypt_fn)(void *)gp("BCryptDecrypt");
    pExport = (export_fn)(void *)gp("BCryptExportKey");
    pImport = (import_fn)(void *)gp("BCryptImportKey");
    pDup = (dup_fn)(void *)gp("BCryptDuplicateKey");
    pCreateHash = (chash_fn)(void *)gp("BCryptCreateHash");
    pDestroyHash = (destroy_fn)(void *)gp("BCryptDestroyHash");
    pGenKeyPair = (gkp_fn)(void *)gp("BCryptGenerateKeyPair");
    pFinalizeKeyPair = (fkp_fn)(void *)gp("BCryptFinalizeKeyPair");
    have_core = pOpen && pClose && pGet && pSet && pGenKey && pDestroyKey && pEnc && pDec;
}

static int need(const char *fam, int have) {
    if (have_core && have)
        return 1;
    line(fam, "skipped", 0, 0);
    out(" missing-export\n");
    return 0;
}

// ------------------------------------------------------------ algorithms, handles and keys

static const struct {
    const WCHAR *name;
    ULONG keylen;  // a key length the matrix's KeyLengths allows, in bytes
    ULONG block;
} ciphers[] = {
    {L"AES", 16, 16}, {L"3DES", 24, 8}, {L"3DES_112", 16, 8}, {L"XTS-AES", 32, 16},           {L"DESX", 24, 8},
    {L"DES", 8, 8},   {L"RC2", 16, 8},  {L"RC4", 16, 1},      {L"CHACHA20_POLY1305", 32, 1},
};

// Algorithm handles opened by a family, closed at its end (keys made from
// them are destroyed first).
static BH opened[128];
static unsigned nopened;

static BH open_alg(const WCHAR *n, ULONG flags) {
    BH h = 0;
    G(pOpen(&h, n, 0, flags));
    if (!ok())
        return 0;
    if (nopened < N(opened))
        opened[nopened++] = h;
    return h;
}

static void close_all(void) {
    for (unsigned i = 0; i < nopened; i++)
        pClose(opened[i], 0);
    nopened = 0;
}

static NTSTATUS setw(BH h, const WCHAR *p, const WCHAR *v) {
    G(pSet(h, p, (UCHAR *)v, wbytes(v), 0));
    return ge ? (NTSTATUS)ge : gs;
}

static NTSTATUS setd(BH h, const WCHAR *p, ULONG v) {
    static ULONG d;
    d = v;
    G(pSet(h, p, (UCHAR *)&d, 4, 0));
    return ge ? (NTSTATUS)ge : gs;
}

static ULONG get_u32(BH h, const WCHAR *prop) {
    static unsigned char b[8];
    ULONG cb = 0;
    G(pGet(h, prop, b, 4, &cb, 0));
    return ok() && cb == 4 ? u32at(b) : PAT_U32;
}

/// A property read as " k=<value>" (a DWORD in decimal, a string as is) or
/// " k=st:0x...".
static void kprop(const char *k, BH h, const WCHAR *prop, int str) {
    static unsigned char b[512];
    ULONG cb = PAT_U32;
    fill(b, sizeof b, 0);
    G(pGet(h, prop, b, sizeof b - 2, &cb, 0));
    sp(k);
    if (!ok()) {
        out("st:");
        hex(ge ? ge : (ULONG)gs);
        return;
    }
    if (str) {
        put_name((const WCHAR *)b, wlen((const WCHAR *)b));
    } else if (cb == 4) {
        dec(u32at(b));
    } else {
        put_bytes(b, cb == PAT_U32 ? 0 : cb);
    }
}

/// An algorithm handle in `mode` (NULL: the default).
static BH alg_mode(const WCHAR *alg, const WCHAR *mode) {
    BH a = open_alg(alg, 0);
    if (a && mode)
        setw(a, L"ChainingMode", mode);
    return a;
}

/// A provider-allocated key, or 0 (status in gs/ge).
static BH mkkey(BH alg, const void *secret, ULONG cb) {
    BH k = 0;
    if (!alg)
        return 0;
    G(pGenKey(alg, &k, 0, 0, (UCHAR *)secret, cb, 0));
    return ok() ? k : 0;
}

static BH key_of(const WCHAR *alg, const WCHAR *mode, const void *secret, ULONG cb) {
    return mkkey(alg_mode(alg, mode), secret, cb);
}

static void destroy(BH k) {
    if (k && pDestroyKey)
        pDestroyKey(k);
}

// ------------------------------------------------------------ the guard area

static __attribute__((aligned(16))) unsigned char gbuf[8192 + 128];
#define GPAD 32
#define GOUT (gbuf + GPAD)

static void gprep(void) {
    fill(gbuf, sizeof gbuf, 0xCC);
}

/// " before= wrote= past=" for an output of `n` bytes at GOUT.
static void kguard(ULONG n) {
    kd("before", changed_count(gbuf, GPAD, 0xCC));
    kd("wrote", changed_count(GOUT, n, 0xCC));
    kd("past", changed_count(GOUT + n, 32, 0xCC));
}

/// One BCryptEncrypt (dec 0) or BCryptDecrypt (dec 1) into the guard area
/// (cbout < 0: a NULL output): " st= res= [before= wrote= past=] [out=]".
static ULONG xrun(int dec, BH k, const void *in, ULONG cbin, void *pi, UCHAR *iv, ULONG cbiv, long cbout, ULONG fl) {
    gprep();
    ULONG res = PAT_U32;
    UCHAR *o = cbout < 0 ? 0 : GOUT;
    G((dec ? pDec : pEnc)(k, (UCHAR *)in, cbin, pi, iv, cbiv, o, cbout < 0 ? 0 : (ULONG)cbout, &res, fl));
    kst("st");
    kcb("res", res);
    if (cbout >= 0) {
        kguard((ULONG)cbout);
        if (ok() && res != PAT_U32 && res <= (ULONG)cbout)
            kv("out", GOUT, res);
    }
    return ok() ? res : PAT_U32;
}

/// The same with no printing: the output stays at GOUT; returns the result
/// (PAT_U32 on failure, status in gs/ge).
static ULONG xq(int dec, BH k, const void *in, ULONG cbin, void *pi, UCHAR *iv, ULONG cbiv, ULONG cbout, ULONG fl) {
    gprep();
    ULONG res = PAT_U32;
    G((dec ? pDec : pEnc)(k, (UCHAR *)in, cbin, pi, iv, cbiv, GOUT, cbout, &res, fl));
    return ok() ? res : PAT_U32;
}

static void ai_init(AI_ *a, const UCHAR *nonce, ULONG cn, const UCHAR *aad, ULONG cad, UCHAR *tag, ULONG ct) {
    memset(a, 0, sizeof *a);
    a->cbSize = sizeof *a;
    a->dwInfoVersion = 1;
    a->pbNonce = (UCHAR *)nonce;
    a->cbNonce = cn;
    a->pbAuthData = (UCHAR *)aad;
    a->cbAuthData = cad;
    a->pbTag = tag;
    a->cbTag = ct;
}

/// The structure's fields a call may change.
static void kai(const AI_ *a) {
    kd("ai-aad", a->cbAAD);
    kd("ai-data", (long long)a->cbData);
    kx("ai-flags", a->dwFlags);
}

// ------------------------------------------------------------ fixed inputs

static unsigned char pattern[8192];  // pattern[i] = i & 0xFF, built in entry
static unsigned char zero64[4200];
static unsigned char ivbuf[64];
static unsigned char ivref[64];
static unsigned char tagbuf[64];
static unsigned char macbuf[64];
static __attribute__((aligned(16))) unsigned char kobj[8192 + 64];
static __attribute__((aligned(16))) unsigned char kobj2[8192 + 64];
static unsigned char save1[8192];
static unsigned char save2[8192];
static unsigned char blob[1024];
static unsigned char blob2[1024];

// NIST SP 800-38A Appendix F (and SP 800-38B): keys, IV, plaintext.
static const unsigned char a38_k128[16] = {0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6,
                                           0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf, 0x4f, 0x3c};
static const unsigned char a38_k192[24] = {0x8e, 0x73, 0xb0, 0xf7, 0xda, 0x0e, 0x64, 0x52, 0xc8, 0x10, 0xf3, 0x2b,
                                           0x80, 0x90, 0x79, 0xe5, 0x62, 0xf8, 0xea, 0xd2, 0x52, 0x2c, 0x6b, 0x7b};
static const unsigned char a38_k256[32] = {0x60, 0x3d, 0xeb, 0x10, 0x15, 0xca, 0x71, 0xbe, 0x2b, 0x73, 0xae,
                                           0xf0, 0x85, 0x7d, 0x77, 0x81, 0x1f, 0x35, 0x2c, 0x07, 0x3b, 0x61,
                                           0x08, 0xd7, 0x2d, 0x98, 0x10, 0xa3, 0x09, 0x14, 0xdf, 0xf4};
static const unsigned char a38_iv[16] = {0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07,
                                         0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f};
static const unsigned char a38_pt[64] = {
    0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93, 0x17, 0x2a,
    0xae, 0x2d, 0x8a, 0x57, 0x1e, 0x03, 0xac, 0x9c, 0x9e, 0xb7, 0x6f, 0xac, 0x45, 0xaf, 0x8e, 0x51,
    0x30, 0xc8, 0x1c, 0x46, 0xa3, 0x5c, 0xe4, 0x11, 0xe5, 0xfb, 0xc1, 0x19, 0x1a, 0x0a, 0x52, 0xef,
    0xf6, 0x9f, 0x24, 0x45, 0xdf, 0x4f, 0x9b, 0x17, 0xad, 0x2b, 0x41, 0x7b, 0xe6, 0x6c, 0x37, 0x10};

// FIPS 81 Appendix B: key, IV and "Now is the time for all ".
static const unsigned char f81_key[8] = {0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef};
static const unsigned char f81_iv[8] = {0x12, 0x34, 0x56, 0x78, 0x90, 0xab, 0xcd, 0xef};
static const char f81_pt[] = "Now is the time for all ";  // 24 bytes

// NIST SP 800-67 Rev. 2 Appendix B's TDEA example inputs (as typed; slice 2
// checks them against the document, D612 item 3).
static const unsigned char s67_key[24] = {0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x23, 0x45, 0x67, 0x89,
                                          0xab, 0xcd, 0xef, 0x01, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23};
static const char s67_pt[] = "The qufck brown fox jump";  // 24 bytes

// GCM specification (McGrew and Viega) test case 3 and 4 inputs.
static const unsigned char gcm_k3[16] = {0xfe, 0xff, 0xe9, 0x92, 0x86, 0x65, 0x73, 0x1c,
                                         0x6d, 0x6a, 0x8f, 0x94, 0x67, 0x30, 0x83, 0x08};
static const unsigned char gcm_iv3[12] = {0xca, 0xfe, 0xba, 0xbe, 0xfa, 0xce, 0xdb, 0xad, 0xde, 0xca, 0xf8, 0x88};
static const unsigned char gcm_p3[64] = {
    0xd9, 0x31, 0x32, 0x25, 0xf8, 0x84, 0x06, 0xe5, 0xa5, 0x59, 0x09, 0xc5, 0xaf, 0xf5, 0x26, 0x9a,
    0x86, 0xa7, 0xa9, 0x53, 0x15, 0x34, 0xf7, 0xda, 0x2e, 0x4c, 0x30, 0x3d, 0x8a, 0x31, 0x8a, 0x72,
    0x1c, 0x3c, 0x0c, 0x95, 0x95, 0x68, 0x09, 0x53, 0x2f, 0xcf, 0x0e, 0x24, 0x49, 0xa6, 0xb5, 0x25,
    0xb1, 0x6a, 0xed, 0xf5, 0xaa, 0x0d, 0xe6, 0x57, 0xba, 0x63, 0x7b, 0x39, 0x1a, 0xaf, 0xd2, 0x55};
static const unsigned char gcm_a4[20] = {0xfe, 0xed, 0xfa, 0xce, 0xde, 0xad, 0xbe, 0xef, 0xfe, 0xed,
                                         0xfa, 0xce, 0xde, 0xad, 0xbe, 0xef, 0xab, 0xad, 0xda, 0xd2};

// NIST SP 800-38C Appendix C: K and examples C.1 to C.4.
static const unsigned char ccm_k[16] = {0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47,
                                        0x48, 0x49, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f};
static unsigned char ccm_nonce[16];  // 0x10, 0x11, ...: built in entry
static unsigned char ccm_aad[65536];  // pattern 00..ff repeated (C.4); C.1 to C.3 use its first bytes
static unsigned char ccm_pt[32];      // 0x20, 0x21, ...: built in entry

// RFC 8439 §2.8.2.
static unsigned char cc_key[32];  // 0x80..0x9f, built in entry
static const unsigned char cc_nonce[12] = {0x07, 0x00, 0x00, 0x00, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47};
static const unsigned char cc_aad[12] = {0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7};
static const char cc_pt[] = "Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the "
                            "future, sunscreen would be it.";  // 114 bytes

// RFC 3394 §4: the key data (up to 32 bytes) and the KEK (pattern 00..1f).
static const unsigned char kw_data[32] = {0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa,
                                          0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
                                          0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f};

// IEEE 1619-2007 vector 4's keys (vectors 1 and 2 are patterns built here).
static const unsigned char xts_k4[32] = {0x27, 0x18, 0x28, 0x18, 0x28, 0x45, 0x90, 0x45, 0x23, 0x53, 0x60,
                                         0x28, 0x74, 0x71, 0x35, 0x26, 0x31, 0x41, 0x59, 0x26, 0x53, 0x58,
                                         0x97, 0x93, 0x23, 0x84, 0x62, 0x64, 0x33, 0x83, 0x27, 0x95};

// ------------------------------------------------------------ properties

enum { T_DW, T_STR, T_HANDLE, T_TRIPLE, T_DWLIST, T_BLOB, T_MULTI };

static const struct {
    const WCHAR *name;
    int type;
} props[] = {
    {L"ObjectLength", T_DW},       {L"AlgorithmName", T_STR},       {L"ProviderHandle", T_HANDLE},
    {L"BlockLength", T_DW},        {L"KeyLengths", T_TRIPLE},       {L"KeyLength", T_DW},
    {L"KeyObjectLength", T_DW},    {L"KeyStrength", T_DW},          {L"BlockSizeList", T_DWLIST},
    {L"ChainingMode", T_STR},      {L"AuthTagLength", T_TRIPLE},    {L"EffectiveKeyLength", T_DW},
    {L"MessageBlockLength", T_DW}, {L"IV", T_BLOB},                 {L"HashDigestLength", T_DW},
    {L"HashBlockLength", T_DW},    {L"MultiObjectLength", T_MULTI}, {L"IsKeyedHash", T_DW},
    {L"PrimitiveType", T_DW},      {L"PaddingSchemes", T_DW},       {L"SignatureLength", T_DW},
    {L"PublicKeyLength", T_DW},    {L"ParameterSetName", T_STR},    {L"NoSuchProperty", T_BLOB},
};

static __attribute__((aligned(16))) unsigned char pbuf[4096];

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

// ------------------------------------------------------------ kgen

static const WCHAR *modes[] = {L"ChainingModeCBC", L"ChainingModeECB", L"ChainingModeCFB",
                               L"ChainingModeCCM", L"ChainingModeGCM", L"ChainingModeN/A"};

static void fam_kgen(void) {
    if (!need("kgen", 1))
        return;
    static unsigned char okv[100];
    for (unsigned c = 0; c < N(ciphers); c++) {
        const WCHAR *n = ciphers[c].name;
        BH alg = open_alg(n, 0);
        if (!alg) {
            line("kgen", "open", n, 0);
            kst("st");
            nl();
            continue;
        }
        ULONG olen = get_u32(alg, L"ObjectLength");
        BH k = PAT_PTR;
        G(pGenKey(alg, &k, 0, 0, pattern, ciphers[c].keylen, 0));
        line("kgen", "provider", n, 0);
        kd("objlen", olen);
        kst("st");
        kptr("out", k);
        if (ok() && k && k != PAT_PTR) {
            kyn("align16", ((ULONG_PTR)k & 15) == 0);
            kheap(k);
            G(pDestroyKey(k));
            kst("destroy");
        }
        nl();
        // Object buffers (a second destroy only on a caller's buffer, which
        // stays the program's memory).
        static const struct {
            const char *k;
            ULONG off;
            int delta;
        } bufs[] = {{"exact", 0, 0},      {"short1", 0, -1},       {"offset1", 1, 0}, {"offset15", 15, 0},
                    {"len0", 0, -100000}, {"null-len", 0, 0},      {"plus64", 0, 64}};
        for (unsigned b = 0; b < N(bufs) && olen != PAT_U32 && olen <= 4096; b++) {
            ULONG size = bufs[b].delta == -100000 ? 0 : (ULONG)((long)olen + bufs[b].delta);
            int nullbuf = b == 5;
            fill(kobj, sizeof kobj, 0xCC);
            k = PAT_PTR;
            G(pGenKey(alg, &k, nullbuf ? 0 : kobj + bufs[b].off, size, pattern, ciphers[c].keylen, 0));
            line("kgen", "buffer", n, bufs[b].k);
            kd("size", size);
            kst("st");
            kin("handle", k, kobj + bufs[b].off, size + 64);
            if (ok() && k && k != PAT_PTR) {
                kd("used", changed_count(kobj + bufs[b].off, size, 0xCC));
                kd("past", changed_count(kobj + bufs[b].off + size, 32, 0xCC));
                G(pDestroyKey(k));
                kst("destroy");
                kd("zero-after", zero_count(kobj + bufs[b].off, size));
                kd("cc-after", (long long)(size - changed_count(kobj + bufs[b].off, size, 0xCC)));
                if (!nullbuf && size) {
                    G(pDestroyKey(k));
                    kst("again");
                }
            }
            nl();
        }
        // The shortest buffer, aligned and at offset 1.
        for (unsigned off = 0; off < 2 && olen != PAT_U32 && olen <= 4096; off++) {
            ULONG min = PAT_U32, refused = 0;
            for (ULONG s = olen + 1; s-- > 0;) {
                BH kk = 0;
                G(pGenKey(alg, &kk, kobj + off, s, pattern, ciphers[c].keylen, 0));
                if (!ok()) {
                    refused = ge ? ge : (ULONG)gs;
                    break;
                }
                min = s;
                pDestroyKey(kk);
            }
            line("kgen", "min", n, off ? "offset1" : "aligned");
            kcb("min", min);
            kx("refused-st", refused);
            nl();
        }
        // Secret lengths 0 to 80 bytes: which succeed, the KeyLength each
        // reports, and the statuses of the others.
        fill(okv, sizeof okv, 0);
        ULONG st_short = PAT_U32, st_long = PAT_U32;
        for (ULONG len = 0; len <= 80; len++) {
            BH kk = 0;
            G(pGenKey(alg, &kk, 0, 0, pattern, len, 0));
            if (ok()) {
                okv[len] = 1;
                pDestroyKey(kk);
            } else if (len < ciphers[c].keylen) {
                st_short = ge ? ge : (ULONG)gs;
            } else {
                st_long = ge ? ge : (ULONG)gs;
            }
        }
        line("kgen", "lengths", n, 0);
        klist("ok", okv, 0, 80);
        kx("st-below", st_short);
        kx("st-above", st_long);
        nl();
        // Each accepted length: KeyLength, KeyStrength, and the exported key
        // data's length (a truncated secret shows here).
        for (ULONG len = 0; len <= 80; len++) {
            if (!okv[len])
                continue;
            BH kk = mkkey(alg, pattern, len);
            if (!kk)
                continue;
            line("kgen", "secret", n, 0);
            kd("len", len);
            kprop("keylen", kk, L"KeyLength", 0);
            kprop("strength", kk, L"KeyStrength", 0);
            ULONG r = PAT_U32;
            G(pExport ? pExport(kk, 0, KEY_DATA_BLOB_, blob, sizeof blob, &r, 0) : 0xC0000002);
            kst("export");
            if (ok() && r >= 12) {
                kd("cbkeydata", u32at(blob + 8));
                kyn("prefix", bytes_eq(blob + 12, pattern, u32at(blob + 8) <= 80 ? u32at(blob + 8) : 0));
            }
            nl();
            pDestroyKey(kk);
        }
        // NULL secret and flags.
        line("kgen", "args", n, 0);
        k = PAT_PTR;
        G(pGenKey(alg, &k, 0, 0, 0, 0, 0));
        kst("null0");
        if (ok() && k && k != PAT_PTR)
            pDestroyKey(k);
        k = PAT_PTR;
        G(pGenKey(alg, &k, 0, 0, 0, ciphers[c].keylen, 0));
        kst("null-len");
        static const ULONG fl[] = {1, 2, 8, 0x80000000u};
        for (unsigned f = 0; f < N(fl); f++) {
            k = PAT_PTR;
            G(pGenKey(alg, &k, 0, 0, pattern, ciphers[c].keylen, fl[f]));
            sp("flags");
            hex(fl[f]);
            out(":");
            hex(ge ? ge : (ULONG)gs);
            if (ok() && k && k != PAT_PTR)
                pDestroyKey(k);
        }
        k = PAT_PTR;
        G(pGenKey(alg, 0, 0, 0, pattern, ciphers[c].keylen, 0));
        kst("out-null");
        nl();
    }
    // Weak and parity-only DES and 3DES keys (FIPS 81's key with its parity
    // bits flipped), compared by one ECB block.
    {
        static const unsigned char weak[][8] = {{0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01},
                                                {0xfe, 0xfe, 0xfe, 0xfe, 0xfe, 0xfe, 0xfe, 0xfe},
                                                {0x01, 0xfe, 0x01, 0xfe, 0x01, 0xfe, 0x01, 0xfe},
                                                {0x00, 0x22, 0x44, 0x66, 0x88, 0xaa, 0xcc, 0xee}};
        static const char *wn[] = {"weak-0101", "weak-fefe", "semiweak-01fe", "f81-parity-flipped"};
        BH des = alg_mode(L"DES", L"ChainingModeECB");
        BH ref = mkkey(des, f81_key, 8);
        unsigned char r0[8];
        int have_ref = ref && xq(0, ref, f81_pt, 8, 0, 0, 0, 8, 0) == 8;
        if (have_ref)
            cp_(r0, GOUT, 8);
        for (unsigned i = 0; i < N(weak); i++) {
            BH k = mkkey(des, weak[i], 8);
            line("kgen", "des-key", 0, wn[i]);
            kst("st");
            if (k) {
                ULONG r = xq(0, k, f81_pt, 8, 0, 0, 0, 8, 0);
                kst("enc");
                if (r == 8) {
                    kv("out", GOUT, 8);
                    if (i == 3 && have_ref)
                        kyn("same-as-f81-key", bytes_eq(GOUT, r0, 8));
                }
                destroy(k);
            }
            nl();
        }
        destroy(ref);
        // 3DES whose three keys are equal (DES) and whose K1 == K2.
        BH t = alg_mode(L"3DES", L"ChainingModeECB");
        static unsigned char k3[24];
        for (int i = 0; i < 3; i++)
            cp_(k3 + 8 * i, f81_key, 8);
        BH k = mkkey(t, k3, 24);
        line("kgen", "3des-key", 0, "k1-k2-k3-equal");
        kst("st");
        if (k) {
            ULONG r = xq(0, k, f81_pt, 8, 0, 0, 0, 8, 0);
            kst("enc");
            if (r == 8 && have_ref)
                kyn("same-as-des", bytes_eq(GOUT, r0, 8));
            destroy(k);
        }
        nl();
        cp_(k3, s67_key, 24);
        cp_(k3 + 8, s67_key, 8);
        k = mkkey(t, k3, 24);
        line("kgen", "3des-key", 0, "k1-k2-equal");
        kst("st");
        destroy(k);
        nl();
    }
    // Pseudo-handles.
    static const ULONG_PTR ph[] = {0x71,  0x141, 0x151, 0x161, 0x171, 0x181, 0x191, 0x1a1, 0x1b1, 0x1c1, 0x1d1,
                                   0x1e1, 0x1f1, 0x201, 0x211, 0x221, 0x231, 0x241, 0x251, 0x261, 0x271, 0x381,
                                   0x3a1};
    static const ULONG phlen[] = {16, 24, 24, 24, 16, 16, 16, 16, 16, 16, 16, 16, 8, 8, 8, 24, 24, 24, 16, 16, 16, 32, 32};
    for (unsigned i = 0; i < N(ph); i++) {
        BH k = PAT_PTR;
        G(pGenKey((BH)ph[i], &k, 0, 0, pattern, phlen[i], 0));
        line("kgen", "pseudo", 0, numx(ph[i]));
        kst("st");
        if (ok() && k && k != PAT_PTR) {
            kprop("mode", k, L"ChainingMode", 1);
            kprop("alg", k, L"AlgorithmName", 1);
            ULONG cb = 0;
            G(pGet(k, L"ProviderHandle", pbuf, 8, &cb, 0));
            kst("prov-st");
            if (ok())
                ks("prov", ptrat(pbuf) == ph[i] ? "same-as-pseudo" : ptrat(pbuf) ? "other" : "null");
            kprop("objlen", k, L"ObjectLength", 0);
            pDestroyKey(k);
        }
        nl();
    }
    // Wrong handles.
    line("kgen", "handles", 0, 0);
    BH k = PAT_PTR;
    G(pGenKey(0, &k, 0, 0, pattern, 16, 0));
    kst("null");
    BH sha = open_alg(L"SHA256", 0);
    G(pGenKey(sha, &k, 0, 0, pattern, 16, 0));
    kst("sha256");
    BH rsa = open_alg(L"RSA", 0);
    G(pGenKey(rsa, &k, 0, 0, pattern, 16, 0));
    kst("rsa");
    BH ecdh = open_alg(L"ECDH_P256", 0);
    G(pGenKey(ecdh, &k, 0, 0, pattern, 16, 0));
    kst("ecdh-p256");
    BH rng = open_alg(L"RNG", 0);
    G(pGenKey(rng, &k, 0, 0, pattern, 16, 0));
    kst("rng");
    BH aes = open_alg(L"AES", 0);
    BH ka = mkkey(aes, pattern, 16);
    G(pGenKey(ka, &k, 0, 0, pattern, 16, 0));
    kst("key-as-alg");
    destroy(ka);
    nl();
    close_all();
}

// ------------------------------------------------------------ kprops

static void props_of(const char *tag, BH k, BH alg) {
    for (unsigned p = 0; p < N(props); p++)
        prop_line("kprops", tag, p, k, alg);
}

static void fam_kprops(void) {
    if (!need("kprops", 1))
        return;
    static char tagb[64];
    for (unsigned c = 0; c < N(ciphers); c++) {
        BH alg = open_alg(ciphers[c].name, 0);
        BH k = mkkey(alg, pattern, ciphers[c].keylen);
        if (!k) {
            line("kprops", "key", ciphers[c].name, 0);
            kst("st");
            nl();
            continue;
        }
        unsigned n = 0;
        for (const WCHAR *w = ciphers[c].name; *w && n < 40; w++)
            tagb[n++] = (char)*w;
        tagb[n] = 0;
        props_of(tagb, k, alg);
        destroy(k);
    }
    // AES keys in the other modes and with the other key lengths, and a
    // key from the GCM pseudo-handle.
    static const struct {
        const char *tag;
        const WCHAR *mode;
        ULONG len;
    } ak[] = {{"AES-ECB", L"ChainingModeECB", 16}, {"AES-CFB", L"ChainingModeCFB", 16},
              {"AES-CCM", L"ChainingModeCCM", 16}, {"AES-GCM", L"ChainingModeGCM", 16},
              {"AES-192", 0, 24},                   {"AES-256", 0, 32},
              {"DES-CFB", 0, 8},                    {"RC2-ECB", L"ChainingModeECB", 5}};
    for (unsigned i = 0; i < N(ak); i++) {
        const WCHAR *an = i == 6 ? L"DES" : i == 7 ? L"RC2" : L"AES";
        BH alg = alg_mode(an, i == 6 ? L"ChainingModeCFB" : ak[i].mode);
        BH k = mkkey(alg, pattern, ak[i].len);
        if (!k) {
            line("kprops", "key", 0, ak[i].tag);
            kst("st");
            nl();
            continue;
        }
        props_of(ak[i].tag, k, alg);
        destroy(k);
    }
    BH k = 0;
    G(pGenKey((BH)0x1e1, &k, 0, 0, pattern, 16, 0));
    if (ok() && k) {
        props_of("pseudo-AES-GCM", k, (BH)0x1e1);
        destroy(k);
    }
    close_all();
}

// ------------------------------------------------------------ kmode

static void fam_kmode(void) {
    if (!need("kmode", 1))
        return;
    // ObjectLength on the algorithm handle in each AES mode, and keys made
    // in 654-byte buffers in GCM.
    BH aes = open_alg(L"AES", 0);
    line("kmode", "alg-objlen", 0, "AES");
    for (unsigned m = 0; m < N(modes); m++) {
        NTSTATUS s = setw(aes, L"ChainingMode", modes[m]);
        sp("set");
        put_name(modes[m] + 12, wlen(modes[m] + 12));
        out(":");
        hex((ULONG)s);
        kd("objlen", get_u32(aes, L"ObjectLength"));
    }
    nl();
    setw(aes, L"ChainingMode", L"ChainingModeGCM");
    static const ULONG gsz[] = {654, 655, 3000, 3232, 3240, 3262};
    line("kmode", "gcm-buffer", 0, 0);
    for (unsigned i = 0; i < N(gsz); i++) {
        BH k = PAT_PTR;
        G(pGenKey(aes, &k, kobj, gsz[i], pattern, 16, 0));
        sp("size");
        dec(gsz[i]);
        out(":");
        hex(ge ? ge : (ULONG)gs);
        if (ok() && k != PAT_PTR)
            pDestroyKey(k);
    }
    nl();
    // A CBC key in a 654-byte buffer switched to GCM on the key.
    setw(aes, L"ChainingMode", L"ChainingModeCBC");
    BH k = PAT_PTR;
    fill(kobj, sizeof kobj, 0xCC);
    G(pGenKey(aes, &k, kobj, 654, pattern, 16, 0));
    line("kmode", "cbc-key-to-gcm", 0, 0);
    kst("gen");
    if (ok() && k != PAT_PTR) {
        kd("used", changed_count(kobj, 654, 0xCC));
        NTSTATUS s = setw(k, L"ChainingMode", L"ChainingModeGCM");
        kx("set", (ULONG)s);
        kprop("mode", k, L"ChainingMode", 1);
        kprop("objlen", k, L"ObjectLength", 0);
        kd("used-after", changed_count(kobj, 654, 0xCC));
        kd("past-after", changed_count(kobj + 654, 64, 0xCC));
        // A GCM encryption on it (GCM test case 2's shape with this key).
        static AI_ ai;
        ai_init(&ai, gcm_iv3, 12, 0, 0, tagbuf, 16);
        ULONG r = xq(0, k, zero64, 16, &ai, 0, 0, 16, 0);
        kst("gcm-enc");
        if (r == 16)
            kv("tag", tagbuf, 16);
        pDestroyKey(k);
    }
    nl();
    // Does a mode set on the algorithm handle after the key was made reach
    // the key? Compared by one block without an IV.
    BH a2 = open_alg(L"AES", 0);
    BH kc = mkkey(a2, a38_k128, 16);
    setw(a2, L"ChainingMode", L"ChainingModeECB");
    BH ke = mkkey(a2, a38_k128, 16);
    line("kmode", "alg-change-after-key", 0, 0);
    kprop("key-mode", kc, L"ChainingMode", 1);
    kprop("alg-mode", a2, L"ChainingMode", 1);
    if (kc && ke) {
        fill(ivbuf, 16, 0);
        ULONG r1 = xq(0, kc, a38_pt, 16, 0, ivbuf, 16, 16, 0);
        cp_(save1, GOUT, 16);
        ULONG r2 = xq(0, ke, a38_pt, 16, 0, 0, 0, 16, 0);
        kyn("zero-iv-cbc-equals-ecb", r1 == 16 && r2 == 16 && bytes_eq(save1, GOUT, 16));
    }
    destroy(kc);
    destroy(ke);
    nl();
    // ChainingMode set on keys of each algorithm.
    static const WCHAR *more[] = {L"ChainingModeKWP", L"ChainingModeXYZ", L"chainingmodecbc"};
    for (unsigned c = 0; c < N(ciphers); c++) {
        BH alg = open_alg(ciphers[c].name, 0);
        BH kk = mkkey(alg, pattern, ciphers[c].keylen);
        line("kmode", "key-mode", ciphers[c].name, 0);
        if (!kk) {
            kst("gen");
            nl();
            continue;
        }
        for (unsigned m = 0; m < N(modes) + N(more); m++) {
            const WCHAR *mv = m < N(modes) ? modes[m] : more[m - N(modes)];
            NTSTATUS s = setw(kk, L"ChainingMode", mv);
            sp("set");
            put_name(mv + 12, wlen(mv + 12));
            out(":");
            hex((ULONG)s);
            kprop("read", kk, L"ChainingMode", 1);
        }
        nl();
        destroy(kk);
    }
    // MessageBlockLength on keys.
    static const ULONG mbl[] = {0, 1, 2, 8, 15, 16, 17, 32, 512, 4096};
    static const struct {
        const char *tag;
        const WCHAR *alg;
        const WCHAR *mode;
        ULONG len;
    } mk[] = {{"aes-cbc", L"AES", 0, 16},           {"aes-cfb", L"AES", L"ChainingModeCFB", 16},
              {"aes-gcm", L"AES", L"ChainingModeGCM", 16}, {"des-cfb", L"DES", L"ChainingModeCFB", 8},
              {"rc4", L"RC4", 0, 16},               {"xts", L"XTS-AES", 0, 32},
              {"chacha", L"CHACHA20_POLY1305", 0, 32}};
    for (unsigned i = 0; i < N(mk); i++) {
        BH kk = key_of(mk[i].alg, mk[i].mode, pattern, mk[i].len);
        line("kmode", "msgblock", 0, mk[i].tag);
        kprop("initial", kk, L"MessageBlockLength", 0);
        for (unsigned v = 0; v < N(mbl) && kk; v++) {
            NTSTATUS s = setd(kk, L"MessageBlockLength", mbl[v]);
            sp("set");
            dec(mbl[v]);
            out(":");
            hex((ULONG)s);
            kprop("read", kk, L"MessageBlockLength", 0);
        }
        if (kk) {
            static ULONG two[2] = {1, 0};
            G(pSet(kk, L"MessageBlockLength", (UCHAR *)two, 2, 0));
            kst("size2");
            G(pSet(kk, L"MessageBlockLength", (UCHAR *)two, 8, 0));
            kst("size8");
        }
        nl();
        destroy(kk);
    }
    // The CFB message block length the key inherits from its algorithm
    // handle.
    {
        BH a = alg_mode(L"AES", L"ChainingModeCFB");
        NTSTATUS s = setd(a, L"MessageBlockLength", 1);
        BH kk = mkkey(a, pattern, 16);
        line("kmode", "msgblock-inherit", 0, "aes-alg-1");
        kx("alg-set", (ULONG)s);
        kprop("key", kk, L"MessageBlockLength", 0);
        destroy(kk);
        setw(a, L"ChainingMode", L"ChainingModeCBC");
        kk = mkkey(a, pattern, 16);
        kprop("key-made-in-cbc", kk, L"MessageBlockLength", 0);
        destroy(kk);
        nl();
    }
    // EffectiveKeyLength on RC2 keys (and on an AES key).
    {
        static const ULONG ev[] = {0, 8, 16, 40, 63, 64, 128, 129, 1024, 1025};
        BH kk = key_of(L"RC2", 0, pattern, 16);
        line("kmode", "effkeylen", 0, "rc2");
        kprop("initial", kk, L"EffectiveKeyLength", 0);
        for (unsigned v = 0; v < N(ev) && kk; v++) {
            NTSTATUS s = setd(kk, L"EffectiveKeyLength", ev[v]);
            sp("set");
            dec(ev[v]);
            out(":");
            hex((ULONG)s);
            kprop("read", kk, L"EffectiveKeyLength", 0);
        }
        nl();
        destroy(kk);
        BH a = open_alg(L"RC2", 0);
        setd(a, L"EffectiveKeyLength", 40);
        kk = mkkey(a, pattern, 16);
        line("kmode", "effkeylen", 0, "rc2-alg-40");
        kprop("key", kk, L"EffectiveKeyLength", 0);
        kprop("keylen", kk, L"KeyLength", 0);
        kprop("strength", kk, L"KeyStrength", 0);
        nl();
        destroy(kk);
        kk = key_of(L"AES", 0, pattern, 16);
        line("kmode", "effkeylen", 0, "aes");
        kx("set", (ULONG)setd(kk, L"EffectiveKeyLength", 64));
        nl();
        destroy(kk);
    }
    // The IV property on keys.
    {
        static const struct {
            const char *tag;
            const WCHAR *alg;
            const WCHAR *mode;
            ULONG len;
        } ik[] = {{"aes-cbc", L"AES", 0, 16},     {"aes-ecb", L"AES", L"ChainingModeECB", 16},
                  {"aes-gcm", L"AES", L"ChainingModeGCM", 16}, {"des-cbc", L"DES", 0, 8},
                  {"rc4", L"RC4", 0, 16},         {"xts", L"XTS-AES", 0, 32},
                  {"chacha", L"CHACHA20_POLY1305", 0, 32}};
        static const ULONG il[] = {0, 1, 8, 12, 15, 16, 17, 32};
        for (unsigned i = 0; i < N(ik); i++) {
            BH kk = key_of(ik[i].alg, ik[i].mode, pattern, ik[i].len);
            line("kmode", "iv", 0, ik[i].tag);
            kprop("initial", kk, L"IV", 0);
            for (unsigned v = 0; v < N(il) && kk; v++) {
                G(pSet(kk, L"IV", (UCHAR *)a38_iv, il[v], 0));
                sp("set");
                dec(il[v]);
                out(":");
                hex(ge ? ge : (ULONG)gs);
                kprop("read", kk, L"IV", 0);
            }
            if (kk) {
                G(pSet(kk, L"IV", 0, 16, 0));
                kst("null16");
                G(pSet(kk, L"IV", (UCHAR *)a38_iv, 16, 1));
                kst("flags1");
            }
            nl();
            destroy(kk);
        }
    }
    // Read-only and unknown names, AuthTagLength, flags, NULL name.
    {
        static const WCHAR *ro[] = {L"KeyLength", L"KeyStrength", L"ObjectLength", L"BlockLength",
                                    L"AlgorithmName", L"KeyLengths", L"AuthTagLength", L"ProviderHandle",
                                    L"NoSuchProperty", L"chainingmode"};
        static const struct {
            const char *tag;
            const WCHAR *mode;
        } rk[] = {{"aes-cbc", 0}, {"aes-gcm", L"ChainingModeGCM"}};
        for (unsigned i = 0; i < N(rk); i++) {
            BH kk = key_of(L"AES", rk[i].mode, pattern, 16);
            line("kmode", "readonly", 0, rk[i].tag);
            for (unsigned p = 0; p < N(ro) && kk; p++) {
                static ULONG v4[4] = {16, 16, 16, 16};
                G(pSet(kk, ro[p], (UCHAR *)v4, 4, 0));
                kname(ro[p]);
                hex(ge ? ge : (ULONG)gs);
            }
            if (kk) {
                G(pSet(kk, 0, (UCHAR *)L"ChainingModeECB", 32, 0));
                kst("null-name");
                G(pSet(kk, L"ChainingMode", (UCHAR *)L"ChainingModeECB", 32, 1));
                kst("mode-flags1");
                G(pSet(kk, L"ChainingMode", 0, 32, 0));
                kst("mode-null");
                G(pSet(kk, L"ChainingMode", (UCHAR *)L"ChainingModeECB", 0, 0));
                kst("mode-len0");
                G(pSet(kk, L"ChainingMode", (UCHAR *)L"ChainingModeECB", 30, 0));
                kst("mode-no-nul");
                kprop("mode", kk, L"ChainingMode", 1);
            }
            nl();
            destroy(kk);
        }
    }
    // Keys from pseudo-handles: can the key change its mode?
    {
        static const ULONG_PTR ph[] = {0x1a1, 0x1e1, 0x71};
        for (unsigned i = 0; i < N(ph); i++) {
            BH kk = 0;
            G(pGenKey((BH)ph[i], &kk, 0, 0, pattern, 16, 0));
            line("kmode", "pseudo-key", 0, numx(ph[i]));
            kst("gen");
            if (ok() && kk) {
                kx("set-ecb", (ULONG)setw(kk, L"ChainingMode", L"ChainingModeECB"));
                kprop("mode", kk, L"ChainingMode", 1);
                kx("set-gcm", (ULONG)setw(kk, L"ChainingMode", L"ChainingModeGCM"));
                kprop("mode-after", kk, L"ChainingMode", 1);
                kx("set-msgblock1", (ULONG)setd(kk, L"MessageBlockLength", 1));
                pDestroyKey(kk);
            }
            nl();
        }
    }
    close_all();
}

// ------------------------------------------------------------ kblob

static ULONG exp_q(BH k, BH ek, const WCHAR *type, UCHAR *o, ULONG cb) {
    ULONG r = PAT_U32;
    G(pExport(k, ek, type, o, cb, &r, 0));
    return r;
}

static void fam_kblob(void) {
    if (!need("kblob", pExport && pImport))
        return;
    // KEY_DATA_BLOB and OPAQUE_KEY_BLOB export for each algorithm.
    for (unsigned c = 0; c < N(ciphers); c++) {
        const WCHAR *n = ciphers[c].name;
        BH alg = open_alg(n, 0);
        BH k = mkkey(alg, pattern, ciphers[c].keylen);
        if (!k)
            continue;
        static const WCHAR *types[] = {KEY_DATA_BLOB_, OPAQUE_BLOB};
        static const char *tn[] = {"keydata", "opaque"};
        for (unsigned t = 0; t < 2; t++) {
            line("kblob", tn[t], n, 0);
            ULONG q = exp_q(k, 0, types[t], 0, 0);
            kst("q");
            kcb("q-res", q);
            if (ok() && q != PAT_U32 && q <= 900) {
                fill(blob, sizeof blob, 0xCC);
                ULONG r = exp_q(k, 0, types[t], blob, q);
                kst("x");
                kcb("x-res", r);
                if (ok() && r <= q) {
                    if (t == 0 && r >= 12) {
                        kx("magic", u32at(blob));
                        kd("version", u32at(blob + 4));
                        kd("cbkeydata", u32at(blob + 8));
                        kyn("keybytes-same", u32at(blob + 8) == ciphers[c].keylen &&
                                                 bytes_eq(blob + 12, pattern, ciphers[c].keylen));
                    }
                    kv("blob", blob, r);
                    cp_(save1, blob, r);
                }
                fill(blob, sizeof blob, 0xCC);
                ULONG s = exp_q(k, 0, types[t], blob, q - 1);
                kst("s");
                kcb("s-res", s);
                ks("s-written", written(blob, q - 1, 0xCC));
                fill(blob, sizeof blob, 0xCC);
                ULONG b = exp_q(k, 0, types[t], blob, q + 16);
                kst("b");
                kcb("b-res", b);
                ks("b-past", written(blob + q, 16, 0xCC));
                // Again after a mode change and with the IV property set.
                if (c <= 6) {
                    setw(k, L"ChainingMode", L"ChainingModeECB");
                    G(pSet(k, L"IV", (UCHAR *)a38_iv, ciphers[c].block, 0));
                    ULONG r2 = exp_q(k, 0, types[t], blob2, sizeof blob2);
                    kst("after-mode-st");
                    if (ok())
                        kyn("after-mode-same", r2 == q && bytes_eq(blob2, save1, q));
                    setw(k, L"ChainingMode", L"ChainingModeCBC");
                }
                // A second key with the same secret.
                BH k2 = mkkey(alg, pattern, ciphers[c].keylen);
                ULONG r3 = k2 ? exp_q(k2, 0, types[t], blob2, sizeof blob2) : PAT_U32;
                kyn("second-key-same", r3 == q && bytes_eq(blob2, save1, q));
                destroy(k2);
                // Round trip: import and compare one block of output.
                BH ki = PAT_PTR;
                G(pImport(alg, 0, types[t], &ki, 0, 0, save1, q, 0));
                kst("import");
                if (ok() && ki && ki != PAT_PTR) {
                    ULONG bl = ciphers[c].block < 16 ? 16 : ciphers[c].block;
                    if (c == 3)
                        bl = 0;  // XTS needs a data unit (family xts)
                    if (c == 8)
                        bl = 0;  // ChaCha needs its structure (family auth)
                    BH kf = bl ? mkkey(alg, pattern, ciphers[c].keylen) : 0;
                    if (kf) {
                        fill(ivbuf, 16, 0);
                        ULONG r4 = xq(0, kf, pattern, bl, 0, c == 7 ? 0 : ivbuf, c == 7 ? 0 : ciphers[c].block, bl, 0);
                        cp_(save2, GOUT, bl);
                        fill(ivbuf, 16, 0);
                        ULONG r5 = xq(0, ki, pattern, bl, 0, c == 7 ? 0 : ivbuf, c == 7 ? 0 : ciphers[c].block, bl, 0);
                        kyn("import-encrypts-same", r4 == bl && r5 == bl && bytes_eq(save2, GOUT, bl));
                        destroy(kf);
                    }
                    kprop("import-mode", ki, L"ChainingMode", 1);
                    pDestroyKey(ki);
                }
            }
            nl();
        }
        destroy(k);
    }
    // KEY_DATA_BLOB import variants on AES (and the other algorithms' key
    // lengths).
    BH aes = open_alg(L"AES", 0);
    static const struct {
        const char *k;
        ULONG magic, version, cbkey, cbinput;
        int nullin;
    } iv_[] = {{"good16", 0x4d42444b, 1, 16, 28, 0},      {"good24", 0x4d42444b, 1, 24, 36, 0},
               {"good32", 0x4d42444b, 1, 32, 44, 0},      {"magic0", 0, 1, 16, 28, 0},
               {"magic-swapped", 0x4b44424d, 1, 16, 28, 0}, {"version0", 0x4d42444b, 0, 16, 28, 0},
               {"version2", 0x4d42444b, 2, 16, 28, 0},    {"cbkey15-input28", 0x4d42444b, 1, 15, 28, 0},
               {"cbkey17-input28", 0x4d42444b, 1, 17, 28, 0}, {"trailing4", 0x4d42444b, 1, 16, 32, 0},
               {"input27", 0x4d42444b, 1, 16, 27, 0},     {"input11", 0x4d42444b, 1, 16, 11, 0},
               {"input12-cb0", 0x4d42444b, 1, 0, 12, 0},  {"cbkey20-input32", 0x4d42444b, 1, 20, 32, 0},
               {"cbkey64-input76", 0x4d42444b, 1, 64, 76, 0}, {"null-input", 0x4d42444b, 1, 16, 28, 1},
               {"cbkey-huge", 0x4d42444b, 1, 0xfffffff0u, 28, 0}};
    for (unsigned i = 0; i < N(iv_); i++) {
        fill(blob, sizeof blob, 0);
        ((ULONG *)blob)[0] = iv_[i].magic;
        ((ULONG *)blob)[1] = iv_[i].version;
        ((ULONG *)blob)[2] = iv_[i].cbkey;
        cp_(blob + 12, pattern, 64);
        BH ki = PAT_PTR;
        G(pImport(aes, 0, KEY_DATA_BLOB_, &ki, 0, 0, iv_[i].nullin ? 0 : blob, iv_[i].cbinput, 0));
        line("kblob", "import", 0, iv_[i].k);
        kst("st");
        kptr("out", ki);
        if (ok() && ki && ki != PAT_PTR) {
            kprop("keylen", ki, L"KeyLength", 0);
            pDestroyKey(ki);
        }
        nl();
    }
    // Other arguments of BCryptImportKey.
    {
        fill(blob, sizeof blob, 0);
        ((ULONG *)blob)[0] = 0x4d42444b;
        ((ULONG *)blob)[1] = 1;
        ((ULONG *)blob)[2] = 16;
        cp_(blob + 12, pattern, 16);
        BH other = mkkey(aes, pattern, 16);
        line("kblob", "import-args", 0, 0);
        BH ki = PAT_PTR;
        G(pImport(aes, other, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 0));
        kst("with-import-key");
        if (ok() && ki != PAT_PTR)
            pDestroyKey(ki);
        static const WCHAR *bt[] = {L"keydatablob", L"KeyDataBlob ", L"Foo", L"", L"PUBLICBLOB", L"PRIVATEBLOB",
                                    L"RSAPUBLICBLOB", L"LEGACY_RSAPRIVATE_BLOB", AES_WRAP_BLOB, OPAQUE_BLOB};
        static const char *btn[] = {"lower", "trailing-space", "foo", "empty", "public", "private",
                                    "rsapublic", "legacy-rsa", "aes-wrap-no-kek", "opaque-of-keydata"};
        for (unsigned t = 0; t < N(bt); t++) {
            ki = PAT_PTR;
            G(pImport(aes, 0, bt[t], &ki, 0, 0, blob, 28, 0));
            sp(btn[t]);
            hex(ge ? ge : (ULONG)gs);
            if (ok() && ki != PAT_PTR)
                pDestroyKey(ki);
        }
        ki = PAT_PTR;
        G(pImport(aes, 0, 0, &ki, 0, 0, blob, 28, 0));
        kst("null-type");
        G(pImport(aes, 0, KEY_DATA_BLOB_, 0, 0, 0, blob, 28, 0));
        kst("null-out");
        ki = PAT_PTR;
        G(pImport(aes, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 1));
        kst("flags1");
        if (ok() && ki != PAT_PTR)
            pDestroyKey(ki);
        ki = PAT_PTR;
        G(pImport(aes, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 8));
        kst("flags8");
        if (ok() && ki != PAT_PTR)
            pDestroyKey(ki);
        ki = PAT_PTR;
        G(pImport(0, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 0));
        kst("null-alg");
        G(pImport((BH)0x1a1, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 0));
        kst("pseudo-aes-cbc");
        if (ok() && ki != PAT_PTR) {
            kprop("pseudo-mode", ki, L"ChainingMode", 1);
            pDestroyKey(ki);
        }
        ki = PAT_PTR;
        G(pImport(other, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 0));
        kst("key-as-alg");
        nl();
        destroy(other);
        // Object buffers for the import.
        ULONG olen = get_u32(aes, L"ObjectLength");
        static const struct {
            const char *k;
            int delta;
            int nullbuf;
        } ob[] = {{"exact", 0, 0}, {"short1", -1, 0}, {"null-len", 0, 1}, {"len0", -100000, 0}};
        line("kblob", "import-buffer", 0, 0);
        for (unsigned b = 0; b < N(ob); b++) {
            ULONG size = ob[b].delta == -100000 ? 0 : (ULONG)((long)olen + ob[b].delta);
            fill(kobj, sizeof kobj, 0xCC);
            ki = PAT_PTR;
            G(pImport(aes, 0, KEY_DATA_BLOB_, &ki, ob[b].nullbuf ? 0 : kobj, size, blob, 28, 0));
            sp(ob[b].k);
            hex(ge ? ge : (ULONG)gs);
            if (ok() && ki != PAT_PTR) {
                out(":used:");
                dec(changed_count(kobj, size, 0xCC));
                pDestroyKey(ki);
            }
        }
        ULONG min = PAT_U32;
        for (ULONG s = olen + 1; s-- > 0;) {
            BH kk = 0;
            G(pImport(aes, 0, KEY_DATA_BLOB_, &kk, kobj, s, blob, 28, 0));
            if (!ok())
                break;
            min = s;
            pDestroyKey(kk);
        }
        kcb("min", min);
        nl();
    }
    // Every algorithm's import of key data of each length 0 to 80.
    static unsigned char okv[100];
    for (unsigned c = 0; c < N(ciphers); c++) {
        BH alg = open_alg(ciphers[c].name, 0);
        fill(okv, sizeof okv, 0);
        ULONG st_other = PAT_U32;
        for (ULONG len = 0; len <= 80; len++) {
            ((ULONG *)blob)[0] = 0x4d42444b;
            ((ULONG *)blob)[1] = 1;
            ((ULONG *)blob)[2] = len;
            cp_(blob + 12, pattern, 80);
            BH ki = 0;
            G(pImport(alg, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 12 + len, 0));
            if (ok()) {
                okv[len] = 1;
                pDestroyKey(ki);
            } else {
                st_other = ge ? ge : (ULONG)gs;
            }
        }
        line("kblob", "import-lengths", ciphers[c].name, 0);
        klist("ok", okv, 0, 80);
        kx("st-other", st_other);
        nl();
    }
    // OPAQUE_BLOB blobs: tampered, truncated, across algorithms.
    {
        BH k = mkkey(aes, pattern, 16);
        ULONG q = k ? exp_q(k, 0, OPAQUE_BLOB, blob, sizeof blob) : PAT_U32;
        line("kblob", "opaque-import", 0, 0);
        kcb("len", q);
        if (q != PAT_U32 && q >= 16 && q <= 900) {
            static const int pos[] = {0, 4, 8, 12, 16, -1};
            for (unsigned i = 0; i < N(pos); i++) {
                cp_(blob2, blob, q);
                ULONG at = pos[i] < 0 ? q - 1 : (ULONG)pos[i];
                blob2[at] ^= 0x01;
                BH ki = PAT_PTR;
                G(pImport(aes, 0, OPAQUE_BLOB, &ki, 0, 0, blob2, q, 0));
                sp("flip");
                dec(at);
                out(":");
                hex(ge ? ge : (ULONG)gs);
                if (ok() && ki != PAT_PTR) {
                    out(":keylen:");
                    dec(get_u32(ki, L"KeyLength"));
                    pDestroyKey(ki);
                }
            }
            BH ki = PAT_PTR;
            G(pImport(aes, 0, OPAQUE_BLOB, &ki, 0, 0, blob, q - 1, 0));
            kst("truncated");
            if (ok() && ki != PAT_PTR)
                pDestroyKey(ki);
            ki = PAT_PTR;
            G(pImport(aes, 0, OPAQUE_BLOB, &ki, 0, 0, blob, q + 4, 0));
            kst("longer");
            if (ok() && ki != PAT_PTR)
                pDestroyKey(ki);
            static const WCHAR *other[] = {L"DES", L"3DES", L"RC4", L"XTS-AES", L"CHACHA20_POLY1305"};
            for (unsigned o = 0; o < N(other); o++) {
                BH oa = open_alg(other[o], 0);
                ki = PAT_PTR;
                G(pImport(oa, 0, OPAQUE_BLOB, &ki, 0, 0, blob, q, 0));
                sp("into");
                put_name(other[o], wlen(other[o]));
                out(":");
                hex(ge ? ge : (ULONG)gs);
                if (ok() && ki != PAT_PTR)
                    pDestroyKey(ki);
            }
            ki = PAT_PTR;
            G(pImport(aes, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, q, 0));
            kst("as-keydata");
            if (ok() && ki != PAT_PTR)
                pDestroyKey(ki);
        }
        nl();
        // Export arguments.
        line("kblob", "export-args", 0, 0);
        ULONG r = PAT_U32;
        G(pExport(k, 0, KEY_DATA_BLOB_, blob, sizeof blob, 0, 0));
        kst("null-result");
        G(pExport(k, 0, KEY_DATA_BLOB_, blob, sizeof blob, &r, 1));
        kst("flags1");
        BH other = mkkey(aes, pattern, 16);
        r = PAT_U32;
        G(pExport(k, other, KEY_DATA_BLOB_, blob, sizeof blob, &r, 0));
        kst("with-export-key");
        kcb("with-export-key-res", r);
        destroy(other);
        static const WCHAR *bt[] = {L"keydatablob", L"Foo", L"", L"PUBLICBLOB", L"PRIVATEBLOB",
                                    L"RSAPUBLICBLOB", L"ECCPUBLICBLOB", L"LEGACY_RSAPRIVATE_BLOB", AES_WRAP_BLOB};
        static const char *btn[] = {"lower", "foo", "empty", "public", "private", "rsapublic", "eccpublic",
                                    "legacy-rsa", "aes-wrap-no-kek"};
        for (unsigned t = 0; t < N(bt); t++) {
            r = PAT_U32;
            G(pExport(k, 0, bt[t], blob, sizeof blob, &r, 0));
            sp(btn[t]);
            hex(ge ? ge : (ULONG)gs);
            out(":");
            if (r == PAT_U32)
                out("untouched");
            else
                dec(r);
        }
        r = PAT_U32;
        G(pExport(k, 0, 0, blob, sizeof blob, &r, 0));
        kst("null-type");
        G(pExport(0, 0, KEY_DATA_BLOB_, blob, sizeof blob, &r, 0));
        kst("null-key");
        G(pExport(aes, 0, KEY_DATA_BLOB_, blob, sizeof blob, &r, 0));
        kst("alg-handle");
        r = PAT_U32;
        G(pExport(k, 0, KEY_DATA_BLOB_, blob, 0, &r, 0));
        kst("buf-len0");
        kcb("buf-len0-res", r);
        r = PAT_U32;
        G(pExport(k, 0, KEY_DATA_BLOB_, 0, 64, &r, 0));
        kst("null-len64");
        kcb("null-len64-res", r);
        nl();
        destroy(k);
    }
    close_all();
}

// ------------------------------------------------------------ kwrap

static BH aes_key_ecb_or(const unsigned char *s, ULONG len, const WCHAR *mode) {
    return key_of(L"AES", mode, s, len);
}

static void fam_kwrap(void) {
    if (!need("kwrap", pExport && pImport))
        return;
    // RFC 3394 §4.1 to §4.6: KEK 16/24/32 bytes of 00.., key data 16/24/32
    // bytes of kw_data.
    static const struct {
        const char *k;
        ULONG kek, data;
    } rc[] = {{"rfc3394-4.1", 16, 16}, {"rfc3394-4.2", 24, 16}, {"rfc3394-4.3", 32, 16},
              {"rfc3394-4.4", 24, 24}, {"rfc3394-4.5", 32, 24}, {"rfc3394-4.6", 32, 32}};
    BH aes = open_alg(L"AES", 0);
    for (unsigned i = 0; i < N(rc); i++) {
        BH kek = mkkey(aes, pattern, rc[i].kek);
        BH kd_ = mkkey(aes, kw_data, rc[i].data);
        line("kwrap", "export", 0, rc[i].k);
        if (!kek || !kd_) {
            ks("keys", "missing");
            nl();
            destroy(kek);
            destroy(kd_);
            continue;
        }
        ULONG q = exp_q(kd_, kek, AES_WRAP_BLOB, 0, 0);
        kst("q");
        kcb("q-res", q);
        fill(blob, sizeof blob, 0xCC);
        ULONG r = exp_q(kd_, kek, AES_WRAP_BLOB, blob, sizeof blob);
        kst("x");
        kcb("x-res", r);
        if (ok() && r <= 64) {
            kv("blob", blob, r);
            ks("past", written(blob + r, 16, 0xCC));
            BH ki = PAT_PTR;
            G(pImport(aes, kek, AES_WRAP_BLOB, &ki, 0, 0, blob, r, 0));
            kst("import");
            if (ok() && ki != PAT_PTR) {
                ULONG r2 = exp_q(ki, 0, KEY_DATA_BLOB_, blob2, sizeof blob2);
                kyn("roundtrip", r2 == 12 + rc[i].data && bytes_eq(blob2 + 12, kw_data, rc[i].data));
                pDestroyKey(ki);
            }
            cp_(blob2, blob, r);
            blob2[0] ^= 1;
            ki = PAT_PTR;
            G(pImport(aes, kek, AES_WRAP_BLOB, &ki, 0, 0, blob2, r, 0));
            kst("import-tampered");
            kptr("tampered-out", ki);
            if (ok() && ki != PAT_PTR)
                pDestroyKey(ki);
            ki = PAT_PTR;
            G(pImport(aes, kek, AES_WRAP_BLOB, &ki, 0, 0, blob, r - 8, 0));
            kst("import-short8");
            if (ok() && ki != PAT_PTR)
                pDestroyKey(ki);
            ki = PAT_PTR;
            G(pImport(aes, 0, AES_WRAP_BLOB, &ki, 0, 0, blob, r, 0));
            kst("import-null-kek");
            fill(blob2, sizeof blob2, 0xCC);
            ULONG s = PAT_U32;
            G(pExport(kd_, kek, AES_WRAP_BLOB, blob2, r - 1, &s, 0));
            kst("short1");
            kcb("short1-res", s);
            ks("short1-written", written(blob2, r - 1, 0xCC));
        }
        nl();
        destroy(kek);
        destroy(kd_);
    }
    // Which keys can be wrapped, and with which KEKs.
    BH kek = mkkey(aes, pattern, 16);
    static const struct {
        const char *k;
        const WCHAR *alg;
        ULONG len;
    } wk[] = {{"des-8", L"DES", 8},  {"3des-24", L"3DES", 24}, {"3des112-16", L"3DES_112", 16}, {"desx-24", L"DESX", 24},
              {"rc2-7", L"RC2", 7},  {"rc2-16", L"RC2", 16},  {"rc4-5", L"RC4", 5},          {"rc4-16", L"RC4", 16},
              {"rc4-64", L"RC4", 64}, {"xts-32", L"XTS-AES", 32}, {"xts-64", L"XTS-AES", 64},
              {"chacha-32", L"CHACHA20_POLY1305", 32}};
    line("kwrap", "keys", 0, 0);
    for (unsigned i = 0; i < N(wk); i++) {
        BH k = key_of(wk[i].alg, 0, pattern, wk[i].len);
        ULONG r = k ? exp_q(k, kek, AES_WRAP_BLOB, blob, sizeof blob) : PAT_U32;
        sp(wk[i].k);
        if (!k)
            out("nokey");
        else {
            hex(ge ? ge : (ULONG)gs);
            out(":");
            if (r == PAT_U32)
                out("untouched");
            else
                dec(r);
        }
        destroy(k);
    }
    nl();
    BH data = mkkey(aes, kw_data, 16);
    static const struct {
        const char *k;
        const WCHAR *alg;
        const WCHAR *mode;
        ULONG len;
    } kk[] = {{"aes-ecb", L"AES", L"ChainingModeECB", 16},   {"aes-cfb", L"AES", L"ChainingModeCFB", 16},
              {"aes-gcm", L"AES", L"ChainingModeGCM", 16},   {"aes-ccm", L"AES", L"ChainingModeCCM", 16},
              {"des", L"DES", 0, 8},                         {"3des", L"3DES", 0, 24},
              {"xts", L"XTS-AES", 0, 32},                    {"rc4", L"RC4", 0, 16},
              {"chacha", L"CHACHA20_POLY1305", 0, 32}};
    line("kwrap", "keks", 0, 0);
    ULONG rbase = exp_q(data, kek, AES_WRAP_BLOB, save1, sizeof save1);
    for (unsigned i = 0; i < N(kk); i++) {
        BH k = key_of(kk[i].alg, kk[i].mode, pattern, kk[i].len);
        ULONG r = k ? exp_q(data, k, AES_WRAP_BLOB, blob, sizeof blob) : PAT_U32;
        sp(kk[i].k);
        if (!k)
            out("nokey");
        else {
            hex(ge ? ge : (ULONG)gs);
            if (ok() && i < 4)
                out(r == rbase && bytes_eq(blob, save1, r) ? ":same-as-cbc-kek" : ":differs");
        }
        destroy(k);
    }
    // A KDF key as KEK, the alg handle, a pseudo-handle.
    BH kdfa = open_alg(L"SP800_108_CTR_HMAC", 0);
    BH kdfk = mkkey(kdfa, pattern, 16);
    ULONG r = PAT_U32;
    G(pExport(data, kdfk, AES_WRAP_BLOB, blob, sizeof blob, &r, 0));
    kst("kdf-key");
    G(pExport(data, aes, AES_WRAP_BLOB, blob, sizeof blob, &r, 0));
    kst("alg-handle");
    G(pExport(data, (BH)0x1a1, AES_WRAP_BLOB, blob, sizeof blob, &r, 0));
    kst("pseudo");
    G(pExport(data, data, AES_WRAP_BLOB, blob, sizeof blob, &r, 0));
    kst("self");
    nl();
    destroy(kdfk);
    destroy(data);
    destroy(kek);
    close_all();
}

// ------------------------------------------------------------ kdup

static void fam_kdup(void) {
    if (!need("kdup", pDup != 0))
        return;
    BH aes = open_alg(L"AES", 0);
    ULONG olen = get_u32(aes, L"ObjectLength");
    BH k = mkkey(aes, a38_k128, 16);
    if (!k)
        return;
    BH d = PAT_PTR;
    G(pDup(k, &d, 0, 0, 0));
    line("kdup", "provider", 0, 0);
    kst("st");
    kptr("out", d);
    if (ok() && d && d != PAT_PTR) {
        kyn("align16", ((ULONG_PTR)d & 15) == 0);
        kheap(d);
        kprop("mode", d, L"ChainingMode", 1);
        pDestroyKey(d);
    }
    nl();
    static const struct {
        const char *k;
        ULONG off;
        int delta;
        int nullbuf;
    } bufs[] = {{"exact", 0, 0, 0}, {"short1", 0, -1, 0}, {"offset1", 1, 0, 0}, {"null-len", 0, 0, 1}, {"len0", 0, -100000, 0}};
    for (unsigned b = 0; b < N(bufs); b++) {
        ULONG size = bufs[b].delta == -100000 ? 0 : (ULONG)((long)olen + bufs[b].delta);
        fill(kobj2, sizeof kobj2, 0xCC);
        d = PAT_PTR;
        G(pDup(k, &d, bufs[b].nullbuf ? 0 : kobj2 + bufs[b].off, size, 0));
        line("kdup", "buffer", 0, bufs[b].k);
        kd("size", size);
        kst("st");
        kin("handle", d, kobj2 + bufs[b].off, size + 64);
        if (ok() && d && d != PAT_PTR) {
            kd("used", changed_count(kobj2 + bufs[b].off, size, 0xCC));
            pDestroyKey(d);
            kd("zero-after", zero_count(kobj2 + bufs[b].off, size));
        }
        nl();
    }
    {
        ULONG min = PAT_U32, refused = 0;
        for (ULONG s = olen + 1; s-- > 0;) {
            BH dd = 0;
            G(pDup(k, &dd, kobj2, s, 0));
            if (!ok()) {
                refused = ge ? ge : (ULONG)gs;
                break;
            }
            min = s;
            pDestroyKey(dd);
        }
        line("kdup", "min", 0, 0);
        kcb("min", min);
        kx("refused-st", refused);
        nl();
    }
    line("kdup", "args", 0, 0);
    d = PAT_PTR;
    G(pDup(k, &d, 0, 0, 1));
    kst("flags1");
    if (ok() && d != PAT_PTR)
        pDestroyKey(d);
    G(pDup(k, 0, 0, 0, 0));
    kst("out-null");
    d = PAT_PTR;
    G(pDup(0, &d, 0, 0, 0));
    kst("null-key");
    G(pDup(aes, &d, 0, 0, 0));
    kst("alg-handle");
    G(pDup((BH)0x1a1, &d, 0, 0, 0));
    kst("pseudo");
    if (pCreateHash) {
        BH sha = open_alg(L"SHA256", 0);
        BH h = 0;
        if (sha && pCreateHash(sha, &h, 0, 0, 0, 0, 0) == 0) {
            G(pDup(h, &d, 0, 0, 0));
            kst("hash-handle");
            pDestroyHash(h);
        }
    }
    nl();
    // Settings carried to the copy: mode, IV property, then independence.
    {
        setw(k, L"ChainingMode", L"ChainingModeECB");
        G(pSet(k, L"IV", (UCHAR *)a38_iv, 16, 0));
        NTSTATUS ivst = ok() ? 0 : (ge ? (NTSTATUS)ge : gs);
        d = 0;
        G(pDup(k, &d, 0, 0, 0));
        line("kdup", "settings", 0, "aes");
        kx("iv-set", (ULONG)ivst);
        kst("dup");
        if (ok() && d) {
            kprop("dup-mode", d, L"ChainingMode", 1);
            kprop("dup-iv", d, L"IV", 0);
            setw(d, L"ChainingMode", L"ChainingModeCFB");
            kprop("orig-mode-after-dup-change", k, L"ChainingMode", 1);
            kprop("dup-msgblock", d, L"MessageBlockLength", 0);
            pDestroyKey(d);
        }
        nl();
        BH rc2 = key_of(L"RC2", 0, pattern, 16);
        setd(rc2, L"EffectiveKeyLength", 40);
        d = 0;
        G(pDup(rc2, &d, 0, 0, 0));
        line("kdup", "settings", 0, "rc2");
        kst("dup");
        if (ok() && d) {
            kprop("dup-effkeylen", d, L"EffectiveKeyLength", 0);
            pDestroyKey(d);
        }
        destroy(rc2);
        BH cfb = key_of(L"AES", L"ChainingModeCFB", pattern, 16);
        setd(cfb, L"MessageBlockLength", 16);
        d = 0;
        G(pDup(cfb, &d, 0, 0, 0));
        kst("cfb-dup");
        if (ok() && d) {
            kprop("dup-msgblock", d, L"MessageBlockLength", 0);
            pDestroyKey(d);
        }
        destroy(cfb);
        BH xts = key_of(L"XTS-AES", 0, pattern, 32);
        setd(xts, L"MessageBlockLength", 512);
        d = 0;
        G(pDup(xts, &d, 0, 0, 0));
        kst("xts-dup");
        if (ok() && d) {
            kprop("dup-msgblock", d, L"MessageBlockLength", 0);
            pDestroyKey(d);
        }
        destroy(xts);
        nl();
    }
    // RC4 mid-stream: encrypt 7 bytes, duplicate, 9 more on each.
    {
        static const unsigned char k5[5] = {1, 2, 3, 4, 5};
        BH r = key_of(L"RC4", 0, k5, 5);
        line("kdup", "rc4-midstream", 0, 0);
        if (r) {
            xq(0, r, zero64, 7, 0, 0, 0, 7, 0);
            d = 0;
            G(pDup(r, &d, 0, 0, 0));
            kst("dup");
            if (ok() && d) {
                ULONG a = xq(0, r, zero64, 9, 0, 0, 0, 9, 0);
                cp_(save1, GOUT, 9);
                ULONG b = xq(0, d, zero64, 9, 0, 0, 0, 9, 0);
                kv("orig-next9", save1, 9);
                kv("dup-next9", GOUT, 9);
                kyn("same", a == 9 && b == 9 && bytes_eq(save1, GOUT, 9));
                pDestroyKey(d);
            }
            // After the source is destroyed, the copy still works.
            d = 0;
            pDup(r, &d, 0, 0, 0);
            destroy(r);
            if (d) {
                ULONG b = xq(0, d, zero64, 4, 0, 0, 0, 4, 0);
                kst("dup-after-source-destroyed");
                kd("res", b == PAT_U32 ? -1 : (long long)b);
                pDestroyKey(d);
            }
        }
        nl();
    }
    destroy(k);
    close_all();
}

// ------------------------------------------------------------ kdestroy

static void fam_kdestroy(void) {
    if (!need("kdestroy", 1))
        return;
    BH aes = open_alg(L"AES", 0);
    ULONG olen = get_u32(aes, L"ObjectLength");
    fill(kobj, sizeof kobj, 0xCC);
    BH k = 0;
    G(pGenKey(aes, &k, kobj, olen, (UCHAR *)a38_k128, 16, 0));
    line("kdestroy", "caller-buffer", 0, 0);
    kst("gen");
    if (ok() && k) {
        kd("used", changed_count(kobj, olen, 0xCC));
        // Is the key's secret visible in the buffer?
        int found = 0;
        for (ULONG i = 0; i + 16 <= olen; i++)
            if (bytes_eq(kobj + i, a38_k128, 16))
                found = 1;
        kyn("secret-in-buffer", found);
        fill(ivbuf, 16, 0);
        xq(0, k, a38_pt, 16, 0, ivbuf, 16, 16, 0);
        kd("used-after-encrypt", changed_count(kobj, olen, 0xCC));
        G(pDestroyKey(k));
        kst("destroy");
        kd("zero-after", zero_count(kobj, olen));
        kd("cc-after", (long long)(olen - changed_count(kobj, olen, 0xCC)));
        G(pDestroyKey(k));
        kst("again");
        fill(ivbuf, 16, 0);
        ULONG res = PAT_U32;
        G(pEnc(k, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, &res, 0));
        kst("encrypt-after");
        ULONG r = PAT_U32;
        G(pGet(k, L"KeyLength", pbuf, 4, &r, 0));
        kst("getprop-after");
    }
    nl();
    // A key outlives its algorithm handle.
    BH a2 = 0;
    pOpen(&a2, L"AES", 0, 0);
    BH k2 = mkkey(a2, a38_k128, 16);
    line("kdestroy", "outlives-alg", 0, 0);
    G(pClose(a2, 0));
    kst("close-alg");
    if (k2) {
        fill(ivbuf, 16, 0);
        ULONG r = xq(0, k2, a38_pt, 16, 0, ivbuf, 16, 16, 0);
        kst("encrypt");
        if (r == 16)
            kv("out", GOUT, 16);
        ULONG cb = 0;
        G(pGet(k2, L"ProviderHandle", pbuf, 8, &cb, 0));
        kst("provider-st");
        G(pDestroyKey(k2));
        kst("destroy");
    }
    nl();
    // Wrong handles.
    line("kdestroy", "handles", 0, 0);
    G(pDestroyKey(0));
    kst("null");
    G(pDestroyKey(aes));
    kst("alg-handle");
    if (pCreateHash) {
        BH sha = open_alg(L"SHA256", 0);
        BH h = 0;
        if (sha && pCreateHash(sha, &h, 0, 0, 0, 0, 0) == 0) {
            G(pDestroyKey(h));
            kst("hash-handle");
            pDestroyHash(h);
        }
    }
    G(pDestroyKey((BH)0x1a1));
    kst("pseudo");
    nl();
    close_all();
}

// ------------------------------------------------------------ kat

static void kat_line(const char *tag, BH k, const void *in, ULONG n, const unsigned char *iv, ULONG cbiv) {
    line("kat", tag, 0, 0);
    if (!k) {
        ks("key", "missing");
        kst("st");
        nl();
        return;
    }
    if (iv)
        cp_(ivbuf, iv, cbiv);
    ULONG r = xq(0, k, in, n, 0, iv ? ivbuf : 0, iv ? cbiv : 0, n, 0);
    kst("st");
    if (r != PAT_U32) {
        kv("out", GOUT, r);
        if (iv)
            kv("iv", ivbuf, cbiv);
        cp_(save1, GOUT, r);
        if (iv)
            cp_(ivbuf, iv, cbiv);
        ULONG r2 = xq(1, k, save1, r, 0, iv ? ivbuf : 0, iv ? cbiv : 0, r, 0);
        kst("dec");
        kyn("dec-same", r2 == n && bytes_eq(GOUT, (const unsigned char *)in, n));
        if (iv)
            kv("dec-iv", ivbuf, cbiv);
    }
    nl();
}

static void fam_kat(void) {
    if (!need("kat", 1))
        return;
    static const struct {
        const char *t;
        const unsigned char *k;
        ULONG len;
    } ak[] = {{"128", a38_k128, 16}, {"192", a38_k192, 24}, {"256", a38_k256, 32}};
    static char tb[64];
    for (unsigned i = 0; i < N(ak); i++) {
        BH k;
        k = key_of(L"AES", L"ChainingModeECB", ak[i].k, ak[i].len);
        cp_(tb, "aes", 4);
        lstrcatA(tb, ak[i].t);
        lstrcatA(tb, "-ecb-sp80038a");
        kat_line(tb, k, a38_pt, 64, 0, 0);
        destroy(k);
        k = key_of(L"AES", 0, ak[i].k, ak[i].len);
        cp_(tb, "aes", 4);
        lstrcatA(tb, ak[i].t);
        lstrcatA(tb, "-cbc-sp80038a");
        kat_line(tb, k, a38_pt, 64, a38_iv, 16);
        destroy(k);
        k = key_of(L"AES", L"ChainingModeCFB", ak[i].k, ak[i].len);
        cp_(tb, "aes", 4);
        lstrcatA(tb, ak[i].t);
        lstrcatA(tb, "-cfb-default-sp80038a");
        kat_line(tb, k, a38_pt, 64, a38_iv, 16);
        if (k && setd(k, L"MessageBlockLength", 1) == 0) {
            cp_(tb, "aes", 4);
            lstrcatA(tb, ak[i].t);
            lstrcatA(tb, "-cfb8-sp80038a");
            kat_line(tb, k, a38_pt, 18, a38_iv, 16);
        }
        if (k && setd(k, L"MessageBlockLength", 16) == 0) {
            cp_(tb, "aes", 4);
            lstrcatA(tb, ak[i].t);
            lstrcatA(tb, "-cfb128-sp80038a");
            kat_line(tb, k, a38_pt, 64, a38_iv, 16);
        }
        destroy(k);
    }
    // DES, FIPS 81 Appendix B.
    BH k = key_of(L"DES", L"ChainingModeECB", f81_key, 8);
    kat_line("des-ecb-fips81", k, f81_pt, 24, 0, 0);
    destroy(k);
    k = key_of(L"DES", 0, f81_key, 8);
    kat_line("des-cbc-fips81", k, f81_pt, 24, f81_iv, 8);
    destroy(k);
    k = key_of(L"DES", L"ChainingModeCFB", f81_key, 8);
    kat_line("des-cfb-default-fips81", k, f81_pt, 24, f81_iv, 8);
    if (k && setd(k, L"MessageBlockLength", 1) == 0)
        kat_line("des-cfb8-fips81", k, f81_pt, 24, f81_iv, 8);
    if (k && setd(k, L"MessageBlockLength", 8) == 0)
        kat_line("des-cfb64-fips81", k, f81_pt, 24, f81_iv, 8);
    destroy(k);
    // 3DES, SP 800-67's example; 3DES_112 with its first two keys.
    k = key_of(L"3DES", L"ChainingModeECB", s67_key, 24);
    kat_line("3des-ecb-sp80067", k, s67_pt, 24, 0, 0);
    destroy(k);
    k = key_of(L"3DES", 0, s67_key, 24);
    kat_line("3des-cbc-sp80067-f81iv", k, s67_pt, 24, f81_iv, 8);
    destroy(k);
    k = key_of(L"3DES", L"ChainingModeCFB", s67_key, 24);
    kat_line("3des-cfb-default", k, s67_pt, 24, f81_iv, 8);
    destroy(k);
    k = key_of(L"3DES_112", L"ChainingModeECB", s67_key, 16);
    kat_line("3des112-ecb-sp80067-k1k2", k, s67_pt, 24, 0, 0);
    destroy(k);
    k = key_of(L"3DES_112", 0, s67_key, 16);
    kat_line("3des112-cbc-f81iv", k, s67_pt, 24, f81_iv, 8);
    destroy(k);
    // RC2, RFC 2268 §5: key, effective bits (set on the algorithm handle
    // before the key, and on the key), plaintext, in ECB.
    static const unsigned char r1k[8] = {0, 0, 0, 0, 0, 0, 0, 0};
    static const unsigned char r2k[8] = {0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff};
    static const unsigned char r3k[8] = {0x30, 0, 0, 0, 0, 0, 0, 0};
    static const unsigned char r3p[8] = {0x10, 0, 0, 0, 0, 0, 0, 0x01};
    static const unsigned char r4k[1] = {0x88};
    static const unsigned char r5k[7] = {0x88, 0xbc, 0xa9, 0x0e, 0x90, 0x87, 0x5a};
    static const unsigned char r6k[16] = {0x88, 0xbc, 0xa9, 0x0e, 0x90, 0x87, 0x5a, 0x7f,
                                          0x0f, 0x79, 0xc3, 0x84, 0x62, 0x7b, 0xaf, 0xb2};
    static const unsigned char r8k[33] = {0x88, 0xbc, 0xa9, 0x0e, 0x90, 0x87, 0x5a, 0x7f, 0x0f, 0x79, 0xc3,
                                          0x84, 0x62, 0x7b, 0xaf, 0xb2, 0x16, 0xf8, 0x0a, 0x6f, 0x85, 0x92,
                                          0x05, 0x84, 0xc4, 0x2f, 0xce, 0xb0, 0xbe, 0x25, 0x5d, 0xaf, 0x1e};
    static const struct {
        const char *t;
        const unsigned char *k;
        ULONG len, eff;
        const unsigned char *p;
    } rv[] = {{"rc2-rfc2268-1", r1k, 8, 63, zero64},  {"rc2-rfc2268-2", r2k, 8, 64, r2k},
              {"rc2-rfc2268-3", r3k, 8, 64, r3p},     {"rc2-rfc2268-4", r4k, 1, 64, zero64},
              {"rc2-rfc2268-5", r5k, 7, 64, zero64},  {"rc2-rfc2268-6", r6k, 16, 64, zero64},
              {"rc2-rfc2268-7", r6k, 16, 128, zero64}, {"rc2-rfc2268-8", r8k, 33, 129, zero64}};
    for (unsigned i = 0; i < N(rv); i++) {
        BH a = alg_mode(L"RC2", L"ChainingModeECB");
        NTSTATUS es = setd(a, L"EffectiveKeyLength", rv[i].eff);
        k = mkkey(a, rv[i].k, rv[i].len);
        NTSTATUS ks_ = k ? 0 : (ge ? (NTSTATUS)ge : gs);
        line("kat", rv[i].t, 0, "alg-eff");
        kx("eff-st", (ULONG)es);
        kx("gen", (ULONG)ks_);
        if (k) {
            kprop("key-eff", k, L"EffectiveKeyLength", 0);
            ULONG r = xq(0, k, rv[i].p, 8, 0, 0, 0, 8, 0);
            kst("st");
            if (r == 8)
                kv("out", GOUT, 8);
            destroy(k);
        }
        nl();
        // The effective length set on the key instead.
        BH a3 = alg_mode(L"RC2", L"ChainingModeECB");
        k = mkkey(a3, rv[i].k, rv[i].len);
        line("kat", rv[i].t, 0, "key-eff");
        if (k) {
            kx("eff-st", (ULONG)setd(k, L"EffectiveKeyLength", rv[i].eff));
            ULONG r = xq(0, k, rv[i].p, 8, 0, 0, 0, 8, 0);
            kst("st");
            if (r == 8)
                kv("out", GOUT, 8);
            destroy(k);
        } else {
            kst("gen");
        }
        nl();
    }
    // RC4, RFC 6229: keystream (encryption of zeros) at its offsets.
    {
        static const ULONG lens[] = {5, 7, 8, 10, 16, 24, 32};
        static const ULONG offs[] = {0,    16,   240,  256,  496,  512,  752,  768,  1008,
                                     1024, 1520, 1536, 2032, 2048, 3056, 3072, 4080, 4096};
        static unsigned char rk[32];
        for (unsigned i = 0; i < 32; i++)
            rk[i] = (unsigned char)(i + 1);
        for (unsigned i = 0; i < N(lens); i++) {
            k = key_of(L"RC4", 0, rk, lens[i]);
            line("kat", "rc4-rfc6229", 0, 0);
            kd("bits", lens[i] * 8);
            if (!k) {
                kst("gen");
                nl();
                continue;
            }
            ULONG r = xq(0, k, zero64, 4112, 0, 0, 0, 4112, 0);
            kst("st");
            if (r == 4112) {
                sp("ks");
                for (unsigned o = 0; o < N(offs); o++) {
                    if (o)
                        out(",");
                    put_hexbytes(GOUT + offs[o], 16);
                }
                cp_(save1, GOUT, 4112);
                destroy(k);
                // The same stream read in pieces of 7 bytes.
                k = key_of(L"RC4", 0, rk, lens[i]);
                int same = 1;
                for (ULONG at = 0; at < 4112 && k; at += 7) {
                    ULONG n = 4112 - at < 7 ? 4112 - at : 7;
                    if (xq(0, k, zero64, n, 0, 0, 0, n, 0) != n || !bytes_eq(GOUT, save1 + at, n)) {
                        same = 0;
                        break;
                    }
                }
                kyn("pieces7-same", same);
            }
            destroy(k);
            nl();
        }
    }
    // GCM specification test cases 2 to 5 and 14 (128 and 256-bit zero
    // keys), CCM SP 800-38C C.1 to C.4, ChaCha20-Poly1305 RFC 8439 §2.8.2.
    {
        static AI_ ai;
        static const unsigned char iv5[8] = {0xca, 0xfe, 0xba, 0xbe, 0xfa, 0xce, 0xdb, 0xad};
        static const struct {
            const char *t;
            const unsigned char *k;
            ULONG klen;
            const unsigned char *iv;
            ULONG ivlen;
            const unsigned char *p;
            ULONG plen;
            const unsigned char *a;
            ULONG alen;
        } gv[] = {{"gcm-spec-tc1", zero64, 16, zero64, 12, 0, 0, 0, 0},
                  {"gcm-spec-tc2", zero64, 16, zero64, 12, zero64, 16, 0, 0},
                  {"gcm-spec-tc3", gcm_k3, 16, gcm_iv3, 12, gcm_p3, 64, 0, 0},
                  {"gcm-spec-tc4", gcm_k3, 16, gcm_iv3, 12, gcm_p3, 60, gcm_a4, 20},
                  {"gcm-spec-tc5", gcm_k3, 16, iv5, 8, gcm_p3, 60, gcm_a4, 20},
                  {"gcm-spec-tc13", zero64, 32, zero64, 12, 0, 0, 0, 0},
                  {"gcm-spec-tc14", zero64, 32, zero64, 12, zero64, 16, 0, 0}};
        for (unsigned i = 0; i < N(gv); i++) {
            k = key_of(L"AES", L"ChainingModeGCM", gv[i].k, gv[i].klen);
            line("kat", gv[i].t, 0, 0);
            if (!k) {
                kst("gen");
                nl();
                continue;
            }
            fill(tagbuf, sizeof tagbuf, 0xCC);
            ai_init(&ai, gv[i].iv, gv[i].ivlen, gv[i].a, gv[i].alen, tagbuf, 16);
            ULONG r = xq(0, k, gv[i].p, gv[i].plen, &ai, 0, 0, gv[i].plen, 0);
            kst("st");
            if (r != PAT_U32) {
                kv("out", GOUT, r);
                kv("tag", tagbuf, 16);
                cp_(save1, GOUT, r);
                ai_init(&ai, gv[i].iv, gv[i].ivlen, gv[i].a, gv[i].alen, tagbuf, 16);
                ULONG r2 = xq(1, k, save1, r, &ai, 0, 0, r, 0);
                kst("dec");
                kyn("dec-same", r2 == gv[i].plen && (!r2 || bytes_eq(GOUT, gv[i].p, r2)));
            }
            destroy(k);
            nl();
        }
        static const struct {
            const char *t;
            ULONG nlen, alen, plen, tlen;
        } cv[] = {{"ccm-sp80038c-c1", 7, 8, 4, 4},
                  {"ccm-sp80038c-c2", 8, 16, 16, 6},
                  {"ccm-sp80038c-c3", 12, 20, 24, 8},
                  {"ccm-sp80038c-c4", 13, 65536, 32, 14}};
        for (unsigned i = 0; i < N(cv); i++) {
            k = key_of(L"AES", L"ChainingModeCCM", ccm_k, 16);
            line("kat", cv[i].t, 0, 0);
            if (!k) {
                kst("gen");
                nl();
                continue;
            }
            fill(tagbuf, sizeof tagbuf, 0xCC);
            ai_init(&ai, ccm_nonce, cv[i].nlen, ccm_aad, cv[i].alen, tagbuf, cv[i].tlen);
            ULONG r = xq(0, k, ccm_pt, cv[i].plen, &ai, 0, 0, cv[i].plen, 0);
            kst("st");
            if (r != PAT_U32) {
                kv("out", GOUT, r);
                kv("tag", tagbuf, cv[i].tlen);
                ks("tag-past", written(tagbuf + cv[i].tlen, 8, 0xCC));
                cp_(save1, GOUT, r);
                ai_init(&ai, ccm_nonce, cv[i].nlen, ccm_aad, cv[i].alen, tagbuf, cv[i].tlen);
                ULONG r2 = xq(1, k, save1, r, &ai, 0, 0, r, 0);
                kst("dec");
                kyn("dec-same", r2 == cv[i].plen && bytes_eq(GOUT, ccm_pt, r2));
            }
            destroy(k);
            nl();
        }
        k = key_of(L"CHACHA20_POLY1305", 0, cc_key, 32);
        line("kat", "chacha20poly1305-rfc8439-2.8.2", 0, 0);
        if (k) {
            fill(tagbuf, sizeof tagbuf, 0xCC);
            ai_init(&ai, cc_nonce, 12, cc_aad, 12, tagbuf, 16);
            ULONG r = xq(0, k, cc_pt, 114, &ai, 0, 0, 114, 0);
            kst("st");
            if (r != PAT_U32) {
                kv("out", GOUT, r);
                kv("tag", tagbuf, 16);
                cp_(save1, GOUT, r);
                ai_init(&ai, cc_nonce, 12, cc_aad, 12, tagbuf, 16);
                ULONG r2 = xq(1, k, save1, r, &ai, 0, 0, r, 0);
                kst("dec");
                kyn("dec-same", r2 == 114 && bytes_eq(GOUT, (const unsigned char *)cc_pt, 114));
            }
            destroy(k);
        } else {
            kst("gen");
        }
        nl();
    }
    close_all();
}

// ------------------------------------------------------------ desx

static void fam_desx(void) {
    if (!need("desx", 1))
        return;
    // DESX's 24-byte key against DES with the FIPS 81 key K: which 8 bytes
    // are K, and whether the other two are input and output whitening (or
    // whitening derived from K and K1).
    static const unsigned char W[8] = {0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88};
    static const unsigned char V[8] = {0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00};
    static const unsigned char Z[8] = {0};
    BH des = alg_mode(L"DES", L"ChainingModeECB");
    BH dk = mkkey(des, f81_key, 8);
    BH dx = alg_mode(L"DESX", L"ChainingModeECB");
    static unsigned char P[8], PW[8], dP[8], dPW[8], dPV[8], dPWxV[8], dPxW[8];
    cp_(P, f81_pt, 8);
    for (int i = 0; i < 8; i++)
        PW[i] = P[i] ^ W[i];
    if (!dk) {
        line("desx", "des", 0, 0);
        kst("st");
        nl();
        close_all();
        return;
    }
    xq(0, dk, P, 8, 0, 0, 0, 8, 0);
    cp_(dP, GOUT, 8);
    xq(0, dk, PW, 8, 0, 0, 0, 8, 0);
    cp_(dPW, GOUT, 8);
    for (int i = 0; i < 8; i++) {
        dPxW[i] = dP[i] ^ W[i];
        dPWxV[i] = dPW[i] ^ V[i];
        dPV[i] = dP[i] ^ V[i];
    }
    line("desx", "des-ref", 0, 0);
    kv("des-p", dP, 8);
    kv("des-pw", dPW, 8);
    nl();
    // Every placement of (K, A, B) with A, B in {0, W, V}.
    static const unsigned char *parts[] = {f81_key, Z, W, V};
    static const char *pn[] = {"K", "0", "W", "V"};
    static const int combos[][3] = {{0, 1, 1}, {1, 0, 1}, {1, 1, 0}, {0, 2, 1}, {0, 1, 2}, {0, 2, 3},
                                    {2, 0, 1}, {1, 0, 2}, {2, 1, 0}, {1, 2, 0}, {2, 3, 0}, {0, 3, 2}};
    static unsigned char key[24];
    for (unsigned c = 0; c < N(combos); c++) {
        static char tag[16];
        int t = 0;
        for (int j = 0; j < 3; j++)
            tag[t++] = pn[combos[c][j]][0];
        tag[t] = 0;
        for (int j = 0; j < 3; j++)
            cp_(key + 8 * j, parts[combos[c][j]], 8);
        BH k = mkkey(dx, key, 24);
        line("desx", "layout", 0, tag);
        kst("gen");
        if (k) {
            ULONG r = xq(0, k, P, 8, 0, 0, 0, 8, 0);
            kst("st");
            if (r == 8) {
                kv("out", GOUT, 8);
                const char *rel_ = bytes_eq(GOUT, dP, 8)      ? "des(P)"
                                   : bytes_eq(GOUT, dPW, 8)   ? "des(P^W)"
                                   : bytes_eq(GOUT, dPxW, 8)  ? "des(P)^W"
                                   : bytes_eq(GOUT, dPV, 8)   ? "des(P)^V"
                                   : bytes_eq(GOUT, dPWxV, 8) ? "des(P^W)^V"
                                                              : "other";
                ks("equals", rel_);
            }
            destroy(k);
        }
        nl();
    }
    // DESX CBC on FIPS 81's plaintext with K, W, V.
    cp_(key, f81_key, 8);
    cp_(key + 8, W, 8);
    cp_(key + 16, V, 8);
    BH k = key_of(L"DESX", 0, key, 24);
    kat_line("desx-cbc-kwv-fips81pt", k, f81_pt, 24, f81_iv, 8);
    destroy(k);
    k = key_of(L"DESX", L"ChainingModeCFB", key, 24);
    kat_line("desx-cfb-default-kwv", k, f81_pt, 24, f81_iv, 8);
    destroy(k);
    close_all();
}

// ------------------------------------------------------------ enc

static void fam_enc(void) {
    if (!need("enc", 1))
        return;
    BH k = key_of(L"AES", 0, a38_k128, 16);
    if (!k)
        return;
    static unsigned char in[128];
    // IV written back after CBC encryption and decryption.
    cp_(ivbuf, a38_iv, 16);
    line("enc", "cbc-iv", 0, "encrypt");
    ULONG r = xrun(0, k, a38_pt, 64, 0, ivbuf, 16, 64, 0);
    kv("iv", ivbuf, 16);
    if (r == 64)
        kyn("iv-is-last-block", bytes_eq(ivbuf, GOUT + 48, 16));
    cp_(save1, GOUT, 64);
    nl();
    cp_(ivbuf, a38_iv, 16);
    line("enc", "cbc-iv", 0, "decrypt");
    r = xrun(1, k, save1, 64, 0, ivbuf, 16, 64, 0);
    kv("iv", ivbuf, 16);
    kyn("iv-is-last-input-block", bytes_eq(ivbuf, save1 + 48, 16));
    nl();
    // Two calls of 32 bytes with the written-back IV equal one call of 64.
    cp_(ivbuf, a38_iv, 16);
    xq(0, k, a38_pt, 32, 0, ivbuf, 16, 32, 0);
    cp_(save2, GOUT, 32);
    xq(0, k, a38_pt + 32, 32, 0, ivbuf, 16, 32, 0);
    cp_(save2 + 32, GOUT, 32);
    line("enc", "cbc-split", 0, 0);
    kyn("same-as-one-call", bytes_eq(save1, save2, 64));
    nl();
    // NULL IV, IV lengths, the IV property.
    line("enc", "iv-null", 0, "len0");
    r = xrun(0, k, a38_pt, 16, 0, 0, 0, 16, 0);
    cp_(save2, GOUT, 16);
    fill(ivbuf, 16, 0);
    xq(0, k, a38_pt, 16, 0, ivbuf, 16, 16, 0);
    kyn("same-as-zero-iv", r == 16 && bytes_eq(save2, GOUT, 16));
    nl();
    line("enc", "iv-null", 0, "len16");
    xrun(0, k, a38_pt, 16, 0, 0, 16, 16, 0);
    nl();
    static const ULONG ivl[] = {0, 1, 8, 15, 17, 32};
    for (unsigned i = 0; i < N(ivl); i++) {
        cp_(ivbuf, a38_iv, 16);
        fill(ivbuf + 16, 32, 0xEE);
        line("enc", "iv-len", 0, num(ivl[i]));
        xrun(0, k, a38_pt, 16, 0, ivbuf, ivl[i], 16, 0);
        ks("iv-changed", bytes_eq(ivbuf, a38_iv, 16) ? "no" : "yes");
        nl();
    }
    {
        BH kp = key_of(L"AES", 0, a38_k128, 16);
        G(pSet(kp, L"IV", (UCHAR *)a38_iv, 16, 0));
        line("enc", "iv-property", 0, 0);
        kst("set");
        r = xrun(0, kp, a38_pt, 16, 0, 0, 0, 16, 0);
        if (r == 16) {
            kyn("same-as-sp80038a-iv", bytes_eq(GOUT, save1, 16));
            kprop("iv-after", kp, L"IV", 0);
            xq(0, kp, a38_pt, 16, 0, 0, 0, 16, 0);
            kyn("second-call-same-as-first", bytes_eq(GOUT, save1, 16));
        }
        // An explicit IV with the property set.
        fill(ivbuf, 16, 0);
        r = xq(0, kp, a38_pt, 16, 0, ivbuf, 16, 16, 0);
        cp_(save2, GOUT, 16);
        fill(ivbuf, 16, 0);
        xq(0, k, a38_pt, 16, 0, ivbuf, 16, 16, 0);
        kyn("explicit-iv-wins", r == 16 && bytes_eq(save2, GOUT, 16));
        kprop("iv-after-explicit", kp, L"IV", 0);
        nl();
        destroy(kp);
    }
    // IVs given to ECB, RC4, XTS, ChaCha.
    {
        BH ke = key_of(L"AES", L"ChainingModeECB", a38_k128, 16);
        cp_(ivbuf, a38_iv, 16);
        line("enc", "iv-ecb", 0, 0);
        xrun(0, ke, a38_pt, 16, 0, ivbuf, 16, 16, 0);
        ks("iv-changed", bytes_eq(ivbuf, a38_iv, 16) ? "no" : "yes");
        nl();
        destroy(ke);
    }
    // Sizes.
    line("enc", "size", 0, 0);
    ULONG res = PAT_U32;
    static const struct {
        const char *k;
        ULONG n;
        int nullin;
        ULONG fl;
    } sz[] = {{"q64", 64, 0, 0}, {"q63", 63, 0, 0}, {"q0", 0, 0, 0}, {"q63-pad", 63, 0, 1}, {"q64-pad", 64, 0, 1},
              {"q0-pad", 0, 0, 1}, {"q16-null-in", 16, 1, 0}, {"q0-null-in", 0, 1, 0}};
    for (unsigned i = 0; i < N(sz); i++) {
        res = PAT_U32;
        cp_(ivbuf, a38_iv, 16);
        G(pEnc(k, sz[i].nullin ? 0 : (UCHAR *)a38_pt, sz[i].n, 0, ivbuf, 16, 0, 0, &res, sz[i].fl));
        sp(sz[i].k);
        hex(ge ? ge : (ULONG)gs);
        out(":");
        if (res == PAT_U32)
            out("untouched");
        else
            dec(res);
        if (!bytes_eq(ivbuf, a38_iv, 16))
            out(":iv-changed");
    }
    res = PAT_U32;
    G(pEnc(k, (UCHAR *)a38_pt, 64, 0, ivbuf, 16, 0, 1000, &res, 0));
    kst("null-out-cb1000");
    kcb("null-out-cb1000-res", res);
    nl();
    // Short, zero and larger outputs, on encryption and decryption.
    static const long outs[] = {0, 15, 16, 48, 63, 64, 80};
    for (int dec_ = 0; dec_ < 2; dec_++) {
        for (unsigned i = 0; i < N(outs); i++) {
            cp_(ivbuf, a38_iv, 16);
            line("enc", dec_ ? "dec-out" : "enc-out", 0, num(outs[i]));
            xrun(dec_, k, dec_ ? save1 : a38_pt, 64, 0, ivbuf, 16, outs[i], 0);
            ks("iv-changed", bytes_eq(ivbuf, a38_iv, 16) ? "no" : "yes");
            nl();
        }
    }
    // In place and overlapping.
    {
        static const int shifts[] = {0, 16, -16, 1, -1, 8};
        for (unsigned i = 0; i < N(shifts); i++) {
            static unsigned char area[256];
            fill(area, sizeof area, 0);
            UCHAR *inp = area + 64;
            cp_(inp, a38_pt, 64);
            UCHAR *outp = inp + shifts[i];
            cp_(ivbuf, a38_iv, 16);
            res = PAT_U32;
            G(pEnc(k, inp, 64, 0, ivbuf, 16, outp, 64, &res, 0));
            line("enc", "overlap", 0, num(shifts[i]));
            kst("st");
            kcb("res", res);
            if (ok())
                kyn("same-as-separate", bytes_eq(outp, save1, 64));
            // Decrypt in place too.
            if (shifts[i] == 0 && ok()) {
                cp_(ivbuf, a38_iv, 16);
                G(pDec(k, inp, 64, 0, ivbuf, 16, inp, 64, &res, 0));
                kst("dec-inplace");
                kyn("dec-inplace-same", bytes_eq(inp, a38_pt, 64));
            }
            nl();
        }
    }
    // Other arguments.
    line("enc", "args", 0, 0);
    cp_(ivbuf, a38_iv, 16);
    G(pEnc(k, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, 0, 0));
    kst("null-result");
    static const ULONG fl[] = {2, 4, 0x100, 0x80000000u, 0x40};
    for (unsigned i = 0; i < N(fl); i++) {
        cp_(ivbuf, a38_iv, 16);
        res = PAT_U32;
        G(pEnc(k, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, &res, fl[i]));
        sp("flags");
        hex(fl[i]);
        out(":");
        hex(ge ? ge : (ULONG)gs);
    }
    static AI_ ai;
    ai_init(&ai, gcm_iv3, 12, 0, 0, tagbuf, 16);
    cp_(ivbuf, a38_iv, 16);
    res = PAT_U32;
    G(pEnc(k, (UCHAR *)a38_pt, 16, &ai, ivbuf, 16, GOUT, 16, &res, 0));
    kst("padinfo-auth");
    cp_(in, a38_pt, 16);
    res = PAT_U32;
    G(pEnc(k, in, 16, in, ivbuf, 16, GOUT, 16, &res, 0));
    kst("padinfo-junk");
    res = PAT_U32;
    G(pEnc(k, (UCHAR *)a38_pt, 0, 0, ivbuf, 16, GOUT, 16, &res, 0));
    kst("len0");
    kcb("len0-res", res);
    res = PAT_U32;
    G(pEnc(k, 0, 0, 0, ivbuf, 16, 0, 0, &res, 0));
    kst("all-null");
    kcb("all-null-res", res);
    res = PAT_U32;
    G(pEnc(k, 0, 0, 0, ivbuf, 16, GOUT, 16, &res, 0));
    kst("null-in-len0");
    kcb("null-in-len0-res", res);
    res = PAT_U32;
    G(pDec(k, (UCHAR *)a38_pt, 0, 0, ivbuf, 16, GOUT, 16, &res, 0));
    kst("dec-len0");
    nl();
    // A length that is not a multiple of the block, per algorithm.
    line("enc", "not-multiple", 0, 0);
    for (unsigned c = 0; c < N(ciphers); c++) {
        if (ciphers[c].block == 1)
            continue;
        BH kk = key_of(ciphers[c].name, 0, pattern, ciphers[c].keylen);
        if (!kk)
            continue;
        fill(ivbuf, 16, 0);
        res = PAT_U32;
        G(pEnc(kk, (UCHAR *)pattern, ciphers[c].block + 1, 0, c == 3 ? 0 : ivbuf, c == 3 ? 0 : ciphers[c].block, GOUT,
               64, &res, 0));
        kname(ciphers[c].name);
        hex(ge ? ge : (ULONG)gs);
        destroy(kk);
    }
    nl();
    destroy(k);
    close_all();
}

// ------------------------------------------------------------ pad

static void fam_pad(void) {
    if (!need("pad", 1))
        return;
    static const struct {
        const char *t;
        const WCHAR *alg;
        const unsigned char *key;
        ULONG klen, block;
    } pk[] = {{"aes", L"AES", a38_k128, 16, 16}, {"des", L"DES", f81_key, 8, 8}};
    for (unsigned a = 0; a < N(pk); a++) {
        BH k = key_of(pk[a].alg, 0, pk[a].key, pk[a].klen);
        BH kecb = key_of(pk[a].alg, L"ChainingModeECB", pk[a].key, pk[a].klen);
        if (!k || !kecb)
            continue;
        ULONG B = pk[a].block;
        static const ULONG lens[] = {0, 1, 7, 8, 15, 16, 17, 31, 32};
        for (unsigned i = 0; i < N(lens); i++) {
            ULONG n = lens[i];
            ULONG q = PAT_U32;
            cp_(ivbuf, a38_iv, B);
            G(pEnc(kecb, pattern, n, 0, 0, 0, 0, 0, &q, F_BLOCK_PADDING));
            line("pad", pk[a].t, 0, num(n));
            kst("q-st");
            kcb("q", q);
            ULONG r = xq(0, kecb, pattern, n, 0, 0, 0, 64, F_BLOCK_PADDING);
            kst("st");
            kcb("res", r);
            if (r != PAT_U32 && r <= 64) {
                cp_(save1, GOUT, r);
                // The padding bytes, by decrypting without the flag.
                ULONG r2 = xq(1, kecb, save1, r, 0, 0, 0, 64, 0);
                if (r2 == r && r >= B)
                    kv("last-block", GOUT + r - B, B);
                // Decrypting with the flag: the size query and the result.
                ULONG dq = PAT_U32;
                G(pDec(kecb, save1, r, 0, 0, 0, 0, 0, &dq, F_BLOCK_PADDING));
                kst("dq-st");
                kcb("dq", dq);
                ULONG r3 = xq(1, kecb, save1, r, 0, 0, 0, 64, F_BLOCK_PADDING);
                kst("dec-st");
                kcb("dec-res", r3);
                kyn("dec-same", r3 == n && bytes_eq(GOUT, pattern, n));
                // An output that holds the plaintext but not the padded length.
                if (r >= B && n < r) {
                    gprep();
                    ULONG r4 = PAT_U32;
                    G(pDec(kecb, save1, r, 0, 0, 0, GOUT, n, &r4, F_BLOCK_PADDING));
                    kst("dec-out-n");
                    kcb("dec-out-n-res", r4);
                    kguard(n);
                    gprep();
                    r4 = PAT_U32;
                    G(pDec(kecb, save1, r, 0, 0, 0, GOUT, r - 1, &r4, F_BLOCK_PADDING));
                    kst("dec-out-r-1");
                    kcb("dec-out-r-1-res", r4);
                }
            }
            nl();
        }
        // Malformed paddings: the last block's bytes before encryption
        // without the flag; then decryption with the flag.
        static const struct {
            const char *t;
            unsigned char last, other;
            int otherat;
        } bad[] = {{"last0", 0, 0, -1},  {"last-block-plus1", 0, 0, -2}, {"last-0xff", 0xff, 0, -1},
                   {"two-inconsistent", 2, 3, 1}, {"full-ok", 0, 0, -3},  {"full-one-off", 0, 0, -4}};
        for (unsigned i = 0; i < N(bad); i++) {
            static unsigned char blk[32];
            cp_(blk, pattern, 2 * B);
            unsigned char *L = blk + B;
            if (bad[i].otherat == -1)
                L[B - 1] = bad[i].last;
            else if (bad[i].otherat == -2)
                L[B - 1] = (unsigned char)(B + 1);
            else if (bad[i].otherat == -3 || bad[i].otherat == -4) {
                for (ULONG j = 0; j < B; j++)
                    L[j] = (unsigned char)B;
                if (bad[i].otherat == -4)
                    L[0] = (unsigned char)(B - 1);
            } else {
                L[B - 1] = bad[i].last;
                L[B - 2] = bad[i].other;
            }
            ULONG r = xq(0, kecb, blk, 2 * B, 0, 0, 0, 2 * B, 0);
            cp_(save1, GOUT, 2 * B);
            line("pad", pk[a].t, 0, bad[i].t);
            kst("enc");
            if (r == 2 * B) {
                xrun(1, kecb, save1, 2 * B, 0, 0, 0, 2 * B, F_BLOCK_PADDING);
                // CBC too, with the IV written back.
                cp_(ivbuf, a38_iv, B);
                ULONG rc = xq(0, k, blk, 2 * B, 0, ivbuf, B, 2 * B, 0);
                cp_(save2, GOUT, 2 * B);
                cp_(ivbuf, a38_iv, B);
                ULONG res = PAT_U32;
                gprep();
                G(pDec(k, save2, rc, 0, ivbuf, B, GOUT, 2 * B, &res, F_BLOCK_PADDING));
                kst("cbc-st");
                kcb("cbc-res", res);
                kd("cbc-wrote", changed_count(GOUT, 2 * B, 0xCC));
                ks("cbc-iv-changed", bytes_eq(ivbuf, a38_iv, B) ? "no" : "yes");
            }
            nl();
        }
        // A ciphertext that is not a multiple of the block, with the flag.
        line("pad", pk[a].t, 0, "dec-not-multiple");
        xrun(1, kecb, pattern, B + 3, 0, 0, 0, 64, F_BLOCK_PADDING);
        nl();
        destroy(k);
        destroy(kecb);
    }
    // The padding flag on the other modes and algorithms.
    static const struct {
        const char *t;
        const WCHAR *alg;
        const WCHAR *mode;
        ULONG len;
    } om[] = {{"aes-cfb", L"AES", L"ChainingModeCFB", 16}, {"rc4", L"RC4", 0, 16},
              {"xts", L"XTS-AES", 0, 32},                 {"aes-gcm", L"AES", L"ChainingModeGCM", 16},
              {"aes-ccm", L"AES", L"ChainingModeCCM", 16}, {"chacha", L"CHACHA20_POLY1305", 0, 32},
              {"rc2-cbc", L"RC2", 0, 16},                 {"3des-cbc", L"3DES", 0, 24}};
    line("pad", "other-modes", 0, 0);
    for (unsigned i = 0; i < N(om); i++) {
        BH k = key_of(om[i].alg, om[i].mode, pattern, om[i].len);
        static AI_ ai;
        void *pi = 0;
        if (i == 3 || i == 4 || i == 5) {
            ai_init(&ai, gcm_iv3, i == 4 ? 12 : 12, 0, 0, tagbuf, i == 4 ? 16 : 16);
            pi = &ai;
        }
        if (i == 2 && k)
            setd(k, L"MessageBlockLength", 16);
        fill(ivbuf, 16, 0);
        ULONG res = PAT_U32;
        int needs_iv = i == 0 || i == 6 || i == 7;
        G(pEnc(k, pattern, 5, pi, needs_iv ? ivbuf : 0, needs_iv ? (i == 0 ? 16 : 8) : 0, GOUT, 64, &res, F_BLOCK_PADDING));
        sp(om[i].t);
        hex(ge ? ge : (ULONG)gs);
        out(":");
        if (res == PAT_U32)
            out("untouched");
        else
            dec(res);
        destroy(k);
    }
    nl();
    close_all();
}

// ------------------------------------------------------------ cfb

static void fam_cfb(void) {
    if (!need("cfb", 1))
        return;
    static const struct {
        const char *t;
        const WCHAR *alg;
        const unsigned char *key;
        ULONG klen, block;
        const unsigned char *iv;
        const void *pt;
    } ck[] = {{"aes", L"AES", a38_k128, 16, 16, a38_iv, a38_pt}, {"des", L"DES", f81_key, 8, 8, f81_iv, f81_pt}};
    for (unsigned a = 0; a < N(ck); a++) {
        ULONG B = ck[a].block;
        BH kd_ = key_of(ck[a].alg, L"ChainingModeCFB", ck[a].key, ck[a].klen);
        BH k1 = key_of(ck[a].alg, L"ChainingModeCFB", ck[a].key, ck[a].klen);
        BH kb = key_of(ck[a].alg, L"ChainingModeCFB", ck[a].key, ck[a].klen);
        if (!kd_ || !k1 || !kb)
            continue;
        NTSTATUS s1 = setd(k1, L"MessageBlockLength", 1);
        NTSTATUS sb = setd(kb, L"MessageBlockLength", B);
        line("cfb", ck[a].t, 0, "default");
        kprop("default-msgblock", kd_, L"MessageBlockLength", 0);
        kx("set1", (ULONG)s1);
        kx("setb", (ULONG)sb);
        cp_(ivbuf, ck[a].iv, B);
        ULONG r0 = xq(0, kd_, ck[a].pt, 2 * B, 0, ivbuf, B, 2 * B, 0);
        cp_(save1, GOUT, 2 * B);
        cp_(ivbuf, ck[a].iv, B);
        ULONG r1 = xq(0, k1, ck[a].pt, 2 * B, 0, ivbuf, B, 2 * B, 0);
        cp_(save2, GOUT, 2 * B);
        cp_(ivbuf, ck[a].iv, B);
        ULONG rb = xq(0, kb, ck[a].pt, 2 * B, 0, ivbuf, B, 2 * B, 0);
        ks("default-is", r0 != 2 * B ? "fail" : r1 == 2 * B && bytes_eq(save1, save2, 2 * B) ? "cfb8"
                         : rb == 2 * B && bytes_eq(save1, GOUT, 2 * B)                     ? "full-block"
                                                                                           : "other");
        nl();
        // Lengths: any length in CFB8; a partial block in full-block CFB.
        static const ULONG lens[] = {1, 3, 9, 17};
        for (unsigned i = 0; i < N(lens); i++) {
            ULONG n = lens[i];
            for (int which = 0; which < 2; which++) {
                BH kk = which ? kb : k1;
                cp_(ivbuf, ck[a].iv, B);
                line("cfb", ck[a].t, 0, which ? "full" : "cfb8");
                kd("len", n);
                xrun(0, kk, ck[a].pt, n, 0, ivbuf, B, 32, 0);
                kv("iv", ivbuf, B);
                nl();
            }
        }
        // Split calls with the IV written back equal one call.
        for (int which = 0; which < 2; which++) {
            BH kk = which ? kb : k1;
            cp_(ivbuf, ck[a].iv, B);
            ULONG r = xq(0, kk, ck[a].pt, 3 * B, 0, ivbuf, B, 3 * B, 0);
            cp_(save1, GOUT, 3 * B);
            cp_(ivbuf, ck[a].iv, B);
            ULONG ra = xq(0, kk, ck[a].pt, B, 0, ivbuf, B, B, 0);
            cp_(save2, GOUT, B);
            ULONG rb2 = xq(0, kk, (const unsigned char *)ck[a].pt + B, 2 * B, 0, ivbuf, B, 2 * B, 0);
            cp_(save2 + B, GOUT, 2 * B);
            line("cfb", ck[a].t, 0, which ? "full-split" : "cfb8-split");
            kyn("same", r == 3 * B && ra == B && rb2 == 2 * B && bytes_eq(save1, save2, 3 * B));
            // Decrypting the CFB8 stream in two calls.
            cp_(ivbuf, ck[a].iv, B);
            ULONG d1 = xq(1, kk, save1, B + 1, 0, ivbuf, B, 64, 0);
            cp_(save2, GOUT, B + 1);
            ULONG d2 = xq(1, kk, save1 + B + 1, 2 * B - 1, 0, ivbuf, B, 64, 0);
            cp_(save2 + B + 1, GOUT, 2 * B - 1);
            kyn("dec-split-same", d1 == B + 1 && d2 == 2 * B - 1 && bytes_eq(save2, (const unsigned char *)ck[a].pt, 3 * B));
            nl();
        }
        destroy(kd_);
        destroy(k1);
        destroy(kb);
    }
    // 3DES, DESX and RC2 defaults, against CFB8 on the same key.
    static const struct {
        const char *t;
        const WCHAR *alg;
        ULONG len;
    } ok3[] = {{"3des", L"3DES", 24}, {"3des112", L"3DES_112", 16}, {"desx", L"DESX", 24}, {"rc2", L"RC2", 16}};
    for (unsigned i = 0; i < N(ok3); i++) {
        BH kd_ = key_of(ok3[i].alg, L"ChainingModeCFB", pattern, ok3[i].len);
        BH k1 = key_of(ok3[i].alg, L"ChainingModeCFB", pattern, ok3[i].len);
        if (!kd_ || !k1)
            continue;
        setd(k1, L"MessageBlockLength", 1);
        line("cfb", ok3[i].t, 0, "default");
        kprop("default-msgblock", kd_, L"MessageBlockLength", 0);
        fill(ivbuf, 8, 0x5a);
        ULONG r0 = xq(0, kd_, pattern, 16, 0, ivbuf, 8, 16, 0);
        cp_(save1, GOUT, 16);
        fill(ivbuf, 8, 0x5a);
        ULONG r1 = xq(0, k1, pattern, 16, 0, ivbuf, 8, 16, 0);
        kyn("default-is-cfb8", r0 == 16 && r1 == 16 && bytes_eq(save1, GOUT, 16));
        kv("default-out", save1, 16);
        nl();
        destroy(kd_);
        destroy(k1);
    }
    close_all();
}

// ------------------------------------------------------------ rc4

static void fam_rc4(void) {
    if (!need("rc4", 1))
        return;
    static const unsigned char k5[5] = {1, 2, 3, 4, 5};
    BH k = key_of(L"RC4", 0, k5, 5);
    if (!k)
        return;
    // Keystream reference from a fresh key.
    xq(0, k, zero64, 64, 0, 0, 0, 64, 0);
    cp_(save1, GOUT, 64);
    destroy(k);
    // Encrypt 16, then decrypt 16 zeros: does decryption continue the same
    // stream, restart, or run its own?
    k = key_of(L"RC4", 0, k5, 5);
    xq(0, k, zero64, 16, 0, 0, 0, 16, 0);
    ULONG r = xq(1, k, zero64, 16, 0, 0, 0, 16, 0);
    line("rc4", "enc-then-dec", 0, 0);
    kst("st");
    if (r == 16)
        ks("dec-stream", bytes_eq(GOUT, save1 + 16, 16) ? "continues" : bytes_eq(GOUT, save1, 16) ? "own-from-start" : "other");
    r = xq(0, k, zero64, 16, 0, 0, 0, 16, 0);
    if (r == 16)
        ks("enc-after", bytes_eq(GOUT, save1 + 32, 16) ? "offset32" : bytes_eq(GOUT, save1 + 16, 16) ? "offset16" : "other");
    nl();
    destroy(k);
    // Arguments.
    k = key_of(L"RC4", 0, k5, 5);
    line("rc4", "args", 0, 0);
    fill(ivbuf, 16, 0x11);
    ULONG res = PAT_U32;
    G(pEnc(k, zero64, 4, 0, ivbuf, 16, GOUT, 4, &res, 0));
    kst("iv16");
    G(pEnc(k, zero64, 4, 0, ivbuf, 1, GOUT, 4, &res, 0));
    kst("iv1");
    G(pEnc(k, zero64, 4, 0, ivbuf, 0, GOUT, 4, &res, 0));
    kst("iv-len0");
    G(pEnc(k, zero64, 4, 0, 0, 4, GOUT, 4, &res, 0));
    kst("iv-null-len4");
    res = PAT_U32;
    G(pEnc(k, zero64, 4, 0, 0, 0, 0, 0, &res, 0));
    kst("q4");
    kcb("q4-res", res);
    res = PAT_U32;
    G(pEnc(k, zero64, 4, 0, 0, 0, GOUT, 3, &res, 0));
    kst("short");
    kcb("short-res", res);
    res = PAT_U32;
    G(pEnc(k, zero64, 0, 0, 0, 0, GOUT, 4, &res, 0));
    kst("len0");
    kcb("len0-res", res);
    nl();
    // After the failures above, where is the stream? (Failed calls must not
    // advance it.)
    r = xq(0, k, zero64, 16, 0, 0, 0, 16, 0);
    line("rc4", "after-failures", 0, 0);
    if (r == 16) {
        int at = -1;
        for (int o = 0; o + 16 <= 64; o++)
            if (bytes_eq(GOUT, save1 + o, 16)) {
                at = o;
                break;
            }
        kd("offset", at);
    }
    nl();
    destroy(k);
    // In place on RC4.
    k = key_of(L"RC4", 0, k5, 5);
    static unsigned char ip[32];
    fill(ip, sizeof ip, 0);
    res = PAT_U32;
    G(pEnc(k, ip, 32, 0, 0, 0, ip, 32, &res, 0));
    line("rc4", "inplace", 0, 0);
    kst("st");
    kyn("same", bytes_eq(ip, save1, 32));
    nl();
    destroy(k);
    close_all();
}

// ------------------------------------------------------------ auth

static void fam_auth(void) {
    if (!need("auth", 1))
        return;
    static AI_ ai;
    BH k = key_of(L"AES", L"ChainingModeGCM", gcm_k3, 16);
    if (!k) {
        line("auth", "gcm-key", 0, 0);
        kst("st");
        nl();
        return;
    }
    // Reference: test case 4.
    fill(tagbuf, sizeof tagbuf, 0xCC);
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    ULONG r = xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    static unsigned char ct4[64], tag4[16];
    cp_(ct4, GOUT, 60);
    cp_(tag4, tagbuf, 16);
    line("auth", "gcm-ref", 0, 0);
    kst("st");
    kai(&ai);
    kptr("ai-mac", ai.pbMacContext);
    nl();
    // The structure's checks.
    static const struct {
        const char *t;
        ULONG cbsize, ver;
    } sv[] = {{"cbsize0", 0, 1}, {"cbsize80", 80, 1}, {"cbsize87", 87, 1}, {"cbsize89", 89, 1},
              {"cbsize96", 96, 1}, {"version0", 88, 0}, {"version2", 88, 2}};
    line("auth", "gcm-struct", 0, 0);
    for (unsigned i = 0; i < N(sv); i++) {
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
        ai.cbSize = sv[i].cbsize;
        ai.dwInfoVersion = sv[i].ver;
        xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
        sp(sv[i].t);
        hex(ge ? ge : (ULONG)gs);
    }
    ULONG res = PAT_U32;
    G(pEnc(k, (UCHAR *)gcm_p3, 60, 0, 0, 0, GOUT, 60, &res, 0));
    kst("no-padinfo");
    nl();
    // Nonce lengths.
    line("auth", "gcm-nonce", 0, 0);
    static const ULONG nl_[] = {0, 1, 8, 11, 12, 13, 16, 60, 128};
    for (unsigned i = 0; i < N(nl_); i++) {
        fill(tagbuf, sizeof tagbuf, 0xCC);
        ai_init(&ai, pattern, nl_[i], 0, 0, tagbuf, 16);
        r = xq(0, k, gcm_p3, 16, &ai, 0, 0, 16, 0);
        sp("n");
        dec(nl_[i]);
        out(":");
        hex(ge ? ge : (ULONG)gs);
        if (r == 16) {
            out(":");
            put_hexbytes(tagbuf, 16);
        }
    }
    ai_init(&ai, 0, 12, 0, 0, tagbuf, 16);
    xq(0, k, gcm_p3, 16, &ai, 0, 0, 16, 0);
    kst("null-nonce-12");
    nl();
    // Tag lengths.
    line("auth", "gcm-tag", 0, 0);
    for (ULONG t = 0; t <= 20; t++) {
        fill(tagbuf, sizeof tagbuf, 0xCC);
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, t ? tagbuf : 0, t);
        r = xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
        sp("t");
        dec(t);
        out(":");
        hex(ge ? ge : (ULONG)gs);
        if (r == 60 && t) {
            out(bytes_eq(tagbuf, tag4, t < 16 ? t : 16) ? ":prefix" : ":differs");
            out(":past:");
            dec(changed_count(tagbuf + t, 8, 0xCC));
        }
    }
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, 0, 16);
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    kst("null-tag-16");
    nl();
    // AAD, flags, IV, padding, MAC context without chaining.
    line("auth", "gcm-args", 0, 0);
    ai_init(&ai, gcm_iv3, 12, 0, 20, tagbuf, 16);
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    kst("null-aad-20");
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 0, tagbuf, 16);
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    kst("aad-len0");
    static const ULONG af[] = {2, 3, 4, 0x80000000u};
    for (unsigned i = 0; i < N(af); i++) {
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
        ai.dwFlags = af[i];
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
        sp("aiflags");
        hex(af[i]);
        out(":");
        hex(ge ? ge : (ULONG)gs);
    }
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    ai.pbMacContext = macbuf;
    ai.cbMacContext = 16;
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    kst("mac-without-chain");
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    ai.cbAAD = 5;
    ai.cbData = 7;
    r = xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    kst("nonzero-aad-data-fields");
    if (r == 60)
        kyn("tag-same", bytes_eq(tagbuf, tag4, 16));
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    fill(ivbuf, 16, 0);
    xq(0, k, gcm_p3, 60, &ai, ivbuf, 12, 60, 0);
    kst("with-iv");
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 64, F_BLOCK_PADDING);
    kst("padding");
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 2);
    kst("flags2");
    nl();
    // Size query, short output, empty message.
    line("auth", "gcm-size", 0, 0);
    fill(tagbuf, sizeof tagbuf, 0xCC);
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    res = PAT_U32;
    G(pEnc(k, (UCHAR *)gcm_p3, 60, &ai, 0, 0, 0, 0, &res, 0));
    kst("q");
    kcb("q-res", res);
    ks("q-tag", written(tagbuf, 16, 0xCC));
    kai(&ai);
    fill(tagbuf, sizeof tagbuf, 0xCC);
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
    gprep();
    res = PAT_U32;
    G(pEnc(k, (UCHAR *)gcm_p3, 60, &ai, 0, 0, GOUT, 59, &res, 0));
    kst("short");
    kcb("short-res", res);
    kd("short-wrote", changed_count(GOUT, 59, 0xCC));
    ks("short-tag", written(tagbuf, 16, 0xCC));
    fill(tagbuf, sizeof tagbuf, 0xCC);
    ai_init(&ai, zero64, 12, 0, 0, tagbuf, 16);
    res = PAT_U32;
    G(pEnc(k, 0, 0, &ai, 0, 0, 0, 0, &res, 0));
    kst("empty-all-null");
    kcb("empty-res", res);
    if (ok())
        kv("empty-tag", tagbuf, 16);
    nl();
    // Decryption failures: tag, ciphertext, AAD; the output buffer after.
    static const char *fails[] = {"good", "tag-bit", "ct-bit", "aad-bit", "tag12-prefix", "tag12-wrong"};
    for (unsigned i = 0; i < N(fails); i++) {
        static unsigned char ct[64], tg[16], ad[20];
        cp_(ct, ct4, 60);
        cp_(tg, tag4, 16);
        cp_(ad, gcm_a4, 20);
        ULONG tl = 16;
        if (i == 1)
            tg[0] ^= 1;
        if (i == 2)
            ct[5] ^= 1;
        if (i == 3)
            ad[19] ^= 1;
        if (i == 4)
            tl = 12;
        if (i == 5) {
            tl = 12;
            tg[11] ^= 1;
        }
        ai_init(&ai, gcm_iv3, 12, ad, 20, tg, tl);
        line("auth", "gcm-dec", 0, fails[i]);
        r = xrun(1, k, ct, 60, &ai, 0, 0, 60, 0);
        kd("zeros", zero_count(GOUT, 60));
        kyn("plaintext-visible", bytes_eq(GOUT, gcm_p3, 16));
        nl();
    }
    // In place, encryption and decryption.
    {
        static unsigned char ip[64];
        cp_(ip, gcm_p3, 60);
        fill(tagbuf, sizeof tagbuf, 0xCC);
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
        res = PAT_U32;
        G(pEnc(k, ip, 60, &ai, 0, 0, ip, 60, &res, 0));
        line("auth", "gcm-inplace", 0, 0);
        kst("enc");
        kyn("same", bytes_eq(ip, ct4, 60) && bytes_eq(tagbuf, tag4, 16));
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tagbuf, 16);
        G(pDec(k, ip, 60, &ai, 0, 0, ip, 60, &res, 0));
        kst("dec");
        kyn("dec-same", bytes_eq(ip, gcm_p3, 60));
        // A failing in-place decryption: what is left in the buffer?
        cp_(ip, ct4, 60);
        static unsigned char tg[16];
        cp_(tg, tag4, 16);
        tg[3] ^= 0x80;
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        G(pDec(k, ip, 60, &ai, 0, 0, ip, 60, &res, 0));
        kst("dec-bad");
        ks("left", bytes_eq(ip, ct4, 60) ? "ciphertext" : bytes_eq(ip, gcm_p3, 60) ? "plaintext" : zero_count(ip, 60) == 60 ? "zeros" : "other");
        nl();
    }
    destroy(k);
    // CCM: nonce and tag lengths, failures.
    k = key_of(L"AES", L"ChainingModeCCM", ccm_k, 16);
    if (k) {
        line("auth", "ccm-nonce", 0, 0);
        for (ULONG n = 0; n <= 16; n++) {
            fill(tagbuf, sizeof tagbuf, 0xCC);
            ai_init(&ai, ccm_nonce, n, ccm_aad, 8, tagbuf, 4);
            r = xq(0, k, ccm_pt, 4, &ai, 0, 0, 4, 0);
            sp("n");
            dec(n);
            out(":");
            hex(ge ? ge : (ULONG)gs);
        }
        nl();
        line("auth", "ccm-tag", 0, 0);
        for (ULONG t = 0; t <= 18; t++) {
            fill(tagbuf, sizeof tagbuf, 0xCC);
            ai_init(&ai, ccm_nonce, 7, ccm_aad, 8, t ? tagbuf : 0, t);
            r = xq(0, k, ccm_pt, 4, &ai, 0, 0, 4, 0);
            sp("t");
            dec(t);
            out(":");
            hex(ge ? ge : (ULONG)gs);
            if (r == 4 && t) {
                out(":");
                put_hexbytes(tagbuf, t);
            }
        }
        nl();
        // Decryption failure and size query.
        fill(tagbuf, sizeof tagbuf, 0xCC);
        ai_init(&ai, ccm_nonce, 12, ccm_aad, 20, tagbuf, 8);
        r = xq(0, k, ccm_pt, 24, &ai, 0, 0, 24, 0);
        static unsigned char cct[32], ctg[16];
        cp_(cct, GOUT, 24);
        cp_(ctg, tagbuf, 8);
        ctg[0] ^= 1;
        ai_init(&ai, ccm_nonce, 12, ccm_aad, 20, ctg, 8);
        line("auth", "ccm-dec", 0, "tag-bit");
        xrun(1, k, cct, 24, &ai, 0, 0, 24, 0);
        kd("zeros", zero_count(GOUT, 24));
        kyn("plaintext-visible", bytes_eq(GOUT, ccm_pt, 16));
        nl();
        ai_init(&ai, ccm_nonce, 12, ccm_aad, 20, tagbuf, 8);
        res = PAT_U32;
        G(pEnc(k, ccm_pt, 24, &ai, 0, 0, 0, 0, &res, 0));
        line("auth", "ccm-size", 0, 0);
        kst("q");
        kcb("q-res", res);
        ai_init(&ai, ccm_nonce, 12, 0, 0, tagbuf, 8);
        res = PAT_U32;
        G(pEnc(k, 0, 0, &ai, 0, 0, 0, 0, &res, 0));
        kst("empty-all-null");
        if (ok())
            kv("empty-tag", tagbuf, 8);
        nl();
        destroy(k);
    }
    // ChaCha20-Poly1305.
    k = key_of(L"CHACHA20_POLY1305", 0, cc_key, 32);
    if (k) {
        line("auth", "chacha-nonce", 0, 0);
        static const ULONG cn[] = {0, 8, 11, 12, 13, 16, 24};
        for (unsigned i = 0; i < N(cn); i++) {
            ai_init(&ai, pattern, cn[i], cc_aad, 12, tagbuf, 16);
            xq(0, k, cc_pt, 16, &ai, 0, 0, 16, 0);
            sp("n");
            dec(cn[i]);
            out(":");
            hex(ge ? ge : (ULONG)gs);
        }
        nl();
        line("auth", "chacha-tag", 0, 0);
        static const ULONG ct_[] = {0, 1, 12, 15, 16, 17, 32};
        for (unsigned i = 0; i < N(ct_); i++) {
            fill(tagbuf, sizeof tagbuf, 0xCC);
            ai_init(&ai, cc_nonce, 12, cc_aad, 12, ct_[i] ? tagbuf : 0, ct_[i]);
            xq(0, k, cc_pt, 16, &ai, 0, 0, 16, 0);
            sp("t");
            dec(ct_[i]);
            out(":");
            hex(ge ? ge : (ULONG)gs);
        }
        nl();
        // Failure, empty, IV, no structure.
        fill(tagbuf, sizeof tagbuf, 0xCC);
        ai_init(&ai, cc_nonce, 12, cc_aad, 12, tagbuf, 16);
        r = xq(0, k, cc_pt, 114, &ai, 0, 0, 114, 0);
        static unsigned char cct[128], ctg[16];
        cp_(cct, GOUT, 114);
        cp_(ctg, tagbuf, 16);
        ctg[15] ^= 1;
        ai_init(&ai, cc_nonce, 12, cc_aad, 12, ctg, 16);
        line("auth", "chacha-dec", 0, "tag-bit");
        xrun(1, k, cct, 114, &ai, 0, 0, 114, 0);
        kd("zeros", zero_count(GOUT, 114));
        kyn("plaintext-visible", bytes_eq(GOUT, (const unsigned char *)cc_pt, 16));
        nl();
        line("auth", "chacha-args", 0, 0);
        ai_init(&ai, cc_nonce, 12, 0, 0, tagbuf, 16);
        res = PAT_U32;
        G(pEnc(k, 0, 0, &ai, 0, 0, 0, 0, &res, 0));
        kst("empty-all-null");
        if (ok())
            kv("empty-tag", tagbuf, 16);
        res = PAT_U32;
        G(pEnc(k, (UCHAR *)cc_pt, 16, 0, 0, 0, GOUT, 16, &res, 0));
        kst("no-padinfo");
        ai_init(&ai, cc_nonce, 12, cc_aad, 12, tagbuf, 16);
        fill(ivbuf, 16, 0);
        G(pEnc(k, (UCHAR *)cc_pt, 16, &ai, ivbuf, 12, GOUT, 16, &res, 0));
        kst("with-iv");
        ai_init(&ai, cc_nonce, 12, cc_aad, 12, tagbuf, 16);
        res = PAT_U32;
        G(pEnc(k, (UCHAR *)cc_pt, 114, &ai, 0, 0, 0, 0, &res, 0));
        kst("q");
        kcb("q-res", res);
        nl();
        destroy(k);
    }
    close_all();
}

// ------------------------------------------------------------ chain

/// One chained call: " <k>-st= res= ai-aad= ai-data= ai-flags= mac= tag=".
static ULONG chain_call(const char *k, int dec_, BH key, const UCHAR *in, ULONG n, AI_ *ai, UCHAR *out_, ULONG fl_ai) {
    ai->dwFlags = (ai->dwFlags & ~F_CHAIN) | fl_ai;
    ULONG res = PAT_U32;
    G((dec_ ? pDec : pEnc)(key, (UCHAR *)in, n, ai, 0, 0, out_, n, &res, 0));
    static char kk[48];
    cp_(kk, k, slen_(k) + 1);
    lstrcatA(kk, "-st");
    kst(kk);
    out(":");
    if (res == PAT_U32)
        out("untouched");
    else
        dec(res);
    out(":aad=");
    dec(ai->cbAAD);
    out(":data=");
    dec((long long)ai->cbData);
    out(":flags=");
    hex(ai->dwFlags);
    if (ai->pbMacContext) {
        out(":mac=");
        put_hexbytes(ai->pbMacContext, ai->cbMacContext <= 32 ? ai->cbMacContext : 32);
    }
    return ok() ? res : PAT_U32;
}

static void fam_chain(void) {
    if (!need("chain", 1))
        return;
    static AI_ ai, ai2;
    static unsigned char ct[128], tg[16], tg2[16], mac2[64];
    BH k = key_of(L"AES", L"ChainingModeGCM", gcm_k3, 16);
    if (!k)
        return;
    // One-shot reference over test case 4's inputs (60 bytes, 20 AAD) and
    // a 64-byte version (test case 3 with test case 4's AAD).
    static unsigned char ref60[64], reft60[16], ref64[64], reft64[16];
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, reft60, 16);
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    cp_(ref60, GOUT, 60);
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, reft64, 16);
    xq(0, k, gcm_p3, 64, &ai, 0, 0, 64, 0);
    cp_(ref64, GOUT, 64);
    // A: 16 + 16 + 32, AAD on every call (the same structure).
    static const struct {
        const char *t;
        ULONG c1, c2, c3;
        ULONG total;
    } plans[] = {{"16-16-32", 16, 16, 32, 64}, {"32-32-0", 32, 32, 0, 64}, {"16-16-28", 16, 16, 28, 60},
                 {"5-59", 5, 55, 0, 60},       {"0-64", 0, 64, 0, 64},     {"17-47", 17, 43, 0, 60}};
    for (unsigned p = 0; p < N(plans); p++) {
        fill(macbuf, sizeof macbuf, 0xCC);
        fill(tg, sizeof tg, 0xCC);
        fill(ct, sizeof ct, 0xCC);
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        line("chain", "gcm", 0, plans[p].t);
        ULONG at = 0;
        ULONG cs[3] = {plans[p].c1, plans[p].c2, plans[p].c3};
        int ok_all = 1;
        for (int i = 0; i < 3; i++) {
            int last = i == 2 || (i == 1 && plans[p].c3 == 0);
            if (i == 2 && plans[p].c3 == 0)
                break;
            static char nm[8] = "c0";
            nm[1] = (char)('1' + i);
            ULONG r = chain_call(nm, 0, k, gcm_p3 + at, cs[i], &ai, ct + at, last ? 0 : F_CHAIN);
            out(":tag=");
            out(written(tg, 16, 0xCC));
            if (r == PAT_U32) {
                ok_all = 0;
                break;
            }
            at += cs[i];
        }
        if (ok_all) {
            const unsigned char *rc = plans[p].total == 64 ? ref64 : ref60;
            const unsigned char *rt = plans[p].total == 64 ? reft64 : reft60;
            kyn("ct-same", bytes_eq(ct, rc, plans[p].total));
            kyn("tag-same", bytes_eq(tg, rt, 16));
            kv("tag", tg, 16);
        }
        nl();
    }
    // MAC context sizes and a missing one.
    line("chain", "gcm-mac", 0, 0);
    static const ULONG ml[] = {0, 15, 16, 17, 32};
    for (unsigned i = 0; i < N(ml); i++) {
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        ai.pbMacContext = ml[i] ? macbuf : 0;
        ai.cbMacContext = ml[i];
        ai.dwFlags = F_CHAIN;
        ULONG res = PAT_U32;
        G(pEnc(k, (UCHAR *)gcm_p3, 16, &ai, 0, 0, ct, 16, &res, 0));
        sp("m");
        dec(ml[i]);
        out(":");
        hex(ge ? ge : (ULONG)gs);
        out(":flags=");
        hex(ai.dwFlags);
    }
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
    ai.pbMacContext = 0;
    ai.cbMacContext = 16;
    ai.dwFlags = F_CHAIN;
    ULONG res = PAT_U32;
    G(pEnc(k, (UCHAR *)gcm_p3, 16, &ai, 0, 0, ct, 16, &res, 0));
    kst("null-mac-16");
    nl();
    // AAD only on the first call (cleared afterwards), and only on the last.
    for (int v = 0; v < 2; v++) {
        fill(tg, sizeof tg, 0xCC);
        ai_init(&ai, gcm_iv3, 12, v == 0 ? gcm_a4 : 0, v == 0 ? 20 : 0, tg, 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        line("chain", "gcm-aad", 0, v == 0 ? "first-only" : "last-only");
        ULONG r1 = chain_call("c1", 0, k, gcm_p3, 32, &ai, ct, F_CHAIN);
        if (v == 0) {
            ai.pbAuthData = 0;
            ai.cbAuthData = 0;
        } else {
            ai.pbAuthData = (UCHAR *)gcm_a4;
            ai.cbAuthData = 20;
        }
        ULONG r2 = r1 == PAT_U32 ? PAT_U32 : chain_call("c2", 0, k, gcm_p3 + 32, 32, &ai, ct + 32, 0);
        if (r2 != PAT_U32) {
            kyn("ct-same", bytes_eq(ct, ref64, 64));
            kyn("tag-same", bytes_eq(tg, reft64, 16));
        }
        nl();
    }
    // Two chains interleaved on one key.
    {
        static unsigned char ct2[64];
        static const unsigned char iv2[12] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12};
        static unsigned char refb[64], reftb[16];
        ai_init(&ai2, iv2, 12, gcm_a4, 20, reftb, 16);
        xq(0, k, gcm_p3, 64, &ai2, 0, 0, 64, 0);
        cp_(refb, GOUT, 64);
        fill(macbuf, sizeof macbuf, 0);
        fill(mac2, sizeof mac2, 0);
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        ai_init(&ai2, iv2, 12, gcm_a4, 20, tg2, 16);
        ai2.pbMacContext = mac2;
        ai2.cbMacContext = 16;
        line("chain", "gcm-interleaved", 0, 0);
        chain_call("a1", 0, k, gcm_p3, 32, &ai, ct, F_CHAIN);
        chain_call("b1", 0, k, gcm_p3, 32, &ai2, ct2, F_CHAIN);
        chain_call("a2", 0, k, gcm_p3 + 32, 32, &ai, ct + 32, 0);
        chain_call("b2", 0, k, gcm_p3 + 32, 32, &ai2, ct2 + 32, 0);
        kyn("a-same", bytes_eq(ct, ref64, 64) && bytes_eq(tg, reft64, 16));
        kyn("b-same", bytes_eq(ct2, refb, 64) && bytes_eq(tg2, reftb, 16));
        nl();
    }
    // A chain continued on a duplicated key, and a plain call while a chain
    // is open.
    if (pDup) {
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        line("chain", "gcm-dup", 0, 0);
        chain_call("c1", 0, k, gcm_p3, 32, &ai, ct, F_CHAIN);
        BH d = 0;
        G(pDup(k, &d, 0, 0, 0));
        kst("dup");
        if (d) {
            ULONG r = chain_call("c2-on-dup", 0, d, gcm_p3 + 32, 32, &ai, ct + 32, 0);
            if (r != PAT_U32) {
                kyn("ct-same", bytes_eq(ct, ref64, 64));
                kyn("tag-same", bytes_eq(tg, reft64, 16));
            }
            pDestroyKey(d);
        }
        nl();
    }
    {
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        line("chain", "gcm-plain-call-mid-chain", 0, 0);
        chain_call("c1", 0, k, gcm_p3, 32, &ai, ct, F_CHAIN);
        ai_init(&ai2, gcm_iv3, 12, gcm_a4, 20, tg2, 16);
        ULONG r = xq(0, k, gcm_p3, 60, &ai2, 0, 0, 60, 0);
        kst("plain");
        if (r == 60)
            kyn("plain-same", bytes_eq(GOUT, ref60, 60) && bytes_eq(tg2, reft60, 16));
        r = chain_call("c2", 0, k, gcm_p3 + 32, 32, &ai, ct + 32, 0);
        if (r != PAT_U32)
            kyn("chain-same", bytes_eq(ct, ref64, 64) && bytes_eq(tg, reft64, 16));
        nl();
    }
    // Fields changed mid-chain: cbData, cbAAD, the nonce, the tag pointer.
    static const char *mods[] = {"data-zeroed", "aad-zeroed", "nonce-changed", "tag-null-mid", "flags-cleared-mid",
                                 "mac-copied"};
    for (unsigned m = 0; m < N(mods); m++) {
        static const unsigned char ivx[12] = {9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9};
        static unsigned char macx[64];
        fill(tg, sizeof tg, 0xCC);
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, m == 3 ? 0 : tg, m == 3 ? 0 : 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        line("chain", "gcm-mod", 0, mods[m]);
        ULONG r = chain_call("c1", 0, k, gcm_p3, 32, &ai, ct, F_CHAIN);
        if (m == 0)
            ai.cbData = 0;
        if (m == 1)
            ai.cbAAD = 0;
        if (m == 2)
            ai.pbNonce = (UCHAR *)ivx;
        if (m == 3) {
            ai.pbTag = tg;
            ai.cbTag = 16;
        }
        if (m == 4)
            ai.dwFlags = 0;
        if (m == 5) {
            cp_(macx, macbuf, 16);
            fill(macbuf, 16, 0);
            ai.pbMacContext = macx;
        }
        if (r != PAT_U32) {
            r = chain_call("c2", 0, k, gcm_p3 + 32, 32, &ai, ct + 32, 0);
            if (r != PAT_U32) {
                kyn("ct-same", bytes_eq(ct, ref64, 64));
                kyn("tag-same", bytes_eq(tg, reft64, 16));
            }
        }
        nl();
    }
    // A chained decryption, good and with a bad tag on the last call.
    for (int bad = 0; bad < 2; bad++) {
        static unsigned char pt[64], t2[16];
        cp_(t2, reft64, 16);
        if (bad)
            t2[0] ^= 1;
        fill(pt, sizeof pt, 0xCC);
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, t2, 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        line("chain", "gcm-dec", 0, bad ? "bad-tag" : "good");
        ULONG r = chain_call("c1", 1, k, ref64, 32, &ai, pt, F_CHAIN);
        kyn("c1-plain", bytes_eq(pt, gcm_p3, 32));
        if (r != PAT_U32) {
            chain_call("c2", 1, k, ref64 + 32, 32, &ai, pt + 32, 0);
            ks("c2-out", bytes_eq(pt + 32, gcm_p3 + 32, 32) ? "plaintext" : written(pt + 32, 32, 0xCC));
        }
        nl();
    }
    destroy(k);
    // CCM chained.
    k = key_of(L"AES", L"ChainingModeCCM", ccm_k, 16);
    if (k) {
        static unsigned char cref[32], ctref[8];
        ai_init(&ai, ccm_nonce, 12, ccm_aad, 20, ctref, 8);
        xq(0, k, ccm_pt, 32, &ai, 0, 0, 32, 0);
        cp_(cref, GOUT, 32);
        for (int preset = 0; preset < 2; preset++) {
            fill(tg, sizeof tg, 0xCC);
            ai_init(&ai, ccm_nonce, 12, ccm_aad, 20, tg, 8);
            ai.pbMacContext = macbuf;
            ai.cbMacContext = 16;
            if (preset)
                ai.cbData = 32;
            line("chain", "ccm", 0, preset ? "cbdata-preset" : "plain");
            ULONG r = chain_call("c1", 0, k, ccm_pt, 16, &ai, ct, F_CHAIN);
            if (r != PAT_U32) {
                r = chain_call("c2", 0, k, ccm_pt + 16, 16, &ai, ct + 16, 0);
                if (r != PAT_U32) {
                    kyn("ct-same", bytes_eq(ct, cref, 32));
                    kyn("tag-same", bytes_eq(tg, ctref, 8));
                }
            }
            nl();
        }
        destroy(k);
    }
    // ChaCha20-Poly1305 chained.
    k = key_of(L"CHACHA20_POLY1305", 0, cc_key, 32);
    if (k) {
        static unsigned char cref[128], ctref[16];
        ai_init(&ai, cc_nonce, 12, cc_aad, 12, ctref, 16);
        xq(0, k, cc_pt, 112, &ai, 0, 0, 112, 0);
        cp_(cref, GOUT, 112);
        static const ULONG cml[] = {16, 32};
        for (unsigned i = 0; i < N(cml); i++) {
            fill(tg, sizeof tg, 0xCC);
            ai_init(&ai, cc_nonce, 12, cc_aad, 12, tg, 16);
            ai.pbMacContext = macbuf;
            ai.cbMacContext = cml[i];
            line("chain", "chacha", 0, num(cml[i]));
            ULONG r = chain_call("c1", 0, k, (const UCHAR *)cc_pt, 64, &ai, ct, F_CHAIN);
            if (r != PAT_U32) {
                r = chain_call("c2", 0, k, (const UCHAR *)cc_pt + 64, 48, &ai, ct + 64, 0);
                if (r != PAT_U32) {
                    kyn("ct-same", bytes_eq(ct, cref, 112));
                    kyn("tag-same", bytes_eq(tg, ctref, 16));
                }
            }
            nl();
        }
        destroy(k);
    }
    close_all();
}

// ------------------------------------------------------------ xts

static void fam_xts(void) {
    if (!need("xts", 1))
        return;
    static unsigned char k1[32], k2[32];  // vector 1: zeros; vector 2: 0x11.. || 0x22..
    fill(k2, 16, 0x11);
    fill(k2 + 16, 16, 0x22);
    BH k = key_of(L"XTS-AES", 0, k1, 32);
    line("xts", "key", 0, "ieee1619-v1");
    kst("gen");
    if (k)
        kprop("msgblock", k, L"MessageBlockLength", 0);
    nl();
    if (!k)
        k = key_of(L"XTS-AES", 0, pattern, 32);
    if (!k) {
        close_all();
        return;
    }
    // Before any data unit size is set.
    static unsigned char seq[16];
    fill(seq, sizeof seq, 0);
    line("xts", "no-unit", 0, 0);
    xrun(0, k, zero64, 32, 0, seq, 8, 32, 0);
    nl();
    // Data unit sizes.
    line("xts", "unit", 0, 0);
    static const ULONG us[] = {0, 1, 15, 16, 17, 31, 32, 512, 4096, 4097, 65536};
    for (unsigned i = 0; i < N(us); i++) {
        NTSTATUS s = setd(k, L"MessageBlockLength", us[i]);
        sp("u");
        dec(us[i]);
        out(":");
        hex((ULONG)s);
    }
    kprop("read", k, L"MessageBlockLength", 0);
    nl();
    setd(k, L"MessageBlockLength", 32);
    // The sequence number's forms.
    static const struct {
        const char *t;
        ULONG cbiv;
        int null;
    } ivf[] = {{"iv8", 8, 0}, {"iv16", 16, 0}, {"iv4", 4, 0}, {"iv0", 0, 0}, {"null0", 0, 1}, {"null8", 8, 1}, {"iv12", 12, 0}};
    for (unsigned i = 0; i < N(ivf); i++) {
        fill(seq, sizeof seq, 0);
        line("xts", "v1", 0, ivf[i].t);
        xrun(0, k, zero64, 32, 0, ivf[i].null ? 0 : seq, ivf[i].cbiv, 32, 0);
        kv("iv-after", seq, 16);
        nl();
    }
    destroy(k);
    // Vector 2: Key1 0x11.., Key2 0x22.., sequence number 0x3333333333,
    // 32 bytes of 0x44.
    k = key_of(L"XTS-AES", 0, k2, 32);
    if (k) {
        setd(k, L"MessageBlockLength", 32);
        static unsigned char p2[32];
        fill(p2, 32, 0x44);
        for (int form = 0; form < 2; form++) {
            fill(seq, sizeof seq, 0);
            seq[0] = seq[1] = seq[2] = seq[3] = seq[4] = 0x33;
            line("xts", "v2", 0, form ? "iv16" : "iv8");
            xrun(0, k, p2, 32, 0, seq, form ? 16 : 8, 32, 0);
            kv("iv-after", seq, 16);
            nl();
        }
        destroy(k);
    }
    // Vector 4: Key1 2718.., Key2 3141.., sequence 0, 512 bytes 00..ff x2;
    // with data unit 512, and as 32-byte units (advance per unit).
    k = key_of(L"XTS-AES", 0, xts_k4, 32);
    if (k) {
        setd(k, L"MessageBlockLength", 512);
        fill(seq, sizeof seq, 0);
        line("xts", "v4", 0, "unit512");
        ULONG r = xrun(0, k, pattern, 512, 0, seq, 8, 512, 0);
        if (r == 512) {
            kv("first32", GOUT, 32);
            kv("last32", GOUT + 480, 32);
            cp_(save1, GOUT, 512);
        }
        kv("iv-after", seq, 16);
        fill(seq, sizeof seq, 0);
        ULONG d = xq(1, k, save1, 512, 0, seq, 8, 512, 0);
        kyn("dec-same", d == 512 && bytes_eq(GOUT, pattern, 512));
        nl();
        // Two data units in one call against two calls.
        setd(k, L"MessageBlockLength", 32);
        fill(seq, sizeof seq, 0);
        line("xts", "units", 0, "two-in-one-call");
        r = xrun(0, k, pattern, 64, 0, seq, 8, 64, 0);
        kv("iv-after", seq, 16);
        cp_(save1, GOUT, 64);
        fill(seq, sizeof seq, 0);
        xq(0, k, pattern, 32, 0, seq, 8, 32, 0);
        cp_(save2, GOUT, 32);
        fill(seq, sizeof seq, 0);
        seq[0] = 1;
        xq(0, k, pattern + 32, 32, 0, seq, 8, 32, 0);
        cp_(save2 + 32, GOUT, 32);
        kyn("second-unit-is-seq-plus-1", r == 64 && bytes_eq(save1, save2, 64));
        nl();
        // Lengths: not a multiple of the unit, shorter than a block,
        // shorter than the unit.
        static const ULONG ln[] = {16, 33, 48, 63, 8};
        line("xts", "lengths", 0, "unit32");
        for (unsigned i = 0; i < N(ln); i++) {
            fill(seq, sizeof seq, 0);
            ULONG res = PAT_U32;
            G(pEnc(k, pattern, ln[i], 0, seq, 8, GOUT, 128, &res, 0));
            sp("n");
            dec(ln[i]);
            out(":");
            hex(ge ? ge : (ULONG)gs);
        }
        nl();
        // A data unit that is not a multiple of 16 (ciphertext stealing).
        if (setd(k, L"MessageBlockLength", 17) == 0) {
            fill(seq, sizeof seq, 0);
            line("xts", "unit17", 0, 0);
            xrun(0, k, pattern, 17, 0, seq, 8, 17, 0);
            nl();
        }
        destroy(k);
    }
    // Key lengths and identical halves.
    line("xts", "keys", 0, 0);
    static const ULONG kl[] = {16, 32, 48, 64, 65};
    for (unsigned i = 0; i < N(kl); i++) {
        BH kk = key_of(L"XTS-AES", 0, pattern, kl[i]);
        sp("len");
        dec(kl[i]);
        out(":");
        hex(kk ? 0 : (ge ? ge : (ULONG)gs));
        destroy(kk);
    }
    static unsigned char same[64];
    fill(same, sizeof same, 0x5a);
    BH kk = key_of(L"XTS-AES", 0, same, 32);
    kx("identical-halves-32", kk ? 0 : (ge ? ge : (ULONG)gs));
    if (kk) {
        setd(kk, L"MessageBlockLength", 32);
        fill(seq, sizeof seq, 0);
        ULONG res = PAT_U32;
        G(pEnc(kk, pattern, 32, 0, seq, 8, GOUT, 32, &res, 0));
        kst("identical-halves-encrypt");
    }
    destroy(kk);
    nl();
    close_all();
}

// ------------------------------------------------------------ kdfkey

static void fam_kdfkey(void) {
    if (!need("kdfkey", pExport && pImport))
        return;
    BH a = open_alg(L"SP800_108_CTR_HMAC", 0);
    BH k = mkkey(a, pattern, 32);
    line("kdfkey", "sp800-108-key", 0, 0);
    kst("gen");
    if (k) {
        ULONG res = PAT_U32;
        G(pEnc(k, pattern, 16, 0, 0, 0, GOUT, 16, &res, 0));
        kst("encrypt");
        G(pDec(k, pattern, 16, 0, 0, 0, GOUT, 16, &res, 0));
        kst("decrypt");
        ULONG r = exp_q(k, 0, KEY_DATA_BLOB_, 0, 0);
        kst("keydata-q");
        kcb("keydata-q-res", r);
        r = exp_q(k, 0, KEY_DATA_BLOB_, blob, sizeof blob);
        kst("keydata");
        if (ok() && r <= 64)
            kv("blob", blob, r);
        r = exp_q(k, 0, OPAQUE_BLOB, blob, sizeof blob);
        kst("opaque");
        kcb("opaque-res", r);
        if (pDup) {
            BH d = 0;
            G(pDup(k, &d, 0, 0, 0));
            kst("dup");
            if (ok() && d) {
                kprop("dup-keylen", d, L"KeyLength", 0);
                pDestroyKey(d);
            }
        }
        kx("set-mode", (ULONG)setw(k, L"ChainingMode", L"ChainingModeECB"));
        destroy(k);
    }
    nl();
    // KEY_DATA_BLOB imported into key derivation algorithms.
    static const WCHAR *kd_[] = {L"PBKDF2", L"SP800_108_CTR_HMAC", L"HKDF", L"CAPI_KDF"};
    line("kdfkey", "import", 0, 0);
    ((ULONG *)blob)[0] = 0x4d42444b;
    ((ULONG *)blob)[1] = 1;
    ((ULONG *)blob)[2] = 16;
    cp_(blob + 12, pattern, 16);
    for (unsigned i = 0; i < N(kd_); i++) {
        BH alg = open_alg(kd_[i], 0);
        BH ki = PAT_PTR;
        G(pImport(alg, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 0));
        kname(kd_[i]);
        hex(ge ? ge : (ULONG)gs);
        if (ok() && ki != PAT_PTR) {
            out(":keylen:");
            dec(get_u32(ki, L"KeyLength"));
            pDestroyKey(ki);
        }
    }
    nl();
    // An AES key as a KDF key's export key; a hash handle to Encrypt.
    line("kdfkey", "other-handles", 0, 0);
    if (pCreateHash) {
        BH sha = open_alg(L"SHA256", 0);
        BH h = 0;
        if (sha && pCreateHash(sha, &h, 0, 0, 0, 0, 0) == 0) {
            ULONG res = PAT_U32;
            G(pEnc(h, pattern, 16, 0, 0, 0, GOUT, 16, &res, 0));
            kst("hash-encrypt");
            G(pExport(h, 0, KEY_DATA_BLOB_, blob, sizeof blob, &res, 0));
            kst("hash-export");
            pDestroyHash(h);
        }
    }
    BH aes = open_alg(L"AES", 0);
    ULONG res = PAT_U32;
    G(pEnc(aes, pattern, 16, 0, 0, 0, GOUT, 16, &res, 0));
    kst("alg-encrypt");
    G(pEnc((BH)0x1a1, pattern, 16, 0, 0, 0, GOUT, 16, &res, 0));
    kst("pseudo-encrypt");
    G(pEnc(0, pattern, 16, 0, 0, 0, GOUT, 16, &res, 0));
    kst("null-encrypt");
    nl();
    close_all();
}

// ------------------------------------------------------------ asym

static void fam_asym(void) {
    if (!need("asym", pExport && pImport))
        return;
    line("asym", "symmetric-side", 0, 0);
    // Asymmetric algorithm handles in the symmetric key functions.
    static const WCHAR *aa[] = {L"RSA", L"ECDH_P256", L"ECDSA_P256", L"DH", L"DSA"};
    ((ULONG *)blob)[0] = 0x4d42444b;
    ((ULONG *)blob)[1] = 1;
    ((ULONG *)blob)[2] = 16;
    cp_(blob + 12, pattern, 16);
    for (unsigned i = 0; i < N(aa); i++) {
        BH alg = open_alg(aa[i], 0);
        BH ki = PAT_PTR;
        G(pImport(alg, 0, KEY_DATA_BLOB_, &ki, 0, 0, blob, 28, 0));
        sp("import-");
        put_name(aa[i], wlen(aa[i]));
        out(":");
        hex(ge ? ge : (ULONG)gs);
        if (ok() && ki != PAT_PTR)
            pDestroyKey(ki);
    }
    BH aes = open_alg(L"AES", 0);
    BH ki = PAT_PTR;
    G(pImport(aes, 0, L"RSAPUBLICBLOB", &ki, 0, 0, blob, 28, 0));
    kst("import-rsapublic-into-aes");
    nl();
    // An asymmetric key (RSA 512, ECDH P-256) in the symmetric functions.
    if (pGenKeyPair && pFinalizeKeyPair) {
        static const struct {
            const WCHAR *alg;
            ULONG bits;
        } kp[] = {{L"RSA", 512}, {L"ECDH_P256", 256}};
        for (unsigned i = 0; i < N(kp); i++) {
            BH alg = open_alg(kp[i].alg, 0);
            BH k = 0;
            G(pGenKeyPair(alg, &k, kp[i].bits, 0));
            line("asym", "keypair", kp[i].alg, 0);
            kst("gen");
            if (ok() && k) {
                G(pFinalizeKeyPair(k, 0));
                kst("finalize");
                if (pDup) {
                    BH d = PAT_PTR;
                    G(pDup(k, &d, 0, 0, 0));
                    kst("dup");
                    if (ok() && d != PAT_PTR)
                        pDestroyKey(d);
                }
                ULONG res = PAT_U32;
                G(pExport(k, 0, KEY_DATA_BLOB_, blob2, sizeof blob2, &res, 0));
                kst("export-keydata");
                G(pExport(k, 0, OPAQUE_BLOB, blob2, sizeof blob2, &res, 0));
                kst("export-opaque");
                BH sk = mkkey(aes, pattern, 16);
                G(pExport(sk, k, AES_WRAP_BLOB, blob2, sizeof blob2, &res, 0));
                kst("as-wrap-kek");
                destroy(sk);
                G(pSet(k, L"ChainingMode", (UCHAR *)L"ChainingModeECB", 32, 0));
                kst("set-mode");
                static AI_ ai;
                ai_init(&ai, gcm_iv3, 12, 0, 0, tagbuf, 16);
                res = PAT_U32;
                G(pEnc(k, pattern, 16, &ai, 0, 0, 0, 0, &res, 0));
                kst("encrypt-auth-info");
                res = PAT_U32;
                G(pEnc(k, pattern, 16, 0, ivbuf, 16, 0, 0, &res, 0));
                kst("encrypt-iv");
                G(pDestroyKey(k));
                kst("destroy");
            }
            nl();
        }
    }
    close_all();
}

// ------------------------------------------------------------ prec

static void fam_prec(void) {
    if (!need("prec", pExport && pImport))
        return;
    BH aes = open_alg(L"AES", 0);
    BH k = mkkey(aes, a38_k128, 16);
    BH g = key_of(L"AES", L"ChainingModeGCM", gcm_k3, 16);
    ULONG res = PAT_U32;
    static AI_ bad;
    ai_init(&bad, gcm_iv3, 12, 0, 0, tagbuf, 16);
    bad.cbSize = 1;
    line("prec", "encrypt", 0, 0);
    G(pEnc(0, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, 0, 0));
    kst("nullkey-nullres");
    G(pEnc(0, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, &res, 0x80000000u));
    kst("nullkey-badflags");
    G(pEnc(k, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, 0, 0x80000000u));
    kst("nullres-badflags");
    G(pEnc(k, (UCHAR *)a38_pt, 16, 0, ivbuf, 8, GOUT, 16, &res, 0x80000000u));
    kst("badflags-badiv");
    G(pEnc(k, (UCHAR *)a38_pt, 15, 0, ivbuf, 8, GOUT, 16, &res, 0));
    kst("notmultiple-badiv");
    res = PAT_U32;
    G(pEnc(k, (UCHAR *)a38_pt, 15, 0, ivbuf, 16, GOUT, 4, &res, 0));
    kst("notmultiple-short");
    kcb("notmultiple-short-res", res);
    res = PAT_U32;
    G(pEnc(k, (UCHAR *)a38_pt, 32, 0, ivbuf, 8, GOUT, 4, &res, 0));
    kst("badiv-short");
    kcb("badiv-short-res", res);
    G(pEnc(k, (UCHAR *)a38_pt, 16, &bad, ivbuf, 16, GOUT, 16, &res, 0));
    kst("padinfo-on-cbc-badiv-ok");
    G(pEnc(k, (UCHAR *)a38_pt, 15, &bad, ivbuf, 16, GOUT, 16, &res, 0));
    kst("padinfo-notmultiple");
    G(pEnc(g, (UCHAR *)a38_pt, 16, &bad, 0, 0, GOUT, 16, 0, 0));
    kst("gcm-badstruct-nullres");
    G(pEnc(g, (UCHAR *)a38_pt, 16, &bad, 0, 0, GOUT, 16, &res, 1));
    kst("gcm-badstruct-padding");
    G(pEnc(g, (UCHAR *)a38_pt, 16, &bad, ivbuf, 16, GOUT, 16, &res, 0));
    kst("gcm-badstruct-iv");
    res = PAT_U32;
    G(pEnc(g, (UCHAR *)a38_pt, 16, &bad, 0, 0, GOUT, 4, &res, 0));
    kst("gcm-badstruct-short");
    kcb("gcm-badstruct-short-res", res);
    static AI_ badn;
    ai_init(&badn, gcm_iv3, 3, 0, 0, tagbuf, 16);
    res = PAT_U32;
    G(pEnc(g, (UCHAR *)a38_pt, 16, &badn, 0, 0, GOUT, 4, &res, 0));
    kst("gcm-badnonce-short");
    kcb("gcm-badnonce-short-res", res);
    ai_init(&badn, gcm_iv3, 12, 0, 0, tagbuf, 3);
    res = PAT_U32;
    G(pEnc(g, (UCHAR *)a38_pt, 16, &badn, 0, 0, GOUT, 4, &res, 0));
    kst("gcm-badtag-short");
    kcb("gcm-badtag-short-res", res);
    nl();
    line("prec", "decrypt", 0, 0);
    G(pDec(0, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, 0, 0));
    kst("nullkey-nullres");
    G(pDec(k, (UCHAR *)a38_pt, 15, 0, ivbuf, 8, GOUT, 16, &res, 1));
    kst("notmultiple-badiv-padding");
    res = PAT_U32;
    G(pDec(k, (UCHAR *)a38_pt, 32, 0, ivbuf, 16, GOUT, 4, &res, 1));
    kst("short-padding");
    kcb("short-padding-res", res);
    nl();
    line("prec", "genkey", 0, 0);
    BH kk = PAT_PTR;
    G(pGenKey(0, 0, 0, 0, pattern, 16, 0));
    kst("nullalg-nullout");
    G(pGenKey(aes, &kk, 0, 0, pattern, 3, 1));
    kst("badflags-badlen");
    G(pGenKey(aes, &kk, kobj, 10, pattern, 16, 1));
    kst("short-badflags");
    G(pGenKey(aes, &kk, kobj, 10, pattern, 3, 0));
    kst("short-badlen");
    G(pGenKey(aes, 0, kobj, 10, pattern, 3, 1));
    kst("nullout-short-badlen-badflags");
    G(pGenKey(aes, &kk, 0, 10, 0, 16, 0));
    kst("nullbuf-len-nullsecret");
    nl();
    line("prec", "import", 0, 0);
    ((ULONG *)blob)[0] = 0;
    ((ULONG *)blob)[1] = 1;
    ((ULONG *)blob)[2] = 16;
    G(pImport(0, 0, L"Foo", &kk, 0, 0, blob, 28, 0));
    kst("nullalg-badtype");
    G(pImport(aes, 0, L"Foo", 0, 0, 0, blob, 28, 0));
    kst("badtype-nullout");
    G(pImport(aes, 0, KEY_DATA_BLOB_, &kk, kobj, 10, blob, 28, 0));
    kst("badmagic-short");
    G(pImport(aes, 0, KEY_DATA_BLOB_, 0, 0, 0, blob, 28, 0));
    kst("badmagic-nullout");
    G(pImport(aes, 0, KEY_DATA_BLOB_, &kk, 0, 0, blob, 28, 1));
    kst("badmagic-flags");
    nl();
    line("prec", "export", 0, 0);
    G(pExport(0, 0, KEY_DATA_BLOB_, blob, sizeof blob, 0, 0));
    kst("nullkey-nullres");
    G(pExport(k, 0, L"Foo", blob, sizeof blob, 0, 0));
    kst("badtype-nullres");
    G(pExport(k, 0, L"Foo", blob, sizeof blob, &res, 1));
    kst("badtype-flags");
    res = PAT_U32;
    G(pExport(k, 0, KEY_DATA_BLOB_, blob, 4, &res, 1));
    kst("short-flags");
    kcb("short-flags-res", res);
    nl();
    if (pDup) {
        line("prec", "dup", 0, 0);
        G(pDup(k, 0, 0, 0, 1));
        kst("nullout-flags");
        G(pDup(k, &kk, kobj, 10, 1));
        kst("short-flags");
        G(pDup(0, 0, 0, 0, 0));
        kst("nullkey-nullout");
        nl();
    }
    destroy(k);
    destroy(g);
    close_all();
}

// ------------------------------------------------------------ thread

static BH thr_key;
static volatile LONG thr_bad;
static int thr_rc4;

static DWORD WINAPI thr_fn(void *arg) {
    (void)arg;
    unsigned char o[64];
    unsigned char iv[16];
    for (int i = 0; i < 2000; i++) {
        ULONG res = 0;
        if (thr_rc4) {
            if (pEnc(thr_key, zero64, 16, 0, 0, 0, o, 16, &res, 0) != 0 || res != 16)
                InterlockedIncrement(&thr_bad);
        } else {
            cp_(iv, a38_iv, 16);
            if (pEnc(thr_key, (UCHAR *)a38_pt, 64, 0, iv, 16, o, 64, &res, 0) != 0 || res != 64 ||
                !bytes_eq(o, save1, 64))
                InterlockedIncrement(&thr_bad);
        }
    }
    return 0;
}

static void fam_thread(void) {
    if (!need("thread", 1))
        return;
    // A CBC key used by two threads at once, each with its own IV buffer.
    thr_key = key_of(L"AES", 0, a38_k128, 16);
    if (!thr_key)
        return;
    cp_(ivbuf, a38_iv, 16);
    xq(0, thr_key, a38_pt, 64, 0, ivbuf, 16, 64, 0);
    cp_(save1, GOUT, 64);
    thr_bad = 0;
    thr_rc4 = 0;
    HANDLE th[2];
    th[0] = CreateThread(0, 0, thr_fn, 0, 0, 0);
    th[1] = CreateThread(0, 0, thr_fn, 0, 0, 0);
    WaitForMultipleObjects(2, th, TRUE, 30000);
    CloseHandle(th[0]);
    CloseHandle(th[1]);
    line("thread", "cbc-two-threads", 0, 0);
    kd("bad", thr_bad);
    nl();
    destroy(thr_key);
    // RC4: 2 x 2000 x 16 bytes from one key in two threads; then the next
    // 16 bytes against a key that produced 64000 bytes alone.
    static const unsigned char k5[5] = {1, 2, 3, 4, 5};
    thr_key = key_of(L"RC4", 0, k5, 5);
    BH ref = key_of(L"RC4", 0, k5, 5);
    if (thr_key && ref) {
        thr_bad = 0;
        thr_rc4 = 1;
        th[0] = CreateThread(0, 0, thr_fn, 0, 0, 0);
        th[1] = CreateThread(0, 0, thr_fn, 0, 0, 0);
        WaitForMultipleObjects(2, th, TRUE, 30000);
        CloseHandle(th[0]);
        CloseHandle(th[1]);
        for (int i = 0; i < 4000; i++)
            xq(0, ref, zero64, 16, 0, 0, 0, 16, 0);
        xq(0, ref, zero64, 16, 0, 0, 0, 16, 0);
        cp_(save2, GOUT, 16);
        xq(0, thr_key, zero64, 16, 0, 0, 0, 16, 0);
        line("thread", "rc4-two-threads", 0, 0);
        kd("bad", thr_bad);
        kyn("next16-same-as-serial", bytes_eq(GOUT, save2, 16));
        nl();
    }
    destroy(thr_key);
    destroy(ref);
    close_all();
}

// ------------------------------------------------------------ hazard

static void fam_hazard(void) {
    if (!need("hazard", pExport && pImport))
        return;
    unsigned char *res_ = VirtualAlloc(0, 0x20000, MEM_RESERVE, PAGE_NOACCESS);
    unsigned char *page = res_ ? VirtualAlloc(res_, 0x1000, MEM_COMMIT, PAGE_READWRITE) : 0;
    unsigned char *unmapped = res_ ? res_ + 0x10000 : 0;
    if (!unmapped || !page)
        return;
    BH aes = open_alg(L"AES", 0);
    BH k = mkkey(aes, a38_k128, 16);
    BH g = key_of(L"AES", L"ChainingModeGCM", gcm_k3, 16);
    ULONG res = PAT_U32;
    line("hazard", "unmapped", 0, 0);
    G(pEnc((BH)unmapped, (UCHAR *)a38_pt, 16, 0, 0, 0, GOUT, 16, &res, 0));
    kst("key");
    cp_(ivbuf, a38_iv, 16);
    G(pEnc(k, unmapped, 16, 0, ivbuf, 16, GOUT, 16, &res, 0));
    kst("input");
    ks("input-iv-changed", bytes_eq(ivbuf, a38_iv, 16) ? "no" : "yes");
    cp_(ivbuf, a38_iv, 16);
    G(pEnc(k, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, unmapped, 16, &res, 0));
    kst("output");
    ks("output-iv-changed", bytes_eq(ivbuf, a38_iv, 16) ? "no" : "yes");
    G(pEnc(k, (UCHAR *)a38_pt, 16, 0, unmapped, 16, GOUT, 16, &res, 0));
    kst("iv");
    G(pEnc(k, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, (ULONG *)unmapped, 0));
    kst("result");
    G(pEnc(g, (UCHAR *)a38_pt, 16, unmapped, 0, 0, GOUT, 16, &res, 0));
    kst("padinfo");
    static AI_ ai;
    ai_init(&ai, unmapped, 12, 0, 0, tagbuf, 16);
    G(pEnc(g, (UCHAR *)a38_pt, 16, &ai, 0, 0, GOUT, 16, &res, 0));
    kst("nonce");
    ai_init(&ai, gcm_iv3, 12, 0, 0, unmapped, 16);
    G(pEnc(g, (UCHAR *)a38_pt, 16, &ai, 0, 0, GOUT, 16, &res, 0));
    kst("tag");
    ai_init(&ai, gcm_iv3, 12, 0, 0, tagbuf, 16);
    ai.pbMacContext = unmapped;
    ai.cbMacContext = 16;
    ai.dwFlags = F_CHAIN;
    G(pEnc(g, (UCHAR *)a38_pt, 16, &ai, 0, 0, GOUT, 16, &res, 0));
    kst("mac");
    // An output that ends in the reserved page: how much was written, and
    // the IV?
    cp_(ivbuf, a38_iv, 16);
    fill(page, 0x1000, 0xCC);
    G(pEnc(k, (UCHAR *)a38_pt, 64, 0, ivbuf, 16, page + 0x1000 - 32, 64, &res, 0));
    kst("output-edge");
    kd("edge-wrote", changed_count(page + 0x1000 - 32, 32, 0xCC));
    ks("edge-iv-changed", bytes_eq(ivbuf, a38_iv, 16) ? "no" : "yes");
    G(pExport(k, 0, KEY_DATA_BLOB_, unmapped, 64, &res, 0));
    kst("export-output");
    BH ki = PAT_PTR;
    G(pImport(aes, 0, KEY_DATA_BLOB_, &ki, 0, 0, unmapped, 28, 0));
    kst("import-input");
    G(pGenKey(aes, &ki, 0, 0, unmapped, 16, 0));
    kst("genkey-secret");
    G(pGenKey(aes, &ki, page + 0x1000 - 100, 654, (UCHAR *)a38_k128, 16, 0));
    kst("genkey-buffer-edge");
    nl();
    // A misaligned value inside a live key's object.
    BH kk = mkkey(aes, pattern, 16);
    line("hazard", "misaligned", 0, 0);
    if (kk) {
        G(pDestroyKey((BH)((UCHAR *)kk + 1)));
        kst("destroy");
        cp_(ivbuf, a38_iv, 16);
        G(pEnc((BH)((UCHAR *)kk + 1), (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, &res, 0));
        kst("encrypt");
        G(pDestroyKey(kk));
        kst("destroy-real");
    }
    nl();
    // A stale provider-allocated key.
    BH s = mkkey(aes, a38_k128, 16);
    pDestroyKey(s);
    line("hazard", "stale", 0, 0);
    cp_(ivbuf, a38_iv, 16);
    G(pEnc(s, (UCHAR *)a38_pt, 16, 0, ivbuf, 16, GOUT, 16, &res, 0));
    kst("encrypt");
    G(pExport(s, 0, KEY_DATA_BLOB_, blob, sizeof blob, &res, 0));
    kst("export");
    nl();
    destroy(k);
    destroy(g);
    close_all();
}

// ------------------------------------------------------------ main

// ------------------------------------------------------------ r2 additions (D613 item 12)
//
// Appended in Task 37 slice 2a after run r1; the families above are
// unchanged. chain2 repeats r1's chained-call plans with a block-length
// pbIV (r1's chain family passed none and every first chained call failed);
// kopaque prints the opaque blobs whole (r1 printed only a hash for seven
// algorithms); kmore asks what r1 left open (D613 items 7, 9, 10).

/// One chained call with a pbIV: the status, result, structure fields, MAC
/// context, IV and whether the tag was written.
static ULONG chain2_call(const char *k, int dec_, BH key, const UCHAR *in, ULONG n, AI_ *ai, UCHAR *iv, ULONG cbiv,
                         UCHAR *out_, ULONG fl_ai) {
    ai->dwFlags = (ai->dwFlags & ~F_CHAIN) | fl_ai;
    ULONG res = PAT_U32;
    G((dec_ ? pDec : pEnc)(key, (UCHAR *)in, n, ai, iv, cbiv, out_, n, &res, 0));
    static char kk[48];
    cp_(kk, k, slen_(k) + 1);
    lstrcatA(kk, "-st");
    kst(kk);
    out(":");
    if (res == PAT_U32)
        out("untouched");
    else
        dec(res);
    out(":aad=");
    dec(ai->cbAAD);
    out(":data=");
    dec((long long)ai->cbData);
    out(":flags=");
    hex(ai->dwFlags);
    if (ai->pbMacContext) {
        out(":mac=");
        put_hexbytes(ai->pbMacContext, ai->cbMacContext <= 32 ? ai->cbMacContext : 32);
    }
    if (iv) {
        out(":iv=");
        put_hexbytes(iv, cbiv <= 16 ? cbiv : 16);
    }
    return ok() ? res : PAT_U32;
}

static void fam_chain2(void) {
    if (!need("chain2", 1))
        return;
    static AI_ ai;
    static unsigned char ct[128], pt[128], tg[16], iv2[32];
    BH k = key_of(L"AES", L"ChainingModeGCM", gcm_k3, 16);
    if (!k)
        return;
    static unsigned char ref60[64], reft60[16], ref64[64], reft64[16];
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, reft60, 16);
    xq(0, k, gcm_p3, 60, &ai, 0, 0, 60, 0);
    cp_(ref60, GOUT, 60);
    ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, reft64, 16);
    xq(0, k, gcm_p3, 64, &ai, 0, 0, 64, 0);
    cp_(ref64, GOUT, 64);
    static const struct {
        const char *t;
        ULONG c1, c2, c3, total, cbiv, cbmac;
    } plans[] = {{"16-16-32", 16, 16, 32, 64, 16, 16}, {"32-32-0", 32, 32, 0, 64, 16, 16},
                 {"16-16-28", 16, 16, 28, 60, 16, 16}, {"5-59", 5, 55, 0, 60, 16, 16},
                 {"0-64", 0, 64, 0, 64, 16, 16},       {"17-47", 17, 43, 0, 60, 16, 16},
                 {"iv12-16-48", 16, 48, 0, 64, 12, 16}, {"iv32-16-48", 16, 48, 0, 64, 32, 16},
                 {"mac15-16-48", 16, 48, 0, 64, 16, 15}, {"mac32-16-48", 16, 48, 0, 64, 16, 32},
                 {"mac0-16-48", 16, 48, 0, 64, 16, 0}};
    for (int dec_ = 0; dec_ < 2; dec_++) {
        for (unsigned p = 0; p < N(plans); p++) {
            fill(macbuf, sizeof macbuf, 0xCC);
            fill(iv2, sizeof iv2, 0);
            fill(ct, sizeof ct, 0xCC);
            const unsigned char *rt = plans[p].total == 64 ? reft64 : reft60;
            const unsigned char *rc = plans[p].total == 64 ? ref64 : ref60;
            if (dec_)
                cp_(tg, rt, 16);
            else
                fill(tg, sizeof tg, 0xCC);
            ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
            ai.pbMacContext = plans[p].cbmac ? macbuf : 0;
            ai.cbMacContext = plans[p].cbmac;
            line("chain2", dec_ ? "gcm-dec" : "gcm", 0, plans[p].t);
            ULONG at = 0, cs[3] = {plans[p].c1, plans[p].c2, plans[p].c3};
            int ok_all = 1;
            for (int i = 0; i < 3; i++) {
                if (i == 2 && plans[p].c3 == 0)
                    break;
                int last = i == 2 || (i == 1 && plans[p].c3 == 0);
                static char nm[8] = "c0";
                nm[1] = (char)('1' + i);
                ULONG r = chain2_call(nm, dec_, k, (dec_ ? rc : gcm_p3) + at, cs[i], &ai, iv2, plans[p].cbiv, ct + at,
                                      last ? 0 : F_CHAIN);
                out(":tag=");
                out(written(tg, 16, 0xCC));
                if (r == PAT_U32) {
                    ok_all = 0;
                    break;
                }
                at += cs[i];
            }
            if (ok_all) {
                kyn("out-same", bytes_eq(ct, dec_ ? gcm_p3 : rc, plans[p].total));
                if (!dec_) {
                    kyn("tag-same", bytes_eq(tg, rt, 16));
                    kv("tag", tg, 16);
                }
            }
            nl();
        }
    }
    // Decryption with a wrong tag: the last call's status and output.
    {
        fill(macbuf, sizeof macbuf, 0);
        fill(iv2, sizeof iv2, 0);
        fill(ct, sizeof ct, 0xCC);
        cp_(tg, reft64, 16);
        tg[0] ^= 1;
        ai_init(&ai, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        ai.pbMacContext = macbuf;
        ai.cbMacContext = 16;
        line("chain2", "gcm-dec-bad-tag", 0, 0);
        if (chain2_call("c1", 1, k, ref64, 32, &ai, iv2, 16, ct, F_CHAIN) != PAT_U32) {
            chain2_call("c2", 1, k, ref64 + 32, 32, &ai, iv2, 16, ct + 32, 0);
            kd("wrote", changed_count(ct, 64, 0xCC));
            kyn("plaintext-visible", bytes_eq(ct + 32, gcm_p3 + 32, 32));
        }
        nl();
    }
    // Two chains interleaved on one key with their own structures, IVs and
    // MAC contexts; a chain continued on a duplicate; a plain call between.
    {
        static AI_ a, b;
        static unsigned char ma[16], mb[16], ia[16], ib[16], ca[64], cb_[64], ta[16], tb[16];
        fill(ia, 16, 0);
        fill(ib, 16, 0);
        ai_init(&a, gcm_iv3, 12, gcm_a4, 20, ta, 16);
        a.pbMacContext = ma;
        a.cbMacContext = 16;
        ai_init(&b, gcm_iv3, 12, gcm_a4, 20, tb, 16);
        b.pbMacContext = mb;
        b.cbMacContext = 16;
        line("chain2", "gcm-interleaved", 0, 0);
        chain2_call("a1", 0, k, gcm_p3, 32, &a, ia, 16, ca, F_CHAIN);
        chain2_call("b1", 0, k, gcm_p3, 32, &b, ib, 16, cb_, F_CHAIN);
        static AI_ pl;
        ai_init(&pl, gcm_iv3, 12, gcm_a4, 20, tg, 16);
        ULONG plres = PAT_U32;
        G(pEnc(k, (UCHAR *)gcm_p3, 16, &pl, 0, 0, pt, 16, &plres, 0));
        kst("plain-between");
        chain2_call("a2", 0, k, gcm_p3 + 32, 32, &a, ia, 16, ca + 32, 0);
        chain2_call("b2", 0, k, gcm_p3 + 32, 32, &b, ib, 16, cb_ + 32, 0);
        kyn("a-same", bytes_eq(ca, ref64, 64) && bytes_eq(ta, reft64, 16));
        kyn("b-same", bytes_eq(cb_, ref64, 64) && bytes_eq(tb, reft64, 16));
        nl();
        BH d = 0;
        fill(ia, 16, 0);
        ai_init(&a, gcm_iv3, 12, gcm_a4, 20, ta, 16);
        a.pbMacContext = ma;
        a.cbMacContext = 16;
        line("chain2", "gcm-dup", 0, 0);
        chain2_call("c1", 0, k, gcm_p3, 32, &a, ia, 16, ca, F_CHAIN);
        G(pDup(k, &d, 0, 0, 0));
        kst("dup");
        if (ok() && d) {
            chain2_call("c2-on-dup", 0, d, gcm_p3 + 32, 32, &a, ia, 16, ca + 32, 0);
            kyn("same", bytes_eq(ca, ref64, 64) && bytes_eq(ta, reft64, 16));
            pDestroyKey(d);
        }
        nl();
    }
    destroy(k);
    // CCM (SP 800-38C C.2's inputs: 16 bytes in two calls) and ChaCha20-Poly1305
    // (RFC 8439 2.8.2's inputs in pieces of 64 and 50).
    {
        BH c = key_of(L"AES", L"ChainingModeCCM", ccm_k, 16);
        static const ULONG pre[] = {0, 16};
        for (unsigned v = 0; c && v < N(pre); v++) {
            fill(macbuf, sizeof macbuf, 0);
            fill(iv2, sizeof iv2, 0);
            fill(tg, sizeof tg, 0xCC);
            ai_init(&ai, ccm_nonce, 8, ccm_aad, 16, tg, 6);
            ai.pbMacContext = macbuf;
            ai.cbMacContext = 16;
            ai.cbData = pre[v];
            line("chain2", "ccm", 0, v ? "cbdata-preset" : "plain");
            if (chain2_call("c1", 0, c, ccm_pt, 8, &ai, iv2, 16, ct, F_CHAIN) != PAT_U32) {
                chain2_call("c2", 0, c, ccm_pt + 8, 8, &ai, iv2, 16, ct + 8, 0);
                kv("out", ct, 16);
                kv("tag", tg, 6);
            }
            nl();
        }
        destroy(c);
        BH x = key_of(L"CHACHA20_POLY1305", 0, cc_key, 32);
        static const ULONG cbivs[] = {0, 16};
        for (unsigned v = 0; x && v < N(cbivs); v++) {
            fill(macbuf, sizeof macbuf, 0);
            fill(iv2, sizeof iv2, 0);
            fill(tg, sizeof tg, 0xCC);
            ai_init(&ai, cc_nonce, 12, cc_aad, 12, tg, 16);
            ai.pbMacContext = macbuf;
            ai.cbMacContext = 16;
            line("chain2", "chacha", 0, v ? "iv16" : "no-iv");
            if (chain2_call("c1", 0, x, (const UCHAR *)cc_pt, 64, &ai, cbivs[v] ? iv2 : 0, cbivs[v], ct, F_CHAIN) !=
                PAT_U32) {
                chain2_call("c2", 0, x, (const UCHAR *)cc_pt + 64, 50, &ai, cbivs[v] ? iv2 : 0, cbivs[v], ct + 64, 0);
                kv("out", ct, 114);
                kv("tag", tg, 16);
            }
            nl();
        }
        destroy(x);
    }
    close_all();
}

/// The bytes of two blobs that differ, as ranges ("12-15,40").
static void kdiff(const char *k, const unsigned char *a, const unsigned char *b, unsigned n) {
    sp(k);
    int any = 0;
    for (unsigned i = 0; i < n; i++) {
        if (a[i] == b[i])
            continue;
        unsigned j = i;
        while (j + 1 < n && a[j + 1] != b[j + 1])
            j++;
        if (any)
            out(",");
        dec(i);
        if (j > i) {
            out("-");
            dec(j);
        }
        any = 1;
        i = j;
    }
    if (!any)
        out("none");
}

static void fam_kopaque(void) {
    if (!need("kopaque", pExport && pImport))
        return;
    static const struct {
        const char *t;
        const WCHAR *alg;
        const WCHAR *mode;
        ULONG len;
    } ko[] = {{"AES-128", L"AES", 0, 16},         {"AES-192", L"AES", 0, 24},          {"AES-256", L"AES", 0, 32},
              {"AES-ECB", L"AES", L"ChainingModeECB", 16}, {"AES-GCM", L"AES", L"ChainingModeGCM", 16},
              {"3DES", L"3DES", 0, 24},          {"3DES_112", L"3DES_112", 0, 16},   {"DES", L"DES", 0, 8},
              {"DESX", L"DESX", 0, 24},          {"RC2", L"RC2", 0, 16},             {"RC2-5", L"RC2", 0, 5},
              {"RC4", L"RC4", 0, 16},            {"RC4-5", L"RC4", 0, 5},            {"XTS-AES-256", L"XTS-AES", 0, 32},
              {"XTS-AES-384", L"XTS-AES", 0, 48}, {"XTS-AES-512", L"XTS-AES", 0, 64},
              {"CHACHA20_POLY1305", L"CHACHA20_POLY1305", 0, 32}};
    for (unsigned i = 0; i < N(ko); i++) {
        BH a = alg_mode(ko[i].alg, ko[i].mode);
        BH k1 = mkkey(a, pattern, ko[i].len);
        BH k2 = mkkey(a, pattern, ko[i].len);
        line("kopaque", ko[i].t, 0, 0);
        ULONG r1_ = 0, r2_ = 0;
        fill(blob, sizeof blob, 0);
        fill(blob2, sizeof blob2, 0);
        G(pExport(k1, 0, OPAQUE_BLOB, blob, sizeof blob, &r1_, 0));
        kst("st");
        if (ok()) {
            kd("len", r1_);
            out(" blob=");
            put_hexbytes(blob, r1_ <= sizeof blob ? r1_ : 0);
            G(pExport(k2, 0, OPAQUE_BLOB, blob2, sizeof blob2, &r2_, 0));
            if (ok() && r1_ == r2_)
                kdiff("second-key-differs", blob, blob2, r1_);
            // The same key exported twice, and after an encryption.
            G(pExport(k1, 0, OPAQUE_BLOB, blob2, sizeof blob2, &r2_, 0));
            if (ok())
                kdiff("again-differs", blob, blob2, r1_);
        }
        nl();
        destroy(k1);
        destroy(k2);
    }
    // An XTS-AES key with a data unit set: is the unit in the blob?
    BH x = key_of(L"XTS-AES", 0, pattern, 32);
    if (x) {
        setd(x, L"MessageBlockLength", 512);
        ULONG r = 0;
        G(pExport(x, 0, OPAQUE_BLOB, blob, sizeof blob, &r, 0));
        line("kopaque", "XTS-AES-unit512", 0, 0);
        kst("st");
        if (ok()) {
            kd("len", r);
            out(" blob=");
            put_hexbytes(blob, r <= sizeof blob ? r : 0);
            BH y = 0;
            BH xa = open_alg(L"XTS-AES", 0);
            G(pImport(xa, 0, OPAQUE_BLOB, &y, 0, 0, blob, r, 0));
            kst("import");
            if (ok() && y) {
                kprop("import-msgblock", y, L"MessageBlockLength", 0);
                pDestroyKey(y);
            }
        }
        nl();
        destroy(x);
    }
    close_all();
}

static void fam_kmore(void) {
    if (!need("kmore", pExport && pImport))
        return;
    // RFC 3394 4.1's key data wrapped under a KEK in CFB (message block 1 and 16).
    {
        static const unsigned char kek[16] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15};
        BH aes = open_alg(L"AES", 0);
        BH kd_ = mkkey(aes, kw_data, 16);
        static const ULONG segs[] = {1, 16};
        for (unsigned s_ = 0; s_ < N(segs); s_++) {
            BH w = key_of(L"AES", L"ChainingModeCFB", kek, 16);
            setd(w, L"MessageBlockLength", segs[s_]);
            ULONG r = 0;
            fill(blob, sizeof blob, 0);
            G(pExport(kd_, w, AES_WRAP_BLOB, blob, sizeof blob, &r, 0));
            line("kmore", "wrap-cfb-kek", 0, segs[s_] == 1 ? "seg1" : "seg16");
            kst("st");
            if (ok()) {
                kd("len", r);
                kv("blob", blob, r);
            }
            nl();
            destroy(w);
        }
        destroy(kd_);
    }
    // The CFB message block a key takes from a handle set to the block length.
    {
        BH a = alg_mode(L"AES", L"ChainingModeCFB");
        NTSTATUS s = setd(a, L"MessageBlockLength", 16);
        BH k = mkkey(a, a38_k128, 16);
        line("kmore", "msgblock-inherit", 0, "aes-alg-16");
        kx("alg-set", (ULONG)s);
        if (k) {
            kprop("key", k, L"MessageBlockLength", 0);
            cp_(ivbuf, a38_iv, 16);
            xrun(0, k, a38_pt, 16, 0, ivbuf, 16, 16, 0);
            destroy(k);
        }
        nl();
    }
    // Padded decryption into an output that holds the ciphertext less a block
    // but not the plaintext; and of 0 bytes.
    {
        BH k = key_of(L"AES", L"ChainingModeECB", a38_k128, 16);
        if (k) {
            ULONG r = xq(0, k, pattern, 17, 0, 0, 0, 64, F_BLOCK_PADDING);
            cp_(save1, GOUT, 32);
            line("kmore", "unpad-short", 0, 0);
            kd("enc-res", r == PAT_U32 ? -1 : (long long)r);
            xrun(1, k, save1, 32, 0, 0, 0, 16, F_BLOCK_PADDING);
            nl();
            line("kmore", "unpad-empty", 0, 0);
            xrun(1, k, save1, 0, 0, 0, 0, 16, F_BLOCK_PADDING);
            nl();
            line("kmore", "flags", 0, 0);
            static const ULONG fl[] = {0x8, 0x10, 0x20, 0x3, 0x7};
            for (unsigned i = 0; i < N(fl); i++) {
                ULONG res = PAT_U32;
                G(pEnc(k, (UCHAR *)a38_pt, 16, 0, 0, 0, GOUT, 64, &res, fl[i]));
                sp("flags");
                hex(fl[i]);
                out(":");
                hex(ge ? ge : (ULONG)gs);
                out(":");
                if (res == PAT_U32)
                    out("untouched");
                else
                    dec(res);
            }
            nl();
            destroy(k);
        }
    }
    // A GCM handle's shortest key buffer.
    {
        BH a = alg_mode(L"AES", L"ChainingModeGCM");
        static const ULONG sz[] = {623, 624, 3231, 3232};
        line("kmore", "gcm-min", 0, 0);
        for (unsigned i = 0; a && i < N(sz); i++) {
            BH k = PAT_PTR;
            G(pGenKey(a, &k, kobj, sz[i], pattern, 16, 0));
            sp("size");
            dec(sz[i]);
            out(":");
            hex(ge ? ge : (ULONG)gs);
            if (ok() && k && k != PAT_PTR)
                pDestroyKey(k);
        }
        nl();
    }
    close_all();
}

// Added in Task 37 slice 2b after run r2 (D614 item 4): r2's CCM chain
// passed 8-byte pieces, which a chained call refuses (not a multiple of
// 16), so CCM's chaining is still unobserved. Pieces of 16 here, with and
// without pbIV and a preset cbData (the message length CCM needs first).
static void fam_chain3(void) {
    if (!need("chain3", 1))
        return;
    static AI_ ai;
    static unsigned char ct[64], tg[16], iv3[16], ref[32], reft[16];
    BH c = key_of(L"AES", L"ChainingModeCCM", ccm_k, 16);
    if (!c)
        return;
    fill(reft, sizeof reft, 0xCC);
    ai_init(&ai, ccm_nonce, 12, ccm_aad, 20, reft, 8);
    xq(0, c, ccm_pt, 32, &ai, 0, 0, 32, 0);
    cp_(ref, GOUT, 32);
    line("chain3", "ccm-ref", 0, 0);
    kst("st");
    kv("out", ref, 32);
    kv("tag", reft, 8);
    nl();
    static const struct {
        const char *t;
        int iv;
        ULONGLONG preset;
    } v[] = {{"no-iv", 0, 0}, {"iv16", 1, 0}, {"iv16-cbdata32", 1, 32}, {"no-iv-cbdata32", 0, 32}};
    for (int dec_ = 0; dec_ < 2; dec_++) {
        for (unsigned i = 0; i < N(v); i++) {
            fill(macbuf, sizeof macbuf, 0xCC);
            fill(iv3, sizeof iv3, 0);
            fill(ct, sizeof ct, 0xCC);
            if (dec_)
                cp_(tg, reft, 8);
            else
                fill(tg, sizeof tg, 0xCC);
            ai_init(&ai, ccm_nonce, 12, ccm_aad, 20, tg, 8);
            ai.pbMacContext = macbuf;
            ai.cbMacContext = 16;
            ai.cbData = v[i].preset;
            line("chain3", dec_ ? "ccm-dec" : "ccm", 0, v[i].t);
            if (chain2_call("c1", dec_, c, dec_ ? ref : ccm_pt, 16, &ai, v[i].iv ? iv3 : 0, v[i].iv ? 16 : 0, ct,
                            F_CHAIN) != PAT_U32) {
                chain2_call("c2", dec_, c, (dec_ ? ref : ccm_pt) + 16, 16, &ai, v[i].iv ? iv3 : 0, v[i].iv ? 16 : 0,
                            ct + 16, 0);
                kyn("out-same", bytes_eq(ct, dec_ ? ccm_pt : ref, 32));
                if (!dec_) {
                    kyn("tag-same", bytes_eq(tg, reft, 8));
                    kv("tag", tg, 8);
                }
            }
            nl();
        }
    }
    destroy(c);
    close_all();
}

// Added in Task 37 slice 2b for run r3 (D614 item 6): whether the opaque
// blob carries the key's IV property, from which state, and whether an
// import restores it. The IV is the bytes 0xA0, 0xA1, ...; the key bytes
// 00, 01, ...; the plaintext SP 800-38A's first block.
static void fam_kopiv(void) {
    if (!need("kopiv", pExport && pImport))
        return;
    static const struct {
        const char *t;
        const WCHAR *alg;
        const WCHAR *mode;
        ULONG len, block;
    } ko[] = {{"AES-CBC", L"AES", 0, 16, 16}, {"3DES-CBC", L"3DES", 0, 24, 8}, {"AES-CFB", L"AES", L"ChainingModeCFB", 16, 16}};
    static unsigned char iv[16], b1[1024], b2[1024];
    for (unsigned i = 0; i < 16; i++)
        iv[i] = (unsigned char)(0xA0 + i);
    for (unsigned i = 0; i < N(ko); i++) {
        BH a = alg_mode(ko[i].alg, ko[i].mode);
        BH k = mkkey(a, pattern, ko[i].len);
        if (!k) {
            line("kopiv", ko[i].t, 0, "key");
            kst("st");
            nl();
            continue;
        }
        G(pSet(k, L"IV", iv, ko[i].block, 0));
        line("kopiv", ko[i].t, 0, "set");
        kst("set-iv");
        ULONG r1_ = 0, r2_ = 0;
        fill(b1, sizeof b1, 0);
        G(pExport(k, 0, OPAQUE_BLOB, b1, sizeof b1, &r1_, 0));
        kst("export");
        if (ok()) {
            kd("len", r1_);
            out(" blob=");
            put_hexbytes(b1, r1_ <= sizeof b1 ? r1_ : 0);
        }
        nl();
        // One block with a NULL pbIV advances the key's IV.
        line("kopiv", ko[i].t, 0, "advanced");
        xrun(0, k, a38_pt, ko[i].block, 0, 0, 0, ko[i].block, 0);
        kprop("iv-after", k, L"IV", 0);
        fill(b2, sizeof b2, 0);
        G(pExport(k, 0, OPAQUE_BLOB, b2, sizeof b2, &r2_, 0));
        kst("export");
        if (ok()) {
            kd("len", r2_);
            out(" blob=");
            put_hexbytes(b2, r2_ <= sizeof b2 ? r2_ : 0);
        }
        nl();
        // Each blob imported: the IV property, then one block with a NULL pbIV.
        for (int w = 0; w < 2; w++) {
            BH y = 0;
            line("kopiv", ko[i].t, 0, w ? "import-advanced" : "import-set");
            G(pImport(a, 0, OPAQUE_BLOB, &y, 0, 0, w ? b2 : b1, w ? r2_ : r1_, 0));
            kst("import");
            if (ok() && y) {
                kprop("iv", y, L"IV", 0);
                xrun(0, y, a38_pt, ko[i].block, 0, 0, 0, ko[i].block, 0);
                pDestroyKey(y);
            }
            nl();
        }
        destroy(k);
    }
    close_all();
}

void entry(void) {
    out("m9 bcrypt key probe: start\n");
    for (unsigned i = 0; i < sizeof pattern; i++)
        pattern[i] = (unsigned char)i;
    for (unsigned i = 0; i < sizeof ccm_nonce; i++)
        ccm_nonce[i] = (unsigned char)(0x10 + i);
    for (unsigned i = 0; i < sizeof ccm_aad; i++)
        ccm_aad[i] = (unsigned char)i;
    for (unsigned i = 0; i < sizeof ccm_pt; i++)
        ccm_pt[i] = (unsigned char)(0x20 + i);
    for (unsigned i = 0; i < sizeof cc_key; i++)
        cc_key[i] = (unsigned char)(0x80 + i);
    load_bcrypt();
    static const struct {
        const char *name;
        void (*fn)(void);
    } fams[] = {{"kgen", fam_kgen},     {"kprops", fam_kprops}, {"kmode", fam_kmode},   {"kblob", fam_kblob},
                {"kwrap", fam_kwrap},   {"kdup", fam_kdup},     {"kdestroy", fam_kdestroy}, {"kat", fam_kat},
                {"desx", fam_desx},     {"enc", fam_enc},       {"pad", fam_pad},       {"cfb", fam_cfb},
                {"rc4", fam_rc4},       {"auth", fam_auth},     {"chain", fam_chain},   {"xts", fam_xts},
                {"kdfkey", fam_kdfkey}, {"asym", fam_asym},     {"prec", fam_prec},     {"thread", fam_thread},
                {"chain2", fam_chain2}, {"kopaque", fam_kopaque}, {"kmore", fam_kmore}, {"chain3", fam_chain3},
                {"kopiv", fam_kopiv}, {"hazard", fam_hazard}};
    // "--skip-<family>" on the command line leaves that family out. Output
    // is flushed around each family, so a run that ends abruptly keeps
    // every line written before it.
    HANDLE so = GetStdHandle(STD_OUTPUT_HANDLE);
    for (unsigned i = 0; i < N(fams); i++) {
        char sw[32] = "--skip-";
        unsigned k = 7;
        for (const char *p = fams[i].name; *p && k < sizeof sw - 1; p++)
            sw[k++] = *p;
        sw[k] = 0;
        if (arg_at(sw)) {
            obs_s("family", "skipped", fams[i].name);
            continue;
        }
        FlushFileBuffers(so);
        int ok_ = fam(fams[i].name, fams[i].fn);
        FlushFileBuffers(so);
        if (!ok_)
            break;
    }
    out("m9 bcrypt key probe: done\n");
    ExitProcess(0);
}
