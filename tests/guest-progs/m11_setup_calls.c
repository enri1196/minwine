// level: kernel32-only
// link: user32 shell32 ole32 oleaut32 gdi32 uxtheme comctl32 advapi32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1121): the small functions a Delphi-built installer looks up.
//
//   search   SetSearchPathMode: the flags, the safe order, PERMANENT
//   dep      GetSystemDEPPolicy, GetProcessDEPPolicy, SetProcessDEPPolicy
//   block    ShutdownBlockReasonCreate, Query and Destroy
//   window   AnimateWindow shows and hides; ShowOwnedPopups hides what was
//            shown and shows that again
//   theme    uxtheme with visual styles off
//   flat     the flat scroll bar functions
//   ole      SHGetMalloc, SafeArrayPtrOfIndex, GetActiveObject, IsEqualGUID
//   ordinals shlwapi's IsOS and shell32's IsUserAnAdmin (D1124)
//
// Self-checking, from Learn.

#define COBJMACROS
#include <windows.h>
#include <commctrl.h>
#include <oleauto.h>
#include <shlobj.h>
#include <uxtheme.h>
#include <vssym32.h>
#include "nocrt32.h"

// The headers have only an inline comparison under this name.
#undef IsEqualGUID
WINOLEAPI_(BOOL) IsEqualGUID(REFGUID a, REFGUID b);

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

typedef BOOL(WINAPI *mode_fn)(DWORD);
typedef DEP_SYSTEM_POLICY_TYPE(WINAPI *system_dep_fn)(void);
typedef BOOL(WINAPI *get_dep_fn)(HANDLE, DWORD *, BOOL *);
typedef BOOL(WINAPI *set_dep_fn)(DWORD);

static void test_search(HMODULE k) {
    mode_fn mode = (mode_fn)(void *)GetProcAddress(k, "SetSearchPathMode");
    check("search bad flags", !mode(0) && GetLastError() == ERROR_INVALID_PARAMETER && !mode(3));
    WCHAR here[MAX_PATH], temp[MAX_PATH], found[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, here);
    GetTempPathW(MAX_PATH, temp);
    lstrcatW(temp, L"m11_setup_calls");
    CreateDirectoryW(temp, NULL);
    SetCurrentDirectoryW(temp);
    // A file here with the name of one in the system directory.
    CloseHandle(CreateFileW(L"version.dll", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    DWORD n = SearchPathW(NULL, L"version.dll", NULL, MAX_PATH, found, NULL);
    found[lstrlenW(temp)] = 0;
    check("search default finds the current directory first", n && lstrcmpiW(found, temp) == 0);
    check("search enable safe", mode(BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE));
    n = SearchPathW(NULL, L"version.dll", NULL, MAX_PATH, found, NULL);
    found[lstrlenW(temp)] = 0;
    check("search safe finds the system's first", n && lstrcmpiW(found, temp) != 0);
    check("search permanent", mode(BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE | BASE_SEARCH_PATH_PERMANENT));
    check("search stays", !mode(BASE_SEARCH_PATH_DISABLE_SAFE_SEARCHMODE) && GetLastError() == ERROR_ACCESS_DENIED);
    DeleteFileW(L"version.dll");
    SetCurrentDirectoryW(here);
    RemoveDirectoryW(temp);
}

static void test_dep(HMODULE k) {
    system_dep_fn system = (system_dep_fn)(void *)GetProcAddress(k, "GetSystemDEPPolicy");
    get_dep_fn get = (get_dep_fn)(void *)GetProcAddress(k, "GetProcessDEPPolicy");
    set_dep_fn set = (set_dep_fn)(void *)GetProcAddress(k, "SetProcessDEPPolicy");
    check("dep system", system() == DEPPolicyAlwaysOn);
    DWORD flags = 9;
    BOOL permanent = 9;
#ifdef _M_IX86
    check("dep process", get(GetCurrentProcess(), &flags, &permanent) && flags == PROCESS_DEP_ENABLE && permanent == 1);
    check("dep set", !set(PROCESS_DEP_ENABLE) && GetLastError() == ERROR_ACCESS_DENIED);
#else
    check("dep process", !get(GetCurrentProcess(), &flags, &permanent) && GetLastError() == ERROR_NOT_SUPPORTED);
    check("dep set", !set(PROCESS_DEP_ENABLE) && GetLastError() == ERROR_NOT_SUPPORTED);
#endif
}

static HWND window(HWND owner) {
    return CreateWindowExW(0, L"Static", L"w", WS_POPUP, 0, 0, 40, 40, owner, NULL, GetModuleHandleW(NULL), NULL);
}

// Every function that takes a theme, without one; and those that need none.
static void test_themes(HWND w) {
    RECT r = {0, 0, 10, 10}, c = {9, 9, 9, 9};
    HDC dc = GetDC(w);
    check("theme off", !IsThemeActive() && !IsAppThemed() && !OpenThemeData(w, L"Button") && !GetWindowTheme(w) &&
                           !OpenThemeDataEx(w, L"Button", OTD_NONCLIENT) && !IsThemeDialogTextureEnabled(w));
    check("theme refuses", DrawThemeBackground(NULL, dc, 1, 1, &r, NULL) == E_HANDLE &&
                               GetThemeBackgroundContentRect(NULL, dc, 1, 1, &r, &c) == E_HANDLE &&
                               CloseThemeData(NULL) == E_HANDLE);
    BOOL b;
    int n;
    WCHAR s[40];
    COLORREF col;
    HRGN rgn;
    HBITMAP bmp;
    INTLIST list;
    MARGINS m;
    POINT pt = {0};
    enum PROPERTYORIGIN origin;
    LOGFONTW lf;
    TEXTMETRIC tm;
    WORD hit;
    VOID *stream;
    DWORD size;
    check("theme draws nothing", DrawThemeBackgroundEx(NULL, dc, 1, 1, &r, NULL) == E_HANDLE &&
                                     DrawThemeEdge(NULL, dc, 1, 1, &r, EDGE_ETCHED, BF_RECT, NULL) == E_HANDLE &&
                                     DrawThemeIcon(NULL, dc, 1, 1, &r, NULL, 0) == E_HANDLE &&
                                     DrawThemeText(NULL, dc, 1, 1, L"a", 1, 0, 0, &r) == E_HANDLE);
    check("theme has no parts",
          GetThemeBackgroundExtent(NULL, dc, 1, 1, &r, &c) == E_HANDLE &&
              GetThemeBackgroundRegion(NULL, dc, 1, 1, &r, &rgn) == E_HANDLE &&
              GetThemeTextExtent(NULL, dc, 1, 1, L"a", 1, 0, NULL, &c) == E_HANDLE &&
              GetThemeTextMetrics(NULL, dc, 1, 1, &tm) == E_HANDLE &&
              HitTestThemeBackground(NULL, dc, 1, 1, 0, &r, NULL, pt, &hit) == E_HANDLE && !IsThemePartDefined(NULL, 1, 1) &&
              !IsThemeBackgroundPartiallyTransparent(NULL, 1, 1));
    check("theme has no properties",
          GetThemeBool(NULL, 1, 1, TMT_TRANSPARENT, &b) == E_HANDLE &&
              GetThemeBitmap(NULL, 1, 1, TMT_DIBDATA, GBF_DIRECT, &bmp) == E_HANDLE &&
              GetThemeColor(NULL, 1, 1, TMT_TEXTCOLOR, &col) == E_HANDLE &&
              GetThemeEnumValue(NULL, 1, 1, TMT_BGTYPE, &n) == E_HANDLE &&
              GetThemeFilename(NULL, 1, 1, TMT_IMAGEFILE, s, 40) == E_HANDLE &&
              GetThemeInt(NULL, 1, 1, TMT_BORDERSIZE, &n) == E_HANDLE &&
              GetThemeIntList(NULL, 1, 1, TMT_TRANSITIONDURATIONS, &list) == E_HANDLE &&
              GetThemeMargins(NULL, dc, 1, 1, TMT_CONTENTMARGINS, NULL, &m) == E_HANDLE &&
              GetThemeMetric(NULL, dc, 1, 1, TMT_BORDERSIZE, &n) == E_HANDLE &&
              GetThemePosition(NULL, 1, 1, TMT_OFFSET, &pt) == E_HANDLE &&
              GetThemePropertyOrigin(NULL, 1, 1, TMT_OFFSET, &origin) == E_HANDLE &&
              GetThemeRect(NULL, 1, 1, TMT_ATLASRECT, &r) == E_HANDLE &&
              GetThemeStream(NULL, 1, 1, TMT_DISKSTREAM, &stream, &size, NULL) == E_HANDLE &&
              GetThemeString(NULL, 1, 1, TMT_CLASSICVALUE, s, 40) == E_HANDLE);
    check("theme refuses system values without one", GetThemeSysFont(NULL, TMT_CAPTIONFONT, &lf) == E_HANDLE &&
                                                         GetThemeSysInt(NULL, TMT_MINCOLORDEPTH, &n) == E_HANDLE &&
                                                         GetThemeSysString(NULL, TMT_CSSNAME, s, 40) == E_HANDLE);
    // Stays FALSE where the setting is not there to ask.
    BOOL flat = FALSE;
    SystemParametersInfoW(SPI_GETFLATMENU, 0, &flat, 0);
    check("theme system values", GetThemeSysColor(NULL, COLOR_WINDOW) == GetSysColor(COLOR_WINDOW) &&
                                     GetThemeSysSize(NULL, SM_CXVSCROLL) == GetSystemMetrics(SM_CXVSCROLL) &&
                                     GetThemeSysBool(NULL, TMT_FLATMENUS) == flat);
    HBRUSH brush = GetThemeSysColorBrush(NULL, COLOR_HIGHLIGHT);
    LOGBRUSH lb = {0};
    check("theme system brush", GetObjectW(brush, sizeof lb, &lb) && lb.lbColor == GetSysColor(COLOR_HIGHLIGHT));
    DeleteObject(brush);
    check("theme none current",
          FAILED(GetCurrentThemeName(s, 40, NULL, 0, NULL, 0)) &&
              FAILED(GetThemeDocumentationProperty(L"C:\\no.msstyles", SZ_THDOCPROP_DISPLAYNAME, s, 40)));
    check("theme app properties", GetThemeAppProperties() == (STAP_ALLOW_NONCLIENT | STAP_ALLOW_CONTROLS));
    SetThemeAppProperties(STAP_ALLOW_NONCLIENT);
    check("theme app properties set", GetThemeAppProperties() == STAP_ALLOW_NONCLIENT);
    check("theme enable", EnableTheming(TRUE) == S_OK && !IsThemeActive() && IsCompositionActive());
    ReleaseDC(w, dc);
}

static void test_windows(void) {
    HWND w = window(NULL), a = window(w), b = window(w);
    WCHAR s[40];
    DWORD n = 40;
    check("block none", !ShutdownBlockReasonQuery(w, s, &n));
    check("block create", ShutdownBlockReasonCreate(w, L"Installing."));
    n = 40;
    check("block query", ShutdownBlockReasonQuery(w, s, &n) && lstrcmpW(s, L"Installing.") == 0);
    check("block destroy", ShutdownBlockReasonDestroy(w));
    n = 40;
    check("block gone", !ShutdownBlockReasonQuery(w, s, &n));

    check("animate shows", AnimateWindow(w, 10, AW_ACTIVATE | AW_BLEND) && IsWindowVisible(w));
    ShowWindow(a, SW_SHOWNA);
    check("popups hide", ShowOwnedPopups(w, FALSE) && !IsWindowVisible(a) && IsWindowVisible(w));
    check("popups show", ShowOwnedPopups(w, TRUE) && IsWindowVisible(a) && !IsWindowVisible(b));
    check("popups bad window", !ShowOwnedPopups((HWND)0x7770, FALSE) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    check("animate hides", AnimateWindow(w, 10, AW_HIDE | AW_BLEND) && !IsWindowVisible(w));

    test_themes(w);

    SCROLLINFO si = {sizeof si, SIF_ALL, 0, 100, 10, 30, 0}, got = {sizeof got, SIF_ALL, 0, 0, 0, 0, 0};
    HWND f = CreateWindowExW(0, L"Static", L"f", WS_POPUP | WS_VSCROLL, 0, 0, 60, 60, NULL, NULL, NULL, NULL);
    int fp = 77;
    check("flat not flat", !InitializeFlatSB(f));
    FlatSB_SetScrollInfo(f, SB_VERT, &si, FALSE);
    check("flat scroll info", FlatSB_GetScrollInfo(f, SB_VERT, &got) && got.nMax == 100 && got.nPos == 30 &&
                                  FlatSB_GetScrollPos(f, SB_VERT) == 30 && GetScrollPos(f, SB_VERT) == 30);
    check("flat no property", !FlatSB_GetScrollProp(f, WSB_PROP_VSTYLE, &fp) && fp == 77);
    check("flat uninitialize", SUCCEEDED(UninitializeFlatSB(f)));
    DestroyWindow(f);
    DestroyWindow(w);
}

static void test_ole(void) {
    IMalloc *m = NULL;
    void *p = NULL;
    check("ole malloc", SHGetMalloc(&m) == S_OK && (p = IMalloc_Alloc(m, 32)) != NULL && IMalloc_GetSize(m, p) >= 32);
    IMalloc_Free(m, p);
    IMalloc_Release(m);
    SAFEARRAYBOUND b[2] = {{3, 1}, {4, 0}};
    SAFEARRAY *a = SafeArrayCreate(VT_I4, 2, b);
    LONG at[2] = {2, 3}, v = 7, *q = NULL;
    SafeArrayPutElement(a, at, &v);
    check("ole array element", SafeArrayPtrOfIndex(a, at, (void **)&q) == S_OK && *q == 7 && q == (LONG *)a->pvData + 10);
    at[0] = 4;
    check("ole array bad index", SafeArrayPtrOfIndex(a, at, (void **)&q) == DISP_E_BADINDEX);
    SafeArrayDestroy(a);
    GUID g = {1, 2, 3, {4}}, h = g;
    IUnknown *u = (IUnknown *)&g;
    check("ole no active object", GetActiveObject(&g, NULL, &u) == MK_E_UNAVAILABLE && !u);
    check("ole equal", IsEqualGUID(&g, &h));
    h.Data4[7] = 1;
    check("ole not equal", !IsEqualGUID(&g, &h));
}

// NSIS asks for these two by their ordinals.
static void test_ordinals(void) {
    HMODULE w = LoadLibraryW(L"shlwapi.dll"), s = GetModuleHandleW(L"shell32.dll");
    BOOL(WINAPI * is_os)(DWORD) = (void *)GetProcAddress(w, (LPCSTR)437);
    BOOL(WINAPI * admin)(void) = (void *)GetProcAddress(s, (LPCSTR)680);
    BOOL member = FALSE;
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD n = sizeof sid;
    check("os ordinal", is_os && (void *)is_os == (void *)GetProcAddress(w, "IsOS"));
    check("os nt", is_os(1) && is_os(7) && is_os(18) && !is_os(0) && !is_os(17));
    check("os edition", is_os(29) != (is_os(19) || is_os(20)));
    check("os wow64", is_os(30) == (sizeof(void *) == 4));
    check("admin ordinal", admin && (void *)admin == (void *)GetProcAddress(s, "IsUserAnAdmin"));
    CreateWellKnownSid(WinBuiltinAdministratorsSid, NULL, sid, &n);
    CheckTokenMembership(NULL, sid, &member);
    check("admin", admin() == member);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    test_search(k);
    test_dep(k);
    test_ordinals();
    CoInitialize(NULL);
    test_windows();
    test_ole();
    CoUninitialize();
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
