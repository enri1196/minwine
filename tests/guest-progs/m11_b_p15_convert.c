// level: crt
// link: oleaut32 ole32
//
// M11 (D1320), the conversion functions of oleaut32: every numeric type to
// every other at its limits, halves, signs and zeros; strings to numbers,
// dates and Booleans; every type to a string; and the default property of an
// object. A line has one source value and what each target type makes of it,
// integers and floating-point bits in hexadecimal.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <float.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>

static const char *hr_name(HRESULT hr) {
    static char other[16];
    switch (hr) {
    case S_OK: return "ok";
    case DISP_E_OVERFLOW: return "overflow";
    case DISP_E_TYPEMISMATCH: return "mismatch";
    case DISP_E_BADVARTYPE: return "badvartype";
    case E_INVALIDARG: return "invalidarg";
    }
    snprintf(other, sizeof other, "%#lx", (unsigned long)hr);
    return other;
}

static void show(const char *type, HRESULT hr, const void *p, int size) {
    printf(" %s=", type);
    if (hr != S_OK) { printf("%s", hr_name(hr)); return; }
    if (!strcmp(type, "Dec")) {
        const DECIMAL *d = p;
        printf("%s%lx:%llx/%u", d->sign ? "-" : "", (unsigned long)d->Hi32, d->Lo64, d->scale);
        return;
    }
    unsigned long long v = 0;
    memcpy(&v, p, size);
    printf("%llx", v);
}

// A conversion to a type itself does not exist.
#define VarI1FromI1(v, p) S_FALSE
#define VarUI1FromUI1(v, p) S_FALSE
#define VarI2FromI2(v, p) S_FALSE
#define VarUI2FromUI2(v, p) S_FALSE
#undef VarI4FromI4
#define VarI4FromI4(v, p) S_FALSE
#undef VarUI4FromUI4
#define VarUI4FromUI4(v, p) S_FALSE
#undef VarI8FromI8
#define VarI8FromI8(v, p) S_FALSE
#undef VarUI8FromUI8
#define VarUI8FromUI8(v, p) S_FALSE
#undef VarI8FromI4
#define VarI8FromI4(v, p) S_FALSE
#undef VarUI8FromI4
#define VarUI8FromI4(v, p) S_FALSE
#define VarR4FromR4(v, p) S_FALSE
#define VarR8FromR8(v, p) S_FALSE
#define VarCyFromCy(v, p) S_FALSE
#define VarDateFromDate(v, p) S_FALSE
#define VarBoolFromBool(v, p) S_FALSE
#define VarDecFromDec(v, p) S_FALSE

// Where Wine's answers are not Windows' (native run r5 of m9_com_probe) or
// not exact, m11_b_p15_convert_own checks ours.
#define VarUI8FromDec(v, p) ((v)->sign && !(v)->scale ? S_FALSE : VarUI8FromDec(v, p))
#define VarUI4FromI4(v, p) ((v) < 0 ? S_FALSE : VarUI4FromI4(v, p))
#define VarI4FromUI4(v, p) ((v) > LONG_MAX ? S_FALSE : VarI4FromUI4(v, p))
#define VarDateFromR4(v, p) ((v) > 3e6f || (v) < -7e5f ? S_FALSE : VarDateFromR4(v, p))
#define VarDateFromCy(v, p) ((v).int64 / 30000000000 ? S_FALSE : VarDateFromCy(v, p))
#define VarDateFromDec(v, p) (!(v)->scale && ((v)->Hi32 || (v)->Lo64 > 3000000) ? S_FALSE : VarDateFromDec(v, p))

#define TYPES(X, S) X(I1, CHAR, S) X(UI1, BYTE, S) X(I2, SHORT, S) X(UI2, USHORT, S) X(I4, LONG, S) \
    X(UI4, ULONG, S) X(I8, LONG64, S) X(UI8, ULONG64, S) X(R4, FLOAT, S) X(R8, DOUBLE, S) X(Cy, CY, S) \
    X(Date, DATE, S) X(Bool, VARIANT_BOOL, S) X(Dec, DECIMAL, S)

#define ONE(T, t, S) { t out; memset(&out, 0, sizeof out); HRESULT hr = Var##T##From##S(in, &out); \
    if (hr != S_FALSE) show(#T, hr, &out, sizeof out); }
#define FROM(S, s, fmt, print, ...) { static const s values[] = {__VA_ARGS__}; \
    for (unsigned i = 0; i < sizeof values / sizeof *values; i++) { \
        s in = values[i]; printf(#S " " fmt ":", print); TYPES(ONE, S) printf("\n"); } }

static CY cy(LONG64 v) { CY c; c.int64 = v; return c; }
static DECIMAL dec(int neg, int scale, ULONG hi, ULONG64 lo) {
    DECIMAL d;
    memset(&d, 0, sizeof d);
    d.scale = scale, d.sign = neg ? DECIMAL_NEG : 0, d.Hi32 = hi, d.Lo64 = lo;
    return d;
}

static void numbers(void) {
    FROM(I1, CHAR, "%d", in, 0, 1, -1, 127, -128)
    FROM(UI1, BYTE, "%u", in, 0, 1, 127, 128, 255)
    FROM(I2, SHORT, "%d", in, 0, 1, -1, 128, -129, 255, 256, 32767, -32768)
    FROM(UI2, USHORT, "%u", in, 0, 1, 255, 256, 32767, 32768, 65535)
    FROM(I4, LONG, "%ld", in, 0, 1, -1, 127, 128, 255, 256, 32767, 32768, -32768, -32769, 65535, 65536,
        LONG_MAX, LONG_MIN, 2958465, 2958466, -657434, -657435)
    FROM(UI4, ULONG, "%lu", in, 0, 1, 255, 65535, 65536, LONG_MAX, 0x80000000u, ULONG_MAX)
    FROM(I8, LONG64, "%lld", in, 0, 1, -1, INT_MAX, INT_MAX + 1ll, INT_MIN, INT_MIN - 1ll, UINT_MAX, UINT_MAX + 1ll,
        922337203685478ll, LLONG_MAX, LLONG_MIN)
    FROM(UI8, ULONG64, "%llu", in, 0, 1, 255, UINT_MAX, UINT_MAX + 1ull, LLONG_MAX, LLONG_MAX + 1ull, ULLONG_MAX)
    FROM(R4, FLOAT, "%.9g", in, 0, 1, -1, 0.1f, 0.5f, 1.5f, 2.5f, -0.5f, -1.5f, 127.5f, -128.5f, 255.5f, 1048576.0f,
        1e10f, 1234567.9f, FLT_MAX, -FLT_MAX)
    FROM(R8, DOUBLE, "%.17g", in, 0, 1, -1, 0.1, 0.5, 1.5, 2.5, -0.5, -1.5, -2.5, 127.4, 127.5, -128.5, -128.6, 254.5,
        255.5, 32767.5, -32768.5, 65534.5, 65535.5, 2147483647.4, 2147483647.5, -2147483648.5, 4294967295.4, 4294967295.5,
        0.00015, 1.234567890123, 1e-20, 1e15, 8e28, 1e300)
    { CY v[] = {cy(0), cy(1), cy(4999), cy(5000), cy(5001), cy(15000), cy(25000), cy(-15000),
          cy(12345678), cy(1275000), cy(2555000), cy(LLONG_MAX), cy(LLONG_MIN)};
      for (unsigned i = 0; i < sizeof v / sizeof *v; i++) {
          CY in = v[i]; printf("Cy %lld:", in.int64); TYPES(ONE, Cy) printf("\n"); } }
    FROM(Date, DATE, "%.17g", in, 0, 1, -1, 0.5, 1.5, -1.25, 36526, 36526.75, 2958465, -657434)
    FROM(Bool, VARIANT_BOOL, "%d", in, 0, -1)
    { DECIMAL v[] = {dec(0, 0, 0, 0), dec(0, 0, 0, 1), dec(1, 0, 0, 1), dec(0, 1, 0, 5), dec(0, 1, 0, 15), dec(0, 1, 0, 25),
          dec(1, 1, 0, 5), dec(1, 1, 0, 15), dec(0, 2, 0, 12750), dec(0, 5, 0, 5), dec(0, 5, 0, 15),
          dec(0, 10, 0, 12345678901234567ull), dec(0, 0, 0, ULLONG_MAX), dec(0, 0, 1, 0),
          dec(0, 0, 0xffffffff, ULLONG_MAX)};
      for (unsigned i = 0; i < sizeof v / sizeof *v; i++) {
          DECIMAL *in = &v[i]; printf("Dec %s%lx:%llx/%u:", in->sign ? "-" : "", (unsigned long)in->Hi32, in->Lo64, in->scale);
          TYPES(ONE, Dec) printf("\n"); } }
}

#define US 0x409
#define PLAIN LOCALE_NOUSEROVERRIDE

#define PARSE(T, t, S) { t out; memset(&out, 0, sizeof out); HRESULT hr = Var##T##FromStr((LPOLESTR)in, US, PLAIN, &out); \
    show(#T, hr, &out, sizeof out); }

static void strings(void) {
    static const WCHAR *const values[] = {L"0", L"12", L"-12", L"  12  ", L"+7", L"12-", L"(12)", L"$12", L"-$1.50", L"($1,234.5)",
        L"1,234,567", L"12,34", L".5", L"5.", L"0.5", L"1.5", L"2.5", L"1e3", L"1E-3", L"1e+2", L"1.25e1", L"12e", L"&H10", L"&O17", L"&o7", L"&H", L"&HG", L"127.5", L"128", L"-129", L"255.4", L"256", L"65536", L"2147483648",
        L"4294967296", L"18446744073709551615", L"1e309", L"", L" ", L"abc", L"12abc", L"1 2",
        L"- 5", L"--5", L"0x10", L"1..2", L"$", L"-", L"True", L"false", L"#TRUE#", L"#FALSE#", L"Yes"};
    for (unsigned i = 0; i < sizeof values / sizeof *values; i++) {
        const WCHAR *in = values[i];
        printf("Str [%ls]:", in);
        PARSE(I1, CHAR, 0) PARSE(UI1, BYTE, 0) PARSE(I2, SHORT, 0) PARSE(UI2, USHORT, 0) PARSE(I4, LONG, 0) PARSE(UI4, ULONG, 0)
        PARSE(I8, LONG64, 0) PARSE(UI8, ULONG64, 0) PARSE(R4, FLOAT, 0) PARSE(R8, DOUBLE, 0) if (*in != '&') PARSE(Cy, CY, 0)
        PARSE(Bool, VARIANT_BOOL, 0) PARSE(Dec, DECIMAL, 0)
        printf("\n");
    }
}

static void dates(void) {
    static const WCHAR *const values[] = {L"1/2/2000", L"1/2/2000 3:04:05 PM", L"3:04:05 PM 1/2/2000", L"2000-01-02", L"2000/1/2",
        L"1-2-2000", L"January 2, 2000", L"2 January 2000", L"Jan 2, 2000", L"2-Jan-2000", L"31/1/2000",
        L"2/30/2000", L"13/13/2000", L"12:30", L"12:30 AM", L"12:30:45", L"0:00", L"23:59:59", L"24:00", L"11 PM", L"1/2/30",
        L"1/2/70", L"1/1/100", L"12/31/9999", L"12/30/1899", L"12/29/1899 6:00", L"Foo 2, 2000", L"1/2/", L"12:", L"January 2000"};
    for (unsigned i = 0; i < sizeof values / sizeof *values; i++) {
        DATE d = 0, t = 0, day = 0;
        HRESULT hr = VarDateFromStr((LPOLESTR)values[i], US, PLAIN, &d);
        printf("DateFromStr [%ls]:", values[i]);
        show("date", hr, &d, 8);
        hr = VarDateFromStr((LPOLESTR)values[i], US, PLAIN | VAR_TIMEVALUEONLY, &t);
        show("time-only", hr, &t, 8);
        hr = VarDateFromStr((LPOLESTR)values[i], US, PLAIN | VAR_DATEVALUEONLY, &day);
        show("date-only", hr, &day, 8);
        printf("\n");
    }
}

static void text(const char *what, HRESULT hr, BSTR s) {
    if (hr == S_OK) printf("%s: [%ls] %u\n", what, s, SysStringLen(s));
    else printf("%s: %s\n", what, hr_name(hr));
    SysFreeString(s);
}

#define TEXT_OF(S, s, ...) { static const s values[] = {__VA_ARGS__}; \
    for (unsigned i = 0; i < sizeof values / sizeof *values; i++) { \
        BSTR b = NULL; HRESULT hr = VarBstrFrom##S(values[i], US, PLAIN, &b); text("BstrFrom" #S, hr, b); } }

static void texts(void) {
    TEXT_OF(I1, CHAR, 0, 127, -128)
    TEXT_OF(UI1, BYTE, 0, 255)
    TEXT_OF(I2, SHORT, 0, 32767, -32768)
    TEXT_OF(UI2, USHORT, 0, 65535)
    TEXT_OF(I4, LONG, 0, -1, LONG_MAX, LONG_MIN)
    TEXT_OF(UI4, ULONG, 0, ULONG_MAX)
    TEXT_OF(I8, LONG64, 0, LLONG_MAX, LLONG_MIN)
    TEXT_OF(UI8, ULONG64, 0, ULLONG_MAX)
    TEXT_OF(R4, FLOAT, 0, 1, -1.5f, 0.1f, 1234567, 12345678, 1e-5f, 1e10f, 3.4e38f)
    TEXT_OF(R8, DOUBLE, 0, 1, -1.5, 0.1, 1.0 / 3, 123456789012345.0, 1234567890123456.0, 0.0001, 0.00001, 1e14, 1e15, 1e16, 1e-300, 1e300)
    TEXT_OF(Bool, VARIANT_BOOL, 0, -1, 1)
    TEXT_OF(Date, DATE, 0, 0.5, 1, 36526, 36526.75, 36526.123456, -1, -1.25, 2958465.99998, 3e6)
    LONG64 money[] = {0, 1, 10000, 12345678, -15000, 12340000, LLONG_MAX, LLONG_MIN};
    for (int i = 0; i < 8; i++) { BSTR b = NULL; HRESULT hr = VarBstrFromCy(cy(money[i]), US, PLAIN, &b); text("BstrFromCy", hr, b); }
    DECIMAL v[] = {dec(0, 0, 0, 0), dec(1, 1, 0, 15), dec(0, 28, 0, 1), dec(0, 3, 0, 1500), dec(0, 0, 0xffffffff, ULLONG_MAX),
        dec(1, 28, 0xffffffff, ULLONG_MAX)};
    for (int i = 0; i < 6; i++) { BSTR b = NULL; HRESULT hr = VarBstrFromDec(&v[i], US, PLAIN, &b); text("BstrFromDec", hr, b); }
    static const DWORD flags[] = {VAR_TIMEVALUEONLY, VAR_DATEVALUEONLY};
    for (int i = 0; i < 2; i++) {
        BSTR b = NULL;
        HRESULT hr = VarBstrFromDate(36526.75, US, PLAIN | flags[i], &b);
        text(i ? "BstrFromDate date" : "BstrFromDate time", hr, b);
    }
}

// An object whose default property is a VARIANT the program sets.
static VARIANT property;
static HRESULT answer;
static HRESULT WINAPI d_qi(IDispatch *d, REFIID iid, void **out) { *out = d; return S_OK; }
static ULONG WINAPI d_ref(IDispatch *d) { return 2; }
static HRESULT WINAPI d_count(IDispatch *d, UINT *n) { *n = 0; return S_OK; }
static HRESULT WINAPI d_info(IDispatch *d, UINT i, LCID l, ITypeInfo **t) { return E_NOTIMPL; }
static HRESULT WINAPI d_ids(IDispatch *d, REFIID iid, LPOLESTR *names, UINT n, LCID l, DISPID *ids) { return DISP_E_UNKNOWNNAME; }
static HRESULT WINAPI d_invoke(IDispatch *d, DISPID id, REFIID iid, LCID lcid, WORD flags, DISPPARAMS *p, VARIANT *r, EXCEPINFO *e, UINT *a) {
    // 32-bit Windows gives a VARIANT with nothing said in it (native run r2).
    VariantInit(r);
    printf(" (id %ld lcid %lx get %d args %u)", (long)id, (unsigned long)lcid, (flags & DISPATCH_PROPERTYGET) != 0, p ? p->cArgs : 0);
    return answer != S_OK ? answer : VariantCopy(r, &property);
}
static IDispatchVtbl d_vtbl = {d_qi, d_ref, d_ref, d_count, d_info, d_ids, d_invoke};
static IDispatch object = {&d_vtbl};

#define ASK(T, t, S) { t out; memset(&out, 0, sizeof out); HRESULT hr = Var##T##FromDisp(&object, US, &out); \
    show(#T, hr, &out, sizeof out); }

static void objects(void) {
    static const VARTYPE types[] = {VT_I4, VT_BSTR, VT_R8, VT_EMPTY, VT_NULL};
    for (int i = 0; i < 6; i++) {
        VariantInit(&property);
        answer = S_OK;
        if (i < 5) V_VT(&property) = types[i];
        else answer = DISP_E_MEMBERNOTFOUND;
        if (i == 0) V_I4(&property) = 42;
        if (i == 1) V_BSTR(&property) = SysAllocString(L"17");
        if (i == 2) V_R8(&property) = 2.5;
        printf("Disp %d:", i);
        TYPES(ASK, 0)
        BSTR b = NULL;
        HRESULT hr = VarBstrFromDisp(&object, US, PLAIN, &b);
        printf(" Bstr=%s[%ls]\n", hr_name(hr), b ? b : L"");
        SysFreeString(b);
        VariantClear(&property);
    }
}

int main(void) {
    numbers();
    strings();
    dates();
    texts();
    objects();
    return 0;
}
