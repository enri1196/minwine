// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
// M9 Task 04 follow-up queue-rule probe. Each scenario runs on its own thread (its own
// queue), queues messages, then calls a filtered GetMessageW (min = max = WM_APP+99)
// up to three times in a row. A call that does not return within the scenario's
// wait is reported as BLOCKED and later calls are not made. Nothing is asserted: the
// probe records what the system does.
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
    unsigned char remove_head; /* 1: remove the head with PM_REMOVE before the calls */
    unsigned char calls;       /* 1 to 3 */
};

static const struct scenario S[] = {
    {"quit-only-twice", {OP_QUIT}, 0, 2},
    {"match-then-quit", {OP_MATCH, OP_QUIT}, 0, 2},
    {"quit-then-match", {OP_QUIT, OP_MATCH}, 0, 2},
    {"stray-then-match-then-quit", {OP_STRAY, OP_MATCH, OP_QUIT}, 0, 3},
    {"stray-removed-then-quit", {OP_STRAY, OP_QUIT}, 1, 2},
};
#define COUNT (sizeof S / sizeof S[0])

struct result {
    UINT removed;
    UINT head;
    LONG peek_quit;
    volatile LONG done[3];
    LONG ret[3];
    UINT msg[3];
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
    if (s->remove_head) {
        PeekMessageW(&m, 0, 0, 0, PM_REMOVE);
        r->removed = m.message;
    }
    r->head = PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE) ? m.message : 0;
    r->peek_quit = PeekMessageW(&m, 0, WM_QUIT, WM_QUIT, PM_NOREMOVE) ? 1 : 0;
    for (unsigned c = 0; c < s->calls; c++) {
        LONG ret = GetMessageW(&m, 0, WM_APP + 99, WM_APP + 99);
        r->ret[c] = ret;
        r->msg[c] = m.message;
        InterlockedExchange(&r->done[c], 1);
    }
    return 0;
}

void entry(void) {
    for (unsigned i = 0; i < COUNT; i++) {
        const struct scenario *s = &S[i];
        struct result *r = &R[i];
        HANDLE t = CreateThread(0, 0, scenario_thread, (void *)(uintptr_t)i, 0, 0);
        if (!t) {
            out("thread create failed\n");
            ExitProcess(1);
        }
        WaitForSingleObject(t, 6000);
        CloseHandle(t);
        out(s->name);
        out(": head=");
        hexw(r->head);
        out(" peek_quit=");
        hexw((unsigned long long)r->peek_quit);
        if (s->remove_head) {
            out(" removed=");
            hexw(r->removed);
        }
        out("\n");
        for (unsigned c = 0; c < s->calls; c++) {
            out("  call ");
            hexw(c + 1);
            if (!r->done[c]) {
                out(": BLOCKED (no return in the wait)\n");
                break;
            }
            out(": returned getmessage=");
            hexw((unsigned long long)(long long)r->ret[c]);
            out(" msg=");
            hexw(r->msg[c]);
            out("\n");
        }
    }
    out("m9 queue followup: end\n");
    ExitProcess(0);
}
