// level: crt
//
// M11 (D1271): what ucrtbase lacked, where Wine's is a stub, leaves the
// answer to a file system's state or does otherwise than Microsoft Learn, so
// there is no golden (tests/conformance/m11_b_p01_ucrt_learn). Each line
// names a value, what minwine gave and what the contract says; the exit code
// counts the differences. Not confirmed: in native run 51923981536 the program
// ended in an access violation with its output still in the buffer (D1402).
//
//   c16.*, c32.*  c16rtomb, c32rtomb: UTF-8, a pair in two calls, EILSEQ, and
//                 the initial state after a NULL buffer or a null character
//   text.*        __wcserror_s, __wcsncnt, _iswcsym_l, _isblank_l of a tab,
//                 _strnset's result
//   temp.*        tmpnam, _wtmpnam, _tempnam, _wtempnam: which directory, and
//                 the root when both named ones are missing (D1272, D1463)
//   heap.*        _heapwalk finds a block and ends
//   mode.*        _set_error_mode's bad argument
//   signal.*      __pxcptinfoptrs while a signal handler runs
//   unexpected.*  the handler runs; without one _get_unexpected still gives one
//                 (native run 51923981536, m11_b_p01_ucrt-stdout.txt)
//   forward.*     setjmp and _local_unwind are ntdll's, the second 64-bit only
//
// Prints values and comparisons, never an address.
#define MODULE L"ucrtbase.dll"
#include <stddef.h>
typedef struct {
    unsigned long value;
    unsigned short byte, state;
} State;
typedef struct {
    int *entry;
    size_t size;
    int used;
} HeapInfo;
#define FUNCTIONS \
    X(size_t, c16rtomb, (char *, unsigned short, State *)) \
    X(size_t, c32rtomb, (char *, unsigned, State *)) \
    X(int, __wcserror_s, (wchar_t *, size_t, const wchar_t *)) \
    X(size_t, __wcsncnt, (const wchar_t *, size_t)) \
    X(int, _iswcsym_l, (wint_t, void *)) \
    X(int, _iswcsymf_l, (wint_t, void *)) \
    X(int, _isblank_l, (int, void *)) \
    X(int, _iswblank_l, (wint_t, void *)) \
    X(char *, _strnset, (char *, int, size_t)) \
    X(char *, tmpnam, (char *)) \
    X(wchar_t *, _wtmpnam, (wchar_t *)) \
    X(char *, _tempnam, (const char *, const char *)) \
    X(wchar_t *, _wtempnam, (const wchar_t *, const wchar_t *)) \
    X(int, _putenv, (const char *)) \
    X(int, _heapwalk, (HeapInfo *)) \
    X(void *, malloc, (size_t)) \
    X(void, free, (void *)) \
    X(int, _set_error_mode, (int)) \
    X(void *, signal, (int, void *)) \
    X(int, _seh_filter_exe, (unsigned long, EXCEPTION_POINTERS *)) \
    X(void **, __pxcptinfoptrs, (void)) \
    X(void *, set_unexpected, (void *)) \
    X(void *, _get_unexpected, (void)) \
    X(void, unexpected, (void)) \
    X(int *, _errno, (void)) \
    X(void *, _set_invalid_parameter_handler, (void *))
#include "m11_b_p01.h"

static int failures, invalid;

static void check(const char *name, long long got, long long want) {
    int ok = got == want;
    printf("%s: %lld %s", name, got, ok ? "ok\n" : "FAIL");
    if (!ok)
        printf(" (want %lld)\n", want);
    failures += !ok;
}

static void text(const char *name, const char *got, const char *want) {
    int ok = !strcmp(got, want);
    printf("%s: [%s] %s", name, got, ok ? "ok\n" : "FAIL");
    if (!ok)
        printf(" (want [%s])\n", want);
    failures += !ok;
}

static void __cdecl on_invalid(const wchar_t *e, const wchar_t *f, const wchar_t *g, unsigned l, uintptr_t r) {
    invalid++;
}

static void convert(void) {
    State s = {0};
    char b[8];
    FILL(b);
    check("c16.ascii", p_c16rtomb(b, 'A', &s), 1);
    check("c16.three", p_c16rtomb(b, 0x20ac, &s), 3);
    text("c16.three_text", bytes(b, 4), "\\e2\\82\\ac#");
    FILL(b);
    check("c16.high", p_c16rtomb(b, 0xd83d, &s), 0);
    check("c16.high_unwritten", b[0], '#');
    check("c16.low", p_c16rtomb(b, 0xde00, &s), 4);
    text("c16.low_text", bytes(b, 5), "\\f0\\9f\\98\\80#");
    *p__errno() = 0;
    check("c16.lone_low", (int)p_c16rtomb(b, 0xde00, &s), -1);
    check("c16.lone_low_errno", *p__errno(), 42);
    check("c16.after", p_c16rtomb(b, 'B', &s), 1);
    check("c16.null", p_c16rtomb(NULL, 'B', &s), 1);
    // A NULL buffer stands for a null character, which is no second half: Learn
    // has it end the state, Windows refuses it (run 52106714478).
    check("c16.pending", p_c16rtomb(b, 0xd83d, &s), 0);
    *p__errno() = 0;
    check("c16.pending_null", (int)p_c16rtomb(NULL, 'B', &s), -1);
    check("c16.pending_null_errno", *p__errno(), 42);
    check("c16.pending_gone", p_c16rtomb(b, 'B', &s), 1);
    p_c16rtomb(b, 0xd83d, &s);
    FILL(b);
    check("c16.pending_nul_character", (int)p_c16rtomb(b, 0, &s), -1);
    text("c16.pending_nul_character_text", bytes(b, 2), "##");
    check("c16.pending_nul_gone", p_c16rtomb(b, 'B', &s), 1);
    // Without a state c32rtomb ended the process there: what follows has not run
    // on Windows.
    check("c32.two", p_c32rtomb(b, 0xe9, &s), 2);
    check("c32.four", p_c32rtomb(b, 0x1f600, &s), 4);
    text("c32.four_text", bytes(b, 4), "\\f0\\9f\\98\\80");
    *p__errno() = 0;
    check("c32.surrogate", (int)p_c32rtomb(b, 0xd800, &s), -1);
    check("c32.surrogate_errno", *p__errno(), 42);
    check("c32.too_large", (int)p_c32rtomb(b, 0x110000, &s), -1);
}

static void texts(void) {
    wchar_t w[64];
    char b[4] = "abc";
    // Without a newline (native run C14 of the typing work).
    *p__errno() = 2;
    check("text.error", p___wcserror_s(w, 64, L"open"), 0);
    text("text.error_text", units(w, (int)wcslen(w)), "open: No such file or directory");
    *p__errno() = 2;
    check("text.error_plain", p___wcserror_s(w, 64, NULL), 0);
    text("text.error_plain_text", units(w, (int)wcslen(w)), "No such file or directory");
    invalid = 0;
    check("text.error_null", p___wcserror_s(NULL, 64, NULL), 22);
    check("text.error_null_handler", invalid, 1);
    check("text.count", p___wcsncnt(L"abc", 2), 2);
    check("text.count_all", p___wcsncnt(L"abc", 9), 3);
    check("text.symbol", !!p__iswcsym_l('_', NULL) + !!p__iswcsym_l('7', NULL) + !!p__iswcsym_l('-', NULL), 2);
    check("text.symbol_first", !!p__iswcsymf_l('_', NULL) + !!p__iswcsymf_l('7', NULL), 1);
    int blanks = 0, wide_blanks = 0;
    for (int i = -1; i < 256; i++)
        blanks += p__isblank_l(i, NULL) ? i : 0;
    for (int i = 0; i < 128; i++)
        wide_blanks += p__iswblank_l((wint_t)i, NULL) ? i : 0;
    // Only `isblank` knows the tab (native run C17).
    check("text.blank", blanks, ' ');
    check("text.wide_blank", wide_blanks, '\t' + ' ');
    check("text.set_result", p__strnset(b, 'x', 2) == b, 1);
}

static void temporary(void) {
    char b[260], *a = p_tmpnam(NULL), *t;
    wchar_t w[260], *u;
    strcpy(b, a);
    check("temp.null", b[0] != 0 && GetFileAttributesA(b) == INVALID_FILE_ATTRIBUTES, 1);
    check("temp.again", strcmp(p_tmpnam(NULL), b) != 0, 1);
    check("temp.buffer", p_tmpnam(b) == b && strchr(b, '\\') != NULL, 1);
    u = p__wtmpnam(NULL);
    check("temp.wide", u && wcschr(u, '\\') != NULL, 1);
    check("temp.wide_buffer", p__wtmpnam(w) == w && wcschr(w, '\\') != NULL, 1);
    p__putenv("TMP=.");
    t = p__tempnam("C:\\windows", "pre");
    check("temp.tmp_first", t && !strncmp(t, ".\\pre", 5), 1);
    u = p__wtempnam(L"C:\\windows", L"pre");
    check("temp.tmp_first_wide", u && !wcsncmp(u, L".\\pre", 5), 1);
    check("temp.differ", t && u && strtoul(t + 5, NULL, 10) != wcstoul(u + 5, NULL, 10), 1);
    p_free(t);
    p_free(u);
    p__putenv("TMP=.\\no such directory");
    t = p__tempnam("C:\\windows\\", NULL);
    check("temp.dir_next", t && !strncmp(t, "C:\\windows\\", 11) && t[11] != '\\', 1);
    p_free(t);
    t = p__tempnam(NULL, "pre");
    check("temp.tmp_bad_no_dir", t && !strncmp(t, "\\pre", 4), 1);
    p_free(t);
    // Neither directory has to exist (native run C17).
    t = p__tempnam(".\\nor this", "pre");
    check("temp.both_bad", t && !strncmp(t, "\\pre", 4), 1);
    p_free(t);
    u = p__wtempnam(L".\\nor this", L"pre");
    check("temp.both_bad_wide", u && !wcsncmp(u, L"\\pre", 4), 1);
    p_free(u);
    p__putenv("TMP=");
    t = p__tempnam(".\\nor this", "pre");
    check("temp.no_tmp_bad_dir", t && !strncmp(t, "\\pre", 4), 1);
    p_free(t);
}

// 1 when the walk meets p in use, 0 when not; -100 - result if it fails.
static int walk(int *p, size_t size) {
    HeapInfo h = {0};
    int found = 0, r;
    while ((r = p__heapwalk(&h)) == -2)
        found |= h.entry == p && h.used == 1 && h.size >= size;
    return r == -5 ? found : -100 + r;
}

static void heap(void) {
    int *p = p_malloc(1234);
    check("heap.found", walk(p, 1234), 1);
    p_free(p);
    check("heap.freed", walk(p, 1234), 0);
}

static void *during;
static EXCEPTION_RECORD record = {.ExceptionCode = EXCEPTION_ACCESS_VIOLATION};
static CONTEXT context;
static EXCEPTION_POINTERS given = {&record, &context};

static void __cdecl on_signal(int s) {
    during = *p___pxcptinfoptrs();
}

static DWORD WINAPI set_in_thread(void *leave) {
    p_set_unexpected(leave);
    p_unexpected();
    return 1;
}

static void __cdecl leave(void) {
    ExitThread(7);
}

int main(void) {
    // So that a run that ends early shows how far it came.
    setvbuf(stdout, NULL, _IONBF, 0);
    load();
    if (missing)
        return 100;
    p__set_invalid_parameter_handler(on_invalid);
    convert();
    texts();
    temporary();
    heap();
    invalid = 0;
    *p__errno() = 0;
    check("mode.bad", p__set_error_mode(4), -1);
    check("mode.bad_errno", *p__errno(), 22);
    check("mode.bad_handler", invalid, 1);
    check("mode.unchanged", p__set_error_mode(3), 0);
    p_signal(11, on_signal);
    check("signal.filter", p__seh_filter_exe(EXCEPTION_ACCESS_VIOLATION, &given), -1);
    check("signal.during", during == &given, 1);
    check("signal.after", *p___pxcptinfoptrs() == NULL, 1);
    DWORD code = 0;
    HANDLE t = CreateThread(NULL, 0, set_in_thread, leave, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    check("unexpected.handler", code, 7);
    p_set_unexpected(NULL);
    check("unexpected.default", p__get_unexpected() != NULL, 1);
    HMODULE u = GetModuleHandleW(L"ucrtbase.dll"), n = GetModuleHandleW(L"ntdll.dll");
    check("forward.setjmp", GetProcAddress(u, "setjmp") == GetProcAddress(n, "_setjmp"), 1);
#ifdef _WIN64
    check("forward.unwind", GetProcAddress(u, "_local_unwind") == GetProcAddress(n, "_local_unwind"), 1);
#else
    check("forward.unwind", GetProcAddress(u, "_local_unwind") == NULL, 1);
#endif
    printf("failures: %d\n", failures);
    return failures;
}
