// level: kernel32-only
// cflags: -fno-builtin
//
// What the invalid-parameter handler of ucrtbase.dll finds (D1461): errno and
// _doserrno are 77 before a call with a bad argument. It only observes. A line
// says what the function gave, how often the handler ran, errno and _doserrno as
// it found them, and both after the call. msvcrt.dll, which has no handler to
// set, comes after it. Each call has a thread of its own, which a fault ends.

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef __INTPTR_TYPE__ intptr_t;
typedef void *HANDLE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitThread(DWORD);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, DWORD(__stdcall *)(void *), void *, DWORD,
                                                    DWORD *);
__declspec(dllimport) HANDLE __stdcall AddVectoredExceptionHandler(DWORD, long(__stdcall *)(void *));

static char text[4096];
static int used;

static void put(char c) { text[used++] = c; }

static void say(const char *s) {
    while (*s)
        put(*s++);
}

static void flush(void) {
    DWORD written;
    WriteFile(GetStdHandle((DWORD)-11), text, (DWORD)used, &written, 0);
    used = 0;
}

static void number(long long v) {
    char b[24];
    int n = 0;
    unsigned long long u = v < 0 ? 0ull - (unsigned long long)v : (unsigned long long)v;
    if (v < 0)
        put('-');
    do {
        b[n++] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    while (n)
        put(b[--n]);
}

static int *(__cdecl *errno_)(void);
static DWORD *(__cdecl *doserrno_)(void);
static int calls, errno_inside, doserrno_inside;

// msvcrt.dll has the variable's address, the _o_ functions of ucrtbase.dll the
// functions that read and set it.
static int(__cdecl *get_doserrno)(DWORD *), (__cdecl *set_doserrno)(DWORD);

static int doserrno(void) {
    DWORD v = 0;
    if (doserrno_)
        v = *doserrno_();
    else
        get_doserrno(&v);
    return (int)v;
}

static void __cdecl invalid(const WCHAR *a, const WCHAR *b, const WCHAR *c, unsigned d, intptr_t e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    calls++;
    errno_inside = *errno_();
    doserrno_inside = doserrno();
}

// What the calls are given. Each is written anew before a call.
static char small[8];
static WCHAR wsmall[8];
static size_t count;
static const char abc[] = "abc", r[] = "r", path[] = "PATH";
static const WCHAR wabc[] = {'a', 'b', 'c', 0}, wr[] = {'r', 0}, wpath[] = {'P', 'A', 'T', 'H', 0};

typedef intptr_t A;
/// In place of an argument: what the last row whose name starts with `=` gave.
#define KEPT ((A)0x7ead)
#define P(x) ((A)(x))
/// The options of a __stdio_common function: 64 bits, two arguments on x86.
#ifdef __i386__
#define OPT 0, 0
#else
#define OPT 0
#endif

static const struct {
    const char *name;
    A args[10];
} rows[] = {
#ifdef MORE_ROWS
#include MORE_ROWS
#else
    {"strcpy_s", {0, 2, P(abc)}},
    {"strcpy_s", {P(small), 2, P(abc)}},
    {"strcat_s", {0, 2, P(abc)}},
    {"strncpy_s", {0, 2, P(abc), 3}},
    {"strncpy_s", {P(small), 2, P(abc), 3}},
    {"strncat_s", {0, 2, P(abc), 3}},
    {"wcscpy_s", {P(wsmall), 2, P(wabc)}},
    {"wcscat_s", {0, 2, P(wabc)}},
    {"wcsncpy_s", {P(wsmall), 2, P(wabc), 3}},
    {"memcpy_s", {P(small), 2, P(abc), 3}},
    {"memcpy_s", {0, 2, P(abc), 2}},
    {"memmove_s", {P(small), 2, P(abc), 3}},
    {"wmemcpy_s", {P(wsmall), 2, P(wabc), 3}},
    {"strtok_s", {0, P(abc), 0}},
    {"wcstok_s", {0, P(wabc), 0}},
    {"_strlwr_s", {0, 2}},
    {"_strupr_s", {0, 2}},
    {"_wcslwr_s", {0, 2}},
    {"_wcsupr_s", {0, 2}},
    {"_strset_s", {0, 2, 'x'}},
    {"_strnset_s", {0, 2, 'x', 1}},
    {"_wcsset_s", {0, 2, 'x'}},
    {"_wcsnset_s", {0, 2, 'x', 1}},
    {"_stricmp", {0, P(abc)}},
    {"_strnicmp", {0, P(abc), 1}},
    {"_wcsicmp", {0, P(wabc)}},
    {"_wcsnicmp", {0, P(wabc), 1}},
    {"_stricoll", {0, P(abc)}},
    {"_strnicoll", {0, P(abc), 1}},
    {"_strncoll", {0, P(abc), 1}},
    {"_wcsicoll", {0, P(wabc)}},
    {"_wcsnicoll", {0, P(wabc), 1}},
    {"_wcsncoll", {0, P(wabc), 1}},
    {"strcoll", {0, P(abc)}},
    {"wcscoll", {0, P(wabc)}},
    {"strxfrm", {P(small), 0, 2}},
    {"wcsxfrm", {P(wsmall), 0, 2}},
    {"strerror_s", {0, 2, 1}},
    {"_strerror_s", {0, 2, 0}},
    {"_wcserror_s", {0, 2, 1}},
    {"__wcserror_s", {0, 2, 0}},
    {"_mbslwr_s", {0, 2}},
    {"_mbsupr_s", {0, 2}},
    {"_mbscmp", {0, P(abc)}},
    {"_mbsicmp", {0, P(abc)}},
    {"_mbsnbcmp", {0, P(abc), 1}},
    {"_mbsnbicmp", {0, P(abc), 1}},
    {"_mbscoll", {0, P(abc)}},
    {"_mbschr", {0, 'a'}},
    {"_mbsrchr", {0, 'a'}},
    {"_mbsstr", {0, P(abc)}},
    {"_mbspbrk", {0, P(abc)}},
    {"_mbscspn", {0, P(abc)}},
    {"_mbsspn", {0, P(abc)}},
    {"_mbsinc", {0}},
    {"_mbsdec", {0, P(abc)}},
    {"_mbsrev", {0}},
    {"_mbsbtype", {0, 1}},
    {"_mbsnbcpy", {0, P(abc), 1}},
    {"_mbsnbcat", {0, P(abc), 1}},
    {"_mbscpy_s", {0, 2, P(abc)}},
    {"_mbscat_s", {0, 2, P(abc)}},
    {"_mbsset_s", {0, 2, 'x'}},
    {"_mbsnbcpy_s", {0, 2, P(abc), 1}},
    {"_mbccpy_s", {0, 2, 0, P(abc)}},
    {"_mbstok", {0, 0}},
    {"_mbstok_s", {0, P(abc), 0}},
    {"_mbstrlen", {0}},
    {"_mbstrnlen", {0, 2}},
    {"mbstowcs", {P(wsmall), 0, 2}},
    {"wcstombs", {P(small), 0, 2}},
    {"mbstowcs_s", {P(&count), P(wsmall), 2, P(abc), 3}},
    {"mbstowcs_s", {P(&count), 0, 2, P(abc), 3}},
    {"wcstombs_s", {P(&count), P(small), 2, P(wabc), 3}},
    {"mbsrtowcs", {P(wsmall), 0, 1, 0}},
    {"wcsrtombs", {P(small), 0, 1, 0}},
    {"mbsrtowcs_s", {P(&count), P(wsmall), 2, 0, 3, 0}},
    {"wcsrtombs_s", {P(&count), P(small), 2, 0, 3, 0}},
    {"wctomb_s", {P(&count), 0, 2, 'a'}},
    {"wcrtomb_s", {P(&count), P(small), 0, 'a', 0}},
    {"strtol", {P("1"), 0, 99}},
    {"strtoul", {0, 0, 10}},
    {"_strtoi64", {P("1"), 0, 99}},
    {"wcstol", {P(wabc), 0, 99}},
    {"_wcstoui64", {P(wabc), 0, 99}},
    {"atoi", {0}},
    {"atol", {0}},
    {"_atoi64", {0}},
    {"_wtoi", {0}},
    {"_wtoi64", {0}},
    {"_atodbl", {0, P(abc)}},
    {"_atoflt", {0, P(abc)}},
    {"_atoldbl", {0, P(abc)}},
    {"_itoa_s", {12345, P(small), 2, 10}},
    {"_itoa_s", {1, P(small), 2, 99}},
    {"_ultow_s", {12345, P(wsmall), 2, 10}},
    {"_itoa", {1, 0, 10}},
    {"__stdio_common_vsprintf", {OPT, P(small), 2, 0, 0, 0}},
    {"__stdio_common_vsprintf_s", {OPT, P(small), 2, 0, 0, 0}},
    {"__stdio_common_vsprintf_s", {OPT, P(small), 2, P(abc), 0, 0}},
    {"__stdio_common_vsnprintf_s", {OPT, 0, 2, 1, P(abc), 0, 0}},
    {"__stdio_common_vsnprintf_s", {OPT, P(small), 2, 3, P(abc), 0, 0}},
    {"__stdio_common_vswprintf_s", {OPT, P(wsmall), 2, P(wabc), 0, 0}},
    {"__stdio_common_vsscanf", {OPT, 0, 1, P(abc), 0, 0}},
    {"__stdio_common_vfprintf", {OPT, 0, P(abc), 0, 0}},
    {"__stdio_common_vfscanf", {OPT, 0, P(abc), 0, 0}},
    {"asctime", {0}},
    {"asctime_s", {P(small), 2, 0}},
    {"_wasctime", {0}},
    {"_ctime64", {0}},
    {"_ctime64_s", {P(small), 2, 0}},
    {"_gmtime64", {0}},
    {"_gmtime64_s", {0, 0}},
    {"_localtime64", {0}},
    {"_localtime64_s", {0, 0}},
    {"_mktime64", {0}},
    {"_mkgmtime64", {0}},
    {"strftime", {P(small), 2, 0, 0}},
    {"strftime", {P(small), 2, P("%Y"), 0}},
    {"wcsftime", {P(wsmall), 2, 0, 0}},
    {"_strdate_s", {0, 9}},
    {"_strtime_s", {0, 9}},
    {"_ftime64", {0}},
    {"_ftime64_s", {0}},
    {"_getsystime", {0}},
    {"_get_tzname", {P(&count), P(small), 2, 9}},
    {"_get_timezone", {0}},
    {"_get_daylight", {0}},
    {"_getcwd", {P(small), 0}},
    {"_getdcwd", {40, P(small), 2}},
    {"_chdrive", {99}},
    {"_getdiskfree", {99, 0}},
    {"_mktemp", {0}},
    {"_mktemp_s", {P(small), 2}},
    {"tmpnam_s", {0, 2}},
    {"_fullpath", {P(small), P(abc), 2}},
    {"_splitpath_s", {0}},
    {"_makepath_s", {0, 2}},
    {"_wmakepath_s", {0, 2}},
    {"_searchenv", {P(abc), P(path), 0}},
    {"_searchenv_s", {P(abc), P(path), 0, 2}},
    {"_wsearchenv_s", {P(wabc), P(wpath), 0, 2}},
    {"_findfirst64", {0, 0}},
    {"_wfindfirst64", {0, 0}},
    {"_findnext64", {-1, 0}},
    {"_findclose", {-1}},
    {"_chdir", {0}},
    {"_mkdir", {0}},
    {"_unlink", {0}},
    {"rename", {0, P(abc)}},
    {"_access", {0, 0}},
    {"_access_s", {P(abc), 99}},
    {"_stat64", {0, 0}},
    {"_fstat64", {99, 0}},
    {"_chmod", {0, 0}},
    {"_umask_s", {7, 0}},
    {"_open", {0, 0}},
    {"_sopen_s", {0, P(abc), 0, 0x40, 0}},
    {"_wsopen_s", {P(&count), 0, 0, 0x40, 0}},
    {"_aligned_malloc", {8, 3}},
    {"_aligned_offset_malloc", {8, 16, 9}},
    {"_aligned_realloc", {0, 8, 3}},
    {"_aligned_msize", {0, 16, 0}},
    {"_expand", {0, 8}},
    {"_msize", {0}},
    {"_recalloc", {0, -1, 2}},
    {"calloc", {-1, 2}},
    {"qsort", {0, 1, 0, 0}},
    {"qsort_s", {0, 1, 0, 0, 0}},
    {"bsearch", {P(abc), 0, 1, 1, 0}},
    {"bsearch_s", {P(abc), 0, 1, 1, 0, 0}},
    {"_lfind", {0, 0, 0, 0, 0}},
    {"_lsearch", {0, 0, 0, 0, 0}},
    {"signal", {99, 0}},
    {"signal", {15, 5}},
    {"signal", {15, -1}},
    {"raise", {99}},
    {"_putenv", {0}},
    {"_putenv", {P(abc)}},
    {"_putenv_s", {0, P(abc)}},
    {"_putenv_s", {P(abc), 0}},
    {"_wputenv_s", {0, P(wabc)}},
    {"getenv", {0}},
    {"_wgetenv", {0}},
    {"getenv_s", {P(&count), 0, 2, P(path)}},
    {"getenv_s", {P(&count), P(small), 2, P(path)}},
    {"_dupenv_s", {0, 0, P(path)}},
    {"_get_pgmptr", {0}},
    {"_get_fmode", {0}},
    {"_set_fmode", {99}},
    {"_get_errno", {0}},
    {"_get_doserrno", {0}},
    {"_configthreadlocale", {99}},
    {"setlocale", {99, 0}},
    {"_setmbcp", {1}},
    {"_set_error_mode", {99}},
    {"_set_new_mode", {99}},
    {"rand_s", {0}},
    {"_beginthread", {0, 0, 0}},
    {"_beginthreadex", {0, 0, 0, 0, 0, 0}},
    {"_spawnv", {0, 0, 0}},
    {"_wspawnv", {99, P(wabc), 0}},
    {"_execv", {0, 0}},
    {"_cwait", {0, -1, 0}},
    {"_popen", {0, P(r)}},
    {"_wpopen", {P(wabc), P(wabc)}},
    {"_pclose", {0}},
    {"_pipe", {0, 1, 0}},
    {"_cputs", {0}},
    {"_cputws", {0}},
    {"_cgets_s", {0, 2, 0}},
    {"_close", {99}},
    {"_get_osfhandle", {99}},
    {"_dup", {99}},
    {"_dup2", {99, 1}},
    {"_read", {99, P(small), 1}},
    {"_write", {99, P(small), 1}},
    {"_lseek", {99, 0, 0}},
    {"_lseek", {1, 0, 9}},
    {"_isatty", {99}},
    {"_commit", {99}},
    {"_setmode", {99, 0x8000}},
    {"_setmode", {1, 9}},
    {"_eof", {99}},
    {"_filelength", {99}},
    {"_tell", {99}},
    {"_chsize", {99, 0}},
    {"_locking", {99, 0, 0}},
    {"_fileno", {0}},
    {"fclose", {0}},
    {"fgetc", {0}},
    {"fputc", {'a', 0}},
    {"fread", {0, 1, 1, 0}},
    {"fread_s", {0, 1, 1, 1, 0}},
    {"fwrite", {0, 1, 1, 0}},
    {"fgets", {0, 1, 0}},
    {"fputs", {P(abc), 0}},
    {"puts", {0}},
    {"gets_s", {0, 2}},
    {"fseek", {0, 0, 0}},
    {"ftell", {0}},
    {"rewind", {0}},
    {"fgetpos", {0, 0}},
    {"fsetpos", {0, 0}},
    {"setvbuf", {0, 0, 9, 1}},
    {"ungetc", {'a', 0}},
    {"feof", {0}},
    {"ferror", {0}},
    {"clearerr", {0}},
    {"clearerr_s", {0}},
    {"fopen", {0, P(r)}},
    {"fopen", {P(abc), P(abc)}},
    {"fopen_s", {0, P(abc), P(r)}},
    {"_wfopen", {P(wabc), 0}},
    {"_wfopen_s", {0, P(wabc), P(wr)}},
    {"_fsopen", {0, P(r), 0x40}},
    {"_fdopen", {99, P(r)}},
    {"_fdopen", {1, 0}},
    {"freopen", {P(abc), 0, 0}},
    {"tmpfile_s", {0}},
#endif
};

#define ROWS ((int)(sizeof rows / sizeof *rows))

static const char *dll, *prefix = "";
static HANDLE module;
static A kept;

static void *find(const char *name) {
    char full[64];
    int n = 0;
    for (const char *s = prefix; *s;)
        full[n++] = *s++;
    for (const char *s = name + (*name == '='); *s;)
        full[n++] = *s++;
    full[n] = 0;
    return GetProcAddress(module, full);
}

/// A call with a bad argument may fault, which ends its thread.
static long __stdcall fault(void *pointers) {
    DWORD code = **(DWORD **)pointers;
    // Only errors: a DLL may raise others for a debugger.
    if (code >> 30 != 3)
        return 0;
    say(" fault 0x");
    for (int i = 28; i >= 0; i -= 4)
        put("0123456789ABCDEF"[(code >> i) & 15]);
    put('\n');
    flush();
    ExitThread(1);
}

static DWORD __stdcall call(void *arg) {
    int i = (int)(intptr_t)arg;
    A(__cdecl * f)(A, A, A, A, A, A, A, A, A, A) = find(rows[i].name);
    if (!f)
        return 0;
    const A *a = rows[i].args;
    say(dll);
    put(' ');
    say(prefix);
    say(rows[i].name);
    put('(');
    for (int n = 0; n < 4; n++) {
        if (n)
            put(' ');
        // Of an address only that it is one.
        if (a[n] == KEPT)
            say("kept");
        else if (a[n] > 65536 || a[n] < -65536)
            put('p');
        else
            number(a[n]);
    }
    put(')');
    for (int n = 0; n < 8; n++) {
        small[n] = n < 1 ? 'x' : 0;
        wsmall[n] = n < 1 ? 'x' : 0;
    }
    calls = 0;
    errno_inside = doserrno_inside = -1;
    *errno_() = 77;
    if (doserrno_)
        *doserrno_() = 77;
    else
        set_doserrno(77);
    A v[10];
    for (int n = 0; n < 10; n++)
        v[n] = a[n] == KEPT ? kept : a[n];
    A result = f(v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9]);
    int e = *errno_(), d = doserrno();
    if (rows[i].name[0] == '=')
        kept = result;
    say(" gives ");
    // An int: the upper half is not part of it.
    if (result > 65536 || result < -65536)
        say("p");
    else
        number((int)result);
    say(", handler ");
    number(calls);
    if (calls) {
        say(" finds ");
        number(errno_inside);
        put(' ');
        number(doserrno_inside);
    }
    say(", leaves ");
    number(e);
    put(' ');
    number(d);
    put('\n');
    flush();
    return 0;
}

static void with(const char *name, const char *of) {
    dll = name;
    prefix = of;
    module = LoadLibraryA(name);
    errno_ = find("_errno");
    doserrno_ = find("__doserrno");
    get_doserrno = find("_get_doserrno");
    set_doserrno = find("_set_doserrno");
    void(__cdecl * set_handler)(void *) = find("_set_invalid_parameter_handler");
    if (set_handler)
        set_handler(invalid);
    for (int i = 0; i < ROWS; i++) {
        HANDLE t = CreateThread(0, 0, call, (void *)(intptr_t)i, 0, 0);
        if (WaitForSingleObject(t, 5000)) {
            say(" does not come back\n");
            flush();
        }
    }
}

void entry(void) {
    AddVectoredExceptionHandler(1, fault);
    with("ucrtbase.dll", "");
    with("msvcrt.dll", "");
#ifdef MORE_ROWS
    with("ucrtbase.dll", "_o_");
#endif
    say("done\n");
    flush();
    ExitProcess(0);
}
