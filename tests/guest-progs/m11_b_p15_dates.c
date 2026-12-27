// level: crt
// link: oleaut32
//
// M11 (D1320), dates in and out of their parts (UDATE, SYSTEMTIME and MS-DOS)
// and numbers in and out of their digits (VarParseNumFromStr and
// VarNumFromParseNum). m11_b_p15_dates_own has the values where Wine's answers
// are not Windows' (native run r2); a "." stands for one here.
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>

static const char *name(HRESULT hr) {
    static char other[16];
    switch (hr) {
    case S_OK: return "ok";
    case DISP_E_OVERFLOW: return "overflow";
    case DISP_E_TYPEMISMATCH: return "mismatch";
    case E_INVALIDARG: return "invalidarg";
    }
    snprintf(other, sizeof other, "%#lx", (unsigned long)hr);
    return other;
}

static void time_line(const SYSTEMTIME *t) {
    printf(" %u-%u-%u/%u %u:%u:%u.%u", t->wYear, t->wMonth, t->wDay, t->wDayOfWeek, t->wHour, t->wMinute, t->wSecond, t->wMilliseconds);
}

static void dates(void) {
    static const double d[] = {0, 1, 2, 2.5, -1.25, 59, 60, 61, 0.75, 36526, 36526.999, 36584, 36585.123456, 2958465, 2958466, -657434,
        -657434.5, -657435, 45000.0000057, 1e10, -0.5, 73050.9999, 73051.5, 29221};
    for (unsigned i = 0; i < sizeof d / sizeof *d; i++) {
        UDATE u = {{0}};
        SYSTEMTIME t = {0};
        USHORT day = 0, time = 0;
        HRESULT hr = VarUdateFromDate(d[i], 0, &u);
        printf("date %.10g: %s", d[i], name(hr));
        if (hr == S_OK) time_line(&u.st), printf(" day %u", u.wDayOfYear);
        int ok = VariantTimeToSystemTime(d[i], &t);
        printf(" | %d", ok);
        if (ok) time_line(&t);
        ok = VariantTimeToDosDateTime(d[i], &day, &time);
        printf(" | %d", ok);
        if (ok) {
            double back = -1;
            printf(" %04x %04x", day, time);
            printf(" %d", DosDateTimeToVariantTime(day, time, &back));
            printf(" %.10g", back);
        }
        printf("\n");
    }
    static const SYSTEMTIME t[] = {{2001, 2, 0, 29}, {2001, 2, 0, 0}, {2001, 4, 0, 31}, {2000, 2, 0, 29, 23, 59, 59, 999},
        {1899, 12, 0, 30, 6}, {1899, 12, 0, 29, 6}, {1601, 1, 0, 1, 12, 30, 15}, {9999, 12, 0, 31, 23, 59, 59}, {100, 1, 0, 1}, {25, 6, 0, 15}, {75, 6, 0, 15}, {2001, 1, 6, 1}};
    for (unsigned i = 0; i < sizeof t / sizeof *t; i++) {
        double d = -1;
        UDATE u = {t[i], 7};
        printf("parts");
        time_line(&t[i]);
        SYSTEMTIME s = t[i];
        int ok = SystemTimeToVariantTime(&s, &d);
        printf(": %d", ok);
        if (ok) printf(" %.10g", d);
        for (int flags = 0; flags < 3; flags++) {
            HRESULT hr = VarDateFromUdate(&u, flags, &d);
            printf(" %s", name(hr));
            if (hr == S_OK) printf(" %.10g", d);
            HRESULT ex = VarDateFromUdateEx(&u, 0x409, flags, &d);
            if (ex != hr) printf(" but %s", name(ex));
        }
        printf("\n");
    }
    static const USHORT dos[][2] = {{0x0021, 0}, {0x2C5D, 0x6000}, {0x2C40, 0xBF7D}, {0x2DA1, 0}, {0x2C21, 0xC000}, {0x2C21, 0x07A0}, {0x2C21, 0x001E}, {0xEF9F, 0xBF7D}};
    for (unsigned i = 0; i < sizeof dos / sizeof *dos; i++) {
        double d = -1;
        int ok = DosDateTimeToVariantTime(dos[i][0], dos[i][1], &d);
        printf("dos %04x %04x: %d", dos[i][0], dos[i][1], ok);
        if (ok) printf(" %.10g", d);
        printf("\n");
    }
}

static void numbers(void) {
    static const WCHAR *const texts[] = {L"0", L"000", L"12", L"  12  ", L"-12", L"12-", L"+12", L"12+", L"(12)", L"(12", L"$12", L"$1,234.50", L"-$12.5", L"0.0050", L"100000",
        L"1e5", L"1E-3", L"12e+2", L"&HFF", L"&hff", L"&O17", L"", L"abc", L"12abc", L"1 2", L".5", L"5.", L"1.2.3",
        L"99999999999999999999999999999"};
    static const ULONG modes[] = {NUMPRS_STD, 0, NUMPRS_STD & ~NUMPRS_USE_ALL, NUMPRS_DECIMAL | NUMPRS_THOUSANDS, NUMPRS_HEX_OCT | NUMPRS_LEADING_WHITE};
    for (unsigned i = 0; i < sizeof texts / sizeof *texts; i++)
        for (unsigned m = 0; m < sizeof modes / sizeof *modes; m++) {
            NUMPARSE p = {30, modes[m], 0, 0, 0, 0};
            BYTE digits[40] = {0};
            HRESULT hr = VarParseNumFromStr((WCHAR *)texts[i], 0x409, modes[m], &p, digits);
            // How far a text that is no number was read is not said.
            if (hr != S_OK) { printf("parse [%ls] %lx: %s\n", texts[i], (unsigned long)modes[m], name(hr)); continue; }
            printf("parse [%ls] %lx: %s %d/%lx/%d/%d/%d ", texts[i], (unsigned long)modes[m], name(hr), p.cDig, (unsigned long)p.dwOutFlags, p.cchUsed, p.nBaseShift, p.nPwr10);
            {
                for (int k = 0; k < p.cDig; k++) printf("%x", digits[k]);
                static const struct { const char *name; ULONG bits; } to[] = {{"I1", VTBIT_I1}, {"UI1", VTBIT_UI1}, {"I2", VTBIT_I2}, {"UI2", VTBIT_UI2}, {"I4", VTBIT_I4}, {"UI4", VTBIT_UI4},
                    {"I8", VTBIT_I8}, {"UI8", VTBIT_UI8}, {"R4", VTBIT_R4}, {"R8", VTBIT_R8}, {"CY", VTBIT_CY}, {"DEC", VTBIT_DECIMAL}, {"I2|I4|R8", VTBIT_I2 | VTBIT_I4 | VTBIT_R8},
                    {"I4|DEC", VTBIT_I4 | VTBIT_DECIMAL}, {"CY|R8", VTBIT_CY | VTBIT_R8}};
                if (m == 0)
                    for (unsigned k = 0; k < sizeof to / sizeof *to; k++) {
                        VARIANT v;
                        if ((p.nBaseShift && (k == 0 || (k >= 8 && k < 12) || k == 14)) || (k == 14 && p.nPwr10 < 0)) { printf(" ."); continue; }
                        VariantInit(&v);
                        HRESULT r = VarNumFromParseNum(&p, digits, to[k].bits, &v);
                        printf(" %s", to[k].name);
                        if (r != S_OK) { printf(" %s", name(r)); continue; }
                        if (k >= 12) printf("->%u", V_VT(&v));
                        VARIANT s;
                        VariantInit(&s);
                        if (V_VT(&v) == VT_R4 || V_VT(&v) == VT_R8) printf(" %.6g", V_VT(&v) == VT_R4 ? V_R4(&v) : V_R8(&v));
                        else if (VariantChangeTypeEx(&s, &v, 0x409, 0, VT_BSTR) == S_OK) printf(" %ls", V_BSTR(&s));
                        VariantClear(&s);
                    }
            }
            printf("\n");
        }
}

int main(void) {
    dates();
    numbers();
    return 0;
}
