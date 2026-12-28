// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// The questions that the runs C41 to C45 leave open (D1467): PathMatchSpecEx for the patterns
// that PathMatchSpec was asked; association strings of classes that lack something; predefined
// keys in place of an HUSKEY; the type that an enumeration without an entry writes; ChrCmpI with
// a second byte; a control's path at several widths; long lists in a stream; and SHMessageBoxCheck
// with other buttons. It only prints.
#ifndef WIDE
#include "m11_shlwapi_ask.h"
#include <shlguid.h>

#define WIDE 0
#include "m11_shlwapi_probe7.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_probe7.c"
#undef WIDE

#define CLASSES L"Software\\Classes\\"
static const WCHAR *const made[] = {L".m11lost", L".m11bare", L"m11bare.class", L".m11name", L"m11name.class", L"m11proto", L"m11noproto", L"m11empty", L".m11own", L"m11own.class", L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000007}", L"Applications\\m11look.exe"};
static void unput(void) {
    for (int i = 0; i < ARRAYSIZE(made); i++) {
        WCHAR full[200] = CLASSES;
        lstrcatW(full, made[i]);
        RegDeleteTreeW(HKEY_CURRENT_USER, full);
    }
}
static void put(const WCHAR *path, const WCHAR *name, const WCHAR *text) {
    WCHAR full[200] = CLASSES;
    lstrcatW(full, path);
    RegSetKeyValueW(HKEY_CURRENT_USER, full, name, REG_SZ, text, 2 * lstrlenW(text) + 2);
}

#define CMD L"C:\\Windows\\System32\\cmd.exe"
static void ask_string(DWORD flags, DWORD what, const WCHAR *name, const WCHAR *extra) {
    F(HRESULT, AssocQueryStringW, (DWORD, DWORD, const WCHAR *, const WCHAR *, WCHAR *, DWORD *));
    WCHAR b[600] = L"~~";
    DWORD n = 600;
    printf("flags %lx, string %lu of %ls%s%ls:", flags, what, name, extra ? " by " : "", extra ? extra : L"");
    ASK(pAssocQueryStringW(flags, what, name, extra, b, &n));
    printf(" %lu", n), units(b, lstrlenW(b)), printf("\n");
}

static void strings(void) {
    unput();
    put(L".m11lost", NULL, L"m11lost.class");
    put(L".m11bare", NULL, L"m11bare.class");
    put(L"m11bare.class\\shell\\open\\command", NULL, CMD L" %1");
    put(L".m11name", NULL, L"m11name.class");
    put(L"m11name.class", NULL, L"A class with a name");
    // Verbs whose programs are there, are not, and are written without an extension.
    put(L"m11name.class\\shell\\there", L"FriendlyAppName", L"The verb's program");
    put(L"m11name.class\\shell\\there\\command", NULL, CMD L" %1");
    put(L"m11name.class\\shell\\lost", L"FriendlyAppName", L"The lost program");
    put(L"m11name.class\\shell\\lost\\command", NULL, L"C:\\m11\\none.exe %1");
    put(L"m11name.class\\shell\\nothing", L"FriendlyAppName", L"No command");
    put(L"m11name.class\\shell\\quoted\\command", NULL, L"\"C:\\Windows\\System32\\cmd\" %1");
    put(L"m11name.class\\shell\\plain\\command", NULL, L"C:\\Windows\\System32\\cmd %1");
    put(L"m11name.class\\shell\\quotedbare\\command", NULL, L"\"cmd\" %1");
    put(L"m11name.class\\shell\\quotedname\\command", NULL, L"\"cmd.exe\" %1");
    put(L"m11proto", L"URL Protocol", L"");
    put(L"m11proto\\shell\\open\\command", NULL, CMD L" %1");
    put(L"m11noproto", NULL, L"URL:not a protocol");
    put(L"m11noproto\\shell\\open\\command", NULL, CMD L" %1");
    put(L"m11empty", NULL, L"");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000007}", NULL, L"The class");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000007}", L"InfoTip", L"The class's tip");
    put(L"Applications\\m11look.exe", L"InfoTip", L"The program's tip");
    put(L"Applications\\m11look.exe\\shell\\open\\command", NULL, CMD);
    static const WCHAR *const names[] = {L".m11lost", L".m11bare", L".m11name", L"m11bare.class", L"m11name.class", L"m11proto", L"m11noproto", L"m11empty", L"m11none.class", L".m11none"};
    static const DWORD whats[] = {1, 2, 3, 4, 7, 8, 9, 10, 11, 12, 13, 14, 15, 19, 20};
    for (int i = 0; i < ARRAYSIZE(names); i++)
        for (int w = 0; w < ARRAYSIZE(whats); w++) ask_string(0, whats[w], names[i], NULL);
    static const WCHAR *const verbs[] = {L"there", L"lost", L"nothing", L"quoted", L"plain", L"quotedbare", L"quotedname"};
    for (int v = 0; v < ARRAYSIZE(verbs); v++) ask_string(0, 1, L".m11name", verbs[v]), ask_string(0, 2, L".m11name", verbs[v]), ask_string(0, 4, L".m11name", verbs[v]), ask_string(0, 9, L".m11name", verbs[v]);
    static const WCHAR class[] = L"{A9B1C2D3-0117-4A5B-8C6D-000000000007}";
    ask_string(0, 14, class, NULL), ask_string(1, 14, class, NULL), ask_string(0, 13, class, NULL), ask_string(2, 14, L"m11look.exe", NULL), ask_string(2, 13, L"m11look.exe", NULL);
    ask_string(0x400, 1, L".m11none", NULL), ask_string(0x400, 3, L".m11none", NULL), ask_string(0x400, 20, L".m11none", NULL), ask_string(0x400, 1, L".m11lost", NULL), ask_string(0x400, 20, L".m11lost", NULL);
    static const DWORD flags[] = {0x10, 0x200, 0x8000, 0x8010};
    for (int i = 0; i < 4; i++) ask_string(flags[i], 1, L".m11name", L"there"), ask_string(flags[i], 3, L".m11name", NULL), ask_string(flags[i], 1, L"m11name.class", L"there");
}

/// The same class by its key, by its object, and in bytes.
static void by_key(void) {
    F(HRESULT, AssocQueryStringByKeyW, (DWORD, DWORD, HKEY, const WCHAR *, WCHAR *, DWORD *));
    F(HRESULT, AssocQueryStringByKeyA, (DWORD, DWORD, HKEY, const char *, char *, DWORD *));
    F(HRESULT, AssocQueryStringA, (DWORD, DWORD, const char *, const char *, char *, DWORD *));
    F(HRESULT, AssocCreate, (CLSID, REFIID, void **));
    F(HRESULT, AssocQueryKeyW, (DWORD, DWORD, const WCHAR *, const WCHAR *, HKEY *));
    HKEY key = NULL;
    WCHAR w[100];
    char a[100];
    DWORD n;
    IQueryAssociations *q = NULL;
    RegOpenKeyExW(HKEY_CURRENT_USER, CLASSES L"m11name.class", 0, KEY_READ, &key);
    pAssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&q);
    printf("object:"), ASK(q->lpVtbl->Init(q, 0, L".m11name", NULL, NULL)), printf("\n");
    static const DWORD whats[] = {1, 2, 3, 4, 14, 20};
    static const char *const verbs[] = {"there", "lost", "none", NULL};
    for (int v = 0; v < 4; v++)
        for (int i = 0; i < 6; i++) {
            WCHAR extra[20] = L"";
            if (verbs[v]) wsprintfW(extra, L"%hs", verbs[v]);
            const WCHAR *by = verbs[v] ? extra : NULL;
            printf("string %lu by %s: key", whats[i], verbs[v] ? verbs[v] : "nothing");
            n = 100, lstrcpyW(w, L"~"), ASK(pAssocQueryStringByKeyW(0, whats[i], key, by, w, &n)), printf(" %lu", n), units(w, lstrlenW(w));
            n = 100, lstrcpyA(a, "~"), printf("; bytes"), ASK(pAssocQueryStringByKeyA(0, whats[i], key, verbs[v], a, &n)), printf(" %lu", n), bytes(a, lstrlenA(a));
            n = 100, lstrcpyW(w, L"~"), printf("; object"), ASK(q->lpVtbl->GetString(q, 0, whats[i], by, w, &n)), printf(" %lu", n), units(w, lstrlenW(w));
            n = 100, lstrcpyA(a, "~"), printf("; name in bytes"), ASK(pAssocQueryStringA(0, whats[i], ".m11name", verbs[v], a, &n)), printf(" %lu", n), bytes(a, lstrlenA(a)), printf("\n");
        }
    for (DWORD room = 0; room < 22; room += room == 1 ? 17 : 1) {
        printf("name in %lu:", room);
        n = room, ASK(pAssocQueryStringA(0, 3, ".m11name", NULL, NULL, &n)), printf(" %lu", n);
        memset(a, '~', 100), n = room, ASK(pAssocQueryStringA(0, 3, ".m11name", NULL, a, &n)), printf(" %lu", n), bytes(a, 22);
        memset(a, '~', 100), n = room, ASK(pAssocQueryStringA(0x20, 3, ".m11name", NULL, a, &n)), printf(" %lu", n), bytes(a, 22), printf("\n");
    }
    // A value of the object, and what is copied where there is too little room.
    q->lpVtbl->Release(q), q = NULL, pAssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&q);
    put(L"m11name.class", L"Value", L"some text");
    q->lpVtbl->Init(q, 0, L".m11name", NULL, NULL);
    for (DWORD room = 0; room < 24; room += room < 4 ? 1 : 8) memset(w, '~', sizeof w), n = room, printf("value in %lu:", room), ASK(q->lpVtbl->GetData(q, 0, 4, L"Value", w, &n)), printf(" %lu", n), hex(w, 24), printf("\n");
    q->lpVtbl->Release(q), RegCloseKey(key);
    static const WCHAR *const names[] = {L".m11none", L"m11none.class", L".m11lost", L"m11none"};
    for (int i = 0; i < 4; i++)
        for (DWORD flags = 0; flags < 0x800; flags += 0x400) {
            HKEY k = BAD;
            printf("key of %ls, flags %lx:", names[i], flags), ASK(pAssocQueryKeyW(flags, 3, names[i], NULL, &k)), printf(k == BAD ? " untouched\n" : k ? " written\n" : " NULL\n");
            if (k && k != BAD) RegCloseKey(k);
        }
}

static void enumerated(void) {
    HKEY k;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\m11-shlwapi-probe", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    WCHAR name[20];
    char bytes_[20];
    DWORD n = 20, kind = 77, size = 7;
    printf("value of none:"), ASK(RegEnumValueW(k, 0, name, &n, NULL, &kind, NULL, &size)), printf(" %lu, type %lu, %lu\n", n, kind, size);
    n = 20, kind = 77, size = 7;
    printf("value of none, bytes:"), ASK(RegEnumValueA(k, 0, bytes_, &n, NULL, &kind, NULL, &size)), printf(" %lu, type %lu, %lu\n", n, kind, size);
    RegSetValueExW(k, L"name", 0, REG_BINARY, (const BYTE *)"abcdefgh", 8);
    n = 2, kind = 77, size = 8;
    printf("name without room:"), ASK(RegEnumValueW(k, 0, name, &n, NULL, &kind, NULL, &size)), printf(" %lu, type %lu, %lu\n", n, kind, size);
    n = 20, kind = 77, size = 2;
    printf("data without room:"), ASK(RegEnumValueW(k, 0, name, &n, NULL, &kind, (BYTE *)bytes_, &size)), printf(" %lu, type %lu, %lu\n", n, kind, size);
    RegCloseKey(k), RegDeleteTreeW(HKEY_CURRENT_USER, L"Software\\m11-shlwapi-probe");
}

/// ChrCmpIA's second byte: how many of the pairs differ, and the first of them.
static void second_bytes(void) {
    F(BOOL, ChrCmpIA, (WORD, WORD));
    static const WORD against[] = {0, 0x41, 0x61, 0x141, 0x161, 0x4141};
    for (int i = 0; i < 6; i++) {
        int zero = 0, less = 0, more = 0;
        for (DWORD c = 0; c < 0x10000; c++) {
            int r = pChrCmpIA((WORD)c, against[i]);
            zero += !r, less += r < 0, more += r > 0;
        }
        printf("against %x: %d the same, %d less, %d more; the same:", against[i], zero, less, more);
        for (DWORD c = 0, shown = 0; c < 0x10000 && shown < 24; c++)
            if (!pChrCmpIA((WORD)c, against[i])) printf(" %lx", c), shown++;
        printf("\n");
    }
    for (DWORD high = 0; high < 0x500; high += 0x100) {
        printf("high %lx:", high);
        for (DWORD c = 0x3F; c < 0x64; c += 3) ASK(pChrCmpIA((WORD)(high | c), 0x61)), ASK(pChrCmpIA(0x61, (WORD)(high | c)));
        printf("\n");
    }
}

/// IDLists of items of 0x4000 bytes, as IStream_WritePidl writes them.
static void lists(void) {
    F(HRESULT, IStream_ReadPidl, (IStream *, void **));
    F(HRESULT, IStream_WritePidl, (IStream *, const void *));
    static const DWORD items[] = {0, 1, 2, 3, 4, 5, 16, 64, 256, 1024, 4096};
    for (int i = 0; i < ARRAYSIZE(items); i++) {
        SIZE_T size = items[i] * (SIZE_T)0x4000 + 2;
        BYTE *list = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size);
        for (DWORD k = 0; k < items[i]; k++) *(USHORT *)(list + k * (SIZE_T)0x4000) = 0x4000;
        IStream *s = NULL;
        CreateStreamOnHGlobal(NULL, TRUE, &s);
        printf("a list of %lu:", items[i]), ASK(pIStream_WritePidl(s, list));
        LARGE_INTEGER start = {0};
        ULARGE_INTEGER at;
        s->lpVtbl->Seek(s, start, STREAM_SEEK_CUR, &at), printf(" wrote %llu; read", at.QuadPart);
        s->lpVtbl->Seek(s, start, STREAM_SEEK_SET, NULL);
        void *back = BAD;
        ASK(pIStream_ReadPidl(s, &back)), printf(back == BAD ? " untouched" : !back ? " NULL" : memcmp(back, list, size) ? " another" : " the same");
        if (back && back != BAD) CoTaskMemFree(back);
        s->lpVtbl->Seek(s, start, STREAM_SEEK_CUR, &at), printf(" up to %llu\n", at.QuadPart);
        s->lpVtbl->Release(s), HeapFree(GetProcessHeap(), 0, list);
    }
}

static volatile LONG press, asked;
static WCHAR shown[300];
static BOOL CALLBACK texts(HWND w, LPARAM p) {
    (void)p;
    WCHAR name[40] = L"", text[60] = L"";
    GetClassNameW(w, name, 40), GetWindowTextW(w, text, 60);
    if (lstrlenW(shown) < 180) lstrcatW(shown, L"<"), lstrcatW(shown, name), lstrcatW(shown, L":"), lstrcatW(shown, text), lstrcatW(shown, L">");
    return TRUE;
}
static BOOL CALLBACK ours(HWND w, LPARAM found) {
    DWORD pid;
    WCHAR name[60];
    GetWindowThreadProcessId(w, &pid);
    if (pid != GetCurrentProcessId() || !IsWindowVisible(w) || !GetClassNameW(w, name, 60)) return TRUE;
    if (lstrcmpW(name, L"#32770")) return TRUE;
    *(HWND *)found = w;
    return FALSE;
}
/// Press the button that is wanted in each box, and end a program whose box stays.
static DWORD WINAPI closer(void *data) {
    (void)data;
    for (int same = 0, last = 0; asked >= 0; Sleep(100)) {
        if (asked != last) last = asked, same = 0;
        if (last && ++same > 100) {
            printf(" !! the box stays\nend\n");
            ExitProcess(1);
        }
        HWND w = NULL;
        EnumWindows(ours, (LPARAM)&w);
        if (!w || same < 5) continue;
        shown[0] = 0, EnumChildWindows(w, texts, 0);
        PostMessageW(w, WM_USER + 102, press, 0), PostMessageW(w, WM_COMMAND, press, 0);
    }
    return 0;
}
#define BOX(what, button, call) press = button, shown[0] = 0, asked++, printf("%s:", what), ASK(call), units(shown, lstrlenW(shown)), printf("\n")
static void boxes(void) {
    F(int, SHMessageBoxCheckW, (HWND, LPCWSTR, LPCWSTR, UINT, int, LPCWSTR));
    HANDLE t = CreateThread(NULL, 0, closer, NULL, 0, NULL);
    static const struct { const char *what; UINT type; int button; } of[] = {{"ok", MB_OK, IDOK}, {"ok and cancel", MB_OKCANCEL, IDCANCEL}, {"abort, retry, ignore", MB_ABORTRETRYIGNORE, IDRETRY}, {"yes, no, cancel", MB_YESNOCANCEL, IDCANCEL}, {"yes and no", MB_YESNO, IDNO}, {"retry and cancel", MB_RETRYCANCEL, IDRETRY}, {"cancel, try, continue", MB_CANCELTRYCONTINUE, IDTRYAGAIN}, {"seven", 7, IDOK}, {"an icon", MB_OK | MB_ICONERROR, IDOK}, {"help", MB_OK | MB_HELP, IDOK}};
    for (int i = 0; i < ARRAYSIZE(of); i++) BOX(of[i].what, of[i].button, pSHMessageBoxCheckW(NULL, L"text", L"title", of[i].type, 5, L"m11 shlwapi probe"));
    BOX("without a text", IDOK, pSHMessageBoxCheckW(NULL, NULL, L"title", MB_OK, 5, L"m11 shlwapi probe"));
    BOX("yes and no of no text", IDNO, pSHMessageBoxCheckW(NULL, NULL, L"title", MB_YESNO, 5, L"m11 shlwapi probe"));
    asked = -1;
    WaitForSingleObject(t, INFINITE), CloseHandle(t);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    CoInitialize(NULL);
    PART(patternsA), PART(patternsW);
    PART(searchesA), PART(searchesW);
    PART(strings), PART(by_key);
    unput();
    PART(enumerated), PART(second_bytes), PART(lists);
    PART(controlsA), PART(controlsW);
    PART(predefinedA), PART(predefinedW);
    PART(boxes);
    CoUninitialize();
    printf("end\n");
    return 0;
}
#else
#include "m11_shlwapi_ask.h"

/// PathMatchSpecEx with no flag, with PMSF_MULTIPLE, with PMSF_DONT_STRIP_SPACES and with both.
/// A line has, for each file, a digit for each of the four, then PathMatchSpec's answer.
static void NAME(patterns)(void) {
    FT(BOOL, PathMatchSpec, (const T *, const T *));
    FT(HRESULT, PathMatchSpecEx, (const T *, const T *, DWORD));
    static const DWORD flags[] = {0, 1, 0x10000, 0x10001};
    static const T *const files[] = {T_(""), T_("a"), T_("ab"), T_("a."), T_("a.b"), T_("ab.c"), T_("a.b.c"), T_("a.txt"), T_(" a"), T_("a "), T_(";"), T_("a;b"), T_("*"), T_("A1a")};
    static const T *const specs[] = {
        T_(""), T_(" "), T_(";"), T_("; "), T_("?"), T_("??"), T_("???"), T_("a?"), T_("a??"), T_("a?c"), T_("?a"), T_("a*?"), T_("a?*"), T_("a*b"), T_("a.*"), T_("a.?"), T_("*."), T_("*.b?"), T_("a;"), T_(";a"), T_("b;;c"), T_("b; ;c"), T_("a ;b"), T_("b;c"), T_("b; a"), T_("*.*"), T_("*.*;b"), T_("b;*.*"), T_("b; *.*"), T_("*.* "), T_("*.*b"), T_(" *.*"), T_("*ab"), T_("*;"), T_("  a"), T_("*a*b*"), T_("?.?"), T_("**"), T_("***"), T_("*?*?"),
        T_("?."), T_("?.a"), T_("?.*"), T_("?.??"), T_("??.?"), T_("a?."), T_("a?.b"), T_("a?.?"), T_("a??.?"), T_("?*"), T_("?**"), T_("*?"), T_("*.?"), T_("*.??"), T_("?;x"), T_("?.;x"), T_("??;x"), T_("*.*?"), T_("*.**"), T_("**.*"), T_("*.*;"), T_("x;*.*"), T_("*;x"), T_("*x"), T_(". "), T_("a.?.?"), T_("?.?.?"), T_("? "),
        T_("a*.*"), T_("?*.*"), T_("a*.?"), T_("*a*.?"), T_("*a?.*b"), T_("*a*.*"), T_("*a.*"), T_("*b.*"), T_("*?.*"), T_("*?.?"), T_("*.*.*"), T_("a*a"), T_("a*a*"), T_("*1*"), T_("*1?"), T_("a*??"), T_("*.b"), T_("*.b*"), T_("a*b*c"), T_("*a*.b"), T_("*. "), T_("a* "), T_("a* ;x"), T_("  a*"), T_(";;a"), T_("*.txt"), T_("*.TXT"), T_("*.doc;*.txt"), T_("*.doc; *.txt"), T_("a;b"), T_(".*")};
    for (int s = 0; s < ARRAYSIZE(specs); s++) {
        int n = 0;
        while (specs[s][n]) n++;
        printf("pattern"), SHOW(specs[s], n), printf(":");
        for (int f = 0; f < ARRAYSIZE(files); f++) {
            printf(" ");
            for (int i = 0; i < 4; i++) {
                HRESULT r = pPathMatchSpecEx(files[f], specs[s], flags[i]);
                if (r == S_OK || r == S_FALSE) printf("%d", r == S_OK);
                else printf("(%lx)", r);
            }
            printf("/%d", pPathMatchSpec(files[f], specs[s]));
        }
        printf("\n");
    }
    static const DWORD others[] = {2, 3, 4, 0x20000, 0x10002, 0x80000000, 0xFFFFFFFF};
    for (int i = 0; i < ARRAYSIZE(others); i++) printf("flags %lx:", others[i]), ASK(pPathMatchSpecEx(T_("a"), T_("a"), others[i])), ASK(pPathMatchSpecEx(T_("a"), T_("b;a"), others[i])), ASK(pPathMatchSpecEx(T_("a"), T_(" a"), others[i])), printf("\n");
    for (int i = 0; i < 4; i++) printf("no text, flags %lx:", flags[i]), ASK(pPathMatchSpecEx(NULL, T_("*"), flags[i])), ASK(pPathMatchSpecEx(T_("a"), NULL, flags[i])), ASK(pPathMatchSpecEx(NULL, NULL, flags[i])), ASK(pPathMatchSpecEx(BAD, T_("*"), flags[i])), ASK(pPathMatchSpecEx(T_("a"), BAD, flags[i])), printf("\n");
}

/// Counted searches and comparisons of texts that are none.
static void NAME(searches)(void) {
    FT(int, StrCmpI, (const T *, const T *));
    FT(int, StrCmpN, (const T *, const T *, int));
    FT(int, StrCmpNI, (const T *, const T *, int));
#if WIDE
    F(WCHAR *, StrStrNW, (const WCHAR *, const WCHAR *, UINT));
    F(WCHAR *, StrStrNIW, (const WCHAR *, const WCHAR *, UINT));
    F(int, StrCmpW, (const WCHAR *, const WCHAR *));
    static const WCHAR in[] = L"The green green field";
    static const WCHAR *const of[] = {L"green", L"g", L"", L"field", L"The"};
    for (int i = 0; i < 5; i++) {
        printf("search %d:", i);
        for (UINT n = 0; n < 24; n++) {
            const WCHAR *at = pStrStrNW(in, of[i], n), *any = pStrStrNIW(in, of[i], n);
            printf(" %d/%d", at ? (int)(at - in) : -1, any ? (int)(any - in) : -1);
        }
        printf("\n");
    }
    printf("compare none:"), ASK(pStrCmpW(NULL, NULL)), ASK(pStrCmpW(NULL, L"")), ASK(pStrCmpW(L"", NULL)), ASK(pStrCmpW(NULL, L"a")), ASK(pStrCmpW(L"a", NULL)), printf("\n");
#endif
    printf("compare none without case:");
    if (pStrCmpI) ASK(pStrCmpI(NULL, NULL)), ASK(pStrCmpI(NULL, T_(""))), ASK(pStrCmpI(T_(""), NULL)), ASK(pStrCmpI(T_("a"), NULL));
    printf("\ncompare none, counted:");
    for (int n = -1; n < 2; n++) ASK(pStrCmpN(NULL, NULL, n)), ASK(pStrCmpN(NULL, T_("a"), n)), ASK(pStrCmpNI(T_("a"), NULL, n)), ASK(pStrCmpNI(NULL, NULL, n));
    printf("\n");
}

/// The path that a control of each width shows, in a window that is seen or not.
static void NAME(controls)(void) {
    FT(BOOL, PathSetDlgItemPath, (HWND, int, const T *));
    static const DWORD styles[] = {0, SS_LEFTNOWORDWRAP, SS_NOPREFIX, SS_PATHELLIPSIS};
    for (int seen = 0; seen < 2; seen++) {
        HWND top = CreateWindowExW(0, L"STATIC", L"m11 probe", WS_OVERLAPPED | (seen ? WS_VISIBLE : 0), 10, 10, 500, 200, NULL, NULL, NULL, NULL);
        for (int s = 0; s < 4; s++)
            for (int width = 0; width < 320; width += 40) {
                HWND item = CreateWindowExW(0, L"STATIC", L"before", WS_CHILD | WS_VISIBLE | styles[s], 0, 0, width, 20, top, (HMENU)5, NULL, NULL);
                WCHAR text[200] = L"";
                printf("seen %d, style %lx, width %d:", seen, styles[s], width), ASK(pPathSetDlgItemPath(top, 5, T_("C:\\orchard\\fruit\\apples\\village.map")));
                GetWindowTextW(item, text, 200), units(text, lstrlenW(text)), printf(" style %lx, seen %d\n", (DWORD)GetWindowLongW(item, GWL_STYLE), IsWindowVisible(item) != 0);
                DestroyWindow(item);
            }
        printf("no control:"), ASK(pPathSetDlgItemPath(top, 6, T_("a"))), printf("\n");
        CreateWindowExW(0, L"STATIC", L"before", WS_CHILD | WS_VISIBLE, 0, 0, 100, 20, top, (HMENU)5, NULL, NULL);
        WCHAR text[60] = L"";
        printf("no path:"), ASK(pPathSetDlgItemPath(top, 5, NULL)), GetDlgItemTextW(top, 5, text, 60), units(text, lstrlenW(text)), printf("\n");
        printf("a bad path:"), ASK(pPathSetDlgItemPath(top, 5, BAD)), GetDlgItemTextW(top, 5, text, 60), units(text, lstrlenW(text)), printf("\n");
        DestroyWindow(top);
    }
    printf("no window:"), ASK(pPathSetDlgItemPath(NULL, 5, T_("a"))), ASK(pPathSetDlgItemPath(BAD, 5, T_("a"))), printf("\n");
}

/// HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE and values that are no handle where an HUSKEY belongs.
static void NAME(predefined)(void) {
    FT(LONG, SHRegEnumUSValue, (HUSKEY, DWORD, T *, DWORD *, DWORD *, void *, DWORD *, DWORD));
    FT(LONG, SHRegEnumUSKey, (HUSKEY, DWORD, T *, DWORD *, DWORD));
    FT(LONG, SHRegQueryInfoUSKey, (HUSKEY, DWORD *, DWORD *, DWORD *, DWORD *, DWORD));
    FT(LONG, SHRegWriteUSValue, (HUSKEY, const T *, DWORD, const void *, DWORD, DWORD));
    FT(LONG, SHRegQueryUSValue, (HUSKEY, const T *, DWORD *, void *, DWORD *, BOOL, void *, DWORD));
    FT(LONG, SHRegDeleteEmptyUSKey, (HUSKEY, const T *, DWORD));
    LONG(WINAPI * pSHRegCloseUSKey)(HUSKEY) = (void *)GetProcAddress(shl, "SHRegCloseUSKey");
    static const HKEY roots[] = {HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_CLASSES_ROOT, NULL};
    for (int i = 0; i < 4; i++) {
        T name[40], data[20];
        DWORD n = 40, kind = 77, size = sizeof data, a = 77, b = 77, c = 77, d = 77;
        printf("root %d: value", i), ASK(pSHRegEnumUSValue((HUSKEY)roots[i], 100000, name, &n, &kind, data, &size, 0));
        n = 40, printf("; key"), ASK(pSHRegEnumUSKey((HUSKEY)roots[i], 100000, name, &n, 0));
        printf("; info"), ASK(pSHRegQueryInfoUSKey((HUSKEY)roots[i], &a, &b, &c, &d, 0)), printf(a == 77 ? " untouched" : " written");
        size = sizeof data, printf("; query"), ASK(pSHRegQueryUSValue((HUSKEY)roots[i], T_("m11 none"), &kind, data, &size, FALSE, NULL, 0));
        printf("; write"), ASK(pSHRegWriteUSValue((HUSKEY)roots[i], T_("m11 none"), REG_SZ, T_("x"), 2 * sizeof(T), 2));
        printf("; delete"), ASK(pSHRegDeleteEmptyUSKey((HUSKEY)roots[i], T_("m11 none"), 0));
        printf("; close"), ASK(pSHRegCloseUSKey((HUSKEY)roots[i])), printf("\n");
    }
    RegDeleteValueW(HKEY_CURRENT_USER, L"m11 none"), RegDeleteValueW(HKEY_LOCAL_MACHINE, L"m11 none"), RegDeleteValueA(HKEY_CLASSES_ROOT, "m11 none");
}
#endif
