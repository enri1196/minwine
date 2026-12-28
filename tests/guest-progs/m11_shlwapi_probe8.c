// level: crt
// link: advapi32 ole32 user32 gdi32
// cflags: -fms-extensions
//
// The questions that run C46 leaves open (D1467): what a user-specific key does with a root that it
// lacks, by the rights it was made with; the path in a control that has a font; how long a list in
// a stream may be; association strings of a registered program, of a class without a verb and by a
// key; the title of a box with an owner; and boxes that are closed. It only prints.
#include "m11_shlwapi_ask.h"
#include <shlguid.h>

#define KEY L"Software\\m11-shlwapi-probe8"
static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}
static void clean(void) {
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, KEY), RegDeleteKeyW(HKEY_CURRENT_USER, KEY);
}
static void there(void) {
    static const HKEY roots[] = {HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    for (int i = 0; i < 2; i++) {
        HKEY k;
        LONG r = RegOpenKeyExW(roots[i], KEY, 0, KEY_READ, &k);
        DWORD values = 77;
        if (!r) RegQueryInfoKeyW(k, NULL, NULL, NULL, NULL, NULL, NULL, &values, NULL, NULL, NULL, NULL), RegCloseKey(k);
        printf(r ? " none" : " %lu", values);
    }
}

/// A handle made with one root, a write to the other, and what the handle then says of each.
static void new_keys(void) {
    F(LONG, SHRegCreateUSKeyW, (LPCWSTR, REGSAM, HUSKEY, HUSKEY *, DWORD));
    F(LONG, SHRegOpenUSKeyW, (LPCWSTR, REGSAM, HUSKEY, HUSKEY *, BOOL));
    F(LONG, SHRegCloseUSKey, (HUSKEY));
    F(LONG, SHRegQueryInfoUSKeyW, (HUSKEY, DWORD *, DWORD *, DWORD *, DWORD *, DWORD));
    F(LONG, SHRegQueryUSValueW, (HUSKEY, LPCWSTR, DWORD *, void *, DWORD *, BOOL, void *, DWORD));
    F(LONG, SHRegWriteUSValueW, (HUSKEY, LPCWSTR, DWORD, void *, DWORD, DWORD));
    static const DWORD rights[] = {KEY_READ, KEY_QUERY_VALUE, KEY_READ | KEY_SET_VALUE, KEY_SET_VALUE, KEY_WRITE, KEY_ALL_ACCESS, MAXIMUM_ALLOWED};
    for (int i = 0; i < ARRAYSIZE(rights); i++)
        for (int r = 0; r < 2; r++)
            for (int opened = 0; opened < 2; opened++) {
                DWORD has = r ? SHREGSET_FORCE_HKLM : SHREGSET_FORCE_HKCU, lacks = r ? SHREGSET_FORCE_HKCU : SHREGSET_FORCE_HKLM;
                HUSKEY key = NULL;
                HKEY k;
                clean();
                printf("%s with %lx for the %s:", opened ? "opened" : "made", rights[i], r ? "machine" : "user");
                if (opened) RegCreateKeyExW(r ? HKEY_LOCAL_MACHINE : HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_READ, NULL, &k, NULL), RegCloseKey(k), ASK(pSHRegOpenUSKeyW(KEY, rights[i], NULL, &key, FALSE));
                else ASK(pSHRegCreateUSKeyW(KEY, rights[i], NULL, &key, has));
                if (!key) {
                    printf(" no key\n");
                    continue;
                }
                DWORD had = handles();
                for (int turn = 0; turn < 4; turn++) {
                    DWORD user = 77, machine = 77, kind = 77, size = 20;
                    WCHAR data[10], name[8];
                    printf("\n  after %d: info", turn), ASK(pSHRegQueryInfoUSKeyW(key, NULL, NULL, &user, NULL, SHREGENUM_HKCU)), printf(" %lu", user);
                    ASK(pSHRegQueryInfoUSKeyW(key, NULL, NULL, &machine, NULL, SHREGENUM_HKLM)), printf(" %lu; value", machine);
                    ASK(pSHRegQueryUSValueW(key, L"v0", &kind, data, &size, FALSE, NULL, 0)), size = 20, ASK(pSHRegQueryUSValueW(key, L"v0", &kind, data, &size, TRUE, NULL, 0));
                    printf("; there"), there(), printf("; handles %+ld", (long)(handles() - had));
                    if (turn == 3) break;
                    wsprintfW(name, L"v%d", turn);
                    printf("; write"), ASK(pSHRegWriteUSValueW(key, name, REG_SZ, L"x", 4, turn == 2 ? has : lacks));
                }
                printf("\n  close"), ASK(pSHRegCloseUSKey(key)), printf(" handles %+ld\n", (long)(handles() - had));
            }
    clean();
}

// ------------------------------------------------------------------------ the path in a control

static void fonts(void) {
    F(BOOL, PathSetDlgItemPathW, (HWND, int, const WCHAR *));
    F(BOOL, PathSetDlgItemPathA, (HWND, int, const char *));
    F(BOOL, PathCompactPathW, (HDC, WCHAR *, UINT));
    static const struct { const char *what; int stock; } of[] = {{"none", -1}, {"the default one", DEFAULT_GUI_FONT}, {"the system's", SYSTEM_FONT}, {"a fixed one", ANSI_FIXED_FONT}};
    static const WCHAR path[] = L"C:\\orchard\\fruit\\apples\\village.map";
    for (int f = 0; f < ARRAYSIZE(of); f++)
        for (int seen = 0; seen < 2; seen++) {
            HWND top = CreateWindowExW(0, L"STATIC", L"m11 probe", WS_OVERLAPPED | (seen ? WS_VISIBLE : 0), 10, 10, 500, 200, NULL, NULL, NULL, NULL);
            HGDIOBJ font = of[f].stock < 0 ? NULL : GetStockObject(of[f].stock);
            for (int width = 0; width < 400; width += 30) {
                HWND item = CreateWindowExW(0, L"STATIC", L"before", WS_CHILD | WS_VISIBLE, 0, 0, width, 20, top, (HMENU)5, NULL, NULL);
                if (font) SendMessageW(item, WM_SETFONT, (WPARAM)font, FALSE);
                WCHAR text[300] = L"", bytes_[300] = L"", want[300];
                BOOL w = pPathSetDlgItemPathW(top, 5, path);
                GetWindowTextW(item, text, 300);
                BOOL a = pPathSetDlgItemPathA(top, 5, "C:\\orchard\\fruit\\apples\\village.map");
                GetWindowTextW(item, bytes_, 300);
                HDC dc = GetDC(item);
                if (font) SelectObject(dc, font);
                lstrcpyW(want, path), pPathCompactPathW(dc, want, width);
                ReleaseDC(item, dc), DestroyWindow(item);
                // The widths of the letters are the machine's: only what the text is like.
                printf("font %s, seen %d, width %d: %d %d %s, %s, in bytes %s\n", of[f].what, seen, width, w, a, lstrcmpW(text, path) ? "shorter" : "whole", lstrcmpW(text, want) ? "not as PathCompactPath's" : "as PathCompactPath's", lstrcmpW(text, bytes_) ? "another" : "the same");
            }
            DestroyWindow(top);
        }
}

/// One item and the end, in as many bytes as the number before them says.
static void lengths(void) {
    F(HRESULT, IStream_ReadPidl, (IStream *, void **));
    static const DWORD sizes[] = {0xC002, 0xF000, 0xFFF0, 0xFFFC, 0xFFFD, 0xFFFE, 0xFFFF, 0x10000, 0x10001, 0x10002};
    for (int i = 0; i < ARRAYSIZE(sizes); i++) {
        BYTE *list = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizes[i] + 4);
        *(DWORD *)list = sizes[i], *(USHORT *)(list + 4) = (USHORT)min(sizes[i] - 2, 0xFFFF);
        IStream *s = NULL;
        CreateStreamOnHGlobal(NULL, TRUE, &s);
        s->lpVtbl->Write(s, list, sizes[i] + 4, NULL);
        LARGE_INTEGER start = {0};
        ULARGE_INTEGER at;
        s->lpVtbl->Seek(s, start, STREAM_SEEK_SET, NULL);
        void *back = BAD;
        printf("a list in %lx bytes:", sizes[i]), ASK(pIStream_ReadPidl(s, &back)), printf(back == BAD ? " untouched" : back ? " a list" : " NULL");
        s->lpVtbl->Seek(s, start, STREAM_SEEK_CUR, &at), printf(" up to %lx\n", (DWORD)at.QuadPart);
        if (back && back != BAD) CoTaskMemFree(back);
        s->lpVtbl->Release(s), HeapFree(GetProcessHeap(), 0, list);
    }
}

// ---------------------------------------------------------------------------- the associations

#define CLASSES L"Software\\Classes\\"
#define ID L"{A9B1C2D3-0117-4A5B-8C6D-000000000008}"
static const WCHAR *const made[] = {L".m11icon", L"m11icon.class", L".m11mute", L"m11mute.class", L".m11self", L"m11self", L".m11own", L"m11own.class", L"m11umlaut.class", L"CLSID\\" ID, L"Applications\\regsvr32.exe", L"Applications\\m11look.exe"};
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
static void ask_string(DWORD flags, DWORD what, const WCHAR *name, const WCHAR *extra) {
    F(HRESULT, AssocQueryStringW, (DWORD, DWORD, const WCHAR *, const WCHAR *, WCHAR *, DWORD *));
    WCHAR b[600] = L"~~";
    DWORD n = 600;
    printf("flags %lx, string %lu of %ls%s%ls:", flags, what, name, extra ? " by " : "", extra ? extra : L"");
    ASK(pAssocQueryStringW(flags, what, name, extra, b, &n));
    printf(" %lu", n), units(b, lstrlenW(b)), printf("\n");
}

#define PROGRAM L"C:\\Windows\\System32\\regsvr32.exe"
static void strings(void) {
    unput();
    // A program with a key of its own, without an icon and then with one.
    put(L".m11icon", NULL, L"m11icon.class");
    put(L"m11icon.class", NULL, L"A class");
    put(L"m11icon.class\\shell\\open\\command", NULL, PROGRAM L" %1");
    put(L"m11icon.class\\shell\\lost\\command", NULL, L"C:\\m11\\none.exe %1");
    for (int i = 0; i < 4; i++) {
        if (i == 1) put(L"Applications\\regsvr32.exe", L"FriendlyAppName", L"Its own name");
        if (i == 2) put(L"Applications\\regsvr32.exe\\shell\\open\\command", NULL, PROGRAM);
        if (i == 3) put(L"Applications\\regsvr32.exe\\DefaultIcon", NULL, L"C:\\m11\\icon.dll,4");
        printf("the program's key %d:\n", i);
        static const DWORD whats[] = {4, 15, 21, 23};
        for (int w = 0; w < 4; w++) ask_string(0, whats[w], L".m11icon", NULL), ask_string(0, whats[w], L".m11icon", L"open"), ask_string(0, whats[w], L".m11icon", L"lost"), ask_string(0, whats[w], L"m11icon.class", NULL);
        ask_string(2, 15, L"regsvr32.exe", NULL), ask_string(2, 4, L"regsvr32.exe", NULL), ask_string(2, 2, L"regsvr32.exe", NULL);
    }
    // A class without a verb, a file whose key has only a verb, a class without anything.
    put(L".m11mute", NULL, L"m11mute.class");
    put(L"m11mute.class", NULL, L"A class without a verb");
    put(L".m11self\\shell\\open\\command", NULL, PROGRAM L" %1");
    put(L"CLSID\\" ID L"\\shell\\open\\command", NULL, PROGRAM L" %1");
    put(L"Applications\\m11look.exe\\shell\\open\\command", NULL, PROGRAM L" %1");
    static const struct { DWORD flags; const WCHAR *name, *extra; } of[] = {{0, L".m11mute", NULL}, {0x400, L".m11mute", NULL}, {0, L"m11mute.class", NULL}, {0, L".m11self", NULL}, {0x400, L".m11self", NULL}, {0, L".m11self", L"open"}, {0, L".m11self", L"none"}, {0, L".m11icon", L"none"}, {0, L"m11icon.class", L"none"}, {0, L".m11none", L"none"}, {0x400, L".m11none", NULL}, {0, ID, NULL}, {2, L"m11look.exe", NULL}, {2, L"m11none.exe", NULL}};
    static const DWORD whats[] = {1, 3, 9, 10, 11, 14, 15, 19, 20, 21};
    for (int i = 0; i < ARRAYSIZE(of); i++)
        for (int w = 0; w < ARRAYSIZE(whats); w++) ask_string(of[i].flags, whats[w], of[i].name, of[i].extra);
    // The program is this one, which has no version information.
    WCHAR self[MAX_PATH], command[MAX_PATH + 10];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(command, L"\"%s\" %%1", self);
    put(L".m11own", NULL, L"m11own.class"), put(L"m11own.class\\shell\\open\\command", NULL, command);
    ask_string(0, 4, L".m11own", NULL), ask_string(0, 9, L".m11own", NULL), ask_string(0, 22, L".m11own", NULL);
}

static void keys(void) {
    F(HRESULT, AssocQueryStringByKeyW, (DWORD, DWORD, HKEY, const WCHAR *, WCHAR *, DWORD *));
    F(HRESULT, AssocQueryStringA, (DWORD, DWORD, const char *, const char *, char *, DWORD *));
    F(HRESULT, AssocQueryKeyW, (DWORD, DWORD, const WCHAR *, const WCHAR *, HKEY *));
    F(HRESULT, AssocCreate, (CLSID, REFIID, void **));
    static const WCHAR *const classes[] = {L"m11icon.class", L"m11mute.class"};
    for (int c = 0; c < 2; c++) {
        HKEY key = NULL;
        WCHAR full[100] = CLASSES, w[300];
        RegOpenKeyExW(HKEY_CURRENT_USER, lstrcatW(full, classes[c]), 0, KEY_READ, &key);
        for (DWORD what = 1; what < 24; what++) {
            DWORD n = 300;
            lstrcpyW(w, L"~");
            printf("string %lu by the key of %ls:", what, classes[c]), ASK(pAssocQueryStringByKeyW(0, what, key, NULL, w, &n)), printf(" %lu", n), units(w, lstrlenW(w)), printf("\n");
        }
        RegCloseKey(key);
    }
    static const struct { DWORD flags; const WCHAR *name; } of[] = {{0, L"m11none.class"}, {0, L"m11mute.class"}, {0, L".m11mute"}, {2, L"m11none.exe"}, {2, L"m11look.exe"}, {0, L"{A9B1C2D3-0117-4A5B-8C6D-000000000009}"}, {0, ID}};
    for (int i = 0; i < ARRAYSIZE(of); i++) {
        printf("keys of %ls, flags %lx:", of[i].name, of[i].flags);
        for (DWORD what = 1; what < 5; what++) {
            HKEY k = BAD;
            ASK(pAssocQueryKeyW(of[i].flags, what, of[i].name, NULL, &k)), printf(k == BAD ? " untouched;" : k ? " a key;" : " NULL;");
            if (k && k != BAD) RegCloseKey(k);
        }
        printf("\n");
    }
    // A text whose bytes are not as many as its units.
    put(L"m11umlaut.class", NULL, L"\x00C4pfel \x4E00 und");
    for (DWORD room = 0; room < 16; room++) {
        char a[40];
        DWORD n = room;
        printf("letters in %lu:", room), ASK(pAssocQueryStringA(0, 3, "m11umlaut.class", NULL, NULL, &n)), printf(" %lu", n);
        memset(a, '~', 40), n = room, ASK(pAssocQueryStringA(0, 3, "m11umlaut.class", NULL, a, &n)), printf(" %lu", n), bytes(a, 16), printf("\n");
    }
    IQueryAssociations *q = NULL;
    pAssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&q);
    put(L"m11icon.class", L"Value", L"some text");
    printf("object:"), ASK(q->lpVtbl->Init(q, 0, L".m11icon", NULL, NULL)), printf("\n");
    for (DWORD room = 0; room < 28; room += room < 4 ? 1 : 4) {
        WCHAR w[20];
        DWORD n = room;
        memset(w, '~', sizeof w), printf("value in %lu:", room), ASK(q->lpVtbl->GetData(q, 0, 6, L"Value", w, &n)), printf(" %lu", n), hex(w, 24), printf("\n");
    }
    q->lpVtbl->Release(q);
    unput();
}

// ---------------------------------------------------------------------------------- the boxes

static volatile LONG press, asked, close_first, stayed;
static WCHAR title[100];
static BOOL CALLBACK ours(HWND w, LPARAM found) {
    DWORD pid;
    WCHAR name[60];
    GetWindowThreadProcessId(w, &pid);
    if (pid != GetCurrentProcessId() || !IsWindowVisible(w) || !GetClassNameW(w, name, 60) || lstrcmpW(name, L"#32770")) return TRUE;
    *(HWND *)found = w;
    return FALSE;
}
/// Close each box, press the button that is wanted when it stays, and end a program whose box
/// stays then too.
static DWORD WINAPI closer(void *data) {
    (void)data;
    for (int same = 0, last = 0; asked >= 0; Sleep(100)) {
        if (asked != last) last = asked, same = 0;
        if (last && ++same > 150) {
            printf(" !! the box stays\nend\n");
            ExitProcess(1);
        }
        HWND w = NULL;
        EnumWindows(ours, (LPARAM)&w);
        if (!w || same < 8) continue;
        GetWindowTextW(w, title, 100);
        if (close_first && same < 25) {
            if (same == 8) PostMessageW(w, WM_CLOSE, 0, 0);
            continue;
        }
        stayed = close_first;
        PostMessageW(w, WM_USER + 102, press, 0), PostMessageW(w, WM_COMMAND, press, 0);
    }
    return 0;
}
#define BOX(what, button, first, call) press = button, close_first = first, stayed = 0, title[0] = 0, asked++, printf("%s:", what), ASK(call), units(title, lstrlenW(title)), printf(stayed ? " not closed\n" : "\n")
static void boxes(void) {
    F(int, SHMessageBoxCheckW, (HWND, LPCWSTR, LPCWSTR, UINT, int, LPCWSTR));
    typedef int(__cdecl * box_w)(HINSTANCE, HWND, LPCWSTR, LPCWSTR, UINT, ...);
    typedef int(__cdecl * box_a)(HINSTANCE, HWND, LPCSTR, LPCSTR, UINT, ...);
    box_w bw = (box_w)(void *)GetProcAddress(shl, "ShellMessageBoxW");
    box_a ba = (box_a)(void *)GetProcAddress(shl, "ShellMessageBoxA");
    HANDLE t = CreateThread(NULL, 0, closer, NULL, 0, NULL);
    static const struct { const char *what; UINT type; int button; } of[] = {{"ok", MB_OK, IDOK}, {"ok and cancel", MB_OKCANCEL, IDOK}, {"abort, retry, ignore", MB_ABORTRETRYIGNORE, IDRETRY}, {"yes, no, cancel", MB_YESNOCANCEL, IDYES}, {"yes and no", MB_YESNO, IDNO}, {"retry and cancel", MB_RETRYCANCEL, IDRETRY}, {"cancel, try, continue", MB_CANCELTRYCONTINUE, IDTRYAGAIN}, {"another icon", MB_OKCANCEL | 0x50, IDOK}, {"the last icon", MB_OKCANCEL | 0xF0, IDOK}};
    for (int i = 0; i < ARRAYSIZE(of); i++) BOX(of[i].what, of[i].button, 1, pSHMessageBoxCheckW(NULL, L"text", L"title", of[i].type, 5, L"m11 shlwapi probe"));
    HWND named = CreateWindowExW(0, L"STATIC", L"the owner's title", WS_OVERLAPPED | WS_VISIBLE, 10, 10, 300, 200, NULL, NULL, NULL, NULL);
    HWND bare = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPED | WS_VISIBLE, 10, 10, 300, 200, NULL, NULL, NULL, NULL);
    HWND item = CreateWindowExW(0, L"STATIC", L"the item's title", WS_CHILD | WS_VISIBLE, 0, 0, 100, 20, named, NULL, NULL, NULL);
    BOX("of an owner", IDNO, 0, bw(NULL, named, L"text", NULL, MB_YESNO));
    BOX("of an owner, bytes", IDNO, 0, ba(NULL, named, "text", NULL, MB_YESNO));
    BOX("of an owner, an empty title", IDNO, 0, bw(NULL, named, L"text", L"", MB_YESNO));
    BOX("of an owner, a title", IDNO, 0, bw(NULL, named, L"text", L"its title", MB_YESNO));
    BOX("of an owner, a string that is none", IDNO, 0, bw(NULL, named, L"text", MAKEINTRESOURCEW(77), MB_YESNO));
    BOX("of an owner without a title", IDNO, 0, bw(NULL, bare, L"text", NULL, MB_YESNO));
    BOX("of a child", IDNO, 0, bw(NULL, item, L"text", NULL, MB_YESNO));
    BOX("of no owner", IDNO, 0, bw(NULL, NULL, L"text", NULL, MB_YESNO));
    BOX("a checked box of an owner", IDNO, 0, pSHMessageBoxCheckW(named, L"text", NULL, MB_YESNO, 5, L"m11 shlwapi probe"));
    asked = -1;
    WaitForSingleObject(t, INFINITE), CloseHandle(t);
    DestroyWindow(named), DestroyWindow(bare);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    CoInitialize(NULL);
    PART(new_keys);
    PART(fonts);
    PART(lengths);
    PART(strings), PART(keys);
    unput();
    PART(boxes);
    CoUninitialize();
    printf("end\n");
    return 0;
}
