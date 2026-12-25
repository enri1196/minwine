// level: crt
// link: oleaut32 ole32 uuid gdi32 user32
//
// M11, P15 (D1320): what Learn's pages of oleaut32's small functions say and
// Wine does otherwise, and minwine's own answers to bad arguments. Those
// marked inferred have no page.
#include "m11_b_p15_check.h"

// The answers of [MS-OAUT] 2.2.51's pseudocode, by hand where no table of a
// locale plays a part: Wine has other masks and other double-byte rules.
static void hashes(void) {
#define OF(id, s) LHashValOfNameSysA(SYS_WIN32, id, s)
    ULONG us = OF(0x409, "AddRef") & 0xFFFF;
    check("Russian", OF(0x419, "AddRef") == (0x300000 | us));
    check("Ireland", OF(0x1809, "AddRef") == (0xC00000 | us));
    check("Hebrew", OF(0x40D, "AddRef") == (0xE00000 | us));
    check("Japanese", OF(0x411, "AddRef") == (0x400000 | us));
    check("Korean", OF(0x412, "AddRef") == (0x500000 | us));
    check("Simplified", OF(0x804, "AddRef") == (0x600000 | us));
    check("Traditional", OF(0x404, "AddRef") == (0x700000 | us));
    check("Hong Kong", OF(0xC04, "AddRef") == (0x700000 | us));
    check("a wide letter is the letter", OF(0x411, "\x82\x60" "ddRef") == (0x400000 | us));
    check("the wide form of another page is not", OF(0x412, "\x82\x60" "ddRef") != (0x500000 | us));
    check("a lead byte alone ends the name", OF(0x411, "AddRef\x82") == (0x400000 | us));
#undef OF
}

int main(void) {
    hashes();
    static const CLSID cls = {0x7d1b8a31, 0x2c55, 0x4a07, {0x9b, 0x11, 0x53, 0x0e, 0x27, 0x91, 0xaa, 0x02}};
    LPOLESTR *names = (LPOLESTR *)1;
    // Learn: "The function returns TRUE on success and FALSE otherwise."
    check("Polish has names", GetAltMonthNames(0x415, &names) == TRUE && names != NULL);
    check("May in a date", names && names[4] && !lstrcmpW(names[4], L"maja"));
    LPOLESTR *again = NULL;
    check("the same array", GetAltMonthNames(0x415, &again) == TRUE && again == names);
    check("Russian has names", GetAltMonthNames(0x419, &names) == TRUE && names != NULL && names != again);
    check("Arabic has names", GetAltMonthNames(0x401, &names) == TRUE && names != NULL);
    int n = 0;
    while (names && names[n]) n += names[n][0] != 0;
    check("twelve", n == 12);
    check("English has none", GetAltMonthNames(0x409, &names) == FALSE && names == NULL);
    check_hr("no array", GetAltMonthNames(0x409, NULL), E_INVALIDARG);

    // The table of OleTranslateColor has indexes alone beside 0x80.
    COLORREF c = 5;
    check_hr("more than an index", OleTranslateColor(0x80000100, NULL, &c), E_INVALIDARG);
    check_hr("more than an index", OleTranslateColor(0x80010005, NULL, &c), E_INVALIDARG);
    check_hr("more than a palette index", OleTranslateColor(0x01010002, NULL, &c), E_INVALIDARG);
    check("no colour then", c == 5);
    check_hr("no such palette", OleTranslateColor(0x01000001, (HPALETTE)(ULONG_PTR)0x7770, &c), E_INVALIDARG);

    IUnknown *u = NULL;
    IStream *s = NULL;
    DWORD reg = 0;
    CoInitialize(NULL);
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    check_hr("no class", RegisterActiveObject((IUnknown *)s, NULL, 0, &reg), E_INVALIDARG);
    check_hr("no cookie", RegisterActiveObject((IUnknown *)s, &cls, 0, NULL), E_INVALIDARG);
    check_hr("flags", RegisterActiveObject((IUnknown *)s, &cls, 2, &reg), E_INVALIDARG);
    check_hr("no class", GetActiveObject(NULL, NULL, &u), E_INVALIDARG);
    check_hr("no place", GetActiveObject(&cls, NULL, NULL), E_INVALIDARG);
    IStream_Release(s);
    CoUninitialize();
    return finish();
}
