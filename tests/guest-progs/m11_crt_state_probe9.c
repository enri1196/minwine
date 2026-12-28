// level: kernel32-only
// cflags: -fno-builtin
//
// The ninth round of m11_crt_state_probe (D1463): what `mbstowcs_s`, `wcsrtombs_s` and
// `mbsrtowcs_s` leave in a buffer for each size and count, how msvcrt's buffer functions
// end a text, and its sizes in a wide scan. It judges nothing and prints no address.
#define NINTH_ROUND
#include "m11_crt_state_probe8.c"

static WCHAR w[24];

static void clean_wide(void) {
    for (int i = 0; i < 24; i++)
        w[i] = '#';
}

/// The call's result, then what is in the wide buffer.
#define WIDE(what, call) \
    do { \
        clean_wide(); \
        ASK(what, call); \
        say(" "); \
        for (int i_ = 0; i_ < 8; i_++) \
            unit(w[i_]), put(' '); \
        say("\n"); \
    } while (0)

static const char *const places[] = {"C", ".1252", ".437", ".UTF-8"};

static void counted_widths(void) {
    F(const char *, setlocale, (int, const char *));
    F(int, mbstowcs_s, (size_t *, WCHAR *, size_t, const char *, size_t));
    F(size_t, mbstowcs, (WCHAR *, const char *, size_t));
    F(int, mbsrtowcs_s, (size_t *, WCHAR *, size_t, const char **, size_t, void *));
    F(int, wcsrtombs_s, (size_t *, char *, size_t, const WCHAR **, size_t, void *));
    static const char *const texts[] = {"ab", "a\xc3\xa9", "a\xf0\x9f\x98\x80", "a\x80" "b", "\x80" "b", "ab\xe2"};
    static const WCHAR wide[][4] = {{'a', 'b', 0}, {'a', 0x20AC, 0}, {'a', 0x0436, 'b', 0}, {'a', 0xD83D, 0}};
    for (int l = 0; l < 4; l++) {
        setlocale(0, places[l]), say(places[l]), say("\n");
        for (int t = 0; t < 6; t++) {
            say("text "), number(t), say("\n");
            for (int size = 0; size < 5; size++) {
                for (int count = -1; count < 4; count++) {
                    size_t n = 7;
                    say("size "), number(size), say(" count "), number(count), say("\n");
                    WIDE("mbstowcs_s", mbstowcs_s(&n, w, (size_t)size, texts[t], (size_t)count));
                    say("   gives "), number((int)n), say("\n");
                    n = 7;
                    if (mbsrtowcs_s) {
                        unsigned state[2] = {0};
                        const char *at = texts[t];
                        WIDE("mbsrtowcs_s", mbsrtowcs_s(&n, w, (size_t)size, &at, (size_t)count, state));
                        say("   gives "), number((int)n), say(" at "), number(at ? (int)(at - texts[t]) : -1), say("\n");
                    }
                    n = 7;
                    if (wcsrtombs_s && t < 4) {
                        unsigned state[2] = {0};
                        const WCHAR *at = wide[t];
                        ANSWER("wcsrtombs_s", wcsrtombs_s(&n, b, (size_t)size, &at, (size_t)count, state));
                        say("   gives "), number((int)n), say(" at "), number(at ? (int)(at - wide[t]) : -1), say("\n");
                    }
                }
                WIDE("mbstowcs", (int)mbstowcs(w, texts[t], (size_t)size));
            }
            size_t n = 7;
            WIDE("mbstowcs_s without a buffer", mbstowcs_s(&n, 0, 0, texts[t], 0));
            say("   gives "), number((int)n), say("\n");
            WIDE("mbstowcs without a buffer", (int)mbstowcs(0, texts[t], 0));
        }
    }
    setlocale(0, "C");
}

typedef int(__cdecl *Counted)(char *, size_t, const char *, VA);
typedef int(__cdecl *WideCounted)(WCHAR *, size_t, const WCHAR *, VA);
typedef int(__cdecl *Limited)(char *, size_t, size_t, const char *, VA);
typedef int(__cdecl *WideLimited)(WCHAR *, size_t, size_t, const WCHAR *, VA);

static void old_buffers(void) {
    if (ucrt)
        return;
    static const char *const names[] = {"_vsnprintf", "_vsnprintf_c", "vsprintf_s", "_vsprintf_p"};
    static const char *const wide_names[] = {"_vsnwprintf", "vswprintf_s", "_vswprintf_c", "vswprintf"};
    static const char *const forms[] = {"", "ab", "%1$d", "ab%y", "ab%5", "ab%n", "ab%5%", "ab%lc", "ab%hld"};
    static const WCHAR *const wide_forms[] = {L"", L"ab", L"%1$d", L"ab%y", L"ab%5", L"ab%n", L"ab%5%", L"ab%hc", L"ab%hld"};
    for (int i = 0; i < 9; i++) {
        FOUR args = {(void *)(size_t)(i == 7 ? 0x20AC : 7), 0, 0, 0};
        for (int k = 0; k < 4; k++) {
            Counted f = (Counted)(void *)GetProcAddress(module, names[k]);
            WideCounted g = (WideCounted)(void *)GetProcAddress(module, wide_names[k]);
            say(forms[i]), say(f ? "\n" : " (none)\n");
            for (int size = 0; size < 6 && f; size++) {
                say("size "), number(size), say("\n");
                ANSWER(names[k], f(b, (size_t)size, forms[i], (VA)&args));
            }
            if (f)
                ANSWER("  of NULL", f(0, 0, forms[i], (VA)&args));
            say(g ? "" : " (none)\n");
            for (int size = 0; size < 6 && g; size++) {
                say("size "), number(size), say("\n");
                WIDE(wide_names[k], g(w, (size_t)size, wide_forms[i], (VA)&args));
            }
            if (g)
                WIDE("  of NULL", g(0, 0, wide_forms[i], (VA)&args));
        }
        Limited f = (Limited)(void *)GetProcAddress(module, "_vsnprintf_s");
        WideLimited g = (WideLimited)(void *)GetProcAddress(module, "_vsnwprintf_s");
        for (int size = 0; size < 6; size++)
            for (int count = -1; count < 5; count++) {
                say("size "), number(size), say(" count "), number(count), say("\n");
                ANSWER("_vsnprintf_s", f(b, (size_t)size, (size_t)count, forms[i], (VA)&args));
                WIDE("_vsnwprintf_s", g(w, (size_t)size, (size_t)count, wide_forms[i], (VA)&args));
                if (size == 0)
                    ANSWER("_vsnprintf_s of NULL", f(0, 0, (size_t)count, forms[i], (VA)&args));
            }
    }
}

static void old_wide_scans(void) {
    static const WCHAR *const forms[] = {L"%s",  L"%S",  L"%hs", L"%ls",  L"%hhs", L"%ws",  L"%lhs", L"%hls", L"%lls", L"%js", L"%I64s",
                                         L"%Ls", L"%Fs", L"%Ns", L"%c",   L"%C",   L"%hc",  L"%lc",  L"%[a]", L"%h[a]", L"%l[a]", L"%hS",
                                         L"%lS", L"%f",  L"%lf", L"%hd",  L"%lld", L"%3c",  L"%*3c", L"%zd",  L"%zs",  L"%Id", L"%If"};
    for (int i = 0; i < (int)(sizeof forms / sizeof *forms); i++)
        for (int text = 0; text < 2; text++) {
            number(i), say(text ? " of a1\n" : " of 1.5\n");
            if (ucrt) {
                F(int, __stdio_common_vswscanf, (unsigned long long, const WCHAR *, size_t, const WCHAR *, void *, void *));
                void *list[] = {b, b + 8, b + 16};
                ANSWER("  scan", __stdio_common_vswscanf(2, text ? L"a1" : L"1.5", (size_t)-1, forms[i], 0, list));
            } else {
                F(int, swscanf, (const WCHAR *, const WCHAR *, ...));
                ANSWER("  scan", swscanf(text ? L"a1" : L"1.5", forms[i], b, b + 8, b + 16));
            }
        }
}

void ninth_round(void) {
    static const PART parts[] = {counted_widths, old_buffers, old_wide_scans};
    in_children(parts, 3, 9);
}

#ifndef TENTH_ROUND
void entry(void) { ninth_round(); }
#endif
