// level: crt
// link: advapi32
//
// M11, D1300 and D1301, self-checking (D49, oracle = no): that a name is given
// once however many processes ask for it at the same moment, and that a
// namespace or directory made again is another one. Four copies of this
// program meet at a barrier before each name; of the four that create it, one
// gets it and three the status of a name that is taken (Learn:
// CreatePrivateNamespace, CreateMailslotW, ZwCreateDirectoryObject). That what
// is made again is empty, and that the handles of the one before still work,
// is inferred, for a native run.
#include "m11_b_p05.h"

#define PROCESSES 4
#define NAMES 40
#define CLOSED 1000

typedef struct {
    LONG arrived[6][NAMES], made[6][NAMES], taken[6][NAMES], done[6][NAMES], step;
    LONG start[6];
} Shared;

static Shared *all;

static void await(volatile LONG *at, LONG n) {
    ULONGLONG start = GetTickCount64();
    while (InterlockedCompareExchange(at, 0, 0) < n) {
        if (GetTickCount64() - start > 40000) {
            printf("the others did not come: FAIL\n");
            fflush(stdout);
            ExitProcess(3);
        }
        SwitchToThread();
    }
}

typedef struct {
    OBJECT_ATTRIBUTES oa;
    UNICODE_STRING us;
} Named;

static OBJECT_ATTRIBUTES *at(Named *n, HANDLE root, const wchar_t *name) {
    n->us.Buffer = (wchar_t *)name;
    n->us.Length = n->us.MaximumLength = (USHORT)(2 * wcslen(name));
    InitializeObjectAttributes(&n->oa, &n->us, 0, root, NULL);
    return &n->oa;
}

static ST make_directory(HANDLE *h, const wchar_t *name) {
    Named n;
    return NT(ST, NtCreateDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)(h, 0xF000F, at(&n, NULL, name));
}

static ST make_link(HANDLE *h, const wchar_t *name, const wchar_t *target) {
    Named n, t;
    at(&t, NULL, target);
    return NT(ST, NtCreateSymbolicLinkObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *,
              UNICODE_STRING *)(h, 0xF0001, at(&n, NULL, name), &t.us);
}

static ST make_event(HANDLE *h, HANDLE root, const wchar_t *name) {
    Named n;
    return NT(ST, NtCreateEvent, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, int,
              BOOLEAN)(h, EVENT_ALL_ACCESS, at(&n, root, name), 0, FALSE);
}

static ST open_event(HANDLE *h, HANDLE root, const wchar_t *name) {
    Named n;
    return NT(ST, NtOpenEvent, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)(h, EVENT_ALL_ACCESS, at(&n, root, name));
}

static ST make_mailslot(HANDLE *h, const wchar_t *name) {
    Named n;
    IO_STATUS_BLOCK io;
    return NT(ST, NtCreateMailslotFile, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, ULONG, ULONG,
              ULONG, LARGE_INTEGER *)(h, GENERIC_READ | SYNCHRONIZE, at(&n, NULL, name), &io, 0x20, 0, 0, NULL);
}

static HANDLE boundary(const wchar_t *name) {
    HANDLE b = CreateBoundaryDescriptorW(name, 0);
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD size = sizeof sid;
    CreateWellKnownSid(WinWorldSid, NULL, sid, &size);
    AddSIDToBoundaryDescriptor(&b, sid);
    return b;
}

static const char *const KINDS[6] = {"directory", "symbolic link", "event", "private namespace", "mailslot", "section"};

/// Create the `i`th name of `kind`: 1 made, 0 taken, -1 anything else.
static int create(int kind, int i, HANDLE *h) {
    wchar_t name[80];
    ST s;
    *h = NULL;
    switch (kind) {
    case 0:
        swprintf(name, 80, L"%ls\\p05race dir %d", local_name(L""), i);
        s = make_directory(h, name);
        break;
    case 1:
        swprintf(name, 80, L"%ls\\p05race link %d", local_name(L""), i);
        s = make_link(h, name, local_name(L""));
        break;
    case 2:
        swprintf(name, 80, L"%ls\\p05race event %d", local_name(L""), i);
        if (i % 2) {
            // Win32's open the one that is there, and so always give a handle.
            const wchar_t *leaf = wcsrchr(name, L'\\') + 1;
            *h = i % 4 == 1 ? CreateEventW(NULL, FALSE, FALSE, leaf) : CreateSemaphoreW(NULL, 0, 1, leaf);
            return !*h ? -1 : GetLastError() != ERROR_ALREADY_EXISTS;
        }
        s = make_event(h, NULL, name);
        break;
    case 3: {
        swprintf(name, 80, L"p05race namespace %d", i);
        HANDLE b = boundary(name);
        swprintf(name, 80, L"p05race%d", i);
        *h = CreatePrivateNamespaceW(NULL, b, name);
        DWORD e = GetLastError();
        DeleteBoundaryDescriptor(b);
        return *h ? 1 : e == ERROR_ALREADY_EXISTS ? 0 : -1;
    }
    case 4:
        swprintf(name, 80, L"\\??\\MAILSLOT\\p05race\\%d", i);
        s = make_mailslot(h, name);
        break;
    default:
        swprintf(name, 80, L"p05race section %d", i);
        *h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, name);
        return !*h ? -1 : GetLastError() != ERROR_ALREADY_EXISTS;
    }
    return s == OK ? 1 : s == E_COLLISION ? 0 : -1;
}

static void race(void) {
    for (int kind = 0; kind < 6; kind++)
        for (int i = 0; i < NAMES; i++) {
            HANDLE h;
            InterlockedIncrement(&all->arrived[kind][i]);
            await(&all->arrived[kind][i], PROCESSES);
            int r = create(kind, i, &h);
            if (r >= 0) InterlockedIncrement(r ? &all->made[kind][i] : &all->taken[kind][i]);
            // What was made lasts until everyone has asked.
            InterlockedIncrement(&all->done[kind][i]);
            await(&all->done[kind][i], PROCESSES);
            if (h && kind == 3)
                ClosePrivateNamespace(h, 1 /* PRIVATE_NAMESPACE_FLAG_DESTROY */);
            else if (h)
                CloseHandle(h);
        }
}

/// A directory or a link, made or opened (`OBJ_OPENIF`); NULL for a failure, whose
/// status is the last error.
static HANDLE either(BOOL link, const wchar_t *leaf) {
    wchar_t name[80];
    Named n, t;
    HANDLE h = NULL;
    swprintf(name, 80, L"%ls\\%ls", local_name(L""), leaf);
    at(&t, NULL, local_name(L"")), at(&n, NULL, name)->Attributes = 0x80;
    ST s = link ? NT(ST, NtCreateSymbolicLinkObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *,
                     UNICODE_STRING *)(&h, 0xF0001, &n.oa, &t.us)
                : NT(ST, NtCreateDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)(&h, 0xF000F, &n.oa);
    if (s != OK && s != (ST)0x40000000) h = NULL, SetLastError(s);
    return h;
}

/// Create one name and close it, over and over, while the others do the same:
/// whoever made it may be gone when the next one comes to open it, which then makes it.
static void create_and_close(void) {
    static const char *const kinds[6] = {"event", "mutex", "semaphore", "section", "directory", "symbolic link"};
    for (int kind = 0; kind < 6; kind++) {
        int none = 0;
        DWORD e = 0;
        wchar_t name[40];
        swprintf(name, 40, L"p05race closed %d", kind);
        InterlockedIncrement(&all->start[kind]);
        await(&all->start[kind], PROCESSES);
        for (int i = 0; i < CLOSED; i++) {
            HANDLE h = kind == 0   ? CreateEventW(NULL, FALSE, FALSE, name)
                       : kind == 1 ? CreateMutexW(NULL, FALSE, name)
                       : kind == 2 ? CreateSemaphoreW(NULL, 0, 1, name)
                       : kind > 3  ? either(kind == 5, name)
                                   : CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, name);
            if (h)
                CloseHandle(h);
            else
                none++, e = GetLastError();
        }
        if (none) printf("%s: %d of %d without a handle, error %#lx\n", kinds[kind], none, CLOSED, e);
        fails += none != 0;
    }
    fflush(stdout);
}

/// The second process of `again`: it keeps what the first destroys.
static int keeper(void) {
    HANDLE b = boundary(L"p05race again"), e, o;
    HANDLE n = OpenPrivateNamespaceW(b, L"kept");
    e = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"kept\\e");
    check("keeper: opened", n && e);
    WANT(open_event(&o, NULL, local_name(L"\\p05race to\\e")), OK);
    check("keeper: through the link of the other", SetEvent(o));
    CloseHandle(o);
    // A name of 255 characters, which the directory takes no room from.
    wchar_t name[300] = L"kept\\";
    for (int i = 0; i < 255; i++) name[5 + i] = L'n';
    HANDLE wide = OpenEventW(EVENT_ALL_ACCESS, FALSE, name);
    check("keeper: a long name", wide != NULL);
    CloseHandle(wide);
    InterlockedExchange(&all->step, 1);
    await(&all->step, 2);
    // Destroyed and made again: the old handle is the old one's.
    HANDLE old = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"kept\\e");
    check("keeper: the old one's event", old && NT(ST, NtCompareObjects, HANDLE, HANDLE)(old, e) == OK);
    CloseHandle(old);
    HANDLE again = OpenPrivateNamespaceW(b, L"fresh");
    check("keeper: the new one", again != NULL);
    check("keeper: is not the old one", NT(ST, NtCompareObjects, HANDLE, HANDLE)(again, n) == (ST)0xC00001AC);
    check("keeper: is empty", !OpenEventW(EVENT_ALL_ACCESS, FALSE, L"fresh\\e") && GetLastError() == ERROR_FILE_NOT_FOUND);
    HANDLE f = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"fresh\\f");
    check("keeper: has what was made since", f && WaitForSingleObject(f, 0) == WAIT_OBJECT_0);
    SetEvent(e);
    InterlockedExchange(&all->step, 3);
    await(&all->step, 4);
    printf("keeper failures: %d\n", fails);
    fflush(stdout);
    return fails != 0;
}

static HANDLE start(const char *me, const char *what) {
    char line[320];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    sprintf(line, "\"%s\" %s", me, what);
    fflush(stdout);
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        check("start a process", 0);
        fflush(stdout);
        ExitProcess(4);
    }
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

static DWORD end(HANDLE p) {
    DWORD code = 99;
    WaitForSingleObject(p, 50000);
    GetExitCodeProcess(p, &code);
    CloseHandle(p);
    return code;
}

static void again(const char *me) {
    HANDLE b = boundary(L"p05race again");
    HANDLE n = CreatePrivateNamespaceW(NULL, b, L"kept"), d, e, x, l, o;
    HANDLE in = CreateEventW(NULL, FALSE, FALSE, L"kept\\e");
    check("a namespace with an event", n && in);
    WANT(make_directory(&d, local_name(L"\\p05race kept")), OK);
    WANT(make_event(&e, d, L"e"), OK);
    WANT(make_link(&l, local_name(L"\\p05race to"), local_name(L"\\p05race kept")), OK);
    wchar_t name[300] = L"kept\\";
    for (int i = 0; i < 255; i++) name[5 + i] = L'n';
    HANDLE wide = CreateEventW(NULL, FALSE, FALSE, name);
    check("a long name", wide != NULL);
    HANDLE k = start(me, "keeper");
    await(&all->step, 1);
    check("the link led there", WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    CloseHandle(l), CloseHandle(wide);
    WANT(open_event(&o, NULL, local_name(L"\\p05race to\\e")), E_PATH_NOT_FOUND);

    // The keeper still has the namespace, but nobody finds it any more.
    check("destroy", ClosePrivateNamespace(n, 1));
    check("not found", !OpenPrivateNamespaceW(b, L"kept"));
    n = CreatePrivateNamespaceW(NULL, b, L"kept");
    check("made again", n != NULL);
    check("empty", !OpenEventW(EVENT_ALL_ACCESS, FALSE, L"kept\\e") && GetLastError() == ERROR_FILE_NOT_FOUND);
    HANDLE f = CreateEventW(NULL, TRUE, TRUE, L"kept\\f");
    check("an event in it", f && GetLastError() == ERROR_SUCCESS);
    InterlockedExchange(&all->step, 2);
    await(&all->step, 3);
    check("the old event is the keeper's", WaitForSingleObject(in, 0) == WAIT_OBJECT_0);
    InterlockedExchange(&all->step, 4);
    check("the keeper", end(k) == 0);

    // The same for a directory, whose event lives on by its handle.
    CloseHandle(d);
    WANT(open_event(&o, NULL, local_name(L"\\p05race kept\\e")), E_PATH_NOT_FOUND);
    WANT(make_directory(&d, local_name(L"\\p05race kept")), OK);
    WANT(open_event(&o, d, L"e"), E_NAME_NOT_FOUND);
    WANT(make_event(&x, d, L"e"), OK);
    WANT(NT(ST, NtCompareObjects, HANDLE, HANDLE)(x, e), (ST)0xC00001AC);
    CloseHandle(x), CloseHandle(e), CloseHandle(d), CloseHandle(f), CloseHandle(in);
    ClosePrivateNamespace(n, 1);
    DeleteBoundaryDescriptor(b);
}

int main(int argc, char **argv) {
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, sizeof(Shared), L"p05race shared");
    all = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    if (!all) return 5;
    if (argc > 1 && !strcmp(argv[1], "keeper")) return keeper();
    if (argc > 1) {
        race();
        create_and_close();
        return fails != 0;
    }
    char me[260];
    GetModuleFileNameA(NULL, me, sizeof me);
    HANDLE p[PROCESSES];
    for (int i = 0; i < PROCESSES; i++) p[i] = start(me, "racer");
    for (int i = 0; i < PROCESSES; i++) check("a racer", end(p[i]) == 0);
    for (int kind = 0; kind < 6; kind++) {
        int bad = 0;
        for (int i = 0; i < NAMES; i++) bad += all->made[kind][i] != 1 || all->taken[kind][i] != PROCESSES - 1;
        if (bad) printf("%d of %d, the first made %ld and taken %ld times: ", bad, NAMES, all->made[kind][0], all->taken[kind][0]);
        check(KINDS[kind], !bad);
    }
    again(me);
    printf("failures: %d\n", fails);
    return fails != 0;
}
