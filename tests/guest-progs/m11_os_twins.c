// level: crt
// cflags: -Wno-deprecated-declarations
//
// M11 (D154, D886, D887): the OS-mode twins D887 classes K1 (aliases) and
// K2 (adapters over the plain function's core), less the 28 the native run
// of m11_os_twins_probe moved to the locale class (the wide ctype
// functions, the case-insensitive compares and the floating-point
// conversions). Then (D888) the twins whose state native run r1 of the
// probe (GitHub run 49624938243, docs/m11-evidence/os-twins/) shows shared
// with the application: argv, the command line, _commode, the app type, the
// heap handle, _umask, the stream table and the on-exit tables exit runs;
// each of those checks names the r1 line it rests on. Every plain function
// and twin is found by name in ucrtbase, so a missing export is a FAIL
// line, not a load failure.
//
//   k1.*     the alias returns what the plain function returns
//   same.*   the twin returns the plain function's very pointer (D888)
//   shared.* the twin acts on the state the application sees (D888)
//   child.*  an exit twin in a child process: exit code and markers
//   ok.*     the twin's success result equals the plain function's
//   os.*     a failing twin sets the OS errno (and _doserrno where named),
//            calls the OS invalid-parameter handler when the plain function
//            calls the application's, and leaves the application's errno,
//            _doserrno and handler alone
//   app.*    once per family: the failing plain function leaves the OS
//            state alone
//
// Both thread-local handlers are installed and count their calls; both
// errno and _doserrno copies are seeded with sentinels before each error
// case. Self-checking (oracle = no): Wine is not the reference for the OS
// state (D49). Prints names and results only.
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/locking.h>
#include <sys/stat.h>
#include <time.h>
#include <wchar.h>
#include <windows.h>

static HMODULE ucrt;
static int checks, failures;
static int app_hits, os_hits;

static void *sym(const char *name) {
    return (void *)GetProcAddress(ucrt, name);
}

static void check(const char *what, const char *name, int ok) {
    checks++;
    if (!ok) {
        printf("FAIL %s %s\n", what, name);
        failures++;
    }
}

static void app_handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    app_hits++;
}

static void os_handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    os_hits++;
}

typedef void (*Handler)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, uintptr_t);
typedef Handler (*SetHandler)(Handler);
typedef int *(*ErrnoFn)(void);
typedef int (*GetDos)(unsigned long *);
typedef int (*SetDos)(unsigned long);

static ErrnoFn app_errno, os_errno;
static GetDos app_get_dos, os_get_dos;
static SetDos app_set_dos, os_set_dos;

enum { APP_ERRNO = 1111, OS_ERRNO = 2222, APP_DOS = 3333, OS_DOS = 4444 };

static void seed(void) {
    *app_errno() = APP_ERRNO;
    *os_errno() = OS_ERRNO;
    app_set_dos(APP_DOS);
    os_set_dos(OS_DOS);
    app_hits = os_hits = 0;
}

static unsigned long dos_of(GetDos get) {
    unsigned long v = 0;
    get(&v);
    return v;
}

// After a failing twin: the OS errno is want (dos, if nonzero, the OS
// _doserrno), the OS handler ran when handler, the application's copies
// are untouched.
static void os_failed(const char *name, int want, int handler, unsigned long dos) {
    check("os.errno", name, *os_errno() == want);
    check("os.app-errno", name, *app_errno() == APP_ERRNO);
    check("os.handler", name, os_hits == (handler ? 1 : 0));
    check("os.app-handler", name, app_hits == 0);
    check("os.app-doserrno", name, dos_of(app_get_dos) == APP_DOS);
    if (dos)
        check("os.doserrno", name, dos_of(os_get_dos) == dos);
}

// After a failing plain function: the mirror image.
static void app_failed(const char *name, int want, int handler) {
    check("app.errno", name, *app_errno() == want);
    check("app.os-errno", name, *os_errno() == OS_ERRNO);
    check("app.handler", name, app_hits == (handler ? 1 : 0));
    check("app.os-handler", name, os_hits == 0);
    check("app.os-doserrno", name, dos_of(os_get_dos) == OS_DOS);
}

#define P(T, n) ((T)sym(#n))
#define O(T, n) ((T)sym("_o_" #n))
#define OS_ERR(n, want, h, dos, call) \
    do { \
        seed(); \
        (void)(call); \
        os_failed(#n, want, h, dos); \
    } while (0)
#define APP_ERR(n, want, h, call) \
    do { \
        seed(); \
        (void)(call); \
        app_failed(#n, want, h); \
    } while (0)
#define SAME(tag, n, a, b) check(tag, #n, (a) == (b))

// Every name this program calls, plain and twin: all must resolve first.
static const char *const NAMES[] = {
    // K1
    "memset", "wcscpy", "_tolower", "_toupper", "_ismbcspace", "free", "_free_base", "_aligned_free", "_heapmin",
    "_resetstkoflw", "_endthreadex", "_seh_filter_dll", "_get_wide_winmain_command_line",
    // convert
    "atoi", "atol", "atoll", "_atoi64", "_wtoi", "_wtol", "strtol", "strtoul", "strtoll", "strtoull", "_strtoi64",
    "_strtoui64", "wcstol", "wcstoul", "wcstoll", "wcstoull", "_wcstoi64", "_wcstoui64", "_itoa", "_ltoa", "_ultoa",
    "_i64toa", "_ui64toa", "_itoa_s", "_i64toa_s", "_ui64toa_s", "_ui64tow_s", "_itow_s", "_ltow_s", "_ultow_s",
    // secure strings, duplicates
    "strcpy_s", "wcscpy_s", "strncpy_s", "wcsncpy_s", "strcat_s", "wcscat_s", "strncat_s", "wcsncat_s", "wmemcpy_s",
    "strtok_s", "wcstok_s", "strerror_s", "_strdup", "_wcsdup",
    // sort, search, paths, time, heap queries
    "qsort", "qsort_s", "bsearch", "rand_s", "_splitpath", "_splitpath_s", "_wsplitpath", "_wsplitpath_s",
    "_wmakepath_s", "_gmtime64_s", "asctime_s", "_wasctime_s", "_mkgmtime64", "_difftime64", "_msize", "_expand",
    "_aligned_msize",
    // invalid parameter, threads
    "_invalid_parameter_noinfo", "_invalid_parameter_noinfo_noreturn", "_beginthread", "_beginthreadex",
    // descriptors, wide names
    "_chsize_s", "_close", "_commit", "_dup", "_dup2", "_filelengthi64", "_fstat64", "_futime64", "_get_osfhandle",
    "_isatty", "_locking", "_lseek", "_lseeki64", "_read", "_setmode", "_telli64", "_write", "_findclose",
    "_getdrive", "_waccess", "_wchmod", "_wfullpath", "_wgetcwd", "_wmkdir", "_wremove", "_wrename", "_wrmdir",
    "_wstat64", "_wstat64i32", "_wunlink",
    // streams
    "clearerr", "clearerr_s", "feof", "ferror", "fgetc", "_fgetc_nolock", "fgetpos", "fgets", "_fileno", "fputc",
    "_fputc_nolock", "fputs", "fread", "fseek", "_fseeki64", "fsetpos", "ftell", "_ftelli64", "fwrite",
    "_get_stream_buffer_pointers", "getc", "_lock_file", "putc", "rewind", "setbuf", "setvbuf", "ungetc",
    "_unlock_file",
    // D888: shared state
    "__p___argc", "__p___argv", "__p___wargv", "__p__acmdln", "_get_narrow_winmain_command_line", "__p__commode",
    "_set_app_type", "_get_heap_handle", "_umask", "_configure_wide_argv", "__acrt_iob_func", "puts", "putchar",
    "getchar", "fflush", "_flushall", "fclose", "_fcloseall", "exit", "_exit", "_cexit", "_crt_atexit",
};

static int resolve_all(void) {
    int missing = 0;
    char twin[64];
    for (size_t i = 0; i < sizeof NAMES / sizeof *NAMES; i++) {
        snprintf(twin, sizeof twin, "_o_%s", NAMES[i]);
        if (!sym(NAMES[i]) || !sym(twin)) {
            printf("FAIL missing %s\n", NAMES[i]);
            missing++;
        }
    }
    printf("names %u resolved %s\n", (unsigned)(sizeof NAMES / sizeof *NAMES), missing ? "no" : "yes");
    return missing == 0;
}

// ------------------------------------------------------------------ K1

static unsigned __stdcall ends_with_42(void *endthreadex) {
    ((void (*)(unsigned))endthreadex)(42);
    return 0;
}

typedef uintptr_t (*BeginEx)(void *, unsigned, unsigned(__stdcall *)(void *), void *, unsigned, unsigned *);

static void k1(void) {
    char a[8], b[8];
    P(void *(*)(void *, int, size_t), memset)(a, 'x', sizeof a);
    O(void *(*)(void *, int, size_t), memset)(b, 'x', sizeof b);
    check("k1", "memset", memcmp(a, b, sizeof a) == 0);
    wchar_t wa[8], wb[8];
    P(wchar_t * (*)(wchar_t *, const wchar_t *), wcscpy)(wa, L"twin");
    O(wchar_t * (*)(wchar_t *, const wchar_t *), wcscpy)(wb, L"twin");
    check("k1", "wcscpy", wcscmp(wa, wb) == 0);
    typedef int (*IntInt)(int);
    SAME("k1", _tolower, P(IntInt, _tolower)('A'), O(IntInt, _tolower)('A'));
    SAME("k1", _toupper, P(IntInt, _toupper)('a'), O(IntInt, _toupper)('a'));
    typedef int (*IntUint)(unsigned);
    SAME("k1", _ismbcspace, P(IntUint, _ismbcspace)(' '), O(IntUint, _ismbcspace)(' '));
    SAME("k1", _ismbcspace.x, P(IntUint, _ismbcspace)('x'), O(IntUint, _ismbcspace)('x'));
    typedef void (*Free)(void *);
    O(Free, free)(malloc(16));
    O(Free, free)(NULL);
    O(Free, _free_base)(malloc(16));
    O(Free, _aligned_free)(_aligned_malloc(32, 64));
    check("k1", "free", 1);
    typedef int (*IntVoid)(void);
    SAME("k1", _heapmin, P(IntVoid, _heapmin)(), O(IntVoid, _heapmin)());
    SAME("k1", _resetstkoflw, P(IntVoid, _resetstkoflw)(), O(IntVoid, _resetstkoflw)());
    typedef int (*Filter)(unsigned long, void *);
    SAME("k1", _seh_filter_dll, P(Filter, _seh_filter_dll)(0xC0000005, NULL),
         O(Filter, _seh_filter_dll)(0xC0000005, NULL));
    typedef wchar_t *(*Cmd)(void);
    SAME("k1", _get_wide_winmain_command_line, P(Cmd, _get_wide_winmain_command_line)(),
         O(Cmd, _get_wide_winmain_command_line)());
    uintptr_t h = P(BeginEx, _beginthreadex)(NULL, 0, ends_with_42, sym("_o__endthreadex"), 0, NULL);
    DWORD code = 0;
    check("k1.started", "_endthreadex", h != 0);
    if (h) {
        WaitForSingleObject((HANDLE)h, INFINITE);
        GetExitCodeThread((HANDLE)h, &code);
        CloseHandle((HANDLE)h);
    }
    check("k1", "_endthreadex", code == 42);
}

// ------------------------------------------------------------- convert

typedef long (*StrtoL)(const char *, char **, int);
typedef unsigned long (*StrtoUL)(const char *, char **, int);
typedef long long (*StrtoLL)(const char *, char **, int);
typedef unsigned long long (*StrtoULL)(const char *, char **, int);
typedef long (*WcstoL)(const wchar_t *, wchar_t **, int);
typedef unsigned long (*WcstoUL)(const wchar_t *, wchar_t **, int);
typedef long long (*WcstoLL)(const wchar_t *, wchar_t **, int);
typedef unsigned long long (*WcstoULL)(const wchar_t *, wchar_t **, int);
typedef int (*AtoI)(const char *);
typedef long long (*AtoLL)(const char *);
typedef int (*WtoI)(const wchar_t *);
typedef char *(*ItoA)(int, char *, int);
typedef char *(*UtoA)(unsigned long, char *, int);
typedef char *(*I64toA)(long long, char *, int);
typedef char *(*U64toA)(unsigned long long, char *, int);
typedef int (*ItoAS)(int, char *, size_t, int);
typedef int (*I64toAS)(long long, char *, size_t, int);
typedef int (*U64toAS)(unsigned long long, char *, size_t, int);
typedef int (*U64toWS)(unsigned long long, wchar_t *, size_t, int);
typedef int (*ItoWS)(int, wchar_t *, size_t, int);
typedef int (*UtoWS)(unsigned long, wchar_t *, size_t, int);

// strto* and wcsto*: value and end equal on a success; NULL is the OS
// state's invalid parameter.
#define STRTO(T, n, text) \
    do { \
        char *pe = NULL, *oe = NULL; \
        check("ok", #n, P(T, n)(text, &pe, 10) == O(T, n)(text, &oe, 10) && pe == oe); \
        OS_ERR(n, EINVAL, 1, 0, O(T, n)(NULL, NULL, 10)); \
    } while (0)
#define WCSTO(T, n, text) \
    do { \
        wchar_t *pe = NULL, *oe = NULL; \
        check("ok", #n, P(T, n)(text, &pe, 16) == O(T, n)(text, &oe, 16) && pe == oe); \
        OS_ERR(n, EINVAL, 1, 0, O(T, n)(NULL, NULL, 16)); \
    } while (0)
#define TOA(T, n, v, radix) \
    do { \
        char pb[72], ob[72]; \
        P(T, n)(v, pb, radix); \
        O(T, n)(v, ob, radix); \
        check("ok", #n, strcmp(pb, ob) == 0); \
        OS_ERR(n, EINVAL, 1, 0, O(T, n)(v, NULL, radix)); \
    } while (0)
#define TOA_S(T, C, n, v) \
    do { \
        C pb[72] = {0}, ob[72] = {0}; \
        int pr = P(T, n)(v, pb, 72, 10), orr = O(T, n)(v, ob, 72, 10); \
        check("ok", #n, pr == 0 && orr == 0 && memcmp(pb, ob, sizeof pb[0] * 8) == 0); \
        OS_ERR(n, ERANGE, 1, 0, O(T, n)(v, ob, 2, 10)); \
    } while (0)

static void convert(void) {
    STRTO(StrtoL, strtol, "  -123x");
    STRTO(StrtoUL, strtoul, "4000000000");
    STRTO(StrtoLL, strtoll, "-9000000000");
    STRTO(StrtoULL, strtoull, "18000000000000000000");
    STRTO(StrtoLL, _strtoi64, "77");
    STRTO(StrtoULL, _strtoui64, "88");
    WCSTO(WcstoL, wcstol, L"-ff");
    WCSTO(WcstoUL, wcstoul, L"fffffff0");
    WCSTO(WcstoLL, wcstoll, L"7fffffffff");
    WCSTO(WcstoULL, wcstoull, L"ffffffffffff");
    WCSTO(WcstoLL, _wcstoi64, L"-10");
    WCSTO(WcstoULL, _wcstoui64, L"10");
    // An overflow is ERANGE in the OS errno, without a handler.
    OS_ERR(strtol, ERANGE, 0, 0, O(StrtoL, strtol)("99999999999", NULL, 10));
    APP_ERR(strtol, ERANGE, 0, P(StrtoL, strtol)("99999999999", NULL, 10));
    APP_ERR(strtol, EINVAL, 1, P(StrtoL, strtol)(NULL, NULL, 10));

    SAME("ok", atoi, P(AtoI, atoi)(" 42z"), O(AtoI, atoi)(" 42z"));
    SAME("ok", atol, P(AtoI, atol)("-7"), O(AtoI, atol)("-7"));
    SAME("ok", atoll, P(AtoLL, atoll)("123456789012"), O(AtoLL, atoll)("123456789012"));
    SAME("ok", _atoi64, P(AtoLL, _atoi64)("-5"), O(AtoLL, _atoi64)("-5"));
    SAME("ok", _wtoi, P(WtoI, _wtoi)(L"19"), O(WtoI, _wtoi)(L"19"));
    SAME("ok", _wtol, P(WtoI, _wtol)(L"-19"), O(WtoI, _wtol)(L"-19"));
    OS_ERR(atoi, EINVAL, 1, 0, O(AtoI, atoi)(NULL));
    OS_ERR(atol, EINVAL, 1, 0, O(AtoI, atol)(NULL));
    OS_ERR(atoll, EINVAL, 1, 0, O(AtoLL, atoll)(NULL));
    OS_ERR(_atoi64, EINVAL, 1, 0, O(AtoLL, _atoi64)(NULL));
    OS_ERR(_wtoi, EINVAL, 1, 0, O(WtoI, _wtoi)(NULL));
    OS_ERR(_wtol, EINVAL, 1, 0, O(WtoI, _wtol)(NULL));

    TOA(ItoA, _itoa, -42, 10);
    TOA(ItoA, _ltoa, -43, 10);
    TOA(UtoA, _ultoa, 0xdeadu, 16);
    TOA(I64toA, _i64toa, -1234567890123LL, 10);
    TOA(U64toA, _ui64toa, 0xfedcba987654ULL, 36);

    TOA_S(ItoAS, char, _itoa_s, -1234);
    TOA_S(I64toAS, char, _i64toa_s, -12345678901LL);
    TOA_S(U64toAS, char, _ui64toa_s, 12345678901ULL);
    TOA_S(U64toWS, wchar_t, _ui64tow_s, 12345678901ULL);
    TOA_S(ItoWS, wchar_t, _itow_s, -1234);
    TOA_S(ItoWS, wchar_t, _ltow_s, -4321);
    TOA_S(UtoWS, wchar_t, _ultow_s, 4321);
}

// ------------------------------------------------ secure strings, duplicates

typedef int (*CopyS)(char *, size_t, const char *);
typedef int (*WCopyS)(wchar_t *, size_t, const wchar_t *);
typedef int (*NCopyS)(char *, size_t, const char *, size_t);
typedef int (*WNCopyS)(wchar_t *, size_t, const wchar_t *, size_t);
typedef char *(*TokS)(char *, const char *, char **);
typedef wchar_t *(*WTokS)(wchar_t *, const wchar_t *, wchar_t **);
typedef int (*StrerrorS)(char *, size_t, int);
typedef char *(*Strdup)(const char *);
typedef wchar_t *(*Wcsdup)(const wchar_t *);

#define COPY_S(T, C, n, init, src) \
    do { \
        C pb[16] = init, ob[16] = init; \
        int pr = P(T, n)(pb, 16, src), orr = O(T, n)(ob, 16, src); \
        check("ok", #n, pr == 0 && orr == 0 && memcmp(pb, ob, sizeof pb) == 0); \
        OS_ERR(n, EINVAL, 1, 0, O(T, n)(NULL, 16, src)); \
    } while (0)
#define NCOPY_S(T, C, n, init, src) \
    do { \
        C pb[16] = init, ob[16] = init; \
        int pr = P(T, n)(pb, 16, src, 2), orr = O(T, n)(ob, 16, src, 2); \
        check("ok", #n, pr == 0 && orr == 0 && memcmp(pb, ob, sizeof pb) == 0); \
        OS_ERR(n, EINVAL, 1, 0, O(T, n)(NULL, 16, src, 2)); \
    } while (0)

static void strings(void) {
    COPY_S(CopyS, char, strcpy_s, "x", "abc");
    COPY_S(WCopyS, wchar_t, wcscpy_s, L"x", L"abc");
    COPY_S(CopyS, char, strcat_s, "x", "abc");
    COPY_S(WCopyS, wchar_t, wcscat_s, L"x", L"abc");
    NCOPY_S(NCopyS, char, strncpy_s, "x", "abc");
    NCOPY_S(WNCopyS, wchar_t, wcsncpy_s, L"x", L"abc");
    NCOPY_S(NCopyS, char, strncat_s, "x", "abc");
    NCOPY_S(WNCopyS, wchar_t, wcsncat_s, L"x", L"abc");
    {
        wchar_t pb[4] = {0}, ob[4] = {0};
        int pr = P(WNCopyS, wmemcpy_s)(pb, 4, L"abc", 3), orr = O(WNCopyS, wmemcpy_s)(ob, 4, L"abc", 3);
        check("ok", "wmemcpy_s", pr == 0 && orr == 0 && memcmp(pb, ob, sizeof pb) == 0);
        OS_ERR(wmemcpy_s, EINVAL, 1, 0, O(WNCopyS, wmemcpy_s)(NULL, 4, L"abc", 3));
    }
    {
        char pb[] = "a,b", ob[] = "a,b";
        char *pc = NULL, *oc = NULL;
        char *pt = P(TokS, strtok_s)(pb, ",", &pc), *ot = O(TokS, strtok_s)(ob, ",", &oc);
        check("ok", "strtok_s", pt && ot && strcmp(pt, ot) == 0 && pc - pb == oc - ob);
        oc = NULL;
        OS_ERR(strtok_s, EINVAL, 1, 0, O(TokS, strtok_s)(NULL, ",", &oc));
    }
    {
        wchar_t pb[] = L"a,b", ob[] = L"a,b";
        wchar_t *pc = NULL, *oc = NULL;
        wchar_t *pt = P(WTokS, wcstok_s)(pb, L",", &pc), *ot = O(WTokS, wcstok_s)(ob, L",", &oc);
        check("ok", "wcstok_s", pt && ot && wcscmp(pt, ot) == 0 && pc - pb == oc - ob);
        oc = NULL;
        OS_ERR(wcstok_s, EINVAL, 1, 0, O(WTokS, wcstok_s)(NULL, L",", &oc));
    }
    {
        char pb[64], ob[64];
        int pr = P(StrerrorS, strerror_s)(pb, sizeof pb, ENOENT), orr = O(StrerrorS, strerror_s)(ob, sizeof ob, ENOENT);
        check("ok", "strerror_s", pr == orr && strcmp(pb, ob) == 0);
        OS_ERR(strerror_s, EINVAL, 1, 0, O(StrerrorS, strerror_s)(NULL, 0, ENOENT));
    }
    APP_ERR(strcpy_s, EINVAL, 1, P(CopyS, strcpy_s)(NULL, 16, "abc"));
    {
        char *d = O(Strdup, _strdup)("twin");
        check("ok", "_strdup", d && strcmp(d, "twin") == 0);
        free(d);
        check("ok", "_strdup.null", O(Strdup, _strdup)(NULL) == NULL);
        wchar_t *w = O(Wcsdup, _wcsdup)(L"twin");
        check("ok", "_wcsdup", w && wcscmp(w, L"twin") == 0);
        free(w);
        check("ok", "_wcsdup.null", O(Wcsdup, _wcsdup)(NULL) == NULL);
    }
}

// ------------------------------------- sort, search, paths, time, heap queries

static int cmp_int(const void *a, const void *b) {
    return *(const int *)a - *(const int *)b;
}

static int cmp_int_s(void *context, const void *a, const void *b) {
    (void)context;
    return *(const int *)a - *(const int *)b;
}

typedef void (*Qsort)(void *, size_t, size_t, int (*)(const void *, const void *));
typedef void (*QsortS)(void *, size_t, size_t, int (*)(void *, const void *, const void *), void *);
typedef void *(*Bsearch)(const void *, const void *, size_t, size_t, int (*)(const void *, const void *));
typedef int (*RandS)(unsigned *);
typedef void (*Split)(const char *, char *, char *, char *, char *);
typedef int (*SplitS)(const char *, char *, size_t, char *, size_t, char *, size_t, char *, size_t);
typedef void (*WSplit)(const wchar_t *, wchar_t *, wchar_t *, wchar_t *, wchar_t *);
typedef int (*WSplitS)(const wchar_t *, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t, wchar_t *, size_t);
typedef int (*WMakeS)(wchar_t *, size_t, const wchar_t *, const wchar_t *, const wchar_t *, const wchar_t *);
typedef int (*GmtimeS)(struct tm *, const __time64_t *);
typedef int (*AsctimeS)(char *, size_t, const struct tm *);
typedef int (*WAsctimeS)(wchar_t *, size_t, const struct tm *);
typedef __time64_t (*Mkgmtime)(struct tm *);
typedef double (*Difftime)(__time64_t, __time64_t);
typedef size_t (*Msize)(void *);
typedef void *(*Expand)(void *, size_t);
typedef size_t (*AlignedMsize)(void *, size_t, size_t);

static void sorts_paths_time_heap(void) {
    int pa[] = {5, 1, 4, 2, 3}, oa[] = {5, 1, 4, 2, 3};
    P(Qsort, qsort)(pa, 5, sizeof(int), cmp_int);
    O(Qsort, qsort)(oa, 5, sizeof(int), cmp_int);
    check("ok", "qsort", memcmp(pa, oa, sizeof pa) == 0 && oa[0] == 1 && oa[4] == 5);
    OS_ERR(qsort, EINVAL, 1, 0, O(Qsort, qsort)(oa, 5, sizeof(int), NULL));
    APP_ERR(qsort, EINVAL, 1, P(Qsort, qsort)(oa, 5, sizeof(int), NULL));
    int pb[] = {9, 7, 8}, ob[] = {9, 7, 8};
    P(QsortS, qsort_s)(pb, 3, sizeof(int), cmp_int_s, NULL);
    O(QsortS, qsort_s)(ob, 3, sizeof(int), cmp_int_s, NULL);
    check("ok", "qsort_s", memcmp(pb, ob, sizeof pb) == 0 && ob[0] == 7);
    OS_ERR(qsort_s, EINVAL, 1, 0, O(QsortS, qsort_s)(ob, 3, sizeof(int), NULL, NULL));
    int key = 4;
    SAME("ok", bsearch, P(Bsearch, bsearch)(&key, oa, 5, sizeof(int), cmp_int),
         O(Bsearch, bsearch)(&key, oa, 5, sizeof(int), cmp_int));
    OS_ERR(bsearch, EINVAL, 1, 0, O(Bsearch, bsearch)(NULL, oa, 5, sizeof(int), cmp_int));
    unsigned r = 0;
    check("ok", "rand_s", O(RandS, rand_s)(&r) == P(RandS, rand_s)(&r));
    OS_ERR(rand_s, EINVAL, 1, 0, O(RandS, rand_s)(NULL));

    const char *path = "C:\\dir\\sub\\file.txt";
    char pd[8], pr[64], pf[64], pe[16], od[8], orr[64], of[64], oe[16];
    P(Split, _splitpath)(path, pd, pr, pf, pe);
    O(Split, _splitpath)(path, od, orr, of, oe);
    check("ok", "_splitpath", !strcmp(pd, od) && !strcmp(pr, orr) && !strcmp(pf, of) && !strcmp(pe, oe));
    OS_ERR(_splitpath, EINVAL, 1, 0, O(Split, _splitpath)(NULL, od, orr, of, oe));
    int a = P(SplitS, _splitpath_s)(path, pd, 8, pr, 64, pf, 64, pe, 16);
    int b = O(SplitS, _splitpath_s)(path, od, 8, orr, 64, of, 64, oe, 16);
    check("ok", "_splitpath_s", a == 0 && b == 0 && !strcmp(pr, orr) && !strcmp(pe, oe));
    OS_ERR(_splitpath_s, ERANGE, 0, 0, O(SplitS, _splitpath_s)(path, od, 8, orr, 2, of, 64, oe, 16));
    APP_ERR(_splitpath_s, ERANGE, 0, P(SplitS, _splitpath_s)(path, od, 8, orr, 2, of, 64, oe, 16));
    const wchar_t *wpath = L"D:\\a\\b.c";
    wchar_t wd[8], wr[32], wf[32], we[8], xd[8], xr[32], xf[32], xe[8];
    P(WSplit, _wsplitpath)(wpath, wd, wr, wf, we);
    O(WSplit, _wsplitpath)(wpath, xd, xr, xf, xe);
    check("ok", "_wsplitpath", !wcscmp(wd, xd) && !wcscmp(wr, xr) && !wcscmp(wf, xf) && !wcscmp(we, xe));
    OS_ERR(_wsplitpath, EINVAL, 1, 0, O(WSplit, _wsplitpath)(NULL, xd, xr, xf, xe));
    a = P(WSplitS, _wsplitpath_s)(wpath, wd, 8, wr, 32, wf, 32, we, 8);
    b = O(WSplitS, _wsplitpath_s)(wpath, xd, 8, xr, 32, xf, 32, xe, 8);
    check("ok", "_wsplitpath_s", a == 0 && b == 0 && !wcscmp(wf, xf));
    OS_ERR(_wsplitpath_s, EINVAL, 1, 0, O(WSplitS, _wsplitpath_s)(NULL, xd, 8, xr, 32, xf, 32, xe, 8));
    wchar_t pm[64], om[64];
    a = P(WMakeS, _wmakepath_s)(pm, 64, L"c", L"\\d\\", L"f", L"x");
    b = O(WMakeS, _wmakepath_s)(om, 64, L"c", L"\\d\\", L"f", L"x");
    check("ok", "_wmakepath_s", a == 0 && b == 0 && !wcscmp(pm, om));
    OS_ERR(_wmakepath_s, EINVAL, 1, 0, O(WMakeS, _wmakepath_s)(NULL, 64, L"c", NULL, L"f", NULL));

    __time64_t t = 86400 * 365;
    struct tm ptm, otm;
    a = P(GmtimeS, _gmtime64_s)(&ptm, &t);
    b = O(GmtimeS, _gmtime64_s)(&otm, &t);
    check("ok", "_gmtime64_s", a == 0 && b == 0 && memcmp(&ptm, &otm, sizeof ptm) == 0);
    OS_ERR(_gmtime64_s, EINVAL, 1, 0, O(GmtimeS, _gmtime64_s)(NULL, &t));
    APP_ERR(_gmtime64_s, EINVAL, 1, P(GmtimeS, _gmtime64_s)(NULL, &t));
    char pt[32], ot[32];
    a = P(AsctimeS, asctime_s)(pt, 32, &ptm);
    b = O(AsctimeS, asctime_s)(ot, 32, &otm);
    check("ok", "asctime_s", a == 0 && b == 0 && !strcmp(pt, ot));
    OS_ERR(asctime_s, EINVAL, 1, 0, O(AsctimeS, asctime_s)(ot, 10, &otm));
    wchar_t pw[32], ow[32];
    a = P(WAsctimeS, _wasctime_s)(pw, 32, &ptm);
    b = O(WAsctimeS, _wasctime_s)(ow, 32, &otm);
    check("ok", "_wasctime_s", a == 0 && b == 0 && !wcscmp(pw, ow));
    OS_ERR(_wasctime_s, EINVAL, 1, 0, O(WAsctimeS, _wasctime_s)(ow, 10, &otm));
    SAME("ok", _mkgmtime64, P(Mkgmtime, _mkgmtime64)(&ptm), O(Mkgmtime, _mkgmtime64)(&otm));
    OS_ERR(_mkgmtime64, EINVAL, 1, 0, O(Mkgmtime, _mkgmtime64)(NULL));
    SAME("ok", _difftime64, P(Difftime, _difftime64)(10, 4), O(Difftime, _difftime64)(10, 4));
    OS_ERR(_difftime64, EINVAL, 1, 0, O(Difftime, _difftime64)(-1, 0));

    void *p = malloc(24);
    SAME("ok", _msize, P(Msize, _msize)(p), O(Msize, _msize)(p));
    OS_ERR(_msize, EINVAL, 1, 0, O(Msize, _msize)(NULL));
    APP_ERR(_msize, EINVAL, 1, P(Msize, _msize)(NULL));
    check("ok", "_expand", O(Expand, _expand)(p, 16) == p);
    OS_ERR(_expand, EINVAL, 1, 0, O(Expand, _expand)(NULL, 16));
    free(p);
    void *ap = _aligned_malloc(40, 32);
    SAME("ok", _aligned_msize, P(AlignedMsize, _aligned_msize)(ap, 32, 0), O(AlignedMsize, _aligned_msize)(ap, 32, 0));
    OS_ERR(_aligned_msize, EINVAL, 1, 0, O(AlignedMsize, _aligned_msize)(NULL, 32, 0));
    _aligned_free(ap);
}

// ------------------------------------------- invalid parameter, threads

static unsigned __stdcall returns_7(void *arg) {
    (void)arg;
    return 7;
}

static void __cdecl signals(void *event) {
    SetEvent((HANDLE)event);
}

typedef uintptr_t (*Begin)(void(__cdecl *)(void *), unsigned, void *);

static void os_exit_77(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    ExitProcess(77);
}

static void app_exit_66(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    ExitProcess(66);
}

// The child: both handlers set to end the process, then the noreturn twin.
static int noreturn_child(void) {
    P(SetHandler, _set_thread_local_invalid_parameter_handler)(app_exit_66);
    O(SetHandler, _set_thread_local_invalid_parameter_handler)(os_exit_77);
    O(void (*)(void), _invalid_parameter_noinfo_noreturn)();
    return 1;
}

static void invalid_and_threads(void) {
    seed();
    O(void (*)(void), _invalid_parameter_noinfo)();
    check("os.handler", "_invalid_parameter_noinfo", os_hits == 1 && app_hits == 0);
    check("os.errno", "_invalid_parameter_noinfo", *os_errno() == OS_ERRNO && *app_errno() == APP_ERRNO);
    seed();
    P(void (*)(void), _invalid_parameter_noinfo)();
    check("app.handler", "_invalid_parameter_noinfo", app_hits == 1 && os_hits == 0);

    wchar_t self[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(line, MAX_PATH + 32, L"\"%ls\" noreturn", self);
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    if (CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    check("os.handler", "_invalid_parameter_noinfo_noreturn", code == 77);

    uintptr_t h = O(BeginEx, _beginthreadex)(NULL, 0, returns_7, NULL, 0, NULL);
    DWORD tcode = 0;
    if (h) {
        WaitForSingleObject((HANDLE)h, INFINITE);
        GetExitCodeThread((HANDLE)h, &tcode);
        CloseHandle((HANDLE)h);
    }
    check("ok", "_beginthreadex", h != 0 && tcode == 7);
    OS_ERR(_beginthreadex, EINVAL, 1, 0, O(BeginEx, _beginthreadex)(NULL, 0, NULL, NULL, 0, NULL));
    APP_ERR(_beginthreadex, EINVAL, 1, P(BeginEx, _beginthreadex)(NULL, 0, NULL, NULL, 0, NULL));
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    uintptr_t t = O(Begin, _beginthread)(signals, 0, ev);
    check("ok", "_beginthread", t != (uintptr_t)-1 && WaitForSingleObject(ev, 10000) == WAIT_OBJECT_0);
    CloseHandle(ev);
    OS_ERR(_beginthread, EINVAL, 1, 0, O(Begin, _beginthread)(NULL, 0, NULL));
}

// ------------------------------------------------- descriptors, wide names

typedef int (*FdInt)(int);
typedef int (*Fd2)(int, int);
typedef int (*Rw)(int, void *, unsigned);
typedef long long (*Lseeki64)(int, long long, int);
typedef long (*Lseek)(int, long, int);
typedef long long (*FdI64)(int);
typedef int (*ChsizeS)(int, long long);
typedef int (*Fstat64)(int, struct _stat64 *);
typedef int (*Futime64)(int, void *);
typedef intptr_t (*GetOsf)(int);
typedef int (*Locking)(int, int, long);
typedef int (*WPath)(const wchar_t *);
typedef int (*WPathInt)(const wchar_t *, int);
typedef int (*WRename)(const wchar_t *, const wchar_t *);
typedef int (*WStat64)(const wchar_t *, struct _stat64 *);
typedef int (*WStat64i32)(const wchar_t *, struct _stat64i32 *);
typedef wchar_t *(*WGetcwd)(wchar_t *, int);
typedef wchar_t *(*WFullpath)(wchar_t *, const wchar_t *, size_t);
typedef int (*Findclose)(intptr_t);
typedef int (*IntVoid0)(void);

static wchar_t tmp[MAX_PATH];
static char tmpa[MAX_PATH];

static void temp_name(wchar_t *out, const wchar_t *leaf) {
    swprintf(out, MAX_PATH, L"%ls%ls", tmp, leaf);
}

#define FD_ERR(T, n, ...) OS_ERR(n, EBADF, 1, 0, O(T, n)(__VA_ARGS__))

static void descriptors(void) {
    wchar_t file[MAX_PATH], other[MAX_PATH], dir[MAX_PATH], missing[MAX_PATH];
    temp_name(file, L"mw_os_twins.bin");
    temp_name(other, L"mw_os_twins.ren");
    temp_name(dir, L"mw_os_twins.dir");
    temp_name(missing, L"mw_os_twins.none");
    _wunlink(file);
    _wunlink(other);
    _wrmdir(dir);
    int fd = _wopen(file, _O_RDWR | _O_CREAT | _O_TRUNC | _O_BINARY, _S_IREAD | _S_IWRITE);
    check("ok", "open", fd >= 0);
    if (fd < 0)
        return;
    char buf[8] = {0};
    check("ok", "_write", O(Rw, _write)(fd, "hello", 5) == 5);
    check("ok", "_lseeki64", O(Lseeki64, _lseeki64)(fd, 0, SEEK_SET) == 0);
    check("ok", "_telli64", O(FdI64, _telli64)(fd) == 0 && P(FdI64, _telli64)(fd) == 0);
    check("ok", "_lseek", O(Lseek, _lseek)(fd, 1, SEEK_SET) == 1);
    check("ok", "_read", O(Rw, _read)(fd, buf, 4) == 4 && memcmp(buf, "ello", 4) == 0);
    check("ok", "_filelengthi64", O(FdI64, _filelengthi64)(fd) == 5);
    check("ok", "_chsize_s", O(ChsizeS, _chsize_s)(fd, 3) == 0 && P(FdI64, _filelengthi64)(fd) == 3);
    check("ok", "_commit", O(FdInt, _commit)(fd) == 0);
    struct _stat64 st;
    check("ok", "_fstat64", O(Fstat64, _fstat64)(fd, &st) == 0 && st.st_size == 3);
    check("ok", "_futime64", O(Futime64, _futime64)(fd, NULL) == 0);
    SAME("ok", _get_osfhandle, P(GetOsf, _get_osfhandle)(fd), O(GetOsf, _get_osfhandle)(fd));
    SAME("ok", _isatty, P(FdInt, _isatty)(fd), O(FdInt, _isatty)(fd));
    check("ok", "_setmode", O(Fd2, _setmode)(fd, _O_TEXT) == _O_BINARY && O(Fd2, _setmode)(fd, _O_BINARY) == _O_TEXT);
    O(Lseeki64, _lseeki64)(fd, 0, SEEK_SET);
    check("ok", "_locking", O(Locking, _locking)(fd, _LK_NBLCK, 1) == 0 && O(Locking, _locking)(fd, _LK_UNLCK, 1) == 0);
    int d = O(FdInt, _dup)(fd);
    check("ok", "_dup", d >= 0);
    check("ok", "_dup2", O(Fd2, _dup2)(fd, d) == 0);
    check("ok", "_close", O(FdInt, _close)(d) == 0);

    FD_ERR(ChsizeS, _chsize_s, -1, 0);
    FD_ERR(FdInt, _close, -1);
    FD_ERR(FdInt, _commit, -1);
    FD_ERR(FdInt, _dup, -1);
    FD_ERR(Fd2, _dup2, -1, 5);
    OS_ERR(_dup2.target, EBADF, 1, 0, O(Fd2, _dup2)(fd, -1));
    FD_ERR(FdI64, _filelengthi64, -1);
    FD_ERR(Fstat64, _fstat64, -1, &st);
    FD_ERR(Futime64, _futime64, -1, NULL);
    FD_ERR(GetOsf, _get_osfhandle, -1);
    FD_ERR(FdInt, _isatty, -1);
    FD_ERR(Locking, _locking, -1, _LK_NBLCK, 1);
    FD_ERR(Lseek, _lseek, -1, 0, SEEK_SET);
    FD_ERR(Lseeki64, _lseeki64, -1, 0, SEEK_SET);
    FD_ERR(Rw, _read, -1, buf, 1);
    FD_ERR(Fd2, _setmode, -1, _O_TEXT);
    FD_ERR(FdI64, _telli64, -1);
    FD_ERR(Rw, _write, -1, "x", 1);
    OS_ERR(_setmode.mode, EINVAL, 1, 0, O(Fd2, _setmode)(fd, 0x1234));
    APP_ERR(_close, EBADF, 1, P(FdInt, _close)(-1));
    check("ok", "close", _close(fd) == 0);

    // Wide names: successes, then the OS error of a missing file in the OS
    // errno and _doserrno (ERROR_FILE_NOT_FOUND, 2).
    check("ok", "_waccess", O(WPathInt, _waccess)(file, 0) == 0);
    struct _stat64 s64;
    check("ok", "_wstat64", O(WStat64, _wstat64)(file, &s64) == 0 && s64.st_size == 3);
    struct _stat64i32 s32;
    check("ok", "_wstat64i32", O(WStat64i32, _wstat64i32)(file, &s32) == 0 && s32.st_size == 3);
    check("ok", "_wchmod", O(WPathInt, _wchmod)(file, _S_IREAD | _S_IWRITE) == 0);
    check("ok", "_wrename", O(WRename, _wrename)(file, other) == 0);
    check("ok", "_wremove", O(WPath, _wremove)(other) == 0);
    int fd2 = _wopen(file, _O_RDWR | _O_CREAT | _O_BINARY, _S_IREAD | _S_IWRITE);
    _close(fd2);
    check("ok", "_wunlink", O(WPath, _wunlink)(file) == 0);
    check("ok", "_wmkdir", O(WPath, _wmkdir)(dir) == 0);
    OS_ERR(_wmkdir, EEXIST, 0, 183, O(WPath, _wmkdir)(dir));
    check("ok", "_wrmdir", O(WPath, _wrmdir)(dir) == 0);
    SAME("ok", _getdrive, P(IntVoid0, _getdrive)(), O(IntVoid0, _getdrive)());
    wchar_t *pc = P(WGetcwd, _wgetcwd)(NULL, 0), *oc = O(WGetcwd, _wgetcwd)(NULL, 0);
    check("ok", "_wgetcwd", pc && oc && wcscmp(pc, oc) == 0);
    free(pc);
    free(oc);
    wchar_t *pf = P(WFullpath, _wfullpath)(NULL, L"x", 0), *of = O(WFullpath, _wfullpath)(NULL, L"x", 0);
    check("ok", "_wfullpath", pf && of && wcscmp(pf, of) == 0);
    free(pf);
    free(of);
    {
        char spec[MAX_PATH];
        struct _finddata64i32_t fdata;
        snprintf(spec, sizeof spec, "%s*", tmpa);
        intptr_t h = _findfirst64i32(spec, &fdata);
        check("ok", "_findclose", h != -1 && O(Findclose, _findclose)(h) == 0);
    }

    OS_ERR(_waccess, ENOENT, 0, 2, O(WPathInt, _waccess)(missing, 0));
    OS_ERR(_wstat64, ENOENT, 0, 2, O(WStat64, _wstat64)(missing, &s64));
    OS_ERR(_wstat64i32, ENOENT, 0, 2, O(WStat64i32, _wstat64i32)(missing, &s32));
    OS_ERR(_wchmod, ENOENT, 0, 2, O(WPathInt, _wchmod)(missing, _S_IWRITE));
    OS_ERR(_wrename, ENOENT, 0, 2, O(WRename, _wrename)(missing, other));
    OS_ERR(_wremove, ENOENT, 0, 2, O(WPath, _wremove)(missing));
    OS_ERR(_wunlink, ENOENT, 0, 2, O(WPath, _wunlink)(missing));
    OS_ERR(_wrmdir, ENOENT, 0, 0, O(WPath, _wrmdir)(missing));
    OS_ERR(_wmkdir.null, EINVAL, 1, 0, O(WPath, _wmkdir)(NULL));
    OS_ERR(_wgetcwd, EINVAL, 1, 0, O(WGetcwd, _wgetcwd)((wchar_t *)tmp, 0));
    {
        wchar_t small[2];
        OS_ERR(_wfullpath, ERANGE, 0, 0, O(WFullpath, _wfullpath)(small, L"x", 2));
    }
    OS_ERR(_findclose, ENOENT, 0, 0, O(Findclose, _findclose)(0));
    APP_ERR(_wunlink, ENOENT, 0, P(WPath, _wunlink)(missing));
}

// ------------------------------------------------------------- streams

typedef size_t (*Fio)(void *, size_t, size_t, FILE *);
typedef int (*FileInt)(FILE *);
typedef void (*FileVoid)(FILE *);
typedef int (*Fputs)(const char *, FILE *);
typedef int (*Fputc)(int, FILE *);
typedef char *(*Fgets)(char *, int, FILE *);
typedef int (*Fseek)(FILE *, long, int);
typedef int (*Fseeki64)(FILE *, long long, int);
typedef long (*Ftell)(FILE *);
typedef long long (*Ftelli64)(FILE *);
typedef int (*Fpos)(FILE *, fpos_t *);
typedef int (*Setvbuf)(FILE *, char *, int, size_t);
typedef void (*Setbuf)(FILE *, char *);
typedef int (*BufPtrs)(FILE *, char ***, char ***, int **);

#define NULL_FILE(T, n, ...) OS_ERR(n, EINVAL, 1, 0, O(T, n)(__VA_ARGS__))

static void streams(void) {
    char name[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os_twins.txt", tmpa);
    FILE *f = fopen(name, "w+b");
    check("ok", "fopen", f != NULL);
    if (!f)
        return;
    char buf[16] = {0};
    check("ok", "fwrite", O(Fio, fwrite)((void *)"abc", 1, 3, f) == 3);
    check("ok", "fputs", O(Fputs, fputs)("de", f) >= 0);
    check("ok", "fputc", O(Fputc, fputc)('f', f) == 'f');
    check("ok", "putc", O(Fputc, putc)('g', f) == 'g');
    check("ok", "_fputc_nolock", O(Fputc, _fputc_nolock)('h', f) == 'h');
    check("ok", "fseek", O(Fseek, fseek)(f, 0, SEEK_SET) == 0);
    check("ok", "ftell", O(Ftell, ftell)(f) == 0);
    check("ok", "fgetc", O(FileInt, fgetc)(f) == 'a');
    check("ok", "getc", O(FileInt, getc)(f) == 'b');
    check("ok", "_fgetc_nolock", O(FileInt, _fgetc_nolock)(f) == 'c');
    check("ok", "ungetc", O(Fputc, ungetc)('c', f) == 'c' && O(FileInt, fgetc)(f) == 'c');
    check("ok", "fread", O(Fio, fread)(buf, 1, 2, f) == 2 && memcmp(buf, "de", 2) == 0);
    check("ok", "fgets", O(Fgets, fgets)(buf, 16, f) == buf && strcmp(buf, "fgh") == 0);
    check("ok", "feof", O(FileInt, feof)(f) != 0 && O(FileInt, feof)(f) == P(FileInt, feof)(f));
    check("ok", "ferror", O(FileInt, ferror)(f) == 0);
    O(FileVoid, clearerr)(f);
    check("ok", "clearerr", P(FileInt, feof)(f) == 0);
    check("ok", "clearerr_s", O(FileInt, clearerr_s)(f) == 0);
    SAME("ok", _fileno, P(FileInt, _fileno)(f), O(FileInt, _fileno)(f));
    check("ok", "_fseeki64", O(Fseeki64, _fseeki64)(f, 1, SEEK_SET) == 0);
    check("ok", "_ftelli64", O(Ftelli64, _ftelli64)(f) == 1);
    fpos_t pos = 0;
    check("ok", "fgetpos", O(Fpos, fgetpos)(f, &pos) == 0 && pos == 1);
    O(FileVoid, rewind)(f);
    check("ok", "rewind", P(Ftell, ftell)(f) == 0);
    check("ok", "fsetpos", O(Fpos, fsetpos)(f, &pos) == 0 && P(Ftell, ftell)(f) == 1);
    O(FileVoid, _lock_file)(f);
    O(FileVoid, _unlock_file)(f);
    check("ok", "_lock_file", 1);
    char **b = NULL, **n = NULL;
    int *c = NULL;
    check("ok", "_get_stream_buffer_pointers", O(BufPtrs, _get_stream_buffer_pointers)(f, &b, &n, &c) == 0 && b && n && c);
    check("ok", "setvbuf", O(Setvbuf, setvbuf)(f, NULL, _IOFBF, 512) == 0);
    O(Setbuf, setbuf)(f, NULL);
    check("ok", "setbuf", O(Fio, fwrite)((void *)"z", 1, 1, f) == 1);
    fclose(f);
    remove(name);

    NULL_FILE(Fio, fwrite, (void *)"x", 1, 1, NULL);
    NULL_FILE(Fio, fread, buf, 1, 1, NULL);
    NULL_FILE(Fputs, fputs, "x", NULL);
    NULL_FILE(Fputc, fputc, 'x', NULL);
    NULL_FILE(Fputc, putc, 'x', NULL);
    NULL_FILE(Fputc, _fputc_nolock, 'x', NULL);
    NULL_FILE(FileInt, fgetc, NULL);
    NULL_FILE(FileInt, getc, NULL);
    NULL_FILE(FileInt, _fgetc_nolock, NULL);
    NULL_FILE(Fgets, fgets, buf, 16, NULL);
    NULL_FILE(Fputc, ungetc, 'x', NULL);
    NULL_FILE(Setvbuf, setvbuf, NULL, NULL, _IONBF, 0);
    NULL_FILE(Setbuf, setbuf, NULL, NULL);
    NULL_FILE(FileInt, _fileno, NULL);
    NULL_FILE(FileInt, feof, NULL);
    NULL_FILE(FileInt, ferror, NULL);
    NULL_FILE(FileVoid, clearerr, NULL);
    NULL_FILE(FileInt, clearerr_s, NULL);
    NULL_FILE(FileVoid, _lock_file, NULL);
    NULL_FILE(FileVoid, _unlock_file, NULL);
    NULL_FILE(Fseeki64, _fseeki64, NULL, 0, SEEK_SET);
    NULL_FILE(Fseek, fseek, NULL, 0, SEEK_SET);
    NULL_FILE(Ftelli64, _ftelli64, NULL);
    NULL_FILE(Ftell, ftell, NULL);
    NULL_FILE(Fpos, fgetpos, NULL, &pos);
    NULL_FILE(Fpos, fsetpos, NULL, &pos);
    NULL_FILE(BufPtrs, _get_stream_buffer_pointers, NULL, &b, &n, &c);
    NULL_FILE(FileVoid, rewind, NULL);
    APP_ERR(fwrite, EINVAL, 1, P(Fio, fwrite)((void *)"x", 1, 1, NULL));
}

// ------------------------------------------- shared state (D888, run r1)

typedef int *(*PInt)(void);
typedef char ***(*PArgv)(void);
typedef wchar_t ***(*PWargv)(void);
typedef char **(*PCmdln)(void);
typedef char *(*NarrowCmd)(void);
typedef intptr_t (*HeapHandle)(void);
typedef void (*SetAppType)(int);
typedef int (*IntOfInt)(int);
typedef int (*IntOfVoid)(void);
typedef FILE *(*Iob)(unsigned);
typedef int (*Puts)(const char *);

static long long size_of(const char *path) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    if (!GetFileAttributesExA(path, GetFileExInfoStandard, &d))
        return -1;
    return ((long long)d.nFileSizeHigh << 32) | d.nFileSizeLow;
}

static void shared_process(void) {
    // r1 process-p-argc, process-p-argv, process-p-wargv, process-p-acmdln,
    // process-acmdln-value, process-p-commode: same.
    SAME("same", __p___argc, P(PInt, __p___argc)(), O(PInt, __p___argc)());
    SAME("same", __p___argv, P(PArgv, __p___argv)(), O(PArgv, __p___argv)());
    SAME("same", __p___wargv, P(PWargv, __p___wargv)(), O(PWargv, __p___wargv)());
    SAME("same", __p__acmdln, P(PCmdln, __p__acmdln)(), O(PCmdln, __p__acmdln)());
    SAME("same", __p__acmdln.value, *P(PCmdln, __p__acmdln)(), *O(PCmdln, __p__acmdln)());
    SAME("same", __p__commode, P(PInt, __p__commode)(), O(PInt, __p__commode)());
    // r1 process-narrow-winmain-cmdline: same.
    SAME("same", _get_narrow_winmain_command_line, P(NarrowCmd, _get_narrow_winmain_command_line)(),
         O(NarrowCmd, _get_narrow_winmain_command_line)());
    // r1 process-heap-handle, process-heap-handle-vs-process-heap: same.
    check("same", "_get_heap_handle",
          O(HeapHandle, _get_heap_handle)() == P(HeapHandle, _get_heap_handle)() &&
              O(HeapHandle, _get_heap_handle)() == (intptr_t)GetProcessHeap());

    // r1 process-configure-wide-argv 0, process-o-configure-wide-argv 0,
    // process-app-wargv-after-twin other, process-wargv-value other: the
    // twin replaces the table the application's __p___wargv returns.
    int pr = P(IntOfInt, _configure_wide_argv)(1);
    wchar_t **before = *P(PWargv, __p___wargv)();
    int orr = O(IntOfInt, _configure_wide_argv)(1);
    wchar_t **after = *P(PWargv, __p___wargv)();
    int argc = *P(PInt, __p___argc)();
    check("shared", "_configure_wide_argv", pr == 0 && orr == 0 && before && after && after != before);
    check("shared", "_configure_wide_argv.table",
          *O(PWargv, __p___wargv)() == after && argc >= 1 && after[0] && after[argc] == NULL);
    // r1 process-o-argc-matches yes.
    check("shared", "_configure_wide_argv.argc", *O(PInt, __p___argc)() == argc);
    OS_ERR(_configure_wide_argv, EINVAL, 1, 0, O(IntOfInt, _configure_wide_argv)(7));
    APP_ERR(_configure_wide_argv, EINVAL, 1, P(IntOfInt, _configure_wide_argv)(7));
    check("shared", "_configure_wide_argv.kept", *P(PWargv, __p___wargv)() == after);

    // r1 process-app-type 0, process-app-type-after-o-set-gui 2.
    IntOfVoid query = (IntOfVoid)sym("_query_app_type");
    int t0 = query();
    O(SetAppType, _set_app_type)(2);
    check("shared", "_set_app_type", query() == 2);
    P(SetAppType, _set_app_type)(t0);
    check("shared", "_set_app_type.restored", query() == t0);

    // r1 settings-app-umask-after-os-set 0x80: _o__umask sets the
    // application's mask.
    int old = O(IntOfInt, _umask)(_S_IWRITE);
    check("shared", "_umask", P(IntOfInt, _umask)(old) == _S_IWRITE);
    check("shared", "_umask.restored", O(IntOfInt, _umask)(old) == old);
}

static void shared_streams(void) {
    // r1 streams-stdout-twin-vs-plain, streams-stdin-twin-vs-plain: same.
    for (unsigned i = 0; i < 3; i++)
        SAME("same", __acrt_iob_func, P(Iob, __acrt_iob_func)(i), O(Iob, __acrt_iob_func)(i));

    char name[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os_twins_shared.txt", tmpa);
    FILE *f = fopen(name, "wb");
    check("ok", "fopen.shared", f != NULL);
    if (!f)
        return;
    // r1 streams-size-buffered 0, streams-size-after-o-fflush-null 3.
    fputs("abc", f);
    check("shared", "fflush.buffered", size_of(name) == 0);
    check("shared", "fflush.null", O(FileInt, fflush)(NULL) == 0 && size_of(name) == 3);
    // r1 streams-o-flushall-count 4 = streams-flushall-count 4,
    // streams-size-after-o-flushall 6: the same streams, flushed.
    fputs("def", f);
    int n = O(IntOfVoid, _flushall)();
    check("shared", "_flushall", size_of(name) == 6 && n == P(IntOfVoid, _flushall)());
    fputs("g", f);
    check("shared", "fflush", O(FileInt, fflush)(f) == 0 && size_of(name) == 7);
    // r1 streams-plain-fclose-of-os-stream 0, streams-os-stream-size 3:
    // one table, so either state closes the other's stream, flushed.
    fputs("h", f);
    int open = P(IntOfVoid, _flushall)();
    check("shared", "fclose", O(FileInt, fclose)(f) == 0 && size_of(name) == 8 && P(IntOfVoid, _flushall)() == open - 1);
    remove(name);
    OS_ERR(fclose, EINVAL, 1, 0, O(FileInt, fclose)(NULL));
    APP_ERR(fclose, EINVAL, 1, P(FileInt, fclose)(NULL));

    // r1 streams-o-puts-line yes: _o_puts and _o_putchar write to the one
    // stdout (this program's own output line).
    fflush(stdout);
    check("shared", "putchar", O(IntOfInt, putchar)('#') == '#');
    check("shared", "puts", O(Puts, puts)(" m11_os_twins: _o_putchar and _o_puts on stdout") >= 0);
    OS_ERR(puts, EINVAL, 1, 0, O(Puts, puts)(NULL));
    APP_ERR(puts, EINVAL, 1, P(Puts, puts)(NULL));
    // r1 streams-stdin-twin-vs-plain same: the twin reads the one stdin.
    check("shared", "getchar", ungetc('q', stdin) == 'q' && O(IntOfVoid, getchar)() == 'q');
    check("ok", "getchar.plain", ungetc('r', stdin) == 'r' && P(IntOfVoid, getchar)() == 'r');
}

// --------------------------------------------- exit twins, in children (D888)

typedef void (*ExitFn)(int);
typedef void (*VoidFn)(void);
typedef int (*AtexitFn)(void (*)(void));

static const char *child_role;

static void marker(char *out, const char *role, const char *what) {
    snprintf(out, MAX_PATH, "%smw_os_twins_%s.%s", tmpa, role, what);
}

static void touch(const char *what) {
    char path[MAX_PATH];
    marker(path, child_role, what);
    HANDLE h = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
}

static void __cdecl mark_atexit(void) {
    touch("atexit");
}

static void __cdecl mark_os_atexit(void) {
    touch("osatexit");
}

// A child: an application atexit function and a buffered application
// stream ("data", not flushed), as the probe's children, then the role's
// twin. 0x77 means the role returned as it should, 0x78 that a check made
// in the child failed, 0x76 that a twin which must not return did.
static int exit_child(const char *role) {
    char flushed[MAX_PATH], atexit_marker[MAX_PATH];
    child_role = role;
    marker(flushed, role, "flushed");
    marker(atexit_marker, role, "atexit");
    P(AtexitFn, _crt_atexit)(mark_atexit);
    FILE *f = fopen(flushed, "wb");
    if (!f)
        ExitProcess(0x75);
    fputs("data", f);
    if (strcmp(role, "exit") == 0) {
        O(ExitFn, exit)(5);
    } else if (strcmp(role, "cexit") == 0) {
        O(VoidFn, _cexit)();
        // The twin itself ran the atexit function and flushed.
        ExitProcess(size_of(flushed) == 4 && size_of(atexit_marker) == 0 ? 0x77 : 0x78);
    } else if (strcmp(role, "uexit") == 0) {
        O(ExitFn, _exit)(7);
    } else if (strcmp(role, "crtatexit") == 0) {
        O(AtexitFn, _crt_atexit)(mark_os_atexit);
        P(ExitFn, exit)(4);
    } else if (strcmp(role, "fcloseall") == 0) {
        int n = O(IntOfVoid, _fcloseall)();
        ExitProcess(n == 1 && size_of(flushed) == 4 ? 0x77 : 0x78);
    }
    ExitProcess(0x76);
    return 1;
}

static void clear_markers(const char *role) {
    static const char *const what[] = {"flushed", "atexit", "osatexit"};
    char path[MAX_PATH];
    for (unsigned i = 0; i < 3; i++) {
        marker(path, role, what[i]);
        DeleteFileA(path);
    }
}

static DWORD run_child(const char *role) {
    char self[MAX_PATH], line[MAX_PATH + 64];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" child %s", self, role);
    clear_markers(role);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0xFFFFFFFF;
    if (CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        if (WaitForSingleObject(pi.hProcess, 20000) != WAIT_OBJECT_0)
            TerminateProcess(pi.hProcess, 0x7ffd);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    return code;
}

static int has(const char *role, const char *what) {
    char path[MAX_PATH];
    marker(path, role, what);
    return size_of(path) >= 0;
}

static long long marker_size(const char *role, const char *what) {
    char path[MAX_PATH];
    marker(path, role, what);
    return size_of(path);
}

static void exits(void) {
    // r1 child-exit code=0x5 atexit=yes flushed=yes.
    DWORD code = run_child("exit");
    check("child", "exit.code", code == 5);
    check("child", "exit.atexit", has("exit", "atexit"));
    check("child", "exit.flushed", marker_size("exit", "flushed") == 4);
    clear_markers("exit");
    // r1 child-cexit code=0x77 atexit=yes flushed=yes returned=yes; the
    // child checks the flush right after the twin returns.
    code = run_child("cexit");
    check("child", "_cexit.returned", code == 0x77);
    check("child", "_cexit.atexit", has("cexit", "atexit"));
    clear_markers("cexit");
    // r1 child-uexit code=0x7 atexit=no. Its flushed=yes is not asserted:
    // the stream reached the file after the process ended, which
    // separates no twin behaviour from the plain _exit's (D888).
    code = run_child("uexit");
    check("child", "_exit.code", code == 7);
    check("child", "_exit.atexit", !has("uexit", "atexit"));
    clear_markers("uexit");
    // r1 child-crtatexit code=0x4 atexit=yes handler=yes: a function
    // registered with _o__crt_atexit runs at the plain exit.
    code = run_child("crtatexit");
    check("child", "_crt_atexit.code", code == 4);
    check("child", "_crt_atexit.os", has("crtatexit", "osatexit"));
    check("child", "_crt_atexit.atexit", has("crtatexit", "atexit"));
    clear_markers("crtatexit");
    // r1 child-fcloseall-count 1, child-fcloseall code=0x77 flushed=yes:
    // the twin closes the application's stream, flushed.
    code = run_child("fcloseall");
    check("child", "_fcloseall", code == 0x77);
    clear_markers("fcloseall");
}

int main(int argc, char **argv) {
    ucrt = GetModuleHandleW(L"ucrtbase.dll");
    if (!ucrt)
        ucrt = LoadLibraryW(L"ucrtbase.dll");
    if (!ucrt) {
        printf("FAIL ucrtbase\n");
        return 1;
    }
    GetTempPathW(MAX_PATH, tmp);
    GetTempPathA(MAX_PATH, tmpa);
    if (argc > 1 && strcmp(argv[1], "noreturn") == 0)
        return noreturn_child();
    if (argc > 2 && strcmp(argv[1], "child") == 0)
        return exit_child(argv[2]);
    if (!resolve_all() || !sym("_o__errno") || !sym("_o__get_doserrno") || !sym("_o__set_doserrno") ||
        !sym("_o__set_thread_local_invalid_parameter_handler")) {
        printf("FAIL resolve\n");
        return 1;
    }
    app_errno = (ErrnoFn)sym("_errno");
    os_errno = (ErrnoFn)sym("_o__errno");
    app_get_dos = (GetDos)sym("_get_doserrno");
    os_get_dos = (GetDos)sym("_o__get_doserrno");
    app_set_dos = (SetDos)sym("_set_doserrno");
    os_set_dos = (SetDos)sym("_o__set_doserrno");
    P(SetHandler, _set_thread_local_invalid_parameter_handler)(app_handler);
    O(SetHandler, _set_thread_local_invalid_parameter_handler)(os_handler);

    k1();
    convert();
    strings();
    sorts_paths_time_heap();
    invalid_and_threads();
    descriptors();
    streams();
    shared_process();
    shared_streams();
    exits();

    printf("m11_os_twins: %d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
