// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// M11, D1432, observation only: what run A52 left open about a synchronous
// NtNotifyChangeKey: what it does with an event, which of two changes ends a call that has
// another filter or tree than the one before, whether that one was left or not, and the
// same for NtNotifyChangeMultipleKeys.
#include "m11_ntdll_parts.h"

typedef struct { ULONG_PTR Status, Information; } IOSB;
typedef struct { ULONG Length; HANDLE Root; void *Name; ULONG Attributes; void *Security, *Quality; } OBJECT;
typedef struct { USHORT Length, Max; WCHAR *Buffer; } STRING16;
typedef void *P;
#define F(name, ...) ((LONG(NTAPI *)(__VA_ARGS__))nt(#name))
enum { NAME = 1, VALUE = 4 };
#define PATH "Software\\minwine-notify2"
#define LSUB L"Software\\minwine-notify2"

static HKEY key, below;
static int apcs;
static IOSB s;
static DWORD filter = VALUE;
static BOOLEAN tree;
static HANDLE given;

static void set_in(HKEY k) {
    static DWORD n;
    n++;
    RegSetValueExA(k, "v", 0, REG_DWORD, (BYTE *)&n, 4);
}
static void set(void) { set_in(key); }
static void set_below(void) { set_in(below); }
static void child(void) {
    static int n;
    char name[16];
    HKEY k;
    sprintf(name, "k%d", n++);
    if (!RegCreateKeyExA(key, name, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL)) RegCloseKey(k);
}
typedef void Change(void);
static Change *changes[2];
static DWORD CALLBACK change(void *a) {
    for (int i = 0; i < 2; i++) {
        Sleep(500);
        if (changes[i]) changes[i]();
    }
    return 0;
}
static void CALLBACK apc(ULONG_PTR a) { apcs++; }

static LONG by_key(void) {
    return F(NtNotifyChangeKey, HANDLE, HANDLE, P, P, P, ULONG, BOOLEAN, P, ULONG, BOOLEAN)(key, given, NULL, NULL, &s, filter, tree, NULL, 0, FALSE);
}
static ULONG count;
static LONG by_keys(void) {
    // It must be in another hive than the first one (Learn).
    static WCHAR path[] = L"\\Registry\\Machine\\" LSUB;
    STRING16 name = {sizeof path - 2, sizeof path, path};
    OBJECT o = {sizeof o, NULL, &name, 0x40, NULL, NULL};
    return F(NtNotifyChangeMultipleKeys, HANDLE, ULONG, P, HANDLE, P, P, P, ULONG, BOOLEAN, P, ULONG, BOOLEAN)
        (key, count, count ? &o : NULL, given, NULL, NULL, &s, filter, tree, NULL, 0, FALSE);
}
static LONG (*notify)(void) = by_key;

/// A synchronous call, while another thread makes the changes 500 and 1000 ms after its start.
static void call(const char *what, Change *first, Change *second) {
    changes[0] = first, changes[1] = second;
    HANDLE t = first || second ? start(change, NULL) : NULL;
    memset(&s, 0x77, sizeof s), apcs = 0;
    ULONGLONG from = GetTickCount64();
    LONG r = notify();
    DWORD ms = (DWORD)(GetTickCount64() - from);
    printf("%s: answers %#lx %s, %d APCs, status %lx", what, r, ms < 250 ? "at once" : ms < 750 ? "at the first change" : "at the second change", apcs, (DWORD)s.Status);
    if (given) printf(", event %lx", WaitForSingleObject(given, 0));
    printf("\n"), fflush(stdout);
    if (t) ends(t, 5000), CloseHandle(t);
    if (given) printf("  event after all changes %lx\n", WaitForSingleObject(given, 0)), fflush(stdout);
}
static void leave(void) {
    QueueUserAPC(apc, GetCurrentThread(), 0);
    call("left", NULL, NULL);
}
static void open(void) {
    RegCreateKeyExA(HKEY_CURRENT_USER, PATH, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL);
    RegCreateKeyExA(key, "b", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &below, NULL);
}
static void close(void) { RegCloseKey(below), RegCloseKey(key), RegDeleteTreeA(HKEY_CURRENT_USER, PATH); }

#define PART(name) static void name(void)
PART(events) {
    open(), given = event(TRUE);
    call("event: a change later", set, NULL);
    call("event: again", set, NULL);
    set();
    call("event: a change came before", NULL, NULL);
    SetEvent(given);
    call("event: set before, a change later", set, NULL);
    SetEvent(given), set();
    call("event: set before, a change came before", NULL, NULL);
    SetEvent(given), leave();
    given = event(FALSE), SetEvent(given);
    call("event: an auto-reset one, set before", set, NULL);
    given = (HANDLE)0xDEAC, set();
    LONG r = notify();
    printf("event: a bad handle: answers %#lx\n", r), fflush(stdout);
    given = key;
    r = notify();
    printf("event: a key's handle: answers %#lx\n", r), fflush(stdout);
    given = NULL, close();
}
PART(plain_filter) {
    open(), call("VALUE", set, NULL), filter = NAME;
    call("then NAME: a child, then a value", child, set);
    call("then NAME: a value, then a child", set, child);
    close();
}
PART(left_filter) {
    open(), leave(), filter = NAME;
    call("VALUE left, then NAME: a child, then a value", child, set);
    call("the one after it: a child, then a value", child, set);
    close();
}
PART(plain_tree) {
    open(), call("no tree", set, NULL), tree = TRUE;
    call("then the tree: a value below, then the key's", set_below, set);
    close();
}
PART(left_tree) {
    open(), leave(), tree = TRUE;
    call("no tree, left, then the tree: a value below, then the key's", set_below, set);
    call("the one after it: a value below, then the key's", set_below, set);
    close();
}
PART(left_no_tree) {
    open(), tree = TRUE, leave(), tree = FALSE;
    call("the tree, left, then none: a value below, then the key's", set_below, set);
    close();
}
PART(many) {
    open(), notify = by_keys;
    call("many, no second key: a change", set, NULL), leave();
    call("many, no second key, left: the next", set, NULL);
    leave(), notify = by_key;
    call("many, no second key, left: one key's", set, NULL);
    leave(), notify = by_keys;
    call("one key's, left: many, no second key", set, NULL);
    close();
}
PART(second) {
    open(), notify = by_keys, count = 1, RegCloseKey(below);
    printf("a key of the machine: %ld\n", RegCreateKeyExA(HKEY_LOCAL_MACHINE, PATH, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &below, NULL));
    call("many, a second key: a change", set, NULL);
    call("many, a second key: a change of the second", set_below, set), leave();
    call("many, a second key, left: the next", set_below, set);
    leave(), notify = by_key;
    call("many, a second key, left: one key's, a change of the second, then the key's", set_below, set);
    RegDeleteKeyA(HKEY_LOCAL_MACHINE, PATH), close();
}
PART(both) {
    open(), QueueUserAPC(apc, GetCurrentThread(), 0), F(NtAlertThread, HANDLE)(GetCurrentThread());
    call("an alert and an APC", set, NULL);
    printf("  alert still there: %#lx, %d APCs\n", F(NtTestAlert, void)(), apcs), fflush(stdout);
    set(), QueueUserAPC(apc, GetCurrentThread(), 0), F(NtAlertThread, HANDLE)(GetCurrentThread());
    call("an alert and an APC after a change", set, NULL);
    printf("  alert still there: %#lx, %d APCs\n", F(NtTestAlert, void)(), apcs), fflush(stdout);
    close();
}

int main(int argc, char **argv) {
    static const Part parts[] = {{"events", events}, {"plain_filter", plain_filter}, {"left_filter", left_filter}, {"plain_tree", plain_tree},
                                 {"left_tree", left_tree}, {"left_no_tree", left_no_tree}, {"many", many}, {"second", second}, {"both", both}};
    run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
    return 0;
}
