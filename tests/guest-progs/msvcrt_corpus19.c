// level: kernel32-only
// link: msvcrt_state msvcrt_corpus19
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables
//
// M8b Task 19 (D178): the msvcrt exports lua54, lz4 and zstd reached as
// first blockers: setjmp/longjmp through ntdll, the string and character
// functions, rand, qsort and bsearch, clock, signal, _beginthreadex and
// calendar time with strftime. Prints one line per check. Where the
// oracle differs from Microsoft's documentation, the check is in
// msvcrt_corpus19_windows (D49).

#include "k32.h"

typedef struct {
    int tm_sec, tm_min, tm_hour, tm_mday, tm_mon, tm_year, tm_wday, tm_yday, tm_isdst;
} tm_t;
typedef unsigned long long jmp_t[32] __attribute__((aligned(16)));

// Each import under a private name (asm label), so the UCRT-targeting
// headers' own declarations and macros cannot interfere.
#define IMP(ret, name, args) __declspec(dllimport) ret __cdecl m_##name args __asm__(CSYM(#name))
IMP(int, _setjmp, (jmp_t, void *));
__declspec(dllimport) __attribute__((noreturn)) void __cdecl m_longjmp(jmp_t, int) __asm__(CSYM("longjmp"));
IMP(void *, memchr, (const void *, int, size_t));
IMP(int, memcmp, (const void *, const void *, size_t));
IMP(char *, strcpy, (char *, const char *));
IMP(char *, strcat, (char *, const char *));
IMP(char *, strncpy, (char *, const char *, size_t));
IMP(char *, strstr, (const char *, const char *));
IMP(size_t, strspn, (const char *, const char *));
IMP(size_t, strcspn, (const char *, const char *));
IMP(char *, strpbrk, (const char *, const char *));
IMP(int, strcoll, (const char *, const char *));
IMP(char *, _strdup, (const char *));
IMP(void, free, (void *));
IMP(size_t, wcslen, (const wchar_t *));
IMP(int, wcscmp, (const wchar_t *, const wchar_t *));
IMP(int, wcsncmp, (const wchar_t *, const wchar_t *, size_t));
IMP(wchar_t *, wcscpy, (wchar_t *, const wchar_t *));
IMP(wchar_t *, wcsstr, (const wchar_t *, const wchar_t *));
IMP(char *, strerror, (int));
IMP(int, isalpha, (int));
IMP(int, isupper, (int));
IMP(int, islower, (int));
IMP(int, isdigit, (int));
IMP(int, isxdigit, (int));
IMP(int, isspace, (int));
IMP(int, ispunct, (int));
IMP(int, isalnum, (int));
IMP(int, isprint, (int));
IMP(int, isgraph, (int));
IMP(int, iscntrl, (int));
IMP(int, tolower, (int));
IMP(int, toupper, (int));
IMP(int, rand, (void));
IMP(void, srand, (unsigned));
IMP(void, qsort, (void *, size_t, size_t, int(__cdecl *)(const void *, const void *)));
IMP(void *, bsearch, (const void *, const void *, size_t, size_t, int(__cdecl *)(const void *, const void *)));
IMP(long, clock, (void));
IMP(void *, signal, (int, void *));
IMP(uintptr_t, _beginthreadex, (void *, unsigned, unsigned(__stdcall *)(void *), void *, unsigned, unsigned *));
IMP(tm_t *, _gmtime64, (const long long *));
IMP(tm_t *, _localtime64, (const long long *));
IMP(long long, _mktime64, (tm_t *));
IMP(size_t, strftime, (char *, size_t, const char *, const tm_t *));
IMP(void, _tzset, (void));
IMP(int *, _errno, (void));
__declspec(dllimport) extern long m_timezone __asm__(CSYM("_timezone"));

static jmp_t env;
static int depth;
static void __attribute__((noinline)) jump(int v) {
    depth++;
    m_longjmp(env, v);
}

static int __cdecl cmp_int(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    return x < y ? -1 : x > y;
}
static unsigned __stdcall worker(void *arg) { return 40u + (unsigned)(uintptr_t)arg; }
static void __cdecl on_int(int sig) { (void)sig; }

static void show_tm(const char *label, const tm_t *t) {
    out(label);
    if (!t) {
        out(" NULL\n");
        return;
    }
    out(" ");
    dec(t->tm_year + 1900), out("-"), dec(t->tm_mon + 1), out("-"), dec(t->tm_mday), out(" ");
    dec(t->tm_hour), out(":"), dec(t->tm_min), out(":"), dec(t->tm_sec), out(" wday "), dec(t->tm_wday);
    out(" yday "), dec(t->tm_yday), out(" dst "), dec(t->tm_isdst), out("\n");
}

void entry(void) {
    volatile int jumped = 0;
    int r = m__setjmp(env, __builtin_frame_address(0));
    if (r == 0) {
        jumped = 1;
        jump(5);
    }
    out("setjmp returns ");
    dec(r);
    out(" after ");
    dec(jumped + depth);
    out("\n");

    const char *s = "hello, world";
    char buf[64];
    check("memchr", (const char *)m_memchr(s, 'w', 12) == s + 7 && m_memchr(s, 'z', 12) == NULL);
    check("memcmp", m_memcmp("abc", "abd", 3) < 0 && m_memcmp("abc", "abc", 3) == 0);
    m_strcpy(buf, "ab");
    m_strcat(buf, "cd");
    str("strcpy strcat", buf);
    m_strncpy(buf, "xy", 5);
    check("strncpy pads", buf[0] == 'x' && buf[2] == 0 && buf[4] == 0);
    check("strstr", m_strstr(s, "world") == s + 7 && m_strstr(s, "") == s && m_strstr(s, "xyz") == NULL);
    show("strspn", m_strspn("aabbc", "ab"));
    show("strcspn", m_strcspn("hello", "lo"));
    check("strpbrk", m_strpbrk(s, "ow") == s + 4 && m_strpbrk(s, "XYZ") == NULL);
    check("strcoll", m_strcoll("a", "b") < 0 && m_strcoll("b", "b") == 0);
    char *d = m__strdup("dup");
    check("_strdup", d && same(d, "dup"));
    m_free(d);
    show("wcslen", m_wcslen(L"wide"));
    check("wcscmp", m_wcscmp(L"ab", L"ac") < 0 && m_wcscmp(L"ab", L"ab") == 0 && m_wcsncmp(L"abX", L"abY", 2) == 0);
    wchar_t w[8];
    m_wcscpy(w, L"wxyz");
    check("wcscpy wcsstr", m_wcsstr(w, L"yz") == w + 2 && m_wcsstr(w, L"q") == 0);
    str("strerror 2", m_strerror(2));
    int classes[] = {'A', 'z', '5', ' ', '\t', '!', 0x7f, 0xe9};
    for (unsigned i = 0; i < 8; i++) {
        int c = classes[i];
        unsigned m = !!m_isalpha(c) | !!m_isupper(c) << 1 | !!m_islower(c) << 2 | !!m_isdigit(c) << 3 | !!m_isxdigit(c) << 4 |
                     !!m_isspace(c) << 5 | !!m_ispunct(c) << 6 | !!m_isalnum(c) << 7 | !!m_isprint(c) << 8 | !!m_isgraph(c) << 9 |
                     !!m_iscntrl(c) << 10;
        out("class ");
        hex((unsigned)c);
        out(" ");
        hex(m);
        out("\n");
    }
    show("tolower", (unsigned)m_tolower('Q') << 8 | (unsigned)m_tolower('5'));
    show("toupper", (unsigned)m_toupper('q') << 8 | (unsigned)m_toupper('#'));

    m_srand(1);
    int a = m_rand(), b = m_rand(), c = m_rand();
    out("rand "), dec(a), out(" "), dec(b), out(" "), dec(c), out("\n");
    int nums[] = {5, -3, 9, 0, 2, 7, -8};
    m_qsort(nums, 7, sizeof nums[0], cmp_int);
    out("qsort");
    for (int i = 0; i < 7; i++) out(" "), dec(nums[i]);
    out("\n");
    int key = 7, miss = 4;
    int *hit = m_bsearch(&key, nums, 7, sizeof nums[0], cmp_int);
    check("bsearch", hit && *hit == 7 && m_bsearch(&miss, nums, 7, sizeof nums[0], cmp_int) == NULL);
    long c0 = m_clock();
    Sleep(30);
    long c1 = m_clock();
    check("clock advances", c0 >= 0 && c1 - c0 >= 20 && c1 - c0 < 5000);
    check("signal", m_signal(2, (void *)on_int) == NULL && m_signal(2, NULL) == (void *)on_int);
    *m__errno() = 0;
    check("signal bad", m_signal(99, NULL) == (void *)-1);

    unsigned tid = 0;
    HANDLE t = (HANDLE)m__beginthreadex(NULL, 0, worker, (void *)2, 0, &tid);
    DWORD code = 0;
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    check("_beginthreadex", tid != 0);
    show("thread exit", code);

    long long when = 795184889;
    show_tm("gmtime", m__gmtime64(&when));
    // A time shortly before 1970 is no error on Windows, unlike under Wine (native
    // run 52106714478, D1418): m11_b_p19_time checks it.
    m__tzset();
    show("timezone", (unsigned long long)m_timezone);
    show_tm("localtime", m__localtime64(&when));
    tm_t in = {0, 0, 25, 30, 1, 100, 0, 0, -1};
    long long m = m__mktime64(&in);
    out("mktime "), dec(m), out("\n");
    show_tm("normalized", &in);
    size_t n = m_strftime(buf, sizeof buf, "%a %b %d %H:%M:%S %Y %j %p %%", m__gmtime64(&when));
    out("strftime "), dec((long long)n), out(" ["), out(buf), out("]\n");
    show("strftime small", m_strftime(buf, 4, "%Y", m__gmtime64(&when)));
    ExitProcess(0);
}
