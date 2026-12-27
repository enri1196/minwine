// level: crt
// link: shlwapi user32 gdi32 advapi32
//
// M11, D1324: shlwapi's path functions by Learn's page of each. Its rules
// that Wine answers differently, and minwine's inferred ones, are in
// m11_b_p17_paths_learn.c.
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"

static WCHAR dir[MAX_PATH];

static void put_file(const WCHAR *path) {
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) check("create", 0);
    else CloseHandle(h);
}

static void compare(void) {
    WCHAR w[MAX_PATH];
    char a[MAX_PATH];
    check("common", PathCommonPrefixW(L"D:\\maps\\north\\a.map", L"d:\\MAPS\\south\\b.map", w) == 7 && same_w(w, L"D:\\maps"));
    check("common-a", PathCommonPrefixA("D:\\maps\\n", "D:\\mapset\\n", a) == 3 && same_a(a, "D:\\"));
    check("common-none", PathCommonPrefixW(L"D:\\maps", L"E:\\maps", w) == 0 && same_w(w, L""));
    check("prefix", PathIsPrefixW(L"D:\\maps", L"D:\\maps\\north") && PathIsPrefixA("D:\\", "D:\\maps"));
    check("prefix-part", !PathIsPrefixW(L"D:\\map", L"D:\\maps\\north") && !PathIsPrefixA("E:\\", "D:\\maps"));
    check("root", PathIsSameRootW(L"D:\\maps\\north", L"d:\\saves") && !PathIsSameRootA("D:\\maps", "E:\\maps"));
    check("root-unc", PathIsSameRootW(L"\\\\box\\share\\one", L"\\\\box\\share\\two")
        && !PathIsSameRootW(L"\\\\box\\share\\one", L"\\\\box\\other\\one"));
}

static void relative(void) {
    WCHAR w[MAX_PATH];
    char a[MAX_PATH];
    check("rel-up", PathRelativePathToW(w, L"D:\\maps\\north", FILE_ATTRIBUTE_DIRECTORY, L"D:\\maps\\south\\b.map", 0)
        && same_w(w, L"..\\south\\b.map"));
    check("rel-up2", PathRelativePathToA(a, "D:\\maps\\north\\old", FILE_ATTRIBUTE_DIRECTORY, "D:\\saves", FILE_ATTRIBUTE_DIRECTORY)
        && same_a(a, "..\\..\\..\\saves"));
    check("rel-file", PathRelativePathToW(w, L"D:\\maps\\north\\a.map", 0, L"D:\\maps\\south\\b.map", 0)
        && same_w(w, L"..\\south\\b.map"));
    check("rel-below", PathRelativePathToW(w, L"D:\\maps", FILE_ATTRIBUTE_DIRECTORY, L"D:\\maps\\north\\a.map", 0)
        && same_w(w, L".\\north\\a.map"));
    check("rel-drive", !PathRelativePathToW(w, L"D:\\maps", FILE_ATTRIBUTE_DIRECTORY, L"E:\\maps", 0) && same_w(w, L""));
}

static void parts(void) {
    const WCHAR *w = L"D:\\maps\\north\\a.map";
    const char *a = "maps\\north";
    check("next", AT(PathFindNextComponentW(w), w) == 3 && AT(PathFindNextComponentW(w + 3), w) == 8);
    check("next-last", AT(PathFindNextComponentA(a + 5), a) == 10 && !PathFindNextComponentA(""));
    w = L"tool.exe /size 40 \"big one\"";
    a = "\"C:\\My Tools\\tool.exe\" -v";
    check("args", AT(PathGetArgsW(w), w) == 9 && AT(PathGetArgsA(a), a) == 23);
    check("args-none", *PathGetArgsW(L"tool.exe") == 0 && *PathGetArgsA("") == 0);
    WCHAR buf[64];
    char abuf[64];
    wcscpy(buf, w);
    strcpy(abuf, a);
    PathRemoveArgsW(buf);
    PathRemoveArgsA(abuf);
    check("args-off", same_w(buf, L"tool.exe") && same_a(abuf, "\"C:\\My Tools\\tool.exe\""));
    check("spec", PathIsFileSpecW(L"a.map") && PathIsFileSpecA("folder") && !PathIsFileSpecW(L"north\\a.map")
        && !PathIsFileSpecA("D:a.map"));
    check("lfn", PathIsLFNFileSpecW(L"northern-map.dat") && PathIsLFNFileSpecA("a.level") && !PathIsLFNFileSpecW(L"NORTH.MAP"));
    check("unc-server", PathIsUNCServerW(L"\\\\box") && !PathIsUNCServerA("\\\\box\\share") && !PathIsUNCServerW(L"D:\\box"));
    check("unc-share", PathIsUNCServerShareW(L"\\\\box\\share") && !PathIsUNCServerShareA("\\\\box")
        && !PathIsUNCServerShareW(L"\\\\box\\share\\a"));
    wcscpy(buf, L"D:\\art\\icons.dll,12");
    strcpy(abuf, "icons.dll,-7");
    check("icon", PathParseIconLocationW(buf) == 12 && same_w(buf, L"D:\\art\\icons.dll") && PathParseIconLocationA(abuf) == -7
        && same_a(abuf, "icons.dll"));
    wcscpy(buf, L"icons.dll");
    check("icon-none", PathParseIconLocationW(buf) == 0 && same_w(buf, L"icons.dll"));
    const WCHAR *ends[] = {L"-old.map", L".MAP", L".map"};
    const char *aends[] = {".txt", ".doc"};
    check("suffix-none", !PathFindSuffixArrayA("north.map", aends, 2));
    // One of the two is another on Windows (run 52106714478): the case may not
    // count, against Learn, or the answer be in the path.
    observe("suffix", PathFindSuffixArrayW(L"north.map", ends, 3) == ends[2]);
    observe("suffix case", !PathFindSuffixArrayW(L"north.map", ends, 2));
}

static void shapes(void) {
    WCHAR w[MAX_PATH];
    char a[MAX_PATH];
    check("build", PathBuildRootW(w, 3) == w && same_w(w, L"D:\\") && PathBuildRootA(a, 25) == a && same_a(a, "Z:\\"));
    wcscpy(w, L"D:\\saves\\slot[4].sav");
    strcpy(a, "slot[x].sav");
    PathUndecorateW(w);
    PathUndecorateA(a);
    check("undecorate", same_w(w, L"D:\\saves\\slot.sav") && same_a(a, "slot[x].sav"));
    wcscpy(w, L"D:\\MAPS\\NORTH");
    strcpy(a, "D:\\Maps\\NORTH");
    check("pretty-mixed", !PathMakePrettyA(a) && same_a(a, "D:\\Maps\\NORTH"));
    check("ex", PathCompactPathExW(w, L"D:\\maps\\northern\\village.map", 20, 0) && lstrlenW(w) == 19
        && StrStrW(w, L"...\\village.map") && !StrCmpNW(w, L"D:", 2));
    check("ex-fits", PathCompactPathExA(a, "D:\\a.map", 10, 0) && same_a(a, "D:\\a.map"));
}

static void specs(void) {
    check("match", PathMatchSpecExW(L"north.map", L"*.sav;*.MAP", PMSF_MULTIPLE) == S_OK
        && PathMatchSpecExA("north.map", "n?rth.*", PMSF_NORMAL) == S_OK);
    check("match-no", PathMatchSpecExW(L"north.map", L"*.sav", PMSF_NORMAL) == S_FALSE);
    check("types", (PathGetCharTypeW(L'*') & GCT_WILD) && (PathGetCharTypeW(L'\\') & GCT_SEPARATOR)
        && (PathGetCharTypeA('k') & (GCT_LFNCHAR | GCT_SHORTCHAR)) == (GCT_LFNCHAR | GCT_SHORTCHAR)
        && PathGetCharTypeW(L'|') == GCT_INVALID);
}

static void files(void) {
    WCHAR w[MAX_PATH], sub[MAX_PATH], file[MAX_PATH];
    check("empty", PathIsDirectoryEmptyW(dir));
    swprintf(sub, MAX_PATH, L"%ls\\plain", dir);
    CreateDirectoryW(sub, NULL);
    check("not-empty", !PathIsDirectoryEmptyW(dir) && PathIsDirectoryEmptyW(sub));
    swprintf(file, MAX_PATH, L"%ls\\p17-unique.dat", sub);
    put_file(file);
    check("empty-file", !PathIsDirectoryEmptyW(sub) && !PathIsDirectoryEmptyW(file) && !PathIsDirectoryEmptyW(L"D:\\no such"));
    const WCHAR *others[] = {dir, sub, NULL};
    wcscpy(w, L"p17-unique.dat");
    check("find-other", PathFindOnPathW(w, others) && !lstrcmpiW(w, file));
    wcscpy(w, L"kernel32.dll");
    check("find-system", PathFindOnPathW(w, NULL) && StrStrIW(w, L"\\system32\\kernel32.dll"));
    char a[MAX_PATH] = "p17-nowhere.dat";
    check("find-none", !PathFindOnPathA(a, NULL) && same_a(a, "p17-nowhere.dat"));
    check("plain", !PathIsSystemFolderW(sub, 0) && !PathIsSystemFolderW(L"D:\\no such", 0));
    check("given", PathIsSystemFolderW(NULL, FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_SYSTEM)
        && !PathIsSystemFolderW(NULL, FILE_ATTRIBUTE_SYSTEM) && !PathIsSystemFolderA(NULL, FILE_ATTRIBUTE_DIRECTORY));
    WCHAR full[MAX_PATH];
    SetCurrentDirectoryW(sub);
    GetFullPathNameW(L"p17-unique.dat", MAX_PATH, full, NULL);
    check("qualify", PathSearchAndQualifyW(L"..\\plain\\p17-unique.dat", w, MAX_PATH) && same_w(w, full));
    check("qualify-search", PathSearchAndQualifyW(L"kernel32.dll", w, MAX_PATH) && StrStrIW(w, L"\\kernel32.dll"));
    char a2[MAX_PATH];
    check("ansi", PathSearchAndQualifyA("kernel32.dll", a2, MAX_PATH) && StrStrIA(a2, "\\kernel32.dll") && !PathIsDirectoryEmptyA("."));
    SetCurrentDirectoryW(L"C:\\");
    SetFileAttributesW(file, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(file);
    RemoveDirectoryW(sub);
}

static void surroundings(void) {
    WCHAR w[MAX_PATH], path[MAX_PATH];
    char a[MAX_PATH];
    GetWindowsDirectoryW(path, MAX_PATH);
    lstrcatW(path, L"\\fonts");
    check("unexpand", PathUnExpandEnvStringsW(path, w, MAX_PATH) && !lstrcmpiW(w, L"%SystemRoot%\\fonts"));
    GetWindowsDirectoryA(a, MAX_PATH);
    char out[MAX_PATH];
    check("unexpand-a", PathUnExpandEnvStringsA(a, out, MAX_PATH) && !lstrcmpiA(out, "%SystemRoot%"));
    check("unexpand-none", !PathUnExpandEnvStringsA("Q:\\nothing", a, MAX_PATH));
    HKEY key;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\.p17map", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    RegSetValueExW(key, L"Content Type", 0, REG_SZ, (const BYTE *)L"model/p17", 20);
    check("content-no", !PathIsContentTypeW(L"north.p17map", L"model/other") && !PathIsContentTypeW(L"north.p17none", L"model/p17")
        && !PathIsContentTypeA("north", "model/p17"));
    RegCloseKey(key);
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\Classes\\.p17map");
}

static void drawn(void) {
    WCHAR w[MAX_PATH] = L"D:\\maps\\northern\\region\\village.map";
    char a[MAX_PATH] = "D:\\maps\\northern\\region\\village.map";
    HDC dc = CreateCompatibleDC(NULL);
    SIZE size, cut;
    GetTextExtentPoint32W(dc, w, lstrlenW(w), &size);
    check("compact-fits", PathCompactPathW(dc, w, size.cx) && lstrlenW(w) == 35);
    check("compact", PathCompactPathW(dc, w, size.cx - 1) && StrStrW(w, L"...\\village.map") && lstrlenW(w) < 38);
    GetTextExtentPoint32W(dc, w, lstrlenW(w), &cut);
    check("compact-width", cut.cx < size.cx);
    check("compact-a", PathCompactPathA(dc, a, size.cx - 1) && StrStrA(a, "...\\village.map"));
    DeleteDC(dc);
}

int main(void) {
    WCHAR temp[MAX_PATH];
    GetTempPathW(MAX_PATH, temp);
    swprintf(dir, MAX_PATH, L"%lsp17paths", temp);
    CreateDirectoryW(dir, NULL);
    compare();
    relative();
    parts();
    shapes();
    specs();
    files();
    surroundings();
    drawn();
    RemoveDirectoryW(dir);
    printf("failures: %d\n", fails);
    return fails != 0;
}
