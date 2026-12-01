// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 39 slice 3 (D642 item 2, D643 item 2, D644 item 9, slice 3e): an
// observation-only probe of bcrypt.dll's router for third-party CNG
// providers on native Windows, for the points D641 and D644 mark "to check
// (probe, <family>)": which spellings of the provider and algorithm reach a
// provider, which properties bcrypt.dll asks at open, what a NULL table, an
// incompatible table version or a missing entry answers, whether the
// caller's handles are the provider's or wrappers (and whether a handle is
// the caller's object buffer), how hExportKey, hImportKey and the public
// key of a secret agreement cross providers, where the caller's object
// buffers go (a 16-byte one too), BCryptHash, BCryptDeriveKeyPBKDF2 and
// BCryptDeriveKeyCapi on a provider's objects, how long the provider's
// image stays loaded, and how an open with no provider name picks a
// provider from Default. No verdict and no golden: every line is "observe
// <family>-<key> <values...>" and the program exits 0.
//
// The provider is m9_bcrypt_testprov.dll (D642 item 1), next to this
// program. Its header comment gives its toy algorithms, its table
// variants and the transforms that let a reader recompute every output.
// It sends one record per entry through this program's export
// MinwineRouterSink; each record prints as "observe <family>-tp <record>"
// after the probe line of the call that caused it (records are held until
// that line ends, so no line is split). Its object buffers print as
// offsets into the 64 KiB buffer this program names through its export
// MinwineRouterBase. Its export MinwineTestProvId tells whether a handle
// the caller got is one of the provider's own objects: "provider#<n>",
// else "wrapped" (or "null", or "untouched" for an out-pointer the call
// did not write). "at-buffer=yes|no" says whether a handle equals the
// object buffer the caller gave.
//
// Line conventions (as m9_bcrypt_config_probe's, D634): NTSTATUSes and
// flags in hex, an exception as "exc:<code>", a missing export as
// "missing"; counts and sizes in decimal; output bytes in hex; names as
// they are, other characters as \uXXXX. Pointers, paths and handle values
// never print. "loaded=yes|no" is GetModuleHandleW of the provider's base
// name.
//
// The probe changes the machine's CNG configuration only through names of
// its own: the providers "Minwine Router Provider" and its variants
// "... V1", "... V0", "... Fail", "... NoTable", "... NullTable" and
// "... NoProps", all registered (BCryptRegisterProvider, CRYPT_LOCAL, user
// mode) on the bare file name of a copy of the provider in the system
// directory, minwine_m9_bcrypt_testprov.dll (D643: 26100 loads a
// provider's file name from System32 only), and the toy algorithms'
// functions in the Default context. The image family registers "Minwine
// Router Provider Image" by bare name, full System32 path, a path whose
// directory does not exist, and r1's path next to this program. Slice 3e's
// families register "... Multi", "... Keyed", "... Strength", "... Sizes",
// "... Odd", "... Enum", "... Order C", "... Order A" and "... Order B"
// the same way, each inside its own family, and unregister them before it
// ends (setup's and cleanup's sweep also remove them, uncounted).
//
// Processes (D644 item 9). The program itself runs the setup family
// (removes leftovers of an earlier run, copies the provider into the
// system directory, takes digests of Configuration and Providers,
// registers the providers), then each provider family as a child,
// "<this program>" --child <family>, whose stdout and stderr come back
// through a pipe and are copied to this program's stdout, followed by
// "observe <family>-child-exit <code>" (decimal; "observe
// <family>-child-start error=<n>" when it did not start). Each family thus
// meets a fresh bcrypt.dll router and its own image load. The program never
// loads the provider, so the cleanup family (undo everything, delete the
// copy) runs last in it and prints "observe cleanup-digest
// cfg-restored=yes|no prov-restored=yes|no copy-removed=yes|no". A child
// runs only its family: no start or done line, no setup, no cleanup, no
// digest.
//
// Families: setup; the children image, hash, unnamed-prov, unnamed-v0top,
// unnamed-notabletop, unnamed-failtop, unnamed-failonly,
// unnamed-nopropstop, unnamed-cache (one Default configuration each,
// restored by the child), cipher, asym, agree, sign, rng, kdf, mix,
// lifetime, nulltable (the NULL table, which crashes Windows' bcrypt.dll),
// noprops, and slice 3e's multi, pbkdf2, asymsign, enumalg, objlen and
// provorder; cleanup. Each runs in its own thread (m9probe.h's runner,
// at most 60 s, exceptions caught). "--skip-<family>" on the command line
// leaves a family out ("--skip-unnamed" every unnamed-* family). bcrypt.dll
// and advapi32's registry functions are resolved at run time, so the probe
// also runs where exports are missing.
//
// Slice 3e's families (run r4; D645 item 5's, item 2's and item 8's "to
// check"). They come after r3's, and r3's families, setup and cleanup print
// what they printed in r3, so r3's lines stay comparable
// (m9_bcrypt_router runs the probe with "--skip-<family>" for these six).
// - multi: "... Multi" (hash) answers MultiObjectLength (32 per object, 24
//   per element). BCryptGetProperty ObjectLength and MultiObjectLength
//   (size query, a 4-byte buffer, 8 bytes printed as two decimals), then
//   BCryptCreateMultiHash(2 hashes) with no buffer, with a buffer of the
//   router's ObjectLength and with one of the router's per object + 2 *
//   per element; each multi-hash processes "abc" into hash 0 and "xy" into
//   hash 1, finishes both (out0, out1; the toy hash of the provider's
//   header) and is destroyed.
// - pbkdf2: "... Keyed" (hash) answers IsKeyedHash. On a handle opened
//   with BCRYPT_ALG_HANDLE_HMAC_FLAG: IsKeyedHash, then
//   BCryptDeriveKeyPBKDF2(password "pw", salt "salt") with 2 iterations
//   and 16 bytes, and 1 iteration and 8 bytes; on a handle opened without
//   the flag: IsKeyedHash and the 2-iteration derivation (a refusal is
//   expected). Recomputing an output, assuming bcrypt.dll keeps RFC 8018's
//   PBKDF2 with the provider's keyed hash as its PRF (hLen 8, the
//   provider's HashDigestLength): PRF(X) is the toy hash of the provider's
//   header created with secret "pw" over the bytes X (its initial state
//   "MWTOYHSH" XOR "pwpwpwpw"); block i (from 1) is T_i = U_1 ^ ... ^ U_c
//   with U_1 = PRF("salt" || i as 4 big-endian bytes) and U_j =
//   PRF(U_(j-1)); the output is T_1 || T_2 ... cut to its length.
// - asymsign: "... Strength" (asymmetric encryption) answers KeyStrength
//   128. KeyStrength on the handle and on a 512-bit key pair, then
//   BCryptSignHash (no padding information, flags 0; size query, then
//   data) over an 8-byte and a 16-byte hash, and BCryptVerifySignature with
//   each signature sign returned, with signatures the toy Encrypt maps
//   back onto the hash (sig[i] = hash[i] ^ k[i % 8] ^ 0xA5, k[i] =
//   (BYTE)(512 + 17 * i)), and with a wrong one (the 8-byte computed one,
//   first byte flipped).
// - enumalg: BCryptEnumAlgorithms' full lists (operations 0 and
//   BCRYPT_HASH_OPERATION) as "list=<name>:<class>:<flags>,..." before
//   "... Enum" is registered (MinwineEnumCipher, interface 1;
//   MinwineEnumHash, interface 2), while it is (with BCryptEnumProviders
//   of both names, and an open and close of each by name) and after it is
//   unregistered.
// - objlen: "... Sizes" (hash ObjectLength 200, cipher 40), then "... Odd"
//   (99, 33), each registered for the cipher and hash interfaces: the
//   router's ObjectLength of each handle, then BCryptCreateHash and
//   BCryptGenerateSymmetricKey into a buffer of exactly that length and
//   into none (the records show what reaches the provider).
// - provorder: "... Order C", "... Order A" and "... Order B" registered
//   in that order, 100 ms apart (hash, MinwineToyHash); BCryptEnumProviders
//   lists the ten registrations; then each of the ten registrations' key
//   under Providers with its subkeys ("key providers <path>
//   time-rank=<n>", then "value providers <path> name= type= len= data="
//   as the cleanup's dumps print values), and the values directly under
//   Providers and Configuration. time-rank is the key's LastWriteTime
//   (RegQueryInfoKeyW) as a dense rank among every dumped key, 1 the
//   oldest; no time prints. Then the three are unregistered and
//   BCryptEnumProviders lists again.
//
// Header values (structures, flags, property and blob names) are those of
// the Windows SDK's bcrypt.h and the CPDK's bcrypt_provider.h as
// microsoft/win32metadata republishes them (D633).
//
// Run (D642 item 3): gh workflow run m9-iocp-windows.yml --ref master
// -f programs="m9_bcrypt_router_probe m9_bcrypt_testprov" -f runner=windows-2025
// (build 26100); D641 and D644 record what the runs settle.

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

// bcrypt.h's CryptoConfig structures (x64 layouts).
typedef struct {
    ULONG c;
    WCHAR **rg;
} LIST_;  // CRYPT_CONTEXT_FUNCTION_PROVIDERS
typedef struct {
    ULONG dwInterface;
    ULONG dwFlags;
    ULONG cFunctions;
    WCHAR **rgpszFunctions;
} IFREG_;  // CRYPT_INTERFACE_REG
typedef struct {
    WCHAR *pszImage;
    ULONG cInterfaces;
    IFREG_ **rgpInterfaces;
} IMGREG_;  // CRYPT_IMAGE_REG
typedef struct {
    ULONG cAliases;
    WCHAR **rgpszAliases;
    IMGREG_ *pUM;
    IMGREG_ *pKM;
} PROVREG_;  // CRYPT_PROVIDER_REG
typedef struct {
    WCHAR *pszName;
    ULONG dwClass;
    ULONG dwFlags;
} ALGID_;  // BCRYPT_ALGORITHM_IDENTIFIER
typedef struct {
    ULONG iHash;
    ULONG hashOperation;
    UCHAR *pbBuffer;
    ULONG cbBuffer;
} MHOP_;  // BCRYPT_MULTI_HASH_OPERATION
_Static_assert(sizeof(LIST_) == 16 && sizeof(IFREG_) == 24 && sizeof(IMGREG_) == 24 && sizeof(PROVREG_) == 32 &&
                   sizeof(ALGID_) == 16 && sizeof(MHOP_) == 24,
               "x64 layouts");

#define P_CRYPT_LOCAL 1u
#define P_CRYPT_PRIORITY_TOP 0u
#define P_CRYPT_PRIORITY_BOTTOM 0xFFFFFFFFu
#define ST_NOT_FOUND 0xC0000225u

typedef NTSTATUS(WINAPI *open_fn)(BH *, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *close_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *getp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *setp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *chash_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *hdata_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *dup_fn)(BH, BH *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *destroy_fn)(BH);
typedef NTSTATUS(WINAPI *hash1_fn)(BH, UCHAR *, ULONG, UCHAR *, ULONG, UCHAR *, ULONG);
typedef NTSTATUS(WINAPI *cmh_fn)(BH, BH *, ULONG, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *pmo_fn)(BH, ULONG, void *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *pbkdf2_fn)(BH, UCHAR *, ULONG, UCHAR *, ULONG, ULONGLONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *capi_fn)(BH, BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *crypt_fn)(BH, UCHAR *, ULONG, void *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *export_fn)(BH, BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *import_fn)(BH, BH, const WCHAR *, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *gkp_fn)(BH, BH *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *fkp_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *importkp_fn)(BH, BH, const WCHAR *, BH *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *sign_fn)(BH, void *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *verify_fn)(BH, void *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *agree_fn)(BH, BH, BH *, ULONG);
typedef NTSTATUS(WINAPI *derive_fn)(BH, const WCHAR *, void *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *rand_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *kdf_fn)(BH, void *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *enuma_fn)(ULONG, ULONG *, void **, ULONG);
typedef NTSTATUS(WINAPI *enump_fn)(const WCHAR *, ULONG *, void **, ULONG);
typedef void(WINAPI *free_fn)(void *);
typedef NTSTATUS(WINAPI *regprov_fn)(const WCHAR *, ULONG, PROVREG_ *);
typedef NTSTATUS(WINAPI *unregprov_fn)(const WCHAR *);
typedef NTSTATUS(WINAPI *addfnprov_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *rmfnprov_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, const WCHAR *);
typedef NTSTATUS(WINAPI *addfn_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *rmfn_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *);
typedef NTSTATUS(WINAPI *cfgfn_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, void *);
typedef NTSTATUS(WINAPI *enumfnprov_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, ULONG *, void **);
typedef ULONG(WINAPI *id_fn)(void *);

// advapi32's registry functions, resolved at run time (kernel32 stays the
// only import); a missing one answers ERROR_CALL_NOT_IMPLEMENTED.
static LONG WINAPI reg_missing_(void) {
    return ERROR_CALL_NOT_IMPLEMENTED;
}
static __typeof__(&RegOpenKeyExW) pRegOpenKeyExW_;
static __typeof__(&RegEnumKeyExW) pRegEnumKeyExW_;
static __typeof__(&RegCloseKey) pRegCloseKey_;
static __typeof__(&RegQueryInfoKeyW) pRegQueryInfoKeyW_;
static __typeof__(&RegEnumValueW) pRegEnumValueW_;
#define RegOpenKeyExW pRegOpenKeyExW_
#define RegEnumKeyExW pRegEnumKeyExW_
#define RegCloseKey pRegCloseKey_
#define RegQueryInfoKeyW pRegQueryInfoKeyW_
#define RegEnumValueW pRegEnumValueW_

static HMODULE hb, ha;
static open_fn pOpen;
static close_fn pClose;
static getp_fn pGet;
static setp_fn pSet;
static chash_fn pCreateHash;
static hdata_fn pHashData, pFinishHash;
static dup_fn pDupHash, pDupKey;
static destroy_fn pDestroyHash, pDestroyKey, pDestroySecret;
static hash1_fn pHash;
static cmh_fn pCreateMulti;
static pmo_fn pProcessMulti;
static pbkdf2_fn pPbkdf2;
static capi_fn pCapi;
static chash_fn pGenKey;  // BCryptGenerateSymmetricKey has CreateHash's shape
static crypt_fn pEncrypt, pDecrypt;
static export_fn pExport;
static import_fn pImport;
static gkp_fn pGenKP;
static fkp_fn pFin;
static importkp_fn pImportKP;
static sign_fn pSignHash;
static verify_fn pVerify;
static agree_fn pAgree;
static derive_fn pDerive;
static rand_fn pRand;
static kdf_fn pKdf;
static enuma_fn pEnumAlgs;
static enump_fn pEnumProvs;
static free_fn pFree;
static regprov_fn pRegProv;
static unregprov_fn pUnregProv;
static addfnprov_fn pAddFnProv;
static rmfnprov_fn pRmFnProv;
static addfn_fn pAddFn;
static rmfn_fn pRmFn;
static cfgfn_fn pCfgFn;
static enumfnprov_fn pEnumFnProv;

#define TPDLL L"m9_bcrypt_testprov.dll"
// The copy in the system directory the registrations name (D643: bcrypt.dll
// loads a provider's file name from System32 only).
#define SYSDLL L"minwine_m9_bcrypt_testprov.dll"
#define PROV_IMAGE L"Minwine Router Provider Image"
#define MS_PRIM L"Microsoft Primitive Provider"
#define PROV L"Minwine Router Provider"
#define BLOB_KEY L"MinwineToyKeyBlob"
#define BLOB_PUB L"MinwineToyPublicBlob"
#define A_CIPHER L"MinwineToyCipher"
#define A_HASH L"MinwineToyHash"
#define A_ASYM L"MinwineToyAsym"
#define A_AGREE L"MinwineToyAgree"
#define A_SIGN L"MinwineToySign"
#define A_RNG L"MinwineToyRng"
#define A_KDF L"MinwineToyKdf"
#define CFG_ROOT L"SYSTEM\\CurrentControlSet\\Control\\Cryptography\\Configuration"
#define PROV_ROOT L"SYSTEM\\CurrentControlSet\\Control\\Cryptography\\Providers"
#define PAT_PTR ((void *)0x5A5A5A5A5A5A5A5Aull)
#define PAT_U32 0xA5A5A5A5u

enum { V_PROV, V_V1, V_V0, V_FAIL, V_NOTABLE, V_NULLTABLE, V_NOPROPS, NVAR };
static const WCHAR *const pnames_[NVAR] = {PROV,           PROV L" V1",        PROV L" V0",     PROV L" Fail",
                                           PROV L" NoTable", PROV L" NullTable", PROV L" NoProps"};
static const char *const pkeys_[NVAR] = {"prov", "v1", "v0", "fail", "notable", "nulltable", "noprops"};
static const WCHAR *const algs_[8] = {0, A_CIPHER, A_HASH, A_ASYM, A_AGREE, A_SIGN, A_RNG, A_KDF};

// Slice 3e's providers (the families after noprops): each registered and
// unregistered inside its own family; the sweep removes leftovers silently.
#define PROV_MULTI PROV L" Multi"
#define PROV_KEYED PROV L" Keyed"
#define PROV_STRENGTH PROV L" Strength"
#define PROV_SIZES PROV L" Sizes"
#define PROV_ODD PROV L" Odd"
#define PROV_ENUM PROV L" Enum"
#define A_ENUM_CIPHER L"MinwineEnumCipher"
#define A_ENUM_HASH L"MinwineEnumHash"
// The provorder family's registrations, in registration order (their
// names sort A, B, C).
static const WCHAR *const onames_[3] = {PROV L" Order C", PROV L" Order A", PROV L" Order B"};
static const char *const okeys_[3] = {"order-c", "order-a", "order-b"};
static const WCHAR *const xnames_[] = {PROV_MULTI, PROV_KEYED, PROV_STRENGTH, PROV_SIZES, PROV_ODD,
                                       PROV_ENUM,  onames_[0], onames_[1],    onames_[2]};

// ------------------------------------------------------------ the provider's records

static CRITICAL_SECTION tpcs_;
static char tpbuf_[1 << 16];
static unsigned tplen_, tpdrop_;
static volatile LONG done_;

static void tpput_(const char *s) {
    while (*s && tplen_ < sizeof tpbuf_)
        tpbuf_[tplen_++] = *s++;
}

/// The provider's record sink: one line "tp <entry> ...", held until the
/// probe's current line ends and printed as "observe <family>-tp ...".
/// Records after the last line ("done") are dropped.
__declspec(dllexport) void MinwineRouterSink(const char *s) {
    if (done_ || !s)
        return;
    EnterCriticalSection(&tpcs_);
    const char *f = guard_name_ ? guard_name_ : "none";
    if (s[0] == 't' && s[1] == 'p' && s[2] == ' ')
        s += 3;
    if (tplen_ + 8 + slen_(f) + 4 + slen_(s) + 1 > sizeof tpbuf_) {
        tpdrop_++;
    } else {
        tpput_("observe ");
        tpput_(f);
        tpput_("-tp ");
        tpput_(s);
        tpput_("\n");
    }
    LeaveCriticalSection(&tpcs_);
}

static __attribute__((aligned(16))) unsigned char rbase_[1 << 16];

/// The buffer the provider prints object buffers against.
__declspec(dllexport) void *MinwineRouterBase(ULONG *size) {
    if (size)
        *size = sizeof rbase_;
    return rbase_;
}

static void tpflush(void) {
    EnterCriticalSection(&tpcs_);
    if (tplen_)
        out_n(tpbuf_, tplen_);
    tplen_ = 0;
    if (tpdrop_) {
        head(guard_name_ ? guard_name_ : "none", "tp-dropped");
        dec(tpdrop_);
        out("\n");
        tpdrop_ = 0;
    }
    LeaveCriticalSection(&tpcs_);
}

// ------------------------------------------------------------ output

static NTSTATUS gs;
static DWORD ge;
static int gmiss;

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

/// G of `f(...)`, or "missing" when the export is missing.
#define CALL(f, ...)                                                                                                   \
    do {                                                                                                               \
        if (!(f)) {                                                                                                    \
            gmiss = 1;                                                                                                 \
            ge = 0;                                                                                                    \
            gs = (NTSTATUS)0xC000007A;                                                                                 \
        } else {                                                                                                       \
            gmiss = 0;                                                                                                 \
            G((f)(__VA_ARGS__));                                                                                       \
        }                                                                                                              \
    } while (0)

static int ok(void) {
    return !gmiss && !ge && gs == 0;
}

/// "observe <family>-<a>[-<b>]".
static void L2(const char *a, const char *b) {
    out("observe ");
    out(guard_name_ ? guard_name_ : "none");
    out("-");
    out(a);
    if (b && *b) {
        out("-");
        out(b);
    }
}
static void L(const char *a) {
    L2(a, 0);
}

/// Ends the line, then prints the provider's records it caused.
static void nl(void) {
    out("\n");
    tpflush();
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
static void ks(const char *k, const char *v) {
    sp(k);
    out(v);
}
static void kyn(const char *k, int v) {
    ks(k, v ? "yes" : "no");
}
static void kst(const char *k) {
    sp(k);
    if (gmiss)
        out("missing");
    else if (ge) {
        out("exc:");
        hex(ge);
    } else
        hex((ULONG)gs);
}
static void kcb(const char *k, ULONG cb) {
    if (cb == PAT_U32)
        ks(k, "untouched");
    else
        kd(k, cb);
}
static void khex(const char *k, const UCHAR *p, ULONG n) {
    sp(k);
    if (!n)
        out("-");
    put_hexbytes(p, n > 256 ? 256 : n);
}
static void kw(const char *k, const WCHAR *w) {
    sp(k);
    put_name(w, wlen(w));
}

static int loaded(void) {
    return GetModuleHandleW(SYSDLL) != 0;
}
static void kload(void) {
    kyn("loaded", loaded());
}

/// The provider's number of `h`, 0 when it is not one of its objects or
/// the provider is not loaded.
static ULONG provid(BH h) {
    HMODULE m = GetModuleHandleW(SYSDLL);
    id_fn f = m ? (id_fn)(void *)GetProcAddress(m, "MinwineTestProvId") : 0;
    return f && h ? f(h) : 0;
}

/// " k=untouched|null|provider#<n>|wrapped".
static void kh(const char *k, BH h) {
    sp(k);
    if (h == PAT_PTR)
        out("untouched");
    else if (!h)
        out("null");
    else {
        ULONG n = provid(h);
        if (n) {
            out("provider#");
            dec(n);
        } else
            out("wrapped");
    }
}

/// " at-buffer=yes|no" after a create or duplicate that succeeded: is the
/// handle the caller got the object buffer it gave (D644 item 5)?
static void kat(BH h, const void *buf) {
    if (ok() && h != PAT_PTR)
        kyn("at-buffer", h == (BH)buf);
}

/// " st=<status> res=<n>[ out=<hex>]": a call that fills `p`.
static void kres(ULONG res, const UCHAR *p) {
    kst("st");
    kcb("res", res);
    if (ok() && p && res != PAT_U32)
        khex("out", p, res);
}

// ------------------------------------------------------------ loading

static int child_;  // running as "--child <family>"

static FARPROC gp(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (!p && !child_) {
        out("observe missing ");
        out(n);
        out("\n");
    }
    return p;
}

#define GP(var, name) var = (__typeof__(var))(void *)gp(hb, name)
#define GPR(var, name)                                                                                                 \
    do {                                                                                                               \
        var = (__typeof__(var))(void *)gp(ha, name);                                                                   \
        if (!var)                                                                                                      \
            var = (__typeof__(var))(void *)reg_missing_;                                                               \
    } while (0)

static void load_all(void) {
    SetLastError(0);
    hb = LoadLibraryW(L"bcrypt.dll");
    DWORD e = GetLastError();
    ha = LoadLibraryW(L"advapi32.dll");
    if (!child_) {
        out("observe load-modules");
        ks("bcrypt", hb ? "set" : "null");
        kd("error", hb ? 0 : (long long)e);
        ks("advapi32", ha ? "set" : "null");
        out("\n");
    }
    GP(pOpen, "BCryptOpenAlgorithmProvider");
    GP(pClose, "BCryptCloseAlgorithmProvider");
    GP(pGet, "BCryptGetProperty");
    GP(pSet, "BCryptSetProperty");
    GP(pCreateHash, "BCryptCreateHash");
    GP(pHashData, "BCryptHashData");
    GP(pFinishHash, "BCryptFinishHash");
    GP(pDupHash, "BCryptDuplicateHash");
    GP(pDestroyHash, "BCryptDestroyHash");
    GP(pHash, "BCryptHash");
    GP(pCreateMulti, "BCryptCreateMultiHash");
    GP(pProcessMulti, "BCryptProcessMultiOperations");
    GP(pPbkdf2, "BCryptDeriveKeyPBKDF2");
    GP(pCapi, "BCryptDeriveKeyCapi");
    GP(pGenKey, "BCryptGenerateSymmetricKey");
    GP(pEncrypt, "BCryptEncrypt");
    GP(pDecrypt, "BCryptDecrypt");
    GP(pExport, "BCryptExportKey");
    GP(pImport, "BCryptImportKey");
    GP(pDupKey, "BCryptDuplicateKey");
    GP(pDestroyKey, "BCryptDestroyKey");
    GP(pGenKP, "BCryptGenerateKeyPair");
    GP(pFin, "BCryptFinalizeKeyPair");
    GP(pImportKP, "BCryptImportKeyPair");
    GP(pSignHash, "BCryptSignHash");
    GP(pVerify, "BCryptVerifySignature");
    GP(pAgree, "BCryptSecretAgreement");
    GP(pDerive, "BCryptDeriveKey");
    GP(pDestroySecret, "BCryptDestroySecret");
    GP(pRand, "BCryptGenRandom");
    GP(pKdf, "BCryptKeyDerivation");
    GP(pEnumAlgs, "BCryptEnumAlgorithms");
    GP(pEnumProvs, "BCryptEnumProviders");
    GP(pFree, "BCryptFreeBuffer");
    GP(pRegProv, "BCryptRegisterProvider");
    GP(pUnregProv, "BCryptUnregisterProvider");
    GP(pAddFnProv, "BCryptAddContextFunctionProvider");
    GP(pRmFnProv, "BCryptRemoveContextFunctionProvider");
    GP(pAddFn, "BCryptAddContextFunction");
    GP(pRmFn, "BCryptRemoveContextFunction");
    GP(pCfgFn, "BCryptConfigureContextFunction");
    GP(pEnumFnProv, "BCryptEnumContextFunctionProviders");
    GPR(pRegOpenKeyExW_, "RegOpenKeyExW");
    GPR(pRegEnumKeyExW_, "RegEnumKeyExW");
    GPR(pRegCloseKey_, "RegCloseKey");
    GPR(pRegQueryInfoKeyW_, "RegQueryInfoKeyW");
    GPR(pRegEnumValueW_, "RegEnumValueW");
}

// The provider's full path, next to this program; its copy in the system
// directory; a path whose directory does not exist but whose file name is
// the copy's (does bcrypt.dll keep only the file name? D643).
static WCHAR dllpath_[MAX_PATH + 64];
static WCHAR syspath_[MAX_PATH + 64];
static WCHAR nodir_[MAX_PATH + 64];
static WCHAR sysname_[] = SYSDLL;
static int dll_exists_;

static void find_dll(void) {
    DWORD n = GetModuleFileNameW(0, dllpath_, MAX_PATH);
    while (n && dllpath_[n - 1] != '\\' && dllpath_[n - 1] != '/')
        n--;
    wput(dllpath_ + n, TPDLL);
    dll_exists_ = GetFileAttributesW(dllpath_) != INVALID_FILE_ATTRIBUTES;
    UINT m = GetSystemDirectoryW(syspath_, MAX_PATH);
    wput(wput(syspath_ + m, L"\\"), SYSDLL);
    // The system directory's drive, a directory that does not exist.
    nodir_[0] = syspath_[0];
    wput(wput(nodir_ + 1, L":\\MinwineNoSuchDirectory\\"), SYSDLL);
}

static int sys_exists(void) {
    return GetFileAttributesW(syspath_) != INVALID_FILE_ATTRIBUTES;
}

// The registrations: "Minwine Router Provider" lists every interface with
// its toy algorithm; each variant lists the hash interface only.
static WCHAR *fn1_[] = {(WCHAR *)A_CIPHER};
static WCHAR *fn2_[] = {(WCHAR *)A_HASH};
static WCHAR *fn3_[] = {(WCHAR *)A_ASYM};
static WCHAR *fn4_[] = {(WCHAR *)A_AGREE};
static WCHAR *fn5_[] = {(WCHAR *)A_SIGN};
static WCHAR *fn6_[] = {(WCHAR *)A_RNG};
static WCHAR *fn7_[] = {(WCHAR *)A_KDF};
static IFREG_ if_[7] = {{1, P_CRYPT_LOCAL, 1, fn1_}, {2, P_CRYPT_LOCAL, 1, fn2_}, {3, P_CRYPT_LOCAL, 1, fn3_},
                        {4, P_CRYPT_LOCAL, 1, fn4_}, {5, P_CRYPT_LOCAL, 1, fn5_}, {6, P_CRYPT_LOCAL, 1, fn6_},
                        {7, P_CRYPT_LOCAL, 1, fn7_}};
static IFREG_ *ifs_all_[7] = {&if_[0], &if_[1], &if_[2], &if_[3], &if_[4], &if_[5], &if_[6]};
static IFREG_ *ifs_hash_[1] = {&if_[1]};
static IMGREG_ um_all_ = {sysname_, 7, ifs_all_};
static IMGREG_ um_hash_ = {sysname_, 1, ifs_hash_};
static PROVREG_ reg_all_ = {0, 0, &um_all_, 0};
static PROVREG_ reg_hash_ = {0, 0, &um_hash_, 0};
// Slice 3e: the asymmetric encryption interface only (Strength); the cipher
// and hash interfaces (Sizes, Odd); the Enum names (Enum).
static IFREG_ *ifs_asym_[1] = {&if_[2]};
static IFREG_ *ifs_ch_[2] = {&if_[0], &if_[1]};
static WCHAR *fne1_[] = {(WCHAR *)A_ENUM_CIPHER};
static WCHAR *fne2_[] = {(WCHAR *)A_ENUM_HASH};
static IFREG_ ife_[2] = {{1, P_CRYPT_LOCAL, 1, fne1_}, {2, P_CRYPT_LOCAL, 1, fne2_}};
static IFREG_ *ifs_enum_[2] = {&ife_[0], &ife_[1]};
static IMGREG_ um_asym_ = {sysname_, 1, ifs_asym_};
static IMGREG_ um_ch_ = {sysname_, 2, ifs_ch_};
static IMGREG_ um_enum_ = {sysname_, 2, ifs_enum_};
static PROVREG_ reg_asym_ = {0, 0, &um_asym_, 0};
static PROVREG_ reg_ch_ = {0, 0, &um_ch_, 0};
static PROVREG_ reg_enum_ = {0, 0, &um_enum_, 0};

// ------------------------------------------------------------ the registry digest
// As m9_bcrypt_config_probe's: every key and value below HKLM\<root>,
// depth first in enumeration order, folded into an FNV-1a digest.

static unsigned long long rdigest_;
static unsigned char rval_[1 << 16];
static WCHAR rname_[16384];
static WCHAR rfull_[2048];

static void rfeed(const void *p, unsigned n) {
    const unsigned char *b = p;
    for (unsigned i = 0; i < n; i++) {
        rdigest_ ^= b[i];
        rdigest_ *= 0x100000001b3ull;
    }
}

static void put_regpath(const WCHAR *s) {
    unsigned n = wlen(s);
    if (n == 0)
        out("(root)");
    for (unsigned i = 0; i < n;) {
        unsigned j = i;
        while (j < n && s[j] != '\\')
            j++;
        if (j > i)
            put_name(s + i, j - i);
        if (j < n)
            out("/");
        i = j + 1;
    }
}

static void regwalk(const char *tag, unsigned rootlen, int depth, int print) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, rfull_, 0, KEY_READ, &k);
    const WCHAR *rel = rfull_ + rootlen + (rfull_[rootlen] == '\\' ? 1 : 0);
    rfeed(rel, 2 * wlen(rel));
    if (r != 0) {
        rfeed(&r, 4);
        return;
    }
    if (print) {
        L2(tag, "key");
        out(" ");
        put_regpath(rel);
        out("\n");
    }
    for (DWORD i = 0;; i++) {
        DWORD nn = N(rname_), t = 0, sz = sizeof rval_;
        if (RegEnumValueW(k, i, rname_, &nn, 0, &t, rval_, &sz) != 0)
            break;
        rfeed(rname_, 2 * nn);
        rfeed(&t, 4);
        rfeed(rval_, sz);
        if (!print)
            continue;
        L2(tag, "value");
        out(" ");
        put_regpath(rel);
        out(" name=");
        put_name(rname_, nn);
        kd("type", t);
        kd("len", sz);
        sp("data");
        if ((t == REG_SZ || t == REG_EXPAND_SZ || t == REG_MULTI_SZ) && sz % 2 == 0 && sz <= 16384)
            put_name((const WCHAR *)rval_, sz / 2);
        else
            put_bytes(rval_, sz);
        out("\n");
    }
    if (depth < 12) {
        for (DWORD i = 0;; i++) {
            WCHAR sub[256];
            DWORD nn = N(sub);
            if (RegEnumKeyExW(k, i, sub, &nn, 0, 0, 0, 0) != 0)
                break;
            unsigned len = wlen(rfull_);
            if (len + 1 + nn + 1 >= N(rfull_))
                continue;
            rfull_[len] = '\\';
            for (DWORD j = 0; j < nn; j++)
                rfull_[len + 1 + j] = sub[j];
            rfull_[len + 1 + nn] = 0;
            regwalk(tag, rootlen, depth + 1, print);
            rfull_[len] = 0;
        }
    }
    RegCloseKey(k);
}

static unsigned long long regtree(const char *tag, const WCHAR *root, int print) {
    rdigest_ = 0xcbf29ce484222325ull;
    wput(rfull_, root);
    regwalk(tag, wlen(root), 0, print);
    return rdigest_;
}

static unsigned long long cfg_digest0, prov_digest0;
static int digests_taken_;

// ------------------------------------------------------------ helpers

/// Opens `alg` of `prov`: " st= h= loaded=" on line <a>[-<b>]; the handle
/// or 0. `rel`: print the handle relation (not for the primitive provider).
static BH open2(const char *a, const char *b, const WCHAR *alg, const WCHAR *prov, ULONG flags, int rel) {
    BH h = PAT_PTR;
    CALL(pOpen, &h, alg, prov, flags);
    L2(a, b);
    kst("st");
    if (rel)
        kh("h", h);
    kload();
    nl();
    return ok() && h != PAT_PTR ? h : 0;
}
static BH open_(const char *a, const WCHAR *alg, const WCHAR *prov, ULONG flags) {
    return open2(a, 0, alg, prov, flags, 1);
}

static void close_(const char *a, BH h) {
    if (!h)
        return;
    CALL(pClose, h, 0);
    L(a);
    kst("st");
    kload();
    nl();
}

static void destroy_(const char *a, destroy_fn f, BH h) {
    if (!h)
        return;
    CALL(f, h);
    L(a);
    kst("st");
    nl();
}

static int skipped(BH h) {
    if (h)
        return 0;
    L("skipped");
    ks("reason", "no-handle");
    nl();
    return 1;
}

/// A DWORD property: size query, then the value.
static ULONG prop_dword(const char *a, BH h, const WCHAR *name) {
    ULONG res = PAT_U32, res2 = PAT_U32, v = PAT_U32;
    CALL(pGet, h, name, 0, 0, &res, 0);
    L(a);
    kst("size");
    kcb("size-res", res);
    CALL(pGet, h, name, (UCHAR *)&v, 4, &res2, 0);
    kst("st");
    kcb("res", res2);
    int good = ok();
    if (good)
        kcb("value", v);
    nl();
    return good ? v : 0;
}

static void prop_name(const char *a, BH h, const WCHAR *name) {
    ULONG res = PAT_U32, res2 = PAT_U32;
    WCHAR w[64];
    zero(w, sizeof w);
    CALL(pGet, h, name, 0, 0, &res, 0);
    L(a);
    kst("size");
    kcb("size-res", res);
    CALL(pGet, h, name, (UCHAR *)w, sizeof w - 2, &res2, 0);
    kst("st");
    kcb("res", res2);
    if (ok())
        kw("value", w);
    nl();
}

static int tpob_at(unsigned off) {
    return rbase_[off] == 'T' && rbase_[off + 1] == 'P' && rbase_[off + 2] == 'O' && rbase_[off + 3] == 'B';
}

static void hdata(const char *a, BH h, const char *s) {
    CALL(pHashData, h, (UCHAR *)s, slen_(s), 0);
    L(a);
    kst("st");
    nl();
}

static void hfinish(const char *a, BH h, ULONG n) {
    UCHAR o[16];
    fill(o, sizeof o, 0xEE);
    CALL(pFinishHash, h, o, n, 0);
    L(a);
    kst("st");
    if (ok())
        khex("out", o, n);
    nl();
}

static BH genkey(const char *a, BH alg, UCHAR *obj, ULONG cbObj, const char *secret) {
    BH k = PAT_PTR;
    CALL(pGenKey, alg, &k, obj, cbObj, (UCHAR *)secret, slen_(secret), 0);
    L(a);
    kst("st");
    kh("k", k);
    kat(k, obj);
    nl();
    return ok() && k != PAT_PTR ? k : 0;
}

/// GenerateKeyPair(len) and FinalizeKeyPair on one line.
static BH genkp(const char *a, BH alg, ULONG len) {
    BH k = PAT_PTR;
    CALL(pGenKP, alg, &k, len, 0);
    L(a);
    kst("st");
    kh("k", k);
    if (!ok() || k == PAT_PTR) {
        nl();
        return 0;
    }
    CALL(pFin, k, 0);
    kst("finalize");
    nl();
    return k;
}

/// Encrypt or Decrypt `n` bytes of `in` into `o`: size query, then data.
static ULONG xcrypt(const char *a, crypt_fn f, BH k, const UCHAR *in, ULONG n, UCHAR *iv, ULONG cbiv, UCHAR *o) {
    ULONG res = PAT_U32, res2 = PAT_U32;
    CALL(f, k, (UCHAR *)in, n, 0, iv, cbiv, 0, 0, &res, 0);
    L(a);
    kst("size");
    kcb("size-res", res);
    CALL(f, k, (UCHAR *)in, n, 0, iv, cbiv, o, 256, &res2, 0);
    kres(res2, o);
    if (iv)
        khex("iv-after", iv, cbiv);
    nl();
    return ok() ? res2 : 0;
}

/// ExportKey: size query, then data into `o`; the size or 0.
static ULONG export_(const char *a, BH k, BH exp, const WCHAR *blob, UCHAR *o) {
    ULONG res = PAT_U32, res2 = PAT_U32;
    CALL(pExport, k, exp, blob, 0, 0, &res, 0);
    L(a);
    kst("size");
    kcb("size-res", res);
    CALL(pExport, k, exp, blob, o, 256, &res2, 0);
    kres(res2, o);
    nl();
    return ok() ? res2 : 0;
}

static int same_bytes(const UCHAR *a, const UCHAR *b, ULONG n) {
    for (ULONG i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// " k=<status>[:<count>:<names>]" of BCryptEnumProviders(alg).
static void kenump(const char *k, const WCHAR *alg) {
    ULONG c = 0;
    void *p = 0;
    CALL(pEnumProvs, alg, &c, &p, 0);
    kst(k);
    if (ok() && p) {
        out(":");
        dec(c);
        for (ULONG i = 0; i < c && i < 16; i++) {
            out(":");
            const WCHAR *w = ((WCHAR **)p)[i];
            put_name(w, wlen(w));
        }
        if (pFree)
            pFree(p);
    }
}

/// " k=<status>[:<count>] toy=yes|no" of BCryptEnumAlgorithms(hash).
static void kenuma(const char *k) {
    ULONG c = 0;
    void *p = 0;
    CALL(pEnumAlgs, 2, &c, &p, 0);
    kst(k);
    int toy = 0;
    if (ok() && p) {
        out(":");
        dec(c);
        for (ULONG i = 0; i < c; i++)
            toy |= weq(((ALGID_ *)p)[i].pszName, A_HASH);
        if (pFree)
            pFree(p);
    }
    kyn("toy", toy);
}

/// " k=<status>[:<count>:<names>]" of Default's providers of MinwineToyHash.
static void kdefault(const char *k) {
    ULONG cb = 0;
    void *p = 0;
    CALL(pEnumFnProv, P_CRYPT_LOCAL, L"Default", 2, A_HASH, &cb, &p);
    kst(k);
    if (ok() && p) {
        const LIST_ *l = p;
        out(":");
        dec(l->c);
        for (ULONG i = 0; i < l->c && i < 16; i++) {
            out(":");
            put_name(l->rg[i], wlen(l->rg[i]));
        }
        if (pFree)
            pFree(p);
    }
}

static int fn_in_default_;

/// MinwineToyHash's provider `v` put first in Default. The function is
/// added to Default first (BCryptAddContextFunction, last), once until
/// default_restore removes it, so the restore takes the documented path.
static void default_add(const char *a, int v) {
    L2(a, pkeys_[v]);
    if (!fn_in_default_) {
        CALL(pAddFn, P_CRYPT_LOCAL, L"Default", 2, A_HASH, P_CRYPT_PRIORITY_BOTTOM);
        kst("add-function");
        fn_in_default_ = ok();
    }
    CALL(pAddFnProv, P_CRYPT_LOCAL, L"Default", 2, A_HASH, pnames_[v], P_CRYPT_PRIORITY_TOP);
    kst("add");
    kdefault("default");
    nl();
}

static void default_rm(const char *a, int v) {
    CALL(pRmFnProv, P_CRYPT_LOCAL, L"Default", 2, A_HASH, pnames_[v]);
    L2(a, pkeys_[v]);
    kst("st");
    kdefault("default");
    nl();
}

/// Every provider of MinwineToyHash out of Default, then the function.
static void default_restore(const char *a) {
    for (int v = 0; v < NVAR; v++)
        CALL(pRmFnProv, P_CRYPT_LOCAL, L"Default", 2, A_HASH, pnames_[v]);
    // The function's key (adding a provider creates it): configuring it
    // with NULL deletes it (config probe r2 `r2-configure-fn-null`), so
    // removing the function leaves nothing behind.
    CALL(pCfgFn, P_CRYPT_LOCAL, L"Default", 2, A_HASH, 0);
    L(a);
    kst("configure-null");
    CALL(pRmFn, P_CRYPT_LOCAL, L"Default", 2, A_HASH);
    fn_in_default_ = 0;
    kst("remove-function");
    kdefault("default");
    nl();
}

/// Undo whatever an earlier run (or this one) left: the toy functions'
/// providers in Default, the functions, the seven registrations (and,
/// uncounted, slice 3e's).
static void sweep(const char *a) {
    int fp = 0, fn = 0, un = 0;
    for (ULONG i = 1; i <= 7; i++)
        for (int v = 0; v < NVAR; v++) {
            CALL(pRmFnProv, P_CRYPT_LOCAL, L"Default", i, algs_[i], pnames_[v]);
            fp += ok();
        }
    for (ULONG i = 1; i <= 7; i++) {
        CALL(pCfgFn, P_CRYPT_LOCAL, L"Default", i, algs_[i], 0);
        CALL(pRmFn, P_CRYPT_LOCAL, L"Default", i, algs_[i]);
        fn += ok();
    }
    for (int v = 0; v < NVAR; v++) {
        CALL(pUnregProv, pnames_[v]);
        un += ok();
    }
    // Slice 3e's registrations, which their families remove themselves:
    // silently, so the counts stay r3's.
    for (unsigned i = 0; i < N(xnames_); i++)
        CALL(pUnregProv, xnames_[i]);
    L(a);
    kd("fnprov-removed", fp);
    kd("fn-removed", fn);
    kd("unregistered", un);
    nl();
}

// ------------------------------------------------------------ setup

static void fam_setup(void) {
    L("dll");
    kyn("exists", dll_exists_);
    kload();
    nl();
    sweep("sweep");
    // The copy the registrations name (D643), over any leftover; the
    // cleanup family deletes it.
    SetLastError(0);
    BOOL copied = CopyFileW(dllpath_, syspath_, FALSE);
    DWORD ce = GetLastError();
    L("copy");
    if (copied)
        ks("st", "ok");
    else
        kd("error", ce);
    kyn("exists", sys_exists());
    nl();
    cfg_digest0 = regtree("x", CFG_ROOT, 0);
    prov_digest0 = regtree("x", PROV_ROOT, 0);
    digests_taken_ = 1;
    L("digest");
    ks("taken", "yes");
    nl();
    for (int v = 0; v < NVAR; v++) {
        CALL(pRegProv, pnames_[v], 0, v == V_PROV ? &reg_all_ : &reg_hash_);
        L2("register", pkeys_[v]);
        kst("st");
        nl();
    }
    L("enum");
    kenuma("algorithms");
    kenump("providers", A_HASH);
    kdefault("default");
    kload();
    nl();
}

// ------------------------------------------------------------ image

// Where 26100 looks for a registered image (D643): the same DLL registered
// under PROV_IMAGE (the provider answers any other name with its full
// tables) by the copy's bare file name, by its full path in the system
// directory, by a path whose directory does not exist but whose file name
// is the copy's, and by its full path next to this program (r1's
// registration, 0xC0000135 there); each opened by name and closed.
static IMGREG_ um_image_ = {0, 1, ifs_hash_};
static PROVREG_ reg_image_ = {0, 0, &um_image_, 0};

static void fam_image(void) {
    static const struct {
        const char *k;
        WCHAR *image;
    } c[] = {{"bare", sysname_}, {"system-full", syspath_}, {"nodir-full", nodir_}, {"progdir-full", dllpath_}};
    for (unsigned i = 0; i < N(c); i++) {
        um_image_.pszImage = c[i].image;
        CALL(pUnregProv, PROV_IMAGE);
        CALL(pRegProv, PROV_IMAGE, 0, &reg_image_);
        L2("register", c[i].k);
        kst("st");
        nl();
        BH h = open_(c[i].k, A_HASH, PROV_IMAGE, 0);
        if (h)
            close_("close", h);
        CALL(pUnregProv, PROV_IMAGE);
        L2("unregister", c[i].k);
        kst("st");
        kload();
        nl();
    }
}

// ------------------------------------------------------------ hash

static void fam_hash(void) {
    BH h = open_("open-exact", A_HASH, PROV, 0);
    BH hl = open_("open-lowerprov", A_HASH, L"minwine router provider", 0);
    BH hla = open_("open-loweralg", L"minwinetoyhash", PROV, 0);
    BH hm = open_("open-hmac", A_HASH, PROV, 8);
    BH hr = open_("open-reusable", A_HASH, PROV, 0x20);
    BH hx = open_("open-multi", A_HASH, PROV, 0x40);
    // Two opens' handles: "same" would mean bcrypt.dll hands out one object.
    L("relation");
    ks("exact-lowerprov", h && hl ? rel((unsigned long long)h, (unsigned long long)hl) : "n/a");
    ks("exact-hmac", h && hm ? rel((unsigned long long)h, (unsigned long long)hm) : "n/a");
    nl();
    close_("close-lowerprov", hl);
    close_("close-loweralg", hla);
    close_("close-reusable", hr);
    if (skipped(h)) {
        close_("close-hmac", hm);
        close_("close-multi", hx);
        return;
    }
    // The provider says ObjectLength 100 (D644 item 5: is the caller's
    // answer still the provider's plus 62?) and HashBlockLength 16.
    ULONG objlen = prop_dword("prop-objlen", h, L"ObjectLength");
    prop_dword("prop-hashlen", h, L"HashDigestLength");
    prop_dword("prop-hashblock", h, L"HashBlockLength");
    prop_name("prop-algname", h, L"AlgorithmName");
    if (objlen == 0 || objlen > 1024)
        objlen = 64;
    zero(rbase_, 8192);

    BH hb_ = PAT_PTR, hn = PAT_PTR, hs = PAT_PTR, hd = PAT_PTR, hsm = PAT_PTR;
    CALL(pCreateHash, h, &hb_, rbase_, objlen, 0, 0, 0);
    L("create-base");
    kst("st");
    kh("h", hb_);
    kat(hb_, rbase_);
    kyn("tpob", tpob_at(0));
    nl();
    if (!ok() || hb_ == PAT_PTR)
        hb_ = 0;
    // A 16-byte object buffer, shorter than the router's 32 (D644 item 5).
    CALL(pCreateHash, h, &hsm, rbase_ + 4096, 16, 0, 0, 0);
    L("create-small");
    kst("st");
    kh("h", hsm);
    kat(hsm, rbase_ + 4096);
    kyn("tpob", tpob_at(4096));
    nl();
    if (!ok() || hsm == PAT_PTR)
        hsm = 0;
    if (hsm) {
        hdata("small-data", hsm, "abc");
        hfinish("small-finish", hsm, 8);
        destroy_("destroy-small", pDestroyHash, hsm);
    }
    CALL(pCreateHash, h, &hn, 0, 0, 0, 0, 0);
    L("create-null");
    kst("st");
    kh("h", hn);
    kat(hn, 0);
    nl();
    if (!ok() || hn == PAT_PTR)
        hn = 0;
    CALL(pCreateHash, h, 0, 0, 0, 0, 0, 0);
    L("create-nullout");
    kst("st");
    nl();
    CALL(pCreateHash, h, &hs, 0, 0, (UCHAR *)"key1", 4, 0);
    L("create-secret");
    kst("st");
    kh("h", hs);
    kat(hs, 0);
    nl();
    if (!ok() || hs == PAT_PTR)
        hs = 0;

    hdata("data-abc", hb_, "abc");
    hfinish("finish", hb_, 8);
    hfinish("finish-short", hb_, 4);
    hdata("data-abc2", hb_, "abc");
    CALL(pDupHash, hb_, &hd, rbase_ + 1024, objlen, 0);
    L("duplicate");
    kst("st");
    kh("h", hd);
    kat(hd, rbase_ + 1024);
    kyn("tpob", tpob_at(1024));
    nl();
    if (!ok() || hd == PAT_PTR)
        hd = 0;
    hdata("data-def", hb_, "def");
    hdata("dup-data-xyz", hd, "xyz");
    hfinish("finish-orig", hb_, 8);
    hfinish("finish-dup", hd, 8);
    prop_dword("hash-prop-hashlen", hb_, L"HashDigestLength");
    hdata("secret-data", hs, "abc");
    hfinish("secret-finish", hs, 8);
    hdata("null-data", hn, "abc");
    hfinish("null-finish", hn, 8);
    L("tpob");
    kyn("base0", tpob_at(0));
    kyn("base1024", tpob_at(1024));
    nl();
    destroy_("destroy-base", pDestroyHash, hb_);
    destroy_("destroy-dup", pDestroyHash, hd);
    destroy_("destroy-secret", pDestroyHash, hs);
    destroy_("destroy-null", pDestroyHash, hn);

    // BCryptHash, plain and keyed through the HMAC handle.
    UCHAR o[64];
    fill(o, sizeof o, 0xEE);
    CALL(pHash, h, 0, 0, (UCHAR *)"abc", 3, o, 8);
    L("oneshot");
    kst("st");
    if (ok())
        khex("out", o, 8);
    nl();
    fill(o, sizeof o, 0xEE);
    CALL(pHash, hm, (UCHAR *)"key1", 4, (UCHAR *)"abc", 3, o, 8);
    L("oneshot-hmac");
    kst("st");
    if (ok())
        khex("out", o, 8);
    nl();

    // Multi-hash: on the plain handle and on one opened with BCRYPT_MULTI_FLAG.
    BH handles[2] = {h, hx};
    static const char *const mk[2] = {"multi-plain", "multi-flag"};
    for (int i = 0; i < 2; i++) {
        BH mh = PAT_PTR;
        CALL(pCreateMulti, handles[i], &mh, 2, 0, 0, 0, 0, 0);
        L2(mk[i], "create");
        kst("st");
        kh("h", mh);
        kat(mh, 0);
        nl();
        if (!ok() || mh == PAT_PTR)
            continue;
        UCHAR m0[8], m1[8];
        fill(m0, 8, 0xEE);
        fill(m1, 8, 0xEE);
        MHOP_ ops[4] = {{0, 1, (UCHAR *)"abc", 3}, {1, 1, (UCHAR *)"xy", 2}, {0, 2, m0, 8}, {1, 2, m1, 8}};
        CALL(pProcessMulti, mh, 1, ops, sizeof ops, 0);
        L2(mk[i], "process");
        kst("st");
        khex("out0", m0, 8);
        khex("out1", m1, 8);
        nl();
        destroy_(i ? "multi-flag-destroy" : "multi-plain-destroy", pDestroyHash, mh);
    }

    // The version-1 table: no multi-hash entries.
    BH hv = open_("v1-open", A_HASH, pnames_[V_V1], 0);
    if (hv) {
        BH mh = PAT_PTR;
        CALL(pCreateMulti, hv, &mh, 2, 0, 0, 0, 0, 0);
        L("v1-multi");
        kst("st");
        kh("h", mh);
        nl();
        if (ok() && mh != PAT_PTR)
            destroy_("v1-multi-destroy", pDestroyHash, mh);
        BH h1 = PAT_PTR;
        CALL(pCreateHash, hv, &h1, 0, 0, 0, 0, 0);
        L("v1-create");
        kst("st");
        kh("h", h1);
        kat(h1, 0);
        nl();
        if (ok() && h1 != PAT_PTR) {
            hdata("v1-data", h1, "abc");
            hfinish("v1-finish", h1, 8);
            destroy_("v1-destroy", pDestroyHash, h1);
        }
        close_("v1-close", hv);
    }

    // The compositions (D641 item 3).
    fill(o, sizeof o, 0xEE);
    CALL(pPbkdf2, hm, (UCHAR *)"pw", 2, (UCHAR *)"salt", 4, 2, o, 16, 0);
    L("pbkdf2");
    kst("st");
    if (ok())
        khex("out", o, 16);
    nl();
    BH hc = PAT_PTR;
    CALL(pCreateHash, h, &hc, 0, 0, 0, 0, 0);
    if (ok() && hc != PAT_PTR) {
        CALL(pHashData, hc, (UCHAR *)"abc", 3, 0);
        fill(o, sizeof o, 0xEE);
        CALL(pCapi, hc, 0, o, 16, 0);
        L("capi");
        kst("st");
        if (ok())
            khex("out", o, 16);
        nl();
        destroy_("capi-destroy", pDestroyHash, hc);
    }

    close_("close-exact", h);
    close_("close-hmac", hm);
    close_("close-multi", hx);
}

// ------------------------------------------------------------ unnamed

// Each unnamed family is a child of its own with one Default
// configuration (D644 items 7 and 9): does a fresh process's open with no
// provider name follow Default's order, passing over a failing provider?
// Each restores Default before it ends.

/// Default restored, then what BCryptEnumProviders lists.
static void unnamed_end(void) {
    default_restore("restore");
    L("restored");
    kenump("providers", A_HASH);
    nl();
}

/// An open of MinwineToyHash with no provider name, and its close.
static void unnamed_open(const char *a, const char *c) {
    BH h = open2(a, 0, A_HASH, 0, 0, 1);
    close_(c, h);
}

/// Default lists "Minwine Router Provider" only; then every variant by name.
static void fam_unnamed_prov(void) {
    default_add("add", V_PROV);
    L("after-add");
    kenuma("algorithms");
    kenump("providers", A_HASH);
    nl();
    unnamed_open("open", "close");
    static const int named[] = {V_V1, V_V0, V_NOTABLE, V_FAIL};
    for (unsigned i = 0; i < N(named); i++) {
        BH hv = open2("named", pkeys_[named[i]], A_HASH, pnames_[named[i]], 0, 1);
        close_("named-close", hv);
    }
    unnamed_end();
}

/// Default lists variant `v` first, "Minwine Router Provider" second.
static void unnamed_top(int v) {
    default_add("add", V_PROV);
    default_add("top", v);
    unnamed_open("open", "close");
    unnamed_end();
}
static void fam_unnamed_v0top(void) {
    unnamed_top(V_V0);
}
static void fam_unnamed_notabletop(void) {
    unnamed_top(V_NOTABLE);
}
static void fam_unnamed_failtop(void) {
    unnamed_top(V_FAIL);
}
static void fam_unnamed_nopropstop(void) {
    unnamed_top(V_NOPROPS);
}

/// Default lists the failing provider only.
static void fam_unnamed_failonly(void) {
    default_add("add", V_FAIL);
    unnamed_open("open", "close");
    unnamed_end();
}

/// One process, Default changed between its opens: [PROV], then [Fail,
/// PROV], then [Fail]. A choice made once per process would keep PROV.
static void fam_unnamed_cache(void) {
    default_add("add", V_PROV);
    unnamed_open("open-1", "close-1");
    default_add("top", V_FAIL);
    unnamed_open("open-2", "close-2");
    default_rm("remove", V_PROV);
    unnamed_open("open-3", "close-3");
    unnamed_end();
}

// ------------------------------------------------------------ cipher

static void fam_cipher(void) {
    BH a = open_("open", A_CIPHER, PROV, 0);
    if (skipped(a))
        return;
    ULONG objlen = prop_dword("prop-objlen", a, L"ObjectLength");
    prop_dword("prop-blocklen", a, L"BlockLength");
    if (objlen == 0 || objlen > 1024)
        objlen = 64;
    zero(rbase_, 8192);
    BH k1 = genkey("key", a, rbase_, objlen, "0123456789abcdef");
    L("key-tpob");
    kyn("base0", tpob_at(0));
    nl();
    // A 16-byte object buffer, shorter than the router's 32 (D644 item 5).
    BH ks_ = genkey("key-small", a, rbase_ + 4096, 16, "smallkey");
    L("key-small-tpob");
    kyn("base4096", tpob_at(4096));
    nl();
    destroy_("destroy-key-small", pDestroyKey, ks_);
    static const UCHAR msg[] = "hello router";
    UCHAR iv[4] = {1, 2, 3, 4}, ct[256], pt[256], blob[256], blob2[256], c2[256];
    ULONG n = xcrypt("encrypt", pEncrypt, k1, msg, 12, iv, 4, ct);
    ULONG m = xcrypt("decrypt", pDecrypt, k1, ct, n, iv, 4, pt);
    L("roundtrip");
    kyn("same", n == 12 && m == 12 && same_bytes(pt, msg, 12));
    nl();
    BH k2 = genkey("key2", a, 0, 0, "K2");
    ULONG nb = export_("export-null", k1, 0, BLOB_KEY, blob);
    ULONG nb2 = export_("export-key2", k1, k2, BLOB_KEY, blob2);
    BH k3 = PAT_PTR;
    CALL(pImport, a, k2, BLOB_KEY, &k3, 0, 0, blob2, nb2, 0);
    L("import-key2");
    kst("st");
    kh("k", k3);
    kat(k3, 0);
    nl();
    if (!ok() || k3 == PAT_PTR)
        k3 = 0;
    if (k3) {
        UCHAR iv3[4] = {1, 2, 3, 4};
        ULONG n3 = xcrypt("import-encrypt", pEncrypt, k3, msg, 12, iv3, 4, c2);
        L("import-same");
        kyn("same", n3 == n && same_bytes(c2, ct, n));
        nl();
    }
    BH k4 = PAT_PTR;
    CALL(pDupKey, k1, &k4, rbase_ + 2048, objlen, 0);
    L("duplicate");
    kst("st");
    kh("k", k4);
    kat(k4, rbase_ + 2048);
    kyn("tpob", tpob_at(2048));
    nl();
    if (!ok() || k4 == PAT_PTR)
        k4 = 0;
    if (k4) {
        UCHAR iv4[4] = {1, 2, 3, 4};
        ULONG n4 = xcrypt("duplicate-encrypt", pEncrypt, k4, msg, 12, iv4, 4, c2);
        L("duplicate-same");
        kyn("same", n4 == n && same_bytes(c2, ct, n));
        nl();
    }
    prop_dword("key-prop-keylen", k1, L"KeyLength");
    prop_name("key-prop-algname", k1, L"AlgorithmName");
    static const WCHAR cbc[] = L"ChainingModeCBC";
    CALL(pSet, k1, L"ChainingMode", (UCHAR *)cbc, sizeof cbc, 0);
    L("set-chaining");
    kst("st");
    nl();
    DWORD four = 4;
    CALL(pSet, k1, L"MinwineToyProp", (UCHAR *)&four, 4, 0);
    L("set-toy");
    kst("st");
    nl();
    // A hash of the same provider given to BCryptEncrypt.
    BH ha_ = open_("hash-open", A_HASH, PROV, 0);
    BH hh = PAT_PTR;
    CALL(pCreateHash, ha_, &hh, 0, 0, 0, 0, 0);
    if (ok() && hh != PAT_PTR) {
        ULONG res = PAT_U32;
        CALL(pEncrypt, hh, (UCHAR *)msg, 12, 0, 0, 0, ct, sizeof ct, &res, 0);
        L("encrypt-hash");
        kst("st");
        kcb("res", res);
        nl();
        destroy_("hash-destroy", pDestroyHash, hh);
    }
    close_("hash-close", ha_);
    (void)nb;
    destroy_("destroy-key", pDestroyKey, k1);
    destroy_("destroy-key2", pDestroyKey, k2);
    destroy_("destroy-import", pDestroyKey, k3);
    destroy_("destroy-duplicate", pDestroyKey, k4);
    close_("close", a);
}

// ------------------------------------------------------------ asym

static void fam_asym(void) {
    BH a = open_("open", A_ASYM, PROV, 0);
    if (skipped(a))
        return;
    // The provider says PaddingSchemes 1 (D644 item 2).
    prop_dword("prop-padding", a, L"PaddingSchemes");
    BH k = genkp("keypair", a, 512);
    static const UCHAR msg[] = "asym data";
    static UCHAR hash8[8] = {1, 2, 3, 4, 5, 6, 7, 8};
    UCHAR ct[256], pt[256], sig[256], blob[256], c2[256];
    ULONG n = xcrypt("encrypt", pEncrypt, k, msg, 9, 0, 0, ct);
    ULONG m = xcrypt("decrypt", pDecrypt, k, ct, n, 0, 0, pt);
    L("roundtrip");
    kyn("same", n == 9 && m == 9 && same_bytes(pt, msg, 9));
    nl();
    ULONG res = PAT_U32, res2 = PAT_U32;
    CALL(pSignHash, k, 0, hash8, 8, 0, 0, &res, 0);
    L("sign");
    kst("size");
    kcb("size-res", res);
    CALL(pSignHash, k, 0, hash8, 8, sig, sizeof sig, &res2, 0);
    kres(res2, sig);
    nl();
    CALL(pVerify, k, 0, hash8, 8, sig, 8, 0);
    L("verify");
    kst("st");
    nl();
    ULONG nb = export_("export", k, 0, BLOB_PUB, blob);
    BH k2 = PAT_PTR;
    CALL(pImportKP, a, 0, BLOB_PUB, &k2, blob, nb, 0);
    L("import");
    kst("st");
    kh("k", k2);
    nl();
    if (!ok() || k2 == PAT_PTR)
        k2 = 0;
    if (k2) {
        ULONG n2 = xcrypt("import-encrypt", pEncrypt, k2, msg, 9, 0, 0, c2);
        L("import-same");
        kyn("same", n2 == n && same_bytes(c2, ct, n));
        nl();
    }
    // The asymmetric encryption table has no DuplicateKey entry.
    BH k3 = PAT_PTR;
    CALL(pDupKey, k, &k3, 0, 0, 0);
    L("duplicate");
    kst("st");
    kh("k", k3);
    nl();
    if (!ok() || k3 == PAT_PTR)
        k3 = 0;
    destroy_("destroy", pDestroyKey, k);
    destroy_("destroy-import", pDestroyKey, k2);
    destroy_("destroy-duplicate", pDestroyKey, k3);
    close_("close", a);
}

// ------------------------------------------------------------ agree

static void fam_agree(void) {
    BH a = open_("open", A_AGREE, PROV, 0);
    if (skipped(a))
        return;
    BH ka = genkp("keypair-a", a, 256);
    BH kb = genkp("keypair-b", a, 384);
    BH s = PAT_PTR;
    CALL(pAgree, ka, kb, &s, 0);
    L("secret");
    kst("st");
    kh("s", s);
    nl();
    if (!ok() || s == PAT_PTR)
        s = 0;
    if (s) {
        UCHAR o[64];
        ULONG res = PAT_U32, res2 = PAT_U32;
        CALL(pDerive, s, L"HASH", 0, 0, 0, &res, 0);
        L("derive");
        kst("size");
        kcb("size-res", res);
        fill(o, sizeof o, 0xEE);
        CALL(pDerive, s, L"HASH", 0, o, 32, &res2, 0);
        kres(res2, o);
        nl();
        prop_name("secret-prop-algname", s, L"AlgorithmName");
        prop_dword("secret-prop-objlen", s, L"ObjectLength");
        prop_dword("secret-prop-keylen", s, L"KeyLength");
        destroy_("destroy-secret", pDestroySecret, s);
    }
    destroy_("destroy-a", pDestroyKey, ka);
    destroy_("destroy-b", pDestroyKey, kb);
    close_("close", a);
}

// ------------------------------------------------------------ sign

static void fam_sign(void) {
    BH a = open_("open", A_SIGN, PROV, 0);
    if (skipped(a))
        return;
    BH k = genkp("keypair", a, 256);
    static UCHAR hash8[8] = {8, 7, 6, 5, 4, 3, 2, 1};
    UCHAR sig[256], blob[256], ct[256];
    ULONG res = PAT_U32, res2 = PAT_U32;
    CALL(pSignHash, k, 0, hash8, 8, 0, 0, &res, 0);
    L("sign");
    kst("size");
    kcb("size-res", res);
    CALL(pSignHash, k, 0, hash8, 8, sig, sizeof sig, &res2, 0);
    kres(res2, sig);
    nl();
    CALL(pVerify, k, 0, hash8, 8, sig, 8, 0);
    L("verify-good");
    kst("st");
    nl();
    sig[0] ^= 1;
    CALL(pVerify, k, 0, hash8, 8, sig, 8, 0);
    L("verify-flipped");
    kst("st");
    nl();
    // The signature table has no Encrypt entry.
    ULONG r = PAT_U32;
    CALL(pEncrypt, k, hash8, 8, 0, 0, 0, ct, sizeof ct, &r, 0);
    L("encrypt");
    kst("st");
    kcb("res", r);
    nl();
    export_("export", k, 0, BLOB_PUB, blob);
    destroy_("destroy", pDestroyKey, k);
    close_("close", a);
}

// ------------------------------------------------------------ rng

static void fam_rng(void) {
    BH a = open_("open", A_RNG, PROV, 0);
    if (skipped(a))
        return;
    UCHAR o[16];
    fill(o, sizeof o, 0xEE);
    CALL(pRand, a, o, 16, 0);
    L("gen");
    kst("st");
    khex("out", o, 16);
    nl();
    fill(o, sizeof o, 0xEE);
    CALL(pRand, a, o, 16, 1);
    L("gen-entropy");
    kst("st");
    khex("out", o, 16);
    nl();
    close_("close", a);
}

// ------------------------------------------------------------ kdf

static void fam_kdf(void) {
    BH a = open_("open", A_KDF, PROV, 0);
    if (skipped(a))
        return;
    BH k = genkey("key", a, 0, 0, "kdfsecret");
    UCHAR o[64];
    fill(o, sizeof o, 0xEE);
    ULONG res = PAT_U32;
    CALL(pKdf, k, 0, o, 16, &res, 0);
    L("derive");
    kres(res, o);
    nl();
    destroy_("destroy", pDestroyKey, k);
    close_("close", a);
}

// ------------------------------------------------------------ mix

static void fam_mix(void) {
    UCHAR o[256], blob[256];
    BH aes = open2("aes-open", 0, L"AES", MS_PRIM, 0, 0);
    BH ka = PAT_PTR;
    CALL(pGenKey, aes, &ka, 0, 0, (UCHAR *)"0123456789abcdef", 16, 0);
    L("aes-key");
    kst("st");
    nl();
    if (!ok() || ka == PAT_PTR)
        ka = 0;
    BH hc = open_("toy-open", A_CIPHER, PROV, 0);
    BH kt = genkey("toy-key", hc, 0, 0, "toykey1");
    // A toy key exported with a primitive key, and the opposite.
    ULONG res = PAT_U32;
    CALL(pExport, kt, ka, BLOB_KEY, o, sizeof o, &res, 0);
    L("toy-export-aes");
    kres(res, o);
    nl();
    res = PAT_U32;
    CALL(pExport, ka, kt, L"Rfc3565KeyWrapBlob", o, sizeof o, &res, 0);
    L("aes-export-toy");
    kres(res, o);
    nl();
    // A toy blob imported with a primitive key.
    ULONG nb = export_("toy-export-null", kt, 0, BLOB_KEY, blob);
    BH ki = PAT_PTR;
    CALL(pImport, hc, ka, BLOB_KEY, &ki, 0, 0, blob, nb, 0);
    L("toy-import-aes");
    kst("st");
    kh("k", ki);
    nl();
    if (!ok() || ki == PAT_PTR)
        ki = 0;
    // A toy agreement key with a primitive ECDH P-256 key, both ways.
    BH hg = open_("agree-open", A_AGREE, PROV, 0);
    BH kp = genkp("agree-key", hg, 256);
    BH he = open2("ecdh-open", 0, L"ECDH_P256", MS_PRIM, 0, 0);
    BH ke = PAT_PTR;
    CALL(pGenKP, he, &ke, 256, 0);
    L("ecdh-key");
    kst("st");
    if (ok() && ke != PAT_PTR) {
        CALL(pFin, ke, 0);
        kst("finalize");
    } else {
        ke = 0;
    }
    nl();
    BH pairs[2][2] = {{kp, ke}, {ke, kp}};
    static const char *const ak[2] = {"agree-toy-ecdh", "agree-ecdh-toy"};
    for (int i = 0; i < 2; i++) {
        BH s = PAT_PTR;
        CALL(pAgree, pairs[i][0], pairs[i][1], &s, 0);
        L(ak[i]);
        kst("st");
        kh("s", s);
        nl();
        if (ok() && s && s != PAT_PTR)
            destroy_("agree-destroy", pDestroySecret, s);
    }
    // Two algorithm handles of the same provider.
    BH hc2 = open_("toy-open2", A_CIPHER, PROV, 0);
    BH kt2 = genkey("toy-key2", hc2, 0, 0, "toykey2");
    res = PAT_U32;
    CALL(pExport, kt, kt2, BLOB_KEY, o, sizeof o, &res, 0);
    L("toy-export-toy2");
    kres(res, o);
    nl();
    destroy_("destroy-toy", pDestroyKey, kt);
    destroy_("destroy-toy2", pDestroyKey, kt2);
    destroy_("destroy-toy-import", pDestroyKey, ki);
    destroy_("destroy-agree", pDestroyKey, kp);
    destroy_("destroy-ecdh", pDestroyKey, ke);
    destroy_("destroy-aes", pDestroyKey, ka);
    close_("close-toy", hc);
    close_("close-toy2", hc2);
    close_("close-agree", hg);
    close_("close-ecdh", he);
    close_("close-aes", aes);
}

// ------------------------------------------------------------ lifetime

static void fam_lifetime(void) {
    L("start");
    kload();
    nl();
    BH a = open_("open", A_HASH, PROV, 0);
    if (skipped(a))
        return;
    BH h = PAT_PTR;
    CALL(pCreateHash, a, &h, 0, 0, 0, 0, 0);
    L("create");
    kst("st");
    kh("h", h);
    kload();
    nl();
    if (!ok() || h == PAT_PTR)
        h = 0;
    close_("close-alg", a);
    if (h) {
        CALL(pHashData, h, (UCHAR *)"abc", 3, 0);
        L("data-after-close");
        kst("st");
        kload();
        nl();
        hfinish("finish-after-close", h, 8);
        CALL(pDestroyHash, h);
        L("destroy");
        kst("st");
        kload();
        nl();
    }
    BH a1 = open_("open-1", A_HASH, PROV, 0);
    BH a2 = open_("open-2", A_HASH, PROV, 0);
    close_("close-1", a1);
    close_("close-2", a2);
    Sleep(200);
    L("after-sleep");
    kload();
    nl();
}

// ------------------------------------------------------------ nulltable

static void fam_nulltable(void) {
    default_add("add", V_PROV);
    default_add("top", V_NULLTABLE);
    BH h = open2("unnamed-open", 0, A_HASH, 0, 0, 1);
    close_("unnamed-close", h);
    default_restore("restore");
    BH hn = open2("named-open", 0, A_HASH, pnames_[V_NULLTABLE], 0, 1);
    close_("named-close", hn);
}

// ------------------------------------------------------------ noprops

// The variant whose GetProperty refuses HashBlockLength (D644 item 9): the
// open fails after the router's question, as r2's did for every hash open.
// It is registered for the hash interface only.
static void fam_noprops(void) {
    BH h = open_("open", A_HASH, pnames_[V_NOPROPS], 0);
    close_("close", h);
}

// ------------------------------------------------------------ slice 3e helpers

/// "<a>-<b>" in one of eight rotating buffers (line keys built at run time).
static const char *K(const char *a, const char *b) {
    static char kb[8][64];
    static unsigned kn;
    char *d = kb[kn++ % 8];
    unsigned n = 0;
    for (const char *p = a; *p && n < 62; p++)
        d[n++] = *p;
    d[n++] = '-';
    for (const char *p = b; *p && n < 63; p++)
        d[n++] = *p;
    d[n] = 0;
    return d;
}

/// Registers `name` (after removing any leftover, silently): " st=" on <a>.
static void xreg(const char *a, const WCHAR *name, PROVREG_ *r) {
    CALL(pUnregProv, name);
    CALL(pRegProv, name, 0, r);
    L(a);
    kst("st");
    nl();
}

static void xunreg(const char *a, const WCHAR *name) {
    CALL(pUnregProv, name);
    L(a);
    kst("st");
    kload();
    nl();
}

/// A hash (or multi-hash) create's line: " st= h= at-buffer= size=[ tpob=]".
static void kcreate(BH h, unsigned off, ULONG cb, int buffer) {
    kst("st");
    kh("h", h);
    kat(h, buffer ? rbase_ + off : 0);
    kd("size", cb);
    if (buffer)
        kyn("tpob", tpob_at(off));
}

// ------------------------------------------------------------ multi

/// ProcessMultiOperations on `mh` (two hashes: "abc" and "xy", then both
/// finished), then its destroy.
static void multi_run(const char *a, BH mh) {
    UCHAR m0[8], m1[8];
    fill(m0, 8, 0xEE);
    fill(m1, 8, 0xEE);
    MHOP_ ops[4] = {{0, 1, (UCHAR *)"abc", 3}, {1, 1, (UCHAR *)"xy", 2}, {0, 2, m0, 8}, {1, 2, m1, 8}};
    CALL(pProcessMulti, mh, 1, ops, sizeof ops, 0);
    L2(a, "process");
    kst("st");
    khex("out0", m0, 8);
    khex("out1", m1, 8);
    nl();
    destroy_(K(a, "destroy"), pDestroyHash, mh);
}

/// D645 item 5: BCryptCreateMultiHash on a provider that answers
/// MultiObjectLength (32 per object, 24 per element): with no buffer, with
/// a buffer of the router's ObjectLength, and with one of the router's
/// MultiObjectLength for two hashes (per object + 2 * per element).
static void fam_multi(void) {
    xreg("register", PROV_MULTI, &reg_hash_);
    BH h = open_("open", A_HASH, PROV_MULTI, 0);
    if (!skipped(h)) {
        ULONG objlen = prop_dword("prop-objlen", h, L"ObjectLength");
        ULONG res = PAT_U32, res2 = PAT_U32, res3 = PAT_U32, ml[2] = {PAT_U32, PAT_U32};
        UCHAR shortbuf[4];
        CALL(pGet, h, L"MultiObjectLength", 0, 0, &res, 0);
        L("prop-multilen");
        kst("size");
        kcb("size-res", res);
        CALL(pGet, h, L"MultiObjectLength", shortbuf, 4, &res2, 0);
        kst("short");
        kcb("short-res", res2);
        CALL(pGet, h, L"MultiObjectLength", (UCHAR *)ml, 8, &res3, 0);
        kst("st");
        kcb("res", res3);
        int mgood = ok();
        if (mgood) {
            kcb("per-object", ml[0]);
            kcb("per-element", ml[1]);
        }
        nl();
        zero(rbase_, 16384);
        BH mh = PAT_PTR;
        CALL(pCreateMulti, h, &mh, 2, 0, 0, 0, 0, 0);
        L("create-null");
        kcreate(mh, 0, 0, 0);
        nl();
        if (ok() && mh != PAT_PTR)
            multi_run("null", mh);
        ULONG cb = objlen && objlen <= 4096 ? objlen : 64;
        mh = PAT_PTR;
        CALL(pCreateMulti, h, &mh, 2, rbase_, cb, 0, 0, 0);
        L("create-objlen");
        kcreate(mh, 0, cb, 1);
        nl();
        if (ok() && mh != PAT_PTR)
            multi_run("objlen", mh);
        if (mgood && ml[0] <= 4096 && ml[1] <= 2048) {
            cb = ml[0] + 2 * ml[1];
            mh = PAT_PTR;
            CALL(pCreateMulti, h, &mh, 2, rbase_ + 8192, cb, 0, 0, 0);
            L("create-multilen");
            kcreate(mh, 8192, cb, 1);
            nl();
            if (ok() && mh != PAT_PTR)
                multi_run("multilen", mh);
        } else {
            L("create-multilen");
            ks("skipped", "no-multilen");
            nl();
        }
        close_("close", h);
    }
    xunreg("unregister", PROV_MULTI);
}

// ------------------------------------------------------------ pbkdf2

/// BCryptDeriveKeyPBKDF2(password "pw", salt "salt", `iters`, `n` bytes).
static void pbkdf2_(const char *a, BH h, ULONGLONG iters, ULONG n) {
    UCHAR o[64];
    fill(o, sizeof o, 0xEE);
    CALL(pPbkdf2, h, (UCHAR *)"pw", 2, (UCHAR *)"salt", 4, iters, o, n, 0);
    L(a);
    kst("st");
    if (ok())
        khex("out", o, n);
    nl();
}

/// D645 item 5: BCryptDeriveKeyPBKDF2 past IsKeyedHash, on a handle opened
/// with BCRYPT_ALG_HANDLE_HMAC_FLAG (IsKeyedHash 1) and on one without (0).
static void fam_pbkdf2(void) {
    xreg("register", PROV_KEYED, &reg_hash_);
    BH hm = open_("open-hmac", A_HASH, PROV_KEYED, 8);
    if (hm) {
        prop_dword("hmac-prop-keyed", hm, L"IsKeyedHash");
        pbkdf2_("hmac-2-16", hm, 2, 16);
        pbkdf2_("hmac-1-8", hm, 1, 8);
        close_("close-hmac", hm);
    }
    BH h = open_("open-plain", A_HASH, PROV_KEYED, 0);
    if (h) {
        prop_dword("plain-prop-keyed", h, L"IsKeyedHash");
        pbkdf2_("plain-2-16", h, 2, 16);
        close_("close-plain", h);
    }
    xunreg("unregister", PROV_KEYED);
}

// ------------------------------------------------------------ asymsign

/// BCryptSignHash(no padding info, flags 0): size query, then data; the
/// signature's size or 0.
static ULONG asign(const char *a, BH k, UCHAR *hash, ULONG n, UCHAR *sig) {
    ULONG res = PAT_U32, res2 = PAT_U32;
    CALL(pSignHash, k, 0, hash, n, 0, 0, &res, 0);
    L(a);
    kst("size");
    kcb("size-res", res);
    fill(sig, 256, 0xEE);
    CALL(pSignHash, k, 0, hash, n, sig, 256, &res2, 0);
    kres(res2, sig);
    nl();
    return ok() && res2 != PAT_U32 && res2 <= 256 ? res2 : 0;
}

static void averify(const char *a, BH k, UCHAR *hash, ULONG n, UCHAR *sig, ULONG cbsig) {
    if (!sig) {
        L(a);
        ks("skipped", "no-signature");
        nl();
        return;
    }
    CALL(pVerify, k, 0, hash, n, sig, cbsig, 0);
    L(a);
    kst("st");
    kd("sig-len", cbsig);
    nl();
}

/// D645 item 5: an asymmetric encryption key whose KeyStrength is answered
/// (128): BCryptSignHash, and BCryptVerifySignature with the signature
/// sign returned, with one the toy Encrypt maps back onto the hash, and
/// with a wrong one.
static void fam_asymsign(void) {
    xreg("register", PROV_STRENGTH, &reg_asym_);
    BH a = open_("open", A_ASYM, PROV_STRENGTH, 0);
    if (!skipped(a)) {
        prop_dword("prop-strength", a, L"KeyStrength");
        BH k = genkp("keypair", a, 512);
        if (k) {
            prop_dword("key-prop-strength", k, L"KeyStrength");
            static UCHAR h8[8] = {1, 2, 3, 4, 5, 6, 7, 8};
            static UCHAR h16[16] = {0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17,
                                    0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f};
            static UCHAR s8[256], s16[256];
            ULONG n8 = asign("sign8", k, h8, 8, s8);
            ULONG n16 = asign("sign16", k, h16, 16, s16);
            averify("verify8-signed", k, h8, 8, n8 ? s8 : 0, n8);
            averify("verify16-signed", k, h16, 16, n16 ? s16 : 0, n16);
            // The toy Encrypt: out[i] = in[i] ^ k[i % 8] ^ 0xA5 with
            // k[i] = (BYTE)(512 + 17 * i); so sig[i] = hash[i] ^ k[i % 8]
            // ^ 0xA5 encrypts back onto the hash.
            UCHAR c8[8], c16[16];
            for (ULONG i = 0; i < 16; i++) {
                UCHAR kb = (UCHAR)(512 + 17 * (i % 8));
                if (i < 8)
                    c8[i] = (UCHAR)(h8[i] ^ kb ^ 0xA5);
                c16[i] = (UCHAR)(h16[i] ^ kb ^ 0xA5);
            }
            averify("verify8-computed", k, h8, 8, c8, 8);
            averify("verify16-computed", k, h16, 16, c16, 16);
            c8[0] ^= 1;
            averify("verify8-wrong", k, h8, 8, c8, 8);
            destroy_("destroy", pDestroyKey, k);
        }
        close_("close", a);
    }
    xunreg("unregister", PROV_STRENGTH);
}

// ------------------------------------------------------------ enumalg

/// " st=<status>[ count=<n> list=<name>:<class>:<flags>,...]" of
/// BCryptEnumAlgorithms(`ops`).
static void kenumall(ULONG ops) {
    ULONG c = 0;
    void *p = 0;
    CALL(pEnumAlgs, ops, &c, &p, 0);
    kst("st");
    if (ok() && p) {
        kd("count", c);
        sp("list");
        if (!c)
            out("-");
        for (ULONG i = 0; i < c; i++) {
            const ALGID_ *x = (const ALGID_ *)p + i;
            if (i)
                out(",");
            put_name(x->pszName, x->pszName ? wlen(x->pszName) : 0);
            out(":");
            hex(x->dwClass);
            out(":");
            hex(x->dwFlags);
        }
        if (pFree)
            pFree(p);
    }
}

static void enumalg_(const char *stage) {
    L2(stage, "all");
    kenumall(0);
    nl();
    L2(stage, "hash");
    kenumall(2);  // BCRYPT_HASH_OPERATION
    nl();
}

/// D645 item 8: where BCryptEnumAlgorithms puts a registered provider's
/// algorithms, and with which class and flags.
static void fam_enumalg(void) {
    enumalg_("before");
    xreg("register", PROV_ENUM, &reg_enum_);
    enumalg_("registered");
    L("providers");
    kenump("hash", A_ENUM_HASH);
    kenump("cipher", A_ENUM_CIPHER);
    nl();
    BH h = open_("open-hash", A_ENUM_HASH, PROV_ENUM, 0);
    close_("close-hash", h);
    BH c = open_("open-cipher", A_ENUM_CIPHER, PROV_ENUM, 0);
    close_("close-cipher", c);
    xunreg("unregister", PROV_ENUM);
    enumalg_("after");
}

// ------------------------------------------------------------ objlen

/// One provider whose ObjectLength is not the toy's 100/64: the router's
/// answer, and creates into a buffer of exactly that length and into none.
static void objlen_one(const char *pk, const WCHAR *name) {
    xreg(K(pk, "register"), name, &reg_ch_);
    BH h = open2(pk, "open-hash", A_HASH, name, 0, 1);
    BH c = open2(pk, "open-cipher", A_CIPHER, name, 0, 1);
    zero(rbase_, 16384);
    if (h) {
        ULONG hl = prop_dword(K(pk, "hash-objlen"), h, L"ObjectLength");
        ULONG cb = hl && hl <= 4096 ? hl : 64;
        BH x = PAT_PTR;
        CALL(pCreateHash, h, &x, rbase_, cb, 0, 0, 0);
        L2(pk, "hash-create-buffer");
        kcreate(x, 0, cb, 1);
        nl();
        if (!ok() || x == PAT_PTR)
            x = 0;
        BH y = PAT_PTR;
        CALL(pCreateHash, h, &y, 0, 0, 0, 0, 0);
        L2(pk, "hash-create-null");
        kcreate(y, 0, 0, 0);
        nl();
        if (!ok() || y == PAT_PTR)
            y = 0;
        if (x) {
            hdata(K(pk, "hash-data"), x, "abc");
            hfinish(K(pk, "hash-finish"), x, 8);
        }
        destroy_(K(pk, "hash-destroy-buffer"), pDestroyHash, x);
        destroy_(K(pk, "hash-destroy-null"), pDestroyHash, y);
    }
    if (c) {
        ULONG kl = prop_dword(K(pk, "cipher-objlen"), c, L"ObjectLength");
        ULONG cb = kl && kl <= 4096 ? kl : 64;
        BH k1 = genkey(K(pk, "key-buffer"), c, rbase_ + 8192, cb, "objlenkey");
        L2(pk, "key-buffer-tpob");
        kd("size", cb);
        kyn("tpob", tpob_at(8192));
        nl();
        BH k2 = genkey(K(pk, "key-null"), c, 0, 0, "objlenkey");
        destroy_(K(pk, "key-destroy-buffer"), pDestroyKey, k1);
        destroy_(K(pk, "key-destroy-null"), pDestroyKey, k2);
    }
    close_(K(pk, "close-hash"), h);
    close_(K(pk, "close-cipher"), c);
    xunreg(K(pk, "unregister"), name);
}

/// D645 item 2's open point: do the hash and key headers and overheads
/// depend on the object kind or on the provider's length?
static void fam_objlen(void) {
    objlen_one("sizes", PROV_SIZES);
    objlen_one("odd", PROV_ODD);
}

// ------------------------------------------------------------ provorder

#define OK_MAX 192
static unsigned long long ot_[OK_MAX];
static LONG oq_[OK_MAX];
static unsigned nok_, ototal_;  // keys visited in this pass; in pass 0

/// The dense rank (1: oldest) of key `i`'s LastWriteTime among the keys
/// whose time was read.
static unsigned orank(unsigned i) {
    unsigned n = ototal_ < OK_MAX ? ototal_ : OK_MAX, r = 1;
    for (unsigned j = 0; j < n; j++) {
        if (oq_[j] || ot_[j] >= ot_[i])
            continue;
        int dup = 0;
        for (unsigned m = 0; m < j; m++)
            if (!oq_[m] && ot_[m] == ot_[j])
                dup = 1;
        r += !dup;
    }
    return r;
}

/// The key rfull_ (`tree`'s root is rfull_'s first `rootlen` characters):
/// pass 0 reads every key's LastWriteTime (RegQueryInfoKeyW); pass 1
/// prints "key <tree> <path> time-rank=<n>" and each value as the
/// registry digests print them. `recurse`: its subkeys too.
static void owalk(int pass, const char *tree, unsigned rootlen, int depth, int recurse) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, rfull_, 0, KEY_READ, &k);
    const WCHAR *rel = rfull_ + rootlen + (rfull_[rootlen] == '\\' ? 1 : 0);
    unsigned idx = nok_++;
    if (r != 0) {
        if (idx < OK_MAX)
            oq_[idx] = r;
        if (pass) {
            L("key");
            out(" ");
            out(tree);
            out(" ");
            put_regpath(rel);
            kd("error", r);
            nl();
        }
        return;
    }
    if (!pass) {
        FILETIME ft;
        zero(&ft, sizeof ft);
        LONG q = RegQueryInfoKeyW(k, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, &ft);
        if (idx < OK_MAX) {
            oq_[idx] = q;
            ot_[idx] = ((unsigned long long)ft.dwHighDateTime << 32) | ft.dwLowDateTime;
        }
    } else {
        L("key");
        out(" ");
        out(tree);
        out(" ");
        put_regpath(rel);
        if (idx >= OK_MAX)
            ks("time-rank", "overflow");
        else if (oq_[idx])
            kd("time-error", oq_[idx]);
        else
            kd("time-rank", orank(idx));
        nl();
        for (DWORD i = 0;; i++) {
            DWORD nn = N(rname_), t = 0, sz = sizeof rval_;
            if (RegEnumValueW(k, i, rname_, &nn, 0, &t, rval_, &sz) != 0)
                break;
            L("value");
            out(" ");
            out(tree);
            out(" ");
            put_regpath(rel);
            out(" name=");
            put_name(rname_, nn);
            kd("type", t);
            kd("len", sz);
            sp("data");
            if ((t == REG_SZ || t == REG_EXPAND_SZ || t == REG_MULTI_SZ) && sz % 2 == 0 && sz <= 16384)
                put_name((const WCHAR *)rval_, sz / 2);
            else
                put_bytes(rval_, sz);
            nl();
        }
    }
    if (recurse && depth < 12) {
        for (DWORD i = 0;; i++) {
            WCHAR sub[256];
            DWORD nn = N(sub);
            if (RegEnumKeyExW(k, i, sub, &nn, 0, 0, 0, 0) != 0)
                break;
            unsigned len = wlen(rfull_);
            if (len + 1 + nn + 1 >= N(rfull_))
                continue;
            rfull_[len] = '\\';
            for (DWORD j = 0; j < nn; j++)
                rfull_[len + 1 + j] = sub[j];
            rfull_[len + 1 + nn] = 0;
            owalk(pass, tree, rootlen, depth + 1, recurse);
            rfull_[len] = 0;
        }
    }
    RegCloseKey(k);
}

/// Every registration's tree (setup's seven, then the three of this
/// family, in registration order), then the values directly under
/// Providers and under Configuration.
static void odump(int pass) {
    nok_ = 0;
    unsigned pl = wlen(PROV_ROOT);
    for (int i = 0; i < NVAR + 3; i++) {
        WCHAR *e = wput(rfull_, PROV_ROOT);
        wput(wput(e, L"\\"), i < NVAR ? pnames_[i] : onames_[i - NVAR]);
        owalk(pass, "providers", pl, 0, 1);
    }
    wput(rfull_, PROV_ROOT);
    owalk(pass, "providers", pl, 0, 0);
    wput(rfull_, CFG_ROOT);
    owalk(pass, "configuration", wlen(CFG_ROOT), 0, 0);
    if (!pass)
        ototal_ = nok_;
}

/// D645 item 8: where 26100 keeps BCryptEnumProviders' registration order.
/// Three providers registered C, A, B (100 ms apart), then the ten
/// registrations' keys and values, each key's LastWriteTime as a rank.
static void fam_provorder(void) {
    for (int i = 0; i < 3; i++) {
        if (i)
            Sleep(100);
        xreg(K("register", okeys_[i]), onames_[i], &reg_hash_);
    }
    L("enum");
    kenump("providers", A_HASH);
    nl();
    odump(0);
    odump(1);
    for (int i = 0; i < 3; i++)
        xunreg(K("unregister", okeys_[i]), onames_[i]);
    L("enum-after");
    kenump("providers", A_HASH);
    nl();
}

// ------------------------------------------------------------ cleanup

static void fam_cleanup(void) {
    sweep("sweep");
    CALL(pUnregProv, PROV_IMAGE);
    SetLastError(0);
    BOOL deleted = DeleteFileW(syspath_);
    DWORD de = GetLastError();
    L("copy-delete");
    if (deleted)
        ks("st", "ok");
    else
        kd("error", de);
    kload();
    nl();
    L("digest");
    if (!digests_taken_) {
        ks("taken", "no");
        nl();
        return;
    }
    unsigned long long c = regtree("x", CFG_ROOT, 0), p = regtree("x", PROV_ROOT, 0);
    kyn("cfg-restored", c == cfg_digest0);
    kyn("prov-restored", p == prov_digest0);
    kyn("copy-removed", !sys_exists());
    nl();
    if (c != cfg_digest0)
        regtree("cleanup-cfg", CFG_ROOT, 1);
    if (p != prov_digest0)
        regtree("cleanup-prov", PROV_ROOT, 1);
}

// ------------------------------------------------------------ children

typedef struct {
    const char *name;
    void (*fn)(void);
} FAM;

// The provider families, each in a child of its own (D644 item 9), in
// this order; nulltable late.
static const FAM children_[] = {{"image", fam_image},
                                {"hash", fam_hash},
                                {"unnamed-prov", fam_unnamed_prov},
                                {"unnamed-v0top", fam_unnamed_v0top},
                                {"unnamed-notabletop", fam_unnamed_notabletop},
                                {"unnamed-failtop", fam_unnamed_failtop},
                                {"unnamed-failonly", fam_unnamed_failonly},
                                {"unnamed-nopropstop", fam_unnamed_nopropstop},
                                {"unnamed-cache", fam_unnamed_cache},
                                {"cipher", fam_cipher},
                                {"asym", fam_asym},
                                {"agree", fam_agree},
                                {"sign", fam_sign},
                                {"rng", fam_rng},
                                {"kdf", fam_kdf},
                                {"mix", fam_mix},
                                {"lifetime", fam_lifetime},
                                {"nulltable", fam_nulltable},
                                {"noprops", fam_noprops},
                                // Slice 3e (run r4); after r3's families, so
                                // r3's lines stay comparable.
                                {"multi", fam_multi},
                                {"pbkdf2", fam_pbkdf2},
                                {"asymsign", fam_asymsign},
                                {"enumalg", fam_enumalg},
                                {"objlen", fam_objlen},
                                {"provorder", fam_provorder}};

static WCHAR selfpath_[MAX_PATH + 1];
static WCHAR childcmd_[MAX_PATH + 64];

/// Run this program as "--child <name>" and copy its stdout and stderr
/// (one pipe) through, then "observe <name>-child-exit <code>" (as
/// m9_bcrypt_config_probe's run_child).
static void run_child(const char *name) {
    DWORD n = GetModuleFileNameW(0, selfpath_, MAX_PATH);
    selfpath_[n < MAX_PATH ? n : MAX_PATH] = 0;
    WCHAR *c = childcmd_;
    *c++ = '"';
    c = wput(c, selfpath_);
    *c++ = '"';
    c = wput(c, L" --child ");
    for (const char *p = name; *p; p++)
        *c++ = (WCHAR)*p;
    *c = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd = 0, wr = 0;
    if (!CreatePipe(&rd, &wr, &sa, 0)) {
        out("observe ");
        out(name);
        out("-child-start");
        kd("pipe-error", GetLastError());
        out("\n");
        return;
    }
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    si.hStdInput = 0;
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    BOOL started = CreateProcessW(0, childcmd_, 0, 0, TRUE, 0, 0, 0, &si, &pi);
    DWORD e = started ? 0 : GetLastError();
    CloseHandle(wr);
    if (!started) {
        out("observe ");
        out(name);
        out("-child-start");
        kd("error", e);
        out("\n");
        CloseHandle(rd);
        return;
    }
    static char cbuf[4096];
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(rd, cbuf, sizeof cbuf, &got, 0) || got == 0)
            break;
        out_n(cbuf, got);
    }
    DWORD w = WaitForSingleObject(pi.hProcess, 120000);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    out("observe ");
    out(name);
    out("-child-exit ");
    if (w != WAIT_OBJECT_0)
        out("timeout");
    else
        dec(code);
    out("\n");
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(rd);
}

/// "--child <name>": that one family, nothing else; exit 0.
static void child_entry(int at) {
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    char name[32];
    unsigned n = 0;
    while (cl[at] && cl[at] != ' ' && n < sizeof name - 1)
        name[n++] = (char)cl[at++];
    name[n] = 0;
    child_ = 1;
    load_all();
    find_dll();
    const FAM *f = 0;
    for (unsigned i = 0; i < N(children_); i++)
        if (same(name, children_[i].name))
            f = &children_[i];
    if (f) {
        fam(f->name, f->fn);
        tpflush();
    } else {
        obs_s("child", "unknown-family", name);
    }
    // The provider's records from here on (DllMain detach) are dropped.
    done_ = 1;
    FlushFileBuffers(GetStdHandle(STD_OUTPUT_HANDLE));
    ExitProcess(0);
}

/// "--skip-<name>" on the command line ("--skip-unnamed" for every
/// unnamed-* family): "observe family-skipped <name>" and 1.
static int skip_(const char *name) {
    char sw[40] = "--skip-";
    unsigned k = 7;
    for (const char *p = name; *p && k < sizeof sw - 1; p++)
        sw[k++] = *p;
    sw[k] = 0;
    int skip = arg_at(sw) != 0;
    const char *u = "unnamed-";
    unsigned j = 0;
    while (u[j] && name[j] == u[j])
        j++;
    if (!u[j] && arg_at("--skip-unnamed"))
        skip = 1;
    if (skip)
        obs_s("family", "skipped", name);
    return skip;
}

// ------------------------------------------------------------ entry

void entry(void) {
    InitializeCriticalSection(&tpcs_);
    int at = arg_at("--child");
    if (at)
        child_entry(at);
    out("m9 bcrypt router probe: start\n");
    load_all();
    find_dll();
    // Output is flushed around each family, so a run that ends abruptly
    // keeps every line written before it.
    HANDLE so = GetStdHandle(STD_OUTPUT_HANDLE);
    int alive = 1;
    if (!skip_("setup")) {
        FlushFileBuffers(so);
        alive = fam("setup", fam_setup);
        tpflush();
        FlushFileBuffers(so);
    }
    for (unsigned i = 0; alive && i < N(children_); i++) {
        if (skip_(children_[i].name))
            continue;
        FlushFileBuffers(so);
        run_child(children_[i].name);
        FlushFileBuffers(so);
    }
    // Cleanup runs even when setup timed out: the copy and the
    // registrations must not stay behind.
    if (!skip_("cleanup")) {
        fam("cleanup", fam_cleanup);
        tpflush();
        FlushFileBuffers(so);
    }
    out("observe final");
    kload();
    out("\n");
    tpflush();
    done_ = 1;
    out("m9 bcrypt router probe: done\n");
    ExitProcess(0);
}
