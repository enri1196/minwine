// level: kernel32-only
// arch: x86
// link: user32 gdi32 ole32 oleaut32 shell32 comctl32 advapi32 uuid
//
// M11 WoW64 slice 4 (D1115, D1116): a 32-bit program over the 32-bit user32,
// gdi32, ole32, oleaut32, shell32 and comctl32. Every structure it passes is
// the x86 one, so a wrong width shows as a wrong field. Self-checking against
// documented Windows behaviour (the case has `oracle = no`): it prints
// "FAIL <check>" for each check that does not hold and exits with the number
// of failures.
//
//   class    RegisterClassExW's 48-byte WNDCLASSEXW, another size refused,
//            GetClassInfoExW and GetClassInfoW
//   window   WM_NCCREATE's CREATESTRUCTW, the user data and procedure longs,
//            CallWindowProcW, an A class and WM_SETTEXT, a window's text
//   message  the 28-byte MSG of a posted message, a sent message from another
//            thread, a timer, MsgWaitForMultipleObjects over a handle, WM_QUIT
//   format   wsprintfW and wsprintfA, with a 64-bit argument
//   menu     MENUITEMINFOW (48 and 44 bytes), MENUINFO, a submenu
//   cursor   a system cursor, CreateIconIndirect and GetIconInfo
//   accel    CreateAcceleratorTableW and CopyAcceleratorTableW
//   gdi      CreateDIBSection's bits, GetObject's x86 sizes (BITMAP,
//            DIBSECTION, LOGBRUSH, EXTLOGPEN), GetOutlineTextMetricsW
//   ole      a stream's 64-bit seek through its vtable, a GUID's text, BSTRs,
//            a VARIANT conversion, a SAFEARRAY
//   shell    the 32-bit Program Files folder, the common controls' DLL
//
// The windows are message-only ones: it needs no display. No address,
// handle or path is printed.

#define COBJMACROS
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <ole2.h>
#include <shlobj.h>
#include <stddef.h>

static int failures;

static void out(const char *s) {
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, lstrlenA(s), &n, 0);
}

static void check(const char *name, BOOL ok) {
    if (!ok) {
        out("FAIL ");
        out(name);
        out("\r\n");
        failures++;
    }
}

// No CRT: the compiler's own calls.
void *memset(void *p, int c, size_t n) {
    volatile BYTE *b = p;
    while (n--) {
        *b++ = (BYTE)c;
    }
    return p;
}

void *memcpy(void *to, const void *from, size_t n) {
    volatile BYTE *d = to;
    const BYTE *s = from;
    while (n--) {
        *d++ = *s++;
    }
    return to;
}

// ---------------------------------------------------------- class, window

static const WCHAR CLASS[] = L"wow64-class";
static int param;
static BOOL nccreate_ok;
static LRESULT sent_l;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NCCREATE) {
        const CREATESTRUCTW *c = (const CREATESTRUCTW *)l;
        nccreate_ok = c->lpCreateParams == &param && c->x == 1 && c->y == 2 && c->cx == 30 && c->cy == 40 &&
                      c->hwndParent == HWND_MESSAGE && c->hInstance == GetModuleHandleW(0) &&
                      lstrcmpW(c->lpszName, L"title") == 0 && lstrcmpW(c->lpszClass, CLASS) == 0;
    }
    if (m == WM_APP + 1) {
        sent_l = l;
        return (LRESULT)w - 5;
    }
    return DefWindowProcW(h, m, w, l);
}

static WNDPROC previous;

static LRESULT CALLBACK subclass(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_APP + 1) {
        return CallWindowProcW(previous, h, m, w, l) * 2;
    }
    return CallWindowProcW(previous, h, m, w, l);
}

static HWND classes_and_windows(void) {
    HINSTANCE self = GetModuleHandleW(0);
    WNDCLASSEXW c = {sizeof c, CS_DBLCLKS, proc, 0, 8, self, 0, 0, (HBRUSH)(COLOR_WINDOW + 1), 0, CLASS, 0};
    c.cbSize = 80;
    SetLastError(0);
    check("class.x64_size", !RegisterClassExW(&c) && GetLastError() == ERROR_INVALID_PARAMETER);
    c.cbSize = sizeof c;
    check("class.register", sizeof c == 48 && RegisterClassExW(&c) != 0);
    WNDCLASSEXW g;
    memset(&g, 0, sizeof g);
    g.cbSize = sizeof g;
    check("class.info", GetClassInfoExW(self, CLASS, &g) && g.lpfnWndProc == proc && g.style == CS_DBLCLKS &&
                            g.cbWndExtra == 8 && g.hInstance == self && g.hbrBackground == c.hbrBackground);
    WNDCLASSW small;
    check("class.info_small", sizeof small == 40 && GetClassInfoW(self, CLASS, &small) && small.lpfnWndProc == proc &&
                                  small.cbWndExtra == 8 && small.hInstance == self &&
                                  small.hbrBackground == c.hbrBackground);

    HWND h = CreateWindowExW(0, CLASS, L"title", 0, 1, 2, 30, 40, HWND_MESSAGE, 0, self, &param);
    check("window.create", h != 0 && IsWindow(h));
    check("window.nccreate", nccreate_ok);
    check("window.userdata", SetWindowLongW(h, GWL_USERDATA, (LONG)0x89ABCDEF) == 0 &&
                                 (DWORD)GetWindowLongW(h, GWL_USERDATA) == 0x89ABCDEF);
    check("window.extra", SetWindowLongW(h, 4, -7) == 0 && GetWindowLongW(h, 4) == -7);
    check("window.instance", (HINSTANCE)GetWindowLongW(h, GWL_HINSTANCE) == self);
    check("window.send", SendMessageW(h, WM_APP + 1, 3, -9) == -2 && sent_l == -9);
    previous = (WNDPROC)SetWindowLongW(h, GWL_WNDPROC, (LONG)subclass);
    check("window.subclass", previous == proc && SendMessageW(h, WM_APP + 1, 3, 1) == -4);
    WCHAR text[16];
    check("window.text", GetWindowTextW(h, text, 16) == 5 && lstrcmpW(text, L"title") == 0);

    WNDCLASSA a = {0, DefWindowProcA, 0, 0, self, 0, 0, 0, 0, "wow64-ansi"};
    check("window.ansi_class", RegisterClassA(&a) != 0);
    HWND ha = CreateWindowExA(0, "wow64-ansi", "first", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, self, 0);
    char s[16];
    check("window.ansi_text", ha && SendMessageA(ha, WM_SETTEXT, 0, (LPARAM) "second") &&
                                  SendMessageW(ha, WM_GETTEXTLENGTH, 0, 0) == 6 &&
                                  GetWindowTextA(ha, s, sizeof s) == 6 && lstrcmpA(s, "second") == 0);
    check("window.destroy", DestroyWindow(ha) && !IsWindow(ha));
    return h;
}

// ---------------------------------------------------------------- message

static DWORD WINAPI sender(LPVOID p) {
    return (DWORD)SendMessageW((HWND)p, WM_APP + 1, 21, 0x7FFFFFFF);
}

static void messages(HWND h) {
    MSG m[2];
    memset(m, 0xEE, sizeof m);
    check("message.post", PostMessageW(h, WM_APP + 2, 0x80000001, -4));
    check("message.get", GetMessageW(m, h, WM_APP + 2, WM_APP + 2) == TRUE && sizeof(MSG) == 28 && m[0].hwnd == h &&
                             m[0].message == WM_APP + 2 && m[0].wParam == 0x80000001 && m[0].lParam == -4);
    check("message.size", *(DWORD *)&m[1] == 0xEEEEEEEE);
    check("message.dispatch", DispatchMessageW(m) == 0);

    HANDLE t = CreateThread(0, 0, sender, h, 0, 0);
    DWORD code = 0;
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 10000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) {
        while (PeekMessageW(m, 0, 0, 0, PM_REMOVE)) {
            DispatchMessageW(m);
        }
    }
    check("message.sent", GetExitCodeThread(t, &code) && code == 32 && sent_l == 0x7FFFFFFF);
    CloseHandle(t);

    check("message.timer", SetTimer(h, 77, 10, 0) == 77 && GetMessageW(m, h, WM_TIMER, WM_TIMER) == TRUE &&
                               m[0].wParam == 77 && m[0].lParam == 0 && KillTimer(h, 77));
    HANDLE e = CreateEventW(0, TRUE, TRUE, 0);
    check("message.wait_event", MsgWaitForMultipleObjects(1, &e, FALSE, 0, 0) == WAIT_OBJECT_0);
    CloseHandle(e);
    PostQuitMessage(9);
    check("message.quit", GetMessageW(m, 0, 0, 0) == 0 && m[0].message == WM_QUIT && m[0].wParam == 9);
}

static void format(void) {
    WCHAR w[64];
    char a[64];
    int n = wsprintfW(w, L"%d %s %hs %c %08X %I64d|%u", -3, L"wide", "ansi", L'z', 0xBEEF, 0x123456789ALL, 7u);
    check("format.wide", lstrcmpW(w, L"-3 wide ansi z 0000BEEF 78187493530|7") == 0 && n == lstrlenW(w));
    n = wsprintfA(a, "%s %ls %lu", "a", L"b", 4000000000ul);
    check("format.ansi", lstrcmpA(a, "a b 4000000000") == 0 && n == 14);
}

// --------------------------------------------------- menu, cursor, accel

static void menus(void) {
    HMENU m = CreatePopupMenu(), sub = CreatePopupMenu();
    check("menu.create", m && sub && IsMenu(m) && !IsMenu((HMENU)1));
    MENUITEMINFOW i;
    memset(&i, 0, sizeof i);
    i.cbSize = sizeof i;
    i.fMask = MIIM_ID | MIIM_STRING | MIIM_DATA | MIIM_SUBMENU;
    i.wID = 41;
    i.dwItemData = 0x87654321;
    i.hSubMenu = sub;
    i.dwTypeData = (LPWSTR)L"&Item";
    check("menu.insert", sizeof i == 48 && InsertMenuItemW(m, 0, TRUE, &i) && GetMenuItemCount(m) == 1);
    WCHAR text[16];
    MENUITEMINFOW g[2];
    memset(g, 0xEE, sizeof g);
    g[0].cbSize = 44;
    g[0].fMask = i.fMask;
    g[0].dwTypeData = text;
    g[0].cch = 16;
    check("menu.info", GetMenuItemInfoW(m, 0, TRUE, g) && g[0].cbSize == 44 && g[0].wID == 41 &&
                           g[0].dwItemData == 0x87654321 && g[0].hSubMenu == sub && g[0].cch == 5 &&
                           lstrcmpW(text, L"&Item") == 0 && (DWORD)g[0].hbmpItem == 0xEEEEEEEE);
    g[0].cbSize = 80;
    SetLastError(0);
    check("menu.x64_size", !GetMenuItemInfoW(m, 0, TRUE, g) && GetLastError() == ERROR_INVALID_PARAMETER);
    check("menu.submenu", GetSubMenu(m, 0) == sub);
    MENUINFO mi = {sizeof mi, MIM_MENUDATA | MIM_STYLE, MNS_NOCHECK, 0, 0, 0, 0xFEDCBA98};
    check("menu.set_menu_info", sizeof mi == 28 && SetMenuInfo(m, &mi));
    MENUINFO mg;
    memset(&mg, 0, sizeof mg);
    mg.cbSize = sizeof mg;
    mg.fMask = MIM_MENUDATA | MIM_STYLE;
    check("menu.get_menu_info", GetMenuInfo(m, &mg) && mg.dwMenuData == 0xFEDCBA98 && mg.dwStyle == MNS_NOCHECK);
    check("menu.destroy", DestroyMenu(m) && !IsMenu(m) && !IsMenu(sub));
}

static void cursors(void) {
    HCURSOR arrow = LoadCursorW(0, (LPCWSTR)IDC_ARROW);
    check("cursor.system", arrow && LoadCursorW(0, (LPCWSTR)IDC_ARROW) == arrow);
    HBITMAP mask = CreateBitmap(16, 16, 1, 1, 0), color = CreateBitmap(16, 16, 1, 32, 0);
    ICONINFO i = {FALSE, 3, 4, mask, color};
    HICON c = CreateIconIndirect(&i);
    ICONINFO g;
    memset(&g, 0, sizeof g);
    check("cursor.indirect", sizeof i == 20 && c != 0);
    check("cursor.info", GetIconInfo(c, &g) && !g.fIcon && g.xHotspot == 3 && g.yHotspot == 4 && g.hbmMask &&
                             g.hbmColor && g.hbmMask != mask);
    BITMAP b;
    check("cursor.bitmap", GetObjectW(g.hbmColor, sizeof b, &b) == sizeof b && b.bmWidth == 16 && b.bmHeight == 16);
    DeleteObject(g.hbmMask);
    DeleteObject(g.hbmColor);
    check("cursor.destroy", DestroyCursor(c));

    ACCEL a[2] = {{FVIRTKEY | FCONTROL, 'S', 100}, {FVIRTKEY, VK_F1, 101}}, back[2];
    HACCEL t = CreateAcceleratorTableW(a, 2);
    check("accel.create", t && CopyAcceleratorTableW(t, 0, 0) == 2);
    check("accel.copy", CopyAcceleratorTableW(t, back, 2) == 2 && back[0].cmd == 100 && back[1].key == VK_F1);
    check("accel.destroy", DestroyAcceleratorTable(t));
}

// -------------------------------------------------------------------- gdi

static void gdi(void) {
    HDC dc = CreateCompatibleDC(0);
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 8;
    bi.bmiHeader.biHeight = -4;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    void *guard[2] = {0, (void *)0x5A5A5A5A};
    HBITMAP b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &guard[0], 0, 0);
    DWORD *bits = guard[0];
    check("gdi.section", b && bits && guard[1] == (void *)0x5A5A5A5A);
    if (!b || !bits) {
        return;
    }
    HGDIOBJ old = SelectObject(dc, b);
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
    RECT r = {0, 0, 4, 4};
    FillRect(dc, &r, red);
    // GetPixel ends the batch before the bits are read.
    check("gdi.pixels", GetPixel(dc, 1, 1) == RGB(255, 0, 0) && (bits[0] & 0xFFFFFF) == 0xFF0000 &&
                            (bits[5] & 0xFFFFFF) == 0);
    BITMAP bm;
    check("gdi.bitmap", sizeof bm == 24 && GetObjectW(b, 0, 0) == 24 && GetObjectW(b, sizeof bm, &bm) == 24 &&
                            bm.bmWidth == 8 && bm.bmHeight == 4 && bm.bmWidthBytes == 32 && bm.bmBits == bits);
    DIBSECTION ds;
    check("gdi.dibsection", sizeof ds == 84 && GetObjectW(b, sizeof ds, &ds) == 84 && ds.dsBm.bmBits == bits &&
                                ds.dsBmih.biBitCount == 32 && ds.dshSection == 0);
    LOGBRUSH lb;
    check("gdi.logbrush", sizeof lb == 12 && GetObjectW(red, 0, 0) == 12 && GetObjectW(red, sizeof lb, &lb) == 12 &&
                              lb.lbStyle == BS_SOLID && lb.lbColor == RGB(255, 0, 0));
    LOGBRUSH solid = {BS_SOLID, RGB(1, 2, 3), 0};
    DWORD style[2] = {5, 6};
    HPEN pen = ExtCreatePen(PS_GEOMETRIC | PS_USERSTYLE, 3, &solid, 2, style);
    struct {
        EXTLOGPEN p;
        DWORD more[4];
    } ep;
    int n = GetObjectW(pen, sizeof ep, &ep);
    check("gdi.extlogpen", pen && n == (int)offsetof(EXTLOGPEN, elpStyleEntry) + 8 && ep.p.elpWidth == 3 &&
                               ep.p.elpColor == RGB(1, 2, 3) && ep.p.elpNumEntries == 2 &&
                               ep.p.elpStyleEntry[0] == 5 && ep.more[0] == 6);
    DeleteObject(pen);

    union {
        OUTLINETEXTMETRICW m;
        BYTE bytes[2048];
    } o;
    UINT need = GetOutlineTextMetricsW(dc, 0, 0);
    // The system font of a memory DC is a bitmap font: no outline metrics.
    LOGFONTW lf;
    memset(&lf, 0, sizeof lf);
    lf.lfHeight = -20;
    lstrcpyW(lf.lfFaceName, L"Arial");
    HFONT f = CreateFontIndirectW(&lf);
    HGDIOBJ of = SelectObject(dc, f);
    need = GetOutlineTextMetricsW(dc, 0, 0);
    if (need) {
        const WCHAR *face = 0;
        UINT got = need <= sizeof o ? GetOutlineTextMetricsW(dc, sizeof o, &o.m) : 0;
        if (got) {
            face = (const WCHAR *)(o.bytes + (UINT_PTR)o.m.otmpFamilyName);
        }
        check("gdi.outline", sizeof o.m == 216 && got == need && o.m.otmSize == need && o.m.otmEMSquare != 0 &&
                                 (UINT_PTR)o.m.otmpFamilyName >= sizeof o.m && (UINT_PTR)o.m.otmpFullName < need &&
                                 face && *face);
    }
    SelectObject(dc, of);
    DeleteObject(f);
    SelectObject(dc, old);
    check("gdi.delete", DeleteObject(b) && DeleteObject(red) && DeleteDC(dc));
}

// ---------------------------------------------------------- ole, shell

static void ole(void) {
    check("ole.init", SUCCEEDED(CoInitializeEx(0, COINIT_APARTMENTTHREADED)));
    IStream *s = 0;
    check("ole.stream", CreateStreamOnHGlobal(0, TRUE, &s) == S_OK && s);
    if (s) {
        ULONG n = 0;
        ULARGE_INTEGER at;
        LARGE_INTEGER to;
        check("ole.write", IStream_Write(s, "0123456789", 10, &n) == S_OK && n == 10);
        to.QuadPart = -4;
        check("ole.seek", IStream_Seek(s, to, STREAM_SEEK_END, &at) == S_OK && at.QuadPart == 6);
        char c[4];
        check("ole.read", IStream_Read(s, c, 4, &n) == S_OK && n == 4 && c[0] == '6');
        STATSTG st;
        check("ole.stat", IStream_Stat(s, &st, STATFLAG_NONAME) == S_OK && st.cbSize.QuadPart == 10);
        ULARGE_INTEGER size;
        size.QuadPart = 5;
        check("ole.set_size", IStream_SetSize(s, size) == S_OK && IStream_Stat(s, &st, STATFLAG_NONAME) == S_OK &&
                                  st.cbSize.QuadPart == 5);
        check("ole.release", IStream_Release(s) == 0);
    }
    LPOLESTR text = 0;
    check("ole.guid", StringFromCLSID(&IID_IStream, &text) == S_OK &&
                          lstrcmpW(text, L"{0000000C-0000-0000-C000-000000000046}") == 0);
    CoTaskMemFree(text);
    BSTR b = SysAllocStringLen(L"abcdef", 4);
    check("ole.bstr", b && SysStringLen(b) == 4 && ((DWORD *)b)[-1] == 8 && lstrcmpW(b, L"abcd") == 0);
    VARIANT v, w;
    VariantInit(&v);
    VariantInit(&w);
    v.vt = VT_I4;
    v.lVal = -12;
    check("ole.variant", sizeof v == 16 && VariantChangeType(&w, &v, 0, VT_BSTR) == S_OK && w.vt == VT_BSTR &&
                             lstrcmpW(w.bstrVal, L"-12") == 0);
    VariantClear(&w);
    SAFEARRAY *a = SafeArrayCreateVector(VT_BSTR, 1, 3);
    LONG i = 2;
    BSTR *data = 0;
    check("ole.safearray", a && SafeArrayPutElement(a, &i, b) == S_OK && SafeArrayAccessData(a, (void **)&data) == S_OK &&
                               !data[0] && data[1] && data[1] != b && lstrcmpW(data[1], L"abcd") == 0 &&
                               SafeArrayUnaccessData(a) == S_OK && SafeArrayDestroy(a) == S_OK);
    SysFreeString(b);
    CoUninitialize();
}

static void shell(HWND h) {
    WCHAR p[MAX_PATH];
    check("shell.program_files", SHGetFolderPathW(0, CSIDL_PROGRAM_FILES, 0, 0, p) == S_OK &&
                                     lstrcmpiW(p, L"C:\\Program Files (x86)") == 0);
    check("shell.system", SHGetFolderPathW(0, CSIDL_SYSTEM, 0, 0, p) == S_OK &&
                              lstrcmpiW(p, L"C:\\Windows\\System32") == 0);
    INITCOMMONCONTROLSEX ic = {sizeof ic, ICC_BAR_CLASSES};
    BOOL ready = InitCommonControlsEx(&ic);
    HWND bar = CreateWindowExW(0, TOOLBARCLASSNAMEW, 0, WS_CHILD, 0, 0, 200, 30, h, 0, GetModuleHandleW(0), 0);
    check("shell.controls", ready && bar);
    TBBUTTON b = {I_IMAGENONE, 7, TBSTATE_ENABLED, BTNS_BUTTON, {0, 0}, 0x87654321, (INT_PTR)L"Seven"};
    SendMessageW(bar, TB_BUTTONSTRUCTSIZE, sizeof b, 0);
    check("shell.toolbar_add", sizeof b == 20 && SendMessageW(bar, TB_ADDBUTTONSW, 1, (LPARAM)&b) &&
                                   SendMessageW(bar, TB_BUTTONCOUNT, 0, 0) == 1);
    WCHAR text[16];
    TBBUTTONINFOW ti = {sizeof ti, TBIF_LPARAM | TBIF_TEXT | TBIF_STATE};
    ti.pszText = text;
    ti.cchText = 16;
    check("shell.toolbar_info", SendMessageW(bar, TB_GETBUTTONINFOW, 7, (LPARAM)&ti) == 0 && ti.lParam == 0x87654321 &&
                                    ti.fsState == TBSTATE_ENABLED && lstrcmpW(text, L"Seven") == 0);
    DestroyWindow(bar);
}

void entry(void) {
    HWND h = classes_and_windows();
    messages(h);
    format();
    menus();
    cursors();
    gdi();
    ole();
    shell(h);
    check("window.destroyed", DestroyWindow(h) && UnregisterClassW(CLASS, GetModuleHandleW(0)));
    ExitProcess(failures);
}
