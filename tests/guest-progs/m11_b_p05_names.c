// level: crt
// link: advapi32
//
// M11, D1300, self-checking (D49, oracle = no: Wine makes permanent objects
// and links differently): object directories, symbolic links, object
// comparison, and private namespaces of ntdll and kernel32, by Learn's
// "Object Namespaces" and its pages of the functions, and by run 51923981536
// (D1331). "observe" lines are inferred rules, for a native run. With an argument the program is its own
// second process, which opens what the first made.
#include "m11_b_p05.h"

typedef struct {
    OBJECT_ATTRIBUTES oa;
    UNICODE_STRING us;
} Named;

static OBJECT_ATTRIBUTES *at(Named *n, HANDLE root, const wchar_t *name) {
    n->us.Buffer = (wchar_t *)name;
    n->us.Length = (USHORT)(2 * wcslen(name));
    n->us.MaximumLength = n->us.Length;
    InitializeObjectAttributes(&n->oa, &n->us, 0, root, NULL);
    return &n->oa;
}

static ST make_directory(HANDLE *h, HANDLE root, const wchar_t *name) {
    Named n;
    return NT(ST, NtCreateDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)(h, 0xF000F, at(&n, root, name));
}

static ST make_link(HANDLE *h, HANDLE root, const wchar_t *name, const wchar_t *target) {
    Named n, t;
    at(&t, NULL, target);
    return NT(ST, NtCreateSymbolicLinkObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *,
              UNICODE_STRING *)(h, 0xF0001, at(&n, root, name), &t.us);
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

static ST same(HANDLE a, HANDLE b) { return NT(ST, NtCompareObjects, HANDLE, HANDLE)(a, b); }

static HANDLE boundary(const wchar_t *name) {
    HANDLE b = CreateBoundaryDescriptorW(name, 0);
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD size = sizeof sid;
    check("everyone", CreateWellKnownSid(WinWorldSid, NULL, sid, &size));
    check("add SID", b && AddSIDToBoundaryDescriptor(&b, sid));
    size = sizeof sid;
    CreateWellKnownSid(WinMediumLabelSid, NULL, sid, &size);
    check("add label", AddIntegrityLabelToBoundaryDescriptor(&b, sid));
    return b;
}

static int second(void) {
    HANDLE b = boundary(L"m11_b_p05"), n = OpenPrivateNamespaceW(b, L"other");
    check("child opens the namespace", n != NULL);
    HANDLE e = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"other\\ready");
    check("child opens the event", e != NULL);
    check("child sets the event", SetEvent(e));
    check("child does not own it", ClosePrivateNamespace(n, 0));
    DeleteBoundaryDescriptor(b);
    HANDLE d;
    WANT(open_event(&d, NULL, local_name(L"\\p05dir\\e")), OK);
    return fails != 0;
}

static void directories(HANDLE *kept) {
    static const char *const names[] = {
        "CreateDirectoryObject",      "CreateDirectoryObjectEx", "CreateSymbolicLinkObject", "MakeTemporaryObject",
        "SetInformationSymbolicLink", "MakePermanentObject",     "CreatePrivateNamespace",   "OpenPrivateNamespace",
        "DeletePrivateNamespace",     "CompareObjects",
    };
    twins(names, 10);
    HANDLE d = NULL, e = NULL, o = NULL, l = NULL, sub = NULL;
    WANT(make_directory(&d, NULL, local_name(L"\\p05dir")), OK);
    WANT(make_directory(&o, NULL, local_name(L"\\p05dir")), E_COLLISION);
    WANT(make_directory(&sub, d, L"sub"), OK);
    WANT(make_event(&e, d, L"e"), OK);
    WANT(open_event(&o, NULL, local_name(L"\\p05dir\\e")), OK);
    WANT(same(e, o), OK);
    WANT(same(e, d), (ST)0xC00001AC);
    WANT(same(e, STALE_HANDLE), E_HANDLE_);
    CloseHandle(o);
    WANT(open_event(&o, NULL, local_name(L"\\p05none\\e")), E_PATH_NOT_FOUND);
    WANT(open_event(&o, d, L"none"), E_NAME_NOT_FOUND);
    WANT(open_event(&o, d, L"\\e"), (ST)0xC000003B);
    WANT(open_event(&o, e, L"x"), E_TYPE);

    // Links: to the directory, and to nothing.
    WANT(make_link(&l, d, L"link", local_name(L"\\p05dir\\sub")), OK);
    HANDLE in = NULL;
    WANT(make_event(&in, d, L"link\\inner"), OK);
    WANT(open_event(&o, sub, L"inner"), OK);
    WANT(same(in, o), OK);
    CloseHandle(o);
    wchar_t text[80];
    UNICODE_STRING us = {0, sizeof text, text};
    ULONG need = 0;
    WANT(NT(ST, NtQuerySymbolicLinkObject, HANDLE, UNICODE_STRING *, ULONG *)(l, &us, &need), OK);
    check("link target", us.Length == 2 * wcslen(local_name(L"\\p05dir\\sub")) &&
                             !memcmp(text, local_name(L"\\p05dir\\sub"), us.Length));
    WANT(make_link(&o, d, L"none", L""), E_PARAM);
    observe("SetInformationSymbolicLink", (ULONG)NT(ST, NtSetInformationSymbolicLink, HANDLE, int, void *,
                                                    ULONG)(l, 1, &need, 4));

    // An unnamed directory is a root too.
    HANDLE u = NULL, x = NULL;
    WANT(NT(ST, NtCreateDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)(&u, 0xF000F, NULL), OK);
    WANT(make_event(&x, u, L"e"), OK);
    WANT(same(x, e), (ST)0xC00001AC);

    WANT(NT(ST, NtMakeTemporaryObject, HANDLE)(d), OK);
    WANT(NT(ST, NtMakeTemporaryObject, HANDLE)(STALE_HANDLE), E_HANDLE_);
    WANT(NT(ST, NtMakePermanentObject, HANDLE)(d), E_NOT_HELD);
    Named n;
    WANT(NT(ST, NtCreateDirectoryObjectEx, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, HANDLE,
            ULONG)(&o, 0xF000F, at(&n, NULL, local_name(L"\\p05bad")), NULL, 0x80), (ST)0xC00000F3);
    WANT(NT(ST, NtCreateDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)(NULL, 3, NULL), E_AV);
    // One the Win32 names reach.
    HANDLE w = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"p05dir\\e");
    check("Win32 name through a directory", w && same(w, e) == OK);
    CloseHandle(w), CloseHandle(x), CloseHandle(u), CloseHandle(in), CloseHandle(l), CloseHandle(sub);
    kept[0] = d;
    kept[1] = e;
}

static void namespaces(const char *me) {
    HANDLE b = boundary(L"m11_b_p05");
    HANDLE n = CreatePrivateNamespaceW(NULL, b, L"mine");
    check("create namespace", n != NULL);
    HANDLE e = CreateEventW(NULL, TRUE, FALSE, L"mine\\ready");
    check("create in it", e && GetLastError() == ERROR_SUCCESS);
    HANDLE again = CreateEventW(NULL, TRUE, FALSE, L"mine\\ready");
    check("create in it again", again && GetLastError() == ERROR_ALREADY_EXISTS && same(e, again) == OK);
    CloseHandle(again);
    check("not in the session", !OpenEventW(EVENT_ALL_ACCESS, FALSE, L"ready") && GetLastError() == ERROR_FILE_NOT_FOUND);
    check("no such alias", !OpenEventW(EVENT_ALL_ACCESS, FALSE, L"nobody\\ready") &&
                               GetLastError() == ERROR_PATH_NOT_FOUND);
    HANDLE m = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, L"mine\\map");
    HANDLE m2 = OpenFileMappingA(FILE_MAP_READ, FALSE, "mine\\map");
    check("a mapping in it", m && m2 && same(m, m2) == OK);
    CloseHandle(m), CloseHandle(m2);
    check("it exists", !CreatePrivateNamespaceA(NULL, b, "two") && GetLastError() == ERROR_ALREADY_EXISTS);
    check("alias twice", !OpenPrivateNamespaceW(b, L"mine") && GetLastError() == ERROR_DUP_NAME);
    HANDLE two = OpenPrivateNamespaceA(b, "two"), e2 = OpenEventA(EVENT_ALL_ACCESS, FALSE, "two\\ready");
    check("open it here", two && e2 && same(e, e2) == OK);
    CloseHandle(e2);
    check("close an alias", ClosePrivateNamespace(two, 0));
    check("the alias is gone", !OpenEventW(EVENT_ALL_ACCESS, FALSE, L"two\\ready"));
    check("close it twice", !ClosePrivateNamespace(two, 0) && GetLastError() == ERROR_INVALID_HANDLE);

    char line[300];
    sprintf(line, "\"%s\" child", me);
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    fflush(stdout);
    check("start child", CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi));
    DWORD code = 99;
    WaitForSingleObject(pi.hProcess, 30000);
    GetExitCodeProcess(pi.hProcess, &code);
    check("child", code == 0);
    check("the child's event", WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    CloseHandle(pi.hProcess), CloseHandle(pi.hThread);

    // The wrong boundary is another namespace.
    HANDLE other = CreateBoundaryDescriptorA("m11_b_p05 other", 0);
    check("not made", !OpenPrivateNamespaceW(other, L"x") && GetLastError() == ERROR_PATH_NOT_FOUND);
    // Not a SID this program has: LocalSystem's.
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD size = sizeof sid;
    CreateWellKnownSid(WinLocalSystemSid, NULL, sid, &size);
    AddSIDToBoundaryDescriptor(&other, sid);
    check("not in the boundary", !CreatePrivateNamespaceW(NULL, other, L"x") && GetLastError() == ERROR_ACCESS_DENIED);
    DeleteBoundaryDescriptor(other);
    // Windows does not say ERROR_INVALID_PARAMETER to either.
    HANDLE unnamed = CreateBoundaryDescriptorW(NULL, 0);
    observe("no name", unnamed ? 0 : GetLastError());
    check("no SID", !AddSIDToBoundaryDescriptor(&b, NULL));
    check("no boundary", !CreatePrivateNamespaceW(NULL, NULL, L"x"));
    observe("no boundary", GetLastError());

    WANT(NT(ST, NtDeletePrivateNamespace, HANDLE)(STALE_HANDLE), E_HANDLE_);
    check("destroy", ClosePrivateNamespace(n, 1 /* PRIVATE_NAMESPACE_FLAG_DESTROY */));
    check("destroyed", !OpenPrivateNamespaceW(b, L"mine"));
    HANDLE fresh = CreatePrivateNamespaceW(NULL, b, L"mine");
    check("a new one", fresh != NULL);
    HANDLE raw = NULL;
    WANT(NT(ST, NtOpenPrivateNamespace, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, void *)(&raw, 3, NULL, b), OK);
    WANT(NT(ST, NtOpenPrivateNamespace, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, void *)(NULL, 3, NULL, b), E_AV);
    WANT(same(fresh, raw), OK);
    CloseHandle(raw);
    ClosePrivateNamespace(fresh, 1);
    CloseHandle(e);
    DeleteBoundaryDescriptor(b);
}

int main(int argc, char **argv) {
    if (argc > 1) return second();
    HANDLE kept[2];
    directories(kept);
    char me[260];
    GetModuleFileNameA(NULL, me, sizeof me);
    namespaces(me);
    CloseHandle(kept[1]), CloseHandle(kept[0]);
    printf("failures: %d\n", fails);
    return fails != 0;
}
