// level: crt
// link: oleaut32
//
// M11 (D1320), the operators of oleaut32: each of the functions of two
// VARIANTs over every pair of scalar types, the functions of one VARIANT over
// each type, and VarCmp. A line has the function, its left operand and the
// results for every right operand, as type:value. A "." stands for a pair that
// m11_b_p15_arith_own checks: Wine's answer is not Windows' (native run r2),
// that of Learn or of [MS-VBAL] 5.6.9, or Windows' two widths differ. A power
// that is not finite is "overflow" whichever way the function says it.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>
#include <string.h>

static const char *hr_name(HRESULT hr) {
    static char other[16];
    switch (hr) {
    case DISP_E_OVERFLOW: return "overflow";
    case DISP_E_TYPEMISMATCH: return "mismatch";
    case DISP_E_BADVARTYPE: return "badvartype";
    case DISP_E_DIVBYZERO: return "divbyzero";
    case E_INVALIDARG: return "invalidarg";
    }
    snprintf(other, sizeof other, "%#lx", (unsigned long)hr);
    return other;
}

static const char *type_name(VARTYPE t) {
    static const char *const names[] = {"EMPTY", "NULL", "I2", "I4", "R4", "R8", "CY", "DATE", "BSTR", "DISPATCH", "ERROR", "BOOL",
        "VARIANT", "UNKNOWN", "DEC", "15", "I1", "UI1", "UI2", "UI4", "I8", "UI8", "INT", "UINT"};
    return t < 24 ? names[t] : "?";
}

static void show(HRESULT hr, VARIANT *v) {
    if (hr != S_OK) { printf(" %s", hr_name(hr)); return; }
    printf(" %s", type_name(V_VT(v)));
    switch (V_VT(v)) {
    case VT_EMPTY: case VT_NULL: break;
    case VT_I1: printf(":%d", V_I1(v)); break;
    case VT_UI1: printf(":%u", V_UI1(v)); break;
    case VT_I2: case VT_BOOL: printf(":%d", V_I2(v)); break;
    case VT_UI2: printf(":%u", V_UI2(v)); break;
    case VT_I4: case VT_INT: printf(":%ld", V_I4(v)); break;
    case VT_UI4: case VT_UINT: printf(":%lu", V_UI4(v)); break;
    case VT_I8: printf(":%lld", V_I8(v)); break;
    case VT_UI8: printf(":%llu", V_UI8(v)); break;
    case VT_R4: printf(":%.7g", V_R4(v)); break;
    case VT_R8: printf(":%.14g", V_R8(v)); break;
    case VT_DATE: printf(":%.14g", V_DATE(v)); break;
    case VT_CY: printf(":%lld", V_CY(v).int64); break;
    case VT_BSTR: printf(":[%ls]", V_BSTR(v)); break;
    case VT_DECIMAL: printf(":%s%lx:%llx/%u", V_DECIMAL(v).sign ? "-" : "", (unsigned long)V_DECIMAL(v).Hi32, V_DECIMAL(v).Lo64, V_DECIMAL(v).scale); break;
    }
}

#define COUNT 21
static VARIANT values[COUNT];

static void fill(void) {
    static const VARTYPE types[COUNT] = {VT_EMPTY, VT_NULL, VT_I1, VT_UI1, VT_I2, VT_BOOL, VT_UI2, VT_I4, VT_UI4, VT_INT, VT_UINT,
        VT_I8, VT_UI8, VT_R4, VT_R8, VT_CY, VT_DATE, VT_BSTR, VT_DECIMAL, VT_I4, VT_ERROR};
    for (int i = 0; i < COUNT; i++) V_VT(&values[i]) = types[i];
    V_I1(&values[2]) = -3;
    V_UI1(&values[3]) = 200;
    V_I2(&values[4]) = 300;
    V_BOOL(&values[5]) = VARIANT_TRUE;
    V_UI2(&values[6]) = 40000;
    V_I4(&values[7]) = 70000;
    V_UI4(&values[8]) = 1000;
    V_INT(&values[9]) = 5;
    V_UINT(&values[10]) = 6;
    V_I8(&values[11]) = 1ll << 33;
    V_UI8(&values[12]) = 12;
    V_R4(&values[13]) = 1.5f;
    V_R8(&values[14]) = -2.5;
    V_CY(&values[15]).int64 = 32500;
    V_DATE(&values[16]) = 36526.5;
    V_BSTR(&values[17]) = SysAllocString(L"7");
    V_DECIMAL(&values[18]).scale = 2, V_DECIMAL(&values[18]).Lo64 = 125;
    V_I4(&values[19]) = 0;
    V_ERROR(&values[20]) = 5;
}

typedef HRESULT (WINAPI *binary)(LPVARIANT, LPVARIANT, LPVARIANT);
typedef HRESULT (WINAPI *unary)(LPVARIANT, LPVARIANT);

static const struct { const char *name; binary f; } binaries[] = {{"Add", VarAdd}, {"Sub", VarSub}, {"Mul", VarMul}, {"Div", VarDiv},
    {"Idiv", VarIdiv}, {"Mod", VarMod}, {"Pow", VarPow}, {"And", VarAnd}, {"Or", VarOr}, {"Xor", VarXor}, {"Eqv", VarEqv}, {"Imp", VarImp},
    {"Cat", VarCat}};
static const struct { const char *name; unary f; } unaries[] = {{"Neg", VarNeg}, {"Not", VarNot}, {"Abs", VarAbs}, {"Fix", VarFix}, {"Int", VarInt}};

static int foreign(int i) {
    VARTYPE t = V_VT(&values[i]);
    return t == VT_I1 || t == VT_UI2 || t == VT_UI4 || t == VT_UI8 || t == VT_INT || t == VT_UINT || t == VT_ERROR;
}

static int pair(int l, int r, VARTYPE a, VARTYPE b) {
    VARTYPE x = V_VT(&values[l]), y = V_VT(&values[r]);
    return (x == a && y == b) || (x == b && y == a);
}

static int any(int l, int r, VARTYPE t) { return V_VT(&values[l]) == t || V_VT(&values[r]) == t; }

// Whether the case leaves a pair to the other one.
static int skipped(unsigned op, int l, int r) {
    enum { Add, Sub, Mul, Div, Idiv, Mod, Pow, And, Imp = 11, Cat };
    if (op == Cat) return any(l, r, VT_ERROR) || any(l, r, VT_BOOL) || any(l, r, VT_DATE);
    if (foreign(l) || foreign(r)) return any(l, r, VT_ERROR) || op > Mul;
    if (op <= Div && (pair(l, r, VT_DECIMAL, VT_BOOL) || pair(l, r, VT_I8, VT_DATE))) return 1;
    if (op == Sub && (pair(l, r, VT_EMPTY, VT_UI1) || pair(l, r, VT_DECIMAL, VT_DECIMAL))) return 1;
    if (op == Mul && pair(l, r, VT_EMPTY, VT_R8)) return 1;
    if (op == Div && ((l == 15 && r == 18) || (r == 19 && l && l != 1 && l != 18 && l != 19))) return 1;
    if (op == Mul && (pair(l, r, VT_I8, VT_I8) || (any(l, r, VT_DECIMAL) && (l == 0 || r == 0 || l == 19 || r == 19)))) return 1;
    if ((op == Div || op == Idiv) && V_VT(&values[r]) == VT_EMPTY) return 1;
    if (op == Mod && V_VT(&values[l]) == VT_EMPTY) return 1;
    if (op >= And && op <= Imp && any(l, r, VT_BSTR)) return 1;
    return 0;
}

int main(void) {
    fill();
    for (unsigned op = 0; op < sizeof binaries / sizeof *binaries; op++)
        for (int l = 0; l < COUNT; l++) {
            printf("%s", binaries[op].name);
            show(S_OK, &values[l]);
            printf(" |");
            for (int r = 0; r < COUNT; r++) {
                VARIANT out;
                if (skipped(op, l, r)) { printf(" ."); continue; }
                VariantInit(&out);
                HRESULT hr = binaries[op].f(&values[l], &values[r], &out);
                if (hr == S_OK && V_VT(&out) == VT_R8 && !(V_R8(&out) - V_R8(&out) == 0)) hr = DISP_E_OVERFLOW;
                if (binaries[op].f == VarPow && hr == E_INVALIDARG) hr = DISP_E_OVERFLOW;
                show(hr, &out);
                VariantClear(&out);
            }
            printf("\n");
        }
    for (unsigned op = 0; op < sizeof unaries / sizeof *unaries; op++) {
        printf("%s |", unaries[op].name);
        for (int i = 0; i < COUNT; i++) {
            VARIANT out;
            if (foreign(i)) { printf(" ."); continue; }
            VariantInit(&out);
            HRESULT hr = unaries[op].f(&values[i], &out);
            show(hr, &out);
            VariantClear(&out);
        }
        printf("\n");
    }
    for (int l = 0; l < COUNT; l++) {
        printf("Cmp");
        show(S_OK, &values[l]);
        printf(" |");
        for (int r = 0; r < COUNT; r++) {
            if (foreign(l) || foreign(r) || pair(l, r, VT_BSTR, VT_BOOL) || pair(l, r, VT_BSTR, VT_DATE) || pair(l, r, VT_UI1, VT_BOOL)) { printf(" ."); continue; }
            HRESULT hr = VarCmp(&values[l], &values[r], 0x409, 0);
            if (SUCCEEDED(hr)) printf(" %ld", (long)hr);
            else printf(" %s", hr_name(hr));
        }
        printf("\n");
    }
    return 0;
}
