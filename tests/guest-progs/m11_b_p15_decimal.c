// level: crt
// link: oleaut32
//
// M11 (D1320), the arithmetic of DECIMAL, CY and double values: VarDec*,
// VarCy*, VarR4CmpR8, VarR8Pow and VarR8Round over grids of values with signs
// and scales. m11_b_p15_arith_own has the limits of the types and the rounding
// of what does not fit, where Wine's answers are not exact or not Windows'
// (native run r2); a "." stands for such a pair here, and a power that is not finite is "overflow".
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>

static void result(HRESULT hr) {
    if (hr == DISP_E_OVERFLOW) printf(" overflow");
    else if (hr == DISP_E_DIVBYZERO) printf(" divbyzero");
    else if (hr == E_INVALIDARG) printf(" invalidarg");
    else printf(" %lx", (unsigned long)hr);
}

static void dec(HRESULT hr, const DECIMAL *d) {
    if (hr != S_OK) result(hr);
    else printf(" %s%lx:%llx/%u", d->sign ? "-" : "", (unsigned long)d->Hi32, (unsigned long long)d->Lo64, d->scale);
}

static void cy(HRESULT hr, CY c) {
    if (hr != S_OK) result(hr);
    else printf(" %lld", (long long)c.int64);
}

static DECIMAL decimal(int negative, unsigned long hi, ULONGLONG lo, int scale) {
    DECIMAL d = {0};
    d.sign = negative ? DECIMAL_NEG : 0, d.scale = scale, d.Hi32 = hi, d.Lo64 = lo;
    return d;
}

int main(void) {
    DECIMAL d[] = {decimal(0, 0, 0, 0), decimal(0, 0, 1, 0), decimal(1, 0, 3, 0), decimal(0, 0, 125, 2), decimal(1, 0, 25, 1),
        decimal(0, 0, 7, 0), decimal(0, 0, 1, 2), decimal(1, 0, 10000000000ull, 4), decimal(0, 0, 99999999999ull, 5)};
    enum { DECS = sizeof d / sizeof *d };
    static const struct { const char *name; HRESULT (WINAPI *f)(const DECIMAL *, const DECIMAL *, DECIMAL *); } two[] = {
        {"DecAdd", (void *)VarDecAdd}, {"DecSub", (void *)VarDecSub}, {"DecMul", (void *)VarDecMul}, {"DecDiv", (void *)VarDecDiv}};
    static const struct { const char *name; HRESULT (WINAPI *f)(const DECIMAL *, DECIMAL *); } one[] = {
        {"DecNeg", (void *)VarDecNeg}, {"DecAbs", (void *)VarDecAbs}, {"DecFix", (void *)VarDecFix}, {"DecInt", (void *)VarDecInt}};
    for (int op = 0; op < 4; op++)
        for (int l = 0; l < DECS; l++) {
            printf("%s", two[op].name);
            dec(S_OK, &d[l]);
            printf(" |");
            for (int r = 0; r < DECS; r++) {
                DECIMAL out = {0};
                if ((op == 1 && l == r) || (op == 2 && (l == 0 || r == 0)) || (op == 3 && (r == 8 || l >= 7 || (l == 0 && d[r].sign)))) { printf(" ."); continue; }
                dec(two[op].f(&d[l], &d[r], &out), &out);
            }
            printf("\n");
        }
    for (int op = 0; op < 4; op++) {
        printf("%s |", one[op].name);
        for (int i = 0; i < DECS; i++) {
            DECIMAL out = {0};
            dec(one[op].f(&d[i], &out), &out);
        }
        printf("\n");
    }
    for (int places = -1; places < 7; places++) {
        printf("DecRound %d |", places);
        for (int i = 0; i < DECS; i++) {
            DECIMAL out = {0};
            dec(VarDecRound(&d[i], places, &out), &out);
        }
        printf("\n");
    }
    for (int l = 0; l < DECS; l++) {
        printf("DecCmp |");
        for (int r = 0; r < DECS; r++) printf(" %ld", (long)VarDecCmp(&d[l], &d[r]));
        printf(" |");
        static const double reals[] = {0, -3, 1.25, 1e20, -1e20};
        for (int r = 0; r < 5; r++) printf(" %ld", (long)VarDecCmpR8(&d[l], reals[r]));
        printf("\n");
    }

    static const LONGLONG money[] = {0, 1, -1, 10000, -30000, 12500, -25000, 12345, -12355, 99999999};
    enum { CYS = sizeof money / sizeof *money };
    static const struct { const char *name; HRESULT (WINAPI *f)(CY, CY, CY *); } twocy[] = {{"CyAdd", VarCyAdd}, {"CySub", VarCySub}, {"CyMul", VarCyMul}};
    static const struct { const char *name; HRESULT (WINAPI *f)(CY, CY *); } onecy[] = {{"CyNeg", VarCyNeg}, {"CyAbs", VarCyAbs}, {"CyFix", VarCyFix}, {"CyInt", VarCyInt}};
    for (int op = 0; op < 3; op++)
        for (int l = 0; l < CYS; l++) {
            printf("%s %lld |", twocy[op].name, (long long)money[l]);
            for (int r = 0; r < CYS; r++) {
                CY out = {{0}}, a, b;
                a.int64 = money[l], b.int64 = money[r];
                if (op == 2 && money[l] * money[r] % 5000 == 0 && money[l] * money[r] % 10000) { printf(" ."); continue; }
                HRESULT hr = twocy[op].f(a, b, &out);
                cy(hr, out);
            }
            printf("\n");
        }
    for (int l = 0; l < CYS; l++) {
        CY a, out = {{0}};
        a.int64 = money[l];
        printf("Cy %lld |", (long long)money[l]);
        for (int op = 0; op < 4; op++) { HRESULT hr = onecy[op].f(a, &out); cy(hr, out); }
        printf(" |");
        static const LONG by[] = {0, 1, -7, 100000, -100000};
        for (int i = 0; i < 5; i++) { HRESULT hr = VarCyMulI4(a, by[i], &out); cy(hr, out); hr = VarCyMulI8(a, by[i], &out); cy(hr, out); }
        printf(" |");
        for (int places = -1; places < 6; places++) { HRESULT hr = VarCyRound(a, places, &out); cy(hr, out); }
        printf(" |");
        for (int r = 0; r < CYS; r++) { CY b; b.int64 = money[r]; printf(" %ld", (long)VarCyCmp(a, b)); }
        printf(" |");
        static const double reals[] = {0, 1, -3, 1.25, 1.23451};
        for (int r = 0; r < 5; r++) printf(" %ld", (long)VarCyCmpR8(a, reals[r]));
        printf("\n");
    }

    static const double x[] = {0, 1, -1, 2, 0.5, -2.5, 1.0005, 2.675, 123456.789, 1e300, -1e-300};
    enum { REALS = sizeof x / sizeof *x };
    for (int l = 0; l < REALS; l++) {
        printf("R8 %g |", x[l]);
        for (int r = 0; r < REALS; r++) {
            double out = 0;
            HRESULT hr = VarR8Pow(x[l], x[r], &out);
            if (hr == E_INVALIDARG) hr = DISP_E_OVERFLOW;
            if (hr != S_OK) result(hr);
            else if (out - out == 0) printf(" %.12g", out);
            else printf(" overflow");
        }
        printf(" |");
        for (int places = -1; places < 5; places++) {
            double out = 0;
            HRESULT hr = VarR8Round(x[l], places, &out);
            if (hr == S_OK) printf(" %.15g", out + 0.0);
            else result(hr);
        }
        printf(" |");
        for (int r = 0; r < REALS; r++)
            if ((float)x[l] == x[l] && (float)x[r] == x[r]) printf(" %ld", (long)VarR4CmpR8((float)x[l], x[r]));
        printf("\n");
    }
    return 0;
}
