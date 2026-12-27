// level: crt
// link: oleaut32
//
// M11 (D1320), the operators of oleaut32 where Wine's answers are not those of
// Learn or of [MS-VBAL] 5.6.9: exact DECIMAL and CY arithmetic up to the
// limits, TRUE as -1 beside a DECIMAL, the type a result grows to, strings in
// the logical functions, division by nothing, and the integer types that the
// language does not have (VT_I1, VT_UI2, VT_UI4, VT_UI8, VT_INT, VT_UINT).
// Windows answers every line so (native run r2, 52106714478, both widths) but
// for those that say "inferred".
#include "m11_b_p15_check.h"

typedef HRESULT (WINAPI *binary)(LPVARIANT, LPVARIANT, LPVARIANT);
typedef HRESULT (WINAPI *unary)(LPVARIANT, LPVARIANT);

static VARIANT num(VARTYPE t, LONGLONG v) {
    VARIANT x;
    memset(&x, 0, sizeof x);
    V_VT(&x) = t;
    switch (t) {
    case VT_I1: case VT_UI1: V_UI1(&x) = (BYTE)v; break;
    case VT_I2: case VT_UI2: case VT_BOOL: V_I2(&x) = (SHORT)v; break;
    case VT_I8: case VT_UI8: case VT_CY: V_I8(&x) = v; break;
    default: V_I4(&x) = (LONG)v; break;
    }
    return x;
}

static VARIANT real(VARTYPE t, double v) {
    VARIANT x;
    memset(&x, 0, sizeof x);
    V_VT(&x) = t;
    if (t == VT_R4) V_R4(&x) = (float)v;
    else V_R8(&x) = v;
    return x;
}

static VARIANT dec(int negative, unsigned long hi, ULONGLONG lo, int scale) {
    VARIANT x;
    memset(&x, 0, sizeof x);
    V_DECIMAL(&x).Hi32 = hi, V_DECIMAL(&x).Lo64 = lo, V_DECIMAL(&x).scale = scale, V_DECIMAL(&x).sign = negative ? DECIMAL_NEG : 0;
    V_VT(&x) = VT_DECIMAL;
    return x;
}

static VARIANT text(const WCHAR *s) {
    VARIANT x;
    memset(&x, 0, sizeof x);
    V_VT(&x) = VT_BSTR, V_BSTR(&x) = SysAllocString(s);
    return x;
}

static int same(const VARIANT *a, const VARIANT *b) {
    if (V_VT(a) != V_VT(b)) return 0;
    switch (V_VT(a)) {
    case VT_EMPTY: case VT_NULL: return 1;
    case VT_I1: case VT_UI1: return V_UI1(a) == V_UI1(b);
    case VT_I2: case VT_UI2: case VT_BOOL: return V_I2(a) == V_I2(b);
    case VT_I8: case VT_UI8: case VT_CY: return V_I8(a) == V_I8(b);
    case VT_R4: return V_R4(a) == V_R4(b);
    case VT_R8: case VT_DATE: return V_R8(a) == V_R8(b);
    case VT_BSTR: return !wcscmp(V_BSTR(a), V_BSTR(b));
    case VT_DECIMAL: return V_DECIMAL(a).Hi32 == V_DECIMAL(b).Hi32 && V_DECIMAL(a).Lo64 == V_DECIMAL(b).Lo64
        && V_DECIMAL(a).scale == V_DECIMAL(b).scale && V_DECIMAL(a).sign == V_DECIMAL(b).sign;
    default: return V_I4(a) == V_I4(b);
    }
}

static void two(const char *what, binary f, VARIANT l, VARIANT r, VARIANT want) {
    VARIANT out;
    VariantInit(&out);
    HRESULT hr = f(&l, &r, &out);
    if (hr != S_OK) check_hr(what, hr, S_OK);
    else {
        if (!same(&out, &want)) printf("  type %u, %lld\n", V_VT(&out), (long long)V_I8(&out));
        check(what, same(&out, &want));
    }
    VariantClear(&out), VariantClear(&l), VariantClear(&r), VariantClear(&want);
}

static void refused(const char *what, binary f, VARIANT l, VARIANT r, HRESULT want) {
    VARIANT out;
    VariantInit(&out);
    check_hr(what, f(&l, &r, &out), want);
    VariantClear(&out), VariantClear(&l), VariantClear(&r);
}

static void one(const char *what, unary f, VARIANT v, HRESULT hr, VARIANT want) {
    VARIANT out;
    VariantInit(&out);
    HRESULT got = f(&v, &out);
    if (got != hr || hr != S_OK) check_hr(what, got, hr);
    else check(what, same(&out, &want));
    VariantClear(&out);
}

#define WIDE (sizeof(void *) == 8)
#define EMPTY num(VT_EMPTY, 0)
#define NOTHING num(VT_NULL, 0)
#define I2(v) num(VT_I2, v)
#define I4(v) num(VT_I4, v)
#define I8(v) num(VT_I8, v)

static void variants(void) {
    static const WCHAR *const names[] = {L"VT_I1", L"VT_UI2", L"VT_UI4", L"VT_UI8", L"VT_INT", L"VT_UINT"};
    static const VARTYPE foreign[] = {VT_I1, VT_UI2, VT_UI4, VT_UI8, VT_INT, VT_UINT};
    for (int i = 0; i < 6; i++) {
        VARTYPE t = foreign[i];
        VARIANT whole = I4(3);
        printf("%ls\n", names[i]);
        refused(" is not added", VarAdd, num(t, 7), I4(1), DISP_E_BADVARTYPE);
        refused(" is not subtracted", VarSub, I4(1), num(t, 7), DISP_E_BADVARTYPE);
        refused(" is not multiplied", VarMul, num(t, 7), num(t, 1), DISP_E_BADVARTYPE);
        refused(" is not divided", VarDiv, num(t, 7), I2(2), DISP_E_BADVARTYPE);
        two(" is divided to an integer", VarIdiv, num(t, 7), I2(2), whole);
        two(" has a remainder", VarMod, num(t, 3), I2(4), whole);
        two(" has a power", VarPow, num(t, 7), I2(2), real(VT_R8, 49));
        two(" has bits", VarAnd, num(t, 7), num(VT_UI1, 3), whole);
        one(" has no opposite", VarNeg, num(t, 7), DISP_E_BADVARTYPE, EMPTY);
        one(" has no magnitude", VarAbs, num(t, 7), DISP_E_BADVARTYPE, EMPTY);
        VARIANT a = num(t, 7), b = I4(7);
        if (t == VT_INT) check(" is compared", VarCmp(&a, &b, 0x409, 0) == VARCMP_EQ);
        else check_hr(" is not compared", VarCmp(&a, &b, 0x409, 0), DISP_E_BADVARTYPE);
    }
    two("a VT_UI4 has the bits of a VT_I4", VarOr, num(VT_UI4, -1), I2(0), I4(-1));
    refused("a VT_UI8 beyond it, inferred", VarOr, num(VT_UI8, 1ll << 32), I2(0), DISP_E_OVERFLOW);
    refused("an error value", VarAdd, num(VT_ERROR, 5), I4(1), DISP_E_TYPEMISMATCH);
    refused("an error value and NULL", VarAnd, num(VT_ERROR, 5), NOTHING, DISP_E_TYPEMISMATCH);

    two("TRUE and a DECIMAL", VarAdd, num(VT_BOOL, -1), dec(0, 0, 125, 2), dec(0, 0, 25, 2));
    two("a DECIMAL less TRUE", VarSub, dec(0, 0, 125, 2), num(VT_BOOL, -1), dec(0, 0, 225, 2));
    two("a DECIMAL times TRUE", VarMul, dec(0, 0, 125, 2), num(VT_BOOL, -1), dec(1, 0, 125, 2));
    // In 32-bit Windows the scale or the sign of this 0 is another; the run does
    // not say which.
    two("a DECIMAL less itself", VarSub, dec(0, 0, 125, 2), dec(0, 0, 125, 2), dec(0, 0, 0, 2));
    // What is over in the fraction is dropped where nothing was left to divide
    // too, but not in 32-bit Windows.
    two("a quotient's zeros", VarDiv, num(VT_CY, 32500), dec(0, 0, 125, 2), WIDE ? dec(0, 0, 26, 1) : dec(0, 0, 260, 2));

    two("bytes grow to VT_I2", VarSub, EMPTY, num(VT_UI1, 200), I2(-200));
    two("VT_I2 grows to VT_I4", VarMul, I2(300), I2(300), I4(90000));
    two("VT_I4 grows to a double", VarMul, I4(70000), I4(70000), real(VT_R8, 4900000000.0));
    two("so does VT_I8, inferred", VarMul, I8(1ll << 33), I8(1ll << 33), real(VT_R8, 0x1p66));
    refused("nor does CY", VarAdd, num(VT_CY, MAXLONGLONG), num(VT_CY, 1), DISP_E_OVERFLOW);
    refused("nor does DECIMAL", VarAdd, dec(0, 0xffffffff, ~0ull, 0), dec(0, 0, 1, 0), DISP_E_OVERFLOW);
    refused("nor does a double", VarMul, real(VT_R8, 1e300), real(VT_R8, 1e300), DISP_E_OVERFLOW);
    two("a float grows to a double", VarMul, real(VT_R4, 0x1p100), real(VT_R4, 0x1p100), real(VT_R8, 0x1p200));
    two("a date out of range is a double", VarAdd, real(VT_DATE, 36526), I8(1ll << 33), real(VT_R8, 8589971118.0));
    two("two dates have a difference", VarSub, real(VT_DATE, 36527.5), real(VT_DATE, 36526), real(VT_R8, 1.5));
    two("EMPTY and a string", VarAdd, EMPTY, text(L" 7x"), text(L" 7x"));
    two("a string and a number", VarAdd, text(L" 7"), I2(1), real(VT_R8, 8));
    refused("a string that is no number", VarAdd, text(L"7x"), I2(1), DISP_E_TYPEMISMATCH);

    refused("a number by EMPTY", VarDiv, I4(7), EMPTY, WIDE ? DISP_E_DIVBYZERO : DISP_E_OVERFLOW);
    refused("a number by 0", VarDiv, real(VT_R8, -2.5), I4(0), WIDE ? DISP_E_DIVBYZERO : DISP_E_OVERFLOW);
    refused("0 by 0", VarDiv, I4(0), I4(0), DISP_E_OVERFLOW);
    refused("EMPTY by EMPTY", VarDiv, EMPTY, EMPTY, DISP_E_OVERFLOW);
    refused("an integer by EMPTY", VarIdiv, I4(7), EMPTY, DISP_E_DIVBYZERO);
    two("EMPTY modulo a number", VarMod, EMPTY, I4(3), I4(0));
    refused("EMPTY modulo 0", VarMod, EMPTY, I4(0), DISP_E_DIVBYZERO);
    two("the operands of \\ are rounded to even", VarIdiv, real(VT_R8, 4.5), real(VT_R8, 1.5), I4(2));
    refused("0 to a negative power", VarPow, I4(0), I4(-1), E_INVALIDARG);
    refused("the root of a negative number", VarPow, I4(-1), real(VT_R8, 0.5), E_INVALIDARG);
    refused("a power too large", VarPow, real(VT_R8, 10), I4(400), DISP_E_OVERFLOW);

    two("a string and a byte", VarAnd, text(L"7"), num(VT_UI1, 6), I4(6));
    two("a string or a Boolean", VarOr, text(L"7"), num(VT_BOOL, 0), I4(7));
    two("two strings", VarXor, text(L"7"), text(L"2"), I4(5));
    two("a string or NULL", VarOr, text(L"7"), NOTHING, I4(7));
    two("NULL implies a string", VarImp, NOTHING, text(L"7"), I4(7));
    refused("a string that is no number has no bits", VarAnd, text(L"x"), I4(1), DISP_E_TYPEMISMATCH);

    VARIANT yes = num(VT_BOOL, -1), date = real(VT_DATE, 36526), t1 = text(L"True"), t2 = text(L"1/2/2000"), t3 = text(L"zebra"), n = I4(99), none = NOTHING;
    // The order is that of a number and a string; the run says only that they
    // are not equal.
    check("a Boolean and a string that says it", VarCmp(&yes, &t1, 0x409, 0) == VARCMP_LT);
    check("a date and the text of a later one", VarCmp(&date, &t2, 0x409, 0) == VARCMP_LT);
    check("a date and a string that is none", VarCmp(&date, &t3, 0x409, 0) == VARCMP_LT);
    VARIANT byte = num(VT_UI1, 200);
    check("beside a byte TRUE is 255", VarCmp(&byte, &yes, 0x409, 0) == VARCMP_LT && VarCmp(&yes, &byte, 0x409, 0) == VARCMP_GT);
    check("a number is less than any string", VarCmp(&n, &t2, 0x409, 0) == VARCMP_LT && VarCmp(&t2, &n, 0x409, 0) == VARCMP_GT);
    check("nothing compares with NULL", VarCmp(&none, &t2, 0x409, 0) == VARCMP_NULL && VarCmp(&n, &none, 0x409, 0) == VARCMP_NULL);
    VARIANT up = text(L"ZEBRA");
    check("strings are compared as the flags say", VarCmp(&t3, &up, 0x409, NORM_IGNORECASE) == VARCMP_EQ && VarCmp(&t3, &up, 0x409, 0) == VARCMP_LT);

    VARIANT out;
    VariantInit(&out);
    VARIANT none2 = EMPTY, less = real(VT_R8, -2.5);
    check("EMPTY times less than 0 is no -0", VarMul(&none2, &less, &out) == S_OK && V_VT(&out) == VT_R8 && !V_I8(&out));
    VARIANT half = real(VT_R8, 2.5), cents = num(VT_CY, 12250), d = dec(0, 0, 12250, 4), seven = text(L"7.125");
    check("a double is rounded to even", VarRound(&half, 0, &out) == S_OK && V_VT(&out) == VT_R8 && V_R8(&out) == 2);
    check("so is CY", VarRound(&cents, 2, &out) == S_OK && V_VT(&out) == VT_CY && V_CY(&out).int64 == 12200);
    check("and DECIMAL", VarRound(&d, 2, &out) == S_OK && V_VT(&out) == VT_DECIMAL && V_DECIMAL(&out).Lo64 == 122);
    check("a string is a double", VarRound(&seven, 2, &out) == S_OK && V_VT(&out) == VT_R8 && V_R8(&out) == 7.12);
    check_hr("to no digits less than none", VarRound(&half, -1, &out), E_INVALIDARG);

    two("NULL beside a text is nothing", VarCat, NOTHING, text(L"a"), text(L"a"));
    two("two NULLs are NULL", VarCat, NOTHING, NOTHING, NOTHING);
    two("numbers are texts to VarCat", VarCat, I2(12), I8(-3), text(L"12-3"));
}

static void limits(void) {
    static const DECIMAL zero;
    VARIANT x[] = {dec(0, 0xffffffff, ~0ull, 0), dec(0, 0, 3, 0), dec(0, 0, 2, 0), dec(0, 0, 1, 28), dec(0, 0, 5, 1), dec(1, 0, 25, 1), dec(0, 0, 0, 0)};
#define D(i) (&V_DECIMAL(&x[i]))
    DECIMAL out = zero;
    check_hr("the largest DECIMAL and itself", VarDecAdd(D(0), D(0), &out), DISP_E_OVERFLOW);
    check_hr("the largest DECIMAL times 2", VarDecMul(D(0), D(2), &out), DISP_E_OVERFLOW);
    check("by 3", VarDecDiv(D(0), D(1), &out) == S_OK && out.Hi32 == 0x55555555 && out.Lo64 == 0x5555555555555555ull && out.scale == 0);
    check("a third of the last digit is nothing", VarDecDiv(D(3), D(1), &out) == S_OK && out.Lo64 == 0 && out.scale == 0);
    check("nothing by less has its sign", VarDecDiv(D(6), D(5), &out) == S_OK && out.Lo64 == 0 && out.scale == 0 && out.sign == DECIMAL_NEG);
    check("two thirds of the last digit are rounded up", VarDecDiv(&(DECIMAL){.Lo64 = 2, .scale = 28}, D(1), &out) == S_OK && out.Lo64 == 1);
    check("a half of it to even", VarDecMul(D(3), D(4), &out) == S_OK && out.Lo64 == 0);
    check("-2.5 is truncated", VarDecFix(D(5), &out) == S_OK && out.Lo64 == 2 && out.sign);
    check("and lowered", VarDecInt(D(5), &out) == S_OK && out.Lo64 == 3 && out.sign);
    check("and rounded to even", VarDecRound(D(5), 0, &out) == S_OK && out.Lo64 == 2 && out.sign);
    check_hr("nothing is divided by 0", VarDecDiv(D(1), D(6), &out), DISP_E_DIVBYZERO);
    check("the largest is more than any", VarDecCmp(D(0), D(1)) == VARCMP_GT && VarDecCmp(D(5), D(6)) == VARCMP_LT);
    check("a double no DECIMAL holds", VarDecCmpR8(D(0), 1e30) == VARCMP_LT);

    CY max = {.int64 = MAXLONGLONG}, min = {.int64 = MINLONGLONG}, one = {.int64 = 10000}, least = {.int64 = 1}, c = {{0}};
    check("the limits of CY are reached", VarCyAdd(max, (CY){{0}}, &c) == S_OK && c.int64 == MAXLONGLONG && VarCySub(min, (CY){{0}}, &c) == S_OK && c.int64 == MINLONGLONG);
    check("and their sum is exact", VarCyAdd(max, min, &c) == S_OK && c.int64 == -1);
    check_hr("nothing is above", VarCyAdd(max, least, &c), DISP_E_OVERFLOW);
    check_hr("nor below", VarCySub(min, least, &c), DISP_E_OVERFLOW);
    check_hr("the lowest has no opposite", VarCyNeg(min, &c), DISP_E_OVERFLOW);
    check_hr("nor a magnitude", VarCyAbs(min, &c), DISP_E_OVERFLOW);
    check("the largest times 1", VarCyMul(max, one, &c) == S_OK && c.int64 == MAXLONGLONG);
    check("a half is rounded to even", VarCyMul((CY){.int64 = 25000}, least, &c) == S_OK && c.int64 == 2 && VarCyMul((CY){.int64 = 35000}, least, &c) == S_OK && c.int64 == 4);
    check("a product of many digits is exact", VarCyMulI8((CY){.int64 = 99999999}, -2147483648ll, &c) == S_OK && c.int64 == -214748362652516352ll);
    check_hr("one too large", VarCyMulI4(max, 2, &c), DISP_E_OVERFLOW);
    check("a double CY holds exactly", VarCyCmpR8((CY){.int64 = 1000000000000000000ll}, 1e14) == VARCMP_EQ);

    double r = 0;
    check_hr("VarR8Pow of 0", VarR8Pow(0, -1, &r), E_INVALIDARG);
    check("a float and the double it came from", VarR4CmpR8(0.1f, 0.1) == VARCMP_EQ);
    check("two that differ", VarR4CmpR8(0.1f, 0.2) == VARCMP_LT);
    check("VarR8Round", VarR8Round(-1234.5678, 2, &r) == S_OK && r == -1234.57);
}

int main(void) {
    variants();
    limits();
    return finish();
}
