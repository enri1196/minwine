// level: kernel32-only
// link: user32 oleaut32 gdi32 comctl32 advapi32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1196): what the setup programs and the DLLs of 2005 to 2010 import.
//
//   crt      msvcrt's functions, by GetProcAddress: math, wide and
//            multibyte conversions, _snprintf and _vsnwprintf
//   case     CharUpperA, CharLowerA and their Buff forms
//   dos      QueryDosDevice
//   bstr     VarBstrCat, VarBstrCmp
//   domain   GetComputerObjectName on a computer in no domain
//   security IsValidSecurityDescriptor (D1198)
//   animate  SysAnimate32: opening, playing and stopping a clip made here
//
// Self-checking, from Learn.

#include <windows.h>
#include <commctrl.h>
#include <oleauto.h>
#include "nocrt32.h"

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

static HMODULE crt;
#define F(ret, name, ...) ((ret(__cdecl *)(__VA_ARGS__))(void *)GetProcAddress(crt, name))

static int wide_format(WCHAR *to, size_t n, const WCHAR *format, ...) {
    va_list va;
    va_start(va, format);
    int r = F(int, "_vsnwprintf", WCHAR *, size_t, const WCHAR *, va_list)(to, n, format, va);
    va_end(va);
    return r;
}

static BOOL close_to(double a, double b) {
    double d = a - b;
    return d < 1e-12 && d > -1e-12;
}

static void test_crt(void) {
    crt = LoadLibraryW(L"msvcrt.dll");
    static const char *const one[] = {"sin", "cos", "atan", "exp", "log", "sqrt"};
    static const double want[] = {0.0, 1.0, 0.0, 1.0, 0.0, 2.0};
    static const double from[] = {0.0, 0.0, 0.0, 0.0, 1.0, 4.0};
    for (int i = 0; i < 6; i++)
        check(one[i], F(double, one[i], double)(from[i]) == want[i]);
    check("pow", F(double, "pow", double, double)(2.0, 10.0) == 1024.0);
    check("atan2", close_to(F(double, "atan2", double, double)(1.0, 1.0) * 4, 3.14159265358979312));
    check("fmod", F(double, "fmod", double, double)(7.5, 2.0) == 1.5);
    check("floor ceil", F(double, "floor", double)(-1.5) == -2.0 && F(double, "ceil", double)(-1.5) == -1.0);
    double whole = 0;
    check("modf", F(double, "modf", double, double *)(3.25, &whole) == 0.25 && whole == 3.0);
    check("fabs", F(double, "fabs", double)(-2.0) == 2.0);
    int *err = F(int *, "_errno", void)();
    *err = 0;
    double nan = F(double, "sqrt", double)(-1.0);
    check("sqrt domain", F(int, "_isnan", double)(nan) && *err == 33 /* EDOM */);
    check("_finite", F(int, "_finite", double)(1.0) && !F(int, "_finite", double)(nan));
    check("_fpclass", F(int, "_fpclass", double)(1.0) == 0x100 /* _FPCLASS_PN */);
    char *end = NULL;
    const char *text = "12.5rest";
    check("strtod", F(double, "strtod", const char *, char **)(text, &end) == 12.5 && end == text + 4);
    check("strtoul", F(unsigned long, "strtoul", const char *, char **, int)("ff:", &end, 16) == 255 && *end == ':');
    check("strtol", F(long, "strtol", const char *, char **, int)("-12x", &end, 10) == -12 && *end == 'x');
    check("atol", F(long, "atol", const char *)("-77") == -77);

    char s[32] = "AbC1";
    F(char *, "_strlwr", char *)(s);
    check("_strlwr", !lstrcmpA(s, "abc1"));
    F(char *, "_strupr", char *)(s);
    check("_strupr", !lstrcmpA(s, "ABC1"));
    check("_itoa", !lstrcmpA(F(char *, "_itoa", int, char *, int)(-5, s, 10), "-5"));
    check("_ultoa", !lstrcmpA(F(char *, "_ultoa", unsigned long, char *, int)(0xBEEF, s, 16), "beef"));
    check("isw", F(int, "iswalpha", wint_t)('a') && F(int, "iswdigit", wint_t)('7') && F(int, "iswspace", wint_t)(' ') &&
                     F(int, "iswpunct", wint_t)('!') && !F(int, "iswalpha", wint_t)('7'));

    int(__cdecl * snprintf_)(char *, size_t, const char *, ...) = (void *)GetProcAddress(crt, "_snprintf");
    check("_snprintf", snprintf_(s, 32, "%d %s %c", 42, "text", 'x') == 9 && !lstrcmpA(s, "42 text x"));
    s[2] = '!';
    check("_snprintf cut", snprintf_(s, 2, "%d", 1234) == -1 && s[0] == '1' && s[1] == '2' && s[2] == '!');
    WCHAR w[32];
    check("_vsnwprintf", wide_format(w, 32, L"%s=%d", L"wide", 7) == 6 && !lstrcmpW(w, L"wide=7"));
    w[3] = '!';
    check("_vsnwprintf cut", wide_format(w, 3, L"%s", L"abcdef") == -1 && w[2] == 'c' && w[3] == '!');

    check("_mbstrlen", F(size_t, "_mbstrlen", const char *)("abcd") == 4);
    check("wcstombs size", F(size_t, "wcstombs", char *, const WCHAR *, size_t)(NULL, L"hello", 0) == 5);
    check("wcstombs", F(size_t, "wcstombs", char *, const WCHAR *, size_t)(s, L"hello", 32) == 5 && !lstrcmpA(s, "hello"));
    s[2] = '!';
    check("wcstombs cut", F(size_t, "wcstombs", char *, const WCHAR *, size_t)(s, L"xyz", 2) == 2 && s[1] == 'y' && s[2] == '!');
    check("wctomb", F(int, "wctomb", char *, WCHAR)(s, 'Q') == 1 && s[0] == 'Q' && !F(int, "wctomb", char *, WCHAR)(NULL, 'Q'));
}

static void test_case(void) {
    char s[] = "MiXed 1";
    check("CharLowerA", CharLowerA(s) == s && !lstrcmpA(s, "mixed 1"));
    check("CharUpperA", CharUpperA(s) == s && !lstrcmpA(s, "MIXED 1"));
    check("CharUpperA character", (ULONG_PTR)CharUpperA((LPSTR)(ULONG_PTR)'a') == 'A');
    check("CharLowerBuffA", CharLowerBuffA(s, 2) == 2 && !lstrcmpA(s, "miXED 1"));
    check("CharUpperBuffA", CharUpperBuffA(s, 1) == 1 && !lstrcmpA(s, "MiXED 1"));
}

static void test_dos(void) {
    WCHAR w[64];
    char a[64];
    DWORD n = QueryDosDeviceW(L"C:", w, 64);
    check("dos C:", n && lstrlenW(w) > 8 && w[0] == '\\' && w[n - 1] == 0 && w[n - 2] == 0);
    check("dos ansi", QueryDosDeviceA("c:", a, 64) == n && a[0] == '\\' && a[1] == w[1]);
    check("dos short", !QueryDosDeviceW(L"C:", w, 2) && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    check("dos unknown", !QueryDosDeviceW(L"B:", w, 64) && GetLastError() == ERROR_FILE_NOT_FOUND);
    BOOL c = FALSE;
    // The buffer Learn's samples use; Windows lists hundreds of names.
    static WCHAR all[32768];
    n = QueryDosDeviceW(NULL, all, 32768);
    for (WCHAR *p = all; n && *p; p += lstrlenW(p) + 1)
        c |= !lstrcmpW(p, L"C:");
    check("dos list", c);
}

static void test_bstr(void) {
    BSTR a = SysAllocString(L"one "), b = SysAllocString(L"two"), r = NULL;
    check("bstr cat", VarBstrCat(a, b, &r) == S_OK && SysStringLen(r) == 7 && !lstrcmpW(r, L"one two"));
    SysFreeString(r);
    r = NULL;
    check("bstr cat null", VarBstrCat(NULL, b, &r) == S_OK && !lstrcmpW(r, L"two"));
    check("bstr equal", VarBstrCmp(b, r, LOCALE_USER_DEFAULT, 0) == (HRESULT)VARCMP_EQ);
    check("bstr order", VarBstrCmp(a, b, LOCALE_USER_DEFAULT, 0) == (HRESULT)VARCMP_LT &&
                            VarBstrCmp(b, a, LOCALE_USER_DEFAULT, 0) == (HRESULT)VARCMP_GT);
    check("bstr null is empty", VarBstrCmp(NULL, NULL, LOCALE_USER_DEFAULT, 0) == (HRESULT)VARCMP_EQ &&
                                    VarBstrCmp(NULL, a, LOCALE_USER_DEFAULT, 0) == (HRESULT)VARCMP_LT);
    SysFreeString(a);
    SysFreeString(b);
    SysFreeString(r);
}

static void test_domain(void) {
    BOOLEAN(WINAPI * name)(int, LPWSTR, PULONG) =
        (void *)GetProcAddress(LoadLibraryW(L"secur32.dll"), "GetComputerObjectNameW");
    WCHAR w[64];
    ULONG n = 64;
    check("no domain", name && !name(1, w, &n) && GetLastError() == ERROR_CANT_ACCESS_DOMAIN_INFO);
}

static void test_security(void) {
    SECURITY_DESCRIPTOR sd;
    DWORD acl[16];
    BYTE *b = (BYTE *)acl;
    SID world = {SID_REVISION, 1, SECURITY_WORLD_SID_AUTHORITY, {SECURITY_WORLD_RID}};
    InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION);
    check("security empty", IsValidSecurityDescriptor(&sd));
    InitializeAcl((ACL *)acl, sizeof acl, ACL_REVISION);
    AddAccessAllowedAce((ACL *)acl, ACL_REVISION, GENERIC_READ, &world);
    SetSecurityDescriptorDacl(&sd, TRUE, (ACL *)acl, FALSE);
    SetSecurityDescriptorOwner(&sd, &world, FALSE);
    check("security parts", IsValidSecurityDescriptor(&sd));
    b[10] = 200; // the entry's size: past the ACL's end
    check("security bad acl", !IsValidSecurityDescriptor(&sd));
    b[10] = 20;
    world.Revision = 7;
    check("security bad owner", !IsValidSecurityDescriptor(&sd));
}

static BYTE avi[1024];
static DWORD len;

static void word(DWORD v) {
    CopyMemory(avi + len, &v, 4);
    len += 4;
}

static DWORD start(const char *name, const char *kind) {
    CopyMemory(avi + len, name, 4);
    len += 8;
    if (kind) {
        CopyMemory(avi + len, kind, 4);
        len += 4;
    }
    return len - (kind ? 4 : 0);
}

static void end(DWORD at) {
    DWORD n = len - at;
    CopyMemory(avi + at - 4, &n, 4);
}

// Two uncompressed frames of 16 by 8 pixels, red then green.
static void make_clip(DWORD streams) {
    len = 0;
    ZeroMemory(avi, sizeof avi);
    DWORD riff = start("RIFF", "AVI "), hdrl = start("LIST", "hdrl"), avih = start("avih", NULL);
    DWORD header[14] = {20000, 0, 0, 0, 2, 0, streams, 0, 16, 8};
    for (int i = 0; i < 14; i++)
        word(header[i]);
    end(avih);
    DWORD strl = start("LIST", "strl"), strh = start("strh", NULL);
    CopyMemory(avi + len, "vidsDIB ", 8);
    len += 56;
    end(strh);
    DWORD strf = start("strf", NULL);
    DWORD info[12] = {40, 16, 8, 1 | 8 << 16, 0, 128, 0, 0, 2, 0, 0xFF0000, 0x00FF00};
    for (int i = 0; i < 12; i++)
        word(info[i]);
    end(strf);
    end(strl);
    end(hdrl);
    DWORD movi = start("LIST", "movi");
    for (int f = 0; f < 2; f++) {
        DWORD c = start("00db", NULL);
        FillMemory(avi + len, 128, f);
        len += 128;
        end(c);
    }
    end(movi);
    end(riff);
}

static int started, stopped;

static LRESULT CALLBACK parent_proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_COMMAND && LOWORD(wp) == 9) {
        started += HIWORD(wp) == ACN_START;
        stopped += HIWORD(wp) == ACN_STOP;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static BOOL save(const WCHAR *name) {
    DWORD n = 0;
    HANDLE f = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, avi, len, &n, NULL);
    CloseHandle(f);
    return n == len;
}

// The colour of the control's pixel (3, 3).
static COLORREF pixel(HWND a) {
    HDC dc = GetDC(a), m = CreateCompatibleDC(dc);
    HBITMAP b = CreateCompatibleBitmap(dc, 32, 32);
    HGDIOBJ old = SelectObject(m, b);
    SendMessageW(a, WM_PRINTCLIENT, (WPARAM)m, PRF_CLIENT);
    COLORREF c = GetPixel(m, 3, 3);
    SelectObject(m, old);
    DeleteObject(b);
    DeleteDC(m);
    ReleaseDC(a, dc);
    return c;
}

static void test_animate(void) {
    WNDCLASSW wc = {.lpfnWndProc = parent_proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"m11old"};
    RegisterClassW(&wc);
    INITCOMMONCONTROLSEX icc = {sizeof icc, ICC_ANIMATE_CLASS};
    check("animate class", InitCommonControlsEx(&icc));
    HWND p = CreateWindowExW(0, L"m11old", L"p", WS_POPUP | WS_VISIBLE, 0, 0, 100, 100, NULL, NULL, wc.hInstance, NULL);
    HWND a = CreateWindowExW(0, ANIMATE_CLASSW, NULL, WS_CHILD | WS_VISIBLE, 0, 0, 90, 90, p, (HMENU)9, wc.hInstance, NULL);
    check("animate window", a != NULL);
    WCHAR name[MAX_PATH];
    char narrow[MAX_PATH];
    GetTempPathW(MAX_PATH, name);
    lstrcatW(name, L"m11old.avi");
    WideCharToMultiByte(CP_ACP, 0, name, -1, narrow, MAX_PATH, NULL, NULL);
    make_clip(2);
    check("animate refuses sound", save(name) && !SendMessageW(a, ACM_OPENW, 0, (LPARAM)name));
    check("animate no clip", !Animate_Play(a, 0, -1, 1));
    make_clip(1);
    check("animate opens", save(name) && SendMessageW(a, ACM_OPENW, 0, (LPARAM)name));
    RECT r;
    GetClientRect(a, &r);
    check("animate takes the clip's size", r.right == 16 && r.bottom == 8);
    check("animate first frame", pixel(a) == RGB(255, 0, 0));
    check("animate seek", Animate_Seek(a, 1) && pixel(a) == RGB(0, 255, 0) && !started);
    check("animate plays", Animate_Play(a, 0, -1, 2) && started == 1 && SendMessageW(a, ACM_ISPLAYING, 0, 0));
    MSG m;
    for (DWORD t = GetTickCount(); !stopped && GetTickCount() - t < 5000;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
        Sleep(5);
    }
    check("animate ends", stopped == 1 && !SendMessageW(a, ACM_ISPLAYING, 0, 0) && pixel(a) == RGB(0, 255, 0));
    check("animate opens A", SendMessageA(a, ACM_OPENA, 0, (LPARAM)narrow) && pixel(a) == RGB(255, 0, 0));
    Animate_Play(a, 0, -1, -1);
    Animate_Stop(a);
    check("animate stops", started == 2 && stopped == 2);
    Animate_Close(a);
    check("animate closed", !Animate_Play(a, 0, -1, 1));
    DestroyWindow(p);
    DeleteFileW(name);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    test_crt();
    test_case();
    test_dos();
    test_bstr();
    test_domain();
    test_security();
    test_animate();
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
