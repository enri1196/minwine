// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 38 (D621 item 1): an observation-only probe of bcrypt.dll's
// asymmetric keys on native Windows, for the points D616 to D620 mark "to
// check (probe, <family>)": the eight Task 38 exports and whether
// BCryptEncapsulate/BCryptDecapsulate exist; key-pair generation and
// finalization (lengths, curves, parameter sets, properties settable before
// and after BCryptFinalizeKeyPair); every key blob the 26100 provider
// answers (RSA, ECC with the per-curve and generic magics, ECC full blobs,
// DH and DSA with their parameters, the CAPI legacy blobs, the PQDSA and
// ML-KEM blobs) with checked lengths and malformed variants; key
// properties; RSA PKCS#1 v1.5, PSS and OAEP; ECDSA's raw r||s; DSA (FIPS
// 186-2 and 186-3); ML-DSA (pure, context, pre-hash, external mu);
// Composite-ML-DSA and Composite-ML-KEM; ML-KEM encapsulation; ECDH and DH
// secret agreement, secret lifetime and BCryptDeriveKey's KDFs and
// parameter lists; the Task 37 key exports on asymmetric keys; error
// precedence. No verdict and no golden: every line is "observe
// <family>-<key> <values...>" and the program exits 0.
//
// Line conventions (as m9_bcrypt_key_probe's, D612 item 1):
// - NTSTATUSes and flags print in hex ("st=0x..."), an exception as
//   "exc:<code>"; counts and sizes in decimal.
// - Pointers and handles never print. An out-pointer is filled with a
//   pattern before the call and prints as "null", "untouched" or "set".
// - Keys are generated on Windows during the run (no key is typed from a
//   document or from memory): each fixture prints its full exported private
//   blob once ("observe fixture-<tag> ... blob=<hex>"), so later slices can
//   import the same keys and recompute every deterministic output (RSA
//   PKCS#1 v1.5 signatures, raw RSA, ML-DSA with a fixed seed, KDF outputs
//   over a printed raw secret) and verify every randomized one (PSS, OAEP,
//   ECDSA, DSA, hedged ML-DSA, ML-KEM ciphertexts). Signatures, ciphertexts,
//   secrets and blobs print in full hex ("sig=", "out=", "blob="); only the
//   largest post-quantum values print as "len=<n> fnv=<hash>".
// - Output buffers sit inside a guard area filled with 0xCC: "before=" and
//   "past=" count changed guard bytes before and after the buffer,
//   "wrote=" changed bytes inside it.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught), output flushed around each: exports, gen, props,
// rsablob, eccblob, dhblob, dsablob, pqblob, kem, rsasign, eccsign,
// dsasign, mldsa, composite, rsaenc, agree, derive, keyops, prec, slowgen
// (generation that may take seconds: DH without parameters, DSA 3072; it
// stops itself after 40 s), rsa2, ecc2, derive2 and pq2 (added in Task 38
// slice 2a for the points run r1 left open, D624 item 11: RSA flags 0 with a
// padding structure, odd RSA keys Windows imports, ECC edge cases, each
// BCryptDeriveKey case on a fresh secret, ML-DSA's flags and ML-KEM
// encapsulation with exact sizes) and hazard (last: stale handles and
// unmapped memory; it may end the process, so "done" may be missing).
// "--skip-<family>" on the command line leaves a family out. bcrypt.dll is
// loaded and its functions resolved at run time.
//
// Header values (blob names, magics, flags, structures) are those of the
// Windows SDK's bcrypt.h as microsoft/win32metadata republishes it
// (RecompiledIdlHeaders/shared/bcrypt.h, read 2026-12-01) and of Microsoft
// Learn's pages for each structure.
//
// Run (D621 item 1): m9-iocp-windows with programs=m9_bcrypt_asym_probe and
// runner=windows-2025 (build 26100).

#include "m9probe.h"

#pragma clang diagnostic ignored "-Wunused-function"
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wunused-parameter"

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

typedef struct {
    ULONG cbBuffer;
    ULONG BufferType;
    void *pvBuffer;
} BB_;  // BCryptBuffer
typedef struct {
    ULONG ulVersion;
    ULONG cBuffers;
    BB_ *pBuffers;
} BBD_;  // BCryptBufferDesc
typedef struct {
    const WCHAR *pszAlgId;
} PKCS1_;
typedef struct {
    const WCHAR *pszAlgId;
    ULONG cbSalt;
} PSS_;
typedef struct {
    const WCHAR *pszAlgId;
    UCHAR *pbLabel;
    ULONG cbLabel;
} OAEP_;
typedef struct {
    UCHAR *pbCtx;
    ULONG cbCtx;
    const WCHAR *pszPrehashAlgId;
} PQ_;
_Static_assert(sizeof(PSS_) == 16 && sizeof(OAEP_) == 24 && sizeof(PQ_) == 24, "x64 padding-info layouts");
_Static_assert(sizeof(BB_) == 16 && sizeof(BBD_) == 16, "x64 BCryptBuffer layouts");

typedef NTSTATUS(WINAPI *open_fn)(BH *, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *close_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *getp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *setp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *destroy_fn)(BH);
typedef NTSTATUS(WINAPI *gsk_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *crypt_fn)(BH, UCHAR *, ULONG, void *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *export_fn)(BH, BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *import_fn)(BH, BH, const WCHAR *, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *importkp_fn)(BH, BH, const WCHAR *, BH *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *dup_fn)(BH, BH *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *gkp_fn)(BH, BH *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *fkp_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *sign_fn)(BH, void *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *verify_fn)(BH, void *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *agree_fn)(BH, BH, BH *, ULONG);
typedef NTSTATUS(WINAPI *derive_fn)(BH, const WCHAR *, BBD_ *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *encaps_fn)(BH, UCHAR *, ULONG, ULONG *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *decaps_fn)(BH, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *hash_fn)(BH, UCHAR *, ULONG, UCHAR *, ULONG, UCHAR *, ULONG);

static HMODULE hb;
static open_fn pOpen;
static close_fn pClose;
static getp_fn pGet;
static setp_fn pSet;
static destroy_fn pDestroyKey;
static gsk_fn pGenKey;
static crypt_fn pEnc;
static crypt_fn pDec;
static export_fn pExport;
static import_fn pImport;
static importkp_fn pImportKP;
static dup_fn pDup;
static gkp_fn pGenKP;
static fkp_fn pFin;
static sign_fn pSign;
static verify_fn pVerify;
static agree_fn pAgree;
static derive_fn pDerive;
static destroy_fn pDestroySecret;
static encaps_fn pEncaps;
static decaps_fn pDecaps;

static int have_core;

#define PAT_PTR ((void *)0x5A5A5A5A5A5A5A5Aull)
#define PAT_U32 0xA5A5A5A5u

// bcrypt.h values (D621 item 1's header source).
#define PAD_NONE 0x1u
#define PAD_PKCS1 0x2u
#define PAD_OAEP 0x4u
#define PAD_PSS 0x8u
#define PAD_PKCS1_OPTIONAL_HASH_OID 0x10u
#define PAD_PQDSA 0x20u
#define MLDSA_EXTERNAL_MU 0x40u
#define NO_KEY_VALIDATION 0x8u
#ifndef KDF_USE_SECRET_AS_HMAC_KEY_FLAG
#define KDF_USE_SECRET_AS_HMAC_KEY_FLAG 0x1u
#endif
#define STATUS_INVALID_SIGNATURE_ 0xC000A000u

#ifndef KDF_HASH_ALGORITHM
#define KDF_HASH_ALGORITHM 0x0
#endif
#ifndef KDF_SECRET_PREPEND
#define KDF_SECRET_PREPEND 0x1
#endif
#ifndef KDF_SECRET_APPEND
#define KDF_SECRET_APPEND 0x2
#endif
#ifndef KDF_HMAC_KEY
#define KDF_HMAC_KEY 0x3
#endif
#ifndef KDF_TLS_PRF_LABEL
#define KDF_TLS_PRF_LABEL 0x4
#endif
#ifndef KDF_TLS_PRF_SEED
#define KDF_TLS_PRF_SEED 0x5
#endif
#ifndef KDF_SECRET_HANDLE
#define KDF_SECRET_HANDLE 0x6
#endif
#ifndef KDF_TLS_PRF_PROTOCOL
#define KDF_TLS_PRF_PROTOCOL 0x7
#endif
#ifndef KDF_ALGORITHMID
#define KDF_ALGORITHMID 0x8
#endif
#ifndef KDF_PARTYUINFO
#define KDF_PARTYUINFO 0x9
#endif
#ifndef KDF_PARTYVINFO
#define KDF_PARTYVINFO 0xA
#endif
#ifndef KDF_SUPPPUBINFO
#define KDF_SUPPPUBINFO 0xB
#endif
#ifndef KDF_SUPPPRIVINFO
#define KDF_SUPPPRIVINFO 0xC
#endif
#ifndef KDF_LABEL
#define KDF_LABEL 0xD
#endif
#ifndef KDF_CONTEXT
#define KDF_CONTEXT 0xE
#endif
#ifndef KDF_SALT
#define KDF_SALT 0xF
#endif
#ifndef KDF_ITERATION_COUNT
#define KDF_ITERATION_COUNT 0x10
#endif
#ifndef KDF_GENERIC_PARAMETER
#define KDF_GENERIC_PARAMETER 0x11
#endif
#ifndef KDF_KEYBITLENGTH
#define KDF_KEYBITLENGTH 0x12
#endif
#ifndef KDF_HKDF_SALT
#define KDF_HKDF_SALT 0x13
#endif
#ifndef KDF_HKDF_INFO
#define KDF_HKDF_INFO 0x14
#endif

#define RSAPUBLIC L"RSAPUBLICBLOB"
#define RSAPRIVATE L"RSAPRIVATEBLOB"
#define RSAFULLPRIVATE L"RSAFULLPRIVATEBLOB"
#define ECCPUBLIC L"ECCPUBLICBLOB"
#define ECCPRIVATE L"ECCPRIVATEBLOB"
#define ECCFULLPUBLIC L"ECCFULLPUBLICBLOB"
#define ECCFULLPRIVATE L"ECCFULLPRIVATEBLOB"
#define DHPUBLIC L"DHPUBLICBLOB"
#define DHPRIVATE L"DHPRIVATEBLOB"
#define DSAPUBLIC L"DSAPUBLICBLOB"
#define DSAPRIVATE L"DSAPRIVATEBLOB"
#define PQDSAPUBLIC L"PQDSAPUBLICBLOB"
#define PQDSAPRIVATE L"PQDSAPRIVATEBLOB"
#define PQDSASEED L"PQDSAPRIVATESEEDBLOB"
#define MLKEMPUBLIC L"MLKEMPUBLICBLOB"
#define MLKEMPRIVATE L"MLKEMPRIVATEBLOB"
#define MLKEMSEED L"MLKEMPRIVATESEEDBLOB"
#define CMLKEMPUBLIC L"COMPMLKEMPUBLICBLOB"
#define CMLKEMPRIVATE L"COMPMLKEMPRIVATELAMPSBLOB"
#define CMLKEMSEED L"COMPMLKEMPRIVATEIRTFSEEDBLOB"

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

static ULONG stv(void) {
    return ge ? (ULONG)ge : (ULONG)gs;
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

static char hexbuf_[4096];

/// Bytes in full hex through one buffer (few WriteFile calls); "-" when empty.
static void put_hexfull(const unsigned char *p, unsigned n) {
    static const char d[] = "0123456789abcdef";
    if (n == 0) {
        out("-");
        return;
    }
    unsigned k = 0;
    for (unsigned i = 0; i < n; i++) {
        hexbuf_[k++] = d[p[i] >> 4];
        hexbuf_[k++] = d[p[i] & 15];
        if (k == sizeof hexbuf_) {
            out_n(hexbuf_, k);
            k = 0;
        }
    }
    if (k)
        out_n(hexbuf_, k);
}

/// " k=<full hex>".
static void kh(const char *k, const unsigned char *p, unsigned n) {
    sp(k);
    put_hexfull(p, n);
}

/// " k=<hex>" up to 1024 bytes, else " k=len:<n>:fnv:<hash>".
static void khl(const char *k, const unsigned char *p, unsigned n) {
    sp(k);
    if (n <= 1024) {
        put_hexfull(p, n);
    } else {
        out("len:");
        dec(n);
        out(":fnv:");
        hex(fnv(p, n));
    }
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

static unsigned changed_count(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = 0;
    for (unsigned i = 0; i < n; i++)
        c += p[i] != v;
    return c;
}

static int bytes_eq(const unsigned char *a, const unsigned char *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static ULONG u32at(const unsigned char *p) {
    return (ULONG)p[0] | (ULONG)p[1] << 8 | (ULONG)p[2] << 16 | (ULONG)p[3] << 24;
}

static void put32(unsigned char *p, ULONG v) {
    p[0] = (unsigned char)v;
    p[1] = (unsigned char)(v >> 8);
    p[2] = (unsigned char)(v >> 16);
    p[3] = (unsigned char)(v >> 24);
}

static unsigned wbytes(const WCHAR *s) {
    return 2 * (wlen(s) + 1);
}

// ------------------------------------------------------------ the guard area

static __attribute__((aligned(16))) unsigned char gbuf[16384 + 128];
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
    pDestroyKey = (destroy_fn)(void *)gp("BCryptDestroyKey");
    pGenKey = (gsk_fn)(void *)gp("BCryptGenerateSymmetricKey");
    pEnc = (crypt_fn)(void *)gp("BCryptEncrypt");
    pDec = (crypt_fn)(void *)gp("BCryptDecrypt");
    pExport = (export_fn)(void *)gp("BCryptExportKey");
    pImport = (import_fn)(void *)gp("BCryptImportKey");
    pImportKP = (importkp_fn)(void *)gp("BCryptImportKeyPair");
    pDup = (dup_fn)(void *)gp("BCryptDuplicateKey");
    pGenKP = (gkp_fn)(void *)gp("BCryptGenerateKeyPair");
    pFin = (fkp_fn)(void *)gp("BCryptFinalizeKeyPair");
    pSign = (sign_fn)(void *)gp("BCryptSignHash");
    pVerify = (verify_fn)(void *)gp("BCryptVerifySignature");
    pAgree = (agree_fn)(void *)gp("BCryptSecretAgreement");
    pDerive = (derive_fn)(void *)gp("BCryptDeriveKey");
    pDestroySecret = (destroy_fn)(void *)gp("BCryptDestroySecret");
    // Not in the mingw-w64 export list the ledger is built from (D616
    // item 4): looked up quietly, reported by the exports family.
    pEncaps = (encaps_fn)(void *)(hb ? GetProcAddress(hb, "BCryptEncapsulate") : 0);
    pDecaps = (decaps_fn)(void *)(hb ? GetProcAddress(hb, "BCryptDecapsulate") : 0);
    have_core = pOpen && pClose && pGet && pSet && pDestroyKey && pExport && pImportKP && pGenKP && pFin;
}

static int need(const char *fam, int have) {
    if (have_core && have)
        return 1;
    line(fam, "skipped", 0, 0);
    out(" missing-export\n");
    return 0;
}

// ------------------------------------------------------------ algorithm handles

// Handles opened by a family, closed at its end.
static BH opened[64];
static unsigned nopened;

static BH open_alg(const WCHAR *n) {
    BH h = 0;
    G(pOpen(&h, n, 0, 0));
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
    return (NTSTATUS)stv();
}

// Handles kept for the whole run (fixture keys are made from them).
static struct {
    const WCHAR *name;
    const WCHAR *curve;
    BH h;
} galgs[48];
static unsigned ngalgs;

static int weq0(const WCHAR *a, const WCHAR *b) {
    if (!a || !b)
        return a == b;
    return weq(a, b);
}

/// A kept handle for `name`, with ECCCurveName set to `curve` when given.
static BH galg(const WCHAR *name, const WCHAR *curve) {
    for (unsigned i = 0; i < ngalgs; i++)
        if (weq(galgs[i].name, name) && weq0(galgs[i].curve, curve))
            return galgs[i].h;
    BH h = 0;
    G(pOpen(&h, name, 0, 0));
    if (!ok())
        return 0;
    if (curve)
        setw(h, L"ECCCurveName", curve);
    if (ngalgs < N(galgs)) {
        galgs[ngalgs].name = name;
        galgs[ngalgs].curve = curve;
        galgs[ngalgs].h = h;
        ngalgs++;
    }
    return h;
}

static void destroy(BH k) {
    if (k && k != PAT_PTR && pDestroyKey)
        pDestroyKey(k);
}

// ------------------------------------------------------------ buffers

static unsigned char pattern[8192];  // pattern[i] = i & 0xFF, built in entry
static unsigned char ivb_[16];
static UCHAR *ivbuf_(void) {
    return ivb_;
}
static unsigned char eb[20000];      // an exported blob
static unsigned char eb2[20000];
static unsigned char mb[20000];      // a modified blob
static unsigned char sig1[8192];
static unsigned char sig2[8192];
static unsigned char pbuf[4096];     // a property value

/// Export `type` of `k` into `o` (capacity `cap`): its length, or PAT_U32
/// (status in gs/ge).
static ULONG xexp(BH k, const WCHAR *type, unsigned char *o, ULONG cap) {
    ULONG r = PAT_U32;
    G(pExport(k, 0, type, o, cap, &r, 0));
    return ok() ? r : PAT_U32;
}

/// Import `cb` bytes as `type` into `alg`: the key or 0 (status in gs/ge).
static BH ximp(BH alg, const WCHAR *type, const unsigned char *in, ULONG cb, ULONG flags) {
    BH k = PAT_PTR;
    G(pImportKP(alg, 0, type, &k, (UCHAR *)in, cb, flags));
    return ok() && k != PAT_PTR ? k : 0;
}

/// " k=<status>" of importing `cb` bytes of `in` as `type` (key destroyed).
static void kimp(const char *k, BH alg, const WCHAR *type, const unsigned char *in, ULONG cb, ULONG flags) {
    BH y = ximp(alg, type, in, cb, flags);
    kst(k);
    destroy(y);
}

/// A property as " k=<value>": a DWORD in decimal, a string as is, other
/// bytes in full hex as "len:<n>:<hex>", or " k=st:0x...".
static void kprop(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    fill(pbuf, sizeof pbuf, 0);
    G(pGet(h, prop, pbuf, sizeof pbuf - 2, &cb, 0));
    sp(k);
    if (!ok()) {
        out("st:");
        hex(stv());
        return;
    }
    if (cb == PAT_U32) {
        out("untouched");
        return;
    }
    int str = cb >= 4 && cb % 2 == 0 && pbuf[cb - 1] == 0 && pbuf[cb - 2] == 0 && pbuf[1] == 0 && pbuf[0] >= 0x20 &&
              pbuf[0] < 0x7f;
    if (cb == 4) {
        dec(u32at(pbuf));
    } else if (str) {
        put_name((const WCHAR *)pbuf, wlen((const WCHAR *)pbuf));
    } else {
        out("len:");
        dec(cb);
        out(":");
        put_hexfull(pbuf, cb);
    }
}

/// A property's raw bytes into pbuf: its length or PAT_U32.
static ULONG getraw(BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    fill(pbuf, sizeof pbuf, 0);
    G(pGet(h, prop, pbuf, sizeof pbuf, &cb, 0));
    return ok() ? cb : PAT_U32;
}

// ------------------------------------------------------------ fixtures

// Keys generated once, on first use, and printed once in full (D621 item 3):
// later slices import them and recompute this run's outputs.
enum {
    FX_RSA512,
    FX_RSA1024,
    FX_RSA2048,
    FX_ECDSA256,
    FX_ECDSA384,
    FX_ECDSA521,
    FX_ECDH256,
    FX_ECDH256B,
    FX_ECDH384,
    FX_ECDH384B,
    FX_ECDH521,
    FX_ECDH521B,
    FX_ECDH_K1,
    FX_ECDH_K1B,
    FX_ECDH_BP256,
    FX_ECDH_BP256B,
    FX_ECDH_X25519,
    FX_ECDH_X25519B,
    FX_ECDH_P192,
    FX_ECDH_P192B,
    FX_ECDSA_K1,
    FX_ECDSA_BP384,
    FX_ECDSA_P192,
    FX_DSA1024,
    FX_DSA2048,
    FX_DH,
    FX_DHB,
    FX_MLDSA44,
    FX_MLDSA65,
    FX_MLDSA87,
    FX_MLKEM512,
    FX_MLKEM768,
    FX_MLKEM1024,
    FX_COUNT
};

static struct {
    const char *tag;
    const WCHAR *alg;
    ULONG bits;
    const WCHAR *curve;
    const WCHAR *pset;
    const WCHAR *blob;     // printed in full once
    const WCHAR *pubblob;  // printed too (PQ: the public key)
    BH key;
    int done;
} fx[FX_COUNT] = {
    [FX_RSA512] = {"rsa512", L"RSA", 512, 0, 0, RSAFULLPRIVATE, 0},
    [FX_RSA1024] = {"rsa1024", L"RSA", 1024, 0, 0, RSAFULLPRIVATE, 0},
    [FX_RSA2048] = {"rsa2048", L"RSA", 2048, 0, 0, RSAFULLPRIVATE, 0},
    [FX_ECDSA256] = {"ecdsa-p256", L"ECDSA_P256", 256, 0, 0, ECCPRIVATE, 0},
    [FX_ECDSA384] = {"ecdsa-p384", L"ECDSA_P384", 384, 0, 0, ECCPRIVATE, 0},
    [FX_ECDSA521] = {"ecdsa-p521", L"ECDSA_P521", 521, 0, 0, ECCPRIVATE, 0},
    [FX_ECDH256] = {"ecdh-p256", L"ECDH_P256", 256, 0, 0, ECCPRIVATE, 0},
    [FX_ECDH256B] = {"ecdh-p256-b", L"ECDH_P256", 256, 0, 0, ECCPRIVATE, 0},
    [FX_ECDH384] = {"ecdh-p384", L"ECDH_P384", 384, 0, 0, ECCPRIVATE, 0},
    [FX_ECDH384B] = {"ecdh-p384-b", L"ECDH_P384", 384, 0, 0, ECCPRIVATE, 0},
    [FX_ECDH521] = {"ecdh-p521", L"ECDH_P521", 521, 0, 0, ECCPRIVATE, 0},
    [FX_ECDH521B] = {"ecdh-p521-b", L"ECDH_P521", 521, 0, 0, ECCPRIVATE, 0},
    [FX_ECDH_K1] = {"ecdh-secP256k1", L"ECDH", 0, L"secP256k1", 0, ECCFULLPRIVATE, 0},
    [FX_ECDH_K1B] = {"ecdh-secP256k1-b", L"ECDH", 0, L"secP256k1", 0, ECCFULLPRIVATE, 0},
    [FX_ECDH_BP256] = {"ecdh-brainpoolP256r1", L"ECDH", 0, L"brainpoolP256r1", 0, ECCFULLPRIVATE, 0},
    [FX_ECDH_BP256B] = {"ecdh-brainpoolP256r1-b", L"ECDH", 0, L"brainpoolP256r1", 0, ECCFULLPRIVATE, 0},
    [FX_ECDH_X25519] = {"ecdh-curve25519", L"ECDH", 0, L"curve25519", 0, ECCFULLPRIVATE, 0},
    [FX_ECDH_X25519B] = {"ecdh-curve25519-b", L"ECDH", 0, L"curve25519", 0, ECCFULLPRIVATE, 0},
    [FX_ECDH_P192] = {"ecdh-nistP192", L"ECDH", 0, L"nistP192", 0, ECCFULLPRIVATE, 0},
    [FX_ECDH_P192B] = {"ecdh-nistP192-b", L"ECDH", 0, L"nistP192", 0, ECCFULLPRIVATE, 0},
    [FX_ECDSA_K1] = {"ecdsa-secP256k1", L"ECDSA", 0, L"secP256k1", 0, ECCFULLPRIVATE, 0},
    [FX_ECDSA_BP384] = {"ecdsa-brainpoolP384r1", L"ECDSA", 0, L"brainpoolP384r1", 0, ECCFULLPRIVATE, 0},
    [FX_ECDSA_P192] = {"ecdsa-nistP192", L"ECDSA", 0, L"nistP192", 0, ECCFULLPRIVATE, 0},
    [FX_DSA1024] = {"dsa1024", L"DSA", 1024, 0, 0, DSAPRIVATE, 0},
    [FX_DSA2048] = {"dsa2048", L"DSA", 2048, 0, 0, DSAPRIVATE, 0},
    [FX_DH] = {"dh", L"DH", 1024, 0, 0, DHPRIVATE, 0},
    [FX_DHB] = {"dh-b", L"DH", 1024, 0, 0, DHPRIVATE, 0},
    [FX_MLDSA44] = {"mldsa44", L"ML-DSA", 0, 0, L"44", PQDSASEED, PQDSAPUBLIC},
    [FX_MLDSA65] = {"mldsa65", L"ML-DSA", 0, 0, L"65", PQDSASEED, PQDSAPUBLIC},
    [FX_MLDSA87] = {"mldsa87", L"ML-DSA", 0, 0, L"87", PQDSASEED, PQDSAPUBLIC},
    [FX_MLKEM512] = {"mlkem512", L"ML-KEM", 0, 0, L"512", MLKEMSEED, MLKEMPUBLIC},
    [FX_MLKEM768] = {"mlkem768", L"ML-KEM", 0, 0, L"768", MLKEMSEED, MLKEMPUBLIC},
    [FX_MLKEM1024] = {"mlkem1024", L"ML-KEM", 0, 0, L"1024", MLKEMSEED, MLKEMPUBLIC},
};

static unsigned char dhparams[12 + 2 * 512];  // a DH parameter header + p + g
static ULONG dhparams_len;

static BH fxkey(int i);

/// The DH parameters fixture DH keys use: the dsa1024 fixture's p and g
/// (a DSA group is a DH group), so no DH parameter generation runs here.
static int dh_params_from_dsa(void) {
    if (dhparams_len)
        return 1;
    BH d = fxkey(FX_DSA1024);
    if (!d)
        return 0;
    ULONG n = xexp(d, DSAPUBLIC, eb2, sizeof eb2);
    if (n == PAT_U32 || n < 52)
        return 0;
    ULONG cbkey = u32at(eb2 + 4);
    if (cbkey > 512 || 52 + 3 * cbkey > n)
        return 0;
    put32(dhparams, 12 + 2 * cbkey);
    put32(dhparams + 4, 0x4d504844);  // BCRYPT_DH_PARAMETERS_MAGIC
    put32(dhparams + 8, cbkey);
    memcpy(dhparams + 12, eb2 + 52, cbkey);                  // p
    memcpy(dhparams + 12 + cbkey, eb2 + 52 + cbkey, cbkey);  // g
    dhparams_len = 12 + 2 * cbkey;
    return 1;
}

static BH fxkey(int i) {
    if (fx[i].done)
        return fx[i].key;
    fx[i].done = 1;
    if (i == FX_DH || i == FX_DHB)
        dh_params_from_dsa();
    BH a = galg(fx[i].alg, fx[i].curve);
    line("fixture", fx[i].tag, 0, 0);
    BH k = 0;
    if (!a) {
        kst("open");
        nl();
        return 0;
    }
    G(pGenKP(a, &k, fx[i].bits, 0));
    kst("gen");
    if (ok() && k) {
        if (fx[i].pset) {
            G(pSet(k, L"ParameterSetName", (UCHAR *)fx[i].pset, wbytes(fx[i].pset), 0));
            kst("pset");
        }
        if (i == FX_DH || i == FX_DHB) {
            G(pSet(k, L"DHParameters", dhparams, dhparams_len, 0));
            kst("dhparams");
        }
        G(pFin(k, 0));
        kst("fin");
        if (ok()) {
            ULONG n = xexp(k, fx[i].blob, eb, sizeof eb);
            kst("export");
            if (n != PAT_U32) {
                kd("len", n);
                kh("blob", eb, n);
            }
            if (fx[i].pubblob) {
                n = xexp(k, fx[i].pubblob, eb, sizeof eb);
                kst("export-pub");
                if (n != PAT_U32) {
                    kd("publen", n);
                    khl("pub", eb, n);
                }
            }
            fx[i].key = k;
        } else {
            destroy(k);
        }
    }
    nl();
    return fx[i].key;
}

/// A public-only copy of a fixture (its public blob imported), or 0.
static BH fxpub(int i, const WCHAR *pubtype) {
    BH k = fxkey(i);
    if (!k)
        return 0;
    ULONG n = xexp(k, pubtype, eb2, sizeof eb2);
    if (n == PAT_U32)
        return 0;
    return ximp(galg(fx[i].alg, fx[i].curve), pubtype, eb2, n, 0);
}

// ------------------------------------------------------------ calls with their results

/// BCryptSignHash into the guard area (cbout < 0: a NULL output):
/// " st= res= [before= wrote= past=]". The signature stays at GOUT.
static ULONG xsign(BH k, void *pad, const void *in, ULONG cbin, long cbout, ULONG fl) {
    gprep();
    ULONG res = PAT_U32;
    G(pSign(k, pad, (UCHAR *)in, cbin, cbout < 0 ? 0 : GOUT, cbout < 0 ? 0 : (ULONG)cbout, &res, fl));
    kst("st");
    kcb("res", res);
    if (cbout >= 0)
        kguard((ULONG)cbout);
    return ok() ? res : PAT_U32;
}

/// A quiet signature into `o`: its length or PAT_U32.
static ULONG qsign(BH k, void *pad, const void *in, ULONG cbin, unsigned char *o, ULONG cap, ULONG fl) {
    ULONG res = PAT_U32;
    G(pSign(k, pad, (UCHAR *)in, cbin, o, cap, &res, fl));
    return ok() ? res : PAT_U32;
}

/// " k=<status>" of BCryptVerifySignature.
static void kver(const char *k, BH key, void *pad, const void *h, ULONG cbh, const void *s, ULONG cbs, ULONG fl) {
    G(pVerify(key, pad, (UCHAR *)h, cbh, (UCHAR *)s, cbs, fl));
    kst(k);
}

/// BCryptEncrypt (dec 0) or BCryptDecrypt (dec 1) into the guard area
/// (cbout < 0: a NULL output): " st= res= [before= wrote= past=]".
static ULONG xcrypt(int dec, BH k, const void *in, ULONG cbin, void *pad, long cbout, ULONG fl) {
    gprep();
    ULONG res = PAT_U32;
    G((dec ? pDec : pEnc)(k, (UCHAR *)in, cbin, pad, 0, 0, cbout < 0 ? 0 : GOUT, cbout < 0 ? 0 : (ULONG)cbout, &res, fl));
    kst("st");
    kcb("res", res);
    if (cbout >= 0)
        kguard((ULONG)cbout);
    return ok() ? res : PAT_U32;
}

// ------------------------------------------------------------ exports

static const char *t38_exports[] = {"BCryptGenerateKeyPair", "BCryptFinalizeKeyPair", "BCryptImportKeyPair",
                                    "BCryptSignHash",        "BCryptVerifySignature", "BCryptSecretAgreement",
                                    "BCryptDeriveKey",       "BCryptDestroySecret",   "BCryptEncapsulate",
                                    "BCryptDecapsulate"};

static void fam_exports(void) {
    line("exports", "present", 0, 0);
    for (unsigned i = 0; i < N(t38_exports); i++)
        kyn(t38_exports[i], has_export(hb, t38_exports[i]));
    nl();
    if (!need("exports", 1))
        return;
    // Pseudo-handles (bcrypt.h's BCRYPT_*_ALG_HANDLE values) in the
    // key-pair functions.
    static const struct {
        const char *t;
        ULONG_PTR h;
        ULONG bits;
        const WCHAR *pset;
    } ph[] = {{"rsa", 0xe1, 512, 0},          {"ecdsa", 0xf1, 0, 0},       {"dh", 0x281, 512, 0},
              {"ecdh", 0x291, 0, 0},          {"ecdh-p256", 0x2a1, 256, 0}, {"ecdh-p384", 0x2b1, 384, 0},
              {"dsa", 0x2d1, 512, 0},         {"ecdsa-p256", 0x2e1, 256, 0}, {"rsa-sign", 0x311, 512, 0},
              {"mldsa", 0x471, 0, L"44"},     {"mlkem", 0x481, 0, L"768"}, {"composite-mldsa", 0x491, 0, L"44-ECDSA-P256-SHA256"},
              {"composite-mlkem", 0x4a1, 0, L"768-P256"}};
    for (unsigned i = 0; i < N(ph); i++) {
        BH k = PAT_PTR;
        line("exports", "pseudo", 0, ph[i].t);
        G(pGenKP((BH)ph[i].h, &k, ph[i].bits, 0));
        kst("gen");
        kptr("key", k);
        if (ok() && k != PAT_PTR) {
            if (ph[i].pset) {
                G(pSet(k, L"ParameterSetName", (UCHAR *)ph[i].pset, wbytes(ph[i].pset), 0));
                kst("pset");
            }
            if (ph[i].h == 0x291 || ph[i].h == 0xf1) {
                G(pSet(k, L"ECCCurveName", (UCHAR *)L"nistP256", wbytes(L"nistP256"), 0));
                kst("curve-on-key");
            }
            if (ph[i].h != 0x281 && ph[i].h != 0x2d1) {
                G(pFin(k, 0));
                kst("fin");
                if (ok()) {
                    kprop("alg-name", k, L"AlgorithmName");
                    ULONG ph_ = PAT_U32;
                    static unsigned char pv[8];
                    G(pGet(k, L"ProviderHandle", pv, 8, &ph_, 0));
                    kst("provider");
                    if (ok())
                        ks("provider-is-pseudo", ((ULONG_PTR)(*(BH *)pv) == ph[i].h) ? "yes" : "no");
                }
            }
            G(pDestroyKey(k));
            kst("destroy");
        }
        nl();
    }
    // An exported key imported through a pseudo-handle.
    BH r = fxkey(FX_RSA1024);
    if (r) {
        ULONG n = xexp(r, RSAPUBLIC, eb, sizeof eb);
        line("exports", "pseudo-import", 0, "rsa");
        if (n != PAT_U32)
            kimp("st", (BH)0xe1, RSAPUBLIC, eb, n, 0);
        nl();
    }
}

// ------------------------------------------------------------ gen

static void gen_lengths(const char *t, const WCHAR *alg, const WCHAR *curve, const ULONG *lens, unsigned n) {
    BH a = curve ? galg(alg, curve) : open_alg(alg);
    line("gen", "lengths", alg, t);
    for (unsigned i = 0; i < n; i++) {
        BH k = PAT_PTR;
        G(pGenKP(a, &k, lens[i], 0));
        out(" ");
        dec(lens[i]);
        out("=");
        if (ge) {
            out("exc:");
            hex(ge);
        } else
            hex((ULONG)gs);
        if (ok() && k != PAT_PTR)
            pDestroyKey(k);
    }
    nl();
}

static void fam_gen(void) {
    if (!need("gen", 1))
        return;
    // Arguments.
    BH rsa = open_alg(L"RSA");
    BH aes = open_alg(L"AES");
    BH sha = open_alg(L"SHA256");
    BH k = PAT_PTR;
    line("gen", "args", 0, 0);
    G(pGenKP(0, &k, 1024, 0));
    kst("null-alg");
    G(pGenKP(rsa, 0, 1024, 0));
    kst("null-out");
    k = PAT_PTR;
    G(pGenKP(rsa, &k, 1024, 1));
    kst("flags1");
    kptr("flags1-out", k);
    destroy(k);
    k = PAT_PTR;
    G(pGenKP(rsa, &k, 1024, 0x80000000u));
    kst("flags80000000");
    destroy(k);
    k = PAT_PTR;
    G(pGenKP(rsa, &k, 1024, NO_KEY_VALIDATION));
    kst("rsa-no-key-validation");
    destroy(k);
    k = PAT_PTR;
    G(pGenKP(open_alg(L"ML-KEM"), &k, 0, NO_KEY_VALIDATION));
    kst("mlkem-no-key-validation");
    if (ok() && k != PAT_PTR) {
        G(pSet(k, L"ParameterSetName", (UCHAR *)L"768", wbytes(L"768"), 0));
        G(pFin(k, 0));
        kst("mlkem-no-key-validation-fin");
    }
    destroy(k);
    k = PAT_PTR;
    G(pGenKP(aes, &k, 128, 0));
    kst("aes");
    destroy(k);
    k = PAT_PTR;
    G(pGenKP(sha, &k, 256, 0));
    kst("sha256");
    destroy(k);
    nl();

    // Lengths GenerateKeyPair accepts (no key is finalized here).
    static const ULONG rl[] = {0, 384, 504, 511, 512, 513, 520, 1024, 1032, 16384, 16392, 0xFFFFFFFFu};
    gen_lengths("", L"RSA", 0, rl, N(rl));
    gen_lengths("", L"RSA_SIGN", 0, rl, N(rl));
    static const ULONG dl[] = {0, 511, 512, 513, 520, 576, 1024, 4096, 4104, 4160};
    gen_lengths("", L"DH", 0, dl, N(dl));
    static const ULONG sl[] = {0, 511, 512, 513, 520, 576, 1000, 1024, 1088, 2048, 2049, 3072, 3136};
    gen_lengths("", L"DSA", 0, sl, N(sl));
    static const ULONG el[] = {0, 128, 255, 256, 257, 384, 521};
    gen_lengths("", L"ECDH_P256", 0, el, N(el));
    gen_lengths("", L"ECDSA_P384", 0, el, N(el));
    static const ULONG e5[] = {0, 384, 521, 528};
    gen_lengths("", L"ECDH_P521", 0, e5, N(e5));
    static const ULONG gl[] = {0, 112, 160, 255, 256, 384, 521, 528, 529};
    gen_lengths("no-curve", L"ECDH", 0, gl, N(gl));
    gen_lengths("no-curve", L"ECDSA", 0, gl, N(gl));
    gen_lengths("nistP256", L"ECDH", L"nistP256", gl, N(gl));
    static const ULONG pl[] = {0, 44, 65, 87, 512, 768, 1024, 1312};
    gen_lengths("", L"ML-DSA", 0, pl, N(pl));
    gen_lengths("", L"ML-KEM", 0, pl, N(pl));
    gen_lengths("", L"Composite-ML-DSA", 0, pl, N(pl));
    gen_lengths("", L"Composite-ML-KEM", 0, pl, N(pl));

    // An unfinalized key.
    k = PAT_PTR;
    G(pGenKP(rsa, &k, 1024, 0));
    line("gen", "unfinalized", L"RSA", 0);
    kst("gen");
    if (ok() && k != PAT_PTR) {
        ULONG res = PAT_U32;
        G(pExport(k, 0, RSAPUBLIC, eb, sizeof eb, &res, 0));
        kst("export");
        kcb("export-res", res);
        res = PAT_U32;
        G(pSign(k, 0, pattern, 32, sig1, sizeof sig1, &res, 0));
        kst("sign");
        res = PAT_U32;
        G(pEnc(k, pattern, 16, 0, 0, 0, sig1, sizeof sig1, &res, 0));
        kst("encrypt");
        kprop("keylength", k, L"KeyLength");
        kprop("algname", k, L"AlgorithmName");
        static ULONG v;
        v = 2048;
        G(pSet(k, L"KeyLength", (UCHAR *)&v, 4, 0));
        kst("set-keylength");
        kprop("keylength-after-set", k, L"KeyLength");
        G(pFin(k, 1));
        kst("fin-flags1");
        G(pFin(k, 0));
        kst("fin");
        kprop("keylength-final", k, L"KeyLength");
        G(pFin(k, 0));
        kst("fin-again");
        v = 1024;
        G(pSet(k, L"KeyLength", (UCHAR *)&v, 4, 0));
        kst("set-keylength-final");
        G(pDestroyKey(k));
        kst("destroy");
    }
    nl();
    k = PAT_PTR;
    G(pGenKP(rsa, &k, 1024, 0));
    line("gen", "destroy-unfinalized", L"RSA", 0);
    if (ok() && k != PAT_PTR) {
        G(pDestroyKey(k));
        kst("destroy");
    }
    G(pFin(0, 0));
    kst("fin-null");
    G(pFin(rsa, 0));
    kst("fin-alg-handle");
    nl();

    // RSA key shapes: the exported public header and exponent.
    static const ULONG shapes[] = {512, 520, 1032};
    for (unsigned i = 0; i < N(shapes); i++) {
        k = PAT_PTR;
        line("gen", "rsa-shape", 0, 0);
        kd("bits", shapes[i]);
        G(pGenKP(rsa, &k, shapes[i], 0));
        if (ok() && k != PAT_PTR) {
            G(pFin(k, 0));
            kst("fin");
            ULONG n = xexp(k, RSAPRIVATE, eb, sizeof eb);
            if (n != PAT_U32) {
                kd("bitlength", u32at(eb + 4));
                kd("cbexp", u32at(eb + 8));
                kd("cbmod", u32at(eb + 12));
                kd("cbp", u32at(eb + 16));
                kd("cbq", u32at(eb + 20));
                kh("exp", eb + 24, u32at(eb + 8) <= 8 ? u32at(eb + 8) : 0);
                kh("mod-first", eb + 24 + u32at(eb + 8), 2);
            }
            kprop("keylength", k, L"KeyLength");
            pDestroyKey(k);
        } else
            kst("gen");
        nl();
    }

    // Generic ECC: the curve on the key, before and after finalizing.
    static BH ecdh, ecdsa;
    ecdh = open_alg(L"ECDH");
    ecdsa = open_alg(L"ECDSA");
    static const struct {
        const char *t;
        BH *alg;
        const WCHAR *curve;
    } cv[] = {{"ecdh-nistP256", &ecdh, L"nistP256"},     {"ecdh-curve25519", &ecdh, L"curve25519"},
              {"ecdh-secP256k1", &ecdh, L"secP256k1"},   {"ecdh-unknown", &ecdh, L"nistP999"},
              {"ecdsa-nistP256", &ecdsa, L"nistP256"},   {"ecdsa-curve25519", &ecdsa, L"curve25519"},
              {"ecdsa-brainpoolP512t1", &ecdsa, L"brainpoolP512t1"}, {"ecdsa-numsP256t1", &ecdsa, L"numsP256t1"}};
    for (unsigned i = 0; i < N(cv); i++) {
        k = PAT_PTR;
        line("gen", "curve-on-key", 0, cv[i].t);
        G(pGenKP(*cv[i].alg, &k, 0, 0));
        kst("gen");
        if (ok() && k != PAT_PTR) {
            G(pFin(k, 0));
            kst("fin-before-curve");
            if (!ok()) {
                G(pSet(k, L"ECCCurveName", (UCHAR *)cv[i].curve, wbytes(cv[i].curve), 0));
                kst("set-curve");
                kprop("keylength-before", k, L"KeyLength");
                G(pFin(k, 0));
                kst("fin");
            }
            if (ok()) {
                kprop("curve", k, L"ECCCurveName");
                kprop("keylength", k, L"KeyLength");
                G(pSet(k, L"ECCCurveName", (UCHAR *)L"nistP384", wbytes(L"nistP384"), 0));
                kst("set-curve-final");
                ULONG n = xexp(k, ECCPUBLIC, eb, sizeof eb);
                kst("export-public");
                if (n != PAT_U32) {
                    kx("magic", u32at(eb));
                    kd("cbkey", u32at(eb + 4));
                    kd("len", n);
                }
            }
            pDestroyKey(k);
        }
        nl();
    }
    // A named-curve key given a curve.
    BH p256 = open_alg(L"ECDH_P256");
    k = PAT_PTR;
    G(pGenKP(p256, &k, 256, 0));
    line("gen", "named-curve-on-key", 0, 0);
    if (ok() && k != PAT_PTR) {
        G(pSet(k, L"ECCCurveName", (UCHAR *)L"nistP256", wbytes(L"nistP256"), 0));
        kst("set-same");
        G(pSet(k, L"ECCCurveName", (UCHAR *)L"nistP384", wbytes(L"nistP384"), 0));
        kst("set-other");
        pDestroyKey(k);
    }
    nl();

    // Parameter sets on post-quantum keys.
    static const struct {
        const char *t;
        const WCHAR *alg;
        const WCHAR *pset;
    } ps[] = {{"mldsa-none", L"ML-DSA", 0},           {"mldsa-44", L"ML-DSA", L"44"},
              {"mldsa-ML-DSA-44", L"ML-DSA", L"ML-DSA-44"}, {"mldsa-768", L"ML-DSA", L"768"},
              {"mldsa-SHA2-128s", L"ML-DSA", L"SHA2-128s"}, {"mlkem-none", L"ML-KEM", 0},
              {"mlkem-768", L"ML-KEM", L"768"},       {"mlkem-44", L"ML-KEM", L"44"},
              {"mlkem-768-P256", L"ML-KEM", L"768-P256"}, {"cmldsa-44-ECDSA-P256-SHA256", L"Composite-ML-DSA", L"44-ECDSA-P256-SHA256"},
              {"cmldsa-44", L"Composite-ML-DSA", L"44"}, {"cmlkem-768-X25519", L"Composite-ML-KEM", L"768-X25519"},
              {"cmlkem-768", L"Composite-ML-KEM", L"768"}};
    for (unsigned i = 0; i < N(ps); i++) {
        BH a = open_alg(ps[i].alg);
        k = PAT_PTR;
        line("gen", "pset", 0, ps[i].t);
        G(pGenKP(a, &k, 0, 0));
        kst("gen");
        if (ok() && k != PAT_PTR) {
            kprop("pset-before", k, L"ParameterSetName");
            if (ps[i].pset) {
                G(pSet(k, L"ParameterSetName", (UCHAR *)ps[i].pset, wbytes(ps[i].pset), 0));
                kst("set");
                G(pSet(k, L"ParameterSetName", (UCHAR *)ps[i].pset, 2 * wlen(ps[i].pset), 0));
                kst("set-no-nul");
            }
            G(pFin(k, 0));
            kst("fin");
            if (ok()) {
                kprop("pset", k, L"ParameterSetName");
                kprop("keylength", k, L"KeyLength");
                G(pSet(k, L"ParameterSetName", (UCHAR *)L"65", wbytes(L"65"), 0));
                kst("set-final");
            }
            pDestroyKey(k);
        }
        nl();
    }

    // DSA: a 576-bit key from generated parameters, and a key from the
    // dsa1024 fixture's parameters.
    BH dsa = open_alg(L"DSA");
    k = PAT_PTR;
    G(pGenKP(dsa, &k, 576, 0));
    line("gen", "dsa576", 0, 0);
    kst("gen");
    if (ok() && k != PAT_PTR) {
        G(pFin(k, 0));
        kst("fin");
        ULONG n = xexp(k, DSAPUBLIC, eb, sizeof eb);
        kst("export");
        if (n != PAT_U32)
            kh("blob", eb, n);
        kprop("dsaparams", k, L"DSAParameters");
        pDestroyKey(k);
    }
    nl();
    BH d1 = fxkey(FX_DSA1024);
    if (d1) {
        ULONG pn = getraw(d1, L"DSAParameters");
        line("gen", "dsa-from-params", 0, 0);
        if (pn != PAT_U32) {
            memcpy(mb, pbuf, pn);
            k = PAT_PTR;
            G(pGenKP(dsa, &k, 1024, 0));
            kst("gen");
            if (ok() && k != PAT_PTR) {
                G(pSet(k, L"DSAParameters", mb, pn, 0));
                kst("set-params");
                G(pFin(k, 0));
                kst("fin");
                ULONG q = getraw(k, L"DSAParameters");
                kyn("params-same", q == pn && bytes_eq(pbuf, mb, pn));
                G(pSet(k, L"DSAParameters", mb, pn, 0));
                kst("set-params-final");
                pDestroyKey(k);
            }
            k = PAT_PTR;
            G(pGenKP(dsa, &k, 2048, 0));
            if (ok() && k != PAT_PTR) {
                G(pSet(k, L"DSAParameters", mb, pn, 0));
                kst("set-1024-params-on-2048");
                G(pFin(k, 0));
                kst("fin-2048");
                kprop("keylength-2048", k, L"KeyLength");
                pDestroyKey(k);
            }
        } else
            kst("get-params");
        nl();
    }

    // DH: parameters on the algorithm handle, then on the key.
    if (dh_params_from_dsa()) {
        BH dh = open_alg(L"DH");
        line("gen", "dh-params", 0, 0);
        G(pSet(dh, L"DHParameters", dhparams, dhparams_len, 0));
        kst("set-on-alg");
        k = PAT_PTR;
        G(pGenKP(dh, &k, 1024, 0));
        kst("gen");
        if (ok() && k != PAT_PTR) {
            G(pFin(k, 0));
            kst("fin-with-alg-params");
            kprop("keylength", k, L"KeyLength");
            ULONG q = getraw(k, L"DHParameters");
            kyn("params-same", q == dhparams_len && bytes_eq(pbuf, dhparams, dhparams_len));
            pDestroyKey(k);
        }
        BH dh2 = open_alg(L"DH");
        k = PAT_PTR;
        G(pGenKP(dh2, &k, 2048, 0));
        if (ok() && k != PAT_PTR) {
            G(pSet(k, L"DHParameters", dhparams, dhparams_len, 0));
            kst("set-1024-on-2048-key");
            pDestroyKey(k);
        }
        // Malformed parameter headers.
        memcpy(mb, dhparams, dhparams_len);
        k = PAT_PTR;
        G(pGenKP(dh2, &k, 1024, 0));
        if (ok() && k != PAT_PTR) {
            put32(mb, dhparams_len - 1);
            G(pSet(k, L"DHParameters", mb, dhparams_len, 0));
            kst("cblength-short");
            put32(mb, dhparams_len);
            put32(mb + 4, 0x4d504845);
            G(pSet(k, L"DHParameters", mb, dhparams_len, 0));
            kst("bad-magic");
            put32(mb + 4, 0x4d504844);
            G(pSet(k, L"DHParameters", mb, dhparams_len - 1, 0));
            kst("cb-short");
            G(pSet(k, L"DHParameters", mb, dhparams_len + 4, 0));
            kst("cb-long");
            put32(mb + 8, 64);
            G(pSet(k, L"DHParameters", mb, dhparams_len, 0));
            kst("keylength-mismatch");
            pDestroyKey(k);
        }
        nl();
    }
}

// ------------------------------------------------------------ props

static const WCHAR *key_props[] = {
    L"AlgorithmName",     L"KeyLength",           L"KeyStrength",       L"BlockLength",       L"SignatureLength",
    L"PaddingSchemes",    L"ECCCurveName",        L"ECCParameters",     L"DHParameters",      L"DSAParameters",
    L"ParameterSetName",  L"KEMSharedSecretLength", L"KEMCiphertextLength", L"PublicKeyLength", L"PrimitiveType",
    L"ObjectLength",      L"KeyObjectLength",     L"KeyLengths",        L"HashDigestLength",  L"ChainingMode",
    L"IV",                L"MessageBlockLength",  L"IsIfxTpmWeakKey",   L"SecretAgreementParam", L"ParameterSetNameList",
    L"ECCCurveNameList",  L"ProviderHandle"};

static void fam_props(void) {
    if (!need("props", 1))
        return;
    static const int which[] = {FX_RSA1024, FX_ECDSA256, FX_ECDH384, FX_ECDH_K1, FX_ECDH_X25519, FX_ECDSA_P192,
                                FX_DSA1024, FX_DSA2048, FX_DH,       FX_MLDSA44, FX_MLKEM768};
    for (unsigned i = 0; i < N(which); i++) {
        BH k = fxkey(which[i]);
        if (!k)
            continue;
        line("props", fx[which[i]].tag, 0, 0);
        for (unsigned j = 0; j < N(key_props); j++) {
            if (weq(key_props[j], L"ProviderHandle")) {
                static unsigned char pv[8];
                ULONG cb = PAT_U32;
                G(pGet(k, L"ProviderHandle", pv, 8, &cb, 0));
                sp("ProviderHandle");
                if (ok())
                    out(*(BH *)pv == galg(fx[which[i]].alg, fx[which[i]].curve) ? "alg" : "other");
                else {
                    out("st:");
                    hex(stv());
                }
                continue;
            }
            char nm[40];
            unsigned n = 0;
            for (const WCHAR *w = key_props[j]; *w && n < sizeof nm - 1; w++)
                nm[n++] = (char)*w;
            nm[n] = 0;
            kprop(nm, k, key_props[j]);
        }
        nl();
        // Size query and a short buffer for SignatureLength/KeyLength.
        line("props", fx[which[i]].tag, 0, "sizes");
        ULONG cb = PAT_U32;
        G(pGet(k, L"KeyLength", 0, 0, &cb, 0));
        kst("keylength-null");
        kcb("cb", cb);
        cb = PAT_U32;
        G(pGet(k, L"KeyLength", pbuf, 3, &cb, 0));
        kst("keylength-3");
        kcb("cb3", cb);
        nl();
        // Setters on a finalized key.
        line("props", fx[which[i]].tag, 0, "set");
        static ULONG v;
        v = 1024;
        G(pSet(k, L"KeyLength", (UCHAR *)&v, 4, 0));
        kst("KeyLength");
        G(pSet(k, L"ChainingMode", (UCHAR *)L"ChainingModeCBC", wbytes(L"ChainingModeCBC"), 0));
        kst("ChainingMode");
        G(pSet(k, L"IV", pattern, 16, 0));
        kst("IV");
        G(pSet(k, L"ECCCurveName", (UCHAR *)L"nistP256", wbytes(L"nistP256"), 0));
        kst("ECCCurveName");
        G(pSet(k, L"ParameterSetName", (UCHAR *)L"44", wbytes(L"44"), 0));
        kst("ParameterSetName");
        nl();
    }
}

// ------------------------------------------------------------ rsablob

static const WCHAR *rsa_types[] = {RSAPUBLIC,          RSAPRIVATE,          RSAFULLPRIVATE,  L"PUBLICBLOB",
                                   L"PRIVATEBLOB",     L"CAPIPUBLICBLOB",   L"CAPIPRIVATEBLOB", L"OpaqueKeyBlob",
                                   L"KeyDataBlob",     ECCPUBLIC,           L"rsapublicblob", L"PKCS8_PRIVATEKEY",
                                   L"PKCS1PrivateKey", L"RSAPUBLICBLOB "};

/// Each blob type exported from `k`: size query, exact, short, larger; and
/// re-imported into `alg`.
static void blob_types(const char *fam, const char *t, BH k, BH alg, const WCHAR **types, unsigned nt) {
    for (unsigned i = 0; i < nt; i++) {
        line(fam, t, types[i], "export");
        ULONG r = PAT_U32;
        G(pExport(k, 0, types[i], 0, 0, &r, 0));
        kst("query");
        kcb("query-res", r);
        if (!ok() || r == PAT_U32 || r > sizeof gbuf - 128) {
            nl();
            continue;
        }
        ULONG len = r;
        gprep();
        r = PAT_U32;
        G(pExport(k, 0, types[i], GOUT, len - 1, &r, 0));
        kst("short");
        kcb("short-res", r);
        kguard(len - 1);
        gprep();
        r = PAT_U32;
        G(pExport(k, 0, types[i], GOUT, len + 16, &r, 0));
        kst("larger");
        kcb("larger-res", r);
        kguard(len + 16);
        if (ok() && r == len) {
            memcpy(eb, GOUT, len);
            kx("magic", u32at(eb));
            khl("blob", eb, len);
            BH y = ximp(alg, types[i], eb, len, 0);
            kst("reimport");
            if (y) {
                ULONG n2 = xexp(y, types[i], eb2, sizeof eb2);
                kyn("reexport-same", n2 == len && bytes_eq(eb, eb2, len));
                pDestroyKey(y);
            }
        }
        nl();
    }
}

static void fam_rsablob(void) {
    if (!need("rsablob", 1))
        return;
    BH rsa = galg(L"RSA", 0);
    BH k = fxkey(FX_RSA1024);
    if (!k)
        return;
    blob_types("rsablob", "rsa1024", k, rsa, rsa_types, N(rsa_types));
    BH k5 = fxkey(FX_RSA512);
    if (k5)
        blob_types("rsablob", "rsa512", k5, rsa, rsa_types, 3);

    // Export arguments on an asymmetric key.
    line("rsablob", "export-args", 0, 0);
    ULONG r = PAT_U32;
    G(pExport(k, 0, RSAPUBLIC, eb, sizeof eb, 0, 0));
    kst("null-res");
    G(pExport(k, 0, RSAPUBLIC, eb, sizeof eb, &r, 1));
    kst("flags1");
    kcb("flags1-res", r);
    G(pExport(k, k5, RSAPUBLIC, eb, sizeof eb, &r, 0));
    kst("export-key-handle");
    G(pExport(k, 0, 0, eb, sizeof eb, &r, 0));
    kst("null-type");
    nl();

    // Import arguments.
    ULONG pn = xexp(k, RSAPUBLIC, eb, sizeof eb);
    ULONG vn = xexp(k, RSAPRIVATE, eb2, sizeof eb2);
    if (pn == PAT_U32 || vn == PAT_U32)
        return;
    BH y = PAT_PTR;
    line("rsablob", "import-args", 0, 0);
    G(pImportKP(0, 0, RSAPUBLIC, &y, eb, pn, 0));
    kst("null-alg");
    G(pImportKP(rsa, 0, RSAPUBLIC, 0, eb, pn, 0));
    kst("null-out");
    G(pImportKP(rsa, 0, 0, &y, eb, pn, 0));
    kst("null-type");
    G(pImportKP(rsa, 0, RSAPUBLIC, &y, 0, pn, 0));
    kst("null-input");
    G(pImportKP(rsa, 0, RSAPUBLIC, &y, eb, 0, 0));
    kst("cb0");
    y = PAT_PTR;
    G(pImportKP(rsa, k5, RSAPUBLIC, &y, eb, pn, 0));
    kst("import-key-handle");
    destroy(y);
    kimp("flags1", rsa, RSAPUBLIC, eb, pn, 1);
    kimp("flags-no-validation", rsa, RSAPUBLIC, eb, pn, NO_KEY_VALIDATION);
    kimp("flags80000000", rsa, RSAPUBLIC, eb, pn, 0x80000000u);
    kimp("into-rsa-sign", galg(L"RSA_SIGN", 0), RSAPUBLIC, eb, pn, 0);
    kimp("into-ecdsa", open_alg(L"ECDSA_P256"), RSAPUBLIC, eb, pn, 0);
    kimp("into-dh", open_alg(L"DH"), RSAPUBLIC, eb, pn, 0);
    kimp("into-aes", open_alg(L"AES"), RSAPUBLIC, eb, pn, 0);
    kimp("generic-public", rsa, L"PUBLICBLOB", eb, pn, 0);
    kimp("generic-private-with-public", rsa, L"PRIVATEBLOB", eb, pn, 0);
    kimp("generic-public-with-private", rsa, L"PUBLICBLOB", eb2, vn, 0);
    kimp("public-type-private-data", rsa, RSAPUBLIC, eb2, vn, 0);
    kimp("private-type-public-data", rsa, RSAPRIVATE, eb, pn, 0);
    ULONG fn = xexp(k, RSAFULLPRIVATE, sig2, sizeof sig2);
    if (fn != PAT_U32)
        kimp("private-type-full-data", rsa, RSAPRIVATE, sig2, fn, 0);
    kimp("full-type-private-data", rsa, RSAFULLPRIVATE, eb2, vn, 0);
    nl();

    // Malformed public blobs (BCRYPT_RSAKEY_BLOB: Magic, BitLength,
    // cbPublicExp, cbModulus, cbPrime1, cbPrime2; then e, n).
    ULONG ce = u32at(eb + 8), cm = u32at(eb + 12);
    line("rsablob", "malformed-public", 0, 0);
    kimp("cb23", rsa, RSAPUBLIC, eb, 23, 0);
    kimp("cb24", rsa, RSAPUBLIC, eb, 24, 0);
    kimp("cb-minus1", rsa, RSAPUBLIC, eb, pn - 1, 0);
    kimp("cb-plus16", rsa, RSAPUBLIC, eb, pn + 16, 0);
#define MOD(code)                                                                                                      \
    do {                                                                                                               \
        memcpy(mb, eb, pn);                                                                                            \
        code;                                                                                                          \
    } while (0)
    MOD(put32(mb, 0x31415353));
    kimp("magic", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb, 0x32415352));
    kimp("magic-private", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb + 4, 0));
    kimp("bitlength0", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb + 4, 1023));
    kimp("bitlength1023", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb + 4, 1025));
    kimp("bitlength1025", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb + 4, 2048));
    kimp("bitlength2048", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb + 8, 0));
    kimp("cbexp0", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb + 12, 0));
    kimp("cbmod0", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(put32(mb + 16, 64); put32(mb + 20, 64));
    kimp("primes-declared", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(mb[24 + ce - 1] ^= 1);
    kimp("exp-even", rsa, RSAPUBLIC, mb, pn, 0);
    MOD(mb[24 + ce + cm - 1] ^= 1);
    kimp("mod-even", rsa, RSAPUBLIC, mb, pn, 0);
    kimp("mod-even-no-validation", rsa, RSAPUBLIC, mb, pn, NO_KEY_VALIDATION);
    // e = 1 and e = 3 (one byte), e = 2^63 + 1 (eight bytes), nine bytes.
    static const struct {
        const char *t;
        unsigned n;
        unsigned char e[9];
    } ex[] = {{"exp1", 1, {1}}, {"exp3", 1, {3}}, {"exp-8bytes", 8, {0x80, 0, 0, 0, 0, 0, 0, 1}},
              {"exp-9bytes", 9, {1, 0, 0, 0, 0, 0, 0, 0, 1}}, {"exp-leading-zero", 4, {0, 1, 0, 1}}};
    for (unsigned i = 0; i < N(ex); i++) {
        memcpy(mb, eb, 24);
        put32(mb + 8, ex[i].n);
        memcpy(mb + 24, ex[i].e, ex[i].n);
        memcpy(mb + 24 + ex[i].n, eb + 24 + ce, cm);
        kimp(ex[i].t, rsa, RSAPUBLIC, mb, 24 + ex[i].n + cm, 0);
    }
    // The modulus with a leading zero byte.
    memcpy(mb, eb, 24 + ce);
    put32(mb + 12, cm + 1);
    mb[24 + ce] = 0;
    memcpy(mb + 24 + ce + 1, eb + 24 + ce, cm);
    kimp("mod-leading-zero", rsa, RSAPUBLIC, mb, pn + 1, 0);
    nl();

    // Malformed private blobs (e, n, p, q).
    ULONG cp = u32at(eb2 + 16), cq = u32at(eb2 + 20);
    unsigned po = 24 + ce + cm, qo = po + cp;
    line("rsablob", "malformed-private", 0, 0);
#define MODV(code)                                                                                                     \
    do {                                                                                                               \
        memcpy(mb, eb2, vn);                                                                                           \
        code;                                                                                                          \
    } while (0)
    MODV(mb[po + cp - 1] ^= 2);
    kimp("p-changed", rsa, RSAPRIVATE, mb, vn, 0);
    kimp("p-changed-no-validation", rsa, RSAPRIVATE, mb, vn, NO_KEY_VALIDATION);
    MODV(put32(mb + 16, 0); put32(mb + 20, 0));
    kimp("no-primes", rsa, RSAPRIVATE, mb, 24 + ce + cm, 0);
    MODV(put32(mb + 16, cp - 1));
    kimp("cbp-short", rsa, RSAPRIVATE, mb, vn - 1, 0);
    // p and q swapped.
    MODV(memcpy(mb + po, eb2 + qo, cq); memcpy(mb + po + cq, eb2 + po, cp); put32(mb + 16, cq); put32(mb + 20, cp));
    BH sw = ximp(rsa, RSAPRIVATE, mb, vn, 0);
    kst("pq-swapped");
    if (sw) {
        ULONG fn2 = xexp(sw, RSAFULLPRIVATE, eb2 + 8192, 8192);
        kyn("pq-swapped-full-same", fn2 == fn && bytes_eq(eb2 + 8192, sig2, fn));
        pDestroyKey(sw);
    }
    nl();
    // A full private blob whose CRT values are changed: is it checked, and
    // which values does a signature use?
    if (fn != PAT_U32) {
        line("rsablob", "malformed-full", 0, 0);
        unsigned dpo = 24 + ce + cm + cp + cq;
        memcpy(mb, sig2, fn);
        mb[dpo + cp - 1] ^= 1;  // dp
        BH c = ximp(rsa, RSAFULLPRIVATE, mb, fn, 0);
        kst("dp-changed");
        if (c) {
            static PKCS1_ p1 = {L"SHA256"};
            ULONG sn = qsign(c, &p1, pattern, 32, sig1, sizeof sig1, PAD_PKCS1);
            kst("dp-changed-sign");
            if (sn != PAT_U32)
                kver("dp-changed-verify", k, &p1, pattern, 32, sig1, sn, PAD_PKCS1);
            pDestroyKey(c);
        }
        memcpy(mb, sig2, fn);
        mb[fn - 1] ^= 2;  // d
        c = ximp(rsa, RSAFULLPRIVATE, mb, fn, 0);
        kst("d-changed");
        if (c) {
            ULONG n2 = xexp(c, RSAFULLPRIVATE, eb2 + 8192, 8192);
            kyn("d-changed-reexport-same", n2 == fn && bytes_eq(eb2 + 8192, mb, fn));
            pDestroyKey(c);
        }
        nl();
    }
    // Key lengths at import: 384 bits (below KeyLengths) is refused?
    line("rsablob", "import-lengths", 0, 0);
    memcpy(mb, eb, pn);
    put32(mb + 4, 384);
    put32(mb + 12, 48);
    kimp("bits384", rsa, RSAPUBLIC, mb, 24 + ce + 48, 0);
    nl();
}

// ------------------------------------------------------------ eccblob

static const WCHAR *ecc_types[] = {ECCPUBLIC,    ECCPRIVATE,     ECCFULLPUBLIC, ECCFULLPRIVATE, L"PUBLICBLOB",
                                   L"PRIVATEBLOB", L"SSLECCPUBLICBLOB", RSAPUBLIC};

/// The curve's order n from an ECCParameters blob (BCRYPT_ECC_PARAMETER
/// header of seven ULONGs, then P, A, B, Gx, Gy, n, h, seed): its offset
/// and length in pbuf, or 0.
static unsigned order_of(BH k, unsigned *len) {
    ULONG cb = getraw(k, L"ECCParameters");
    if (cb == PAT_U32 || cb < 28)
        return 0;
    // dwVersion, dwCurveType, dwCurveGenerationAlgId, cbFieldLength,
    // cbSubgroupOrder (r1 read offsets 16 and 20, so the lines that need n
    // were left out; fixed for r2, Task 38 slice 2a).
    ULONG f = u32at(pbuf + 12), o = u32at(pbuf + 16);
    unsigned off = 28 + 5 * f;
    if (off + o > cb)
        return 0;
    *len = o;
    return off;
}

static void fam_eccblob(void) {
    if (!need("eccblob", 1))
        return;
    static const int named[] = {FX_ECDSA256, FX_ECDH384, FX_ECDSA521};
    for (unsigned i = 0; i < N(named); i++) {
        BH k = fxkey(named[i]);
        if (k)
            blob_types("eccblob", fx[named[i]].tag, k, galg(fx[named[i]].alg, 0), ecc_types, N(ecc_types));
    }
    static const int generic[] = {FX_ECDH_K1, FX_ECDH_X25519, FX_ECDSA_BP384, FX_ECDH_P192};
    for (unsigned i = 0; i < N(generic); i++) {
        BH k = fxkey(generic[i]);
        if (k)
            blob_types("eccblob", fx[generic[i]].tag, k, galg(fx[generic[i]].alg, fx[generic[i]].curve), ecc_types, 4);
    }

    // Cross-algorithm imports of a P-256 key.
    BH k = fxkey(FX_ECDSA256);
    BH h = fxkey(FX_ECDH256);
    if (!k || !h)
        return;
    ULONG pn = xexp(k, ECCPUBLIC, eb, sizeof eb);
    ULONG vn = xexp(k, ECCPRIVATE, eb2, sizeof eb2);
    ULONG fpn = xexp(k, ECCFULLPUBLIC, sig2, sizeof sig2);
    if (pn == PAT_U32 || vn == PAT_U32)
        return;
    BH ecdsa = open_alg(L"ECDSA");
    BH ecdsa256 = open_alg(L"ECDSA");
    setw(ecdsa256, L"ECCCurveName", L"nistP256");
    BH ecdsa384 = open_alg(L"ECDSA");
    setw(ecdsa384, L"ECCCurveName", L"nistP384");
    line("eccblob", "cross", 0, 0);
    kimp("ecdsa-into-ecdh-p256", galg(L"ECDH_P256", 0), ECCPUBLIC, eb, pn, 0);
    kimp("ecdsa-into-ecdsa-p384", open_alg(L"ECDSA_P384"), ECCPUBLIC, eb, pn, 0);
    kimp("into-generic-no-curve", ecdsa, ECCPUBLIC, eb, pn, 0);
    kimp("into-generic-p256", ecdsa256, ECCPUBLIC, eb, pn, 0);
    kimp("into-generic-p384", ecdsa384, ECCPUBLIC, eb, pn, 0);
    if (fpn != PAT_U32) {
        BH y = ximp(ecdsa, ECCFULLPUBLIC, sig2, fpn, 0);
        kst("full-into-generic-no-curve");
        if (y) {
            kprop("full-curve", y, L"ECCCurveName");
            kprop("full-keylength", y, L"KeyLength");
            pDestroyKey(y);
        }
        kimp("full-into-named", galg(L"ECDSA_P256", 0), ECCFULLPUBLIC, sig2, fpn, 0);
        kimp("full-into-generic-p384", ecdsa384, ECCFULLPUBLIC, sig2, fpn, 0);
    }
    // A generic-magic blob into the named algorithm.
    memcpy(mb, eb, pn);
    put32(mb, 0x50444345);  // BCRYPT_ECDSA_PUBLIC_GENERIC_MAGIC
    kimp("generic-magic-into-named", galg(L"ECDSA_P256", 0), ECCPUBLIC, mb, pn, 0);
    kimp("generic-magic-into-generic-p256", ecdsa256, ECCPUBLIC, mb, pn, 0);
    nl();

    // Malformed public blobs (BCRYPT_ECCKEY_BLOB: dwMagic, cbKey; X, Y).
    line("eccblob", "malformed-public", 0, 0);
    kimp("cb7", galg(L"ECDSA_P256", 0), ECCPUBLIC, eb, 7, 0);
    kimp("cb-minus1", galg(L"ECDSA_P256", 0), ECCPUBLIC, eb, pn - 1, 0);
    kimp("cb-plus1", galg(L"ECDSA_P256", 0), ECCPUBLIC, eb, pn + 1, 0);
    memcpy(mb, eb, pn);
    put32(mb + 4, 31);
    kimp("cbkey31", galg(L"ECDSA_P256", 0), ECCPUBLIC, mb, pn, 0);
    put32(mb + 4, 33);
    kimp("cbkey33", galg(L"ECDSA_P256", 0), ECCPUBLIC, mb, pn, 0);
    memcpy(mb, eb, pn);
    mb[pn - 1] ^= 1;
    kimp("off-curve", galg(L"ECDSA_P256", 0), ECCPUBLIC, mb, pn, 0);
    kimp("off-curve-no-validation", galg(L"ECDSA_P256", 0), ECCPUBLIC, mb, pn, NO_KEY_VALIDATION);
    memcpy(mb, eb, 8);
    fill(mb + 8, 64, 0);
    kimp("zero-point", galg(L"ECDSA_P256", 0), ECCPUBLIC, mb, pn, 0);
    fill(mb + 8, 64, 0xFF);
    kimp("ff-point", galg(L"ECDSA_P256", 0), ECCPUBLIC, mb, pn, 0);
    nl();

    // Malformed private blobs (X, Y, d).
    unsigned nl_ = 0, no = order_of(k, &nl_);
    line("eccblob", "malformed-private", 0, 0);
    memcpy(mb, eb2, vn);
    fill(mb + 8 + 64, 32, 0);
    kimp("d0", galg(L"ECDSA_P256", 0), ECCPRIVATE, mb, vn, 0);
    if (no && nl_ == 32) {
        memcpy(mb, eb2, vn);
        memcpy(mb + 8 + 64, pbuf + no, 32);
        kimp("d-equals-n", galg(L"ECDSA_P256", 0), ECCPRIVATE, mb, vn, 0);
        mb[8 + 64 + 31] += 1;
        kimp("d-n-plus-1", galg(L"ECDSA_P256", 0), ECCPRIVATE, mb, vn, 0);
    }
    // The public part of another key.
    ULONG hn = xexp(h, ECCPUBLIC, sig1, sizeof sig1);
    if (hn != PAT_U32) {
        memcpy(mb, eb2, vn);
        memcpy(mb + 8, sig1 + 8, 64);
        kimp("q-mismatch", galg(L"ECDSA_P256", 0), ECCPRIVATE, mb, vn, 0);
        kimp("q-mismatch-no-validation", galg(L"ECDSA_P256", 0), ECCPRIVATE, mb, vn, NO_KEY_VALIDATION);
    }
    memcpy(mb, eb2, vn);
    fill(mb + 8, 64, 0);
    kimp("q-zero", galg(L"ECDSA_P256", 0), ECCPRIVATE, mb, vn, 0);
    nl();

    // Explicit curve parameters on a generic handle.
    BH p256 = galg(L"ECDH_P256", 0);
    ULONG cb = getraw(p256, L"ECCParameters");
    if (cb != PAT_U32) {
        memcpy(mb, pbuf, cb);
        line("eccblob", "params", 0, 0);
        kh("p256-params", mb, cb);
        BH g = open_alg(L"ECDH");
        G(pSet(g, L"ECCParameters", mb, cb, 0));
        kst("set-p256-params");
        kprop("curve-after", g, L"ECCCurveName");
        kprop("keylengths-after", g, L"KeyLengths");
        BH y = PAT_PTR;
        G(pGenKP(g, &y, 0, 0));
        kst("gen");
        if (ok() && y != PAT_PTR) {
            G(pFin(y, 0));
            kst("fin");
            kprop("key-curve", y, L"ECCCurveName");
            ULONG n = xexp(y, ECCPUBLIC, eb, sizeof eb);
            if (n != PAT_U32)
                kx("key-magic", u32at(eb));
            pDestroyKey(y);
        }
        BH g2 = open_alg(L"ECDH");
        memcpy(eb, mb, cb);
        put32(eb, 2);
        G(pSet(g2, L"ECCParameters", eb, cb, 0));
        kst("version2");
        memcpy(eb, mb, cb);
        eb[28 + 2 * 32 + 31] ^= 1;  // B
        G(pSet(g2, L"ECCParameters", eb, cb, 0));
        kst("b-changed");
        G(pSet(g2, L"ECCParameters", mb, cb - 1, 0));
        kst("cb-short");
        memcpy(eb, mb, cb);
        put32(eb + 24, 20);  // cbSeed without a seed
        G(pSet(g2, L"ECCParameters", eb, cb, 0));
        kst("seed-declared");
        G(pSet(galg(L"ECDH_P384", 0), L"ECCParameters", mb, cb, 0));
        kst("on-named-p384");
        nl();
    }
    // Every curve of ECCCurveNameList (bcrypt.h's BCRYPT_ECC_CURVE_* names):
    // its ECCParameters in full (the curve type is the parameter header's
    // second ULONG: 1 short Weierstrass, 2 twisted Edwards, 3 Montgomery),
    // KeyLengths, and whether ECDH and ECDSA make a key on it (D618 item 6:
    // the curves minwine must define from their published parameters).
    static const WCHAR *curves[] = {
        L"brainpoolP160r1", L"brainpoolP160t1", L"brainpoolP192r1", L"brainpoolP192t1", L"brainpoolP224r1",
        L"brainpoolP224t1", L"brainpoolP256r1", L"brainpoolP256t1", L"brainpoolP320r1", L"brainpoolP320t1",
        L"brainpoolP384r1", L"brainpoolP384t1", L"brainpoolP512r1", L"brainpoolP512t1", L"curve25519",
        L"ec192wapi",       L"nistP192",        L"nistP224",        L"nistP256",        L"nistP384",
        L"nistP521",        L"numsP256t1",      L"numsP384t1",      L"numsP512t1",      L"secP160k1",
        L"secP160r1",       L"secP160r2",       L"secP192k1",       L"secP192r1",       L"secP224k1",
        L"secP224r1",       L"secP256k1",       L"secP256r1",       L"secP384r1",       L"secP521r1",
        L"wtls7",           L"wtls9",           L"wtls12",          L"x962P192v1",      L"x962P192v2",
        L"x962P192v3",      L"x962P239v1",      L"x962P239v2",      L"x962P239v3",      L"x962P256v1"};
    static const WCHAR *gen_algs[] = {L"ECDH", L"ECDSA"};
    for (unsigned i = 0; i < N(curves); i++) {
        line("eccblob", "curve-params", curves[i], 0);
        for (unsigned j = 0; j < N(gen_algs); j++) {
            BH g = 0;
            G(pOpen(&g, gen_algs[j], 0, 0));
            if (!ok())
                continue;
            G(pSet(g, L"ECCCurveName", (UCHAR *)curves[i], wbytes(curves[i]), 0));
            sp(j ? "ecdsa-set" : "ecdh-set");
            hex(stv());
            if (ok()) {
                if (j == 0) {
                    kprop("ECCParameters", g, L"ECCParameters");
                    kprop("KeyLengths", g, L"KeyLengths");
                }
                BH y = PAT_PTR;
                G(pGenKP(g, &y, 0, 0));
                if (ok() && y != PAT_PTR) {
                    G(pFin(y, 0));
                    sp(j ? "ecdsa-fin" : "ecdh-fin");
                    hex(stv());
                    if (ok()) {
                        ULONG n = xexp(y, ECCPUBLIC, eb, sizeof eb);
                        if (n != PAT_U32) {
                            sp(j ? "ecdsa-magic" : "ecdh-magic");
                            hex(u32at(eb));
                            kd(j ? "ecdsa-cbkey" : "ecdh-cbkey", u32at(eb + 4));
                        }
                    }
                    pDestroyKey(y);
                }
            }
            pClose(g, 0);
        }
        nl();
    }
}

// ------------------------------------------------------------ dhblob

static void fam_dhblob(void) {
    if (!need("dhblob", 1))
        return;
    BH k = fxkey(FX_DH);
    if (!k)
        return;
    BH dh = galg(L"DH", 0);
    static const WCHAR *types[] = {DHPUBLIC, DHPRIVATE, L"CAPIDHPUBLICBLOB", L"CAPIDHPRIVATEBLOB", L"PUBLICBLOB",
                                   L"PRIVATEBLOB", RSAPUBLIC};
    blob_types("dhblob", "dh", k, dh, types, N(types));
    ULONG pn = xexp(k, DHPUBLIC, eb, sizeof eb);
    ULONG vn = xexp(k, DHPRIVATE, eb2, sizeof eb2);
    if (pn == PAT_U32 || vn == PAT_U32)
        return;
    ULONG cbk = u32at(eb + 4);  // BCRYPT_DH_KEY_BLOB: dwMagic, cbKey; p, g, y [, x]
    unsigned yo = 8 + 2 * cbk;
    line("dhblob", "malformed", 0, 0);
    kimp("cb-minus1", dh, DHPUBLIC, eb, pn - 1, 0);
    kimp("cb-plus1", dh, DHPUBLIC, eb, pn + 1, 0);
    memcpy(mb, eb, pn);
    put32(mb, 0x56504844);
    kimp("private-magic", dh, DHPUBLIC, mb, pn, 0);
    memcpy(mb, eb, pn);
    put32(mb + 4, cbk - 1);
    kimp("cbkey-minus1", dh, DHPUBLIC, mb, pn, 0);
    memcpy(mb, eb, pn);
    fill(mb + yo, cbk, 0);
    kimp("y0", dh, DHPUBLIC, mb, pn, 0);
    mb[yo + cbk - 1] = 1;
    kimp("y1", dh, DHPUBLIC, mb, pn, 0);
    memcpy(mb + yo, eb + 8, cbk);  // y = p
    kimp("y-equals-p", dh, DHPUBLIC, mb, pn, 0);
    mb[yo + cbk - 1] -= 1;  // y = p - 1
    kimp("y-p-minus-1", dh, DHPUBLIC, mb, pn, 0);
    kimp("y-p-minus-1-no-validation", dh, DHPUBLIC, mb, pn, NO_KEY_VALIDATION);
    memcpy(mb, eb, pn);
    fill(mb + 8 + cbk, cbk, 0);
    mb[8 + 2 * cbk - 1] = 1;  // g = 1
    kimp("g1", dh, DHPUBLIC, mb, pn, 0);
    memcpy(mb, eb, pn);
    mb[8 + cbk - 1] ^= 2;  // p changed (still odd)
    kimp("p-changed", dh, DHPUBLIC, mb, pn, 0);
    // Private: x = 0, x changed (y no longer g^x).
    memcpy(mb, eb2, vn);
    fill(mb + 8 + 3 * cbk, vn - (8 + 3 * cbk), 0);
    kimp("x0", dh, DHPRIVATE, mb, vn, 0);
    memcpy(mb, eb2, vn);
    mb[vn - 1] ^= 1;
    kimp("x-changed", dh, DHPRIVATE, mb, vn, 0);
    kimp("x-changed-no-validation", dh, DHPRIVATE, mb, vn, NO_KEY_VALIDATION);
    kd("private-len", vn);
    kd("cbkey", cbk);
    nl();
}

// ------------------------------------------------------------ dsablob

static void fam_dsablob(void) {
    if (!need("dsablob", 1))
        return;
    BH dsa = galg(L"DSA", 0);
    static const WCHAR *types[] = {DSAPUBLIC,           DSAPRIVATE,          L"CAPIDSAPUBLICBLOB",
                                   L"CAPIDSAPRIVATEBLOB", L"V2CAPIDSAPUBLICBLOB", L"V2CAPIDSAPRIVATEBLOB",
                                   L"PUBLICBLOB",       L"PRIVATEBLOB",      RSAPUBLIC};
    BH k1 = fxkey(FX_DSA1024);
    if (k1) {
        blob_types("dsablob", "dsa1024", k1, dsa, types, N(types));
        line("dsablob", "dsa1024", 0, "params");
        kprop("DSAParameters", k1, L"DSAParameters");
        nl();
    }
    BH k2 = fxkey(FX_DSA2048);
    if (k2) {
        blob_types("dsablob", "dsa2048", k2, dsa, types, N(types));
        line("dsablob", "dsa2048", 0, "params");
        kprop("DSAParameters", k2, L"DSAParameters");
        nl();
    }
    if (k1) {
        // BCRYPT_DSA_KEY_BLOB: dwMagic, cbKey, Count[4], Seed[20], q[20];
        // p, g, y [, x[20]].
        ULONG pn = xexp(k1, DSAPUBLIC, eb, sizeof eb);
        ULONG vn = xexp(k1, DSAPRIVATE, eb2, sizeof eb2);
        if (pn != PAT_U32 && vn != PAT_U32) {
            ULONG cbk = u32at(eb + 4);
            line("dsablob", "malformed-v1", 0, 0);
            kimp("cb-minus1", dsa, DSAPUBLIC, eb, pn - 1, 0);
            memcpy(mb, eb, pn);
            mb[8] ^= 1;
            kimp("count-changed", dsa, DSAPUBLIC, mb, pn, 0);
            memcpy(mb, eb, pn);
            mb[12] ^= 1;
            kimp("seed-changed", dsa, DSAPUBLIC, mb, pn, 0);
            memcpy(mb, eb, pn);
            fill(mb + 8, 24, 0xFF);
            kimp("count-seed-ff", dsa, DSAPUBLIC, mb, pn, 0);
            memcpy(mb, eb, pn);
            mb[32 + 19] ^= 2;
            kimp("q-changed", dsa, DSAPUBLIC, mb, pn, 0);
            kimp("q-changed-no-validation", dsa, DSAPUBLIC, mb, pn, NO_KEY_VALIDATION);
            memcpy(mb, eb, pn);
            fill(mb + 52 + cbk, cbk, 0);
            mb[52 + 2 * cbk - 1] = 1;
            kimp("g1", dsa, DSAPUBLIC, mb, pn, 0);
            memcpy(mb, eb, pn);
            mb[52 + 3 * cbk - 1] ^= 1;
            kimp("y-changed", dsa, DSAPUBLIC, mb, pn, 0);
            memcpy(mb, eb2, vn);
            fill(mb + vn - 20, 20, 0);
            kimp("x0", dsa, DSAPRIVATE, mb, vn, 0);
            memcpy(mb, eb2, vn);
            memcpy(mb + vn - 20, eb + 32, 20);  // x = q
            kimp("x-equals-q", dsa, DSAPRIVATE, mb, vn, 0);
            memcpy(mb, eb2, vn);
            mb[vn - 1] ^= 1;
            kimp("x-changed", dsa, DSAPRIVATE, mb, vn, 0);
            memcpy(mb, eb, pn);
            put32(mb, 0x32425044);  // the V2 magic on a V1 blob
            kimp("v2-magic", dsa, DSAPUBLIC, mb, pn, 0);
            nl();
        }
    }
    if (k2) {
        // BCRYPT_DSA_KEY_BLOB_V2: dwMagic, cbKey, hashAlgorithm,
        // standardVersion, cbSeedLength, cbGroupSize, Count[4]; Seed, q, p,
        // g, y [, x].
        ULONG pn = xexp(k2, DSAPUBLIC, eb, sizeof eb);
        if (pn != PAT_U32) {
            line("dsablob", "malformed-v2", 0, 0);
            kd("hash", u32at(eb + 8));
            kd("version", u32at(eb + 12));
            kd("cbseed", u32at(eb + 16));
            kd("cbgroup", u32at(eb + 20));
            static const struct {
                const char *t;
                unsigned off;
                ULONG v;
            } v2[] = {{"hash0", 8, 0},    {"hash2", 8, 2},       {"hash3", 8, 3},      {"version0", 12, 0},
                      {"version2", 12, 2}, {"cbseed20", 16, 20}, {"cbgroup20", 20, 20}, {"cbgroup33", 20, 33}};
            for (unsigned i = 0; i < N(v2); i++) {
                memcpy(mb, eb, pn);
                put32(mb + v2[i].off, v2[i].v);
                kimp(v2[i].t, dsa, DSAPUBLIC, mb, pn, 0);
            }
            memcpy(mb, eb, pn);
            mb[28] ^= 1;  // the seed
            kimp("seed-changed", dsa, DSAPUBLIC, mb, pn, 0);
            memcpy(mb, eb, pn);
            put32(mb, 0x42505344);  // the V1 magic on a V2 blob
            kimp("v1-magic", dsa, DSAPUBLIC, mb, pn, 0);
            nl();
        }
    }
}

// ------------------------------------------------------------ pqblob

static void pq_blobs(const char *t, BH k, BH alg, const WCHAR *pub, const WCHAR *priv, const WCHAR *seed) {
    const WCHAR *types[] = {pub, priv, seed, RSAPUBLIC};
    blob_types("pqblob", t, k, alg, types, N(types));
    ULONG pn = xexp(k, pub, eb, sizeof eb);
    ULONG sn = xexp(k, seed, eb2, sizeof eb2);
    if (pn == PAT_U32 || sn == PAT_U32)
        return;
    // BCRYPT_PQDSA_KEY_BLOB / BCRYPT_MLKEM_KEY_BLOB: dwMagic,
    // cbParameterSet, cbKey; parameterSet (UTF-16, NUL included), key.
    ULONG cps = u32at(eb + 4), ck = u32at(eb + 8);
    line("pqblob", t, 0, "layout");
    kx("pub-magic", u32at(eb));
    kd("cbpset", cps);
    kd("cbkey", ck);
    if (12 + cps <= pn) {
        sp("pset");
        put_name((const WCHAR *)(eb + 12), cps / 2 ? cps / 2 - 1 : 0);
    }
    kx("seed-magic", u32at(eb2));
    kd("seed-cbkey", u32at(eb2 + 8));
    ULONG vn = xexp(k, priv, mb, sizeof mb);
    if (vn != PAT_U32) {
        kx("priv-magic", u32at(mb));
        kd("priv-cbkey", u32at(mb + 8));
    }
    nl();
    // The expanded private key imported, then its seed asked for.
    if (vn != PAT_U32) {
        line("pqblob", t, 0, "private-import");
        BH y = ximp(alg, priv, mb, vn, 0);
        kst("import");
        if (y) {
            ULONG r = PAT_U32;
            G(pExport(y, 0, seed, sig1, sizeof sig1, &r, 0));
            kst("export-seed");
            ULONG n2 = xexp(y, pub, sig1, sizeof sig1);
            kyn("public-same", n2 == pn && bytes_eq(sig1, eb, pn));
            pDestroyKey(y);
        }
        nl();
    }
    line("pqblob", t, 0, "malformed");
    kimp("cb11", alg, pub, eb, 11, 0);
    kimp("cb-minus1", alg, pub, eb, pn - 1, 0);
    kimp("cb-plus1", alg, pub, eb, pn + 1, 0);
    memcpy(mb, eb, pn);
    put32(mb + 4, cps - 1);
    kimp("cbpset-odd", alg, pub, mb, pn, 0);
    memcpy(mb, eb, pn);
    mb[12 + cps - 2] = '7';  // the NUL replaced
    kimp("pset-no-nul", alg, pub, mb, pn, 0);
    memcpy(mb, eb, pn);
    mb[12] = mb[12] == '4' ? '5' : '4';  // another parameter set's name
    kimp("pset-other", alg, pub, mb, pn, 0);
    memcpy(mb, eb, pn);
    put32(mb + 8, ck - 1);
    kimp("cbkey-minus1", alg, pub, mb, pn - 1, 0);
    memcpy(mb, eb, pn);
    put32(mb, u32at(eb2));  // the seed magic on a public blob
    kimp("seed-magic-on-public", alg, pub, mb, pn, 0);
    kimp("public-as-seed-type", alg, seed, eb, pn, 0);
    memcpy(mb, eb2, sn);
    put32(mb + 8, u32at(eb2 + 8) - 1);
    kimp("seed-cbkey-minus1", alg, seed, mb, sn - 1, 0);
    nl();
}

static void fam_pqblob(void) {
    if (!need("pqblob", 1))
        return;
    static const int ds[] = {FX_MLDSA44, FX_MLDSA65, FX_MLDSA87};
    for (unsigned i = 0; i < N(ds); i++) {
        BH k = fxkey(ds[i]);
        if (k)
            pq_blobs(fx[ds[i]].tag, k, galg(L"ML-DSA", 0), PQDSAPUBLIC, PQDSAPRIVATE, PQDSASEED);
    }
    static const int ks[] = {FX_MLKEM512, FX_MLKEM768, FX_MLKEM1024};
    for (unsigned i = 0; i < N(ks); i++) {
        BH k = fxkey(ks[i]);
        if (k)
            pq_blobs(fx[ks[i]].tag, k, galg(L"ML-KEM", 0), MLKEMPUBLIC, MLKEMPRIVATE, MLKEMSEED);
    }
    // FIPS 203's input checks: an encapsulation key with a coefficient of
    // 0xFFF (>= q), a decapsulation key whose stored H(ek) is changed.
    BH k = fxkey(FX_MLKEM768);
    if (k) {
        BH a = galg(L"ML-KEM", 0);
        ULONG pn = xexp(k, MLKEMPUBLIC, eb, sizeof eb);
        ULONG vn = xexp(k, MLKEMPRIVATE, eb2, sizeof eb2);
        line("pqblob", "mlkem768", 0, "fips203-checks");
        if (pn != PAT_U32) {
            ULONG cps = u32at(eb + 4);
            memcpy(mb, eb, pn);
            mb[12 + cps] = 0xFF;
            mb[12 + cps + 1] |= 0x0F;
            kimp("ek-coefficient-fff", a, MLKEMPUBLIC, mb, pn, 0);
        }
        if (vn != PAT_U32) {
            memcpy(mb, eb2, vn);
            mb[vn - 33] ^= 1;  // dk = dk_pke || ek || H(ek) || z: H(ek)'s last byte
            kimp("dk-hash-changed", a, MLKEMPRIVATE, mb, vn, 0);
            memcpy(mb, eb2, vn);
            mb[vn - 1] ^= 1;  // z
            BH y = ximp(a, MLKEMPRIVATE, mb, vn, 0);
            kst("dk-z-changed");
            destroy(y);
        }
        nl();
    }
    // Cross-family imports.
    BH d = fxkey(FX_MLDSA44);
    if (d) {
        ULONG pn = xexp(d, PQDSAPUBLIC, eb, sizeof eb);
        line("pqblob", "cross", 0, 0);
        kimp("mldsa-into-mlkem", galg(L"ML-KEM", 0), PQDSAPUBLIC, eb, pn, 0);
        kimp("mldsa-as-mlkem-type", galg(L"ML-KEM", 0), MLKEMPUBLIC, eb, pn, 0);
        kimp("mldsa-into-composite", open_alg(L"Composite-ML-DSA"), PQDSAPUBLIC, eb, pn, 0);
        nl();
    }
}

// ------------------------------------------------------------ kem

static unsigned char ss1[256], ss2[256], ct1[4096];

static void fam_kem(void) {
    if (!need("kem", pEncaps && pDecaps)) {
        return;
    }
    static const int ks[] = {FX_MLKEM512, FX_MLKEM768, FX_MLKEM1024};
    for (unsigned i = 0; i < N(ks); i++) {
        BH k = fxkey(ks[i]);
        if (!k)
            continue;
        line("kem", fx[ks[i]].tag, 0, 0);
        kprop("secret-length", k, L"KEMSharedSecretLength");
        kprop("ciphertext-length", k, L"KEMCiphertextLength");
        ULONG cs = PAT_U32, cc = PAT_U32;
        G(pEncaps(k, 0, 0, &cs, 0, 0, &cc, 0));
        kst("query");
        kcb("query-secret", cs);
        kcb("query-ct", cc);
        if (!ok() || cs > sizeof ss1 || cc > sizeof ct1) {
            nl();
            continue;
        }
        ULONG s0 = cs, c0 = cc;
        cs = cc = PAT_U32;
        G(pEncaps(k, ss1, s0, &cs, 0, 0, &cc, 0));
        kst("null-ct");
        kcb("null-ct-res", cc);
        cs = cc = PAT_U32;
        G(pEncaps(k, 0, 0, &cs, ct1, c0, &cc, 0));
        kst("null-secret");
        cs = cc = PAT_U32;
        G(pEncaps(k, ss1, s0 - 1, &cs, ct1, c0, &cc, 0));
        kst("short-secret");
        kcb("short-secret-res", cs);
        cs = cc = PAT_U32;
        G(pEncaps(k, ss1, s0, &cs, ct1, c0 - 1, &cc, 0));
        kst("short-ct");
        kcb("short-ct-res", cc);
        G(pEncaps(k, ss1, s0, 0, ct1, c0, &cc, 0));
        kst("null-pcbsecret");
        G(pEncaps(k, ss1, s0, &cs, ct1, c0, &cc, 1));
        kst("flags1");
        fill(ss1, sizeof ss1, 0xCC);
        cs = cc = PAT_U32;
        G(pEncaps(k, ss1, s0 + 8, &cs, ct1, c0 + 8, &cc, 0));
        kst("encaps");
        kcb("secret-res", cs);
        kcb("ct-res", cc);
        if (ok()) {
            kh("secret", ss1, cs);
            khl("ct", ct1, cc);
            ULONG r = PAT_U32;
            G(pDecaps(k, ct1, c0, 0, 0, &r, 0));
            kst("decaps-query");
            kcb("decaps-query-res", r);
            r = PAT_U32;
            fill(ss2, sizeof ss2, 0xCC);
            G(pDecaps(k, ct1, c0, ss2, s0, &r, 0));
            kst("decaps");
            kyn("decaps-same", ok() && r == s0 && bytes_eq(ss1, ss2, s0));
            G(pDecaps(k, ct1, c0, ss2, s0 - 1, &r, 0));
            kst("decaps-short");
            G(pDecaps(k, ct1, c0 - 1, ss2, s0, &r, 0));
            kst("decaps-ct-short");
            G(pDecaps(k, ct1, c0 + 1, ss2, s0, &r, 0));
            kst("decaps-ct-long");
            G(pDecaps(k, ct1, c0, ss2, s0, &r, 1));
            kst("decaps-flags1");
            // Implicit rejection: a changed ciphertext decapsulates to
            // J(z || c), deterministic for the fixture's key.
            ct1[0] ^= 1;
            r = PAT_U32;
            G(pDecaps(k, ct1, c0, ss2, s0, &r, 0));
            kst("decaps-tampered");
            if (ok()) {
                kyn("tampered-same", bytes_eq(ss1, ss2, s0));
                kh("tampered-secret", ss2, r);
                khl("tampered-ct", ct1, c0);
            }
            ct1[0] ^= 1;
        }
        nl();
        // A public-only key.
        BH p = fxpub(ks[i], MLKEMPUBLIC);
        line("kem", fx[ks[i]].tag, 0, "public-only");
        if (p) {
            cs = cc = PAT_U32;
            G(pEncaps(p, ss1, s0, &cs, ct1, c0, &cc, 0));
            kst("encaps");
            ULONG r = PAT_U32;
            G(pDecaps(p, ct1, c0, ss2, s0, &r, 0));
            kst("decaps");
            pDestroyKey(p);
        }
        nl();
    }
    // KEM calls on other keys.
    line("kem", "other-keys", 0, 0);
    ULONG cs = PAT_U32, cc = PAT_U32;
    BH r = fxkey(FX_RSA1024);
    G(pEncaps(r, ss1, 32, &cs, ct1, sizeof ct1, &cc, 0));
    kst("rsa");
    BH d = fxkey(FX_MLDSA44);
    G(pEncaps(d, ss1, 32, &cs, ct1, sizeof ct1, &cc, 0));
    kst("mldsa");
    G(pEncaps(0, ss1, 32, &cs, ct1, sizeof ct1, &cc, 0));
    kst("null-key");
    G(pDecaps(0, ct1, 768, ss1, 32, &cs, 0));
    kst("decaps-null-key");
    nl();
}

// ------------------------------------------------------------ rsasign

static void fam_rsasign(void) {
    if (!need("rsasign", pSign && pVerify))
        return;
    BH k = fxkey(FX_RSA1024);
    if (!k)
        return;
    static PKCS1_ p1;
    static PSS_ ps;
    // PKCS#1 v1.5 with each hash identifier and the right hash length,
    // printed (deterministic: later slices recompute them).
    static const struct {
        const WCHAR *alg;
        ULONG len;
    } hl[] = {{0, 32},          {0, 0},           {0, 117},         {0, 118},          {L"SHA1", 20},
              {L"MD5", 16},     {L"MD4", 16},     {L"MD2", 16},     {L"SHA256", 32},   {L"SHA384", 48},
              {L"SHA512", 64},  {L"SHA3-256", 32}, {L"SHA3-384", 48}, {L"SHA3-512", 64}, {L"SHAKE128", 32},
              {L"SHA256", 31},  {L"SHA256", 33},  {L"SHA256", 0},   {L"sha256", 32},   {L"XYZ", 32},
              {L"AES", 16},     {L"HMAC", 32}};
    for (unsigned i = 0; i < N(hl); i++) {
        p1.pszAlgId = hl[i].alg;
        line("rsasign", "pkcs1", hl[i].alg ? hl[i].alg : L"null", 0);
        kd("len", hl[i].len);
        ULONG n = xsign(k, &p1, pattern, hl[i].len, 256, PAD_PKCS1);
        if (n != PAT_U32) {
            memcpy(sig1, GOUT, n);
            kh("sig", sig1, n);
            kver("verify", k, &p1, pattern, hl[i].len, sig1, n, PAD_PKCS1);
            ULONG n2 = qsign(k, &p1, pattern, hl[i].len, sig2, sizeof sig2, PAD_PKCS1);
            kyn("again-same", n2 == n && bytes_eq(sig1, sig2, n));
        }
        nl();
    }
    // Arguments and flags (SHA256, a 32-byte hash).
    p1.pszAlgId = L"SHA256";
    line("rsasign", "args", 0, 0);
    ULONG res = PAT_U32;
    G(pSign(k, 0, pattern, 32, sig1, 256, &res, PAD_PKCS1));
    kst("pkcs1-null-pad");
    res = PAT_U32;
    G(pSign(k, 0, pattern, 32, sig1, 256, &res, 0));
    kst("flags0-null-pad");
    kcb("flags0-res", res);
    res = PAT_U32;
    G(pSign(k, &p1, pattern, 32, sig1, 256, &res, 0));
    kst("flags0-pad");
    G(pSign(k, &p1, pattern, 32, sig1, 256, &res, PAD_PKCS1 | PAD_PSS));
    kst("pkcs1-pss");
    G(pSign(k, &p1, pattern, 32, sig1, 256, &res, PAD_PQDSA));
    kst("pqdsa");
    G(pSign(k, &p1, pattern, 32, sig1, 256, &res, PAD_PKCS1_OPTIONAL_HASH_OID));
    kst("optional-oid");
    G(pSign(k, &p1, pattern, 32, sig1, 256, &res, PAD_OAEP));
    kst("oaep");
    G(pSign(k, &p1, pattern, 32, sig1, 256, &res, PAD_NONE));
    kst("none");
    G(pSign(k, &p1, pattern, 32, sig1, 256, &res, PAD_PKCS1 | 0x80000000u));
    kst("pkcs1-high");
    G(pSign(k, &p1, pattern, 32, sig1, 256, 0, PAD_PKCS1));
    kst("null-res");
    res = PAT_U32;
    G(pSign(k, &p1, 0, 32, sig1, 256, &res, PAD_PKCS1));
    kst("null-input");
    nl();
    line("rsasign", "sizes", 0, 0);
    xsign(k, &p1, pattern, 32, -1, PAD_PKCS1);
    nl();
    line("rsasign", "sizes", 0, "127");
    xsign(k, &p1, pattern, 32, 127, PAD_PKCS1);
    nl();
    line("rsasign", "sizes", 0, "200");
    xsign(k, &p1, pattern, 32, 200, PAD_PKCS1);
    nl();
    line("rsasign", "sizes", 0, "null-input-query");
    xsign(k, &p1, 0, 0, -1, PAD_PKCS1);
    nl();

    // Verification.
    ULONG n = qsign(k, &p1, pattern, 32, sig1, sizeof sig1, PAD_PKCS1);
    if (n != PAT_U32) {
        line("rsasign", "verify", 0, 0);
        kver("ok", k, &p1, pattern, 32, sig1, n, PAD_PKCS1);
        sig1[n - 1] ^= 1;
        kver("sig-changed", k, &p1, pattern, 32, sig1, n, PAD_PKCS1);
        sig1[n - 1] ^= 1;
        kver("hash-changed", k, &p1, pattern + 1, 32, sig1, n, PAD_PKCS1);
        kver("sig-short", k, &p1, pattern, 32, sig1, n - 1, PAD_PKCS1);
        kver("sig-long", k, &p1, pattern, 32, sig1, n + 1, PAD_PKCS1);
        kver("sig-zero-len", k, &p1, pattern, 32, sig1, 0, PAD_PKCS1);
        kver("flags0", k, &p1, pattern, 32, sig1, n, 0);
        kver("null-pad", k, 0, pattern, 32, sig1, n, PAD_PKCS1);
        p1.pszAlgId = L"SHA384";
        kver("other-alg", k, &p1, pattern, 32, sig1, n, PAD_PKCS1);
        p1.pszAlgId = 0;
        kver("null-alg", k, &p1, pattern, 32, sig1, n, PAD_PKCS1);
        p1.pszAlgId = L"SHA256";
        kver("optional-oid", k, &p1, pattern, 32, sig1, n, PAD_PKCS1 | PAD_PKCS1_OPTIONAL_HASH_OID);
        BH pub = fxpub(FX_RSA1024, RSAPUBLIC);
        if (pub) {
            kver("public-only", pub, &p1, pattern, 32, sig1, n, PAD_PKCS1);
            res = PAT_U32;
            G(pSign(pub, &p1, pattern, 32, sig2, 256, &res, PAD_PKCS1));
            kst("public-only-sign");
            pDestroyKey(pub);
        }
        nl();
        // A signature without DigestInfo verified with OPTIONAL_HASH_OID.
        p1.pszAlgId = 0;
        ULONG n0 = qsign(k, &p1, pattern, 32, sig2, sizeof sig2, PAD_PKCS1);
        p1.pszAlgId = L"SHA256";
        line("rsasign", "optional-oid", 0, 0);
        if (n0 != PAT_U32) {
            kver("raw-sig-with-oid", k, &p1, pattern, 32, sig2, n0, PAD_PKCS1);
            kver("raw-sig-optional", k, &p1, pattern, 32, sig2, n0, PAD_PKCS1 | PAD_PKCS1_OPTIONAL_HASH_OID);
        }
        nl();
    }

    // PSS: salt lengths (emLen 128, hLen 32: at most 94).
    static const ULONG salts[] = {0, 20, 32, 94, 95, 200};
    for (unsigned i = 0; i < N(salts); i++) {
        ps.pszAlgId = L"SHA256";
        ps.cbSalt = salts[i];
        line("rsasign", "pss", 0, 0);
        kd("salt", salts[i]);
        ULONG m = xsign(k, &ps, pattern, 32, 256, PAD_PSS);
        if (m != PAT_U32) {
            memcpy(sig1, GOUT, m);
            kh("sig", sig1, m);
            kver("verify", k, &ps, pattern, 32, sig1, m, PAD_PSS);
            ULONG m2 = qsign(k, &ps, pattern, 32, sig2, sizeof sig2, PAD_PSS);
            kyn("again-same", m2 == m && bytes_eq(sig1, sig2, m));
            ps.cbSalt = salts[i] == 20 ? 32 : 20;
            kver("verify-other-salt", k, &ps, pattern, 32, sig1, m, PAD_PSS);
        }
        nl();
    }
    line("rsasign", "pss-args", 0, 0);
    ps.pszAlgId = 0;
    ps.cbSalt = 20;
    xsign(k, &ps, pattern, 32, 256, PAD_PSS);
    ps.pszAlgId = L"SHA256";
    ps.cbSalt = 32;
    res = PAT_U32;
    G(pSign(k, &ps, pattern, 20, sig1, 256, &res, PAD_PSS));
    kst("hash-length-20");
    ps.pszAlgId = L"SHA1";
    G(pSign(k, &ps, pattern, 20, sig1, 256, &res, PAD_PSS));
    kst("sha1");
    ps.pszAlgId = L"MD5";
    G(pSign(k, &ps, pattern, 16, sig1, 256, &res, PAD_PSS));
    kst("md5");
    ps.pszAlgId = L"SHA512";
    ps.cbSalt = 64;
    G(pSign(k, &ps, pattern, 64, sig1, 256, &res, PAD_PSS));
    kst("sha512-salt64");
    nl();

    // RSA_SIGN: the same private key imported.
    ULONG fn = xexp(k, RSAFULLPRIVATE, eb, sizeof eb);
    BH rs = fn == PAT_U32 ? 0 : ximp(galg(L"RSA_SIGN", 0), RSAFULLPRIVATE, eb, fn, 0);
    line("rsasign", "rsa-sign-alg", 0, 0);
    kst("import");
    if (rs) {
        p1.pszAlgId = L"SHA256";
        ULONG a = qsign(k, &p1, pattern, 32, sig1, sizeof sig1, PAD_PKCS1);
        ULONG b = qsign(rs, &p1, pattern, 32, sig2, sizeof sig2, PAD_PKCS1);
        kst("sign");
        kyn("same-as-rsa", a == b && a != PAT_U32 && bytes_eq(sig1, sig2, a));
        ULONG r2 = PAT_U32;
        G(pEnc(rs, pattern, 16, 0, 0, 0, sig2, 256, &r2, PAD_PKCS1));
        kst("encrypt");
        pDestroyKey(rs);
    }
    nl();
    // 2048-bit PKCS#1 and PSS with the largest salt.
    BH k2 = fxkey(FX_RSA2048);
    if (k2) {
        p1.pszAlgId = L"SHA512";
        line("rsasign", "rsa2048", 0, "pkcs1-sha512");
        ULONG m = xsign(k2, &p1, pattern, 64, 512, PAD_PKCS1);
        if (m != PAT_U32)
            kh("sig", GOUT, m);
        nl();
        ps.pszAlgId = L"SHA256";
        ps.cbSalt = 256 - 32 - 2;
        line("rsasign", "rsa2048", 0, "pss-max");
        kd("salt", ps.cbSalt);
        m = xsign(k2, &ps, pattern, 32, 512, PAD_PSS);
        if (m != PAT_U32) {
            memcpy(sig1, GOUT, m);
            kh("sig", sig1, m);
            kver("verify", k2, &ps, pattern, 32, sig1, m, PAD_PSS);
        }
        nl();
    }
}

// ------------------------------------------------------------ eccsign

static void ecc_sign_one(const char *t, BH k, ULONG hlen_default) {
    static const ULONG lens[] = {0, 1, 20, 32, 48, 64, 66, 100, 200};
    line("eccsign", t, 0, "lengths");
    for (unsigned i = 0; i < N(lens); i++) {
        ULONG res = PAT_U32;
        G(pSign(k, 0, pattern, lens[i], sig1, sizeof sig1, &res, 0));
        out(" ");
        dec(lens[i]);
        out("=");
        hex(stv());
        if (ok()) {
            G(pVerify(k, 0, pattern, lens[i], sig1, res, 0));
            out(":");
            hex(stv());
        }
    }
    nl();
    line("eccsign", t, 0, "sign");
    ULONG n = xsign(k, 0, pattern, hlen_default, -1, 0);
    n = xsign(k, 0, pattern, hlen_default, 512, 0);
    if (n != PAT_U32) {
        memcpy(sig1, GOUT, n);
        kh("sig", sig1, n);
        ULONG n2 = qsign(k, 0, pattern, hlen_default, sig2, sizeof sig2, 0);
        kyn("again-same", n2 == n && bytes_eq(sig1, sig2, n));
        kh("sig2", sig2, n2 == PAT_U32 ? 0 : n2);
    }
    nl();
    if (n == PAT_U32)
        return;
    line("eccsign", t, 0, "verify");
    kver("ok", k, 0, pattern, hlen_default, sig1, n, 0);
    sig1[n - 1] ^= 1;
    kver("s-changed", k, 0, pattern, hlen_default, sig1, n, 0);
    sig1[n - 1] ^= 1;
    kver("short", k, 0, pattern, hlen_default, sig1, n - 1, 0);
    kver("long", k, 0, pattern, hlen_default, sig1, n + 1, 0);
    kver("pkcs1", k, 0, pattern, hlen_default, sig1, n, PAD_PKCS1);
    static PKCS1_ p1 = {L"SHA256"};
    kver("pad-flags0", k, &p1, pattern, hlen_default, sig1, n, 0);
    // s replaced by n - s (the high-S twin), r = 0.
    unsigned ol = 0, oo = order_of(k, &ol);
    if (oo && 2 * ol == n) {
        memcpy(sig2, sig1, n);
        int borrow = 0;
        for (int i = (int)ol - 1; i >= 0; i--) {
            int v = (int)pbuf[oo + i] - (int)sig1[ol + i] - borrow;
            borrow = v < 0;
            sig2[ol + i] = (unsigned char)(v + (borrow ? 256 : 0));
        }
        kver("high-s", k, 0, pattern, hlen_default, sig2, n, 0);
    }
    memcpy(sig2, sig1, n);
    fill(sig2, n / 2, 0);
    kver("r0", k, 0, pattern, hlen_default, sig2, n, 0);
    nl();
    line("eccsign", t, 0, "args");
    ULONG res = PAT_U32;
    G(pSign(k, &p1, pattern, hlen_default, sig2, 512, &res, 0));
    kst("pad-flags0");
    G(pSign(k, 0, pattern, hlen_default, sig2, 512, &res, PAD_PKCS1));
    kst("pkcs1");
    G(pSign(k, 0, pattern, hlen_default, sig2, n - 1, &res, 0));
    kst("short");
    kcb("short-res", res);
    nl();
}

static void fam_eccsign(void) {
    if (!need("eccsign", pSign && pVerify))
        return;
    static const struct {
        int fx;
        ULONG h;
    } ks[] = {{FX_ECDSA256, 32}, {FX_ECDSA384, 48}, {FX_ECDSA521, 64}, {FX_ECDSA_K1, 32}, {FX_ECDSA_BP384, 48}, {FX_ECDSA_P192, 20}};
    for (unsigned i = 0; i < N(ks); i++) {
        BH k = fxkey(ks[i].fx);
        if (k)
            ecc_sign_one(fx[ks[i].fx].tag, k, ks[i].h);
    }
    line("eccsign", "other-keys", 0, 0);
    ULONG res = PAT_U32;
    BH h = fxkey(FX_ECDH256);
    G(pSign(h, 0, pattern, 32, sig1, 512, &res, 0));
    kst("ecdh-sign");
    BH k = fxkey(FX_ECDSA256);
    ULONG n = k ? qsign(k, 0, pattern, 32, sig1, sizeof sig1, 0) : PAT_U32;
    if (n != PAT_U32) {
        kver("ecdh-verify", h, 0, pattern, 32, sig1, n, 0);
        BH pub = fxpub(FX_ECDSA256, ECCPUBLIC);
        if (pub) {
            kver("public-only-verify", pub, 0, pattern, 32, sig1, n, 0);
            G(pSign(pub, 0, pattern, 32, sig2, 512, &res, 0));
            kst("public-only-sign");
            pDestroyKey(pub);
        }
        kver("p384-key", fxkey(FX_ECDSA384), 0, pattern, 32, sig1, n, 0);
    }
    nl();
}

// ------------------------------------------------------------ dsasign

static void fam_dsasign(void) {
    if (!need("dsasign", pSign && pVerify))
        return;
    static const struct {
        int fx;
        ULONG h;
    } ks[] = {{FX_DSA1024, 20}, {FX_DSA2048, 32}};
    for (unsigned i = 0; i < N(ks); i++) {
        BH k = fxkey(ks[i].fx);
        if (!k)
            continue;
        static const ULONG lens[] = {0, 16, 19, 20, 21, 28, 32, 33, 48, 64};
        line("dsasign", fx[ks[i].fx].tag, 0, "lengths");
        for (unsigned j = 0; j < N(lens); j++) {
            ULONG res = PAT_U32;
            G(pSign(k, 0, pattern, lens[j], sig1, sizeof sig1, &res, 0));
            out(" ");
            dec(lens[j]);
            out("=");
            hex(stv());
            if (ok()) {
                out(":");
                dec(res);
                G(pVerify(k, 0, pattern, lens[j], sig1, res, 0));
                out(":");
                hex(stv());
            }
        }
        nl();
        line("dsasign", fx[ks[i].fx].tag, 0, "sign");
        xsign(k, 0, pattern, ks[i].h, -1, 0);
        ULONG n = xsign(k, 0, pattern, ks[i].h, 256, 0);
        if (n != PAT_U32) {
            memcpy(sig1, GOUT, n);
            kh("sig", sig1, n);
            ULONG n2 = qsign(k, 0, pattern, ks[i].h, sig2, sizeof sig2, 0);
            kyn("again-same", n2 == n && bytes_eq(sig1, sig2, n));
            kver("verify", k, 0, pattern, ks[i].h, sig1, n, 0);
            sig1[n - 1] ^= 1;
            kver("s-changed", k, 0, pattern, ks[i].h, sig1, n, 0);
            sig1[n - 1] ^= 1;
            kver("short", k, 0, pattern, ks[i].h, sig1, n - 1, 0);
            kver("pkcs1", k, 0, pattern, ks[i].h, sig1, n, PAD_PKCS1);
            ULONG res = PAT_U32;
            G(pSign(k, 0, pattern, ks[i].h, sig2, 256, &res, PAD_PKCS1));
            kst("sign-pkcs1");
            G(pSign(k, 0, pattern, ks[i].h, sig2, n - 1, &res, 0));
            kst("sign-short");
            kcb("sign-short-res", res);
        }
        nl();
    }
}

// ------------------------------------------------------------ mldsa

static void fam_mldsa(void) {
    if (!need("mldsa", pSign && pVerify))
        return;
    static const int ks[] = {FX_MLDSA44, FX_MLDSA65, FX_MLDSA87};
    static PQ_ pq;
    static unsigned char ctx[300];
    for (unsigned i = 0; i < sizeof ctx; i++)
        ctx[i] = (unsigned char)('a' + i % 26);
    for (unsigned i = 0; i < N(ks); i++) {
        BH k = fxkey(ks[i]);
        if (!k)
            continue;
        const char *t = fx[ks[i]].tag;
        line("mldsa", t, 0, "pure");
        ULONG n = xsign(k, 0, pattern, 7, -1, 0);
        n = qsign(k, 0, pattern, 7, sig1, sizeof sig1, 0);
        kst("sign-null-pad");
        if (n != PAT_U32) {
            kd("len", n);
            khl("sig", sig1, n);
            ULONG n2 = qsign(k, 0, pattern, 7, sig2, sizeof sig2, 0);
            kyn("again-same", n2 == n && bytes_eq(sig1, sig2, n));
            kver("verify", k, 0, pattern, 7, sig1, n, 0);
            pq.pbCtx = 0;
            pq.cbCtx = 0;
            pq.pszPrehashAlgId = 0;
            kver("verify-empty-pad", k, &pq, pattern, 7, sig1, n, PAD_PQDSA);
            sig1[0] ^= 1;
            kver("verify-changed", k, 0, pattern, 7, sig1, n, 0);
            sig1[0] ^= 1;
            kver("verify-short", k, 0, pattern, 7, sig1, n - 1, 0);
        }
        nl();
        // A context string.
        pq.pbCtx = ctx;
        pq.cbCtx = 7;
        pq.pszPrehashAlgId = 0;
        line("mldsa", t, 0, "context");
        n = qsign(k, &pq, pattern, 7, sig1, sizeof sig1, PAD_PQDSA);
        kst("sign");
        if (n != PAT_U32) {
            khl("sig", sig1, n);
            kver("verify", k, &pq, pattern, 7, sig1, n, PAD_PQDSA);
            kver("verify-no-ctx", k, 0, pattern, 7, sig1, n, 0);
            pq.cbCtx = 6;
            kver("verify-other-ctx", k, &pq, pattern, 7, sig1, n, PAD_PQDSA);
        }
        ULONG res = PAT_U32;
        pq.cbCtx = 255;
        G(pSign(k, &pq, pattern, 7, sig2, sizeof sig2, &res, PAD_PQDSA));
        kst("ctx255");
        pq.cbCtx = 256;
        G(pSign(k, &pq, pattern, 7, sig2, sizeof sig2, &res, PAD_PQDSA));
        kst("ctx256");
        pq.pbCtx = 0;
        pq.cbCtx = 5;
        G(pSign(k, &pq, pattern, 7, sig2, sizeof sig2, &res, PAD_PQDSA));
        kst("null-ctx-len5");
        pq.pbCtx = ctx;
        pq.cbCtx = 0;
        G(pSign(k, &pq, pattern, 7, sig2, sizeof sig2, &res, PAD_PQDSA));
        kst("ctx-len0");
        G(pSign(k, &pq, pattern, 7, sig2, sizeof sig2, &res, 0));
        kst("pad-flags0");
        G(pSign(k, 0, pattern, 7, sig2, sizeof sig2, &res, PAD_PQDSA));
        kst("null-pad-pqdsa");
        G(pSign(k, 0, pattern, 7, sig2, sizeof sig2, &res, PAD_PKCS1));
        kst("pkcs1");
        G(pSign(k, 0, pattern, 0, sig2, sizeof sig2, &res, 0));
        kst("empty-message");
        G(pSign(k, 0, pattern, 7, sig2, 100, &res, 0));
        kst("short");
        kcb("short-res", res);
        nl();
        // Pre-hash (HashML-DSA).
        static const struct {
            const WCHAR *alg;
            ULONG len;
        } ph[] = {{L"SHA256", 32}, {L"SHA256", 31}, {L"SHA384", 48}, {L"SHA512", 64},  {L"SHA3-256", 32},
                  {L"SHA3-512", 64}, {L"SHAKE128", 32}, {L"SHAKE256", 64}, {L"SHA1", 20}, {L"MD5", 16}, {L"XYZ", 32}};
        line("mldsa", t, 0, "prehash");
        for (unsigned j = 0; j < N(ph); j++) {
            pq.pbCtx = 0;
            pq.cbCtx = 0;
            pq.pszPrehashAlgId = ph[j].alg;
            res = PAT_U32;
            G(pSign(k, &pq, pattern, ph[j].len, sig2, sizeof sig2, &res, PAD_PQDSA));
            out(" ");
            put_name(ph[j].alg, wlen(ph[j].alg));
            out(":");
            dec(ph[j].len);
            out("=");
            hex(stv());
            if (ok()) {
                G(pVerify(k, &pq, pattern, ph[j].len, sig2, res, PAD_PQDSA));
                out(":");
                hex(stv());
                G(pVerify(k, 0, pattern, ph[j].len, sig2, res, 0));
                out(":pure-");
                hex(stv());
            }
        }
        nl();
        if (ks[i] == FX_MLDSA44) {
            pq.pszPrehashAlgId = L"SHA256";
            line("mldsa", t, 0, "prehash-sha256");
            n = qsign(k, &pq, pattern, 32, sig1, sizeof sig1, PAD_PQDSA);
            kst("sign");
            if (n != PAT_U32)
                khl("sig", sig1, n);
            nl();
        }
        // External mu (BCRYPT_MLDSA_EXTERNAL_MU): a 64-byte mu.
        line("mldsa", t, 0, "external-mu");
        res = PAT_U32;
        G(pSign(k, 0, pattern, 64, sig2, sizeof sig2, &res, MLDSA_EXTERNAL_MU));
        kst("sign64");
        if (ok()) {
            G(pVerify(k, 0, pattern, 64, sig2, res, MLDSA_EXTERNAL_MU));
            kst("verify64");
            if (ks[i] == FX_MLDSA44)
                khl("sig", sig2, res);
        }
        G(pSign(k, 0, pattern, 63, sig2, sizeof sig2, &res, MLDSA_EXTERNAL_MU));
        kst("sign63");
        pq.pbCtx = ctx;
        pq.cbCtx = 3;
        pq.pszPrehashAlgId = 0;
        G(pSign(k, &pq, pattern, 64, sig2, sizeof sig2, &res, MLDSA_EXTERNAL_MU | PAD_PQDSA));
        kst("with-ctx");
        nl();
        // A public-only key.
        BH p = fxpub(ks[i], PQDSAPUBLIC);
        line("mldsa", t, 0, "public-only");
        if (p) {
            n = qsign(k, 0, pattern, 7, sig1, sizeof sig1, 0);
            if (n != PAT_U32)
                kver("verify", p, 0, pattern, 7, sig1, n, 0);
            G(pSign(p, 0, pattern, 7, sig2, sizeof sig2, &res, 0));
            kst("sign");
            pDestroyKey(p);
        }
        nl();
    }
}

// ------------------------------------------------------------ composite

static void fam_composite(void) {
    if (!need("composite", pSign && pVerify))
        return;
    static const WCHAR *dsets[] = {L"44-ECDSA-P256-SHA256", L"65-ECDSA-P256-SHA512", L"65-ECDSA-P384-SHA512",
                                   L"87-ECDSA-P384-SHA512"};
    BH a = open_alg(L"Composite-ML-DSA");
    static PQ_ pq;
    static unsigned char ctx[8] = {'c', 't', 'x'};
    for (unsigned i = 0; i < N(dsets); i++) {
        BH k = PAT_PTR;
        line("composite", "mldsa", dsets[i], 0);
        G(pGenKP(a, &k, 0, 0));
        kst("gen");
        if (!ok() || k == PAT_PTR) {
            nl();
            continue;
        }
        G(pSet(k, L"ParameterSetName", (UCHAR *)dsets[i], wbytes(dsets[i]), 0));
        kst("pset");
        G(pFin(k, 0));
        kst("fin");
        if (ok()) {
            static const WCHAR *ts[] = {PQDSAPUBLIC, PQDSAPRIVATE, PQDSASEED};
            for (unsigned j = 0; j < N(ts); j++) {
                ULONG n = xexp(k, ts[j], eb, sizeof eb);
                sp(j == 0 ? "public" : j == 1 ? "private" : "seed");
                if (n == PAT_U32) {
                    out("st:");
                    hex(stv());
                } else {
                    out("magic:");
                    hex(u32at(eb));
                    out(":cbkey:");
                    dec(u32at(eb + 8));
                    out(":len:");
                    dec(n);
                }
            }
            ULONG n = qsign(k, 0, pattern, 7, sig1, sizeof sig1, 0);
            kst("sign");
            if (n != PAT_U32) {
                kd("siglen", n);
                kver("verify", k, 0, pattern, 7, sig1, n, 0);
                ULONG n2 = qsign(k, 0, pattern, 7, sig2, sizeof sig2, 0);
                kyn("again-same", n2 == n && bytes_eq(sig1, sig2, n));
            }
            pq.pbCtx = ctx;
            pq.cbCtx = 3;
            pq.pszPrehashAlgId = 0;
            n = qsign(k, &pq, pattern, 7, sig1, sizeof sig1, PAD_PQDSA);
            kst("sign-ctx");
            pq.pszPrehashAlgId = L"SHA256";
            n = qsign(k, &pq, pattern, 32, sig1, sizeof sig1, PAD_PQDSA);
            kst("sign-prehash");
            if (i == 0) {
                ULONG pn = xexp(k, PQDSAPUBLIC, eb, sizeof eb);
                n = qsign(k, 0, pattern, 7, sig1, sizeof sig1, 0);
                if (pn != PAT_U32 && n != PAT_U32) {
                    khl("pub", eb, pn);
                    khl("sig", sig1, n);
                }
            }
        }
        pDestroyKey(k);
        nl();
    }
    static const WCHAR *ksets[] = {L"768-P256", L"768-X25519", L"1024-P384"};
    BH b = open_alg(L"Composite-ML-KEM");
    for (unsigned i = 0; i < N(ksets); i++) {
        BH k = PAT_PTR;
        line("composite", "mlkem", ksets[i], 0);
        G(pGenKP(b, &k, 0, 0));
        kst("gen");
        if (!ok() || k == PAT_PTR) {
            nl();
            continue;
        }
        G(pSet(k, L"ParameterSetName", (UCHAR *)ksets[i], wbytes(ksets[i]), 0));
        kst("pset");
        G(pFin(k, 0));
        kst("fin");
        if (ok()) {
            static const WCHAR *ts[] = {CMLKEMPUBLIC, CMLKEMPRIVATE, CMLKEMSEED, MLKEMPUBLIC};
            for (unsigned j = 0; j < N(ts); j++) {
                ULONG n = xexp(k, ts[j], eb, sizeof eb);
                sp(j == 0 ? "public" : j == 1 ? "private" : j == 2 ? "seed" : "mlkem-public");
                if (n == PAT_U32) {
                    out("st:");
                    hex(stv());
                } else {
                    out("magic:");
                    hex(u32at(eb));
                    out(":cbkey:");
                    dec(u32at(eb + 8));
                    out(":len:");
                    dec(n);
                }
            }
            kprop("secret-length", k, L"KEMSharedSecretLength");
            kprop("ciphertext-length", k, L"KEMCiphertextLength");
            if (pEncaps && pDecaps) {
                ULONG cs = PAT_U32, cc = PAT_U32;
                G(pEncaps(k, ss1, sizeof ss1, &cs, ct1, sizeof ct1, &cc, 0));
                kst("encaps");
                if (ok()) {
                    ULONG r = PAT_U32;
                    G(pDecaps(k, ct1, cc, ss2, sizeof ss2, &r, 0));
                    kst("decaps");
                    kyn("decaps-same", ok() && r == cs && bytes_eq(ss1, ss2, cs));
                    kd("ctlen", cc);
                }
            }
        }
        pDestroyKey(k);
        nl();
    }
}

// ------------------------------------------------------------ rsaenc

static void fam_rsaenc(void) {
    if (!need("rsaenc", pEnc && pDec))
        return;
    BH k = fxkey(FX_RSA1024);
    if (!k)
        return;
    static unsigned char m[256];
    static OAEP_ oa;
    // Raw RSA (BCRYPT_PAD_NONE): a 128-byte value below n.
    memcpy(m, pattern, 128);
    m[0] = 0;
    line("rsaenc", "none", 0, "128");
    ULONG n = xcrypt(0, k, m, 128, 0, 256, PAD_NONE);
    if (n != PAT_U32) {
        memcpy(sig1, GOUT, n);
        kh("out", sig1, n);
        ULONG d = xcrypt(1, k, sig1, n, 0, 256, PAD_NONE);
        if (d != PAT_U32) {
            kh("dec", GOUT, d);
            kyn("roundtrip", d == 128 && bytes_eq(GOUT, m, 128));
        }
    }
    nl();
    line("rsaenc", "none", 0, "lengths");
    static const ULONG nl_[] = {1, 16, 127, 129};
    for (unsigned i = 0; i < N(nl_); i++) {
        ULONG res = PAT_U32;
        G(pEnc(k, m, nl_[i], 0, 0, 0, sig2, 256, &res, PAD_NONE));
        out(" ");
        dec(nl_[i]);
        out("=");
        hex(stv());
        if (ok()) {
            out(":");
            dec(res);
            if (nl_[i] == 16) {
                out(":");
                put_hexfull(sig2, res);
            }
        }
    }
    fill(sig2, 128, 0xFF);
    ULONG res = PAT_U32;
    G(pEnc(k, sig2, 128, 0, 0, 0, sig1, 256, &res, PAD_NONE));
    kst("above-n");
    nl();
    line("rsaenc", "flags0", 0, 0);
    n = xcrypt(0, k, m, 128, 0, 256, 0);
    if (n != PAT_U32)
        kh("out", GOUT, n);
    nl();
    // PKCS#1 v1.5 encryption: at most k - 11 = 117 bytes.
    static const ULONG pl[] = {0, 1, 117, 118};
    for (unsigned i = 0; i < N(pl); i++) {
        line("rsaenc", "pkcs1", 0, 0);
        kd("len", pl[i]);
        n = xcrypt(0, k, pattern, pl[i], 0, 256, PAD_PKCS1);
        if (n != PAT_U32) {
            memcpy(sig1, GOUT, n);
            kh("out", sig1, n);
            ULONG d = xcrypt(1, k, sig1, n, 0, 256, PAD_PKCS1);
            kyn("roundtrip", d == pl[i] && bytes_eq(GOUT, pattern, pl[i]));
        }
        nl();
    }
    line("rsaenc", "pkcs1-sizes", 0, 0);
    xcrypt(0, k, pattern, 16, 0, -1, PAD_PKCS1);
    {
        ULONG r1 = PAT_U32;
        G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 256, &r1, PAD_PKCS1));
        if (ok()) {
            ULONG r2 = PAT_U32;
            G(pDec(k, sig1, r1, 0, 0, 0, 0, 0, &r2, PAD_PKCS1));
            kst("dec-query");
            kcb("dec-query-res", r2);
            r2 = PAT_U32;
            G(pDec(k, sig1, r1, 0, 0, 0, sig2, 15, &r2, PAD_PKCS1));
            kst("dec-short");
            kcb("dec-short-res", r2);
            r2 = PAT_U32;
            G(pDec(k, sig1, r1 - 1, 0, 0, 0, sig2, 256, &r2, PAD_PKCS1));
            kst("dec-ct-short");
        }
    }
    // A value that is not a PKCS#1 encryption block.
    memcpy(m, pattern + 3, 128);
    m[0] = 0;
    res = PAT_U32;
    G(pEnc(k, m, 128, 0, 0, 0, sig1, 256, &res, PAD_NONE));
    if (ok()) {
        ULONG r2 = PAT_U32;
        G(pDec(k, sig1, res, 0, 0, 0, sig2, 256, &r2, PAD_PKCS1));
        kst("dec-bad-block");
        kcb("dec-bad-block-res", r2);
        r2 = PAT_U32;
        oa.pszAlgId = L"SHA256";
        oa.pbLabel = 0;
        oa.cbLabel = 0;
        G(pDec(k, sig1, res, &oa, 0, 0, sig2, 256, &r2, PAD_OAEP));
        kst("dec-bad-oaep");
    }
    nl();
    // OAEP: hash identifiers and labels (k - 2hLen - 2: 62 for SHA256).
    static const struct {
        const char *t;
        const WCHAR *alg;
        const char *label;
        ULONG cblabel;
        ULONG len;
    } oc[] = {{"sha1", L"SHA1", 0, 0, 16},          {"sha256", L"SHA256", 0, 0, 16},
              {"sha256-label", L"SHA256", "label", 5, 16}, {"sha256-max", L"SHA256", 0, 0, 62},
              {"sha256-over", L"SHA256", 0, 0, 63}, {"sha512", L"SHA512", 0, 0, 16},
              {"sha384", L"SHA384", 0, 0, 16},      {"md5", L"MD5", 0, 0, 16},
              {"null-alg", 0, 0, 0, 16},            {"null-label-len5", L"SHA256", 0, 5, 16},
              {"label-len0", L"SHA256", "label", 0, 16}, {"sha3-256", L"SHA3-256", 0, 0, 16}};
    for (unsigned i = 0; i < N(oc); i++) {
        oa.pszAlgId = oc[i].alg;
        oa.pbLabel = (UCHAR *)oc[i].label;
        oa.cbLabel = oc[i].cblabel;
        line("rsaenc", "oaep", 0, oc[i].t);
        n = xcrypt(0, k, pattern, oc[i].len, &oa, 256, PAD_OAEP);
        if (n != PAT_U32) {
            memcpy(sig1, GOUT, n);
            kh("out", sig1, n);
            ULONG d = xcrypt(1, k, sig1, n, &oa, 256, PAD_OAEP);
            kyn("roundtrip", d == oc[i].len && bytes_eq(GOUT, pattern, oc[i].len));
            if (oc[i].label) {
                oa.cbLabel = 4;
                ULONG r2 = PAT_U32;
                G(pDec(k, sig1, n, &oa, 0, 0, sig2, 256, &r2, PAD_OAEP));
                kst("dec-other-label");
            }
            n = xcrypt(0, k, pattern, oc[i].len, &oa, 256, PAD_OAEP);
            kyn("again-same", n != PAT_U32 && bytes_eq(GOUT, sig1, n));
        }
        nl();
    }
    line("rsaenc", "args", 0, 0);
    res = PAT_U32;
    G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 256, &res, PAD_OAEP));
    kst("oaep-null-pad");
    G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 256, &res, PAD_PKCS1 | PAD_OAEP));
    kst("pkcs1-oaep");
    G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 256, &res, PAD_PSS));
    kst("pss");
    G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 256, &res, 0x80000000u | PAD_PKCS1));
    kst("pkcs1-high");
    G(pEnc(k, pattern, 16, 0, ivbuf_(), 16, sig1, 256, &res, PAD_PKCS1));
    kst("with-iv");
    G(pEnc(k, 0, 16, 0, 0, 0, sig1, 256, &res, PAD_PKCS1));
    kst("null-input");
    G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 256, 0, PAD_PKCS1));
    kst("null-res");
    // In place (raw).
    memcpy(sig2, m, 128);
    res = PAT_U32;
    G(pEnc(k, sig2, 128, 0, 0, 0, sig2, 128, &res, PAD_NONE));
    kst("in-place");
    if (ok()) {
        G(pEnc(k, m, 128, 0, 0, 0, sig1, 128, &res, PAD_NONE));
        kyn("in-place-same", ok() && bytes_eq(sig1, sig2, 128));
    }
    BH pub = fxpub(FX_RSA1024, RSAPUBLIC);
    if (pub) {
        res = PAT_U32;
        G(pEnc(pub, pattern, 16, 0, 0, 0, sig1, 256, &res, PAD_PKCS1));
        kst("public-encrypt");
        if (ok()) {
            ULONG r2 = PAT_U32;
            G(pDec(pub, sig1, res, 0, 0, 0, sig2, 256, &r2, PAD_PKCS1));
            kst("public-decrypt");
            r2 = PAT_U32;
            G(pDec(k, sig1, res, 0, 0, 0, sig2, 256, &r2, PAD_PKCS1));
            kst("private-decrypt");
        }
        pDestroyKey(pub);
    }
    nl();
    // 512-bit raw and PKCS#1 outputs.
    BH k5 = fxkey(FX_RSA512);
    if (k5) {
        memcpy(m, pattern, 64);
        m[0] = 0;
        line("rsaenc", "rsa512", 0, "none");
        n = xcrypt(0, k5, m, 64, 0, 128, PAD_NONE);
        if (n != PAT_U32)
            kh("out", GOUT, n);
        nl();
    }
}

// ------------------------------------------------------------ agree

static unsigned char raw1[1024], raw2[1024];

/// The TRUNCATE (raw) derivation of secret `s` into `o`: its length or PAT_U32.
static ULONG rawsecret(BH s, unsigned char *o, ULONG cap) {
    ULONG r = PAT_U32;
    G(pDerive(s, L"TRUNCATE", 0, o, cap, &r, 0));
    return ok() ? r : PAT_U32;
}

static void agree_pair(const char *t, int a, int b) {
    BH ka = fxkey(a), kb = fxkey(b);
    line("agree", t, 0, 0);
    if (!ka || !kb) {
        out(" missing-fixture\n");
        return;
    }
    BH s1 = PAT_PTR, s2 = PAT_PTR;
    G(pAgree(ka, kb, &s1, 0));
    kst("ab");
    kptr("secret", s1);
    G(pAgree(kb, ka, &s2, 0));
    kst("ba");
    if (s1 != PAT_PTR && s2 != PAT_PTR) {
        ULONG r = PAT_U32;
        G(pDerive(s1, L"TRUNCATE", 0, 0, 0, &r, 0));
        kst("raw-query");
        kcb("raw-len", r);
        ULONG n1 = rawsecret(s1, raw1, sizeof raw1);
        ULONG n2 = rawsecret(s2, raw2, sizeof raw2);
        kyn("same", n1 == n2 && n1 != PAT_U32 && bytes_eq(raw1, raw2, n1));
        if (n1 != PAT_U32)
            kh("raw", raw1, n1);
    }
    if (s1 != PAT_PTR)
        pDestroySecret(s1);
    if (s2 != PAT_PTR)
        pDestroySecret(s2);
    nl();
}

static void fam_agree(void) {
    if (!need("agree", pAgree && pDerive && pDestroySecret))
        return;
    agree_pair("p256", FX_ECDH256, FX_ECDH256B);
    agree_pair("p384", FX_ECDH384, FX_ECDH384B);
    agree_pair("p521", FX_ECDH521, FX_ECDH521B);
    agree_pair("secP256k1", FX_ECDH_K1, FX_ECDH_K1B);
    agree_pair("brainpoolP256r1", FX_ECDH_BP256, FX_ECDH_BP256B);
    agree_pair("curve25519", FX_ECDH_X25519, FX_ECDH_X25519B);
    agree_pair("nistP192", FX_ECDH_P192, FX_ECDH_P192B);
    agree_pair("dh", FX_DH, FX_DHB);

    BH a = fxkey(FX_ECDH256), b = fxkey(FX_ECDH256B);
    if (!a || !b)
        return;
    BH s = PAT_PTR;
    line("agree", "mismatch", 0, 0);
    G(pAgree(a, fxkey(FX_ECDH384), &s, 0));
    kst("p256-p384");
    G(pAgree(a, fxkey(FX_ECDSA256), &s, 0));
    kst("ecdh-ecdsa-pub");
    G(pAgree(fxkey(FX_ECDSA256), b, &s, 0));
    kst("ecdsa-priv");
    G(pAgree(a, fxkey(FX_ECDH_K1), &s, 0));
    kst("p256-secP256k1");
    G(pAgree(a, fxkey(FX_DH), &s, 0));
    kst("ecdh-dh");
    G(pAgree(fxkey(FX_RSA1024), b, &s, 0));
    kst("rsa-priv");
    BH pa = fxpub(FX_ECDH256, ECCPUBLIC);
    BH pb = fxpub(FX_ECDH256B, ECCPUBLIC);
    s = PAT_PTR;
    G(pAgree(pa, pb, &s, 0));
    kst("public-priv");
    if (s != PAT_PTR)
        pDestroySecret(s);
    s = PAT_PTR;
    G(pAgree(a, pb, &s, 0));
    kst("public-peer");
    if (s != PAT_PTR) {
        ULONG n = rawsecret(s, raw2, sizeof raw2);
        BH s2 = PAT_PTR;
        G(pAgree(a, b, &s2, 0));
        ULONG n2 = s2 != PAT_PTR ? rawsecret(s2, raw1, sizeof raw1) : PAT_U32;
        kyn("public-peer-same", n == n2 && n != PAT_U32 && bytes_eq(raw1, raw2, n));
        if (s2 != PAT_PTR)
            pDestroySecret(s2);
        pDestroySecret(s);
    }
    s = PAT_PTR;
    G(pAgree(a, a, &s, 0));
    kst("self");
    if (s != PAT_PTR)
        pDestroySecret(s);
    // DH keys of different groups.
    BH d2 = PAT_PTR;
    BH dh = galg(L"DH", 0);
    BH dsa2 = fxkey(FX_DSA2048);
    if (dsa2 && dh) {
        ULONG n = xexp(dsa2, DSAPUBLIC, eb2, sizeof eb2);  // V2: header 32, seed, q, p, g
        if (n != PAT_U32) {
            ULONG cbk = u32at(eb2 + 4), cs_ = u32at(eb2 + 16), cg = u32at(eb2 + 20);
            unsigned po = 28 + cs_ + cg;
            put32(mb, 12 + 2 * cbk);
            put32(mb + 4, 0x4d504844);
            put32(mb + 8, cbk);
            memcpy(mb + 12, eb2 + po, cbk);
            memcpy(mb + 12 + cbk, eb2 + po + cbk, cbk);
            G(pGenKP(dh, &d2, 8 * cbk, 0));
            if (ok() && d2 != PAT_PTR) {
                G(pSet(d2, L"DHParameters", mb, 12 + 2 * cbk, 0));
                G(pFin(d2, 0));
                kst("dh2048-fin");
                s = PAT_PTR;
                G(pAgree(fxkey(FX_DH), d2, &s, 0));
                kst("dh-groups");
                if (s != PAT_PTR)
                    pDestroySecret(s);
                pDestroyKey(d2);
            }
        }
    }
    nl();
    line("agree", "args", 0, 0);
    s = PAT_PTR;
    G(pAgree(a, b, 0, 0));
    kst("null-out");
    G(pAgree(0, b, &s, 0));
    kst("null-priv");
    G(pAgree(a, 0, &s, 0));
    kst("null-pub");
    G(pAgree(a, galg(L"ECDH_P256", 0), &s, 0));
    kst("alg-as-pub");
    s = PAT_PTR;
    G(pAgree(a, b, &s, 1));
    kst("flags1");
    if (s != PAT_PTR)
        pDestroySecret(s);
    s = PAT_PTR;
    G(pAgree(a, b, &s, 0x80000000u));
    kst("flags80000000");
    if (s != PAT_PTR)
        pDestroySecret(s);
    nl();
    // The secret outlives both keys.
    ULONG ea = xexp(a, ECCPRIVATE, eb, sizeof eb);
    ULONG eb_ = xexp(b, ECCPUBLIC, eb2, sizeof eb2);
    line("agree", "lifetime", 0, 0);
    if (ea != PAT_U32 && eb_ != PAT_U32) {
        BH ca = ximp(galg(L"ECDH_P256", 0), ECCPRIVATE, eb, ea, 0);
        BH cb = ximp(galg(L"ECDH_P256", 0), ECCPUBLIC, eb2, eb_, 0);
        s = PAT_PTR;
        G(pAgree(ca, cb, &s, 0));
        kst("agree");
        if (s != PAT_PTR) {
            G(pDestroyKey(ca));
            kst("destroy-priv");
            G(pDestroyKey(cb));
            kst("destroy-pub");
            ULONG n = rawsecret(s, raw1, sizeof raw1);
            kst("derive-after");
            BH s2 = PAT_PTR;
            G(pAgree(a, b, &s2, 0));
            ULONG n2 = s2 != PAT_PTR ? rawsecret(s2, raw2, sizeof raw2) : PAT_U32;
            kyn("same", n == n2 && n != PAT_U32 && bytes_eq(raw1, raw2, n));
            if (s2 != PAT_PTR)
                pDestroySecret(s2);
            G(pDestroySecret(s));
            kst("destroy-secret");
        }
    }
    nl();
    // The secret handle elsewhere.
    s = PAT_PTR;
    G(pAgree(a, b, &s, 0));
    line("agree", "secret-handle", 0, 0);
    if (s != PAT_PTR) {
        kprop("AlgorithmName", s, L"AlgorithmName");
        kprop("KeyLength", s, L"KeyLength");
        kprop("ObjectLength", s, L"ObjectLength");
        static unsigned char pv[8];
        ULONG cb = PAT_U32;
        G(pGet(s, L"ProviderHandle", pv, 8, &cb, 0));
        kst("ProviderHandle");
        G(pSet(s, L"KeyLength", pattern, 4, 0));
        kst("set");
        ULONG r = PAT_U32;
        G(pExport(s, 0, ECCPUBLIC, eb, sizeof eb, &r, 0));
        kst("export");
        G(pEnc(s, pattern, 16, 0, 0, 0, eb, 256, &r, 0));
        kst("encrypt");
        G(pSign(s, 0, pattern, 32, eb, 256, &r, 0));
        kst("sign");
        BH d = PAT_PTR;
        G(pDup(s, &d, 0, 0, 0));
        kst("duplicate");
        G(pAgree(s, b, &d, 0));
        kst("as-priv");
        G(pDestroyKey(s));
        kst("destroykey");
        G(pDestroySecret(s));
        kst("destroysecret");
    }
    G(pDestroySecret(0));
    kst("destroysecret-null");
    G(pDestroySecret(a));
    kst("destroysecret-key");
    G(pDestroySecret(galg(L"ECDH_P256", 0)));
    kst("destroysecret-alg");
    nl();
}

// ------------------------------------------------------------ derive

static BB_ bufs[12];
static BBD_ desc;

static void pclear(void) {
    desc.ulVersion = 0;
    desc.cBuffers = 0;
    desc.pBuffers = bufs;
}

static void padd(ULONG type, const void *p, ULONG cb) {
    bufs[desc.cBuffers].BufferType = type;
    bufs[desc.cBuffers].pvBuffer = (void *)p;
    bufs[desc.cBuffers].cbBuffer = cb;
    desc.cBuffers++;
}

static void paddw(ULONG type, const WCHAR *w) {
    padd(type, w, wbytes(w));
}

/// One BCryptDeriveKey: " st= res= [out=]" (cbout < 0: a NULL output; nop:
/// no parameter list).
static void xderive(BH s, const WCHAR *kdf, int nop, long cbout, ULONG fl) {
    gprep();
    ULONG res = PAT_U32;
    G(pDerive(s, kdf, nop ? 0 : &desc, cbout < 0 ? 0 : GOUT, cbout < 0 ? 0 : (ULONG)cbout, &res, fl));
    kst("st");
    kcb("res", res);
    if (cbout >= 0) {
        kguard((ULONG)cbout);
        if (ok() && res != PAT_U32 && res <= (ULONG)cbout)
            kh("out", GOUT, res);
    }
}

static void fam_derive(void) {
    if (!need("derive", pAgree && pDerive && pDestroySecret))
        return;
    BH a = fxkey(FX_ECDH256), b = fxkey(FX_ECDH256B);
    if (!a || !b)
        return;
    BH s = PAT_PTR;
    G(pAgree(a, b, &s, 0));
    if (!ok() || s == PAT_PTR)
        return;
    ULONG rn = rawsecret(s, raw1, sizeof raw1);
    line("derive", "secret", 0, 0);
    kh("raw", raw1, rn == PAT_U32 ? 0 : rn);
    nl();
    // Each KDF name with no parameter list.
    static const WCHAR *kdfs[] = {L"HASH",     L"HMAC",   L"TLS_PRF", L"SP800_56A_CONCAT", L"TRUNCATE", L"HKDF",
                                  L"hash",     L"XYZ",    L"SHA256",  L"CAPI_KDF",         L"PBKDF2",   L"SP800_108_CTR_HMAC",
                                  L"TLS1_2_KDF", L""};
    for (unsigned i = 0; i < N(kdfs); i++) {
        line("derive", "noparams", kdfs[i], 0);
        xderive(s, kdfs[i], 1, -1, 0);
        xderive(s, kdfs[i], 1, 64, 0);
        nl();
    }
    line("derive", "noparams", 0, "null-kdf");
    xderive(s, 0, 1, 64, 0);
    nl();
    line("derive", "noparams", 0, "empty-list");
    pclear();
    xderive(s, L"HASH", 0, 64, 0);
    nl();

    // HASH with a hash algorithm, prepends and appends.
    static const WCHAR *hashes[] = {L"SHA1", L"SHA256", L"SHA384", L"SHA512", L"MD5", L"MD4", L"MD2", L"SHA3-256",
                                    L"AES", L"XYZ"};
    for (unsigned i = 0; i < N(hashes); i++) {
        pclear();
        paddw(KDF_HASH_ALGORITHM, hashes[i]);
        line("derive", "hash", hashes[i], 0);
        xderive(s, L"HASH", 0, 64, 0);
        nl();
    }
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    padd(KDF_SECRET_PREPEND, "AB", 2);
    padd(KDF_SECRET_APPEND, "CD", 2);
    padd(KDF_SECRET_PREPEND, "EF", 2);
    padd(KDF_SECRET_APPEND, "GH", 2);
    line("derive", "hash", 0, "prepend-append");
    xderive(s, L"HASH", 0, 64, 0);
    nl();
    line("derive", "hash", 0, "lengths");
    static const long hl[] = {0, 1, 16, 31, 32, 33};
    for (unsigned i = 0; i < N(hl); i++) {
        out(" len");
        dec(hl[i]);
        out(":");
        xderive(s, L"HASH", 0, hl[i], 0);
    }
    nl();
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    line("derive", "hash", 0, "flags");
    xderive(s, L"HASH", 0, 32, KDF_USE_SECRET_AS_HMAC_KEY_FLAG);
    xderive(s, L"HASH", 0, 32, 2);
    nl();

    // HMAC.
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    padd(KDF_HMAC_KEY, "key", 3);
    line("derive", "hmac", 0, "key");
    xderive(s, L"HMAC", 0, 64, 0);
    nl();
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    line("derive", "hmac", 0, "secret-as-key");
    xderive(s, L"HMAC", 0, 64, KDF_USE_SECRET_AS_HMAC_KEY_FLAG);
    nl();
    line("derive", "hmac", 0, "no-key");
    xderive(s, L"HMAC", 0, 64, 0);
    nl();
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    padd(KDF_HMAC_KEY, "key", 3);
    line("derive", "hmac", 0, "key-and-flag");
    xderive(s, L"HMAC", 0, 64, KDF_USE_SECRET_AS_HMAC_KEY_FLAG);
    nl();
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA512");
    padd(KDF_HMAC_KEY, "key", 3);
    padd(KDF_SECRET_PREPEND, "AB", 2);
    padd(KDF_SECRET_APPEND, "CD", 2);
    line("derive", "hmac", 0, "sha512-prepend-append");
    xderive(s, L"HMAC", 0, 64, 0);
    nl();

    // TLS_PRF (BCRYPT_KDF_TLS_PRF): label, 64-byte seed, protocol.
    static const struct {
        const char *t;
        ULONG proto;
        const WCHAR *hash;
        ULONG seed;
        long out;
    } tl[] = {{"default", 0, 0, 64, 48},        {"tls10", 0x0301, 0, 64, 48},     {"tls11", 0x0302, 0, 64, 48},
              {"tls12-sha256", 0x0303, L"SHA256", 64, 48}, {"tls12-sha384", 0x0303, L"SHA384", 64, 48},
              {"tls12-nohash", 0x0303, 0, 64, 48}, {"seed32", 0x0303, L"SHA256", 32, 48}, {"out100", 0x0303, L"SHA256", 64, 100},
              {"ssl3", 0x0300, 0, 64, 48},          {"ssl2", 0x0002, 0, 64, 48},          {"dtls10", 0xfeff, 0, 64, 48},   {"dtls12", 0xfefd, L"SHA256", 64, 48}};
    static ULONG proto;
    for (unsigned i = 0; i < N(tl); i++) {
        pclear();
        padd(KDF_TLS_PRF_LABEL, "master secret", 13);
        padd(KDF_TLS_PRF_SEED, pattern, tl[i].seed);
        if (tl[i].proto) {
            proto = tl[i].proto;
            padd(KDF_TLS_PRF_PROTOCOL, &proto, 4);
        }
        if (tl[i].hash)
            paddw(KDF_HASH_ALGORITHM, tl[i].hash);
        line("derive", "tlsprf", 0, tl[i].t);
        xderive(s, L"TLS_PRF", 0, tl[i].out, 0);
        nl();
    }
    pclear();
    padd(KDF_TLS_PRF_SEED, pattern, 64);
    line("derive", "tlsprf", 0, "no-label");
    xderive(s, L"TLS_PRF", 0, 48, 0);
    nl();

    // SP800_56A_CONCAT.
    static const struct {
        const char *t;
        int skip;  // which of AlgorithmID, PartyU, PartyV to leave out (1-3), 0 none
        int extra;
        const WCHAR *hash;
        long out;
    } sc[] = {{"all", 0, 0, L"SHA256", 32},   {"extra", 0, 1, L"SHA256", 48},   {"no-algid", 1, 0, L"SHA256", 32},
              {"no-partyu", 2, 0, L"SHA256", 32}, {"no-partyv", 3, 0, L"SHA256", 32}, {"no-hash", 0, 0, 0, 32},
              {"sha512-100", 0, 0, L"SHA512", 100}, {"sha1-16", 0, 0, L"SHA1", 16}};
    for (unsigned i = 0; i < N(sc); i++) {
        pclear();
        if (sc[i].hash)
            paddw(KDF_HASH_ALGORITHM, sc[i].hash);
        if (sc[i].skip != 1)
            padd(KDF_ALGORITHMID, "\x01\x02", 2);
        if (sc[i].skip != 2)
            padd(KDF_PARTYUINFO, "UUU", 3);
        if (sc[i].skip != 3)
            padd(KDF_PARTYVINFO, "VVVV", 4);
        if (sc[i].extra) {
            padd(KDF_SUPPPUBINFO, "pub", 3);
            padd(KDF_SUPPPRIVINFO, "priv", 4);
        }
        line("derive", "concat", 0, sc[i].t);
        xderive(s, L"SP800_56A_CONCAT", 0, sc[i].out, 0);
        nl();
    }

    // TRUNCATE: lengths and parameters.
    line("derive", "truncate", 0, "lengths");
    static const long tr[] = {0, 1, 16, 31, 32, 33, 64};
    for (unsigned i = 0; i < N(tr); i++) {
        out(" len");
        dec(tr[i]);
        out(":");
        xderive(s, L"TRUNCATE", 1, tr[i], 0);
    }
    nl();
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    line("derive", "truncate", 0, "with-hash");
    xderive(s, L"TRUNCATE", 0, 32, 0);
    nl();
    static ULONG kbits;
    kbits = 128;
    pclear();
    padd(KDF_KEYBITLENGTH, &kbits, 4);
    line("derive", "truncate", 0, "keybitlength");
    xderive(s, L"TRUNCATE", 0, 32, 0);
    nl();

    // HKDF.
    static const struct {
        const char *t;
        const WCHAR *hash;
        int salt, info;
        long out;
    } hk[] = {{"sha256", L"SHA256", 0, 0, 42},     {"sha256-salt-info", L"SHA256", 1, 1, 42}, {"no-hash", 0, 0, 1, 42},
              {"sha512", L"SHA512", 1, 1, 64},     {"max", L"SHA256", 0, 1, 8160},         {"over-max", L"SHA256", 0, 1, 8161},
              {"sha1", L"SHA1", 0, 1, 20},         {"md5", L"MD5", 0, 1, 16}};
    for (unsigned i = 0; i < N(hk); i++) {
        pclear();
        if (hk[i].hash)
            paddw(KDF_HASH_ALGORITHM, hk[i].hash);
        if (hk[i].salt)
            padd(KDF_HKDF_SALT, "salt", 4);
        if (hk[i].info)
            padd(KDF_HKDF_INFO, "info", 4);
        line("derive", "hkdf", 0, hk[i].t);
        if (hk[i].out > 4096) {
            gprep();
            ULONG res = PAT_U32;
            G(pDerive(s, L"HKDF", &desc, mb, (ULONG)hk[i].out, &res, 0));
            kst("st");
            kcb("res", res);
            if (ok())
                kx("fnv", fnv(mb, res));
        } else
            xderive(s, L"HKDF", 0, hk[i].out, 0);
        nl();
    }

    // HKDF as Learn documents it for BCryptDeriveKey: the hash and the
    // salt (extract) or the PRK set on the secret handle, which finalizes
    // it, then KDF_HKDF_INFO at derivation.
    static const struct {
        const char *t;
        const WCHAR *hash;
        int how;  // 0 salt-and-finalize, 1 prk-and-finalize, 2 nothing finalized
    } hs[] = {{"salt-sha256", L"SHA256", 0}, {"salt-sha384", L"SHA384", 0}, {"prk-sha256", L"SHA256", 1},
              {"unfinalized", L"SHA256", 2}, {"no-hash-salt", 0, 0}};
    for (unsigned i = 0; i < N(hs); i++) {
        BH h = PAT_PTR;
        G(pAgree(a, b, &h, 0));
        line("derive", "hkdf-secret", 0, hs[i].t);
        if (!ok() || h == PAT_PTR) {
            kst("agree");
            nl();
            continue;
        }
        if (hs[i].hash) {
            G(pSet(h, L"HkdfHashAlgorithm", (UCHAR *)hs[i].hash, wbytes(hs[i].hash), 0));
            kst("set-hash");
        }
        if (hs[i].how == 0) {
            G(pSet(h, L"HkdfSaltAndFinalize", (UCHAR *)"salt", 4, 0));
            kst("salt-and-finalize");
        } else if (hs[i].how == 1) {
            G(pSet(h, L"HkdfPrkAndFinalize", pattern, 32, 0));
            kst("prk-and-finalize");
        }
        kprop("hash-read", h, L"HkdfHashAlgorithm");
        pclear();
        padd(KDF_HKDF_INFO, "info", 4);
        out(" info:");
        xderive(h, L"HKDF", 0, 42, 0);
        out(" noinfo:");
        xderive(h, L"HKDF", 1, 42, 0);
        out(" query:");
        xderive(h, L"HKDF", 0, -1, 0);
        out(" truncate-after:");
        xderive(h, L"TRUNCATE", 1, 32, 0);
        out(" hash-after:");
        xderive(h, L"HASH", 1, 20, 0);
        G(pSet(h, L"HkdfSaltAndFinalize", (UCHAR *)"salt", 4, 0));
        kst("finalize-again");
        G(pSet(h, L"HkdfHashAlgorithm", (UCHAR *)L"SHA512", wbytes(L"SHA512"), 0));
        kst("set-hash-after");
        pDestroySecret(h);
        nl();
    }

    // Parameter list shapes.
    line("derive", "list", 0, 0);
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    desc.ulVersion = 1;
    out(" version1:");
    xderive(s, L"HASH", 0, 32, 0);
    desc.ulVersion = 0;
    desc.pBuffers = 0;
    out(" null-buffers:");
    xderive(s, L"HASH", 0, 32, 0);
    pclear();
    padd(0x99, "x", 1);
    out(" unknown-type:");
    xderive(s, L"HASH", 0, 32, 0);
    pclear();
    paddw(KDF_HASH_ALGORITHM, L"SHA256");
    paddw(KDF_HASH_ALGORITHM, L"SHA512");
    out(" two-hashes:");
    xderive(s, L"HASH", 0, 64, 0);
    pclear();
    padd(KDF_HASH_ALGORITHM, L"SHA256", 12);  // no NUL
    out(" hash-no-nul:");
    xderive(s, L"HASH", 0, 32, 0);
    pclear();
    padd(KDF_HASH_ALGORITHM, L"SHA256", 13);  // odd
    out(" hash-odd:");
    xderive(s, L"HASH", 0, 32, 0);
    pclear();
    padd(KDF_SECRET_PREPEND, 0, 4);
    out(" null-buffer-len4:");
    xderive(s, L"HASH", 0, 32, 0);
    pclear();
    padd(KDF_SECRET_PREPEND, 0, 0);
    out(" null-buffer-len0:");
    xderive(s, L"HASH", 0, 32, 0);
    pclear();
    padd(KDF_LABEL, "x", 1);
    out(" label-on-hash:");
    xderive(s, L"HASH", 0, 32, 0);
    nl();
    line("derive", "args", 0, 0);
    ULONG res = PAT_U32;
    G(pDerive(s, L"HASH", 0, raw2, 32, 0, 0));
    kst("null-res");
    G(pDerive(a, L"HASH", 0, raw2, 32, &res, 0));
    kst("key-handle");
    G(pDerive(0, L"HASH", 0, raw2, 32, &res, 0));
    kst("null-secret");
    G(pDerive(galg(L"ECDH_P256", 0), L"HASH", 0, raw2, 32, &res, 0));
    kst("alg-handle");
    nl();
    pDestroySecret(s);
    // A DH secret through the same KDFs (TRUNCATE and HASH).
    BH d1 = fxkey(FX_DH), d2 = fxkey(FX_DHB);
    if (d1 && d2) {
        s = PAT_PTR;
        G(pAgree(d1, d2, &s, 0));
        line("derive", "dh", 0, 0);
        kst("agree");
        if (s != PAT_PTR) {
            ULONG n = rawsecret(s, raw1, sizeof raw1);
            kh("raw", raw1, n == PAT_U32 ? 0 : n);
            pclear();
            paddw(KDF_HASH_ALGORITHM, L"SHA256");
            out(" hash:");
            xderive(s, L"HASH", 0, 32, 0);
            out(" truncate16:");
            xderive(s, L"TRUNCATE", 1, 16, 0);
            pDestroySecret(s);
        }
        nl();
    }
}

// ------------------------------------------------------------ keyops

static void fam_keyops(void) {
    if (!need("keyops", 1))
        return;
    static const int ks[] = {FX_RSA1024, FX_ECDSA256, FX_ECDH256, FX_DSA1024, FX_DH, FX_MLDSA44, FX_MLKEM768};
    BH aes = open_alg(L"AES");
    static const unsigned char kb[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
    BH sk = 0;
    G(pGenKey(aes, &sk, 0, 0, (UCHAR *)kb, 16, 0));
    for (unsigned i = 0; i < N(ks); i++) {
        BH k = fxkey(ks[i]);
        if (!k)
            continue;
        line("keyops", fx[ks[i]].tag, 0, 0);
        BH d = PAT_PTR;
        G(pDup(k, &d, 0, 0, 0));
        kst("duplicate");
        destroy(d);
        ULONG r = PAT_U32;
        G(pEnc(k, pattern, 16, 0, 0, 0, eb, 512, &r, 0));
        kst("encrypt");
        r = PAT_U32;
        G(pDec(k, pattern, 16, 0, 0, 0, eb, 512, &r, 0));
        kst("decrypt");
        r = PAT_U32;
        G(pExport(k, sk, L"Rfc3565KeyWrapBlob", eb, sizeof eb, &r, 0));
        kst("export-wrap");
        r = PAT_U32;
        G(pExport(k, sk, fx[ks[i]].blob, eb, sizeof eb, &r, 0));
        kst("export-with-kek");
        r = PAT_U32;
        G(pSign(k, 0, pattern, 32, eb, sizeof eb, &r, 0));
        kst("sign-flags0");
        BH s = PAT_PTR;
        G(pAgree(k, k, &s, 0));
        kst("agree-self");
        if (s != PAT_PTR)
            pDestroySecret(s);
        nl();
    }
    line("keyops", "symmetric", 0, 0);
    if (sk) {
        ULONG r = PAT_U32;
        G(pSign(sk, 0, pattern, 32, eb, sizeof eb, &r, 0));
        kst("aes-sign");
        G(pVerify(sk, 0, pattern, 32, eb, 32, 0));
        kst("aes-verify");
        BH s = PAT_PTR;
        G(pAgree(sk, fxkey(FX_ECDH256), &s, 0));
        kst("aes-agree");
        G(pFin(sk, 0));
        kst("aes-finalize");
        G(pDestroySecret(sk));
        kst("aes-destroysecret");
        r = PAT_U32;
        G(pExport(sk, 0, RSAPUBLIC, eb, sizeof eb, &r, 0));
        kst("aes-export-rsapublic");
    }
    // The symmetric import into an asymmetric handle and the reverse.
    BH rk = fxkey(FX_RSA1024);
    ULONG pn = rk ? xexp(rk, RSAPUBLIC, eb, sizeof eb) : PAT_U32;
    if (pn != PAT_U32) {
        BH y = PAT_PTR;
        G(pImport(galg(L"RSA", 0), 0, RSAPUBLIC, &y, 0, 0, eb, pn, 0));
        kst("importkey-rsa");
        destroy(y);
    }
    static unsigned char kd_[28];
    put32(kd_, 0x4d42444b);
    put32(kd_ + 4, 1);
    put32(kd_ + 8, 16);
    memcpy(kd_ + 12, kb, 16);
    kimp("importkeypair-aes", aes, L"KeyDataBlob", kd_, 28, 0);
    if (pn != PAT_U32)
        kimp("importkeypair-aes-rsablob", aes, RSAPUBLIC, eb, pn, 0);
    BH g = PAT_PTR;
    G(pGenKey(galg(L"ML-KEM", 0), &g, 0, 0, (UCHAR *)kb, 16, 0));
    kst("gensym-mlkem");
    destroy(g);
    destroy(sk);
    nl();
}

// ------------------------------------------------------------ prec

static void fam_prec(void) {
    if (!need("prec", pSign && pVerify && pAgree && pDerive))
        return;
    BH rsa = galg(L"RSA", 0);
    BH k = fxkey(FX_RSA1024);
    BH a = fxkey(FX_ECDH256), b = fxkey(FX_ECDH256B), c = fxkey(FX_ECDH384);
    if (!k || !a || !b)
        return;
    static PKCS1_ p1 = {L"SHA256"};
    static PKCS1_ bad = {L"XYZ"};
    ULONG r = PAT_U32;
    line("prec", "genkeypair", 0, 0);
    G(pGenKP(0, 0, 1024, 0));
    kst("nullalg-nullout");
    G(pGenKP(rsa, 0, 1, 0));
    kst("nullout-badlen");
    BH y = PAT_PTR;
    G(pGenKP(rsa, &y, 1, 1));
    kst("badlen-flags");
    destroy(y);
    G(pGenKP(galg(L"AES", 0), 0, 128, 0));
    kst("aes-nullout");
    G(pFin(0, 1));
    kst("fin-nullkey-flags");
    nl();
    ULONG pn = xexp(k, RSAPUBLIC, eb, sizeof eb);
    if (pn == PAT_U32)
        pn = 0;
    line("prec", "importkeypair", 0, 0);
    G(pImportKP(0, 0, 0, &y, eb, pn, 0));
    kst("nullalg-nulltype");
    G(pImportKP(rsa, 0, 0, 0, eb, pn, 0));
    kst("nulltype-nullout");
    G(pImportKP(rsa, 0, L"XYZ", &y, 0, pn, 0));
    kst("badtype-nullinput");
    memcpy(mb, eb, pn);
    put32(mb, 0);
    G(pImportKP(rsa, 0, RSAPUBLIC, &y, mb, pn, 1));
    kst("badmagic-flags");
    G(pImportKP(rsa, 0, RSAPUBLIC, &y, eb, 8, 1));
    kst("short-flags");
    G(pImportKP(rsa, 0, RSAPUBLIC, 0, 0, 0, 1));
    kst("nullout-nullinput-flags");
    nl();
    line("prec", "sign", 0, 0);
    G(pSign(0, &p1, pattern, 32, sig1, 256, 0, PAD_PKCS1));
    kst("nullkey-nullres");
    G(pSign(k, &p1, pattern, 32, sig1, 256, 0, 0x80));
    kst("nullres-badflags");
    G(pSign(k, &p1, pattern, 32, sig1, 1, &r, 0x80));
    kst("badflags-short");
    G(pSign(k, 0, pattern, 32, sig1, 1, &r, PAD_PKCS1));
    kst("nullpad-short");
    G(pSign(k, &bad, pattern, 32, sig1, 1, &r, PAD_PKCS1));
    kst("badalg-short");
    G(pSign(k, &p1, pattern, 31, sig1, 1, &r, PAD_PKCS1));
    kst("badlen-short");
    G(pSign(fxkey(FX_ECDSA256), 0, pattern, 32, sig1, 1, &r, PAD_PKCS1));
    kst("ecdsa-pkcs1-short");
    nl();
    line("prec", "verify", 0, 0);
    G(pVerify(0, 0, 0, 32, sig1, 128, 0));
    kst("nullkey-nullhash");
    G(pVerify(k, &p1, pattern, 32, sig1, 1, 0x80));
    kst("badflags-badsiglen");
    G(pVerify(k, 0, pattern, 32, sig1, 1, PAD_PKCS1));
    kst("nullpad-badsiglen");
    G(pVerify(k, &p1, 0, 32, sig1, 128, PAD_PKCS1));
    kst("nullhash");
    G(pVerify(k, &p1, pattern, 32, 0, 128, PAD_PKCS1));
    kst("nullsig");
    nl();
    line("prec", "agree", 0, 0);
    G(pAgree(0, b, 0, 0));
    kst("nullpriv-nullout");
    BH s = PAT_PTR;
    G(pAgree(a, c, &s, 1));
    kst("mismatch-flags");
    G(pAgree(a, c, 0, 0));
    kst("mismatch-nullout");
    nl();
    s = PAT_PTR;
    G(pAgree(a, b, &s, 0));
    line("prec", "derive", 0, 0);
    if (s != PAT_PTR) {
        G(pDerive(0, 0, 0, raw1, 32, &r, 0));
        kst("nullsecret-nullkdf");
        G(pDerive(s, L"XYZ", 0, raw1, 32, 0, 0));
        kst("badkdf-nullres");
        G(pDerive(s, L"XYZ", 0, raw1, 32, &r, 2));
        kst("badkdf-flags");
        G(pDerive(s, 0, 0, raw1, 32, 0, 0));
        kst("nullkdf-nullres");
        pDestroySecret(s);
    }
    nl();
    line("prec", "encrypt", 0, 0);
    G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 256, 0, 0x80));
    kst("nullres-badflags");
    G(pEnc(k, pattern, 16, 0, 0, 0, sig1, 1, &r, PAD_OAEP));
    kst("oaep-nullpad-short");
    G(pEnc(k, pattern, 200, 0, 0, 0, sig1, 1, &r, PAD_PKCS1));
    kst("long-short");
    G(pDec(k, pattern, 16, 0, 0, 0, sig1, 256, &r, PAD_PKCS1));
    kst("dec-wrong-length");
    nl();
    line("prec", "export", 0, 0);
    G(pExport(k, 0, L"XYZ", eb, sizeof eb, 0, 1));
    kst("badtype-nullres-flags");
    G(pExport(k, 0, L"XYZ", eb, sizeof eb, &r, 1));
    kst("badtype-flags");
    G(pExport(0, 0, L"XYZ", eb, sizeof eb, &r, 0));
    kst("nullkey-badtype");
    nl();
}

// ------------------------------------------------------------ slowgen

static void fam_slowgen(void) {
    if (!need("slowgen", 1))
        return;
    ULONGLONG t0 = GetTickCount64();
    // DH keys finalized without DHParameters.
    static const ULONG dl[] = {512, 768, 1024, 1536, 2048, 3072, 4096};
    BH dh = open_alg(L"DH");
    for (unsigned i = 0; i < N(dl); i++) {
        line("slowgen", "dh-default", 0, 0);
        kd("bits", dl[i]);
        if (GetTickCount64() - t0 > 40000) {
            out(" skipped-time\n");
            continue;
        }
        BH k = PAT_PTR;
        G(pGenKP(dh, &k, dl[i], 0));
        kst("gen");
        if (ok() && k != PAT_PTR) {
            G(pFin(k, 0));
            kst("fin");
            if (ok()) {
                kprop("params", k, L"DHParameters");
                ULONG n = xexp(k, DHPUBLIC, eb, sizeof eb);
                if (n != PAT_U32)
                    kd("publen", n);
            }
            pDestroyKey(k);
        }
        nl();
    }
    // DSA 3072 from generated parameters.
    line("slowgen", "dsa3072", 0, 0);
    if (GetTickCount64() - t0 > 40000) {
        out(" skipped-time\n");
        return;
    }
    BH dsa = open_alg(L"DSA");
    BH k = PAT_PTR;
    G(pGenKP(dsa, &k, 3072, 0));
    kst("gen");
    if (ok() && k != PAT_PTR) {
        G(pFin(k, 0));
        kst("fin");
        if (ok()) {
            ULONG n = xexp(k, DSAPRIVATE, eb, sizeof eb);
            kst("export");
            if (n != PAT_U32) {
                kd("hash", u32at(eb + 8));
                kd("version", u32at(eb + 12));
                kd("cbseed", u32at(eb + 16));
                kd("cbgroup", u32at(eb + 20));
                kh("blob", eb, n);
            }
        }
        pDestroyKey(k);
    }
    nl();
}

// ------------------------------------------------------------ rsa2

/// RSA points run r1 left open (D624 item 11).
static void fam_rsa2(void) {
    if (!need("rsa2", pSign && pVerify && pEnc && pDec))
        return;
    BH rsa = galg(L"RSA", 0);
    BH k = fxkey(FX_RSA1024);
    if (!k)
        return;
    static PKCS1_ p1 = {L"SHA256"};
    static PSS_ ps = {L"SHA256", 32};
    static OAEP_ oa;
    // Flags 0 with a padding structure: r1 signs (rsasign-args flags0-pad).
    line("rsa2", "flags0", 0, "pkcs1-struct");
    ULONG n = xsign(k, &p1, pattern, 32, 256, 0);
    if (n != PAT_U32) {
        memcpy(sig1, GOUT, n);
        kh("sig", sig1, n);
        kver("verify-flags0", k, &p1, pattern, 32, sig1, n, 0);
        kver("verify-pkcs1", k, &p1, pattern, 32, sig1, n, PAD_PKCS1);
        ULONG n2 = qsign(k, &p1, pattern, 32, sig2, sizeof sig2, 0);
        kyn("again-same", n2 == n && bytes_eq(sig1, sig2, n));
    }
    nl();
    line("rsa2", "flags0", 0, "pss-struct");
    n = xsign(k, &ps, pattern, 32, 256, 0);
    if (n != PAT_U32)
        kh("sig", GOUT, n);
    nl();
    line("rsa2", "flags0", 0, "lengths");
    static const ULONG fl[] = {1, 20, 64, 117, 127, 128, 129};
    for (unsigned i = 0; i < N(fl); i++) {
        ULONG r = PAT_U32;
        G(pSign(k, &p1, pattern, fl[i], sig2, 256, &r, 0));
        out(" ");
        dec(fl[i]);
        out("=");
        hex(stv());
        if (ok() && r <= 256) {
            out(":");
            put_hexfull(sig2, r);
        }
    }
    nl();
    // Hash identifiers r1 did not try with PSS, OAEP and PKCS#1.
    static const struct {
        const WCHAR *alg;
        ULONG len;
    } hs[] = {{L"SHAKE128", 32}, {L"SHAKE256", 64}, {L"MD2", 16}, {L"MD4", 16}, {L"SHA3-384", 48}, {L"SHA3-512", 64}};
    line("rsa2", "hashes", 0, 0);
    for (unsigned i = 0; i < N(hs); i++) {
        char nm[40];
        unsigned j = 0;
        for (const WCHAR *w = hs[i].alg; *w && j < 20; w++)
            nm[j++] = (char)*w;
        ULONG r = PAT_U32;
        ps.pszAlgId = hs[i].alg;
        ps.cbSalt = 8;
        G(pSign(k, &ps, pattern, hs[i].len, sig2, 256, &r, PAD_PSS));
        memcpy(nm + j, "-pss", 5);
        kst(nm);
        p1.pszAlgId = hs[i].alg;
        G(pSign(k, &p1, pattern, hs[i].len, sig2, 256, &r, PAD_PKCS1));
        memcpy(nm + j, "-pkcs1", 7);
        kst(nm);
        if (ok())
            kh("sig", sig2, r);
        oa.pszAlgId = hs[i].alg;
        oa.pbLabel = 0;
        oa.cbLabel = 0;
        G(pEnc(k, pattern, 8, &oa, 0, 0, sig2, 256, &r, PAD_OAEP));
        memcpy(nm + j, "-oaep", 6);
        kst(nm);
    }
    p1.pszAlgId = L"SHA256";
    ps.pszAlgId = L"SHA256";
    ps.cbSalt = 32;
    nl();
    // KeyLength set on a finalized key.
    BH g = PAT_PTR;
    G(pGenKP(rsa, &g, 1024, 0));
    line("rsa2", "keylength-after-finalize", 0, 0);
    if (ok() && g != PAT_PTR) {
        G(pFin(g, 0));
        kst("fin");
        static ULONG v;
        v = 2048;
        G(pSet(g, L"KeyLength", (UCHAR *)&v, 4, 0));
        kst("set-2048");
        kprop("keylength", g, L"KeyLength");
        ULONG en = xexp(g, RSAPUBLIC, eb, sizeof eb);
        if (en != PAT_U32) {
            kd("bitlength", u32at(eb + 4));
            kd("cbmod", u32at(eb + 12));
        }
        v = 5;
        G(pSet(g, L"KeyLength", (UCHAR *)&v, 4, 0));
        kst("set-5");
        G(pSet(g, L"KeyLength", (UCHAR *)&v, 3, 0));
        kst("set-cb3");
        pDestroyKey(g);
    }
    nl();
    // A pending key's KeyLength set to lengths generation refuses.
    g = PAT_PTR;
    G(pGenKP(rsa, &g, 1024, 0));
    line("rsa2", "keylength-pending", 0, 0);
    if (ok() && g != PAT_PTR) {
        static ULONG v;
        v = 513;
        G(pSet(g, L"KeyLength", (UCHAR *)&v, 4, 0));
        kst("set-513");
        v = 384;
        G(pSet(g, L"KeyLength", (UCHAR *)&v, 4, 0));
        kst("set-384");
        G(pSet(g, L"KeyLength", (UCHAR *)&v, 8, 0));
        kst("set-cb8");
        kprop("keylength", g, L"KeyLength");
        pDestroyKey(g);
    }
    nl();
    // Public blobs Windows accepts: BitLength above the modulus, a leading
    // zero byte, an even modulus.
    ULONG pn = xexp(k, RSAPUBLIC, eb, sizeof eb);
    if (pn == PAT_U32)
        return;
    ULONG ce = u32at(eb + 8), cm = u32at(eb + 12);
    memcpy(mb, eb, pn);
    put32(mb + 4, 2048);
    BH y = ximp(rsa, RSAPUBLIC, mb, pn, 0);
    line("rsa2", "bitlength-above", 0, 0);
    kst("import");
    if (y) {
        kprop("keylength", y, L"KeyLength");
        kprop("blocklength", y, L"BlockLength");
        kprop("signaturelength", y, L"SignatureLength");
        ULONG en = xexp(y, RSAPUBLIC, eb2, sizeof eb2);
        if (en != PAT_U32) {
            kd("len", en);
            kd("bitlength", u32at(eb2 + 4));
            kd("cbmod", u32at(eb2 + 12));
        }
        ULONG sn = qsign(k, &p1, pattern, 32, sig1, sizeof sig1, PAD_PKCS1);
        if (sn != PAT_U32)
            kver("verify", y, &p1, pattern, 32, sig1, sn, PAD_PKCS1);
        ULONG r = PAT_U32;
        G(pEnc(y, pattern, 16, 0, 0, 0, sig2, 512, &r, PAD_PKCS1));
        kst("encrypt");
        kcb("encrypt-res", r);
        pDestroyKey(y);
    }
    nl();
    memcpy(mb, eb, 24 + ce);
    put32(mb + 12, cm + 1);
    mb[24 + ce] = 0;
    memcpy(mb + 24 + ce + 1, eb + 24 + ce, cm);
    y = ximp(rsa, RSAPUBLIC, mb, pn + 1, 0);
    line("rsa2", "mod-leading-zero", 0, 0);
    kst("import");
    if (y) {
        kprop("keylength", y, L"KeyLength");
        ULONG en = xexp(y, RSAPUBLIC, eb2, sizeof eb2);
        if (en != PAT_U32) {
            kd("len", en);
            kd("cbmod", u32at(eb2 + 12));
            kyn("same-as-original", en == pn && bytes_eq(eb2, eb, pn));
        }
        pDestroyKey(y);
    }
    nl();
    memcpy(mb, eb, pn);
    mb[24 + ce + cm - 1] ^= 1;
    y = ximp(rsa, RSAPUBLIC, mb, pn, 0);
    line("rsa2", "mod-even", 0, 0);
    kst("import");
    if (y) {
        ULONG r = PAT_U32;
        G(pEnc(y, pattern, 16, 0, 0, 0, sig2, 512, &r, PAD_PKCS1));
        kst("encrypt-pkcs1");
        static unsigned char m1[128];
        memcpy(m1, pattern, 128);
        m1[0] = 0;
        G(pEnc(y, m1, 128, 0, 0, 0, sig2, 512, &r, PAD_NONE));
        kst("encrypt-raw");
        if (ok())
            kh("raw", sig2, r);
        ULONG sn = qsign(k, &p1, pattern, 32, sig1, sizeof sig1, PAD_PKCS1);
        if (sn != PAT_U32)
            kver("verify", y, &p1, pattern, 32, sig1, sn, PAD_PKCS1);
        pDestroyKey(y);
    }
    nl();
    // A private blob with p changed, imported without validation.
    ULONG vn = xexp(k, RSAPRIVATE, eb2, sizeof eb2);
    if (vn != PAT_U32) {
        ULONG cp = u32at(eb2 + 16);
        unsigned po = 24 + ce + cm;
        memcpy(mb, eb2, vn);
        mb[po + cp - 1] ^= 2;
        y = ximp(rsa, RSAPRIVATE, mb, vn, NO_KEY_VALIDATION);
        line("rsa2", "unvalidated-private", 0, 0);
        kst("import");
        if (y) {
            ULONG r = PAT_U32;
            G(pSign(y, &p1, pattern, 32, sig1, 256, &r, PAD_PKCS1));
            kst("sign");
            if (ok())
                kver("verify-original", k, &p1, pattern, 32, sig1, r, PAD_PKCS1);
            ULONG en = xexp(y, RSAPRIVATE, sig2, sizeof sig2);
            kst("export-private");
            if (en != PAT_U32)
                kyn("private-same", en == vn && bytes_eq(sig2, mb, vn));
            en = xexp(y, RSAFULLPRIVATE, sig2, sizeof sig2);
            kst("export-full");
            G(pEnc(y, pattern, 16, 0, 0, 0, sig2, 512, &r, PAD_PKCS1));
            kst("encrypt");
            pDestroyKey(y);
        }
        nl();
    }
}

// ------------------------------------------------------------ ecc2

/// ECC points run r1 left open (D624 item 11).
static void fam_ecc2(void) {
    if (!need("ecc2", pSign && pVerify && pAgree && pDerive))
        return;
    BH k = fxkey(FX_ECDSA256);
    if (!k)
        return;
    ULONG pn = xexp(k, ECCPUBLIC, eb, sizeof eb);
    ULONG vn = xexp(k, ECCPRIVATE, eb2, sizeof eb2);
    if (pn == PAT_U32 || vn == PAT_U32)
        return;
    // ECDSA flags other than 0 and PKCS1, at signing and verification.
    static const ULONG ef[] = {PAD_NONE, PAD_OAEP, PAD_PSS, PAD_PKCS1_OPTIONAL_HASH_OID, 0x40, 0x80, PAD_PKCS1 | PAD_PSS};
    line("ecc2", "ecdsa-flags", 0, 0);
    ULONG n = qsign(k, 0, pattern, 32, sig1, sizeof sig1, 0);
    for (unsigned i = 0; i < N(ef); i++) {
        ULONG r = PAT_U32;
        G(pSign(k, 0, pattern, 32, sig2, 512, &r, ef[i]));
        out(" sign-");
        hex(ef[i]);
        out("=");
        hex(stv());
        if (n != PAT_U32) {
            G(pVerify(k, 0, pattern, 32, sig1, n, ef[i]));
            out(" verify-");
            hex(ef[i]);
            out("=");
            hex(stv());
        }
    }
    nl();
    // A named magic imported into the generic algorithm without a curve.
    BH y = ximp(open_alg(L"ECDSA"), ECCPUBLIC, eb, pn, 0);
    line("ecc2", "named-into-generic", 0, 0);
    kst("import");
    if (y) {
        kprop("curve", y, L"ECCCurveName");
        kprop("keylength", y, L"KeyLength");
        ULONG en = xexp(y, ECCPUBLIC, sig2, sizeof sig2);
        if (en != PAT_U32)
            kx("magic", u32at(sig2));
        pDestroyKey(y);
    }
    nl();
    // A private blob whose point is zero: the point exported afterwards.
    memcpy(mb, eb2, vn);
    fill(mb + 8, 64, 0);
    y = ximp(galg(L"ECDSA_P256", 0), ECCPRIVATE, mb, vn, 0);
    line("ecc2", "q-zero", 0, 0);
    kst("import");
    if (y) {
        ULONG en = xexp(y, ECCPUBLIC, sig2, sizeof sig2);
        kst("export");
        if (en != PAT_U32)
            kyn("point-recomputed", en == pn && bytes_eq(sig2, eb, pn));
        pDestroyKey(y);
    }
    nl();
    // A full private blob of a generic key without a curve, and its
    // curve name.
    BH kg = fxkey(FX_ECDH_K1);
    if (kg) {
        ULONG fn = xexp(kg, ECCFULLPRIVATE, mb, sizeof mb);
        y = fn == PAT_U32 ? 0 : ximp(open_alg(L"ECDH"), ECCFULLPRIVATE, mb, fn, 0);
        line("ecc2", "full-private-no-curve", 0, 0);
        kst("import");
        if (y) {
            kprop("curve", y, L"ECCCurveName");
            kprop("keylength", y, L"KeyLength");
            kprop("params-len", y, L"ECCParameters");
            BH s = PAT_PTR;
            G(pAgree(y, kg, &s, 0));
            kst("agree-with-named");
            if (s != PAT_PTR)
                pDestroySecret(s);
            pDestroyKey(y);
        }
        nl();
    }
    // curve25519: a public blob with Y nonzero; peers of small order.
    BH x = fxkey(FX_ECDH_X25519);
    if (x) {
        ULONG xn = xexp(x, ECCPUBLIC, mb, sizeof mb);
        line("ecc2", "x25519", 0, 0);
        if (xn != PAT_U32 && xn >= 8 + 64) {
            BH xa = galg(L"ECDH", L"curve25519");
            memcpy(sig2, mb, xn);
            sig2[8 + 63] = 1;
            kimp("y-nonzero", xa, ECCPUBLIC, sig2, xn, 0);
            static const unsigned char us[3] = {0, 1, 0xEC};
            static const char *un[3] = {"peer-u0", "peer-u1", "peer-p-minus-1"};
            for (unsigned i = 0; i < 3; i++) {
                memcpy(sig2, mb, 8);
                fill(sig2 + 8, 64, 0);
                if (us[i] == 0xEC) {
                    // p - 1 = 2^255 - 20, little-endian: ec ff .. ff 7f.
                    fill(sig2 + 8, 32, 0xFF);
                    sig2[8] = 0xEC;
                    sig2[8 + 31] = 0x7F;
                } else {
                    sig2[8] = us[i];
                }
                BH p = ximp(xa, ECCPUBLIC, sig2, xn, 0);
                char nm[32];
                unsigned j = 0;
                for (const char *c = un[i]; *c; c++)
                    nm[j++] = *c;
                memcpy(nm + j, "-import", 8);
                kst(nm);
                if (p) {
                    BH s = PAT_PTR;
                    G(pAgree(x, p, &s, 0));
                    memcpy(nm + j, "-agree", 7);
                    kst(nm);
                    if (s != PAT_PTR) {
                        ULONG rn = rawsecret(s, raw1, sizeof raw1);
                        if (rn != PAT_U32)
                            kh("raw", raw1, rn);
                        pDestroySecret(s);
                    }
                    pDestroyKey(p);
                }
            }
        }
        nl();
    }
    // The secret's ProviderHandle: the private key's algorithm handle?
    BH a = fxkey(FX_ECDH256), b = fxkey(FX_ECDH256B);
    if (a && b) {
        BH s = PAT_PTR;
        G(pAgree(a, b, &s, 0));
        line("ecc2", "secret-provider", 0, 0);
        if (s != PAT_PTR) {
            static unsigned char pv[8];
            ULONG cb = PAT_U32;
            G(pGet(s, L"ProviderHandle", pv, 8, &cb, 0));
            kst("st");
            kcb("cb", cb);
            if (ok())
                ks("is", *(BH *)pv == galg(L"ECDH_P256", 0) ? "alg" : "other");
            G(pGet(s, L"ProviderHandle", 0, 0, &cb, 0));
            kst("query");
            kcb("query-cb", cb);
            pDestroySecret(s);
        }
        nl();
    }
}

// ------------------------------------------------------------ derive2

/// A fresh P-256 secret (the derive family's keys), or 0.
static BH fresh_secret(int a, int b) {
    BH ka = fxkey(a), kb = fxkey(b);
    BH s = PAT_PTR;
    if (!ka || !kb)
        return 0;
    G(pAgree(ka, kb, &s, 0));
    return ok() && s != PAT_PTR ? s : 0;
}

/// BCryptDeriveKey cases r1 ran on a secret SP800_56A_CONCAT may have
/// spent (D624 item 8), each on its own secret.
static void fam_derive2(void) {
    if (!need("derive2", pAgree && pDerive && pDestroySecret))
        return;
    BH s;
    // SP800_56A_CONCAT, then other derivations on the same secret.
    s = fresh_secret(FX_ECDH256, FX_ECDH256B);
    line("derive2", "concat-then", 0, 0);
    if (s) {
        pclear();
        paddw(KDF_HASH_ALGORITHM, L"SHA256");
        padd(KDF_ALGORITHMID, "\x01\x02", 2);
        padd(KDF_PARTYUINFO, "UUU", 3);
        padd(KDF_PARTYVINFO, "VVVV", 4);
        out(" concat:");
        xderive(s, L"SP800_56A_CONCAT", 0, 32, 0);
        out(" concat-again:");
        xderive(s, L"SP800_56A_CONCAT", 0, 32, 0);
        out(" truncate:");
        xderive(s, L"TRUNCATE", 1, 32, 0);
        out(" hash:");
        xderive(s, L"HASH", 1, 20, 0);
        pDestroySecret(s);
    }
    nl();
    // SP800_56A_CONCAT cases, each on a fresh secret.
    static const struct {
        const char *t;
        int skip;
        int extra;
        const WCHAR *hash;
        long out;
        int which;  // 0 P-256, 1 P-384, 2 P-521
    } sc[] = {{"no-hash", 0, 0, 0, 32, 0},         {"sha512-32", 0, 0, L"SHA512", 32, 0}, {"sha1-16", 0, 0, L"SHA1", 16, 0},
              {"extra", 0, 1, L"SHA256", 48, 0},   {"no-algid", 1, 0, L"SHA256", 32, 0},  {"no-partyu", 2, 0, L"SHA256", 32, 0},
              {"no-partyv", 3, 0, L"SHA256", 32, 0}, {"query", 0, 0, L"SHA256", -1, 0},   {"out100", 0, 0, L"SHA256", 100, 0},
              {"p384-no-hash", 0, 0, 0, 48, 1},     {"p384-sha256", 0, 0, L"SHA256", 32, 1}, {"p521-no-hash", 0, 0, 0, 64, 2}};
    for (unsigned i = 0; i < N(sc); i++) {
        static const int pa[3] = {FX_ECDH256, FX_ECDH384, FX_ECDH521};
        static const int pb[3] = {FX_ECDH256B, FX_ECDH384B, FX_ECDH521B};
        s = fresh_secret(pa[sc[i].which], pb[sc[i].which]);
        line("derive2", "concat", 0, sc[i].t);
        if (!s) {
            nl();
            continue;
        }
        pclear();
        if (sc[i].hash)
            paddw(KDF_HASH_ALGORITHM, sc[i].hash);
        if (sc[i].skip != 1)
            padd(KDF_ALGORITHMID, "\x01\x02", 2);
        if (sc[i].skip != 2)
            padd(KDF_PARTYUINFO, "UUU", 3);
        if (sc[i].skip != 3)
            padd(KDF_PARTYVINFO, "VVVV", 4);
        if (sc[i].extra) {
            padd(KDF_SUPPPUBINFO, "pub", 3);
            padd(KDF_SUPPPRIVINFO, "priv", 4);
        }
        ULONG rn = rawsecret(s, raw1, sizeof raw1);
        if (rn != PAT_U32 && sc[i].which)
            kh("raw", raw1, rn);
        xderive(s, L"SP800_56A_CONCAT", 0, sc[i].out, 0);
        pDestroySecret(s);
        nl();
    }
    // TRUNCATE: lengths and lists, each on a fresh secret.
    static const long tl[] = {0, 1, 16, 31, 32, 33, 64};
    line("derive2", "truncate", 0, "lengths");
    for (unsigned i = 0; i < N(tl); i++) {
        s = fresh_secret(FX_ECDH256, FX_ECDH256B);
        if (!s)
            continue;
        if (i == 0) {
            ULONG rn = rawsecret(s, raw1, sizeof raw1);
            if (rn != PAT_U32)
                kh("raw", raw1, rn);
        }
        out(" len");
        dec(tl[i]);
        out(":");
        xderive(s, L"TRUNCATE", 1, tl[i], 0);
        pDestroySecret(s);
    }
    nl();
    static ULONG kbits;
    kbits = 128;
    static const struct {
        const char *t;
        int what;
    } tc[] = {{"with-hash", 0}, {"keybitlength", 1}, {"prepend", 2}, {"empty-list", 3}};
    for (unsigned i = 0; i < N(tc); i++) {
        s = fresh_secret(FX_ECDH256, FX_ECDH256B);
        line("derive2", "truncate", 0, tc[i].t);
        if (s) {
            pclear();
            if (tc[i].what == 0)
                paddw(KDF_HASH_ALGORITHM, L"SHA256");
            if (tc[i].what == 1)
                padd(KDF_KEYBITLENGTH, &kbits, 4);
            if (tc[i].what == 2)
                padd(KDF_SECRET_PREPEND, "AB", 2);
            xderive(s, L"TRUNCATE", 0, 32, 0);
            pDestroySecret(s);
        }
        nl();
    }
    // HKDF with list parameters, each on a fresh secret.
    static const struct {
        const char *t;
        const WCHAR *hash;
        int salt, info;
        long out;
    } hk[] = {{"sha256-salt-info", L"SHA256", 1, 1, 42}, {"sha256-info", L"SHA256", 0, 1, 42}, {"sha256", L"SHA256", 0, 0, 42},
              {"info-only", 0, 0, 1, 42},                {"query", L"SHA256", 1, 1, -1}};
    for (unsigned i = 0; i < N(hk); i++) {
        s = fresh_secret(FX_ECDH256, FX_ECDH256B);
        line("derive2", "hkdf", 0, hk[i].t);
        if (s) {
            pclear();
            if (hk[i].hash)
                paddw(KDF_HASH_ALGORITHM, hk[i].hash);
            if (hk[i].salt)
                padd(KDF_HKDF_SALT, "salt", 4);
            if (hk[i].info)
                padd(KDF_HKDF_INFO, "info", 4);
            xderive(s, L"HKDF", 0, hk[i].out, 0);
            pDestroySecret(s);
        }
        nl();
    }
    // Parameter list shapes with HASH, each on a fresh secret.
    static const char *ls[] = {"version1",  "unknown-type", "two-hashes", "hash-no-nul",
                               "hash-odd",  "null-buffer-len0", "label-on-hash", "hmac-flag-on-hash"};
    line("derive2", "list", 0, 0);
    for (unsigned i = 0; i < N(ls); i++) {
        s = fresh_secret(FX_ECDH256, FX_ECDH256B);
        if (!s)
            continue;
        pclear();
        ULONG fl = 0;
        switch (i) {
        case 0:
            paddw(KDF_HASH_ALGORITHM, L"SHA256");
            desc.ulVersion = 1;
            break;
        case 1:
            padd(0x99, "x", 1);
            break;
        case 2:
            paddw(KDF_HASH_ALGORITHM, L"SHA256");
            paddw(KDF_HASH_ALGORITHM, L"SHA512");
            break;
        case 3:
            padd(KDF_HASH_ALGORITHM, L"SHA256", 12);
            break;
        case 4:
            padd(KDF_HASH_ALGORITHM, L"SHA256", 13);
            break;
        case 5:
            padd(KDF_SECRET_PREPEND, 0, 0);
            break;
        case 6:
            padd(KDF_LABEL, "x", 1);
            break;
        case 7:
            paddw(KDF_HASH_ALGORITHM, L"SHA256");
            fl = KDF_USE_SECRET_AS_HMAC_KEY_FLAG;
            break;
        }
        out(" ");
        out(ls[i]);
        out(":");
        xderive(s, L"HASH", 0, 64, fl);
        pDestroySecret(s);
    }
    nl();
    // TLS_PRF outputs other than 48 bytes, an unknown protocol, no seed.
    static const struct {
        const char *t;
        ULONG proto;
        int seed;
        long out;
    } tp[] = {{"out32", 0x0303, 1, 32}, {"out64", 0x0303, 1, 64}, {"tls13", 0x0304, 1, 48}, {"no-seed", 0x0303, 0, 48}};
    static ULONG proto;
    for (unsigned i = 0; i < N(tp); i++) {
        s = fresh_secret(FX_ECDH256, FX_ECDH256B);
        line("derive2", "tlsprf", 0, tp[i].t);
        if (s) {
            pclear();
            padd(KDF_TLS_PRF_LABEL, "master secret", 13);
            if (tp[i].seed)
                padd(KDF_TLS_PRF_SEED, pattern, 64);
            proto = tp[i].proto;
            padd(KDF_TLS_PRF_PROTOCOL, &proto, 4);
            xderive(s, L"TLS_PRF", 0, tp[i].out, 0);
            pDestroySecret(s);
        }
        nl();
    }
}

// ------------------------------------------------------------ pq2

/// ML-DSA's flags and padding structures, and ML-KEM encapsulation with
/// exact buffer sizes (r1: every ML-DSA signature with a structure, and an
/// encapsulation into larger buffers, were refused; D624 item 11).
static void fam_pq2(void) {
    if (!need("pq2", pSign && pVerify))
        return;
    BH k = fxkey(FX_MLDSA44);
    if (k) {
        static PQ_ pq;
        static const ULONG fl[] = {0, PAD_PQDSA, MLDSA_EXTERNAL_MU, PAD_PQDSA | MLDSA_EXTERNAL_MU};
        static const struct {
            const char *t;
            int pad;  // 0 none, 1 empty, 2 ctx7, 3 SHA256 pre-hash
        } pv[] = {{"nopad", 0}, {"empty", 1}, {"ctx7", 2}, {"sha256", 3}};
        static const ULONG lens[] = {0, 7, 32, 64};
        for (unsigned f = 0; f < N(fl); f++) {
            line("pq2", "mldsa44-flags", 0, 0);
            kx("flags", fl[f]);
            for (unsigned p = 0; p < N(pv); p++) {
                pq.pbCtx = pv[p].pad == 2 ? (UCHAR *)"context" : 0;
                pq.cbCtx = pv[p].pad == 2 ? 7 : 0;
                pq.pszPrehashAlgId = pv[p].pad == 3 ? L"SHA256" : 0;
                for (unsigned l = 0; l < N(lens); l++) {
                    ULONG r = PAT_U32;
                    G(pSign(k, pv[p].pad ? &pq : 0, pattern, lens[l], sig1, sizeof sig1, &r, fl[f]));
                    out(" ");
                    out(pv[p].t);
                    out(":");
                    dec(lens[l]);
                    out("=");
                    hex(stv());
                    if (ok()) {
                        out(":");
                        dec(r);
                        G(pVerify(k, pv[p].pad ? &pq : 0, pattern, lens[l], sig1, r, fl[f]));
                        out(":v");
                        hex(stv());
                    }
                }
            }
            nl();
        }
    }
    BH m = fxkey(FX_MLKEM768);
    if (m && pEncaps && pDecaps) {
        line("pq2", "mlkem768-exact", 0, 0);
        ULONG cs = PAT_U32, cc = PAT_U32;
        G(pEncaps(m, 0, 0, &cs, 0, 0, &cc, 0));
        kst("query");
        if (ok() && cs <= sizeof ss1 && cc <= sizeof ct1) {
            ULONG s0 = cs, c0 = cc;
            fill(ss1, sizeof ss1, 0xCC);
            cs = cc = PAT_U32;
            G(pEncaps(m, ss1, s0, &cs, ct1, c0, &cc, 0));
            kst("encaps");
            kcb("secret-res", cs);
            kcb("ct-res", cc);
            if (ok()) {
                kh("secret", ss1, cs);
                khl("ct", ct1, cc);
                ULONG r = PAT_U32;
                G(pDecaps(m, ct1, c0, 0, 0, &r, 0));
                kst("decaps-query");
                kcb("decaps-query-res", r);
                fill(ss2, sizeof ss2, 0xCC);
                r = PAT_U32;
                G(pDecaps(m, ct1, c0, ss2, s0, &r, 0));
                kst("decaps");
                kyn("decaps-same", ok() && r == s0 && bytes_eq(ss1, ss2, s0));
                G(pDecaps(m, ct1, c0, ss2, s0 + 8, &r, 0));
                kst("decaps-larger");
                G(pDecaps(m, ct1, c0, ss2, s0 - 1, &r, 0));
                kst("decaps-short");
                G(pDecaps(m, ct1, c0 - 1, ss2, s0, &r, 0));
                kst("decaps-ct-short");
                ct1[0] ^= 1;
                r = PAT_U32;
                G(pDecaps(m, ct1, c0, ss2, s0, &r, 0));
                kst("decaps-tampered");
                if (ok()) {
                    kyn("tampered-same", bytes_eq(ss1, ss2, s0));
                    kh("tampered-secret", ss2, r);
                }
            }
            cs = cc = PAT_U32;
            G(pEncaps(m, ss1, s0, &cs, ct1, c0 + 1, &cc, 0));
            kst("encaps-ct-larger");
            G(pEncaps(m, ss1, s0 + 1, &cs, ct1, c0, &cc, 0));
            kst("encaps-secret-larger");
        }
        nl();
    }
}


// ------------------------------------------------------------ hazard

static BH hz_;

static void fam_hazard(void) {
    if (!need("hazard", pSign && pAgree && pDerive))
        return;
    BH k = fxkey(FX_RSA1024);
    BH a = fxkey(FX_ECDH256), b = fxkey(FX_ECDH256B);
    static PKCS1_ p1 = {L"SHA256"};
    static PKCS1_ badp = {(const WCHAR *)0x1000};
    ULONG r = PAT_U32;
    line("hazard", "pointers", 0, 0);
    if (k) {
        G(pSign(k, &p1, (UCHAR *)0x1000, 32, sig1, 256, &r, PAD_PKCS1));
        kst("sign-input-unmapped");
        G(pSign(k, (void *)0x1000, pattern, 32, sig1, 256, &r, PAD_PKCS1));
        kst("sign-pad-unmapped");
        G(pSign(k, &badp, pattern, 32, sig1, 256, &r, PAD_PKCS1));
        kst("sign-algid-unmapped");
        G(pSign(k, &p1, pattern, 32, (UCHAR *)0x1000, 256, &r, PAD_PKCS1));
        kst("sign-output-unmapped");
        G(pVerify(k, &p1, pattern, 32, (UCHAR *)0x1000, 128, PAD_PKCS1));
        kst("verify-sig-unmapped");
        G(pImportKP(galg(L"RSA", 0), 0, RSAPUBLIC, &hz_, (UCHAR *)0x1000, 155, 0));
        kst("import-input-unmapped");
    }
    nl();
    if (a && b) {
        BH s = PAT_PTR;
        G(pAgree(a, b, &s, 0));
        line("hazard", "derive", 0, 0);
        if (s != PAT_PTR) {
            pclear();
            padd(KDF_SECRET_PREPEND, (void *)0x1000, 4);
            G(pDerive(s, L"HASH", &desc, raw1, 32, &r, 0));
            kst("param-unmapped");
            G(pDerive(s, L"HASH", (BBD_ *)0x1000, raw1, 32, &r, 0));
            kst("list-unmapped");
            G(pDerive(s, L"HASH", 0, (UCHAR *)0x1000, 32, &r, 0));
            kst("output-unmapped");
            G(pDestroySecret(s));
            kst("destroy");
            G(pDerive(s, L"HASH", 0, raw1, 32, &r, 0));
            kst("after-destroy");
            G(pDestroySecret(s));
            kst("destroy-again");
        }
        nl();
    }
    // A destroyed key.
    BH rsa = galg(L"RSA", 0);
    BH y = PAT_PTR;
    G(pGenKP(rsa, &y, 512, 0));
    line("hazard", "stale-key", 0, 0);
    if (ok() && y != PAT_PTR) {
        G(pFin(y, 0));
        G(pDestroyKey(y));
        kst("destroy");
        G(pSign(y, &p1, pattern, 32, sig1, 256, &r, PAD_PKCS1));
        kst("sign-after");
        G(pFin(y, 0));
        kst("fin-after");
        G(pDestroyKey(y));
        kst("destroy-again");
    }
    G(pSign((BH)((ULONG_PTR)k + 1), &p1, pattern, 32, sig1, 256, &r, PAD_PKCS1));
    kst("sign-misaligned");
    G(pSign((BH)0xe1, &p1, pattern, 32, sig1, 256, &r, PAD_PKCS1));
    kst("sign-pseudo");
    G(pAgree((BH)0x2a1, b, &hz_, 0));
    kst("agree-pseudo");
    nl();
}

void entry(void) {
    out("m9 bcrypt asym probe: start\n");
    for (unsigned i = 0; i < sizeof pattern; i++)
        pattern[i] = (unsigned char)i;
    load_bcrypt();
    static const struct {
        const char *name;
        void (*fn)(void);
    } fams[] = {{"exports", fam_exports}, {"gen", fam_gen},         {"props", fam_props},       {"rsablob", fam_rsablob},
                {"eccblob", fam_eccblob}, {"dhblob", fam_dhblob},   {"dsablob", fam_dsablob},   {"pqblob", fam_pqblob},
                {"kem", fam_kem},         {"rsasign", fam_rsasign}, {"eccsign", fam_eccsign},   {"dsasign", fam_dsasign},
                {"mldsa", fam_mldsa},     {"composite", fam_composite}, {"rsaenc", fam_rsaenc}, {"agree", fam_agree},
                {"derive", fam_derive},   {"keyops", fam_keyops},   {"prec", fam_prec},         {"slowgen", fam_slowgen},
                {"rsa2", fam_rsa2},       {"ecc2", fam_ecc2},       {"derive2", fam_derive2},   {"pq2", fam_pq2},
                {"hazard", fam_hazard}};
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
    out("m9 bcrypt asym probe: done\n");
    ExitProcess(0);
}
