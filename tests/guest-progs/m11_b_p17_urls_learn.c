// level: crt
// link: shlwapi
//
// M11, D1324: shlwapi's URL functions where Windows, Learn and Wine differ,
// Learn's UrlFixup program, and what minwine infers where Learn is silent.
// native() holds what the probe of run 51923981536 (Windows Server 2025, both
// widths) shows, with other hosts:
// docs/m11-evidence/base-api-waves/r1/probes/m11_waves_text_probe-stdout.txt. The
// "observe" lines, and every check whose name begins "inferred", are for a
// native run to confirm.
// Native run 52106714478 (x64 and x86) passed the checks below, the "inferred"
// ones too, or they were corrected to its answer (D1418). What it refuted
// without showing Windows' answer is an "observe" line with a comment.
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

/// `UrlGetPart` with both flags: the result, and the text when it is one.
static void part(const char *name, const char *url, DWORD part, HRESULT hr, const char *bare, const char *kept) {
    int ok = 1;
    for (DWORD flags = 0; flags <= URL_PARTFLAG_KEEPSCHEME; flags++) {
        const char *want = flags ? kept : bare;
        n = 2048;
        HRESULT got = UrlGetPartA(url, a, &n, part, flags);
        ok &= got == (want && !*want ? S_FALSE : hr) && (want ? same_a(a, want) && n == strlen(want) : n == 2048);
    }
    check(name, ok);
}

static void native(void) {
    // RFC 3986 has the base itself here.
    combine("native empty", L"http://box.test/one/two", L"", L"http://box.test/one/");
    combine("native above a host", L"http://box.test", L"../two", L"http://box.test/two");
    combine("native above the root", L"http://box.test/one/two", L"../../../three", L"http://box.test/three");
    combine("native rooted dots", L"http://box.test/one", L"/../two", L"http://box.test/../two");
    combine("native host dots", L"http://box.test/one", L"//cup.test/../two", L"http://cup.test/../two");
    combine("native after opaque", L"mailto:pat", L"rick", L"mailto:patrick");
    WCHAR own[] = L"http:../one";
    canon("native http up", own, 0, L"http:one");
    canon("native http plain", own, URL_DONT_SIMPLIFY, L"http:../one");
    canon("native up", L"../one", 0, L"../one");
    canon("native rooted up", L"/../one", 0, L"/../one");
    canon("native other scheme", L"odd://box.test/../one", 0, L"odd://box.test/../one");
    part("native part host", "http://pat:pw@box.test:81/a?q", URL_PART_HOSTNAME, S_OK, "box.test", "http:box.test");
    part("native part port", "http://pat:pw@box.test:81/a?q", URL_PART_PORT, S_OK, "81", "http:81");
    part("native part query", "http://pat:pw@box.test:81/a?q", URL_PART_QUERY, S_OK, "q", "q");
    part("native part scheme", "http://box.test/a", URL_PART_SCHEME, S_OK, "http", "http");
    part("native part no query", "http://box.test/a", URL_PART_QUERY, S_OK, "", "");
    part("native part empty query", "http://box.test/a?", URL_PART_QUERY, S_OK, "", "");
    part("native part no scheme", "one/two", URL_PART_SCHEME, S_OK, "", "");
    part("native part no name", "http://:81/", URL_PART_HOSTNAME, S_OK, "", "http:");
    part("native part file host", "file:///D:/a", URL_PART_HOSTNAME, S_OK, "", "");
    part("native part none", "http://box.test/", URL_PART_PORT, E_INVALIDARG, NULL, NULL);
    part("native part file port", "file:///D:/a", URL_PART_PORT, E_FAIL, NULL, NULL);
    part("native part no host", "http:one", URL_PART_HOSTNAME, E_FAIL, NULL, NULL);
    part("native part 0", "http://box.test/", 0, E_INVALIDARG, NULL, NULL);
    part("native part 7", "http://box.test/", 7, E_UNEXPECTED, NULL, NULL);
    // Learn: "a scheme that is not followed by two slashes".
    check("native opaque", UrlIsOpaqueA("mailto:pat") && UrlIsOpaqueW(L"about:blank") && UrlIsA("javascript:a", URLIS_OPAQUE));
    check("native not opaque", !UrlIsOpaqueA("news:a") && !UrlIsOpaqueW(L"odd:one") && !UrlIsA("file:one", URLIS_OPAQUE));
    // The answer is 4, not TRUE.
    check("native no history", UrlIsA("about:blank", URLIS_NOHISTORY) == 4 && UrlIsW(L"javascript:a", URLIS_NOHISTORY) == 4
        && !UrlIsA("mailto:pat", URLIS_NOHISTORY));
    check("native not appliable", !UrlIsA("http://box.test", URLIS_APPLIABLE) && !UrlIsW(L"about:blank", URLIS_APPLIABLE));
    check("native directory", UrlIsA("http://box.test", URLIS_DIRECTORY) == TRUE && !UrlIsA("http:box", URLIS_DIRECTORY));
}

int main(void) {
    native();
    const WCHAR *base = L"http://a/b/c/d;p?q";
    combine("rfc query", base, L"?y", L"http://a/b/c/d;p?y");
    combine("rfc fragment", base, L"#s", L"http://a/b/c/d;p?q#s");
    combine("inferred empty query", base, L"", L"http://a/b/c/");
    combine("rfc host", base, L"//g", L"http://g/");
    combine("rfc dots in query", base, L"g?y/../x", L"http://a/b/c/g?y/../x");
    combine("rfc other scheme", base, L"other:x", L"other:x");
    combine("inferred above root", L"odd://box/one/two", L"../../../three", L"odd://box/three");
    combine("inferred help query", L"mk:@MSITStore:D:\\guide.chm::/a/b.htm", L"?q", L"mk:@MSITStore:D:\\guide.chm::/a/b.htm?q");
    combine("inferred own scheme", L"odd:/one/two", L"odd:three", L"odd:/one/three");
    combine("no root", L"odd:one/two", L"three", L"odd:three");
    check("inferred opaque", UrlIsOpaqueW(L"vbscript:a") && !UrlIsOpaqueW(L"mk:@MSITStore:D:\\guide.chm::/a"));
    observe("opaque mk", UrlIsOpaqueW(L"mk:@MSITStore:D:\\guide.chm::/a"));
    observe("opaque vbscript", UrlIsOpaqueW(L"vbscript:a"));
    observe("opaque res", UrlIsOpaqueW(L"res:a"));
    observe("opaque shell", UrlIsOpaqueW(L"shell:a"));
    combine("inferred dots in base", L"http://box.test/../one/two", L"three", L"http://box.test/one/three");
    n = 2048;
    UrlCombineW(L"http://box.test/../one/two", L"three", w, &n, 0);
    observe_text("dots in base", w);
    n = 2048;
    UrlCombineW(L"odd:/one/two", L"../../three", w, &n, 0);
    observe_text("above another root", w);
    combine("inferred file root", L"file:///D:/one/two", L"/three", L"file:///D:/three");
    canon("first-dots", L"http://box.test/../one/./two", 0, L"http://box.test/../one/./two");
    canon("inferred case", L"HTTP://Pat@Box.Test/Up", 0, L"http://Pat@box.test/Up");
    canon("inferred blanks", L" \thttp://box.test/a\n ", 0, L"http://box.test/a");
    canon("inferred path", L"D:\\my maps\\a.map", 0, L"file:///D:/my%20maps/a.map");
    canon("inferred host-case-unc", L"\\\\box\\share", 0, L"file://box/share");
    // Learn keeps the two; and the two flags alone escape nothing (run
    // 52106714478).
    canon("decodes ? and #", L"http://box.test/a%3Fb%23c", URL_UNESCAPE, L"http://box.test/a?b#c");
    canon("percent", L"http://box.test/a%20b", URL_ESCAPE_PERCENT, L"http://box.test/a%20b");
    canon("utf8", L"http://box.test/\x20ac", URL_ESCAPE_AS_UTF8, L"http://box.test/\x20ac");
    canon("inferred percent-unsafe", L"http://box.test/a%20b", URL_ESCAPE_PERCENT | URL_ESCAPE_UNSAFE, L"http://box.test/a%2520b");
    canon("inferred utf8-unsafe", L"http://box.test/\x20ac", URL_ESCAPE_AS_UTF8 | URL_ESCAPE_UNSAFE, L"http://box.test/%E2%82%AC");
    canon("opaque-spaces", L"mailto:a b", URL_ESCAPE_SPACES_ONLY, L"mailto:a b");
    canon("opaque-unsafe", L"mailto:a b", URL_ESCAPE_UNSAFE, L"mailto:a%20b");
    canon("pluggable", L"other://box/a/../b", URL_PLUGGABLE_PROTOCOL, L"other://box/a/../b");
    show("apostrophe", L"http://box.test/a'b`c", URL_ESCAPE_UNSAFE);
    canon("query unsafe", L"http://box.test/a?b c", URL_ESCAPE_UNSAFE, L"http://box.test/a?b c");
    canon("port 80", L"http://box.test:80/", 0, L"http://box.test/");

    // Learn: "[out, optional]".
    n = 0;
    check("combine-count", UrlCombineW(base, L"g", NULL, &n, 0) == E_POINTER && n == 15);
    check("inferred null", UrlCanonicalizeW(NULL, w, &n, 0) == E_INVALIDARG && UrlHashA(NULL, (BYTE *)a, 4) == E_INVALIDARG
        && UrlIsW(NULL, URLIS_URL) == FALSE && UrlGetLocationA(NULL) == NULL);
    n = 2048;
    // Another answer on Windows, where Learn says that it is not supported.
    observe("long-prefix", UrlCreateFromPathW(L"\\\\?\\D:\\a", w, &n, 0));

    // Learn: "The location is the segment of the URL starting with a ? or #". Not
    // the ? on Windows (run 52106714478); that it is the # is inferred.
    const WCHAR *url = L"http://box.test/a?b#c";
    check("location-query", AT(UrlGetLocationW(url), url) != 17);
    const char *file = "file:///D:/a?b";
    check("location-file", AT(UrlGetLocationA(file), file) != 12);
    observe("location", AT(UrlGetLocationW(url), url));

    strcpy(a, "%C3%A9");
    check("unescape-utf8", UrlUnescapeW(wcscpy(w, L"%C3%A9%E2%82%AC"), NULL, NULL, URL_UNESCAPE_INPLACE | URL_UNESCAPE_AS_UTF8) == S_OK
        && same_w(w, L"\xe9\x20ac"));
    n = 2048;
    // Another answer on Windows.
    observe("part-empty", UrlGetPartW(L"http://box.test:/", w, &n, URL_PART_PORT, 0));
    n = 2048;
    check("part-other", UrlGetPartW(L"odd://pat@box/", w, &n, URL_PART_USERNAME, 0) != S_OK);
    n = 2048;
    check("apply-force", UrlApplySchemeW(L"box.test:8080", w, &n, URL_APPLY_DEFAULT) == S_FALSE);
    n = 2048;
    check("apply-forced", UrlApplySchemeW(L"box.test:8080", w, &n, URL_APPLY_DEFAULT | URL_APPLY_FORCEAPPLY) == S_OK
        && same_w(w, L"http://box.test:8080"));
    // One of the two is another on Windows.
    observe("appliable www", UrlIsW(L"www.box.test", URLIS_APPLIABLE));
    observe("appliable box", UrlIsA("box", URLIS_APPLIABLE));
    observe("no history about", UrlIsNoHistoryW(L"about:blank"));
    observe("no history vbscript", UrlIsNoHistoryW(L"vbscript:a"));

    PARSEDURLA q = {sizeof q};
    check("parse-file", ParseURLA("file://D:\\a.map", &q) == S_OK && q.cchSuffix == 8 && q.nScheme == URL_SCHEME_FILE);
    check("is-query", UrlIsW(L"http://box.test/a?b", URLIS_HASQUERY) && !UrlIsA("http://box.test/a", URLIS_HASQUERY));
    check("inferred no-history", UrlIsNoHistoryA("javascript:a()") && !UrlIsNoHistoryW(L"http://box.test/"));

    // The order of StrCmp, which has small letters first (run B39, D1450; one of
    // m11_b_p17_urls' was another in run 52106714478).
    check("compare case", UrlCompareA("http://x/A", "http://x/a", FALSE) > 0 && UrlCompareW(L"http://x/a", L"http://x/A", FALSE) < 0);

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
    // The nearest of the same length (run 52106714478).
    fixup("fix htp", L"htp://box.test", L"hcp://box.test");
    // Another error on Windows.
    observe("fix-small", fix(L"http://box.test", w, 4));

    // The values themselves are minwine's own: Learn names no function. Windows'
    // first three bytes are 14036075 (run 52106714478).
    BYTE hash[4];
    HashData((BYTE *)"abcd", 4, hash, 4);
    observe("hash of abcd", hash[0] | hash[1] << 8 | hash[2] << 16);
    printf("failures: %d\n", fails);
    return fails != 0;
}
