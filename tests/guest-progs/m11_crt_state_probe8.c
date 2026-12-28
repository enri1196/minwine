// level: kernel32-only
// cflags: -fno-builtin
//
// Questions that native run C18 left open about ucrtbase and msvcrt (D1463): sizes before
// the floating conversions and before `%[` in a scan, how `printf` into a buffer ends with
// no buffer, with none of its places left and in the positional forms, and `wcstombs_s`
// with a count. It judges nothing and prints no address.
#define EIGHTH_ROUND
#include "m11_crt_state_probe7.c"

static char b[24];

static void clean(void) {
    for (int i = 0; i < 24; i++)
        b[i] = '#';
}

/// The call's result, then what is in the buffer.
#define ANSWER(what, call) \
    do { \
        clean(); \
        ASK(what, call); \
        bytes(b, 12); \
    } while (0)

static void scan_sizes(void) {
    static const char *const forms[] = {"%llf", "%wf",  "%If",   "%I64f", "%I32f", "%jf",   "%zf",  "%tf",  "%Tf",
                                        "%T[a]", "%w[a]", "%lc", "%Tc",   "%hc",   "%I6d",  "%Id",  "%hd",  "%wd",
                                        "%Ld",   "%hs",   "%N[a]", "%Ns", "%Fs",   "%lhd", "%hld", "%lls", "%5%"};
    for (int i = 0; i < (int)(sizeof forms / sizeof *forms); i++) {
        for (int text = 0; text < 2; text++) {
            say(forms[i]), say(text ? " of a1\n" : " of 1.5\n");
            if (ucrt) {
                F(int, __stdio_common_vsscanf,
                  (unsigned long long, const char *, size_t, const char *, void *, void *));
                void *list[] = {b, b + 8, b + 16};
                ANSWER("  scan", __stdio_common_vsscanf(0, text ? "a1" : "1.5", (size_t)-1, forms[i], 0, list));
            } else {
                F(int, sscanf, (const char *, const char *, ...));
                ANSWER("  scan", sscanf(text ? "a1" : "1.5", forms[i], b, b + 8, b + 16));
            }
        }
    }
}

typedef int(__cdecl *Into)(unsigned long long, char *, size_t, const char *, void *, __builtin_va_list);

static int into(const char *name, unsigned options, char *out, size_t count, const char *format, ...) {
    Into f = (Into)(void *)GetProcAddress(module, name);
    if (!f)
        return 99999;
    __builtin_va_list va;
    __builtin_va_start(va, format);
    int n = f(options, out, count, format, 0, va);
    __builtin_va_end(va);
    return n;
}

static void ends_of_buffers(void) {
    static const char *const names[] = {"__stdio_common_vsprintf", "__stdio_common_vsprintf_p", "__stdio_common_vsprintf_s"};
    static const char *const forms[] = {"", "ab", "%1$d", "ab%hld", "%5%", "a%5"};
    for (int k = 0; k < 3; k++)
        for (unsigned options = 0; options < 4; options++)
            for (int i = 0; i < 6; i++) {
                say(forms[i]), say(" options "), number((int)options), say("\n");
                ANSWER(names[k], into(names[k], options, 0, 0, forms[i], 7));
                ANSWER(names[k], into(names[k], options, b, 0, forms[i], 7));
                ANSWER(names[k], into(names[k], options, b, 1, forms[i], 7));
                ANSWER(names[k], into(names[k], options, b, 2, forms[i], 7));
                ANSWER(names[k], into(names[k], options, b, 5, forms[i], 7));
            }
    static const size_t sizes[] = {0, 1, 2, 3, 6}, counts[] = {0, 1, 2, 3, 6, (size_t)-1};
    for (int i = 0; i < 2; i++)
        for (int k = 0; k < 5; k++)
            for (int j = 0; j < 6; j++) {
                say(forms[i]), say(" size "), number((int)sizes[k]), say(" count "), number((int)counts[j]), say("\n");
                ANSWER("_vsnprintf_s", narrow_text(2, 0, b, sizes[k], counts[j], forms[i], b));
                ANSWER("_vsnprintf_s of NULL", narrow_text(2, 0, 0, sizes[k], counts[j], forms[i], b));
            }
}

static void counted_texts(void) {
    F(const char *, setlocale, (int, const char *));
    F(int, wcstombs_s, (size_t *, char *, size_t, const WCHAR *, size_t));
    F(size_t, wcstombs, (char *, const WCHAR *, size_t));
    static const WCHAR texts[][4] = {{'a', 'b', 0}, {'a', 0x20AC, 0}, {'a', 0x0436, 'b', 0}, {'a', 0xD83D, 0}};
    static const char *const names[] = {"C", ".1252", ".437", ".UTF-8"};
    for (int l = 0; l < 4; l++) {
        setlocale(0, names[l]), say(names[l]), say("\n");
        for (int t = 0; t < 4; t++) {
            say("text "), number(t), say("\n");
            for (int size = 0; size < 6; size++) {
                for (int count = -1; count < 4; count++) {
                    size_t n = 7;
                    say("size "), number(size), say(" count "), number(count), say("\n");
                    ANSWER("wcstombs_s", wcstombs_s(&n, b, (size_t)size, texts[t], (size_t)count));
                    say("   gives "), number((int)n), say("\n");
                }
                ANSWER("wcstombs", (int)wcstombs(b, texts[t], (size_t)size));
            }
            ANSWER("wcstombs without a buffer", (int)wcstombs(0, texts[t], 0));
        }
    }
    setlocale(0, "C");
}

void eighth_round(void) {
    static const PART parts[] = {ends_of_buffers, scan_sizes, counted_texts};
    in_children(parts, 3, 0);
}

#ifndef NINTH_ROUND
void entry(void) { eighth_round(); }
#endif
