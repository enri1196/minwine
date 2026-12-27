// level: crt
// link: advapi32
//
// M11, D1301, self-checking (D49, oracle = no): a child inherits handles to an
// object directory, a private namespace, a symbolic link, a filtered token,
// two handles of one open of NUL, and both ends of a mailslot, at their values
// and to the same objects (Learn, "Inheritance" and "Handle Inheritance": the
// child's handle refers to the same object). With arguments the program is that
// child.
#include "m11_b_p05.h"

enum { DIRECTORY, SPACE, LINK, TOKEN, NUL1, NUL2, NUL3, SLOT, CLIENT, EVENT, HANDLES };
static HANDLE h[HANDLES];

typedef struct {
    OBJECT_ATTRIBUTES oa;
    UNICODE_STRING us;
} Named;

static OBJECT_ATTRIBUTES *at(Named *n, HANDLE root, const wchar_t *name) {
    n->us.Buffer = (wchar_t *)name;
    n->us.Length = n->us.MaximumLength = (USHORT)(2 * wcslen(name));
    InitializeObjectAttributes(&n->oa, &n->us, 2 /* OBJ_INHERIT */, root, NULL);
    return &n->oa;
}

static ST make_event(HANDLE *e, HANDLE root, const wchar_t *name) {
    Named n;
    return NT(ST, NtCreateEvent, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, int,
              BOOLEAN)(e, EVENT_ALL_ACCESS, at(&n, root, name), 0, FALSE);
}

static ST open_event(HANDLE *e, HANDLE root, const wchar_t *name) {
    Named n;
    return NT(ST, NtOpenEvent, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)(e, EVENT_ALL_ACCESS, at(&n, root, name));
}

static ST same(HANDLE a, HANDLE b) { return NT(ST, NtCompareObjects, HANDLE, HANDLE)(a, b); }

static HANDLE boundary(void) {
    HANDLE b = CreateBoundaryDescriptorW(L"p05 inherit", 0);
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD size = sizeof sid;
    CreateWellKnownSid(WinWorldSid, NULL, sid, &size);
    AddSIDToBoundaryDescriptor(&b, sid);
    return b;
}

/// How many privileges the token has, and whether it was filtered.
static ULONG token_says(HANDLE t) {
    BYTE b[1024];
    DWORD n, filtered = 0;
    if (!GetTokenInformation(t, TokenHasRestrictions, &filtered, sizeof filtered, &n)) return 0xFFFE;
    if (!GetTokenInformation(t, TokenPrivileges, b, sizeof b, &n)) return 0xFFFF;
    return ((TOKEN_PRIVILEGES *)b)->PrivilegeCount * 2 + !!filtered;
}

static int child(char **argv) {
    for (int i = 0; i < HANDLES; i++) h[i] = (HANDLE)(ULONG_PTR)strtoul(argv[i + 1], NULL, 16);
    ULONG token = strtoul(argv[HANDLES + 1], NULL, 16);
    HANDLE e, o;
    WANT(open_event(&e, h[DIRECTORY], L"e"), OK);
    WANT(same(e, h[EVENT]), OK);
    check("set it", SetEvent(e));
    WANT(make_event(&o, h[SPACE], L"of the child"), OK);
    HANDLE b = boundary(), n = OpenPrivateNamespaceW(b, L"alias");
    check("the namespace by its boundary", n != NULL);
    WANT(same(n, h[SPACE]), OK);
    wchar_t text[80];
    UNICODE_STRING us = {0, sizeof text, text};
    WANT(NT(ST, NtQuerySymbolicLinkObject, HANDLE, UNICODE_STRING *, ULONG *)(h[LINK], &us, NULL), OK);
    check("its target", us.Length == 2 * wcslen(local_name(L"")) && !memcmp(text, local_name(L""), us.Length));
    check("the token", token_says(h[TOKEN]) == token);
    WANT(same(h[NUL1], h[NUL2]), OK);
    WANT(same(h[NUL1], h[NUL3]), (ST)0xC00001AC);
    DWORD done = 0;
    check("write to the mailslot", WriteFile(h[CLIENT], "from the child", 14, &done, NULL) && done == 14);
    // What the parent wrote before.
    char line[32];
    check("read from the mailslot",
          ReadFile(h[SLOT], line, sizeof line, &done, NULL) && done == 10 && !memcmp(line, "the parent", 10));
    fflush(stdout);
    return fails != 0;
}

int main(int argc, char **argv) {
    if (argc > HANDLES + 1) return child(argv);
    Named n, t;
    WANT(NT(ST, NtCreateDirectoryObject, HANDLE *, ACCESS_MASK,
            OBJECT_ATTRIBUTES *)(&h[DIRECTORY], 0xF000F, at(&n, NULL, local_name(L"\\p05inherit"))),
         OK);
    WANT(make_event(&h[EVENT], h[DIRECTORY], L"e"), OK);
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    // Windows makes none whose handle is to be inherited (runs 51923981536 and
    // 52106714478, D1417).
    HANDLE b = boundary();
    check("a namespace to inherit", !CreatePrivateNamespaceW(&sa, b, L"space") &&
                                        GetLastError() == ERROR_INVALID_PARAMETER);
    check("a namespace", CreatePrivateNamespaceW(NULL, b, L"space") != NULL);
    // ntdll's own handle to it: kernel32's need not be one.
    WANT(NT(ST, NtOpenPrivateNamespace, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, void *)(&h[SPACE], 0xF000F, NULL, b), OK);
    check("inheritable", SetHandleInformation(h[SPACE], HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT));
    at(&t, NULL, local_name(L""));
    WANT(NT(ST, NtCreateSymbolicLinkObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *,
            UNICODE_STRING *)(&h[LINK], 0xF0001, at(&n, h[DIRECTORY], L"link"), &t.us),
         OK);
    HANDLE own = NULL;
    check("own token", OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &own));
    WANT(NT(ST, NtFilterToken, HANDLE, ULONG, TOKEN_GROUPS *, TOKEN_PRIVILEGES *, TOKEN_GROUPS *,
            HANDLE *)(own, 1 /* DISABLE_MAX_PRIVILEGE */, NULL, NULL, NULL, &h[TOKEN]),
         OK);
    check("inheritable", SetHandleInformation(h[TOKEN], HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT));
    h[NUL1] = CreateFileW(L"NUL", GENERIC_READ, 3, &sa, OPEN_EXISTING, 0, NULL);
    h[NUL3] = CreateFileW(L"NUL", GENERIC_READ, 3, &sa, OPEN_EXISTING, 0, NULL);
    check("a copy", DuplicateHandle(GetCurrentProcess(), h[NUL1], GetCurrentProcess(), &h[NUL2], 0, TRUE, DUPLICATE_SAME_ACCESS));
    WANT(same(h[NUL1], h[NUL2]), OK);
    WANT(same(h[NUL1], h[NUL3]), (ST)0xC00001AC);
    IO_STATUS_BLOCK io;
    WANT(NT(ST, NtCreateMailslotFile, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, ULONG, ULONG, ULONG,
            LARGE_INTEGER *)(&h[SLOT], GENERIC_READ | SYNCHRONIZE, at(&n, NULL, L"\\??\\MAILSLOT\\p05 inherit"), &io, 0x20, 0,
                             0, NULL),
         OK);
    h[CLIENT] = CreateFileW(L"\\\\.\\mailslot\\p05 inherit", GENERIC_WRITE, 3, &sa, OPEN_EXISTING, 0, NULL);
    DWORD done;
    check("a message", WriteFile(h[CLIENT], "the parent", 10, &done, NULL));

    char line[600], me[260];
    GetModuleFileNameA(NULL, me, sizeof me);
    int used = sprintf(line, "\"%s\"", me);
    for (int i = 0; i < HANDLES; i++) used += sprintf(line + used, " %lx", (ULONG)(ULONG_PTR)h[i]);
    sprintf(line + used, " %lx", token_says(h[TOKEN]));
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    fflush(stdout);
    BOOL started = CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi);
    check("start a child", started);
    if (started) {
        DWORD code = 99;
        WaitForSingleObject(pi.hProcess, 30000);
        GetExitCodeProcess(pi.hProcess, &code);
        check("the child", code == 0);
        CloseHandle(pi.hProcess), CloseHandle(pi.hThread);
        check("its event", WaitForSingleObject(h[EVENT], 0) == WAIT_OBJECT_0);
        char text[32];
        check("its message", ReadFile(h[SLOT], text, sizeof text, &done, NULL) && done == 14 && !memcmp(text, "from the child", 14));
        HANDLE o;
        WANT(open_event(&o, h[SPACE], L"of the child"), E_NAME_NOT_FOUND);
    }
    printf("failures: %d\n", fails);
    return fails != 0;
}
