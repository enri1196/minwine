// level: crt
// link: oleaut32
//
// M11 (D1320), dates and digits where Wine's answers are not Learn's: "Only
// days are fixed, so invalid month values result in an error", days past 31
// too; digits as Learn's VarParseNumFromStr and VarNumFromParseNum describe
// them. Inferred: hours, minutes and seconds out of range are errors as months
// are, and digits of a base become any number type. In run r2 (52106714478)
// Windows faulted in it before it had written a line, most likely for a NULL
// that is no longer here: what is of the run is what m11_b_p15_dates had then,
// and says so.
#include "m11_b_p15_check.h"

static void parts(const char *what, SYSTEMTIME t, HRESULT want, double date) {
    double d = -1, e = -1;
    UDATE u = {t, 0};
    HRESULT hr = VarDateFromUdate(&u, 0, &d);
    int ok = SystemTimeToVariantTime(&t, &e);
    check(what, hr == want && ok == (want == S_OK) && (want != S_OK || (d == date && e == date)));
}

static HRESULT digits(const WCHAR *s, ULONG flags, int room, NUMPARSE *p, BYTE *out) {
    memset(out, 0xEE, 64);
    memset(p, 0, sizeof *p);
    p->cDig = room;
    return VarParseNumFromStr((WCHAR *)s, 0x409, flags, p, out);
}

int main(void) {
    parts("the 29th of February 2001 is the 1st of March", (SYSTEMTIME){2001, 2, 0, 29}, S_OK, 36951);
    parts("day 0 is the last of January", (SYSTEMTIME){2001, 2, 0, 0}, S_OK, 36922);
    parts("milliseconds do not count", (SYSTEMTIME){2001, 2, 0, 1, 0, 0, 0, 999}, S_OK, 36923);
    parts("month 0", (SYSTEMTIME){2001, 0, 0, 1}, E_INVALIDARG, 0);
    parts("month 13", (SYSTEMTIME){2001, 13, 0, 1}, E_INVALIDARG, 0);
    parts("day 32", (SYSTEMTIME){2001, 1, 0, 32}, E_INVALIDARG, 0);
    parts("a negative day", (SYSTEMTIME){2001, 1, 0, 65535}, E_INVALIDARG, 0);
    parts("year 10000", (SYSTEMTIME){10000, 1, 0, 1}, E_INVALIDARG, 0);
    parts("hour 24", (SYSTEMTIME){2001, 1, 0, 1, 24}, E_INVALIDARG, 0);
    parts("minute 60", (SYSTEMTIME){2001, 1, 0, 1, 0, 60}, E_INVALIDARG, 0);
    parts("second 60", (SYSTEMTIME){2001, 1, 0, 1, 0, 0, 60}, E_INVALIDARG, 0);
    double d = 7;
    SYSTEMTIME t = {2001, 1, 0, 1};
    UDATE u = {t, 0};
    USHORT day = 1, time = 2;
    check("no month in an MS-DOS date", !DosDateTimeToVariantTime(0, 0, &d) && d == 7);
    check("nor a year past 2099", !DosDateTimeToVariantTime((120 << 9) | 0x21, 0, &d) && !VariantTimeToDosDateTime(73051, &day, &time) && day == 1 && time == 2);
    check("the last day's seconds are not rounded up (r2)", VarUdateFromDate(2958465.999, 0, &u) == S_OK && u.st.wSecond == 33);
    check("those of another are (r2)", VarUdateFromDate(36526.999, 0, &u) == S_OK && u.st.wSecond == 34);
    check_hr("VarDateFromUdateEx with no locale", VarDateFromUdateEx(&u, 0x3ff, 0, &d), E_INVALIDARG);
    check_hr("not a number has no date", VarUdateFromDate(0.0 / 0.0 * 1.0, 0, &u), E_INVALIDARG);

    NUMPARSE p;
    BYTE dig[64];
    VARIANT v;
    VariantInit(&v);
    check("dwFlags alone allow the syntax", digits(L" -1,234.50", NUMPRS_STD, 30, &p, dig) == S_OK && p.cDig == 5 && !memcmp(dig, "\1\2\3\4\5", 5)
        && p.nPwr10 == -1 && p.cchUsed == 10 && p.dwOutFlags == (NUMPRS_NEG | NUMPRS_LEADING_WHITE | NUMPRS_LEADING_MINUS | NUMPRS_THOUSANDS | NUMPRS_DECIMAL | NUMPRS_CURRENCY));
    check("a separator of thousands is money's (r2)", digits(L"1,234,567", NUMPRS_STD, 30, &p, dig) == S_OK && p.dwOutFlags == (NUMPRS_THOUSANDS | NUMPRS_CURRENCY) && p.cchUsed == 9);
    check("and is not read without it (r2)", digits(L"1,234,567", NUMPRS_DECIMAL | NUMPRS_THOUSANDS, 30, &p, dig) == S_OK && p.cDig == 1 && !p.dwOutFlags && p.cchUsed == 1);
    check("no digit is written past the room", digits(L"123456", NUMPRS_STD, 3, &p, dig) == S_OK && p.cDig == 3 && dig[2] == 3 && dig[3] == 0xEE && p.nPwr10 == 3
        && p.dwOutFlags == NUMPRS_INEXACT && p.cchUsed == 6);
    check("trailing zeros are not digits", digits(L"123456789012345678901234567890123", NUMPRS_STD, 30, &p, dig) == S_OK && p.cDig == 29 && p.nPwr10 == 4 && p.dwOutFlags == NUMPRS_INEXACT);
    check("a d has an exponent", digits(L"1.5d3", NUMPRS_STD, 30, &p, dig) == S_OK && p.cDig == 2 && p.nPwr10 == 2);
    check("an e without digits is none", digits(L"1e", NUMPRS_STD & ~NUMPRS_USE_ALL, 30, &p, dig) == S_OK && p.cchUsed == 1 && !(p.dwOutFlags & NUMPRS_EXPONENT));
    check("no number uses nothing", digits(L"x", NUMPRS_STD, 30, &p, dig) == DISP_E_TYPEMISMATCH && p.cDig == 0 && p.cchUsed == 0);
    check("a missing parenthesis", digits(L"(12", NUMPRS_STD, 30, &p, dig) == DISP_E_TYPEMISMATCH && p.cDig == 2 && dig[1] == 2 && (p.dwOutFlags & NUMPRS_PARENS));
    check("hexadecimal digits past the room", digits(L"&H12345", NUMPRS_STD, 3, &p, dig) == DISP_E_OVERFLOW && p.cDig == 3 && p.nBaseShift == 4 && dig[3] == 0xEE);
    check("an exponent too large", digits(L"1e99999", NUMPRS_STD, 30, &p, dig) == DISP_E_OVERFLOW && p.cchUsed == 1);
    check_hr("no locale", VarParseNumFromStr((WCHAR *)L"1", 0x3ff, NUMPRS_STD, &p, dig), E_INVALIDARG);

    digits(L"&HFF", NUMPRS_STD, 30, &p, dig);
    check("&HFF is a double", VarNumFromParseNum(&p, dig, VTBIT_R8, &v) == S_OK && V_VT(&v) == VT_R8 && V_R8(&v) == 255);
    check_hr("but no VT_I1 (r2)", VarNumFromParseNum(&p, dig, VTBIT_I1, &v), DISP_E_OVERFLOW);
    digits(L"&HFFFFFFFF", NUMPRS_STD, 30, &p, dig);
    check("&HFFFFFFFF is -1 (r2)", VarNumFromParseNum(&p, dig, VTBIT_I2 | VTBIT_I4 | VTBIT_R8, &v) == S_OK && V_VT(&v) == VT_I2 && V_I2(&v) == -1);
    digits(L"0.0050", NUMPRS_STD, 30, &p, dig);
    check("a fraction is money before a double (r2)", VarNumFromParseNum(&p, dig, VTBIT_CY | VTBIT_R8, &v) == S_OK && V_VT(&v) == VT_CY && V_CY(&v).int64 == 50);
    digits(L"99999999999999999999999999999.5", NUMPRS_STD, 30, &p, dig);
    check_hr("30 digits are no DECIMAL", VarNumFromParseNum(&p, dig, VTBIT_DECIMAL, &v), DISP_E_OVERFLOW);
    p.cDig = -1;
    check_hr("fewer digits than none", VarNumFromParseNum(&p, dig, VTBIT_R8, &v), E_INVALIDARG);
    static BYTE many[1000];
    memset(many, 1, sizeof many);
    NUMPARSE q = {1000, 0, 0, 1000, 0, -999};
    check("a thousand digits are a double", VarNumFromParseNum(&q, many, VTBIT_R8, &v) == S_OK && V_R8(&v) > 1.11 && V_R8(&v) < 1.12);
    q.nPwr10 = MAXLONG;
    check_hr("no type has them all", VarNumFromParseNum(&q, many, VTBIT_R8 | VTBIT_DECIMAL | VTBIT_I4, &v), DISP_E_OVERFLOW);
    q.nPwr10 = 0;
    check_hr("no type is allowed", VarNumFromParseNum(&q, many, 0, &v), DISP_E_OVERFLOW);
    return finish();
}
