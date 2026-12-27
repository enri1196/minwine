// level: crt
// link: oleaut32
//
// M11 (D1320), VarFormat and its kin, checked against Learn and not a golden:
// the examples and rules of the pages of Visual Basic's Format function (string
// formats, sections, scaling, medium dates, weeks and days of the week), and
// the errors of VarTokenizeFormatString. Wine gives other answers to these.
//
// Inferred, for Learn is silent: the first day of the week counts from 1 for
// Sunday, as Visual Basic's constants do (the Automation pages say Monday);
// a sign stands before the whole section. Characters beyond the placeholders
// stand after the whole format, a % before the digits is only a character, and
// tokens need more room than the size that is told (native run r2,
// 52106714478). Windows has Hijri dates there too, and minwine E_INVALIDARG.
#include "m11_b_p15_check.h"

static VARIANT real(double d) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_R8, V_R8(&v) = d; return v; }
static VARIANT date(double d) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_DATE, V_DATE(&v) = d; return v; }
static VARIANT none(VARTYPE t) { VARIANT v; VariantInit(&v); V_VT(&v) = t; return v; }
static VARIANT text(const WCHAR *s) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_BSTR, V_BSTR(&v) = SysAllocString(s); return v; }

static void is(VARIANT v, const WCHAR *format, int day, int week, const WCHAR *want) {
    BSTR s = NULL;
    char what[128];
    HRESULT hr = VarFormat(&v, (WCHAR *)format, day, week, 0, &s);
    snprintf(what, sizeof what, "%ls gives %ls", format, want);
    check(what, hr == S_OK && !wcscmp(s ? s : L"", want));
    if (hr != S_OK || wcscmp(s ? s : L"", want)) printf("    %#lx [%ls]\n", (unsigned long)hr, s ? s : L"");
    SysFreeString(s);
    VariantClear(&v);
}

// The days since 30 December 1899.
static VARIANT day(int y, int m, int d) {
    SYSTEMTIME t = {.wYear = y, .wMonth = m, .wDay = d};
    double x = 0;
    SystemTimeToVariantTime(&t, &x);
    return date(x);
}

int main(void) {
    double when = 34025 + (17 * 3600 + 4 * 60 + 23) / 86400.0 - 29;
    // The examples of the page.
    is(date(when), L"h:m:s", 0, 0, L"17:4:23");
    is(date(when), L"hh:mm:ss am/pm", 0, 0, L"05:04:23 pm");
    is(date(when), L"hh:mm:ss AM/PM", 0, 0, L"05:04:23 PM");
    is(date(when), L"dddd, mmm d yyyy", 0, 0, L"Wednesday, Jan 27 1993");
    is(real(5459.4), L"##,##0.00", 0, 0, L"5,459.40");
    is(real(334.9), L"###0.00", 0, 0, L"334.90");
    is(real(5), L"0.00%", 0, 0, L"500.00%");
    is(text(L"HELLO"), L"<", 0, 0, L"hello");
    is(text(L"This is it"), L">", 0, 0, L"THIS IS IT");
    // Sections of numbers.
    is(real(0), L"$#,##0;;\\Z\\e\\r\\o", 0, 0, L"Zero");
    is(real(1234), L"$#,##0;;\\Z\\e\\r\\o", 0, 0, L"$1,234");
    is(real(-1234), L"$#,##0;;\\Z\\e\\r\\o", 0, 0, L"-$1,234");
    is(real(-1234), L"$#,##0;($#,##0)", 0, 0, L"($1,234)");
    is(none(VT_NULL), L"0;0;0;\"none\"", 0, 0, L"none");
    // "displays 100 million as 100".
    is(real(100000000), L"##0,,", 0, 0, L"100");
    is(real(1500), L"#,##0,.0", 0, 0, L"1.5");
    // A date formatted by a number's symbols is its serial number.
    is(date(36526.5), L"0.00", 0, 0, L"36526.50");
    is(real(0.05), L"%0", 0, 0, L"%0");
    // A negative number that is 0 as it is shown has no sign, and the first
    // section (native run 52106714478, m11_b_p15_format, as the rest of this
    // block).
    static const WCHAR *const zero[][2] = {{L"0", L"0"}, {L"#", L""}, {L"0.00", L"0.00"}, {L"#.##", L"."}, {L"#,##0", L"0"}, {L"0%", L"0%"}, {L"#%", L"%"},
        {L"$#,##0;($#,##0)", L"$0"}, {L"0;-0;", L"0"}, {L"0;;;", L"0"}, {L"000-00-0000", L"000-00-0000"}, {L"Fixed", L"0.00"}, {L"Standard", L"0.00"},
        {L"000.000", L"-000.004"}, {L"0.00%", L"-0.40%"}};
    for (int i = 0; i < (int)(sizeof zero / sizeof *zero); i++) is(real(-0.004), zero[i][0], 0, 0, zero[i][1]);
    is(real(-0.004), L"\\x", 0, 0, L"-x");
    is(real(-12), L"\\x", 0, 0, L"-x");
    is(real(12), L"\\x", 0, 0, L"x");
    // No text gives none.
    static const WCHAR *const strings[] = {L"@", L"@@@@@@", L"&&&&&&", L">@@@@@@", L"<@", L"\\x@"};
    for (int i = 0; i < 6; i++) {
        is(text(L""), strings[i], 0, 0, L"");
        is(none(VT_EMPTY), strings[i], 0, 0, L"");
    }
    // Dates.
    is(date(when), L"Medium Date", 0, 0, L"27-Jan-93");
    is(date(when), L"ttttt", 0, 0, L"5:04:23 PM");
    is(day(1993, 1, 27), L"ttttt", 0, 0, L"12:00:00 AM");
    is(day(1993, 1, 27), L"Long Time", 0, 0, L"12:00:00 AM");
    // Sunday is 1, unless another day is the first.
    is(day(2000, 1, 2), L"w", 1, 0, L"1");
    is(day(2000, 1, 1), L"w", 1, 0, L"7");
    is(day(2000, 1, 3), L"w", 2, 0, L"1");
    is(day(2000, 1, 2), L"w", 2, 0, L"7");
    // 1 January 2000 was a Saturday, 1 January 2004 a Thursday.
    is(day(2000, 1, 1), L"ww", 1, 1, L"1");
    is(day(2000, 1, 2), L"ww", 1, 1, L"2");
    is(day(2000, 12, 31), L"ww", 1, 1, L"54");
    is(day(2000, 1, 1), L"ww", 2, 2, L"52");
    is(day(2000, 1, 3), L"ww", 2, 2, L"1");
    is(day(2004, 1, 1), L"ww", 2, 2, L"1");
    is(day(2004, 12, 31), L"ww", 2, 2, L"53");
    is(day(2004, 1, 4), L"ww", 2, 3, L"52");
    is(day(2004, 1, 5), L"ww", 2, 3, L"1");
    // Strings: from the right, or with ! from the left; a second section for
    // NULL and "".
    is(text(L"AbC"), L"@@@@@", 0, 0, L"  AbC");
    is(text(L"AbC"), L"!@@@@@", 0, 0, L"AbC  ");
    is(text(L"AbC"), L"&&&&&", 0, 0, L"AbC");
    is(text(L"5551234"), L"@@@-@@@@", 0, 0, L"555-1234");
    is(text(L"2065551234"), L"(@@@) @@@-@@@@", 0, 0, L"(206) 555-1234");
    is(text(L"abc"), L"@@-@@", 0, 0, L" a-bc");
    is(text(L"abc"), L"!@@-@@", 0, 0, L"ab-c ");
    is(text(L"abcdef"), L"@@-@@", 0, 0, L"ab-cdef");
    is(text(L"abc"), L"@\\x", 0, 0, L"axbc");
    is(text(L""), L"@;none", 0, 0, L"none");
    is(none(VT_NULL), L"@;none", 0, 0, L"none");
    is(text(L"abc"), L"@;none", 0, 0, L"abc");

    VARIANT v = real(1e20), tiny = real(-0.004), jan = day(1993, 1, 27);
    BSTR s = NULL;
    check("1E+20 has all its digits", VarFormatNumber(&v, 0, -2, -2, 0, 0, &s) == S_OK && !wcscmp(s, L"100000000000000000000"));
    SysFreeString(s), s = NULL;
    check("a negative percentage in parentheses", VarFormatPercent(&tiny, 1, -1, -1, -1, 0, &s) == S_OK && !wcscmp(s, L"(0.4%)"));
    SysFreeString(s), s = NULL;
    check("midnight is a time", VarFormatDateTime(&jan, 3, 0, &s) == S_OK && !wcscmp(s, L"12:00:00 AM"));
    SysFreeString(s), s = NULL;
    VARIANT null = none(VT_NULL);
    check("NULL's number is no text (r2)", VarFormatNumber(&null, -1, -2, -2, -2, 0, &s) == S_OK && !SysStringLen(s));
    SysFreeString(s), s = NULL;
    check("nor its currency (r2)", VarFormatCurrency(&null, -1, -2, -2, -2, 0, &s) == S_OK && !SysStringLen(s));
    SysFreeString(s), s = NULL;
    check("nor its percentage (r2)", VarFormatPercent(&null, -1, -2, -2, -2, 0, &s) == S_OK && !SysStringLen(s));
    SysFreeString(s), s = NULL;
    check_hr("no result pointer", VarFormatNumber(&v, 0, 0, 0, 0, 0, NULL), E_INVALIDARG);
    check_hr("a choice that there is not", VarFormatNumber(&v, 0, 1, 0, 0, 0, &s), E_INVALIDARG);

    BYTE tokens[256];
    int size = 0;
    check_hr("tokens", VarTokenizeFormatString(L"#,##0.0;(0)", tokens, sizeof tokens, 0, 0, 0x409, &size), S_OK);
    check("their size", size > 0 && size <= (int)sizeof tokens);
    check_hr("a buffer of just that size", VarTokenizeFormatString(L"#,##0.0;(0)", tokens, size, 0, 0, 0x409, NULL), DISP_E_BUFFERTOOSMALL);
    check_hr("a smaller one", VarTokenizeFormatString(L"#,##0.0;(0)", tokens, size - 1, 0, 0, 0x409, NULL), DISP_E_BUFFERTOOSMALL);
    check_hr("no buffer", VarTokenizeFormatString(L"0", NULL, 10, 0, 0, 0x409, NULL), E_INVALIDARG);
    check_hr("an unknown first day", VarTokenizeFormatString(L"0", tokens, sizeof tokens, 8, 0, 0x409, NULL), E_INVALIDARG);
    check_hr("an unknown first week", VarTokenizeFormatString(L"0", tokens, sizeof tokens, 0, 4, 0x409, NULL), E_INVALIDARG);
    check_hr("no tokens", VarFormatFromTokens(&v, L"0", NULL, 0, &s, 0x409), S_OK);
    SysFreeString(s);
    return finish();
}
