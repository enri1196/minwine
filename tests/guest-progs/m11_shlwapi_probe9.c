// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// The questions that run C47 leaves open (D1467): association strings of a file whose key has the
// verb itself and no class; which verb and which key an icon comes from; the protocols of a class
// by its key; what Windows makes of the paths that a program writes to the registry; and checked
// boxes with an empty title. It only prints.
#include "m11_shlwapi_ask.h"
#include <shlguid.h>

#define CLASSES L"Software\\Classes\\"
static const WCHAR *const made[] = {L".m11self", L".m11own", L".m11quoted", L".m11named", L".m11class", L"m11class.class", L"m11other.class", L"m11first.class", L"m11dll.class", L"m11quoted.class", L"m11proto", L".m11system", L"m11system.class", L".m11kind", L"SystemFileAssociations\\.m11system", L"SystemFileAssociations\\.m11kind", L"m11written"};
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
    printf(" %lu", n);
    // Not where the program lies.
    if (wcsstr(b, L"shlwapi_probe9.exe") && wcschr(b, L'\\')) printf(" [this program]\n");
    else units(b, lstrlenW(b)), printf("\n");
}

#define PROGRAM L"C:\\Windows\\System32\\regsvr32.exe"
static void without_a_class(void) {
    WCHAR self[MAX_PATH], command[MAX_PATH + 10];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    unput();
    put(L".m11self\\shell\\open\\command", NULL, PROGRAM L" %1");
    put(L".m11quoted\\shell\\open\\command", NULL, L"\"" PROGRAM L"\" \"%1\"");
    wsprintfW(command, L"\"%s\" %%1", self);
    put(L".m11own\\shell\\open\\command", NULL, command);
    put(L".m11named\\shell\\open", L"FriendlyAppName", L"The verb's program");
    put(L".m11named\\shell\\open\\command", NULL, PROGRAM L" %1");
    put(L".m11class", NULL, L"m11class.class");
    put(L"m11class.class\\shell\\open\\command", NULL, command);
    static const WCHAR *const names[] = {L".m11self", L".m11quoted", L".m11own", L".m11named", L".m11class"};
    static const DWORD whats[] = {2, 4, 9, 15, 22, 23};
    for (int i = 0; i < ARRAYSIZE(names); i++)
        for (int w = 0; w < ARRAYSIZE(whats); w++) ask_string(0, whats[w], names[i], NULL), ask_string(0x400, whats[w], names[i], NULL), ask_string(0, whats[w], names[i], L"open");
}

static void icons(void) {
    unput();
    // A default verb that is not open, which is there; one that is not; a verb open whose program
    // is a DLL, or in quotes and without its extension.
    put(L"m11other.class\\shell", NULL, L"other");
    put(L"m11other.class\\shell\\other\\command", NULL, L"C:\\Windows\\System32\\rundll32.exe C:\\Windows\\System32\\shell32.dll,Run");
    ask_string(0, 15, L"m11other.class", NULL), ask_string(0, 15, L"m11other.class", L"other");
    put(L"m11other.class\\shell\\open\\command", NULL, PROGRAM L" %1");
    ask_string(0, 15, L"m11other.class", NULL), ask_string(0, 15, L"m11other.class", L"other");
    put(L"m11first.class\\shell\\alpha\\command", NULL, PROGRAM L" %1");
    ask_string(0, 15, L"m11first.class", NULL), ask_string(0, 15, L"m11first.class", L"alpha");
    put(L"m11dll.class\\shell\\open\\command", NULL, L"rundll32.exe C:\\Windows\\System32\\shell32.dll,Run %1");
    ask_string(0, 15, L"m11dll.class", NULL);
    put(L"m11quoted.class\\shell\\open\\command", NULL, L"\"C:\\Windows\\System32\\regsvr32\" %1");
    ask_string(0, 15, L"m11quoted.class", NULL);
    // The class's program or the icon for files of the kind; and a kind with only a program.
    put(L".m11system", NULL, L"m11system.class");
    put(L"m11system.class\\shell\\open\\command", NULL, PROGRAM L" %1");
    put(L"SystemFileAssociations\\.m11system\\DefaultIcon", NULL, L"C:\\m11\\kind.dll,2");
    put(L".m11kind", NULL, L"m11none.class");
    put(L"SystemFileAssociations\\.m11kind\\shell\\open\\command", NULL, PROGRAM L" %1");
    static const DWORD whats[] = {1, 2, 4, 9, 10, 15, 19, 20};
    for (int w = 0; w < ARRAYSIZE(whats); w++) ask_string(0, whats[w], L".m11system", NULL), ask_string(0, whats[w], L".m11kind", NULL), ask_string(0x400, whats[w], L".m11kind", NULL);
}

static void protocols(void) {
    F(HRESULT, AssocQueryStringByKeyW, (DWORD, DWORD, HKEY, const WCHAR *, WCHAR *, DWORD *));
    F(HRESULT, AssocCreate, (CLSID, REFIID, void **));
    unput();
    put(L"m11proto", L"URL Protocol", L"");
    ask_string(0, 19, L"m11proto", NULL);
    put(L"m11proto\\shell\\open\\command", NULL, PROGRAM L" %1");
    ask_string(0, 19, L"m11proto", NULL), ask_string(0, 19, L"m11proto", L"none"), ask_string(0, 16, L"m11proto", L"{none}"), ask_string(0, 16, L"m11proto", L""), ask_string(0, 5, L"m11proto", NULL), ask_string(0, 5, L"m11proto", L"open");
    HKEY key = NULL;
    WCHAR w[300] = L"~";
    DWORD n = 300;
    RegOpenKeyExW(HKEY_CLASSES_ROOT, L"m11proto", 0, KEY_READ, &key);
    printf("string 19 by the key of m11proto:"), ASK(pAssocQueryStringByKeyW(0, 19, key, NULL, w, &n)), printf(" %lu", n), units(w, lstrlenW(w)), printf("\n");
    IQueryAssociations *q = NULL;
    if (!pAssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&q)) {
        for (int named = 0; named < 2; named++) {
            printf("an object of the key%s:", named ? " and its name" : ""), ASK(q->lpVtbl->Init(q, 0, named ? L"m11proto" : NULL, key, NULL));
            for (DWORD what = 19; what < 21; what++) n = 300, lstrcpyW(w, L"~"), printf("; string %lu", what), ASK(q->lpVtbl->GetString(q, 0, what, NULL, w, &n)), printf(" %lu", n), units(w, lstrlenW(w));
            printf("\n");
        }
        q->lpVtbl->Release(q);
    }
    RegCloseKey(key);
    unput();
}

/// What is read back of a path that this program wrote.
static void written(void) {
    static const WCHAR *const keys[] = {L"Software\\Classes\\m11written", L"Software\\m11-shlwapi-probe9"};
    static const WCHAR *const texts[] = {
        L"C:\\Windows\\System32\\a.exe", L"c:\\windows\\system32\\a.exe", L"\"C:\\Windows\\System32\\a.exe\" C:\\Windows\\System32\\b.dll",
        L"C:\\Windows\\System32", L"C:\\Windows\\System32x\\a.exe", L"x C:\\Windows\\System32\\a.exe", L"%SystemRoot%\\System32\\a.exe", L"%windir%\\system32\\a.exe",
        L"C:\\Windows\\Sysnative\\a.exe", L"C:\\Program Files\\a.exe", L"\"C:\\Program Files\\a.exe\"", L"%ProgramFiles%\\a.exe", L"%CommonProgramFiles%\\a.exe", L"C:/Windows/System32/a.exe",
    };
    for (int root = 0; root < 2; root++)
        for (int k = 0; k < 2; k++)
            for (DWORD type = REG_SZ; type <= REG_EXPAND_SZ; type++) {
                HKEY key = NULL, at = root ? HKEY_LOCAL_MACHINE : HKEY_CURRENT_USER;
                printf("%s, %s, type %lu:", root ? "machine" : "user", k ? "software" : "classes", type);
                ASK(RegCreateKeyExW(at, keys[k], 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL)), printf("\n");
                for (int i = 0; key && i < ARRAYSIZE(texts); i++) {
                    WCHAR b[120] = L"";
                    DWORD n = sizeof b, got = 0;
                    RegSetValueExW(key, L"v", 0, type, (const BYTE *)texts[i], 2 * lstrlenW(texts[i]) + 2);
                    LONG r = RegQueryValueExW(key, L"v", NULL, &got, (BYTE *)b, &n);
                    if (r || lstrcmpW(b, texts[i])) printf("  [%ls]: %ld %lu %lu [%ls]\n", texts[i], r, got, n, b);
                }
                if (key) RegCloseKey(key);
                RegDeleteTreeW(at, keys[k]);
            }
}

static volatile LONG asked;
static BOOL CALLBACK ours(HWND w, LPARAM found) {
    DWORD pid;
    WCHAR name[60];
    GetWindowThreadProcessId(w, &pid);
    if (pid != GetCurrentProcessId() || !IsWindowVisible(w) || !GetClassNameW(w, name, 60) || lstrcmpW(name, L"#32770")) return TRUE;
    *(HWND *)found = w;
    return FALSE;
}
static WCHAR title[100];
static DWORD WINAPI closer(void *data) {
    (void)data;
    for (int i = 0; asked >= 0 && i < 300; i++, Sleep(100)) {
        HWND w = NULL;
        EnumWindows(ours, (LPARAM)&w);
        if (!w) continue;
        GetWindowTextW(w, title, 100);
        PostMessageW(w, WM_USER + 102, IDOK, 0), PostMessageW(w, WM_COMMAND, IDOK, 0);
    }
    if (asked >= 0) printf(" !! the box stays\nend\n"), ExitProcess(1);
    return 0;
}
static void boxes(void) {
    F(int, SHMessageBoxCheckW, (HWND, LPCWSTR, LPCWSTR, UINT, int, LPCWSTR));
    F(int, SHMessageBoxCheckA, (HWND, LPCSTR, LPCSTR, UINT, int, LPCSTR));
    HANDLE t = CreateThread(NULL, 0, closer, NULL, 0, NULL);
    printf("an empty title:"), ASK(pSHMessageBoxCheckW(NULL, L"text", L"", MB_OK, 5, L"m11 shlwapi probe")), units(title, lstrlenW(title)), printf("\n");
    printf("an empty title in bytes:"), ASK(pSHMessageBoxCheckA(NULL, "text", "", MB_OK, 5, "m11 shlwapi probe")), units(title, lstrlenW(title)), printf("\n");
    printf("a blank title:"), ASK(pSHMessageBoxCheckW(NULL, L"text", L" ", MB_OK, 5, L"m11 shlwapi probe")), units(title, lstrlenW(title)), printf("\n");
    asked = -1;
    WaitForSingleObject(t, INFINITE), CloseHandle(t);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    CoInitialize(NULL);
    PART(without_a_class);
    PART(icons);
    PART(protocols);
    PART(written);
    unput();
    PART(boxes);
    CoUninitialize();
    printf("end\n");
    return 0;
}
