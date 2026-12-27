// level: crt
// link: oleaut32
//
// M11 (D1320), the conversions of oleaut32 where Wine's answers are not
// Windows' or not exact: self-checking. In run r2 (52106714478) Windows faulted
// in it before it had written a line, most likely for a NULL that is no longer
// here, so the run says nothing about it; what is of its m11_b_p15_convert says
// so. The other sources are native run r5 of
// m9_com_probe (32-bit integers that keep their bits, half to even, hexadecimal
// text as every type), [MS-VBAL] 5.5.1.2 (exact values, the nearest double,
// the text of numbers) and Learn's date pictures. Inferred: the 15 and 7
// digits a floating-point number leaves in a DECIMAL (from .NET's Decimal,
// which is built on these functions).
#include "m11_b_p15_check.h"

#define US 0x409
#define PLAIN LOCALE_NOUSEROVERRIDE

static CY cy(LONG64 v) { CY c; c.int64 = v; return c; }
static DECIMAL dec(int neg, int scale, ULONG hi, ULONG64 lo) {
    DECIMAL d;
    memset(&d, 0, sizeof d);
    d.scale = scale, d.sign = neg ? DECIMAL_NEG : 0, d.Hi32 = hi, d.Lo64 = lo;
    return d;
}

#define SAME(call, out, want) do { memset(&out, 0xcc, sizeof out); HRESULT hr = call; \
    check(#call, hr == S_OK && out == want); } while (0)

static void integers(void) {
    ULONG u; LONG l; CY c; LONG64 q;
    SAME(VarUI4FromI4(-1, &u), u, 0xffffffff);
    SAME(VarUI4FromI4(LONG_MIN, &u), u, 0x80000000);
    SAME(VarI4FromUI4(0xffffffff, &l), l, -1);
    SAME(VarCyFromI8(922337203685477, &c), c.int64, 9223372036854770000);
    SAME(VarCyFromI8(-922337203685477, &c), c.int64, -9223372036854770000);
    SAME(VarCyFromR8(0.00005, &c), c.int64, 0);
    SAME(VarCyFromR8(0.00025, &c), c.int64, 2);
    SAME(VarI8FromCy(cy(-1), &q), q, 0);
    SAME(VarI8FromCy(cy(-5000), &q), q, 0);
    SAME(VarI8FromCy(cy(-5001), &q), q, -1);
    ULONG64 w;
    DECIMAL minus = dec(1, 0, 0, 1);
    // The sign is not looked at without a scale (r2, m11_b_p15_convert).
    SAME(VarUI8FromDec(&minus, &w), w, 1);
    DECIMAL d = dec(1, 0, 0, 1ull << 63);
    SAME(VarI8FromDec(&d, &q), q, LLONG_MIN);
}

static int is_dec(HRESULT hr, DECIMAL d, int neg, int scale, ULONG hi, ULONG64 lo) {
    return hr == S_OK && d.scale == scale && d.sign == (neg ? DECIMAL_NEG : 0) && d.Hi32 == hi && d.Lo64 == lo;
}

static void decimals(void) {
    DECIMAL d;
    DATE t;
    LONG l;
#define DEC(call, neg, scale, hi, lo) do { memset(&d, 0, sizeof d); HRESULT hr = call; \
    check(#call, is_dec(hr, d, neg, scale, hi, lo)); } while (0)
    DEC(VarDecFromR8(1.23456789012345678, &d), 0, 14, 0, 123456789012346);
    DEC(VarDecFromR8(123456789012345678.0, &d), 0, 0, 0, 123456789012346000);
    DEC(VarDecFromR4(16777216.0f, &d), 0, 0, 0, 16777220);
    DEC(VarDecFromR4(0.1f, &d), 0, 1, 0, 1);
    DEC(VarDecFromStr((LPOLESTR)L"1.23456789012345678901234567890123", US, PLAIN, &d), 0, 28, 0x27e41b32, 0x46bec9b16e398115);
    DEC(VarDecFromStr((LPOLESTR)L"79228162514264337593543950335", US, PLAIN, &d), 0, 0, 0xffffffff, ULLONG_MAX);
    DEC(VarDecFromStr((LPOLESTR)L"-0.0000000000000000000000000001", US, PLAIN, &d), 1, 28, 0, 1);
    check_hr("79228162514264337593543950336 as a DECIMAL",
        VarDecFromStr((LPOLESTR)L"79228162514264337593543950336", US, PLAIN, &d), DISP_E_OVERFLOW);
    d = dec(0, 0, 1, 0);
    check_hr("a DATE of 2^64", VarDateFromDec(&d, &t), DISP_E_OVERFLOW);
    check_hr("a DATE of the largest currency", VarDateFromCy(cy(LLONG_MAX), &t), DISP_E_OVERFLOW);
    check_hr("a DATE of 1e10", VarDateFromR4(1e10f, &t), DISP_E_OVERFLOW);
    d = dec(0, 29, 0, 5);
    check_hr("a DECIMAL of 29 places", VarI4FromDec(&d, &l), E_INVALIDARG);
    d = dec(0, 0, 0, 5), d.sign = 1;
    check_hr("a DECIMAL of an unknown sign", VarI4FromDec(&d, &l), E_INVALIDARG);
}

static void parsed(const WCHAR *s, double want) {
    double x = 0;
    char what[100];
    HRESULT hr = VarR8FromStr((LPOLESTR)s, US, PLAIN, &x);
    snprintf(what, sizeof what, "%ls as a double", s);
    check(what, hr == S_OK && x == want);
}

static void strings(void) {
    CY c; VARIANT_BOOL b; LONG l;
    // Digits of a base are the bits of 16, 32 or 64 (r2, m11_b_p15_convert and
    // m11_b_p15_dates).
    CHAR small; SHORT shorter;
    check_hr("&hFF is no VT_I1", VarI1FromStr((LPOLESTR)L"&hFF", US, PLAIN, &small), DISP_E_OVERFLOW);
    SAME(VarI1FromStr((LPOLESTR)L"&HFFFF", US, PLAIN, &small), small, -1);
    SAME(VarI2FromStr((LPOLESTR)L"&HFFFF", US, PLAIN, &shorter), shorter, -1);
    SAME(VarI2FromStr((LPOLESTR)L"&HFFFFFFFF", US, PLAIN, &shorter), shorter, -1);
    SAME(VarI4FromStr((LPOLESTR)L"&HFFFF", US, PLAIN, &l), l, 0xFFFF);
    parsed(L"9223372036854775807", 9223372036854775807.0);
    parsed(L"922337203685477.5807", 922337203685477.5807);
    parsed(L"79228162514264337593543950335", 79228162514264337593543950335.0);
    parsed(L"0.0000000000000000000000000001", 1e-28);
    parsed(L"1.23456789012345678901234567890123", 1.23456789012345678901234567890123);
    parsed(L"1e39", 1e39);
    parsed(L"1e308", 1e308);
    parsed(L"&HFFFFFFFF", 4294967295.0);
    SAME(VarCyFromStr((LPOLESTR)L"&H10", US, PLAIN, &c), c.int64, 160000);
    SAME(VarCyFromStr((LPOLESTR)L"922337203685477.5807", US, PLAIN, &c), c.int64, LLONG_MAX);
    SAME(VarCyFromStr((LPOLESTR)L"-922337203685477.5808", US, PLAIN, &c), c.int64, LLONG_MIN);
    SAME(VarCyFromStr((LPOLESTR)L"0.00005", US, PLAIN, &c), c.int64, 0);
    SAME(VarCyFromStr((LPOLESTR)L"0.00015", US, PLAIN, &c), c.int64, 2);
    SAME(VarBoolFromStr((LPOLESTR)L" True ", US, PLAIN, &b), b, VARIANT_TRUE);
    check_hr("#true# is no Boolean", VarBoolFromStr((LPOLESTR)L"#true#", US, PLAIN, &b), DISP_E_TYPEMISMATCH);
    DATE t = 0;
    check_hr("no weekday in a date (r2)", VarDateFromStr((LPOLESTR)L"Sunday, January 2, 2000", US, PLAIN, &t), DISP_E_TYPEMISMATCH);
    check("an hour past 12 needs no half of the day", VarDateFromStr((LPOLESTR)L"18:00 AM", US, PLAIN, &t) == S_OK && t == 0.75);
    check_hr("points in no English date", VarDateFromStr((LPOLESTR)L"25.6.2011", US, PLAIN, &t), DISP_E_TYPEMISMATCH);
    // The two types of the machine's integers are 32-bit numbers.
    VARIANT from, to;
    V_VT(&from) = VT_BSTR, V_BSTR(&from) = SysAllocString(L"-5");
    VariantInit(&to);
    check_hr("a text as VT_INT", VariantChangeTypeEx(&to, &from, US, 0, VT_INT), S_OK);
    check("is the number", V_VT(&to) == VT_INT && V_INT(&to) == -5);
    SysReAllocString(&V_BSTR(&from), L"4294967295");
    check_hr("a text as VT_UINT", VariantChangeTypeEx(&to, &from, US, 0, VT_UINT), S_OK);
    check("is the number", V_VT(&to) == VT_UINT && V_UINT(&to) == 0xffffffff);
    check_hr("too much for VT_INT", VariantChangeTypeEx(&to, &from, US, 0, VT_INT), DISP_E_OVERFLOW);
    VariantClear(&from);
    check_hr("an unknown locale", VarI4FromStr((LPOLESTR)L"1", 0x9999, PLAIN, &l), E_INVALIDARG);
}

static void text(const char *what, HRESULT hr, BSTR s, const WCHAR *want) {
    check(what, hr == S_OK && s && !wcscmp(s, want));
    SysFreeString(s);
}

static void texts(void) {
    BSTR s = NULL;
    volatile double big = 1e300;
    HRESULT hr = VarBstrFromR8(big * big, US, PLAIN, &s);
    text("infinity", hr, s, L"1.#INF");
    hr = VarBstrFromR8(100000000000000.5, US, PLAIN, &s);
    text("half to even in the 15th digit", hr, s, L"100000000000000");
    hr = VarBstrFromDate(-657434, US, PLAIN, &s);
    text("the first day", hr, s, L"1/1/0100");
    hr = VarBstrFromDate(36526.75, US, PLAIN | VAR_FOURDIGITYEARS, &s);
    text("four digits of the year", hr, s, L"1/1/2000 6:00:00 PM");
    hr = VarBstrFromCy(cy(12345678), US, PLAIN | LOCALE_USE_NLS, &s);
    text("money by the locale", hr, s, L"$1,234.57");
}

int main(void) {
    integers();
    decimals();
    strings();
    texts();
    return finish();
}
