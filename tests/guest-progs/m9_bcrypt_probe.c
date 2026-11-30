// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 35 (D573 item 1; not run yet): an observation-only probe of
// bcrypt.dll's provider and object model and of the \Device\CNG entropy
// device on native Windows, for the points D569 to D572 mark "to check
// (probe, <family>)": the algorithm list per operation mask and its buffer
// layout, providers, opening (names, case, providers, flags), every
// property on every algorithm handle (size query, exact and short buffers,
// values), settable properties, pseudo-handles, object types and caller
// object buffers, which heap the objects come from, BCryptGenRandom's
// flags and sizes, the FIPS answer and its registry key, BCryptFreeBuffer,
// \Device\CNG's open rules, IOCTLs and information, and what other
// handles answer to its IOCTL. No verdict and no golden: every line is
// "observe <family>-<key> <values...>" and the program exits 0.
//
// Line conventions (as m9_xaudio2_probe's):
// - NTSTATUSes, flags and control codes print in hex ("st=0x..."), an
//   exception as "exc:<code>"; counts, sizes and table values in decimal.
// - Pointers and handles never print. An out-pointer is filled with a
//   pattern before the call and prints as "null", "untouched" or "set";
//   a pointer into a returned buffer prints as its offset from the
//   buffer's start; a handle compared with another prints "same"/"other".
//   Pseudo-handle values are Microsoft's documented constants.
// - Random bytes never print: only "nonzero", "changed" (differs from the
//   fill pattern), "tail" (the last bytes changed) and "differs" (from
//   another call) as yes/no.
// - Names (algorithms, providers, properties, object and device names)
//   print as they are, other characters as \uXXXX; host paths never
//   print (a handle's name is compared, not printed, unless it is a
//   \Device\CNG handle).
//
// Families, each in its own thread (m9probe.h's runner, at most 60 s,
// exceptions caught): handles (first: before bcrypt.dll is loaded), enum,
// providers, open, props, setprop, pseudo, types, heap, rng, fips,
// freebuf, cng, cng-other, cng-sweep (asynchronous handle, every pending
// call cancelled), close, hazard (last: stale and double-closed handles,
// BCryptCloseAlgorithmProvider on a hash and a key handle, and a hash
// outliving its algorithm; it may end the process, so "done" may be
// missing). bcrypt.dll and ntdll's functions are resolved at run time, so
// the probe also runs where they are missing (each family that needs them
// prints "skipped").
//
// Runs (D573 item 1): m9-iocp-windows with programs=m9_bcrypt_probe.
//
// Re-base on build 26100 (D588 item 4; runs r1 and r2 predate it): the
// families and names below are appended, so every line r1 printed keeps
// its key and meaning. props asks three more names (ParameterSetName,
// KEMSharedSecretLength, KEMCiphertextLength) and props-neg four more
// algorithms; enum three more masks (0xFF, 0x81, 0x180); setprop adds
// ChainingMode on CHACHA20_POLY1305 and on the other classes
// ("mode-other"), the cSHAKE/KMAC strings ("custom") and ParameterSetName
// on the post-quantum algorithm handles ("pset", each followed by every
// property's answer on that handle). New families, before close: refuse
// (what a refused property writes to *pcbResult), bigbuf (bytes changed
// past a property's value in larger buffers: counts only, never the
// bytes), pseudo-wide (pseudo-handles 0x511 to 0x2001) and rng2
// (BCryptGenRandom with a NULL handle and single flag bits).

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
    WCHAR *pszName;
    ULONG dwClass;
    ULONG dwFlags;
} ALG_ID_;
typedef struct {
    WCHAR *pszProviderName;
} PROV_NAME_;

typedef NTSTATUS(WINAPI *open_fn)(BH *, const WCHAR *, const WCHAR *, ULONG);
typedef NTSTATUS(WINAPI *close_fn)(BH, ULONG);
typedef NTSTATUS(WINAPI *getp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG *, ULONG);
typedef NTSTATUS(WINAPI *setp_fn)(BH, const WCHAR *, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *enuma_fn)(ULONG, ULONG *, ALG_ID_ **, ULONG);
typedef NTSTATUS(WINAPI *enump_fn)(const WCHAR *, ULONG *, PROV_NAME_ **, ULONG);
typedef void(WINAPI *free_fn)(void *);
typedef NTSTATUS(WINAPI *fips_fn)(BOOLEAN *);
typedef NTSTATUS(WINAPI *rand_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *chash_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *hdata_fn)(BH, UCHAR *, ULONG, ULONG);
typedef NTSTATUS(WINAPI *destroy_fn)(BH);
typedef NTSTATUS(WINAPI *gsk_fn)(BH, BH *, UCHAR *, ULONG, UCHAR *, ULONG, ULONG);

// ntdll's, resolved at run time (NtDeviceIoControlFile has no import
// library entry in Microsoft's SDK either).
typedef NTSTATUS(NTAPI *ntopenfile_fn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, ULONG, ULONG);
typedef NTSTATUS(NTAPI *ntcreatefile_fn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, LARGE_INTEGER *,
                                         ULONG, ULONG, ULONG, ULONG, void *, ULONG);
typedef NTSTATUS(NTAPI *ioctl_fn)(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, ULONG, void *, ULONG, void *, ULONG);
typedef NTSTATUS(NTAPI *ntclose_fn)(HANDLE);
typedef NTSTATUS(NTAPI *qobj_fn)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *qfile_fn)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
typedef NTSTATUS(NTAPI *rwfile_fn)(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, ULONG, LARGE_INTEGER *,
                                   ULONG *);
typedef NTSTATUS(NTAPI *openkey_fn)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS(NTAPI *enumval_fn)(HANDLE, ULONG, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *qval_fn)(HANDLE, UNICODE_STRING *, ULONG, void *, ULONG, ULONG *);

static HMODULE hb, hn;
static open_fn pOpen;
static close_fn pClose;
static getp_fn pGet;
static setp_fn pSet;
static enuma_fn pEnumA;
static enump_fn pEnumP;
static free_fn pFree;
static fips_fn pFips;
static rand_fn pRand;
static chash_fn pCreateHash;
static hdata_fn pHashData;
static destroy_fn pDestroyHash;
static gsk_fn pGenKey;
static destroy_fn pDestroyKey;

static ntopenfile_fn pNtOpenFile;
static ntcreatefile_fn pNtCreateFile;
static ioctl_fn pNtIoctl;
static ioctl_fn pNtFsctl;
static ntclose_fn pNtClose;
static qobj_fn pNtQueryObject;
static qfile_fn pNtQueryVolume;
static qfile_fn pNtQueryFile;
static rwfile_fn pNtReadFile;
static rwfile_fn pNtWriteFile;
static openkey_fn pNtOpenKey;
static enumval_fn pNtEnumValue;
static qval_fn pNtQueryValue;

static int have_core;  // the nine Task 35 exports

#define MS_PRIM L"Microsoft Primitive Provider"
#define PAT_PTR ((void *)0x5A5A5A5A5A5A5A5Aull)
#define PAT_U32 0xA5A5A5A5u

#define ST_BUFFER_TOO_SMALL 0xC0000023u
#define ST_NOT_SUPPORTED 0xC00000BBu
#define ST_PENDING 0x00000103u

#define IOCTL_KSEC_RNG 0x390004u
#define IOCTL_KSEC_RNG_REKEY 0x390008u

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

static void kw(const char *k, const WCHAR *s) {
    sp(k);
    if (!s)
        out("(null)");
    else
        put_name(s, wlen(s));
}

static void kwn(const char *k, const WCHAR *s, unsigned n) {
    sp(k);
    put_name(s, n);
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

static int wieq(const WCHAR *a, const WCHAR *b) {
    for (;; a++, b++) {
        WCHAR x = *a, y = *b;
        if (x >= 'a' && x <= 'z')
            x = (WCHAR)(x - 32);
        if (y >= 'a' && y <= 'z')
            y = (WCHAR)(y - 32);
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}

static void wcopy(WCHAR *d, const WCHAR *s, unsigned cap) {
    unsigned i = 0;
    for (; s[i] && i + 1 < cap; i++)
        d[i] = s[i];
    d[i] = 0;
}

static int all_is(const unsigned char *p, unsigned n, unsigned char v) {
    for (unsigned i = 0; i < n; i++)
        if (p[i] != v)
            return 0;
    return 1;
}

static int any_is_not(const unsigned char *p, unsigned n, unsigned char v) {
    return !all_is(p, n, v);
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

/// "none", "some" or "all" of `n` bytes differ from fill `v`.
static const char *written(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = changed_count(p, n, v);
    return n == 0 ? "none" : c == 0 ? "none" : c == n ? "all" : "some";
}

/// For random output, where a byte may equal the fill by chance: "none",
/// "all", "most" (at least 15/16 of 16 or more bytes) or "some".
static const char *wrote_random(const unsigned char *p, unsigned n, unsigned char v) {
    unsigned c = changed_count(p, n, v);
    return c == 0 ? "none" : c == n ? "all" : (n >= 16 && c >= n - n / 16) ? "most" : "some";
}

/// Is `p` a block of the process heap, and which of the process's heaps
/// holds it ("heap=0" is the process heap, "heap=none" none of them).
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
    HANDLE ph = GetProcessHeap();
    int index_of_process = -1;
    for (DWORD i = 0; i < n && i < 64; i++)
        if (heaps[i] == ph)
            index_of_process = (int)i;
    sp("heap");
    if (found < 0)
        out("none");
    else if (found == index_of_process)
        out("process");
    else {
        out("other");
    }
    if (found >= 0) {
        SIZE_T sz = HeapSize(heaps[found], 0, p);
        kd("heapsize", sz == (SIZE_T)-1 ? -1 : (long long)sz);
    }
}

// ------------------------------------------------------------ loading

static FARPROC gp(HMODULE m, const char *n) {
    FARPROC p = m ? GetProcAddress(m, n) : 0;
    if (!p) {
        out("observe missing ");
        out(n);
        out("\n");
    }
    return p;
}

static void load_ntdll(void) {
    hn = GetModuleHandleW(L"ntdll.dll");
    pNtOpenFile = (ntopenfile_fn)(void *)gp(hn, "NtOpenFile");
    pNtCreateFile = (ntcreatefile_fn)(void *)gp(hn, "NtCreateFile");
    pNtIoctl = (ioctl_fn)(void *)gp(hn, "NtDeviceIoControlFile");
    pNtFsctl = (ioctl_fn)(void *)gp(hn, "NtFsControlFile");
    pNtClose = (ntclose_fn)(void *)gp(hn, "NtClose");
    pNtQueryObject = (qobj_fn)(void *)gp(hn, "NtQueryObject");
    pNtQueryVolume = (qfile_fn)(void *)gp(hn, "NtQueryVolumeInformationFile");
    pNtQueryFile = (qfile_fn)(void *)gp(hn, "NtQueryInformationFile");
    pNtReadFile = (rwfile_fn)(void *)gp(hn, "NtReadFile");
    pNtWriteFile = (rwfile_fn)(void *)gp(hn, "NtWriteFile");
    pNtOpenKey = (openkey_fn)(void *)gp(hn, "NtOpenKey");
    pNtEnumValue = (enumval_fn)(void *)gp(hn, "NtEnumerateValueKey");
    pNtQueryValue = (qval_fn)(void *)gp(hn, "NtQueryValueKey");
}

static void load_bcrypt(void) {
    SetLastError(0);
    hb = LoadLibraryW(L"bcrypt.dll");
    line("load", "bcrypt", 0, 0);
    ks("module", hb ? "set" : "null");
    kd("error", hb ? 0 : (long long)GetLastError());
    nl();
    pOpen = (open_fn)(void *)gp(hb, "BCryptOpenAlgorithmProvider");
    pClose = (close_fn)(void *)gp(hb, "BCryptCloseAlgorithmProvider");
    pGet = (getp_fn)(void *)gp(hb, "BCryptGetProperty");
    pSet = (setp_fn)(void *)gp(hb, "BCryptSetProperty");
    pEnumA = (enuma_fn)(void *)gp(hb, "BCryptEnumAlgorithms");
    pEnumP = (enump_fn)(void *)gp(hb, "BCryptEnumProviders");
    pFree = (free_fn)(void *)gp(hb, "BCryptFreeBuffer");
    pFips = (fips_fn)(void *)gp(hb, "BCryptGetFipsAlgorithmMode");
    pRand = (rand_fn)(void *)gp(hb, "BCryptGenRandom");
    pCreateHash = (chash_fn)(void *)gp(hb, "BCryptCreateHash");
    pHashData = (hdata_fn)(void *)gp(hb, "BCryptHashData");
    pDestroyHash = (destroy_fn)(void *)gp(hb, "BCryptDestroyHash");
    pGenKey = (gsk_fn)(void *)gp(hb, "BCryptGenerateSymmetricKey");
    pDestroyKey = (destroy_fn)(void *)gp(hb, "BCryptDestroyKey");
    have_core = pOpen && pClose && pGet && pSet && pEnumA && pEnumP && pFree && pFips && pRand;
}

static int need_core(const char *fam) {
    if (have_core)
        return 1;
    line(fam, "skipped", 0, 0);
    out(" no-bcrypt\n");
    return 0;
}

static void us_(UNICODE_STRING *u, const WCHAR *s) {
    us(u, s);
}

// ------------------------------------------------------------ the algorithm list

#define MAXALG 160
static WCHAR alg_name[MAXALG][64];
static ULONG alg_class[MAXALG];
static unsigned nalg;

static void add_alg(const WCHAR *n, ULONG cls) {
    for (unsigned i = 0; i < nalg; i++)
        if (weq(alg_name[i], n))
            return;
    if (nalg < MAXALG) {
        wcopy(alg_name[nalg], n, 64);
        alg_class[nalg] = cls;
        nalg++;
    }
}

static BH open_alg(const WCHAR *n, ULONG flags) {
    BH h = 0;
    G(pOpen(&h, n, 0, flags));
    return ok() ? h : 0;
}

// ------------------------------------------------------------ handles

static unsigned char objbuf[4096];

/// How many of this process's handles are file objects named \Device\CNG
/// (pipes skipped: naming a synchronous pipe can block).
static unsigned cng_handles(void) {
    if (!pNtQueryObject)
        return 0;
    unsigned n = 0;
    for (ULONG_PTR v = 4; v < 0x4000; v += 4) {
        HANDLE h = (HANDLE)v;
        ULONG len = 0;
        NTSTATUS s = pNtQueryObject(h, 2 /* ObjectTypeInformation */, objbuf, sizeof objbuf, &len);
        if (s != 0)
            continue;
        UNICODE_STRING *t = (UNICODE_STRING *)objbuf;
        if (t->Length != 8 || !t->Buffer || t->Buffer[0] != 'F' || t->Buffer[1] != 'i' || t->Buffer[2] != 'l' ||
            t->Buffer[3] != 'e')
            continue;
        if (GetFileType(h) == FILE_TYPE_PIPE)
            continue;
        s = pNtQueryObject(h, 1 /* ObjectNameInformation */, objbuf, sizeof objbuf, &len);
        if (s != 0)
            continue;
        UNICODE_STRING *nm = (UNICODE_STRING *)objbuf;
        static const WCHAR want[] = L"\\Device\\CNG";
        unsigned wl = N(want) - 1;
        if (nm->Length != 2 * wl || !nm->Buffer)
            continue;
        int eq = 1;
        for (unsigned i = 0; i < wl && eq; i++) {
            WCHAR a = nm->Buffer[i], b = want[i];
            if (a >= 'a' && a <= 'z')
                a = (WCHAR)(a - 32);
            if (b >= 'a' && b <= 'z')
                b = (WCHAR)(b - 32);
            eq = a == b;
        }
        n += eq;
    }
    return n;
}

static DWORD handles0;

static void handles_stage(const char *stage) {
    DWORD hc = 0;
    GetProcessHandleCount(GetCurrentProcess(), &hc);
    line("handles", stage, 0, 0);
    kd("cng", cng_handles());
    kd("delta", (long long)hc - (long long)handles0);
    kyn("bcrypt", GetModuleHandleW(L"bcrypt.dll") != 0);
    kyn("bcryptprimitives", GetModuleHandleW(L"bcryptprimitives.dll") != 0);
    kyn("cngdll", GetModuleHandleW(L"cng.dll") != 0);
    nl();
}

static unsigned char rb1[64], rb2[64];

static void fam_handles(void) {
    GetProcessHandleCount(GetCurrentProcess(), &handles0);
    handles_stage("before");
    load_bcrypt();
    handles_stage("after-load");
    if (!have_core)
        return;
    fill(rb1, 32, 0xA5);
    G(pRand(0, rb1, 32, 2));
    line("handles", "genrandom-preferred", 0, 0);
    kst("st");
    nl();
    handles_stage("after-preferred");
    BH h = open_alg(L"RNG", 0);
    line("handles", "open-rng", 0, 0);
    kst("st");
    nl();
    handles_stage("after-open-rng");
    if (h) {
        G(pRand(h, rb1, 32, 0));
        line("handles", "genrandom-rng", 0, 0);
        kst("st");
        nl();
        handles_stage("after-rng");
        G(pClose(h, 0));
        handles_stage("after-close-rng");
    }
    G(pRand(0, rb1, 1 << 6, 2));
    handles_stage("after-second-preferred");
}

// ------------------------------------------------------------ enum

// 0xFF, 0x81 and 0x180 appended at the re-base (D588 item 4).
static const ULONG masks[] = {0, 1, 2, 4, 8, 0x10, 0x20, 0x40, 0x7F, 0x80, 0x100, 0xFFFFFFFF, 0xFF, 0x81, 0x180};

static void enum_one(ULONG mask, ULONG flags, int entries) {
    char key[32];
    const char *mx = numx(mask);
    unsigned k = 0;
    const char *pre = "mask";
    while (*pre)
        key[k++] = *pre++;
    while (*mx && k < 30)
        key[k++] = *mx++;
    key[k] = 0;
    ULONG count = PAT_U32;
    ALG_ID_ *list = (ALG_ID_ *)PAT_PTR;
    G(pEnumA(mask, &count, &list, flags));
    line("enum", key, 0, flags ? numx(flags) : 0);
    kst("st");
    if (count == PAT_U32)
        ks("count", "untouched");
    else
        kd("count", count);
    kptr("list", (void *)list);
    nl();
    if (!ok() || list == PAT_PTR || !list)
        return;
    ULONG_PTR base = (ULONG_PTR)list;
    ULONG_PTR arr = (ULONG_PTR)count * sizeof(ALG_ID_);
    SIZE_T span = HeapSize(GetProcessHeap(), 0, list);
    if (span == (SIZE_T)-1 || span > (1u << 20))
        span = 1u << 16;
    int outside = 0;
    long long smin = -1, send = 0;
    int in_order = 1;
    long long prev_end = -1;
    for (ULONG i = 0; i < count; i++) {
        ALG_ID_ *e = &list[i];
        long long off = (long long)((ULONG_PTR)e->pszName - base);
        long long end = off + 2 * ((long long)wlen(e->pszName) + 1);
        if ((ULONG_PTR)e->pszName < base || off >= (long long)span) {
            outside = 1;
            off = -1;
        }
        if (smin < 0 || off < smin)
            smin = off;
        if (end > send)
            send = end;
        if (prev_end >= 0 && off < prev_end)
            in_order = 0;
        prev_end = end;
        if (mask != 0x7F || flags == 0)
            add_alg(e->pszName, e->dwClass);
        if (entries) {
            line("enum", key, 0, num(i));
            kw("name", e->pszName);
            kd("class", e->dwClass);
            kx("flags", e->dwFlags);
            if (off < 0)
                ks("off", "outside");
            else
                kd("off", off);
            nl();
        }
    }
    line("enum", key, 0, "layout");
    kd("entry", sizeof(ALG_ID_));
    kd("array", (long long)arr);
    if (outside) {
        ks("strings", "outside-buffer");
    } else {
        kd("strings-first", smin);
        kd("strings-end", send);
        kyn("after-array", smin >= (long long)arr);
        kyn("in-order", in_order);
    }
    kheap(list);
    nl();
    G((pFree(list), 0));
    line("enum", key, 0, "free");
    kst("st");
    nl();
}

static void fam_enum(void) {
    if (!need_core("enum"))
        return;
    for (unsigned i = 0; i < N(masks); i++)
        enum_one(masks[i], 0, 1);
    enum_one(0x7F, 1, 0);
    enum_one(0x7F, 0x80000000u, 0);
    ALG_ID_ *list = (ALG_ID_ *)PAT_PTR;
    ULONG count = PAT_U32;
    G(pEnumA(0x7F, 0, &list, 0));
    line("enum", "null-count", 0, 0);
    kst("st");
    kptr("list", (void *)list);
    nl();
    if (ok() && list != PAT_PTR && list)
        pFree(list);
    G(pEnumA(0x7F, &count, 0, 0));
    line("enum", "null-list", 0, 0);
    kst("st");
    nl();
    line("enum", "collected", 0, 0);
    kd("algorithms", nalg);
    nl();
}

// ------------------------------------------------------------ providers

static void prov_one(const char *key, const WCHAR *alg, ULONG flags) {
    ULONG count = PAT_U32;
    PROV_NAME_ *list = (PROV_NAME_ *)PAT_PTR;
    G(pEnumP(alg, &count, &list, flags));
    line("providers", key, alg, 0);
    kst("st");
    if (count == PAT_U32)
        ks("count", "untouched");
    else
        kd("count", count);
    kptr("list", (void *)list);
    if (ok() && list && list != PAT_PTR) {
        ULONG_PTR base = (ULONG_PTR)list;
        for (ULONG i = 0; i < count && i < 8; i++) {
            kw("name", list[i].pszProviderName);
            ULONG_PTR at = (ULONG_PTR)list[i].pszProviderName;
            if (at < base || at - base >= (1u << 16))
                ks("off", "outside");
            else
                kd("off", (long long)(at - base));
        }
        kheap(list);
        pFree(list);
    }
    nl();
}

static void fam_providers(void) {
    if (!need_core("providers"))
        return;
    for (unsigned i = 0; i < nalg; i++)
        prov_one("alg", alg_name[i], 0);
    prov_one("lower", L"aes", 0);
    prov_one("unknown", L"NOPE", 0);
    prov_one("empty", L"", 0);
    prov_one("null", 0, 0);
    prov_one("flags1", L"AES", 1);
    prov_one("flags80000000", L"AES", 0x80000000u);
    PROV_NAME_ *list = (PROV_NAME_ *)PAT_PTR;
    ULONG count = PAT_U32;
    G(pEnumP(L"AES", 0, &list, 0));
    line("providers", "null-count", 0, 0);
    kst("st");
    nl();
    if (ok() && list != PAT_PTR && list)
        pFree(list);
    G(pEnumP(L"AES", &count, 0, 0));
    line("providers", "null-list", 0, 0);
    kst("st");
    nl();
}

// ------------------------------------------------------------ open

static void open_case(const char *k, const WCHAR *alg, const WCHAR *impl, ULONG flags, int show_out) {
    BH h = PAT_PTR;
    G(pOpen(&h, alg, impl, flags));
    kst(k);
    if (show_out && !ok()) {
        sp("out");
        out(h == PAT_PTR ? "untouched" : h ? "set" : "null");
    }
    if (ok() && h && h != PAT_PTR)
        pClose(h, 0);
}

static const struct {
    const char *k;
    ULONG f;
} open_flags[] = {{"f1", 1},     {"f8", 8},       {"f10", 0x10},         {"f20", 0x20}, {"f28", 0x28}, {"f2", 2},
                  {"f4", 4},     {"f40", 0x40},   {"f80", 0x80},         {"f100", 0x100}, {"f9", 9},
                  {"f80000000", 0x80000000u}};

static void fam_open(void) {
    if (!need_core("open"))
        return;
    int distinct = 1, align16 = 1, process_heap = 1;
    for (unsigned i = 0; i < nalg; i++) {
        const WCHAR *a = alg_name[i];
        line("open", "alg", a, 0);
        open_case("null", a, 0, 0, 0);
        open_case("prim", a, MS_PRIM, 0, 0);
        open_case("prim-lower", a, L"microsoft primitive provider", 0, 0);
        open_case("pcp", a, L"Microsoft Platform Crypto Provider", 0, 0);
        open_case("unknown", a, L"No Such Provider", 0, 1);
        open_case("empty", a, L"", 0, 0);
        for (unsigned f = 0; f < N(open_flags); f++)
            open_case(open_flags[f].k, a, 0, open_flags[f].f, 0);
        nl();
        BH h1 = open_alg(a, 0), h2 = open_alg(a, 0);
        if (h1 && h2) {
            distinct &= h1 != h2;
            align16 &= ((ULONG_PTR)h1 & 15) == 0;
            process_heap &= HeapValidate(GetProcessHeap(), 0, h1) != 0;
        }
        if (h1)
            pClose(h1, 0);
        if (h2)
            pClose(h2, 0);
    }
    line("open", "handles", 0, 0);
    kyn("distinct", distinct);
    kyn("align16", align16);
    kyn("process-heap", process_heap);
    nl();
    static const WCHAR *names[] = {L"aes",     L"Aes",       L"AES ",  L" AES",     L"sha256",    L"Sha256",
                                   L"rng",     L"NOPE",      L"",      L"AES\x0100", L"HMAC",      L"SHA256_HMAC",
                                   L"ECDH_P256", L"ecdh_p256", L"RSA_SIGN", L"DH", L"XTS-AES", L"CHACHA20_POLY1305",
                                   L"SHA3-256", L"AES-GMAC", L"AES-CMAC", L"3DES", L"3des_112"};
    for (unsigned i = 0; i < N(names); i++) {
        BH h = PAT_PTR;
        G(pOpen(&h, names[i], 0, 0));
        line("open", "name", names[i][0] ? names[i] : L"(empty)", 0);
        kst("st");
        kptr("out", h);
        if (ok() && h && h != PAT_PTR) {
            static WCHAR nm[64];
            ULONG cb = 0;
            G(pGet(h, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
            kst("name-st");
            if (ok())
                kwz("name", nm, cb / 2);
            pClose(h, 0);
        }
        nl();
    }
    BH h = PAT_PTR;
    G(pOpen(&h, 0, 0, 0));
    line("open", "null-alg", 0, 0);
    kst("st");
    kptr("out", h);
    nl();
    if (ok() && h && h != PAT_PTR)
        pClose(h, 0);
    G(pOpen(0, L"AES", 0, 0));
    line("open", "null-out", 0, 0);
    kst("st");
    nl();
}

// ------------------------------------------------------------ props

enum { T_DW, T_STR, T_HANDLE, T_TRIPLE, T_DWLIST, T_BLOB, T_MULTI, T_CURVES, T_OIDS };

static const struct {
    const WCHAR *name;
    int type;
} props[] = {
    {L"ObjectLength", T_DW},
    {L"AlgorithmName", T_STR},
    {L"ProviderHandle", T_HANDLE},
    {L"BlockLength", T_DW},
    {L"HashDigestLength", T_DW},
    {L"HashBlockLength", T_DW},
    {L"KeyLengths", T_TRIPLE},
    {L"KeyLength", T_DW},
    {L"KeyObjectLength", T_DW},
    {L"KeyStrength", T_DW},
    {L"BlockSizeList", T_DWLIST},
    {L"ChainingMode", T_STR},
    {L"AuthTagLength", T_TRIPLE},
    {L"EffectiveKeyLength", T_DW},
    {L"DHParameters", T_BLOB},
    {L"DSAParameters", T_BLOB},
    {L"ECCCurveName", T_STR},
    {L"ECCParameters", T_BLOB},
    {L"ECCCurveNameList", T_CURVES},
    {L"MessageBlockLength", T_DW},
    {L"PaddingSchemes", T_DW},
    {L"SignatureLength", T_DW},
    {L"PublicKeyLength", T_DW},
    {L"MultiObjectLength", T_MULTI},
    {L"IsKeyedHash", T_DW},
    {L"IsReusableHash", T_DW},
    {L"PrimitiveType", T_DW},
    {L"HashOIDList", T_OIDS},
    {L"IV", T_BLOB},
    {L"HkdfHashAlgorithm", T_STR},
    {L"HkdfSaltAndFinalize", T_BLOB},
    {L"HkdfPrkAndFinalize", T_BLOB},
    {L"FunctionNameString", T_STR},
    {L"CustomizationString", T_STR},
    {L"IsIfxTpmWeakKey", T_DW},
    {L"PCP_PLATFORM_TYPE", T_BLOB},
    {L"PCP_PROVIDER_VERSION", T_BLOB},
    {L"SecretAgreementParam", T_BLOB},
    // Appended at the re-base (D588 item 4): documented by "Cryptography
    // Primitive Property Identifiers", not in llvm-mingw's bcrypt.h.
    {L"ParameterSetName", T_STR},
    {L"KEMSharedSecretLength", T_DW},
    {L"KEMCiphertextLength", T_DW},
};

static __attribute__((aligned(16))) unsigned char pbuf[8192];

static ULONG u32at(const unsigned char *p) {
    return (ULONG)p[0] | (ULONG)p[1] << 8 | (ULONG)p[2] << 16 | (ULONG)p[3] << 24;
}

static ULONG_PTR ptrat(const unsigned char *p) {
    ULONG_PTR v = 0;
    for (int i = 7; i >= 0; i--)
        v = v << 8 | p[i];
    return v;
}

/// The value of a property in `pbuf[0..cb]`, decoded by its type.
static void put_value_raw(int type, ULONG cb, BH h);
static void put_value(int type, ULONG cb, BH h) {
    out(" v=");
    put_value_raw(type, cb, h);
}

static void put_value_raw(int type, ULONG cb, BH h) {
    ULONG_PTR base = (ULONG_PTR)pbuf;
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
            out(v == 0 ? "null" : v == (ULONG_PTR)h ? "same-as-handle" : "other");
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
    case T_DWLIST:
        if (cb % 4 == 0) {
            for (ULONG i = 0; i < cb / 4; i++) {
                if (i)
                    out(",");
                dec(u32at(pbuf + 4 * i));
            }
            if (!cb)
                out("-");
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
    case T_CURVES:
        if (cb >= 16) {
            ULONG n = u32at(pbuf);
            ULONG_PTR arr = ptrat(pbuf + 8);
            out("count:");
            dec(n);
            out(" arr-off:");
            dec((long long)(arr - base));
            for (ULONG i = 0; i < n && i < 64; i++) {
                ULONG_PTR at = arr + 8 * i;
                if (at < base || at + 8 > base + cb) {
                    out(" outside");
                    break;
                }
                ULONG_PTR s = ptrat((unsigned char *)at);
                out(" ");
                if (s < base || s >= base + cb) {
                    out("outside");
                    break;
                }
                put_name((const WCHAR *)s, wlen((const WCHAR *)s));
                out("@");
                dec((long long)(s - base));
            }
            return;
        }
        break;
    case T_OIDS:
        if (cb >= 16) {
            ULONG n = u32at(pbuf);
            ULONG_PTR arr = ptrat(pbuf + 8);
            out("count:");
            dec(n);
            out(" arr-off:");
            dec((long long)(arr - base));
            for (ULONG i = 0; i < n && i < 16; i++) {
                ULONG_PTR at = arr + 16 * i;
                if (at < base || at + 16 > base + cb) {
                    out(" outside");
                    break;
                }
                ULONG len = u32at((unsigned char *)at);
                ULONG_PTR p = ptrat((unsigned char *)at + 8);
                out(" ");
                if (p < base || p + len > base + cb) {
                    out("outside");
                    break;
                }
                put_hexbytes((const unsigned char *)p, len);
                out("@");
                dec((long long)(p - base));
            }
            return;
        }
        break;
    default:
        break;
    }
    put_bytes(pbuf, cb);
}

/// One property on one handle: the size query, the exact buffer, a short
/// buffer and the value. Returns the size query's status.
static ULONG prop_line(const char *fam, const char *tag, const WCHAR *alg, unsigned pi, BH h, int print_failed) {
    ULONG qcb = PAT_U32;
    G(pGet(h, props[pi].name, 0, 0, &qcb, 0));
    ULONG qst = ge ? 0xFFFFFFFFu : (ULONG)gs;
    DWORD qge = ge;
    // A size query that fails without an exception and leaves the size
    // alone is grouped by status (props_for); everything else prints.
    if (!print_failed && !qge && qst != 0 && qst != ST_BUFFER_TOO_SMALL && qcb == PAT_U32)
        return qst;
    line(fam, tag, alg, 0);
    out("-");
    put_name(props[pi].name, wlen(props[pi].name));
    kst("q");
    if (qcb == PAT_U32)
        out(":untouched");
    else {
        out(":");
        dec(qcb);
    }
    if (!qge && (qst == 0 || qst == ST_BUFFER_TOO_SMALL) && qcb != PAT_U32 && qcb <= sizeof pbuf) {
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
        if (xok && xcb != PAT_U32 && xcb <= qcb) {
            static unsigned char keep[8192];
            for (ULONG i = 0; i < xcb; i++)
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
                fill(pbuf, sizeof pbuf, 0xCC);
                ULONG bcb = PAT_U32;
                G(pGet(h, props[pi].name, pbuf, qcb + 16, &bcb, 0));
                kst("b");
                out(":");
                if (bcb == PAT_U32)
                    out("untouched");
                else
                    dec(bcb);
            }
            for (ULONG i = 0; i < xcb; i++)
                pbuf[i] = keep[i];
            put_value(props[pi].type, xcb, h);
        }
    }
    nl();
    return qst;
}

static void props_for(const char *tag, const WCHAR *alg, BH h) {
    static ULONG st[N(props)];
    static int printed[N(props)];
    for (unsigned p = 0; p < N(props); p++) {
        st[p] = prop_line("props", tag, alg, p, h, 0);
        printed[p] = 0;
    }
    // "props-<tag>-<alg>-status-<st> <names>" for the grouped failures.
    for (unsigned p = 0; p < N(props); p++) {
        if (printed[p] || st[p] == 0 || st[p] == ST_BUFFER_TOO_SMALL || st[p] == 0xFFFFFFFFu)
            continue;
        line("props", tag, alg, "status");
        out("-");
        hex(st[p]);
        out(" ");
        int first = 1;
        for (unsigned q = p; q < N(props); q++) {
            if (printed[q] || st[q] != st[p])
                continue;
            if (!first)
                out(",");
            first = 0;
            put_name(props[q].name, wlen(props[q].name));
            printed[q] = 1;
        }
        nl();
    }
}

static void props_negative(const WCHAR *alg) {
    BH h = open_alg(alg, 0);
    if (!h)
        return;
    ULONG cb = PAT_U32;
    static const WCHAR *odd[] = {L"NoSuchProperty", L"objectlength", L"OBJECTLENGTH", L"ObjectLength ", L""};
    for (unsigned i = 0; i < N(odd); i++) {
        cb = PAT_U32;
        fill(pbuf, 16, 0xCC);
        G(pGet(h, odd[i], pbuf, 16, &cb, 0));
        line("props-neg", "name", alg, 0);
        out("-");
        put_name(odd[i], wlen(odd[i]));
        kst("st");
        if (cb == PAT_U32)
            ks("cb", "untouched");
        else
            kd("cb", cb);
        ks("buf", written(pbuf, 16, 0xCC));
        nl();
    }
    static const ULONG fl[] = {1, 2, 0x80000000u};
    for (unsigned i = 0; i < N(fl); i++) {
        cb = PAT_U32;
        G(pGet(h, L"ObjectLength", pbuf, 4, &cb, fl[i]));
        line("props-neg", "flags", alg, numx(fl[i]));
        kst("st");
        if (cb == PAT_U32)
            ks("cb", "untouched");
        else
            kd("cb", cb);
        nl();
    }
    G(pGet(h, L"ObjectLength", pbuf, 4, 0, 0));
    line("props-neg", "null-cb", alg, 0);
    kst("st");
    nl();
    cb = PAT_U32;
    G(pGet(h, 0, pbuf, 4, &cb, 0));
    line("props-neg", "null-name", alg, 0);
    kst("st");
    nl();
    cb = PAT_U32;
    G(pGet(h, L"ObjectLength", 0, 4, &cb, 0));
    line("props-neg", "null-buf-len4", alg, 0);
    kst("st");
    if (cb == PAT_U32)
        ks("cb", "untouched");
    else
        kd("cb", cb);
    nl();
    cb = PAT_U32;
    G(pGet(h, L"ObjectLength", pbuf, 0, &cb, 0));
    line("props-neg", "buf-len0", alg, 0);
    kst("st");
    if (cb == PAT_U32)
        ks("cb", "untouched");
    else
        kd("cb", cb);
    nl();
    pClose(h, 0);
}

static __attribute__((aligned(16))) unsigned char garbage[256];

static void fam_props(void) {
    if (!need_core("props"))
        return;
    for (unsigned i = 0; i < nalg; i++) {
        BH h = open_alg(alg_name[i], 0);
        if (!h) {
            line("props", "alg", alg_name[i], "open");
            kst("st");
            nl();
            continue;
        }
        props_for("alg", alg_name[i], h);
        pClose(h, 0);
        if (alg_class[i] == 2 /* BCRYPT_HASH_INTERFACE */) {
            BH hm = open_alg(alg_name[i], 8);
            if (hm) {
                props_for("hmac", alg_name[i], hm);
                pClose(hm, 0);
            }
            BH hr = open_alg(alg_name[i], 0x20);
            if (hr) {
                prop_line("props", "reusable", alg_name[i], 0, hr, 1);
                prop_line("props", "reusable", alg_name[i], 24, hr, 1);
                prop_line("props", "reusable", alg_name[i], 25, hr, 1);
                pClose(hr, 0);
            }
        }
    }
    props_negative(L"AES");
    props_negative(L"SHA256");
    props_negative(L"RNG");
    props_negative(L"RSA");
    props_negative(L"ML-KEM");
    props_negative(L"ML-DSA");
    props_negative(L"CHACHA20_POLY1305");
    props_negative(L"SHA3-256");
    ULONG cb = PAT_U32;
    G(pGet(0, L"ObjectLength", pbuf, 4, &cb, 0));
    line("props-neg", "null-handle", 0, 0);
    kst("st");
    nl();
    zero(garbage, sizeof garbage);
    G(pGet((BH)garbage, L"ObjectLength", pbuf, 4, &cb, 0));
    line("props-neg", "zeroed-block", 0, 0);
    kst("st");
    nl();
    fill(garbage, sizeof garbage, 0x41);
    G(pGet((BH)garbage, L"ObjectLength", pbuf, 4, &cb, 0));
    line("props-neg", "filled-block", 0, 0);
    kst("st");
    nl();
}

// ------------------------------------------------------------ setprop

static void set_str(const char *k, BH h, const WCHAR *prop, const WCHAR *v, ULONG cb) {
    G(pSet(h, prop, (UCHAR *)v, cb, 0));
    kst(k);
}

static void get_str(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    fill(pbuf, 256, 0xCC);
    G(pGet(h, prop, pbuf, 256, &cb, 0));
    if (!ok()) {
        kst(k);
        return;
    }
    kwz(k, (const WCHAR *)pbuf, cb / 2);
}

static void get_dw(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    G(pGet(h, prop, pbuf, 4, &cb, 0));
    if (!ok() || cb != 4) {
        kst(k);
        return;
    }
    kd(k, u32at(pbuf));
}

static void get_triple(const char *k, BH h, const WCHAR *prop) {
    ULONG cb = PAT_U32;
    G(pGet(h, prop, pbuf, 12, &cb, 0));
    if (!ok() || cb != 12) {
        kst(k);
        return;
    }
    sp(k);
    dec(u32at(pbuf));
    out(",");
    dec(u32at(pbuf + 4));
    out(",");
    dec(u32at(pbuf + 8));
}

static unsigned wbytes(const WCHAR *s) {
    return 2 * (wlen(s) + 1);
}

/// "setprop-mode-<alg>-<mode>": the mode set on a fresh handle, then what
/// it reads back. Returns 0 when the algorithm does not open.
static int mode_case(const WCHAR *alg, const WCHAR *mode) {
    BH h = open_alg(alg, 0);
    if (!h) {
        line("setprop", "open", alg, 0);
        kst("st");
        nl();
        return 0;
    }
    line("setprop", "mode", alg, 0);
    out("-");
    put_name(mode, wlen(mode));
    set_str("st", h, L"ChainingMode", mode, wbytes(mode));
    get_str("read", h, L"ChainingMode");
    get_dw("block", h, L"BlockLength");
    get_triple("tag", h, L"AuthTagLength");
    get_triple("keys", h, L"KeyLengths");
    get_dw("objlen", h, L"ObjectLength");
    nl();
    pClose(h, 0);
    return 1;
}

static void setprop_rebase(void);

static void fam_setprop(void) {
    if (!need_core("setprop"))
        return;
    static const WCHAR *ciphers[] = {L"AES", L"DES", L"3DES", L"3DES_112", L"DESX", L"RC2", L"XTS-AES", L"RC4"};
    static const WCHAR *modes[] = {L"ChainingModeCBC", L"ChainingModeECB", L"ChainingModeCFB", L"ChainingModeCCM",
                                   L"ChainingModeGCM", L"ChainingModeN/A", L"ChainingModeKWP", L"ChainingModeXYZ",
                                   L"chainingmodecbc"};
    for (unsigned c = 0; c < N(ciphers); c++)
        for (unsigned m = 0; m < N(modes); m++)
            if (!mode_case(ciphers[c], modes[m]))
                break;
    BH h = open_alg(L"AES", 0);
    if (h) {
        const WCHAR *cbc = L"ChainingModeCBC";
        line("setprop", "size", L"AES", 0);
        set_str("no-nul", h, L"ChainingMode", L"ChainingModeECB", 2 * wlen(L"ChainingModeECB"));
        get_str("read", h, L"ChainingMode");
        set_str("plus2", h, L"ChainingMode", cbc, wbytes(cbc) + 2);
        get_str("read", h, L"ChainingMode");
        set_str("odd", h, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB") - 1);
        get_str("read", h, L"ChainingMode");
        set_str("zero", h, L"ChainingMode", cbc, 0);
        G(pSet(h, L"ChainingMode", 0, 0, 0));
        kst("null-0");
        G(pSet(h, L"ChainingMode", 0, 8, 0));
        kst("null-8");
        G(pSet(h, L"ChainingMode", (UCHAR *)cbc, wbytes(cbc), 1));
        kst("flags1");
        G(pSet(h, L"ChainingMode", (UCHAR *)cbc, wbytes(cbc), 0x80000000u));
        kst("flags80000000");
        get_str("read", h, L"ChainingMode");
        nl();
        static const WCHAR *ro[] = {L"ObjectLength", L"BlockLength", L"AlgorithmName", L"KeyLengths",
                                    L"AuthTagLength", L"NoSuchProperty", L"KeyLength", L"objectlength"};
        static unsigned char v16[16] = {16, 0, 0, 0};
        for (unsigned i = 0; i < N(ro); i++) {
            line("setprop", "readonly", L"AES", 0);
            out("-");
            put_name(ro[i], wlen(ro[i]));
            G(pSet(h, ro[i], v16, 4, 0));
            kst("st4");
            G(pSet(h, ro[i], v16, 12, 0));
            kst("st12");
            nl();
        }
        set_str("cfb", h, L"ChainingMode", L"ChainingModeCFB", wbytes(L"ChainingModeCFB"));
        static const ULONG mbl[] = {1, 16, 8, 3, 0, 32};
        for (unsigned i = 0; i < N(mbl); i++) {
            line("setprop", "msgblock", L"AES", num(mbl[i]));
            static ULONG v;
            v = mbl[i];
            G(pSet(h, L"MessageBlockLength", (UCHAR *)&v, 4, 0));
            kst("st");
            get_dw("read", h, L"MessageBlockLength");
            nl();
        }
        line("setprop", "msgblock-size2", L"AES", 0);
        static USHORT v2 = 1;
        G(pSet(h, L"MessageBlockLength", (UCHAR *)&v2, 2, 0));
        kst("st");
        nl();
        pClose(h, 0);
    }
    h = open_alg(L"RC2", 0);
    if (h) {
        static const ULONG ekl[] = {40, 128, 1024, 0, 8, 129, 56, 16};
        for (unsigned i = 0; i < N(ekl); i++) {
            static ULONG v;
            v = ekl[i];
            line("setprop", "effkeylen", L"RC2", num(ekl[i]));
            G(pSet(h, L"EffectiveKeyLength", (UCHAR *)&v, 4, 0));
            kst("st");
            get_dw("read", h, L"EffectiveKeyLength");
            nl();
        }
        static ULONG v8[2] = {40, 0};
        line("setprop", "effkeylen-size8", L"RC2", 0);
        G(pSet(h, L"EffectiveKeyLength", (UCHAR *)v8, 8, 0));
        kst("st");
        G(pSet(h, L"EffectiveKeyLength", (UCHAR *)v8, 2, 0));
        kst("size2");
        nl();
        pClose(h, 0);
    }
    static const WCHAR *ecc[] = {L"ECDH", L"ECDSA", L"ECDH_P256", L"ECDSA_P384"};
    static const WCHAR *curves[] = {L"nistP256",   L"nistP384", L"nistP521",        L"curve25519",
                                    L"secP256k1", L"brainpoolP256r1", L"NISTP256", L"unknownCurve"};
    for (unsigned e = 0; e < N(ecc); e++) {
        for (unsigned c = 0; c < N(curves); c++) {
            BH h2 = open_alg(ecc[e], 0);
            if (!h2) {
                line("setprop", "open", ecc[e], 0);
                kst("st");
                nl();
                break;
            }
            line("setprop", "curve", ecc[e], 0);
            out("-");
            put_name(curves[c], wlen(curves[c]));
            set_str("st", h2, L"ECCCurveName", curves[c], wbytes(curves[c]));
            get_str("read", h2, L"ECCCurveName");
            get_dw("keylen", h2, L"KeyLength");
            get_triple("keys", h2, L"KeyLengths");
            ULONG cb = PAT_U32;
            G(pGet(h2, L"ECCParameters", 0, 0, &cb, 0));
            kst("params");
            if (cb != PAT_U32)
                kd("params-cb", cb);
            nl();
            pClose(h2, 0);
        }
        BH h3 = open_alg(ecc[e], 0);
        if (h3) {
            line("setprop", "curve-no-nul", ecc[e], 0);
            set_str("st", h3, L"ECCCurveName", L"nistP384", 2 * wlen(L"nistP384"));
            get_str("read", h3, L"ECCCurveName");
            nl();
            pClose(h3, 0);
        }
    }
    line("setprop", "pseudo", L"AES_CBC", 0);
    set_str("st", (BH)(ULONG_PTR)0x1A1, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
    get_str("read", (BH)(ULONG_PTR)0x1A1, L"ChainingMode");
    nl();
    line("setprop", "null-handle", 0, 0);
    set_str("st", 0, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
    nl();
    h = open_alg(L"SHA256", 0);
    if (h) {
        line("setprop", "hash-mode", L"SHA256", 0);
        set_str("st", h, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
        nl();
        pClose(h, 0);
    }
    setprop_rebase();
}

// ------------------------------------------------------------ setprop, the 26100 re-base (D588 item 4)

/// " <k>=<status>:<size>", the size "untouched" when the call left it.
static void kstcb(const char *k, ULONG cb) {
    kst(k);
    out(":");
    if (cb == PAT_U32)
        out("untouched");
    else
        dec(cb);
}

/// Every property's answer on `h`, one field per property:
/// "<Name>=ok:<size>:<value>" (a DWORD in decimal, a string up to its NUL,
/// a triple or list comma-separated, a handle as same-as-handle/other/null,
/// any other type "bytes") or "<Name>=<status>:<size>".
static void all_props_brief(BH h) {
    for (unsigned p = 0; p < N(props); p++) {
        ULONG cb = PAT_U32;
        fill(pbuf, 512, 0xCC);
        G(pGet(h, props[p].name, pbuf, 512, &cb, 0));
        out(" ");
        put_name(props[p].name, wlen(props[p].name));
        out("=");
        if (!ok() || cb == PAT_U32 || cb > 512) {
            if (ge) {
                out("exc:");
                hex(ge);
            } else {
                hex((ULONG)gs);
            }
            out(":");
            if (cb == PAT_U32)
                out("untouched");
            else
                dec(cb);
            continue;
        }
        out("ok:");
        dec(cb);
        out(":");
        int t = props[p].type;
        if (t == T_STR && cb % 2 == 0) {
            unsigned z = 0;
            while (z < cb / 2 && ((const WCHAR *)pbuf)[z])
                z++;
            put_name((const WCHAR *)pbuf, z);
        } else if (t == T_DW || t == T_TRIPLE || t == T_DWLIST || t == T_MULTI || t == T_HANDLE) {
            put_value_raw(t, cb, h);
        } else {
            out("bytes");
        }
    }
}

static const WCHAR *pq_algs[] = {L"ML-KEM", L"ML-DSA", L"Composite-ML-KEM", L"Composite-ML-DSA"};

// The documented parameter sets (ML-KEM and ML-DSA: "Cryptography Primitive
// Property Identifiers"; the composite ones: the BCRYPT_MLKEM_KEY_BLOB and
// BCRYPT_PQDSA_KEY_BLOB pages, read 2026-11-30), then a wrong case, other
// spellings, an unknown value and the empty string.
static const WCHAR *psets[] = {L"512",
                               L"768",
                               L"1024",
                               L"44",
                               L"65",
                               L"87",
                               L"44-ECDSA-P256-SHA256",
                               L"65-ECDSA-P256-SHA512",
                               L"65-ECDSA-P384-SHA512",
                               L"87-ECDSA-P384-SHA512",
                               L"768-P256",
                               L"768-X25519",
                               L"1024-P384",
                               L"768-p256",
                               L"ML-KEM-768",
                               L"ML-DSA-65",
                               L"999",
                               L""};

static void setprop_rebase(void) {
    // ChainingMode on CHACHA20_POLY1305, as on the other ciphers.
    static const WCHAR *modes[] = {L"ChainingModeCBC", L"ChainingModeECB", L"ChainingModeCFB", L"ChainingModeCCM",
                                   L"ChainingModeGCM", L"ChainingModeN/A", L"ChainingModeKWP", L"ChainingModeXYZ",
                                   L"chainingmodecbc"};
    for (unsigned m = 0; m < N(modes); m++)
        if (!mode_case(L"CHACHA20_POLY1305", modes[m]))
            break;
    BH h = open_alg(L"CHACHA20_POLY1305", 0);
    if (h) {
        static const WCHAR *ro[] = {L"ObjectLength", L"BlockLength", L"AuthTagLength", L"KeyLengths",
                                    L"MessageBlockLength", L"EffectiveKeyLength", L"ParameterSetName"};
        static unsigned char v16[16] = {16, 0, 0, 0};
        for (unsigned i = 0; i < N(ro); i++) {
            line("setprop", "readonly2", L"CHACHA20_POLY1305", 0);
            out("-");
            put_name(ro[i], wlen(ro[i]));
            G(pSet(h, ro[i], v16, 4, 0));
            kst("st4");
            G(pSet(h, ro[i], v16, 12, 0));
            kst("st12");
            nl();
        }
        pClose(h, 0);
    }
    // ChainingMode on one or more algorithms of every class but the ciphers.
    static const WCHAR *other[] = {L"SHA3-256", L"SHA3-384",  L"SHA3-512",         L"SHAKE128",  L"SHAKE256",
                                   L"CSHAKE128", L"CSHAKE256", L"KMAC128",          L"KMAC256",   L"AES-GMAC",
                                   L"AES-CMAC", L"MD5",       L"RSA",              L"DH",        L"ECDH_P256",
                                   L"ECDH",     L"RSA_SIGN",  L"ECDSA_P256",       L"DSA",       L"ML-DSA",
                                   L"Composite-ML-DSA",       L"RNG",              L"PBKDF2",    L"HKDF",
                                   L"ML-KEM",   L"Composite-ML-KEM"};
    for (unsigned i = 0; i < N(other); i++) {
        BH ho = open_alg(other[i], 0);
        line("setprop", "mode-other", other[i], 0);
        if (!ho) {
            ks("open", "failed");
            kst("st");
            nl();
            continue;
        }
        set_str("st", ho, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
        set_str("na", ho, L"ChainingMode", L"ChainingModeN/A", wbytes(L"ChainingModeN/A"));
        get_str("read", ho, L"ChainingMode");
        nl();
        pClose(ho, 0);
    }
    // The cSHAKE and KMAC strings on an algorithm handle.
    static const WCHAR *xof[] = {L"CSHAKE128", L"CSHAKE256", L"KMAC128", L"KMAC256", L"SHA3-256", L"SHAKE128"};
    for (unsigned i = 0; i < N(xof); i++) {
        BH hx = open_alg(xof[i], 0);
        line("setprop", "custom", xof[i], 0);
        if (!hx) {
            ks("open", "failed");
            kst("st");
            nl();
            continue;
        }
        set_str("fn-st", hx, L"FunctionNameString", L"KMAC", wbytes(L"KMAC"));
        get_str("fn-read", hx, L"FunctionNameString");
        set_str("cs-st", hx, L"CustomizationString", L"abc", wbytes(L"abc"));
        get_str("cs-read", hx, L"CustomizationString");
        set_str("cs-empty", hx, L"CustomizationString", L"", 0);
        nl();
        pClose(hx, 0);
    }
    // ParameterSetName on the post-quantum algorithm handles: each value on
    // a fresh handle, then every property's answer on that handle.
    for (unsigned a = 0; a < N(pq_algs); a++) {
        BH hp = open_alg(pq_algs[a], 0);
        line("setprop", "pset", pq_algs[a], "unset");
        if (!hp) {
            ks("open", "failed");
            kst("st");
            nl();
            continue;
        }
        all_props_brief(hp);
        nl();
        pClose(hp, 0);
        for (unsigned v = 0; v < N(psets); v++) {
            hp = open_alg(pq_algs[a], 0);
            if (!hp)
                break;
            line("setprop", "pset", pq_algs[a], num(v));
            kw("value", psets[v]);
            set_str("st", hp, L"ParameterSetName", psets[v], wbytes(psets[v]));
            all_props_brief(hp);
            nl();
            pClose(hp, 0);
        }
        // Sizes, flags, a second value and the read-only lengths, from the
        // algorithm's first documented value.
        static const WCHAR *first[] = {L"768", L"65", L"768-P256", L"65-ECDSA-P256-SHA512"};
        static const WCHAR *second[] = {L"1024", L"87", L"1024-P384", L"87-ECDSA-P384-SHA512"};
        const WCHAR *f = first[a];
        hp = open_alg(pq_algs[a], 0);
        if (!hp)
            continue;
        line("setprop", "pset-size", pq_algs[a], 0);
        kw("value", f);
        set_str("no-nul", hp, L"ParameterSetName", f, 2 * wlen(f));
        get_str("read", hp, L"ParameterSetName");
        set_str("odd", hp, L"ParameterSetName", f, wbytes(f) - 1);
        get_str("read", hp, L"ParameterSetName");
        set_str("plus2", hp, L"ParameterSetName", f, wbytes(f) + 2);
        get_str("read", hp, L"ParameterSetName");
        set_str("zero", hp, L"ParameterSetName", f, 0);
        G(pSet(hp, L"ParameterSetName", 0, 0, 0));
        kst("null-0");
        G(pSet(hp, L"ParameterSetName", (UCHAR *)f, wbytes(f), 1));
        kst("flags1");
        nl();
        pClose(hp, 0);
        hp = open_alg(pq_algs[a], 0);
        if (!hp)
            continue;
        line("setprop", "pset-twice", pq_algs[a], 0);
        set_str("first", hp, L"ParameterSetName", f, wbytes(f));
        set_str("second", hp, L"ParameterSetName", second[a], wbytes(second[a]));
        get_str("read", hp, L"ParameterSetName");
        static ULONG v32 = 32;
        G(pSet(hp, L"KEMSharedSecretLength", (UCHAR *)&v32, 4, 0));
        kst("kem-secret");
        G(pSet(hp, L"KEMCiphertextLength", (UCHAR *)&v32, 4, 0));
        kst("kem-ciphertext");
        G(pSet(hp, L"ObjectLength", (UCHAR *)&v32, 4, 0));
        kst("objlen");
        nl();
        pClose(hp, 0);
    }
    // ParameterSetName on algorithms that have none, and on pseudo-handles.
    static const WCHAR *nopset[] = {L"AES", L"SHA256", L"RSA", L"ECDH_P256", L"ECDSA_P256", L"RNG", L"HKDF"};
    for (unsigned i = 0; i < N(nopset); i++) {
        BH hn2 = open_alg(nopset[i], 0);
        if (!hn2)
            continue;
        line("setprop", "pset-other", nopset[i], 0);
        set_str("st", hn2, L"ParameterSetName", L"768", wbytes(L"768"));
        nl();
        pClose(hn2, 0);
    }
    static const ULONG_PTR pqh[] = {0x471, 0x481, 0x491, 0x4A1};
    for (unsigned i = 0; i < N(pqh); i++) {
        line("setprop", "pset-pseudo", 0, numx(pqh[i]));
        set_str("st", (BH)pqh[i], L"ParameterSetName", L"768", wbytes(L"768"));
        get_str("read", (BH)pqh[i], L"ParameterSetName");
        nl();
    }
}

// ------------------------------------------------------------ pseudo

static void pseudo_one(ULONG_PTR v) {
    line("pseudo", numx(v), 0, 0);
    static WCHAR nm[64];
    ULONG cb = PAT_U32;
    G(pGet((BH)v, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
    kst("name-st");
    if (ok())
        kwz("name", nm, cb / 2);
    int named = ok();
    get_dw("objlen", (BH)v, L"ObjectLength");
    if (named) {
        ULONG pcb = PAT_U32;
        G(pGet((BH)v, L"ProviderHandle", pbuf, 8, &pcb, 0));
        kst("prov-st");
        if (ok() && pcb == 8)
            ks("prov", ptrat(pbuf) == v ? "same-as-handle" : ptrat(pbuf) ? "other" : "null");
        G(pClose((BH)v, 0));
        kst("close");
        G(pGet((BH)v, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
        kst("after-close");
        G(pClose((BH)v, 1));
        kst("close-f1");
    }
    nl();
}

static void fam_pseudo(void) {
    if (!need_core("pseudo"))
        return;
    for (ULONG_PTR v = 0x1; v <= 0x501; v += 0x10)
        pseudo_one(v);
    static const ULONG_PTR odd[] = {0x2, 0x3, 0x8, 0xF, 0x10, 0x12, 0x20, 0x22, 0x41 | 0x100000000ull, 0x1001, 0xFFF1,
                                    0x10001};
    for (unsigned i = 0; i < N(odd); i++)
        pseudo_one(odd[i]);
}

// ------------------------------------------------------------ types

static __attribute__((aligned(16))) unsigned char obuf[4096 + 64];
static unsigned char secret16[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};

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

static void fam_types(void) {
    if (!need_core("types"))
        return;
    if (!pCreateHash || !pDestroyHash) {
        line("types", "skipped", 0, 0);
        out(" no-hash-exports\n");
        return;
    }
    BH ha = open_alg(L"SHA256", 0);
    if (!ha)
        return;
    ULONG olen = 0, cb = 0;
    G(pGet(ha, L"ObjectLength", (UCHAR *)&olen, 4, &cb, 0));
    line("types", "hash", 0, "objlen");
    kst("st");
    kd("v", olen);
    nl();
    // Provider-allocated hash object.
    BH hh = PAT_PTR;
    G(pCreateHash(ha, &hh, 0, 0, 0, 0, 0));
    line("types", "hash", 0, "provider");
    kst("st");
    kptr("out", hh);
    if (ok() && hh != PAT_PTR && hh) {
        kyn("align16", ((ULONG_PTR)hh & 15) == 0);
        kheap(hh);
        nl();
        line("types", "hash", 0, "props");
        get_dw("objlen", hh, L"ObjectLength");
        get_str("name", hh, L"AlgorithmName");
        get_dw("digest", hh, L"HashDigestLength");
        ULONG pcb = PAT_U32;
        G(pGet(hh, L"ProviderHandle", pbuf, 8, &pcb, 0));
        kst("prov-st");
        if (ok() && pcb == 8)
            ks("prov", ptrat(pbuf) == (ULONG_PTR)ha ? "same-as-alg" : ptrat(pbuf) == (ULONG_PTR)hh ? "same-as-hash" : "other");
        nl();
        line("types", "hash", 0, "wrong-function");
        G(pRand(hh, rb1, 16, 0));
        kst("genrandom");
        set_str("setmode", hh, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
        G(pDestroyHash(hh));
        kst("destroy");
        nl();
    } else
        nl();
    // Caller buffers.
    static const struct {
        const char *k;
        ULONG off;
        long delta;
    } bufs[] = {{"exact", 0, 0}, {"offset1", 1, 0}, {"offset8", 8, 0}, {"short1", 0, -1}, {"plus64", 0, 64},
                {"len0", 0, -100000}};
    for (unsigned i = 0; i < N(bufs); i++) {
        ULONG size = bufs[i].delta == -100000 ? 0 : (ULONG)((long)olen + bufs[i].delta);
        if (size > 4096)
            continue;
        fill(obuf, sizeof obuf, 0xCC);
        unsigned char *b = obuf + bufs[i].off;
        BH h = PAT_PTR;
        G(pCreateHash(ha, &h, b, size, 0, 0, 0));
        line("types", "hash-buffer", 0, bufs[i].k);
        kd("size", size);
        kst("st");
        kin("handle", h, b, size + 64);
        if (ok() && h != PAT_PTR && h) {
            ks("used", written(b, size, 0xCC));
            G(pDestroyHash(h));
            kst("destroy");
            unsigned z = 0;
            for (ULONG k = 0; k < size; k++)
                z += b[k] == 0;
            kd("zero-after", z);
            kd("cc-after", (long long)(size - changed_count(b, size, 0xCC)));
            ks("beyond", written(b + size, 32, 0xCC));
        }
        nl();
    }
    BH h = PAT_PTR;
    G(pCreateHash(ha, &h, 0, olen, 0, 0, 0));
    line("types", "hash-buffer", 0, "null-with-len");
    kst("st");
    kptr("out", h);
    nl();
    if (ok() && h != PAT_PTR && h)
        pDestroyHash(h);
    pClose(ha, 0);
    // Key objects.
    if (!pGenKey || !pDestroyKey)
        return;
    BH ka = open_alg(L"AES", 0);
    if (!ka)
        return;
    ULONG kolen = 0;
    G(pGet(ka, L"ObjectLength", (UCHAR *)&kolen, 4, &cb, 0));
    BH hk = PAT_PTR;
    G(pGenKey(ka, &hk, 0, 0, secret16, 16, 0));
    line("types", "key", 0, "provider");
    kd("alg-objlen", kolen);
    kst("st");
    kptr("out", hk);
    if (ok() && hk != PAT_PTR && hk) {
        kheap(hk);
        get_dw("keylen", hk, L"KeyLength");
        get_dw("block", hk, L"BlockLength");
        get_str("mode", hk, L"ChainingMode");
        get_dw("objlen", hk, L"ObjectLength");
        get_str("name", hk, L"AlgorithmName");
        set_str("setmode", hk, L"ChainingMode", L"ChainingModeECB", wbytes(L"ChainingModeECB"));
        get_str("mode-after", hk, L"ChainingMode");
        G(pRand(hk, rb1, 16, 0));
        kst("genrandom");
        G(pDestroyKey(hk));
        kst("destroy");
    }
    nl();
    if (kolen && kolen <= 4096) {
        fill(obuf, sizeof obuf, 0xCC);
        hk = PAT_PTR;
        G(pGenKey(ka, &hk, obuf, kolen, secret16, 16, 0));
        line("types", "key", 0, "buffer");
        kst("st");
        kin("handle", hk, obuf, kolen + 64);
        if (ok() && hk != PAT_PTR && hk) {
            G(pDestroyKey(hk));
            kst("destroy");
            kd("cc-after", (long long)(kolen - changed_count(obuf, kolen, 0xCC)));
            unsigned z = 0;
            for (ULONG k = 0; k < kolen; k++)
                z += obuf[k] == 0;
            kd("zero-after", z);
        }
        nl();
    }
    pClose(ka, 0);
}

// ------------------------------------------------------------ heap

static void fam_heap(void) {
    if (!need_core("heap"))
        return;
    static const WCHAR *algs[] = {L"AES", L"SHA256", L"RNG", L"RSA", L"ECDH_P256", L"PBKDF2"};
    for (unsigned i = 0; i < N(algs); i++) {
        BH h = open_alg(algs[i], 0);
        line("heap", "alg", algs[i], 0);
        kst("st");
        if (h) {
            kyn("align16", ((ULONG_PTR)h & 15) == 0);
            kheap(h);
            pClose(h, 0);
        }
        nl();
    }
    ULONG count = 0;
    ALG_ID_ *list = 0;
    G(pEnumA(0, &count, &list, 0));
    line("heap", "enum-buffer", 0, 0);
    kst("st");
    if (ok() && list) {
        kheap(list);
        pFree(list);
    }
    nl();
    PROV_NAME_ *pl = 0;
    G(pEnumP(L"AES", &count, &pl, 0));
    line("heap", "providers-buffer", 0, 0);
    kst("st");
    if (ok() && pl) {
        kheap(pl);
        pFree(pl);
    }
    nl();
}

// ------------------------------------------------------------ rng

static unsigned char *big_region;  // 1 MiB + 64 KiB, committed
static unsigned char *edge_page;   // one committed page followed by a reserved one

static void rand_case(const char *k, BH h, unsigned char *buf, ULONG len, ULONG flags, ULONG check) {
    if (buf && check)
        fill(buf, check, 0xA5);
    G(pRand(h, buf, len, flags));
    line("rng", k, 0, 0);
    kst("st");
    if (buf && check && !ge) {
        unsigned w = len < check ? len : check;
        ks("written", w ? wrote_random(buf, w, 0xA5) : "none");
        if (w) {
            unsigned t = w < 16 ? w : 16;
            kyn("tail", any_is_not(buf + w - t, t, 0xA5));
        }
        if (check > len)
            ks("beyond", written(buf + len, check - len, 0xA5));
    }
    nl();
}

static void fam_rng(void) {
    if (!need_core("rng"))
        return;
    rand_case("null-preferred", 0, rb1, 32, 2, 32);
    for (unsigned i = 0; i < 32; i++)
        rb2[i] = rb1[i];
    rand_case("null-preferred-again", 0, rb1, 32, 2, 32);
    line("rng", "preferred-differs", 0, 0);
    kyn("v", !bytes_eq(rb1, rb2, 32));
    nl();
    rand_case("null-noflag", 0, rb1, 32, 0, 32);
    BH r = open_alg(L"RNG", 0);
    line("rng", "open-rng", 0, 0);
    kst("st");
    nl();
    if (r) {
        rand_case("rng", r, rb1, 32, 0, 32);
        for (unsigned i = 0; i < 32; i++)
            rb2[i] = rb1[i];
        rand_case("rng-again", r, rb1, 32, 0, 32);
        line("rng", "rng-differs", 0, 0);
        kyn("v", !bytes_eq(rb1, rb2, 32));
        nl();
        rand_case("rng-preferred-flag", r, rb1, 32, 2, 32);
        rand_case("rng-entropy-flag", r, rb1, 32, 1, 32);
        rand_case("rng-flag4", r, rb1, 32, 4, 32);
        rand_case("rng-flag80000000", r, rb1, 32, 0x80000000u, 32);
        rand_case("rng-len0-null", r, 0, 0, 0, 0);
        rand_case("rng-len0-buf", r, rb1, 0, 0, 32);
    }
    rand_case("pseudo-rng", (BH)(ULONG_PTR)0x81, rb1, 32, 0, 32);
    rand_case("pseudo-rng-preferred", (BH)(ULONG_PTR)0x81, rb1, 32, 2, 32);
    BH a = open_alg(L"AES", 0);
    if (a) {
        rand_case("aes-handle", a, rb1, 32, 0, 32);
        pClose(a, 0);
    }
    BH s = open_alg(L"SHA256", 0);
    if (s) {
        rand_case("sha256-handle", s, rb1, 32, 0, 32);
        pClose(s, 0);
    }
    rand_case("pseudo-sha256", (BH)(ULONG_PTR)0x41, rb1, 32, 0, 32);
    rand_case("len0-null", 0, 0, 0, 2, 0);
    rand_case("len0-buf", 0, rb1, 0, 2, 32);
    rand_case("null-buf-len16", 0, 0, 16, 2, 0);
    rand_case("entropy-and-preferred", 0, rb1, 32, 3, 32);
    rand_case("flag6", 0, rb1, 32, 6, 32);
    rand_case("flag80000002", 0, rb1, 32, 0x80000002u, 32);
    rand_case("flag8", 0, rb1, 32, 8 | 2, 32);
    static const ULONG sizes[] = {1, 3, 255, 256, 257, 4096, 65536, 1 << 20};
    big_region = (unsigned char *)VirtualAlloc(0, (1 << 20) + 65536, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (big_region) {
        for (unsigned i = 0; i < N(sizes); i++)
            rand_case(num(sizes[i]), 0, big_region, sizes[i], 2, sizes[i]);
        fill(big_region, (1 << 20) + 32, 0xA5);
        G(pRand(0, big_region, 1 << 20, 2));
        line("rng", "1mib-beyond", 0, 0);
        kst("st");
        ks("beyond", written(big_region + (1 << 20), 32, 0xA5));
        nl();
        if (r) {
            rand_case("rng-1mib", r, big_region, 1 << 20, 0, 1 << 20);
        }
    }
    // A buffer 64 bytes before a reserved, uncommitted page.
    unsigned char *res = (unsigned char *)VirtualAlloc(0, 2 * 4096, MEM_RESERVE, PAGE_NOACCESS);
    if (res && VirtualAlloc(res, 4096, MEM_COMMIT, PAGE_READWRITE)) {
        edge_page = res;
        unsigned char *b = res + 4096 - 64;
        static const ULONG huge[] = {65, 4096, 0x10000000u, 0x80000000u, 0xFFFFFFFFu};
        for (unsigned i = 0; i < N(huge); i++) {
            fill(res, 4096, 0xA5);
            G(pRand(0, b, huge[i], 2));
            line("rng", "edge", 0, numx(huge[i]));
            kst("st");
            ks("last64", wrote_random(b, 64, 0xA5));
            ks("before", written(res, 4096 - 64, 0xA5));
            nl();
        }
    }
    static const WCHAR *others[] = {L"FIPS186DSARNG", L"DUALECRNG"};
    for (unsigned i = 0; i < N(others); i++) {
        BH o = open_alg(others[i], 0);
        line("rng", "open", others[i], 0);
        kst("st");
        nl();
        if (o) {
            rand_case("other", o, rb1, 32, 0, 32);
            for (unsigned j = 0; j < 32; j++)
                rb2[j] = rb1[j];
            rand_case("other-again", o, rb1, 32, 0, 32);
            line("rng", "other-differs", others[i], 0);
            kyn("v", !bytes_eq(rb1, rb2, 32));
            nl();
            pClose(o, 0);
        }
    }
    if (r)
        pClose(r, 0);
}

// ------------------------------------------------------------ fips

static void fam_fips(void) {
    if (have_core) {
        static BOOLEAN b;
        b = 0x5A;
        G(pFips(&b));
        line("fips", "mode", 0, 0);
        kst("st");
        kx("v", b);
        nl();
        G(pFips(0));
        line("fips", "null", 0, 0);
        kst("st");
        nl();
    } else {
        line("fips", "skipped", 0, 0);
        out(" no-bcrypt\n");
    }
    if (!pNtOpenKey || !pNtEnumValue || !pNtClose)
        return;
    static const WCHAR *keys[] = {L"\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Lsa\\FipsAlgorithmPolicy",
                                  L"\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Lsa"};
    for (unsigned k = 0; k < N(keys); k++) {
        UNICODE_STRING u;
        OBJECT_ATTRIBUTES o;
        us_(&u, keys[k]);
        oa(&o, 0, &u, 0x40);
        HANDLE hk = 0;
        G(pNtOpenKey(&hk, KEY_READ, &o));
        line("fips", "key", 0, k == 0 ? "policy" : "lsa");
        kst("st");
        nl();
        if (!ok())
            continue;
        if (k == 0) {
            for (ULONG i = 0; i < 64; i++) {
                ULONG len = 0;
                NTSTATUS s = pNtEnumValue(hk, i, 1 /* KeyValueFullInformation */, pbuf, sizeof pbuf, &len);
                if (s != 0)
                    break;
                ULONG type = u32at(pbuf + 4), doff = u32at(pbuf + 8), dlen = u32at(pbuf + 12),
                      nlen = u32at(pbuf + 16);
                line("fips", "policy-value", 0, 0);
                kwn("name", (const WCHAR *)(pbuf + 20), nlen / 2);
                kd("type", type);
                kd("len", dlen);
                if (type == 4 && dlen == 4)
                    kd("dword", u32at(pbuf + doff));
                nl();
            }
        } else if (pNtQueryValue) {
            static const WCHAR *vals[] = {L"FIPSAlgorithmPolicy", L"FipsAlgorithmPolicy"};
            for (unsigned v = 0; v < N(vals); v++) {
                UNICODE_STRING vn;
                us_(&vn, vals[v]);
                ULONG len = 0;
                G(pNtQueryValue(hk, &vn, 2 /* KeyValuePartialInformation */, pbuf, sizeof pbuf, &len));
                line("fips", "lsa-value", vals[v], 0);
                kst("st");
                if (ok()) {
                    kd("type", u32at(pbuf + 4));
                    kd("len", u32at(pbuf + 8));
                    if (u32at(pbuf + 4) == 4 && u32at(pbuf + 8) == 4)
                        kd("dword", u32at(pbuf + 12));
                }
                nl();
            }
        }
        pNtClose(hk);
    }
}

// ------------------------------------------------------------ freebuf

static void fam_freebuf(void) {
    if (!need_core("freebuf"))
        return;
    G((pFree(0), 0));
    line("freebuf", "null", 0, 0);
    kst("st");
    nl();
}

// ------------------------------------------------------------ cng

static HANDLE cng_sync, cng_async;

static NTSTATUS open_dev(HANDLE *h, const WCHAR *name, ULONG attrs, ACCESS_MASK access, ULONG share, ULONG options,
                         IO_STATUS_BLOCK *io) {
    UNICODE_STRING u;
    OBJECT_ATTRIBUTES o;
    us_(&u, name);
    oa(&o, 0, &u, attrs);
    return pNtOpenFile(h, access, &o, io, share, options);
}

static void kiosb(IO_STATUS_BLOCK *io) {
    if (io->Pointer == PAT_PTR)
        ks("iosb", "untouched");
    else {
        kx("iosb", (ULONG)io->Status);
        if (io->Information == 0x7777)
            ks("info", "untouched");
        else
            kd("info", (long long)io->Information);
    }
}

static void open_line(const char *k, const WCHAR *name, ULONG attrs, ACCESS_MASK access, ULONG share, ULONG options,
                      int show_access) {
    HANDLE h = PAT_PTR;
    IO_STATUS_BLOCK io;
    io.Pointer = PAT_PTR;
    io.Information = 0x7777;
    G(open_dev(&h, name, attrs, access, share, options, &io));
    line("cng", "open", 0, k);
    kst("st");
    kiosb(&io);
    kptr("out", h);
    if (ok() && h && h != PAT_PTR) {
        if (show_access && pNtQueryObject) {
            ULONG len = 0;
            NTSTATUS s = pNtQueryObject(h, 0 /* ObjectBasicInformation */, pbuf, 56, &len);
            if (s == 0)
                kx("granted", u32at(pbuf + 4));
        }
        pNtClose(h);
    }
    nl();
}

static void ioctl_line(const char *fam, const char *k, HANDLE h, ULONG code, void *in, ULONG inlen,
                       unsigned char *outb, ULONG outlen, ULONG check) {
    IO_STATUS_BLOCK io;
    io.Pointer = PAT_PTR;
    io.Information = 0x7777;
    if (outb && check)
        fill(outb, check, 0xA5);
    G(pNtIoctl(h, 0, 0, 0, &io, code, in, inlen, outb, outlen));
    line(fam, k, 0, 0);
    kx("code", code);
    kd("out", outlen);
    kst("st");
    kiosb(&io);
    if (outb && check && !ge) {
        unsigned w = outlen < check ? outlen : check;
        ks("written", w ? wrote_random(outb, w, 0xA5) : "none");
        if (w) {
            unsigned t = w < 16 ? w : 16;
            kyn("tail", any_is_not(outb + w - t, t, 0xA5));
        }
        if (check > outlen)
            ks("beyond", written(outb + outlen, check - outlen, 0xA5));
    }
    nl();
}

static int need_nt(const char *fam) {
    if (pNtOpenFile && pNtCreateFile && pNtIoctl && pNtClose)
        return 1;
    line(fam, "skipped", 0, 0);
    out(" no-ntdll-functions\n");
    return 0;
}

#define FAM "cng"
static void fam_cng(void) {
    if (!need_nt("cng"))
        return;
    const WCHAR *dev = L"\\Device\\CNG";
    open_line("sync-read", dev, 0, SYNCHRONIZE | FILE_READ_DATA, 3, FILE_SYNCHRONOUS_IO_NONALERT, 1);
    open_line("read-async", dev, 0, FILE_READ_DATA, 3, 0, 1);
    open_line("generic-read", dev, 0, GENERIC_READ, 0, 0, 1);
    open_line("generic-rw", dev, 0, GENERIC_READ | GENERIC_WRITE, 3, FILE_SYNCHRONOUS_IO_NONALERT, 1);
    open_line("access0", dev, 0, 0, 0, 0, 1);
    open_line("maximum", dev, 0, MAXIMUM_ALLOWED, 3, FILE_SYNCHRONOUS_IO_NONALERT, 1);
    open_line("write-sync", dev, 0, SYNCHRONIZE | FILE_WRITE_DATA, 3, FILE_SYNCHRONOUS_IO_NONALERT, 1);
    open_line("sync-alert", dev, 0, SYNCHRONIZE | FILE_READ_DATA, 3, 0x10 /* FILE_SYNCHRONOUS_IO_ALERT */, 0);
    open_line("directory", dev, 0, SYNCHRONIZE | FILE_READ_DATA, 3, 0x21, 0);
    open_line("non-directory", dev, 0, SYNCHRONIZE | FILE_READ_DATA, 3, 0x60, 0);
    open_line("share0", dev, 0, SYNCHRONIZE | FILE_READ_DATA, 0, FILE_SYNCHRONOUS_IO_NONALERT, 0);
    static const struct {
        const char *k;
        const WCHAR *n;
        ULONG attrs;
    } names[] = {{"lower-ci", L"\\Device\\cng", 0x40},  {"lower-cs", L"\\Device\\cng", 0},
                 {"upper-ci", L"\\DEVICE\\CNG", 0x40},  {"trailing", L"\\Device\\CNG\\", 0x40},
                 {"subpath", L"\\Device\\CNG\\x", 0x40}, {"dos", L"\\??\\CNG", 0x40},
                 {"global", L"\\GLOBAL??\\CNG", 0x40},  {"ksecdd", L"\\Device\\KsecDD", 0x40},
                 {"space", L"\\Device\\CNG ", 0x40}};
    for (unsigned i = 0; i < N(names); i++)
        open_line(names[i].k, names[i].n, names[i].attrs, SYNCHRONIZE | FILE_READ_DATA, 3, FILE_SYNCHRONOUS_IO_NONALERT,
                  0);
    for (ULONG disp = 0; disp <= 5; disp++) {
        UNICODE_STRING u;
        OBJECT_ATTRIBUTES o;
        us_(&u, dev);
        oa(&o, 0, &u, 0x40);
        HANDLE h = PAT_PTR;
        IO_STATUS_BLOCK io;
        io.Pointer = PAT_PTR;
        G(pNtCreateFile(&h, SYNCHRONIZE | FILE_READ_DATA, &o, &io, 0, 0, 3, disp, FILE_SYNCHRONOUS_IO_NONALERT, 0, 0));
        line("cng", "create-disposition", 0, num(disp));
        kst("st");
        kiosb(&io);
        nl();
        if (ok() && h && h != PAT_PTR)
            pNtClose(h);
    }
    SetLastError(0);
    HANDLE hw = CreateFileW(L"\\\\.\\CNG", GENERIC_READ, 3, 0, OPEN_EXISTING, 0, 0);
    line("cng", "win32-dos-name", 0, 0);
    kyn("opened", hw != INVALID_HANDLE_VALUE);
    kd("error", hw == INVALID_HANDLE_VALUE ? (long long)GetLastError() : 0);
    nl();
    if (hw != INVALID_HANDLE_VALUE)
        CloseHandle(hw);

    IO_STATUS_BLOCK io;
    G(open_dev(&cng_sync, dev, 0x40, SYNCHRONIZE | FILE_READ_DATA, 3, FILE_SYNCHRONOUS_IO_NONALERT, &io));
    if (!ok()) {
        cng_sync = 0;
        line("cng", "sync-handle", 0, 0);
        kst("st");
        nl();
        return;
    }
    HANDLE h = cng_sync;
    if (pNtQueryObject) {
        ULONG len = 0;
        G(pNtQueryObject(h, 1, objbuf, sizeof objbuf, &len));
        line("cng", "object-name", 0, 0);
        kst("st");
        if (ok())
            kwn("v", ((UNICODE_STRING *)objbuf)->Buffer, ((UNICODE_STRING *)objbuf)->Length / 2);
        nl();
        G(pNtQueryObject(h, 2, objbuf, sizeof objbuf, &len));
        line("cng", "object-type", 0, 0);
        kst("st");
        if (ok())
            kwn("v", ((UNICODE_STRING *)objbuf)->Buffer, ((UNICODE_STRING *)objbuf)->Length / 2);
        nl();
    }
    if (pNtQueryVolume) {
        io.Pointer = PAT_PTR;
        fill(pbuf, 16, 0xCC);
        G(pNtQueryVolume(h, &io, pbuf, 8, 4 /* FileFsDeviceInformation */));
        line("cng", "fs-device", 0, 0);
        kst("st");
        if (ok()) {
            kx("type", u32at(pbuf));
            kx("characteristics", u32at(pbuf + 4));
        }
        nl();
        G(pNtQueryVolume(h, &io, pbuf, 64, 1 /* FileFsVolumeInformation */));
        line("cng", "fs-volume", 0, 0);
        kst("st");
        nl();
    }
    if (pNtQueryFile) {
        static const struct {
            const char *k;
            ULONG cls, len;
        } q[] = {{"mode", 16, 4}, {"access", 8, 4}, {"standard", 5, 24}, {"position", 14, 8}, {"basic", 4, 40}};
        for (unsigned i = 0; i < N(q); i++) {
            io.Pointer = PAT_PTR;
            G(pNtQueryFile(h, &io, pbuf, q[i].len, q[i].cls));
            line("cng", "file-info", 0, q[i].k);
            kst("st");
            if (ok() && q[i].len == 4)
                kx("v", u32at(pbuf));
            nl();
        }
    }
    line("cng", "file-type", 0, 0);
    kd("v", GetFileType(h));
    nl();
    if (pNtReadFile && pNtWriteFile) {
        io.Pointer = PAT_PTR;
        fill(rb1, 16, 0xA5);
        G(pNtReadFile(h, 0, 0, 0, &io, rb1, 16, 0, 0));
        line("cng", "read", 0, 0);
        kst("st");
        kiosb(&io);
        ks("written", wrote_random(rb1, 16, 0xA5));
        nl();
        io.Pointer = PAT_PTR;
        G(pNtWriteFile(h, 0, 0, 0, &io, rb1, 16, 0, 0));
        line("cng", "write", 0, 0);
        kst("st");
        kiosb(&io);
        nl();
    }
    static unsigned char *buf;
    buf = (unsigned char *)VirtualAlloc(0, (1 << 20) + 65536, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!buf)
        return;
    static const ULONG lens[] = {0, 1, 16, 48, 64, 256, 4096, 65536, 1 << 20};
    static const ULONG codes[] = {IOCTL_KSEC_RNG, IOCTL_KSEC_RNG_REKEY};
    for (unsigned c = 0; c < N(codes); c++)
        for (unsigned i = 0; i < N(lens); i++)
            ioctl_line(FAM, "ioctl", h, codes[c], 0, 0, buf, lens[i], lens[i] + 32);
    for (unsigned c = 0; c < N(codes); c++) {
        ioctl_line(FAM, "ioctl-a", h, codes[c], 0, 0, buf, 48, 48);
        for (unsigned j = 0; j < 48; j++)
            rb2[j] = buf[j];
        ioctl_line(FAM, "ioctl-b", h, codes[c], 0, 0, buf, 48, 48);
        line("cng", "ioctl-differs", 0, numx(codes[c]));
        kyn("v", !bytes_eq(buf, rb2, 48));
        nl();
    }
    static unsigned char in16[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
    ioctl_line(FAM, "ioctl-input16", h, IOCTL_KSEC_RNG, in16, 16, buf, 16, 16);
    ioctl_line(FAM, "ioctl-input-only", h, IOCTL_KSEC_RNG, in16, 16, 0, 0, 0);
    ioctl_line(FAM, "ioctl-null-out16", h, IOCTL_KSEC_RNG, 0, 0, 0, 16, 0);
    ioctl_line(FAM, "ioctl-input-len-no-buf", h, IOCTL_KSEC_RNG, 0, 16, buf, 16, 16);
    // A read-only output buffer: this module's own PE header page.
    ioctl_line(FAM, "ioctl-readonly-out", h, IOCTL_KSEC_RNG, 0, 0, (unsigned char *)GetModuleHandleW(0), 16, 0);
    G(pNtIoctl(h, 0, 0, 0, 0, IOCTL_KSEC_RNG, 0, 0, buf, 16));
    line("cng", "ioctl-null-iosb", 0, 0);
    kst("st");
    nl();
    static const ULONG variants[] = {0x390005, 0x390006, 0x390007, 0x394004, 0x398004, 0x39C004};
    for (unsigned i = 0; i < N(variants); i++)
        ioctl_line(FAM, "ioctl-variant", h, variants[i], 0, 0, buf, 16, 16);
    if (pNtFsctl) {
        io.Pointer = PAT_PTR;
        fill(buf, 16, 0xA5);
        G(pNtFsctl(h, 0, 0, 0, &io, IOCTL_KSEC_RNG, 0, 0, buf, 16));
        line("cng", "fsctl-rng", 0, 0);
        kst("st");
        kiosb(&io);
        ks("written", wrote_random(buf, 16, 0xA5));
        nl();
    }
    // An asynchronous handle: the status, then the event.
    G(open_dev(&cng_async, dev, 0x40, FILE_READ_DATA, 3, 0, &io));
    line("cng", "async-handle", 0, 0);
    kst("st");
    nl();
    if (ok()) {
        HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
        io.Pointer = PAT_PTR;
        fill(buf, 16, 0xA5);
        G(pNtIoctl(cng_async, ev, 0, 0, &io, IOCTL_KSEC_RNG, 0, 0, buf, 16));
        line("cng", "async-ioctl", 0, 0);
        kst("st");
        DWORD w = WaitForSingleObject(ev, 2000);
        kd("event-wait", w);
        kiosb(&io);
        ks("written", wrote_random(buf, 16, 0xA5));
        nl();
        io.Pointer = PAT_PTR;
        G(pNtIoctl(cng_async, 0, 0, 0, &io, IOCTL_KSEC_RNG, 0, 0, buf, 16));
        line("cng", "async-ioctl-no-event", 0, 0);
        kst("st");
        kd("handle-wait", WaitForSingleObject(cng_async, 2000));
        kiosb(&io);
        nl();
        CloseHandle(ev);
    }
    VirtualFree(buf, 0, MEM_RELEASE);
}

#undef FAM
#define FAM "cng-other"
static void fam_cng_other(void) {
    if (!need_nt("cng-other"))
        return;
    static unsigned char o16[64];
    IO_STATUS_BLOCK io;
    HANDLE hnull = 0;
    G(open_dev(&hnull, L"\\Device\\Null", 0x40, SYNCHRONIZE | FILE_READ_DATA, 3, FILE_SYNCHRONOUS_IO_NONALERT, &io));
    line("cng-other", "null-device-open", 0, 0);
    kst("st");
    nl();
    if (ok()) {
        ioctl_line(FAM, "null-device", hnull, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
        pNtClose(hnull);
    }
    static WCHAR self[MAX_PATH];
    GetModuleFileNameW(0, self, MAX_PATH);
    HANDLE hf = CreateFileW(self, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (hf != INVALID_HANDLE_VALUE) {
        ioctl_line(FAM, "disk-file", hf, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
        ioctl_line(FAM, "disk-file-fs-code", hf, 0x90000 /* FSCTL_* style, device 9 */, 0, 0, o16, 16, 16);
        CloseHandle(hf);
    }
    HANDLE so = GetStdHandle(STD_OUTPUT_HANDLE);
    line("cng-other", "stdout-type", 0, 0);
    kd("v", GetFileType(so));
    nl();
    ioctl_line(FAM, "stdout", so, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    ioctl_line(FAM, "event", ev, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
    CloseHandle(ev);
    ioctl_line(FAM, "null-handle", 0, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
    ioctl_line(FAM, "invalid-handle", (HANDLE)(ULONG_PTR)0x123454, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
    ioctl_line(FAM, "current-process", (HANDLE)(LONG_PTR)-1, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
    HANDLE hk = 0;
    G(open_dev(&hk, L"\\Device\\KsecDD", 0x40, SYNCHRONIZE | FILE_READ_DATA, 3, FILE_SYNCHRONOUS_IO_NONALERT, &io));
    line("cng-other", "ksecdd-open", 0, 0);
    kst("st");
    nl();
    if (ok()) {
        ioctl_line(FAM, "ksecdd", hk, IOCTL_KSEC_RNG, 0, 0, o16, 16, 16);
        pNtClose(hk);
    }
}

#undef FAM

// The other FILE_DEVICE_KSEC function codes, every method, on the
// asynchronous handle: a call that pends is cancelled at once.
static ULONG sweep_st[256];
static ULONG_PTR sweep_info[256];

static void fam_cng_sweep(void) {
    if (!need_nt("cng-sweep"))
        return;
    if (!cng_async) {
        line("cng-sweep", "skipped", 0, 0);
        out(" no-async-handle\n");
        return;
    }
    static unsigned char o64[64];
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    for (ULONG i = 0; i < 256; i++) {
        ULONG code = 0x390000u | (i >> 2) << 2 | (i & 3);
        // functions 0..63 in bits 2..7, method in bits 0..1
        code = 0x390000u | ((i >> 2) << 2) | (i & 3);
        IO_STATUS_BLOCK io;
        io.Pointer = PAT_PTR;
        io.Information = 0;
        ResetEvent(ev);
        G(pNtIoctl(cng_async, ev, 0, 0, &io, code, 0, 0, o64, 64));
        if (!ge && (ULONG)gs == ST_PENDING) {
            CancelIoEx(cng_async, 0);
            WaitForSingleObject(ev, 1000);
        }
        sweep_st[i] = ge ? 0xEEEE0000u | (ge & 0xFFFF) : (ULONG)gs;
        sweep_info[i] = io.Pointer == PAT_PTR ? (ULONG_PTR)-1 : io.Information;
    }
    CloseHandle(ev);
    // The most common status, then every code that differs.
    ULONG common = sweep_st[0];
    unsigned best = 0;
    for (unsigned i = 0; i < 256; i++) {
        unsigned c = 0;
        for (unsigned j = 0; j < 256; j++)
            c += sweep_st[j] == sweep_st[i];
        if (c > best) {
            best = c;
            common = sweep_st[i];
        }
    }
    line("cng-sweep", "common", 0, 0);
    kx("st", common);
    kd("count", best);
    nl();
    for (unsigned i = 0; i < 256; i++) {
        if (sweep_st[i] == common)
            continue;
        ULONG code = 0x390000u | ((i >> 2) << 2) | (i & 3);
        line("cng-sweep", numx(code), 0, 0);
        kx("st", sweep_st[i]);
        if (sweep_info[i] == (ULONG_PTR)-1)
            ks("iosb", "untouched");
        else
            kd("info", (long long)sweep_info[i]);
        nl();
    }
}

// ------------------------------------------------------------ close

static void fam_close(void) {
    if (!need_core("close"))
        return;
    G(pClose(0, 0));
    line("close", "null", 0, 0);
    kst("st");
    nl();
    BH h = open_alg(L"AES", 0);
    if (h) {
        G(pClose(h, 1));
        line("close", "flags1", 0, 0);
        kst("st");
        int closed = ok();
        if (!closed) {
            G(pClose(h, 0x80000000u));
            kst("flags80000000");
            closed = ok();
        }
        if (!closed) {
            G(pClose(h, 0));
            kst("flags0");
        }
        nl();
    }
    zero(garbage, sizeof garbage);
    G(pClose((BH)garbage, 0));
    line("close", "zeroed-block", 0, 0);
    kst("st");
    nl();
    fill(garbage, sizeof garbage, 0x41);
    G(pClose((BH)garbage, 0));
    line("close", "filled-block", 0, 0);
    kst("st");
    nl();
    if (edge_page) {
        G(pClose((BH)(edge_page + 4096), 0));
        line("close", "unmapped", 0, 0);
        kst("st");
        nl();
        ULONG cb = PAT_U32;
        G(pGet((BH)(edge_page + 4096), L"ObjectLength", pbuf, 4, &cb, 0));
        line("props-neg", "unmapped", 0, 0);
        kst("st");
        nl();
        G(pRand((BH)(edge_page + 4096), rb1, 16, 0));
        line("rng", "unmapped-handle", 0, 0);
        kst("st");
        nl();
    }
}

// ------------------------------------------------------------ hazard

static void fam_hazard(void) {
    if (!need_core("hazard"))
        return;
    BH h = open_alg(L"AES", 0);
    if (h) {
        G(pClose(h, 0));
        line("hazard", "close", 0, 0);
        kst("st");
        ULONG cb = PAT_U32;
        G(pGet(h, L"ObjectLength", pbuf, 4, &cb, 0));
        kst("get-after-close");
        nl();
    }
    BH r = open_alg(L"RNG", 0);
    if (r) {
        pClose(r, 0);
        G(pRand(r, rb1, 16, 0));
        line("hazard", "rng-after-close", 0, 0);
        kst("st");
        nl();
    }
    if (pCreateHash && pHashData && pDestroyHash) {
        BH a = open_alg(L"SHA256", 0);
        BH hh = 0;
        if (a) {
            G(pCreateHash(a, &hh, 0, 0, 0, 0, 0));
            line("hazard", "hash-outlives-alg", 0, 0);
            kst("create");
            if (ok()) {
                G(pClose(a, 0));
                kst("close-alg");
                G(pHashData(hh, secret16, 3, 0));
                kst("hashdata");
                G(pDestroyHash(hh));
                kst("destroy");
            } else
                pClose(a, 0);
            nl();
        }
    }
    // BCryptCloseAlgorithmProvider on a hash and on a key handle.
    if (pCreateHash && pDestroyHash) {
        BH a = open_alg(L"SHA256", 0);
        BH hh = 0;
        if (a) {
            G(pCreateHash(a, &hh, 0, 0, 0, 0, 0));
            line("hazard", "closealg-on-hash", 0, 0);
            kst("create");
            if (ok()) {
                G(pClose(hh, 0));
                kst("closealg");
                if (!ok()) {
                    G(pDestroyHash(hh));
                    kst("destroy");
                }
            }
            nl();
            pClose(a, 0);
        }
    }
    if (pGenKey && pDestroyKey) {
        BH a = open_alg(L"AES", 0);
        BH hk = 0;
        if (a) {
            G(pGenKey(a, &hk, 0, 0, secret16, 16, 0));
            line("hazard", "closealg-on-key", 0, 0);
            kst("create");
            if (ok()) {
                G(pClose(hk, 0));
                kst("closealg");
                if (!ok()) {
                    G(pDestroyKey(hk));
                    kst("destroy");
                }
            }
            nl();
            pClose(a, 0);
        }
    }
    h = open_alg(L"AES", 0);
    if (h) {
        pClose(h, 0);
        G(pClose(h, 0));
        line("hazard", "double-close", 0, 0);
        kst("st");
        nl();
    }
}

// ------------------------------------------------------------ the 26100 re-base families (D588 item 4)

/// refuse: what a refused property writes to *pcbResult, with a NULL
/// buffer, a 4-byte buffer (and whether it was written) and length 0.
static void fam_refuse(void) {
    if (!need_core("refuse"))
        return;
    static const WCHAR *algs[] = {L"ML-KEM", L"ML-DSA", L"Composite-ML-KEM", L"Composite-ML-DSA", L"AES", L"SHA3-256"};
    static const WCHAR *names[] = {L"ObjectLength", L"KeyLength", L"ParameterSetName", L"NoSuchProperty"};
    for (unsigned a = 0; a < N(algs); a++) {
        BH h = open_alg(algs[a], 0);
        if (!h) {
            line("refuse", 0, algs[a], "open");
            kst("st");
            nl();
            continue;
        }
        for (unsigned i = 0; i < N(names); i++) {
            line("refuse", 0, algs[a], 0);
            out("-");
            put_name(names[i], wlen(names[i]));
            ULONG cb = PAT_U32;
            G(pGet(h, names[i], 0, 0, &cb, 0));
            kstcb("null", cb);
            cb = PAT_U32;
            fill(pbuf, 16, 0xCC);
            G(pGet(h, names[i], pbuf, 4, &cb, 0));
            kstcb("buf4", cb);
            ks("buf4-written", written(pbuf, 16, 0xCC));
            cb = PAT_U32;
            G(pGet(h, names[i], pbuf, 0, &cb, 0));
            kstcb("buf0", cb);
            nl();
        }
        pClose(h, 0);
    }
    static const ULONG_PTR pqh[] = {0x471, 0x481, 0x491, 0x4A1};
    for (unsigned i = 0; i < N(pqh); i++) {
        line("refuse", "pseudo", 0, numx(pqh[i]));
        ULONG cb = PAT_U32;
        G(pGet((BH)pqh[i], L"ObjectLength", 0, 0, &cb, 0));
        kstcb("null", cb);
        cb = PAT_U32;
        G(pGet((BH)pqh[i], L"ObjectLength", pbuf, 4, &cb, 0));
        kstcb("buf4", cb);
        nl();
    }
}

static __attribute__((aligned(16))) unsigned char bbuf[8192 + 1024 + 64];
static unsigned bb_records, bb_clean;

static int is_kdf(const WCHAR *alg) {
    static const WCHAR *kdf[] = {L"SP800_108_CTR_HMAC", L"SP800_56A_CONCAT", L"PBKDF2", L"CAPI_KDF",
                                 L"TLS1_1_KDF",         L"TLS1_2_KDF",       L"HKDF"};
    for (unsigned i = 0; i < N(kdf); i++)
        if (weq(alg, kdf[i]))
            return 1;
    return 0;
}

/// One successful property read into buffers 16, 64, 256 and 1024 bytes
/// larger than its size, each inside a 0xCC fill. A record prints when any
/// read differs from (success, the size, nothing changed past the value or
/// past the buffer), or when `always`: "e<extra>=<status>:<size>:<changed
/// past the value inside the buffer>:<changed in the 64 bytes past the
/// buffer>". Byte values never print.
static void bigbuf_one(const char *tag, const WCHAR *alg, BH h, unsigned pi, int always) {
    ULONG qcb = PAT_U32;
    G(pGet(h, props[pi].name, 0, 0, &qcb, 0));
    if (!ok() || qcb == PAT_U32 || qcb > 8192)
        return;
    static const ULONG extra[] = {16, 64, 256, 1024};
    ULONG st[4], cb[4], in[4], past[4];
    DWORD ex[4];
    int any = 0;
    for (unsigned i = 0; i < N(extra); i++) {
        ULONG len = qcb + extra[i];
        fill(bbuf, sizeof bbuf, 0xCC);
        ULONG rcb = PAT_U32;
        G(pGet(h, props[pi].name, bbuf, len, &rcb, 0));
        st[i] = (ULONG)gs;
        ex[i] = ge;
        cb[i] = rcb;
        in[i] = changed_count(bbuf + qcb, extra[i], 0xCC);
        past[i] = changed_count(bbuf + len, 64, 0xCC);
        if (ex[i] || st[i] != 0 || rcb != qcb || in[i] || past[i])
            any = 1;
    }
    bb_records++;
    if (!any)
        bb_clean++;
    if (!any && !always)
        return;
    line("bigbuf", tag, alg, 0);
    out("-");
    put_name(props[pi].name, wlen(props[pi].name));
    kd("size", qcb);
    for (unsigned i = 0; i < N(extra); i++) {
        out(" e");
        dec(extra[i]);
        out("=");
        if (ex[i]) {
            out("exc:");
            hex(ex[i]);
        } else {
            hex(st[i]);
        }
        out(":");
        if (cb[i] == PAT_U32)
            out("untouched");
        else
            dec(cb[i]);
        out(":");
        dec(in[i]);
        out(":");
        dec(past[i]);
    }
    nl();
}

static void fam_bigbuf(void) {
    if (!need_core("bigbuf"))
        return;
    bb_records = bb_clean = 0;
    for (unsigned i = 0; i < nalg; i++) {
        BH h = open_alg(alg_name[i], 0);
        if (h) {
            for (unsigned p = 0; p < N(props); p++)
                bigbuf_one("alg", alg_name[i], h, p, p == 1 && is_kdf(alg_name[i]));
            pClose(h, 0);
        }
        if (alg_class[i] == 2 /* BCRYPT_HASH_INTERFACE */) {
            BH hm = open_alg(alg_name[i], 8);
            if (hm) {
                for (unsigned p = 0; p < N(props); p++)
                    bigbuf_one("hmac", alg_name[i], hm, p, 0);
                pClose(hm, 0);
            }
        }
    }
    line("bigbuf", "summary", 0, 0);
    kd("records", bb_records);
    kd("clean", bb_clean);
    nl();
}

/// pseudo-wide: 0x511 to 0x2001 in steps of 0x10; each value not
/// STATUS_INVALID_HANDLE prints, then a summary.
static void fam_pseudo_wide(void) {
    if (!need_core("pseudo-wide"))
        return;
    unsigned n = 0, invalid = 0;
    for (ULONG_PTR v = 0x511; v <= 0x2001; v += 0x10) {
        static WCHAR nm[64];
        ULONG cb = PAT_U32;
        n++;
        G(pGet((BH)v, L"AlgorithmName", (UCHAR *)nm, sizeof nm - 2, &cb, 0));
        if (!ge && (ULONG)gs == 0xC0000008u) {
            invalid++;
            continue;
        }
        line("pseudo-wide", numx(v), 0, 0);
        kst("name-st");
        if (ok())
            kwz("name", nm, cb / 2);
        get_dw("objlen", (BH)v, L"ObjectLength");
        nl();
    }
    line("pseudo-wide", "summary", 0, 0);
    kx("first", 0x511);
    kx("last", 0x2001);
    kx("step", 0x10);
    kd("values", n);
    kd("invalid-handle", invalid);
    nl();
}

/// rng2: BCryptGenRandom with a NULL handle and one flag bit at a time.
static void fam_rng2(void) {
    if (!need_core("rng2"))
        return;
    static const ULONG fl[] = {8, 1, 0x80000000u, 4, 0x10, 0x40000000u};
    for (unsigned i = 0; i < N(fl); i++) {
        fill(rb1, 32, 0xCC);
        G(pRand(0, rb1, 32, fl[i]));
        line("rng2", "null", 0, numx(fl[i]));
        kst("st");
        ks("written", wrote_random(rb1, 32, 0xCC));
        nl();
    }
}

// ------------------------------------------------------------ main

void entry(void) {
    out("m9 bcrypt probe: start\n");
    load_ntdll();
    static const struct {
        const char *name;
        void (*fn)(void);
    } fams[] = {{"handles", fam_handles}, {"enum", fam_enum},       {"providers", fam_providers},
                {"open", fam_open},       {"props", fam_props},     {"setprop", fam_setprop},
                {"pseudo", fam_pseudo},   {"types", fam_types},     {"heap", fam_heap},
                {"rng", fam_rng},         {"fips", fam_fips},       {"freebuf", fam_freebuf},
                {"cng", fam_cng},         {"cng-other", fam_cng_other}, {"cng-sweep", fam_cng_sweep},
                {"refuse", fam_refuse},   {"bigbuf", fam_bigbuf},   {"pseudo-wide", fam_pseudo_wide},
                {"rng2", fam_rng2},       {"close", fam_close},     {"hazard", fam_hazard}};
    for (unsigned i = 0; i < N(fams); i++)
        if (!fam(fams[i].name, fams[i].fn))
            break;
    if (cng_sync && pNtClose)
        pNtClose(cng_sync);
    if (cng_async && pNtClose)
        pNtClose(cng_async);
    out("m9 bcrypt probe: done\n");
    ExitProcess(0);
}
