// level: crt
//
// M11, D1039: the Steam bridge itself against the user's running client. Run
// by `cargo xtask steam-check --bridge` as Spacewar (app 480), not by
// conformance: it needs a running, signed-in Steam client, so there are no
// goldens. The lines a good run prints are in xtask/src/steamcheck.rs.
// m11_wow64_steam_bridge.c is the same program for a 32-bit process and its
// steamclient.dll, with the same lines (`--x86`, D1180).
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
// 2. `<name>: <answer>`, for each row of CHECKS below. A row may have more than
//    one good answer, with `|` between them, where what the account or the app
//    has decides how much there is to read; the line says which it was.
// 3. `shutdown: done`.
//
// With arguments, only 2, and only the checks they name: each is a check's name,
// or the start of some with `*` behind it (`inventory.*`). versions.txt is then
// not read. Some checks use what an earlier one left and need it named too:
// input.action-events needs input.init, ugc.older-result ugc.query, every gs
// check gs.init and every html check html.browser.
//
// To add a check: write its function, add its row to CHECKS, and add its line
// to BRIDGE_CHECKS in xtask/src/steamcheck.rs (a test compares the two).
//
// Rules for every check: it prints relations only, never an ID, a name, an
// account's number or a path; every wait has an end; whatever it makes in the
// client it takes back; and nothing reaches other people or the account
// unless the user said yes to that very line (docs/steam-bridge-plan.md §10).
//
// Never call here, in any version: the bridge forwards them, so they would act
// on the user's own account, installed games or Workshop items (D1051):
// - ISteamFriends: SetPersonaName;
// - ISteamApps: MarkContentCorrupt, SetActiveBeta;
// - ISteamUserStats: ClearAchievement, ResetAllStats;
// - ISteamUGC: CreateItem, StartItemUpdate and every method that takes its
//   handle, SubmitItemUpdate, DeleteItem, SetUserItemVote, AddItemToFavorites,
//   RemoveItemFromFavorites, AddDependency, RemoveDependency, AddAppDependency,
//   RemoveAppDependency;
// - ISteamRemoteStorage: PublishWorkshopFile, CommitPublishedFileUpdate,
//   DeletePublishedFile, UpdateUserPublishedItemVote, PublishVideo,
//   SetUserPublishedFileAction.
// - ISteamGameServer (D1054), whose server the gs checks start: InitGameServer
//   with the secure flag or a query port, LogOn, SetAdvertiseServerActive and
//   EnableHeartbeats, AssociateWithClan, SendUserConnectAndAuthenticate,
//   BeginAuthSession; ISteamGameServerStats: every Set and Store method.
// - ISteamHTMLSurface (D1057): LoadURL with another address than about:blank,
//   SetCookie, CopyToClipboard and PasteFromClipboard, ViewSource and
//   OpenDeveloperTools, which open a window.
// - ISteamParties (D1058): CreateBeacon, JoinParty, OnReservationCompleted,
//   CancelReservation, ChangeNumOpenSlots, DestroyBeacon.
// - ISteamRemotePlay (D1058): BSendRemotePlayTogetherInvite,
//   BStartRemotePlayTogether, ShowRemotePlayTogetherUI and the methods for a
//   guest's input and mouse, from BEnableRemotePlayTogetherDirectInput on.
// - ISteamGameSearch (D1058): every method; the client has none today, but one that
//   comes back would look for other players.
// - ISteamMatchmakingServers: ServerFriends (D1058) and the other questions to a
//   server, which is somebody's.
// The unit tests cover those against a fake host. D1050's and D1052's lists are
// below.
//
// No check may make this process start its access to Valve's relays (D1052,
// D1058); netutils.relay-status, the last line, watches for it. So none may
// - call any lobby method of ISteamMatchmaking, which is every one but the four for
//   favourites, not even GetLobbyDataCount of the ID 0, or give a lobby's ID to
//   ISteamFriends' GetFriendCountFromSource and the like. Each first asks the
//   program for this computer's place in the relay network (callback 1200002) when
//   the client knows none, or one older than an hour, and to answer the program
//   starts relay access. steam-check fails a run in which that callback came;
// - ask for the internet, spectator or friends list of servers, which need the
//   same place. A LAN list is a broadcast and needs none.
//
// Exit code: 0 when every CHECKS row gave its good answer, 1 when one did not,
// 2 when there is no pipe or no signed-in user, 3 when the DLL, an export or
// versions.txt is missing, or an argument names no check. A `null` object does not change it: steam-check
// knows which ones to expect.
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

// The client DLL of this process's kind, and the convention of a C++ method: MSVC's
// __thiscall on x86.
#ifdef _WIN64
#define CLIENT_DLL "C:\\Program Files (x86)\\Steam\\steamclient64.dll"
#define METHOD
#define X64_OR_X86(x64, x86) (x64)
#else
#define CLIENT_DLL "C:\\Program Files (x86)\\Steam\\steamclient.dll"
#define METHOD __attribute__((thiscall))
#define X64_OR_X86(x64, x86) (x86)
#endif
#define APP 480

// Method `n` of an interface object, as the function type `type`: a pointer to a
// function, which becomes one to a method. A typedef whose type is given to a variable
// has METHOD itself.
#define SLOT(object, n, type) ((__typeof__(type) METHOD)(*(void ***)(object))[n])

// CallbackMsg_t in the Windows layout (D788).
typedef struct {
    int32_t user;
    int32_t id;
    void *param;
    int32_t size;
} CallbackMsg;
_Static_assert(sizeof(CallbackMsg) == X64_OR_X86(24, 16), "CallbackMsg_t on Windows");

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

// Wait up to 20 seconds for a call to complete with the struct of callback
// `id`, `size` bytes in the Windows layout: CALL_OK, or what went wrong. The
// result can then be read, once: the client keeps it for no second reader
// (D1041).
static const char *wait_completed(uint64_t call, int id, int size) {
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
    return c.id != id || c.size != (uint32_t)size ? "another-struct" : CALL_OK;
}

// The same, with the result read into `out`.
static const char *wait_call(uint64_t call, int id, void *out, int size) {
    const char *r = wait_completed(call, id, size);
    if (strcmp(r, CALL_OK)) {
        return r;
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

// The user's own ID, never printed: SteamUser023 2, GetSteamID, a CSteamID
// through MSVC's hidden pointer.
static uint64_t own_id(void) {
    void *user = interface_of("SteamUser023");
    uint64_t me = 0;
    if (user) {
        SLOT(user, 2, uint64_t * (*)(void *, uint64_t *))(user, &me);
    }
    return me;
}

// D915: SteamNetworking006 6, GetP2PSessionState, about the user's own ID: a
// read, with whom no session is open. The client answers false and writes the
// whole struct all the same (observed), which tells its false from the 0 of a
// call that failed in the bridge.
static const char *p2p_session_state(void) {
    void *net = interface_of("SteamNetworking006");
    uint64_t me = own_id();
    if (!net || !me) {
        return "null";
    }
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
    void(METHOD *responded)(ListResponse *self, void *request, int server);
    void(METHOD *failed)(ListResponse *self, void *request, int server);
    void(METHOD *complete)(ListResponse *self, void *request, int response);
} ListResponseVtbl;
struct ListResponse {
    const ListResponseVtbl *vtbl;
    void *request;
    DWORD thread;
    int completed;
};
static void METHOD list_server(ListResponse *self, void *request, int server) { (void)self, (void)request, (void)server; }
static void METHOD list_complete(ListResponse *self, void *request, int response) {
    (void)response;
    self->completed = request == self->request && GetCurrentThreadId() == self->thread ? 1 : -1;
}
static const ListResponseVtbl LIST_VTBL = {list_server, list_server, list_complete};

// `frames`: only SteamUtils010 14, RunFrame, runs here, and no callback is asked
// for: the answers then arrive through that method alone (D1044).
static const char *lan_list(int frames) {
    void *servers = interface_of("SteamMatchMakingServers003");
    if (!servers) {
        return "null";
    }
    static ListResponse lists[2] = {{&LIST_VTBL, NULL, 0, 0}, {&LIST_VTBL, NULL, 0, 0}};
    ListResponse *lan = &lists[frames];
    lan->thread = GetCurrentThreadId();
    // 1 RequestLANServerList, 6 ReleaseRequest.
    lan->request = SLOT(servers, 1, void *(*)(void *, uint32_t, ListResponse *))(servers, APP, lan);
    if (!lan->request) {
        return "no-request";
    }
    for (int i = 0; i < 400 && !lan->completed; i++) {
        if (frames) {
            SLOT(utils, 14, void (*)(void *))(utils);
        } else {
            pump(NULL, NULL);
        }
        Sleep(50);
    }
    SLOT(servers, 6, void (*)(void *, void *))(servers, lan->request);
    return lan->completed > 0 ? "refresh-complete" : lan->completed ? "wrong-call" : "timeout";
}
static const char *lan_servers(void) { return lan_list(0); }
static const char *lan_by_frames(void) { return lan_list(1); }

// D1044: SteamInput 8, EnableActionEventCallbacks, set through SteamInput007,
// replaced through 005 and cleared with NULL, with 3, RunFrame, after each. An
// event comes only from a controller whose action changed, so without one this
// shows that the calls are taken, not that an event arrives; one that does is
// checked, from a callback that runs RunFrame itself, and counted on stderr.
#pragma pack(push, 1)
typedef struct { // SteamInputActionEvent_t
    uint64_t controller;
    int32_t type;
    uint64_t action;
    uint8_t data[13];
} ActionEvent;
#pragma pack(pop)
_Static_assert(sizeof(ActionEvent) == 33, "SteamInputActionEvent_t is 33 bytes");
static DWORD event_thread;
static int events[2], bad_events;
static void on_event(int which, const ActionEvent *e) {
    static int inside;
    events[which]++;
    bad_events += !event_thread || GetCurrentThreadId() != event_thread || !e->controller || (e->type & ~1);
    if (!inside++) {
        SLOT(input, 3, void (*)(void *, uint8_t))(input, 1);
    }
    inside--;
}
static void first_event(ActionEvent *e) { on_event(0, e); }
static void second_event(ActionEvent *e) { on_event(1, e); }

static const char *action_events(void) {
    void *five = interface_of("SteamInput005");
    if (!input || !five) {
        return "null";
    }
    static const struct {
        int old;
        void (*callback)(ActionEvent *);
    } STEPS[] = {{0, first_event}, {1, second_event}, {0, NULL}};
    for (int s = 0; s < 3; s++) {
        void *i = STEPS[s].old ? five : input;
        int before[2] = {events[0], events[1]};
        SLOT(i, 8, void (*)(void *, void (*)(ActionEvent *)))(i, STEPS[s].callback);
        event_thread = GetCurrentThreadId();
        for (int n = 0; n < 10; n++) {
            SLOT(i, 3, void (*)(void *, uint8_t))(i, 1);
            Sleep(10);
        }
        event_thread = 0;
        if ((s != 0 && events[0] != before[0]) || (s != 1 && events[1] != before[1])) {
            return "wrong-callback";
        }
    }
    if (events[0] + events[1]) {
        fprintf(stderr, "input.action-events: %d arrived\n", events[0] + events[1]);
    }
    return bad_events ? "wrong-event" : "accepted";
}

// D1040: reads that answer without the servers. A method that is not bridged
// returns 0, so each check wants what a 0 is not, where the method allows it.

// SteamUtils011 3, GetServerRealTime: Steam's clock, within a day of this
// machine's.
static const char *server_time(void) {
    void *u = interface_of("SteamUtils011");
    if (!u) {
        return "null";
    }
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    int64_t local = (((int64_t)now.dwHighDateTime << 32 | now.dwLowDateTime) - 116444736000000000) / 10000000;
    int64_t off = (int64_t)SLOT(u, 3, uint32_t(*)(void *))(u) - local;
    return off > -86400 && off < 86400 ? "near-local-time" : "far";
}

// SteamUtils011 0, GetSecondsSinceAppActive, of a program that just started:
// 0 is a good answer, so this shows only that it is not garbage.
static const char *app_active(void) {
    void *u = interface_of("SteamUtils011");
    if (!u) {
        return "null";
    }
    return SLOT(u, 0, uint32_t(*)(void *))(u) < 3600 ? "under-an-hour" : "over-an-hour";
}

// A uint8 return, read as 32 bits: SteamUtils010 8, GetCurrentBatteryPower, a
// percentage or 255 on mains.
static const char *battery(void) {
    uint32_t v = SLOT(utils, 8, uint32_t(*)(void *))(utils);
    return v == 255 || (v > 0 && v <= 100) ? "percent-or-mains" : v ? "garbage" : "zero";
}

// An int16 argument and return: SteamFriends018 12, GetFriendsGroupIDByIndex,
// past the end is k_FriendsGroupID_Invalid, -1; 13, GetFriendsGroupName, of
// that group is NULL, whatever the register's or the stack word's upper bits hold.
static const char *friends_group(void) {
    void *f = interface_of("SteamFriends018");
    if (!f) {
        return "null";
    }
    int id = SLOT(f, 12, int (*)(void *, int))(f, 100000);
    const char *name = SLOT(f, 13, const char *(*)(void *, uintptr_t))(f, (uintptr_t)0xEEEEEEEEEEEEFFFF);
    return id != -1 ? "not-invalid" : name ? "named" : "invalid";
}

// The user's own small avatar: SteamFriends018 33, GetSmallFriendAvatar, then
// SteamUtils011 5 and 6, GetImageSize and GetImageRGBA, which write in place.
static const char *avatar_pixels(void) {
    void *f = interface_of("SteamFriends018"), *u = interface_of("SteamUtils011");
    uint64_t me = own_id();
    if (!f || !u || !me) {
        return "null";
    }
    int image = SLOT(f, 33, int (*)(void *, uint64_t))(f, me);
    uint32_t w = 0, h = 0;
    if (!SLOT(u, 5, uint8_t(*)(void *, int, uint32_t *, uint32_t *))(u, image, &w, &h) || !w || w > 64 || !h || h > 64) {
        return "no-size";
    }
    static uint8_t rgba[64 * 64 * 4 + 1];
    memset(rgba, 0xEE, sizeof rgba);
    uint32_t bytes = w * h * 4, written = 0;
    if (!SLOT(u, 6, uint8_t(*)(void *, int, void *, int))(u, image, rgba, (int)bytes)) {
        return "no-pixels";
    }
    for (uint32_t i = 0; i < bytes; i++) {
        written |= rgba[i] != 0xEE;
    }
    return !written ? "not-written" : rgba[bytes] != 0xEE ? "past-the-end" : "written";
}

// SteamUtils011 30 and 31, InitFilterText(options) and FilterText(context,
// source, in, out, size), and SteamUtils009's older pair: InitFilterText()
// and FilterText(out, size, in, legal only). Harmless words come back as they
// are.
static const char *filter_text(void) {
    static const char WORDS[] = "plain words";
    char a[64] = "", b[64] = "";
    void *n = interface_of("SteamUtils011"), *o = interface_of("SteamUtils009");
    if (!n || !o) {
        return "null";
    }
    SLOT(n, 30, uint8_t(*)(void *, uint32_t))(n, 0);
    SLOT(n, 31, int (*)(void *, int, uint64_t, const char *, char *, uint32_t))(n, 0, own_id(), WORDS, a, sizeof a);
    SLOT(o, 31, uint8_t(*)(void *))(o);
    SLOT(o, 32, int (*)(void *, char *, uint32_t, const char *, uint8_t))(o, b, sizeof b, WORDS, 0);
    return strcmp(a, WORDS) ? "changed-by-011" : strcmp(b, WORDS) ? "changed-by-009" : "unchanged";
}

// D1041: GetAPICallResult(call, buffer, size, id, failed) of each SteamUtils
// version gives what Steam_GetAPICallResult gives, in the Windows layout. The
// client gives a result once, so each entry point reads a call of its own.
// The calls: STEAMREMOTESTORAGE_INTERFACE_VERSION016 39,
// GetPublishedFileDetails(id, max age), about a workshop item that does not
// exist, a read. RemoteStorageGetPublishedFileDetailsResult_t (1318), 9760
// bytes on Windows, 9748 on Linux, repeats the ID it was asked, at 8 on
// Windows and at 4 on Linux. The members after it are not the item's, which
// has none, but whatever the client's memory held: they are not compared.
static const char *api_call_result(void) {
    static const struct {
        const char *version;
        int slot;
    } UTILS[] = {{"SteamUtils007", 13}, {"SteamUtils009", 13}, {"SteamUtils010", 13}, {"SteamUtils011", 12}};
    enum { WAYS = 1 + sizeof UTILS / sizeof *UTILS, SIZE = 9760, HEAD = 16 };
    static const uint64_t ITEM = 0x1122334455667788;
    static uint8_t out[WAYS][SIZE + 1];
    void *storage = interface_of("STEAMREMOTESTORAGE_INTERFACE_VERSION016");
    if (!storage) {
        return "null";
    }
    for (int i = 0; i < WAYS; i++) {
        uint64_t call = SLOT(storage, 39, uint64_t(*)(void *, uint64_t, uint32_t))(storage, ITEM, 0);
        const char *r = wait_completed(call, 1318, SIZE);
        if (strcmp(r, CALL_OK)) {
            return r;
        }
        memset(out[i], 0xEE, sizeof out[i]);
        uint8_t got, failed = 0xEE;
        if (!i) {
            got = get_call_result(pipe_handle, call, out[i], SIZE, 1318, &failed);
        } else {
            void *u = interface_of(UTILS[i - 1].version);
            typedef uint8_t (*GetResult)(void *, uint64_t, void *, int, int, uint8_t *);
            got = u ? SLOT(u, UTILS[i - 1].slot, GetResult)(u, call, out[i], SIZE, 1318, &failed) : 0;
        }
        if (!got || failed) {
            return !got ? "no-result" : "failed";
        }
        if (memcmp(out[i] + 8, &ITEM, 8) || out[i][SIZE] != 0xEE) {
            return "not-the-windows-layout";
        }
        if (memcmp(out[i], out[0], HEAD)) {
            return "not-the-exports";
        }
    }
    return "same-as-export";
}

// The user's level, compared, not printed: SteamUser023 24, SteamUser017 23,
// GetPlayerSteamLevel.
static const char *user_level(void) {
    void *n = interface_of("SteamUser023"), *o = interface_of("SteamUser017");
    if (!n || !o) {
        return "null";
    }
    int level = SLOT(n, 24, int (*)(void *))(n);
    return level < 0 ? "negative" : level != SLOT(o, 23, int (*)(void *))(o) ? "differs-in-017" : "same-in-017";
}

// STEAMAPPS_INTERFACE_VERSION009 31, GetBetaInfo of the first branch, with the
// eighth argument 008 lacks (the time of the last update).
static const char *beta_info(void) {
    void *apps = interface_of("STEAMAPPS_INTERFACE_VERSION009");
    if (!apps) {
        return "null";
    }
    uint32_t flags = 0, build = 0, updated = 0xEEEEEEEE;
    char name[64] = "", text[64] = "";
    typedef uint8_t (*BetaInfo)(void *, int, uint32_t *, uint32_t *, char *, int, char *, int, uint32_t *);
    if (!SLOT(apps, 31, BetaInfo)(apps, 0, &flags, &build, name, sizeof name, text, sizeof text, &updated)) {
        return "no";
    }
    return !name[0] ? "no-name" : updated == 0xEEEEEEEE ? "time-not-written" : "name-and-time";
}

// D1040: call results and a callback. What Steam's servers answer is not the
// bridge's: a call that ran and failed is delivered all the same.
static const char *delivered(const char *answer) {
    return !strcmp(answer, CALL_OK) || !strcmp(answer, "failed") ? "delivered" : answer;
}

// SteamUser023 21, RequestEncryptedAppTicket: The Witcher 3's call. The
// ticket stays in the client; EncryptedAppTicketResponse_t (154) holds an
// EResult, never 0 (once a minute it is a refusal, k_EResultLimitExceeded).
static const char *encrypted_ticket(void) {
    void *user = interface_of("SteamUser023");
    if (!user) {
        return "null";
    }
    int32_t result = -1;
    uint64_t call = SLOT(user, 21, uint64_t(*)(void *, void *, int))(user, NULL, 0);
    const char *r = delivered(wait_call(call, 154, &result, sizeof result));
    return result ? r : "zero-result";
}

// STEAMAPPS_INTERFACE_VERSION009 25, GetFileDetails of a file Spacewar has
// not: FileDetailsResult_t (1023), 36 bytes on Linux, 40 on Windows.
static const char *file_details(void) {
    void *apps = interface_of("STEAMAPPS_INTERFACE_VERSION009");
    if (!apps) {
        return "null";
    }
    uint8_t details[40];
    uint64_t call = SLOT(apps, 25, uint64_t(*)(void *, const char *))(apps, "minwine-no-such-file");
    return delivered(wait_call(call, 1023, details, sizeof details));
}

// SteamFriends017 76, RequestEquippedProfileItems of the user's own profile:
// EquippedProfileItems_t (351), whose ID, after the EResult, is the user's.
static const char *equipped_items(void) {
    void *f = interface_of("SteamFriends017");
    uint64_t me = own_id(), id = 0;
    if (!f || !me) {
        return "null";
    }
    uint8_t items[20] = {0};
    const char *r = delivered(wait_call(SLOT(f, 76, uint64_t(*)(void *, uint64_t))(f, me), 351, items, sizeof items));
    memcpy(&id, items + 4, 8);
    return strcmp(r, "delivered") ? r : id == me ? "own-id" : "another-id";
}

// SteamUser023 13, GetAuthSessionTicket(buffer, size, written, identity): the
// callback GetAuthSessionTicketResponse_t (163) names the ticket's handle; 17,
// CancelAuthTicket, takes it back. Nobody is given the ticket.
typedef struct {
    uint32_t ticket;
    int seen;
} Ticket;
static void ticket_response(const CallbackMsg *msg, void *context) {
    Ticket *t = context;
    uint32_t handle;
    if (msg->id == 163 && msg->size == 8) {
        memcpy(&handle, msg->param, 4);
        t->seen |= handle == t->ticket;
    }
}
static const char *session_ticket(void) {
    void *user = interface_of("SteamUser023");
    if (!user) {
        return "null";
    }
    static uint8_t bytes[1024];
    uint32_t written = 0;
    typedef uint32_t (*GetTicket)(void *, void *, int, uint32_t *, void *);
    Ticket t = {SLOT(user, 13, GetTicket)(user, bytes, sizeof bytes, &written, NULL), 0};
    if (!t.ticket || !written || written > sizeof bytes) {
        return "no-ticket";
    }
    for (int i = 0; i < 200 && !t.seen; i++) {
        pump(ticket_response, &t);
        Sleep(50);
    }
    SLOT(user, 17, void (*)(void *, uint32_t))(user, t.ticket);
    return t.seen ? "callback" : "timeout";
}

// D1042: float arguments, on Spacewar's own stat MaxFeetTraveled (the user's
// yes to stat writes: Q20), then StoreStats, whose UserStatsStored_t (1102)
// says that Steam took it.
//
// Spacewar's float stats are increment-only (its schema in the client's
// cache), so a higher value could never be taken back, and none is written.
// The rule makes a test of its own: the client compares what it gets with the
// user's value. In each UserStats version SetStatFloat of a lower value is
// refused and changes nothing, which no zero or stale register would be, and
// of the user's own is taken and reads back bit for bit. That is what is
// stored: the account ends as it began.
#define FEET "MaxFeetTraveled"
typedef struct {
    int result; // the EResult, 0 until it comes
} Stored;
static void stats_stored(const CallbackMsg *msg, void *context) {
    uint64_t game;
    // The game's ID (its app is the low 24 bits), then the EResult.
    if (msg->id == 1102 && msg->size == 16) {
        memcpy(&game, msg->param, 8);
        if ((game & 0xFFFFFF) == APP) {
            memcpy(&((Stored *)context)->result, (char *)msg->param + 8, 4);
        }
    }
}
static const char *set_float(void) {
    static const struct {
        const char *version;
        int get, set; // GetStatFloat, SetStatFloat
    } STATS[] = {{"STEAMUSERSTATS_INTERFACE_VERSION011", 1, 3},
                 {"STEAMUSERSTATS_INTERFACE_VERSION012", 1, 3},
                 {"STEAMUSERSTATS_INTERFACE_VERSION013", 0, 2}};
    enum { VERSIONS = sizeof STATS / sizeof *STATS };
    typedef uint8_t(METHOD *Get)(void *, const char *, float *);
    typedef uint8_t(METHOD *Set)(void *, const char *, float);
    void *stats[VERSIONS];
    for (int i = 0; i < VERSIONS; i++) {
        stats[i] = interface_of(STATS[i].version);
        if (!stats[i]) {
            return "null";
        }
    }
    void *last = stats[VERSIONS - 1];
    Get get = SLOT(last, STATS[VERSIONS - 1].get, Get);
    Set set = SLOT(last, STATS[VERSIONS - 1].set, Set);

    // 011's 0, RequestCurrentStats; the user's stats are here once one reads.
    SLOT(stats[0], 0, uint8_t(*)(void *))(stats[0]);
    float own = 0, now;
    int ready = 0;
    for (int i = 0; i < 200 && !(ready = get(last, FEET, &own)); i++) {
        pump(NULL, NULL);
        Sleep(50);
    }
    if (!ready) {
        return "no-stat";
    }
    const char *wrong = NULL;
    for (int i = 0; i < VERSIONS && !wrong; i++) {
        Set set_one = SLOT(stats[i], STATS[i].set, Set);
        if (set_one(stats[i], FEET, own * 0.75f - 1.625f)) {
            wrong = "lower-taken";
        } else if (!set_one(stats[i], FEET, own)) {
            wrong = "not-set";
        } else if (!SLOT(stats[i], STATS[i].get, Get)(stats[i], FEET, &now) || memcmp(&now, &own, 4)) {
            wrong = "another-value";
        }
    }
    // The user's value, whatever happened, before anything is stored.
    if (!set(last, FEET, own) || !get(last, FEET, &now) || memcmp(&now, &own, 4)) {
        return "not-restored";
    }
    if (wrong) {
        return wrong;
    }
    // 013's 9, StoreStats.
    Stored s = {0};
    if (!SLOT(last, 9, uint8_t(*)(void *))(last)) {
        return "no-store";
    }
    for (int i = 0; i < 400 && !s.result; i++) {
        pump(stats_stored, &s);
        Sleep(50);
    }
    if (!get(last, FEET, &now) || memcmp(&now, &own, 4)) {
        return "changed-by-the-store";
    }
    return s.result == 1 ? "stored" : s.result ? "refused" : "no-callback";
}

// D1043: what the client says of files, in the process's own form. A path is
// UTF-8 (Valve's); the W functions take it.

// The path as the W functions want it, or 0 when it is no whole DOS path: a
// letter of the prefix's two drives, backslashes only, none at the end.
static int dos_form(const char *path, WCHAR *wide, int room) {
    size_t n = strlen(path);
    if (n < 4 || (path[0] != 'C' && path[0] != 'Z') || path[1] != ':' || path[2] != '\\' || path[n - 1] == '\\' ||
        strchr(path, '/')) {
        return 0;
    }
    return MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, wide, room);
}

// STEAMAPPS_INTERFACE_VERSION009 18, GetAppInstallDir(app, buffer, size), of
// the first app below that 19, BIsAppInstalled, says is here: Spacewar, else
// tools of Steam's own and games minwine is tried with. The answer counts the
// NUL, a short buffer is cut and ended without another count (D1043), and the
// folder opens under the very name GetFinalPathNameByHandle has for it, as a
// game that compares it with its own module's path needs.
static const char *install_dir(void) {
    static const int32_t APPS[] = {APP, 228980, 1070560, 1628350, 1493710, 292030, 1593500, 1903340};
    void *apps = interface_of("STEAMAPPS_INTERFACE_VERSION009");
    if (!apps) {
        return "null";
    }
    size_t i = 0, count = sizeof APPS / sizeof *APPS;
    while (i < count && !SLOT(apps, 19, uint8_t(*)(void *, int32_t))(apps, APPS[i])) {
        i++;
    }
    if (i == count) {
        return "no-app-here";
    }
    typedef uint32_t (*InstallDir)(void *, int32_t, char *, uint32_t);
    static char path[4096], cut[9];
    static WCHAR wide[4096], final[4096 + 4];
    memset(cut, 0x7E, sizeof cut);
    uint32_t n = SLOT(apps, 18, InstallDir)(apps, APPS[i], path, sizeof path);
    if (!n || n > sizeof path || n != strlen(path) + 1) {
        return n ? "wrong-count" : "empty";
    }
    if (!dos_form(path, wide, 4096)) {
        return "not-dos";
    }
    if (SLOT(apps, 18, InstallDir)(apps, APPS[i], cut, 8) != n || memcmp(cut, path, 7) || cut[7] || cut[8] != 0x7E) {
        return "short-buffer";
    }
    HANDLE dir = CreateFileW(wide, 0, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (dir == INVALID_HANDLE_VALUE) {
        return "does-not-open";
    }
    DWORD len = GetFinalPathNameByHandleW(dir, final, sizeof final / sizeof *final, 0);
    CloseHandle(dir);
    return len <= 4 || wcscmp(final + 4, wide) ? "another-name" : "dos-path";
}

// SteamInput007's pictures of a button, 23, GetGlyphPNGForActionOrigin(origin,
// size, flags), and 41, GetGlyphForXboxOrigin(origin): strings the client
// owns, so the same pointer each time, and files a game opens.
static const char *glyph(void) {
    if (!input) {
        return "null";
    }
    static WCHAR wide[4096];
    for (int i = 0; i < 2; i++) {
        const char *path[2];
        for (int j = 0; j < 2; j++) {
            path[j] = i ? SLOT(input, 41, const char *(*)(void *, int))(input, 0)
                        : SLOT(input, 23, const char *(*)(void *, int, int, uint32_t))(input, 1, 1, 0);
        }
        if (!path[0]) {
            return "no-path";
        }
        if (path[0] != path[1]) {
            return "another-pointer";
        }
        if (!dos_form(path[0], wide, 4096)) {
            return "not-dos";
        }
        HANDLE file = CreateFileW(wide, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
        if (file == INVALID_HANDLE_VALUE) {
            return i ? "xbox-does-not-open" : "png-does-not-open";
        }
        CloseHandle(file);
    }
    return "dos-path";
}

// D1045: ISteamUserStats' call results and LeaderboardEntry_t, all reads.

// The game ID a call result begins with is Spacewar's, and its EResult, at 8,
// is there: what Steam's servers say about the stats is not the bridge's.
static const char *own_result(uint64_t call, int id) {
    struct {
        uint64_t game;
        int32_t result;
        uint32_t padding;
    } r = {0, 0, 0};
    const char *answer = delivered(wait_call(call, id, &r, sizeof r));
    return strcmp(answer, "delivered") ? answer : (r.game & 0xFFFFFF) != APP ? "another-game" : r.result ? answer : "zero-result";
}
// STEAMUSERSTATS_INTERFACE_VERSION013 32, GetNumberOfCurrentPlayers:
// NumberOfCurrentPlayers_t (1107), a bool and a count, which is not printed.
// 33, RequestGlobalAchievementPercentages, and 37, RequestGlobalStats(days):
// GlobalAchievementPercentagesReady_t (1110) and GlobalStatsReceived_t (1112).
static const char *player_count(void) {
    void *stats = interface_of("STEAMUSERSTATS_INTERFACE_VERSION013");
    if (!stats) {
        return "null";
    }
    int32_t r[2] = {0, -1};
    const char *answer = wait_call(SLOT(stats, 32, uint64_t(*)(void *))(stats), 1107, r, sizeof r);
    return strcmp(answer, CALL_OK) ? answer : (r[0] & 0xFF) != 1 ? "no-success" : r[1] > 0 ? "counted" : "none";
}
static const char *global_stats(void) {
    void *stats = interface_of("STEAMUSERSTATS_INTERFACE_VERSION013");
    if (!stats) {
        return "null";
    }
    const char *r = own_result(SLOT(stats, 33, uint64_t(*)(void *))(stats), 1110);
    return strcmp(r, "delivered") ? r : own_result(SLOT(stats, 37, uint64_t(*)(void *, int))(stats, 1), 1112);
}

// Spacewar's leaderboard "Feet Traveled": found, never created, and nothing is
// uploaded. Its first three entries are asked for, and each UserStats version's
// GetDownloadedLeaderboardEntry(entries, index, entry, details, max) reads them.
// An entry names a player: it is compared, never printed. About an index past
// the last the client answers false and writes an entry all the same, the
// Windows client too (D1049): no byte behind the struct either way.
typedef struct {
    uint64_t player;
    int32_t rank, score, details;
    uint32_t padding;
    uint64_t ugc;
    uint8_t guard[8];
} Entry; // LeaderboardEntry_t, 32 bytes on Windows, and what lies behind it
_Static_assert(offsetof(Entry, ugc) == 24 && offsetof(Entry, guard) == 32, "the Windows layout");
static const char *leaderboard(void) {
    static const struct {
        const char *version;
        int slot;
    } STATS[] = {{"STEAMUSERSTATS_INTERFACE_VERSION011", 30},
                 {"STEAMUSERSTATS_INTERFACE_VERSION012", 30},
                 {"STEAMUSERSTATS_INTERFACE_VERSION013", 29}};
    enum { VERSIONS = sizeof STATS / sizeof *STATS, ASKED = 3, DETAILS = 64 };
    typedef uint8_t(METHOD *GetEntry)(void *, uint64_t, int, void *, int32_t *, int);
    void *last = interface_of("STEAMUSERSTATS_INTERFACE_VERSION013");
    if (!last) {
        return "null";
    }
    // 22 FindLeaderboard: LeaderboardFindResult_t (1104).
    struct {
        uint64_t board;
        uint8_t found[8];
    } find = {0, {0}};
    const char *r = wait_call(SLOT(last, 22, uint64_t(*)(void *, const char *))(last, "Feet Traveled"), 1104, &find, sizeof find);
    if (strcmp(r, CALL_OK) || find.found[0] != 1 || !find.board) {
        return strcmp(r, CALL_OK) ? r : "not-found";
    }
    // 27 DownloadLeaderboardEntries(board, global, first, last):
    // LeaderboardScoresDownloaded_t (1105).
    struct {
        uint64_t board, entries;
        int32_t count;
        uint32_t padding;
    } scores = {0, 0, 0, 0};
    typedef uint64_t (*Download)(void *, uint64_t, int, int, int);
    r = wait_call(SLOT(last, 27, Download)(last, find.board, 0, 1, ASKED), 1105, &scores, sizeof scores);
    if (strcmp(r, CALL_OK) || scores.board != find.board || !scores.entries) {
        return strcmp(r, CALL_OK) ? r : "another-board";
    }
    if (scores.count < 1 || scores.count > ASKED) {
        return "wrong-count";
    }
    // The client frees the entries once all were read: the last one is read last.
    Entry blank, e, first[ASKED];
    int32_t details[DETAILS + 1];
    memset(&blank, 0xEE, sizeof blank);
    for (int i = 0; i < scores.count; i++) {
        for (int v = 0; v < VERSIONS; v++) {
            void *stats = interface_of(STATS[v].version);
            if (!stats) {
                return "null";
            }
            GetEntry get = SLOT(stats, STATS[v].slot, GetEntry);
            e = blank;
            memset(details, 0xEE, sizeof details);
            if (get(stats, scores.entries, scores.count, &e, details, DETAILS)) {
                return "an-entry-too-many";
            }
            if (memcmp(e.guard, blank.guard, sizeof e.guard)) {
                return "past-the-end";
            }
            e = blank;
            // Without a details array its size is 0 (the reference).
            if (!get(stats, scores.entries, i, &e, v ? details : NULL, v ? DETAILS : 0)) {
                return "no-entry";
            }
            if (memcmp(e.guard, blank.guard, sizeof e.guard) || (uint32_t)details[DETAILS] != 0xEEEEEEEE) {
                return "past-the-end";
            }
            // An individual account of the public universe, the rank asked for.
            if (e.player >> 52 != 0x011 || e.rank != i + 1 || e.score < 0 || e.details < 0 || e.details > DETAILS) {
                return "not-an-entry";
            }
            if (e.padding != 0xEEEEEEEE || e.ugc == blank.ugc) {
                return "not-the-windows-layout";
            }
            if (!v) {
                first[i] = e;
            } else if (memcmp(&e, &first[i], sizeof e)) {
                return "differs-by-version";
            }
        }
    }
    return "entries-read";
}

// D1045: the action data of every Steam Input version, for no controller: a
// struct through MSVC's hidden pointer, of 2, 13 and 40 bytes, and nothing
// behind it. ISteamController versions share it.
static const char *action_data(void) {
    static const struct {
        const char *version;
        int slots[3]; // GetDigitalActionData, GetAnalogActionData, GetMotionData
    } INPUTS[] = {{"SteamInput005", {17, 21, 29}},
                  {"SteamInput006", {17, 21, 29}},
                  {"SteamInput007", {17, 21, 29}},
                  {"SteamController006", {13, 16, 25}},
                  {"SteamController008", {12, 15, 20}}};
    static const size_t SIZES[] = {2, 13, 40};
    if (!input) {
        return "null";
    }
    for (size_t i = 0; i < sizeof INPUTS / sizeof *INPUTS; i++) {
        void *object = interface_of(INPUTS[i].version);
        if (!object) {
            return "null";
        }
        for (int k = 0; k < 3; k++) {
            uint8_t data[48], unwritten[48];
            memset(data, 0xEE, sizeof data);
            memset(unwritten, 0xEE, sizeof unwritten);
            int slot = INPUTS[i].slots[k];
            void *ret = k == 2 ? SLOT(object, slot, void *(*)(void *, void *, uint64_t))(object, data, 0)
                               : SLOT(object, slot, void *(*)(void *, void *, uint64_t, uint64_t))(object, data, 0, 0);
            if (ret != data || !memcmp(data, unwritten, SIZES[k])) {
                return "not-written";
            }
            if (memcmp(data + SIZES[k], unwritten, sizeof data - SIZES[k])) {
                return k == 0 ? "past-the-digital" : k == 1 ? "past-the-analog" : "past-the-motion";
            }
        }
    }
    return "in-the-struct";
}

// D1046: reads of what the user's answers opened. Nothing here records,
// invites, writes or opens anything.

// IsOverlayEnabled and BOverlayNeedsPresent, the client's own answer in each
// SteamUtils version. No overlay is in this process, so both are most likely
// false, which is also what a call that was not made returns: that it was made
// is what the log's missing "not bridged" line says.
static const char *overlay_state(void) {
    static const struct {
        const char *version;
        int enabled, present;
    } UTILS[] = {{"SteamUtils007", 17, 18}, {"SteamUtils009", 17, 18}, {"SteamUtils010", 17, 18}, {"SteamUtils011", 16, 17}};
    int first = -1;
    for (size_t i = 0; i < sizeof UTILS / sizeof *UTILS; i++) {
        void *u = interface_of(UTILS[i].version);
        if (!u) {
            return "null";
        }
        int enabled = SLOT(u, UTILS[i].enabled, uint8_t(*)(void *))(u);
        int present = SLOT(u, UTILS[i].present, uint8_t(*)(void *))(u);
        if (enabled > 1 || present > 1) {
            return "not-a-bool";
        }
        if (first >= 0 && first != (enabled << 1 | present)) {
            return "differs-by-version";
        }
        first = enabled << 1 | present;
    }
    return "same-in-every-version";
}

// SteamUser 9, GetAvailableVoice(compressed, uncompressed, rate), in each
// version, without StartVoiceRecording: k_EVoiceResultNotRecording (2), which
// no unmade call returns, and no bytes. The microphone stays closed.
static const char *available_voice(void) {
    static const char *const USERS[] = {"SteamUser017", "SteamUser019", "SteamUser021", "SteamUser023"};
    for (size_t i = 0; i < sizeof USERS / sizeof *USERS; i++) {
        void *user = interface_of(USERS[i]);
        if (!user) {
            return "null";
        }
        uint32_t bytes = 0;
        int r = SLOT(user, 9, int (*)(void *, uint32_t *, uint32_t *, uint32_t))(user, &bytes, NULL, 0);
        if (r != 2 || bytes) {
            return r == 0 ? "ok" : r == 1 ? "not-initialized" : r == 2 ? "bytes" : r == 3 ? "no-data" : "another-result";
        }
    }
    return "not-recording";
}

// SteamUtils 11 (10 in 011), IsAPICallCompleted(0, failed): what a program
// that keeps the 0, k_uAPICallInvalid, of a call that was not made learns from
// asking.
static const char *no_call(void) {
    void *u = interface_of("SteamUtils011");
    if (!u) {
        return "null";
    }
    uint8_t failed = 0xEE;
    uint8_t completed = SLOT(utils, 11, uint8_t(*)(void *, uint64_t, uint8_t *))(utils, 0, &failed);
    uint8_t failed_too = 0xEE;
    if (SLOT(u, 10, uint8_t(*)(void *, uint64_t, uint8_t *))(u, 0, &failed_too) != completed || failed != failed_too) {
        return "differs-in-011";
    }
    return completed ? (failed == 1 ? "failed" : "completed") : failed == 1 ? "failed-not-completed" : "not-completed";
}

// D1047: the small interfaces, reads only. No screenshot is made, no player
// touched, no music remote registered and no event put on a timeline. A 0 is a
// good answer of music.read, parental.read and screenshots.hooked: that those
// calls were made is what the log's missing "not bridged" lines say.

// STEAMAPPLIST_INTERFACE_VERSION001 0, GetNumInstalledApps, 1,
// GetInstalledApps(ids, max), then for Spacewar 2, GetAppName, and 3,
// GetAppInstallDir(app, buffer, size). A client that keeps the list from a game
// answers -1 for both, with an empty folder; one that gives it, the length. A
// call that was not made returns 0.
static const char *app_list(void) {
    void *list = interface_of("STEAMAPPLIST_INTERFACE_VERSION001");
    if (!list) {
        return "null";
    }
    static uint32_t ids[64];
    uint32_t apps = SLOT(list, 0, uint32_t(*)(void *))(list);
    if (SLOT(list, 1, uint32_t(*)(void *, uint32_t *, uint32_t))(list, ids, 64) != (apps < 64 ? apps : 64)) {
        return "another-count";
    }
    typedef int (*Text)(void *, uint32_t, char *, int);
    static char name[256], dir[4096];
    static WCHAR wide[4096];
    memset(dir, 0x7E, sizeof dir);
    if (!SLOT(list, 2, Text)(list, APP, name, sizeof name)) {
        return "no-name-answer";
    }
    int n = SLOT(list, 3, Text)(list, APP, dir, sizeof dir);
    if (n == -1) {
        return dir[0] || dir[1] != 0x7E ? "folder-not-empty" : "consistent";
    }
    return n <= 0 || !memchr(dir, 0, sizeof dir) || !dos_form(dir, wide, 4096) ? "not-a-folder" : "consistent";
}

// STEAMMUSIC_INTERFACE_VERSION001 0, BIsEnabled, 1, BIsPlaying, 2,
// GetPlaybackStatus (0 to 3), and 8, GetVolume, a float in xmm0: 0 to 1.
static const char *music_state(void) {
    void *music = interface_of("STEAMMUSIC_INTERFACE_VERSION001");
    if (!music) {
        return "null";
    }
    uint32_t enabled = SLOT(music, 0, uint8_t(*)(void *))(music), playing = SLOT(music, 1, uint8_t(*)(void *))(music);
    int status = SLOT(music, 2, int (*)(void *))(music);
    // What a call that leaves xmm0 alone would return.
    volatile float stale = 7.5f;
    float volume = stale;
    volume = SLOT(music, 8, float (*)(void *))(music);
    if (enabled > 1 || playing > 1 || status < 0 || status > 3) {
        return "not-a-state";
    }
    return volume >= 0 && volume <= 1 ? "state-and-volume" : "not-a-volume";
}

// STEAMPARENTALSETTINGS_INTERFACE_VERSION001 0 and 1, BIsParentalLockEnabled and
// BIsParentalLockLocked, 2 and 4, whether Spacewar and each of the first features
// is blocked. Nothing is locked or blocked without a lock.
static const char *parental(void) {
    void *p = interface_of("STEAMPARENTALSETTINGS_INTERFACE_VERSION001");
    if (!p) {
        return "null";
    }
    typedef uint8_t (*Ask)(void *, uint32_t);
    uint32_t enabled = SLOT(p, 0, uint8_t(*)(void *))(p), locked = SLOT(p, 1, uint8_t(*)(void *))(p);
    uint32_t blocked = SLOT(p, 2, Ask)(p, APP), all = enabled | locked | blocked | SLOT(p, 3, Ask)(p, APP);
    for (uint32_t feature = 1; feature < 16; feature++) {
        uint8_t now = SLOT(p, 4, Ask)(p, feature);
        blocked |= now;
        all |= now | SLOT(p, 5, Ask)(p, feature);
    }
    return all > 1 ? "not-a-bool" : !enabled && (locked || blocked) ? "without-a-lock" : "consistent";
}

// STEAMVIDEO_INTERFACE V002 and V007: 1, IsBroadcasting(viewers), and 2,
// GetOPFSettings of Spacewar, which is no video: GetOPFSettingsResult_t (4624)
// names it with an EResult, each time.
typedef struct {
    int seen;
} Opf;
static void opf_result(const CallbackMsg *msg, void *context) {
    int32_t r[2];
    if (msg->id == 4624 && msg->size == sizeof r) {
        memcpy(r, msg->param, sizeof r);
        ((Opf *)context)->seen += r[0] && r[1] == APP;
    }
}
static const char *video(void) {
    static const char *const VIDEOS[] = {"STEAMVIDEO_INTERFACE_V002", "STEAMVIDEO_INTERFACE_V007"};
    uint8_t live[2];
    for (int i = 0; i < 2; i++) {
        void *v = interface_of(VIDEOS[i]);
        if (!v) {
            return "null";
        }
        int viewers = -1;
        live[i] = SLOT(v, 1, uint8_t(*)(void *, int *))(v, &viewers);
        if (live[i] > 1 || (live[i] && viewers < 0)) {
            return "not-an-answer";
        }
        Opf opf = {0};
        SLOT(v, 2, void (*)(void *, uint32_t))(v, APP);
        for (int n = 0; n < 200 && !opf.seen; n++) {
            pump(opf_result, &opf);
            Sleep(50);
        }
        if (!opf.seen) {
            return "timeout";
        }
    }
    return live[0] == live[1] ? "same-in-both-versions" : "differs-by-version";
}

// STEAMSCREENSHOTS_INTERFACE_VERSION003 7, IsScreenshotsHooked: false until a
// program calls HookScreenshots, which this one does not.
static const char *screenshots_hooked(void) {
    void *s = interface_of("STEAMSCREENSHOTS_INTERFACE_VERSION003");
    return !s ? "null" : SLOT(s, 7, uint8_t(*)(void *))(s) ? "yes" : "no";
}

// STEAMTIMELINE_INTERFACE_V004's two questions, about what is not there: 13,
// DoesGamePhaseRecordingExist(id): SteamTimelineGamePhaseRecordingExists_t
// (6001), the id it was asked and no recording; 9, DoesEventRecordingExist(event):
// SteamTimelineEventRecordingExists_t (6002), the event, then the bool, at 8 of
// 16 bytes here and of 12 on Linux.
static const char *timeline(void) {
    static const char PHASE[] = "minwine-no-such-phase";
    static const uint64_t EVENT = 0x1122334455667788;
    void *t = interface_of("STEAMTIMELINE_INTERFACE_V004");
    if (!t) {
        return "null";
    }
    struct {
        char id[64];
        uint64_t recorded, longest;
        uint32_t clips, screenshots;
    } phase;
    _Static_assert(sizeof phase == 88, "the Windows layout");
    memset(&phase, 0xEE, sizeof phase);
    const char *r = wait_call(SLOT(t, 13, uint64_t(*)(void *, const char *))(t, PHASE), 6001, &phase, sizeof phase);
    if (strcmp(r, CALL_OK)) {
        return r;
    }
    if (memcmp(phase.id, PHASE, sizeof PHASE) || phase.recorded || phase.longest || phase.clips || phase.screenshots) {
        return "another-phase";
    }
    struct {
        uint64_t event;
        uint8_t exists, padding[7];
    } event;
    memset(&event, 0xEE, sizeof event);
    r = wait_call(SLOT(t, 9, uint64_t(*)(void *, uint64_t))(t, EVENT), 6002, &event, sizeof event);
    if (strcmp(r, CALL_OK)) {
        return !strcmp(r, "failed") ? "event-failed" : r;
    }
    return event.event != EVENT ? "another-event" : event.exists ? "recorded" : "nothing-recorded";
}

// D1048: STEAMHTTP_INTERFACE_VERSION003, one GET, and one only, to a public
// address of Valve's that takes no key (the user's yes: Q21). Nothing about the
// user is in it, and nothing of the answer is printed. 002 has the same methods
// over the same requests, so it reads the answer a second time.

// What needs no network and sends nothing: 0, CreateHTTPRequest of a POST (3),
// 16, SetHTTPRequestRawPostBody, once and no second time (the reference), 17 and
// 18, CreateCookieContainer and ReleaseCookieContainer, 14, ReleaseHTTPRequest.
typedef uint32_t (*Create)(void *, int, const char *);
typedef uint8_t (*OfHandle)(void *, uint32_t);
static const char *unsent_post(void *http) {
    typedef uint8_t (*PostBody)(void *, uint32_t, const char *, const uint8_t *, uint32_t);
    static const uint8_t BODY[] = "{}";
    uint32_t post = SLOT(http, 0, Create)(http, 3, "https://api.steampowered.com/");
    int first = SLOT(http, 16, PostBody)(http, post, "application/json", BODY, 2);
    int second = SLOT(http, 16, PostBody)(http, post, "application/json", BODY, 2);
    uint32_t cookies = SLOT(http, 17, uint32_t(*)(void *, uint8_t))(http, 0);
    int released = SLOT(http, 18, OfHandle)(http, cookies) + SLOT(http, 14, OfHandle)(http, post);
    return !post || !cookies ? "no-handle" : first != 1 || second ? "post-body" : released != 2 ? "not-released" : NULL;
}

// The answer to a completed request: 11, GetHTTPResponseBodySize, 15,
// GetHTTPDownloadProgressPct (one float), 24, GetHTTPRequestWasTimedOut (one
// bool), 9 and 10, GetHTTPResponseHeaderSize and Value, 12,
// GetHTTPResponseBodyData, each with bytes behind what it may write. NULL when
// all is as the reference says.
static const char *read_answer(void *http, uint32_t request, uint32_t size) {
    typedef uint8_t (*Number)(void *, uint32_t, void *);
    typedef uint8_t (*HeaderSize)(void *, uint32_t, const char *, uint32_t *);
    typedef uint8_t (*Header)(void *, uint32_t, const char *, uint8_t *, uint32_t);
    typedef uint8_t (*Body)(void *, uint32_t, uint8_t *, uint32_t);
    static uint8_t body[4096 + 8], value[256 + 8], guard[8];
    memset(guard, 0xEE, sizeof guard);
    struct {
        uint32_t value;
        uint8_t guard[8];
    } n;
    memset(&n, 0xEE, sizeof n);
    if (!SLOT(http, 11, Number)(http, request, &n) || n.value != size || memcmp(n.guard, guard, 8)) {
        return "another-size";
    }
    float percent;
    memset(&n, 0xEE, sizeof n);
    int known = SLOT(http, 15, Number)(http, request, &n);
    memcpy(&percent, &n, sizeof percent);
    if (!known || !(percent >= 0 && percent <= 100) || memcmp(n.guard, guard, 8)) {
        return "not-a-progress";
    }
    memset(&n, 0xEE, sizeof n);
    if (!SLOT(http, 24, Number)(http, request, &n) || n.value != 0xEEEEEE00) {
        return "timed-out-flag";
    }
    static const char TYPE[] = "Content-Type";
    memset(&n, 0xEE, sizeof n);
    memset(value, 0xEE, sizeof value);
    if (!SLOT(http, 9, HeaderSize)(http, request, TYPE, &n.value) || !n.value || n.value > sizeof value - 8 ||
        !SLOT(http, 10, Header)(http, request, TYPE, value, n.value) || memcmp(value + n.value, guard, 8)) {
        return "no-header";
    }
    if (size > sizeof body - 8) {
        return "too-long";
    }
    memset(body, 0xEE, sizeof body);
    if (!SLOT(http, 12, Body)(http, request, body, size)) {
        return "no-body";
    }
    return memcmp(body + size, guard, 8) ? "past-the-end" : body[0] != '{' ? "another-body" : NULL;
}

// 1, SetHTTPRequestContextValue, 2 and 23, the timeouts in seconds and in
// milliseconds, 5, SendHTTPRequest(request, call), then HTTPRequestCompleted_t
// (2101), 32 bytes here and 24 on Linux. Without a network the client says that
// the request got no answer, and so does this line.
static const char *http_get(void) {
    static const uint64_t CONTEXT = 0x1122334455667788;
    void *http = interface_of("STEAMHTTP_INTERFACE_VERSION003"), *old = interface_of("STEAMHTTP_INTERFACE_VERSION002");
    if (!http || !old) {
        return "null";
    }
    const char *wrong = unsent_post(http);
    if (wrong) {
        return wrong;
    }
    uint32_t request =
        SLOT(http, 0, Create)(http, 1, "https://api.steampowered.com/ISteamWebAPIUtil/GetServerInfo/v1/");
    if (!request) {
        return "no-request";
    }
    typedef uint8_t (*SetNumber)(void *, uint32_t, uint32_t);
    uint64_t call = 0;
    if (!SLOT(http, 1, uint8_t(*)(void *, uint32_t, uint64_t))(http, request, CONTEXT) ||
        !SLOT(http, 2, SetNumber)(http, request, 10) || !SLOT(http, 23, SetNumber)(http, request, 15000)) {
        wrong = "not-set";
    } else if (!SLOT(http, 5, uint8_t(*)(void *, uint32_t, uint64_t *))(http, request, &call) || !call) {
        wrong = "not-sent";
    }
    struct {
        uint32_t request, unused;
        uint64_t context;
        uint8_t successful, unused2[3];
        int32_t status;
        uint32_t size, unused3;
    } done;
    _Static_assert(sizeof done == 32 && offsetof(__typeof__(done), status) == 20, "the Windows layout");
    memset(&done, 0xEE, sizeof done);
    if (!wrong) {
        const char *r = wait_call(call, 2101, &done, sizeof done);
        wrong = strcmp(r, CALL_OK) ? r : NULL;
    }
    if (!wrong) {
        wrong = done.request != request || done.context != CONTEXT || done.successful > 1 ? "not-the-windows-layout"
                : !done.successful                                                         ? "network-not-reachable"
                : done.status != 200                                                       ? "another-status"
                : !done.size                                                               ? "empty"
                                                                                           : NULL;
    }
    if (!wrong) {
        wrong = read_answer(http, request, done.size);
    }
    if (!wrong && read_answer(old, request, done.size)) {
        wrong = "differs-in-002";
    }
    // A request is released once.
    int released = SLOT(http, 14, OfHandle)(http, request);
    if (!released || SLOT(http, 14, OfHandle)(http, request)) {
        return wrong ? wrong : "not-released";
    }
    return wrong ? wrong : "windows-layout";
}

// D1049: ISteamUGC, reads only. An item, its owner and its votes are compared,
// never printed, and nothing is subscribed to, downloaded, voted on or made.
//
// SteamUGCDetails_t in the Windows layout, and room behind it: the struct of
// 010, 015, 016 and 018 ends at 0x2630, that of 020 and 021 eight bytes later, and
// that of 001 eight bytes before, without `children` (D1182).
typedef struct {
    uint64_t id;
    int32_t result, type;
    uint32_t creator_app, consumer_app;
    char title[129], description[8000];
    uint64_t owner;
    uint32_t created, updated, added;
    int32_t visibility;
    uint8_t banned, accepted, truncated;
    char tags[1025];
    uint64_t file, preview_file;
    char file_name[260];
    int32_t file_size, preview_size;
    char url[256];
    uint32_t up, down;
    float score;
    uint32_t children;
    uint8_t guard[24];
} Details;
_Static_assert(offsetof(Details, owner) == 8160 && offsetof(Details, tags) == 8187 && offsetof(Details, guard) == 0x262C,
               "the Windows layout");
enum { FIRST_DETAILS = 0x2628, OLD_DETAILS = 0x2630, NEW_DETAILS = 0x2638 };

// SteamUGCQueryCompleted_t (3401). The page ends at `cached`; the client's own
// struct goes on for 256 bytes, which hold the cursor of the next page.
typedef struct {
    uint64_t query;
    int32_t result;
    uint32_t returned, total;
    uint8_t cached;
    char next[256];
} QueryDone;
_Static_assert(offsetof(QueryDone, next) == 21 && sizeof(QueryDone) == 280, "the Windows layout");

static const struct {
    const char *version;
    int cursor, page, send, result, release, subscribed, state; // slots, -1 for none
    int size;                                                   // of SteamUGCDetails_t
} UGC[] = {{"STEAMUGC_INTERFACE_VERSION010", -1, 1, 3, 4, 13, 57, 59, OLD_DETAILS},
           {"STEAMUGC_INTERFACE_VERSION001", -1, 1, 2, 3, 4, -1, -1, FIRST_DETAILS},
           {"STEAMUGC_INTERFACE_VERSION015", 1, 2, 4, 5, 18, 65, 67, OLD_DETAILS},
           {"STEAMUGC_INTERFACE_VERSION016", 1, 2, 4, 5, 18, 67, 69, OLD_DETAILS},
           {"STEAMUGC_INTERFACE_VERSION018", 1, 2, 4, 5, 19, 70, 72, OLD_DETAILS},
           {"STEAMUGC_INTERFACE_VERSION020", 1, 2, 4, 5, 21, 74, 76, NEW_DETAILS},
           {"STEAMUGC_INTERFACE_VERSION021", 1, 2, 4, 5, 21, 74, 76, NEW_DETAILS}};
enum { UGC_VERSIONS = sizeof UGC / sizeof *UGC, TWENTY = UGC_VERSIONS - 2 };
static void *ugc[UGC_VERSIONS];
static uint64_t ugc_item; // one the query found, with its details
static int ugc_objects(void) {
    for (int i = 0; i < UGC_VERSIONS; i++) {
        ugc[i] = interface_of(UGC[i].version);
        if (!ugc[i]) {
            return 0;
        }
    }
    return 1;
}

// CreateQueryAllUGCRequest(by publication date, every kind, creator, consumer,
// page or cursor) of Spacewar's public items. An invalid handle is all ones.
typedef uint64_t(METHOD *QueryPage)(void *, int, int, uint32_t, uint32_t, uint32_t);
typedef uint64_t (*QueryCursor)(void *, int, int, uint32_t, uint32_t, const char *);

// One item of a query, through version `i`: written to the end of its own
// struct and no further, with the members where Windows has them.
static const char *read_details(int i, uint64_t query, uint32_t index, Details *d) {
    typedef uint8_t (*Result)(void *, uint64_t, uint32_t, Details *);
    memset(d, 0xEE, sizeof *d);
    int got = SLOT(ugc[i], UGC[i].result, Result)(ugc[i], query, index, d);
    for (size_t at = UGC[i].size; at < sizeof *d; at++) {
        if (((uint8_t *)d)[at] != 0xEE) {
            return "past-the-end";
        }
    }
    if (!got) {
        return "no-details";
    }
    // An item whose details are no longer there has its ID and why not (9, no
    // such file, is common).
    if (d->id && d->result > 1) {
        return NULL;
    }
    // The owner is an individual's Steam ID of the public universe.
    int good = d->id && d->result == 1 && (d->consumer_app == APP || d->creator_app == APP) &&
               memchr(d->title, 0, sizeof d->title) && memchr(d->description, 0, sizeof d->description) &&
               d->owner >> 32 == 0x01100001 && d->created && d->updated >= d->created && d->visibility == 0 &&
               d->banned <= 1 && d->accepted <= 1 && d->truncated <= 1 && memchr(d->tags, 0, sizeof d->tags) &&
               memchr(d->file_name, 0, sizeof d->file_name) && memchr(d->url, 0, sizeof d->url) && d->score >= 0 &&
               d->score <= 1;
    return good ? NULL : "not-the-windows-layout";
}

// Whether two answers about an item agree. Behind a string's end the client
// leaves whatever its memory held, which another answer need not repeat. `size` is
// the shorter answer's.
static int same_details(const Details *a, const Details *b, int size) {
#define TO(from, end) !memcmp(&a->from, &b->from, offsetof(Details, end) - offsetof(Details, from))
    return TO(id, title) && !strcmp(a->title, b->title) && !strcmp(a->description, b->description) && TO(owner, tags) &&
           !strcmp(a->tags, b->tags) && TO(file, file_name) && !strcmp(a->file_name, b->file_name) && TO(file_size, url) &&
           !strcmp(a->url, b->url) && TO(up, children) &&
           (size == FIRST_DETAILS || a->children == b->children);
#undef TO
}

// A query sent through version `i`, whose first items every version then reads.
static const char *run_query(int i, uint64_t query, QueryDone *done) {
    static Details d[2];
    const char *r = wait_call(SLOT(ugc[i], UGC[i].send, uint64_t(*)(void *, uint64_t))(ugc[i], query), 3401, done, sizeof *done);
    if (strcmp(r, CALL_OK)) {
        return r;
    }
    if (done->query != query || done->cached > 1 || done->returned > done->total || !memchr(done->next, 0, sizeof done->next)) {
        return "not-the-windows-layout";
    }
    if (done->result != 1 || !done->returned) {
        return done->result != 1 ? "no-answer" : "no-items";
    }
    int whole = 0; // items with their details
    for (int v = 0; v < UGC_VERSIONS; v++) {
        for (uint32_t n = 0; n < done->returned && n < 10; n++) {
            const char *wrong = read_details(v, query, n, &d[0]);
            wrong = wrong ? wrong : read_details(0, query, n, &d[1]);
            if (wrong) {
                return wrong;
            }
            if (!same_details(&d[0], &d[1], UGC[v].size)) {
                return "versions-differ";
            }
            if (d[0].result == 1) {
                ugc_item = d[0].id;
                whole++;
            }
        }
        // An item past the last: false, and no byte past the version's struct.
        if (!read_details(v, query, done->returned, &d[0])) {
            return "an-item-too-many";
        }
        for (size_t at = UGC[v].size; at < sizeof d[0]; at++) {
            if (((uint8_t *)&d[0])[at] != 0xEE) {
                return "past-the-end";
            }
        }
    }
    return whole ? NULL : "no-whole-item";
}

static const char *ugc_query(void) {
    static const uint64_t INVALID = UINT64_MAX;
    if (!ugc_objects()) {
        return "null";
    }
    QueryDone done;
    const char *wrong = NULL;
    // A page query through each version, which releases it. Page 0 is no page
    // (the reference), and tells the page's form from the cursor's.
    for (int i = 0; i < UGC_VERSIONS && !wrong; i++) {
        typedef uint8_t(METHOD *Release)(void *, uint64_t);
        QueryPage page = SLOT(ugc[i], UGC[i].page, QueryPage);
        Release release = SLOT(ugc[i], UGC[i].release, Release);
        if (page(ugc[i], 1, -1, APP, APP, 0) != INVALID) {
            return "page-zero-taken";
        }
        uint64_t query = page(ugc[i], 1, -1, APP, APP, 1);
        if (query == INVALID || !query) {
            return "no-query";
        }
        // The two ends of the list are sent; between them the handle is enough.
        if (i == 0 || i == UGC_VERSIONS - 1) {
            wrong = run_query(i, query, &done);
        }
        // Always true (the reference); what is gone has no items to read.
        static Details gone;
        if (!release(ugc[i], query) || !read_details(i, query, 0, &gone)) {
            wrong = wrong ? wrong : "not-released";
        }
        if (wrong || UGC[i].cursor < 0) {
            continue;
        }
        query = SLOT(ugc[i], UGC[i].cursor, QueryCursor)(ugc[i], 1, -1, APP, APP, "*");
        if (query == INVALID || !query) {
            return "no-cursor-query";
        }
        if (i == UGC_VERSIONS - 1) {
            // The items need not be the page's: the servers rank them apart.
            wrong = run_query(i, query, &done);
            wrong = wrong ? wrong : !done.next[0] ? "no-next-cursor" : NULL;
        }
        release(ugc[i], query);
    }
    return wrong ? wrong : "same-in-every-version";
}

// RequestUGCDetails(item, 0) of one item the query found, 020's 43:
// SteamUGCRequestUGCDetailsResult_t (3402), the details and a bool. A game built
// before 020 asks for eight bytes less and gets the first bytes of today's
// result, and no more (D1049).
static const char *ugc_old_result(void) {
    enum { OLD = OLD_DETAILS + 8, NEW = NEW_DETAILS + 8 };
    static uint8_t old[NEW + 8], now[NEW + 8], guard[16];
    if (!ugc[0] || !ugc_item) {
        return "null";
    }
    memset(old, 0xEE, sizeof old);
    memset(now, 0xEE, sizeof now);
    memset(guard, 0xEE, sizeof guard);
    for (int i = 0; i < 2; i++) {
        // The client's own size is asked of 703, whatever the game's is.
        uint64_t call = SLOT(ugc[TWENTY], 43, uint64_t(*)(void *, uint64_t, uint32_t))(ugc[TWENTY], ugc_item, 0);
        const char *r = wait_completed(call, 3402, NEW);
        if (strcmp(r, CALL_OK)) {
            return r;
        }
        uint8_t failed = 1;
        if (!get_call_result(pipe_handle, call, i ? now : old, i ? NEW : OLD, 3402, &failed) || failed) {
            return "no-result";
        }
    }
    if (memcmp(old + OLD, guard, 16) || memcmp(now + NEW, guard, 8)) {
        return "past-the-end";
    }
    const Details *a = (Details *)old, *b = (Details *)now;
    // This old method may not know (9) an item the query described.
    int good = a->id == ugc_item && a->result && same_details(a, b, OLD_DETAILS) && now[NEW_DETAILS] <= 1 &&
               !memcmp(old + OLD_DETAILS, now + OLD_DETAILS, 8) && (a->result == 1 || a->file == UINT64_MAX);
    return good ? "cut-to-its-size" : "not-the-windows-layout";
}

// GetNumSubscribedItems and, after it, GetSubscribedItems(ids, max), 021's with
// one bool more, and GetItemState of an item that does not exist, 0: the number
// is compared, not printed, and what is subscribed to stays as it is.
static const char *ugc_subscribed(void) {
    if (!ugc_objects()) {
        return "null";
    }
    static uint64_t ids[256 + 1];
    uint32_t count = 0;
    for (int i = 0; i < UGC_VERSIONS; i++) {
        // The last version's two have a `bool bIncludeLocallyDisabled` more: a
        // 32-bit method takes its arguments off the stack, so each is called as it is.
        int last = i == UGC_VERSIONS - 1;
        if (UGC[i].subscribed < 0) {
            continue;
        }
        uint32_t n = last ? SLOT(ugc[i], UGC[i].subscribed, uint32_t(*)(void *, uint8_t))(ugc[i], 0)
                          : SLOT(ugc[i], UGC[i].subscribed, uint32_t(*)(void *))(ugc[i]);
        if (i && n != count) {
            return "versions-differ";
        }
        count = n;
        uint32_t room = n < 256 ? n : 256;
        memset(ids, 0xEE, sizeof ids);
        typedef uint32_t (*Subscribed)(void *, uint64_t *, uint32_t);
        typedef uint32_t (*WithDisabled)(void *, uint64_t *, uint32_t, uint8_t);
        uint32_t written = last ? SLOT(ugc[i], UGC[i].subscribed + 1, WithDisabled)(ugc[i], ids, room, 0)
                                : SLOT(ugc[i], UGC[i].subscribed + 1, Subscribed)(ugc[i], ids, room);
        if (written != room || ids[room] != 0xEEEEEEEEEEEEEEEE) {
            return "wrong-count";
        }
        if (SLOT(ugc[i], UGC[i].state, uint32_t(*)(void *, uint64_t))(ugc[i], 0x1122334455667788)) {
            return "a-state";
        }
    }
    return "same-in-every-version";
}

// D1050: ISteamInventory, reads alone. Never call here what changes the user's
// inventory, starts a purchase or reaches another player: GenerateItems,
// GrantPromoItems, AddPromoItem(s), ConsumeItem, ExchangeItems,
// TransferItemQuantity, SendItemDropHeartbeat, TriggerItemDrop, TradeItems,
// StartPurchase, StartUpdateProperties, SetProperty, RemoveProperty and
// SubmitUpdateProperties. The unit tests cover those against a fake host.
enum { INVENTORY_V002, INVENTORY_V003, INVENTORY_VERSIONS };
static void *inventory[INVENTORY_VERSIONS];
static int inventories(void) {
    inventory[INVENTORY_V002] = interface_of("STEAMINVENTORY_INTERFACE_V002");
    inventory[INVENTORY_V003] = interface_of("STEAMINVENTORY_INTERFACE_V003");
    return inventory[INVENTORY_V002] && inventory[INVENTORY_V003];
}

typedef struct { // SteamItemDetails_t
    uint64_t id;
    int32_t definition;
    uint16_t quantity, flags;
} Item;
_Static_assert(sizeof(Item) == 16, "SteamItemDetails_t is 16 bytes");

// A 32-bit answer and the four bytes behind it.
typedef struct {
    int32_t value;
    uint32_t guard;
} Guarded;
#define GUARD 0xEEEEEEEEu

// SteamInventoryResultReady_t (4700), a handle and its result, of `handle`.
typedef struct {
    int32_t handle;
    int seen, wrong;
    int32_t result;
} Ready;
static void on_ready(const CallbackMsg *msg, void *context) {
    Ready *r = context;
    int32_t got[2];
    if (msg->id != 4700) {
        return;
    }
    if (msg->size != sizeof got) {
        r->wrong = 1;
        return;
    }
    memcpy(got, msg->param, sizeof got);
    if (got[0] == r->handle) {
        r->seen++;
        r->result = got[1];
    }
}

// 6 GetAllItems, 0 GetResultStatus, 1 GetResultItems, 3 GetResultTimestamp, 4
// CheckResultSteamID and 5 DestroyResult, asked through V003 and read through
// both versions, which share the handle.
#define MAX_ITEMS 4096
static const char *read_items(int32_t handle, int *none) {
    static Item items[INVENTORY_VERSIONS][MAX_ITEMS + 1];
    typedef uint8_t(METHOD *Items)(void *, int32_t, Item *, Guarded *);
    int32_t count = -1;
    uint32_t stamp = 0;
    uint64_t me = own_id();
    memset(items, 0xEE, sizeof items);
    for (int v = 0; v < INVENTORY_VERSIONS; v++) {
        void *i = inventory[v];
        Items get = SLOT(i, 1, Items);
        Guarded n = {-1, GUARD};
        if (!get(i, handle, NULL, &n) || n.value < 0 || n.guard != GUARD) {
            return "no-count";
        }
        if (n.value > MAX_ITEMS) {
            return "too-many-items";
        }
        if (v && n.value != count) {
            return "versions-differ";
        }
        count = n.value;
        // The array one short: false, and the count it needs.
        if (count) {
            n.value = count - 1;
            if (get(i, handle, items[v], &n) || n.value != count) {
                return "a-short-array";
            }
            memset(items[v], 0xEE, sizeof items[v]);
        }
        n.value = count;
        if (!get(i, handle, items[v], &n) || n.value != count || n.guard != GUARD) {
            return "no-items-read";
        }
        for (size_t at = 0; at < sizeof(Item); at++) {
            if (((uint8_t *)&items[v][count])[at] != 0xEE) {
                return "past-the-end";
            }
        }
        for (int k = 0; k < count; k++) {
            if (!items[v][k].id || items[v][k].definition <= 0) {
                return "not-the-layout";
            }
        }
        uint32_t t = SLOT(i, 3, uint32_t(*)(void *, int32_t))(i, handle);
        if (v && t != stamp) {
            return "versions-differ";
        }
        stamp = t;
        typedef uint8_t(METHOD *CheckId)(void *, int32_t, uint64_t);
        CheckId check = SLOT(i, 4, CheckId);
        if (!check(i, handle, me) || check(i, handle, me ^ 1)) {
            return "not-the-users";
        }
    }
    if (memcmp(items[0], items[1], sizeof items[0])) {
        return "versions-differ";
    }
    // Seconds since 1970, of a result that was just made.
    int64_t now = (int64_t)SLOT(utils, 3, uint32_t(*)(void *))(utils);
    if (llabs(now - (int64_t)stamp) > 3600) {
        return "a-time-not-near-now";
    }
    *none = !count;
    return NULL;
}
static const char *inventory_items(void) {
    enum { OK = 1, INVALID_PARAM = 8, PENDING = 22 };
    typedef int32_t (*Status)(void *, int32_t);
    if (!inventories()) {
        return "null";
    }
    void *i = inventory[INVENTORY_V003];
    Guarded handle = {-1, GUARD};
    if (!SLOT(i, 6, uint8_t(*)(void *, Guarded *))(i, &handle)) {
        return "refused";
    }
    if (handle.value == -1 || handle.guard != GUARD) {
        return "no-handle";
    }
    Ready ready = {handle.value, 0, 0, 0};
    int32_t status = PENDING;
    for (int t = 0; t < 400 && (status == PENDING || !ready.seen); t++) {
        pump(on_ready, &ready);
        status = SLOT(i, 0, Status)(i, handle.value);
        Sleep(status == PENDING || !ready.seen ? 50 : 0);
    }
    int none = 0;
    const char *wrong = NULL;
    if (status == PENDING) {
        wrong = "timeout";
    } else if (!ready.seen || ready.wrong) {
        wrong = "no-callback";
    } else if (status != OK || ready.result != status) {
        wrong = "not-ok";
    } else if (SLOT(inventory[INVENTORY_V002], 0, Status)(inventory[INVENTORY_V002], handle.value) != status) {
        wrong = "versions-differ";
    } else {
        wrong = read_items(handle.value, &none);
    }
    SLOT(i, 5, void (*)(void *, int32_t))(i, handle.value);
    if (!wrong && SLOT(i, 0, Status)(i, handle.value) != INVALID_PARAM) {
        wrong = "not-destroyed";
    }
    return wrong ? wrong : none ? "none-owned" : "same-in-both-versions";
}

// 20 LoadItemDefinitions, 21 GetItemDefinitionIDs and 22
// GetItemDefinitionProperty of the first definition: Spacewar's item list, which
// is public.
static int32_t definitions[INVENTORY_VERSIONS][MAX_ITEMS + 1];
static const char *inventory_definitions(void) {
    typedef uint8_t (*Ids)(void *, int32_t *, Guarded *);
    typedef uint8_t (*Property)(void *, int32_t, const char *, char *, Guarded *);
    if (!inventories()) {
        return "null";
    }
    void *i = inventory[INVENTORY_V003];
    if (!SLOT(i, 20, uint8_t(*)(void *))(i)) {
        return "not-loaded";
    }
    Guarded n = {0, GUARD};
    int loaded = 0;
    for (int t = 0; t < 100 && !loaded; t++) {
        pump(NULL, NULL);
        Sleep(50);
        n.value = 0;
        loaded = SLOT(i, 21, Ids)(i, NULL, &n) && n.value;
    }
    int32_t count = n.value;
    if (!loaded) {
        // Nothing in five seconds: both versions say so, and write no more than
        // the count and the size.
        for (int v = 0; v < INVENTORY_VERSIONS; v++) {
            char text[16];
            memset(text, 0xEE, sizeof text);
            n = (Guarded){0, GUARD};
            Guarded size = {8, GUARD};
            if (SLOT(inventory[v], 21, Ids)(inventory[v], NULL, &n) || n.value || n.guard != GUARD ||
                SLOT(inventory[v], 22, Property)(inventory[v], 100, "name", text, &size) || size.guard != GUARD ||
                (uint8_t)text[8] != 0xEE) {
                return "versions-differ";
            }
        }
        return "none-loaded";
    }
    if (count > MAX_ITEMS) {
        return "too-many";
    }
    static char names[INVENTORY_VERSIONS][1024];
    memset(definitions, 0xEE, sizeof definitions);
    memset(names, 0xEE, sizeof names);
    for (int v = 0; v < INVENTORY_VERSIONS; v++) {
        i = inventory[v];
        n = (Guarded){count, GUARD};
        if (!SLOT(i, 21, Ids)(i, definitions[v], &n) || n.value != count || n.guard != GUARD) {
            return "no-ids";
        }
        if ((uint32_t)definitions[v][count] != GUARD) {
            return "past-the-end";
        }
        n = (Guarded){sizeof names[v], GUARD};
        if (!SLOT(i, 22, Property)(i, definitions[v][0], "name", names[v], &n) || n.guard != GUARD) {
            return "no-name";
        }
        if (!names[v][0] || !memchr(names[v], 0, sizeof names[v])) {
            return "not-a-text";
        }
    }
    if (memcmp(definitions[0], definitions[1], sizeof definitions[0]) || strcmp(names[0], names[1])) {
        return "versions-differ";
    }
    return "same-in-both-versions";
}

// 26 RequestPrices, whose result is SteamInventoryRequestPricesResult_t (4705), a
// result and a currency; then 27 GetNumItemsWithPrices, 28 GetItemsWithPrices and
// 29 GetItemPrice, where V003 gives a second price. Nothing is bought.
static const char *inventory_prices(void) {
    static int32_t ids[INVENTORY_VERSIONS][MAX_ITEMS + 1];
    static uint64_t prices[INVENTORY_VERSIONS][MAX_ITEMS + 1], base[MAX_ITEMS + 1];
    if (!inventories()) {
        return "null";
    }
    void *two = inventory[INVENTORY_V002], *three = inventory[INVENTORY_V003];
    struct {
        int32_t result;
        char currency[4];
        uint32_t guard;
    } done = {0, {0}, GUARD};
    const char *r = wait_call(SLOT(three, 26, uint64_t(*)(void *))(three), 4705, &done, 8);
    if (strcmp(r, CALL_OK)) {
        return r;
    }
    if (done.guard != GUARD) {
        return "past-the-end";
    }
    uint32_t count = SLOT(three, 27, uint32_t(*)(void *))(three);
    if (count != SLOT(two, 27, uint32_t(*)(void *))(two)) {
        return "versions-differ";
    }
    if (done.result == 15 && !count) { // k_EResultAccessDenied: an app without prices.
        return "access-denied";
    }
    if (done.result != 1 || strnlen(done.currency, 4) != 3) {
        return "no-currency";
    }
    if (!count || count > MAX_ITEMS) {
        return count ? "too-many" : "no-prices";
    }
    memset(ids, 0xEE, sizeof ids);
    memset(prices, 0xEE, sizeof prices);
    memset(base, 0xEE, sizeof base);
    typedef uint8_t (*Prices2)(void *, int32_t *, uint64_t *, uint32_t);
    typedef uint8_t (*Prices3)(void *, int32_t *, uint64_t *, uint64_t *, uint32_t);
    if (!SLOT(two, 28, Prices2)(two, ids[0], prices[0], count) ||
        !SLOT(three, 28, Prices3)(three, ids[1], prices[1], base, count)) {
        return "no-list";
    }
    if (memcmp(ids[0], ids[1], sizeof ids[0]) || memcmp(prices[0], prices[1], sizeof prices[0])) {
        return "versions-differ";
    }
    uint64_t end = 0xEEEEEEEEEEEEEEEE;
    if ((uint32_t)ids[0][count] != GUARD || prices[0][count] != end || base[count] != end) {
        return "past-the-end";
    }
    if (base[0] == end) {
        return "no-second-price";
    }
    uint64_t one[3] = {end, end, end};
    typedef uint8_t (*Price2)(void *, int32_t, uint64_t *);
    typedef uint8_t (*Price3)(void *, int32_t, uint64_t *, uint64_t *);
    if (!SLOT(two, 29, Price2)(two, ids[0][0], &one[0]) || !SLOT(three, 29, Price3)(three, ids[0][0], &one[1], &one[2])) {
        return "no-price";
    }
    return one[0] == prices[0][0] && one[1] == one[0] && one[2] == base[0] ? "same-in-both-versions" : "another-price";
}

// D1052: ISteamNetworkingUtils, what this process can be told without a packet. Never
// call here what contacts Valve's relays or measures a ping: 7
// CheckPingDataUpToDate (and with it InitRelayNetworkAccess), 2
// GetLocalPingLocation, 4 EstimatePingTimeFromLocalHost, 8 GetPingToDataCenter
// and 9 GetDirectPingToPOP. netutils.relay-status is last, so that it sees what
// the others left.
static void *netutils(void) { // As a steam_api64.dll asks: with user 0.
    return SLOT(client, 12, void *(*)(void *, int, int, const char *))(client, 0, pipe_handle,
                                                                      "SteamNetworkingUtils004");
}

// 12 GetLocalTimestamp: microseconds, over 30 ms.
static const char *net_timestamp(void) {
    typedef int64_t (*Timestamp)(void *);
    void *n = netutils();
    if (!n) {
        return "null";
    }
    int64_t first = SLOT(n, 12, Timestamp)(n);
    Sleep(30);
    int64_t passed = SLOT(n, 12, Timestamp)(n) - first;
    return first <= 0 ? "no-time" : passed < 20000 ? "too-little" : passed > 10000000 ? "too-much" : "moves-forward";
}

// Whether the `n` bytes at `p` are still 0xEE.
static int untouched(const void *p, size_t n) {
    for (size_t i = 0; i < n; i++) {
        if (((const uint8_t *)p)[i] != 0xEE) {
            return 0;
        }
    }
    return 1;
}

// 21 and 20, SteamNetworkingIPAddr_ParseString and _ToString; 14
// GetIPv4FakeIPType and 22 SteamNetworkingIPAddr_GetFakeIPType, which must agree
// that an address of the documentation ranges is of one kind; and 23 and 24, the
// same for an identity.
typedef struct {
    uint8_t ip[16];
    uint16_t port;
    uint8_t guard[14];
} Address;
_Static_assert(offsetof(Address, guard) == 18, "SteamNetworkingIPAddr is 18 bytes");
typedef struct {
    int32_t type, size;
    char data[128];
    uint8_t guard[16];
} Identity;
_Static_assert(offsetof(Identity, guard) == 136, "SteamNetworkingIdentity is 136 bytes");
static const char *net_addresses(void) {
    static const struct {
        const char *text, *bare;
        uint8_t ip[16];
        uint16_t port;
    } ROWS[] = {
        {"192.0.2.7:27015", "192.0.2.7", {[10] = 0xFF, 0xFF, 192, 0, 2, 7}, 27015},
        {"[2001:db8::1]:80", "2001:db8::1", {0x20, 0x01, 0x0D, 0xB8, [15] = 1}, 80},
    };
    typedef uint8_t (*Parse)(void *, void *, const char *);
    typedef void (*Print)(void *, const Address *, char *, uint32_t, uint8_t);
    void *n = netutils();
    if (!n) {
        return "null";
    }
    int kinds[2];
    for (int r = 0; r < 2; r++) {
        Address a;
        char text[64];
        memset(&a, 0xEE, sizeof a);
        if (!SLOT(n, 21, Parse)(n, &a, ROWS[r].text)) {
            return "not-parsed";
        }
        if (memcmp(a.ip, ROWS[r].ip, 16) || a.port != ROWS[r].port) {
            return "another-address";
        }
        for (int port = 0; port < 2; port++) {
            const char *want = port ? ROWS[r].text : ROWS[r].bare;
            memset(text, 0xEE, sizeof text);
            SLOT(n, 20, Print)(n, &a, text, 48, (uint8_t)port);
            if (strncmp(text, want, sizeof text) || !untouched(text + 48, sizeof text - 48)) {
                return "another-text";
            }
        }
        memset(text, 0xEE, sizeof text);
        SLOT(n, 20, Print)(n, &a, text, 6, 1);
        if (!untouched(text + 6, sizeof text - 6) || !untouched(a.guard, sizeof a.guard)) {
            return "past-the-end";
        }
        kinds[r] = SLOT(n, 22, int (*)(void *, const Address *))(n, &a);
    }
    Address none;
    if (SLOT(n, 21, Parse)(n, &none, "no address")) {
        return "parsed-nonsense";
    }
    int kind = SLOT(n, 14, int (*)(void *, uint32_t))(n, 0xC0000207);
    return kind && kind == kinds[0] && kind == kinds[1] ? "round-trip" : "kinds-differ";
}

static const char *net_identities(void) {
    typedef uint8_t (*Parse)(void *, Identity *, const char *);
    void *n = netutils();
    if (!n) {
        return "null";
    }
    static const char NAME[] = "minwine";
    Identity one, two;
    char text[160];
    memset(&one, 0, sizeof one);
    memset(&two, 0xEE, sizeof two);
    memset(text, 0xEE, sizeof text);
    one.type = 2; // k_ESteamNetworkingIdentityType_GenericString
    one.size = sizeof NAME;
    memcpy(one.data, NAME, sizeof NAME);
    SLOT(n, 23, void (*)(void *, const Identity *, char *, uint32_t))(n, &one, text, 128);
    if (!memchr(text, 0, 128) || !strstr(text, NAME) || !untouched(text + 128, sizeof text - 128)) {
        return "another-text";
    }
    if (!SLOT(n, 24, Parse)(n, &two, text)) {
        return "not-parsed";
    }
    if (two.type != one.type || two.size != one.size || memcmp(two.data, NAME, sizeof NAME)) {
        return "another-identity";
    }
    if (!untouched(two.guard, sizeof two.guard)) {
        return "past-the-end";
    }
    return SLOT(n, 24, Parse)(n, &two, "nonsense without a type") ? "parsed-nonsense" : "round-trip";
}

// 17 GetConfigValue and 16 SetConfigValue at global scope, which is this process
// alone (Valve's reference: a "global option, or defaults"); 18
// GetConfigValueInfo and 19 IterateGenericEditableConfigValues.
enum { NET_GLOBAL = 1, NET_INT32 = 1, NET_FLOAT = 3, NET_STRING = 4, NET_FUNCTION = 5 };
typedef struct {
    int32_t type;
    size_t size;
    uint8_t data[40];
} Value;
static int net_get(void *n, int value, size_t room, Value *v) {
    typedef int (*Get)(void *, int, int, intptr_t, int32_t *, void *, size_t *);
    memset(v, 0xEE, sizeof *v);
    v->size = room;
    return SLOT(n, 17, Get)(n, value, NET_GLOBAL, 0, &v->type, v->data, &v->size);
}
static int net_set(void *n, int value, int type, const void *data) {
    typedef uint8_t (*Set)(void *, int, int, intptr_t, int, const void *);
    return SLOT(n, 16, Set)(n, value, NET_GLOBAL, 0, type, data);
}
static const char *net_config(void) {
    enum { LOSS_SEND = 2, TIMEOUT_INITIAL = 24, FORCE_RELAY_CLUSTER = 29, SMALL = -3, BAD_VALUE = -1 };
    void *n = netutils();
    if (!n) {
        return "null";
    }
    Value v;
    if (net_get(n, TIMEOUT_INITIAL, 4, &v) != 1 || v.type != NET_INT32 || v.size != 4 || !untouched(v.data + 4, 36)) {
        return "no-int32";
    }
    int32_t before, now;
    memcpy(&before, v.data, 4);
    if (net_get(n, LOSS_SEND, 4, &v) != 1 || v.type != NET_FLOAT || v.size != 4 || !untouched(v.data + 4, 36)) {
        return "no-float";
    }
    float loss;
    memcpy(&loss, v.data, 4);
    if (loss != 0) {
        return "a-loss-is-set";
    }
    if (net_get(n, FORCE_RELAY_CLUSTER, 32, &v) != 1 || v.type != NET_STRING || !memchr(v.data, 0, 32) ||
        !untouched(v.data + 32, 8)) {
        return "no-string";
    }
    if (net_get(n, TIMEOUT_INITIAL, 2, &v) != SMALL || !untouched(v.data, sizeof v.data)) {
        return "written-to-a-small-buffer";
    }
    if (net_get(n, 9999, 4, &v) != BAD_VALUE) {
        return "a-value-that-is-none";
    }
    // Set to another number, read back, and put back.
    now = before + 1;
    if (!net_set(n, TIMEOUT_INITIAL, NET_INT32, &now)) {
        return "not-set";
    }
    int read = net_get(n, TIMEOUT_INITIAL, 4, &v);
    int same = read == 1 && !memcmp(v.data, &now, 4);
    if (!net_set(n, TIMEOUT_INITIAL, NET_INT32, &before) || net_get(n, TIMEOUT_INITIAL, 4, &v) != 1 ||
        memcmp(v.data, &before, 4)) {
        return "not-put-back";
    }
    if (!same) {
        return "another-number";
    }
    Guarded type = {-1, GUARD}, scope = {-1, GUARD};
    typedef const char *(*Info)(void *, int, Guarded *, Guarded *);
    const char *name = SLOT(n, 18, Info)(n, TIMEOUT_INITIAL, &type, &scope);
    if (!name || !*name || type.value != NET_INT32 || scope.value != 4 || type.guard != GUARD || scope.guard != GUARD) {
        return "no-info";
    }
    typedef int (*Next)(void *, int, uint8_t);
    int listed = 0;
    for (int i = SLOT(n, 19, Next)(n, 0, 0); i && listed < 1000; i = SLOT(n, 19, Next)(n, i, 0)) {
        if (!SLOT(n, 18, Info)(n, i, NULL, NULL)) {
            return "a-value-without-a-name";
        }
        listed++;
    }
    return listed && listed < 1000 ? "read-and-put-back" : "no-list";
}

// The same with functions of this program, which must come back as they went in,
// and never run here: no connection is made. 201 is the connection status, 203
// the relay network's status and 206 the one the client would wait for, which is
// not taken.
static int net_runs;
static void never_run(void *callback) {
    (void)callback;
    net_runs++;
}
static void never_run_either(void *callback) { never_run(callback); }
static const char *net_functions(void) {
    typedef void (*Function)(void *);
    static const struct {
        int value;
        Function function;
    } STEPS[] = {{201, never_run}, {203, never_run}, {201, never_run_either}, {203, never_run_either}};
    enum { SIZE = sizeof(Function) };
    void *n = netutils();
    if (!n) {
        return "null";
    }
    const char *wrong = NULL;
    Value v;
    for (int s = 0; s < 4 && !wrong; s++) {
        if (!net_set(n, STEPS[s].value, NET_FUNCTION, &STEPS[s].function)) {
            wrong = "not-set";
        } else if (net_get(n, STEPS[s].value, SIZE, &v) != 1 || v.type != NET_FUNCTION || v.size != SIZE) {
            wrong = "not-read";
        } else if (memcmp(v.data, &STEPS[s].function, SIZE) || !untouched(v.data + SIZE, sizeof v.data - SIZE)) {
            wrong = "another-function";
        }
    }
    // NULL for the data resets a global value.
    for (int value = 201; value <= 203; value += 2) {
        static const uint64_t ZERO;
        if ((!net_set(n, value, NET_FUNCTION, NULL) || net_get(n, value, SIZE, &v) != 1 || memcmp(v.data, &ZERO, SIZE)) &&
            !wrong) {
            wrong = "not-cleared";
        }
    }
    if (!wrong && net_set(n, 206, NET_FUNCTION, &STEPS[0].function)) {
        wrong = "took-a-synchronous-one";
    }
    pump(NULL, NULL);
    return wrong ? wrong : net_runs ? "one-was-run" : "the-programs-own";
}

// D1053: ISteamNetworkingSockets, between two connections of this program and never
// beyond the computer: a pair the client makes (its buffers, or 127.0.0.1), or a
// listen socket on 127.0.0.1 and a connection to it. Never call here:
// InitRelayNetworkAccess, InitAuthentication, a P2P method, a relay ticket, a
// certificate, a hosted server or a fake IP; and never ask for
// SteamNetworkingMessages002: its first use alone starts the relay network
// (observed, D1053; steam-check leaves it out of versions.txt). The slots are 012's
// and 013's, which are the same.
typedef struct Message Message;
struct Message {
    void *data;
    int32_t size;
    uint32_t connection;
    uint8_t peer[136];
    int64_t connection_data, received, number;
    void (*free_data)(Message *);
    void (*release)(Message *);
    int32_t channel, flags;
    int64_t user_data;
    uint16_t lane, unused;
};
_Static_assert(offsetof(Message, free_data) == 0xB0 && offsetof(Message, user_data) == X64_OR_X86(0xC8, 0xC0),
               "as in the clients");
_Static_assert(sizeof(Message) == X64_OR_X86(216, 208), "SteamNetworkingMessage_t on Windows");
typedef struct {
    int32_t value, type;
    union {
        int32_t number;
        int64_t long_number;
        void (*function)(void *);
    } data;
} Option;
_Static_assert(sizeof(Option) == 16, "SteamNetworkingConfigValue_t is 16 bytes");
enum { SEND_UNRELIABLE = 0, SEND_NO_NAGLE = 1, SEND_RELIABLE = 8, RESULT_OK = 1, RESULT_INVALID_PARAM = 8 };
static const char *const SOCKETS[] = {"SteamNetworkingSockets012", "SteamNetworkingSockets013"};

// Whether the client asked Valve for something since `before` was taken, or 0 to
// take it: the relay network's and the authentication's status.
typedef struct {
    int relay, authentication;
} Network;
static Network network(void *n) {
    // SteamNetworkingUtils004 1 GetRelayNetworkStatus, 23 GetAuthenticationStatus.
    void *u = netutils();
    return (Network){SLOT(u, 1, int (*)(void *, void *))(u, NULL), SLOT(n, 23, int (*)(void *, void *))(n, NULL)};
}
static const char *quiet(void *n, Network before, const char *answer) {
    Network now = network(n);
    return now.relay != before.relay ? "relay-access-started"
           : now.authentication != before.authentication ? "authentication-started"
                                                         : answer;
}

// 19 CreateSocketPair(out, out, over 127.0.0.1, identities).
static int new_pair(void *n, uint32_t c[2], int loopback) {
    typedef uint8_t (*Create)(void *, uint32_t *, uint32_t *, uint8_t, void *, void *);
    uint32_t one[2] = {0, GUARD}, two[2] = {0, GUARD};
    int ok = SLOT(n, 19, Create)(n, one, two, (uint8_t)loopback, NULL, NULL);
    c[0] = one[0], c[1] = two[0];
    return ok && c[0] && c[1] && c[0] != c[1] && one[1] == GUARD && two[1] == GUARD;
}
// 5 CloseConnection(connection, reason, text, linger).
static int close_connection(void *n, uint32_t c, int reason, const char *text) {
    typedef uint8_t (*Close)(void *, uint32_t, int, const char *, uint8_t);
    return SLOT(n, 5, Close)(n, c, reason, text, 0);
}
// 11 SendMessageToConnection(connection, data, size, flags, number).
static int send_bytes(void *n, uint32_t c, const void *data, uint32_t size, int flags, int64_t *number) {
    typedef int (*Send)(void *, uint32_t, const void *, uint32_t, int, int64_t *);
    return SLOT(n, 11, Send)(n, c, data, size, flags, number);
}
// 14 ReceiveMessagesOnConnection or 27 ReceiveMessagesOnPollGroup, of `from`, until
// there are `want` messages or 5 seconds are over: how many. `out` has a place
// more, which must stay as it is.
static int receive(void *n, int slot, uint32_t from, Message **out, int want) {
    typedef int (*Receive)(void *, uint32_t, Message **, int);
    int got = 0;
    memset(out, 0xEE, sizeof *out * (want + 1));
    for (int t = 0; t < 500 && got < want; t++) {
        int more = SLOT(n, slot, Receive)(n, from, out + got, want - got);
        if (more < 0 || more > want - got) {
            return -1;
        }
        got += more;
        if (!more) {
            Sleep(10);
        }
    }
    return untouched(out + got, sizeof *out * (want + 1 - got)) ? got : -1;
}

static DWORD WINAPI release_there(void *message) {
    ((Message *)message)->release(message);
    return 0;
}
// A message main releases when the pipe is gone.
static Message *kept;

// Messages both ways: two reliable ones, the second in many packets, and a small
// unreliable one. The sender's buffer is written over as soon as a call is back.
static const char *exchange(void *n, uint32_t from, uint32_t to) {
    enum { LARGE = 100000 };
    static uint8_t buffer[LARGE];
    static const uint32_t SIZES[3] = {5, LARGE, 700};
    static const int FLAGS[3] = {SEND_RELIABLE, SEND_RELIABLE | SEND_NO_NAGLE, SEND_UNRELIABLE | SEND_NO_NAGLE};
    // 7 SetConnectionUserData, 8 GetConnectionUserData.
    int64_t tag = 0x1234567800000000 + to, number[3];
    if (!SLOT(n, 7, uint8_t(*)(void *, uint32_t, int64_t))(n, to, tag) ||
        SLOT(n, 8, int64_t(*)(void *, uint32_t))(n, to) != tag) {
        return "no-user-data";
    }
    for (int m = 0; m < 3; m++) {
        for (uint32_t i = 0; i < SIZES[m]; i++) {
            buffer[i] = (uint8_t)(i * 7 + m);
        }
        if (send_bytes(n, from, buffer, SIZES[m], FLAGS[m], &number[m]) != RESULT_OK) {
            return "not-sent";
        }
        memset(buffer, 0xCC, SIZES[m]);
    }
    if (SLOT(n, 13, int (*)(void *, uint32_t))(n, from) != RESULT_OK) { // FlushMessagesOnConnection
        return "not-flushed";
    }
    Message *got[4];
    if (receive(n, 14, to, got, 3) != 3) {
        return "not-received";
    }
    int seen = 0;
    for (int i = 0; i < 3; i++) {
        const Message *g = got[i];
        int m = g->size == (int)SIZES[0] ? 0 : g->size == (int)SIZES[1] ? 1 : 2;
        if (g->size != (int)SIZES[m] || g->number != number[m]) {
            return "another-number";
        }
        for (uint32_t b = 0; b < SIZES[m]; b++) {
            if (((const uint8_t *)g->data)[b] != (uint8_t)(b * 7 + m)) {
                return "another-text";
            }
        }
        if (g->connection != to || g->connection_data != tag || g->received <= 0 || g->lane ||
            !(g->flags & SEND_RELIABLE) != !(FLAGS[m] & SEND_RELIABLE)) {
            return "another-header";
        }
        seen |= 1 << m;
    }
    // One is the program's a while longer, one goes on another thread.
    if (kept) {
        got[0]->release(got[0]);
    } else {
        kept = got[0];
    }
    HANDLE thread = CreateThread(NULL, 0, release_there, got[1], 0, NULL);
    if (!thread || WaitForSingleObject(thread, 5000)) {
        return "no-thread";
    }
    CloseHandle(thread);
    got[2]->release(got[2]);
    return seen == 7 ? NULL : "one-came-twice";
}
static const char *sockets_pair(void) {
    for (int v = 0; v < 2; v++) {
        void *n = interface_of(SOCKETS[v]);
        if (!n) {
            return "null";
        }
        Network before = network(n);
        for (int loopback = 0; loopback < 2; loopback++) {
            uint32_t c[2];
            if (!new_pair(n, c, loopback)) {
                return "no-pair";
            }
            const char *wrong = exchange(n, c[0], c[1]);
            wrong = wrong ? wrong : exchange(n, c[1], c[0]);
            int closed = close_connection(n, c[0], 0, NULL) && close_connection(n, c[1], 0, NULL);
            wrong = quiet(n, before, wrong ? wrong : !closed ? "not-closed" : NULL);
            if (wrong) {
                return wrong;
            }
            if (close_connection(n, c[0], 0, NULL) || send_bytes(n, c[0], "x", 1, 0, NULL) == RESULT_OK) {
                return "closed-twice";
            }
        }
    }
    return "both-ways";
}

// SteamNetworkingUtils004 0, AllocateMessage, and 12 SendMessages: with the client's
// buffer, and with this program's own, which its function frees once, on this
// thread. 013's fourth argument leaves a message that is not sent to the caller.
static struct {
    int calls, wrong;
    DWORD thread;
    uint8_t *data;
} freed;
static void free_own(Message *m) {
    freed.calls++;
    freed.wrong |= m->data != freed.data || GetCurrentThreadId() != freed.thread || m->user_data != 0x77 ||
                   memcmp(m->data, "own data", 9);
    memset(m->data, 0xDD, 9);
}
static Message *new_message(uint32_t to, int own) {
    void *u = netutils();
    Message *m = SLOT(u, 0, Message * (*)(void *, int))(u, own ? 0 : 64);
    if (!m || !m->release || (own ? m->data || m->size : !m->data || m->size != 64)) {
        return NULL;
    }
    m->connection = to;
    m->flags = SEND_RELIABLE | SEND_NO_NAGLE;
    if (own) {
        freed.data = malloc(9);
        freed.thread = GetCurrentThreadId();
        freed.calls = freed.wrong = 0;
        memcpy(freed.data, "own data", 9);
        m->data = freed.data;
        m->size = 9;
        m->free_data = free_own;
        m->user_data = 0x77;
    } else {
        memset(m->data, 0x5A, 64);
    }
    return m;
}
static const char *own_buffers(void *n, int v, const uint32_t c[2]) {
    typedef void (*Send2)(void *, int, Message **, int64_t *);
    typedef void (*Send3)(void *, int, Message **, int64_t *, uint8_t);
    for (int own = 0; own < 2; own++) {
        // One for the other end, one for no connection.
        Message *m[2] = {new_message(c[0], own), new_message(0, 0)}, *got[2];
        int64_t numbers[3] = {0, 0, GUARD};
        if (!m[0] || !m[1]) {
            return "no-message";
        }
        Message *unsent = m[1];
        if (v) {
            SLOT(n, 12, Send3)(n, 2, m, numbers, 0);
        } else {
            SLOT(n, 12, Send2)(n, 2, m, numbers);
        }
        if (numbers[0] <= 0 || numbers[1] != -RESULT_INVALID_PARAM || numbers[2] != GUARD) {
            return "another-result";
        }
        if (v && (m[0] || m[1] != unsent)) {
            return "not-given-back";
        }
        if (v) {
            unsent->release(unsent);
        }
        if (receive(n, 14, c[1], got, 1) != 1) {
            return "not-received";
        }
        int same = own ? got[0]->size == 9 && !memcmp(got[0]->data, "own data", 9)
                       : got[0]->size == 64 && ((uint8_t *)got[0]->data)[63] == 0x5A;
        if (!same || got[0]->number != numbers[0]) {
            return "another-text";
        }
        got[0]->release(got[0]);
        if (own) {
            free(freed.data);
            if (freed.calls != 1 || freed.wrong) {
                return "not-freed-once";
            }
        }
    }
    // Not sent at all; and one the client refuses, which 012 frees itself.
    Message *m = new_message(0, 1);
    int64_t number = 0;
    if (!m) {
        return "no-message";
    }
    if (v) {
        SLOT(n, 12, Send3)(n, 1, &m, &number, 0);
        if (!m || m->data != freed.data || m->free_data != free_own || freed.calls) {
            return "not-as-it-was";
        }
        m->release(m);
    } else {
        SLOT(n, 12, Send2)(n, 1, &m, &number);
    }
    free(freed.data);
    return number != -RESULT_INVALID_PARAM ? "another-result" : freed.calls != 1 || freed.wrong ? "not-freed-once" : NULL;
}
static const char *sockets_buffers(void) {
    void *u = netutils();
    if (!u || SLOT(u, 0, void *(*)(void *, int))(u, -1)) {
        return "a-negative-size";
    }
    for (int v = 0; v < 2; v++) {
        void *n = interface_of(SOCKETS[v]);
        uint32_t c[2];
        if (!n || !new_pair(n, c, 0)) {
            return "no-pair";
        }
        const char *wrong = own_buffers(n, v, c);
        close_connection(n, c[0], 0, NULL);
        close_connection(n, c[1], 0, NULL);
        if (wrong) {
            return wrong;
        }
    }
    return "freed-once";
}

// 24 CreatePollGroup, 26 SetConnectionPollGroup, 27 ReceiveMessagesOnPollGroup, 25
// DestroyPollGroup: both ends of a pair in one group.
static const char *sockets_poll_group(void) {
    void *n = interface_of(SOCKETS[0]);
    uint32_t c[2];
    if (!n || !new_pair(n, c, 0)) {
        return "no-pair";
    }
    typedef uint8_t (*Set)(void *, uint32_t, uint32_t);
    uint32_t group = SLOT(n, 24, uint32_t(*)(void *))(n);
    if (!group || !SLOT(n, 26, Set)(n, c[0], group) || !SLOT(n, 26, Set)(n, c[1], group)) {
        return "no-group";
    }
    // More than the bridge asks the client for at a time.
    enum { EACH = 50 };
    static Message *got[2 * EACH + 1];
    int count[2] = {0, 0};
    for (int i = 0; i < 2 * EACH; i++) {
        uint8_t text = (uint8_t)(i / 2);
        if (send_bytes(n, c[i % 2], &text, 1, SEND_RELIABLE | SEND_NO_NAGLE, NULL) != RESULT_OK) {
            return "not-sent";
        }
    }
    if (receive(n, 27, group, got, 2 * EACH) != 2 * EACH) {
        return "not-received";
    }
    int ordered = 1;
    for (int i = 0; i < 2 * EACH; i++) {
        int end = got[i]->connection == c[0] ? 0 : 1;
        ordered &= got[i]->connection == c[end] && *(uint8_t *)got[i]->data == count[end]++;
        got[i]->release(got[i]);
    }
    int gone = SLOT(n, 25, uint8_t(*)(void *, uint32_t))(n, group) && !SLOT(n, 26, Set)(n, c[0], group);
    close_connection(n, c[0], 0, NULL);
    close_connection(n, c[1], 0, NULL);
    return !ordered || count[0] != EACH ? "another-order" : gone ? "from-both-ends" : "not-destroyed";
}

// 15 GetConnectionInfo, 16 GetConnectionRealTimeStatus with its lanes, 20
// ConfigureConnectionLanes, 17 GetDetailedConnectionStatus, 9 and 10, the name: each
// writes its struct and nothing behind it.
typedef struct {
    uint8_t identity[136];
    int64_t user_data;
    uint32_t listen_socket;
    uint8_t address[18], pad[2];
    uint32_t pop_remote, pop_relay;
    int32_t state, end_reason;
    char end_text[128], description[128];
    int32_t flags;
    uint32_t reserved[63];
} Info;
_Static_assert(sizeof(Info) == 696 && offsetof(Info, state) == 176, "SteamNetConnectionInfo_t (D1052)");
enum { STATE_CONNECTING = 1, STATE_CONNECTED = 3, STATE_CLOSED_BY_PEER = 4 };
static const char *sockets_status(void) {
    typedef int (*RealTime)(void *, uint32_t, void *, int, void *);
    typedef int (*Lanes)(void *, uint32_t, int, const int *, const uint16_t *);
    typedef int (*Detailed)(void *, uint32_t, char *, int);
    typedef uint8_t (*GetName)(void *, uint32_t, char *, int);
    void *n = interface_of(SOCKETS[1]);
    uint32_t c[2];
    if (!n || !new_pair(n, c, 1)) {
        return "no-pair";
    }
    struct {
        Info info;
        uint8_t guard[16];
    } i;
    memset(&i, 0xEE, sizeof i);
    if (!SLOT(n, 15, uint8_t(*)(void *, uint32_t, void *))(n, c[0], &i) || i.info.state != STATE_CONNECTED ||
        !memchr(i.info.description, 0, 128) || !untouched(i.guard, 16)) {
        return "no-info";
    }
    char name[40];
    memset(name, 0xEE, sizeof name);
    SLOT(n, 9, void (*)(void *, uint32_t, const char *))(n, c[0], "one end of a pair");
    if (!SLOT(n, 10, GetName)(n, c[0], name, 8) || memcmp(name, "one end", 8) || !untouched(name + 8, 32)) {
        return "another-name";
    }

    // Two lanes, and a message on the second.
    static const int PRIORITIES[2] = {0, 1};
    static const uint16_t WEIGHTS[2] = {1, 1};
    if (SLOT(n, 20, Lanes)(n, c[0], 2, PRIORITIES, WEIGHTS) != RESULT_OK) {
        return "no-lanes";
    }
    Message *m = new_message(c[0], 0), *got[2];
    if (!m) {
        return "no-message";
    }
    m->lane = 1;
    int64_t number = 0;
    SLOT(n, 12, void (*)(void *, int, Message **, int64_t *, uint8_t))(n, 1, &m, &number, 1);
    if (number <= 0 || receive(n, 14, c[1], got, 1) != 1 || got[0]->lane != 1) {
        return "another-lane";
    }
    got[0]->release(got[0]);
    struct {
        int32_t state, ping;
        float quality[2], rates[4];
        int32_t rate, pending[3];
        int64_t queued;
        uint32_t reserved[16];
        uint8_t guard[16];
    } status;
    _Static_assert(offsetof(__typeof__(status), guard) == 120, "SteamNetConnectionRealTimeStatus_t");
    struct {
        int32_t pending[4];
        int64_t queued;
        uint32_t reserved[10];
    } lanes[3];
    _Static_assert(sizeof lanes[0] == 64, "SteamNetConnectionRealTimeLaneStatus_t");
    memset(&status, 0xEE, sizeof status);
    memset(lanes, 0xEE, sizeof lanes);
    if (SLOT(n, 16, RealTime)(n, c[0], &status, 0, NULL) != RESULT_OK || status.state != STATE_CONNECTED ||
        untouched(&status, 120) || !untouched(status.guard, 16)) {
        return "no-real-time-status";
    }
    if (SLOT(n, 16, RealTime)(n, c[0], NULL, 2, lanes) != RESULT_OK || untouched(&lanes[1], 24) ||
        !untouched(&lanes[2], 64) || SLOT(n, 16, RealTime)(n, c[0], &status, 3, lanes) != RESULT_INVALID_PARAM) {
        return "no-lane-status";
    }

    char text[2048];
    memset(text, 0xEE, sizeof text);
    int needed = SLOT(n, 17, Detailed)(n, c[0], text, 16);
    if (needed <= 16 || !memchr(text, 0, 16) || !untouched(text + 16, sizeof text - 16)) {
        return "no-short-text";
    }
    if (needed <= 1500 && (SLOT(n, 17, Detailed)(n, c[0], text, 2000) || !strstr(text, "one end of a pair"))) {
        return "no-text";
    }
    close_connection(n, c[0], 0, NULL);
    close_connection(n, c[1], 0, NULL);
    return SLOT(n, 17, Detailed)(n, c[0], text, 2000) == -1 ? "in-the-structs" : "of-a-closed-one";
}

// SteamNetConnectionStatusChangedCallback_t (1221), 712 bytes on Windows.
typedef struct {
    uint32_t connection;
    Info info;
    int32_t old_state;
} StatusChanged;
_Static_assert(sizeof(StatusChanged) == 712 && offsetof(StatusChanged, old_state) == 704, "in the Windows layout");

// A listen socket and a connection to it, each with a function among its options:
// config values 201, the status changes, which arrive in 41 RunCallbacks, on this
// thread; and 23, IP_AllowWithoutAuth, 2, or the client would ask Valve for a
// certificate.
static struct {
    void *sockets;
    DWORD thread;
    uint32_t listen, server, client;
    int connected, closed, wrong;
} link;
static void link_status(int end, const StatusChanged *s) {
    link.wrong |= GetCurrentThreadId() != link.thread;
    if (s->info.state == STATE_CONNECTING && end == 0) {
        link.server = s->connection;
        link.wrong |= s->info.listen_socket != link.listen;
        // 4 AcceptConnection, from inside the callback, as games do.
        link.wrong |= SLOT(link.sockets, 4, int (*)(void *, uint32_t))(link.sockets, s->connection) != RESULT_OK;
    } else if (s->info.state == STATE_CONNECTED) {
        link.connected |= 1 << end;
    } else if (s->info.state == STATE_CLOSED_BY_PEER && end == 0) {
        link.closed = s->connection == link.server && s->old_state == STATE_CONNECTED && s->info.end_reason == 1234 &&
                              !strncmp(s->info.end_text, "over", 5)
                          ? 1
                          : -1;
    }
}
static void server_status(void *s) { link_status(0, s); }
static void client_status(void *s) { link_status(1, s); }
static void run_link(const int *until, int value) {
    for (int t = 0; t < 500 && *until != value; t++) {
        SLOT(link.sockets, 41, void (*)(void *))(link.sockets);
        Sleep(10);
    }
}
static const char *link_and_close(void *n) {
    typedef uint32_t (*Open)(void *, const Address *, int, const Option *);
    Option options[2][2] = {{{23, NET_INT32, {2}}, {201, NET_FUNCTION, {.function = server_status}}},
                            {{23, NET_INT32, {2}}, {201, NET_FUNCTION, {.function = client_status}}}};
    Option given[2][2];
    memcpy(given, options, sizeof options);
    Address at = {.ip = {[10] = 0xFF, 0xFF, 127, 0, 0, 1}}, bound;
    // 0 CreateListenSocketIP, on a port nobody has; 1 ConnectByIPAddress.
    for (int t = 0; t < 20 && !link.listen; t++) {
        at.port = (uint16_t)(20000 + (GetCurrentProcessId() * 7 + t * 131) % 12000);
        link.listen = SLOT(n, 0, Open)(n, &at, 2, options[0]);
    }
    if (!link.listen) {
        return "no-listen-socket";
    }
    memset(&bound, 0xEE, sizeof bound);
    // 18 GetListenSocketAddress.
    if (!SLOT(n, 18, uint8_t(*)(void *, uint32_t, Address *))(n, link.listen, &bound) || memcmp(&bound, &at, 18) ||
        !untouched(bound.guard, sizeof bound.guard)) {
        return "another-address";
    }
    link.client = SLOT(n, 1, Open)(n, &at, 2, options[1]);
    if (!link.client) {
        return "no-connection";
    }
    run_link(&link.connected, 3);
    if (link.connected != 3) {
        return "not-connected";
    }
    Message *got[2];
    if (send_bytes(n, link.server, "hello", 6, SEND_RELIABLE | SEND_NO_NAGLE, NULL) != RESULT_OK ||
        receive(n, 14, link.client, got, 1) != 1 || strcmp(got[0]->data, "hello")) {
        return "not-received";
    }
    // Released when its connection is gone.
    int ok = close_connection(n, link.client, 1234, "over");
    link.client = 0;
    run_link(&link.closed, 1);
    got[0]->release(got[0]);
    return !ok || link.closed != 1 ? "no-reason"
           : link.wrong            ? "another-status"
           : memcmp(given, options, sizeof given) ? "options-changed"
                                                  : NULL;
}
static const char *sockets_options(void) {
    void *n = interface_of(SOCKETS[1]);
    if (!n) {
        return "null";
    }
    memset(&link, 0, sizeof link);
    link.sockets = n;
    link.thread = GetCurrentThreadId();
    Network before = network(n);
    const char *wrong = link_and_close(n);
    if (link.client) {
        close_connection(n, link.client, 0, NULL);
    }
    if (link.server) {
        close_connection(n, link.server, 0, NULL);
    }
    if (link.listen) {
        SLOT(n, 6, uint8_t(*)(void *, uint32_t))(n, link.listen); // CloseListenSocket
    }
    return quiet(n, before, wrong ? wrong : "functions-run");
}

// Without a function the same change is callback 1221.
typedef struct {
    uint32_t connection;
    int seen, size;
    StatusChanged last;
} Changes;
static void on_change(const CallbackMsg *msg, void *context) {
    Changes *c = context;
    if (msg->id == 1221) {
        c->size = msg->size;
        if (msg->size == sizeof c->last && *(uint32_t *)msg->param == c->connection) {
            memcpy(&c->last, msg->param, sizeof c->last);
            c->seen++;
        }
    }
}
static const char *sockets_callback(void) {
    void *n = interface_of(SOCKETS[0]);
    uint32_t c[2];
    if (!n || !new_pair(n, c, 0)) {
        return "no-pair";
    }
    Changes changes = {.connection = c[1]};
    if (!close_connection(n, c[0], 1235, "gone")) {
        return "not-closed";
    }
    for (int t = 0; t < 100 && changes.last.info.state != STATE_CLOSED_BY_PEER; t++) {
        pump(on_change, &changes);
        Sleep(20);
    }
    close_connection(n, c[1], 0, NULL);
    const StatusChanged *s = &changes.last;
    if (!changes.seen) {
        return changes.size ? "another-size" : "no-callback";
    }
    return s->info.state == STATE_CLOSED_BY_PEER && s->old_state == STATE_CONNECTED && s->info.end_reason == 1235 &&
                   !strncmp(s->info.end_text, "gone", 5)
               ? "windows-layout"
               : "another-status";
}

// 1 GetRelayNetworkStatus, a read: the same before and after two seconds of
// pumping, so that neither it nor a check above started the relay network.
static const char *net_relay_status(void) {
    typedef struct {
        int32_t words[4];
        char text[256];
        uint8_t guard[16];
    } Status;
    typedef int (*Get)(void *, Status *);
    void *n = netutils();
    if (!n) {
        return "null";
    }
    Status s[2];
    int answer[2];
    memset(s, 0xEE, sizeof s);
    for (int i = 0; i < 2; i++) {
        answer[i] = SLOT(n, 1, Get)(n, &s[i]);
        if (!untouched(s[i].guard, sizeof s[i].guard)) {
            return "past-the-end";
        }
        if (!memchr(s[i].text, 0, sizeof s[i].text)) {
            return "no-text";
        }
        for (int t = 0; !i && t < 40; t++) {
            pump(NULL, NULL);
            Sleep(50);
        }
    }
    if (SLOT(n, 1, Get)(n, NULL) != answer[1]) {
        return "differs-without-a-struct";
    }
    if (answer[0] != answer[1] || memcmp(&s[0], &s[1], sizeof s[0])) {
        return "changed";
    }
    // Written, all zeros and no text: nothing was asked of the relay network yet.
    static const Status NOTHING;
    return !answer[0] && !memcmp(&s[0], &NOTHING, offsetof(Status, guard)) ? "not-started" : "started";
}

// D1054: a game server of Spacewar (Q11d, the user's yes): anonymous, insecure,
// never advertised, logged off as soon as it was logged on. It has a pipe and a
// user of its own, made as SteamGameServer_Init makes them. What the client does
// for it on the network (read in its code first): with 0xFFFF as the query port it
// opens no socket for the server lists, the game port is a number it keeps, and
// the logon is this process's own way out to Steam: TCP connections and small UDP pings
// to its connection managers, and a listener on 127.0.0.1 (observed).
static int gs_pipe, gs_user, gs_logon, gs_connected, gs_strangers;
static void *gs; // SteamGameServer015

// The object of an interface version for the server's user, on its pipe.
static void *server_interface(const char *version) {
    return SLOT(client, 12, void *(*)(void *, int, int, const char *))(client, gs_user, gs_pipe, version);
}

// The client's pipe meanwhile gives nothing of the server's logon: neither
// SteamServersConnected_t (101) nor its failure or end (102, 103), nor
// GSPolicyResponse_t (115). Its own user was connected before.
static void gs_not_ours(const CallbackMsg *msg, void *context) {
    (void)context;
    gs_strangers += (msg->id >= 101 && msg->id <= 103) || msg->id == 115;
}

// One turn of both pumps: the server's as SteamGameServer_RunCallbacks makes it,
// without a RunFrame.
static void gs_pump(void) {
    CallbackMsg msg;
    void *unused = NULL;
    for (int i = 0; i < 4096 && get_callback(gs_pipe, &msg, &unused); i++) {
        gs_connected |= msg.id == 101;
        free_last_callback(gs_pipe);
    }
    pump(gs_not_ours, NULL);
    Sleep(50);
}

// 8 BLoggedOn.
static int gs_logged_on(void) { return SLOT(gs, 8, uint8_t(*)(void *))(gs); }

// Log the server off and release its user, then its pipe, whatever was reached:
// SteamGameServer_Shutdown's steps. Main calls it too, for a run without gs.logoff.
static int gs_stop(void) {
    int off = 1, released = 1;
    if (gs_logon) {
        SLOT(gs, 7, void (*)(void *))(gs); // LogOff
        for (int i = 0; i < 100 && gs_logged_on(); i++) {
            gs_pump();
        }
        off = !gs_logged_on();
        gs_logon = 0;
    }
    if (gs_user) {
        SLOT(client, 4, void (*)(void *, int, int))(client, gs_pipe, gs_user);
    }
    if (gs_pipe) {
        released = SLOT(client, 1, uint8_t(*)(void *, int))(client, gs_pipe);
    }
    gs = NULL;
    gs_pipe = gs_user = 0;
    return off && released;
}

// SteamClient023 3, CreateLocalUser(&pipe, k_EAccountTypeGameServer), makes the
// pipe and the user; then every game-server version is an object, and the
// server's Utils are not the client's.
static const char *gs_start(void) {
    gs_user = SLOT(client, 3, int (*)(void *, int *, int))(client, &gs_pipe, 3);
    if (!gs_user || !gs_pipe) {
        return "no-user";
    }
    // The client numbers the users of each pipe from 1, so the pipe alone tells
    // the server's from the client's (observed).
    if (gs_pipe == pipe_handle) {
        return "the-clients-pipe";
    }
    static const char *const VERSIONS[] = {"SteamGameServer012", "SteamGameServer014", "SteamGameServer015",
                                           "SteamGameServerStats001", "SteamUtils010",
                                           // D1182: the versions before them.
                                           "SteamGameServer005", "SteamGameServer008", "SteamGameServer009",
                                           "SteamGameServer010", "SteamGameServer011", "SteamGameServer013",
                                           "SteamMasterServerUpdater001"};
    enum { COUNT = sizeof VERSIONS / sizeof *VERSIONS };
    void *objects[COUNT];
    for (int i = 0; i < COUNT; i++) {
        objects[i] = server_interface(VERSIONS[i]);
        for (int j = 0; j < i; j++) {
            if (objects[i] == objects[j]) {
                return "same-object";
            }
        }
        if (!objects[i]) {
            return "null";
        }
    }
    if (objects[4] == utils) {
        return "the-clients-utils";
    }
    gs = objects[2];
    // 0 InitGameServer(ip, game port, query port, flags, app, version): no flag is
    // an insecure server (0x02 is the secure one).
    typedef uint8_t (*InitServer)(void *, uint32_t, uint16_t, uint16_t, uint32_t, uint32_t, const char *);
    if (!SLOT(gs, 0, InitServer)(gs, 0, 27015, 0xFFFF, 0, APP, "1.0.0.0")) {
        return "no";
    }
    // 1 SetProduct, 2 SetGameDescription, 4 SetDedicatedServer: a logon needs them.
    SLOT(gs, 1, void (*)(void *, const char *))(gs, "spacewar");
    SLOT(gs, 2, void (*)(void *, const char *))(gs, "minwine bridge check");
    SLOT(gs, 4, void (*)(void *, uint8_t))(gs, 1);
    return SLOT(gs, 9, uint8_t(*)(void *))(gs) ? "secure" : "yes"; // BSecure
}
static const char *gs_init(void) {
    const char *r = gs_start();
    if (strcmp(r, "yes")) {
        gs_stop();
    }
    return r;
}

// 6 LogOnAnonymous: the callback on the server's pipe, and BLoggedOn.
static const char *gs_log_on(void) {
    if (!gs) {
        return "no-server";
    }
    gs_logon = 1;
    SLOT(gs, 6, void (*)(void *))(gs);
    for (int i = 0; i < 400 && !(gs_connected && gs_logged_on()); i++) {
        gs_pump();
    }
    return gs_logged_on() ? gs_connected ? "yes" : "no-callback" : gs_connected ? "callback-only" : "no";
}

// 10 GetSteamID, a CSteamID through MSVC's hidden pointer: its account type (bits
// 52 to 55) is a game server's, 3, or an anonymous one's, 4; never the user's.
static const char *gs_steam_id(void) {
    if (!gs) {
        return "no-server";
    }
    uint64_t id = 0;
    SLOT(gs, 10, uint64_t * (*)(void *, uint64_t *))(gs, &id);
    int type = (int)(id >> 52 & 15);
    return id == own_id() ? "the-users" : type == 3 || type == 4 ? "yes" : "no";
}

// 33 GetPublicIP, a SteamIPAddress_t (20 bytes) through the hidden pointer: only
// whether Steam said one.
static const char *gs_public_ip(void) {
    if (!gs) {
        return "no-server";
    }
    struct {
        uint8_t address[16];
        int32_t type;
        uint8_t guard[16];
    } ip;
    static const uint8_t ZERO[16];
    for (int i = 0; i < 60; i++) {
        memset(&ip, 0xEE, sizeof ip);
        void *r = SLOT(gs, 33, void *(*)(void *, void *))(gs, &ip);
        if (r != &ip || (ip.type & ~1) || !untouched(ip.guard, sizeof ip.guard)) {
            return r != &ip ? "another-pointer" : (ip.type & ~1) ? "no-type" : "past-the-end";
        }
        if (memcmp(ip.address, ZERO, sizeof ZERO)) {
            return "known";
        }
        gs_pump();
    }
    return "not-known";
}

// 7 LogOff and the release of the user and the pipe; no callback went to the wrong
// pipe in all this time.
static const char *gs_log_off(void) {
    if (!gs) {
        return "no-server";
    }
    return !gs_stop() ? "not-off" : gs_strangers ? "callbacks-mixed" : "done";
}

// The client's own pipe after the server's is gone: its objects answer, and a call
// of its own completes.
static const char *gs_client_after(void) {
    if (gs_pipe) {
        return "server-still-there";
    }
    void *user = interface_of("SteamUser023");
    if (!user || !SLOT(user, 1, uint8_t(*)(void *))(user)) { // BLoggedOn
        return "not-logged-on";
    }
    return !strcmp(player_count(), "counted") ? "works" : "no-call-result";
}

// Pipes with a user of the client's and five interfaces each, as many as a game
// server that starts and stops for hours would make: the bridge's places for
// objects (256) come back with each pipe. No server is started here.
static const char *gs_pipes(void) {
    static const char *const VERSIONS[] = {"SteamUser023", "SteamUtils010", "SteamFriends018",
                                           "STEAMAPPS_INTERFACE_VERSION009", "STEAMUSERSTATS_INTERFACE_VERSION013"};
    const char *answer = "objects-every-time";
    for (int i = 0; i < 100 && !strcmp(answer, "objects-every-time"); i++) {
        int pipe = SLOT(client, 0, int (*)(void *))(client);
        int user = pipe ? SLOT(client, 2, int (*)(void *, int))(client, pipe) : 0;
        for (int v = 0; user && v < 5; v++) {
            typedef void *(*Generic)(void *, int, int, const char *);
            if (!SLOT(client, 12, Generic)(client, user, pipe, VERSIONS[v])) {
                answer = "null";
            }
        }
        if (user) {
            SLOT(client, 4, void (*)(void *, int, int))(client, pipe, user);
        } else {
            answer = "no-user";
        }
        if (pipe && !SLOT(client, 1, uint8_t(*)(void *, int))(client, pipe)) {
            answer = "not-released";
        }
    }
    return answer;
}

// D1057: ISteamHTMLSurface with one page, about:blank, which asks nobody for
// anything. Init connects to the browser process of the user's running Steam, and
// CreateBrowser makes a browser there without a window: only its pixels come here
// (both read in the client's code first). Where that process is not there, Init
// answers false: `unavailable`, in every line but the last.
typedef struct { // HTML_NeedsPaint_t (4502)
    uint32_t browser;
    const uint8_t *pixels;
    uint32_t wide, tall, x, y, update_wide, update_tall, scroll_x, scroll_y;
    float scale;
    uint32_t serial;
} Paint;
_Static_assert(sizeof(Paint) == X64_OR_X86(56, 48), "in the Windows layout");
typedef struct { // HTML_URLChanged_t (4505)
    uint32_t browser;
    const char *url, *post;
    uint8_t redirect;
    const char *title;
    uint8_t new_navigation;
} Changed;
_Static_assert(sizeof(Changed) == X64_OR_X86(48, 24), "in the Windows layout");
typedef struct { // HTML_FinishedRequest_t (4506)
    uint32_t browser;
    const char *url, *title;
} Finished;
_Static_assert(sizeof(Finished) == X64_OR_X86(24, 12), "in the Windows layout");

enum { PAGE_WIDE = 200, PAGE_TALL = 120 };
static struct {
    void *surface; // STEAMHTMLSURFACE_INTERFACE_VERSION_005 after its Init
    uint32_t browser;
    Completed created;
    int changed, finished, paints;
    int handlers, strays; // what `registered` was asked in one frame
    DWORD thread;
    const char *wrong; // the first thing that was
    Paint paint;
    uint32_t sum;
} html;

// Of every pixel of a paint, four bytes each.
static uint32_t pixel_sum(const Paint *p) {
    uint32_t sum = 0;
    for (size_t i = 0; i < (size_t)p->wide * p->tall * 4; i++) {
        sum = sum * 31 + ((const volatile uint8_t *)p->pixels)[i];
    }
    return sum;
}
static void html_want(int good, const char *otherwise) {
    if (!good && !html.wrong) {
        html.wrong = otherwise;
    }
}
static void on_html(const CallbackMsg *msg, void *context) {
    (void)context;
    completed(msg, &html.created);
    if (msg->id == 4502) {
        const Paint *p = msg->param;
        html_want(msg->size == sizeof *p && p->browser == html.browser && p->pixels, "another-paint");
        html_want(p->wide <= 4096 && p->tall <= 4096, "another-size");
        if (html.wrong) {
            return;
        }
        html.paint = *p;
        html.sum = pixel_sum(p);
        html.paints++;
    } else if (msg->id == 4505) {
        const Changed *c = msg->param;
        html_want(msg->size == sizeof *c && c->browser == html.browser && c->url && c->title, "another-change");
        html_want(html.wrong || !strcmp(c->url, "about:blank"), "another-page");
        html.changed++;
    } else if (msg->id == 4506) {
        const Finished *f = msg->param;
        // Its address is empty for about:blank (observed).
        html_want(msg->size == sizeof *f && f->browser == html.browser && f->url && f->title, "another-end");
        html.finished++;
    }
}
static void html_wait(const int *until) {
    for (int i = 0; i < 400 && !*until; i++) {
        pump(on_html, NULL);
        if (!*until) {
            Sleep(50);
        }
    }
}

// 4 RemoveBrowser and 2 Shutdown, whatever was reached. Main calls it too.
static int html_stop(void) {
    int done = 1;
    if (html.browser) {
        SLOT(html.surface, 4, void (*)(void *, uint32_t))(html.surface, html.browser);
        html.browser = 0;
        pump(NULL, NULL);
    }
    if (html.surface) {
        done = SLOT(html.surface, 2, uint8_t(*)(void *))(html.surface);
        html.surface = NULL;
    }
    return done;
}

// 1 Init, 3 CreateBrowser with the client's own user agent and no style, and its
// result, HTML_BrowserReady_t (4501): the browser's handle.
static const char *html_start(void) {
    void *h = interface_of("STEAMHTMLSURFACE_INTERFACE_VERSION_005");
    if (!h) {
        return "null";
    }
    if (!SLOT(h, 1, uint8_t(*)(void *))(h)) {
        return "unavailable";
    }
    html.surface = h;
    typedef uint64_t (*Create)(void *, const char *, const char *);
    html.created = (Completed){SLOT(h, 3, Create)(h, NULL, NULL), 0, 0, 0};
    if (!html.created.call) {
        return "no-call";
    }
    html_wait(&html.created.completed);
    if (!html.created.completed) {
        return "timeout";
    }
    if (html.created.id != 4501 || html.created.size != 4) {
        return "another-struct";
    }
    struct {
        uint32_t browser;
        uint8_t guard[12];
    } ready;
    memset(&ready, 0xEE, sizeof ready);
    uint8_t failed = 1;
    if (!get_call_result(pipe_handle, html.created.call, &ready, 4, 4501, &failed) || failed) {
        return "unavailable";
    }
    if (!ready.browser || !untouched(ready.guard, sizeof ready.guard)) {
        return ready.browser ? "past-the-end" : "no-handle";
    }
    html.browser = ready.browser;
    return "ready";
}
static const char *html_browser(void) {
    const char *r = html_start();
    if (strcmp(r, "ready")) {
        html_stop();
    }
    return r;
}

// 5 LoadURL(browser, "about:blank", no post data), to its end. For this page the
// client makes no HTML_StartRequest_t (4503), with a handler or without (observed).
static const char *html_page(void) {
    if (!html.browser) {
        return "unavailable";
    }
    typedef void (*Load)(void *, uint32_t, const char *, const char *);
    SLOT(html.surface, 5, Load)(html.surface, html.browser, "about:blank", NULL);
    html_wait(&html.finished);
    return html.wrong ? html.wrong : !html.finished ? "not-finished" : html.changed ? "loaded" : "no-address";
}

// 6 SetSize, then a paint of that size, whose pixels can be read, all of them, and
// are still there when its callback is freed: until the next RunFrame.
static const char *html_paint(void) {
    if (!html.browser) {
        return "unavailable";
    }
    html.paint.wide = 0;
    SLOT(html.surface, 6, void (*)(void *, uint32_t, uint32_t, uint32_t))
    (html.surface, html.browser, PAGE_WIDE, PAGE_TALL);
    for (int i = 0; i < 400 && (html.paint.wide != PAGE_WIDE || html.paint.tall != PAGE_TALL); i++) {
        Sleep(i ? 50 : 0);
        html.paints = 0;
        pump(on_html, NULL);
    }
    const Paint *p = &html.paint;
    return html.wrong                                                           ? html.wrong
           : !html.paints                                                       ? "no-paint"
           : p->x + p->update_wide > p->wide || p->y + p->update_tall > p->tall ? "another-update"
           : p->scroll_x || p->scroll_y || p->scale < 0.1f || p->scale > 10.0f  ? "another-scroll"
           : pixel_sum(p) != html.sum                                           ? "pixels-gone"
                                                                                : "all-pixels";
}

// With an ISteamHTMLSurface the bridge asks the program, once in each frame and on
// its thread, whether it has a handler for the five callbacks the client asks about.
static const char *html_handlers(void) {
    if (!html.browser) {
        return "unavailable";
    }
    html.handlers = html.strays = 0;
    html.thread = GetCurrentThreadId();
    SLOT(utils, 14, void (*)(void *))(utils);
    html.thread = 0;
    return html.handlers == 5 && !html.strays ? "asked-in-the-frame" : html.handlers ? "asked-otherwise" : "not-asked";
}
static const char *html_end(void) { return html_stop() ? "yes" : "no"; }

// D1058: SteamParties002 0, GetNumActiveBeacons, those of this app that the client
// knows, and 4, GetNumAvailableBeaconLocations, where the user could put one: the
// friends list and their groups. Both only count what the client has.
static const char *parties_read(void) {
    void *p = interface_of("SteamParties002");
    if (!p) {
        return "null";
    }
    if (SLOT(p, 0, uint32_t(*)(void *))(p) > 10000) {
        return "too-many-beacons";
    }
    uint32_t places[2] = {0xEEEEEEEE, 0xEEEEEEEE};
    if (!SLOT(p, 4, uint8_t(*)(void *, uint32_t *))(p, places)) {
        return "no-answer";
    }
    return places[1] != 0xEEEEEEEE ? "past-the-end" : places[0] > 10000 ? "too-many-places" : "counted";
}

// D1058: ISteamRemotePlay 0, GetSessionCount, in the four versions: 0 unless the
// user is streaming, which is also what a call that was not made gives.
static const char *remote_sessions(void) {
    static const char *const VERSIONS[] = {
        "STEAMREMOTEPLAY_INTERFACE_VERSION001", "STEAMREMOTEPLAY_INTERFACE_VERSION002",
        "STEAMREMOTEPLAY_INTERFACE_VERSION003", "STEAMREMOTEPLAY_INTERFACE_VERSION004"};
    uint32_t count[4];
    for (int i = 0; i < 4; i++) {
        void *r = interface_of(VERSIONS[i]);
        if (!r) {
            return "null";
        }
        count[i] = SLOT(r, 0, uint32_t(*)(void *))(r);
        if (count[i] != count[0]) {
            return "differs";
        }
    }
    return count[0] > 100 ? "too-many" : "same-in-every-version";
}

// D1182: the versions games of 2007 to 2015 ask for. A read or two of each old
// version whose methods read something gives today's answer: its methods are where
// the description has them. Names and IDs are compared, never printed.
enum { NUMBER, YES_NO, TEXT, STEAM_ID, USER };
static const struct {
    const char *name, *versions; // the interface, and the old versions
    int slot;                    // of the method in each of them
    const char *today;           // a version of today, and the slot there
    int today_slot, kind;
} OLD[] = {
    {"SteamUser", "006 007 008 009 010 011 012 013 014 015 016 018 020 022", 0, "023", 0, NUMBER}, // GetHSteamUser
    {"SteamUser", "008 009 010 011 012 013 014 015 016 018 020 022", 1, "023", 1, YES_NO}, // BLoggedOn
    {"SteamUser", "006 007", 3, "023", 1, YES_NO}, // BLoggedOn
    {"SteamUser", "008 009 010 011 012 013 014 015 016 018 020 022", 2, "023", 2, STEAM_ID}, // GetSteamID
    {"SteamUser", "006 007", 4, "023", 2, STEAM_ID}, // GetSteamID
    {"SteamFriends", "003 004 005 006 007 008 009 010 011 012 013 014", 0, "018", 0, TEXT}, // GetPersonaName
    {"SteamFriends", "003 004 005 006 007 008 009 010 011 012 013 014", 2, "018", 1, NUMBER}, // GetPersonaState
    {"SteamUtils", "002 004 005 006 008", 2, "010", 2, NUMBER}, // GetConnectedUniverse
    {"SteamUtils", "002 004 005 006 008", 9, "010", 9, NUMBER}, // GetAppID
    {"STEAMAPPS_INTERFACE_VERSION", "002 003 004 005 007", 0, "009", 0, YES_NO}, // BIsSubscribed
    {"STEAMAPPS_INTERFACE_VERSION", "002 003 004 005 007", 4, "009", 4, TEXT}, // GetCurrentGameLanguage
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "002", 4, "016", 18, NUMBER}, // GetFileCount
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "001", 5, "016", 18, NUMBER}, // GetFileCount
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "003", 9, "016", 18, NUMBER}, // GetFileCount
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "004 005 006 007", 11, "016", 18, NUMBER}, // GetFileCount
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "008 009 010 011 012", 15, "016", 18, NUMBER}, // GetFileCount
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "013", 18, "016", 18, NUMBER}, // GetFileCount
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "003", 13, "016", 22, YES_NO}, // IsCloudEnabledForApp
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "004 005 006 007", 15, "016", 22, YES_NO}, // IsCloudEnabledForApp
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "008 009 010 011 012", 19, "016", 22, YES_NO}, // IsCloudEnabledForApp
    {"STEAMREMOTESTORAGE_INTERFACE_VERSION", "013", 22, "016", 22, YES_NO}, // IsCloudEnabledForApp
    {"SteamMatchMaking", "002 003 004 005 006 007 008", 0, "009", 0, NUMBER}, // GetFavoriteGameCount
    {"STEAMUGC_INTERFACE_VERSION", "002 003 004", 27, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "005", 40, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "006", 44, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "007", 50, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "008", 55, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "009", 56, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "012", 59, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "013", 61, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "014", 62, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"STEAMUGC_INTERFACE_VERSION", "017 018", 70, "020", 74, NUMBER}, // GetNumSubscribedItems
    {"SteamClient", "007 008 009 010 011 012 013 016 018 019", 5, "", 0, USER}, // GetISteamUser
    {"SteamClient", "006", 6, "", 0, USER}, // GetISteamUser
};
static int same_answer(void *a, int slot_a, void *b, int slot_b, int kind) {
    if (kind == NUMBER) {
        return SLOT(a, slot_a, int (*)(void *))(a) == SLOT(b, slot_b, int (*)(void *))(b);
    }
    if (kind == YES_NO) {
        return SLOT(a, slot_a, uint8_t(*)(void *))(a) == SLOT(b, slot_b, uint8_t(*)(void *))(b);
    }
    if (kind == TEXT) {
        const char *s = SLOT(a, slot_a, const char *(*)(void *))(a), *t = SLOT(b, slot_b, const char *(*)(void *))(b);
        return s && t && *s && !strcmp(s, t);
    }
    uint64_t id[2] = {0, 0};
    SLOT(a, slot_a, uint64_t * (*)(void *, uint64_t *))(a, &id[0]);
    SLOT(b, slot_b, uint64_t * (*)(void *, uint64_t *))(b, &id[1]);
    return id[0] && id[0] == id[1];
}
static const char *old_versions(void) {
    static char wrong[96];
    for (size_t i = 0; i < sizeof OLD / sizeof *OLD; i++) {
        for (const char *v = OLD[i].versions; *v; v += v[3] ? 4 : 3) {
            char version[64], today[64];
            snprintf(version, sizeof version, "%s%.3s", OLD[i].name, v);
            snprintf(today, sizeof today, "%s%s", OLD[i].name, OLD[i].today);
            int same;
            if (OLD[i].kind == USER) {
                // GetISteamUser(user, pipe, version): the object there is already. Not
                // GetISteamUtils, for which 006 and 007 have another (observed).
                typedef void *(METHOD *GetUser)(void *, int, int, const char *);
                void *old = create_interface(version, NULL), *user = interface_of("SteamUser023");
                same = old && user && SLOT(old, OLD[i].slot, GetUser)(old, user_handle, pipe_handle, "SteamUser023") == user;
            } else {
                void *old = interface_of(version), *now = interface_of(today);
                same = old && now && same_answer(old, OLD[i].slot, now, OLD[i].today_slot, OLD[i].kind);
            }
            if (!same) {
                snprintf(wrong, sizeof wrong, "differs-in-%s-slot-%d", version, OLD[i].slot);
                return wrong;
            }
        }
    }
    return "answer-as-todays";
}

static const struct {
    const char *name;
    const char *good;
    const char *(*run)(void);
} CHECKS[] = {
    {"input.init", "yes", input_init},
    {"input.action-events", "accepted", action_events},
    {"net.p2p-session-state", "done", p2p_session_state},
    {"servers.lan", "refresh-complete", lan_servers},
    {"servers.lan-by-run-frame", "refresh-complete", lan_by_frames},
    {"utils.server-time", "near-local-time", server_time},
    {"utils.app-active", "under-an-hour", app_active},
    {"utils.battery", "percent-or-mains", battery},
    {"utils.avatar-pixels", "written", avatar_pixels},
    {"utils.filter-text", "unchanged", filter_text},
    {"utils.get-api-call-result", "same-as-export", api_call_result},
    {"friends.no-group", "invalid", friends_group},
    {"friends.equipped-items", "own-id", equipped_items},
    {"apps.beta-info", "name-and-time", beta_info},
    {"apps.file-details", "delivered", file_details},
    {"user.level", "same-in-017", user_level},
    {"user.encrypted-ticket", "delivered", encrypted_ticket},
    {"user.session-ticket", "callback", session_ticket},
    {"stats.set-float", "stored", set_float},
    {"apps.install-dir", "dos-path", install_dir},
    {"input.glyph", "dos-path", glyph},
    {"stats.players", "counted", player_count},
    {"stats.global", "delivered", global_stats},
    {"stats.leaderboard", "entries-read", leaderboard},
    {"input.action-data", "in-the-struct", action_data},
    {"utils.overlay", "same-in-every-version", overlay_state},
    {"user.available-voice", "not-recording", available_voice},
    {"utils.no-call", "failed", no_call},
    {"applist.answers", "consistent", app_list},
    {"music.read", "state-and-volume", music_state},
    {"parental.read", "consistent", parental},
    {"video.read", "same-in-both-versions", video},
    {"screenshots.hooked", "no", screenshots_hooked},
    {"timeline.recordings", "nothing-recorded", timeline},
    {"http.completed", "windows-layout", http_get},
    {"ugc.query", "same-in-every-version", ugc_query},
    {"ugc.older-result", "cut-to-its-size", ugc_old_result},
    {"ugc.subscribed", "same-in-every-version", ugc_subscribed},
    {"inventory.all-items", "same-in-both-versions|none-owned", inventory_items},
    {"inventory.definitions", "same-in-both-versions|none-loaded", inventory_definitions},
    {"inventory.prices", "same-in-both-versions|access-denied", inventory_prices},
    {"netutils.timestamp", "moves-forward", net_timestamp},
    {"netutils.addresses", "round-trip", net_addresses},
    {"netutils.identities", "round-trip", net_identities},
    {"netutils.config", "read-and-put-back", net_config},
    {"netutils.functions", "the-programs-own", net_functions},
    {"sockets.pair", "both-ways", sockets_pair},
    {"sockets.own-buffers", "freed-once", sockets_buffers},
    {"sockets.poll-group", "from-both-ends", sockets_poll_group},
    {"sockets.status", "in-the-structs", sockets_status},
    {"sockets.options", "functions-run", sockets_options},
    {"sockets.callback", "windows-layout", sockets_callback},
    {"gs.init", "yes", gs_init},
    {"gs.logged-on", "yes", gs_log_on},
    {"gs.steam-id-is-a-game-server", "yes", gs_steam_id},
    {"gs.public-ip", "known", gs_public_ip},
    {"gs.logoff", "done", gs_log_off},
    {"gs.client-after", "works", gs_client_after},
    {"gs.pipes", "objects-every-time", gs_pipes},
    {"html.browser", "ready|unavailable", html_browser},
    {"html.page", "loaded|unavailable", html_page},
    {"html.paint", "all-pixels|unavailable", html_paint},
    {"html.handlers", "asked-in-the-frame|unavailable", html_handlers},
    {"html.shutdown", "yes", html_end},
    {"parties.read", "counted", parties_read},
    {"remoteplay.sessions", "same-in-every-version", remote_sessions},
    {"versions.old", "answer-as-todays", old_versions},
    {"netutils.relay-status", "not-started", net_relay_status},
};
enum { CHECK_COUNT = sizeof CHECKS / sizeof *CHECKS };

// Whether `answer` is one of the answers in `good`, which `|` separates.
static int is_good(const char *answer, const char *good) {
    size_t n = strlen(answer);
    for (const char *g = good; g; g = strchr(g, '|') ? strchr(g, '|') + 1 : NULL) {
        if (!strncmp(g, answer, n) && (!g[n] || g[n] == '|')) {
            return n != 0;
        }
    }
    return 0;
}

// Whether argument `want` names check `name`: the name, or its start and `*`.
static int names_check(const char *want, const char *name) {
    size_t n = strlen(want);
    return n && want[n - 1] == '*' ? !strncmp(want, name, n - 1) : !strcmp(want, name);
}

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
// client, in the whole eax. The bridge gives the client its own function instead
// (D787), which answers as this one does for the callbacks the client asks about
// (D1057).
static int registered(int id) {
    int asked_about = id == 4503 || (id >= 4514 && id <= 4516) || id == 4521;
    html.handlers += asked_about && GetCurrentThreadId() == html.thread;
    html.strays += !asked_about;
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

int main(int argc, char **argv) {
    int chosen[CHECK_COUNT] = {0};
    for (int a = 1; a < argc; a++) {
        int found = 0;
        for (int i = 0; i < CHECK_COUNT; i++) {
            int named = names_check(argv[a], CHECKS[i].name);
            chosen[i] |= named;
            found |= named;
        }
        if (!found) {
            printf("no such check: %s\n", argv[a]);
            return 3;
        }
    }
    int all = argc < 2;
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
    SLOT(client, 30, void (*)(void *, int (*)(int)))(client, registered);
    utils = interface_of("SteamUtils010");
    if (!utils) {
        printf("connect: no SteamUtils010\n");
        return 2;
    }

    int bad = all ? objects() : 0;
    fflush(stdout);
    for (int i = 0; i < CHECK_COUNT; i++) {
        if (!all && !chosen[i]) {
            continue;
        }
        const char *answer = CHECKS[i].run();
        printf("%s: %s\n", CHECKS[i].name, answer);
        fflush(stdout);
        bad = bad ? bad : !is_good(answer, CHECKS[i].good);
    }

    gs_stop();
    html_stop();
    if (input) {
        SLOT(input, 1, uint8_t(*)(void *))(input);
    }
    SLOT(client, 4, void (*)(void *, int, int))(client, pipe_handle, user_handle);
    SLOT(client, 1, uint8_t(*)(void *, int))(client, pipe_handle);
    if (kept) { // sockets.pair's: a message needs no pipe (D1053).
        kept->release(kept);
    }
    SLOT(client, 22, uint8_t(*)(void *))(client);
    if (all) {
        printf("shutdown: done\n");
    }
    return bad;
}
