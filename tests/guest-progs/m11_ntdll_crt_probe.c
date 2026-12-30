// level: crt
// cflags: -fms-extensions -Wno-format -Wno-incompatible-pointer-types-discards-qualifiers
//
// M11, D1436, observation only: ntdll's own C runtime, called by address. First what no filed
// run shows (bad places, NULL, sizes at the edges, texts between the widths), then random
// calls, the same ones on every machine: each line has its arguments, the answer and what is
// in the buffer. No address, no name of the machine.
//
//   m11_ntdll_crt_probe                     the questions, and calls 0 to 5999
//   m11_ntdll_crt_probe <first> <count>     these random calls alone
//   m11_ntdll_crt_probe <part>              one part of the questions
//
// Each part runs in a process of its own, so that what breaks one leaves the others.
#include "m11_ntdll_parts.h"
#include <stdarg.h>
#include <stdlib.h>

typedef void *P;

static char line[4096];
static int used;
static void say(const char *f, ...) {
    va_list a;
    va_start(a, f);
    used += vsnprintf(line + used, sizeof line - used, f, a);
    va_end(a);
    if (used > (int)sizeof line - 1) used = sizeof line - 1;
}
static void out(void) { printf("%s\n", line), fflush(stdout), used = 0, line[0] = 0; }
#define NAME(x) say("%s:", x)

static unsigned seed;
static int dice(int n) {
    seed = seed * 1103515245 + 12345;
    return n > 0 ? (int)((seed >> 12) % (unsigned)n) : 0;
}
/// Two pages, and one that no access is allowed to: three for each width.
static BYTE *slots[6];

static char *text_n(int slot, int max);
static WCHAR *text_w(int slot, int max);
static void given_n(const char *p);
static void given_w(const WCHAR *p);

#define WIDE 0
#include "m11_ntdll_crt_calls.h"
#define WIDE 1
#include "m11_ntdll_crt_calls.h"

/// The memory functions, whose bytes have no end of their own.
static void memory_call(int which) {
    BYTE *a = slots[0] + 8192 - dice(80) - 1, *b = slots[1] + 8192 - dice(80) - 1, *o = slots[2] + 8192 - 48;
    const int na = (int)(slots[0] + 8192 - a), nb = (int)(slots[1] + 8192 - b), least = na < nb ? na : nb;
    size_t n = dice(least + 1), size = dice(4) ? dice(48) : 48;
    for (int i = 0; i < na; i++) a[i] = "aAbB"[dice(4)];
    for (int i = 0; i < nb; i++) b[i] = dice(12) && i < na ? a[i] : "aAbB"[dice(4)];
    memset(o, '.', 48);
    int c = "aAbBz"[dice(5)];
    say("%d %d %x: ", (int)n, (int)size, c), show_n((char *)a, (int)n), show_n((char *)b, (int)n);
#define CALL(name, ret, params, args) ret v = 0; say(" %s", name); CAUGHT(v = ((ret(__cdecl *) params)nt(name)) args); if (raised) { say(" raises %lx", raised); break; }
    switch (which) {
    case 0: { CALL("memcmp", int, (P, P, size_t), (a, b, n)) say(" %d", v); break; }
    case 1: { CALL("_memicmp", int, (P, P, size_t), (a, b, n)) say(" %d", v); break; }
    case 2: { CALL("memchr", P, (P, int, size_t), (a, c, n)) place_n((char *)a, v); break; }
    case 3: { if (n > 48) n = 48; CALL("_memccpy", P, (P, P, int, size_t), (o, a, c, n)) place_n((char *)o, v), show_n((char *)o, 48); break; }
    case 4: { CALL("memcpy_s", int, (P, size_t, P, size_t), (o, size, a, n)) say(" %d", v), show_n((char *)o, 48); break; }
    case 5: { CALL("memmove_s", int, (P, size_t, P, size_t), (o, size, a, n)) say(" %d", v), show_n((char *)o, 48); break; }
    case 6: {
        // Within one block, either way.
        BYTE m[96];
        int from = dice(30), to = dice(30), k = dice(60);
        for (int i = 0; i < 96; i++) m[i] = 48 + i % 75;
        say(" %d to %d, %d", from, to, k);
        CALL("memmove", P, (P, P, size_t), (m + to, m + from, k)) place_n((char *)m, v), show_n((char *)m, 96);
        break;
    }
    case 7: { if (n > 48) n = 48; CALL("memcpy", P, (P, P, size_t), (o, a, n)) place_n((char *)o, v), show_n((char *)o, 48); break; }
    case 8: { if (n > 48) n = 48; CALL("memset", P, (P, int, size_t), (o, c + 0x300, n)) place_n((char *)o, v), show_n((char *)o, 48); break; }
    }
#undef CALL
}

static int __cdecl by_value(const void *a, const void *b) { return *(const BYTE *)a - *(const BYTE *)b; }
static int __cdecl by_context(void *context, const void *a, const void *b) { return *(const int *)context * by_value(a, b); }
/// Elements of `width` bytes that are all equal to their first, so that equal ones cannot be told apart.
static void sorted(int which) {
    BYTE m[400], key[20];
    int width = 1 + dice(12), number = dice(30), sign = dice(2) ? 1 : -1;
    for (int i = 0; i < number; i++) memset(m + i * width, 'a' + dice(26), width);
    memset(key, 'a' + dice(26), sizeof key);
    say("%d of %d ", number, width), show_n((char *)m, number * width < 100 ? number * width : 100);
    unsigned count = number;
#define CALL(name, ret, params, args) say(" %s", name); CAUGHT(((ret(__cdecl *) params)nt(name)) args); if (raised) { say(" raises %lx", raised); return; }
    P v = NULL;
    if (which == 0 || which > 1) { CALL("qsort", void, (P, size_t, size_t, P), (m, number, width, by_value)) }
    if (which == 1) { CALL("qsort_s", void, (P, size_t, size_t, P, P), (m, number, width, by_context, &sign)) }
    for (int i = 0; i < number; i++) for (int j = 0; j < width; j++) say("%c", m[i * width + j]);
    int k = -1;
    for (int i = number - 1; i >= 0; i--) if (m[i * width] == key[0]) k = i;
    if (which == 2) { CALL("bsearch", void, (P, P, size_t, size_t, P), (key, m, number, width, by_value)) CAUGHT(v = ((P(__cdecl *)(P, P, size_t, size_t, P))nt("bsearch"))(key, m, number, width, by_value)); }
    if (which == 3) { CALL("bsearch_s", void, (P, P, size_t, size_t, P, P), (key, m, number, width, by_context, &(int){1})) CAUGHT(v = ((P(__cdecl *)(P, P, size_t, size_t, P, P))nt("bsearch_s"))(key, m, number, width, by_context, &(int){1})); }
    if (which == 4) { CALL("_lfind", void, (P, P, P, unsigned, P), (key, m, &count, width, by_value)) CAUGHT(v = ((P(__cdecl *)(P, P, P, unsigned, P))nt("_lfind"))(key, m, &count, width, by_value)); }
    if (which > 1) say(" %c %s, %s", key[0], k >= 0 ? "is there" : "is not there", !v ? "none" : *(BYTE *)v == key[0] ? "found" : "another");
    if (which == 4 && v) say(" at %d of %d", (int)((BYTE *)v - m) / width, k);
#undef CALL
}

static void random_call(int i) {
    seed = i * 2654435761u + 99;
    dice(2);
    const int k = dice(42);
    say("%d ", i);
    if (k < 33 && dice(2)) call_w(k);
    else if (k < 33) call_n(k);
    else if (dice(4)) memory_call(dice(9));
    else sorted(dice(5));
    out();
}

// ------------------------------------------------------------ the questions

static char buf[64];
static WCHAR wbuf[64];
/// `call` answers a number, or raises; then the first units of both buffers.
#define Q(what, call)                                              \
    do {                                                           \
        memset(buf, '.', 64);                                      \
        for (int i_ = 0; i_ < 64; i_++) wbuf[i_] = '.';            \
        long long v_ = 0;                                          \
        CAUGHT(v_ = (long long)(call));                            \
        say("%s:", what);                                          \
        if (raised) say(" raises %lx ", raised);                   \
        else say(" %lld ", v_);                                    \
        show_n(buf, 24), show_w(wbuf, 24);                         \
        out();                                                     \
    } while (0)
#define F(name, ret, ...) ((ret(__cdecl *)(__VA_ARGS__))nt(name))
#define I(name, ...) F(name, int, __VA_ARGS__)
/// Where a pointer into a buffer is, -1 for none.
static int in(P base, P at) { return at ? (int)((char *)at - (char *)base) : -1; }

/// `n` bytes of `from` that end with the memory.
static P at_end(const void *from, size_t n) {
    BYTE *p = VirtualAlloc(NULL, 12288, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    memcpy(p + 8192 - n, from, n);
    VirtualProtect(p + 8192, 4096, PAGE_NOACCESS, &old);
    return p + 8192 - n;
}
/// The bytes before the end of the memory at `p`, after a call that may have faulted.
static void left(const char *what, P p, int n) { say("%s:", what), show_n(p, n), out(); }

static void ends_of_memory(void) {
    char *s = at_end("abcdefgh", 8), *d = at_end("........", 8), *next;
    WCHAR *w = at_end(L"abcdefgh", 16), *dw = at_end(L"........", 16), *nextw;
    Q("strcpy from a text without an end", in(buf, F("strcpy", P, P, P)(buf, s)));
    Q("strcpy to a place that ends", in(d, F("strcpy", P, P, P)(d, "0123456789abcdefghij"))); left("its bytes", d, 8);
    d = at_end("ab\0.....", 8);
    Q("strcat to a place that ends", in(d, F("strcat", P, P, P)(d, "0123456789abcdefghij"))); left("its bytes", d, 8);
    Q("strncpy from a text without an end, 20", in(buf, F("strncpy", P, P, P, size_t)(buf, s, 20)));
    Q("strncpy from a text without an end, 8", in(buf, F("strncpy", P, P, P, size_t)(buf, s, 8)));
    Q("strcpy_s from a text without an end, 8", I("strcpy_s", P, size_t, P)(buf, 8, s));
    Q("strcpy_s from a text without an end, 20", I("strcpy_s", P, size_t, P)(buf, 20, s));
    d = at_end("........", 8);
    Q("strcpy_s to a place that ends", I("strcpy_s", P, size_t, P)(d, 20, "0123456789abcdefghij")); left("its bytes", d, 8);
    Q("strncpy_s from a text without an end, 20 and 8", I("strncpy_s", P, size_t, P, size_t)(buf, 20, s, 8));
    Q("strncpy_s from a text without an end, 20 and 9", I("strncpy_s", P, size_t, P, size_t)(buf, 20, s, 9));
    Q("strcat_s from a text without an end", (buf[0] = 0, I("strcat_s", P, size_t, P)(buf, 20, s)));
    Q("wcscpy from a text without an end", in(wbuf, F("wcscpy", P, P, P)(wbuf, w)));
    Q("wcscpy to a place that ends", in(dw, F("wcscpy", P, P, P)(dw, L"0123456789abcdefghij"))); left("its bytes", dw, 16);
    Q("wcscpy_s from a text without an end, 20", I("wcscpy_s", P, size_t, P)(wbuf, 20, w));
    Q("memcpy from memory that ends", in(buf, F("memcpy", P, P, P, size_t)(buf, s, 20)));
    d = at_end("........", 8);
    Q("memcpy to memory that ends", in(d, F("memcpy", P, P, P, size_t)(d, "0123456789abcdefghij", 20))); left("its bytes", d, 8);
    Q("memmove from memory that ends", in(buf, F("memmove", P, P, P, size_t)(buf, s, 20)));
    d = at_end("........", 8);
    Q("memset to memory that ends", in(d, F("memset", P, P, int, size_t)(d, 'x', 20))); left("its bytes", d, 8);
    Q("memcmp that differs before the end", I("memcmp", P, P, size_t)(s, "abcx567890123456789012345", 24));
    Q("memcmp that differs in the last byte", I("memcmp", P, P, size_t)(s, "abcdefgx90123456789012345", 24));
    Q("memcmp equal up to the end", I("memcmp", P, P, size_t)(s, "abcdefgh90123456789012345", 24));
    Q("_memicmp that differs before the end", I("_memicmp", P, P, size_t)(s, "ABCDEFGX90123456789012345", 24));
    Q("strncmp that differs in the last byte", I("strncmp", P, P, size_t)(s, "abcdefgx90123456789012345", 24));
    Q("strncmp of 8", I("strncmp", P, P, size_t)(s, "abcdefgh90123456789012345", 8));
    Q("strcmp that differs in the last byte", I("strcmp", P, P)(s, "abcdefgx90123456789012345"));
    Q("wcscmp that differs in the last unit", I("wcscmp", P, P)(w, L"abcdefgx90123456789012345"));
    Q("_stricmp that differs in the last byte", I("_stricmp", P, P)(s, "ABCDEFGX90123456789012345"));
    Q("_wcsicmp that differs in the last unit", I("_wcsicmp", P, P)(w, L"ABCDEFGX90123456789012345"));
    Q("memchr that is found before the end", in(s, F("memchr", P, P, int, size_t)(s, 'h', 24)));
    Q("memchr that is not found", in(s, F("memchr", P, P, int, size_t)(s, 'x', 24)));
    Q("strchr that is found before the end", in(s, F("strchr", P, P, int)(s, 'h')));
    Q("wcschr that is found before the end", in(w, F("wcschr", P, P, int)(w, 'h')));
    Q("strrchr without an end", in(s, F("strrchr", P, P, int)(s, 'h')));
    Q("strnlen of 8", F("strnlen", size_t, P, size_t)(s, 8));
    Q("strnlen of 9", F("strnlen", size_t, P, size_t)(s, 9));
    Q("wcsnlen of 8", F("wcsnlen", size_t, P, size_t)(w, 8));
    Q("strstr that is found before the end", in(s, F("strstr", P, P, P)(s, "gh")));
    Q("_memccpy that stops before the end", in(buf, F("_memccpy", P, P, P, int, size_t)(buf, s, 'h', 24)));
    Q("_strlwr_s of a text without an end, 8", I("_strlwr_s", P, size_t)(at_end("ABCDEFGH", 8), 8));
    Q("_strlwr_s of a text without an end, 9", I("_strlwr_s", P, size_t)(at_end("ABCDEFGH", 8), 9));
    Q("_snprintf %.8s of a text without an end", I("_snprintf", P, size_t, P, ...)(buf, 64, "%.8s|", s));
    Q("_snprintf %.9s of a text without an end", I("_snprintf", P, size_t, P, ...)(buf, 64, "%.9s|", s));
    Q("_snprintf %.8S of a text without an end", I("_snprintf", P, size_t, P, ...)(buf, 64, "%.8S|", w));
    Q("_snprintf that is full before the bad text", I("_snprintf", P, size_t, P, ...)(buf, 4, "12345%s", s));
    d = at_end("........", 8);
    Q("_snprintf into a place that ends", I("_snprintf", P, size_t, P, ...)(d, 64, "%s", "0123456789")); left("its bytes", d, 8);
    Q("sscanf_s of a text without an end", I("sscanf_s", P, P, ...)(s, "%8s", buf, 20));
    Q("_snscanf_s of 8", I("_snscanf_s", P, size_t, P, ...)(s, 8, "%s", buf, 20));
    Q("strtol of a text without an end", F("strtol", LONG, P, P, int)(at_end("12", 2), &next, 10));
    Q("strtok_s of a text without an end", in(s, F("strtok_s", P, P, P, P)(s, "h", &next)));
    char comma[] = "a,b,c";
    Q("strtok_s with a bad context", in(comma, F("strtok_s", P, P, P, P)(comma, ",", no_page()))); left("the text", comma, 6);
    char again[] = "a,b,c";
    DWORD old;
    char **readable = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    *readable = again, VirtualProtect(readable, 4096, PAGE_READONLY, &old);
    Q("strtok_s with a context that can be read", in(again, F("strtok_s", P, P, P, P)(NULL, ",", readable))); left("the text", again, 6);
    WCHAR wide[] = L"a,b";
    Q("wcstok_s with a bad context", in(wide, F("wcstok_s", P, P, P, P)(wide, L",", no_page()))); left("the text", wide, 8);
    Q("wcstol with a bad place for the end", F("wcstol", LONG, P, P, int)(L"12", no_page(), 10));
    Q("wcstol of a bad text and a bad place", F("wcstol", LONG, P, P, int)(NULL, no_page(), 10));
    (void)nextw;
}

static void nulls(void) {
    char *next = NULL, t[] = "Text";
    Q("strcpy_s to NULL, size 0", I("strcpy_s", P, size_t, P)(NULL, 0, "a"));
    Q("strcpy_s size 0", I("strcpy_s", P, size_t, P)(buf, 0, "a"));
    Q("strcpy_s from NULL to NULL", I("strcpy_s", P, size_t, P)(NULL, 5, NULL));
    Q("strncpy_s NULL 0 NULL 0", I("strncpy_s", P, size_t, P, size_t)(NULL, 0, NULL, 0));
    Q("strncpy_s NULL 0 text 1", I("strncpy_s", P, size_t, P, size_t)(NULL, 0, "a", 1));
    Q("strncpy_s from NULL, 0", I("strncpy_s", P, size_t, P, size_t)(buf, 5, NULL, 0));
    Q("strncpy_s from NULL, 1", I("strncpy_s", P, size_t, P, size_t)(buf, 5, NULL, 1));
    Q("strncpy_s from NULL, size 0", I("strncpy_s", P, size_t, P, size_t)(buf, 0, NULL, 0));
    Q("strncat_s from NULL, 0", (buf[0] = 0, I("strncat_s", P, size_t, P, size_t)(buf, 5, NULL, 0)));
    Q("strncat_s from NULL, 1", (buf[0] = 0, I("strncat_s", P, size_t, P, size_t)(buf, 5, NULL, 1)));
    Q("strncat_s NULL 0 NULL 0", I("strncat_s", P, size_t, P, size_t)(NULL, 0, NULL, 0));
    Q("wcsncat_s from NULL, 0", (wbuf[0] = 0, I("wcsncat_s", P, size_t, P, size_t)(wbuf, 5, NULL, 0)));
    Q("strcat_s from NULL", (buf[0] = 0, I("strcat_s", P, size_t, P)(buf, 5, NULL)));
    Q("strcat_s of a full buffer", (buf[4] = 0, I("strcat_s", P, size_t, P)(buf, 5, "")));
    Q("memcpy_s NULL 0 NULL 0", I("memcpy_s", P, size_t, P, size_t)(NULL, 0, NULL, 0));
    Q("memcpy_s from NULL, 0", I("memcpy_s", P, size_t, P, size_t)(buf, 5, NULL, 0));
    Q("memcpy_s from NULL, 1", I("memcpy_s", P, size_t, P, size_t)(buf, 5, NULL, 1));
    Q("memcpy_s to NULL, 1", I("memcpy_s", P, size_t, P, size_t)(NULL, 5, "a", 1));
    Q("memmove_s from NULL, 1", I("memmove_s", P, size_t, P, size_t)(buf, 5, NULL, 1));
    Q("memmove_s too much", I("memmove_s", P, size_t, P, size_t)(buf, 5, "abcdefgh", 8));
    Q("memmove_s to NULL, 1", I("memmove_s", P, size_t, P, size_t)(NULL, 5, "a", 1));
    Q("strlen of NULL", F("strlen", size_t, P)(NULL));
    Q("wcslen of NULL", F("wcslen", size_t, P)(NULL));
    Q("strnlen of NULL, 0", F("strnlen", size_t, P, size_t)(NULL, 0));
    Q("strnlen of NULL, 1", F("strnlen", size_t, P, size_t)(NULL, 1));
    Q("wcsnlen of NULL, 1", F("wcsnlen", size_t, P, size_t)(NULL, 1));
    Q("strcmp of NULL", I("strcmp", P, P)(NULL, "a"));
    Q("_stricmp of NULL", I("_stricmp", P, P)(NULL, "a"));
    Q("_strnicmp of NULL, 0", I("_strnicmp", P, P, size_t)(NULL, "a", 0));
    Q("_wcsicmp of NULL", I("_wcsicmp", P, P)(L"a", NULL));
    Q("_wcsicmp of NULL and NULL", I("_wcsicmp", P, P)(NULL, NULL));
    Q("_wcsnicmp of NULL, 1", I("_wcsnicmp", P, P, size_t)(NULL, L"a", 1));
    Q("_memicmp of NULL, 1", I("_memicmp", P, P, size_t)(NULL, "a", 1));
    Q("_strlwr of NULL", in(NULL, F("_strlwr", P, P)(NULL)));
    Q("_wcsupr of NULL", in(NULL, F("_wcsupr", P, P)(NULL)));
    Q("_strlwr_s of NULL, 5", I("_strlwr_s", P, size_t)(NULL, 5));
    Q("_wcslwr_s of NULL, 5", I("_wcslwr_s", P, size_t)(NULL, 5));
    Q("_strlwr_s size 0", I("_strlwr_s", P, size_t)(t, 0));
    Q("_strset_s of NULL, 0", I("_strset_s", P, size_t, int)(NULL, 0, 'x'));
    Q("_strnset_s of NULL, 0, 0", I("_strnset_s", P, size_t, int, size_t)(NULL, 0, 'x', 0));
    Q("_strnset_s count 0", (buf[3] = 0, I("_strnset_s", P, size_t, int, size_t)(buf, 5, 'x', 0)));
    Q("_strnset_s count 0 without an end", I("_strnset_s", P, size_t, int, size_t)(buf, 5, 'x', 0));
    Q("_strnset_s count above the size", (buf[3] = 0, I("_strnset_s", P, size_t, int, size_t)(buf, 5, 'x', 9)));
    Q("_strnset_s count below, without an end", I("_strnset_s", P, size_t, int, size_t)(buf, 5, 'x', 2));
    Q("_strnset_s of a NUL", (buf[3] = 0, I("_strnset_s", P, size_t, int, size_t)(buf, 5, 0, 2)));
    Q("strtok_s NULL delimiters", in(t, F("strtok_s", P, P, P, P)(t, NULL, &next)));
    Q("strtok_s NULL context", in(t, F("strtok_s", P, P, P, P)(t, "e", NULL)));
    Q("strtok_s NULL and a NULL context", in(t, F("strtok_s", P, P, P, P)(NULL, "e", &next)));
    Q("wcstok_s NULL and a NULL context", in(t, F("wcstok_s", P, P, P, P)(NULL, L"e", &next)));
    Q("strtol of NULL with an end", (next = t, F("strtol", LONG, P, P, int)(NULL, &next, 10))); say("end %s", next == t ? "untouched" : next ? "other" : "NULL"), out();
    Q("wcstoul of NULL with an end", (next = t, F("wcstoul", ULONG, P, P, int)(NULL, &next, 10))); say("end %s", next == t ? "untouched" : next ? "other" : "NULL"), out();
    Q("strtol in base 1 with an end", (next = NULL, F("strtol", LONG, P, P, int)(t, &next, 1))); say("end %s", next == t ? "the text" : next ? "other" : "NULL"), out();
    Q("atoi of NULL", I("atoi", P)(NULL));
    Q("_wtoi of NULL", I("_wtoi", P)(NULL));
    Q("_atoi64 of NULL", F("_atoi64", __int64, P)(NULL));
    Q("_wtoi64 of NULL", F("_wtoi64", __int64, P)(NULL));
    Q("_splitpath of NULL", (F("_splitpath", void, P, P, P, P, P)(NULL, buf, buf + 8, buf + 16, buf + 24), 0));
    Q("_splitpath to NULLs", (F("_splitpath", void, P, P, P, P, P)("c:\\a\\b.c", NULL, NULL, buf, NULL), 0));
    Q("_splitpath_s of NULL", I("_splitpath_s", P, P, size_t, P, size_t, P, size_t, P, size_t)(NULL, buf, 8, buf + 8, 8, buf + 16, 8, buf + 24, 8));
    Q("_splitpath_s with a size and no place", I("_splitpath_s", P, P, size_t, P, size_t, P, size_t, P, size_t)("c:\\a\\b.c", NULL, 8, buf + 8, 8, buf + 16, 8, buf + 24, 8));
    Q("_splitpath_s with a place and no size", I("_splitpath_s", P, P, size_t, P, size_t, P, size_t, P, size_t)("c:\\a\\b.c", buf, 0, buf + 8, 8, buf + 16, 8, buf + 24, 8));
    Q("_makepath_s to NULL", I("_makepath_s", P, size_t, P, P, P, P)(NULL, 8, "c", "a", "b", "c"));
    Q("_makepath_s size 0", I("_makepath_s", P, size_t, P, P, P, P)(buf, 0, "c", "a", "b", "c"));
    Q("_makepath_s of NULLs", I("_makepath_s", P, size_t, P, P, P, P)(buf, 8, NULL, NULL, NULL, NULL));
    Q("_makepath_s of empty texts", I("_makepath_s", P, size_t, P, P, P, P)(buf, 8, "", "", "", ""));
    Q("_makepath_s that fits", I("_makepath_s", P, size_t, P, P, P, P)(buf, 9, "c:", "a", "b", "c"));
    Q("_makepath_s without room for the end", I("_makepath_s", P, size_t, P, P, P, P)(buf, 8, "c:", "a", "b", "c"));
    Q("_wmakepath_s without room", I("_wmakepath_s", P, size_t, P, P, P, P)(wbuf, 5, L"c:", L"a", L"b", L"c"));
}

static int __cdecl never(const void *a, const void *b) { return (void)a, (void)b, RaiseException(0xE1234567, 0, 0, NULL), 0; }
static void searches(void) {
    char m[] = "dcba";
    unsigned four = 4, none = 0;
    Q("qsort of NULL, 0", (F("qsort", void, P, size_t, size_t, P)(NULL, 0, 1, by_value), 0));
    Q("qsort of NULL, 1", (F("qsort", void, P, size_t, size_t, P)(NULL, 1, 1, by_value), 0));
    Q("qsort of width 0", (F("qsort", void, P, size_t, size_t, P)(m, 4, 0, by_value), 0)); left("its bytes", m, 4);
    Q("qsort of 1 calls nothing", (F("qsort", void, P, size_t, size_t, P)(m, 1, 1, never), 0));
    Q("qsort whose comparison raises", (F("qsort", void, P, size_t, size_t, P)(m, 4, 1, never), 0)); left("its bytes", m, 4);
    Q("bsearch of NULL, 0", in(m, F("bsearch", P, P, P, size_t, size_t, P)("a", NULL, 0, 1, by_value)));
    Q("bsearch without a comparison", in(m, F("bsearch", P, P, P, size_t, size_t, P)("a", m, 4, 1, NULL)));
    Q("bsearch without a comparison, 0", in(m, F("bsearch", P, P, P, size_t, size_t, P)("a", m, 0, 1, NULL)));
    Q("bsearch without a key", in(m, F("bsearch", P, P, P, size_t, size_t, P)(NULL, m, 4, 1, by_value)));
    Q("bsearch of width 0", in(m, F("bsearch", P, P, P, size_t, size_t, P)("d", m, 4, 0, by_value)));
    Q("bsearch_s without a key", in(m, F("bsearch_s", P, P, P, size_t, size_t, P, P)(NULL, m, 4, 1, by_context, &four)));
    Q("bsearch_s of NULL, 0", in(m, F("bsearch_s", P, P, P, size_t, size_t, P, P)("a", NULL, 0, 1, by_context, &four)));
    Q("bsearch_s of width 0", in(m, F("bsearch_s", P, P, P, size_t, size_t, P, P)("d", m, 4, 0, by_context, &four)));
    Q("_lfind without a key", in(m, F("_lfind", P, P, P, P, unsigned, P)(NULL, m, &four, 1, by_value)));
    Q("_lfind without a base", in(m, F("_lfind", P, P, P, P, unsigned, P)("a", NULL, &four, 1, by_value)));
    Q("_lfind without a base, 0", in(m, F("_lfind", P, P, P, P, unsigned, P)("a", NULL, &none, 1, by_value)));
    Q("_lfind without a number", in(m, F("_lfind", P, P, P, P, unsigned, P)("a", m, NULL, 1, by_value)));
    Q("_lfind without a comparison", in(m, F("_lfind", P, P, P, P, unsigned, P)("a", m, &four, 1, NULL)));
    Q("_lfind without a comparison, 0", in(m, F("_lfind", P, P, P, P, unsigned, P)("a", m, &none, 1, NULL)));
    Q("_lfind of width 0", in(m, F("_lfind", P, P, P, P, unsigned, P)("d", m, &four, 0, by_value)));
    Q("_lfind of width 0, not there", in(m, F("_lfind", P, P, P, P, unsigned, P)("x", m, &four, 0, by_value)));
}

static void conversions(void) {
    const WCHAR *w = L"ab\x100\x20AC" L"c";
    Q("mbstowcs 0", F("mbstowcs", size_t, P, P, size_t)(wbuf, "abc", 0));
    Q("mbstowcs 2", F("mbstowcs", size_t, P, P, size_t)(wbuf, "abc", 2));
    Q("mbstowcs 3", F("mbstowcs", size_t, P, P, size_t)(wbuf, "abc", 3));
    Q("mbstowcs 4", F("mbstowcs", size_t, P, P, size_t)(wbuf, "abc", 4));
    Q("mbstowcs of nothing", F("mbstowcs", size_t, P, P, size_t)(wbuf, "", 4));
    Q("mbstowcs to NULL", F("mbstowcs", size_t, P, P, size_t)(NULL, "abc", 0));
    Q("mbstowcs of NULL", F("mbstowcs", size_t, P, P, size_t)(wbuf, NULL, 4));
    Q("mbstowcs beyond ASCII", F("mbstowcs", size_t, P, P, size_t)(wbuf, "\x80\x81\xe9", 9));
    Q("mbstowcs of a count beyond 4 GB", F("mbstowcs", size_t, P, P, size_t)(wbuf, "abc", (size_t)-1));
    Q("mbstowcs of a text without an end, 3", F("mbstowcs", size_t, P, P, size_t)(wbuf, at_end("abc", 3), 3));
    Q("wcstombs 0", F("wcstombs", size_t, P, P, size_t)(buf, L"abc", 0));
    Q("wcstombs 2", F("wcstombs", size_t, P, P, size_t)(buf, L"abc", 2));
    Q("wcstombs 3", F("wcstombs", size_t, P, P, size_t)(buf, L"abc", 3));
    Q("wcstombs 4", F("wcstombs", size_t, P, P, size_t)(buf, L"abc", 4));
    Q("wcstombs 9", F("wcstombs", size_t, P, P, size_t)(buf, L"abc", 9));
    Q("wcstombs of nothing", F("wcstombs", size_t, P, P, size_t)(buf, L"", 4));
    Q("wcstombs of nothing, 0", F("wcstombs", size_t, P, P, size_t)(buf, L"", 0));
    Q("wcstombs to NULL", F("wcstombs", size_t, P, P, size_t)(NULL, L"abc", 0));
    Q("wcstombs of NULL", F("wcstombs", size_t, P, P, size_t)(buf, NULL, 4));
    Q("wcstombs beyond the code page", F("wcstombs", size_t, P, P, size_t)(buf, w, 20));
    Q("wcstombs of a count beyond 4 GB", F("wcstombs", size_t, P, P, size_t)(buf, L"abc", (size_t)-1));
    Q("wcstombs of a text without an end, 3", F("wcstombs", size_t, P, P, size_t)(buf, at_end(L"abc", 6), 3));
    for (int radix = -1; radix < 40; radix += radix == 2 ? 33 : 1) {
        char what[60];
        // Without a check, base 1 goes on to the end of the memory.
        char *d = at_end("....................", 20);
        WCHAR *dw = at_end(L"....................", 40);
        sprintf(what, "_itoa in base %d", radix); Q(what, in(d, F("_itoa", P, int, P, int)(35, d, radix))); left("its bytes", d, 20);
        sprintf(what, "_ui64tow in base %d", radix); Q(what, in(dw, F("_ui64tow", P, __int64, P, int)(35, dw, radix))); left("its bytes", dw, 40);
        sprintf(what, "_itoa_s in base %d", radix); Q(what, I("_itoa_s", int, P, size_t, int)(35, buf, 9, radix));
    }
    Q("_itoa_s to NULL", I("_itoa_s", int, P, size_t, int)(5, NULL, 9, 10));
    Q("_itoa_s size 0", I("_itoa_s", int, P, size_t, int)(5, buf, 0, 10));
    Q("_itoa_s size 1", I("_itoa_s", int, P, size_t, int)(5, buf, 1, 10));
    Q("_itoa_s -5 size 1", I("_itoa_s", int, P, size_t, int)(-5, buf, 1, 10));
    Q("_itoa_s -5 size 2", I("_itoa_s", int, P, size_t, int)(-5, buf, 2, 10));
    Q("_itoa_s -5 size 3", I("_itoa_s", int, P, size_t, int)(-5, buf, 3, 10));
}

static void formats(void) {
    typedef struct { USHORT Length, Maximum; const void *Buffer; } STR;
    STR n = {5, 6, "abcde"}, w = {10, 12, L"abcde"}, odd = {5, 6, L"abcde"}, none = {4, 4, NULL};
#define P1(f, ...) Q("_snprintf " f, I("_snprintf", P, size_t, P, ...)(buf, 40, f, __VA_ARGS__))
#define PW(f, ...) Q("_snwprintf " f, I("_snwprintf", P, size_t, P, ...)(wbuf, 40, L##f, __VA_ARGS__))
#define PP(f, ...) do { P1(f, __VA_ARGS__); PW(f, __VA_ARGS__); } while (0)
    PP("%Z|", &n);
    PP("%wZ|", &w);
    PP("%hZ|", &n);
    PP("%lZ|", &w);
    PP("%.2Z|", &n);
    PP("%.2wZ|", &w);
    PP("%8wZ|", &w);
    PP("%-8.3wZ|", &w);
    PP("%wZ odd|", &odd);
    PP("%wZ|%Z NULL|", NULL, NULL);
    PP("%wZ none|", &none);
    PP("%ls|", L"\xD83D\xDE00x");
    PP("%.1ls|", L"\xD83D\xDE00x");
    PP("%.3ls|", L"\xD83D\xDE00x");
    PP("%6ls|", L"\xD83D\xDE00x");
    PP("%ls|", L"a\x100" L"b");
    PP("%.2ls|", L"a\x100" L"b");
    PP("%5ls|", L"a\x20AC" L"b");
    PP("%hs|", "a\x80\xe9" "b");
    PP("%5hs|", "a\x80\xe9" "b");
    PP("%lc|", 0x100);
    PP("%lc|", 0x20AC);
    PP("%hc|", 0xE9);
    PP("%C|", 0xE9);
    PP("%c|", 0);
    PP("%3c|", 'x');
    PP("%-3lc|", 'x');
    PP("%.0c|", 'x');
    PP("%.0s|", "abc");
    PP("%.0ls|", L"abc");
    PP("%.*d|", -3, 5);
    PP("%*d|", -5, 5);
    PP("%.d|", 0);
    PP("%#.3x|", 5);
    PP("%#o|", 8);
    PP("%#010x|", 255);
    PP("%+ d|", 5);
    PP("%-05d|", 5);
    PP("%05.3d|", 5);
    PP("%hd|", 70000);
    PP("%hu|", -1);
    PP("%hhu|", 300);
    PP("%I32d|", -5);
    PP("%Ix|", (size_t)255);
    PP("%Id|", (ptrdiff_t)-5);
    PP("%tx|", (size_t)255);
    PP("%jd|", (__int64)-5);
    PP("%P|", &((char *)0)[0x1a2b]);
    PP("%#p|", &((char *)0)[0x1a2b]);
    PP("%20p|", &((char *)0)[0x1a2b]);
    PP("%.3p|", &((char *)0)[0x1a2b]);
    PP("%lls|", L"abc");
    PP("%", 1);
    PP("ab%", 1);
    PP("%5", 1);
    PP("%l", 1);
    PP("%5%|", 1);
    PP("%-", 1);
    PP("%i|%u|%X|", -1, -1, -1);
    PP("%LX|", (__int64)-1);
    PP("%qd|", (__int64)-1);
    Q("_vscprintf of NULL", I("_vscprintf", P, P)(NULL, NULL));
    Q("_snprintf to a NULL, room 0, NULL format", I("_snprintf", P, size_t, P, ...)(NULL, 0, NULL));
    Q("sprintf to NULL", I("sprintf", P, P, ...)(NULL, "abc"));
    Q("sprintf of nothing to NULL", I("sprintf", P, P, ...)(NULL, ""));
    Q("_snprintf_s NULL 0 0", I("_snprintf_s", P, size_t, size_t, P, ...)(NULL, 0, 0, "abc"));
    Q("_snprintf_s NULL 0 5", I("_snprintf_s", P, size_t, size_t, P, ...)(NULL, 0, 5, "abc"));
    Q("_snprintf_s 9 0", I("_snprintf_s", P, size_t, size_t, P, ...)(buf, 9, 0, "abc"));
    Q("_snprintf_s 9 2", I("_snprintf_s", P, size_t, size_t, P, ...)(buf, 9, 2, "abc"));
    Q("_snprintf_s 9 3", I("_snprintf_s", P, size_t, size_t, P, ...)(buf, 9, 3, "abc"));
    Q("_snprintf_s 3 3", I("_snprintf_s", P, size_t, size_t, P, ...)(buf, 3, 3, "abc"));
    Q("_snprintf_s 3 2", I("_snprintf_s", P, size_t, size_t, P, ...)(buf, 3, 2, "abc"));
    Q("_snwprintf_s 3 _TRUNCATE", I("_snwprintf_s", P, size_t, size_t, P, ...)(wbuf, 3, (size_t)-1, L"abc"));
    Q("sprintf_s NULL 9", I("sprintf_s", P, size_t, P, ...)(NULL, 9, "abc"));
    Q("sprintf_s 2 into the middle of a number", I("sprintf_s", P, size_t, P, ...)(buf, 5, "ab%dcd", 12345));
}

static void scans(void) {
    int i = 77;
#define S(what, ...) do { Q("sscanf_s " what, I("sscanf_s", P, P, ...)(__VA_ARGS__)); } while (0)
    S("NULL text", NULL, "%d", &i);
    S("NULL format", "1", NULL, &i);
    S("empty text", "", "%d", &i);
    S("empty format", "1", "", &i);
    S("%s size 0", "abc", "%s", buf, 0);
    S("%s size 3", "abc", "%s", buf, 3);
    S("%s size 4", "abc", "%s", buf, 4);
    S("%c size 0", "abc", "%c", buf, 0);
    S("%c size 1", "abc", "%c", buf, 1);
    S("%3c size 2", "abc", "%3c", buf, 2);
    S("%3c size 3", "abc", "%3c", buf, 3);
    S("%5c size 9", "abc", "%5c", buf, 9);
    S("%[a-b] size 2", "abc", "%[a-b]", buf, 2);
    S("%[a-b] size 3", "abc", "%[a-b]", buf, 3);
    S("%[ without an end", "abc", "%[abc", buf, 9);
    S("%[] without an end", "abc", "%[]", buf, 9);
    S("%[^] without an end", "abc", "%[^]", buf, 9);
    S("%[b-] with the hyphen last", "b-c", "%[b-]", buf, 9);
    S("%[c-a] backwards", "abcd", "%[c-a]", buf, 9);
    S("%S size 4", "abc", "%S", wbuf, 4);
    S("%S size 3", "abc", "%S", wbuf, 3);
    S("%ls beyond ASCII", "a\x80\xe9", "%ls", wbuf, 9);
    S("%0s", "abc", "%0s", buf, 9);
    S("%s%n", "abc def", "%s%n", buf, 9, wbuf);
    S("%% ", " %5", "%%%d", buf);
    S("%hd", "70000", "%hd", buf);
    S("%hhd", "300", "%hhd", buf);
    S("%I64d", "-5", "%I64d", buf);
    S("%o", "789", "%o", buf);
    S("%x with a prefix", "0x1f", "%x", buf);
    S("%x of 0x alone", "0xg", "%x", buf);
    S("%i of 010", "010", "%i", buf);
    S("%2d of 12345", "12345", "%2d", buf);
    S("%d of a sign", "-", "%d", buf);
    S("%d behind a text", "a1", "%*c%d", buf);
    S("%C", "abc", "%C", wbuf, 2);
    S("a space that is not there", "ab", "a b%n", buf);
    S("a letter that is not there", "ab", "ac", buf);
#define SW(what, ...) do { Q("swscanf_s " what, I("swscanf_s", P, P, ...)(__VA_ARGS__)); } while (0)
    SW("NULL text", NULL, L"%d", &i);
    SW("%s size 0", L"abc", L"%s", wbuf, 0);
    SW("%s size 3", L"abc", L"%s", wbuf, 3);
    SW("%S size 3", L"abc", L"%S", buf, 3);
    SW("%S size 4", L"abc", L"%S", buf, 4);
    SW("%hs beyond the code page", L"a\x100" L"b", L"%hs", buf, 9);
    SW("%hs a euro", L"a\x20AC" L"b", L"%hs", buf, 9);
    SW("%3c size 2", L"abc", L"%3c", wbuf, 2);
    SW("%[ size 3", L"abc", L"%[a-c]", wbuf, 3);
    Q("sscanf %s", I("sscanf", P, P, ...)("abc def", "%s", buf));
    Q("sscanf %3c", I("sscanf", P, P, ...)("ab", "%3c", buf));
    Q("_snscanf_s 0", I("_snscanf_s", P, size_t, P, ...)("abc", 0, "%s", buf, 9));
    Q("_snscanf_s 2", I("_snscanf_s", P, size_t, P, ...)("abc", 2, "%s", buf, 9));
    Q("_snwscanf_s 2", I("_snwscanf_s", P, size_t, P, ...)(L"123", 2, L"%d", buf));
}

/// `n` bytes of `from` in a page that can only be read.
static P read_only(const void *from, size_t n) {
    DWORD old;
    P p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memcpy(p, from, n), VirtualProtect(p, 4096, PAGE_READONLY, &old);
    return p;
}
/// What runs E1 and E2 left open.
static void left_open(void) {
    int i = 77;
    Q("atol of NULL", F("atol", LONG, P)(NULL));
    Q("_wtol of NULL", F("_wtol", LONG, P)(NULL));
    Q("sscanf of NULL", I("sscanf", P, P, ...)(NULL, "%d", &i));
    Q("sscanf of a NULL format", I("sscanf", P, P, ...)("1", NULL, &i));
    Q("_snscanf_s of NULL, 0", I("_snscanf_s", P, size_t, P, ...)(NULL, 0, "%d", &i));
    Q("_snscanf_s of NULL, 5", I("_snscanf_s", P, size_t, P, ...)(NULL, 5, "%d", &i));
    Q("_snscanf_s of a NULL format", I("_snscanf_s", P, size_t, P, ...)("1", 1, NULL, &i));
    Q("_snwscanf_s of NULL, 0", I("_snwscanf_s", P, size_t, P, ...)(NULL, 0, L"%d", &i));
    Q("_snwscanf_s of NULL, 5", I("_snwscanf_s", P, size_t, P, ...)(NULL, 5, L"%d", &i));
    Q("_snwscanf_s of a NULL format", I("_snwscanf_s", P, size_t, P, ...)(L"1", 1, NULL, &i));
    static const size_t sizes[] = {0x3fffffff, 0x40000000, 0x7ffffffe, 0x7fffffff, 0x80000000u, 0xfffffffeu, 0xffffffffu};
    for (int k = 0; k < 7; k++) {
        char what[60];
        sprintf(what, "_snscanf_s of %#x", (unsigned)sizes[k]); Q(what, I("_snscanf_s", P, size_t, P, ...)("ab c", sizes[k], "%s", buf, 9));
        sprintf(what, "_snwscanf_s of %#x", (unsigned)sizes[k]); Q(what, I("_snwscanf_s", P, size_t, P, ...)(L"ab c", sizes[k], L"%s", wbuf, 9));
    }
    Q("sprintf_s 12", I("sprintf_s", P, size_t, P, ...)(buf, 12, "abc"));
    Q("swprintf_s 12", I("swprintf_s", P, size_t, P, ...)(wbuf, 12, L"abc"));
    Q("sprintf_s 12 full", I("sprintf_s", P, size_t, P, ...)(buf, 12, "%s", "0123456789abcdef"));
    Q("swprintf_s 12 full", I("swprintf_s", P, size_t, P, ...)(wbuf, 12, L"%s", L"0123456789abcdef"));
    Q("sprintf_s of a bad text", I("sprintf_s", P, size_t, P, ...)(buf, 20, "ab%.9s", at_end("abcdefgh", 8)));
    Q("_strlwr of a text that can only be read", (F("_strlwr", P, P)(read_only("abc", 4)), 0));
    Q("_strupr of a text that can only be read", (F("_strupr", P, P)(read_only("ABC", 4)), 0));
    Q("_wcslwr of a text that can only be read", (F("_wcslwr", P, P)(read_only(L"abc", 8)), 0));
    Q("_wcsupr of a text that can only be read", (F("_wcsupr", P, P)(read_only(L"ABC", 8)), 0));
    Q("_strlwr_s of a text that can only be read", I("_strlwr_s", P, size_t)(read_only("abc", 4), 4));
    Q("_strupr_s of a text that can only be read", I("_strupr_s", P, size_t)(read_only("ABC", 4), 4));
    Q("_wcslwr_s of a text that can only be read", I("_wcslwr_s", P, size_t)(read_only(L"abc", 8), 4));
    Q("_wcsupr_s of a text that can only be read", I("_wcsupr_s", P, size_t)(read_only(L"ABC", 8), 4));
}

/// Where printing stops once the buffer is full, what a bad text leaves in it, and counted
/// strings of a wrong length. `NP` and `WP` print into the first `room` units.
static void full(void) {
    typedef struct { USHORT Length, Maximum; const void *Buffer; } STR;
#define NP(room, f, ...) Q("_snprintf " #room " " f, I("_snprintf", P, size_t, P, ...)(buf, room, f, __VA_ARGS__))
#define WP(room, f, ...) Q("_snwprintf " #room " " f, I("_snwprintf", P, size_t, P, ...)(wbuf, room, L##f, __VA_ARGS__))
#define NS(size, count, f, ...) Q("_snprintf_s " #size " " #count " " f, I("_snprintf_s", P, size_t, size_t, P, ...)(buf, size, count, f, __VA_ARGS__))
#define WS(size, count, f, ...) Q("_snwprintf_s " #size " " #count " " f, I("_snwprintf_s", P, size_t, size_t, P, ...)(wbuf, size, count, L##f, __VA_ARGS__))
#define NA(size, f, ...) Q("sprintf_s " #size " " f, I("sprintf_s", P, size_t, P, ...)(buf, size, f, __VA_ARGS__))
#define WA(size, f, ...) Q("swprintf_s " #size " " f, I("swprintf_s", P, size_t, P, ...)(wbuf, size, L##f, __VA_ARGS__))
    static const size_t cut = (size_t)-1;
    P none = no_page();
    char *n = at_end("abcdefgh", 8);
    WCHAR *w = at_end(L"abcdefgh", 16);
    // Full, or exactly full, before a bad text, and a bad text behind something.
    NP(4, "1234%s", none); WP(4, "1234%s", none); WP(4, "12345%s", none);
    NP(4, "%d%s", 1234, none); NP(4, "%d%s", 12345, none); WP(4, "%d%s", 12345, none);
    NP(4, "%s%s", "abcd", none); NP(4, "%s%s", "abcde", none); WP(4, "%s%s", L"abcde", none);
    NP(4, "%5c%s", 'x', none); NP(4, "%-5c%s", 'x', none); NP(4, "%05d%s", 1, none);
    NP(4, "%5d%s", 1, none); NP(4, "%.5d%s", 1, none); NP(4, "%-5d%s", 1, none);
    NP(4, "1234%%%s", none); NP(4, "1234%y%s", none); NP(4, "1234%Z%s", NULL, none);
    NP(40, "ab%s", none); WP(40, "ab%s", none); NP(40, "ab%d%s", 7, none); NP(40, "ab%9s", none);
    // One text that is longer than the room, and has no end.
    NP(4, "%s", n); WP(4, "%s", w); NP(4, "%S", w); WP(4, "%S", n);
    NP(4, "%.8s", n); NP(4, "%.9s", n); WP(4, "%.9s", w); NP(4, "%.9S", w); WP(4, "%.9S", n);
    NP(4, "%12s", n); NP(4, "%-12s", n); WP(4, "%12s", w); NP(4, "%12.9s", n);
    NP(4, "%Z", (&(STR){8, 8, n})); NP(4, "%Z", (&(STR){9, 9, n})); WP(4, "%wZ", (&(STR){18, 18, w})); WP(4, "%Z", (&(STR){9, 9, n}));
    // Is the format itself read on?
    Q("_snprintf 4 of a format without an end, 6", I("_snprintf", P, size_t, P, ...)(buf, 4, at_end("123456", 6)));
    Q("_snprintf 4 of a format without an end, 5", I("_snprintf", P, size_t, P, ...)(buf, 4, at_end("12345", 5)));
    Q("_snprintf 4 of a format without an end, 4", I("_snprintf", P, size_t, P, ...)(buf, 4, at_end("1234", 4)));
    Q("_snwprintf 4 of a format without an end, 6", I("_snwprintf", P, size_t, P, ...)(wbuf, 4, at_end(L"123456", 12)));
    Q("_snwprintf 4 of a format without an end, 5", I("_snwprintf", P, size_t, P, ...)(wbuf, 4, at_end(L"12345", 10)));
    Q("_snprintf 4 of a format that ends in a percent", I("_snprintf", P, size_t, P, ...)(buf, 4, at_end("12345%", 6)));
    // No size, no buffer, no room.
    Q("sprintf ab%s", I("sprintf", P, P, ...)(buf, "ab%s", none));
    Q("swprintf ab%s", I("swprintf", P, P, ...)(wbuf, L"ab%s", none));
    Q("_snprintf 0 1%s", I("_snprintf", P, size_t, P, ...)(buf, 0, "1%s", none));
    Q("_snprintf 0 %s", I("_snprintf", P, size_t, P, ...)(buf, 0, "%s", none));
    Q("_snwprintf 0 1%s", I("_snwprintf", P, size_t, P, ...)(wbuf, 0, L"1%s", none));
    Q("_snprintf NULL 0 1%s", I("_snprintf", P, size_t, P, ...)(NULL, 0, "1%s", none));
    P one[4] = {none, none, none, none};
    Q("_vscprintf 1%s", I("_vscprintf", P, P)("1%s", one));
    Q("_vscwprintf 1%s", I("_vscwprintf", P, P)(L"1%s", one));
    // The secure ones.
    NS(5, cut, "12345%s", none); WS(5, cut, "12345%s", none); NS(5, cut, "1234%s", none); NS(9, 3, "12345%s", none); WS(9, 3, "12345%s", none);
    NS(9, 3, "123%s", none); NS(5, 9, "12345%s", none); WS(5, 9, "12345%s", none); NS(5, 5, "12345%s", none); NS(5, 4, "12345%s", none);
    NS(9, 0, "1%s", none); NS(9, 0, "%s", none); WS(9, 0, "1%s", none);
    NA(5, "12345%s", none); WA(5, "12345%s", none); NA(5, "1234%s", none); WA(5, "1234%s", none);
    NS(5, cut, "12345%y", 1); WS(5, cut, "12345%y", 1); NS(9, 3, "12345%y", 1); WS(9, 3, "12345%y", 1); NS(5, 9, "12345%y", 1); NA(5, "12345%y", 1); WA(5, "12345%y", 1);
    NS(5, cut, "1234%y", 1); NS(9, 3, "123%y", 1); NA(5, "1234%y", 1); NS(9, 0, "%y", 1); NS(20, cut, "ab%ycd", 1); WS(20, cut, "ab%ycd", 1); NA(20, "ab%ycd", 1); WA(20, "ab%ycd", 1);
    NS(20, cut, "ab%s", none); WS(20, cut, "ab%s", none); NS(20, 9, "ab%s", none); NA(20, "ab%s", none); WA(20, "ab%s", none);
    NS(5, cut, "%s", n); NS(9, 3, "%.9s", n); NS(5, cut, "%d", 1234567); WS(9, 3, "%d", 1234567); NS(5, 9, "%9d", 1);
    NS(12, 12, "abc", 1); NS(12, 11, "abc", 1); NS(12, cut, "abc", 1); WS(12, 12, "abc", 1); WS(12, 11, "abc", 1); WS(12, cut, "abc", 1); NS(12, 3, "abc", 1);
    // Counted strings of a wrong length.
    STR odd = {5, 6, L"abcde"}, nul_odd = {5, 6, NULL}, unit = {1, 2, L"abcde"}, in_w = {10, 12, L"ab\0de"}, in_n = {5, 6, "ab\0de"}, wide = {10, 12, L"abcde"};
#define ZZ(f, ...) do { NP(40, f, __VA_ARGS__); WP(40, f, __VA_ARGS__); } while (0)
    ZZ("12%wZ34", &odd); ZZ("12%8wZ34", &odd); ZZ("12%wZ", &unit); ZZ("12%wZ34", &nul_odd); ZZ("12%lZ34", &wide); ZZ("12%lZ34", &odd);
    ZZ("%Z|", &in_n); ZZ("%wZ|", &in_w); ZZ("%hZ|", &in_n); ZZ("%6Z|", &in_n); ZZ("%-6Z|", &in_n);
    ZZ("%lwZ|", &wide); ZZ("%wlZ|", &wide); ZZ("%hwZ|", &wide); ZZ("%whZ|", &wide); ZZ("%llZ|", &wide); ZZ("%LZ|", &wide); ZZ("%IZ|", &wide); ZZ("%hlZ|", &wide); ZZ("%lhZ|", &wide);
    ZZ("%S|", (P)NULL); ZZ("%lZ|", NULL);
    NP(2, "12%wZ34", &odd); NP(1, "12%wZ34", &odd); WP(2, "12%wZ34", &odd);
    NS(20, cut, "12%wZ34", &odd); WS(20, cut, "12%wZ34", &odd); NA(20, "12%wZ34", &odd); WA(20, "12%wZ34", &odd); WS(20, cut, "%Z|", &in_n); WS(20, 9, "%lZ|", &wide); NS(9, 3, "12%wZ34", &odd);
    P string[4] = {&odd, &odd, &odd, &odd};
    Q("_vscprintf 12%wZ34", I("_vscprintf", P, P)("12%wZ34", string));
    Q("_vscwprintf 12%wZ34", I("_vscwprintf", P, P)(L"12%wZ34", string));
    Q("sprintf 12%wZ34", I("sprintf", P, P, ...)(buf, "12%wZ34", &odd));
    Q("swprintf 12%lZ34", I("swprintf", P, P, ...)(wbuf, L"12%lZ34", &wide));
}

/// What run E3 left open, and the same questions to the other two C runtimes.
static void others(void) {
    typedef struct { USHORT Length, Maximum; const void *Buffer; } STR;
    P none = no_page();
    char *n = at_end("abcdefgh", 8);
    WCHAR *w = at_end(L"abcdefgh", 16);
    NP(4, "%wZ", (&(STR){18, 18, w})); NP(4, "%Z", (&(STR){9, 9, n})); NP(40, "ab%Z", (&(STR){9, 9, n})); NP(40, "ab%wZ", (&(STR){18, 18, w})); NP(40, "ab%12wZ", (&(STR){18, 18, w}));
    WP(40, "ab%Z", (&(STR){9, 9, n})); WP(40, "ab%12wZ", (&(STR){18, 18, w}));
    NP(40, "%8wZ|", (&(STR){10, 12, L"ab\x100\x20AC" L"c"})); NP(40, "%8lZ|", (&(STR){5, 6, "abcde"})); NP(40, "%.3Z|", (&(STR){4, 4, NULL}));
    NP(40, "%lZ%s", (&(STR){10, 12, L"abcde"}), none); WP(40, "%lZ%s", (&(STR){10, 12, L"abcde"}), none);
    static const char *const names[] = {"ucrtbase.dll", "msvcrt.dll"};
    for (int k = 0; k < 2; k++) {
        const HMODULE m = LoadLibraryA(names[k]);
        char what[80];
#define G(name, ret, ...) ((ret(__cdecl *)(__VA_ARGS__))GetProcAddress(m, name))
#define A(name, tag, ...) do { sprintf(what, "%s %s %s", names[k], name, tag); if (GetProcAddress(m, name)) Q(what, __VA_ARGS__); else say("%s: none", what), out(); } while (0)
        P one[4] = {none, none, none, none}, number[4] = {(P)12345, none, none, none}, text[4] = {"abcde", none, none, none}, endless[4] = {n, none, none, none}, wendless[4] = {w, none, none, none};
        A("_vsnprintf", "4 12345%s", G("_vsnprintf", int, P, size_t, P, P)(buf, 4, "12345%s", one));
        A("_vsnprintf", "4 1234%s", G("_vsnprintf", int, P, size_t, P, P)(buf, 4, "1234%s", one));
        A("_vsnprintf", "4 %d%s", G("_vsnprintf", int, P, size_t, P, P)(buf, 4, "%d%s", number));
        A("_vsnprintf", "4 %s%s", G("_vsnprintf", int, P, size_t, P, P)(buf, 4, "%s%s", text));
        A("_vsnprintf", "40 ab%s", G("_vsnprintf", int, P, size_t, P, P)(buf, 40, "ab%s", one));
        A("_vsnprintf", "4 %s without an end", G("_vsnprintf", int, P, size_t, P, P)(buf, 4, "%s", endless));
        A("_vsnprintf", "0 1%s", G("_vsnprintf", int, P, size_t, P, P)(buf, 0, "1%s", one));
        A("_vsnwprintf", "4 12345%s", G("_vsnwprintf", int, P, size_t, P, P)(wbuf, 4, L"12345%s", one));
        A("_vsnwprintf", "40 ab%s", G("_vsnwprintf", int, P, size_t, P, P)(wbuf, 40, L"ab%s", one));
        A("_vsnprintf_s", "9 3 12345%s", G("_vsnprintf_s", int, P, size_t, size_t, P, P)(buf, 9, 3, "12345%s", one));
        A("_vsnprintf_s", "5 cut 12345%s", G("_vsnprintf_s", int, P, size_t, size_t, P, P)(buf, 5, (size_t)-1, "12345%s", one));
#define C(tag, o, room, f, args) A("__stdio_common_vsprintf", tag, G("__stdio_common_vsprintf", int, unsigned __int64, P, size_t, P, P, P)(o, buf, room, f, NULL, args))
#define D(tag, o, room, f, args) A("__stdio_common_vswprintf", tag, G("__stdio_common_vswprintf", int, unsigned __int64, P, size_t, P, P, P)(o, wbuf, room, f, NULL, args))
        C("legacy 4 12345%s", 1, 4, "12345%s", one); C("legacy 4 1234%s", 1, 4, "1234%s", one); C("legacy 40 ab%s", 1, 40, "ab%s", one); C("legacy 4 %d%s", 1, 4, "%d%s", number); C("legacy 4 %s without an end", 1, 4, "%s", endless);
        C("standard 4 12345%s", 2, 4, "12345%s", one); C("standard 40 ab%s", 2, 40, "ab%s", one); C("neither 4 12345%s", 0, 4, "12345%s", one);
        D("legacy 4 12345%s", 1, 4, L"12345%s", one); D("legacy 40 ab%s", 1, 40, L"ab%s", one); D("standard 4 12345%s", 2, 4, L"12345%s", one); D("legacy 4 %s without an end", 1, 4, L"%s", wendless);
        A("__stdio_common_vsnprintf_s", "9 3 12345%s", G("__stdio_common_vsnprintf_s", int, unsigned __int64, P, size_t, size_t, P, P, P)(0, buf, 9, 3, "12345%s", NULL, one));
        A("__stdio_common_vsnprintf_s", "5 cut 12345%s", G("__stdio_common_vsnprintf_s", int, unsigned __int64, P, size_t, size_t, P, P, P)(0, buf, 5, (size_t)-1, "12345%s", NULL, one));
#undef C
#undef D
    }
}

/// The scanners of the three C runtimes, and what the other two leave when they print. The first of
/// `place` and `size` is what a conversion stores to.
static HMODULE runtime[3];
static const char *const runtimes[3] = {"ucrtbase.dll", "msvcrt.dll", "ntdll.dll"};
static int scan(int k, BOOL secure, BOOL wide, const void *text, const void *format, P place, size_t size) {
    P a[4] = {place, (P)size, NULL, NULL};
    if (k == 0) {
        P f = (P)GetProcAddress(runtime[0], wide ? "__stdio_common_vswscanf" : "__stdio_common_vsscanf");
        return ((int(__cdecl *)(unsigned __int64, const void *, size_t, const void *, P, P))f)(2 | secure, text, (size_t)-1, format, NULL, a);
    }
    P f = (P)GetProcAddress(runtime[k], wide ? (secure ? "swscanf_s" : "swscanf") : (secure ? "sscanf_s" : "sscanf"));
    return ((int(__cdecl *)(const void *, const void *, ...))f)(text, format, place, size);
}
#define SCAN(tag, secure, text, format, size) do { \
        sprintf(what, "%s %s %s", runtimes[k], secure ? "scan_s" : "scan", tag); Q(what, scan(k, secure, FALSE, text, format, buf, size)); \
        if (k == 2 && !(secure)) continue; \
        sprintf(what, "%s w%s %s", runtimes[k], secure ? "scan_s" : "scan", tag); Q(what, scan(k, secure, TRUE, L##text, L##format, wbuf, size)); \
    } while (0)
#define SCAN_END(tag, secure, text, n, format, size) do { \
        sprintf(what, "%s %s of an end %s", runtimes[k], secure ? "scan_s" : "scan", tag); Q(what, scan(k, secure, FALSE, at_end(text, n), format, buf, size)); \
        if (k == 2 && !(secure)) continue; \
        sprintf(what, "%s w%s of an end %s", runtimes[k], secure ? "scan_s" : "scan", tag); Q(what, scan(k, secure, TRUE, at_end(L##text, 2 * (n)), L##format, wbuf, size)); \
    } while (0)
static void three_scanners(void) {
    char what[120];
    for (int k = 0; k < 3; k++) {
        runtime[k] = LoadLibraryA(runtimes[k]);
        SCAN("a space before %%", 0, " %5", "%%%d", 0); SCAN("a percent", 0, "%5", "%%%d", 0);
        SCAN("- %d", 0, "-", "%d", 0); SCAN("+ %u", 0, "+", "%u", 0); SCAN("- %i", 0, "-", "%i", 0); SCAN("- %x", 0, "-", "%x", 0);
        SCAN("- %1d", 0, "-", "%1d", 0); SCAN("- and a space %d", 0, "- 1", "%d", 0); SCAN("-x %d", 0, "-x", "%d", 0); SCAN("a- %*c%d", 0, "a-", "%*c%d", 0);
        SCAN("%[abc", 0, "abc", "%[abc", 0); SCAN("%[^c", 0, "abc", "%[^c", 0); SCAN("%[", 0, "abc", "%[", 0);
        SCAN("%s 3", 1, "abc", "%s", 3); SCAN("%s 0", 1, "abc", "%s", 0); SCAN("%3c 2", 1, "abc", "%3c", 2); SCAN("%[a-c] 3", 1, "abc", "%[a-c]", 3); SCAN("%[a-c] 0", 1, "abc", "%[a-c]", 0);
        SCAN_END("%8s", 1, "abcdefgh", 8, "%8s", 20); SCAN_END("%8s", 0, "abcdefgh", 8, "%8s", 0); SCAN_END("%8c", 0, "abcdefgh", 8, "%8c", 0); SCAN_END("%8[a-h]", 0, "abcdefgh", 8, "%8[a-h]", 0);
        SCAN_END("%*8s", 0, "abcdefgh", 8, "%*8s", 0); SCAN_END("%4d", 0, "1234", 4, "%4d", 0); SCAN_END("abcd", 0, "abcd", 4, "abcd", 0); SCAN_END("%c", 0, "a", 1, "%c", 0); SCAN_END("%2s", 0, "a", 1, "%2s", 0);
    }
    P none = no_page(), one[2] = {none, none}, end[2] = {at_end("abcdefgh", 8), none}, wend[2] = {at_end(L"abcdefgh", 16), none}, itself[2] = {buf, buf}, witself[2] = {wbuf, wbuf};
    for (int k = 0; k < 2; k++) {
        P n = (P)GetProcAddress(runtime[k], k ? "_vsnprintf" : "__stdio_common_vsprintf"), w = (P)GetProcAddress(runtime[k], k ? "_vsnwprintf" : "__stdio_common_vswprintf");
#define PRINT(f, to, tag, format, args) do { \
        sprintf(what, "%s print %s", runtimes[k], tag); \
        if (k) Q(what, ((int(__cdecl *)(P, size_t, const void *, P))f)(to, 40, format, args)); \
        else Q(what, ((int(__cdecl *)(unsigned __int64, P, size_t, const void *, P, P))f)(1, to, 40, format, NULL, args)); \
    } while (0)
        PRINT(n, buf, "ab%12s without an end", "ab%12s", end); PRINT(w, wbuf, "wide ab%12s without an end", k ? L"ab%12s" : L"ab%12ls", wend);
        PRINT(n, buf, "ab%12ls without an end", "ab%12ls", wend); PRINT(w, wbuf, "wide ab%hs without an end", L"ab%hs", end);
        PRINT(n, buf, "a format without an end", at_end("abcd", 4), one); PRINT(w, wbuf, "wide a format without an end", at_end(L"abcd", 8), one);
        PRINT(n, (strcpy(buf, "hello"), buf), "x%s of itself", "x%s", itself); PRINT(w, (wcscpy(wbuf, L"hello"), wbuf), "wide x%ls of itself", L"x%ls", witself);
        PRINT(n, (strcpy(buf, "hello"), buf), "%sx of itself", "%sx", itself);
        // What a file has of a text that could not be printed.
        char path[MAX_PATH + 20], got[40] = "";
        GetTempPathA(MAX_PATH, path), strcat(path, "m11crtprobe.tmp");
        P f = ((P(__cdecl *)(const char *, const char *))GetProcAddress(runtime[k], "fopen"))(path, "wb");
        P print = (P)GetProcAddress(runtime[k], k ? "vfprintf" : "__stdio_common_vfprintf");
        sprintf(what, "%s a file ab%%s", runtimes[k]);
        if (k) Q(what, ((int(__cdecl *)(P, const char *, P))print)(f, "ab%s", one));
        else Q(what, ((int(__cdecl *)(unsigned __int64, P, const char *, P, P))print)(1, f, "ab%s", NULL, one));
        ((int(__cdecl *)(P))GetProcAddress(runtime[k], "fclose"))(f);
        DWORD read = 0;
        HANDLE h = CreateFileA(path, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
        ReadFile(h, got, sizeof got - 1, &read, NULL), CloseHandle(h), DeleteFileA(path);
        say("%s: the file has %lu bytes: %s", what, read, got), out();
    }
}

static void (*const parts[])(void) = {ends_of_memory, nulls, searches, conversions, formats, scans, left_open, full, others, three_scanners};

/// This program again, with `arguments`.
static void part(const char *arguments) {
    char path[MAX_PATH], command[MAX_PATH + 40];
    STARTUPINFOA s = {sizeof s};
    PROCESS_INFORMATION p;
    DWORD code = 0;
    GetModuleFileNameA(NULL, path, sizeof path);
    sprintf(command, "\"%s\" %s", path, arguments);
    if (!CreateProcessA(NULL, command, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p)) { printf("part %s does not start: %lu\n", arguments, GetLastError()); return; }
    WaitForSingleObject(p.hProcess, INFINITE), GetExitCodeProcess(p.hProcess, &code);
    if (code) printf("part %s: exit %lx\n", arguments, code), fflush(stdout);
}

int main(int argc, char **argv) {
    for (int i = 0; i < 6; i++) {
        DWORD old;
        slots[i] = VirtualAlloc(NULL, 12288, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        VirtualProtect(slots[i] + 8192, 4096, PAGE_NOACCESS, &old);
    }
    char arguments[40];
    const int first = argc > 1 ? atoi(argv[1]) : 0;
    if (argc == 2) return parts[first % 10](), 0;
    for (int i = 0; argc < 2 && i < 10; i++) sprintf(arguments, "%d", i), part(arguments);
    for (int i = 0; argc < 2 && i < 6000; i += 500) sprintf(arguments, "%d 500", i), part(arguments);
    for (int i = first; argc > 2 && i < first + atoi(argv[2]); i++) random_call(i);
    if (argc < 2 || atoi(argv[2]) != 500) printf("end\n");
    return 0;
}
