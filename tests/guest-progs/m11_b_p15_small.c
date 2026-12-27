// level: crt
// link: oleaut32 ole32 uuid gdi32 user32
//
// M11, P15 (D1320): oleaut32's small functions as Learn describes them: the
// hash of a name ([MS-OAUT] 2.2.51), the second names of months, colours of
// controls, an icon as a cursor and active objects.
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <olectl.h>
#include <stdio.h>
#include <string.h>

static void hashes(void) {
    static const WCHAR *names[] = {L"", L"a", L"A", L"AddRef", L"QueryInterface", L"get_Name", L"_Private1", L"\x00e9t\x00e9",
                                   L"a name with spaces", L"Longer_Than_Most_Names_Are_In_A_Library_0123456789"};
    static const LCID ids[] = {0, 0x409, 0x410, 0x407, 0x405, 0x408, 0x40F, 0x41F, 0x814, 0x401, 0xC01, 0x429, 0x415};
    char all[256];
    for (int i = 0; i < 255; i++) all[i] = (char)(i + 1);
    all[255] = 0;
    for (unsigned l = 0; l < ARRAYSIZE(ids); l++) {
        printf("hash %04lx:", (unsigned long)ids[l]);
        for (unsigned i = 0; i < ARRAYSIZE(names); i++) printf(" %06lx", (unsigned long)LHashValOfNameSys(SYS_WIN32, ids[l], names[i]));
        printf(" all %06lx\n", (unsigned long)LHashValOfNameSysA(SYS_WIN32, ids[l], all));
    }
    printf("systems alike: %d %d\n", LHashValOfNameSys(SYS_WIN16, 0x409, L"Name") == LHashValOfNameSys(SYS_WIN32, 0x409, L"Name"),
           LHashValOfNameSys(SYS_WIN64, 0x409, L"Name") == LHashValOfNameSys(SYS_WIN32, 0x409, L"Name"));
    printf("macros: %lx\n", (unsigned long)LHashValOfName(0x409, L"Name"));
    printf("no name: %lx %lx\n", (unsigned long)LHashValOfNameSys(SYS_WIN32, 0x409, NULL), (unsigned long)LHashValOfNameSysA(SYS_WIN32, 0x409, NULL));
}

static void months(void) {
    static const LCID ids[] = {0x409, 0x410, 0x415, 0x419, 0x407, 0x411};
    for (unsigned l = 0; l < ARRAYSIZE(ids); l++) {
        LPOLESTR *names = (LPOLESTR *)1;
        GetAltMonthNames(ids[l], &names);
        printf("months %04lx:", (unsigned long)ids[l]);
        if (!names) {
            printf(" none\n");
            continue;
        }
        for (int i = 0; i < 12; i++) {
            printf(" ");
            for (const WCHAR *w = names[i]; *w; w++) printf(*w < 127 ? "%c" : "<%x>", *w);
        }
        printf(" end %d\n", names[12] == NULL);
    }
}

static void color(const char *what, OLE_COLOR c, HPALETTE pal, int system) {
    COLORREF out = 0x12345678;
    HRESULT hr = OleTranslateColor(c, pal, &out), quiet = OleTranslateColor(c, pal, NULL);
    printf("color %s: %#lx %d", what, (unsigned long)hr, hr == quiet);
    if (system) printf(" the system's %d\n", out == GetSysColor(c & 0xFF));
    else printf(" %08lx\n", (unsigned long)out);
}

static void colors(void) {
    struct { LOGPALETTE p; PALETTEENTRY more[3]; } lp = {{0x300, 4, {{1, 2, 3, 0}}}, {{4, 5, 6, 0}, {7, 8, 9, 0}, {10, 11, 12, 0}}};
    HPALETTE pal = CreatePalette(&lp.p);
    printf("palette: %d\n", pal != NULL);
    color("rgb", 0x00102030, NULL, 0);
    color("rgb palette", 0x00102030, pal, 0);
    color("index", 0x01000002, NULL, 0);
    color("index palette", 0x01000002, pal, 0);
    color("index above", 0x01000009, pal, 0);
    color("palette rgb", 0x02102030, NULL, 0);
    color("palette rgb palette", 0x02102030, pal, 0);
    color("three", 0x03102030, NULL, 0);
    color("0x40", 0x40000000, NULL, 0);
    color("ff", 0xFFFFFFFF, NULL, 0);
    color("window", 0x80000005, NULL, 1);
    color("window palette", 0x80000005, pal, 1);
    color("menu highlight", 0x8000001D, NULL, 1);
    // COLOR_MENUBAR: see small_own.
    color("past the last", 0x8000001F, NULL, 0);
    DeleteObject(pal);
}

static void cursors(void) {
    HICON icon = LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION);
    HCURSOR cursor = OleIconToCursor(NULL, icon);
    ICONINFO got = {0};
    BITMAP bm = {0};
    printf("cursor: %d another %d\n", cursor != NULL, cursor != (HCURSOR)icon);
    BOOL ok = GetIconInfo((HICON)cursor, &got);
    GetObjectW(got.hbmMask, sizeof bm, &bm);
    printf("cursor's info: %d width %ld\n", ok, (long)bm.bmWidth);
    printf("destroyed: %d\n", DestroyCursor(cursor));
    printf("no icon: %d\n", OleIconToCursor(NULL, NULL) == NULL);
}

// An object that counts its references.
typedef struct { IUnknownVtbl *v; LONG refs; } Obj;
static HRESULT WINAPI obj_qi(IUnknown *u, REFIID iid, void **out) {
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown)) return E_NOINTERFACE;
    *out = u;
    IUnknown_AddRef(u);
    return S_OK;
}
static ULONG WINAPI obj_add(IUnknown *u) { return ++((Obj *)u)->refs; }
static ULONG WINAPI obj_release(IUnknown *u) { return --((Obj *)u)->refs; }
static IUnknownVtbl obj_vtbl = {obj_qi, obj_add, obj_release};

static void active(void) {
    static const CLSID cls = {0x7d1b8a30, 0x2c55, 0x4a07, {0x9b, 0x11, 0x53, 0x0e, 0x27, 0x91, 0xaa, 0x02}};
    Obj obj = {&obj_vtbl, 1}, other = {&obj_vtbl, 1};
    IUnknown *u = (IUnknown *)&obj, *got = (IUnknown *)1;
    DWORD reg = 0, reg2 = 0;
    CoInitialize(NULL);
    HRESULT hr = GetActiveObject(&cls, NULL, &got);
    printf("none active: %#lx %d\n", (unsigned long)hr, got == NULL);
    hr = RegisterActiveObject(u, &cls, ACTIVEOBJECT_STRONG, &reg);
    printf("register: %#lx %d kept %d\n", (unsigned long)hr, reg != 0, obj.refs > 1);
    hr = GetActiveObject(&cls, NULL, &got);
    printf("get: %#lx %d\n", (unsigned long)hr, got == u);
    if (SUCCEEDED(hr)) IUnknown_Release(got);

    IRunningObjectTable *rot;
    IMoniker *mk;
    hr = GetRunningObjectTable(0, &rot);
    CreateItemMoniker(L"!", L"{7D1B8A30-2C55-4A07-9B11-530E2791AA02}", &mk);
    printf("its item is running: %#lx\n", (unsigned long)IRunningObjectTable_IsRunning(rot, mk));
    IMoniker_Release(mk);
    IRunningObjectTable_Release(rot);

    hr = RegisterActiveObject((IUnknown *)&other, &cls, ACTIVEOBJECT_STRONG, &reg2);
    printf("another of the class: %#lx %d\n", (unsigned long)hr, reg2 != 0);
    if (SUCCEEDED(hr)) printf("revoke it: %#lx\n", (unsigned long)RevokeActiveObject(reg2, NULL));
    printf("released: %d\n", other.refs == 1);
    printf("revoke: %#lx\n", (unsigned long)RevokeActiveObject(reg, NULL));
    printf("released: %d\n", obj.refs == 1);
    hr = GetActiveObject(&cls, NULL, &got);
    printf("none active: %#lx %d\n", (unsigned long)hr, got == NULL);
    printf("revoke again: %#lx\n", (unsigned long)RevokeActiveObject(reg, NULL));

    hr = RegisterActiveObject(u, &cls, ACTIVEOBJECT_WEAK, &reg);
    printf("weak: %#lx\n", (unsigned long)hr);
    hr = GetActiveObject(&cls, NULL, &got);
    printf("get: %#lx %d\n", (unsigned long)hr, got == u);
    if (SUCCEEDED(hr)) IUnknown_Release(got);
    printf("revoke: %#lx released %d\n", (unsigned long)RevokeActiveObject(reg, NULL), obj.refs == 1);
    printf("no object: %#lx\n", (unsigned long)RegisterActiveObject(NULL, &cls, 0, &reg));
    CoUninitialize();
}

int main(void) {
    hashes();
    months();
    colors();
    cursors();
    active();
    return 0;
}
