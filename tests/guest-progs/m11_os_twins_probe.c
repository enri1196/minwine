// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 OS-mode twins (D887, docs/m11-os-twins.tsv): an observation-only
// probe of the questions the classification leaves open. For each piece of
// CRT state it asks whether ucrtbase's `_o_` twin uses its own copy or the
// application's, and what the OS copy starts with. No verdict and no golden:
// every line is "observe <family>-<name> <values>" and the program exits 0.
// ucrtbase is loaded by name and every function is resolved at run time
// ("observe missing <name>" where it is absent, and the lines that need it
// are skipped). Pointers are never printed, only compared ("same", "zero",
// "other").
//
// Native safety: the settings family runs first and reads both
// invalid-parameter handlers; then it replaces both with counting handlers
// that return, so no default handler runs in this process. Nothing calls
// exit, _cexit, abort, terminate or raise. Those, and the OS default
// handler, run in child processes: the probe starts itself with
// "@<role> <pid>" and reports the child's exit code and the marker files it
// left (child family). Each child sets SEM_NOGPFAULTERRORBOX and clears both
// abort behaviours before it ends.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
//   settings   abort behaviour, invalid-parameter handlers, umask, mbcs
//              code page and _ismbblead after _setmbcp(932)
//   locale     _o_setlocale's initial locale, after the application's
//              setlocale("de-DE") and the other way round; code page,
//              MB_CUR_MAX, isalpha/toupper of 0xE4, localeconv's decimal
//              point, strtod("1,5"), _stricmp of a/A-umlaut, towlower and
//              iswalpha in the "C" locale, _configthreadlocale; mbrtowc and
//              mbrlen with a NULL state split across plain and twin (UTF-8)
//   rand       _o_rand's first value, after srand, and srand's reach
//   token      _o_strtok(NULL) and _o_wcstok(NULL) after the plain scan
//   buffers    _gmtime64, asctime, _wasctime and strerror buffers
//   newh       the OS new mode and handler, which handler _o_malloc calls
//   terminate  _o__get_terminate before and after set_terminate
//   fmode      the OS fmode before and after _set_fmode, __p__fmode
//   tz         the OS time zone before and after the application's _tzset,
//              with TZ set through _putenv and _o__putenv
//   printf     "%n" with the application's _set_printf_count_output(1), and
//              which handler a refused "%n" reaches (both handlers replaced)
//   process    argc/argv/wargv/acmdln/commode/environ/wenviron pointers,
//              _configure_narrow_argv, winmain command lines, heap handle,
//              _set_app_type
//   env        _putenv and _o__putenv against getenv, _o_getenv and the
//              process environment; the initial environment tables
//   streams    stdout's FILE, _o_fflush(NULL), _o__flushall, plain fclose
//              of an _o__wfopen stream, _o_puts
//   endthread  does _o__endthread close a _beginthread thread's handle
//   child-<role>  one child each (control, exit, cexit, uexit, abort,
//              raise, terminate, crtatexit, noreturn1, noreturn2,
//              osdefault, fcloseall):
//              _o_exit, _o__cexit, _o__exit, _o_abort, _o_raise(SIGTERM),
//              _o_terminate, _o__crt_atexit then exit,
//              _o__invalid_parameter_noinfo_noreturn (application handler
//              only; both handlers), _o__invalid_parameter_noinfo with no
//              handler, _o__fcloseall: exit code, application atexit run,
//              application stream flushed, handlers run, call returned
//
// It works in a directory it makes beside itself and removes it.

#include "m11probe.h"

static HMODULE ucrt_;
static WCHAR dirw_[MAX_PATH];
static WCHAR selfw_[MAX_PATH];
static WCHAR pw_[MAX_PATH + 64];

#define U(type, name) OPT(type, ucrt_, name)

/// The work directory's file `name`.
static WCHAR *wpath(const WCHAR *name) {
    return join_w(pw_, dirw_, name);
}

/// Size of `name` in the work directory, -1 if it does not exist.
static long long fsize(const WCHAR *name) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExW(wpath(name), GetFileExInfoStandard, &d))
        return -1;
    return ((long long)d.nFileSizeHigh << 32) | d.nFileSizeLow;
}

static void touch(const WCHAR *name) {
    HANDLE h = CreateFileW(wpath(name), GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
}

static void rm(const WCHAR *name) {
    DeleteFileW(wpath(name));
}

static int aeq(const char *a, const char *b) {
    if (!a || !b)
        return a == b;
    return same(a, b);
}

typedef void(__cdecl *iph_t)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, uintptr_t);
typedef iph_t(__cdecl *set_iph_fn)(iph_t);
typedef iph_t(__cdecl *get_iph_fn)(void);
static volatile LONG app_iph_, os_iph_;

static void __cdecl app_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&app_iph_);
}

static void __cdecl os_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    InterlockedIncrement(&os_iph_);
}

// ------------------------------------------------------------ locale

typedef char *(__cdecl *setlocale_fn)(int, const char *);
typedef unsigned(__cdecl *uvoid_fn)(void);
typedef int(__cdecl *ivoid_fn)(void);
typedef int(__cdecl *iint_fn)(int);
typedef char **(__cdecl *lconv_fn)(void);
typedef double(__cdecl *strtod_fn)(const char *, char **);
typedef int(__cdecl *cmp_fn)(const char *, const char *);
typedef unsigned short(__cdecl *wmap_fn)(unsigned short);
typedef int(__cdecl *wis_fn)(unsigned short);
typedef size_t(__cdecl *mbrtowc_fn)(wchar_t *, const char *, size_t, void *);
typedef size_t(__cdecl *mbrlen_fn)(const char *, size_t, void *);

static char saved_[128];

static void copy_a(char *d, const char *s, unsigned cap) {
    unsigned i = 0;
    if (s)
        for (; s[i] && i + 1 < cap; i++)
            d[i] = s[i];
    d[i] = 0;
}

static void fam_locale(void) {
    setlocale_fn sl = U(setlocale_fn, "setlocale"), osl = U(setlocale_fn, "_o_setlocale");
    uvoid_fn cp = U(uvoid_fn, "___lc_codepage_func"), ocp = U(uvoid_fn, "_o____lc_codepage_func");
    ivoid_fn mx = U(ivoid_fn, "___mb_cur_max_func"), omx = U(ivoid_fn, "_o____mb_cur_max_func");
    iint_fn al = U(iint_fn, "isalpha"), oal = U(iint_fn, "_o_isalpha");
    iint_fn up = U(iint_fn, "toupper"), oup = U(iint_fn, "_o_toupper");
    lconv_fn lc = U(lconv_fn, "localeconv"), olc = U(lconv_fn, "_o_localeconv");
    strtod_fn td = U(strtod_fn, "strtod"), otd = U(strtod_fn, "_o_strtod");
    cmp_fn ic = U(cmp_fn, "_stricmp"), oic = U(cmp_fn, "_o__stricmp");
    wmap_fn twl = U(wmap_fn, "towlower"), otwl = U(wmap_fn, "_o_towlower");
    wis_fn wal = U(wis_fn, "iswalpha"), owal = U(wis_fn, "_o_iswalpha");
    iint_fn ctl = U(iint_fn, "_configthreadlocale"), octl = U(iint_fn, "_o__configthreadlocale");
    mbrtowc_fn mw = U(mbrtowc_fn, "mbrtowc"), omw = U(mbrtowc_fn, "_o_mbrtowc");
    mbrlen_fn ml = U(mbrlen_fn, "mbrlen"), oml = U(mbrlen_fn, "_o_mbrlen");
    if (!sl)
        return;
    // In the "C" locale, before anything changes it.
    if (twl)
        obs("locale", "c-towlower-c4", twl(0xC4));
    if (otwl)
        obs("locale", "c-o-towlower-c4", otwl(0xC4));
    if (wal)
        obs("locale", "c-iswalpha-e4", wal(0xE4) != 0);
    if (owal)
        obs("locale", "c-o-iswalpha-e4", owal(0xE4) != 0);
    if (ctl)
        obs("locale", "configthreadlocale", ctl(0));
    if (octl)
        obs("locale", "o-configthreadlocale", octl(0));
    obs_a("locale", "app-initial", sl(0, 0));
    if (osl) {
        copy_a(saved_, osl(0, 0), sizeof saved_);
        obs_a("locale", "os-initial", saved_);
    }
    // The application's setlocale.
    obs_a("locale", "app-set-de", sl(0, "de-DE"));
    obs_a("locale", "app-after-app-set", sl(0, 0));
    if (osl)
        obs_a("locale", "os-after-app-set", osl(0, 0));
    if (cp)
        obs("locale", "app-codepage", cp());
    if (ocp)
        obs("locale", "os-codepage", ocp());
    if (mx)
        obs("locale", "app-mb-cur-max", mx());
    if (omx)
        obs("locale", "os-mb-cur-max", omx());
    if (al)
        obs("locale", "app-isalpha-e4", al(0xE4) != 0);
    if (oal)
        obs("locale", "os-isalpha-e4", oal(0xE4) != 0);
    if (up)
        obs("locale", "app-toupper-e4", up(0xE4));
    if (oup)
        obs("locale", "os-toupper-e4", oup(0xE4));
    if (lc)
        obs_a("locale", "app-decimal-point", lc()[0]);
    if (olc)
        obs_a("locale", "os-decimal-point", olc()[0]);
    if (td)
        obs("locale", "app-strtod-1,5-x10", (long long)(td("1,5", 0) * 10));
    if (otd)
        obs("locale", "os-strtod-1,5-x10", (long long)(otd("1,5", 0) * 10));
    if (ic) {
        int r = ic("\xe4", "\xc4");
        obs("locale", "app-stricmp-e4-c4", r < 0 ? -1 : r > 0);
    }
    if (oic) {
        int r = oic("\xe4", "\xc4");
        obs("locale", "os-stricmp-e4-c4", r < 0 ? -1 : r > 0);
    }
    if (twl)
        obs("locale", "de-towlower-c4", twl(0xC4));
    if (otwl)
        obs("locale", "de-o-towlower-c4", otwl(0xC4));
    sl(0, "C");
    // The OS setlocale.
    if (osl) {
        obs_a("locale", "os-set-fr", osl(0, "fr-FR"));
        obs_a("locale", "app-after-os-set", sl(0, 0));
        obs_a("locale", "os-after-os-set", osl(0, 0));
        if (cp)
            obs("locale", "app-codepage-after-os-set", cp());
        osl(0, saved_[0] ? saved_ : "C");
    }
    // An incomplete UTF-8 character left in the internal state of one,
    // completed through the other.
    if (mw && omw && osl) {
        sl(0, ".UTF8");
        osl(0, ".UTF8");
        wchar_t w = 0;
        mw(0, 0, 0, 0);
        omw(0, 0, 0, 0);
        long long a = (long long)mw(&w, "\xc3", 1, 0);
        long long b = (long long)omw(&w, "\xa4", 1, 0);
        head("locale", "mbrtowc-split");
        out("plain="), dec(a), out(" twin="), dec(b), out(" char="), hex(w), out("\n");
        mw(0, 0, 0, 0);
        omw(0, 0, 0, 0);
        if (ml && oml) {
            a = (long long)ml("\xe2\x82", 2, 0);
            b = (long long)oml("\xac", 1, 0);
            head("locale", "mbrlen-split");
            out("plain="), dec(a), out(" twin="), dec(b), out("\n");
            ml(0, 0, 0);
            oml(0, 0, 0);
        }
        sl(0, "C");
        osl(0, saved_[0] ? saved_ : "C");
    }
    obs_a("locale", "app-restored", sl(0, 0));
    if (osl)
        obs_a("locale", "os-restored", osl(0, 0));
}

// ------------------------------------------------------------ rand

typedef void(__cdecl *srand_fn)(unsigned);

static void fam_rand(void) {
    ivoid_fn r = U(ivoid_fn, "rand"), orr = U(ivoid_fn, "_o_rand");
    srand_fn s = U(srand_fn, "srand"), os = U(srand_fn, "_o_srand");
    if (!r || !orr || !s || !os)
        return;
    // This thread is new: both seeds start where the CRT starts them.
    obs("rand", "os-first", orr());
    obs("rand", "app-first", r());
    s(7);
    int a = r();
    os(7);
    int b = orr();
    obs("rand", "seed-7", a);
    obs_yn("rand", "os-seed-7-same", a == b);
    s(1);
    int x1 = r();
    os(99);
    int x2 = r();
    s(1);
    r();
    int y2 = r();
    head("rand", "app-after-os-srand");
    out("first="), dec(x1), out(" second-unchanged="), out(yn(x2 == y2)), out("\n");
    os(1);
    int o1 = orr();
    s(1234);
    int o2 = orr();
    os(1);
    orr();
    head("rand", "os-after-app-srand");
    out("first="), dec(o1), out(" second-unchanged="), out(yn(o2 == orr())), out("\n");
}

// ------------------------------------------------------------ token

typedef char *(__cdecl *strtok_fn)(char *, const char *);
typedef wchar_t *(__cdecl *wcstok_fn)(wchar_t *, const wchar_t *, wchar_t **);

static void fam_token(void) {
    strtok_fn t = U(strtok_fn, "strtok"), ot = U(strtok_fn, "_o_strtok");
    wcstok_fn w = U(wcstok_fn, "wcstok"), ow = U(wcstok_fn, "_o_wcstok");
    if (t && ot) {
        static char s[] = "a b c";
        obs_a("token", "strtok-first", t(s, " "));
        obs_a("token", "o-strtok-null", ot(0, " "));
        obs_a("token", "strtok-next", t(0, " "));
        static char s2[] = "x y z";
        obs_a("token", "o-strtok-first", ot(s2, " "));
        obs_a("token", "strtok-null-after-o", t(0, " "));
        obs_a("token", "o-strtok-next", ot(0, " "));
    }
    if (w && ow) {
        static wchar_t s[] = L"a b c";
        obs_w("token", "wcstok-first", w(s, L" ", 0));
        obs_w("token", "o-wcstok-null", ow(0, L" ", 0));
        obs_w("token", "wcstok-next", w(0, L" ", 0));
    }
}

// ------------------------------------------------------------ buffers

typedef void *(__cdecl *gmtime_fn)(const long long *);
typedef char *(__cdecl *asctime_fn)(const void *);
typedef wchar_t *(__cdecl *wasctime_fn)(const void *);
typedef char *(__cdecl *strerror_fn)(int);

static void fam_buffers(void) {
    gmtime_fn g = U(gmtime_fn, "_gmtime64"), og = U(gmtime_fn, "_o__gmtime64");
    asctime_fn a = U(asctime_fn, "asctime"), oa = U(asctime_fn, "_o_asctime");
    wasctime_fn wa = U(wasctime_fn, "_wasctime"), owa = U(wasctime_fn, "_o__wasctime");
    strerror_fn se = U(strerror_fn, "strerror"), ose = U(strerror_fn, "_o_strerror");
    static long long t0 = 0, t1 = 86400 * 365;
    void *tm = 0;
    if (g && og) {
        tm = g(&t0);
        void *otm = og(&t1);
        obs_s("buffers", "gmtime-twin-vs-plain", rel((uintptr_t)otm, (uintptr_t)tm));
        obs("buffers", "gmtime-plain-year-after-twin", tm ? ((int *)tm)[5] : -1);
        tm = g(&t0);
    }
    if (tm && a && oa) {
        char *p = a(tm);
        char *q = oa(tm);
        obs_s("buffers", "asctime-twin-vs-plain", rel((uintptr_t)q, (uintptr_t)p));
        obs_yn("buffers", "asctime-same-text", aeq(p, q));
    }
    if (tm && wa && owa) {
        wchar_t *p = wa(tm);
        wchar_t *q = owa(tm);
        obs_s("buffers", "wasctime-twin-vs-plain", rel((uintptr_t)q, (uintptr_t)p));
    }
    if (se && ose) {
        char *p = se(2);
        char *q = ose(2);
        obs_s("buffers", "strerror-twin-vs-plain", rel((uintptr_t)q, (uintptr_t)p));
        obs_yn("buffers", "strerror-same-text", aeq(p, q));
        char *p2 = se(2);
        obs_s("buffers", "strerror-plain-again", rel((uintptr_t)p2, (uintptr_t)p));
    }
}

// ------------------------------------------------------------ newh

typedef int(__cdecl *newh_t)(size_t);
typedef newh_t(__cdecl *set_newh_fn)(newh_t);
typedef void *(__cdecl *malloc_fn)(size_t);
typedef void(__cdecl *free_fn)(void *);
typedef int(__cdecl *callnewh_fn)(size_t);
static volatile LONG app_newh_, os_newh_;

static int __cdecl app_newh(size_t n) {
    (void)n;
    InterlockedIncrement(&app_newh_);
    return 0;
}

static int __cdecl os_newh(size_t n) {
    (void)n;
    InterlockedIncrement(&os_newh_);
    return 0;
}

/// 4 EiB: under _HEAP_MAXREQ, so the heap is asked, and it always fails.
#define HUGE_REQ ((size_t)1 << 62)

static void try_malloc(const char *name, malloc_fn m, free_fn f) {
    app_newh_ = os_newh_ = 0;
    void *p = m(HUGE_REQ);
    head("newh", name);
    out("null="), out(yn(p == 0)), out(" app-handler="), dec(app_newh_), out(" os-handler="), dec(os_newh_), out("\n");
    if (p && f)
        f(p);
}

static void fam_newh(void) {
    iint_fn nm = U(iint_fn, "_set_new_mode"), onm = U(iint_fn, "_o__set_new_mode");
    set_newh_fn nh = U(set_newh_fn, "_set_new_handler"), onh = U(set_newh_fn, "_o__set_new_handler");
    malloc_fn m = U(malloc_fn, "malloc"), om = U(malloc_fn, "_o_malloc");
    free_fn f = U(free_fn, "free");
    callnewh_fn cn = U(callnewh_fn, "_callnewh"), ocn = U(callnewh_fn, "_o__callnewh");
    if (!nm || !nh || !m)
        return;
    int app_mode = nm(0);
    nm(app_mode);
    newh_t app_h = nh(0);
    nh(app_h);
    obs("newh", "app-initial-mode", app_mode);
    obs_s("newh", "app-initial-handler", app_h ? "set" : "null");
    int os_mode = -1;
    newh_t os_h = 0;
    if (onm && onh) {
        os_mode = onm(0);
        onm(os_mode);
        os_h = onh(0);
        onh(os_h);
        obs("newh", "os-initial-mode", os_mode);
        obs_s("newh", "os-initial-handler", os_h ? "set" : "null");
    }
    // The application's mode 1 and handler.
    nm(1);
    nh(app_newh);
    if (onm)
        obs("newh", "os-mode-after-app-set", onm(os_mode < 0 ? 0 : os_mode));
    if (onh) {
        newh_t cur = onh(os_h);
        obs_s("newh", "os-handler-after-app-set", cur == app_newh ? "app" : cur ? "other" : "null");
    }
    try_malloc("malloc-app-mode1", m, f);
    if (om)
        try_malloc("o-malloc-app-mode1", om, f);
    if (ocn) {
        app_newh_ = os_newh_ = 0;
        int r = ocn(1);
        head("newh", "o-callnewh-app-handler");
        out("ret="), dec(r), out(" app-handler="), dec(app_newh_), out("\n");
    }
    // The application's mode 0; the OS mode 1 and its own handler.
    nm(0);
    if (onm && onh && om) {
        onm(1);
        onh(os_newh);
        try_malloc("o-malloc-os-mode1", om, f);
        try_malloc("malloc-os-mode1", m, f);
        if (cn) {
            app_newh_ = os_newh_ = 0;
            cn(1);
            head("newh", "callnewh-os-handler");
            out("app-handler="), dec(app_newh_), out(" os-handler="), dec(os_newh_), out("\n");
        }
        onm(os_mode < 0 ? 0 : os_mode);
        onh(os_h);
    }
    nm(app_mode);
    nh(app_h);
}

// ------------------------------------------------------------ terminate

typedef void(__cdecl *vfn)(void);
typedef vfn(__cdecl *set_term_fn)(vfn);
typedef vfn(__cdecl *get_term_fn)(void);

static void __cdecl term_probe(void) {
    ExitProcess(0x7e);
}

static void fam_terminate(void) {
    set_term_fn st = U(set_term_fn, "set_terminate"), ost = U(set_term_fn, "_o_set_terminate");
    get_term_fn gt = U(get_term_fn, "_get_terminate"), ogt = U(get_term_fn, "_o__get_terminate");
    if (gt)
        obs_s("terminate", "app-initial", gt() ? "set" : "null");
    if (ogt)
        obs_s("terminate", "os-initial", ogt() ? "set" : "null");
    if (!st)
        return;
    vfn old = st(term_probe);
    if (ogt) {
        vfn c = ogt();
        obs_s("terminate", "os-after-app-set", c == term_probe ? "app" : c ? "other" : "null");
    }
    st(old);
    if (ost && gt) {
        vfn o = ost(term_probe);
        vfn c = gt();
        obs_s("terminate", "app-after-os-set", c == term_probe ? "os" : c ? "other" : "null");
        ost(o);
    }
}

// ------------------------------------------------------------ fmode

typedef int(__cdecl *get_fmode_fn)(int *);
typedef int *(__cdecl *pint_fn)(void);

static void fam_fmode(void) {
    get_fmode_fn g = U(get_fmode_fn, "_get_fmode"), og = U(get_fmode_fn, "_o__get_fmode");
    iint_fn s = U(iint_fn, "_set_fmode"), os = U(iint_fn, "_o__set_fmode");
    pint_fn p = U(pint_fn, "__p__fmode"), op = U(pint_fn, "_o___p__fmode");
    int a = -1, o = -1;
    if (g)
        g(&a), obs_hex("fmode", "app-initial", (unsigned)a);
    if (og)
        og(&o), obs_hex("fmode", "os-initial", (unsigned)o);
    if (p && op)
        obs_s("fmode", "p-fmode-twin-vs-plain", rel((uintptr_t)op(), (uintptr_t)p()));
    if (s && og) {
        s(0x8000);
        int c = -1;
        og(&c);
        obs_hex("fmode", "os-after-app-binary", (unsigned)c);
        // Restored through the pointer: _set_fmode refuses 0.
        if (p)
            *p() = a;
    }
    if (os && g) {
        os(0x8000);
        int c = -1;
        g(&c);
        obs_hex("fmode", "app-after-os-binary", (unsigned)c);
        if (op)
            *op() = o;
    }
}

// ------------------------------------------------------------ tz

typedef long *(__cdecl *plong_fn)(void);
typedef char **(__cdecl *ppchar_fn)(void);
typedef int(__cdecl *putenv_fn)(const char *);

static void tz_line(const char *name, plong_fn tz, pint_fn dl, plong_fn db, ppchar_fn tn) {
    head("tz", name);
    out("timezone="), dec(tz ? *tz() : -1);
    out(" daylight="), dec(dl ? *dl() : -1);
    out(" dstbias="), dec(db ? *db() : -1);
    out(" std="), put_a(tn ? tn()[0] : 0, 64);
    out(" dst="), put_a(tn ? tn()[1] : 0, 64);
    out("\n");
}

static void fam_tz(void) {
    plong_fn tz = U(plong_fn, "__timezone"), otz = U(plong_fn, "_o___timezone");
    pint_fn dl = U(pint_fn, "__daylight"), odl = U(pint_fn, "_o___daylight");
    plong_fn db = U(plong_fn, "__dstbias"), odb = U(plong_fn, "_o___dstbias");
    ppchar_fn tn = U(ppchar_fn, "__tzname"), otn = U(ppchar_fn, "_o___tzname");
    vfn ts = U(vfn, "_tzset"), ots = U(vfn, "_o__tzset");
    putenv_fn pe = U(putenv_fn, "_putenv"), ope = U(putenv_fn, "_o__putenv");
    typedef int(__cdecl * get_long_fn)(long *);
    get_long_fn ogt = U(get_long_fn, "_o__get_timezone");
    if (!tz || !otz)
        return;
    // Before any _tzset: the CRT's built-in values.
    tz_line("app-initial", tz, dl, db, tn);
    tz_line("os-initial", otz, odl, odb, otn);
    long os0 = *otz();
    if (ogt) {
        long v = -1;
        ogt(&v);
        obs_yn("tz", "o-get-timezone-matches", v == os0);
    }
    if (!ts || !pe)
        return;
    // The application's _tzset from the host's zone, then from TZ.
    ts();
    obs_yn("tz", "os-unchanged-after-app-tzset", *otz() == os0);
    long app_host = *tz();
    pe("TZ=EST5EDT");
    ts();
    obs("tz", "app-after-tz-est", *tz());
    obs_yn("tz", "os-unchanged-after-app-tz", *otz() == os0);
    if (ots) {
        ots();
        head("tz", "os-tzset-after-app-tz");
        out("est="), out(yn(*otz() == 18000)), out(" app-host-zone="), out(yn(*otz() == app_host)), out(" builtin=");
        out(yn(*otz() == os0)), out("\n");
    }
    if (ope && ots) {
        ope("TZ=CST6CDT");
        ots();
        obs_yn("tz", "os-tzset-after-os-tz-cst", *otz() == 21600);
        ts();
        obs_yn("tz", "app-tzset-after-os-tz-cst", *tz() == 21600);
        ope("TZ=");
        ots();
    }
    pe("TZ=");
    ts();
}

// ------------------------------------------------------------ settings

typedef unsigned(__cdecl *abort_beh_fn)(unsigned, unsigned);
typedef int(__cdecl *ismbblead_fn)(unsigned);

static void fam_settings(void) {
    abort_beh_fn ab = U(abort_beh_fn, "_set_abort_behavior"), oab = U(abort_beh_fn, "_o__set_abort_behavior");
    get_iph_fn gi = U(get_iph_fn, "_get_invalid_parameter_handler"),
               ogi = U(get_iph_fn, "_o__get_invalid_parameter_handler");
    iint_fn um = U(iint_fn, "_umask"), oum = U(iint_fn, "_o__umask");
    ivoid_fn gm = U(ivoid_fn, "_getmbcp"), ogm = U(ivoid_fn, "_o__getmbcp");
    iint_fn sm = U(iint_fn, "_setmbcp"), osm = U(iint_fn, "_o__setmbcp");
    ismbblead_fn lb = U(ismbblead_fn, "_ismbblead"), olb = U(ismbblead_fn, "_o__ismbblead");
    if (ab)
        obs_hex("settings", "app-abort-behavior", ab(0, 0));
    if (oab)
        obs_hex("settings", "os-abort-behavior", oab(0, 0));
    iph_t ah = gi ? gi() : 0, oh = ogi ? ogi() : 0;
    if (gi)
        obs_s("settings", "app-invalid-handler", ah ? "set" : "null");
    if (ogi) {
        obs_s("settings", "os-invalid-handler", oh ? "set" : "null");
        obs_s("settings", "os-invalid-handler-vs-app", rel((uintptr_t)oh, (uintptr_t)ah));
    }
    if (um) {
        int old = um(0);
        um(old);
        obs_hex("settings", "app-umask", (unsigned)old);
        if (oum) {
            int oold = oum(0x80);
            obs_hex("settings", "os-umask", (unsigned)oold);
            int now = um(old);
            obs_hex("settings", "app-umask-after-os-set", (unsigned)now);
            um(old);
            oum(oold);
        }
    }
    int g0 = gm ? gm() : -1;
    if (gm)
        obs("settings", "app-mbcp", g0);
    if (ogm)
        obs("settings", "os-mbcp", ogm());
    if (lb)
        obs("settings", "app-ismbblead-81", lb(0x81) != 0);
    if (olb)
        obs("settings", "os-ismbblead-81", olb(0x81) != 0);
    if (sm && gm) {
        obs("settings", "app-setmbcp-932", sm(932));
        if (ogm)
            obs("settings", "os-mbcp-after-app-932", ogm());
        if (lb)
            obs("settings", "app-ismbblead-81-932", lb(0x81) != 0);
        if (olb)
            obs("settings", "os-ismbblead-81-after-app-932", olb(0x81) != 0);
        sm(g0 < 0 ? 0 : g0);
    }
    if (osm && gm) {
        int o0 = ogm ? ogm() : 0;
        obs("settings", "os-setmbcp-932", osm(932));
        obs("settings", "app-mbcp-after-os-932", gm());
        osm(o0);
    }
    // From here on both invalid-parameter handlers are the probe's, so no
    // default handler runs in this process.
    set_iph_fn si = U(set_iph_fn, "_set_invalid_parameter_handler"),
               osi = U(set_iph_fn, "_o__set_invalid_parameter_handler");
    if (si)
        si(app_iph);
    if (osi)
        osi(os_iph);
}

// ------------------------------------------------------------ printf

typedef int(__cdecl *vsprintf_fn)(unsigned long long, char *, size_t, const char *, void *, char *);

static int call_vs(vsprintf_fn f, char *b, size_t n, const char *fmt, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, fmt);
    int r = f(0, b, n, fmt, 0, ap);
    __builtin_va_end(ap);
    return r;
}

static void pct_n(const char *name, vsprintf_fn f) {
    static char b[64];
    int n = -7;
    app_iph_ = os_iph_ = 0;
    int r = call_vs(f, b, sizeof b, "ab%n", &n);
    head("printf", name);
    out("ret="), dec(r), out(" n="), dec(n), out(" app-handler="), dec(app_iph_), out(" os-handler="), dec(os_iph_);
    out("\n");
}

static void fam_printf(void) {
    set_iph_fn si = U(set_iph_fn, "_set_invalid_parameter_handler"),
               osi = U(set_iph_fn, "_o__set_invalid_parameter_handler");
    vsprintf_fn vs = U(vsprintf_fn, "__stdio_common_vsprintf"), ovs = U(vsprintf_fn, "_o___stdio_common_vsprintf");
    iint_fn sc = U(iint_fn, "_set_printf_count_output");
    // "%n" refused goes to the invalid-parameter handler: both are replaced
    // first, so no default handler runs in this process.
    if (!si || !osi || !vs || !ovs || !sc)
        return;
    iph_t a0 = si(app_iph), o0 = osi(os_iph);
    pct_n("plain-count-off", vs);
    pct_n("twin-count-off", ovs);
    int prev = sc(1);
    pct_n("plain-app-count-on", vs);
    pct_n("twin-app-count-on", ovs);
    sc(prev);
    si(a0);
    osi(o0);
}

// ------------------------------------------------------------ process

typedef char ***(__cdecl *pppchar_fn)(void);
typedef wchar_t ***(__cdecl *pppwchar_fn)(void);
typedef wchar_t *(__cdecl *pwchar_fn)(void);
typedef char *(__cdecl *pchar_fn)(void);
typedef intptr_t(__cdecl *heap_fn)(void);
typedef void(__cdecl *app_type_fn)(int);

static void cmp_ptr(const char *name, void *plain, void *twin) {
    obs_s("process", name, rel((uintptr_t)twin, (uintptr_t)plain));
}

static void fam_process(void) {
    iint_fn cna = U(iint_fn, "_configure_narrow_argv"), ocna = U(iint_fn, "_o__configure_narrow_argv");
    iint_fn cwa = U(iint_fn, "_configure_wide_argv"), ocwa = U(iint_fn, "_o__configure_wide_argv");
    pint_fn ac = U(pint_fn, "__p___argc"), oac = U(pint_fn, "_o___p___argc");
    pppchar_fn av = U(pppchar_fn, "__p___argv"), oav = U(pppchar_fn, "_o___p___argv");
    pppwchar_fn wv = U(pppwchar_fn, "__p___wargv"), owv = U(pppwchar_fn, "_o___p___wargv");
    ppchar_fn cl = U(ppchar_fn, "__p__acmdln"), ocl = U(ppchar_fn, "_o___p__acmdln");
    pint_fn cm = U(pint_fn, "__p__commode"), ocm = U(pint_fn, "_o___p__commode");
    pppchar_fn en = U(pppchar_fn, "__p__environ"), oen = U(pppchar_fn, "_o___p__environ");
    pppwchar_fn wen = U(pppwchar_fn, "__p__wenviron"), owen = U(pppwchar_fn, "_o___p__wenviron");
    pchar_fn nw = U(pchar_fn, "_get_narrow_winmain_command_line"),
             onw = U(pchar_fn, "_o__get_narrow_winmain_command_line");
    pwchar_fn ww = U(pwchar_fn, "_get_wide_winmain_command_line"),
              oww = U(pwchar_fn, "_o__get_wide_winmain_command_line");
    heap_fn hh = U(heap_fn, "_get_heap_handle"), ohh = U(heap_fn, "_o__get_heap_handle");
    app_type_fn sat = U(app_type_fn, "_set_app_type"), osat = U(app_type_fn, "_o__set_app_type");
    ivoid_fn qat = U(ivoid_fn, "_query_app_type");
    if (ac && oac)
        cmp_ptr("p-argc", ac(), oac());
    if (av && oav)
        cmp_ptr("p-argv", av(), oav());
    if (wv && owv)
        cmp_ptr("p-wargv", wv(), owv());
    if (cl && ocl) {
        cmp_ptr("p-acmdln", cl(), ocl());
        cmp_ptr("acmdln-value", *cl(), *ocl());
    }
    if (cm && ocm) {
        cmp_ptr("p-commode", cm(), ocm());
        head("process", "commode");
        out("app="), dec(*cm()), out(" os="), dec(*ocm()), out("\n");
    }
    if (en && oen)
        cmp_ptr("p-environ", en(), oen());
    if (wen && owen)
        cmp_ptr("p-wenviron", wen(), owen());
    // Argument tables: the application's first, then the twin's.
    if (cna && av && ac) {
        obs("process", "configure-narrow-argv", cna(1));
        char **before = *av();
        head("process", "app-argv");
        out("argc="), dec(*ac()), out(" set="), out(yn(before != 0)), out("\n");
        if (ocna) {
            obs("process", "o-configure-narrow-argv", ocna(1));
            obs_s("process", "app-argv-after-twin", rel((uintptr_t)*av(), (uintptr_t)before));
            if (oav)
                cmp_ptr("argv-value", before, *oav());
            if (oac)
                obs_yn("process", "o-argc-matches", *oac() == *ac());
        }
    }
    if (cwa && wv) {
        obs("process", "configure-wide-argv", cwa(1));
        wchar_t **before = *wv();
        if (ocwa) {
            obs("process", "o-configure-wide-argv", ocwa(1));
            obs_s("process", "app-wargv-after-twin", rel((uintptr_t)*wv(), (uintptr_t)before));
            if (owv)
                cmp_ptr("wargv-value", before, *owv());
        }
    }
    if (nw && onw) {
        char *a = nw(), *b = onw();
        cmp_ptr("narrow-winmain-cmdline", a, b);
        obs_yn("process", "narrow-winmain-cmdline-same-text", aeq(a, b));
    }
    if (ww && oww) {
        wchar_t *a = ww(), *b = oww();
        cmp_ptr("wide-winmain-cmdline", a, b);
        obs_yn("process", "wide-winmain-cmdline-same-text", a && b ? weq(a, b) : a == b);
    }
    if (hh && ohh) {
        cmp_ptr("heap-handle", (void *)hh(), (void *)ohh());
        obs_s("process", "heap-handle-vs-process-heap", rel((uintptr_t)hh(), (uintptr_t)GetProcessHeap()));
    }
    if (qat && osat && sat) {
        int t0 = qat();
        obs("process", "app-type", t0);
        osat(2);
        obs("process", "app-type-after-o-set-gui", qat());
        sat(t0);
        osat(t0);
    }
}

// ------------------------------------------------------------ env

typedef char *(__cdecl *getenv_fn)(const char *);
typedef char **(__cdecl *env_tab_fn)(void);

static void env_line(const char *name, getenv_fn g, getenv_fn og, const char *var) {
    char b[8];
    DWORD n = GetEnvironmentVariableA(var, b, sizeof b);
    head("env", name);
    out("app="), put_a(g ? g(var) : "(absent)", 16);
    out(" os="), put_a(og ? og(var) : "(absent)", 16);
    out(" process="), out(n ? b : "(null)");
    out("\n");
}

static void fam_env(void) {
    getenv_fn g = U(getenv_fn, "getenv"), og = U(getenv_fn, "_o_getenv");
    putenv_fn p = U(putenv_fn, "_putenv"), op = U(putenv_fn, "_o__putenv");
    ivoid_fn ini = U(ivoid_fn, "_initialize_narrow_environment"),
             oini = U(ivoid_fn, "_o__initialize_narrow_environment");
    env_tab_fn it = U(env_tab_fn, "_get_initial_narrow_environment"),
               oit = U(env_tab_fn, "_o__get_initial_narrow_environment");
    pppchar_fn en = U(pppchar_fn, "__p__environ"), oen = U(pppchar_fn, "_o___p__environ");
    if (ini)
        obs("env", "initialize-narrow", ini());
    if (oini)
        obs("env", "o-initialize-narrow", oini());
    if (it && oit)
        obs_s("env", "initial-table-twin-vs-plain", rel((uintptr_t)oit(), (uintptr_t)it()));
    if (en && oen)
        obs_s("env", "environ-twin-vs-plain", rel((uintptr_t)*oen(), (uintptr_t)*en()));
    if (!p)
        return;
    p("MWOSA=a");
    env_line("after-app-putenv", g, og, "MWOSA");
    if (op) {
        op("MWOSB=b");
        env_line("after-os-putenv", g, og, "MWOSB");
        SetEnvironmentVariableA("MWOSC", "c");
        env_line("after-process-set", g, og, "MWOSC");
        op("MWOSB=");
        SetEnvironmentVariableA("MWOSC", 0);
    }
    p("MWOSA=");
    p("MWOSB=");
}

// ------------------------------------------------------------ streams

typedef void *(__cdecl *iob_fn)(unsigned);
typedef int(__cdecl *fflush_fn)(void *);
typedef void *(__cdecl *wfopen_fn)(const wchar_t *, const wchar_t *);
typedef int(__cdecl *fputs_fn)(const char *, void *);
typedef int(__cdecl *puts_fn)(const char *);

static void fam_streams(void) {
    iob_fn iob = U(iob_fn, "__acrt_iob_func"), oiob = U(iob_fn, "_o___acrt_iob_func");
    fflush_fn ff = U(fflush_fn, "fflush"), off = U(fflush_fn, "_o_fflush");
    ivoid_fn fa = U(ivoid_fn, "_flushall"), ofa = U(ivoid_fn, "_o__flushall");
    wfopen_fn wo = U(wfopen_fn, "_wfopen"), owo = U(wfopen_fn, "_o__wfopen");
    fputs_fn fp = U(fputs_fn, "fputs");
    fflush_fn fc = U(fflush_fn, "fclose");
    puts_fn op = U(puts_fn, "_o_puts");
    if (iob && oiob) {
        obs_s("streams", "stdout-twin-vs-plain", rel((uintptr_t)oiob(1), (uintptr_t)iob(1)));
        obs_s("streams", "stdin-twin-vs-plain", rel((uintptr_t)oiob(0), (uintptr_t)iob(0)));
    }
    if (!wo || !fp || !fc || !ff)
        return;
    void *f = wo(wpath(L"app-stream"), L"w");
    obs_yn("streams", "app-open", f != 0);
    if (!f)
        return;
    fp("abc", f);
    obs("streams", "size-buffered", fsize(L"app-stream"));
    if (off) {
        off(0);
        obs("streams", "size-after-o-fflush-null", fsize(L"app-stream"));
    }
    fp("def", f);
    if (ofa) {
        int n = ofa();
        obs("streams", "o-flushall-count", n);
        obs("streams", "size-after-o-flushall", fsize(L"app-stream"));
    }
    if (fa)
        obs("streams", "flushall-count", fa());
    if (owo) {
        void *g = owo(wpath(L"os-stream"), L"w");
        obs_yn("streams", "o-wfopen", g != 0);
        if (g) {
            if (fa)
                obs("streams", "flushall-count-with-os-stream", fa());
            if (ofa)
                obs("streams", "o-flushall-count-with-os-stream", ofa());
            fp("xyz", g);
            obs("streams", "plain-fclose-of-os-stream", fc(g));
            obs("streams", "os-stream-size", fsize(L"os-stream"));
        }
    }
    obs("streams", "fclose", fc(f));
    rm(L"app-stream");
    rm(L"os-stream");
    if (op && iob) {
        op("observe streams-o-puts-line yes");
        if (off && oiob)
            off(oiob(1));
        ff(iob(1));
    }
}

// ------------------------------------------------------------ endthread

typedef uintptr_t(__cdecl *beginthread_fn)(void(__cdecl *)(void *), unsigned, void *);
static vfn endthread_;
static HANDLE go_;

static void __cdecl thread_body(void *p) {
    (void)p;
    WaitForSingleObject(go_, 20000);
    endthread_();
}

static void end_case(const char *name, beginthread_fn bt, vfn end) {
    endthread_ = end;
    ResetEvent(go_);
    HANDLE h = (HANDLE)bt(thread_body, 0, 0);
    if (!h || h == (HANDLE)-1) {
        obs_s("endthread", name, "begin-failed");
        return;
    }
    HANDLE dup = 0;
    DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &dup, SYNCHRONIZE, FALSE, 0);
    SetEvent(go_);
    DWORD w = dup ? WaitForSingleObject(dup, 20000) : WAIT_FAILED;
    DWORD flags = 0;
    int open = GetHandleInformation(h, &flags) != 0;
    head("endthread", name);
    out("ended="), out(yn(w == WAIT_OBJECT_0)), out(" handle-closed="), out(yn(!open)), out("\n");
    if (dup)
        CloseHandle(dup);
}

static void fam_endthread(void) {
    beginthread_fn bt = U(beginthread_fn, "_beginthread");
    vfn e = U(vfn, "_endthread"), oe = U(vfn, "_o__endthread");
    go_ = CreateEventW(0, TRUE, FALSE, 0);
    if (bt && e)
        end_case("plain", bt, e);
    if (bt && oe)
        end_case("twin", bt, oe);
    CloseHandle(go_);
}

// ------------------------------------------------------------ child

typedef void *(__cdecl *signal_fn)(int, void *);
typedef int(__cdecl *atexit_fn)(vfn);

static const char *const markers_[] = {"atexit", "flushed", "handler", "oshandler", "returned"};
static WCHAR mname_[64];

/// The marker file `what` of role `role`: "<role>-<what>".
static const WCHAR *marker(const char *role, const char *what) {
    WCHAR *d = mname_;
    while (*role)
        *d++ = (WCHAR)*role++;
    *d++ = '-';
    while (*what)
        *d++ = (WCHAR)*what++;
    *d = 0;
    return mname_;
}

static const char *role_;

static void __cdecl mark_atexit(void) {
    touch(marker(role_, "atexit"));
}
static void __cdecl mark_handler(void) {
    touch(marker(role_, "handler"));
}
static void __cdecl mark_sig(int s) {
    (void)s;
    touch(marker(role_, "handler"));
}
static void __cdecl mark_term(void) {
    touch(marker(role_, "handler"));
    ExitProcess(0x71);
}
static void __cdecl mark_app_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    touch(marker(role_, "handler"));
}
static void __cdecl mark_os_iph(const wchar_t *a, const wchar_t *b, const wchar_t *c, unsigned d, uintptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    touch(marker(role_, "oshandler"));
}

/// "control" makes no call: its line is the baseline (ExitProcess with the
/// application's atexit routine and stream pending).
static const char *const roles_[] = {"control",   "exit",      "cexit",     "uexit",     "abort",    "raise",
                                     "terminate", "crtatexit", "noreturn1", "noreturn2", "osdefault", "fcloseall"};
#define NROLES (sizeof roles_ / sizeof roles_[0])

/// A child: the application's atexit routine and a buffered application
/// stream, then the role's call; "returned" if it comes back.
static void child(const char *role) {
    role_ = role;
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    abort_beh_fn ab = U(abort_beh_fn, "_set_abort_behavior"), oab = U(abort_beh_fn, "_o__set_abort_behavior");
    if (ab)
        ab(0, 3);
    if (oab)
        oab(0, 3);
    atexit_fn ae = U(atexit_fn, "_crt_atexit");
    wfopen_fn wo = U(wfopen_fn, "_wfopen");
    fputs_fn fp = U(fputs_fn, "fputs");
    if (ae)
        ae(mark_atexit);
    if (wo && fp) {
        void *f = wo(wpath(marker(role, "flushed")), L"w");
        if (f)
            fp("data", f);
    }
    if (same(role, "exit")) {
        typedef void(__cdecl * exit_fn)(int);
        exit_fn x = U(exit_fn, "_o_exit");
        if (x)
            x(5);
    } else if (same(role, "cexit")) {
        vfn x = U(vfn, "_o__cexit");
        if (x)
            x();
    } else if (same(role, "uexit")) {
        typedef void(__cdecl * exit_fn)(int);
        exit_fn x = U(exit_fn, "_o__exit");
        if (x)
            x(7);
    } else if (same(role, "abort")) {
        signal_fn s = U(signal_fn, "signal");
        vfn x = U(vfn, "_o_abort");
        if (s && x) {
            s(22, (void *)mark_sig);
            x();
        }
    } else if (same(role, "raise")) {
        signal_fn s = U(signal_fn, "signal");
        iint_fn x = U(iint_fn, "_o_raise");
        if (s && x) {
            s(15, (void *)mark_sig);
            x(15);
        }
    } else if (same(role, "terminate")) {
        set_term_fn st = U(set_term_fn, "set_terminate");
        vfn x = U(vfn, "_o_terminate");
        if (st && x) {
            st(mark_term);
            x();
        }
    } else if (same(role, "crtatexit")) {
        atexit_fn x = U(atexit_fn, "_o__crt_atexit");
        typedef void(__cdecl * exit_fn)(int);
        exit_fn e = U(exit_fn, "exit");
        if (x && e) {
            x(mark_handler);
            e(4);
        }
    } else if (same(role, "noreturn1") || same(role, "noreturn2")) {
        set_iph_fn si = U(set_iph_fn, "_set_invalid_parameter_handler");
        set_iph_fn osi = U(set_iph_fn, "_o__set_invalid_parameter_handler");
        vfn x = U(vfn, "_o__invalid_parameter_noinfo_noreturn");
        if (si && x) {
            si(mark_app_iph);
            if (same(role, "noreturn2") && osi)
                osi(mark_os_iph);
            x();
        }
    } else if (same(role, "osdefault")) {
        vfn x = U(vfn, "_o__invalid_parameter_noinfo");
        if (x)
            x();
    } else if (same(role, "fcloseall")) {
        ivoid_fn x = U(ivoid_fn, "_o__fcloseall");
        if (x)
            obs("child", "fcloseall-count", x());
    }
    touch(marker(role, "returned"));
    ExitProcess(0x77);
}

static void run_child(const char *role) {
    static WCHAR cmd[MAX_PATH + 128];
    WCHAR *e = wput(cmd, L"\"");
    e = wput(e, selfw_);
    e = wput(e, L"\" @");
    for (const char *r = role; *r; r++)
        *e++ = (WCHAR)*r;
    *e++ = ' ';
    wnum(e, GetCurrentProcessId());
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(selfw_, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        head("child", role);
        out("create-failed "), dec(GetLastError()), out("\n");
        return;
    }
    DWORD w = WaitForSingleObject(pi.hProcess, 20000);
    DWORD code = 0;
    head("child", role);
    if (w != WAIT_OBJECT_0) {
        TerminateProcess(pi.hProcess, 0x7ffd);
        WaitForSingleObject(pi.hProcess, 5000);
        out("timeout");
    } else {
        GetExitCodeProcess(pi.hProcess, &code);
        out("code="), hex(code);
    }
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    for (unsigned i = 0; i < sizeof markers_ / sizeof markers_[0]; i++) {
        long long sz = fsize(marker(role, markers_[i]));
        out(" "), out(markers_[i]), out("=");
        if (i == 1)
            out(sz < 0 ? "no-file" : yn(sz > 0));
        else
            out(yn(sz >= 0));
        rm(marker(role, markers_[i]));
    }
    out("\n");
}

static unsigned child_at_;
static char child_name_[32];

static void fam_child(void) {
    run_child(roles_[child_at_]);
}

// ------------------------------------------------------------ entry

static void work_dir(DWORD pid) {
    own_dir(dirw_, MAX_PATH);
    WCHAR *e = dirw_ + wlen(dirw_);
    wput(e, L"m11ostw-");
    wnum(e + 8, pid);
    wput(dirw_ + wlen(dirw_), L"\\");
}

void entry(void) {
    ucrt_ = LoadLibraryA("ucrtbase.dll");
    GetModuleFileNameW(0, selfw_, MAX_PATH);
    // A child: "@<role> <parent pid>".
    for (unsigned i = 0; i < NROLES; i++) {
        char w[16];
        w[0] = '@';
        unsigned k = 0;
        while (roles_[i][k] && k < 14) {
            w[k + 1] = roles_[i][k];
            k++;
        }
        w[k + 1] = 0;
        int at = arg_at(w);
        if (at) {
            work_dir((DWORD)arg_num(at));
            child(roles_[i]);
        }
    }
    obs_yn("probe", "ucrtbase-loaded", ucrt_ != 0);
    work_dir(GetCurrentProcessId());
    obs_yn("probe", "work-directory", CreateDirectoryW(dirw_, 0) != 0);
    static const struct {
        const char *name;
        void (*f)(void);
    } fams[] = {
        {"settings", fam_settings}, {"locale", fam_locale},   {"rand", fam_rand},
        {"token", fam_token},       {"buffers", fam_buffers}, {"newh", fam_newh},
        {"terminate", fam_terminate}, {"fmode", fam_fmode},   {"tz", fam_tz},
        {"printf", fam_printf},     {"process", fam_process}, {"env", fam_env},
        {"streams", fam_streams},   {"endthread", fam_endthread},
    };
    if (!ucrt_)
        goto end;
    for (unsigned i = 0; i < sizeof fams / sizeof fams[0]; i++)
        if (!fam(fams[i].name, fams[i].f))
            goto end;
    // One child per family run: a child waits at most 20 s.
    for (child_at_ = 0; child_at_ < NROLES; child_at_++) {
        char *d = child_name_;
        for (const char *t = "child-"; *t;)
            *d++ = *t++;
        for (const char *t = roles_[child_at_]; *t;)
            *d++ = *t++;
        *d = 0;
        if (!fam(child_name_, fam_child))
            goto end;
    }
end:
    obs_yn("probe", "work-directory-removed", RemoveDirectoryW(dirw_) != 0);
    out("observe done 1\n");
    ExitProcess(0);
}
