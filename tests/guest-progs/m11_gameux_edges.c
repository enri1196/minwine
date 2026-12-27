// level: crt
// link: ole32 oleaut32 advapi32
// rc: m11_gameux.rc
//
// M11 (D1360): the list of games that gameux.dll keeps, when more than one
// thread or program uses it at once. m11_wow64_gameux_edges builds it for x86.
//
//   threads   two threads that register the same games; one that asks for a game
//             while another registers and removes others
//   programs  the same between two programs
//   folders   the folder InstallGame finds for a path with slashes and for a
//             file in the root
//   objects   one identity, and what NULL gives
//
// Self-checking (D49, oracle = no): "FAIL" for each difference, the count as the
// exit code. It looks at minwine's own registry keys (D1209). With arguments,
// only those groups run.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>
#include <string.h>

DEFINE_GUID(CLSID_GameExplorer, 0x9A5EA990, 0x3034, 0x4D6F, 0x91, 0x28, 0x01, 0xF3, 0xC6, 0x10, 0x22, 0xBC);
DEFINE_GUID(IID_IGameExplorer, 0xE7B2FB72, 0xD728, 0x49B3, 0xA5, 0xF2, 0x18, 0xEB, 0xF5, 0xF1, 0x34, 0x9E);
DEFINE_GUID(IID_IGameExplorer2, 0x86874AA7, 0xA1ED, 0x450D, 0xA7, 0xEB, 0xB8, 0x9E, 0x20, 0xB2, 0xFF, 0xF3);

// gameux.h is not among the toolchain's headers.
enum scope { NOT_INSTALLED = 1, CURRENT_USER = 2, ALL_USERS = 3 };
typedef struct games games;
struct games {
    const struct {
        HRESULT(WINAPI *QueryInterface)(games *, const IID *, void **);
        ULONG(WINAPI *AddRef)(games *);
        ULONG(WINAPI *Release)(games *);
        HRESULT(WINAPI *AddGame)(games *, BSTR, BSTR, enum scope, GUID *);
        HRESULT(WINAPI *RemoveGame)(games *, GUID);
        HRESULT(WINAPI *UpdateGame)(games *, GUID);
        HRESULT(WINAPI *VerifyAccess)(games *, BSTR, BOOL *);
    } * v;
};
typedef struct games2 games2;
struct games2 {
    const struct {
        HRESULT(WINAPI *QueryInterface)(games2 *, const IID *, void **);
        ULONG(WINAPI *AddRef)(games2 *);
        ULONG(WINAPI *Release)(games2 *);
        HRESULT(WINAPI *InstallGame)(games2 *, const WCHAR *, const WCHAR *, enum scope);
        HRESULT(WINAPI *UninstallGame)(games2 *, const WCHAR *);
        HRESULT(WINAPI *CheckAccess)(games2 *, const WCHAR *, BOOL *);
    } * v;
};

static int oks, fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    ok ? oks++ : fails++;
}

static games *g;
static games2 *g2;
static WCHAR exe[MAX_PATH], folder[MAX_PATH];
static const GUID none;

static int is(const GUID *a, const GUID *b) {
    return !memcmp(a, b, sizeof *a);
}

// Register the program itself in `dir`.
static GUID add(const WCHAR *dir) {
    BSTR a = SysAllocString(exe), b = SysAllocString(dir);
    GUID id = none;
    if (g->v->AddGame(g, a, b, CURRENT_USER, &id) != S_OK)
        id = none;
    SysFreeString(a);
    SysFreeString(b);
    return id;
}

// How many games the user has; with `path`, the folder of the last one.
static int listed(WCHAR *path) {
    HKEY list;
    int n = 0;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\GameUX\\Games", 0,
                      KEY_READ | KEY_WOW64_64KEY, &list))
        return 0;
    for (;; n++) {
        WCHAR name[64];
        DWORD units = 64, bytes = MAX_PATH * sizeof(WCHAR);
        if (RegEnumKeyExW(list, n, name, &units, NULL, NULL, NULL, NULL))
            break;
        if (path)
            RegGetValueW(list, name, L"ConfigApplicationPath", RRF_RT_REG_SZ, NULL, path, &bytes);
    }
    RegCloseKey(list);
    return n;
}

static void clear(void) {
    while (listed(NULL) > 0 && g2->v->UninstallGame(g2, exe) == S_OK)
        ;
}

// ------------------------------------------------------------ at once

// What the two sides share, in memory of the paging file: the second side is a
// thread or a program.
enum { ROUNDS = 150, STEADY = 24 };
typedef struct {
    volatile LONG at[2], stop;
    GUID id[2][ROUNDS];
} Shared;
static Shared *shared;

static void meet(int side, int round) {
    shared->at[side] = round;
    while (shared->at[!side] < round)
        SwitchToThread();
}

// Both sides register the same game in each round.
static void same_games(int side) {
    for (int i = 0; i < ROUNDS; i++) {
        WCHAR dir[40];
        wsprintfW(dir, L"C:\\same\\%d", i % 8);
        meet(side, 2 * i + 1);
        shared->id[side][i] = add(dir);
        meet(side, 2 * i + 2);
        if (!side && i % 8 == 7)
            clear();
    }
    meet(side, 2 * ROUNDS + 1);
}

// Register games and remove them, before and between those that stay.
static void come_and_go(void) {
    for (int i = 0; !shared->stop; i++) {
        WCHAR dir[40];
        wsprintfW(dir, L"C:\\comes\\%d", i % 5);
        g->v->RemoveGame(g, add(dir));
    }
}

static DWORD WINAPI second_same(void *p) {
    same_games(1);
    return p != NULL;
}

static DWORD WINAPI second_comes(void *p) {
    come_and_go();
    return p != NULL;
}

static HANDLE start(int program, const WCHAR *what, LPTHREAD_START_ROUTINE thread) {
    memset(shared, 0, sizeof *shared);
    if (!program)
        return CreateThread(NULL, 0, thread, NULL, 0, NULL);
    WCHAR line[MAX_PATH + 40];
    STARTUPINFOW s = {sizeof s};
    PROCESS_INFORMATION p = {0};
    wsprintfW(line, L"\"%s\" %s", exe, what);
    if (!CreateProcessW(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &s, &p))
        return NULL;
    CloseHandle(p.hThread);
    return p.hProcess;
}

static void end(HANDLE h) {
    shared->stop = 1;
    if (WaitForSingleObject(h, 60000))
        check("the second side ends", 0);
    CloseHandle(h);
}

static void at_once(int program) {
    int same = 0, kept = 0, asked = 0;
    GUID stay[STEADY];

    clear();
    HANDLE h = start(program, L"second-same", second_same);
    if (!h) {
        check("the second side starts", 0);
        return;
    }
    same_games(0);
    end(h);
    for (int i = 0; i < ROUNDS; i++)
        same += is(&shared->id[0][i], &shared->id[1][i]) && !is(&shared->id[0][i], &none);
    printf("  the same instance %d of %d times\n", same, ROUNDS);
    check(program ? "two programs that register a game register one" : "two threads that register a game register one",
          same == ROUNDS);

    clear();
    for (int i = 0; i < STEADY; i++) {
        WCHAR dir[40];
        wsprintfW(dir, L"C:\\stays\\%d", i);
        stay[i] = add(dir);
    }
    h = start(program, L"second-comes", second_comes);
    for (; asked < 1200; asked++) {
        WCHAR dir[40];
        wsprintfW(dir, L"C:\\stays\\%d", asked % STEADY);
        GUID id = add(dir);
        kept += is(&id, &stay[asked % STEADY]);
    }
    end(h);
    printf("  found %d of %d times, %d games\n", kept, asked, listed(NULL));
    check(program ? "a game is found while another program registers others"
                  : "a game is found while another thread registers others",
          kept == asked);
    check("and is in the list once", listed(NULL) == STEADY);
    clear();
}

static void threads(void) {
    at_once(0);
}

static void programs(void) {
    at_once(1);
}

// ------------------------------------------------------------ folders

static int installs(const WCHAR *file, const WCHAR *want) {
    WCHAR got[MAX_PATH] = L"none";
    HRESULT r = g2->v->InstallGame(g2, file, NULL, CURRENT_USER);
    int n = listed(got);
    int ok = r == S_OK && n == 1 && !lstrcmpiW(got, want);
    if (!ok)
        printf("  %08lx, %d games, folder %d characters for %d\n", (unsigned long)r, n, lstrlenW(got), lstrlenW(want));
    g2->v->UninstallGame(g2, file);
    return ok && !listed(NULL);
}

static void folders(void) {
    WCHAR file[MAX_PATH], want[MAX_PATH];
    clear();
    check("the file's folder", installs(exe, folder));
    lstrcpyW(file, exe);
    lstrcpyW(want, folder);
    for (WCHAR *p = file; *p; p++)
        *p = *p == '\\' ? '/' : *p;
    for (WCHAR *p = want; *p; p++)
        *p = *p == '\\' ? '/' : *p;
    check("with slashes", installs(file, want));
    lstrcpyW(file, L"C:\\m11_gameux_root.exe");
    if (!CopyFileW(exe, file, FALSE))
        check("a file in the root", 0);
    check("the root", installs(file, L"C:\\"));
    DeleteFileW(file);
}

// ------------------------------------------------------------ objects

static void objects(void) {
    IUnknown *a = NULL, *b = NULL, *c = NULL;
    BOOL may = 7;
    GUID id = none;
    BSTR path = SysAllocString(exe);
    g->v->QueryInterface(g, &IID_IUnknown, (void **)&a);
    g2->v->QueryInterface(g2, &IID_IUnknown, (void **)&b);
    g2->v->QueryInterface(g2, &IID_IGameExplorer, (void **)&c);
    check("one identity", a && a == b);
    check("the first interface of the second", (void *)c == g);
    check("QueryInterface without an identifier", g->v->QueryInterface(g, NULL, (void **)&a) == E_POINTER);
    check("QueryInterface without a place", g->v->QueryInterface(g, &IID_IUnknown, NULL) == E_POINTER);
    check("AddGame without a file", g->v->AddGame(g, NULL, path, CURRENT_USER, &id) == E_INVALIDARG);
    check("AddGame without a folder", g->v->AddGame(g, path, NULL, CURRENT_USER, &id) == E_INVALIDARG);
    check("AddGame without a place", g->v->AddGame(g, path, path, CURRENT_USER, NULL) == E_POINTER);
    check("VerifyAccess without a file", g->v->VerifyAccess(g, NULL, &may) == E_INVALIDARG && may == 7);
    check("VerifyAccess without a place", g->v->VerifyAccess(g, path, NULL) == E_POINTER);
    check("CheckAccess without a file", g2->v->CheckAccess(g2, NULL, &may) == E_INVALIDARG && may == 7);
    check("UninstallGame without a file", g2->v->UninstallGame(g2, NULL) == E_INVALIDARG);
    SysFreeString(path);
}

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } groups[] = {{"threads", threads}, {"programs", programs}, {"folders", folders}, {"objects", objects}};
    int second = argc > 1 && !strncmp(argv[1], "second-", 7);

    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    lstrcpyW(folder, exe);
    *wcsrchr(folder, L'\\') = 0;
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, sizeof *shared, L"m11_gameux_edges");
    shared = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof *shared);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    if (!shared || CoCreateInstance(&CLSID_GameExplorer, NULL, CLSCTX_INPROC_SERVER, &IID_IGameExplorer, (void **)&g) ||
        g->v->QueryInterface(g, &IID_IGameExplorer2, (void **)&g2)) {
        check("the class", 0);
        return 1;
    }
    if (second) {
        strcmp(argv[1], "second-same") ? come_and_go() : same_games(1);
        return 0;
    }
    for (int i = 0; i < 4; i++) {
        int run = argc < 2;
        for (int a = 1; a < argc; a++)
            run |= !strcmp(argv[a], groups[i].name);
        if (run)
            groups[i].run();
    }
    printf("m11 gameux edges: %d ok, %d failures\n", oks, fails);
    return fails;
}
