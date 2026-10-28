// level: kernel32-only
// link: msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 07 (D118): msvcrt's startup state, called the way startup code
// calls it, without a CRT of the program's own. __set_app_type,
// _commode's default and its data export, __lconv_init, __getmainargs'
// argc, argv and envp, the __initenv data export the startup code stores
// envp in, __dllonexit refusing a table that ends before it begins (its
// registrations are in msvcrt_selfcheck), and
// _lock/_unlock: recursion, two lock numbers that do not block each
// other, and one that blocks another thread until it is released. It
// ends in _amsg_exit, whose exit code is 255. Only stdout and the exit
// code are compared: the runtime error report goes to stderr.

#include "k32.h"

typedef struct {
    int newmode;
} startupinfo;
typedef int(__cdecl *onexit_t)(void);

__declspec(dllimport) void __cdecl __set_app_type(int);
__declspec(dllimport) int __cdecl __getmainargs(int *, char ***, char ***, int, startupinfo *);
__declspec(dllimport) int __cdecl __lconv_init(void);
__declspec(dllimport) onexit_t __cdecl __dllonexit(onexit_t, onexit_t **, onexit_t **);
__declspec(dllimport) void __cdecl _amsg_exit(int);
__declspec(dllimport) void __cdecl _lock(int);
__declspec(dllimport) void __cdecl _unlock(int);
__declspec(dllimport) extern char **__initenv;
__declspec(dllimport) extern int _commode;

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

void entry(void) {
    __set_app_type(1); // _CONSOLE_APP: _amsg_exit reports on the console
    HMODULE crt = GetModuleHandleA("msvcrt.dll");
    check("msvcrt loaded", crt != 0);
    commode(crt);
    out("lconv_init ");
    dec(__lconv_init());
    out("\n");
    mainargs(crt);
    dllonexit();
    locks();
    out("amsg_exit\n");
    _amsg_exit(8);
    out("amsg_exit returned\n");
    ExitProcess(1);
}
