// level: crt
// link: user32 advapi32
//
// M11, D787 slice 1 and D788 (slice 2, callbacks): a game's steam_api64.dll
// reaches the user's Steam client through minwine's steamclient64.dll. Run by
// `cargo xtask steam-check`, not by conformance: it needs Valve's steam_api64.dll (copied from a local game at
// run time, never shipped) and a running, signed-in Steam client, so there are
// no goldens.
//
// First, what minwine's steam.exe holds while its game runs (D900), seen
// from the game:
//
//   OpenEventW of Steam3Master_SharedMemLock and Global\Valve_SteamIPC_Class
//                                   steam-events: yes|no
//   FindWindowW("vguiPopupWindow", "Steam"), a window of another process
//                                   steam-window: yes|no
//   HKCU\Software\Valve\Steam\Apps\480: Installed 1, Running 1, Updating 0
//                                   app-running: yes|no
//
// The program then loads the DLL named by its argument (default
// steam_api64.dll beside it) and calls its flat API, as a game does:
//
//   SteamAPI_InitFlat               init: ok, else the result code and message
//   SteamAPI_SteamUser_v023         the user interface
//   SteamAPI_ISteamUser_BLoggedOn   logged-on: yes|no
//   SteamAPI_ISteamUser_GetSteamID  steam-id-valid: yes|no (an individual
//                                   account of the public universe with a
//                                   nonzero account number)
//   SteamAPI_SteamUtils_v010        the utils interface
//   SteamAPI_ISteamUtils_GetAppID   app-id-is-480: yes|no
//   SteamAPI_ISteamUtils_SetWarningMessageHook
//                                   warning-hook: set
//   SteamAPI_ISteamUtils_CheckFileSignature (a read-only request; the name
//                                   is a bare one that exists nowhere)
//                                   check-file-signature-call: yes|no
//   SteamAPI_RunCallbacks, for up to 10 seconds, with a callback registered
//   for SteamAPICallCompleted_t (703) and a call result for the request
//   (CheckFileSignature_t, 705):
//                                   call-completed-callback: yes|no (a 703
//                                   for this call, naming 705 with its
//                                   Windows size, 4)
//                                   check-file-signature-result: yes|no
//                                   (not failed, a documented value 0..4)
//   D915, the four interfaces Clair Obscur needs, read-only:
//   SteamAPI_SteamRemoteStorage_v016  remote-storage-interface: yes|no
//   ISteamRemoteStorage_GetFileCount  cloud-file-count: yes|no (not negative)
//   SteamAPI_SteamMatchmaking_v009    matchmaking-interface: yes|no
//   ISteamMatchmaking_GetFavoriteGameCount
//                                   favorite-count: yes|no (not negative)
//   SteamAPI_SteamNetworking_v006     networking-interface: yes|no
//   ISteamNetworking_IsP2PPacketAvailable
//                                   p2p-poll: done
//   SteamAPI_SteamMatchmakingServers_v002
//                                   servers-interface: yes|no
//   ISteamMatchmakingServers_RequestLANServerList, with this program's
//   ISteamMatchmakingServerListResponse; SteamAPI_RunCallbacks for up to 20
//   seconds, until the client calls its RefreshComplete for the request on
//   this thread; then ReleaseRequest:
//                                   lan-request: yes|no
//                                   lan-refresh-complete: yes|no
//   SteamAPI_Shutdown               shutdown: done
//
// The callback objects have the shape steam_api64.dll's dispatcher uses
// (observed in Deadlock's copy, docs/m11-evidence/steam-layer/): a vtable
// whose slot 0 is the call-result Run(param, failed, call), slot 1 the
// callback Run(param) and slot 2 the struct's size; a flags byte at 8 and
// the callback id at 12.
//
// It prints relations only: never the Steam ID, the account or the app ID's
// other values. Nothing is written to the account. Exit code: 0 when every
// line is the good one, 1 for a check that is not, 2 when init fails, 3 when
// the DLL or an export is missing.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int (*InitFlat)(char *message);
typedef void *(*Accessor)(void);
typedef uint64_t (*GetSteamID)(void *user);
typedef uint8_t (*BLoggedOn)(void *user);
typedef uint32_t (*GetAppID)(void *utils);
typedef void (*Shutdown)(void);
typedef void (*Hook)(int severity, const char *text);
typedef void (*SetHook)(void *utils, Hook hook);
typedef uint64_t (*CheckFileSignature)(void *utils, const char *name);
typedef void (*RunCallbacks)(void);
typedef int32_t (*CountOf)(void *self);
typedef uint8_t (*P2PAvailable)(void *net, uint32_t *size, int channel);

// ISteamMatchmakingServerListResponse, as the game implements it (D915).
typedef struct ListResponse ListResponse;
typedef struct {
    void (*responded)(ListResponse *self, void *request, int server);
    void (*failed)(ListResponse *self, void *request, int server);
    void (*complete)(ListResponse *self, void *request, int response);
} ListResponseVtbl;
struct ListResponse {
    const ListResponseVtbl *vtbl;
    void *request;
    int completed;
    DWORD thread;
};
static void list_responded(ListResponse *self, void *request, int server) {
    (void)self, (void)request, (void)server;
}
static void list_complete(ListResponse *self, void *request, int response) {
    (void)response;
    if (request == self->request && GetCurrentThreadId() == self->thread) {
        self->completed = 1;
    }
}
static const ListResponseVtbl LIST_VTBL = {list_responded, list_responded, list_complete};
typedef void *(*RequestLAN)(void *servers, uint32_t app, ListResponse *response);
typedef void (*ReleaseRequest)(void *servers, void *request);

typedef struct Callback Callback;
typedef struct {
    void (*run_result)(Callback *self, void *param, uint8_t failed, uint64_t call);
    void (*run)(Callback *self, void *param);
    int (*size)(Callback *self);
} CallbackVtbl;

struct Callback {
    const CallbackVtbl *vtbl;
    uint8_t flags;
    int32_t id;
    // This program's own fields, after the dispatcher's.
    int32_t bytes;
    // When nonzero, only a struct starting with this call handle is kept.
    uint64_t want;
    int got;
    uint8_t failed;
    uint8_t param[16];
};
typedef void (*RegisterCallback)(Callback *cb, int id);
typedef void (*UnregisterCallback)(Callback *cb);
typedef void (*RegisterCallResult)(Callback *cb, uint64_t call);
typedef void (*UnregisterCallResult)(Callback *cb, uint64_t call);

static void keep(Callback *self, void *param) {
    if (self->want && (!param || memcmp(param, &self->want, 8) != 0)) {
        return;
    }
    if (param && self->bytes <= (int32_t)sizeof self->param) {
        memcpy(self->param, param, self->bytes);
        self->got++;
    }
}
static void run_result(Callback *self, void *param, uint8_t failed, uint64_t call) {
    (void)call;
    self->failed = failed;
    keep(self, param);
}
static void run(Callback *self, void *param) { keep(self, param); }
static int size_of(Callback *self) { return self->bytes; }
static const CallbackVtbl VTBL = {run_result, run, size_of};

// The client's warnings are not shown: their text is the client's.
static void hook(int severity, const char *text) {
    (void)severity;
    (void)text;
}

static FARPROC need(HMODULE m, const char *name) {
    FARPROC f = GetProcAddress(m, name);
    if (!f) {
        printf("missing export: %s\n", name);
        fflush(stdout);
        ExitProcess(3);
    }
    return f;
}

// One REG_DWORD of HKCU\Software\Valve\Steam\Apps\480, or -1.
static long app_value(const wchar_t *name) {
    DWORD v = 0, size = sizeof v;
    if (RegGetValueW(HKEY_CURRENT_USER, L"Software\\Valve\\Steam\\Apps\\480", name, RRF_RT_REG_DWORD, NULL, &v,
                     &size) != ERROR_SUCCESS) {
        return -1;
    }
    return (long)v;
}

// D900: the signs of a running client that minwine's steam.exe holds.
static int presence(void) {
    int bad = 0;
    HANDLE a = OpenEventW(SYNCHRONIZE, FALSE, L"Steam3Master_SharedMemLock");
    HANDLE b = OpenEventW(SYNCHRONIZE, FALSE, L"Global\\Valve_SteamIPC_Class");
    printf("steam-events: %s\n", a && b ? "yes" : "no");
    bad |= !(a && b);
    HWND w = FindWindowW(L"vguiPopupWindow", L"Steam");
    DWORD pid = 0;
    if (w) {
        GetWindowThreadProcessId(w, &pid);
    }
    int window = w && pid != 0 && pid != GetCurrentProcessId() && !IsWindowVisible(w);
    printf("steam-window: %s\n", window ? "yes" : "no");
    bad |= !window;
    int running = app_value(L"Installed") == 1 && app_value(L"Running") == 1 && app_value(L"Updating") == 0;
    printf("app-running: %s\n", running ? "yes" : "no");
    bad |= !running;
    return bad;
}

int main(int argc, char **argv) {
    const char *path = argc > 1 ? argv[1] : "steam_api64.dll";
    int presence_bad = presence();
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
    SetHook set_hook = (SetHook)need(api, "SteamAPI_ISteamUtils_SetWarningMessageHook");
    CheckFileSignature check_signature = (CheckFileSignature)need(api, "SteamAPI_ISteamUtils_CheckFileSignature");
    RunCallbacks run_callbacks = (RunCallbacks)need(api, "SteamAPI_RunCallbacks");
    RegisterCallback register_callback = (RegisterCallback)need(api, "SteamAPI_RegisterCallback");
    UnregisterCallback unregister_callback = (UnregisterCallback)need(api, "SteamAPI_UnregisterCallback");
    RegisterCallResult register_result = (RegisterCallResult)need(api, "SteamAPI_RegisterCallResult");
    UnregisterCallResult unregister_result = (UnregisterCallResult)need(api, "SteamAPI_UnregisterCallResult");

    char message[1024] = {0};
    int r = init(message);
    if (r != 0) {
        printf("init: failed, result %d: %s\n", r, message);
        return 2;
    }
    printf("init: ok\n");
    int bad = presence_bad;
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

        set_hook(utils, hook);
        printf("warning-hook: set\n");
        static Callback done = {&VTBL, 0, 0, 16};
        static Callback result = {&VTBL, 0, 705, 4};
        register_callback(&done, 703);
        uint64_t call = check_signature(utils, "minwine-steam-check-no-such-file.bin");
        printf("check-file-signature-call: %s\n", call ? "yes" : "no");
        done.want = call;
        int completed = 0, answered = 0;
        if (call) {
            register_result(&result, call);
            for (int i = 0; i < 200 && !(completed && answered); i++) {
                run_callbacks();
                uint64_t handle;
                int32_t named;
                uint32_t size;
                memcpy(&handle, done.param, 8);
                memcpy(&named, done.param + 8, 4);
                memcpy(&size, done.param + 12, 4);
                completed = completed || (done.got && handle == call && named == 705 && size == 4);
                uint32_t value;
                memcpy(&value, result.param, 4);
                answered = result.got && !result.failed && value <= 4;
                Sleep(50);
            }
            unregister_result(&result, call);
        }
        unregister_callback(&done);
        printf("call-completed-callback: %s\n", completed ? "yes" : "no");
        printf("check-file-signature-result: %s\n", answered ? "yes" : "no");
        set_hook(utils, NULL);
        bad = bad || !call || !completed || !answered;

        // D915: the four interfaces, read-only.
        void *storage = ((Accessor)need(api, "SteamAPI_SteamRemoteStorage_v016"))();
        printf("remote-storage-interface: %s\n", storage ? "yes" : "no");
        int files = storage ? ((CountOf)need(api, "SteamAPI_ISteamRemoteStorage_GetFileCount"))(storage) : -1;
        printf("cloud-file-count: %s\n", files >= 0 ? "yes" : "no");
        void *mm = ((Accessor)need(api, "SteamAPI_SteamMatchmaking_v009"))();
        printf("matchmaking-interface: %s\n", mm ? "yes" : "no");
        int favorites = mm ? ((CountOf)need(api, "SteamAPI_ISteamMatchmaking_GetFavoriteGameCount"))(mm) : -1;
        printf("favorite-count: %s\n", favorites >= 0 ? "yes" : "no");
        void *net = ((Accessor)need(api, "SteamAPI_SteamNetworking_v006"))();
        printf("networking-interface: %s\n", net ? "yes" : "no");
        if (net) {
            uint32_t size = 0;
            ((P2PAvailable)need(api, "SteamAPI_ISteamNetworking_IsP2PPacketAvailable"))(net, &size, 0);
        }
        printf("p2p-poll: done\n");
        void *servers = ((Accessor)need(api, "SteamAPI_SteamMatchmakingServers_v002"))();
        printf("servers-interface: %s\n", servers ? "yes" : "no");
        static ListResponse lan = {&LIST_VTBL, NULL, 0, 0};
        lan.thread = GetCurrentThreadId();
        if (servers) {
            lan.request = ((RequestLAN)need(api, "SteamAPI_ISteamMatchmakingServers_RequestLANServerList"))(
                servers, 480, &lan);
        }
        printf("lan-request: %s\n", lan.request ? "yes" : "no");
        for (int i = 0; lan.request && i < 400 && !lan.completed; i++) {
            run_callbacks();
            Sleep(50);
        }
        printf("lan-refresh-complete: %s\n", lan.completed ? "yes" : "no");
        if (lan.request) {
            ((ReleaseRequest)need(api, "SteamAPI_ISteamMatchmakingServers_ReleaseRequest"))(servers, lan.request);
        }
        bad = bad || !storage || files < 0 || !mm || favorites < 0 || !net || !servers || !lan.request ||
              !lan.completed;
    }
    fflush(stdout);
    shutdown();
    printf("shutdown: done\n");
    return bad;
}
