// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 46 follow-up (D747): the CryptoAPI's hashing through advapi32,
// as SumatraPDF's CalcDigestWin and Notepad++ use it.
//
// - Known answers: RFC 1321's MD5 test suite, FIPS 180-2's SHA-1 and
//   SHA-256 examples (one block, two blocks, a million 'a's in 1000
//   calls) and the empty message, on the contexts Learn names: MD5 and
//   SHA-1 on PROV_RSA_FULL and PROV_RSA_AES, SHA-256 on PROV_RSA_AES.
// - Data added in pieces equals the one-call digest; a call longer than
//   advapi32's 1 KiB piece too.
// - CryptGetHashParam: HP_ALGID, HP_HASHSIZE, HP_HASHVAL; the size query
//   with no buffer; ERROR_MORE_DATA with the length; HP_HASHVAL finishes
//   the hash (NTE_BAD_HASH_STATE after), and gives the same value again.
// - Refusals: SHA-256 on PROV_RSA_FULL and ids of no hash NTE_BAD_ALGID;
//   HMAC and MAC without a session key NTE_BAD_KEY (D1309: MD2, MD4,
//   SSL3_SHAMD5, SHA-384 and SHA-512 are hashes now); flags
//   NTE_BAD_FLAGS; bad handles NTE_BAD_HASH and NTE_BAD_UID; unknown
//   parameters NTE_BAD_TYPE; NULL pointers ERROR_INVALID_PARAMETER; a
//   released context's hash NTE_BAD_UID, still destroyable.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Some rules are
// minwine's reading (D747's "inferred") and no native run has been made,
// so there are no goldens.

#include "k32.h"
#include <wincrypt.h>

static int failures;

static void expect(const char *name, long long got, long long want) {
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static int nibble(char c) {
    return c <= '9' ? c - '0' : c - 'a' + 10;
}

// Does `got` (n bytes) equal the lowercase hex string `want`?
static int same_hex(const BYTE *got, DWORD n, const char *want) {
    DWORD i = 0;
    for (; want[2 * i]; i++)
        if (i >= n || got[i] != (BYTE)(nibble(want[2 * i]) << 4 | nibble(want[2 * i + 1])))
            return 0;
    return i == n;
}

static DWORD len_of(const char *s) {
    DWORD n = 0;
    while (s[n])
        n++;
    return n;
}

struct vector {
    const char *name;
    ALG_ID alg;
    const char *piece;
    DWORD times;
    const char *digest;
};

static const struct vector vectors[] = {
    {"md5-empty", CALG_MD5, "", 1, "d41d8cd98f00b204e9800998ecf8427e"},
    {"md5-a", CALG_MD5, "a", 1, "0cc175b9c0f1b6a831c399e269772661"},
    {"md5-abc", CALG_MD5, "abc", 1, "900150983cd24fb0d6963f7d28e17f72"},
    {"md5-message-digest", CALG_MD5, "message digest", 1, "f96b697d7cb7938d525a2f31aaf161d0"},
    {"md5-alphabet", CALG_MD5, "abcdefghijklmnopqrstuvwxyz", 1, "c3fcd3d76192e4007dfb496cca67e13b"},
    {"md5-alnum", CALG_MD5, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789", 1,
     "d174ab98d277d9f5a5611c2c9f419d9f"},
    {"md5-digits", CALG_MD5, "1234567890", 8, "57edf4a22be3c955ac49da2e2107b67a"},
    {"sha1-empty", CALG_SHA1, "", 1, "da39a3ee5e6b4b0d3255bfef95601890afd80709"},
    {"sha1-abc", CALG_SHA1, "abc", 1, "a9993e364706816aba3e25717850c26c9cd0d89d"},
    {"sha1-two-blocks", CALG_SHA1, "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", 1,
     "84983e441c3bd26ebaae4aa1f95129e5e54670f1"},
    {"sha1-million-a", CALG_SHA1, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
     10000, "34aa973cd4c4daa4f61eeb2bdbad27316534016f"},
    {"sha256-empty", CALG_SHA_256, "", 1, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"},
    {"sha256-abc", CALG_SHA_256, "abc", 1, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"},
    {"sha256-two-blocks", CALG_SHA_256, "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", 1,
     "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"},
    {"sha256-million-a", CALG_SHA_256,
     "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 10000,
     "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"},
};

// One vector on a context of `type`, the data in `times` calls.
static void known_answer(HCRYPTPROV prov, const struct vector *v, const char *tag) {
    HCRYPTHASH h = 0;
    if (!CryptCreateHash(prov, v->alg, 0, 0, &h)) {
        failures++;
        out("FAIL create ");
        out(v->name);
        out(tag);
        out("\n");
        return;
    }
    DWORD n = len_of(v->piece);
    for (DWORD i = 0; i < v->times; i++)
        if (!CryptHashData(h, (const BYTE *)v->piece, n, 0))
            break;
    BYTE value[32];
    DWORD size = 0, size_len = sizeof size, value_len = sizeof value;
    CryptGetHashParam(h, HP_HASHSIZE, (BYTE *)&size, &size_len, 0);
    int ok = CryptGetHashParam(h, HP_HASHVAL, value, &value_len, 0) && value_len == size &&
             same_hex(value, value_len, v->digest);
    if (!ok) {
        failures++;
        out("FAIL kat ");
        out(v->name);
        out(tag);
        out("\n");
    }
    expect("destroy-kat", CryptDestroyHash(h), 1);
}

static void known_answers(void) {
    HCRYPTPROV full = 0, aes = 0;
    expect("acquire-full", CryptAcquireContextW(&full, 0, MS_DEF_PROV_W, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), 1);
    expect("acquire-aes", CryptAcquireContextW(&aes, 0, 0, PROV_RSA_AES, CRYPT_VERIFYCONTEXT), 1);
    for (DWORD i = 0; i < sizeof vectors / sizeof vectors[0]; i++) {
        known_answer(aes, &vectors[i], " (aes)");
        if (vectors[i].alg != CALG_SHA_256)
            known_answer(full, &vectors[i], " (full)");
    }
    expect("release-full", CryptReleaseContext(full, 0), 1);
    expect("release-aes", CryptReleaseContext(aes, 0), 1);
}

static BYTE big[5000];

// The same bytes in one call and in pieces of 1, 7, 64 and the rest.
static void pieces(void) {
    for (DWORD i = 0; i < sizeof big; i++)
        big[i] = (BYTE)(i * 7 + i / 251);
    HCRYPTPROV p = 0;
    CryptAcquireContextA(&p, 0, 0, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
    ALG_ID algs[3] = {CALG_MD5, CALG_SHA1, CALG_SHA_256};
    for (int a = 0; a < 3; a++) {
        HCRYPTHASH one = 0, many = 0;
        CryptCreateHash(p, algs[a], 0, 0, &one);
        CryptCreateHash(p, algs[a], 0, 0, &many);
        expect("pieces-one", CryptHashData(one, big, sizeof big, 0), 1);
        DWORD at = 0, sizes[4] = {1, 7, 64, 0};
        for (int s = 0; at < sizeof big; s++) {
            DWORD n = sizes[s % 4] ? sizes[s % 4] : 1500;
            if (n > sizeof big - at)
                n = sizeof big - at;
            // CRYPT_USERDATA is ignored by Microsoft's providers.
            expect("pieces-many", CryptHashData(many, big + at, n, s & 1 ? CRYPT_USERDATA : 0), 1);
            at += n;
        }
        expect("pieces-zero", CryptHashData(many, 0, 0, 0), 1);
        BYTE x[32], y[32];
        DWORD xl = sizeof x, yl = sizeof y;
        CryptGetHashParam(one, HP_HASHVAL, x, &xl, 0);
        CryptGetHashParam(many, HP_HASHVAL, y, &yl, 0);
        int same = xl == yl;
        for (DWORD i = 0; same && i < xl; i++)
            same = x[i] == y[i];
        expect("pieces-same", same, 1);
        CryptDestroyHash(one);
        CryptDestroyHash(many);
    }
    CryptReleaseContext(p, 0);
}

static void params(void) {
    HCRYPTPROV p = 0;
    CryptAcquireContextW(&p, 0, MS_ENH_RSA_AES_PROV_W, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
    HCRYPTHASH h = 0;
    expect("create-sha256", CryptCreateHash(p, CALG_SHA_256, 0, 0, &h), 1);
    DWORD v = 0, n = sizeof v;
    expect("algid", CryptGetHashParam(h, HP_ALGID, (BYTE *)&v, &n, 0), 1);
    expect("algid-value", v, CALG_SHA_256);
    expect("algid-len", n, 4);
    n = sizeof v;
    expect("hashsize", CryptGetHashParam(h, HP_HASHSIZE, (BYTE *)&v, &n, 0), 1);
    expect("hashsize-value", v, 32);
    // The size query: no buffer, the length set.
    n = 0;
    expect("algid-size-query", CryptGetHashParam(h, HP_ALGID, 0, &n, 0), 1);
    expect("algid-size-query-len", n, 4);
    // A buffer too small: ERROR_MORE_DATA, the length set, nothing written.
    n = 2;
    v = 0x11111111;
    expect("algid-small", CryptGetHashParam(h, HP_ALGID, (BYTE *)&v, &n, 0), 0);
    expect("algid-small-error", GetLastError(), ERROR_MORE_DATA);
    expect("algid-small-len", n, 4);
    expect("algid-small-untouched", v, 0x11111111);
    // Unknown parameters, flags, a NULL length.
    n = sizeof v;
    expect("param-3", CryptGetHashParam(h, 3, (BYTE *)&v, &n, 0), 0);
    expect("param-3-error", GetLastError(), (DWORD)NTE_BAD_TYPE);
    n = sizeof v;
    expect("param-hmac-info", CryptGetHashParam(h, HP_HMAC_INFO, (BYTE *)&v, &n, 0), 0);
    expect("param-hmac-info-error", GetLastError(), (DWORD)NTE_BAD_TYPE);
    n = sizeof v;
    expect("param-flags", CryptGetHashParam(h, HP_ALGID, (BYTE *)&v, &n, 1), 0);
    expect("param-flags-error", GetLastError(), (DWORD)NTE_BAD_FLAGS);
    expect("param-null-len", CryptGetHashParam(h, HP_ALGID, (BYTE *)&v, 0, 0), 0);
    expect("param-null-len-error", GetLastError(), ERROR_INVALID_PARAMETER);
    expect("data-flags", CryptHashData(h, (const BYTE *)"abc", 3, 2), 0);
    expect("data-flags-error", GetLastError(), (DWORD)NTE_BAD_FLAGS);

    // HP_HASHVAL: too small, then the value; the hash is finished.
    expect("data-abc", CryptHashData(h, (const BYTE *)"abc", 3, 0), 1);
    BYTE value[40];
    n = 31;
    expect("hashval-small", CryptGetHashParam(h, HP_HASHVAL, value, &n, 0), 0);
    expect("hashval-small-error", GetLastError(), ERROR_MORE_DATA);
    expect("hashval-small-len", n, 32);
    n = 0;
    expect("hashval-size-query", CryptGetHashParam(h, HP_HASHVAL, 0, &n, 0), 1);
    expect("hashval-size-query-len", n, 32);
    n = sizeof value;
    expect("hashval", CryptGetHashParam(h, HP_HASHVAL, value, &n, 0), 1);
    expect("hashval-len", n, 32);
    expect("hashval-abc",
           same_hex(value, n, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"), 1);
    expect("data-finished", CryptHashData(h, (const BYTE *)"d", 1, 0), 0);
    expect("data-finished-error", GetLastError(), (DWORD)NTE_BAD_HASH_STATE);
    n = sizeof value;
    expect("hashval-again", CryptGetHashParam(h, HP_HASHVAL, value, &n, 0), 1);
    expect("hashval-again-same",
           same_hex(value, n, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"), 1);
    // ALGID and HASHSIZE do not finish a hash.
    HCRYPTHASH g = 0;
    CryptCreateHash(p, CALG_MD5, 0, 0, &g);
    n = sizeof v;
    CryptGetHashParam(g, HP_HASHSIZE, (BYTE *)&v, &n, 0);
    expect("md5-hashsize", v, 16);
    expect("md5-data-after-size", CryptHashData(g, (const BYTE *)"abc", 3, 0), 1);
    n = sizeof value;
    CryptGetHashParam(g, HP_HASHVAL, value, &n, 0);
    expect("md5-abc", same_hex(value, n, "900150983cd24fb0d6963f7d28e17f72"), 1);

    expect("destroy", CryptDestroyHash(h), 1);
    expect("destroy-again", CryptDestroyHash(h), 0);
    expect("destroy-again-error", GetLastError(), (DWORD)NTE_BAD_HASH);
    expect("data-destroyed", CryptHashData(h, (const BYTE *)"a", 1, 0), 0);
    expect("data-destroyed-error", GetLastError(), (DWORD)NTE_BAD_HASH);
    n = sizeof v;
    expect("param-destroyed", CryptGetHashParam(h, HP_ALGID, (BYTE *)&v, &n, 0), 0);
    expect("param-destroyed-error", GetLastError(), (DWORD)NTE_BAD_HASH);
    expect("destroy-null", CryptDestroyHash(0), 0);
    expect("destroy-null-error", GetLastError(), (DWORD)NTE_BAD_HASH);
    expect("destroy-provider", CryptDestroyHash(p), 0);
    expect("destroy-provider-error", GetLastError(), (DWORD)NTE_BAD_HASH);
    CryptDestroyHash(g);
    CryptReleaseContext(p, 0);
}

static void refusals(void) {
    HCRYPTPROV full = 0, aes = 0;
    CryptAcquireContextA(&full, 0, MS_DEF_PROV_A, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT);
    CryptAcquireContextA(&aes, 0, MS_ENH_RSA_AES_PROV_A, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
    HCRYPTHASH h = 0;
    expect("sha256-full", CryptCreateHash(full, CALG_SHA_256, 0, 0, &h), 0);
    expect("sha256-full-error", GetLastError(), (DWORD)NTE_BAD_ALGID);
    ALG_ID refused[] = {CALG_AES_256, CALG_RSA_SIGN, 0};
    for (DWORD i = 0; i < sizeof refused / sizeof refused[0]; i++) {
        expect("refused-alg", CryptCreateHash(aes, refused[i], 0, 0, &h), 0);
        expect("refused-alg-error", GetLastError(), (DWORD)NTE_BAD_ALGID);
    }
    expect("hmac", CryptCreateHash(aes, CALG_HMAC, 0, 0, &h), 0);
    expect("hmac-error", GetLastError(), (DWORD)NTE_BAD_KEY);
    expect("mac-key", CryptCreateHash(full, CALG_MAC, 0x1234, 0, &h), 0);
    expect("mac-key-error", GetLastError(), (DWORD)NTE_BAD_KEY);
    expect("md5-key", CryptCreateHash(full, CALG_MD5, 0x1234, 0, &h), 0);
    expect("md5-key-error", GetLastError(), (DWORD)NTE_BAD_KEY);
    expect("create-flags", CryptCreateHash(full, CALG_MD5, 0, CRYPT_SECRETDIGEST, &h), 0);
    expect("create-flags-error", GetLastError(), (DWORD)NTE_BAD_FLAGS);
    expect("create-null-out", CryptCreateHash(full, CALG_MD5, 0, 0, 0), 0);
    expect("create-null-out-error", GetLastError(), ERROR_INVALID_PARAMETER);
    expect("create-null-prov", CryptCreateHash(0, CALG_MD5, 0, 0, &h), 0);
    expect("create-null-prov-error", GetLastError(), (DWORD)NTE_BAD_UID);
    CryptReleaseContext(aes, 0);

    // A released context's hash: NTE_BAD_UID, still destroyable.
    HCRYPTHASH orphan = 0;
    expect("orphan-create", CryptCreateHash(full, CALG_SHA1, 0, 0, &orphan), 1);
    expect("release", CryptReleaseContext(full, 0), 1);
    expect("create-released", CryptCreateHash(full, CALG_MD5, 0, 0, &h), 0);
    expect("create-released-error", GetLastError(), (DWORD)NTE_BAD_UID);
    expect("orphan-data", CryptHashData(orphan, (const BYTE *)"a", 1, 0), 0);
    expect("orphan-data-error", GetLastError(), (DWORD)NTE_BAD_UID);
    BYTE value[20];
    DWORD n = sizeof value;
    expect("orphan-param", CryptGetHashParam(orphan, HP_HASHVAL, value, &n, 0), 0);
    expect("orphan-param-error", GetLastError(), (DWORD)NTE_BAD_UID);
    expect("orphan-destroy", CryptDestroyHash(orphan), 1);
}

void entry(void) {
    known_answers();
    pieces();
    params();
    refusals();
    out(failures ? "t46 capi hash: failures\n" : "t46 capi hash: ok\n");
    ExitProcess(failures);
}
