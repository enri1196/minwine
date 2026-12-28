// level: crt
// rc: m11_shlwapi_utf8.rc
// cflags: -fms-extensions
//
// wnsprintfW's texts of bytes in a program whose ANSI code page is UTF-8 (D1467): bytes that
// are no character lose nothing of what follows them. It checks that the letters are there, and
// prints the units. This is minwine's own promise: Windows loses the letters that a lead byte
// would have taken with it, and the second half of an emoji (run C46 of
// docs/m11-evidence/typed, "text 3: FAIL, -1 [\xfffd|]" and "text 2: ok, -1 [\xd83d|]").
#include "m11_shlwapi_ask.h"

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    int(__cdecl * p)(WCHAR *, int, const WCHAR *, ...) = (void *)GetProcAddress(shl, "wnsprintfW");
    static const struct {
        const char *text, *letters;
    } of[] = {{"\xC3\xA9|", "|"}, {"\xE2\x82\xAC|", "|"}, {"\xF0\x9F\x98\x80|", "|"}, {"\xF0" "ABC|", "ABC|"},
              {"\xE0" "AB|", "AB|"}, {"\xC3" "A|", "A|"}, {"\xF0\x9F" "AB|", "AB|"}, {"\x80" "A|", "A|"}, {"\xF0", ""}};
    int fails = 0;
    printf("code page %u\n", GetACP());
    for (int i = 0; i < ARRAYSIZE(of); i++) {
        WCHAR b[40] = L"", letters[20];
        int m = 0, n;
        GUARDED(answer = p(b, 40, L"%S", of[i].text));
        n = fault ? -99 : (int)answer;
        for (int k = 0; b[k]; k++)
            if (b[k] < 0x80) letters[m++] = b[k];
        letters[m] = 0;
        char got[20];
        for (int k = 0; k <= m; k++) got[k] = (char)letters[k];
        int ok = !strcmp(got, of[i].letters);
        printf("text %d: %s, %d", i, ok ? "ok" : "FAIL", n), units(b, lstrlenW(b)), printf("\n");
        fails += !ok;
    }
    printf("failures: %d\n", fails);
    return fails != 0;
}
