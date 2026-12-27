// level: crt
// link: advapi32
//
// M11, D1421, self-checking (D49, oracle = no): advapi32.dll when the program's
// memory or handles change while a call runs, or when two threads call at once.
//
// Two ways hold a call up in its middle, on every run:
//   a page   without access that the call touches: the program's handler gives
//            it back and changes there what another thread could have changed;
//   a heap   that this thread has locked (HeapLock): the call waits in its
//            allocation, between a pass that measures and one that writes.
// Where neither can, another thread repeats its call for a while (`beside`).
// What a call must answer is what it would answer if the change had come
// before it or after it.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <wincrypt.h>
#include <aclapi.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// Two pages: the second is without access until its fault, which `act`
/// answers. It may take the access of the first one then.
static BYTE *pages, *page;
static void (*act)(void);
static int faults;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    BYTE *at = (BYTE *)(e->ExceptionRecord->ExceptionInformation[1] & ~(ULONG_PTR)4095);
    // Faults must not come here for ever.
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !act || (at != page && at != pages) || faults == 2)
        return EXCEPTION_CONTINUE_SEARCH;
    DWORD old;
    VirtualProtect(at, 4096, PAGE_READWRITE, &old);
    faults++;
    act();
    return EXCEPTION_CONTINUE_EXECUTION;
}

static void arm(void (*what)(void)) {
    DWORD old;
    faults = 0, act = what;
    VirtualProtect(page, 4096, PAGE_NOACCESS, &old);
}

/// `beside`'s threads: one calls `other`, `READERS` call `question`.
#define READERS 6
static volatile LONG stop, wrong;
static void (*other)(void);
static int (*question)(void);

static DWORD WINAPI repeat(void *unused) {
    (void)unused;
    while (!stop) other();
    return 0;
}

static DWORD WINAPI ask(void *unused) {
    (void)unused;
    while (!stop)
        if (question()) InterlockedIncrement(&wrong);
    return 0;
}

/// How often `f` answers that something is wrong, asked by some threads for
/// `ms` milliseconds beside one that calls `g`. It ends at the first.
static int beside(void (*g)(void), int (*f)(void), DWORD ms) {
    HANDLE t[READERS + 1];
    stop = wrong = 0, other = g, question = f;
    for (int i = 0; i <= READERS; i++) t[i] = CreateThread(NULL, 0, i ? ask : repeat, NULL, 0, NULL);
    for (ULONGLONG end = GetTickCount64() + ms; GetTickCount64() < end && !wrong;) Sleep(1);
    stop = 1;
    WaitForMultipleObjects(READERS + 1, t, TRUE, INFINITE);
    for (int i = 0; i <= READERS; i++) CloseHandle(t[i]);
    return wrong;
}

/// Whether `quick`, which needs no memory, ends while the heap is locked and
/// another thread is in `slow`: true unless `slow` waits for the heap with a
/// lock that `quick` takes. A `slow` that needs no memory just ends. A program
/// that holds its heap may call the DLL.
static HANDLE go[2];
static void (*work[2])(void);

static DWORD WINAPI worker(void *i) {
    WaitForSingleObject(go[(INT_PTR)i], INFINITE);
    work[(INT_PTR)i]();
    return 0;
}

static BOOL apart(void (*slow)(void), void (*quick)(void)) {
    HANDLE t[2];
    work[0] = slow, work[1] = quick;
    for (INT_PTR i = 0; i < 2; i++) {
        go[i] = CreateEventA(NULL, FALSE, FALSE, NULL);
        t[i] = CreateThread(NULL, 0, worker, (void *)i, 0, NULL);
    }
    Sleep(50);
    HeapLock(GetProcessHeap());
    SetEvent(go[0]);
    WaitForSingleObject(t[0], 200);
    SetEvent(go[1]);
    BOOL ended = WaitForSingleObject(t[1], 1000) == WAIT_OBJECT_0;
    HeapUnlock(GetProcessHeap());
    WaitForMultipleObjects(2, t, TRUE, INFINITE);
    for (int i = 0; i < 2; i++) CloseHandle(t[i]), CloseHandle(go[i]);
    return ended;
}

/// Runs `call` on another thread and `change` while that waits in its first
/// allocation.
static void change_held(void (*call)(void), void (*change)(void)) {
    work[0] = call;
    go[0] = CreateEventA(NULL, FALSE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    Sleep(50);
    HeapLock(GetProcessHeap());
    SetEvent(go[0]);
    Sleep(100);
    change();
    HeapUnlock(GetProcessHeap());
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t), CloseHandle(go[0]);
}

// -------------------------------------------------------------------- registry

#define KEY "Software\\minwine-test\\D1421"

static WCHAR value[64];
static char value_a[64];

static void longer(void) {
    wcscpy(value, L"a much longer text than before");
    strcpy(value_a, "a much longer text than before");
}

/// The value that RegSetValue wrote must be a whole string.
static void set_value(BOOL wide) {
    HKEY k;
    RegCreateKeyExA(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    wcscpy(value, L"short");
    strcpy(value_a, "short");
    // The subkey's name is read after the text has been measured.
    if (wide) wcscpy((WCHAR *)page, L"value");
    else strcpy((char *)page, "value");
    arm(longer);
    LSTATUS r = wide ? RegSetValueW(k, (WCHAR *)page, REG_SZ, value, 0) : RegSetValueA(k, (char *)page, REG_SZ, value_a, 0);
    act = NULL;
    HKEY v;
    BYTE data[256];
    DWORD type = 0, size = sizeof data;
    int whole = 0;
    if (r == ERROR_SUCCESS && RegOpenKeyExA(k, "value", 0, KEY_READ, &v) == ERROR_SUCCESS) {
        r = RegQueryValueExW(v, NULL, NULL, &type, data, &size);
        whole = r == ERROR_SUCCESS && type == REG_SZ && size >= 2 && size % 2 == 0 && ((WCHAR *)data)[size / 2 - 1] == 0;
        whole = whole && (!wcscmp((WCHAR *)data, L"short") || !wcscmp((WCHAR *)data, value));
        RegCloseKey(v);
    }
    check(faults == 1 && whole, wide ? "registry.set-value.wide" : "registry.set-value.ansi");
    RegCloseKey(k);
    RegDeleteTreeA(HKEY_CURRENT_USER, "Software\\minwine-test");
}

static void registry_tests(void) {
    set_value(TRUE);
    set_value(FALSE);
}

// ------------------------------------------------------------- key containers

#define CONTAINER "minwine-test-D1421"

static HCRYPTPROV writer, reader;
static HKEY stored;
static BYTE pairs[2][8192];
static DWORD pair_size[2];

/// Makes a pair of `bits` and keeps what minwine stores for it (D1309).
static void new_pair(DWORD bits, int i) {
    HCRYPTKEY k;
    if (CryptGenKey(writer, AT_SIGNATURE, bits << 16 | CRYPT_EXPORTABLE, &k)) CryptDestroyKey(k);
    pair_size[i] = sizeof pairs[i];
    RegQueryValueExA(stored, "Signature", NULL, NULL, pairs[i], &pair_size[i]);
}

/// What another process's CryptGenKey does in the end, without the time that
/// it takes to make a key.
static void replace_pair(void) {
    static int i;
    i = !i;
    RegSetValueExA(stored, "Signature", 0, REG_BINARY, pairs[i], pair_size[i]);
}

/// The container has a pair at every moment.
static int no_pair(void) {
    HCRYPTKEY k;
    if (!CryptGetUserKey(reader, AT_SIGNATURE, &k)) return 1;
    CryptDestroyKey(k);
    return 0;
}

// ------------------------------------------------------------------------ keys

static HCRYPTPROV verify;
static HCRYPTKEY rsa;

static void export_public(void) {
    BYTE blob[1024];
    DWORD n = sizeof blob;
    CryptExportKey(rsa, 0, PUBLICKEYBLOB, 0, blob, &n);
}

static void key_length(void) {
    DWORD bits, n = sizeof bits;
    CryptGetKeyParam(rsa, KP_KEYLEN, (BYTE *)&bits, &n, 0);
}

static void container_name(void) {
    char name[256];
    DWORD n = sizeof name;
    CryptGetProvParam(reader, PP_CONTAINER, (BYTE *)name, &n, 0);
}

static void no_exchange_pair(void) {
    HCRYPTKEY k;
    CryptGetUserKey(verify, AT_KEYEXCHANGE, &k);
}

static void key_tests(void) {
    BOOL ok = CryptAcquireContextA(&verify, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT);
    ok = ok && CryptGenKey(verify, AT_SIGNATURE, 512 << 16 | CRYPT_EXPORTABLE, &rsa);
    CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
    ok = ok && CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_NEWKEYSET);
    check(ok && apart(export_public, key_length), "key.no-memory-under-lock");
    check(ok && apart(container_name, no_exchange_pair), "container.no-memory-under-lock");
    CryptDestroyKey(rsa);
    CryptReleaseContext(verify, 0);
    CryptReleaseContext(reader, 0);
    CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
}

static void container_tests(void) {
    CryptAcquireContextA(&writer, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
    BOOL ok = CryptAcquireContextA(&writer, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_NEWKEYSET);
    ok = ok && CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, 0);
    ok = ok && !RegOpenKeyExA(HKEY_CURRENT_USER, "Software\\Microsoft\\Cryptography\\UserKeys\\" CONTAINER, 0,
                              KEY_ALL_ACCESS | KEY_WOW64_64KEY, &stored);
    new_pair(512, 0);
    new_pair(1024, 1);
    check(ok && pair_size[0] < pair_size[1] && !no_pair(), "container.pair");
    // The pair is replaced by a longer one while it is read.
    check(ok && beside(replace_pair, no_pair, 5000) == 0, "container.replaced-pair");
    RegCloseKey(stored);
    CryptReleaseContext(reader, 0);
    CryptReleaseContext(writer, 0);
    CryptAcquireContextA(&writer, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
}

// -------------------------------------------------------- security descriptors

static const SID_IDENTIFIER_AUTHORITY NT = SECURITY_NT_AUTHORITY;
/// A SID with `n` sub-authorities, which count from 100.
static DWORD put_sid(void *at, BYTE n) {
    InitializeSid(at, (SID_IDENTIFIER_AUTHORITY *)&NT, n);
    for (BYTE i = 0; i < n; i++) *GetSidSubAuthority(at, i) = 100 + i;
    return GetLengthSid(at);
}

/// An ACL of `aces` entries that allow a SID of `n` sub-authorities 1.
static ACL *put_acl(void *at, int aces, BYTE n) {
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD size = sizeof(ACL) + aces * (8 + put_sid(sid, n));
    InitializeAcl(at, size, ACL_REVISION);
    while (aces--) AddAccessAllowedAce(at, ACL_REVISION, 1, sid);
    return at;
}

/// The memory that `p`, an answer in LocalAlloc's memory, has after `at`.
static SIZE_T room(void *p, void *at) {
    return LocalSize(p) - ((BYTE *)at - (BYTE *)p);
}

/// Texts of the same length whose binary forms are of different ones.
#define SHORT_SD "O:S-1-5-21-1111111111-1111111111-1111111111"
#define LONG_SD "O:S-1-5-1-1-1-1-1-1-1-1-1-1-1-1-1-111111111"

static WCHAR text_w[128];
static char text_a[128];
static PSECURITY_DESCRIPTOR made_sd;

static void sd_of_wide(void) {
    ConvertStringSecurityDescriptorToSecurityDescriptorW(text_w, SDDL_REVISION_1, &made_sd, NULL);
}

static void sd_of_ansi(void) {
    ConvertStringSecurityDescriptorToSecurityDescriptorA(text_a, SDDL_REVISION_1, &made_sd, NULL);
}

static void longer_sd(void) {
    strcpy(text_a, LONG_SD);
    for (int i = 0; i <= (int)strlen(LONG_SD); i++) text_w[i] = LONG_SD[i];
}

static void sd_text(void (*call)(void), const char *what) {
    strcpy(text_a, SHORT_SD);
    for (int i = 0; i <= (int)strlen(SHORT_SD); i++) text_w[i] = SHORT_SD[i];
    made_sd = NULL;
    change_held(call, longer_sd);
    check(sizeof SHORT_SD == sizeof LONG_SD && made_sd && IsValidSecurityDescriptor(made_sd) &&
              GetSecurityDescriptorLength(made_sd) <= LocalSize(made_sd),
          what);
    LocalFree(made_sd);
}

/// The program's ACL: its last byte is the page's first one, which each pass
/// over it reads last. The longer ACL that comes in its place then has the
/// same bytes there.
static ACL *old_acl;

static void longer_acl(void) {
    put_acl(old_acl, 8, 15);
}

static void short_acl(void) {
    old_acl = (ACL *)(page + 1 - (sizeof(ACL) + 8 + 12));
    put_acl(old_acl, 1, 1);
}

static void set_entries(void) {
    BYTE sid[SECURITY_MAX_SID_SIZE];
    EXPLICIT_ACCESSA e = {2, GRANT_ACCESS, 0, {0}};
    ACL *made = NULL;
    put_sid(sid, 2);
    BuildTrusteeWithSidA(&e.Trustee, sid);
    short_acl();
    arm(longer_acl);
    DWORD r = SetEntriesInAclA(1, &e, old_acl, &made);
    act = NULL;
    check(faults == 1 && r == ERROR_SUCCESS && IsValidAcl(made) && made->AclSize <= LocalSize(made), "acl.set-entries");
    LocalFree(made);
}

static void build_sd(void) {
    SECURITY_DESCRIPTOR old;
    PSECURITY_DESCRIPTOR made = NULL;
    ULONG size = 0;
    short_acl();
    InitializeSecurityDescriptor(&old, SECURITY_DESCRIPTOR_REVISION);
    SetSecurityDescriptorDacl(&old, TRUE, old_acl, FALSE);
    arm(longer_acl);
    DWORD r = BuildSecurityDescriptorA(NULL, NULL, 0, NULL, 0, NULL, &old, &size, &made);
    act = NULL;
    check(faults == 1 && r == ERROR_SUCCESS && IsValidSecurityDescriptor(made) && size <= LocalSize(made) &&
              GetSecurityDescriptorLength(made) <= size,
          "sd.build");
    LocalFree(made);
}

/// The ACL has eight entries, or its header says one: one store changes it.
static BYTE eight[1024];
static char file_name[MAX_PATH];

static void switch_acl(void) {
    static DWORD i, header[2] = {(sizeof(ACL) + 8 + 68) | 1 << 16, (sizeof(ACL) + 8 * (8 + 68)) | 8 << 16};
    *(volatile DWORD UNALIGNED *)&((ACL *)eight)->AclSize = header[i++ % 2];
}

static int damaged(void) {
    DWORD r = SetNamedSecurityInfoA(file_name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, (ACL *)eight, NULL);
    // A header read half before the store and half after it is no valid ACL's.
    return (r && r != ERROR_INVALID_ACL) || !HeapValidate(GetProcessHeap(), 0, NULL);
}

static void set_named(void) {
    GetTempPathA(sizeof file_name, file_name);
    strcat(file_name, "m11_advapi32_races.tmp");
    CloseHandle(CreateFileA(file_name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    put_acl(eight, 8, 15);
    check(!damaged() && beside(switch_acl, damaged, 3000) == 0, "acl.set-named");
    DeleteFileA(file_name);
}

/// An entry has room for a longer SID than it has first.
static BYTE wide_acl[256];
static ULONG entries;
static EXPLICIT_ACCESSA *list;

static SID *entry_sid(void) {
    return (SID *)(wide_acl + sizeof(ACL) + 8);
}

static void longer_sid(void) {
    put_sid(entry_sid(), 15);
}

static void get_entries(void) {
    GetExplicitEntriesFromAclA((ACL *)wide_acl, &entries, &list);
}

static void explicit_entries(void) {
    put_acl(wide_acl, 1, 15);
    put_sid(entry_sid(), 1);
    list = NULL;
    change_held(get_entries, longer_sid);
    check(list && entries == 1 && GetLengthSid((PSID)list->Trustee.ptstrName) <= room(list, list->Trustee.ptstrName),
          "acl.explicit-entries");
    LocalFree(list);
}

/// The descriptor's text names an owner that it had.
static BYTE own_sid[SECURITY_MAX_SID_SIZE + 64];
static SECURITY_DESCRIPTOR absolute;
static char *sd_string;

static void longer_owner(void) {
    put_sid(own_sid, 15);
}

static void to_string(void) {
    ConvertSecurityDescriptorToStringSecurityDescriptorA(&absolute, SDDL_REVISION_1, OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION,
                                                         &sd_string, NULL);
}

static void sd_to_string(void) {
    static BYTE group[SECURITY_MAX_SID_SIZE];
    char *want[2];
    put_sid(group, 15);
    InitializeSecurityDescriptor(&absolute, SECURITY_DESCRIPTOR_REVISION);
    SetSecurityDescriptorOwner(&absolute, own_sid, FALSE);
    SetSecurityDescriptorGroup(&absolute, group, FALSE);
    for (int i = 0; i < 2; i++) {
        put_sid(own_sid, i ? 1 : 15);
        to_string();
        want[i] = sd_string;
    }
    sd_string = NULL;
    change_held(to_string, longer_owner);
    check(sd_string && (!strcmp(sd_string, want[0]) || !strcmp(sd_string, want[1])), "sd.to-string");
    LocalFree(sd_string), LocalFree(want[0]), LocalFree(want[1]);
}

/// A trustee's SID, whose first byte is on the first page. Its header is read;
/// the call that reads it again finds a longer one.
static void header_again(void) {
    DWORD old;
    if (faults == 1) VirtualProtect(pages, 4096, PAGE_NOACCESS, &old);
    else put_sid(page - 1, 15);
}

static void trustee_sid(void) {
    EXPLICIT_ACCESSA e = {2, GRANT_ACCESS, 0, {0}};
    ACL *made = NULL;
    ACCESS_ALLOWED_ACE *a = NULL;
    DWORD old;
    put_sid(page - 1, 1);
    BuildTrusteeWithSidA(&e.Trustee, page - 1);
    arm(header_again);
    DWORD r = SetEntriesInAclA(1, &e, NULL, &made);
    act = NULL;
    VirtualProtect(pages, 4096, PAGE_READWRITE, &old);
    BOOL ok = r == ERROR_SUCCESS && GetAce(made, 0, (void **)&a);
    check(ok && GetLengthSid(&a->SidStart) <= a->Header.AceSize - 8u, "sid.trustee");
    LocalFree(made);
}

// ----------------------------------------------------------------- conditions

/// Conditions of the same length whose binary forms are of different ones.
#define NUMBER L"(@User.a == 111111111111111)"
#define STRING L"(@User.a == \"1111111111111\")"

static BYTE cond_acl[2][512];
static WCHAR condition[64];
static int into;

static void add_condition(void) {
    BYTE sid[SECURITY_MAX_SID_SIZE];
    DWORD length;
    put_sid(sid, 1);
    memset(cond_acl[into], 0, sizeof cond_acl[into]);
    InitializeAcl((ACL *)cond_acl[into], sizeof cond_acl[into], ACL_REVISION);
    AddConditionalAce((ACL *)cond_acl[into], ACL_REVISION, 0, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, 1, sid, condition, &length);
}

static void string_condition(void) {
    wcscpy(condition, STRING);
}

static void conditions(void) {
    int same = 0;
    into = 0;
    wcscpy(condition, NUMBER);
    change_held(add_condition, string_condition);
    into = 1;
    for (int i = 0; i < 2; i++) {
        wcscpy(condition, i ? STRING : NUMBER);
        add_condition();
        same += ((ACL *)cond_acl[1])->AceCount == 1 && !memcmp(cond_acl[0], cond_acl[1], sizeof cond_acl[0]);
    }
    check(sizeof NUMBER == sizeof STRING && same == 1, "condition.add");
}

/// A condition's number is a small one or a long one.
static BYTE binary[256], *number;
static DWORD binary_size;
static BOOL(WINAPI *text_of)(BYTE *, DWORD, DWORD, WCHAR **);

static void switch_number(void) {
    static int i;
    *(volatile ULONGLONG UNALIGNED *)number = i++ % 2 ? 1 : 0x1111111111111111;
}

static int text_too_long(void) {
    WCHAR *text;
    if (!text_of(binary, binary_size, 0, &text)) return 1;
    int wrong = 2 * (wcslen(text) + 1) > LocalSize(text);
    LocalFree(text);
    return wrong;
}

static void condition_string(void) {
    // The entry's condition is after its SID.
    ACCESS_ALLOWED_CALLBACK_ACE *a = (ACCESS_ALLOWED_CALLBACK_ACE *)(cond_acl[1] + sizeof(ACL));
    text_of = (void *)GetProcAddress(GetModuleHandleA("advapi32.dll"), "GetStringConditionFromBinary");
    into = 1;
    wcscpy(condition, L"(@User.a == 1)");
    add_condition();
    BYTE *from = (BYTE *)&a->SidStart + GetLengthSid(&a->SidStart);
    binary_size = a->Header.AceSize - (DWORD)(from - (BYTE *)a);
    memcpy(binary, from, binary_size);
    for (DWORD i = 0; i + 8 <= binary_size; i++)
        if (!memcmp(binary + i, "\1\0\0\0\0\0\0\0", 8)) number = binary + i;
    check(number && !text_too_long() && beside(switch_number, text_too_long, 3000) == 0, "condition.text");
}

static void security_tests(void) {
    sd_text(sd_of_wide, "sd.from-string.wide");
    sd_text(sd_of_ansi, "sd.from-string.ansi");
    sd_to_string();
    build_sd();
    set_entries();
    explicit_entries();
    trustee_sid();
}

static void condition_tests(void) {
    conditions();
    condition_string();
}

/// With an argument, only that part: a failing one can end the process.
int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } parts[] = {{"registry", registry_tests}, {"container", container_tests}, {"key", key_tests},
                 {"security", security_tests},
                 {"named", set_named},
                 {"condition", condition_tests}};
    AddVectoredExceptionHandler(1, handler);
    pages = VirtualAlloc(NULL, 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    page = pages + 4096;
    for (size_t i = 0; i < sizeof parts / sizeof *parts; i++)
        if (argc < 2 || !strcmp(argv[1], parts[i].name)) parts[i].run();
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
