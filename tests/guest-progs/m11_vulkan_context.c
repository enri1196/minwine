// level: crt
//
// M11 (D1106, D1169, D1190, D1192, D1194): GetThreadContext and SetThreadContext on
// threads that are in a call of the host's Vulkan driver, which most commands
// reach without the gate. m11_wow64_vulkan_context.c is this for x86.
//
//   waiting     a thread in vkWaitForFences: its registers are read, and
//               written back; the call ends with its own result
//   elsewhere   the same, sent to another function: it gets there once, after
//               the driver's call, and does not go on after the wait
//   calling     a thread that makes short calls all the time, read and written
//               back wherever it is: no call loses its result
//   once        the same, sent to a function that goes on calling: each change
//               takes effect exactly once
//
// Self-checking (oracle = no); the lines marked "(rule)" are minwine's rules.
#include "m11_vk.h"

#define LIMIT 20000

#if defined(__x86_64__)
#define IP Rip
#define SP Rsp
#else
#define IP Eip
#define SP Esp
#endif

static VkResult(VKAPI *wait_fences)(VkDispatchable, uint32_t, const VkHandle *, uint32_t, uint64_t);
static VkResult(VKAPI *fence_status)(VkDispatchable, VkHandle);
static VkHandle fence;

typedef struct {
    volatile uintptr_t stack; // an address in its stack, its frames below
    volatile LONG ready, done, stop, count, wrong, hits;
    volatile VkResult result;
} work;

static DWORD WINAPI waits(void *arg) {
    work *w = arg;
    char here[1024];
    w->stack = (uintptr_t)here;
    w->ready = 1;
    w->result = wait_fences(device, 1, &fence, 1, 700000000);
    w->done = 1;
    return 3 + (w->stack == 0);
}

static void calls_on(work *w) {
    while (!w->stop) {
        // VK_NOT_READY
        w->wrong += fence_status(device, fence) != 1;
        w->count++;
    }
}

static DWORD WINAPI calls(void *arg) {
    work *w = arg;
    char here[4096];
    w->stack = (uintptr_t)here;
    calls_on(w);
    return 3 + (w->stack == 0);
}

// Where a thread is sent: it never returns.
static void hit(work *w) {
    w->hits++;
    calls_on(w);
    ExitThread(4);
}

static void landed(work *w) {
    w->hits++;
    ExitThread(5);
}

static void redirect(CONTEXT *c, void (*to)(work *), work *w) {
    c->SP = (w->stack & ~(uintptr_t)15) - 256 - sizeof(void *);
    c->IP = (uintptr_t)to;
#if defined(__x86_64__)
    c->Rcx = (uintptr_t)w;
#else
    ((DWORD *)c->Esp)[1] = (DWORD)w;
#endif
}

static int ended(HANDLE t, DWORD code) {
    DWORD got = 0;
    int ok = WaitForSingleObject(t, LIMIT) == WAIT_OBJECT_0 && GetExitCodeThread(t, &got) && got == code;
    CloseHandle(t);
    return ok;
}

static void until(volatile LONG *flag, LONG was) {
    for (int i = 0; *flag == was && i < LIMIT; i++)
        Sleep(i > 100);
}

static int in_a_module(uintptr_t at) {
    HMODULE m;
#if !defined(__x86_64__)
    // The page every 32-bit system call goes through, whose Vulkan entry is
    // 32-bit code of the program's side (D1169).
    if ((at ^ __readfsdword(0xC0)) < 0x1000)
        return 1;
#endif
    return GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                              (char *)at, &m);
}

static void waiting(void) {
    static work w;
    CONTEXT c;
    HANDLE t = CreateThread(NULL, 0, waits, &w, 0, NULL);
    until(&w.ready, 0);
    Sleep(100);
    // Not suspended: the thread answers and goes on.
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_FULL;
    int ok = GetThreadContext(t, &c);
    check("read without a suspend", ok && c.SP && c.SP < w.stack + 4096);
    ended(t, 3);
    memset(&w, 0, sizeof w);
    t = CreateThread(NULL, 0, waits, &w, 0, NULL);
    until(&w.ready, 0);
    Sleep(100);
    ok = SuspendThread(t) == 0;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_FULL;
    ok &= GetThreadContext(t, &c);
    check("its registers are the program's", ok && c.SP < w.stack && w.stack - c.SP < 0x4000 && in_a_module(c.IP));
    check("written back", SetThreadContext(t, &c) && !w.done);
    ResumeThread(t);
    check("the call ends with its own result", ended(t, 3) && w.done && w.result == VK_TIMEOUT);
}

static void elsewhere(void) {
    static work w;
    CONTEXT c;
    HANDLE t = CreateThread(NULL, 0, waits, &w, 0, NULL);
    until(&w.ready, 0);
    Sleep(100);
    int ok = SuspendThread(t) == 0;
    c.ContextFlags = CONTEXT_FULL;
    ok &= GetThreadContext(t, &c);
    redirect(&c, landed, &w);
    ok &= SetThreadContext(t, &c) && w.hits == 0;
    ResumeThread(t);
    check("sent elsewhere from the driver", ok && ended(t, 5) && w.hits == 1);
    check("and not back (rule)", !w.done);
}

static void calling(void) {
    static work w;
    CONTEXT c;
    HANDLE t = CreateThread(NULL, 0, calls, &w, 0, NULL);
    until(&w.count, 0);
    int ok = 1, astray = 0;
    for (int i = 0; i < 4000; i++) {
        for (volatile int k = (i * 37) % 700; k; k--)
            ;
        ok &= SuspendThread(t) == 0;
        c.ContextFlags = CONTEXT_FULL;
        ok &= GetThreadContext(t, &c);
        astray += c.SP > w.stack || w.stack - c.SP > 0x4000 || !in_a_module(c.IP);
        ok &= SetThreadContext(t, &c);
        ok &= ResumeThread(t) == 1;
        if (i % 16 == 0)
            until(&w.count, w.count);
    }
    LONG n = w.count;
    until(&w.count, n);
    ok &= w.count != n;
    w.stop = 1;
    check("read and written back between and in short calls", ok && ended(t, 3));
    if (w.wrong)
        printf("observe %ld wrong of %ld\n", w.wrong, w.count);
    check("registers of the program each time", !astray);
    check("no call loses its result", !w.wrong);
}

static void once(void) {
    static work w;
    CONTEXT c;
    HANDLE t = CreateThread(NULL, 0, calls, &w, 0, NULL);
    until(&w.count, 0);
    int ok = 1, rounds = 2000;
    for (int i = 0; i < rounds && ok; i++) {
        for (volatile int k = (i * 37) % 700; k; k--)
            ;
        ok &= SuspendThread(t) == 0;
        c.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
        ok &= GetThreadContext(t, &c);
        redirect(&c, hit, &w);
        ok &= SetThreadContext(t, &c);
        ok &= ResumeThread(t) == 1;
        until(&w.hits, i);
        ok &= w.hits == i + 1;
    }
    w.stop = 1;
    check("each change takes effect once", ok && ended(t, 4) && w.hits == rounds && !w.wrong);
}

int main(void) {
    if (!setup())
        return fails;
    wait_fences = device_command("vkWaitForFences");
    fence_status = device_command("vkGetFenceStatus");
    VkSmallCreateInfo fi = {8, NULL, 0, 0};
    check("vkCreateFence", ((Create)device_command("vkCreateFence"))(device, &fi, NULL, &fence) == 0);
    if (fails)
        return fails;
    waiting();
    elsewhere();
    calling();
    once();
    check("the driver still answers", fence_status(device, fence) == 1);
    ((Destroy)device_command("vkDestroyFence"))(device, fence, NULL);
    teardown();
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
