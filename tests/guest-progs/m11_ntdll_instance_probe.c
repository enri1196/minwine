// level: crt
// cflags: -fms-extensions
//
// M11, D1427: what native run A32 (m11_ntdll_threads_follow_probe) left open about the
// actions that a thread pool callback asks for at its return: a mutex, a critical section
// and a DLL asked for twice, different ones together, and what CallbackMayRunLong answers
// when it is asked in other states. Each part is alone in its process. Prints answers, no
// addresses, ids or paths of the machine.
#include "m11_ntdll_parts.h"

/// What a call answers, or raises.
#define SEE(what, call)                                              \
    do {                                                             \
        volatile ULONG r_ = 0;                                       \
        CAUGHT(r_ = (ULONG)(call));                                  \
        DWORD was_ = raised;                                         \
        if (was_) printf("observe %s: raises %#lx\n", what, was_);   \
        else printf("observe %s: %#lx\n", what, r_);                 \
        fflush(stdout);                                              \
    } while (0)
#define NOTHING(what, call) SEE(what, ((call), 0))
#define TELL(...) (printf("observe " __VA_ARGS__), printf("\n"), fflush(stdout))

static HANDLE mutex[2], event_, semaphore;
static CRITICAL_SECTION section[2];

static void once(PTP_WORK_CALLBACK f, PTP_CALLBACK_ENVIRON e) {
    PTP_WORK w = CreateThreadpoolWork(f, NULL, e);
    SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, FALSE);
    Sleep(300);
}
/// Whether this thread can take the mutex: its last owner let it go.
static BOOL is_free(HANDLE m) { return WaitForSingleObject(m, 0) == WAIT_OBJECT_0; }

static void CALLBACK mutexes(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    WaitForSingleObject(mutex[0], 0), WaitForSingleObject(mutex[1], 0);
    NOTHING("ReleaseMutexWhenCallbackReturns", ReleaseMutexWhenCallbackReturns(i, mutex[0]));
    NOTHING("ReleaseMutexWhenCallbackReturns again", ReleaseMutexWhenCallbackReturns(i, mutex[1]));
}
static void mutex_twice(void) {
    mutex[0] = CreateMutexA(NULL, FALSE, NULL), mutex[1] = CreateMutexA(NULL, FALSE, NULL);
    once(mutexes, NULL);
    TELL("two mutexes: free %d, %d", is_free(mutex[0]), is_free(mutex[1]));
}
static void CALLBACK sections(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    EnterCriticalSection(&section[0]), EnterCriticalSection(&section[1]);
    NOTHING("LeaveCriticalSectionWhenCallbackReturns", LeaveCriticalSectionWhenCallbackReturns(i, &section[0]));
    NOTHING("LeaveCriticalSectionWhenCallbackReturns again", LeaveCriticalSectionWhenCallbackReturns(i, &section[1]));
}
static void section_twice(void) {
    InitializeCriticalSection(&section[0]), InitializeCriticalSection(&section[1]);
    once(sections, NULL);
    TELL("two critical sections: free %d, %d", TryEnterCriticalSection(&section[0]), TryEnterCriticalSection(&section[1]));
}
static void CALLBACK libraries(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    HMODULE one = LoadLibraryA("version.dll"), two = LoadLibraryA("winmm.dll");
    NOTHING("FreeLibraryWhenCallbackReturns", FreeLibraryWhenCallbackReturns(i, one));
    NOTHING("FreeLibraryWhenCallbackReturns again", FreeLibraryWhenCallbackReturns(i, two));
}
static void library_twice(void) {
    once(libraries, NULL);
    TELL("two libraries: loaded %d, %d", GetModuleHandleA("version.dll") != NULL, GetModuleHandleA("winmm.dll") != NULL);
}
static void CALLBACK together_(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    HMODULE one = LoadLibraryA("version.dll");
    WaitForSingleObject(mutex[0], 0), EnterCriticalSection(&section[0]);
    NOTHING("together, event", SetEventWhenCallbackReturns(i, event_));
    NOTHING("together, semaphore", ReleaseSemaphoreWhenCallbackReturns(i, semaphore, 2));
    NOTHING("together, mutex", ReleaseMutexWhenCallbackReturns(i, mutex[0]));
    NOTHING("together, section", LeaveCriticalSectionWhenCallbackReturns(i, &section[0]));
    NOTHING("together, library", FreeLibraryWhenCallbackReturns(i, one));
}
static void together(void) {
    event_ = event(TRUE), semaphore = CreateSemaphoreA(NULL, 0, 9, NULL), mutex[0] = CreateMutexA(NULL, FALSE, NULL);
    InitializeCriticalSection(&section[0]);
    once(together_, NULL);
    LONG before = 77;
    ReleaseSemaphore(semaphore, 1, &before);
    TELL("all of them: event %d, semaphore %ld, mutex %d, section %d, library loaded %d", ends(event_, 0), before, is_free(mutex[0]),
         TryEnterCriticalSection(&section[0]), GetModuleHandleA("version.dll") != NULL);
}
/// A handle that the action cannot use: does the callback's thread go on?
static volatile LONG count;
static void CALLBACK counted(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)i, (void)p, (void)w, InterlockedIncrement(&count); }
#define UNUSABLE(name, what, call)                                                                                               \
    static void CALLBACK name##_(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w; NOTHING(what, call); }        \
    static void name(void) { once(name##_, NULL), once(counted, NULL); TELL("%s: the next callback ran %ld", what, count); }
UNUSABLE(event_bad, "an event that is none", SetEventWhenCallbackReturns(i, (HANDLE)0x7778))
UNUSABLE(event_null, "no event", SetEventWhenCallbackReturns(i, NULL))
UNUSABLE(semaphore_full, "a full semaphore", ReleaseSemaphoreWhenCallbackReturns(i, CreateSemaphoreA(NULL, 1, 1, NULL), 1))
UNUSABLE(mutex_foreign, "a mutex of nobody", ReleaseMutexWhenCallbackReturns(i, CreateMutexA(NULL, FALSE, NULL)))
UNUSABLE(library_null, "no library", FreeLibraryWhenCallbackReturns(i, NULL))
UNUSABLE(section_null, "no critical section", LeaveCriticalSectionWhenCallbackReturns(i, NULL))

static void CALLBACK long_no_twice(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    SEE("a full pool, CallbackMayRunLong", CallbackMayRunLong(i));
    SEE("a full pool, CallbackMayRunLong again", CallbackMayRunLong(i));
}
static void run_long_full(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    PTP_POOL pool = CreateThreadpool(NULL);
    SetThreadpoolCallbackPool(&e, pool), SetThreadpoolThreadMaximum(pool, 1);
    once(long_no_twice, &e);
}
static void CALLBACK long_after(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) {
    (void)p, (void)w;
    NOTHING("DisassociateCurrentThreadFromCallback", DisassociateCurrentThreadFromCallback(i));
    SEE("CallbackMayRunLong after it", CallbackMayRunLong(i));
    NOTHING("SetEventWhenCallbackReturns after it", SetEventWhenCallbackReturns(i, event_));
}
static void left(void) { event_ = event(TRUE), once(long_after, NULL); TELL("the event is set %d", ends(event_, 0)); }
static void CALLBACK long_told(PTP_CALLBACK_INSTANCE i, void *p, PTP_WORK w) { (void)p, (void)w; SEE("CallbackMayRunLong, said by the environment", CallbackMayRunLong(i)); }
static void run_long_told(void) {
    TP_CALLBACK_ENVIRON e;
    InitializeThreadpoolEnvironment(&e);
    SetThreadpoolCallbackRunsLong(&e), once(long_told, &e);
}

int main(int argc, char **argv) {
#define P(f) {#f, f, FALSE}
    static const Part parts[] = {
        P(mutex_twice), P(section_twice), P(library_twice), P(together), P(event_bad), P(event_null), P(semaphore_full),
        P(mutex_foreign), P(library_null), P(section_null), P(run_long_full), P(left), P(run_long_told),
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
