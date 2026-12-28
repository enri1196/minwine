// level: crt
// link: shlwapi user32 gdi32 advapi32
//
// M11, D1324: shlwapi's path functions where Learn and Wine differ, and what
// minwine infers where Learn is silent. The "observe" lines, and every check
// whose name begins "inferred", are for a native run to confirm.
// Native run 52106714478 (x64 and x86) passed the checks below, the "inferred"
// ones too, or they were corrected to its answer (D1418). What it refuted
// without showing Windows' answer is an "observe" line with a comment.
#define _WIN32_IE 0x0700
#include "m11_b_p17.h"

static INT_PTR CALLBACK dialog(HWND d, UINT m, WPARAM w, LPARAM l) {
    (void)d, (void)m, (void)w, (void)l;
    return FALSE;
}

static void control(void) {
    struct {
        DLGTEMPLATE t;
        WORD none[4];
    } t = {{WS_POPUP, 0, 0, 0, 0, 200, 100}, {0}};
    HWND d = CreateDialogIndirectParamW(GetModuleHandleW(NULL), &t.t, NULL, dialog, 0);
    HWND c = CreateWindowExW(0, L"STATIC", L"", WS_CHILD, 0, 0, 120, 20, d, (HMENU)(INT_PTR)40, NULL, NULL);
    check("dialog", d && c);
    WCHAR w[MAX_PATH];
    PathSetDlgItemPathW(d, 40, L"D:\\a.b");
    GetWindowTextW(c, w, MAX_PATH);
    check("item-fits", same_w(w, L"D:\\a.b"));
    PathSetDlgItemPathA(d, 40, "D:\\maps\\northern\\region\\of\\the\\old\\village.map");
    GetWindowTextW(c, w, MAX_PATH);
    // Not so on Windows (run 52106714478), which does not show the text.
    observe_text("item-cut", w);
    DestroyWindow(d);
}

/// "One or more digits in between", but Windows removes empty brackets too (run
/// 52106714478).
static void undecorated(void) {
    WCHAR w[MAX_PATH] = L"D:\\maps\\field[].map";
    PathUndecorateW(w);
    check("undecorate-empty", same_w(w, L"D:\\maps\\field.map"));
    char a[MAX_PATH] = "field[]";
    PathUndecorateA(a);
    check("undecorate-empty-a", same_a(a, "field"));
}

int main(void) {
    undecorated();
    // Learn: a pointer to the suffix that matches. It is the suffix's place in the path (runs
    // C41 and C43, docs/m11-evidence/typed).
    const WCHAR *file = L"north.map", *ends[] = {L"-old.map", L".MAP", L".map"};
    check("suffix", AT(PathFindSuffixArrayW(file, ends, 3), file) == 5);
    WCHAR w[MAX_PATH];
    char a[MAX_PATH];
    wcscpy(w, L"D:\\MAPS\\NORTH");
    check("pretty", PathMakePrettyW(w) && same_w(w, L"D:\\maps\\north"));
    check("inferred rel-self", PathRelativePathToW(w, L"D:\\maps", FILE_ATTRIBUTE_DIRECTORY, L"D:\\maps", FILE_ATTRIBUTE_DIRECTORY)
        && same_w(w, L"."));
    check("prefix-slash", !PathIsPrefixW(L"D:\\maps\\", L"D:\\maps\\north"));
    check("root-share", PathIsSameRootW(L"\\\\box\\share", L"\\\\box\\share"));
    check("inferred lfn-space", PathIsLFNFileSpecW(L"a b.c") && PathIsLFNFileSpecA("a.b.c"));
    strcpy(a, "icons.dll,first");
    check("inferred icon-text", PathParseIconLocationA(a) == 0 && same_a(a, "icons.dll,first"));
    strcpy(a, "icons.dll, -7");
    // Not -7 on Windows (run 52106714478).
    observe("icon-space", PathParseIconLocationA(a));
    // A path that has just the room is shortened.
    check("ex-room", PathCompactPathExA(a, "D:\\a.map", 9, 0) && same_a(a, "...\\a..."));
    check("ex-more-room", PathCompactPathExA(a, "D:\\a.map", 10, 0) && same_a(a, "D:\\a.map"));
    GetModuleFileNameW(NULL, w, MAX_PATH);
    check("inferred make-file", !PathMakeSystemFolderW(w) && !PathUnmakeSystemFolderW(w));
    // A folder keeps its read-only bit on Windows; minwine's file layer has
    // no place for it, and the call says so.
    GetTempPathW(MAX_PATH, w);
    lstrcatW(w, L"p17system");
    CreateDirectoryW(w, NULL);
    SetLastError(0);
    BOOL made = PathMakeSystemFolderW(w);
    check("make-honest", made ? PathIsSystemFolderW(w, 0) : GetLastError() == ERROR_NOT_SUPPORTED);
    check("unmake", PathUnmakeSystemFolderW(w) && !PathIsSystemFolderW(w, 0));
    observe("make", made);
    strcpy(a, "Q:\\no such");
    check("make-none", !PathMakeSystemFolderA(a) && !PathUnmakeSystemFolderA(a));
    RemoveDirectoryW(w);
    HKEY key;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Classes\\.p17zone", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    RegSetValueExW(key, L"Content Type", 0, REG_SZ, (const BYTE *)L"zone/p17", 18);
    check("content", PathIsContentTypeW(L"D:\\north.p17zone", L"zone/p17") && !PathIsContentTypeW(L"a.p17zone", L"zone"));
    check("inferred content-case", PathIsContentTypeA("x.p17zone", "Zone/P17"));
    RegCloseKey(key);
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\Classes\\.p17zone");
    // One of the two is another on Windows (run 52106714478).
    observe("match-flag", PathMatchSpecExW(L"a", L"a", 0x40));
    observe("match-null", PathMatchSpecExA(NULL, "a", 0));
    check("match-spaces", PathMatchSpecExW(L"a.map", L" *.map", PMSF_NORMAL) == S_OK
        && PathMatchSpecExW(L"a.map", L" *.map", PMSF_DONT_STRIP_SPACES) == S_FALSE);
    check("inferred null", !PathIsPrefixW(NULL, L"a") && !PathIsFileSpecA(NULL) && !PathMakePrettyW(NULL)
        && !PathFindNextComponentW(NULL) && !PathGetArgsA(NULL));
    wcscpy(w, L"D:\\maps\\north\\village.map");
    HDC dc = CreateCompatibleDC(NULL);
    // Without room for the shortest text: more dots than ever, and TRUE (run C43).
    check("compact-narrow", PathCompactPathW(dc, w, 1) && same_w(w, L"...\\village.map..."));
    wcscpy(w, L"village.map");
    check("compact-name", PathCompactPathW(dc, w, 1) && same_w(w, L"village.map..."));
    DeleteDC(dc);
    PathCompactPathExW(w, L"D:\\maps\\northern\\village.map", 12, 0);
    observe_text("compact 12", w);
    PathCompactPathExW(w, L"D:\\maps\\northern\\village.map", 4, 0);
    observe_text("compact 4", w);
    WCHAR name[64], path[128];
    DWORD n = 64;
    GetComputerNameW(name, &n);
    swprintf(path, 128, L"\\\\%ls\\share\\a.map", name);
    check("inferred unexpand-server", PathUnExpandEnvStringsW(path, w, MAX_PATH)
        && !lstrcmpiW(w, L"\\\\%COMPUTERNAME%\\share\\a.map"));
    GetEnvironmentVariableW(L"SystemRoot", path, 128);
    check("inferred qualify-small", !PathSearchAndQualifyA("kernel32.dll", a, 12));
    check("unexpand-small", !PathUnExpandEnvStringsW(path, w, 12) && PathUnExpandEnvStringsW(path, w, 13));
    lstrcatW(path, L"elsewhere");
    WCHAR drive[MAX_PATH];
    // Another text on Windows (run 52106714478): perhaps the variable of the
    // folder whose name is only the start of this one's.
    PathUnExpandEnvStringsW(path, drive, MAX_PATH);
    observe_text("unexpand-whole", drive);
    char bad[4] = "abc";
    // Emptied (run 52106714478), which Wine does not do.
    check("build-bad", PathBuildRootA(bad, 26) == bad && !bad[0]);
    check("type-plus", PathGetCharTypeA('+') == (GCT_LFNCHAR | GCT_SHORTCHAR));
    observe("type slash", PathGetCharTypeW(L'/'));
    observe("type e-acute", PathGetCharTypeW(0xE9));
    observe("type colon", PathGetCharTypeW(L':'));
    observe("type plus", PathGetCharTypeW(L'+'));
    observe("type space", PathGetCharTypeW(L' '));
    control();
    printf("failures: %d\n", fails);
    return fails != 0;
}
