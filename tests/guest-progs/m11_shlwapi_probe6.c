// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// The questions that the runs C41 to C44 leave open (D1467): association objects, commands
// whose program is there, class IDs and whole addresses; the machine's root of a key of both;
// how hours of today are counted; more ends of patterns; the formats with a counted text; and
// what the message boxes answer. It only prints.
#ifndef WIDE
#include "m11_shlwapi_ask.h"
#include <shlguid.h>

#define WIDE 0
#include "m11_shlwapi_probe6.c"
#undef WIDE
#define WIDE 1
#include "m11_shlwapi_probe6.c"
#undef WIDE

#define CLASSES L"Software\\Classes\\"
static void put_as(const WCHAR *path, const WCHAR *name, DWORD kind, const WCHAR *text) {
    WCHAR full[200] = CLASSES;
    lstrcatW(full, path);
    RegSetKeyValueW(HKEY_CURRENT_USER, full, name, kind, text, 2 * lstrlenW(text) + 2);
}
static void put(const WCHAR *path, const WCHAR *name, const WCHAR *text) { put_as(path, name, REG_SZ, text); }
static const WCHAR *const made[] = {L".m11fruit", L"m11fruit.apple", L"m11fruit.base", L".m11cmd", L"m11.cmd", L".m11plain", L"m11scheme", L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000001}", L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000002}", L".m11list", L"m11.list", L".m11first", L"m11.first", L".m11open", L"m11.open", L"Applications\\m11run.exe", L"Applications\\cmd.exe"};
static void unput(void) {
    for (int i = 0; i < ARRAYSIZE(made); i++) {
        WCHAR full[200] = CLASSES;
        lstrcatW(full, made[i]);
        RegDeleteTreeW(HKEY_CURRENT_USER, full);
    }
}
static const WCHAR *const verbs[][2] = {
    {L"quoted", L"\"%SystemRoot%\\System32\\cmd.exe\" /c \"%1\""},
    {L"plain", L"C:\\Windows\\System32\\cmd.exe /c %1"},
    {L"bare", L"cmd.exe /c %1"},
    {L"short", L"cmd /c %1"},
    {L"dll", L"rundll32.exe C:\\Windows\\System32\\shell32.dll,Control_RunDLL %1"},
    {L"dllbare", L"rundll32.exe shell32.dll,Control_RunDLL %1"},
    {L"dllquoted", L"\"C:\\Windows\\System32\\rundll32.exe\" \"C:\\Windows\\System32\\shell32.dll\",Control_RunDLL %1"},
    {L"dllnone", L"C:\\Windows\\System32\\rundll32.exe"},
    {L"missing", L"\"C:\\m11\\none.exe\" %1"},
    {L"spaces", L"C:\\m11 orchard\\press.exe %1"},
    {L"empty", L""},
};
static void orchard(void) {
    unput();
    put(L".m11fruit", NULL, L"m11fruit.apple");
    put(L".m11fruit", L"Content Type", L"text/x-orchard");
    put(L"m11fruit.apple", NULL, L"An apple");
    put(L"m11fruit.apple", L"BaseClass", L"m11fruit.base");
    put(L"m11fruit.apple\\shell\\open\\command", NULL, L"\"C:\\m11 orchard\\press.exe\" \"%1\"");
    put(L"m11fruit.base", NULL, L"The base");
    put(L"m11fruit.base", L"NoOpen", L"The base's");
    put(L"m11fruit.base\\DefaultIcon", NULL, L"C:\\m11\\base.dll,4");
    put(L"m11fruit.base\\shell\\weigh\\command", NULL, L"C:\\m11\\scale.exe");
    put(L".m11plain\\shell\\open\\command", NULL, L"C:\\m11\\plain.exe");
    put(L".m11cmd", NULL, L"m11.cmd");
    put(L"m11.cmd", NULL, L"A list of commands");
    put(L"m11.cmd", L"FriendlyTypeName", L"A friendly name");
    put(L"m11.cmd", L"AppUserModelID", L"M11.App");
    for (int i = 0; i < ARRAYSIZE(verbs); i++) {
        WCHAR key[100];
        wsprintfW(key, L"m11.cmd\\shell\\%s\\command", verbs[i][0]);
        put_as(key, NULL, i ? REG_SZ : REG_EXPAND_SZ, verbs[i][1]);
    }
    put(L"m11.cmd\\shell\\plain", NULL, L"&Run it");
    put(L"m11.cmd\\shell\\plain", L"FriendlyAppName", L"The verb's program");
    put(L"m11.cmd\\shell\\plain\\ddeexec", NULL, L"[run]");
    put(L"m11.cmd\\shell\\plain\\ddeexec\\ifexec", NULL, L"[if]");
    put(L"m11.cmd\\shell\\plain\\ddeexec\\application", NULL, L"m11app");
    put(L"m11.cmd\\shell\\plain\\ddeexec\\topic", NULL, L"m11topic");
    put(L"m11.cmd\\shell\\plain\\command", L"DelegateExecute", L"{A9B1C2D3-0017-4A5B-8C6D-000000000018}");
    put(L"m11.cmd\\shell\\plain\\DropTarget", L"CLSID", L"{A9B1C2D3-0017-4A5B-8C6D-000000000017}");
    put(L"m11.cmd\\ShellNew", L"NullFile", L"new");
    put(L"m11.cmd\\ShellNew", NULL, L"the default");
    put(L"m11scheme", L"URL Protocol", L"");
    put(L"m11scheme\\shell\\open\\command", NULL, L"C:\\Windows\\System32\\cmd.exe %1");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000001}", NULL, L"The class");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000001}\\ProgID", NULL, L"m11.cmd");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000001}\\DefaultIcon", NULL, L"C:\\m11\\class.dll,1");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000002}", NULL, L"Without a name");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000002}\\DefaultIcon", NULL, L"C:\\m11\\class.dll,2");
    put(L"CLSID\\{A9B1C2D3-0117-4A5B-8C6D-000000000002}\\shell\\open\\command", NULL, L"C:\\m11\\class.exe");
    // The verb that a class has when none is asked for.
    put(L".m11list", NULL, L"m11.list");
    put(L"m11.list\\shell", NULL, L"none, slice , open");
    put(L"m11.list\\shell\\open\\command", NULL, L"open");
    put(L"m11.list\\shell\\slice\\command", NULL, L"slice");
    put(L".m11first", NULL, L"m11.first");
    put(L"m11.first\\shell\\zeta\\command", NULL, L"zeta");
    put(L"m11.first\\shell\\beta\\command", NULL, L"beta");
    put(L".m11open", NULL, L"m11.open");
    put(L"m11.open\\shell\\alpha\\command", NULL, L"alpha");
    put(L"m11.open\\shell\\open\\command", NULL, L"open");
    put(L"Applications\\m11run.exe", L"FriendlyAppName", L"The cider press");
    put(L"Applications\\m11run.exe\\shell\\open\\command", NULL, L"C:\\Windows\\System32\\cmd.exe");
    put(L"Applications\\cmd.exe", L"FriendlyAppName", L"Our own console");
}

static void ask_string(DWORD flags, DWORD what, const WCHAR *name, const WCHAR *extra) {
    F(HRESULT, AssocQueryStringW, (DWORD, DWORD, const WCHAR *, const WCHAR *, WCHAR *, DWORD *));
    WCHAR b[600] = L"~~";
    DWORD n = 600;
    printf("flags %lx, string %lu of %ls%s%ls:", flags, what, name, extra ? " by " : "", extra ? extra : L"");
    ASK(pAssocQueryStringW(flags, what, name, extra, b, &n));
    printf(" %lu", n), units(b, lstrlenW(b)), printf("\n");
}

static void strings(void) {
    static const DWORD whats[] = {1, 2, 4, 9, 22, 23};
    for (int v = 0; v < ARRAYSIZE(verbs); v++)
        for (int i = 0; i < 6; i++) ask_string(0, whats[i], L".m11cmd", verbs[v][0]);
    for (int v = 0; v < ARRAYSIZE(verbs); v++) ask_string(0x80, 2, L".m11cmd", verbs[v][0]), ask_string(0x40, 2, L".m11cmd", verbs[v][0]), ask_string(0x40, 1, L".m11cmd", verbs[v][0]);
    for (DWORD what = 1; what < 24; what++)
        if (what != 22) ask_string(0, what, L".m11cmd", L"plain");
    for (DWORD what = 3; what < 22; what++) ask_string(0, what, L".m11cmd", NULL);
    ask_string(0, 6, L".m11cmd", L"NullFile"), ask_string(0, 6, L".m11cmd", L""), ask_string(0, 6, L".m11cmd", L"none");
    ask_string(0, 3, L".m11fruit", NULL), ask_string(0, 5, L".m11fruit", NULL), ask_string(0, 15, L".m11fruit", NULL), ask_string(0x200, 15, L".m11fruit", NULL), ask_string(0, 1, L".m11fruit", L"weigh"), ask_string(0, 1, L"m11fruit.base", L"weigh"), ask_string(0, 3, L"m11fruit.apple", NULL), ask_string(0, 14, L"m11fruit.apple", NULL), ask_string(0, 20, L"m11fruit.apple", NULL);
    static const WCHAR *const names[] = {L"{A9B1C2D3-0117-4A5B-8C6D-000000000001}", L"{A9B1C2D3-0117-4A5B-8C6D-000000000002}", L"{A9B1C2D3-0117-4A5B-8C6D-000000000003}"};
    static const DWORD of[] = {1, 3, 15, 20};
    for (int c = 0; c < 3; c++)
        for (int flags = 0; flags < 2; flags++)
            for (int i = 0; i < 4; i++) ask_string(flags, of[i], names[c], i ? NULL : c ? L"open" : L"plain");
    ask_string(0, 1, L".m11list", NULL), ask_string(0, 1, L".m11first", NULL), ask_string(0, 1, L".m11open", NULL);
    static const WCHAR *const uris[] = {L"http", L"http:", L"http://example.com/", L"HTTP://example.com/", L"m11scheme", L"m11scheme:", L"m11scheme:x", L"m11scheme://a/b", L"file:///C:/a.txt", L"C:\\a.m11cmd"};
    for (int i = 0; i < 10; i++) {
        // The browser of the machine is no answer of the function: only whether there is one.
        F(HRESULT, AssocQueryStringW, (DWORD, DWORD, const WCHAR *, const WCHAR *, WCHAR *, DWORD *));
        printf("command of %ls:", uris[i]);
        for (int k = 0; k < 4; k++) {
            static const DWORD flags[] = {0, 0x1000, 0x4000, 0x5000};
            DWORD n = 0;
            ASK(pAssocQueryStringW(flags[k], 1, uris[i], NULL, NULL, &n));
        }
        printf("\n");
    }
    ask_string(0, 19, L"m11scheme", NULL), ask_string(0, 20, L"m11scheme", NULL), ask_string(0, 3, L"m11scheme", NULL);
    ask_string(2, 1, L"m11run.exe", NULL), ask_string(2, 2, L"m11run.exe", NULL), ask_string(2, 3, L"m11run.exe", NULL), ask_string(2, 4, L"m11run.exe", NULL), ask_string(2, 20, L"m11run.exe", NULL), ask_string(2, 4, L"cmd.exe", NULL), ask_string(2, 2, L"cmd.exe", NULL), ask_string(2, 1, L"C:\\Windows\\System32\\cmd.exe", NULL), ask_string(2, 2, L"C:\\Windows\\System32\\cmd.exe", NULL), ask_string(2, 4, L"C:\\Windows\\System32\\cmd.exe", NULL);
}

static void keys(void) {
    F(HRESULT, AssocQueryKeyW, (DWORD, DWORD, const WCHAR *, const WCHAR *, HKEY *));
    static const struct {
        DWORD flags;
        const WCHAR *name, *extra;
    } of[] = {{0, L".m11fruit", NULL}, {0x200, L".m11fruit", NULL}, {0, L".m11plain", NULL}, {0, L".m11cmd", L"plain"}, {0, L".m11cmd", L"bare"}, {0, L"m11scheme", NULL}, {2, L"m11run.exe", NULL}, {2, L"cmd.exe", NULL}, {0, L"{A9B1C2D3-0117-4A5B-8C6D-000000000001}", NULL}, {1, L"{A9B1C2D3-0117-4A5B-8C6D-000000000001}", NULL}, {0, L"{A9B1C2D3-0117-4A5B-8C6D-000000000002}", NULL}, {0x400, L".m11none", NULL}};
    for (int i = 0; i < ARRAYSIZE(of); i++)
        for (DWORD what = 1; what < 5; what++) {
            HKEY key = BAD;
            WCHAR b[60] = L"~", first[60] = L"~";
            DWORD n = sizeof b, m = 60;
            printf("key %lu of %ls, flags %lx:", what, of[i].name, of[i].flags), ASK(pAssocQueryKeyW(of[i].flags, what, of[i].name, of[i].extra, &key));
            if (key == BAD) printf(" untouched");
            else if (!key) printf(" NULL");
            else {
                printf(" default %ld", RegQueryValueExW(key, NULL, NULL, NULL, (BYTE *)b, &n)), units(b, lstrlenW(b));
                printf(" below %ld", RegEnumKeyExW(key, 0, first, &m, NULL, NULL, NULL, NULL)), units(first, lstrlenW(first)), RegCloseKey(key);
            }
            printf("\n");
        }
}

static HRESULT create(void **q) {
    F(HRESULT, AssocCreate, (CLSID, REFIID, void **));
    return pAssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, q);
}

static void show_command(IQueryAssociations *q) {
    WCHAR b[60] = L"~";
    DWORD n = 60;
    ASK(q->lpVtbl->GetString(q, 0, 1, NULL, b, &n)), units(b, lstrlenW(b));
}

static void objects(void) {
    IQueryAssociations *q = BAD;
    if (create((void **)&q)) return;
    WCHAR b[60] = L"~";
    DWORD n = 60;
    HKEY key = BAD;
    void *u = BAD;
    printf("counts:"), ASK(q->lpVtbl->AddRef(q)), ASK(q->lpVtbl->Release(q));
    printf("\nInit:"), ASK(q->lpVtbl->Init(q, 0, NULL, NULL, NULL)), show_command(q);
    printf("\nInit of a name:"), ASK(q->lpVtbl->Init(q, 0, L".m11fruit", NULL, NULL)), show_command(q);
    printf("\na second name:"), ASK(q->lpVtbl->Init(q, 0, L".m11plain", NULL, NULL)), show_command(q);
    printf("\na name that is none:"), ASK(q->lpVtbl->Init(q, 0x400, L".m11none", NULL, NULL)), show_command(q);
    printf("\na class that is none:"), ASK(q->lpVtbl->Init(q, 0, L"m11none", NULL, NULL)), show_command(q);
    printf("\nan empty name:"), ASK(q->lpVtbl->Init(q, 0, L"", NULL, NULL)), show_command(q);
    printf("\na bad name:"), ASK(q->lpVtbl->Init(q, 0, BAD, NULL, NULL)), show_command(q);
    RegOpenKeyExW(HKEY_CURRENT_USER, CLASSES L"m11fruit.apple", 0, KEY_READ, &key);
    printf("\na key:"), ASK(q->lpVtbl->Init(q, 0, NULL, key, NULL)), RegCloseKey(key), show_command(q);
    q->lpVtbl->Release(q), create((void **)&q);
    ASK(q->lpVtbl->Init(q, 0, L".m11cmd", NULL, NULL));
    for (int what = 0; what < 8; what++)
        for (int extra = 0; extra < 4; extra++) {
            static const WCHAR *const by[] = {NULL, L"plain", L"none", L"FriendlyTypeName"};
            memset(b, '~', sizeof b), n = sizeof b;
            printf("\ndata %d by %ls:", what, extra ? by[extra] : L"nothing"), ASK(q->lpVtbl->GetData(q, 0, what, by[extra], b, &n)), printf(" %lu", n);
            if (n < sizeof b) hex(b, n < 24 ? n : 24);
        }
    DWORD edit = 0x12345;
    RegSetKeyValueW(HKEY_CURRENT_USER, CLASSES L"m11.cmd", L"EditFlags", REG_DWORD, &edit, 4);
    for (DWORD room = 0; room < 6; room++) memset(b, '~', sizeof b), n = room, printf("\nflags in %lu:", room), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, b, &n)), printf(" %lu", n), hex(b, 6);
    n = 1, printf("\nflags of no place:"), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, NULL, &n)), printf(" %lu", n), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, NULL, NULL)), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, b, NULL)), n = 4, ASK(q->lpVtbl->GetData(q, 0, 5, NULL, BAD, &n)), printf(" %lu", n), ASK(q->lpVtbl->GetData(q, 0, 5, NULL, b, BAD));
    printf("\nstring NULL:"), ASK(q->lpVtbl->GetString(q, 0, 3, NULL, b, NULL)), n = 5, ASK(q->lpVtbl->GetString(q, 0, 3, NULL, NULL, &n)), printf(" %lu", n), ASK(q->lpVtbl->GetString(q, 0, 3, NULL, b, BAD)), n = 60, ASK(q->lpVtbl->GetString(q, 0, 3, NULL, BAD, &n));
    for (int flags = 0; flags < 0x40; flags += 0x20)
        for (DWORD room = 0; room < 18; room += room == 1 ? 14 : 1) memset(b, '~', sizeof b), n = room, printf("\nstring in %lu, flags %x:", room, flags), ASK(q->lpVtbl->GetString(q, flags, 3, NULL, b, &n)), printf(" %lu", n), units(b, 18);
    printf("\nkey NULL:"), ASK(q->lpVtbl->GetKey(q, 0, 3, NULL, NULL)), ASK(q->lpVtbl->GetKey(q, 0, 3, NULL, BAD)), key = BAD, ASK(q->lpVtbl->GetKey(q, 0, 9, NULL, &key)), printf(key == BAD ? " untouched" : key ? " written" : " NULL");
    for (int what = 0; what < 3; what++) printf("\nenum %d:", what), u = BAD, ASK(q->lpVtbl->GetEnum(q, 0, what, NULL, &IID_IEnumString, &u)), printf(u == BAD ? " untouched" : u ? " object" : " NULL");
    ASK(q->lpVtbl->GetEnum(q, 0, 0, NULL, &IID_IEnumString, NULL));
    printf("\nquery:"), u = BAD, ASK(q->lpVtbl->QueryInterface(q, &IID_IStream, &u)), printf(u == BAD ? " untouched" : u ? " object" : " NULL"), ASK(q->lpVtbl->QueryInterface(q, &IID_IUnknown, NULL)), u = BAD, ASK(q->lpVtbl->QueryInterface(q, NULL, &u)), printf(u == BAD ? " untouched" : u ? " object" : " NULL"), ASK(q->lpVtbl->QueryInterface(q, &IID_IUnknown, BAD));
    printf("\nbefore Init:"), create((void **)&q), n = 60, ASK(q->lpVtbl->GetString(q, 0, 1, NULL, b, &n)), printf(" %lu", n), key = BAD, ASK(q->lpVtbl->GetKey(q, 0, 3, NULL, &key)), printf(key == BAD ? " untouched" : key ? " written" : " NULL"), n = 60, ASK(q->lpVtbl->GetData(q, 0, 5, NULL, b, &n));
    printf("\nlast:"), ASK(q->lpVtbl->Release(q)), printf("\n");
}

static void perceived(void) {
    F(HRESULT, AssocGetPerceivedType, (const WCHAR *, PERCEIVED *, PERCEIVEDFLAG *, WCHAR **));
    PERCEIVED p;
    PERCEIVEDFLAG f;
    // The registry against the shell's own lists.
    static const WCHAR *const exts[] = {L".png", L".txt", L".mkv", L".lnk", L".exe"};
    for (int i = 0; i < 5; i++) {
        WCHAR key[100];
        lstrcpyW(key, CLASSES), lstrcatW(key, exts[i]);
        HKEY k;
        DWORD how = 0;
        RegCreateKeyExW(HKEY_CURRENT_USER, key, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, &how);
        RegSetValueExW(k, L"PerceivedType", 0, REG_SZ, (const BYTE *)L"audio", 12);
        p = 77, f = 77;
        printf("perceived %ls as audio:", exts[i]), ASK(pAssocGetPerceivedType(exts[i], &p, &f, NULL)), printf(" type %d, flags %lx\n", p, (DWORD)f);
        RegDeleteValueW(k, L"PerceivedType"), RegCloseKey(k);
        if (how == REG_CREATED_NEW_KEY) RegDeleteKeyW(HKEY_CURRENT_USER, key);
    }
}

// ---------------------------------------------------------------- message boxes

static volatile LONG press, asked;
static WCHAR box_class[60], box_title[100];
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
        GetClassNameW(w, box_class, 60), GetWindowTextW(w, box_title, 100);
        // TDM_CLICK_BUTTON, and what a plain box takes.
        PostMessageW(w, WM_USER + 102, press, 0), PostMessageW(w, WM_COMMAND, press, 0);
    }
    return 0;
}
#define BOX(what, button, call) press = button, box_class[0] = box_title[0] = 0, asked++, printf("%s:", what), ASK(call), printf(" title"), units(box_title, lstrlenW(box_title)), printf("\n")
static void boxes(void) {
    int(__cdecl * a)(HINSTANCE, HWND, const char *, const char *, UINT, ...) = (void *)GetProcAddress(shl, "ShellMessageBoxA");
    int(__cdecl * w)(HINSTANCE, HWND, const WCHAR *, const WCHAR *, UINT, ...) = (void *)GetProcAddress(shl, "ShellMessageBoxW");
    F(int, SHMessageBoxCheckW, (HWND, LPCWSTR, LPCWSTR, UINT, int, LPCWSTR));
    F(int, SHMessageBoxCheckA, (HWND, LPCSTR, LPCSTR, UINT, int, LPCSTR));
    HANDLE t = CreateThread(NULL, 0, closer, NULL, 0, NULL);
    BOX("a box", IDOK, w(NULL, NULL, L"text %1", L"title", MB_OK, L"one"));
    BOX("a box of bytes", IDOK, a(NULL, NULL, "text %1", "title %1", MB_OK, "one"));
    BOX("a box's yes", IDYES, w(NULL, NULL, L"text", L"title", MB_YESNO));
    BOX("a box's no", IDNO, w(NULL, NULL, L"text", L"title", MB_YESNO));
    BOX("a box without a title", IDOK, w(NULL, NULL, L"text", NULL, MB_OK));
    BOX("a box without a text", IDOK, w(NULL, NULL, NULL, L"title", MB_OK));
    BOX("a box of a bad text", IDOK, w(NULL, NULL, BAD, L"title", MB_OK));
    BOX("a box of a bad title", IDOK, w(NULL, NULL, L"text", BAD, MB_OK));
    BOX("a box of a string that is none", IDOK, w(GetModuleHandleW(NULL), NULL, MAKEINTRESOURCEW(77), L"title", MB_OK));
    BOX("a checked box", IDOK, pSHMessageBoxCheckW(NULL, L"text", L"title", MB_OK, 5, L"m11 shlwapi probe"));
    BOX("a checked box's no", IDNO, pSHMessageBoxCheckW(NULL, L"text", L"title", MB_YESNO, 5, L"m11 shlwapi probe"));
    BOX("a checked box of bytes", IDCANCEL, pSHMessageBoxCheckA(NULL, "text", "title", MB_OKCANCEL, 5, "m11 shlwapi probe"));
    HKEY k;
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\DontShowMeThisDialogAgain", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    RegSetValueExW(k, L"m11 shlwapi probe", 0, REG_SZ, (const BYTE *)L"no", 6);
    BOX("a box not to show", IDOK, pSHMessageBoxCheckW(NULL, L"text", L"title", MB_OK, 5, L"m11 shlwapi probe"));
    RegSetValueExW(k, L"m11 shlwapi probe", 0, REG_SZ, (const BYTE *)L"yes", 8);
    BOX("a box to show", IDOK, pSHMessageBoxCheckW(NULL, L"text", L"title", MB_OK, 5, L"m11 shlwapi probe"));
    RegDeleteValueW(k, L"m11 shlwapi probe"), RegCloseKey(k);
    BOX("a checked box without a name", IDOK, pSHMessageBoxCheckW(NULL, L"text", L"title", MB_OK, 5, NULL));
    BOX("a checked box without a title", IDOK, pSHMessageBoxCheckW(NULL, L"text", NULL, MB_OK, 5, L"m11 shlwapi probe"));
    BOX("a checked box without a text", IDOK, pSHMessageBoxCheckW(NULL, NULL, L"title", MB_OK, 5, L"m11 shlwapi probe"));
    BOX("a checked box of a bad title", IDOK, pSHMessageBoxCheckW(NULL, L"text", BAD, MB_OK, 5, L"m11 shlwapi probe"));
    BOX("a checked box of a bad text", IDOK, pSHMessageBoxCheckW(NULL, BAD, L"title", MB_OK, 5, L"m11 shlwapi probe"));
    asked = -1;
    WaitForSingleObject(t, INFINITE), CloseHandle(t);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    CoInitialize(NULL);
    PART(patternsA), PART(patternsW);
    PART(printsA), PART(printsW);
    PART(hoursA), PART(hoursW);
    PART(rootsA), PART(rootsW);
    orchard();
    PART(strings), PART(keys), PART(objects), PART(perceived);
    unput();
    PART(boxes);
    CoUninitialize();
    printf("end\n");
    return 0;
}
#else
#include "m11_shlwapi_ask.h"

static void NAME(patterns)(void) {
    FT(BOOL, PathMatchSpec, (const T *, const T *));
    static const T *const files[] = {T_(""), T_("a"), T_("ab"), T_("a."), T_("a.b"), T_("ab.c"), T_("a.b.c"), T_("a1a"), T_("a1a.b"), T_("ba")};
    static const T *const specs[] = {T_("a*.*"), T_("?*.*"), T_("a*.?"), T_("*a*.?"), T_("*a?.*b"), T_("*a*.*"), T_("*a.*"), T_("*b.*"), T_("a.*"), T_("*?.*"), T_("*?.?"), T_("*.*.*"), T_("a*a"), T_("a*a*"), T_("*1*"), T_("*1?"), T_("a*?"), T_("a*??"), T_("*.b"), T_("*.b*"), T_("a*b*c"), T_("*a*.b"), T_("*. "), T_("a* "), T_("a* ;x"), T_("  a*"), T_(";;a"), T_("a;"), T_(";")};
    for (int s = 0; s < ARRAYSIZE(specs); s++) {
        printf("pattern %d:", s);
        for (int f = 0; f < ARRAYSIZE(files); f++) printf(" %d", pPathMatchSpec(files[f], specs[s]));
        printf("\n");
    }
}

#undef PRINT
#define PRINT(what, room, format, ...)                                                                                 \
    ({                                                                                                                 \
        for (int i_ = 0; i_ < 40; i_++) b[i_] = '~';                                                                   \
        printf("%s:", what), ASK(p(b, room, T_(format), ##__VA_ARGS__)), SHOW(b, 20), printf("\n");                    \
    })
static void NAME(prints)(void) {
    int(__cdecl * p)(T *, int, const T *, ...) = (void *)GetProcAddress(shl, WIDE ? "wnsprintfW" : "wnsprintfA");
    static T b[60];
    struct { USHORT n, room; const void *text; } counted = {3, 8, "abcdef"}, wide = {6, 14, L"uvwxyz"};
    PRINT("%Z of bytes", 40, "%Z|", &counted);
    PRINT("%hZ", 40, "%hZ|", &counted);
    PRINT("%wZ", 40, "%wZ|", &wide);
    PRINT("%lZ", 40, "%lZ|", &wide);
    PRINT("%5.2Z", 40, "%5.2Z|", &counted);
    PRINT("%Z of NULL", 40, "%Z|%d", NULL, 7);
    PRINT("%N", 40, "%N|%d", 5, 7);
    PRINT("%n", 40, "a%n|%d", NULL, 7);
    PRINT("%#.0o", 40, "%#.0o|%#.0x|%d", 0, 0, 7);
    PRINT("%05.2s", 40, "%05.2s|%05c|", T_("text"), 'c');
    PRINT("out of room, then bad", 3, "abcdef%s", BAD);
    PRINT("full, then bad", 7, "abcdef%s", BAD);
    PRINT("one free, then bad", 8, "abcdef%s", BAD);
    PRINT("a text that ends the room", 4, "%s", T_("abcd"));
    PRINT("a width beyond the room", 4, "%8d", 5);
    PRINT("a pointer", 40, "%p|%P|", (void *)0xAB, (void *)0xAB);
}

/// Texts of an hour and more of today, with the minute of now, for how hours are counted.
static void NAME(hours)(void) {
    FT(int, SHFormatDateTime, (const FILETIME *, DWORD *, T *, UINT));
    for (int m = 50; m < 260; m += 5) {
        FILETIME now, then;
        SYSTEMTIME st;
        GetLocalTime(&st);
        GetSystemTimeAsFileTime(&now);
        ULARGE_INTEGER u = {.LowPart = now.dwLowDateTime, .HighPart = now.dwHighDateTime};
        u.QuadPart -= m * 600000000LL;
        then.dwLowDateTime = u.LowPart, then.dwHighDateTime = u.HighPart;
        DWORD f = 0x11;
        T b[100];
        printf("%02d:%02d:%02d less %d minutes:", st.wHour, st.wMinute, st.wSecond, m), ASK(pSHFormatDateTime(&then, &f, b, 100));
        int n = 0;
        while (n < 100 && b[n]) n++;
        SHOW(b, n), printf("\n");
    }
}

#undef KEYS
#undef P
#define KEYS L"Software\\m11-shlwapi-probe"
#define P(tail) (WIDE ? (const void *)(KEYS L##tail) : (const void *)("Software\\m11-shlwapi-probe" tail))
static void NAME(roots)(void) {
    FT(LONG, SHRegCreateUSKey, (const T *, REGSAM, HUSKEY, HUSKEY *, DWORD));
    FT(LONG, SHRegEnumUSValue, (HUSKEY, DWORD, T *, DWORD *, DWORD *, void *, DWORD *, DWORD));
    FT(LONG, SHRegEnumUSKey, (HUSKEY, DWORD, T *, DWORD *, DWORD));
    FT(LONG, SHRegQueryInfoUSKey, (HUSKEY, DWORD *, DWORD *, DWORD *, DWORD *, DWORD));
    FT(LONG, SHRegWriteUSValue, (HUSKEY, const T *, DWORD, const void *, DWORD, DWORD));
    FT(LONG, SHRegQueryUSValue, (HUSKEY, const T *, DWORD *, void *, DWORD *, BOOL, void *, DWORD));
    FT(LONG, SHRegDeleteEmptyUSKey, (HUSKEY, const T *, DWORD));
    LONG(WINAPI * pSHRegCloseUSKey)(HUSKEY) = (void *)GetProcAddress(shl, "SHRegCloseUSKey");
    static const DWORD create[] = {2, 8, 10};
    for (int c = 0; c < 3; c++) {
        HUSKEY us = NULL;
        RegDeleteTreeW(HKEY_CURRENT_USER, KEYS), RegDeleteTreeW(HKEY_LOCAL_MACHINE, KEYS);
        printf("made with %lx:", create[c]), ASK(pSHRegCreateUSKey(P(""), KEY_ALL_ACCESS, NULL, &us, create[c])), printf("\n");
        if (!us) continue;
        for (int written = 0; written < 2; written++) {
            for (DWORD flags = 0; flags < 0x13; flags += flags == 2 ? 14 : 1) {
                DWORD keys = 77, a = 77, values = 77, b = 77, cch = 20, size = 20, kind = 77;
                T name[21], data[21];
                for (int i = 0; i < 20; i++) name[i] = data[i] = '~';
                printf("info, flags %lx:", flags), ASK(pSHRegQueryInfoUSKey(us, &keys, &a, &values, &b, flags)), printf(" %lu %lu %lu %lu; value", keys, a, values, b);
                ASK(pSHRegEnumUSValue(us, 0, name, &cch, &kind, data, &size, flags)), printf(" %lu", cch), SHOW(name, 4), printf(" type %lu, %lu", kind, size), SHOW(data, 4);
                cch = 20, printf("; key"), ASK(pSHRegEnumUSKey(us, 0, name, &cch, flags)), printf(" %lu", cch), SHOW(name, 5), printf("\n");
            }
            if (written) continue;
            // A handle that lacks the key of a root, and a write there.
            DWORD size = 20;
            T data[20];
            printf("written to both:"), ASK(pSHRegWriteUSValue(us, T_("m"), REG_SZ, T_("two"), 4 * sizeof(T), 8)), ASK(pSHRegWriteUSValue(us, T_("u"), REG_SZ, T_("one"), 4 * sizeof(T), 2)), printf("\n");
            printf("queried:"), ASK(pSHRegQueryUSValue(us, T_("m"), NULL, data, &size, FALSE, NULL, 0)), size = 20, ASK(pSHRegQueryUSValue(us, T_("m"), NULL, data, &size, TRUE, NULL, 0)), size = 20, ASK(pSHRegQueryUSValue(us, T_("u"), NULL, data, &size, FALSE, NULL, 0)), printf("\n");
            HKEY k;
            RegCreateKeyExW(HKEY_CURRENT_USER, KEYS L"\\user", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
            RegCreateKeyExW(HKEY_LOCAL_MACHINE, KEYS L"\\machine", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL), RegCloseKey(k);
        }
        printf("deleted:"), ASK(pSHRegDeleteEmptyUSKey(us, T_("machine"), 0)), ASK(pSHRegDeleteEmptyUSKey(us, T_("user"), 0)), ASK(pSHRegDeleteEmptyUSKey(us, T_("machine"), 0x10)), printf("\n");
        pSHRegCloseUSKey(us);
    }
    RegDeleteTreeW(HKEY_CURRENT_USER, KEYS), RegDeleteTreeW(HKEY_LOCAL_MACHINE, KEYS);
}
#endif
