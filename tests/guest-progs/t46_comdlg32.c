// level: crt
// link: comdlg32 shell32 ole32 user32 gdi32 winspool
//
// M9 Task 46 follow-up (D753): comdlg32.dll's dialogs, driven as a person
// drives them. Each dialog runs modal; a hook (GetOpenFileName,
// GetSaveFileName, ChooseColor, ChooseFont) or an IFileDialogEvents sink
// (the COM file dialogs) sets its controls and presses OK or Cancel by
// posting WM_COMMAND, and the program checks the results and the errors.
// Also: SHCreateItemFromParsingName (shell32, D753 §5) and winspool.drv's
// "no printer installed" answers (D753 §8).
//
// The controls are found by the IDs of dlgs.h and colordlg.h (SDK), which
// both Windows' dialogs and minwine's carry. The files are the case's own,
// made in a folder under the current directory.
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. Where D753 says "inferred", the check is
// minwine's rule and an "observe" line prints the value for a native run
// to settle. The printer answers are checked only when no default printer
// exists (a Windows machine usually has one; there they are observed). No
// native run has been made, so there are no goldens.
#define COBJMACROS
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <commdlg.h>
#include <colordlg.h>
#include <dlgs.h>
#include <shobjidl.h>
#include <winspool.h>

static int fails;

static void expect(const char *what, long long got, long long want) {
    if (got != want) {
        printf("FAIL %s got %lld (0x%llx) want %lld (0x%llx)\n", what, got, (unsigned long long)got, want,
               (unsigned long long)want);
        fails++;
    }
}

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

static void expect_str(const char *what, const WCHAR *got, const WCHAR *want) {
    if (wcscmp(got, want) != 0) {
        printf("FAIL %s got \"%ls\" want \"%ls\"\n", what, got, want);
        fails++;
    }
}

// The GUIDs, here so that no import library decides them (shobjidl.h).
static const GUID my_CLSID_FileOpenDialog = {0xdc1c5a9c, 0xe88a, 0x4dde, {0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7}};
static const GUID my_CLSID_FileSaveDialog = {0xc0b4e2f3, 0xba21, 0x4773, {0x8d, 0xba, 0x33, 0x5e, 0xc9, 0x46, 0xeb, 0x8b}};
static const GUID my_IID_IFileOpenDialog = {0xd57c7288, 0xd4ad, 0x4768, {0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60}};
static const GUID my_IID_IFileSaveDialog = {0x84bccd23, 0x5fde, 0x4cdb, {0xae, 0xa4, 0xaf, 0x64, 0xb8, 0x3d, 0x78, 0xab}};
static const GUID my_IID_IFileDialogEvents = {0x973510db, 0x7d7f, 0x452b, {0x89, 0x75, 0x74, 0xa8, 0x58, 0x28, 0xd3, 0x54}};
static const GUID my_IID_IFileDialogCustomize = {0xe6fdd21a, 0x163f, 0x4975, {0x9c, 0x8c, 0xa6, 0x9f, 0x1b, 0xa3, 0x70, 0x34}};
static const GUID my_IID_IOleWindow = {0x00000114, 0x0000, 0x0000, {0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}};
static const GUID my_IID_IUnknown = {0x00000000, 0x0000, 0x0000, {0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}};
static const GUID my_IID_IShellItem = {0x43826d1e, 0xe718, 0x42ee, {0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe}};

// The case's folder (<current directory>\t46cd) and its files.
static WCHAR start[MAX_PATH];
static WCHAR dir[MAX_PATH];
static char dir_a[MAX_PATH];

static void path_of(WCHAR *out, const WCHAR *name) {
    wcscpy(out, dir);
    wcscat(out, L"\\");
    wcscat(out, name);
}

static void make_file(const WCHAR *name) {
    WCHAR p[MAX_PATH];
    path_of(p, name);
    HANDLE h = CreateFileW(p, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    check("make a file", h != INVALID_HANDLE_VALUE);
    DWORD n;
    WriteFile(h, "x", 1, &n, NULL);
    CloseHandle(h);
}

static void setup(void) {
    GetCurrentDirectoryW(MAX_PATH, start);
    wcscpy(dir, start);
    size_t n = wcslen(dir);
    if (n > 0 && dir[n - 1] == L'\\') {
        dir[n - 1] = 0;
    }
    wcscat(dir, L"\\t46cd");
    CreateDirectoryW(dir, NULL);
    WideCharToMultiByte(CP_ACP, 0, dir, -1, dir_a, MAX_PATH, NULL, NULL);
    make_file(L"a.txt");
    make_file(L"b.log");
    make_file(L"c.txt");
    WCHAR sub[MAX_PATH];
    path_of(sub, L"sub");
    CreateDirectoryW(sub, NULL);
}

static void back_to_start(void) {
    SetCurrentDirectoryW(start);
}

static int no_printer;

// ------------------------------------------------------------ GetOpenFileName / GetSaveFileName

// What the hook does once the dialog is up.
static struct {
    const WCHAR *typed;  // the name to type, or NULL
    const char *typed_a; // the same, for the A dialog
    WPARAM press;        // IDOK or IDCANCEL
    int refuse_ok;       // refuse the first CDN_FILEOK, then cancel
    int fileok;          // CDN_FILEOKs seen
    int initdone;        // CDN_INITDONEs seen
    LPARAM init_param;   // WM_INITDIALOG's lParam
    LPARAM notify_ofn;   // OFNOTIFY's lpOFN
    WCHAR folder[MAX_PATH];
    WCHAR path_at_ok[MAX_PATH];
    WCHAR spec_at_ok[MAX_PATH];
} drive;

static void reset_drive(const WCHAR *typed, WPARAM press) {
    memset(&drive, 0, sizeof drive);
    drive.typed = typed;
    drive.press = press;
}

static UINT_PTR CALLBACK ofn_hook(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg == WM_INITDIALOG) {
        drive.init_param = lp;
        return TRUE;
    }
    if (msg != WM_NOTIFY) {
        return 0;
    }
    OFNOTIFYW *n = (OFNOTIFYW *)lp;
    HWND dlg = GetParent(h);
    switch (n->hdr.code) {
    case CDN_INITDONE:
        drive.initdone++;
        drive.notify_ofn = (LPARAM)n->lpOFN;
        SendMessageW(dlg, CDM_GETFOLDERPATH, MAX_PATH, (LPARAM)drive.folder);
        if (drive.typed) {
            SendMessageW(dlg, CDM_SETCONTROLTEXT, cmb13, (LPARAM)drive.typed);
        }
        PostMessageW(dlg, WM_COMMAND, drive.press, 0);
        break;
    case CDN_FILEOK:
        drive.fileok++;
        SendMessageW(dlg, CDM_GETFILEPATH, MAX_PATH, (LPARAM)drive.path_at_ok);
        SendMessageW(dlg, CDM_GETSPEC, MAX_PATH, (LPARAM)drive.spec_at_ok);
        if (drive.refuse_ok && drive.fileok == 1) {
            SetWindowLongPtrW(h, DWLP_MSGRESULT, 1);
            PostMessageW(dlg, WM_COMMAND, IDCANCEL, 0);
            return TRUE;
        }
        break;
    }
    return 0;
}

static UINT_PTR CALLBACK ofn_hook_a(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg == WM_INITDIALOG) {
        drive.init_param = lp;
        return TRUE;
    }
    if (msg == WM_NOTIFY && ((NMHDR *)lp)->code == CDN_INITDONE) {
        HWND dlg = GetParent(h);
        drive.initdone++;
        if (drive.typed_a) {
            SendMessageA(dlg, CDM_SETCONTROLTEXT, cmb13, (LPARAM)drive.typed_a);
        }
        PostMessageW(dlg, WM_COMMAND, drive.press, 0);
    }
    return 0;
}

static WCHAR file[1024];
static WCHAR title[MAX_PATH];
static const WCHAR filters[] = L"Text\0*.txt\0Logs\0*.log\0All\0*.*\0";

static void init_ofn(OPENFILENAMEW *o, DWORD flags) {
    memset(o, 0, sizeof *o);
    memset(file, 0, sizeof file);
    memset(title, 0, sizeof title);
    o->lStructSize = sizeof *o;
    o->lpstrFilter = filters;
    o->nFilterIndex = 1;
    o->lpstrFile = file;
    o->nMaxFile = sizeof file / sizeof file[0];
    o->lpstrFileTitle = title;
    o->nMaxFileTitle = MAX_PATH;
    o->lpstrInitialDir = dir;
    o->Flags = OFN_EXPLORER | OFN_ENABLEHOOK | flags;
    o->lpfnHook = ofn_hook;
}

static void test_ofn_errors(void) {
    OPENFILENAMEW o;
    expect("open NULL", GetOpenFileNameW(NULL), 0);
    expect("open NULL error", CommDlgExtendedError(), CDERR_INITIALIZATION);
    printf("observe open NULL error %lu\n", CommDlgExtendedError());

    init_ofn(&o, 0);
    o.lStructSize = 0;
    expect("open size 0", GetOpenFileNameW(&o), 0);
    expect("open size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);

    init_ofn(&o, 0);
    o.lpstrFile = NULL;
    expect("open no buffer", GetOpenFileNameW(&o), 0);
    expect("open no buffer error", CommDlgExtendedError(), CDERR_INITIALIZATION);
    printf("observe open no buffer error %lu\n", CommDlgExtendedError());

    init_ofn(&o, 0);
    wcscpy(file, L"a|b");
    reset_drive(NULL, IDCANCEL);
    expect("open invalid name", GetOpenFileNameW(&o), 0);
    expect("open invalid name error", CommDlgExtendedError(), FNERR_INVALIDFILENAME);
}

static void test_open_single(void) {
    OPENFILENAMEW o;
    WCHAR want[MAX_PATH];
    path_of(want, L"a.txt");
    init_ofn(&o, OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY);
    reset_drive(L"a.txt", IDOK);
    expect("open", GetOpenFileNameW(&o), 1);
    expect("open error", CommDlgExtendedError(), 0);
    expect_str("open file", file, want);
    expect("open nFileOffset", o.nFileOffset, (long long)wcslen(dir) + 1);
    expect("open nFileExtension", o.nFileExtension, (long long)wcslen(dir) + 3);
    expect_str("open file title", title, L"a.txt");
    expect("open nFilterIndex", o.nFilterIndex, 1);
    expect("open init done", drive.initdone, 1);
    expect("open file ok", drive.fileok, 1);
    expect_str("open CDM_GETFOLDERPATH", drive.folder, dir);
    expect_str("open CDM_GETFILEPATH", drive.path_at_ok, want);
    expect_str("open CDM_GETSPEC", drive.spec_at_ok, L"a.txt");
    printf("observe open hook gets the program's OPENFILENAME %d %d\n", drive.init_param == (LPARAM)&o,
           drive.notify_ofn == (LPARAM)&o);
    WCHAR cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    expect_str("open moves the current directory", cwd, dir);
    back_to_start();

    // The second filter, kept.
    init_ofn(&o, OFN_FILEMUSTEXIST);
    o.nFilterIndex = 2;
    reset_drive(L"b.log", IDOK);
    expect("open log", GetOpenFileNameW(&o), 1);
    expect("open log nFilterIndex", o.nFilterIndex, 2);
    expect_str("open log title", title, L"b.log");
    back_to_start();

    // A missing file under OFN_FILEMUSTEXIST would ask; a refused OK and a
    // cancel instead.
    init_ofn(&o, 0);
    wcscpy(file, L"keep");
    reset_drive(L"a.txt", IDOK);
    drive.refuse_ok = 1;
    expect("open refused", GetOpenFileNameW(&o), 0);
    expect("open refused error", CommDlgExtendedError(), 0);
    expect("open refused file ok", drive.fileok, 1);
    back_to_start();

    init_ofn(&o, 0);
    reset_drive(NULL, IDCANCEL);
    expect("open cancel", GetOpenFileNameW(&o), 0);
    expect("open cancel error", CommDlgExtendedError(), 0);
    expect("open cancel file ok", drive.fileok, 0);
    back_to_start();

    // Too small a buffer: the size needed in its first two bytes (doc).
    init_ofn(&o, 0);
    o.nMaxFile = 8;
    reset_drive(L"a.txt", IDOK);
    expect("open small", GetOpenFileNameW(&o), 0);
    expect("open small error", CommDlgExtendedError(), FNERR_BUFFERTOOSMALL);
    expect("open small size", *(WORD *)file, (long long)wcslen(want) + 1);
    printf("observe open small size %u\n", *(WORD *)file);
    back_to_start();
}

static void test_open_multi(void) {
    OPENFILENAMEW o;
    init_ofn(&o, OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST);
    reset_drive(L"\"a.txt\" \"c.txt\"", IDOK);
    expect("multi", GetOpenFileNameW(&o), 1);
    size_t d = wcslen(dir);
    expect_str("multi folder", file, dir);
    expect("multi nFileOffset", o.nFileOffset, (long long)d + 1);
    expect_str("multi first", file + d + 1, L"a.txt");
    expect_str("multi second", file + d + 7, L"c.txt");
    expect("multi end", file[d + 13], 0);
    printf("observe multi nFileExtension %u\n", o.nFileExtension);
    back_to_start();
}

static void test_save(void) {
    OPENFILENAMEW o;
    WCHAR want[MAX_PATH];
    path_of(want, L"new.txt");
    init_ofn(&o, OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST);
    o.lpstrDefExt = L"txt";
    reset_drive(L"new", IDOK);
    expect("save", GetSaveFileNameW(&o), 1);
    expect_str("save file", file, want);
    expect("save nFileExtension", o.nFileExtension, (long long)wcslen(dir) + 5);
    check("save no OFN_EXTENSIONDIFFERENT", !(o.Flags & OFN_EXTENSIONDIFFERENT));
    WCHAR cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    expect_str("save OFN_NOCHANGEDIR", cwd, start);

    init_ofn(&o, OFN_NOCHANGEDIR);
    o.lpstrDefExt = L"txt";
    reset_drive(L"other.log", IDOK);
    expect("save log", GetSaveFileNameW(&o), 1);
    check("save OFN_EXTENSIONDIFFERENT", (o.Flags & OFN_EXTENSIONDIFFERENT) != 0);
    back_to_start();
}

static void test_open_a(void) {
    OPENFILENAMEA o;
    char buf[MAX_PATH] = "";
    char ttl[MAX_PATH] = "";
    memset(&o, 0, sizeof o);
    o.lStructSize = sizeof o;
    o.lpstrFilter = "Text\0*.txt\0All\0*.*\0";
    o.nFilterIndex = 1;
    o.lpstrFile = buf;
    o.nMaxFile = sizeof buf;
    o.lpstrFileTitle = ttl;
    o.nMaxFileTitle = sizeof ttl;
    o.lpstrInitialDir = dir_a;
    o.Flags = OFN_EXPLORER | OFN_ENABLEHOOK | OFN_FILEMUSTEXIST;
    o.lpfnHook = ofn_hook_a;
    reset_drive(NULL, IDOK);
    drive.typed_a = "c.txt";
    expect("open A", GetOpenFileNameA(&o), 1);
    char want[MAX_PATH];
    snprintf(want, sizeof want, "%s\\c.txt", dir_a);
    check("open A file", strcmp(buf, want) == 0);
    check("open A title", strcmp(ttl, "c.txt") == 0);
    expect("open A nFileOffset", o.nFileOffset, (long long)strlen(dir_a) + 1);
    expect("open A nFileExtension", o.nFileExtension, (long long)strlen(dir_a) + 3);
    printf("observe open A hook gets the program's OPENFILENAMEA %d\n", drive.init_param == (LPARAM)&o);
    back_to_start();
}

// ------------------------------------------------------------ ChooseColor

static struct {
    int mode; // 0 OK; 1 SETRGB then OK; 2 red edit then add then OK; 3 refuse at COLOROK then cancel
    UINT msg_ok, msg_setrgb;
    int color_ok;
    COLORREF result_at_ok;
    LPARAM init_param;
    CHOOSECOLORW *cc;
} cdrive;

static UINT_PTR CALLBACK color_hook(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg == WM_INITDIALOG) {
        cdrive.init_param = lp;
        if (cdrive.mode == 1) {
            SendMessageW(h, cdrive.msg_setrgb, 0, RGB(0, 255, 0));
        } else if (cdrive.mode == 2) {
            SetDlgItemInt(h, COLOR_RED, 200, FALSE);
            SendMessageW(h, WM_COMMAND, MAKEWPARAM(COLOR_ADD, BN_CLICKED), (LPARAM)GetDlgItem(h, COLOR_ADD));
        }
        PostMessageW(h, WM_COMMAND, IDOK, 0);
        return TRUE;
    }
    if (msg == cdrive.msg_ok && cdrive.msg_ok != 0) {
        cdrive.color_ok++;
        cdrive.result_at_ok = cdrive.cc->rgbResult;
        if (cdrive.mode == 3 && cdrive.color_ok == 1) {
            PostMessageW(h, WM_COMMAND, IDCANCEL, 0);
            return TRUE;
        }
    }
    return 0;
}

static void test_color(void) {
    static COLORREF custom[16];
    CHOOSECOLORW cc;
    cdrive.msg_ok = RegisterWindowMessageW(COLOROKSTRINGW);
    cdrive.msg_setrgb = RegisterWindowMessageW(SETRGBSTRINGW);
    check("color messages", cdrive.msg_ok != 0 && cdrive.msg_setrgb != 0);

    expect("color NULL", ChooseColorW(NULL), 0);
    printf("observe color NULL error %lu\n", CommDlgExtendedError());
    memset(&cc, 0, sizeof cc);
    expect("color size 0", ChooseColorW(&cc), 0);
    expect("color size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);
    cc.lStructSize = sizeof cc;
    cc.lpCustColors = NULL;
    expect("color no custom colours", ChooseColorW(&cc), 0);
    expect("color no custom colours error", CommDlgExtendedError(), CDERR_INITIALIZATION);
    printf("observe color no custom colours error %lu\n", CommDlgExtendedError());

    for (int mode = 0; mode < 4; mode++) {
        for (int i = 0; i < 16; i++) {
            custom[i] = RGB(255, 255, 255);
        }
        memset(&cc, 0, sizeof cc);
        cc.lStructSize = sizeof cc;
        cc.rgbResult = RGB(0x56, 0x34, 0x12);
        cc.lpCustColors = custom;
        cc.Flags = CC_RGBINIT | CC_ENABLEHOOK | (mode == 2 ? CC_FULLOPEN : 0);
        cc.lpfnHook = color_hook;
        cdrive.mode = mode;
        cdrive.color_ok = 0;
        cdrive.cc = &cc;
        BOOL r = ChooseColorW(&cc);
        char what[64];
        snprintf(what, sizeof what, "color mode %d", mode);
        expect(what, r, mode == 3 ? 0 : 1);
        expect("color error", CommDlgExtendedError(), 0);
        expect("color hook param", cdrive.init_param, (LPARAM)&cc);
        expect("color COLOROK count", cdrive.color_ok, 1);
        switch (mode) {
        case 0:
            expect("color kept", cc.rgbResult, RGB(0x56, 0x34, 0x12));
            break;
        case 1:
            expect("color SETRGB", cc.rgbResult, RGB(0, 255, 0));
            expect("color SETRGB at COLOROK", cdrive.result_at_ok, RGB(0, 255, 0));
            break;
        case 2:
            expect("color red edit", cc.rgbResult, RGB(200, 0x34, 0x12));
            expect("color added custom", custom[0], RGB(200, 0x34, 0x12));
            expect("color other custom", custom[1], RGB(255, 255, 255));
            break;
        case 3:
            expect("color refused custom kept", custom[0], RGB(255, 255, 255));
            break;
        }
    }
}

// ------------------------------------------------------------ ChooseFont

static WCHAR face[LF_FACESIZE];

static int CALLBACK first_face(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM lp) {
    (void)tm;
    (void)lp;
    if ((type & TRUETYPE_FONTTYPE) && lf->lfFaceName[0] != L'@') {
        wcscpy(face, lf->lfFaceName);
        return 0;
    }
    return 1;
}

static struct {
    int mode; // 0 OK; 1 Bold, underline, 14 points, then OK
    LPARAM init_param;
    WCHAR got_face[LF_FACESIZE];
} fdrive;

static UINT_PTR CALLBACK font_hook(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg != WM_INITDIALOG) {
        return 0;
    }
    fdrive.init_param = lp;
    LOGFONTW lf;
    memset(&lf, 0, sizeof lf);
    SendMessageW(h, WM_CHOOSEFONT_GETLOGFONT, 0, (LPARAM)&lf);
    wcscpy(fdrive.got_face, lf.lfFaceName);
    if (fdrive.mode == 1) {
        SendDlgItemMessageW(h, cmb2, CB_SELECTSTRING, (WPARAM)-1, (LPARAM)L"Bold");
        SendMessageW(h, WM_COMMAND, MAKEWPARAM(cmb2, CBN_SELCHANGE), (LPARAM)GetDlgItem(h, cmb2));
        SendDlgItemMessageW(h, chx2, BM_SETCHECK, BST_CHECKED, 0);
        SendMessageW(h, WM_COMMAND, MAKEWPARAM(chx2, BN_CLICKED), (LPARAM)GetDlgItem(h, chx2));
        SetDlgItemTextW(h, cmb3, L"14");
    }
    PostMessageW(h, WM_COMMAND, IDOK, 0);
    return TRUE;
}

static void test_font(void) {
    HDC screen = GetDC(NULL);
    LOGFONTW want;
    memset(&want, 0, sizeof want);
    want.lfCharSet = DEFAULT_CHARSET;
    EnumFontFamiliesExW(screen, &want, (FONTENUMPROCW)first_face, 0, 0);
    int dpi = GetDeviceCaps(screen, LOGPIXELSY);
    ReleaseDC(NULL, screen);
    check("a TrueType face", face[0] != 0);
    printf("observe font face %ls dpi %d\n", face, dpi);

    CHOOSEFONTW cf;
    LOGFONTW lf;
    memset(&cf, 0, sizeof cf);
    expect("font size 0", ChooseFontW(&cf), 0);
    expect("font size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);
    cf.lStructSize = sizeof cf;
    cf.Flags = CF_SCREENFONTS;
    expect("font no LOGFONT", ChooseFontW(&cf), 0);
    expect("font no LOGFONT error", CommDlgExtendedError(), CDERR_INITIALIZATION);
    cf.lpLogFont = &lf;
    cf.Flags = CF_SCREENFONTS | CF_LIMITSIZE;
    cf.nSizeMin = 20;
    cf.nSizeMax = 10;
    expect("font max < min", ChooseFontW(&cf), 0);
    expect("font max < min error", CommDlgExtendedError(), CFERR_MAXLESSTHANMIN);
    cf.Flags = CF_PRINTERFONTS;
    cf.nSizeMin = cf.nSizeMax = 0;
    if (no_printer) {
        expect("font printer fonts", ChooseFontW(&cf), 0);
        expect("font printer fonts error", CommDlgExtendedError(), CFERR_NOFONTS);
    }

    WCHAR style[LF_FACESIZE];
    for (int mode = 0; mode < 2; mode++) {
        memset(&lf, 0, sizeof lf);
        wcscpy(lf.lfFaceName, face);
        lf.lfHeight = -MulDiv(12, dpi, 72);
        lf.lfWeight = FW_NORMAL;
        lf.lfCharSet = DEFAULT_CHARSET;
        memset(&cf, 0, sizeof cf);
        cf.lStructSize = sizeof cf;
        cf.lpLogFont = &lf;
        cf.Flags = CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_EFFECTS | CF_ENABLEHOOK | CF_USESTYLE;
        cf.rgbColors = RGB(255, 0, 0);
        cf.lpfnHook = font_hook;
        wcscpy(style, L"Regular");
        cf.lpszStyle = style;
        fdrive.mode = mode;
        char what[64];
        snprintf(what, sizeof what, "font mode %d", mode);
        expect(what, ChooseFontW(&cf), 1);
        expect("font error", CommDlgExtendedError(), 0);
        expect("font hook param", fdrive.init_param, (LPARAM)&cf);
        expect_str("font WM_CHOOSEFONT_GETLOGFONT", fdrive.got_face, face);
        expect_str("font face", lf.lfFaceName, face);
        expect("font colour", cf.rgbColors, RGB(255, 0, 0));
        check("font SCREEN_FONTTYPE", (cf.nFontType & SCREEN_FONTTYPE) != 0);
        printf("observe font mode %d lfHeight %ld iPointSize %d nFontType 0x%x quality %u out %u clip %u\n", mode,
               lf.lfHeight, cf.iPointSize, cf.nFontType, lf.lfQuality, lf.lfOutPrecision, lf.lfClipPrecision);
        if (mode == 0) {
            expect("font size", cf.iPointSize, 120);
            expect("font height", lf.lfHeight, -MulDiv(12, dpi, 72));
            expect("font weight", lf.lfWeight, FW_NORMAL);
            check("font REGULAR_FONTTYPE", (cf.nFontType & REGULAR_FONTTYPE) != 0);
            expect_str("font style", style, L"Regular");
        } else {
            expect("font bold size", cf.iPointSize, 140);
            expect("font bold height", lf.lfHeight, -MulDiv(14, dpi, 72));
            expect("font bold weight", lf.lfWeight, FW_BOLD);
            expect("font underline", lf.lfUnderline, 1);
            expect("font no strikeout", lf.lfStrikeOut, 0);
            check("font BOLD_FONTTYPE", (cf.nFontType & BOLD_FONTTYPE) != 0);
            expect_str("font bold style", style, L"Bold");
        }
    }
}

// ------------------------------------------------------------ printing

static void test_print(void) {
    WCHAR name[256];
    DWORD size = 256;
    BOOL has = GetDefaultPrinterW(name, &size);
    DWORD err = GetLastError();
    DWORD needed = 0, count = 0;
    BOOL listed = EnumPrintersW(PRINTER_ENUM_LOCAL, NULL, 2, NULL, 0, &needed, &count);
    printf("observe printers default %d (%lu) enum %d needed %lu count %lu\n", has, has ? 0 : err, listed, needed,
           count);
    no_printer = !has;
    if (no_printer) {
        expect("GetDefaultPrinterW error", err, ERROR_FILE_NOT_FOUND);
        expect("EnumPrintersW", listed, 1);
        expect("EnumPrintersW needed", needed, 0);
        expect("EnumPrintersW count", count, 0);
    }

    PRINTDLGW pd;
    memset(&pd, 0, sizeof pd);
    expect("PrintDlgW size 0", PrintDlgW(&pd), 0);
    expect("PrintDlgW size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);
    pd.lStructSize = sizeof pd;
    pd.Flags = PD_RETURNDEFAULT;
    BOOL r = PrintDlgW(&pd);
    printf("observe PrintDlgW default %d error 0x%lx\n", r, CommDlgExtendedError());
    if (no_printer) {
        expect("PrintDlgW default", r, 0);
        expect("PrintDlgW default error", CommDlgExtendedError(), PDERR_NODEFAULTPRN);
    } else {
        GlobalFree(pd.hDevMode);
        GlobalFree(pd.hDevNames);
    }

    expect("PrintDlgExW NULL", PrintDlgExW(NULL), E_POINTER);
    PRINTDLGEXW px;
    memset(&px, 0, sizeof px);
    expect("PrintDlgExW size 0", PrintDlgExW(&px), E_INVALIDARG);
}

// ------------------------------------------------------------ SHCreateItemFromParsingName

static void test_shell_item(void) {
    WCHAR p[MAX_PATH];
    path_of(p, L"a.txt");
    IShellItem *item = NULL;
    HRESULT hr = SHCreateItemFromParsingName(p, NULL, &my_IID_IShellItem, (void **)&item);
    expect("item", hr, S_OK);
    if (item) {
        WCHAR *got = NULL;
        expect("item path", IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &got), S_OK);
        if (got) {
            expect_str("item path", got, p);
            CoTaskMemFree(got);
        }
        SFGAOF a = 0;
        IShellItem_GetAttributes(item, SFGAO_FOLDER | SFGAO_FILESYSTEM, &a);
        expect("item attributes", a, SFGAO_FILESYSTEM);
        IShellItem_Release(item);
    }
    item = NULL;
    path_of(p, L"sub");
    expect("folder item", SHCreateItemFromParsingName(p, NULL, &my_IID_IShellItem, (void **)&item), S_OK);
    if (item) {
        SFGAOF a = 0;
        IShellItem_GetAttributes(item, SFGAO_FOLDER, &a);
        expect("folder item attributes", a, SFGAO_FOLDER);
        IShellItem_Release(item);
    }
    item = (IShellItem *)1;
    path_of(p, L"missing.txt");
    expect("missing item", SHCreateItemFromParsingName(p, NULL, &my_IID_IShellItem, (void **)&item),
           HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND));
    expect("missing item out", (long long)(INT_PTR)item, 0);
    expect("NULL item", SHCreateItemFromParsingName(NULL, NULL, &my_IID_IShellItem, (void **)&item), E_INVALIDARG);
}

// ------------------------------------------------------------ the COM file dialogs

typedef struct {
    IFileDialogEvents iface;
    LONG refs;
    const WCHAR *name; // the name to set, or NULL to cancel
    int folder_changes;
    int file_ok;
    int posted;
    HWND hwnd;
} Events;

static HRESULT STDMETHODCALLTYPE ev_qi(IFileDialogEvents *t, REFIID riid, void **out) {
    if (IsEqualIID(riid, &my_IID_IUnknown) || IsEqualIID(riid, &my_IID_IFileDialogEvents)) {
        *out = t;
        IFileDialogEvents_AddRef(t);
        return S_OK;
    }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE ev_addref(IFileDialogEvents *t) {
    return InterlockedIncrement(&((Events *)t)->refs);
}
static ULONG STDMETHODCALLTYPE ev_release(IFileDialogEvents *t) {
    return InterlockedDecrement(&((Events *)t)->refs);
}
static HRESULT STDMETHODCALLTYPE ev_file_ok(IFileDialogEvents *t, IFileDialog *d) {
    (void)d;
    ((Events *)t)->file_ok++;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_folder_changing(IFileDialogEvents *t, IFileDialog *d, IShellItem *i) {
    (void)t;
    (void)d;
    (void)i;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_folder_change(IFileDialogEvents *t, IFileDialog *d) {
    Events *e = (Events *)t;
    e->folder_changes++;
    if (e->posted) {
        return S_OK;
    }
    IOleWindow *w = NULL;
    if (SUCCEEDED(IFileDialog_QueryInterface(d, &my_IID_IOleWindow, (void **)&w)) && w) {
        IOleWindow_GetWindow(w, &e->hwnd);
        IOleWindow_Release(w);
    }
    if (e->hwnd) {
        if (e->name) {
            IFileDialog_SetFileName(d, e->name);
        }
        PostMessageW(e->hwnd, WM_COMMAND, e->name ? IDOK : IDCANCEL, 0);
        e->posted = 1;
    }
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_selection_change(IFileDialogEvents *t, IFileDialog *d) {
    (void)t;
    (void)d;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_share(IFileDialogEvents *t, IFileDialog *d, IShellItem *i,
                                          FDE_SHAREVIOLATION_RESPONSE *r) {
    (void)t;
    (void)d;
    (void)i;
    (void)r;
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE ev_type_change(IFileDialogEvents *t, IFileDialog *d) {
    (void)t;
    (void)d;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_overwrite(IFileDialogEvents *t, IFileDialog *d, IShellItem *i,
                                              FDE_OVERWRITE_RESPONSE *r) {
    (void)t;
    (void)d;
    (void)i;
    *r = FDEOR_ACCEPT;
    return S_OK;
}

static IFileDialogEventsVtbl ev_vtbl = {ev_qi,           ev_addref,          ev_release,          ev_file_ok,
                                        ev_folder_changing, ev_folder_change, ev_selection_change, ev_share,
                                        ev_type_change,  ev_overwrite};

static void init_events(Events *e, const WCHAR *name) {
    memset(e, 0, sizeof *e);
    e->iface.lpVtbl = &ev_vtbl;
    e->refs = 1;
    e->name = name;
}

static IShellItem *folder_item(void) {
    IShellItem *item = NULL;
    SHCreateItemFromParsingName(dir, NULL, &my_IID_IShellItem, (void **)&item);
    return item;
}

static void test_com_open(void) {
    IFileOpenDialog *d = NULL;
    HRESULT hr = CoCreateInstance(&my_CLSID_FileOpenDialog, NULL, CLSCTX_INPROC_SERVER, &my_IID_IFileOpenDialog,
                                  (void **)&d);
    expect("FileOpenDialog", hr, S_OK);
    if (!d) {
        return;
    }
    FILEOPENDIALOGOPTIONS fos = 0;
    IFileOpenDialog_GetOptions(d, &fos);
    expect("open options", fos, FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR);
    printf("observe open options 0x%lx\n", fos);
    COMDLG_FILTERSPEC types[] = {{L"Text", L"*.txt"}, {L"All", L"*.*"}};
    expect("SetFileTypes", IFileOpenDialog_SetFileTypes(d, 2, types), S_OK);
    IShellItem *f = folder_item();
    expect("SetFolder", IFileOpenDialog_SetFolder(d, f), S_OK);
    Events e;
    init_events(&e, L"c.txt");
    DWORD cookie = 0;
    expect("Advise", IFileOpenDialog_Advise(d, &e.iface, &cookie), S_OK);
    check("cookie", cookie != 0);
    expect("Show", IFileOpenDialog_Show(d, NULL), S_OK);
    check("GetWindow in OnFolderChange", e.hwnd != NULL);
    expect("OnFileOk", e.file_ok, 1);
    IShellItem *r = NULL;
    expect("GetResult", IFileOpenDialog_GetResult(d, &r), S_OK);
    if (r) {
        WCHAR *got = NULL, want[MAX_PATH];
        path_of(want, L"c.txt");
        IShellItem_GetDisplayName(r, SIGDN_FILESYSPATH, &got);
        if (got) {
            expect_str("open result", got, want);
            CoTaskMemFree(got);
        }
        IShellItem_Release(r);
    }
    UINT index = 0;
    IFileOpenDialog_GetFileTypeIndex(d, &index);
    expect("open type index", index, 1);
    WCHAR cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    expect_str("COM open keeps the current directory", cwd, start);
    expect("Unadvise", IFileOpenDialog_Unadvise(d, cookie), S_OK);
    IFileOpenDialog_Release(d);

    // A cancel.
    d = NULL;
    CoCreateInstance(&my_CLSID_FileOpenDialog, NULL, CLSCTX_INPROC_SERVER, &my_IID_IFileOpenDialog, (void **)&d);
    if (d) {
        IFileOpenDialog_SetFolder(d, f);
        init_events(&e, NULL);
        IFileOpenDialog_Advise(d, &e.iface, &cookie);
        expect("Show cancelled", IFileOpenDialog_Show(d, NULL), HRESULT_FROM_WIN32(ERROR_CANCELLED));
        r = NULL;
        check("no result after cancel", FAILED(IFileOpenDialog_GetResult(d, &r)) && r == NULL);
        IFileOpenDialog_Unadvise(d, cookie);
        IFileOpenDialog_Release(d);
    }
    if (f) {
        IShellItem_Release(f);
    }
}

static void test_com_save(void) {
    IFileSaveDialog *d = NULL;
    HRESULT hr = CoCreateInstance(&my_CLSID_FileSaveDialog, NULL, CLSCTX_INPROC_SERVER, &my_IID_IFileSaveDialog,
                                  (void **)&d);
    expect("FileSaveDialog", hr, S_OK);
    if (!d) {
        return;
    }
    FILEOPENDIALOGOPTIONS fos = 0;
    IFileSaveDialog_GetOptions(d, &fos);
    expect("save options", fos, FOS_OVERWRITEPROMPT | FOS_NOREADONLYRETURN | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR);
    printf("observe save options 0x%lx\n", fos);
    IFileDialogCustomize *c = NULL;
    expect("IFileDialogCustomize", IFileSaveDialog_QueryInterface(d, &my_IID_IFileDialogCustomize, (void **)&c),
           S_OK);
    if (c) {
        expect("AddCheckButton", IFileDialogCustomize_AddCheckButton(c, 100, L"Extra", TRUE), S_OK);
        BOOL on = FALSE;
        IFileDialogCustomize_GetCheckButtonState(c, 100, &on);
        expect("check button state", on, TRUE);
        expect("SetCheckButtonState", IFileDialogCustomize_SetCheckButtonState(c, 100, FALSE), S_OK);
    }
    IFileSaveDialog_SetDefaultExtension(d, L"txt");
    IShellItem *f = folder_item();
    IFileSaveDialog_SetFolder(d, f);
    Events e;
    init_events(&e, L"saved");
    DWORD cookie = 0;
    IFileSaveDialog_Advise(d, &e.iface, &cookie);
    expect("save Show", IFileSaveDialog_Show(d, NULL), S_OK);
    IShellItem *r = NULL;
    expect("save GetResult", IFileSaveDialog_GetResult(d, &r), S_OK);
    if (r) {
        WCHAR *got = NULL, want[MAX_PATH];
        path_of(want, L"saved.txt");
        IShellItem_GetDisplayName(r, SIGDN_FILESYSPATH, &got);
        if (got) {
            expect_str("save result", got, want);
            CoTaskMemFree(got);
        }
        IShellItem_Release(r);
    }
    if (c) {
        BOOL on = TRUE;
        IFileDialogCustomize_GetCheckButtonState(c, 100, &on);
        expect("check button state after Show", on, FALSE);
        IFileDialogCustomize_Release(c);
    }
    IFileSaveDialog_Unadvise(d, cookie);
    IFileSaveDialog_Release(d);
    if (f) {
        IShellItem_Release(f);
    }
}

int main(void) {
    setup();
    expect("CoInitializeEx", CoInitializeEx(NULL, COINIT_APARTMENTTHREADED), S_OK);
    test_print();
    test_ofn_errors();
    test_open_single();
    test_open_multi();
    test_save();
    test_open_a();
    test_color();
    test_font();
    test_shell_item();
    test_com_open();
    test_com_save();
    CoUninitialize();
    printf("t46_comdlg32: %d failures\n", fails);
    return fails;
}
