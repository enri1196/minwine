// What P08's programs share (D1175): the checks' counting, and SIDs written
// out. Structures and prototypes are the SDK's.
#ifndef M11_B_P08_H
#define M11_B_P08_H
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <aclapi.h>
#include <sddl.h>

static int fails;

static __attribute__((unused)) void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

/// A rule Microsoft does not document: what this system answers, for a
/// native run to compare.
static __attribute__((unused)) void observe(const char *what, unsigned long long value) {
    printf("observe %s: 0x%llx\n", what, value);
}

static __attribute__((unused)) int failed_with(DWORD want) {
    DWORD have = GetLastError();
    return have == want || (printf("  error %lu, not %lu\n", have, want), 0);
}

/// Did `call` give FALSE with the last error `want`?
#define FAILS(call, want) (SetLastError(0xDEAD), !(call) && failed_with(want))

/// S-1-`authority`-..., with up to 6 sub-authorities.
typedef struct {
    BYTE revision, count, authority[6];
    DWORD sub[6];
} AnySid;

static __attribute__((unused)) AnySid sid_of(BYTE authority, BYTE count, DWORD a, DWORD b, DWORD c, DWORD d, DWORD e) {
    AnySid s = {1, count, {0, 0, 0, 0, 0, authority}, {a, b, c, d, e}};
    return s;
}

static __attribute__((unused)) DWORD last_rid(PSID sid) {
    AnySid *s = sid;
    return s && s->count ? s->sub[s->count - 1] : 0;
}

/// The descriptor of an SDDL text, which must be good.
static __attribute__((unused)) PSECURITY_DESCRIPTOR parse(const WCHAR *text) {
    PSECURITY_DESCRIPTOR sd = NULL;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(text, SDDL_REVISION_1, &sd, NULL)) {
        printf("parse %ls: FAIL %lu\n", text, GetLastError());
        fflush(stdout);
        ExitProcess(3);
    }
    return sd;
}

/// Allow symbolic links without the privilege (Learn's developer mode), or
/// (`allow` 0) put back what was there.
static __attribute__((unused)) void links_allowed(int allow) {
    static const WCHAR KEY[] = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock";
    static const WCHAR NAME[] = L"AllowDevelopmentWithoutDevLicense";
    static DWORD old, had;
    DWORD one = 1, n = sizeof old;
    if (allow) {
        had = RegGetValueW(HKEY_LOCAL_MACHINE, KEY, NAME, RRF_RT_REG_DWORD, NULL, &old, &n) == 0;
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, KEY, NAME, REG_DWORD, &one, sizeof one);
    } else if (had) {
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, KEY, NAME, REG_DWORD, &old, sizeof old);
    } else {
        RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, KEY, NAME);
    }
}

static __attribute__((unused)) int symbolic_link(const WCHAR *link, const WCHAR *target, DWORD flags) {
    return CreateSymbolicLinkW(link, target, flags | SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE);
}

static __attribute__((unused)) int finish(void) {
    printf("%s\n", fails ? "FAILED" : "all ok");
    return fails != 0;
}
#endif
