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
// encapsulation with exact sizes), pq3 (added in Task 38 slice 2b: the
// Composite-ML-DSA and Composite-ML-KEM keys' blobs in full, Composite-ML-KEM
// encapsulation with exact sizes, and NIST ACVP vectors through ML-DSA-44
// BCryptVerifySignature and ML-KEM-768 BCryptDecapsulate), case1 (added in
// Task 38 slice 3b for the lines the m9_bcrypt_asym case's native run r1
// failed: PSS verification with salts past the bound, the ECC blobs of the
// curves whose order is a byte longer than the field, and the x of DH keys
// on RFC 7919's groups) and hazard (last:
// stale handles and unmapped memory; it may end the process, so "done" may
// be missing).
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
        // The PSS signature in full (r3: how SHAKE serves as PSS's hash and
        // mask generator, D625 item 3).
        if (ok() && hs[i].alg[0] == L'S' && hs[i].alg[1] == L'H' && hs[i].alg[2] == L'A' && hs[i].alg[3] == L'K')
            kh("pss-sig", sig2, r);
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
        if (ok() && hs[i].alg[0] == L'S' && hs[i].alg[1] == L'H' && hs[i].alg[2] == L'A' && hs[i].alg[3] == L'K')
            kh("oaep-ct", sig2, r);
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
            static const unsigned char us[5] = {0, 1, 0xEC, 0xE0, 0x5F};
            static const char *un[5] = {"peer-u0", "peer-u1", "peer-p-minus-1",
                                        "peer-order8-a", "peer-order8-b"};
            // The two u of order 8 (r3; r2 printed the first three).
            static const unsigned char o8[2][32] = {
                {0xe0, 0xeb, 0x7a, 0x7c, 0x3b, 0x41, 0xb8, 0xae, 0x16, 0x56, 0xe3,
                 0xfa, 0xf1, 0x9f, 0xc4, 0x6a, 0xda, 0x09, 0x8d, 0xeb, 0x9c, 0x32,
                 0xb1, 0xfd, 0x86, 0x62, 0x05, 0x16, 0x5f, 0x49, 0xb8, 0x00},
                {0x5f, 0x9c, 0x95, 0xbc, 0xa3, 0x50, 0x8c, 0x24, 0xb1, 0xd0, 0xb1,
                 0x55, 0x9c, 0x83, 0xef, 0x5b, 0x04, 0x44, 0x5c, 0xc4, 0x58, 0x1c,
                 0x8e, 0x86, 0xd8, 0x22, 0x4e, 0xdd, 0xd0, 0x9f, 0x11, 0x57},
            };
            for (unsigned i = 0; i < 5; i++) {
                memcpy(sig2, mb, 8);
                fill(sig2 + 8, 64, 0);
                if (us[i] == 0xEC) {
                    // p - 1 = 2^255 - 20, little-endian: ec ff .. ff 7f.
                    fill(sig2 + 8, 32, 0xFF);
                    sig2[8] = 0xEC;
                    sig2[8 + 31] = 0x7F;
                } else if (i >= 3) {
                    memcpy(sig2 + 8, o8[i - 3], 32);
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


// ------------------------------------------------------------ pq3

// Task 38 slice 2b, for the run after r2: the composite keys' blobs in full
// (r1 printed their lengths only), Composite-ML-KEM encapsulation with exact
// sizes, and published FIPS 203/204 vectors through BCryptVerifySignature
// and BCryptDecapsulate (NIST ACVP; no run has shown an ML-DSA verification
// succeed, as Windows signs nothing with ML-DSA on 26100).

// Generated by target/m9/task-38/s2b/acvp/scripts/acvp-to-c.py from usnistgov/ACVP-Server
// commit 975de31eb83d87039ec88934fdc47d8c312b892d (ML-DSA-sigVer-FIPS204,
// ML-KEM-encapDecap-FIPS203 internalProjection.json). Never edit by hand.
// ML-DSA-44 sigVer tgId 1 tcId 3: testPassed=true (valid signature and message - signature should verify successfully).
static const char acvp_pure_ok_pk[] =
    "1d938c3aaa3f2cd63947b7361d2a62d79dabc581c1dca3a1a738199a611bba8e194446c19916794235d1d04c8a89ffc9"
    "f23460838435a86129a644b89e545db1cd5db73a247d5e1e2b4e5b21369e719d6c7714565ff3491d5f5fcb33dfbfee76"
    "69859011367d08ae4a1368128293a43afbe6626a3d8c2a827e1ad2825cc0ffcea3d53b98bbd060a85a7373f54647d458"
    "1e1747cb3957b623a6e708f6321e824518c4922bdc452c492c8cbce6d103e3c360b321868e1413531a23b9c0936524ce"
    "bd5e214ad618a1564efa750cc8162e33a9618a1109b4dd4042cd4e62b3a914d16701c72816c6481f872f0f1bf1052c33"
    "d0f49bef64be9a1f81cd5bd4c83d40e971240b06344993b059bae6b32db8bc25e1dd09b3cfd13fd3babfb2c79232ec5a"
    "91a8796b9ba052059fb73463133838e1042474aaedcaec8e3247e7b73a7819232aaf15ae4deb965c8441e83d850b6033"
    "ede18ed1619ccc5032b311595b9ac2c082961783a5d656ead0de3ca30632533b202ca131d4e1d3588141d924ce9e13ad"
    "1591452995f3392111d4468945643920652a600f876b1ab99f80975f0766429c9e8ae8ca5251ff7c8344a5266209002b"
    "d5de565416cf72232dcee6356d90d4a210bc9315d68fb5dc0430ddcff802ae7e535ffccba237fe3e5648c4ea2acc405e"
    "2ccc21b7e67b0254ef64e11ec660e9bbb98c4c26e14d931b13858f75eb256cd356629db94b55458a593ca4d40e22130d"
    "dde9bcf5f163e1b5269da79b7a5063c592c9b32227b4a65b4b1ba3630488a66bb4837a0dd235334f3f64ad68c6a4a167"
    "5f7b6efe00dc628909ff038dc46f78e775765d18b4153e70d5d1f431db9365fb268411f06389ed3ff28fa1c8ae378d08"
    "7797bf3be16615a4e8b2f6da6737c26480e80df086a7795c66cae299c038708c8e631a46576fe547fae165b28614284d"
    "b60bc846f9ab7716f5eacab6ea75590a5b1fe98936e1fa2a79579c98c5ead6605176b230333f9a6887554ceabcfb1281"
    "6aef0ade1612a55a0a49d56c17fd25dc7f323f4e02eaa26271511061c0051833984b59ccd8256f8bb847c6cc45175909"
    "370a2f7d486f645af84e1113af885cfd5468968dcbf18679a79e5ec19bca7816a20a607c71299739958a88bd865a87da"
    "aa56d5308dda90332ca02a6212888fe0fe9fd4c6f0a04fc034f2a572b2246f2443d29fbf29205b9084cdf4d46ec1cc90"
    "f0dc1cc2fcd4e0a9fed01045aaaec20e823ceca7b57b866bdbb925513853b49e27ca6ddedb5921188c3d6b016b8ea028"
    "5efdc72f5c8820c91b38b4cfc431f7971076eceb5eb466a009e6cd609f30ec7f8c943f999e31619a9a9560ae5f718591"
    "e7a68b6ff2994fd7f25e5f55a5720be65721b50466f16ca32533bd5e3d9d483ce028d39f9f3c8a367236e5a2ca9d8f88"
    "96f9c43c93be556c906ca845608fbc78d5263c0ac3220897607f6826c6580c07fdb2e145d76f8411b36335a1696a63ef"
    "3ae9a379f59deeda339de17aed3aad4fa8e6023bf4dc16b137a84dd9721a7dc19465a156253daa86379986e56d35f655"
    "5d7f1cac6f20be6519b7875f77716046471b53785fd2d33d6100bd435f8b99e6df04e2edfb4b71ca153c712e784543cb"
    "43f254bddaef057a1be7b7dc3398645f0a145af311cc01c318a1446efd9d08fdecb8a32c9bbf2e1ed47d1a208af4c3f1"
    "af566e928a51447d98cc516373586d70c6ad7545ac3728195c39b0998aaeb1d45221b0b0cfb59e2d48763a2f15d829de"
    "b6674beeeb30db722581dd172843db6f041c58038724d2bd80b5a843513451c0aea85a8e5d31902ecde0c529fefb5f64"
    "2bb5022988702bbc5a8e788244307901";
static const char acvp_pure_ok_msg[] =
    "21eb3e08c231b8ddba6f2aad1422061f9da55ba0d8c5bc17aef24d2f64eb82c192b5c4c0eeb9356679609fa5f2988fce"
    "735613830ed88ee5ab2dc1f797323d59151c46a3f17975b128697867aa674570e9e461a24497ded859b539646b5dcff1"
    "c74a0d370979b3d5f8581becb1e79be5922c54662305a422544f1ca44f6d094355294e464cd79d3e4b85a7e9ba322876"
    "5a89d275a1251b16905a0ea7b7ff5b9f41d51fd95df66e64a2f68c3f1b357c62f6d4a4aa0d4b197503ac3cbb3c3f34d8"
    "c5c21e37951f4aff33e0c0bb9a1fc2cd154be6ecd72062600db4f9a7f5a14462b1265edd0292adddc07bca6fac272afd"
    "54315d81a2e6fe24a020c943fd0b7afe4f6de2c41c16ff72cc89d2d6440281d7f8f6b370a094d093eb7bf401047a6792"
    "520f722dff22f407a2fd15727aea9f9422cebd649ecc0ec29ae1e7101da16fe1fc4cc0e497a4a6b55b513dae566b75d2"
    "8b11a3745b63df12f40ad1a5d84f58dfac6cddefbd2ba6c54319c77ddf02cc6c86bf6076811b4eda3c7d0f3e69e9cf23"
    "ce1cb023d7fc92eb882490aa3d1b8f03483b8ea77227fc5c8fb5eb50162eead3c305996f0514a81567d29d7d78de8f27"
    "cd266d54bc9228678cb6377f11fabe25a10988cc435d29b58f4b3a9b8f8813c735fd4ad5548cdc4cd2dccc2fca3761a2"
    "6e2d068ca6c52518fbc1e099dffa4459e502b7739c2c53a8952f92697524776fe51a95d3e1f9caed71e702a834717b64"
    "45425341a746bc0401e78570b296fffd6a140b5b5e8a9b39435fb95930548f1a9f44007522e184f075f45d7d320d4d2a"
    "4133fcc48c1aa845b876232b3631f85f65b77effc1403066d8977607cf53af678bf08b29b3f5d11d44c1b652485c87eb"
    "fb2dd1e275d81acc5cb0b95e38ed076ec86b88be1df48d379af3d8dc0d8d1692f5aef4d7c278d214aea81d402c6b101d"
    "9ec3df5fee7d99f005945a48edc9757af0e6c9490aa632a8ca773bb7e492cbf43bc5a683070778bff7ff7ef4209d8bea"
    "6002d3f7604ce34447e766663c91ef83897be678b4d57cc4dd2a96edeb798f31de7848d3165470213e5b5983cc56ea8d"
    "ec696eb0cf6963a8d5ea4cd06e21a0a06a33bd261fdbedf72bb5e2177e52ae29fb040f8b1afa649b9e67af034c9bd721"
    "73d8d67a80e592fcf489aa3404021085ed986c4642137841ad3d0cb1d8e180d6eae71a8fd89cc2684a529e923b12d8ab"
    "1987e5cc71c1088d67ae16424edd4e931be647dcad2a0dd264de084aa0e0f0c47f5a8e26759cbc31c4c7bae56e264652"
    "9d3f732bd75705a7ae5a692ef3cc5421948569942febd38f121e34b2d2bb2dce0cfb16f5028449e8efbe12482bce50f8"
    "7a8ca19cf5534eb43475b02140f466c0a395fc44c4ceae35215ee87ea00804c23f74a7387cd0630940dbc4b0b96b47d7"
    "3db2503090906d21c41d6d595d8e8ff926698d87cca373f3c58dd432f073528eb7450d2f012a2bccfc74dbefc4299714"
    "0eb4230bfaff1d4ae2515abc5d6a95a00d3182f4a39ead49758786e9ed5545204a319c86135fc03a3ab1ceae74a15483"
    "5ec9450949e146aa3b376bbb3957fbb000ce5eb1edf36a523bcbd6e948e980e143bf41e90645efa9e38a7a7db1fb0510"
    "9a1798f48298439fb34b4f388b2935b5b41db63e6896c798c3e04930931d9d8a0361137e9e35fef9feaa7fcddeb28a2d"
    "bb0e9b4f850972ad95372a8191424a32192deb1557f0c34f6d3c48da445ccfee62db73dd50b7b8ef766a6e62856b3647"
    "85c32aaea1ec092eebeb073ef8e8180399afedc889cff643dc8c01601eaf3b747a41c35c60699e4fa4fcad46fb947b77"
    "ca8c12c0e0b18848208a173f3bad2a993202d27460e390ac70cd79121817cef4cc3c0d49486d774db5243ff0150e1c1d"
    "0ec55ec98847b3d8d55b2d57fe3d6d5f7b2d4e58cb395e90cc5bbb14bb66079e25774f857749221a94d882a6fd43a870"
    "38fa561dad42955e4ad513aa6248b158022a9ba7aea55ad14bfb9a6098a865df061d5c6cbe09c9c01ffe2bd11b6d152e"
    "391b4f6223ae8e956715267603b45c75a62e187877eb74518dbe553c3bc2e672719e15f51e0c0e1e95d357335b567f75"
    "3a669401df87cc4f106e6e31cc2469bf4882cc832997dc3b30f7ff433a85c0fcf02261a4822ff43e213f8cfb473e1595"
    "1792b81c526f979c0b1630d3c6ee8e9d69b670e2ba8051009e1ff3c133e75260cbc531c8222ab260051b25d42f925e14"
    "00c0e3999fe05b495ada4605d09db730eb606624028f5d4c500fc315caacdbe425c35eea183dc131ea345780770270c8"
    "30ef800b7783d75fabfbd76012457db25abe084065e8206c6bdea7daee08482770d65b485f36a22d04c4d338a92c0f91"
    "0e4688bf2ae09f8c37e0411ab1db247e34818d22d78cf9e37d33210574584cadf858b613867ca9fef832d4591a206025"
    "c94790f6da08eac45a0f3cd4de97be0c395c3b1101eec5c577682bc25153f3b907009d32658609346ab7014c41216624"
    "f426ad0dda6725667af67ce33c557c5b5b7df545bcb333e66a157927543fbbf44b6817cdaf4f37fc4559e6986c7349e4"
    "de568bfc15b28c0cf45c5d11646bc0608ee95786395bb1e77a0bf748bf2743c727de9214a049dda3ee50296136b1073d"
    "a1a6c0b03b71c2716b2c46f3557a5d1dbd94c36ca962064e9992f7fbcc1c13c0fe4dc31c45015beb4a3b76a7987735e6"
    "4cf57d4a72068b65c205b1975c0cace1d3de6a8b61a9133bde357234c7c9544a29540879fee69f69d925c6583c3a20bc"
    "703e70ecc15f3a556e7c311170658a895deed17dc91c2044cb2ceb9cff81b81047e2995253b138fbd1d2951e2a6a96c5"
    "c1c5daf54b679f0990c39efa5b0c27049b5c7c062a4b4f37e31de46926b107692746a82686536cc3e9c39ea2e91c18b6"
    "3bbcd032d4be0b69ec6049b72b89cd2e66871673c263c06b8e50c435b53b982cd40ff2f3e06ef13eba6a8947bffb14ae"
    "f953dd8248edc52eafb0a0c5fcc5d476a808b33f37c68243095f618891701b2f16c1fb8ab14035874e29ba62b1fb9d1b"
    "f21bb8db2b2a6ff5de8fc27e7514586a1252c09ae1c79160e3de69a7bc60d2ccddd69ce9db2e82d75bdd5142a01966b8"
    "d176c384c77bf18f049309ad01cad22fd26397dbcd29e1d6d78815d25795f3ed8c6b728e90a52f75b16a12bc04595f71"
    "afa8d89406f22443055329f7f1a3fa174f0e07613c82d8aaf79ecef26ce62a017f077651ac42fb94cdae11684f271480"
    "5c7fa22f5bdf7826fa85d70286f1f116bc791f05235796f23d6241b4a8d230cea055e45dfde77a9f0c9aa8433539f70e"
    "62b93b80f6b5d540dca016d57e85c0a2c80c3b7d0053d0f8fa15baf99773925338c0396975f9dbdcd3e4b1cddf74b4c7"
    "9340b6c78c2fce9b23b179d191a8258e6df54a334c54e37ed3c8adcfeff3a973e64ca1bd01004983f386bd5978aea480"
    "b3a1c188e89a1435fdb7c7d6b3c122e10af1803529d9302f7e";
static const char acvp_pure_ok_ctx[] =
    "c27db459f8c7249f69bafdf49730518b46202a00f7a1a6ebfb7f8736180143";
static const char acvp_pure_ok_sig[] =
    "cbe0b99c1cb024e7cdef6f9bc24a59909f19ac9bf97e6d14f2742301ab2eebdce84acec4a931ed65fa53169e458e8de2"
    "d8ad79af67999e4664280ba4382803cce3ccfbd73e83dc51925976816ddceba5aa9d473f15bc4dd60b8426bb2f39a7a8"
    "82000e4ce3e93944c90ed4f7285a1d0dfd3f0b836100ae3c898d0d3c7b81df35f8478e8b99cfacfa2331ba4c585b1539"
    "0f6356e6d6d9c4df59edd48fec1df44ae3339e8e9d612767c0745a0dab33b05960a4aa603b385a168f0a9b4c000e6ed2"
    "a19b781ffc4bb496cc178accc839d946a383e29843a809c50229da420db1649995b5e59d914e618ce2d92b8809607ef7"
    "2bf85462dc08ed3bc6b0069f0dd0a4cd09b0ea475b7e743903985c1c07c7c6c1802846280b9cc397c7e5a4d57d611aad"
    "40e3e67c589434e76e994596b346ae422ad9282e12d5448b5ee734bcd478e86ba493f0f112c8ae2dcbba3d1bd4a8447c"
    "6c8031218080377e50b21f2a896440ac7f2ac321a32e6420843f3f0c9a6f443b881d155785fbc9f3b4b3fb60d4f88dc7"
    "d646376885a82a84698b3627c0cddf8e6af22c7d88682ac2d5a7ebbab8604578021e7eb12a7bf70fe096408fa315b7d0"
    "740a82668259562f8691663530f2c08c6657d781cea6d7db71f3fae4c1a11ef8e0fd1a0584fd0859f2b2f1c298ff3b41"
    "54ce1683cef47ba04067473ebe500aa90a18f4f2f98fcd5512f37b890ccb05e4f7a58dcebc948aa36ec7bb81598a23c3"
    "d23c018b896c33e68fd9a32fd41b476b0320da824a4e6fbabbe7fd7fde262db4f7f209eead00b2e23175d77d5cf566a5"
    "87a6054be3798c82aece1c82b912684a457f5629374a8e1ec172a551a35f474ae8a1d22b64754362668d73972f8264ec"
    "7f047da08b47a89583342cfb3d927d92a6e679b71860755d92650e2fcd09a9ae4bc3e8f97986410b0c5628ef0307fd11"
    "da21d8ebe9d7f3fb6e0bb617012bf837c8e0aaa434369c7281cfde9e06bea1cc97fe3ef16c3f0c392165ee8771911b90"
    "01e783db9a1bcf5a0c1ec43235c5f4be7b39f1cff6203956f563667c779c5f285558e61994f81096ea3e57d9ab9fcb05"
    "526074e8d604564fcb3ed0c29cc1fa09c9aff31e2426470821c77a6bf109611bc3cbe50d8e3a27015eb7f4ce93716a5e"
    "8981c793daebe24794ae228fe49b4d7e6cb9c403a2787f4aeb8e08c5d678b563ab8eab46097862bc95511eb8c687a761"
    "6b7c4e722f5f10d1c40461a3f1d15a0e87ccbd28d253f02a8231013b8d8496f9dabb181955f536efc8ce6b5ef4617d42"
    "4d57a9deeac9f095a8f2e35590da85c1969a6a28d7cd533f7a9bbe1ff856f62adadd4fe1b32a59f21e6829bec8629bac"
    "be66156714a3ab706edc96ad89fd8383f9a7568c521dd9ad0562a8afee104c74a20fdc167b6ba8d4aa472fa87ecaf5bf"
    "6802e776259007123bdef76c8c64bbd0452cafa06eb9292907e42ca8ef8f2840dbbfa81609f0d5b60ea7e09b1a80a7c1"
    "f06278bcf16bb93933b22f0a5d65f44c398718236467b4ce494c7a47c80d25e23fe0bb45776ce6afa4570e4ad2e07b4c"
    "72d74d9bc82c0c5ad9730ff28f98b6d118f9981972d50a172743fec87e68fb47afb04be729fc60ce1b6a344429364e66"
    "53f6cf4e64dcd93c8b60a94cc1c983e7a0d7870d817c18808fb5f74228d6ed48ad12d61d955836f38257d207fc884dfb"
    "e4b3b738ed5485960bdd89e2c21a5e6b789228faa05bb2fc66958f65eb485780bc4a30064e1c4aea1e2394cfcf1e52eb"
    "dde1afc11e3b9934a32cd318b3fbfb629d672a2254dc389ebacb2fb8d4d272300a1ba6eb6d8af147761564e6ec76cf38"
    "930e169013af2c406f39bf2890c935b55145cad62bcd3cfad60ccdb5dc1f74ee2254b265ff294f01714c851640f710bf"
    "c6cc49b51fdc80d75dc56ef767f9ebac5e07d7dee0b913919d97834b033089ee0ab78188c04d7939c7cbf8d61b569dc0"
    "03e76cb8266e750ef6b474070fa0376c3d458f554221412304fa24931cabb9030a81fcab8165d6f2fd6ac230060a1d6f"
    "5e32096bc0e9e55c9f65bdcf92a55fa4b780837190387c800e306e8f711cca0ef2fae92446d9f1d2f75d44b2cba90222"
    "17c5441fef3e5a1d3877cb9fb8630e9d0139baa083a8b4aa20ccb42e8c491b88bc530dc7b47928d2583c339754fb8707"
    "8a7ed105f8f6183c3f932b816a936f38a3fc9cee033d466ee38e8007b757dd7fb27e45cdbc263b751ee739e067b72808"
    "e808fca8e0da57fd763d1e07f7f291264e72e83d288c6a2c09051bbb534ab31bad3d553b02bc7e4a04875f24a246291b"
    "2bb396178d60ae29ff055e7623eb98215b5f20a5a658ab47897a4e62fef72e96ba6af441d75fd264d1878b0e462b2a0d"
    "0e9c0c393af1bac1e3927496895c5d87db25b6cd5e36dba389dad39787892cca6f12855e2838335485224df28274159e"
    "ddb76e4de5c91abc9efb8d2de930a86936e112a778b9920585a93fed4a498f1c8d1b02d9e363e6725fb5396d483cad99"
    "545a716d2858d89460a32268fad190251fd41e92df8f5cfb436ddf89a7b472815b3e5d7c9c222a778e4a47094ead032b"
    "78eac923dfb6c247740cd72930c2b813d8510422a2ea8cedb0425b4c64a4478be3bf0d4cff0a477a1ecc9d8f072bc3b6"
    "9b20aae6cb571be845931dcb45463adb5888720b16c09418e1009bb4fdd8309d65446a6ec26bacd4bf3df40d3cfdf4f2"
    "aeab5cf295da6ce0c1791743709e6526c5186d928e8533d9d51de481032c1f39df9b4a8068eb00baac02a62acfa9be8f"
    "87f27aeadd8af231d464a5dc706ea17eec83030ad200eb9e56b13fd132da3e365fc820c52a9bf2c0f304921ab95f5b8c"
    "e6baa99f95e6f108aeab7b8ba2ef1d02d935b2de9f28977fa8621eb048fe7351ca3714f95b75fa7ff05579a6d6f2e649"
    "2592c768d13ce78c3862b15c73f5325361f18f36f0e6e586360ae566be7c276e48b97f535fd4d0bf2b4a76d2949c4c99"
    "7d36fe6dc9677007df0146e2985db232f5ff66fbd49d775f40ff1aaf38281b8117a7208ebcd7a3b6a1edc12679039e58"
    "4d085e7d547db9df462bbe993c6001091196da44f48b88c5967b162af427a3aa3ebca567077940060bac12b043d788d8"
    "d313a1d8fbe09a5cceb2b5371a213684dee0197e4a8f8439970035dd30215739a54162112632563cd7ca8152c46837b3"
    "0f9c6243d48610b0a4d42ffe2e376a93503fc01b71412f0a9be7d64ca865395075d687db0f44c404a3ca64bdb557eaaa"
    "1bf5ac1fee3f133f99a45bef6b418404f9af6265584aa330f467ef0ddef8b4130e1120222f4b50575c688b9ca1b0d0d8"
    "eefe05082729343d4d53878e929c9ea3aeb0c2c61a222c40474d5a62647779848d8eaaadb1b5c7dae4e7edf3f924262c"
    "323645575861636a6d717b8a94cadbe512243d50";
// ML-DSA-44 sigVer tgId 1 tcId 9: testPassed=false (modified signature - hint).
static const char acvp_pure_bad_pk[] =
    "3dbea11df7cf760d20f25d250da2ed664679bc5f8cfe1ab246d0d975960de3343d1901a67fc48a6fb775594c971ea2a7"
    "9dab578fda41ad235c550974f7428924a7c919c89a2a9cf473fa0327af1dea0b16fb42047bfed3d3aa35f3252aa23de4"
    "18494cca75223ba1c2cd6ba5269b6994ae46b27ad7571562b44124572b0f83f60e43b5a74aebadc054025dff99f4fde4"
    "3bdc0abe7c2f12335e1924b6ddb266c743fc0f8cfd9e499f4882d86bcb69c0fefa6ac9c1ed3e4abeacbfe5d8914eaa04"
    "11d8644ae961d9f631d70e087f1e4f40881dc0ec41ad3ef0943cf4a3f87db9d8a88df6bd942da6c6c0fe60add4483a11"
    "ae60cbaa6c47116ed09bd80a8481252af5f11e9d895a60df50b291e01c84a6abf637e9b65f64c9872f440c838813bbce"
    "d58629113e1eb46efd10106935fca45388f9ac69050f27553b6544ae29fa73aa61500fc30e9106e68f04f839ea4e4f93"
    "e4cb5b224985a2c7a23de148003ca3eccdf5db71569c62c7be554420d93fb84ff18271810a0ed07532c1ca66d63abf40"
    "e5eee7c8e58b31ef590400658ce80947d10f1537d5870a5140f8ef40ee983262a0f313fd8128ff9530f15972b1fd8f91"
    "2ed6c2d9725e2522ce97f3c21524d3d3296b28bcf896a0f48ca4d5376df1e5d4320cb45fa268a100a74773b8aa454c01"
    "a5b10c78aa167851d3ccb9ae91cdc34920dfd78e15a5374f51edb06bd82c3b53f0a41a21ad2330f3e529f748682f30cb"
    "7b4273f16fbb8350f6a2e2e95a2f131b28c0310b28a036460e2dbfedc7ff214277eb4d37bb18b7fb5f8251b7dcb4d474"
    "cdb87d992eb2daa58e358ce04ece6830606524445c44ed73bf755b69709811d91b853efb5acd5b0e9d16b468de365bb1"
    "e3976a38c96c2fd1fd7bf7502434fa23fc068d8beb35c248e1426094163a55156a9d05f1529ebedb607c277b11f633e0"
    "35f715651317cc5542d3007592a4fe5f431bf0f0dac0fd2bd1984d24f0598ea3e51165e76b6198686bca7c7b7b4d1755"
    "8cd2f15e2fc7b433a6e88c284ec957b1be13b3629cfc3d394de91117957b3c84c4c5a913c936d8dcaf308ad4e7e82a95"
    "6f56880634804528fa453a48cfce1316c8610a1a670a6feaad48ea12b8cf5ad64fec8802da3c09b5d48e31c581588c4f"
    "91b1f5f4be1d112c8e1226fb7a37492787006fe667b5a4ab035ad158c517dc05b254a34b22c68e908222d3a9e19d8d16"
    "f1e98ba296ef480aed1eb32c5ecbd0854efffcb041ada5156131aa71dbb90a62a0f9d1597dcfb776484459279c3997c2"
    "668e74d1ca2b13b0a2eaf42a434d9ef7d957ba78c3e7fdc3a3cc640676443d525c0e91a1224833e0b96c1e76c46fae40"
    "33f9d414e71cb15d9af4661644bba735ea57300b7066fd1cd3e206b3047e6406362bf46fe0998d584c2e3fbb0767584e"
    "a9a960b841c906ea6e944d674031d3afc42f6ea4c5fa1fc054ffe445323f2124437eb9d6269ee2ab59da8b315deee7ef"
    "c2e930a77691e6f40f60c0788c90395ff1c2127857e7543b27479c98c3f00bf537222cb95e18e40515a876c1978ba695"
    "60b44ab8fd38e79e9314bfec1a08667f9a2d571dce1caa907beed6228e30d59c140dcb2d1bed6456eb03009beaaaeeb8"
    "1cc4f90c274234f0bc15c1f320ed0ae4a601ee8879062da6742a08ab7912a00dacb75c7d0e63d535b90093b9cbb2e594"
    "69f780b11f025f82d5701a1108fab2fcddbc222d75c5e76148ec001018e21b2ccf7b97998564eb6d65d4eecf3b4b82b4"
    "86dbbb8ca50288ef4c2a79a72b3be694cc25c5270da7535afe1779508e810af4ad616f13fd0bf48c9c99efd02f66f747"
    "d8ea91fa3d078f07f0b9ffb4bb1d695a";
static const char acvp_pure_bad_msg[] =
    "3f";
static const char acvp_pure_bad_ctx[] =
    "89b1280b39e807";
static const char acvp_pure_bad_sig[] =
    "c0162f0ea7a5e7de9282105e964c3502ecdf05d94974f6506393c3dec22b98b264d74ac50bed39e1f75d54c841ca2ef3"
    "ea6978c6e15637e44126242738242f4d7a9b8a06c25bfef0843f030e1ef491b8ccd290b7986280a1cc42db0deb5f5131"
    "c4c0c9eeb63f0812d0854b6bcc5262b256dda0eb84fc41f86061e421533ef980fff16288a49bb72dfbe54c0704cd6083"
    "83612cb542fe68afa73ab646907b775cb9b57f8f8c78e7a54b78d49d76eb83191df9ab74baaea7615007ca3295e7b640"
    "16359dc84de40c1695a62124f1b6b4ec786914da804ae596f67cb5f440e461dee4f6e231172f11dd2081c18c20cfae4b"
    "1daf0bf1e6ea2af2ad718988ef1a057323ce400c3a0250d34ff2c61bf7dc14feed45c00790c3a15d88984049b2bad740"
    "61a04576ea6fb5069e49737d234eb29e2a4bd2b6126446bd077b2faa868d7f6315eb58daa1ce8884241445c42850bd39"
    "ded7d5bc5d53d75cd97a82ffec4589a383d434455e0febfd50d32e43e8d951d5c7cc4a5b409a98179a4570a6305f4405"
    "ea98bce971dee8b3a6b38c16056c7a7c40e2d7dd966cf5d3b02e33e0788c2eab38fb1cf768df93b0e57b0250dffd6331"
    "e0b38c1e5aea88127edda7475c7f7d59b8a27d2d76aa9d59ce364d298b050e6a7677581c36ef2ed78b2b4d29d57f20da"
    "35b4a2ea808cac8b3f7c0c16d0b3418e1a26b81a79d96f3ebedca0c32c7d735885ef6792ae25d044fb8791ae57774bec"
    "3f6463d96e164ab24141597866e7361ab7de730549b92342d3863ad385595424c95ed22c74d9dd81209e1ceae9fe1639"
    "ff2a388175b859eb015c22d382440ab13361b78281b4f763d75db491c02656d269017ae47329e8e0718d1cb71a4f89a0"
    "40d6bf8d8e84e9a98cc48f3b99dedf5546167ba08d9df018b280ff062842f07cd68893c28ce9aaa14e30aeac5a8b42d2"
    "7e13896e0dd5b4914bb13e638ff5d102c5933be7fd581dafd3595ad0939deb336404aaf6644f70794ebaf86b750c0d65"
    "3ce1775a384184197d320ea14433170a6bfa694662e332dd69a8e5070a33506b45cd45bd7f91a0c3707a5393cf6c85ca"
    "f37e00bf1bee7b4d608d390af56b91b54525beb0138fa15b2a01b26669b9767fa34ac8b85c7e0f85058ad30410402ee0"
    "046c12151f7d451dc57ba2b98f61df33b4b4c9f253c54f10f33a5f492956e5311086443d773e9bf35f639df8b234bb2d"
    "1acabf68e57ab5b8acc89108d0143a2883fdcbf23a41a22c9ea852c4412560dc85b737f750e953f65eb7ecac8b67d698"
    "6377fff4b1ed6964b6be1caba2e61d476b31ab6e5f0535320d02167134bb021b8a056da7c19d57e50c1992471caf380d"
    "4835494135bfc7d40f3d3df7017200f1c95ed0bef49b5b4ca8ff9f95315fae690ed0fcfd9071473bf2b93b0584aa3293"
    "62f6e1e75b78a49c11bbdf80609606611c93d3c986ae46cf6cee03cd3814fba42278dd4a843c9cb15f368f26d3370790"
    "d574e10330961e30a7f36daee3e46b64c1312da01b07f0f685c6aea428d2c3b04d569022e2f7eaada590e05828579ab1"
    "887e42f69c3513c6ab8ca594b314fad05a87e8490089a7148ed0c5535bf1d94b842b880114668eb93f06d889edee8333"
    "a12493d209341e0c95a61761cc7601556c376678fb9fc163e1b015b574efc98456aa915d306c0bc5d6b658233f94e815"
    "c09b9ffbfb2d518905ba5f485cd7bf3656a2497b87290b0ff8e6b14f2dc8a89ae34a9e05663735941577a018ca28e1de"
    "70958cba6a98c8fe725a35ac143cef46570c006f207a05b4dbb89806d0f4872603dbcd4ea1df0fc334cff0c131b1a62f"
    "0e1d3b8e61a4e692f47d4f2b4ae352c5dd78fceb9819fdb1d008479ffa50da564f60e24a7f19998191bba627be71b36f"
    "b618f1a659dc4fa14d7dd08a749c5ff16b5c367214ff29c1e09f9c9678c3183d9a0e155ecccfbfa210c259befbf9f2cd"
    "70bb128decd71b1fb7ff79825553007a41138f96043fcd7bbdab24d190cb5f5e8d9c97469375dfba6422d6ca7bfb5298"
    "8b217750f466a7f0a9c223096f14927bd63e95c6832a227828bd7211b0e5dc67a9c204814e895c400410b8cf351c842b"
    "4f0b84c883a6e150881c2e932015ae2fe3fa480384a8b3efdd0552342edac3eed8d23ce75dfa6b9d291377fc616fb2c4"
    "661159de4966c0ac432e9389023d233b229c122113085049d9147e3f7d5978033ae31b91d3bf180791a47ead24e1c9b3"
    "5cf888a971c900a8034ff0e894d83eacda6498dd1a558fd116111565172cb9352d02082870ab0f9cc716fdec28f57d8b"
    "c3f2601018f62571c41c9e009372be6c5adba6c853d73f0acabc3bb53cbb69f99676812ff72d0359aba043130cbffbeb"
    "8ab6637bbb7a0b4665dde0e127655e05c210c51da3a01f1287a021187aad35da21f73ccd73a0083e9da173c9a7836b60"
    "011fff28a1e5cd6db100da5fd263855856b635f0fb4182d0b1015c47a2be8a0ab837fde372f8694b3d93bab4b43f4b15"
    "96d7411fb401569fd0210d9177d9d59c3733caf8c1f066f4422c02435db850062753e0d5d0270b4457e59204c188eef3"
    "9d2bb294bb5493815e353395c2f369d7313b47785d622c1653aeaec9254e6b785bb41df116578bc60ddab1cac873f1b2"
    "9f6f8041532d409bf1ae8b5db1aefede5b11da8a0f7d1d89a7949f03a52e0a45481a696de88ee9593c42d76e469c7b83"
    "fcd9be75eb2eff38d813ba365ff23c97a1614163254c5918b778c7a33d283f32d10d8f20a86b1bdc72f9d06e92292246"
    "4b3dedc787bbf8ecff87ce6cb2ee35ebe4a5ef20fc862e1d0d3eb37ba31f6a71247acce9bf8d228881663640bf3060d6"
    "1080159bb02e6765a1d29a1c69ac4818efa49eee7599ad4101427c4ce798e2eb4fee3a9edb6c57156d3440216ca1d7ba"
    "2cd67a2ab9ed7205ed9ce46ccfc07cacce2d7b80b11e889c2332e507525963af26715a2eeb8e68ccef6a4b473a6f542d"
    "ca3c85bfd3395206b40b97fbd793482b066cb17665024e22e3d3a1323129e1a04991869650acf16e175bda598ba4e345"
    "3f61dfa14b845fd6a78364cebe65fe939448da244a8afe1615fe36d22852dc88c380d89f89ba8b095436eee0e9101e83"
    "57832dace957e8f4080fc829b4e17e152067430fa6f80df7ffed16311c6a5970687813384802a696c7e9cd969ff4862e"
    "a4d75d7bea15a649e7148de37e738a0b200efb874db741866db6ecbcf86efc77041c02005ba51358854eda38899863a0"
    "473079799cbb2441e4dc2a7c3bb6772fbe303fafbc6a2e8f5e9b8cbd8f2e191a080b10262e517892a1bbbfc5c9d6e7f1"
    "0a172b2e6c6e90a2b3b4bfd2dde0e90e16202829344d4e5d64747c879093949ca2afc1eafc0c2a5778868a94a6cddb00"
    "00000000000000000000000000000000101f353e";
// ML-DSA-44 sigVer tgId 2 tcId 27: testPassed=true, pre-hash SHA3-256 (CNG SHA3-256); ph = PH(message).
static const char acvp_pre_pk[] =
    "a67138075934108fc65c1eef9a502edb965b328b19983ca1d9a8437d09ec53cb9106c7ae3dfbf41f0963eb4bea529965"
    "428df25b1663fcfac46dee86b5739fbf932e941c32ac0339d9ba6dcd4a13b70b88f659b6e7a465579bd0db1858c80d89"
    "c3724bbf80833ab74ac5c04704456588a15a7efe2cab77acf02ce1ca10051db9ff1a58976720ae8251a2f0dd484b7ceb"
    "646465f6ca04dee8d557da85e681bc8583231ef54186559b6a8013a97704ecb90c24dab1447f2cc52ed268936605e315"
    "9b78cfe7d73c83a99a7cd408c8e52fdf1a61c0ebb69091ab769a309b77d5b413c926611301786d4d47b8d8fc7e0cc628"
    "32ea36cab50908d5bf1eb9096e44e9df91315120cfefc9c73d2f96f5a91871f6a0d0d1f396768cb0d48961c55942007a"
    "264b1ba4db36d6576c39b2ae9ce9a55421d974e08f4e69df6846f3570f0179dc4e6e40443d9076babfd03a09353e1118"
    "a7f698f05dbf2e609c5b0a9b59cc8cc1db9315d1a0f8d7d0cfdc79896b693cd5dcaddac1600473852a61793a5c6c766f"
    "2e328e771cb4e9d946157c9edc0ffd279f85fe6736174252ef2c2264f14d8831258a6ec9e98511d3d48ca578cd260963"
    "fa9378b6bb9af32b67480b36e2b1f8bf0b526c0bcf207be1ceb76958dd30f925a2e393972cced3e79fd98ff55c20d6a7"
    "f1eb2aa7351f4e9e3e26429d452d38bbcee6a1dfa4c61f9a6e5c1a9b4f5c85b6372044fc781a16b32ee8c874da293f30"
    "1d74b4d925a5331b7d08f5edd91dcda7443cdbf7ff26549c57024b333a66c0bcaf71fb305963aabdc25446e20b4cd207"
    "a471bc777818cd3f4e806ce38b5eee999dbca48f7970f2319b8a85df110431292a8adc2eb588cb1534e4c02fc0486ee8"
    "98a025fc8d26a10ff70fc7809c8d8f6934cd1515336570d6ef9062a7518044008a8148d74e9b05a22ef89cfa5d8ff3fd"
    "3e22edb116a305c48e2013ba2b195412bee39ed481c673328f109404e38b328c58d58d35bf570c497bbff430fbb35870"
    "7aefa5112310a67394032af305462f73ea8ef66589131944204e14d94871b19d551c5f73833832756a8c43d9f5a38d1c"
    "7cfc72ae76dd42f4db0382f0375406fc9b2e3f8bab1bff050d3634bfa8b3f4a0594d5f4477aa87f1d30149b13d7d9bcf"
    "6b23df0c451a501305d70ce1358e5054f1b58766f414af654828adcfdc1e5d4a623cc25dc908ec8e01af9b320cda9ed5"
    "5bf53bc72b1c59c2fe33a909122d9702a246ad2104e4a0103a4abc3e34b67f4e8c04ed0070d68245bfb634f0dad084be"
    "e9c43e3d657b3fd39fac345b14582e4ea5cc3b5324b1a90ee8c127ce0c0525e2e31344dc206791d5ba0e221ca8d368e8"
    "5ac3fc6235ec58669d213804b38914f954fa03670004644fa6228270ecd24aec27793ef992724a12ed71e20554df0b08"
    "efe7a835ac3bc3cb369660ebd02f1eff59b0f10628eb5c3df95975fd07a5f8d23c50accde0258333adde6d93f8566323"
    "c7aa716b2272448af98b0f8dd0aea817f4d77f1671dab082babebfad1d75fb1ac3105cd6cf6a4a7a0bd670deb82a96f9"
    "bcdb9847a86599cea9c50e08ab631f651a02925ad06c3b360575c527ba16375241ee9ec63fd13a984fc2a87bb4e0d6ee"
    "56102b1428a701f02fb7864c638589d1d9d6a2c141595312ea683e997eee8d4e2d0c5d413f275ada1811991b71613640"
    "5056ecf31c751f4ef9d7740c462b13bf4ee1d638ec61d93db002f973e4dd284fe24cf63dc8d91805d301a0abde0e206f"
    "8e1be2056e7bd7ac0f1cc87abeed55dc7673e7cf2139b744167c6cf89ce549a07938b8fd1a59b7712e8a22f519d0bf59"
    "3b29d4dab5b34ac39d6974cb47c70b3b";
static const char acvp_pre_ph[] =
    "caa6442c3efd889b06fa6486a6db05cc912a5923e857591f98bae827dfa147a3";
static const char acvp_pre_ctx[] =
    "2ba3da3d235b585ad60bc67395468b5b66a7b27606b4113d98179149b12b1875dd0c567b224ff80dc6d63c490af60184"
    "d7f05738c89f53821efc8c1c681f301355d16a97cb634bbee07b1559372f392534fa68e13e6d4747a322de6d0dd888dc"
    "2f7479441b357e40d296a60fe7f7a4fd6a9af4f0fb6087ce1585cd4aa31d55868afc51db2ca4bf29ea6341";
static const char acvp_pre_sig[] =
    "6fb0d5751f81e57f2936576ab6a1e0324f42bab39fef8640dcdd3e897749030ab97fa3324e952cfa1c33846cfc090e0d"
    "ae80b2a3ae63339f28440392951085b29ddbd9a6c824e77aa364441f9652ac07dea23ccd7956327af4def6b024a68f86"
    "39e9133b7c9ad7eeead16a6bf7fffc70e011da2d50b38c51d286b55a3075576dffc7a2af0de262a63425ef0fd770174e"
    "0a01a10c71ea0ae63f12f32037f1b53ceadb57aeb939fa23ccdd28aeb4b36609e27585918e43535e0d8738d9733f994d"
    "68f49c121636c3cd9ac541f57e09e68f888bd446c72cac74649ca754890228ef22ddd9c0feacbb740eede32488bbb95f"
    "0cd9146c6c51f26ec4bf4d95d73fe2ea8b81c3b70ef2d53f0bb263d32b74f9d0e437126ffa02088b2514cbc2a3926954"
    "a818282bd4cc4893f4de7a7b6f61cbb84f0dd8ab418d96e20632b4011f6421a507de89aaf65d1ef6ba261839c8a1f1b7"
    "23c91a2e7ec85463c72b7471ece9d454cdffb3b4ac1417d57473fb3e25fe528ac91aa151c9a8ef5a93d9f04faf0fc815"
    "8561e3afb811524effc47c89b888255679bf7d3ef922f608808466bce1481bd3b4ef777a2040963d67fbb7dcea94dda7"
    "0b9408d67c507322f588cade7d417aae63c860260f233ea8f48436acbeb1992e3ef17cf853c230a9f85ff37aa4b7fc16"
    "47208892fff5570514bc55f113b87fb76711dfda56ac902027ebcc9529e9c53e34cc5925cb2a17d4d4f898f92bf0f4d6"
    "59ff046fc443b32eaf8a5a2997ed83410b9d6f32f83fea1828388a90b8bfe714e884af9679d6b4cc333762b48efb455d"
    "24576eb6ddec33c7ca3ed0bad672187173d07e3aaeab5678e030a2b861dbe798723d13414a835bd7242768f9d276c71b"
    "6ca68803602704c6f1b8aeadad130f03dae5e360acc76de8588b469fd4e4ac9ddbe051232eb599b0fe88310542a77ead"
    "b9f8b74607125cd3692c183d29b70c66e26a1fe5024f66292602769dc7d4ef3568e24812a5ee00ce6d68e491b3607c04"
    "2647eb9615b3b806e2e5d8f8bee7ad3bb4c67859fba59aaddb5179a1b8cead806ff501237cb866cd8c9d6dd6289093b7"
    "466187162a790195f91bab99c70f6ae1be66955fad55eb48ed9b09c6b998078a3a21db6a54974f3dc94cd8e0d93c27cb"
    "29ecf5766e7c2309728e2434275557f69164088ab1505e3c3c92b1477574b89d7eb58437dec4fb576a4471545f602a12"
    "626d65b4819fc3928012c6b43438fb7adb96a8d6fde3ec86e35667cbf4032a7a4bd98beb3f774d8d68e0bb8e03e0b1f7"
    "6cd6ee7bd2685d8d9821a77471e6478f60ff98cd17978c2757de41e70cc9e2718d0a983a4acd872f8b98f21d8b8be3be"
    "29d6644d444ba24439435f1f34ef812d57fcb3c0ad6d10b98fe7c188c0babeb696a7525e7349bbbe03a22d4fe9101852"
    "ef27905ad3b7a1bc9856118502fab281fd9a7ad75c3e5fed23b46b5e8337e626f8ac5b179bf14afddebb08951d9c0b11"
    "71a72821f4f7decc6dc2abadab3b5695b425776ffb0d6b1930bd20b451f53320e4ebb2fdb532325485195a2fc6da3150"
    "30224b2a66972d733e12c1455fc807ca3d21b7dadfd531f5bd22e56dce72a44d01e5fc57531cd29a43ebe322fec55c55"
    "53d37c8ca8801b0a0987c1e92c2ac6fddd23ecad84d88ee6e7b35b722fbabd76d47da89ce51c536eccf2f819a04e6b43"
    "912f1278a8d5cd92f1144e3ba28745a660d6195ea99b8909797adb0ddcf6a2fef3970d7787d267f91e4ff03546def733"
    "9d7868d154c273b7a45bda384606ceefb6129b15beb6a9fc1efbba24a20ac15d0560ac3b460489ff76e4ba0bcedd2a90"
    "bde3fd1be95939424765b8c6c7e9e694026958d993d23c3eebaa631dae71e00adb8128f621163bca3f41f791ab5c7871"
    "18926fcba737fd9ae6748fcb3a18b467b2013b8cfb10005778f3f3eeb59f2f0de274a5ff928b443aac6a0907e4c5a4cc"
    "c9bb234bcd9bbb798d7646675f414b9fe86900a25a9c4547d9c05c4feb94d08e240aa9d2105322892d86f645f8d5fc79"
    "d0b960c38a6187b919a66ac434aea19ab974782b303d8c9e83034d7be64860d73ef9e76dbaae6197d0fe16cf6cb841cc"
    "5582d4b73ac3b1d169e9ddb1ea5191cfb4b32b57d0991c989b76727b3442c289c6431760f77a514191a66883310fcc85"
    "11b0088dd635985548ad8a1eeeeaeca0aca01df62d2f6c0cef901f0490bdb92f79ef3971beeead7aa0fc3051555937ef"
    "c8adfc63c1c73227c525e4481c1cc7a0be0ea150adfd7062206aa78f111b9a88258e45d2e2ab91a05a0a0dee3caf3d4e"
    "fcc1b0233e5e949f75d3ee401f9226a45c804e11c1bb61ef824e26d53e81853316da7ab3e2db4a2839022d768173157b"
    "704178d47cd24275a255298e8f0a4a3f3bf394c45faf16a4ec82f475f1f046feb2da9e4cf12ab04cb180631c4131d5eb"
    "47f7292b110bd2a2c80404fd4969b01f22dd1bce763a293cf5ee394b98cb132661fcb25c4a8a96faf5b6b13efa359a3b"
    "caff364d0983cf7807c0ab4878db3c8d3c3599e67a7b04cfb3a09be944cdcd3a3bc41248add928dce26e15d54171d93e"
    "a8e9282f995fc9327a5b49e21ea46109fbfe86380c0fe80d4feec27ba1997479e9ce9251445e897a286a8ae23e48d599"
    "bc8ec9ef22e16b2394ae0d0dc686d7742cd34742b190f6334a382db171b6b21190050c47ad8895d428d307bb6a6e1557"
    "13a52f5410439f4063d920fe98f10ac9086b18ed2c7200991cd03d295d9fd4e7666822b8b27958c631aaaa13482ce708"
    "d676d45f777bf4a17b1e51322d94301cda599e7ae100761e22c7b2311e9c26dc7e48fe7e8ffa6e9e69c9519e9b8209bb"
    "b896dbda89a75b07fac94b3a11363ba0c729cf287a19baa6e2484068dbd6d0e97997f6e30061311d510fd6ae8a4161dd"
    "d1ed01d2746cf3fd76244e4d8dbc9745a5a599848aacea7469713f57ff34bf7cde5ca06ce3f2973eb1332084ded7149d"
    "3c4d5d1c445f75acbb6e8c47cf7014067f1314f109c4ae5b88bb1953fd0025f072c617a08bc6f91e23c93447799b06b8"
    "52f2dff02e60feeea7085c79bbb62bf1cb14f759008c6c33d173c4f9846ce43099b5612d046a337e3648200de2b307af"
    "9c553202779753f97a9d9e51d95ae2ba8f9bc61b163427cbbd2ce605f6823183e151ed01c14b1dcc930a2bb1b9aa7fc7"
    "36bf28f280305c5d7500ccc05c31f6f37c248860b47721fbb537de4f7c9ee3e86277fe4db2878ae0750722ce38053418"
    "c08b016e457cd1fa8483049420f2834eb3914e5d9f31de7a1946cf4ca714bf2f032530344c4e7e8183b0b5cbd1e0f311"
    "20323738585a838ba2a9b4ced7d8dadbf92d494b4e507baeb7b8d6e8fe12243341545d7d898ab0dee6e8f70000000000"
    "000000000000000000000000000000000f212d3b";
#define ACVP_PRE_HASH L"SHA3-256"
// ML-DSA-44 sigVer tgId 7 tcId 91: testPassed=true, external mu.
static const char acvp_mu_pk[] =
    "e1b71cdbe81759a71fb5c07eea2d8747c39c11a3c827c0462129375e1bd28655647223f5ea75ed03344595005e132120"
    "257ff6fc08e5c0523552c17af360bf3196cafb1835b2598c4ec206a48248f678dd819b5229d7003f2df3935ff912acce"
    "d1c0bf5e4c7495245a162516b2a56193569e48e2cd361173814869742f5be497f901903828a4b5cf106424cfbfb6edca"
    "b10c3987157e81fb560ebab8808379da0be272fbfdea639a7fbb3b3ca6ed6e68fc2532774a543a4de2f8a4b7f3af9c9a"
    "2489bb9d31b871ae2975abff7c9a0347295c5b429b59d4bcf129501bed874b0d148143f22b16d391c81a8bcd4c01a210"
    "c955f5aaa094a89caf194a06bad0a19076de270a0ac6e2ad4e8d0e029ff11e712c8f11081f6bdac2589b198360a2dda8"
    "66a8535526481493399dbfdde4c371599ab48cbc889c03b4d238fde70d0d641f68ff2c142cbfeb446b5649aebab05308"
    "5bd85c00f0897af9f6d39e2a7c0e0862c1ee866354a873a0e753f0adb915c1deede3fa8d631596d3a6e03b2d00629a5b"
    "91b33128a4dc9f6f9ce6caa1f7066e9f554be6c44b7b047e6e0d5bcbf34d1e06b659db474cc0075d96319b087ce2294b"
    "53696036dc97a507111266cf0a207e55c3e03214296764b8345add55f975ffa369638db8348c139f1f6a95d0a43cd452"
    "d43019bd3ce4d4af1716165b50757a39c9a08b564d2b26b482efad6eff862c7a84bc916192a6295ee1716df9bc242272"
    "84b1f3de686f4e00a70d4b18301301a3a39e01c37e41b39ac5cfa4ed5586b6c527c2ea6d3517e49021ab22c361e5b7bf"
    "4085a9720326b145c4ffeff3d9455acdb62eaf1dda219ab1e1f71f3ccbdee8003d324645dfba332edec68e58aedcbbf2"
    "87eaaa280ff80e42953b62ab5898486c0bb079d3b09584bb5c30a91c005e5c06a29a96a55aa5c878956898a52cf54670"
    "9c7876013347cca8351ea84800dff10b95369a8640b183986a16da95645dbc62b63acdd735ba6368b0004695d79fab02"
    "b76f6f285c5b3ea930b3ae339e296bbb39e0381f18d2b3c61d2f0093c6d2cceb2c8c150ba00efdd4a7b2af94a0405e99"
    "278d4bb8cf5dba3e5faf1a9fd057966c57a2274353bcb09f66f6ac1f4e5047a3dc73eb43a25dbf919a7240648ed86d30"
    "8cf4d75ee94e6bfc90fe048ad1c88088f014491060f38709e0af3c04796d9aa114c7664bf63ae210546a49f0b998b744"
    "f0f5f72869f397f21aab3313db8780fea7ded484f902f8dffdfab6b7c9609286a8db63a6df152c64f38ab5112bb37e2a"
    "6be94f6b1d3f22a891e980f2fd75674cd9e5f1ddab038233b02e6fbd4e46c3bf26b5b2b8b7d3bd143161813e5fc63ec9"
    "d82b600e451f7766e07df8179d8e3c5073ac3629a4033b4a327040902e52acc60885eb50321c6caaf7fe0ebb6ed9bccc"
    "9a11807f03b768c03a329f1918cb9ce626d6b5ffbc0c64aa57cb4b1d4525d14505941186f1588d528a5b13ab7c1c9bea"
    "e7cec24089d7e5a4caa637e3e51f2c3dda32a2bb036a20c0e7fb482cde98c924812cb3491958f400c53c7587743356dd"
    "14acf2c14d6f8f7d7ae9b37f08c18a9d97de14613e4ae42147ae8f01c0c05c18538b9b081ecaf32a8477742d1e86bab8"
    "db30697280e5671cb9e52c6bfa3c7db585785801a3b1ae88d97f9087b2e64d70056005b855d4f41a0eadfb5615189ebf"
    "d7249674758ca2a5c2872af466bea800685f4deae06b2e92ddfd37293122e8ae314ec5f4c5b9e395dd0f9fc73430d0d0"
    "75aafcedc63088890fb81ba9ec8131706b28e1976d51f3bf72c546dce2aeb84627eff6923998d4304d58f720b365120e"
    "5521afea0fe06b994aa80b16a2a88835";
static const char acvp_mu_mu[] =
    "05c1c1aec158f8d500689056909d08cc28a4702d2988052cdf9bfa60770fe6d700ac21564ef95e73fd0fc4f1bd41955e"
    "bafd73e327c5d6271710a720cbf5e4c4";
static const char acvp_mu_sig[] =
    "999eb21f38ca9c1f650ab3fe7875386bceff90f4ad0d20ce1cd6356a3c43440648201495551937bc7c5700c3b2bb1249"
    "3f3b2f1f8671713b10db1cd1abf8e876f81799244b18efbaddfcf1ce52dbca9004348100c70e8c58a9def02c8f4972c7"
    "6be6f18edbc5db2d3f7442eeb83c842fbcdfa69b967a5e838587afce78dab5cebb40014b1645ef9cb44e82cfb1b3c328"
    "2ffb69f480f340bbb0d83b687e4f15b98a446c363a13ec9ba7fa2b50d374b0befeb25c4dcc0438dbf37c7cc5412ddc75"
    "678f402ee564968eba16236940b17e547b264ec611659beab8f5ff21a9081dd8b845e4d257fc7dc767911bb110b74b58"
    "77276fda9ca4f8bdba0058a7d6b1a1661d80fe005e3cbb9d8f7deb00e4efc25b431b074cce982234d67136672980cd77"
    "835928fb72adcd045f2594bd4c725863439f26ba0a8898bc1e7a3a1f7b7916de1c4c2e4b987a2c5169c6d0ebb511953a"
    "6a6cc1d835b1134bee4c8eedcc87fed8151ff70fd38c7d2e8233789c52aeb582cb3d65998b098b83165eb6077cdb0b03"
    "bd445d991cb5e2a77a161e9a3a9e5f302d7b7f8cde1fdbc73a492030cf736b8ba0f9e9b77c81a34a4de22a803cdda184"
    "d812a698d628f15e8e409ba7a3d2acea6fa5c782bc8c71e54909a4f4d6d2919da45826f7a38d84b2a0ffe1370d36c729"
    "fdf46bc21268d178ebdbd7fa3aac05c015cc960a86aec608116c05efa6aa99b74f8ca5ef23e2f8ba209b5559889cf0cd"
    "65fdf9ccd1b105bc4f171eceaade17fe0b78f574642da87d79d264c6b7a4bbd34af4a4fe6994692469ab5bed4f030c50"
    "ea1fcdf6d12370c801840a0fc3c8865e5d067fdc2ab11eb563d5d705f157213ac65644145155fb3593a758633eed234f"
    "4cab9fc60f03dcff390d6513702fde5e82aa0b285a6a72ae0413e2b2ffbf53a353f26b390cae0fba85ee5bd9161db054"
    "532d4d231661cf0bae8af019be6b9071911210c1512d92f141fb19ee7d0a5c103fa706e2e3a861ec8c9355d1b85ae60f"
    "dafb2a982ceff9a0bbdd85d75d852a5b6d3fa76678e6f8d2f9d4b530f1815ef3d67801a28fa59721a24d8d04edfb22d6"
    "b001ecb12fa8c94a644b0b72d4421dc37b51f5c8d1b4122ba1e3ced6faa448f3b4fa0649ded7ad0b03fef980c8bf5e0e"
    "eba678b18f65c60fb5d0b0891521ce6dd961373b4008e1214797cbc2a256faafad3cd0a9d9c1f2bff574565f186ff18f"
    "70839bb6c142400443a2a971020b833d1ff838708aab5395becee2fd66b79792587efb66a1d41adfec249ba6cf5a34b7"
    "bbadb39427972ce1872d0c7040daae0c145011389193cae88f97c962caae46900964559c2545ada7734fe389396ffd19"
    "182b671836e268bb878bbe2be51ad8c8aaab9c7a4a407412c7327f63a44018b0a7a14609ad461f4982ef94c4b4ce0eef"
    "8939ac67be74f8cecfa06d11f3379fdd61ec930c58f23e6a936c7c6c38bb15fc89287ac7301a219c7fe57fb3dd369242"
    "49eb80cb88d444c8dc1e162b9fcabbacb3535fa79a5016feb01d95f20094250ed45e2b4014f3b188eb4b4f35733d3301"
    "72d482b17a679d71fde79f4580c372e684571a8592916656a2d9ddfd3a1d001395cb34304aef9a8a5bbb36e268247d71"
    "95d09f81f62c5836500db68d074aab82acedd1dc11fb2e50a4e66f8d4ab3adb3258de70dc09bca5d165184f557749344"
    "7ef0e9ebd5b5748f21cfa7d718a5b8d9105d0a427a92756495d013f2009fc12e3f204ee9b0558a980ba3e8d169cef533"
    "3070cd2307cc8c6a3202d5c4165117a2a71086eaa715d476a1caa7e4a5483c386bfd451f0cb0b4c2dd0c12b3bac8674e"
    "8141bf198eac51e948a2434d4903d412ab7f8d961b840aeba8a1feb2aa35630499a21c301e41b91f642914647386290f"
    "53a8c1e038d8bb1584c3c9c9b593823c4373c995d81332227f3c45ad1688599be4a512deafcdc6efbb7910197d6e78ca"
    "b5185915848fb47c7925194c4fc3f2d6535dc6ccef34eb8a5c044524da88e9f5ce5cf821093dda4d4ddb12ea07cc672e"
    "abedc6765776e0300cf58ed432b52971e09c51f245931daccadd6b4d6a592a3360fac29665af73dac3a851ff896cb77a"
    "55ce0b8156b1acc3d6778d56930b297cb33d88253b66fb38a2dcb7def245c6b60d672bef5d1f7154de17019f263fedf2"
    "fb7ab96c65252723498a1485772258d92eebbae6ab7072b7ac6054b48d2c19809446a121250012da3ed3001c5b59ed69"
    "4d56f0e028e69ef364bad768202fb776b913f708b2cee46e1264564416f0e0fb91f847252eed516e1d344431e0b18683"
    "4c82320da007ba1b4ac47fc92094554fdcc566efc1718345b36ec637bba3077062fc302992a41e3edd51ecd58cf53577"
    "accdff3a700d7c2a94ab0ba085e090b1320726c2331a8ea336ca030355e2f71d2fd70e6958d888c5d0c076ca99d20d0f"
    "da811e70b74a5d2c90becc7f33c608911ea2ed065f8aa505d40293373aefa5c2f4fda651d516cf2db1a3863969246fc0"
    "21b6c415ee357bb4ff2fa7095519c5c54dc68753919b6ee3ff8ad15f3470fcb6d7f833eb660d2925deabe63458ddded5"
    "71ab8d3c5f6f02eb4d1b6507a386f8c9ab95c80400aadd86e2fba51ee1e0778e26d9107374121a987aa66d0f7386a5dc"
    "d5efaadff571885006ad86a8a7a4fb36b8fcbf0a293d3c440458fcfc9856cd46113eb56a3a76b11b9d24d905b91ee70a"
    "1795249e98dc7be34640ed702601288ab659359ddc922ddebff00a90db2f49b6c467f5daf6c244e5fca190bd37ebc368"
    "6b314b627438285817541010003f63660fbaaa94629f47bbaca616f426228d480325caa4fb4f1d4c9a8890b059c393e5"
    "f9b3ca5216145208916b671a7c100b0d836cc4f2f70acf12e4bfcd8d96f74867d2e33a2342b3ae822350d8fdd13da259"
    "81ec3233207ec3cd63041570e9409d6f406f394dd02db30aa6e6234018bd490f0b7dfb8dad948706b2ffdce2493ec86e"
    "90ee02d3f192e855cfdb724ee4c58364288d8d5273b680968201b7722be753e2b4f46c3d24251aa62f3080a6c85711e2"
    "2c459282f83beece9fdabf98e80ae9da66f8327155ab4a7c9afcff53246f5668f6ee9504781d9eda124cb2b75a4d7031"
    "32eec444af66269a81854ffe401111dda644bbe30a708824191e2973111221ac0d3789d5c2b1255447090d5c328c0e13"
    "4ce95b57ddc843c97ba4a05fe6c378fd7abaaf1bc83fb0d451ab9d92237fdff3e12d1315c87f9be545ad21d4e2ba444f"
    "12bd87eb90ac29ea2e580731790f398d11453a4c622fe423d236ad6fcf08f3c4000d195b5c5d6a848d8fb2c0c8ced2e4"
    "090d132b2d2f717378b5dde0f20e12144c58606a6f858c8d92a3a5a6c4f0030b0f122e2f333a425c66789395a6a7aaad"
    "afb1bcbee3f0f7fd0000000000000000101d2e48";
// ML-KEM-768 encapDecap tgId 5 tcId 86: valid decapsulation.
static const char acvp_kem_valid_dk[] =
    "859384dfc0c207a6466ccbbc507c26dfeca413e06e46e30cf18528577b76c108c31e1b6efa8b41044a4fb2152d3ff391"
    "bc6443b57060ae655b0efcbabc889032ecc986d2a144153c8189505c37c6bb1471e5ea8c1521770d732e88a1a3b0624e"
    "5a2a42661c1743677591296b81447169635160f80d61f31c420a5d35f5adfea37e4254be39741e197056082c1bd9390a"
    "030b2a63fc37dfa561ae091dd9da11649bb7406464838bc23c872423b7515e3444fb862ba7d51becabcf9b458f302905"
    "cff983d00578ad89686721432221782ba7a134e052bba7879a36654c081e4c3b615a1c764c128afbd79ef0d816c7e5af"
    "135a51448c14cf3c6172e022741b889da485c208899190bb2cb8090bd2b7f8213213e090b27a9c3c56bf87024bd2e300"
    "1cea031be20e959bc1a75281b8a3639f487c12f40786e5458b14747d965e0e294947d6a487d44938d50829d0723a9108"
    "06b9376e76480141960757cf37e2ac03b4a6767a68381a69f6b45c274c62b800403c1c992d0b84d336560d6b4bfed4a3"
    "8edcca3c61699d31cb6bb88c10909cc6081d1bc9a549f604373576f2b5b14d453eec5c7673b5a39ffa8b6a223972019f"
    "0ee7300bc82da77414e4413648b68fc8e7b51dc6cbf083098c1a2f2cc680e52a9e7a8964eacb2df18b8da1d603317298"
    "b797bc17524ea03376ba3b410ff1b1b23526d3eb7a8255380793c5d938861e4983d4d23cad3a34bb256434dcc315c40c"
    "8d0a9d2132a595b78dfbb655f9f2361a379047706400e5cfa1654ac779841c0767ac8c1dd27254599137d9f3355328cd"
    "34e581e1e1bdd64c082eaa29a7f71610b65766882ca804106ce0bc5e20630a44bc5ff87db491c2cf7746b3150ba03abd"
    "907096d8004fa20384fb154f553659bbc451c09c0d42a43035994cc24b4f798bc7c961c6c64c92f2c63e87149d89e982"
    "21a9337f0a973226557056952bbc05abba46c7ec6ce1b2721a0487687c16cff6b50cd5bd59443ca765353848aa42323e"
    "bed3776c014d60d8a6b6d6b31de26f11c15822991249f76c3130735d2c22d5d4b4550a3428004349073e3f296a286c3a"
    "0d6572c383b3fd277439c85a03b42b584c97b5779a2d675b6de024949438aa8700aeebc9ffca10c8b327ca6b917b899d"
    "3ed817c4543cdf288b489c2ef3aa2f95f310b0688e3e81aa83005571812a5267781ac21c92f7c41f359de74877c19124"
    "fa462b3a181bd885a3c3534f16d99afea4bb6a434ce177c99020c880eb368fd211261172f0bb7ae4270fc9aa6dfdb598"
    "5a1c069f1815e9277bee24cdb1ecba0cf2c3c48100f540a24e4050f9b376868098805136e673150c957b73ea3e7bbab0"
    "76b459d2157e9e501734500bd2b574b9c563a7ca8ad83b6cfbec76727b1d3c61c289958fc8805ae6e4455a5257e89038"
    "54e35112b7cd46185ea16339dc0838e118971cba5a78025f86749433a38ab79b58e6e6885003470e208735177f82d738"
    "c3f7a52d848b742a75d115a528f4915078632fbb639145668b504c30abb96929a75fec5deae90973b2431d685f74c98d"
    "36db263bbb6c73d71974993e13b50242167110262a8eb406c987481eaacd44069d53c2b967003dd2dcb979d81a97f623"
    "51344bc40a6b203083918c40aa459ea2e20892514749556294534cb3e3b948f1c0f7a941fde49874c609973a4e845b11"
    "2456974b3aaf9877b3159b7ed0c4c423889c8a8b1c5b33409a8c6b26f573a6668a5fe0c74ad0ca28304d1c7a498a93bc"
    "08921d3943042f986438abcc61a358c6482839a524845b04ffca16cb741f7db5b0afd7b9874b6b53d156b3e036b3d41e"
    "963b27ac0c87b411436471591001635e6440903a0b38302a92c8777f264de5290dd1e511bc7c0a68e3266882cedd30ac"
    "a8928596b7affb28b94d8711e31a8c9e5ac2a9567b55630d5ff8627e52386408a1bb3bc2d6b90a7c33c04aaa60e9046e"
    "10d89b41fbb8e3e26cbc27c1c062411436cc22d637dd021cb93b6972cb7aee5c98ad64006b0cd070b0ad99d467158c85"
    "852b88666ba1de29cfa3047396a5bddc76b1afaba62d622e17f846e17487a167ca9b45070309526ee08791647cee81b7"
    "aff21ca97c7d09a7b0a2880db0110461f168a8f5bafa045864373217b05ed1223fd0b00a1d7810e341c15ce69567e826"
    "5110918b857f2546beb5761de3849fde971e2cc649c363c0ef296e2dc94b07499869851ba3032248e4a628294d626c6f"
    "38c42530a07952d6b44b650112f77c8df5c5939102090c8188db61f3713e93c4a22a61c91fea79ea06bb1344a5ccd638"
    "12f540a8907ffcf62fbdd7344a744095bc5df65047dcf8362a38bff92b5b6098893ae96286f4199f857dc5351b962204"
    "807b9421602a0f00222a82b6f4785daf303354f9c097cb74a0723cbfda0553c4b0b4454e1ed11c6926396be9ad5cd160"
    "11d333a1a880e123934243542776a0848b0ccc442bcb117c24982c42d10510683e7d534ac47c6631acb187039d098b7d"
    "e551b868a28ffc42112253aef0f86f4c358c778017b30c0c3510254e6abf50664fb54c197bacbb790c32a935783093c8"
    "8927b65c5c696c695cab4a845b262219c639c4f07dcf663914094b1db58dd04105d7c6bc32b6392d481bf954abacac75"
    "70cb30bdf265e955ac1df3a356ab59c89b0cc6db7ecf4185f81ba9af7ba8ca47bf69a278681c1c8216cabb4887a36620"
    "4118764669209d502be63bc8f21429e7434b381b55c95c53da864e333c13e7818644788a381215a4954cf3a038dae27c"
    "a4684b130268436cc22fa100ebd843d6d9a20dd0b8c4bc8d56899fd3e4272ca1301ac9429986977a9a4910a785990629"
    "dffc7ef2093aaa646741825e53ac6c43b962b5624a4d31a5e054436a2b7b880460a52062e4c5c9b2e72225dc2355d44d"
    "d6b22a18ca6a05094bf8d3b2a0c58c13777bbe448fd0182b876a596e595ad4e79db6f0c1b4e1435507802e2b539edc25"
    "820b23e7127655e11b34a5aaff25c11a7b617ed7083650c9030462a79ab77be63780a45f8ca96dcb15358e56aedc3136"
    "0b2030010282ca67cde5169993fa808ee475bda0af49c216af9506330c9b0384bd2c3c51b814cff09b3c530ca754e679"
    "66c22e44f68650b7117f78235d8425929816526b0a46f647a85a7929b49d677a38418368091590fd1276ee9629e63944"
    "db4770b7c22e30b2cffba5b6d46a9a1217b7fa44b54b8266f07554b3ea970cc30d1e92c03f41ce2a2093f58a831a4353"
    "e02393cb8969a582d55545ec39a61104ba2e5bf082d0d9573988cc26089b222718d29bcfb365365bd9529c55aaba5635"
    "850809b305614091247e8bb47315503a07337ed40ca79d3c8b8d240d3af38c8a7a65ed18047b92600ff09eb509820f0e";
static const char acvp_kem_valid_c[] =
    "f8ffae03ca26e156af3aa562e6f84159596d3a985ae42da4e45171ba7c8a1cfee2549efddc414b27ff697920bfc8a006"
    "be1651b0ecd18f91c91f1df9e6332178c3ba45407099c0c5c223e9c88d4bed9742d8a3e1251c6af4b03cf79f2671d874"
    "6e7c86eb270f0c54b3362f691387539f5e7b16680ab51c1f93d098d40cb8698827ae9eb1a85f52199589d561a0fb1140"
    "fad888ab0b03fce03a9d1d1069f0ffe274362f3f1b656e402e3075efc29cfdcd3d3a4163f74ce6b1566cf4626d14544a"
    "2a33ddf5860612af5d337c6b55a7eae01422ca01882baa591f9edda6976e2bfdf945277b4c145cdbea5f22b636dd9761"
    "f8edc518c33223fd46d771e39756b26dfd35798d3aa071f90d2250220d4869c59b3cad020b1e786eb8c856d2ab33ffa1"
    "605fb61cb91c64de695fcc1d61ba06941b5336cb67e648b4197af2b297f4eed2df996e213d63e0bfb54a86c47b286a9d"
    "5059580dad4007e4dc6fb944a53717f325d94eb6a514c13efc445f8e4ebffde3d7b00b955aebce826e4e9568c5e4eb69"
    "e0f3be52c7b441cb7f09ee441bc01058183accde0a9473881bf09c992a86c6511319ee5af76fa80079de11ea7c8b9d09"
    "47c308345a6586a8eda5d00aa7a26346c3e2c90c1709e52ee7ca292e89e1c22b5447449ae508ba0fe2c801e3a0f6d12e"
    "22c93bd98d19ce199aa055d209431fddc46beab5db20fad6b53b93e1e723785ebc29d486fb240d6a4813683e2e71ff05"
    "b4f53eb57c068c2c35f0b0ddabd8e17b48f8477747d1d97aff5434d1f09ce1dd325dc2bb5f79523dd4185dd38d3629b6"
    "e83f76257bbbdcd6963b1edffbdf4456c6a6d2641f035d08a7ee3a7f1c046cd3be550ab93853fc689913e0e136a83ba1"
    "5f948d8f229cfd6e12d19c2fddc9f17dfde4b28a7eac09043f1d4f37ddd4923151e837d7c9c9fc4dc9de1576686b50f6"
    "934474402d53439d45a015ba6558c3032571e1b3263bc7e6cad549d1050fdd49f9b5cb2024cf543b6fb706b636106b54"
    "e938f8ea664d9cbd75ff7042ed9d81546bda255d177d7335a7df06b5d0edc98c6678318f7131ed7564d5344df5480224"
    "1144502eedcb057be3ca1d3ff8c65fa7487521dc9d4db49265dff8158b4ce2a1893399bcb4bbfcd2c3f7d9c2286eedcd"
    "76518026d6586f10a79e02477efd8ff93931b01210c6ad0f75d23a62f68044200597dd277cebab9b5c21c74c5cd74b63"
    "a8b6d59789f5c50cace6676c93990db2f7b4f39e00f455ac002c12367d7bfd0cb0327ef077c45382f0454255b2e11a94"
    "2254608bc41b890172be38e3edd20ed028c37006aa6ed5907c78614748e53b7ee3242a7c1000552eddb67a5436fe8808"
    "d53699e9bb3c190f5b966a1fdbb1da68e8fc630d841c63f5fbe7161baa0670bf970c3e617aaac12c83ff3c1d19761b74"
    "21685f1f6c9c93eb35900e54f10744d90f4d444e06c45e2a9faef1a96f0b752d4df1df86a9503d8d99cdf8a62622184a"
    "919e19df8230e7017d5f411a89da304b67e63cc3e3d901f998f563ca9bd4c9be";
static const char acvp_kem_valid_k[] =
    "34cfae7f2ca3b0b9c3e06afeed554c053f6e51d875d3bd3ff0eda2086ee79f3a";
// ML-KEM-768 encapDecap tgId 5 tcId 88: modified ciphertext.
static const char acvp_kem_modified_dk[] =
    "5de17b5a596d15390d5695541cb03fae4073e601c7557894ab341fc31982bba0c92e04badd2a826fdc166e72af283870"
    "3fe94f87bab64cd971879b6bb8c84a52c318834c46ae1028cb839fd912773714c651dbadd69a7323e1193059bd4799b1"
    "4f5cc2ca92219780b3befab65c91b637023b4baa4a63a37d83240393442bb9386b625a977a5388abb435fb3453e34633"
    "a0b803ec28be691c258fe610364b89557c7809357a4c691925ac7d4bd2621f76a07a4b26b3b45a109957d6e236e83592"
    "71f8b4fc054af05158ed6026140543f2d905cc144c3436c966e92e89aa24885c044eca3610921cb1a508e71b2a3f979e"
    "0a33c1edb61c2303057842c937453904c80f4542bf5db886636c8bc392cba8b74afd210b3d3400b7257ea2c2ab03d577"
    "c95170d5c7771c54b63f9c6030cb6f02f9516502c478002af1bac2e11b58ec2009fb085aa8b48c51d4b13375679e7742"
    "cb97548b1b8861216e3b739146487405466ccbe1a3ebeb9c6553013cc86ea0fb2cdfe8bb93e38e66b762af97a98ad17b"
    "6f6b1afa935a50bc3e7154229904578fb90d07030ea8716a1af9c787f789d4b2174673131021092a84145d183421ecca"
    "36142f4316614c2001bb33ce044c257eb592b3c57fa7cb7a3e1ac24da08c15a5a0af31900fb2147bd83da4d58b6aa5a1"
    "09608d53b0a86aa13147435a6fdbad926bb65b83b0df6c432af258f2ac57abb63dd5e6c272c50e5d6ac34fba51573245"
    "d3a06a1d593fae29240883883a5c5b25058b99f49ca6894e9ac225bf44213537204e824c46f9704b89c3c16a52bb1337"
    "81583317968010c86758c5bf7c190c34b8b7331b8242c84cc96278ae586f8472225e795663b379a93c4696407c00504c"
    "810c5fc499a98ba67c0ad6718ba32d4049713b65147ab1192fb46a2ea7023423aeb6526a80585f551610abd45726864e"
    "0af9482f498822778471cb895d1cb1aaa144409873b1eccaecf65a5f5298cab685caa0a193584943dcbaa84c255df35c"
    "e752630a110a988536c8e02ff0554b5725221ef98614e1bdab923bf222567882869bc819ad470145589d3d749372333b"
    "a5977e2664c56c729e7005b4500544184652d2e1653f813c4829c8787a6e63aab5ee171c18ba4b0c5b3994da4af6c539"
    "9c71c910811bdbf48d0267737cf6a7917b80d6c76aea1c091c943d1dfb1b6f280414d93898e759717509770b215aeb81"
    "9dd4b1c425cde0259791129f090ab15d81488adc92bd8707edf3c1ebe228cc01c8d2dbc7c7024b96b2125b965af626aa"
    "abfcb7ec2c1a33487c8bd3745fe49c7869172e1b6a8d92632d712b56886732e480d4100a36d8b8b56107a26c8cf6f5a0"
    "7d51b9ba54a52c9a40ad4c31eb687acd445d580107b6948119e555c0c357a8e0bbb8c62404c46d3b232c8f0a40af3b7a"
    "05b8bb71f04ed5eabec380b75bbb4d262ba1da07c11a958f04cb6483b4737462c2a9a346761c22888a99233511c31a0f"
    "b1cb7c97d6a3fbe78addb6c8df1575d7293e98d3cba1dab3d393a55f3c73a38b8ccd6bcc42b31274cbb7c46acc8c56a8"
    "5e58bd5f49b736423bf9a050f4e5cb6d395f499624046011c3b02e7b98a02e9b6fb561298da8883ec2b2de4a2db0aa93"
    "8c6a9c67a137342bba5a1a7191c17411a649e9b9b47f0c3522264c38f66437438c7b75588787bb03b1c073d668b35523"
    "9e7502840a7183e9c9e49270a1339941e17733792d4beabe4dc50a2351a3f1aa11323490511bb00371ad9ae72f4589bd"
    "5da732ea52892d8a6f98386e67d3b8cc97af61ca9c15c23a97725ba5c820452786cccc34751ccf13f72d2af1a0b7f81f"
    "698b5b8ff9a2cd5b076d23a6219ca9457338236c743360cf9e8a19dc83cea7f5be17d084835b8ed700cb0a1c9d7cdcc4"
    "f5526b63c34d623749c9992a19957aa5c0894a623821acc3cca0b9410c0f8cd59757c53899c1a0d327733c0b7f1961b0"
    "c74b9ddbac662c166c5f787141f81d19b907e8a042fd2b01794b8968486e69fa02fd136ded53c6a633899a368442acca"
    "49f66eb4766a16247128c38b7e0287d3bbb1594324d6b1c9c80a368c5903a0080ebdf6c72a27aa10286859382349d39f"
    "9c91acb06800152b9edc9cb965a5ac9e7c8a6f1439b18b2fe1942c9b9943ee830a7adb5eec6501f593361e0c95625b74"
    "97a02a30173faf47c74dcc4e99a436864a5110130b2b6c8007015d1ebb15c232bf91ab19dca7711ed97d98637e051a1e"
    "686b21f9eaac8652129b69102eb4a4ca0906ec9489daea054dbb7afbcca5c4c8c511b753e8847224f95a3fc8b12a6561"
    "4c8c04ef58a56ebc1170a48886f04e24976411e88e44220f1ce13bba414775e463e9826572b6a879625b348aabc7a644"
    "5e95052c77b13db39f1c719ff597b688a73a23d7912c3ac06b6b8324153e3b2b4c63b361be77267573c5f2a88477a259"
    "71778151a96b1c8c3033d0a43c7378736a2caf73143e3cc348fa239f74a3ddd51cf10acfd78735f1136576c97718d782"
    "2635b2bdb159ca2701493489f4fc8ba27a5c891abf9d73316c7583248956bffcbb790c3519b010018887fc891d98b33a"
    "a62582f0d9cd790626afe183269834c742589497155c5545706c0e397b25909b18ec3c734b824a6095c2b0843a0a165a"
    "88729dfc1bc0319797946ba4e3d85e3d20b1e0cb1eab0547ea30c41056835d3c78a7487f6cb774b9d68f7e613f566871"
    "7bf81498617fcbc730f93377656c9a6033347a4ac0749374ba8807e2440758788cf7056f9480936524608704281499a7"
    "b04a46fb595c7bd274568b2c7007442059bff1851795739568334b2dd3517092632d839961f7a2b23b33cc3831217ab6"
    "ded0a413118f369b859507ad1eea019d0c82b1341146b58da521535e55904ac7145bdc7174c82e5bc877dafa993049ce"
    "b9d3ac2a81955c5508cedc1331a28bce2827d127a0109a8512fb78bbac2cfeb31a997a091af60414e637597a38246842"
    "13588386055e64a515da5a5c670a81ac972b2f6cc6e82abff1150bf5901fb0f0186f4ab76ee22a3638a0018c8dfa0477"
    "7357cdc5c667f0f81e1b6a833e67529c71854bb32d206b39ab3247db61ac2874344d82a8b818178c8589e5419d558414"
    "f3fc53b72823357b0b50138d4c80864db3685944732793467f5989f283589178994aa63b01a68d2ac8cad2f3b3b62c6f"
    "5aa7ad4bc2cabaf306dc37cf46428855f23e6988bd2b21349bc1223a819b54473f397c60f6d4777dd1775e3685ead34b"
    "9a162c0625e876dd243debe6b4d6e1a2829abdf70d120c02c34ce876bec17a724317826d17b0b62b5fd188ab789f3e51"
    "172428146a05978d22a98642c3ae4003571a76168392f72fdfb415510f1125c8bf5f5474a27277b71147c9eba71cab9a";
static const char acvp_kem_modified_c[] =
    "c4ff0334ee9e01b04014ca57fd3c1f02f6b4fa91490864fe7be3f3601a0ba87791c73ac5a54097fbf4c21a8c5051a5ea"
    "8a32150ac7f4dda59280afcf938b6b5e7a023235c2aa330cdc0a976c5387bf1e92ae9c9d195436904cc9a4f9d7f2fc90"
    "317957b9744a6f4278bc48094bfe26c9aa09cafe0d7d8e1fc04416ad27c37e950dbcfb696a6f9bb96325f99d7143770e"
    "9f45c1e011bf6b9e550f28e8dc151d561a0b3048b1fcc07b2ebe0790a589a16c7bc75fff4cdc90dfb571bcd0dce00dca"
    "e5495b54f66881548a0fdbd1b90e529ad7fa2921874088c96af8fb99c7f621560ecc6691c69a8d02322d671f67d67c66"
    "3bba9b0ba451798eefb2c148324961c145737325731fd6b8383137400409478737e792f072a0ed2e7f43768cd132eccd"
    "bbb393ac435934d1fb8adc17551d3c2a1d9db4c205888f58b630c80f2c98eda00b7e6f2e3e0c6d4124866964c98bd086"
    "daa126215a98293957c6ad68724b2bd0e4cf55a45fec8c03622b3b358d3fb45b619d3286e5d7bc429d9e06342b384857"
    "67bca1898691208b4786a3258be2e9a6bb5ab2ec7b8cf3752bdc0e4e6767f5e46d7221bc8e8bd69f36f1b14c6f4b1527"
    "2b780c18fa118aac52a390a28e8862773789113371cdcefdc4b45547be5f26a9bc3151fcb87fd9c50a99cf4338562023"
    "a15b13860aff9daac05a2409834c0b68ee3a635261053546407e8cfa75046f55978ad9b2afecc8a79d35b8349e0a33f9"
    "0f23ad6648761f400228d83fa22366f0d2613814b505c29069fa8f3cb0b6143de9baf4e9dfdaf2b606cc577d06d2b327"
    "94c41199f06517a475313fc9f9d433099fc7b310c99fbaa132082b05c332b00cb3871d2dcc60fa33f8956074b87a2c1e"
    "4ea6609670f0e81dfd75ad8b68ddc91217127930659c6a29e07a9e5102908e218f101d5feec11f9c3e759e381e74379f"
    "648c29f7033bb58afca6590f0f84fee54510a78ed12528c960a93a691ff1667e319d641f97c16cf1d45399daa03bd5ea"
    "15c806f19d4e759d641fe1071449cf4e13c70d1c58d2265d53eb07a5cbe012cf9fd6768221d27e69d727af657e215159"
    "3207909d1ca11a8c96e2ccca095c3bb811c87ebe14e995ffb7f763b47ed0eeb604a0cccd74ab0c29dfcfe3b4620f5e8e"
    "b3ffd74ae9bc7a6b48ae4651d430871d4651e64c2b2fbe5701e2c64e20f5279157b55e3e9d166caf03fbaef2472e960d"
    "1a0160a92f42d1834b5d493e52e9d0897dbfaa373208eadc16fcff3ce8ae40226a469abc60b9a1b67244c5aeebf1abae"
    "cfe9dd9f9c1183f125d3b6172afb2c6cc29125a9f8c3a8b31fa880fc447719c5e58c50c4199e17ef9a061eab483bbfe3"
    "70f277b9ca09b3e3e6ff39e97ae392c0ef0b623f9be056db4d21e7704b5127d42f7fea27fea8f9186044e49d2c2d5175"
    "8329c8cab35b00df58c91a5e2f6fc6faafcd2037ba982052f02f204508c9b2c7d6ef53955372010fb3505c8c8e27677e"
    "f37ef07bd619342aa3fa6de31eb7e6089ef5f0bf9c4aeb024f9161897906c643";
static const char acvp_kem_modified_k[] =
    "2cfb695710a6c4377f46c20c13480aef7ac56030d47a0ab5af07ddd6062c28f4";

static unsigned char px1[8192], px2[8192], px3[4096];

/// Hex string `h` into `o` (at most `cap` bytes): the byte count.
static ULONG unhex_(const char *h, unsigned char *o, ULONG cap) {
    ULONG n = 0;
    for (; h[0] && h[1] && n < cap; h += 2) {
        int a = h[0] <= '9' ? h[0] - '0' : h[0] - 'a' + 10;
        int b = h[1] <= '9' ? h[1] - '0' : h[1] - 'a' + 10;
        o[n++] = (unsigned char)(a << 4 | b);
    }
    return n;
}

/// A BCRYPT_PQDSA_KEY_BLOB / BCRYPT_MLKEM_KEY_BLOB of `key` (`cbkey` bytes)
/// under `magic` for parameter set `set`, into `o`: its length.
static ULONG pqblob_(ULONG magic, const WCHAR *set, const unsigned char *key, ULONG cbkey, unsigned char *o) {
    ULONG cps = wbytes(set);
    put32(o, magic);
    put32(o + 4, cps);
    put32(o + 8, cbkey);
    memcpy(o + 12, set, cps);
    memcpy(o + 12 + cps, key, cbkey);
    return 12 + cps + cbkey;
}

/// A composite key's blobs: " <tag>-len= <tag>=<full hex> <tag>-reimport="
/// for each of `types`, or " <tag>=st:0x...".
static void pq3_blobs(BH k, BH alg, const WCHAR **types, const char **tags, unsigned n) {
    for (unsigned j = 0; j < n; j++) {
        ULONG len = xexp(k, types[j], eb, sizeof eb);
        if (len == PAT_U32) {
            sp(tags[j]);
            out("st:");
            hex(stv());
            continue;
        }
        char t[40];
        unsigned m = 0;
        for (const char *p = tags[j]; *p && m < 30; p++)
            t[m++] = *p;
        t[m] = 0;
        memcpy(t + m, "-len", 5);
        kd(t, len);
        kh(tags[j], eb, len);
        BH y = ximp(alg, types[j], eb, len, 0);
        memcpy(t + m, "-reimport", 10);
        kst(t);
        if (y) {
            ULONG n2 = xexp(y, types[j], eb2, sizeof eb2);
            memcpy(t + m, "-reexport-same", 15);
            kyn(t, n2 == len && bytes_eq(eb, eb2, len));
            pDestroyKey(y);
        }
    }
}

/// A finalized composite key of `alg` with parameter set `set`, or 0.
static BH pq3_key(BH alg, const WCHAR *set) {
    BH k = PAT_PTR;
    G(pGenKP(alg, &k, 0, 0));
    kst("gen");
    if (!ok() || k == PAT_PTR)
        return 0;
    G(pSet(k, L"ParameterSetName", (UCHAR *)set, wbytes(set), 0));
    kst("pset");
    G(pFin(k, 0));
    kst("fin");
    if (!ok()) {
        pDestroyKey(k);
        return 0;
    }
    return k;
}

/// An ML-DSA-44 key imported from public key `pk` (hex) through
/// PQDSAPUBLICBLOB, or 0: " import=<status>".
static BH pq3_dsa_pub(const char *pk) {
    ULONG pn = unhex_(pk, px1, sizeof px1);
    ULONG bn = pqblob_(0x4b505344, L"44", px1, pn, mb);  // BCRYPT_PQDSA_PUBLIC_MAGIC
    BH y = ximp(galg(L"ML-DSA", 0), PQDSAPUBLIC, mb, bn, 0);
    kst("import");
    return y;
}

static void fam_pq3(void) {
    if (!need("pq3", pSign && pVerify))
        return;
    // (1) Composite-ML-DSA keys of every parameter set r1 lists, each blob
    // in full hex, re-imported.
    static const WCHAR *dsets[] = {L"44-ECDSA-P256-SHA256", L"65-ECDSA-P256-SHA512", L"65-ECDSA-P384-SHA512",
                                   L"87-ECDSA-P384-SHA512"};
    static const WCHAR *dtypes[] = {PQDSAPUBLIC, PQDSAPRIVATE, PQDSASEED};
    static const char *dtags[] = {"public", "private", "seed"};
    BH a = open_alg(L"Composite-ML-DSA");
    for (unsigned i = 0; i < N(dsets); i++) {
        line("pq3", "cmldsa", dsets[i], 0);
        BH k = pq3_key(a, dsets[i]);
        if (k) {
            kprop("keylength", k, L"KeyLength");
            kprop("siglen", k, L"SignatureLength");
            kprop("publen", k, L"PublicKeyLength");
            pq3_blobs(k, a, dtypes, dtags, N(dtypes));
            pDestroyKey(k);
        }
        nl();
    }
    // (1, 2) Composite-ML-KEM keys, each blob in full, and encapsulation
    // and decapsulation with exact buffer sizes, secret and ciphertext in
    // full.
    static const WCHAR *ksets[] = {L"768-P256", L"768-X25519", L"1024-P384"};
    static const WCHAR *ktypes[] = {CMLKEMPUBLIC, CMLKEMPRIVATE, CMLKEMSEED};
    static const char *ktags[] = {"public", "private", "seed"};
    BH b = open_alg(L"Composite-ML-KEM");
    for (unsigned i = 0; i < N(ksets); i++) {
        line("pq3", "cmlkem", ksets[i], 0);
        BH k = pq3_key(b, ksets[i]);
        if (k) {
            kprop("keylength", k, L"KeyLength");
            kprop("publen", k, L"PublicKeyLength");
            kprop("secret-length", k, L"KEMSharedSecretLength");
            kprop("ciphertext-length", k, L"KEMCiphertextLength");
            pq3_blobs(k, b, ktypes, ktags, N(ktypes));
        }
        nl();
        if (!k)
            continue;
        line("pq3", "cmlkem-kem", ksets[i], 0);
        if (pEncaps && pDecaps) {
            ULONG cs = PAT_U32, cc = PAT_U32;
            G(pEncaps(k, 0, 0, &cs, 0, 0, &cc, 0));
            kst("query");
            kcb("query-secret", cs);
            kcb("query-ct", cc);
            if (ok() && cs <= sizeof ss1 && cc <= sizeof ct1) {
                ULONG s0 = cs, c0 = cc;
                cs = cc = PAT_U32;
                G(pEncaps(k, ss1, s0, &cs, ct1, c0, &cc, 0));
                kst("encaps");
                kcb("secret-res", cs);
                kcb("ct-res", cc);
                if (ok()) {
                    kh("secret", ss1, cs);
                    kh("ct", ct1, cc);
                    ULONG r = PAT_U32;
                    G(pDecaps(k, ct1, c0, 0, 0, &r, 0));
                    kst("decaps-query");
                    kcb("decaps-query-res", r);
                    r = PAT_U32;
                    G(pDecaps(k, ct1, c0, ss2, s0, &r, 0));
                    kst("decaps");
                    kyn("decaps-same", ok() && r == s0 && bytes_eq(ss1, ss2, s0));
                    ct1[0] ^= 1;
                    r = PAT_U32;
                    G(pDecaps(k, ct1, c0, ss2, s0, &r, 0));
                    kst("decaps-tampered");
                    if (ok())
                        kh("tampered-secret", ss2, r);
                    ct1[0] ^= 1;
                    // A public-only copy encapsulates; decapsulating with it.
                    ULONG pn = xexp(k, CMLKEMPUBLIC, eb, sizeof eb);
                    BH y = pn == PAT_U32 ? 0 : ximp(b, CMLKEMPUBLIC, eb, pn, 0);
                    kst("public-import");
                    if (y) {
                        cs = cc = PAT_U32;
                        G(pEncaps(y, ss1, s0, &cs, ct1, c0, &cc, 0));
                        kst("public-encaps");
                        if (ok()) {
                            r = PAT_U32;
                            G(pDecaps(k, ct1, c0, ss2, s0, &r, 0));
                            kst("public-encaps-decaps");
                            kyn("public-encaps-same", ok() && r == s0 && bytes_eq(ss1, ss2, s0));
                        }
                        r = PAT_U32;
                        G(pDecaps(y, ct1, c0, ss2, s0, &r, 0));
                        kst("public-decaps");
                        pDestroyKey(y);
                    }
                }
            }
        }
        pDestroyKey(k);
        nl();
    }
    // (3) ML-DSA-44 verification of ACVP sigVer vectors (pure with the
    // vector's context, HashML-DSA, external mu), each public key imported
    // through PQDSAPUBLICBLOB.
    static PQ_ pq;
    static const struct {
        const char *t;
        const char *pk, *msg, *ctx, *sig;
    } pv[] = {{"pure-pass-tc3", acvp_pure_ok_pk, acvp_pure_ok_msg, acvp_pure_ok_ctx, acvp_pure_ok_sig},
              {"pure-fail-tc9", acvp_pure_bad_pk, acvp_pure_bad_msg, acvp_pure_bad_ctx, acvp_pure_bad_sig}};
    for (unsigned i = 0; i < N(pv); i++) {
        line("pq3", "mldsa44-acvp", 0, pv[i].t);
        BH y = pq3_dsa_pub(pv[i].pk);
        if (y) {
            ULONG mn = unhex_(pv[i].msg, px2, sizeof px2);
            ULONG cn = unhex_(pv[i].ctx, px3, sizeof px3);
            ULONG sn = unhex_(pv[i].sig, sig1, sizeof sig1);
            kd("msglen", mn);
            kd("ctxlen", cn);
            pq.pbCtx = cn ? px3 : 0;
            pq.cbCtx = cn;
            pq.pszPrehashAlgId = 0;
            kver("verify", y, &pq, px2, mn, sig1, sn, PAD_PQDSA);
            kver("verify-flags0-no-pad", y, 0, px2, mn, sig1, sn, 0);
            pq.pbCtx = 0;
            pq.cbCtx = 0;
            kver("verify-empty-ctx", y, &pq, px2, mn, sig1, sn, PAD_PQDSA);
            pq.pbCtx = cn ? px3 : 0;
            pq.cbCtx = cn;
            sig1[0] ^= 1;  // c-tilde
            kver("verify-sig-changed", y, &pq, px2, mn, sig1, sn, PAD_PQDSA);
            sig1[0] ^= 1;
            kver("verify-sig-short", y, &pq, px2, mn, sig1, sn - 1, PAD_PQDSA);
            kver("verify-sig-long", y, &pq, px2, mn, sig1, sn + 1, PAD_PQDSA);
            kver("verify-flags-pqdsa-no-pad", y, 0, px2, mn, sig1, sn, PAD_PQDSA);
            kver("verify-flags0-pad", y, &pq, px2, mn, sig1, sn, 0);
            pDestroyKey(y);
        }
        nl();
    }
    line("pq3", "mldsa44-acvp", 0, "prehash-pass-tc27");
    BH y = pq3_dsa_pub(acvp_pre_pk);
    if (y) {
        ULONG hn = unhex_(acvp_pre_ph, px2, sizeof px2);
        ULONG cn = unhex_(acvp_pre_ctx, px3, sizeof px3);
        ULONG sn = unhex_(acvp_pre_sig, sig1, sizeof sig1);
        kd("phlen", hn);
        kd("ctxlen", cn);
        pq.pbCtx = cn ? px3 : 0;
        pq.cbCtx = cn;
        pq.pszPrehashAlgId = ACVP_PRE_HASH;
        kver("verify", y, &pq, px2, hn, sig1, sn, PAD_PQDSA);
        kver("verify-ph-short", y, &pq, px2, hn - 1, sig1, sn, PAD_PQDSA);
        pq.pszPrehashAlgId = L"SHA256";
        kver("verify-other-hash", y, &pq, px2, hn, sig1, sn, PAD_PQDSA);
        pq.pszPrehashAlgId = 0;
        kver("verify-as-pure", y, &pq, px2, hn, sig1, sn, PAD_PQDSA);
        pDestroyKey(y);
    }
    nl();
    line("pq3", "mldsa44-acvp", 0, "mu-pass-tc91");
    y = pq3_dsa_pub(acvp_mu_pk);
    if (y) {
        ULONG un = unhex_(acvp_mu_mu, px2, sizeof px2);
        ULONG sn = unhex_(acvp_mu_sig, sig1, sizeof sig1);
        kd("mulen", un);
        kver("verify", y, 0, px2, un, sig1, sn, MLDSA_EXTERNAL_MU);
        kver("verify-mu-short", y, 0, px2, un - 1, sig1, sn, MLDSA_EXTERNAL_MU);
        pq.pbCtx = 0;
        pq.cbCtx = 0;
        pq.pszPrehashAlgId = 0;
        kver("verify-mu-empty-pad", y, &pq, px2, un, sig1, sn, MLDSA_EXTERNAL_MU | PAD_PQDSA);
        kver("verify-as-pure", y, 0, px2, un, sig1, sn, 0);
        pDestroyKey(y);
    }
    nl();
    // (4) ML-KEM-768 decapsulation of ACVP encapDecap vectors, the
    // decapsulation key imported through MLKEMPRIVATEBLOB.
    if (pEncaps && pDecaps) {
        static const struct {
            const char *t;
            const char *dk, *c, *k;
        } kv[] = {{"valid-tc86", acvp_kem_valid_dk, acvp_kem_valid_c, acvp_kem_valid_k},
                  {"modified-tc88", acvp_kem_modified_dk, acvp_kem_modified_c, acvp_kem_modified_k}};
        for (unsigned i = 0; i < N(kv); i++) {
            line("pq3", "mlkem768-acvp", 0, kv[i].t);
            ULONG dn = unhex_(kv[i].dk, px1, sizeof px1);
            ULONG bn = pqblob_(0x524b4c4d, L"768", px1, dn, mb);  // BCRYPT_MLKEM_PRIVATE_MAGIC
            BH z = ximp(galg(L"ML-KEM", 0), MLKEMPRIVATE, mb, bn, 0);
            kst("import");
            if (z) {
                ULONG cn = unhex_(kv[i].c, px2, sizeof px2);
                ULONG kn = unhex_(kv[i].k, px3, sizeof px3);
                ULONG r = PAT_U32;
                fill(ss2, sizeof ss2, 0xCC);
                G(pDecaps(z, px2, cn, ss2, kn, &r, 0));
                kst("decaps");
                kcb("res", r);
                if (ok()) {
                    kyn("k-same", r == kn && bytes_eq(ss2, px3, kn));
                    kh("secret", ss2, r);
                }
                pDestroyKey(z);
            }
            nl();
        }
    }
}

// ------------------------------------------------------------ case1

// Added in Task 38 slice 3b for the three lines the case's native run r1
// failed (D627): RSA PSS verification with salts past emLen - hLen - 2
// (the case's second pass verified with flags 0 and read a salt of about
// 2^30 from the bytes after a PKCS#1 structure), the ECC blobs of the
// curves whose order is a byte longer than the field (their full exports,
// their re-import and the other widths), and DH keys on RFC 7919's groups
// (the width of the x Windows generates, and which x its private-blob
// import takes, with y as generated, unvalidated, and recomputed as g^x).

static char ckey_[64];

/// `p` followed by `n` in decimal (one buffer: print it at once).
static const char *knum(const char *p, unsigned long long n) {
    unsigned k = 0;
    while (*p && k < 24)
        ckey_[k++] = *p++;
    char d[24];
    unsigned m = 0;
    do {
        d[m++] = (char)('0' + n % 10);
        n /= 10;
    } while (n);
    while (m && k < sizeof ckey_ - 1)
        ckey_[k++] = d[--m];
    ckey_[k] = 0;
    return ckey_;
}

/// `p` followed by `s` (one buffer).
static const char *kcat(const char *p, const char *s) {
    unsigned k = 0;
    while (*p && k < 40)
        ckey_[k++] = *p++;
    while (*s && k < sizeof ckey_ - 1)
        ckey_[k++] = *s++;
    ckey_[k] = 0;
    return ckey_;
}

/// PSS signing with `salt`, then verification of that signature under
/// each salt of `vs`, under flags 0, and of a PKCS#1 v1.5 signature.
static void case1_pss(const char *t, int fx, const WCHAR *alg, ULONG hlen, ULONG salt, const ULONG *vs, unsigned nv) {
    line("case1", "pss-verify", 0, t);
    BH k = fxkey(fx);
    if (!k) {
        out(" missing-fixture\n");
        return;
    }
    static PSS_ ps;
    static PKCS1_ p1;
    ps.pszAlgId = alg;
    ps.cbSalt = salt;
    kd("salt", salt);
    ULONG n = qsign(k, &ps, pattern, hlen, sig1, sizeof sig1, PAD_PSS);
    kst("sign");
    if (n != PAT_U32) {
        for (unsigned i = 0; i < nv; i++) {
            ps.cbSalt = vs[i];
            kver(knum("salt-", vs[i]), k, &ps, pattern, hlen, sig1, n, PAD_PSS);
        }
        ps.cbSalt = salt;
        kver("flags0", k, &ps, pattern, hlen, sig1, n, 0);
        ps.cbSalt = 0x40000000;
        kver("flags0-salt-1073741824", k, &ps, pattern, hlen, sig1, n, 0);
        kver("sig-long-salt-1073741824", k, &ps, pattern, hlen, sig1, n + 1, PAD_PSS);
        kver("hash-long-salt-1073741824", k, &ps, pattern, hlen + 1, sig1, n, PAD_PSS);
        p1.pszAlgId = alg;
        ULONG m = qsign(k, &p1, pattern, hlen, sig2, sizeof sig2, PAD_PKCS1);
        if (m != PAT_U32) {
            ps.cbSalt = 0;
            kver("pkcs1-sig-salt-0", k, &ps, pattern, hlen, sig2, m, PAD_PSS);
            ps.cbSalt = salt + 1;
            kver(knum("pkcs1-sig-salt-", salt + 1), k, &ps, pattern, hlen, sig2, m, PAD_PSS);
            ps.cbSalt = 0x40000000;
            kver("pkcs1-sig-salt-1073741824", k, &ps, pattern, hlen, sig2, m, PAD_PSS);
        }
    }
    nl();
}

/// An ECC blob (magic, cbKey, `np` values of cbKey bytes) re-encoded into
/// `o` with header cbKey `hk`, the coordinates at `cw` bytes and the
/// private scalar (the third value) at `dw`: its length, or 0 when a
/// dropped leading byte is not zero.
static ULONG ecc_rewidth(const unsigned char *in, unsigned np, ULONG hk, ULONG cw, ULONG dw, unsigned char *o) {
    ULONG c = u32at(in + 4);
    put32(o, u32at(in));
    put32(o + 4, hk);
    ULONG at = 8;
    for (unsigned i = 0; i < np; i++) {
        const unsigned char *v = in + 8 + i * c;
        ULONG w = i == 2 ? dw : cw;
        if (w < c) {
            for (ULONG j = 0; j < c - w; j++)
                if (v[j])
                    return 0;
            memcpy(o + at, v + (c - w), w);
        } else {
            fill(o + at, w - c, 0);
            memcpy(o + at + (w - c), v, c);
        }
        at += w;
    }
    return at;
}

/// A key of `alg` on `curve`: its exports in full, their re-import, the
/// other widths (field and order) and a use of each imported key.
static void case1_ecc(const WCHAR *curve, int ecdsa) {
    line("case1", ecdsa ? "ecdsa" : "ecdh", curve, 0);
    BH a = 0;
    G(pOpen(&a, ecdsa ? L"ECDSA" : L"ECDH", 0, 0));
    kst("open");
    if (!ok()) {
        nl();
        return;
    }
    G(pSet(a, L"ECCCurveName", (UCHAR *)curve, wbytes(curve), 0));
    kst("set");
    BH k = PAT_PTR;
    if (ok())
        G(pGenKP(a, &k, 0, 0));
    if (ok() && k != PAT_PTR)
        G(pFin(k, 0));
    kst("fin");
    if (!ok() || k == PAT_PTR) {
        pClose(a, 0);
        nl();
        return;
    }
    unsigned olen = 0;
    unsigned off = order_of(k, &olen);
    ULONG f = off ? u32at(pbuf + 12) : 0;
    kd("field", f);
    kd("order", olen);
    ULONG pn = xexp(k, ECCPUBLIC, eb, sizeof eb);
    kst("export-public");
    ULONG vn = xexp(k, ECCPRIVATE, eb2, sizeof eb2);
    kst("export-private");
    unsigned char *s = sig2;
    ULONG sn = PAT_U32;
    if (ecdsa) {
        sn = qsign(k, 0, pattern, 20, s, 512, 0);
        kst("sign");
        if (sn != PAT_U32)
            kd("sig-len", sn);
    }
    typedef struct {
        const char *t;
        int priv;
        ULONG hk, cw, dw;
    } evar_;
    evar_ vars[8];
    unsigned nvar = 0;
    if (pn != PAT_U32) {
        ULONG c = u32at(eb + 4);
        kd("public-len", pn);
        kd("public-cbkey", c);
        kh("public", eb, pn);
        vars[nvar++] = (evar_){"own-public", 0, c, c, c};
        if (f && olen && f != olen) {
            vars[nvar++] = (evar_){"public-field", 0, f, f, f};
            vars[nvar++] = (evar_){"public-order", 0, olen, olen, olen};
            vars[nvar++] = (evar_){"public-cbkey-order-xy-field", 0, olen, f, f};
        }
    }
    if (vn != PAT_U32) {
        ULONG c = u32at(eb2 + 4);
        kd("private-len", vn);
        kd("private-cbkey", c);
        kh("private", eb2, vn);
        vars[nvar++] = (evar_){"own-private", 1, c, c, c};
        if (f && olen && f != olen) {
            vars[nvar++] = (evar_){"private-field", 1, f, f, f};
            vars[nvar++] = (evar_){"private-order", 1, olen, olen, olen};
            vars[nvar++] = (evar_){"private-xy-field-d-order", 1, f, f, olen};
        }
    }
    for (unsigned i = 0; i < nvar; i++) {
        ULONG n = ecc_rewidth(vars[i].priv ? eb2 : eb, vars[i].priv ? 3 : 2, vars[i].hk, vars[i].cw, vars[i].dw, mb);
        if (!n) {
            ks(vars[i].t, "nonzero-dropped");
            continue;
        }
        BH y = ximp(a, vars[i].priv ? ECCPRIVATE : ECCPUBLIC, mb, n, 0);
        kst(vars[i].t);
        if (y) {
            if (ecdsa && sn != PAT_U32) {
                kver(kcat(vars[i].t, "-verify"), y, 0, pattern, 20, s, sn, 0);
            } else if (!ecdsa) {
                BH z = PAT_PTR;
                G(pAgree(k, y, &z, 0));
                kst(kcat(vars[i].t, "-agree"));
                if (ok() && z != PAT_PTR)
                    pDestroySecret(z);
            }
            destroy(y);
        }
        if (!vars[i].priv) {
            y = ximp(a, ECCPUBLIC, mb, n, NO_KEY_VALIDATION);
            kst(kcat(vars[i].t, "-no-validation"));
            destroy(y);
        }
    }
    pDestroyKey(k);
    pClose(a, 0);
    nl();
}

static unsigned bitlen_(const unsigned char *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (b[i]) {
            unsigned v = b[i], k = 0;
            while (v) {
                k++;
                v >>= 1;
            }
            return (n - i - 1) * 8 + k;
        }
    return 0;
}

static int lt_(const unsigned char *a, const unsigned char *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (a[i] != b[i])
            return a[i] < b[i];
    return 0;
}

static void dec1_(unsigned char *b, unsigned n) {
    for (unsigned i = n; i-- > 0;)
        if (b[i]--)
            break;
}

static void inc1_(unsigned char *b, unsigned n) {
    for (unsigned i = n; i-- > 0;)
        if (++b[i])
            break;
}

/// 2^bits - 1 (ones = 1) or 2^bits (ones = 0) in `n` big-endian bytes.
static void pow2_(unsigned char *b, unsigned n, unsigned bits, int ones) {
    fill(b, n, 0);
    if (ones) {
        for (unsigned i = 0; i < bits; i++)
            b[n - 1 - i / 8] |= (unsigned char)(1u << (i % 8));
    } else {
        b[n - 1 - bits / 8] = (unsigned char)(1u << (bits % 8));
    }
}

static unsigned char cq_[1024], cx_[1024], cy_[1024];

/// DH keys finalized without DHParameters (RFC 7919's groups, D624 item
/// 2): the width of each generated x and whether it is below q = (p-1)/2.
/// For 2048 bits, the first key's private blob imported with other x: as
/// is, without validation and, through an agreement with the public key
/// y = 2 (the raw secret, little-endian, is g^x), with y recomputed.
static void case1_dh(ULONG bits, unsigned nkeys, int imports, const char *tag) {
    line("case1", "dh-default", 0, tag);
    kd("bits", bits);
    BH a = 0;
    G(pOpen(&a, L"DH", 0, 0));
    if (!ok()) {
        kst("open");
        nl();
        return;
    }
    ULONG vn = PAT_U32;
    for (unsigned i = 0; i < nkeys; i++) {
        BH k = PAT_PTR;
        G(pGenKP(a, &k, bits, 0));
        if (ok() && k != PAT_PTR)
            G(pFin(k, 0));
        if (!ok() || k == PAT_PTR) {
            kst(knum("fin-", i));
            continue;
        }
        ULONG n = xexp(k, DHPRIVATE, i ? mb : eb2, sizeof eb2);
        pDestroyKey(k);
        if (n == PAT_U32) {
            kst(knum("export-", i));
            continue;
        }
        const unsigned char *b = i ? mb : eb2;
        ULONG c = u32at(b + 4);
        if (c > sizeof cq_)
            continue;
        if (i == 0) {
            vn = n;
            kd("private-len", n);
            kd("cbkey", c);
            kh("x-0", b + 8 + 3 * c, c);
        }
        // q = p >> 1.
        unsigned cr = 0;
        for (ULONG j = 0; j < c; j++) {
            cq_[j] = (unsigned char)((b[8 + j] >> 1) | cr);
            cr = (b[8 + j] & 1u) << 7;
        }
        kd(knum("xbits-", i), bitlen_(b + 8 + 3 * c, c));
        kyn(knum("x-below-q-", i), lt_(b + 8 + 3 * c, cq_, c));
    }
    if (!imports || vn == PAT_U32) {
        pClose(a, 0);
        nl();
        return;
    }
    ULONG c = u32at(eb2 + 4);
    const unsigned char *p = eb2 + 8;
    unsigned cr = 0;
    for (ULONG j = 0; j < c; j++) {
        cq_[j] = (unsigned char)((p[j] >> 1) | cr);
        cr = (p[j] & 1u) << 7;
    }
    // The peer y = 2: the agreement's secret is 2^x = g^x.
    memcpy(mb, eb2, 8 + 3 * c);
    put32(mb, 0x42504844);
    fill(mb + 8 + 2 * c, c, 0);
    mb[8 + 3 * c - 1] = 2;
    BH peer = ximp(a, DHPUBLIC, mb, 8 + 3 * c, 0);
    kst("peer-y2");
    static const struct {
        const char *t;
        int kind;
        unsigned bits;
    } xs[] = {{"own", 0, 0},          {"x-changed", 1, 0},   {"x1", 2, 0},          {"x2", 3, 0},
              {"x-2e224m1", 4, 224},  {"x-2e225m1", 4, 225}, {"x-2e226m1", 4, 226}, {"x-2e255", 5, 255},
              {"x-2e256m1", 4, 256},  {"x-2e320", 5, 320},   {"x-2e1023", 5, 1023}, {"x-2e2046", 5, 2046},
              {"x-q-minus-1", 6, 0},  {"x-q", 7, 0},         {"x-q-plus-1", 8, 0},  {"x-p-minus-2", 9, 0},
              {"x-p-minus-1", 10, 0}};
    for (unsigned i = 0; i < N(xs); i++) {
        memcpy(cx_, eb2 + 8 + 3 * c, c);
        switch (xs[i].kind) {
        case 1:
            cx_[c - 1] ^= 1;
            break;
        case 2:
        case 3:
            fill(cx_, c, 0);
            cx_[c - 1] = (unsigned char)(xs[i].kind - 1);
            break;
        case 4:
        case 5:
            if (xs[i].bits >= 8 * c)
                continue;
            pow2_(cx_, c, xs[i].bits, xs[i].kind == 4);
            break;
        case 6:
        case 7:
        case 8:
            memcpy(cx_, cq_, c);
            if (xs[i].kind == 6)
                dec1_(cx_, c);
            if (xs[i].kind == 8)
                inc1_(cx_, c);
            break;
        case 9:
        case 10:
            memcpy(cx_, p, c);
            dec1_(cx_, c);
            if (xs[i].kind == 9)
                dec1_(cx_, c);
            break;
        }
        memcpy(mb, eb2, vn);
        memcpy(mb + 8 + 3 * c, cx_, c);
        BH y = ximp(a, DHPRIVATE, mb, vn, 0);
        kst(xs[i].t);
        destroy(y);
        y = ximp(a, DHPRIVATE, mb, vn, NO_KEY_VALIDATION);
        kst(kcat(xs[i].t, "-nv"));
        if (!y || !peer)
            continue;
        BH z = PAT_PTR;
        G(pAgree(y, peer, &z, 0));
        destroy(y);
        if (!ok() || z == PAT_PTR) {
            kst(kcat(xs[i].t, "-agree"));
            continue;
        }
        ULONG r = rawsecret(z, cy_, c);
        pDestroySecret(z);
        if (r == PAT_U32 || r > c) {
            kst(kcat(xs[i].t, "-raw"));
            continue;
        }
        // Little-endian, r bytes: y = its reverse, left-padded to c.
        fill(mb + 8 + 2 * c, c, 0);
        for (ULONG j = 0; j < r; j++)
            mb[8 + 2 * c + (c - 1 - j)] = cy_[j];
        if (xs[i].kind == 0)
            kyn("own-raw-is-y", bytes_eq(mb + 8 + 2 * c, eb2 + 8 + 2 * c, c));
        y = ximp(a, DHPRIVATE, mb, vn, 0);
        kst(kcat(xs[i].t, "-pair"));
        destroy(y);
    }
    destroy(peer);
    pClose(a, 0);
    nl();
}

static void fam_case1(void) {
    if (!need("case1", pSign && pVerify && pAgree && pDerive))
        return;
    static const ULONG s1024[] = {0,   94,    95,         96,         126,        127,        128,       129,
                                  255, 256,   1024,       65536,      0x40000000, 0x7fffffff, 0x80000000, 0xfffffffe,
                                  0xffffffff};
    case1_pss("rsa1024-sha256", FX_RSA1024, L"SHA256", 32, 94, s1024, N(s1024));
    static const ULONG s512h[] = {62, 63, 64, 94, 95, 96, 127, 128, 129};
    case1_pss("rsa1024-sha512", FX_RSA1024, L"SHA512", 64, 62, s512h, N(s512h));
    static const ULONG s2048[] = {222, 223, 224, 254, 255, 256, 257, 512};
    case1_pss("rsa2048-sha256", FX_RSA2048, L"SHA256", 32, 222, s2048, N(s2048));
    static const ULONG s512[] = {30, 31, 32, 62, 63, 64, 65};
    case1_pss("rsa512-sha256", FX_RSA512, L"SHA256", 32, 30, s512, N(s512));
    static const WCHAR *curves[] = {L"secP160k1", L"secP160r1",       L"secP160r2", L"wtls7",
                                    L"wtls9",     L"secP224k1",       L"brainpoolP160r1", L"nistP192"};
    for (unsigned i = 0; i < N(curves); i++) {
        case1_ecc(curves[i], 1);
        case1_ecc(curves[i], 0);
    }
    case1_dh(2048, 8, 1, 0);
    case1_dh(3072, 4, 0, 0);
    case1_dh(4096, 2, 0, 0);
    // Added after r4 (Task 38 slice 3c, D628 item 3): more keys at 4096
    // bits, whose x width r4's two keys leave at 383 or 384 bits.
    case1_dh(4096, 16, 0, "more");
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
                {"pq3", fam_pq3},         {"case1", fam_case1},     {"hazard", fam_hazard}};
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
