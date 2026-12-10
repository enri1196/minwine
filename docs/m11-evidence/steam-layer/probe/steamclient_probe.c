// Host-side, read-only probe of the Linux steamclient.so (D787 draft, round 1).
//
// Loads steamclient.so, connects to the running Steam client as app 480
// (Spacewar) and prints relations only, never values: no Steam ID, no
// account name, no host paths. Calls nothing that writes to the account.
//
// Vtable slots are the ones Deadlock's steam_api64.dll flat exports use
// (target/steam-layer/evidence/README.md): ISteamClient023 CreateSteamPipe 0,
// BReleaseSteamPipe 1, ConnectToGlobalUser 2, ReleaseUser 4, GetISteamUser 5,
// GetISteamUtils 9, BShutdownIfAllPipesClosed 22; ISteamUser023
// GetHSteamUser 0, BLoggedOn 1, GetSteamID 2; ISteamUtils010 GetAppID 9.
//
// Build: cc -O1 -o steamclient_probe steamclient_probe.c -ldl
// Run:   SteamAppId=480 timeout 20 ./steamclient_probe <path to steamclient.so>
#define _GNU_SOURCE
#include <dirent.h>
#include <signal.h>
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

typedef void *(*CreateInterfaceFn)(const char *, int *);
typedef int (*BGetCallbackFn)(int, void *, void *);
typedef void (*FreeLastCallbackFn)(int);

typedef void **vtbl;
#define SLOT(obj, n) ((*(vtbl *)(obj))[n])

typedef int (*CreateSteamPipeFn)(void *);
typedef int (*BReleaseSteamPipeFn)(void *, int);
typedef int (*ConnectToGlobalUserFn)(void *, int);
typedef void (*ReleaseUserFn)(void *, int, int);
typedef void *(*GetISteamUserFn)(void *, int, int, const char *);
typedef void *(*GetISteamUtilsFn)(void *, int, const char *);
typedef int (*BShutdownIfAllPipesClosedFn)(void *);
typedef int (*BLoggedOnFn)(void *);
typedef uint64_t (*GetSteamIDFn)(void *);  // SysV: CSteamID comes back in RAX
typedef uint32_t (*GetAppIDFn)(void *);

// The probe's own descriptors, by kind; unix sockets by name kind.
static void describe_fds(const char *when) {
    int sockets = 0, unix_abstract = 0, unix_path = 0, unix_unnamed = 0, other_socket = 0;
    int pipes = 0, shm = 0, eventfd = 0, other = 0;
    DIR *d = opendir("/proc/self/fd");
    if (!d) return;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (e->d_name[0] == '.') continue;
        char p[300], t[512];
        snprintf(p, sizeof p, "/proc/self/fd/%s", e->d_name);
        ssize_t n = readlink(p, t, sizeof t - 1);
        if (n <= 0) continue;
        t[n] = 0;
        unsigned long ino;
        if (sscanf(t, "socket:[%lu]", &ino) == 1) {
            sockets++;
            FILE *f = fopen("/proc/net/unix", "r");
            int found = 0;
            if (f) {
                char line[1024];
                while (fgets(line, sizeof line, f)) {
                    unsigned long li;
                    char path[512] = "";
                    if (sscanf(line, "%*s %*s %*s %*s %*s %*s %lu %511s", &li, path) >= 1 && li == ino) {
                        found = 1;
                        if (path[0] == '@') unix_abstract++;
                        else if (path[0]) unix_path++;
                        else unix_unnamed++;
                        break;
                    }
                }
                fclose(f);
            }
            if (!found) {
                // Not a unix socket: name its family from the other tables.
                static const char *tables[] = {"/proc/net/tcp", "/proc/net/tcp6", "/proc/net/udp", "/proc/net/udp6", "/proc/net/netlink"};
                const char *kind = "unknown";
                for (unsigned i = 0; i < sizeof tables / sizeof *tables && !strcmp(kind, "unknown"); i++) {
                    FILE *g = fopen(tables[i], "r");
                    if (!g) continue;
                    char line[1024], want[32];
                    snprintf(want, sizeof want, " %lu ", ino);
                    while (fgets(line, sizeof line, g))
                        if (strstr(line, want)) {
                            kind = tables[i] + 10;
                            // local, remote (hex addr:port) and state, for loopback checks.
                            char loc[64] = "", rem[64] = "", st[8] = "";
                            sscanf(line, "%*s %63s %63s %7s", loc, rem, st);
                            printf("socket-tcp: local %s remote %s state %s\n", loc, rem, st);
                            break;
                        }
                    fclose(g);
                }
                printf("socket-kind: %s\n", kind);
                other_socket++;
            }
        } else if (!strncmp(t, "pipe:", 5)) pipes++;
        else if (!strncmp(t, "/dev/shm/", 9)) shm++;
        else if (strstr(t, "eventfd")) eventfd++;
        else other++;
    }
    closedir(d);
    printf("fds-%s: sockets %d (unix-abstract %d, unix-path %d, unix-unnamed %d, not-unix %d), pipes %d, dev-shm %d, eventfd %d, other %d\n",
           when, sockets, unix_abstract, unix_path, unix_unnamed, other_socket, pipes, shm, eventfd, other);
}

// Did steamclient.so change the process's fault handlers? minwine's runtime
// owns SIGSEGV, SIGBUS, SIGILL, SIGFPE and SIGTRAP.
static void *handlers[5];
static const int fault_signals[5] = {SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP};
static void snapshot_handlers(int compare, const char *when) {
    for (int i = 0; i < 5; i++) {
        struct sigaction sa;
        sigaction(fault_signals[i], NULL, &sa);
        void *h = (sa.sa_flags & SA_SIGINFO) ? (void *)sa.sa_sigaction : (void *)sa.sa_handler;
        if (compare) printf("signal-%d-handler-changed-%s: %s\n", fault_signals[i], when, h != handlers[i] ? "yes" : "no");
        else handlers[i] = h;
    }
}
static void crashhandler_loaded(const char *when) {
    FILE *f = fopen("/proc/self/maps", "r");
    char line[1024];
    int found = 0;
    while (f && fgets(line, sizeof line, f)) if (strstr(line, "crashhandler.so")) found = 1;
    if (f) fclose(f);
    printf("crashhandler-mapped-%s: %s\n", when, found ? "yes" : "no");
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s <steamclient.so>\n", argv[0]);
        return 2;
    }
    const char *appid_env = getenv("SteamAppId");
    printf("appid-source: %s\n", appid_env ? "environment" : (access("steam_appid.txt", R_OK) == 0 ? "steam_appid.txt" : "none"));
    describe_fds("before");

    snapshot_handlers(0, "");
    void *h = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    printf("dlopen: %s\n", h ? "ok" : "failed");
    if (!h) return 1;
    CreateInterfaceFn create = (CreateInterfaceFn)dlsym(h, "CreateInterface");
    BGetCallbackFn bget = (BGetCallbackFn)dlsym(h, "Steam_BGetCallback");
    FreeLastCallbackFn freelast = (FreeLastCallbackFn)dlsym(h, "Steam_FreeLastCallback");
    printf("exports: CreateInterface %s, Steam_BGetCallback %s, Steam_FreeLastCallback %s, Steam_GetAPICallResult %s, Steam_ReleaseThreadLocalMemory %s\n",
           create ? "yes" : "no", bget ? "yes" : "no", freelast ? "yes" : "no",
           dlsym(h, "Steam_GetAPICallResult") ? "yes" : "no", dlsym(h, "Steam_ReleaseThreadLocalMemory") ? "yes" : "no");
    if (!create) return 1;

    void *c17 = create("SteamClient017", NULL);
    void *client = create("SteamClient023", NULL);
    printf("CreateInterface: SteamClient017 %s, SteamClient023 %s\n", c17 ? "non-null" : "null", client ? "non-null" : "null");
    if (!client) return 1;

    // PROBE_LATE_APPID: set SteamAppId only now, after dlopen and
    // CreateInterface, to see when steamclient.so reads it.
    const char *late = getenv("PROBE_LATE_APPID");
    if (late) {
        setenv("SteamAppId", late, 1);
        printf("appid-source: environment, set after CreateInterface\n");
    }
    int pipe = ((CreateSteamPipeFn)SLOT(client, 0))(client);
    printf("CreateSteamPipe: %s\n", pipe ? "non-zero" : "zero");
    if (!pipe) return 1;
    int user = ((ConnectToGlobalUserFn)SLOT(client, 2))(client, pipe);
    printf("ConnectToGlobalUser: %s\n", user ? "non-zero" : "zero");

    int ok = 0;
    if (user) {
        void *su = ((GetISteamUserFn)SLOT(client, 5))(client, user, pipe, "SteamUser023");
        void *ut = ((GetISteamUtilsFn)SLOT(client, 9))(client, pipe, "SteamUtils010");
        printf("GetISteamUser(SteamUser023): %s\nGetISteamUtils(SteamUtils010): %s\n", su ? "non-null" : "null", ut ? "non-null" : "null");
        if (su && ut) {
            int logged = ((BLoggedOnFn)SLOT(su, 1))(su);
            uint64_t id = ((GetSteamIDFn)SLOT(su, 2))(su);
            // CSteamID: account id bits 0-31, instance 32-51, type 52-55, universe 56-63.
            int universe = (int)(id >> 56), type = (int)((id >> 52) & 0xF);
            int valid = id != 0 && universe == 1 && type == 1 && (uint32_t)id != 0;
            uint32_t app = ((GetAppIDFn)SLOT(ut, 9))(ut);
            printf("BLoggedOn: %s\nsteam-id-valid: %s\napp-id-is-480: %s\n", logged ? "yes" : "no", valid ? "yes" : "no", app == 480 ? "yes" : "no");
            ok = valid && app == 480;
        }
        describe_fds("connected");
        snapshot_handlers(1, "connected");
        crashhandler_loaded("connected");

        // Poll the pipe's callbacks for two seconds: callback ids and sizes
        // only (CallbackMsg_t, Linux packing: user 0, id 4, param 8, size 16).
        if (bget && freelast) {
            unsigned char msg[32];
            uint64_t dummy = 0;
            int seen = 0;
            struct timespec start, now, nap = {0, 20 * 1000 * 1000};
            clock_gettime(CLOCK_MONOTONIC, &start);
            do {
                while (bget(pipe, msg, &dummy)) {
                    int id, size;
                    memcpy(&id, msg + 4, 4);
                    memcpy(&size, msg + 16, 4);
                    if (seen < 16) printf("callback: id %d size %d\n", id, size);
                    seen++;
                    freelast(pipe);
                }
                nanosleep(&nap, NULL);
                clock_gettime(CLOCK_MONOTONIC, &now);
            } while (now.tv_sec - start.tv_sec < 2);
            printf("callbacks-seen: %d\n", seen);
        }
        ((ReleaseUserFn)SLOT(client, 4))(client, pipe, user);
    }
    int released = ((BReleaseSteamPipeFn)SLOT(client, 1))(client, pipe);
    int shut = ((BShutdownIfAllPipesClosedFn)SLOT(client, 22))(client);
    printf("BReleaseSteamPipe: %s\nBShutdownIfAllPipesClosed: %s\n", released ? "true" : "false", shut ? "true" : "false");
    printf("result: %s\n", ok ? "pass" : "fail");
    fflush(stdout);
    // steamclient.so keeps threads; leave without running its destructors.
    _exit(ok ? 0 : 1);
}
