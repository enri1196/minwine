// level: crt
// link: shlwapi pathcch
// cflags: -fms-extensions
//
// M11, D1450: kernelbase's functions for paths, addresses and patterns. Both widths (the
// 32-bit program, m11_wow64_kernelbase_shell.c, includes this file).
//
// Asked of Windows too:
//   S-match     PathMatchSpecEx of every short pattern, under each of its flags
//   S-chars     what every character is to PathGetCharType and IsCharSpace
//   S-case      which letters of two cases are one, function by function
//   S-unexpand  the variables that PathUnExpandEnvStrings puts into a path
//   S-qualify   what PathSearchAndQualify looks for
//   S-query     QISearch, with what is not there
//   S-parse     ParseURL, HashData, PathCreateFromUrlAlloc, and the size of a copy
//   S-edge      texts that end where the memory does
//   T-answers   answers of runs B38, B39 and B45, most of which the DLL before did not give
// Ours, each a defect of the DLL before:
//   T-dup       StrDup's copy of a text that changes has an end
//   T-copy      what is made of a text that changes was in it
//   T-trim      StrTrim and PathParseIconLocation write nothing before a text that grows
//   T-strip     PathCchStripPrefix of a text that gets shorter
//   T-utf8      the A forms of a UTF-8 process do not write past their copies
//   L-shell     what calls with a bad pointer leave behind
#include "edges.h"

#include <shlwapi.h>
#include <pathcch.h>

// A bit for each name, the first name the lowest: which of them match.
static const WCHAR *const names[] = {L"", L"a", L"ab", L"a.", L"a.b", L".", L".a", L"..", L" a", L"a ", L";", L"a;b", L"aa.a", L"a.a.a", L"A", L"\xE9"};
static void s_match(void) {
    static const WCHAR signs[] = L"a.*? ;";
    static const DWORD flags[] = {PMSF_NORMAL, PMSF_MULTIPLE, PMSF_DONT_STRIP_SPACES, PMSF_MULTIPLE | PMSF_DONT_STRIP_SPACES};
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    for (int f = 0; f < 4; f++) {
        for (int length = 0, all = 1; length < 5; length++, all *= 6) {
            printf("flags %lX, length %d:", flags[f], length);
            for (int i = 0; i < all; i++) {
                WCHAR spec[8] = {0};
                char narrow[8] = {0};
                for (int k = 0, rest = i; k < length; k++, rest /= 6) spec[k] = signs[rest % 6], narrow[k] = (char)spec[k];
                unsigned wide = 0, bytes = 0;
                for (int n = 0; n < 16; n++) {
                    const char name[8] = {(char)names[n][0], names[n][0] ? (char)names[n][1] : 0, names[n][0] && names[n][1] ? (char)names[n][2] : 0,
                                          lstrlenW(names[n]) > 3 ? (char)names[n][3] : 0, lstrlenW(names[n]) > 4 ? (char)names[n][4] : 0};
                    wide |= (unsigned)(PathMatchSpecExW(names[n], spec, flags[f]) == S_OK) << n;
                    bytes |= (unsigned)(PathMatchSpecExA(name, narrow, flags[f]) == S_OK) << n;
                }
                printf(" %x", wide);
                if (bytes != wide) printf("/%x", bytes);
            }
            printf("\n");
        }
    }
    static const WCHAR *const odd[][2] = {{L"\xE9", L"\xC9"}, {L"\x436", L"\x416"}, {L"\x3C3", L"\x3C2"}, {L"\xDF", L"ss"}, {L"i", L"\x130"}, {L"\xFF21", L"\xFF41"}, {L"a", L"\xFF41"}, {L"abc", L"A*C"}};
    for (int i = 0; i < 8; i++)
        for (int f = 0; f < 6; f++) {
            static const DWORD more[] = {0, 1, 0x10000, 2, 0x10002, 0x80000000};
            SetLastError(777);
            printf("odd %d, flags %lX: %lX", i, more[f], PathMatchSpecExW(odd[i][0], odd[i][1], more[f]));
            printf(", %lu\n", GetLastError());
        }
    DWORD code[3] = {0};
    volatile HRESULT said[3] = {7, 7, 7};
    FAULT_CODE(code[0], said[0] = PathMatchSpecExW(NULL, L"*", 0));
    FAULT_CODE(code[1], said[1] = PathMatchSpecExW(L"a", NULL, 0));
    FAULT_CODE(code[2], said[2] = PathMatchSpecExA(NULL, NULL, 1));
    for (int i = 0; i < 3; i++) printf("NULL %d: %lX, exception %lX\n", i, said[i], code[i]);
}

// ---------------------------------------------------------------- asked of Windows
//
// Runs of characters with the same answer.
static void runs(const char *what, DWORD (*f)(unsigned), unsigned all) {
    printf("%s:", what);
    for (unsigned c = 0, from = 0; c < all; c++)
        if (c + 1 == all || f(c + 1) != f(c)) {
            printf(" %x-%x=%lx", from, c, f(c));
            from = c + 1;
        }
    printf("\n");
}
static DWORD type_w(unsigned c) { return PathGetCharTypeW((WCHAR)c); }
static DWORD type_a(unsigned c) { return PathGetCharTypeA((BYTE)c); }
static BOOL(WINAPI *space_w)(WCHAR);
static BOOL(WINAPI *space_a)(char);
static DWORD is_space_w(unsigned c) { return !!space_w((WCHAR)c); }
static DWORD is_space_a(unsigned c) { return !!space_a((char)c); }
static void s_chars(void) {
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    space_w = (void *)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "IsCharSpaceW");
    space_a = (void *)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "IsCharSpaceA");
    runs("PathGetCharTypeW", type_w, 0x10000);
    runs("PathGetCharTypeA", type_a, 0x100);
    if (space_w) runs("IsCharSpaceW", is_space_w, 0x10000);
    if (space_a) runs("IsCharSpaceA", is_space_a, 0x100);
}

// Which letters of two cases are one to a search, to a comparison of paths and to a name:
// every unit against its capital, its small letter, and the five that C44 found.
static BOOL same(int which, WCHAR a, WCHAR b) {
    const WCHAR t[] = {a, 0}, s[] = {b, 0}, p[] = {a, '\\', 'x', 0}, q[] = {b, '\\', 'x', 0};
    WCHAR out[MAX_PATH];
    switch (which) {
    case 0: return StrChrIW(t, b) != NULL;
    case 1: return StrStrIW(t, s) != NULL;
    case 2: return StrRChrIW(t, NULL, b) != NULL;
    case 3: return StrRStrIW(t, NULL, s) != NULL;
    case 4: return StrCSpnIW(t, s) == 0;
    case 5: return PathCommonPrefixW(p, q, out) != 0;
    case 6: return StrCmpICW(t, s) == 0;
    case 7: return StrCmpNIW(t, s, 1) == 0;
    case 8: return PathMatchSpecExW(t, s, 0) == S_OK;
    }
    return FALSE;
}
static BOOL same_a(int which, char a, char b) {
    const char t[] = {a, 0}, s[] = {b, 0}, p[] = {a, '\\', 'x', 0}, q[] = {b, '\\', 'x', 0};
    char out[MAX_PATH];
    switch (which) {
    case 0: return StrChrIA(t, (BYTE)b) != NULL;
    case 1: return StrStrIA(t, s) != NULL;
    case 2: return StrRChrIA(t, NULL, (BYTE)b) != NULL;
    case 3: return StrRStrIA(t, NULL, s) != NULL;
    case 4: return StrCSpnIA(t, s) == 0;
    case 5: return PathCommonPrefixA(p, q, out) != 0;
    case 6: return StrCmpICA(t, s) == 0;
    case 7: return StrCmpNIA(t, s, 1) == 0;
    case 8: return PathMatchSpecExA(t, s, 0) == S_OK;
    }
    return FALSE;
}
static const char *const searches[] = {"StrChrI", "StrStrI", "StrRChrI", "StrRStrI", "StrCSpnI", "PathCommonPrefix", "StrCmpIC", "StrCmpNI", "PathMatchSpecEx"};
static WCHAR cased(WCHAR c, DWORD how) {
    WCHAR to = c;
    LCMapStringW(0x7F, how, &c, 1, &to, 1);
    return to;
}
static void s_case(void) {
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    for (int f = 0; f < 9; f++) {
        // Small and capital letters of Windows' own table that are not one, and the count.
        int pairs = 0;
        printf("%sW, not one:", searches[f]);
        for (unsigned c = 1; c < 0x10000; c++) {
            const WCHAR up = cased((WCHAR)c, LCMAP_UPPERCASE), low = cased((WCHAR)c, LCMAP_LOWERCASE);
            if (up != c) pairs++, same(f, (WCHAR)c, up) || printf(" %x/%x", c, up);
            if (low != c && low != up) pairs++, same(f, (WCHAR)c, low) || printf(" %x/%x", c, low);
        }
        printf(" of %d\n%sW, one:", pairs, searches[f]);
        static const WCHAR odd[][2] = {{0x3C2, 0x3A3}, {0x3C2, 0x3C3}, {0xB5, 0x39C}, {0xB5, 0x3BC}, {0x131, 'I'}, {0x131, 'i'}, {0x130, 'i'}, {0x17F, 'S'}, {0x17F, 's'}, {0x1C5, 0x1C4},
                                       {0x1C5, 0x1C6}, {0x212A, 'k'}, {0x212B, 0xE5}, {0x2126, 0x3C9}, {0xDF, 0x1E9E}, {0x1E9E, 0xDF}, {0xFF, 0x178}, {0x149, 0x2BC}, {0xAD, 0x200D}, {1, 2},
                                       {0xFF21, 'a'}, {0xE9, 'e'}, {0x3B0, 0x3B1}, {0x345, 0x399}, {0x13A0, 0xAB70}, {0x10D0, 0x1C90}, {0x1F80, 0x1F88}, {0x2170, 0x2160}, {0x24D0, 0x24B6}};
        for (int i = 0; i < (int)(sizeof odd / sizeof *odd); i++)
            if (same(f, odd[i][0], odd[i][1])) printf(" %x/%x", odd[i][0], odd[i][1]);
        printf("\n%sA:", searches[f]);
        for (int a = 1; a < 256; a++)
            for (int b = 1; b < 256; b++)
                if (a != b && (a > 127 || b > 127) && a != '\\' && b != '\\' && b != '*' && b != '?' && b != ';' && b != ' ' && same_a(f, (char)a, (char)b)) printf(" %x/%x", a, b);
        printf("\n");
        fflush(stdout);
    }
}

// The variables that a path is written with again. Their values are the program's own.
static void unexpand(const WCHAR *path, DWORD room) {
    WCHAR out[1000];
    char a[600], o[600];
    memset(out, 0, sizeof out), memset(o, 0, sizeof o);
    wcscpy(out, L"before"), strcpy(o, "before");
    WideCharToMultiByte(CP_ACP, 0, path, -1, a, 600, NULL, NULL);
    SetLastError(777);
    const BOOL w = PathUnExpandEnvStringsW(path, out, room);
    const DWORD e = GetLastError();
    const BOOL n = PathUnExpandEnvStringsA(a, o, room);
    printf("%ls, %lu: %d e%lu \"%ls\", %d \"%s\"\n", path, room, w, e, out, n, o);
}
static void s_unexpand(void) {
    static const WCHAR *const names[] = {L"ALLUSERSPROFILE", L"APPDATA", L"ProgramFiles", L"SystemRoot", L"SystemDrive", L"USERPROFILE", L"COMPUTERNAME", L"windir", L"ProgramData", L"LOCALAPPDATA",
                                         L"TEMP", L"TMP", L"PUBLIC", L"HOMEDRIVE", L"HOMEPATH", L"ProgramFiles(x86)", L"CommonProgramFiles", L"ProgramW6432", L"USERNAME", L"Path"};
    WCHAR value[80], path[200];
    for (int i = 0; i < 20; i++) wsprintfW(value, L"Q:\\v%d", i), SetEnvironmentVariableW(names[i], value);
    for (int i = 0; i < 20; i++) {
        wsprintfW(path, L"Q:\\v%d\\a", i);
        printf("%ls: ", names[i]), unexpand(path, 260);
    }
    // One value in another, one twice, the borders of names, rooms.
    SetEnvironmentVariableW(L"SystemRoot", L"Q:\\v");
    SetEnvironmentVariableW(L"USERPROFILE", L"Q:\\v\\user");
    SetEnvironmentVariableW(L"APPDATA", L"Q:\\v\\user");
    SetEnvironmentVariableW(L"SystemDrive", L"Q:");
    SetEnvironmentVariableW(L"ALLUSERSPROFILE", L"R:\\all\\");
    SetEnvironmentVariableW(L"ProgramFiles", L"");
    static const WCHAR *const paths[] = {L"Q:\\v\\user\\x", L"q:\\V\\USER\\x", L"Q:\\v\\username", L"Q:\\vx", L"Q:\\v", L"Q:\\v\\", L"Q:", L"Q:\\", L"Q:x", L"R:\\all\\x", L"R:\\all", L"R:\\allx", L"\\\\v6\\share\\x", L"\\\\V6", L"\\\\v66\\x",
                                         L"\\\\nobody\\x", L"x\\Q:\\v\\y", L"", L"S:\\none", L"Q:/v/x", L"\"Q:\\v\\x\"", L" Q:\\v\\x", L"\\\\?\\Q:\\v\\x"};
    SetEnvironmentVariableW(L"COMPUTERNAME", L"v6");
    for (int i = 0; i < (int)(sizeof paths / sizeof *paths); i++) unexpand(paths[i], 260);
    static const DWORD rooms[] = {0, 1, 5, 14, 15, 16, 17};
    for (int i = 0; i < 7; i++) unexpand(L"Q:\\v\\user\\x", rooms[i]);
    WCHAR long_path[400] = L"Q:\\v\\user\\";
    for (int i = 10; i < 300; i++) long_path[i] = 'x', long_path[i + 1] = 0;
    printf("long: "), unexpand(long_path, 500);
    long_path[255] = 0;
    printf("shorter: "), unexpand(long_path, 500);
    printf("and little room: "), unexpand(long_path, 200);
    SAY("a room that is NULL", PathUnExpandEnvStringsW(L"Q:\\v\\x", NULL, 100));
    SAY("a path that is NULL", PathUnExpandEnvStringsW(NULL, long_path, 100));
}

static void qualified(const WCHAR *path, DWORD room) {
    WCHAR out[1000], full[1000];
    wcscpy(out, L"before");
    SetLastError(777);
    const BOOL r = PathSearchAndQualifyW(path, out, room);
    const DWORD e = GetLastError();
    char a[300], o[1000];
    WideCharToMultiByte(CP_ACP, 0, path, -1, a, 300, NULL, NULL);
    strcpy(o, "before");
    const BOOL n = PathSearchAndQualifyA(a, o, room);
    WCHAR wide[1000];
    MultiByteToWideChar(CP_ACP, 0, o, -1, wide, 1000);
    GetFullPathNameW(path, 1000, full, NULL);
    WCHAR system[300], windows[300];
    GetSystemDirectoryW(system, 300), GetWindowsDirectoryW(windows, 300);
    const size_t s = wcslen(system), w = wcslen(windows);
    const WCHAR *what = !wcscmp(out, L"before") ? L"nothing" : !out[0] ? L"an empty text" : !wcscmp(out, full) ? L"its full path" : !_wcsnicmp(out, system, s) ? L"in the system's folder" : !_wcsnicmp(out, windows, w) ? L"in Windows' folder"
                        : !_wcsicmp(out, full) ? L"its full path, in other case" : !wcscmp(out, path) ? L"itself" : L"another";
    printf("\"%ls\", %lu: %d e%lu %ls, %d %s\n", path, room, r, e, what, n, wcscmp(out, wide) ? "differs" : "the same");
}
static void s_qualify(void) {
    spill(L"here.txt", "x", 1);
    static const WCHAR *const paths[] = {L"cmd.exe", L"cmd", L"CMD.EXE", L"here.txt", L"none.xyz", L"a\\b", L".\\cmd.exe", L"C:cmd.exe", L"C:\\Windows\\cmd.exe", L"\\x", L"\\\\s\\t\\x", L"", L" cmd.exe", L"cmd.exe ", L"a/b", L"..", L".",
                                         L"explorer.exe", L"kernel32.dll", L"system32", L"C:\\a\\..\\b.", L"nul", L"con", L"\\\\?\\C:\\a\\..\\b", L"%SystemRoot%\\x", L"\"cmd.exe\""};
    for (int i = 0; i < (int)(sizeof paths / sizeof *paths); i++) qualified(paths[i], 500);
    static const DWORD rooms[] = {0, 1, 4, 5, 6, 7};
    for (int i = 0; i < 6; i++) qualified(L"C:\\b\\c", rooms[i]);
    for (int i = 0; i < 6; i++) qualified(L"cmd.exe", 5 * rooms[i]);
    WCHAR out[300];
    SAY("a path that is NULL", PathSearchAndQualifyW(NULL, out, 300));
    SAY("a room that is NULL", PathSearchAndQualifyW(L"C:\\b", NULL, 300));
}

// QISearch.
typedef struct { const IID *iid; int offset; } entry;
static LONG counted;
static ULONG WINAPI add(void *p) { return (ULONG)++counted; }
static void *table[3] = {NULL, add, NULL};
static struct { void **one, **two, **three; } object = {table, table, table};
static const IID one = {1}, two = {2}, unknown = {0, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}}, three = {3}, nobody = {4};
static void s_query(void) {
    HRESULT(WINAPI * query)(void *, const entry *, const IID *, void **) = (void *)GetProcAddress(LoadLibraryW(L"shlwapi.dll"), "QISearch");
    const entry entries[] = {{&one, 0}, {&two, sizeof(void *)}, {&three, 2 * sizeof(void *)}, {0}}, none[] = {{0}}, zero[] = {{NULL, 0}, {&one, 0}, {0}};
    void *got;
#define QUERY(what, that, list, id)                                                                    \
    do {                                                                                               \
        DWORD code = 0;                                                                                \
        volatile HRESULT r = 0;                                                                        \
        got = (void *)7, counted = 0;                                                                  \
        FAULT_CODE(code, r = query(that, list, id, &got));                                             \
        printf("%s: %lx, exception %lx, %s%d, counted %ld\n", what, r, code,                           \
               !got ? "NULL " : got == (void *)7 ? "untouched " : "place ", got && got != (void *)7 ? (int)((BYTE *)got - (BYTE *)&object) / (int)sizeof(void *) : -1, counted); \
    } while (0)
    QUERY("the first", &object, entries, &one);
    QUERY("the second", &object, entries, &two);
    QUERY("the third", &object, entries, &three);
    QUERY("IUnknown", &object, entries, &unknown);
    QUERY("no such", &object, entries, &nobody);
    QUERY("an empty table, IUnknown", &object, none, &unknown);
    QUERY("an empty table", &object, none, &one);
    QUERY("a table that begins with none", &object, zero, &one);
    QUERY("no object", NULL, entries, &one);
    QUERY("no object, no such", NULL, entries, &nobody);
    QUERY("no table", &object, NULL, &one);
    QUERY("no id", &object, entries, NULL);
    object.one = (void **)nowhere;
    QUERY("a bad object", &object, entries, &one);
    object.one = table;
    table[1] = nowhere;
    QUERY("a bad AddRef", &object, entries, &one);
    table[1] = add;
    SAY_NUMBER("no place", query(&object, entries, &one, NULL));
    SAY_NUMBER("a bad place", query(&object, entries, &one, (void **)nowhere));
    SAY_NUMBER("no place, no object", query(NULL, entries, &one, NULL));
}

static void parse(const WCHAR *url, DWORD size) {
    PARSEDURLW p;
    PARSEDURLA q;
    char a[600];
    memset(&p, 0x55, sizeof p), memset(&q, 0x55, sizeof q);
    p.cbSize = size, q.cbSize = size;
    if (url) WideCharToMultiByte(CP_ACP, 0, url, -1, a, 600, NULL, NULL);
    DWORD code = 0;
    volatile HRESULT r = 0, s = 0;
    FAULT_CODE(code, r = ParseURLW(url, &p));
    FAULT_CODE(code, s = ParseURLA(url ? a : NULL, &q));
    printf("ParseURL \"%ls\", %lu: %lx, exception %lx", url ? url : L"(NULL)", size, r, code);
    if (r == S_OK) printf(", protocol %d+%u, suffix %d+%u, scheme %d", (int)(p.pszProtocol - url), p.cchProtocol, (int)(p.pszSuffix - url), p.cchSuffix, (int)p.nScheme);
    else printf(", %s", *(BYTE *)&p.nScheme == 0x55 ? "untouched" : "changed");
    if (s != r || (r == S_OK && (p.cchProtocol != q.cchProtocol || p.cchSuffix != q.cchSuffix || p.nScheme != q.nScheme || (int)(p.pszSuffix - url) != (int)(q.pszSuffix - a)))) printf(", A differs: %lx", s);
    printf("\n");
}
static void s_parse(void) {
    static const WCHAR *const urls[] = {L"http://a/b", L"HTTP:a", L"file:///C:/a", L"file://C:/a", L"file:C:/a", L"file://s/t", L"file:////s/t", L"file:/a", L"mailto:a@b", L"C:\\a", L"a", L"", L":a", L"1a:b", L"a+b.c-d:e", L" http://a", L"ab:", L"news:a", L"nntp:a",
                                       L"gopher:a", L"telnet:a", L"wais:a", L"mk:a", L"https:a", L"shell:a", L"snews:a", L"local:a", L"javascript:a", L"vbscript:a", L"about:a", L"res:a", L"ms-shell-rooted:a", L"ms-shell-idlist:a", L"hcp:a",
                                       L"search-ms:a", L"search:a", L"knownfolder:a", L"*:a", L"ftp:a", L"ftp//a:b", L"a\xE9:b", L"a b:c", L"http", L"http:", L"URL:http://a", L"a_b:c", L"x-y:z", L"file:\\\\s\\t", L"file:\\C:\\a"};
    for (int i = 0; i < (int)(sizeof urls / sizeof *urls); i++) parse(urls[i], sizeof(PARSEDURLW));
    parse(L"http://a", 0), parse(L"http://a", sizeof(PARSEDURLW) - 4), parse(L"http://a", sizeof(PARSEDURLW) + 4), parse(NULL, sizeof(PARSEDURLW));
    SAY_NUMBER("ParseURL without a place", ParseURLW(L"http://a", NULL));
    // Hashes of bytes.
    static const DWORD sizes[] = {0, 1, 4, 16, 255, 256, 257, 1000};
    static BYTE data[300], hash[1100];
    for (int i = 0; i < 300; i++) data[i] = (BYTE)(i * 7);
    for (int i = 0; i < 8; i++)
        for (DWORD n = 0; n < 3; n++) {
            memset(hash, 7, sizeof hash);
            const HRESULT r = HashData(data, n * 100, hash, sizes[i]);
            printf("HashData %lu to %lu: %lx ", n * 100, sizes[i], r);
            for (int k = 0; k < 18; k++) printf("%02x", hash[k]);
            printf(" %d\n", (int)hash[1000]);
        }
    SAY_NUMBER("HashData of nothing", HashData(NULL, 0, hash, 4));
    SAY_NUMBER("HashData of NULL", HashData(NULL, 4, hash, 4));
    SAY_NUMBER("HashData to NULL", HashData(data, 4, NULL, 4));
    // Which memory the path is in, and how much of it.
    WCHAR *path = NULL;
    HRESULT r = PathCreateFromUrlAlloc(L"file:///C:/a/b", &path, 0);
    printf("PathCreateFromUrlAlloc: %lx \"%ls\", LocalSize %d\n", r, path ? path : L"", path ? (int)LocalSize(path) : -1);
    LocalFree(path);
    path = (WCHAR *)7;
    r = PathCreateFromUrlAlloc(L"http://a/b", &path, 0);
    printf("PathCreateFromUrlAlloc of http: %lx %s\n", r, !path ? "NULL" : path == (WCHAR *)7 ? "untouched" : "a place");
    path = (WCHAR *)7;
    r = PathCreateFromUrlAlloc(L"file:///C:/a", &path, 5);
    printf("PathCreateFromUrlAlloc with flags: %lx %s\n", r, !path ? "NULL" : path == (WCHAR *)7 ? "untouched" : "a place");
    WCHAR *copy = StrDupW(L"abc");
    printf("StrDupW: LocalSize %d\n", (int)LocalSize(copy));
    char *copy_a = StrDupA("abc");
    printf("StrDupA: LocalSize %d\n", (int)LocalSize(copy_a));
    copy = StrDupW(NULL), copy_a = StrDupA(NULL);
    printf("StrDup of NULL: %s, %s\n", copy ? *copy ? "a text" : "an empty text" : "NULL", copy_a ? *copy_a ? "a text" : "an empty text" : "NULL");
}
// A text that ends where the memory does: how far each function reads and writes.
static WCHAR *edge_w(const WCHAR *t) {
    static BYTE *pages;
    DWORD old;
    if (!pages) pages = VirtualAlloc(NULL, 8192, MEM_COMMIT, PAGE_READWRITE), VirtualProtect(pages + 4096, 4096, PAGE_NOACCESS, &old);
    WCHAR *w = (WCHAR *)(pages + 4096) - wcslen(t) - 1;
    return wcscpy(w, t);
}
static void s_edge(void) {
    WCHAR out[300];
    DWORD n = 300;
    SAY("PathFindFileNameW", PathFindFileNameW(edge_w(L"C:\\a\\")));
    SAY("PathRemoveBackslashW", PathRemoveBackslashW(edge_w(L"C:\\a\\")));
    SAY("PathAddBackslashW", PathAddBackslashW(edge_w(L"C:\\a")));
    SAY("PathAddBackslashW, one there", PathAddBackslashW(edge_w(L"C:\\a\\")));
    SAY("PathCchAddBackslash", !PathCchAddBackslash(edge_w(L"C:\\a"), 5));
    SAY("PathQuoteSpacesW", PathQuoteSpacesW(edge_w(L"a b")));
    SAY("PathAddExtensionW", PathAddExtensionW(edge_w(L"a"), L".b"));
    SAY("StrCatBuffW", StrCatBuffW(edge_w(L"a"), L"bcd", 2));
    SAY("StrCpyNW", StrCpyNW(edge_w(L"abc"), L"abcdef", 4));
    SAY("StrStrNW", StrStrNW(edge_w(L"abc"), L"cd", 9));
    SAY("StrChrNW", !StrChrNW(edge_w(L"abc"), 'd', 9));
    SAY("StrCmpNW", !StrCmpNW(edge_w(L"abc"), L"abc", 9));
    SAY("StrTrimW", StrTrimW(edge_w(L" a "), L" "));
    SAY("UrlEscapeW", !UrlEscapeW(edge_w(L"a b"), out, &n, 0));
    SAY("PathRenameExtensionW", PathRenameExtensionW(edge_w(L"a.b"), L".c"));
    SAY("PathCchStripPrefix", !PathCchStripPrefix(edge_w(L"\\\\?\\C:\\a"), 260));
    SAY("PathCchCanonicalize", !PathCchCanonicalize(out, 300, edge_w(L"C:\\a\\..\\b")));
    SAY("PathCanonicalizeW to a small room", PathCanonicalizeW(edge_w(L"C:\\b"), L"C:\\b"));
}
// ---------------------------------------------------------------- what Windows answers
//
// Each line is one of the calls of run B38, B39 or B45 (docs/m11-evidence/typed), or two of them.
static WCHAR out_w[300];
static char out_a[300];
static DWORD room;
enum { FAULTS = 0x7FFFFFFE };
// `call` gives `want`; FAULTS is an access violation.
#define IS(want, call)                                                                    \
    do {                                                                                  \
        DWORD c_ = 0;                                                                     \
        volatile int r_ = FAULTS;                                                         \
        memset(out_w, 0, sizeof out_w), memset(out_a, 0, sizeof out_a), room = 300;       \
        FAULT_CODE(c_, r_ = (int)(call));                                                 \
        if (r_ != (int)(want)) printf("  %s: 0x%X, exception 0x%lX\n", #call, r_, c_);    \
        check(r_ == (int)(want), "T-answers");                                            \
    } while (0)
// The same, and what is in the program's room then.
#define MAKES(want, text, call)                                                           \
    do {                                                                                  \
        IS(want, call);                                                                   \
        if (wcscmp(out_w, text)) printf("  %s: \"%ls\"\n", #call, out_w);                 \
        check(!wcscmp(out_w, text), "T-answers, the text");                               \
    } while (0)
#define MAKES_A(want, text, call)                                                         \
    do {                                                                                  \
        IS(want, call);                                                                   \
        if (strcmp(out_a, text)) printf("  %s: \"%s\"\n", #call, out_a);                  \
        check(!strcmp(out_a, text), "T-answers, the text");                               \
    } while (0)
// The same, and the bytes at the start of `out_a`.
#define HASHES(want, call)                                                                \
    do {                                                                                  \
        IS(S_OK, call);                                                                   \
        const int same_ = !memcmp(out_a, want, sizeof want - 1);                          \
        if (!same_) printf("  %s: another hash\n", #call);                                \
        check(same_, "T-answers, the hash");                                              \
    } while (0)
#define AT(text, call) ((int)((call) - (text)))
#define HOLD(text) lstrcpyW(out_w, text)
#define HOLD_A(text) lstrcpyA(out_a, text)
static void t_answers(void) {
    // Paths.
    static const WCHAR *const name = L"a1:1:", *const unc = L"\\\\\\\\\\,windows", *const two = L"\\\\";
    IS(0, AT(name, PathFindFileNameW(name)));
    IS(3, AT(unc, PathSkipRootW(unc)));
    IS(2, AT(two, PathFindNextComponentW(two)));
    IS(TRUE, PathIsPrefixW(L"", L""));
    IS(TRUE, PathIsSameRootA("C:\\", "C:"));
    IS(TRUE, PathIsUNCServerW(L"\\\\"));
    IS(TRUE, PathIsUNCServerShareA("\\\\\\"));
    IS(FALSE, PathIsUNCServerShareA("\\\\?\\C::"));
    MAKES(TRUE, L"", (PathUnquoteSpacesW(HOLD(L"\"")), TRUE));
    MAKES(0, L".txt,", PathParseIconLocationW(HOLD(L".txt,")));
    MAKES(TRUE, L"\":\\", PathCanonicalizeW(out_w, L"\":"));
    MAKES(TRUE, L"1:\\", PathAppendW(HOLD(L".\\1:"), L""));
    MAKES_A(TRUE, "?\\\"", PathAppendA(HOLD_A("."), "\\\\?\\\""));
    IS(0, PathCommonPrefixW(L"", NULL, out_w));
    // The strict ones.
    IS(FAULTS, PathCchAddBackslash(NULL, 260));
    IS(FAULTS, PathCchRemoveBackslash(NULL, 260));
    IS(FAULTS, PathCchFindExtension(L"", 260, NULL));
    IS(FAULTS, PathCchCanonicalize(out_w, 2, NULL));
    MAKES(0x8007007A, L".txt", PathCchRenameExtension(HOLD(L""), 5, L".txtB"));
    MAKES(S_OK, L"1:\\", PathCchCanonicalize(out_w, 260, L"1:"));
    MAKES(S_OK, L"\\", PathCchCombineEx(out_w, 260, L"", L"", 5));
    MAKES(S_OK, L"1:\\", PathCchAppendEx(HOLD(L"1:"), 260, L"", 3));
    // Texts.
    static const WCHAR *const blanks = L"\xC9  ";
    IS(FAULTS, StrToIntExW(L"", 3, NULL));
    IS(-2, StrCmpW(NULL, L""));
    IS(-2, StrCmpNIA("", NULL, 0));
    IS(0, StrCmpNA(NULL, "", 2));
    IS(-2, StrCmpLogicalW(L"", NULL));
    IS(FAULTS, StrCmpCW(L"", NULL));
    IS(41, StrCmpICA("", "\xD7"));
    IS(-32, StrCmpNCA("", "  0xa", -1));
    IS(1, AT(blanks, StrStrNW(blanks, L"  ", 2)));
    IS(FAULTS, !StrCpyNW(NULL, L"", 2));
    IS(FAULTS, StrCatChainW(NULL, 2, 1, L"B"));
    MAKES(2, L"aB", StrCatChainW(HOLD(L"aB "), 3, 3, NULL));
    // Addresses.
    MAKES(S_OK, L"../", UrlEscapeW(L"..", out_w, &room, URL_DONT_ESCAPE_EXTRA_INFO));
    MAKES_A(E_NOTIMPL, "", UrlEscapeA("", out_a, &room, URL_ESCAPE_AS_UTF8));
    MAKES(S_FALSE, L"", UrlCanonicalizeW(L"", out_w, &room, URL_ESCAPE_SPACES_ONLY));
    MAKES(S_OK, L"/", UrlCanonicalizeW(L"./", out_w, &room, URL_ESCAPE_UNSAFE));
    IS(E_INVALIDARG, (room = 0, UrlCanonicalizeA("", out_a, &room, 0)));
    MAKES(S_OK, L"=", UrlCombineW(L"=", L"", out_w, &room, 0));
    MAKES(S_OK, L"/", UrlCombineW(L".", L"", out_w, &room, 0));
    MAKES(S_OK, L"file:///http:///@../", UrlCombineW(L"file:///http:///@../", L".", out_w, &room, 0));
    MAKES(S_OK, L"file://:/", UrlCreateFromPathW(L"\\\\:", out_w, &room, 0));
    MAKES(S_OK, L"file://%3F/C:/:.txt", UrlCreateFromPathW(L"\\\\?\\C:\\:.txt", out_w, &room, 0));
    IS(E_INVALIDARG, PathCreateFromUrlW(L"C:\\a", out_w, &room, 0));
    MAKES(S_OK, L"", PathCreateFromUrlW(L"file:", out_w, &room, 0));
    MAKES(S_OK, L"\\=#", PathCreateFromUrlW(L"file:///=#", out_w, &room, 0));
    IS(E_INVALIDARG, UrlUnescapeA(HOLD_A("%e9file:"), out_a, &room, URL_UNESCAPE_AS_UTF8));
    MAKES_A(S_OK, "\xE9./", UrlUnescapeA(HOLD_A("%e9./"), NULL, NULL, URL_UNESCAPE_INPLACE | URL_UNESCAPE_AS_UTF8));
    IS(E_POINTER, (room = 1, UrlApplySchemeW(L"", out_w, &room, 0)));
    IS(S_OK, UrlGetPartW(L"", out_w, &room, URL_PART_SCHEME, 3));
    IS(S_FALSE, UrlGetPartA(":80file:", out_a, &room, URL_PART_SCHEME, 2));
    IS(TRUE, !UrlGetLocationW(L"C:#a"));
    IS(1, UrlCompareW(L"@", L"", FALSE));
    IS(1, UrlCompareA("", NULL, FALSE));
    IS(FALSE, UrlIsA("www.", URLIS_APPLIABLE));
    IS(TRUE, UrlIsW(L"abc:", URLIS_DIRECTORY));
    IS(FALSE, UrlIsW(L"/", URLIS_DIRECTORY));
    // Hashes, of run B45 (D1452).
    HASHES("\0\1\2\3\0", HashData((BYTE *)"", 0, (BYTE *)out_a, 4));
    HASHES("\xDA\x66\xF0\xFF\x6A\x52\xC9\x9E\0", HashData((BYTE *)"a", 1, (BYTE *)out_a, 8));
    HASHES("\x0A\x33\x9F\x76\x41\xCC\x73\x24\0", UrlHashA("http://a/b", (BYTE *)out_a, 8));
    HASHES("\x0A\x33\x9F\x76\x41\xCC\x73\x24\0", UrlHashW(L"http://a/b", (BYTE *)out_a, 8));
    HASHES("\x79\x40\x4D\x48\0", UrlHashW(L"\x20AC", (BYTE *)out_a, 4));
    // Place 256 is place 0 again, and data in the place of its hash is read as it is written.
    HASHES("\xDA", (HashData((BYTE *)"a", 1, (BYTE *)out_a, 257), out_a[0] = out_a[256], S_OK));
    HASHES("\x01\x7C\x7C\xB7\x69\x46\x6C\x00", (memcpy(out_a, "\x59\x64\x6F\x7A\x85\x90\x9B\xA6", 8), HashData((BYTE *)out_a, 8, (BYTE *)out_a, 8)));
    HRESULT(WINAPI * fix)(PCWSTR, PWSTR, DWORD) = (void *)GetProcAddress(GetModuleHandleW(L"shlwapi.dll"), "UrlFixupW");
    IS(S_FALSE, fix(L"&", NULL, 3));
    MAKES(S_OK, L"https", fix(L"https://", out_w, 8));
    MAKES(S_OK, L"http://", fix(L"HTTP://", out_w, 12));
}

// ---------------------------------------------------------------- texts that move
//
// A thread changes one unit of a text all the time, between its short and its long form. A
// function that measures the text and copies it afterwards makes something of neither.
#define MOVES_SHORT 4
#define MOVES_LONG 9
static WCHAR moving[64];
static char moving_a[64];
static volatile LONG stop;
static WCHAR other = 'a';
static int at_unit = MOVES_SHORT;
static DWORD WINAPI moves(void *p) {
    volatile WCHAR *w = &moving[at_unit];
    volatile char *a = &moving_a[at_unit];
    while (!stop) {
        *w = 0, *a = 0;
        for (volatile int i = 0; i < 20; i++) {}
        *w = other, *a = (char)other;
        for (volatile int i = 0; i < 20; i++) {}
    }
    return 0;
}
// `text`, whose unit `at` goes on and off.
static HANDLE start_moving(const char *text, int at) {
    memset(moving, 0, sizeof moving), memset(moving_a, 0, sizeof moving_a);
    for (int i = 0; text[i]; i++) moving[i] = moving_a[i] = text[i];
    at_unit = at, other = (WCHAR)text[at], stop = 0;
    return run(moves, NULL);
}
static void end_moving(HANDLE t) {
    stop = 1;
    join(t);
}

// Leave blocks full of 'Z' free, so that a copy without an end goes on in them.
static void litter(void) {
    void *b[64];
    for (int i = 0; i < 64; i++) b[i] = HeapAlloc(GetProcessHeap(), 0, 16 + 8 * i), memset(b[i], 'Z', 16 + 8 * i);
    for (int i = 0; i < 64; i++) HeapFree(GetProcessHeap(), 0, b[i]);
}

// StrDup: the block that the program gets has an end in it.
static void t_dup(void) {
    HANDLE t = start_moving("aaaaaaaaa", MOVES_SHORT);
    int wide = 0, bytes = 0;
    for (int i = 0; i < 200000; i++) {
        WCHAR *w = StrDupW(moving);
        char *a = StrDupA(moving_a);
        wide += w && wcsnlen(w, LocalSize(w) / 2) == LocalSize(w) / 2;
        bytes += a && strnlen(a, LocalSize(a)) == LocalSize(a);
        LocalFree(w), LocalFree(a);
    }
    end_moving(t);
    if (wide || bytes) printf("  of 200000 copies %d of StrDupW and %d of StrDupA have no end\n", wide, bytes);
    check(!wide && !bytes, "T-dup");
}

// Whether `got` is `head`, the text in one of its two forms, and `tail`.
static int either(const WCHAR *got, const WCHAR *head, const WCHAR *tail) {
    WCHAR want[80];
    wsprintfW(want, L"%s%s%s", head, L"aaaa", tail);
    if (!lstrcmpW(got, want)) return 1;
    wsprintfW(want, L"%s%s%s", head, L"aaaaaaaaa", tail);
    return !lstrcmpW(got, want);
}
static int odd(int which, int *none) {
    static WCHAR out[40000];

    DWORD n = 200;
    HRESULT r = 0;
    out[0] = 0;
    litter();
    switch (which) {
    case 0: *none += !PathCombineW(out, L"C:\\", moving); return !either(out, L"C:\\", L"");
    case 1: *none += !PathCanonicalizeW(out, moving); return !either(out, L"", L"");
    case 2: lstrcpyW(out, L"C:\\b"); *none += !PathAppendW(out, moving); return !either(out, L"C:\\b\\", L"");
    case 3: r = UrlEscapeW(moving, out, &n, 0); *none += r != 0; return r == 0 && !either(out, L"", L"");
    case 4: r = PathCchCanonicalize(out, 200, moving); *none += r != 0; return r == 0 && !either(out, L"", L"");
    case 5: r = PathCchCombine(out, 200, L"C:\\", moving); *none += r != 0; return r == 0 && !either(out, L"C:\\", L"");
    case 6: lstrcpyW(out, L"C:\\b"); r = PathCchAppend(out, 200, moving); *none += r != 0; return r == 0 && !either(out, L"C:\\b\\", L"");
    }
    return 0;
}
static const char *const copiers[] = {"PathCombineW", "PathCanonicalizeW", "PathAppendW", "UrlEscapeW", "PathCchCanonicalize", "PathCchCombine", "PathCchAppend"};
static void t_copy(void) {
    HANDLE t = start_moving("aaaaaaaaa", MOVES_SHORT);
    for (int f = 0; f < 7; f++) {
        int wrong = 0, none = 0;
        for (int i = 0; i < 20000; i++) wrong += odd(f, &none);
        if (wrong || none) printf("  %s: %d of 20000 answers have what was never in the text, %d calls fail\n", copiers[f], wrong, none);
        check(!wrong && !none, "T-copy");
    }
    end_moving(t);
}

// StrTrim of a text of blanks that gets a letter behind them while it is trimmed: its new end
// is put before its start.
static struct { WCHAR before[32]; WCHAR text[32]; } trimmed;
static struct { char before[32]; char text[32]; } trimmed_a;
static DWORD WINAPI blanks(void *p) {
    while (!stop) {
        trimmed.text[2] = 0, trimmed_a.text[2] = 0;
        for (volatile int i = 0; i < 9; i++) {}
        for (int i = 0; i < 12; i++) trimmed.text[i] = ' ', trimmed_a.text[i] = ' ';
        for (volatile int i = 0; i < 9; i++) {}
    }
    return 0;
}
static void t_trim(void) {
    memset(&trimmed, 0, sizeof trimmed), memset(&trimmed_a, 0, sizeof trimmed_a);
    for (int i = 0; i < 32; i++) trimmed.before[i] = 'b', trimmed_a.before[i] = 'b';
    for (int i = 0; i < 12; i++) trimmed.text[i] = ' ', trimmed_a.text[i] = ' ';
    trimmed.text[12] = 'x', trimmed_a.text[12] = 'x';
    stop = 0;
    HANDLE t = run(blanks, NULL);
    int wrong = 0, wrong_a = 0, icon = 0;
    for (int i = 0; i < 300000; i++) {
        StrTrimW(trimmed.text, L" "), StrTrimA(trimmed_a.text, " ");
        for (int k = 0; k < 32; k++) {
            if (trimmed.before[k] != 'b') wrong++, trimmed.before[k] = 'b';
            if (trimmed_a.before[k] != 'b') wrong_a++, trimmed_a.before[k] = 'b';
        }
        PathParseIconLocationW(trimmed.text);
        for (int k = 0; k < 32; k++)
            if (trimmed.before[k] != 'b') icon++, trimmed.before[k] = 'b';
    }
    stop = 1;
    join(t);
    if (wrong || wrong_a || icon) printf("  of 300000 calls %d of StrTrimW, %d of StrTrimA and %d of PathParseIconLocationW write before the text\n", wrong, wrong_a, icon);
    check(!wrong && !wrong_a && !icon, "T-trim");
}

// PathCchStripPrefix of a text that gets shorter than its prefix.
static void strip(int which) { PathCchStripPrefix(moving, 60); }
static void t_strip(void) {
    DWORD old, code = 0;
    BYTE *pages = VirtualAlloc(NULL, 8192, MEM_COMMIT, PAGE_READWRITE);
    VirtualProtect(pages + 4096, 4096, PAGE_NOACCESS, &old);
    int n = 0;
    HANDLE t = start_moving("\\\\?\\C:\\a", 3);
    static WCHAR behind[8];
    for (DWORD end = GetTickCount() + 4000; !code && GetTickCount() < end; n++) {
        code = guarded(strip, 0);
        static const WCHAR text[] = L"\\\\?";
        memcpy(moving, text, 6), memcpy(moving + 4, L"C:\\a", 10);
    }
    (void)behind;
    end_moving(t);
    if (code) printf("  call %d raises 0x%lX\n", n, code);
    check(!code, "T-strip");
}

// The A forms in a UTF-8 process, of a text whose bytes become other characters meanwhile.
#define BYTES 3000
static char shifting[BYTES + 1];
static DWORD WINAPI shifts(void *p) {
    while (!stop) {
        memset(shifting, 'a', BYTES);
        for (int i = 0; i + 3 <= BYTES; i += 3) memcpy(shifting + i, "\xE2\x82\xAC", 3);
    }
    return 0;
}
static void t_utf8_child(void) {
    static char out[60000];
    BYTE *blocks[40];
    stop = 0;
    HANDLE t = run(shifts, NULL);
    int bad = 0;
    for (int i = 0; i < 4000 && !bad; i++) {
        DWORD n = sizeof out;
        PathMatchSpecExA(shifting, "*b*", 0);
        UrlEscapeA(shifting, out, &n, URL_ESCAPE_AS_UTF8);
        n = sizeof out;
        UrlUnescapeA(shifting, out, &n, URL_UNESCAPE_AS_UTF8);
        PathUnExpandEnvStringsA(shifting, out, sizeof out);
        for (int k = 0; k < 40; k++) blocks[k] = HeapAlloc(GetProcessHeap(), 0, 16);
        bad = !HeapValidate(GetProcessHeap(), 0, NULL);
        for (int k = 0; k < 40; k++) HeapFree(GetProcessHeap(), 0, blocks[k]);
        if (bad) printf("  the heap is broken after %d rounds\n", i + 1);
    }
    stop = 1;
    join(t);
    check(!bad, "T-utf8");
}
static void t_utf8(void) { in_utf8("T-utf8-child", "T-utf8"); }

// ---------------------------------------------------------------- what bad pointers leave
#define BAD ((void *)nowhere)
static void bad_call(int which) {
    static WCHAR out[1000];
    static char out_a[1000];
    DWORD n = 1000;
    void *p;
    switch (which) {
    case 0: PathCombineW(BAD, L"C:\\", L"a"); break;
    case 1: PathCombineW(out, L"C:\\", BAD); break;
    case 2: PathCanonicalizeW(BAD, L"C:\\a"); break;
    case 3: PathAppendW(BAD, L"a"); break;
    case 4: PathRelativePathToW(out, BAD, 0, L"C:\\a", 0); break;
    case 5: PathCchCanonicalize(BAD, 100, L"C:\\a"); break;
    case 6: PathCchCombine(BAD, 100, L"C:\\", L"a"); break;
    case 7: PathCchCombine(out, 100, L"C:\\", BAD); break;
    case 8: PathCchAppend(out, 100, BAD); break;
    case 9: UrlEscapeW(L"a b", BAD, &n, 0); break;
    case 10: UrlCanonicalizeW(L"http://a/b", BAD, &n, 0); break;
    case 11: UrlCanonicalizeW(L"http://a/b", out, BAD, 0); break;
    case 12: UrlCombineW(L"http://a/b", BAD, out, &n, 0); break;
    case 13: UrlCreateFromPathW(L"C:\\a", BAD, &n, 0); break;
    case 14: PathCreateFromUrlW(L"file:///C:/a", BAD, &n, 0); break;
    case 15: UrlUnescapeW(L"a%20b", BAD, &n, 0); break;
    case 16: UrlApplySchemeW(L"www.a.b", BAD, &n, URL_APPLY_DEFAULT); break;
    case 17: UrlGetPartW(L"http://a/b", BAD, &n, URL_PART_HOSTNAME, 0); break;
    case 18: UrlCompareW(L"http://a/b", BAD, 0); break;
    case 19: UrlHashW(L"http://a/b", BAD, 16); break;
    case 20: UrlFixupW(L"http:/a/b", BAD, 100); break;
    case 21: StrDupW(BAD); break;
    case 22: PathMatchSpecExA("a", BAD, 0); break;
    case 23: PathSearchAndQualifyW(L"a\\b", BAD, 100); break;
    case 24: PathUnExpandEnvStringsW(L"C:\\windows\\a", BAD, 100); break;
    case 25: UrlEscapeA("a b", BAD, &n, URL_ESCAPE_AS_UTF8); break;
    case 26: UrlHashA("http://a/b", BAD, 16); break;
    case 27: PathCreateFromUrlAlloc(L"file:///C:/a", BAD, 0); break;
    case 28: UrlCanonicalizeA("http://a/b", out_a, BAD, 0); break;
    case 29: PathRelativePathToW(BAD, L"C:\\b", 0, L"C:\\a", 0); break;
    case 30: PathSearchAndQualifyA("a\\b", BAD, 100); break;
    }
    (void)p;
}
static void l_shell(void) {
    static const char *const names[] = {
        "PathCombineW", "PathCombineW (the file)", "PathCanonicalizeW", "PathAppendW", "PathRelativePathToW", "PathCchCanonicalize", "PathCchCombine",
        "PathCchCombine (the file)", "PathCchAppend", "UrlEscapeW", "UrlCanonicalizeW", "UrlCanonicalizeW (the size)", "UrlCombineW", "UrlCreateFromPathW",
        "PathCreateFromUrlW", "UrlUnescapeW", "UrlApplySchemeW", "UrlGetPartW", "UrlCompareW", "UrlHashW", "UrlFixupW", "StrDupW", "PathMatchSpecExA",
        "PathSearchAndQualifyW", "PathUnExpandEnvStringsW", "UrlEscapeA", "UrlHashA", "PathCreateFromUrlAlloc", "UrlCanonicalizeA (the size)",
        "PathRelativePathToW (out)", "PathSearchAndQualifyA"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) leaves("L-shell", names[i], bad_call, i);
}
static const struct part parts[] = {
    {"S-match", s_match, ASKED},   {"S-chars", s_chars, ASKED},     {"S-case", s_case, ASKED},   {"S-unexpand", s_unexpand, ASKED},
    {"S-qualify", s_qualify, ASKED}, {"S-query", s_query, ASKED},   {"S-parse", s_parse, ASKED}, {"S-edge", s_edge, ASKED},
    {"T-answers", t_answers, ASKED},
    {"T-dup", t_dup, OWN},         {"T-copy", t_copy, OWN},         {"T-trim", t_trim, OWN},     {"T-strip", t_strip, OWN},
    {"T-utf8", t_utf8, OWN},       {"T-utf8-child", t_utf8_child, INNER}, {"L-shell", l_shell, OWN}};
EDGES("m11_kernelbase_shell", parts)
