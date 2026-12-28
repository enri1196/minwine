// level: crt
// link: bcrypt
// cflags: -fms-extensions
//
// M11, D1435, self-checking (D49, oracle = no): what a call of bcrypt.dll leaves in
// the process when one of the program's pointers is bad.
//
//   new.*    the pointer for a new handle is bad: the object, which nobody can
//            destroy, is not to stay.
//   list.*   the same for a list that BCryptFreeBuffer frees.
//   gives.*  the call gives the handle or the list, also if the program's handler
//            repairs the memory at the fault and goes on, and it works.
//   texts.*  a later pointer is bad: no copy of what was read before is to stay.
//   kept.*   what the program has when the call faults later stays the program's.
//
// Each call is made 64 times with a pointer to memory that has no access. The
// process heap has no more blocks after them than before.
//
// Without an argument: the checks that Windows passes too, those of `windows`
// (native runs A25 and A26). With `own`: the others. Windows leaves an object or a
// copy in the heap at each such call, but for three: it answers resolve-provider
// and register-aliases before it reads the bad pointer, and it does not give the
// list before the size in kept.contexts. With the name of a part: all of it.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <bcrypt.h>
#include <stdio.h>
#include <string.h>
#ifndef _WIN64
#include "seh32.h"
#endif

#ifndef BCRYPT_MULTI_FLAG
#define BCRYPT_MULTI_FLAG 0x40
#endif

/// The checks of new.*, list.* and texts.* that Windows passes.
static const char *windows[] = {
    "new.hash-kmac-own-buffer", "new.multi-hash-own-buffer", "new.change-notify",
    "list.algorithms",          "list.providers",            "list.algorithms-count",
    "texts.gcm-data",           "texts.chacha20-data",       "texts.hkdf-salt",
    "texts.open-provider",      "texts.query-function",      "texts.add-function",
    "texts.pbkdf2-salt-race",   "list.contexts-size",        "list.contexts",
};
/// What is asked for: those, the others, or all.
static BOOL own, all;
static int failures;

static BOOL wanted(const char *what) {
    BOOL there = FALSE;
    for (size_t i = 0; i < sizeof windows / sizeof *windows; i++) there |= !strcmp(windows[i], what);
    return all || there != own;
}

static void check(int ok, const char *kind, const char *what) {
    printf("check %s%s %s\n", kind, what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// What a check that failed has found.
#define SAY(ok, ...) ((ok) ? (void)0 : (void)(printf("  "), printf(__VA_ARGS__), printf("\n")))

/// A page that is without access while `repairing`, until the first fault there.
static BYTE *page;
static BOOL repairing;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    BYTE *at = (BYTE *)(e->ExceptionRecord->ExceptionInformation[1] & ~(ULONG_PTR)4095);
    DWORD old;
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !repairing || at != page) return EXCEPTION_CONTINUE_SEARCH;
    VirtualProtect(at, 4096, PAGE_READWRITE, &old);
    repairing = FALSE;
    return EXCEPTION_CONTINUE_EXECUTION;
}

/// The call that is tested, with the pointer it is tested with.
static NTSTATUS (*call)(void *at);
static NTSTATUS status;

/// Calls it; the code of the exception that ends it, 0 for none.
static DWORD caught(void *at) {
#ifdef _WIN64
    __try {
        status = call(at);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return GetExceptionCode();
    }
    return 0;
#else
    struct frame32 frame;
    if (GUARD32(frame)) status = call(at);
    unguard32(&frame);
    return frame.code;
#endif
}

/// The blocks of the process heap that are in use, and the handles of the process.
static int in_use(void) {
    PROCESS_HEAP_ENTRY e = {0};
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    HeapUnlock(GetProcessHeap());
    return n;
}

enum { TIMES = 64 };

/// The call with a bad pointer: does it raise, and leave nothing?
static BOOL leaves_nothing(void) {
    static BYTE *bad;
    int raised = 0;
    if (!bad) bad = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    // What the first calls keep for the later ones is no leak.
    for (int i = 0; i < 8; i++) caught(bad);
    int before = in_use();
    for (int i = 0; i < TIMES; i++) raised += caught(bad) == STATUS_ACCESS_VIOLATION;
    int more = in_use() - before;
    SAY(raised == TIMES, "%d of %d calls raise, status %#lx", raised, TIMES, status);
    SAY(more < TIMES / 4, "%d calls leave %d", TIMES, more);
    return raised == TIMES && more < TIMES / 4;
}

/// A call that gives a new handle, and the one that takes it back: with good
/// memory, with memory that is repaired at the fault, and with bad memory.
static void gives(NTSTATUS (*give)(void *), NTSTATUS (*take)(void *), const char *what) {
    void *h = NULL, **later = (void **)(page + 64);
    DWORD old;
    call = give;
    if (!own) {
        NTSTATUS good = give(&h), taken = good ? good : take(h);
        *later = NULL;
        VirtualProtect(page, 4096, PAGE_NOACCESS, &old);
        repairing = TRUE;
        DWORD code = caught(later);
        BOOL repaired = !repairing && !code && !status;
        if (repairing) VirtualProtect(page, 4096, PAGE_READWRITE, &old), repairing = FALSE;
        NTSTATUS later_taken = repaired ? take(*later) : -1;
        BOOL ok = !good && !taken && repaired && !later_taken;
        SAY(ok, "gives %#lx takes %#lx, repaired %d: exception %#lx gives %#lx takes %#lx",
            good, taken, repaired, code, status, later_taken);
        check(ok, "gives.", strchr(what, '.') + 1);
    }
    if (wanted(what)) check(leaves_nothing(), "", what);
}

/// A call that reads texts of the program's, the last from a bad pointer.
static void reads(NTSTATUS (*f)(void *), const char *what) {
    call = f;
    if (wanted(what)) check(leaves_nothing(), "", what);
}

// ------------------------------------------------------------- new objects

static __attribute__((aligned(16))) BYTE pool[3000];
static BYTE secret[64];
static BCRYPT_ALG_HANDLE sha256, hmac, kmac, multi, aes, gcm, counter, hkdf, ecdh, ecdsa, rsa;
static BCRYPT_HASH_HANDLE hash;
static BCRYPT_KEY_HANDLE aes_key, gcm_key, counter_key, chacha_key, pair, rsa_pair, ecdsa_pair;

static BCRYPT_ALG_HANDLE provider(const WCHAR *name, ULONG flags) {
    BCRYPT_ALG_HANDLE a = NULL;
    NTSTATUS st = BCryptOpenAlgorithmProvider(&a, name, NULL, flags);
    SAY(!st, "no %ls: %#lx", name, st);
    failures += st != 0;
    return a;
}

static BCRYPT_KEY_HANDLE symmetric(BCRYPT_ALG_HANDLE a) {
    BCRYPT_KEY_HANDLE k = NULL;
    NTSTATUS st = BCryptGenerateSymmetricKey(a, &k, NULL, 0, secret, 32, 0);
    SAY(!st, "no symmetric key: %#lx", st);
    failures += st != 0;
    return k;
}

static BCRYPT_KEY_HANDLE key_pair(BCRYPT_ALG_HANDLE a, ULONG bits) {
    BCRYPT_KEY_HANDLE k = NULL;
    NTSTATUS st = BCryptGenerateKeyPair(a, &k, bits, 0), f = BCryptFinalizeKeyPair(k, 0);
    SAY(!st && !f, "no key pair: %#lx %#lx", st, f);
    failures += st || f;
    return k;
}

static void make_all(void) {
    for (int i = 0; i < 64; i++) secret[i] = i * 7 + 1;
    sha256 = provider(BCRYPT_SHA256_ALGORITHM, 0);
    hmac = provider(BCRYPT_SHA256_ALGORITHM, BCRYPT_ALG_HANDLE_HMAC_FLAG);
    kmac = provider(L"KMAC128", 0);
    multi = provider(BCRYPT_SHA256_ALGORITHM, BCRYPT_MULTI_FLAG);
    aes = provider(BCRYPT_AES_ALGORITHM, 0);
    gcm = provider(BCRYPT_AES_ALGORITHM, 0);
    BCryptSetProperty(gcm, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_GCM, sizeof BCRYPT_CHAIN_MODE_GCM, 0);
    counter = provider(L"SP800_108_CTR_HMAC", 0);
    hkdf = provider(L"HKDF", 0);
    ecdh = provider(BCRYPT_ECDH_P256_ALGORITHM, 0);
    ecdsa = provider(BCRYPT_ECDSA_P256_ALGORITHM, 0);
    rsa = provider(BCRYPT_RSA_ALGORITHM, 0);
    BCryptCreateHash(sha256, &hash, NULL, 0, NULL, 0, 0);
    aes_key = symmetric(aes), gcm_key = symmetric(gcm), counter_key = symmetric(counter);
    chacha_key = symmetric(provider(L"CHACHA20_POLY1305", 0));
    pair = key_pair(ecdh, 256), ecdsa_pair = key_pair(ecdsa, 256), rsa_pair = key_pair(rsa, 1024);
}

static NTSTATUS new_algorithm(void *out) { return BCryptOpenAlgorithmProvider(out, BCRYPT_SHA256_ALGORITHM, NULL, 0); }
static NTSTATUS new_hash(void *out) { return BCryptCreateHash(sha256, out, NULL, 0, NULL, 0, 0); }
static NTSTATUS new_hmac(void *out) { return BCryptCreateHash(hmac, out, NULL, 0, secret, 40, 0); }
static NTSTATUS new_kmac(void *out) { return BCryptCreateHash(kmac, out, NULL, 0, secret, 40, 0); }
static NTSTATUS new_kmac_here(void *out) { return BCryptCreateHash(kmac, out, pool, sizeof pool, secret, 40, 0); }
static NTSTATUS new_hash_copy(void *out) { return BCryptDuplicateHash(hash, out, NULL, 0, 0); }
static NTSTATUS new_multi(void *out) { return BCryptCreateMultiHash(multi, out, 4, NULL, 0, NULL, 0, 0); }
static NTSTATUS new_multi_here(void *out) { return BCryptCreateMultiHash(multi, out, 1, pool, sizeof pool, NULL, 0, 0); }
static NTSTATUS new_key(void *out) { return BCryptGenerateSymmetricKey(aes, out, NULL, 0, secret, 32, 0); }
static NTSTATUS new_kdf_key(void *out) { return BCryptGenerateSymmetricKey(counter, out, NULL, 0, secret, 40, 0); }
static NTSTATUS new_kdf_key_here(void *out) { return BCryptGenerateSymmetricKey(counter, out, pool, sizeof pool, secret, 40, 0); }
static NTSTATUS new_key_copy(void *out) { return BCryptDuplicateKey(aes_key, out, NULL, 0, 0); }
static NTSTATUS new_kdf_key_copy(void *out) { return BCryptDuplicateKey(counter_key, out, NULL, 0, 0); }
static NTSTATUS new_kdf_key_copy_here(void *out) { return BCryptDuplicateKey(counter_key, out, pool, sizeof pool, 0); }
static NTSTATUS new_pair(void *out) { return BCryptGenerateKeyPair(ecdh, out, 256, 0); }

static NTSTATUS import(BCRYPT_ALG_HANDLE a, void *out) {
    struct {
        BCRYPT_KEY_DATA_BLOB_HEADER head;
        BYTE key[32];
    } blob = {{BCRYPT_KEY_DATA_BLOB_MAGIC, BCRYPT_KEY_DATA_BLOB_VERSION1, 32}, {1, 2, 3}};
    return BCryptImportKey(a, NULL, BCRYPT_KEY_DATA_BLOB, out, NULL, 0, (BYTE *)&blob, sizeof blob, 0);
}
static NTSTATUS new_imported(void *out) { return import(aes, out); }
static NTSTATUS new_kdf_imported(void *out) { return import(counter, out); }

static NTSTATUS new_imported_pair(void *out) {
    static BYTE blob[512];
    static ULONG n;
    if (!n) BCryptExportKey(pair, NULL, BCRYPT_ECCPRIVATE_BLOB, blob, sizeof blob, &n, 0);
    return BCryptImportKeyPair(ecdh, NULL, BCRYPT_ECCPRIVATE_BLOB, out, blob, n, 0);
}

static NTSTATUS new_secret(void *out) { return BCryptSecretAgreement(pair, pair, out, 0); }
static NTSTATUS new_notify(void *out) { return BCryptRegisterConfigChangeNotify((HANDLE *)out); }

static NTSTATUS close_algorithm(void *h) { return BCryptCloseAlgorithmProvider(h, 0); }
static NTSTATUS destroy_hash(void *h) {
    BYTE value[32];
    NTSTATUS st = BCryptFinishHash(h, value, 32, 0);
    NTSTATUS end = BCryptDestroyHash(h);
    return st ? st : end;
}
static NTSTATUS destroy_multi(void *h) { return BCryptDestroyHash(h); }
static NTSTATUS destroy_key(void *h) { return BCryptDestroyKey(h); }
static NTSTATUS destroy_secret(void *h) { return BCryptDestroySecret(h); }
static NTSTATUS close_notify(void *h) { return BCryptUnregisterConfigChangeNotify((HANDLE)h); }

static void hashes(void) {
    gives(new_algorithm, close_algorithm, "new.algorithm");
    gives(new_hash, destroy_hash, "new.hash");
    gives(new_hmac, destroy_hash, "new.hash-hmac");
    gives(new_kmac, destroy_multi, "new.hash-kmac");
    gives(new_kmac_here, destroy_multi, "new.hash-kmac-own-buffer");
    gives(new_hash_copy, destroy_hash, "new.hash-copy");
    gives(new_multi, destroy_multi, "new.multi-hash");
    gives(new_multi_here, destroy_multi, "new.multi-hash-own-buffer");
}

static void keys(void) {
    gives(new_key, destroy_key, "new.key");
    gives(new_imported, destroy_key, "new.key-imported");
    gives(new_key_copy, destroy_key, "new.key-copy");
    gives(new_kdf_key, destroy_key, "new.kdf-key");
    gives(new_kdf_key_here, destroy_key, "new.kdf-key-own-buffer");
    gives(new_kdf_imported, destroy_key, "new.kdf-key-imported");
    gives(new_kdf_key_copy, destroy_key, "new.kdf-key-copy");
    gives(new_kdf_key_copy_here, destroy_key, "new.kdf-key-copy-own-buffer");
}

static void pairs(void) {
    gives(new_pair, destroy_key, "new.key-pair");
    gives(new_imported_pair, destroy_key, "new.key-pair-imported");
    gives(new_secret, destroy_secret, "new.secret");
}

static void notify(void) { gives(new_notify, close_notify, "new.change-notify"); }

// ------------------------------------------------------------- lists

static NTSTATUS list_algorithms(void *out) {
    ULONG n;
    return BCryptEnumAlgorithms(BCRYPT_HASH_OPERATION, &n, out, 0);
}
static NTSTATUS list_providers(void *out) {
    ULONG n;
    return BCryptEnumProviders(BCRYPT_SHA256_ALGORITHM, &n, out, 0);
}
static NTSTATUS list_unlisted(void *n) {
    BCRYPT_ALGORITHM_IDENTIFIER *list;
    return BCryptEnumAlgorithms(BCRYPT_HASH_OPERATION, n, &list, 0);
}
static NTSTATUS free_buffer(void *p) {
    BCryptFreeBuffer(p);
    return 0;
}

static void lists(void) {
    gives(list_algorithms, free_buffer, "list.algorithms");
    gives(list_providers, free_buffer, "list.providers");
    reads(list_unlisted, "list.algorithms-count");
}

/// The size of an answer that is not asked for.
static NTSTATUS contexts_size(void *n) { return BCryptEnumContexts(CRYPT_LOCAL, n, NULL); }
static NTSTATUS contexts_list(void *list) {
    ULONG n = 0;
    return BCryptEnumContexts(CRYPT_LOCAL, &n, list);
}

/// The size is written after the list: when that faults, the program has the list.
static CRYPT_CONTEXTS *contexts;
static NTSTATUS contexts_both(void *n) { return BCryptEnumContexts(CRYPT_LOCAL, n, &contexts); }

static void contexts_kept(void) {
    call = contexts_both;
    DWORD code = caught(VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS));
    BOOL there = contexts && HeapValidate(GetProcessHeap(), 0, contexts) && contexts->cContexts >= 1;
    SAY(code == STATUS_ACCESS_VIOLATION && there, "exception %#lx, list %d", code, contexts != NULL);
    check(code == STATUS_ACCESS_VIOLATION && there, "", "kept.contexts");
    if (there) BCryptFreeBuffer(contexts);
}

// ------------------------------------------------------------- texts

static BYTE digest[32], text[256], out[1024];

static NTSTATUS hash_input(void *bad) { return BCryptHash(hmac, secret, 40, bad, 32, digest, 32); }
static NTSTATUS hash_output(void *bad) { return BCryptHash(hmac, secret, 40, text, 32, bad, 32); }

static NTSTATUS verify_signature(void *bad) { return BCryptVerifySignature(ecdsa_pair, NULL, digest, 32, bad, 64, 0); }
static NTSTATUS sign_output(void *bad) {
    ULONG n;
    return BCryptSignHash(ecdsa_pair, NULL, digest, 32, bad, 64, &n, 0);
}

static NTSTATUS oaep_input(void *bad) {
    BCRYPT_OAEP_PADDING_INFO info = {BCRYPT_SHA256_ALGORITHM, secret, 20};
    ULONG n;
    return BCryptEncrypt(rsa_pair, bad, 16, &info, NULL, 0, out, sizeof out, &n, BCRYPT_PAD_OAEP);
}
static NTSTATUS oaep_output(void *bad) {
    BCRYPT_OAEP_PADDING_INFO info = {BCRYPT_SHA256_ALGORITHM, secret, 20};
    ULONG n;
    return BCryptEncrypt(rsa_pair, text, 16, &info, NULL, 0, bad, 128, &n, BCRYPT_PAD_OAEP);
}

/// The second text of a list that BCryptDeriveKey hashes with the secret.
static NTSTATUS derive_list(void *bad) {
    static BCRYPT_SECRET_HANDLE agreed;
    BCryptBuffer b[] = {{sizeof L"SHA256", KDF_HASH_ALGORITHM, (void *)L"SHA256"}, {24, KDF_SECRET_PREPEND, secret}, {24, KDF_SECRET_APPEND, bad}};
    BCryptBufferDesc list = {BCRYPTBUFFER_VERSION, 3, b};
    ULONG n;
    if (!agreed) BCryptSecretAgreement(pair, pair, &agreed, 0);
    return BCryptDeriveKey(agreed, BCRYPT_KDF_HASH, &list, out, 32, &n, 0);
}

static NTSTATUS authenticated(BOOL encrypt, BCRYPT_KEY_HANDLE k, void *more) {
    static BYTE nonce[12] = {3}, tag[16];
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO info;
    BCRYPT_INIT_AUTH_MODE_INFO(info);
    info.pbNonce = nonce, info.cbNonce = 12, info.pbTag = tag, info.cbTag = 16, info.pbAuthData = more, info.cbAuthData = 32;
    ULONG n;
    return (encrypt ? BCryptEncrypt : BCryptDecrypt)(k, text, 64, &info, NULL, 0, out, 64, &n, 0);
}
static NTSTATUS gcm_data(void *bad) { return authenticated(TRUE, gcm_key, bad); }
static NTSTATUS chacha_data(void *bad) { return authenticated(FALSE, chacha_key, bad); }

/// The salt of an HKDF key: the call has a copy of the key's secret.
static NTSTATUS hkdf_salt(void *bad) {
    static BCRYPT_KEY_HANDLE k;
    if (!k) k = symmetric(hkdf), BCryptSetProperty(k, L"HkdfHashAlgorithm", (BYTE *)L"SHA256", sizeof L"SHA256", 0);
    return BCryptSetProperty(k, L"HkdfSaltAndFinalize", bad, 32, 0);
}

/// A provider's name that begins well and has no end.
static NTSTATUS open_name(void *unused) {
    static WCHAR *name;
    BCRYPT_ALG_HANDLE a;
    DWORD old;
    (void)unused;
    if (!name) {
        BYTE *two = VirtualAlloc(NULL, 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        VirtualProtect(two + 4096, 4096, PAGE_NOACCESS, &old);
        name = (WCHAR *)(two + 4096) - 8;
        memcpy(name, L"MinwineX", 16);
    }
    return BCryptOpenAlgorithmProvider(&a, BCRYPT_SHA256_ALGORITHM, name, 0);
}

static NTSTATUS resolve_names(void *bad) {
    ULONG n = 0;
    CRYPT_PROVIDER_REFS *refs = NULL;
    return BCryptResolveProviders(L"Default", BCRYPT_HASH_INTERFACE, L"SHA256", bad, CRYPT_UM, CRYPT_ALL_PROVIDERS, &n, &refs);
}

static NTSTATUS query_names(void *bad) {
    ULONG n = 0;
    CRYPT_CONTEXT_FUNCTION_PROVIDERS *list = NULL;
    return BCryptEnumContextFunctionProviders(CRYPT_LOCAL, L"Default", BCRYPT_HASH_INTERFACE, bad, &n, &list);
}

/// Nothing is written: the name of the function is bad.
static NTSTATUS add_names(void *bad) {
    return BCryptAddContextFunction(CRYPT_LOCAL, L"Default", BCRYPT_HASH_INTERFACE, bad, CRYPT_PRIORITY_BOTTOM);
}

static NTSTATUS register_names(void *bad) {
    typedef NTSTATUS(WINAPI * Register)(const WCHAR *, ULONG, CRYPT_PROVIDER_REG *);
    static Register f;
    WCHAR *aliases[] = {(WCHAR *)L"MinwineAliasOne", bad}, *functions[] = {(WCHAR *)L"SHA256"};
    CRYPT_INTERFACE_REG hashes = {BCRYPT_HASH_INTERFACE, CRYPT_LOCAL, 1, functions}, *interfaces[] = {&hashes};
    CRYPT_IMAGE_REG image = {(WCHAR *)L"minwine-never.dll", 1, interfaces};
    CRYPT_PROVIDER_REG reg = {2, aliases, &image, NULL};
    if (!f) f = (Register)GetProcAddress(GetModuleHandleW(L"bcrypt.dll"), "BCryptRegisterProvider");
    return f(L"MinwineNever", 0, &reg);
}

static void texts(void) {
    reads(hash_input, "texts.hash-input");
    reads(hash_output, "texts.hash-output");
    reads(verify_signature, "texts.verify-signature");
    reads(sign_output, "texts.sign-output");
    reads(oaep_input, "texts.oaep-input");
    reads(oaep_output, "texts.oaep-output");
    reads(derive_list, "texts.derive-list");
    reads(gcm_data, "texts.gcm-data");
    reads(chacha_data, "texts.chacha20-data");
    reads(hkdf_salt, "texts.hkdf-salt");
}

static void names(void) {
    reads(open_name, "texts.open-provider");
    reads(resolve_names, "texts.resolve-provider");
    reads(query_names, "texts.query-function");
    reads(add_names, "texts.add-function");
    reads(register_names, "texts.register-aliases");
    reads(contexts_size, "list.contexts-size");
    reads(contexts_list, "list.contexts");
    if (!own) contexts_kept();
}

// ------------------------------------------------------------- a race

static HANDLE go;
static BYTE *salt;

static DWORD WINAPI takes_salt(void *unused) {
    DWORD old;
    (void)unused;
    HeapLock(GetProcessHeap());
    SetEvent(go);
    Sleep(60);
    VirtualProtect(salt, 4096, PAGE_NOACCESS, &old);
    HeapUnlock(GetProcessHeap());
    return 0;
}

static NTSTATUS derive_salted(void *unused) {
    static BYTE password[3000], key[400];
    (void)unused;
    return BCryptDeriveKeyPBKDF2(hmac, password, sizeof password, salt, 32, 2, key, sizeof key, 0);
}

/// Another thread takes the salt away when the call has looked at it and waits for
/// the heap: the copy of the password does not stay.
static void salt_race(void) {
    if (!wanted("texts.pbkdf2-salt-race")) return;
    int left = 0, raised = 0;
    DWORD old;
    salt = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    go = CreateEventA(NULL, FALSE, FALSE, NULL);
    call = derive_salted;
    for (int i = 0; i < 12; i++) {
        VirtualProtect(salt, 4096, PAGE_READWRITE, &old);
        HANDLE t = CreateThread(NULL, 0, takes_salt, NULL, 0, NULL);
        WaitForSingleObject(go, INFINITE);
        DWORD code = caught(NULL);
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
        // From the fourth on, so that the threads' own blocks do not count.
        if (i == 3) left = in_use();
        raised += code == STATUS_ACCESS_VIOLATION;
    }
    left = in_use() - left;
    // A call that takes none of the heap's memory does not wait for it.
    if (raised < 12) printf("  %d of 12 calls raise\n", raised);
    SAY(left < 4, "8 calls leave %d", left);
    check(left < 4, "", "texts.pbkdf2-salt-race");
}

#ifdef _WIN64
// ------------------------------------------------------------- a registered provider's
// m9_bcrypt_testprov.dll, in the system directory as Windows wants it.

#define TOY L"MinwineToyHash"
#define TOY_IMAGE L"m9_bcrypt_testprov.dll"
#define TOY_PROVIDER L"MinwineFaultsProvider"
static BCRYPT_ALG_HANDLE toy;
static BCRYPT_HASH_HANDLE toy_hash;

static NTSTATUS toy_algorithm(void *o) { return BCryptOpenAlgorithmProvider(o, TOY, TOY_PROVIDER, 0); }
static NTSTATUS toy_new_hash(void *o) { return BCryptCreateHash(toy, o, NULL, 0, NULL, 0, 0); }
static NTSTATUS toy_new_hash_here(void *o) { return BCryptCreateHash(toy, o, pool, sizeof pool, NULL, 0, 0); }
static NTSTATUS toy_hash_copy(void *o) { return BCryptDuplicateHash(toy_hash, o, NULL, 0, 0); }

static void routed(void) {
    typedef NTSTATUS(WINAPI * Register)(const WCHAR *, ULONG, CRYPT_PROVIDER_REG *);
    typedef NTSTATUS(WINAPI * Unregister)(const WCHAR *);
    HMODULE dll = GetModuleHandleW(L"bcrypt.dll");
    WCHAR *functions[] = {(WCHAR *)TOY};
    CRYPT_INTERFACE_REG hashes = {BCRYPT_HASH_INTERFACE, CRYPT_LOCAL, 1, functions}, *interfaces[] = {&hashes};
    CRYPT_IMAGE_REG image = {(WCHAR *)TOY_IMAGE, 1, interfaces};
    CRYPT_PROVIDER_REG reg = {0, NULL, &image, NULL};
    WCHAR from[MAX_PATH], to[MAX_PATH];
    GetModuleFileNameW(NULL, from, MAX_PATH);
    wcscpy(wcsrchr(from, L'\\') + 1, TOY_IMAGE);
    GetSystemDirectoryW(to, MAX_PATH);
    wcscat(to, L"\\" TOY_IMAGE);
    BOOL copied = CopyFileW(from, to, FALSE);
    NTSTATUS r = ((Register)GetProcAddress(dll, "BCryptRegisterProvider"))(TOY_PROVIDER, CRYPT_OVERWRITE, &reg);
    NTSTATUS a = toy_algorithm(&toy), h = a ? a : BCryptCreateHash(toy, &toy_hash, NULL, 0, NULL, 0, 0);
    SAY(copied && !r && !a && !h, "copied %d register %#lx open %#lx hash %#lx", copied, r, a, h);
    gives(toy_algorithm, close_algorithm, "new.routed-algorithm");
    gives(toy_new_hash, destroy_multi, "new.routed-hash");
    gives(toy_new_hash_here, destroy_multi, "new.routed-hash-own-buffer");
    gives(toy_hash_copy, destroy_multi, "new.routed-hash-copy");
    ((Unregister)GetProcAddress(dll, "BCryptUnregisterProvider"))(TOY_PROVIDER);
}
#endif

int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
    } parts[] = {{"hashes", hashes}, {"keys", keys},   {"pairs", pairs},          {"notify", notify}, {"lists", lists},
                 {"texts", texts},   {"names", names}, {"salt-race", salt_race},
#ifdef _WIN64
                 {"routed", routed},
#endif
    };
    const char *part = argc > 1 ? argv[1] : "";
    own = !strcmp(part, "own"), all = *part && !own;
    AddVectoredExceptionHandler(1, handler);
    page = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    make_all();
    for (size_t i = 0; i < sizeof parts / sizeof *parts; i++)
        if (!all || !strcmp(part, "all") || !strcmp(part, parts[i].name)) parts[i].run();
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
