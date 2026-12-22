// level: crt
//
// M11, D1039: the Steam bridge itself against the user's running client. Run
// by `cargo xtask steam-check --bridge` as Spacewar (app 480), not by
// conformance: it needs a running, signed-in Steam client, so there are no
// goldens. The lines a good run prints are in xtask/src/steamcheck.rs.
//
// No steam_api64.dll takes part. The program loads the client DLL where
// `minwine run --steam` puts it and does what a steam_api64.dll does (D787,
// D788): CreateInterface, CreateSteamPipe, ConnectToGlobalUser, then calls
// through the interfaces' vtables, and it pumps the callbacks itself
// (Steam_BGetCallback, Steam_FreeLastCallback, Steam_GetAPICallResult).
//
// 1. `<version>: object yes|null`, for each line `<way> <version>` of
//    versions.txt in the current directory. steam-check writes that file from
//    api/steam/interfaces.txt, so this program has no list of its own. Ways:
//      client   CreateInterface(version), SteamClient's own
//      generic  ISteamClient::GetISteamGenericInterface(user, pipe, version)
// 2. `<name>: <answer>`, for each row of CHECKS below.
// 3. `shutdown: done`.
//
// To add a check: write its function, add its row to CHECKS, and add its line
// to BRIDGE_CHECKS in xtask/src/steamcheck.rs (a test compares the two).
//
// Rules for every check: it prints relations only, never an ID, a name, an
// account's number or a path; every wait has an end; whatever it makes in the
// client it takes back; and nothing reaches other people or the account
// unless the user said yes to that very line (docs/steam-bridge-plan.md §10).
//
// Exit code: 0 when every CHECKS row gave its good answer, 1 when one did not,
// 2 when there is no pipe or no signed-in user, 3 when the DLL, an export or
// versions.txt is missing. A `null` object does not change it: steam-check
// knows which ones to expect.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

#define CLIENT_DLL "C:\\Program Files (x86)\\Steam\\steamclient64.dll"
#define APP 480

// Method `n` of an interface object, as the function type `type`.
#define SLOT(object, n, type) ((type)(*(void ***)(object))[n])

// CallbackMsg_t in the Windows layout (D788).
typedef struct {
    int32_t user;
    int32_t id;
    void *param;
    int32_t size;
} CallbackMsg;
_Static_assert(sizeof(CallbackMsg) == 24, "CallbackMsg_t is 24 bytes on Windows");

static void *(*create_interface)(const char *version, int *code);
static uint8_t (*get_callback)(int pipe, CallbackMsg *msg, void **unused);
static uint8_t (*free_last_callback)(int pipe);
static uint8_t (*get_call_result)(int pipe, uint64_t call, void *out, int size, int id, uint8_t *failed);

static void *client; // SteamClient023
static void *utils;  // SteamUtils010
static int pipe_handle, user_handle;

// The object of an interface version other than SteamClient's, or NULL.
static void *interface_of(const char *version) {
    // SteamClient023 12, GetISteamGenericInterface.
    return SLOT(client, 12, void *(*)(void *, int, int, const char *))(client, user_handle, pipe_handle, version);
}

// ---------------------------------------------------------------- callbacks

typedef void (*OnCallback)(const CallbackMsg *msg, void *context);

// One turn of the pump, as SteamAPI_RunCallbacks makes it (D788):
// SteamUtils010 14, RunFrame, in which the client does its work for this
// process (a LAN list was not refreshed in 20 seconds without it), then every
// callback that waits on the pipe, each given to `each` (or to nobody). The
// DLL also runs the client's queued calls into this program here, on this
// thread (warning hooks, response objects).
static void pump(OnCallback each, void *context) {
    CallbackMsg msg;
    void *unused = NULL;
    SLOT(utils, 14, void (*)(void *))(utils);
    // The end is for a client that never stops answering.
    for (int i = 0; i < 4096 && get_callback(pipe_handle, &msg, &unused); i++) {
        if (each) {
            each(&msg, context);
        }
        free_last_callback(pipe_handle);
    }
}

// The SteamAPICallCompleted_t (703) of one call.
typedef struct {
    uint64_t call;
    int completed;
    int32_t id;
    uint32_t size;
} Completed;

static void completed(const CallbackMsg *msg, void *context) {
    Completed *c = context;
    uint64_t call;
    if (msg->id != 703 || msg->size != 16) {
        return;
    }
    memcpy(&call, msg->param, 8);
    if (call == c->call) {
        memcpy(&c->id, (char *)msg->param + 8, 4);
        memcpy(&c->size, (char *)msg->param + 12, 4);
        c->completed = 1;
    }
}

#define CALL_OK "call-result-ok"

// Wait up to 20 seconds for a call's result, the struct of callback `id`,
// `size` bytes in the Windows layout: CALL_OK with it in `out`, or what went
// wrong.
static const char *wait_call(uint64_t call, int id, void *out, int size) {
    if (!call) {
        return "no-call";
    }
    Completed c = {call, 0, 0, 0};
    for (int i = 0; i < 400 && !c.completed; i++) {
        pump(completed, &c);
        if (!c.completed) {
            Sleep(50);
        }
    }
    if (!c.completed) {
        return "timeout";
    }
    if (c.id != id || c.size != (uint32_t)size) {
        return "another-struct";
    }
    uint8_t failed = 1;
    if (!get_call_result(pipe_handle, call, out, size, id, &failed)) {
        return "no-result";
    }
    return failed ? "failed" : CALL_OK;
}

// ------------------------------------------------------------------- checks

// D1039: SteamInput007 0, Init(bExplicitlyCallRunFrame). Its Shutdown (1) is
// at the end of main, so that later checks can use Steam Input.
static void *input;
static const char *input_init(void) {
    void *i = interface_of("SteamInput007");
    if (!i) {
        return "null";
    }
    if (!SLOT(i, 0, uint8_t(*)(void *, uint8_t))(i, 1)) {
        return "no";
    }
    input = i;
    return "yes";
}

// D915: SteamMatchMaking009's lobby search, a read. The lobbies are other
// Spacewar developers' tests; none is joined or changed.
static uint64_t lobby;
static const char *lobby_list(void) {
    void *mm = interface_of("SteamMatchMaking009");
    if (!mm) {
        return "null";
    }
    // 9 AddRequestLobbyListDistanceFilter(worldwide, 3), 10
    // AddRequestLobbyListResultCountFilter, 4 RequestLobbyList, whose result
    // is LobbyMatchList_t (510): the number of lobbies.
    SLOT(mm, 9, void (*)(void *, int))(mm, 3);
    SLOT(mm, 10, void (*)(void *, int))(mm, 5);
    uint32_t count = 0;
    const char *r = wait_call(SLOT(mm, 4, uint64_t(*)(void *))(mm), 510, &count, sizeof count);
    if (count) {
        // 12 GetLobbyByIndex: a CSteamID through MSVC's hidden pointer.
        SLOT(mm, 12, uint64_t * (*)(void *, uint64_t *, int))(mm, &lobby, 0);
    }
    return r;
}
static const char *lobby_data_count(void) {
    void *mm = interface_of("SteamMatchMaking009");
    if (!mm || !lobby) {
        return mm ? "no-lobby" : "null";
    }
    // 21 GetLobbyDataCount.
    return SLOT(mm, 21, int (*)(void *, uint64_t))(mm, lobby) >= 0 ? "number" : "negative";
}

// D915: SteamNetworking006 6, GetP2PSessionState, about the user's own ID: a
// read, with whom no session is open. The client answers false and writes the
// whole struct all the same (observed), which tells its false from the 0 of a
// call that failed in the bridge.
static const char *p2p_session_state(void) {
    void *net = interface_of("SteamNetworking006");
    void *user = interface_of("SteamUser023");
    if (!net || !user) {
        return "null";
    }
    uint64_t me = 0;
    // SteamUser023 2, GetSteamID: a CSteamID through MSVC's hidden pointer.
    SLOT(user, 2, uint64_t * (*)(void *, uint64_t *))(user, &me);
    uint8_t state[20], unwritten[20]; // P2PSessionState_t
    memset(state, 0xEE, sizeof state);
    memset(unwritten, 0xEE, sizeof unwritten);
    if (SLOT(net, 6, uint8_t(*)(void *, uint64_t, void *))(net, me, state)) {
        return "open";
    }
    return memcmp(state, unwritten, sizeof state) ? "done" : "not-written";
}

// D915: a LAN server list, with this program's
// ISteamMatchmakingServerListResponse, whose RefreshComplete must arrive for
// the request on this thread.
typedef struct ListResponse ListResponse;
typedef struct {
    void (*responded)(ListResponse *self, void *request, int server);
    void (*failed)(ListResponse *self, void *request, int server);
    void (*complete)(ListResponse *self, void *request, int response);
} ListResponseVtbl;
struct ListResponse {
    const ListResponseVtbl *vtbl;
    void *request;
    DWORD thread;
    int completed;
};
static void list_server(ListResponse *self, void *request, int server) { (void)self, (void)request, (void)server; }
static void list_complete(ListResponse *self, void *request, int response) {
    (void)response;
    self->completed = request == self->request && GetCurrentThreadId() == self->thread ? 1 : -1;
}
static const ListResponseVtbl LIST_VTBL = {list_server, list_server, list_complete};

static const char *lan_servers(void) {
    void *servers = interface_of("SteamMatchMakingServers003");
    if (!servers) {
        return "null";
    }
    static ListResponse lan = {&LIST_VTBL, NULL, 0, 0};
    lan.thread = GetCurrentThreadId();
    // 1 RequestLANServerList, 6 ReleaseRequest.
    lan.request = SLOT(servers, 1, void *(*)(void *, uint32_t, ListResponse *))(servers, APP, &lan);
    if (!lan.request) {
        return "no-request";
    }
    for (int i = 0; i < 400 && !lan.completed; i++) {
        pump(NULL, NULL);
        Sleep(50);
    }
    SLOT(servers, 6, void (*)(void *, void *))(servers, lan.request);
    return lan.completed > 0 ? "refresh-complete" : lan.completed ? "wrong-call" : "timeout";
}

static const struct {
    const char *name;
    const char *good;
    const char *(*run)(void);
} CHECKS[] = {
    {"input.init", "yes", input_init},
    {"mm.lobby-list", CALL_OK, lobby_list},
    {"mm.lobby-data-count", "number", lobby_data_count},
    {"net.p2p-session-state", "done", p2p_session_state},
    {"servers.lan", "refresh-complete", lan_servers},
};

// --------------------------------------------------------------------- main

static FARPROC need(HMODULE m, const char *name) {
    FARPROC f = GetProcAddress(m, name);
    if (!f) {
        printf("missing export: %s\n", name);
        fflush(stdout);
        ExitProcess(3);
    }
    return f;
}

// Whether callback `id` is registered: what a steam_api64.dll answers the
// client. The bridge gives the client its own function instead (D787).
static uint8_t registered(int id) {
    (void)id;
    return 1;
}

static int objects(void) {
    FILE *f = fopen("versions.txt", "r");
    if (!f) {
        printf("missing versions.txt\n");
        return 3;
    }
    char way[16], version[64];
    while (fscanf(f, "%15s %63s", way, version) == 2) {
        void *object = NULL;
        if (!strcmp(way, "client")) {
            object = create_interface(version, NULL);
        } else if (!strcmp(way, "generic")) {
            object = interface_of(version);
        } else {
            printf("versions.txt: unknown way %s\n", way);
        }
        printf("%s: object %s\n", version, object ? "yes" : "null");
    }
    fclose(f);
    return 0;
}

int main(void) {
    HMODULE dll = LoadLibraryA(CLIENT_DLL);
    if (!dll) {
        printf("load: failed, error %lu\n", GetLastError());
        return 3;
    }
    create_interface = (void *)need(dll, "CreateInterface");
    get_callback = (void *)need(dll, "Steam_BGetCallback");
    free_last_callback = (void *)need(dll, "Steam_FreeLastCallback");
    get_call_result = (void *)need(dll, "Steam_GetAPICallResult");

    // SteamClient023's slots: 0 CreateSteamPipe, 1 BReleaseSteamPipe, 2
    // ConnectToGlobalUser, 4 ReleaseUser, 22 BShutdownIfAllPipesClosed, 30
    // Set_SteamAPI_CCheckCallbackRegisteredInProcess.
    client = create_interface("SteamClient023", NULL);
    pipe_handle = client ? SLOT(client, 0, int (*)(void *))(client) : 0;
    user_handle = pipe_handle ? SLOT(client, 2, int (*)(void *, int))(client, pipe_handle) : 0;
    if (!user_handle) {
        printf("connect: no %s\n", !client ? "client" : !pipe_handle ? "pipe" : "user");
        fflush(stdout);
        if (pipe_handle) {
            SLOT(client, 1, uint8_t(*)(void *, int))(client, pipe_handle);
        }
        return 2;
    }
    SLOT(client, 30, void (*)(void *, uint8_t (*)(int)))(client, registered);
    utils = interface_of("SteamUtils010");
    if (!utils) {
        printf("connect: no SteamUtils010\n");
        return 2;
    }

    int bad = objects();
    fflush(stdout);
    for (size_t i = 0; i < sizeof CHECKS / sizeof *CHECKS; i++) {
        const char *answer = CHECKS[i].run();
        printf("%s: %s\n", CHECKS[i].name, answer);
        fflush(stdout);
        bad = bad ? bad : strcmp(answer, CHECKS[i].good) != 0;
    }

    if (input) {
        SLOT(input, 1, uint8_t(*)(void *))(input);
    }
    SLOT(client, 4, void (*)(void *, int, int))(client, pipe_handle, user_handle);
    SLOT(client, 1, uint8_t(*)(void *, int))(client, pipe_handle);
    SLOT(client, 22, uint8_t(*)(void *))(client);
    printf("shutdown: done\n");
    return bad;
}
