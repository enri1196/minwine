// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, D962: shlwapi's PathStripPathA / PathStripPathW and UrlEscapeW, the
// three God of War Ragnarök's PsPcSdk.dll imports. PathStripPath over
// drive, UNC, relative and root paths; UrlEscapeW's default rules for the
// http, file, mailto and other schemes, each flag (SPACES_ONLY,
// DONT_ESCAPE_EXTRA_INFO, PERCENT, SEGMENT_ONLY, AS_UTF8,
// ASCII_URI_COMPONENT and PsPcSdk's 0x83000), characters past ASCII, the
// size protocol (S_OK with the count, E_POINTER with the size needed with
// its NUL) and E_INVALIDARG. The functions are looked up with
// GetProcAddress, so a missing export prints "missing". Golden from Wine;
// UTF-16 past ASCII prints as \uXXXX.
//
// With the argument "learn" (case m11_shlwapi_url_learn, self-checking,
// D49): URL_ESCAPE_ASCII_URI_COMPONENT alone and in PsPcSdk's 0x83000,
// where Wine 11.23 departs from Learn (it leaves "=", "+" and others as
// they are; D962). "FAIL <name> ..." for each difference and the failure
// count as the exit code.

#include "k32.h"

typedef void(WINAPI *strip_a_t)(char *);
typedef void(WINAPI *strip_w_t)(wchar_t *);
typedef HRESULT(WINAPI *escape_t)(const wchar_t *, wchar_t *, DWORD *, DWORD);

static strip_a_t strip_a;
static strip_w_t strip_w;
static escape_t escape;

static void wout(const wchar_t *s) {
    for (; *s; s++) {
        if (*s >= 0x20 && *s < 0x7F) {
            char c = (char)*s;
            out_n(&c, 1);
        } else {
            out("\\u");
            char b[4];
            for (int i = 0; i < 4; i++) b[i] = "0123456789ABCDEF"[(*s >> (12 - 4 * i)) & 15];
            out_n(b, 4);
        }
    }
}

static void acopy(char *d, const char *s) {
    while ((*d++ = *s++)) {}
}

static void wcopy(wchar_t *d, const wchar_t *s) {
    while ((*d++ = *s++)) {}
}

static void strip(const char *name, const char *a, const wchar_t *w) {
    char ab[64];
    wchar_t wb[64];
    acopy(ab, a);
    wcopy(wb, w);
    out("strip.");
    out(name);
    out(" A [");
    if (strip_a) {
        strip_a(ab);
        out(ab);
    } else {
        out("missing");
    }
    out("] W [");
    if (strip_w) {
        strip_w(wb);
        wout(wb);
    } else {
        out("missing");
    }
    out("]\n");
}

static void esc(const char *name, const wchar_t *url, DWORD flags) {
    wchar_t buf[256];
    DWORD n = 256;
    out("escape.");
    out(name);
    out(" ");
    if (!escape) {
        out("missing\n");
        return;
    }
    buf[0] = 0;
    HRESULT hr = escape(url, buf, &n, flags);
    hex((unsigned long)hr);
    out(" ");
    dec(n);
    out(" [");
    if (hr == S_OK) wout(buf);
    out("]\n");
}

static int failures;

static int weq(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}

// Learn: ASCII_URI_COMPONENT percent-encodes every ASCII character outside
// RFC 3986's unreserved set (A-Z a-z 0-9 - . _ ~), "%" included. On Windows "/" stays, and
// "?" and "#" and what follows them, unless the text is a segment (native run B39, D1450).
static void learn_check(const char *name, const wchar_t *url, DWORD flags, const wchar_t *want) {
    wchar_t buf[256];
    DWORD n = 256;
    buf[0] = 0;
    HRESULT hr = escape ? escape(url, buf, &n, flags) : E_FAIL;
    if (hr != S_OK || !weq(buf, want)) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        hex((unsigned long)hr);
        out(" [");
        wout(buf);
        out("] want [");
        wout(want);
        out("]\n");
    }
}

static int learn_mode(void) {
    const wchar_t *c = GetCommandLineW();
    int n = 0;
    while (c[n]) n++;
    while (n > 0 && c[n - 1] == L' ') n--;
    return n >= 5 && weq(c + n - 5, L"learn");
}

static void sizes(void) {
    const wchar_t *url = L"a b/c";
    wchar_t one[1] = {L'x'};
    wchar_t buf[32];
    DWORD n = 1;
    if (!escape) return;
    HRESULT hr = escape(url, one, &n, 0x2000);
    out("size.one ");
    hex((unsigned long)hr);
    out(" ");
    dec(n);
    out(" first unit ");
    dec(one[0]);
    out("\n");
    // The size asked for: the count and its NUL.
    DWORD need = n;
    n = need - 1;
    hr = escape(url, buf, &n, 0x2000);
    out("size.short ");
    hex((unsigned long)hr);
    out(" ");
    dec(n);
    out("\n");
    n = need;
    hr = escape(url, buf, &n, 0x2000);
    out("size.exact ");
    hex((unsigned long)hr);
    out(" ");
    dec(n);
    out(" [");
    if (hr == S_OK) wout(buf);
    out("]\n");
    n = 32;
    out("invalid.null_url ");
    hex((unsigned long)escape(0, buf, &n, 0));
    out("\ninvalid.null_out ");
    hex((unsigned long)escape(url, 0, &n, 0));
    out("\ninvalid.null_count ");
    hex((unsigned long)escape(url, buf, 0, 0));
    n = 0;
    out("\ninvalid.zero_count ");
    hex((unsigned long)escape(url, buf, &n, 0));
    out(" ");
    dec(n);
    out("\n");
}

void entry(void) {
    HMODULE m = LoadLibraryW(L"shlwapi.dll");
    if (m) {
        strip_a = (strip_a_t)(void *)GetProcAddress(m, "PathStripPathA");
        strip_w = (strip_w_t)(void *)GetProcAddress(m, "PathStripPathW");
        escape = (escape_t)(void *)GetProcAddress(m, "UrlEscapeW");
    }
    out("shlwapi loaded ");
    dec(m != 0);
    out("\n");
    if (learn_mode()) {
        const wchar_t *all = L"a b/c?d=e&f~g_h.i-j%#+";
        const wchar_t *want = L"a%20b%2Fc%3Fd%3De%26f~g_h.i-j%25%23%2B";
        learn_check("component", all, 0x80000, L"a%20b/c?d=e&f~g_h.i-j%#+");
        learn_check("pspcsdk", all, 0x83000, want);
        learn_check("component_reserved", L"!*'();:@$,[]", 0x80000, L"%21%2A%27%28%29%3B%3A%40%24%2C%5B%5D");
        out(failures ? "m11_shlwapi_url learn failed\n" : "m11_shlwapi_url learn ok\n");
        ExitProcess(failures);
    }

    strip("drive", "c:\\dir\\file.txt", L"c:\\dir\\file.txt");
    strip("trailing", "c:\\dir\\sub\\", L"c:\\dir\\sub\\");
    strip("root", "c:\\", L"c:\\");
    strip("drive_only", "c:", L"c:");
    strip("drive_rel", "c:file", L"c:file");
    strip("bare", "file.txt", L"file.txt");
    strip("unc_share", "\\\\server\\share", L"\\\\server\\share");
    strip("unc_file", "\\\\server\\share\\x.bin", L"\\\\server\\share\\x.bin");
    strip("spaces", "c:\\a dir\\a file", L"c:\\a dir\\a file");
    strip("slash", "dir/file", L"dir/file");
    strip("empty", "", L"");

    esc("http", L"http://h/a b?c d#e f", 0);
    esc("http_extra", L"http://h/a b?c d#e f", 0x02000000);
    esc("http_spaces", L"http://h/a b<c>?d e", 0x04000000);
    esc("http_percent", L"http://h/50% off", 0x1000);
    esc("http_unsafe", L"http://h/<a>\"{b}|\\^[c]`", 0);
    esc("http_control", L"http://h/a\tb\x7f", 0);
    esc("http_noslash", L"http:a b/c", 0);
    esc("segment", L"a b/c?d#e", 0x2000);
    esc("file_localhost", L"file://localhost/c:/x y", 0);
    esc("file_backslash", L"file:///c:\\a b#c", 0);
    esc("file_two", L"file://c:/x", 0);
    esc("mailto", L"mailto:a/b?c d#e", 0);
    esc("other", L"foo:a/b c", 0);
    esc("relative", L"dir/a b?c", 0);
    esc("latin", L"\x00e9\x20ac", 0);
    esc("utf8", L"\x00e9\x20ac", 0x40000);
    esc("utf8_pair", L"\xd83d\xde00", 0x40000);
    esc("utf8_lone", L"a\xd800z", 0x40000);
    sizes();
    out("m11_shlwapi_url done\n");
    ExitProcess(0);
}
