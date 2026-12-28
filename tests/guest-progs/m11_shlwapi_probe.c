// level: crt
// link: advapi32 ole32 oleaut32 gdi32 user32
// cflags: -fms-extensions
//
// Asks shlwapi.dll what its string, path and colour functions do in both widths with
// rooms of every size, texts that do not fit, counts below 0, NULL and bad pointers
// (D1467). It only prints.
#ifndef WIDE
#include "m11_shlwapi_ask.h"
#include <shtypes.h>
#include <oleauto.h>

static WCHAR folder[MAX_PATH + 60];
static char folder_a[MAX_PATH + 60];

#define WIDE 0
#include "m11_shlwapi_probe.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_probe.c"
#undef WIDE

static void wide_only(void) {
    F(HRESULT, StrFormatByteSizeEx, (ULONGLONG, DWORD, WCHAR *, UINT));
    F(char *, StrFormatByteSize64A, (LONGLONG, char *, UINT));
    F(WCHAR *, StrCpyW, (WCHAR *, const WCHAR *));
    F(WCHAR *, StrCatW, (WCHAR *, const WCHAR *));
    F(HRESULT, StrRetToBSTR, (STRRET *, LPCITEMIDLIST, BSTR *));
    WCHAR b[16];
    for (int cch = 0; cch < 10; cch++) {
        memcpy(b, L"~~~~~~~~~~~~~~~", 32);
        printf("size ex 1340 in %d:", cch);
        ASK(pStrFormatByteSizeEx(1340, 2, b, cch));
        units(b, 10);
        printf("\n");
    }
    for (int flags = 0; flags < 6; flags++) {
        memcpy(b, L"~~~~~~~~~~~~~~~", 32);
        printf("size ex flags %d:", flags);
        ASK(pStrFormatByteSizeEx(1346, flags, b, 16));
        units(b, 10);
        printf("\n");
    }
    printf("size ex NULL:"), ASK(pStrFormatByteSizeEx(1340, 2, NULL, 16)), ASK(pStrFormatByteSizeEx(1340, 2, NULL, 0));
    ASK(pStrFormatByteSizeEx(1340, 2, BAD, 16)), ASK(pStrFormatByteSizeEx(1340, 0, NULL, 0));
    printf("\nsize 64 NULL:"), ASK(pStrFormatByteSize64A(1340, NULL, 16)), ASK(pStrFormatByteSize64A(1340, NULL, 0));
    memcpy(b, L"ab\0~~~~~~", 20);
    printf("\ncopy NULL:"), ASK(pStrCpyW(NULL, L"x") == NULL), ASK(pStrCpyW(b, NULL) == b), units(b, 5);
    printf("\ncat NULL:"), ASK(pStrCatW(NULL, L"x") == NULL), ASK(pStrCatW(b, NULL) == b), units(b, 5);
    printf("\ncopy bad:"), ASK(pStrCpyW(BAD, L"x") == NULL), ASK(pStrCpyW(b, BAD) == b), ASK(pStrCatW(BAD, L"x") == NULL), ASK(pStrCatW(b, BAD) == b);
    printf("\n");
    for (int kind = 0; kind < 5; kind++) {
        STRRET r = {.uType = kind};
        BSTR out = (BSTR)BAD;
        if (kind == 0) r.pOleStr = CoTaskMemAlloc(12), memcpy(r.pOleStr, L"heath", 12);
        else strcpy(r.cStr, "heather");
        if (kind == 1) r.uOffset = 2;
        printf("to BSTR %d:", kind);
        ASK(pStrRetToBSTR(&r, (void *)"\7\0heat\0\0", &out));
        if (out == (BSTR)BAD) printf(" untouched");
        else if (out) printf(" %u", SysStringLen(out)), units(out, SysStringLen(out) + 1), SysFreeString(out);
        else printf(" NULL");
        if (kind == 0) printf(", then type %u, text %s", r.uType, r.pOleStr ? "stays" : "NULL");
        printf("\n");
    }
    STRRET r = {.uType = 2};
    strcpy(r.cStr, "x");
    BSTR out = (BSTR)BAD;
    printf("to BSTR NULL:"), ASK(pStrRetToBSTR(NULL, NULL, &out)), printf(out == (BSTR)BAD ? " untouched" : " written"), ASK(pStrRetToBSTR(&r, NULL, NULL));
    ASK(pStrRetToBSTR(&r, NULL, BAD)), ASK(pStrRetToBSTR(BAD, NULL, &out));
    printf("\n");
}

static void colours(void) {
    F(void, ColorRGBToHLS, (COLORREF, WORD *, WORD *, WORD *));
    F(COLORREF, ColorHLSToRGB, (WORD, WORD, WORD));
    F(COLORREF, ColorAdjustLuma, (COLORREF, int, BOOL));
    WORD h = 7, l = 7, s = 7;
    printf("no hue:"), ASK((pColorRGBToHLS(0x123456, NULL, &l, &s), 1)), printf(" %u %u\n", l, s);
    l = s = 7, printf("no luminance:"), ASK((pColorRGBToHLS(0x123456, &h, NULL, &s), 1)), printf(" %u %u\n", h, s);
    h = l = 7, printf("no saturation:"), ASK((pColorRGBToHLS(0x123456, &h, &l, NULL), 1)), printf(" %u %u\n", h, l);
    h = l = s = 7, printf("bad saturation:"), ASK((pColorRGBToHLS(0x123456, &h, &l, BAD), 1)), printf(" %u %u\n", h, l);
    static const DWORD rgb[] = {0, 0xFFFFFF, 0x808080, 0xFF123456, 0x010203, 0x0000FF, 0xFF00FF, 0xFE0100, 0x7F8081};
    for (int i = 0; i < 9; i++) {
        pColorRGBToHLS(rgb[i], &h, &l, &s);
        printf("colour %lx: %u %u %u, luma", rgb[i], h, l, s);
        for (int n = -1500; n <= 1500; n += 500) printf(" %lx %lx", pColorAdjustLuma(rgb[i], n, TRUE), pColorAdjustLuma(rgb[i], n / 10, FALSE));
        printf("\n");
    }
    static const WORD hls[][3] = {{0, 0, 0}, {240, 240, 240}, {241, 120, 240}, {300, 120, 240}, {40, 300, 100}, {80, 120, 300}, {160, 60, 0}, {161, 60, 0}, {200, 130, 77}, {65535, 65535, 65535}};
    for (int i = 0; i < 10; i++) printf("hls %u %u %u: %lx\n", hls[i][0], hls[i][1], hls[i][2], pColorHLSToRGB(hls[i][0], hls[i][1], hls[i][2]));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    GetTempPathW(MAX_PATH, folder);
    lstrcatW(folder, L"m11-shlwapi-probe");
    GetTempPathA(MAX_PATH, folder_a);
    lstrcatA(folder_a, "m11-shlwapi-probe");
    PART(sizesA), PART(sizesW);
    PART(retA), PART(retW);
    PART(printsA), PART(printsW);
    PART(partsA), PART(partsW);
    PART(wide_only);
    PART(rootsA), PART(rootsW);
    PART(compactsA), PART(compactsW);
    PART(findsA), PART(findsW);
    PART(foldersA), PART(foldersW);
    PART(editsA), PART(editsW);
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

static void NAME(sizes)(void) {
#if WIDE
    WCHAR *(WINAPI * pSize)(LONGLONG, WCHAR *, UINT) = (void *)GetProcAddress(shl, "StrFormatByteSizeW");
#else
    char *(WINAPI * pSize)(DWORD, char *, UINT) = (void *)GetProcAddress(shl, "StrFormatByteSizeA");
#endif
    FT(T *, StrFormatKBSize, (LONGLONG, T *, UINT));
    FT(int, StrFromTimeInterval, (T *, UINT, DWORD, int));
    T b[40];
    for (int cch = 0; cch < 10; cch++) {
        printf("in %d, size:", cch);
        NAME(fresh)(b, 12), ASK(pSize(1340, b, cch) == b), SHOW(b, 10);
        printf(", 0:"), NAME(fresh)(b, 12), ASK(pSize(0, b, cch) == b), SHOW(b, 10);
        printf(", KB:"), NAME(fresh)(b, 12), ASK(pStrFormatKBSize(2345678, b, cch) == b), SHOW(b, 10);
        printf(", time:"), NAME(fresh)(b, 12), ASK(pStrFromTimeInterval(b, cch, 74000, 3)), SHOW(b, 10);
        printf("\n");
    }
    printf("NULL:"), ASK(pSize(1340, NULL, 10) == NULL), ASK(pSize(1340, NULL, 0) == NULL), ASK(pStrFormatKBSize(1, NULL, 10) == NULL);
    ASK(pStrFormatKBSize(1, NULL, 0) == NULL), ASK(pStrFromTimeInterval(NULL, 10, 74000, 3)), ASK(pStrFromTimeInterval(NULL, 0, 74000, 3));
    printf("\nbad:"), ASK(pSize(1340, BAD, 10) == NULL), ASK(pSize(1340, BAD, 0) == BAD), ASK(pStrFormatKBSize(1, BAD, 10) == NULL), ASK(pStrFromTimeInterval(BAD, 10, 74000, 3));
    printf("\n");
    for (int digits = -1; digits < 9; digits++)
        printf("digits %d:", digits), NAME(fresh)(b, 30), ASK(pStrFromTimeInterval(b, 40, 93784000, digits)), SHOW(b, 32), printf("\n");
}

static void NAME(ret)(void) {
    FT(HRESULT, StrRetToBuf, (STRRET *, LPCITEMIDLIST, T *, UINT));
    FT(HRESULT, StrRetToStr, (STRRET *, LPCITEMIDLIST, T **));
    T b[16];
    static const char item[] = "\7\0heat\0\0";
    for (int kind = 0; kind < 6; kind++)
        for (int cch = 0; cch < 8; cch += cch ? 6 : 1) {
            STRRET r = {.uType = kind};
            if (kind == 0) r.pOleStr = CoTaskMemAlloc(16), memcpy(r.pOleStr, L"heather", 16);
            else strcpy(r.cStr, "heather");
            if (kind == 1) r.uOffset = 2;
            NAME(fresh)(b, 12);
            printf("type %d in %d:", kind, cch), ASK(pStrRetToBuf(&r, (void *)item, b, cch)), SHOW(b, 10);
            if (kind == 0) printf(", then type %u, text %s", r.uType, r.pOleStr ? "stays" : "NULL");
            printf("\n");
        }
    for (int kind = 0; kind < 4; kind++) {
        STRRET r = {.uType = kind};
        T *out = BAD;
        if (kind == 0) r.pOleStr = CoTaskMemAlloc(16), memcpy(r.pOleStr, L"heather", 16);
        else strcpy(r.cStr, "heather");
        if (kind == 1) r.uOffset = 2;
        printf("type %d to a string:", kind), ASK(pStrRetToStr(&r, (void *)item, &out));
        if (out == BAD) printf(" untouched");
        else if (out) SHOW(out, 8), CoTaskMemFree(out);
        else printf(" NULL");
        if (kind == 0) printf(", then type %u, text %s", r.uType, r.pOleStr ? "stays" : "NULL");
        printf("\n");
    }
    STRRET none = {.uType = 0}, offset = {.uType = 1, .uOffset = 2}, text = {.uType = 2}, bad = {.uType = 0};
    T *out = BAD;
    bad.pOleStr = BAD;
    strcpy(text.cStr, "x");
    NAME(fresh)(b, 12);
    printf("no text:"), ASK(pStrRetToBuf(&none, NULL, b, 10)), SHOW(b, 4), ASK(pStrRetToStr(&none, NULL, &out)), printf(out == BAD ? " untouched" : out ? " text" : " NULL");
    NAME(fresh)(b, 12), out = BAD;
    printf("\nno item:"), ASK(pStrRetToBuf(&offset, NULL, b, 10)), SHOW(b, 4), ASK(pStrRetToStr(&offset, NULL, &out)), printf(out == BAD ? " untouched" : out ? " text" : " NULL");
    NAME(fresh)(b, 12), out = BAD;
    printf("\nNULL:"), ASK(pStrRetToBuf(NULL, NULL, b, 10)), SHOW(b, 4), ASK(pStrRetToBuf(&text, NULL, NULL, 10)), ASK(pStrRetToBuf(&text, NULL, NULL, 0));
    ASK(pStrRetToStr(NULL, NULL, &out)), printf(out == BAD ? " untouched" : " written"), ASK(pStrRetToStr(&text, NULL, NULL));
    printf("\nbad:"), ASK(pStrRetToBuf(BAD, NULL, b, 10)), ASK(pStrRetToBuf(&text, NULL, BAD, 10)), ASK(pStrRetToBuf(&bad, NULL, b, 10)), ASK(pStrRetToStr(&text, NULL, BAD));
    printf("\n");
}

static void NAME(prints)(void) {
    int(__cdecl * p)(T *, int, const T *, ...) = (void *)GetProcAddress(shl, WIDE ? "wnsprintfW" : "wnsprintfA");
    T b[64];
    for (int cch = -2; cch < 8; cch++) printf("print in %d:", cch), NAME(fresh)(b, 12), ASK(p(b, cch, T_("abc%d"), 45)), SHOW(b, 10), printf("\n");
#define SAY(what, ...) printf("%s:", what), NAME(fresh)(b, 40), ASK(p(b, 60, __VA_ARGS__)), SHOW(b, 24), printf("\n")
    SAY("%d", T_("%d|%i|%u"), -5, -6, -7);
    SAY("%5d", T_("%5d|%-5d|"), 42, 42);
    SAY("%05d", T_("%05d|%.3d"), 42, 7);
    SAY("%05d below 0", T_("%05d|%5.3d"), -42, -7);
    SAY("%+d", T_("%+d|"), 42);
    SAY("% d", T_("% d|"), 42);
    SAY("%x", T_("%x|%X|%#x|%#X"), 0xab, 0xab, 0xab, 0xab);
    SAY("%#010x", T_("%#010x|%08X"), 0xab, 0xab);
    SAY("%p", T_("%p|"), (void *)(ULONG_PTR)0xabcd);
    SAY("%Ix", T_("%Ix|%I64x"), (ULONG_PTR)0xabcd, 0x123456789ALL);
    SAY("%I32x", T_("%I32x|"), 0xabcd);
    SAY("%llx", T_("%llx|"), 0x123456789ALL);
    SAY("%ld", T_("%ld|%lu|%lx|%li"), -5L, 5UL, 0xabUL, -6L);
    SAY("%hd", T_("%hd|%hu|"), 0x12345, 0x12345);
    SAY("%s", T_("%s|%5s|%-5s|%.2s"), T_("one"), T_("two"), T_("six"), T_("ten"));
    SAY("%S", T_("%S|"), WIDE ? (void *)"other" : (void *)L"other");
    SAY("%hs", T_("%hs|"), "narrow");
    SAY("%ls", T_("%ls|%ws"), L"wide", L"wider");
    SAY("%lS", T_("%lS|"), L"wide");
    SAY("%c", T_("%c|%5c|%-5c|"), 'x', 'y', 'z');
    SAY("%C", T_("%C|%lc|%hc"), 'x', 'y', 'z');
    SAY("%c of 0", T_("a%cb"), 0);
    SAY("%*d", T_("%*d|%.*s|"), 6, 42, 2, T_("abcdef"));
    SAY("%%", T_("100%%|%"));
    SAY("%q", T_("%q|%d"), 7, 8);
    SAY("%o", T_("%o|"), 8);
    SAY("%e", T_("%e|%d"), 1.0, 8);
    SAY("%n", T_("%b|%d"), 7, 8);
    SAY("NULL text", T_("%s|%S"), NULL, NULL);
    SAY("a % at the end", T_("a%"));
    SAY("%5%", T_("%5%|%d"), 3);
    SAY("%.0d", T_("%.0d|%.0s|"), 0, T_("abc"));
    SAY("%-05d", T_("%-05d|%0-5d|"), 42, 42);
    SAY("%#d", T_("%#d|%#s"), 42, T_("abc"));
    printf("no place:"), ASK(p(NULL, 10, T_("x"))), ASK(p(NULL, 0, T_("x"))), NAME(fresh)(b, 5), ASK(p(b, 10, NULL)), SHOW(b, 3), printf("\n");
    printf("bad:"), ASK(p(BAD, 10, T_("x"))), ASK(p(b, 10, BAD)), ASK(p(b, 10, T_("%s"), BAD)), SHOW(b, 3), printf("\n");
#undef SAY
}

static void NAME(parts)(void) {
    FT(T *, StrNCat, (T *, const T *, int));
    FT(BOOL, ChrCmpI, (WORD, WORD));
    FT(BOOL, IntlStrEqWorker, (BOOL, const T *, const T *, int));
    FT(T, SHStripMneumonic, (T *));
    FT(BOOL, PathMatchSpec, (const T *, const T *));
    FT(void, PathRemoveBlanks, (T *));
    T b[80];
    NAME(fresh)(b, 8), b[2] = 0;
    printf("cat NULL:"), ASK(pStrNCat(NULL, T_("x"), 5) == NULL), ASK(pStrNCat(b, NULL, 5) == b), SHOW(b, 6), ASK(pStrNCat(b, T_("x"), -5) == b), SHOW(b, 6);
    ASK(pStrNCat(b, BAD, 5) == b), SHOW(b, 6), ASK(pStrNCat(b, BAD, 0) == b), ASK(pStrNCat(BAD, T_("x"), 5) == BAD), printf("\n");
    static const WORD pairs[][2] = {{'a', 'A'}, {'a', 'b'}, {0, 0}, {'a', 0}, {0, 'a'}, {0xE9, 0xC9}, {0xDF, 0x53}, {0x131, 'I'}, {'i', 'I'}, {0xFF, 0x178}, {0x9F, 0xFF}, {0x141, 'A'}, {0x161, 0x141}, {'1', '1'}, {0xAD, 0}, {0xAD, 0xAD}, {'_', '-'}, {0x3C3, 0x3C2}, {0xFF21, 'A'}, {'A', 0xC1}};
    printf("ChrCmpI:");
    for (int i = 0; i < 20; i++) ASK(pChrCmpI(pairs[i][0], pairs[i][1]) != 0);
    printf("\nIntlStrEqWorker:");
    for (int n = -2; n < 5; n++) ASK(pIntlStrEqWorker(FALSE, T_("abcX"), T_("ABCy"), n)), ASK(pIntlStrEqWorker(TRUE, T_("abcX"), T_("ABCy"), n));
    printf("\nIntlStrEqWorker NULL:"), ASK(pIntlStrEqWorker(FALSE, NULL, T_("a"), 1)), ASK(pIntlStrEqWorker(FALSE, T_("a"), NULL, 1)), ASK(pIntlStrEqWorker(FALSE, NULL, NULL, 1)), ASK(pIntlStrEqWorker(FALSE, BAD, T_("a"), 1));
    printf("\n");
    static const T *const menus[] = {T_("&File"), T_("a&&b"), T_("x (&Y)"), T_("&"), T_(""), T_("Save &As..."), T_("(&E)"), T_("E&xit\tAlt+X"), T_("&&"), T_("&&&c"), T_("a&b&c"), T_("end&"), T_("Open(&O)..."), T_("Open (&O)\tCtrl"), T_("(&E) x"), T_("a (&&b)"), T_("A(&B"), T_("x (&)"), T_("&\t"), T_("n (&ab)"), T_("none")};
    for (int i = 0; i < 21; i++) {
        int n = 0;
        NAME(fresh)(b, 30);
        while ((b[n] = menus[i][n])) n++;
        printf("menu %d:", i), ASK((WIDE ? 0xFFFF : 0xFF) & pSHStripMneumonic(b)), SHOW(b, 20), printf("\n");
    }
    printf("menu NULL:"), ASK(0xFF & pSHStripMneumonic(NULL)), ASK(0xFF & pSHStripMneumonic(BAD)), printf("\n");
    static const T *const specs[][2] = {{T_("a.txt"), T_("*.txt")}, {T_("a.txt"), T_("*.doc;*.txt")}, {T_("a.txt"), T_("*.doc; *.txt")}, {T_("a.txt"), T_("*.txt ")}, {T_("a.txt"), T_("")}, {T_(""), T_("")}, {T_(""), T_("*")}, {T_("a"), T_("*.*")}, {T_("a;b"), T_("a;b")}, {T_("c:\\d\\a.txt"), T_("*.TXT")}, {T_("a.txt"), T_(";")}, {T_("a.txt"), T_("a.txt;")}, {T_("a"), T_("a?")}, {T_("a."), T_("a.?")}, {T_("aXbXc"), T_("a*b*c")}, {T_("a"), T_("**a")}, {T_("a b"), T_(" a b")}, {T_(" a"), T_("a")}, {T_("a.txt"), T_("*.*.txt")}, {T_("a.txt.txt"), T_("*.txt")}, {T_("a"), T_("*?")}, {T_(""), T_("?")}, {T_("a"), T_(".*")}};
    printf("match:");
    for (int i = 0; i < 23; i++) ASK(pPathMatchSpec(specs[i][0], specs[i][1]));
    printf("\nmatch NULL:"), ASK(pPathMatchSpec(NULL, T_("*"))), ASK(pPathMatchSpec(T_("a"), NULL)), ASK(pPathMatchSpec(NULL, NULL)), ASK(pPathMatchSpec(BAD, T_("*"))), ASK(pPathMatchSpec(T_("a"), BAD));
    static T big[70001];
    for (int n = 4000; n < 70000; n = n * 2 + 1) {
        for (int i = 0; i < n; i++) big[i] = 'x';
        big[n] = 0;
        printf("\nmatch %d:", n), ASK(pPathMatchSpec(big, T_("x*x"))), ASK(pPathMatchSpec(T_("a"), big));
    }
    static const T *const blanks[] = {T_("  a b  "), T_("   "), T_(""), T_("\ta\t "), T_("a "), T_(" a")};
    for (int i = 0; i < 6; i++) {
        int n = 0;
        NAME(fresh)(b, 30);
        while ((b[n] = blanks[i][n])) n++;
        printf("\nblanks %d:", i), ASK((pPathRemoveBlanks(b), 1)), SHOW(b, 10);
    }
    printf("\nblanks NULL:"), ASK((pPathRemoveBlanks(NULL), 1)), ASK((pPathRemoveBlanks(BAD), 1)), printf("\n");
}

/// Which entry of the list it is, -1 for NULL.
static int NAME(place)(const T *found, const T *const *list, int n) {
    if (!found) return -1;
    for (int i = 0; i < n; i++)
        if (list[i] == found) return i;
    return 99;
}

static void NAME(roots)(void) {
    FT(T *, PathBuildRoot, (T *, int));
    FT(T *, PathFindSuffixArray, (const T *, const T *const *, int));
    FT(BOOL, PathIsNetworkPath, (const T *));
    FT(BOOL, PathIsContentType, (const T *, const T *));
    T b[16];
    static const int drives[] = {-1, 0, 25, 26, 27, 31, 0x7FFFFFFF, (int)0x80000000};
    for (int i = 0; i < 8; i++) printf("drive %d:", drives[i]), NAME(fresh)(b, 8), ASK(pPathBuildRoot(b, drives[i]) == b), SHOW(b, 6), printf("\n");
    printf("drive NULL:"), ASK(pPathBuildRoot(NULL, 2) == NULL), ASK(pPathBuildRoot(NULL, 26) == NULL), ASK(pPathBuildRoot(BAD, 2) == BAD), printf("\n");
    const T *list[] = {T_(".TXT"), T_(""), T_("xt"), T_(".txt"), NULL, T_("a.txt")};
#define WHERE(path, l, n) ASK(NAME(place)(pPathFindSuffixArray(path, l, n), l, 6))
    printf("suffix:"), WHERE(T_("a.txt"), list, 6), WHERE(T_("a.TXT"), list, 6), WHERE(T_("a.Txt"), list, 6), WHERE(T_("a.txt"), list + 2, 4), WHERE(T_("a.doc"), list, 4), WHERE(T_("a.doc"), list, 1), WHERE(T_("a.doc"), list, 6);
    WHERE(T_(""), list, 4), WHERE(T_("t"), list + 2, 1), WHERE(T_("a.txt"), list, 0), WHERE(T_("a.txt"), list, -1);
    printf("\nsuffix NULL:"), WHERE(NULL, list, 4), WHERE(T_("a.txt"), NULL, 4), WHERE(T_("a.txt"), NULL, 0), WHERE(T_("a.doc"), list + 4, 1), WHERE(BAD, list, 4), WHERE(T_("a"), BAD, 1), printf("\n");
    static const T *const nets[] = {T_(""), T_("\\\\"), T_("\\\\a"), T_("\\\\a\\b"), T_("//a/b"), T_("c:\\x"), T_("\\\\?\\c:\\x"), T_("\\\\?\\UNC\\a\\b"), T_("\\a"), T_("Q:"), T_("1:\\"), T_("\\\\.\\x")};
    printf("network:");
    for (int i = 0; i < 12; i++) ASK(pPathIsNetworkPath(nets[i]));
    printf("\nnetwork NULL:"), ASK(pPathIsNetworkPath(NULL)), ASK(pPathIsNetworkPath(BAD)), printf("\n");
    HKEY key;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\.m11probe", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
#define TYPE(p, c) ASK(pPathIsContentType(p, c))
    printf("content without a value:"), TYPE(T_("x.m11probe"), T_("m11/a")), TYPE(T_("x.m11probe"), T_("")), printf("\n");
    static const struct {
        const WCHAR *text;
        DWORD kind, size;
    } values[] = {{L"m11/a", REG_SZ, 12}, {L"m11/a", REG_SZ, 10}, {L"m11/a", REG_EXPAND_SZ, 12}, {L"", REG_SZ, 2}, {L"m11/a", REG_BINARY, 12}, {L"m11/a", REG_SZ, 11}};
    for (int i = 0; i < 6; i++) {
        RegSetValueExW(key, L"Content Type", 0, values[i].kind, (const BYTE *)values[i].text, values[i].size);
        printf("content %d:", i), TYPE(T_("x.m11probe"), T_("m11/a")), TYPE(T_("x.m11probe"), T_("M11/A")), TYPE(T_("x.m11probe"), T_("m11")), TYPE(T_("x.m11probe"), T_("")), TYPE(T_("x.M11PROBE"), T_("m11/a")), printf("\n");
    }
    printf("content NULL:"), TYPE(NULL, T_("m11/a")), TYPE(T_("x.m11probe"), NULL), TYPE(BAD, T_("m11/a")), TYPE(T_("x.m11probe"), BAD), TYPE(T_("x"), T_("m11/a")), TYPE(T_("x."), T_("m11/a")), TYPE(T_(".m11probe"), T_("m11/a")), printf("\n");
    static WCHAR longer[900];
    static T given[900];
    for (int i = 0; i < 899; i++) longer[i] = 'a' + i % 26, given[i] = 'a' + i % 26;
    for (int n = 100; n < 899; n += 100) {
        longer[n] = 0, given[n] = 0;
        RegSetValueExW(key, L"Content Type", 0, REG_SZ, (const BYTE *)longer, 2 * n + 2);
        printf("content of %d:", n), TYPE(T_("x.m11probe"), given), printf("\n");
        longer[n] = 'a' + n % 26, given[n] = 'a' + n % 26;
    }
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\Classes\\.m11probe");
}

static void NAME(compacts)(void) {
    FT(BOOL, PathCompactPathEx, (T *, const T *, UINT, DWORD));
    FT(BOOL, PathCompactPath, (HDC, T *, UINT));
    static const T *const paths[] = {T_("D:\\maps\\northern\\village.map"), T_("village.map"), T_("D:/maps/northern/village.map"), T_("\\\\server\\share\\some folder\\a"), T_("D:\\maps\\"), T_("a\\b"), T_("a"), T_("D:\\averylongfoldername\\x")};
    T b[64];
    for (int p = 0; p < 8; p++) {
        for (int cch = 0; cch < 31; cch++) printf("compact %d in %d:", p, cch), NAME(fresh)(b, 40), ASK(pPathCompactPathEx(b, paths[p], cch, 0)), SHOW(b, 32), printf("\n");
        for (int flags = 1; flags < 5; flags *= 2) printf("compact %d, flags %x:", p, flags), NAME(fresh)(b, 40), ASK(pPathCompactPathEx(b, paths[p], 14, flags)), SHOW(b, 16), printf("\n");
        printf("compact %d, flags '/':", p), NAME(fresh)(b, 40), ASK(pPathCompactPathEx(b, paths[p], 14, '/')), SHOW(b, 16), printf("\n");
    }
    int n = 0;
    while ((b[n] = paths[0][n])) n++;
    printf("compact in place:"), ASK(pPathCompactPathEx(b, b, 16, 0)), SHOW(b, 18);
    printf("\ncompact NULL:"), ASK(pPathCompactPathEx(NULL, paths[0], 16, 0)), NAME(fresh)(b, 40), ASK(pPathCompactPathEx(b, NULL, 16, 0)), SHOW(b, 4), ASK(pPathCompactPathEx(BAD, paths[0], 16, 0)), ASK(pPathCompactPathEx(b, BAD, 16, 0)), SHOW(b, 4), printf("\n");
    HDC dc = CreateCompatibleDC(NULL);
    HFONT font = CreateFontW(-12, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"Courier New"), old = SelectObject(dc, font);
    for (int p = 0; p < 8; p++)
        for (int dx = 0; dx < 260; dx += 37) {
            static T own[300];
            int i = 0;
            while ((own[i] = paths[p][i])) i++;
            printf("compact %d to %d:", p, dx), ASK(pPathCompactPath(dc, own, dx)), SHOW(own, 32), printf("\n");
        }
    static T own[300];
    printf("compact with nothing:"), ASK(pPathCompactPath(dc, own, 10)), ASK(pPathCompactPath(dc, NULL, 10)), ASK(pPathCompactPath(dc, BAD, 10)), ASK(pPathCompactPath(NULL, own, 10)), ASK(pPathCompactPath((HDC)(ULONG_PTR)0x777, own, 10)), printf("\n");
    SelectObject(dc, old), DeleteObject(font), DeleteDC(dc);
}

static void NAME(finds)(void) {
    FT(BOOL, PathFindOnPath, (T *, const T *const *));
    T b[MAX_PATH + 40];
    static const T *const names[] = {T_("kernel32.dll"), T_("KERNEL32"), T_("notepad.exe"), T_("notepad"), T_("explorer.exe"), T_("win.ini"), T_("m11 none.exe"), T_(""), T_("system32"), T_("drivers\\etc\\hosts"), T_("C:\\kernel32.dll"), T_("."), T_("m11 own.txt")};
#if WIDE
    const WCHAR *own[] = {L"Q:\\none", folder, NULL}, *slash[] = {b, NULL};
#else
    const char *own[] = {"Q:\\none", folder_a, NULL}, *slash[] = {b, NULL};
#endif
    (void)slash;
    WCHAR file[MAX_PATH + 80];
    CreateDirectoryW(folder, NULL);
    lstrcpyW(file, folder), lstrcatW(file, L"\\m11 own.txt");
    CloseHandle(CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    for (int i = 0; i < 13; i++)
        for (int o = 0; o < 2; o++) {
            int n = 0, slashes = 0;
            while ((b[n] = names[i][n])) n++;
            printf("find %d%s:", i, o ? " in own folders" : ""), ASK(pPathFindOnPath(b, o ? own : NULL));
            for (n = 0; b[n]; n++) slashes += b[n] == '\\';
            while (n && b[n - 1] != '\\') n--;
            printf(" %s", slashes ? "with a folder" : "alone"), SHOW(b + n, lstrlenW(L"m11 own.txt")), printf("\n");
        }
    printf("find NULL:"), ASK(pPathFindOnPath(NULL, NULL)), ASK(pPathFindOnPath(BAD, NULL));
    int n = 0;
    while ((b[n] = names[6][n])) n++;
    ASK(pPathFindOnPath(b, BAD)), SHOW(b, 5), printf("\n");
    DeleteFileW(file), RemoveDirectoryW(folder);
}

static void NAME(folders)(void) {
    FT(BOOL, PathIsDirectoryEmpty, (const T *));
    FT(BOOL, PathIsSystemFolder, (const T *, DWORD));
    FT(BOOL, PathMakeSystemFolder, (const T *));
    FT(BOOL, PathUnmakeSystemFolder, (const T *));
    FT(BOOL, PathIsDirectory, (const T *));
    T dir[MAX_PATH + 80], slash[MAX_PATH + 80], none[MAX_PATH + 80], inside[MAX_PATH + 80];
#if WIDE
    lstrcpyW(dir, folder);
#else
    lstrcpyA(dir, folder_a);
#endif
#define JOIN(to, end) do { int i_ = 0, j_ = 0; const T *e_ = end; for (; dir[i_]; i_++) to[i_] = dir[i_]; while ((to[i_++] = e_[j_++])) {} } while (0)
    JOIN(slash, T_("\\"));
    JOIN(none, T_("-none"));
    JOIN(inside, T_("\\a.txt"));
    WCHAR file[MAX_PATH + 80];
    lstrcpyW(file, folder), lstrcatW(file, L"\\a.txt");
    CreateDirectoryW(folder, NULL);
#define EMPTY(p) ASK(pPathIsDirectoryEmpty(p))
    printf("empty:"), EMPTY(dir), EMPTY(slash), EMPTY(none);
    CloseHandle(CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    printf("\nfull:"), EMPTY(dir), EMPTY(slash), EMPTY(inside);
    SetFileAttributesW(file, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM);
    printf("\nhidden:"), EMPTY(dir);
    SetFileAttributesW(file, FILE_ATTRIBUTE_NORMAL);
    printf("\nempty of no folder:"), EMPTY(NULL), EMPTY(T_("")), EMPTY(BAD), EMPTY(T_("*")), printf("\n");
#define DIR(p) ASK(pPathIsDirectory(p))
    printf("directory:"), DIR(dir), DIR(slash), DIR(none), DIR(inside), DIR(NULL), DIR(T_("")), DIR(BAD), DIR(T_("\\")), DIR(T_(".")), DIR(T_("NUL")), DIR(T_("C:")), DIR(T_("\\\\")), DIR(T_("\\\\?\\C:\\")), DIR(T_("C:\\*")), printf("\n");
    static const DWORD attributes[] = {0, 1, 2, 4, 6, 0x10, 0x11, 0x12, 0x14, 0x15, 0x16, 0xFFFFFFFF, 0x20};
    printf("system by attributes:");
    for (int i = 0; i < 13; i++) ASK(pPathIsSystemFolder(NULL, attributes[i]));
    printf("\n");
    static const DWORD sets[] = {0x10, 0x11, 0x12, 0x14, 0x15, 0x2010, 0x1};
    for (int i = 0; i < 7; i++) {
        SetFileAttributesW(folder, sets[i]);
        printf("system folder of %lx: %lx,", sets[i], GetFileAttributesW(folder)), ASK(pPathIsSystemFolder(dir, 0)), ASK(pPathIsSystemFolder(dir, 0x14));
        printf(", made"), ASK(pPathMakeSystemFolder(dir)), printf(" %lx,", GetFileAttributesW(folder)), ASK(pPathIsSystemFolder(dir, 0));
        printf(", unmade"), ASK(pPathUnmakeSystemFolder(dir)), printf(" %lx\n", GetFileAttributesW(folder));
    }
    SetFileAttributesW(folder, FILE_ATTRIBUTE_NORMAL);
    printf("system of a file:"), ASK(pPathIsSystemFolder(inside, 0)), ASK(pPathMakeSystemFolder(inside)), printf(" %lx", GetFileAttributesW(file)), ASK(pPathUnmakeSystemFolder(inside));
    printf(" %lx", GetFileAttributesW(file)), SetFileAttributesW(file, 4), ASK(pPathIsSystemFolder(inside, 0)), ASK(pPathUnmakeSystemFolder(inside)), printf(" %lx", GetFileAttributesW(file)), SetFileAttributesW(file, FILE_ATTRIBUTE_NORMAL);
    printf("\nsystem of nothing:"), ASK(pPathIsSystemFolder(none, 0x14)), ASK(pPathMakeSystemFolder(none)), ASK(pPathUnmakeSystemFolder(none)), ASK(pPathMakeSystemFolder(NULL)), ASK(pPathUnmakeSystemFolder(NULL)), ASK(pPathMakeSystemFolder(BAD)), ASK(pPathIsSystemFolder(BAD, 0));
    // What a made folder has inside.
    printf("\nmade twice:"), ASK(pPathMakeSystemFolder(slash)), ASK(pPathMakeSystemFolder(dir)), printf(" %lx", GetFileAttributesW(folder)), ASK(pPathUnmakeSystemFolder(dir)), ASK(pPathUnmakeSystemFolder(dir));
    WCHAR ini[MAX_PATH + 80];
    lstrcpyW(ini, folder), lstrcatW(ini, L"\\desktop.ini");
    printf(" desktop.ini %lx\n", GetFileAttributesW(ini));
    DeleteFileW(file), DeleteFileW(ini), RemoveDirectoryW(folder);
}

static void NAME(edits)(void) {
    FT(BOOL, PathMakePretty, (T *));
    FT(void, PathRemoveArgs, (T *));
    FT(void, PathUndecorate, (T *));
    static const T *const pretty[] = {T_("D:\\MAPS\\NORTH"), T_("D:\\MAPS\\North"), T_("MAPS"), T_("maps"), T_("M"), T_(""), T_("D:\\MAPS 12-A"), T_("\\\\BOX\\SHARE"), T_("D:/MAPS/X"), T_("\xC9\xC8"), T_("D:"), T_("A.TXT"), T_("123")};
    T b[80];
    for (int i = 0; i < 13; i++) {
        int n = 0;
        NAME(fresh)(b, 30);
        while ((b[n] = pretty[i][n])) n++;
        printf("pretty %d:", i), ASK(pPathMakePretty(b)), SHOW(b, 16), printf("\n");
    }
    static const T *const lines[] = {T_("a.exe b c"), T_("\"a b.exe\" c"), T_("\"a b.exe\""), T_("a.exe "), T_("a.exe"), T_(""), T_(" "), T_(" a b"), T_("\"a b"), T_("a\"b c\"d e"), T_("a\tb"), T_("a  "), T_("\"a\"  b"), T_("  "), T_("a   b")};
    for (int i = 0; i < 15; i++) {
        int n = 0;
        NAME(fresh)(b, 30);
        while ((b[n] = lines[i][n])) n++;
        printf("no arguments %d:", i), ASK((pPathRemoveArgs(b), 1)), SHOW(b, 16), printf("\n");
    }
    static const T *const marked[] = {T_("a[1].txt"), T_("a[12]"), T_("a[].txt"), T_("a[x].txt"), T_("[1].txt"), T_("d\\[1].txt"), T_("d\\a[1].txt"), T_("a[1][2].txt"), T_("a[1]b.txt"), T_("a[1].tar.gz"), T_("a[1.txt"), T_("a1].txt"), T_("a[1]\\b"), T_("a[1] .txt"), T_("a.txt[1]"), T_(""), T_("[1]"), T_("a[1]"), T_("a[-1].x")};
    for (int i = 0; i < 19; i++) {
        int n = 0;
        NAME(fresh)(b, 30);
        while ((b[n] = marked[i][n])) n++;
        printf("undecorate %d:", i), ASK((pPathUndecorate(b), 1)), SHOW(b, 16), printf("\n");
    }
    printf("edit NULL:"), ASK(pPathMakePretty(NULL)), ASK((pPathRemoveArgs(NULL), 1)), ASK((pPathUndecorate(NULL), 1)), ASK(pPathMakePretty(BAD)), ASK((pPathRemoveArgs(BAD), 1)), ASK((pPathUndecorate(BAD), 1)), printf("\n");
}
#endif
