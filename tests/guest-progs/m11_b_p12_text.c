// level: kernel32-only
// link: user32 gdi32
// M11 (D1314): the text calls of user32 - tabbed text, grayed text, DrawState,
// DrawCaption, the ANSI character and keyboard calls, and the small calls
// beside them (inverted rectangles, clipboard format lists, last errors).
//
// Self-checking. Each scenario comes from the function's page on Microsoft
// Learn; what the page leaves open and minwine decided is marked "inferred".
// Native run r2 (52106714478, D1419) ended at a DST_COMPLEX without a procedure;
// what comes after states() was not reached there.
// It draws into a DIB section of its own: no window is shown.

#include "m11_b_p12.h"

#define SIDE 200
static HDC dc;
static UINT *bits;

static void clear(void) {
    RECT all = {0, 0, SIDE, SIDE};
    FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
    SetTextColor(dc, 0);
    SetBkColor(dc, RGB(255, 255, 255));
    SetBkMode(dc, OPAQUE);
    SetTextAlign(dc, 0);
}

static UINT pixel(int x, int y) {
    GdiFlush();
    return bits[y * SIDE + x] & 0xFFFFFF;
}

// How many pixels of the rectangle have the DIB colour `c`, or do not.
static int count(int l, int t, int r, int b, UINT c, BOOL same) {
    int n = 0;
    for (int y = t; y < b; y++)
        for (int x = l; x < r; x++) n += (pixel(x, y) == c) == same;
    return n;
}
#define INK(l, t, r, b) count(l, t, r, b, 0xFFFFFF, FALSE)

static int width(const WCHAR *s) {
    SIZE z;
    GetTextExtentPoint32W(dc, s, lstrlenW(s), &z);
    return z.cx;
}

static void tabs(void) {
    TEXTMETRICW tm;
    GetTextMetricsW(dc, &tm);
    // Learn's "eight times the average character width" is not Windows' distance
    // for this font (run r2); it does not say which is.
    int eight = 8 * tm.tmAveCharWidth, a = width(L"a"), b = width(L"b");
    DWORD e = GetTabbedTextExtentW(dc, L"a\tb", 3, 0, NULL);
    minwine_own("no positions: eight average widths", LOWORD(e) == eight + b && HIWORD(e) == tm.tmHeight);
    minwine_own("a second tab goes to the next column", LOWORD(GetTabbedTextExtentW(dc, L"a\t\tb", 4, 0, NULL)) == 2 * eight + b);
    INT one = 50;
    check("one position is a distance", LOWORD(GetTabbedTextExtentW(dc, L"a\t\tb", 4, 1, &one)) == 100 + b);
    INT three[3] = {30, 45, 90};
    check("several positions are the stops", LOWORD(GetTabbedTextExtentW(dc, L"a\t\t\tb", 5, 3, three)) == 90 + b);
    check("a tab after text past a stop", LOWORD(GetTabbedTextExtentW(dc, L"\t\ta\tb", 5, 3, three)) == 90 + b);
    check("the count ends the string", LOWORD(GetTabbedTextExtentW(dc, L"ab", 1, 0, NULL)) == a);
    check("GetTabbedTextExtentA", GetTabbedTextExtentA(dc, "a\t\tb", 4, 1, &one) == GetTabbedTextExtentW(dc, L"a\t\tb", 4, 1, &one));
    check("a count below zero", GetTabbedTextExtentW(dc, L"ab", -3, 0, NULL) == 0);
    check("no DC", GetTabbedTextExtentW(NULL, L"ab", 2, 0, NULL) == 0);
    // TextOut does not kern (native run 51923981536, D1404), so neither does the
    // text between tabs: inferred, and Windows' width is another one (run r2),
    // which is not known.
    HFONT big = CreateFontW(-40, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
    HGDIOBJ before = SelectObject(dc, big);
    SIZE pairs;
    GetTextExtentPoint32W(dc, L"AVAVToTo", 8, &pairs);
    minwine_own("pairs that a font may kern are as wide as TextOut's",
          LOWORD(GetTabbedTextExtentW(dc, L"AVAVToTo", 8, 0, NULL)) == pairs.cx);
    DeleteObject(SelectObject(dc, before));

    clear();
    LONG s = TabbedTextOutW(dc, 10, 20, L"a\tb", 3, 1, &one, 10);
    check("TabbedTextOutW: the size of the string", LOWORD(s) == 50 + b && HIWORD(s) == tm.tmHeight);
    check("the pieces are at their stops", INK(10, 20, 10 + a, 60) && !INK(10 + a, 0, 60, SIDE) && INK(60, 20, 60 + b, 60));
    clear();
    TabbedTextOutA(dc, 10, 20, "a\tb", 3, 1, &one, 0);
    check("TabbedTextOutA: tabs from the origin", INK(10, 20, 10 + a, 60) && INK(50, 20, 50 + b, 60) && !INK(50 + b, 0, SIDE, SIDE));
    clear();
    SetTextAlign(dc, TA_UPDATECP | TA_RIGHT);
    MoveToEx(dc, 30, 40, NULL);
    TabbedTextOutW(dc, 0, 0, L"b", 1, 0, NULL, 0);
    POINT p;
    GetCurrentPositionEx(dc, &p);
    check("TA_UPDATECP starts at the current position and moves it", !INK(0, 0, 30, SIDE) && INK(30, 40, 30 + b, 80) &&
                                                                         p.x == 30 + b && p.y == 40 && GetTextAlign(dc) == (TA_UPDATECP | TA_RIGHT));
    clear();
    SetBkColor(dc, RGB(0, 255, 0));
    TabbedTextOutW(dc, 10, 20, L"a\tb", 3, 1, &one, 10);
    // Inferred: an opaque background goes on under a tab.
    check("the background of a tab", pixel(55, 25) == 0x00FF00);
}

static LPARAM got_data;
static int got_count;
static BOOL CALLBACK box(HDC h, LPARAM data, int n) {
    got_data = data;
    got_count = n;
    RECT r = {0, 0, 8, 8};
    FillRect(h, &r, GetStockObject(BLACK_BRUSH));
    return data != 1;
}

static void gray(void) {
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
    clear();
    check("GrayStringW: a procedure's image", GrayStringW(dc, red, box, 0x77, 5, 10, 10, 20, 20) && got_data == 0x77 && got_count == 5);
    // Every second pixel: which of the two is not documented.
    check("half of it is left, in the brush", count(10, 10, 18, 18, 0xFF0000, TRUE) == 32 && INK(0, 0, SIDE, SIDE) == 32);
    clear();
    check("a procedure that fails", !GrayStringW(dc, red, box, 1, 5, 10, 10, 20, 20) && !INK(0, 0, SIDE, SIDE));
    // The page prints "1"; its sentence is about a count that is no length,
    // taken as -1 (inferred). Windows did something else (run r2).
    minwine_own("a count of -1 shows its image as it is", GrayStringW(dc, red, box, 1, -1, 10, 10, 20, 20) && count(10, 10, 18, 18, 0xFF0000, TRUE) == 64);
    clear();
    SetTextColor(dc, RGB(0, 0, 255));
    check("a string of its own length and size", GrayStringA(dc, red, NULL, (LPARAM) "HHH", 0, 10, 10, 0, 0) && INK(10, 10, 10 + width(L"HHH"), 60) &&
                                                     !INK(10 + width(L"HHH"), 0, SIDE, SIDE) && !count(0, 0, SIDE, SIDE, 0x0000FF, TRUE));
    int half = INK(0, 0, SIDE, SIDE);
    clear();
    SetBkMode(dc, TRANSPARENT);
    TextOutW(dc, 10, 10, L"HHH", 3);
    int whole = INK(0, 0, SIDE, SIDE);
    check("it is thinner than the string", half > 0 && half < whole);
    clear();
    check("GrayStringW: a count", GrayStringW(dc, NULL, NULL, (LPARAM)L"HHH", 1, 10, 10, 0, 0) && !INK(10 + width(L"H"), 0, SIDE, SIDE));
    DeleteObject(red);
}

static int size_x, size_y;
static BOOL CALLBACK corner(HDC h, LPARAM data, WPARAM w, int cx, int cy) {
    size_x = cx, size_y = cy;
    RECT r = {0, 0, 4, 4};
    FillRect(h, &r, GetStockObject(BLACK_BRUSH));
    return data == 3 && w == 4;
}

// A system colour as the DIB has it.
static UINT dib(int color) {
    COLORREF c = GetSysColor(color);
    return RGB(GetBValue(c), GetGValue(c), GetRValue(c));
}

static void states(void) {
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0)), blue = CreateSolidBrush(RGB(0, 0, 255));
    clear();
    check("DrawStateA: DST_COMPLEX", DrawStateA(dc, NULL, corner, 3, 4, 20, 30, 10, 12, DST_COMPLEX | DSS_NORMAL) && size_x == 10 && size_y == 12 &&
                                         count(20, 30, 24, 34, 0, TRUE) == 16 && INK(0, 0, SIDE, SIDE) == 16);
    clear();
    check("DSS_MONO takes the brush", DrawStateA(dc, red, corner, 3, 4, 20, 30, 10, 12, DST_COMPLEX | DSS_MONO) &&
                                          count(20, 30, 24, 34, 0xFF0000, TRUE) == 16 && INK(0, 0, SIDE, SIDE) == 16);
    clear();
    RECT all = {0, 0, SIDE, SIDE};
    FillRect(dc, &all, GetStockObject(LTGRAY_BRUSH));
    // The offset of one pixel is inferred.
    check("DSS_DISABLED embosses", DrawStateA(dc, NULL, corner, 3, 4, 20, 30, 10, 12, DST_COMPLEX | DSS_DISABLED) &&
                                       count(20, 30, 24, 34, dib(COLOR_3DSHADOW), TRUE) == 16 && count(20, 30, 25, 35, dib(COLOR_3DHILIGHT), TRUE) == 7);
    clear();
    SetTextColor(dc, RGB(0, 0, 255));
    check("DSS_UNION dithers", DrawStateA(dc, NULL, corner, 3, 4, 20, 30, 10, 12, DST_COMPLEX | DSS_UNION) && INK(0, 0, SIDE, SIDE) == 8);

    HBITMAP bm = CreateCompatibleBitmap(dc, 6, 6);
    HDC mem = CreateCompatibleDC(dc);
    HGDIOBJ old = SelectObject(mem, bm);
    RECT six = {0, 0, 6, 6}, left = {0, 0, 3, 6};
    FillRect(mem, &six, GetStockObject(WHITE_BRUSH));
    FillRect(mem, &left, red);
    SelectObject(mem, old);
    DeleteDC(mem);
    clear();
    check("a bitmap in one colour", DrawStateW(dc, blue, NULL, (LPARAM)bm, 0, 5, 5, 0, 0, DST_BITMAP | DSS_MONO) &&
                                        count(5, 5, 8, 11, 0x0000FF, TRUE) == 18 && INK(0, 0, SIDE, SIDE) == 18);
    // An icon of a black square of 8 pixels in its upper left corner.
    BYTE and_bits[32 * 4], xor_bits[32 * 4];
    for (int i = 0; i < 128; i++) and_bits[i] = i / 4 < 8 && i % 4 == 0 ? 0 : 0xFF, xor_bits[i] = 0;
    HICON icon = CreateIcon(NULL, 32, 32, 1, 1, and_bits, xor_bits);
    clear();
    check("an icon in one colour, in its own size", DrawStateW(dc, blue, NULL, (LPARAM)icon, 0, 40, 40, 0, 0, DST_ICON | DSS_MONO) &&
                                                        count(40, 40, 48, 48, 0x0000FF, TRUE) == 64 && INK(0, 0, SIDE, SIDE) == 64);
    clear();
    DrawStateW(dc, NULL, NULL, (LPARAM)L"Wide", 0, 10, 10, 0, 0, DST_TEXT);
    int w = INK(0, 0, SIDE, SIDE);
    clear();
    check("DrawStateA: a string", DrawStateA(dc, NULL, NULL, (LPARAM) "Wide", 0, 10, 10, 0, 0, DST_TEXT) && w && INK(0, 0, SIDE, SIDE) == w);
    clear();
    check("a string's length", DrawStateA(dc, NULL, NULL, (LPARAM) "Wide", 1, 10, 10, 0, 0, DST_TEXT) && INK(10, 0, 10 + width(L"W"), SIDE) &&
                                   !INK(12 + width(L"W"), 0, SIDE, SIDE));
    clear();
    check("a string in one colour", DrawStateA(dc, red, NULL, (LPARAM) "&Wide", 0, 10, 10, 0, 0, DST_PREFIXTEXT | DSS_MONO) &&
                                        count(0, 0, SIDE, SIDE, 0xFF0000, TRUE) > 10 && count(0, 0, SIDE, SIDE, 0xFF0000, TRUE) == INK(0, 0, SIDE, SIDE));
    DestroyIcon(icon);
    DeleteObject(bm);
    DeleteObject(red);
    DeleteObject(blue);
}

static void captions(void) {
    reg(L"p12.text", DefWindowProcW);
    HWND w = CreateWindowExW(0, L"p12.text", L"HHHH", WS_CAPTION | WS_SYSMENU, 0, 0, 100, 100, HWND_MESSAGE, NULL, GetModuleHandleW(NULL), NULL);
    RECT r = {10, 10, 190, 30};
    clear();
    check("DrawCaption: an active one", DrawCaption(w, dc, &r, DC_ACTIVE) && pixel(12, 12) == dib(COLOR_ACTIVECAPTION) &&
                                            pixel(185, 27) == dib(COLOR_ACTIVECAPTION) && !INK(0, 0, SIDE, 10) && !INK(0, 30, SIDE, SIDE));
    check("an inactive one", DrawCaption(w, dc, &r, 0) && pixel(12, 12) == dib(COLOR_INACTIVECAPTION));
    int plain = count(10, 10, 190, 30, dib(COLOR_INACTIVECAPTION), FALSE);
    check("DC_TEXT", DrawCaption(w, dc, &r, DC_TEXT) && count(10, 10, 190, 30, dib(COLOR_INACTIVECAPTION), FALSE) > plain);
    check("DC_GRADIENT ends in the second colour", DrawCaption(w, dc, &r, DC_ACTIVE | DC_GRADIENT) && pixel(10, 20) != pixel(188, 20));
    FAILS("DrawCaption of no window", DrawCaption((HWND)(UINT_PTR)0x1234, dc, &r, 0), ERROR_INVALID_WINDOW_HANDLE);
    DestroyWindow(w);

    clear();
    RECT small = {5, 5, 9, 9};
    SetPixel(dc, 6, 6, RGB(255, 0, 0));
    check("InvertRect", InvertRect(dc, &small) && pixel(5, 5) == 0 && pixel(6, 6) == 0x00FFFF && pixel(9, 9) == 0xFFFFFF);
    check("InvertRect twice", InvertRect(dc, &small) && pixel(5, 5) == 0xFFFFFF && pixel(6, 6) == 0xFF0000);
}

// A focus rectangle's picture: which pixels it turned.
static UINT focus(int l, int t, int r, int b) {
    RECT box = {l, t, r, b};
    clear();
    if (!DrawFocusRect(dc, &box)) return 0;
    UINT sum = 1;
    for (int y = 0; y < SIDE; y++)
        for (int x = 0; x < SIDE; x++) sum = sum * 31 + (pixel(x, y) != 0xFFFFFF);
    BOOL drawn = INK(0, 0, SIDE, SIDE) > 0;
    DrawFocusRect(dc, &box);
    return drawn && !INK(0, 0, SIDE, SIDE) ? sum : 0;
}

// Rectangles as large as they can be are drawn where they can be seen.
static void huge(void) {
    const int most = 0x7FFFFFFF;
    UINT here = focus(5, 6, 1005, 1006), there = focus(-1001, -1002, 100, 101);
    check("DrawFocusRect up to the last coordinate", here && focus(5, 6, most, most) == here);
    check("and from the first ones", there && focus(-most, -most + 1, 100, 101) == there);
    clear();
    RECT all = {-most - 1, -most - 1, most, most};
    check("nothing of its border shows", DrawFocusRect(dc, &all) && !INK(0, 0, SIDE, SIDE));
    HWND w = CreateWindowExW(0, L"p12.text", L"H", WS_CAPTION, 0, 0, 100, 100, HWND_MESSAGE, NULL, GetModuleHandleW(NULL), NULL);
    check("a caption of that size", DrawCaption(w, dc, &all, DC_ACTIVE | DC_GRADIENT) && INK(0, 0, SIDE, SIDE) == SIDE * SIDE);
    DestroyWindow(w);
}

static void characters(void) {
    // Code page 1252 or UTF-8: the ASCII half is the same.
    check("IsCharAlphaA", IsCharAlphaA('q') && IsCharAlphaA('Q') && !IsCharAlphaA('7') && !IsCharAlphaA('_'));
    check("IsCharAlphaNumericA", IsCharAlphaNumericA('q') && IsCharAlphaNumericA('7') && !IsCharAlphaNumericA(' '));
    check("IsCharLowerA", IsCharLowerA('q') && !IsCharLowerA('Q') && !IsCharLowerA('7'));
    check("IsCharUpperA", IsCharUpperA('Q') && !IsCharUpperA('q') && !IsCharUpperA('7'));
    if (GetACP() == 1252) check("a letter past ASCII", IsCharAlphaA((char)0xE9) && IsCharLowerA((char)0xE9) && IsCharUpperA((char)0xC9));

    WCHAR wide[8] = L"------";
    char oem[4] = {'a', 0, (char)0x82, 'b'};
    WCHAR e = 0;
    MultiByteToWideChar(CP_OEMCP, 0, oem + 2, 1, &e, 1);
    check("OemToCharBuffW goes on past a NUL", OemToCharBuffW(oem, wide, 4) && wide[0] == 'a' && wide[1] == 0 && wide[2] == e && wide[3] == 'b' && wide[4] == '-');
    FAILS("OemToCharBuffW in place", OemToCharBuffW((char *)wide, wide, 4), ERROR_INVALID_ADDRESS);
}

static void keyboard(void) {
    HKL us = LoadKeyboardLayoutW(L"00000409", KLF_NOTELLSHELL);
    check("VkKeyScanExA", VkKeyScanExA('A', us) == (0x100 | 'A') && VkKeyScanExA('a', us) == 'A' && VkKeyScanExA('@', us) == (0x100 | '2'));
    BYTE keys[256] = {0};
    WORD c = 0;
    check("ToAsciiEx", ToAsciiEx('A', 0x1E, keys, &c, 0, us) == 1 && (char)c == 'a');
    keys[VK_SHIFT] = 0x80;
    check("ToAsciiEx with Shift", ToAsciiEx('2', 3, keys, &c, 0, us) == 1 && (char)c == '@' && ToAsciiEx(VK_F5, 0x3F, keys, &c, 0, us) == 0);
    HKL before = ActivateKeyboardLayout(us, 0);
    check("OemKeyScan", OemKeyScan('a') == 0x1E && OemKeyScan('A') == 0x1001E && OemKeyScan(' ') == 0x39);
    check("OemKeyScan: no key", OemKeyScan(0xE1) == (DWORD)-1);
    HKL(WINAPI * load)(HKL, PCWSTR, ULONG) = USER32(HKL(WINAPI *)(HKL, PCWSTR, ULONG), "LoadKeyboardLayoutEx");
    // Undocumented; phnt has the signature.
    check("LoadKeyboardLayoutEx", load(us, L"00000409", KLF_NOTELLSHELL) == us && load(NULL, L"00000409", KLF_NOTELLSHELL) == us);
    ActivateKeyboardLayout(before, 0);
    BOOL(WINAPI * dbcs)(void) = USER32(BOOL(WINAPI *)(void), "CheckDBCSEnabledExt");
    check("CheckDBCSEnabledExt", !dbcs() == !GetSystemMetrics(SM_DBCSENABLED));
}

static void cursor_file(void) {
    // A 32 by 32 cursor of one bit, its hot spot at 5, 9.
    static BYTE f[22 + 40 + 8 + 256];
    WORD *h = (WORD *)f;
    h[1] = 2, h[2] = 1;
    f[6] = f[7] = 32, f[8] = 2;
    *(WORD *)(f + 10) = 5, *(WORD *)(f + 12) = 9;
    *(DWORD *)(f + 14) = sizeof f - 22, *(DWORD *)(f + 18) = 22;
    BITMAPINFOHEADER *b = (BITMAPINFOHEADER *)(f + 22);
    b->biSize = 40, b->biWidth = 32, b->biHeight = 64, b->biPlanes = 1, b->biBitCount = 1;
    char dir[MAX_PATH], path[MAX_PATH];
    GetTempPathA(sizeof dir, dir);
    GetTempFileNameA(dir, "p12", 0, path);
    HANDLE file = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD n;
    WriteFile(file, f, sizeof f, &n, NULL);
    CloseHandle(file);
    HCURSOR c = LoadCursorFromFileA(path);
    ICONINFO i = {0};
    check("LoadCursorFromFileA", c && GetIconInfo(c, &i) && !i.fIcon && i.xHotspot == 5 && i.yHotspot == 9);
    DeleteObject(i.hbmMask);
    if (i.hbmColor) DeleteObject(i.hbmColor);
    DestroyCursor(c);
    DeleteFileA(path);
    FAILS("a file that is not there", LoadCursorFromFileA(path), ERROR_FILE_NOT_FOUND);
}

static void small_calls(void) {
    DEVMODEA a = {0};
    DEVMODEW w = {0};
    a.dmSize = sizeof a, w.dmSize = sizeof w;
    BOOL ra = EnumDisplaySettingsExA(NULL, ENUM_CURRENT_SETTINGS, &a, 0), rw = EnumDisplaySettingsExW(NULL, ENUM_CURRENT_SETTINGS, &w, 0);
    check("EnumDisplaySettingsExA", ra == rw && a.dmPelsWidth == w.dmPelsWidth && a.dmPelsHeight == w.dmPelsHeight && a.dmBitsPerPel == w.dmBitsPerPel);

    SetLastErrorEx(4711, SLE_ERROR);
    check("SetLastErrorEx", GetLastError() == 4711);
    SetMessageExtraInfo(0x1234);
    check("SetMessageExtraInfo", GetMessageExtraInfo() == 0x1234 && SetMessageExtraInfo(5) == 0x1234 && GetMessageExtraInfo() == 5);

    struct {
        DWORD size, type, reserved;
        GUID guid;
        char name[4];
    } filter = {sizeof filter, 5, 0, {0}, {0}};
    HWND h = CreateWindowExW(0, L"p12.text", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    HDEVNOTIFY d = RegisterDeviceNotificationA(h, &filter, 0);
    check("RegisterDeviceNotificationA", d && UnregisterDeviceNotification(d));
    FAILS("RegisterDeviceNotificationA without a filter", RegisterDeviceNotificationA(h, NULL, 0), ERROR_INVALID_PARAMETER);

    UINT list[2] = {CF_DIB, CF_TEXT}, all[16], have = 0;
    OpenClipboard(h);
    EmptyClipboard();
    check("GetPriorityClipboardFormat: an empty clipboard", GetPriorityClipboardFormat(list, 2) == 0);
    HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, 4);
    lstrcpyA(GlobalLock(g), "abc");
    GlobalUnlock(g);
    SetClipboardData(CF_TEXT, g);
    check("GetPriorityClipboardFormat", GetPriorityClipboardFormat(list, 2) == CF_TEXT && GetPriorityClipboardFormat(list, 1) == -1);
    CloseClipboard();
    BOOL ok = GetUpdatedClipboardFormats(all, 16, &have), text = FALSE;
    for (UINT i = 0; i < have && i < 16; i++) text |= all[i] == CF_TEXT;
    check("GetUpdatedClipboardFormats", ok && text && (int)have == CountClipboardFormats());
    // Inferred: the error.
    FAILS("no room for the formats", GetUpdatedClipboardFormats(all, 0, &have), ERROR_INSUFFICIENT_BUFFER);
    DestroyWindow(h);
}

void entry(void) {
    begin();
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), SIDE, -SIDE, 1, 32}};
    dc = CreateCompatibleDC(NULL);
    HBITMAP b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    SelectObject(dc, b);
    // One coverage per pixel, black or white.
    HFONT f = CreateFontW(-16, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
    SelectObject(dc, f);
    tabs();
    gray();
    states();
    captions();
    huge();
    characters();
    keyboard();
    cursor_file();
    small_calls();
    end();
}
