// level: crt
// link: gdi32 user32
//
// M11, P11 (D1312): colour spaces, colour management for a display whose
// profile is sRGB, and print jobs without a printer. Ran on Windows in
// 52106714478 (D1418).
#include "m11_b_p11.h"
#include <icm.h>

static int CALLBACK profile_w(LPWSTR name, LPARAM data) {
    *(int *)data += name[0] != 0;
    return 7;
}

static int CALLBACK profile_a(LPSTR name, LPARAM data) {
    *(int *)data += name[0] != 0;
    return 8;
}

static BOOL CALLBACK abort_proc(HDC dc, int error) {
    (void)dc;
    (void)error;
    return TRUE;
}

static void spaces(void) {
    HDC dc = CreateCompatibleDC(NULL);
    LOGCOLORSPACEW w = {0}, x = {0};
    HCOLORSPACE stock = GetColorSpace(dc);
    check("a DC has one", stock != NULL && stock == GetStockObject(20));
    check("it is sRGB", GetLogColorSpaceW(stock, &w, sizeof w) && w.lcsSignature == LCS_SIGNATURE &&
                            w.lcsCSType == LCS_sRGB && w.lcsSize == sizeof w);
    w = (LOGCOLORSPACEW){LCS_SIGNATURE, 0x400, sizeof w, LCS_CALIBRATED_RGB, LCS_GM_IMAGES};
    w.lcsEndpoints.ciexyzRed.ciexyzX = 0x2A3D70A3;
    w.lcsGammaRed = w.lcsGammaGreen = w.lcsGammaBlue = 0x23333;
    HCOLORSPACE cs = CreateColorSpaceW(&w);
    check("created", cs != NULL);
    check("read again", GetLogColorSpaceW(cs, &x, sizeof x) && !memcmp(&w, &x, sizeof w));
    check("its type", GetObjectType(cs) == OBJ_COLORSPACE);
    check("selected", SetColorSpace(dc, cs) == stock && GetColorSpace(dc) == cs);
    check("and the old one", SetColorSpace(dc, stock) == cs);
    check("deleted", DeleteColorSpace(cs));
    FAILS(GetLogColorSpaceW(cs, &x, sizeof x), ERROR_INVALID_PARAMETER);
    LOGCOLORSPACEA a = {LCS_SIGNATURE, 0x400, sizeof a, LCS_sRGB, LCS_GM_BUSINESS}, b = {0};
    cs = CreateColorSpaceA(&a);
    // FAILED on Windows, which has another size or intent, or none of it: open.
    check("narrow", cs && GetLogColorSpaceA(cs, &b, sizeof b) && b.lcsSize == sizeof b && b.lcsCSType == LCS_sRGB &&
                        b.lcsIntent == LCS_GM_BUSINESS && !b.lcsFilename[0]);
    FAILS(GetLogColorSpaceA(cs, &b, 8), ERROR_INSUFFICIENT_BUFFER);
    DeleteColorSpace(cs);
    a.lcsSignature = 1;
    FAILS(CreateColorSpaceA(&a), ERROR_INVALID_COLORSPACE);
    FAILS(CreateColorSpaceW(NULL), ERROR_INVALID_PARAMETER);
    DeleteDC(dc);
}

static void management(void) {
    HDC dc = GetDC(NULL);
    check("management is off", SetICMMode(dc, ICM_QUERY) == ICM_OFF);
    check("and turned on", SetICMMode(dc, ICM_ON) && SetICMMode(dc, ICM_QUERY) == ICM_ON);
    BYTE rgb[4][3] = {{0, 0, 0}, {255, 0, 0}, {1, 2, 3}, {255, 255, 255}}, out[4] = {9, 9, 9, 9};
    check("every colour is in the gamut",
          CheckColorsInGamut(dc, rgb, out, 4) && !out[0] && !out[1] && !out[2] && !out[3]);
    check("a preview", ColorMatchToTarget(dc, dc, CS_ENABLE) && ColorMatchToTarget(dc, dc, CS_DELETE_TRANSFORM));
    check("and off", SetICMMode(dc, ICM_OFF) && SetICMMode(dc, ICM_QUERY) == ICM_OFF);
    char a[MAX_PATH];
    WCHAR w[MAX_PATH];
    DWORD n = MAX_PATH, m = MAX_PATH, none = 0;
    check("the profile", GetICMProfileA(dc, &n, a) && GetICMProfileW(dc, &m, w) && n == strlen(a) + 1);
    check("its size", !GetICMProfileA(dc, &none, NULL) && none == n);
    check("set again", SetICMProfileA(dc, a) && SetICMProfileW(dc, w));
    // How many there are is the machine's, which may have none.
    int seen = 0, narrow = 0, last = EnumICMProfilesW(dc, profile_w, (LPARAM)&seen);
    check("the profiles", last == (seen ? 7 : -1) && EnumICMProfilesA(dc, profile_a, (LPARAM)&narrow) == (seen ? 8 : -1) &&
                              narrow == seen);
    FAILS(SetICMMode(dc, 99), ERROR_INVALID_PARAMETER);
    FAILS(UpdateICMRegKeyW(1, NULL, w, ICM_ADDPROFILE), ERROR_NOT_SUPPORTED);
    FAILS(UpdateICMRegKeyA(0, NULL, NULL, ICM_ADDPROFILE), ERROR_NOT_SUPPORTED);
    ReleaseDC(NULL, dc);
}

static void printing(void) {
    HDC dc = CreateCompatibleDC(NULL);
    DOCINFOW w = {sizeof w, L"minwine"};
    DOCINFOA a = {sizeof a, "minwine"};
    // No printer: nothing begins.
    check("StartDocW", StartDocW(dc, &w) <= 0);
    check("StartDocA", StartDocA(dc, &a) <= 0);
    check("StartPage", StartPage(dc) <= 0);
    check("EndPage", EndPage(dc) <= 0);
    check("EndDoc", EndDoc(dc) <= 0);
    check("AbortDoc", AbortDoc(dc) <= 0);
    check("SetAbortProc", SetAbortProc(dc, abort_proc) <= 0);
    DEVMODEW m = {.dmSize = sizeof m};
    DEVMODEA n = {.dmSize = sizeof n};
    check("ResetDCW", ResetDCW(dc, &m) == NULL);
    check("ResetDCA", ResetDCA(dc, &n) == NULL);
    int f = STARTDOC;
    check("no escapes", Escape(dc, QUERYESCSUPPORT, sizeof f, (LPCSTR)&f, NULL) == 0 &&
                            ExtEscape(dc, QUERYESCSUPPORT, sizeof f, (LPCSTR)&f, 0, NULL) == 0);
    DeleteDC(dc);
    dc = CreateMetaFileW(NULL);
    check("an escape in a metafile", Escape(dc, MFCOMMENT, 4, "abcd", NULL) > 0);
    HMETAFILE h = CloseMetaFile(dc);
    BYTE b[64];
    // The header; the escape's function, count and data; the end.
    check("its bytes", GetMetaFileBitsEx(h, sizeof b, b) == 38 && !memcmp(b + 28, "abcd", 4));
    DeleteMetaFile(h);
}

static void resources(void) {
    HANDLE f = CreateFileA("p11.fot", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CloseHandle(f);
    // There is no such font: that is said first.
    FAILS(CreateScalableFontResourceW(0, L"p11.fot", L"p11.ttf", NULL), ERROR_INVALID_PARAMETER);
    FAILS(CreateScalableFontResourceA(0, "p11.fot", "p11.ttf", NULL), ERROR_INVALID_PARAMETER);
    DeleteFileA("p11.fot");
}

int main(void) {
    spaces();
    management();
    printing();
    resources();
    return fails;
}
