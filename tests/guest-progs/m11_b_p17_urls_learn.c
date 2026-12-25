// level: crt
// link: shlwapi
//
// M11, D1324: shlwapi's URL functions where Learn and Wine differ, Learn's
// UrlFixup program, and what minwine infers where Learn is silent. The
// "observe" lines, and every check whose name begins "inferred", are for a
// native run to confirm.
#define _WIN32_IE 0x0700
#define _WIN32_WINNT 0x0A00
#define NTDDI_VERSION 0x0A000000
#include "m11_b_p17.h"
#include <intshcut.h>

static WCHAR w[2048];
static char a[2048];
static DWORD n;

static void combine(const char *name, const WCHAR *base, const WCHAR *relative, const WCHAR *want) {
    n = 2048;
    check(name, UrlCombineW(base, relative, w, &n, 0) == S_OK && same_w(w, want) && n == wcslen(want));
}

static void canon(const char *name, const WCHAR *url, DWORD flags, const WCHAR *want) {
    n = 2048;
    check(name, UrlCanonicalizeW(url, w, &n, flags) == S_OK && same_w(w, want) && n == wcslen(want));
}

static void show(const char *name, const WCHAR *url, DWORD flags) {
    n = 2048;
    w[0] = 0;
    observe(name, UrlCanonicalizeW(url, w, &n, flags));
    observe_text(name, w);
}

typedef HRESULT(WINAPI *fixup_t)(PCWSTR, PWSTR, DWORD);
static fixup_t fix;

static void fixup(const char *name, const WCHAR *url, const WCHAR *want) {
    HRESULT hr = fix(url, w, 256);
    check(name, want ? hr == S_OK && same_w(w, want) : hr == S_FALSE);
}

int main(void) {
    const WCHAR *base = L"http://a/b/c/d;p?q";
    combine("rfc query", base, L"?y", L"http://a/b/c/d;p?y");
    combine("rfc fragment", base, L"#s", L"http://a/b/c/d;p?q#s");
    combine("rfc empty", base, L"", L"http://a/b/c/d;p?q");
    combine("rfc host", base, L"//g", L"http://g/");
    combine("rfc dots in query", base, L"g?y/../x", L"http://a/b/c/g?y/../x");
    combine("rfc other scheme", base, L"other:x", L"other:x");
    combine("inferred above root", L"odd://box/one/two", L"../../../three", L"odd://box/three");
    combine("inferred help query", L"mk:@MSITStore:D:\\guide.chm::/a/b.htm", L"?q", L"mk:@MSITStore:D:\\guide.chm::/a/b.htm?q");
    combine("inferred own scheme", L"odd:/one/two", L"odd:three", L"odd:/one/three");
    combine("inferred no root", L"odd:one/two", L"three", L"odd:one/three");
    // Learn: "a scheme that is not followed by two slashes".
    check("opaque", UrlIsOpaqueW(L"odd:/one") && UrlIsOpaqueA("odd:one") && UrlIsOpaqueW(L"mk:@MSITStore:D:\\guide.chm::/a"));
    observe("opaque http", UrlIsOpaqueW(L"http:box"));
    observe("opaque file", UrlIsOpaqueW(L"file:box"));
    observe("opaque other", UrlIsOpaqueW(L"odd:one"));
    n = 2048;
    UrlCombineW(base, L"/../g", w, &n, 0);
    observe_text("dots first", w);
    n = 2048;
    UrlCombineW(base, L"../../../g", w, &n, 0);
    observe_text("above the root", w);
    n = 2048;
    UrlCombineW(L"odd:/one/two", L"../../three", w, &n, 0);
    observe_text("above another root", w);
    combine("inferred file root", L"file:///D:/one/two", L"/three", L"file:///D:/three");
    canon("first-dots", L"http://box.test/../one/./two", 0, L"http://box.test/../one/./two");
    canon("inferred case", L"HTTP://Pat@Box.Test/Up", 0, L"http://Pat@box.test/Up");
    canon("inferred blanks", L" \thttp://box.test/a\n ", 0, L"http://box.test/a");
    canon("inferred path", L"D:\\my maps\\a.map", 0, L"file:///D:/my%20maps/a.map");
    canon("inferred host-case-unc", L"\\\\box\\share", 0, L"file://box/share");
    canon("keeps ? and #", L"http://box.test/a%3Fb%23c", URL_UNESCAPE, L"http://box.test/a%3Fb%23c");
    canon("percent", L"http://box.test/a%20b", URL_ESCAPE_PERCENT, L"http://box.test/a%2520b");
    canon("utf8", L"http://box.test/\x20ac", URL_ESCAPE_AS_UTF8, L"http://box.test/%E2%82%AC");
    canon("opaque-spaces", L"mailto:a b", URL_ESCAPE_SPACES_ONLY, L"mailto:a b");
    canon("opaque-unsafe", L"mailto:a b", URL_ESCAPE_UNSAFE, L"mailto:a%20b");
    canon("pluggable", L"other://box/a/../b", URL_PLUGGABLE_PROTOCOL, L"other://box/a/../b");
    show("apostrophe", L"http://box.test/a'b`c", URL_ESCAPE_UNSAFE);
    show("query unsafe", L"http://box.test/a?b c", URL_ESCAPE_UNSAFE);
    show("port 80", L"http://box.test:80/", 0);

    // Learn: "[out, optional]".
    n = 0;
    check("combine-count", UrlCombineW(base, L"g", NULL, &n, 0) == E_POINTER && n == 15);
    check("inferred null", UrlCanonicalizeW(NULL, w, &n, 0) == E_INVALIDARG && UrlHashA(NULL, (BYTE *)a, 4) == E_INVALIDARG
        && UrlIsW(NULL, URLIS_URL) == FALSE && UrlGetLocationA(NULL) == NULL);
    n = 2048;
    check("inferred long-prefix", UrlCreateFromPathW(L"\\\\?\\D:\\a", w, &n, 0) == E_INVALIDARG);

    // Learn: "The location is the segment of the URL starting with a ? or #".
    const WCHAR *url = L"http://box.test/a?b#c";
    check("location-query", AT(UrlGetLocationW(url), url) == 17);
    const char *file = "file:///D:/a?b";
    check("location-file", AT(UrlGetLocationA(file), file) == 12);

    strcpy(a, "%C3%A9");
    check("unescape-utf8", UrlUnescapeW(wcscpy(w, L"%C3%A9%E2%82%AC"), NULL, NULL, URL_UNESCAPE_INPLACE | URL_UNESCAPE_AS_UTF8) == S_OK
        && same_w(w, L"\xe9\x20ac"));
    n = 2048;
    check("inferred part-empty", UrlGetPartW(L"http://box.test:/", w, &n, URL_PART_PORT, 0) == S_FALSE && same_w(w, L"") && n == 0);
    n = 2048;
    check("part-other", UrlGetPartW(L"odd://pat@box/", w, &n, URL_PART_USERNAME, 0) == S_OK && same_w(w, L"pat"));
    n = 2048;
    observe("part none", UrlGetPartW(L"http://box.test/", w, &n, URL_PART_PORT, 0));
    n = 2048;
    observe("part no host", UrlGetPartW(L"mailto:pat@box.test", w, &n, URL_PART_PORT, 0));
    n = 2048;
    check("inferred part-keep", UrlGetPartW(L"http://box.test/", w, &n, URL_PART_HOSTNAME, URL_PARTFLAG_KEEPSCHEME) == S_OK
        && same_w(w, L"http:box.test"));
    n = 2048;
    check("apply-force", UrlApplySchemeW(L"box.test:8080", w, &n, URL_APPLY_DEFAULT) == S_FALSE);
    n = 2048;
    check("apply-forced", UrlApplySchemeW(L"box.test:8080", w, &n, URL_APPLY_DEFAULT | URL_APPLY_FORCEAPPLY) == S_OK
        && same_w(w, L"http://box.test:8080"));
    check("appliable", UrlIsW(L"www.box.test", URLIS_APPLIABLE) && !UrlIsA("box", URLIS_APPLIABLE));
    observe("no history about", UrlIsNoHistoryW(L"about:blank"));
    observe("no history mailto", UrlIsNoHistoryW(L"mailto:pat@box.test"));

    PARSEDURLA q = {sizeof q};
    check("parse-file", ParseURLA("file://D:\\a.map", &q) == S_OK && q.cchSuffix == 8 && q.nScheme == URL_SCHEME_FILE);
    check("is-query", UrlIsW(L"http://box.test/a?b", URLIS_HASQUERY) && !UrlIsA("http://box.test/a", URLIS_HASQUERY));
    check("inferred no-history", UrlIsNoHistoryA("javascript:a()") && !UrlIsNoHistoryW(L"http://box.test/"));

    // Learn's program and its output.
    fix = (fixup_t)(void *)proc_of("shlwapi.dll", "UrlFixupW");
    fixup("fix right", L"http://www.microsoft.com", L"http://www.microsoft.com");
    fixup("fix slashes", L"http:www.microsoft.com", L"http://www.microsoft.com");
    fixup("fix mail", L"mail:someone@example.com", L"mailto:someone@example.com");
    fixup("fix abc", L"abc:def", NULL);
    fixup("fix none", L"someone@example.com", NULL);
    fixup("fix htpp", L"htpp:wwwmicrosoft.com", L"http://wwwmicrosoft.com");
    fixup("fix htps", L"htps:\\\\www.microsoft.com", L"http://www.microsoft.com");
    fixup("fix htttp", L"htttp://box.test", L"http://box.test");
    fixup("fix htp", L"htp://box.test", L"http://box.test");
    check("inferred fix-small", fix(L"http://box.test", w, 4) == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER));

    // The values themselves are minwine's own: Learn names no function.
    BYTE hash[4];
    HashData((BYTE *)"abcd", 4, hash, 4);
    observe("hash of abcd", hash[0] | hash[1] << 8 | hash[2] << 16);
    printf("failures: %d\n", fails);
    return fails != 0;
}
