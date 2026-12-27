// level: kernel32-only
// link: user32 gdi32
// rc: m11_b_p12_icons.rc
// M11 (D1314): GetIconInfoEx, CopyIcon, SetSystemCursor, GetCursorFrameInfo
// and PrivateExtractIconEx.
//
// Self-checking. The scenarios come from Microsoft Learn's pages of the first
// three (ICONINFOEX: the module, and the resource's id or else its name; the
// cursor given to SetSystemCursor is destroyed) and from the declarations of
// the other two in phnt. The error codes are inferred; native run r2
// (52106714478, D1419) answered what is marked so.

#include "m11_b_p12.h"

static HINSTANCE self;

static void drop(ICONINFOEXW *i) {
    DeleteObject(i->hbmMask);
    if (i->hbmColor) DeleteObject(i->hbmColor);
}

static BOOL ends(const WCHAR *s, const WCHAR *end) {
    int a = lstrlenW(s), b = lstrlenW(end);
    return a >= b && !lstrcmpiW(s + a - b, end);
}

static int width(HICON h) {
    ICONINFO i;
    BITMAP b;
    if (!GetIconInfo(h, &i)) return 0;
    GetObjectW(i.hbmMask, sizeof b, &b);
    DeleteObject(i.hbmMask);
    if (i.hbmColor) DeleteObject(i.hbmColor);
    return b.bmWidth;
}

static void info(void) {
    static ICONINFOEXW w;
    static ICONINFOEXA a;
    static WCHAR me[MAX_PATH];
    HICON number = LoadIconW(self, MAKEINTRESOURCEW(101)), named = LoadIconW(self, L"P12NAMED");
    GetModuleFileNameW(self, me, MAX_PATH);
    w.cbSize = sizeof w;
    check("an icon loaded by number", GetIconInfoExW(number, &w));
    check("is an icon, its hot spot in the middle", w.fIcon && w.xHotspot == 16 && w.yHotspot == 16);
    check("has its bitmaps", w.hbmMask && w.hbmColor);
    check("has the resource's id and no name", w.wResID == 101 && !w.szResName[0]);
    check("comes from this program", !lstrcmpiW(w.szModName, me));
    drop(&w);
    check("an icon loaded by name", GetIconInfoExW(named, &w));
    check("has the resource's name and no id", !w.wResID && !lstrcmpiW(w.szResName, L"P12NAMED"));
    drop(&w);
    a.cbSize = sizeof a;
    check("the ANSI form", GetIconInfoExA(named, &a));
    check("has the ANSI name", !a.wResID && !lstrcmpiA(a.szResName, "P12NAMED"));
    char *end = a.szModName + lstrlenA(a.szModName);
    minwine_own("and the ANSI module", end - a.szModName > 4 && !lstrcmpiA(end - 4, ".exe"));
    DeleteObject(a.hbmMask);
    DeleteObject(a.hbmColor);
    check("a system icon", GetIconInfoExW(LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION), &w));
    minwine_own("comes from user32", w.wResID == 32512 && ends(w.szModName, L"\\user32.dll"));
    drop(&w);
    BYTE and[32] = {0}, xor[32] = {0};
    HICON made = CreateIcon(self, 16, 16, 1, 1, and, xor);
    check("an icon made from bits", GetIconInfoExW(made, &w));
    check("comes from no resource", !w.wResID && !w.szResName[0] && !w.szModName[0]);
    drop(&w);
    w.cbSize = sizeof w - 4;
    check("another cbSize is refused", !GetIconInfoExW(made, &w));
    w.cbSize = sizeof w;
    FAILS("no icon", GetIconInfoExW(NULL, &w), ERROR_INVALID_CURSOR_HANDLE);

    HICON copy = CopyIcon(made);
    check("CopyIcon makes another icon", copy && copy != made && width(copy) == 16);
    check("that is the program's to destroy", DestroyIcon(copy));
    check("and the first one stays", width(made) == 16 && DestroyIcon(made));
    FAILS("CopyIcon of a destroyed icon", CopyIcon(made), ERROR_INVALID_CURSOR_HANDLE);
}

static void system_cursor(void) {
    ICONINFO i;
    BYTE and[32] = {0}, xor[32] = {0};
    HCURSOR cross = LoadCursorW(NULL, (LPCWSTR)IDC_CROSS);
    HCURSOR mine = CreateCursor(self, 3, 5, 16, 16, and, xor);
    check("SetSystemCursor", SetSystemCursor(mine, 32515));
    check("destroys the cursor it was given", !GetIconInfo(mine, &i));
    check("the system cursor keeps its handle", LoadCursorW(NULL, (LPCWSTR)IDC_CROSS) == cross);
    check("and has the new hot spot", GetIconInfo(cross, &i) && !i.fIcon && i.xHotspot == 3 && i.yHotspot == 5);
    DeleteObject(i.hbmMask);
    check("and the new size", width(cross) == 16);
    HCURSOR other = CreateCursor(self, 0, 0, 16, 16, and, xor);
    check("no such system cursor", !SetSystemCursor(other, 1));
    check("leaves the cursor alone", DestroyCursor(other));
    OWN_FAILS("no cursor", SetSystemCursor(NULL, 32515), ERROR_INVALID_CURSOR_HANDLE);
}

static void frames(void) {
    typedef HCURSOR(WINAPI * Frame)(HCURSOR, LPCWSTR, UINT, DWORD *, LONG *);
    Frame frame = USER32(Frame, "GetCursorFrameInfo");
    HCURSOR arrow = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    DWORD rate = 77;
    LONG steps = 77;
    check("a plain cursor's first frame is itself", frame(arrow, NULL, 0, &rate, &steps) == arrow);
    check("and it has one, for no time", rate == 0 && steps == 1);
    // Windows answers a cursor (run r2).
    check("another step has a cursor too", frame(arrow, NULL, 1, &rate, &steps) != NULL);
    rate = steps = 77;
    minwine_own("without a cursor the name is loaded", frame(NULL, (LPCWSTR)IDC_ARROW, 0, &rate, &steps) == arrow);
    check("and the numbers are not written", rate == 77 && steps == 77);
}

static void extract(void) {
    typedef UINT(WINAPI * ExtractW)(LPCWSTR, LONG, HICON *, HICON *, UINT);
    typedef UINT(WINAPI * ExtractA)(LPCSTR, LONG, HICON *, HICON *, UINT);
    ExtractW w = USER32(ExtractW, "PrivateExtractIconExW");
    ExtractA a = USER32(ExtractA, "PrivateExtractIconExA");
    static WCHAR me[MAX_PATH];
    static char mea[MAX_PATH];
    GetModuleFileNameW(self, me, MAX_PATH);
    GetModuleFileNameA(self, mea, MAX_PATH);
    HICON large[2] = {0}, small[2] = {0};
    check("both icons of the program", w(me, 0, large, small, 2) == 2);
    check("large ones", width(large[0]) == GetSystemMetrics(SM_CXICON) && width(large[1]) == GetSystemMetrics(SM_CXICON));
    check("small ones",
          width(small[0]) == GetSystemMetrics(SM_CXSMICON) && width(small[1]) == GetSystemMetrics(SM_CXSMICON));
    for (int i = 0; i < 2; i++) DestroyIcon(large[i]), DestroyIcon(small[i]);
    small[0] = NULL;
    check("a small one alone, with an ANSI path", a(mea, 1, NULL, small, 1) == 1 && small[0]);
    DestroyIcon(small[0]);
    // Not 0 (run r2): what PrivateExtractIcons answers (inferred).
    check("no such file", w(L"C:\\no\\such\\file.exe", 0, large, small, 1) == 0xFFFFFFFF);
}

void entry(void) {
    begin();
    self = GetModuleHandleW(NULL);
    info();
    system_cursor();
    frames();
    extract();
    end();
}
