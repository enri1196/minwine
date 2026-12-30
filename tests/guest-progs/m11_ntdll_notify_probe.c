// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// M11, D1432, observation only: which change ends a synchronous NtNotifyChangeKey after an
// APC or an alert ended the one before, by when each call returns, and what a call does
// with an APC routine, with another filter and beside another call. And what ntdll's
// system functions do with a bad place in a 32-bit process, each in a process of its own.
//
// "at once": within 150 ms; the change that a call waits for comes after 500 ms.
#include "m11_ntdll_parts.h"

typedef struct { ULONG_PTR Status, Information; } IOSB;
typedef void *P;
#define F(name, ...) ((LONG(NTAPI *)(__VA_ARGS__))nt(#name))
#define END (printf("\n"), fflush(stdout))
enum { NAME = 1, VALUE = 4 };

static HKEY key;
static int apcs;
static IOSB s;
static DWORD filter = VALUE;
static BOOLEAN tree;
static P routine;

static void set(void) {
    static DWORD n;
    n++;
    RegSetValueExA(key, "v", 0, REG_DWORD, (BYTE *)&n, 4);
}
static void child(void) {
    static int n;
    char name[16];
    HKEY k;
    sprintf(name, "k%d", n++);
    if (!RegCreateKeyExA(key, name, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL)) RegCloseKey(k);
}
static DWORD CALLBACK set_later(void *a) { return Sleep(500), set(), 0; }
static DWORD CALLBACK child_later(void *a) { return Sleep(500), child(), 0; }
static void CALLBACK apc(ULONG_PTR a) { apcs++; }
static void CALLBACK apc_sets(ULONG_PTR a) { apcs++, set(); }

static LONG notify_of(HKEY k, HANDLE e, IOSB *b, BOOLEAN async) {
    return F(NtNotifyChangeKey, HANDLE, HANDLE, P, P, P, ULONG, BOOLEAN, P, ULONG, BOOLEAN)(k, e, routine, (P)0x55, b, filter, tree, NULL, 0, async);
}
static void block(const IOSB *b) {
    printf(", status %lx", (DWORD)b->Status);
}

/// A synchronous call, with the change `later` coming while it waits.
static void call(const char *what, LPTHREAD_START_ROUTINE later) {
    HANDLE t = later ? start(later, NULL) : NULL;
    memset(&s, 0x77, sizeof s), apcs = 0;
    ULONGLONG from = GetTickCount64();
    LONG r = notify_of(key, NULL, &s, FALSE);
    printf("%s: answers %#lx %s, %d APCs", what, r, GetTickCount64() - from < 150 ? "at once" : "later", apcs), block(&s), END;
    if (t) ends(t, 5000), CloseHandle(t);
}
static void queue(PAPCFUNC f) { QueueUserAPC(f, GetCurrentThread(), 0); }
static void alert(void) { F(NtAlertThread, HANDLE)(GetCurrentThread()); }

static void open(void) {
    RegCreateKeyExA(HKEY_CURRENT_USER, "Software\\minwine-notify", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL);
}
static void close(void) { RegCloseKey(key), RegDeleteTreeA(HKEY_CURRENT_USER, "Software\\minwine-notify"); }

#define PART(name) static void name(void)
PART(plain) {
    open(), set();
    call("plain: the first, a change before it", set_later);
    call("plain: the second", set_later);
    set();
    call("plain: a change came before", set_later);
    call("plain: the change of the last one came since", set_later);
    call("plain: again", set_later);
    close();
}
PART(left) {
    open(), queue(apc);
    call("left by an APC", NULL);
    call("left: the next, no change since", set_later);
    call("left: the one after it", set_later);
    queue(apc);
    call("left again", NULL);
    set();
    call("left: the next, a change since", set_later);
    call("left: the one after it", set_later);
    call("left: and one more", set_later);
    close();
}
PART(changes) {
    open(), queue(apc_sets);
    call("the APC changes the key", NULL);
    call("changes: the next", set_later);
    call("changes: the one after it", set_later);
    call("changes: and one more", set_later);
    queue(apc_sets);
    call("changes: again", set_later);
    call("changes: the next, a change since", set_later);
    call("changes: the one after it", set_later);
    call("changes: and one more", set_later);
    close();
}
PART(alerted) {
    open(), alert();
    call("an alert", set_later);
    call("alert: the next, a change since", set_later);
    call("alert: the one after it", set_later);
    F(NtTestAlert, void)();
    close(), open(), alert();
    call("an alert, no change", NULL);
    call("alert: the next, no change since", set_later);
    call("alert: the one after it", set_later);
    set(), alert();
    call("an alert after a change", set_later);
    printf("alert still there: %#lx\n", F(NtTestAlert, void)());
    call("alert after a change: the next", set_later);
    set(), queue(apc);
    call("an APC after a change", set_later);
    SleepEx(0, TRUE), printf("  %d APCs\n", apcs);
    close();
}
PART(filters) {
    open(), queue(apc);
    call("filter: left with VALUE", NULL);
    filter = NAME;
    call("filter: the next with NAME, a child", child_later);
    set();
    call("filter: with NAME, a value since", child_later);
    filter = VALUE;
    call("filter: with VALUE, a child since", set_later);
    call("filter: the one after it", set_later);
    queue(apc);
    call("filter: left with VALUE again", NULL);
    tree = TRUE;
    call("filter: the next, with the tree", set_later);
    call("filter: the one after it", set_later);
    tree = FALSE;
    close(), open(), queue(apc);
    call("filter: left on a new key", NULL);
    filter = NAME;
    set();
    call("filter: with NAME, a value since", child_later);
    filter = VALUE;
    close();
}
PART(beside) {
    static IOSB a, b;
    HANDLE e = event(TRUE);
    open(), queue(apc);
    call("beside: left", NULL);
    memset(&a, 0x77, sizeof a);
    printf("beside: an asynchronous one: %#lx", notify_of(key, e, &a, TRUE)), block(&a), END;
    set();
    printf("  after a change: event %lx", WaitForSingleObject(e, 1000)), block(&a), END;
    memset(&b, 0x77, sizeof b);
    printf("beside: another asynchronous one: %#lx", notify_of(key, e, &b, TRUE)), block(&b), END;
    call("beside: a synchronous one, an asynchronous one waits", set_later);
    printf("  the asynchronous one: event %lx", WaitForSingleObject(e, 1000)), block(&b), END;
    HKEY first = key, other;
    RegOpenKeyExA(HKEY_CURRENT_USER, "Software\\minwine-notify", 0, KEY_ALL_ACCESS, &other);
    queue(apc);
    call("beside: left again", NULL);
    key = other;
    call("beside: by another handle", set_later);
    key = first;
    call("beside: by the first handle, a change since", set_later);
    RegCloseKey(other);
    queue(apc);
    call("beside: left, and closed", NULL);
    close(), open();
    call("beside: on a new key", set_later);
    close();
}
static DWORD CALLBACK another(void *a) {
    IOSB b = {0};
    ULONGLONG from = GetTickCount64();
    LONG r = notify_of(key, NULL, &b, FALSE);
    return r == 0x10C ? GetTickCount64() - from < 150 ? 1 : 2 : 3;
}
PART(two) {
    DWORD how = 0;
    open();
    HANDLE t = start(another, NULL);
    Sleep(100);
    call("two: the second thread", set_later);
    printf("two: the first ends: %d", ends(t, 1000)), GetExitCodeThread(t, &how), printf(", %lx\n", how);
    if (!ends(t, 0)) set(), ends(t, 1000);
    close();
}
static P seen_context, seen_block;
static void NTAPI done(P context, P b, ULONG reserved) { apcs++, seen_context = context, seen_block = b; }
PART(routines) {
    open(), routine = (P)done;
    call("routine: a synchronous call", set_later);
    printf("  alertable: %#lx", SleepEx(200, TRUE));
    printf(", %d APCs, context %s, block %s\n", apcs, seen_context == (P)0x55 ? "the caller's" : "another", seen_block == &s ? "the caller's" : seen_block ? "another" : "none");
    set(), seen_block = seen_context = NULL;
    call("routine: a change came before", set_later);
    printf("  alertable: %#lx", SleepEx(200, TRUE));
    printf(", %d APCs, block %s\n", apcs, seen_block == &s ? "the caller's" : seen_block ? "another" : "none");
    queue(apc);
    call("routine: left by an APC", NULL);
    set(), printf("  alertable, a change since: %#lx", SleepEx(200, TRUE)), printf(", %d APCs\n", apcs);
    routine = NULL;
    call("routine: the next one without", set_later);
    close();
}

// ------------------------------------------------------- bad places

static volatile LONG r;
#define SHOW(what, call)                                                                              \
    do {                                                                                              \
        r = 0x7777;                                                                                   \
        CAUGHT(r = (call));                                                                           \
        printf("%s: %s %#lx\n", what, raised ? "raises" : "answers", raised ? raised : (DWORD)r), fflush(stdout); \
    } while (0)
static BOOLEAN product(DWORD major, P to) { return ((BOOLEAN(NTAPI *)(ULONG, ULONG, ULONG, ULONG, P))nt("RtlGetProductInfo"))(major, 0, 0, 0, to); }
PART(product_null) { SHOW("product to NULL", product(10, NULL)); }
PART(product_bad) { SHOW("product to no page", product(10, no_page())); }
PART(product_old) { static ULONG v = 0x7777; SHOW("product of 5", product(5, &v)); printf("  %lx\n", v); }
PART(device) { static ULONG v; SHOW("device to a bad version", (((void(NTAPI *)(P, P, P))nt("RtlGetDeviceFamilyInfoEnum"))(no_page(), &v, NULL), 0)); }
static LARGE_INTEGER when;
static ULONG range, seq;
static BYTE seed[8];
#define UUIDS(t, r, q, s) (range = seq = 0x7777, F(NtAllocateUuids, P, P, P, P)(t, r, q, s))
PART(uuids) {
    SHOW("uuids", UUIDS(&when, &range, &seq, seed)); printf("  range %s, sequence %s\n", range == 0x7777 ? "not written" : "written", seq == 0x7777 ? "not written" : "written");
    SHOW("uuids, a bad time", UUIDS(no_page(), &range, &seq, seed)); printf("  range %s\n", range == 0x7777 ? "not written" : "written");
    SHOW("uuids, a bad range", UUIDS(&when, NULL, &seq, seed));
    SHOW("uuids, a bad sequence", UUIDS(&when, &range, no_page(), seed)); printf("  range %s\n", range == 0x7777 ? "not written" : "written");
    SHOW("uuids, a bad seed", UUIDS(&when, &range, &seq, NULL)); printf("  range %s\n", range == 0x7777 ? "not written" : "written");
}

int main(int argc, char **argv) {
    static const Part parts[] = {{"plain", plain}, {"left", left}, {"changes", changes}, {"alerted", alerted}, {"filters", filters}, {"beside", beside},
                                 {"two", two}, {"routines", routines}, {"product_null", product_null}, {"product_bad", product_bad},
                                 {"product_old", product_old}, {"device", device}, {"uuids", uuids}};
    run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
    return 0;
}
