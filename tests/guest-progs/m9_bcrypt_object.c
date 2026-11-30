// level: kernel32-only
// link: bcrypt
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 35 (D568 to D578, re-based on build 26100 by D587 to D589):
// bcrypt.dll's nine Task 35 exports and \Device\CNG through ntdll, checked by
// the program itself against Windows 11 24H2's answers in native run r7 of
// m9_bcrypt_probe (GitHub run 46426602169, windows-2025, Windows Server 2025
// build 26100, built from 1ac5ff8;
// docs/m9-evidence/task35-bcrypt-r7-windows/m9_bcrypt_probe/). Every line r7
// shares with r1 (46387874448, the same build) agrees with it (D589). Wine's
// bcrypt is not Windows' 26100 matrix, so there is no golden (D49, D573 item
// 3).
//
// Self-checking, two parts:
// - The matrix replay. MATRIX below holds every record of
//   docs/m9-cng-matrix.tsv (D589 item 1: r7's answers, nothing dropped),
//   copied verbatim; crates/cng's host tests keep the copy equal to the
//   file. For each record the program makes the calls m9_bcrypt_probe made
//   and formats what it sees the way the probe printed it, then compares
//   with the record: enumeration per operation mask (0x80, the key
//   encapsulation class, included) and its buffer layout, providers, opens
//   with every provider and flag case, the names, every pseudo-handle value
//   and the wider sweep (pseudo-wide), every property of every algorithm for
//   a plain, an HMAC and a reusable open (size query, exact, one byte short
//   with nothing written and the size it reports, larger, and the value),
//   the refused properties and what they leave in *pcbResult (prop-status,
//   refuse), the property argument cases, the larger buffers (bigbuf), and
//   every setprop record (chaining modes, sizes, read-only properties,
//   message block and effective key lengths, curves, ChainingMode on every
//   other class, the cSHAKE/KMAC strings, ParameterSetName on the
//   post-quantum handles followed by every property's answer, pseudo- and
//   NULL handles).
// - Families r7 shows outside the matrix (the line named beside each
//   check): BCryptGenRandom (rng-*, rng2-*), the FIPS answer and its key
//   (fips-*), BCryptFreeBuffer(NULL) (freebuf-null), closing (close-*,
//   hazard-*), and NtDeviceIoControlFile on \Device\CNG through ntdll
//   (cng-open-sync-read, cng-ioctl*). The unwritable-buffer case raises
//   0xC0000005 under SEH (rng-edge-0x1000); how many bytes reach the buffer
//   before the fault may differ (D574 item 8) and is not checked.
//
// Recorded minwine differences the checks allow (no build is guarded):
// - After setting curve25519, secP256k1 or brainpoolP256r1, ECCParameters
//   is minwine's STATUS_NOT_IMPLEMENTED (D576 item 2: r7 still shows only
//   its size, 221); those records' params fields are not compared on either
//   side.
// - The records the matrix's bigbuf lines name (on 26100 the seven key
//   derivation algorithms' AlgorithmName, D589 item 9): Windows copies past
//   the value up to the buffer's end, minwine writes only the value (D578);
//   those records' bytes past the value inside the buffer are not compared,
//   their status, size and the bytes past the buffer's end are, for buffers
//   16, 64, 256 and 1024 bytes larger (beyond_tolerated, beyond_bounded).
// - bcryptprimitives.dll is not looked for (D574 item 8).
//
// History: native runs r3 to r6 of earlier versions ran on windows-2022
// (build 20348, the evidence base before D587): r3 (46402791796) and r4
// (46405609977) applied as D577 and D578, r5 (46407551729) and r6
// (46413255276) passed. The 26100 version has not run natively yet.
//
// Each family prints "<family>: ok" or one "FAIL <family> <what> [<record>]
// got <x> want <y> ..." line per failed check, then "m9 bcrypt object:
// pass" (or "fail"); the exit code is the number of failures (at most 255).
// <record> is a matrix record's key fields, or the call's arguments outside
// the matrix (D577 item 3); a check that found bytes written adds the first
// changed offset and the bytes from there. No address, pid or host path is
// printed; random bytes are printed only in a FAIL line.

#include "k32.h"
#include <winternl.h>

#pragma clang diagnostic ignored "-Wunused-function"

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

// bcrypt.h's declarations come with windows.h; the nine functions are
// imported statically from bcrypt.dll.
typedef BCRYPT_HANDLE BH;
typedef BCRYPT_ALGORITHM_IDENTIFIER ALG_ID_;
typedef BCRYPT_PROVIDER_NAME PROV_NAME_;

typedef NTSTATUS(NTAPI *ntopenfile_fn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, ULONG, ULONG);
typedef NTSTATUS(NTAPI *ioctl_fn)(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, ULONG, void *, ULONG, void *, ULONG);
typedef NTSTATUS(NTAPI *ntclose_fn)(HANDLE);
typedef NTSTATUS(NTAPI *openkey_fn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS(NTAPI *qval_fn)(HANDLE, UNICODE_STRING *, ULONG, void *, ULONG, ULONG *);

static ntopenfile_fn pNtOpenFile;
static ioctl_fn pNtIoctl;
static ntclose_fn pNtClose;
static openkey_fn pNtOpenKey;
static qval_fn pNtQueryValue;

#define MS_PRIM L"Microsoft Primitive Provider"
#define PAT_PTR ((void *)0x5A5A5A5A5A5A5A5Aull)
#define PAT_U32 0xA5A5A5A5u
#define ST_BUFFER_TOO_SMALL 0xC0000023u
#define ST_INVALID_HANDLE 0xC0000008u
#define ST_INVALID_PARAMETER 0xC000000Du
#define ST_ACCESS_VIOLATION 0xC0000005u
#define IOCTL_KSEC_RNG 0x390004u
#define IOCTL_KSEC_RNG_REKEY 0x390008u

/// A page that faults: the second of two, made PAGE_NOACCESS.
static unsigned char *edge_;

// ------------------------------------------------------------ calls and checks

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

static int failures, fam_failures;
static const char *fam_;

static void begin(const char *fam) {
    fam_ = fam;
    fam_failures = 0;
}

static void end(void) {
    if (!fam_failures) {
        out(fam_);
        out(": ok\n");
    }
}

/// The record the next failing check belongs to, printed in brackets after
/// its name (D577 item 3): a matrix record's key fields, or a call's
/// arguments; empty where the name alone is the probe's line.
static char rec_[512];
static unsigned recn_;

static void rec_clear(void) {
    recn_ = 0;
    rec_[0] = 0;
}

static void rec_s(const char *s) {
    while (*s && recn_ + 1 < sizeof rec_)
        rec_[recn_++] = *s++;
    rec_[recn_] = 0;
}

static void rec_num(unsigned long long v, int hexa) {
    char b[24];
    int n = 23;
    b[n] = 0;
    do {
        b[--n] = "0123456789abcdef"[hexa ? v % 16 : v % 10];
        v = hexa ? v / 16 : v / 10;
    } while (v);
    if (hexa) {
        b[--n] = 'x';
        b[--n] = '0';
    }
    rec_s(b + n);
}

/// `a` and `b` joined by '-', for a check's sub-name.
static const char *cat(const char *a, const char *b) {
    static char t[160];
    unsigned n = 0;
    for (; *a && n + 2 < sizeof t; a++)
        t[n++] = *a;
    t[n++] = '-';
    for (; *b && n + 1 < sizeof t; b++)
        t[n++] = *b;
    t[n] = 0;
    return t;
}

static void fail_head(const char *what) {
    failures++;
    fam_failures++;
    out("FAIL ");
    out(fam_);
    out(" ");
    out(what);
    if (rec_[0]) {
        out(" [");
        out(rec_);
        out("]");
    }
}

/// `n` bytes as hex pairs.
static void outbytes(const unsigned char *p, unsigned n) {
    static const char d[] = "0123456789abcdef";
    char t[3] = {0, 0, 0};
    for (unsigned i = 0; i < n; i++) {
        t[0] = d[p[i] >> 4];
        t[1] = d[p[i] & 15];
        out(t);
    }
}

/// A numeric check: "FAIL <family> <what> got <x> want <y>" in hex.
static void chk(const char *what, unsigned long long got, unsigned long long want) {
    if (got == want)
        return;
    fail_head(what);
    out(" got ");
    hex(got);
    out(" want ");
    hex(want);
    out("\n");
}

static void chk_true(const char *what, int v) {
    if (v)
        return;
    fail_head(what);
    out(" got no want yes\n");
}

/// The last call's status as the probe prints it: 0x... or exc:0x....
static unsigned long long gst(void) {
    return ge ? 0x100000000ull | ge : (ULONG)gs;
}

// ------------------------------------------------------------ the line buffer

static char lb[16384];
static unsigned ln;

static void lreset(void) {
    ln = 0;
    lb[0] = 0;
}

static void ls(const char *s) {
    while (*s && ln + 1 < sizeof lb)
        lb[ln++] = *s++;
    lb[ln] = 0;
}

static void lc(char c) {
    char t[2] = {c, 0};
    ls(t);
}

static void lhex(unsigned long long v) {
    char b[19];
    int n = 0;
    b[n++] = '0';
    b[n++] = 'x';
    int started = 0;
    for (int i = 15; i >= 0; i--) {
        int d = (v >> (4 * i)) & 15;
        if (d || started || i == 0) {
            b[n++] = "0123456789abcdef"[d];
            started = 1;
        }
    }
    b[n] = 0;
    ls(b);
}

static void ldec(long long v) {
    char b[24];
    int n = 23;
    b[n] = 0;
    unsigned long long u = v < 0 ? (unsigned long long)-v : (unsigned long long)v;
    do {
        b[--n] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    if (v < 0)
        b[--n] = '-';
    ls(b + n);
}

/// A name of `n` units as the probe prints one: printable ASCII as is,
/// anything else (a space and a backslash included) as \uXXXX; "(empty)".
static void lname(const WCHAR *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    if (n == 0)
        ls("(empty)");
    for (unsigned i = 0; i < n; i++) {
        WCHAR c = s[i];
        if (c > 0x20 && c < 0x7f && c != '\\')
            lc((char)c);
        else {
            char t[7] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15], 0};
            ls(t);
        }
    }
}

static unsigned wlen(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static void sp(const char *k) {
    lc(' ');
    ls(k);
    lc('=');
}

static void kd(const char *k, long long v) {
    sp(k);
    ldec(v);
}

static void ks(const char *k, const char *v) {
    sp(k);
    ls(v);
}

static void kyn(const char *k, int v) {
    ks(k, v ? "yes" : "no");
}

static void kst(const char *k) {
    sp(k);
    if (ge) {
        ls("exc:");
        lhex(ge);
    } else
        lhex((ULONG)gs);
}

static void kptr(const char *k, void *p) {
    ks(k, p == PAT_PTR ? "untouched" : p ? "set" : "null");
}

/// At most `n` units: those before the first NUL, then "nul=<index>" or
/// "nul=none".
static void kwz(const char *k, const WCHAR *s, unsigned n) {
    unsigned z = 0;
    while (z < n && s[z])
        z++;
    sp(k);
    lname(s, z);
    if (z < n)
        kd("nul", z);
    else
        ks("nul", "none");
}

/// `s` with the probe's   and \ escapes undone (the matrix
/// generator undoes them in values; keys keep them).
static void unesc(char *s) {
    char *w = s;
    for (char *r = s; *r;) {
        if (r[0] == '\\' && r[1] == 'u' && r[2] == '0' && r[3] == '0' &&
            ((r[4] == '2' && r[5] == '0') || (r[4] == '5' && r[5] == 'c'))) {
            *w++ = r[4] == '2' ? ' ' : '\\';
            r += 6;
        } else
            *w++ = *r++;
    }
    *w = 0;
}

static int seq(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static char want_[16384];

/// Compare the line buffer (without its leading space) with `want`, both
/// with the generator's escapes undone.
static void expect(const char *what, const char *want) {
    unsigned i = 0;
    while (*want && i + 1 < sizeof want_)
        want_[i++] = *want++;
    want_[i] = 0;
    unesc(want_);
    char *got = lb[0] == ' ' ? lb + 1 : lb;
    unesc(got);
    if (seq(got, want_))
        return;
    fail_head(what);
    out(" got ");
    out(got);
    out(" want ");
    out(want_);
    out("\n");
}

// ------------------------------------------------------------ memory helpers

static void fill(void *p, unsigned n, unsigned char v) {
    for (unsigned i = 0; i < n; i++)
        ((volatile unsigned char *)p)[i] = v;
}

static unsigned changed_count(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = 0;
    for (unsigned i = 0; i < n; i++)
        c += p[i] != v;
    return c;
}

/// `n` bytes that must still hold the fill `v`. On failure: how many
/// changed, the first changed offset and up to 32 bytes from there.
static void chk_written(const char *what, const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = changed_count(p, n, v);
    if (!c)
        return;
    unsigned first = 0;
    while (p[first] == v)
        first++;
    fail_head(what);
    out(" got ");
    hex(c);
    out(" want 0x0 first=+");
    dec(first);
    out(" bytes=");
    outbytes(p + first, n - first < 32 ? n - first : 32);
    out("\n");
}

static const char *written(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = changed_count(p, n, v);
    return c == 0 ? "none" : c == n ? "all" : "some";
}

static int same_bytes(const unsigned char *a, const unsigned char *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// "heap=process heapsize=<n>" when `p` is a block of the process heap.
static void kheap(void *p) {
    BOOL v = FALSE;
    __try {
        v = HeapValidate(GetProcessHeap(), 0, p);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        v = FALSE;
    }
    ks("heap", v ? "process" : "other");
    if (v) {
        SIZE_T sz = HeapSize(GetProcessHeap(), 0, p);
        kd("heapsize", sz == (SIZE_T)-1 ? -1 : (long long)sz);
    }
}

static WCHAR wbuf_[4][256];
static unsigned wnext_;

/// An ASCII field as a wide string, with \uXXXX escapes decoded.
static const WCHAR *W(const char *s) {
    WCHAR *w = wbuf_[wnext_++ & 3];
    unsigned n = 0;
    while (*s && n < 255) {
        if (s[0] == '\\' && s[1] == 'u') {
            unsigned v = 0;
            for (int i = 2; i < 6; i++) {
                char c = s[i];
                v = v * 16 + (unsigned)(c >= 'a' ? c - 'a' + 10 : c >= 'A' ? c - 'A' + 10 : c - '0');
            }
            w[n++] = (WCHAR)v;
            s += 6;
        } else
            w[n++] = (WCHAR)*s++;
    }
    w[n] = 0;
    return w;
}

static unsigned long long num(const char *s) {
    unsigned long long v = 0;
    if (s[0] == '0' && s[1] == 'x') {
        for (s += 2; *s; s++)
            v = v * 16 + (unsigned)(*s >= 'a' ? *s - 'a' + 10 : *s - '0');
    } else
        for (; *s >= '0' && *s <= '9'; s++)
            v = v * 10 + (unsigned)(*s - '0');
    return v;
}

static int starts(const char *s, const char *p) {
    while (*p && *s == *p)
        s++, p++;
    return !*p;
}

static unsigned wbytes(const WCHAR *s) {
    return 2 * (wlen(s) + 1);
}

static BH open_alg(const WCHAR *n, ULONG flags) {
    BH h = 0;
    G(BCryptOpenAlgorithmProvider(&h, n, 0, flags));
    return ok() ? h : 0;
}

static __attribute__((aligned(16))) unsigned char pbuf[8192];
static __attribute__((aligned(16))) unsigned char garbage[256];

static ULONG u32at(const unsigned char *p) {
    return (ULONG)p[0] | (ULONG)p[1] << 8 | (ULONG)p[2] << 16 | (ULONG)p[3] << 24;
}

static ULONG_PTR ptrat(const unsigned char *p) {
    ULONG_PTR v = 0;
    for (int i = 7; i >= 0; i--)
        v = v << 8 | p[i];
    return v;
}

static unsigned long long fnv(const unsigned char *p, unsigned n) {
    unsigned long long h = 0xcbf29ce484222325ull;
    for (unsigned i = 0; i < n; i++) {
        h ^= p[i];
        h *= 0x100000001b3ull;
    }
    return h;
}

static void lhexbytes(const unsigned char *p, unsigned n) {
    static const char d[] = "0123456789abcdef";
    for (unsigned i = 0; i < n; i++) {
        lc(d[p[i] >> 4]);
        lc(d[p[i] & 15]);
    }
}

// ------------------------------------------------------------ the matrix

// The rows between BEGIN and END are generated; never edit them by hand.
// After docs/m9-cng-matrix.tsv changes, replace them with the output of
//   awk '!/^#/ { gsub(/\\/, "\\\\"); gsub(/"/, "\\\""); gsub(/\t/, "\\t"); print "    \"" $0 "\"," }' docs/m9-cng-matrix.tsv
// (crates/cng's test the_guest_fixture_embeds_the_matrix checks them).
// BEGIN docs/m9-cng-matrix.tsv
static const char *const MATRIX[] = {
    "alg\t0\tAES\t1\t0x0",
    "alg\t1\t3DES\t1\t0x0",
    "alg\t2\t3DES_112\t1\t0x0",
    "alg\t3\tXTS-AES\t1\t0x0",
    "alg\t4\tDESX\t1\t0x0",
    "alg\t5\tDES\t1\t0x0",
    "alg\t6\tRC2\t1\t0x0",
    "alg\t7\tRC4\t1\t0x0",
    "alg\t8\tCHACHA20_POLY1305\t1\t0x0",
    "alg\t9\tSHA256\t2\t0x0",
    "alg\t10\tSHA384\t2\t0x0",
    "alg\t11\tSHA512\t2\t0x0",
    "alg\t12\tSHA3-256\t2\t0x0",
    "alg\t13\tSHA3-384\t2\t0x0",
    "alg\t14\tSHA3-512\t2\t0x0",
    "alg\t15\tCSHAKE128\t2\t0x0",
    "alg\t16\tCSHAKE256\t2\t0x0",
    "alg\t17\tKMAC128\t2\t0x0",
    "alg\t18\tKMAC256\t2\t0x0",
    "alg\t19\tSHAKE128\t2\t0x0",
    "alg\t20\tSHAKE256\t2\t0x0",
    "alg\t21\tSHA1\t2\t0x0",
    "alg\t22\tMD5\t2\t0x0",
    "alg\t23\tMD4\t2\t0x0",
    "alg\t24\tMD2\t2\t0x0",
    "alg\t25\tAES-GMAC\t2\t0x0",
    "alg\t26\tAES-CMAC\t2\t0x0",
    "alg\t27\tRSA\t3\t0x0",
    "alg\t28\tDH\t4\t0x0",
    "alg\t29\tECDH_P256\t4\t0x0",
    "alg\t30\tECDH_P384\t4\t0x0",
    "alg\t31\tECDH_P521\t4\t0x0",
    "alg\t32\tECDH\t4\t0x0",
    "alg\t33\tRSA_SIGN\t5\t0x0",
    "alg\t34\tECDSA_P256\t5\t0x0",
    "alg\t35\tECDSA_P384\t5\t0x0",
    "alg\t36\tECDSA_P521\t5\t0x0",
    "alg\t37\tECDSA\t5\t0x0",
    "alg\t38\tDSA\t5\t0x0",
    "alg\t39\tML-DSA\t5\t0x0",
    "alg\t40\tComposite-ML-DSA\t5\t0x0",
    "alg\t41\tRNG\t6\t0x0",
    "alg\t42\tFIPS186DSARNG\t6\t0x0",
    "alg\t43\tDUALECRNG\t6\t0x0",
    "alg\t44\tSP800_108_CTR_HMAC\t7\t0x0",
    "alg\t45\tSP800_56A_CONCAT\t7\t0x0",
    "alg\t46\tPBKDF2\t7\t0x0",
    "alg\t47\tCAPI_KDF\t7\t0x0",
    "alg\t48\tTLS1_1_KDF\t7\t0x0",
    "alg\t49\tTLS1_2_KDF\t7\t0x0",
    "alg\t50\tHKDF\t7\t0x0",
    "alg\t51\tML-KEM\t8\t0x0",
    "alg\t52\tComposite-ML-KEM\t8\t0x0",
    "enum\t0x0\t0x0\t53\tAES,3DES,3DES_112,XTS-AES,DESX,DES,RC2,RC4,CHACHA20_POLY1305,SHA256,SHA384,SHA512,SHA3-256,SHA3-384,SHA3-512,CSHAKE128,CSHAKE256,KMAC128,KMAC256,SHAKE128,SHAKE256,SHA1,MD5,MD4,MD2,AES-GMAC,AES-CMAC,RSA,DH,ECDH_P256,ECDH_P384,ECDH_P521,ECDH,RSA_SIGN,ECDSA_P256,ECDSA_P384,ECDSA_P521,ECDSA,DSA,ML-DSA,Composite-ML-DSA,RNG,FIPS186DSARNG,DUALECRNG,SP800_108_CTR_HMAC,SP800_56A_CONCAT,PBKDF2,CAPI_KDF,TLS1_1_KDF,TLS1_2_KDF,HKDF,ML-KEM,Composite-ML-KEM",
    "enum\t0x1\t0x0\t9\tAES,3DES,3DES_112,XTS-AES,DESX,DES,RC2,RC4,CHACHA20_POLY1305",
    "enum\t0x2\t0x0\t18\tSHA256,SHA384,SHA512,SHA3-256,SHA3-384,SHA3-512,CSHAKE128,CSHAKE256,KMAC128,KMAC256,SHAKE128,SHAKE256,SHA1,MD5,MD4,MD2,AES-GMAC,AES-CMAC",
    "enum\t0x4\t0x0\t1\tRSA",
    "enum\t0x8\t0x0\t5\tDH,ECDH_P256,ECDH_P384,ECDH_P521,ECDH",
    "enum\t0x10\t0x0\t8\tRSA_SIGN,ECDSA_P256,ECDSA_P384,ECDSA_P521,ECDSA,DSA,ML-DSA,Composite-ML-DSA",
    "enum\t0x20\t0x0\t3\tRNG,FIPS186DSARNG,DUALECRNG",
    "enum\t0x40\t0x0\t7\tSP800_108_CTR_HMAC,SP800_56A_CONCAT,PBKDF2,CAPI_KDF,TLS1_1_KDF,TLS1_2_KDF,HKDF",
    "enum\t0x7f\t0x0\t51\tAES,3DES,3DES_112,XTS-AES,DESX,DES,RC2,RC4,CHACHA20_POLY1305,SHA256,SHA384,SHA512,SHA3-256,SHA3-384,SHA3-512,CSHAKE128,CSHAKE256,KMAC128,KMAC256,SHAKE128,SHAKE256,SHA1,MD5,MD4,MD2,AES-GMAC,AES-CMAC,RSA,DH,ECDH_P256,ECDH_P384,ECDH_P521,ECDH,RSA_SIGN,ECDSA_P256,ECDSA_P384,ECDSA_P521,ECDSA,DSA,ML-DSA,Composite-ML-DSA,RNG,FIPS186DSARNG,DUALECRNG,SP800_108_CTR_HMAC,SP800_56A_CONCAT,PBKDF2,CAPI_KDF,TLS1_1_KDF,TLS1_2_KDF,HKDF",
    "enum\t0x80\t0x0\t2\tML-KEM,Composite-ML-KEM",
    "enum\t0x100\t0xc000000d\t-\t-",
    "enum\t0xffffffff\t0xc000000d\t-\t-",
    "enum\t0xff\t0x0\t53\tAES,3DES,3DES_112,XTS-AES,DESX,DES,RC2,RC4,CHACHA20_POLY1305,SHA256,SHA384,SHA512,SHA3-256,SHA3-384,SHA3-512,CSHAKE128,CSHAKE256,KMAC128,KMAC256,SHAKE128,SHAKE256,SHA1,MD5,MD4,MD2,AES-GMAC,AES-CMAC,RSA,DH,ECDH_P256,ECDH_P384,ECDH_P521,ECDH,RSA_SIGN,ECDSA_P256,ECDSA_P384,ECDSA_P521,ECDSA,DSA,ML-DSA,Composite-ML-DSA,RNG,FIPS186DSARNG,DUALECRNG,SP800_108_CTR_HMAC,SP800_56A_CONCAT,PBKDF2,CAPI_KDF,TLS1_1_KDF,TLS1_2_KDF,HKDF,ML-KEM,Composite-ML-KEM",
    "enum\t0x81\t0x0\t11\tAES,3DES,3DES_112,XTS-AES,DESX,DES,RC2,RC4,CHACHA20_POLY1305,ML-KEM,Composite-ML-KEM",
    "enum\t0x180\t0xc000000d\t-\t-",
    "enum-case\tenum-mask0x7f-0x1\tst=0xc000000d\tcount=untouched\tlist=untouched",
    "enum-case\tenum-mask0x7f-0x80000000\tst=0xc000000d\tcount=untouched\tlist=untouched",
    "enum-case\tenum-null-count\tst=0xc000000d\tlist=untouched",
    "enum-case\tenum-null-list\tst=0xc000000d",
    "provider\tAES\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\t3DES\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\t3DES_112\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tXTS-AES\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tDESX\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tDES\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tRC2\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tRC4\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tCHACHA20_POLY1305\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHA256\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHA384\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHA512\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHA3-256\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHA3-384\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHA3-512\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tCSHAKE128\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tCSHAKE256\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tKMAC128\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tKMAC256\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHAKE128\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHAKE256\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSHA1\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tMD5\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tMD4\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tMD2\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tAES-GMAC\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tAES-CMAC\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tRSA\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tDH\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDH_P256\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDH_P384\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDH_P521\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDH\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tRSA_SIGN\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDSA_P256\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDSA_P384\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDSA_P521\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tECDSA\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tDSA\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tML-DSA\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tComposite-ML-DSA\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tRNG\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tFIPS186DSARNG\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tDUALECRNG\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSP800_108_CTR_HMAC\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tSP800_56A_CONCAT\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tPBKDF2\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tCAPI_KDF\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tTLS1_1_KDF\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tTLS1_2_KDF\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tHKDF\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tML-KEM\t0x0\t1\tMicrosoft Primitive Provider",
    "provider\tComposite-ML-KEM\t0x0\t1\tMicrosoft Primitive Provider",
    "provider-case\tproviders-lower-aes\tst=0x0\tcount=1\tlist=set\tname=Microsoft Primitive Provider\toff=8\theap=process\theapsize=66",
    "provider-case\tproviders-unknown-NOPE\tst=0xc0000225\tcount=0\tlist=null",
    "provider-case\tproviders-empty-(empty)\tst=0xc000000d\tcount=untouched\tlist=untouched",
    "provider-case\tproviders-null\tst=0xc000000d\tcount=untouched\tlist=untouched",
    "provider-case\tproviders-flags1-AES\tst=0xc000000d\tcount=untouched\tlist=untouched",
    "provider-case\tproviders-flags80000000-AES\tst=0xc000000d\tcount=untouched\tlist=untouched",
    "provider-case\tproviders-null-count\tst=0xc000000d",
    "provider-case\tproviders-null-list\tst=0xc000000d",
    "open\tAES\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\t3DES\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\t3DES_112\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tXTS-AES\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tDESX\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tDES\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tRC2\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tRC4\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tCHACHA20_POLY1305\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHA256\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHA384\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHA512\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHA3-256\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHA3-384\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHA3-512\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tCSHAKE128\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc00000bb\tf10=0xc000000d\tf20=0x0\tf28=0xc00000bb\tf2=0xc000000d\tf4=0xc00000bb\tf40=0xc00000bb\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tCSHAKE256\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc00000bb\tf10=0xc000000d\tf20=0x0\tf28=0xc00000bb\tf2=0xc000000d\tf4=0xc00000bb\tf40=0xc00000bb\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tKMAC128\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc00000bb\tf10=0xc000000d\tf20=0x0\tf28=0xc00000bb\tf2=0xc000000d\tf4=0xc00000bb\tf40=0xc00000bb\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tKMAC256\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc00000bb\tf10=0xc000000d\tf20=0x0\tf28=0xc00000bb\tf2=0xc000000d\tf4=0xc00000bb\tf40=0xc00000bb\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHAKE128\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc00000bb\tf10=0xc000000d\tf20=0x0\tf28=0xc00000bb\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHAKE256\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc00000bb\tf10=0xc000000d\tf20=0x0\tf28=0xc00000bb\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSHA1\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tMD5\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tMD4\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tMD2\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tAES-GMAC\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc00000bb\tf10=0xc000000d\tf20=0x0\tf28=0xc00000bb\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tAES-CMAC\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0x0\tf10=0xc000000d\tf20=0x0\tf28=0x0\tf2=0xc000000d\tf4=0xc00000bb\tf40=0x0\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tRSA\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tDH\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDH_P256\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDH_P384\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDH_P521\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDH\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tRSA_SIGN\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDSA_P256\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDSA_P384\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDSA_P521\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tECDSA\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tDSA\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tML-DSA\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tComposite-ML-DSA\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tRNG\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tFIPS186DSARNG\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tDUALECRNG\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSP800_108_CTR_HMAC\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tSP800_56A_CONCAT\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tPBKDF2\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tCAPI_KDF\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tTLS1_1_KDF\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tTLS1_2_KDF\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tHKDF\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tML-KEM\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open\tComposite-ML-KEM\tnull=0x0\tprim=0x0\tprim-lower=0x0\tpcp=0xc0000225\tunknown=0xc0000225\tout=untouched\tempty=0x0\tf1=0xc000000d\tf8=0xc000000d\tf10=0xc000000d\tf20=0xc000000d\tf28=0xc000000d\tf2=0xc000000d\tf4=0xc000000d\tf40=0xc000000d\tf80=0xc000000d\tf100=0xc000000d\tf9=0xc000000d\tf80000000=0xc000000d",
    "open-case\topen-handles\tdistinct=yes\talign16=yes\tprocess-heap=yes",
    "open-case\topen-name-aes\tst=0xc00000bb\tout=untouched",
    "open-case\topen-name-Aes\tst=0xc00000bb\tout=untouched",
    "open-case\topen-name-AES\\u0020\tst=0xc0000225\tout=untouched",
    "open-case\topen-name-\\u0020AES\tst=0xc0000225\tout=untouched",
    "open-case\topen-name-sha256\tst=0xc00000bb\tout=untouched",
    "open-case\topen-name-Sha256\tst=0xc00000bb\tout=untouched",
    "open-case\topen-name-rng\tst=0xc00000bb\tout=untouched",
    "open-case\topen-name-NOPE\tst=0xc0000225\tout=untouched",
    "open-case\topen-name-(empty)\tst=0xc000000d\tout=untouched",
    "open-case\topen-name-AES\\u0100\tst=0xc0000225\tout=untouched",
    "open-case\topen-name-HMAC\tst=0xc0000225\tout=untouched",
    "open-case\topen-name-SHA256_HMAC\tst=0xc0000225\tout=untouched",
    "open-case\topen-name-ECDH_P256\tst=0x0\tout=set\tname-st=0x0\tname=ECDH_P256\tnul=9",
    "open-case\topen-name-ecdh_p256\tst=0xc00000bb\tout=untouched",
    "open-case\topen-name-RSA_SIGN\tst=0x0\tout=set\tname-st=0x0\tname=RSA_SIGN\tnul=8",
    "open-case\topen-name-DH\tst=0x0\tout=set\tname-st=0x0\tname=DH\tnul=2",
    "open-case\topen-name-XTS-AES\tst=0x0\tout=set\tname-st=0x0\tname=XTS-AES\tnul=7",
    "open-case\topen-name-CHACHA20_POLY1305\tst=0x0\tout=set\tname-st=0x0\tname=CHACHA20_POLY1305\tnul=17",
    "open-case\topen-name-SHA3-256\tst=0x0\tout=set\tname-st=0x0\tname=SHA3-256\tnul=8",
    "open-case\topen-name-AES-GMAC\tst=0x0\tout=set\tname-st=0x0\tname=AES-GMAC\tnul=8",
    "open-case\topen-name-AES-CMAC\tst=0x0\tout=set\tname-st=0x0\tname=AES-CMAC\tnul=8",
    "open-case\topen-name-3DES\tst=0x0\tout=set\tname-st=0x0\tname=3DES\tnul=4",
    "open-case\topen-name-3des_112\tst=0xc00000bb\tout=untouched",
    "open-case\topen-null-alg\tst=0xc000000d\tout=untouched",
    "open-case\topen-null-out\tst=0xc000000d",
    "prop\talg\tAES\tObjectLength\t4\t654",
    "prop\talg\tAES\tAlgorithmName\t8\tAES nul=3",
    "prop\talg\tAES\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tAES\tBlockLength\t4\t16",
    "prop\talg\tAES\tKeyLengths\t12\t128,256,64",
    "prop\talg\tAES\tBlockSizeList\t4\t16",
    "prop\talg\tAES\tChainingMode\t32\tChainingModeCBC nul=15",
    "prop\talg\tAES\tMessageBlockLength\t4\t16",
    "prop\talg\tAES\tPrimitiveType\t4\t1",
    "prop-status\talg\tAES\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\t3DES\tObjectLength\t4\t558",
    "prop\talg\t3DES\tAlgorithmName\t10\t3DES nul=4",
    "prop\talg\t3DES\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\t3DES\tBlockLength\t4\t8",
    "prop\talg\t3DES\tKeyLengths\t12\t192,192,0",
    "prop\talg\t3DES\tBlockSizeList\t4\t8",
    "prop\talg\t3DES\tChainingMode\t32\tChainingModeCBC nul=15",
    "prop\talg\t3DES\tMessageBlockLength\t4\t8",
    "prop\talg\t3DES\tPrimitiveType\t4\t1",
    "prop-status\talg\t3DES\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\t3DES_112\tObjectLength\t4\t542",
    "prop\talg\t3DES_112\tAlgorithmName\t18\t3DES_112 nul=8",
    "prop\talg\t3DES_112\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\t3DES_112\tBlockLength\t4\t8",
    "prop\talg\t3DES_112\tKeyLengths\t12\t128,128,0",
    "prop\talg\t3DES_112\tBlockSizeList\t4\t8",
    "prop\talg\t3DES_112\tChainingMode\t32\tChainingModeCBC nul=15",
    "prop\talg\t3DES_112\tMessageBlockLength\t4\t8",
    "prop\talg\t3DES_112\tPrimitiveType\t4\t1",
    "prop-status\talg\t3DES_112\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tXTS-AES\tObjectLength\t4\t1182",
    "prop\talg\tXTS-AES\tAlgorithmName\t16\tXTS-AES nul=7",
    "prop\talg\tXTS-AES\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tXTS-AES\tBlockLength\t4\t16",
    "prop\talg\tXTS-AES\tKeyLengths\t12\t256,512,128",
    "prop\talg\tXTS-AES\tBlockSizeList\t4\t16",
    "prop\talg\tXTS-AES\tChainingMode\t32\tChainingModeN/A nul=15",
    "prop\talg\tXTS-AES\tMessageBlockLength\t4\t0",
    "prop\talg\tXTS-AES\tPrimitiveType\t4\t1",
    "prop-status\talg\tXTS-AES\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tDESX\tObjectLength\t4\t574",
    "prop\talg\tDESX\tAlgorithmName\t10\tDESX nul=4",
    "prop\talg\tDESX\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tDESX\tBlockLength\t4\t8",
    "prop\talg\tDESX\tKeyLengths\t12\t192,192,0",
    "prop\talg\tDESX\tBlockSizeList\t4\t8",
    "prop\talg\tDESX\tChainingMode\t32\tChainingModeCBC nul=15",
    "prop\talg\tDESX\tMessageBlockLength\t4\t8",
    "prop\talg\tDESX\tPrimitiveType\t4\t1",
    "prop-status\talg\tDESX\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tDES\tObjectLength\t4\t542",
    "prop\talg\tDES\tAlgorithmName\t8\tDES nul=3",
    "prop\talg\tDES\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tDES\tBlockLength\t4\t8",
    "prop\talg\tDES\tKeyLengths\t12\t64,64,0",
    "prop\talg\tDES\tBlockSizeList\t4\t8",
    "prop\talg\tDES\tChainingMode\t32\tChainingModeCBC nul=15",
    "prop\talg\tDES\tMessageBlockLength\t4\t8",
    "prop\talg\tDES\tPrimitiveType\t4\t1",
    "prop-status\talg\tDES\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tRC2\tObjectLength\t4\t414",
    "prop\talg\tRC2\tAlgorithmName\t8\tRC2 nul=3",
    "prop\talg\tRC2\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tRC2\tBlockLength\t4\t8",
    "prop\talg\tRC2\tKeyLengths\t12\t16,128,8",
    "prop\talg\tRC2\tBlockSizeList\t4\t8",
    "prop\talg\tRC2\tChainingMode\t32\tChainingModeCBC nul=15",
    "prop\talg\tRC2\tEffectiveKeyLength\t4\t128",
    "prop\talg\tRC2\tMessageBlockLength\t4\t8",
    "prop\talg\tRC2\tPrimitiveType\t4\t1",
    "prop-status\talg\tRC2\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tRC4\tObjectLength\t4\t654",
    "prop\talg\tRC4\tAlgorithmName\t8\tRC4 nul=3",
    "prop\talg\tRC4\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tRC4\tBlockLength\t4\t1",
    "prop\talg\tRC4\tKeyLengths\t12\t8,512,8",
    "prop\talg\tRC4\tBlockSizeList\t4\t1",
    "prop\talg\tRC4\tChainingMode\t32\tChainingModeN/A nul=15",
    "prop\talg\tRC4\tMessageBlockLength\t4\t1",
    "prop\talg\tRC4\tPrimitiveType\t4\t1",
    "prop-status\talg\tRC4\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tCHACHA20_POLY1305\tObjectLength\t4\t166",
    "prop\talg\tCHACHA20_POLY1305\tAlgorithmName\t36\tCHACHA20_POLY1305 nul=17",
    "prop\talg\tCHACHA20_POLY1305\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tCHACHA20_POLY1305\tBlockLength\t4\t1",
    "prop\talg\tCHACHA20_POLY1305\tKeyLengths\t12\t256,256,0",
    "prop\talg\tCHACHA20_POLY1305\tBlockSizeList\t4\t1",
    "prop\talg\tCHACHA20_POLY1305\tChainingMode\t32\tChainingModeN/A nul=15",
    "prop\talg\tCHACHA20_POLY1305\tAuthTagLength\t12\t16,16,0",
    "prop\talg\tCHACHA20_POLY1305\tMessageBlockLength\t4\t1",
    "prop\talg\tCHACHA20_POLY1305\tPrimitiveType\t4\t1",
    "prop-status\talg\tCHACHA20_POLY1305\t0xc00000bb\tHashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tSHA256\tObjectLength\t4\t326",
    "prop\talg\tSHA256\tAlgorithmName\t14\tSHA256 nul=6",
    "prop\talg\tSHA256\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHA256\tHashDigestLength\t4\t32",
    "prop\talg\tSHA256\tHashBlockLength\t4\t64",
    "prop\talg\tSHA256\tMultiObjectLength\t8\t2676,264",
    "prop\talg\tSHA256\tIsKeyedHash\t4\t0",
    "prop\talg\tSHA256\tIsReusableHash\t4\t0",
    "prop\talg\tSHA256\tPrimitiveType\t4\t2",
    "prop\talg\tSHA256\tHashOIDList\t72\tcount:2 arr-off:16 06096086480165030402010500@48 0609608648016503040201@61",
    "prop-status\talg\tSHA256\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tSHA256\tObjectLength\t4\t422",
    "prop\thmac\tSHA256\tAlgorithmName\t14\tSHA256 nul=6",
    "prop\thmac\tSHA256\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tSHA256\tHashDigestLength\t4\t32",
    "prop\thmac\tSHA256\tHashBlockLength\t4\t64",
    "prop\thmac\tSHA256\tMultiObjectLength\t8\t278,144",
    "prop\thmac\tSHA256\tIsKeyedHash\t4\t1",
    "prop\thmac\tSHA256\tIsReusableHash\t4\t0",
    "prop\thmac\tSHA256\tPrimitiveType\t4\t2",
    "prop\thmac\tSHA256\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tSHA256\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHA256\tObjectLength\t4\t326",
    "prop\treusable\tSHA256\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHA256\tIsReusableHash\t4\t1",
    "prop\talg\tSHA384\tObjectLength\t4\t422",
    "prop\talg\tSHA384\tAlgorithmName\t14\tSHA384 nul=6",
    "prop\talg\tSHA384\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHA384\tHashDigestLength\t4\t48",
    "prop\talg\tSHA384\tHashBlockLength\t4\t128",
    "prop\talg\tSHA384\tMultiObjectLength\t8\t3188,360",
    "prop\talg\tSHA384\tIsKeyedHash\t4\t0",
    "prop\talg\tSHA384\tIsReusableHash\t4\t0",
    "prop\talg\tSHA384\tPrimitiveType\t4\t2",
    "prop\talg\tSHA384\tHashOIDList\t72\tcount:2 arr-off:16 06096086480165030402020500@48 0609608648016503040202@61",
    "prop-status\talg\tSHA384\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tSHA384\tObjectLength\t4\t582",
    "prop\thmac\tSHA384\tAlgorithmName\t14\tSHA384 nul=6",
    "prop\thmac\tSHA384\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tSHA384\tHashDigestLength\t4\t48",
    "prop\thmac\tSHA384\tHashBlockLength\t4\t128",
    "prop\thmac\tSHA384\tMultiObjectLength\t8\t342,240",
    "prop\thmac\tSHA384\tIsKeyedHash\t4\t1",
    "prop\thmac\tSHA384\tIsReusableHash\t4\t0",
    "prop\thmac\tSHA384\tPrimitiveType\t4\t2",
    "prop\thmac\tSHA384\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tSHA384\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHA384\tObjectLength\t4\t422",
    "prop\treusable\tSHA384\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHA384\tIsReusableHash\t4\t1",
    "prop\talg\tSHA512\tObjectLength\t4\t422",
    "prop\talg\tSHA512\tAlgorithmName\t14\tSHA512 nul=6",
    "prop\talg\tSHA512\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHA512\tHashDigestLength\t4\t64",
    "prop\talg\tSHA512\tHashBlockLength\t4\t128",
    "prop\talg\tSHA512\tMultiObjectLength\t8\t3188,360",
    "prop\talg\tSHA512\tIsKeyedHash\t4\t0",
    "prop\talg\tSHA512\tIsReusableHash\t4\t0",
    "prop\talg\tSHA512\tPrimitiveType\t4\t2",
    "prop\talg\tSHA512\tHashOIDList\t72\tcount:2 arr-off:16 06096086480165030402030500@48 0609608648016503040203@61",
    "prop-status\talg\tSHA512\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tSHA512\tObjectLength\t4\t582",
    "prop\thmac\tSHA512\tAlgorithmName\t14\tSHA512 nul=6",
    "prop\thmac\tSHA512\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tSHA512\tHashDigestLength\t4\t64",
    "prop\thmac\tSHA512\tHashBlockLength\t4\t128",
    "prop\thmac\tSHA512\tMultiObjectLength\t8\t342,240",
    "prop\thmac\tSHA512\tIsKeyedHash\t4\t1",
    "prop\thmac\tSHA512\tIsReusableHash\t4\t0",
    "prop\thmac\tSHA512\tPrimitiveType\t4\t2",
    "prop\thmac\tSHA512\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tSHA512\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHA512\tObjectLength\t4\t422",
    "prop\treusable\tSHA512\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHA512\tIsReusableHash\t4\t1",
    "prop\talg\tSHA3-256\tObjectLength\t4\t438",
    "prop\talg\tSHA3-256\tAlgorithmName\t18\tSHA3-256 nul=8",
    "prop\talg\tSHA3-256\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHA3-256\tHashDigestLength\t4\t32",
    "prop\talg\tSHA3-256\tHashBlockLength\t4\t136",
    "prop\talg\tSHA3-256\tMultiObjectLength\t8\t198,240",
    "prop\talg\tSHA3-256\tIsKeyedHash\t4\t0",
    "prop\talg\tSHA3-256\tIsReusableHash\t4\t0",
    "prop\talg\tSHA3-256\tPrimitiveType\t4\t2",
    "prop\talg\tSHA3-256\tHashOIDList\t72\tcount:2 arr-off:16 06096086480165030402080500@48 0609608648016503040208@61",
    "prop-status\talg\tSHA3-256\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tSHA3-256\tObjectLength\t4\t982",
    "prop\thmac\tSHA3-256\tAlgorithmName\t18\tSHA3-256 nul=8",
    "prop\thmac\tSHA3-256\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tSHA3-256\tHashDigestLength\t4\t32",
    "prop\thmac\tSHA3-256\tHashBlockLength\t4\t136",
    "prop\thmac\tSHA3-256\tMultiObjectLength\t8\t710,272",
    "prop\thmac\tSHA3-256\tIsKeyedHash\t4\t1",
    "prop\thmac\tSHA3-256\tIsReusableHash\t4\t0",
    "prop\thmac\tSHA3-256\tPrimitiveType\t4\t2",
    "prop\thmac\tSHA3-256\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tSHA3-256\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHA3-256\tObjectLength\t4\t438",
    "prop\treusable\tSHA3-256\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHA3-256\tIsReusableHash\t4\t1",
    "prop\talg\tSHA3-384\tObjectLength\t4\t438",
    "prop\talg\tSHA3-384\tAlgorithmName\t18\tSHA3-384 nul=8",
    "prop\talg\tSHA3-384\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHA3-384\tHashDigestLength\t4\t48",
    "prop\talg\tSHA3-384\tHashBlockLength\t4\t104",
    "prop\talg\tSHA3-384\tMultiObjectLength\t8\t198,240",
    "prop\talg\tSHA3-384\tIsKeyedHash\t4\t0",
    "prop\talg\tSHA3-384\tIsReusableHash\t4\t0",
    "prop\talg\tSHA3-384\tPrimitiveType\t4\t2",
    "prop\talg\tSHA3-384\tHashOIDList\t72\tcount:2 arr-off:16 06096086480165030402090500@48 0609608648016503040209@61",
    "prop-status\talg\tSHA3-384\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tSHA3-384\tObjectLength\t4\t982",
    "prop\thmac\tSHA3-384\tAlgorithmName\t18\tSHA3-384 nul=8",
    "prop\thmac\tSHA3-384\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tSHA3-384\tHashDigestLength\t4\t48",
    "prop\thmac\tSHA3-384\tHashBlockLength\t4\t104",
    "prop\thmac\tSHA3-384\tMultiObjectLength\t8\t710,272",
    "prop\thmac\tSHA3-384\tIsKeyedHash\t4\t1",
    "prop\thmac\tSHA3-384\tIsReusableHash\t4\t0",
    "prop\thmac\tSHA3-384\tPrimitiveType\t4\t2",
    "prop\thmac\tSHA3-384\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tSHA3-384\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHA3-384\tObjectLength\t4\t438",
    "prop\treusable\tSHA3-384\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHA3-384\tIsReusableHash\t4\t1",
    "prop\talg\tSHA3-512\tObjectLength\t4\t438",
    "prop\talg\tSHA3-512\tAlgorithmName\t18\tSHA3-512 nul=8",
    "prop\talg\tSHA3-512\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHA3-512\tHashDigestLength\t4\t64",
    "prop\talg\tSHA3-512\tHashBlockLength\t4\t72",
    "prop\talg\tSHA3-512\tMultiObjectLength\t8\t198,240",
    "prop\talg\tSHA3-512\tIsKeyedHash\t4\t0",
    "prop\talg\tSHA3-512\tIsReusableHash\t4\t0",
    "prop\talg\tSHA3-512\tPrimitiveType\t4\t2",
    "prop\talg\tSHA3-512\tHashOIDList\t72\tcount:2 arr-off:16 060960864801650304020a0500@48 060960864801650304020a@61",
    "prop-status\talg\tSHA3-512\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tSHA3-512\tObjectLength\t4\t982",
    "prop\thmac\tSHA3-512\tAlgorithmName\t18\tSHA3-512 nul=8",
    "prop\thmac\tSHA3-512\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tSHA3-512\tHashDigestLength\t4\t64",
    "prop\thmac\tSHA3-512\tHashBlockLength\t4\t72",
    "prop\thmac\tSHA3-512\tMultiObjectLength\t8\t710,272",
    "prop\thmac\tSHA3-512\tIsKeyedHash\t4\t1",
    "prop\thmac\tSHA3-512\tIsReusableHash\t4\t0",
    "prop\thmac\tSHA3-512\tPrimitiveType\t4\t2",
    "prop\thmac\tSHA3-512\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tSHA3-512\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHA3-512\tObjectLength\t4\t438",
    "prop\treusable\tSHA3-512\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHA3-512\tIsReusableHash\t4\t1",
    "prop\talg\tCSHAKE128\tObjectLength\t4\t838",
    "prop\talg\tCSHAKE128\tAlgorithmName\t20\tCSHAKE128 nul=9",
    "prop\talg\tCSHAKE128\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tCSHAKE128\tHashDigestLength\t4\t32",
    "prop\talg\tCSHAKE128\tHashBlockLength\t4\t168",
    "prop\talg\tCSHAKE128\tMultiObjectLength\t8\t598,240",
    "prop\talg\tCSHAKE128\tIsKeyedHash\t4\t0",
    "prop\talg\tCSHAKE128\tIsReusableHash\t4\t0",
    "prop\talg\tCSHAKE128\tPrimitiveType\t4\t2",
    "prop\talg\tCSHAKE128\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\talg\tCSHAKE128\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tCSHAKE128\tObjectLength\t4\t838",
    "prop\treusable\tCSHAKE128\tIsKeyedHash\t4\t0",
    "prop\treusable\tCSHAKE128\tIsReusableHash\t4\t1",
    "prop\talg\tCSHAKE256\tObjectLength\t4\t838",
    "prop\talg\tCSHAKE256\tAlgorithmName\t20\tCSHAKE256 nul=9",
    "prop\talg\tCSHAKE256\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tCSHAKE256\tHashDigestLength\t4\t64",
    "prop\talg\tCSHAKE256\tHashBlockLength\t4\t136",
    "prop\talg\tCSHAKE256\tMultiObjectLength\t8\t598,240",
    "prop\talg\tCSHAKE256\tIsKeyedHash\t4\t0",
    "prop\talg\tCSHAKE256\tIsReusableHash\t4\t0",
    "prop\talg\tCSHAKE256\tPrimitiveType\t4\t2",
    "prop\talg\tCSHAKE256\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\talg\tCSHAKE256\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tCSHAKE256\tObjectLength\t4\t838",
    "prop\treusable\tCSHAKE256\tIsKeyedHash\t4\t0",
    "prop\treusable\tCSHAKE256\tIsReusableHash\t4\t1",
    "prop\talg\tKMAC128\tObjectLength\t4\t854",
    "prop\talg\tKMAC128\tAlgorithmName\t16\tKMAC128 nul=7",
    "prop\talg\tKMAC128\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tKMAC128\tHashDigestLength\t4\t32",
    "prop\talg\tKMAC128\tHashBlockLength\t4\t168",
    "prop\talg\tKMAC128\tMultiObjectLength\t8\t614,240",
    "prop\talg\tKMAC128\tIsKeyedHash\t4\t1",
    "prop\talg\tKMAC128\tIsReusableHash\t4\t0",
    "prop\talg\tKMAC128\tPrimitiveType\t4\t2",
    "prop\talg\tKMAC128\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\talg\tKMAC128\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tKMAC128\tObjectLength\t4\t854",
    "prop\treusable\tKMAC128\tIsKeyedHash\t4\t1",
    "prop\treusable\tKMAC128\tIsReusableHash\t4\t1",
    "prop\talg\tKMAC256\tObjectLength\t4\t854",
    "prop\talg\tKMAC256\tAlgorithmName\t16\tKMAC256 nul=7",
    "prop\talg\tKMAC256\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tKMAC256\tHashDigestLength\t4\t64",
    "prop\talg\tKMAC256\tHashBlockLength\t4\t136",
    "prop\talg\tKMAC256\tMultiObjectLength\t8\t614,240",
    "prop\talg\tKMAC256\tIsKeyedHash\t4\t1",
    "prop\talg\tKMAC256\tIsReusableHash\t4\t0",
    "prop\talg\tKMAC256\tPrimitiveType\t4\t2",
    "prop\talg\tKMAC256\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\talg\tKMAC256\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tKMAC256\tObjectLength\t4\t854",
    "prop\treusable\tKMAC256\tIsKeyedHash\t4\t1",
    "prop\treusable\tKMAC256\tIsReusableHash\t4\t1",
    "prop\talg\tSHAKE128\tObjectLength\t4\t438",
    "prop\talg\tSHAKE128\tAlgorithmName\t18\tSHAKE128 nul=8",
    "prop\talg\tSHAKE128\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHAKE128\tHashDigestLength\t4\t32",
    "prop\talg\tSHAKE128\tHashBlockLength\t4\t168",
    "prop\talg\tSHAKE128\tMultiObjectLength\t8\t198,240",
    "prop\talg\tSHAKE128\tIsKeyedHash\t4\t0",
    "prop\talg\tSHAKE128\tIsReusableHash\t4\t0",
    "prop\talg\tSHAKE128\tPrimitiveType\t4\t2",
    "prop\talg\tSHAKE128\tHashOIDList\t72\tcount:2 arr-off:16 060960864801650304020b0500@48 060960864801650304020b@61",
    "prop-status\talg\tSHAKE128\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHAKE128\tObjectLength\t4\t438",
    "prop\treusable\tSHAKE128\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHAKE128\tIsReusableHash\t4\t1",
    "prop\talg\tSHAKE256\tObjectLength\t4\t438",
    "prop\talg\tSHAKE256\tAlgorithmName\t18\tSHAKE256 nul=8",
    "prop\talg\tSHAKE256\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHAKE256\tHashDigestLength\t4\t64",
    "prop\talg\tSHAKE256\tHashBlockLength\t4\t136",
    "prop\talg\tSHAKE256\tMultiObjectLength\t8\t198,240",
    "prop\talg\tSHAKE256\tIsKeyedHash\t4\t0",
    "prop\talg\tSHAKE256\tIsReusableHash\t4\t0",
    "prop\talg\tSHAKE256\tPrimitiveType\t4\t2",
    "prop\talg\tSHAKE256\tHashOIDList\t72\tcount:2 arr-off:16 060960864801650304020c0500@48 060960864801650304020c@61",
    "prop-status\talg\tSHAKE256\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHAKE256\tObjectLength\t4\t438",
    "prop\treusable\tSHAKE256\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHAKE256\tIsReusableHash\t4\t1",
    "prop\talg\tSHA1\tObjectLength\t4\t326",
    "prop\talg\tSHA1\tAlgorithmName\t10\tSHA1 nul=4",
    "prop\talg\tSHA1\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSHA1\tHashDigestLength\t4\t20",
    "prop\talg\tSHA1\tHashBlockLength\t4\t64",
    "prop\talg\tSHA1\tMultiObjectLength\t8\t198,128",
    "prop\talg\tSHA1\tIsKeyedHash\t4\t0",
    "prop\talg\tSHA1\tIsReusableHash\t4\t0",
    "prop\talg\tSHA1\tPrimitiveType\t4\t2",
    "prop\talg\tSHA1\tHashOIDList\t64\tcount:2 arr-off:16 06052b0e03021a0500@48 06052b0e03021a@57",
    "prop-status\talg\tSHA1\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tSHA1\tObjectLength\t4\t422",
    "prop\thmac\tSHA1\tAlgorithmName\t10\tSHA1 nul=4",
    "prop\thmac\tSHA1\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tSHA1\tHashDigestLength\t4\t20",
    "prop\thmac\tSHA1\tHashBlockLength\t4\t64",
    "prop\thmac\tSHA1\tMultiObjectLength\t8\t278,144",
    "prop\thmac\tSHA1\tIsKeyedHash\t4\t1",
    "prop\thmac\tSHA1\tIsReusableHash\t4\t0",
    "prop\thmac\tSHA1\tPrimitiveType\t4\t2",
    "prop\thmac\tSHA1\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tSHA1\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tSHA1\tObjectLength\t4\t326",
    "prop\treusable\tSHA1\tIsKeyedHash\t4\t0",
    "prop\treusable\tSHA1\tIsReusableHash\t4\t1",
    "prop\talg\tMD5\tObjectLength\t4\t310",
    "prop\talg\tMD5\tAlgorithmName\t8\tMD5 nul=3",
    "prop\talg\tMD5\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tMD5\tHashDigestLength\t4\t16",
    "prop\talg\tMD5\tHashBlockLength\t4\t64",
    "prop\talg\tMD5\tMultiObjectLength\t8\t198,112",
    "prop\talg\tMD5\tIsKeyedHash\t4\t0",
    "prop\talg\tMD5\tIsReusableHash\t4\t0",
    "prop\talg\tMD5\tPrimitiveType\t4\t2",
    "prop\talg\tMD5\tHashOIDList\t86\tcount:3 arr-off:16 06082a864886f70d02050500@64 06082a864886f70d0205@76 outside",
    "prop-status\talg\tMD5\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tMD5\tObjectLength\t4\t374",
    "prop\thmac\tMD5\tAlgorithmName\t8\tMD5 nul=3",
    "prop\thmac\tMD5\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tMD5\tHashDigestLength\t4\t16",
    "prop\thmac\tMD5\tHashBlockLength\t4\t64",
    "prop\thmac\tMD5\tMultiObjectLength\t8\t246,128",
    "prop\thmac\tMD5\tIsKeyedHash\t4\t1",
    "prop\thmac\tMD5\tIsReusableHash\t4\t0",
    "prop\thmac\tMD5\tPrimitiveType\t4\t2",
    "prop\thmac\tMD5\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tMD5\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tMD5\tObjectLength\t4\t310",
    "prop\treusable\tMD5\tIsKeyedHash\t4\t0",
    "prop\treusable\tMD5\tIsReusableHash\t4\t1",
    "prop\talg\tMD4\tObjectLength\t4\t310",
    "prop\talg\tMD4\tAlgorithmName\t8\tMD4 nul=3",
    "prop\talg\tMD4\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tMD4\tHashDigestLength\t4\t16",
    "prop\talg\tMD4\tHashBlockLength\t4\t64",
    "prop\talg\tMD4\tMultiObjectLength\t8\t198,112",
    "prop\talg\tMD4\tIsKeyedHash\t4\t0",
    "prop\talg\tMD4\tIsReusableHash\t4\t0",
    "prop\talg\tMD4\tPrimitiveType\t4\t2",
    "prop\talg\tMD4\tHashOIDList\t70\tcount:2 arr-off:16 06082a864886f70d02040500@48 06082a864886f70d0204@60",
    "prop-status\talg\tMD4\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tMD4\tObjectLength\t4\t310",
    "prop\thmac\tMD4\tAlgorithmName\t8\tMD4 nul=3",
    "prop\thmac\tMD4\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tMD4\tHashDigestLength\t4\t16",
    "prop\thmac\tMD4\tHashBlockLength\t4\t64",
    "prop\thmac\tMD4\tMultiObjectLength\t8\t198,112",
    "prop\thmac\tMD4\tIsKeyedHash\t4\t1",
    "prop\thmac\tMD4\tIsReusableHash\t4\t0",
    "prop\thmac\tMD4\tPrimitiveType\t4\t2",
    "prop\thmac\tMD4\tHashOIDList\t70\tcount:2 arr-off:16 06082a864886f70d02040500@48 06082a864886f70d0204@60",
    "prop-status\thmac\tMD4\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tMD4\tObjectLength\t4\t310",
    "prop\treusable\tMD4\tIsKeyedHash\t4\t0",
    "prop\treusable\tMD4\tIsReusableHash\t4\t1",
    "prop\talg\tMD2\tObjectLength\t4\t310",
    "prop\talg\tMD2\tAlgorithmName\t8\tMD2 nul=3",
    "prop\talg\tMD2\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tMD2\tHashDigestLength\t4\t16",
    "prop\talg\tMD2\tHashBlockLength\t4\t16",
    "prop\talg\tMD2\tMultiObjectLength\t8\t198,112",
    "prop\talg\tMD2\tIsKeyedHash\t4\t0",
    "prop\talg\tMD2\tIsReusableHash\t4\t0",
    "prop\talg\tMD2\tPrimitiveType\t4\t2",
    "prop\talg\tMD2\tHashOIDList\t70\tcount:2 arr-off:16 06082a864886f70d02020500@48 06082a864886f70d0202@60",
    "prop-status\talg\tMD2\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tMD2\tObjectLength\t4\t310",
    "prop\thmac\tMD2\tAlgorithmName\t8\tMD2 nul=3",
    "prop\thmac\tMD2\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tMD2\tHashDigestLength\t4\t16",
    "prop\thmac\tMD2\tHashBlockLength\t4\t16",
    "prop\thmac\tMD2\tMultiObjectLength\t8\t198,112",
    "prop\thmac\tMD2\tIsKeyedHash\t4\t1",
    "prop\thmac\tMD2\tIsReusableHash\t4\t0",
    "prop\thmac\tMD2\tPrimitiveType\t4\t2",
    "prop\thmac\tMD2\tHashOIDList\t70\tcount:2 arr-off:16 06082a864886f70d02020500@48 06082a864886f70d0202@60",
    "prop-status\thmac\tMD2\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tMD2\tObjectLength\t4\t310",
    "prop\treusable\tMD2\tIsKeyedHash\t4\t0",
    "prop\treusable\tMD2\tIsReusableHash\t4\t1",
    "prop\talg\tAES-GMAC\tObjectLength\t4\t2918",
    "prop\talg\tAES-GMAC\tAlgorithmName\t18\tAES-GMAC nul=8",
    "prop\talg\tAES-GMAC\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tAES-GMAC\tHashDigestLength\t4\t16",
    "prop\talg\tAES-GMAC\tHashBlockLength\t4\t16",
    "prop\talg\tAES-GMAC\tMultiObjectLength\t8\t2806,112",
    "prop\talg\tAES-GMAC\tIsKeyedHash\t4\t1",
    "prop\talg\tAES-GMAC\tIsReusableHash\t4\t0",
    "prop\talg\tAES-GMAC\tPrimitiveType\t4\t2",
    "prop\talg\tAES-GMAC\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\talg\tAES-GMAC\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tAES-GMAC\tObjectLength\t4\t2918",
    "prop\treusable\tAES-GMAC\tIsKeyedHash\t4\t1",
    "prop\treusable\tAES-GMAC\tIsReusableHash\t4\t1",
    "prop\talg\tAES-CMAC\tObjectLength\t4\t806",
    "prop\talg\tAES-CMAC\tAlgorithmName\t18\tAES-CMAC nul=8",
    "prop\talg\tAES-CMAC\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tAES-CMAC\tHashDigestLength\t4\t16",
    "prop\talg\tAES-CMAC\tHashBlockLength\t4\t16",
    "prop\talg\tAES-CMAC\tMultiObjectLength\t8\t742,64",
    "prop\talg\tAES-CMAC\tIsKeyedHash\t4\t1",
    "prop\talg\tAES-CMAC\tIsReusableHash\t4\t0",
    "prop\talg\tAES-CMAC\tPrimitiveType\t4\t2",
    "prop\talg\tAES-CMAC\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\talg\tAES-CMAC\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\thmac\tAES-CMAC\tObjectLength\t4\t806",
    "prop\thmac\tAES-CMAC\tAlgorithmName\t18\tAES-CMAC nul=8",
    "prop\thmac\tAES-CMAC\tProviderHandle\t8\tsame-as-handle",
    "prop\thmac\tAES-CMAC\tHashDigestLength\t4\t16",
    "prop\thmac\tAES-CMAC\tHashBlockLength\t4\t16",
    "prop\thmac\tAES-CMAC\tMultiObjectLength\t8\t742,64",
    "prop\thmac\tAES-CMAC\tIsKeyedHash\t4\t1",
    "prop\thmac\tAES-CMAC\tIsReusableHash\t4\t0",
    "prop\thmac\tAES-CMAC\tPrimitiveType\t4\t2",
    "prop\thmac\tAES-CMAC\tHashOIDList\t16\tcount:0 arr-off:16",
    "prop-status\thmac\tAES-CMAC\t0xc00000bb\tBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\treusable\tAES-CMAC\tObjectLength\t4\t806",
    "prop\treusable\tAES-CMAC\tIsKeyedHash\t4\t1",
    "prop\treusable\tAES-CMAC\tIsReusableHash\t4\t1",
    "prop\talg\tRSA\tAlgorithmName\t8\tRSA nul=3",
    "prop\talg\tRSA\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tRSA\tKeyLengths\t12\t512,16384,8",
    "prop\talg\tRSA\tPaddingSchemes\t4\t30",
    "prop\talg\tRSA\tPrimitiveType\t4\t3",
    "prop-status\talg\tRSA\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tDH\tAlgorithmName\t6\tDH nul=2",
    "prop\talg\tDH\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tDH\tKeyLengths\t12\t512,4096,8",
    "prop\talg\tDH\tPrimitiveType\t4\t4",
    "prop-status\talg\tDH\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDH_P256\tAlgorithmName\t20\tECDH_P256 nul=9",
    "prop\talg\tECDH_P256\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDH_P256\tKeyLengths\t12\t256,256,0",
    "prop\talg\tECDH_P256\tECCCurveName\t18\tnistP256 nul=8",
    "prop\talg\tECDH_P256\tECCParameters\t221\tlen=221 fnv=0xba1a7080ca736039",
    "prop\talg\tECDH_P256\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDH_P256\tPrimitiveType\t4\t4",
    "prop-status\talg\tECDH_P256\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDH_P384\tAlgorithmName\t20\tECDH_P384 nul=9",
    "prop\talg\tECDH_P384\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDH_P384\tKeyLengths\t12\t384,384,0",
    "prop\talg\tECDH_P384\tECCCurveName\t18\tnistP384 nul=8",
    "prop\talg\tECDH_P384\tECCParameters\t317\tlen=317 fnv=0x325fe4dd71c8955c",
    "prop\talg\tECDH_P384\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDH_P384\tPrimitiveType\t4\t4",
    "prop-status\talg\tECDH_P384\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDH_P521\tAlgorithmName\t20\tECDH_P521 nul=9",
    "prop\talg\tECDH_P521\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDH_P521\tKeyLengths\t12\t521,521,0",
    "prop\talg\tECDH_P521\tECCCurveName\t18\tnistP521 nul=8",
    "prop\talg\tECDH_P521\tECCParameters\t425\tlen=425 fnv=0xda9ed27ac813b3ec",
    "prop\talg\tECDH_P521\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDH_P521\tPrimitiveType\t4\t4",
    "prop-status\talg\tECDH_P521\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDH\tAlgorithmName\t10\tECDH nul=4",
    "prop\talg\tECDH\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDH\tKeyLengths\t12\t112,528,1",
    "prop\talg\tECDH\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDH\tPrimitiveType\t4\t4",
    "prop-status\talg\tECDH\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop-status\talg\tECDH\t0xc000000d\tECCCurveName,ECCParameters\tuntouched",
    "prop\talg\tRSA_SIGN\tAlgorithmName\t18\tRSA_SIGN nul=8",
    "prop\talg\tRSA_SIGN\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tRSA_SIGN\tKeyLengths\t12\t512,16384,8",
    "prop\talg\tRSA_SIGN\tPaddingSchemes\t4\t20",
    "prop\talg\tRSA_SIGN\tPrimitiveType\t4\t5",
    "prop-status\talg\tRSA_SIGN\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDSA_P256\tAlgorithmName\t22\tECDSA_P256 nul=10",
    "prop\talg\tECDSA_P256\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDSA_P256\tKeyLengths\t12\t256,256,0",
    "prop\talg\tECDSA_P256\tECCCurveName\t18\tnistP256 nul=8",
    "prop\talg\tECDSA_P256\tECCParameters\t221\tlen=221 fnv=0xba1a7080ca736039",
    "prop\talg\tECDSA_P256\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDSA_P256\tPrimitiveType\t4\t5",
    "prop-status\talg\tECDSA_P256\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDSA_P384\tAlgorithmName\t22\tECDSA_P384 nul=10",
    "prop\talg\tECDSA_P384\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDSA_P384\tKeyLengths\t12\t384,384,0",
    "prop\talg\tECDSA_P384\tECCCurveName\t18\tnistP384 nul=8",
    "prop\talg\tECDSA_P384\tECCParameters\t317\tlen=317 fnv=0x325fe4dd71c8955c",
    "prop\talg\tECDSA_P384\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDSA_P384\tPrimitiveType\t4\t5",
    "prop-status\talg\tECDSA_P384\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDSA_P521\tAlgorithmName\t22\tECDSA_P521 nul=10",
    "prop\talg\tECDSA_P521\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDSA_P521\tKeyLengths\t12\t521,521,0",
    "prop\talg\tECDSA_P521\tECCCurveName\t18\tnistP521 nul=8",
    "prop\talg\tECDSA_P521\tECCParameters\t425\tlen=425 fnv=0xda9ed27ac813b3ec",
    "prop\talg\tECDSA_P521\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDSA_P521\tPrimitiveType\t4\t5",
    "prop-status\talg\tECDSA_P521\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tECDSA\tAlgorithmName\t12\tECDSA nul=5",
    "prop\talg\tECDSA\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tECDSA\tKeyLengths\t12\t112,528,1",
    "prop\talg\tECDSA\tECCCurveNameList\t1434\tcount:45 arr-off:16 brainpoolP160r1@376 brainpoolP160t1@408 brainpoolP192r1@440 brainpoolP192t1@472 brainpoolP224r1@504 brainpoolP224t1@536 brainpoolP256r1@568 brainpoolP256t1@600 brainpoolP320r1@632 brainpoolP320t1@664 brainpoolP384r1@696 brainpoolP384t1@728 brainpoolP512r1@760 brainpoolP512t1@792 curve25519@824 ec192wapi@846 nistP192@866 nistP224@884 nistP256@902 nistP384@920 nistP521@938 numsP256t1@956 numsP384t1@978 numsP512t1@1000 secP160k1@1022 secP160r1@1042 secP160r2@1062 secP192k1@1082 secP192r1@1102 secP224k1@1122 secP224r1@1142 secP256k1@1162 secP256r1@1182 secP384r1@1202 secP521r1@1222 wtls7@1242 wtls9@1254 wtls12@1266 x962P192v1@1280 x962P192v2@1302 x962P192v3@1324 x962P239v1@1346 x962P239v2@1368 x962P239v3@1390 x962P256v1@1412",
    "prop\talg\tECDSA\tPrimitiveType\t4\t5",
    "prop-status\talg\tECDSA\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop-status\talg\tECDSA\t0xc000000d\tECCCurveName,ECCParameters\tuntouched",
    "prop\talg\tDSA\tAlgorithmName\t8\tDSA nul=3",
    "prop\talg\tDSA\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tDSA\tKeyLengths\t12\t512,3072,64",
    "prop\talg\tDSA\tPrimitiveType\t4\t5",
    "prop-status\talg\tDSA\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tML-DSA\tAlgorithmName\t14\tML-DSA nul=6\tshort=0",
    "prop\talg\tML-DSA\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tML-DSA\tPrimitiveType\t4\t5",
    "prop-status\talg\tML-DSA\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\t0",
    "prop\talg\tComposite-ML-DSA\tAlgorithmName\t34\tComposite-ML-DSA nul=16\tshort=0",
    "prop\talg\tComposite-ML-DSA\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tComposite-ML-DSA\tPrimitiveType\t4\t5",
    "prop-status\talg\tComposite-ML-DSA\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\t0",
    "prop\talg\tRNG\tAlgorithmName\t8\tRNG nul=3",
    "prop\talg\tRNG\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tRNG\tPrimitiveType\t4\t6",
    "prop-status\talg\tRNG\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tFIPS186DSARNG\tAlgorithmName\t28\tFIPS186DSARNG nul=13",
    "prop\talg\tFIPS186DSARNG\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tFIPS186DSARNG\tPrimitiveType\t4\t6",
    "prop-status\talg\tFIPS186DSARNG\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tDUALECRNG\tAlgorithmName\t20\tDUALECRNG nul=9",
    "prop\talg\tDUALECRNG\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tDUALECRNG\tPrimitiveType\t4\t6",
    "prop-status\talg\tDUALECRNG\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tSP800_108_CTR_HMAC\tObjectLength\t4\t702",
    "prop\talg\tSP800_108_CTR_HMAC\tAlgorithmName\t38\tSP800_108_CTR_HMAC nul=18",
    "prop\talg\tSP800_108_CTR_HMAC\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSP800_108_CTR_HMAC\tKeyLengths\t12\t0,16384,8",
    "prop\talg\tSP800_108_CTR_HMAC\tPrimitiveType\t4\t7",
    "prop-status\talg\tSP800_108_CTR_HMAC\t0xc00000bb\tBlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tSP800_56A_CONCAT\tObjectLength\t4\t702",
    "prop\talg\tSP800_56A_CONCAT\tAlgorithmName\t34\tSP800_56A_CONCAT nul=16",
    "prop\talg\tSP800_56A_CONCAT\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tSP800_56A_CONCAT\tKeyLengths\t12\t0,16384,8",
    "prop\talg\tSP800_56A_CONCAT\tPrimitiveType\t4\t7",
    "prop-status\talg\tSP800_56A_CONCAT\t0xc00000bb\tBlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tPBKDF2\tObjectLength\t4\t702",
    "prop\talg\tPBKDF2\tAlgorithmName\t14\tPBKDF2 nul=6",
    "prop\talg\tPBKDF2\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tPBKDF2\tKeyLengths\t12\t0,16384,8",
    "prop\talg\tPBKDF2\tPrimitiveType\t4\t7",
    "prop-status\talg\tPBKDF2\t0xc00000bb\tBlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tCAPI_KDF\tObjectLength\t4\t702",
    "prop\talg\tCAPI_KDF\tAlgorithmName\t18\tCAPI_KDF nul=8",
    "prop\talg\tCAPI_KDF\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tCAPI_KDF\tKeyLengths\t12\t0,16384,8",
    "prop\talg\tCAPI_KDF\tPrimitiveType\t4\t7",
    "prop-status\talg\tCAPI_KDF\t0xc00000bb\tBlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tTLS1_1_KDF\tObjectLength\t4\t702",
    "prop\talg\tTLS1_1_KDF\tAlgorithmName\t22\tTLS1_1_KDF nul=10",
    "prop\talg\tTLS1_1_KDF\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tTLS1_1_KDF\tKeyLengths\t12\t0,16384,8",
    "prop\talg\tTLS1_1_KDF\tPrimitiveType\t4\t7",
    "prop-status\talg\tTLS1_1_KDF\t0xc00000bb\tBlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tTLS1_2_KDF\tObjectLength\t4\t702",
    "prop\talg\tTLS1_2_KDF\tAlgorithmName\t22\tTLS1_2_KDF nul=10",
    "prop\talg\tTLS1_2_KDF\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tTLS1_2_KDF\tKeyLengths\t12\t0,16384,8",
    "prop\talg\tTLS1_2_KDF\tPrimitiveType\t4\t7",
    "prop-status\talg\tTLS1_2_KDF\t0xc00000bb\tBlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tHKDF\tObjectLength\t4\t702",
    "prop\talg\tHKDF\tAlgorithmName\t10\tHKDF nul=4",
    "prop\talg\tHKDF\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tHKDF\tKeyLengths\t12\t0,16384,8",
    "prop\talg\tHKDF\tPrimitiveType\t4\t7",
    "prop-status\talg\tHKDF\t0xc00000bb\tBlockLength,HashDigestLength,HashBlockLength,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMSharedSecretLength,KEMCiphertextLength\tuntouched",
    "prop\talg\tML-KEM\tAlgorithmName\t14\tML-KEM nul=6",
    "prop\talg\tML-KEM\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tML-KEM\tPrimitiveType\t4\t8",
    "prop\talg\tML-KEM\tKEMSharedSecretLength\t4\t32",
    "prop-status\talg\tML-KEM\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMCiphertextLength\t0",
    "prop\talg\tComposite-ML-KEM\tAlgorithmName\t34\tComposite-ML-KEM nul=16",
    "prop\talg\tComposite-ML-KEM\tProviderHandle\t8\tsame-as-handle",
    "prop\talg\tComposite-ML-KEM\tPrimitiveType\t4\t8",
    "prop\talg\tComposite-ML-KEM\tKEMSharedSecretLength\t4\t32",
    "prop-status\talg\tComposite-ML-KEM\t0xc00000bb\tObjectLength,BlockLength,HashDigestLength,HashBlockLength,KeyLengths,KeyLength,KeyObjectLength,KeyStrength,BlockSizeList,ChainingMode,AuthTagLength,EffectiveKeyLength,DHParameters,DSAParameters,ECCCurveName,ECCParameters,ECCCurveNameList,MessageBlockLength,PaddingSchemes,SignatureLength,PublicKeyLength,MultiObjectLength,IsKeyedHash,IsReusableHash,HashOIDList,IV,HkdfHashAlgorithm,HkdfSaltAndFinalize,HkdfPrkAndFinalize,FunctionNameString,CustomizationString,IsIfxTpmWeakKey,PCP_PLATFORM_TYPE,PCP_PROVIDER_VERSION,SecretAgreementParam,ParameterSetName,KEMCiphertextLength\t0",
    "prop-case\tprops-neg-name-AES-NoSuchProperty\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-AES-objectlength\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-AES-OBJECTLENGTH\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-AES-ObjectLength\\u0020\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-AES-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-AES-0x1\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-AES-0x2\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-AES-0x80000000\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-null-cb-AES\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-AES\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-AES\tst=0x0\tcb=4",
    "prop-case\tprops-neg-buf-len0-AES\tst=0xc0000023\tcb=4",
    "prop-case\tprops-neg-name-SHA256-NoSuchProperty\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA256-objectlength\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA256-OBJECTLENGTH\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA256-ObjectLength\\u0020\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA256-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-SHA256-0x1\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-SHA256-0x2\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-SHA256-0x80000000\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-null-cb-SHA256\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-SHA256\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-SHA256\tst=0x0\tcb=4",
    "prop-case\tprops-neg-buf-len0-SHA256\tst=0xc0000023\tcb=4",
    "prop-case\tprops-neg-name-RNG-NoSuchProperty\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RNG-objectlength\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RNG-OBJECTLENGTH\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RNG-ObjectLength\\u0020\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RNG-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-RNG-0x1\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-RNG-0x2\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-RNG-0x80000000\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-null-cb-RNG\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-RNG\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-RNG\tst=0xc00000bb\tcb=untouched",
    "prop-case\tprops-neg-buf-len0-RNG\tst=0xc00000bb\tcb=untouched",
    "prop-case\tprops-neg-name-RSA-NoSuchProperty\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RSA-objectlength\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RSA-OBJECTLENGTH\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RSA-ObjectLength\\u0020\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-RSA-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-RSA-0x1\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-RSA-0x2\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-RSA-0x80000000\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-null-cb-RSA\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-RSA\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-RSA\tst=0xc00000bb\tcb=untouched",
    "prop-case\tprops-neg-buf-len0-RSA\tst=0xc00000bb\tcb=untouched",
    "prop-case\tprops-neg-name-ML-KEM-NoSuchProperty\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-KEM-objectlength\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-KEM-OBJECTLENGTH\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-KEM-ObjectLength\\u0020\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-KEM-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-ML-KEM-0x1\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-flags-ML-KEM-0x2\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-flags-ML-KEM-0x80000000\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-null-cb-ML-KEM\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-ML-KEM\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-ML-KEM\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-buf-len0-ML-KEM\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-name-ML-DSA-NoSuchProperty\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-DSA-objectlength\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-DSA-OBJECTLENGTH\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-DSA-ObjectLength\\u0020\tst=0xc00000bb\tcb=0\tbuf=none",
    "prop-case\tprops-neg-name-ML-DSA-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-ML-DSA-0x1\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-flags-ML-DSA-0x2\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-flags-ML-DSA-0x80000000\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-null-cb-ML-DSA\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-ML-DSA\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-ML-DSA\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-buf-len0-ML-DSA\tst=0xc000000d\tcb=0",
    "prop-case\tprops-neg-name-CHACHA20_POLY1305-NoSuchProperty\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-CHACHA20_POLY1305-objectlength\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-CHACHA20_POLY1305-OBJECTLENGTH\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-CHACHA20_POLY1305-ObjectLength\\u0020\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-CHACHA20_POLY1305-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-CHACHA20_POLY1305-0x1\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-CHACHA20_POLY1305-0x2\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-CHACHA20_POLY1305-0x80000000\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-null-cb-CHACHA20_POLY1305\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-CHACHA20_POLY1305\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-CHACHA20_POLY1305\tst=0x0\tcb=4",
    "prop-case\tprops-neg-buf-len0-CHACHA20_POLY1305\tst=0xc0000023\tcb=4",
    "prop-case\tprops-neg-name-SHA3-256-NoSuchProperty\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA3-256-objectlength\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA3-256-OBJECTLENGTH\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA3-256-ObjectLength\\u0020\tst=0xc00000bb\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-name-SHA3-256-(empty)\tst=0xc000000d\tcb=untouched\tbuf=none",
    "prop-case\tprops-neg-flags-SHA3-256-0x1\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-SHA3-256-0x2\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-flags-SHA3-256-0x80000000\tst=0xc000000d\tcb=untouched",
    "prop-case\tprops-neg-null-cb-SHA3-256\tst=0xc000000d",
    "prop-case\tprops-neg-null-name-SHA3-256\tst=0xc000000d",
    "prop-case\tprops-neg-null-buf-len4-SHA3-256\tst=0x0\tcb=4",
    "prop-case\tprops-neg-buf-len0-SHA3-256\tst=0xc0000023\tcb=4",
    "prop-case\tprops-neg-null-handle\tst=0xc0000008",
    "prop-case\tprops-neg-zeroed-block\tst=0xc0000008",
    "prop-case\tprops-neg-filled-block\tst=0xc0000008",
    "setprop\tmode-AES-ChainingModeCBC\tst=0x0\tread=ChainingModeCBC\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-AES-ChainingModeECB\tst=0x0\tread=ChainingModeECB\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-AES-ChainingModeCFB\tst=0x0\tread=ChainingModeCFB\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-AES-ChainingModeCCM\tst=0x0\tread=ChainingModeCCM\tnul=15\tblock=16\ttag=4,16,2\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-AES-ChainingModeGCM\tst=0x0\tread=ChainingModeGCM\tnul=15\tblock=16\ttag=12,16,1\tkeys=128,256,64\tobjlen=3262",
    "setprop\tmode-AES-ChainingModeN/A\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-AES-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-AES-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-AES-chainingmodecbc\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=128,256,64\tobjlen=654",
    "setprop\tmode-DES-ChainingModeCBC\tst=0x0\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-ChainingModeECB\tst=0x0\tread=ChainingModeECB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-ChainingModeCFB\tst=0x0\tread=ChainingModeCFB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-ChainingModeN/A\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-DES-chainingmodecbc\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=64,64,0\tobjlen=542",
    "setprop\tmode-3DES-ChainingModeCBC\tst=0x0\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-ChainingModeECB\tst=0x0\tread=ChainingModeECB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-ChainingModeCFB\tst=0x0\tread=ChainingModeCFB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-ChainingModeN/A\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES-chainingmodecbc\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=558",
    "setprop\tmode-3DES_112-ChainingModeCBC\tst=0x0\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-ChainingModeECB\tst=0x0\tread=ChainingModeECB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-ChainingModeCFB\tst=0x0\tread=ChainingModeCFB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-ChainingModeN/A\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-3DES_112-chainingmodecbc\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=128,128,0\tobjlen=542",
    "setprop\tmode-DESX-ChainingModeCBC\tst=0x0\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-ChainingModeECB\tst=0x0\tread=ChainingModeECB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-ChainingModeCFB\tst=0x0\tread=ChainingModeCFB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-ChainingModeN/A\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-DESX-chainingmodecbc\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=192,192,0\tobjlen=574",
    "setprop\tmode-RC2-ChainingModeCBC\tst=0x0\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-ChainingModeECB\tst=0x0\tread=ChainingModeECB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-ChainingModeCFB\tst=0x0\tread=ChainingModeCFB\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-ChainingModeN/A\tst=0xc00000bb\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-RC2-chainingmodecbc\tst=0xc000000d\tread=ChainingModeCBC\tnul=15\tblock=8\ttag=0xc00000bb\tkeys=16,128,8\tobjlen=414",
    "setprop\tmode-XTS-AES-ChainingModeCBC\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-ChainingModeECB\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-ChainingModeCFB\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-ChainingModeN/A\tst=0x0\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-XTS-AES-chainingmodecbc\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=16\ttag=0xc00000bb\tkeys=256,512,128\tobjlen=1182",
    "setprop\tmode-RC4-ChainingModeCBC\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-ChainingModeECB\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-ChainingModeCFB\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-ChainingModeN/A\tst=0x0\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tmode-RC4-chainingmodecbc\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=0xc00000bb\tkeys=8,512,8\tobjlen=654",
    "setprop\tsize-AES\tno-nul=0x0\tread=ChainingModeECB\tnul=15\tplus2=0x0\tread=ChainingModeCBC\tnul=15\todd=0x0\tread=ChainingModeECB\tnul=15\tzero=0x0\tnull-0=0xc000000d\tnull-8=0xc000000d\tflags1=0xc000000d\tflags80000000=0xc000000d\tread=ChainingModeCBC\tnul=15",
    "setprop\treadonly-AES-ObjectLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly-AES-BlockLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly-AES-AlgorithmName\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly-AES-KeyLengths\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly-AES-AuthTagLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly-AES-NoSuchProperty\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly-AES-KeyLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly-AES-objectlength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\tmsgblock-setup\tcfb=0x0",
    "setprop\tmsgblock-AES-1\tst=0x0\tread=1",
    "setprop\tmsgblock-AES-16\tst=0x0\tread=16",
    "setprop\tmsgblock-AES-8\tst=0xc000000d\tread=16",
    "setprop\tmsgblock-AES-3\tst=0xc000000d\tread=16",
    "setprop\tmsgblock-AES-0\tst=0xc000000d\tread=16",
    "setprop\tmsgblock-AES-32\tst=0xc000000d\tread=16",
    "setprop\tmsgblock-size2-AES\tst=0xc000000d",
    "setprop\teffkeylen-RC2-40\tst=0x0\tread=40",
    "setprop\teffkeylen-RC2-128\tst=0x0\tread=128",
    "setprop\teffkeylen-RC2-1024\tst=0x0\tread=1024",
    "setprop\teffkeylen-RC2-0\tst=0xc000000d\tread=1024",
    "setprop\teffkeylen-RC2-8\tst=0xc000000d\tread=1024",
    "setprop\teffkeylen-RC2-129\tst=0x0\tread=129",
    "setprop\teffkeylen-RC2-56\tst=0x0\tread=56",
    "setprop\teffkeylen-RC2-16\tst=0x0\tread=16",
    "setprop\teffkeylen-size8-RC2\tst=0xc000000d\tsize2=0xc000000d",
    "setprop\tcurve-ECDH-nistP256\tst=0x0\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH-nistP384\tst=0x0\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDH-nistP521\tst=0x0\tread=nistP521\tnul=8\tkeylen=0xc00000bb\tkeys=521,521,0\tparams=0x0\tparams-cb=425",
    "setprop\tcurve-ECDH-curve25519\tst=0x0\tread=curve25519\tnul=10\tkeylen=0xc00000bb\tkeys=255,255,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH-secP256k1\tst=0x0\tread=secP256k1\tnul=9\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH-brainpoolP256r1\tst=0x0\tread=brainpoolP256r1\tnul=15\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH-NISTP256\tst=0x0\tread=NISTP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH-unknownCurve\tst=0xc000000d\tread=0xc000000d\tkeylen=0xc00000bb\tkeys=112,528,1\tparams=0xc000000d",
    "setprop\tcurve-no-nul-ECDH\tst=0xc000000d\tread=0xc000000d",
    "setprop\tcurve-ECDSA-nistP256\tst=0x0\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDSA-nistP384\tst=0x0\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA-nistP521\tst=0x0\tread=nistP521\tnul=8\tkeylen=0xc00000bb\tkeys=521,521,0\tparams=0x0\tparams-cb=425",
    "setprop\tcurve-ECDSA-curve25519\tst=0xc00000bb\tread=0xc000000d\tkeylen=0xc00000bb\tkeys=112,528,1\tparams=0xc000000d",
    "setprop\tcurve-ECDSA-secP256k1\tst=0x0\tread=secP256k1\tnul=9\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDSA-brainpoolP256r1\tst=0x0\tread=brainpoolP256r1\tnul=15\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDSA-NISTP256\tst=0x0\tread=NISTP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDSA-unknownCurve\tst=0xc000000d\tread=0xc000000d\tkeylen=0xc00000bb\tkeys=112,528,1\tparams=0xc000000d",
    "setprop\tcurve-no-nul-ECDSA\tst=0xc000000d\tread=0xc000000d",
    "setprop\tcurve-ECDH_P256-nistP256\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH_P256-nistP384\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH_P256-nistP521\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH_P256-curve25519\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH_P256-secP256k1\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH_P256-brainpoolP256r1\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH_P256-NISTP256\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-ECDH_P256-unknownCurve\tst=0xc00000bb\tread=nistP256\tnul=8\tkeylen=0xc00000bb\tkeys=256,256,0\tparams=0x0\tparams-cb=221",
    "setprop\tcurve-no-nul-ECDH_P256\tst=0xc00000bb\tread=nistP256\tnul=8",
    "setprop\tcurve-ECDSA_P384-nistP256\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA_P384-nistP384\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA_P384-nistP521\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA_P384-curve25519\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA_P384-secP256k1\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA_P384-brainpoolP256r1\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA_P384-NISTP256\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-ECDSA_P384-unknownCurve\tst=0xc00000bb\tread=nistP384\tnul=8\tkeylen=0xc00000bb\tkeys=384,384,0\tparams=0x0\tparams-cb=317",
    "setprop\tcurve-no-nul-ECDSA_P384\tst=0xc00000bb\tread=nistP384\tnul=8",
    "setprop\tpseudo-AES_CBC\tst=0xc0000022\tread=ChainingModeCBC\tnul=15",
    "setprop\tnull-handle\tst=0xc0000008",
    "setprop\thash-mode-SHA256\tst=0xc0000008",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeCBC\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeECB\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeCFB\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeCCM\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeGCM\tst=0xc00000bb\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeN/A\tst=0x0\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeKWP\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-ChainingModeXYZ\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\tmode-CHACHA20_POLY1305-chainingmodecbc\tst=0xc000000d\tread=ChainingModeN/A\tnul=15\tblock=1\ttag=16,16,0\tkeys=256,256,0\tobjlen=166",
    "setprop\treadonly2-CHACHA20_POLY1305-ObjectLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly2-CHACHA20_POLY1305-BlockLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly2-CHACHA20_POLY1305-AuthTagLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly2-CHACHA20_POLY1305-KeyLengths\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly2-CHACHA20_POLY1305-MessageBlockLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly2-CHACHA20_POLY1305-EffectiveKeyLength\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\treadonly2-CHACHA20_POLY1305-ParameterSetName\tst4=0xc00000bb\tst12=0xc00000bb",
    "setprop\tmode-other-SHA3-256\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-SHA3-384\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-SHA3-512\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-SHAKE128\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-SHAKE256\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-CSHAKE128\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-CSHAKE256\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-KMAC128\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-KMAC256\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-AES-GMAC\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-AES-CMAC\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-MD5\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-RSA\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-DH\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tmode-other-ECDH_P256\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tmode-other-ECDH\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tmode-other-RSA_SIGN\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-ECDSA_P256\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tmode-other-DSA\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tmode-other-ML-DSA\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-Composite-ML-DSA\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-RNG\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tmode-other-PBKDF2\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-HKDF\tst=0xc0000008\tna=0xc0000008\tread=0xc00000bb",
    "setprop\tmode-other-ML-KEM\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tmode-other-Composite-ML-KEM\tst=0xc00000bb\tna=0xc00000bb\tread=0xc00000bb",
    "setprop\tcustom-CSHAKE128\tfn-st=0xc0000008\tfn-read=0xc00000bb\tcs-st=0xc0000008\tcs-read=0xc00000bb\tcs-empty=0xc0000008",
    "setprop\tcustom-CSHAKE256\tfn-st=0xc0000008\tfn-read=0xc00000bb\tcs-st=0xc0000008\tcs-read=0xc00000bb\tcs-empty=0xc0000008",
    "setprop\tcustom-KMAC128\tfn-st=0xc0000008\tfn-read=0xc00000bb\tcs-st=0xc0000008\tcs-read=0xc00000bb\tcs-empty=0xc0000008",
    "setprop\tcustom-KMAC256\tfn-st=0xc0000008\tfn-read=0xc00000bb\tcs-st=0xc0000008\tcs-read=0xc00000bb\tcs-empty=0xc0000008",
    "setprop\tcustom-SHA3-256\tfn-st=0xc0000008\tfn-read=0xc00000bb\tcs-st=0xc0000008\tcs-read=0xc00000bb\tcs-empty=0xc0000008",
    "setprop\tcustom-SHAKE128\tfn-st=0xc0000008\tfn-read=0xc00000bb\tcs-st=0xc0000008\tcs-read=0xc00000bb\tcs-empty=0xc0000008",
    "setprop\tpset-ML-KEM-unset\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-0\tvalue=512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-1\tvalue=768\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-2\tvalue=1024\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-3\tvalue=44\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-4\tvalue=65\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-5\tvalue=87\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-6\tvalue=44-ECDSA-P256-SHA256\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-7\tvalue=65-ECDSA-P256-SHA512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-8\tvalue=65-ECDSA-P384-SHA512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-9\tvalue=87-ECDSA-P384-SHA512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-10\tvalue=768-P256\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-11\tvalue=768-X25519\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-12\tvalue=1024-P384\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-13\tvalue=768-p256\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-14\tvalue=ML-KEM-768\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-15\tvalue=ML-DSA-65\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-16\tvalue=999\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-KEM-17\tvalue=(empty)\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-size-ML-KEM\tvalue=768\tno-nul=0xc000000d\tread=0xc00000bb\todd=0xc000000d\tread=0xc00000bb\tplus2=0xc000000d\tread=0xc00000bb\tzero=0xc000000d\tnull-0=0xc000000d\tflags1=0xc000000d",
    "setprop\tpset-twice-ML-KEM\tfirst=0xc000000d\tsecond=0xc000000d\tread=0xc00000bb\tkem-secret=0xc00000bb\tkem-ciphertext=0xc00000bb\tobjlen=0xc00000bb",
    "setprop\tpset-ML-DSA-unset\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-0\tvalue=512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-1\tvalue=768\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-2\tvalue=1024\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-3\tvalue=44\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-4\tvalue=65\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-5\tvalue=87\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-6\tvalue=44-ECDSA-P256-SHA256\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-7\tvalue=65-ECDSA-P256-SHA512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-8\tvalue=65-ECDSA-P384-SHA512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-9\tvalue=87-ECDSA-P384-SHA512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-10\tvalue=768-P256\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-11\tvalue=768-X25519\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-12\tvalue=1024-P384\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-13\tvalue=768-p256\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-14\tvalue=ML-KEM-768\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-15\tvalue=ML-DSA-65\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-16\tvalue=999\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-ML-DSA-17\tvalue=(empty)\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:14:ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-size-ML-DSA\tvalue=65\tno-nul=0xc0000008\tread=0xc00000bb\todd=0xc0000008\tread=0xc00000bb\tplus2=0xc0000008\tread=0xc00000bb\tzero=0xc000000d\tnull-0=0xc000000d\tflags1=0xc000000d",
    "setprop\tpset-twice-ML-DSA\tfirst=0xc0000008\tsecond=0xc0000008\tread=0xc00000bb\tkem-secret=0xc0000008\tkem-ciphertext=0xc0000008\tobjlen=0xc0000008",
    "setprop\tpset-Composite-ML-KEM-unset\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-0\tvalue=512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-1\tvalue=768\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-2\tvalue=1024\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-3\tvalue=44\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-4\tvalue=65\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-5\tvalue=87\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-6\tvalue=44-ECDSA-P256-SHA256\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-7\tvalue=65-ECDSA-P256-SHA512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-8\tvalue=65-ECDSA-P384-SHA512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-9\tvalue=87-ECDSA-P384-SHA512\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-10\tvalue=768-P256\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-11\tvalue=768-X25519\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-12\tvalue=1024-P384\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-13\tvalue=768-p256\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-14\tvalue=ML-KEM-768\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-15\tvalue=ML-DSA-65\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-16\tvalue=999\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-KEM-17\tvalue=(empty)\tst=0xc000000d\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-KEM\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:8\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=ok:4:32\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-size-Composite-ML-KEM\tvalue=768-P256\tno-nul=0xc000000d\tread=0xc00000bb\todd=0xc000000d\tread=0xc00000bb\tplus2=0xc000000d\tread=0xc00000bb\tzero=0xc000000d\tnull-0=0xc000000d\tflags1=0xc000000d",
    "setprop\tpset-twice-Composite-ML-KEM\tfirst=0xc000000d\tsecond=0xc000000d\tread=0xc00000bb\tkem-secret=0xc00000bb\tkem-ciphertext=0xc00000bb\tobjlen=0xc00000bb",
    "setprop\tpset-Composite-ML-DSA-unset\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-0\tvalue=512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-1\tvalue=768\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-2\tvalue=1024\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-3\tvalue=44\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-4\tvalue=65\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-5\tvalue=87\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-6\tvalue=44-ECDSA-P256-SHA256\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-7\tvalue=65-ECDSA-P256-SHA512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-8\tvalue=65-ECDSA-P384-SHA512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-9\tvalue=87-ECDSA-P384-SHA512\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-10\tvalue=768-P256\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-11\tvalue=768-X25519\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-12\tvalue=1024-P384\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-13\tvalue=768-p256\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-14\tvalue=ML-KEM-768\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-15\tvalue=ML-DSA-65\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-16\tvalue=999\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-Composite-ML-DSA-17\tvalue=(empty)\tst=0xc0000008\tObjectLength=0xc00000bb:0\tAlgorithmName=ok:34:Composite-ML-DSA\tProviderHandle=ok:8:same-as-handle\tBlockLength=0xc00000bb:0\tHashDigestLength=0xc00000bb:0\tHashBlockLength=0xc00000bb:0\tKeyLengths=0xc00000bb:0\tKeyLength=0xc00000bb:0\tKeyObjectLength=0xc00000bb:0\tKeyStrength=0xc00000bb:0\tBlockSizeList=0xc00000bb:0\tChainingMode=0xc00000bb:0\tAuthTagLength=0xc00000bb:0\tEffectiveKeyLength=0xc00000bb:0\tDHParameters=0xc00000bb:0\tDSAParameters=0xc00000bb:0\tECCCurveName=0xc00000bb:0\tECCParameters=0xc00000bb:0\tECCCurveNameList=0xc00000bb:0\tMessageBlockLength=0xc00000bb:0\tPaddingSchemes=0xc00000bb:0\tSignatureLength=0xc00000bb:0\tPublicKeyLength=0xc00000bb:0\tMultiObjectLength=0xc00000bb:0\tIsKeyedHash=0xc00000bb:0\tIsReusableHash=0xc00000bb:0\tPrimitiveType=ok:4:5\tHashOIDList=0xc00000bb:0\tIV=0xc00000bb:0\tHkdfHashAlgorithm=0xc00000bb:0\tHkdfSaltAndFinalize=0xc00000bb:0\tHkdfPrkAndFinalize=0xc00000bb:0\tFunctionNameString=0xc00000bb:0\tCustomizationString=0xc00000bb:0\tIsIfxTpmWeakKey=0xc00000bb:0\tPCP_PLATFORM_TYPE=0xc00000bb:0\tPCP_PROVIDER_VERSION=0xc00000bb:0\tSecretAgreementParam=0xc00000bb:0\tParameterSetName=0xc00000bb:0\tKEMSharedSecretLength=0xc00000bb:0\tKEMCiphertextLength=0xc00000bb:0",
    "setprop\tpset-size-Composite-ML-DSA\tvalue=65-ECDSA-P256-SHA512\tno-nul=0xc0000008\tread=0xc00000bb\todd=0xc0000008\tread=0xc00000bb\tplus2=0xc0000008\tread=0xc00000bb\tzero=0xc000000d\tnull-0=0xc000000d\tflags1=0xc000000d",
    "setprop\tpset-twice-Composite-ML-DSA\tfirst=0xc0000008\tsecond=0xc0000008\tread=0xc00000bb\tkem-secret=0xc0000008\tkem-ciphertext=0xc0000008\tobjlen=0xc0000008",
    "setprop\tpset-other-AES\tst=0xc00000bb",
    "setprop\tpset-other-SHA256\tst=0xc0000008",
    "setprop\tpset-other-RSA\tst=0xc0000008",
    "setprop\tpset-other-ECDH_P256\tst=0xc00000bb",
    "setprop\tpset-other-ECDSA_P256\tst=0xc00000bb",
    "setprop\tpset-other-RNG\tst=0xc00000bb",
    "setprop\tpset-other-HKDF\tst=0xc0000008",
    "setprop\tpset-pseudo-0x471\tst=0xc0000022\tread=0xc00000bb",
    "setprop\tpset-pseudo-0x481\tst=0xc0000022\tread=0xc00000bb",
    "setprop\tpset-pseudo-0x491\tst=0xc0000022\tread=0xc00000bb",
    "setprop\tpset-pseudo-0x4a1\tst=0xc0000022\tread=0xc00000bb",
    "pseudo\t0x1\tname-st=0x0\tname=MD2\tnul=3\tobjlen=310\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x11\tname-st=0x0\tname=MD4\tnul=3\tobjlen=310\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x21\tname-st=0x0\tname=MD5\tnul=3\tobjlen=310\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x31\tname-st=0x0\tname=SHA1\tnul=4\tobjlen=326\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x41\tname-st=0x0\tname=SHA256\tnul=6\tobjlen=326\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x51\tname-st=0x0\tname=SHA384\tnul=6\tobjlen=422\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x61\tname-st=0x0\tname=SHA512\tnul=6\tobjlen=422\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x71\tname-st=0x0\tname=RC4\tnul=3\tobjlen=654\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x81\tname-st=0x0\tname=RNG\tnul=3\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x91\tname-st=0x0\tname=MD5\tnul=3\tobjlen=374\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0xa1\tname-st=0x0\tname=SHA1\tnul=4\tobjlen=422\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0xb1\tname-st=0x0\tname=SHA256\tnul=6\tobjlen=422\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0xc1\tname-st=0x0\tname=SHA384\tnul=6\tobjlen=582\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0xd1\tname-st=0x0\tname=SHA512\tnul=6\tobjlen=582\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0xe1\tname-st=0x0\tname=RSA\tnul=3\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0xf1\tname-st=0x0\tname=ECDSA\tnul=5\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x101\tname-st=0x0\tname=AES-CMAC\tnul=8\tobjlen=806\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x111\tname-st=0x0\tname=AES-GMAC\tnul=8\tobjlen=2918\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x121\tname-st=0x0\tname=MD2\tnul=3\tobjlen=310\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x131\tname-st=0x0\tname=MD4\tnul=3\tobjlen=310\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x141\tname-st=0x0\tname=3DES\tnul=4\tobjlen=558\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x151\tname-st=0x0\tname=3DES\tnul=4\tobjlen=558\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x161\tname-st=0x0\tname=3DES\tnul=4\tobjlen=558\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x171\tname-st=0x0\tname=3DES_112\tnul=8\tobjlen=542\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x181\tname-st=0x0\tname=3DES_112\tnul=8\tobjlen=542\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x191\tname-st=0x0\tname=3DES_112\tnul=8\tobjlen=542\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x1a1\tname-st=0x0\tname=AES\tnul=3\tobjlen=654\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x1b1\tname-st=0x0\tname=AES\tnul=3\tobjlen=654\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x1c1\tname-st=0x0\tname=AES\tnul=3\tobjlen=654\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x1d1\tname-st=0x0\tname=AES\tnul=3\tobjlen=654\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x1e1\tname-st=0x0\tname=AES\tnul=3\tobjlen=3262\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x1f1\tname-st=0x0\tname=DES\tnul=3\tobjlen=542\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x201\tname-st=0x0\tname=DES\tnul=3\tobjlen=542\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x211\tname-st=0x0\tname=DES\tnul=3\tobjlen=542\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x221\tname-st=0x0\tname=DESX\tnul=4\tobjlen=574\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x231\tname-st=0x0\tname=DESX\tnul=4\tobjlen=574\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x241\tname-st=0x0\tname=DESX\tnul=4\tobjlen=574\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x251\tname-st=0x0\tname=RC2\tnul=3\tobjlen=414\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x261\tname-st=0x0\tname=RC2\tnul=3\tobjlen=414\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x271\tname-st=0x0\tname=RC2\tnul=3\tobjlen=414\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x281\tname-st=0x0\tname=DH\tnul=2\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x291\tname-st=0x0\tname=ECDH\tnul=4\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x2a1\tname-st=0x0\tname=ECDH_P256\tnul=9\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x2b1\tname-st=0x0\tname=ECDH_P384\tnul=9\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x2c1\tname-st=0x0\tname=ECDH_P521\tnul=9\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x2d1\tname-st=0x0\tname=DSA\tnul=3\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x2e1\tname-st=0x0\tname=ECDSA_P256\tnul=10\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x2f1\tname-st=0x0\tname=ECDSA_P384\tnul=10\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x301\tname-st=0x0\tname=ECDSA_P521\tnul=10\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x311\tname-st=0x0\tname=RSA_SIGN\tnul=8\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x321\tname-st=0x0\tname=CAPI_KDF\tnul=8\tobjlen=702\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x331\tname-st=0x0\tname=PBKDF2\tnul=6\tobjlen=702\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x341\tname-st=0x0\tname=SP800_108_CTR_HMAC\tnul=18\tobjlen=702\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x351\tname-st=0x0\tname=SP800_56A_CONCAT\tnul=16\tobjlen=702\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x361\tname-st=0x0\tname=TLS1_1_KDF\tnul=10\tobjlen=702\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x371\tname-st=0x0\tname=TLS1_2_KDF\tnul=10\tobjlen=702\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x381\tname-st=0x0\tname=XTS-AES\tnul=7\tobjlen=1182\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x391\tname-st=0x0\tname=HKDF\tnul=4\tobjlen=702\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x3a1\tname-st=0x0\tname=CHACHA20_POLY1305\tnul=17\tobjlen=166\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x3b1\tname-st=0x0\tname=SHA3-256\tnul=8\tobjlen=438\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x3c1\tname-st=0x0\tname=SHA3-384\tnul=8\tobjlen=438\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x3d1\tname-st=0x0\tname=SHA3-512\tnul=8\tobjlen=438\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x3e1\tname-st=0x0\tname=SHA3-256\tnul=8\tobjlen=982\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x3f1\tname-st=0x0\tname=SHA3-384\tnul=8\tobjlen=982\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x401\tname-st=0x0\tname=SHA3-512\tnul=8\tobjlen=982\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x411\tname-st=0x0\tname=CSHAKE128\tnul=9\tobjlen=838\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x421\tname-st=0x0\tname=CSHAKE256\tnul=9\tobjlen=838\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x431\tname-st=0x0\tname=KMAC128\tnul=7\tobjlen=854\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x441\tname-st=0x0\tname=KMAC256\tnul=7\tobjlen=854\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x451\tname-st=0x0\tname=SHAKE128\tnul=8\tobjlen=438\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x461\tname-st=0x0\tname=SHAKE256\tnul=8\tobjlen=438\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x471\tname-st=0x0\tname=ML-DSA\tnul=6\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x481\tname-st=0x0\tname=ML-KEM\tnul=6\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x491\tname-st=0x0\tname=Composite-ML-DSA\tnul=16\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x4a1\tname-st=0x0\tname=Composite-ML-KEM\tnul=16\tobjlen=0xc00000bb\tprov-st=0x0\tprov=other\tclose=0xc0000008\tafter-close=0x0\tclose-f1=0xc0000008",
    "pseudo\t0x4b1\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x4c1\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x4d1\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x4e1\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x4f1\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x501\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x2\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0x3\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0x8\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0xf\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0x10\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0x12\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0x20\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0x22\tname-st=exc:0xc0000005\tobjlen=exc:0xc0000005",
    "pseudo\t0x100000041\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x1001\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0xfff1\tname-st=0xc0000008\tobjlen=0xc0000008",
    "pseudo\t0x10001\tname-st=0xc0000008\tobjlen=0xc0000008",
    "refuse\tML-KEM-ObjectLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tML-KEM-KeyLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tML-KEM-ParameterSetName\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tML-KEM-NoSuchProperty\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tML-DSA-ObjectLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tML-DSA-KeyLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tML-DSA-ParameterSetName\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tML-DSA-NoSuchProperty\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-KEM-ObjectLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-KEM-KeyLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-KEM-ParameterSetName\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-KEM-NoSuchProperty\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-DSA-ObjectLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-DSA-KeyLength\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-DSA-ParameterSetName\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tComposite-ML-DSA-NoSuchProperty\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0\tbuf4-written=none\tbuf0=0xc000000d:0",
    "refuse\tAES-ObjectLength\tnull=0x0:4\tbuf4=0x0:4\tbuf4-written=some\tbuf0=0xc0000023:4",
    "refuse\tAES-KeyLength\tnull=0xc00000bb:untouched\tbuf4=0xc00000bb:untouched\tbuf4-written=none\tbuf0=0xc00000bb:untouched",
    "refuse\tAES-ParameterSetName\tnull=0xc00000bb:untouched\tbuf4=0xc00000bb:untouched\tbuf4-written=none\tbuf0=0xc00000bb:untouched",
    "refuse\tAES-NoSuchProperty\tnull=0xc00000bb:untouched\tbuf4=0xc00000bb:untouched\tbuf4-written=none\tbuf0=0xc00000bb:untouched",
    "refuse\tSHA3-256-ObjectLength\tnull=0x0:4\tbuf4=0x0:4\tbuf4-written=some\tbuf0=0xc0000023:4",
    "refuse\tSHA3-256-KeyLength\tnull=0xc00000bb:untouched\tbuf4=0xc00000bb:untouched\tbuf4-written=none\tbuf0=0xc00000bb:untouched",
    "refuse\tSHA3-256-ParameterSetName\tnull=0xc00000bb:untouched\tbuf4=0xc00000bb:untouched\tbuf4-written=none\tbuf0=0xc00000bb:untouched",
    "refuse\tSHA3-256-NoSuchProperty\tnull=0xc00000bb:untouched\tbuf4=0xc00000bb:untouched\tbuf4-written=none\tbuf0=0xc00000bb:untouched",
    "refuse\tpseudo-0x471\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0",
    "refuse\tpseudo-0x481\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0",
    "refuse\tpseudo-0x491\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0",
    "refuse\tpseudo-0x4a1\tnull=0xc00000bb:0\tbuf4=0xc00000bb:0",
    "bigbuf\talg-SP800_108_CTR_HMAC-AlgorithmName\tsize=38\te16=0x0:38:16:0\te64=0x0:38:64:0\te256=0x0:38:254:0\te1024=0x0:38:1022:0",
    "bigbuf\talg-SP800_56A_CONCAT-AlgorithmName\tsize=34\te16=0x0:34:16:0\te64=0x0:34:64:0\te256=0x0:34:256:0\te1024=0x0:34:1024:0",
    "bigbuf\talg-PBKDF2-AlgorithmName\tsize=14\te16=0x0:14:16:0\te64=0x0:14:64:0\te256=0x0:14:256:0\te1024=0x0:14:1022:0",
    "bigbuf\talg-CAPI_KDF-AlgorithmName\tsize=18\te16=0x0:18:16:0\te64=0x0:18:64:0\te256=0x0:18:256:0\te1024=0x0:18:1022:0",
    "bigbuf\talg-TLS1_1_KDF-AlgorithmName\tsize=22\te16=0x0:22:16:0\te64=0x0:22:64:0\te256=0x0:22:256:0\te1024=0x0:22:1022:0",
    "bigbuf\talg-TLS1_2_KDF-AlgorithmName\tsize=22\te16=0x0:22:16:0\te64=0x0:22:64:0\te256=0x0:22:256:0\te1024=0x0:22:1022:0",
    "bigbuf\talg-HKDF-AlgorithmName\tsize=10\te16=0x0:10:16:0\te64=0x0:10:64:0\te256=0x0:10:256:0\te1024=0x0:10:1024:0",
    "bigbuf\tsummary\trecords=501\tclean=494",
    "pseudo-wide\tsummary\tfirst=0x511\tlast=0x2001\tstep=0x10\tvalues=432\tinvalid-handle=432",
    "prop-case\tprops-neg-unmapped\tst=exc:0xc0000005",
};
// END docs/m9-cng-matrix.tsv

static char row_[16384];
static char *f_[96];
static int nf_;

static void split(const char *r) {
    unsigned i = 0;
    while (r[i] && i + 1 < sizeof row_) {
        row_[i] = r[i];
        i++;
    }
    row_[i] = 0;
    nf_ = 0;
    f_[nf_++] = row_;
    for (char *p = row_; *p; p++)
        if (*p == '\t' && nf_ < 96) {
            *p = 0;
            f_[nf_++] = p + 1;
        }
}

/// The record's fields from `from` on, joined by spaces.
static const char *rest(int from) {
    static char b[16384];
    unsigned n = 0;
    for (int i = from; i < nf_; i++) {
        if (i > from && n + 1 < sizeof b)
            b[n++] = ' ';
        for (const char *s = f_[i]; *s && n + 1 < sizeof b; s++)
            b[n++] = *s;
    }
    b[n] = 0;
    return b;
}

#define MAXALG 64
static const char *alg_names[MAXALG];
static unsigned alg_classes[MAXALG];
static unsigned nalg;

// ------------------------------------------------------------ enum

static void r_enum(void) {
    ULONG mask = (ULONG)num(f_[1]);
    ULONG count = PAT_U32;
    ALG_ID_ *list = (ALG_ID_ *)PAT_PTR;
    G(BCryptEnumAlgorithms(mask, &count, &list, 0));
    lreset();
    if (!ok()) {
        if (ge) {
            ls("exc:");
            lhex(ge);
        } else
            lhex((ULONG)gs);
        ls(" - -");
        expect(f_[1], rest(2));
        chk("enum-untouched", count == PAT_U32 && list == PAT_PTR, 1);
        return;
    }
    // The names, in order.
    static char names[2048];
    unsigned nn = 0, shown = 0;
    ULONG_PTR base = (ULONG_PTR)list, next = base + 16ull * count;
    int layout = 1;
    for (ULONG i = 0; i < count; i++) {
        const WCHAR *w = list[i].pszName;
        layout &= (ULONG_PTR)w == next && list[i].dwFlags == 0;
        next += 2ull * (wlen(w) + 1);
        char a[64];
        unsigned k = 0;
        for (; w[k] && k < 63; k++)
            a[k] = (char)w[k];
        a[k] = 0;
        if (shown++ && nn + 1 < sizeof names)
            names[nn++] = ',';
        for (unsigned j = 0; a[j] && nn + 1 < sizeof names; j++)
            names[nn++] = a[j];
        unsigned c = 0;
        for (unsigned j = 0; j < nalg; j++)
            if (seq(alg_names[j], a))
                c = alg_classes[j];
        layout &= c == list[i].dwClass;
    }
    names[nn] = 0;
    lhex(0);
    lc(' ');
    ldec(shown);
    lc(' ');
    ls(names);
    expect(f_[1], rest(2));
    // enum-mask*-layout: identifiers, then the names in order, nothing
    // between or after; a process-heap block of exactly that size.
    chk_true("enum-layout", layout);
    BOOL v = HeapValidate(GetProcessHeap(), 0, list);
    chk_true("enum-heap", v);
    if (v)
        chk("enum-heapsize", HeapSize(GetProcessHeap(), 0, list), next - base);
    BCryptFreeBuffer(list);
}

static void r_enum_case(void) {
    const char *k = f_[1];
    ULONG count = PAT_U32;
    ALG_ID_ *list = (ALG_ID_ *)PAT_PTR;
    lreset();
    if (seq(k, "enum-mask0x7f-0x1") || seq(k, "enum-mask0x7f-0x80000000")) {
        G(BCryptEnumAlgorithms(0x7f, &count, &list, seq(k, "enum-mask0x7f-0x1") ? 1 : 0x80000000u));
        kst("st");
        ks("count", count == PAT_U32 ? "untouched" : "set");
        kptr("list", list);
    } else if (seq(k, "enum-null-count")) {
        G(BCryptEnumAlgorithms(0, 0, &list, 0));
        kst("st");
        kptr("list", list);
    } else {
        G(BCryptEnumAlgorithms(0, &count, 0, 0));
        kst("st");
    }
    if (ok() && list != PAT_PTR && list)
        BCryptFreeBuffer(list);
    expect(k, rest(2));
}

// ------------------------------------------------------------ providers

/// BCryptEnumProviders as prov_one printed it.
static void prov_line(const WCHAR *alg, ULONG flags, int full) {
    ULONG count = PAT_U32;
    PROV_NAME_ *list = (PROV_NAME_ *)PAT_PTR;
    G(BCryptEnumProviders(alg, &count, &list, flags));
    lreset();
    if (!full) {
        // A `provider` record: status, count, names.
        lhex(gst());
        lc(' ');
        ldec(count == PAT_U32 ? -1 : (long long)count);
        if (ok() && list && list != PAT_PTR) {
            for (ULONG i = 0; i < count && i < 8; i++) {
                lc(' ');
                lname(list[i].pszProviderName, wlen(list[i].pszProviderName));
                chk("provider-off", (ULONG_PTR)list[i].pszProviderName - (ULONG_PTR)list, 8);
            }
            BOOL v = HeapValidate(GetProcessHeap(), 0, list);
            chk_true("provider-heap", v);
            if (v)
                chk("provider-heapsize", HeapSize(GetProcessHeap(), 0, list), 66);
            BCryptFreeBuffer(list);
        }
        return;
    }
    kst("st");
    if (count == PAT_U32)
        ks("count", "untouched");
    else
        kd("count", count);
    kptr("list", (void *)list);
    if (ok() && list && list != PAT_PTR) {
        for (ULONG i = 0; i < count && i < 8; i++) {
            sp("name");
            lname(list[i].pszProviderName, wlen(list[i].pszProviderName));
            kd("off", (long long)((ULONG_PTR)list[i].pszProviderName - (ULONG_PTR)list));
        }
        kheap(list);
        BCryptFreeBuffer(list);
    }
}

static void r_provider(void) {
    prov_line(W(f_[1]), 0, 0);
    expect(f_[1], rest(2));
}

static void r_provider_case(void) {
    const char *k = f_[1];
    if (seq(k, "providers-null-count") || seq(k, "providers-null-list")) {
        ULONG count = PAT_U32;
        PROV_NAME_ *list = (PROV_NAME_ *)PAT_PTR;
        if (seq(k, "providers-null-count"))
            G(BCryptEnumProviders(L"AES", 0, &list, 0));
        else
            G(BCryptEnumProviders(L"AES", &count, 0, 0));
        lreset();
        kst("st");
        if (ok() && list != PAT_PTR && list)
            BCryptFreeBuffer(list);
    } else if (seq(k, "providers-lower-aes"))
        prov_line(L"aes", 0, 1);
    else if (seq(k, "providers-unknown-NOPE"))
        prov_line(L"NOPE", 0, 1);
    else if (seq(k, "providers-empty-(empty)"))
        prov_line(L"", 0, 1);
    else if (seq(k, "providers-null"))
        prov_line(0, 0, 1);
    else if (seq(k, "providers-flags1-AES"))
        prov_line(L"AES", 1, 1);
    else
        prov_line(L"AES", 0x80000000u, 1);
    expect(k, rest(2));
}

// ------------------------------------------------------------ open

static void open_case(const char *k, const WCHAR *alg, const WCHAR *impl, ULONG flags, int show_out) {
    BH h = PAT_PTR;
    G(BCryptOpenAlgorithmProvider(&h, alg, impl, flags));
    kst(k);
    if (show_out && !ok())
        ks("out", h == PAT_PTR ? "untouched" : h ? "set" : "null");
    if (ok() && h && h != PAT_PTR)
        BCryptCloseAlgorithmProvider(h, 0);
}

static const struct {
    const char *k;
    ULONG f;
} open_flags[] = {{"f1", 1},       {"f8", 8},         {"f10", 0x10}, {"f20", 0x20}, {"f28", 0x28},
                  {"f2", 2},       {"f4", 4},         {"f40", 0x40}, {"f80", 0x80}, {"f100", 0x100},
                  {"f9", 9},       {"f80000000", 0x80000000u}};

static void r_open(void) {
    const WCHAR *a = W(f_[1]);
    lreset();
    open_case("null", a, 0, 0, 0);
    open_case("prim", a, MS_PRIM, 0, 0);
    open_case("prim-lower", a, L"microsoft primitive provider", 0, 0);
    open_case("pcp", a, L"Microsoft Platform Crypto Provider", 0, 0);
    open_case("unknown", a, L"No Such Provider", 0, 1);
    open_case("empty", a, L"", 0, 0);
    for (unsigned i = 0; i < N(open_flags); i++)
        open_case(open_flags[i].k, a, 0, open_flags[i].f, 0);
    expect(f_[1], rest(2));
}

static void r_open_case(void) {
    const char *k = f_[1];
    lreset();
    if (seq(k, "open-handles")) {
        int distinct = 1, align16 = 1, heap = 1;
        for (unsigned i = 0; i < nalg; i++) {
            BH h1 = open_alg(W(alg_names[i]), 0), h2 = open_alg(W(alg_names[i]), 0);
            if (h1 && h2) {
                distinct &= h1 != h2;
                align16 &= ((ULONG_PTR)h1 & 15) == 0;
                heap &= HeapValidate(GetProcessHeap(), 0, h1) != 0;
            } else
                distinct = 0;
            if (h1)
                BCryptCloseAlgorithmProvider(h1, 0);
            if (h2)
                BCryptCloseAlgorithmProvider(h2, 0);
        }
        kyn("distinct", distinct);
        kyn("align16", align16);
        kyn("process-heap", heap);
    } else if (seq(k, "open-null-alg")) {
        BH h = PAT_PTR;
        G(BCryptOpenAlgorithmProvider(&h, 0, 0, 0));
        kst("st");
        kptr("out", h);
    } else if (seq(k, "open-null-out")) {
        G(BCryptOpenAlgorithmProvider(0, L"AES", 0, 0));
        kst("st");
    } else {
        const char *n = k + 10;
        const WCHAR *w = seq(n, "(empty)") ? L"" : W(n);
        BH h = PAT_PTR;
        G(BCryptOpenAlgorithmProvider(&h, w, 0, 0));
        kst("st");
        kptr("out", h);
        if (ok() && h && h != PAT_PTR) {
            static WCHAR nm[64];
            ULONG cb = 0;
            G(BCryptGetProperty(h, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
            kst("name-st");
            if (ok())
                kwz("name", nm, cb / 2);
            BCryptCloseAlgorithmProvider(h, 0);
        }
    }
    expect(k, rest(2));
}

// ------------------------------------------------------------ pseudo-handles

static void r_pseudo(void) {
    ULONG_PTR v = (ULONG_PTR)num(f_[1]);
    BH h = (BH)v;
    lreset();
    static WCHAR nm[64];
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
    kst("name-st");
    int named = ok();
    if (named)
        kwz("name", nm, cb / 2);
    cb = PAT_U32;
    G(BCryptGetProperty(h, L"ObjectLength", pbuf, 4, &cb, 0));
    if (ok() && cb == 4)
        kd("objlen", u32at(pbuf));
    else
        kst("objlen");
    if (named) {
        ULONG pcb = PAT_U32;
        G(BCryptGetProperty(h, L"ProviderHandle", pbuf, 8, &pcb, 0));
        kst("prov-st");
        if (ok() && pcb == 8)
            ks("prov", ptrat(pbuf) == v ? "same-as-handle" : ptrat(pbuf) ? "other" : "null");
        G(BCryptCloseAlgorithmProvider(h, 0));
        kst("close");
        G(BCryptGetProperty(h, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
        kst("after-close");
        G(BCryptCloseAlgorithmProvider(h, 1));
        kst("close-f1");
    }
    expect(f_[1], rest(2));
}

// ------------------------------------------------------------ properties

static const char *const STRS[] = {"AlgorithmName", "ChainingMode", "ECCCurveName"};

/// A property value as put_value printed it.
static void lvalue(const char *prop, ULONG cb, BH h) {
    ULONG_PTR base = (ULONG_PTR)pbuf;
    for (unsigned i = 0; i < N(STRS); i++)
        if (seq(prop, STRS[i])) {
            unsigned z = 0;
            while (z < cb / 2 && ((const WCHAR *)pbuf)[z])
                z++;
            lname((const WCHAR *)pbuf, z);
            if (z < cb / 2) {
                ls(" nul=");
                ldec(z);
            } else
                ls(" nul=none");
            return;
        }
    if (seq(prop, "ProviderHandle")) {
        ULONG_PTR v = ptrat(pbuf);
        ls(v == 0 ? "null" : v == (ULONG_PTR)h ? "same-as-handle" : "other");
    } else if (seq(prop, "KeyLengths") || seq(prop, "AuthTagLength")) {
        ldec(u32at(pbuf));
        lc(',');
        ldec(u32at(pbuf + 4));
        lc(',');
        ldec(u32at(pbuf + 8));
    } else if (seq(prop, "MultiObjectLength")) {
        ldec(u32at(pbuf));
        lc(',');
        ldec(u32at(pbuf + 4));
    } else if (seq(prop, "BlockSizeList")) {
        for (ULONG i = 0; i < cb / 4; i++) {
            if (i)
                lc(',');
            ldec(u32at(pbuf + 4 * i));
        }
        if (!cb)
            lc('-');
    } else if (seq(prop, "ECCCurveNameList") || seq(prop, "HashOIDList")) {
        int oids = prop[0] == 'H';
        ULONG n = u32at(pbuf);
        ULONG_PTR arr = ptrat(pbuf + 8);
        ls("count:");
        ldec(n);
        ls(" arr-off:");
        ldec((long long)(arr - base));
        ULONG stride = oids ? 16 : 8;
        for (ULONG i = 0; i < n && i < (oids ? 16u : 64u); i++) {
            ULONG_PTR at = arr + stride * i;
            if (at < base || at + stride > base + cb) {
                ls(" outside");
                break;
            }
            lc(' ');
            if (oids) {
                ULONG len = u32at((unsigned char *)at);
                ULONG_PTR p = ptrat((unsigned char *)at + 8);
                if (p < base || p + len > base + cb) {
                    ls("outside");
                    break;
                }
                lhexbytes((const unsigned char *)p, len);
                lc('@');
                ldec((long long)(p - base));
            } else {
                ULONG_PTR s = ptrat((unsigned char *)at);
                if (s < base || s >= base + cb) {
                    ls("outside");
                    break;
                }
                lname((const WCHAR *)s, wlen((const WCHAR *)s));
                lc('@');
                ldec((long long)(s - base));
            }
        }
    } else if (seq(prop, "ECCParameters")) {
        if (cb <= 96) {
            if (!cb)
                lc('-');
            lhexbytes(pbuf, cb);
        } else {
            ls("len=");
            ldec(cb);
            ls(" fnv=");
            lhex(fnv(pbuf, cb));
        }
    } else
        ldec(u32at(pbuf));
}

static ULONG variant_flags(const char *v) {
    return seq(v, "hmac") ? 8 : seq(v, "reusable") ? 0x20 : 0;
}

/// The records whose bytes past the value inside the buffer are not
/// compared (D578, D589 item 9): those the matrix's bigbuf records name
/// ("<variant>-<alg>-<property>"), which on 26100 are the seven key
/// derivation algorithms' AlgorithmName. Native run r7 shows Windows copying
/// up to the buffer's end for buffers 16, 64, 256 and 1024 bytes larger, with
/// the right status and size and nothing past the buffer's end; minwine
/// writes only the value. Either is accepted inside the buffer.
#define MAXTOL 16
static char tolerated_[MAXTOL][96];
static unsigned ntolerated_;

/// Collect the bigbuf records' keys (before any record is replayed).
static void collect_tolerated(void) {
    for (unsigned i = 0; i < N(MATRIX); i++) {
        split(MATRIX[i]);
        if (!seq(f_[0], "bigbuf") || seq(f_[1], "summary") || ntolerated_ >= MAXTOL)
            continue;
        unsigned n = 0;
        for (const char *k = f_[1]; *k && n + 1 < sizeof tolerated_[0]; k++)
            tolerated_[ntolerated_][n++] = *k;
        tolerated_[ntolerated_++][n] = 0;
    }
}

static int beyond_tolerated(void) {
    static char key[96];
    unsigned n = 0;
    for (int i = 1; i <= 3; i++) {
        if (i > 1 && n + 1 < sizeof key)
            key[n++] = '-';
        for (const char *k = f_[i]; *k && n + 1 < sizeof key; k++)
            key[n++] = *k;
    }
    key[n] = 0;
    for (unsigned i = 0; i < ntolerated_; i++)
        if (seq(key, tolerated_[i]))
            return 1;
    return 0;
}

/// For a tolerated record (D578, D589 item 9): buffers 16, 64, 256 and 1024
/// bytes larger than the value succeed with the size, and nothing changes
/// in the 64 bytes past the buffer's end; the bytes inside the buffer past
/// the value are not compared.
static void beyond_bounded(BH h, const WCHAR *p, ULONG size) {
    static const ULONG extra[4] = {16, 64, 256, 1024};
    static const char *const name[4][3] = {
        {"prop-bigger16-st", "prop-bigger16-size", "prop-bigger16-past-end"},
        {"prop-bigger64-st", "prop-bigger64-size", "prop-bigger64-past-end"},
        {"prop-bigger256-st", "prop-bigger256-size", "prop-bigger256-past-end"},
        {"prop-bigger1024-st", "prop-bigger1024-size", "prop-bigger1024-past-end"},
    };
    for (unsigned i = 0; i < 4; i++) {
        if (size + extra[i] + 64 > sizeof pbuf)
            continue;
        fill(pbuf, size + extra[i] + 64, 0xCC);
        ULONG cb = PAT_U32;
        G(BCryptGetProperty(h, p, pbuf, size + extra[i], &cb, 0));
        chk(name[i][0], gst(), 0);
        chk(name[i][1], cb, size);
        chk_written(name[i][2], pbuf + size + extra[i], 64, 0xCC);
    }
}

/// prop-bigger-beyond: nothing written past the value in a buffer 64 bytes
/// larger. r3 saw all 64 bytes change for seven unnamed records (D577 item
/// 2); on failure this prints the sizes, the count, the first changed
/// offset and the 64 bytes past the value, then, for a buffer only 16 bytes
/// larger, its status and size and how many bytes change past the value
/// inside it (buffer16-in) and past its end (buffer16-past). The records
/// the bigbuf lines name take beyond_bounded instead (D578, D589 item 9).
static void beyond(BH h, const WCHAR *p, ULONG size) {
    if (beyond_tolerated()) {
        beyond_bounded(h, p, size);
        return;
    }
    const unsigned char *b = pbuf + size;
    unsigned c = changed_count(b, 64, 0xCC);
    if (!c)
        return;
    unsigned first = 0;
    while (b[first] == 0xCC)
        first++;
    fail_head("prop-bigger-beyond");
    out(" got ");
    hex(c);
    out(" want 0x0 size=");
    dec(size);
    out(" buffer=");
    dec(size + 64);
    out(" first=+");
    dec(first);
    out(" bytes=");
    outbytes(b, 64);
    fill(pbuf, size + 64, 0xCC);
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, p, pbuf, size + 16, &cb, 0));
    out(" buffer16-st=");
    hex(gst());
    out(" buffer16-cb=");
    dec(cb);
    out(" buffer16-in=");
    dec(changed_count(b, 16, 0xCC));
    out(" buffer16-past=");
    dec(changed_count(b + 16, 48, 0xCC));
    out("\n");
}

/// A `prop` record: the size query, the exact buffer, one byte short
/// (nothing written), a larger buffer and the value (D574 item 3).
static void r_prop(void) {
    BH h = open_alg(W(f_[2]), variant_flags(f_[1]));
    if (!h) {
        chk("prop-open", gst(), 0);
        return;
    }
    const WCHAR *p = W(f_[3]);
    ULONG size = (ULONG)num(f_[4]);
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, p, 0, 0, &cb, 0));
    chk("prop-query", gst(), 0);
    chk("prop-query-size", cb, size);
    if (size + 64 <= sizeof pbuf) {
        fill(pbuf, size + 64, 0xCC);
        cb = PAT_U32;
        G(BCryptGetProperty(h, p, pbuf, size - 1, &cb, 0));
        chk("prop-short", gst(), ST_BUFFER_TOO_SMALL);
        // `short=<n>`: the size a short buffer reports where it differs
        // (ML-DSA's AlgorithmName: 0, D589 item 1).
        chk("prop-short-size", cb, nf_ > 6 && starts(f_[6], "short=") ? (ULONG)num(f_[6] + 6) : size);
        chk_written("prop-short-written", pbuf, size + 64, 0xCC);
        cb = PAT_U32;
        G(BCryptGetProperty(h, p, pbuf, size + 64, &cb, 0));
        chk("prop-bigger", gst(), 0);
        chk("prop-bigger-size", cb, size);
        beyond(h, p, size);
        fill(pbuf, size, 0xCC);
        cb = PAT_U32;
        G(BCryptGetProperty(h, p, pbuf, size, &cb, 0));
        chk("prop-exact", gst(), 0);
        lreset();
        ldec(cb);
        lc(' ');
        lvalue(f_[3], cb, h);
        if (nf_ > 6) {
            lc(' ');
            ls(f_[6]);
        }
        expect(rest(1), rest(4));
    }
    BCryptCloseAlgorithmProvider(h, 0);
}

static void r_prop_status(void) {
    BH h = open_alg(W(f_[2]), variant_flags(f_[1]));
    if (!h) {
        chk("prop-status-open", gst(), 0);
        return;
    }
    ULONG want = (ULONG)num(f_[3]);
    // What the refusal leaves in *pcbResult: untouched, or the size written
    // (0 on the post-quantum algorithms, D589 item 4).
    int untouched = seq(f_[5], "untouched");
    ULONG wsize = untouched ? PAT_U32 : (ULONG)num(f_[5]);
    char name[64];
    const char *s = f_[4];
    while (*s) {
        unsigned n = 0;
        while (*s && *s != ',' && n < 63)
            name[n++] = *s++;
        name[n] = 0;
        if (*s == ',')
            s++;
        ULONG cb = PAT_U32;
        G(BCryptGetProperty(h, W(name), 0, 0, &cb, 0));
        if (gst() != want || cb != wsize) {
            lreset();
            ls(f_[2]);
            lc('-');
            ls(name);
            chk(lb, gst(), want);
            chk("prop-status-cb", cb, wsize);
        }
    }
    BCryptCloseAlgorithmProvider(h, 0);
}

/// The property argument cases (props_negative, props-neg-*).
static void r_prop_case(void) {
    const char *k = f_[1];
    lreset();
    ULONG cb = PAT_U32;
    if (seq(k, "props-neg-null-handle")) {
        G(BCryptGetProperty(0, L"ObjectLength", pbuf, 4, &cb, 0));
        kst("st");
    } else if (seq(k, "props-neg-zeroed-block") || seq(k, "props-neg-filled-block")) {
        fill(garbage, sizeof garbage, k[10] == 'z' ? 0 : 0x41);
        G(BCryptGetProperty((BH)garbage, L"ObjectLength", pbuf, 4, &cb, 0));
        kst("st");
    } else if (seq(k, "props-neg-unmapped")) {
        G(BCryptGetProperty((BH)(edge_ + 4096), L"ObjectLength", pbuf, 4, &cb, 0));
        kst("st");
    } else {
        // props-neg-<case>-<ALG>[-<name or flags>]
        const char *c = k + 10;
        static const char *const algs[] = {"AES", "SHA256", "RNG", "RSA", "ML-KEM", "ML-DSA", "CHACHA20_POLY1305", "SHA3-256"};
        const char *alg = 0, *arg = "";
        static char kind[32];
        for (unsigned i = 0; i < N(algs) && !alg; i++) {
            const char *s = c;
            unsigned n = 0;
            while (*s) {
                // "-<ALG>" followed by the end or "-".
                if (s[0] == '-' && starts(s + 1, algs[i])) {
                    const char *e = s + 1;
                    const char *a = algs[i];
                    while (*a)
                        e++, a++;
                    if (*e == 0 || *e == '-') {
                        alg = algs[i];
                        arg = *e ? e + 1 : "";
                        break;
                    }
                }
                if (n < 31)
                    kind[n++] = *s;
                s++;
            }
            kind[n] = 0;
        }
        BH h = alg ? open_alg(W(alg), 0) : 0;
        if (!h) {
            chk("prop-case-open", gst(), 0);
            return;
        }
        if (seq(kind, "name")) {
            const WCHAR *name = seq(arg, "(empty)") ? L"" : W(arg);
            fill(pbuf, 16, 0xCC);
            G(BCryptGetProperty(h, name, pbuf, 16, &cb, 0));
            kst("st");
            if (cb == PAT_U32)
                ks("cb", "untouched");
            else
                kd("cb", cb);
            ks("buf", written(pbuf, 16, 0xCC));
        } else if (seq(kind, "flags")) {
            G(BCryptGetProperty(h, L"ObjectLength", pbuf, 4, &cb, (ULONG)num(arg)));
            kst("st");
            if (cb == PAT_U32)
                ks("cb", "untouched");
            else
                kd("cb", cb);
        } else if (seq(kind, "null-cb")) {
            G(BCryptGetProperty(h, L"ObjectLength", pbuf, 4, 0, 0));
            kst("st");
        } else if (seq(kind, "null-name")) {
            G(BCryptGetProperty(h, 0, pbuf, 4, &cb, 0));
            kst("st");
        } else {
            int null = seq(kind, "null-buf-len4");
            G(BCryptGetProperty(h, L"ObjectLength", null ? 0 : pbuf, null ? 4 : 0, &cb, 0));
            kst("st");
            if (cb == PAT_U32)
                ks("cb", "untouched");
            else
                kd("cb", cb);
        }
        BCryptCloseAlgorithmProvider(h, 0);
    }
    expect(k, rest(2));
}

/// A `refuse` record (D589 item 4): what a refused property leaves in
/// *pcbResult with a NULL buffer, a 4-byte buffer and length 0.
static void kstcb(const char *k, ULONG cb) {
    kst(k);
    lc(':');
    if (cb == PAT_U32)
        ls("untouched");
    else
        ldec(cb);
}

/// The listed algorithm `key` starts with, followed by '-' (the longest).
static const char *alg_prefix(const char *key) {
    const char *best = 0;
    unsigned bestn = 0;
    for (unsigned i = 0; i < nalg; i++) {
        unsigned n = 0;
        while (alg_names[i][n] && key[n] == alg_names[i][n])
            n++;
        if (!alg_names[i][n] && key[n] == '-' && n > bestn) {
            best = alg_names[i];
            bestn = n;
        }
    }
    return best;
}

static void r_refuse(void) {
    const char *k = f_[1];
    lreset();
    if (starts(k, "pseudo-")) {
        BH h = (BH)(ULONG_PTR)num(k + 7);
        ULONG cb = PAT_U32;
        G(BCryptGetProperty(h, L"ObjectLength", 0, 0, &cb, 0));
        kstcb("null", cb);
        cb = PAT_U32;
        G(BCryptGetProperty(h, L"ObjectLength", pbuf, 4, &cb, 0));
        kstcb("buf4", cb);
        expect(k, rest(2));
        return;
    }
    const char *a = alg_prefix(k);
    if (!a) {
        chk_true("refuse-alg", 0);
        return;
    }
    const char *name = k;
    while (*name && *name == *a)
        name++, a++;
    name++;
    BH h = open_alg(W(alg_prefix(k)), 0);
    if (!h) {
        chk("refuse-open", gst(), 0);
        return;
    }
    const WCHAR *w = W(name);
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, w, 0, 0, &cb, 0));
    kstcb("null", cb);
    cb = PAT_U32;
    fill(pbuf, 16, 0xCC);
    G(BCryptGetProperty(h, w, pbuf, 4, &cb, 0));
    kstcb("buf4", cb);
    ks("buf4-written", written(pbuf, 16, 0xCC));
    cb = PAT_U32;
    G(BCryptGetProperty(h, w, pbuf, 0, &cb, 0));
    kstcb("buf0", cb);
    BCryptCloseAlgorithmProvider(h, 0);
    expect(k, rest(2));
}

/// A `bigbuf` record (D589 item 9): the property's size is the record's,
/// and the larger buffers succeed with it and write nothing past their end;
/// the summary's counts are Windows' (minwine writes only the value) and
/// are checked by crates/cng's host tests.
static void r_bigbuf(void) {
    const char *k = f_[1];
    if (seq(k, "summary"))
        return;
    static char variant[16], prop[64];
    unsigned n = 0;
    const char *s = k;
    while (*s && *s != '-' && n + 1 < sizeof variant)
        variant[n++] = *s++;
    variant[n] = 0;
    const char *a = alg_prefix(s + 1);
    const char *last = 0;
    for (const char *t = s; *t; t++)
        if (*t == '-')
            last = t;
    n = 0;
    for (const char *t = last + 1; *t && n + 1 < sizeof prop; t++)
        prop[n++] = *t;
    prop[n] = 0;
    BH h = a ? open_alg(W(a), variant_flags(variant)) : 0;
    if (!h) {
        chk("bigbuf-open", gst(), 0);
        return;
    }
    const WCHAR *p = W(prop);
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, p, 0, 0, &cb, 0));
    chk("bigbuf-query", gst(), 0);
    chk("bigbuf-size", cb, num(f_[2] + 5));
    beyond_bounded(h, p, cb);
    BCryptCloseAlgorithmProvider(h, 0);
}

/// The `pseudo-wide` summary: every value from first to last in steps is
/// STATUS_INVALID_HANDLE (D589 item 7).
static void r_pseudo_wide(void) {
    const char *k = f_[1];
    if (!seq(k, "summary")) {
        chk_true(k, 0);
        return;
    }
    ULONG_PTR first = 0, last = 0, step = 0;
    for (int i = 2; i < nf_; i++) {
        if (starts(f_[i], "first="))
            first = (ULONG_PTR)num(f_[i] + 6);
        else if (starts(f_[i], "last="))
            last = (ULONG_PTR)num(f_[i] + 5);
        else if (starts(f_[i], "step="))
            step = (ULONG_PTR)num(f_[i] + 5);
    }
    unsigned n = 0, invalid = 0;
    for (ULONG_PTR v = first; step && v <= last; v += step) {
        static WCHAR nm[64];
        ULONG cb = PAT_U32;
        n++;
        G(BCryptGetProperty((BH)v, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
        if (!ge && (ULONG)gs == ST_INVALID_HANDLE)
            invalid++;
    }
    lreset();
    sp("first");
    lhex(first);
    sp("last");
    lhex(last);
    sp("step");
    lhex(step);
    kd("values", n);
    kd("invalid-handle", invalid);
    expect(k, rest(2));
}

// ------------------------------------------------------------ setprop

static void set_str(const char *k, BH h, const WCHAR *prop, const WCHAR *v, ULONG cb) {
    G(BCryptSetProperty(h, prop, (UCHAR *)v, cb, 0));
    kst(k);
}

static void get_str(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    fill(pbuf, 256, 0xCC);
    G(BCryptGetProperty(h, prop, pbuf, 256, &cb, 0));
    if (!ok()) {
        kst(k);
        return;
    }
    kwz(k, (const WCHAR *)pbuf, cb / 2);
}

static void get_dw(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, prop, pbuf, 4, &cb, 0));
    if (!ok() || cb != 4) {
        kst(k);
        return;
    }
    kd(k, u32at(pbuf));
}

static void get_triple(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, prop, pbuf, 12, &cb, 0));
    if (!ok() || cb != 12) {
        kst(k);
        return;
    }
    sp(k);
    ldec(u32at(pbuf));
    lc(',');
    ldec(u32at(pbuf + 4));
    lc(',');
    ldec(u32at(pbuf + 8));
}

/// The curves whose ECCParameters r2 gave only the size of (D576 item 2).
static int params_unchecked(const char *curve) {
    return seq(curve, "curve25519") || seq(curve, "secP256k1") || seq(curve, "brainpoolP256r1");
}

/// `s` without its " params=... params-cb=..." tail.
static void drop_params(char *s) {
    for (char *p = s; *p; p++)
        if (starts(p, " params=") || (p == s && starts(p, "params="))) {
            *p = 0;
            return;
        }
}

static BH msg_h, eff_h;

/// The probe's property list and how all_props_brief prints each value.
enum { B_DW, B_STR, B_HANDLE, B_TRIPLE, B_DWLIST, B_MULTI, B_BYTES };
static const struct {
    const WCHAR *name;
    int type;
} brief_props[] = {
    {L"ObjectLength", B_DW},          {L"AlgorithmName", B_STR},         {L"ProviderHandle", B_HANDLE},
    {L"BlockLength", B_DW},           {L"HashDigestLength", B_DW},       {L"HashBlockLength", B_DW},
    {L"KeyLengths", B_TRIPLE},        {L"KeyLength", B_DW},              {L"KeyObjectLength", B_DW},
    {L"KeyStrength", B_DW},           {L"BlockSizeList", B_DWLIST},      {L"ChainingMode", B_STR},
    {L"AuthTagLength", B_TRIPLE},     {L"EffectiveKeyLength", B_DW},     {L"DHParameters", B_BYTES},
    {L"DSAParameters", B_BYTES},      {L"ECCCurveName", B_STR},          {L"ECCParameters", B_BYTES},
    {L"ECCCurveNameList", B_BYTES},   {L"MessageBlockLength", B_DW},     {L"PaddingSchemes", B_DW},
    {L"SignatureLength", B_DW},       {L"PublicKeyLength", B_DW},        {L"MultiObjectLength", B_MULTI},
    {L"IsKeyedHash", B_DW},           {L"IsReusableHash", B_DW},         {L"PrimitiveType", B_DW},
    {L"HashOIDList", B_BYTES},        {L"IV", B_BYTES},                  {L"HkdfHashAlgorithm", B_STR},
    {L"HkdfSaltAndFinalize", B_BYTES}, {L"HkdfPrkAndFinalize", B_BYTES}, {L"FunctionNameString", B_STR},
    {L"CustomizationString", B_STR},  {L"IsIfxTpmWeakKey", B_DW},        {L"PCP_PLATFORM_TYPE", B_BYTES},
    {L"PCP_PROVIDER_VERSION", B_BYTES}, {L"SecretAgreementParam", B_BYTES}, {L"ParameterSetName", B_STR},
    {L"KEMSharedSecretLength", B_DW}, {L"KEMCiphertextLength", B_DW},
};

/// The probe's all_props_brief: every property read into a 512-byte
/// buffer, " <Name>=ok:<size>:<value>" or " <Name>=<status>:<size>".
static void all_props_brief(BH h) {
    for (unsigned p = 0; p < N(brief_props); p++) {
        ULONG cb = PAT_U32;
        fill(pbuf, 512, 0xCC);
        G(BCryptGetProperty(h, brief_props[p].name, pbuf, 512, &cb, 0));
        lc(' ');
        lname(brief_props[p].name, wlen(brief_props[p].name));
        lc('=');
        if (!ok() || cb == PAT_U32 || cb > 512) {
            if (ge) {
                ls("exc:");
                lhex(ge);
            } else
                lhex((ULONG)gs);
            lc(':');
            if (cb == PAT_U32)
                ls("untouched");
            else
                ldec(cb);
            continue;
        }
        ls("ok:");
        ldec(cb);
        lc(':');
        switch (brief_props[p].type) {
        case B_STR: {
            unsigned z = 0;
            while (z < cb / 2 && ((const WCHAR *)pbuf)[z])
                z++;
            lname((const WCHAR *)pbuf, z);
            break;
        }
        case B_DW:
            ldec(u32at(pbuf));
            break;
        case B_HANDLE: {
            ULONG_PTR v = ptrat(pbuf);
            ls(v == 0 ? "null" : v == (ULONG_PTR)h ? "same-as-handle" : "other");
            break;
        }
        case B_TRIPLE:
        case B_DWLIST:
        case B_MULTI:
            for (ULONG i = 0; i < cb / 4; i++) {
                if (i)
                    lc(',');
                ldec(u32at(pbuf + 4 * i));
            }
            if (!cb)
                lc('-');
            break;
        default:
            ls("bytes");
        }
    }
}

/// The value of field `key=` of the current record ("" if absent).
static const char *fval(const char *key) {
    for (int i = 2; i < nf_; i++) {
        const char *s = f_[i], *k = key;
        while (*k && *s == *k)
            s++, k++;
        if (!*k && *s == '=')
            return s + 1;
    }
    return "";
}

/// The algorithm before the record key's last '-' (keys "<prefix><ALG>-<x>").
static const char *alg_before_last(const char *from) {
    static char alg[48];
    const char *last = 0;
    for (const char *s = from; *s; s++)
        if (*s == '-')
            last = s;
    unsigned n = 0;
    for (const char *s = from; last && s < last && n + 1 < sizeof alg; s++)
        alg[n++] = *s;
    alg[n] = 0;
    return alg;
}

static void r_setprop(void) {
    const char *k = f_[1];
    lreset();
    if (starts(k, "mode-other-")) {
        // ChainingMode on the other classes (D589 item 5).
        BH h = open_alg(W(k + 11), 0);
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        set_str("st", h, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
        set_str("na", h, L"ChainingMode", L"ChainingModeN/A", wbytes(L"ChainingModeN/A"));
        get_str("read", h, L"ChainingMode");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "readonly2-")) {
        static char prop[48];
        const char *a = alg_before_last(k + 10);
        unsigned n = 0;
        for (const char *s = k + 10 + wlen(W(a)) + 1; *s && n + 1 < sizeof prop; s++)
            prop[n++] = *s;
        prop[n] = 0;
        BH h = open_alg(W(a), 0);
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        static unsigned char v16[16] = {16, 0, 0, 0};
        G(BCryptSetProperty(h, W(prop), v16, 4, 0));
        kst("st4");
        G(BCryptSetProperty(h, W(prop), v16, 12, 0));
        kst("st12");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "custom-")) {
        BH h = open_alg(W(k + 7), 0);
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        set_str("fn-st", h, L"FunctionNameString", L"KMAC", wbytes(L"KMAC"));
        get_str("fn-read", h, L"FunctionNameString");
        set_str("cs-st", h, L"CustomizationString", L"abc", wbytes(L"abc"));
        get_str("cs-read", h, L"CustomizationString");
        set_str("cs-empty", h, L"CustomizationString", L"", 0);
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "pset-size-")) {
        BH h = open_alg(W(k + 10), 0);
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        static WCHAR f[64];
        const WCHAR *w = W(fval("value"));
        unsigned n = 0;
        for (; w[n] && n < 63; n++)
            f[n] = w[n];
        f[n] = 0;
        sp("value");
        lname(f, wlen(f));
        set_str("no-nul", h, L"ParameterSetName", f, 2 * wlen(f));
        get_str("read", h, L"ParameterSetName");
        set_str("odd", h, L"ParameterSetName", f, wbytes(f) - 1);
        get_str("read", h, L"ParameterSetName");
        set_str("plus2", h, L"ParameterSetName", f, wbytes(f) + 2);
        get_str("read", h, L"ParameterSetName");
        set_str("zero", h, L"ParameterSetName", f, 0);
        G(BCryptSetProperty(h, L"ParameterSetName", 0, 0, 0));
        kst("null-0");
        G(BCryptSetProperty(h, L"ParameterSetName", (UCHAR *)f, wbytes(f), 1));
        kst("flags1");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "pset-twice-")) {
        // The probe's first and second values per algorithm.
        static const char *const algs[] = {"ML-KEM", "ML-DSA", "Composite-ML-KEM", "Composite-ML-DSA"};
        static const WCHAR *first[] = {L"768", L"65", L"768-P256", L"65-ECDSA-P256-SHA512"};
        static const WCHAR *second[] = {L"1024", L"87", L"1024-P384", L"87-ECDSA-P384-SHA512"};
        unsigned i = 0;
        while (i < N(algs) && !seq(algs[i], k + 11))
            i++;
        BH h = i < N(algs) ? open_alg(W(k + 11), 0) : 0;
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        set_str("first", h, L"ParameterSetName", first[i], wbytes(first[i]));
        set_str("second", h, L"ParameterSetName", second[i], wbytes(second[i]));
        get_str("read", h, L"ParameterSetName");
        static ULONG v32 = 32;
        G(BCryptSetProperty(h, L"KEMSharedSecretLength", (UCHAR *)&v32, 4, 0));
        kst("kem-secret");
        G(BCryptSetProperty(h, L"KEMCiphertextLength", (UCHAR *)&v32, 4, 0));
        kst("kem-ciphertext");
        G(BCryptSetProperty(h, L"ObjectLength", (UCHAR *)&v32, 4, 0));
        kst("objlen");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "pset-other-")) {
        BH h = open_alg(W(k + 11), 0);
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        set_str("st", h, L"ParameterSetName", L"768", wbytes(L"768"));
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "pset-pseudo-")) {
        BH h = (BH)(ULONG_PTR)num(k + 12);
        set_str("st", h, L"ParameterSetName", L"768", wbytes(L"768"));
        get_str("read", h, L"ParameterSetName");
    } else if (starts(k, "pset-")) {
        // pset-<ALG>-unset, or pset-<ALG>-<n> with value=: the value set on
        // a fresh handle, then every property's answer (D589 item 5).
        const char *a = alg_before_last(k + 5);
        BH h = open_alg(W(a), 0);
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        const char *tail = k + 5;
        while (*tail)
            tail++;
        while (tail > k && tail[-1] != '-')
            tail--;
        if (!seq(tail, "unset")) {
            const char *v = fval("value");
            static WCHAR w[64];
            const WCHAR *src = seq(v, "(empty)") ? L"" : W(v);
            unsigned n = 0;
            for (; src[n] && n < 63; n++)
                w[n] = src[n];
            w[n] = 0;
            sp("value");
            lname(w, wlen(w));
            set_str("st", h, L"ParameterSetName", w, wbytes(w));
        }
        all_props_brief(h);
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "mode-")) {
        // mode-<ALG>-<mode>: the mode is the part after the last '-'.
        static char alg[32];
        const char *m = k + 5, *last = 0;
        for (const char *s = m; *s; s++)
            if (*s == '-')
                last = s;
        unsigned n = 0;
        for (const char *s = m; s < last && n < 31; s++)
            alg[n++] = *s;
        alg[n] = 0;
        const WCHAR *mode = W(last + 1);
        BH h = open_alg(W(alg), 0);
        if (!h) {
            chk("setprop-open", gst(), 0);
            return;
        }
        set_str("st", h, L"ChainingMode", mode, wbytes(mode));
        get_str("read", h, L"ChainingMode");
        get_dw("block", h, L"BlockLength");
        get_triple("tag", h, L"AuthTagLength");
        get_triple("keys", h, L"KeyLengths");
        get_dw("objlen", h, L"ObjectLength");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (seq(k, "size-AES")) {
        BH h = open_alg(L"AES", 0);
        const WCHAR *cbc = L"ChainingModeCBC";
        set_str("no-nul", h, L"ChainingMode", L"ChainingModeECB", 2 * wlen(L"ChainingModeECB"));
        get_str("read", h, L"ChainingMode");
        set_str("plus2", h, L"ChainingMode", cbc, wbytes(cbc) + 2);
        get_str("read", h, L"ChainingMode");
        set_str("odd", h, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB") - 1);
        get_str("read", h, L"ChainingMode");
        set_str("zero", h, L"ChainingMode", cbc, 0);
        G(BCryptSetProperty(h, L"ChainingMode", 0, 0, 0));
        kst("null-0");
        G(BCryptSetProperty(h, L"ChainingMode", 0, 8, 0));
        kst("null-8");
        G(BCryptSetProperty(h, L"ChainingMode", (UCHAR *)cbc, wbytes(cbc), 1));
        kst("flags1");
        G(BCryptSetProperty(h, L"ChainingMode", (UCHAR *)cbc, wbytes(cbc), 0x80000000u));
        kst("flags80000000");
        get_str("read", h, L"ChainingMode");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "readonly-AES-")) {
        BH h = open_alg(L"AES", 0);
        static unsigned char v16[16] = {16, 0, 0, 0};
        G(BCryptSetProperty(h, W(k + 13), v16, 4, 0));
        kst("st4");
        G(BCryptSetProperty(h, W(k + 13), v16, 12, 0));
        kst("st12");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (seq(k, "msgblock-setup")) {
        // One AES handle in CFB for the msgblock records, in order.
        msg_h = open_alg(L"AES", 0);
        set_str("cfb", msg_h, L"ChainingMode", L"ChainingModeCFB", wbytes(L"ChainingModeCFB"));
    } else if (starts(k, "msgblock-AES-")) {
        static ULONG v;
        v = (ULONG)num(k + 13);
        G(BCryptSetProperty(msg_h, L"MessageBlockLength", (UCHAR *)&v, 4, 0));
        kst("st");
        get_dw("read", msg_h, L"MessageBlockLength");
    } else if (seq(k, "msgblock-size2-AES")) {
        static USHORT v2 = 1;
        G(BCryptSetProperty(msg_h, L"MessageBlockLength", (UCHAR *)&v2, 2, 0));
        kst("st");
        BCryptCloseAlgorithmProvider(msg_h, 0);
        msg_h = 0;
    } else if (starts(k, "effkeylen-RC2-")) {
        // One RC2 handle for the effkeylen records, in order.
        if (!eff_h)
            eff_h = open_alg(L"RC2", 0);
        static ULONG v;
        v = (ULONG)num(k + 14);
        G(BCryptSetProperty(eff_h, L"EffectiveKeyLength", (UCHAR *)&v, 4, 0));
        kst("st");
        get_dw("read", eff_h, L"EffectiveKeyLength");
    } else if (seq(k, "effkeylen-size8-RC2")) {
        static ULONG v8[2] = {40, 0};
        G(BCryptSetProperty(eff_h, L"EffectiveKeyLength", (UCHAR *)v8, 8, 0));
        kst("st");
        G(BCryptSetProperty(eff_h, L"EffectiveKeyLength", (UCHAR *)v8, 2, 0));
        kst("size2");
        BCryptCloseAlgorithmProvider(eff_h, 0);
        eff_h = 0;
    } else if (starts(k, "curve-no-nul-")) {
        BH h = open_alg(W(k + 13), 0);
        set_str("st", h, L"ECCCurveName", L"nistP384", 2 * wlen(L"nistP384"));
        get_str("read", h, L"ECCCurveName");
        BCryptCloseAlgorithmProvider(h, 0);
    } else if (starts(k, "curve-")) {
        static char alg[32];
        const char *s = k + 6;
        unsigned n = 0;
        while (*s && *s != '-' && n < 31)
            alg[n++] = *s++;
        alg[n] = 0;
        const char *curve = *s ? s + 1 : "";
        const WCHAR *c = W(curve);
        BH h = open_alg(W(alg), 0);
        set_str("st", h, L"ECCCurveName", c, wbytes(c));
        int set = ok();
        get_str("read", h, L"ECCCurveName");
        get_dw("keylen", h, L"KeyLength");
        get_triple("keys", h, L"KeyLengths");
        ULONG cb = PAT_U32;
        G(BCryptGetProperty(h, L"ECCParameters", 0, 0, &cb, 0));
        kst("params");
        if (cb != PAT_U32)
            kd("params-cb", cb);
        BCryptCloseAlgorithmProvider(h, 0);
        if (set && params_unchecked(curve)) {
            // Guarded (D576 item 2): compare without the params fields.
            static char w[1024];
            const char *r = rest(2);
            unsigned i = 0;
            while (r[i] && i + 1 < sizeof w) {
                w[i] = r[i];
                i++;
            }
            w[i] = 0;
            drop_params(w);
            drop_params(lb);
            expect(k, w);
            return;
        }
    } else if (seq(k, "pseudo-AES_CBC")) {
        set_str("st", (BH)(ULONG_PTR)0x1A1, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
        get_str("read", (BH)(ULONG_PTR)0x1A1, L"ChainingMode");
    } else if (seq(k, "null-handle")) {
        set_str("st", 0, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
    } else if (seq(k, "hash-mode-SHA256")) {
        BH h = open_alg(L"SHA256", 0);
        set_str("st", h, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
        BCryptCloseAlgorithmProvider(h, 0);
    } else {
        chk_true(k, 0);
        return;
    }
    expect(k, rest(2));
}

/// How many leading fields name a record of `kind`: kind, variant,
/// algorithm and property (or status) for properties; kind and two keys
/// for algorithms, enumeration masks and providers; kind and key otherwise.
static int key_fields(const char *kind) {
    if (seq(kind, "prop") || seq(kind, "prop-status"))
        return 4;
    if (seq(kind, "alg") || seq(kind, "enum") || seq(kind, "provider"))
        return 3;
    return 2;
}

/// Replay every record of `kind` (in the matrix's order), each failing
/// check naming the record's key fields.
static void replay(const char *kind, void (*fn)(void)) {
    int keys = key_fields(kind);
    for (unsigned i = 0; i < N(MATRIX); i++) {
        split(MATRIX[i]);
        if (!seq(f_[0], kind))
            continue;
        rec_clear();
        for (int k = 0; k < keys && k < nf_; k++) {
            if (k)
                rec_s(" ");
            rec_s(f_[k]);
        }
        fn();
    }
    rec_clear();
}

static void fam_matrix(void) {
    begin("enum");
    replay("enum", r_enum);
    replay("enum-case", r_enum_case);
    end();
    begin("providers");
    replay("provider", r_provider);
    replay("provider-case", r_provider_case);
    end();
    begin("open");
    replay("open", r_open);
    replay("open-case", r_open_case);
    end();
    begin("pseudo");
    replay("pseudo", r_pseudo);
    replay("pseudo-wide", r_pseudo_wide);
    end();
    begin("props");
    replay("prop", r_prop);
    replay("prop-status", r_prop_status);
    replay("prop-case", r_prop_case);
    replay("refuse", r_refuse);
    replay("bigbuf", r_bigbuf);
    end();
    begin("setprop");
    replay("setprop", r_setprop);
    end();
}

// ------------------------------------------------------------ rng

static unsigned char rb1[8192], rb2[8192];

/// At least 15/16 of `n` bytes differ from the fill (a random byte equals
/// it by chance), and the last 16 are not all the fill.
static int filled(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = changed_count(p, n, v);
    if (n < 16)
        return c > 0;
    return c >= n - n / 16 && changed_count(p + n - 16, 16, v) > 0;
}

/// BCryptGenRandom of `n` bytes into a filled buffer: retried while a short
/// buffer's bytes all equal the fill (chance).
static int gen_into(BH h, unsigned char *p, unsigned n, ULONG flags) {
    for (int tries = 0; tries < 4; tries++) {
        fill(p, n + 16, 0xCC);
        G(BCryptGenRandom(h, p, n, flags));
        if (!ok())
            return 0;
        if (filled(p, n, 0xCC))
            return 1;
    }
    return 0;
}

/// The record of a BCryptGenRandom call: the handle (null, a pseudo-handle
/// value, or "open" for an opened one, never its address), the buffer,
/// the length and the flags.
static void rec_rng(BH h, const void *p, ULONG n, ULONG flags) {
    rec_clear();
    rec_s("h=");
    if (!h)
        rec_s("null");
    else if ((ULONG_PTR)h < 0x1000)
        rec_num((ULONG_PTR)h, 1);
    else
        rec_s("open");
    rec_s(p ? " buf=set len=" : " buf=null len=");
    rec_num(n, 0);
    rec_s(" flags=");
    rec_num(flags, 1);
}

/// A call that must succeed and fill the buffer (gen_into).
static void rng_ok(const char *what, BH h, unsigned char *p, ULONG n, ULONG flags) {
    rec_rng(h, p, n, flags);
    if (!gen_into(h, p, n, flags)) {
        fail_head(what);
        out(" got st=");
        hex(gst());
        out(" changed=");
        dec(changed_count(p, n, 0xCC));
        out(" want st=0x0 filled\n");
    }
    rec_clear();
}

static void rng_status(const char *what, BH h, unsigned char *p, ULONG n, ULONG flags, unsigned long long want) {
    rec_rng(h, p, n, flags);
    if (p)
        fill(p, n + 16, 0xCC);
    G(BCryptGenRandom(h, p, n, flags));
    chk(what, gst(), want);
    if (p && (want || !n))
        chk_written(cat(what, "written"), p, n + 16, 0xCC);
    rec_clear();
}

static void fam_rng(void) {
    begin("rng");
    // rng-null-preferred, -again, rng-preferred-differs.
    rng_ok("null-preferred", 0, rb1, 64, 2);
    rng_ok("null-preferred-again", 0, rb2, 64, 2);
    chk_true("preferred-differs", !same_bytes(rb1, rb2, 64));
    rng_ok("entropy-and-preferred", 0, rb1, 64, 3);
    // A NULL handle without BCRYPT_USE_SYSTEM_PREFERRED_RNG is
    // STATUS_INVALID_HANDLE whatever else is set (rng-null-noflag; D577
    // item 1; on 26100 r7's rng2-null-0x8, -0x1, -0x80000000, -0x4, -0x10
    // and -0x40000000, D589 item 8).
    rng_status("null-noflag", 0, rb1, 32, 0, ST_INVALID_HANDLE);
    rng_status("flag1", 0, rb1, 32, 1, ST_INVALID_HANDLE);
    rng_status("flag8", 0, rb1, 32, 8, ST_INVALID_HANDLE);
    rng_status("flag80000000", 0, rb1, 32, 0x80000000u, ST_INVALID_HANDLE);
    rng_status("flag4", 0, rb1, 32, 4, ST_INVALID_HANDLE);
    rng_status("flag10", 0, rb1, 32, 0x10, ST_INVALID_HANDLE);
    rng_status("flag40000000", 0, rb1, 32, 0x40000000u, ST_INVALID_HANDLE);
    // With it, any other bit is STATUS_INVALID_PARAMETER (rng-flag6,
    // rng-flag80000002, and r2's rng-flag8, which passed 8 | 2: flagA).
    rng_status("flag6", 0, rb1, 32, 6, ST_INVALID_PARAMETER);
    rng_status("flagA", 0, rb1, 32, 0xA, ST_INVALID_PARAMETER);
    rng_status("flag80000002", 0, rb1, 32, 0x80000002u, ST_INVALID_PARAMETER);
    // rng-len0-null, rng-null-buf-len16, rng-len0-buf (nothing written).
    rng_status("len0-null", 0, 0, 0, 2, ST_INVALID_PARAMETER);
    rng_status("null-buf-len16", 0, 0, 16, 2, ST_INVALID_PARAMETER);
    rng_status("len0-buf", 0, rb1, 0, 2, 0);
    // An RNG handle (rng-rng-*).
    BH r = open_alg(L"RNG", 0);
    chk_true("open-rng", r != 0);
    if (r) {
        rng_ok("rng", r, rb1, 64, 0);
        rng_ok("rng-again", r, rb2, 64, 0);
        chk_true("rng-differs", !same_bytes(rb1, rb2, 64));
        rng_ok("rng-entropy-flag", r, rb1, 64, 1);
        rng_status("rng-preferred-flag", r, rb1, 32, 2, ST_INVALID_PARAMETER);
        rng_status("rng-flag4", r, rb1, 32, 4, ST_INVALID_PARAMETER);
        rng_status("rng-flag80000000", r, rb1, 32, 0x80000000u, ST_INVALID_PARAMETER);
        rng_status("rng-len0-null", r, 0, 0, 0, ST_INVALID_PARAMETER);
        rng_status("rng-len0-buf", r, rb1, 0, 0, 0);
        BCryptCloseAlgorithmProvider(r, 0);
        // hazard-rng-after-close.
        rng_status("rng-after-close", r, rb1, 16, 0, ST_INVALID_HANDLE);
    }
    // The pseudo-handle (rng-pseudo-rng, -preferred).
    rng_ok("pseudo-rng", (BH)(ULONG_PTR)0x81, rb1, 64, 0);
    rng_status("pseudo-rng-preferred", (BH)(ULONG_PTR)0x81, rb1, 32, 2, ST_INVALID_PARAMETER);
    // Handles of other classes (rng-aes-handle, -sha256-handle, -pseudo-sha256).
    BH a = open_alg(L"AES", 0), s = open_alg(L"SHA256", 0);
    rng_status("aes-handle", a, rb1, 32, 0, ST_INVALID_HANDLE);
    rng_status("sha256-handle", s, rb1, 32, 0, ST_INVALID_HANDLE);
    rng_status("pseudo-sha256", (BH)(ULONG_PTR)0x41, rb1, 32, 0, ST_INVALID_HANDLE);
    BCryptCloseAlgorithmProvider(a, 0);
    BCryptCloseAlgorithmProvider(s, 0);
    // FIPS186DSARNG and DUALECRNG read the device too (rng-other*).
    static const WCHAR *const others[] = {L"FIPS186DSARNG", L"DUALECRNG"};
    static const char *const other_names[] = {"FIPS186DSARNG", "DUALECRNG"};
    for (unsigned i = 0; i < N(others); i++) {
        BH o = open_alg(others[i], 0);
        chk_true(cat("open-other", other_names[i]), o != 0);
        if (o) {
            rng_ok(cat("other", other_names[i]), o, rb1, 64, 0);
            rng_ok(cat("other-again", other_names[i]), o, rb2, 64, 0);
            chk_true(cat("other-differs", other_names[i]), !same_bytes(rb1, rb2, 64));
            BCryptCloseAlgorithmProvider(o, 0);
        }
    }
    // Sizes (rng-1 to rng-1048576), nothing beyond (rng-1mib-beyond).
    static const ULONG sizes[] = {1, 3, 255, 256, 257, 4096};
    for (unsigned i = 0; i < N(sizes); i++) {
        lreset();
        ls("size-");
        ldec(sizes[i]);
        rng_ok(lb, 0, rb1, sizes[i], 2);
        rec_rng(0, rb1, sizes[i], 2);
        chk_written(cat(lb, "beyond"), rb1 + sizes[i], 16, 0xCC);
        rec_clear();
    }
    // 1 MiB with the system-preferred RNG and an RNG handle (rng-1048576,
    // rng-rng-1mib), and 64 MiB + 64 bytes (more than one device request,
    // D576 item 5): every byte range changed, nothing beyond.
    static const ULONG big[] = {1u << 20, (64u << 20) + 64};
    for (unsigned i = 0; i < N(big); i++) {
        unsigned char *p = VirtualAlloc(0, big[i] + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        chk_true("big-alloc", p != 0);
        if (!p)
            continue;
        rec_rng(0, p, big[i], 2);
        G(BCryptGenRandom(0, p, big[i], 2));
        chk("big", gst(), 0);
        chk_true("big-head", changed_count(p, 64, 0) > 0);
        chk_true("big-middle", changed_count(p + big[i] / 2, 64, 0) > 0);
        chk_true("big-tail", changed_count(p + big[i] - 64, 64, 0) > 0);
        chk_written("big-beyond", p + big[i], 4096, 0);
        BH rh = open_alg(L"RNG", 0);
        rec_rng(rh, p, 1u << 20, 0);
        G(BCryptGenRandom(rh, p, 1u << 20, 0));
        chk("rng-1mib", gst(), 0);
        rec_clear();
        BCryptCloseAlgorithmProvider(rh, 0);
        VirtualFree(p, 0, MEM_RELEASE);
    }
    // An unwritable buffer faults (rng-edge-0x1000: exc:0xc0000005,
    // before=none): 4096 bytes from 64 bytes before the no-access page.
    fill(edge_, 4096, 0xCC);
    rec_rng(0, edge_, 4096, 2);
    rec_s(" at=64-before-noaccess");
    G(BCryptGenRandom(0, edge_ + 4096 - 64, 4096, 2));
    chk("edge-0x1000", gst(), 0x100000000ull | ST_ACCESS_VIOLATION);
    chk_written("edge-before", edge_, 4096 - 64, 0xCC);
    // An unmapped handle faults (rng-unmapped-handle).
    rec_clear();
    rec_s("h=unmapped buf=set len=16 flags=0x0");
    G(BCryptGenRandom((BH)(edge_ + 4096), rb1, 16, 0));
    chk("unmapped-handle", gst(), 0x100000000ull | ST_ACCESS_VIOLATION);
    rec_clear();
    end();
}

// ------------------------------------------------------------ fips, freebuf, close

static void fam_fips(void) {
    begin("fips");
    // fips-mode: 0, success; fips-null: STATUS_INVALID_PARAMETER.
    BOOLEAN b = 0xCC;
    G(BCryptGetFipsAlgorithmMode(&b));
    chk("mode", gst(), 0);
    chk("mode-value", b, 0);
    G(BCryptGetFipsAlgorithmMode(0));
    chk("null", gst(), ST_INVALID_PARAMETER);
    // fips-key-policy, fips-policy-value: the key holds Enabled, REG_DWORD 0.
    if (pNtOpenKey && pNtQueryValue && pNtClose) {
        UNICODE_STRING us;
        static WCHAR key[] = L"\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Lsa\\FipsAlgorithmPolicy";
        us.Buffer = key;
        us.Length = us.MaximumLength = (USHORT)(2 * wlen(key));
        OBJECT_ATTRIBUTES oa;
        fill(&oa, sizeof oa, 0);
        oa.Length = sizeof oa;
        oa.ObjectName = &us;
        oa.Attributes = OBJ_CASE_INSENSITIVE;
        HANDLE k = 0;
        NTSTATUS st = pNtOpenKey(&k, KEY_QUERY_VALUE, &oa);
        chk("key-policy", (ULONG)st, 0);
        if (st == 0) {
            UNICODE_STRING vn;
            static WCHAR val[] = L"Enabled";
            vn.Buffer = val;
            vn.Length = vn.MaximumLength = (USHORT)(2 * wlen(val));
            ULONG got = 0;
            unsigned char info[32];
            st = pNtQueryValue(k, &vn, 2 /* KeyValuePartialInformation */, info, sizeof info, &got);
            chk("policy-value", (ULONG)st, 0);
            if (st == 0) {
                chk("policy-type", u32at(info + 4), REG_DWORD);
                chk("policy-len", u32at(info + 8), 4);
                chk("policy-dword", u32at(info + 12), 0);
            }
            pNtClose(k);
        }
    }
    end();
    begin("freebuf");
    // freebuf-null: nothing happens.
    G((BCryptFreeBuffer(0), 0));
    chk("null", gst(), 0);
    end();
}

static void fam_close(void) {
    begin("close");
    G(BCryptCloseAlgorithmProvider(0, 0));
    chk("null", gst(), ST_INVALID_HANDLE);
    BH h = open_alg(L"AES", 0);
    G(BCryptCloseAlgorithmProvider(h, 1));
    chk("flags1", gst(), 0);
    fill(garbage, sizeof garbage, 0);
    G(BCryptCloseAlgorithmProvider((BH)garbage, 0));
    chk("zeroed-block", gst(), ST_INVALID_HANDLE);
    fill(garbage, sizeof garbage, 0x41);
    G(BCryptCloseAlgorithmProvider((BH)garbage, 0));
    chk("filled-block", gst(), ST_INVALID_HANDLE);
    G(BCryptCloseAlgorithmProvider((BH)(edge_ + 4096), 0));
    chk("unmapped", gst(), 0x100000000ull | ST_ACCESS_VIOLATION);
    // hazard-close, hazard-double-close.
    h = open_alg(L"SHA256", 0);
    G(BCryptCloseAlgorithmProvider(h, 0));
    chk("hazard-close", gst(), 0);
    ULONG cb = PAT_U32;
    G(BCryptGetProperty(h, L"ObjectLength", pbuf, 4, &cb, 0));
    chk("get-after-close", gst(), ST_INVALID_HANDLE);
    G(BCryptCloseAlgorithmProvider(h, 0));
    chk("double-close", gst(), ST_INVALID_HANDLE);
    end();
}

// ------------------------------------------------------------ \Device\CNG through ntdll

static void ioctl_case(const char *what, HANDLE d, ULONG code, void *in, ULONG inlen, unsigned char *outp, ULONG outlen,
                       ULONG want, ULONG want_info) {
    IO_STATUS_BLOCK io;
    rec_clear();
    rec_s("code=");
    rec_num(code, 1);
    rec_s(in ? " in=set inlen=" : " in=null inlen=");
    rec_num(inlen, 0);
    rec_s(outp ? " out=set outlen=" : " out=null outlen=");
    rec_num(outlen, 0);
    // A successful call that seems not to have filled the buffer is made
    // again, as gen_into does: random bytes equal to the fill by chance
    // (two of 16, 1 in about 550) must not fail the check, and a device
    // that writes nothing still fails it after four calls.
    for (int tries = 0;;) {
        fill(&io, sizeof io, 0xCC);
        if (outp)
            fill(outp, outlen + 16, 0xCC);
        G(pNtIoctl(d, 0, 0, 0, &io, code, in, inlen, outp, outlen));
        if (ge || gs != 0 || want != 0 || !outp || !outlen || filled(outp, outlen, 0xCC) || ++tries >= 4)
            break;
    }
    chk(what, gst(), want);
    if (!ge) {
        if (want == 0) {
            chk(cat(what, "iosb-status"), (ULONG)io.Status, 0);
            chk(cat(what, "iosb-info"), io.Information, want_info);
            if (outp && outlen) {
                chk_true(cat(what, "filled"), filled(outp, outlen, 0xCC));
                chk_written(cat(what, "beyond"), outp + outlen, 16, 0xCC);
            }
        } else
            chk_written(cat(what, "iosb-written"), (unsigned char *)&io, sizeof io, 0xCC);
    }
    rec_clear();
}

static void fam_cng(void) {
    begin("cng");
    if (!pNtOpenFile || !pNtIoctl || !pNtClose) {
        chk_true("ntdll-exports", 0);
        end();
        return;
    }
    // cng-open-sync-read: SYNCHRONIZE | FILE_READ_DATA, synchronous.
    UNICODE_STRING us;
    static WCHAR name[] = L"\\Device\\CNG";
    us.Buffer = name;
    us.Length = us.MaximumLength = (USHORT)(2 * wlen(name));
    OBJECT_ATTRIBUTES oa;
    fill(&oa, sizeof oa, 0);
    oa.Length = sizeof oa;
    oa.ObjectName = &us;
    oa.Attributes = OBJ_CASE_INSENSITIVE;
    IO_STATUS_BLOCK io;
    HANDLE d = 0;
    NTSTATUS st = pNtOpenFile(&d, SYNCHRONIZE | FILE_READ_DATA, &oa, &io, FILE_SHARE_READ | FILE_SHARE_WRITE,
                              FILE_SYNCHRONOUS_IO_NONALERT);
    chk("open-sync-read", (ULONG)st, 0);
    if (st != 0) {
        end();
        return;
    }
    chk("open-info", io.Information, 0);
    static unsigned char in16[16];
    // cng-ioctl: lengths 1, 16, 48 and 4096 for both codes; 0 refused.
    static const ULONG codes[] = {IOCTL_KSEC_RNG, IOCTL_KSEC_RNG_REKEY};
    static const ULONG lens[] = {1, 16, 48, 4096};
    for (unsigned c = 0; c < N(codes); c++) {
        ioctl_case("ioctl-out0", d, codes[c], 0, 0, rb1, 0, ST_INVALID_PARAMETER, 0);
        for (unsigned l = 0; l < N(lens); l++)
            ioctl_case("ioctl", d, codes[c], 0, 0, rb1, lens[l], 0, lens[l]);
        // cng-ioctl-differs-*.
        fill(rb1, 64, 0);
        fill(rb2, 64, 0);
        pNtIoctl(d, 0, 0, 0, &io, codes[c], 0, 0, rb1, 48);
        pNtIoctl(d, 0, 0, 0, &io, codes[c], 0, 0, rb2, 48);
        rec_s("code=");
        rec_num(codes[c], 1);
        rec_s(" outlen=48");
        chk_true("ioctl-differs", !same_bytes(rb1, rb2, 48));
        rec_clear();
    }
    // cng-ioctl-input16, -input-only, -null-out16, -input-len-no-buf.
    ioctl_case("ioctl-input16", d, IOCTL_KSEC_RNG, in16, 16, rb1, 16, 0, 16);
    ioctl_case("ioctl-input-only", d, IOCTL_KSEC_RNG, in16, 16, 0, 0, 0, 0);
    ioctl_case("ioctl-null-out16", d, IOCTL_KSEC_RNG, 0, 0, 0, 16, ST_INVALID_PARAMETER, 0);
    ioctl_case("ioctl-input-len-no-buf", d, IOCTL_KSEC_RNG, 0, 16, rb1, 16, 0, 16);
    // cng-ioctl-variant: other methods and access bits of function 1.
    ioctl_case("ioctl-0x390005", d, 0x390005, 0, 0, rb1, 16, 0xC00000BB, 0);
    ioctl_case("ioctl-0x394004", d, 0x394004, 0, 0, rb1, 16, 0xC00000BB, 0);
    ioctl_case("ioctl-0x398004", d, 0x398004, 0, 0, rb1, 16, 0xC0000022, 0);
    // cng-ioctl-readonly-out: a status, not an exception.
    DWORD old;
    unsigned char *ro = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (ro && VirtualProtect(ro, 4096, PAGE_READONLY, &old)) {
        fill(&io, sizeof io, 0xCC);
        G(pNtIoctl(d, 0, 0, 0, &io, IOCTL_KSEC_RNG, 0, 0, ro, 16));
        chk("ioctl-readonly-out", gst(), ST_ACCESS_VIOLATION);
        chk_written("ioctl-readonly-iosb", (unsigned char *)&io, sizeof io, 0xCC);
    }
    if (ro)
        VirtualFree(ro, 0, MEM_RELEASE);
    // cng-ioctl-null-iosb.
    G(pNtIoctl(d, 0, 0, 0, 0, IOCTL_KSEC_RNG, 0, 0, rb1, 16));
    chk("ioctl-null-iosb", gst(), ST_ACCESS_VIOLATION);
    pNtClose(d);
    end();
}

void entry(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    pNtOpenFile = (ntopenfile_fn)(void *)GetProcAddress(nt, "NtOpenFile");
    pNtIoctl = (ioctl_fn)(void *)GetProcAddress(nt, "NtDeviceIoControlFile");
    pNtClose = (ntclose_fn)(void *)GetProcAddress(nt, "NtClose");
    pNtOpenKey = (openkey_fn)(void *)GetProcAddress(nt, "NtOpenKey");
    pNtQueryValue = (qval_fn)(void *)GetProcAddress(nt, "NtQueryValueKey");
    DWORD old;
    edge_ = VirtualAlloc(0, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!edge_ || !VirtualProtect(edge_ + 4096, 4096, PAGE_NOACCESS, &old)) {
        out("FAIL setup edge page\nm9 bcrypt object: fail\n");
        ExitProcess(1);
    }
    for (unsigned i = 0; i < N(MATRIX); i++) {
        split(MATRIX[i]);
        if (seq(f_[0], "alg") && nalg < MAXALG) {
            alg_names[nalg] = MATRIX[i] + (f_[2] - row_);
            alg_classes[nalg] = (unsigned)num(f_[3]);
            nalg++;
        }
    }
    // alg_names point into MATRIX: cut each at its tab.
    static char names[MAXALG][32];
    for (unsigned i = 0; i < nalg; i++) {
        unsigned n = 0;
        while (alg_names[i][n] && alg_names[i][n] != '\t' && n < 31) {
            names[i][n] = alg_names[i][n];
            n++;
        }
        names[i][n] = 0;
        alg_names[i] = names[i];
    }
    collect_tolerated();
    fam_matrix();
    fam_rng();
    fam_fips();
    fam_close();
    fam_cng();
    out(failures ? "m9 bcrypt object: fail\n" : "m9 bcrypt object: pass\n");
    ExitProcess(failures > 255 ? 255 : (UINT)failures);
}
