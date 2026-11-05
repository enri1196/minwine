// M8b Task 21 (D184) native-Windows observation probe: ucrtbase's documented
// _dnorm/_fdnorm (and _o__dnorm) and its undocumented _except1/_o__except1. No
// CRT is linked; ucrtbase.dll is loaded by name and its exports are found with
// GetProcAddress. The probe holds no expected values and makes no verdicts.
// Build instructions and evidence limits are in README.md.
//
// _dnorm/_fdnorm: prototypes from Microsoft's corecrt_math.h (UCRT mirror,
// huangqinjin/ucrt): short __cdecl _dnorm(unsigned short *) over 4 words,
// short __cdecl _fdnorm(unsigned short *) over 2 words, little-endian (the high
// word last). Inputs: the single-bit and 2^k-1 subnormals and the special
// values of tests/guest-progs/math_dexp_dnorm.c, plus a few more patterns.
//
// _except1/_o__except1: no Microsoft prototype exists. The signature used is
// D184's, taken from Wine's export description and unverified on Windows:
// double __cdecl _except1(unsigned long flags, int op, double arg,
// double result, unsigned long cw, void *unknown). The probe first dumps the
// export address, its RVA and the first256 code bytes. Original groups retain
// the ad8876b inputs of math_except1.c and math_except1_windows.c; D188 NEXT
// groups append unverified flag/mask, operation and mutation observations.
//
// Every probed export runs in its own child process (--part N), so a crash that
// SEH cannot catch ends only that child and the parent still reaches END; the
// parent prints each child's exit code in a CHILD line.
#include <windows.h>
#include <stddef.h>
#include <xmmintrin.h>

void *__cdecl memset(void *d, int c, size_t n);
void *__cdecl memcpy(void *d, const void *s, size_t n);
#if defined(_MSC_VER)
#pragma function(memset, memcpy)
// MSVC references _fltused whenever floating point is used; the CRT defines it.
int _fltused = 0;
#endif
void *__cdecl memset(void *d, int c, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    while (n--) *p++ = (unsigned char)c;
    return d;
}
void *__cdecl memcpy(void *d, const void *s, size_t n) {
    volatile unsigned char *p = (volatile unsigned char *)d;
    const unsigned char *q = (const unsigned char *)s;
    while (n--) *p++ = *q++;
    return d;
}

// ---- line output: one WriteFile per line, so parent and child lines stay whole.
static char g_line[1024];
static unsigned g_len;
static void ch(char c) {
    if (g_len < sizeof g_line - 16) g_line[g_len++] = c;
}
static void str(const char *s) {
    while (*s) ch(*s++);
}
static void dec(unsigned long long v) {
    char b[24];
    int n = 24;
    do b[--n] = (char)('0' + v % 10), v /= 10;
    while (v);
    while (n < 24) ch(b[n++]);
}
static void sdec(long long v) {
    if (v < 0) ch('-'), v = -v;
    dec((unsigned long long)v);
}
static void hex(unsigned long long v, unsigned digits) {
    char b[16];
    int n = 16;
    do b[--n] = "0123456789abcdef"[v & 15], v >>= 4;
    while (v || 16 - n < (int)digits);
    while (n < 16) ch(b[n++]);
}
static void endl(void) {
    DWORD w;
    g_line[g_len++] = '\n';
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), g_line, g_len, &w, NULL);
    g_len = 0;
}
static void kv_dec(const char *k, long long v) {
    ch(' '), str(k), ch('='), sdec(v);
}
static void kv_hex(const char *k, unsigned long long v, unsigned digits) {
    ch(' '), str(k), ch('='), hex(v, digits);
}
static void bytes(const unsigned char *p, unsigned n) {
    for (unsigned i = 0; i < n; i++) hex(p[i], 2);
}
static void wide_name(const WCHAR *p, DWORD n, int basename) {
    DWORD start = 0;
    if (basename)
        for (DWORD i = 0; i < n; i++)
            if (p[i] == L'\\' || p[i] == L'/') start = i + 1;
    for (DWORD i = start; i < n; i++) {
        if (p[i] >= 0x20 && p[i] < 0x7f) ch((char)p[i]);
        else str("\\u"), hex(p[i], 4);
    }
}
static void module_path(const char *label, HMODULE m) {
    WCHAR p[MAX_PATH + 1];
    DWORD n = m ? GetModuleFileNameW(m, p, MAX_PATH) : 0;
    str("MODULE "), str(label), kv_dec("loaded", m != NULL), kv_hex("base", (ULONG_PTR)m, 16), str(" path=[");
    wide_name(p, n < MAX_PATH ? n : MAX_PATH, 0);
    ch(']'), endl();
}
// The module that contains an address (its base name) and the offset into it.
static void owner(const char *prefix, const void *a) {
    HMODULE m = NULL;
    WCHAR p[MAX_PATH + 1];
    DWORD n = 0;
    if (a && GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                (LPCWSTR)a, &m))
        n = GetModuleFileNameW(m, p, MAX_PATH);
    ch(' '), str(prefix), str("owner=[");
    wide_name(p, n < MAX_PATH ? n : MAX_PATH, 1);
    ch(']');
    ch(' '), str(prefix), str("owner_rva="), hex(m ? (ULONG_PTR)a - (ULONG_PTR)m : 0, 8);
}

// ---- guarded direct reads of our own process memory (no ReadProcessMemory).
static int readable(const void *p, SIZE_T n) {
    MEMORY_BASIC_INFORMATION mbi;
    const unsigned char *a = (const unsigned char *)p;
    while (n) {
        if (!VirtualQuery(a, &mbi, sizeof mbi)) return 0;
        if (mbi.State != MEM_COMMIT || (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) || !mbi.Protect) return 0;
        SIZE_T room = (SIZE_T)((const unsigned char *)mbi.BaseAddress + mbi.RegionSize - a);
        if (room >= n) return 1;
        a += room, n -= room;
    }
    return 1;
}
static int copy_guarded(void *d, const void *s, SIZE_T n) {
    if (!s || !readable(s, n)) return 0;
    int ok = 0;
    __try {
        memcpy(d, s, n);
        ok = 1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return ok;
}

// ---- ucrtbase entry points (x64: __cdecl is the only convention).
typedef short(__cdecl *norm_fn)(unsigned short *);
typedef double(__cdecl *except1_fn)(unsigned long, int, double, double, unsigned long, void *);
typedef int *(__cdecl *errno_fn)(void);
typedef unsigned(__cdecl *fpstat_fn)(void);
struct p_exception {
    int type;
    char *name;
    double arg1, arg2, retval;
};
typedef int(__cdecl *matherr_fn)(struct p_exception *);
typedef void(__cdecl *setmatherr_fn)(matherr_fn);

static HMODULE g_ucrt;
static int *g_app_errno, *g_os_errno;
static fpstat_fn g_clearfp, g_statusfp;

static union bits64 {
    double d;
    unsigned long long u;
} g_conv;
static double from_bits(unsigned long long u) {
    g_conv.u = u;
    return g_conv.d;
}
static unsigned long long to_bits(double d) {
    g_conv.d = d;
    return g_conv.u;
}

static DWORD g_exception;
static int capture(EXCEPTION_POINTERS *ep) {
    g_exception = ep->ExceptionRecord->ExceptionCode;
    return EXCEPTION_EXECUTE_HANDLER;
}

// The state before every probed call: ucrtbase's _clearfp (x87 and SSE flags),
// then the case's MXCSR, then the errno sentinels.
static void prepare(unsigned mxcsr_before) {
    if (g_clearfp) {
        __try {
            g_clearfp();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    _mm_setcsr(mxcsr_before);
    // When _errno and _o__errno return one location, only the 71 sentinel is written.
    if (g_os_errno && g_os_errno != g_app_errno) *g_os_errno = 74;
    if (g_app_errno) *g_app_errno = 71;
}
// The state after: MXCSR, then _statusfp, then errno; MXCSR is then restored.
static void observe_after(void) {
    unsigned after = _mm_getcsr();
    unsigned sf = 0xffffffffu;
    DWORD sf_exc = 0;
    if (g_statusfp) {
        __try {
            sf = g_statusfp();
        } __except (sf_exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    _mm_setcsr(0x1f80);
    kv_hex("mxcsr_after", after, 4), kv_hex("statusfp", sf, 8);
    if (sf_exc) kv_hex("statusfp_exception", sf_exc, 8);
    if (g_app_errno) kv_dec("errno", *g_app_errno);
    else str(" errno=na");
    if (g_os_errno && g_os_errno == g_app_errno) str(" o_errno=same");
    else if (g_os_errno) kv_dec("o_errno", *g_os_errno);
    else str(" o_errno=na");
}

// ---- _dnorm / _fdnorm / _o__dnorm
static void norm_call(const char *name, norm_fn f, unsigned words, unsigned long long in, unsigned before) {
    static unsigned short cell[6];
    for (unsigned k = 0; k < 6; k++) cell[k] = 0xa5a5;
    for (unsigned k = 0; k < words; k++) cell[1 + k] = (unsigned short)(in >> (16 * k));
    g_exception = 0;
    prepare(before);
    short ret = 0x7fff;
    __try {
        ret = f(cell + 1);
    } __except (capture(GetExceptionInformation())) {
    }
    unsigned long long out = 0;
    for (unsigned k = 0; k < words; k++) out |= (unsigned long long)cell[1 + k] << (16 * k);
    str("NORM "), str(name), kv_hex("in", in, words * 4), kv_hex("mxcsr_before", before, 4);
    kv_dec("ret", ret), kv_hex("out", out, words * 4);
    str(" cells=");
    for (unsigned k = 0; k < 6; k++) {
        if (k) ch(',');
        hex(cell[k], 4);
    }
    observe_after();
    kv_hex("exception", g_exception, 8);
    endl();
}

static const unsigned long long k_norm64[] = {
    // tests/guest-progs/math_dexp_dnorm.c specials
    0x0000000000000000ull, 0x8000000000000000ull, 0x0010000000000000ull, 0x3ff0000000000000ull,
    0x7fefffffffffffffull, 0x7ff0000000000000ull, 0xfff0000000000000ull, 0x7ff8000000000000ull,
    0x7ff0000000000001ull,
    // more normals, subnormals (smallest, largest, interior) and NaNs
    0xbff8000000000000ull, 0x4004000000000000ull, 0x8010000000000000ull, 0x0000000000000001ull,
    0x8000000000000001ull, 0x0000000000000002ull, 0x0000000000000003ull, 0x0000000080000000ull,
    0x000123456789abcdull, 0x0008000000000000ull, 0x000fffffffffffffull, 0x800fffffffffffffull,
    0xfff8000000000000ull, 0x7ff8000000000123ull, 0x7ff7ffffffffffffull,
};
static const unsigned long k_norm32[] = {
    // tests/guest-progs/math_dexp_dnorm.c fspecials, then zeros, subnormals and NaNs
    0x00800000u, 0x3f800000u, 0x7f7fffffu, 0x7f800000u, 0xff800000u, 0x7fc00000u, 0x7f800001u,
    0x00000000u, 0x80000000u, 0xbfc00000u, 0x80800000u, 0x00000001u, 0x80000001u, 0x00000002u,
    0x00000003u, 0x00012345u, 0x00400000u, 0x007fffffu, 0x807fffffu, 0xffc00000u, 0x7fc00123u,
};
// MXCSR starts for the listed values: default; all sticky flags set; DAZ and FTZ.
static const unsigned k_norm_befores[] = {0x1f80, 0x1fbf, 0x9fc0};

static void run_norm(const char *name, norm_fn f, unsigned words) {
    if (!f) {
        str("NORM "), str(name), str(" export=0"), endl();
        return;
    }
    unsigned bits = words == 4 ? 52 : 23;
    for (unsigned b = 0; b < sizeof k_norm_befores / sizeof k_norm_befores[0]; b++) {
        if (words == 4)
            for (unsigned i = 0; i < sizeof k_norm64 / sizeof k_norm64[0]; i++)
                norm_call(name, f, words, k_norm64[i], k_norm_befores[b]);
        else
            for (unsigned i = 0; i < sizeof k_norm32 / sizeof k_norm32[0]; i++)
                norm_call(name, f, words, k_norm32[i], k_norm_befores[b]);
    }
    // Every single-bit and every 2^(k+1)-1 subnormal, both signs (math_dexp_dnorm.c).
    unsigned long long sign = 1ull << (words * 16 - 1);
    for (unsigned k = 0; k < bits; k++)
        for (unsigned s = 0; s < 2; s++) {
            unsigned long long sb = s ? sign : 0;
            norm_call(name, f, words, sb | (1ull << k), 0x1f80);
            norm_call(name, f, words, sb | ((2ull << k) - 1), 0x1f80);
        }
}

// ---- export address, RVA and code bytes
static void dump_export(const char *name) {
    const unsigned char *a = (const unsigned char *)(void *)GetProcAddress(g_ucrt, name);
    str("ADDR "), str(name), kv_dec("export", a != NULL);
    if (!a) {
        endl();
        return;
    }
    ULONG_PTR base = (ULONG_PTR)g_ucrt, rva = (ULONG_PTR)a - base;
    kv_hex("address", (ULONG_PTR)a, 16), kv_hex("ucrtbase_base", base, 16), kv_hex("rva", rva, 8);
    owner("", a);
    // The section of ucrtbase that holds the RVA, read from the loaded headers.
    IMAGE_DOS_HEADER dos;
    IMAGE_NT_HEADERS64 nt;
    int found = 0;
    if (copy_guarded(&dos, (const void *)base, sizeof dos) && dos.e_magic == IMAGE_DOS_SIGNATURE &&
        copy_guarded(&nt, (const void *)(base + (ULONG_PTR)dos.e_lfanew), sizeof nt) && nt.Signature == IMAGE_NT_SIGNATURE) {
        const unsigned char *sec = (const unsigned char *)base + dos.e_lfanew + offsetof(IMAGE_NT_HEADERS64, OptionalHeader) +
                                   nt.FileHeader.SizeOfOptionalHeader;
        for (unsigned i = 0; i < nt.FileHeader.NumberOfSections && !found; i++) {
            IMAGE_SECTION_HEADER sh;
            if (!copy_guarded(&sh, sec + i * sizeof sh, sizeof sh)) break;
            if (rva >= sh.VirtualAddress && rva < (ULONG_PTR)sh.VirtualAddress + sh.Misc.VirtualSize) {
                char sn[9];
                memcpy(sn, sh.Name, 8);
                sn[8] = 0;
                str(" section=");
                for (unsigned k = 0; sn[k]; k++) ch(sn[k] >= 0x20 && sn[k] < 0x7f ? sn[k] : '?');
                kv_hex("section_rva", sh.VirtualAddress, 8), kv_hex("section_size", sh.Misc.VirtualSize, 8);
                ULONG_PTR left = (ULONG_PTR)sh.VirtualAddress + sh.Misc.VirtualSize - rva;
                kv_dec("in_section_bytes", left < 256 ? (long long)left : 256);
                found = 1;
            }
        }
    }
    if (!found) str(" section=none");
    MEMORY_BASIC_INFORMATION mbi;
    if (VirtualQuery(a, &mbi, sizeof mbi)) kv_hex("protect", mbi.Protect, 8);
    endl();
    static unsigned char code[256];
    memset(code, 0, sizeof code);
    int ok = copy_guarded(code, a, sizeof code);
    for (unsigned off = 0; off < sizeof code; off += 32) {
        str("CODE "), str(name), kv_hex("off", off, 4), kv_dec("read", ok);
        if (ok) str(" bytes="), bytes(code + off, 32);
        endl();
    }
}

// ---- _except1 / _o__except1 (child process)
struct observed {
    DWORD code, flags, params, ctx_mxcsr;
    ULONG_PTR info[4];
    void *address;
    int param_read;
    unsigned char param[112];
};
static struct observed g_raise, g_veh;
static volatile LONG g_veh_hits;
static int g_record_mutation;
static DWORD g_mutation_exception;
static int g_matherr_mode;
static void record(struct observed *o, EXCEPTION_POINTERS *ep) {
    EXCEPTION_RECORD *r = ep->ExceptionRecord;
    o->code = r->ExceptionCode;
    o->flags = r->ExceptionFlags;
    o->params = r->NumberParameters;
    o->address = r->ExceptionAddress;
    o->ctx_mxcsr = ep->ContextRecord ? ep->ContextRecord->MxCsr : 0;
    for (unsigned i = 0; i < 4; i++) o->info[i] = i < r->NumberParameters ? r->ExceptionInformation[i] : 0;
    // The first parameter, read as the 112-byte record D184 assumes, when it is readable memory.
    o->param_read = r->NumberParameters ? copy_guarded(o->param, (const void *)r->ExceptionInformation[0], sizeof o->param) : 0;
}
static int capture_raise(EXCEPTION_POINTERS *ep) {
    record(&g_raise, ep);
    return EXCEPTION_EXECUTE_HANDLER;
}
// math_except1.c's vectored handler: continue the STATUS_FLOAT_* codes. After
// three hits in one call it stops continuing, so a re-raising fault cannot loop.
static LONG CALLBACK continue_float(EXCEPTION_POINTERS *ep) {
    DWORD code = ep->ExceptionRecord->ExceptionCode;
    if (code < 0xC000008D || code > 0xC0000093) return EXCEPTION_CONTINUE_SEARCH;
    if (++g_veh_hits > 3) return EXCEPTION_CONTINUE_SEARCH;
    record(&g_veh, ep);
    if(g_record_mutation && ep->ExceptionRecord->NumberParameters==1) {
        __try {
            unsigned char *r=(unsigned char *)ep->ExceptionRecord->ExceptionInformation[0];
            unsigned long long replacement=0x4045000000000000ull; //42.0
            memcpy(r+80,&replacement,8);
            if(g_record_mutation==2) {unsigned zero=0;memcpy(r+4,&zero,4);}
        } __except(g_mutation_exception=GetExceptionCode(),EXCEPTION_EXECUTE_HANDLER) {}
    }
    return EXCEPTION_CONTINUE_EXECUTION;
}

static volatile LONG g_matherr_calls;
static struct p_exception g_matherr_seen;
static char g_matherr_name[33];
static int __cdecl on_matherr(struct p_exception *e) {
    g_matherr_calls++;
    memset(g_matherr_name, 0, sizeof g_matherr_name);
    if (!copy_guarded(&g_matherr_seen, e, sizeof g_matherr_seen)) {
        memset(&g_matherr_seen, 0, sizeof g_matherr_seen);
        return 0;
    }
    for (unsigned i = 0; i < 32 && g_matherr_seen.name; i++)
        if (!copy_guarded(g_matherr_name + i, g_matherr_seen.name + i, 1) || !g_matherr_name[i]) break;
    if(g_matherr_mode) {
        e->retval=42.0;
        return g_matherr_mode==2;
    }
    return 0;
}

static unsigned g_case;
static int g_matherr_installed;
static void observed_lines(const char *label, const char *name, struct observed *o) {
    str(label), ch(' '), str(name), kv_dec("case", g_case), kv_hex("code", o->code, 8), kv_hex("flags", o->flags, 8);
    kv_dec("params", o->params);
    for (unsigned i = 0; i < 4; i++) {
        char k[6] = {'i', 'n', 'f', 'o', (char)('0' + i), 0};
        kv_hex(k, o->info[i], 16);
    }
    kv_hex("address", (ULONG_PTR)o->address, 16);
    owner("address_", o->address);
    kv_hex("context_mxcsr", o->ctx_mxcsr, 4), kv_dec("param0_read", o->param_read);
    endl();
    if (o->param_read) {
        str(label), str("_PARAM0 "), str(name), kv_dec("case", g_case), str(" bytes="), bytes(o->param, sizeof o->param);
        endl();
    }
}

static void except1_call(const char *name, except1_fn f, const char *group, unsigned long flags, int op,
                         unsigned long long arg, unsigned long long result, unsigned long cw, unsigned before, int veh) {
    g_case++;
    memset(&g_raise, 0, sizeof g_raise);
    memset(&g_veh, 0, sizeof g_veh);
    g_veh_hits = 0;
    g_matherr_calls = 0;
    PVOID handle = NULL;
    if (veh) handle = AddVectoredExceptionHandler(1, continue_float);
    prepare(before);
    unsigned long long ret = 0x5a5a5a5a5a5a5a5aull;
    __try {
        ret = to_bits(f(flags, op, from_bits(arg), from_bits(result), cw, NULL));
    } __except (capture_raise(GetExceptionInformation())) {
    }
    // MXCSR is read in observe_after before it is restored.
    str("EXC1 "), str(name), kv_dec("case", g_case), str(" group="), str(group);
    kv_hex("flags", flags, 8), kv_dec("op", op), kv_hex("arg", arg, 16), kv_hex("result", result, 16);
    kv_hex("cw", cw, 4), kv_hex("mxcsr_before", before, 4), kv_dec("matherr_installed", g_matherr_installed);
    kv_dec("veh", veh), kv_hex("ret", ret, 16);
    observe_after();
    kv_hex("exception", g_raise.code, 8), kv_dec("veh_hits", g_veh_hits), kv_dec("matherr_calls", g_matherr_calls);
    endl();
    if (handle) RemoveVectoredExceptionHandler(handle);
    if (g_raise.code) observed_lines("EXC1_RAISE", name, &g_raise);
    if (g_veh_hits) observed_lines("EXC1_VEH", name, &g_veh);
    if (g_matherr_calls) {
        str("EXC1_MATHERR "), str(name), kv_dec("case", g_case), kv_dec("calls", g_matherr_calls);
        kv_dec("type", g_matherr_seen.type), kv_hex("name_ptr", (ULONG_PTR)g_matherr_seen.name, 16);
        str(" name=["), str(g_matherr_name), ch(']');
        kv_hex("arg1", to_bits(g_matherr_seen.arg1), 16), kv_hex("arg2", to_bits(g_matherr_seen.arg2), 16);
        kv_hex("retval", to_bits(g_matherr_seen.retval), 16);
        endl();
    }
}

#define B_2_5 0x4004000000000000ull
#define B_7 0x401c000000000000ull
#define B_M7 0xc01c000000000000ull
#define B_0 0x0000000000000000ull

static void set_matherr(setmatherr_fn set, matherr_fn h) {
    DWORD exc = 0;
    int done = 0;
    if (set) {
        __try {
            set(h);
            done = 1;
        } __except (exc = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    g_matherr_installed = done && h;
    str("SETMATHERR"), kv_dec("export", set != NULL), kv_dec("handler", h != NULL), kv_dec("done", done);
    kv_hex("exception", exc, 8), endl();
}

static void run_except1(const char *name, except1_fn f, setmatherr_fn set) {
    // tests/guest-progs/math_except1.c (matherr handler installed).
    set_matherr(set, on_matherr);
    static const unsigned long flags[] = {0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x100, 0x80000000};
    static const unsigned long long results[] = {B_7, B_M7, B_0};
    for (unsigned i = 0; i < sizeof flags / sizeof flags[0]; i++)
        for (unsigned j = 0; j < 3; j++)
            for (int op = 0; op <= 40; op += 20) except1_call(name, f, "masked", flags[i], op, B_2_5, results[j], 0x1f80, 0x1f80, 0);
    static const unsigned long one[] = {0x1, 0x2, 0x4, 0x8, 0x10};
    static const unsigned masks[] = {0x400, 0x800, 0x200, 0x080, 0x1000};
    for (unsigned i = 0; i < 5; i++) except1_call(name, f, "unmasked", one[i], 20, B_2_5, B_7, 0x1f80 & ~masks[i], 0x1f80, 0);
    static const unsigned long pairs[] = {0x11, 0x12};
    for (unsigned i = 0; i < 2; i++) except1_call(name, f, "pair_masked", pairs[i], 20, B_2_5, B_M7, 0x1f80, 0x1f80, 0);
    static const unsigned cws[] = {0x1fa0, 0x1f81, 0x1f80};
    static const unsigned before[] = {0x1f80, 0x1f82, 0x1fa2};
    for (unsigned i = 0; i < 3; i++)
        for (unsigned j = 0; j < 3; j++) except1_call(name, f, "sticky", 0x1, 20, B_2_5, B_7, cws[i], before[j], 0);
    for (unsigned i = 0; i < 5; i++) except1_call(name, f, "continued", one[i], 20, B_2_5, B_7, 0x1f80 & ~masks[i], 0x1f80, 1);
    set_matherr(set, NULL);
    // tests/guest-progs/math_except1_windows.c (no matherr handler).
    static const struct {
        unsigned long flags;
        unsigned cw;
        unsigned long long result;
    } rows[] = {
        {0x1, 0x9fc0, B_7}, {0x2, 0x9fc0, B_M7}, {0x1, 0x7f80, B_7}, {0x2, 0x1b80, B_7}, {0x4, 0x1b80, B_7},
        {0x8, 0x5f80, B_7}, {0x1f, 0x1f80, B_7}, {0x0f, 0x1f80, B_M7}, {0x0e, 0x3f80, B_7}, {0x06, 0x1f80, B_7},
    };
    for (unsigned i = 0; i < sizeof rows / sizeof rows[0]; i++)
        except1_call(name, f, "windows_row", rows[i].flags, 20, B_2_5, rows[i].result, rows[i].cw, 0x1f80, 0);
    static const struct {
        unsigned long flags;
        unsigned cw;
    } raises[] = {
        {0x1f, 0x1f80 & ~0x200u}, {0x1f, 0x1f80 & ~0x880u}, {0x1f, 0x1f80 & ~0x1800u}, {0x13, 0x1f80 & ~0x1400u},
        {0x10, 0x1f80 & ~0x1000u},
    };
    for (unsigned i = 0; i < sizeof raises / sizeof raises[0]; i++)
        except1_call(name, f, "windows_raise", raises[i].flags, 20, B_2_5, B_7, raises[i].cw, 0x1f80, 0);
    except1_call(name, f, "windows_record", 0x21, 27, B_2_5, B_7, 0x5b80, 0x1f80, 0);
}


static void next_except1(const char *name,except1_fn f,setmatherr_fn set) {
    set_matherr(set,NULL);
    // Every low-five-bit flag combination and all six MXCSR exception masks,
    // including denormal-mask control (64 combinations).
    // Before is fully masked so only the API's cw argument requests a raise.
    static const unsigned masks[]={0x400,0x800,0x200,0x80,0x1000,0x100};
    for(unsigned flags=0;flags<32;flags++)
        for(unsigned mask=0;mask<64;mask++) {
            unsigned cw=0x1f80;
            for(unsigned i=0;i<6;i++)if(mask&(1u<<i))cw&=~masks[i];
            except1_call(name,f,"NEXT_flag_mask",flags,20,B_2_5,B_7,cw,0x1f80,0);
        }
    // Operation/name mappings, including values outside the earlier0/20/40.
    set_matherr(set,on_matherr);
    for(int op=-1;op<=64;op++) {
        except1_call(name,f,"NEXT_op_overflow",1,op,B_2_5,B_7,0x1f80,0x1f80,0);
        except1_call(name,f,"NEXT_op_invalid",8,op,B_2_5,B_7,0x1f80,0x1f80,0);
    }
    for(int mode=1;mode<=2;mode++) {
        g_matherr_mode=mode;
        str("NEXT_MATHERR_MODE"),kv_dec("mode",mode),endl();
        except1_call(name,f,"NEXT_callback_mutation",1,20,B_2_5,B_7,0x1f80,0x1f80,0);
        except1_call(name,f,"NEXT_callback_continued",1,20,B_2_5,B_7,0x1b80,0x1f80,1);
    }
    g_matherr_mode=0;set_matherr(set,NULL);
    for(int mode=1;mode<=2;mode++) {
        g_record_mutation=mode;g_mutation_exception=0;
        str("NEXT_RECORD_MODE"),kv_dec("mode",mode),endl();
        except1_call(name,f,"NEXT_record_mutation",1,20,B_2_5,B_7,0x1b80,0x1f80,1);
        str("NEXT_RECORD_WRITE"),kv_hex("exception",g_mutation_exception,8),endl();
    }
    g_record_mutation=0;
    static const unsigned long long zeroes[]={0,0x8000000000000000ull};
    for(unsigned rounding=0;rounding<4;rounding++)
        for(unsigned z=0;z<2;z++)except1_call(name,f,"NEXT_zero_overflow",1,20,B_2_5,zeroes[z],0x1f80|(rounding<<13),0x1f80,0);
    // The old host test's combined directed-rounding tuple was never captured.
    except1_call(name,f,"NEXT_old_host_cw",0x11,20,B_2_5,B_7,0xffc0,0x1f82,0);
}
static void next_norm(const char *name,norm_fn f,unsigned words) {
    // Exact inputs absent from the first capture and still unverified.
    if(words==4) {
        norm_call(name,f,words,0x000c000000000000ull,0x1f80);
        norm_call(name,f,words,0x7ff8000000000001ull,0x1f80);
    } else {
        norm_call(name,f,words,0x00600000u,0x1f80);
        norm_call(name,f,words,0x80000005u,0x1f80);
    }
}

// ---- child processes: one per probed export, so a fault that SEH does not
// catch ends only that child; the parent records its exit code.
static const char *const k_part_names[] = {"_dnorm", "_o__dnorm", "_fdnorm", "_except1", "_o__except1"};
#define PART_COUNT 5

static int child_index(void) {
    const WCHAR *c = GetCommandLineW();
    static const WCHAR flag[] = L"--part ";
    for (; *c; c++) {
        unsigned i = 0;
        while (flag[i] && c[i] == flag[i]) i++;
        if (!flag[i]) return c[i] >= L'0' && c[i] < L'0' + PART_COUNT ? (int)(c[i] - L'0') : -2;
    }
    return -1;
}

static void spawn_part(int index) {
    static WCHAR self[MAX_PATH + 1], cmd[MAX_PATH + 40];
    DWORD n = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) {
        str("CHILD part"), kv_dec("index", index), str(" spawned=0"), kv_dec("error", GetLastError()), endl();
        return;
    }
    unsigned k = 0;
    cmd[k++] = L'"';
    for (DWORD i = 0; i < n; i++) cmd[k++] = self[i];
    static const WCHAR tail[] = L"\" --part ";
    for (unsigned i = 0; tail[i]; i++) cmd[k++] = tail[i];
    cmd[k++] = (WCHAR)(L'0' + index);
    cmd[k] = 0;
    HANDLE out = GetStdHandle(STD_OUTPUT_HANDLE), err = GetStdHandle(STD_ERROR_HANDLE);
    SetHandleInformation(out, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    if (err && err != INVALID_HANDLE_VALUE) SetHandleInformation(err, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof si);
    memset(&pi, 0, sizeof pi);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = out;
    si.hStdError = err;
    if (!CreateProcessW(self, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        str("CHILD part"), kv_dec("index", index), str(" spawned=0"), kv_dec("error", GetLastError()), endl();
        return;
    }
    int timed_out = 0;
    if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 0xDEAD);
        WaitForSingleObject(pi.hProcess, 10000);
        timed_out = 1;
    }
    DWORD code = 0xFFFFFFFF;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    str("CHILD part"), kv_dec("index", index), str(" name="), str(k_part_names[index]), str(" spawned=1");
    kv_hex("exit", code, 8), kv_dec("timed_out", timed_out), endl();
}

static void resolve_state(void) {
    errno_fn app = (errno_fn)(void *)GetProcAddress(g_ucrt, "_errno");
    errno_fn os = (errno_fn)(void *)GetProcAddress(g_ucrt, "_o__errno");
    g_clearfp = (fpstat_fn)(void *)GetProcAddress(g_ucrt, "_clearfp");
    g_statusfp = (fpstat_fn)(void *)GetProcAddress(g_ucrt, "_statusfp");
    DWORD e1 = 0, e2 = 0;
    if (app) {
        __try {
            g_app_errno = app();
        } __except (e1 = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            g_app_errno = NULL;
        }
    }
    if (os) {
        __try {
            g_os_errno = os();
        } __except (e2 = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
            g_os_errno = NULL;
        }
    }
    str("STATE"), kv_dec("_errno", app != NULL), kv_dec("_o__errno", os != NULL), kv_dec("_clearfp", g_clearfp != NULL);
    kv_dec("_statusfp", g_statusfp != NULL), kv_dec("app_errno_ptr", g_app_errno != NULL),
        kv_dec("os_errno_ptr", g_os_errno != NULL), kv_dec("same_errno", g_app_errno == g_os_errno);
    kv_hex("errno_exception", e1, 8), kv_hex("o_errno_exception", e2, 8), kv_hex("mxcsr_start", _mm_getcsr(), 4);
    endl();
}

void probe_entry(void) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    int index = child_index();
    str("INFO format=1 probe=task21_math part=");
    if (index >= 0) str(k_part_names[index]);
    else str("main");
    endl();
    if (index == -2) {
        str("END part=none reason=bad_child_argument"), endl();
        ExitProcess(4);
    }
    g_ucrt = LoadLibraryW(L"ucrtbase.dll");
    module_path("ucrtbase", g_ucrt);
    if (!g_ucrt) {
        str("END part=none reason=ucrtbase_not_loaded"), endl();
        ExitProcess(2);
    }
    if (index >= 0) {
        resolve_state();
        const char *name = k_part_names[index];
        FARPROC f = GetProcAddress(g_ucrt, name);
        setmatherr_fn set = index >= 3 ? (setmatherr_fn)(void *)GetProcAddress(g_ucrt, "__setusermatherr") : NULL;
        str("EXPORTS"), ch(' '), str(name), ch('='), dec(f != NULL);
        if (index >= 3) kv_dec("__setusermatherr", set != NULL);
        endl();
        if (!f) {
            str("END part=none reason=export_missing"), endl();
            ExitProcess(3);
        }
        if (index < 3) {
            run_norm(name, (norm_fn)(void *)f, index == 2 ? 2 : 4);
            next_norm(name, (norm_fn)(void *)f, index == 2 ? 2 : 4);
        } else {
            run_except1(name, (except1_fn)(void *)f, set);
            next_except1(name, (except1_fn)(void *)f, set);
        }
        _mm_setcsr(0x1f80);
        // Leave ucrtbase loaded: its teardown need not define probe observations.
        str("END part="), str(name), endl();
        ExitProcess(0);
    }
    str("EXPORTS");
    for (int i = 0; i < PART_COUNT; i++) kv_dec(k_part_names[i], GetProcAddress(g_ucrt, k_part_names[i]) != NULL);
    endl();
    // The code dump reads the parent's own loaded ucrtbase; no export is called here.
    dump_export("_except1");
    dump_export("_o__except1");
    for (int i = 0; i < PART_COUNT; i++) {
        if (GetProcAddress(g_ucrt, k_part_names[i])) spawn_part(i);
        else str("CHILD part"), kv_dec("index", i), str(" name="), str(k_part_names[i]), str(" spawned=0 reason=export_missing"), endl();
    }
    str("END part=main"), endl();
    ExitProcess(0);
}
