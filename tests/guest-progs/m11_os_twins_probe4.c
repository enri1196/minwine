// level: kernel32-only
// cflags: -fno-builtin
//
// Observation (D1461): the errors of seven of ucrtbase's functions and of their
// OS-mode twins, whose invalid-parameter handler or errno m11_os_twins.c expected
// by analogy with their neighbours. Each line: what the call gives, then for the
// application's state and for the OS state the handler's calls, errno and
// _doserrno. 77 is what stood there before.

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef __INTPTR_TYPE__ intptr_t;
typedef void *HANDLE;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);

static HANDLE crt;

static void out(const char *s) {
    DWORD n = 0, written;
    while (s[n])
        n++;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void number(long v) {
    char digits[12];
    int i = 11;
    unsigned long u = v < 0 ? 0ul - (unsigned long)v : (unsigned long)v;
    digits[11] = 0;
    do
        digits[--i] = (char)('0' + u % 10);
    while (u /= 10);
    if (v < 0)
        digits[--i] = '-';
    out(" ");
    out(digits + i);
}

static int hits[2];

static void __cdecl app_handler(const void *a, const void *b, const void *c, unsigned d, __UINTPTR_TYPE__ e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    hits[0]++;
}

static void __cdecl os_handler(const void *a, const void *b, const void *c, unsigned d, __UINTPTR_TYPE__ e) {
    (void)a, (void)b, (void)c, (void)d, (void)e;
    hits[1]++;
}

static int *(__cdecl *errno_of[2])(void);
static int(__cdecl *get_dos[2])(DWORD *);
static int(__cdecl *set_dos[2])(DWORD);

static void begin(void) {
    for (int i = 0; i < 2; i++) {
        *errno_of[i]() = 77;
        set_dos[i](77);
        hits[i] = 0;
    }
}

static void end(int twin, const char *name, const char *args, long result) {
    out(twin ? "_o_" : "");
    out(name);
    out(args);
    out(" gives");
    number(result);
    for (int i = 0; i < 2; i++) {
        DWORD dos = 0;
        int e = *errno_of[i]();
        get_dos[i](&dos);
        out(i ? ", os" : ", app");
        number(hits[i]);
        number(e);
        number((long)dos);
    }
    out("\n");
}

/// The function `name`, or its twin.
static void *find(int twin, const char *name) {
    char full[40] = "_o_";
    int n = twin ? 3 : 0;
    while ((full[n++] = *name++))
        ;
    return GetProcAddress(crt, full);
}

#define CALL(name, args, type, ...) \
    do { \
        int(__cdecl *f) type = find(twin, name); \
        if (!f) { \
            out(twin ? "_o_" : ""); \
            out(name " missing\n"); \
        } else { \
            begin(); \
            long result = f(__VA_ARGS__); \
            end(twin, name, args, result); \
        } \
    } while (0)

void entry(void) {
    crt = LoadLibraryA("ucrtbase.dll");
    for (int twin = 0; twin < 2; twin++) {
        errno_of[twin] = find(twin, "_errno");
        get_dos[twin] = find(twin, "_get_doserrno");
        set_dos[twin] = find(twin, "_set_doserrno");
        void *(__cdecl *set)(void *) = find(twin, "_set_thread_local_invalid_parameter_handler");
        set(twin ? (void *)os_handler : (void *)app_handler);
    }
    for (int twin = 0; twin < 2; twin++) {
        int r = 5;
        size_t n = 5;
        char small[2] = "zz";
        void *(__cdecl *create)(int, const char *) = find(twin, "_create_locale");
        void *locale = create(0, "C");
        CALL("_putenv", "(\"MWOSE=twin\")", (const char *), "MWOSE=twin");
        CALL("getenv_s", "(&n, small, 2, \"MWOSE\")", (size_t *, char *, size_t, const char *), &n, small, 2, "MWOSE");
        CALL("_putenv", "(\"MWOSE=\")", (const char *), "MWOSE=");
        CALL("_putenv", "(\"MWOSX\")", (const char *), "MWOSX");
        CALL("_putenv", "(\"=x\")", (const char *), "=x");
        CALL("_putenv", "(NULL)", (const char *), 0);
        CALL("_putenv_s", "(\"\", \"x\")", (const char *, const char *), "", "x");
        CALL("_putenv_s", "(\"A=B\", \"x\")", (const char *, const char *), "A=B", "x");
        CALL("_wputenv", "(L\"MWOSX\")", (const WCHAR *), L"MWOSX");
        CALL("_wputenv", "(L\"=x\")", (const WCHAR *), L"=x");
        CALL("_wputenv", "(NULL)", (const WCHAR *), 0);
        CALL("_wputenv_s", "(L\"\", L\"x\")", (const WCHAR *, const WCHAR *), L"", L"x");
        CALL("_findclose", "(0)", (intptr_t), 0);
        CALL("_findclose", "(-1)", (intptr_t), -1);
        CALL("wctomb_s", "(&r, NULL, 4, 'a')", (int *, char *, size_t, WCHAR), &r, 0, 4, 'a');
        CALL("wctomb_s", "(&r, small, 0, 'a')", (int *, char *, size_t, WCHAR), &r, small, 0, 'a');
        CALL("_wctomb_s_l", "(&r, NULL, 4, 'a', locale)", (int *, char *, size_t, WCHAR, void *), &r, 0, 4, 'a',
             locale);
    }
    out("done\n");
    ExitProcess(0);
}
