// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D791): PEB.LoaderLock, which God of War's and God of War
// Ragnarok's crash client read to learn whether the calling thread holds
// the loader lock: it compares the section's OwningThread with
// TEB.ClientId.UniqueThread.
//
//   check section       PEB.LoaderLock (PEB + 0x110) is not NULL
//   check held          inside LdrLockLoaderLock, OwningThread is the
//                       calling thread and RecursionCount is at least 1
//   check nested        a second LdrLockLoaderLock adds one to it
//   check released      after LdrUnlockLoaderLock, OwningThread is 0
//
// "observe" lines print the LockCount values D791 infers (-2 held with
// no waiter, -1 free) for a native run.
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.

#include "k32.h"

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

typedef LONG(NTAPI *lock_t)(ULONG, PULONG, PULONG_PTR);
typedef LONG(NTAPI *unlock_t)(ULONG, ULONG_PTR);

void entry(void) {
    BYTE *peb = (BYTE *)__readgsqword(0x60);
    RTL_CRITICAL_SECTION *cs = *(RTL_CRITICAL_SECTION **)(peb + 0x110);
    verify("section", cs != 0);
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    lock_t lock = (lock_t)GetProcAddress(ntdll, "LdrLockLoaderLock");
    unlock_t unlock = (unlock_t)GetProcAddress(ntdll, "LdrUnlockLoaderLock");
    verify("exports", lock && unlock);
    if (!cs || !lock || !unlock)
        ExitProcess(failures);
    DWORD me = GetCurrentThreadId();
    ULONG disposition = 0;
    ULONG_PTR cookie = 0, cookie2 = 0;
    verify("lock", lock(0, &disposition, &cookie) == 0);
    verify("  held", (DWORD)(ULONG_PTR)cs->OwningThread == me && cs->RecursionCount >= 1);
    LONG depth = cs->RecursionCount;
    show("observe lock-count-held", (unsigned long long)(ULONG)cs->LockCount);
    verify("lock again", lock(0, 0, &cookie2) == 0);
    verify("  nested", cs->RecursionCount == depth + 1 && (DWORD)(ULONG_PTR)cs->OwningThread == me);
    verify("unlock", unlock(0, cookie2) == 0 && unlock(0, cookie) == 0);
    verify("  released", cs->RecursionCount == depth - 1 || cs->OwningThread == 0);
    if (depth == 1) {
        verify("  free", cs->OwningThread == 0 && cs->RecursionCount == 0);
        show("observe lock-count-free", (unsigned long long)(ULONG)cs->LockCount);
    }
    ExitProcess(failures);
}
