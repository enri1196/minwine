// level: crt
//
// M11, D787 slice 1: a game's steam_api64.dll reaches the user's Steam client
// through minwine's steamclient64.dll. Run by `cargo xtask steam-check`, not by
// conformance: it needs Valve's steam_api64.dll (copied from a local game at
// run time, never shipped) and a running, signed-in Steam client, so there are
// no goldens.
//
// The program loads the DLL named by its argument (default steam_api64.dll
// beside it) and calls its flat API, as a game does:
//
//   SteamAPI_InitFlat               init: ok, else the result code and message
//   SteamAPI_SteamUser_v023         the user interface
//   SteamAPI_ISteamUser_BLoggedOn   logged-on: yes|no
//   SteamAPI_ISteamUser_GetSteamID  steam-id-valid: yes|no (an individual
//                                   account of the public universe with a
//                                   nonzero account number)
//   SteamAPI_SteamUtils_v010        the utils interface
//   SteamAPI_ISteamUtils_GetAppID   app-id-is-480: yes|no
//   SteamAPI_Shutdown               shutdown: done
//
// It prints relations only: never the Steam ID, the account or the app ID's
// other values. Nothing is written to the account. Exit code: 0 when every
// line is the good one, 1 for a check that is not, 2 when init fails, 3 when
// the DLL or an export is missing.
#include <stdint.h>
#include <stdio.h>
#include <windows.h>

typedef int (*InitFlat)(char *message);
typedef void *(*Accessor)(void);
typedef uint64_t (*GetSteamID)(void *user);
typedef uint8_t (*BLoggedOn)(void *user);
typedef uint32_t (*GetAppID)(void *utils);
typedef void (*Shutdown)(void);

static FARPROC need(HMODULE m, const char *name) {
    FARPROC f = GetProcAddress(m, name);
    if (!f) {
        printf("missing export: %s\n", name);
        fflush(stdout);
        ExitProcess(3);
    }
    return f;
}

int main(int argc, char **argv) {
    const char *path = argc > 1 ? argv[1] : "steam_api64.dll";
    HMODULE api = LoadLibraryA(path);
    if (!api) {
        printf("load: failed, error %lu\n", GetLastError());
        return 3;
    }
    printf("load: ok\n");
    InitFlat init = (InitFlat)need(api, "SteamAPI_InitFlat");
    Accessor user_of = (Accessor)need(api, "SteamAPI_SteamUser_v023");
    Accessor utils_of = (Accessor)need(api, "SteamAPI_SteamUtils_v010");
    GetSteamID steam_id = (GetSteamID)need(api, "SteamAPI_ISteamUser_GetSteamID");
    BLoggedOn logged_on = (BLoggedOn)need(api, "SteamAPI_ISteamUser_BLoggedOn");
    GetAppID app_id = (GetAppID)need(api, "SteamAPI_ISteamUtils_GetAppID");
    Shutdown shutdown = (Shutdown)need(api, "SteamAPI_Shutdown");

    char message[1024] = {0};
    int r = init(message);
    if (r != 0) {
        printf("init: failed, result %d: %s\n", r, message);
        return 2;
    }
    printf("init: ok\n");
    int bad = 0;
    void *user = user_of();
    void *utils = utils_of();
    printf("user-interface: %s\n", user ? "yes" : "no");
    printf("utils-interface: %s\n", utils ? "yes" : "no");
    if (!user || !utils) {
        bad = 1;
    } else {
        int on = logged_on(user) != 0;
        printf("logged-on: %s\n", on ? "yes" : "no");
        uint64_t id = steam_id(user);
        int valid = (uint32_t)id != 0 && (id >> 56) == 1 && ((id >> 52) & 0xf) == 1;
        printf("steam-id-valid: %s\n", valid ? "yes" : "no");
        int is480 = app_id(utils) == 480;
        printf("app-id-is-480: %s\n", is480 ? "yes" : "no");
        bad = !on || !valid || !is480;
    }
    fflush(stdout);
    shutdown();
    printf("shutdown: done\n");
    return bad;
}
