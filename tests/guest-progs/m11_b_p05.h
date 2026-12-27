// What P05's programs share (D1300): m11_b_p02.h's checks and lookups, and
// more statuses. Prototypes are phnt's.
#ifndef M11_B_P05_H
#define M11_B_P05_H
#include "m11_b_p02.h"

#define E_MISALIGNED ((ST)0x80000002)
#define E_INFO_LENGTH ((ST)0xC0000004)
#define E_AV ((ST)0xC0000005)
#define E_DENIED ((ST)0xC0000022)
#define E_TYPE ((ST)0xC0000024)
#define E_NAME_INVALID ((ST)0xC0000033)
#define E_NAME_NOT_FOUND ((ST)0xC0000034)
#define E_COLLISION ((ST)0xC0000035)
#define E_PATH_NOT_FOUND ((ST)0xC000003A)
#define E_MANDATORY ((ST)0xC000005D)
#define E_LEVEL ((ST)0xC00000A5)
#define E_NOT_FOUND ((ST)0xC0000225)
#define E_DENY_ONLY ((ST)0xC00002B3)
#define S_NOT_ALL ((ST)0x00000106)
#define S_EXISTS ((ST)0x40000000)
#define STALE_HANDLE ((HANDLE)(ULONG_PTR)0x7770)

/// Every status a call must give, by the call's text.
#define WANT(call, want)                                                                                               \
    do {                                                                                                               \
        ST got_ = (call);                                                                                              \
        if (got_ != (want)) printf("status 0x%08lx, not 0x%08lx: ", (long)got_, (long)(want));                         \
        check(#call, got_ == (want));                                                                                  \
    } while (0)

/// The directory of the names this session's programs share, and `tail` behind
/// it. Run 51923981536 had no `\\Sessions\\1`: its programs ran in another session.
static __attribute__((unused)) const WCHAR *local_name(const WCHAR *tail) {
    static WCHAR names[16][128];
    static LONG next;
    WCHAR *name = names[InterlockedIncrement(&next) & 15];
    DWORD id = 0;
    ProcessIdToSessionId(GetCurrentProcessId(), &id);
    if (id) swprintf(name, 128, L"\\Sessions\\%lu\\BaseNamedObjects%ls", (unsigned long)id, tail);
    else swprintf(name, 128, L"\\BaseNamedObjects%ls", tail);
    return name;
}

/// `Nt` and `Zw` name one call.
static __attribute__((unused)) void twins(const char *const *names, int n) {
    for (int i = 0; i < n; i++) {
        char nt[80], zw[80];
        sprintf(nt, "Nt%s", names[i]);
        sprintf(zw, "Zw%s", names[i]);
        if (proc_of(nt) != proc_of(zw)) check(names[i], 0);
    }
    check("twins", 1);
}
#endif
