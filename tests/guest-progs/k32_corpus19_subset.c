// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 19 (D178): LCMapStringW/Ex's retained subset, an implementation
// contract and not Windows-equivalence evidence: only LCMAP_LOWERCASE and
// LCMAP_UPPERCASE (with LCMAP_LINGUISTIC_CASING). Other documented mappings
// (sort keys, title case, widths) fail with ERROR_CALL_NOT_IMPLEMENTED.
// The case of every unit, of any locale's text, with anything in lpReserved,
// and the refused sortHandle are Windows' answers (run B34, D1448). Prints
// "FAIL <check>" per failed check and exits with the count.

#include "k32.h"

static int failures;
static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static int fails_with(int r, DWORD e) { return r == 0 && GetLastError() == e; }

void entry(void) {
    WCHAR dst[8] = {0x1111, 0x1111};
    SetLastError(0);
    expect("sort key", fails_with(LCMapStringW(LOCALE_USER_DEFAULT, LCMAP_SORTKEY, L"a", -1, dst, 8), 120));
    expect("title case", fails_with(LCMapStringW(LOCALE_USER_DEFAULT, LCMAP_TITLECASE, L"a", -1, dst, 8), 120));
    expect("full width", fails_with(LCMapStringW(LOCALE_USER_DEFAULT, LCMAP_FULLWIDTH, L"a", -1, dst, 8), 120));
    static const WCHAR outside[] = {'a', 0x500, 0};
    expect("nothing written", dst[0] == 0x1111 && dst[1] == 0x1111);
    expect("U+0500", LCMapStringW(LOCALE_USER_DEFAULT, LCMAP_UPPERCASE, outside, -1, dst, 8) == 3 && dst[0] == 'A' && dst[1] == 0x500);
    expect("other LCID", LCMapStringW(0x407, LCMAP_UPPERCASE, L"a", -1, dst, 8) == 2);
    expect("other name", LCMapStringEx(L"xx-YY", LCMAP_UPPERCASE, L"a", -1, dst, 8, NULL, NULL, 0) == 2);
    expect("reserved", LCMapStringEx(NULL, LCMAP_UPPERCASE, L"a", -1, dst, 8, NULL, (void *)1, 0) == 2);
    expect("sort handle", fails_with(LCMapStringEx(NULL, LCMAP_UPPERCASE, L"a", -1, dst, 8, NULL, NULL, 1), 87));
    expect("Greek", LCMapStringW(0x409, LCMAP_UPPERCASE, L"\x3c9", 1, dst, 8) == 1 && dst[0] == 0x3a9);
    expect("Cyrillic", LCMapStringW(0x409, LCMAP_LOWERCASE, L"\x416", 1, dst, 8) == 1 && dst[0] == 0x436);
    ExitProcess(failures);
}
