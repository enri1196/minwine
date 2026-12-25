// level: kernel32-only
// link: shell32 ole32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1204): SHGetDesktopFolder's IShellFolder and its enumerator, over the
// desktop, This PC and a directory of the program's own.
// m11_wow64_shell_folder builds it for x86.
//
// Self-checking against Learn. Where Learn leaves the answer open the line
// starts with "observe"; a native run can settle those. So do the lines where
// native run 51756426351 did not agree with our rule (D1241).

#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#define INITGUID
#include <stddef.h>
#include <windows.h>
#include <objbase.h>
#include <shlobj.h>

// memcpy and memset, in both widths.
#include "nocrt32.h"

static const IID folder_iid = {0x000214E6, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const IID enum_iid = {0x000214F2, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const IID unknown_iid = {0, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const IID persist_iid = {0x0000010C, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};

static const IID persist_folder_iid = {0x000214EA, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}};
static const IID persist_folder2_iid = {0x1AC3D9F0, 0x175C, 0x11D1, {0x95, 0xBE, 0, 0x60, 0x97, 0x97, 0xEA, 0x4F}};
static const IID folder2_iid = {0x93F2F68C, 0x1D1B, 0x11D3, {0xA3, 0x0E, 0, 0xC0, 0x4F, 0x79, 0xAB, 0xD1}};

static HANDLE out;
static int fails;
static WCHAR root[MAX_PATH];
// 8 where the file system does not keep the hidden attribute, and so
// hidden.txt is a file like the others; otherwise 0.
static unsigned shown;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

#include "m11_observe.h"

static void join(WCHAR *to, const WCHAR *dir, const WCHAR *name) {
    lstrcpyW(to, dir);
    lstrcatW(to, L"\\");
    lstrcatW(to, name);
}

static void make(const WCHAR *name, DWORD attributes) {
    WCHAR path[MAX_PATH];

    join(path, root, name);
    CloseHandle(CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, attributes, NULL));
}

// The name of `item`, in `flags`'s form, is `want`.
static BOOL named(IShellFolder *f, LPCITEMIDLIST item, DWORD flags, const WCHAR *want) {
    STRRET s;
    BOOL ok;

    memset(&s, 0xCC, sizeof s);
    if (IShellFolder_GetDisplayNameOf(f, item, flags, &s) != S_OK || s.uType != STRRET_WSTR)
        return FALSE;
    ok = !lstrcmpiW(s.pOleStr, want);
    CoTaskMemFree(s.pOleStr);
    return ok;
}

// The list after `l`'s first item.
static LPITEMIDLIST after(LPITEMIDLIST l) {
    return (LPITEMIDLIST)((BYTE *)l + l->mkid.cb);
}

// The items `f` gives for `flags`; the bits of a.txt 1, b.txt 2, sub 4,
// hidden.txt 8, and 0x100 for each other one.
static unsigned listed(IShellFolder *f, DWORD flags) {
    static const WCHAR *names[] = {L"a.txt", L"b.txt", L"sub", L"hidden.txt"};
    IEnumIDList *e = NULL;
    LPITEMIDLIST item;
    unsigned seen = 0;
    ULONG n;
    int i;

    if (IShellFolder_EnumObjects(f, NULL, flags, &e) != S_OK || !e)
        return 0x80000000;
    while (IEnumIDList_Next(e, 1, &item, &n) == S_OK && n == 1) {
        for (i = 0; i < 4 && !named(f, item, SHGDN_INFOLDER | SHGDN_FORPARSING, names[i]); i++)
            ;
        seen += i < 4 ? 1u << i : 0x100;
        CoTaskMemFree(item);
    }
    IEnumIDList_Release(e);
    return seen;
}

// Which of the interfaces that name a folder the desktop has, and the class
// it gives.
static void persists(IShellFolder *d) {
    static const struct {
        const char *name;
        const IID *iid;
    } all[] = {
        {"QueryInterface IPersist, a pointer", &persist_iid},
        {"QueryInterface IPersistFolder, a pointer", &persist_folder_iid},
        {"QueryInterface IPersistFolder2, a pointer", &persist_folder2_iid},
        {"QueryInterface IShellFolder2, a pointer", &folder2_iid},
    };

    for (int i = 0; i < 4; i++) {
        IPersist *p = (IPersist *)d;
        HRESULT h = IShellFolder_QueryInterface(d, all[i].iid, (void **)&p);

        OBSERVE_HEX(all[i].name, h, p != NULL);
        if (h != S_OK || !p)
            continue;
        if (i < 3) {
            CLSID c = {0};

            h = IPersist_GetClassID(p, &c);
            // The desktop's class is 00021400-0000-0000-C000-000000000046.
            OBSERVE_HEX("GetClassID, its first and last field", h, c.Data1, c.Data4[7]);
        }
        IPersist_Release(p);
    }
}

static void desktop(IShellFolder *d) {
    IShellFolder *pc = NULL;
    IUnknown *u = NULL;
    IEnumIDList *e = NULL;
    LPITEMIDLIST l = NULL, item = NULL;
    ULONG n = 9, attributes;
    BOOL drive = FALSE;
    WCHAR this_pc[] = L"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", c[] = L"C:\\";

    check("QueryInterface IUnknown", IShellFolder_QueryInterface(d, &unknown_iid, (void **)&u) == S_OK && u);
    if (u)
        IUnknown_Release(u);
    persists(d);

    attributes = SFGAO_FOLDER;
    check("the desktop is a folder", IShellFolder_GetAttributesOf(d, 0, NULL, &attributes) == S_OK &&
                                         attributes == SFGAO_FOLDER);
    check("parse This PC", IShellFolder_ParseDisplayName(d, NULL, NULL, this_pc, NULL, &l, NULL) == S_OK && l);
    check("its parsing name", l && named(d, l, SHGDN_FORPARSING, this_pc));
    check("bind to This PC", l && IShellFolder_BindToObject(d, l, NULL, &folder_iid, (void **)&pc) == S_OK && pc);
    CoTaskMemFree(l);
    if (!pc)
        return;
    check("This PC enumerates", IShellFolder_EnumObjects(pc, NULL, SHCONTF_FOLDERS, &e) == S_OK && e);
    while (e && IEnumIDList_Next(e, 1, &item, NULL) == S_OK) {
        drive |= named(pc, item, SHGDN_FORPARSING, c);
        CoTaskMemFree(item);
    }
    check("drive C is one of them", drive);
    if (e)
        IEnumIDList_Release(e);
    l = NULL;
    check("This PC parses C:\\", IShellFolder_ParseDisplayName(pc, NULL, NULL, c, &n, &l, NULL) == S_OK && l);
    // 9 is what the program put there.
    OBSERVE("characters eaten of the 3", n);
    check("named by its path", l && named(pc, l, SHGDN_FORPARSING, c));
    CoTaskMemFree(l);
    IShellFolder_Release(pc);

    e = NULL;
    check("the desktop enumerates",
          IShellFolder_EnumObjects(d, NULL, SHCONTF_FOLDERS | SHCONTF_NONFOLDERS, &e) == S_OK && e);
    if (e)
        IEnumIDList_Release(e);
}

#define ASKED (SFGAO_FOLDER | SFGAO_FILESYSTEM)

// Ask `e` for `celt` items: the result, the count, and the items freed.
static ULONG next(IEnumIDList *e, ULONG celt) {
    LPITEMIDLIST items[5] = {0};
    ULONG n = 9;
    HRESULT h = IEnumIDList_Next(e, celt, items, &n);

    OBSERVE_HEX("Next of, its result, the count", celt, h, n);
    for (ULONG i = 0; SUCCEEDED(h) && i < n && i < celt; i++)
        CoTaskMemFree(items[i]);
    return SUCCEEDED(h) && n <= celt ? n : 0;
}

static void directory(IShellFolder *d) {
    IShellFolder *f = NULL, *sub = NULL;
    IEnumIDList *e = NULL;
    LPITEMIDLIST l = NULL, whole = NULL, a = NULL, b = NULL, gone;
    WCHAR path[MAX_PATH], a_name[] = L"a.txt", b_name[] = L"B.TXT", deep[] = L"sub\\in.txt", none[] = L"none.txt";
    ULONG n, count = 3 + shown / 8, attributes;
    HRESULT h;
    void *p;

    attributes = SFGAO_FOLDER | SFGAO_FILESYSTEM;
    n = 99999;
    check("parse a path", IShellFolder_ParseDisplayName(d, NULL, NULL, root, &n, &l, &attributes) == S_OK && l);
    OBSERVE("all of it eaten, nothing, not written", n == (ULONG)lstrlenW(root), n == 0, n == 99999);
    // Learn: those that were requested and are true will be set.
    OBSERVE_HEX("the folder's attributes", attributes);
    check("a folder of the file system", (attributes & ASKED) == ASKED);
    h = SHParseDisplayName(root, NULL, &whole, 0, NULL);
    check("SHParseDisplayName", h == S_OK && whole);
    if (l && whole) {
        OBSERVE("lists equal byte for byte, their sizes", ILIsEqual(l, whole), (int)(ILGetSize(l) - ILGetSize(whole)));
        // Learn: two lists of one item can differ in their bytes, and
        // CompareIDs is the comparison to use.
        h = IShellFolder_CompareIDs(d, 0, l, whole);
        OBSERVE_HEX("CompareIDs of the two", h);
        check("both name the same path", SHGetPathFromIDListW(whole, path) && !lstrcmpiW(path, root) &&
                                             SHGetPathFromIDListW(l, path) && !lstrcmpiW(path, root));
    }
    CoTaskMemFree(whole);
    check("bind to the directory", l && IShellFolder_BindToObject(d, l, NULL, &folder_iid, (void **)&f) == S_OK && f);
    if (!f)
        return;

    check("files", listed(f, SHCONTF_NONFOLDERS) == 3 + shown);
    check("folders", listed(f, SHCONTF_FOLDERS) == 4);
    check("both", listed(f, SHCONTF_FOLDERS | SHCONTF_NONFOLDERS) == 7 + shown);
    check("hidden ones too", listed(f, SHCONTF_FOLDERS | SHCONTF_NONFOLDERS | SHCONTF_INCLUDEHIDDEN) == 15);

    IShellFolder_EnumObjects(f, NULL, SHCONTF_FOLDERS | SHCONTF_NONFOLDERS, &e);
    if (e) {
        ULONG all = 0, got, i = 0;

        // However many items one call gives.
        do
            all += got = next(e, 5);
        while (got && ++i < 8);
        check("every item once", all == count);
        next(e, 1);
        check("Reset", IEnumIDList_Reset(e) == S_OK);
        OBSERVE_HEX("Skip all but one", IEnumIDList_Skip(e, count - 1));
        next(e, 2);
        OBSERVE_HEX("Skip past the end", IEnumIDList_Skip(e, 1));
        IEnumIDList_Reset(e);
        OBSERVE_HEX("Skip one", IEnumIDList_Skip(e, 1));
        next(e, 1);
        IEnumIDList_Reset(e);
        OBSERVE_HEX("Skip more than there are", IEnumIDList_Skip(e, count + 5));
        next(e, 1);
    }
    if (e) {
        IEnumIDList *copy = NULL;
        p = NULL;
        check("the enumerator's own interface", IEnumIDList_QueryInterface(e, &enum_iid, &p) == S_OK && p == e);
        if (p)
            IEnumIDList_Release(e);
        h = IEnumIDList_Clone(e, &copy);
        OBSERVE_HEX("Clone", h);
        if (copy)
            IEnumIDList_Release(copy);
        check("the last reference", IEnumIDList_Release(e) == 0);
    }

    check("parse a file", IShellFolder_ParseDisplayName(f, NULL, NULL, a_name, NULL, &a, NULL) == S_OK && a);
    check("in any case", IShellFolder_ParseDisplayName(f, NULL, NULL, b_name, NULL, &b, NULL) == S_OK && b);
    gone = (LPITEMIDLIST)f;
    h = IShellFolder_ParseDisplayName(f, NULL, NULL, none, NULL, &gone, NULL);
    check("a file that is not there", h == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND) && !gone);
    if (a && b) {
        LPCITEMIDLIST both[2] = {a, b}, mixed[2] = {a, NULL};

        check("one item", after(a)->mkid.cb == 0);
        check("the name as on disk", named(f, b, SHGDN_INFOLDER | SHGDN_FORPARSING, L"b.txt"));
        join(path, root, L"a.txt");
        check("the whole path", named(f, a, SHGDN_FORPARSING, path));
        check("a before b", (short)HRESULT_CODE(IShellFolder_CompareIDs(f, 0, a, b)) < 0);
        check("b after a", (short)HRESULT_CODE(IShellFolder_CompareIDs(f, 0, b, a)) > 0);
        check("a is a", IShellFolder_CompareIDs(f, 0, a, a) == S_OK);
        attributes = SFGAO_FOLDER | SFGAO_FILESYSTEM;
        h = IShellFolder_GetAttributesOf(f, 2, both, &attributes);
        OBSERVE_HEX("two files' attributes", h, attributes);
        check("files are no folders", h == S_OK && (attributes & ASKED) == SFGAO_FILESYSTEM);
        attributes = 0;
        h = IShellFolder_GetAttributesOf(f, 1, both, &attributes);
        OBSERVE_HEX("a file's when none is asked for", h, attributes);
        p = f;
        h = IShellFolder_BindToObject(f, a, NULL, &folder_iid, &p);
        check("no folder from a file", FAILED(h) && !p);
        OBSERVE_HEX("BindToObject of a file", h);
        // The absolute list is the folder's and the item's.
        n = ILGetSize(l) - 2;
        whole = CoTaskMemAlloc(n + ILGetSize(a));
        memcpy(whole, l, n);
        memcpy((BYTE *)whole + n, a, ILGetSize(a));
        check("SHGetPathFromIDListW", SHGetPathFromIDListW(whole, path) &&
                                          !lstrcmpiW(path + lstrlenW(path) - 5, L"a.txt"));
        CoTaskMemFree(whole);
        attributes = SFGAO_FOLDER;
        mixed[1] = after(a);
        h = IShellFolder_GetAttributesOf(f, 2, mixed, &attributes);
        OBSERVE_HEX("a file's and the folder's own", h, attributes);
    }
    CoTaskMemFree(a);
    a = NULL;
    check("parse below", IShellFolder_ParseDisplayName(f, NULL, NULL, deep, NULL, &a, NULL) == S_OK && a);
    check("two items", a && after(a)->mkid.cb && !after(after(a))->mkid.cb);
    if (a) {
        after(a)->mkid.cb = 0;
        check("bind to the folder below",
              IShellFolder_BindToObject(f, a, NULL, &folder_iid, (void **)&sub) == S_OK && sub);
        if (sub) {
            check("its one file", listed(sub, SHCONTF_NONFOLDERS) == 0x100);
            IShellFolder_Release(sub);
        }
    }
    CoTaskMemFree(a);
    CoTaskMemFree(b);
    CoTaskMemFree(l);
    check("the folder's last reference", IShellFolder_Release(f) == 0);
}

void entry(void) {
    IShellFolder *d = NULL;
    WCHAR path[MAX_PATH];

    out = GetStdHandle(STD_OUTPUT_HANDLE);
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    GetTempPathW(MAX_PATH, path);
    GetLongPathNameW(path, root, MAX_PATH);
    lstrcatW(root, L"m11_shell_folder");
    CreateDirectoryW(root, NULL);
    join(path, root, L"sub");
    CreateDirectoryW(path, NULL);
    make(L"a.txt", FILE_ATTRIBUTE_NORMAL);
    make(L"b.txt", FILE_ATTRIBUTE_NORMAL);
    make(L"hidden.txt", FILE_ATTRIBUTE_HIDDEN);
    join(path, root, L"hidden.txt");
    shown = GetFileAttributesW(path) & FILE_ATTRIBUTE_HIDDEN ? 0 : 8;
    OBSERVE("hidden attribute lost", shown);
    make(L"sub\\in.txt", FILE_ATTRIBUTE_NORMAL);

    check("SHGetDesktopFolder", SHGetDesktopFolder(&d) == S_OK && d);
    if (d) {
        desktop(d);
        directory(d);
        IShellFolder_Release(d);
    }

    join(path, root, L"sub\\in.txt");
    DeleteFileW(path);
    join(path, root, L"hidden.txt");
    DeleteFileW(path);
    join(path, root, L"b.txt");
    DeleteFileW(path);
    join(path, root, L"a.txt");
    DeleteFileW(path);
    join(path, root, L"sub");
    RemoveDirectoryW(path);
    check("no handle left open", RemoveDirectoryW(root));
    CoUninitialize();
    ExitProcess(fails);
}
