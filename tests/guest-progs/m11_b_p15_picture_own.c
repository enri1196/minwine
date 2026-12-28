// level: crt
// link: oleaut32 ole32 uuid gdi32 user32
//
// M11, P15 (D1320): the standard picture where Learn's text and Wine differ,
// or Wine stops: errors of IPicture and of the functions that load a picture,
// the original file, palettes, icon and cursor files as they are saved, files
// on disk and damaged ones. In native
// run r2 (52106714478) Windows faulted in this program before it had
// written a line. Native runs D24 (52278536349) and D25 (52299831369) have all of
// it, and what is here is what they answered (D1491). With an argument it checks
// what is minwine's own as well.
#include "m11_b_p15_check.h"
static int by_us;

#pragma pack(push, 1)
static const struct {
    BITMAPFILEHEADER f;
    BITMAPINFOHEADER i;
    BYTE bits[24];
} bmp = {{0x4D42, 78, 0, 0, 54}, {40, 3, 2, 1, 24, 0, 24, 2835, 2835, 0, 0},
         {1, 2, 3, 40, 50, 60, 0xFF, 0, 0, 0, 0, 0, 10, 11, 12, 0, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0}};
// Two images of one icon: 8x8 of one colour each.
typedef struct {
    BITMAPINFOHEADER i;
    BYTE bits[8 * 24], mask[32];
} Image;
typedef struct {
    BYTE w, h, colours, zero;
    WORD x, y;
    DWORD size, at;
} Entry;
static struct {
    WORD reserved, type, count;
    Entry e;
    Image i;
} cursor = {0, 2, 1, {8, 8, 0, 0, 3, 5, sizeof(Image), 22}, {{40, 8, 16, 1, 24, 0, 0, 0, 0, 0, 0}, {0}, {0}}};
#pragma pack(pop)

static void to_start(IStream *s) {
    LARGE_INTEGER zero = {{0}};
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
}

static IStream *stream_of(const void *bytes, ULONG n) {
    IStream *s = NULL;
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    if (n) IStream_Write(s, bytes, n, NULL);
    to_start(s);
    return s;
}

static HRESULT load(const void *bytes, ULONG n, LONG size, BOOL run, IPicture **p) {
    IStream *s = stream_of(bytes, n);
    *p = (IPicture *)s;
    HRESULT hr = OleLoadPicture(s, size, run, &IID_IPicture, (void **)p);
    IStream_Release(s);
    return hr;
}

static int pixels(IPicture *p, LONG w, LONG h) {
    OLE_HANDLE b = 0;
    BITMAP m;
    memset(&m, 0, sizeof m);
    IPicture_get_Handle(p, &b);
    GetObjectW((HANDLE)(LONG_PTR)(LONG)b, sizeof m, &m);
    return m.bmWidth == w && m.bmHeight == h;
}

static void creating(void) {
    IPicture *p = NULL;
    PICTDESC d;
    void *none = &d;
    short type = 0;
    OLE_HANDLE pal = 1;
    LONG n = 0;
    memset(&d, 0, sizeof d);
    d.cbSizeofstruct = sizeof d;
    // Windows faults.
    if (by_us) check_hr("no place", OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, NULL), E_POINTER);
    check_hr("no such interface", OleCreatePictureIndirect(&d, &IID_IStream, FALSE, &none), E_NOINTERFACE);
    check("and nothing either", none == NULL);
    d.picType = 5;
    check_hr("no such type", OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&p), E_UNEXPECTED);
    d.picType = (UINT)PICTYPE_UNINITIALIZED;
    check_hr("none yet is no type to give", OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&p), E_UNEXPECTED);
    check_hr("no description", OleCreatePictureIndirect(NULL, &IID_IPicture, FALSE, (void **)&p), S_OK);
    IPicture_get_Type(p, &type);
    check("is not initialised", type == PICTYPE_UNINITIALIZED);
    check_hr("has no palette", IPicture_get_hPal(p, &pal), E_FAIL);
    // Windows' answers in run D26 (52313319036).
    check_hr("can change", IPicture_PictureChanged(p), S_OK);
    IStream *s = stream_of("", 0);
    check_hr("has no file to save", IPicture_SaveAsFile(p, s, TRUE, &n), S_OK);
    IStream_Release(s);
    IPicture_Release(p);
}

static void errors(void) {
    IPicture *p = NULL;
    OLE_HANDLE pal = 1;
    IUnknown *u = NULL;
    check_hr("loads", load(&bmp, sizeof bmp, 0, FALSE, &p), S_OK);
    check_hr("handle", IPicture_get_Handle(p, NULL), E_POINTER);
    check_hr("palette", IPicture_get_hPal(p, NULL), E_POINTER);
    check_hr("type", IPicture_get_Type(p, NULL), E_POINTER);
    check_hr("width", IPicture_get_Width(p, NULL), E_POINTER);
    check_hr("height", IPicture_get_Height(p, NULL), E_POINTER);
    check_hr("context", IPicture_get_CurDC(p, NULL), E_POINTER);
    check_hr("keep", IPicture_get_KeepOriginalFormat(p, NULL), E_POINTER);
    check_hr("attributes", IPicture_get_Attributes(p, NULL), E_POINTER);
    check_hr("no palette", IPicture_get_hPal(p, &pal), S_OK);
    check("is 0", pal == 0);
    HDC dc = CreateCompatibleDC(NULL);
    check_hr("no width to draw", IPicture_Render(p, dc, 0, 0, 0, 1, 0, 0, 1, 1, NULL), CTL_E_INVALIDPROPERTYVALUE);
    check_hr("no height to draw from", IPicture_Render(p, dc, 0, 0, 1, 1, 0, 0, 1, 0, NULL), CTL_E_INVALIDPROPERTYVALUE);
    static const char garbage[] = "this is no picture of any kind that oleaut32 has";
    IPicture *q = NULL;
    check_hr("no picture (r2)", load(garbage, sizeof garbage, 0, FALSE, &q), CTL_E_INVALIDPICTURE);
    check_hr("no IPersist (r2)", IPicture_QueryInterface(p, &IID_IPersist, (void **)&u), E_NOINTERFACE);
    OLE_HANDLE own = 0, selected = 0;
    IPicture_get_Handle(p, &own);
    check_hr("select", IPicture_SelectPicture(p, dc, NULL, &selected), S_OK);
    check("does not tell the bitmap (r2)", own && selected != own);
    IPicture_SelectPicture(p, NULL, NULL, NULL);
    HPALETTE h = CreateHalftonePalette(NULL);
    check_hr("a palette", IPicture_set_hPal(p, (OLE_HANDLE)(ULONG_PTR)h), S_OK);
    check_hr("is there", IPicture_get_hPal(p, &pal), S_OK);
    check("that one", (HPALETTE)(LONG_PTR)(LONG)pal == h);
    DeleteDC(dc);
    IPicture_Release(p);
    // GetObjectType still says that it is a palette (native run D28).
    WORD colours = 0;
    check("the picture's palette went with it", !GetObjectW(h, sizeof colours, &colours));
    check_hr("no stream", OleLoadPicture(NULL, 0, FALSE, &IID_IPicture, (void **)&u), E_POINTER);
    IStream *s = stream_of(&bmp, sizeof bmp);
    check_hr("no place", OleLoadPicture(s, 0, FALSE, &IID_IPicture, NULL), E_POINTER);
    u = (IUnknown *)s;
    check_hr("no such interface", OleLoadPicture(s, 0, FALSE, &IID_IStream, (void **)&u), E_NOINTERFACE);
    check("and nothing", u == NULL);
    IStream_Release(s);
}

static LONG saved_size(IPicture *p, BOOL copy, BYTE *bytes, ULONG room) {
    IStream *s = stream_of("", 0);
    LONG n = -1;
    if (IPicture_SaveAsFile(p, s, copy, &n)) n = -2;
    to_start(s);
    if (bytes) IStream_Read(s, bytes, room, NULL);
    IStream_Release(s);
    return n;
}

static void original(void) {
    // Bytes after the pixels are the file's, and stay with it alone.
    BYTE more[sizeof bmp + 10], back[sizeof more];
    IPicture *p = NULL;
    BOOL keep = 9;
    memcpy(more, &bmp, sizeof bmp);
    memset(more + sizeof bmp, 0x77, 10);
    load(more, sizeof more, 0, FALSE, &p);
    IPicture_get_KeepOriginalFormat(p, &keep);
    check("not at run time: the file is kept", keep == TRUE);
    check("all of it", saved_size(p, FALSE, back, sizeof back) == sizeof more && !memcmp(more, back, sizeof more));
    check("a copy of the memory is made anew (r2)", saved_size(p, TRUE, back, sizeof back) == sizeof bmp && !back[38] && !memcmp(back + 54, bmp.bits, sizeof bmp.bits));
    IPicture_put_KeepOriginalFormat(p, FALSE);
    IPicture_get_KeepOriginalFormat(p, &keep);
    check("not kept any more", keep == FALSE);
    check("there is no file any more", saved_size(p, FALSE, NULL, 0) == -2);
    check("a copy can be made", saved_size(p, TRUE, back, sizeof back) == sizeof bmp && !memcmp(back + 54, bmp.bits, sizeof bmp.bits));
    IPicture_Release(p);
    load(more, sizeof more, 0, TRUE, &p);
    IPicture_get_KeepOriginalFormat(p, &keep);
    check("at run time: not kept", keep == FALSE);
    IPicture_Release(p);
}

static void sizes(void) {
    IPicture *p = NULL;
    BYTE two[2 * sizeof bmp];
    memcpy(two, &bmp, sizeof bmp);
    memset(two + sizeof bmp, 0x55, sizeof bmp);
    IStream *s = stream_of(two, sizeof two);
    LARGE_INTEGER zero = {{0}};
    ULARGE_INTEGER at;
    check_hr("so many bytes", OleLoadPicture(s, sizeof bmp, FALSE, &IID_IPicture, (void **)&p), S_OK);
    IStream_Seek(s, zero, STREAM_SEEK_CUR, &at);
    check("and no more are read", at.QuadPart == sizeof bmp && pixels(p, 3, 2));
    IPicture_Release(p);
    IStream_Release(s);
    check_hr("too few bytes", load(&bmp, sizeof bmp, 60, FALSE, &p), CTL_E_INVALIDPICTURE);
    check("and nothing", p == NULL);
    check_hr("fewer than none", load(&bmp, sizeof bmp, -1, FALSE, &p), E_FAIL);
    check_hr("an empty stream", load("", 0, 0, FALSE, &p), CTL_E_INVALIDPICTURE);
}

static void damaged(void) {
    BYTE b[sizeof bmp];
    IPicture *p = NULL;
    static const struct { const char *what; int at; BYTE value; } all[] = {
        {"a header of 200 bytes", 14, 200}, {"17 bits", 28, 17},
        {"a width that is too large", 21, 0x7F}, {"no width", 18, 0}, {"a height that is too large", 25, 0x7F}};
    for (unsigned i = 0; i < ARRAYSIZE(all); i++) {
        memcpy(b, &bmp, sizeof bmp);
        b[all[i].at] = all[i].value;
        // Windows takes one without a width.
        if (by_us || all[i].at != 18) check_hr(all[i].what, load(b, sizeof b, 0, FALSE, &p), CTL_E_INVALIDPICTURE);
    }
    memcpy(b, &bmp, sizeof bmp);
    b[10] = 255;
    check_hr("an offset past the end", load(b, sizeof b, 0, FALSE, &p), E_INVALIDARG);
    static const BYTE gif[] = {'G', 'I', 'F', '8', '9', 'a', 4, 0, 2, 0, 0, 0, 0, 0x2C, 0, 0, 0, 0, 4, 0, 2, 0, 0, 9};
    // Windows takes it.
    if (by_us) check_hr("a GIF without colours and pixels", load(gif, sizeof gif, 0, FALSE, &p), CTL_E_INVALIDPICTURE);
    static const BYTE ico[] = {0, 0, 1, 0, 1, 0, 8, 8, 0, 0, 1, 0, 24, 0, 255, 255, 0, 0, 22, 0, 0, 0};
    check_hr("an icon past the end", load(ico, sizeof ico, 0, FALSE, &p), E_UNEXPECTED);
    static const BYTE std[] = {0x6C, 0x74, 0, 0, 0xFF, 0xFF, 0xFF, 0x7F, 'B', 'M'};
    check_hr("fewer bytes than the picture says", load(std, sizeof std, 0, FALSE, &p), E_UNEXPECTED);
    static const BYTE none[] = {0x6C, 0x74, 0, 0, 0, 0, 0, 0};
    short type = 9;
    check_hr("a picture of none", load(none, sizeof none, 0, FALSE, &p), S_OK);
    IPicture_get_Type(p, &type);
    check("is none", type == PICTYPE_NONE);
    IPicture_Release(p);
    // A JPEG's head alone, which is short of a picture (native run D24).
    static const BYTE jpeg[] = {0xFF, 0xD8, 0xFF, 0xE0, 0, 16, 'J', 'F', 'I', 'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0};
    check_hr("a JPEG without pixels", load(jpeg, sizeof jpeg, 0, FALSE, &p), E_UNEXPECTED);
}

static void icons(void) {
    IPicture *p = NULL, *q = NULL;
    BYTE file[512], again[512];
    short type = 0;
    for (int i = 0; i < 64; i++) {
        cursor.i.bits[3 * i] = (BYTE)(3 * i);
        cursor.i.bits[3 * i + 1] = 0x40;
    }
    cursor.i.mask[4] = 0;
    check_hr("a cursor", load(&cursor, sizeof cursor, 0, FALSE, &p), S_OK);
    IPicture_get_Type(p, &type);
    check("is an icon", type == PICTYPE_ICON);
    check("the file is kept", saved_size(p, FALSE, file, sizeof file) == sizeof cursor && !memcmp(file, &cursor, sizeof cursor));
    IPicture_put_KeepOriginalFormat(p, FALSE);
    LONG n = saved_size(p, TRUE, file, sizeof file);
    check("one is made of the handle", n > 22 && file[2] == 1 && file[6] == 8 && !file[10] && !file[12]);
    check_hr("which loads", load(file, (ULONG)n, 0, TRUE, &q), S_OK);
    check("and is the same", q && saved_size(q, TRUE, again, sizeof again) == n && !memcmp(file, again, (size_t)n));
    if (q) IPicture_Release(q);
    IPicture_Release(p);
}

static void changed(void) {
    IPicture *p = NULL;
    HDC dc = CreateCompatibleDC(NULL);
    BYTE file[sizeof bmp];
    load(&bmp, sizeof bmp, 0, FALSE, &p);
    check_hr("select", IPicture_SelectPicture(p, dc, NULL, NULL), S_OK);
    SetPixel(dc, 0, 0, RGB(9, 8, 7));
    check("the file is still the first", saved_size(p, FALSE, file, sizeof file) == sizeof bmp && file[54 + 12] == 10);
    check_hr("changed", IPicture_PictureChanged(p), S_OK);
    check("it still is", saved_size(p, FALSE, file, sizeof file) == sizeof bmp && file[54 + 12] == 10);
    check("a copy has the pixel", saved_size(p, TRUE, file, sizeof file) == sizeof bmp && file[54 + 12] == 7 && file[54 + 14] == 9);
    HDC now = NULL;
    IPicture_get_CurDC(p, &now);
    check("and stays selected", now == dc && GetPixel(dc, 0, 0) == RGB(9, 8, 7));
    IPicture_SelectPicture(p, NULL, NULL, NULL);
    IPicture_Release(p);
    PICTDESC d;
    memset(&d, 0, sizeof d);
    d.cbSizeofstruct = sizeof d;
    OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&p);
    check_hr("no bitmap to select", IPicture_SelectPicture(p, dc, NULL, NULL), E_FAIL);
    check_hr("nor one for a palette", IPicture_set_hPal(p, 0), E_FAIL);
    IPicture_Release(p);
    DeleteDC(dc);
}

static void on_disk(void) {
    WCHAR path[MAX_PATH], url[2 * MAX_PATH] = L"file:///";
    VARIANT v;
    IPicture *p = NULL, *q = NULL;
    IDispatch *d = NULL, *e = NULL;
    GetTempPathW(MAX_PATH, path);
    wcscat(path, L"m11 b p15 picture.bmp");
    BSTR name = SysAllocString(path);
    load(&bmp, sizeof bmp, 0, FALSE, &p);
    IPicture_QueryInterface(p, &IID_IDispatch, (void **)&d);
    check_hr("save", OleSavePictureFile(d, name), S_OK);
    check_hr("save none", OleSavePictureFile(NULL, name), CTL_E_INVALIDPROPERTYVALUE);
    check_hr("save nowhere", OleSavePictureFile(d, NULL), CTL_E_FILENOTFOUND);
    V_VT(&v) = VT_BSTR;
    V_BSTR(&v) = name;
    check_hr("load", OleLoadPictureFile(v, &e), S_OK);
    IDispatch_QueryInterface(e, &IID_IPicture, (void **)&q);
    check("that picture", pixels(q, 3, 2));
    IPicture_Release(q);
    IDispatch_Release(e);
    check_hr("with a size", OleLoadPictureFileEx(v, 16, 16, LP_COLOR, &e), S_OK);
    IDispatch_Release(e);
    check_hr("by its path", OleLoadPicturePath(path, NULL, 0, 0, &IID_IPicture, (void **)&q), S_OK);
    IPicture_Release(q);
    for (WCHAR *c = path, *u = url + 8;; c++) {
        if (*c == L' ') {
            wcscpy(u, L"%20");
            u += 3;
        } else *u++ = *c == L'\\' ? L'/' : *c;
        if (!*c) break;
    }
    check_hr("by its URL", OleLoadPicturePath(url, NULL, 0, 0, &IID_IPicture, (void **)&q), S_OK);
    IPicture_Release(q);
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD done;
    WriteFile(f, "no picture", 10, &done, NULL);
    CloseHandle(f);
    e = d;
    check_hr("a file that is no picture", OleLoadPictureFile(v, &e), CTL_E_INVALIDPICTURE);
    check("and nothing", e == NULL);
    DeleteFileW(path);
    e = d;
    check_hr("no file", OleLoadPictureFile(v, &e), CTL_E_FILENOTFOUND);
    check("the place stays as it was", e == d);
    q = p;
    check_hr("no path", OleLoadPicturePath(path, NULL, 0, 0, &IID_IPicture, (void **)&q), INET_E_RESOURCE_NOT_FOUND);
    check("nothing there", q == NULL);
    V_VT(&v) = VT_NULL;
    check_hr("no name", OleLoadPictureFile(v, &e), DISP_E_TYPEMISMATCH);
    SysFreeString(name);
    IDispatch_Release(d);
    IPicture_Release(p);
}

int main(int argc, char **argv) {
    (void)argv;
    by_us = argc > 1;
    CoInitialize(NULL);
    creating();
    errors();
    original();
    sizes();
    damaged();
    icons();
    changed();
    on_disk();
    CoUninitialize();
    return finish();
}
