// level: kernel32-only
// link: msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 07 (D118, D119): msvcrt's process state, called the way startup
// code calls it, without a CRT of the program's own. __set_app_type,
// _commode's default and its data export, __lconv_init, __getmainargs'
// argc, argv and envp, the __initenv, __argv, _acmdln and __mb_cur_max
// data exports, _initterm, __dllonexit refusing a table that ends before
// it begins (its registrations are in msvcrt_selfcheck), malloc, calloc,
// realloc and free (zero-size requests, failures, and ENOMEM from malloc
// and calloc; realloc's is in msvcrt_selfcheck), errno and
// doserrno per thread and apart from ucrtbase's, atexit and _onexit run
// last in, first out by _cexit and not by _c_exit, _lock/_unlock:
// recursion, two lock numbers that do not block each other, and one that
// blocks another thread until it is released, and the stateless strings
// and memory: strlen, strcmp and strncmp (the sign: equal, less, greater,
// bytes above 0x7F unsigned), strchr and strrchr (the terminator counts),
// memset (the fill, its byte conversion, and its result), memcpy and
// memmove (overlapping both ways). It ends in
// _amsg_exit, whose exit code is 255 and which runs no exit function. Only
// stdout and the exit code are compared: the runtime error report goes to
// stderr.
// Threads the CRT did not create, and exit, are in msvcrt_threads.

#include "k32.h"

typedef struct {
    int newmode;
} startupinfo;
typedef int(__cdecl *onexit_t)(void);
typedef void(__cdecl *pvfv_t)(void);
typedef int *(__cdecl *errno_fn)(void);

__declspec(dllimport) void __cdecl __set_app_type(int);
__declspec(dllimport) int __cdecl __getmainargs(int *, char ***, char ***, int, startupinfo *);
__declspec(dllimport) int __cdecl __lconv_init(void);
__declspec(dllimport) onexit_t __cdecl __dllonexit(onexit_t, onexit_t **, onexit_t **);
__declspec(dllimport) void __cdecl _amsg_exit(int);
__declspec(dllimport) void __cdecl _lock(int);
__declspec(dllimport) void __cdecl _unlock(int);
__declspec(dllimport) extern char **__initenv;
__declspec(dllimport) extern int _commode;
#undef __argv // a call to __p___argv in mingw's stdlib.h
__declspec(dllimport) extern char **__argv;
__declspec(dllimport) extern char *_acmdln;
#undef __mb_cur_max // as __argv
__declspec(dllimport) extern int __mb_cur_max;
// malloc, calloc, realloc, free, atexit and _onexit are declared by
// <windows.h>'s <stdlib.h>, without dllimport: they bind to
// libmsvcrt_state.a's import thunks.
__declspec(dllimport) void __cdecl _initterm(pvfv_t *, pvfv_t *);
__declspec(dllimport) int *__cdecl _errno(void);
__declspec(dllimport) unsigned long *__cdecl __doserrno(void);
__declspec(dllimport) void __cdecl _cexit(void);
__declspec(dllimport) void __cdecl _c_exit(void);

#define ENOMEM 12
#define HUGE_SIZE ((size_t)-1 / 2 - 0xFFFF)
#define EXIT_LOCK1 8
#define OTHER_LOCK 13

static int __cdecl f1(void) { return 1; }
static int __cdecl f2(void) { return 2; }

static int starts_with(const char *s, const char *prefix) {
    while (*prefix)
        if (*s++ != *prefix++)
            return 0;
    return 1;
}

static int ends_with_ci(const char *s, const char *suffix) {
    int n = 0, m = 0;
    while (s[n])
        n++;
    while (suffix[m])
        m++;
    if (n < m)
        return 0;
    for (int i = 0; i < m; i++) {
        char a = s[n - m + i], b = suffix[i];
        if (a >= 'A' && a <= 'Z')
            a += 32;
        if (a != b)
            return 0;
    }
    return 1;
}

static void commode(HMODULE crt) {
    out("commode ");
    dec(_commode);
    out("\n");
    int *exported = (int *)GetProcAddress(crt, "_commode");
    check("commode export is the imported variable", exported == &_commode);
    _commode = 0x4000;
    check("commode write visible through the export", *exported == 0x4000);
    _commode = 0;
}

static void mainargs(HMODULE crt) {
    startupinfo si = {0};
    int argc = -1;
    char **argv = 0, **envp = 0;
    out("getmainargs ");
    dec(__getmainargs(&argc, &argv, &envp, 0, &si));
    out("\nargc ");
    dec(argc);
    out("\n");
    check("argv0 names the program", argc > 0 && ends_with_ci(argv[0], "msvcrt_state.exe"));
    for (int i = 1; i < argc; i++) {
        char label[] = "argv[0]";
        label[5] = '0' + i;
        str(label, argv[i]);
    }
    check("argv[argc] is NULL", argv[argc] == 0);

    int n = 0, equals = 0;
    const char *user = 0;
    for (char **e = envp; *e; e++, n++) {
        if (**e == '=')
            equals++;
        if (starts_with(*e, "USERNAME="))
            user = *e;
    }
    check("envp has entries", n > 0);
    out("envp entries starting with = ");
    dec(equals);
    out("\n");
    str("envp USERNAME", user ? user : "(none)");

    // The OS block's strings, without the `=` ones, in order.
    char *block = GetEnvironmentStringsA();
    int k = 0, match = 1;
    for (char *s = block; *s;) {
        int len = 0;
        while (s[len])
            len++;
        if (*s != '=') {
            if (k >= n || !same(envp[k], s))
                match = 0;
            k++;
        }
        s += len + 1;
    }
    FreeEnvironmentStringsA(block);
    check("envp is the environment without = entries", match && k == n);

    int argc2 = -1;
    char **argv2 = 0, **envp2 = 0;
    int r = __getmainargs(&argc2, &argv2, &envp2, 0, &si);
    int again = r == 0 && argc2 == argc && envp2 == envp;
    for (int i = 0; again && i < argc; i++)
        again = same(argv2[i], argv[i]);
    check("second call gives the same arguments and environment", again);

    char ***exported = (char ***)GetProcAddress(crt, "__initenv");
    check("initenv export is the imported variable", exported == &__initenv);
    __initenv = envp;
    check("initenv holds envp after startup stores it", *exported == envp);

    char ***argv_export = (char ***)GetProcAddress(crt, "__argv");
    check("argv export is the imported variable", argv_export == &__argv);
    check("argv export holds the table getmainargs returned last", __argv == argv2);
}

// The other data exports: the command line and the C locale's
// __mb_cur_max.
static void data(HMODULE crt) {
    char **acmdln = (char **)GetProcAddress(crt, "_acmdln");
    check("acmdln export is the imported variable", acmdln == &_acmdln);
    check("acmdln is the command line", _acmdln && same(_acmdln, GetCommandLineA()));
    int *mb = (int *)GetProcAddress(crt, "__mb_cur_max");
    check("mb_cur_max export is the imported variable", mb == &__mb_cur_max);
    out("mb_cur_max ");
    dec(__mb_cur_max);
    out("\n");
}

static void __cdecl init1(void) { out("init 1\n"); }
static void __cdecl init2(void) { out("init 2\n"); }

static void initterm(void) {
    pvfv_t table[3] = {init1, 0, init2};
    out("initterm\n");
    _initterm(table, table + 3);
    out("initterm empty\n");
    _initterm(table, table);
    out("initterm last before first\n");
    _initterm(table + 3, table);
    out("initterm done\n");
}

static int filled(const unsigned char *p, int n, int seed) {
    for (int i = 0; i < n; i++)
        if (p[i] != (unsigned char)(seed + i))
            return 0;
    return 1;
}

static void fill(unsigned char *p, int n, int seed) {
    for (int i = 0; i < n; i++)
        p[i] = (unsigned char)(seed + i);
}

// Which heap the blocks are in is not compared: the pinned Wine's msvcrt
// has a heap of its own, and D115 puts ours in the process heap.
static void allocation(void) {
    void *z1 = malloc(0), *z2 = malloc(0);
    check("malloc(0) returns a block", z1 != 0);
    check("two malloc(0) blocks differ", z1 != z2 && z2 != 0);
    void *c0 = calloc(0, 4);
    check("calloc(0, 4) returns a block", c0 != 0);
    free(z1);
    free(z2);
    free(c0);
    free(0);
    check("free(NULL) returns", 1);

    unsigned char *p = malloc(100);
    check("malloc(100) returns a block", p != 0);
    fill(p, 100, 3);
    unsigned char *q = realloc(p, 5000);
    check("realloc grows the block", q != 0);
    check("realloc keeps the contents", q && filled(q, 100, 3));
    fill(q + 4900, 100, 5);
    p = q;

    int *c = calloc(64, 4);
    int zero = c != 0;
    for (int i = 0; zero && i < 64; i++)
        zero = c[i] == 0;
    check("calloc zeroes the block", zero);
    free(c);

    // Its errno (ENOMEM on Windows, unset by the pinned Wine) is in
    // msvcrt_selfcheck.
    check("realloc to a huge size fails", realloc(p, HUGE_SIZE) == 0);
    check("realloc failure leaves the block", filled(p, 100, 3) && filled(p + 4900, 100, 5));
    check("realloc(block, 0) returns NULL", realloc(p, 0) == 0);

    void *r = realloc(0, 10);
    check("realloc(NULL, 10) allocates", r != 0);
    free(r);

    *_errno() = 0;
    check("malloc of a huge size fails", malloc(HUGE_SIZE) == 0);
    out("malloc failure errno ");
    dec(*_errno());
    out("\n");
    *_errno() = 0;
    check("calloc with an overflowing product fails", calloc((size_t)1 << (4 * sizeof(size_t) + 1), (size_t)1 << (4 * sizeof(size_t) + 1)) == 0);
    out("calloc overflow errno ");
    dec(*_errno());
    out("\n");
}

static int *volatile thread_errno;
static volatile int thread_initial = -1, thread_doserrno = -1;

static DWORD WINAPI errno_thread(LPVOID unused) {
    (void)unused;
    thread_errno = _errno();
    thread_initial = *thread_errno;
    thread_doserrno = (int)*__doserrno();
    *_errno() = 11;
    return 0;
}

static void errors(void) {
    int *e = _errno();
    check("errno has one address per thread", e == _errno() && e != 0);
    check("doserrno is apart from errno", (void *)__doserrno() != (void *)e);
    *e = 5;
    *__doserrno() = 6;
    SetLastError(4321);
    int *again = _errno();
    check("errno lookup keeps the last error", GetLastError() == 4321 && again == e);

    HANDLE t = CreateThread(0, 0, errno_thread, 0, 0, 0);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    check("another thread has its own errno", thread_errno != e);
    out("other thread starts with errno ");
    dec(thread_initial);
    out(" doserrno ");
    dec(thread_doserrno);
    out("\n");
    check("its errno does not change this thread's", *_errno() == 5 && *__doserrno() == 6);

    HMODULE ucrt = LoadLibraryA("ucrtbase.dll");
    errno_fn ucrt_errno = ucrt ? (errno_fn)GetProcAddress(ucrt, "_errno") : 0;
    check("ucrtbase loaded beside msvcrt", ucrt_errno != 0);
    if (!ucrt_errno)
        return;
    check("ucrtbase's errno is another variable", ucrt_errno() != _errno());
    *_errno() = 7;
    *ucrt_errno() = 9;
    out("errno msvcrt ");
    dec(*_errno());
    out(" ucrtbase ");
    dec(*ucrt_errno());
    out("\n");
    *ucrt_errno() = 0;
    malloc(HUGE_SIZE);
    out("after msvcrt's malloc fails: errno msvcrt ");
    dec(*_errno());
    out(" ucrtbase ");
    dec(*ucrt_errno());
    out("\n");
}

static void __cdecl exit_a(void) { out("atexit a\n"); }
static int __cdecl exit_b(void) {
    out("onexit b\n");
    return 0;
}
static void __cdecl exit_c(void) { out("atexit c\n"); }
static void __cdecl exit_d(void) { out("atexit d\n"); }

// _cexit runs the table last in, first out and returns; _c_exit runs
// nothing. exit_d stays registered: _amsg_exit must not run it.
static void exits(void) {
    check("atexit returns 0", atexit(exit_a) == 0);
    check("onexit returns the function", _onexit(exit_b) == exit_b);
    check("atexit again returns 0", atexit(exit_c) == 0);
    out("cexit\n");
    _cexit();
    out("cexit returned\n");
    atexit(exit_d);
    _c_exit();
    out("c_exit returned\n");
}

// Registrations that succeed need a table msvcrt can grow: on Windows a
// process-heap block (D115), which the pinned Wine's msvcrt refuses, so
// they are checked in msvcrt_selfcheck (D49). Both refuse a table whose
// end is before its begin.
static void dllonexit(void) {
    HANDLE heap = GetProcessHeap();
    onexit_t *table = HeapAlloc(heap, 0, 4 * sizeof(onexit_t));
    table[0] = f1;
    onexit_t *begin = table + 1, *end = table;
    check("end before begin returns NULL", __dllonexit(f2, &begin, &end) == 0);
    check("end before begin leaves the table", begin == table + 1 && end == table && table[0] == f1);
    HeapFree(heap, 0, table);
}

static HANDLE other_taken;
static volatile LONG got_exit_lock;

static DWORD WINAPI locker(LPVOID unused) {
    (void)unused;
    _lock(OTHER_LOCK);
    SetEvent(other_taken);
    _lock(EXIT_LOCK1);
    InterlockedExchange(&got_exit_lock, 1);
    _unlock(EXIT_LOCK1);
    _unlock(OTHER_LOCK);
    return 0;
}

static void locks(void) {
    _lock(EXIT_LOCK1);
    _lock(EXIT_LOCK1);
    _unlock(EXIT_LOCK1);
    check("lock taken twice and released once", 1);
    other_taken = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, locker, 0, 0, 0);
    check("another lock number is free while the first is held",
          WaitForSingleObject(other_taken, 10000) == WAIT_OBJECT_0);
    Sleep(200);
    check("the held lock number blocks the other thread", InterlockedCompareExchange(&got_exit_lock, 0, 0) == 0);
    _unlock(EXIT_LOCK1);
    check("the other thread finishes after the release", WaitForSingleObject(t, 10000) == WAIT_OBJECT_0);
    check("the other thread took the released lock", InterlockedCompareExchange(&got_exit_lock, 0, 0) == 1);
    _lock(OTHER_LOCK);
    _unlock(OTHER_LOCK);
    check("the second lock number is free again", 1);
    CloseHandle(t);
    CloseHandle(other_taken);
}

static int sign(int v) { return v < 0 ? -1 : v > 0; }

static void strings(void) {
    // These come from <windows.h>'s <string.h>; with -fno-builtin they are
    // calls, bound to libmsvcrt_state.a's thunks.
    static const char empty[] = "", hello[] = "hello", path[] = "a/b/c";
    out("strlen empty ");
    dec((long long)strlen(empty));
    out("\nstrlen hello ");
    dec((long long)strlen(hello));
    out("\nstrcmp equal ");
    dec(sign(strcmp("abc", "abc")));
    out("\nstrcmp less ");
    dec(sign(strcmp("abc", "abd")));
    out("\nstrcmp greater ");
    dec(sign(strcmp("abd", "abc")));
    out("\nstrcmp prefix is less ");
    dec(sign(strcmp("ab", "abc")));
    out("\nstrcmp empty is less ");
    dec(sign(strcmp(empty, "a")));
    out("\nstrcmp byte 0x80 is greater than 'a' ");
    dec(sign(strcmp("\x80", "a")));
    out("\nstrncmp equal in the first 3 ");
    dec(sign(strncmp("abcx", "abcy", 3)));
    out("\nstrncmp less in the first 4 ");
    dec(sign(strncmp("abcx", "abcy", 4)));
    out("\nstrncmp stops at the terminator ");
    dec(sign(strncmp("ab", "ab", 10)));
    volatile size_t none = 0;
    out("\nstrncmp of 0 bytes ");
    dec(sign(strncmp("a", "b", none)));
    out("\nstrncmp byte 0x80 is greater than 'a' ");
    dec(sign(strncmp("\x80", "a", 1)));
    out("\nstrchr offset ");
    dec(strchr(path, '/') - path);
    out("\nstrrchr offset ");
    dec(strrchr(path, '/') - path);
    out("\nstrchr of the terminator offset ");
    dec(strchr(path, 0) - path);
    out("\nstrrchr of the terminator offset ");
    dec(strrchr(path, 0) - path);
    out("\nstrchr takes c as a char, offset ");
    dec(strchr(path, 0x100 + 'b') - path);
    out("\n");
    check("strchr of a missing byte is NULL", strchr(path, 'z') == 0);
    check("strrchr of a missing byte is NULL", strrchr(path, 'z') == 0);
    char buf[9] = "abcdefgh";
    check("memset returns its destination", memset(buf + 2, 0x141, 3) == buf + 2);
    out("memset fill \"");
    out(buf);
    out("\"\n");
    check("memset of 0 bytes returns its destination", memset(buf, 'z', none) == buf);
    out("memset of 0 bytes \"");
    out(buf);
    out("\"\n");
    check("memcpy returns its destination", memcpy(buf, "xyz", 3) == buf);
    out("memcpy \"");
    out(buf);
    out("\"\n");
    char m[9] = "01234567";
    check("memmove returns its destination", memmove(m + 2, m, 5) == m + 2);
    out("memmove forward over itself \"");
    out(m);
    out("\"\n");
    memmove(m, m + 3, 5);
    out("memmove backward over itself \"");
    out(m);
    out("\"\n");
}

void entry(void) {
    __set_app_type(1); // _CONSOLE_APP: _amsg_exit reports on the console
    HMODULE crt = GetModuleHandleA("msvcrt.dll");
    check("msvcrt loaded", crt != 0);
    commode(crt);
    out("lconv_init ");
    dec(__lconv_init());
    out("\n");
    mainargs(crt);
    data(crt);
    initterm();
    dllonexit();
    allocation();
    errors();
    exits();
    locks();
    strings();
    out("amsg_exit\n");
    _amsg_exit(8);
    out("amsg_exit returned\n");
    ExitProcess(1);
}
