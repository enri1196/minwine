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
//
// With the argument `own`: the checks that Windows itself does not pass (native
// runs 52146788941, 52150693778 and 52175076106): it stores a cut text, reads a
// trustee's SID and, in a 64-bit process, an ACL twice, and has moments in which
// a credential that is written again is not there. A 64-bit process sets a part
// of the hash that has the handle by then, and LsaDelete spoils the handle of
// another account or, in a 32-bit process, faults. minwine's answers are whole
// there too.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <wincrypt.h>
#include <aclapi.h>
#include <sddl.h>
#include <ntsecapi.h>
#include <wincred.h>
#include <winsvc.h>
#include <lmcons.h>
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// What a check that failed has found.
#define SAY(ok, ...) ((ok) ? (void)0 : (void)(printf("  "), printf(__VA_ARGS__), printf("\n")))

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

/// A fault that ends the process, without an address of this run.
static LONG WINAPI last_words(EXCEPTION_POINTERS *e) {
    HMODULE m = NULL;
    char name[MAX_PATH] = "?";
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       e->ExceptionRecord->ExceptionAddress, &m);
    if (m) GetModuleFileNameA(m, name, sizeof name);
    printf("  exception %#lx in %s\n", e->ExceptionRecord->ExceptionCode, strrchr(name, '\\') ? strrchr(name, '\\') + 1 : name);
    fflush(stdout);
    return EXCEPTION_EXECUTE_HANDLER;
}

static void arm(void (*what)(void)) {
    DWORD old;
    faults = 0, act = what;
    VirtualProtect(page, 4096, PAGE_NOACCESS, &old);
}

/// `beside`'s threads: one calls `other`, `READERS` call `question`.
#define READERS 6
static int readers = READERS;
/// The milliseconds between two calls of a thread: Windows' service manager has
/// stopped answering for minutes when threads called without any (native runs
/// 52150693778 and 52157531892).
static DWORD rest;
static volatile LONG stop, wrong;
static void (*other)(void);
static int (*question)(void);

static DWORD WINAPI repeat(void *unused) {
    (void)unused;
    while (!stop) {
        other();
        if (rest) Sleep(rest);
    }
    return 0;
}

static DWORD WINAPI ask(void *unused) {
    (void)unused;
    while (!stop) {
        if (question()) InterlockedIncrement(&wrong);
        if (rest) Sleep(rest);
    }
    return 0;
}

/// How often `f` answers that something is wrong, asked by some threads for
/// `ms` milliseconds beside one that calls `g`. It ends at the first.
static int beside(void (*g)(void), int (*f)(void), DWORD ms) {
    HANDLE t[READERS + 1];
    stop = wrong = 0, other = g, question = f;
    for (int i = 0; i <= readers; i++) t[i] = CreateThread(NULL, 0, i ? ask : repeat, NULL, 0, NULL);
    for (ULONGLONG end = GetTickCount64() + ms; GetTickCount64() < end && !wrong;) Sleep(1);
    stop = 1;
    for (int i = 0; i <= readers; i++) {
        SAY(!WaitForSingleObject(t[i], 20000), "the thread that %s is still in its call", i ? "asks" : "changes");
        fflush(stdout);
        WaitForSingleObject(t[i], INFINITE);
        CloseHandle(t[i]);
    }
    return wrong;
}

static HANDLE go[2];
static void (*work[2])(void);

static DWORD WINAPI worker(void *i) {
    WaitForSingleObject(go[(INT_PTR)i], INFINITE);
    work[(INT_PTR)i]();
    return 0;
}

/// A thread that has locked the heap calls `quick` while another is in `slow`.
/// When `slow` waits for the heap with a lock that `quick` takes, both wait for
/// ever: the check fails and the process ends.
static DWORD WINAPI owner(void *unused) {
    (void)unused;
    HeapLock(GetProcessHeap());
    SetEvent(go[0]);
    Sleep(200);
    work[1]();
    HeapUnlock(GetProcessHeap());
    return 0;
}

static void apart(BOOL ok, void (*slow)(void), void (*quick)(void), const char *what) {
    HANDLE t[2];
    char line[80];
    snprintf(line, sizeof line, "check %s no\n", what);
    work[0] = slow, work[1] = quick;
    go[0] = CreateEventA(NULL, FALSE, FALSE, NULL);
    t[0] = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    Sleep(50);
    t[1] = CreateThread(NULL, 0, owner, NULL, 0, NULL);
    if (WaitForMultipleObjects(2, t, TRUE, 5000) == WAIT_TIMEOUT) {
        // Without the heap, which is locked for good.
        DWORD n;
        WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, strlen(line), &n, NULL);
        TerminateProcess(GetCurrentProcess(), 1);
    }
    for (int i = 0; i < 2; i++) CloseHandle(t[i]);
    CloseHandle(go[0]);
    check(ok, what);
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
    BYTE data[256] = {0};
    DWORD type = 0, size = sizeof data;
    int whole = 0;
    if (r == ERROR_SUCCESS && RegOpenKeyExA(k, "value", 0, KEY_READ, &v) == ERROR_SUCCESS) {
        r = RegQueryValueExW(v, NULL, NULL, &type, data, &size);
        whole = r == ERROR_SUCCESS && type == REG_SZ && size >= 2 && size % 2 == 0 && ((WCHAR *)data)[size / 2 - 1] == 0;
        whole = whole && (!wcscmp((WCHAR *)data, L"short") || !wcscmp((WCHAR *)data, value));
        RegCloseKey(v);
    }
    SAY(whole, "faults %d result %ld type %lu size %lu text %.*ls", faults, r, type, size, (int)(size / 2), (WCHAR *)data);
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

/// Makes a pair of `bits` and keeps what minwine stores for it (D1309). Windows
/// has its containers elsewhere: there `stored` is NULL.
static void new_pair(DWORD bits, int i) {
    HCRYPTKEY k;
    if (CryptGenKey(writer, AT_SIGNATURE, bits << 16 | CRYPT_EXPORTABLE, &k)) CryptDestroyKey(k);
    pair_size[i] = sizeof pairs[i];
    RegQueryValueExA(stored, "Signature", NULL, NULL, pairs[i], &pair_size[i]);
}

/// What another process's CryptGenKey does in the end, without the time that
/// it takes to make a key where it can be done.
static void replace_pair(void) {
    static int i;
    i = !i;
    if (!stored) {
        new_pair(i ? 1024 : 512, i);
        return;
    }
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

static HCRYPTPROV aes;
static HCRYPTKEY in_use;
/// Has a key of another cipher its handle?
static BOOL replaced;

/// Destroys the key and makes others, until one of them has its handle.
static void replace_key(void) {
    HCRYPTKEY k;
    CryptDestroyKey(in_use);
    replaced = FALSE;
    for (int i = 0; !replaced && i < 200 && CryptGenKey(aes, CALG_AES_128, 0, &k); i++) replaced = k == in_use;
}

/// The key is replaced while CryptEncrypt reads the text. It works with the one
/// or the other or fails: a text that it says to have encrypted is.
static void replaced_key(void) {
    CryptAcquireContextA(&aes, NULL, NULL, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
    BOOL ok = CryptGenKey(aes, CALG_DES, 0, &in_use);
    SAY(ok, "no key: error %#lx", GetLastError());
    memcpy(page, "secret", 7);
    DWORD n = 7;
    arm(replace_key);
    BOOL done = CryptEncrypt(in_use, 0, TRUE, 0, page, &n, 4096);
    DWORD error = done ? 0 : GetLastError();
    act = NULL;
    BOOL plain = !memcmp(page, "secret", 7);
    SAY(faults == 1 && !(done && plain), "faults %d handle again %d error %#lx length %lu plain %d", faults, replaced, error, n, plain);
    check(ok && faults == 1 && !(done && plain), "key.replaced");
    CryptReleaseContext(aes, 0);
}

static void key_tests(void) {
    replaced_key();
    BOOL ok = CryptAcquireContextA(&verify, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT);
    ok = ok && CryptGenKey(verify, AT_SIGNATURE, 512 << 16 | CRYPT_EXPORTABLE, &rsa);
    CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
    ok = ok && CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_NEWKEYSET);
    SAY(ok, "no key: error %#lx", GetLastError());
    apart(ok, export_public, key_length, "key.no-memory-under-lock");
    apart(ok, container_name, no_exchange_pair, "container.no-memory-under-lock");
    CryptDestroyKey(rsa);
    CryptReleaseContext(verify, 0);
    CryptReleaseContext(reader, 0);
    CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
}

static void container_tests(void) {
    CryptAcquireContextA(&writer, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_DELETEKEYSET);
    BOOL ok = CryptAcquireContextA(&writer, CONTAINER, NULL, PROV_RSA_FULL, CRYPT_NEWKEYSET);
    stored = NULL;
    RegOpenKeyExA(HKEY_CURRENT_USER, "Software\\Microsoft\\Cryptography\\UserKeys\\" CONTAINER, 0,
                  KEY_ALL_ACCESS | KEY_WOW64_64KEY, &stored);
    new_pair(512, 0);
    new_pair(1024, 1);
    ok = ok && CryptAcquireContextA(&reader, CONTAINER, NULL, PROV_RSA_FULL, 0);
    SAY(ok && !no_pair(), "error %#lx", GetLastError());
    check(ok && (!stored || pair_size[0] < pair_size[1]) && !no_pair(), "container.pair");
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

/// The program's ACL: its last number is the page's first one, which each pass
/// over it reads last. The longer ACL that comes in its place then has the
/// same number there.
static ACL *old_acl;

static void longer_acl(void) {
    put_acl(old_acl, 8, 15);
}

static void short_acl(void) {
    old_acl = (ACL *)(page + 4 - (sizeof(ACL) + 8 + 12));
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
    BOOL ok = r == ERROR_SUCCESS && IsValidAcl(made) && made->AclSize <= LocalSize(made);
    SAY(ok, "faults %d result %lu size %d of %d", faults, r, made ? made->AclSize : -1, made ? (int)LocalSize(made) : -1);
    check(faults == 1 && ok, "acl.set-entries");
    LocalFree(made);
}

static void build_sd(void) {
    PSECURITY_DESCRIPTOR made = NULL;
    ULONG size = 0;
    short_acl();
    // The old descriptor is a self-relative one (Learn), its ACL at its end.
    SECURITY_DESCRIPTOR_RELATIVE *old = (SECURITY_DESCRIPTOR_RELATIVE *)old_acl - 1;
    *old = (SECURITY_DESCRIPTOR_RELATIVE){SECURITY_DESCRIPTOR_REVISION, 0, SE_SELF_RELATIVE | SE_DACL_PRESENT, 0, 0, 0, sizeof *old};
    arm(longer_acl);
    DWORD r = BuildSecurityDescriptorA(NULL, NULL, 0, NULL, 0, NULL, old, &size, &made);
    act = NULL;
    BOOL ok = r == ERROR_SUCCESS && IsValidSecurityDescriptor(made) && size <= LocalSize(made) &&
              GetSecurityDescriptorLength(made) <= size;
    SAY(ok, "faults %d result %lu size %lu of %d", faults, r, size, made ? (int)LocalSize(made) : -1);
    check(faults == 1 && ok, "sd.build");
    LocalFree(made);
}

/// The ACL has eight entries, or its header says one: one store changes it.
static BYTE eight[1024];
static char file_name[MAX_PATH];

static void switch_acl(void) {
    static DWORD i, header[2] = {(sizeof(ACL) + 8 + 68) | 1 << 16, (sizeof(ACL) + 8 * (8 + 68)) | 8 << 16};
    *(volatile DWORD UNALIGNED *)&((ACL *)eight)->AclSize = header[i++ % 2];
}

static volatile DWORD said;

static int damaged(void) {
    DWORD r = SetNamedSecurityInfoA(file_name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, NULL, NULL, (ACL *)eight, NULL);
    // A header read half before the store and half after it is no valid ACL's:
    // Windows calls that a small buffer (native run 52150693778).
    int bad = (r && r != ERROR_INVALID_ACL && r != ERROR_INSUFFICIENT_BUFFER) || !HeapValidate(GetProcessHeap(), 0, NULL);
    if (bad) said = r;
    return bad;
}

static void set_named(void) {
    GetTempPathA(sizeof file_name, file_name);
    strcat(file_name, "m11_advapi32_races.tmp");
    CloseHandle(CreateFileA(file_name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    put_acl(eight, 8, 15);
    BOOL alone = !damaged(), ok = alone && beside(switch_acl, damaged, 3000) == 0;
    SAY(ok, "alone %d result %lu", alone, said);
    check(ok, "acl.set-named");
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
    BOOL ok = r == ERROR_SUCCESS && GetAce(made, 0, (void **)&a) && GetLengthSid(&a->SidStart) <= a->Header.AceSize - 8u;
    SAY(ok, "faults %d result %lu entry %s", faults, r, a ? "there" : "not there");
    check(ok, "sid.trustee");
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
    explicit_entries();
}

static void old_acl_tests(void) {
    build_sd();
    set_entries();
}

static void condition_tests(void) {
    conditions();
    condition_string();
}

// ---------------------------------------------------------------- the stores
// What advapi32 keeps in the prefix: services, event logs, the LSA's accounts,
// credentials. Two threads change or read them at once.

/// Runs `f(0)` to `f(n - 1)`, each on a thread of its own, at the same time.
static void (*each)(int);
static HANDLE all_go;

static DWORD WINAPI one_of(void *i) {
    WaitForSingleObject(all_go, INFINITE);
    each((INT_PTR)i);
    return 0;
}

static void together(void (*f)(int), int n) {
    HANDLE t[8];
    each = f;
    all_go = CreateEventA(NULL, TRUE, FALSE, NULL);
    for (INT_PTR i = 0; i < n; i++) t[i] = CreateThread(NULL, 0, one_of, (void *)i, 0, NULL);
    Sleep(5);
    SetEvent(all_go);
    WaitForMultipleObjects(n, t, TRUE, INFINITE);
    for (int i = 0; i < n; i++) CloseHandle(t[i]);
    CloseHandle(all_go);
}

static SC_HANDLE manager, made[4], fixed;
static DWORD tags[4];

static SC_HANDLE make_service(const char *name, const char *group, DWORD *tag) {
    return CreateServiceA(manager, name, NULL, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START,
                          SERVICE_ERROR_IGNORE, "x.exe", group, tag, NULL, NULL, NULL);
}

/// The service that is there all the time, also when a process that ended early
/// has left it.
static SC_HANDLE the_service(void) {
    SC_HANDLE h = make_service("m11_race_zzz", NULL, NULL);
    return h ? h : OpenServiceA(manager, "m11_race_zzz", SERVICE_ALL_ACCESS);
}

static BOOL drop_service(SC_HANDLE h) {
    BOOL ok = DeleteService(h);
    CloseServiceHandle(h);
    return ok;
}

static void make_same(int i) {
    made[i] = make_service("m11_race_same", NULL, NULL);
}

static void make_tagged(int i) {
    char name[] = "m11_race_tag0";
    name[12] += i;
    made[i] = make_service(name, "m11_race_group", &tags[i]);
}

static void created_once(void) {
    BOOL ok = TRUE;
    for (int round = 0; ok && round < 20; round++) {
        int n = 0;
        together(make_same, 4);
        for (int i = 0; i < 4; i++) n += made[i] != NULL;
        ok = n == 1;
        for (int i = 0; i < 4; i++) if (made[i]) DeleteService(made[i]);
        for (int i = 0; i < 4; i++) if (made[i]) CloseServiceHandle(made[i]);
    }
    check(ok, "service.created-once");
}

static void different_tags(void) {
    BOOL ok = TRUE;
    for (int round = 0; ok && round < 20; round++) {
        together(make_tagged, 2);
        ok = made[0] && made[1] && tags[0] != tags[1];
        for (int i = 0; i < 2; i++) drop_service(made[i]);
    }
    check(ok, "service.tags");
}

static void come_and_go(void) {
    drop_service(make_service("m11_race_aaa", NULL, NULL));
}

/// Whether the service that is there all the time is missing from the list.
static int not_listed(void) {
    static __thread union {
        ENUM_SERVICE_STATUSA list[1];
        BYTE room[65536];
    } all;
    DWORD need, n = 0, resume = 0;
    if (!EnumServicesStatusA(manager, SERVICE_WIN32, SERVICE_STATE_ALL, all.list, sizeof all, &need, &n, &resume)) return 1;
    for (DWORD i = 0; i < n; i++)
        if (!strcmp(all.list[i].lpServiceName, "m11_race_zzz")) return 0;
    return 1;
}

/// One thread sets the owner and reads it back, the other the group.
static volatile LONG lost;
static char user_sddl[2][256];

/// Descriptors of the user and of the administrators: what a program may set.
static void user_descriptors(void) {
    HANDLE t;
    DWORD_PTR room[32];
    DWORD need;
    char *sid;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    GetTokenInformation(t, TokenUser, room, sizeof room, &need);
    ConvertSidToStringSidA(((TOKEN_USER *)room)->User.Sid, &sid);
    snprintf(user_sddl[0], sizeof user_sddl[0], "O:%sG:%s", sid, sid);
    strcpy(user_sddl[1], "O:BAG:BA");
    LocalFree(sid), CloseHandle(t);
}

static void set_part(int i) {
    static const SECURITY_INFORMATION part[] = {OWNER_SECURITY_INFORMATION, GROUP_SECURITY_INFORMATION};
    for (int round = 0; round < 100 && !lost; round++) {
        PSECURITY_DESCRIPTOR sd;
        BYTE got[256];
        DWORD need;
        BOOL is;
        PSID want, has = NULL;
        ConvertStringSecurityDescriptorToSecurityDescriptorA(user_sddl[round % 2], 1, &sd, NULL);
        BOOL set = SetServiceObjectSecurity(fixed, part[i], sd);
        SAY(set, "part %d round %d error %lu", i, round, GetLastError());
        QueryServiceObjectSecurity(fixed, part[i], got, sizeof got, &need);
        i ? GetSecurityDescriptorGroup(sd, &want, &is) : GetSecurityDescriptorOwner(sd, &want, &is);
        i ? GetSecurityDescriptorGroup(got, &has, &is) : GetSecurityDescriptorOwner(got, &has, &is);
        if (!has || !EqualSid(has, want)) InterlockedIncrement(&lost);
        LocalFree(sd);
    }
}

static void query_status(void) {
    SERVICE_STATUS st;
    QueryServiceStatus(fixed, &st);
}

static void close_none(void) {
    CloseServiceHandle((SC_HANDLE)8);
}

/// A request's buffer is the program's again once the handle is closed. Another
/// thread that makes a service is in the middle of telling it then.
static SC_HANDLE watching;
static HANDLE do_close, is_closed;
static DWORD asking;

static VOID CALLBACK told(void *p) {
    (void)p;
}

static void close_meanwhile(void) {
    if (GetCurrentThreadId() == asking) return;
    SetEvent(do_close);
    WaitForSingleObject(is_closed, 5000);
}

static DWORD WINAPI make_other(void *unused) {
    (void)unused;
    drop_service(make_service("m11_race_other", NULL, NULL));
    SetEvent(do_close);
    return 0;
}

static void notify_closed(void) {
    SERVICE_NOTIFYA *n = (SERVICE_NOTIFYA *)page;
    ZeroMemory(n, sizeof *n);
    n->dwVersion = SERVICE_NOTIFY_STATUS_CHANGE, n->pfnNotifyCallback = told;
    n->dwNotificationStatus = 0x5A5A5A5A;
    asking = GetCurrentThreadId();
    do_close = CreateEventA(NULL, FALSE, FALSE, NULL), is_closed = CreateEventA(NULL, FALSE, FALSE, NULL);
    BYTE after[sizeof *n];
    watching = OpenSCManagerA(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    DWORD r = NotifyServiceStatusChangeA(watching, SERVICE_NOTIFY_CREATED, n);
    arm(close_meanwhile);
    HANDLE t = CreateThread(NULL, 0, make_other, NULL, 0, NULL);
    WaitForSingleObject(do_close, INFINITE);
    BOOL closed = CloseServiceHandle(watching);
    DWORD old;
    VirtualProtect(page, 4096, PAGE_READWRITE, &old);
    memcpy(after, n, sizeof after);
    SetEvent(is_closed);
    WaitForSingleObject(t, INFINITE);
    Sleep(200);
    act = NULL;
    SAY(closed, "result %lu closed %d", r, closed);
    check(r == ERROR_SUCCESS && closed && !memcmp(after, n, sizeof after), "service.notify-closed");
    SleepEx(0, TRUE);
    CloseHandle(t), CloseHandle(do_close), CloseHandle(is_closed);
}

/// What Windows answered when it was asked (native run 52144912557).
static int calls[2];

static VOID CALLBACK first_told(void *p) {
    (void)p, calls[0]++;
}

static VOID CALLBACK then_told(void *p) {
    (void)p, calls[1]++;
}

static SERVICE_NOTIFYA asks(void) {
    calls[0] = calls[1] = 0;
    return (SERVICE_NOTIFYA){.dwVersion = SERVICE_NOTIFY_STATUS_CHANGE, .pfnNotifyCallback = first_told, .dwNotificationStatus = 77};
}

static void as_windows(void) {
    SERVICE_NOTIFYA n = asks(), m = asks();
    SERVICE_STATUS st = {0}, st2 = {0};
    SC_HANDLE h = OpenServiceA(manager, "m11_race_zzz", SERVICE_ALL_ACCESS);
    DWORD r = NotifyServiceStatusChangeA(h, SERVICE_NOTIFY_STOPPED, &n);
    n.pfnNotifyCallback = then_told;
    SleepEx(500, TRUE);
    check(!r && !calls[0] && calls[1] == 1 && !n.dwNotificationStatus, "service.callback-of-the-buffer");
    r = NotifyServiceStatusChangeA(h, SERVICE_NOTIFY_RUNNING, &n);
    check(!r && !NotifyServiceStatusChangeA(h, SERVICE_NOTIFY_PAUSED, &m), "service.two-requests");
    CloseServiceHandle(h);
    h = OpenServiceA(manager, "m11_race_zzz", SERVICE_ALL_ACCESS);
    n = asks();
    r = NotifyServiceStatusChangeA(h, SERVICE_NOTIFY_STOPPED, &n);
    Sleep(500);
    CloseServiceHandle(h);
    SleepEx(500, TRUE);
    check(!r && !calls[0], "service.closed-before-the-call");
    h = OpenServiceA(manager, "m11_race_zzz", SERVICE_ALL_ACCESS);
    BOOL ok = ChangeServiceConfigA(h, SERVICE_WIN32_SHARE_PROCESS, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, NULL, NULL, NULL, NULL,
                                   NULL, NULL, NULL);
    QueryServiceStatus(h, &st), QueryServiceStatus(fixed, &st2);
    check(ok && st.dwServiceType == SERVICE_WIN32_SHARE_PROCESS && st2.dwServiceType == SERVICE_WIN32_SHARE_PROCESS, "service.type");
    CloseServiceHandle(h);
    check(!OpenServiceA(manager, NULL, SERVICE_QUERY_STATUS) && GetLastError() == ERROR_INVALID_ADDRESS, "service.no-name");
}

/// A process has one try: of two at once, one is told so.
static DWORD first_try;

static VOID WINAPI service_main(DWORD n, char **args) {
    (void)n, (void)args;
}

static void dispatch(void) {
    SERVICE_TABLE_ENTRYA table[2] = {{(char *)"x", service_main}, {0}};
    first_try = StartServiceCtrlDispatcherA(table) ? 0 : GetLastError();
}

static void one_try(void) {
    SERVICE_TABLE_ENTRYA *table = (SERVICE_TABLE_ENTRYA *)page;
    ZeroMemory(table, 2 * sizeof *table);
    table->lpServiceName = (char *)"x", table->lpServiceProc = service_main;
    arm(dispatch);
    DWORD second = StartServiceCtrlDispatcherA(table) ? 0 : GetLastError();
    act = NULL;
    // The call that was first has the try, though it was not done.
    BOOL ok = first_try == ERROR_SERVICE_ALREADY_RUNNING && second == ERROR_FAILED_SERVICE_CONTROLLER_CONNECT;
    SAY(ok, "faults %d errors %lu and %lu", faults, first_try, second);
    check(faults == 1 && ok,
          "service.one-try");
}

static void service_tests(void) {
    manager = OpenSCManagerA(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    fixed = the_service();
    created_once();
    different_tags();
    // Fewer than elsewhere: a 32-bit process on Windows took minutes with six.
    readers = 2, rest = 1;
    check(!not_listed() && beside(come_and_go, not_listed, 3000) == 0, "service.enumeration");
    readers = READERS, rest = 0;
    user_descriptors();
    together(set_part, 2);
    check(!lost, "service.security");
    notify_closed();
    as_windows();
    one_try();
    drop_service(fixed);
    CloseServiceHandle(manager);
}

static void service_heap_tests(void) {
    manager = OpenSCManagerA(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    fixed = the_service();
    apart(fixed != NULL, query_status, close_none, "service.no-memory-under-lock");
    drop_service(fixed);
    CloseServiceHandle(manager);
}

// ----------------------------------------------------------------- event logs

/// The event a program asked to be told by is closed, and its number is that of
/// another event now.
static HANDLE source, event_log;

static void event_handle(void) {
    HANDLE told_by = CreateEventA(NULL, FALSE, FALSE, NULL), other_event = NULL;
    BOOL ok = NotifyChangeEventLog(event_log, told_by);
    CloseHandle(told_by);
    HANDLE some[64];
    int n = 0;
    while (n < 64 && other_event != told_by) other_event = some[n++] = CreateEventA(NULL, TRUE, TRUE, NULL);
    ReportEventA(source, EVENTLOG_SUCCESS, 0, 1, NULL, 0, 0, NULL, NULL);
    for (int i = 0; i < n; i++) ok &= WaitForSingleObject(some[i], 0) == WAIT_OBJECT_0;
    check(ok, "eventlog.event-handle");
    while (n) CloseHandle(some[--n]);
}

/// Every record once, whoever reads it.
#define RECORDS 60
static volatile LONG seen[RECORDS + 1];

static void read_on(int i) {
    (void)i;
    union {
        EVENTLOGRECORD record;
        char room[800];
    } b;
    DWORD got, need;
    while (ReadEventLogA(event_log, EVENTLOG_SEQUENTIAL_READ | EVENTLOG_FORWARDS_READ, 0, &b, sizeof b, &got, &need))
        for (DWORD at = 0; at < got; at += ((EVENTLOGRECORD *)(b.room + at))->Length) {
            DWORD id = ((EVENTLOGRECORD *)(b.room + at))->EventID;
            if (!strcmp(b.room + at + sizeof b.record, "m11_race") && id && id <= RECORDS) InterlockedIncrement(&seen[id]);
        }
}

static void eventlog_tests(void) {
    source = RegisterEventSourceA(NULL, "m11_race");
    event_log = OpenEventLogA(NULL, "Application");
    ClearEventLogA(event_log, NULL);
    CloseEventLog(event_log);
    event_log = OpenEventLogA(NULL, "Application");
    event_handle();
    for (int i = 2; i <= RECORDS; i++) ReportEventA(source, EVENTLOG_SUCCESS, 0, i, NULL, 0, 0, NULL, NULL);
    Sleep(500);
    together(read_on, 2);
    BOOL ok = TRUE;
    for (int i = 1; i <= RECORDS; i++) {
        SAY(seen[i] == 1, "record %d read %ld times", i, seen[i]);
        ok &= seen[i] == 1;
    }
    check(ok, "eventlog.sequential-read");
    CloseEventLog(event_log), DeregisterEventSource(source);
}

// ------------------------------------------------------------------- accounts

static LSA_HANDLE policy, accounts[4];
static BYTE account_sid[SECURITY_MAX_SID_SIZE], other_sid[SECURITY_MAX_SID_SIZE];
static NTSTATUS(NTAPI *create_account)(LSA_HANDLE, PSID, ACCESS_MASK, LSA_HANDLE *);

static LSA_UNICODE_STRING right_name(int i) {
    static WCHAR names[2][32] = {L"SeBackupPrivilege", L"SeRestorePrivilege"};
    return (LSA_UNICODE_STRING){wcslen(names[i]) * 2, sizeof names[i], names[i]};
}

static void add_right(int i) {
    LSA_UNICODE_STRING name = right_name(i);
    LsaAddAccountRights(policy, account_sid, &name, 1);
}

static void both_rights(void) {
    BOOL ok = TRUE;
    for (int round = 0; ok && round < 60; round++) {
        LSA_UNICODE_STRING *list;
        ULONG n = 0;
        together(add_right, 2);
        ok = LsaEnumerateAccountRights(policy, account_sid, &list, &n) == 0 && n == 2;
        LsaFreeMemory(list);
        LsaRemoveAccountRights(policy, account_sid, TRUE, NULL, 0);
    }
    check(ok, "lsa.rights");
}

static void make_account(int i) {
    accounts[i] = NULL;
    create_account(policy, account_sid, 0xF000F, &accounts[i]);
}

static void account_once(void) {
    BOOL ok = TRUE;
    for (int round = 0; ok && round < 60; round++) {
        int n = 0;
        together(make_account, 4);
        for (int i = 0; i < 4; i++) if (accounts[i]) n++, LsaClose(accounts[i]);
        ok = n == 1;
        LsaRemoveAccountRights(policy, account_sid, TRUE, NULL, 0);
    }
    check(ok, "lsa.created-once");
}

static void right_and_none(void) {
    add_right(0);
    LsaRemoveAccountRights(policy, account_sid, TRUE, NULL, 0);
}

static int no_account(void) {
    LSA_ENUMERATION_INFORMATION *list;
    ULONG n = 0;
    int missing = 1;
    if (LsaEnumerateAccountsWithUserRight(policy, NULL, (void **)&list, &n)) return 1;
    for (ULONG i = 0; i < n; i++) missing &= !EqualSid(list[i].Sid, other_sid);
    LsaFreeMemory(list);
    return missing;
}

static void lsa_tests(void) {
    LSA_OBJECT_ATTRIBUTES none = {0};
    LSA_UNICODE_STRING name = right_name(0);
    create_account = (void *)GetProcAddress(GetModuleHandleA("advapi32.dll"), "LsaCreateAccount");
    LsaOpenPolicy(NULL, &none, POLICY_ALL_ACCESS, &policy);
    put_sid(account_sid, 2), put_sid(other_sid, 3);
    *GetSidSubAuthority(other_sid, 0) = 900;
    both_rights();
    account_once();
    LsaAddAccountRights(policy, other_sid, &name, 1);
    check(!no_account() && beside(right_and_none, no_account, 3000) == 0, "lsa.accounts");
    LsaRemoveAccountRights(policy, other_sid, TRUE, NULL, 0);
    LsaClose(policy);
}

// ---------------------------------------------------------------- credentials

static BOOL put_credential(DWORD persist, const char *secret, DWORD flags) {
    CREDENTIALA c = {0};
    c.Type = CRED_TYPE_GENERIC, c.TargetName = (char *)"m11_race", c.Persist = persist;
    c.CredentialBlob = (BYTE *)secret, c.CredentialBlobSize = strlen(secret);
    return CredWriteA(&c, flags);
}

/// Whether the secret cannot be read or is not `want`; NULL for any.
static int no_secret(const char *want) {
    CREDENTIALA *c;
    if (!CredReadA("m11_race", CRED_TYPE_GENERIC, 0, &c)) return 1;
    int bad = want && (c->CredentialBlobSize != strlen(want) || memcmp(c->CredentialBlob, want, strlen(want)));
    CredFree(c);
    return bad;
}

static int no_credential(void) {
    return no_secret(NULL);
}

static void move_credential(void) {
    put_credential(CRED_PERSIST_SESSION, "a", 0);
    put_credential(CRED_PERSIST_LOCAL_MACHINE, "b", 0);
}

static void put_one(int i) {
    put_credential(i ? CRED_PERSIST_SESSION : CRED_PERSIST_LOCAL_MACHINE, "c", 0);
}

/// Either order leaves the new secret.
static volatile LONG changed;

static void keep_or_change(int i) {
    if (i) put_credential(CRED_PERSIST_LOCAL_MACHINE, "new", 0), changed = 1;
    while (!i && !changed)
        if (!put_credential(CRED_PERSIST_LOCAL_MACHINE, "", CRED_PRESERVE_CREDENTIAL_BLOB)) InterlockedIncrement(&lost);
}

static void credential_tests(void) {
    BOOL ok = TRUE;
    for (int round = 0; ok && round < 60; round++) {
        together(put_one, 2);
        ok = !no_credential();
    }
    check(ok, "credential.two-writers");
    CredDeleteA("m11_race", CRED_TYPE_GENERIC, 0);
}

static void credential_own_tests(void) {
    BOOL ok = TRUE;
    move_credential();
    check(!no_credential() && beside(move_credential, no_credential, 3000) == 0, "credential.read");
    for (int round = 0; ok && round < 60; round++) {
        put_credential(CRED_PERSIST_LOCAL_MACHINE, "old", 0);
        changed = lost = 0;
        together(keep_or_change, 2);
        ok = !lost && !no_secret("new");
    }
    check(ok, "credential.preserved-blob");
    CredDeleteA("m11_race", CRED_TYPE_GENERIC, 0);
}

// ------------------------------------------------------- the hardware profile

static HW_PROFILE_INFOA profiles[8];

static void ask_profile(int i) {
    GetCurrentHwProfileA(&profiles[i]);
}

static void profile_tests(void) {
    BOOL ok = TRUE;
    for (int round = 0; ok && round < 400; round++) {
        RegDeleteKeyValueA(HKEY_LOCAL_MACHINE, "SYSTEM\\CurrentControlSet\\Control\\IDConfigDB\\Hardware Profiles\\0001",
                           "HwProfileGuid");
        together(ask_profile, 8);
        for (int i = 1; i < 8; i++) ok &= !strcmp(profiles[0].szHwProfileGuid, profiles[i].szHwProfileGuid);
    }
    check(ok, "profile.one-guid");
}

/// Runs the part of this name in a process of its own: a failing one can end it.
static void run_part(const char *name) {
    char exe[MAX_PATH], line[MAX_PATH + 40];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION p;
    DWORD code = 1;
    GetModuleFileNameA(NULL, exe, sizeof exe);
    snprintf(line, sizeof line, "\"%s\" %s", exe, name);
    if (CreateProcessA(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &p)) {
        ULONGLONG start = GetTickCount64();
        if (WaitForSingleObject(p.hProcess, 150000)) TerminateProcess(p.hProcess, 258);
        WaitForSingleObject(p.hProcess, 5000);
        DWORD took = (GetTickCount64() - start) / 1000;
        SAY(took < 30, "part %s took %lu s", name, took);
        GetExitCodeProcess(p.hProcess, &code);
        CloseHandle(p.hProcess), CloseHandle(p.hThread);
    }
    if (code) printf("part %s: exit code %#lx\n", name, code), fflush(stdout);
    failures += code != 0;
}

/// Do the `n` threads end within 20 s? If not, the process ends here.
static void none_waits(int n, const HANDLE *t, const char *what) {
    if (WaitForMultipleObjects(n, t, TRUE, 20000) != WAIT_TIMEOUT) {
        for (int i = 0; i < n; i++) CloseHandle(t[i]);
        check(1, what);
        return;
    }
    // Nothing that may need the heap: another thread has it.
    char line[80] = "check ";
    DWORD written;
    lstrcatA(line, what), lstrcatA(line, " no\n");
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, lstrlenA(line), &written, NULL);
    TerminateProcess(GetCurrentProcess(), 1);
}

/// A thread calls `held` again and again, another one with the heap locked: does
/// neither wait for the other for ever?
static void (*held)(void);

static DWORD WINAPI with_heap(void *unused) {
    (void)unused;
    for (int i = 0; i < (rest ? 60 : 200); i++) {
        HeapLock(GetProcessHeap());
        held();
        HeapUnlock(GetProcessHeap());
        Sleep(rest + i % 2);
    }
    stop = 1;
    return 0;
}

static void beside_heap(void (*f)(void), const char *what) {
    held = other = f, stop = 0;
    HANDLE t[2] = {CreateThread(NULL, 0, repeat, NULL, 0, NULL), CreateThread(NULL, 0, with_heap, NULL, 0, NULL)};
    none_waits(2, t, what);
}

static void make_and_delete(void) {
    SC_HANDLE h = make_service("m11_race_heap", NULL, NULL);
    if (!h) return;
    DeleteService(h);
    CloseServiceHandle(h);
}

static void service_held_heap(void) {
    manager = OpenSCManagerW(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    rest = 1;
    beside_heap(make_and_delete, "service.held-heap");
}

static HANDLE heap_source;

static void report(void) {
    const char *text = "text";
    ReportEventA(heap_source, EVENTLOG_INFORMATION_TYPE, 0, 1, NULL, 1, 0, &text, NULL);
}

static void eventlog_held_heap(void) {
    heap_source = RegisterEventSourceA(NULL, "m11_race");
    beside_heap(report, "eventlog.held-heap");
    DeregisterEventSource(heap_source);
}

/// The process's environment and current directory, which have a lock of their
/// own: a call that looks a name up there must not have anything meanwhile that
/// these need.
static DWORD WINAPI environment(void *which) {
    WCHAR text[MAX_PATH];
    while (!stop) switch ((INT_PTR)which) {
        case 0:
        case 1: GetEnvironmentVariableW(L"USERNAME", text, MAX_PATH); break;
        case 2:
            ExpandEnvironmentStringsW(L"%USERNAME%", text, MAX_PATH);
            SetEnvironmentVariableW(L"M11_RACE", text);
            break;
        default:
            SetCurrentDirectoryW(L"C:\\");
            GetCurrentDirectoryW(MAX_PATH, text);
        }
    return 0;
}

/// A thread calls `f` again and again beside those of `environment`.
static void beside_names(void (*f)(void), const char *what) {
    other = f, stop = 0;
    HANDLE t[5] = {CreateThread(NULL, 0, repeat, NULL, 0, NULL)};
    for (INT_PTR i = 0; i < 4; i++) t[i + 1] = CreateThread(NULL, 0, environment, (void *)i, 0, NULL);
    Sleep(rest ? 2000 : 1000);
    stop = 1;
    none_waits(5, t, what);
}

static WCHAR own_account[UNLEN + 3] = L".\\";

static BOOL set_account(void) {
    return ChangeServiceConfigW(fixed, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, SERVICE_NO_CHANGE, NULL, NULL, NULL, NULL,
                                own_account, L"", NULL);
}

static void change_account(void) {
    set_account();
}

static void make_with_account(void) {
    SC_HANDLE h = CreateServiceW(manager, L"m11_race_names", NULL, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS,
                                 SERVICE_DEMAND_START, SERVICE_ERROR_IGNORE, L"x.exe", NULL, NULL, NULL, own_account, L"");
    if (h) drop_service(h);
}

static void configuration(void) {
    union { QUERY_SERVICE_CONFIGW c; BYTE room[8192]; } b;
    DWORD n;
    QueryServiceConfigW(fixed, &b.c, sizeof b, &n);
}

static void service_names(void) {
    DWORD n = UNLEN + 1;
    GetUserNameW(own_account + 2, &n);
    manager = OpenSCManagerW(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    fixed = the_service();
    rest = 1;
    SAY(set_account(), "the account is refused: error %lu", GetLastError());
    beside_names(change_account, "service.change-and-environment");
    beside_names(make_with_account, "service.create-and-environment");
    beside_names(configuration, "service.query-and-environment");
    drop_service(fixed);
}

static void use_credential(void) {
    put_credential(CRED_PERSIST_SESSION, "a", 0);
    no_credential();
}

static void hardware_profile(void) {
    ask_profile(0);
}

static void store_names(void) {
    LSA_OBJECT_ATTRIBUTES none = {0};
    heap_source = RegisterEventSourceA(NULL, "m11_race");
    LsaOpenPolicy(NULL, &none, POLICY_ALL_ACCESS, &policy);
    put_sid(account_sid, 2);
    beside_names(report, "eventlog.report-and-environment");
    beside_names(use_credential, "credential.and-environment");
    beside_names(right_and_none, "lsa.rights-and-environment");
    beside_names(hardware_profile, "profile.and-environment");
    CredDeleteA("m11_race", CRED_TYPE_GENERIC, 0);
    DeregisterEventSource(heap_source);
    LsaClose(policy);
}

// ------------------------------------------------------------- handles used again
// A handle is an address, and a new object can have it as soon as the old one is
// closed. While a call waits, its object is closed and others are made until one
// has its handle: the call must not finish on that one what it began on the first.

/// The handle that is closed, and whether another object has it now.
static ULONG_PTR taken;
static BOOL again;

/// Makes objects until one has the handle `taken`; those before it stay.
static void make_again(ULONG_PTR (*make)(void)) {
    again = FALSE;
    for (int i = 0; !again && i < 50; i++) again = make() == taken;
}

static HCRYPTPROV context[2];
static HCRYPTKEY copy;
static BOOL copied;

static ULONG_PTR second_pair(void) {
    HCRYPTKEY k = 0;
    CryptGetUserKey(context[1], AT_SIGNATURE, &k);
    return k;
}

static void copy_key(void) { copied = CryptDuplicateKey(taken, NULL, 0, &copy); }

static void second_key(void) {
    CryptDestroyKey(taken);
    make_again(second_pair);
}

/// The key is replaced by one of another context while CryptDuplicateKey waits.
/// The copy lives as long as the context of the key that it is a copy of.
static void copy_of_which(void) {
    BYTE blob[2][256];
    DWORD n[2] = {256, 256};
    BOOL ok = TRUE;
    for (int i = 0; i < 2; i++) {
        HCRYPTKEY k = 0;
        ok &= CryptAcquireContextA(&context[i], NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT);
        ok &= CryptGenKey(context[i], AT_SIGNATURE, 512 << 16 | CRYPT_EXPORTABLE, &k);
        if (i) CryptDestroyKey(k);
        else taken = k;
    }
    change_held(copy_key, second_key);
    HCRYPTKEY other_key = second_pair();
    ok &= CryptExportKey(other_key, 0, PUBLICKEYBLOB, 0, blob[0], &n[0]);
    BOOL second = copied && CryptExportKey(copy, 0, PUBLICKEYBLOB, 0, blob[1], &n[1]) && !memcmp(blob[0], blob[1], n[0]);
    CryptReleaseContext(context[0], 0);
    DWORD bits = 0, size = sizeof bits;
    BOOL alive = CryptGetKeyParam(copy, KP_KEYLEN, (BYTE *)&bits, &size, 0);
    SAY(ok && !(second && !alive), "ready %d handle again %d copied %d the second %d alive %d", ok, again, copied, second, alive);
    check(ok && !(second && !alive), "key.copy-of-replaced");
    CryptReleaseContext(context[1], 0);
}

static ULONG_PTR long_hash(void) {
    HCRYPTHASH h = 0;
    CryptCreateHash(aes, CALG_SHA_256, 0, 0, &h);
    return h;
}

static void second_hash(void) {
    CryptDestroyHash(taken);
    make_again(long_hash);
}

/// A longer hash has the handle when CryptSetHashParam has read the value: it
/// gets the whole value or none.
static void value_of_which(void) {
    HCRYPTHASH h = 0;
    BYTE value[32] = {0};
    DWORD n = sizeof value;
    BOOL ok = CryptAcquireContextA(&aes, NULL, NULL, PROV_RSA_AES, CRYPT_VERIFYCONTEXT) && CryptCreateHash(aes, CALG_SHA1, 0, 0, &h);
    taken = h;
    memset(page, 0xAB, 32);
    arm(second_hash);
    BOOL set = CryptSetHashParam(h, HP_HASHVAL, page, 0);
    act = NULL;
    int full = 0;
    if (CryptGetHashParam(h, HP_HASHVAL, value, &n, 0)) while (full < (int)n && value[full] == 0xAB) full++;
    SAY(ok && faults == 1 && (!set || !full || full == (int)n), "faults %d handle again %d set %d: %d bytes of %lu", faults, again, set, full, n);
    check(ok && faults == 1 && (!set || !full || full == (int)n), "hash.value-replaced");
    CryptReleaseContext(aes, 0);
}

static ULONG_PTR another_key(void) {
    HCRYPTKEY k = 0;
    CryptGenKey(aes, CALG_DES, 0, &k);
    return k;
}

static void same_kind_of_key(void) {
    CryptDestroyKey(taken);
    make_again(another_key);
}

/// CryptSetKeyParam gives its IV to the key it was called for or to none.
static void iv_of_which(void) {
    BYTE iv[8] = {0};
    DWORD n = sizeof iv;
    BOOL ok = CryptAcquireContextA(&aes, NULL, NULL, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
    taken = another_key();
    memset(page, 0xAB, 8);
    arm(same_kind_of_key);
    BOOL set = CryptSetKeyParam(taken, KP_IV, page, 0);
    act = NULL;
    ok = ok && taken && CryptGetKeyParam(taken, KP_IV, iv, &n, 0) == again;
    SAY(ok && faults == 1 && iv[0] != 0xAB, "ready %d faults %d handle again %d set %d", ok, faults, again, set);
    check(ok && faults == 1 && iv[0] != 0xAB, "key.iv-replaced");
    CryptReleaseContext(aes, 0);
}

static ULONG_PTR another_manager(void) { return (ULONG_PTR)OpenSCManagerA(NULL, NULL, SC_MANAGER_ALL_ACCESS); }

static void manager_instead(void) {
    CloseServiceHandle((SC_HANDLE)taken);
    make_again(another_manager);
}

/// The manager has the service's handle when NotifyServiceStatusChange reads its
/// structure. A request for a service's state is none of the manager's, and a
/// closed handle's callback does not run.
static void service_again(void) {
    SERVICE_NOTIFYA *n = (SERVICE_NOTIFYA *)page;
    manager = OpenSCManagerA(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    fixed = the_service();
    taken = (ULONG_PTR)OpenServiceA(manager, "m11_race_zzz", SERVICE_QUERY_STATUS);
    *n = asks();
    arm(manager_instead);
    DWORD r = NotifyServiceStatusChangeA((SC_HANDLE)taken, SERVICE_NOTIFY_STOPPED, n);
    SleepEx(200, TRUE);
    act = NULL;
    SAY(taken && faults == 1 && !calls[0], "faults %d handle again %d result %lu told %d", faults, again, r, calls[0]);
    check(taken && faults == 1 && !calls[0], "service.notify-replaced");
    drop_service(fixed);
}

static ULONG_PTR another_log(void) { return (ULONG_PTR)OpenEventLogA(NULL, "Application"); }

static void log_again(void) {
    CloseEventLog((HANDLE)taken);
    make_again(another_log);
}

/// The log is opened again while ReadEventLog works for the handle before: what
/// that read is not read for the new one.
static void eventlog_again(void) {
    union { EVENTLOGRECORD record; BYTE room[4096]; } b;
    DWORD need, got = 0, oldest = 0;
    source = RegisterEventSourceA(NULL, "m11_race");
    for (int i = 0; i < 3; i++) ReportEventA(source, EVENTLOG_SUCCESS, 0, 1, NULL, 0, 0, NULL, NULL);
    taken = another_log();
    arm(log_again);
    BOOL r = ReadEventLogA((HANDLE)taken, EVENTLOG_SEQUENTIAL_READ | EVENTLOG_FORWARDS_READ, 0, &b, sizeof b, (DWORD *)page, &need);
    act = NULL;
    GetOldestEventLogRecord((HANDLE)taken, &oldest);
    BOOL first = ReadEventLogA((HANDLE)taken, EVENTLOG_SEQUENTIAL_READ | EVENTLOG_FORWARDS_READ, 0, &b, sizeof b, &got, &need);
    BOOL ok = taken && faults == 1 && (!again || (first && b.record.RecordNumber == oldest));
    SAY(ok, "faults %d handle again %d read %d; then %d, record %lu of %lu on", faults, again, r, first, b.record.RecordNumber, oldest);
    check(ok, "eventlog.read-replaced");
    DeregisterEventSource(source);
}

static NTSTATUS(NTAPI *delete_object)(LSA_HANDLE);
static NTSTATUS(NTAPI *open_account)(LSA_HANDLE, PSID, ACCESS_MASK, LSA_HANDLE *);
static NTSTATUS(NTAPI *system_access)(LSA_HANDLE, ULONG *);

static void delete_account(void) { delete_object((LSA_HANDLE)taken); }

static ULONG_PTR second_account(void) {
    LSA_HANDLE h = NULL;
    open_account(policy, other_sid, 0xF000F, &h);
    if (h) accounts[1] = h;
    return (ULONG_PTR)h;
}

static void account_again(void) {
    LsaClose((LSA_HANDLE)taken);
    make_again(second_account);
}

/// Another account has the handle while LsaDelete waits: its handle stays open.
static void lsa_again(void) {
    LSA_OBJECT_ATTRIBUTES none = {0};
    HMODULE dll = GetModuleHandleA("advapi32.dll");
    ULONG bits;
    create_account = (void *)GetProcAddress(dll, "LsaCreateAccount"), open_account = (void *)GetProcAddress(dll, "LsaOpenAccount");
    delete_object = (void *)GetProcAddress(dll, "LsaDelete"), system_access = (void *)GetProcAddress(dll, "LsaGetSystemAccessAccount");
    LsaOpenPolicy(NULL, &none, POLICY_ALL_ACCESS, &policy);
    put_sid(account_sid, 2), put_sid(other_sid, 3);
    *GetSidSubAuthority(other_sid, 0) = 900;
    LSA_HANDLE other_account = NULL;
    create_account(policy, other_sid, 0xF000F, &other_account);
    make_account(0);
    taken = (ULONG_PTR)accounts[0], accounts[1] = NULL;
    BOOL ok = taken && other_account;
    change_held(delete_account, account_again);
    NTSTATUS r = accounts[1] ? system_access(accounts[1], &bits) : -1;
    SAY(ok && r == 0, "ready %d handle again %d the second account's: %#lx", ok, again, r);
    check(ok && r == 0, "lsa.delete-replaced");
    LsaRemoveAccountRights(policy, other_sid, TRUE, NULL, 0);
    LsaRemoveAccountRights(policy, account_sid, TRUE, NULL, 0);
    LsaClose(policy);
}

// ------------------------------------------------------------- texts that fault
// A text goes on into memory that is not there, and the program catches the
// fault. What the call had copied by then must not stay on the heap.

static void end_thread(void) { ExitThread(0); }

static SIZE_T heap_in_use(void) {
    PROCESS_HEAP_ENTRY e = {0};
    SIZE_T n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e)) if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) n += e.cbData;
    HeapUnlock(GetProcessHeap());
    return n;
}

/// A text of 1000 characters, and one of which the last 1000 are there.
static WCHAR whole[1001], *cut;

static void leaks(void (*call)(void), const char *what) {
    SIZE_T before = 0;
    for (int i = 0; i < 101; i++) {
        // The first call may keep something for the next.
        if (i == 1) before = heap_in_use();
        work[0] = call, go[0] = CreateEventA(NULL, FALSE, TRUE, NULL);
        arm(end_thread);
        HANDLE t = CreateThread(NULL, 0, worker, NULL, 0, NULL);
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t), CloseHandle(go[0]);
    }
    act = NULL;
    SIZE_T after = heap_in_use();
    SAY(after < before + 50000, "%lu bytes more", (DWORD)(after - before));
    check(after < before + 50000, what);
}

static void cut_source(void) { DeregisterEventSource(RegisterEventSourceW(NULL, cut + 600)); }

static void cut_event(void) {
    const WCHAR *texts[] = {whole, cut};
    ReportEventW(source, EVENTLOG_SUCCESS, 0, 1, NULL, 2, 0, texts, NULL);
}

static void cut_service(void) {
    CreateServiceW(manager, L"m11_race_cut", cut + 800, SERVICE_ALL_ACCESS, SERVICE_WIN32_OWN_PROCESS, SERVICE_DEMAND_START,
                   SERVICE_ERROR_IGNORE, whole, NULL, NULL, NULL, NULL, NULL);
}

static void cut_credential(void) {
    CREDENTIALW c = {.Type = CRED_TYPE_GENERIC, .Persist = CRED_PERSIST_SESSION, .TargetName = (WCHAR *)L"m11_race_cut"};
    whole[200] = 0;
    c.Comment = whole, c.UserName = cut + 800;
    CredWriteW(&c, 0);
}

static void cut_logon(void) {
    HANDLE t;
    whole[400] = 0;
    LogonUserW(whole, cut + 600, L"", LOGON32_LOGON_NETWORK, 0, &t);
}

/// An access control list that is whole, then one that is not.
static void cut_descriptor(void) {
    SECURITY_DESCRIPTOR sd;
    char *text = NULL;
    ACL *second = (ACL *)(page - 8);
    InitializeAcl((ACL *)whole, 2000, ACL_REVISION);
    *second = *(ACL *)whole;
    InitializeSecurityDescriptor(&sd, SECURITY_DESCRIPTOR_REVISION);
    SetSecurityDescriptorSacl(&sd, TRUE, (ACL *)whole, FALSE);
    SetSecurityDescriptorDacl(&sd, TRUE, second, FALSE);
    ConvertSecurityDescriptorToStringSecurityDescriptorA(&sd, SDDL_REVISION_1, DACL_SECURITY_INFORMATION | SACL_SECURITY_INFORMATION, &text, NULL);
    LocalFree(text);
}

static void leak_tests(void) {
    for (int i = 0; i < 1000; i++) whole[i] = 'x';
    cut = (WCHAR *)page - 1000;
    memcpy(cut, whole, 2000);
    manager = OpenSCManagerW(NULL, NULL, SC_MANAGER_ALL_ACCESS);
    source = RegisterEventSourceW(NULL, L"m11_race");
    leaks(cut_source, "fault.source-name");
    leaks(cut_event, "fault.event-text");
    leaks(cut_service, "fault.service-name");
    leaks(cut_credential, "fault.credential");
    leaks(cut_logon, "fault.logon");
    leaks(cut_descriptor, "fault.descriptor");
}

/// With an argument, only that part; with `own`, those that Windows fails.
int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
        BOOL own;
    } parts[] = {{"registry", registry_tests, TRUE},
                 {"acl", old_acl_tests, TRUE},
                 {"trustee", trustee_sid, TRUE},
                 {"credential-own", credential_own_tests, TRUE},
                 {"hash-again", value_of_which, TRUE},
                 {"lsa-again", lsa_again, TRUE},
                 {"container", container_tests, FALSE},
                 {"key", key_tests, FALSE},
                 {"security", security_tests, FALSE},
                 {"named", set_named, FALSE},
                 {"condition", condition_tests, FALSE},
                 {"service", service_tests, FALSE},
                 {"service-heap", service_heap_tests, FALSE},
                 {"eventlog", eventlog_tests, FALSE},
                 {"lsa", lsa_tests, FALSE},
                 {"credential", credential_tests, FALSE},
                 {"profile", profile_tests, FALSE},
                 {"service-held", service_held_heap, FALSE},
                 {"eventlog-held", eventlog_held_heap, FALSE},
                 {"service-names", service_names, FALSE},
                 {"store-names", store_names, FALSE},
                 {"key-iv", iv_of_which, FALSE},
                 {"key-again", copy_of_which, FALSE},
                 {"service-again", service_again, FALSE},
                 {"eventlog-again", eventlog_again, FALSE},
                 {"fault", leak_tests, FALSE}};
    BOOL own = argc > 1 && !strcmp(argv[1], "own"), all = argc < 2 || own;
    AddVectoredExceptionHandler(1, handler);
    SetUnhandledExceptionFilter(last_words);
    pages = VirtualAlloc(NULL, 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    page = pages + 4096;
    for (size_t i = 0; i < sizeof parts / sizeof *parts; i++)
        if (all && parts[i].own == own) run_part(parts[i].name);
        else if (!all && !strcmp(argv[1], parts[i].name)) parts[i].run();
    if (all) printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
