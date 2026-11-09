// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
// M9 Task 04 queue-rule probe. Each scenario queues messages on its own thread, so
// each scenario has its own queue, then calls a filtered GetMessageW (min = max =
// WM_APP+99) on that thread. A scenario that does not return within 2 s is reported
// as BLOCKED and the probe goes on. Nothing is asserted: it records what the system
// does, before and during the filtered call.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>

#define OP_STRAY 1 /* posts 0x60, not a standard WM_ value */
#define OP_OTHER 2 /* posts WM_APP+5, which does not match the filter */
#define OP_QUIT 3  /* PostQuitMessage(5) */
#define OP_MATCH 4 /* posts WM_APP+99, which matches the filter */

struct scenario {
    const char *name;
    unsigned char ops[4];
};

static const struct scenario S[] = {
    {"quit-only", {OP_QUIT}},
    {"match-then-quit", {OP_MATCH, OP_QUIT}},
    {"stray-then-quit", {OP_STRAY, OP_QUIT}},
    {"quit-then-stray", {OP_QUIT, OP_STRAY}},
    {"other-then-quit", {OP_OTHER, OP_QUIT}},
    {"two-strays-then-quit", {OP_STRAY, OP_OTHER, OP_QUIT}},
    {"stray-only", {OP_STRAY}},
    {"stray-then-match", {OP_STRAY, OP_MATCH}},
};
#define COUNT (sizeof S / sizeof S[0])

struct result {
    volatile LONG done;
    LONG ret;
    UINT msg;
    UINT head;
    LONG peek_quit;
    LONG peek_match;
};
static struct result R[COUNT];

static void out(const char *s) {
    DWORD n = 0;
    unsigned len = 0;
    while (s[len]) len++;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, len, &n, 0);
}

static void hexw(unsigned long long v) {
    char b[16];
    for (int k = 0; k < 16; k++) b[k] = "0123456789abcdef"[(v >> (60 - 4 * k)) & 15];
    DWORD n = 0;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), b, 16, &n, 0);
}

static DWORD WINAPI scenario_thread(void *arg) {
    unsigned idx = (unsigned)(uintptr_t)arg;
    const struct scenario *s = &S[idx];
    struct result *r = &R[idx];
    MSG m;
    for (unsigned i = 0; i < 4 && s->ops[i]; i++) {
        switch (s->ops[i]) {
        case OP_STRAY: PostMessageW(0, 0x60, 5, 4); break;
        case OP_OTHER: PostMessageW(0, WM_APP + 5, 7, 8); break;
        case OP_QUIT: PostQuitMessage(5); break;
        case OP_MATCH: PostMessageW(0, WM_APP + 99, 11, 12); break;
        }
    }
    r->peek_quit = PeekMessageW(&m, 0, WM_QUIT, WM_QUIT, PM_NOREMOVE) ? 1 : 0;
    r->peek_match = PeekMessageW(&m, 0, WM_APP + 99, WM_APP + 99, PM_NOREMOVE) ? 1 : 0;
    r->head = PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE) ? m.message : 0;
    r->ret = GetMessageW(&m, 0, WM_APP + 99, WM_APP + 99);
    r->msg = m.message;
    InterlockedExchange(&r->done, 1);
    return 0;
}

void entry(void) {
    for (unsigned i = 0; i < COUNT; i++) {
        HANDLE t = CreateThread(0, 0, scenario_thread, (void *)(uintptr_t)i, 0, 0);
        if (!t) {
            out("thread create failed\n");
            ExitProcess(1);
        }
        DWORD w = WaitForSingleObject(t, 2000);
        CloseHandle(t);
        struct result *r = &R[i];
        out(S[i].name);
        if (w != WAIT_OBJECT_0 || !r->done) {
            out(" BLOCKED: GetMessageW did not return in 2 s");
        } else {
            out(" returned: getmessage=");
            hexw((unsigned long long)(long long)r->ret);
            out(" msg=");
            hexw(r->msg);
        }
        out(" head=");
        hexw(r->head);
        out(" peek_quit=");
        hexw((unsigned long long)r->peek_quit);
        out(" peek_match=");
        hexw((unsigned long long)r->peek_match);
        out("\n");
    }
    out("m9 queue rules: end\n");
    ExitProcess(0);
}
