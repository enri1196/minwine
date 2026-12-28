// level: crt
// link: advapi32 gdi32 user32
// cflags: -fms-extensions
//
// The questions that the answers of m11_shlwapi_probe.c and m11_shlwapi_probe3.c leave
// open (D1467): short names in short rooms, widths in pixels, small steps of a colour,
// mnemonics, patterns, days near today with every flag. It only prints.
#ifndef WIDE
#include "m11_shlwapi_ask.h"

#define WIDE 0
#include "m11_shlwapi_probe4.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_probe4.c"
#undef WIDE

static void colours(void) {
    F(COLORREF, ColorHLSToRGB, (WORD, WORD, WORD));
    F(COLORREF, ColorAdjustLuma, (COLORREF, int, BOOL));
    static const DWORD rgb[] = {0x808080, 0x123456, 0x0000FF, 0xFF7F8081, 0xFFFFFF, 0};
    for (int i = 0; i < 6; i++) {
        printf("luma of %lx:", rgb[i]);
        for (int n = -12; n <= 12; n++) printf(" %lx %lx", pColorAdjustLuma(rgb[i], n, TRUE), pColorAdjustLuma(rgb[i], n, FALSE));
        for (int n = 40; n < 3000; n = n * 2 + 7) printf(" %lx %lx", pColorAdjustLuma(rgb[i], n, TRUE), pColorAdjustLuma(rgb[i], n, FALSE));
        for (int n = -40; n > -3000; n = n * 2 - 7) printf(" %lx %lx", pColorAdjustLuma(rgb[i], n, TRUE), pColorAdjustLuma(rgb[i], n, FALSE));
        printf(" %lx %lx %lx %lx\n", pColorAdjustLuma(rgb[i], 0x7FFFFFFF, TRUE), pColorAdjustLuma(rgb[i], 0x7FFFFFFF, FALSE), pColorAdjustLuma(rgb[i], (int)0x80000000, TRUE), pColorAdjustLuma(rgb[i], (int)0x80000000, FALSE));
    }
    static const WORD values[] = {0, 1, 39, 40, 41, 79, 80, 119, 120, 121, 159, 160, 161, 199, 200, 239, 240, 241, 255, 280, 281, 320, 479, 480, 481, 1000, 32767, 32768, 65000, 65295, 65456, 65535};
    for (int l = 0; l < 32; l++) {
        printf("hls with luminance %u:", values[l]);
        for (int h = 0; h < 32; h += 3)
            for (int s = 0; s < 32; s += 5) printf(" %lx", pColorHLSToRGB(values[h], values[l], values[s]));
        printf("\n");
    }
    // Each hue at two saturations and three luminances, in one number.
    DWORD sum = 0;
    for (int h = 0; h <= 240; h++)
        for (int l = 0; l <= 240; l += 7)
            for (int s = 0; s <= 240; s += 11) sum = sum * 31 + pColorHLSToRGB(h, l, s);
    printf("all in range: %lx\n", sum);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    PART(shortA), PART(shortW);
    PART(pixelsA), PART(pixelsW);
    PART(menusA), PART(menusW);
    PART(matchesA), PART(matchesW);
    PART(daysA), PART(daysW);
    PART(restA), PART(restW);
    PART(colours);
    printf("end\n");
    return 0;
}
#else
#include "m11_shlwapi_ask.h"

static T *NAME(fresh)(T *b, int n) {
    for (int i = 0; i < n; i++) b[i] = '~';
    b[n] = 0;
    return b;
}
static int NAME(units_of)(const T *t) {
    int n = 0;
    while (t[n]) n++;
    return n;
}

static void NAME(short)(void) {
    FT(BOOL, PathCompactPathEx, (T *, const T *, UINT, DWORD));
    static const T *const paths[] = {T_("D:\\longer folder\\a"), T_("D:\\longer folder\\ab"), T_("D:\\longer folder\\abc"), T_("D:\\longer folder\\abcd"), T_("D:\\longer folder\\abcde"), T_("D:/longer folder/ab"), T_("D:\\longer folder\\"), T_("abcdefghijkl"), T_("\\abcdefghijkl"), T_("abcdefghijklm\\"), T_("D:/a folder\\ab"), T_("D:\\a folder/ab")};
    T b[64];
    for (int p = 0; p < 12; p++)
        for (int cch = 1; cch < 14; cch++) printf("short %d in %d:", p, cch), NAME(fresh)(b, 40), ASK(pPathCompactPathEx(b, paths[p], cch, 0)), SHOW(b, 18), printf("\n");
    static T longest[400];
    for (int i = 0; i < 399; i++) longest[i] = i % 50 == 20 ? '\\' : 'a' + i % 26;
    static T out[500];
    for (int cch = 255; cch < 460; cch += cch < 265 ? 1 : 60) NAME(fresh)(out, 480), printf("long in %d:", cch), ASK(pPathCompactPathEx(out, longest, cch, 0)), printf(" %d", NAME(units_of)(out)), SHOW(out + cch - 60, 62), printf("\n");
}

static void NAME(pixels)(void) {
    FT(BOOL, PathCompactPath, (HDC, T *, UINT));
    static const T *const paths[] = {T_("D:\\maps\\northern\\village.map"), T_("village.map"), T_("D:/maps/northern/village.map"), T_("D:\\maps\\"), T_("a\\b"), T_("a"), T_("\\\\server\\share\\a")};
    HDC dc = CreateCompatibleDC(NULL);
    HFONT font = CreateFontW(-12, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"Courier New"), old = SelectObject(dc, font);
    static T own[400], last[400];
    SIZE dots, one;
    GetTextExtentPoint32W(dc, L"...", 3, &dots), GetTextExtentPoint32W(dc, L"a", 1, &one);
    printf("dots %ld, a character %ld\n", dots.cx, one.cx);
    for (int p = 0; p < 7; p++) {
        last[0] = 1, last[1] = 0;
        for (int dx = 0; dx < 240; dx++) {
            int i = 0, same;
            for (; paths[p][i]; i++) own[i] = paths[p][i];
            own[i] = 0;
            BOOL r = pPathCompactPath(dc, own, dx);
            for (same = 1, i = 0; own[i] || last[i]; i++) if (own[i] != last[i]) { same = 0; break; }
            if (same) continue;
            SIZE s;
            for (i = 0; (last[i] = own[i]); i++) {}
#if WIDE
            GetTextExtentPoint32W(dc, own, i, &s);
#else
            GetTextExtentPoint32A(dc, own, i, &s);
#endif
            printf("pixels %d from %d: %d", p, dx, r), SHOW(own, i), printf(" %ld wide\n", s.cx);
        }
    }
    SelectObject(dc, old), DeleteObject(font), DeleteDC(dc);
}

static void NAME(menus)(void) {
    FT(T, SHStripMneumonic, (T *));
    static const T *const menus[] = {T_("A(&B) c"), T_("A (&B) c"), T_(" (&B) c"), T_("(&B)  c"), T_("(&B)"), T_("A  (&B)  c"), T_("A (&B)&C"), T_("&A (&B)"), T_("A (&B) (&C)"), T_("(&B)c"), T_("A (&&)"), T_("A (&B)."), T_("&&a&b"), T_("a&b&&"), T_("a&b&"), T_("&a&&"), T_("A\t(&B)"), T_("A&(B)"), T_("A (B&)"), T_("A ((&B))"), T_("A (& )"), T_("&&&&"), T_("&(&B)")};
    T b[60];
    for (int i = 0; i < 23; i++) {
        int n = 0;
        NAME(fresh)(b, 30);
        while ((b[n] = menus[i][n])) n++;
        printf("menu %d:", i), ASK((WIDE ? 0xFFFF : 0xFF) & pSHStripMneumonic(b)), SHOW(b, 20), printf("\n");
    }
}

static void NAME(matches)(void) {
    FT(BOOL, PathMatchSpec, (const T *, const T *));
    FT(HRESULT, PathMatchSpecEx, (const T *, const T *, DWORD));
    static const T *const files[] = {T_(""), T_("a"), T_("ab"), T_("a."), T_("a.b"), T_("a.txt"), T_(" a"), T_("a "), T_(";"), T_("a;b"), T_("abab"), T_("*")};
    static const T *const specs[] = {T_(""), T_(" "), T_(";"), T_("; "), T_("?"), T_("??"), T_("a??"), T_("a?c"), T_("?a"), T_("a*?"), T_("a?*"), T_("a*b"), T_("a.*"), T_("a.?"), T_("*."), T_("*.b?"), T_("a;"), T_(";a"), T_("b;;c"), T_("b; ;c"), T_("a ;b"), T_("b;c"), T_("*.*"), T_("*.*;b"), T_("*.* "), T_("*.*b"), T_("*ab"), T_("*;"), T_("a b"), T_("  a"), T_("*a*b*"), T_("?.?"), T_("**"), T_("*?*?")};
    for (int s = 0; s < 34; s++) {
        printf("spec %d:", s);
        for (int f = 0; f < 12; f++) printf(" %d", pPathMatchSpec(files[f], specs[s]));
        for (int flags = 0; flags < 3; flags++) {
            printf(", ex %x:", flags == 2 ? 0x10001 : flags);
            for (int f = 0; f < 12; f++) printf(" %lx", (DWORD)pPathMatchSpecEx(files[f], specs[s], flags == 2 ? 0x10001 : flags));
        }
        printf("\n");
    }
}

/// The days near today with every flag; what a date says is left out but for its word.
static void NAME(days)(void) {
    FT(int, SHFormatDateTime, (const FILETIME *, DWORD *, T *, UINT));
    FILETIME now, local, noon, then;
    SYSTEMTIME st;
    T b[120];
    GetLocalTime(&st), st.wHour = 14, st.wMinute = 7, st.wSecond = 9;
    SystemTimeToFileTime(&st, &local), LocalFileTimeToFileTime(&local, &noon), GetSystemTimeAsFileTime(&now);
    for (int day = -8; day < 9; day += day == -8 || day == 1 ? 7 : 1) {
        ULARGE_INTEGER u = {.LowPart = noon.dwLowDateTime, .HighPart = noon.dwHighDateTime};
        u.QuadPart += day * 864000000000LL, then.dwLowDateTime = u.LowPart, then.dwHighDateTime = u.HighPart;
        for (DWORD bits = 0x10; bits < 0x20; bits++) {
            DWORD f = bits;
            NAME(fresh)(b, 100);
            int n = pSHFormatDateTime(&then, &f, b, 100), i;
            printf("day %d, flags %lx: %s, flags %lx [", day, bits, n ? "text" : "none", f);
            // Digits and the words of a weekday or a month would be the run's own.
            for (i = 0; i < 90 && b[i]; i++) {
                unsigned c = WIDE ? (WORD)b[i] : (BYTE)b[i];
                if (c >= '0' && c <= '9') c = i && b[i - 1] >= '0' && b[i - 1] <= '9' ? 0 : '#';
                if (c) unit(c);
                if (i == 1 && c != 'T' && c != 'Y' && c > 'A') printf("(name)");
                if (i == 1 && c > 'A' && c != 'T' && c != 'Y') while (b[i + 1] && b[i + 1] != ',') i++;
            }
            printf("]\n");
        }
    }
    static const DWORD both[] = {0x500, 0x600, 0x300, 0x700, 0x100, 0x200, 0x400};
    for (int i = 0; i < 7; i++)
        for (int part = 1; part < 6; part++) {
            DWORD f = both[i] | part;
            st.wYear = 2026, st.wMonth = 3, st.wDay = 5, SystemTimeToFileTime(&st, &local), LocalFileTimeToFileTime(&local, &then);
            NAME(fresh)(b, 100), printf("order %lx:", f), ASK(pSHFormatDateTime(&then, &f, b, 100)), printf(" flags %lx", f), SHOW(b, 50), printf("\n");
        }
}

static void NAME(rest)(void) {
    FT(int, StrFromTimeInterval, (T *, UINT, DWORD, int));
    FT(BOOL, ChrCmpI, (WORD, WORD));
    FT(BOOL, IntlStrEqWorker, (BOOL, const T *, const T *, int));
    FT(BOOL, StrIsIntlEqual, (BOOL, const T *, const T *, int));
    FT(const T *, PathFindSuffixArray, (const T *, const T *const *, int));
    FT(BOOL, PathIsContentType, (const T *, const T *));
    FT(LONG, SHRegCreateUSKey, (const T *, REGSAM, HUSKEY, HUSKEY *, DWORD));
    FT(LONG, SHRegDeleteEmptyUSKey, (HUSKEY, const T *, DWORD));
    FT(LONG, SHRegQueryInfoUSKey, (HUSKEY, DWORD *, DWORD *, DWORD *, DWORD *, DWORD));
    LONG(WINAPI * pSHRegCloseUSKey)(HUSKEY) = (void *)GetProcAddress(shl, "SHRegCloseUSKey");
    T b[40];
    static const DWORD times[] = {0, 5000, 34000, 74000, 93784000};
    printf("room of a time:");
    for (int i = 0; i < 5; i++)
        for (int digits = 1; digits < 5; digits += 3) ASK(pStrFromTimeInterval(NULL, 0, times[i], digits)), ASK(pStrFromTimeInterval(b, 0, times[i], digits)), ASK(pStrFromTimeInterval(b, 40, times[i], digits));
    for (int digits = -3; digits < 1; digits++) ASK(pStrFromTimeInterval(b, 40, 93784000, digits));
    static const WORD pairs[][2] = {{'a', 'b'}, {'b', 'a'}, {'a', 0}, {0, 'a'}, {0xAD, 0}, {0xAD, 'a'}, {0xE9, 'e'}, {0xE4, 0x61}, {'-', '\''}, {'1', 'a'}, {0xD800, 0xDC00}, {0xFFFF, 0}, {0x301, 0}, {0x81E9, 0xE9}, {0x81, 0x8D}};
    printf("\nChrCmpI:");
    for (int i = 0; i < 15; i++) ASK(pChrCmpI(pairs[i][0], pairs[i][1]));
    static const T *const texts[] = {T_("abc"), T_("ABC"), T_("abcd"), T_(""), T_("a\xAD" "bc"), T_("co-op"), T_("coop")};
    printf("\nequal:");
    for (int c = 0; c < 2; c++)
        for (int i = 0; i < 7; i++)
            for (int k = 0; k < 7; k++) {
                printf(" ");
                for (int n = -2; n < 6; n++) printf("%d", pIntlStrEqWorker(c, texts[i], texts[k], n));
                if (pStrIsIntlEqual) {
                    printf("/");
                    for (int n = -2; n < 6; n++) printf("%d", pStrIsIntlEqual(c, texts[i], texts[k], n));
                }
            }
    const T *path = T_("D:\\x\\a.tar.gz"), *list[] = {T_(".zip"), T_(".GZ"), T_(".gz"), T_(".tar.gz"), T_("D:\\x\\a.tar.gz"), T_("")};
    printf("\nsuffix at:");
    for (int i = 0; i < 6; i++)
        for (int n = 1; n < 7 - i; n += 2) {
            const T *p = pPathFindSuffixArray(path, list + i, n);
            printf(" %d", p ? (int)(p - path) : -1);
        }
    HKEY key;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\.m11probe", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    static WCHAR longer[400];
    static T given[400];
    for (int i = 0; i < 399; i++) longer[i] = 'a' + i % 26, given[i] = 'a' + i % 26;
    printf("\ncontent of");
    for (int n = 250; n < 270; n++) {
        longer[n] = 0, given[n] = 0;
        RegSetValueExW(key, L"Content Type", 0, REG_SZ, (const BYTE *)longer, 2 * n + 2);
        printf(" %d=%d", n, pPathIsContentType(T_("x.m11probe"), given));
        longer[n] = 'a' + n % 26, given[n] = 'a' + n % 26;
    }
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Classes\\.m11probe");
    printf("\n");
    for (int which = 0; which < 4; which++)
        for (int flags = 0; flags < 0x24; flags++) {
            HUSKEY us = NULL;
            if (flags > 4 && flags < 16) continue;
            pSHRegCreateUSKey(T_("Software\\m11-shlwapi-probe"), KEY_ALL_ACCESS, NULL, &us, 6);
            if (which & 1) RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\m11-shlwapi-probe\\new", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL), RegCloseKey(key);
            if (which & 2) RegCreateKeyExW(HKEY_LOCAL_MACHINE, L"Software\\m11-shlwapi-probe\\new", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL), RegCloseKey(key);
            printf("delete %d, flags %x:", which, flags), ASK(pSHRegDeleteEmptyUSKey(us, T_("new"), flags));
            printf(" left %d %d", !RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\m11-shlwapi-probe\\new"), !RegDeleteKeyW(HKEY_LOCAL_MACHINE, L"Software\\m11-shlwapi-probe\\new"));
            DWORD n = 77;
            if (!which) printf(", asked"), ASK(pSHRegQueryInfoUSKey(us, &n, NULL, NULL, NULL, flags));
            printf("\n");
            if (us) pSHRegCloseUSKey(us);
        }
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11-shlwapi-probe"), RegDeleteTreeW(HKEY_LOCAL_MACHINE, L"Software\\m11-shlwapi-probe");
}
#endif
