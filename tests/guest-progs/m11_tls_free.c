// level: crt
//
// M11 (D1216): TlsFree clears the slot in every thread, whatever became of
// the others: threads that another one ended, threads without
// DLL_THREAD_ATTACH, threads that start and end meanwhile, the slots in the
// TEB and the expansion slots. Self-checking (oracle = no); it checks the
// documented contract ("when the slot is allocated again, its values are
// zero"), except the lines marked "(rule)", which are what native run
// 51756426351 answered to NtSetInformationThread(ThreadZeroTlsCell) (D1216,
// D1252). m11_wow64_tls_free.c builds it for x86.
#include <stdio.h>
#include <windows.h>

#define LIMIT 30000
#define THREADS 6
#define SPINNERS 1200
#define ROUNDS 4000

typedef LONG NTSTATUS_T;
typedef NTSTATUS_T(NTAPI *SetThread)(HANDLE, ULONG, void *, ULONG);
typedef NTSTATUS_T(NTAPI *CreateEx)(HANDLE *, ACCESS_MASK, void *, HANDLE, void *, void *, ULONG, SIZE_T, SIZE_T,
                                    SIZE_T, void *);

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

static void check_status(const char *what, NTSTATUS_T got, NTSTATUS_T want) {
    if (got != want)
        printf("got %08lx\n", (unsigned long)got);
    check(what, got == want);
}

// ------------------------------------------------ threads that were ended

static DWORD ended_low, ended_high;
static volatile LONG spinning;

static DWORD WINAPI spin(void *arg) {
    TlsSetValue(ended_low, arg);
    if ((ULONG_PTR)arg & 2)
        TlsSetValue(ended_high, arg);
    InterlockedIncrement(&spinning);
    for (;;)
        YieldProcessor();
}

static void ended_threads(void) {
    int made = 1, freed = 1;
    for (int i = 0; i < SPINNERS && made && freed; i++) {
        LONG n = spinning;
        HANDLE t = CreateThread(NULL, 0, spin, (void *)(ULONG_PTR)(i + 1), 0, NULL);
        if (!t) {
            made = 0;
            break;
        }
        while (spinning == n)
            Sleep(0);
        TerminateThread(t, 1);
        made = WaitForSingleObject(t, LIMIT) == WAIT_OBJECT_0;
        CloseHandle(t);
        if (i % 50 == 49) {
            DWORD x = TlsAlloc();
            freed = x != TLS_OUT_OF_INDEXES && TlsFree(x);
        }
    }
    check("threads are started and ended", made);
    check("TlsAlloc and TlsFree after threads were ended", freed);
}

// ------------------------------------------------ values of other threads

static DWORD low, high;
static HANDLE go[THREADS], done[THREADS];
static volatile LONG stale;

static DWORD WINAPI holder(void *arg) {
    int i = (int)(ULONG_PTR)arg;
    TlsSetValue(low, (void *)(ULONG_PTR)(0x100 + i));
    // Half of them have no expansion slots.
    if (i % 2)
        TlsSetValue(high, (void *)(ULONG_PTR)(0x200 + i));
    SetEvent(done[i]);
    WaitForSingleObject(go[i], LIMIT);
    if (TlsGetValue(low) || TlsGetValue(high))
        InterlockedIncrement(&stale);
    return 0;
}

static void other_threads(CreateEx create_ex) {
    HANDLE t[THREADS];
    int ready = 1;
    for (int i = 0; i < THREADS; i++) {
        go[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
        done[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
        // The last two run without DLL_THREAD_ATTACH.
        if (i >= THREADS - 2) {
            t[i] = NULL;
            create_ex(&t[i], THREAD_ALL_ACCESS, NULL, GetCurrentProcess(), (void *)holder, (void *)(ULONG_PTR)i, 2, 0,
                      0, 0, NULL);
        } else {
            t[i] = CreateThread(NULL, 0, holder, (void *)(ULONG_PTR)i, 0, NULL);
        }
        ready = ready && t[i] && WaitForSingleObject(done[i], LIMIT) == WAIT_OBJECT_0;
    }
    check("threads hold values", ready);
    TlsSetValue(low, (void *)1);
    TlsSetValue(high, (void *)2);
    DWORD a = low, b = high;
    check("both slots are freed", TlsFree(a) && TlsFree(b));
    check("a freed slot cannot be freed", !TlsFree(a) && GetLastError() == ERROR_INVALID_PARAMETER);
    low = TlsAlloc();
    high = TlsAlloc();
    check("the same slots come back", low == a && high == b);
    check("they are empty in this thread", !TlsGetValue(low) && !TlsGetValue(high));
    for (int i = 0; i < THREADS; i++)
        SetEvent(go[i]);
    for (int i = 0; i < THREADS; i++) {
        ready = ready && WaitForSingleObject(t[i], LIMIT) == WAIT_OBJECT_0;
        CloseHandle(t[i]);
        CloseHandle(go[i]);
        CloseHandle(done[i]);
    }
    check("they are empty in every other thread", ready && !stale);
}

// ------------------------------------------------ many at once

static volatile LONG bad_start, lost, failed, stop;

static DWORD WINAPI churn(void *arg) {
    for (int i = 0; i < ROUNDS; i++) {
        DWORD x = TlsAlloc();
        if (x == TLS_OUT_OF_INDEXES) {
            InterlockedIncrement(&failed);
            break;
        }
        void *v = (char *)arg + i + 1;
        if (TlsGetValue(x))
            InterlockedIncrement(&bad_start);
        TlsSetValue(x, v);
        for (int k = 0; k < i % 64; k++)
            YieldProcessor();
        // The slot is this thread's: another one's TlsFree must not clear it.
        if (TlsGetValue(x) != v)
            InterlockedIncrement(&lost);
        if (!TlsFree(x))
            InterlockedIncrement(&failed);
    }
    return 0;
}

// A thread that gets expansion slots and gives them back as it ends.
static DWORD WINAPI brief(void *arg) {
    return !TlsSetValue(high, arg) || TlsGetValue(high) != arg;
}

static DWORD WINAPI starter(void *arg) {
    (void)arg;
    while (!stop) {
        DWORD code = 1;
        HANDLE t = CreateThread(NULL, 0, brief, (void *)3, 0, NULL);
        if (!t || WaitForSingleObject(t, LIMIT) || !GetExitCodeThread(t, &code) || code)
            InterlockedIncrement(&failed);
        CloseHandle(t);
    }
    return 0;
}

static void at_once(void) {
    HANDLE t[4], s[2];
    stop = 0;
    for (int i = 0; i < 2; i++)
        s[i] = CreateThread(NULL, 0, starter, NULL, 0, NULL);
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(NULL, 0, churn, (void *)(ULONG_PTR)((i + 1) << 20), 0, NULL);
    int over = WaitForMultipleObjects(4, t, TRUE, 3 * LIMIT) == WAIT_OBJECT_0;
    stop = 1;
    over = over && WaitForMultipleObjects(2, s, TRUE, LIMIT) == WAIT_OBJECT_0;
    for (int i = 0; i < 4; i++)
        CloseHandle(t[i]);
    for (int i = 0; i < 2; i++)
        CloseHandle(s[i]);
    check("threads allocate and free while others start and end", over && !failed);
    check("a new slot is empty", !bad_start);
    check("another thread's TlsFree clears no value set since", !lost);
}

// ------------------------------------------------ the system call

static DWORD WINAPI sleeper(void *arg) {
    return WaitForSingleObject(arg, LIMIT);
}

static void system_call(SetThread set) {
    const ULONG cls = 10; // ThreadZeroTlsCell
    ULONG cell = high, past = 64 + 1024, none = 0xFFFFFFFF;
    HANDLE me = GetCurrentThread();
    TlsSetValue(low, (void *)5);
    TlsSetValue(high, (void *)6);
    check_status("another length (rule)", set(me, cls, &cell, 8), (NTSTATUS_T)0xC0000004);
    check_status("no buffer (rule)", set(me, cls, NULL, 4), (NTSTATUS_T)0xC0000005);
    check_status("a cell past the last (rule)", set(me, cls, &past, 4), 0);
    check_status("no cell at all (rule)", set(me, cls, &none, 4), 0);
    HANDLE e = CreateEventA(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, sleeper, e, 0, NULL);
    check_status("another thread's handle (rule)", set(t, cls, &cell, 4), (NTSTATUS_T)0xC000000D);
    check_status("an event's handle", set(e, cls, &cell, 4), (NTSTATUS_T)0xC0000024);
    check("nothing was cleared", TlsGetValue(low) == (void *)5 && TlsGetValue(high) == (void *)6);
    SetEvent(e);
    WaitForSingleObject(t, LIMIT);
    CloseHandle(t);
    CloseHandle(e);
    check_status("a cell of this thread (rule)", set(me, cls, &cell, 4), 0);
    check("that cell alone is cleared (rule)", TlsGetValue(low) == (void *)5 && !TlsGetValue(high));
}

int main(void) {
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    SetThread set = (SetThread)(void *)GetProcAddress(nt, "NtSetInformationThread");
    CreateEx create_ex = (CreateEx)(void *)GetProcAddress(nt, "NtCreateThreadEx");
    // `low` is one of the TEB's 64 slots, `high` an expansion slot.
    low = TlsAlloc();
    do
        high = TlsAlloc();
    while (high < 70);
    check("a slot in the TEB and an expansion slot", low < 64 && high == 70);
    check("a slot out of range cannot be freed", !TlsFree(64 + 1024) && GetLastError() == ERROR_INVALID_PARAMETER);
    ended_low = low;
    ended_high = high;
    other_threads(create_ex);
    ended_threads();
    at_once();
    system_call(set);
    printf("%s\n", fails ? "FAILED" : "all ok");
    return fails != 0;
}
