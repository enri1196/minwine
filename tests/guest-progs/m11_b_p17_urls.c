// level: crt
// link: shlwapi
//
// M11, D1324: shlwapi's URL functions. The combinations are RFC 3986's own
// examples (section 5.4) and texts of this program; the rest follows Learn's
// page of each function. What Wine answers differently, and what minwine
// infers, is in m11_b_p17_urls_learn.c.
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"
#include <intshcut.h>

static WCHAR w[2048];
static char a[2048];
static DWORD n;

static void combine(const WCHAR *relative, const WCHAR *want) {
    char name[64];
    snprintf(name, sizeof name, "rfc %ls", relative);
    // Wine writes into a relative text such as "http:g".
    WCHAR own[64];
    wcscpy(own, relative);
    n = 2048;
    check(name, UrlCombineW(L"http://a/b/c/d;p?q", own, w, &n, 0) == S_OK && same_w(w, want) && n == wcslen(want));
}

static void rfc(void) {
    combine(L"g", L"http://a/b/c/g");
    combine(L"./g", L"http://a/b/c/g");
    combine(L"g/", L"http://a/b/c/g/");
    combine(L"/g", L"http://a/g");
    combine(L"g?y", L"http://a/b/c/g?y");
    combine(L"g#s", L"http://a/b/c/g#s");
    combine(L"g?y#s", L"http://a/b/c/g?y#s");
    combine(L".", L"http://a/b/c/");
    combine(L"..", L"http://a/b/");
    combine(L"../g", L"http://a/b/g");
    combine(L"../..", L"http://a/");
    combine(L"../../g", L"http://a/g");
    combine(L"g;x=1/../y", L"http://a/b/c/y");
    combine(L"./", L"http://a/b/c/");
    combine(L"../", L"http://a/b/");
    combine(L"../../", L"http://a/");
    // Section 5.4.2.
    combine(L"../../../g", L"http://a/g");
    combine(L"../../../../g", L"http://a/g");
    combine(L"g.", L"http://a/b/c/g.");
    combine(L".g", L"http://a/b/c/.g");
    combine(L"g..", L"http://a/b/c/g..");
    combine(L"..g", L"http://a/b/c/..g");
    combine(L"./../g", L"http://a/b/g");
    combine(L"./g/.", L"http://a/b/c/g/");
    combine(L"g/./h", L"http://a/b/c/g/h");
    combine(L"g/../h", L"http://a/b/c/h");
    combine(L"g;x=1/./y", L"http://a/b/c/g;x=1/y");
    combine(L"g?y/./x", L"http://a/b/c/g?y/./x");
    combine(L"g?y/../x", L"http://a/b/c/g?y/../x");
    combine(L"g#s/./x", L"http://a/b/c/g#s/./x");
    combine(L"g#s/../x", L"http://a/b/c/g#s/../x");
    combine(L"http:g", L"http://a/b/c/g");
    // Not RFC 3986's http://a/g: a rooted path that begins with dots stays as
    // it is (Learn, of UrlCanonicalize; run 51923981536 for "/../").
    combine(L"/./g", L"http://a/./g");
    combine(L"/../g", L"http://a/../g");
}

static int joined(const WCHAR *base, const WCHAR *relative, const WCHAR *want) {
    n = 2048;
    return UrlCombineW(base, relative, w, &n, 0) == S_OK && same_w(w, want) && n == wcslen(want);
}

/// Bases without two slashes. A help file's pages are relative to its own root:
/// known only from Wine's behaviour.
static void one_slash(void) {
    const WCHAR *help = L"mk:@MSITStore:D:\\Doc\\guide.chm::/first/page.htm";
    check("help", joined(help, L"next.htm", L"mk:@MSITStore:D:\\Doc\\guide.chm::/first/next.htm"));
    check("help-up", joined(help, L"../index.htm", L"mk:@MSITStore:D:\\Doc\\guide.chm::/index.htm"));
    check("help-root", joined(help, L"/top.htm", L"mk:@MSITStore:D:\\Doc\\guide.chm::/top.htm"));
    check("help-part", joined(help, L"#part", L"mk:@MSITStore:D:\\Doc\\guide.chm::/first/page.htm#part"));
    check("rooted", joined(L"odd:/one", L"two", L"odd:/two") && joined(L"odd:/one/two", L"three", L"odd:/one/three"));
    check("rooted-up", joined(L"odd:/one/two/three", L"../four", L"odd:/one/four"));
    check("rooted-root", joined(L"odd:/one/two", L"/three", L"odd:/three"));
    check("rooted-host", joined(L"odd:/one/two", L"//box/three", L"odd://box/three"));
    check("rootless", joined(L"odd:one", L"two", L"odd:two"));
}

static int canon(const WCHAR *url, DWORD flags, const WCHAR *want) {
    n = 2048;
    return UrlCanonicalizeW(url, w, &n, flags) == S_OK && same_w(w, want) && n == wcslen(want);
}

static void canonical(void) {
    check("dots", canon(L"http://box.test/one/./two/../three", 0, L"http://box.test/one/three"));
    check("above", canon(L"http://box.test/one/../../two", 0, L"http://box.test/two")
        && canon(L"http://box.test/one/two/../../..", 0, L"http://box.test/"));
    check("above-drive", canon(L"file:///D:/one/../../two", 0, L"file:///D:/two"));
    check("one-slash", canon(L"odd:/one/../two", 0, L"odd:/two"));
    check("root", canon(L"http://box.test", 0, L"http://box.test/"));
    check("spaces", canon(L"http://box.test/a b", URL_ESCAPE_SPACES_ONLY, L"http://box.test/a%20b"));
    check("unsafe", canon(L"http://box.test/a b{c}", URL_ESCAPE_UNSAFE, L"http://box.test/a%20b%7Bc%7D"));
    check("unescape", canon(L"http://box.test/a%20b%7e", URL_UNESCAPE, L"http://box.test/a b~"));
    check("plain", canon(L"http://box.test/one/../two", URL_DONT_SIMPLIFY, L"http://box.test/one/../two"));
    check("drive", canon(L"file:///D:/one/../two", 0, L"file:///D:/two"));
    n = 2048;
    check("canon-a", UrlCanonicalizeA("https://box.test/x/../y", a, &n, 0) == S_OK && same_a(a, "https://box.test/y") && n == 18);
    n = 2048;
    check("combine-a", UrlCombineA("http://box.test/one/two", "three", a, &n, 0) == S_OK && same_a(a, "http://box.test/one/three"));
    n = 5;
    check("small", UrlCanonicalizeW(L"http://box.test/ab", w, &n, 0) == E_POINTER && n == 19);
    n = 19;
    check("exact", UrlCanonicalizeW(L"http://box.test/ab", w, &n, 0) == S_OK && n == 18);
}

static void escapes(void) {
    n = 2048;
    check("escape-a", UrlEscapeA("http://box.test/a b", a, &n, 0) == S_OK && same_a(a, "http://box.test/a%20b") && n == 21);
    wcscpy(w, L"one%20two%2Fthree%5e");
    check("unescape-in", UrlUnescapeW(w, NULL, NULL, URL_UNESCAPE_INPLACE) == S_OK && same_w(w, L"one two/three^"));
    char from[] = "a%41b?c%20d";
    n = 2048;
    check("unescape-a", UrlUnescapeA(from, a, &n, 0) == S_OK && same_a(a, "aAb?c d") && n == 7);
    n = 2048;
    check("unescape-extra", UrlUnescapeA(from, a, &n, URL_DONT_UNESCAPE_EXTRA_INFO) == S_OK && same_a(a, "aAb?c%20d"));
    n = 3;
    check("unescape-small", UrlUnescapeA(from, a, &n, 0) == E_POINTER && n == 8);
}

static void files(void) {
    n = 2048;
    check("from-path", UrlCreateFromPathW(L"D:\\my maps\\100%.map", w, &n, 0) == S_OK
        && same_w(w, L"file:///D:/my%20maps/100%25.map") && n == wcslen(w));
    n = 2048;
    check("from-share", UrlCreateFromPathA("\\\\box\\share\\a.map", a, &n, 0) == S_OK && same_a(a, "file://box/share/a.map"));
    n = 2048;
    check("from-url", UrlCreateFromPathW(L"http://box.test/", w, &n, 0) == S_FALSE && same_w(w, L"http://box.test/"));
    n = 2048;
    check("to-path", PathCreateFromUrlW(L"file:///D:/my%20maps/a.map", w, &n, 0) == S_OK && same_w(w, L"D:\\my maps\\a.map")
        && n == 16);
    n = 2048;
    check("to-share", PathCreateFromUrlA("file://box/share/a.map", a, &n, 0) == S_OK && same_a(a, "\\\\box\\share\\a.map"));
    n = 2048;
    check("to-path-other", FAILED(PathCreateFromUrlW(L"http://box.test/", w, &n, 0)));
    PWSTR made = NULL;
    HRESULT(WINAPI * alloc)(PCWSTR, PWSTR *, DWORD) = (void *)proc_of("shlwapi.dll", "PathCreateFromUrlAlloc");
    check("to-alloc", alloc(L"file:///D:/a.map", &made, 0) == S_OK && same_w(made, L"D:\\a.map"));
}

static int part_w(const WCHAR *url, DWORD part, const WCHAR *want) {
    n = 2048;
    return UrlGetPartW(url, w, &n, part, 0) == S_OK && same_w(w, want) && n == wcslen(want);
}

static void parts(void) {
    const WCHAR *url = L"ftp://pat:secret@box.test:2121/list?sort=name";
    check("part-scheme", part_w(url, URL_PART_SCHEME, L"ftp"));
    check("part-host", part_w(url, URL_PART_HOSTNAME, L"box.test"));
    check("part-user", part_w(url, URL_PART_USERNAME, L"pat"));
    check("part-password", part_w(url, URL_PART_PASSWORD, L"secret"));
    check("part-port", part_w(url, URL_PART_PORT, L"2121"));
    check("part-query", part_w(url, URL_PART_QUERY, L"sort=name"));
    n = 2048;
    check("part-a", UrlGetPartA("https://box.test/", a, &n, URL_PART_HOSTNAME, 0) == S_OK && same_a(a, "box.test") && n == 8);
    n = 4;
    check("part-small", UrlGetPartW(url, w, &n, URL_PART_HOSTNAME, 0) == E_POINTER && n == 9);
    // Learn: "a COM error value"; these are run 51923981536's.
    HRESULT none[3], no_host[3];
    for (int i = 0; i < 3; i++) {
        static const DWORD part[] = {URL_PART_USERNAME, URL_PART_PASSWORD, URL_PART_PORT};
        n = 2048;
        none[i] = UrlGetPartW(L"http://box.test/", w, &n, part[i], 0);
        n = 2048;
        no_host[i] = UrlGetPartA("mailto:pat@box.test", a, &n, part[i], 0);
    }
    check("part-none", none[0] == E_INVALIDARG && none[1] == E_INVALIDARG && none[2] == E_INVALIDARG);
    check("part-no-host", no_host[0] == E_FAIL && no_host[1] == E_FAIL && no_host[2] == E_FAIL);
    PARSEDURLW p = {sizeof p};
    url = L"http://box.test/a";
    check("parse", ParseURLW(url, &p) == S_OK && p.pszProtocol == url && p.cchProtocol == 4 && AT(p.pszSuffix, url) == 5
        && p.cchSuffix == 12 && p.nScheme == URL_SCHEME_HTTP);
    PARSEDURLA q = {sizeof q};
    const char *mail = "mailto:pat@box.test";
    check("parse-a", ParseURLA(mail, &q) == S_OK && q.cchProtocol == 6 && AT(q.pszSuffix, mail) == 7 && q.nScheme == URL_SCHEME_MAILTO);
    check("parse-bad", ParseURLW(L"D:\\a.map", &p) == URL_E_INVALID_SYNTAX);
}

static void questions(void) {
    check("is-url", PathIsURLW(L"http://box.test/a") && PathIsURLA("https://box.test") && !PathIsURLW(L"box.test")
        && !PathIsURLA("D:\\box"));
    check("is", UrlIsW(L"http://box.test/", URLIS_URL) && UrlIsA("file:///D:/a", URLIS_FILEURL) && !UrlIsW(L"http://x/", URLIS_FILEURL));
    check("is-directory", UrlIsW(L"http://box.test/a/", URLIS_DIRECTORY) && !UrlIsA("http://box.test/a", URLIS_DIRECTORY));
    check("is-opaque", UrlIsOpaqueW(L"mailto:pat@box.test") && UrlIsOpaqueA("javascript:a()") && !UrlIsOpaqueW(L"http://box.test"));
    // Learn's rule would say TRUE (run 51923981536 for http: and file:).
    check("is-opaque-http", !UrlIsOpaqueW(L"http:box") && !UrlIsOpaqueA("https:/box") && !UrlIsOpaqueW(L"file:box"));
    check("compare", UrlCompareW(L"http://x/a", L"http://x/a", FALSE) == 0 && UrlCompareA("http://x/a/", "http://x/a", TRUE) == 0);
    // One of the four is another on Windows (run 52106714478), which does not
    // say which.
    observe("compare case", UrlCompareA("http://x/A", "http://x/a", FALSE) < 0 ? -1 : 1);
    observe("compare slash", UrlCompareW(L"http://x/a/", L"http://x/a", FALSE) < 0 ? -1 : 1);
    const WCHAR *url = L"http://box.test/a#part";
    check("location", AT(UrlGetLocationW(url), url) == 17 && !UrlGetLocationA("http://box.test/a"));
}

static void hashes(void) {
    BYTE one[32], two[32], three[32];
    check("hash", UrlHashW(L"http://box.test/a", one, 32) == S_OK && UrlHashA("http://box.test/a", two, 32) == S_OK
        && UrlHashA("http://box.test/b", three, 32) == S_OK && !memcmp(one, two, 32) && memcmp(one, three, 32));
    check("hash-data", HashData((BYTE *)"abcd", 4, one, 8) == S_OK && HashData((BYTE *)"abcd", 4, two, 8) == S_OK
        && HashData((BYTE *)"abce", 4, three, 8) == S_OK && !memcmp(one, two, 8) && memcmp(one, three, 8));
}

static int apply(const WCHAR *text, DWORD flags, const WCHAR *want) {
    n = 2048;
    return UrlApplySchemeW(text, w, &n, flags) == S_OK && same_w(w, want) && n == wcslen(want);
}

static void schemes(void) {
    check("apply-www", apply(L"www.box.test/a", URL_APPLY_GUESSSCHEME, L"http://www.box.test/a"));
    check("apply-ftp", apply(L"ftp.box.test", URL_APPLY_GUESSSCHEME, L"ftp://ftp.box.test"));
    check("apply-file", apply(L"D:\\a.map", URL_APPLY_GUESSFILE, L"file:///D:/a.map"));
    check("apply-default", apply(L"box.test", URL_APPLY_DEFAULT, L"http://box.test"));
    n = 2048;
    check("apply-none", UrlApplySchemeA("http://box.test", a, &n, URL_APPLY_DEFAULT) == S_FALSE);
    n = 2048;
    check("apply-a", UrlApplySchemeA("www.box.test", a, &n, URL_APPLY_GUESSSCHEME) == S_OK && same_a(a, "http://www.box.test"));
}

int main(void) {
    rfc();
    one_slash();
    canonical();
    escapes();
    files();
    parts();
    questions();
    hashes();
    schemes();
    printf("failures: %d\n", fails);
    return fails != 0;
}
