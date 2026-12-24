// level: kernel32-only
// link: user32 shell32 ole32 oleaut32 gdi32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1139): shortcuts and the icons of files.
//
//   link     CLSID_ShellLink by CoCreateInstance: IShellLinkW, IShellLinkA
//            and IPersistFile are one object; its properties, IsDirty and
//            GetCurFile around a Save, and the same properties from another
//            object's Load
//   store    IPropertyStore: strings, a BOOL and a GUID set, counted,
//            replaced and taken out, and read back from the file
//   env      a target with an environment variable: expanded, and as given
//            with SLGP_RAWPATH, before and after the file
//   run      ShellExecuteEx of the .lnk starts its target with the link's
//            arguments and directory, then the caller's arguments
//   icon     ExtractIcon, ExtractIconEx, PrivateExtractIcons and LoadImage
//            (LR_LOADFROMFILE) of an .ico file of two images
//   bitmap   LoadImage of a .bmp file
//
// Self-checking, from Learn. The program runs itself as the child.

#define COBJMACROS
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <oleauto.h>
#include <propsys.h>
#include "nocrt32.h"

static const GUID clsid_link = {0x21401, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_link_w = {0x214F9, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_link_a = {0x214EE, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_file = {0x10B, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID iid_unknown = {0, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};

static const GUID iid_store = {0x886D8EEB, 0x8CF2, 0x4446, {0x8D, 2, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99}};
// System.AppUserModel: ID 5, ExcludeFromShowInNewInstall 8, ToastActivatorCLSID 26.
#define APP {0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}
static const PROPERTYKEY key_id = {APP, 5}, key_new = {APP, 8}, key_class = {APP, 26};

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

static WCHAR self[MAX_PATH], dir[MAX_PATH], lnk[MAX_PATH], ico[MAX_PATH], bmp[MAX_PATH];

static void join(WCHAR *to, const WCHAR *name) {
    lstrcpyW(to, dir);
    lstrcatW(to, L"\\");
    lstrcatW(to, name);
}

static BOOL same(const WCHAR *a, const WCHAR *b) { return lstrcmpiW(a, b) == 0; }

static void save_file(const WCHAR *name, const void *p, DWORD n) {
    DWORD done;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, p, n, &done, NULL);
    CloseHandle(h);
}

static void test_link(void) {
    IShellLinkW *w = NULL;
    IShellLinkA *a = NULL;
    IPersistFile *f = NULL;
    IUnknown *u1 = NULL, *u2 = NULL;
    WCHAR s[300];
    char n[300];
    WORD key = 0;
    int show = 0, index = 0;
    HRESULT r = CoCreateInstance(&clsid_link, NULL, CLSCTX_INPROC_SERVER, &iid_link_w, (void **)&w);
    check("link create", r == S_OK && w);
    if (!w)
        return;
    check("link interfaces", IShellLinkW_QueryInterface(w, &iid_link_a, (void **)&a) == S_OK &&
                                 IShellLinkW_QueryInterface(w, &iid_file, (void **)&f) == S_OK &&
                                 IPersistFile_QueryInterface(f, &iid_unknown, (void **)&u1) == S_OK &&
                                 IShellLinkA_QueryInterface(a, &iid_unknown, (void **)&u2) == S_OK && u1 == u2);
    IUnknown_Release(u1);
    IUnknown_Release(u2);
    lstrcpyW(s, L"x");
    check("link empty path is S_FALSE", IShellLinkW_GetPath(w, s, 300, NULL, 0) == S_FALSE && s[0] == 0);
    check("link show default", IShellLinkW_GetShowCmd(w, &show) == S_OK && show == SW_SHOWNORMAL);
    check("link clean", IPersistFile_IsDirty(f) == S_FALSE);
    LPOLESTR cur = NULL;
    check("link no file yet", IPersistFile_GetCurFile(f, &cur) == S_FALSE && cur && cur[0] == '*');
    CoTaskMemFree(cur);

    check("link SetPath", IShellLinkW_SetPath(w, self) == S_OK);
    check("link dirty", IPersistFile_IsDirty(f) == S_OK);
    IShellLinkW_SetArguments(w, L"child \"two words\"");
    IShellLinkW_SetWorkingDirectory(w, dir);
    IShellLinkW_SetDescription(w, L"A description");
    IShellLinkW_SetIconLocation(w, ico, 2);
    IShellLinkA_SetHotkey(a, 0x0641);
    IShellLinkA_SetShowCmd(a, SW_SHOWMINNOACTIVE);
    check("link A reads W", IShellLinkA_GetDescription(a, n, 300) == S_OK && lstrcmpA(n, "A description") == 0);
    check("link cut", IShellLinkA_GetDescription(a, n, 4) == S_OK && lstrcmpA(n, "A d") == 0);
    WIN32_FIND_DATAW fd;
    check("link find data", IShellLinkW_GetPath(w, s, 300, &fd, 0) == S_OK && same(s, self) && fd.nFileSizeLow != 0);

    WCHAR bad[MAX_PATH];
    join(bad, L"no-such-dir\\x.lnk");
    check("link save fails", IPersistFile_Save(f, bad, TRUE) == HRESULT_FROM_WIN32(ERROR_PATH_NOT_FOUND));
    check("link save", IPersistFile_Save(f, lnk, TRUE) == S_OK && IPersistFile_IsDirty(f) == S_FALSE);
    check("link its file", IPersistFile_GetCurFile(f, &cur) == S_OK && same(cur, lnk));
    CoTaskMemFree(cur);
    IPersistFile_Release(f);
    IShellLinkA_Release(a);
    check("link last release", IShellLinkW_Release(w) == 0);

    r = CoCreateInstance(&clsid_link, NULL, CLSCTX_INPROC_SERVER, &iid_file, (void **)&f);
    check("load missing", r == S_OK && IPersistFile_Load(f, bad, STGM_READ) == HRESULT_FROM_WIN32(ERROR_PATH_NOT_FOUND));
    check("load not a link", FAILED(IPersistFile_Load(f, self, STGM_READ)));
    check("load", IPersistFile_Load(f, lnk, STGM_READ) == S_OK && IPersistFile_IsDirty(f) == S_FALSE);
    IPersistFile_QueryInterface(f, &iid_link_w, (void **)&w);
    check("load path", IShellLinkW_GetPath(w, s, 300, NULL, 0) == S_OK && same(s, self));
    check("load arguments", IShellLinkW_GetArguments(w, s, 300) == S_OK && same(s, L"child \"two words\""));
    check("load directory", IShellLinkW_GetWorkingDirectory(w, s, 300) == S_OK && same(s, dir));
    check("load description", IShellLinkW_GetDescription(w, s, 300) == S_OK && same(s, L"A description"));
    check("load icon", IShellLinkW_GetIconLocation(w, s, 300, &index) == S_OK && same(s, ico) && index == 2);
    check("load numbers", IShellLinkW_GetHotkey(w, &key) == S_OK && key == 0x641 &&
                              IShellLinkW_GetShowCmd(w, &show) == S_OK && show == SW_SHOWMINNOACTIVE);
    check("load resolve", IShellLinkW_Resolve(w, NULL, SLR_NO_UI) == S_OK);
    LPITEMIDLIST pidl = NULL;
    check("load id list", IShellLinkW_GetIDList(w, &pidl) == S_OK && SHGetPathFromIDListW(pidl, s) && same(s, self));
    IShellLinkW_SetPath(w, L"");
    check("id list sets the path", IShellLinkW_SetIDList(w, pidl) == S_OK &&
                                       IShellLinkW_GetPath(w, s, 300, NULL, 0) == S_OK && same(s, self));
    CoTaskMemFree(pidl);
    IShellLinkW_Release(w);
    IPersistFile_Release(f);
}

static BOOL string_is(IPropertyStore *p, const WCHAR *want) {
    PROPVARIANT v;
    BOOL ok = IPropertyStore_GetValue(p, &key_id, &v) == S_OK && v.vt == VT_LPWSTR && lstrcmpW(v.pwszVal, want) == 0;
    PropVariantClear(&v);
    return ok;
}

static void test_store(void) {
    WCHAR other[MAX_PATH];
    IPersistFile *f = NULL;
    IPropertyStore *p = NULL;
    PROPVARIANT v;
    PROPERTYKEY k;
    DWORD n = 9;
    join(other, L"store.lnk");
    CoCreateInstance(&clsid_link, NULL, CLSCTX_INPROC_SERVER, &iid_file, (void **)&f);
    check("store interface", IPersistFile_QueryInterface(f, &iid_store, (void **)&p) == S_OK);
    check("store empty", IPropertyStore_GetCount(p, &n) == S_OK && n == 0 &&
                             IPropertyStore_GetValue(p, &key_id, &v) == S_OK && v.vt == VT_EMPTY);
    PropVariantInit(&v);
    v.vt = VT_LPWSTR;
    v.pwszVal = L"First";
    check("store set", IPropertyStore_SetValue(p, &key_id, &v) == S_OK && string_is(p, L"First"));
    v.vt = VT_BSTR;
    v.bstrVal = SysAllocString(L"Vendor.App");
    check("store replace", IPropertyStore_SetValue(p, &key_id, &v) == S_OK && string_is(p, L"Vendor.App"));
    PropVariantClear(&v);
    v.vt = VT_BOOL;
    v.boolVal = VARIANT_TRUE;
    check("store bool", IPropertyStore_SetValue(p, &key_new, &v) == S_OK);
    v.vt = VT_CLSID;
    v.puuid = (GUID *)&clsid_link;
    check("store guid", IPropertyStore_SetValue(p, &key_class, &v) == S_OK);
    check("store key", IPropertyStore_GetCount(p, &n) == S_OK && n == 3 && IPropertyStore_GetAt(p, 1, &k) == S_OK &&
                           k.pid == 8 && FAILED(IPropertyStore_GetAt(p, 3, &k)));
    check("store commit", IPropertyStore_Commit(p) == S_OK && IPersistFile_Save(f, other, FALSE) == S_OK);
    IPropertyStore_Release(p);
    IPersistFile_Release(f);

    CoCreateInstance(&clsid_link, NULL, CLSCTX_INPROC_SERVER, &iid_file, (void **)&f);
    IPersistFile_QueryInterface(f, &iid_store, (void **)&p);
    check("store load", IPersistFile_Load(f, other, 0) == S_OK && string_is(p, L"Vendor.App"));
    check("store load bool", IPropertyStore_GetValue(p, &key_new, &v) == S_OK && v.vt == VT_BOOL &&
                                 v.boolVal == VARIANT_TRUE);
    check("store load guid", IPropertyStore_GetValue(p, &key_class, &v) == S_OK && v.vt == VT_CLSID &&
                                 v.puuid->Data1 == clsid_link.Data1);
    PropVariantClear(&v);
    check("store take out", IPropertyStore_SetValue(p, &key_id, &v) == S_OK && IPropertyStore_GetCount(p, &n) == S_OK &&
                                n == 2);
    IPropertyStore_Release(p);
    IPersistFile_Release(f);
    DeleteFileW(other);
}

static void test_environment(void) {
    WCHAR s[300], want[300], other[MAX_PATH];
    IShellLinkW *w = NULL;
    IPersistFile *f = NULL;
    join(other, L"env.lnk");
    SetEnvironmentVariableW(L"MWLINK", L"C:\\windows");
    lstrcpyW(want, L"C:\\windows\\nothing.exe");
    for (int again = 0; again < 2; again++) {
        CoCreateInstance(&clsid_link, NULL, CLSCTX_INPROC_SERVER, &iid_link_w, (void **)&w);
        IShellLinkW_QueryInterface(w, &iid_file, (void **)&f);
        if (!again)
            IShellLinkW_SetPath(w, L"%MWLINK%\\nothing.exe");
        else
            check("env load", IPersistFile_Load(f, other, 0) == S_OK);
        check("env expanded", IShellLinkW_GetPath(w, s, 300, NULL, 0) == S_OK && same(s, want));
        check("env raw", IShellLinkW_GetPath(w, s, 300, NULL, SLGP_RAWPATH) == S_OK && same(s, L"%MWLINK%\\nothing.exe"));
        if (!again)
            check("env save", IPersistFile_Save(f, other, FALSE) == S_OK);
        IPersistFile_Release(f);
        IShellLinkW_Release(w);
    }
    DeleteFileW(other);
}

static void test_run(void) {
    SHELLEXECUTEINFOW x = {0};
    DWORD code = 0;
    x.cbSize = sizeof x;
    x.fMask = SEE_MASK_NOCLOSEPROCESS;
    x.lpFile = lnk;
    x.lpParameters = L"more";
    x.nShow = SW_SHOWNORMAL;
    check("run", ShellExecuteExW(&x) && x.hProcess);
    if (x.hProcess && WaitForSingleObject(x.hProcess, 20000) == WAIT_OBJECT_0)
        GetExitCodeProcess(x.hProcess, &code);
    check("run as the link says", code == 77);
}

// The child of `run`: its arguments, its directory and its show command.
static int child(int argc, WCHAR **argv) {
    WCHAR here[MAX_PATH];
    STARTUPINFOW si;
    GetStartupInfoW(&si);
    GetCurrentDirectoryW(MAX_PATH, here);
    if (argc != 4 || !same(argv[2], L"two words") || !same(argv[3], L"more"))
        return 1;
    if (!same(here, dir))
        return 2;
    return si.wShowWindow == SW_SHOWMINNOACTIVE ? 77 : 3;
}

#pragma pack(push, 1)
typedef struct {
    WORD reserved, type, count;
    struct {
        BYTE w, h, colors, reserved;
        WORD planes, bits;
        DWORD size, offset;
    } e[2];
} icon_file;
#pragma pack(pop)

static DWORD image(BYTE *p, int side) {
    BITMAPINFOHEADER *h = (void *)p;
    DWORD pixels = side * side * 4, mask = side * 4; // the mask's rows are 32-bit
    h->biSize = sizeof *h;
    h->biWidth = side;
    h->biHeight = 2 * side;
    h->biPlanes = 1;
    h->biBitCount = 32;
    DWORD *c = (DWORD *)(h + 1);
    for (int i = 0; i < side * side; i++)
        c[i] = 0xFF2040FF;
    return sizeof *h + pixels + mask;
}

static int side_of(HICON h) {
    ICONINFO i;
    BITMAP b = {0};
    if (!h || !GetIconInfo(h, &i))
        return 0;
    GetObjectW(i.hbmColor, sizeof b, &b);
    DeleteObject(i.hbmColor);
    DeleteObject(i.hbmMask);
    return b.bmWidth;
}

static BYTE file[16384];

static void test_icons(void) {
    icon_file *f = (void *)file;
    f->type = 1;
    f->count = 2;
    DWORD at = sizeof *f;
    const int sides[2] = {16, 32};
    for (int i = 0; i < 2; i++) {
        f->e[i].w = f->e[i].h = (BYTE)sides[i];
        f->e[i].planes = 1;
        f->e[i].bits = 32;
        f->e[i].offset = at;
        f->e[i].size = image(file + at, sides[i]);
        at += f->e[i].size;
    }
    save_file(ico, file, at);

    HICON big = NULL, small = NULL, two[2] = {0};
    UINT ids[2];
    check("icon count", (UINT_PTR)ExtractIconW(NULL, ico, (UINT)-1) == 1);
    check("icon extract", side_of(ExtractIconW(NULL, ico, 0)) == 32);
    check("icon none there", ExtractIconW(NULL, ico, 5) == NULL);
    check("icon missing file", (UINT_PTR)ExtractIconW(NULL, L"C:\\no\\such.ico", 0) == 1);
    check("icon ex", ExtractIconExW(ico, 0, &big, &small, 1) == 1 && side_of(big) == 32 && side_of(small) == 16);
    check("icon ex count", ExtractIconExW(ico, -1, NULL, NULL, 0) == 1);
    check("icon private two sizes",
          PrivateExtractIconsW(ico, 0, MAKELONG(32, 16), MAKELONG(32, 16), two, ids, 2, 0) == 2 &&
              side_of(two[0]) == 32 && side_of(two[1]) == 16);
    check("icon private missing", PrivateExtractIconsW(L"C:\\no\\such.ico", 0, 32, 32, two, ids, 1, 0) == 0xFFFFFFFF);
    char icoA[MAX_PATH];
    WideCharToMultiByte(CP_ACP, 0, ico, -1, icoA, MAX_PATH, NULL, NULL);
    HICON fromA = ExtractIconA(NULL, icoA, 0), bigA = NULL, oneA = NULL;
    check("icon ANSI", side_of(fromA) == 32 && ExtractIconExA(icoA, 0, &bigA, NULL, 1) == 1 && side_of(bigA) == 32 &&
                           PrivateExtractIconsA(icoA, 0, 16, 16, &oneA, ids, 1, 0) == 1 && side_of(oneA) == 16);
    DestroyIcon(fromA);
    DestroyIcon(bigA);
    DestroyIcon(oneA);
    SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, NULL, NULL);
    check("icon LoadImage", side_of(LoadImageW(NULL, ico, IMAGE_ICON, 16, 16, LR_LOADFROMFILE)) == 16);
    SetLastError(0);
    check("icon LoadImage missing", !LoadImageW(NULL, L"C:\\no-such.ico", IMAGE_ICON, 0, 0, LR_LOADFROMFILE) &&
                                        GetLastError() == ERROR_FILE_NOT_FOUND);
    DestroyIcon(big);
    DestroyIcon(small);
    DestroyIcon(two[0]);
    DestroyIcon(two[1]);
    DeleteFileW(ico);
}

static void test_bitmap(void) {
    ZeroMemory(file, sizeof file);
    file[0] = 'B';
    file[1] = 'M';
    BITMAPINFOHEADER h = {sizeof h, 5, 7, 1, 32, 0, 0, 0, 0, 0, 0};
    DWORD offset = 14 + sizeof h, size = offset + 5 * 7 * 4;
    CopyMemory(file + 2, &size, 4);
    CopyMemory(file + 10, &offset, 4);
    CopyMemory(file + 14, &h, sizeof h);
    save_file(bmp, file, size);
    HBITMAP b = LoadImageW(NULL, bmp, IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE);
    BITMAP i = {0};
    check("bitmap", b && GetObjectW(b, sizeof i, &i) && i.bmWidth == 5 && i.bmHeight == 7);
    DeleteObject(b);
    DeleteFileW(bmp);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    WCHAR temp[MAX_PATH];
    GetTempPathW(MAX_PATH, temp);
    lstrcpyW(dir, temp);
    lstrcatW(dir, L"m11 shell link");
    int argc;
    WCHAR **argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (argc > 1)
        ExitProcess(child(argc, argv));
    CreateDirectoryW(dir, NULL);
    join(lnk, L"a.lnk");
    join(ico, L"a.ico");
    join(bmp, L"a.bmp");
    CoInitialize(NULL);
    test_link();
    test_store();
    test_environment();
    test_run();
    test_icons();
    test_bitmap();
    CoUninitialize();
    DeleteFileW(lnk);
    RemoveDirectoryW(dir);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
