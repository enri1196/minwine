// level: crt
// link: bcrypt
//
// M11, D1424, self-checking (D49, oracle = no): bcrypt.dll when a handle names
// another object by the time a call looks at it again, and when a call takes
// memory while another thread needs the same object.
//
// A handle is an object's address. An object in a buffer of the program's gives
// its handle to the next one made there, so every run replaces it. Two ways hold
// a call up in its middle:
//   a page   without access that the call touches: the program's handler gives
//            it back and changes there what another thread could have changed;
//   a heap   that this thread has locked (HeapLock): the call waits in its
//            allocation.
// The call must answer as if the change had come before it or after it, and it
// writes nothing past the buffer it was given.
//
// With the argument `own`: the checks that Windows itself does not pass (native
// run 52177719874). It goes on with the object that has the handle by then: it
// writes a longer secret past the program's buffer, hashes into an object of
// another kind, and derives a key from a secret that was used up. minwine refuses
// that object.
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <bcrypt.h>
#include <stdio.h>
#include <string.h>

typedef BCRYPT_KEY_HANDLE Key;
typedef BCRYPT_HASH_HANDLE Hash;

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    fflush(stdout);
    failures += !ok;
}

/// What a check that failed has found.
#define SAY(ok, ...) ((ok) ? (void)0 : (void)(printf("  "), printf(__VA_ARGS__), printf("\n")))

/// Two pages: the second is without access until its fault, which `act` answers.
static BYTE *pages, *page;
static void (*act)(void);
static int faults;

static LONG CALLBACK handler(EXCEPTION_POINTERS *e) {
    BYTE *at = (BYTE *)(e->ExceptionRecord->ExceptionInformation[1] & ~(ULONG_PTR)4095);
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION || !act || at != page || faults) return EXCEPTION_CONTINUE_SEARCH;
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

/// Do the `n` threads end within 10 s? If not, the check fails and the process
/// ends here.
static void none_waits(int n, const HANDLE *t, const char *what) {
    if (WaitForMultipleObjects(n, t, TRUE, 10000) != WAIT_TIMEOUT) {
        for (int i = 0; i < n; i++) CloseHandle(t[i]);
        return;
    }
    // Nothing that may need the heap: another thread has it.
    char line[80] = "  waits for ever\ncheck ";
    DWORD written;
    lstrcatA(line, what), lstrcatA(line, " no\n");
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, lstrlenA(line), &written, NULL);
    TerminateProcess(GetCurrentProcess(), 1);
}

static HANDLE go;
static void (*slow)(void), (*change)(void);

static DWORD WINAPI caller(void *unused) {
    (void)unused;
    WaitForSingleObject(go, INFINITE);
    slow();
    return 0;
}

static DWORD WINAPI owner(void *unused) {
    (void)unused;
    HeapLock(GetProcessHeap());
    SetEvent(go);
    Sleep(100);
    change();
    HeapUnlock(GetProcessHeap());
    return 0;
}

/// Runs `call` on one thread and, on another one that has locked the heap,
/// `then` while `call` waits in its first allocation. Both must end.
static void change_held(void (*call)(void), void (*then)(void), const char *what) {
    slow = call, change = then;
    go = CreateEventA(NULL, FALSE, FALSE, NULL);
    HANDLE t[2] = {CreateThread(NULL, 0, caller, NULL, 0, NULL)};
    Sleep(50);
    t[1] = CreateThread(NULL, 0, owner, NULL, 0, NULL);
    none_waits(2, t, what);
    CloseHandle(go);
}

// ------------------------------------------------------------- objects

/// Where the first object of a test is, and the next one made there.
static __attribute__((aligned(16))) BYTE pool[3000];
static BYTE secret[2048];

static BCRYPT_ALG_HANDLE provider(const WCHAR *name) {
    BCRYPT_ALG_HANDLE a = NULL;
    NTSTATUS st = BCryptOpenAlgorithmProvider(&a, name, NULL, 0);
    SAY(!st, "no %ls: %#lx", name, st);
    return a;
}

static ULONG dword(BCRYPT_HANDLE h, const WCHAR *name) {
    ULONG v = 0, n;
    BCryptGetProperty(h, name, (BYTE *)&v, sizeof v, &n, 0);
    return v;
}

/// A symmetric or KDF key of `n` bytes `fill` in the pool.
static Key pool_key(const WCHAR *name, int fill, ULONG n) {
    Key k = NULL;
    memset(secret, fill, sizeof secret);
    NTSTATUS st = BCryptGenerateSymmetricKey(provider(name), &k, pool, sizeof pool, secret, n, 0);
    SAY(!st, "no key of %ls: %#lx", name, st);
    return k;
}

/// A hash in the pool, with a secret of `n` bytes.
static Hash pool_hash(const WCHAR *name, ULONG n) {
    Hash h = NULL;
    NTSTATUS st = BCryptCreateHash(provider(name), &h, pool, sizeof pool, n ? secret : NULL, n, 0);
    SAY(!st, "no hash of %ls: %#lx", name, st);
    return h;
}

/// The page from `at` on, which no call may write: does it hold?
static void set_canary(void) { memset(page, 0xCC, 4096); }

static BOOL canary_holds(ULONG at) {
    ULONG first = 4096, last = 0;
    for (ULONG i = at; i < 4096; i++)
        if (page[i] != 0xCC) first = min(first, i), last = i;
    SAY(!last, "written from %lu to %lu past a buffer of %lu bytes", first - at, last - at, at);
    return !last;
}

static Key key1, key2;
static Hash hash1, hash2;

// ------------------------------------------------------------- copies

static void rc4_instead(void) {
    BCryptDestroyKey(key1);
    key2 = pool_key(L"RC4", 2, 16);
}

/// A longer key has the handle when the copy's buffer has been touched.
static void copy_of_longer_key(void) {
    ULONG room = dword(provider(L"CHACHA20_POLY1305"), BCRYPT_OBJECT_LENGTH);
    Key copy = NULL;
    key1 = pool_key(L"CHACHA20_POLY1305", 1, 32);
    set_canary();
    arm(rc4_instead);
    NTSTATUS st = BCryptDuplicateKey(key1, &copy, page, room, 0);
    act = NULL;
    BOOL holds = canary_holds(room);
    if (!st) BCryptDestroyKey(copy);
    SAY(faults && key1 == key2, "faults %d handle again %d copy %#lx", faults, key1 == key2, st);
    check(faults && holds && canary_holds(room), "key.copy-of-longer");
}

static void aes_instead(void) {
    BCryptDestroyKey(key1);
    key2 = pool_key(L"AES", 2, 16);
}

/// A key of another kind, in a longer buffer, has the handle: the copy's end
/// wipes no more than the copy's buffer.
static void copy_of_other_kind(void) {
    ULONG room = dword(provider(L"SP800_108_CTR_HMAC"), BCRYPT_OBJECT_LENGTH);
    Key copy = NULL;
    key1 = pool_key(L"SP800_108_CTR_HMAC", 1, 32);
    set_canary();
    arm(aes_instead);
    NTSTATUS st = BCryptDuplicateKey(key1, &copy, page, room, 0);
    act = NULL;
    if (!st) BCryptDestroyKey(copy);
    SAY(faults && key1 == key2, "faults %d handle again %d copy %#lx", faults, key1 == key2, st);
    check(faults && canary_holds(room), "key.copy-of-other-kind");
}

static void gmac_instead(void) {
    BCryptDestroyHash(hash1);
    hash2 = pool_hash(L"AES-GMAC", 16);
}

/// A longer hash has the handle: its copy, and the copy's end, stay in the
/// buffer.
static void copy_of_longer_hash(void) {
    ULONG room = dword(provider(L"MD5"), BCRYPT_OBJECT_LENGTH);
    Hash copy = NULL;
    hash1 = pool_hash(L"MD5", 0);
    set_canary();
    arm(gmac_instead);
    NTSTATUS st = BCryptDuplicateHash(hash1, &copy, page, room, 0);
    act = NULL;
    if (!st) BCryptDestroyHash(copy);
    SAY(faults && hash1 == hash2, "faults %d handle again %d copy %#lx", faults, hash1 == hash2, st);
    check(faults && canary_holds(room), "hash.copy-of-longer");
}

static void long_secret_instead(void) {
    BCryptDestroyKey(key1);
    key2 = pool_key(L"SP800_108_CTR_HMAC", 2, 2048);
}

/// A key with a longer secret has the handle when the output has been touched.
static void export_of_longer(void) {
    ULONG room = sizeof(BCRYPT_KEY_DATA_BLOB_HEADER) + 16, n = 0;
    key1 = pool_key(L"SP800_108_CTR_HMAC", 1, 16);
    set_canary();
    arm(long_secret_instead);
    NTSTATUS st = BCryptExportKey(key1, NULL, BCRYPT_KEY_DATA_BLOB, page, room, &n, 0);
    act = NULL;
    SAY(faults && key1 == key2, "faults %d handle again %d export %#lx", faults, key1 == key2, st);
    check(faults && canary_holds(room), "key.export-of-longer");
}

static BYTE derived[32];
static NTSTATUS derive_status;

static NTSTATUS derive(Key k, BYTE *out) {
    static BYTE label[4] = "abc", context[4] = "def";
    BCryptBuffer b[] = {{sizeof L"SHA256", KDF_HASH_ALGORITHM, (void *)L"SHA256"},
                        {sizeof label, KDF_LABEL, label},
                        {sizeof context, KDF_CONTEXT, context}};
    BCryptBufferDesc list = {BCRYPTBUFFER_VERSION, 3, b};
    ULONG n;
    return BCryptKeyDerivation(k, &list, out, 32, &n, 0);
}

static void derive_first(void) { derive_status = derive(key1, derived); }

static void longer_instead(void) {
    BCryptDestroyKey(key1);
    key2 = pool_key(L"SP800_108_CTR_HMAC", 2, 64);
}

/// A key with a longer secret has the handle when room for the first one's has
/// been taken.
static void derive_from_which(void) {
    BYTE first[32], second[32];
    key1 = pool_key(L"SP800_108_CTR_HMAC", 1, 16);
    NTSTATUS a = derive(key1, first);
    change_held(derive_first, longer_instead, "key.derive-replaced");
    NTSTATUS b = derive(key2, second);
    SAY(!a && !b, "derive %#lx %#lx", a, b);
    check(!a && !b && key1 == key2 && (derive_status || !memcmp(derived, first, 32) || !memcmp(derived, second, 32)), "key.derive-replaced");
}

// ------------------------------------------------------------- hashes

static const WCHAR *instead;

static void hash_instead(void) {
    BCryptDestroyHash(hash1);
    hash2 = pool_hash(instead, 0);
}

static ULONG value(Hash h, BYTE *out) {
    ULONG n = dword(h, BCRYPT_HASH_LENGTH);
    return BCryptFinishHash(h, out, n, 0) ? 0 : n;
}

/// Another hash has the handle when the first part of the data is hashed: it
/// gets all of the data or none.
static void data_of_which(const WCHAR *before, const WCHAR *after, const char *what) {
    BYTE got[64], none[64], all[64], *data = page - 1024;
    instead = after;
    memset(data, 'a', 1088);
    hash1 = pool_hash(after, 0);
    ULONG n = value(hash1, none);
    BCryptDestroyHash(hash1);
    hash1 = pool_hash(after, 0);
    BCryptHashData(hash1, data, 1088, 0);
    value(hash1, all);
    BCryptDestroyHash(hash1);
    hash1 = pool_hash(before, 0);
    arm(hash_instead);
    NTSTATUS st = BCryptHashData(hash1, data, 1088, 0);
    act = NULL;
    ULONG m = value(hash2, got);
    BOOL ok = faults && hash1 == hash2 && m == n && (!memcmp(got, none, n) || !memcmp(got, all, n));
    SAY(ok, "faults %d handle again %d data %#lx value of %lu bytes", faults, hash1 == hash2, st, m);
    check(ok, what);
}

static void data_tests(void) { data_of_which(L"SHA256", L"SHA256", "hash.data-replaced"); }

static void data_other_tests(void) { data_of_which(L"SHA512", L"MD5", "hash.data-other-kind"); }

static NTSTATUS data_status;

static void hash_gone(void) {
    BCryptDestroyHash(hash1);
    memset(pool, 0xCC, sizeof pool);
}

static void hash_page(void) { data_status = BCryptHashData(hash1, page - 1024, 1088, 0); }

/// The hash is destroyed and its buffer used for something else.
static void data_of_none(void) {
    hash1 = pool_hash(L"SHA256", 0);
    arm(hash_gone);
    slow = hash_page;
    go = CreateEventA(NULL, FALSE, TRUE, NULL);
    HANDLE t = CreateThread(NULL, 0, caller, NULL, 0, NULL);
    none_waits(1, &t, "hash.data-gone");
    act = NULL;
    SAY(data_status, "data %#lx", data_status);
    check(faults && data_status, "hash.data-gone");
}

/// Another hash has the handle when the value is written: it is not finished.
static void finish_which(void) {
    BYTE got[64];
    hash1 = pool_hash(L"SHA256", 0);
    instead = L"SHA256";
    arm(hash_instead);
    NTSTATUS st = BCryptFinishHash(hash1, page, 32, 0);
    act = NULL;
    NTSTATUS more = BCryptHashData(hash2, secret, 16, 0);
    ULONG n = value(hash2, got);
    SAY(faults && !more && n == 32, "faults %d finish %#lx then data %#lx value of %lu bytes", faults, st, more, n);
    check(faults && !more && n == 32, "hash.finish-replaced");
}

// ------------------------------------------------------------- encryption

static BYTE seven[16];

static void cbc_instead(void) {
    BCryptDestroyKey(key1);
    key2 = pool_key(L"AES", 2, 16);
    BCryptSetProperty(key2, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_CBC, sizeof BCRYPT_CHAIN_MODE_CBC, 0);
    memset(seven, 0x77, 16);
    BCryptSetProperty(key2, BCRYPT_INITIALIZATION_VECTOR, seven, 16, 0);
}

/// Another key has the handle when the IV is read: the chain of the first key
/// does not go on in it.
static void iv_of_which(void) {
    BYTE in[32] = {1}, out[32], iv[16] = {0};
    ULONG n;
    key1 = pool_key(L"AES", 1, 16);
    BCryptSetProperty(key1, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_CBC, sizeof BCRYPT_CHAIN_MODE_CBC, 0);
    memset(page, 5, 16);
    arm(cbc_instead);
    NTSTATUS st = BCryptEncrypt(key1, in, 32, NULL, page, 16, out, 32, &n, 0);
    act = NULL;
    NTSTATUS get = BCryptGetProperty(key2, BCRYPT_INITIALIZATION_VECTOR, iv, 16, &n, 0);
    BOOL ok = faults && key1 == key2 && (get || !memcmp(iv, seven, 16));
    SAY(ok, "faults %d encrypt %#lx get %#lx iv %02x", faults, st, get, iv[0]);
    check(ok, "key.chain-replaced");
}

static void ecb_instead(void) {
    BCryptDestroyKey(key1);
    key2 = pool_key(L"AES", 2, 16);
    BCryptSetProperty(key2, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_ECB, sizeof BCRYPT_CHAIN_MODE_ECB, 0);
}

/// A key of another mode has the handle when the input has been touched: the
/// text is encrypted with one key in that key's mode.
static void mode_of_which(void) {
    BYTE out[32] = {0}, first[32] = {0}, second[32] = {0};
    ULONG n;
    key1 = pool_key(L"AES", 1, 16);
    BCryptSetProperty(key1, BCRYPT_CHAINING_MODE, (BYTE *)BCRYPT_CHAIN_MODE_CBC, sizeof BCRYPT_CHAIN_MODE_CBC, 0);
    memset(page, 5, 32);
    BCryptEncrypt(key1, page, 32, NULL, NULL, 0, first, 32, &n, 0);
    BCryptSetProperty(key1, BCRYPT_INITIALIZATION_VECTOR, second, 16, 0);
    arm(ecb_instead);
    NTSTATUS st = BCryptEncrypt(key1, page, 32, NULL, NULL, 0, out, 32, &n, 0);
    act = NULL;
    BCryptEncrypt(key2, page, 32, NULL, NULL, 0, second, 32, &n, 0);
    BOOL ok = faults && key1 == key2 && (st || !memcmp(out, first, 32) || !memcmp(out, second, 32));
    SAY(ok, "faults %d encrypt %#lx", faults, st);
    check(ok, "key.mode-replaced");
}

// ------------------------------------------------------------- key pairs
// A key pair is always bcrypt.dll's own block: others are made until one has the
// handle. P-384's material is not as long as the block, which it would take.

static BYTE public[512], signature[132], digest[32];
static ULONG public_len;
static const WCHAR *public_alg;
static BOOL again;

static Key key_pair(const WCHAR *name, ULONG bits) {
    Key k = NULL;
    NTSTATUS st = BCryptGenerateKeyPair(provider(name), &k, bits, 0);
    if (!st) st = BCryptFinalizeKeyPair(k, 0);
    SAY(!st, "no key pair of %ls: %#lx", name, st);
    return k;
}

static void pair_instead(void) {
    BCRYPT_ALG_HANDLE alg = provider(public_alg);
    BCryptDestroyKey(key1);
    for (int i = 0; !again && i < 200; i++) {
        BCryptImportKeyPair(alg, NULL, BCRYPT_ECCPUBLIC_BLOB, &key2, public, public_len, 0);
        again = key1 == key2;
    }
}

/// `key1`, a key pair of one algorithm that has signed, and a key of another one
/// to come after it.
static NTSTATUS two_pairs(const WCHAR *one, ULONG bits, const WCHAR *next, ULONG next_bits) {
    ULONG n;
    Key k = key_pair(public_alg = next, next_bits);
    BCryptExportKey(k, NULL, BCRYPT_ECCPUBLIC_BLOB, public, sizeof public, &public_len, 0);
    key1 = key_pair(one, bits);
    again = FALSE;
    return BCryptSignHash(key1, NULL, digest, 32, signature, sizeof signature, &n, 0);
}

/// A key pair of a shorter curve has the handle when the hash is read.
static void verify_with_which(void) {
    NTSTATUS made = two_pairs(BCRYPT_ECDSA_P521_ALGORITHM, 521, BCRYPT_ECDSA_P384_ALGORITHM, 384);
    memcpy(page, digest, 32);
    arm(pair_instead);
    NTSTATUS st = BCryptVerifySignature(key1, NULL, page, 32, signature, sizeof signature, 0);
    act = NULL;
    SAY(again, "the handle was not given again");
    SAY(!made && faults, "sign %#lx faults %d verify %#lx", made, faults, st);
    check(!made && faults, "keypair.verify-replaced");
}

/// One of a longer curve has it when the blob's type is read: the blob is one
/// key's.
static void export_which(void) {
    BYTE blob[512], first[512];
    ULONG n = 0, first_len = 0;
    two_pairs(BCRYPT_ECDSA_P384_ALGORITHM, 384, BCRYPT_ECDSA_P521_ALGORITHM, 521);
    BCryptExportKey(key1, NULL, BCRYPT_ECCPUBLIC_BLOB, first, sizeof first, &first_len, 0);
    memcpy(page, BCRYPT_ECCPUBLIC_BLOB, sizeof BCRYPT_ECCPUBLIC_BLOB);
    arm(pair_instead);
    NTSTATUS st = BCryptExportKey(key1, NULL, (WCHAR *)page, blob, sizeof blob, &n, 0);
    act = NULL;
    BOOL ok = faults && (st || (n == first_len && !memcmp(blob, first, n)) || (n == public_len && !memcmp(blob, public, n)));
    SAY(again, "the handle was not given again");
    SAY(ok, "faults %d export %#lx of %lu bytes, not of one key", faults, st, n);
    check(ok, "keypair.export-replaced");
}

static NTSTATUS finalize_status;

static void finalize(void) { finalize_status = BCryptFinalizeKeyPair(key1, 0); }

static void shorter(void) {
    ULONG bits = 512;
    BCryptSetProperty(key1, BCRYPT_KEY_LENGTH, (BYTE *)&bits, sizeof bits, 0);
}

/// The length is set while the key pair is made: the key has one length.
static void finalize_changed(void) {
    BYTE blob[600];
    BCRYPT_RSAKEY_BLOB *b = (void *)blob;
    ULONG n = 0;
    NTSTATUS st = BCryptGenerateKeyPair(provider(BCRYPT_RSA_ALGORITHM), &key1, 1024, 0);
    change_held(finalize, shorter, "keypair.finalize-changed");
    if (!st) st = BCryptExportKey(key1, NULL, BCRYPT_RSAPUBLIC_BLOB, blob, sizeof blob, &n, 0);
    ULONG bits = dword(key1, BCRYPT_KEY_LENGTH);
    BOOL ok = !st && !finalize_status && b->BitLength == bits && b->cbModulus == bits / 8;
    SAY(ok, "finalize %#lx export %#lx length %lu blob %lu modulus %lu bytes", finalize_status, st, bits, b->BitLength, b->cbModulus);
    check(ok, "keypair.finalize-changed");
}

// ------------------------------------------------------------- secrets

static BCRYPT_SECRET_HANDLE agreed;
static BYTE inner[32];

static NTSTATUS concat(BYTE *party, BYTE *out) {
    static BYTE id[4] = "id", u[4] = "uu";
    BCryptBuffer b[] = {{sizeof id, KDF_ALGORITHMID, id}, {sizeof u, KDF_PARTYUINFO, u}, {4, KDF_PARTYVINFO, party}};
    BCryptBufferDesc list = {BCRYPTBUFFER_VERSION, 3, b};
    ULONG n;
    return BCryptDeriveKey(agreed, BCRYPT_KDF_SP80056A_CONCAT, &list, out, 32, &n, 0);
}

static void spend(void) {
    static BYTE v[4] = "vv";
    concat(v, inner);
    memcpy(page, v, 4);
}

static void agree(void) {
    Key a = key_pair(BCRYPT_ECDH_P256_ALGORITHM, 256), b = key_pair(BCRYPT_ECDH_P256_ALGORITHM, 256);
    NTSTATUS st = BCryptSecretAgreement(a, b, &agreed, 0);
    SAY(!st, "no secret: %#lx", st);
}

/// Another thread uses the secret up when a parameter is read: this call has no
/// key, or the same one.
static void spent(void) {
    BYTE out[32] = {0};
    agree();
    arm(spend);
    NTSTATUS st = concat(page, out);
    act = NULL;
    BOOL ok = faults && (st || !memcmp(out, inner, 32));
    SAY(ok, "faults %d derive %#lx: another key", faults, st);
    check(ok, "secret.spent-meanwhile");
}

// ------------------------------------------------------------- the heap
// A call that waits for the heap has not locked its object: the thread that has
// the heap can use it.

static BYTE shared_out[600];

static void copy_kmac(void) {
    Hash h = NULL;
    BCryptDuplicateHash(hash1, &h, NULL, 0, 0);
}

static void feed_kmac(void) { BCryptHashData(hash1, secret, 16, 0); }

static void hash_heap(void) {
    hash1 = pool_hash(L"KMAC256", 32);
    change_held(copy_kmac, feed_kmac, "hash.no-memory-under-lock");
    check(1, "hash.no-memory-under-lock");
}

static void export_first(void) {
    ULONG n;
    BCryptExportKey(key1, NULL, BCRYPT_KEY_DATA_BLOB, shared_out, sizeof shared_out, &n, 0);
}

static void copy_first(void) {
    Key copy;
    BCryptDuplicateKey(key1, &copy, NULL, 0, 0);
}

static void key_heap(void) {
    key1 = pool_key(L"SP800_108_CTR_HMAC", 1, 512);
    change_held(export_first, copy_first, "key.no-memory-under-lock");
    check(1, "key.no-memory-under-lock");
}

static void export_pair(void) {
    ULONG n;
    BCryptExportKey(key1, NULL, BCRYPT_ECCPUBLIC_BLOB, shared_out, sizeof shared_out, &n, 0);
}

static void sign_pair(void) {
    ULONG n;
    BCryptSignHash(key1, NULL, digest, 32, signature, sizeof signature, &n, 0);
}

static void pair_heap(void) {
    key1 = key_pair(BCRYPT_ECDSA_P256_ALGORITHM, 256);
    change_held(export_pair, sign_pair, "keypair.no-memory-under-lock");
    check(1, "keypair.no-memory-under-lock");
}

static void derive_hash(void) {
    ULONG n;
    BYTE out[32];
    BCryptDeriveKey(agreed, BCRYPT_KDF_HASH, NULL, out, 32, &n, 0);
}

static void secret_heap(void) {
    agree();
    change_held(derive_hash, derive_hash, "secret.no-memory-under-lock");
    check(1, "secret.no-memory-under-lock");
}

static void set_function(void) { BCryptSetProperty(hash1, L"FunctionNameString", (BYTE *)"fn", 2, 0); }

static void set_custom(void) { BCryptSetProperty(hash1, L"CustomizationString", (BYTE *)"custom", 6, 0); }

/// Two threads name a CSHAKE's function and customize it: it has both.
static void customize_both(void) {
    BYTE got[64], both[64];
    hash1 = pool_hash(L"CSHAKE256", 0);
    set_function(), set_custom();
    ULONG n = value(hash1, both);
    BCryptDestroyHash(hash1);
    hash1 = pool_hash(L"CSHAKE256", 0);
    change_held(set_function, set_custom, "hash.customize-both");
    ULONG m = value(hash1, got);
    SAY(n && m == n, "values of %lu and %lu bytes", n, m);
    check(n && m == n && !memcmp(got, both, n), "hash.customize-both");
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
        if (WaitForSingleObject(p.hProcess, 40000)) TerminateProcess(p.hProcess, 258);
        WaitForSingleObject(p.hProcess, 5000);
        GetExitCodeProcess(p.hProcess, &code);
        CloseHandle(p.hProcess), CloseHandle(p.hThread);
    }
    if (code) printf("part %s: exit code %#lx\n", name, code), fflush(stdout);
    failures += code != 0;
}

/// With an argument, only that part; with `own`, those that Windows fails.
int main(int argc, char **argv) {
    static const struct {
        const char *name;
        void (*run)(void);
        BOOL own;
    } parts[] = {{"copy-key", copy_of_longer_key, FALSE},
                 {"copy-kind", copy_of_other_kind, FALSE},
                 {"copy-hash", copy_of_longer_hash, FALSE},
                 {"export", export_of_longer, TRUE},
                 {"derive", derive_from_which, FALSE},
                 {"data", data_tests, TRUE},
                 {"data-kind", data_other_tests, TRUE},
                 {"data-gone", data_of_none, TRUE},
                 {"finish", finish_which, TRUE},
                 {"chain", iv_of_which, TRUE},
                 {"mode", mode_of_which, TRUE},
                 {"verify", verify_with_which, FALSE},
                 {"export-pair", export_which, FALSE},
                 {"finalize", finalize_changed, TRUE},
                 {"spent", spent, TRUE},
                 {"customize", customize_both, FALSE},
                 {"hash-heap", hash_heap, FALSE},
                 {"key-heap", key_heap, FALSE},
                 {"pair-heap", pair_heap, FALSE},
                 {"secret-heap", secret_heap, FALSE}};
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
