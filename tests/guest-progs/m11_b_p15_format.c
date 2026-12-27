// level: crt
// link: oleaut32
//
// M11 (D1320), VarFormat and its kin: the symbols and the named formats of
// Visual Basic's Format function over numbers, dates, strings, EMPTY and NULL,
// VarFormatNumber, VarFormatCurrency, VarFormatPercent, VarFormatDateTime, and
// the names of months and days.
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>

static void show(HRESULT hr, BSTR s) {
    if (hr == S_OK) printf(" [%ls]", s ? s : L"");
    else if (hr == E_INVALIDARG) printf(" invalidarg");
    else if (hr == DISP_E_TYPEMISMATCH) printf(" mismatch");
    else printf(" %#lx", (unsigned long)hr);
    SysFreeString(s);
}

static VARIANT real(double d) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_R8, V_R8(&v) = d; return v; }
static VARIANT integer(LONG n) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_I4, V_I4(&v) = n; return v; }
static VARIANT date(double d) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_DATE, V_DATE(&v) = d; return v; }
static VARIANT text(const WCHAR *s) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_BSTR, V_BSTR(&v) = SysAllocString(s); return v; }
static VARIANT none(VARTYPE t) { VARIANT v; VariantInit(&v); V_VT(&v) = t; return v; }
static VARIANT money(LONGLONG n) { VARIANT v; VariantInit(&v); V_VT(&v) = VT_CY, V_CY(&v).int64 = n; return v; }

static void grid(const char *what, const WCHAR *const *formats, int count, VARIANT *values, int n) {
    for (int f = 0; f < count; f++) {
        printf("%s [%ls]:", what, formats[f]);
        for (int i = 0; i < n; i++) {
            BSTR s = NULL;
            HRESULT hr = VarFormat(&values[i], (WCHAR *)formats[f], 0, 0, 0, &s);
            show(hr, s);
        }
        printf("\n");
    }
}

#define COUNT(a) ((int)(sizeof(a) / sizeof *(a)))

int main(void) {
    static const WCHAR *const numbers[] = {L"", L"0", L"#", L"0.00", L"#.##", L"0.0#", L"##,##0.00", L"###0.00", L"#,##0", L"0,000", L"0000", L"000.000", L"0.00%", L"0%",
        L"0.00E+00", L"0.00e-0", L"$#,##0;($#,##0)", L"0;-0;", L"000-00-0000", L"0 0", L"0.", L"#%", L"0\\0", L"General Number", L"Fixed", L"Standard", L"Percent", L"Scientific",
        L"Yes/No", L"True/False", L"On/Off", L"FIXED", L"0;;;"};
    VARIANT v[] = {integer(0), integer(5), integer(-12), real(1234.567), real(-1234.567), real(0.05), real(-7.25), real(2.5), real(99999.995), real(1234567890.0), real(1e20), money(123456), text(L"5459.4"), none(VT_NULL)};
    grid("number", numbers, COUNT(numbers), v, COUNT(v));

    static const WCHAR *const dates[] = {L"d/m/yy", L"dd/mm/yyyy", L"ddd dddd", L"mmm mmmm", L"dddd, mmm d yyyy", L"ddddd", L"dddddd", L"c", L"h:m:s", L"hh:mm:ss", L"h A/P", L"h a/p",
        L"hh ampm", L"q", L"y", L"yy-mm-dd", L"mm:ss", L"h \"o'clock\"", L"\\d d", L"yyyymmddhhnnss", L"General Date", L"Long Date", L"Short Date", L"Medium Time", L"Short Time", L"m", L"n", L"s", L"h", L"nn", L"d.m.yyyy"};
    VARIANT d[] = {date(0), date(34025.7113773148), date(34025), date(0.25), date(-1.5), date(36525.999988), date(2), real(36526.5), integer(40000), none(VT_EMPTY), none(VT_NULL), text(L"1/27/1993 5:04:23 PM")};
    grid("date", dates, COUNT(dates), d, COUNT(d));

    static const WCHAR *const strings[] = {L"<", L">", L"@", L"@@@@@@", L"&&&&&&", L">@@@@@@", L"<@", L"\\x@"};
    VARIANT s[] = {text(L"hello"), text(L"abcdef"), text(L"a"), integer(123), real(-1.5), date(34025)};
    grid("string", strings, COUNT(strings), s, COUNT(s));

    // Where the oracle differs from Windows, format_own has the value: a
    // negative one that rounds to 0, no text, NULL's amount, `\x` alone.
    v[6] = real(-1.25), v[9] = real(123456789.0), v[10] = real(1e12);
    static const int choices[][4] = {{-1, -2, -2, -2}, {0, -2, -2, -2}, {3, -1, -1, -1}, {2, 0, 0, -1}, {1, 0, -1, -1}, {4, -1, 0, -1}};
    for (int i = 0; i < COUNT(v) - 1; i++)
        for (int k = 0; k < COUNT(choices); k++) {
            const int *c = choices[k];
            BSTR a = NULL, b = NULL, p = NULL;
            printf("amount %d %d:", i, k);
            HRESULT hr = VarFormatNumber(&v[i], c[0], c[1], c[2], c[3], 0, &a);
            show(hr, a);
            hr = VarFormatCurrency(&v[i], c[0], c[1], c[2], c[3], 0, &b);
            show(hr, b);
            hr = VarFormatPercent(&v[i], c[0], c[1], c[2], c[3], 0, &p);
            show(hr, p);
            printf("\n");
        }
    for (int i = 0; i < COUNT(d); i++) {
        printf("named %d:", i);
        for (int k = -1; k < 6; k++) {
            BSTR a = NULL;
            if (k == 3 && (i == 2 || i == 6 || i == 8)) continue; // whole days, see format_own
            HRESULT hr = VarFormatDateTime(&d[i], k, 0, &a);
            show(hr, a);
        }
        printf("\n");
    }
    for (int i = 0; i < 14; i++) {
        BSTR a = NULL, b = NULL;
        printf("month %d:", i);
        HRESULT hr = VarMonthName(i, 0, 0, &a);
        show(hr, a);
        hr = VarMonthName(i, 1, 0, &b);
        show(hr, b);
        printf("\n");
    }
    for (int i = 0; i < 9; i++) {
        printf("day %d:", i);
        for (int first = 0; first < 9; first++) {
            BSTR a = NULL;
            HRESULT hr = VarWeekdayName(i, first & 1, first, 0, &a);
            show(hr, a);
        }
        printf("\n");
    }
    BYTE tokens[512];
    int actual = 0;
    BSTR out = NULL;
    HRESULT hr = VarTokenizeFormatString(L"#,##0.0;(0)", tokens, sizeof tokens, 0, 0, 0x409, &actual);
    printf("tokens %#lx %d\n", (unsigned long)hr, actual > 0);
    for (int i = 0; i < COUNT(v); i++) {
        out = NULL;
        hr = VarFormatFromTokens(&v[i], L"#,##0.0;(0)", tokens, 0, &out, 0x409);
        show(hr, out);
    }
    printf("\n");
    return 0;
}
