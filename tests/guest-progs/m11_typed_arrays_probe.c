// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1489, observation only: what a crash in a program's string leaves of a
// SAFEARRAY's locks, and what the functions of VARIANTs do with a VARIANT
// inside another one whose type nobody knows. It prints names, counts, answers
// and types. The crashes are meant.
#include "m11_typed.h"
#include <oleauto.h>

/// A crash that belongs to the question.
static void meant(void (*f)(void)) {
    part("(a crash is meant here)", f);
    fails = 0;
}

static SAFEARRAY *array, *second;
static LONG first;
static void *value;
static HRESULT answer;
static void puts_it(void) { answer = SafeArrayPutElement(array, &first, value); }
static void gets_it(void) { answer = SafeArrayGetElement(array, &first, value); }
static void copies_it(void) { answer = SafeArrayCopy(array, &second); }
static void copies_data(void) { answer = SafeArrayCopyData(array, second); }
static void destroys_it(void) { answer = SafeArrayDestroy(array); }
static SAFEARRAY *of_type(VARTYPE t) {
    SAFEARRAYBOUND b = {3, 0};
    return SafeArrayCreate(t, 1, &b);
}
static void crashes_in(const char *what, void (*f)(void)) {
    answer = 0xDEAD;
    printf("%s\n", what);
    meant(f);
    printf("  answer %08lx, %lu locks\n", (unsigned long)answer, (unsigned long)array->cLocks);
    fflush(stdout);
}

/// A BSTR whose text starts in a page and ends in none.
static BSTR past_the_end(void) {
    SYSTEM_INFO i;
    GetSystemInfo(&i);
    BYTE *page = VirtualAlloc(NULL, 2 * i.dwPageSize, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(page, i.dwPageSize, MEM_COMMIT, PAGE_READWRITE);
    BYTE *at = page + i.dwPageSize - 16;
    *(DWORD *)at = 64;
    memcpy(at + 4, L"text", 8);
    return (BSTR)(at + 4);
}
static VARIANT var(VARTYPE t, void *p) {
    VARIANT v;
    VariantInit(&v);
    v.vt = t, v.byref = p;
    return v;
}
static void bad_strings(BSTR bad) {
    VARIANT v = var(VT_BSTR, bad), in = var(VT_BSTR | VT_BYREF, &bad);
    array = of_type(VT_BSTR);
    BSTR old = SysAllocString(L"old");
    SafeArrayPutElement(array, &first, old);
    value = bad;
    crashes_in("put of a bad string", puts_it);
    printf("  the element: %s\n", !((BSTR *)array->pvData)[0] ? "NULL" : !wcscmp(((BSTR *)array->pvData)[0], L"old") ? "the old one" : "another");
    array = of_type(VT_VARIANT);
    value = &v;
    crashes_in("put of a VARIANT with a bad string", puts_it);
    printf("  the element: type %x\n", ((VARIANT *)array->pvData)[0].vt);
    value = &in;
    crashes_in("put of a VARIANT with a reference to one", puts_it);
    array = of_type(VT_BSTR);
    ((BSTR *)array->pvData)[1] = bad;
    second = NULL;
    crashes_in("copy of an array with a bad string", copies_it);
    printf("  a copy: %s\n", second ? "there" : "none");
    second = of_type(VT_BSTR);
    ((BSTR *)second->pvData)[0] = SysAllocString(L"old");
    crashes_in("copy of its data", copies_data);
    printf("  the destination: %lu locks, first %s\n", (unsigned long)second->cLocks, ((BSTR *)second->pvData)[0] ? "there" : "NULL");
    first = 1;
    BSTR out = NULL;
    value = &out;
    crashes_in("get of a bad string", gets_it);
    first = 0;
}
static void strings_nowhere(void) { bad_strings((BSTR)16); }
static void strings_cut(void) { bad_strings(past_the_end()); }
static void bad_places(void) {
    array = of_type(VT_BSTR);
    BSTR word = SysAllocString(L"word");
    SafeArrayPutElement(array, &first, word);
    value = (void *)16;
    crashes_in("get to nowhere", gets_it);
    array = of_type(VT_I4), value = (void *)16;
    crashes_in("get of a number to nowhere", gets_it);
    crashes_in("put of a number from nowhere", puts_it);
    array = of_type(VT_VARIANT), value = (void *)16;
    crashes_in("put of a VARIANT from nowhere", puts_it);
    crashes_in("get of a VARIANT to nowhere", gets_it);
    array = of_type(VT_UNKNOWN), value = (void *)16;
    crashes_in("put of an object that is none", puts_it);
    ((void **)array->pvData)[0] = (void *)16;
    crashes_in("get of an object that is none", gets_it);
    crashes_in("copy with an object that is none", copies_it);
}
/// After a crash in a destroy its memory may be gone: nothing is read.
static void destroys(void) {
    array = of_type(VT_UNKNOWN);
    ((void **)array->pvData)[1] = (void *)16;
    meant(destroys_it);
    puts("destroy of an object that is none: over");
}

static BYTE space[512];
static void inner_type(VARTYPE t) {
    VARIANT in = var(t, space), out = var(VT_EMPTY, NULL), d = var(VT_EMPTY, NULL);
    VARIANT s = var(VT_BYREF | VT_VARIANT, &in);
    HRESULT ind = VariantCopyInd(&d, &s);
    HRESULT change = VariantChangeType(&out, &s, 0, VT_BSTR);
    VARIANT plain = var(VT_EMPTY, NULL), direct = var(VT_EMPTY, NULL), same = var(VT_EMPTY, NULL);
    HRESULT copy = VariantCopy(&plain, &in);
    HRESULT copy_ind = VariantCopyInd(&direct, &in);
    HRESULT to_own = VariantChangeType(&same, &s, 0, t);
    printf("%04x: a VARIANT's %08lx type %x, to text %08lx, to itself %08lx type %x; alone %08lx type %x, its reference %08lx type %x\n",
           t, (unsigned long)ind, d.vt, (unsigned long)change, (unsigned long)to_own, same.vt, (unsigned long)copy, plain.vt,
           (unsigned long)copy_ind, direct.vt);
    fflush(stdout);
}
static VARTYPE asked;
static void asks(void) { inner_type(asked); }
static void inner_types(void) {
    static const VARTYPE t[] = {0,  1,  2,  12, 13,  14,  15,  16,  21,  22,  23,  24,  25,  26,  27,  28,  29,  30,
                                31, 32, 35, 36, 37, 38, 64, 65, 68, 72, 73, 0x0FFF, 0x1003, 0x1008, 0x200F, 0x2018, 0x7FFF, 0x8003, 0xFFFF};
    static const VARTYPE more[] = {0, VT_BYREF, VT_BYREF | VT_ARRAY, VT_VECTOR};
    for (size_t k = 0; k < sizeof more / sizeof *more; k++)
        for (size_t i = 0; i < sizeof t / sizeof *t; i++) {
            // An object or an array of nothing would be a question of its own.
            asked = t[i] | more[k];
            if (asked == VT_UNKNOWN || asked == VT_DISPATCH || asked == VT_BSTR) continue;
            meant(asks);
        }
}
static int level;
static void copies_level(void) {
    VARIANT a = var(VT_BYREF | VT_VARIANT, NULL), b = var(VT_BYREF | VT_VARIANT, &a), c = var(VT_I4, NULL), d = var(VT_EMPTY, NULL);
    c.lVal = 7;
    HRESULT hr = 0xDEAD;
    switch (level) {
    case 0: a.byref = &c, hr = VariantCopyInd(&d, &b); break;
    case 1: a.byref = &a, hr = VariantCopyInd(&d, &a); break;
    case 2: hr = VariantCopyInd(&d, &a); break;
    case 3: a = var(VT_BYREF | VT_I4, NULL), hr = VariantCopyInd(&d, &a); break;
    case 4: a = var(VT_BYREF | VT_BSTR, NULL), hr = VariantCopyInd(&d, &a); break;
    case 5: a.byref = &c, hr = VariantCopyInd(&a, &a), d = a; break;
    case 6: a.byref = &c, hr = VariantChangeType(&a, &a, 0, VT_BSTR), d = a; break;
    case 7: a = var(VT_BYREF | VT_I4, &c.lVal), hr = VariantCopyInd(&a, &a), d = a; break;
    case 8: hr = VariantCopyInd(&d, NULL); break;
    case 9: hr = VariantCopyInd(NULL, &c); break;
    }
    printf("case %d: %08lx type %x\n", level, (unsigned long)hr, d.vt);
}
/// Two levels; itself; no VARIANT; no number; no string; in place three times;
/// no source; no destination.
static void byref_levels(void) {
    for (level = 0; level < 10; level++) meant(copies_level);
}

static BSTR made;
static const WCHAR *source;
static UINT length;
static void makes(void) { made = SysAllocStringLen(source, length); }
static void makes_bytes(void) { made = SysAllocStringByteLen((LPCSTR)source, length); }
static void remakes(void) { answer = SysReAllocStringLen(&made, source, length); }
static void string_sources(void) {
    source = (const WCHAR *)16, length = 4;
    meant(makes);
    meant(makes_bytes);
    made = SysAllocString(L"before");
    meant(remakes);
    printf("remade from nowhere: the string is %s\n", made && !wcscmp(made, L"before") ? "the old one" : made ? "another" : "NULL");
    length = 0;
    made = NULL;
    meant(makes);
    printf("no unit from nowhere: %s, %u bytes\n", made ? "a string" : "none", made ? SysStringByteLen(made) : 0);
}

static const Part parts[] = {
    {"strings-nowhere", strings_nowhere, 0}, {"strings-cut", strings_cut, 0},   {"bad-places", bad_places, 0}, {"destroys", destroys, 0},
    {"inner-types", inner_types, 0},         {"byref-levels", byref_levels, 0}, {"string-sources", string_sources, 0},
};
int main(int argc, char **argv) {
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
}
