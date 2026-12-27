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
// each of those checks names the r1 line it rests on. Then (D888) the twins
// over the OS state's own copies r1 shows: the new mode and handler of the
// heap family, rand, the strtok and wcstok positions, the gmtime and asctime
// buffers, the terminate handler, the signal table and _fmode; each check
// names its r1 line, and every setting is restored. Then (D888) the OS
// state's own environment tables and time zone (r1 env-*, process-p-environ,
// process-p-wenviron, tz-*; the OS wide table's first use from native run r3
// of m9_crtproc_probe, GitHub run 47080069744, osenv-getenv-*); every
// variable set is unset in both tables and the process, and TZ restored with
// both _tzsets run. Then (D888, D889) the OS state's own locale and the
// twins that read it: the ctype, case, compare, floating and multibyte
// families (r1 locale-*); each check names its r1 line, ours standing in
// en-US and .1252 for r1's de-DE and fr-FR, and both locales end "C". Then
// (D888, D890) the rest of slice 2: the OS state's own multibyte code page
// (r1 settings-*mbcp*, settings-*ismbblead*) and the _mbs* twins that read
// it; the internal mbstate_t mbrtowc and mbrlen share with their twins (r1
// locale-mbrtowc-split, locale-mbrlen-split); printf's refused %n in the
// calling state's handler and the shared _set_printf_count_output (r1
// printf-*); and the wide streams, scanf, the narrow-name file calls,
// strftime, wcsftime and _configure_narrow_argv in the calling state's
// locale, _fmode and time zone (each check names its r1 line or says
// "inferred"); every setting is restored. Then (D892) slice 3 group 1: the
// twins of the 22 names ucrtbase lacked (rename, the stat and cwd families,
// _creat, _chsize, _wsopen_dispatch, the _locale_t functions and _l
// conversions, _wtoi64, _itow, _mbstrlen, _memicmp, _ftime64, _heapchk,
// __std_type_info_destroy_list and _purecall, the last in children); the
// narrow-name and _mbstrlen locale checks are inferred. Then (D893) slice 3
// group 2, the file, directory and time families: _getdrives' alias; each
// other twin's result against the plain function's and its errors in the OS
// state (once per family the plain function's in the application's); the
// 32-bit time, ctime and ftime twins in the OS time zone; _sopen,
// _sopen_dispatch, _wcreat and _wfdopen in the OS _fmode; the narrow-name
// twins in the OS locale (inferred); _umask_s, tmpfile_s and _rmtmp on the
// shared _umask and stream table; the current directory one for both
// states; _searchenv through the OS environment table; _wperror with the
// calling state's errno; tmpnam_s and _wtmpnam_s with no twin and the eight
// locale-time names waiting for D897. Then (D894) slice 3 group 3: the aliases (the
// startup paths and command line, __pwctype_func, iswascii, iswblank,
// is_wctype, _sleep, _seterrormode, the exception-data pair); _strerror,
// __wcserror and _strerror_s with the OS errno and, with _wcserror, _ecvt and
// _fcvt, in the OS state's own buffers; _wsetlocale, ___lc_collate_cp_func,
// _wcslwr, btowc, wctob and the _s multibyte conversions in the OS locale
// (.1252 against "C"); the _nolock calls, fread_s and the words on a file;
// _fputchar, _fputwchar, _putws and putwchar on the one stdout; gets, gets_s,
// _getws, _getws_s, _fgetchar, getwchar and _fgetwchar on the one stdin (fd 0
// pointed at a file and put back); each other twin's errors in the OS state;
// the mbrtoc16 and mbrtoc32 twins and __std_type_info_name waiting for
// D897. Then (D896) slice 3 group 5, the mbcs family: each twin under its own
// state's _setmbcp page and __p__mbctype table (932 against 0, both ways), a
// passed _locale_t's page winning, each state's own _mbstok position. Then
// (D897) the last 17 twins from native run r3 of m11_os_twins_probe3 (GitHub
// run 49779783655, docs/m11-evidence/os-twins/run-49779783655/): tmpnam_s and
// _wtmpnam_s on one counter per width shared with the plain function; the
// eight locale-time names in the calling state's LC_TIME locale (en-US
// against "C"); __std_type_info_name's alias; mbrtoc16 and mbrtoc32 sharing
// the plain function's internal state, errors in the OS errno; _mbbtombc,
// _mbctombb and _ismbcspace under each state's page. Errors that no run
// backed were asked of Windows in runs C11 and C12 (docs/m11-evidence/typed/),
// by m11_os_twins_native, and are as those have them (D1463). Every plain
// function and twin is found by name in ucrtbase, so a missing export is a
// FAIL line, not a load failure.
//
//   k1.*     the alias returns what the plain function returns
//   same.*   the twin returns the plain function's very pointer (D888)
//   shared.* the twin acts on the state the application sees (D888)
//   child.*  an exit, abort, raise or terminate twin in a child process:
//            exit code and markers
//   os-state.* the OS state's own copy: its initial value, and neither
//            state's setting reaches the other (D888)
//   os-newh.*  a heap twin under the OS new mode calls the OS new handler
//   os-fmode.* an open twin takes the OS state's _fmode
//   os-env.*   the OS environment tables: what each state's getenv and the
//              process environment see after each kind of change
//   os-tz.*    the OS time zone: its initial values, which TZ each _tzset
//              reads, and the conversions that read the zone
//   os-locale.* the OS locale: its initial "C", neither state's setlocale
//              reaching the other, and each reader following its state's
//              locale (the "C" wide case mapping too, D889)
//   os-mbcs.*  an _mbs* twin under the OS multibyte code page 932; from D896
//              every mbcs twin under its state's page (932 against 0, both
//              ways) and table (__p__mbctype)
//   os-printf.*, os-scanf.*, os-wide.*, os-names.*, os-time.* a twin
//              converting or formatting in the OS locale (or time zone)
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
#include <ctype.h>
#include <direct.h>
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <locale.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/locking.h>
#include <malloc.h>
#include <mbctype.h>
#include <sys/stat.h>
#include <sys/timeb.h>
#include <sys/utime.h>
#include <time.h>
#include <wchar.h>
#include <wctype.h>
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
// are untouched. OS_ERRNO and OS_DOS say that a call leaves the error alone.
static void os_failed(const char *name, int want, int handler, unsigned long dos) {
    int before = failures;
    check("os.errno", name, *os_errno() == want);
    check("os.app-errno", name, *app_errno() == APP_ERRNO);
    check("os.handler", name, os_hits == (handler ? 1 : 0));
    check("os.app-handler", name, app_hits == 0);
    check("os.app-doserrno", name, dos_of(app_get_dos) == APP_DOS);
    if (dos)
        check("os.doserrno", name, dos_of(os_get_dos) == dos);
    if (before != failures)
        printf("  %s: errno %d, handler %d, _doserrno %lu\n", name, *os_errno(), os_hits, dos_of(os_get_dos));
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
// The call of a check; m11_os_twins_native goes on behind one that faults.
#ifndef GUARDED
#define GUARDED(n, call) (void)(call)
#endif
#define OS_ERR(n, want, h, dos, call) \
    do { \
        seed(); \
        GUARDED(n, call); \
        os_failed(#n, want, h, dos); \
    } while (0)
#define APP_ERR(n, want, h, call) \
    do { \
        seed(); \
        GUARDED(n, call); \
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
    // D888: the OS state's own copies
    "_set_new_handler", "_set_new_mode", "_callnewh", "malloc", "calloc", "realloc", "_malloc_base", "_calloc_base",
    "_realloc_base", "_recalloc", "_aligned_malloc", "_aligned_realloc", "_aligned_recalloc", "_aligned_offset_malloc",
    "_aligned_offset_realloc", "_aligned_offset_recalloc", "rand", "srand", "strtok", "wcstok", "asctime",
    "_wasctime", "_gmtime64", "strerror", "set_terminate", "_get_terminate", "terminate", "abort", "raise",
    "_seh_filter_exe", "__p__fmode", "_get_fmode", "_set_fmode", "_open_osfhandle", "_wfopen", "_wfopen_s",
    "_wfsopen", "_wfreopen", "_wsopen_s", "_fdopen", "_pipe",
    // D888: the OS state's environment tables and time zone
    "getenv", "getenv_s", "_dupenv_s", "_wgetenv", "_wgetenv_s", "_wdupenv_s", "_putenv", "_putenv_s", "_wputenv",
    "_wputenv_s", "__p__environ", "__p__wenviron", "_initialize_narrow_environment", "_initialize_wide_environment",
    "_get_initial_narrow_environment", "_get_initial_wide_environment", "_tzset", "_get_timezone", "_get_daylight",
    "_get_dstbias", "_get_tzname", "__timezone", "__daylight", "__dstbias", "__tzname", "_localtime64",
    "_localtime64_s", "_mktime64",
    // D889: the OS state's locale and its readers
    "setlocale", "localeconv", "___lc_codepage_func", "___lc_locale_name_func", "___mb_cur_max_func", "__pctype_func",
    "isalnum", "isalpha", "isblank", "iscntrl", "isdigit", "isgraph", "islower", "isprint", "ispunct", "isspace",
    "isupper", "isxdigit", "_isctype", "tolower", "toupper", "_strlwr", "_strupr", "iswalnum", "iswalpha", "iswcntrl",
    "iswctype", "iswdigit", "iswgraph", "iswlower", "iswprint", "iswpunct", "iswspace", "iswupper", "iswxdigit",
    "towlower", "towupper", "_stricmp", "_strnicmp", "_wcsicmp", "_wcsnicmp", "_wcsicoll", "wcscoll", "strcoll",
    "_wcsupr", "_wcslwr_s", "_wcsupr_s", "strtod", "strtof", "atof", "wcstod", "_wtof", "mbtowc", "wctomb", "mbstowcs",
    "mbstowcs_s", "wcstombs", "wcstombs_s", "wcrtomb", "wcsrtombs",
    // D890: the rest of slice 2
    "_setmbcp", "_getmbcp", "_ismbblead", "_mbschr", "_mbsnbcpy", "_mbsspn", "_mbscspn", "_mbspbrk", "_mbsrchr",
    "_mbsstr", "_mbscmp", "_mbsicmp", "_mbscoll", "_mbsicoll", "_mbsrev", "_mbslwr_s", "_mbsupr_s", "_mbsinc", "mbrtowc",
    "mbrlen", "mbsrtowcs", "__stdio_common_vfprintf", "__stdio_common_vfprintf_p", "__stdio_common_vfprintf_s",
    "__stdio_common_vfwprintf", "__stdio_common_vfwprintf_p", "__stdio_common_vfwprintf_s",
    "__stdio_common_vsnprintf_s", "__stdio_common_vsnwprintf_s", "__stdio_common_vsprintf", "__stdio_common_vsprintf_p",
    "__stdio_common_vsprintf_s", "__stdio_common_vswprintf", "__stdio_common_vswprintf_p", "__stdio_common_vswprintf_s",
    "__stdio_common_vfscanf", "__stdio_common_vfwscanf", "__stdio_common_vsscanf", "__stdio_common_vswscanf", "fputwc",
    "putwc", "getwc", "fgetwc", "ungetwc", "fputws", "fgetws", "fopen", "fopen_s", "_fsopen", "freopen", "freopen_s",
    "_sopen_s", "_access", "_chmod", "_findfirst64i32", "_findnext64i32", "_fullpath", "_mkdir", "_mktemp_s", "remove",
    "_stat64", "_unlink", "_utime64", "strftime", "wcsftime", "_configure_narrow_argv",
    // D891: native run r2 of m11_os_twins_probe2
    "_set_abort_behavior", "_endthread", "_configthreadlocale",
    // D892: slice 3, group 1
    "rename", "_stat64i32", "_stat32i64", "_fstat64i32", "_wtoi64", "_heapchk", "_ftime64", "_getcwd", "_creat",
    "_create_locale", "_free_locale", "_strtod_l", "_strtof_l", "_strtol_l", "_chsize", "_wsopen_dispatch", "_wgetdcwd",
    "__std_type_info_destroy_list", "_purecall", "_itow", "_mbstrlen", "_memicmp",
    // D893: slice 3, group 2
    "_access_s", "_chdir", "_chdrive", "_ctime32_s", "_ctime64_s", "_difftime32", "_eof", "_filelength", "_findfirst32",
    "_findfirst32i64", "_findfirst64", "_findnext32", "_findnext32i64", "_findnext64", "_fstat32", "_fstat32i64",
    "_ftime32", "_ftime32_s", "_ftime64_s", "_futime32", "_getdcwd", "_getdiskfree", "_getdrives", "_getsystime",
    "_gmtime32", "_gmtime32_s", "_localtime32", "_localtime32_s", "_makepath", "_makepath_s", "_mkgmtime32", "_mktemp",
    "_mktime32", "_rmdir", "_rmtmp", "_searchenv", "_searchenv_s", "_setsystime", "_sopen", "_sopen_dispatch", "_stat32",
    "_strdate", "_strdate_s", "_strtime", "_strtime_s", "_tell", "_timespec32_get", "_timespec64_get", "_umask_s",
    "_utime32", "_waccess_s", "_wchdir", "_wcreat", "_wcreate_locale", "_wctime32", "_wctime32_s", "_wctime64",
    "_wctime64_s", "_wfdopen", "_wfindfirst32", "_wfindfirst32i64", "_wfindfirst64", "_wfindfirst64i32", "_wfindnext32",
    "_wfindnext32i64", "_wfindnext64", "_wfindnext64i32", "_wfreopen_s", "_wmakepath", "_wmktemp", "_wmktemp_s",
    "_wperror", "_wsearchenv", "_wsearchenv_s", "_wstat32", "_wstat32i64", "_wstrdate", "_wstrdate_s", "_wstrtime",
    "_wstrtime_s", "_wutime32", "_wutime64", "tmpfile_s",
    // D894: slice 3, group 3
    "___lc_collate_cp_func", "__p__pgmptr", "__p__wcmdln", "__p__wpgmptr", "__pwctype_func", "__std_exception_copy",
    "__std_exception_destroy", "__wcserror", "_atodbl", "_atoflt", "_atoldbl", "_ecvt", "_ecvt_s", "_fclose_nolock",
    "_fcvt", "_fcvt_s", "_fflush_nolock", "_fgetchar", "_fgetwc_nolock", "_fgetwchar", "_fputchar", "_fputwc_nolock",
    "_fputwchar", "_fread_nolock", "_fread_nolock_s", "_fseek_nolock", "_fseeki64_nolock", "_ftell_nolock",
    "_ftelli64_nolock", "_fwrite_nolock", "_gcvt", "_gcvt_s", "_get_pgmptr", "_get_wpgmptr", "_getc_nolock", "_getw",
    "_getwc_nolock", "_getws", "_getws_s", "_i64tow", "_i64tow_s", "_lfind", "_lfind_s", "_lsearch", "_lsearch_s",
    "_ltoa_s", "_ltow", "_putc_nolock", "_putw", "_putwc_nolock", "_putws", "_seterrormode", "_sleep", "_strerror",
    "_strerror_s", "_stricoll", "_strlwr_s", "_strncoll", "_strnicoll", "_strnset_s", "_strset_s", "_strupr_s", "_swab",
    "_ui64tow", "_ultoa_s", "_ultow", "_ungetc_nolock", "_ungetwc_nolock", "_wcserror", "_wcserror_s", "_wcslwr",
    "_wcsncoll", "_wcsnicoll", "_wcsnset", "_wcsnset_s", "_wcsset", "_wcsset_s", "_wsetlocale", "_wtoll", "bsearch_s",
    "btowc", "fread_s", "gets", "gets_s", "getwchar", "is_wctype", "iswascii", "iswblank", "mblen", "mbsrtowcs_s",
    "memcpy_s", "putwchar", "wcrtomb_s", "wcsrtombs_s", "wcstof", "wctob", "wctomb_s", "wmemmove_s",
    // D895: slice 3, group 4, the _l locale variants
    "_atodbl_l", "_atof_l", "_atoflt_l", "_atoi64_l", "_atoi_l", "_atoldbl_l", "_atol_l", "_atoll_l", "_isctype_l",
    "_isleadbyte_l", "_iswctype_l", "_mblen_l", "_mbstowcs_l", "_mbstowcs_s_l", "_mbtowc_l", "_memicmp_l", "_strcoll_l",
    "_strftime_l", "_stricmp_l", "_stricoll_l", "_strlwr_l", "_strlwr_s_l", "_strncoll_l", "_strnicmp_l", "_strnicoll_l",
    "_strtoi64_l", "_strtoll_l", "_strtoui64_l", "_strtoul_l", "_strtoull_l", "_strupr_l", "_strupr_s_l", "_strxfrm_l",
    "_tolower_l", "_toupper_l", "_towlower_l", "_towupper_l", "_wcscoll_l", "_wcsftime_l", "_wcsicmp_l", "_wcsicoll_l",
    "_wcslwr_l", "_wcslwr_s_l", "_wcsncoll_l", "_wcsnicmp_l", "_wcsnicoll_l", "_wcstod_l", "_wcstof_l", "_wcstoi64_l",
    "_wcstol_l", "_wcstoll_l", "_wcstombs_l", "_wcstombs_s_l", "_wcstoui64_l", "_wcstoul_l", "_wcstoull_l", "_wcsupr_l",
    "_wcsupr_s_l", "_wcsxfrm_l", "_wctomb_l", "_wctomb_s_l", "_wtof_l", "_wtoi64_l", "_wtoi_l", "_wtol_l", "_wtoll_l",
    // D896: slice 3, group 5, the mbcs family
    "__p__mbcasemap", "__p__mbctype", "_ismbbalnum", "_ismbbalnum_l", "_ismbbalpha", "_ismbbalpha_l", "_ismbbblank",
    "_ismbbblank_l", "_ismbbgraph", "_ismbbgraph_l", "_ismbbkalnum", "_ismbbkalnum_l", "_ismbbkana", "_ismbbkana_l",
    "_ismbbkprint", "_ismbbkprint_l", "_ismbbkpunct", "_ismbbkpunct_l", "_ismbblead_l", "_ismbbprint", "_ismbbprint_l",
    "_ismbbpunct", "_ismbbpunct_l", "_ismbbtrail", "_ismbbtrail_l", "_ismbcalnum", "_ismbcalnum_l", "_ismbcalpha",
    "_ismbcalpha_l", "_ismbcblank", "_ismbcblank_l", "_ismbcdigit", "_ismbcdigit_l", "_ismbcgraph", "_ismbcgraph_l",
    "_ismbchira", "_ismbchira_l", "_ismbckata", "_ismbckata_l", "_ismbcl0", "_ismbcl0_l", "_ismbcl1", "_ismbcl1_l",
    "_ismbcl2", "_ismbcl2_l", "_ismbclegal", "_ismbclegal_l", "_ismbclower", "_ismbclower_l", "_ismbcprint",
    "_ismbcprint_l", "_ismbcpunct", "_ismbcpunct_l", "_ismbcspace_l", "_ismbcsymbol", "_ismbcsymbol_l", "_ismbcupper",
    "_ismbcupper_l", "_ismbslead", "_ismbslead_l", "_ismbstrail", "_ismbstrail_l", "_mbbtype", "_mbbtype_l", "_mbccpy",
    "_mbccpy_l", "_mbccpy_s", "_mbccpy_s_l", "_mbcjistojms", "_mbcjistojms_l", "_mbcjmstojis", "_mbcjmstojis_l",
    "_mbclen", "_mbclen_l", "_mbctohira", "_mbctohira_l", "_mbctokata", "_mbctokata_l", "_mbctolower", "_mbctolower_l",
    "_mbctoupper", "_mbctoupper_l", "_mbsbtype", "_mbsbtype_l", "_mbscat_s", "_mbscat_s_l", "_mbschr_l", "_mbscmp_l",
    "_mbscoll_l", "_mbscpy_s", "_mbscpy_s_l", "_mbscspn_l", "_mbsdec", "_mbsdec_l", "_mbsicmp_l", "_mbsicoll_l",
    "_mbsinc_l", "_mbslen", "_mbslen_l", "_mbslwr", "_mbslwr_l", "_mbslwr_s_l", "_mbsnbcat", "_mbsnbcat_l",
    "_mbsnbcat_s", "_mbsnbcat_s_l", "_mbsnbcmp", "_mbsnbcmp_l", "_mbsnbcnt", "_mbsnbcnt_l", "_mbsnbcoll",
    "_mbsnbcoll_l", "_mbsnbcpy_l", "_mbsnbcpy_s", "_mbsnbcpy_s_l", "_mbsnbicmp", "_mbsnbicmp_l", "_mbsnbicoll",
    "_mbsnbicoll_l", "_mbsnbset", "_mbsnbset_l", "_mbsnbset_s", "_mbsnbset_s_l", "_mbsncat", "_mbsncat_l", "_mbsncat_s",
    "_mbsncat_s_l", "_mbsnccnt", "_mbsnccnt_l", "_mbsncmp", "_mbsncmp_l", "_mbsncoll", "_mbsncoll_l", "_mbsncpy",
    "_mbsncpy_l", "_mbsncpy_s", "_mbsncpy_s_l", "_mbsnextc", "_mbsnextc_l", "_mbsnicmp", "_mbsnicmp_l", "_mbsnicoll",
    "_mbsnicoll_l", "_mbsninc", "_mbsninc_l", "_mbsnlen", "_mbsnlen_l", "_mbsnset", "_mbsnset_l", "_mbsnset_s",
    "_mbsnset_s_l", "_mbspbrk_l", "_mbsrchr_l", "_mbsrev_l", "_mbsset", "_mbsset_l", "_mbsset_s", "_mbsset_s_l",
    "_mbsspn_l", "_mbsspnp", "_mbsspnp_l", "_mbsstr_l", "_mbstok", "_mbstok_l", "_mbstok_s", "_mbstok_s_l",
    "_mbstrlen_l", "_mbstrnlen", "_mbstrnlen_l", "_mbsupr", "_mbsupr_l", "_mbsupr_s_l", "isleadbyte",
    // D897: native run r3 of m11_os_twins_probe3
    "tmpnam_s", "_wtmpnam_s", "_Getdays", "_Getmonths", "_Gettnames", "_Strftime", "_W_Getdays", "_W_Getmonths",
    "_W_Gettnames", "_Wcsftime", "__std_type_info_name", "mbrtoc16", "mbrtoc32", "_mbbtombc", "_mbbtombc_l",
    "_mbctombb", "_mbctombb_l",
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
    OS_ERR(_difftime64, EINVAL, 0, 0, O(Difftime, _difftime64)(-1, 0));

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
    OS_ERR(_wmkdir.null, ENOENT, 0, ERROR_PATH_NOT_FOUND, O(WPath, _wmkdir)(NULL));
    OS_ERR(_wgetcwd, EINVAL, 1, 0, O(WGetcwd, _wgetcwd)((wchar_t *)tmp, 0));
    {
        wchar_t small[2];
        OS_ERR(_wfullpath, ERANGE, 0, 0, O(WFullpath, _wfullpath)(small, L"x", 2));
    }
    // Native run C10.
    OS_ERR(_findclose, EINVAL, 0, 0, O(Findclose, _findclose)(0));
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

// ------------------------------- the OS state's own copies (D888, run r1)

#define HUGE_SIZE ((size_t)1 << 62)

typedef int(__cdecl *NewH)(size_t);
typedef NewH (*SetNewH)(NewH);
typedef int (*CallNewH)(size_t);
typedef void *(*Malloc)(size_t);
typedef void *(*Calloc)(size_t, size_t);
typedef void *(*Realloc)(void *, size_t);
typedef void *(*Recalloc)(void *, size_t, size_t);
typedef void *(*AlMalloc)(size_t, size_t);
typedef void *(*AlOffMalloc)(size_t, size_t, size_t);
typedef void *(*AlRealloc)(void *, size_t, size_t);
typedef void *(*AlOffRealloc)(void *, size_t, size_t, size_t);
typedef void *(*AlRecalloc)(void *, size_t, size_t, size_t);
typedef void *(*AlOffRecalloc)(void *, size_t, size_t, size_t, size_t);
typedef void (*AlFree)(void *);

static int app_newh, os_newh;

static int __cdecl app_new(size_t n) {
    (void)n;
    app_newh++;
    return 0;
}

static int __cdecl os_new(size_t n) {
    (void)n;
    os_newh++;
    return 0;
}

// A heap twin's failure under the OS new mode 1: NULL, the OS new handler
// called once (never the application's), ENOMEM in the OS errno only.
#define NEWH(n, call) \
    do { \
        seed(); \
        app_newh = os_newh = 0; \
        void *p_ = (call); \
        check("os-newh", #n, p_ == NULL && os_newh == 1 && app_newh == 0); \
        os_failed(#n, ENOMEM, 0, 0); \
    } while (0)

static void new_handlers(void) {
    SetNewH ps = P(SetNewH, _set_new_handler), os = O(SetNewH, _set_new_handler);
    IntOfInt pm = P(IntOfInt, _set_new_mode), om = O(IntOfInt, _set_new_mode);
    // r1 newh-os-initial-mode 0, newh-os-initial-handler null.
    check("os-state", "_set_new_mode.initial", om(0) == 0);
    check("os-state", "_set_new_handler.initial", os(NULL) == NULL);
    // r1 newh-os-mode-after-app-set 0, newh-os-handler-after-app-set null.
    int app_mode = pm(1);
    NewH app_old = ps(app_new);
    check("os-state", "_set_new_mode.after-app", om(0) == 0);
    check("os-state", "_set_new_handler.after-app", os(NULL) == NULL);
    // r1 newh-malloc-app-mode1 null=yes app-handler=1 os-handler=0.
    app_newh = os_newh = 0;
    check("os-state", "malloc.app-mode", P(Malloc, malloc)(HUGE_SIZE) == NULL && app_newh == 1 && os_newh == 0);
    // r1 newh-o-malloc-app-mode1 null=yes app-handler=0 os-handler=0.
    app_newh = os_newh = 0;
    check("os-state", "_o_malloc.app-mode", O(Malloc, malloc)(HUGE_SIZE) == NULL && app_newh == 0 && os_newh == 0);
    // r1 newh-o-callnewh-app-handler ret=0 app-handler=0.
    check("os-state", "_o__callnewh.app-handler", O(CallNewH, _callnewh)(1) == 0 && app_newh == 0);

    // The OS state's own mode 1 and handler; the application's mode back to
    // 0, its handler kept.
    pm(0);
    om(1);
    os(os_new);
    // r1 newh-o-malloc-os-mode1 null=yes app-handler=0 os-handler=1.
    app_newh = os_newh = 0;
    check("os-state", "_o_malloc.os-mode", O(Malloc, malloc)(HUGE_SIZE) == NULL && app_newh == 0 && os_newh == 1);
    // r1 newh-malloc-os-mode1 null=yes app-handler=0 os-handler=0.
    app_newh = os_newh = 0;
    check("os-state", "malloc.os-mode", P(Malloc, malloc)(HUGE_SIZE) == NULL && app_newh == 0 && os_newh == 0);
    // r1 newh-callnewh-os-handler app-handler=1 os-handler=0.
    app_newh = os_newh = 0;
    check("os-state", "_callnewh.os-handler", P(CallNewH, _callnewh)(1) == 0 && app_newh == 1 && os_newh == 0);
    // The twin calls the OS state's handler, as _o_malloc's retry does (r1
    // newh-o-malloc-os-mode1).
    app_newh = os_newh = 0;
    check("os-state", "_o__callnewh.os-handler", O(CallNewH, _callnewh)(1) == 0 && app_newh == 0 && os_newh == 1);

    // Every heap twin retries as _o_malloc does (r1 newh-o-malloc-os-mode1)
    // and reports in the OS state.
    NEWH(_o_malloc, O(Malloc, malloc)(HUGE_SIZE));
    NEWH(_o__malloc_base, O(Malloc, _malloc_base)(HUGE_SIZE));
    NEWH(_o_calloc, O(Calloc, calloc)(1, HUGE_SIZE));
    NEWH(_o__calloc_base, O(Calloc, _calloc_base)(1, HUGE_SIZE));
    NEWH(_o_realloc, O(Realloc, realloc)(NULL, HUGE_SIZE));
    NEWH(_o__realloc_base, O(Realloc, _realloc_base)(NULL, HUGE_SIZE));
    NEWH(_o__recalloc, O(Recalloc, _recalloc)(NULL, 1, HUGE_SIZE));
    NEWH(_o__aligned_malloc, O(AlMalloc, _aligned_malloc)(HUGE_SIZE, 16));
    NEWH(_o__aligned_offset_malloc, O(AlOffMalloc, _aligned_offset_malloc)(HUGE_SIZE, 16, 0));
    NEWH(_o__aligned_realloc, O(AlRealloc, _aligned_realloc)(NULL, HUGE_SIZE, 16));
    NEWH(_o__aligned_offset_realloc, O(AlOffRealloc, _aligned_offset_realloc)(NULL, HUGE_SIZE, 16, 0));
    NEWH(_o__aligned_recalloc, O(AlRecalloc, _aligned_recalloc)(NULL, 1, HUGE_SIZE, 16));
    NEWH(_o__aligned_offset_recalloc, O(AlOffRecalloc, _aligned_offset_recalloc)(NULL, 1, HUGE_SIZE, 16, 0));
    {
        void *b = malloc(16);
        NEWH(_o_realloc.block, O(Realloc, realloc)(b, HUGE_SIZE));
        free(b);
    }
    // A plain failure under the OS mode leaves the OS state alone.
    app_newh = os_newh = 0;
    APP_ERR(malloc, ENOMEM, 0, P(Malloc, malloc)(HUGE_SIZE));
    check("os-newh", "malloc.no-os-handler", os_newh == 0);

    // Restore both states; each set returns the value this section left.
    check("os-state", "_set_new_mode.restored", om(0) == 1 && pm(app_mode) == 0);
    check("os-state", "_set_new_handler.restored", os(NULL) == os_new && ps(app_old) == app_new);

    // Successes match the plain functions'.
    void *m = O(Malloc, malloc)(16);
    check("ok", "malloc", m != NULL);
    void *r = O(Realloc, realloc)(m, 64);
    check("ok", "realloc", r != NULL);
    free(r);
    unsigned char *c = O(Calloc, calloc)(4, 4);
    check("ok", "calloc", c && c[0] == 0 && c[15] == 0);
    c = O(Recalloc, _recalloc)(c, 8, 4);
    check("ok", "_recalloc", c && c[16] == 0 && c[31] == 0);
    free(c);
    free(O(Malloc, _malloc_base)(8));
    free(O(Calloc, _calloc_base)(1, 8));
    free(O(Realloc, _realloc_base)(NULL, 8));
    AlFree af = P(AlFree, _aligned_free);
    void *a = O(AlMalloc, _aligned_malloc)(32, 64);
    check("ok", "_aligned_malloc", a && ((uintptr_t)a & 63) == 0);
    a = O(AlRealloc, _aligned_realloc)(a, 128, 64);
    check("ok", "_aligned_realloc", a && ((uintptr_t)a & 63) == 0);
    a = O(AlRecalloc, _aligned_recalloc)(a, 2, 128, 64);
    check("ok", "_aligned_recalloc", a && ((uintptr_t)a & 63) == 0 && ((unsigned char *)a)[255] == 0);
    af(a);
    a = O(AlOffMalloc, _aligned_offset_malloc)(32, 64, 8);
    check("ok", "_aligned_offset_malloc", a && (((uintptr_t)a + 8) & 63) == 0);
    a = O(AlOffRealloc, _aligned_offset_realloc)(a, 96, 64, 8);
    check("ok", "_aligned_offset_realloc", a && (((uintptr_t)a + 8) & 63) == 0);
    a = O(AlOffRecalloc, _aligned_offset_recalloc)(a, 2, 96, 64, 8);
    check("ok", "_aligned_offset_recalloc", a && (((uintptr_t)a + 8) & 63) == 0);
    af(a);

    OS_ERR(_set_new_mode, EINVAL, 1, 0, O(IntOfInt, _set_new_mode)(2));
    APP_ERR(_set_new_mode, EINVAL, 1, P(IntOfInt, _set_new_mode)(2));
    OS_ERR(_aligned_malloc, EINVAL, 1, 0, O(AlMalloc, _aligned_malloc)(16, 3));
    check("os-state", "_set_new_mode.kept", om(0) == 0 && pm(app_mode) == app_mode);
}

typedef void (*Srand)(unsigned);
typedef char *(*Strtok)(char *, const char *);
typedef wchar_t *(*Wcstok)(wchar_t *, const wchar_t *, wchar_t **);

// rand and the token positions are per thread: a fresh thread shows the
// initial values.
static DWORD WINAPI rand_and_tokens(void *unused) {
    (void)unused;
    IntOfVoid pr = P(IntOfVoid, rand), orr = O(IntOfVoid, rand);
    Srand ps = P(Srand, srand), os = O(Srand, srand);
    // r1 rand-os-first 41, rand-app-first 41: each state starts at seed 1.
    check("os-state", "rand.os-first", orr() == 41);
    check("os-state", "rand.app-first", pr() == 41);
    // r1 rand-seed-7 61, rand-os-seed-7-same yes.
    ps(7);
    int a7 = pr();
    os(7);
    check("os-state", "srand.seed-7", a7 == 61 && orr() == 61);
    // r1 rand-app-after-os-srand first=41 second-unchanged=yes.
    ps(1);
    pr();
    int second = pr();
    ps(1);
    int first = pr();
    os(7);
    check("os-state", "srand.app-after-os", first == 41 && pr() == second);
    // r1 rand-os-after-app-srand first=41 second-unchanged=yes.
    os(1);
    first = orr();
    ps(7);
    check("os-state", "srand.os-after-app", first == 41 && orr() == second);

    // r1 token-strtok-first a: the twin's position is its own. Its
    // family-exception-token 0xc0000005 (_o_strtok(NULL) on a fresh
    // thread) is not called: ours returns NULL there, as the plain one.
    char a[] = "a,b", x[] = "x,y";
    Strtok pt = P(Strtok, strtok), ot = O(Strtok, strtok);
    char *o1 = ot(a, ","), *p1 = pt(x, ",");
    char *o2 = ot(NULL, ","), *p2 = pt(NULL, ",");
    check("os-state", "strtok", o1 && strcmp(o1, "a") == 0 && p1 && strcmp(p1, "x") == 0 && o2 &&
                                    strcmp(o2, "b") == 0 && p2 && strcmp(p2, "y") == 0);
    // wcstok with a NULL context keeps the state's own position, as strtok.
    wchar_t wa[] = L"a,b", wx[] = L"x,y";
    Wcstok pw = P(Wcstok, wcstok), ow = O(Wcstok, wcstok);
    wchar_t *w1 = ow(wa, L",", NULL), *v1 = pw(wx, L",", NULL);
    wchar_t *w2 = ow(NULL, L",", NULL), *v2 = pw(NULL, L",", NULL);
    check("os-state", "wcstok", w1 && wcscmp(w1, L"a") == 0 && v1 && wcscmp(v1, L"x") == 0 && w2 &&
                                    wcscmp(w2, L"b") == 0 && v2 && wcscmp(v2, L"y") == 0);
    return 0;
}

typedef struct tm *(*Gmtime)(const __time64_t *);
typedef char *(*Asctime)(const struct tm *);
typedef wchar_t *(*Wasctime)(const struct tm *);
typedef char *(*Strerror)(int);

static void own_copies(void) {
    HANDLE t = CreateThread(NULL, 0, rand_and_tokens, NULL, 0, NULL);
    check("ok", "thread", t != NULL);
    if (t) {
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
    }
    {
        char s[] = "a";
        wchar_t w[] = L"a";
        OS_ERR(strtok, EINVAL, 1, 0, O(Strtok, strtok)(s, NULL));
        APP_ERR(strtok, EINVAL, 1, P(Strtok, strtok)(s, NULL));
        OS_ERR(wcstok, EINVAL, 1, 0, O(Wcstok, wcstok)(w, NULL, NULL));
    }

    // r1 buffers-gmtime-twin-vs-plain other, buffers-gmtime-plain-year-after-
    // twin 70: the twin fills its own tm.
    __time64_t t0 = 0, t1 = 86400LL * 365 * 40;
    struct tm *p = P(Gmtime, _gmtime64)(&t0);
    struct tm *o = O(Gmtime, _gmtime64)(&t1);
    check("os-state", "_gmtime64", p && o && p != o && p->tm_year == 70 && o->tm_year != 70);
    OS_ERR(_gmtime64, EINVAL, 1, 0, O(Gmtime, _gmtime64)(NULL));
    APP_ERR(_gmtime64, EINVAL, 1, P(Gmtime, _gmtime64)(NULL));
    // r1 buffers-asctime-twin-vs-plain other, buffers-asctime-same-text yes.
    struct tm tm = *P(Gmtime, _gmtime64)(&t0);
    char *pa = P(Asctime, asctime)(&tm), *oa = O(Asctime, asctime)(&tm);
    check("os-state", "asctime", pa && oa && pa != oa && strcmp(pa, oa) == 0);
    // r1 buffers-wasctime-twin-vs-plain other.
    wchar_t *pw = P(Wasctime, _wasctime)(&tm), *ow = O(Wasctime, _wasctime)(&tm);
    check("os-state", "_wasctime", pw && ow && pw != ow && wcscmp(pw, ow) == 0);
    OS_ERR(asctime, EINVAL, 1, 0, O(Asctime, asctime)(NULL));
    OS_ERR(_wasctime, EINVAL, 1, 0, O(Wasctime, _wasctime)(NULL));
    // r1 buffers-strerror-same-text yes. Its twin-vs-plain other is not
    // asserted: strerror returns a constant text here, with no buffer to
    // give the OS state, so the twin is an alias (D888).
    check("os-state", "strerror", strcmp(P(Strerror, strerror)(ENOENT), O(Strerror, strerror)(ENOENT)) == 0);
}

typedef void (*TermFn)(void);
typedef TermFn (*SetTerm)(TermFn);
typedef TermFn (*GetTerm)(void);

static void term_a(void) {}
static void term_o(void) {}

static void terminate_handlers(void) {
    SetTerm ps = P(SetTerm, set_terminate), os = O(SetTerm, set_terminate);
    GetTerm pg = P(GetTerm, _get_terminate), og = O(GetTerm, _get_terminate);
    // r1 terminate-app-initial set, terminate-os-initial set: not asserted;
    // both start NULL here, the plain function's open defect (D888).
    TermFn a0 = pg(), o0 = og();
    // r1 terminate-os-after-app-set other.
    check("os-state", "set_terminate.app", ps(term_a) == a0 && pg() == term_a && og() == o0);
    // r1 terminate-app-after-os-set other.
    check("os-state", "set_terminate.os", os(term_o) == o0 && og() == term_o && pg() == term_a);
    check("os-state", "set_terminate.restored", ps(a0) == term_a && os(o0) == term_o && pg() == a0 && og() == o0);
}

typedef int (*SehFilter)(unsigned long, void *);
static int segv_hits;

static void __cdecl on_segv(int s) {
    (void)s;
    segv_hits++;
}

static void signal_table(void) {
    // The OS state's signal table holds the defaults (r1 child-abort,
    // child-raise: no application handler runs), so an access violation is
    // not the twin's to handle.
    void (*old)(int) = signal(SIGSEGV, on_segv);
    segv_hits = 0;
    check("os-state", "_seh_filter_exe", O(SehFilter, _seh_filter_exe)(0xC0000005, NULL) == 0 && segv_hits == 0);
    signal(SIGSEGV, old);
    OS_ERR(raise, EINVAL, 1, 0, O(IntOfInt, raise)(99));
    APP_ERR(raise, EINVAL, 1, P(IntOfInt, raise)(99));
}

typedef int (*GetFmode)(int *);
typedef FILE *(*Wfopen)(const wchar_t *, const wchar_t *);
typedef int (*WfopenS)(FILE **, const wchar_t *, const wchar_t *);
typedef FILE *(*Wfsopen)(const wchar_t *, const wchar_t *, int);
typedef FILE *(*Wfreopen)(const wchar_t *, const wchar_t *, FILE *);
typedef int (*WsopenS)(int *, const wchar_t *, int, int, int);
typedef int (*OpenOsf)(intptr_t, int);
typedef FILE *(*Fdopen)(int, const char *);
typedef int (*Pipe)(int *, unsigned, int);

// The stream wrote "a\n" untranslated: two bytes.
static int binary_file(FILE *f, const wchar_t *path) {
    if (!f)
        return 0;
    fputs("a\n", f);
    fclose(f);
    WIN32_FILE_ATTRIBUTE_DATA d;
    return GetFileAttributesExW(path, GetFileExInfoStandard, &d) && d.nFileSizeLow == 2;
}

// The descriptor is in binary mode: _setmode returns the old mode.
static int binary_fd(int fd) {
    int ok = fd >= 0 && _setmode(fd, _O_BINARY) == _O_BINARY;
    if (fd >= 0)
        _close(fd);
    return ok;
}

static void fmodes(void) {
    int *pf = P(PInt, __p__fmode)(), *of = O(PInt, __p__fmode)();
    int saved = *pf, m = 0;
    // r1 fmode-p-fmode-twin-vs-plain other, fmode-os-initial 0x4000. The
    // application's initial value (r1 0x4000) is not asserted: ours is 0,
    // which also means text.
    check("os-state", "__p__fmode", pf && of && pf != of);
    check("os-state", "_get_fmode.initial", O(GetFmode, _get_fmode)(&m) == 0 && m == _O_TEXT && *of == _O_TEXT);
    // r1 fmode-os-after-app-binary 0x4000.
    P(IntOfInt, _set_fmode)(_O_BINARY);
    check("os-state", "_set_fmode.app", O(GetFmode, _get_fmode)(&m) == 0 && m == _O_TEXT);
    P(IntOfInt, _set_fmode)(_O_TEXT);
    // r1 fmode-app-after-os-binary 0x4000.
    check("os-state", "_set_fmode.os", O(IntOfInt, _set_fmode)(_O_BINARY) == 0 && *of == _O_BINARY &&
                                           P(GetFmode, _get_fmode)(&m) == 0 && m == _O_TEXT);

    // Under the OS state's binary mode (the application's text), each open
    // twin with neither text nor binary asked for is binary.
    wchar_t file[MAX_PATH], missing[MAX_PATH];
    temp_name(file, L"mw_os_twins_fmode.txt");
    temp_name(missing, L"mw_os_twins_fmode.none");
    check("os-fmode", "_wfopen", binary_file(O(Wfopen, _wfopen)(file, L"w"), file));
    FILE *f = NULL;
    check("os-fmode", "_wfopen_s", O(WfopenS, _wfopen_s)(&f, file, L"w") == 0 && binary_file(f, file));
    check("os-fmode", "_wfsopen", binary_file(O(Wfsopen, _wfsopen)(file, L"w", 0x40), file));
    f = _wfopen(file, L"w");
    check("os-fmode", "_wfreopen", f && binary_file(O(Wfreopen, _wfreopen)(file, L"w", f), file));
    int fd = -1;
    check("os-fmode", "_wsopen_s",
          O(WsopenS, _wsopen_s)(&fd, file, _O_WRONLY | _O_CREAT | _O_TRUNC, 0x40, _S_IREAD | _S_IWRITE) == 0 &&
              binary_fd(fd));
    HANDLE h = CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    check("os-fmode", "_open_osfhandle", h != INVALID_HANDLE_VALUE && binary_fd(O(OpenOsf, _open_osfhandle)((intptr_t)h, 0)));
    int fds[2] = {-1, -1};
    check("os-fmode", "_pipe", O(Pipe, _pipe)(fds, 256, 0) == 0 && binary_fd(fds[0]) && binary_fd(fds[1]));
    // The plain function still takes the application's text mode.
    f = P(Wfopen, _wfopen)(file, L"w");
    check("os-fmode", "_wfopen.plain-text", f && !binary_file(f, file));
    fd = _wopen(file, _O_WRONLY | _O_TRUNC | _O_BINARY);
    FILE *s = fd >= 0 ? O(Fdopen, _fdopen)(fd, "w") : NULL;
    check("ok", "_fdopen", s != NULL);
    if (s)
        fclose(s);

    OS_ERR(_set_fmode, EINVAL, 1, 0, O(IntOfInt, _set_fmode)(0x1234));
    APP_ERR(_set_fmode, EINVAL, 1, P(IntOfInt, _set_fmode)(0x1234));
    OS_ERR(_get_fmode, EINVAL, 1, 0, O(GetFmode, _get_fmode)(NULL));
    OS_ERR(_wfopen, EINVAL, 1, 0, O(Wfopen, _wfopen)(NULL, L"w"));
    OS_ERR(_wfopen.missing, ENOENT, 0, 2, O(Wfopen, _wfopen)(missing, L"r"));
    OS_ERR(_wfopen_s, EINVAL, 1, 0, O(WfopenS, _wfopen_s)(NULL, file, L"w"));
    OS_ERR(_wfsopen, EINVAL, 1, 0, O(Wfsopen, _wfsopen)(NULL, L"w", 0x40));
    OS_ERR(_wfreopen, EINVAL, 1, 0, O(Wfreopen, _wfreopen)(file, L"w", NULL));
    OS_ERR(_wsopen_s, EINVAL, 1, 0, O(WsopenS, _wsopen_s)(NULL, file, _O_RDONLY, 0x40, 0));
    OS_ERR(_wsopen_s.missing, ENOENT, 0, 2, O(WsopenS, _wsopen_s)(&fd, missing, _O_RDONLY, 0x40, 0));
    OS_ERR(_fdopen, EINVAL, 1, 0, O(Fdopen, _fdopen)(0, NULL));
    APP_ERR(_wfopen, EINVAL, 1, P(Wfopen, _wfopen)(NULL, L"w"));
    _wunlink(file);

    // Restore both.
    *pf = saved;
    check("os-state", "_set_fmode.restored", O(IntOfInt, _set_fmode)(_O_TEXT) == 0 && *of == _O_TEXT && *pf == saved);
}

// -------------------------- environment and time zone (D888, runs r1, r3)

typedef char *(*Getenv)(const char *);
typedef wchar_t *(*Wgetenv)(const wchar_t *);
typedef int (*Putenv)(const char *);
typedef int (*Wputenv)(const wchar_t *);
typedef int (*PutenvS)(const char *, const char *);
typedef int (*WputenvS)(const wchar_t *, const wchar_t *);
typedef int (*GetenvS)(size_t *, char *, size_t, const char *);
typedef int (*WgetenvS)(size_t *, wchar_t *, size_t, const wchar_t *);
typedef int (*DupenvS)(char **, size_t *, const char *);
typedef int (*WdupenvS)(wchar_t **, size_t *, const wchar_t *);
typedef char **(*EnvTable)(void);
typedef wchar_t **(*WenvTable)(void);
typedef char ***(*PEnv)(void);
typedef wchar_t ***(*PWenv)(void);
typedef long *(*PLong)(void);
typedef char **(*PTzname)(void);
typedef int (*GetLong)(long *);
typedef int (*GetInt)(int *);
typedef int (*GetTzname)(size_t *, char *, size_t, int);
typedef void (*VoidVoid)(void);
typedef struct tm *(*Localtime)(const __time64_t *);
typedef int (*LocaltimeS)(struct tm *, const __time64_t *);
typedef __time64_t (*Mktime)(struct tm *);

// got is v, or NULL when v is.
static int is_a(const char *got, const char *v) {
    return v ? got && strcmp(got, v) == 0 : got == NULL;
}

static int is_w(const wchar_t *got, const wchar_t *v) {
    return v ? got && wcscmp(got, v) == 0 : got == NULL;
}

// The process environment's name is v, or unset when v is NULL.
static int process_is(const char *name, const char *v) {
    char b[32];
    DWORD n = GetEnvironmentVariableA(name, b, sizeof b);
    return v ? n > 0 && n < sizeof b && strcmp(b, v) == 0 : n == 0;
}

// The three views r1's env-* lines print: the application's getenv, the
// twin's, and the process environment.
static void env_is(const char *tag, const char *name, const char *app, const char *os, const char *process) {
    char what[64];
    snprintf(what, sizeof what, "%s.app", tag);
    check("os-env", what, is_a(P(Getenv, getenv)(name), app));
    snprintf(what, sizeof what, "%s.os", tag);
    check("os-env", what, is_a(O(Getenv, getenv)(name), os));
    snprintf(what, sizeof what, "%s.process", tag);
    check("os-env", what, process_is(name, process));
}

static void environment(void) {
    Putenv pp = P(Putenv, _putenv), op = O(Putenv, _putenv);
    Wgetenv pw = P(Wgetenv, _wgetenv), ow = O(Wgetenv, _wgetenv);
    // r1 env-initialize-narrow 0, env-o-initialize-narrow 0.
    check("os-env", "_initialize_narrow_environment",
          P(IntOfVoid, _initialize_narrow_environment)() == 0 && O(IntOfVoid, _initialize_narrow_environment)() == 0);
    // r1 env-initial-table-twin-vs-plain same: one initial table.
    char **pi = P(EnvTable, _get_initial_narrow_environment)();
    SAME("same", _get_initial_narrow_environment, pi, O(EnvTable, _get_initial_narrow_environment)());
    // r1 process-p-environ other, env-environ-twin-vs-plain other: each
    // state has its own _environ, and a table in it.
    char ***pe = P(PEnv, __p__environ)(), ***oe = O(PEnv, __p__environ)();
    check("os-env", "__p__environ", pe && oe && pe != oe && *pe && *oe && *pe != *oe);
    // r1 process-p-wenviron other.
    check("os-env", "__p__wenviron", P(PWenv, __p__wenviron)() != O(PWenv, __p__wenviron)());

    // r1 env-after-app-putenv app=a os=(null) process=a.
    pp("MWOSA=a");
    env_is("after-app-putenv", "MWOSA", "a", NULL, "a");
    // r1 env-after-os-putenv app=(null) os=b process=b.
    check("os-env", "_putenv.os", op("MWOSB=b") == 0);
    env_is("after-os-putenv", "MWOSB", NULL, "b", "b");
    // r1 env-after-process-set app=(null) os=(null) process=c.
    SetEnvironmentVariableA("MWOSC", "c");
    env_is("after-process-set", "MWOSC", NULL, NULL, "c");
    // r3 osenv-getenv-M9P_OSV o_getenv=(null) o_wgetenv=put and
    // osenv-getenv-M9P_OSV2 o_getenv=(null) o_wgetenv=os: the OS wide
    // table, made on its first use (here), sees the process environment
    // then: an application _putenv and a SetEnvironmentVariable alike.
    check("os-env", "_wgetenv.first-use", is_w(ow(L"MWOSA"), L"a") && is_w(ow(L"MWOSC"), L"c") &&
                                              is_w(ow(L"MWOSB"), L"b") && is_a(O(Getenv, getenv)("MWOSC"), NULL));
    // Inferred from r1 env-after-process-set: once made, the wide table
    // does not follow the process environment either.
    SetEnvironmentVariableA("MWOSF", "f");
    check("os-env", "_wgetenv.after-process-set", is_w(ow(L"MWOSF"), NULL) && process_is("MWOSF", "f"));
    // A wide change reaches the state's narrow table, as the plain
    // _wputenv's does (D181, D182), and the process; not the application.
    check("os-env", "_wputenv.os", O(Wputenv, _wputenv)(L"MWOSD=d") == 0 && is_w(ow(L"MWOSD"), L"d"));
    env_is("after-os-wputenv", "MWOSD", NULL, "d", "d");

    // The _s forms read and write the same tables.
    char buf[8] = "", *dup = NULL;
    wchar_t wbuf[8] = L"", *wdup = NULL;
    size_t n = 99;
    check("os-env", "_putenv_s", O(PutenvS, _putenv_s)("MWOSE", "e") == 0);
    env_is("after-os-putenv_s", "MWOSE", NULL, "e", "e");
    check("os-env", "getenv_s", O(GetenvS, getenv_s)(&n, buf, sizeof buf, "MWOSE") == 0 && n == 2 && !strcmp(buf, "e"));
    check("os-env", "getenv_s.app", P(GetenvS, getenv_s)(&n, buf, sizeof buf, "MWOSE") == 0 && n == 0);
    check("os-env", "_dupenv_s", O(DupenvS, _dupenv_s)(&dup, &n, "MWOSE") == 0 && dup && !strcmp(dup, "e") && n == 2);
    free(dup);
    dup = (char *)1;
    check("os-env", "_dupenv_s.app", P(DupenvS, _dupenv_s)(&dup, &n, "MWOSE") == 0 && dup == NULL && n == 0);
    check("os-env", "_wputenv_s", O(WputenvS, _wputenv_s)(L"MWOSG", L"g") == 0 && process_is("MWOSG", "g"));
    check("os-env", "_wgetenv_s",
          O(WgetenvS, _wgetenv_s)(&n, wbuf, 8, L"MWOSG") == 0 && n == 2 && !wcscmp(wbuf, L"g"));
    check("os-env", "_wdupenv_s",
          O(WdupenvS, _wdupenv_s)(&wdup, &n, L"MWOSG") == 0 && wdup && !wcscmp(wdup, L"g") && n == 2);
    free(wdup);
    check("os-env", "_wgetenv.app", is_a(P(Getenv, getenv)("MWOSG"), NULL));

    // The wide tables after first use; the initial wide table is one, as
    // the narrow one (inferred: r1 compared only the narrow table).
    check("os-env", "_initialize_wide_environment",
          P(IntOfVoid, _initialize_wide_environment)() == 0 && O(IntOfVoid, _initialize_wide_environment)() == 0);
    SAME("same", _get_initial_wide_environment, P(WenvTable, _get_initial_wide_environment)(),
         O(WenvTable, _get_initial_wide_environment)());

    char small[1];
    OS_ERR(getenv, EINVAL, 1, 0, O(Getenv, getenv)(NULL));
    APP_ERR(getenv, EINVAL, 1, P(Getenv, getenv)(NULL));
    OS_ERR(_wgetenv, EINVAL, 1, 0, ow(NULL));
    OS_ERR(getenv_s, EINVAL, 1, 0, O(GetenvS, getenv_s)(NULL, buf, sizeof buf, "MWOSE"));
    // Native run C10 (docs/m11-evidence/typed/C10/): ERANGE only as the result,
    // and no handler for a text without a name or a '='.
    OS_ERR(getenv_s.small, OS_ERRNO, 0, 0, O(GetenvS, getenv_s)(&n, small, sizeof small, "MWOSE"));
    // Native run C16: a NULL name is only one that is not found.
    OS_ERR(_wgetenv_s, OS_ERRNO, 0, 0, O(WgetenvS, _wgetenv_s)(&n, wbuf, 8, NULL));
    OS_ERR(_dupenv_s, EINVAL, 1, 0, O(DupenvS, _dupenv_s)(NULL, &n, "MWOSE"));
    OS_ERR(_wdupenv_s, EINVAL, 1, 0, O(WdupenvS, _wdupenv_s)(&wdup, &n, NULL));
    OS_ERR(_putenv, EINVAL, 1, 0, op(NULL));
    OS_ERR(_putenv.noequals, EINVAL, 0, 0, op("MWOSX"));
    APP_ERR(_putenv, EINVAL, 1, pp(NULL));
    OS_ERR(_wputenv.noname, EINVAL, 0, 0, O(Wputenv, _wputenv)(L"=x"));
    OS_ERR(_wputenv, EINVAL, 1, 0, O(Wputenv, _wputenv)(NULL));
    OS_ERR(_putenv_s, EINVAL, 1, 0, O(PutenvS, _putenv_s)(NULL, "x"));
    OS_ERR(_wputenv_s.noname, EINVAL, 0, 0, O(WputenvS, _wputenv_s)(L"", L"x"));

    // Unset every variable in both states' tables and the process.
    static const char *const names[] = {"MWOSA", "MWOSB", "MWOSC", "MWOSD", "MWOSE", "MWOSF", "MWOSG"};
    int clean = 1;
    for (unsigned i = 0; i < sizeof names / sizeof *names; i++) {
        char text[16];
        wchar_t wname[8];
        snprintf(text, sizeof text, "%s=", names[i]);
        pp(text);
        op(text);
        SetEnvironmentVariableA(names[i], NULL);
        MultiByteToWideChar(CP_ACP, 0, names[i], -1, wname, 8);
        clean &= is_a(P(Getenv, getenv)(names[i]), NULL) && is_a(O(Getenv, getenv)(names[i]), NULL) &&
                 is_w(pw(wname), NULL) && is_w(ow(wname), NULL) && process_is(names[i], NULL);
    }
    check("os-env", "restored", clean);
}

static void time_zone(void) {
    PLong ptz = P(PLong, __timezone), otz = O(PLong, __timezone);
    PInt pdl = P(PInt, __daylight), odl = O(PInt, __daylight);
    PLong pdb = P(PLong, __dstbias), odb = O(PLong, __dstbias);
    PTzname ptn = P(PTzname, __tzname), otn = O(PTzname, __tzname);
    VoidVoid pts = P(VoidVoid, _tzset), ots = O(VoidVoid, _tzset);
    Putenv pe = P(Putenv, _putenv), ope = O(Putenv, _putenv);
    // The TZ each state's table holds now, put back at the end.
    char app_tz[48] = "", os_tz[48] = "";
    const char *v = P(Getenv, getenv)("TZ");
    if (v)
        snprintf(app_tz, sizeof app_tz, "TZ=%s", v);
    v = O(Getenv, getenv)("TZ");
    if (v)
        snprintf(os_tz, sizeof os_tz, "TZ=%s", v);

    // r1 tz-app-initial, tz-os-initial: before any _tzset both copies hold
    // the same values (timezone=28800 daylight=1 dstbias=-3600 PST PDT).
    check("os-tz", "initial.app", *ptz() == 28800 && *pdl() == 1 && *pdb() == -3600 && !strcmp(ptn()[0], "PST") &&
                                      !strcmp(ptn()[1], "PDT"));
    check("os-tz", "initial.os", *otz() == 28800 && *odl() == 1 && *odb() == -3600 && !strcmp(otn()[0], "PST") &&
                                     !strcmp(otn()[1], "PDT"));
    check("os-tz", "own-objects", ptz() != otz() && pdl() != odl() && pdb() != odb() && ptn() != otn());
    long os0 = *otz(), g = -1;
    int dl = -1;
    // r1 tz-o-get-timezone-matches yes.
    check("os-tz", "_get_timezone", O(GetLong, _get_timezone)(&g) == 0 && g == os0);
    check("os-tz", "_get_daylight", O(GetInt, _get_daylight)(&dl) == 0 && dl == *odl());
    check("os-tz", "_get_dstbias", O(GetLong, _get_dstbias)(&g) == 0 && g == *odb());
    // r1 tz-os-unchanged-after-app-tzset yes.
    pts();
    check("os-tz", "app-tzset.os-unchanged", *otz() == os0 && !strcmp(otn()[0], "PST"));
    long app_host = *ptz();
    char host_std[64];
    snprintf(host_std, sizeof host_std, "%s", ptn()[0]);
    // r1 tz-app-after-tz-est 18000, tz-os-unchanged-after-app-tz yes.
    pe("TZ=EST5EDT");
    pts();
    check("os-tz", "app-tz-est", *ptz() == 18000 && !strcmp(ptn()[0], "EST"));
    check("os-tz", "app-tz.os-unchanged", *otz() == os0);
    // r1 tz-os-tzset-after-app-tz est=no app-host-zone=yes: the OS _tzset
    // reads TZ from the OS state's table, which the application's _putenv
    // did not reach, so it takes the system's zone, as the application's
    // first _tzset did.
    ots();
    check("os-tz", "os-tzset.app-tz-unseen", *otz() == app_host && !strcmp(otn()[0], host_std));
    // r1 tz-os-tzset-after-os-tz-cst yes.
    ope("TZ=CST6CDT");
    ots();
    check("os-tz", "os-tz-cst", *otz() == 21600 && *odl() == 1 && !strcmp(otn()[0], "CST") && !strcmp(otn()[1], "CDT"));
    // r1 tz-app-tzset-after-os-tz-cst no: still the application's EST5EDT.
    pts();
    check("os-tz", "app-tzset.os-tz-unseen", *ptz() == 18000 && !strcmp(ptn()[0], "EST"));
    size_t need = 0;
    char nb[8] = "";
    check("os-tz", "_get_tzname", O(GetTzname, _get_tzname)(&need, nb, sizeof nb, 1) == 0 && need == 4 && !strcmp(nb, "CDT"));

    // The conversions read their state's zone: CST6CDT is an hour behind
    // EST5EDT. 2009-12-22 00:00 UTC is standard time in both.
    __time64_t t = 86400LL * 365 * 40;
    struct tm *pl = P(Localtime, _localtime64)(&t), *ol = O(Localtime, _localtime64)(&t);
    check("os-tz", "_localtime64", pl && ol && pl != ol && pl->tm_hour == 19 && ol->tm_hour == 18 && ol->tm_mday == 21);
    struct tm ps = {0}, os = {0};
    check("os-tz", "_localtime64_s", P(LocaltimeS, _localtime64_s)(&ps, &t) == 0 &&
                                         O(LocaltimeS, _localtime64_s)(&os, &t) == 0 && ps.tm_hour == 19 &&
                                         os.tm_hour == 18);
    struct tm m = os;
    check("os-tz", "_mktime64", O(Mktime, _mktime64)(&m) == t);
    m = os;
    check("os-tz", "_mktime64.plain", P(Mktime, _mktime64)(&m) == t - 3600);

    OS_ERR(_get_timezone, EINVAL, 1, 0, O(GetLong, _get_timezone)(NULL));
    APP_ERR(_get_timezone, EINVAL, 1, P(GetLong, _get_timezone)(NULL));
    OS_ERR(_get_daylight, EINVAL, 1, 0, O(GetInt, _get_daylight)(NULL));
    OS_ERR(_get_dstbias, EINVAL, 1, 0, O(GetLong, _get_dstbias)(NULL));
    OS_ERR(_get_tzname, EINVAL, 1, 0, O(GetTzname, _get_tzname)(NULL, nb, sizeof nb, 0));
    OS_ERR(_get_tzname.small, OS_ERRNO, 0, OS_DOS, O(GetTzname, _get_tzname)(&need, nb, 2, 0));
    OS_ERR(_localtime64, EINVAL, 1, 0, O(Localtime, _localtime64)(NULL));
    OS_ERR(_localtime64_s, EINVAL, 1, 0, O(LocaltimeS, _localtime64_s)(NULL, &t));
    OS_ERR(_mktime64, EINVAL, 1, 0, O(Mktime, _mktime64)(NULL));

    // Put TZ back in both tables and the process, and run both _tzsets.
    ope(os_tz[0] ? os_tz : "TZ=");
    ots();
    pe(app_tz[0] ? app_tz : "TZ=");
    pts();
    check("os-tz", "restored", *otz() == *ptz() && *odl() == *pdl() && *odb() == *pdb() && !strcmp(otn()[0], ptn()[0]) &&
                                   is_a(O(Getenv, getenv)("TZ"), os_tz[0] ? os_tz + 3 : NULL) &&
                                   is_a(P(Getenv, getenv)("TZ"), app_tz[0] ? app_tz + 3 : NULL) &&
                                   process_is("TZ", app_tz[0] ? app_tz + 3 : NULL));
}

// ------------------------------- the OS state's locale (D888, D889, run r1)

typedef char *(*Setlocale)(int, const char *);
typedef unsigned (*UintVoid)(void);
typedef struct lconv *(*Localeconv)(void);
typedef wchar_t **(*LcNames)(void);
typedef const unsigned short *(*Pctype)(void);
typedef wint_t (*WMap)(wint_t);
typedef int (*WIs)(wint_t);
typedef int (*WIsCtype)(wint_t, wctype_t);
typedef int (*IsCtype)(int, int);
typedef int (*Cmp)(const char *, const char *);
typedef int (*NCmp)(const char *, const char *, size_t);
typedef int (*WCmp)(const wchar_t *, const wchar_t *);
typedef int (*WNCmp)(const wchar_t *, const wchar_t *, size_t);
typedef char *(*StrMap)(char *);
typedef wchar_t *(*WStrMap)(wchar_t *);
typedef int (*WStrMapS)(wchar_t *, size_t);
typedef double (*Strtod)(const char *, char **);
typedef float (*Strtof)(const char *, char **);
typedef double (*Atof)(const char *);
typedef double (*Wcstod)(const wchar_t *, wchar_t **);
typedef double (*Wtof)(const wchar_t *);
typedef int (*Mbtowc)(wchar_t *, const char *, size_t);
typedef int (*Wctomb)(char *, wchar_t);
typedef size_t (*Mbstowcs)(wchar_t *, const char *, size_t);
typedef size_t (*Wcstombs)(char *, const wchar_t *, size_t);
typedef int (*MbstowcsS)(size_t *, wchar_t *, size_t, const char *, size_t);
typedef int (*WcstombsS)(size_t *, char *, size_t, const wchar_t *, size_t);
typedef size_t (*Wcrtomb)(char *, wchar_t, mbstate_t *);
typedef size_t (*Wcsrtombs)(char *, const wchar_t **, size_t, mbstate_t *);

// The narrow and wide class functions, by name, with the classes Windows
// gives 'a', '7', ' ' and 0xE4 in the "C" locale (bytes above 0x7F have none).
static const char *const NARROW_CLASSES[] = {"isalnum", "isalpha", "isblank", "iscntrl", "isdigit", "isgraph",
                                             "islower", "isprint", "ispunct", "isspace", "isupper", "isxdigit"};
static const char *const WIDE_CLASSES[] = {"iswalnum", "iswalpha", "iswcntrl", "iswdigit", "iswgraph", "iswlower",
                                           "iswprint", "iswpunct", "iswspace", "iswupper", "iswxdigit"};

// Each class twin answers as its plain function for c (both states in the
// same locale), and each case twin maps as its plain function.
static void same_classes(const char *tag, int c) {
    char twin[32], what[48];
    for (unsigned i = 0; i < sizeof NARROW_CLASSES / sizeof *NARROW_CLASSES; i++) {
        snprintf(twin, sizeof twin, "_o_%s", NARROW_CLASSES[i]);
        snprintf(what, sizeof what, "%s.%s", NARROW_CLASSES[i], tag);
        check("ok", what, ((IntOfInt)sym(NARROW_CLASSES[i]))(c) == ((IntOfInt)sym(twin))(c));
    }
    for (unsigned i = 0; i < sizeof WIDE_CLASSES / sizeof *WIDE_CLASSES; i++) {
        snprintf(twin, sizeof twin, "_o_%s", WIDE_CLASSES[i]);
        snprintf(what, sizeof what, "%s.%s", WIDE_CLASSES[i], tag);
        check("ok", what, ((WIs)sym(WIDE_CLASSES[i]))((wint_t)c) == ((WIs)sym(twin))((wint_t)c));
    }
    snprintf(what, sizeof what, "_isctype.%s", tag);
    check("ok", what, P(IsCtype, _isctype)(c, _ALPHA | _DIGIT) == O(IsCtype, _isctype)(c, _ALPHA | _DIGIT));
    snprintf(what, sizeof what, "iswctype.%s", tag);
    check("ok", what, P(WIsCtype, iswctype)((wint_t)c, _ALPHA) == O(WIsCtype, iswctype)((wint_t)c, _ALPHA));
    snprintf(what, sizeof what, "tolower.%s", tag);
    check("ok", what, P(IntOfInt, tolower)(c) == O(IntOfInt, tolower)(c));
    snprintf(what, sizeof what, "towupper.%s", tag);
    check("ok", what, P(WMap, towupper)((wint_t)c) == O(WMap, towupper)((wint_t)c));
}

static void locales(void) {
    Setlocale psl = P(Setlocale, setlocale), osl = O(Setlocale, setlocale);
    WMap ptl = P(WMap, towlower), otl = O(WMap, towlower), ptu = P(WMap, towupper), otu = O(WMap, towupper);
    UintVoid pcp = P(UintVoid, ___lc_codepage_func), ocp = O(UintVoid, ___lc_codepage_func);
    IntOfVoid pmx = P(IntOfVoid, ___mb_cur_max_func), omx = O(IntOfVoid, ___mb_cur_max_func);
    IntOfInt pal = P(IntOfInt, isalpha), oal = O(IntOfInt, isalpha);
    IntOfInt pup = P(IntOfInt, toupper), oup = O(IntOfInt, toupper);
    Localeconv plc = P(Localeconv, localeconv), olc = O(Localeconv, localeconv);
    LcNames pln = P(LcNames, ___lc_locale_name_func), oln = O(LcNames, ___lc_locale_name_func);
    Pctype ppt = P(Pctype, __pctype_func), opt = O(Pctype, __pctype_func);

    // r1 locale-c-towlower-c4 196 and locale-c-o-towlower-c4 196: in "C"
    // only A to Z map (D889, the plain function's fix).
    check("os-locale", "c.towlower-c4", ptl(0xC4) == 0xC4 && otl(0xC4) == 0xC4);
    check("os-locale", "c.towlower-ascii", ptl(L'Q') == L'q' && otl(L'Q') == L'q');
    // Inferred from those lines (D889): towupper likewise, and units above
    // U+00FF.
    check("os-locale", "c.towupper-e4", ptu(0xE4) == 0xE4 && otu(0xE4) == 0xE4 && ptu(L'q') == L'Q' && otu(L'q') == L'Q');
    check("os-locale", "c.towlower-391", ptl(0x391) == 0x391 && otl(0x391) == 0x391);
    // r1 locale-c-iswalpha-e4 1 and locale-c-o-iswalpha-e4 1: the wide
    // classes are not the "C" locale's ASCII ones.
    check("os-locale", "c.iswalpha-e4", P(WIs, iswalpha)(0xE4) != 0 && O(WIs, iswalpha)(0xE4) != 0);
    // r1 locale-app-initial C and locale-os-initial C.
    check("os-locale", "initial", is_a(psl(LC_ALL, NULL), "C") && is_a(osl(LC_ALL, NULL), "C"));
    check("os-locale", "initial.ctype", is_a(osl(LC_CTYPE, NULL), "C"));
    // r1 locale-os-codepage 0 in "C"; locale-*-mb-cur-max 1.
    check("os-locale", "c.codepage", pcp() == 0 && ocp() == 0);
    check("os-locale", "c.mb-cur-max", pmx() == 1 && omx() == 1);
    check("os-locale", "c.lc-names", pln()[LC_CTYPE] == NULL && oln()[LC_CTYPE] == NULL && pln() != oln());
    same_classes("c-a", 'a');
    same_classes("c-7", '7');
    same_classes("c-sp", ' ');
    same_classes("c-e4", 0xE4);

    // r1 locale-app-set-de de-DE, locale-app-after-app-set de-DE and
    // locale-os-after-app-set C: the application's setlocale does not reach
    // the OS copy. Ours has no de-DE (D107, D203); its code page 1252
    // English locale stands in, which has the same class and case data for
    // the characters below.
    check("os-locale", "app-set", is_a(psl(LC_ALL, "en-US"), "en-US"));
    check("os-locale", "app-set.os", is_a(osl(LC_ALL, NULL), "C") && is_a(osl(LC_CTYPE, NULL), "C"));
    // r1 locale-app-codepage 1252 and locale-os-codepage 0.
    check("os-locale", "app-set.codepage", pcp() == 1252 && ocp() == 0);
    // r1 locale-app-mb-cur-max 1 and locale-os-mb-cur-max 1.
    check("os-locale", "app-set.mb-cur-max", pmx() == 1 && omx() == 1);
    // r1 locale-app-isalpha-e4 1 and locale-os-isalpha-e4 0.
    check("os-locale", "app-set.isalpha-e4", pal(0xE4) != 0 && oal(0xE4) == 0);
    check("os-locale", "app-set.pctype-e4", (ppt()[0xE4] & _ALPHA) != 0 && (opt()[0xE4] & _ALPHA) == 0);
    check("os-locale", "app-set.isctype-e4",
          P(IsCtype, _isctype)(0xE4, _ALPHA) != 0 && O(IsCtype, _isctype)(0xE4, _ALPHA) == 0);
    // r1 locale-app-toupper-e4 196 and locale-os-toupper-e4 228.
    check("os-locale", "app-set.toupper-e4", pup(0xE4) == 0xC4 && oup(0xE4) == 0xE4);
    check("os-locale", "app-set.tolower-c4", P(IntOfInt, tolower)(0xC4) == 0xE4 && O(IntOfInt, tolower)(0xC4) == 0xC4);
    // r1 locale-de-towlower-c4 228 and locale-de-o-towlower-c4 196.
    check("os-locale", "app-set.towlower-c4", ptl(0xC4) == 0xE4 && otl(0xC4) == 0xC4);
    check("os-locale", "app-set.towupper-e4", ptu(0xE4) == 0xC4 && otu(0xE4) == 0xE4);
    // r1 locale-app-decimal-point , and locale-os-decimal-point .: each
    // state's lconv follows its own locale. Ours: the English decimal point
    // is '.' too, so the English thousands separator "," tells them apart
    // from the "C" locale's "".
    struct lconv *pl = plc(), *ol = olc();
    check("os-locale", "app-set.localeconv", pl && ol && pl != ol && !strcmp(ol->decimal_point, ".") &&
                                                 !strcmp(pl->thousands_sep, ",") && !strcmp(ol->thousands_sep, ""));
    // r1 locale-os-strtod-1,5-x10 10: the OS "C" decimal point.
    check("os-locale", "app-set.strtod", (long long)(O(Strtod, strtod)("1,5", NULL) * 10) == 10);
    // r1 locale-os-stricmp-e4-c4 1 (ours folds A to Z only in every locale,
    // where Windows' de-DE gives the application 0: the plain function's gap).
    check("os-locale", "app-set.stricmp-e4-c4", O(Cmp, _stricmp)("\xe4", "\xc4") > 0);
    check("os-locale", "app-set.lc-names", pln()[LC_CTYPE] != NULL && oln()[LC_CTYPE] == NULL);
    // The multibyte conversions take their state's code page: U+20AC is
    // 0x80 in 1252 and has no byte in "C".
    char mb[8] = "";
    wchar_t wc = 0, owc = 0;
    check("os-locale", "app-set.wctomb", P(Wctomb, wctomb)(mb, 0x20AC) == 1 && (unsigned char)mb[0] == 0x80);
    OS_ERR(wctomb, EILSEQ, 0, 0, O(Wctomb, wctomb)(mb, 0x20AC));
    check("os-locale", "app-set.mbtowc", P(Mbtowc, mbtowc)(&wc, "\x80", 1) == 1 && wc == 0x20AC &&
                                             O(Mbtowc, mbtowc)(&owc, "\x80", 1) == 1 && owc == 0x80);
    // Narrow and wide in-place case mapping.
    char s1[] = "a\xe4", s2[] = "a\xe4";
    P(StrMap, _strupr)(s1);
    O(StrMap, _strupr)(s2);
    check("os-locale", "app-set._strupr", !strcmp(s1, "A\xc4") && !strcmp(s2, "A\xe4"));
    wchar_t w1[] = L"a\xe4", w2[] = L"a\xe4";
    P(WStrMap, _wcsupr)(w1);
    O(WStrMap, _wcsupr)(w2);
    check("os-locale", "app-set._wcsupr", !wcscmp(w1, L"A\xc4") && !wcscmp(w2, L"A\xe4"));
    psl(LC_ALL, "C");

    // r1 locale-os-set-fr fr-FR, locale-app-after-os-set C,
    // locale-os-after-os-set fr-FR and locale-app-codepage-after-os-set 0:
    // the OS setlocale does not reach the application. Ours has no fr-FR;
    // its code page 1252 locale stands in.
    check("os-locale", "os-set", is_a(osl(LC_ALL, ".1252"), "English_United States.1252"));
    check("os-locale", "os-set.app", is_a(psl(LC_ALL, NULL), "C") && is_a(osl(LC_ALL, NULL), "English_United States.1252"));
    check("os-locale", "os-set.codepage", pcp() == 0 && ocp() == 1252);
    check("os-locale", "os-set.isalpha-e4", pal(0xE4) == 0 && oal(0xE4) != 0);
    check("os-locale", "os-set.toupper-e4", pup(0xE4) == 0xE4 && oup(0xE4) == 0xC4);
    check("os-locale", "os-set.towlower-c4", ptl(0xC4) == 0xC4 && otl(0xC4) == 0xE4);
    pl = plc(), ol = olc();
    check("os-locale", "os-set.localeconv", !strcmp(pl->thousands_sep, "") && !strcmp(ol->thousands_sep, ","));
    check("os-locale", "os-set.lc-names", pln()[LC_CTYPE] == NULL && oln()[LC_CTYPE] != NULL);
    char s3[] = "a\xe4", s4[] = "A\xc4";
    O(StrMap, _strupr)(s3);
    O(StrMap, _strlwr)(s4);
    check("os-locale", "os-set._strupr", !strcmp(s3, "A\xc4") && !strcmp(s4, "a\xe4"));
    wchar_t w3[] = L"a\xe4", w4[] = L"A\xc4";
    check("os-locale", "os-set._wcsupr_s", O(WStrMapS, _wcsupr_s)(w3, 3) == 0 && !wcscmp(w3, L"A\xc4"));
    check("os-locale", "os-set._wcslwr_s", O(WStrMapS, _wcslwr_s)(w4, 3) == 0 && !wcscmp(w4, L"a\xe4"));
    wchar_t w5[] = L"a\xe4";
    check("os-locale", "os-set._wcsupr.plain", P(WStrMapS, _wcsupr_s)(w5, 3) == 0 && !wcscmp(w5, L"A\xe4"));
    // The OS conversions in code page 1252.
    size_t n = 0;
    wchar_t wb[4] = L"";
    const wchar_t *src = L"\x20ac";
    check("os-locale", "os-set.wctomb", O(Wctomb, wctomb)(mb, 0x20AC) == 1 && (unsigned char)mb[0] == 0x80);
    check("os-locale", "os-set.wcstombs", O(Wcstombs, wcstombs)(mb, L"\x20ac", 4) == 1 && (unsigned char)mb[0] == 0x80);
    check("os-locale", "os-set.mbstowcs", O(Mbstowcs, mbstowcs)(wb, "\x80", 4) == 1 && wb[0] == 0x20AC);
    check("os-locale", "os-set.mbstowcs_s",
          O(MbstowcsS, mbstowcs_s)(&n, wb, 4, "\x80", _TRUNCATE) == 0 && n == 2 && wb[0] == 0x20AC);
    check("os-locale", "os-set.wcstombs_s",
          O(WcstombsS, wcstombs_s)(&n, mb, 4, L"\x20ac", _TRUNCATE) == 0 && n == 2 && (unsigned char)mb[0] == 0x80);
    check("os-locale", "os-set.wcrtomb", O(Wcrtomb, wcrtomb)(mb, 0x20AC, NULL) == 1 && (unsigned char)mb[0] == 0x80);
    check("os-locale", "os-set.wcsrtombs",
          O(Wcsrtombs, wcsrtombs)(mb, &src, 4, NULL) == 1 && src == NULL && (unsigned char)mb[0] == 0x80);
    APP_ERR(wctomb, EILSEQ, 0, P(Wctomb, wctomb)(mb, 0x20AC));
    // A name that is refused is refused by both: the OS copy reaches exactly
    // what the plain function reaches (D889). The OS locale stays. (Not
    // "fr-FR", which Windows knows: native run C11.)
    check("os-locale", "refused", psl(LC_ALL, "x") == NULL && osl(LC_ALL, "x") == NULL &&
                                      is_a(osl(LC_ALL, NULL), "English_United States.1252"));
    // One category: the LC_ALL query lists them (D203's form), the
    // application's stays "C".
    check("os-locale", "category", is_a(osl(LC_NUMERIC, "C"), "C") &&
                                       is_a(osl(LC_ALL, NULL), "LC_COLLATE=English_United States.1252;LC_CTYPE=English_"
                                                               "United States.1252;LC_MONETARY=English_United "
                                                               "States.1252;LC_NUMERIC=C;LC_TIME=English_United "
                                                               "States.1252") &&
                                       is_a(psl(LC_ALL, NULL), "C"));
    OS_ERR(setlocale, EINVAL, 1, 0, osl(9, NULL));
    APP_ERR(setlocale, EINVAL, 1, psl(9, NULL));

    // r1 locale-os-restored C, locale-app-restored C.
    osl(LC_ALL, "C");
    check("os-locale", "restored", is_a(osl(LC_ALL, NULL), "C") && is_a(psl(LC_ALL, NULL), "C") && ocp() == 0 &&
                                       pcp() == 0 && !strcmp(olc()->thousands_sep, ""));

    // Both in "C": each twin's result is the plain function's, and a failing
    // twin reports through the OS state.
    char *pe = NULL, *oe = NULL;
    check("ok", "strtod", P(Strtod, strtod)("2.5x", &pe) == O(Strtod, strtod)("2.5x", &oe) && pe == oe);
    check("ok", "strtof", P(Strtof, strtof)("0.25", NULL) == O(Strtof, strtof)("0.25", NULL));
    check("ok", "atof", P(Atof, atof)("1e3") == O(Atof, atof)("1e3"));
    check("ok", "wcstod", P(Wcstod, wcstod)(L"7.5", NULL) == O(Wcstod, wcstod)(L"7.5", NULL));
    check("ok", "_wtof", P(Wtof, _wtof)(L"-3") == O(Wtof, _wtof)(L"-3"));
    check("ok", "_stricmp", O(Cmp, _stricmp)("HeLLo", "hello") == 0 && O(Cmp, _stricmp)("a", "B") < 0);
    check("ok", "_strnicmp", O(NCmp, _strnicmp)("ABCx", "abcy", 3) == 0);
    check("ok", "_wcsicmp", O(WCmp, _wcsicmp)(L"ABC", L"abc") == 0);
    check("ok", "_wcsnicmp", O(WNCmp, _wcsnicmp)(L"ABx", L"aby", 2) == 0);
    check("ok", "_wcsicoll", O(WCmp, _wcsicoll)(L"Hello", L"hELLO") == 0);
    check("ok", "wcscoll", O(WCmp, wcscoll)(L"a", L"b") < 0);
    check("ok", "strcoll", O(Cmp, strcoll)("b", "a") > 0);
    char s5[] = "MiX", s6[] = "MiX";
    check("ok", "_strlwr", !strcmp(O(StrMap, _strlwr)(s5), "mix") && !strcmp(O(StrMap, _strupr)(s6), "MIX"));
    check("ok", "isblank.tab", P(IntOfInt, isblank)('\t') == O(IntOfInt, isblank)('\t'));
    check("ok", "towlower.c4", ptl(0xC4) == otl(0xC4));
    check("ok", "pctype", ppt() == opt());
    check("ok", "mbtowc", O(Mbtowc, mbtowc)(&owc, "\x80", 1) == 1 && owc == 0x80);
    check("ok", "wcstombs", O(Wcstombs, wcstombs)(mb, L"ab", 4) == 2 && !strcmp(mb, "ab"));
    check("ok", "mbstowcs", O(Mbstowcs, mbstowcs)(wb, "ab", 4) == 2 && !wcscmp(wb, L"ab"));
    float big = 0;
    OS_ERR(strtod, EINVAL, 1, 0, O(Strtod, strtod)(NULL, NULL));
    APP_ERR(strtod, EINVAL, 1, P(Strtod, strtod)(NULL, NULL));
    OS_ERR(strtof, EINVAL, 1, 0, O(Strtof, strtof)(NULL, NULL));
    OS_ERR(strtof.range, ERANGE, 0, 0, big = O(Strtof, strtof)("1e300", NULL));
    check("ok", "strtof.range", big > 3e38f);
    OS_ERR(atof, EINVAL, 1, 0, O(Atof, atof)(NULL));
    OS_ERR(wcstod, EINVAL, 1, 0, O(Wcstod, wcstod)(NULL, NULL));
    OS_ERR(_wtof, EINVAL, 1, 0, O(Wtof, _wtof)(NULL));
    OS_ERR(_stricmp, EINVAL, 1, 0, O(Cmp, _stricmp)(NULL, "a"));
    APP_ERR(_stricmp, EINVAL, 1, P(Cmp, _stricmp)(NULL, "a"));
    OS_ERR(_strnicmp, EINVAL, 1, 0, O(NCmp, _strnicmp)("a", NULL, 1));
    OS_ERR(_wcsicmp, EINVAL, 1, 0, O(WCmp, _wcsicmp)(NULL, L"a"));
    OS_ERR(_wcsnicmp, EINVAL, 1, 0, O(WNCmp, _wcsnicmp)(NULL, L"a", 1));
    OS_ERR(_wcsicoll, EINVAL, 1, 0, O(WCmp, _wcsicoll)(L"a", NULL));
    OS_ERR(wcscoll, EINVAL, 1, 0, O(WCmp, wcscoll)(NULL, L"a"));
    OS_ERR(strcoll, EINVAL, 1, 0, O(Cmp, strcoll)(NULL, "a"));
    APP_ERR(strcoll, EINVAL, 1, P(Cmp, strcoll)(NULL, "a"));
    OS_ERR(_strlwr, EINVAL, 1, 0, O(StrMap, _strlwr)(NULL));
    OS_ERR(_strupr, EINVAL, 1, 0, O(StrMap, _strupr)(NULL));
    APP_ERR(_strupr, EINVAL, 1, P(StrMap, _strupr)(NULL));
    OS_ERR(_wcsupr, EINVAL, 1, 0, O(WStrMap, _wcsupr)(NULL));
    OS_ERR(_wcslwr_s, EINVAL, 1, 0, O(WStrMapS, _wcslwr_s)(NULL, 4));
    OS_ERR(_wcsupr_s, EINVAL, 1, 0, O(WStrMapS, _wcsupr_s)(NULL, 4));
    APP_ERR(_wcsupr_s, EINVAL, 1, P(WStrMapS, _wcsupr_s)(NULL, 4));
    OS_ERR(mbstowcs, EINVAL, 1, 0, O(Mbstowcs, mbstowcs)(wb, NULL, 4));
    APP_ERR(mbstowcs, EINVAL, 1, P(Mbstowcs, mbstowcs)(wb, NULL, 4));
    OS_ERR(wcstombs, EINVAL, 1, 0, O(Wcstombs, wcstombs)(mb, NULL, 4));
    OS_ERR(wcstombs.eilseq, EILSEQ, 0, 0, O(Wcstombs, wcstombs)(mb, L"\x20ac", 4));
    OS_ERR(mbstowcs_s, EINVAL, 1, 0, O(MbstowcsS, mbstowcs_s)(&n, wb, 4, NULL, 1));
    OS_ERR(wcstombs_s, EINVAL, 1, 0, O(WcstombsS, wcstombs_s)(&n, mb, 4, NULL, 1));
    OS_ERR(wcstombs_s.eilseq, EILSEQ, 0, 0, O(WcstombsS, wcstombs_s)(&n, mb, 4, L"\x20ac", _TRUNCATE));
    OS_ERR(wcrtomb, EILSEQ, 0, 0, O(Wcrtomb, wcrtomb)(mb, 0x20AC, NULL));
    src = L"\x20ac";
    OS_ERR(wcsrtombs, EILSEQ, 0, 0, O(Wcsrtombs, wcsrtombs)(mb, &src, 4, NULL));
    OS_ERR(wcsrtombs.null, EINVAL, 1, 0, O(Wcsrtombs, wcsrtombs)(mb, NULL, 4, NULL));
}

// ------------------- the rest of slice 2 (D888, D890, run r1): mbcs, mbstate,
// printf and scanf, wide streams, narrow names, strftime, narrow argv

typedef int (*MbLead)(unsigned);
typedef unsigned char *(*MbsChr)(const unsigned char *, unsigned);
typedef unsigned char *(*MbsNbcpy)(unsigned char *, const unsigned char *, size_t);
typedef size_t (*MbsSpn)(const unsigned char *, const unsigned char *);
typedef unsigned char *(*MbsPbrk)(const unsigned char *, const unsigned char *);
typedef int (*MbsCmp)(const unsigned char *, const unsigned char *);
typedef unsigned char *(*MbsRev)(unsigned char *);
typedef int (*MbsCaseS)(unsigned char *, size_t);
typedef unsigned char *(*MbsInc)(const unsigned char *);
typedef size_t (*Mbrtowc)(wchar_t *, const char *, size_t, mbstate_t *);
typedef size_t (*Mbrlen)(const char *, size_t, mbstate_t *);
typedef size_t (*Mbsrtowcs)(wchar_t *, const char **, size_t, mbstate_t *);

#define U8(s) ((const unsigned char *)(s))

static void mbcs(void) {
    IntOfVoid pg = P(IntOfVoid, _getmbcp), og = O(IntOfVoid, _getmbcp);
    IntOfInt ps = P(IntOfInt, _setmbcp), os = O(IntOfInt, _setmbcp);
    MbLead pl = P(MbLead, _ismbblead), ol = O(MbLead, _ismbblead);
    // r1 settings-app-mbcp 0 and settings-os-mbcp 0.
    check("os-state", "_getmbcp.initial", pg() == 0 && og() == 0);
    // r1 settings-app-ismbblead-81 0 and settings-os-ismbblead-81 0.
    check("os-state", "_ismbblead.initial", pl(0x81) == 0 && ol(0x81) == 0);
    // r1 settings-app-setmbcp-932 0, settings-os-mbcp-after-app-932 0,
    // settings-app-ismbblead-81-932 1, settings-os-ismbblead-81-after-app-932 0.
    check("os-state", "_setmbcp.app", ps(932) == 0 && og() == 0 && pl(0x81) != 0 && ol(0x81) == 0);
    check("os-state", "_setmbcp.app-restored", ps(0) == 0 && pg() == 0 && pl(0x81) == 0);
    // r1 settings-os-setmbcp-932 0, settings-app-mbcp-after-os-932 0; the OS
    // lead byte under 932 is inferred from the application's.
    check("os-state", "_setmbcp.os", os(932) == 0 && og() == 932 && pg() == 0 && ol(0x81) != 0 && pl(0x81) == 0);
    // Inferred: under the OS page 932 the _mbs* twins take 0x81 0x5C as one
    // character; the plain functions, single-byte, do not.
    const unsigned char *d = U8("\x81\x5c" "a\\");
    check("os-mbcs", "_mbschr", O(MbsChr, _mbschr)(d, '\\') == d + 3 && P(MbsChr, _mbschr)(d, '\\') == d + 1);
    check("os-mbcs", "_mbsrchr", O(MbsChr, _mbsrchr)(d, 0x815c) == d && P(MbsChr, _mbsrchr)(d, 0x815c) == d + 3); // the low byte, native run C16
    check("os-mbcs", "_mbsinc", O(MbsInc, _mbsinc)(d) == d + 2 && P(MbsInc, _mbsinc)(d) == d + 1);
    check("os-mbcs", "_mbscspn", O(MbsSpn, _mbscspn)(d, U8("\\")) == 3 && P(MbsSpn, _mbscspn)(d, U8("\\")) == 1);
    check("os-mbcs", "_mbspbrk", O(MbsPbrk, _mbspbrk)(d, U8("\\")) == d + 3 && P(MbsPbrk, _mbspbrk)(d, U8("\\")) == d + 1);
    check("os-mbcs", "_mbsstr", O(MbsPbrk, _mbsstr)(d, U8("\\")) == d + 3 && P(MbsPbrk, _mbsstr)(d, U8("\\")) == d + 1);
    unsigned char r1[] = "\x81\x40" "a", r2[] = "\x81\x40" "a";
    O(MbsRev, _mbsrev)(r1);
    P(MbsRev, _mbsrev)(r2);
    check("os-mbcs", "_mbsrev", !memcmp(r1, "a\x81\x40", 4) && !memcmp(r2, "a\x40\x81", 4));
    unsigned char c1[4] = "xyz", c2[4] = "xyz";
    O(MbsNbcpy, _mbsnbcpy)(c1, U8("\x81\x40" "b"), 1);
    P(MbsNbcpy, _mbsnbcpy)(c2, U8("\x81\x40" "b"), 1);
    check("os-mbcs", "_mbsnbcpy", c1[0] == 0 && c2[0] == 0x81);
    unsigned char u1[] = "\x81\x61" "a", u2[] = "\x81\x61" "a";
    check("os-mbcs", "_mbsupr_s", O(MbsCaseS, _mbsupr_s)(u1, 4) == 0 && P(MbsCaseS, _mbsupr_s)(u2, 4) == 0 &&
                                      !memcmp(u1, "\x81\x61" "A", 4) && !memcmp(u2, "\x81\x41" "A", 4));
    check("os-state", "_setmbcp.os-restored", os(0) == 0 && og() == 0 && ol(0x81) == 0);

    // Both single-byte: each twin's result is the plain function's.
    const unsigned char *s = U8("abcab");
    check("ok", "_ismbblead", pl('a') == ol('a'));
    check("ok", "_mbschr", P(MbsChr, _mbschr)(s, 'b') == O(MbsChr, _mbschr)(s, 'b'));
    check("ok", "_mbsrchr", P(MbsChr, _mbsrchr)(s, 'b') == O(MbsChr, _mbsrchr)(s, 'b'));
    check("ok", "_mbsinc", P(MbsInc, _mbsinc)(s) == O(MbsInc, _mbsinc)(s));
    check("ok", "_mbsspn", P(MbsSpn, _mbsspn)(s, U8("ab")) == 2 && O(MbsSpn, _mbsspn)(s, U8("ab")) == 2);
    check("ok", "_mbscspn", P(MbsSpn, _mbscspn)(s, U8("c")) == O(MbsSpn, _mbscspn)(s, U8("c")));
    check("ok", "_mbspbrk", P(MbsPbrk, _mbspbrk)(s, U8("c")) == O(MbsPbrk, _mbspbrk)(s, U8("c")));
    check("ok", "_mbsstr", P(MbsPbrk, _mbsstr)(s, U8("ca")) == O(MbsPbrk, _mbsstr)(s, U8("ca")));
    check("ok", "_mbscmp", O(MbsCmp, _mbscmp)(U8("a"), U8("b")) < 0 && P(MbsCmp, _mbscmp)(U8("a"), U8("b")) < 0);
    check("ok", "_mbsicmp", O(MbsCmp, _mbsicmp)(U8("AB"), U8("ab")) == 0);
    check("ok", "_mbscoll", O(MbsCmp, _mbscoll)(U8("b"), U8("a")) > 0);
    check("ok", "_mbsicoll", O(MbsCmp, _mbsicoll)(U8("Ab"), U8("aB")) == 0);
    unsigned char v1[] = "abc", v2[] = "abc";
    check("ok", "_mbsrev", O(MbsRev, _mbsrev)(v1) == v1 && P(MbsRev, _mbsrev)(v2) == v2 && !strcmp((char *)v1, "cba") &&
                               !strcmp((char *)v1, (char *)v2));
    unsigned char n1[4] = "", n2[4] = "";
    O(MbsNbcpy, _mbsnbcpy)(n1, U8("ab"), 3);
    P(MbsNbcpy, _mbsnbcpy)(n2, U8("ab"), 3);
    check("ok", "_mbsnbcpy", !memcmp(n1, n2, 4) && !strcmp((char *)n1, "ab"));
    unsigned char l1[] = "MiX", l2[] = "MiX";
    check("ok", "_mbslwr_s", O(MbsCaseS, _mbslwr_s)(l1, 4) == 0 && !strcmp((char *)l1, "mix"));
    check("ok", "_mbsupr_s", O(MbsCaseS, _mbsupr_s)(l2, 4) == 0 && !strcmp((char *)l2, "MIX"));

    int r = 0;
    // Inferred (D890): a page ours does not have is -1 with EINVAL, no
    // handler, the setting unchanged.
    OS_ERR(_setmbcp, EINVAL, 0, 0, r = os(12345));
    check("os-state", "_setmbcp.refused", r == -1 && og() == 0);
    APP_ERR(_setmbcp, EINVAL, 0, ps(12345));
    OS_ERR(_mbschr, EINVAL, 1, 0, O(MbsChr, _mbschr)(NULL, 'a'));
    APP_ERR(_mbschr, EINVAL, 1, P(MbsChr, _mbschr)(NULL, 'a'));
    OS_ERR(_mbsrchr, EINVAL, 1, 0, O(MbsChr, _mbsrchr)(NULL, 'a'));
    OS_ERR(_mbsinc, EINVAL, 1, 0, O(MbsInc, _mbsinc)(NULL));
    OS_ERR(_mbsspn, EINVAL, 1, 0, O(MbsSpn, _mbsspn)(NULL, U8("a")));
    OS_ERR(_mbscspn, EINVAL, 1, 0, O(MbsSpn, _mbscspn)(s, NULL));
    OS_ERR(_mbspbrk, EINVAL, 1, 0, O(MbsPbrk, _mbspbrk)(NULL, U8("a")));
    OS_ERR(_mbsstr, EINVAL, 1, 0, O(MbsPbrk, _mbsstr)(s, NULL));
    OS_ERR(_mbscmp, EINVAL, 1, 0, O(MbsCmp, _mbscmp)(NULL, U8("a")));
    OS_ERR(_mbsicmp, EINVAL, 1, 0, O(MbsCmp, _mbsicmp)(U8("a"), NULL));
    OS_ERR(_mbscoll, EINVAL, 1, 0, O(MbsCmp, _mbscoll)(NULL, U8("a")));
    OS_ERR(_mbsicoll, EINVAL, 1, 0, O(MbsCmp, _mbsicoll)(NULL, U8("a")));
    OS_ERR(_mbsrev, EINVAL, 1, 0, O(MbsRev, _mbsrev)(NULL));
    OS_ERR(_mbsnbcpy, EINVAL, 1, 0, O(MbsNbcpy, _mbsnbcpy)(NULL, U8("a"), 1));
    OS_ERR(_mbslwr_s, EINVAL, 1, 0, O(MbsCaseS, _mbslwr_s)(NULL, 4));
    OS_ERR(_mbsupr_s, EINVAL, 1, 0, O(MbsCaseS, _mbsupr_s)(NULL, 4));
}

static void mbstates(void) {
    Setlocale psl = P(Setlocale, setlocale), osl = O(Setlocale, setlocale);
    Mbrtowc pm = P(Mbrtowc, mbrtowc), om = O(Mbrtowc, mbrtowc);
    Mbrlen pn = P(Mbrlen, mbrlen), on = O(Mbrlen, mbrlen);
    Mbsrtowcs pr = P(Mbsrtowcs, mbsrtowcs), orr = O(Mbsrtowcs, mbsrtowcs);
    wchar_t w = 0, wb[4] = L"";
    // r1 sets both states to .UTF8 for the split.
    check("ok", "mbstate.utf8", psl(LC_ALL, ".UTF8") != NULL && osl(LC_ALL, ".UTF8") != NULL);
    pm(NULL, NULL, 0, NULL);
    pn(NULL, 0, NULL);
    // r1 locale-mbrtowc-split plain=-2 twin=1 char=0xe4: the twin completes
    // C3 A4 (U+00E4), which the plain call left incomplete in the internal
    // mbstate_t: one object for both (D890).
    size_t a = pm(&w, "\xc3", 1, NULL), b = om(&w, "\xa4", 1, NULL);
    check("shared", "mbrtowc.split", a == (size_t)-2 && b == 1 && w == 0xE4);
    // r1 locale-mbrlen-split plain=-2 twin=1: E2 82 then AC (U+20AC).
    a = pn("\xe2\x82", 2, NULL), b = on("\xac", 1, NULL);
    check("shared", "mbrlen.split", a == (size_t)-2 && b == 1);
    // Each call converts in its own state's locale (inferred from r1's
    // locale lines, D890): the OS state in UTF-8, the application in "C".
    psl(LC_ALL, "C");
    const char *src = "\xc3\xa4";
    check("os-locale", "mbrtowc", om(&w, src, 2, NULL) == 2 && w == 0xE4 && pm(&w, src, 2, NULL) == 1 && w == 0xC3);
    check("os-locale", "mbrlen", on(src, 2, NULL) == 2 && pn(src, 2, NULL) == 1);
    check("os-locale", "mbsrtowcs", orr(wb, &src, 4, NULL) == 1 && wb[0] == 0xE4 && src == NULL);
    src = "\xc3\xa4";
    check("os-locale", "mbsrtowcs.plain", pr(wb, &src, 4, NULL) == 2 && wb[0] == 0xC3 && wb[1] == 0xA4);
    OS_ERR(mbrtowc, EILSEQ, 0, 0, om(&w, "\xff", 1, NULL));
    OS_ERR(mbrlen, EILSEQ, 0, 0, on("\xff", 1, NULL));
    src = "\xff";
    OS_ERR(mbsrtowcs.eilseq, EILSEQ, 0, 0, orr(wb, &src, 4, NULL));
    OS_ERR(mbsrtowcs, EINVAL, 1, 0, orr(wb, NULL, 4, NULL));
    APP_ERR(mbsrtowcs, EINVAL, 1, pr(wb, NULL, 4, NULL));
    // The reverse: the application in UTF-8, the OS state in "C".
    osl(LC_ALL, "C");
    psl(LC_ALL, ".UTF8");
    APP_ERR(mbrtowc, EILSEQ, 0, pm(&w, "\xff", 1, NULL));
    check("os-locale", "mbrtowc.os-c", om(&w, "\xff", 1, NULL) == 1 && w == 0xFF);
    psl(LC_ALL, "C");
    // Both in "C": the twins' results are the plain functions'.
    src = "ab";
    check("ok", "mbrtowc", pm(&w, "a", 1, NULL) == om(&w, "a", 1, NULL) && w == L'a');
    check("ok", "mbrlen", pn("a", 1, NULL) == on("a", 1, NULL));
    check("ok", "mbsrtowcs", orr(wb, &src, 4, NULL) == 2 && !wcsncmp(wb, L"ab", 2) && src == NULL);
    check("os-locale", "restored", is_a(psl(LC_ALL, NULL), "C") && is_a(osl(LC_ALL, NULL), "C"));
}

typedef int (*VsprintfFn)(unsigned long long, char *, size_t, const char *, _locale_t, va_list);
typedef int (*VswprintfFn)(unsigned long long, wchar_t *, size_t, const wchar_t *, _locale_t, va_list);
typedef int (*VfprintfFn)(unsigned long long, FILE *, const char *, _locale_t, va_list);
typedef int (*VfwprintfFn)(unsigned long long, FILE *, const wchar_t *, _locale_t, va_list);
typedef int (*VsnprintfSFn)(unsigned long long, char *, size_t, size_t, const char *, _locale_t, va_list);
typedef int (*VsnwprintfSFn)(unsigned long long, wchar_t *, size_t, size_t, const wchar_t *, _locale_t, va_list);
typedef int (*VsscanfFn)(unsigned long long, const char *, size_t, const char *, _locale_t, va_list);
typedef int (*VswscanfFn)(unsigned long long, const wchar_t *, size_t, const wchar_t *, _locale_t, va_list);
typedef int (*VfscanfFn)(unsigned long long, FILE *, const char *, _locale_t, va_list);
typedef int (*VfwscanfFn)(unsigned long long, FILE *, const wchar_t *, _locale_t, va_list);

// Each wrapper calls the export `name` (plain or twin) with options 0.
static int pr_s(const char *name, char *b, size_t n, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VsprintfFn)sym(name))(0, b, n, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int pr_ws(const char *name, wchar_t *b, size_t n, const wchar_t *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VswprintfFn)sym(name))(0, b, n, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int pr_f(const char *name, FILE *f, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VfprintfFn)sym(name))(0, f, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int pr_wf(const char *name, FILE *f, const wchar_t *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VfwprintfFn)sym(name))(0, f, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int pr_sn(const char *name, char *b, size_t size, size_t count, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VsnprintfSFn)sym(name))(0, b, size, count, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int pr_wsn(const char *name, wchar_t *b, size_t size, size_t count, const wchar_t *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VsnwprintfSFn)sym(name))(0, b, size, count, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int sc_s(const char *name, const char *in, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VsscanfFn)sym(name))(0, in, in ? strlen(in) : 1, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int sc_ws(const char *name, const wchar_t *in, const wchar_t *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VswscanfFn)sym(name))(0, in, in ? wcslen(in) : 1, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int sc_f(const char *name, FILE *f, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VfscanfFn)sym(name))(0, f, fmt, NULL, ap);
    va_end(ap);
    return r;
}

static int sc_wf(const char *name, FILE *f, const wchar_t *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = ((VfwscanfFn)sym(name))(0, f, fmt, NULL, ap);
    va_end(ap);
    return r;
}

// The stream's whole content is `want`; the stream is emptied for the next
// writer.
static int holds(FILE *f, const char *want) {
    char got[64] = "";
    fflush(f);
    fseek(f, 0, SEEK_SET);
    size_t n = fread(got, 1, sizeof got - 1, f);
    int ok = n == strlen(want) && memcmp(got, want, n) == 0;
    fseek(f, 0, SEEK_SET);
    return ok && _chsize_s(_fileno(f), 0) == 0;
}

// The plain export and its twin give `want` for the same call.
#define BOTH_S(n, want, ...) \
    do { \
        char pb_[32] = "", ob_[32] = ""; \
        int pr_ = pr_s(#n, pb_, sizeof pb_, __VA_ARGS__), or_ = pr_s("_o_" #n, ob_, sizeof ob_, __VA_ARGS__); \
        check("ok", #n, pr_ == or_ && pr_ == (int)strlen(want) && !strcmp(pb_, want) && !strcmp(ob_, want)); \
    } while (0)
#define BOTH_WS(n, want, ...) \
    do { \
        wchar_t pb_[32] = L"", ob_[32] = L""; \
        int pr_ = pr_ws(#n, pb_, 32, __VA_ARGS__), or_ = pr_ws("_o_" #n, ob_, 32, __VA_ARGS__); \
        check("ok", #n, pr_ == or_ && pr_ == (int)wcslen(want) && !wcscmp(pb_, want) && !wcscmp(ob_, want)); \
    } while (0)

static void printfs(void) {
    Setlocale psl = P(Setlocale, setlocale), osl = O(Setlocale, setlocale);
    IntOfInt count = P(IntOfInt, _set_printf_count_output);
    char b[64];
    wchar_t wb[16];
    int n = -7, r;

    // r1 printf-plain-count-off ret=-1 n=-7 app-handler=1 os-handler=0 and
    // printf-twin-count-off ret=-1 n=-7 app-handler=0 os-handler=1: a
    // refused %n reaches the calling state's handler (EINVAL inferred, the
    // plain function's).
    seed();
    r = pr_s("__stdio_common_vsprintf", b, sizeof b, "ab%n", &n);
    check("os-printf", "count-off.plain", r == -1 && n == -7);
    app_failed("%n", EINVAL, 1);
    seed();
    r = pr_s("_o___stdio_common_vsprintf", b, sizeof b, "ab%n", &n);
    check("os-printf", "count-off.twin", r == -1 && n == -7);
    os_failed("%n", EINVAL, 1, 0);
    // r1 printf-plain-app-count-on and printf-twin-app-count-on ret=2 n=2,
    // no handler: the application's _set_printf_count_output serves both.
    int prev = count(1);
    seed();
    r = pr_s("__stdio_common_vsprintf", b, sizeof b, "ab%n", &n);
    check("shared", "count-on.plain", r == 2 && n == 2 && app_hits == 0 && os_hits == 0);
    n = -7;
    r = pr_s("_o___stdio_common_vsprintf", b, sizeof b, "ab%n", &n);
    check("shared", "count-on.twin", r == 2 && n == 2 && app_hits == 0 && os_hits == 0);
    count(prev);

    // Inferred (D890): %ls converts in the calling state's code page; U+20AC
    // is 0x80 in 1252 and has no byte in "C".
    psl(LC_ALL, "en-US");
    r = pr_s("__stdio_common_vsprintf", b, sizeof b, "%ls", L"\x20ac");
    check("os-printf", "ls.app-1252", r == 1 && (unsigned char)b[0] == 0x80);
    OS_ERR(__stdio_common_vsprintf.ls, EILSEQ, 0, 0, r = pr_s("_o___stdio_common_vsprintf", b, sizeof b, "%ls", L"\x20ac"));
    check("os-printf", "ls.os-c", r == -1);
    // %hs widens in the calling state's code page.
    r = pr_ws("_o___stdio_common_vswprintf", wb, 16, L"%hs", "\x80");
    check("os-printf", "hs.os-c", r == 1 && wb[0] == 0x80);
    r = pr_ws("__stdio_common_vswprintf", wb, 16, L"%hs", "\x80");
    check("os-printf", "hs.app-1252", r == 1 && wb[0] == 0x20AC);
    psl(LC_ALL, "C");
    osl(LC_ALL, ".1252");
    r = pr_s("_o___stdio_common_vsprintf", b, sizeof b, "%ls", L"\x20ac");
    check("os-printf", "ls.os-1252", r == 1 && (unsigned char)b[0] == 0x80);
    APP_ERR(__stdio_common_vsprintf.ls, EILSEQ, 0, pr_s("__stdio_common_vsprintf", b, sizeof b, "%ls", L"\x20ac"));
    osl(LC_ALL, "C");

    // Both in "C": each twin's output is the plain function's.
    BOTH_S(__stdio_common_vsprintf, "42-x", "%d-%s", 42, "x");
    BOTH_S(__stdio_common_vsprintf_s, "42-x", "%d-%s", 42, "x");
    BOTH_S(__stdio_common_vsprintf_p, "x-42", "%2$s-%1$d", 42, "x");
    BOTH_WS(__stdio_common_vswprintf, L"42-x", L"%d-%ls", 42, L"x");
    BOTH_WS(__stdio_common_vswprintf_s, L"42-x", L"%d-%ls", 42, L"x");
    BOTH_WS(__stdio_common_vswprintf_p, L"x-42", L"%2$ls-%1$d", 42, L"x");
    {
        char pb[8] = "", ob[8] = "";
        int pr = pr_sn("__stdio_common_vsnprintf_s", pb, 8, _TRUNCATE, "%s", "abcdefghij");
        int orr = pr_sn("_o___stdio_common_vsnprintf_s", ob, 8, _TRUNCATE, "%s", "abcdefghij");
        check("ok", "__stdio_common_vsnprintf_s", pr == -1 && orr == -1 && !strcmp(pb, "abcdefg") && !strcmp(ob, pb));
        wchar_t pw[8] = L"", ow[8] = L"";
        pr = pr_wsn("__stdio_common_vsnwprintf_s", pw, 8, 3, L"%ls", L"abcdef");
        orr = pr_wsn("_o___stdio_common_vsnwprintf_s", ow, 8, 3, L"%ls", L"abcdef");
        check("ok", "__stdio_common_vsnwprintf_s", pr == -1 && orr == -1 && !wcscmp(pw, L"abc") && !wcscmp(ow, pw));
    }
    char name[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os2_printf.txt", tmpa);
    FILE *f = fopen(name, "w+");
    check("ok", "printf.fopen", f != NULL);
    if (f) {
        check("ok", "__stdio_common_vfprintf", pr_f("__stdio_common_vfprintf", f, "%d", 4) == 1 &&
                                                   pr_f("_o___stdio_common_vfprintf", f, "%s", "2") == 1 && holds(f, "42"));
        check("ok", "__stdio_common_vfprintf_s", pr_f("_o___stdio_common_vfprintf_s", f, "%d", 7) == 1 && holds(f, "7"));
        check("ok", "__stdio_common_vfprintf_p", pr_f("_o___stdio_common_vfprintf_p", f, "%2$d%1$d", 1, 2) == 2 &&
                                                     holds(f, "21"));
        check("ok", "__stdio_common_vfwprintf", pr_wf("__stdio_common_vfwprintf", f, L"%d", 4) == 1 &&
                                                    pr_wf("_o___stdio_common_vfwprintf", f, L"%ls", L"2") == 1 &&
                                                    holds(f, "42"));
        check("ok", "__stdio_common_vfwprintf_s", pr_wf("_o___stdio_common_vfwprintf_s", f, L"%d", 7) == 1 && holds(f, "7"));
        check("ok", "__stdio_common_vfwprintf_p",
              pr_wf("_o___stdio_common_vfwprintf_p", f, L"%2$d%1$d", 1, 2) == 2 && holds(f, "21"));
        // Inferred (D890): a wide format to a text stream writes in the
        // calling state's code page.
        psl(LC_ALL, "en-US");
        r = pr_wf("__stdio_common_vfwprintf", f, L"%lc", 0x20AC);
        check("os-printf", "vfwprintf.app-1252", r == 1 && holds(f, "\x80"));
        // Native run C16: '?' for a character of an argument, without an error.
        OS_ERR(__stdio_common_vfwprintf.eilseq, OS_ERRNO, 0, 0, r = pr_wf("_o___stdio_common_vfwprintf", f, L"%lc", 0x20AC));
        check("os-printf", "vfwprintf.os-c", r == 1 && holds(f, "?"));
        psl(LC_ALL, "C");

        // scanf, both in "C".
        int i = 0, j = 0;
        char c = 0;
        fputs("42 7", f);
        fseek(f, 0, SEEK_SET);
        check("ok", "__stdio_common_vfscanf", sc_f("__stdio_common_vfscanf", f, "%d", &i) == 1 &&
                                                  sc_f("_o___stdio_common_vfscanf", f, "%d", &j) == 1 && i == 42 && j == 7);
        fseek(f, 0, SEEK_SET);
        check("ok", "__stdio_common_vfwscanf", sc_wf("_o___stdio_common_vfwscanf", f, L"%d %d", &i, &j) == 2 && i == 42 &&
                                                   j == 7);
        holds(f, "42 7");
        OS_ERR(__stdio_common_vfprintf, EINVAL, 1, 0, pr_f("_o___stdio_common_vfprintf", f, NULL));
        OS_ERR(__stdio_common_vfprintf_s, EINVAL, 1, 0, pr_f("_o___stdio_common_vfprintf_s", f, NULL));
        OS_ERR(__stdio_common_vfprintf_p, EINVAL, 1, 0, pr_f("_o___stdio_common_vfprintf_p", f, NULL));
        OS_ERR(__stdio_common_vfwprintf, EINVAL, 1, 0, pr_wf("_o___stdio_common_vfwprintf", f, NULL));
        OS_ERR(__stdio_common_vfwprintf_s, EINVAL, 1, 0, pr_wf("_o___stdio_common_vfwprintf_s", f, NULL));
        OS_ERR(__stdio_common_vfwprintf_p, EINVAL, 1, 0, pr_wf("_o___stdio_common_vfwprintf_p", f, NULL));
        OS_ERR(__stdio_common_vfscanf, EINVAL, 1, 0, sc_f("_o___stdio_common_vfscanf", f, NULL));
        OS_ERR(__stdio_common_vfwscanf, EINVAL, 1, 0, sc_wf("_o___stdio_common_vfwscanf", f, NULL));
        APP_ERR(__stdio_common_vfprintf, EINVAL, 1, pr_f("__stdio_common_vfprintf", f, NULL));
        fclose(f);
        (void)c;
    }
    remove(name);
    {
        int i = 0, pi = 0;
        char c = 0, pc = 0;
        wchar_t wc = 0;
        check("ok", "__stdio_common_vsscanf", sc_s("__stdio_common_vsscanf", "42 x", "%d %c", &pi, &pc) == 2 &&
                                                  sc_s("_o___stdio_common_vsscanf", "42 x", "%d %c", &i, &c) == 2 && i == pi &&
                                                  c == pc && i == 42 && c == 'x');
        check("ok", "__stdio_common_vswscanf", sc_ws("_o___stdio_common_vswscanf", L"42 x", L"%d %lc", &i, &wc) == 2 &&
                                                   i == 42 && wc == L'x');
        // Native runs C15 and C16: %lc stores the byte as a signed char, in either
        // state's locale.
        psl(LC_ALL, "en-US");
        check("os-scanf", "lc", sc_s("__stdio_common_vsscanf", "\x80", "%lc", &wc) == 1 && wc == 0xFF80 &&
                                    sc_s("_o___stdio_common_vsscanf", "\x80", "%lc", &wc) == 1 && wc == 0xFF80);
        psl(LC_ALL, "C");
        OS_ERR(__stdio_common_vsscanf, EINVAL, 1, 0, sc_s("_o___stdio_common_vsscanf", "1", NULL));
        APP_ERR(__stdio_common_vsscanf, EINVAL, 1, sc_s("__stdio_common_vsscanf", "1", NULL));
        OS_ERR(__stdio_common_vswscanf, EINVAL, 1, 0, sc_ws("_o___stdio_common_vswscanf", L"1", NULL));
    }
    OS_ERR(__stdio_common_vsprintf, EINVAL, 1, 0, pr_s("_o___stdio_common_vsprintf", b, sizeof b, NULL));
    OS_ERR(__stdio_common_vsprintf_p, EINVAL, 1, 0, pr_s("_o___stdio_common_vsprintf_p", b, sizeof b, NULL));
    OS_ERR(__stdio_common_vsprintf_s, EINVAL, 1, 0, pr_s("_o___stdio_common_vsprintf_s", b, sizeof b, NULL));
    OS_ERR(__stdio_common_vsprintf_s.small, ERANGE, 1, 0, pr_s("_o___stdio_common_vsprintf_s", b, 2, "abc"));
    OS_ERR(__stdio_common_vswprintf, EINVAL, 1, 0, pr_ws("_o___stdio_common_vswprintf", wb, 16, NULL));
    OS_ERR(__stdio_common_vswprintf_p, EINVAL, 1, 0, pr_ws("_o___stdio_common_vswprintf_p", wb, 16, NULL));
    OS_ERR(__stdio_common_vswprintf_s, EINVAL, 1, 0, pr_ws("_o___stdio_common_vswprintf_s", wb, 16, NULL));
    OS_ERR(__stdio_common_vsnprintf_s, ERANGE, 1, 0, pr_sn("_o___stdio_common_vsnprintf_s", b, 2, 5, "abc"));
    OS_ERR(__stdio_common_vsnwprintf_s, EINVAL, 1, 0, pr_wsn("_o___stdio_common_vsnwprintf_s", wb, 16, 4, NULL));
    APP_ERR(__stdio_common_vsprintf_s.small, ERANGE, 1, pr_s("__stdio_common_vsprintf_s", b, 2, "abc"));
    check("os-locale", "printf.restored", is_a(psl(LC_ALL, NULL), "C") && is_a(osl(LC_ALL, NULL), "C"));
}

typedef wint_t (*Fputwc)(wchar_t, FILE *);
typedef wint_t (*Getwc)(FILE *);
typedef wint_t (*Ungetwc)(wint_t, FILE *);
typedef int (*Fputws)(const wchar_t *, FILE *);
typedef wchar_t *(*Fgetws)(wchar_t *, int, FILE *);

static void wide_streams(void) {
    Setlocale psl = P(Setlocale, setlocale);
    char name[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os2_wide.txt", tmpa);
    FILE *f = fopen(name, "w+");
    check("ok", "wide.fopen", f != NULL);
    if (!f)
        return;
    wchar_t wb[8] = L"";
    // Both in "C": each twin's result is the plain function's.
    check("ok", "fputwc", P(Fputwc, fputwc)(L'a', f) == L'a' && O(Fputwc, fputwc)(L'b', f) == L'b');
    check("ok", "putwc", O(Fputwc, putwc)(L'c', f) == L'c');
    check("ok", "fputws", O(Fputws, fputws)(L"d", f) == 0 && P(Fputws, fputws)(L"e", f) == 0);
    fseek(f, 0, SEEK_SET);
    check("ok", "getwc", O(Getwc, getwc)(f) == L'a' && P(Getwc, getwc)(f) == L'b');
    check("ok", "fgetwc", O(Getwc, fgetwc)(f) == L'c');
    check("ok", "ungetwc", O(Ungetwc, ungetwc)(L'c', f) == L'c' && P(Getwc, fgetwc)(f) == L'c');
    check("ok", "fgetws", O(Fgetws, fgetws)(wb, 8, f) == wb && !wcscmp(wb, L"de") && fseek(f, 3, SEEK_SET) == 0 &&
                              P(Fgetws, fgetws)(wb, 8, f) == wb && !wcscmp(wb, L"de"));
    check("ok", "wide.content", holds(f, "abcde"));

    // Inferred (D890): a text stream converts in the calling state's code
    // page. The application in en-US (U+20AC is 0x80), the OS state in "C".
    psl(LC_ALL, "en-US");
    check("os-wide", "fputwc.app-1252", P(Fputwc, fputwc)(0x20AC, f) == 0x20AC && holds(f, "\x80"));
    OS_ERR(fputwc.eilseq, EILSEQ, 0, 0, O(Fputwc, fputwc)(0x20AC, f));
    OS_ERR(fputws.eilseq, EILSEQ, 0, 0, O(Fputws, fputws)(L"\x20ac", f));
    check("os-wide", "fputwc.os-c", holds(f, ""));
    fputs("\x80\x80", f);
    fseek(f, 0, SEEK_SET);
    check("os-wide", "fgetwc", P(Getwc, fgetwc)(f) == 0x20AC && O(Getwc, fgetwc)(f) == 0x80);
    check("os-wide", "ungetwc", O(Ungetwc, ungetwc)(0x20AC, f) == WEOF && P(Ungetwc, ungetwc)(0x20AC, f) == 0x20AC &&
                                    O(Getwc, getwc)(f) == 0x80);
    psl(LC_ALL, "C");
    holds(f, "\x80\x80");

    OS_ERR(fputwc, EINVAL, 1, 0, O(Fputwc, fputwc)(L'x', NULL));
    OS_ERR(putwc, EINVAL, 1, 0, O(Fputwc, putwc)(L'x', NULL));
    OS_ERR(getwc, EINVAL, 1, 0, O(Getwc, getwc)(NULL));
    OS_ERR(fgetwc, EINVAL, 1, 0, O(Getwc, fgetwc)(NULL));
    OS_ERR(ungetwc, EINVAL, 1, 0, O(Ungetwc, ungetwc)(L'x', NULL));
    OS_ERR(fputws, EINVAL, 1, 0, O(Fputws, fputws)(NULL, f));
    OS_ERR(fgetws, EINVAL, 1, 0, O(Fgetws, fgetws)(NULL, 8, f));
    APP_ERR(fputws, EINVAL, 1, P(Fputws, fputws)(NULL, f));
    fclose(f);
    remove(name);
}

typedef FILE *(*Fopen)(const char *, const char *);
typedef int (*FopenS)(FILE **, const char *, const char *);
typedef FILE *(*Fsopen)(const char *, const char *, int);
typedef FILE *(*Freopen)(const char *, const char *, FILE *);
typedef int (*FreopenS)(FILE **, const char *, const char *, FILE *);
typedef int (*SopenS)(int *, const char *, int, int, int);
typedef int (*Path)(const char *);
typedef int (*PathInt)(const char *, int);
typedef int (*Stat64)(const char *, struct _stat64 *);
typedef char *(*Fullpath)(char *, const char *, size_t);
typedef intptr_t (*Findfirst)(const char *, struct _finddata64i32_t *);
typedef int (*Findnext)(intptr_t, struct _finddata64i32_t *);
typedef int (*Utime64)(const char *, struct __utimbuf64 *);
typedef int (*MktempS)(char *, size_t);

static void narrow_names(void) {
    Setlocale osl = O(Setlocale, setlocale);
    char name[MAX_PATH], missing[MAX_PATH], dir[MAX_PATH], spec[MAX_PATH], u8[MAX_PATH];
    wchar_t wname[MAX_PATH], wu8[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os2_name.txt", tmpa);
    snprintf(missing, sizeof missing, "%smw_os2_name.none", tmpa);
    snprintf(dir, sizeof dir, "%smw_os2_name.dir", tmpa);
    temp_name(wname, L"mw_os2_name.txt");
    _unlink(name);
    RemoveDirectoryA(dir);

    // The OS state's _fmode (r1 fmode-os-after-app-binary and
    // fmode-app-after-os-binary, D888): under the OS binary mode each
    // narrow-name open twin with neither text nor binary asked for is binary.
    check("os-state", "_set_fmode.os", O(IntOfInt, _set_fmode)(_O_BINARY) == 0);
    check("os-fmode", "fopen", binary_file(O(Fopen, fopen)(name, "w"), wname));
    FILE *f = NULL;
    check("os-fmode", "fopen_s", O(FopenS, fopen_s)(&f, name, "w") == 0 && binary_file(f, wname));
    check("os-fmode", "_fsopen", binary_file(O(Fsopen, _fsopen)(name, "w", 0x40), wname));
    f = fopen(name, "w");
    check("os-fmode", "freopen", f && binary_file(O(Freopen, freopen)(name, "w", f), wname));
    FILE *g = NULL;
    f = fopen(name, "w");
    check("os-fmode", "freopen_s", f && O(FreopenS, freopen_s)(&g, name, "w", f) == 0 && binary_file(g, wname));
    int fd = -1;
    check("os-fmode", "_sopen_s",
          O(SopenS, _sopen_s)(&fd, name, _O_WRONLY | _O_CREAT | _O_TRUNC, 0x40, _S_IREAD | _S_IWRITE) == 0 &&
              binary_fd(fd));
    check("os-fmode", "fopen.plain-text", !binary_file(P(Fopen, fopen)(name, "w"), wname));
    check("os-state", "_set_fmode.restored", O(IntOfInt, _set_fmode)(_O_TEXT) == 0);

    // Inferred (D890): the twin converts a narrow name with the file code
    // page of the OS locale; here UTF-8, the application's "C" (ANSI).
    snprintf(u8, sizeof u8, "%smw_os2_\xc3\xa4.u8", tmpa);
    temp_name(wu8, L"mw_os2_\xe4.u8");
    _wunlink(wu8);
    check("os-locale", "names.utf8", osl(LC_ALL, ".UTF8") != NULL);
    f = O(Fopen, fopen)(u8, "w");
    check("os-names", "fopen.utf8", f && GetFileAttributesW(wu8) != INVALID_FILE_ATTRIBUTES);
    if (f)
        fclose(f);
    struct _finddata64i32_t od, pd;
    snprintf(spec, sizeof spec, "%smw_os2_*.u8", tmpa);
    intptr_t oh = O(Findfirst, _findfirst64i32)(spec, &od), ph = P(Findfirst, _findfirst64i32)(spec, &pd);
    check("os-names", "_findfirst64i32.utf8", oh != -1 && ph != -1 && !strcmp(od.name, "mw_os2_\xc3\xa4.u8") &&
                                                  strcmp(pd.name, od.name) != 0);
    if (oh != -1)
        _findclose(oh);
    if (ph != -1)
        _findclose(ph);
    check("os-names", "_access.utf8", O(PathInt, _access)(u8, 0) == 0);
    check("os-names", "_unlink.utf8", O(Path, _unlink)(u8) == 0 && GetFileAttributesW(wu8) == INVALID_FILE_ATTRIBUTES);
    f = P(Fopen, fopen)(u8, "w");
    check("os-names", "fopen.plain", f && GetFileAttributesW(wu8) == INVALID_FILE_ATTRIBUTES);
    if (f)
        fclose(f);
    check("os-names", "remove.plain", P(Path, remove)(u8) == 0);
    osl(LC_ALL, "C");

    // Both in "C": each twin's result is the plain function's.
    f = O(Fopen, fopen)(name, "w");
    check("ok", "fopen", f && fputs("abc", f) >= 0 && fclose(f) == 0);
    check("ok", "_access", O(PathInt, _access)(name, 0) == 0 && P(PathInt, _access)(name, 6) == O(PathInt, _access)(name, 6));
    struct _stat64 s64;
    check("ok", "_stat64", O(Stat64, _stat64)(name, &s64) == 0 && s64.st_size == 3);
    check("ok", "_chmod", O(PathInt, _chmod)(name, _S_IREAD | _S_IWRITE) == 0);
    check("ok", "_utime64", O(Utime64, _utime64)(name, NULL) == 0);
    char *pf = P(Fullpath, _fullpath)(NULL, "x", 0), *of = O(Fullpath, _fullpath)(NULL, "x", 0);
    check("ok", "_fullpath", pf && of && !strcmp(pf, of));
    free(pf);
    free(of);
    check("ok", "_mkdir", O(Path, _mkdir)(dir) == 0);
    OS_ERR(_mkdir, EEXIST, 0, 183, O(Path, _mkdir)(dir));
    // The file and the directory: two entries, then the end.
    snprintf(spec, sizeof spec, "%smw_os2_name.*", tmpa);
    oh = O(Findfirst, _findfirst64i32)(spec, &od), ph = P(Findfirst, _findfirst64i32)(spec, &pd);
    check("ok", "_findfirst64i32", oh != -1 && ph != -1 && !strcmp(od.name, pd.name) && od.size == pd.size);
    check("ok", "_findnext64i32", O(Findnext, _findnext64i32)(oh, &od) == 0 && P(Findnext, _findnext64i32)(ph, &pd) == 0 &&
                                      !strcmp(od.name, pd.name));
    OS_ERR(_findnext64i32.end, ENOENT, 0, OS_DOS, O(Findnext, _findnext64i32)(oh, &od));
    if (oh != -1)
        _findclose(oh);
    if (ph != -1)
        _findclose(ph);
    RemoveDirectoryA(dir);
    char t1[] = "mw_os2_XXXXXX", t2[] = "mw_os2_XXXXXX";
    check("ok", "_mktemp_s", O(MktempS, _mktemp_s)(t1, sizeof t1) == 0 && P(MktempS, _mktemp_s)(t2, sizeof t2) == 0 &&
                                 !strcmp(t1, t2));
    check("ok", "_unlink", O(Path, _unlink)(name) == 0);
    fd = -1;
    check("ok", "_sopen_s", O(SopenS, _sopen_s)(&fd, name, _O_RDWR | _O_CREAT, 0x40, _S_IREAD | _S_IWRITE) == 0 &&
                                fd >= 0 && _close(fd) == 0);
    f = NULL;
    check("ok", "fopen_s", O(FopenS, fopen_s)(&f, name, "r") == 0 && f);
    check("ok", "freopen", f && (f = O(Freopen, freopen)(name, "r", f)) != NULL);
    check("ok", "freopen_s", f && O(FreopenS, freopen_s)(&g, name, "r", f) == 0 && g == f);
    if (f)
        fclose(f);
    f = O(Fsopen, _fsopen)(name, "r", 0x40);
    check("ok", "_fsopen", f != NULL);
    if (f)
        fclose(f);
    check("ok", "remove", O(Path, remove)(name) == 0);

    OS_ERR(fopen, EINVAL, 1, 0, O(Fopen, fopen)(NULL, "r"));
    OS_ERR(fopen.missing, ENOENT, 0, 2, O(Fopen, fopen)(missing, "r"));
    OS_ERR(fopen_s, EINVAL, 1, 0, O(FopenS, fopen_s)(NULL, name, "r"));
    OS_ERR(_fsopen, EINVAL, 1, 0, O(Fsopen, _fsopen)(NULL, "r", 0x40));
    OS_ERR(freopen, EINVAL, 1, 0, O(Freopen, freopen)(name, "w", NULL));
    OS_ERR(freopen_s, EINVAL, 1, 0, O(FreopenS, freopen_s)(NULL, name, "w", stdout));
    OS_ERR(_sopen_s.missing, ENOENT, 0, 2, O(SopenS, _sopen_s)(&fd, missing, _O_RDONLY, 0x40, 0));
    OS_ERR(_access, ENOENT, 0, 2, O(PathInt, _access)(missing, 0));
    OS_ERR(_access.null, EINVAL, 1, 0, O(PathInt, _access)(NULL, 0));
    OS_ERR(_stat64, ENOENT, 0, 2, O(Stat64, _stat64)(missing, &s64));
    OS_ERR(_chmod, ENOENT, 0, 2, O(PathInt, _chmod)(missing, _S_IWRITE));
    OS_ERR(_chmod.null, EINVAL, 1, 0, O(PathInt, _chmod)(NULL, _S_IWRITE));
    OS_ERR(_unlink, ENOENT, 0, 2, O(Path, _unlink)(missing));
    OS_ERR(remove, ENOENT, 0, 2, O(Path, remove)(missing));
    // D204: _mkdir(NULL) is ERROR_PATH_NOT_FOUND, no handler.
    OS_ERR(_mkdir.null, ENOENT, 0, 3, O(Path, _mkdir)(NULL));
    OS_ERR(_utime64, EINVAL, 1, 0, O(Utime64, _utime64)(NULL, NULL));
    OS_ERR(_utime64.missing, ENOENT, 0, 2, O(Utime64, _utime64)(missing, NULL));
    OS_ERR(_mktemp_s, EINVAL, 1, 0, O(MktempS, _mktemp_s)(NULL, 4));
    OS_ERR(_findfirst64i32, ENOENT, 0, OS_DOS, O(Findfirst, _findfirst64i32)(missing, &od));
    OS_ERR(_findnext64i32, EINVAL, 1, 0, O(Findnext, _findnext64i32)(-1, &od));
    {
        char small[2];
        OS_ERR(_fullpath, ERANGE, 0, 0, O(Fullpath, _fullpath)(small, "x", 2));
    }
    APP_ERR(_unlink, ENOENT, 0, P(Path, _unlink)(missing));
    APP_ERR(fopen, EINVAL, 1, P(Fopen, fopen)(NULL, "r"));
}

typedef size_t (*Strftime)(char *, size_t, const char *, const struct tm *);
typedef size_t (*Wcsftime)(wchar_t *, size_t, const wchar_t *, const struct tm *);

static void strftimes(void) {
    Setlocale psl = P(Setlocale, setlocale), osl = O(Setlocale, setlocale);
    Strftime pf = P(Strftime, strftime), of = O(Strftime, strftime);
    Wcsftime pw = P(Wcsftime, wcsftime), ow = O(Wcsftime, wcsftime);
    // 2009-12-22 00:00:00, a Tuesday, standard time.
    struct tm t = {0, 0, 0, 22, 11, 109, 2, 355, 0};
    char pb[32] = "", ob[32] = "";
    wchar_t pwb[32] = L"", owb[32] = L"";
    // Inferred (D890): each formats in its own state's LC_TIME; English
    // (United States) writes four-digit years in %x, "C" two.
    psl(LC_ALL, "en-US");
    check("os-time", "strftime.x", pf(pb, 32, "%x", &t) == 10 && !strcmp(pb, "12/22/2009") && of(ob, 32, "%x", &t) == 8 &&
                                       !strcmp(ob, "12/22/09"));
    check("os-time", "wcsftime.x", pw(pwb, 32, L"%x", &t) == 10 && !wcscmp(pwb, L"12/22/2009") &&
                                       ow(owb, 32, L"%x", &t) == 8 && !wcscmp(owb, L"12/22/09"));
    psl(LC_ALL, "C");
    osl(LC_ALL, "en-US");
    check("os-time", "strftime.x-os", of(ob, 32, "%x", &t) == 10 && pf(pb, 32, "%x", &t) == 8);
    osl(LC_ALL, "C");
    // Inferred (D890): %Z names the calling state's zone (r1 tz-* for the
    // zones themselves). The OS table's TZ and the application's are put back.
    char os_tz[64] = "", app_tz[64] = "";
    const char *v = O(Getenv, getenv)("TZ");
    if (v)
        snprintf(os_tz, sizeof os_tz, "TZ=%s", v);
    v = P(Getenv, getenv)("TZ");
    if (v)
        snprintf(app_tz, sizeof app_tz, "TZ=%s", v);
    O(Putenv, _putenv)("TZ=QQQ3");
    O(VoidVoid, _tzset)();
    check("os-time", "strftime.Z", of(ob, 32, "%Z", &t) == 3 && !strcmp(ob, "QQQ") && pf(pb, 32, "%Z", &t) > 0 &&
                                       strcmp(pb, "QQQ") != 0);
    check("os-time", "wcsftime.Z", ow(owb, 32, L"%Z", &t) == 3 && !wcscmp(owb, L"QQQ"));
    O(Putenv, _putenv)(os_tz[0] ? os_tz : "TZ=");
    O(VoidVoid, _tzset)();
    P(Putenv, _putenv)(app_tz[0] ? app_tz : "TZ=");
    P(VoidVoid, _tzset)();
    check("os-time", "tz.restored", is_a(O(Getenv, getenv)("TZ"), os_tz[0] ? os_tz + 3 : NULL) &&
                                        is_a(P(Getenv, getenv)("TZ"), app_tz[0] ? app_tz + 3 : NULL));

    check("ok", "strftime", pf(pb, 32, "%Y-%m-%d %H:%M", &t) == of(ob, 32, "%Y-%m-%d %H:%M", &t) && !strcmp(pb, ob) &&
                                !strcmp(pb, "2009-12-22 00:00"));
    check("ok", "wcsftime", pw(pwb, 32, L"%A %j", &t) == ow(owb, 32, L"%A %j", &t) && !wcscmp(pwb, owb) &&
                                !wcscmp(pwb, L"Tuesday 356"));
    OS_ERR(strftime, EINVAL, 1, 0, of(NULL, 32, "%x", &t));
    OS_ERR(strftime.small, ERANGE, 0, 0, of(ob, 4, "%x", &t));
    OS_ERR(strftime.tm, EINVAL, 1, 0, of(ob, 32, "%x", NULL));
    OS_ERR(wcsftime, EINVAL, 1, 0, ow(NULL, 32, L"%x", &t));
    OS_ERR(wcsftime.small, ERANGE, 0, 0, ow(owb, 4, L"%x", &t));
    APP_ERR(strftime.small, ERANGE, 0, pf(pb, 4, "%x", &t));
}

static void narrow_argv(void) {
    // r1 process-configure-narrow-argv 0, process-o-configure-narrow-argv 0,
    // process-app-argv-after-twin other, process-argv-value other: the twin
    // replaces the table the application's __p___argv returns.
    int pr = P(IntOfInt, _configure_narrow_argv)(1);
    char **before = *P(PArgv, __p___argv)();
    int orr = O(IntOfInt, _configure_narrow_argv)(1);
    char **after = *P(PArgv, __p___argv)();
    int argc = *P(PInt, __p___argc)();
    check("shared", "_configure_narrow_argv", pr == 0 && orr == 0 && before && after && after != before);
    check("shared", "_configure_narrow_argv.table", *O(PArgv, __p___argv)() == after && argc >= 1 && after[0] &&
                                                         after[argc] == NULL);
    OS_ERR(_configure_narrow_argv, EINVAL, 1, 0, O(IntOfInt, _configure_narrow_argv)(7));
    APP_ERR(_configure_narrow_argv, EINVAL, 1, P(IntOfInt, _configure_narrow_argv)(7));
    check("shared", "_configure_narrow_argv.kept", *P(PArgv, __p___argv)() == after);
}

// --------------------------------------------- exit twins, in children (D888)

typedef void (*ExitFn)(int);
typedef void (*VoidFn)(void);
typedef int (*AtexitFn)(void (*)(void));

static const char *child_role;

// ------------------------------------------------------------- D891 (r2)

typedef unsigned (*AbortBeh)(unsigned, unsigned);
typedef void (*EndFn)(void);
typedef void (*EndxFn)(unsigned);

// r2 abort-*: one abort behaviour both states read and set. Queries only:
// nothing aborts in this process; the exit codes are the children's.
static void abort_behavior(void) {
    AbortBeh pab = P(AbortBeh, _set_abort_behavior), oab = O(AbortBeh, _set_abort_behavior);
    unsigned a0 = pab(0, 0), o0 = oab(0, 0);
    // r2 abort-app-initial 0x2, abort-os-initial 0x2.
    check("shared", "abort.initial", a0 == _CALL_REPORTFAULT && o0 == _CALL_REPORTFAULT);
    // r2 abort-app-clear-reportfault-returns 0x2, abort-app-after-app-clear
    // 0x0, abort-os-after-app-clear 0x0.
    check("shared", "abort.app-clear", pab(0, _CALL_REPORTFAULT) == 2 && pab(0, 0) == 0 && oab(0, 0) == 0);
    pab(a0, ~0u);
    // r2 abort-app-after-app-set-msg 0x3, abort-os-after-app-set-msg 0x3.
    pab(_WRITE_ABORT_MSG, _WRITE_ABORT_MSG);
    check("shared", "abort.app-set-msg", pab(0, 0) == 3 && oab(0, 0) == 3);
    pab(a0, ~0u);
    // r2 abort-os-clear-reportfault-returns 0x2, abort-os-after-os-clear 0x0,
    // abort-app-after-os-clear 0x0.
    check("shared", "abort.os-clear", oab(0, _CALL_REPORTFAULT) == 2 && oab(0, 0) == 0 && pab(0, 0) == 0);
    oab(o0, ~0u);
    // r2 abort-os-after-os-set-msg 0x3, abort-app-after-os-set-msg 0x3.
    oab(_WRITE_ABORT_MSG, _WRITE_ABORT_MSG);
    check("shared", "abort.os-set-msg", oab(0, 0) == 3 && pab(0, 0) == 3);
    oab(o0, ~0u);
    // r2 abort-restored yes.
    check("shared", "abort.restored", pab(0, 0) == a0 && oab(0, 0) == o0);
    // r2 "observe missing _o_signal", "missing _o__Exit", "missing
    // _o_quick_exit": Windows has none of the three.
    check("absent", "_o_signal", sym("_o_signal") == NULL);
    check("absent", "_o__Exit", sym("_o__Exit") == NULL);
    check("absent", "_o_quick_exit", sym("_o_quick_exit") == NULL);
}

enum { BY_BT, BY_OBT, BY_BTX, BY_CT };
static HANDLE end_go;
static EndFn end_fn;
static EndxFn endx_fn;

// The thread's end after the go event: the case's end call, or a return.
static void end_body(void) {
    WaitForSingleObject(end_go, 20000);
    if (end_fn)
        end_fn();
    else if (endx_fn)
        endx_fn(5);
}

static void __cdecl bt_end(void *p) {
    (void)p;
    end_body();
}

static unsigned __stdcall btx_end(void *p) {
    (void)p;
    end_body();
    return 9;
}

static DWORD WINAPI ct_end(void *p) {
    (void)p;
    end_body();
    return 9;
}

// As the probe's end_case: the thread's exit code, and whether the CRT
// closed the handle it returned (GetHandleInformation on it once a
// duplicate saw the thread end); a handle left open must still name the
// thread, and is closed here.
static void end_case(const char *name, int by, EndFn e, EndxFn ex, DWORD want_code, int want_closed) {
    end_fn = e;
    endx_fn = ex;
    ResetEvent(end_go);
    HANDLE h = NULL;
    if (by == BY_BT || by == BY_OBT)
        h = (HANDLE)(by == BY_BT ? P(Begin, _beginthread) : O(Begin, _beginthread))(bt_end, 0, NULL);
    else if (by == BY_BTX)
        h = (HANDLE)P(BeginEx, _beginthreadex)(NULL, 0, btx_end, NULL, 0, NULL);
    else
        h = CreateThread(NULL, 0, ct_end, NULL, 0, NULL);
    if (!h || h == INVALID_HANDLE_VALUE) {
        check("endthread.started", name, 0);
        return;
    }
    HANDLE dup = NULL;
    DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS);
    SetEvent(end_go);
    DWORD w = dup ? WaitForSingleObject(dup, 20000) : WAIT_FAILED;
    DWORD code = 0x7fff, flags = 0;
    if (dup)
        GetExitCodeThread(dup, &code);
    int open = GetHandleInformation(h, &flags) != 0;
    int names = open && dup && GetThreadId(h) == GetThreadId(dup);
    char what[48];
    snprintf(what, sizeof what, "%s.code", name);
    check("endthread", what, w == WAIT_OBJECT_0 && code == want_code);
    snprintf(what, sizeof what, "%s.handle-closed", name);
    check("endthread", what, want_closed ? !open : names);
    if (names)
        CloseHandle(h);
    if (dup)
        CloseHandle(dup);
}

static void end_threads(void) {
    EndFn pe = P(EndFn, _endthread), oe = O(EndFn, _endthread);
    EndxFn pex = P(EndxFn, _endthreadex), oex = O(EndxFn, _endthreadex);
    end_go = CreateEventW(NULL, TRUE, FALSE, NULL);
    // r2 endthread-bt-plain-end exit-code=0 handle-closed=yes.
    end_case("bt-plain-end", BY_BT, pe, NULL, 0, 1);
    // r2 endthread-bt-twin-end exit-code=0 handle-closed=no
    // handle-names-thread=same.
    end_case("bt-twin-end", BY_BT, oe, NULL, 0, 0);
    // r2 endthread-bt-return exit-code=0 handle-closed=yes.
    end_case("bt-return", BY_BT, NULL, NULL, 0, 1);
    // r2 endthread-bt-plain-endx exit-code=5 handle-closed=yes (the plain
    // _endthreadex closed nothing before D891).
    end_case("bt-plain-endx", BY_BT, NULL, pex, 5, 1);
    // r2 endthread-bt-twin-endx exit-code=5 handle-closed=no.
    end_case("bt-twin-endx", BY_BT, NULL, oex, 5, 0);
    // r2 endthread-obt-twin-end, obt-plain-end, obt-return: a thread
    // _o__beginthread made ends as a _beginthread one.
    end_case("obt-twin-end", BY_OBT, oe, NULL, 0, 0);
    end_case("obt-plain-end", BY_OBT, pe, NULL, 0, 1);
    end_case("obt-return", BY_OBT, NULL, NULL, 0, 1);
    // r2 endthread-btx-plain-endx, btx-twin-endx exit-code=5 and
    // btx-return exit-code=9: no handle closed.
    end_case("btx-plain-endx", BY_BTX, NULL, pex, 5, 0);
    end_case("btx-twin-endx", BY_BTX, NULL, oex, 5, 0);
    end_case("btx-return", BY_BTX, NULL, NULL, 9, 0);
    // r2 endthread-ct-plain-end, ct-twin-end exit-code=0, ct-twin-endx
    // exit-code=5: a CreateThread thread, nothing closed.
    end_case("ct-plain-end", BY_CT, pe, NULL, 0, 0);
    end_case("ct-twin-end", BY_CT, oe, NULL, 0, 0);
    end_case("ct-twin-endx", BY_CT, NULL, oex, 5, 0);
    CloseHandle(end_go);
}

// One worker of the per-thread locale cases: it enables the per-thread mode
// of the application (app), of the OS state (os) or both, sets loc through
// _o_setlocale, and waits with its settings in force while main looks.
static struct {
    int app, os;
    const char *loc;
    int en_app, en_os, q_app, q_os;
    unsigned os_cp;
    char app_locale[160], os_locale[160];
} tl;
static HANDLE tl_ready, tl_done;

static void copy_name(char *d, const char *s, size_t cap) {
    snprintf(d, cap, "%s", s ? s : "(null)");
}

static DWORD WINAPI tl_worker(void *p) {
    (void)p;
    IntOfInt ctl = P(IntOfInt, _configthreadlocale), octl = O(IntOfInt, _configthreadlocale);
    Setlocale psl = P(Setlocale, setlocale), osl = O(Setlocale, setlocale);
    tl.en_app = tl.app ? ctl(_ENABLE_PER_THREAD_LOCALE) : 0;
    tl.en_os = tl.os ? octl(_ENABLE_PER_THREAD_LOCALE) : 0;
    tl.q_app = ctl(0);
    tl.q_os = octl(0);
    osl(LC_ALL, tl.loc);
    copy_name(tl.app_locale, psl(LC_ALL, NULL), sizeof tl.app_locale);
    copy_name(tl.os_locale, osl(LC_ALL, NULL), sizeof tl.os_locale);
    tl.os_cp = O(UintVoid, ___lc_codepage_func)();
    SetEvent(tl_ready);
    WaitForSingleObject(tl_done, 20000);
    return 0;
}

// Runs one worker; main's OS locale while it waits and after it ended.
static void tl_case(int app, int os, const char *loc, char *main_os, char *main_os_after) {
    Setlocale osl = O(Setlocale, setlocale);
    tl.app = app, tl.os = os, tl.loc = loc;
    ResetEvent(tl_ready);
    ResetEvent(tl_done);
    HANDLE th = CreateThread(NULL, 0, tl_worker, NULL, 0, NULL);
    if (!th || WaitForSingleObject(tl_ready, 20000) != WAIT_OBJECT_0)
        check("os-locale", "thread.worker", 0);
    copy_name(main_os, osl(LC_ALL, NULL), 160);
    SetEvent(tl_done);
    if (th) {
        WaitForSingleObject(th, 20000);
        CloseHandle(th);
    }
    copy_name(main_os_after, osl(LC_ALL, NULL), 160);
}

// r2 threadlocale-*: the OS state's own per-thread mode. Ours stands en-US
// and .1252 in for r2's de-DE and fr-FR (D889, D891).
static void thread_locales(void) {
    IntOfInt ctl = P(IntOfInt, _configthreadlocale), octl = O(IntOfInt, _configthreadlocale);
    Setlocale psl = P(Setlocale, setlocale), osl = O(Setlocale, setlocale);
    UintVoid ocp = O(UintVoid, ___lc_codepage_func);
    char main_os[160], after[160];
    tl_ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    tl_done = CreateEventW(NULL, TRUE, FALSE, NULL);
    // r2 threadlocale-main-app-query 2, threadlocale-main-os-query 2.
    check("os-locale", "thread.main-query", ctl(0) == _DISABLE_PER_THREAD_LOCALE && octl(0) == _DISABLE_PER_THREAD_LOCALE);

    // r2 threadlocale-w-app-*: the application's per-thread mode only. The
    // worker's queries are 1 and 2 (worker-app-query 1, worker-os-query 2);
    // its _o_setlocale changes the process-wide OS locale, which main sees
    // while the worker waits and after it ended (main-os-locale de-DE,
    // main-os-locale-after de-DE); the application's stays "C".
    tl_case(1, 0, "en-US", main_os, after);
    check("os-locale", "thread.w-app.enable", tl.en_app == 2);
    check("os-locale", "thread.w-app.query", tl.q_app == 1 && tl.q_os == 2);
    check("os-locale", "thread.w-app.worker", !is_a(tl.os_locale, "C") && is_a(tl.app_locale, "C"));
    check("os-locale", "thread.w-app.main", is_a(main_os, tl.os_locale) && is_a(after, tl.os_locale));
    check("os-locale", "thread.w-app.main-app", is_a(psl(LC_ALL, NULL), "C"));
    // r2 threadlocale-w-app-main-app-query-after 2, main-os-query-after 2.
    check("os-locale", "thread.w-app.main-query", ctl(0) == 2 && octl(0) == 2);
    osl(LC_ALL, "C");

    // r2 threadlocale-w-both-*: both per-thread modes on. The worker's
    // _o_setlocale changes its own OS locale only (worker-os-locale fr-FR,
    // main-os-locale C, main-os-locale-after C).
    tl_case(1, 1, ".1252", main_os, after);
    check("os-locale", "thread.w-both.enable", tl.en_app == 2 && tl.en_os == 2);
    check("os-locale", "thread.w-both.query", tl.q_app == 1 && tl.q_os == 1);
    check("os-locale", "thread.w-both.worker",
          is_a(tl.os_locale, "English_United States.1252") && is_a(tl.app_locale, "C"));
    check("os-locale", "thread.w-both.main", is_a(main_os, "C") && is_a(after, "C"));
    // Inferred: the worker's OS readers follow its own OS locale, main's
    // its "C".
    check("os-locale", "thread.w-both.codepage", tl.os_cp == 1252 && ocp() == 0);
    check("os-locale", "thread.w-both.main-query", ctl(0) == 2 && octl(0) == 2);

    // r2 threadlocale-w-os-*: the OS mode alone (worker-app-query 2,
    // worker-os-query 1): the application's mode does not follow it, and
    // main's OS locale stays "C".
    tl_case(0, 1, "en-US", main_os, after);
    check("os-locale", "thread.w-os.enable", tl.en_os == 2);
    check("os-locale", "thread.w-os.query", tl.q_app == 2 && tl.q_os == 1);
    check("os-locale", "thread.w-os.worker", !is_a(tl.os_locale, "C") && is_a(tl.app_locale, "C"));
    check("os-locale", "thread.w-os.main", is_a(main_os, "C") && is_a(after, "C") && is_a(psl(LC_ALL, NULL), "C"));
    check("os-locale", "thread.w-os.main-query", ctl(0) == 2 && octl(0) == 2);

    // Inferred (Learn _configthreadlocale for the plain function): a bad
    // type is EINVAL and the calling state's handler.
    OS_ERR(_configthreadlocale, EINVAL, 1, 0, octl(5));
    APP_ERR(_configthreadlocale, EINVAL, 1, ctl(5));
    // r2 threadlocale-restored yes.
    check("os-locale", "thread.restored", is_a(psl(LC_ALL, NULL), "C") && is_a(osl(LC_ALL, NULL), "C"));
    CloseHandle(tl_ready);
    CloseHandle(tl_done);
}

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

static void __cdecl mark_sig(int s) {
    (void)s;
    touch("handler");
}

static void __cdecl mark_term(void) {
    touch("handler");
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
    } else if (strcmp(role, "puexit") == 0) {
        P(ExitFn, _exit)(7);
    } else if (strcmp(role, "uExit") == 0) {
        P(ExitFn, _Exit)(7);
    } else if (strcmp(role, "quick") == 0) {
        P(ExitFn, quick_exit)(7);
    } else if (strcmp(role, "exitproc") == 0) {
        ExitProcess(7);
    } else if (strncmp(role, "oabort-", 7) == 0 || strncmp(role, "pabort-", 7) == 0) {
        // r2 child-*abort-aA-oO: the application's behaviour set to A, then
        // the OS state's to O, and an application SIGABRT handler.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        P(AbortBeh, _set_abort_behavior)((unsigned)(role[8] - '0'), 3);
        O(AbortBeh, _set_abort_behavior)((unsigned)(role[11] - '0'), 3);
        signal(SIGABRT, mark_sig);
        if (role[0] == 'o')
            O(VoidFn, abort)();
        else
            P(VoidFn, abort)();
    } else if (strcmp(role, "crtatexit") == 0) {
        O(AtexitFn, _crt_atexit)(mark_os_atexit);
        P(ExitFn, exit)(4);
    } else if (strcmp(role, "abort") == 0 || strcmp(role, "raise") == 0 || strcmp(role, "terminate") == 0) {
        // As the probe's children: no fault report, no message box, then an
        // application handler the twin must not run.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        P(unsigned (*)(unsigned, unsigned), _set_abort_behavior)(0, 3);
        if (strcmp(role, "abort") == 0) {
            signal(SIGABRT, mark_sig);
            O(VoidFn, abort)();
        } else if (strcmp(role, "raise") == 0) {
            signal(SIGTERM, mark_sig);
            O(IntOfInt, raise)(SIGTERM);
        } else {
            P(SetTerm, set_terminate)(mark_term);
            O(VoidFn, terminate)();
        }
    } else if (strcmp(role, "opurecall") == 0 || strcmp(role, "purecall") == 0) {
        // D892: _purecall is the calling state's abort; an application
        // SIGABRT handler that returns.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        P(unsigned (*)(unsigned, unsigned), _set_abort_behavior)(0, 3);
        signal(SIGABRT, mark_sig);
        if (role[0] == 'o')
            O(IntOfVoid, _purecall)();
        else
            P(IntOfVoid, _purecall)();
    } else if (strcmp(role, "fcloseall") == 0) {
        int n = O(IntOfVoid, _fcloseall)();
        ExitProcess(n == 1 && size_of(flushed) == 4 ? 0x77 : 0x78);
    }
    ExitProcess(0x76);
    return 1;
}

static void clear_markers(const char *role) {
    static const char *const what[] = {"flushed", "atexit", "osatexit", "handler"};
    char path[MAX_PATH];
    for (unsigned i = 0; i < 4; i++) {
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
    // r1 child-uexit code=0x7 atexit=no; r2 child-fl-o-uexit flushed=yes:
    // the buffered bytes reach the file at ucrtbase's detach (D891).
    code = run_child("uexit");
    check("child", "_exit.code", code == 7);
    check("child", "_exit.atexit", !has("uexit", "atexit"));
    check("child", "_exit.flushed", marker_size("uexit", "flushed") == 4);
    clear_markers("uexit");
    // r2 child-fl-uexit, child-fl-uExit, child-fl-quick, child-fl-exitproc:
    // code=0x7 flushed=yes; the plain _exit, _Exit and quick_exit, and a
    // bare ExitProcess, flush at ucrtbase's detach too (D891). None runs
    // the atexit function (D104; r2 does not measure it).
    static const char *const flushes[] = {"puexit", "uExit", "quick", "exitproc"};
    for (unsigned i = 0; i < 4; i++) {
        char name[32];
        code = run_child(flushes[i]);
        snprintf(name, sizeof name, "%s.code", flushes[i]);
        check("child", name, code == 7);
        snprintf(name, sizeof name, "%s.flushed", flushes[i]);
        check("child", name, marker_size(flushes[i], "flushed") == 4);
        snprintf(name, sizeof name, "%s.atexit", flushes[i]);
        check("child", name, !has(flushes[i], "atexit"));
        clear_markers(flushes[i]);
    }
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
    // r1 child-abort, child-raise, child-terminate: code=0x3 atexit=no
    // handler=no. _o_abort and _o_raise(SIGTERM) read the OS state's signal
    // table, which holds the defaults; _o_terminate calls the OS state's
    // terminate handler, not the application's. The abort behaviour is the
    // one _set_abort_behavior sets (D888: _o__set_abort_behavior is absent).
    static const char *const ends[] = {"abort", "raise", "terminate"};
    for (unsigned i = 0; i < 3; i++) {
        char name[32];
        code = run_child(ends[i]);
        snprintf(name, sizeof name, "%s.code", ends[i]);
        check("child", name, code == 3);
        snprintf(name, sizeof name, "%s.atexit", ends[i]);
        check("child", name, !has(ends[i], "atexit"));
        snprintf(name, sizeof name, "%s.handler", ends[i]);
        check("child", name, !has(ends[i], "handler"));
        clear_markers(ends[i]);
    }
    // r2 child-oabort-a0-o2 code=0xc0000409 handler=no, child-oabort-a2-o0
    // code=0x3 handler=no, child-abort-a2-o0 code=0x3 handler=yes,
    // child-abort-a0-o2 code=0xc0000409 handler=yes: the last setter of the
    // one abort behaviour decides (D891); _o_abort runs no application
    // handler, abort does.
    static const struct {
        const char *role;
        DWORD code;
        int handler;
    } aborts[] = {{"oabort-a0-o2", 0xC0000409, 0}, {"oabort-a2-o0", 3, 0}, {"pabort-a2-o0", 3, 1}, {"pabort-a0-o2", 0xC0000409, 1}};
    for (unsigned i = 0; i < 4; i++) {
        char name[32];
        code = run_child(aborts[i].role);
        snprintf(name, sizeof name, "%s.code", aborts[i].role);
        check("child", name, code == aborts[i].code);
        snprintf(name, sizeof name, "%s.handler", aborts[i].role);
        check("child", name, has(aborts[i].role, "handler") == aborts[i].handler);
        clear_markers(aborts[i].role);
    }
    // D892: _o__purecall aborts in the OS state (code 3, no application
    // handler), _purecall in the application's (its handler runs, then 3).
    code = run_child("opurecall");
    check("child", "_purecall.os.code", code == 3);
    check("child", "_purecall.os.handler", !has("opurecall", "handler"));
    clear_markers("opurecall");
    code = run_child("purecall");
    check("child", "_purecall.code", code == 3);
    check("child", "_purecall.handler", has("purecall", "handler"));
    clear_markers("purecall");
}

// ------------------------------------------------- D892: slice 3, group 1

typedef int (*G1Rename)(const char *, const char *);
typedef int (*G1Stat64i32)(const char *, struct _stat64i32 *);
typedef int (*G1Stat32i64)(const char *, struct _stat32i64 *);
typedef int (*G1Fstat64i32)(int, struct _stat64i32 *);
typedef long long (*G1Wtoi64)(const wchar_t *);
typedef int (*G1Void)(void);
typedef void (*G1Ftime)(struct __timeb64 *);
typedef int (*G1GetTz)(long *);
typedef char *(*G1Getcwd)(char *, int);
typedef int (*G1Creat)(const char *, int);
typedef _locale_t (*G1Create)(int, const char *);
typedef void (*G1Free)(_locale_t);
typedef double (*G1Strtod)(const char *, char **, _locale_t);
typedef float (*G1Strtof)(const char *, char **, _locale_t);
typedef long (*G1Strtol)(const char *, char **, int, _locale_t);
typedef int (*G1Chsize)(int, long);
typedef int (*G1Dispatch)(const wchar_t *, int, int, int, int *, int);
typedef wchar_t *(*G1Wgetdcwd)(int, wchar_t *, int);
typedef void (*G1Destroy)(PSLIST_HEADER);
typedef wchar_t *(*G1Itow)(int, wchar_t *, int);
typedef size_t (*G1Mbstrlen)(const char *);
typedef int (*G1Memicmp)(const void *, const void *, size_t);
typedef char *(*G1Setlocale)(int, const char *);

// D892: the 22 names ucrtbase lacked, plain and twin. _heapchk,
// _free_locale and __std_type_info_destroy_list read no CRT state (K1);
// the rest report in the OS state, and rename, _stat64i32, _stat32i64,
// _getcwd, _creat and _mbstrlen read the OS locale (K2L). _purecall is in
// exits().
static void slice3_group1(void) {
    char name[MAX_PATH], name2[MAX_PATH], missing[MAX_PATH], nodir[MAX_PATH], u8[MAX_PATH];
    wchar_t wname[MAX_PATH], wmissing[MAX_PATH], wu8[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os3_a.txt", tmpa);
    snprintf(name2, sizeof name2, "%smw_os3_b.txt", tmpa);
    snprintf(missing, sizeof missing, "%smw_os3_none.txt", tmpa);
    snprintf(nodir, sizeof nodir, "%smw_os3_none\\x.txt", tmpa);
    temp_name(wname, L"mw_os3_a.txt");
    temp_name(wmissing, L"mw_os3_none.txt");
    _unlink(name);
    _unlink(name2);

    // K1: no CRT state.
    SAME("k1", _heapchk, P(G1Void, _heapchk)(), O(G1Void, _heapchk)());
    check("k1", "_heapchk.ok", O(G1Void, _heapchk)() == _HEAPOK);
    O(G1Free, _free_locale)(P(G1Create, _create_locale)(LC_ALL, "C"));
    P(G1Free, _free_locale)(O(G1Create, _create_locale)(LC_ALL, "C"));
    O(G1Free, _free_locale)(NULL);
    check("k1", "_free_locale", 1);
    SLIST_HEADER *list = _aligned_malloc(sizeof(SLIST_HEADER), 16);
    InitializeSListHead(list);
    InterlockedPushEntrySList(list, (PSLIST_ENTRY)malloc(32));
    InterlockedPushEntrySList(list, (PSLIST_ENTRY)malloc(32));
    O(G1Destroy, __std_type_info_destroy_list)(list);
    check("k1", "__std_type_info_destroy_list", QueryDepthSList(list) == 0);
    _aligned_free(list);

    // rename, the stat family and _creat: the plain function's results.
    int fd = O(G1Creat, _creat)(name, _S_IREAD | _S_IWRITE);
    check("ok", "_creat", fd >= 0 && _write(fd, "abcde", 5) == 5);
    struct _stat64i32 pi, oi;
    check("ok", "_fstat64i32", O(G1Fstat64i32, _fstat64i32)(fd, &oi) == 0 && P(G1Fstat64i32, _fstat64i32)(fd, &pi) == 0 &&
                                   !memcmp(&pi, &oi, sizeof pi) && oi.st_size == 5);
    check("ok", "_chsize", O(G1Chsize, _chsize)(fd, 3) == 0 && _filelengthi64(fd) == 3);
    OS_ERR(_chsize, EINVAL, 1, 0, O(G1Chsize, _chsize)(fd, -1));
    _close(fd);
    OS_ERR(_fstat64i32, EBADF, 1, 0, O(G1Fstat64i32, _fstat64i32)(fd, &oi));
    OS_ERR(_chsize.fd, EBADF, 1, 0, O(G1Chsize, _chsize)(fd, 1));
    APP_ERR(_chsize.fd, EBADF, 1, P(G1Chsize, _chsize)(fd, 1));
    check("ok", "rename", O(G1Rename, rename)(name, name2) == 0 && GetFileAttributesW(wname) == INVALID_FILE_ATTRIBUTES);
    check("ok", "_stat64i32", O(G1Stat64i32, _stat64i32)(name2, &oi) == 0 && P(G1Stat64i32, _stat64i32)(name2, &pi) == 0 &&
                                  !memcmp(&pi, &oi, sizeof pi) && oi.st_size == 3);
    struct _stat32i64 p32, o32;
    check("ok", "_stat32i64", O(G1Stat32i64, _stat32i64)(name2, &o32) == 0 && P(G1Stat32i64, _stat32i64)(name2, &p32) == 0 &&
                                  !memcmp(&p32, &o32, sizeof p32) && o32.st_size == 3);
    fd = O(G1Creat, _creat)(name, _S_IREAD | _S_IWRITE);
    _close(fd);
    OS_ERR(rename.exists, EEXIST, 0, 183, O(G1Rename, rename)(name, name2));
    OS_ERR(rename.missing, ENOENT, 0, 2, O(G1Rename, rename)(missing, name2));
    APP_ERR(rename.missing, ENOENT, 0, P(G1Rename, rename)(missing, name2));
    OS_ERR(_stat64i32, ENOENT, 0, 2, O(G1Stat64i32, _stat64i32)(missing, &oi));
    OS_ERR(_stat64i32.null, EINVAL, 1, 0, O(G1Stat64i32, _stat64i32)(NULL, &oi));
    OS_ERR(_stat32i64, ENOENT, 0, 2, O(G1Stat32i64, _stat32i64)(missing, &o32));
    OS_ERR(_stat32i64.null, EINVAL, 1, 0, O(G1Stat32i64, _stat32i64)(name2, NULL));
    APP_ERR(_stat32i64.null, EINVAL, 1, P(G1Stat32i64, _stat32i64)(name2, NULL));
    OS_ERR(_creat, EINVAL, 1, 0, O(G1Creat, _creat)(NULL, _S_IWRITE));
    OS_ERR(_creat.nodir, ENOENT, 0, 3, O(G1Creat, _creat)(nodir, _S_IWRITE));

    // Inferred (D890, D892): the narrow-name twins convert with the file
    // code page of the OS locale; here UTF-8, the application's "C".
    G1Setlocale osl = O(G1Setlocale, setlocale);
    snprintf(u8, sizeof u8, "%smw_os3_\xc3\xa4.u8", tmpa);
    temp_name(wu8, L"mw_os3_\xe4.u8");
    _wunlink(wu8);
    check("os-locale", "names3.utf8", osl(LC_ALL, ".UTF8") != NULL);
    check("os-names", "rename.utf8", O(G1Rename, rename)(name, u8) == 0 && GetFileAttributesW(wu8) != INVALID_FILE_ATTRIBUTES);
    check("os-names", "_stat64i32.utf8", O(G1Stat64i32, _stat64i32)(u8, &oi) == 0);
    check("os-names", "_stat32i64.utf8", O(G1Stat32i64, _stat32i64)(u8, &o32) == 0);
    check("os-names", "_stat64i32.plain", P(G1Stat64i32, _stat64i32)(u8, &pi) == -1);
    check("os-names", "rename.back", O(G1Rename, rename)(u8, name) == 0);
    fd = O(G1Creat, _creat)(u8, _S_IREAD | _S_IWRITE);
    check("os-names", "_creat.utf8", fd >= 0 && GetFileAttributesW(wu8) != INVALID_FILE_ATTRIBUTES);
    if (fd >= 0)
        _close(fd);
    _wunlink(wu8);
    // _mbstrlen counts in the OS state's LC_CTYPE: UTF-8 there, "C" here.
    check("os-locale", "_mbstrlen.utf8", O(G1Mbstrlen, _mbstrlen)("h\xc3\xa9") == 2 && P(G1Mbstrlen, _mbstrlen)("h\xc3\xa9") == 3);
    OS_ERR(_mbstrlen.invalid, EILSEQ, 0, 0, O(G1Mbstrlen, _mbstrlen)("a\xff"));
    osl(LC_ALL, "C");
    SAME("ok", _mbstrlen, P(G1Mbstrlen, _mbstrlen)("abc"), O(G1Mbstrlen, _mbstrlen)("abc"));
    OS_ERR(_mbstrlen, EINVAL, 1, 0, O(G1Mbstrlen, _mbstrlen)(NULL));
    _unlink(name);
    _unlink(name2);

    // The current directory.
    char pc[MAX_PATH], oc[MAX_PATH];
    check("ok", "_getcwd", O(G1Getcwd, _getcwd)(oc, MAX_PATH) == oc && P(G1Getcwd, _getcwd)(pc, MAX_PATH) == pc && !strcmp(pc, oc));
    char *oa = O(G1Getcwd, _getcwd)(NULL, 0);
    check("ok", "_getcwd.alloc", oa && !strcmp(oa, pc));
    free(oa);
    OS_ERR(_getcwd, ERANGE, 0, 0, O(G1Getcwd, _getcwd)(oc, 2));
    OS_ERR(_getcwd.zero, EINVAL, 1, 0, O(G1Getcwd, _getcwd)(oc, 0));
    wchar_t pw[MAX_PATH], ow[MAX_PATH];
    check("ok", "_wgetdcwd", O(G1Wgetdcwd, _wgetdcwd)(0, ow, MAX_PATH) == ow && P(G1Wgetdcwd, _wgetdcwd)(0, pw, MAX_PATH) == pw &&
                                 !wcscmp(pw, ow));
    int drive = (ow[0] | 0x20) - L'a' + 1;
    check("ok", "_wgetdcwd.drive", O(G1Wgetdcwd, _wgetdcwd)(drive, ow, MAX_PATH) == ow && !wcscmp(pw, ow));
    OS_ERR(_wgetdcwd, EACCES, 1, 0, O(G1Wgetdcwd, _wgetdcwd)(27, ow, MAX_PATH));
    OS_ERR(_wgetdcwd.small, ERANGE, 0, 0, O(G1Wgetdcwd, _wgetdcwd)(0, ow, 2));
    APP_ERR(_wgetdcwd, EACCES, 1, P(G1Wgetdcwd, _wgetdcwd)(27, pw, MAX_PATH));

    // _wsopen_dispatch.
    fd = -2;
    check("ok", "_wsopen_dispatch", O(G1Dispatch, _wsopen_dispatch)(wname, _O_RDWR | _O_CREAT, 0x40, _S_IREAD | _S_IWRITE, &fd, 1) == 0 &&
                                        fd >= 0 && _close(fd) == 0);
    _wunlink(wname);
    OS_ERR(_wsopen_dispatch, ENOENT, 0, 2, O(G1Dispatch, _wsopen_dispatch)(wmissing, _O_RDONLY, 0x40, 0, &fd, 0));
    OS_ERR(_wsopen_dispatch.null, EINVAL, 1, 0, O(G1Dispatch, _wsopen_dispatch)(NULL, _O_RDONLY, 0x40, 0, &fd, 1));

    // Numbers.
    SAME("ok", _wtoi64, P(G1Wtoi64, _wtoi64)(L"-123456789012"), O(G1Wtoi64, _wtoi64)(L"-123456789012"));
    OS_ERR(_wtoi64, EINVAL, 1, 0, O(G1Wtoi64, _wtoi64)(NULL));
    OS_ERR(_wtoi64.range, ERANGE, 0, 0, O(G1Wtoi64, _wtoi64)(L"99999999999999999999"));
    wchar_t pt[40], ot[40];
    P(G1Itow, _itow)(-77, pt, 10);
    O(G1Itow, _itow)(-77, ot, 10);
    check("ok", "_itow", !wcscmp(pt, ot) && !wcscmp(ot, L"-77"));
    OS_ERR(_itow, EINVAL, 1, 0, O(G1Itow, _itow)(5, ot, 1));
    _locale_t l = O(G1Create, _create_locale)(LC_ALL, ".1252");
    char *pe, *oe;
    check("ok", "_create_locale", l != NULL);
    check("ok", "_strtod_l", P(G1Strtod, _strtod_l)("2.5x", &pe, l) == O(G1Strtod, _strtod_l)("2.5x", &oe, NULL) && pe == oe);
    check("ok", "_strtof_l", P(G1Strtof, _strtof_l)("0.25", &pe, NULL) == O(G1Strtof, _strtof_l)("0.25", &oe, l) && pe == oe);
    check("ok", "_strtol_l", P(G1Strtol, _strtol_l)("-ff", &pe, 16, l) == O(G1Strtol, _strtol_l)("-ff", &oe, 16, l) && pe == oe);
    OS_ERR(_strtod_l, EINVAL, 1, 0, O(G1Strtod, _strtod_l)(NULL, NULL, l));
    OS_ERR(_strtof_l.range, ERANGE, 0, 0, O(G1Strtof, _strtof_l)("1e39", NULL, l));
    OS_ERR(_strtol_l, EINVAL, 1, 0, O(G1Strtol, _strtol_l)("1", NULL, 1, l));
    APP_ERR(_strtol_l, EINVAL, 1, P(G1Strtol, _strtol_l)("1", NULL, 1, l));
    O(G1Free, _free_locale)(l);
    // D892: a bad category or name is NULL with no errno and no handler.
    seed();
    check("ok", "_create_locale.bad", O(G1Create, _create_locale)(99, "C") == NULL &&
                                          O(G1Create, _create_locale)(LC_ALL, "Klingon") == NULL);
    check("os.errno", "_create_locale", *os_errno() == OS_ERRNO && *app_errno() == APP_ERRNO && os_hits == 0 && app_hits == 0);
    SAME("ok", _memicmp, P(G1Memicmp, _memicmp)("aBc", "AbD", 3), O(G1Memicmp, _memicmp)("aBc", "AbD", 3));
    OS_ERR(_memicmp, EINVAL, 1, 0, O(G1Memicmp, _memicmp)(NULL, "a", 1));

    // _ftime64: the OS state's zone (D888).
    struct __timeb64 pt64, ot64;
    long otz = 0;
    O(G1Ftime, _ftime64)(&ot64);
    P(G1Ftime, _ftime64)(&pt64);
    O(G1GetTz, _get_timezone)(&otz);
    check("ok", "_ftime64", ot64.timezone == otz / 60 && ot64.millitm < 1000 && pt64.time - ot64.time <= 1);
    OS_ERR(_ftime64, EINVAL, 1, 0, O(G1Ftime, _ftime64)(NULL));
}

typedef char *(*G2Getdcwd)(int, char *, int);
typedef int (*G2Path)(const char *);
typedef int (*G2WPath)(const wchar_t *);
typedef int (*G2Int)(int);
typedef unsigned long (*G2Drives)(void);
typedef unsigned (*G2Diskfree)(unsigned, struct _diskfree_t *);
typedef errno_t (*G2SearchS)(const char *, const char *, char *, size_t);
typedef errno_t (*G2WSearchS)(const wchar_t *, const wchar_t *, wchar_t *, size_t);
typedef void (*G2Search)(const char *, const char *, char *);
typedef void (*G2WSearch)(const wchar_t *, const wchar_t *, wchar_t *);
typedef errno_t (*G2PutenvS)(const char *, const char *);
typedef errno_t (*G2MakeS)(char *, size_t, const char *, const char *, const char *, const char *);
typedef void (*G2Make)(char *, const char *, const char *, const char *, const char *);
typedef void (*G2WMake)(wchar_t *, const wchar_t *, const wchar_t *, const wchar_t *, const wchar_t *);
typedef int (*G2Sopen)(const char *, int, int, int);
typedef errno_t (*G2SopenD)(const char *, int, int, int, int *, int);
typedef int (*G2Wcreat)(const wchar_t *, int);
typedef long (*G2FdLong)(int);
typedef int (*G2Fstat32)(int, struct _stat32 *);
typedef int (*G2Fstat32i64)(int, struct _stat32i64 *);
typedef int (*G2Stat32)(const char *, struct _stat32 *);
typedef int (*G2WStat32)(const wchar_t *, struct _stat32 *);
typedef int (*G2WStat32i64)(const wchar_t *, struct _stat32i64 *);
typedef errno_t (*G2AccessS)(const char *, int);
typedef errno_t (*G2WAccessS)(const wchar_t *, int);
typedef errno_t (*G2UmaskS)(int, int *);
typedef int (*G2Umask)(int);
typedef int (*G2Utime32)(const char *, struct __utimbuf32 *);
typedef int (*G2WUtime32)(const wchar_t *, struct __utimbuf32 *);
typedef int (*G2WUtime64)(const wchar_t *, struct __utimbuf64 *);
typedef int (*G2Futime32)(int, struct __utimbuf32 *);
typedef char *(*G2Mktemp)(char *);
typedef wchar_t *(*G2WMktemp)(wchar_t *);
typedef errno_t (*G2WMktempS)(wchar_t *, size_t);
typedef intptr_t (*G2Find)(const char *, void *);
typedef intptr_t (*G2WFind)(const wchar_t *, void *);
typedef int (*G2Next)(intptr_t, void *);
typedef struct tm *(*G2Tm32)(const __time32_t *);
typedef errno_t (*G2Tm32S)(struct tm *, const __time32_t *);
typedef __time32_t (*G2Mk32)(struct tm *);
typedef double (*G2Diff32)(__time32_t, __time32_t);
typedef errno_t (*G2Ctime32S)(char *, size_t, const __time32_t *);
typedef errno_t (*G2Ctime64S)(char *, size_t, const __time64_t *);
typedef errno_t (*G2WCtime32S)(wchar_t *, size_t, const __time32_t *);
typedef errno_t (*G2WCtime64S)(wchar_t *, size_t, const __time64_t *);
typedef wchar_t *(*G2WCtime32)(const __time32_t *);
typedef wchar_t *(*G2WCtime64)(const __time64_t *);
typedef void (*G2Ftime32)(struct __timeb32 *);
typedef errno_t (*G2Ftime32S)(struct __timeb32 *);
typedef errno_t (*G2Ftime64S)(struct __timeb64 *);
typedef int (*G2Ts32)(struct _timespec32 *, int);
typedef int (*G2Ts64)(struct _timespec64 *, int);
typedef char *(*G2Strdate)(char *);
typedef wchar_t *(*G2WStrdate)(wchar_t *);
typedef errno_t (*G2StrdateS)(char *, size_t);
typedef errno_t (*G2WStrdateS)(wchar_t *, size_t);
typedef unsigned (*G2Getsystime)(struct tm *);
typedef unsigned (*G2Setsystime)(struct tm *, unsigned);
typedef FILE *(*G2Wfdopen)(int, const wchar_t *);
typedef errno_t (*G2WfreopenS)(FILE **, const wchar_t *, const wchar_t *, FILE *);
typedef errno_t (*G2TmpfileS)(FILE **);
typedef int (*G2Rmtmp)(void);
typedef void (*G2Wperror)(const wchar_t *);
typedef _locale_t (*G2WCreate)(int, const wchar_t *);
typedef long (*G2GetTz)(long *);

/// What `_wperror` (plain or twin) writes to stderr with `errno` values
/// set in both states, read back through a file standing in for fd 2.
static int perror_text(G2Wperror f, const wchar_t *prefix, char *out, size_t n) {
    wchar_t wfile[MAX_PATH];
    temp_name(wfile, L"mw_os3b_perror.txt");
    fflush(stderr);
    int saved = _dup(2);
    int fd = _wopen(wfile, _O_CREAT | _O_TRUNC | _O_RDWR | _O_BINARY, _S_IREAD | _S_IWRITE);
    _dup2(fd, 2);
    f(prefix);
    _dup2(saved, 2);
    _close(saved);
    _lseek(fd, 0, SEEK_SET);
    int k = _read(fd, out, (unsigned)n - 1);
    out[k > 0 ? k : 0] = 0;
    _close(fd);
    _wunlink(wfile);
    return k;
}

// D893: slice 3 group 2, the file, directory and time families. _getdrives
// reads no CRT state (K1); the rest report in the OS state; the narrow-name
// twins convert in the OS locale (K2L, inferred as D890's); _localtime32,
// _mktime32, the ctime and ftime twins read the OS time zone; _sopen,
// _sopen_dispatch, _wcreat and _wfdopen take the OS _fmode; _umask_s,
// tmpfile_s and _rmtmp act on the shared _umask and stream table (D888);
// _searchenv reads the OS environment table (D888). The tmpnam_s twins and
// the eight locale-time names are D897's (r3_twins).
static void slice3_group2(void) {
    char name[MAX_PATH], missing[MAX_PATH], dir[MAX_PATH], u8[MAX_PATH], buf[MAX_PATH], obuf[MAX_PATH];
    wchar_t wname[MAX_PATH], wmissing[MAX_PATH], wu8[MAX_PATH], wbuf[MAX_PATH], wobuf[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os3b_a.txt", tmpa);
    snprintf(missing, sizeof missing, "%smw_os3b_none.txt", tmpa);
    snprintf(dir, sizeof dir, "%smw_os3b_dir", tmpa);
    temp_name(wname, L"mw_os3b_a.txt");
    temp_name(wmissing, L"mw_os3b_none.txt");
    _unlink(name);

    // K1: no CRT state.
    SAME("k1", _getdrives, P(G2Drives, _getdrives)(), O(G2Drives, _getdrives)());

    // Time: each twin's result the plain function's; the zone the OS
    // state's (both UTC here, the OS one read through its own getter).
    __time32_t t = 951782400;
    __time64_t t64 = t;
    struct tm pm, om;
    check("ok", "_gmtime32", !memcmp(P(G2Tm32, _gmtime32)(&t), O(G2Tm32, _gmtime32)(&t), sizeof(struct tm)));
    check("same", "_gmtime32.buffer", P(G2Tm32, _gmtime32)(&t) != O(G2Tm32, _gmtime32)(&t));
    check("ok", "_gmtime32_s", P(G2Tm32S, _gmtime32_s)(&pm, &t) == 0 && O(G2Tm32S, _gmtime32_s)(&om, &t) == 0 &&
                                   !memcmp(&pm, &om, sizeof pm));
    check("os-time", "_localtime32", !memcmp(O(G2Tm32, _localtime32)(&t), O(Gmtime, _localtime64)(&t64), sizeof(struct tm)));
    check("os-time", "_localtime32_s", O(G2Tm32S, _localtime32_s)(&om, &t) == 0 &&
                                           !memcmp(&om, O(Gmtime, _localtime64)(&t64), sizeof om));
    om = *O(G2Tm32, _localtime32)(&t);
    check("os-time", "_mktime32", O(G2Mk32, _mktime32)(&om) == t);
    pm = *P(G2Tm32, _gmtime32)(&t);
    check("ok", "_mkgmtime32", P(G2Mk32, _mkgmtime32)(&pm) == O(G2Mk32, _mkgmtime32)(&pm));
    SAME("ok", _difftime32, P(G2Diff32, _difftime32)(9, 2), O(G2Diff32, _difftime32)(9, 2));
    char pc[26], oc[26];
    check("ok", "_ctime32_s", P(G2Ctime32S, _ctime32_s)(pc, 26, &t) == 0 && O(G2Ctime32S, _ctime32_s)(oc, 26, &t) == 0 && !strcmp(pc, oc));
    check("ok", "_ctime64_s", P(G2Ctime64S, _ctime64_s)(pc, 26, &t64) == 0 && O(G2Ctime64S, _ctime64_s)(oc, 26, &t64) == 0 && !strcmp(pc, oc));
    wchar_t pwc[26], owc[26];
    check("ok", "_wctime32_s", P(G2WCtime32S, _wctime32_s)(pwc, 26, &t) == 0 && O(G2WCtime32S, _wctime32_s)(owc, 26, &t) == 0 && !wcscmp(pwc, owc));
    check("ok", "_wctime64_s", P(G2WCtime64S, _wctime64_s)(pwc, 26, &t64) == 0 && O(G2WCtime64S, _wctime64_s)(owc, 26, &t64) == 0 && !wcscmp(pwc, owc));
    wcscpy(pwc, P(G2WCtime32, _wctime32)(&t));
    check("ok", "_wctime32", !wcscmp(pwc, O(G2WCtime32, _wctime32)(&t)));
    check("same", "_wctime64.buffer", P(G2WCtime64, _wctime64)(&t64) != O(G2WCtime64, _wctime64)(&t64));
    check("ok", "_wctime64", !wcscmp(pwc, O(G2WCtime64, _wctime64)(&t64)));
    struct __timeb32 tb;
    struct __timeb64 tb64;
    long otz = 0;
    O(G2GetTz, _get_timezone)(&otz);
    O(G2Ftime32, _ftime32)(&tb);
    check("os-time", "_ftime32", tb.timezone == otz / 60 && tb.millitm < 1000);
    check("os-time", "_ftime32_s", O(G2Ftime32S, _ftime32_s)(&tb) == 0 && tb.timezone == otz / 60);
    check("os-time", "_ftime64_s", O(G2Ftime64S, _ftime64_s)(&tb64) == 0 && tb64.timezone == otz / 60);
    struct _timespec32 ts32;
    struct _timespec64 ts64;
    check("ok", "_timespec32_get", O(G2Ts32, _timespec32_get)(&ts32, TIME_UTC) == P(G2Ts32, _timespec32_get)(&ts32, TIME_UTC));
    check("ok", "_timespec64_get", O(G2Ts64, _timespec64_get)(&ts64, TIME_UTC) == TIME_UTC && O(G2Ts64, _timespec64_get)(&ts64, 0) == 0);
    char pd[9], od[9];
    wchar_t pwd[9], owd[9];
    check("ok", "_strdate", !strcmp(P(G2Strdate, _strdate)(pd), O(G2Strdate, _strdate)(od)));
    check("ok", "_wstrdate", !wcscmp(P(G2WStrdate, _wstrdate)(pwd), O(G2WStrdate, _wstrdate)(owd)));
    check("ok", "_strtime", strlen(O(G2Strdate, _strtime)(od)) == 8 && strlen(P(G2Strdate, _strtime)(pd)) == 8);
    check("ok", "_wstrtime", wcslen(O(G2WStrdate, _wstrtime)(owd)) == 8);
    check("ok", "_strdate_s", O(G2StrdateS, _strdate_s)(od, 9) == 0 && P(G2StrdateS, _strdate_s)(pd, 9) == 0 && !strcmp(pd, od));
    check("ok", "_wstrdate_s", O(G2WStrdateS, _wstrdate_s)(owd, 9) == 0 && wcslen(owd) == 8);
    check("ok", "_strtime_s", O(G2StrdateS, _strtime_s)(od, 9) == 0 && strlen(od) == 8);
    check("ok", "_wstrtime_s", O(G2WStrdateS, _wstrtime_s)(owd, 9) == 0 && wcslen(owd) == 8);
    unsigned pms = P(G2Getsystime, _getsystime)(&pm), oms = O(G2Getsystime, _getsystime)(&om);
    check("ok", "_getsystime", pms < 1000 && oms < 1000 && pm.tm_year == om.tm_year && pm.tm_yday == om.tm_yday);
    OS_ERR(_gmtime32, EINVAL, 1, 0, O(G2Tm32, _gmtime32)(NULL));
    OS_ERR(_gmtime32_s, EINVAL, 1, 0, O(G2Tm32S, _gmtime32_s)(NULL, &t));
    APP_ERR(_gmtime32_s, EINVAL, 1, P(G2Tm32S, _gmtime32_s)(NULL, &t));
    OS_ERR(_localtime32, EINVAL, 1, 0, O(G2Tm32, _localtime32)(NULL));
    OS_ERR(_localtime32_s, EINVAL, 1, 0, O(G2Tm32S, _localtime32_s)(NULL, &t));
    OS_ERR(_mktime32, EINVAL, 1, 0, O(G2Mk32, _mktime32)(NULL));
    struct tm late = {0};
    late.tm_year = 138, late.tm_mday = 20; // the 19th still fits (native run C13)
    OS_ERR(_mkgmtime32.2038, EINVAL, 0, 0, O(G2Mk32, _mkgmtime32)(&late));
    OS_ERR(_difftime32, EINVAL, 0, 0, O(G2Diff32, _difftime32)(-1, 0));
    OS_ERR(_ctime32_s, EINVAL, 1, 0, O(G2Ctime32S, _ctime32_s)(NULL, 26, &t));
    OS_ERR(_ctime64_s.small, EINVAL, 1, 0, O(G2Ctime64S, _ctime64_s)(oc, 25, &t64));
    OS_ERR(_wctime32_s, EINVAL, 1, 0, O(G2WCtime32S, _wctime32_s)(owc, 26, NULL));
    OS_ERR(_wctime64_s, EINVAL, 1, 0, O(G2WCtime64S, _wctime64_s)(NULL, 26, &t64));
    OS_ERR(_wctime32, EINVAL, 1, 0, O(G2WCtime32, _wctime32)(NULL));
    OS_ERR(_wctime64, EINVAL, 1, 0, O(G2WCtime64, _wctime64)(NULL));
    APP_ERR(_wctime64, EINVAL, 1, P(G2WCtime64, _wctime64)(NULL));
    OS_ERR(_ftime32, EINVAL, 1, 0, O(G2Ftime32, _ftime32)(NULL));
    OS_ERR(_ftime32_s, EINVAL, 1, 0, O(G2Ftime32S, _ftime32_s)(NULL));
    OS_ERR(_ftime64_s, EINVAL, 1, 0, O(G2Ftime64S, _ftime64_s)(NULL));
    OS_ERR(_timespec32_get, EINVAL, 1, 0, O(G2Ts32, _timespec32_get)(NULL, TIME_UTC));
    OS_ERR(_timespec64_get, EINVAL, 1, 0, O(G2Ts64, _timespec64_get)(NULL, TIME_UTC));
    OS_ERR(_strdate, EINVAL, 1, 0, O(G2Strdate, _strdate)(NULL));
    OS_ERR(_wstrdate, EINVAL, 1, 0, O(G2WStrdate, _wstrdate)(NULL));
    OS_ERR(_strtime, EINVAL, 1, 0, O(G2Strdate, _strtime)(NULL));
    OS_ERR(_wstrtime, EINVAL, 1, 0, O(G2WStrdate, _wstrtime)(NULL));
    OS_ERR(_strdate_s, ERANGE, 1, OS_DOS, O(G2StrdateS, _strdate_s)(od, 8));
    OS_ERR(_wstrdate_s, EINVAL, 1, 0, O(G2WStrdateS, _wstrdate_s)(NULL, 9));
    OS_ERR(_strtime_s, EINVAL, 1, 0, O(G2StrdateS, _strtime_s)(od, 0));
    OS_ERR(_wstrtime_s, ERANGE, 1, OS_DOS, O(G2WStrdateS, _wstrtime_s)(owd, 3));
    APP_ERR(_strtime_s, EINVAL, 1, P(G2StrdateS, _strtime_s)(pd, 0));
    OS_ERR(_getsystime, EINVAL, 1, 0, O(G2Getsystime, _getsystime)(NULL));
    OS_ERR(_setsystime, OS_ERRNO, 0, OS_DOS, O(G2Setsystime, _setsystime)(NULL, 0));
    // The current time back (the clock unchanged either way): the plain
    // function's result and errno, in the OS state.
    P(G2Getsystime, _getsystime)(&pm);
    seed();
    unsigned pr = P(G2Setsystime, _setsystime)(&pm, 0);
    int pe = *app_errno();
    if (pr != 0) {
        OS_ERR(_setsystime.refused, pe, 0, OS_DOS, O(G2Setsystime, _setsystime)(&pm, 0));
    } else {
        check("ok", "_setsystime", O(G2Setsystime, _setsystime)(&pm, 0) == 0);
    }

    // Descriptors: _sopen, _sopen_dispatch and _wcreat take the OS _fmode.
    int *of = O(PInt, __p__fmode)();
    int saved_fmode = *of;
    O(IntOfInt, _set_fmode)(_O_BINARY);
    check("os-fmode", "_sopen", binary_fd(O(G2Sopen, _sopen)(name, _O_CREAT | _O_RDWR, 0x40, _S_IREAD | _S_IWRITE)));
    int fd = -1;
    check("os-fmode", "_sopen_dispatch", O(G2SopenD, _sopen_dispatch)(name, _O_RDWR, 0x40, 0, &fd, 1) == 0 && binary_fd(fd));
    check("os-fmode", "_wcreat", binary_fd(O(G2Wcreat, _wcreat)(wname, _S_IREAD | _S_IWRITE)));
    O(IntOfInt, _set_fmode)(saved_fmode);
    fd = O(G2Sopen, _sopen)(name, _O_RDWR | _O_BINARY, 0x40, 0);
    check("ok", "_sopen", fd >= 0 && _write(fd, "abcde", 5) == 5);
    SAME("ok", _tell, P(G2FdLong, _tell)(fd), O(G2FdLong, _tell)(fd));
    SAME("ok", _eof, P(G2Int, _eof)(fd), O(G2Int, _eof)(fd));
    SAME("ok", _filelength, P(G2FdLong, _filelength)(fd), O(G2FdLong, _filelength)(fd));
    struct _stat32 ps32, os32;
    struct _stat32i64 ps64, os64;
    check("ok", "_fstat32", P(G2Fstat32, _fstat32)(fd, &ps32) == 0 && O(G2Fstat32, _fstat32)(fd, &os32) == 0 && !memcmp(&ps32, &os32, sizeof ps32));
    check("ok", "_fstat32i64", P(G2Fstat32i64, _fstat32i64)(fd, &ps64) == 0 && O(G2Fstat32i64, _fstat32i64)(fd, &os64) == 0 &&
                                   !memcmp(&ps64, &os64, sizeof ps64));
    struct __utimbuf32 ut = {1000000000, 1000000000};
    check("ok", "_futime32", O(G2Futime32, _futime32)(fd, &ut) == 0);
    _close(fd);
    FD_ERR(G2FdLong, _tell, fd);
    FD_ERR(G2Int, _eof, fd);
    FD_ERR(G2FdLong, _filelength, fd);
    FD_ERR(G2Fstat32, _fstat32, fd, &os32);
    FD_ERR(G2Fstat32i64, _fstat32i64, fd, &os64);
    FD_ERR(G2Futime32, _futime32, fd, &ut);
    APP_ERR(_tell, EBADF, 1, P(G2FdLong, _tell)(fd));
    OS_ERR(_sopen, ENOENT, 0, 2, O(G2Sopen, _sopen)(missing, _O_RDONLY, 0x40, 0));
    OS_ERR(_sopen.null, EINVAL, 1, 0, O(G2Sopen, _sopen)(NULL, _O_RDONLY, 0x40, 0));
    OS_ERR(_sopen_dispatch, ENOENT, 0, 2, O(G2SopenD, _sopen_dispatch)(missing, _O_RDONLY, 0x40, 0, &fd, 1));
    OS_ERR(_wcreat, EINVAL, 1, 0, O(G2Wcreat, _wcreat)(NULL, 0));
    // _umask_s: the one _umask (D888).
    int old = -1, mid = -1;
    check("shared", "_umask_s", O(G2UmaskS, _umask_s)(_S_IWRITE, &old) == 0 && P(G2Umask, _umask)(old) == _S_IWRITE);
    check("shared", "_umask_s.back", P(G2UmaskS, _umask_s)(old, &mid) == 0 && mid == old);
    OS_ERR(_umask_s, EINVAL, 1, 0, O(G2UmaskS, _umask_s)(0x1000, &mid));

    // Names.
    check("ok", "_stat32", P(G2Stat32, _stat32)(name, &ps32) == 0 && O(G2Stat32, _stat32)(name, &os32) == 0 && !memcmp(&ps32, &os32, sizeof ps32) &&
                               os32.st_mtime == 1000000000);
    check("ok", "_wstat32", O(G2WStat32, _wstat32)(wname, &os32) == 0 && !memcmp(&ps32, &os32, sizeof ps32));
    check("ok", "_wstat32i64", O(G2WStat32i64, _wstat32i64)(wname, &os64) == 0 && P(G2WStat32i64, _wstat32i64)(wname, &ps64) == 0 &&
                                   !memcmp(&ps64, &os64, sizeof ps64));
    SAME("ok", _access_s, P(G2AccessS, _access_s)(name, 6), O(G2AccessS, _access_s)(name, 6));
    SAME("ok", _waccess_s, P(G2WAccessS, _waccess_s)(wname, 0), O(G2WAccessS, _waccess_s)(wname, 0));
    check("ok", "_utime32", O(G2Utime32, _utime32)(name, &ut) == 0);
    check("ok", "_wutime32", O(G2WUtime32, _wutime32)(wname, &ut) == 0);
    struct __utimbuf64 ut64 = {1100000000, 1100000000};
    check("ok", "_wutime64", O(G2WUtime64, _wutime64)(wname, &ut64) == 0 && P(G2Stat32, _stat32)(name, &ps32) == 0 &&
                                 ps32.st_mtime == 1100000000);
    OS_ERR(_stat32, ENOENT, 0, 2, O(G2Stat32, _stat32)(missing, &os32));
    OS_ERR(_stat32.null, EINVAL, 1, 0, O(G2Stat32, _stat32)(NULL, &os32));
    APP_ERR(_stat32, ENOENT, 0, P(G2Stat32, _stat32)(missing, &ps32));
    OS_ERR(_wstat32, ENOENT, 0, 2, O(G2WStat32, _wstat32)(wmissing, &os32));
    OS_ERR(_wstat32i64, ENOENT, 0, 2, O(G2WStat32i64, _wstat32i64)(wmissing, &os64));
    OS_ERR(_access_s, ENOENT, 0, 2, O(G2AccessS, _access_s)(missing, 0));
    OS_ERR(_access_s.mode, EINVAL, 1, 0, O(G2AccessS, _access_s)(name, 1));
    OS_ERR(_waccess_s, EINVAL, 1, 0, O(G2WAccessS, _waccess_s)(NULL, 0));
    OS_ERR(_utime32, ENOENT, 0, 2, O(G2Utime32, _utime32)(missing, &ut));
    OS_ERR(_wutime32, ENOENT, 0, 2, O(G2WUtime32, _wutime32)(wmissing, &ut));
    OS_ERR(_wutime64, EINVAL, 1, 0, O(G2WUtime64, _wutime64)(NULL, &ut64));
    char tpl[MAX_PATH], otpl[MAX_PATH];
    snprintf(tpl, sizeof tpl, "%smw_os3bXXXXXX", tmpa);
    strcpy(otpl, tpl);
    check("ok", "_mktemp", P(G2Mktemp, _mktemp)(tpl) == tpl && O(G2Mktemp, _mktemp)(otpl) == otpl && !strcmp(tpl, otpl));
    wchar_t wtpl[MAX_PATH], owtpl[MAX_PATH];
    temp_name(wtpl, L"mw_os3bXXXXXX");
    wcscpy(owtpl, wtpl);
    check("ok", "_wmktemp", P(G2WMktemp, _wmktemp)(wtpl) == wtpl && O(G2WMktemp, _wmktemp)(owtpl) == owtpl && !wcscmp(wtpl, owtpl));
    temp_name(owtpl, L"mw_os3bXXXXXX");
    check("ok", "_wmktemp_s", O(G2WMktempS, _wmktemp_s)(owtpl, wcslen(owtpl) + 1) == 0 && !wcscmp(wtpl, owtpl));
    OS_ERR(_mktemp, EINVAL, 1, 0, O(G2Mktemp, _mktemp)(NULL));
    OS_ERR(_wmktemp, EINVAL, 1, 0, O(G2WMktemp, _wmktemp)(NULL));
    OS_ERR(_wmktemp_s, EINVAL, 1, 0, O(G2WMktempS, _wmktemp_s)(NULL, 0));
    APP_ERR(_wmktemp_s, EINVAL, 1, P(G2WMktempS, _wmktemp_s)(NULL, 0));

    // The 14 searches: the plain function's record; no match ENOENT, a
    // NULL record the handler, both in the OS state.
    char pat[MAX_PATH], nopat[MAX_PATH];
    wchar_t wpat[MAX_PATH], wnopat[MAX_PATH];
    snprintf(pat, sizeof pat, "%smw_os3b_a.*", tmpa);
    snprintf(nopat, sizeof nopat, "%smw_os3b_none.*", tmpa);
    temp_name(wpat, L"mw_os3b_a.*");
    temp_name(wnopat, L"mw_os3b_none.*");
#define G2_FIND(first, next, type, fpat, fnopat, F)                                                                  \
    do {                                                                                                             \
        struct type pf_, of_;                                                                                        \
        memset(&pf_, 0x5a, sizeof pf_);                                                                              \
        memset(&of_, 0x5a, sizeof of_);                                                                              \
        intptr_t ph_ = P(F, first)(fpat, &pf_), oh_ = O(F, first)(fpat, &of_);                                       \
        check("ok", #first, ph_ != -1 && oh_ != -1 && !memcmp(&pf_, &of_, sizeof pf_));                             \
        OS_ERR(next, ENOENT, 0, 0, O(G2Next, next)(oh_, &of_));                                                      \
        /* A narrow one asks for the next file first: there is none. */                                              \
        if (sizeof pf_.name[0] == 1)                                                                                 \
            OS_ERR(next.null, ENOENT, 0, OS_DOS, O(G2Next, next)(oh_, NULL));                                        \
        else                                                                                                         \
            OS_ERR(next.null, EINVAL, 1, 0, O(G2Next, next)(oh_, NULL));                                             \
        _findclose(ph_);                                                                                             \
        _findclose(oh_);                                                                                             \
        OS_ERR(first, ENOENT, 0, 0, O(F, first)(fnopat, &of_));                                                      \
    } while (0)
    G2_FIND(_findfirst32, _findnext32, _finddata32_t, pat, nopat, G2Find);
    G2_FIND(_findfirst32i64, _findnext32i64, _finddata32i64_t, pat, nopat, G2Find);
    G2_FIND(_findfirst64, _findnext64, __finddata64_t, pat, nopat, G2Find);
    G2_FIND(_wfindfirst32, _wfindnext32, _wfinddata32_t, wpat, wnopat, G2WFind);
    G2_FIND(_wfindfirst32i64, _wfindnext32i64, _wfinddata32i64_t, wpat, wnopat, G2WFind);
    G2_FIND(_wfindfirst64, _wfindnext64, _wfinddata64_t, wpat, wnopat, G2WFind);
    G2_FIND(_wfindfirst64i32, _wfindnext64i32, _wfinddata64i32_t, wpat, wnopat, G2WFind);
    APP_ERR(_findfirst32, ENOENT, 0, P(G2Find, _findfirst32)(nopat, &ps32));

    // Narrow names in the OS locale (UTF-8 here, the application's "C";
    // inferred as D890's).
    G1Setlocale osl = O(G1Setlocale, setlocale);
    snprintf(u8, sizeof u8, "%smw_os3b_\xc3\xa4.u8", tmpa);
    temp_name(wu8, L"mw_os3b_\xe4.u8");
    _wunlink(wu8);
    check("os-locale", "names3b.utf8", osl(LC_ALL, ".UTF8") != NULL);
    fd = O(G2Sopen, _sopen)(u8, _O_CREAT | _O_RDWR, 0x40, _S_IREAD | _S_IWRITE);
    check("os-names", "_sopen.utf8", fd >= 0 && GetFileAttributesW(wu8) != INVALID_FILE_ATTRIBUTES);
    if (fd >= 0)
        _close(fd);
    check("os-names", "_stat32.utf8", O(G2Stat32, _stat32)(u8, &os32) == 0 && P(G2Stat32, _stat32)(u8, &ps32) == -1);
    check("os-names", "_access_s.utf8", O(G2AccessS, _access_s)(u8, 0) == 0);
    check("os-names", "_utime32.utf8", O(G2Utime32, _utime32)(u8, &ut) == 0);
    struct _finddata32_t fu;
    intptr_t hu = O(G2Find, _findfirst32)(u8, &fu);
    check("os-names", "_findfirst32.utf8", hu != -1 && !strcmp(fu.name, "mw_os3b_\xc3\xa4.u8"));
    if (hu != -1)
        _findclose(hu);
    _wunlink(wu8);
    snprintf(buf, sizeof buf, "%smw_os3b_\xc3\xa4", tmpa);
    temp_name(wbuf, L"mw_os3b_\xe4");
    CreateDirectoryW(wbuf, NULL);
    check("os-names", "_rmdir.utf8", O(G2Path, _rmdir)(buf) == 0 && GetFileAttributesW(wbuf) == INVALID_FILE_ATTRIBUTES);
    osl(LC_ALL, "C");

    // Directories: the current one is the process's, one for both states.
    char saved[MAX_PATH];
    GetCurrentDirectoryA(MAX_PATH, saved);
    _rmdir(dir);
    _mkdir(dir);
    check("shared", "_chdir", O(G2Path, _chdir)(dir) == 0 && P(G2Getdcwd, _getdcwd)(0, buf, MAX_PATH) && !_stricmp(buf, dir));
    check("ok", "_getdcwd", O(G2Getdcwd, _getdcwd)(0, obuf, MAX_PATH) && !strcmp(buf, obuf));
    MultiByteToWideChar(CP_ACP, 0, saved, -1, wbuf, MAX_PATH);
    check("shared", "_wchdir", O(G2WPath, _wchdir)(wbuf) == 0 && GetCurrentDirectoryW(MAX_PATH, wobuf) && !wcscmp(wbuf, wobuf));
    int drive = (saved[0] | 0x20) - 'a' + 1;
    check("ok", "_chdrive", O(G2Int, _chdrive)(drive) == 0);
    SetCurrentDirectoryA(saved);
    check("ok", "_rmdir", O(G2Path, _rmdir)(dir) == 0);
    struct _diskfree_t pdf, odf;
    check("ok", "_getdiskfree", P(G2Diskfree, _getdiskfree)(0, &pdf) == 0 && O(G2Diskfree, _getdiskfree)(0, &odf) == 0 &&
                                    pdf.bytes_per_sector == odf.bytes_per_sector && pdf.total_clusters == odf.total_clusters);
    OS_ERR(_chdir, EINVAL, 1, 0, O(G2Path, _chdir)(NULL));
    OS_ERR(_chdir.missing, ENOENT, 0, 2, O(G2Path, _chdir)(missing));
    OS_ERR(_wchdir, ENOENT, 0, 2, O(G2WPath, _wchdir)(wmissing));
    APP_ERR(_chdir.missing, ENOENT, 0, P(G2Path, _chdir)(missing));
    OS_ERR(_chdrive, EACCES, 1, ERROR_INVALID_DRIVE, O(G2Int, _chdrive)(27));
    OS_ERR(_getdcwd, EACCES, 1, 0, O(G2Getdcwd, _getdcwd)(27, obuf, MAX_PATH));
    OS_ERR(_getdcwd.small, ERANGE, 0, 0, O(G2Getdcwd, _getdcwd)(0, obuf, 2));
    OS_ERR(_getdiskfree, EINVAL, 1, 0, O(G2Diskfree, _getdiskfree)(27, &odf));
    OS_ERR(_rmdir, ENOENT, 0, 2, O(G2Path, _rmdir)(dir));
    SetCurrentDirectoryA(saved);

    // _searchenv reads the OS state's environment table (D888): a variable
    // only _o__putenv_s set is there, and the twin finds the file through it.
    int wfd = _wcreat(wname, _S_IREAD | _S_IWRITE);
    _close(wfd);
    O(G2PutenvS, _putenv_s)("MW_OS3B_DIRS", tmpa);
    check("os-env", "_searchenv_s", O(G2SearchS, _searchenv_s)("mw_os3b_a.txt", "MW_OS3B_DIRS", obuf, MAX_PATH) == 0 && !_stricmp(obuf, name));
    obuf[0] = 'x';
    O(G2Search, _searchenv)("mw_os3b_a.txt", "MW_OS3B_DIRS", obuf);
    check("os-env", "_searchenv", !_stricmp(obuf, name));
    check("os-env", "_wsearchenv_s", O(G2WSearchS, _wsearchenv_s)(L"mw_os3b_a.txt", L"MW_OS3B_DIRS", wobuf, MAX_PATH) == 0 &&
                                         !_wcsicmp(wobuf, wname));
    O(G2WSearch, _wsearchenv)(L"mw_os3b_a.txt", L"MW_OS3B_DIRS", wobuf);
    check("os-env", "_wsearchenv", !_wcsicmp(wobuf, wname));
    OS_ERR(_searchenv_s.missing, ENOENT, 0, 0, O(G2SearchS, _searchenv_s)("mw_os3b_none.txt", "MW_OS3B_DIRS", obuf, MAX_PATH));
    O(G2PutenvS, _putenv_s)("MW_OS3B_DIRS", "");
    P(G2PutenvS, _putenv_s)("MW_OS3B_DIRS", "");
    OS_ERR(_searchenv_s, EINVAL, 1, 0, O(G2SearchS, _searchenv_s)(NULL, "PATH", obuf, MAX_PATH));
    OS_ERR(_searchenv, EINVAL, 1, 0, O(G2Search, _searchenv)("x", "PATH", NULL));
    OS_ERR(_wsearchenv_s, EINVAL, 1, 0, O(G2WSearchS, _wsearchenv_s)(L"x", L"PATH", wobuf, 0));
    OS_ERR(_wsearchenv, EINVAL, 1, 0, O(G2WSearch, _wsearchenv)(NULL, L"PATH", wobuf));
    APP_ERR(_searchenv_s, EINVAL, 1, P(G2SearchS, _searchenv_s)(NULL, "PATH", buf, MAX_PATH));

    // Paths.
    P(G2Make, _makepath)(buf, "c", "d", "f", "e");
    O(G2Make, _makepath)(obuf, "c", "d", "f", "e");
    check("ok", "_makepath", !strcmp(buf, obuf) && !strcmp(obuf, "c:d\\f.e"));
    check("ok", "_makepath_s", O(G2MakeS, _makepath_s)(obuf, MAX_PATH, "c", "d", "f", "e") == 0 && !strcmp(buf, obuf));
    P(G2WMake, _wmakepath)(wbuf, L"c", L"d", L"f", L"e");
    O(G2WMake, _wmakepath)(wobuf, L"c", L"d", L"f", L"e");
    check("ok", "_wmakepath", !wcscmp(wbuf, wobuf));
    OS_ERR(_makepath_s, EINVAL, 1, 0, O(G2MakeS, _makepath_s)(NULL, 9, "c", "d", "f", "e"));
    OS_ERR(_makepath_s.small, ERANGE, 1, 0, O(G2MakeS, _makepath_s)(obuf, 3, "c", "d", "f", "e"));
    OS_ERR(_makepath, EINVAL, 1, 0, O(G2Make, _makepath)(NULL, "c", "d", "f", "e"));
    OS_ERR(_wmakepath, EINVAL, 1, 0, O(G2WMake, _wmakepath)(NULL, L"c", L"d", L"f", L"e"));
    APP_ERR(_makepath_s, EINVAL, 1, P(G2MakeS, _makepath_s)(NULL, 9, "c", "d", "f", "e"));

    // Streams: one table (D888).
    fd = _wopen(wname, _O_RDONLY);
    O(IntOfInt, _set_fmode)(_O_BINARY);
    FILE *f = O(G2Wfdopen, _wfdopen)(fd, L"r");
    O(IntOfInt, _set_fmode)(saved_fmode);
    check("ok", "_wfdopen", f != NULL && _fileno(f) == fd);
    FILE *r = NULL;
    check("ok", "_wfreopen_s", O(G2WfreopenS, _wfreopen_s)(&r, wname, L"rb", f) == 0 && r == f);
    fclose(r);
    OS_ERR(_wfdopen, EBADF, 1, 0, O(G2Wfdopen, _wfdopen)(-1, L"r"));
    OS_ERR(_wfreopen_s, EINVAL, 1, 0, O(G2WfreopenS, _wfreopen_s)(NULL, wname, L"r", stdout));
    APP_ERR(_wfdopen, EBADF, 1, P(G2Wfdopen, _wfdopen)(-1, L"r"));
    FILE *t1 = NULL, *t2 = NULL;
    int made = P(G2TmpfileS, tmpfile_s)(&t1) == 0 && O(G2TmpfileS, tmpfile_s)(&t2) == 0 && t1 && t2;
    check("ok", "tmpfile_s", made);
    if (made) {
        check("shared", "_rmtmp", O(G2Rmtmp, _rmtmp)() == 2 && P(G2Rmtmp, _rmtmp)() == 0);
    }
    OS_ERR(tmpfile_s, EINVAL, 1, 0, O(G2TmpfileS, tmpfile_s)(NULL));

    // _wperror: the calling state's errno.
    char text[128];
    *app_errno() = EACCES;
    *os_errno() = ENOENT;
    perror_text(O(G2Wperror, _wperror), L"mw", text, sizeof text);
    check("os-errno", "_wperror", !strncmp(text, "mw: No such file or directory", 29));
    *app_errno() = EACCES;
    *os_errno() = ENOENT;
    perror_text(P(G2Wperror, _wperror), L"mw", text, sizeof text);
    check("app-errno", "_wperror", !strncmp(text, "mw: Permission denied", 21));

    // _wcreate_locale.
    _locale_t l = O(G2WCreate, _wcreate_locale)(LC_ALL, L"C");
    check("ok", "_wcreate_locale", l != NULL);
    O(G1Free, _free_locale)(l);
    seed();
    check("ok", "_wcreate_locale.bad", O(G2WCreate, _wcreate_locale)(LC_ALL, L"Klingon") == NULL &&
                                           O(G2WCreate, _wcreate_locale)(99, L"C") == NULL);
    check("os.errno", "_wcreate_locale", *os_errno() == OS_ERRNO && os_hits == 0 && app_hits == 0);
    _wunlink(wname);
}

typedef char *(*G3Strerror)(const char *);
typedef errno_t (*G3StrerrorS)(char *, size_t, const char *);
typedef wchar_t *(*G3Wcserror)(int);
typedef wchar_t *(*G3WcserrorP)(const wchar_t *);
typedef errno_t (*G3WcserrorS)(wchar_t *, size_t, int);
typedef int (*G3Coll)(const char *, const char *);
typedef int (*G3NColl)(const char *, const char *, size_t);
typedef int (*G3WNColl)(const wchar_t *, const wchar_t *, size_t);
typedef wchar_t *(*G3WMap)(wchar_t *);
typedef wchar_t *(*G3WSet)(wchar_t *, wchar_t);
typedef wchar_t *(*G3WNSet)(wchar_t *, wchar_t, size_t);
typedef errno_t (*G3SetS)(char *, size_t, int);
typedef errno_t (*G3NSetS)(char *, size_t, int, size_t);
typedef errno_t (*G3WSetS)(wchar_t *, size_t, wchar_t);
typedef errno_t (*G3WNSetS)(wchar_t *, size_t, wchar_t, size_t);
typedef errno_t (*G3CaseS)(char *, size_t);
typedef void (*G3Swab)(char *, char *, int);
typedef errno_t (*G3MemcpyS)(void *, size_t, const void *, size_t);
typedef errno_t (*G3WmemmoveS)(wchar_t *, size_t, const wchar_t *, size_t);
typedef int (*G3WIs)(wint_t);
typedef int (*G3IsWctype)(wint_t, wctype_t);
typedef const unsigned short *(*G3Pwctype)(void);
typedef errno_t (*G3LtoaS)(long, char *, size_t, int);
typedef errno_t (*G3UltoaS)(unsigned long, char *, size_t, int);
typedef wchar_t *(*G3Ltow)(long, wchar_t *, int);
typedef wchar_t *(*G3Ultow)(unsigned long, wchar_t *, int);
typedef wchar_t *(*G3I64tow)(long long, wchar_t *, int);
typedef wchar_t *(*G3Ui64tow)(unsigned long long, wchar_t *, int);
typedef errno_t (*G3I64towS)(long long, wchar_t *, size_t, int);
typedef long long (*G3Wtoll)(const wchar_t *);
typedef float (*G3Wcstof)(const wchar_t *, wchar_t **);
typedef int (*G3Ato)(void *, char *);
typedef char *(*G3Cvt)(double, int, int *, int *);
typedef errno_t (*G3CvtS)(char *, size_t, double, int, int *, int *);
typedef char *(*G3Gcvt)(double, int, char *);
typedef errno_t (*G3GcvtS)(char *, size_t, double, int);
typedef wint_t (*G3Btowc)(int);
typedef int (*G3Wctob)(wint_t);
typedef int (*G3Mblen)(const char *, size_t);
typedef errno_t (*G3MbsrtowcsS)(size_t *, wchar_t *, size_t, const char **, size_t, mbstate_t *);
typedef errno_t (*G3WcsrtombsS)(size_t *, char *, size_t, const wchar_t **, size_t, mbstate_t *);
typedef errno_t (*G3WcrtombS)(size_t *, char *, size_t, wchar_t, mbstate_t *);
typedef errno_t (*G3WctombS)(int *, char *, size_t, wchar_t);
typedef wchar_t *(*G3Wsetlocale)(int, const wchar_t *);
typedef unsigned (*G3Cp)(void);
typedef void *(*G3Lfind)(const void *, const void *, unsigned *, unsigned, int(__cdecl *)(const void *, const void *));
typedef void *(*G3LfindS)(const void *, const void *, unsigned *, size_t, int(__cdecl *)(void *, const void *, const void *),
                          void *);
typedef void *(*G3BsearchS)(const void *, const void *, size_t, size_t, int(__cdecl *)(void *, const void *, const void *),
                            void *);
typedef errno_t (*G3GetPgm)(char **);
typedef errno_t (*G3GetWPgm)(wchar_t **);
typedef char **(*G3PPgm)(void);
typedef wchar_t **(*G3PWPgm)(void);
typedef void (*G3Sleep)(unsigned long);
typedef void (*G3Errmode)(int);
typedef struct {
    const char *what;
    char do_free;
} G3ExcData;
typedef void (*G3ExcCopy)(const G3ExcData *, G3ExcData *);
typedef void (*G3ExcDestroy)(G3ExcData *);
typedef size_t (*G3Rw)(void *, size_t, size_t, FILE *);
typedef size_t (*G3RwS)(void *, size_t, size_t, size_t, FILE *);
typedef int (*G3File)(FILE *);
typedef int (*G3PutC)(int, FILE *);
typedef wint_t (*G3PutWc)(wchar_t, FILE *);
typedef wint_t (*G3GetWc)(FILE *);
typedef wint_t (*G3UngetWc)(wint_t, FILE *);
typedef int (*G3Seek)(FILE *, long, int);
typedef int (*G3Seeki64)(FILE *, long long, int);
typedef long (*G3Tell)(FILE *);
typedef long long (*G3Telli64)(FILE *);
typedef int (*G3IntVoid)(void);
typedef wint_t (*G3WintVoid)(void);
typedef wint_t (*G3PutWchar)(wchar_t);
typedef int (*G3Putws)(const wchar_t *);
typedef char *(*G3Gets)(char *);
typedef char *(*G3GetsS)(char *, size_t);
typedef wchar_t *(*G3Getws)(wchar_t *);
typedef wchar_t *(*G3GetwsS)(wchar_t *, size_t);

static int __cdecl g3_cmp(const void *a, const void *b) {
    return *(const int *)a - *(const int *)b;
}

static int __cdecl g3_cmp_ctx(void *ctx, const void *a, const void *b) {
    (void)ctx;
    return *(const int *)a - *(const int *)b;
}

// D894: slice 3 group 3. The K1 aliases (the startup data D888 shares, the
// wide ctype calls that read no locale, _sleep, _seterrormode and the
// exception-data pair); _strerror, _wcserror, __wcserror, _ecvt and _fcvt
// in the OS state's own buffers and errno; _wsetlocale,
// ___lc_collate_cp_func, _wcslwr, btowc, wctob, wctomb_s, wcrtomb_s and
// the restartable _s conversions in the OS locale (.1252 against the
// application's "C"); the stdin readers on the one stdin (fd 0 pointed at a
// file and put back); the rest report in the OS state. The mbrtoc16 and
// mbrtoc32 twins and __std_type_info_name are D897's (r3_twins).
static void slice3_group3(void) {
    // K1: the alias returns what the plain function returns.
    SAME("k1", __p__pgmptr, *P(G3PPgm, __p__pgmptr)(), *O(G3PPgm, __p__pgmptr)());
    SAME("k1", __p__wpgmptr, P(G3PWPgm, __p__wpgmptr)(), O(G3PWPgm, __p__wpgmptr)());
    SAME("k1", __p__wcmdln, P(G3PWPgm, __p__wcmdln)(), O(G3PWPgm, __p__wcmdln)());
    check("k1", "__p__wcmdln.text", !wcscmp(*O(G3PWPgm, __p__wcmdln)(), GetCommandLineW()));
    SAME("k1", __pwctype_func, P(G3Pwctype, __pwctype_func)(), O(G3Pwctype, __pwctype_func)());
    SAME("k1", iswascii, P(G3WIs, iswascii)(0x80), O(G3WIs, iswascii)(0x80));
    SAME("k1", iswascii.a, P(G3WIs, iswascii)(L'a') != 0, O(G3WIs, iswascii)(L'a') != 0);
    SAME("k1", iswblank, P(G3WIs, iswblank)(L'\t') != 0, O(G3WIs, iswblank)(L'\t') != 0);
    SAME("k1", is_wctype, P(G3IsWctype, is_wctype)(L'A', _UPPER), O(G3IsWctype, is_wctype)(L'A', _UPPER));
    O(G3Sleep, _sleep)(1);
    check("k1", "_sleep", 1);
    UINT mode = SetErrorMode(0);
    O(G3Errmode, _seterrormode)(SEM_NOOPENFILEERRORBOX);
    check("k1", "_seterrormode", (GetErrorMode() & SEM_NOOPENFILEERRORBOX) != 0);
    SetErrorMode(mode);
    G3ExcData from = {"g3 what", 1}, to = {NULL, 0};
    O(G3ExcCopy, __std_exception_copy)(&from, &to);
    check("k1", "__std_exception_copy", to.what && to.what != from.what && !strcmp(to.what, "g3 what") && to.do_free);
    P(G3ExcDestroy, __std_exception_destroy)(&to);
    O(G3ExcDestroy, __std_exception_destroy)(&to);
    check("k1", "__std_exception_destroy", to.what == NULL && to.do_free == 0);

    // The program path: the one copy (D888), errors in the OS state.
    char *pp = NULL;
    wchar_t *wp = NULL;
    check("shared", "_get_pgmptr", O(G3GetPgm, _get_pgmptr)(&pp) == 0 && pp == *P(G3PPgm, __p__pgmptr)());
    check("shared", "_get_wpgmptr", O(G3GetWPgm, _get_wpgmptr)(&wp) == 0 && wp && wp == *P(G3PWPgm, __p__wpgmptr)());
    OS_ERR(_get_pgmptr, EINVAL, 1, 0, O(G3GetPgm, _get_pgmptr)(NULL));
    OS_ERR(_get_wpgmptr, EINVAL, 1, 0, O(G3GetWPgm, _get_wpgmptr)(NULL));
    APP_ERR(_get_pgmptr, EINVAL, 1, P(G3GetPgm, _get_pgmptr)(NULL));

    // The error texts: each state's errno, each state's buffer.
    *app_errno() = EACCES;
    *os_errno() = ENOENT;
    char *ps = P(G3Strerror, _strerror)("g3"), *os = O(G3Strerror, _strerror)("g3");
    check("os-errno", "_strerror", !strcmp(os, "g3: No such file or directory\n") && !strcmp(ps, "g3: Permission denied\n"));
    check("os-state", "_strerror.buffer", ps != os);
    char eb[128];
    // Native run C14: without a newline.
    check("os-errno", "_strerror_s", O(G3StrerrorS, _strerror_s)(eb, sizeof eb, NULL) == 0 &&
                                         !strcmp(eb, "No such file or directory"));
    wchar_t *pw = P(G3WcserrorP, __wcserror)(L"g3"), *ow = O(G3WcserrorP, __wcserror)(L"g3");
    check("os-errno", "__wcserror", !wcscmp(ow, L"g3: No such file or directory\n") && !wcscmp(pw, L"g3: Permission denied\n"));
    check("os-state", "__wcserror.buffer", pw != ow);
    pw = P(G3Wcserror, _wcserror)(EBADF);
    ow = O(G3Wcserror, _wcserror)(ENOENT);
    check("os-state", "_wcserror.buffer", pw != ow && !wcscmp(pw, L"Bad file descriptor") &&
                                              !wcscmp(ow, L"No such file or directory"));
    wchar_t web[64];
    check("ok", "_wcserror_s", O(G3WcserrorS, _wcserror_s)(web, 64, EBADF) == 0 && !wcscmp(web, L"Bad file descriptor"));
    OS_ERR(_strerror_s, EINVAL, 1, 0, O(G3StrerrorS, _strerror_s)(NULL, 10, NULL));
    OS_ERR(_wcserror_s, EINVAL, 1, 0, O(G3WcserrorS, _wcserror_s)(web, 0, 1));
    APP_ERR(_wcserror_s, EINVAL, 1, P(G3WcserrorS, _wcserror_s)(NULL, 64, 1));

    // Strings: each twin's result the plain function's, errors in the OS
    // state.
    SAME("ok", _stricoll, P(G3Coll, _stricoll)("abc", "ABD") < 0, O(G3Coll, _stricoll)("abc", "ABD") < 0);
    SAME("ok", _strncoll, P(G3NColl, _strncoll)("abx", "aby", 2), O(G3NColl, _strncoll)("abx", "aby", 2));
    SAME("ok", _strnicoll, P(G3NColl, _strnicoll)("ABx", "aby", 3) < 0, O(G3NColl, _strnicoll)("ABx", "aby", 3) < 0);
    SAME("ok", _wcsncoll, P(G3WNColl, _wcsncoll)(L"ab", L"ac", 2) < 0, O(G3WNColl, _wcsncoll)(L"ab", L"ac", 2) < 0);
    SAME("ok", _wcsnicoll, P(G3WNColl, _wcsnicoll)(L"AB", L"ab", 2), O(G3WNColl, _wcsnicoll)(L"AB", L"ab", 2));
    OS_ERR(_stricoll, EINVAL, 1, 0, O(G3Coll, _stricoll)(NULL, "a"));
    OS_ERR(_strncoll, EINVAL, 1, 0, O(G3NColl, _strncoll)("a", NULL, 1));
    OS_ERR(_strnicoll, EINVAL, 1, 0, O(G3NColl, _strnicoll)(NULL, "a", 1));
    OS_ERR(_wcsncoll, EINVAL, 1, 0, O(G3WNColl, _wcsncoll)(NULL, L"a", 1));
    OS_ERR(_wcsnicoll, EINVAL, 1, 0, O(G3WNColl, _wcsnicoll)(L"a", NULL, 1));
    APP_ERR(_strncoll, EINVAL, 1, P(G3NColl, _strncoll)("a", NULL, 1));
    wchar_t w1[8] = L"abcd", w2[8] = L"abcd";
    check("ok", "_wcsset", O(G3WSet, _wcsset)(w1, L'x') == w1 && !wcscmp(w1, L"xxxx"));
    check("ok", "_wcsnset", O(G3WNSet, _wcsnset)(w2, L'y', 2) == w2 && !wcscmp(w2, L"yycd"));
    char s1[8] = "abcd";
    check("ok", "_strset_s", O(G3SetS, _strset_s)(s1, sizeof s1, 'q') == 0 && !strcmp(s1, "qqqq"));
    check("ok", "_strnset_s", O(G3NSetS, _strnset_s)(s1, sizeof s1, 'r', 1) == 0 && !strcmp(s1, "rqqq"));
    check("ok", "_wcsset_s", O(G3WSetS, _wcsset_s)(w1, 8, L'z') == 0 && !wcscmp(w1, L"zzzz"));
    check("ok", "_wcsnset_s", O(G3WNSetS, _wcsnset_s)(w1, 8, L'k', 3) == 0 && !wcscmp(w1, L"kkkz"));
    strcpy(s1, "MiX");
    check("ok", "_strlwr_s", O(G3CaseS, _strlwr_s)(s1, sizeof s1) == 0 && !strcmp(s1, "mix"));
    check("ok", "_strupr_s", O(G3CaseS, _strupr_s)(s1, sizeof s1) == 0 && !strcmp(s1, "MIX"));
    char sw[4] = "..";
    O(G3Swab, _swab)("ab", sw, 2);
    check("ok", "_swab", !strcmp(sw, "ba"));
    char m[4] = "";
    check("ok", "memcpy_s", O(G3MemcpyS, memcpy_s)(m, sizeof m, "xyz", 4) == 0 && !strcmp(m, "xyz"));
    check("ok", "wmemmove_s", O(G3WmemmoveS, wmemmove_s)(w1 + 1, 7, w1, 2) == 0 && !wcscmp(w1, L"kkkz"));
    OS_ERR(_wcsset, EINVAL, 1, 0, O(G3WSet, _wcsset)(NULL, L'x'));
    OS_ERR(_wcsnset, EINVAL, 1, 0, O(G3WNSet, _wcsnset)(NULL, L'x', 1));
    OS_ERR(_strset_s, EINVAL, 1, 0, O(G3SetS, _strset_s)(NULL, 4, 'x'));
    OS_ERR(_strnset_s, EINVAL, 1, 0, O(G3NSetS, _strnset_s)(NULL, 4, 'x', 1));
    OS_ERR(_wcsset_s, EINVAL, 1, 0, O(G3WSetS, _wcsset_s)(NULL, 4, L'x'));
    OS_ERR(_wcsnset_s, EINVAL, 1, 0, O(G3WNSetS, _wcsnset_s)(w1, 0, L'x', 1));
    OS_ERR(_strlwr_s, EINVAL, 1, 0, O(G3CaseS, _strlwr_s)(NULL, 4));
    OS_ERR(_strupr_s, EINVAL, 1, 0, O(G3CaseS, _strupr_s)(s1, 0));
    OS_ERR(_wcslwr, EINVAL, 1, 0, O(G3WMap, _wcslwr)(NULL));
    OS_ERR(_swab, EINVAL, 1, 0, O(G3Swab, _swab)(NULL, sw, 2));
    OS_ERR(memcpy_s, ERANGE, 1, 0, O(G3MemcpyS, memcpy_s)(m, 2, "xyz", 4));
    OS_ERR(memcpy_s.null, EINVAL, 1, 0, O(G3MemcpyS, memcpy_s)(NULL, 2, "xyz", 1));
    OS_ERR(wmemmove_s, ERANGE, 1, 0, O(G3WmemmoveS, wmemmove_s)(w1, 1, L"ab", 2));
    APP_ERR(_strset_s, EINVAL, 1, P(G3SetS, _strset_s)(NULL, 4, 'x'));

    // Integer and floating text.
    char t1[32], t2[32];
    wchar_t u1[80], u2[80];
    check("ok", "_ltoa_s", O(G3LtoaS, _ltoa_s)(-12, t1, sizeof t1, 10) == 0 && P(G3LtoaS, _ltoa_s)(-12, t2, sizeof t2, 10) == 0 &&
                               !strcmp(t1, t2) && !strcmp(t1, "-12"));
    check("ok", "_ultoa_s", O(G3UltoaS, _ultoa_s)(255, t1, sizeof t1, 16) == 0 && !strcmp(t1, "ff"));
    check("ok", "_ltow", !wcscmp(O(G3Ltow, _ltow)(-7, u1, 10), P(G3Ltow, _ltow)(-7, u2, 10)));
    check("ok", "_ultow", !wcscmp(O(G3Ultow, _ultow)(5, u1, 2), L"101"));
    check("ok", "_i64tow", !wcscmp(O(G3I64tow, _i64tow)(-1234567890123LL, u1, 10), L"-1234567890123"));
    check("ok", "_ui64tow", !wcscmp(O(G3Ui64tow, _ui64tow)(~0ULL, u1, 16), L"ffffffffffffffff"));
    check("ok", "_i64tow_s", O(G3I64towS, _i64tow_s)(-5, u1, 80, 10) == 0 && !wcscmp(u1, L"-5"));
    SAME("ok", _wtoll, P(G3Wtoll, _wtoll)(L" -42"), O(G3Wtoll, _wtoll)(L" -42"));
    SAME("ok", wcstof, P(G3Wcstof, wcstof)(L"1.5", NULL), O(G3Wcstof, wcstof)(L"1.5", NULL));
    _CRT_DOUBLE cd;
    _CRT_FLOAT cf;
    _LDOUBLE cl;
    check("ok", "_atodbl", O(G3Ato, _atodbl)(&cd, "3.25") == 0 && cd.x == 3.25);
    check("ok", "_atoflt", O(G3Ato, _atoflt)(&cf, "0.5") == 0 && cf.f == 0.5f);
    check("ok", "_atoldbl", O(G3Ato, _atoldbl)(&cl, "1") == 0 && ((unsigned char *)&cl)[7] == 0x80);
    OS_ERR(_ltoa_s, EINVAL, 1, 0, O(G3LtoaS, _ltoa_s)(1, NULL, 4, 10));
    OS_ERR(_ultoa_s, EINVAL, 1, 0, O(G3UltoaS, _ultoa_s)(1, t1, sizeof t1, 1));
    OS_ERR(_ltow, EINVAL, 1, 0, O(G3Ltow, _ltow)(1, u1, 1));
    // No radix is too large (native run C13).
    check("ok", "_ultow.radix-37", !wcscmp(O(G3Ultow, _ultow)(36, u1, 37), L"{"));
    OS_ERR(_i64tow, EINVAL, 1, 0, O(G3I64tow, _i64tow)(1, NULL, 10));
    OS_ERR(_ui64tow, EINVAL, 1, 0, O(G3Ui64tow, _ui64tow)(1, u1, 0));
    OS_ERR(_i64tow_s, EINVAL, 1, 0, O(G3I64towS, _i64tow_s)(1, NULL, 4, 10));
    OS_ERR(_wtoll, EINVAL, 1, 0, O(G3Wtoll, _wtoll)(NULL));
    OS_ERR(_wtoll.range, ERANGE, 0, 0, O(G3Wtoll, _wtoll)(L"99999999999999999999"));
    OS_ERR(wcstof, EINVAL, 1, 0, O(G3Wcstof, wcstof)(NULL, NULL));
    OS_ERR(wcstof.range, ERANGE, 0, 0, O(G3Wcstof, wcstof)(L"1e40", NULL));
    OS_ERR(_atodbl, EINVAL, 1, 0, O(G3Ato, _atodbl)(NULL, "1"));
    OS_ERR(_atoflt, EINVAL, 1, 0, O(G3Ato, _atoflt)(&cf, NULL));
    OS_ERR(_atoldbl, EINVAL, 1, 0, O(G3Ato, _atoldbl)(NULL, "1"));
    // The range is the return value, not errno (D894, inferred).
    seed();
    check("ok", "_atoflt.range", O(G3Ato, _atoflt)(&cf, "1e5000") == 3 && *os_errno() == OS_ERRNO && os_hits == 0);
    APP_ERR(wcstof, EINVAL, 1, P(G3Wcstof, wcstof)(NULL, NULL));

    // _ecvt and _fcvt: each state's own buffer.
    int dec = 0, sign = 0;
    char *pe = P(G3Cvt, _ecvt)(1.5, 3, &dec, &sign), *oe = O(G3Cvt, _ecvt)(2.5, 3, &dec, &sign);
    check("os-state", "_ecvt.buffer", pe != oe && !strcmp(pe, "150") && !strcmp(oe, "250") && dec == 1);
    pe = P(G3Cvt, _fcvt)(1.25, 1, &dec, &sign);
    oe = O(G3Cvt, _fcvt)(3.5, 2, &dec, &sign);
    check("os-state", "_fcvt.buffer", pe != oe && !strcmp(pe, "13") && !strcmp(oe, "350"));
    check("ok", "_ecvt_s", O(G3CvtS, _ecvt_s)(t1, sizeof t1, 1.2, 5, &dec, &sign) == 0 && !strcmp(t1, "12000") && dec == 1);
    check("ok", "_fcvt_s", O(G3CvtS, _fcvt_s)(t1, sizeof t1, 1.25, 1, &dec, &sign) == 0 && !strcmp(t1, "13"));
    check("ok", "_gcvt", O(G3Gcvt, _gcvt)(-12.5, 4, t1) == t1 && !strcmp(t1, P(G3Gcvt, _gcvt)(-12.5, 4, t2)));
    check("ok", "_gcvt_s", O(G3GcvtS, _gcvt_s)(t1, sizeof t1, 1.2, 5) == 0 && !strcmp(t1, "1.2"));
    OS_ERR(_ecvt, EINVAL, 1, 0, O(G3Cvt, _ecvt)(1.0, 3, NULL, &sign));
    OS_ERR(_fcvt, EINVAL, 1, 0, O(G3Cvt, _fcvt)(1.0, 3, &dec, NULL));
    OS_ERR(_ecvt_s, EINVAL, 1, 0, O(G3CvtS, _ecvt_s)(NULL, 8, 1.0, 3, &dec, &sign));
    OS_ERR(_fcvt_s, EINVAL, 1, 0, O(G3CvtS, _fcvt_s)(t1, 0, 1.0, 3, &dec, &sign));
    OS_ERR(_gcvt, EINVAL, 1, 0, O(G3Gcvt, _gcvt)(1.0, 3, NULL));
    OS_ERR(_gcvt_s, EINVAL, 1, 0, O(G3GcvtS, _gcvt_s)(NULL, 8, 1.0, 3));
    APP_ERR(_ecvt, EINVAL, 1, P(G3Cvt, _ecvt)(1.0, 3, NULL, &sign));

    // Searches.
    int arr[8] = {4, 1, 3, 2};
    unsigned num = 4;
    int key = 3;
    SAME("ok", _lfind, P(G3Lfind, _lfind)(&key, arr, &num, sizeof(int), g3_cmp), O(G3Lfind, _lfind)(&key, arr, &num, sizeof(int), g3_cmp));
    SAME("ok", _lfind_s, (void *)&arr[2], O(G3LfindS, _lfind_s)(&key, arr, &num, sizeof(int), g3_cmp_ctx, NULL));
    key = 9;
    check("ok", "_lsearch", O(G3Lfind, _lsearch)(&key, arr, &num, sizeof(int), g3_cmp) == &arr[4] && num == 5);
    key = 8;
    check("ok", "_lsearch_s", O(G3LfindS, _lsearch_s)(&key, arr, &num, sizeof(int), g3_cmp_ctx, NULL) == &arr[5] && num == 6);
    int sorted[4] = {1, 3, 5, 7};
    key = 5;
    check("ok", "bsearch_s", O(G3BsearchS, bsearch_s)(&key, sorted, 4, sizeof(int), g3_cmp_ctx, NULL) == &sorted[2]);
    OS_ERR(_lfind, EINVAL, 1, 0, O(G3Lfind, _lfind)(NULL, arr, &num, sizeof(int), g3_cmp));
    OS_ERR(_lfind_s, EINVAL, 1, 0, O(G3LfindS, _lfind_s)(&key, arr, NULL, sizeof(int), g3_cmp_ctx, NULL));
    OS_ERR(_lsearch, EINVAL, 1, 0, O(G3Lfind, _lsearch)(&key, arr, &num, 0, g3_cmp));
    OS_ERR(_lsearch_s, EINVAL, 1, 0, O(G3LfindS, _lsearch_s)(&key, arr, &num, sizeof(int), NULL, NULL));
    OS_ERR(bsearch_s, EINVAL, 1, 0, O(G3BsearchS, bsearch_s)(NULL, sorted, 4, sizeof(int), g3_cmp_ctx, NULL));
    APP_ERR(_lfind, EINVAL, 1, P(G3Lfind, _lfind)(NULL, arr, &num, sizeof(int), g3_cmp));

    // The OS locale (.1252) against the application's "C" (D889).
    G1Setlocale osl = O(G1Setlocale, setlocale);
    check("os-locale", "g3.1252", osl(LC_ALL, ".1252") != NULL);
    G3Wsetlocale pws = P(G3Wsetlocale, _wsetlocale), ows = O(G3Wsetlocale, _wsetlocale);
    wchar_t *pl = pws(LC_ALL, NULL), *ol = ows(LC_ALL, NULL);
    check("os-locale", "_wsetlocale", pl != ol && !wcscmp(pl, L"C") && !wcscmp(ol, L"English_United States.1252"));
    check("os-locale", "___lc_collate_cp_func", O(G3Cp, ___lc_collate_cp_func)() == 1252 && P(G3Cp, ___lc_collate_cp_func)() == 0);
    check("os-locale", "btowc", O(G3Btowc, btowc)(0x80) == 0x20AC && P(G3Btowc, btowc)(0x80) == 0x80);
    check("os-locale", "wctob", O(G3Wctob, wctob)(0x20AC) == -0x80 && // a signed char, C15
                                        P(G3Wctob, wctob)(0x20AC) == EOF);
    check("os-locale", "mblen", O(G3Mblen, mblen)("\x80", 1) == 1 && P(G3Mblen, mblen)("\x80", 1) == 1);
    wcscpy(u1, L"A\xc4");
    wcscpy(u2, L"A\xc4");
    check("os-locale", "_wcslwr", !wcscmp(O(G3WMap, _wcslwr)(u1), L"a\xe4") && !wcscmp(P(G3WMap, _wcslwr)(u2), L"a\xc4"));
    char mb[8] = "";
    int ir = 0;
    size_t n = 0;
    check("os-locale", "wctomb_s", O(G3WctombS, wctomb_s)(&ir, mb, sizeof mb, 0x20AC) == 0 && ir == 1 && (unsigned char)mb[0] == 0x80);
    check("os-locale", "wcrtomb_s", O(G3WcrtombS, wcrtomb_s)(&n, mb, sizeof mb, 0x20AC, NULL) == 0 && n == 1 &&
                                        (unsigned char)mb[0] == 0x80);
    const wchar_t *wsrc = L"\x20ac";
    check("os-locale", "wcsrtombs_s", O(G3WcsrtombsS, wcsrtombs_s)(&n, mb, sizeof mb, &wsrc, _TRUNCATE, NULL) == 0 && n == 2 &&
                                          (unsigned char)mb[0] == 0x80);
    const char *msrc = "\x80";
    check("os-locale", "mbsrtowcs_s", O(G3MbsrtowcsS, mbsrtowcs_s)(&n, u1, 8, &msrc, _TRUNCATE, NULL) == 0 && n == 2 &&
                                          u1[0] == 0x20AC);
    msrc = "\x80";
    check("os-locale", "mbsrtowcs_s.plain", P(G3MbsrtowcsS, mbsrtowcs_s)(&n, u1, 8, &msrc, _TRUNCATE, NULL) == 0 && u1[0] == 0x80);
    OS_ERR(wctomb_s.eilseq, EILSEQ, 0, 0, O(G3WctombS, wctomb_s)(&ir, mb, sizeof mb, 0x3042));
    OS_ERR(wcrtomb_s.eilseq, EILSEQ, 0, 0, O(G3WcrtombS, wcrtomb_s)(&n, mb, sizeof mb, 0x3042, NULL));
    APP_ERR(wctomb_s.eilseq, EILSEQ, 0, P(G3WctombS, wctomb_s)(&ir, mb, sizeof mb, 0x20AC));
    // Native run C10: a NULL buffer with a size is no error. C16: in a code page a
    // buffer without a size is none either, and nothing is written.
    OS_ERR(wctomb_s.null, OS_ERRNO, 0, 0, O(G3WctombS, wctomb_s)(&ir, NULL, 4, L'a'));
    OS_ERR(wctomb_s, OS_ERRNO, 0, 0, O(G3WctombS, wctomb_s)(&ir, mb, 0, L'a'));
    OS_ERR(wcsrtombs_s, EINVAL, 1, 0, O(G3WcsrtombsS, wcsrtombs_s)(&n, mb, sizeof mb, NULL, 1, NULL));
    OS_ERR(mbsrtowcs_s, EINVAL, 1, 0, O(G3MbsrtowcsS, mbsrtowcs_s)(&n, u1, 8, NULL, 1, NULL));
    OS_ERR(_wsetlocale, EINVAL, 1, 0, ows(9, NULL));
    check("os-locale", "_wsetlocale.c", !wcscmp(ows(LC_ALL, L"C"), L"C") && O(G3Cp, ___lc_collate_cp_func)() == 0);

    // Streams: the _nolock forms, fread_s and the words on a file.
    char name[MAX_PATH];
    snprintf(name, sizeof name, "%smw_os3c.bin", tmpa);
    FILE *f = fopen(name, "w+b");
    check("ok", "g3.fopen", f != NULL);
    if (f) {
        check("ok", "_fwrite_nolock", O(G3Rw, _fwrite_nolock)("abcd", 1, 4, f) == 4 && P(G3Rw, _fwrite_nolock)("ef", 1, 2, f) == 2);
        check("ok", "_putc_nolock", O(G3PutC, _putc_nolock)('g', f) == 'g');
        check("ok", "_fputwc_nolock", O(G3PutWc, _fputwc_nolock)(L'h', f) == L'h');
        check("ok", "_putwc_nolock", O(G3PutWc, _putwc_nolock)(L'i', f) == L'i');
        check("ok", "_fflush_nolock", O(G3File, _fflush_nolock)(f) == 0);
        SAME("ok", _ftell_nolock, P(G3Tell, _ftell_nolock)(f), O(G3Tell, _ftell_nolock)(f));
        SAME("ok", _ftelli64_nolock, (long long)11, O(G3Telli64, _ftelli64_nolock)(f));
        check("ok", "_fseek_nolock", O(G3Seek, _fseek_nolock)(f, 1, SEEK_SET) == 0 && O(G3File, _getc_nolock)(f) == 'b');
        check("ok", "_ungetc_nolock", O(G3PutC, _ungetc_nolock)('Z', f) == 'Z' && P(G3File, _getc_nolock)(f) == 'Z');
        char rb[8] = "";
        check("ok", "_fread_nolock", O(G3Rw, _fread_nolock)(rb, 1, 2, f) == 2 && !memcmp(rb, "cd", 2));
        check("ok", "_fseeki64_nolock", O(G3Seeki64, _fseeki64_nolock)(f, 7, SEEK_SET) == 0 && O(G3GetWc, _fgetwc_nolock)(f) == L'h');
        check("ok", "_getwc_nolock", O(G3GetWc, _getwc_nolock)(f) == L'i');
        check("ok", "_ungetwc_nolock", O(G3UngetWc, _ungetwc_nolock)(L'q', f) == L'q' && O(G3GetWc, _fgetwc_nolock)(f) == L'q');
        rewind(f);
        check("ok", "fread_s", O(G3RwS, fread_s)(rb, sizeof rb, 1, 2, f) == 2 && !memcmp(rb, "ab", 2));
        check("ok", "_fread_nolock_s", O(G3RwS, _fread_nolock_s)(rb, sizeof rb, 2, 1, f) == 1 && !memcmp(rb, "cd", 2));
        fseek(f, 0, SEEK_END);
        check("ok", "_putw", O(G3PutC, _putw)(0x01020304, f) == 0x01020304);
        fseek(f, -4, SEEK_END);
        check("ok", "_getw", O(G3File, _getw)(f) == 0x01020304 && P(G3File, _getw)(f) == EOF && feof(f));
        OS_ERR(fread_s, EINVAL, 1, 0, O(G3RwS, fread_s)(NULL, 4, 1, 2, f));
        // At the end there is nothing that would not fit.
        OS_ERR(fread_s.end, OS_ERRNO, 0, OS_DOS, O(G3RwS, fread_s)(rb, 2, 1, 4, f));
        fseek(f, 0, SEEK_SET);
        OS_ERR(fread_s.range, ERANGE, 1, OS_DOS, O(G3RwS, fread_s)(rb, 2, 1, 4, f));
        OS_ERR(_fread_nolock_s, EINVAL, 1, 0, O(G3RwS, _fread_nolock_s)(NULL, 4, 1, 2, f));
        OS_ERR(_fread_nolock, EINVAL, 1, 0, O(G3Rw, _fread_nolock)(NULL, 1, 2, f));
        OS_ERR(_fwrite_nolock, EINVAL, 1, 0, O(G3Rw, _fwrite_nolock)(NULL, 1, 2, f));
        OS_ERR(_fseek_nolock, EINVAL, 0, ERROR_INVALID_PARAMETER, O(G3Seek, _fseek_nolock)(f, 0, 7));
        OS_ERR(_fseeki64_nolock, EINVAL, 0, ERROR_INVALID_PARAMETER, O(G3Seeki64, _fseeki64_nolock)(f, 0, 7));
        APP_ERR(_fseek_nolock, EINVAL, 0, P(G3Seek, _fseek_nolock)(f, 0, 7));
        check("shared", "_fclose_nolock", O(G3File, _fclose_nolock)(f) == 0);
        remove(name);
    }
    OS_ERR(_fclose_nolock, EINVAL, 1, 0, O(G3File, _fclose_nolock)(NULL));
    OS_ERR(_getw, EINVAL, 1, 0, O(G3File, _getw)(NULL));
    OS_ERR(_putw, EINVAL, 1, 0, O(G3PutC, _putw)(1, NULL));
    OS_ERR(_ftell_nolock, EINVAL, 1, 0, O(G3Tell, _ftell_nolock)(NULL));
    OS_ERR(_ftelli64_nolock, EINVAL, 1, 0, O(G3Telli64, _ftelli64_nolock)(NULL));
    OS_ERR(_getc_nolock, EINVAL, 1, 0, O(G3File, _getc_nolock)(NULL));
    OS_ERR(_fgetwc_nolock, EINVAL, 1, 0, O(G3GetWc, _fgetwc_nolock)(NULL));
    OS_ERR(_fputwc_nolock, EINVAL, 1, 0, O(G3PutWc, _fputwc_nolock)(L'x', NULL));
    OS_ERR(_ungetc_nolock, EINVAL, 1, 0, O(G3PutC, _ungetc_nolock)('x', NULL));
    OS_ERR(_ungetwc_nolock, EINVAL, 1, 0, O(G3UngetWc, _ungetwc_nolock)(L'x', NULL));

    // stdout: the one stream (D888); this program's own output line.
    fflush(stdout);
    check("shared", "_fputchar", O(IntOfInt, _fputchar)('#') == '#');
    check("shared", "_fputwchar", O(G3PutWchar, _fputwchar)(L' ') == L' ');
    check("shared", "_putws", O(G3Putws, _putws)(L"m11_os_twins: _o__fputchar, _o__fputwchar and _o__putws on stdout") == 0);
    check("shared", "putwchar", O(G3PutWchar, putwchar)(L'\n') == L'\n');
    OS_ERR(_putws, EINVAL, 1, 0, O(G3Putws, _putws)(NULL));
    // In "C" U+20AC has no byte: EILSEQ in the OS state (D890's wide streams).
    osl(LC_ALL, "C");
    OS_ERR(putwchar.eilseq, EILSEQ, 0, 0, O(G3PutWchar, putwchar)(0x20AC));
    APP_ERR(_putws, EINVAL, 1, P(G3Putws, _putws)(NULL));

    // stdin: fd 0 pointed at a file, then put back; the twins read the one
    // stdin (D888), getwchar in the OS state's code page.
    char in[MAX_PATH];
    snprintf(in, sizeof in, "%smw_os3c_in.txt", tmpa);
    FILE *w = fopen(in, "wb");
    if (w) {
        fputs("one\ntwo\nthree\nfour\nAB\x80" "C\nlong line here\n", w);
        fclose(w);
    }
    int saved = _dup(0);
    int fd = _open(in, _O_RDONLY | _O_TEXT);
    _dup2(fd, 0);
    _close(fd);
    clearerr(stdin);
    char line[64];
    wchar_t wl[64];
    check("shared", "gets", O(G3Gets, gets)(line) == line && !strcmp(line, "one"));
    check("shared", "gets_s", O(G3GetsS, gets_s)(line, sizeof line) == line && !strcmp(line, "two"));
    check("shared", "_getws", O(G3Getws, _getws)(wl) == wl && !wcscmp(wl, L"three"));
    check("shared", "_getws_s", O(G3GetwsS, _getws_s)(wl, 64) == wl && !wcscmp(wl, L"four"));
    check("shared", "_fgetchar", O(G3IntVoid, _fgetchar)() == 'A' && P(G3IntVoid, _fgetchar)() == 'B');
    osl(LC_ALL, ".1252");
    check("os-wide", "getwchar", O(G3WintVoid, getwchar)() == 0x20AC);
    osl(LC_ALL, "C");
    check("shared", "_fgetwchar", O(G3WintVoid, _fgetwchar)() == L'C' && P(G3WintVoid, getwchar)() == L'\n');
    OS_ERR(gets_s.small, ERANGE, 1, 0, O(G3GetsS, gets_s)(line, 4));
    OS_ERR(gets, EINVAL, 1, 0, O(G3Gets, gets)(NULL));
    OS_ERR(gets_s, EINVAL, 1, OS_DOS, O(G3GetsS, gets_s)(NULL, 4));
    OS_ERR(_getws, EINVAL, 1, 0, O(G3Getws, _getws)(NULL));
    OS_ERR(_getws_s, EINVAL, 1, OS_DOS, O(G3GetwsS, _getws_s)(wl, 0));
    APP_ERR(gets_s, EINVAL, 1, P(G3GetsS, gets_s)(NULL, 4));
    check("shared", "gets.end", O(G3Gets, gets)(line) == NULL && feof(stdin));
    if (saved >= 0) {
        _dup2(saved, 0);
        _close(saved);
    } else {
        _close(0);
    }
    clearerr(stdin);
    remove(in);
}

typedef _locale_t (*G4Create)(int, const char *);
typedef void (*G4Free)(_locale_t);
typedef int (*G4AtoiL)(const char *, _locale_t);
typedef long long (*G4AtollL)(const char *, _locale_t);
typedef int (*G4WtoiL)(const wchar_t *, _locale_t);
typedef long long (*G4WtollL)(const wchar_t *, _locale_t);
typedef double (*G4AtofL)(const char *, _locale_t);
typedef double (*G4WtofL)(const wchar_t *, _locale_t);
typedef double (*G4WcstodL)(const wchar_t *, wchar_t **, _locale_t);
typedef float (*G4WcstofL)(const wchar_t *, wchar_t **, _locale_t);
typedef int (*G4AtoL)(void *, const char *, _locale_t);
typedef unsigned long (*G4StrtoulL)(const char *, char **, int, _locale_t);
typedef long long (*G4StrtollL)(const char *, char **, int, _locale_t);
typedef unsigned long long (*G4StrtoullL)(const char *, char **, int, _locale_t);
typedef long (*G4WcstolL)(const wchar_t *, wchar_t **, int, _locale_t);
typedef unsigned long (*G4WcstoulL)(const wchar_t *, wchar_t **, int, _locale_t);
typedef long long (*G4WcstollL)(const wchar_t *, wchar_t **, int, _locale_t);
typedef unsigned long long (*G4WcstoullL)(const wchar_t *, wchar_t **, int, _locale_t);
typedef int (*G4IsctypeL)(int, int, _locale_t);
typedef int (*G4IntL)(int, _locale_t);
typedef int (*G4IswctypeL)(wint_t, wctype_t, _locale_t);
typedef wint_t (*G4TowL)(wint_t, _locale_t);
typedef int (*G4MbtowcL)(wchar_t *, const char *, size_t, _locale_t);
typedef int (*G4MblenL)(const char *, size_t, _locale_t);
typedef int (*G4WctombL)(char *, wchar_t, _locale_t);
typedef size_t (*G4MbstowcsL)(wchar_t *, const char *, size_t, _locale_t);
typedef size_t (*G4WcstombsL)(char *, const wchar_t *, size_t, _locale_t);
typedef errno_t (*G4MbstowcsSL)(size_t *, wchar_t *, size_t, const char *, size_t, _locale_t);
typedef errno_t (*G4WcstombsSL)(size_t *, char *, size_t, const wchar_t *, size_t, _locale_t);
typedef errno_t (*G4WctombSL)(int *, char *, size_t, wchar_t, _locale_t);
typedef int (*G4CmpL)(const char *, const char *, _locale_t);
typedef int (*G4NCmpL)(const char *, const char *, size_t, _locale_t);
typedef int (*G4WCmpL)(const wchar_t *, const wchar_t *, _locale_t);
typedef int (*G4WNCmpL)(const wchar_t *, const wchar_t *, size_t, _locale_t);
typedef size_t (*G4XfrmL)(char *, const char *, size_t, _locale_t);
typedef size_t (*G4WXfrmL)(wchar_t *, const wchar_t *, size_t, _locale_t);
typedef char *(*G4CaseL)(char *, _locale_t);
typedef errno_t (*G4CaseSL)(char *, size_t, _locale_t);
typedef wchar_t *(*G4WCaseL)(wchar_t *, _locale_t);
typedef errno_t (*G4WCaseSL)(wchar_t *, size_t, _locale_t);
typedef size_t (*G4FtimeL)(char *, size_t, const char *, const struct tm *, _locale_t);
typedef size_t (*G4WFtimeL)(wchar_t *, size_t, const wchar_t *, const struct tm *, _locale_t);

// The plain function and its twin agree for the same arguments.
#define SAME_L(T, n, ...) check("ok", #n, P(T, n)(__VA_ARGS__) == O(T, n)(__VA_ARGS__))

// D895: slice 3 group 4, the _l locale variants. With a passed _locale_t
// each twin returns what its plain function returns, the locale winning over
// the OS state's; with NULL the twin reads the OS locale (.1252, or en-US for
// LC_TIME) and the plain function the application's "C"; failures report in
// the OS state, and once per family the plain function's in the
// application's. The conversions, compares and collations read no locale
// (D889), so only their errors tell the twin from the plain function.
static void slice3_group4(void) {
    G4Create create = P(G4Create, _create_locale);
    G4Free release = P(G4Free, _free_locale);
    _locale_t c = create(LC_ALL, "C"), ansi = create(LC_ALL, ".1252");
    check("ok", "g4.locales", c != NULL && ansi != NULL);
    if (!c || !ansi)
        return;

    // Convert: the plain core, the locale not read.
    SAME_L(G4AtoiL, _atoi_l, " 42x", ansi);
    SAME_L(G4AtoiL, _atol_l, "-17", c);
    SAME_L(G4AtollL, _atoll_l, "-9000000000", ansi);
    SAME_L(G4AtollL, _atoi64_l, "9000000000", NULL);
    SAME_L(G4WtoiL, _wtoi_l, L"17", ansi);
    SAME_L(G4WtoiL, _wtol_l, L"-17", c);
    SAME_L(G4WtollL, _wtoi64_l, L"9000000000", ansi);
    SAME_L(G4WtollL, _wtoll_l, L"-9000000000", NULL);
    SAME_L(G4AtofL, _atof_l, "1.5", ansi);
    SAME_L(G4WtofL, _wtof_l, L"2.25", c);
    SAME_L(G4WcstodL, _wcstod_l, L"3.5", NULL, ansi);
    SAME_L(G4WcstofL, _wcstof_l, L"0.25", NULL, c);
    SAME_L(G4StrtoulL, _strtoul_l, "ff", NULL, 16, ansi);
    SAME_L(G4StrtollL, _strtoll_l, "-9000000000", NULL, 10, c);
    SAME_L(G4StrtoullL, _strtoull_l, "18446744073709551615", NULL, 10, ansi);
    SAME_L(G4StrtollL, _strtoi64_l, "0x10", NULL, 0, NULL);
    SAME_L(G4StrtoullL, _strtoui64_l, "777", NULL, 8, ansi);
    SAME_L(G4WcstolL, _wcstol_l, L"-12", NULL, 10, ansi);
    SAME_L(G4WcstoulL, _wcstoul_l, L"zz", NULL, 36, c);
    SAME_L(G4WcstollL, _wcstoll_l, L"-9000000000", NULL, 10, ansi);
    SAME_L(G4WcstoullL, _wcstoull_l, L"18446744073709551615", NULL, 10, NULL);
    SAME_L(G4WcstollL, _wcstoi64_l, L"7fffffffffffffff", NULL, 16, ansi);
    SAME_L(G4WcstoullL, _wcstoui64_l, L"101", NULL, 2, c);
    _CRT_DOUBLE pd, od;
    _CRT_FLOAT pf, of;
    _LDOUBLE pl, ol;
    check("ok", "_atodbl_l", P(G4AtoL, _atodbl_l)(&pd, "1.25", ansi) == 0 && O(G4AtoL, _atodbl_l)(&od, "1.25", ansi) == 0 &&
                                 pd.x == od.x && od.x == 1.25);
    check("ok", "_atoflt_l", P(G4AtoL, _atoflt_l)(&pf, "0.5", c) == 0 && O(G4AtoL, _atoflt_l)(&of, "0.5", c) == 0 &&
                                 pf.f == of.f && of.f == 0.5f);
    check("ok", "_atoldbl_l", P(G4AtoL, _atoldbl_l)(&pl, "2", NULL) == 0 && O(G4AtoL, _atoldbl_l)(&ol, "2", NULL) == 0 &&
                                  !memcmp(&pl, &ol, 10));
    OS_ERR(_atoi_l, EINVAL, 1, 0, O(G4AtoiL, _atoi_l)(NULL, ansi));
    OS_ERR(_atoll_l, EINVAL, 1, 0, O(G4AtollL, _atoll_l)(NULL, c));
    OS_ERR(_wtoi64_l, EINVAL, 1, 0, O(G4WtollL, _wtoi64_l)(NULL, NULL));
    OS_ERR(_atof_l, EINVAL, 1, 0, O(G4AtofL, _atof_l)(NULL, ansi));
    OS_ERR(_wcstod_l, EINVAL, 1, 0, O(G4WcstodL, _wcstod_l)(NULL, NULL, ansi));
    OS_ERR(_strtoul_l, EINVAL, 1, 0, O(G4StrtoulL, _strtoul_l)(NULL, NULL, 10, ansi));
    OS_ERR(_wcstoull_l, EINVAL, 1, 0, O(G4WcstoullL, _wcstoull_l)(L"1", NULL, 1, c));
    OS_ERR(_strtoll_l.range, ERANGE, 0, 0, O(G4StrtollL, _strtoll_l)("99999999999999999999", NULL, 10, ansi));
    OS_ERR(_wcstol_l.range, ERANGE, 0, 0, O(G4WcstolL, _wcstol_l)(L"99999999999", NULL, 10, NULL));
    APP_ERR(_strtoul_l, EINVAL, 1, P(G4StrtoulL, _strtoul_l)(NULL, NULL, 10, ansi));
    APP_ERR(_wtoi_l, EINVAL, 1, P(G4WtoiL, _wtoi_l)(NULL, c));

    // The compares and collations: the plain core, the locale not read.
    SAME_L(G4CmpL, _stricmp_l, "ABC", "abd", ansi);
    SAME_L(G4NCmpL, _strnicmp_l, "ABcx", "abCy", 3, c);
    SAME_L(G4NCmpL, _memicmp_l, "AB\0x", "ab\0y", 3, ansi);
    SAME_L(G4CmpL, _strcoll_l, "abc", "abd", NULL);
    SAME_L(G4CmpL, _stricoll_l, "ABC", "abd", ansi);
    SAME_L(G4NCmpL, _strncoll_l, "abd", "abc", 3, c);
    SAME_L(G4NCmpL, _strnicoll_l, "ABCx", "abcy", 3, ansi);
    SAME_L(G4WCmpL, _wcsicmp_l, L"ABC", L"abc", c);
    SAME_L(G4WNCmpL, _wcsnicmp_l, L"ABcx", L"abCy", 3, ansi);
    SAME_L(G4WCmpL, _wcscoll_l, L"b", L"a", ansi);
    SAME_L(G4WCmpL, _wcsicoll_l, L"ABC", L"abd", NULL);
    SAME_L(G4WNCmpL, _wcsncoll_l, L"abcx", L"abcy", 3, c);
    SAME_L(G4WNCmpL, _wcsnicoll_l, L"ABCx", L"abcy", 3, ansi);
    OS_ERR(_stricmp_l, EINVAL, 1, 0, O(G4CmpL, _stricmp_l)(NULL, "a", ansi));
    OS_ERR(_strnicmp_l, EINVAL, 1, 0, O(G4NCmpL, _strnicmp_l)("a", NULL, 1, c));
    OS_ERR(_memicmp_l, EINVAL, 1, 0, O(G4NCmpL, _memicmp_l)(NULL, "a", 1, ansi));
    OS_ERR(_strcoll_l, EINVAL, 1, 0, O(G4CmpL, _strcoll_l)(NULL, "a", NULL));
    OS_ERR(_stricoll_l, EINVAL, 1, 0, O(G4CmpL, _stricoll_l)("a", NULL, ansi));
    OS_ERR(_strncoll_l, EINVAL, 1, 0, O(G4NCmpL, _strncoll_l)(NULL, "a", 1, c));
    OS_ERR(_strnicoll_l, EINVAL, 1, 0, O(G4NCmpL, _strnicoll_l)(NULL, "a", 1, ansi));
    OS_ERR(_wcsicmp_l, EINVAL, 1, 0, O(G4WCmpL, _wcsicmp_l)(NULL, L"a", c));
    OS_ERR(_wcsnicmp_l, EINVAL, 1, 0, O(G4WNCmpL, _wcsnicmp_l)(L"a", NULL, 1, ansi));
    OS_ERR(_wcscoll_l, EINVAL, 1, 0, O(G4WCmpL, _wcscoll_l)(NULL, L"a", ansi));
    OS_ERR(_wcsicoll_l, EINVAL, 1, 0, O(G4WCmpL, _wcsicoll_l)(L"a", NULL, NULL));
    OS_ERR(_wcsncoll_l, EINVAL, 1, 0, O(G4WNCmpL, _wcsncoll_l)(NULL, L"a", 1, c));
    OS_ERR(_wcsnicoll_l, EINVAL, 1, 0, O(G4WNCmpL, _wcsnicoll_l)(L"a", NULL, 1, ansi));
    APP_ERR(_stricmp_l, EINVAL, 1, P(G4CmpL, _stricmp_l)(NULL, "a", ansi));
    char xb[16];
    SAME_L(G4XfrmL, _strxfrm_l, xb, "abc", sizeof xb, ansi);
    OS_ERR(_strxfrm_l, EINVAL, 1, 0, O(G4XfrmL, _strxfrm_l)(xb, NULL, 4, c));
    APP_ERR(_strxfrm_l, EINVAL, 1, P(G4XfrmL, _strxfrm_l)(xb, NULL, 4, c));
    SAME_L(G4IswctypeL, _iswctype_l, 0xE4, _ALPHA, c);

    // The OS locale (.1252) against the application's "C" (D889): NULL reads
    // each state's own; a passed locale wins over either.
    G1Setlocale osl = O(G1Setlocale, setlocale);
    check("os-locale", "g4.1252", osl(LC_ALL, ".1252") != NULL);
    check("os-locale", "_isctype_l", O(G4IsctypeL, _isctype_l)(0xE4, _ALPHA, NULL) != 0 &&
                                         P(G4IsctypeL, _isctype_l)(0xE4, _ALPHA, NULL) == 0);
    check("os-locale", "_isctype_l.passed", O(G4IsctypeL, _isctype_l)(0xE4, _ALPHA, c) == 0 &&
                                                P(G4IsctypeL, _isctype_l)(0xE4, _ALPHA, ansi) != 0);
    SAME_L(G4IntL, _isleadbyte_l, 0x81, NULL);
    check("os-locale", "_tolower_l", O(G4IntL, _tolower_l)(0xC4, NULL) == 0xE4 && P(G4IntL, _tolower_l)(0xC4, NULL) == 0xC4);
    check("os-locale", "_tolower_l.passed", O(G4IntL, _tolower_l)(0xC4, c) == 0xC4 && P(G4IntL, _tolower_l)(0xC4, ansi) == 0xE4);
    check("os-locale", "_toupper_l", O(G4IntL, _toupper_l)(0xE4, NULL) == 0xC4 && P(G4IntL, _toupper_l)(0xE4, NULL) == 0xE4);
    check("os-locale", "_towlower_l", O(G4TowL, _towlower_l)(0xC4, NULL) == 0xE4 && P(G4TowL, _towlower_l)(0xC4, NULL) == 0xC4);
    check("os-locale", "_towupper_l", O(G4TowL, _towupper_l)(0xE4, NULL) == 0xC4 && P(G4TowL, _towupper_l)(0xE4, NULL) == 0xE4);
    check("os-locale", "_towupper_l.passed", O(G4TowL, _towupper_l)(0xE4, c) == 0xE4);

    wchar_t w = 0, wb[8];
    char mb[8];
    size_t n = 0;
    int r = 0;
    check("os-locale", "_mbtowc_l", O(G4MbtowcL, _mbtowc_l)(&w, "\x80", 1, NULL) == 1 && w == 0x20AC &&
                                        P(G4MbtowcL, _mbtowc_l)(&w, "\x80", 1, NULL) == 1 && w == 0x80);
    check("os-locale", "_mbtowc_l.passed", O(G4MbtowcL, _mbtowc_l)(&w, "\x80", 1, c) == 1 && w == 0x80);
    SAME_L(G4MblenL, _mblen_l, "\x80", 1, NULL);
    check("os-locale", "_wctomb_l", O(G4WctombL, _wctomb_l)(mb, 0x20AC, NULL) == 1 && (unsigned char)mb[0] == 0x80);
    APP_ERR(_wctomb_l.eilseq, EILSEQ, 0, P(G4WctombL, _wctomb_l)(mb, 0x20AC, NULL));
    OS_ERR(_wctomb_l.passed, EILSEQ, 0, 0, O(G4WctombL, _wctomb_l)(mb, 0x20AC, c));
    check("os-locale", "_mbstowcs_l", O(G4MbstowcsL, _mbstowcs_l)(wb, "\x80", 8, NULL) == 1 && wb[0] == 0x20AC &&
                                          P(G4MbstowcsL, _mbstowcs_l)(wb, "\x80", 8, NULL) == 1 && wb[0] == 0x80);
    check("os-locale", "_wcstombs_l", O(G4WcstombsL, _wcstombs_l)(mb, L"\x20ac", 8, NULL) == 1 && (unsigned char)mb[0] == 0x80);
    check("os-locale", "_mbstowcs_s_l", O(G4MbstowcsSL, _mbstowcs_s_l)(&n, wb, 8, "\x80", _TRUNCATE, NULL) == 0 && n == 2 &&
                                            wb[0] == 0x20AC);
    check("os-locale", "_wcstombs_s_l", O(G4WcstombsSL, _wcstombs_s_l)(&n, mb, 8, L"\x20ac", _TRUNCATE, NULL) == 0 && n == 2 &&
                                            (unsigned char)mb[0] == 0x80);
    check("os-locale", "_wctomb_s_l", O(G4WctombSL, _wctomb_s_l)(&r, mb, 8, 0x20AC, NULL) == 0 && r == 1);
    OS_ERR(_mbstowcs_l, EINVAL, 1, 0, O(G4MbstowcsL, _mbstowcs_l)(wb, NULL, 8, ansi));
    OS_ERR(_wcstombs_l, EINVAL, 1, 0, O(G4WcstombsL, _wcstombs_l)(mb, NULL, 8, NULL));
    OS_ERR(_mbstowcs_s_l, EINVAL, 1, 0, O(G4MbstowcsSL, _mbstowcs_s_l)(&n, wb, 8, NULL, 1, c));
    OS_ERR(_wcstombs_s_l, EINVAL, 1, 0, O(G4WcstombsSL, _wcstombs_s_l)(&n, mb, 8, NULL, 1, ansi));
    OS_ERR(_wctomb_s_l.null, OS_ERRNO, 0, 0, O(G4WctombSL, _wctomb_s_l)(&r, NULL, 4, L'a', ansi));
    OS_ERR(_wctomb_s_l, OS_ERRNO, 0, 0, O(G4WctombSL, _wctomb_s_l)(&r, mb, 0, L'a', ansi));
    OS_ERR(_wcstombs_s_l.eilseq, EILSEQ, 0, 0, O(G4WcstombsSL, _wcstombs_s_l)(&n, mb, 8, L"\x3042", 1, NULL));
    APP_ERR(_mbstowcs_l, EINVAL, 1, P(G4MbstowcsL, _mbstowcs_l)(wb, NULL, 8, ansi));

    char s[8];
    strcpy(s, "A\xC4");
    check("os-locale", "_strlwr_l", O(G4CaseL, _strlwr_l)(s, NULL) == s && !strcmp(s, "a\xE4"));
    strcpy(s, "A\xC4");
    check("os-locale", "_strlwr_l.plain", P(G4CaseL, _strlwr_l)(s, NULL) == s && !strcmp(s, "a\xC4"));
    strcpy(s, "a\xE4");
    check("os-locale", "_strupr_l.passed", O(G4CaseL, _strupr_l)(s, c) == s && !strcmp(s, "A\xE4"));
    strcpy(s, "a\xE4");
    check("os-locale", "_strupr_s_l", O(G4CaseSL, _strupr_s_l)(s, sizeof s, NULL) == 0 && !strcmp(s, "A\xC4"));
    strcpy(s, "A\xC4");
    check("os-locale", "_strlwr_s_l", O(G4CaseSL, _strlwr_s_l)(s, sizeof s, NULL) == 0 && !strcmp(s, "a\xE4"));
    wcscpy(wb, L"a\xE4");
    check("os-locale", "_wcsupr_l", O(G4WCaseL, _wcsupr_l)(wb, NULL) == wb && !wcscmp(wb, L"A\xC4"));
    wcscpy(wb, L"a\xE4");
    check("os-locale", "_wcsupr_l.plain", P(G4WCaseL, _wcsupr_l)(wb, NULL) == wb && !wcscmp(wb, L"A\xE4"));
    wcscpy(wb, L"A\xC4");
    check("os-locale", "_wcslwr_l", O(G4WCaseL, _wcslwr_l)(wb, NULL) == wb && !wcscmp(wb, L"a\xE4"));
    wcscpy(wb, L"A\xC4");
    check("os-locale", "_wcslwr_s_l", O(G4WCaseSL, _wcslwr_s_l)(wb, 8, NULL) == 0 && !wcscmp(wb, L"a\xE4"));
    wcscpy(wb, L"a\xE4");
    check("os-locale", "_wcsupr_s_l.passed", O(G4WCaseSL, _wcsupr_s_l)(wb, 8, c) == 0 && !wcscmp(wb, L"A\xE4"));
    OS_ERR(_strupr_l, EINVAL, 1, 0, O(G4CaseL, _strupr_l)(NULL, c));
    OS_ERR(_strlwr_l, EINVAL, 1, 0, O(G4CaseL, _strlwr_l)(NULL, NULL));
    OS_ERR(_strlwr_s_l, EINVAL, 1, 0, O(G4CaseSL, _strlwr_s_l)(NULL, 4, ansi));
    OS_ERR(_strupr_s_l, EINVAL, 1, 0, O(G4CaseSL, _strupr_s_l)(s, 0, ansi));
    OS_ERR(_wcslwr_l, EINVAL, 1, 0, O(G4WCaseL, _wcslwr_l)(NULL, c));
    OS_ERR(_wcsupr_l, EINVAL, 1, 0, O(G4WCaseL, _wcsupr_l)(NULL, ansi));
    OS_ERR(_wcslwr_s_l, EINVAL, 1, 0, O(G4WCaseSL, _wcslwr_s_l)(NULL, 4, c));
    OS_ERR(_wcsupr_s_l, EINVAL, 1, 0, O(G4WCaseSL, _wcsupr_s_l)(wb, 0, c));
    APP_ERR(_strlwr_s_l, EINVAL, 1, P(G4CaseSL, _strlwr_s_l)(NULL, 4, ansi));

    // wcsxfrm's LC_COLLATE: the OS state's English transform against the
    // application's "C" identity.
    G4WXfrmL oxf = O(G4WXfrmL, _wcsxfrm_l), pxf = P(G4WXfrmL, _wcsxfrm_l);
    check("os-locale", "_wcsxfrm_l", oxf(NULL, L"abc", 0, NULL) == oxf(NULL, L"abc", 0, ansi) &&
                                         oxf(NULL, L"abc", 0, NULL) != 3 && pxf(NULL, L"abc", 0, NULL) == 3 &&
                                         oxf(NULL, L"abc", 0, c) == 3);
    OS_ERR(_wcsxfrm_l, EINVAL, 1, 0, oxf(NULL, L"a", 4, c));

    // strftime's LC_TIME: the OS state's en-US against the application's "C".
    check("os-locale", "g4.en-US", osl(LC_ALL, "en-US") != NULL);
    struct tm t = {0};
    t.tm_year = 126, t.tm_mon = 11, t.tm_mday = 16, t.tm_hour = 9, t.tm_min = 5, t.tm_sec = 7;
    t.tm_wday = 3, t.tm_yday = 349;
    char tb[64];
    wchar_t wtb[64];
    G4FtimeL oft = O(G4FtimeL, _strftime_l), pft = P(G4FtimeL, _strftime_l);
    check("os-locale", "_strftime_l", oft(tb, sizeof tb, "%x", &t, NULL) > 0 && !strcmp(tb, "12/16/2026"));
    check("os-locale", "_strftime_l.plain", pft(tb, sizeof tb, "%x", &t, NULL) > 0 && !strcmp(tb, "12/16/26"));
    check("os-locale", "_strftime_l.passed", oft(tb, sizeof tb, "%x", &t, c) > 0 && !strcmp(tb, "12/16/26"));
    check("os-locale", "_wcsftime_l", O(G4WFtimeL, _wcsftime_l)(wtb, 64, L"%x", &t, NULL) > 0 && !wcscmp(wtb, L"12/16/2026"));
    check("os-locale", "_wcsftime_l.plain", P(G4WFtimeL, _wcsftime_l)(wtb, 64, L"%x", &t, NULL) > 0 && !wcscmp(wtb, L"12/16/26"));
    OS_ERR(_strftime_l, EINVAL, 1, 0, oft(NULL, 64, "%x", &t, c));
    OS_ERR(_wcsftime_l, EINVAL, 1, 0, O(G4WFtimeL, _wcsftime_l)(wtb, 64, NULL, &t, ansi));
    APP_ERR(_strftime_l, EINVAL, 1, pft(NULL, 64, "%x", &t, c));

    check("os-locale", "g4.c", osl(LC_ALL, "C") != NULL);
    release(c);
    release(ansi);
}

typedef int (*G5IntU)(unsigned int);
typedef int (*G5IntUL)(unsigned int, _locale_t);
typedef unsigned int (*G5Conv)(unsigned int);
typedef unsigned char *(*G5Table)(void);
typedef size_t (*G5Len)(const unsigned char *);
typedef size_t (*G5LenL)(const unsigned char *, _locale_t);
typedef size_t (*G5Count)(const unsigned char *, size_t);
typedef int (*G5Slead)(const unsigned char *, const unsigned char *);
typedef int (*G5Btype)(unsigned char, int);
typedef int (*G5Sbtype)(const unsigned char *, size_t);
typedef unsigned char *(*G5Dec)(const unsigned char *, const unsigned char *);
typedef unsigned char *(*G5Ninc)(const unsigned char *, size_t);
typedef unsigned int (*G5Nextc)(const unsigned char *);
typedef int (*G5NCmp)(const unsigned char *, const unsigned char *, size_t);
typedef unsigned char *(*G5Tok)(unsigned char *, const unsigned char *);
typedef unsigned char *(*G5TokS)(unsigned char *, const unsigned char *, unsigned char **);
typedef unsigned char *(*G5Case)(unsigned char *);
typedef unsigned char *(*G5Set)(unsigned char *, unsigned int);
typedef unsigned char *(*G5NSet)(unsigned char *, unsigned int, size_t);
typedef errno_t (*G5SetS)(unsigned char *, size_t, unsigned int);
typedef void (*G5Ccpy)(unsigned char *, const unsigned char *);
typedef errno_t (*G5CcpyS)(unsigned char *, size_t, int *, const unsigned char *);
typedef errno_t (*G5CpyS)(unsigned char *, size_t, const unsigned char *);
typedef errno_t (*G5NCpyS)(unsigned char *, size_t, const unsigned char *, size_t);
typedef unsigned char *(*G5NCpy)(unsigned char *, const unsigned char *, size_t);
typedef unsigned char *(*G5Spnp)(const unsigned char *, const unsigned char *);
typedef size_t (*G5Strnlen)(const char *, size_t);
typedef size_t (*G5StrlenL)(const char *, _locale_t);

// The plain function and its twin give the same answer.
#define SAME5(T, n, ...) check("ok", #n, P(T, n)(__VA_ARGS__) == O(T, n)(__VA_ARGS__))
// Under different pages: the twin answers `o`, the plain function `p`.
#define APART(tag, T, n, o, p, ...) check(tag, #n, O(T, n)(__VA_ARGS__) == (o) && P(T, n)(__VA_ARGS__) == (p))

// D896: slice 3 group 5, the mbcs family. With both states at page 0 each
// twin answers as its plain function; with the application at 932 and the
// OS state at 0, and the reverse, each reads its own state's _setmbcp page
// and its own __p__mbctype table, and a passed _locale_t's code page wins
// over either; _mbstok keeps one position per state; failures report in
// the OS state, and once per family the plain function's in the
// application's. The 932 semantics are Learn's (m11_crt_slice3e).
static void slice3_group5(void) {
    IntOfVoid pg = P(IntOfVoid, _getmbcp), og = O(IntOfVoid, _getmbcp);
    IntOfInt ps = P(IntOfInt, _setmbcp), os = O(IntOfInt, _setmbcp);
    G5Table pt = P(G5Table, __p__mbctype), ot = O(G5Table, __p__mbctype);
    G5Table pc = P(G5Table, __p__mbcasemap), oc = O(G5Table, __p__mbcasemap);
    _locale_t c = P(G4Create, _create_locale)(LC_ALL, "C");
    const unsigned char *s = U8("a\x82\xa0" "b\x83\x41");
    check("os-state", "g5.start", pg() == 0 && og() == 0 && c != NULL);
    if (!c)
        return;

    // Both at page 0.
    check("ok", "__p__mbctype", pt() != ot() && !memcmp(pt(), ot(), 257) && !(ot()[1 + 0x81] & _M1));
    check("ok", "__p__mbcasemap", pc() != oc() && !memcmp(pc(), oc(), 256));
    SAME5(G5IntU, _ismbbalnum, '7');
    SAME5(G5IntU, _ismbbalpha, 'q');
    SAME5(G5IntU, _ismbbblank, '\t');
    SAME5(G5IntU, _ismbbgraph, '!');
    SAME5(G5IntU, _ismbbprint, ' ');
    SAME5(G5IntU, _ismbbpunct, '!');
    SAME5(G5IntU, _ismbbkana, 0xb1);
    SAME5(G5IntU, _ismbbtrail, 0x40);
    SAME5(G5IntU, _ismbcalpha, 'a');
    SAME5(G5IntU, _ismbcdigit, '7');
    SAME5(G5IntU, _ismbcupper, 'A');
    SAME5(G5IntU, _ismbclegal, 0x8140);
    SAME5(G5IntU, _ismbcl0, 0x8140);
    SAME5(G5Conv, _mbctoupper, 'a');
    SAME5(G5Conv, _mbcjistojms, 0x2121);
    SAME5(G5Len, _mbslen, s);
    SAME5(G5Len, _mbclen, s + 1);
    SAME5(G5Count, _mbsnbcnt, s, 2);
    SAME5(G5Nextc, _mbsnextc, s + 1);
    SAME5(G5Sbtype, _mbsbtype, s, 2);
    SAME5(G5NCmp, _mbsncmp, U8("ab"), U8("ac"), 2);
    SAME5(G5Strnlen, _mbstrnlen, "abc", 2);
    check("ok", "_ismbcspace_l", P(G5IntUL, _ismbcspace_l)(' ', c) != 0 && O(G5IntUL, _ismbcspace_l)(' ', NULL) != 0);
    check("ok", "isleadbyte", P(IntOfInt, isleadbyte)(0x81) == 0 && O(IntOfInt, isleadbyte)(0x81) == 0);
    unsigned char a1[8] = "MiX", a2[8] = "MiX";
    check("ok", "_mbsupr", O(G5Case, _mbsupr)(a1) == a1 && P(G5Case, _mbsupr)(a2) == a2 && !strcmp((char *)a1, "MIX") &&
                               !strcmp((char *)a1, (char *)a2));
    unsigned char t1[] = "a,b", t2[] = "x,y";
    G5Tok ptok = P(G5Tok, _mbstok), otok = O(G5Tok, _mbstok);
    // Each state's own _mbstok position, apart from the other's.
    check("os-state", "_mbstok", otok(t1, U8(",")) == t1 && ptok(t2, U8(",")) == t2 && otok(NULL, U8(",")) == t1 + 2 &&
                                     ptok(NULL, U8(",")) == t2 + 2 && otok(NULL, U8(",")) == NULL);

    // The application at 932, the OS state at 0.
    check("os-state", "g5.app-932", ps(932) == 0 && pg() == 932 && og() == 0);
    check("os-mbcs", "__p__mbctype.app-932", (pt()[1 + 0x81] & _M1) && (pt()[1 + 0x40] & _M2) && (pt()[1 + 0xb1] & _MS) &&
                                                 !(ot()[1 + 0x81] & _M1) && !(ot()[1 + 0xb1] & _MS));
    check("os-mbcs", "_ismbbtrail", O(G5IntU, _ismbbtrail)(0x40) == 0 && P(G5IntU, _ismbbtrail)(0x40) != 0);
    check("os-mbcs", "_ismbbkana", O(G5IntU, _ismbbkana)(0xb1) == 0 && P(G5IntU, _ismbbkana)(0xb1) != 0);
    check("os-mbcs", "_ismbbkalnum", O(G5IntU, _ismbbkalnum)(0xb1) == 0 && P(G5IntU, _ismbbkalnum)(0xb1) != 0);
    check("os-mbcs", "_ismbbalpha", O(G5IntU, _ismbbalpha)(0xb1) == 0 && P(G5IntU, _ismbbalpha)(0xb1) != 0);
    APART("os-mbcs", G5IntU, _ismbclegal, 0, 1, 0x82a0);
    APART("os-mbcs", G5IntU, _ismbchira, 0, 1, 0x82a0);
    APART("os-mbcs", G5IntU, _ismbcl1, 0, 1, 0x889f);
    APART("os-mbcs", G5Conv, _mbcjistojms, 0x2121, 0x8140, 0x2121);
    APART("os-mbcs", G5Conv, _mbcjmstojis, 0x8140, 0x2121, 0x8140);
    APART("os-mbcs", G5Conv, _mbctohira, 0x8341, 0x82a0, 0x8341);
    APART("os-mbcs", G5Conv, _mbctokata, 0x82a0, 0x8341, 0x82a0);
    APART("os-mbcs", G5Len, _mbslen, 6, 4, s);
    APART("os-mbcs", G5Len, _mbclen, 1, 2, s + 1);
    APART("os-mbcs", G5Count, _mbsnbcnt, 2, 3, s, 2);
    APART("os-mbcs", G5Count, _mbsnccnt, 3, 2, s, 3);
    APART("os-mbcs", G5Count, _mbsnlen, 6, 4, s, 10);
    APART("os-mbcs", G5Ninc, _mbsninc, (unsigned char *)s + 2, (unsigned char *)s + 3, s, 2);
    APART("os-mbcs", G5Dec, _mbsdec, (unsigned char *)s + 2, (unsigned char *)s + 1, s, s + 3);
    APART("os-mbcs", G5Nextc, _mbsnextc, 0x82, 0x82a0, s + 1);
    APART("os-mbcs", G5Slead, _ismbslead, 0, -1, s, s + 1);
    APART("os-mbcs", G5Slead, _ismbstrail, 0, -1, s, s + 2);
    APART("os-mbcs", G5Btype, _mbbtype, _MBC_ILLEGAL, _MBC_LEAD, 0x81, 0);
    // Page 0 has no lead bytes: _MBC_SINGLE (D897, r3 mbcs-0-mbsbtype).
    APART("os-mbcs", G5Sbtype, _mbsbtype, _MBC_SINGLE, _MBC_TRAIL, s, 2);
    APART("os-mbcs", G5NCmp, _mbsncmp, 0, -1, U8("a\x82\xa0" "a"), U8("a\x82\xa1" "a"), 2);
    const unsigned char *sp = U8("\x82\xa0\xa0" "x");
    APART("os-mbcs", G5Spnp, _mbsspnp, (unsigned char *)sp + 3, (unsigned char *)sp + 2, sp, U8("\x82\xa0"));
    unsigned char k1[] = "\x81\x40" "a", k2[] = "\x81\x40" "a";
    check("os-mbcs", "_mbstok", otok(k1, U8("\x40")) == k1 && !strcmp((char *)k1, "\x81") && ptok(k2, U8("\x40")) == k2 &&
                                    !strcmp((char *)k2, "\x81\x40" "a"));
    // The plain function's _mbstrlen family reads LC_CTYPE, not _setmbcp.
    SAME5(G5Strnlen, _mbstrnlen, (const char *)s, 10);
    // A passed locale's code page wins over the application's 932.
    check("os-locale", "_ismbblead_l", P(G5IntUL, _ismbblead_l)(0x81, c) == 0 && P(G5IntUL, _ismbblead_l)(0x81, NULL) != 0 &&
                                           O(G5IntUL, _ismbblead_l)(0x81, NULL) == 0);
    check("os-locale", "_mbslen_l", P(G5LenL, _mbslen_l)(s, c) == 6 && P(G5LenL, _mbslen_l)(s, NULL) == 4);

    // The reverse: the OS state at 932, the application at 0.
    check("os-state", "g5.os-932", ps(0) == 0 && os(932) == 0 && pg() == 0 && og() == 932);
    check("os-mbcs", "__p__mbctype.os-932", (ot()[1 + 0x81] & _M1) && (ot()[1 + 0xa1] & _MP) && !(pt()[1 + 0x81] & _M1) &&
                                                !(pt()[1 + 0xa1] & _MP));
    check("os-mbcs", "_ismbbtrail.os", O(G5IntU, _ismbbtrail)(0x40) != 0 && P(G5IntU, _ismbbtrail)(0x40) == 0);
    APART("os-mbcs", G5Len, _mbslen, 4, 6, s);
    APART("os-mbcs", G5Conv, _mbcjistojms, 0x8140, 0x2121, 0x2121);
    APART("os-mbcs", G5Slead, _ismbslead, -1, 0, s, s + 1);
    check("os-locale", "_ismbblead_l.os", O(G5IntUL, _ismbblead_l)(0x81, c) == 0 && O(G5IntUL, _ismbblead_l)(0x81, NULL) != 0);
    OS_ERR(_mbcjistojms, EILSEQ, 0, 0, O(G5Conv, _mbcjistojms)(0x2020));
    unsigned char e1[4] = "x";
    int copied = 0;
    OS_ERR(_mbccpy_s.eilseq, EILSEQ, 0, 0, O(G5CcpyS, _mbccpy_s)(e1, 4, &copied, U8("\x82")));
    // A lone lead byte of 932 fills like any other (native runs C15 and C16); two
    // spaces and EINVAL, without a handler, are for a second byte 0.
    unsigned char f1[4] = "ab";
    OS_ERR(_mbsset.lead, OS_ERRNO, 0, 0, O(G5Set, _mbsset)(f1, 0x81));
    check("os-mbcs", "_mbsset.lead", !strcmp((char *)f1, "\x81\x81"));
    OS_ERR(_mbsset.invalid, EINVAL, 0, 0, O(G5Set, _mbsset)(f1, 0x8100));
    check("os-mbcs", "_mbsset.invalid", !strcmp((char *)f1, "  "));
    check("os-state", "g5.os-restored", os(0) == 0 && og() == 0 && !(ot()[1 + 0x81] & _M1));

    // Errors: the OS state's, and once per family the application's.
    unsigned char buf[8] = "abc", *ctx = NULL;
    OS_ERR(_ismbslead, EINVAL, 1, 0, O(G5Slead, _ismbslead)(NULL, s));
    OS_ERR(_ismbstrail, EINVAL, 1, 0, O(G5Slead, _ismbstrail)(s, NULL));
    OS_ERR(_mbsbtype, EINVAL, 1, 0, O(G5Sbtype, _mbsbtype)(NULL, 0));
    OS_ERR(_mbccpy, EINVAL, 1, 0, (O(G5Ccpy, _mbccpy)(NULL, s), 0));
    OS_ERR(_mbccpy_s, EINVAL, 1, 0, O(G5CcpyS, _mbccpy_s)(NULL, 4, &copied, s));
    APP_ERR(_ismbslead, EINVAL, 1, P(G5Slead, _ismbslead)(NULL, s));
    OS_ERR(_mbsdec, EINVAL, 1, 0, O(G5Dec, _mbsdec)(NULL, s));
    OS_ERR(_mbsnextc, EINVAL, 1, 0, O(G5Nextc, _mbsnextc)(NULL));
    OS_ERR(_mbsnbcnt, EINVAL, 1, 0, O(G5Count, _mbsnbcnt)(NULL, 1));
    OS_ERR(_mbsspnp, EINVAL, 1, 0, O(G5Spnp, _mbsspnp)(NULL, s));
    OS_ERR(_mbstrnlen, EINVAL, 1, 0, O(G5Strnlen, _mbstrnlen)(NULL, 1));
    OS_ERR(_mbstrlen_l, EINVAL, 1, 0, O(G5StrlenL, _mbstrlen_l)(NULL, c));
    APP_ERR(_mbsdec, EINVAL, 1, P(G5Dec, _mbsdec)(NULL, s));
    OS_ERR(_mbsnbcmp, EINVAL, 1, 0, O(G5NCmp, _mbsnbcmp)(NULL, s, 1));
    OS_ERR(_mbsnicmp, EINVAL, 1, 0, O(G5NCmp, _mbsnicmp)(s, NULL, 1));
    OS_ERR(_mbsncoll, EINVAL, 1, 0, O(G5NCmp, _mbsncoll)(NULL, s, 1));
    APP_ERR(_mbsnbcmp, EINVAL, 1, P(G5NCmp, _mbsnbcmp)(NULL, s, 1));
    OS_ERR(_mbslwr, OS_ERRNO, 0, OS_DOS, O(G5Case, _mbslwr)(NULL));
    OS_ERR(_mbsset, EINVAL, 1, 0, O(G5Set, _mbsset)(NULL, 'x'));
    OS_ERR(_mbsnbset, EINVAL, 1, 0, O(G5NSet, _mbsnbset)(NULL, 'x', 1));
    OS_ERR(_mbsset_s, EINVAL, 1, 0, O(G5SetS, _mbsset_s)(NULL, 4, 'x'));
    APP_ERR(_mbsset_s, EINVAL, 1, P(G5SetS, _mbsset_s)(NULL, 4, 'x'));
    OS_ERR(_mbscpy_s, EINVAL, 1, 0, O(G5CpyS, _mbscpy_s)(NULL, 4, s));
    OS_ERR(_mbscat_s, EINVAL, 1, 0, O(G5CpyS, _mbscat_s)(buf, 4, NULL));
    OS_ERR(_mbsncpy_s, EINVAL, 1, 0, O(G5NCpyS, _mbsncpy_s)(NULL, 4, s, 1));
    OS_ERR(_mbsnbcat_s, EINVAL, 1, 0, O(G5NCpyS, _mbsnbcat_s)(buf, 4, NULL, 1));
    OS_ERR(_mbsncpy, EINVAL, 1, 0, O(G5NCpy, _mbsncpy)(NULL, s, 1));
    OS_ERR(_mbsnbcat, EINVAL, 1, 0, O(G5NCpy, _mbsnbcat)(buf, NULL, 1));
    APP_ERR(_mbscpy_s, EINVAL, 1, P(G5CpyS, _mbscpy_s)(NULL, 4, s));
    OS_ERR(_mbstok, EINVAL, 1, 0, otok(buf, NULL));
    OS_ERR(_mbstok_s, EINVAL, 1, 0, O(G5TokS, _mbstok_s)(NULL, U8(","), &ctx));
    APP_ERR(_mbstok, EINVAL, 1, ptok(buf, NULL));
    P(G4Free, _free_locale)(c);
}

typedef errno_t (*R3Tmp)(char *, size_t);
typedef errno_t (*R3WTmp)(wchar_t *, size_t);
typedef void *(*R3Names)(void);
typedef size_t (*R3Strftime)(char *, size_t, const char *, const struct tm *, void *);
typedef size_t (*R3Wcsftime)(wchar_t *, size_t, const wchar_t *, const struct tm *, void *);
typedef const char *(*R3TypeName)(void *, void *);
typedef void (*R3DestroyList)(void *);
typedef size_t (*R3Mbrtoc16)(unsigned short *, const char *, size_t, mbstate_t *);
typedef size_t (*R3Mbrtoc32)(unsigned int *, const char *, size_t, mbstate_t *);
typedef unsigned int (*R3ConvL)(unsigned int, _locale_t);
typedef char *(*R3Setlocale)(int, const char *);

// The counter after the last dot of a tmpnam_s name, base 32 (r3
// tmpnam-*-counter).
static long tmp_counter(const char *name) {
    const char *dot = strrchr(name, '.');
    return dot ? strtol(dot + 1, NULL, 32) : -1;
}
static long wtmp_counter(const wchar_t *name) {
    const wchar_t *dot = wcsrchr(name, L'.');
    return dot ? wcstol(dot + 1, NULL, 32) : -1;
}

// D897: the last 17 twins, from native run r3 (GitHub run 49779783655).
static void r3_twins(void) {
    // tmpnam_s and _wtmpnam_s: one counter per width, the twin continuing
    // the plain function's (r3 tmpnam-narrow-twin-after-plain continues,
    // -plain-after-twin after-twin; the wide counter apart from the narrow
    // one, tmpnam-wide-first-counter-minus-narrow-last -4).
    char n1[L_tmpnam_s], n2[L_tmpnam_s], n3[L_tmpnam_s];
    wchar_t w1[L_tmpnam_s], w2[L_tmpnam_s];
    R3Tmp pt = P(R3Tmp, tmpnam_s), ot = O(R3Tmp, tmpnam_s);
    R3WTmp pw = P(R3WTmp, _wtmpnam_s), ow = O(R3WTmp, _wtmpnam_s);
    int made = pt(n1, sizeof n1) == 0 && pw(w1, L_tmpnam_s) == 0 && ot(n2, sizeof n2) == 0 && pt(n3, sizeof n3) == 0 &&
               ow(w2, L_tmpnam_s) == 0;
    check("shared", "tmpnam_s", made && tmp_counter(n2) == tmp_counter(n1) + 1 && tmp_counter(n3) == tmp_counter(n2) + 1);
    check("shared", "_wtmpnam_s", made && wtmp_counter(w2) == wtmp_counter(w1) + 1);
    OS_ERR(tmpnam_s, EINVAL, 1, 0, ot(NULL, 10));
    OS_ERR(_wtmpnam_s, EINVAL, 1, 0, ow(NULL, 10));
    APP_ERR(tmpnam_s, EINVAL, 1, pt(NULL, 10));

    // The locale-time names in the calling state's LC_TIME locale: the
    // application en-US, the OS state "C" (r3 timenames-plain-app-en-US-os-C,
    // timenames-twin-app-en-US-os-C).
    R3Setlocale app_set = P(R3Setlocale, setlocale);
    check("os-state", "r3.app-en-US", app_set(LC_ALL, "en-US") != NULL);
    R3Names pd = P(R3Names, _Getdays), od = O(R3Names, _Getdays);
    char *days = pd(), *odays = od();
    check("ok", "_Getdays", days && odays && !strcmp(days, odays) && !strncmp(days, ":Sun:Sunday:Mon:Monday:", 23));
    free(days);
    free(odays);
    char *months = O(R3Names, _Getmonths)();
    check("ok", "_Getmonths", months && !strncmp(months, ":Jan:January:Feb:", 17));
    free(months);
    wchar_t *wdays = O(R3Names, _W_Getdays)(), *wmonths = P(R3Names, _W_Getmonths)();
    check("ok", "_W_Getdays", wdays && !wcsncmp(wdays, L":Sun:Sunday:", 12));
    check("ok", "_W_Getmonths", wmonths && !wcsncmp(wmonths, L":Jan:January:", 13));
    free(wdays);
    free(wmonths);
    // The block's short-date picture (word 40) and its first wide name
    // (word 44, r3 timenames-*-gettnames-p-*).
    char **pb = P(R3Names, _Gettnames)(), **ob = O(R3Names, _Gettnames)();
    check("os-locale", "_Gettnames", pb && ob && !strcmp(pb[40], "M/d/yyyy") && !strcmp(ob[40], "MM/dd/yy") &&
                                         !strcmp(ob[0], "Sun") && !wcscmp((wchar_t *)ob[44], L"Sun"));
    char **wb = O(R3Names, _W_Gettnames)();
    check("os-locale", "_W_Gettnames", wb && !strcmp(wb[40], "MM/dd/yy") && !wcscmp((wchar_t *)wb[87], L"en-US"));
    struct tm t = {9, 7, 14, 5, 2, 124, 2, 64, 0};
    char a[64] = "", b[64] = "";
    R3Strftime ps = P(R3Strftime, _Strftime), osf = O(R3Strftime, _Strftime);
    ps(a, sizeof a, "%x", &t, NULL);
    osf(b, sizeof b, "%x", &t, NULL);
    check("os-locale", "_Strftime", !strcmp(a, "3/5/2024") && !strcmp(b, "03/05/24"));
    // A block's conventions win, and the "C" block's %c is %x %X (r3
    // timenames-C-strftime-block-C).
    osf(b, sizeof b, "%x", &t, pb);
    ps(a, sizeof a, "%c", &t, ob);
    check("ok", "_Strftime.block", !strcmp(b, "3/5/2024") && !strcmp(a, "03/05/24 14:07:09"));
    wchar_t wa[64] = L"", wb2[64] = L"";
    P(R3Wcsftime, _Wcsftime)(wa, 64, L"%x", &t, NULL);
    O(R3Wcsftime, _Wcsftime)(wb2, 64, L"%x", &t, NULL);
    check("os-locale", "_Wcsftime", !wcscmp(wa, L"3/5/2024") && !wcscmp(wb2, L"03/05/24"));
    free(pb);
    free(ob);
    free(wb);
    check("os-state", "r3.app-C", app_set(LC_ALL, "C") != NULL);

    // __std_type_info_name: an alias (r3 typeinfo-twin-*); a second call
    // on the same object returns the stored name and pushes nothing.
    struct {
        const char *name;
        char decorated[16];
    } ti1 = {NULL, ".H"}, ti2 = {NULL, ".?AVfoo@@"};
    SLIST_HEADER root;
    memset(&root, 0, sizeof root);
    const char *t1 = P(R3TypeName, __std_type_info_name)(&ti1, &root);
    const char *t2 = O(R3TypeName, __std_type_info_name)(&ti2, &root);
    check("k1", "__std_type_info_name", t1 && t2 && !strcmp(t1, "int") && !strcmp(t2, "class foo") && ti1.name == t1 &&
                                            O(R3TypeName, __std_type_info_name)(&ti1, &root) == t1 &&
                                            QueryDepthSList(&root) == 2);
    P(R3DestroyList, __std_type_info_destroy_list)(&root);

    // mbrtoc16 and mbrtoc32: the twin continues the plain function's
    // internal state (r3 mbrtoc-c16-2byte-plain-twin, -twin-plain); an error
    // in the OS errno, no handler (r3 mbrtoc-c16-then-c32-twin ... e0 and
    // mbrtoc-c16-then-c32-plain ... e42).
    unsigned short c16 = 0;
    unsigned int c32 = 0;
    R3Mbrtoc16 p16 = P(R3Mbrtoc16, mbrtoc16), o16 = O(R3Mbrtoc16, mbrtoc16);
    R3Mbrtoc32 p32 = P(R3Mbrtoc32, mbrtoc32), o32 = O(R3Mbrtoc32, mbrtoc32);
    check("shared", "mbrtoc16", p16(&c16, "\xc3", 1, NULL) == (size_t)-2 && o16(&c16, "\xa4", 1, NULL) == 1 && c16 == 0xe4);
    check("shared", "mbrtoc32", o32(&c32, "\xc3", 1, NULL) == (size_t)-2 && p32(&c32, "\xa4", 1, NULL) == 1 && c32 == 0xe4);
    OS_ERR(mbrtoc16, EILSEQ, 0, 0, o16(&c16, "\xff", 1, NULL));
    OS_ERR(mbrtoc32, EILSEQ, 0, 0, o32(&c32, "\xff", 1, NULL));
    APP_ERR(mbrtoc16, EILSEQ, 0, p16(&c16, "\xff", 1, NULL));

    // _mbbtombc, _mbctombb and _ismbcspace under each state's page (r3
    // mbctombb-plain-app-932-os-0, -twin-app-0-os-932): the application at
    // 932, the OS state at 0; a passed locale's page wins (r3
    // mbctombb-plain-l-locale-C 0).
    IntOfInt ps_ = P(IntOfInt, _setmbcp);
    _locale_t c = P(G4Create, _create_locale)(LC_ALL, "C");
    check("os-state", "r3.app-932", ps_(932) == 0);
    APART("os-mbcs", G5Conv, _mbbtombc, 'A', 0x8260, 'A');
    APART("os-mbcs", G5Conv, _mbctombb, 0x8260, 'A', 0x8260);
    APART("os-mbcs", G5IntU, _ismbcspace, 0, 1, 0x8140);
    APART("os-mbcs", G5IntU, _ismbcalpha, 0, 1, 0x8260);
    check("os-locale", "_mbbtombc_l", P(R3ConvL, _mbbtombc_l)('A', c) == 'A' && P(R3ConvL, _mbbtombc_l)('A', NULL) == 0x8260 &&
                                          O(R3ConvL, _mbbtombc_l)('A', NULL) == 'A');
    check("os-locale", "_mbctombb_l", P(R3ConvL, _mbctombb_l)(0x8260, c) == 0x8260 && O(R3ConvL, _mbctombb_l)(0x8260, NULL) == 0x8260);
    check("os-state", "r3.app-0", ps_(0) == 0);
    P(G4Free, _free_locale)(c);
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

    // First: the time zones' initial values, and the OS wide environment
    // table's first use.
    time_zone();
    environment();
    // Before anything else sets a locale: both start "C".
    locales();
    k1();
    convert();
    strings();
    sorts_paths_time_heap();
    invalid_and_threads();
    descriptors();
    streams();
    shared_process();
    shared_streams();
    new_handlers();
    own_copies();
    terminate_handlers();
    signal_table();
    fmodes();
    mbcs();
    mbstates();
    printfs();
    wide_streams();
    narrow_names();
    strftimes();
    narrow_argv();
    abort_behavior();
    end_threads();
    thread_locales();
    slice3_group1();
    slice3_group2();
    slice3_group3();
    slice3_group4();
    slice3_group5();
    r3_twins();
    exits();

    printf("m11_os_twins: %d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
