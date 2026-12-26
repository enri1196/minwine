// level: crt
// link: ole32 oleaut32
//
// M11, D1318, self-checking: property sets: the names of their streams,
// values of every kind, names, the special properties, sets with streams and
// storages, the document summary's two sets, stand-alone sets in a stream,
// enumerators and damaged input.
#include "m11_b_p14.h"
#include <propidl.h>

static const GUID mine = {0x7d1e4c20, 0x51aa, 0x4f0b, {0x91, 0x22, 0x3c, 0x5d, 0x6e, 0x7f, 0x80, 0x91}};
static const GUID other = {0x7d1e4c21, 0x51aa, 0x4f0b, {0x91, 0x22, 0x3c, 0x5d, 0x6e, 0x7f, 0x80, 0x91}};
static const GUID summary = {0xf29f85e0, 0x4ff9, 0x1068, {0xab, 0x91, 0x08, 0x00, 0x2b, 0x27, 0xb3, 0xd9}};
static const GUID doc_summary = {0xd5cdd502, 0x2e9c, 0x101b, {0x93, 0x97, 0x08, 0x00, 0x2b, 0x2c, 0xf9, 0xae}};
static const GUID user_defined = {0xd5cdd505, 0x2e9c, 0x101b, {0x93, 0x97, 0x08, 0x00, 0x2b, 0x2c, 0xf9, 0xae}};
#define RW (STGM_READWRITE | STGM_SHARE_EXCLUSIVE)
#define RO (STGM_READ | STGM_SHARE_EXCLUSIVE)

static PROPSPEC id(PROPID i) {
    PROPSPEC s = {PRSPEC_PROPID};
    s.propid = i;
    return s;
}
static PROPSPEC name(const WCHAR *n) {
    PROPSPEC s = {PRSPEC_LPWSTR};
    s.lpwstr = (LPOLESTR)n;
    return s;
}
static HRESULT put(IPropertyStorage *p, PROPSPEC s, const PROPVARIANT *v) {
    return IPropertyStorage_WriteMultiple(p, 1, &s, v, 2);
}
static HRESULT get(IPropertyStorage *p, PROPSPEC s, PROPVARIANT *v) {
    return IPropertyStorage_ReadMultiple(p, 1, &s, v);
}

static void names(void) {
    WCHAR n[32];
    GUID g;
    result("name-summary", FmtIdToPropStgName(&summary, n), S_OK);
    check("summary-name", !wcscmp(n, L"\x05SummaryInformation"));
    result("name-doc-summary", FmtIdToPropStgName(&doc_summary, n), S_OK);
    check("doc-summary-name", !wcscmp(n, L"\x05" L"DocumentSummaryInformation"));
    result("name-own", FmtIdToPropStgName(&mine, n), S_OK);
    check("own-name", n[0] == 5 && wcslen(n) == 27);
    result("back", PropStgNameToFmtId(n, &g), S_OK);
    check("same-fmtid", IsEqualGUID(&g, &mine));
    result("no-set-name", PropStgNameToFmtId(L"WordDocument", &g), STG_E_INVALIDNAME);
    result("null-name", FmtIdToPropStgName(&mine, NULL), E_INVALIDARG);
    result("no-name", PropStgNameToFmtId(NULL, &g), E_INVALIDARG);
    result("null-fmtid", PropStgNameToFmtId(n, NULL), E_INVALIDARG);
}

static void values(IPropertySetStorage *sets) {
    IPropertyStorage *p;
    PROPSPEC s[8];
    PROPVARIANT v[8], r[8];
    WCHAR *texts[2] = {(WCHAR *)L"north", (WCHAR *)L"south-west"};
    LONG numbers[3] = {7, -8, 900000};
    CLIPDATA clip;
    SAFEARRAY *a;
    SAFEARRAYBOUND bounds[2] = {{2, 0}, {3, 5}};
    LONG at[2], cell;
    GUID g = other;
    int i;
    result("create", IPropertySetStorage_Create(sets, &mine, NULL, PROPSETFLAG_DEFAULT, RW | STGM_CREATE, &p), S_OK);
    memset(v, 0, sizeof v);
    v[0].vt = VT_I4, v[0].lVal = -1234567;
    v[1].vt = VT_LPWSTR, v[1].pwszVal = (WCHAR *)L"\x03b4 depth";
    v[2].vt = VT_LPSTR, v[2].pszVal = (char *)"plain";
    v[3].vt = VT_FILETIME, v[3].filetime.dwHighDateTime = 0x1da0000, v[3].filetime.dwLowDateTime = 77;
    v[4].vt = VT_R8, v[4].dblVal = 0.125;
    v[5].vt = VT_BSTR, v[5].bstrVal = SysAllocString(L"counted");
    v[6].vt = VT_CLSID, v[6].puuid = &g;
    v[7].vt = VT_BOOL, v[7].boolVal = VARIANT_TRUE;
    for (i = 0; i < 8; i++) s[i] = id(10 + i);
    result("write", IPropertyStorage_WriteMultiple(p, 8, s, v, 2), S_OK);
    SysFreeString(v[5].bstrVal);
    result("read", IPropertyStorage_ReadMultiple(p, 8, s, r), S_OK);
    check("i4", r[0].vt == VT_I4 && r[0].lVal == -1234567);
    check("lpwstr", r[1].vt == VT_LPWSTR && !wcscmp(r[1].pwszVal, L"\x03b4 depth"));
    check("lpstr", r[2].vt == VT_LPSTR && !strcmp(r[2].pszVal, "plain"));
    check("filetime", r[3].vt == VT_FILETIME && r[3].filetime.dwHighDateTime == 0x1da0000 && r[3].filetime.dwLowDateTime == 77);
    check("r8", r[4].vt == VT_R8 && r[4].dblVal == 0.125);
    check("bstr", r[5].vt == VT_BSTR && SysStringLen(r[5].bstrVal) == 7 && !wcscmp(r[5].bstrVal, L"counted"));
    check("clsid", r[6].vt == VT_CLSID && IsEqualGUID(r[6].puuid, &other));
    check("bool", r[7].vt == VT_BOOL && r[7].boolVal == VARIANT_TRUE);
    result("free-array", FreePropVariantArray(8, r), S_OK);
    check("freed", r[1].vt == VT_EMPTY && r[1].pwszVal == NULL);

    memset(v, 0, sizeof v);
    v[0].vt = VT_VECTOR | VT_LPWSTR, v[0].calpwstr.cElems = 2, v[0].calpwstr.pElems = texts;
    v[1].vt = VT_VECTOR | VT_I4, v[1].cal.cElems = 3, v[1].cal.pElems = numbers;
    v[2].vt = VT_BLOB, v[2].blob.cbSize = 5, v[2].blob.pBlobData = (BYTE *)"\1\2\0\4\5";
    clip.cbSize = 4 + 6, clip.ulClipFmt = -1, clip.pClipData = (BYTE *)"\2\0\0\0ab";
    v[3].vt = VT_CF, v[3].pclipdata = &clip;
    a = SafeArrayCreate(VT_I4, 2, bounds);
    for (at[0] = 0; at[0] < 2; at[0]++)
        for (at[1] = 5; at[1] < 8; at[1]++) cell = 10 * at[0] + at[1], SafeArrayPutElement(a, at, &cell);
    v[4].vt = VT_ARRAY | VT_I4, v[4].parray = a;
    for (i = 0; i < 5; i++) s[i] = id(20 + i);
    result("write-lists", IPropertyStorage_WriteMultiple(p, 5, s, v, 2), S_OK);
    SafeArrayDestroy(a);
    IPropertyStorage_Release(p);

    result("open", IPropertySetStorage_Open(sets, &mine, RO, &p), S_OK);
    result("read-lists", IPropertyStorage_ReadMultiple(p, 5, s, r), S_OK);
    check("texts", r[0].vt == (VT_VECTOR | VT_LPWSTR) && r[0].calpwstr.cElems == 2 && !wcscmp(r[0].calpwstr.pElems[1], texts[1]));
    check("numbers", r[1].cal.cElems == 3 && !memcmp(r[1].cal.pElems, numbers, sizeof numbers));
    check("blob", r[2].blob.cbSize == 5 && !memcmp(r[2].blob.pBlobData, "\1\2\0\4\5", 5));
    check("clip", r[3].pclipdata->cbSize == 10 && r[3].pclipdata->ulClipFmt == -1 && !memcmp(r[3].pclipdata->pClipData, "\2\0\0\0ab", 6));
    at[0] = 1, at[1] = 7, cell = 0;
    check("array", r[4].vt == (VT_ARRAY | VT_I4) && SafeArrayGetElement(r[4].parray, at, &cell) == S_OK && cell == 17);
    FreePropVariantArray(5, r);
    result("read-only-write", put(p, id(10), v), STG_E_ACCESSDENIED);
    result("absent", get(p, id(999), r), S_FALSE);
    check("absent-empty", r[0].vt == VT_EMPTY);
    s[0] = id(999), s[1] = id(10);
    result("one-absent", IPropertyStorage_ReadMultiple(p, 2, s, r), S_OK);
    check("one-found", r[0].vt == VT_EMPTY && r[1].vt == VT_I4);
    result("no-specs", IPropertyStorage_ReadMultiple(p, 1, NULL, r), STG_E_INVALIDPARAMETER);
    check("one-reference", IPropertyStorage_Release(p) == 0);
}

static void named(IPropertySetStorage *sets) {
    IPropertyStorage *p;
    PROPVARIANT v, r;
    PROPSPEC s;
    PROPID ids[2];
    WCHAR *out[2], *text = (WCHAR *)L"Width";
    IEnumSTATPROPSTG *e;
    STATPROPSTG row[4];
    STATPROPSETSTG st;
    ULONG n;
    memset(&v, 0, sizeof v);
    result("create-named", IPropertySetStorage_Create(sets, &other, &mine, PROPSETFLAG_DEFAULT, RW, &p), S_OK);
    result("codepage", get(p, id(PID_CODEPAGE), &r), S_OK);
    check("unicode", r.vt == VT_I2 && r.iVal == 1200);
    result("locale", get(p, id(PID_LOCALE), &r), S_OK);
    check("user-locale", r.vt == VT_UI4 && r.ulVal == GetUserDefaultLCID());
    v.vt = VT_UI4, v.ulVal = 0x40c;
    result("set-locale", put(p, id(PID_LOCALE), &v), S_OK);
    v.vt = VT_I4, v.lVal = 640;
    result("write-name", put(p, name(L"width"), &v), S_OK);
    result("read-other-case", get(p, name(L"WIDTH"), &r), S_OK);
    check("by-name", r.vt == VT_I4 && r.lVal == 640);
    result("read-by-id", get(p, id(2), &r), S_OK);
    check("first-id", r.lVal == 640);
    v.vt = VT_UI4, v.ulVal = 0x409;
    result("late-locale", put(p, id(PID_LOCALE), &v), STG_E_INVALIDPARAMETER);
    v.vt = VT_I4, v.lVal = 480;
    s = name(L"height");
    result("first-1", IPropertyStorage_WriteMultiple(p, 1, &s, &v, 1), STG_E_INVALIDPARAMETER);
    result("first-100", IPropertyStorage_WriteMultiple(p, 1, &s, &v, 100), S_OK);
    ids[0] = 100, ids[1] = 5;
    result("read-names", IPropertyStorage_ReadPropertyNames(p, 2, ids, out), S_OK);
    check("name", !wcscmp(out[0], L"height") && out[1] == NULL);
    CoTaskMemFree(out[0]);
    result("no-names", IPropertyStorage_ReadPropertyNames(p, 1, ids + 1, out), S_FALSE);
    ids[0] = 2;
    result("rename", IPropertyStorage_WritePropertyNames(p, 1, ids, (LPOLESTR const *)&text), S_OK);
    result("renamed", IPropertyStorage_ReadPropertyNames(p, 1, ids, out), S_OK);
    check("new-name", !wcscmp(out[0], L"Width"));
    CoTaskMemFree(out[0]);

    result("enum", IPropertyStorage_Enum(p, &e), S_OK);
    result("next", IEnumSTATPROPSTG_Next(e, 4, row, &n), S_FALSE);
    check("rows", n == 2 && row[0].propid == 2 && row[1].propid == 100 && row[1].vt == VT_I4 && !wcscmp(row[1].lpwstrName, L"height"));
    CoTaskMemFree(row[0].lpwstrName), CoTaskMemFree(row[1].lpwstrName);
    IEnumSTATPROPSTG_Release(e);
    result("stat", IPropertyStorage_Stat(p, &st), S_OK);
    check("stat-set", IsEqualGUID(&st.fmtid, &other) && IsEqualGUID(&st.clsid, &mine) && st.grfFlags == PROPSETFLAG_DEFAULT);
    observe("os-version", st.dwOSVersion);

    s = name(L"Width");
    result("delete", IPropertyStorage_DeleteMultiple(p, 1, &s), S_OK);
    result("deleted", get(p, id(2), &r), S_FALSE);
    result("delete-again", IPropertyStorage_DeleteMultiple(p, 1, &s), S_OK);
    ids[0] = 0;
    result("delete-all-names", IPropertyStorage_DeletePropertyNames(p, 1, ids), S_OK);
    result("nameless", get(p, name(L"height"), &r), S_FALSE);
    result("still-there", get(p, id(100), &r), S_OK);
    v.vt = VT_STREAM, v.pStream = NULL;
    result("stream-in-simple", put(p, id(30), &v), STG_E_PROPSETMISMATCHED);
    v.vt = VT_DISPATCH;
    observe("dispatch", put(p, id(30), &v));
    result("commit", IPropertyStorage_Commit(p, STGC_DEFAULT), S_OK);
    result("revert", IPropertyStorage_Revert(p), S_OK);
    IPropertyStorage_Release(p);
    result("exists", IPropertySetStorage_Create(sets, &other, NULL, 0, RW, &p), STG_E_FILEALREADYEXISTS);
    result("bad-flag", IPropertySetStorage_Create(sets, &other, NULL, 0x100, RW, &p), STG_E_INVALIDFLAG);

    result("ansi", IPropertySetStorage_Create(sets, &other, NULL, PROPSETFLAG_ANSI, RW | STGM_CREATE, &p), S_OK);
    get(p, id(PID_CODEPAGE), &r);
    check("ansi-codepage", (USHORT)r.iVal == GetACP());
    v.vt = VT_LPWSTR, v.pwszVal = (WCHAR *)L"caf\x00e9";
    result("ansi-put", put(p, name(L"drink"), &v), S_OK);
    result("ansi-get", get(p, name(L"Drink"), &r), S_OK);
    check("ansi-text", r.vt == VT_LPWSTR && !wcscmp(r.pwszVal, L"caf\x00e9"));
    PropVariantClear(&r);
    IPropertyStorage_Release(p);
}

static void nonsimple(IPropertySetStorage *sets, IStorage *root) {
    IPropertyStorage *p;
    IStream *t;
    PROPVARIANT v, r;
    char buf[8] = "";
    ULONG n;
    STATPROPSETSTG st[4];
    IEnumSTATPROPSETSTG *e;
    int i, simple = 0, full = 0;
    LARGE_INTEGER zero = {{0}};
    result("nonsimple", IPropertySetStorage_Create(sets, &summary, NULL, PROPSETFLAG_NONSIMPLE, RW, &p), S_OK);
    CreateStreamOnHGlobal(NULL, TRUE, &t);
    IStream_Write(t, "banner", 6, NULL);
    IStream_Seek(t, zero, STREAM_SEEK_SET, NULL);
    memset(&v, 0, sizeof v);
    v.vt = VT_STREAM, v.pStream = t;
    result("put-stream", put(p, id(40), &v), S_OK);
    IStream_Release(t);
    v.vt = VT_STORAGE, v.pStorage = NULL;
    result("put-storage", put(p, id(41), &v), S_OK);
    IPropertyStorage_Release(p);
    result("reopen", IPropertySetStorage_Open(sets, &summary, RW, &p), S_OK);
    result("get-stream", get(p, id(40), &r), S_OK);
    check("stream", r.vt == VT_STREAM && IStream_Read(r.pStream, buf, 8, &n) == S_OK && n == 6 && !memcmp(buf, "banner", 6));
    result("open-twice", get(p, id(40), &v), STG_E_ACCESSDENIED);
    PropVariantClear(&r);
    result("get-storage", get(p, id(41), &r), S_OK);
    check("storage", r.vt == VT_STORAGE && r.pStorage);
    PropVariantClear(&r);
    {
        PROPSPEC s = id(40);
        result("delete-stream", IPropertyStorage_DeleteMultiple(p, 1, &s), S_OK);
        result("no-stream", get(p, id(40), &r), S_FALSE);
    }
    IPropertyStorage_Release(p);

    result("enum-sets", IPropertySetStorage_Enum(sets, &e), S_OK);
    result("next-sets", IEnumSTATPROPSETSTG_Next(e, 4, st, &n), S_FALSE);
    for (i = 0; i < (int)n; i++) {
        simple += IsEqualGUID(&st[i].fmtid, &mine) && !(st[i].grfFlags & PROPSETFLAG_NONSIMPLE);
        full += IsEqualGUID(&st[i].fmtid, &summary) && (st[i].grfFlags & PROPSETFLAG_NONSIMPLE);
    }
    check("sets", n == 3 && simple == 1 && full == 1);
    IEnumSTATPROPSETSTG_Release(e);
    result("delete-set", IPropertySetStorage_Delete(sets, &summary), S_OK);
    result("gone", IPropertySetStorage_Open(sets, &summary, RW, &p), STG_E_FILENOTFOUND);
    (void)root;
}

static void documents(IPropertySetStorage *sets, IStorage *root) {
    IPropertyStorage *p;
    PROPVARIANT v, r;
    IStream *t;
    memset(&v, 0, sizeof v);
    result("create-doc", IPropertySetStorage_Create(sets, &doc_summary, NULL, PROPSETFLAG_ANSI, RW, &p), S_OK);
    v.vt = VT_I4, v.lVal = 3;
    put(p, id(5), &v);
    IPropertyStorage_Release(p);
    result("no-user-defined", IPropertySetStorage_Open(sets, &user_defined, RW, &p), STG_E_FILENOTFOUND);
    result("create-user", IPropertySetStorage_Create(sets, &user_defined, NULL, PROPSETFLAG_ANSI, RW, &p), S_OK);
    v.vt = VT_LPSTR, v.pszVal = (char *)"blue";
    result("put-user", put(p, name(L"Colour"), &v), S_OK);
    IPropertyStorage_Release(p);
    result("open-user", IPropertySetStorage_Open(sets, &user_defined, RO, &p), S_OK);
    result("get-user", get(p, name(L"colour"), &r), S_OK);
    check("user", r.vt == VT_LPSTR && !strcmp(r.pszVal, "blue"));
    PropVariantClear(&r);
    IPropertyStorage_Release(p);
    result("open-doc", IPropertySetStorage_Open(sets, &doc_summary, RO, &p), S_OK);
    result("get-doc", get(p, id(5), &r), S_OK);
    check("doc-kept", r.vt == VT_I4 && r.lVal == 3);
    IPropertyStorage_Release(p);
    result("one-stream", IStorage_OpenStream(root, L"\x05" L"DocumentSummaryInformation", NULL, RO, 0, &t), S_OK);
    IStream_Release(t);
    result("delete-user", IPropertySetStorage_Delete(sets, &user_defined), S_OK);
    result("user-gone", IPropertySetStorage_Open(sets, &user_defined, RW, &p), STG_E_FILENOTFOUND);
    result("doc-stays", IPropertySetStorage_Open(sets, &doc_summary, RO, &p), S_OK);
    IPropertyStorage_Release(p);
}

static void alone(void) {
    IStream *t;
    IPropertyStorage *p;
    PROPVARIANT v, r;
    LARGE_INTEGER at = {{0}};
    ULARGE_INTEGER size = {{0}};
    STATSTG st;
    BYTE byte;
    int cut, bad = 0;
    memset(&v, 0, sizeof v);
    CreateStreamOnHGlobal(NULL, TRUE, &t);
    result("alone", StgCreatePropStg((IUnknown *)t, &mine, NULL, PROPSETFLAG_UNBUFFERED, 0, &p), S_OK);
    v.vt = VT_LPWSTR, v.pwszVal = (WCHAR *)L"sheet";
    result("alone-put", put(p, name(L"title"), &v), S_OK);
    IStream_Seek(t, at, STREAM_SEEK_SET, NULL);
    IStream_Read(t, &byte, 1, NULL);
    check("byte-order", byte == 0xFE);
    IPropertyStorage_Release(p);
    result("alone-open", StgOpenPropStg((IUnknown *)t, &mine, 0, 0, &p), S_OK);
    result("alone-get", get(p, name(L"title"), &r), S_OK);
    check("alone-text", !wcscmp(r.pwszVal, L"sheet"));
    PropVariantClear(&r);
    IPropertyStorage_Release(p);
    result("reserved", StgOpenPropStg((IUnknown *)t, &mine, 0, 1, &p), E_INVALIDARG);
    result("not-a-storage", StgOpenPropStg((IUnknown *)t, &mine, PROPSETFLAG_NONSIMPLE, 0, &p), E_NOINTERFACE);
    // Every shorter stream is refused, none crashes.
    IStream_Stat(t, &st, STATFLAG_NONAME);
    for (cut = (int)st.cbSize.QuadPart - 4; cut >= 0; cut -= 4) {
        size.QuadPart = cut;
        IStream_SetSize(t, size);
        if (SUCCEEDED(StgOpenPropStg((IUnknown *)t, &mine, 0, 0, &p))) IPropertyStorage_Release(p), bad++;
    }
    check("truncated", !bad);
    IStream_Release(t);
}

typedef void *(WINAPI *to_property)(const PROPVARIANT *, USHORT, void *, ULONG *, PROPID, BOOLEAN, ULONG *);

static void serialized(void) {
    to_property f = (to_property)(void *)GetProcAddress(GetModuleHandleW(L"ole32"), "StgConvertVariantToProperty");
    PROPVARIANT v;
    BYTE b[64];
    ULONG n = sizeof b;
    static const BYTE want[] = {VT_LPWSTR, 0, 0, 0, 3, 0, 0, 0, 'h', 0, 'i', 0, 0, 0, 0, 0};
    memset(&v, 0, sizeof v);
    v.vt = VT_LPWSTR, v.pwszVal = (WCHAR *)L"hi";
    check("serialize", f && f(&v, 1200, b, &n, 2, FALSE, NULL) == b);
    check("serialized", n == sizeof want && !memcmp(b, want, sizeof want));
    n = 0;
    check("size-only", f && f(&v, 1200, NULL, &n, 2, FALSE, NULL) == NULL && n == sizeof want);
}

/// The names of the elements in `s`, in the file's order.
static void names_in(IStorage *s, WCHAR *to) {
    IEnumSTATSTG *e;
    STATSTG st;
    *to = 0;
    IStorage_EnumElements(s, 0, NULL, 0, &e);
    while (IEnumSTATSTG_Next(e, 1, &st, NULL) == S_OK) {
        swprintf(to + wcslen(to), 40, L"%ls:%u ", st.pwcsName, (unsigned)st.cbSize.QuadPart);
        CoTaskMemFree(st.pwcsName);
    }
    IEnumSTATSTG_Release(e);
}

/// Calls that fail change nothing.
static void refused(void) {
    IStorage *root, *inner;
    IPropertySetStorage *sets;
    IPropertyStorage *p;
    IStream *t;
    PROPVARIANT v[2], r;
    PROPSPEC s[2];
    WCHAR before[256], after[256], name[32];
    char buf[8] = "";
    ULONG n = 0;
    LARGE_INTEGER zero = {{0}};
    result("refused-root", StgCreateDocfile(NULL, RW | STGM_CREATE | STGM_DELETEONRELEASE, 0, &root), S_OK);
    IStorage_QueryInterface(root, &IID_IPropertySetStorage, (void **)&sets);
    // Modes other than STGM_READWRITE: the error is known only from Wine.
    result("create-to-read", IPropertySetStorage_Create(sets, &mine, NULL, 0, RO | STGM_CREATE, &p), STG_E_INVALIDFLAG);
    result("create-to-write", IPropertySetStorage_Create(sets, &mine, NULL, 0, STGM_WRITE | STGM_SHARE_EXCLUSIVE | STGM_CREATE, &p),
           STG_E_INVALIDFLAG);
    names_in(root, after);
    check("nothing-made", !after[0]);
    result("make-set", IPropertySetStorage_Create(sets, &mine, NULL, 0, RW, &p), S_OK);
    memset(v, 0, sizeof v);
    v[0].vt = VT_I4, v[0].lVal = 11;
    put(p, id(7), v);
    // A counted text with a NUL in it.
    v[0].vt = VT_BSTR, v[0].bstrVal = SysAllocStringLen(L"ab\0cd", 5);
    result("put-inner-nul", put(p, id(8), v), S_OK);
    SysFreeString(v[0].bstrVal);
    IPropertyStorage_Release(p);
    names_in(root, before);
    result("open-to-write", IPropertySetStorage_Open(sets, &mine, STGM_WRITE | STGM_SHARE_EXCLUSIVE, &p), STG_E_INVALIDFLAG);
    result("again-to-read", IPropertySetStorage_Create(sets, &mine, NULL, 0, RO | STGM_CREATE, &p), STG_E_INVALIDFLAG);
    names_in(root, after);
    check("set-kept", !wcscmp(before, after));
    result("open-kept", IPropertySetStorage_Open(sets, &mine, RO, &p), S_OK);
    check("value-kept", get(p, id(7), &r) == S_OK && r.vt == VT_I4 && r.lVal == 11);
    result("get-inner-nul", get(p, id(8), &r), S_OK);
    check("inner-nul", r.vt == VT_BSTR && SysStringLen(r.bstrVal) == 5 && !memcmp(r.bstrVal, L"ab\0cd", 10));
    PropVariantClear(&r);
    IPropertyStorage_Release(p);

    // A write whose second value is refused leaves the stream of the first.
    result("make-full-set", IPropertySetStorage_Create(sets, &other, NULL, PROPSETFLAG_NONSIMPLE, RW, &p), S_OK);
    CreateStreamOnHGlobal(NULL, TRUE, &t);
    IStream_Write(t, "banner", 6, NULL);
    IStream_Seek(t, zero, STREAM_SEEK_SET, NULL);
    v[0].vt = VT_STREAM, v[0].pStream = t;
    result("put-stream", put(p, id(40), v), S_OK);
    IStream_Release(t);
    CreateStreamOnHGlobal(NULL, TRUE, &t);
    IStream_Write(t, "other", 5, NULL);
    IStream_Seek(t, zero, STREAM_SEEK_SET, NULL);
    v[0].pStream = t, v[1].vt = VT_DISPATCH, v[1].pdispVal = NULL;
    s[0] = id(40), s[1] = id(41);
    check("second-refused", FAILED(IPropertyStorage_WriteMultiple(p, 2, s, v, 2)));
    s[0] = id(42);
    check("new-one-refused", FAILED(IPropertyStorage_WriteMultiple(p, 2, s, v, 2)));
    IStream_Release(t);
    result("get-old-stream", get(p, id(40), &r), S_OK);
    check("old-stream", r.vt == VT_STREAM && IStream_Read(r.pStream, buf, 8, &n) == S_OK && n == 6 && !memcmp(buf, "banner", 6));
    PropVariantClear(&r);
    IPropertyStorage_Release(p);
    FmtIdToPropStgName(&other, name);
    result("open-storage", IStorage_OpenStorage(root, name, NULL, RO, NULL, 0, &inner), S_OK);
    names_in(inner, after);
    check("no-leftovers", !wcsstr(after, L"~") && !wcsstr(after, L"prop42") && wcsstr(after, L"prop40:6"));
    IStorage_Release(inner);
    IPropertySetStorage_Release(sets);
    check("refused-root-released", IStorage_Release(root) == 0);
}

int main(void) {
    IStorage *root;
    IPropertySetStorage *sets, *over;
    CoInitialize(NULL);
    names();
    result("root", StgCreateDocfile(NULL, RW | STGM_CREATE | STGM_DELETEONRELEASE, 0, &root), S_OK);
    result("sets-interface", IStorage_QueryInterface(root, &IID_IPropertySetStorage, (void **)&sets), S_OK);
    values(sets);
    named(sets);
    nonsimple(sets, root);
    documents(sets, root);
    result("over-storage", StgCreatePropSetStg(root, 0, &over), S_OK);
    {
        IPropertyStorage *p;
        result("over-open", IPropertySetStorage_Open(over, &mine, RO, &p), S_OK);
        IPropertyStorage_Release(p);
    }
    IPropertySetStorage_Release(over);
    result("over-nothing", StgCreatePropSetStg(NULL, 0, &over), E_INVALIDARG);
    IPropertySetStorage_Release(sets);
    check("root-released", IStorage_Release(root) == 0);
    alone();
    refused();
    serialized();
    CoUninitialize();
    return finish();
}
