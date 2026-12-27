// level: crt
// link: rpcrt4
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
//
// D1353, self-checking: rpcrt4's local RPC runtime used by several threads at
// once. It uses the interfaces, stubs and managers of m11_rpc.c. Each group
// runs in a process of its own, the server and its clients together, except
// hello.*, whose server is another process. A group that does not end is
// stopped and fails.
//
//   hello.*       a manager that stops its server gets its reply out before
//                 RpcServerListen returns and the server's process ends
//   stop.*        RpcServerListen and RpcMgmtWaitServerListen return when the
//                 calls that run have completed (Learn), also when the server
//                 listens again at once. One thread at a time can be in the
//                 second one (Learn)
//   unregister.*  RpcServerUnregisterIf waits for the interface's calls if it
//                 is asked to, leaves the auto-listen interfaces with a NULL
//                 IfSpec (Learn), and a bad pointer stops only its caller
//   connect.*     clients that come and go at once always find the server
//   binding.*     a binding that was freed, or got another authentication,
//                 during a call. Learn forbids both; another binding, and the
//                 later calls, are right all the same
//   leak.*        a call that fails leaves no memory and no handle behind
//
// Native run 52106714478 (D1417): every call failed with RPC_X_BAD_STUB_DATA for
// the sizes that m11_rpc.c's formats lacked, so only what needs no call that
// succeeds is confirmed: stop.listen-returns-then, stop.listen-again-at-once,
// binding.no-connection-of-another and leak.no-server. unregister.* ended with
// 0xC0000005 after its third check.
//
// Each check prints "check <id> pass|fail"; the program exits 1 if any failed.
#define main m11_rpc_main
#include "m11_rpc.c"
#undef main

__declspec(dllimport) void __stdcall RpcRaiseException(long);

static int failed;

static void verdict(const char *id, int ok) {
    printf("check %s %s\n", id, ok ? "pass" : "fail");
    fflush(stdout);
    failed += !ok;
}

// ---------------------------------------------------------------- the server

enum { HOLD = 1000, STOP = 2000, RAISE = 3000 };
static HANDLE entered, let_go;

/// Add, which waits for `let_go` if `a` is HOLD, with STOP stops the server
/// and takes its time to return, and with RAISE raises an exception.
static long __stdcall SlowAdd(RPC_BINDING_HANDLE h, long a, long b, long *sum) {
    if (a == HOLD) {
        SetEvent(entered);
        WaitForSingleObject(let_go, 10000);
    }
    if (a == STOP) {
        RpcMgmtStopServerListening(NULL);
        Sleep(300);
    }
    if (a == RAISE) RpcRaiseException(1234567);
    return Add(h, a, b, sum);
}

static char endpoint[80];

static long serve(const char *name, unsigned flags) {
    setup();
    MANAGERS20[0] = (void *)SlowAdd;
    entered = CreateEventA(NULL, FALSE, FALSE, NULL);
    let_go = CreateEventA(NULL, TRUE, FALSE, NULL);
    if (name) snprintf(endpoint, sizeof endpoint, "%s", name);
    else snprintf(endpoint, sizeof endpoint, "minwine-rpc-threads-%lu", GetCurrentProcessId());
    long r = RpcServerUseProtseqEpA((unsigned char *)"ncalrpc", 10, (unsigned char *)endpoint, NULL);
    return r ? r : RpcServerRegisterIf2(&server20, NULL, NULL, flags, 20, (unsigned)-1, NULL);
}

// ---------------------------------------------------------------- the client

static RPC_BINDING_HANDLE bind_to(const char *name) {
    char text[120];
    RPC_BINDING_HANDLE h = NULL;
    snprintf(text, sizeof text, "ncalrpc:[%s]", name);
    RpcBindingFromStringBindingA((unsigned char *)text, &h);
    return h;
}

/// Add over `h`: 0 if the answer was right, else the exception, or -1.
static long add(RPC_BINDING_HANDLE h, long a) {
    long sum = 0, r = 0, e = 0;
    __try {
        r = (long)NdrClientCall2(&cdesc20, AT20(0), h, a, 2L, &sum);
    } __except (e = (long)GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        return e;
    }
    return r == 7 && sum == a + 2 ? 0 : -1;
}

/// The authentication level that the server saw, or -1.
static long level_of(RPC_BINDING_HANDLE h) {
    long level = -1, same = 0, r = -1;
    __try {
        r = (long)NdrClientCall2(&cdesc20, AT20(192), h, &level, &same);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return r == 0 ? level : -1;
}

static DWORD __stdcall held_call(void *h) {
    return (DWORD)add(h, HOLD);
}

static HANDLE spawn(LPTHREAD_START_ROUTINE f, void *arg) {
    return CreateThread(NULL, 0, f, arg, 0, NULL);
}

/// Whether the thread is still running after `ms`.
static int still(HANDLE t, DWORD ms) {
    return WaitForSingleObject(t, ms) == WAIT_TIMEOUT;
}

static long result(HANDLE t) {
    DWORD r = (DWORD)-2;
    if (!still(t, 5000)) GetExitCodeThread(t, &r);
    return (long)r;
}

static void until_listening(int on) {
    for (int i = 0; i < 500 && (RpcMgmtIsServerListening(NULL) == 0) != on; i++) Sleep(10);
}

// ---------------------------------------------------------------- the groups

static void stop_group(void) {
    serve(NULL, 0);
    RPC_BINDING_HANDLE h = bind_to(endpoint);
    HANDLE listening = spawn(listen_blocking, NULL);
    until_listening(1);
    HANDLE call = spawn(held_call, h);
    WaitForSingleObject(entered, 5000);
    RpcMgmtStopServerListening(NULL);
    verdict("stop.listen-waits-for-the-call", still(listening, 300));
    SetEvent(let_go);
    verdict("stop.the-call-completes", result(call) == 0);
    verdict("stop.listen-returns-then", result(listening) == 0);

    // The same with RpcMgmtWaitServerListen, called after the stop.
    ResetEvent(let_go);
    RpcServerListen(1, 20, 1);
    call = spawn(held_call, h);
    WaitForSingleObject(entered, 5000);
    RpcMgmtStopServerListening(NULL);
    HANDLE waiting = spawn((LPTHREAD_START_ROUTINE)(void *)RpcMgmtWaitServerListen, NULL);
    verdict("stop.wait-waits-for-the-call", still(waiting, 300));
    HANDLE second = spawn((LPTHREAD_START_ROUTINE)(void *)RpcMgmtWaitServerListen, NULL);
    verdict("stop.one-thread-waits", result(second) == 1713 /* RPC_S_ALREADY_LISTENING */);
    SetEvent(let_go);
    verdict("stop.wait-returns-then", result(waiting) == 0 && result(call) == 0);

    // A server that listens again at once: who waited for the stop returns.
    int back = 0;
    for (int i = 0; i < 50; i++) {
        listening = spawn(listen_blocking, NULL);
        until_listening(1);
        RpcMgmtStopServerListening(NULL);
        RpcServerListen(1, 20, 1);
        int returned = !still(listening, 1000);
        back += returned;
        RpcMgmtStopServerListening(NULL);
        if (!returned) WaitForSingleObject(listening, 1000);
        CloseHandle(listening);
        if (!returned) break;
    }
    verdict("stop.listen-again-at-once", back == 50);
}

static DWORD __stdcall unregister_waiting(void *spec) {
    return (DWORD)RpcServerUnregisterIf(spec, NULL, 1);
}

static DWORD __stdcall is_listening(void *p) {
    (void)p;
    return (DWORD)RpcMgmtIsServerListening(NULL);
}

static void unregister_group(void) {
    serve(NULL, 0);
    RpcServerListen(1, 20, 1);
    RPC_BINDING_HANDLE h = bind_to(endpoint);
    HANDLE call = spawn(held_call, h);
    WaitForSingleObject(entered, 5000);
    HANDLE t = spawn(unregister_waiting, &server20);
    verdict("unregister.waits-for-the-call", still(t, 300));
    verdict("unregister.no-new-calls", add(h, 1) == 1717);
    SetEvent(let_go);
    verdict("unregister.returns-then", result(call) == 0 && result(t) == 0);

    RpcServerRegisterIf2(&server20, NULL, NULL, 1 /* RPC_IF_AUTOLISTEN */, 20, (unsigned)-1, NULL);
    RpcServerRegisterIf2(&server64, NULL, NULL, 0, 20, (unsigned)-1, NULL);
    verdict("unregister.all", RpcServerUnregisterIf(NULL, NULL, 0) == 0);
    verdict("unregister.all-leaves-auto-listen", RpcServerUnregisterIf(&server20, NULL, 0) == 0);
    verdict("unregister.all-took-the-other", RpcServerUnregisterIf(&server64, NULL, 0) == 1717);

    int raised = 0;
    RpcServerRegisterIf2(&server20, NULL, NULL, 0, 20, (unsigned)-1, NULL);
    __try {
        RpcServerUnregisterIf((void *)8, NULL, 0);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        raised = 1;
    }
    printf("observe bad-pointer raised %d\n", raised);
    fflush(stdout);
    verdict("unregister.others-go-on", result(spawn(is_listening, NULL)) == 0);
}

static LONG lost;

static volatile LONG busy = 1;

static DWORD __stdcall keep_busy(void *p) {
    (void)p;
    while (busy) YieldProcessor();
    return 0;
}

static DWORD __stdcall come_and_go(void *times) {
    for (int i = 0; i < (int)(INT_PTR)times; i++) {
        RPC_BINDING_HANDLE h = bind_to(endpoint);
        if (add(h, i) != 0) InterlockedIncrement(&lost);
        RpcBindingFree(&h);
    }
    return 0;
}

static void connect_group(void) {
    serve(NULL, 0);
    RpcServerListen(1, 20, 1);
    HANDLE t[4];
    for (int i = 0; i < 4; i++) t[i] = spawn(come_and_go, (void *)100);
    WaitForMultipleObjects(4, t, TRUE, 10000);
    // One client alone, on a busy machine: for a moment no other connection
    // keeps the endpoint there.
    for (int i = 0; i < 8; i++) spawn(keep_busy, NULL);
    WaitForSingleObject(spawn(come_and_go, (void *)300), 12000);
    busy = 0;
    printf("observe calls lost: %s\n", lost ? "some" : "none");
    verdict("connect.always", lost == 0);
}

static void binding_group(void) {
    serve(NULL, 0);
    RpcServerListen(1, 20, 1);
    // Freed during its call, and its address given to a binding to nobody.
    RPC_BINDING_HANDLE h = bind_to(endpoint), was = h, other[64];
    HANDLE call = spawn(held_call, h);
    WaitForSingleObject(entered, 5000);
    RpcBindingFree(&h);
    int same = -1;
    for (int i = 0; i < 64; i++) {
        other[i] = bind_to("minwine-rpc-nobody");
        if (other[i] == was) same = i;
    }
    printf("observe address given again: %s\n", same >= 0 ? "yes" : "no");
    SetEvent(let_go);
    result(call);
    int nobody = 1;
    for (int i = 0; i < 64; i++) nobody &= add(other[i], 1) == 1722;
    verdict("binding.no-connection-of-another", nobody);

    // Another authentication during the call.
    ResetEvent(let_go);
    h = bind_to(endpoint);
    call = spawn(held_call, h);
    WaitForSingleObject(entered, 5000);
    long set = RpcBindingSetAuthInfoExA(h, NULL, 6, 10, NULL, 0, NULL);
    SetEvent(let_go);
    verdict("binding.auth-call-completes", set == 0 && result(call) == 0);
    verdict("binding.auth-of-later-calls", level_of(h) == 6);
}

/// The busy blocks of the process heap.
static long blocks(void) {
    PROCESS_HEAP_ENTRY e;
    long n = 0;
    HANDLE heap = GetProcessHeap();
    e.lpData = NULL;
    HeapLock(heap);
    while (HeapWalk(heap, &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    HeapUnlock(heap);
    return n;
}

static long handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return (long)n;
}

static void leak_group(void) {
    serve(NULL, 0);
    RpcServerListen(1, 20, 1);
    RPC_BINDING_HANDLE h = bind_to(endpoint), none = bind_to("minwine-rpc-nobody");
    // Once first, for what is made once.
    add(h, 1), add(none, 1), add(h, RAISE);
    long b = blocks(), k = handles();
    for (int i = 0; i < 200; i++) add(none, 1);
    printf("observe blocks after 200 calls to nobody: %s\n", blocks() - b < 50 ? "as before" : "more");
    verdict("leak.no-server", blocks() - b < 50 && handles() - k < 20);
    b = blocks(), k = handles();
    int raised = 0;
    for (int i = 0; i < 200; i++) raised += add(h, RAISE) == 1234567;
    printf("observe blocks after 200 calls that raised: %s\n", blocks() - b < 50 ? "as before" : "more");
    verdict("leak.server-exception", raised == 200 && blocks() - b < 50 && handles() - k < 20);
}

// ---------------------------------------------------------------- the processes

static HANDLE self(const char *what, const char *arg) {
    char exe[MAX_PATH], cmd[MAX_PATH + 200];
    STARTUPINFOA si = {.cb = sizeof si, .dwFlags = STARTF_USESTDHANDLES};
    PROCESS_INFORMATION pi;
    GetModuleFileNameA(NULL, exe, sizeof exe);
    snprintf(cmd, sizeof cmd, "\"%s\" %s %s", exe, what, arg);
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    if (!CreateProcessA(exe, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return NULL;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

static void hello_group(void) {
    setup();
    int right = 0;
    for (int i = 0; i < 3; i++) {
        char name[80];
        snprintf(name, sizeof name, "minwine-rpc-hello-%lu-%d", GetCurrentProcessId(), i);
        HANDLE p = self("hello-server", name);
        RPC_BINDING_HANDLE h = bind_to(name);
        for (int n = 0; n < 1000 && RpcMgmtIsServerListening(h) != 0; n++) Sleep(10);
        long r = add(h, STOP);
        if (r) printf("observe the call that stops the server: %ld\n", r);
        right += r == 0;
        RpcBindingFree(&h);
        WaitForSingleObject(p, 5000);
    }
    verdict("hello.reply-before-the-end", right == 3);
}

static const struct {
    const char *name;
    void (*run)(void);
} GROUPS[] = {{"hello", hello_group},     {"stop", stop_group},       {"unregister", unregister_group},
              {"connect", connect_group}, {"binding", binding_group}, {"leak", leak_group}};

int main(int argc, char **argv) {
    if (argc > 2 && !strcmp(argv[1], "hello-server")) {
        serve(argv[2], 0);
        ExitProcess((UINT)RpcServerListen(1, 20, 0));
    }
    for (int i = 0; argc > 2 && i < 6; i++)
        if (!strcmp(argv[2], GROUPS[i].name)) {
            GROUPS[i].run();
            ExitProcess((UINT)failed);
        }
    for (int i = 0; i < 6; i++) {
        DWORD code = 99;
        HANDLE p = self("group", GROUPS[i].name);
        if (WaitForSingleObject(p, 25000) == WAIT_TIMEOUT) TerminateProcess(p, 98);
        WaitForSingleObject(p, 5000);
        GetExitCodeProcess(p, &code);
        if (code >= 98) printf("check %s.ends fail\n", GROUPS[i].name);
        failures += (int)code;
        CloseHandle(p);
    }
    printf("failures %d\n", failures);
    return failures != 0;
}
