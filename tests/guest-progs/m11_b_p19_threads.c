// level: crt
//
// M11 (D1329): msvcrt's threads, signals and exception filter
// (tests/conformance/m11_b_p19_threads). The scenarios are written from
// Microsoft Learn's pages "_beginthread, _beginthreadex", "_endthread,
// _endthreadex", "signal", "raise", "_XcptFilter" and "_set_error_mode", not
// from another implementation's tests. The program starts only itself, for
// the ways a process ends.
//
//   thread.* _beginthread and _beginthreadex: the argument, the exit code,
//            which end closes the handle, errno kept by each thread
//   signal.* handlers: called once, SIG_IGN, SIGFPE's code, errors
//   nested.* raise inside a handler of a fault: _pxcptinfoptrs (known only
//            from Wine)
//   filter.* _XcptFilter around a fault, a division and a code without signal
//   end.*    a child's exit code after raise and abort
#include <windows.h>
#define FUNCTIONS \
    X(int *, _errno, (void)) X(uintptr_t, _beginthread, (void(__cdecl *)(void *), unsigned, void *)) \
    X(uintptr_t, _beginthreadex, (void *, unsigned, unsigned(__stdcall *)(void *), void *, unsigned, unsigned *)) \
    X(void, _endthread, (void)) X(void, _endthreadex, (unsigned)) X(unsigned long, __threadid, (void)) \
    X(uintptr_t, __threadhandle, (void)) X(int, _getpid, (void)) X(void, _sleep, (unsigned long)) \
    X(void, _seterrormode, (int)) X(int, _set_error_mode, (int)) \
    X(handler, signal, (int, handler)) X(int, raise, (int)) X(int, _XcptFilter, (unsigned long, EXCEPTION_POINTERS *)) \
    X(int, __CppXcptFilter, (unsigned long, EXCEPTION_POINTERS *)) X(void **, __pxcptinfoptrs, (void)) \
    X(int *, __fpecode, (void)) X(void, abort, (void)) X(int, _purecall, (void))
#include <errno.h>
#include <float.h>
#include <signal.h>
#include <stdint.h>
typedef void(__cdecl *handler)(int);
#include "m11_b_p19.h"

static HANDLE ready, go;
static int seen, thread_errno;
static unsigned long seen_id;

static void __cdecl plain(void *arg) {
    seen = *(int *)arg;
    seen_id = p___threadid();
    *p__errno() = 77;
    thread_errno = *p__errno();
    SetEvent(ready);
    WaitForSingleObject(go, 20000);
    if (seen == 2) p__endthread();
    if (seen == 3) p__endthreadex(5);
}

static unsigned __stdcall extended(void *arg) {
    seen = *(int *)arg;
    seen_id = p___threadid();
    if (seen == 11) p__endthreadex(41);
    return 40;
}

// Whether `h` still names an open handle.
static int open_handle(HANDLE h) {
    DWORD flags;
    return GetHandleInformation(h, &flags) != 0;
}

static void threads(void) {
    static const char *names[] = {"thread.return", "thread.endthread", "thread.endthreadex"};
    ready = CreateEventW(0, FALSE, FALSE, 0);
    go = CreateEventW(0, FALSE, FALSE, 0);
    *p__errno() = 5;
    for (int i = 1; i <= 3; i++) {
        int arg = i;
        DWORD code = 0;
        HANDLE mine = 0, h = (HANDLE)p__beginthread(plain, 0, &arg);
        yes(names[i - 1], h != INVALID_HANDLE_VALUE && h != 0);
        check("thread.ran", WaitForSingleObject(ready, 20000), WAIT_OBJECT_0);
        check("thread.argument", seen, i);
        yes("thread.id", seen_id == GetThreadId(h) && seen_id != GetCurrentThreadId());
        // A handle of our own outlives the runtime's.
        yes("thread.duplicate", DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &mine, 0, FALSE, DUPLICATE_SAME_ACCESS));
        SetEvent(go);
        check("thread.ended", WaitForSingleObject(mine, 20000), WAIT_OBJECT_0);
        GetExitCodeThread(mine, &code);
        check("thread.code", code, i == 3 ? 5 : 0);
        int open = open_handle(h);
        check("thread.handle-open", open, i == 3);
        if (open) CloseHandle(h);
        CloseHandle(mine);
    }
    check("thread.errno-there", thread_errno, 77);
    check("thread.errno-here", *p__errno(), 5);
    for (int i = 10; i <= 11; i++) {
        int arg = i;
        unsigned id = 0;
        DWORD code = 0;
        HANDLE h = (HANDLE)p__beginthreadex(0, 0, extended, &arg, CREATE_SUSPENDED, &id);
        yes("thread.ex", h != 0);
        check("thread.ex-waits", WaitForSingleObject(h, 20), WAIT_TIMEOUT);
        ResumeThread(h);
        check("thread.ex-ended", WaitForSingleObject(h, 20000), WAIT_OBJECT_0);
        GetExitCodeThread(h, &code);
        check("thread.ex-code", code, i + 30);
        yes("thread.ex-id", id == seen_id && seen == i);
        yes("thread.ex-handle-open", CloseHandle(h));
    }
    ERR("thread.null", (intptr_t)p__beginthread(0, 0, 0), -1, EINVAL);
    ERR("thread.ex-null", p__beginthreadex(0, 0, 0, 0, 0, 0), (uintptr_t)-1, EINVAL); // run 52106714478
    yes("thread.current", p___threadid() == GetCurrentThreadId() && (HANDLE)p___threadhandle() == GetCurrentThread());
    yes("thread.process", (DWORD)p__getpid() == GetCurrentProcessId());
    ULONGLONG before = GetTickCount64();
    p__sleep(60);
    yes("thread.sleep", GetTickCount64() - before >= 45);
}

static int got_signal, got_code, got_calls;
static void *got_pointers;
static void __cdecl one(int sig) {
    got_signal = sig;
    got_calls++;
    got_pointers = *p___pxcptinfoptrs();
}
static void __cdecl two(int sig, int code) {
    got_code = code;
    one(sig);
}

static void signals(void) {
    yes("signal.default", p_signal(SIGTERM, one) == SIG_DFL);
    check("signal.raise", p_raise(SIGTERM), 0);
    check("signal.number", got_signal, SIGTERM);
    yes("signal.pointers", got_pointers == 0);
    yes("signal.reset", p_signal(SIGTERM, SIG_IGN) == SIG_DFL);
    check("signal.ignored", p_raise(SIGTERM), 0);
    yes("signal.previous", p_signal(SIGTERM, SIG_DFL) == SIG_IGN);
    p_signal(SIGFPE, (handler)two);
    check("signal.fpe", p_raise(SIGFPE), 0);
    check("signal.fpe-code", got_code, _FPE_EXPLICITGEN);
    check("signal.calls", got_calls, 2);
    ERR("signal.unknown", p_signal(77, one) == SIG_ERR, 1, 0); // run 52106714478
    ERR("signal.raise-unknown", p_raise(77), -1, EINVAL);
}

static void *nested_pointers[2];
static int nested_signal;
static void __cdecl nested(int sig) {
    nested_pointers[0] = *p___pxcptinfoptrs();
    p_signal(nested_signal, one);
    p_raise(nested_signal);
    nested_pointers[1] = *p___pxcptinfoptrs();
}

static int filtered(unsigned long code, int (*filter)(unsigned long, EXCEPTION_POINTERS *), EXCEPTION_POINTERS *info) {
    return filter(code, info);
}

static void filter(void) {
    EXCEPTION_RECORD record = {0};
    CONTEXT context = {0};
    EXCEPTION_POINTERS info = {&record, &context};
    record.ExceptionCode = EXCEPTION_ACCESS_VIOLATION;
    check("filter.default", filtered(EXCEPTION_ACCESS_VIOLATION, p__XcptFilter, &info), EXCEPTION_CONTINUE_SEARCH);
    p_signal(SIGSEGV, one);
    got_pointers = 0;
    check("filter.segv", filtered(EXCEPTION_ACCESS_VIOLATION, p__XcptFilter, &info), EXCEPTION_CONTINUE_EXECUTION);
    check("filter.segv-signal", got_signal, SIGSEGV);
    yes("filter.segv-pointers", got_pointers == &info);
    yes("filter.pointers-after", *p___pxcptinfoptrs() == 0);
    yes("filter.segv-reset", p_signal(SIGSEGV, SIG_DFL) == SIG_DFL);
    // A raised signal has no exception, even while another signal has one.
    static const int raised[] = {SIGFPE, SIGILL, SIGTERM};
    for (int i = 0; i < 3; i++) {
        nested_signal = raised[i];
        p_signal(SIGSEGV, nested);
        filtered(EXCEPTION_ACCESS_VIOLATION, p__XcptFilter, &info);
        check("nested.signal", got_signal, raised[i]);
        yes("nested.pointers", got_pointers == (raised[i] == SIGTERM ? &info : 0));
        yes("nested.around", nested_pointers[0] == &info && nested_pointers[1] == &info);
    }
    p_signal(SIGILL, SIG_IGN);
    check("filter.ignored", filtered(EXCEPTION_ILLEGAL_INSTRUCTION, p__XcptFilter, &info), EXCEPTION_CONTINUE_EXECUTION);
    static const struct {
        DWORD exception;
        int code;
    } floats[] = {{EXCEPTION_FLT_DIVIDE_BY_ZERO, _FPE_ZERODIVIDE}, {EXCEPTION_FLT_OVERFLOW, _FPE_OVERFLOW},
                  {EXCEPTION_FLT_UNDERFLOW, _FPE_UNDERFLOW}, {EXCEPTION_FLT_INVALID_OPERATION, _FPE_INVALID},
                  {EXCEPTION_FLT_INEXACT_RESULT, _FPE_INEXACT}, {EXCEPTION_FLT_DENORMAL_OPERAND, _FPE_DENORMAL}};
    for (int i = 0; i < 6; i++) {
        p_signal(SIGFPE, (handler)two);
        filtered(floats[i].exception, p__XcptFilter, &info);
        check("filter.float-code", got_code, floats[i].code);
    }
    check("filter.no-signal", filtered(0xE0001234, p__XcptFilter, &info), EXCEPTION_CONTINUE_SEARCH);
    p_signal(SIGSEGV, one);
    check("filter.cpp-other", filtered(EXCEPTION_ACCESS_VIOLATION, p___CppXcptFilter, &info), EXCEPTION_CONTINUE_SEARCH);
    p_signal(SIGSEGV, SIG_DFL);
    check("filter.cpp", filtered(0xE06D7363, p___CppXcptFilter, &info), EXCEPTION_CONTINUE_SEARCH);
    check("mode.previous", p__set_error_mode(1), 0);
    check("mode.report", p__set_error_mode(3), 1);
    ERR("mode.bad", p__set_error_mode(9), -1, EINVAL);
    p__seterrormode(SEM_FAILCRITICALERRORS);
    check("mode.system", GetErrorMode(), SEM_FAILCRITICALERRORS);
}

static void __cdecl on_abort(int sig) {
    ExitProcess(sig == SIGABRT ? 61 : 62);
}

static int child(const char *what) {
    if (!strcmp(what, "term")) p_raise(SIGTERM);
    if (!strcmp(what, "abort")) p_abort();
    if (!strcmp(what, "pure")) p__purecall();
    if (!strcmp(what, "handler")) {
        p_signal(SIGABRT, on_abort);
        p_abort();
    }
    return 9;
}

static void ends(void) {
    static const struct {
        const char *what, *name;
        unsigned code;
    } ends[] = {{"term", "end.raise", 3}, {"abort", "end.abort", 3}, {"pure", "end.purecall", 0xC0000002}, {"handler", "end.handler", 61}};
    for (int i = 0; i < 4; i++) {
        char line[MAX_PATH + 32], path[MAX_PATH];
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi = {0};
        DWORD code = 0;
        GetModuleFileNameA(0, path, MAX_PATH);
        sprintf(line, "\"%s\" %s", path, ends[i].what);
        if (CreateProcessA(path, line, 0, 0, FALSE, 0, 0, 0, &si, &pi)) {
            WaitForSingleObject(pi.hProcess, 20000);
            GetExitCodeProcess(pi.hProcess, &code);
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
        }
        check(ends[i].name, code, ends[i].code);
    }
}

int main(int argc, char **argv) {
    load();
    if (argc > 1) return child(argv[1]);
    threads();
    signals();
    filter();
    ends();
    return done();
}
