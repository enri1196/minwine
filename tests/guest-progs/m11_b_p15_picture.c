// level: crt
// link: oleaut32 ole32 uuid gdi32 user32
//
// M11, P15 (D1320): the standard picture of oleaut32 as Learn describes
// IPicture and OleLoadPicture: bitmaps and icons of a program, and BMP, GIF,
// ICO and CUR files, how they are drawn and what they are saved as.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <olectl.h>
#include <stdio.h>
#include <string.h>

static void show(const char *what, IPicture *p) {
    OLE_HANDLE h = 0;
    short type = -9;
    OLE_XSIZE_HIMETRIC w = -1;
    OLE_YSIZE_HIMETRIC t = -1;
    DWORD bits = 99;
    BITMAP b;
    memset(&b, 0, sizeof b);
    IPicture_get_Handle(p, &h);
    IPicture_get_Type(p, &type);
    IPicture_get_Width(p, &w);
    IPicture_get_Height(p, &t);
    IPicture_get_Attributes(p, &bits);
    if (type == PICTYPE_BITMAP) GetObjectW((HANDLE)(LONG_PTR)(LONG)h, sizeof b, &b);
    printf("%s: type %d handle %d size %ldx%ld attributes %lx bitmap %ldx%ld\n", what, type, h != 0, (long)w, (long)t,
           (unsigned long)bits, (long)b.bmWidth, (long)b.bmHeight);
}

static IStream *stream_of(const void *bytes, ULONG n) {
    IStream *s = NULL;
    LARGE_INTEGER zero = {{0}};
    CreateStreamOnHGlobal(NULL, TRUE, &s);
    IStream_Write(s, bytes, n, NULL);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    return s;
}

static IPicture *load(const char *what, const void *bytes, ULONG n) {
    IStream *s = stream_of(bytes, n);
    IPicture *p = NULL;
    HRESULT hr = OleLoadPicture(s, 0, FALSE, &IID_IPicture, (void **)&p);
    printf("load %s: %lx %d\n", what, (unsigned long)hr, p != NULL);
    IStream_Release(s);
    return p;
}

// What is in a stream, and its bytes when they are few.
static void dump(const char *what, IStream *s) {
    static BYTE b[4096];
    LARGE_INTEGER zero = {{0}};
    ULONG n = 0;
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    IStream_Read(s, b, sizeof b, &n);
    printf("%s %lu:", what, (unsigned long)n);
    for (ULONG i = 0; i < n; i++) printf(" %02x", b[i]);
    printf("\n");
}

// Draw a picture at 1:1 into a white 32-bit bitmap and print its pixels.
static void draw(const char *what, IPicture *p, int w, int h) {
    BITMAPINFO bi;
    DWORD *px = NULL;
    OLE_XSIZE_HIMETRIC cx = 0;
    OLE_YSIZE_HIMETRIC cy = 0;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&px, NULL, 0);
    HGDIOBJ old = SelectObject(dc, b);
    PatBlt(dc, 0, 0, w, h, WHITENESS);
    IPicture_get_Width(p, &cx);
    IPicture_get_Height(p, &cy);
    HRESULT hr = IPicture_Render(p, dc, 0, 0, w, h, 0, cy, cx, -cy, NULL);
    GdiFlush();
    printf("%s: %lx", what, (unsigned long)hr);
    for (int i = 0; i < w * h; i++) printf("%s%06lx", i % w ? " " : " | ", (unsigned long)(px[i] & 0xFFFFFF));
    printf("\n");
    SelectObject(dc, old);
    DeleteObject(b);
    DeleteDC(dc);
}

static void saved(const char *what, IPicture *p) {
    IPersistStream *ps = NULL;
    IStream *s = stream_of("", 0);
    LONG n = -1;
    IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
    printf("%s: save %lx", what, (unsigned long)IPersistStream_Save(ps, s, TRUE));
    dump("", s);
    IStream_Release(s);
    s = stream_of("", 0);
    HRESULT hr = IPicture_SaveAsFile(p, s, TRUE, &n);
    printf("%s: as file %lx %ld", what, (unsigned long)hr, (long)n);
    dump("", s);
    IStream_Release(s);
    IPersistStream_Release(ps);
}

static void bitmaps(void) {
    PICTDESC d;
    IPicture *p = NULL;
    HBITMAP b = CreateBitmap(96, 48, 1, 1, NULL);
    BITMAP bm;
    OLE_HANDLE h = 0;
    static const struct { const char *name; const IID *iid; } all[] = {
        {"IUnknown", &IID_IUnknown}, {"IPicture", &IID_IPicture}, {"IPictureDisp", &IID_IPictureDisp},
        {"IDispatch", &IID_IDispatch}, {"IPersistStream", &IID_IPersistStream}, {"IPersist", &IID_IPersist},
        {"IConnectionPointContainer", &IID_IConnectionPointContainer}, {"IStream", &IID_IStream}};
    memset(&d, 0, sizeof d);
    d.cbSizeofstruct = sizeof d;
    d.picType = PICTYPE_BITMAP;
    d.bmp.hbitmap = b;
    HRESULT hr = OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&p);
    printf("bitmap: %lx\n", (unsigned long)hr);
    show("bitmap", p);
    for (unsigned i = 0; i < ARRAYSIZE(all); i++) {
        IUnknown *u = NULL;
        hr = IPicture_QueryInterface(p, all[i].iid, (void **)&u);
        printf("%s: %lx %d\n", all[i].name, (unsigned long)hr, u != NULL);
        if (u) IUnknown_Release(u);
    }
    IPicture_get_Handle(p, &h);
    printf("the same bitmap: %d\n", (HBITMAP)(LONG_PTR)(LONG)h == b);
    HDC dc = CreateCompatibleDC(NULL), was = dc, now = NULL;
    OLE_HANDLE selected = 0;
    hr = IPicture_SelectPicture(p, dc, &was, &selected);
    printf("select: %lx before %d bitmap %d\n", (unsigned long)hr, was != NULL, selected == h);
    IPicture_get_CurDC(p, &now);
    printf("selected: %d %d\n", now == dc, GetCurrentObject(dc, OBJ_BITMAP) == b);
    hr = IPicture_SelectPicture(p, NULL, &was, &selected);
    printf("unselect: %lx before %d bitmap %d\n", (unsigned long)hr, was == dc, selected == h);
    IPicture_get_CurDC(p, &now);
    printf("not selected: %d %d\n", now == NULL, GetCurrentObject(dc, OBJ_BITMAP) != b);
    DeleteDC(dc);
    IPicture_Release(p);
    printf("the program's: %d\n", GetObjectW(b, sizeof bm, &bm) != 0);
    OleCreatePictureIndirect(&d, &IID_IPicture, TRUE, (void **)&p);
    IPicture_Release(p);
    printf("the picture's: %d\n", GetObjectW(b, sizeof bm, &bm) != 0);
    memset(&d, 0, sizeof d);
    d.cbSizeofstruct = sizeof d;
    d.picType = PICTYPE_NONE;
    hr = OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&p);
    printf("none: %lx\n", (unsigned long)hr);
    show("none", p);
    IPicture_Release(p);
}

#pragma pack(push, 1)
static const struct {
    BITMAPFILEHEADER f;
    BITMAPINFOHEADER i;
    BYTE bits[24];
} bmp24 = {{0x4D42, 78, 0, 0, 54}, {40, 3, 2, 1, 24, 0, 24, 2835, 2835, 0, 0},
           {1, 2, 3, 40, 50, 60, 0xFF, 0, 0, 0, 0, 0, 10, 11, 12, 0, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0}};
static const struct {
    BITMAPFILEHEADER f;
    BITMAPINFOHEADER i;
    RGBQUAD colours[16];
    BYTE bits[8];
} bmp4 = {{0x4D42, 126, 0, 0, 118}, {40, 5, 2, 1, 4, 0, 8, 0, 0, 0, 0},
          {{0, 0, 0, 0}, {0x10, 0x20, 0x30, 0}, {0x80, 0, 0, 0}, {0, 0x80, 0, 0}, {0, 0, 0x80, 0}, {0xFF, 0xFF, 0xFF, 0}},
          {0x12, 0x34, 0x50, 0, 0x54, 0x32, 0x10, 0}};
static const struct {
    BITMAPFILEHEADER f;
    BITMAPINFOHEADER i;
    RGBQUAD colours[2];
    BYTE bits[8];
} bmp1 = {{0x4D42, 70, 0, 0, 62}, {40, 9, 2, 1, 1, 0, 8, 0, 0, 2, 0}, {{0x11, 0x22, 0x33, 0}, {0xCC, 0xBB, 0xAA, 0}},
          {0xA5, 0x80, 0, 0, 0x3C, 0, 0, 0}};
// An icon of 8x8 pixels with a mask, and a cursor with its hot spot.
static struct {
    WORD reserved, type, count;
    BYTE w, h, colours, zero;
    WORD planes, depth;
    DWORD size, at;
    BITMAPINFOHEADER i;
    BYTE bits[8 * 24], mask[32];
} icon = {0, 1, 1, 8, 8, 0, 0, 1, 24, 40 + 192 + 32, 22, {40, 8, 16, 1, 24, 0, 0, 0, 0, 0, 0}, {0}, {0}};
#pragma pack(pop)

static void files(void) {
    IPicture *p = load("24 bits", &bmp24, sizeof bmp24);
    show("24 bits", p);
    draw("24 bits", p, 3, 2);
    saved("24 bits", p);
    IPicture_Release(p);
    p = load("4 bits", &bmp4, sizeof bmp4);
    show("4 bits", p);
    draw("4 bits", p, 5, 2);
    saved("4 bits", p);
    IPicture_Release(p);
    p = load("1 bit", &bmp1, sizeof bmp1);
    show("1 bit", p);
    draw("1 bit", p, 9, 2);
    IPicture_Release(p);
    // A GIF of 4x2 pixels and 4 colours. Its codes, of 3 bits each: a clear
    // code before every second pixel, 0 1 2 3 3 2 1 0, and the end.
    static const BYTE gif[] = {'G', 'I', 'F', '8', '9', 'a', 4, 0, 2, 0, 0x91, 0, 0,
                               0x10, 0x20, 0x30, 0xFF, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF,
                               0x2C, 0, 0, 0, 0, 4, 0, 2, 0, 0, 2, 5, 0x44, 0xA8, 0x71, 0x62, 0x50, 0, 0x3B};
    p = load("GIF", gif, sizeof gif);
    if (p) {
        show("GIF", p);
        draw("GIF", p, 4, 2);
        IPicture_Release(p);
    }
    for (int y = 0; y < 8; y++) {
        for (int x = 0; x < 8; x++) {
            icon.bits[24 * y + 3 * x] = (BYTE)(16 * x);
            icon.bits[24 * y + 3 * x + 1] = (BYTE)(16 * y);
            icon.bits[24 * y + 3 * x + 2] = 0x80;
        }
        icon.mask[4 * y] = 0x0F;
        // The right half shows what is behind it.
        memset(&icon.bits[24 * y + 12], 0, 12);
    }
    p = load("icon", &icon, sizeof icon);
    show("icon", p);
    draw("icon", p, 8, 8);
    IPicture_Release(p);
    static const char garbage[] = "this is no picture of any kind that oleaut32 has";
    p = load("garbage", garbage, sizeof garbage);
    if (p) IPicture_Release(p);
}

static void streams(void) {
    IPicture *p = load("24 bits", &bmp24, sizeof bmp24), *q = NULL;
    IPersistStream *ps = NULL, *qs = NULL;
    IStream *s = stream_of("", 0);
    LARGE_INTEGER zero = {{0}};
    ULARGE_INTEGER max;
    PICTDESC d;
    CLSID id;
    IPicture_QueryInterface(p, &IID_IPersistStream, (void **)&ps);
    IPersistStream_GetClassID(ps, &id);
    printf("class: %d\n", IsEqualGUID(&id, &CLSID_StdPicture));
    HRESULT hr = IPersistStream_GetSizeMax(ps, &max);
    printf("max: %lx %ld\n", (unsigned long)hr, (long)max.QuadPart);
    IPersistStream_Save(ps, s, TRUE);
    memset(&d, 0, sizeof d);
    d.cbSizeofstruct = sizeof d;
    d.picType = PICTYPE_NONE;
    OleCreatePictureIndirect(&d, &IID_IPicture, FALSE, (void **)&q);
    IPicture_QueryInterface(q, &IID_IPersistStream, (void **)&qs);
    IStream_Seek(s, zero, STREAM_SEEK_SET, NULL);
    printf("load: %lx\n", (unsigned long)IPersistStream_Load(qs, s));
    show("loaded", q);
    draw("loaded", q, 3, 2);
    IPersistStream_Release(ps);
    IPersistStream_Release(qs);
    IPicture_Release(p);
    IPicture_Release(q);
    IStream_Release(s);
}

static void dispatch(void) {
    static const WCHAR *names[] = {L"Handle", L"hPal", L"Type", L"Width", L"Height", L"Render", L"Missing"};
    IPicture *p = load("4 bits", &bmp4, sizeof bmp4);
    IPictureDisp *d = NULL;
    IPicture_QueryInterface(p, &IID_IPictureDisp, (void **)&d);
    for (unsigned i = 0; i < ARRAYSIZE(names); i++) {
        DISPID id = 77;
        DISPPARAMS none = {NULL, NULL, 0, 0};
        VARIANT v;
        HRESULT hr = IPictureDisp_GetIDsOfNames(d, &IID_NULL, (LPOLESTR *)&names[i], 1, 0x409, &id);
        printf("%ls: %lx %ld", names[i], (unsigned long)hr, (long)id);
        if (!hr && i > 1 && i < 5) {
            VariantInit(&v);
            hr = IPictureDisp_Invoke(d, id, &IID_NULL, 0x409, DISPATCH_PROPERTYGET, &none, &v, NULL, NULL);
            printf(" get %lx type %d %ld", (unsigned long)hr, V_VT(&v), (long)(V_VT(&v) == VT_I2 ? V_I2(&v) : V_I4(&v)));
        }
        printf("\n");
    }
    IPictureDisp_Release(d);
    IPicture_Release(p);
}

int main(void) {
    CoInitialize(NULL);
    bitmaps();
    files();
    streams();
    dispatch();
    CoUninitialize();
    return 0;
}
