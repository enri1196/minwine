// level: crt
// link: bcrypt
//
// M11, D1342: BCryptRegisterConfigChangeNotify's event is set for another
// process's change to the CNG configuration whatever this process does at
// that moment. Another process that waits already writes
// - when nothing else happens ("other");
// - straight after a write of this process ("own-then-other");
// - straight after the registration, in a new process each time
//   ("register-then-other"),
// and a write of this process alone sets the event once ("own-once").
// Windows signals another process's change (native run r2 of
// m9_bcrypt_config_probe, windows-2025 build 26100, `notify-child-change
// e1=signaled`; D639) and signals once for one write (`notify-create-context
// e1=signaled ... e1-again=timeout`). Every change is undone.
#include <windows.h>
#include <bcrypt.h>
#include <stdio.h>
#include <string.h>

#define ROUNDS 6
#define OWN L"MinwineRace1342Own"
#define OTHER L"MinwineRace1342Other"

static HANDLE go, done, ready;
static int failed;

static void result(const char *name, int seen) {
    printf("%s: %d of %d\n", name, seen, ROUNDS);
    failed |= seen != ROUNDS;
}

static void events(void) {
    go = CreateEventW(0, FALSE, FALSE, L"MinwineRace1342Go");
    done = CreateEventW(0, FALSE, FALSE, L"MinwineRace1342Done");
    ready = CreateEventW(0, FALSE, FALSE, L"MinwineRace1342Ready");
}

// Create the context, or delete it if it is there: one change either way.
static void change(const wchar_t *name) {
    if (BCryptDeleteContext(CRYPT_LOCAL, name) != 0)
        BCryptCreateContext(CRYPT_LOCAL, name, 0);
}

static HANDLE start(const char *role) {
    char exe[MAX_PATH], cmd[MAX_PATH + 40];
    GetModuleFileNameA(0, exe, MAX_PATH);
    snprintf(cmd, sizeof cmd, "\"%s\" %s", exe, role);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi))
        return 0;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

// The other process: a change each time it is told to, until it is killed.
static int writer(void) {
    SetEvent(ready);
    while (WaitForSingleObject(go, 30000) == WAIT_OBJECT_0) {
        change(OTHER);
        SetEvent(done);
    }
    return 0;
}

// A new process that registers, says so, and waits for the other's change.
static int listener(void) {
    HANDLE e = 0;
    if (BCryptRegisterConfigChangeNotify(&e) != 0)
        return 2;
    SetEvent(ready);
    return WaitForSingleObject(e, 3000) == WAIT_OBJECT_0;
}

static int other_changes(void) {
    SetEvent(go);
    return WaitForSingleObject(done, 10000) == WAIT_OBJECT_0;
}

// The event is quiet again: no wait succeeds for 300 ms.
static int settle(HANDLE e) {
    int n = 0;
    while (WaitForSingleObject(e, 300) == WAIT_OBJECT_0)
        n++;
    return n;
}

int main(int argc, char **argv) {
    events();
    if (argc > 1)
        return strcmp(argv[1], "writer") == 0 ? writer() : listener();

    HANDLE child = start("writer"), e = 0;
    printf("writer ready: %s\n", WaitForSingleObject(ready, 20000) == WAIT_OBJECT_0 ? "yes" : "no");
    printf("register: 0x%lx\n", (unsigned long)BCryptRegisterConfigChangeNotify(&e));
    settle(e);

    int seen = 0, extra = 0;
    for (int i = 0; i < ROUNDS; i++) {
        seen += other_changes() && WaitForSingleObject(e, 3000) == WAIT_OBJECT_0;
        settle(e);
    }
    result("other", seen);

    seen = 0;
    for (int i = 0; i < ROUNDS; i++) {
        change(OWN);
        seen += WaitForSingleObject(e, 0) == WAIT_OBJECT_0;
        extra += settle(e);
    }
    result("own-once", seen);
    printf("own-again: %d\n", extra);
    failed |= extra != 0;

    seen = 0;
    for (int i = 0; i < ROUNDS; i++) {
        change(OWN);
        WaitForSingleObject(e, 0);
        seen += other_changes() && WaitForSingleObject(e, 3000) == WAIT_OBJECT_0;
        settle(e);
    }
    result("own-then-other", seen);

    seen = 0;
    for (int i = 0; i < ROUNDS; i++) {
        HANDLE l = start("listener");
        DWORD code = 0;
        if (WaitForSingleObject(ready, 20000) == WAIT_OBJECT_0)
            other_changes();
        WaitForSingleObject(l, 20000);
        GetExitCodeProcess(l, &code);
        CloseHandle(l);
        seen += code == 1;
    }
    result("register-then-other", seen);

    TerminateProcess(child, 0);
    BCryptUnregisterConfigChangeNotify(e);
    BCryptDeleteContext(CRYPT_LOCAL, OWN);
    BCryptDeleteContext(CRYPT_LOCAL, OTHER);
    printf("m11 bcrypt notify race: %s\n", failed ? "fail" : "pass");
    return failed;
}
