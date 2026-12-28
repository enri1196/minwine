// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// What a handle of a user-specific registry key does with a key that it lacks (D1467): a write
// makes it, the handle reads it from then on, and two threads that write at once leave no key
// open. Checked by the program itself (D49): each line is `label: ok` or `label: FAIL`, and the
// exit code says whether one failed.
#include "m11_shlwapi_ask.h"

static int fails;
#define KEY L"Software\\m11-shlwapi-new-key"

static void check(const char *what, long wrong) {
    if (wrong) printf("%s: FAIL (%ld)\n", what, wrong);
    else printf("%s: ok\n", what);
    fails += wrong != 0;
}

static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

/// The root that the handle is made with, the one that it lacks, and the flags of a query
/// that reads the second.
static const struct {
    const char *what, *lost;
    DWORD has, lacks, reads;
} roots[] = {
    {"a write makes the machine's key", "two that make the machine's key", SHREGSET_FORCE_HKCU, SHREGSET_FORCE_HKLM, SHREGENUM_HKLM},
    {"a write makes the user's key", "two that make the user's key", SHREGSET_FORCE_HKLM, SHREGSET_FORCE_HKCU, SHREGENUM_HKCU},
};

/// Windows opens the key that a write makes with these, and refuses the write itself without the
/// right to set a value (run C47); minwine has it work.
#define RIGHTS (KEY_READ | KEY_SET_VALUE)

static HUSKEY shared;
static DWORD lacks;
static volatile LONG turn, done;

static LONG write_one(void) {
    F(LONG, SHRegWriteUSValueW, (HUSKEY, LPCWSTR, DWORD, void *, DWORD, DWORD));
    return pSHRegWriteUSValueW(shared, L"v", REG_SZ, L"x", 4, lacks);
}

static DWORD WINAPI second(void *data) {
    (void)data;
    for (LONG at = 0;;) {
        while (turn == at) YieldProcessor();
        at = turn;
        if (at < 0) return 0;
        write_one();
        InterlockedIncrement(&done);
    }
}

static void clean(void) {
    RegDeleteKeyW(HKEY_LOCAL_MACHINE, KEY);
    RegDeleteKeyW(HKEY_CURRENT_USER, KEY);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    shl = LoadLibraryW(L"shlwapi.dll");
    F(LONG, SHRegCreateUSKeyW, (LPCWSTR, REGSAM, HUSKEY, HUSKEY *, DWORD));
    F(LONG, SHRegCloseUSKey, (HUSKEY));
    F(LONG, SHRegQueryInfoUSKeyW, (HUSKEY, DWORD *, DWORD *, DWORD *, DWORD *, DWORD));
    HANDLE t = CreateThread(NULL, 0, second, NULL, 0, NULL);
    for (int r = 0; r < 2; r++) {
        lacks = roots[r].lacks;
        clean();
        DWORD values = 77;
        LONG made = pSHRegCreateUSKeyW(KEY, RIGHTS, NULL, &shared, roots[r].has);
        LONG before = made ? made : pSHRegQueryInfoUSKeyW(shared, NULL, NULL, &values, NULL, roots[r].reads);
        LONG written = made ? made : write_one();
        LONG after = made ? made : pSHRegQueryInfoUSKeyW(shared, NULL, NULL, &values, NULL, roots[r].reads);
        check(roots[r].what, before != ERROR_FILE_NOT_FOUND || written || after || values != 1);
        if (!made) pSHRegCloseUSKey(shared);

        DWORD had = handles();
        for (int i = 0; i < 2000 && !made; i++) {
            clean();
            made = pSHRegCreateUSKeyW(KEY, RIGHTS, NULL, &shared, roots[r].has);
            if (made) break;
            done = 0;
            InterlockedIncrement(&turn);
            write_one();
            while (!done) YieldProcessor();
            pSHRegCloseUSKey(shared);
        }
        DWORD has = handles();
        check(roots[r].lost, made ? -1 : has > had + 5 ? (long)(has - had) : 0);
    }
    turn = -1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    clean();
    printf("failures: %d\n", fails);
    return fails != 0;
}
