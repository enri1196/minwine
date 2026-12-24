// level: kernel32-only
// link: user32 gdi32 shell32
//
// M11 (D1136): what installers call before anything else: shell32's file
// operations and file information, and small user32, gdi32 and kernel32
// functions. Self-checking against documented Windows behaviour (the case
// has `oracle = no`): it prints "FAIL <check>" for each check that does not
// hold and exits with the number of failures. `m11_wow64_shell` is the same
// program built for x86, with the checks only a 32-bit program has.
//
//   copy     a tree into a directory, matches of a wildcard into one it
//            makes, a file to a new name, a list with its own targets, ANSI
//   move     a directory, and one merged into an existing directory
//   rename   one file; nothing onto a name that is there
//   delete   a tree with a read-only file, then nothing
//   info     SHGetFileInfo's display name, type name and attributes
//   text     CharNext and CharPrev; EnumCalendarInfoW; the language
//   brush    CreateBrushIndirect's solid, hatched and null brushes
//
// Not called: ExitWindowsEx, which on Windows would end the session. No path
// is printed.

#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <shellapi.h>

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

static WCHAR base[MAX_PATH];

// `base\name` in one of a few buffers, with a second NUL after it.
static WCHAR *at(const WCHAR *name) {
    static WCHAR bufs[8][MAX_PATH + 1];
    static int next;
    WCHAR *b = bufs[next++ % 8];
    memset(b, 0, sizeof bufs[0]);
    lstrcpyW(b, base);
    lstrcatW(b, name);
    return b;
}

static void put(const WCHAR *name, const char *text) {
    DWORD n;
    HANDLE h = CreateFileW(at(name), GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    WriteFile(h, text, lstrlenA(text), &n, 0);
    CloseHandle(h);
}

static BOOL holds(const WCHAR *name, const char *text) {
    char buf[32];
    DWORD n = 0;
    HANDLE h = CreateFileW(at(name), GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) {
        return FALSE;
    }
    ReadFile(h, buf, sizeof buf - 1, &n, 0);
    CloseHandle(h);
    buf[n] = 0;
    return lstrcmpA(buf, text) == 0;
}

static BOOL there(const WCHAR *name) {
    return GetFileAttributesW(at(name)) != INVALID_FILE_ATTRIBUTES;
}

static BOOL aborted;

static int op(UINT func, const WCHAR *from, const WCHAR *to, FILEOP_FLAGS flags) {
    SHFILEOPSTRUCTW s;
    memset(&s, 0, sizeof s);
    s.wFunc = func;
    s.pFrom = from;
    s.pTo = to;
    s.fFlags = flags | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_NOCONFIRMMKDIR;
    s.fAnyOperationsAborted = 7;
    int r = SHFileOperationW(&s);
    aborted = s.fAnyOperationsAborted;
    return r;
}

static void files(void) {
    CreateDirectoryW(at(L"src"), 0);
    CreateDirectoryW(at(L"src\\sub"), 0);
    CreateDirectoryW(at(L"dst"), 0);
    put(L"src\\a.txt", "a");
    put(L"src\\b.dat", "b");
    put(L"src\\sub\\c.txt", "c");
    check("copy.tree", op(FO_COPY, at(L"src"), at(L"dst"), 0) == 0 && !aborted && holds(L"dst\\src\\a.txt", "a") &&
                           holds(L"dst\\src\\sub\\c.txt", "c") && there(L"src\\sub\\c.txt"));
    check("copy.wildcard", op(FO_COPY, at(L"src\\*.txt"), at(L"made"), 0) == 0 && holds(L"made\\a.txt", "a") &&
                               !there(L"made\\b.dat"));
    check("copy.name", op(FO_COPY, at(L"src\\a.txt"), at(L"copy.txt"), 0) == 0 && holds(L"copy.txt", "a"));
    put(L"copy.txt", "old");
    check("copy.replace", op(FO_COPY, at(L"src\\a.txt"), at(L"copy.txt"), 0) == 0 && holds(L"copy.txt", "a"));
    WCHAR from[2 * MAX_PATH], to[2 * MAX_PATH];
    memset(from, 0, sizeof from);
    memset(to, 0, sizeof to);
    lstrcpyW(from, at(L"src\\a.txt"));
    lstrcpyW(from + lstrlenW(from) + 1, at(L"src\\b.dat"));
    lstrcpyW(to, at(L"one"));
    lstrcpyW(to + lstrlenW(to) + 1, at(L"two"));
    check("copy.each", op(FO_COPY, from, to, FOF_MULTIDESTFILES) == 0 && holds(L"one", "a") && holds(L"two", "b"));
    check("copy.missing", op(FO_COPY, at(L"none"), at(L"dst"), 0) != 0);
    check("copy.into_itself", op(FO_COPY, at(L"src"), at(L"src\\sub"), 0) != 0);

    char narrow[MAX_PATH + 1], target[MAX_PATH + 1];
    memset(narrow, 0, sizeof narrow);
    memset(target, 0, sizeof target);
    WideCharToMultiByte(CP_ACP, 0, at(L"src\\b.dat"), -1, narrow, MAX_PATH, 0, 0);
    WideCharToMultiByte(CP_ACP, 0, at(L"ansi"), -1, target, MAX_PATH, 0, 0);
    SHFILEOPSTRUCTA s;
    memset(&s, 0, sizeof s);
    s.wFunc = FO_COPY;
    s.pFrom = narrow;
    s.pTo = target;
    s.fFlags = FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI;
    check("copy.ansi", SHFileOperationA(&s) == 0 && holds(L"ansi", "b"));

    check("move.directory", op(FO_MOVE, at(L"dst\\src"), at(L"moved"), 0) == 0 && holds(L"moved\\sub\\c.txt", "c") &&
                                !there(L"dst\\src"));
    CreateDirectoryW(at(L"dst\\moved"), 0);
    put(L"dst\\moved\\a.txt", "old");
    put(L"dst\\moved\\keep", "k");
    check("move.merge", op(FO_MOVE, at(L"moved"), at(L"dst"), 0) == 0 && holds(L"dst\\moved\\a.txt", "a") &&
                            holds(L"dst\\moved\\keep", "k") && holds(L"dst\\moved\\sub\\c.txt", "c") && !there(L"moved"));

    check("rename", op(FO_RENAME, at(L"one"), at(L"three"), 0) == 0 && holds(L"three", "a") && !there(L"one"));

    SetFileAttributesW(at(L"dst\\moved\\sub\\c.txt"), FILE_ATTRIBUTE_READONLY);
    check("delete.tree", op(FO_DELETE, at(L"dst"), 0, 0) == 0 && !there(L"dst"));
    check("delete.missing", op(FO_DELETE, at(L"dst"), 0, 0) != 0);
}

static void info(void) {
    SHFILEINFOW i;
    memset(&i, 0xCC, sizeof i);
    UINT all = SHGFI_DISPLAYNAME | SHGFI_TYPENAME | SHGFI_ATTRIBUTES;
    check("info.file", SHGetFileInfoW(at(L"copy.txt"), 0, &i, sizeof i, all) != 0 &&
                           lstrcmpW(i.szTypeName, L"Text Document") == 0 && (i.dwAttributes & 0x40000000) != 0 &&
                           (i.dwAttributes & 0x20000000) == 0 && i.szDisplayName[0] == L'c');
    check("info.folder", SHGetFileInfoW(at(L"src"), 0, &i, sizeof i, all) != 0 &&
                             lstrcmpW(i.szTypeName, L"File folder") == 0 && (i.dwAttributes & 0x20000000) != 0 &&
                             lstrcmpW(i.szDisplayName, L"src") == 0);
    check("info.given", SHGetFileInfoW(L"x.m11q", FILE_ATTRIBUTE_NORMAL, &i, sizeof i,
                                       SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES) != 0 &&
                            lstrcmpW(i.szTypeName, L"M11Q File") == 0);
    check("info.missing", SHGetFileInfoW(at(L"none"), 0, &i, sizeof i, SHGFI_TYPENAME) == 0);
    SHFILEINFOA a;
    memset(&a, 0xCC, sizeof a);
    check("info.ansi", SHGetFileInfoA("x.m11q", FILE_ATTRIBUTE_DIRECTORY, &a, sizeof a,
                                      SHGFI_TYPENAME | SHGFI_DISPLAYNAME | SHGFI_USEFILEATTRIBUTES) != 0 &&
                           lstrcmpA(a.szTypeName, "File folder") == 0 && lstrcmpA(a.szDisplayName, "x.m11q") == 0);
}

static int calendars;
static BOOL gregorian;

static BOOL CALLBACK calendar(LPWSTR text) {
    calendars++;
    gregorian = lstrcmpW(text, L"Gregorian Calendar") == 0;
    return TRUE;
}

static void text(void) {
    const WCHAR *w = L"ab";
    const char *a = "ab";
    check("text.next", CharNextW(w) == w + 1 && CharNextW(w + 2) == w + 2 && CharNextA(a) == a + 1 &&
                           CharNextA(a + 2) == a + 2);
    check("text.prev", CharPrevW(w, w + 2) == w + 1 && CharPrevW(w, w) == w && CharPrevA(a, a + 1) == a &&
                           CharPrevA(a, a) == a);
    LCID english = MAKELCID(MAKELANGID(LANG_ENGLISH, SUBLANG_ENGLISH_US), SORT_DEFAULT);
    check("text.calendar", EnumCalendarInfoW(calendar, english, CAL_GREGORIAN, CAL_SCALNAME) && calendars == 1 &&
                               gregorian);
    check("text.language", GetUserDefaultLangID() == LANGIDFROMLCID(GetUserDefaultLCID()) &&
                               GetSystemDefaultLangID() != 0);
}

static void brushes(void) {
    LOGBRUSH b = {BS_SOLID, RGB(1, 2, 3), 0}, got;
    HBRUSH h = CreateBrushIndirect(&b);
    memset(&got, 0xEE, sizeof got);
    check("brush.solid", h && GetObjectW(h, sizeof got, &got) == sizeof got && got.lbStyle == BS_SOLID &&
                             got.lbColor == RGB(1, 2, 3));
    DeleteObject(h);
    b.lbStyle = BS_HATCHED;
    b.lbHatch = HS_CROSS;
    h = CreateBrushIndirect(&b);
    check("brush.hatched", h && GetObjectW(h, sizeof got, &got) == sizeof got && got.lbStyle == BS_HATCHED &&
                               got.lbHatch == HS_CROSS);
    DeleteObject(h);
    b.lbStyle = BS_NULL;
    h = CreateBrushIndirect(&b);
    check("brush.null", h && GetObjectW(h, sizeof got, &got) == sizeof got && got.lbStyle == BS_NULL);
}

#ifndef ONLY32
static void only32(void) {}
#else
static void only32(void);
#endif

void entry(void) {
    WCHAR temp[MAX_PATH];
    GetTempPathW(MAX_PATH, temp);
    GetTempFileNameW(temp, L"m11", 0, base);
    DeleteFileW(base);
    CreateDirectoryW(base, 0);
    lstrcatW(base, L"\\");
    files();
    info();
    text();
    brushes();
    only32();
    base[lstrlenW(base) - 1] = 0;
    check("clean", op(FO_DELETE, at(L""), 0, 0) == 0 && GetFileAttributesW(base) == INVALID_FILE_ATTRIBUTES);
    ExitProcess(failures);
}
