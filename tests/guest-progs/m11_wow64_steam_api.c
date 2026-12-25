// arch: x86
// level: crt
//
// M11 (D1180, D1181): a 32-bit game's own steam_api.dll reaches the user's Steam
// client through minwine's 32-bit steamclient.dll. Run by `cargo xtask steam-check
// --x86`, not by conformance: it needs Valve's steam_api.dll (copied from a local
// game at run time, never shipped) and a running, signed-in Steam client, so there
// are no goldens. m11_steam_init.c is the 64-bit one.
//
// The DLL is one of 2012 (SteamClient011, SteamUser016, SteamUtils005; Batman:
// Arkham City's), from before the flat API: its accessors return the interface
// objects, whose methods are called through their vtables, as C++ code of the time
// does. What it does to find the client was read in its code
// (docs/m11-evidence/steam-layer/README.md):
//
//   SteamAPI_IsSteamRunning         HKCU\Software\Valve\Steam\ActiveProcess, pid:
//                                   a process that can be opened and has not ended
//                                   steam-running: yes|no
//   SteamAPI_GetSteamInstallPath    the folder of the SteamClientDll value there
//                                   install-path: steams-folder|another
//   SteamAPI_RestartAppIfNecessary  restart: not-needed|wanted
//   SteamAPI_Init                   loads SteamClientDll's file, asks its
//                                   CreateInterface for SteamClient011 and that one
//                                   for eleven interfaces, any of which may fail it
//                                   init: ok|failed
//   the module steamclient.dll      client-module: yes|no
//   the eleven accessors            interfaces: yes, or the first that gives none
//   SteamUser016 1, BLoggedOn       logged-on: yes|no
//   SteamUser016 2, GetSteamID      steam-id-valid: yes|no (as m11_steam_init.c)
//   SteamUtils005 9, GetAppID       app-id-is-480: yes|no
//   SteamUtils005 16, SetWarningMessageHook
//                                   warning-hook: set
//   SteamUtils005 19, CheckFileSignature (a read-only request; the name is one that
//                                   exists nowhere)
//                                   check-file-signature-call: yes|no
//   SteamAPI_RunCallbacks, for up to 10 seconds, with a callback registered for
//   SteamAPICallCompleted_t (703) and a call result for the request (705):
//                                   call-completed-callback: yes|no
//                                   check-file-signature-result: yes|no
//   SteamAPI_Shutdown               shutdown: done
//
// It prints relations only: never the Steam ID or the account. Nothing is written
// to the account. Exit code: 0 when every line is the good one, 1 for a check that
// is not, 2 when init fails, 3 when the DLL or an export is missing.
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

// The convention of a C++ method: MSVC's __thiscall.
#define METHOD __attribute__((thiscall))
// Method `n` of an interface object, as the function type `type`.
#define SLOT(object, n, type) ((__typeof__(type) METHOD)(*(void ***)(object))[n])

typedef void *(*Accessor)(void);
typedef void (*Hook)(int severity, const char *text);

// A callback object as this DLL's dispatcher uses it (read in its code): a vtable
// whose slot 0 is the call-result Run(param, failed, call), slot 1 the callback
// Run(param) and slot 2 the struct's size; a flags byte at 4 and the id at 8.
typedef struct Callback Callback;
typedef struct {
    METHOD void (*run_result)(Callback *self, void *param, uint8_t failed, uint64_t call);
    METHOD void (*run)(Callback *self, void *param);
    METHOD int (*size)(Callback *self);
} CallbackVtbl;
struct Callback {
    const CallbackVtbl *vtbl;
    uint8_t flags;
    int32_t id;
    // This program's own fields, after the dispatcher's.
    int32_t bytes;
    // The call a call result came for.
    uint64_t call;
    int got;
    uint8_t failed;
    uint8_t param[16];
};
_Static_assert(offsetof(Callback, flags) == 4 && offsetof(Callback, id) == 8, "CCallbackBase on x86");

// The call whose completion (703) is wanted: others may complete meanwhile.
static uint64_t wanted;

static METHOD void run_result(Callback *self, void *param, uint8_t failed, uint64_t call) {
    memcpy(self->param, param, self->bytes);
    self->failed = failed;
    self->call = call;
    self->got++;
}
static METHOD void run(Callback *self, void *param) {
    if (!memcmp(param, &wanted, sizeof wanted)) {
        memcpy(self->param, param, self->bytes);
        self->got++;
    }
}
static METHOD int size_of(Callback *self) { return self->bytes; }
static const CallbackVtbl VTBL = {run_result, run, size_of};

// The client's warnings are not shown: their text is the client's.
static void hook(int severity, const char *text) {
    (void)severity;
    (void)text;
}

static HMODULE api;
static FARPROC need(const char *name) {
    FARPROC f = GetProcAddress(api, name);
    if (!f) {
        printf("missing export: %s\n", name);
        fflush(stdout);
        ExitProcess(3);
    }
    return f;
}

static int bad;
static void line(const char *name, int good, const char *yes, const char *no) {
    printf("%s: %s\n", name, good ? yes : no);
    fflush(stdout);
    bad |= !good;
}

// The accessors of what SteamAPI_Init asked for.
static const char *const ACCESSORS[] = {
    "SteamUser",       "SteamFriends",       "SteamUtils",      "SteamMatchmaking",   "SteamMatchmakingServers",
    "SteamUserStats",  "SteamApps",          "SteamNetworking", "SteamRemoteStorage", "SteamScreenshots",
    "SteamHTTP",
};

static void check_file_signature(void *utils) {
    void (*run_callbacks)(void) = (void (*)(void))need("SteamAPI_RunCallbacks");
    static Callback done = {.vtbl = &VTBL, .bytes = 16}, result = {.vtbl = &VTBL, .id = 705, .bytes = 4};
    ((void (*)(Callback *, int))need("SteamAPI_RegisterCallback"))(&done, 703);
    wanted = SLOT(utils, 19, uint64_t(*)(void *, const char *))(utils, "minwine-steam-check-no-such-file.bin");
    line("check-file-signature-call", wanted != 0, "yes", "no");
    int completed = 0, answered = 0;
    if (wanted) {
        ((void (*)(Callback *, uint64_t))need("SteamAPI_RegisterCallResult"))(&result, wanted);
        for (int i = 0; i < 200 && !(completed && answered); i++) {
            run_callbacks();
            int32_t named;
            uint32_t size, value;
            memcpy(&named, done.param + 8, 4);
            memcpy(&size, done.param + 12, 4);
            memcpy(&value, result.param, 4);
            completed = done.got && named == 705 && size == 4;
            answered = result.got == 1 && !result.failed && result.call == wanted && value <= 4;
            Sleep(50);
        }
        ((void (*)(Callback *, uint64_t))need("SteamAPI_UnregisterCallResult"))(&result, wanted);
    }
    ((void (*)(Callback *))need("SteamAPI_UnregisterCallback"))(&done);
    line("call-completed-callback", completed, "yes", "no");
    line("check-file-signature-result", answered, "yes", "no");
}

int main(int argc, char **argv) {
    api = LoadLibraryA(argc > 1 ? argv[1] : "steam_api.dll");
    if (!api) {
        printf("load: failed, error %lu\n", GetLastError());
        return 3;
    }
    printf("load: ok\n");
    line("steam-running", ((uint8_t(*)(void))need("SteamAPI_IsSteamRunning"))(), "yes", "no");
    const char *folder = ((const char *(*)(void))need("SteamAPI_GetSteamInstallPath"))();
    line("install-path", folder && !lstrcmpiA(folder, "C:\\Program Files (x86)\\Steam"), "steams-folder", "another");
    line("restart", !((uint8_t(*)(uint32_t))need("SteamAPI_RestartAppIfNecessary"))(480), "not-needed", "wanted");
    if (!((uint8_t(*)(void))need("SteamAPI_Init"))()) {
        printf("init: failed\n");
        return 2;
    }
    printf("init: ok\n");
    line("client-module", GetModuleHandleA("steamclient.dll") != NULL, "yes", "no");
    const char *none = NULL;
    for (size_t i = 0; i < sizeof ACCESSORS / sizeof *ACCESSORS && !none; i++) {
        none = ((Accessor)need(ACCESSORS[i]))() ? NULL : ACCESSORS[i];
    }
    line("interfaces", !none, "yes", none);
    void *user = ((Accessor)need("SteamUser"))(), *utils = ((Accessor)need("SteamUtils"))();
    if (user && utils) {
        line("logged-on", SLOT(user, 1, uint8_t(*)(void *))(user), "yes", "no");
        uint64_t id = 0;
        SLOT(user, 2, uint64_t * (*)(void *, uint64_t *))(user, &id);
        line("steam-id-valid", (uint32_t)id != 0 && (id >> 56) == 1 && ((id >> 52) & 0xf) == 1, "yes", "no");
        line("app-id-is-480", SLOT(utils, 9, uint32_t(*)(void *))(utils) == 480, "yes", "no");
        SLOT(utils, 16, void (*)(void *, Hook))(utils, hook);
        printf("warning-hook: set\n");
        check_file_signature(utils);
        SLOT(utils, 16, void (*)(void *, Hook))(utils, NULL);
    }
    fflush(stdout);
    ((void (*)(void))need("SteamAPI_Shutdown"))();
    printf("shutdown: done\n");
    return bad;
}
