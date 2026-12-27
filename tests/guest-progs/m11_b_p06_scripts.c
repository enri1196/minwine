// level: crt
//
// M11, D1279, D1280, D1404, self-checking (D49, oracle = no: its Unicode data
// and its version numbers differ from Wine's): the scripts of a string and the
// versions of the comparisons, by Learn's pages, whose tables of examples the
// two script functions run, and what Windows showed (native run 51923981536,
// probe `text` and this program, docs/m11-evidence/base-api-waves/r1).
// "observe" lines are inferred rules for another run.
#include "m11_b_p06.h"

static WCHAR buf[128];

static void scripts(void) {
    FN(int, GetStringScripts, DWORD, LPCWSTR, int, LPWSTR, int);
    const DWORD all = GSS_ALLOW_INHERITED_COMMON;
    check("latin", TEXT_IS(GetStringScripts(0, L"Microsoft.com", -1, buf, 128), L"Latn;"));
    check("latin-common", TEXT_IS(GetStringScripts(all, L"Microsoft.com", -1, buf, 128), L"Zyyy;Latn;"));
    check("inherited", TEXT_IS(GetStringScripts(all, L"\x0301", -1, buf, 128), L"Qaai;"));
    GetStringScripts(all, L"Ni 1\x0303o", -1, buf, 128);
    observe_text("latin-common-inherited", buf);
    // Learn's text says alphabetical order, its table "Latn;Cyrl;".
    int n = GetStringScripts(0, L"Sp\x043e\x043e" L"f", -1, buf, 128);
    check("latin-cyrillic", n == 11 && !wcscmp(buf, L"Cyrl;Latn;"));
    check("private", TEXT_IS(GetStringScripts(0, L"\xf000", -1, buf, 128), L"Zzzz;"));
    check("supplementary", TEXT_IS(GetStringScripts(0, L"\xd800\xdf30", 2, buf, 128), L"Goth;"));
    check("counted", TEXT_IS(GetStringScripts(0, L"\x03b1\x0431", 1, buf, 128), L"Grek;"));
    check("common-only", TEXT_IS(GetStringScripts(0, L"123", -1, buf, 128), L""));
    check("empty", TEXT_IS(GetStringScripts(0, L"abc", 0, buf, 128), L""));
    check("size", GetStringScripts(all, L"Microsoft.com", -1, NULL, 0) == 11);
    check("small", FAILS(GetStringScripts(all, L"Microsoft.com", -1, buf, 10), ERROR_INSUFFICIENT_BUFFER));
    check("scripts-flags", FAILS(GetStringScripts(2, L"a", -1, buf, 128), ERROR_INVALID_FLAGS));
    check("scripts-no-string", FAILS(GetStringScripts(0, NULL, -1, buf, 128), ERROR_INVALID_PARAMETER));
}

static void verify(void) {
    FN(BOOL, VerifyScripts, DWORD, LPCWSTR, int, LPCWSTR, int);
    const WCHAR *japan = L"Hani;Hira;Kana;";
    SetLastError(0xdead);
    check("verify", VerifyScripts(0, japan, -1, L"Hani;", -1) && GetLastError() == 0xdead);
    check("verify-latin", FAILS(VerifyScripts(0, japan, -1, L"Hani;Latn;", -1), ERROR_SUCCESS));
    check("verify-latin-allowed", VerifyScripts(VS_ALLOW_LATIN, japan, -1, L"Hani;Latn;", -1));
    check("verify-cyrillic", FAILS(VerifyScripts(VS_ALLOW_LATIN, japan, -1, L"Cyrl;", -1), ERROR_SUCCESS));
    check("verify-more", FAILS(VerifyScripts(0, L"Hani;", -1, japan, -1), ERROR_SUCCESS));
    check("verify-malformed", FAILS(VerifyScripts(0, japan, -1, L"Cyrl", -1), ERROR_INVALID_PARAMETER));
    check("verify-counted", VerifyScripts(0, japan, 15, L"Kana;Cyrl;", 5));
    check("verify-empty", VerifyScripts(0, japan, -1, L"", -1));
    check("verify-small-letters", FAILS(VerifyScripts(0, L"latn;", -1, L"Latn;", -1), ERROR_INVALID_PARAMETER));
    check("verify-in-nothing", FAILS(VerifyScripts(0, L"", -1, L"Hani;", -1), ERROR_SUCCESS));
    // One of the two is not 0; which, the run does not show.
    observe("verify-zero-locale", VerifyScripts(0, japan, 0, L"Hani;", -1));
    observe("verify-zero-test", VerifyScripts(0, japan, -1, L"Hani;", 0));
    check("verify-flags", FAILS(VerifyScripts(2, japan, -1, L"Hani;", -1), ERROR_INVALID_FLAGS));
    check("verify-no-list", FAILS(VerifyScripts(0, NULL, -1, L"Hani;", -1), ERROR_INVALID_PARAMETER));
}

typedef struct {
    DWORD size, version, defined, effective;
    GUID custom;
} Version;

static void versions(void) {
    FN(BOOL, GetNLSVersion, DWORD, LCID, Version *);
    FN(BOOL, GetNLSVersionEx, DWORD, LPCWSTR, Version *);
    FN(DWORD, IsValidNLSVersion, DWORD, LPCWSTR, Version *);
    FN(BOOL, IsNLSDefinedString, DWORD, DWORD, Version *, LPCWSTR, INT);
    Version v = {32}, old = {12, 0, 0, 0xcccccccc}, bad = {20};
    check("version", GetNLSVersionEx(COMPARE_STRING, L"en-US", &v) && v.size == 32 && v.version && v.defined == v.version);
    // Windows 10.0.26100's is 0x60502 (run 52106714478). minwine's is its own on
    // purpose: its tables of sort weights are not that version's.
    observe("version", v.version);
    observe("effective", v.effective);
    check("version-old", GetNLSVersion(COMPARE_STRING, 0x409, &old) && old.version == v.version && old.effective == 0xcccccccc);
    check("version-size", FAILS(GetNLSVersionEx(COMPARE_STRING, L"en-US", &bad), ERROR_INSUFFICIENT_BUFFER));
    check("version-function", FAILS(GetNLSVersionEx(2, L"en-US", &v), ERROR_INVALID_FLAGS));
    check("version-null", FAILS(GetNLSVersion(COMPARE_STRING, 0x409, NULL), ERROR_INVALID_PARAMETER));
    check("version-no-locale", FAILS(GetNLSVersion(COMPARE_STRING, 0xffff, &v), ERROR_INVALID_PARAMETER));
    check("valid", IsValidNLSVersion(COMPARE_STRING, L"en-US", &v) == v.version);
    Version other = v;
    other.version ^= 0x5a5a0000;
    check("valid-other", FAILS(IsValidNLSVersion(COMPARE_STRING, L"en-US", &other), ERROR_SUCCESS));
    check("defined", IsNLSDefinedString(COMPARE_STRING, 0, &old, L"ab\x3b1", -1));
    check("defined-pair", IsNLSDefinedString(COMPARE_STRING, 0, NULL, L"\xd83d\xde00", 2));
    // The last error stays: 0xdead is what FAILS set.
    check("undefined", FAILS(IsNLSDefinedString(COMPARE_STRING, 0, &old, L"a\x0378", -1), 0xdead));
    check("undefined-surrogate", !IsNLSDefinedString(COMPARE_STRING, 0, &old, L"\xd83d", 1));
    check("undefined-private-use", !IsNLSDefinedString(COMPARE_STRING, 0, &old, L"\xe000", 1));
    check("defined-nothing", FAILS(IsNLSDefinedString(COMPARE_STRING, 0, NULL, L"", 0), ERROR_INVALID_PARAMETER));
    check("defined-flags", FAILS(IsNLSDefinedString(COMPARE_STRING, 1, &old, L"a", -1), ERROR_INVALID_FLAGS));
    check("defined-size", FAILS(IsNLSDefinedString(COMPARE_STRING, 0, &bad, L"a", -1), ERROR_INSUFFICIENT_BUFFER));
    check("defined-null", FAILS(IsNLSDefinedString(COMPARE_STRING, 0, &old, NULL, -1), ERROR_INVALID_PARAMETER));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    scripts();
    verify();
    versions();
    printf("failures: %d\n", fails);
    return fails != 0;
}
