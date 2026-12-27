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
#include <stdio.h>
#include <string.h>

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// Two pages: the second is without access until its fault, which `act`
/// answers.
static BYTE *pages, *page;
static void (*act)(void);
static int faults;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    // A second fault must not come here for ever.
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !act || faults++)
        return EXCEPTION_CONTINUE_SEARCH;
    DWORD old;
    VirtualProtect(page, 4096, PAGE_READWRITE, &old);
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

/// With an argument, only that part: a failing one can end the process.
int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } parts[] = {{"registry", registry_tests}, {"container", container_tests}, {"key", key_tests}};
    AddVectoredExceptionHandler(1, handler);
    pages = VirtualAlloc(NULL, 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    page = pages + 4096;
    for (size_t i = 0; i < sizeof parts / sizeof *parts; i++)
        if (argc < 2 || !strcmp(argv[1], parts[i].name)) parts[i].run();
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
