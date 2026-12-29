// level: crt
// cflags: -fms-extensions
//
// M11, D1429, self-checking (D49, oracle = no): ntdll's SIDs, ACLs, security
// descriptors, tokens, names and registry helpers when what a call reads changes
// while it reads, and when a pointer of the program's is bad.
//
// Most of the changes are made by the handler of a fault: the last thing that a
// call reads is on a page that nobody may read, and the handler changes what the
// call has read before.
//
// With the argument `own`: what Windows itself does not pass, or was not asked.
// Windows passed the others in run A44 (52535212718); `sd-places`, which is newer,
// checks the answers of m11_ntdll_sd_probe in run A45 (52550382965).
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { BYTE revision, count, authority[6]; DWORD subs[15]; } BIGSID;

/// A function of ntdll that answers a status.
#define F(name, ...) ((LONG(NTAPI *)(__VA_ARGS__))nt(#name))
#define P void *

static HANDLE heap(void) { return GetProcessHeap(); }

/// Two pages: what is read first is before `split`, and what is read last behind it.
static BYTE *split;

static void two_pages(void) { split = (BYTE *)VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) + 4096; }

/// `n` bytes whose end is the end of what can be read.
static BYTE *at_end(SIZE_T n) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    return p + 4096 - n;
}

/// A page that can be read and not written, with `n` bytes of `from` at its start.
static void *read_only(const void *from, SIZE_T n) {
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    if (from) memcpy(p, from, n);
    VirtualProtect(p, 4096, PAGE_READONLY, &old);
    return p;
}

static DWORD sid_size(int count) { return 8 + 4 * count; }

static void make_sid(void *at, int count, DWORD sub) {
    BIGSID *s = at;
    memset(s, 0, 8);
    s->revision = 1, s->count = count, s->authority[5] = 5;
    for (int i = 0; i < count; i++) s->subs[i] = sub;
}

/// A SID whose header can be read and whose sub-authority cannot.
static void *half_a_sid(void) {
    BYTE *p = at_end(8), whole[12];
    make_sid(whole, 1, 1), whole[7] = 1;
    memcpy(p, whole, 8);
    return p;
}

/// 64 calls that raise leave no block, no region and no handle.
static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

#define LEAVES(what, call)                                                      \
    do {                                                                        \
        for (int k_ = 0; k_ < 8; k_++) CAUGHT(call);                            \
        DWORD handles_ = handles();                                             \
        LEAVES_NOTHING(what, call);                                             \
        handles_ = handles() - handles_;                                        \
        SAY(handles_ < 48, "72 calls leave %lu handles", handles_);             \
        check(handles_ < 48, "handles." what);                                  \
    } while (0)

// ------------------------------------------------------- SIDs

/// All sub-authorities but the last, which is on the second page, get ten digits.
static void longer(void) { for (int i = 1; i < 15; i++) ((DWORD *)split)[-i] = 0xFFFFFFFF; }

static void sid_text(void) {
    two_pages();
    make_sid(split + 4 - sid_size(15), 15, 1);
    arm(split, PAGE_NOACCESS, longer);
    STRING16 s = {0};
    LONG r = F(RtlConvertSidToUnicodeString, STRING16 *, P, BOOLEAN)(&s, split + 4 - sid_size(15), TRUE);
    SIZE_T room = r ? 0 : HeapSize(heap(), 0, s.Buffer), length = r ? 0 : 2 * wcslen(s.Buffer);
    BOOL ok = !r && faults == 1 && length == s.Length && length + 2 <= room && HeapValidate(heap(), 0, NULL);
    SAY(ok, "%#lx, faults %d, a text of %d bytes and not %u in a block of %d", r, faults, (int)length, s.Length, (int)room);
    check(ok, "sid.text-that-grows");
}

static volatile LONG over;

/// The count of the SID goes from 1 to 15 and back.
static DWORD WINAPI counts(void *sid) {
    while (!over) ((volatile BIGSID *)sid)->count = 15, ((volatile BIGSID *)sid)->count = 1;
    return 0;
}

static void sid_copy(void) {
    static BIGSID from;
    int bad = 0, copies = 0;
    make_sid(&from, 15, 1);
    HANDLE t = start(counts, &from);
    DWORD end = GetTickCount() + 2000;
    while (GetTickCount() < end) {
        for (int i = 0; i < 1000; i++) {
            BIGSID to;
            memset(&to, 0xCC, sizeof to);
            if (F(RtlCopySid, ULONG, P, P)(sid_size(1), &to, &from)) continue;
            copies++, bad += to.count != 1;
        }
    }
    over = 1, ends(t, 5000);
    SAY(!bad, "%d of %d copies of 12 bytes have another count", bad, copies);
    check(!bad && copies > 100, "sid.copy-that-grows");
}

static void sid_array(void) {
    static BIGSID from;
    int bad = 0, copies = 0;
    make_sid(&from, 15, 1);
    HANDLE t = start(counts, &from);
    DWORD end = GetTickCount() + 2000;
    while (GetTickCount() < end) {
        for (int i = 0; i < 1000; i++) {
            BIGSID to;
            struct { P sid; DWORD attributes; } in = {&from, 7}, out = {0};
            P rest;
            ULONG left = 0;
            memset(&to, 0xCC, sizeof to);
            if (F(RtlCopySidAndAttributesArray, ULONG, P, ULONG, P, P, P *, ULONG *)(1, &in, sizeof to, &out, &to, &rest, &left)) continue;
            copies++, bad += sid_size(to.count) != sizeof to - left;
        }
    }
    over = 1, ends(t, 5000);
    SAY(!bad, "%d of %d copies have another count than room taken", bad, copies);
    check(!bad && copies > 100, "sid.array-that-grows");
}

/// Two SIDs, the second with nothing behind its 12 bytes: no more of it is read.
static void sid_equal(void) {
    static BIGSID a;
    int bad = 0, n = 0;
    BYTE *b = at_end(sid_size(1));
    make_sid(&a, 15, 1), make_sid(b, 1, 1);
    HANDLE t = start(counts, &a);
    DWORD end = GetTickCount() + 2000;
    while (GetTickCount() < end) {
        for (int i = 0; i < 1000; i++, n++) {
            CAUGHT(F(RtlEqualSid, P, P)(&a, b));
            bad += raised != 0;
        }
    }
    over = 1, ends(t, 5000);
    SAY(!bad, "%d of %d comparisons raise", bad, n);
    check(!bad, "sid.equal-that-grows");
}

/// Functions that look at a SID's count more than once.
static void sid_level(void) {
    static BIGSID s;
    int n = 0;
    struct { P sid; DWORD attributes; } e = {&s, 0};
    BYTE yes;
    make_sid(&s, 15, 1), s.authority[5] = 16;
    HANDLE t = start(counts, &s);
    DWORD end = GetTickCount() + 2000;
    while (GetTickCount() < end) {
        for (int i = 0; i < 1000; i++, n++) {
            F(RtlIsElevatedRid, P)(&e);
            F(RtlSidDominates, P, P, BYTE *)(&s, &s, &yes);
            F(RtlSidHashLookup, P, P)(NULL, &s);
            F(RtlEqualPrefixSid, P, P)(&s, &s);
        }
    }
    over = 1, ends(t, 5000);
    check(n > 0, "sid.level-that-grows");
}

static void sid_leaks(void) {
    BIGSID s;
    BYTE authority[6] = {0, 0, 0, 0, 0, 5};
    P out;
    DWORD subs[4] = {1, 2, 3, 4};
    GUID g = {0};
    make_sid(&s, 2, 1);
    void *none = no_page(), *fixed = read_only(NULL, 0);
    LEAVES("sid.no-authority", F(RtlAllocateAndInitializeSid, P, BYTE, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, P *)(none, 1, 1, 0, 0, 0, 0, 0, 0, 0, &out));
    LEAVES("sid.no-place", F(RtlAllocateAndInitializeSid, P, BYTE, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, P *)(authority, 1, 1, 0, 0, 0, 0, 0, 0, 0, none));
    LEAVES("sid.no-place-ex", F(RtlAllocateAndInitializeSidEx, P, BYTE, ULONG *, P *)(authority, 4, subs, none));
    LEAVES("sid.no-string", F(RtlConvertSidToUnicodeString, P, P, BOOLEAN)(fixed, &s, TRUE));
    LEAVES("guid.no-string", F(RtlStringFromGUIDEx, P, P, BOOLEAN)(&g, fixed, TRUE));
}

/// What says whether something is valid answers for a bad place.
static void bad_places(void) {
    static const char *const names[] = {"RtlValidSid", "RtlValidAcl", "RtlValidSecurityDescriptor"};
    char what[80];
    for (int i = 0; i < 3; i++) {
        volatile LONG r = 77;
        CAUGHT(r = ((BYTE(NTAPI *)(P))nt(names[i]))(no_page()));
        SAY(!raised && !r, "raises %#lx, answers %ld", raised, r);
        sprintf(what, "bad-place.%s", names[i]);
        check(!raised && !r, what);
    }
    // One whose header can be read and whose rest cannot.
    ACL *a = (ACL *)at_end(sizeof(ACL));
    volatile LONG r = 77;
    a->AclRevision = 2, a->AclSize = 100, a->AceCount = 2;
    CAUGHT(r = F(RtlValidAcl, P)(a) & 0xFF);
    SAY(!raised && !r, "raises %#lx, answers %ld", raised, r);
    check(!raised && !r, "bad-place.acl-entries");
    SECURITY_DESCRIPTOR sd;
    InitializeSecurityDescriptor(&sd, 1);
    sd.Owner = no_page();
    CAUGHT(r = F(RtlValidSecurityDescriptor, P)(&sd) & 0xFF);
    SAY(!raised && !r, "raises %#lx, answers %ld", raised, r);
    check(!raised && !r, "bad-place.owner");
    CAUGHT(F(RtlLengthSecurityDescriptor, P)(NULL));
    SAY(raised, "it does not raise");
    check(raised == STATUS_ACCESS_VIOLATION, "bad-place.length-of-no-descriptor");
}

// ------------------------------------------------------- ACLs

/// An object entry whose SID is on the second page.
static ACCESS_ALLOWED_OBJECT_ACE *object_entry;

static void other_type(void) { object_entry->Flags = 3, object_entry->Header.AceType = 5; }

static void acl_valid(void) {
    two_pages();
    ACL *a = (ACL *)(split - sizeof(ACL) - 12);
    object_entry = (void *)(a + 1);
    a->AclRevision = 4, a->AclSize = sizeof(ACL) + 12 + 12, a->AceCount = 1;
    object_entry->Header.AceType = 5, object_entry->Header.AceSize = 24, object_entry->Mask = 1, object_entry->Flags = 0;
    make_sid(split, 1, 1);
    arm(split, PAGE_NOACCESS, other_type);
    LONG r = F(RtlValidAcl, P)(a) & 0xFF;
    SAY(faults == 1, "faults %d, answers %ld", faults, r);
    check(faults == 1, "acl.entry-that-changes");
}

static ACL *list_before;
static void no_entries(void) { list_before->AceCount = 0; }

static void acl_delete(void) {
    two_pages();
    ACL *a = list_before = (ACL *)(split - sizeof(ACL));
    a->AclRevision = 2, a->AclSize = 100, a->AceCount = 1;
    ACCESS_ALLOWED_ACE *e = (void *)split;
    e->Header.AceSize = 20, e->Header.AceType = 0, make_sid(&e->SidStart, 1, 1);
    arm(split, PAGE_NOACCESS, no_entries);
    LONG r = F(RtlDeleteAce, P, ULONG)(a, 0);
    BOOL ok = faults == 1 && a->AceCount == 0;
    SAY(ok, "%#lx, faults %d, %u entries", r, faults, a->AceCount);
    check(ok, "acl.count-that-changes");
}

/// The claim's name gets longer when its last value is read.
static WCHAR name[1024];
static void longer_name(void) { for (int i = 0; i < 1000; i++) name[i] = L'n'; }

typedef struct { const WCHAR *name; WORD type, reserved; DWORD flags, count; P values; } CLAIM;
typedef struct { WORD version, reserved; DWORD count; CLAIM *claim; } CLAIMS;

static void acl_claim(void) {
    BYTE room[8192] = {0};
    BIGSID everyone;
    ACL *a = (ACL *)room;
    ULONG used = 0;
    two_pages();
    make_sid(&everyone, 1, 0), everyone.authority[5] = 1;
    wcscpy(name, L"n"), wcscpy((WCHAR *)split, L"v");
    // The first value is read before the second.
    const WCHAR *values[2] = {name, (WCHAR *)split};
    CLAIM c = {L"claim", 3, 0, 0, 2, values};
    CLAIMS all = {1, 0, 1, &c};
    InitializeAcl(a, sizeof room, 2);
    arm(split, PAGE_NOACCESS, longer_name);
    LONG r = F(RtlAddResourceAttributeAce, P, ULONG, ULONG, ULONG, P, P, ULONG *)(a, 2, 0, 0, &everyone, &all, &used);
    BYTE *e = (BYTE *)(a + 1);
    DWORD size = ((ACE_HEADER *)e)->AceSize, *claim = (DWORD *)(e + 20);
    DWORD value_at = r ? 0 : 20 + claim[5];
    BOOL ok = !r && faults == 1 && value_at + 4 <= size && !wcscmp((WCHAR *)(e + value_at), L"v") && HeapValidate(heap(), 0, NULL);
    SAY(ok, "%#lx, faults %d, the second value is at %lu of an entry of %lu bytes", r, faults, value_at, size);
    check(ok, "acl.claim-that-grows");
}

static void acl_leaks(void) {
    BYTE room[1024] = {0};
    BIGSID everyone;
    ACL *a = (ACL *)room;
    make_sid(&everyone, 1, 0), everyone.authority[5] = 1;
    DWORD64 number = 1;
    CLAIM c = {L"n", 1, 0, 0, 1, &number};
    CLAIMS all = {1, 0, 1, &c};
    P none = no_page();
    ULONG used;
    LEAVES("acl.no-place-for-length", (InitializeAcl(a, sizeof room, 2),
        F(RtlAddResourceAttributeAce, P, ULONG, ULONG, ULONG, P, P, ULONG *)(a, 2, 0, 0, &everyone, &all, none)));
    LEAVES("acl.no-list", F(RtlAddResourceAttributeAce, P, ULONG, ULONG, ULONG, P, P, ULONG *)(none, 2, 0, 0, &everyone, &all, &used));
}

/// `good` succeeds, and `bad`, whose last part is bad, raises and leaves nothing of the
/// parts before. Places that are computed are `volatile` for it: clang may compute them
/// behind the guard, and once more when the call has raised.
#define MIDWAY(what, good, bad)                                                 \
    do {                                                                        \
        volatile LONG good_ = -1;                                               \
        CAUGHT(good_ = good);                                                   \
        SAY(!good_ && !raised, "%#lx, raises %#lx", good_, raised);             \
        check(!good_ && !raised, "good." what);                                 \
        LEAVES(what, bad);                                                      \
        check(HeapValidate(heap(), 0, NULL), "heap." what);                     \
    } while (0)

/// The last of three values of a claim cannot be read, after its name and the others.
static void acl_midway(void) {
    BYTE room[1024];
    BIGSID everyone;
    ACL *volatile a = (ACL *)room;
    P none = no_page();
    ULONG used;
    make_sid(&everyone, 1, 0), everyone.authority[5] = 1;
    const WCHAR *texts[3] = {L"one", L"two", L"three"};
    struct { P bytes; DWORD length; } counted[3] = {{&everyone, 12}, {&everyone, 12}, {&everyone, 12}};
    CLAIM c = {L"claim", 3, 0, 0, 3, texts};
    CLAIMS all = {1, 0, 1, &c};
#define ADD (InitializeAcl(a, sizeof room, 2),                                          \
             F(RtlAddResourceAttributeAce, P, ULONG, ULONG, ULONG, P, P, ULONG *)(a, 2, 0, 0, &everyone, &all, &used))
    MIDWAY("acl.last-text", ADD, (texts[2] = none, ADD));
    c.type = 5, c.values = counted;
    MIDWAY("acl.last-sid", ADD, (counted[2].bytes = none, ADD));
    c.type = 0x10, counted[2].bytes = &everyone;
    MIDWAY("acl.last-octets", ADD, (counted[2].bytes = none, ADD));
    // The array of the values ends before the last one.
    BYTE *volatile short_one = at_end(2 * sizeof *texts);
    memcpy(short_one, texts, 2 * sizeof *texts), texts[2] = L"three";
    c.type = 3, c.values = texts;
    MIDWAY("acl.last-place", ADD, (c.values = short_one, ADD));
#undef ADD
}

/// A list stays as it was when the place for the length is bad.
static void acl_length(void) {
    BYTE room[1024] = {0};
    BIGSID everyone;
    ACL *a = (ACL *)room;
    make_sid(&everyone, 1, 0), everyone.authority[5] = 1;
    DWORD64 number = 1;
    CLAIM c = {L"n", 1, 0, 0, 1, &number};
    CLAIMS all = {1, 0, 1, &c};
    InitializeAcl(a, sizeof room, 2);
    CAUGHT(F(RtlAddResourceAttributeAce, P, ULONG, ULONG, ULONG, P, P, ULONG *)(a, 2, 0, 0, &everyone, &all, no_page()));
    SAY(raised && !a->AceCount, "raises %#lx, %u entries", raised, a->AceCount);
    check(raised && !a->AceCount, "acl.nothing-added");
}

// ------------------------------------------------------- descriptors

/// A DACL of two entries with room for `spare` more behind them, whose second
/// entry is on the second page. The handler counts the spare ones in.
enum { SPARE = 20 };
static void more_entries(void) { list_before->AceCount = 2 + SPARE; }

static ACL *growing(void) {
    two_pages();
    ACL *a = list_before = (ACL *)(split - sizeof(ACL) - 20);
    a->AclRevision = 2, a->AclSize = sizeof(ACL) + 20 * (2 + SPARE), a->AceCount = 2;
    for (int i = 0; i < 2 + SPARE; i++) {
        ACCESS_ALLOWED_ACE *e = (void *)((BYTE *)(a + 1) + 20 * i);
        e->Header.AceSize = 20, e->Header.AceType = 0, e->Header.AceFlags = 0, e->Mask = 1, make_sid(&e->SidStart, 1, 1);
    }
    return a;
}

/// Is what a self-relative descriptor says inside its block?
static BOOL inside(SECURITY_DESCRIPTOR *sd, SIZE_T room, DWORD *length) {
    *length = sd ? GetSecurityDescriptorLength(sd) : 0;
    return sd && *length <= room && F(RtlValidRelativeSecurityDescriptor, P, ULONG, ULONG)(sd, (ULONG)room, 0) & 0xFF;
}

static void check_made(LONG r, SECURITY_DESCRIPTOR *sd, const char *what) {
    DWORD length = 0;
    SIZE_T room = !r && sd ? HeapSize(heap(), 0, sd) : 0;
    BOOL ok = !r && faults == 1 && inside(sd, room, &length) && HeapValidate(heap(), 0, NULL);
    SAY(ok, "%#lx, faults %d, a descriptor of %lu bytes in a block of %d", r, faults, length, (int)room);
    check(ok, what);
}

/// The medium integrity level.
static P integrity(void) {
    static BIGSID s;
    make_sid(&s, 1, 0x2000), s.authority[5] = 16;
    return &s;
}

static BIGSID owner_sid, group_sid;
static GENERIC_MAPPING mapping = {1, 2, 4, 7};

static void descriptor(SECURITY_DESCRIPTOR *sd, ACL *dacl) {
    make_sid(&owner_sid, 1, 18), make_sid(&group_sid, 1, 18);
    InitializeSecurityDescriptor(sd, 1);
    SetSecurityDescriptorOwner(sd, &owner_sid, FALSE);
    SetSecurityDescriptorGroup(sd, &group_sid, FALSE);
    if (dacl) SetSecurityDescriptorDacl(sd, TRUE, dacl, FALSE);
}

static BIGSID *sid_before;
static void more_subs(void) { sid_before->count = 15; }

static void sd_copy(void) {
    SECURITY_DESCRIPTOR *copy = NULL;
    two_pages();
    make_sid(split, 1, 18);
    // The owner is before the group, which is on the other page.
    sid_before = (BIGSID *)(split - sizeof(BIGSID));
    make_sid(sid_before, 15, 1), sid_before->count = 1;
    SECURITY_DESCRIPTOR_RELATIVE *sd = (SECURITY_DESCRIPTOR_RELATIVE *)sid_before - 1;
    sd->Revision = 1, sd->Control = SE_SELF_RELATIVE, sd->Owner = sizeof *sd, sd->Group = sizeof *sd + sizeof(BIGSID);
    arm(split, PAGE_NOACCESS, more_subs);
    LONG r = F(RtlCopySecurityDescriptor, P, P)(sd, &copy);
    check_made(r, copy, "sd.owner-that-grows");
}

static void sd_relative(void) {
    SECURITY_DESCRIPTOR sd;
    BYTE to[256];
    ULONG n = sizeof to;
    DWORD length;
    descriptor(&sd, NULL);
    two_pages();
    make_sid(split, 1, 18);
    sid_before = (BIGSID *)(split - sizeof(BIGSID));
    make_sid(sid_before, 15, 1), sid_before->count = 1;
    sd.Owner = sid_before, sd.Group = split;
    arm(split, PAGE_NOACCESS, more_subs);
    LONG r = F(RtlMakeSelfRelativeSD, P, P, ULONG *)(&sd, to, &n);
    BOOL ok = !r && faults == 1 && inside((SECURITY_DESCRIPTOR *)to, n, &length);
    SAY(ok, "%#lx, faults %d, a descriptor of %lu bytes and not %lu", r, faults, length, n);
    check(ok, "sd.relative-that-grows");
}

/// Descriptors whose parts are not all there: what a call needs of them is there.
static void sd_partly(void) {
    typedef struct { BYTE revision, rm; WORD control; DWORD owner, group, sacl, dacl; } OFFSETS;
    // A list of 31 bytes with one entry: it is copied with the byte behind it.
    BYTE *at = at_end(sizeof(OFFSETS) + 32), to[256];
    OFFSETS *sd = (OFFSETS *)at;
    *sd = (OFFSETS){.revision = 1, .control = SE_SELF_RELATIVE | SE_DACL_PRESENT, .dacl = sizeof *sd};
    SECURITY_DESCRIPTOR whole_sd;
    ACL list = {.AclRevision = 2, .AclSize = 31, .AceCount = 1};
    ACCESS_ALLOWED_ACE entry = {.Header.AceSize = 20, .Mask = 1};
    memcpy(at + 20, &list, 8), memcpy(at + 28, &entry, 8), make_sid(at + 36, 1, 18);
    // The same with a list of 28.
    BYTE *whole = at_end(48);
    memcpy(whole, at, 48), ((ACL *)(whole + 20))->AclSize = 28;
    volatile LONG r = 0;
    CAUGHT(r = F(RtlValidRelativeSecurityDescriptor, P, ULONG, ULONG)(whole, 4096, 0) & 0xFF);
    SAY(r == 1 && !raised, "%#lx, raises %#lx", r, raised);
    check(r == 1 && !raised, "sd.more-room-than-pages");
    ULONG n = 0;
    CAUGHT(r = F(RtlQuerySecurityObject, P, ULONG, P, ULONG, ULONG *)(sd, 7, to, sizeof to, &n));
    BOOL ok = !r && !raised && n == 52;
    SAY(ok, "%#lx, raises %#lx, %lu bytes", r, raised, n);
    check(ok, "sd.list-of-31-bytes");
    // No more than the header of the owner can be read.
    at = at_end(28), sd = (OFFSETS *)at;
    *sd = (OFFSETS){.revision = 1, .control = SE_SELF_RELATIVE, .owner = 20};
    make_sid(to, 5, 1), memcpy(at + 20, to, 8), n = 0;
    CAUGHT(r = F(RtlMakeSelfRelativeSD, P, P, ULONG *)(sd, to, &n));
    ok = r == (LONG)0xC0000023 && !raised && n == 48;
    SAY(ok, "%#lx, raises %#lx, %lu bytes", r, raised, n);
    check(ok, "sd.length-by-headers");
    n = sizeof to;
    CAUGHT(r = F(RtlAbsoluteToSelfRelativeSD, P, P, ULONG *)(sd, to, &n));
    ok = r == (LONG)0xC00000E7 && !raised;
    SAY(ok, "%#lx, raises %#lx", r, raised);
    check(ok, "sd.form-first");
    // A new SID that is shorter than the old one, which the descriptor does not have.
    BIGSID old, *new = (BIGSID *)at_end(12);
    make_sid(&old, 5, 7), make_sid(new, 1, 9);
    descriptor(&whole_sd, NULL);
    CAUGHT(r = F(RtlReplaceSidInSd, P, P, P, ULONG *)(&whole_sd, &old, new, &n));
    ok = !r && !raised && !n;
    SAY(ok, "%#lx, raises %#lx, %lu replaced", r, raised, n);
    check(ok, "sd.replace-with-shorter");
}

/// Answers that Windows was not asked for, and that are as they were (D1429).
static void sd_unasked(void) {
    SECURITY_DESCRIPTOR sd, *made = NULL;
    BYTE copy[512], everyone[12];
    ULONG n = 256, room = sizeof copy, used;
    descriptor(&sd, NULL);
    volatile LONG r = F(RtlMakeSelfRelativeSD, P, P, ULONG *)(&sd, copy, &n);
    if (!r) r = F(RtlSelfRelativeToAbsoluteSD2, P, ULONG *)(copy, &room);
    BOOL ok = !r && room < sizeof copy && room >= sizeof sd + 24;
    SAY(ok, "%#lx, a length of %lu", r, room);
    check(ok, "sd.length-in-place");
    sd.Revision = 2;
    r = F(RtlConvertToAutoInheritSecurityObject, P, P, P, P, BOOLEAN, P)(NULL, &sd, &made, NULL, FALSE, &mapping);
    SAY(r == (LONG)0xC0000058, "%#lx", r);
    check(r == (LONG)0xC0000058, "sd.convert-of-revision-2");
    // A list of which the header can be read, and not its entry.
    ACL *volatile a = (ACL *)at_end(sizeof(ACL));
    *a = (ACL){.AclRevision = 2, .AclSize = 200, .AceCount = 1};
    DWORD64 number = 1;
    CLAIM c = {L"n", 1, 0, 0, 1, &number};
    CLAIMS all = {1, 0, 1, &c};
    make_sid(everyone, 1, 0), everyone[7] = 1;
    CAUGHT(F(RtlAddResourceAttributeAce, P, ULONG, ULONG, ULONG, P, P, ULONG *)(a, 2, 0, 0, everyone, &all, &used));
    SAY(raised == STATUS_ACCESS_VIOLATION, "it does not raise");
    check(raised == STATUS_ACCESS_VIOLATION, "acl.claim-into-a-header");
    CAUGHT(r = F(RtlAddMandatoryAce, P, ULONG, ULONG, P, BYTE, ULONG)(a, 2, 0, integrity(), 0x11, 1));
    SAY(!raised && r == (LONG)0xC0000077, "%#lx, raises %#lx", r, raised);
    check(!raised && r == (LONG)0xC0000077, "acl.label-into-a-header");
}

/// The program's own buffer, for as many bytes as the function asked.
static void sd_query(void) {
    SECURITY_DESCRIPTOR sd;
    ULONG n = 0, again = 0;
    descriptor(&sd, growing());
    F(RtlQuerySecurityObject, P, ULONG, P, ULONG, ULONG *)(&sd, 7, NULL, 0, &n);
    BYTE *to = at_end(n);
    arm(split, PAGE_NOACCESS, more_entries);
    volatile LONG r = 0;
    CAUGHT(r = F(RtlQuerySecurityObject, P, ULONG, P, ULONG, ULONG *)(&sd, 7, to, n, &again));
    BOOL ok = !raised && faults == 1 && n && (r == (LONG)0xC0000023 || (!r && again == n));
    SAY(ok, "%#lx, raises %#lx, faults %d, %lu bytes and then %lu", r, raised, faults, n, again);
    check(ok, "sd.query-that-grows");
}

/// `SEF_AVOID_OWNER_CHECK | SEF_AVOID_PRIVILEGE_CHECK`.
enum { AVOID = 0x18 };

static void sd_new(void) {
    SECURITY_DESCRIPTOR sd, *made = NULL;
    descriptor(&sd, growing());
    arm(split, PAGE_NOACCESS, more_entries);
    LONG r = F(RtlNewSecurityObjectEx, P, P, P, P, BOOLEAN, ULONG, HANDLE, P)(NULL, &sd, &made, NULL, FALSE, AVOID, NULL, &mapping);
    check_made(r, made, "sd.new-that-grows");
}

static void sd_set(void) {
    SECURITY_DESCRIPTOR sd, *object = HeapAlloc(heap(), 0, 256);
    ULONG n = 256;
    descriptor(&sd, NULL);
    LONG r = F(RtlMakeSelfRelativeSD, P, P, ULONG *)(&sd, object, &n);
    SetSecurityDescriptorDacl(&sd, TRUE, growing(), FALSE);
    arm(split, PAGE_NOACCESS, more_entries);
    if (!r) r = F(RtlSetSecurityObjectEx, ULONG, P, P, ULONG, P, HANDLE)(4, &sd, &object, AVOID, &mapping, NULL);
    check_made(r, object, "sd.set-that-grows");
}

static void sd_convert(void) {
    SECURITY_DESCRIPTOR sd, *made = NULL;
    descriptor(&sd, growing());
    arm(split, PAGE_NOACCESS, more_entries);
    LONG r = F(RtlConvertToAutoInheritSecurityObject, P, P, P, P, BOOLEAN, P)(NULL, &sd, &made, NULL, FALSE, &mapping);
    check_made(r, made, "sd.convert-that-grows");
}

typedef struct { BYTE type, inherit, flags; DWORD mask; P *sid; } ENTRY;

/// Are a descriptor's lists, of either form, valid and inside its block?
static BOOL lists_inside(SECURITY_DESCRIPTOR *sd, SIZE_T room, int audits, int entries) {
    ACL *sacl = NULL, *dacl = NULL;
    BOOL there, defaulted;
    if (!sd || !GetSecurityDescriptorSacl(sd, &there, &sacl, &defaulted) || !GetSecurityDescriptorDacl(sd, &there, &dacl, &defaulted)) return FALSE;
    ACL *lists[2] = {sacl, dacl};
    for (int i = 0; i < 2; i++) {
        BYTE *at = (BYTE *)lists[i];
        if (at < (BYTE *)sd || at + sizeof(ACL) > (BYTE *)sd + room || at + lists[i]->AclSize > (BYTE *)sd + room) return FALSE;
        if (!IsValidAcl(lists[i]) || lists[i]->AceCount != (i ? entries : audits)) return FALSE;
    }
    return TRUE;
}

/// An entry's SID gets longer while the next one is read.
static void sd_entries(void) {
    SECURITY_DESCRIPTOR *made = NULL;
    two_pages();
    make_sid(split, 1, 18);
    sid_before = (BIGSID *)(split - sizeof(BIGSID));
    make_sid(sid_before, 15, 1), sid_before->count = 1;
    P sid = sid_before;
    P last = split;
    // The audit list is written before the last entry is read.
    ENTRY e[3] = {{SYSTEM_AUDIT_ACE_TYPE, 0, 0x40, 1, &sid}, {SYSTEM_AUDIT_ACE_TYPE, 0, 0x40, 2, &sid}, {0, 0, 0, 4, &last}};
    arm(split, PAGE_NOACCESS, more_subs);
    LONG r = F(RtlCreateAndSetSD, P, ULONG, P, P, P)(e, 3, NULL, NULL, &made);
    SIZE_T room = !r && made ? HeapSize(heap(), 0, made) : 0;
    BOOL ok = !r && faults == 1 && lists_inside(made, room, 2, 1) && HeapValidate(heap(), 0, NULL);
    SAY(ok, "%#lx, faults %d, the lists are not in the block of %d bytes", r, faults, (int)room);
    check(ok, "sd.entries-that-grow");
}

/// Which SIDs of `RtlCreateAndSetSD` are looked at: an entry's, and not the owner
/// and the group (run A45, 52550382965).
static void sd_places(void) {
    BIGSID good;
    make_sid(&good, 1, 18);
    P bad[3] = {no_page(), half_a_sid(), NULL};
    static const char *const names[] = {"no-page", "header", "null"};
    char what[80];
    for (int i = 0; i < 3; i++) {
        for (int at = 0; at < 4; at++) {
            static const char *const places[] = {"first", "last", "owner", "group"};
            P sids[3] = {at == 0 ? bad[i] : &good, &good, at == 1 ? bad[i] : &good};
            ENTRY e[3] = {{0, 0, 0, 1, &sids[0]}, {0, 0, 0, 2, &sids[1]}, {0, 0, 0, 3, &sids[2]}};
            P volatile made = e;
            volatile LONG r = -1;
            CAUGHT(r = F(RtlCreateAndSetSD, P, ULONG, P, P, P volatile *)(e, 3, at == 2 ? bad[i] : &good, at == 3 ? bad[i] : &good, &made));
            BOOL ok = at < 2 ? raised == STATUS_ACCESS_VIOLATION && made == e : !raised && !r && made && made != e;
            SAY(ok, "%#lx, raises %#lx, the place is %s", r, raised, made == e ? "untouched" : "written");
            sprintf(what, "sd.%s-%s", places[at], names[i]);
            check(ok, what);
        }
    }
}

/// The user of this process, who may be the owner of its objects.
static P user(void) {
    static BYTE room[256];
    HANDLE token;
    DWORD n;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    check(GetTokenInformation(token, TokenUser, room, sizeof room, &n), "token.user");
    CloseHandle(token);
    return ((TOKEN_USER *)room)->User.Sid;
}

/// The descriptor of `RtlCreateAndSetSD` is one block with its lists, and has the
/// program's own owner and group: inferred from what it does not look at.
static void sd_form(void) {
    BIGSID good;
    make_sid(&good, 1, 18);
    P sid = &good;
    P none = no_page();
    ENTRY e[2] = {{SYSTEM_AUDIT_ACE_TYPE, 0, 0x40, 1, &sid}, {0, 0, 0, 2, &sid}};
    SECURITY_DESCRIPTOR *made = NULL;
    LONG r = F(RtlCreateAndSetSD, P, ULONG, P, P, P)(e, 2, none, &good, &made);
    BOOL ok = !r && made && !(made->Control & SE_SELF_RELATIVE) && made->Owner == none && made->Group == &good
              && lists_inside(made, HeapSize(heap(), 0, made), 1, 1);
    SAY(ok, "%#lx, control %#x", r, made ? made->Control : 0);
    check(ok, "sd.form-of-entries");
    // An object has an owner of its own.
    SECURITY_DESCRIPTOR *object = NULL;
    P me = user();
    DWORD length = 0;
    r = F(RtlCreateUserSecurityObject, P, ULONG, P, P, BOOLEAN, P, P)(e + 1, 1, me, &good, FALSE, &mapping, &object);
    ok = !r && inside(object, HeapSize(heap(), 0, object), &length) && EqualSid((BYTE *)object + ((DWORD *)object)[1], me);
    SAY(ok, "%#lx, a descriptor of %lu bytes", r, length);
    check(ok, "sd.user-object");
}

/// Descriptors of several parts of which the last is bad.
static void sd_midway(void) {
    SECURITY_DESCRIPTOR sd, bad_one;
    BYTE list[64], relative[256];
    ULONG n = sizeof relative;
    BIGSID good;
    P none = no_page();
    P volatile half = half_a_sid();
    P object;
    P sid = &good;
    P last = &good;
    P me = user();
    make_sid(&good, 2, 18);
    ENTRY e[3] = {{0, 0, 0, 1, &sid}, {SYSTEM_AUDIT_ACE_TYPE, 0, 0x40, 2, &sid}, {0, 0, 0, 4, &last}};
#define SET(owner) F(RtlCreateAndSetSD, P, ULONG, P, P, P)(e, 3, owner, NULL, &object)
#define USER(owner) F(RtlCreateUserSecurityObject, P, ULONG, P, P, BOOLEAN, P, P)(e, 3, owner, NULL, FALSE, &mapping, &object)
    MIDWAY("sd.last-entry", SET(NULL), (last = none, SET(NULL)));
    last = &good;
    MIDWAY("sd.last-entry-half", SET(NULL), (last = half, SET(NULL)));
    last = &good;
    MIDWAY("sd.last-entry-null", SET(NULL), (last = NULL, SET(NULL)));
    last = &good;
    // An object with an audit list needs a privilege.
    e[1] = (ENTRY){0, 0, 0, 2, &sid};
    MIDWAY("sd.user-last-entry", USER(me), (last = none, USER(me)));
    last = &good;
    // Its owner is read when the lists are made.
    MIDWAY("sd.user-owner", USER(me), USER(none));
#undef SET
#undef USER
    // An object entry that containers inherit: a parent that needs the types.
    static const GUID one = {1}, two = {2};
    ACL *a = (ACL *)list;
    InitializeAcl(a, sizeof list, 4);
    LONG r = F(RtlAddAccessAllowedObjectAce, P, ULONG, ULONG, ULONG, const GUID *, const GUID *, P)(a, 4, 3, 1, NULL, &one, &good);
    descriptor(&sd, a), descriptor(&bad_one, a);
    // The creator's owner can be read, and its list cannot.
    bad_one.Dacl = none;
    const GUID *types[3] = {&two, &one, &one};
#define NEW(creator, count)                                                                                              \
    F(RtlNewSecurityObjectWithMultipleInheritance, P, P, P, const GUID **, ULONG, BOOLEAN, ULONG, HANDLE, P)            \
    (&sd, creator, &object, types, count, TRUE, AVOID | 1, NULL, &mapping)
    MIDWAY("sd.creator", r ? r : NEW(&sd, 0), NEW(none, 0));
    MIDWAY("sd.creator-list", NEW(&sd, 0), NEW(&bad_one, 0));
    MIDWAY("sd.last-type", NEW(&sd, 3), (types[2] = none, NEW(&sd, 3)));
#undef NEW
    // A descriptor that can be read and not written.
    r = F(RtlMakeSelfRelativeSD, P, P, ULONG *)(&sd, relative, &n);
    P fixed = read_only(relative, n);
    ULONG room;
    BYTE copy[512];
#define SD2(at) (room = sizeof copy, F(RtlSelfRelativeToAbsoluteSD2, P, ULONG *)(at, &room))
    MIDWAY("sd.read-only", r ? r : (memcpy(copy, relative, n), SD2(copy)), SD2(fixed));
    // One whose parts can be written and whose header, which is written last, cannot.
    two_pages();
    SECURITY_DESCRIPTOR_RELATIVE *volatile head = (SECURITY_DESCRIPTOR_RELATIVE *)(split - sizeof(SECURITY_DESCRIPTOR));
    *head = (SECURITY_DESCRIPTOR_RELATIVE){.Revision = 1, .Control = SE_SELF_RELATIVE, .Owner = 20, .Group = 20};
    make_sid(head + 1, 1, 18), memcpy(copy, head, 32);
    DWORD old;
    VirtualProtect(split - 4096, 4096, PAGE_READONLY, &old);
    MIDWAY("sd.read-only-header", SD2(copy), SD2(head));
#undef SD2
}

static void sd_leaks(void) {
    SECURITY_DESCRIPTOR sd;
    BYTE list[64];
    P sid = &owner_sid;
    ENTRY e = {0, 0, 0, 1, &sid};
    HANDLE token;
    InitializeAcl((ACL *)list, sizeof list, 2);
    descriptor(&sd, (ACL *)list);
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    P none = no_page();
    P object = NULL;
    LEAVES("sd.copy", F(RtlCopySecurityDescriptor, P, P)(&sd, none));
    LEAVES("sd.new", F(RtlNewSecurityObject, P, P, P, BOOLEAN, HANDLE, P)(NULL, NULL, none, FALSE, token, &mapping));
    LEAVES("sd.no-mapping", F(RtlNewSecurityObject, P, P, P, BOOLEAN, HANDLE, P)(NULL, NULL, &object, FALSE, token, none));
    LEAVES("sd.convert", F(RtlConvertToAutoInheritSecurityObject, P, P, P, P, BOOLEAN, P)(NULL, &sd, none, NULL, FALSE, &mapping));
    LEAVES("sd.entries", F(RtlCreateAndSetSD, P, ULONG, P, P, P)(&e, 1, NULL, NULL, none));
    LEAVES("sd.user-object", F(RtlCreateUserSecurityObject, P, ULONG, P, P, BOOLEAN, P, P)(&e, 1, NULL, NULL, FALSE, &mapping, none));
    LEAVES("sd.user-no-mapping", F(RtlCreateUserSecurityObject, P, ULONG, P, P, BOOLEAN, P, P)(&e, 1, NULL, NULL, FALSE, none, &object));
}

// ------------------------------------------------------- tokens

static void token_leaks(void) {
    P none = no_page();
    BYTE was;
    HANDLE token;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &token);
    ULONG privilege = 23; // SeChangeNotifyPrivilege, which every token has enabled.
    LEAVES("token.adjust", F(RtlAdjustPrivilege, ULONG, BOOLEAN, BOOLEAN, P)(privilege, TRUE, FALSE, none));
    LEAVES("token.acquire", F(RtlAcquirePrivilege, P, ULONG, ULONG, P)(&privilege, 1, 0, none));
    LEAVES("token.acquire-no-list", F(RtlAcquirePrivilege, P, ULONG, ULONG, P)(none, 1, 0, &was));
    LEAVES("token.remove", F(RtlRemovePrivileges, HANDLE, P, ULONG)(token, none, 1));
    // Windows answers it (run A40).
    P half = half_a_sid();
    LEAVES("token.member", if (F(RtlCheckTokenMembershipEx, HANDLE, P, ULONG, P)(NULL, half, 0, &was)) RaiseException(STATUS_ACCESS_VIOLATION, 0, 0, NULL));
}

static BOOL enabled(HANDLE token, DWORD privilege) {
    PRIVILEGE_SET s = {1, 0, {{{privilege, 0}, 0}}};
    BOOL yes = FALSE;
    PrivilegeCheck(token, &s, &yes);
    return yes;
}

/// The privilege of a call whose last pointer is bad is changed all the same (run A40).
static void token_changed(void) {
    HANDLE token;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    P none = no_page();
    ULONG privilege = 23;
    CAUGHT(F(RtlAdjustPrivilege, ULONG, BOOLEAN, BOOLEAN, P)(privilege, FALSE, FALSE, none));
    BOOL ok = raised && !enabled(token, privilege);
    SAY(ok, "raises %#lx, enabled %d", raised, enabled(token, privilege));
    check(ok, "token.adjusted-all-the-same");
}

// ------------------------------------------------------- boundary descriptors

static void boundary_leaks(void) {
    STRING16 s = {6, 8, L"abc"};
    BIGSID sid;
    make_sid(&sid, 2, 1);
    P b = ((P(NTAPI *)(P, ULONG))nt("RtlCreateBoundaryDescriptor"))(&s, 0);
    P *slot = read_only(&b, sizeof b);
    LEAVES("boundary.no-slot", F(RtlAddSIDToBoundaryDescriptor, P, P)(slot, &sid));
}

// ------------------------------------------------------- names

typedef struct { STRING16 string; BYTE *buffer, *fixed; SIZE_T size, fixed_size; BYTE minimum[2]; } GROWING;

static STRING16 *piece_before;
static void longer_piece(void) { piece_before->Length = 400; }

/// The first of two pieces gets longer once the second's length is read.
static void names_append(void) {
    static WCHAR text[300];
    BYTE room[600];
    for (int i = 0; i < 300; i++) text[i] = L'x';
    memset(room, 0xCC, sizeof room);
    two_pages();
    STRING16 *pieces = piece_before = (STRING16 *)split - 1;
    for (int i = 0; i < 2; i++) pieces[i].Buffer = text, pieces[i].Length = pieces[i].MaximumLength = 4;
    GROWING g = {{0, 12, (WCHAR *)room}, room, room, 12, 12, {0}};
    *(WCHAR *)room = 0;
    arm(split, PAGE_NOACCESS, longer_piece);
    LONG r = F(RtlMultiAppendUnicodeStringBuffer, P, ULONG, P)(&g, 2, pieces);
    int past = 0;
    if (g.buffer == room) for (int i = 12; i < 600; i++) past += room[i] != 0xCC;
    BOOL ok = faults == 1 && !past && HeapValidate(heap(), 0, NULL) && (r || g.string.Length + 2u <= g.size);
    SAY(ok, "%#lx, faults %d, length %u in %d bytes, %d bytes written behind the buffer", r, faults, g.string.Length, (int)g.size, past);
    check(ok, "names.piece-that-grows");
}

static void names_leaks(void) {
    static BYTE room[64];
    STRING16 host = {6, 8, L"abc"}, bad = {40, 40, no_page()}, d = {0, 0, NULL};
    GROWING g = {{0, 64, (WCHAR *)room}, room, room, 64, 64, {0}};
    P empty = read_only(&d, sizeof d);
    LEAVES("names.computer", F(RtlDnsHostNameToComputerName, P, P, BOOLEAN)(empty, &host, TRUE));
    LEAVES("names.locale", F(RtlLcidToLocaleName, ULONG, P, ULONG, BOOLEAN)(0x409, empty, 0, TRUE));
    LEAVES("names.append", F(RtlMultiAppendUnicodeStringBuffer, P, ULONG, P)(&g, 1, &bad));
    // An element that can be read at its start and at its end only.
    BYTE *three = VirtualAlloc(NULL, 3 * 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    memset(three, 'a', 3 * 4096);
    VirtualProtect(three + 4096, 4096, PAGE_NOACCESS, &old);
    STRING16 element = {4096 + 8, 4096 + 8, (WCHAR *)(three + 4092)};
    LEAVES("names.element", F(RtlAppendPathElement, ULONG, P, P)(0, &g, &element));
}

// ------------------------------------------------------- the registry

typedef LONG(NTAPI *ROUTINE)(const WCHAR *, ULONG, P, ULONG, P, P);
typedef struct { ROUTINE routine; ULONG flags; const WCHAR *name; P context; ULONG type; P data; ULONG length; } QUERY;

static LONG NTAPI raises(const WCHAR *n, ULONG type, P data, ULONG length, P context, P entry) {
    (void)n, (void)type, (void)data, (void)length, (void)context, (void)entry;
    return *(volatile LONG *)NULL;
}

static int passed;

static LONG NTAPI passes(const WCHAR *n, ULONG type, P data, ULONG length, P context, P entry) {
    (void)n, (void)type, (void)data, (void)length, (void)context, (void)entry;
    return passed++, 0;
}

/// A routine that raises once the query has more keys and blocks than at its start.
static void registry_midway(void) {
    static WCHAR nt_key[] = L"\\Registry\\Machine\\Software\\Microsoft\\Windows NT", version[] = L"CurrentVersion";
    QUERY third[4] = {{passes, 1, version, NULL, 0, NULL, 0},
                      {passes, 0, L"m11none", NULL, REG_EXPAND_SZ, L"%SystemRoot%", 0},
                      {passes, 0, version, NULL, 0, NULL, 0}};
    QUERY below[4] = {{NULL, 1, version, NULL, 0, NULL, 0},
                      {passes, 0, version, NULL, 0, NULL, 0},
                      {passes, 0, L"m11none", NULL, REG_EXPAND_SZ, L"%SystemRoot%", 0}};
    QUERY all[2] = {{passes, 1, version, NULL, 0, NULL, 0}};
#define ASK(table) F(RtlQueryRegistryValues, ULONG, P, P, P, P)(0, nt_key, table, NULL, NULL)
    // All values of a subkey, one that is not there, and one that is.
    MIDWAY("registry.third-entry", ASK(third), (third[2].routine = raises, ASK(third)));
    passed = 0;
    MIDWAY("registry.in-subkey", ASK(below), (below[2].routine = raises, ASK(below)));
    // Two in the good query and one in each of the 80 others.
    SAY(passed == 82, "%d calls of the routine", passed);
    check(passed == 82, "registry.raised-in-the-last");
    MIDWAY("registry.subkey", ASK(all), (all[0].routine = raises, ASK(all)));
#undef ASK
}

static void registry_leaks(void) {
    P none = no_page();
    DWORD value = 1;
    static WCHAR version[] = L"\\Registry\\Machine\\Software\\Microsoft\\Windows NT\\CurrentVersion";
    QUERY routine[2] = {{raises, 0, L"CurrentVersion", NULL, 0, NULL, 0}};
    QUERY expand[2] = {{raises, 0, L"m11none", NULL, REG_EXPAND_SZ, L"%SystemRoot%", 0}};
    QUERY direct[2] = {{NULL, 0x20, L"CurrentVersion", none, REG_SZ << 24, NULL, 0}};
    LEAVES("registry.no-table", F(RtlQueryRegistryValues, ULONG, P, P, P, P)(0, version, none, NULL, NULL));
    LEAVES("registry.routine", F(RtlQueryRegistryValues, ULONG, P, P, P, P)(0, version, routine, NULL, NULL));
    LEAVES("registry.routine-expanded", F(RtlQueryRegistryValues, ULONG, P, P, P, P)(0, version, expand, NULL, NULL));
    LEAVES("registry.no-buffer", F(RtlQueryRegistryValues, ULONG, P, P, P, P)(0, version, direct, NULL, NULL));
    LEAVES("registry.write-no-name", F(RtlWriteRegistryValue, ULONG, P, P, ULONG, P, ULONG)(5, L"Software", none, REG_DWORD, &value, 4));
    LEAVES("registry.delete-no-name", F(RtlDeleteRegistryValue, ULONG, P, P)(5, L"Software", none));
    // Windows answers this one's bad place with a status (run A40).
    LEAVES("registry.current-user", if (F(RtlOpenCurrentUser, ULONG, P)(KEY_READ, none) == (LONG)STATUS_ACCESS_VIOLATION)
                                        RaiseException(STATUS_ACCESS_VIOLATION, 0, 0, NULL));
    LEAVES("registry.user-path", F(RtlFormatCurrentUserKeyPath, P)(none));
    HKEY key;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"Software\\Microsoft\\Windows NT\\CurrentVersion", 0, KEY_READ, &key)) return check(FALSE, "registry.open");
    STRING16 s = {28, 30, L"CurrentVersion"};
    BYTE room[64];
    ULONG type, n;
    LEAVES("registry.fallback-type", F(RtlQueryRegistryValueWithFallback, HANDLE, HANDLE, P, ULONG, P, P, P)(key, NULL, &s, sizeof room, none, room, &n));
    LEAVES("registry.fallback-data", F(RtlQueryRegistryValueWithFallback, HANDLE, HANDLE, P, ULONG, P, P, P)(key, NULL, &s, sizeof room, &type, none, &n));
    LEAVES("registry.option", F(LdrQueryImageFileKeyOption, HANDLE, P, ULONG, P, ULONG, P)(key, L"CurrentVersion", REG_SZ, none, 64, &n));
}

static const Part parts[] = {
    {"sid-text", sid_text, FALSE},
    {"sid-copy", sid_copy, TRUE},
    {"sid-array", sid_array, TRUE},
    {"sid-equal", sid_equal, TRUE},
    {"sid-level", sid_level, FALSE},
    {"sid-leaks", sid_leaks, TRUE},
    {"bad-places", bad_places, FALSE},
    {"acl-valid", acl_valid, FALSE},
    {"acl-delete", acl_delete, FALSE},
    {"acl-claim", acl_claim, TRUE},
    {"acl-leaks", acl_leaks, FALSE},
    {"acl-midway", acl_midway, TRUE},
    {"acl-length", acl_length, FALSE},
    {"sd-copy", sd_copy, TRUE},
    {"sd-relative", sd_relative, FALSE},
    {"sd-query", sd_query, FALSE},
    {"sd-partly", sd_partly, FALSE},
    {"sd-unasked", sd_unasked, TRUE},
    {"sd-new", sd_new, FALSE},
    {"sd-set", sd_set, TRUE},
    {"sd-convert", sd_convert, FALSE},
    {"sd-entries", sd_entries, TRUE},
    {"sd-places", sd_places, FALSE},
    {"sd-form", sd_form, TRUE},
    {"sd-leaks", sd_leaks, TRUE},
    {"sd-midway", sd_midway, TRUE},
    {"token-leaks", token_leaks, TRUE},
    {"token-changed", token_changed, FALSE},
    {"boundary-leaks", boundary_leaks, TRUE},
    {"names-append", names_append, TRUE},
    {"names-leaks", names_leaks, TRUE},
    {"registry-leaks", registry_leaks, TRUE},
    {"registry-midway", registry_midway, TRUE},
};

int main(int argc, char **argv) { return run_parts(parts, sizeof parts / sizeof *parts, argc, argv); }
