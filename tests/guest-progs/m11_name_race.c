// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1257: two processes that create one named object at the same moment.
// One makes it and the other is given the same object with
// ERROR_ALREADY_EXISTS; neither create fails (Learn, CreateEventW,
// CreateMutexW, CreateSemaphoreW and CreateFileMappingW). The program and a
// child of itself meet before each create. Self-checking (D49, oracle = no).
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

enum { ROUNDS = 400, EVENT = 0, MUTEX, SEMAPHORE, MAPPING, KINDS };

// Shared through an inherited, unnamed mapping.
typedef struct {
    volatile LONG at[2];    // the meetings each has come to
    DWORD parent;           // makes the names this run's own
    volatile LONG error[2]; // the create's last error, or -1 for no handle
    volatile LONG same[2];  // whether each found the other's change
} shared;

static shared *all;
static int me;

// Wait for the other process to come to the same meeting.
static void meet(void) {
    LONG mine = InterlockedIncrement(&all->at[me]);
    ULONGLONG end = GetTickCount64() + 60000;
    for (int i = 0; all->at[!me] < mine; i++) {
        if (i < 2000) {
            YieldProcessor();
            continue;
        }
        SwitchToThread();
        if (GetTickCount64() > end) {
            printf("the other process did not come: FAIL\n");
            ExitProcess(3);
        }
    }
}

static HANDLE create(int kind, const WCHAR *name) {
    switch (kind) {
    case EVENT:
        return CreateEventW(NULL, TRUE, FALSE, name);
    case MUTEX:
        return CreateMutexW(NULL, FALSE, name);
    case SEMAPHORE:
        return CreateSemaphoreW(NULL, 0, 2, name);
    default:
        return CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, name);
    }
}

// Whether both handles are one object. Each branch meets twice.
static BOOL same(int kind, HANDLE h) {
    BOOL ok;
    volatile LONG *view;
    switch (kind) {
    case EVENT:
        if (me == 0) SetEvent(h);
        meet();
        ok = WaitForSingleObject(h, 0) == WAIT_OBJECT_0;
        meet();
        return ok;
    case MUTEX:
        ok = me == 1 || WaitForSingleObject(h, 0) == WAIT_OBJECT_0;
        meet();
        if (me == 1) ok = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        meet();
        if (me == 0) ReleaseMutex(h);
        return ok;
    case SEMAPHORE:
        // Its two counts, one from each.
        ok = ReleaseSemaphore(h, 1, NULL);
        meet();
        ok = ok && !ReleaseSemaphore(h, 1, NULL) && GetLastError() == ERROR_TOO_MANY_POSTS;
        meet();
        return ok;
    default:
        view = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0);
        if (view) view[me] = 7 + me;
        meet();
        ok = view && view[!me] == 7 + !me;
        meet();
        if (view) UnmapViewOfFile((void *)view);
        return ok;
    }
}

static int race(int kind, const char *what) {
    int failed = 0, not_one = 0, not_same = 0;
    for (int i = 0; i < ROUNDS; i++) {
        WCHAR name[64];
        wsprintfW(name, L"Local\\m11-name-race-%u-%d-%d", all->parent, kind, i);
        meet();
        SetLastError(0);
        HANDLE h = create(kind, name);
        all->error[me] = h ? (LONG)GetLastError() : -1;
        meet();
        LONG a = all->error[0], b = all->error[1];
        BOOL both = a != -1 && b != -1;
        failed += !both;
        not_one += both && !((a == 0 && b == ERROR_ALREADY_EXISTS) || (b == 0 && a == ERROR_ALREADY_EXISTS));
        if (both) {
            all->same[me] = same(kind, h);
            meet();
            not_same += !all->same[0] || !all->same[1];
        }
        meet();
        if (h) CloseHandle(h);
        // The next name is made with this one gone.
        meet();
    }
    if (me == 0) {
        printf("%s, every create gives a handle: %s\n", what, failed ? "FAIL" : "ok");
        printf("%s, one makes it and the other finds it: %s\n", what, not_one ? "FAIL" : "ok");
        printf("%s, both have one object: %s\n", what, not_same ? "FAIL" : "ok");
    }
    return failed + not_one + not_same;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    PROCESS_INFORMATION pi = {0};
    if (argc > 1) {
        me = 1;
        HANDLE m = (HANDLE)(ULONG_PTR)strtoull(argv[1], NULL, 16);
        all = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0);
        if (!all) return 2;
    } else {
        SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
        HANDLE m = CreateFileMappingW(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, sizeof *all, NULL);
        all = m ? MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0) : NULL;
        if (!all) return 2;
        all->parent = GetCurrentProcessId();
        WCHAR self[MAX_PATH], line[MAX_PATH + 32];
        GetModuleFileNameW(NULL, self, MAX_PATH);
        swprintf(line, MAX_PATH + 32, L"\"%ls\" %llx", self, (unsigned long long)(ULONG_PTR)m);
        STARTUPINFOW si = {sizeof si};
        if (!CreateProcessW(self, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            printf("child: FAIL %lu\n", GetLastError());
            return 2;
        }
    }
    int fails = race(EVENT, "event");
    fails += race(MUTEX, "mutex");
    fails += race(SEMAPHORE, "semaphore");
    fails += race(MAPPING, "mapping");
    if (me == 0) {
        DWORD code = 99;
        WaitForSingleObject(pi.hProcess, 60000);
        GetExitCodeProcess(pi.hProcess, &code);
        printf("the child agrees: %s\n", code == (DWORD)(fails != 0) ? "ok" : "FAIL");
        fails += code != 0;
        printf("fails: %d\n", fails != 0);
    }
    return fails != 0;
}
