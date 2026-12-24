// arch: x86
// level: crt
//
// M11 (D1184): Valve's own Steam.dll, the library games loaded before steam_api.dll,
// in minwine's Steam folder. Run by `cargo xtask steam-check --x86 --steam-dll`, not
// by conformance: the file is the user's own copy and it asks the running, signed-in
// Steam client, so there are no goldens.
//
// The DLL is a wrapper of 2017 over the client of today: SteamStartup starts the
// steam_api.dll in it (SteamClient017 of the file that SteamClientDll names in
// HKCU\Software\Valve\Steam\ActiveProcess), and the other functions ask SteamUser019,
// SteamUtils009 and STEAMAPPS_INTERFACE_VERSION008. Arguments and answers were read in
// its code (docs/m11-evidence/steam-layer/README.md). All functions are __cdecl, answer
// 1 for success, and take a last argument for an error: three numbers and a text.
//
// Without an argument, as app 480:
//   LoadLibrary("Steam.dll")            by-name: not-found|found: Windows' client puts
//                                       its folder on PATH for app ids from 1001 to
//                                       79999 alone
//   LoadLibrary of the file in the folder that InstallPath names in
//   HKLM\Software\Valve\Steam           load: ok
//   SteamStartup                        startup: ok
//   the module steamclient.dll          client-module: yes|no
//   SteamGetVersion                     version: ok
//   SteamIsLoggedIn                     logged-in: yes|no
//   SteamGetCurrentAppId                app-id-is-480: yes|no
//   SteamIsAppSubscribed, of 480        subscribed: yes|no
//   SteamGetUser                        user: ok, with an account in it
//   SteamCheckAppOwnership, of 480 for that user
//                                       owned: yes|no
//   the same for another account        owned-by-another: no-answer|answered
//   _f("Steam006"), the C++ interface   interface: yes|no
//   SteamCleanup                        cleanup: ok
// With the argument `name`: by-name alone, and path: client-first|another, the first
// folder of PATH. No function of the DLL is called, so the client is not asked.
//
// It prints relations only: never the Steam ID or the account. Nothing is written to
// the account. Exit code: 0 when every line is the good one, else 1; 3 when the DLL or
// an export is missing.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

// What the functions write into their last argument.
typedef struct {
    int32_t error, detail, code;
    char text[255];
} Error;
// The account SteamGetUser gives: a word, then two numbers at 8.
typedef struct {
    uint16_t instance;
    uint32_t reserved, low, high;
} User;
_Static_assert(sizeof(User) == 16, "SteamGetUser writes at 0, 8 and 12");

static const char FOLDER[] = "C:\\Program Files (x86)\\Steam";

static int bad;
static void line(const char *name, int good, const char *yes, const char *no) {
    printf("%s: %s\n", name, good ? yes : no);
    fflush(stdout);
    bad |= !good;
}

static HMODULE dll;
static FARPROC need(const char *name) {
    FARPROC f = GetProcAddress(dll, name);
    if (!f) {
        printf("missing export: %s\n", name);
        fflush(stdout);
        ExitProcess(3);
    }
    return f;
}

static int load_by_name(void) {
    HMODULE m = LoadLibraryA("Steam.dll");
    char path[MAX_PATH] = "";
    if (!m) return 0;
    GetModuleFileNameA(m, path, sizeof path);
    FreeLibrary(m);
    return !_strnicmp(path, FOLDER, sizeof FOLDER - 1);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "name")) {
        static char path[32768];
        GetEnvironmentVariableA("PATH", path, sizeof path);
        size_t n = sizeof FOLDER - 1;
        line("path", !_strnicmp(path, FOLDER, n) && path[n] == ';' && path[n + 1], "client-first", "another");
        line("by-name", load_by_name(), "found", "not-found");
        return bad;
    }
    line("by-name", !load_by_name(), "not-found", "found");

    char file[MAX_PATH] = "";
    DWORD size = sizeof file;
    HKEY key;
    if (!RegOpenKeyExA(HKEY_LOCAL_MACHINE, "Software\\Valve\\Steam", 0, KEY_QUERY_VALUE, &key)) {
        RegQueryValueExA(key, "InstallPath", NULL, NULL, (BYTE *)file, &size);
        RegCloseKey(key);
    }
    if (strlen(file) + sizeof "\\Steam.dll" <= sizeof file) strcat(file, "\\Steam.dll");
    dll = LoadLibraryA(file);
    if (!dll) {
        printf("load: failed, error %lu\n", GetLastError());
        return 3;
    }
    printf("load: ok\n");
    fflush(stdout);

    Error e;
    memset(&e, 0x55, sizeof e);
    if (!((int (*)(uint32_t, Error *))need("SteamStartup"))(15, &e)) {
        e.text[sizeof e.text - 1] = 0;
        printf("startup: failed, %d %d %d: %s\n", (int)e.error, (int)e.detail, (int)e.code, e.text);
        return 1;
    }
    line("startup", !e.error, "ok", "ok-with-an-error");
    line("client-module", GetModuleHandleA("steamclient.dll") != NULL, "yes", "no");
    char version[64] = "";
    line("version", ((int (*)(char *, uint32_t))need("SteamGetVersion"))(version, sizeof version) && version[0], "ok",
         "none");
    int in = 0, yes = 0, pending = 1;
    line("logged-in", ((int (*)(int *, Error *))need("SteamIsLoggedIn"))(&in, &e) && in, "yes", "no");
    uint32_t app = 0;
    line("app-id-is-480", ((int (*)(uint32_t *, Error *))need("SteamGetCurrentAppId"))(&app, &e) && app == 480, "yes",
         "no");
    int (*subscribed)(uint32_t, int *, int *, Error *) =
        (int (*)(uint32_t, int *, int *, Error *))need("SteamIsAppSubscribed");
    line("subscribed", subscribed(480, &yes, &pending, &e) && yes && !pending, "yes", "no");
    char name[256];
    uint32_t length = 0;
    User user = {0};
    int got = ((int (*)(char *, uint32_t, uint32_t *, User *, Error *))need("SteamGetUser"))(name, sizeof name, &length,
                                                                                             &user, &e);
    line("user", got && (user.low || user.high), "ok", "none");
    int (*owns)(uint32_t, int *, User *, Error *) =
        (int (*)(uint32_t, int *, User *, Error *))need("SteamCheckAppOwnership");
    yes = 0;
    line("owned", owns(480, &yes, &user, &e) && yes, "yes", "no");
    user.low ^= 1;
    line("owned-by-another", !owns(480, &yes, &user, &e) && !yes, "no-answer", "answered");
    line("interface", ((void *(*)(const char *))need("_f"))("Steam006") != NULL, "yes", "no");
    line("cleanup", ((int (*)(Error *))need("SteamCleanup"))(&e), "ok", "failed");
    return bad;
}
