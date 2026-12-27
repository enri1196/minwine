// level: crt
// link: advapi32
//
// M11, D1309, self-checking (D49, oracle = no): advapi32's hash helpers and
// the CryptoAPI's keys, by Learn's contracts and against published vectors:
// RFC 1320 (MD4), RFC 1321 (MD5), FIPS 180-2 (SHA-1, SHA-384), RFC 2202
// (HMAC), SP 800-38A (AES), FIPS 81 (DES), RFC 6229 (RC4) and RFC 7515
// appendix A.2 (an RSA signature). Key containers are made, reopened and
// deleted. `native` has the rules and values of Windows run 51923981536
// (docs/m11-evidence/base-api-waves/r1/probes/m11_waves_token_probe-stdout.txt,
// sections `providers` and `provider-keys`). The errors are those of native
// run 52106714478 (D1417), which also ran the rest of this program; what that
// run could not say, as the program was changed after it, is named where it
// is. "observe" lines are inferred rules.
#include "m11_b_p09.h"
#include <wincrypt.h>
#include "m11_b_p09_rsa.h"

typedef struct {
    ULONG state[4], count[2];
    BYTE buffer[64], digest[16];
} MD_CTX;
typedef struct {
    ULONG flag;
    BYTE hash[20];
    ULONG state[5], count[2];
    BYTE buffer[64];
} SHA_CTX_;

static void helpers(void) {
    HMODULE a = GetModuleHandleA("advapi32.dll");
    static const struct {
        const char *init, *update, *final, *want;
    } md[] = {{"MD4Init", "MD4Update", "MD4Final", "a448017aaf21d8525fc10ae87aa6729d"},
              {"MD5Init", "MD5Update", "MD5Final", "900150983cd24fb0d6963f7d28e17f72"}};
    for (int i = 0; i < 2; i++) {
        BYTE room[256] = {0};
        MD_CTX *c = (MD_CTX *)room;
        void(WINAPI * init)(MD_CTX *) = (void *)GetProcAddress(a, md[i].init);
        void(WINAPI * update)(MD_CTX *, const BYTE *, UINT) = (void *)GetProcAddress(a, md[i].update);
        void(WINAPI * final)(MD_CTX *) = (void *)GetProcAddress(a, md[i].final);
        if (init && update && final) {
            init(c);
            update(c, (const BYTE *)"a", 1);
            update(c, (const BYTE *)"bc", 2);
            final(c);
        }
        check(md[i].init, is_hex(c->digest, 16, md[i].want));
    }
    BYTE room[256] = {0};
    ULONG digest[5] = {0};
    void(WINAPI * init)(void *) = (void *)GetProcAddress(a, "A_SHAInit");
    void(WINAPI * update)(void *, const BYTE *, UINT) = (void *)GetProcAddress(a, "A_SHAUpdate");
    void(WINAPI * final)(void *, ULONG *) = (void *)GetProcAddress(a, "A_SHAFinal");
    if (init && update && final) {
        init(room);
        update(room, (const BYTE *)"abc", 3);
        final(room, digest);
    }
    check("A_SHAInit", is_hex(digest, 20, "a9993e364706816aba3e25717850c26c9cd0d89d"));
}

/// A session key of `hex`, by a PLAINTEXTKEYBLOB.
static HCRYPTKEY plain_key(HCRYPTPROV p, ALG_ID alg, const char *hex, DWORD flags) {
    struct {
        BLOBHEADER h;
        DWORD n;
        BYTE key[128];
    } b = {{PLAINTEXTKEYBLOB, CUR_BLOB_VERSION, 0, alg}, 0, {0}};
    b.n = unhex(hex, b.key);
    HCRYPTKEY k = 0;
    if (!CryptImportKey(p, (BYTE *)&b, sizeof b.h + 4 + b.n, 0, flags, &k))
        printf("  import error 0x%lx\n", GetLastError());
    return k;
}

static void ciphers(HCRYPTPROV p) {
    BYTE b[256], iv[16];
    DWORD n, v;
    HCRYPTKEY k = plain_key(p, CALG_AES_128, "2b7e151628aed2a6abf7158809cf4f3c", CRYPT_EXPORTABLE);
    unhex("000102030405060708090a0b0c0d0e0f", iv);
    check("aes-iv", CryptSetKeyParam(k, KP_IV, iv, 0));
    n = unhex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51", b);
    // The two blocks in two calls, then the padding by the last.
    DWORD m = 16;
    check("aes-first", CryptEncrypt(k, 0, FALSE, 0, b, &m, sizeof b) && m == 16);
    m = 16;
    check("aes-last-size", CryptEncrypt(k, 0, TRUE, 0, NULL, &m, 0) && m == 32);
    m = 16;
    check("aes-last", CryptEncrypt(k, 0, TRUE, 0, b + 16, &m, 64) && m == 32);
    check("aes-cbc", is_hex(b, n, "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2"));
    m = 48;
    check("aes-back", CryptDecrypt(k, 0, TRUE, 0, b, &m) && m == 32 &&
                          is_hex(b, 32, "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51"));
    // On a key of its own: in run 52106714478 the refused call came between
    // the two blocks above, and what they gave was no longer the vector.
    HCRYPTKEY other = plain_key(p, CALG_AES_128, "2b7e151628aed2a6abf7158809cf4f3c", 0);
    m = 16;
    check("aes-short", FAILS(CryptEncrypt(other, 0, TRUE, 0, b + 48, &m, 16), ERROR_MORE_DATA) && m == 32);
    CryptDestroyKey(other);
    m = 15;
    check("aes-odd", FAILS(CryptEncrypt(k, 0, FALSE, 0, b, &m, sizeof b), NTE_BAD_DATA));
    m = 15;
    check("aes-odd-decrypt", FAILS(CryptDecrypt(k, 0, FALSE, 0, b, &m), NTE_BAD_DATA));
    memset(b, 0, 16);
    m = 16;
    check("aes-bad-padding", FAILS(CryptDecrypt(k, 0, TRUE, 0, b, &m), NTE_BAD_DATA));
    n = 4;
    check("aes-keylen", CryptGetKeyParam(k, KP_KEYLEN, (BYTE *)&v, &n, 0) && v == 128 && n == 4);
    check("aes-blocklen", CryptGetKeyParam(k, KP_BLOCKLEN, (BYTE *)&v, &n, 0) && v == 128);
    check("aes-mode", CryptGetKeyParam(k, KP_MODE, (BYTE *)&v, &n, 0) && v == CRYPT_MODE_CBC);
    n = 3;
    check("param-short", FAILS(CryptGetKeyParam(k, KP_MODE, (BYTE *)&v, &n, 0), ERROR_MORE_DATA) && n == 4);
    n = 4;
    check("param-unknown", FAILS(CryptGetKeyParam(k, 999, (BYTE *)&v, &n, 0), NTE_BAD_TYPE));
    check("param-flags", FAILS(CryptGetKeyParam(k, KP_MODE, (BYTE *)&v, &n, 1), NTE_BAD_FLAGS));
    v = CRYPT_MODE_OFB;
    check("mode-ofb", FAILS(CryptSetKeyParam(k, KP_MODE, (BYTE *)&v, 0), ERROR_INTERNAL_ERROR));
    n = 0;
    check("export-size", CryptExportKey(k, 0, PLAINTEXTKEYBLOB, 0, NULL, &n) && n == 28);
    n = sizeof b;
    check("export", CryptExportKey(k, 0, PLAINTEXTKEYBLOB, 0, b, &n) &&
                        is_hex(b, n, "080200000e660000100000002b7e151628aed2a6abf7158809cf4f3c"));
    check("export-wrong-kind", FAILS(CryptExportKey(k, 0, PUBLICKEYBLOB, 0, b, &n), NTE_BAD_KEY));
    check("export-simple-needs-key", FAILS(CryptExportKey(k, 0, SIMPLEBLOB, 0, b, &n), NTE_NO_KEY));
    CryptDestroyKey(k);
    check("destroyed", FAILS(CryptDestroyKey(k), ERROR_INVALID_PARAMETER));

    k = plain_key(p, CALG_DES, "0123456789abcdef", 0);
    v = CRYPT_MODE_ECB;
    check("des-ecb", CryptSetKeyParam(k, KP_MODE, (BYTE *)&v, 0));
    m = unhex("4e6f77206973207468652074696d6520", b);
    check("des", CryptEncrypt(k, 0, FALSE, 0, b, &m, sizeof b) && is_hex(b, 16, "3fa40e8a984d48156a271787ab8883f9"));
    n = sizeof b;
    check("not-exportable", FAILS(CryptExportKey(k, 0, PLAINTEXTKEYBLOB, 0, b, &n), NTE_BAD_KEY_STATE));
    CryptDestroyKey(k);

    // RC4: 40 bits without salt; a copy carries the stream's place.
    k = plain_key(p, CALG_RC4, "0102030405", CRYPT_NO_SALT);
    HCRYPTKEY copy = 0;
    memset(b, 0, 32);
    m = 5;
    check("rc4-first", CryptEncrypt(k, 0, FALSE, 0, b, &m, 5));
    check("rc4-copy", CryptDuplicateKey(k, NULL, 0, &copy));
    m = 11;
    CryptEncrypt(k, 0, TRUE, 0, b + 5, &m, 11);
    m = 11;
    CryptEncrypt(copy, 0, TRUE, 0, b + 16, &m, 11);
    check("rc4", is_hex(b, 16, "b2396305f03dc027ccc3524a0a1118a8") && !memcmp(b + 5, b + 16, 11));
    memset(b, 0, 5);
    m = 5;
    check("rc4-again", CryptEncrypt(k, 0, TRUE, 0, b, &m, 5) && is_hex(b, 5, "b2396305f0"));
    CryptDestroyKey(k);
    CryptDestroyKey(copy);
    k = plain_key(p, CALG_RC4, "0102030405", 0);
    n = sizeof b;
    check("salt-40", CryptGetKeyParam(k, KP_SALT, b, &n, 0) && n == 11 && is_hex(b, 11, "0000000000000000000000"));
    BYTE salt[3] = {1, 2, 3};
    CRYPT_DATA_BLOB blob = {3, salt};
    check("salt-ex", CryptSetKeyParam(k, KP_SALT_EX, (BYTE *)&blob, 0) &&
                         (n = sizeof b, CryptGetKeyParam(k, KP_SALT, b, &n, 0)) && n == 3 && !memcmp(b, salt, 3));
    blob.cbData = 0x7FFFFFFF;
    check("salt-huge", FAILS(CryptSetKeyParam(k, KP_SALT_EX, (BYTE *)&blob, 0), NTE_BAD_DATA));
    CryptDestroyKey(k);
}

/// Lengths near 2^32, which cannot be rounded up: the call that only asks for
/// the size succeeds, the other writes nothing.
static void lengths(HCRYPTPROV p) {
    static const struct {
        ALG_ID alg;
        const char *key;
    } of[] = {{CALG_AES_128, "2b7e151628aed2a6abf7158809cf4f3c"}, {CALG_DES, "0123456789abcdef"}};
    BYTE b[32];
    for (int i = 0; i < 2; i++) {
        HCRYPTKEY k = plain_key(p, of[i].alg, of[i].key, 0);
        for (DWORD n = 0xFFFFFFFF; n > 0xFFFFFFFD; n--) {
            DWORD m = n;
            check("length-size", CryptEncrypt(k, 0, TRUE, 0, NULL, &m, 0));
            if (n == 0xFFFFFFFF)
                observe("length-size-value", m);
            m = n;
            memset(b, 0x55, sizeof b);
            check("length", FAILS(CryptEncrypt(k, 0, TRUE, 0, b, &m, 16), ERROR_INTERNAL_ERROR));
            check("length-untouched", b[0] == 0x55 && !memcmp(b, b + 1, sizeof b - 1));
        }
        CryptDestroyKey(k);
    }
}

/// More keys and hashes than there is room for, left behind by contexts that
/// are released: they make room for new ones.
static void left_behind(HCRYPTPROV p) {
    HCRYPTHASH mine = 0, h;
    HCRYPTKEY own = plain_key(p, CALG_RC4, "0102030405", CRYPT_NO_SALT), k;
    int ok = CryptCreateHash(p, CALG_SHA1, 0, 0, &mine) && CryptHashData(mine, (BYTE *)"abc", 3, 0);
    for (int round = 0; ok && round < 12; round++) {
        HCRYPTPROV q = 0;
        ok = CryptAcquireContextA(&q, NULL, MS_ENH_RSA_AES_PROV_A, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
        for (int i = 0; ok && i < 200; i++)
            ok = CryptCreateHash(q, CALG_MD5, 0, 0, &h) && CryptHashData(h, (BYTE *)"abc", 3, 0) && CryptGenKey(q, CALG_RC4, 0, &k);
        if (!ok)
            printf("  round %d: error 0x%lx\n", round, GetLastError());
        CryptReleaseContext(q, 0);
    }
    check("left-behind", ok);
    // Those of a context that lives are still what they were.
    BYTE b[20];
    DWORD n = sizeof b;
    check("left-behind.hash", CryptGetHashParam(mine, HP_HASHVAL, b, &n, 0) && is_hex(b, n, "a9993e364706816aba3e25717850c26c9cd0d89d"));
    memset(b, 0, 5);
    n = 5;
    check("left-behind.key", CryptEncrypt(own, 0, TRUE, 0, b, &n, 5) && is_hex(b, 5, "b2396305f0"));
    CryptDestroyHash(mine);
    CryptDestroyKey(own);
}

/// A new context has its own set of pairs, whatever others are released at
/// the same time.
static volatile LONG lost;
static DWORD WINAPI contexts_thread(void *end) {
    while (GetTickCount() - (DWORD)(ULONG_PTR)end >= 0x80000000) {
        HCRYPTPROV p = 0;
        HCRYPTKEY k;
        if (!CryptAcquireContextA(&p, NULL, MS_ENH_RSA_AES_PROV_A, PROV_RSA_AES, CRYPT_VERIFYCONTEXT)) {
            InterlockedIncrement(&lost);
            continue;
        }
        if (CryptGetUserKey(p, AT_KEYEXCHANGE, &k) || GetLastError() != (DWORD)NTE_NO_KEY)
            InterlockedIncrement(&lost);
        if (!CryptReleaseContext(p, 0))
            InterlockedIncrement(&lost);
    }
    return 0;
}

static void at_once(void) {
    HANDLE t[16];
    DWORD end = GetTickCount() + 3000;
    for (int i = 0; i < 16; i++)
        t[i] = CreateThread(NULL, 0, contexts_thread, (void *)(ULONG_PTR)end, 0, NULL);
    WaitForMultipleObjects(16, t, TRUE, 60000);
    for (int i = 0; i < 16; i++)
        CloseHandle(t[i]);
    if (lost)
        printf("  %ld calls failed\n", lost);
    check("contexts-at-once", lost == 0);
}

/// The algorithms, sizes and salts that the native run shows: `count`
/// algorithms, `base` for the provider with 40-bit keys, `salting` for those
/// that make salts.
static void native(const char *provider, DWORD type, int count, int base, int salting) {
    HCRYPTPROV p = 0;
    static PROV_ENUMALGS_EX of_ex[32];
    PROV_ENUMALGS a;
    DWORD n = sizeof of_ex[0], v;
    if (!CryptAcquireContextA(&p, NULL, provider, type, CRYPT_VERIFYCONTEXT)) {
        check("native.acquire", 0);
        return;
    }
    int seen = 0, same = 1, md5 = 0, signs = 0, mac = 0;
    // One list after the other, as in the run.
    for (DWORD f = CRYPT_FIRST; seen < 32 && CryptGetProvParam(p, PP_ENUMALGS_EX, (BYTE *)&of_ex[seen], &n, f); f = 0, n = sizeof of_ex[0]) {
        const PROV_ENUMALGS_EX *x = &of_ex[seen++];
        md5 |= x->aiAlgid == CALG_MD5 && !strcmp(x->szName, "MD5") && !strcmp(x->szLongName, "Message Digest 5 (MD5)") && x->dwProtocols & CRYPT_FLAG_SIGNING;
        signs |= x->aiAlgid == CALG_RSA_SIGN && !strcmp(x->szName, "RSA_SIGN") && x->dwMinLen == 384 && x->dwMaxLen == 16384;
        mac |= x->aiAlgid == CALG_MAC && !strcmp(x->szName, "MAC");
    }
    check("native.algorithms", seen == count && GetLastError() == ERROR_NO_MORE_ITEMS);
    int others = 0;
    n = sizeof a;
    for (DWORD f = CRYPT_FIRST; others < 32 && CryptGetProvParam(p, PP_ENUMALGS, (BYTE *)&a, &n, f); f = 0, n = sizeof a) {
        const PROV_ENUMALGS_EX *x = &of_ex[others++];
        same &= a.aiAlgid == x->aiAlgid && a.dwBitLen == x->dwDefaultLen && !strcmp(a.szName, x->szName);
    }
    check("native.algorithms-both", same && others == count);
    check("native.algorithms-names", md5 && signs && mac);

    static const struct {
        DWORD bits, made;
    } sizes[] = {{256, 0}, {376, 0}, {384, 1}, {392, 1}, {512, 1}, {520, 1}};
    for (int spec = AT_KEYEXCHANGE; spec <= AT_SIGNATURE; spec++)
        for (int i = 0; i < 6; i++) {
            HCRYPTKEY k = 0;
            BOOL made = CryptGenKey(p, spec, sizes[i].bits << 16, &k);
            if (!sizes[i].made) {
                check("native.rsa-short", !made && GetLastError() == (DWORD)NTE_BAD_FLAGS);
                continue;
            }
            n = sizeof v;
            check("native.rsa", made && CryptGetKeyParam(k, KP_KEYLEN, (BYTE *)&v, &n, 0) && v == sizes[i].bits);
            // The pair works: the shortest signs with MD5, or encrypts.
            BYTE b[128] = "a";
            if (spec == AT_KEYEXCHANGE) {
                n = 1;
                check("native.rsa-encrypts", CryptEncrypt(k, 0, TRUE, 0, b, &n, sizeof b) && n == sizes[i].bits / 8 && CryptDecrypt(k, 0, TRUE, 0, b, &n) && n == 1 && b[0] == 'a');
            } else {
                HCRYPTHASH h = 0;
                CryptCreateHash(p, CALG_MD5, 0, 0, &h);
                CryptHashData(h, b, 1, 0);
                n = sizeof b;
                check("native.rsa-signs", CryptSignHashA(h, spec, NULL, 0, b, &n) && n == sizes[i].bits / 8 && CryptVerifySignatureA(h, b, n, k, NULL, 0));
                CryptDestroyHash(h);
            }
            CryptDestroyKey(k);
        }

    // Keys derived from one hash, by flag: 40 bits without a flag have a zero
    // salt; the Base and the Strong provider make one, of the hash's bytes
    // after the key's.
    static const DWORD flags[] = {0, CRYPT_CREATE_SALT, CRYPT_NO_SALT, CRYPT_CREATE_SALT | CRYPT_NO_SALT};
    enum { ZERO, MADE, NONE, LONG_NONE, LONG_MADE };
    static const char *const salts[] = {"0000000000000000000000", "e2c35c554000da1ed609a0", "", "", "0000000000000000000000"};
    static const struct {
        ALG_ID alg;
        const char *text[5];
    } of[] = {{CALG_RC2, {"07c32c5107d209e6", "cb4171790fcc89a5", "e0214c648a73b15e", "664352ebed4f67d1", "21a1e1d0cf198141"}},
              {CALG_RC4, {"c7dd65e951b9b771", "66ad5c2b2440df36", "d3b42b7c53cb8d73", "66ad5c2b2440df36", "096cb3d3735dafed"}}};
    for (int i = 0; i < 2; i++)
        for (int f = 0; f < 4; f++)
            for (int length = 0; length < 2; length++) {
                HCRYPTHASH h = 0;
                HCRYPTKEY k = 0;
                int is_long = !length && !base, makes = salting && f & 1;
                int what = is_long ? makes ? LONG_MADE : LONG_NONE : makes ? MADE : f ? NONE : ZERO;
                const char *salt = salts[what];
                BYTE b[64] = "12345678";
                CryptCreateHash(p, CALG_MD5, 0, 0, &h);
                CryptHashData(h, (const BYTE *)"what the key is made of", 23, 0);
                check("native.derive", CryptDeriveKey(p, of[i].alg, h, flags[f] | (length ? 40 << 16 : 0), &k));
                n = 8;
                check("native.derive-encrypts", CryptEncrypt(k, 0, FALSE, 0, b, &n, sizeof b) && is_hex(b, 8, of[i].text[what]));
                n = sizeof b;
                check("native.derive-salt", CryptGetKeyParam(k, KP_SALT, b, &n, 0) && n == strlen(salt) / 2 && is_hex(b, n, salt));
                DWORD bits = is_long ? 128 : 40;
                n = sizeof v;
                check("native.derive-bits", CryptGetKeyParam(k, KP_KEYLEN, (BYTE *)&v, &n, 0) && v == bits);
                n = sizeof v;
                BOOL ok = CryptGetKeyParam(k, KP_EFFECTIVE_KEYLEN, (BYTE *)&v, &n, 0);
                check("native.derive-effective", of[i].alg == CALG_RC2 ? ok && v == bits : !ok && GetLastError() == (DWORD)NTE_BAD_KEY);
                CryptDestroyKey(k);
                // The salt of a generated key has the same length.
                CryptGenKey(p, of[i].alg, flags[f] | (length ? 40 << 16 : 0), &k);
                n = sizeof b;
                check("native.generate-salt", CryptGetKeyParam(k, KP_SALT, b, &n, 0) && n == strlen(salt) / 2);
                CryptDestroyKey(k);
                CryptDestroyHash(h);
            }
    CryptReleaseContext(p, 0);
}

static void hashes(HCRYPTPROV p) {
    BYTE b[128];
    DWORD n = sizeof b;
    HCRYPTHASH h = 0, copy = 0;
    check("sha384", CryptCreateHash(p, CALG_SHA_384, 0, 0, &h) && CryptHashData(h, (BYTE *)"ab", 2, 0));
    check("hash-copy", CryptDuplicateHash(h, NULL, 0, &copy) && CryptHashData(copy, (BYTE *)"c", 1, 0));
    check("hash-copy-value",
          CryptGetHashParam(copy, HP_HASHVAL, b, &n, 0) &&
              is_hex(b, n, "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134"
                           "c825a7"));
    check("hash-copy-apart", CryptHashData(h, (BYTE *)"c", 1, 0));
    CryptDestroyHash(h);
    CryptDestroyHash(copy);

    // RFC 2202, HMAC-SHA-1 case 2 and HMAC-MD5 case 1.
    static const struct {
        ALG_ID alg;
        const char *key, *data, *want;
    } mac[] = {{CALG_SHA1, "4a656665", "what do ya want for nothing?", "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"},
               {CALG_MD5, "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b", "Hi There", "9294727a3638bb1c13f48ef8158bfc9d"}};
    for (int i = 0; i < 2; i++) {
        HCRYPTKEY k = plain_key(p, CALG_RC2, mac[i].key, CRYPT_IPSEC_HMAC_KEY);
        HMAC_INFO info = {0};
        info.HashAlgid = mac[i].alg;
        check("hmac-create", CryptCreateHash(p, CALG_HMAC, k, 0, &h));
        check("hmac-info", CryptSetHashParam(h, HP_HMAC_INFO, (BYTE *)&info, 0));
        CryptHashData(h, (const BYTE *)mac[i].data, (DWORD)strlen(mac[i].data), 0);
        n = sizeof b;
        check("hmac", CryptGetHashParam(h, HP_HASHVAL, b, &n, 0) && is_hex(b, n, mac[i].want));
        CryptDestroyHash(h);
        // Its hash is not chosen yet.
        CryptCreateHash(p, CALG_HMAC, k, 0, &h);
        check("hmac-early", FAILS(CryptHashData(h, b, 1, 0), NTE_BAD_ALGID));
        CryptDestroyHash(h);
        CryptDestroyKey(k);
    }
    check("hmac-no-key", FAILS(CryptCreateHash(p, CALG_HMAC, 0, 0, &h), NTE_BAD_KEY));

    // A derived key: SHA-256's bytes, and Learn's expansion from SHA-1.
    HCRYPTKEY k = 0;
    CryptCreateHash(p, CALG_SHA_256, 0, 0, &h);
    CryptHashData(h, (BYTE *)"abc", 3, 0);
    check("derive", CryptDeriveKey(p, CALG_AES_256, h, CRYPT_EXPORTABLE, &k));
    n = sizeof b;
    check("derive-value", CryptExportKey(k, 0, PLAINTEXTKEYBLOB, 0, b, &n) &&
                              is_hex(b + 12, 32, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    check("derive-ends-hash", FAILS(CryptHashData(h, b, 1, 0), NTE_BAD_HASH_STATE));
    CryptDestroyKey(k);
    CryptDestroyHash(h);
    CryptCreateHash(p, CALG_SHA1, 0, 0, &h);
    CryptHashData(h, (BYTE *)"abc", 3, 0);
    check("derive-3des", CryptDeriveKey(p, CALG_3DES, h, CRYPT_EXPORTABLE, &k));
    BYTE key[24], pad[64], digest[20], want[40];
    n = sizeof b;
    CryptExportKey(k, 0, PLAINTEXTKEYBLOB, 0, b, &n);
    memcpy(key, b + 12, 24);
    n = 20;
    CryptGetHashParam(h, HP_HASHVAL, digest, &n, 0);
    for (int i = 0; i < 2; i++) {
        HCRYPTHASH x;
        for (int j = 0; j < 64; j++)
            pad[j] = (i ? 0x5C : 0x36) ^ (j < 20 ? digest[j] : 0);
        CryptCreateHash(p, CALG_SHA1, 0, 0, &x);
        CryptHashData(x, pad, 64, 0);
        n = 20;
        CryptGetHashParam(x, HP_HASHVAL, want + 20 * i, &n, 0);
        CryptDestroyHash(x);
    }
    // All but the parity bits, which a DES key has (FIPS 46-3): in run
    // 52106714478 the key was not these bytes as they are.
    int value = 1, odd = 1;
    for (int i = 0; i < 24; i++) {
        value &= (key[i] & 0xFE) == (want[i] & 0xFE);
        odd &= __builtin_popcount(key[i]) & 1;
    }
    check("derive-3des-value", value);
    observe("derive-3des-odd-parity", odd);
    check("derive-bad-length", FAILS(CryptDeriveKey(p, CALG_RC4, h, 200 << 16, &k), NTE_BAD_FLAGS));
    check("derive-bad-alg", FAILS(CryptDeriveKey(p, CALG_SHA1, h, 0, &k), NTE_BAD_ALGID));
    CryptDestroyKey(k);
    CryptDestroyHash(h);

    // A session key hashed as it is kept, and most significant byte first.
    k = plain_key(p, CALG_RC4, "6162636465", 0);
    CryptCreateHash(p, CALG_MD5, 0, 0, &h);
    CryptCreateHash(p, CALG_MD5, 0, 0, &copy);
    check("hash-key", CryptHashSessionKey(h, k, CRYPT_LITTLE_ENDIAN) && CryptHashData(copy, (BYTE *)"abcde", 5, 0));
    BYTE d2[16];
    n = 16;
    CryptGetHashParam(h, HP_HASHVAL, b, &n, 0);
    CryptGetHashParam(copy, HP_HASHVAL, d2, &n, 0);
    check("hash-key-value", !memcmp(b, d2, 16));
    CryptDestroyHash(h);
    CryptDestroyHash(copy);
    CryptDestroyKey(k);
}

static void signatures(HCRYPTPROV p) {
    static BYTE blob[1300], sig[256], b[1300];
    DWORD n = unhex(RFC7515_KEY, blob), m;
    HCRYPTKEY k = 0, pub = 0;
    HCRYPTHASH h = 0;
    check("no-pair", FAILS(CryptGetUserKey(p, AT_KEYEXCHANGE, &k), NTE_NO_KEY));
    check("import-private", CryptImportKey(p, blob, n, 0, CRYPT_EXPORTABLE, &k));
    m = sizeof b;
    check("export-private", CryptExportKey(k, 0, PRIVATEKEYBLOB, 0, b, &m) && m == n && !memcmp(b, blob, n));
    m = sizeof b;
    check("export-public", CryptExportKey(k, 0, PUBLICKEYBLOB, 0, b, &m) && m == 276 && b[0] == PUBLICKEYBLOB &&
                               !memcmp(b + 8, "RSA1", 4) && !memcmp(b + 12, blob + 12, 264));
    check("import-public", CryptImportKey(p, b, m, 0, 0, &pub));
    check("import-short", FAILS(CryptImportKey(p, b, m - 1, 0, 0, &pub), NTE_BAD_LEN));
    b[1] = 9;
    check("import-version", FAILS(CryptImportKey(p, b, m, 0, 0, &pub), NTE_BAD_VER));
    // In a context of its own: in run 52106714478 the refused key took the
    // place of the good one, and nothing below worked with it any more. What
    // needs the private key is not confirmed for that reason.
    HCRYPTPROV apart = 0;
    HCRYPTKEY none;
    CryptAcquireContextA(&apart, NULL, MS_ENH_RSA_AES_PROV_A, PROV_RSA_AES, CRYPT_VERIFYCONTEXT);
    blob[30] ^= 1;
    check("import-damaged", FAILS(CryptImportKey(apart, blob, n, 0, 0, &none), ERROR_INVALID_PARAMETER));
    CryptReleaseContext(apart, 0);

    CryptCreateHash(p, CALG_SHA_256, 0, 0, &h);
    CryptHashData(h, (const BYTE *)RFC7515_INPUT, sizeof RFC7515_INPUT - 1, 0);
    m = 0;
    check("sign-size", CryptSignHashA(h, AT_KEYEXCHANGE, NULL, 0, NULL, &m) && m == 256);
    m = 255;
    check("sign-short", FAILS(CryptSignHashA(h, AT_KEYEXCHANGE, NULL, 0, sig, &m), ERROR_MORE_DATA) && m == 256);
    m = sizeof sig;
    check("sign", CryptSignHashW(h, AT_KEYEXCHANGE, NULL, 0, sig, &m) && is_hex(sig, m, RFC7515_SIGNATURE));
    check("sign-other-spec", FAILS(CryptSignHashW(h, AT_SIGNATURE, NULL, 0, sig, &m), NTE_BAD_KEYSET));
    check("verify", CryptVerifySignatureA(h, sig, 256, pub, NULL, 0));
    check("verify-no-oid", FAILS(CryptVerifySignatureW(h, sig, 256, pub, NULL, CRYPT_NOHASHOID), NTE_BAD_SIGNATURE));
    sig[7] ^= 1;
    check("verify-changed", FAILS(CryptVerifySignatureW(h, sig, 256, pub, NULL, 0), NTE_BAD_SIGNATURE));
    check("verify-length", FAILS(CryptVerifySignatureW(h, sig, 255, pub, NULL, 0), NTE_BAD_SIGNATURE));
    CryptDestroyHash(h);

    // RSA encryption, both paddings, and a wrapped session key.
    for (int oaep = 0; oaep < 2; oaep++) {
        DWORD flags = oaep ? CRYPT_OAEP : 0;
        memcpy(b, "a message", 9);
        m = 9;
        check("rsa-encrypt", CryptEncrypt(pub, 0, TRUE, flags, b, &m, sizeof b) && m == 256);
        check("rsa-decrypt", CryptDecrypt(k, 0, TRUE, flags, b, &m) && m == 9 && !memcmp(b, "a message", 9));
    }
    m = 246;
    check("rsa-long", FAILS(CryptEncrypt(pub, 0, TRUE, 0, b, &m, sizeof b), NTE_BAD_LEN));
    m = 256;
    check("rsa-public-decrypt", FAILS(CryptDecrypt(pub, 0, TRUE, 0, b, &m), NTE_BAD_KEY));
    HCRYPTKEY s = plain_key(p, CALG_3DES, "0123456789abcdef23456789abcdef01456789abcdef0123", CRYPT_EXPORTABLE), s2 = 0;
    m = sizeof b;
    check("wrap", CryptExportKey(s, pub, SIMPLEBLOB, 0, b, &m) && m == 12 + 256 &&
                      is_hex(b, 12, "010200000366000000a40000"));
    check("unwrap", CryptImportKey(p, b, m, k, CRYPT_EXPORTABLE, &s2));
    m = sizeof b;
    check("unwrap-value", CryptExportKey(s2, 0, PLAINTEXTKEYBLOB, 0, b, &m) &&
                              is_hex(b + 12, 24, "0123456789abcdef23456789abcdef01456789abcdef0123"));
    // The private key under a session key.
    m = sizeof b;
    check("private-wrapped", CryptExportKey(k, s, PRIVATEKEYBLOB, 0, b, &m) && m > n && b[0] == PRIVATEKEYBLOB);
    check("private-wrapped-hidden", memcmp(b + 8, "RSA2", 4) != 0);
    HCRYPTKEY k2 = 0;
    check("private-unwrapped", CryptImportKey(p, b, m, s, CRYPT_EXPORTABLE, &k2));
    CryptDestroyKey(k2);
    CryptDestroyKey(s);
    CryptDestroyKey(s2);
    CryptDestroyKey(pub);
    CryptDestroyKey(k);
}

static void containers(void) {
    static const char NAME[] = "minwine p09 test container";
    HCRYPTPROV p = 0, q = 0;
    HCRYPTKEY k = 0;
    HCRYPTHASH h = 0;
    BYTE b[600], pub[600], sig[128];
    DWORD n, m, v;
    CryptAcquireContextA(&p, NAME, NULL, PROV_RSA_AES, CRYPT_DELETEKEYSET);
    check("container-absent", FAILS(CryptAcquireContextA(&p, NAME, NULL, PROV_RSA_AES, 0), NTE_BAD_KEYSET));
    check("container-new", CryptAcquireContextA(&p, NAME, NULL, PROV_RSA_AES, CRYPT_NEWKEYSET));
    check("container-exists", FAILS(CryptAcquireContextA(&q, NAME, NULL, PROV_RSA_AES, CRYPT_NEWKEYSET), NTE_EXISTS));
    n = sizeof b;
    check("container-name", CryptGetProvParam(p, PP_CONTAINER, b, &n, 0) && !strcmp((char *)b, NAME));
    check("container-empty", FAILS(CryptGetUserKey(p, AT_SIGNATURE, &k), NTE_NO_KEY));
    check("generate", CryptGenKey(p, AT_SIGNATURE, 1024 << 16, &k));
    n = 4;
    check("generate-bits", CryptGetKeyParam(k, KP_KEYLEN, (BYTE *)&v, &n, 0) && v == 1024);
    n = 4;
    check("generate-alg", CryptGetKeyParam(k, KP_ALGID, (BYTE *)&v, &n, 0) && v == CALG_RSA_SIGN);
    n = sizeof pub;
    check("generate-public", CryptExportKey(k, 0, PUBLICKEYBLOB, 0, pub, &n));
    m = sizeof b;
    check("generate-private", FAILS(CryptExportKey(k, 0, PRIVATEKEYBLOB, 0, b, &m), NTE_BAD_KEY_STATE));
    CryptDestroyKey(k);
    CryptReleaseContext(p, 0);
    // The key is still there for another context.
    check("reopen", CryptAcquireContextA(&p, NAME, NULL, PROV_RSA_AES, CRYPT_SILENT));
    m = sizeof b;
    check("same-key", CryptGetUserKey(p, AT_SIGNATURE, &k) && CryptExportKey(k, 0, PUBLICKEYBLOB, 0, b, &m) && m == n &&
                          !memcmp(b, pub, n));
    CryptCreateHash(p, CALG_SHA1, 0, 0, &h);
    CryptHashData(h, (BYTE *)"abc", 3, 0);
    m = sizeof sig;
    check("container-sign", CryptSignHashA(h, AT_SIGNATURE, NULL, 0, sig, &m) && m == 128 &&
                                CryptVerifySignatureA(h, sig, m, k, NULL, 0));
    CryptDestroyHash(h);
    int seen = 0;
    n = sizeof b;
    for (DWORD f = CRYPT_FIRST; CryptGetProvParam(p, PP_ENUMCONTAINERS, b, &n, f); f = 0, n = sizeof b)
        seen |= !strcmp((char *)b, NAME);
    check("container-listed", seen && GetLastError() == ERROR_NO_MORE_ITEMS);
    check("add-ref", CryptContextAddRef(p, NULL, 0) && CryptReleaseContext(p, 0) && CryptGenRandom(p, 4, b));
    // Nobody is asked for a session key.
    check("user-protected", CryptGenKey(p, CALG_RC4, CRYPT_USER_PROTECTED, &k));
    HCRYPTKEY dead = 0;
    CryptGenKey(p, CALG_RC4, 0, &dead);
    CryptReleaseContext(p, 0);
    n = 4;
    check("key-after-release", FAILS(CryptGetKeyParam(dead, KP_KEYLEN, (BYTE *)&v, &n, 0), ERROR_INVALID_PARAMETER));
    CryptDestroyKey(dead);
    check("delete", CryptAcquireContextA(&p, NAME, NULL, PROV_RSA_AES, CRYPT_DELETEKEYSET));
    check("deleted", FAILS(CryptAcquireContextA(&p, NAME, NULL, PROV_RSA_AES, 0), NTE_BAD_KEYSET));
}

static void providers(void) {
    char a[128];
    WCHAR w[128];
    DWORD n = sizeof a, type = 0;
    check("type-0", CryptEnumProviderTypesA(0, NULL, 0, &type, a, &n) && type == PROV_RSA_FULL && n == strlen(a) + 1);
    n = sizeof w;
    check("type-0-wide", CryptEnumProviderTypesW(0, NULL, 0, &type, w, &n) && n == 2 * (wcslen(w) + 1));
    int i = 0;
    for (n = sizeof a; CryptEnumProvidersA(i, NULL, 0, &type, a, &n); n = sizeof a)
        i++;
    check("providers", i >= 4 && GetLastError() == ERROR_NO_MORE_ITEMS);
    n = sizeof a;
    check("default", CryptGetDefaultProviderA(PROV_RSA_FULL, NULL, CRYPT_MACHINE_DEFAULT, a, &n) &&
                         !strcmp(a, MS_STRONG_PROV_A));
    n = 3;
    check("default-short", FAILS(CryptGetDefaultProviderA(PROV_RSA_FULL, NULL, CRYPT_MACHINE_DEFAULT, a, &n), ERROR_MORE_DATA));
    n = sizeof a;
    check("default-flags", CryptGetDefaultProviderA(PROV_RSA_FULL, NULL, 0, a, &n) && !strcmp(a, MS_STRONG_PROV_A));
    // The user's default, set, used by a context without a provider, and
    // deleted. Run 52106714478 could not set one (the program did not print
    // the error), so all of it holds only where it can be set.
    BOOL set = CryptSetProviderExA(MS_DEF_PROV_A, PROV_RSA_FULL, NULL, CRYPT_USER_DEFAULT);
    observe("set-default-error", set ? 0 : GetLastError());
    HCRYPTPROV p = 0;
    if (set) {
        n = sizeof w;
        check("user-default", CryptGetDefaultProviderW(PROV_RSA_FULL, NULL, CRYPT_USER_DEFAULT, w, &n) &&
                                  !wcscmp(w, MS_DEF_PROV_W));
        n = sizeof a;
        check("user-default-used", CryptAcquireContextA(&p, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT) &&
                                       CryptGetProvParam(p, PP_NAME, (BYTE *)a, &n, 0) && !strcmp(a, MS_DEF_PROV_A));
        CryptReleaseContext(p, 0);
        check("set-default-a", CryptSetProviderA(MS_DEF_PROV_A, PROV_RSA_FULL));
        check("set-default-w", CryptSetProviderW(MS_DEF_PROV_W, PROV_RSA_FULL));
    }
    check("acquire-base", CryptAcquireContextA(&p, NULL, MS_DEF_PROV_A, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT));
    HCRYPTKEY k = 0;
    check("base-no-3des", FAILS(CryptGenKey(p, CALG_3DES, 0, &k), NTE_BAD_ALGID));
    DWORD v = 0;
    n = 4;
    check("base-rc4", CryptGenKey(p, CALG_RC4, 0, &k) && CryptGetKeyParam(k, KP_KEYLEN, (BYTE *)&v, &n, 0) && v == 40);
    CryptDestroyKey(k);
    PROV_ENUMALGS_EX x;
    n = sizeof x;
    check("algs-ex", CryptGetProvParam(p, PP_ENUMALGS_EX, (BYTE *)&x, &n, CRYPT_FIRST) && n == sizeof x &&
                         x.aiAlgid == CALG_RC2 && x.dwMinLen == 40 && x.dwMaxLen == 56);
    CryptReleaseContext(p, 0);
    HCRYPTPROV by_w = 0;
    SetLastError(0xDEAD);
    check("acquire-w", CryptAcquireContextW(&by_w, NULL, MS_ENHANCED_PROV_W, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT) && GetLastError() == 0);
    check("release-w", CryptReleaseContext(by_w, 0));
    if (set)
        check("delete-default", CryptSetProviderExW(NULL, PROV_RSA_FULL, NULL, CRYPT_USER_DEFAULT | CRYPT_DELETE_DEFAULT));
    HWND window = NULL;
    check("client-window", CryptSetProvParam(0, PP_CLIENT_HWND, (BYTE *)&window, 0));
}

int main(void) {
    helpers();
    HCRYPTPROV p = 0;
    check("acquire", CryptAcquireContextA(&p, NULL, MS_ENH_RSA_AES_PROV_A, PROV_RSA_AES, CRYPT_VERIFYCONTEXT));
    ciphers(p);
    lengths(p);
    left_behind(p);
    hashes(p);
    signatures(p);
    CryptReleaseContext(p, 0);
    at_once();
    providers();
    native(MS_DEF_PROV_A, PROV_RSA_FULL, 12, 1, 1);
    native(MS_ENHANCED_PROV_A, PROV_RSA_FULL, 14, 0, 0);
    native(MS_STRONG_PROV_A, PROV_RSA_FULL, 14, 0, 1);
    native(MS_ENH_RSA_AES_PROV_A, PROV_RSA_AES, 20, 0, 0);
    containers();
    return finish();
}
