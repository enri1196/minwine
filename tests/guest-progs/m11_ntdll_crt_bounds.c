// level: crt
// cflags: -fms-extensions -Wno-format -Wno-incompatible-pointer-types-discards-qualifiers
//
// M11, D1436: ntdll's own C runtime keeps to the memory it was given. The first parts have
// Windows' answers (native runs E1, E2 and E3); the parts `own` change a text in another thread
// during the call, which no `_s` function may answer with a write behind the size it got.
#include "m11_ntdll_parts.h"

typedef void *P;
#define F(name, ret, ...) ((ret(__cdecl *)(__VA_ARGS__))nt(name))
#define COUNT(a) ((int)(sizeof(a) / sizeof *(a)))

// ------------------------------------------------------------ a text that changes

/// A unit of a text that another thread sets to `a` and `b` in turn, and a second one to `c` and `b`.
static volatile LONG stop_it;
static struct { volatile void *at, *also; WCHAR a, b, c; BOOL wide; } flip;
static void put(volatile void *at, WCHAR c) {
    if (flip.wide) *(volatile WCHAR *)at = c;
    else *(volatile char *)at = (char)c;
}
static DWORD WINAPI flipper(void *arg) {
    (void)arg;
    // The pauses differ, so that a change comes in each part of a call in time.
    for (unsigned n = 0; !stop_it; n++) {
        put(flip.at, n & 1 ? flip.a : flip.b);
        if (flip.also) put(flip.also, n & 1 ? flip.c : flip.b);
        for (volatile unsigned k = n % 97; k; k--) {}
    }
    return 0;
}
/// `call` again and again for up to a second while the unit changes, until `bad`.
#define WHILE_IT_CHANGES(what, place, one, other, is_wide, call, bad)                          \
    do {                                                                                       \
        stop_it = 0, flip.at = (place), flip.a = (one), flip.b = (other), flip.wide = is_wide; \
        HANDLE t_ = start(flipper, NULL);                                                      \
        int times_ = 0, found_ = 0;                                                            \
        for (const DWORD from_ = GetTickCount(); !found_ && GetTickCount() - from_ < 1000;)    \
            for (int i_ = 0; i_ < 50 && !found_; i_++, times_++) { call; found_ = (bad); }     \
        stop_it = 1, ends(t_, 10000), CloseHandle(t_);                                         \
        SAY(!found_, "a write behind the size");                                               \
        check(!found_ && times_ > 50, what);                                                   \
    } while (0)

enum { UNITS = 600 };
static char text[2 * UNITS];
static WCHAR wtext[2 * UNITS];

/// The text up to the size, and behind it what no call may touch.
static void fresh(void) {
    for (int i = 0; i < 2 * UNITS; i++) {
        const char c = i % 2 ? 'a' : 'B';
        if (i != UNITS - 1) text[i] = c, wtext[i] = c;
    }
    text[2 * UNITS - 1] = 0, wtext[2 * UNITS - 1] = 0;
}
static BOOL touched(void) {
    for (int i = UNITS; i < 2 * UNITS - 1; i++) {
        const char c = i % 2 ? 'a' : 'B';
        if (text[i] != c || wtext[i] != c) return TRUE;
    }
    return FALSE;
}
static void in_place(void) {
#define N(name, ...) WHILE_IT_CHANGES("race." name, text + UNITS - 1, 0, 'a', FALSE, (fresh(), __VA_ARGS__), touched())
#define W(name, ...) WHILE_IT_CHANGES("race." name, wtext + UNITS - 1, 0, 'a', TRUE, (fresh(), __VA_ARGS__), touched())
    N("_strlwr_s", F("_strlwr_s", int, P, size_t)(text, UNITS));
    N("_strupr_s", F("_strupr_s", int, P, size_t)(text, UNITS));
    N("_strset_s", F("_strset_s", int, P, size_t, int)(text, UNITS, 'x'));
    N("_strnset_s", F("_strnset_s", int, P, size_t, int, size_t)(text, UNITS, 'x', (size_t)-1));
    W("_wcslwr_s", F("_wcslwr_s", int, P, size_t)(wtext, UNITS));
    W("_wcsupr_s", F("_wcsupr_s", int, P, size_t)(wtext, UNITS));
    W("_wcsset_s", F("_wcsset_s", int, P, size_t, WCHAR)(wtext, UNITS, 'x'));
    W("_wcsnset_s", F("_wcsnset_s", int, P, size_t, WCHAR, size_t)(wtext, UNITS, 'x', (size_t)-1));
}

/// The rooms of the parts that copy: `room` units, and behind them what stays.
static char room[2 * UNITS];
static WCHAR wroom[2 * UNITS];
static void clean(void) { memset(room, '.', sizeof room), memset(wroom, '.', sizeof wroom); }
static BOOL over(int size) {
    for (int i = size; i < 2 * UNITS; i++)
        if (room[i] != '.' || wroom[i] != 0x2e2e) return TRUE;
    return FALSE;
}
static void copies(void) {
#define NC(name, ...) WHILE_IT_CHANGES("race." name, text + UNITS - 1, 0, 'a', FALSE, (clean(), __VA_ARGS__), over(UNITS))
#define WC(name, ...) WHILE_IT_CHANGES("race." name, wtext + UNITS - 1, 0, 'a', TRUE, (clean(), __VA_ARGS__), over(UNITS))
    fresh();
    NC("strcpy_s", F("strcpy_s", int, P, size_t, P)(room, UNITS, text));
    NC("strncpy_s", F("strncpy_s", int, P, size_t, P, size_t)(room, UNITS, text, (size_t)-1));
    NC("strcat_s", (room[0] = 0, F("strcat_s", int, P, size_t, P)(room, UNITS, text)));
    NC("strncat_s", (room[0] = 0, F("strncat_s", int, P, size_t, P, size_t)(room, UNITS, text, 1000)));
    WC("wcscpy_s", F("wcscpy_s", int, P, size_t, P)(wroom, UNITS, wtext));
    WC("wcsncpy_s", F("wcsncpy_s", int, P, size_t, P, size_t)(wroom, UNITS, wtext, (size_t)-1));
    WC("wcscat_s", (wroom[0] = 0, F("wcscat_s", int, P, size_t, P)(wroom, UNITS, wtext)));
    NC("_snprintf_s", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, UNITS, UNITS, "%s", text));
    WC("_snwprintf", F("_snwprintf", int, P, size_t, P, ...)(wroom, UNITS, L"%s", wtext));
}

static void scans(void) {
    fresh();
    int size = UNITS;
    NC("sscanf_s.s", F("sscanf_s", int, P, P, ...)(text, "%s", room, size));
    NC("sscanf_s.set", F("sscanf_s", int, P, P, ...)(text, "%[aB]", room, size));
    NC("_snscanf_s.s", F("_snscanf_s", int, P, size_t, P, ...)(text, 2 * UNITS, "%s", room, size));
    WC("swscanf_s.s", F("swscanf_s", int, P, P, ...)(wtext, L"%s", wroom, size));
    WC("_snwscanf_s.s", F("_snwscanf_s", int, P, size_t, P, ...)(wtext, 2 * UNITS, L"%s", wroom, size));
    NC("sscanf_s.S", F("sscanf_s", int, P, P, ...)(text, "%S", wroom, size));
    WC("swscanf_s.S", F("swscanf_s", int, P, P, ...)(wtext, L"%S", room, size));
}

/// The other two C runtimes check each unit's room as they store it.
static void other_scans(void) {
    fresh();
    const HMODULE ucrt = LoadLibraryA("ucrtbase.dll"), msvcrt = LoadLibraryA("msvcrt.dll");
    typedef int(__cdecl *Common)(unsigned __int64, P, size_t, const void *, P, P);
    typedef int(__cdecl *Old)(const void *, const void *, ...);
    const Common narrow = (Common)GetProcAddress(ucrt, "__stdio_common_vsscanf"), wide = (Common)GetProcAddress(ucrt, "__stdio_common_vswscanf");
    const Old old = (Old)GetProcAddress(msvcrt, "sscanf_s"), old_wide = (Old)GetProcAddress(msvcrt, "swscanf_s");
    int size = UNITS;
    P args[2] = {room, (P)(size_t)UNITS}, wargs[2] = {wroom, (P)(size_t)UNITS};
    NC("ucrtbase.s", narrow(1, text, (size_t)-1, "%s", NULL, args));
    NC("ucrtbase.set", narrow(1, text, (size_t)-1, "%[aB]", NULL, args));
    NC("ucrtbase.S", narrow(1, text, (size_t)-1, "%S", NULL, wargs));
    WC("ucrtbase.wide.s", wide(3, wtext, (size_t)-1, L"%s", NULL, wargs));
    WC("ucrtbase.wide.S", wide(3, wtext, (size_t)-1, L"%S", NULL, args));
    NC("msvcrt.s", old(text, "%s", room, size));
    NC("msvcrt.set", old(text, "%[aB]", room, size));
    WC("msvcrt.wide.s", old_wide(wtext, L"%s", wroom, size));
    WC("msvcrt.wide.S", old_wide(wtext, L"%S", room, size));
}

/// The directory's last unit is a separator or not, and the extension's first one a point or not:
/// with both the path fits exactly, and without them there are two units more.
static void paths(void) {
    static char dir[UNITS], ext[] = ".x";
    static WCHAR wdir[UNITS], wext[] = L".x";
    for (int i = 0; i < UNITS - 1; i++) dir[i] = 'd', wdir[i] = 'd';
    const int exact = UNITS - 1 + 1 + 2 + 1;
    flip.also = ext, flip.c = '.';
    WHILE_IT_CHANGES("race._makepath_s", dir + UNITS - 2, '\\', 'd', FALSE,
                     (clean(), F("_makepath_s", int, P, size_t, P, P, P, P)(room, exact, NULL, dir, "f", ext)), over(exact));
    flip.also = wext;
    WHILE_IT_CHANGES("race._wmakepath_s", wdir + UNITS - 2, '\\', 'd', TRUE,
                     (clean(), F("_wmakepath_s", int, P, size_t, P, P, P, P)(wroom, exact, NULL, wdir, L"f", wext)), over(exact));
}

// ------------------------------------------------------------ Windows' answers

/// `n` bytes of `from` that end with the memory.
static P at_end(const void *from, size_t n) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    memcpy(p + 4096 - n, from, n);
    VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    return p + 4096 - n;
}
#define RAISES STATUS_ACCESS_VIOLATION
/// `call` answers `want` or raises `code`, and then `room` begins with the bytes `bytes`, `.` being
/// what was there.
#define ASK(what, call, want, code, bytes)                                                              \
    do {                                                                                                \
        clean();                                                                                        \
        long long v_ = 0;                                                                               \
        CAUGHT(v_ = (long long)(call));                                                                 \
        BOOL ok_ = raised == (code) && (raised || v_ == (want)) && !memcmp(room, bytes, sizeof bytes - 1); \
        SAY(ok_, "%lld, raised %#lx, \"%.12s\" and \"%.12s\"", v_, raised, room, room + 1);             \
        check(ok_, what);                                                                               \
    } while (0)
/// The same for `wroom`, whose untouched units are 0x2e2e.
#define ASKW(what, call, want, code, text)                                                              \
    do {                                                                                                \
        clean();                                                                                        \
        long long v_ = 0;                                                                               \
        CAUGHT(v_ = (long long)(call));                                                                 \
        BOOL ok_ = raised == (code) && (raised || v_ == (want));                                        \
        for (int i_ = 0; i_ < COUNT(text) - 1; i_++) ok_ &= wroom[i_] == (text[i_] == '.' ? 0x2e2e : text[i_]); \
        SAY(ok_, "%lld, raised %#lx, %x %x %x", v_, raised, wroom[0], wroom[1], wroom[2]);              \
        check(ok_, what);                                                                               \
    } while (0)

/// A text that ends with the memory before its NUL: what comes before that is copied.
static void ends_of_memory(void) {
    static char *s; // no register holds it when a call has raised
    static WCHAR *w;
    s = at_end("abcdefgh", 8), w = at_end(L"abcdefgh", 16);
    ASK("fault.strcpy_s", F("strcpy_s", int, P, size_t, P)(room, 20, s), 0, RAISES, "abcdefgh....");
    ASK("fault.strncpy_s", F("strncpy_s", int, P, size_t, P, size_t)(room, 20, s, 9), 0, RAISES, "abcdefgh....");
    ASK("fault.strcat_s", (room[0] = 0, F("strcat_s", int, P, size_t, P)(room, 20, s)), 0, RAISES, "abcdefgh....");
    ASKW("fault.wcscpy_s", F("wcscpy_s", int, P, size_t, P)(wroom, 20, w), 0, RAISES, L"abcdefgh....");
    ASK("exact.strcpy_s", F("strcpy_s", int, P, size_t, P)(room, 8, s), 34, 0, "\0bcdefgh....");
    ASK("exact.strncpy_s", F("strncpy_s", int, P, size_t, P, size_t)(room, 20, s, 8), 0, 0, "abcdefgh\0...");
    ASK("exact.strnlen", F("strnlen", size_t, P, size_t)(s, 8), 8, 0, "....");
    ASK("exact.strncmp", F("strncmp", int, P, P, size_t)(s, "abcdefgh", 8), 0, 0, "....");
    // The difference, or what is looked for, comes before the memory ends.
    ASK("before.memchr", (char *)F("memchr", P, P, int, size_t)(s, 'h', 24) - s, 7, 0, "....");
    ASK("before.strchr", (char *)F("strchr", P, P, int)(s, 'h') - s, 7, 0, "....");
    ASK("before.wcschr", (WCHAR *)F("wcschr", P, P, int)(w, 'h') - w, 7, 0, "....");
    ASK("before.strcmp", F("strcmp", int, P, P)(s, "abcdefgx90123456789012345"), -1, 0, "....");
    ASK("before.wcscmp", F("wcscmp", int, P, P)(w, L"abcdefgx90123456789012345"), -1, 0, "....");
    ASK("before._stricmp", F("_stricmp", int, P, P)(s, "ABCDEFGX90123456789012345") < 0, 1, 0, "....");
    ASK("before._wcsicmp", F("_wcsicmp", int, P, P)(w, L"ABCDEFGX90123456789012345") < 0, 1, 0, "....");
    ASK("before._memccpy", (char *)F("_memccpy", P, P, P, int, size_t)(room, s, 'h', 24) - room, 8, 0, "abcdefgh....");
}

static int __cdecl key_is_null(const void *key, const void *e) { return (void)e, key ? 1 : 0; }
static int __cdecl key_is_null_s(void *c, const void *key, const void *e) { return (void)e, key ? 1 : *(int *)c; }
static void nulls(void) {
    char m[] = "abcd";
    int nothing = 0;
    ASK("null.strncat_s", (room[0] = 0, F("strncat_s", int, P, size_t, P, size_t)(room, 5, NULL, 0)), 0, 0, "\0...");
    ASK("null.strncat_s.1", (room[0] = 0, F("strncat_s", int, P, size_t, P, size_t)(room, 5, NULL, 1)), 22, 0, "\0...");
    ASK("null.strncat_s.none", F("strncat_s", int, P, size_t, P, size_t)(NULL, 0, NULL, 0), 0, 0, "....");
    ASKW("null.wcsncat_s", (wroom[0] = 0, F("wcsncat_s", int, P, size_t, P, size_t)(wroom, 5, NULL, 0)), 0, 0, L"\0...");
    ASK("null._strnset_s", F("_strnset_s", int, P, size_t, int, size_t)(NULL, 0, 'x', 0), 0, 0, "....");
    ASK("null.atoi", F("atoi", int, P)(NULL), 0, 0, "....");
    ASK("null._wtoi", F("_wtoi", int, P)(NULL), 0, 0, "....");
    ASK("null._atoi64", F("_atoi64", __int64, P)(NULL), 0, 0, "....");
    ASK("null._wtoi64", F("_wtoi64", __int64, P)(NULL), 0, 0, "....");
    ASK("null.atol", F("atol", LONG, P)(NULL), 0, 0, "....");
    ASK("null._wtol", F("_wtol", LONG, P)(NULL), 0, 0, "....");
    ASKW("null.mbstowcs", F("mbstowcs", size_t, P, P, size_t)(wroom, NULL, 4), 0, RAISES, L"....");
    ASK("null.wcstombs", F("wcstombs", size_t, P, P, size_t)(room, NULL, 4), 0, RAISES, "....");
    ASK("null.sscanf_s", F("sscanf_s", int, P, P, ...)(NULL, "%d", &nothing), 0, RAISES, "....");
    ASK("null.swscanf_s", F("swscanf_s", int, P, P, ...)(NULL, L"%d", &nothing), 0, RAISES, "....");
    ASK("null.sscanf_s.format", F("sscanf_s", int, P, P, ...)("1", NULL, &nothing), -1, 0, "....");
    ASK("null.bsearch", F("bsearch", P, P, P, size_t, size_t, P)(NULL, m, 4, 1, key_is_null) != NULL, 1, 0, "....");
    ASK("null.bsearch_s", F("bsearch_s", P, P, P, size_t, size_t, P, P)(NULL, m, 4, 1, key_is_null_s, &nothing) != NULL, 1, 0, "....");
}

static void leftovers(void) {
    ASK("set._strset_s", F("_strset_s", int, P, size_t, int)(room, 5, 'x'), 22, 0, "\0xxx....");
    ASK("set._strnset_s", F("_strnset_s", int, P, size_t, int, size_t)(room, 5, 'x', 2), 22, 0, "\0x......");
    ASK("set._strnset_s.fits", (room[3] = 0, F("_strnset_s", int, P, size_t, int, size_t)(room, 5, 'x', 2)), 0, 0, "xx.\0....");
    ASKW("set._wcsset_s", F("_wcsset_s", int, P, size_t, WCHAR)(wroom, 5, 'x'), 22, 0, L"\0xxx....");
    ASKW("set._wcsnset_s", F("_wcsnset_s", int, P, size_t, WCHAR, size_t)(wroom, 5, 'x', 2), 22, 0, L"\0x......");
    typedef int(__cdecl *SplitS)(const void *, P, size_t, P, size_t, P, size_t, P, size_t);
    F("_splitpath", void, P, P, P, P, P)(NULL, (clean(), room), room + 4, room + 8, room + 12);
    check(!memcmp(room, "\0...\0...\0...\0...", 16), "path._splitpath");
    SplitS split = (SplitS)nt("_splitpath_s"), wsplit = (SplitS)nt("_wsplitpath_s");
    ASK("path._splitpath_s.null", split(NULL, room, 4, room + 4, 4, room + 8, 4, room + 12, 4), 22, 0, "\0...\0...\0...\0...");
    ASK("path._splitpath_s.no_size", split("c:\\a\\b.c", room, 0, room + 4, 4, room + 8, 4, room + 12, 4), 22, 0, "....\0...\0...\0...");
    ASK("path._splitpath_s.no_place", split("c:\\a\\b.c", NULL, 4, room + 4, 4, room + 8, 4, room + 12, 4), 22, 0, "....\0...\0...\0...");
    ASKW("path._wsplitpath_s.null", wsplit(NULL, wroom, 4, wroom + 4, 4, wroom + 8, 4, wroom + 12, 4), 22, 0, L"\0...\0...\0...\0...");
    ASK("path._splitpath_s.small", split("c:\\abcdef\\b.c", room, 4, room + 4, 4, room + 8, 4, room + 12, 4), 34, 0, "\0:\0.\0...\0...\0...");
    ASK("path._makepath_s", F("_makepath_s", int, P, size_t, P, P, P, P)(room, 5, "c", "a", "b", "c"), 34, 0, "\0:a\\....");
    ASKW("path._wmakepath_s", F("_wmakepath_s", int, P, size_t, P, P, P, P)(wroom, 5, L"c", L"a", L"b", L"c"), 34, 0, L"\0:a\\....");
    ASK("number._itoa_s", F("_itoa_s", int, int, P, size_t, int)(-5, room, 2, 10), 34, 0, "\0.......");
    ASK("print._snprintf", F("_snprintf", int, P, size_t, P, ...)(room, 0, "abc"), -1, 0, "....");
    ASK("print._snprintf.empty", F("_snprintf", int, P, size_t, P, ...)(room, 0, ""), 0, 0, "....");
    ASK("print._snprintf.length", F("_snprintf", int, P, size_t, P, ...)(NULL, 0, "abc"), 3, 0, "....");
    ASKW("print._snwprintf", F("_snwprintf", int, P, size_t, P, ...)(wroom, 0, L"abc"), -1, 0, L"....");
    ASK("print._snprintf_s", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, 12, 8, "abc"), 3, 0, "abc\0....\0...");
    ASK("print._snprintf_s.size", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, 8, 20, "abc"), 3, 0, "abc\0...\0....");
    ASKW("print._snwprintf_s", F("_snwprintf_s", int, P, size_t, size_t, P, ...)(wroom, 12, 8, L"abc"), 3, 0, L"abc\0....\0...");
    ASK("scan._snscanf_s", F("_snscanf_s", int, P, size_t, P, ...)("abc", (size_t)-1, "%s", room, 9), -1, 0, "....");
    ASKW("scan._snwscanf_s.0", F("_snwscanf_s", int, P, size_t, P, ...)(L"abc", 0, L"%s", wroom, 9), 0, 0, L"....");
    ASK("scan._snscanf_s.0", F("_snscanf_s", int, P, size_t, P, ...)("abc", 0, "%s", room, 9), -1, 0, "....");
}

/// What is printed ends at the first unit that does not fit: no text behind it is read. Until then
/// each unit is in the buffer before the next text is read.
static void full(void) {
    typedef struct { USHORT Length, Maximum; const void *Buffer; } STR;
    static P none;
    static char *n;
    static WCHAR *w;
    none = no_page(), n = at_end("abcdefgh", 8), w = at_end(L"abcdefgh", 16);
    ASK("full._snprintf", F("_snprintf", int, P, size_t, P, ...)(room, 4, "12345%s", none), -1, 0, "1234....");
    ASKW("full._snwprintf", F("_snwprintf", int, P, size_t, P, ...)(wroom, 4, L"12345%s", none), -1, 0, L"1234....");
    ASK("full._snprintf.number", F("_snprintf", int, P, size_t, P, ...)(room, 4, "%d%s", 12345, none), -1, 0, "1234....");
    ASK("full._snprintf.text", F("_snprintf", int, P, size_t, P, ...)(room, 4, "%s%s", "abcde", none), -1, 0, "abcd....");
    ASK("full._snprintf.padding", F("_snprintf", int, P, size_t, P, ...)(room, 4, "%-5c%s", 'x', none), -1, 0, "x   ....");
    ASK("full._snprintf.nothing", F("_snprintf", int, P, size_t, P, ...)(room, 0, "1%s", none), -1, 0, "....");
    ASK("full._snprintf.counted", F("_snprintf", int, P, size_t, P, ...)(room, 4, "%Z", (&(STR){9, 9, n})), -1, 0, "abcd....");
    ASKW("full._snwprintf.counted", F("_snwprintf", int, P, size_t, P, ...)(wroom, 4, L"%wZ", (&(STR){18, 18, w})), -1, 0, L"abcd....");
    ASK("full._snprintf.format", F("_snprintf", int, P, size_t, P, ...)(room, 4, at_end("123456", 6)), -1, 0, "1234....");
    ASK("full._snprintf.format-end", F("_snprintf", int, P, size_t, P, ...)(room, 4, at_end("12345", 5)), 0, RAISES, "1234....");
    ASKW("full._snwprintf.format-end", F("_snwprintf", int, P, size_t, P, ...)(wroom, 4, at_end(L"12345", 10)), 0, RAISES, L"1234....");
    ASK("full._snprintf_s", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, 9, 3, "12345%s", none), -1, 0, "123\0....");
    ASKW("full._snwprintf_s", F("_snwprintf_s", int, P, size_t, size_t, P, ...)(wroom, 9, 3, L"12345%s", none), -1, 0, L"123\0....");
    ASK("full._snprintf_s.letter", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, 9, 3, "12345%y", 1), -1, 0, "123\0....");
    // Not full yet: the text is read, and what came before it stays.
    ASK("before_bad._snprintf", F("_snprintf", int, P, size_t, P, ...)(room, 4, "1234%s", none), 0, RAISES, "1234....");
    ASK("before_bad._snprintf.40", F("_snprintf", int, P, size_t, P, ...)(room, 40, "ab%d%s", 7, none), 0, RAISES, "ab7.....");
    ASKW("before_bad._snwprintf", F("_snwprintf", int, P, size_t, P, ...)(wroom, 40, L"ab%s", none), 0, RAISES, L"ab......");
    ASK("before_bad.sprintf", F("sprintf", int, P, P, ...)(room, "ab%s", none), 0, RAISES, "ab......");
    ASK("before_bad._snprintf_s", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, 5, (size_t)-1, "12345%s", none), 0, RAISES, "12345...");
    ASK("before_bad._snprintf_s.count", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, 9, 3, "123%s", none), 0, RAISES, "123.....");
    ASK("before_bad.sprintf_s", F("sprintf_s", int, P, size_t, P, ...)(room, 20, "ab%s", none), 0, RAISES, "ab......");
    ASKW("before_bad.swprintf_s", F("swprintf_s", int, P, size_t, P, ...)(wroom, 20, L"ab%s", none), 0, RAISES, L"ab......");
    // A counted string is not measured, and each byte is written before the next is read.
    ASK("before_bad.counted", F("_snprintf", int, P, size_t, P, ...)(room, 40, "%12Z", (&(STR){9, 9, n})), 0, RAISES, "   abcdefgh.....");
    ASKW("before_bad.counted.wide", F("_snwprintf", int, P, size_t, P, ...)(wroom, 40, L"%Z", (&(STR){9, 9, n})), 0, RAISES, L"abcdefgh........");
    // A text is measured before its padding is written.
    ASK("before_bad.length", F("_snprintf", int, P, size_t, P, ...)(room, 4, "%12s", n), 0, RAISES, "........");
    // What is wrong leaves what came before it, behind an emptied first unit in the `_s` functions.
    ASK("wrong.sprintf_s", F("sprintf_s", int, P, size_t, P, ...)(room, 6, "ab%ycd", 1), -1, 0, "\0b...\0..");
    ASKW("wrong._snwprintf_s", F("_snwprintf_s", int, P, size_t, size_t, P, ...)(wroom, 6, (size_t)-1, L"ab%ycd", 1), -1, 0, L"\0b...\0..");
    static const STR odd = {5, 6, L"abcde"}, wide = {10, 12, L"abcde"};
    ASK("string.odd", F("_snprintf", int, P, size_t, P, ...)(room, 40, "12%8wZ34", &odd), -1, 0, "12\0.....");
    ASKW("string.odd.wide", F("_snwprintf", int, P, size_t, P, ...)(wroom, 40, L"12%8wZ34", &odd), -1, 0, L"12\0.....");
    ASK("string.odd._s", F("_snprintf_s", int, P, size_t, size_t, P, ...)(room, 9, 3, "12%wZ34", &odd), -1, 0, "\0002.\0....");
    const void *strings[1] = {&odd};
    ASK("string.odd.length", F("_vscprintf", int, P, P)("12%wZ34", strings), -1, 0, "........");
    ASK("string.l", F("_snprintf", int, P, size_t, P, ...)(room, 40, "%lZ|", &wide), 11, 0, "a\0b\0c\0d\0e\0|\0....");
    ASKW("string.l.wide", F("_snwprintf", int, P, size_t, P, ...)(wroom, 40, L"%lZ|", &wide), -1, 0, L"a\0......");
    ASK("string.lw", F("_snprintf", int, P, size_t, P, ...)(room, 40, "%lwZ|", &wide), 6, 0, "abcde|\0.");
}

static BYTE *edge(BOOL gone);
/// What run E4 has of the other two runtimes: each unit is in the buffer before a text is read.
static void other_prints(void) {
    static P none[2];
    none[0] = no_page();
    static HMODULE ucrt, msvcrt;
    ucrt = LoadLibraryA("ucrtbase.dll"), msvcrt = LoadLibraryA("msvcrt.dll");
#define U(name) ((int(__cdecl *)(unsigned __int64, P, size_t, const void *, P, P))GetProcAddress(ucrt, name))
#define US(name) ((int(__cdecl *)(unsigned __int64, P, size_t, size_t, const void *, P, P))GetProcAddress(ucrt, name))
#define M(name) ((int(__cdecl *)(P, size_t, const void *, P))GetProcAddress(msvcrt, name))
#define MS(name) ((int(__cdecl *)(P, size_t, size_t, const void *, P))GetProcAddress(msvcrt, name))
    ASK("ucrtbase.before_bad", U("__stdio_common_vsprintf")(1, room, 40, "ab%s", NULL, none), 0, RAISES, "ab......");
    ASK("ucrtbase.before_bad.exact", U("__stdio_common_vsprintf")(1, room, 4, "1234%s", NULL, none), 0, RAISES, "1234....");
    ASK("ucrtbase.before_bad.standard", U("__stdio_common_vsprintf")(2, room, 4, "12345%s", NULL, none), 0, RAISES, "1234....");
    ASKW("ucrtbase.before_bad.wide", U("__stdio_common_vswprintf")(1, wroom, 40, L"ab%s", NULL, none), 0, RAISES, L"ab......");
    ASK("ucrtbase.before_bad._s", US("__stdio_common_vsnprintf_s")(0, room, 5, (size_t)-1, "12345%s", NULL, none), 0, RAISES, "12345...");
    ASK("ucrtbase.full", U("__stdio_common_vsprintf")(1, room, 4, "12345%s", NULL, none), -1, 0, "1234....");
    ASK("ucrtbase.full.neither", U("__stdio_common_vsprintf")(0, room, 4, "12345%s", NULL, none), -2, 0, "123\0....");
    ASK("msvcrt.before_bad", M("_vsnprintf")(room, 40, "ab%s", none), 0, RAISES, "ab......");
    ASK("msvcrt.before_bad.exact", M("_vsnprintf")(room, 4, "1234%s", none), 0, RAISES, "1234....");
    ASKW("msvcrt.before_bad.wide", M("_vsnwprintf")(wroom, 40, L"ab%s", none), 0, RAISES, L"ab......");
    ASK("msvcrt.before_bad._s", MS("_vsnprintf_s")(room, 5, (size_t)-1, "12345%s", none), 0, RAISES, "12345...");
    // Run E5: a text and a format without an end, and a text printed behind the start of itself.
    static P end[2], first[2];
    static char *form;
    end[0] = at_end("abcdefgh", 8), form = at_end("abcd", 4), first[0] = room;
    ASK("ucrtbase.endless", U("__stdio_common_vsprintf")(1, room, 40, "ab%12s", NULL, end), 0, RAISES, "ab......");
    ASK("msvcrt.endless", M("_vsnprintf")(room, 40, "ab%12s", end), 0, RAISES, "ab......");
    ASK("ucrtbase.endless.format", U("__stdio_common_vsprintf")(1, room, 40, form, NULL, none), 0, RAISES, "abcd....");
    ASK("msvcrt.endless.format", M("_vsnprintf")(room, 40, form, none), 0, RAISES, "abcd....");
    ASK("msvcrt.full", M("_vsnprintf")(room, 4, "12345%s", none), -1, 0, "1234....");
}

/// What runs E2 and E4 have of ntdll's scanner.
static void scanned(void) {
    static char *s;
    s = at_end("abcdefgh", 8);
#define SC(what, want, code, bytes, text, ...) ASK("scan." what, F("sscanf_s", int, P, P, ...)(text, __VA_ARGS__), want, code, bytes)
    SC("s", 0, 0, "\0b......", "abc", "%s", room, 3);
    SC("c", 0, 0, "\0b......", "abc", "%3c", room, 2);
    SC("set", 0, 0, "\0.......", "abc", "%[a-b]", room, 2);
    ASKW("scan.wide.s", F("swscanf_s", int, P, P, ...)(L"abc", L"%s", wroom, 3), 0, 0, L"\0b......");
    ASKW("scan.wide.set", F("swscanf_s", int, P, P, ...)(L"abc", L"%[a-c]", wroom, 3), 0, 0, L"\0b......");
    SC("set.open", 1, 0, "abc\0....", "abc", "%[abc", room, 9);
    SC("set.open.not", 0, 0, "........", "abc", "%[^]", room, 9);
    SC("percent", 0, 0, "........", " %5", "%%%d", room);
    SC("sign", -1, 0, "........", "-", "%d", room);
    SC("end", 0, RAISES, "........", s, "%8s", room, 20);

    // The other two (run E5), whose lone sign, set without an end and `%%` differ.
    static int(__cdecl * uc)(unsigned __int64, const void *, size_t, const void *, P, P);
    static int(__cdecl * vc)(const void *, const void *, ...);
    static P place[1];
    uc = (P)GetProcAddress(LoadLibraryA("ucrtbase.dll"), "__stdio_common_vsscanf"), vc = (P)GetProcAddress(LoadLibraryA("msvcrt.dll"), "sscanf");
    place[0] = room;
#define BOTH(what, u, m, code, text, format) do { \
        ASK("scan.ucrtbase." what, uc(2, text, (size_t)-1, format, NULL, place), u, code, "........"); \
        ASK("scan.msvcrt." what, vc(text, format, room), m, code, "........"); \
    } while (0)
    BOTH("percent", 0, 0, 0, " %5", "%%%d");
    BOTH("sign", -1, -1, 0, "-", "%d");
    BOTH("sign.full", -1, 0, 0, "-", "%1d");
    BOTH("sign.space", 0, 0, 0, "- 1", "%d");
    ASK("scan.ucrtbase.set.open", uc(2, "abc", (size_t)-1, "%[abc", NULL, place), 0, 0, "........");
    ASK("scan.msvcrt.set.open", vc("abc", "%[abc", room), 1, 0, "abc\0....");
    BOTH("end", 0, 0, RAISES, s, "%8s");
    BOTH("end.literal", 0, 0, RAISES, s, "abcdefgh");
    BOTH("empty", -1, -1, 0, "", "%s");
}

/// A file has what was formatted before a fault (run E5).
static void files_printed(void) {
    for (int k = 0; k < 2; k++) {
        static HMODULE m;
        static P f, print, none[1];
        static int i;
        i = k, m = LoadLibraryA(k ? "msvcrt.dll" : "ucrtbase.dll"), none[0] = no_page();
        char path[MAX_PATH + 20], got[8] = "";
        GetTempPathA(MAX_PATH, path), strcat(path, "m11crtbounds.tmp");
        f = ((P(__cdecl *)(P, P))GetProcAddress(m, "fopen"))(path, "wb"), print = (P)GetProcAddress(m, k ? "vfprintf" : "__stdio_common_vfprintf");
        CAUGHT(i ? ((int(__cdecl *)(P, P, P))print)(f, "ab%s", none) : ((int(__cdecl *)(unsigned __int64, P, P, P, P))print)(1, f, "ab%s", NULL, none));
        ((int(__cdecl *)(P))GetProcAddress(m, "fclose"))(f);
        HANDLE h = CreateFileA(path, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
        DWORD read = 0;
        ReadFile(h, got, sizeof got - 1, &read, NULL), CloseHandle(h), DeleteFileA(path);
        check(raised && read == 2 && !strcmp(got, "ab"), k ? "msvcrt.file" : "ucrtbase.file");
    }
}

/// The difference comes before the memory ends (run E4), at every place in a block, and both texts
/// may be the one that ends.
static void memory_compared(void) {
    typedef int(__cdecl *Compare)(P, P, size_t);
    typedef size_t(__cdecl *Length)(P);
    static const char *const names[] = {"ntdll.dll", "ucrtbase.dll", "msvcrt.dll", "vcruntime140.dll"};
    static BYTE other[4096];
    static BYTE *end;
    static Compare compare;
    static int wrong, i, n, k, first;
    end = edge(FALSE);
    for (i = 0; i < COUNT(names); i++) {
        const HMODULE m = LoadLibraryA(names[i]);
        compare = (Compare)GetProcAddress(m, "memcmp"), wrong = 0;
        for (n = 1; n <= 70; n++)
            for (k = 0; k < 17; k++) {
                BYTE *a = end - n, *b = other + 64 + k;
                memset(end - 90, 'x', 90), memset(other, 'x', sizeof other), b[n - 1] = 'y';
                static int one, two, three, four;
                CAUGHT((one = compare(a, b, n + 100), two = compare(b, a, n + 100), b[n - 1] = 'x', three = compare(a, b, n)));
                wrong += raised || one >= 0 || two <= 0 || three;
                // The first difference counts, wherever the next one is.
                first = n / 2, b[first] = 'a', b[n - 1] = first == n - 1 ? 'a' : 'z';
                CAUGHT(four = compare(a, b, n));
                wrong += raised || four <= 0;
            }
        char what[60];
        sprintf(what, "memcmp.%s", names[i]);
        SAY(!wrong, "%d are wrong", wrong), check(!wrong, what);
    }
    const Length length = (Length)nt("strlen");
    for (wrong = 0, n = 0; n <= 70; n++)
        for (k = 0; k < 17; k++) {
            BYTE *a = end - 1 - n - k;
            memset(end - 120, 0, 120), memset(a, 'x', n);
            static size_t got;
            CAUGHT(got = length(a));
            wrong += raised || got != (size_t)n;
        }
    check(!wrong, "strlen.ntdll.dll");
}

/// A page that can only be read, with `from` in it.
static P read_only(const void *from, size_t n) {
    DWORD old;
    P p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memcpy(p, from, n), VirtualProtect(p, 4096, PAGE_READONLY, &old);
    return p;
}
/// The answers of run E3 that are not about printing.
static void others(void) {
    int i = 0;
    ASK("null.sscanf", F("sscanf", int, P, P, ...)(NULL, "%d", &i), 0, RAISES, "....");
    ASK("null._snscanf_s", F("_snscanf_s", int, P, size_t, P, ...)(NULL, 5, "%d", &i), -1, 0, "....");
    ASK("null._snwscanf_s", F("_snwscanf_s", int, P, size_t, P, ...)(NULL, 0, L"%d", &i), -1, 0, "....");
    ASK("length._snscanf_s", F("_snscanf_s", int, P, size_t, P, ...)("ab c", 0x7fffffff, "%s", room, 9), 1, 0, "ab\0.....");
    ASK("length._snscanf_s.over", F("_snscanf_s", int, P, size_t, P, ...)("ab c", 0x80000000u, "%s", room, 9), -1, 0, "........");
    ASKW("length._snwscanf_s", F("_snwscanf_s", int, P, size_t, P, ...)(L"ab c", 0x3fffffff, L"%s", wroom, 9), 1, 0, L"ab\0.....");
    ASKW("length._snwscanf_s.over", F("_snwscanf_s", int, P, size_t, P, ...)(L"ab c", 0x40000000, L"%s", wroom, 9), -1, 0, L"........");
    ASK("print.sprintf_s", F("sprintf_s", int, P, size_t, P, ...)(room, 8, "abc"), 3, 0, "abc\0...\0....");
    ASKW("print.swprintf_s", F("swprintf_s", int, P, size_t, P, ...)(wroom, 8, L"abc"), 3, 0, L"abc\0...\0....");
    // A unit that stays as it is is not written.
    ASK("unchanged._strlwr", (F("_strlwr", P, P)(read_only("a1", 3)), 0), 0, 0, "....");
    ASK("unchanged._wcsupr", (F("_wcsupr", P, P)(read_only(L"A1", 6)), 0), 0, 0, "....");
    ASK("unchanged._strupr_s", F("_strupr_s", int, P, size_t)(read_only("A1", 3), 3), 0, 0, "....");
    ASK("unchanged._wcslwr_s", F("_wcslwr_s", int, P, size_t)(read_only(L"a1", 6), 3), 0, 0, "....");
}

// ------------------------------------------------------------ texts that end with their page

/// The end of a page behind which there is no memory: a page without access, or with `gone` none.
static BYTE *edge(BOOL gone) {
    DWORD old;
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (gone) VirtualFree(p + 4096, 4096, MEM_DECOMMIT);
    else VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    return p + 4096;
}
static int at(const void *p, BOOL wide, int i) { return wide ? ((const WCHAR *)p)[i] : ((const BYTE *)p)[i]; }
static void set(void *p, BOOL wide, int i, int c) {
    if (wide) ((WCHAR *)p)[i] = (WCHAR)c;
    else ((BYTE *)p)[i] = (BYTE)c;
}
static BOOL same(const void *p, BOOL wide, const char *want, int n) {
    for (int i = 0; i < n; i++)
        if (at(p, wide, i) != (BYTE)want[i]) return FALSE;
    return TRUE;
}
#define TELL(ok, what) do { if (!(ok)) { if (!wrong++) SAY(FALSE, "%s, %d units, %d before the end", what, n, k); } } while (0)

static int wrong;
/// A text of `n` units, its NUL `k` units before the end of its page, and one whose NUL is the
/// last unit of its own.
static void whole_text(BYTE *one, BYTE *two, BOOL wide, int n, int k) {
    const int u = wide ? 2 : 1;
    P n_len = nt(wide ? "wcslen" : "strlen"), n_nlen = nt(wide ? "wcsnlen" : "strnlen"), n_chr = nt(wide ? "wcschr" : "strchr");
    P n_rchr = nt(wide ? "wcsrchr" : "strrchr"), n_cmp = nt(wide ? "wcscmp" : "strcmp"), n_icmp = nt(wide ? "_wcsicmp" : "_stricmp");
    P n_cpy = nt(wide ? "wcscpy" : "strcpy"), n_cat = nt(wide ? "wcscat" : "strcat"), n_cpy_s = nt(wide ? "wcscpy_s" : "strcpy_s");
    P n_str = nt(wide ? "wcsstr" : "strstr"), n_cspn = nt(wide ? "wcscspn" : "strcspn");
    static const WCHAR wset[] = L"YZ", wsub[] = L"xZ";
    P the_set = wide ? (P)wset : (P) "YZ", sub = wide ? (P)wsub : (P) "xZ";
    char want[72];
    BYTE *a = one - u * (n + 1 + k), *b = two - u * (n + 1);
    // Units before the texts that no function may take for a part of them.
    for (int i = -20; i < 0; i++) set(a, wide, i, i & 1 ? 0 : 'Z'), set(b, wide, i, i & 1 ? 0 : 'Z');
    for (int i = 0; i < n; i++) want[i] = "abCdx"[i % 5], set(a, wide, i, want[i]), set(b, wide, i, want[i]);
    want[n] = 0, set(a, wide, n, 0), set(b, wide, n, 0);
    TELL(((size_t(__cdecl *)(P))n_len)(a) == (size_t)n, "the length");
    TELL(((size_t(__cdecl *)(P, size_t))n_nlen)(a, n + 5) == (size_t)n, "the length of at most 5 more");
    TELL(((size_t(__cdecl *)(P, size_t))n_nlen)(a, n / 2) == (size_t)(n / 2), "the length of at most half");
    TELL(((P(__cdecl *)(P, int))n_chr)(a, 0) == a + u * n, "the place of the NUL");
    TELL(((P(__cdecl *)(P, int))n_chr)(a, 'Z') == NULL, "the place of what is not there");
    TELL(((P(__cdecl *)(P, int))n_rchr)(a, 'a') == (n ? a + u * ((n - 1) / 5 * 5) : NULL), "the last place");
    TELL(((int(__cdecl *)(P, P))n_cmp)(a, b) == 0, "the comparison");
    TELL(((size_t(__cdecl *)(P, P))n_cspn)(a, the_set) == (size_t)n, "the units outside the set");
    TELL(((P(__cdecl *)(P, P))n_str)(a, sub) == NULL, "the text that is not there");
    if (n) {
        set(b, wide, n - 1, want[n - 1] ^ 0x20);
        TELL(((int(__cdecl *)(P, P))n_icmp)(a, b) == 0, "the comparison without case");
        TELL(((int(__cdecl *)(P, P))n_cmp)(a, b) == (want[n - 1] & 0x20 ? 1 : -1), "the last unit's difference");
        set(b, wide, n - 1, 'Z');
        TELL(((P(__cdecl *)(P, int))n_chr)(b, 'Z') == b + u * (n - 1), "the last unit's place");
        TELL(((size_t(__cdecl *)(P, P))n_cspn)(b, the_set) == (size_t)(n - 1), "the units before the set's");
    }
    // The copy ends with the memory as the text does.
    for (int i = 0; i <= n; i++) set(b, wide, i, '.');
    TELL(((P(__cdecl *)(P, P))n_cpy)(b, a) == b && same(b, wide, want, n + 1) && !at(b, wide, -1), "the copy");
    for (int i = 0; i <= n; i++) set(b, wide, i, '.');
    TELL(((int(__cdecl *)(P, size_t, P))n_cpy_s)(b, n + 1, a) == 0 && same(b, wide, want, n + 1), "the copy of a size");
    for (int i = 0; i <= n; i++) set(b, wide, i, '.');
    if (n) {
        TELL(((int(__cdecl *)(P, size_t, P))n_cpy_s)(b, n, a) == 34 && !at(b, wide, 0) && at(b, wide, n) == '.', "the copy that does not fit");
        set(b, wide, 0, want[0]), set(b, wide, 1, 0);
        TELL(((P(__cdecl *)(P, P))n_cat)(b, a + u) == b && same(b, wide, want, n + 1), "the text behind another");
    }
}
/// Every length and place, so that the texts begin at every place in a block.
static BOOL whole_texts(BYTE *one, BYTE *two, BOOL wide) {
    wrong = 0;
    for (int n = 0; n <= 70; n++)
        for (int k = 0; k <= 17; k++) {
            CAUGHT(whole_text(one, two, wide, n, k));
            TELL(!raised, "an exception in one of them");
        }
    return !wrong;
}
static void ends_of_pages(void) {
    static const char *const names[2][3] = {
        {"blocks.bytes.no_access", "blocks.units.no_access", "blocks.odd.no_access"},
        {"blocks.bytes.no_memory", "blocks.units.no_memory", "blocks.odd.no_memory"},
    };
    for (int gone = 0; gone < 2; gone++) {
        BYTE *one = edge(gone), *two = edge(gone);
        BOOL ok = whole_texts(one, two, FALSE);
        check(ok, names[gone][0]);
        ok = whole_texts(one, two, TRUE);
        check(ok, names[gone][1]);
        // UTF-16 texts at odd addresses, whose NUL ends one byte before the page does.
        ok = whole_texts(one - 1, two - 1, TRUE);
        check(ok, names[gone][2]);
    }
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"ends_of_memory", ends_of_memory, FALSE},
        {"nulls", nulls, FALSE},
        {"ends_of_pages", ends_of_pages, FALSE},
        {"leftovers", leftovers, FALSE},
        {"full", full, FALSE},
        {"others", others, FALSE},
        {"other_prints", other_prints, FALSE},
        {"scanned", scanned, FALSE},
        {"files_printed", files_printed, FALSE},
        {"memory_compared", memory_compared, FALSE},
        {"in_place", in_place, TRUE},
        {"copies", copies, TRUE},
        {"scans", scans, TRUE},
        {"other_scans", other_scans, TRUE},
        {"paths", paths, TRUE},
    };
    return run_parts(parts, COUNT(parts), argc, argv);
}
