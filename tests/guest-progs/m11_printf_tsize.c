// level: crt
// cflags: -Wno-format -Wno-format-invalid-specifier -Wno-format-extra-args
//
// M11 (D864): UCRT's `T` size prefix. mfc140u.dll builds its satellite
// DLL's name with _snwprintf_s(buf, 0x112, 0x111, L"%TsMFC140%Ts.DLL", ...)
// (options 4, observed in The Last of Us Part I run r24). Learn's "Format
// specification syntax" lists no `T` prefix; D864 infers the rule from
// that call: with `s` and `c`, `T` takes an argument as wide as the format
// string, narrow in the printf functions and wide in the wprintf ones,
// whatever the legacy wide specifier option says.
//
//   sprintf_s, _snprintf_s        %Ts and %Tc narrow, width, precision, '-'
//   swprintf_s, _snwprintf_s      %Ts and %Tc wide, width, precision, '-'
//   __stdio_common_vsnwprintf_s   options 4 (MFC's call) and options 0 (ISO
//                                 wide specifiers): %Ts stays wide
//   _sprintf_p, _swprintf_p       %1$Ts with positions
//
// "FAIL <what>" for each difference, the failure count as the exit code;
// the golden is Wine's (it agrees). `T` with other conversions, and
// `%TS`/`%TC`, are not documented and not exercised.
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

static void narrow(const char *what, int r, const char *got, const char *want) {
    if (r != (int)strlen(want) || strcmp(got, want) != 0)
        FAIL("%s: ret %d [%s], want %d [%s]", what, r, got, (int)strlen(want), want);
    else
        printf("%s: ok\n", what);
}

static void wide(const char *what, int r, const wchar_t *got, const wchar_t *want) {
    if (r != (int)wcslen(want) || wcscmp(got, want) != 0) {
        char g[128], w[128];
        size_t i;
        for (i = 0; got[i] && i < sizeof g - 1; i++)
            g[i] = got[i] < 0x80 ? (char)got[i] : '?';
        g[i] = 0;
        for (i = 0; want[i] && i < sizeof w - 1; i++)
            w[i] = want[i] < 0x80 ? (char)want[i] : '?';
        w[i] = 0;
        FAIL("%s: ret %d [%s], want %d [%s]", what, r, g, (int)wcslen(want), w);
    } else {
        printf("%s: ok\n", what);
    }
}

static int common_snw(unsigned __int64 options, wchar_t *buf, size_t size, size_t count, const wchar_t *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = __stdio_common_vsnwprintf_s(options, buf, size, count, fmt, NULL, ap);
    va_end(ap);
    return r;
}

int main(void) {
    char b[64];
    wchar_t w[0x112];
    int r;

    r = sprintf_s(b, sizeof b, "[%Ts][%6Ts][%-6Ts|][%.2Ts]", "abc", "abc", "abc", "abc");
    narrow("sprintf_s %Ts", r, b, "[abc][   abc][abc   |][ab]");
    r = sprintf_s(b, sizeof b, "[%Tc][%3Tc][%-3Tc|]", 'x', 'y', 'z');
    narrow("sprintf_s %Tc", r, b, "[x][  y][z  |]");
    r = _snprintf_s(b, sizeof b, _TRUNCATE, "%Ts-%Tc", "mfc", '!');
    narrow("_snprintf_s %Ts %Tc", r, b, "mfc-!");

    r = swprintf_s(w, 64, L"[%Ts][%6Ts][%-6Ts|][%.2Ts]", L"abc", L"abc", L"abc", L"abc");
    wide("swprintf_s %Ts", r, w, L"[abc][   abc][abc   |][ab]");
    r = swprintf_s(w, 64, L"[%Tc][%3Tc][%-3Tc|]", L'x', L'y', (wchar_t)0x263a);
    wide("swprintf_s %Tc", r, w, L"[x][  y][\x263a  |]");
    r = _snwprintf_s(w, 0x112, 0x111, L"%TsMFC140%Ts.DLL", L"", L"u");
    wide("_snwprintf_s MFC's name", r, w, L"MFC140u.DLL");

    // MFC's exact call, then with ISO wide specifiers (%s narrow, %Ts wide).
    r = common_snw(4, w, 0x112, 0x111, L"%TsMFC140%Ts.DLL", L"", L"u");
    wide("__stdio_common_vsnwprintf_s options 4", r, w, L"MFC140u.DLL");
    r = common_snw(0, w, 0x112, 0x111, L"%Ts|%s|%-3Tc|", L"wide", "narrow", L'c');
    wide("__stdio_common_vsnwprintf_s options 0", r, w, L"wide|narrow|c  |");

    r = _sprintf_p(b, sizeof b, "%2$Ts %1$Ts", "b", "a");
    narrow("_sprintf_p %2$Ts %1$Ts", r, b, "a b");
    r = _swprintf_p(w, 64, L"%2$Ts %1$Ts", L"b", L"a");
    wide("_swprintf_p %2$Ts %1$Ts", r, w, L"a b");

    printf("failures: %d\n", failures);
    return failures;
}
