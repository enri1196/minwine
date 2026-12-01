// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 39 (D634 item 1): an observation-only probe of bcrypt.dll's
// configuration and provider exports on native Windows, for the points D630
// to D633 mark "to check (probe, <family>)": the 29 exports Task 39 owns
// (the 22 configuration and provider functions, the six Get*Interface
// tables and BCryptSetAuditingInterface), where Windows keeps the CNG
// configuration, every enumeration and query with its structures and
// two-pass sizes, context, function, property and provider round trips, a
// second process's view, configuration change notification, the answers a
// non-elevated caller gets, the provider function tables and what each
// entry points at, and BCryptGetProperty/BCryptSetProperty on the
// composite keys (the partial rows Task 39 reconciles). No verdict and no
// golden: every line is "observe <family>-<key> <values...>" and the
// program exits 0.
//
// Line conventions (as m9_bcrypt_asym_probe's, D621 item 1):
// - NTSTATUSes, flags and interface identifiers print in hex, an exception
//   as "exc:<code>"; counts and sizes in decimal.
// - Pointers and handles never print. An out-pointer is filled with a
//   pattern before the call and prints as "null", "untouched" or "set"; a
//   pointer inside a returned buffer prints as "@<offset>" from the
//   buffer's start, a mapped pointer outside it as "ext", so structure
//   layouts print as "words=" (each 8-byte word "@<off>", "ext" or its 16
//   hex digits in memory order). A function pointer prints as the base
//   name of the module it falls in, and "=<export>" when it equals one of
//   bcrypt.dll's exports.
// - Names (contexts, functions, providers, properties, images, registry
//   keys and values) print as they are, other characters as \uXXXX;
//   registry paths print with "/" between keys. A security descriptor
//   prints as SDDL with any machine or domain SID's identifier authority
//   replaced by "x" (only its RID stays). Host paths, user names, process
//   ids and addresses never print.
//
// The probe changes the machine's CNG configuration only through names of
// its own (the contexts MinwineProbe39, MinwineProbe39b and MinwineProbe39c,
// the providers "Minwine Probe Provider" and "Minwine Probe Provider 2", a
// value MinwineProbeValue) and, in the precedence family, by putting its
// provider first for SHA256 in the Default context for well under a
// second. Every change is undone in the family that makes it, the start
// removes leftovers of an earlier run, and the cleanup family undoes
// anything left and prints a digest of both registry trees against the
// one taken first ("restored=yes"). The provider names an image that does
// not exist, so nothing is ever loaded from it.
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught), output flushed around each: exports, token,
// registry, enum, resolve, registered, iface, ifcall, ctx, fn, provider,
// child, notify, priv, concurrent, props, r2 (added for run r2, D635 item
// 12), precedence, cleanup, audit
// (BCryptSetAuditingInterface with a table of counting stubs, late because
// it may change later calls) and hazard (last: unmapped pointers; it may
// end the process, so "done" may be missing). "--skip-<family>" on the
// command line leaves a family out. "--child <mode>" is the second process
// the child, notify and priv families start (its lines start
// "observe child-"). bcrypt.dll, advapi32's token functions and ntdll's
// object queries are resolved at run time, so the probe also runs where
// they are missing.
//
// Header values (structures, flags, interface identifiers, the function
// tables and the prototypes of the provider registration functions) are
// those of the Windows SDK's bcrypt.h and the Cryptographic Provider
// Development Kit's bcrypt_provider.h as microsoft/win32metadata republishes
// them (RecompiledIdlHeaders/shared/bcrypt.h and
// RecompiledIdlHeaders/um/cpdk/bcrypt_provider.h at a40ed31, read
// 2026-12-01) and of Microsoft Learn's page for each function and
// structure. BCryptSetAuditingInterface has no published prototype: the
// probe passes one pointer and three zeros.
//
// Run (D634 item 1): m9-iocp-windows with programs=m9_bcrypt_config_probe
// and runner=windows-2025 (build 26100).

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

// bcrypt.h's CryptoConfig structures (x64 layouts checked below).
typedef struct {
    ULONG dwFlags;
    ULONG dwReserved;
} CFG_;  // CRYPT_CONTEXT_CONFIG, CRYPT_CONTEXT_FUNCTION_CONFIG
typedef struct {
    ULONG c;
    WCHAR **rg;
} LIST_;  // CRYPT_CONTEXTS, CRYPT_CONTEXT_FUNCTIONS, CRYPT_CONTEXT_FUNCTION_PROVIDERS, CRYPT_PROVIDERS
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
    WCHAR *pszProperty;
    ULONG cbValue;
    UCHAR *pbValue;
} PROPREF_;  // CRYPT_PROPERTY_REF
typedef struct {
    WCHAR *pszImage;
    ULONG dwFlags;
} IMGREF_;  // CRYPT_IMAGE_REF
typedef struct {
    ULONG dwInterface;
    WCHAR *pszFunction;
    WCHAR *pszProvider;
    ULONG cProperties;
    PROPREF_ **rgpProperties;
    IMGREF_ *pUM;
    IMGREF_ *pKM;
} PROVREF_;  // CRYPT_PROVIDER_REF
typedef struct {
    ULONG cProviders;
    PROVREF_ **rgpProviders;
} PROVREFS_;  // CRYPT_PROVIDER_REFS
_Static_assert(sizeof(CFG_) == 8 && sizeof(LIST_) == 16 && sizeof(IFREG_) == 24 && sizeof(IMGREG_) == 24,
               "x64 CryptoConfig layouts");
_Static_assert(sizeof(PROVREG_) == 32 && sizeof(PROPREF_) == 24 && sizeof(IMGREF_) == 16 && sizeof(PROVREF_) == 56 &&
                   sizeof(PROVREFS_) == 16,
               "x64 CryptoConfig layouts");

#define P_CRYPT_LOCAL 1u
#define P_CRYPT_DOMAIN 2u
#define P_CRYPT_UM 1u
#define P_CRYPT_KM 2u
#define P_CRYPT_MM 3u
#define P_CRYPT_ANY 4u
#define P_CRYPT_EXCLUSIVE 1u
#define P_CRYPT_OVERRIDE 0x10000u
#define P_CRYPT_ALL_FUNCTIONS 1u
#define P_CRYPT_ALL_PROVIDERS 2u
#define P_CRYPT_PRIORITY_TOP 0u
#define P_CRYPT_PRIORITY_BOTTOM 0xFFFFFFFFu
#define P_CRYPT_OVERWRITE 1u
#define IF_CIPHER 1u
#define IF_HASH 2u
#define IF_ASYM 3u
#define IF_SECRET 4u
#define IF_SIGN 5u
#define IF_RNG 6u
#define IF_KDF 7u
#define IF_KEM 8u

typedef NTSTATUS(WINAPI *createctx_fn)(ULONG, const WCHAR *, CFG_ *);
typedef NTSTATUS(WINAPI *deletectx_fn)(ULONG, const WCHAR *);
typedef NTSTATUS(WINAPI *enumctx_fn)(ULONG, ULONG *, void **);
typedef NTSTATUS(WINAPI *cfgctx_fn)(ULONG, const WCHAR *, CFG_ *);
typedef NTSTATUS(WINAPI *qctxcfg_fn)(ULONG, const WCHAR *, ULONG *, void **);
typedef NTSTATUS(WINAPI *addfn_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *rmfn_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *);
typedef NTSTATUS(WINAPI *enumfn_fn)(ULONG, const WCHAR *, ULONG, ULONG *, void **);
typedef NTSTATUS(WINAPI *cfgfn_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, CFG_ *);
typedef NTSTATUS(WINAPI *qfn_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, ULONG *, void **);
typedef NTSTATUS(WINAPI *setfnprop_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, const WCHAR *, ULONG, UCHAR *);
typedef NTSTATUS(WINAPI *qfnprop_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, const WCHAR *, ULONG *, void **);
typedef NTSTATUS(WINAPI *addfnprov_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *rmfnprov_fn)(ULONG, const WCHAR *, ULONG, const WCHAR *, const WCHAR *);
typedef NTSTATUS(WINAPI *regnotify_fn)(HANDLE *);
typedef NTSTATUS(WINAPI *unregnotify_fn)(HANDLE);
typedef NTSTATUS(WINAPI *resolve_fn)(const WCHAR *, ULONG, const WCHAR *, const WCHAR *, ULONG, ULONG, ULONG *,
                                     void **);
typedef NTSTATUS(WINAPI *enumreg_fn)(ULONG *, void **);
typedef NTSTATUS(WINAPI *qreg_fn)(const WCHAR *, ULONG, ULONG, ULONG *, void **);
typedef NTSTATUS(WINAPI *regprov_fn)(const WCHAR *, ULONG, PROVREG_ *);
typedef NTSTATUS(WINAPI *unregprov_fn)(const WCHAR *);
typedef NTSTATUS(WINAPI *getif_fn)(const WCHAR *, const WCHAR *, void **, ULONG);
typedef NTSTATUS(WINAPI *getrng_fn)(const WCHAR *, void **, ULONG);
typedef NTSTATUS(WINAPI *audit_fn)(void *, void *, void *, void *);
typedef void(WINAPI *free_fn)(void *);

typedef NTSTATUS(WINAPI *open_fn)(BH *, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *close_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *getp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *setp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *enump_fn)(const WCHAR *, ULONG *, void **, ULONG);
typedef NTSTATUS(WINAPI *rand_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *chash_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *hdata_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *fhash_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *destroy_fn)(BH);
typedef NTSTATUS(WINAPI *gsk_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *gkp_fn)(BH, BH *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *fkp_fn)(BH, ULONG);

// advapi32's, resolved at run time.
typedef BOOL(WINAPI *opentok_fn)(HANDLE, DWORD, HANDLE *);
typedef BOOL(WINAPI *gettok_fn)(HANDLE, int, void *, DWORD, DWORD *);
typedef BOOL(WINAPI *settok_fn)(HANDLE, int, void *, DWORD);
typedef BOOL(WINAPI *member_fn)(HANDLE, void *, BOOL *);
typedef BOOL(WINAPI *restrict_fn)(HANDLE, DWORD, DWORD, SID_AND_ATTRIBUTES *, DWORD, void *, DWORD,
                                  SID_AND_ATTRIBUTES *, HANDLE *);
typedef BOOL(WINAPI *duptok_fn)(HANDLE, DWORD, void *, int, int, HANDLE *);
typedef BOOL(WINAPI *setthreadtok_fn)(HANDLE *, HANDLE);
typedef BOOL(WINAPI *cpau_fn)(HANDLE, const WCHAR *, WCHAR *, void *, void *, BOOL, DWORD, void *, const WCHAR *,
                              STARTUPINFOW *, PROCESS_INFORMATION *);
typedef BOOL(WINAPI *openthreadtok_fn)(HANDLE, DWORD, BOOL, HANDLE *);
typedef LONG(WINAPI *regkeysec_fn)(HKEY, DWORD, void *, DWORD *);
typedef BOOL(WINAPI *sd2sddl_fn)(void *, DWORD, DWORD, WCHAR **, ULONG *);
// ntdll's.
typedef NTSTATUS(NTAPI *qobj_fn)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *qevent_fn)(HANDLE, ULONG, void *, ULONG, ULONG *);

// advapi32's registry functions, resolved at run time (kernel32 stays the
// only import); a missing one answers ERROR_CALL_NOT_IMPLEMENTED.
static LONG WINAPI reg_missing_(void) {
    return ERROR_CALL_NOT_IMPLEMENTED;
}
static __typeof__(&RegOpenKeyExW) pRegOpenKeyExW_;
static __typeof__(&RegEnumKeyExW) pRegEnumKeyExW_;
static __typeof__(&RegCloseKey) pRegCloseKey_;
static __typeof__(&RegSetValueExW) pRegSetValueExW_;
static __typeof__(&RegDeleteValueW) pRegDeleteValueW_;
static __typeof__(&RegCreateKeyExW) pRegCreateKeyExW_;
static __typeof__(&RegDeleteKeyExW) pRegDeleteKeyExW_;
static __typeof__(&RegQueryInfoKeyW) pRegQueryInfoKeyW_;
static __typeof__(&RegEnumValueW) pRegEnumValueW_;
#define RegOpenKeyExW pRegOpenKeyExW_
#define RegEnumKeyExW pRegEnumKeyExW_
#define RegCloseKey pRegCloseKey_
#define RegSetValueExW pRegSetValueExW_
#define RegDeleteValueW pRegDeleteValueW_
#define RegCreateKeyExW pRegCreateKeyExW_
#define RegDeleteKeyExW pRegDeleteKeyExW_
#define RegQueryInfoKeyW pRegQueryInfoKeyW_
#define RegEnumValueW pRegEnumValueW_

static HMODULE hb, ha, hn;
static createctx_fn pCreateCtx;
static deletectx_fn pDeleteCtx;
static enumctx_fn pEnumCtx;
static cfgctx_fn pCfgCtx;
static qctxcfg_fn pQCtxCfg;
static addfn_fn pAddFn;
static rmfn_fn pRmFn;
static enumfn_fn pEnumFn;
static cfgfn_fn pCfgFn;
static qfn_fn pQFnCfg;
static qfn_fn pEnumFnProv;
static setfnprop_fn pSetFnProp;
static qfnprop_fn pQFnProp;
static addfnprov_fn pAddFnProv;
static rmfnprov_fn pRmFnProv;
static regnotify_fn pRegNotify;
static unregnotify_fn pUnregNotify;
static resolve_fn pResolve;
static enumreg_fn pEnumReg;
static qreg_fn pQReg;
static regprov_fn pRegProv;
static unregprov_fn pUnregProv;
static getif_fn pGetHash, pGetCipher, pGetAsym, pGetSecret, pGetSign, pGetKdf;
static getrng_fn pGetRng;
static audit_fn pAudit;
static free_fn pFree;
static open_fn pOpen;
static close_fn pClose;
static getp_fn pGet;
static setp_fn pSet;
static enump_fn pEnumP;
static rand_fn pRand;
static chash_fn pCreateHash;
static destroy_fn pDestroyHash, pDestroyKey;
static gsk_fn pGenKey;
static gkp_fn pGenKP;
static fkp_fn pFin;

static opentok_fn pOpenTok;
static gettok_fn pGetTok;
static settok_fn pSetTok;
static member_fn pMember;
static restrict_fn pRestrict;
static duptok_fn pDupTok;
static setthreadtok_fn pSetThreadTok;
static cpau_fn pCPAU;
static openthreadtok_fn pOpenThreadTok;
static regkeysec_fn pRegKeySec;
static sd2sddl_fn pSd2Sddl;
static qobj_fn pNtQueryObject;
static qevent_fn pNtQueryEvent;

static int have_cfg;     // the 20 configuration and provider exports and BCryptFreeBuffer
static int have_notify;  // BCryptRegisterConfigChangeNotify and its Unregister
typedef BOOL(WINAPI *handlecount_fn)(HANDLE, DWORD *);
static handlecount_fn pHandleCount;
static int child_mode;   // running as "--child <mode>"
static int quiet_;       // no "missing" lines (the child)

#define MS_PRIM L"Microsoft Primitive Provider"
#define CTX L"MinwineProbe39"
#define CTX2 L"MinwineProbe39b"
#define CTX3 L"MinwineProbe39c"
#define PROV L"Minwine Probe Provider"
#define PROV2 L"Minwine Probe Provider 2"
#define PROV_IMAGE L"minwine_probe_absent.dll"
#define PFN L"MINWINEPROBEHASH"
#define CFG_ROOT L"SYSTEM\\CurrentControlSet\\Control\\Cryptography\\Configuration"
#define PROV_ROOT L"SYSTEM\\CurrentControlSet\\Control\\Cryptography\\Providers"
#define CRYPT_ROOT L"SYSTEM\\CurrentControlSet\\Control\\Cryptography"
#define PAT_PTR ((void *)0x5A5A5A5A5A5A5A5Aull)
#define PAT_U32 0xA5A5A5A5u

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

/// The last call's status: " k=0x..." or " k=exc:0x...".
static void kst(const char *k) {
    sp(k);
    if (ge) {
        out("exc:");
        hex(ge);
    } else {
        hex((ULONG)gs);
    }
}

static void kw(const char *k, const WCHAR *w) {
    sp(k);
    if (!w)
        out("(null)");
    else
        put_name(w, wlen(w));
}

static char hexbuf_[4096];

/// Bytes in full hex through one buffer; "-" when empty.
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

/// " k=<hex>" up to 512 bytes, else " k=len:<n>:fnv:<hash>".
static void khl(const char *k, const unsigned char *p, unsigned n) {
    sp(k);
    if (n <= 512) {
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

static unsigned wbytes(const WCHAR *s) {
    return 2 * (wlen(s) + 1);
}

/// " k=<hex interface>" with its name when it has one.
static void kif(const char *k, ULONG i) {
    sp(k);
    hex(i);
}

// ------------------------------------------------------------ loading

static FARPROC gp(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (!p && !quiet_) {
        out("observe missing ");
        out(n);
        out("\n");
    }
    return p;
}

static void load_all(void) {
    SetLastError(0);
    hb = LoadLibraryW(L"bcrypt.dll");
    DWORD e = GetLastError();
    ha = LoadLibraryW(L"advapi32.dll");
    hn = GetModuleHandleW(L"ntdll.dll");
    if (!quiet_) {
        line("load", "modules", 0, 0);
        ks("bcrypt", hb ? "set" : "null");
        kd("error", hb ? 0 : (long long)e);
        ks("advapi32", ha ? "set" : "null");
        ks("ntdll", hn ? "set" : "null");
        nl();
    }
    pCreateCtx = (createctx_fn)(void *)gp(hb, "BCryptCreateContext");
    pDeleteCtx = (deletectx_fn)(void *)gp(hb, "BCryptDeleteContext");
    pEnumCtx = (enumctx_fn)(void *)gp(hb, "BCryptEnumContexts");
    pCfgCtx = (cfgctx_fn)(void *)gp(hb, "BCryptConfigureContext");
    pQCtxCfg = (qctxcfg_fn)(void *)gp(hb, "BCryptQueryContextConfiguration");
    pAddFn = (addfn_fn)(void *)gp(hb, "BCryptAddContextFunction");
    pRmFn = (rmfn_fn)(void *)gp(hb, "BCryptRemoveContextFunction");
    pEnumFn = (enumfn_fn)(void *)gp(hb, "BCryptEnumContextFunctions");
    pCfgFn = (cfgfn_fn)(void *)gp(hb, "BCryptConfigureContextFunction");
    pQFnCfg = (qfn_fn)(void *)gp(hb, "BCryptQueryContextFunctionConfiguration");
    pEnumFnProv = (qfn_fn)(void *)gp(hb, "BCryptEnumContextFunctionProviders");
    pSetFnProp = (setfnprop_fn)(void *)gp(hb, "BCryptSetContextFunctionProperty");
    pQFnProp = (qfnprop_fn)(void *)gp(hb, "BCryptQueryContextFunctionProperty");
    pAddFnProv = (addfnprov_fn)(void *)gp(hb, "BCryptAddContextFunctionProvider");
    pRmFnProv = (rmfnprov_fn)(void *)gp(hb, "BCryptRemoveContextFunctionProvider");
    pRegNotify = (regnotify_fn)(void *)gp(hb, "BCryptRegisterConfigChangeNotify");
    pUnregNotify = (unregnotify_fn)(void *)gp(hb, "BCryptUnregisterConfigChangeNotify");
    pResolve = (resolve_fn)(void *)gp(hb, "BCryptResolveProviders");
    pEnumReg = (enumreg_fn)(void *)gp(hb, "BCryptEnumRegisteredProviders");
    pQReg = (qreg_fn)(void *)gp(hb, "BCryptQueryProviderRegistration");
    pRegProv = (regprov_fn)(void *)gp(hb, "BCryptRegisterProvider");
    pUnregProv = (unregprov_fn)(void *)gp(hb, "BCryptUnregisterProvider");
    pGetHash = (getif_fn)(void *)gp(hb, "GetHashInterface");
    pGetCipher = (getif_fn)(void *)gp(hb, "GetCipherInterface");
    pGetAsym = (getif_fn)(void *)gp(hb, "GetAsymmetricEncryptionInterface");
    pGetSecret = (getif_fn)(void *)gp(hb, "GetSecretAgreementInterface");
    pGetSign = (getif_fn)(void *)gp(hb, "GetSignatureInterface");
    pGetRng = (getrng_fn)(void *)gp(hb, "GetRngInterface");
    pAudit = (audit_fn)(void *)gp(hb, "BCryptSetAuditingInterface");
    // Not a bcrypt.dll export in the ledger's list: looked up quietly.
    pGetKdf = (getif_fn)(void *)(hb ? GetProcAddress(hb, "GetKeyDerivationInterface") : 0);
    pFree = (free_fn)(void *)gp(hb, "BCryptFreeBuffer");
    pOpen = (open_fn)(void *)gp(hb, "BCryptOpenAlgorithmProvider");
    pClose = (close_fn)(void *)gp(hb, "BCryptCloseAlgorithmProvider");
    pGet = (getp_fn)(void *)gp(hb, "BCryptGetProperty");
    pSet = (setp_fn)(void *)gp(hb, "BCryptSetProperty");
    pEnumP = (enump_fn)(void *)gp(hb, "BCryptEnumProviders");
    pRand = (rand_fn)(void *)gp(hb, "BCryptGenRandom");
    pCreateHash = (chash_fn)(void *)gp(hb, "BCryptCreateHash");
    pDestroyHash = (destroy_fn)(void *)gp(hb, "BCryptDestroyHash");
    pDestroyKey = (destroy_fn)(void *)gp(hb, "BCryptDestroyKey");
    pGenKey = (gsk_fn)(void *)gp(hb, "BCryptGenerateSymmetricKey");
    pGenKP = (gkp_fn)(void *)gp(hb, "BCryptGenerateKeyPair");
    pFin = (fkp_fn)(void *)gp(hb, "BCryptFinalizeKeyPair");

    pOpenTok = (opentok_fn)(void *)gp(ha, "OpenProcessToken");
    pGetTok = (gettok_fn)(void *)gp(ha, "GetTokenInformation");
    pSetTok = (settok_fn)(void *)gp(ha, "SetTokenInformation");
    pMember = (member_fn)(void *)gp(ha, "CheckTokenMembership");
    pRestrict = (restrict_fn)(void *)gp(ha, "CreateRestrictedToken");
    pDupTok = (duptok_fn)(void *)gp(ha, "DuplicateTokenEx");
    pSetThreadTok = (setthreadtok_fn)(void *)gp(ha, "SetThreadToken");
    pCPAU = (cpau_fn)(void *)gp(ha, "CreateProcessAsUserW");
    pOpenThreadTok = (openthreadtok_fn)(void *)gp(ha, "OpenThreadToken");
    pRegOpenKeyExW_ = (__typeof__(pRegOpenKeyExW_))(void *)gp(ha, "RegOpenKeyExW");
    if (!pRegOpenKeyExW_)
        pRegOpenKeyExW_ = (__typeof__(pRegOpenKeyExW_))(void *)reg_missing_;
    pRegEnumKeyExW_ = (__typeof__(pRegEnumKeyExW_))(void *)gp(ha, "RegEnumKeyExW");
    if (!pRegEnumKeyExW_)
        pRegEnumKeyExW_ = (__typeof__(pRegEnumKeyExW_))(void *)reg_missing_;
    pRegCloseKey_ = (__typeof__(pRegCloseKey_))(void *)gp(ha, "RegCloseKey");
    if (!pRegCloseKey_)
        pRegCloseKey_ = (__typeof__(pRegCloseKey_))(void *)reg_missing_;
    pRegSetValueExW_ = (__typeof__(pRegSetValueExW_))(void *)gp(ha, "RegSetValueExW");
    if (!pRegSetValueExW_)
        pRegSetValueExW_ = (__typeof__(pRegSetValueExW_))(void *)reg_missing_;
    pRegDeleteValueW_ = (__typeof__(pRegDeleteValueW_))(void *)gp(ha, "RegDeleteValueW");
    if (!pRegDeleteValueW_)
        pRegDeleteValueW_ = (__typeof__(pRegDeleteValueW_))(void *)reg_missing_;
    pRegCreateKeyExW_ = (__typeof__(pRegCreateKeyExW_))(void *)gp(ha, "RegCreateKeyExW");
    if (!pRegCreateKeyExW_)
        pRegCreateKeyExW_ = (__typeof__(pRegCreateKeyExW_))(void *)reg_missing_;
    pRegDeleteKeyExW_ = (__typeof__(pRegDeleteKeyExW_))(void *)gp(ha, "RegDeleteKeyExW");
    if (!pRegDeleteKeyExW_)
        pRegDeleteKeyExW_ = (__typeof__(pRegDeleteKeyExW_))(void *)reg_missing_;
    pRegQueryInfoKeyW_ = (__typeof__(pRegQueryInfoKeyW_))(void *)gp(ha, "RegQueryInfoKeyW");
    if (!pRegQueryInfoKeyW_)
        pRegQueryInfoKeyW_ = (__typeof__(pRegQueryInfoKeyW_))(void *)reg_missing_;
    pRegEnumValueW_ = (__typeof__(pRegEnumValueW_))(void *)gp(ha, "RegEnumValueW");
    if (!pRegEnumValueW_)
        pRegEnumValueW_ = (__typeof__(pRegEnumValueW_))(void *)reg_missing_;
    pRegKeySec = (regkeysec_fn)(void *)gp(ha, "RegGetKeySecurity");
    pSd2Sddl = (sd2sddl_fn)(void *)gp(ha, "ConvertSecurityDescriptorToStringSecurityDescriptorW");
    pNtQueryObject = (qobj_fn)(void *)gp(hn, "NtQueryObject");
    pNtQueryEvent = (qevent_fn)(void *)gp(hn, "NtQueryEvent");

    // The notification pair gates the notify family only, so the other
    // families run where only it is missing (minwine's Task 39 slice 2a;
    // on Windows every export is present and nothing changes).
    have_cfg = pCreateCtx && pDeleteCtx && pEnumCtx && pCfgCtx && pQCtxCfg && pAddFn && pRmFn && pEnumFn && pCfgFn &&
               pQFnCfg && pEnumFnProv && pSetFnProp && pQFnProp && pAddFnProv && pRmFnProv && pResolve && pEnumReg &&
               pQReg && pRegProv && pUnregProv && pFree;
    have_notify = pRegNotify && pUnregNotify;
    // Resolved at run time: minwine's kernel32 lacks it (post-M9), and a
    // static import would end the process at the first call.
    pHandleCount = (handlecount_fn)(void *)gp(GetModuleHandleW(L"kernel32.dll"), "GetProcessHandleCount");
}

/// The process's handle count, 0 where GetProcessHandleCount is missing.
static DWORD handle_count(void) {
    DWORD n = 0;
    if (pHandleCount)
        pHandleCount(GetCurrentProcess(), &n);
    return n;
}

static int need(const char *fam, int have) {
    if (have)
        return 1;
    line(fam, "skipped", 0, 0);
    out(" missing-export\n");
    return 0;
}

// ------------------------------------------------------------ module names

static WCHAR modbuf_[MAX_PATH];

/// The base name of the module `p` falls in, "none" when it is in none,
/// "null" for NULL.
static void put_module(const void *p) {
    if (!p) {
        out("null");
        return;
    }
    HMODULE m = 0;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            (LPCWSTR)p, &m) ||
        !m) {
        out("none");
        return;
    }
    DWORD n = GetModuleFileNameW(m, modbuf_, MAX_PATH);
    if (n == 0) {
        out("unnamed");
        return;
    }
    DWORD s = n;
    while (s > 0 && modbuf_[s - 1] != '\\' && modbuf_[s - 1] != '/')
        s--;
    // Lower case, so a module's spelling in its loader entry does not matter.
    for (DWORD i = s; i < n; i++)
        if (modbuf_[i] >= 'A' && modbuf_[i] <= 'Z')
            modbuf_[i] = (WCHAR)(modbuf_[i] + 32);
    put_name(modbuf_ + s, n - s);
}

// Every bcrypt.dll export name of the live universe (66) and the export
// name each pointer is compared with.
static const char *all_exports[] = {
    "BCryptAddContextFunction", "BCryptAddContextFunctionProvider", "BCryptCloseAlgorithmProvider",
    "BCryptConfigureContext", "BCryptConfigureContextFunction", "BCryptCreateContext", "BCryptCreateHash",
    "BCryptCreateMultiHash", "BCryptDecapsulate", "BCryptDecrypt", "BCryptDeleteContext", "BCryptDeriveKey",
    "BCryptDeriveKeyCapi", "BCryptDeriveKeyPBKDF2", "BCryptDestroyHash", "BCryptDestroyKey", "BCryptDestroySecret",
    "BCryptDuplicateHash", "BCryptDuplicateKey", "BCryptEncapsulate", "BCryptEncrypt", "BCryptEnumAlgorithms",
    "BCryptEnumContextFunctionProviders", "BCryptEnumContextFunctions", "BCryptEnumContexts", "BCryptEnumProviders",
    "BCryptEnumRegisteredProviders", "BCryptExportKey", "BCryptFinalizeKeyPair", "BCryptFinishHash",
    "BCryptFreeBuffer", "BCryptGenRandom", "BCryptGenerateKeyPair", "BCryptGenerateSymmetricKey",
    "BCryptGetFipsAlgorithmMode", "BCryptGetProperty", "BCryptHash", "BCryptHashData", "BCryptImportKey",
    "BCryptImportKeyPair", "BCryptKeyDerivation", "BCryptOpenAlgorithmProvider", "BCryptProcessMultiOperations",
    "BCryptQueryContextConfiguration", "BCryptQueryContextFunctionConfiguration",
    "BCryptQueryContextFunctionProperty", "BCryptQueryProviderRegistration", "BCryptRegisterConfigChangeNotify",
    "BCryptRegisterProvider", "BCryptRemoveContextFunction", "BCryptRemoveContextFunctionProvider",
    "BCryptResolveProviders", "BCryptSecretAgreement", "BCryptSetAuditingInterface",
    "BCryptSetContextFunctionProperty", "BCryptSetProperty", "BCryptSignHash", "BCryptUnregisterConfigChangeNotify",
    "BCryptUnregisterProvider", "BCryptVerifySignature", "GetAsymmetricEncryptionInterface", "GetCipherInterface",
    "GetHashInterface", "GetRngInterface", "GetSecretAgreementInterface", "GetSignatureInterface"};

/// A function pointer: its module, then "=<export>" when it is one of
/// bcrypt.dll's exports.
static void put_fnptr(const void *p) {
    put_module(p);
    if (!p || !hb)
        return;
    for (unsigned i = 0; i < N(all_exports); i++) {
        if ((const void *)GetProcAddress(hb, all_exports[i]) == p) {
            out("=");
            out(all_exports[i]);
            return;
        }
    }
}

// ------------------------------------------------------------ buffers and layouts

static __attribute__((aligned(16))) unsigned char gbuf[(1 << 19) + 128];
#define GPAD 32
#define GOUT (gbuf + GPAD)
#define GMAX (1u << 19)

static void gprep(void) {
    fill(gbuf, sizeof gbuf, 0xCC);
}

/// " before= wrote= past=" for an output of `n` bytes at GOUT.
static void kguard(ULONG n) {
    kd("before", changed_count(gbuf, GPAD, 0xCC));
    kd("wrote", changed_count(GOUT, n, 0xCC));
    kd("past", changed_count(GOUT + n, 32, 0xCC));
}

// The buffer the pointers of a decoded structure are relative to.
static const unsigned char *cur_base;
static ULONG cur_cb;

static int mapped(unsigned long long q) {
    if (q < 0x10000 || q >= 0x800000000000ull)
        return 0;
    MEMORY_BASIC_INFORMATION mbi;
    if (!VirtualQuery((void *)q, &mbi, sizeof mbi))
        return 0;
    return mbi.State == MEM_COMMIT;
}

/// A pointer of the current structure: "@<off>", "ext" or "null".
static void put_rel(const void *p) {
    unsigned long long q = (unsigned long long)p;
    if (!q)
        out("null");
    else if (q >= (unsigned long long)cur_base && q < (unsigned long long)cur_base + cur_cb) {
        out("@");
        dec((long long)(q - (unsigned long long)cur_base));
    } else if (mapped(q))
        out("ext");
    else
        out("unmapped");
}

static void krel(const char *k, const void *p) {
    sp(k);
    put_rel(p);
}

/// A layout's digest with in-buffer pointers taken as offsets.
static unsigned long long layout_fnv(const unsigned char *b, ULONG cb) {
    unsigned long long h = 0xcbf29ce484222325ull;
    for (ULONG i = 0; i + 8 <= cb; i += 8) {
        unsigned long long q = *(const unsigned long long *)(b + i);
        if (q >= (unsigned long long)b && q < (unsigned long long)b + cb)
            q = 0xF000000000000000ull + (q - (unsigned long long)b);
        else if (mapped(q))
            q = 0xE000000000000000ull;
        for (int k = 0; k < 8; k++) {
            h ^= (unsigned char)(q >> (8 * k));
            h *= 0x100000001b3ull;
        }
    }
    for (ULONG i = cb & ~7u; i < cb; i++) {
        h ^= b[i];
        h *= 0x100000001b3ull;
    }
    return h;
}

/// " words=<w>.<w>..." over `cb` bytes at `b` (up to 4096 bytes, then
/// " words=len:<n>"); each 8-byte word is "@<off>", "ext" or 16 hex
/// digits in memory order; a tail shorter than 8 bytes is hex.
static void kwords(const unsigned char *b, ULONG cb) {
    sp("words");
    if (cb > 4096) {
        out("len:");
        dec(cb);
        return;
    }
    for (ULONG i = 0; i + 8 <= cb; i += 8) {
        if (i)
            out(".");
        unsigned long long q = *(const unsigned long long *)(b + i);
        if (q >= (unsigned long long)b && q < (unsigned long long)b + cb) {
            out("@");
            dec((long long)(q - (unsigned long long)b));
        } else if (mapped(q)) {
            out("ext");
        } else {
            put_hexfull(b + i, 8);
        }
    }
    if (cb & 7) {
        out(cb >= 8 ? "." : "");
        put_hexfull(b + (cb & ~7u), cb & 7);
    }
}

/// " heap=<n|no>": the process-heap block size behind `p`, or "no".
static void kheap(const void *p) {
    SIZE_T s = (SIZE_T)-1;
    __try {
        s = HeapSize(GetProcessHeap(), 0, p);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        s = (SIZE_T)-1;
    }
    sp("heap");
    if (s == (SIZE_T)-1)
        out("no");
    else
        dec((long long)s);
}

// ------------------------------------------------------------ decoders

enum { D_NONE, D_LIST, D_CFG, D_BYTES, D_REFS, D_REG };

static void dec_list(const char *tag, const unsigned char *b, ULONG cb) {
    const LIST_ *l = (const LIST_ *)b;
    line(tag, "list", 0, 0);
    kd("count", l->c);
    krel("array", l->rg);
    sp("names");
    for (ULONG i = 0; i < l->c && i < 4096; i++) {
        if (i)
            out(",");
        put_rel(l->rg[i]);
        out(":");
        if (l->rg[i])
            put_name(l->rg[i], wlen(l->rg[i]));
    }
    nl();
}

static void dec_cfg(const char *tag, const unsigned char *b, ULONG cb) {
    line(tag, "cfg", 0, 0);
    if (cb >= 8) {
        kx("flags", ((const CFG_ *)b)->dwFlags);
        kx("reserved", ((const CFG_ *)b)->dwReserved);
    }
    nl();
}

static void dec_bytes(const char *tag, const unsigned char *b, ULONG cb) {
    line(tag, "value", 0, 0);
    khl("bytes", b, cb);
    nl();
}

static void dec_imgref(const char *k, const IMGREF_ *r) {
    sp(k);
    put_rel(r);
    if (r) {
        out(":");
        put_rel(r->pszImage);
        out(":");
        if (r->pszImage)
            put_name(r->pszImage, wlen(r->pszImage));
        out(":");
        hex(r->dwFlags);
    }
}

static void dec_refs(const char *tag, const unsigned char *b, ULONG cb) {
    const PROVREFS_ *r = (const PROVREFS_ *)b;
    line(tag, "refs", 0, 0);
    kd("count", r->cProviders);
    krel("array", r->rgpProviders);
    nl();
    for (ULONG i = 0; i < r->cProviders && i < 4096; i++) {
        const PROVREF_ *p = r->rgpProviders[i];
        line(tag, "ref", 0, 0);
        out(num(i));
        krel("at", p);
        if (p) {
            kif("if", p->dwInterface);
            sp("fn");
            put_rel(p->pszFunction);
            out(":");
            if (p->pszFunction)
                put_name(p->pszFunction, wlen(p->pszFunction));
            sp("prov");
            put_rel(p->pszProvider);
            out(":");
            if (p->pszProvider)
                put_name(p->pszProvider, wlen(p->pszProvider));
            kd("props", p->cProperties);
            krel("props-array", p->rgpProperties);
            for (ULONG j = 0; j < p->cProperties && j < 64; j++) {
                const PROPREF_ *q = p->rgpProperties[j];
                sp("prop");
                put_rel(q);
                if (q) {
                    out(":");
                    if (q->pszProperty)
                        put_name(q->pszProperty, wlen(q->pszProperty));
                    out(":");
                    dec(q->cbValue);
                    out(":");
                    put_rel(q->pbValue);
                    out(":");
                    if (q->pbValue && q->cbValue <= 256)
                        put_hexfull(q->pbValue, q->cbValue);
                }
            }
            dec_imgref("um", p->pUM);
            dec_imgref("km", p->pKM);
        }
        nl();
    }
}

static void dec_imgreg(const char *tag, const char *which, const IMGREG_ *g) {
    line(tag, which, 0, 0);
    krel("at", g);
    if (g) {
        sp("image");
        put_rel(g->pszImage);
        out(":");
        if (g->pszImage)
            put_name(g->pszImage, wlen(g->pszImage));
        kd("interfaces", g->cInterfaces);
        krel("array", g->rgpInterfaces);
    }
    nl();
    if (!g)
        return;
    for (ULONG i = 0; i < g->cInterfaces && i < 64; i++) {
        const IFREG_ *f = g->rgpInterfaces[i];
        line(tag, which, 0, "if");
        out(num(i));
        krel("at", f);
        if (f) {
            kif("if", f->dwInterface);
            kx("flags", f->dwFlags);
            kd("functions", f->cFunctions);
            krel("array", f->rgpszFunctions);
            sp("names");
            for (ULONG j = 0; j < f->cFunctions && j < 4096; j++) {
                if (j)
                    out(",");
                put_rel(f->rgpszFunctions[j]);
                out(":");
                if (f->rgpszFunctions[j])
                    put_name(f->rgpszFunctions[j], wlen(f->rgpszFunctions[j]));
            }
        }
        nl();
    }
}

static void dec_reg(const char *tag, const unsigned char *b, ULONG cb) {
    const PROVREG_ *r = (const PROVREG_ *)b;
    line(tag, "reg", 0, 0);
    kd("aliases", r->cAliases);
    krel("alias-array", r->rgpszAliases);
    for (ULONG i = 0; i < r->cAliases && i < 64; i++) {
        sp("alias");
        put_rel(r->rgpszAliases[i]);
        out(":");
        if (r->rgpszAliases[i])
            put_name(r->rgpszAliases[i], wlen(r->rgpszAliases[i]));
    }
    krel("um", r->pUM);
    krel("km", r->pKM);
    nl();
    if (r->pUM)
        dec_imgreg(tag, "um", r->pUM);
    if (r->pKM)
        dec_imgreg(tag, "km", r->pKM);
}

/// Decode `b` (`cb` bytes) as structure `d`, an exception caught.
static void decode(int d, const char *tag, const unsigned char *b, ULONG cb) {
    if (!b || d == D_NONE)
        return;
    cur_base = b;
    cur_cb = cb;
    __try {
        switch (d) {
        case D_LIST:
            dec_list(tag, b, cb);
            break;
        case D_CFG:
            dec_cfg(tag, b, cb);
            break;
        case D_BYTES:
            dec_bytes(tag, b, cb);
            break;
        case D_REFS:
            dec_refs(tag, b, cb);
            break;
        case D_REG:
            dec_reg(tag, b, cb);
            break;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out(" decode-exception=");
        hex(GetExceptionCode());
        nl();
    }
}

// ------------------------------------------------------------ the two-pass queries

enum { K_ENUMCTX, K_QCTXCFG, K_ENUMFN, K_QFNCFG, K_ENUMFNPROV, K_QFNPROP, K_RESOLVE, K_ENUMREG, K_QREG };

// The arguments of the next query.
static struct {
    ULONG table;
    const WCHAR *ctx;
    ULONG iface;
    const WCHAR *fn;
    const WCHAR *prop;
    const WCHAR *prov;
    ULONG mode;
    ULONG flags;
} A;

static void args(ULONG table, const WCHAR *ctx, ULONG iface, const WCHAR *fn) {
    A.table = table;
    A.ctx = ctx;
    A.iface = iface;
    A.fn = fn;
    A.prop = 0;
    A.prov = 0;
    A.mode = P_CRYPT_UM;
    A.flags = 0;
}

static NTSTATUS qcall(int k, ULONG *pcb, void **pp) {
    switch (k) {
    case K_ENUMCTX:
        return pEnumCtx(A.table, pcb, pp);
    case K_QCTXCFG:
        return pQCtxCfg(A.table, A.ctx, pcb, pp);
    case K_ENUMFN:
        return pEnumFn(A.table, A.ctx, A.iface, pcb, pp);
    case K_QFNCFG:
        return pQFnCfg(A.table, A.ctx, A.iface, A.fn, pcb, pp);
    case K_ENUMFNPROV:
        return pEnumFnProv(A.table, A.ctx, A.iface, A.fn, pcb, pp);
    case K_QFNPROP:
        return pQFnProp(A.table, A.ctx, A.iface, A.fn, A.prop, pcb, pp);
    case K_RESOLVE:
        return pResolve(A.ctx, A.iface, A.fn, A.prov, A.mode, A.flags, pcb, pp);
    case K_ENUMREG:
        return pEnumReg(pcb, pp);
    case K_QREG:
        return pQReg(A.prov, A.mode, A.iface, pcb, pp);
    }
    return (NTSTATUS)0xEEEEEEEE;
}

/// One call with the provider allocating the buffer: a line with " st= cb=
/// ptr= heap=" (and " words=" if `words`), then the decoded structure's
/// lines; the buffer is freed with BCryptFreeBuffer. The status.
static NTSTATUS qalloc(const char *tag, int k, int d, int words) {
    ULONG cb = 0;
    void *p = 0;
    G(qcall(k, &cb, &p));
    NTSTATUS st = (NTSTATUS)stv();
    line(tag, 0, 0, 0);
    kst("st");
    kcb("cb", cb);
    kptr("ptr", p);
    if (p && p != PAT_PTR && !ge) {
        kheap(p);
        if (words) {
            __try {
                kwords((const unsigned char *)p, cb);
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                kx("words-exception", GetExceptionCode());
            }
        }
        nl();
        decode(d, tag, (const unsigned char *)p, cb);
        pFree(p);
    } else {
        nl();
    }
    return st;
}

/// Every way to size and fill the buffer, on one line: the size query
/// (ppBuffer NULL), the provider's allocation (with the layout in words),
/// the caller's buffer of the exact size (its layout digest compared with
/// the allocation's), one byte short, larger, pcbBuffer NULL, and the
/// allocation with a garbage size on entry. Then the structure's lines.
static void qtwo(const char *tag, int k, int d) {
    // (1) size query.
    ULONG cb1 = PAT_U32;
    G(qcall(k, &cb1, 0));
    line(tag, "size", 0, 0);
    kst("st");
    kcb("cb", cb1);
    nl();
    // (2) the provider allocates.
    ULONG cb2 = 0;
    void *p = 0;
    G(qcall(k, &cb2, &p));
    unsigned long long lay = 0;
    line(tag, "alloc", 0, 0);
    kst("st");
    kcb("cb", cb2);
    kptr("ptr", p);
    if (p && p != PAT_PTR && !ge) {
        kheap(p);
        __try {
            lay = layout_fnv((const unsigned char *)p, cb2);
            kwords((const unsigned char *)p, cb2);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            kx("words-exception", GetExceptionCode());
        }
    }
    nl();
    if (p && p != PAT_PTR && !ge)
        decode(d, tag, (const unsigned char *)p, cb2);
    ULONG n = cb1 != PAT_U32 && cb1 ? cb1 : cb2;
    if (p && p != PAT_PTR && !ge)
        pFree(p);
    if (n == 0 || n >= GMAX)
        return;
    // (3) the caller's buffer, exact.
    gprep();
    ULONG cb3 = n;
    void *q = GOUT;
    G(qcall(k, &cb3, &q));
    line(tag, "own", 0, 0);
    kst("st");
    kcb("cb", cb3);
    ks("ptr", q == GOUT ? "same" : q ? "other" : "null");
    kguard(n);
    if (ok() && q == GOUT && cb3 <= n)
        kyn("same-layout", layout_fnv(GOUT, cb3) == lay);
    nl();
    // (4) one byte short.
    gprep();
    ULONG cb4 = n - 1;
    q = GOUT;
    G(qcall(k, &cb4, &q));
    line(tag, "short", 0, 0);
    kst("st");
    kcb("cb", cb4);
    ks("ptr", q == GOUT ? "same" : q ? "other" : "null");
    kguard(n - 1);
    nl();
    // (5) larger.
    gprep();
    ULONG cb5 = n + 64;
    q = GOUT;
    G(qcall(k, &cb5, &q));
    line(tag, "large", 0, 0);
    kst("st");
    kcb("cb", cb5);
    kguard(n + 64);
    nl();
    // (6) pcbBuffer NULL with the provider allocating.
    void *r = 0;
    G(qcall(k, 0, &r));
    line(tag, "pcb-null", 0, 0);
    kst("st");
    kptr("ptr", r);
    nl();
    if (r && r != PAT_PTR && !ge)
        pFree(r);
    // (7) the provider allocates, a garbage size on entry.
    ULONG cb7 = PAT_U32;
    void *s = 0;
    G(qcall(k, &cb7, &s));
    line(tag, "alloc-garbage-cb", 0, 0);
    kst("st");
    kcb("cb", cb7);
    kptr("ptr", s);
    nl();
    if (s && s != PAT_PTR && !ge)
        pFree(s);
}

// ------------------------------------------------------------ the registry

static unsigned long long rdigest_;

static void rfeed(const void *p, unsigned n) {
    const unsigned char *b = p;
    for (unsigned i = 0; i < n; i++) {
        rdigest_ ^= b[i];
        rdigest_ *= 0x100000001b3ull;
    }
}

/// A registry path below its root: "/" between keys, other characters as
/// put_name prints them.
static void put_regpath(const WCHAR *s) {
    unsigned n = wlen(s);
    if (n == 0)
        out("(root)");
    unsigned i = 0;
    while (i < n) {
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

static unsigned char rval_[1 << 16];
static WCHAR rname_[16384];
static WCHAR rfull_[2048];

/// SDDL with each S-1-5-21 identifier authority as "x" (its RID kept).
static void put_sddl(const WCHAR *s) {
    unsigned n = wlen(s);
    for (unsigned i = 0; i < n;) {
        static const WCHAR pre[] = L"S-1-5-21-";
        unsigned k = 0;
        while (k < 9 && i + k < n && s[i + k] == pre[k])
            k++;
        if (k == 9) {
            unsigned j = i + 9;
            while (j < n && s[j] != ';' && s[j] != ')' && s[j] != '(')
                j++;
            unsigned last = j;
            while (last > i + 9 && s[last - 1] != '-')
                last--;
            out("S-1-5-21-x-");
            put_name(s + last, j - last);
            i = j;
        } else {
            put_name(s + i, 1);
            i++;
        }
    }
}

/// " sddl=<SDDL>" of the key's owner, group and DACL.
static void ksddl(HKEY k) {
    sp("sddl");
    if (!pRegKeySec || !pSd2Sddl) {
        out("unavailable");
        return;
    }
    DWORD cb = sizeof rval_;
    LONG r = pRegKeySec(k, OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                        rval_, &cb);
    if (r != 0) {
        out("err:");
        dec(r);
        return;
    }
    WCHAR *s = 0;
    ULONG n = 0;
    if (!pSd2Sddl(rval_, 1, OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &s,
                  &n) ||
        !s) {
        out("conv-err:");
        dec(GetLastError());
        return;
    }
    put_sddl(s);
    LocalFree(s);
}

/// Every key and value below HKLM\<rfull_> (the path relative to
/// `rootlen`), depth first in enumeration order, each line fed to the
/// digest. `sddl_depth`: keys up to this depth print their SDDL.
static void regwalk(const char *tag, unsigned rootlen, int depth, int sddl_depth, int print) {
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, rfull_, 0, KEY_READ, &k);
    const WCHAR *rel = rfull_ + rootlen + (rfull_[rootlen] == '\\' ? 1 : 0);
    rfeed(rel, 2 * wlen(rel));
    if (r != 0) {
        if (print) {
            line("registry", tag, 0, "key");
            out(" ");
            put_regpath(rel);
            kd("open", r);
            nl();
        }
        rfeed(&r, 4);
        return;
    }
    DWORD nsub = 0, nval = 0;
    RegQueryInfoKeyW(k, 0, 0, 0, &nsub, 0, 0, &nval, 0, 0, 0, 0);
    if (print) {
        line("registry", tag, 0, "key");
        out(" ");
        put_regpath(rel);
        kd("subkeys", nsub);
        kd("values", nval);
        if (depth <= sddl_depth)
            ksddl(k);
        nl();
    }
    for (DWORD i = 0;; i++) {
        DWORD nn = N(rname_), t = 0, sz = sizeof rval_;
        LONG e = RegEnumValueW(k, i, rname_, &nn, 0, &t, rval_, &sz);
        if (e != 0)
            break;
        rfeed(rname_, 2 * nn);
        rfeed(&t, 4);
        rfeed(rval_, sz);
        if (!print)
            continue;
        line("registry", tag, 0, "value");
        out(" ");
        put_regpath(rel);
        out(" name=");
        put_name(rname_, nn);
        kd("type", t);
        kd("len", sz);
        sp("data");
        if ((t == REG_SZ || t == REG_EXPAND_SZ || t == REG_MULTI_SZ) && sz % 2 == 0 && sz <= 16384)
            put_name((const WCHAR *)rval_, sz / 2);
        else if (sz <= 256)
            put_hexfull(rval_, sz);
        else {
            out("len:");
            dec(sz);
            out(":fnv:");
            hex(fnv(rval_, sz));
        }
        nl();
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
            regwalk(tag, rootlen, depth + 1, sddl_depth, print);
            rfull_[len] = 0;
        }
    }
    RegCloseKey(k);
}

/// The digest of the tree at HKLM\<root>, printing every line if `print`.
static unsigned long long regtree(const char *tag, const WCHAR *root, int sddl_depth, int print) {
    rdigest_ = 0xcbf29ce484222325ull;
    wput(rfull_, root);
    regwalk(tag, wlen(root), 0, sddl_depth, print);
    return rdigest_;
}

static unsigned long long cfg_digest0, prov_digest0;

/// The digest of HKLM\<root>\<sub> (no lines).
static unsigned long long subtree(const WCHAR *root, const WCHAR *sub) {
    rdigest_ = 0xcbf29ce484222325ull;
    WCHAR *e = wput(rfull_, root);
    unsigned rootlen = wlen(root);
    if (sub && *sub) {
        *e++ = '\\';
        wput(e, sub);
    }
    regwalk("x", rootlen, 0, -1, 0);
    return rdigest_;
}

// ------------------------------------------------------------ children

static WCHAR selfpath_[MAX_PATH + 1];
static WCHAR childcmd_[MAX_PATH + 64];

/// Run this program as "--child <mode>" (with `token` as its primary token
/// when not 0) and copy its output through; " child-start=<0|error>
/// child-exit=<code>" on a line of its own.
static void run_child(const char *fam, const char *mode, HANDLE token) {
    DWORD n = GetModuleFileNameW(0, selfpath_, MAX_PATH);
    selfpath_[n < MAX_PATH ? n : MAX_PATH] = 0;
    WCHAR *c = childcmd_;
    *c++ = '"';
    c = wput(c, selfpath_);
    *c++ = '"';
    c = wput(c, L" --child ");
    while (*mode)
        *c++ = (WCHAR)*mode++;
    *c = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd = 0, wr = 0;
    line(fam, "child", 0, 0);
    if (!CreatePipe(&rd, &wr, &sa, 0)) {
        kd("pipe-error", GetLastError());
        nl();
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
    BOOL started;
    if (token)
        started = pCPAU ? pCPAU(token, 0, childcmd_, 0, 0, TRUE, 0, 0, 0, &si, &pi) : FALSE;
    else
        started = CreateProcessW(0, childcmd_, 0, 0, TRUE, 0, 0, 0, &si, &pi);
    DWORD e = started ? 0 : GetLastError();
    CloseHandle(wr);
    kd("start", e);
    nl();
    if (started) {
        static char cbuf[4096];
        for (;;) {
            DWORD got = 0;
            if (!ReadFile(rd, cbuf, sizeof cbuf, &got, 0) || got == 0)
                break;
            out_n(cbuf, got);
        }
        WaitForSingleObject(pi.hProcess, 30000);
        DWORD code = 0;
        GetExitCodeProcess(pi.hProcess, &code);
        line(fam, "child-exit", 0, 0);
        out(" ");
        dec(code);
        nl();
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    CloseHandle(rd);
}

// ------------------------------------------------------------ helpers

/// " k=<status>" of a list query with the provider allocating and the
/// names (",") after a colon: " k=0x0:4:a,b,c,d".
static void klist(const char *k, int kind) {
    ULONG cb = 0;
    void *p = 0;
    G(qcall(kind, &cb, &p));
    kst(k);
    if (ok() && p) {
        __try {
            const LIST_ *l = (const LIST_ *)p;
            out(":");
            dec(l->c);
            out(":");
            for (ULONG i = 0; i < l->c && i < 4096; i++) {
                if (i)
                    out(",");
                put_name(l->rg[i], wlen(l->rg[i]));
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            out(":exc");
        }
        pFree(p);
    }
}

/// " k=<status>[:flags]" of a configuration query (context or function).
static void kcfgq(const char *k, int kind) {
    ULONG cb = 0;
    void *p = 0;
    G(qcall(kind, &cb, &p));
    kst(k);
    if (ok() && p) {
        out(":");
        hex(((CFG_ *)p)->dwFlags);
        out(":");
        hex(((CFG_ *)p)->dwReserved);
        pFree(p);
    }
}

/// " k=<status>:<cb>" of a query with the provider allocating.
static void kstq(const char *k, int kind) {
    ULONG cb = PAT_U32;
    void *p = 0;
    G(qcall(kind, &cb, &p));
    kst(k);
    out(":");
    if (cb == PAT_U32)
        out("untouched");
    else
        dec(cb);
    if (ok() && p)
        pFree(p);
}

/// " k=<status>[:<cb>:<hex>]" of a property query.
static void kbytesq(const char *k, int kind) {
    ULONG cb = 0;
    void *p = 0;
    G(qcall(kind, &cb, &p));
    kst(k);
    if (ok() && p) {
        out(":");
        dec(cb);
        out(":");
        put_hexfull(p, cb <= 512 ? cb : 512);
        pFree(p);
    }
}

/// " k=<status>:<first provider>:<count>" of a resolution.
static void kresolve(const char *k) {
    ULONG cb = 0;
    void *p = 0;
    G(qcall(K_RESOLVE, &cb, &p));
    kst(k);
    if (ok() && p) {
        __try {
            const PROVREFS_ *r = (const PROVREFS_ *)p;
            out(":");
            dec(r->cProviders);
            for (ULONG i = 0; i < r->cProviders && i < 16; i++) {
                const PROVREF_ *q = r->rgpProviders[i];
                out(":");
                put_name(q->pszFunction, wlen(q->pszFunction));
                out("/");
                put_name(q->pszProvider, wlen(q->pszProvider));
                out("/");
                if (q->pUM && q->pUM->pszImage)
                    put_name(q->pUM->pszImage, wlen(q->pUM->pszImage));
                else
                    out("-");
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            out(":exc");
        }
        pFree(p);
    }
}

/// " k=<status>[:<provider names>]" of BCryptEnumProviders(alg).
static void kenump(const char *k, const WCHAR *alg) {
    ULONG c = 0;
    void *p = 0;
    G(pEnumP(alg, &c, &p, 0));
    kst(k);
    if (ok() && p) {
        out(":");
        dec(c);
        for (ULONG i = 0; i < c && i < 16; i++) {
            out(":");
            const WCHAR *w = ((WCHAR **)p)[i];
            put_name(w, wlen(w));
        }
        pFree(p);
    }
}

/// " k=<status>" of BCryptOpenAlgorithmProvider(alg, prov); closes it.
static void kopen(const char *k, const WCHAR *alg, const WCHAR *prov) {
    BH h = 0;
    G(pOpen(&h, alg, prov, 0));
    kst(k);
    if (ok() && h)
        pClose(h, 0);
}

/// Undo whatever an earlier run of the probe left.
// Default's flags as the run found them (r1 showed BCryptConfigureContext
// with a NULL name configures Default, D635 item 2): -1 until read.
static long long default_flags0_ = -1;

static void save_default_flags(void) {
    if (default_flags0_ >= 0)
        return;
    ULONG cb = 0;
    void *p = 0;
    G(pQCtxCfg(P_CRYPT_LOCAL, L"Default", &cb, &p));
    if (ok() && p) {
        default_flags0_ = ((CFG_ *)p)->dwFlags;
        pFree(p);
    }
}

/// " default-flags=<status>": Default's flags put back as the run found them.
static void restore_default_flags(void) {
    sp("default-flags");
    if (default_flags0_ < 0) {
        out("unknown");
        return;
    }
    CFG_ c = {(ULONG)default_flags0_, 0};
    G(pCfgCtx(P_CRYPT_LOCAL, L"Default", &c));
    hex(stv());
}

static void sweep(const char *fam) {
    line(fam, "sweep", 0, 0);
    restore_default_flags();
    G(pRmFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV));
    kst("default-sha256-prov");
    // Whatever a registration may have put into Default by itself: the
    // names exist only in the probe's registration.
    G(pRmFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV2));
    kst("default-sha256-prov2");
    static const WCHAR *const provs[] = {PROV, PROV2};
    for (unsigned i = 0; i < 2; i++) {
        G(pRmFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, PFN, provs[i]));
        kst(i ? "default-pfn-prov2" : "default-pfn-prov");
        G(pRmFnProv(P_CRYPT_LOCAL, L"Default", IF_CIPHER, L"MINWINEPROBECIPHER", provs[i]));
        kst(i ? "default-pcipher-prov2" : "default-pcipher-prov");
    }
    G(pRmFn(P_CRYPT_LOCAL, L"Default", IF_HASH, PFN));
    kst("default-pfn");
    G(pRmFn(P_CRYPT_LOCAL, L"Default", IF_CIPHER, L"MINWINEPROBECIPHER"));
    kst("default-pcipher");
    static const WCHAR *ctxs[] = {CTX, CTX2, CTX3};
    for (unsigned i = 0; i < N(ctxs); i++) {
        G(pDeleteCtx(P_CRYPT_LOCAL, ctxs[i]));
        kst(i == 0 ? "ctx" : i == 1 ? "ctx2" : "ctx3");
    }
    G(pUnregProv(PROV));
    kst("prov");
    G(pUnregProv(PROV2));
    kst("prov2");
    nl();
}

// The registration structure of PROV: an alias, a user-mode image that
// does not exist, the hash interface with PFN and SHA256 and the cipher
// interface with one name of its own.
static WCHAR *prov_alias_[] = {(WCHAR *)L"MinwineProbeAlias"};
static WCHAR *prov_hash_fns_[] = {(WCHAR *)PFN, (WCHAR *)L"SHA256"};
static WCHAR *prov_cipher_fns_[] = {(WCHAR *)L"MINWINEPROBECIPHER"};
static IFREG_ prov_if_hash_ = {IF_HASH, P_CRYPT_LOCAL, 2, prov_hash_fns_};
static IFREG_ prov_if_cipher_ = {IF_CIPHER, P_CRYPT_LOCAL, 1, prov_cipher_fns_};
static IFREG_ *prov_ifs_[] = {&prov_if_hash_, &prov_if_cipher_};
static IMGREG_ prov_um_ = {(WCHAR *)PROV_IMAGE, 2, prov_ifs_};
static PROVREG_ prov_reg_ = {1, prov_alias_, &prov_um_, 0};

// ------------------------------------------------------------ token

static void sid_rid(const unsigned char *sid, ULONG *rid) {
    *rid = sid[1] ? *(const ULONG *)(sid + 8 + 4 * (sid[1] - 1)) : 0;
}

static unsigned char admins_sid_[16] = {1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0};  // S-1-5-32-544
static unsigned char medium_sid_[12] = {1, 1, 0, 0, 0, 0, 0, 16, 0, 0x20, 0, 0};             // S-1-16-8192

/// The token's elevation, elevation type, integrity RID, Administrators
/// membership and privilege count: " elevated= type= integrity=
/// admins= privileges= enabled=". `tok` 0 is the effective token.
static void ktoken(HANDLE tok) {
    if (!pGetTok) {
        ks("token", "unavailable");
        return;
    }
    static unsigned char tb[4096];
    DWORD got = 0;
    if (pGetTok(tok, 20, tb, sizeof tb, &got))  // TokenElevation
        kd("elevated", *(DWORD *)tb);
    else
        kd("elevated-err", GetLastError());
    if (pGetTok(tok, 18, tb, sizeof tb, &got))  // TokenElevationType
        kd("type", *(DWORD *)tb);
    else
        kd("type-err", GetLastError());
    if (pGetTok(tok, 25, tb, sizeof tb, &got)) {  // TokenIntegrityLevel
        ULONG rid = 0;
        sid_rid(*(unsigned char **)tb, &rid);
        kx("integrity", rid);
    } else {
        kd("integrity-err", GetLastError());
    }
    if (pGetTok(tok, 3, tb, sizeof tb, &got)) {  // TokenPrivileges
        ULONG n = *(ULONG *)tb, en = 0;
        LUID_AND_ATTRIBUTES *la = (LUID_AND_ATTRIBUTES *)(tb + 4);
        for (ULONG i = 0; i < n; i++)
            en += (la[i].Attributes & SE_PRIVILEGE_ENABLED) != 0;
        kd("privileges", n);
        kd("enabled", en);
    }
    BOOL is = FALSE;
    if (pMember && pMember(0, admins_sid_, &is))
        kyn("admins", is);
    else
        kd("admins-err", GetLastError());
}

static void fam_token(void) {
    line("token", "process", 0, 0);
    HANDLE t = 0;
    if (pOpenTok && pOpenTok(GetCurrentProcess(), TOKEN_QUERY, &t)) {
        ktoken(t);
        CloseHandle(t);
    } else {
        kd("open-err", GetLastError());
    }
    nl();
}

/// A restricted copy of the process token: no privileges but
/// SeChangeNotify, Administrators deny-only, medium integrity. 0 when it
/// cannot be made.
static HANDLE restricted_token(const char *fam) {
    HANDLE t = 0, r = 0;
    line(fam, "restricted", 0, 0);
    if (!pOpenTok || !pRestrict ||
        !pOpenTok(GetCurrentProcess(),
                  TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT, &t)) {
        kd("open-err", GetLastError());
        nl();
        return 0;
    }
    SID_AND_ATTRIBUTES deny = {(PSID)admins_sid_, 0};
    BOOL okr = pRestrict(t, DISABLE_MAX_PRIVILEGE, 1, &deny, 0, 0, 0, 0, &r);
    CloseHandle(t);
    if (!okr) {
        kd("restrict-err", GetLastError());
        nl();
        return 0;
    }
    struct {
        SID_AND_ATTRIBUTES Label;
    } ml = {{(PSID)medium_sid_, SE_GROUP_INTEGRITY}};
    BOOL oki = pSetTok ? pSetTok(r, 25, &ml, sizeof ml + sizeof medium_sid_) : FALSE;
    kd("medium", oki ? 0 : (long long)GetLastError());
    nl();
    return r;
}

// ------------------------------------------------------------ exports

/// Each Task 39 export's presence, and from bcrypt.dll's export directory
/// whether it is a forwarder (its target printed) and which other exports
/// share its address.
static void fam_exports(void) {
    line("exports", "count", 0, 0);
    unsigned have = 0;
    for (unsigned i = 0; i < N(all_exports); i++)
        have += hb && GetProcAddress(hb, all_exports[i]) != 0;
    kd("present", have);
    kd("of", N(all_exports));
    kyn("GetKeyDerivationInterface", pGetKdf != 0);
    nl();
    if (!hb)
        return;
    const unsigned char *base = (const unsigned char *)hb;
    __try {
        const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
        const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
        const IMAGE_DATA_DIRECTORY *dd = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
        const IMAGE_EXPORT_DIRECTORY *ed = (const IMAGE_EXPORT_DIRECTORY *)(base + dd->VirtualAddress);
        const ULONG *names = (const ULONG *)(base + ed->AddressOfNames);
        const USHORT *ords = (const USHORT *)(base + ed->AddressOfNameOrdinals);
        const ULONG *funcs = (const ULONG *)(base + ed->AddressOfFunctions);
        line("exports", "directory", 0, 0);
        kd("names", ed->NumberOfNames);
        kd("functions", ed->NumberOfFunctions);
        kd("ordinal-base", ed->Base);
        nl();
        for (ULONG i = 0; i < ed->NumberOfNames; i++) {
            const char *nm = (const char *)(base + names[i]);
            ULONG rva = funcs[ords[i]];
            line("exports", "entry", 0, 0);
            out(" ");
            out(nm);
            kd("ordinal", ed->Base + ords[i]);
            if (rva >= dd->VirtualAddress && rva < dd->VirtualAddress + dd->Size) {
                ks("forwarder", (const char *)(base + rva));
            } else {
                sp("shares");
                int any = 0;
                for (ULONG j = 0; j < ed->NumberOfNames; j++) {
                    if (j != i && funcs[ords[j]] == rva) {
                        if (any)
                            out(",");
                        out((const char *)(base + names[j]));
                        any = 1;
                    }
                }
                if (!any)
                    out("-");
            }
            nl();
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("exports", "exception", GetExceptionCode());
    }
}

// ------------------------------------------------------------ registry

static void fam_registry(void) {
    // The Cryptography key's direct subkeys, then both trees in full with
    // the SDDL of the keys down to the context and provider level.
    HKEY k = 0;
    line("registry", "cryptography", 0, 0);
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, CRYPT_ROOT, 0, KEY_READ, &k);
    kd("open", r);
    if (r == 0) {
        sp("subkeys");
        for (DWORD i = 0;; i++) {
            WCHAR sub[256];
            DWORD nn = N(sub);
            if (RegEnumKeyExW(k, i, sub, &nn, 0, 0, 0, 0) != 0)
                break;
            if (i)
                out(",");
            put_name(sub, nn);
        }
        ksddl(k);
        RegCloseKey(k);
    }
    nl();
    cfg_digest0 = regtree("cfg", CFG_ROOT, 3, 1);
    prov_digest0 = regtree("prov", PROV_ROOT, 1, 1);
    // Added for r2: the policy tree that may filter interface 0x10002's
    // list (r1 lists 10 of the 28 suites the Local table holds).
    regtree("policy", L"SOFTWARE\\Policies\\Microsoft\\Cryptography\\Configuration", 2, 1);
    line("registry", "digest", 0, 0);
    kx("cfg", cfg_digest0);
    kx("prov", prov_digest0);
    nl();
    // A write of a value of its own below the Local table: whether the
    // process can write there at all (undone at once).
    HKEY l = 0;
    line("registry", "write", 0, 0);
    r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, CFG_ROOT L"\\Local", 0, KEY_SET_VALUE, &l);
    kd("open-set-value", r);
    if (r == 0)
        RegCloseKey(l);
    nl();
}

// ------------------------------------------------------------ enum

static const ULONG ifaces[] = {1, 2, 3, 4, 5, 6, 7, 8, 0x10001, 0x10002, 0x10003, 0x10004};

static void fam_enum(void) {
    if (!need("enum", have_cfg))
        return;
    // BCryptEnumContexts every way, then its table argument.
    args(P_CRYPT_LOCAL, 0, 0, 0);
    qtwo("enum-contexts", K_ENUMCTX, D_LIST);
    line("enum", "contexts-table", 0, 0);
    static const ULONG tables[] = {0, 2, 3, 4, 0x80000001, 0xFFFFFFFF};
    for (unsigned i = 0; i < N(tables); i++) {
        args(tables[i], 0, 0, 0);
        klist(numx(tables[i]), K_ENUMCTX);
    }
    nl();
    // Each context: its configuration, then every interface's functions,
    // each function's configuration and providers.
    ULONG cb = 0;
    void *p = 0;
    args(P_CRYPT_LOCAL, 0, 0, 0);
    G(qcall(K_ENUMCTX, &cb, &p));
    if (!ok() || !p)
        return;
    static WCHAR names[16][128];
    ULONG nctx = 0;
    const LIST_ *l = (const LIST_ *)p;
    for (ULONG i = 0; i < l->c && nctx < 16; i++)
        if (wlen(l->rg[i]) < 127)
            wput(names[nctx++], l->rg[i]);
    pFree(p);
    for (ULONG c = 0; c < nctx; c++) {
        args(P_CRYPT_LOCAL, names[c], 0, 0);
        line("enum", "ctx", names[c], 0);
        kcfgq("cfg", K_QCTXCFG);
        nl();
        for (unsigned i = 0; i < N(ifaces); i++) {
            args(P_CRYPT_LOCAL, names[c], ifaces[i], 0);
            line("enum", "ctx", names[c], numx(ifaces[i]));
            klist("functions", K_ENUMFN);
            nl();
            ULONG fcb = 0;
            void *fp = 0;
            G(qcall(K_ENUMFN, &fcb, &fp));
            if (!ok() || !fp)
                continue;
            const LIST_ *fl = (const LIST_ *)fp;
            for (ULONG j = 0; j < fl->c && j < 512; j++) {
                args(P_CRYPT_LOCAL, names[c], ifaces[i], fl->rg[j]);
                line("enum", "fn", names[c], numx(ifaces[i]));
                out("-");
                put_name(fl->rg[j], wlen(fl->rg[j]));
                kcfgq("cfg", K_QFNCFG);
                klist("providers", K_ENUMFNPROV);
                nl();
            }
            pFree(fp);
        }
    }
    // The two-pass details of each query kind on Default.
    args(P_CRYPT_LOCAL, L"Default", 0, 0);
    qtwo("enum-ctxcfg", K_QCTXCFG, D_CFG);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, 0);
    qtwo("enum-functions", K_ENUMFN, D_LIST);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256");
    qtwo("enum-fncfg", K_QFNCFG, D_CFG);
    qtwo("enum-fnprov", K_ENUMFNPROV, D_LIST);
    // Errors: names, tables, interfaces.
    line("enum", "errors", 0, 0);
    args(P_CRYPT_LOCAL, L"MinwineNoSuchContext", 0, 0);
    kcfgq("cfg-unknown", K_QCTXCFG);
    args(P_CRYPT_LOCAL, 0, 0, 0);
    kcfgq("cfg-null", K_QCTXCFG);
    args(P_CRYPT_LOCAL, L"", 0, 0);
    kcfgq("cfg-empty", K_QCTXCFG);
    args(P_CRYPT_LOCAL, L"default", 0, 0);
    kcfgq("cfg-lowercase", K_QCTXCFG);
    args(P_CRYPT_DOMAIN, L"Default", 0, 0);
    kcfgq("cfg-domain", K_QCTXCFG);
    args(P_CRYPT_LOCAL, L"MinwineNoSuchContext", IF_HASH, 0);
    klist("functions-unknown-ctx", K_ENUMFN);
    static const ULONG badif[] = {0, 9, 0x10000, 0x10005, 0xFFFFFFFF};
    for (unsigned i = 0; i < N(badif); i++) {
        args(P_CRYPT_LOCAL, L"Default", badif[i], 0);
        char k[32] = "functions-if-";
        const char *s = numx(badif[i]);
        unsigned n = 13;
        while (*s)
            k[n++] = *s++;
        k[n] = 0;
        klist(k, K_ENUMFN);
    }
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"MinwineNoSuchFn");
    kcfgq("fncfg-unknown-fn", K_QFNCFG);
    klist("fnprov-unknown-fn", K_ENUMFNPROV);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"sha256");
    kcfgq("fncfg-lowercase", K_QFNCFG);
    klist("fnprov-lowercase", K_ENUMFNPROV);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, 0);
    kcfgq("fncfg-null-fn", K_QFNCFG);
    klist("fnprov-null-fn", K_ENUMFNPROV);
    args(P_CRYPT_LOCAL, L"Default", IF_CIPHER, L"SHA256");
    klist("fnprov-wrong-if", K_ENUMFNPROV);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256");
    A.prop = L"MinwineNoSuchProperty";
    kbytesq("prop-unknown", K_QFNPROP);
    A.prop = 0;
    kbytesq("prop-null", K_QFNPROP);
    nl();
}

// ------------------------------------------------------------ resolve

static void fam_resolve(void) {
    if (!need("resolve", have_cfg))
        return;
    // Everything user mode, every way to size it.
    args(0, 0, 0, 0);
    A.mode = P_CRYPT_UM;
    A.flags = P_CRYPT_ALL_FUNCTIONS | P_CRYPT_ALL_PROVIDERS;
    qalloc("resolve-all-um", K_RESOLVE, D_REFS, 0);
    // One small resolution in full, every way to size it.
    args(0, 0, IF_HASH, L"SHA256");
    A.mode = P_CRYPT_UM;
    qtwo("resolve-sha256", K_RESOLVE, D_REFS);
    A.mode = P_CRYPT_KM;
    qalloc("resolve-sha256-km", K_RESOLVE, D_REFS, 1);
    A.mode = P_CRYPT_MM;
    qalloc("resolve-sha256-mm", K_RESOLVE, D_REFS, 1);
    // Modes, flags and arguments, one status and first answer each.
    static const struct {
        const char *k;
        const WCHAR *ctx;
        ULONG iface;
        const WCHAR *fn;
        const WCHAR *prov;
        ULONG mode;
        ULONG flags;
    } c[] = {
        {"mode-0", 0, IF_HASH, L"SHA256", 0, 0, 0},
        {"mode-any", 0, IF_HASH, L"SHA256", 0, P_CRYPT_ANY, 0},
        {"mode-5", 0, IF_HASH, L"SHA256", 0, 5, 0},
        {"flags-all-fn", 0, IF_HASH, L"SHA256", 0, P_CRYPT_UM, P_CRYPT_ALL_FUNCTIONS},
        {"flags-all-prov", 0, IF_HASH, L"SHA256", 0, P_CRYPT_UM, P_CRYPT_ALL_PROVIDERS},
        {"flags-4", 0, IF_HASH, L"SHA256", 0, P_CRYPT_UM, 4},
        {"flags-ffff", 0, IF_HASH, L"SHA256", 0, P_CRYPT_UM, 0xFFFF},
        {"ctx-empty", L"", IF_HASH, L"SHA256", 0, P_CRYPT_UM, 0},
        {"ctx-default", L"Default", IF_HASH, L"SHA256", 0, P_CRYPT_UM, 0},
        {"ctx-lowercase", L"default", IF_HASH, L"SHA256", 0, P_CRYPT_UM, 0},
        {"ctx-unknown", L"MinwineNoSuchContext", IF_HASH, L"SHA256", 0, P_CRYPT_UM, 0},
        {"if0-aes", 0, 0, L"AES", 0, P_CRYPT_UM, 0},
        {"if0-sha256", 0, 0, L"SHA256", 0, P_CRYPT_UM, 0},
        {"if0-rsa", 0, 0, L"RSA", 0, P_CRYPT_UM, P_CRYPT_ALL_PROVIDERS},
        {"if0-ecdh-p256", 0, 0, L"ECDH_P256", 0, P_CRYPT_UM, P_CRYPT_ALL_PROVIDERS},
        {"if0-rng", 0, 0, L"RNG", 0, P_CRYPT_UM, 0},
        {"if0-pbkdf2", 0, 0, L"PBKDF2", 0, P_CRYPT_UM, 0},
        {"if0-mlkem", 0, 0, L"ML-KEM", 0, P_CRYPT_UM, P_CRYPT_ALL_PROVIDERS},
        {"if0-null", 0, 0, 0, 0, P_CRYPT_UM, 0},
        {"if-kdf-all", 0, IF_KDF, 0, 0, P_CRYPT_UM, P_CRYPT_ALL_FUNCTIONS},
        {"if-kem-all", 0, IF_KEM, 0, 0, P_CRYPT_UM, P_CRYPT_ALL_FUNCTIONS},
        {"if-ksp-all", 0, 0x10001, 0, 0, P_CRYPT_UM, P_CRYPT_ALL_FUNCTIONS | P_CRYPT_ALL_PROVIDERS},
        {"if9", 0, 9, L"SHA256", 0, P_CRYPT_UM, 0},
        {"wrong-if", 0, IF_CIPHER, L"SHA256", 0, P_CRYPT_UM, 0},
        {"fn-lowercase", 0, IF_HASH, L"sha256", 0, P_CRYPT_UM, 0},
        {"fn-unknown", 0, IF_HASH, L"MinwineNoSuchFn", 0, P_CRYPT_UM, 0},
        {"fn-empty", 0, IF_HASH, L"", 0, P_CRYPT_UM, 0},
        {"prov-ms", 0, IF_HASH, L"SHA256", MS_PRIM, P_CRYPT_UM, 0},
        {"prov-ms-lowercase", 0, IF_HASH, L"SHA256", L"microsoft primitive provider", P_CRYPT_UM, 0},
        {"prov-unknown", 0, IF_HASH, L"SHA256", L"Minwine No Such Provider", P_CRYPT_UM, 0},
        {"prov-ksp", 0, IF_HASH, L"SHA256", L"Microsoft Software Key Storage Provider", P_CRYPT_UM, 0},
        {"all-hash", 0, IF_HASH, 0, 0, P_CRYPT_UM, P_CRYPT_ALL_FUNCTIONS},
    };
    for (unsigned i = 0; i < N(c); i++) {
        args(0, c[i].ctx, c[i].iface, c[i].fn);
        A.prov = c[i].prov;
        A.mode = c[i].mode;
        A.flags = c[i].flags;
        line("resolve", c[i].k, 0, 0);
        kresolve("r");
        nl();
    }
    // ppBuffer NULL on a resolution that finds nothing.
    args(0, 0, IF_HASH, L"MinwineNoSuchFn");
    ULONG cb = PAT_U32;
    G(qcall(K_RESOLVE, &cb, 0));
    line("resolve", "size-not-found", 0, 0);
    kst("st");
    kcb("cb", cb);
    nl();
}

// ------------------------------------------------------------ registered

static void fam_registered(void) {
    if (!need("registered", have_cfg))
        return;
    args(0, 0, 0, 0);
    qtwo("registered-list", K_ENUMREG, D_LIST);
    ULONG cb = 0;
    void *p = 0;
    G(qcall(K_ENUMREG, &cb, &p));
    if (!ok() || !p)
        return;
    static WCHAR provs[64][128];
    ULONG np = 0;
    const LIST_ *l = (const LIST_ *)p;
    for (ULONG i = 0; i < l->c && np < 64; i++)
        if (wlen(l->rg[i]) < 127)
            wput(provs[np++], l->rg[i]);
    pFree(p);
    // Each provider: each mode and interface's status and size, and the
    // user-mode registration of each interface it answers in full.
    static const ULONG modes[] = {P_CRYPT_ANY, P_CRYPT_UM, P_CRYPT_KM, P_CRYPT_MM};
    for (ULONG i = 0; i < np; i++) {
        for (unsigned m = 0; m < N(modes); m++) {
            line("registered", "prov", provs[i], numx(modes[m]));
            for (unsigned f = 0; f < N(ifaces); f++) {
                args(0, 0, ifaces[f], 0);
                A.prov = provs[i];
                A.mode = modes[m];
                ULONG c = PAT_U32;
                G(qcall(K_QREG, &c, 0));
                sp(numx(ifaces[f]));
                hex(stv());
                out(":");
                if (c == PAT_U32)
                    out("untouched");
                else
                    dec(c);
            }
            nl();
        }
        for (unsigned f = 0; f < N(ifaces); f++) {
            args(0, 0, ifaces[f], 0);
            A.prov = provs[i];
            A.mode = P_CRYPT_ANY;
            ULONG c = 0;
            void *q = 0;
            G(qcall(K_QREG, &c, &q));
            if (ok() && q) {
                char tag[48] = "registered-reg-";
                unsigned n = 15;
                const char *s = numx(ifaces[f]);
                while (*s)
                    tag[n++] = *s++;
                tag[n] = 0;
                line("registered", "reg", provs[i], numx(ifaces[f]));
                kd("cb", c);
                nl();
                decode(D_REG, tag, (const unsigned char *)q, c);
                pFree(q);
            }
        }
    }
    // The two-pass details on one registration.
    args(0, 0, IF_HASH, 0);
    A.prov = MS_PRIM;
    A.mode = P_CRYPT_UM;
    qtwo("registered-ms-hash", K_QREG, D_REG);
    A.mode = P_CRYPT_MM;
    qalloc("registered-ms-hash-mm", K_QREG, D_REG, 1);
    // Errors.
    line("registered", "errors", 0, 0);
    static const struct {
        const char *k;
        const WCHAR *prov;
        ULONG mode, iface;
    } e[] = {{"null", 0, P_CRYPT_UM, IF_HASH},
             {"empty", L"", P_CRYPT_UM, IF_HASH},
             {"unknown", L"Minwine No Such Provider", P_CRYPT_UM, IF_HASH},
             {"lowercase", L"microsoft primitive provider", P_CRYPT_UM, IF_HASH},
             {"mode-0", MS_PRIM, 0, IF_HASH},
             {"mode-5", MS_PRIM, 5, IF_HASH},
             {"if-0", MS_PRIM, P_CRYPT_UM, 0},
             {"if-9", MS_PRIM, P_CRYPT_UM, 9},
             {"if-ksp", MS_PRIM, P_CRYPT_UM, 0x10001}};
    for (unsigned i = 0; i < N(e); i++) {
        args(0, 0, e[i].iface, 0);
        A.prov = e[i].prov;
        A.mode = e[i].mode;
        ULONG c = PAT_U32;
        void *q = 0;
        G(qcall(K_QREG, &c, &q));
        kst(e[i].k);
        if (ok() && q)
            pFree(q);
    }
    nl();
}

// ------------------------------------------------------------ iface

// Each documented table's entry names (bcrypt_provider.h), after Version.
static const char *cipher_slots[] = {"OpenAlgorithmProvider", "GetProperty", "SetProperty", "CloseAlgorithmProvider",
                                     "GenerateKey", "Encrypt", "Decrypt", "ImportKey", "ExportKey", "DuplicateKey",
                                     "DestroyKey"};
static const char *hash_slots[] = {"OpenAlgorithmProvider", "GetProperty", "SetProperty", "CloseAlgorithmProvider",
                                   "CreateHash", "HashData", "FinishHash", "DuplicateHash", "DestroyHash",
                                   "CreateMultiHash", "ProcessMultiOperations"};
static const char *asym_slots[] = {"OpenAlgorithmProvider", "GetProperty", "SetProperty", "CloseAlgorithmProvider",
                                   "GenerateKeyPair", "FinalizeKeyPair", "Encrypt", "Decrypt", "ImportKeyPair",
                                   "ExportKey", "DestroyKey", "SignHash", "VerifySignature"};
static const char *secret_slots[] = {"OpenAlgorithmProvider", "GetProperty", "SetProperty", "CloseAlgorithmProvider",
                                     "SecretAgreement", "DeriveKey", "DestroySecret", "GenerateKeyPair",
                                     "FinalizeKeyPair", "ImportKeyPair", "ExportKey", "DestroyKey"};
static const char *sign_slots[] = {"OpenAlgorithmProvider", "GetProperty", "SetProperty", "CloseAlgorithmProvider",
                                   "GenerateKeyPair", "FinalizeKeyPair", "SignHash", "VerifySignature",
                                   "ImportKeyPair", "ExportKey", "DestroyKey"};
static const char *rng_slots[] = {"OpenAlgorithmProvider", "GetProperty", "SetProperty", "CloseAlgorithmProvider",
                                  "GenRandom"};
static const char *kdf_slots[] = {"OpenAlgorithmProvider", "GetProperty", "SetProperty", "CloseAlgorithmProvider",
                                  "GenerateKey", "DestroyKey", "KeyDerivation", "ExportKey", "ImportKey",
                                  "DuplicateKey"};

/// A table: " version=<major>.<minor>", then each documented slot as
/// " <name>=<module>[=<export>]" and four words past the end as " past<i>=".
static void ktable(void *t, const char **slots, unsigned n) {
    __try {
        const unsigned char *b = t;
        sp("version");
        dec(*(const USHORT *)b);
        out(".");
        dec(*(const USHORT *)(b + 2));
        kx("version-pad", *(const ULONG *)(b + 4));
        void *const *e = (void *const *)(b + 8);
        for (unsigned i = 0; i < n; i++) {
            sp(slots[i]);
            put_fnptr(e[i]);
        }
        for (unsigned i = 0; i < 4; i++) {
            char k[8] = "past0";
            k[4] = (char)('0' + i);
            sp(k);
            void *w = e[n + i];
            if (!w)
                out("0");
            else if (mapped((unsigned long long)w))
                put_module(w);
            else
                out("unmapped");
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        sp("table-exception");
        hex(GetExceptionCode());
    }
}

static void *first_table_[8];

/// One Get*Interface call (`rng` for GetRngInterface, which has no
/// algorithm): status, table, and the table's entries.
static void getif(const char *tag, int slot, getif_fn f, getrng_fn fr, const WCHAR *prov, const WCHAR *alg,
                  ULONG flags, const char **slots, unsigned n, int print_table) {
    void *t = PAT_PTR;
    if (fr)
        G(fr(prov, &t, flags));
    else
        G(f(prov, alg, &t, flags));
    line("iface", tag, 0, 0);
    if (!fr) {
        out("-");
        if (alg)
            put_name(alg, wlen(alg));
        else
            out("(null)");
    }
    kst("st");
    kptr("table", t);
    if (ok() && t && t != PAT_PTR) {
        if (!first_table_[slot])
            first_table_[slot] = t;
        ks("same-as-first", t == first_table_[slot] ? "yes" : "no");
        sp("module");
        put_module(t);
        if (print_table)
            ktable(t, slots, n);
    }
    nl();
}

static void fam_iface(void) {
    line("iface", "present", 0, 0);
    kyn("hash", pGetHash != 0);
    kyn("cipher", pGetCipher != 0);
    kyn("asym", pGetAsym != 0);
    kyn("secret", pGetSecret != 0);
    kyn("sign", pGetSign != 0);
    kyn("rng", pGetRng != 0);
    kyn("kdf", pGetKdf != 0);
    nl();
    if (pGetHash) {
        static const WCHAR *a[] = {L"SHA256", L"SHA1",     L"MD5",      L"SHA512",   L"SHA3-256", L"MD2",
                                   L"MD4",    L"AES-GMAC", L"AES-CMAC", L"CSHAKE128", L"KMAC128", L"SHAKE256"};
        for (unsigned i = 0; i < N(a); i++)
            getif("hash", 0, pGetHash, 0, MS_PRIM, a[i], 0, hash_slots, N(hash_slots), 1);
    }
    if (pGetCipher) {
        static const WCHAR *a[] = {L"AES", L"3DES", L"DES", L"RC4", L"RC2", L"XTS-AES", L"CHACHA20_POLY1305"};
        for (unsigned i = 0; i < N(a); i++)
            getif("cipher", 1, pGetCipher, 0, MS_PRIM, a[i], 0, cipher_slots, N(cipher_slots), 1);
    }
    if (pGetAsym) {
        static const WCHAR *a[] = {L"RSA", L"ML-KEM", L"Composite-ML-KEM", L"ECDH"};
        for (unsigned i = 0; i < N(a); i++)
            getif("asym", 2, pGetAsym, 0, MS_PRIM, a[i], 0, asym_slots, N(asym_slots), 1);
    }
    if (pGetSecret) {
        static const WCHAR *a[] = {L"ECDH", L"ECDH_P256", L"ECDH_P384", L"DH", L"ML-KEM"};
        for (unsigned i = 0; i < N(a); i++)
            getif("secret", 3, pGetSecret, 0, MS_PRIM, a[i], 0, secret_slots, N(secret_slots), 1);
    }
    if (pGetSign) {
        static const WCHAR *a[] = {L"RSA_SIGN", L"RSA", L"ECDSA", L"ECDSA_P256", L"DSA", L"ML-DSA",
                                   L"Composite-ML-DSA"};
        for (unsigned i = 0; i < N(a); i++)
            getif("sign", 4, pGetSign, 0, MS_PRIM, a[i], 0, sign_slots, N(sign_slots), 1);
    }
    if (pGetRng)
        getif("rng", 5, 0, pGetRng, MS_PRIM, 0, 0, rng_slots, N(rng_slots), 1);
    if (pGetKdf) {
        static const WCHAR *a[] = {L"SP800_108_CTR_HMAC", L"PBKDF2", L"HKDF", L"CAPI_KDF", L"SP800_56A_CONCAT"};
        for (unsigned i = 0; i < N(a); i++)
            getif("kdf", 6, pGetKdf, 0, MS_PRIM, a[i], 0, kdf_slots, N(kdf_slots), 1);
    }
    // Providers, algorithms, flags and output pointers.
    if (pGetHash) {
        getif("hash-prov-null", 0, pGetHash, 0, 0, L"SHA256", 0, 0, 0, 0);
        getif("hash-prov-empty", 0, pGetHash, 0, L"", L"SHA256", 0, 0, 0, 0);
        getif("hash-prov-lowercase", 0, pGetHash, 0, L"microsoft primitive provider", L"SHA256", 0, 0, 0, 0);
        getif("hash-prov-unknown", 0, pGetHash, 0, L"Minwine No Such Provider", L"SHA256", 0, 0, 0, 0);
        getif("hash-prov-ksp", 0, pGetHash, 0, L"Microsoft Software Key Storage Provider", L"SHA256", 0, 0, 0, 0);
        getif("hash-alg-null", 0, pGetHash, 0, MS_PRIM, 0, 0, 0, 0, 0);
        getif("hash-alg-unknown", 0, pGetHash, 0, MS_PRIM, L"MinwineNoSuchAlg", 0, 0, 0, 0);
        getif("hash-alg-lowercase", 0, pGetHash, 0, MS_PRIM, L"sha256", 0, 0, 0, 0);
        getif("hash-alg-cipher", 0, pGetHash, 0, MS_PRIM, L"AES", 0, 0, 0, 0);
        getif("hash-alg-rng", 0, pGetHash, 0, MS_PRIM, L"RNG", 0, 0, 0, 0);
        static const ULONG fl[] = {1, 2, 8, 0x10, 0x100, 0x80000000, 0xFFFFFFFF};
        for (unsigned i = 0; i < N(fl); i++) {
            char k[32] = "hash-flags-";
            const char *s = numx(fl[i]);
            unsigned n = 11;
            while (*s)
                k[n++] = *s++;
            k[n] = 0;
            getif(k, 0, pGetHash, 0, MS_PRIM, L"SHA256", fl[i], 0, 0, 0);
        }
        G(pGetHash(MS_PRIM, L"SHA256", 0, 0));
        line("iface", "hash-out-null", 0, 0);
        kst("st");
        nl();
    }
    if (pGetCipher)
        getif("cipher-alg-hash", 1, pGetCipher, 0, MS_PRIM, L"SHA256", 0, 0, 0, 0);
    if (pGetAsym)
        getif("asym-alg-ecdsa", 2, pGetAsym, 0, MS_PRIM, L"ECDSA_P256", 0, 0, 0, 0);
    if (pGetSign)
        getif("sign-alg-ecdh", 4, pGetSign, 0, MS_PRIM, L"ECDH_P256", 0, 0, 0, 0);
    if (pGetRng) {
        getif("rng-prov-null", 5, 0, pGetRng, 0, 0, 0, 0, 0, 0);
        getif("rng-prov-unknown", 5, 0, pGetRng, L"Minwine No Such Provider", 0, 0, 0, 0, 0);
        getif("rng-flags-1", 5, 0, pGetRng, MS_PRIM, 0, 1, 0, 0, 0);
        G(pGetRng(MS_PRIM, 0, 0));
        line("iface", "rng-out-null", 0, 0);
        kst("st");
        nl();
    }
}

// ------------------------------------------------------------ ifcall

typedef NTSTATUS(WINAPI *t_open_fn)(BH *, const WCHAR *, ULONG);

/// Calls through the hash and RNG tables, and their handles crossed with
/// bcrypt.dll's own exports.
static void fam_ifcall(void) {
    if (!need("ifcall", pGetHash && pGetRng && pOpen && pGet && pCreateHash))
        return;
    void *t = 0;
    G(pGetHash(MS_PRIM, L"SHA256", &t, 0));
    if (!ok() || !t)
        return;
    void *const *e = (void *const *)((unsigned char *)t + 8);
    t_open_fn topen = (t_open_fn)e[0];
    getp_fn tget = (getp_fn)e[1];
    close_fn tclose = (close_fn)e[3];
    chash_fn tcreate = (chash_fn)e[4];
    hdata_fn tdata = (hdata_fn)e[5];
    fhash_fn tfinish = (fhash_fn)e[6];
    destroy_fn tdestroy = (destroy_fn)e[8];
    BH h = PAT_PTR;
    line("ifcall", "hash", 0, 0);
    G(topen(&h, L"SHA256", 0));
    kst("open");
    kptr("handle", h);
    if (ok() && h && h != PAT_PTR) {
        ULONG obj = 0, cb = PAT_U32;
        G(tget(h, L"ObjectLength", (UCHAR *)&obj, 4, &cb, 0));
        kst("get");
        kcb("object-length", obj);
        ULONG hl = 0;
        G(pGet(h, L"HashDigestLength", (UCHAR *)&hl, 4, &cb, 0));
        kst("bcrypt-get");
        kcb("bcrypt-digest-length", hl);
        static unsigned char hobj[4096];
        BH hh = PAT_PTR;
        if (obj && obj <= sizeof hobj) {
            G(tcreate(h, &hh, hobj, obj, 0, 0, 0));
            kst("create");
            if (ok() && hh != PAT_PTR) {
                G(tdata(hh, (UCHAR *)"abc", 3, 0));
                kst("data");
                unsigned char d[32];
                G(tfinish(hh, d, 32, 0));
                kst("finish");
                if (ok())
                    khl("digest", d, 32);
                G(tdestroy(hh));
                kst("destroy");
            }
        }
        // bcrypt.dll's CreateHash on the table's handle.
        BH bh = PAT_PTR;
        G(pCreateHash(h, &bh, 0, 0, 0, 0, 0));
        kst("bcrypt-create");
        if (ok() && bh != PAT_PTR && pDestroyHash)
            pDestroyHash(bh);
        G(tclose(h, 0));
        kst("close");
    }
    // The table's GetProperty on bcrypt.dll's handle.
    BH b = 0;
    G(pOpen(&b, L"SHA256", 0, 0));
    if (ok() && b) {
        ULONG obj = 0, cb = PAT_U32;
        G(tget(b, L"ObjectLength", (UCHAR *)&obj, 4, &cb, 0));
        kst("table-get-on-bcrypt-handle");
        kcb("cb", cb);
        pClose(b, 0);
    }
    nl();
    // The RNG table.
    void *r = 0;
    G(pGetRng(MS_PRIM, &r, 0));
    line("ifcall", "rng", 0, 0);
    kst("get");
    if (ok() && r) {
        void *const *re = (void *const *)((unsigned char *)r + 8);
        t_open_fn ropen = (t_open_fn)re[0];
        close_fn rclose = (close_fn)re[3];
        rand_fn rgen = (rand_fn)re[4];
        BH rh = PAT_PTR;
        G(ropen(&rh, L"RNG", 0));
        kst("open");
        unsigned char buf[32];
        fill(buf, sizeof buf, 0);
        if (ok() && rh != PAT_PTR) {
            G(rgen(rh, buf, 32, 0));
            kst("gen");
            kyn("nonzero", changed_count(buf, 32, 0) != 0);
            G(rclose(rh, 0));
            kst("close");
        }
        fill(buf, sizeof buf, 0);
        G(rgen(0, buf, 32, 0));
        kst("gen-null-handle");
        fill(buf, sizeof buf, 0);
        G(rgen(0, buf, 32, 2));  // BCRYPT_USE_SYSTEM_PREFERRED_RNG
        kst("gen-null-system");
        kyn("nonzero", changed_count(buf, 32, 0) != 0);
    }
    nl();
}

// ------------------------------------------------------------ ctx

static void fam_ctx(void) {
    if (!need("ctx", have_cfg))
        return;
    save_default_flags();
    sweep("ctx");
    line("ctx", "create", 0, 0);
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    kst("first");
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    kst("again");
    G(pCreateCtx(P_CRYPT_LOCAL, L"MINWINEPROBE39", 0));
    kst("other-case");
    nl();
    args(P_CRYPT_LOCAL, 0, 0, 0);
    line("ctx", "listed", 0, 0);
    klist("contexts", K_ENUMCTX);
    nl();
    args(P_CRYPT_LOCAL, CTX, 0, 0);
    qtwo("ctx-cfg", K_QCTXCFG, D_CFG);
    line("ctx", "empty", 0, 0);
    for (unsigned i = 0; i < N(ifaces); i++) {
        args(P_CRYPT_LOCAL, CTX, ifaces[i], 0);
        klist(numx(ifaces[i]), K_ENUMFN);
    }
    nl();
    regtree("ctx-new", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    // ConfigureContext and what each flag value leaves.
    static const struct {
        const char *k;
        ULONG flags, reserved;
    } c[] = {{"exclusive", P_CRYPT_EXCLUSIVE, 0}, {"override", P_CRYPT_OVERRIDE, 0}, {"both", 0x10001, 0},
             {"flag2", 2, 0},                    {"all", 0xFFFFFFFF, 0},         {"reserved", 0, 7},
             {"zero", 0, 0}};
    for (unsigned i = 0; i < N(c); i++) {
        CFG_ cfg = {c[i].flags, c[i].reserved};
        line("ctx", "configure", 0, c[i].k);
        G(pCfgCtx(P_CRYPT_LOCAL, CTX, &cfg));
        kst("st");
        args(P_CRYPT_LOCAL, CTX, 0, 0);
        kcfgq("then", K_QCTXCFG);
        nl();
    }
    CFG_ ex = {P_CRYPT_EXCLUSIVE, 0};
    line("ctx", "configure-errors", 0, 0);
    G(pCfgCtx(P_CRYPT_LOCAL, CTX, 0));
    kst("null-config");
    G(pCfgCtx(P_CRYPT_LOCAL, L"MinwineNoSuchContext", &ex));
    kst("unknown");
    G(pCfgCtx(P_CRYPT_DOMAIN, CTX, &ex));
    kst("domain");
    G(pCfgCtx(0, CTX, &ex));
    kst("table-0");
    G(pCfgCtx(P_CRYPT_LOCAL, 0, &ex));
    kst("null-name");
    // Added for r2 (D635 item 2): a NULL name configures Default; put it back.
    args(P_CRYPT_LOCAL, L"Default", 0, 0);
    kcfgq("default-then", K_QCTXCFG);
    restore_default_flags();
    kcfgq("default-restored", K_QCTXCFG);
    nl();
    G(pCfgCtx(P_CRYPT_LOCAL, CTX, &ex));
    regtree("ctx-exclusive", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    // Creation with a configuration, then the arguments.
    line("ctx", "create-config", 0, 0);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    CFG_ ov = {P_CRYPT_OVERRIDE | P_CRYPT_EXCLUSIVE, 0};
    G(pCreateCtx(P_CRYPT_LOCAL, CTX2, &ov));
    kst("st");
    args(P_CRYPT_LOCAL, CTX2, 0, 0);
    kcfgq("then", K_QCTXCFG);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    kst("delete");
    CFG_ bad = {0xFFFFFFFF, 0xFFFFFFFF};
    G(pCreateCtx(P_CRYPT_LOCAL, CTX2, &bad));
    kst("all-flags");
    args(P_CRYPT_LOCAL, CTX2, 0, 0);
    kcfgq("then", K_QCTXCFG);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    kst("delete2");
    nl();
    line("ctx", "create-errors", 0, 0);
    G(pCreateCtx(P_CRYPT_DOMAIN, CTX2, 0));
    kst("domain");
    if (ok())
        pDeleteCtx(P_CRYPT_DOMAIN, CTX2);
    G(pCreateCtx(0, CTX2, 0));
    kst("table-0");
    if (ok())
        pDeleteCtx(0, CTX2);
    G(pCreateCtx(3, CTX2, 0));
    kst("table-3");
    if (ok())
        pDeleteCtx(3, CTX2);
    G(pCreateCtx(P_CRYPT_LOCAL, 0, 0));
    kst("null-name");
    G(pCreateCtx(P_CRYPT_LOCAL, L"", 0));
    kst("empty-name");
    if (ok())
        pDeleteCtx(P_CRYPT_LOCAL, L"");
    G(pCreateCtx(P_CRYPT_LOCAL, L"MinwineProbe39\\sub", 0));
    kst("backslash");
    if (ok())
        pDeleteCtx(P_CRYPT_LOCAL, L"MinwineProbe39\\sub");
    static WCHAR longname[400];
    WCHAR *e = wput(longname, CTX2);
    for (unsigned i = 0; i < 300; i++)
        *e++ = 'x';
    *e = 0;
    G(pCreateCtx(P_CRYPT_LOCAL, longname, 0));
    kst("long-name");
    if (ok()) {
        G(pDeleteCtx(P_CRYPT_LOCAL, longname));
        kst("long-delete");
    }
    G(pCreateCtx(P_CRYPT_LOCAL, L"Default", 0));
    kst("default");
    nl();
    // Deletion.
    line("ctx", "delete", 0, 0);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    kst("first");
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    kst("again");
    args(P_CRYPT_LOCAL, CTX, 0, 0);
    kcfgq("query-after", K_QCTXCFG);
    G(pDeleteCtx(P_CRYPT_LOCAL, 0));
    kst("null-name");
    G(pDeleteCtx(P_CRYPT_DOMAIN, CTX));
    kst("domain");
    // Deleting a context that still has functions.
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    kst("add");
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    kst("with-function");
    args(P_CRYPT_LOCAL, CTX, 0, 0);
    kcfgq("query-after2", K_QCTXCFG);
    nl();
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    line("ctx", "digest", 0, 0);
    kyn("cfg-restored", regtree("x", CFG_ROOT, -1, 0) == cfg_digest0);
    nl();
}

// ------------------------------------------------------------ fn

static void fn_order(const char *k) {
    args(P_CRYPT_LOCAL, CTX, IF_HASH, 0);
    klist(k, K_ENUMFN);
}

static void fam_fn(void) {
    if (!need("fn", have_cfg))
        return;
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    line("fn", "create-ctx", 0, 0);
    kst("st");
    nl();
    // Order: bottom, top, a position, the same name again.
    line("fn", "add", 0, 0);
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    kst("sha256-bottom");
    fn_order("then");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA384", P_CRYPT_PRIORITY_TOP));
    kst("sha384-top");
    fn_order("then");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"MD5", 1));
    kst("md5-at-1");
    fn_order("then");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA1", 100));
    kst("sha1-at-100");
    fn_order("then");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_TOP));
    kst("sha256-again-top");
    fn_order("then");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"sha256", P_CRYPT_PRIORITY_BOTTOM));
    kst("lowercase-bottom");
    fn_order("then");
    nl();
    regtree("fn-added", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    line("fn", "add-other", 0, 0);
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"MinwineNoSuchAlg", P_CRYPT_PRIORITY_BOTTOM));
    kst("unknown-alg");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_CIPHER, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    kst("hash-name-in-cipher");
    for (unsigned i = 0; i < N(ifaces); i++) {
        if (ifaces[i] == IF_HASH)
            continue;
        G(pAddFn(P_CRYPT_LOCAL, CTX, ifaces[i], L"MinwineProbeFn", P_CRYPT_PRIORITY_BOTTOM));
        kst(numx(ifaces[i]));
    }
    G(pAddFn(P_CRYPT_LOCAL, CTX, 0, L"MinwineProbeFn", P_CRYPT_PRIORITY_BOTTOM));
    kst("if-0");
    G(pAddFn(P_CRYPT_LOCAL, CTX, 9, L"MinwineProbeFn", P_CRYPT_PRIORITY_BOTTOM));
    kst("if-9");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, 0, P_CRYPT_PRIORITY_BOTTOM));
    kst("null-fn");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"", P_CRYPT_PRIORITY_BOTTOM));
    kst("empty-fn");
    G(pAddFn(P_CRYPT_LOCAL, L"MinwineNoSuchContext", IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    kst("unknown-ctx");
    G(pAddFn(P_CRYPT_DOMAIN, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    kst("domain");
    nl();
    line("fn", "interfaces", 0, 0);
    for (unsigned i = 0; i < N(ifaces); i++) {
        args(P_CRYPT_LOCAL, CTX, ifaces[i], 0);
        klist(numx(ifaces[i]), K_ENUMFN);
    }
    nl();
    args(P_CRYPT_LOCAL, CTX, IF_HASH, 0);
    qtwo("fn-enum", K_ENUMFN, D_LIST);
    // Function configuration.
    static const struct {
        const char *k;
        ULONG flags, reserved;
    } c[] = {{"exclusive", P_CRYPT_EXCLUSIVE, 0}, {"override", P_CRYPT_OVERRIDE, 0}, {"flag2", 2, 0},
             {"all", 0xFFFFFFFF, 0},             {"reserved", 0, 7},             {"zero", 0, 0}};
    for (unsigned i = 0; i < N(c); i++) {
        CFG_ cfg = {c[i].flags, c[i].reserved};
        line("fn", "configure", 0, c[i].k);
        G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", &cfg));
        kst("st");
        args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
        kcfgq("then", K_QFNCFG);
        nl();
    }
    CFG_ ex = {P_CRYPT_EXCLUSIVE, 0};
    line("fn", "configure-errors", 0, 0);
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", 0));
    kst("null-config");
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512", &ex));
    kst("fn-not-in-ctx");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512");
    kcfgq("then", K_QFNCFG);
    fn_order("list-then");
    G(pCfgFn(P_CRYPT_LOCAL, L"MinwineNoSuchContext", IF_HASH, L"SHA256", &ex));
    kst("unknown-ctx");
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_CIPHER, L"SHA256", &ex));
    kst("wrong-if");
    nl();
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", &ex));
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    qtwo("fn-cfg", K_QFNCFG, D_CFG);
    regtree("fn-configured", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    // Properties.
    static const unsigned char v4[4] = {1, 2, 3, 4};
    static const unsigned char v9[9] = {9, 8, 7, 6, 5, 4, 3, 2, 1};
    line("fn", "property-set", 0, 0);
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 4, (UCHAR *)v4));
    kst("four");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineStr", wbytes(L"text"), (UCHAR *)L"text"));
    kst("string");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineEmpty", 0, (UCHAR *)v4));
    kst("zero-length");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineNullValue", 4, 0));
    kst("null-value");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineNullZero", 0, 0));
    kst("null-zero");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", 0, 4, (UCHAR *)v4));
    kst("null-name");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"", 4, (UCHAR *)v4));
    kst("empty-name");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512", L"MinwineProp", 4, (UCHAR *)v4));
    kst("fn-not-in-ctx");
    G(pSetFnProp(P_CRYPT_LOCAL, L"MinwineNoSuchContext", IF_HASH, L"SHA256", L"MinwineProp", 4, (UCHAR *)v4));
    kst("unknown-ctx");
    nl();
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    A.prop = L"MinwineProp";
    qtwo("fn-prop", K_QFNPROP, D_BYTES);
    line("fn", "property-get", 0, 0);
    static const WCHAR *pn[] = {L"MinwineStr", L"MinwineEmpty", L"MinwineNullValue", L"MinwineNullZero",
                                L"minwineprop", L"MinwineNoSuchProperty"};
    for (unsigned i = 0; i < N(pn); i++) {
        args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
        A.prop = pn[i];
        ULONG cb = 0;
        void *p = 0;
        G(qcall(K_QFNPROP, &cb, &p));
        sp("p");
        put_name(pn[i], wlen(pn[i]));
        out(":");
        hex(stv());
        out(":");
        dec(cb);
        if (ok() && p) {
            out(":");
            put_hexfull(p, cb);
            pFree(p);
        }
    }
    nl();
    // Replace with another size, then the registry's form of it all.
    line("fn", "property-replace", 0, 0);
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 9, (UCHAR *)v9));
    kst("nine");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    A.prop = L"MinwineProp";
    kbytesq("then", K_QFNPROP);
    nl();
    regtree("fn-properties", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    // Removing a property: a NULL value of length 0 on an existing one.
    line("fn", "property-remove", 0, 0);
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 0, 0));
    kst("null-zero-existing");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    A.prop = L"MinwineProp";
    kbytesq("then", K_QFNPROP);
    nl();
    // Function providers in this context.
    line("fn", "providers", 0, 0);
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    klist("before", K_ENUMFNPROV);
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM, P_CRYPT_PRIORITY_TOP));
    kst("add-ms");
    klist("then", K_ENUMFNPROV);
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"Minwine No Such Provider", P_CRYPT_PRIORITY_TOP));
    kst("add-unregistered");
    klist("then", K_ENUMFNPROV);
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM, P_CRYPT_PRIORITY_TOP));
    kst("add-ms-again-top");
    klist("then", K_ENUMFNPROV);
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512", MS_PRIM, P_CRYPT_PRIORITY_TOP));
    kst("add-fn-not-in-ctx");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512");
    klist("sha512-then", K_ENUMFNPROV);
    fn_order("list-then");
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", 0, P_CRYPT_PRIORITY_TOP));
    kst("add-null-prov");
    G(pAddFnProv(P_CRYPT_LOCAL, L"MinwineNoSuchContext", IF_HASH, L"SHA256", MS_PRIM, P_CRYPT_PRIORITY_TOP));
    kst("add-unknown-ctx");
    nl();
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    qtwo("fn-prov", K_ENUMFNPROV, D_LIST);
    regtree("fn-providers", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    // Resolution in this context.
    line("fn", "resolve", 0, 0);
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("sha256");
    args(0, CTX, IF_HASH, L"SHA384");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("sha384-no-providers");
    args(0, CTX, IF_HASH, L"SHA512");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("sha512-not-in-ctx");
    args(0, CTX, IF_CIPHER, L"AES");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("aes-if-not-in-ctx");
    args(0, CTX, IF_HASH, 0);
    A.flags = P_CRYPT_ALL_FUNCTIONS | P_CRYPT_ALL_PROVIDERS;
    kresolve("all-hash");
    CFG_ ctxex = {P_CRYPT_EXCLUSIVE, 0};
    G(pCfgCtx(P_CRYPT_LOCAL, CTX, &ctxex));
    kst("ctx-exclusive");
    args(0, CTX, IF_HASH, L"SHA512");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("excl-sha512");
    args(0, CTX, IF_CIPHER, L"AES");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("excl-aes");
    CFG_ zero_ = {0, 0};
    G(pCfgCtx(P_CRYPT_LOCAL, CTX, &zero_));
    nl();
    // Removal.
    line("fn", "remove", 0, 0);
    G(pRmFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM));
    kst("prov-ms");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    klist("then", K_ENUMFNPROV);
    G(pRmFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM));
    kst("prov-ms-again");
    G(pRmFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"Minwine No Such Provider"));
    kst("prov-unregistered");
    G(pRmFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"Minwine Never Added"));
    kst("prov-never-added");
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"MD5"));
    kst("md5");
    fn_order("then");
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"MD5"));
    kst("md5-again");
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"sha1"));
    kst("sha1-lowercase");
    fn_order("then");
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_CIPHER, L"SHA256"));
    kst("wrong-if");
    G(pRmFn(P_CRYPT_LOCAL, L"MinwineNoSuchContext", IF_HASH, L"SHA256"));
    kst("unknown-ctx");
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, 0));
    kst("null-fn");
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256"));
    kst("sha256-with-props");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    A.prop = L"MinwineStr";
    kbytesq("prop-after", K_QFNPROP);
    fn_order("then");
    nl();
    regtree("fn-removed", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    line("fn", "digest", 0, 0);
    kst("delete");
    kyn("cfg-restored", regtree("x", CFG_ROOT, -1, 0) == cfg_digest0);
    nl();
}

// ------------------------------------------------------------ provider

static void fam_provider(void) {
    if (!need("provider", have_cfg))
        return;
    G(pUnregProv(PROV));
    line("provider", "register", 0, 0);
    G(pRegProv(PROV, 0, &prov_reg_));
    kst("first");
    G(pRegProv(PROV, 0, &prov_reg_));
    kst("again");
    G(pRegProv(PROV, P_CRYPT_OVERWRITE, &prov_reg_));
    kst("overwrite");
    G(pRegProv(PROV, 2, &prov_reg_));
    kst("flags-2");
    G(pRegProv(PROV2, 0, 0));
    kst("null-reg");
    if (ok())
        pUnregProv(PROV2);
    G(pRegProv(0, 0, &prov_reg_));
    kst("null-name");
    G(pRegProv(L"", 0, &prov_reg_));
    kst("empty-name");
    if (ok())
        pUnregProv(L"");
    PROVREG_ none = {0, 0, 0, 0};
    G(pRegProv(PROV2, 0, &none));
    kst("no-images");
    if (ok()) {
        args(0, 0, IF_HASH, 0);
        A.prov = PROV2;
        A.mode = P_CRYPT_ANY;
        qalloc("provider-no-images", K_QREG, D_REG, 1);
        G(pUnregProv(PROV2));
        kst("no-images-unregister");
    }
    nl();
    regtree("provider-registered", PROV_ROOT L"\\" PROV, 0, 1);
    args(0, 0, 0, 0);
    line("provider", "listed", 0, 0);
    klist("providers", K_ENUMREG);
    nl();
    for (unsigned i = 0; i < 3; i++) {
        static const ULONG ifs[] = {IF_HASH, IF_CIPHER, IF_RNG};
        args(0, 0, ifs[i], 0);
        A.prov = PROV;
        A.mode = P_CRYPT_ANY;
        qalloc(i == 0 ? "provider-reg-hash" : i == 1 ? "provider-reg-cipher" : "provider-reg-rng", K_QREG, D_REG,
               i == 0);
    }
    args(0, 0, IF_HASH, 0);
    A.prov = L"MinwineProbeAlias";
    A.mode = P_CRYPT_ANY;
    qalloc("provider-reg-by-alias", K_QREG, D_REG, 0);
    // Resolution: registered only, then in a context.
    line("provider", "resolve", 0, 0);
    args(0, 0, IF_HASH, PFN);
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("registered-only");
    args(0, 0, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("sha256-default");
    args(0, 0, IF_HASH, L"SHA256");
    A.prov = PROV;
    kresolve("sha256-prov");
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, PFN, P_CRYPT_PRIORITY_BOTTOM));
    kst("add-fn");
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, PFN, PROV, P_CRYPT_PRIORITY_TOP));
    kst("add-fn-prov");
    args(0, CTX, IF_HASH, PFN);
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("in-ctx");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", PROV, P_CRYPT_PRIORITY_TOP));
    kst("add-sha256-prov");
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM, P_CRYPT_PRIORITY_BOTTOM));
    kst("add-sha256-ms");
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("ctx-sha256");
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = 0;
    kresolve("ctx-sha256-first");
    args(0, CTX, IF_HASH, L"SHA256");
    A.prov = MS_PRIM;
    kresolve("ctx-sha256-ms");
    nl();
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    qalloc("provider-resolve-ctx", K_RESOLVE, D_REFS, 1);
    // Opening through the absent image: the controlled unsupported outcome.
    line("provider", "open", 0, 0);
    if (pOpen) {
        kopen("pfn-null", PFN, 0);
        kopen("pfn-prov", PFN, PROV);
        kopen("sha256-prov", L"SHA256", PROV);
        kopen("sha256-alias", L"SHA256", L"MinwineProbeAlias");
        kenump("enum-pfn", PFN);
        kenump("enum-sha256", L"SHA256");
    }
    nl();
    // Unregistering while a context still names the provider.
    line("provider", "unregister", 0, 0);
    G(pUnregProv(PROV));
    kst("first");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    klist("ctx-providers-after", K_ENUMFNPROV);
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("ctx-sha256-after");
    G(pUnregProv(PROV));
    kst("again");
    G(pUnregProv(0));
    kst("null");
    G(pUnregProv(L"Minwine No Such Provider"));
    kst("unknown");
    G(pUnregProv(L"MinwineProbeAlias"));
    kst("alias");
    args(0, 0, IF_HASH, 0);
    A.prov = PROV;
    A.mode = P_CRYPT_ANY;
    kstq("query-after", K_QREG);
    nl();
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    line("provider", "digest", 0, 0);
    kyn("cfg-restored", regtree("x", CFG_ROOT, -1, 0) == cfg_digest0);
    kyn("prov-restored", regtree("x", PROV_ROOT, -1, 0) == prov_digest0);
    nl();
}

// ------------------------------------------------------------ child

static void fam_child(void) {
    if (!need("child", have_cfg))
        return;
    // A state the child reads: a context with two functions, a property
    // and a function provider, and a registered provider.
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    G(pUnregProv(PROV));
    line("child", "setup", 0, 0);
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    kst("ctx");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    kst("fn");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA384", P_CRYPT_PRIORITY_TOP));
    kst("fn2");
    static const unsigned char v4[4] = {1, 2, 3, 4};
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 4, (UCHAR *)v4));
    kst("prop");
    G(pRegProv(PROV, 0, &prov_reg_));
    kst("prov");
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", PROV, P_CRYPT_PRIORITY_TOP));
    kst("fn-prov");
    nl();
    run_child("child", "view", 0);
    // Changes made while the child runs are not tested; the second view
    // follows a removal.
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA384"));
    line("child", "after-remove", 0, 0);
    kst("st");
    nl();
    run_child("child", "view", 0);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    G(pUnregProv(PROV));
    line("child", "digest", 0, 0);
    kyn("cfg-restored", regtree("x", CFG_ROOT, -1, 0) == cfg_digest0);
    kyn("prov-restored", regtree("x", PROV_ROOT, -1, 0) == prov_digest0);
    nl();
}

/// The child's view ("--child view").
static void child_view(void) {
    line("child", "view", 0, 0);
    args(P_CRYPT_LOCAL, 0, 0, 0);
    klist("contexts", K_ENUMCTX);
    args(P_CRYPT_LOCAL, CTX, IF_HASH, 0);
    klist("functions", K_ENUMFN);
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    A.prop = L"MinwineProp";
    ULONG cb = 0;
    void *p = 0;
    G(qcall(K_QFNPROP, &cb, &p));
    kst("prop");
    if (ok() && p) {
        out(":");
        put_hexfull(p, cb);
        pFree(p);
    }
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    klist("fn-providers", K_ENUMFNPROV);
    args(0, 0, 0, 0);
    klist("registered", K_ENUMREG);
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("resolve");
    nl();
}

// ------------------------------------------------------------ notify

static void kevent(const char *k, HANDLE h) {
    sp(k);
    if (!h || h == PAT_PTR) {
        out(h ? "untouched" : "null");
        return;
    }
    static unsigned char ob[1024];
    ULONG got = 0;
    if (pNtQueryObject && pNtQueryObject(h, 2, ob, sizeof ob, &got) == 0) {  // ObjectTypeInformation
        UNICODE_STRING *u = (UNICODE_STRING *)ob;
        put_name(u->Buffer, u->Length / 2);
    } else {
        out("type?");
    }
    if (pNtQueryObject && pNtQueryObject(h, 0, ob, 56, &got) == 0) {  // ObjectBasicInformation
        out(":access=");
        hex(*(ULONG *)(ob + 4));
        out(":attributes=");
        hex(*(ULONG *)ob);
    }
    ULONG ev[2] = {PAT_U32, PAT_U32};
    if (pNtQueryEvent && pNtQueryEvent(h, 0, ev, sizeof ev, &got) == 0) {  // EventBasicInformation
        out(":event-type=");
        dec(ev[0]);
        out(":state=");
        dec(ev[1]);
    }
    DWORD f = 0;
    if (GetHandleInformation(h, &f)) {
        out(":flags=");
        hex(f);
    } else {
        out(":handle-info-err=");
        dec(GetLastError());
    }
}

/// " k=<wait result>" of a wait of `ms` on `h`.
static void kwait(const char *k, HANDLE h, DWORD ms) {
    DWORD w = WAIT_FAILED;
    __try {
        w = WaitForSingleObject(h, ms);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        w = 0xEEEE;
    }
    sp(k);
    if (w == WAIT_OBJECT_0)
        out("signaled");
    else if (w == WAIT_TIMEOUT)
        out("timeout");
    else {
        out("err:");
        dec(w == WAIT_FAILED ? (long long)GetLastError() : (long long)w);
    }
}

static void fam_notify(void) {
    if (!need("notify", have_cfg && have_notify))
        return;
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX3));
    G(pUnregProv(PROV2));
    DWORD hc0 = 0, hc1 = 0, hc2 = 0, hc3 = 0;
    hc0 = handle_count();
    HANDLE e1 = PAT_PTR, e2 = PAT_PTR;
    line("notify", "register", 0, 0);
    G(pRegNotify(&e1));
    kst("first");
    int have1 = ok() && e1 && e1 != PAT_PTR;
    kevent("event", e1);
    G(pRegNotify(&e2));
    kst("second");
    int have2 = ok() && e2 && e2 != PAT_PTR;
    kevent("event2", e2);
    ks("distinct", e1 != e2 ? "yes" : "no");
    G(pRegNotify(0));
    kst("null");
    hc1 = handle_count();
    kd("handles-added", (long long)hc1 - (long long)hc0);
    nl();
    if (!have1 || !have2) {
        if (have1)
            pUnregNotify(e1);
        if (have2)
            pUnregNotify(e2);
        return;
    }
    line("notify", "initial", 0, 0);
    kwait("e1", e1, 0);
    nl();
    // (a) a change through BCryptCreateContext.
    line("notify", "create-context", 0, 0);
    G(pCreateCtx(P_CRYPT_LOCAL, CTX2, 0));
    kst("st");
    kwait("e1", e1, 3000);
    kwait("e2", e2, 0);
    kwait("e1-again", e1, 0);
    kevent("e1-now", e1);
    nl();
    ResetEvent(e1);
    ResetEvent(e2);
    // (b) a direct write of a value below that context's key.
    line("notify", "registry-write", 0, 0);
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, CFG_ROOT L"\\Local\\" CTX2, 0, KEY_SET_VALUE, &k);
    kd("open", r);
    if (r == 0) {
        DWORD v = 1;
        kd("set", RegSetValueExW(k, L"MinwineProbeValue", 0, REG_DWORD, (const BYTE *)&v, 4));
        kwait("e1", e1, 3000);
        ResetEvent(e1);
        kd("delete", RegDeleteValueW(k, L"MinwineProbeValue"));
        kwait("e1-delete", e1, 3000);
        RegCloseKey(k);
    }
    nl();
    ResetEvent(e1);
    ResetEvent(e2);
    // (c) provider registration.
    line("notify", "register-provider", 0, 0);
    G(pRegProv(PROV2, 0, &prov_reg_));
    kst("st");
    kwait("e1", e1, 3000);
    ResetEvent(e1);
    G(pUnregProv(PROV2));
    kst("unregister");
    kwait("e1-unregister", e1, 3000);
    nl();
    ResetEvent(e1);
    ResetEvent(e2);
    // (d) a change by another process.
    run_child("notify", "change", 0);
    line("notify", "child-change", 0, 0);
    kwait("e1", e1, 3000);
    nl();
    ResetEvent(e1);
    ResetEvent(e2);
    // (e) a write outside the Cryptography tree.
    line("notify", "unrelated-write", 0, 0);
    HKEY u = 0;
    r = RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\MinwineProbe39", 0, 0, 0, KEY_ALL_ACCESS, 0, &u, 0);
    kd("create", r);
    if (r == 0) {
        DWORD v = 1;
        RegSetValueExW(u, L"MinwineProbeValue", 0, REG_DWORD, (const BYTE *)&v, 4);
        kwait("e1", e1, 1000);
        RegCloseKey(u);
        kd("delete", RegDeleteKeyExW(HKEY_CURRENT_USER, L"Software\\MinwineProbe39", 0, 0));
    }
    nl();
    ResetEvent(e1);
    ResetEvent(e2);
    // (f) a change through ConfigureContext and a function property.
    line("notify", "configure", 0, 0);
    CFG_ ex = {P_CRYPT_EXCLUSIVE, 0};
    G(pCfgCtx(P_CRYPT_LOCAL, CTX2, &ex));
    kst("st");
    kwait("e1", e1, 3000);
    nl();
    ResetEvent(e1);
    ResetEvent(e2);
    // Unregistration: the handle afterwards, then a change.
    line("notify", "unregister", 0, 0);
    G(pUnregNotify(e1));
    kst("first");
    hc2 = handle_count();
    kd("handles-removed", (long long)hc1 - (long long)hc2);
    kevent("e1-after", e1);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    kst("change");
    kwait("e2", e2, 3000);
    kwait("e1", e1, 0);
    G(pUnregNotify(e1));
    kst("again");
    G(pUnregNotify(0));
    kst("null");
    HANDLE mine = CreateEventW(0, TRUE, FALSE, 0);
    G(pUnregNotify(mine));
    kst("own-event");
    kevent("own-after", mine);
    CloseHandle(mine);
    G(pUnregNotify(e2));
    kst("second");
    hc3 = handle_count();
    kd("handles-end", (long long)hc3 - (long long)hc0);
    nl();
    line("notify", "close", 0, 0);
    kd("close-e1", CloseHandle(e1) ? 0 : (long long)GetLastError());
    kd("close-e2", CloseHandle(e2) ? 0 : (long long)GetLastError());
    nl();
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    line("notify", "digest", 0, 0);
    kyn("cfg-restored", regtree("x", CFG_ROOT, -1, 0) == cfg_digest0);
    kyn("prov-restored", regtree("x", PROV_ROOT, -1, 0) == prov_digest0);
    nl();
}

/// "--child change": a context made and deleted.
static void child_change(void) {
    line("child", "change", 0, 0);
    G(pCreateCtx(P_CRYPT_LOCAL, CTX3, 0));
    kst("create");
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX3));
    kst("delete");
    nl();
}

// ------------------------------------------------------------ priv

/// Every configuration export once, as the current (possibly
/// impersonated) caller sees it.
static void priv_calls(const char *fam, const char *who) {
    static const unsigned char v4[4] = {1, 2, 3, 4};
    CFG_ ex = {P_CRYPT_EXCLUSIVE, 0};
    line(fam, who, 0, "read");
    args(P_CRYPT_LOCAL, 0, 0, 0);
    kstq("enum-contexts", K_ENUMCTX);
    args(P_CRYPT_LOCAL, L"Default", 0, 0);
    kcfgq("ctx-cfg", K_QCTXCFG);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, 0);
    kstq("functions", K_ENUMFN);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256");
    kcfgq("fn-cfg", K_QFNCFG);
    kstq("fn-providers", K_ENUMFNPROV);
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    A.prop = L"MinwineProp";
    kbytesq("fn-prop", K_QFNPROP);
    args(0, 0, IF_HASH, L"SHA256");
    kresolve("resolve");
    args(0, 0, 0, 0);
    kstq("registered", K_ENUMREG);
    args(0, 0, IF_HASH, 0);
    A.prov = MS_PRIM;
    A.mode = P_CRYPT_UM;
    kstq("query-reg", K_QREG);
    HANDLE ev = PAT_PTR;
    if (have_notify) {
        G(pRegNotify(&ev));
        kst("notify");
        if (ok() && ev && ev != PAT_PTR)
            pUnregNotify(ev);
    } else {
        ks("notify", "missing");
    }
    if (pOpen)
        kopen("open-sha256", L"SHA256", 0);
    nl();
    line(fam, who, 0, "write");
    G(pCreateCtx(P_CRYPT_LOCAL, CTX2, 0));
    kst("create");
    G(pCfgCtx(P_CRYPT_LOCAL, CTX, &ex));
    kst("configure");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512", P_CRYPT_PRIORITY_BOTTOM));
    kst("add-fn");
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", &ex));
    kst("configure-fn");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp2", 4, (UCHAR *)v4));
    kst("set-prop");
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM, P_CRYPT_PRIORITY_BOTTOM));
    kst("add-fn-prov");
    G(pRmFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", PROV));
    kst("remove-fn-prov");
    G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA384"));
    kst("remove-fn");
    G(pRegProv(PROV2, 0, &prov_reg_));
    kst("register");
    G(pUnregProv(PROV));
    kst("unregister");
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    kst("delete");
    HKEY k = 0;
    LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, CFG_ROOT L"\\Local", 0, KEY_SET_VALUE | KEY_CREATE_SUB_KEY, &k);
    kd("reg-open-write", r);
    if (r == 0)
        RegCloseKey(k);
    r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, CFG_ROOT L"\\Local", 0, KEY_READ, &k);
    kd("reg-open-read", r);
    if (r == 0)
        RegCloseKey(k);
    nl();
}

/// The state the restricted caller acts on: CTX with SHA256 and SHA384,
/// a property and PROV as SHA256's provider, PROV registered.
static void priv_setup(const char *fam) {
    static const unsigned char v4[4] = {1, 2, 3, 4};
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    G(pUnregProv(PROV));
    G(pUnregProv(PROV2));
    line(fam, "setup", 0, 0);
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    kst("ctx");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA384", P_CRYPT_PRIORITY_BOTTOM));
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 4, (UCHAR *)v4));
    G(pRegProv(PROV, 0, &prov_reg_));
    kst("prov");
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", PROV, P_CRYPT_PRIORITY_TOP));
    kst("fn-prov");
    nl();
}

static void priv_undo(const char *fam) {
    line(fam, "undo", 0, 0);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    kst("ctx");
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX2));
    kst("ctx2");
    G(pUnregProv(PROV));
    kst("prov");
    G(pUnregProv(PROV2));
    kst("prov2");
    nl();
}

static void fam_priv(void) {
    if (!need("priv", have_cfg))
        return;
    // The elevated caller first, for comparison.
    priv_setup("priv");
    line("priv", "elevated", 0, "token");
    HANDLE pt = 0;
    if (pOpenTok && pOpenTok(GetCurrentProcess(), TOKEN_QUERY, &pt)) {
        ktoken(pt);
        CloseHandle(pt);
    }
    nl();
    priv_calls("priv", "elevated");
    priv_undo("priv");
    HANDLE r = restricted_token("priv");
    if (!r)
        return;
    // The same calls impersonating the restricted token.
    priv_setup("priv");
    HANDLE it = 0;
    line("priv", "impersonate", 0, 0);
    if (pDupTok && pDupTok(r, TOKEN_IMPERSONATE | TOKEN_QUERY, 0, 2, 2, &it)) {  // SecurityImpersonation, TokenImpersonation
        BOOL s = pSetThreadTok ? pSetThreadTok(0, it) : FALSE;
        kd("set", s ? 0 : (long long)GetLastError());
        if (s) {
            HANDLE tt = 0;
            if (pOpenThreadTok && pOpenThreadTok(GetCurrentThread(), TOKEN_QUERY, TRUE, &tt)) {
                ktoken(tt);
                CloseHandle(tt);
            }
            nl();
            priv_calls("priv", "restricted");
            pSetThreadTok(0, 0);
            line("priv", "reverted", 0, 0);
        }
        CloseHandle(it);
    } else {
        kd("dup-err", GetLastError());
    }
    nl();
    priv_undo("priv");
    // A process with the restricted token as its primary token.
    priv_setup("priv");
    run_child("priv", "token", r);
    priv_undo("priv");
    CloseHandle(r);
    line("priv", "digest", 0, 0);
    kyn("cfg-restored", regtree("x", CFG_ROOT, -1, 0) == cfg_digest0);
    kyn("prov-restored", regtree("x", PROV_ROOT, -1, 0) == prov_digest0);
    nl();
}

/// "--child token": the restricted process's token and calls.
static void child_token(void) {
    line("child", "token", 0, 0);
    HANDLE t = 0;
    if (pOpenTok && pOpenTok(GetCurrentProcess(), TOKEN_QUERY, &t)) {
        ktoken(t);
        CloseHandle(t);
    } else {
        kd("open-err", GetLastError());
    }
    nl();
    priv_calls("child", "token");
}

/// "--child open": what a fresh process opens for SHA256.
static void child_open(void) {
    line("child", "open", 0, 0);
    kopen("sha256", L"SHA256", 0);
    kopen("sha256-ms", L"SHA256", MS_PRIM);
    kopen("sha256-prov", L"SHA256", PROV);
    kenump("enum-sha256", L"SHA256");
    args(0, 0, IF_HASH, L"SHA256");
    kresolve("resolve");
    nl();
}

// ------------------------------------------------------------ concurrent

static volatile LONG stop_;
static ULONG cst_[2][4];  // status counts: success, not found, other, exception
static ULONG cseen_[3];   // enumerations seeing 0, 1 or 2 of the names

static void ccount(int t) {
    if (ge)
        cst_[t][3]++;
    else if (gs == 0)
        cst_[t][0]++;
    else if ((ULONG)gs == 0xC0000225u)
        cst_[t][1]++;
    else
        cst_[t][2]++;
}

static DWORD WINAPI conc_writer(void *a) {
    for (int i = 0; i < 300 && !stop_; i++) {
        G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512", P_CRYPT_PRIORITY_TOP));
        ccount(0);
        G(pRmFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA512"));
        ccount(0);
    }
    return 0;
}

static DWORD WINAPI conc_reader(void *a) {
    for (int i = 0; i < 600 && !stop_; i++) {
        ULONG cb = 0;
        void *p = 0;
        NTSTATUS s = (NTSTATUS)0xEEEEEEEE;
        __try {
            s = pEnumFn(P_CRYPT_LOCAL, CTX, IF_HASH, &cb, &p);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            cst_[1][3]++;
            continue;
        }
        if (s == 0 && p) {
            cst_[1][0]++;
            const LIST_ *l = (const LIST_ *)p;
            ULONG n = 0;
            for (ULONG j = 0; j < l->c; j++)
                n += weq(l->rg[j], L"SHA512") || weq(l->rg[j], L"SHA256");
            cseen_[n < 3 ? n : 2]++;
            pFree(p);
        } else if ((ULONG)s == 0xC0000225u) {
            cst_[1][1]++;
        } else {
            cst_[1][2]++;
        }
    }
    return 0;
}

static void fam_concurrent(void) {
    if (!need("concurrent", have_cfg))
        return;
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    stop_ = 0;
    HANDLE w = CreateThread(0, 0, conc_writer, 0, 0, 0);
    HANDLE r = CreateThread(0, 0, conc_reader, 0, 0, 0);
    HANDLE hs[2] = {w, r};
    DWORD res = WaitForMultipleObjects(2, hs, TRUE, 40000);
    stop_ = 1;
    if (res == WAIT_TIMEOUT)
        WaitForMultipleObjects(2, hs, TRUE, 5000);
    CloseHandle(w);
    CloseHandle(r);
    line("concurrent", "result", 0, 0);
    ks("finished", res == WAIT_TIMEOUT ? "no" : "yes");
    kd("writer-ok", cst_[0][0]);
    kd("writer-not-found", cst_[0][1]);
    kd("writer-other", cst_[0][2]);
    kd("writer-exc", cst_[0][3]);
    kd("reader-ok", cst_[1][0]);
    kd("reader-not-found", cst_[1][1]);
    kd("reader-other", cst_[1][2]);
    kd("reader-exc", cst_[1][3]);
    kd("saw-1", cseen_[1]);
    kd("saw-2", cseen_[2]);
    kd("saw-0", cseen_[0]);
    fn_order("final");
    nl();
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
}

// ------------------------------------------------------------ props

static const WCHAR *key_props[] = {
    L"AlgorithmName",     L"KeyLength",           L"KeyStrength",       L"BlockLength",       L"SignatureLength",
    L"PaddingSchemes",    L"ECCCurveName",        L"ECCParameters",     L"DHParameters",      L"DSAParameters",
    L"ParameterSetName",  L"KEMSharedSecretLength", L"KEMCiphertextLength", L"PublicKeyLength", L"PrimitiveType",
    L"ObjectLength",      L"KeyObjectLength",     L"KeyLengths",        L"HashDigestLength",  L"ChainingMode",
    L"IV",                L"MessageBlockLength",  L"IsIfxTpmWeakKey",   L"SecretAgreementParam", L"ParameterSetNameList",
    L"ECCCurveNameList",  L"ProviderHandle",      L"MultiObjectLength", L"EffectiveKeyLength", L"HashBlockLength",
    L"AuthTagLength"};

static unsigned char pbuf_[8192];

/// Every property's answer on `h`: " <name>=<value>|st:<status>".
static void allprops(BH h) {
    for (unsigned i = 0; i < N(key_props); i++) {
        ULONG cb = PAT_U32;
        fill(pbuf_, sizeof pbuf_, 0);
        G(pGet(h, key_props[i], pbuf_, sizeof pbuf_ - 2, &cb, 0));
        out(" ");
        put_name(key_props[i], wlen(key_props[i]));
        out("=");
        if (!ok()) {
            out("st:");
            hex(stv());
            continue;
        }
        if (cb == PAT_U32) {
            out("untouched");
        } else if (weq(key_props[i], L"ProviderHandle")) {
            out("cb:");
            dec(cb);
        } else if (cb == 4) {
            dec(*(ULONG *)pbuf_);
        } else if (cb >= 4 && cb % 2 == 0 && cb <= 512 && pbuf_[cb - 1] == 0 && pbuf_[cb - 2] == 0 &&
                   pbuf_[1] == 0 && pbuf_[0] >= 0x20 && pbuf_[0] < 0x7f) {
            out("str:");
            put_name((const WCHAR *)pbuf_, cb / 2);
        } else {
            out("len:");
            dec(cb);
            out(":");
            put_hexfull(pbuf_, cb <= 512 ? cb : 512);
        }
        ULONG q = PAT_U32;
        G(pGet(h, key_props[i], 0, 0, &q, 0));
        out(":q=");
        if (!ok()) {
            out("st:");
            hex(stv());
        } else {
            dec(q);
        }
    }
}

static void fam_props(void) {
    if (!need("props", pOpen && pGet && pSet && pGenKP && pFin && pDestroyKey))
        return;
    static const struct {
        const char *k;
        const WCHAR *alg, *set;
    } c[] = {{"cmldsa-44", L"Composite-ML-DSA", L"44-ECDSA-P256-SHA256"},
             {"cmldsa-87", L"Composite-ML-DSA", L"87-ECDSA-P384-SHA512"},
             {"cmlkem-768-x25519", L"Composite-ML-KEM", L"768-X25519"},
             {"cmlkem-1024-p384", L"Composite-ML-KEM", L"1024-P384"}};
    for (unsigned a = 0; a < 2; a++) {
        const WCHAR *alg = a ? L"Composite-ML-KEM" : L"Composite-ML-DSA";
        BH h = 0;
        G(pOpen(&h, alg, 0, 0));
        int opened = ok() && h;
        line("props", "alg", alg, 0);
        kst("open");
        if (opened)
            allprops(h);
        nl();
        if (opened) {
            // A pending key's answers, then the finalized key's.
            BH k = PAT_PTR;
            G(pGenKP(h, &k, 0, 0));
            line("props", "pending", alg, 0);
            kst("gen");
            if (ok() && k != PAT_PTR)
                allprops(k);
            nl();
            if (k != PAT_PTR && k)
                pDestroyKey(k);
            pClose(h, 0);
        }
    }
    for (unsigned i = 0; i < N(c); i++) {
        BH h = 0, k = PAT_PTR;
        G(pOpen(&h, c[i].alg, 0, 0));
        if (!ok() || !h)
            continue;
        G(pGenKP(h, &k, 0, 0));
        line("props", "key", 0, c[i].k);
        kst("gen");
        if (ok() && k != PAT_PTR) {
            G(pSet(k, L"ParameterSetName", (UCHAR *)c[i].set, wbytes(c[i].set), 0));
            kst("pset");
            G(pFin(k, 0));
            kst("fin");
            if (ok())
                allprops(k);
        }
        nl();
        if (k != PAT_PTR && k) {
            // Setting each settable name after finalizing.
            line("props", "set", 0, c[i].k);
            static const WCHAR *sn[] = {L"ParameterSetName", L"KeyLength", L"ChainingMode", L"ECCCurveName"};
            for (unsigned j = 0; j < N(sn); j++) {
                ULONG v = 256;
                G(pSet(k, sn[j], j == 0 ? (UCHAR *)c[i].set : (UCHAR *)&v, j == 0 ? wbytes(c[i].set) : 4, 0));
                out(" ");
                put_name(sn[j], wlen(sn[j]));
                out("=");
                hex(stv());
            }
            nl();
            pDestroyKey(k);
        }
        pClose(h, 0);
    }
}

// ------------------------------------------------------------ r2

// Added for r2 (D635 item 12), before any code depends on them: property
// size queries, the *pcbBuffer of failing queries, the 0xC000003E
// resolution taken apart, BCryptConfigureContextFunction with NULL, and
// opening through a provider whose image exists but has no tables or is
// given as a full path.

static void r2_props(void) {
    static const unsigned char v[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
    static const ULONG lens[] = {1, 2, 3, 4, 5, 8, 9, 10, 16};
    line("r2", "prop-sizes", 0, 0);
    for (unsigned i = 0; i < N(lens); i++) {
        G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineLen", lens[i], (UCHAR *)v));
        out(" ");
        dec(lens[i]);
        out(":set=");
        hex(stv());
        args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
        A.prop = L"MinwineLen";
        ULONG cb = PAT_U32;
        G(qcall(K_QFNPROP, &cb, 0));
        out(":size=");
        hex(stv());
        out("/");
        if (cb == PAT_U32)
            out("untouched");
        else
            dec(cb);
        ULONG cb2 = 0;
        void *p = 0;
        G(qcall(K_QFNPROP, &cb2, &p));
        out(":alloc=");
        hex(stv());
        out("/");
        dec(cb2);
        if (ok() && p) {
            out("/heap=");
            SIZE_T hs = HeapSize(GetProcessHeap(), 0, p);
            dec((long long)hs);
            pFree(p);
        }
        // The caller's buffer of exactly the value's length.
        gprep();
        ULONG cb3 = lens[i];
        void *q = GOUT;
        G(qcall(K_QFNPROP, &cb3, &q));
        out(":own=");
        hex(stv());
        out("/");
        dec(cb3);
    }
    nl();
}

/// Each query kind failing, with the provider allocating and as a size
/// query: " k=<status>/<cb>|untouched" twice.
static void r2_fail(const char *k, int kind) {
    ULONG cb = PAT_U32;
    void *p = 0;
    G(qcall(kind, &cb, &p));
    sp(k);
    hex(stv());
    out("/");
    if (cb == PAT_U32)
        out("untouched");
    else
        dec(cb);
    if (ok() && p)
        pFree(p);
    ULONG c2 = PAT_U32;
    G(qcall(kind, &c2, 0));
    out(":size=");
    hex(stv());
    out("/");
    if (c2 == PAT_U32)
        out("untouched");
    else
        dec(c2);
}

static void r2_failures(void) {
    line("r2", "fail-cb", 0, 0);
    args(0x77, 0, 0, 0);
    r2_fail("contexts-bad-table", K_ENUMCTX);
    args(P_CRYPT_LOCAL, L"MinwineNoSuchContext", 0, 0);
    r2_fail("ctxcfg-unknown", K_QCTXCFG);
    args(P_CRYPT_LOCAL, L"MinwineNoSuchContext", IF_HASH, 0);
    r2_fail("functions-unknown", K_ENUMFN);
    args(P_CRYPT_LOCAL, L"Default", 9, 0);
    r2_fail("functions-if9", K_ENUMFN);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"MinwineNoSuchFn");
    r2_fail("fncfg-unknown", K_QFNCFG);
    r2_fail("fnprov-unknown", K_ENUMFNPROV);
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256");
    A.prop = L"MinwineNoSuchProperty";
    r2_fail("prop-unknown", K_QFNPROP);
    args(0, 0, IF_HASH, L"MinwineNoSuchFn");
    r2_fail("resolve-unknown", K_RESOLVE);
    args(0, 0, IF_HASH, L"SHA256");
    A.mode = 7;
    r2_fail("resolve-mode7", K_RESOLVE);
    args(0, 0, IF_HASH, 0);
    A.prov = L"Minwine No Such Provider";
    A.mode = P_CRYPT_UM;
    r2_fail("reg-unknown", K_QREG);
    nl();
}

/// The resolution of SHA256 in CTX, one change at a time.
static void r2_resolve_step(const char *k) {
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve(k);
}

static void r2_dataerror(void) {
    static const unsigned char v4[4] = {1, 2, 3, 4};
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    line("r2", "resolve-steps", 0, 0);
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    r2_resolve_step("listed");
    G(pAddFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM, P_CRYPT_PRIORITY_TOP));
    r2_resolve_step("with-provider");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 4, (UCHAR *)v4));
    r2_resolve_step("with-prop4");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineStr", wbytes(L"text"), (UCHAR *)L"text"));
    r2_resolve_step("with-prop10");
    CFG_ ex = {P_CRYPT_EXCLUSIVE, 0};
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", &ex));
    r2_resolve_step("fn-exclusive");
    G(pCfgCtx(P_CRYPT_LOCAL, CTX, &ex));
    r2_resolve_step("ctx-exclusive");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 0, 0));
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineStr", 0, 0));
    r2_resolve_step("props-removed");
    G(pRmFnProv(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", MS_PRIM));
    r2_resolve_step("provider-removed");
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"sha256", P_CRYPT_PRIORITY_BOTTOM));
    r2_resolve_step("listed-lowercase");
    G(pSetFnProp(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", L"MinwineProp", 4, (UCHAR *)v4));
    r2_resolve_step("lowercase-prop");
    nl();
    // A resolution that answers properties: the whole block.
    args(0, CTX, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    qalloc("r2-resolve-props", K_RESOLVE, D_REFS, 1);
    // Default's AES with its KeyLength property: the whole block.
    args(0, 0, IF_CIPHER, L"AES");
    qalloc("r2-resolve-aes", K_RESOLVE, D_REFS, 1);
    // BCryptConfigureContextFunction with NULL on an exclusive function.
    line("r2", "configure-fn-null", 0, 0);
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", &ex));
    kst("exclusive");
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", 0));
    kst("null");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256");
    kcfgq("then", K_QFNCFG);
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA224", 0));
    kst("null-absent-fn");
    args(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA224");
    kcfgq("then-absent", K_QFNCFG);
    nl();
    regtree("r2-ctx", CFG_ROOT L"\\Local\\" CTX, 0, 1);
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
}

static WCHAR sysimg_[MAX_PATH + 32];

static void r2_open(void) {
    if (!pOpen)
        return;
    // The image exists but exports no table (version.dll), by bare name
    // and as a full path; a full path that does not exist.
    UINT n = GetSystemDirectoryW(sysimg_, MAX_PATH);
    wput(sysimg_ + n, L"\\version.dll");
    static WCHAR *fns[] = {(WCHAR *)L"SHA256"};
    static IFREG_ ifh = {IF_HASH, P_CRYPT_LOCAL, 1, fns};
    static IFREG_ *ifs[] = {&ifh};
    static IMGREG_ um_bare = {(WCHAR *)L"version.dll", 1, ifs};
    static IMGREG_ um_full = {0, 1, ifs};
    static IMGREG_ um_absent_full = {0, 1, ifs};
    static WCHAR absent_full[MAX_PATH + 32];
    wput(wput(absent_full, sysimg_), L".absent");
    um_full.pszImage = sysimg_;
    um_absent_full.pszImage = absent_full;
    static const struct {
        const char *k;
        IMGREG_ *um;
    } c[] = {{"bare-no-tables", &um_bare}, {"full-no-tables", &um_full}, {"full-absent", &um_absent_full}};
    for (unsigned i = 0; i < N(c); i++) {
        PROVREG_ reg = {0, 0, c[i].um, 0};
        G(pUnregProv(PROV2));
        G(pRegProv(PROV2, 0, &reg));
        line("r2", "open", 0, c[i].k);
        kst("register");
        if (!ok()) {
            nl();
            continue;
        }
        kopen("named", L"SHA256", PROV2);
        // First in Default for SHA256, opened with no name, then out again.
        G(pAddFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV2, P_CRYPT_PRIORITY_TOP));
        kst("add-top");
        kopen("unnamed", L"SHA256", 0);
        G(pRmFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV2));
        kst("remove");
        G(pUnregProv(PROV2));
        kst("unregister");
        nl();
    }
}

static void fam_r2(void) {
    if (!need("r2", have_cfg))
        return;
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, 0));
    G(pAddFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", P_CRYPT_PRIORITY_BOTTOM));
    // A property needs the function's key, which configuring creates and
    // listing does not (r1 `child-setup prop=0xc0000225` on a listed
    // function, `fn-property-set four=0x0` on a configured one).
    CFG_ zero = {0, 0};
    G(pCfgFn(P_CRYPT_LOCAL, CTX, IF_HASH, L"SHA256", &zero));
    r2_props();
    G(pDeleteCtx(P_CRYPT_LOCAL, CTX));
    r2_failures();
    r2_dataerror();
    r2_open();
    line("r2", "digest", 0, 0);
    kyn("cfg-restored", regtree("x", CFG_ROOT, -1, 0) == cfg_digest0);
    kyn("prov-restored", regtree("x", PROV_ROOT, -1, 0) == prov_digest0);
    nl();
}

// ------------------------------------------------------------ precedence

static void fam_precedence(void) {
    if (!need("precedence", have_cfg))
        return;
    // The Default context's SHA256 providers, PROV put first and taken out
    // again at once, with a fresh process's opening between.
    G(pUnregProv(PROV));
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256");
    line("precedence", "before", 0, 0);
    klist("providers", K_ENUMFNPROV);
    unsigned long long d0 = subtree(CFG_ROOT, L"Local\\Default");
    nl();
    G(pRegProv(PROV, 0, &prov_reg_));
    line("precedence", "add", 0, 0);
    kst("register");
    int reg_ok = ok();
    G(pAddFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV, P_CRYPT_PRIORITY_TOP));
    kst("add-top");
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256");
    klist("providers", K_ENUMFNPROV);
    args(0, 0, IF_HASH, L"SHA256");
    kresolve("resolve-first");
    if (pOpen) {
        kopen("open-null", L"SHA256", 0);
        kopen("open-ms", L"SHA256", MS_PRIM);
        kopen("open-prov", L"SHA256", PROV);
        kenump("enum", L"SHA256");
    }
    nl();
    run_child("precedence", "open", 0);
    line("precedence", "remove", 0, 0);
    G(pRmFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV));
    kst("remove");
    args(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256");
    klist("providers", K_ENUMFNPROV);
    if (reg_ok) {
        G(pUnregProv(PROV));
        kst("unregister");
    }
    kyn("default-restored", subtree(CFG_ROOT, L"Local\\Default") == d0);
    if (pOpen)
        kopen("open-after", L"SHA256", 0);
    nl();
    // Bottom: added after Microsoft's, then removed.
    G(pRegProv(PROV, 0, &prov_reg_));
    line("precedence", "bottom", 0, 0);
    G(pAddFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV, P_CRYPT_PRIORITY_BOTTOM));
    kst("add");
    args(0, 0, IF_HASH, L"SHA256");
    A.flags = P_CRYPT_ALL_PROVIDERS;
    kresolve("resolve");
    G(pRmFnProv(P_CRYPT_LOCAL, L"Default", IF_HASH, L"SHA256", PROV));
    kst("remove");
    G(pUnregProv(PROV));
    kst("unregister");
    kyn("default-restored", subtree(CFG_ROOT, L"Local\\Default") == d0);
    nl();
}

// ------------------------------------------------------------ cleanup

static void fam_cleanup(void) {
    if (!need("cleanup", have_cfg))
        return;
    sweep("cleanup");
    line("cleanup", "digest", 0, 0);
    unsigned long long c = regtree("x", CFG_ROOT, -1, 0), p = regtree("x", PROV_ROOT, -1, 0);
    kyn("cfg-restored", c == cfg_digest0);
    kyn("prov-restored", p == prov_digest0);
    ks("restored", c == cfg_digest0 && p == prov_digest0 ? "yes" : "no");
    nl();
    if (c != cfg_digest0)
        regtree("cleanup-cfg", CFG_ROOT, -1, 1);
    if (p != prov_digest0)
        regtree("cleanup-prov", PROV_ROOT, -1, 1);
}

// ------------------------------------------------------------ audit

static volatile LONG acount_[32];
#define STUB(n)                                                                                                        \
    static ULONG_PTR WINAPI astub##n(void) {                                                                           \
        InterlockedIncrement(&acount_[n]);                                                                             \
        return 0;                                                                                                      \
    }
STUB(0)
STUB(1)
STUB(2)
STUB(3)
STUB(4)
STUB(5)
STUB(6)
STUB(7)
STUB(8)
STUB(9)
STUB(10)
STUB(11)
STUB(12)
STUB(13)
STUB(14)
STUB(15)
STUB(16)
STUB(17)
STUB(18)
STUB(19)
STUB(20)
STUB(21)
STUB(22)
STUB(23)
STUB(24)
STUB(25)
STUB(26)
STUB(27)
STUB(28)
STUB(29)
STUB(30)
STUB(31)
static void *atable_[32] = {astub0,  astub1,  astub2,  astub3,  astub4,  astub5,  astub6,  astub7,
                            astub8,  astub9,  astub10, astub11, astub12, astub13, astub14, astub15,
                            astub16, astub17, astub18, astub19, astub20, astub21, astub22, astub23,
                            astub24, astub25, astub26, astub27, astub28, astub29, astub30, astub31};

/// A few operations of each kind, each status, then the stubs called.
static void audit_ops(const char *k) {
    line("audit", "ops", 0, k);
    for (int i = 0; i < 32; i++)
        acount_[i] = 0;
    BH h = 0;
    G(pOpen(&h, L"AES", 0, 0));
    kst("open-aes");
    if (ok() && h) {
        BH key = 0;
        static unsigned char secret[16];
        G(pGenKey(h, &key, 0, 0, secret, 16, 0));
        kst("gen-key");
        if (ok() && key) {
            G(pDestroyKey(key));
            kst("destroy-key");
        }
        G(pClose(h, 0));
        kst("close");
    }
    h = 0;
    G(pOpen(&h, L"RSA", 0, 0));
    kst("open-rsa");
    if (ok() && h) {
        BH key = 0;
        G(pGenKP(h, &key, 512, 0));
        kst("gen-pair");
        if (ok() && key) {
            G(pFin(key, 0));
            kst("fin");
            G(pDestroyKey(key));
            kst("destroy-pair");
        }
        pClose(h, 0);
    }
    unsigned char b[16];
    G(pRand(0, b, 16, 2));
    kst("random");
    h = 0;
    G(pOpen(&h, L"SHA256", 0, 0));
    kst("open-sha256");
    if (ok() && h)
        pClose(h, 0);
    sp("stubs");
    int any = 0;
    for (int i = 0; i < 32; i++) {
        if (acount_[i]) {
            if (any)
                out(",");
            dec(i);
            out(":");
            dec(acount_[i]);
            any = 1;
        }
    }
    if (!any)
        out("-");
    nl();
}

static void fam_audit(void) {
    if (!need("audit", pAudit && pOpen && pGenKey && pGenKP && pFin && pRand && pDestroyKey))
        return;
    line("audit", "set", 0, 0);
    G(pAudit(0, 0, 0, 0));
    kst("null");
    nl();
    audit_ops("before");
    line("audit", "set", 0, "table");
    G(pAudit(atable_, 0, 0, 0));
    kst("st");
    nl();
    audit_ops("with-table");
    line("audit", "set", 0, "null-again");
    G(pAudit(0, 0, 0, 0));
    kst("st");
    nl();
    audit_ops("after-null");
}

// ------------------------------------------------------------ hazard

static void fam_hazard(void) {
    if (!need("hazard", have_cfg))
        return;
    void *p = 0;
    ULONG cb = 0;
    line("hazard", "pointers", 0, 0);
    G(pEnumCtx(P_CRYPT_LOCAL, (ULONG *)0x1000, &p));
    kst("enum-pcb");
    G(pEnumCtx(P_CRYPT_LOCAL, &cb, (void **)0x1000));
    kst("enum-pp");
    G(pQCtxCfg(P_CRYPT_LOCAL, (const WCHAR *)0x1000, &cb, &p));
    kst("query-name");
    G(pResolve((const WCHAR *)0x1000, IF_HASH, L"SHA256", 0, P_CRYPT_UM, 0, &cb, &p));
    kst("resolve-ctx");
    if (ok() && p)
        pFree(p);
    p = 0;
    G(pQReg((const WCHAR *)0x1000, P_CRYPT_UM, IF_HASH, &cb, &p));
    kst("query-reg-name");
    G(pCreateCtx(P_CRYPT_LOCAL, (const WCHAR *)0x1000, 0));
    kst("create-name");
    G(pCreateCtx(P_CRYPT_LOCAL, CTX, (CFG_ *)0x1000));
    kst("create-config");
    pDeleteCtx(P_CRYPT_LOCAL, CTX);
    G(pRegProv(PROV, 0, (PROVREG_ *)0x1000));
    kst("register-reg");
    pUnregProv(PROV);
    if (have_notify) {
        G(pRegNotify((HANDLE *)0x1000));
        kst("notify-out");
        G(pUnregNotify((HANDLE)(ULONG_PTR)0x123456));
        kst("unnotify-garbage");
    }
    if (pGetHash) {
        G(pGetHash(MS_PRIM, L"SHA256", (void **)0x1000, 0));
        kst("gethash-out");
        G(pGetHash((const WCHAR *)0x1000, L"SHA256", &p, 0));
        kst("gethash-prov");
    }
    nl();
    sweep("hazard");
}

// ------------------------------------------------------------ entry

static void child_entry(int at) {
    const WCHAR *cl = GetCommandLineW();
    while (cl[at] == ' ')
        at++;
    char mode[16];
    unsigned n = 0;
    while (cl[at] && cl[at] != ' ' && n < sizeof mode - 1)
        mode[n++] = (char)cl[at++];
    mode[n] = 0;
    quiet_ = 1;
    load_all();
    if (!have_cfg) {
        obs_s("child", "skipped", mode);
    } else if (same(mode, "view")) {
        child_view();
    } else if (same(mode, "change")) {
        child_change();
    } else if (same(mode, "token")) {
        child_token();
    } else if (same(mode, "open")) {
        child_open();
    } else {
        obs_s("child", "unknown-mode", mode);
    }
    ExitProcess(0);
}

void entry(void) {
    int at = arg_at("--child");
    if (at)
        child_entry(at);
    out("m9 bcrypt config probe: start\n");
    load_all();
    static const struct {
        const char *name;
        void (*fn)(void);
    } fams[] = {{"exports", fam_exports},       {"token", fam_token},     {"registry", fam_registry},
                {"enum", fam_enum},             {"resolve", fam_resolve}, {"registered", fam_registered},
                {"iface", fam_iface},           {"ifcall", fam_ifcall},   {"ctx", fam_ctx},
                {"fn", fam_fn},                 {"provider", fam_provider}, {"child", fam_child},
                {"notify", fam_notify},         {"priv", fam_priv},       {"concurrent", fam_concurrent},
                {"props", fam_props},           {"r2", fam_r2},           {"precedence", fam_precedence}, {"cleanup", fam_cleanup},
                {"audit", fam_audit},           {"hazard", fam_hazard}};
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
    out("m9 bcrypt config probe: done\n");
    ExitProcess(0);
}
