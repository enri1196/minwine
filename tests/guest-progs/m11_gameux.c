// level: crt
// link: ole32 oleaut32
// rc: m11_gameux.rc
//
// CLSID_GameExplorer of gameux.dll (D1209): what a game of Windows Vista's
// time asks at each start, and what its setup registers it with.
//
//   class        CoCreateInstance, the interfaces; aggregation (probe)
//   VerifyAccess the program's own game definition; a file with none; no file
//   AddGame      a new instance, the same game again, another's instance ID,
//                an instance ID of the caller's, a bad scope
//   UpdateGame, RemoveGame  a known instance and an unknown one
//   IGameExplorer2  InstallGame, CheckAccess, UninstallGame
//
// Windows Server 2025 answers S_OK to every one of them, the bad ones too (run
// 51756426351, D1264). It is a self-check: each line is `label yes|no`, and the exit code is the
// number of `no` lines. With "probe" as argument it only prints what each call
// answers and gives, for a run on Windows, whose Games Explorer went with
// version 1803.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>
#include <string.h>

DEFINE_GUID(CLSID_GameExplorer, 0x9A5EA990, 0x3034, 0x4D6F, 0x91, 0x28, 0x01, 0xF3, 0xC6, 0x10, 0x22, 0xBC);
DEFINE_GUID(IID_IGameExplorer, 0xE7B2FB72, 0xD728, 0x49B3, 0xA5, 0xF2, 0x18, 0xEB, 0xF5, 0xF1, 0x34, 0x9E);
DEFINE_GUID(IID_IGameExplorer2, 0x86874AA7, 0xA1ED, 0x450D, 0xA7, 0xEB, 0xB8, 0x9E, 0x20, 0xB2, 0xFF, 0xF3);

enum scope { NOT_INSTALLED = 1, CURRENT_USER = 2, ALL_USERS = 3 };

// gameux.h is not among the toolchain's headers.
typedef struct games games;
typedef struct {
    HRESULT(WINAPI *QueryInterface)(games *, const IID *, void **);
    ULONG(WINAPI *AddRef)(games *);
    ULONG(WINAPI *Release)(games *);
    HRESULT(WINAPI *AddGame)(games *, BSTR, BSTR, enum scope, GUID *);
    HRESULT(WINAPI *RemoveGame)(games *, GUID);
    HRESULT(WINAPI *UpdateGame)(games *, GUID);
    HRESULT(WINAPI *VerifyAccess)(games *, BSTR, BOOL *);
} games_vtbl;
struct games {
    const games_vtbl *v;
};
typedef struct games2 games2;
typedef struct {
    HRESULT(WINAPI *QueryInterface)(games2 *, const IID *, void **);
    ULONG(WINAPI *AddRef)(games2 *);
    ULONG(WINAPI *Release)(games2 *);
    HRESULT(WINAPI *InstallGame)(games2 *, const WCHAR *, const WCHAR *, enum scope);
    HRESULT(WINAPI *UninstallGame)(games2 *, const WCHAR *);
    HRESULT(WINAPI *CheckAccess)(games2 *, const WCHAR *, BOOL *);
} games2_vtbl;
struct games2 {
    const games2_vtbl *v;
};

static int failures, probe;
static void expect(const char *label, HRESULT got, int ok) {
    if (probe) {
        printf("%s %08lx\n", label, (unsigned long)got);
    } else {
        printf("%s %s\n", label, ok ? "yes" : "no");
        failures += !ok;
    }
    fflush(stdout);
}

// What a call left in its output, for the probe.
static void gave(const char *what, int n) {
    if (probe) printf("  gave %s %d\n", what, n);
}

static int is(const GUID *a, const GUID *b) {
    return !memcmp(a, b, sizeof *a);
}

int main(int argc, char **argv) {
    static const GUID none, mine = {0x5B1D1C1E, 0x6F0D, 0x4C0A, {0x9C, 0x8B, 0x5A, 0x2F, 0x0E, 0x4B, 0x7D, 0x12}};
    probe = argc > 1 && !strcmp(argv[1], "probe");
    WCHAR path[MAX_PATH], system[MAX_PATH];
    GetModuleFileNameW(0, path, MAX_PATH);
    GetSystemDirectoryW(system, MAX_PATH);
    lstrcatW(system, L"\\ntdll.dll");
    BSTR gdf = SysAllocString(path), plain = SysAllocString(system), absent = SysAllocString(L"C:\\no such game.exe");
    *wcsrchr(path, L'\\') = 0;
    BSTR dir = SysAllocString(path), other = SysAllocString(L"C:\\elsewhere");

    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    games *g = 0;
    HRESULT r = CoCreateInstance(&CLSID_GameExplorer, 0, CLSCTX_INPROC_SERVER, &IID_IGameExplorer, (void **)&g);
    expect("CoCreateInstance", r, r == S_OK && g);
    if (r != S_OK || !g) return 1;
    IUnknown *u = 0;
    r = g->v->QueryInterface(g, &IID_IUnknown, (void **)&u);
    expect("  IUnknown", r, r == S_OK && u);
    games2 *g2 = 0;
    r = g->v->QueryInterface(g, &IID_IGameExplorer2, (void **)&g2);
    expect("  IGameExplorer2", r, r == S_OK && g2);
    void *p = &r;
    r = g->v->QueryInterface(g, &IID_IDispatch, &p);
    expect("  no IDispatch", r, r == E_NOINTERFACE && !p);
    p = &r;
    r = CoCreateInstance(&CLSID_GameExplorer, u, CLSCTX_INPROC_SERVER, &IID_IUnknown, &p);
    // minwine refuses it (D1264): only the probe shows it.
    if (probe) {
        expect("  no aggregation", r, 1);
        gave("an object", r == S_OK && p != &r && p);
        if (r == S_OK && p != &r && p) {
            IUnknown *inner = p, *own = 0;
            games *held = 0;
            gave("the outer object itself", inner == u);
            r = IUnknown_QueryInterface(inner, &IID_IGameExplorer, (void **)&held);
            expect("  aggregated IGameExplorer", r, 1);
            if (held) {
                r = held->v->QueryInterface(held, &IID_IUnknown, (void **)&own);
                expect("  its IUnknown", r, 1);
                gave("the outer object's", own == u);
                gave("the inner object's", own == inner);
            }
        }
        p = &r;
        r = CoCreateInstance(&CLSID_GameExplorer, u, CLSCTX_INPROC_SERVER, &IID_IGameExplorer, &p);
        expect("  aggregation for another interface", r, 1);
        gave("an object", p != &r && p);
    }

    BOOL may = 7;
    r = g->v->VerifyAccess(g, gdf, &may);
    expect("VerifyAccess", r, r == S_OK && may == TRUE);
    if (probe) printf("  may play %d\n", may);
    may = 7;
    r = g->v->VerifyAccess(g, plain, &may);
    expect("  a file with no definition", r, r == S_OK && may);
    gave("may play", may);
    may = 7;
    r = g->v->VerifyAccess(g, absent, &may);
    expect("  no file", r, r == S_OK && may);
    gave("may play", may);
    if (probe) {
        may = 7;
        expect("  a NULL path", g->v->VerifyAccess(g, 0, &may), 1);
        gave("may play", may);
    }

    for (enum scope s = CURRENT_USER; s <= ALL_USERS; s++) {
        printf("scope %d\n", s);
        GUID a = none, b = none, c;
        r = g->v->AddGame(g, gdf, dir, s, &a);
        expect("AddGame", r, r == S_OK && !is(&a, &none));
        gave("an instance", !is(&a, &none));
        r = g->v->AddGame(g, gdf, dir, s, &b);
        expect("  again", r, r == S_OK && is(&a, &b));
        gave("an instance", !is(&b, &none));
        gave("the same instance", is(&a, &b));
        c = a;
        r = g->v->AddGame(g, gdf, other, s, &c);
        expect("  another's instance", r, r == S_OK && is(&c, &a));
        gave("the instance given", is(&c, &a));
        c = mine;
        r = g->v->AddGame(g, gdf, other, s, &c);
        expect("  the caller's instance", r, r == S_OK && is(&c, &mine));
        gave("the instance given", is(&c, &mine));
        r = g->v->UpdateGame(g, a);
        expect("UpdateGame", r, r == S_OK);
        r = g->v->RemoveGame(g, a);
        expect("RemoveGame", r, r == S_OK);
        r = g->v->RemoveGame(g, a);
        expect("  again", r, r == S_OK);
        r = g->v->UpdateGame(g, a);
        expect("  UpdateGame", r, r == S_OK);
        r = g->v->RemoveGame(g, mine);
        expect("  the caller's instance", r, r == S_OK);
    }
    GUID a = none;
    r = g->v->AddGame(g, gdf, dir, NOT_INSTALLED, &a);
    expect("AddGame in no scope", r, r == S_OK && is(&a, &none));
    gave("an instance", !is(&a, &none));
    a = none;
    r = g->v->AddGame(g, plain, dir, CURRENT_USER, &a);
    expect("AddGame with no definition", r, r == S_OK && is(&a, &none));
    gave("an instance", !is(&a, &none));

    if (g2) {
        r = g2->v->InstallGame(g2, gdf, 0, CURRENT_USER);
        expect("InstallGame", r, r == S_OK);
        r = g2->v->InstallGame(g2, gdf, other, NOT_INSTALLED);
        expect("  again, an update", r, r == S_OK);
        a = none;
        r = g->v->AddGame(g, gdf, dir, CURRENT_USER, &a);
        expect("  in the file's folder", r, r == S_OK && !is(&a, &none));
        gave("an instance", !is(&a, &none));
        r = g2->v->InstallGame(g2, 0, 0, CURRENT_USER);
        expect("  no file", r, r == S_OK);
        may = 7;
        r = g2->v->CheckAccess(g2, gdf, &may);
        expect("CheckAccess", r, r == S_OK && may == TRUE);
        gave("may play", may);
        may = 7;
        r = g2->v->CheckAccess(g2, absent, &may);
        expect("  no file", r, r == S_OK && may);
        gave("may play", may);
        r = g2->v->UninstallGame(g2, gdf);
        expect("UninstallGame", r, r == S_OK);
        r = g2->v->UninstallGame(g2, gdf);
        expect("  again", r, r == S_OK);
        g2->v->Release(g2);
    }
    if (u) IUnknown_Release(u);
    g->v->Release(g);
    CoUninitialize();
    return failures;
}
