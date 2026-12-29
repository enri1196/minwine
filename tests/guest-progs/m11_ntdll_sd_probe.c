// level: crt
// link: ntdll
// cflags: -fms-extensions
//
// M11, D1429: what RtlCreateAndSetSD of Windows answers for a SID that it cannot read:
// the first or the last entry's, the owner's and the group's. Prints answers and
// whether the place for the descriptor was written, no addresses.
#include "m11_ntdll_parts.h"

typedef struct { BYTE revision, count, authority[6]; DWORD sub[2]; } SID2;
/// phnt's RTL_ACE_DATA.
typedef struct { BYTE type, inherit, flags; DWORD mask; void **sid; } ENTRY;

/// S-1-5-32-544, of which `n` bytes can be read: a page follows that nobody may read.
static void *sid_of(size_t n) {
    SID2 s = {1, 2, {0, 0, 0, 0, 0, 5}, {32, 544}};
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    return memcpy(p + 4096 - n, &s, n);
}

static void see(const char *what, void *first, void *last, void *owner, void *group) {
    void *good = sid_of(sizeof(SID2)), *const untouched = (void *)(ULONG_PTR)0x77;
    void *sids[3] = {first ? first : good, good, last ? last : good};
    // `see` is told NULL for a SID that is not asked about, and `untouched` for NULL.
    for (int i = 0; i < 3; i++) if (sids[i] == untouched) sids[i] = NULL;
    ENTRY e[3];
    memset(e, 0, sizeof e);
    for (int i = 0; i < 3; i++) e[i].mask = i + 1, e[i].sid = &sids[i];
    void *volatile out = untouched;
    volatile ULONG r = 0;
    GUARD(r = (ULONG)((LONG(NTAPI *)(void *, ULONG, void *, void *, void *volatile *))nt("RtlCreateAndSetSD"))(e, 3, owner, group, &out));
    printf("observe %s: ", what);
    if (raised) printf("raises %#lx", raised);
    else printf("%#lx", r);
    printf(", the place is %s\n", out == untouched ? "untouched" : out ? "written" : "NULL");
    fflush(stdout);
}

int main(void) {
    void *const null = (void *)(ULONG_PTR)0x77, *good = sid_of(sizeof(SID2));
    void *none = no_page(), *head = sid_of(8);
    see("all can be read", NULL, NULL, good, good);
    see("first entry, no page", none, NULL, good, good);
    see("first entry, the header", head, NULL, good, good);
    see("first entry, NULL", null, NULL, good, good);
    see("last entry, no page", NULL, none, good, good);
    see("last entry, the header", NULL, head, good, good);
    see("last entry, NULL", NULL, null, good, good);
    see("owner, no page", NULL, NULL, none, good);
    see("owner, the header", NULL, NULL, head, good);
    see("owner, NULL", NULL, NULL, NULL, good);
    see("group, no page", NULL, NULL, good, none);
    see("group, the header", NULL, NULL, good, head);
    see("group, NULL", NULL, NULL, good, NULL);
    printf("done\n");
    return 0;
}
