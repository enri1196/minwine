// level: crt
// link: ole32 oleaut32 uuid
//
// M11, D1487, observation only: what PropVariantCopy makes of a BSTR that has
// a NUL in it or an odd count of bytes, and what PropVariantCopy,
// PropVariantClear and FreePropVariantArray do with a type they do not know.
// It prints counts, bytes, answers and types.
#include "m11_b_p14.h"
#include <oleauto.h>
#include <propidl.h>

static void bytes(const void *p, UINT n) {
    for (UINT i = 0; i < n; i++) printf(" %02x", ((const BYTE *)p)[i]);
}
/// A BSTR's count and its bytes, with the four behind a whole unit.
static void show(const char *what, HRESULT hr, VARTYPE vt, BSTR from, BSTR b) {
    printf("%s: %08lx, type %04x, ", what, (unsigned long)hr, vt);
    if (!b) {
        puts("NULL");
        return;
    }
    const UINT n = SysStringByteLen(b);
    printf("%s, %u units, %u bytes:", b == from ? "the same" : "another", SysStringLen(b), n);
    bytes(b, n < 64 ? ((n + 1) & ~1u) + 2 : 0);
    puts("");
}

static const char *const names[] = {"nul-inside", "nul-first", "nul-last", "odd-1", "odd-5", "odd-nul-inside", "even-bytes",
                                    "empty", "plain", "null"};
enum { TEXTS = sizeof names / sizeof *names };
static BSTR text(int i) {
    switch (i) {
    case 0: return SysAllocStringLen(L"a\0b", 3);
    case 1: return SysAllocStringLen(L"\0ab", 3);
    case 2: return SysAllocStringLen(L"ab\0", 3);
    case 3: return SysAllocStringByteLen("a", 1);
    case 4: return SysAllocStringByteLen("abcde", 5);
    case 5: return SysAllocStringByteLen("ab\0\0cde", 7);
    case 6: return SysAllocStringByteLen("ab\0\0cd", 6);
    case 7: return SysAllocStringLen(L"", 0);
    case 8: return SysAllocString(L"plain");
    default: return NULL;
    }
}
/// Filled, so that what a call leaves is seen.
static void fill(PROPVARIANT *v) { memset(v, 0xCC, sizeof *v); }

static void one_text(void) {
    for (int i = 0; i < TEXTS; i++) {
        PROPVARIANT s, d;
        PropVariantInit(&s);
        s.vt = VT_BSTR, s.bstrVal = text(i);
        fill(&d);
        HRESULT hr = PropVariantCopy(&d, &s);
        printf("%s ", names[i]);
        show("source", 0, s.vt, NULL, s.bstrVal);
        show("  copy", hr, d.vt, s.bstrVal, d.bstrVal);
        VARIANT v, w;
        VariantInit(&v), VariantInit(&w);
        v.vt = VT_BSTR, v.bstrVal = s.bstrVal;
        hr = VariantCopy(&w, &v);
        show("  VariantCopy", hr, w.vt, s.bstrVal, w.bstrVal);
    }
}
static void vector_of_texts(void) {
    PROPVARIANT s, d;
    PropVariantInit(&s);
    s.vt = VT_VECTOR | VT_BSTR;
    s.cabstr.cElems = TEXTS;
    s.cabstr.pElems = CoTaskMemAlloc(TEXTS * sizeof(BSTR));
    for (int i = 0; i < TEXTS; i++) s.cabstr.pElems[i] = text(i);
    fill(&d);
    HRESULT hr = PropVariantCopy(&d, &s);
    printf("vector: %08lx, type %04x, %lu\n", (unsigned long)hr, d.vt, (unsigned long)d.cabstr.cElems);
    for (int i = 0; hr == S_OK && i < TEXTS; i++) show(names[i], 0, 0, s.cabstr.pElems[i], d.cabstr.pElems[i]);
}
/// A vector of `n` PROPVARIANTs that hold the texts from `first`.
static PROPVARIANT nested(int first, int n) {
    PROPVARIANT s;
    PropVariantInit(&s);
    s.vt = VT_VECTOR | VT_VARIANT;
    s.capropvar.cElems = n;
    s.capropvar.pElems = CoTaskMemAlloc(n * sizeof(PROPVARIANT));
    for (int i = 0; i < n; i++) {
        PropVariantInit(&s.capropvar.pElems[i]);
        s.capropvar.pElems[i].vt = VT_BSTR, s.capropvar.pElems[i].bstrVal = text(first + i);
    }
    return s;
}
static void vector_of_variants(void) {
    PROPVARIANT s = nested(0, TEXTS), d;
    fill(&d);
    HRESULT hr = PropVariantCopy(&d, &s);
    printf("variants: %08lx, type %04x, %lu\n", (unsigned long)hr, d.vt, (unsigned long)d.capropvar.cElems);
    for (int i = 0; hr == S_OK && i < TEXTS; i++)
        show(names[i], 0, d.capropvar.pElems[i].vt, s.capropvar.pElems[i].bstrVal, d.capropvar.pElems[i].bstrVal);
    // Two deep.
    PROPVARIANT outer;
    PropVariantInit(&outer);
    outer.vt = VT_VECTOR | VT_VARIANT, outer.capropvar.cElems = 1, outer.capropvar.pElems = &s;
    fill(&d);
    hr = PropVariantCopy(&d, &outer);
    printf("two-deep: %08lx, type %04x\n", (unsigned long)hr, d.vt);
    if (hr == S_OK)
        show("two-deep nul-inside", 0, d.capropvar.pElems[0].vt, NULL,
             d.capropvar.pElems[0].capropvar.pElems[0].bstrVal);
}

/// What is there of a destination that was full of 0xCC.
static const char *left(const PROPVARIANT *d) {
    int kept = 1, zero = 1;
    for (size_t i = 0; i < sizeof *d; i++) kept &= ((BYTE *)d)[i] == 0xCC, zero &= ((BYTE *)d)[i] == 0;
    return kept ? "as it was" : zero ? "zero" : "written";
}
static void unknown_type(void) {
    static const VARTYPE types[] = {0x7FFF, 15, 26, 74, 0x0FFF, VT_VECTOR | VT_UNKNOWN, VT_VECTOR | 15, VT_ARRAY | VT_LPWSTR,
                                    VT_ARRAY | VT_VECTOR | VT_I4, VT_VARIANT, VT_RESERVED | VT_I4, VT_VOID, VT_HRESULT, VT_PTR,
                                    VT_SAFEARRAY, VT_USERDEFINED, VT_RECORD, VT_INT_PTR, VT_VECTOR | VT_DECIMAL};
    for (size_t i = 0; i < sizeof types / sizeof *types; i++) {
        PROPVARIANT s, d;
        PropVariantInit(&s);
        s.vt = types[i], s.wReserved1 = 1, s.wReserved2 = 2, s.wReserved3 = 3;
        fill(&d);
        HRESULT hr = PropVariantCopy(&d, &s);
        printf("type %04x: copy %08lx, %s;", types[i], (unsigned long)hr, left(&d));
        hr = PropVariantClear(&s);
        printf(" clear %08lx, type %04x, reserved %u %u %u\n", (unsigned long)hr, s.vt, s.wReserved1, s.wReserved2,
               s.wReserved3);
    }
}
static void unknown_type_with_a_value(void) {
    PROPVARIANT s;
    PropVariantInit(&s);
    s.vt = 0x7FFF, s.uhVal.QuadPart = 0x1122334455667788ull;
    HRESULT hr = PropVariantClear(&s);
    printf("clear: %08lx, type %04x, value:", (unsigned long)hr, s.vt);
    bytes(&s.uhVal, 8);
    puts("");
    // FreePropVariantArray, the unknown one in the middle.
    PROPVARIANT a[3];
    for (int i = 0; i < 3; i++) PropVariantInit(&a[i]), a[i].vt = VT_I4, a[i].lVal = 5;
    a[1].vt = 0x7FFF;
    hr = FreePropVariantArray(3, a);
    printf("array: %08lx, types %04x %04x %04x, values %ld %ld %ld\n", (unsigned long)hr, a[0].vt, a[1].vt, a[2].vt,
           a[0].lVal, a[1].lVal, a[2].lVal);
}
static void unknown_type_in_a_vector(void) {
    for (int at = 0; at < 3; at++) {
        PROPVARIANT s = nested(6, 3), d;
        PROPVARIANT *e = s.capropvar.pElems;
        // An object tells whether the copies before the unknown one are undone.
        IStream *stream = NULL;
        CreateStreamOnHGlobal(NULL, TRUE, &stream);
        for (int i = 0; i < 3; i++) {
            if (i == at)
                e[i].vt = 0x7FFF;
            else
                e[i].vt = VT_UNKNOWN, e[i].punkVal = (IUnknown *)stream, IStream_AddRef(stream);
        }
        fill(&d);
        HRESULT hr = PropVariantCopy(&d, &s);
        printf("unknown at %d: copy %08lx, %s, references %lu;", at, (unsigned long)hr, left(&d), refs(stream));
        hr = PropVariantClear(&s);
        printf(" clear %08lx, type %04x, references %lu\n", (unsigned long)hr, s.vt, refs(stream));
    }
}
/// What a small value's copy holds beside the value.
static void rest_of_the_value(void) {
    static const VARTYPE types[] = {VT_EMPTY, VT_NULL, VT_I2, VT_I4, VT_BOOL, VT_I8, VT_DECIMAL};
    for (size_t i = 0; i < sizeof types / sizeof *types; i++) {
        PROPVARIANT s, d;
        for (size_t k = 0; k < sizeof s; k++) ((BYTE *)&s)[k] = (BYTE)(0x10 + k);
        s.vt = types[i];
        fill(&d);
        HRESULT hr = PropVariantCopy(&d, &s);
        printf("whole %04x: %08lx,", types[i], (unsigned long)hr);
        bytes(&d, sizeof d);
        puts("");
    }
}
static void nothing_there(void) {
    PROPVARIANT s, d;
    static const VARTYPE types[] = {VT_LPSTR, VT_LPWSTR, VT_CLSID, VT_UNKNOWN, VT_CF, VT_STREAM, VT_BYREF | VT_I4,
                                    VT_ARRAY | VT_I4, VT_VERSIONED_STREAM};
    for (size_t i = 0; i < sizeof types / sizeof *types; i++) {
        PropVariantInit(&s), s.vt = types[i];
        fill(&d);
        HRESULT hr = PropVariantCopy(&d, &s);
        printf("NULL %04x: %08lx, type %04x, %s\n", types[i], (unsigned long)hr, d.vt, left(&d));
    }
    PropVariantInit(&s), s.vt = VT_BLOB, s.blob.cbSize = 5;
    fill(&d);
    HRESULT hr = PropVariantCopy(&d, &s);
    printf("NULL blob of 5: %08lx, type %04x, %s\n", (unsigned long)hr, d.vt, left(&d));
    printf("  %lu, %s\n", (unsigned long)d.blob.cbSize, d.blob.pBlobData ? "a block" : "NULL");
}
static void empty_ones(void) {
    static BYTE some[8];
    PROPVARIANT s, d;
    PropVariantInit(&s), s.vt = VT_BLOB, s.blob.pBlobData = some;
    fill(&d);
    HRESULT hr = PropVariantCopy(&d, &s);
    printf("blob of 0: %08lx, %lu, %s\n", (unsigned long)hr, (unsigned long)d.blob.cbSize, d.blob.pBlobData ? "a block" : "NULL");
    PropVariantInit(&s), s.vt = VT_VECTOR | VT_I4, s.cal.pElems = (LONG *)some;
    fill(&d);
    hr = PropVariantCopy(&d, &s);
    printf("vector of 0: %08lx, %lu, %s\n", (unsigned long)hr, (unsigned long)d.cal.cElems, d.cal.pElems ? "a block" : "NULL");
}
static void vector_without_elements(void) {
    PROPVARIANT s, d;
    PropVariantInit(&s), s.vt = VT_VECTOR | VT_I4, s.cal.cElems = 2;
    fill(&d);
    HRESULT hr = PropVariantCopy(&d, &s);
    printf("NULL vector of 2: %08lx, %s\n", (unsigned long)hr, left(&d));
}

/// Every type once, without a value: the types that answer alike in one line.
static struct { HRESULT copy, clear; char left; } now, before;
static VARTYPE type;
static void one_type(void) {
    PROPVARIANT s, d;
    PropVariantInit(&s), s.vt = type;
    fill(&d);
    now.copy = PropVariantCopy(&d, &s);
    now.left = d.vt == type && now.copy == S_OK ? 'c' : left(&d)[0];
    now.clear = PropVariantClear(&s);
}
static void every_type(void) {
    unsigned first = 0;
    for (unsigned t = 0; t <= 0x10000; t++) {
        now.copy = now.clear = (HRESULT)0xDEAD, now.left = '?';
        if (t < 0x10000) type = (VARTYPE)t, part("one-type", one_type);
        const int same = now.copy == before.copy && now.clear == before.clear && now.left == before.left;
        if (t && !(same && t < 0x10000)) {
            printf("types %04x to %04x: copy %08lx %c, clear %08lx\n", first, t - 1, (unsigned long)before.copy, before.left,
                   (unsigned long)before.clear);
            first = t;
        }
        before = now;
    }
}

int main(void) {
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    part("one-text", one_text);
    part("vector-of-texts", vector_of_texts);
    part("vector-of-variants", vector_of_variants);
    part("unknown-type", unknown_type);
    part("unknown-type-with-a-value", unknown_type_with_a_value);
    part("unknown-type-in-a-vector", unknown_type_in_a_vector);
    part("rest-of-the-value", rest_of_the_value);
    part("nothing-there", nothing_there);
    part("empty-ones", empty_ones);
    part("vector-without-elements", vector_without_elements);
    every_type();
    return 0;
}
