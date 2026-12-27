// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, Clair Obscur (D904): the CryptoAPI functions its OpenSSL-style
// import table names beyond D747's hashing, on verification contexts in
// which no key was made (D1309 makes keys: m11_b_p09_crypt):
//
// - CryptEnumProvidersW: the four providers minwine opens, in the order
//   of their registry keys' names, with their types; the size in bytes
//   with the NUL; ERROR_MORE_DATA; ERROR_NO_MORE_ITEMS past the last;
//   a reserved pointer ERROR_INVALID_PARAMETER, a flag NTE_BAD_FLAGS.
// - CryptGetProvParam: PP_NAME (the name given, or the type's default
//   provider for a NULL name), PP_PROVTYPE, PP_IMPTYPE (software),
//   PP_VERSION (2.0), PP_ENUMALGS (the context's algorithms, CRYPT_FIRST,
//   a size query does not move on, ERROR_NO_MORE_ITEMS); an unknown
//   parameter NTE_BAD_TYPE; a flag on PP_NAME NTE_BAD_FLAGS; a bad
//   context NTE_BAD_UID.
// - CryptGetUserKey: NTE_NO_KEY; a bad context NTE_BAD_UID.
// - CryptDestroyKey, CryptExportKey, CryptDecrypt of a handle that is no
//   key: ERROR_INVALID_PARAMETER (D1417: native run 52106714478 shows it for
//   a destroyed key's CryptDestroyKey; the others are inferred from it).
// - CryptSignHashW: NTE_BAD_KEYSET for both key specs (the same run, for a
//   pair the context lacks) and the size query (inferred); a bad spec NTE_BAD_ALGID, a bad flag NTE_BAD_FLAGS, a bad hash
//   NTE_BAD_HASH.
// - CryptSetHashParam: HP_HASHVAL sets the value CryptGetHashParam
//   returns and finishes the hash (NTE_BAD_HASH_STATE after); a flag
//   NTE_BAD_FLAGS, HP_HMAC_INFO and HP_ALGID NTE_BAD_TYPE.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference, the failure count as the exit code. Learn's rules, and
// minwine's where D904 says inferred (the provider list, PP_VERSION, the
// order of checks). No goldens.

#include "k32.h"
#include <wincrypt.h>

static int failures;

// Compared as 32-bit values: the NTE_ codes are HRESULTs, GetLastError a
// DWORD.
static void expect(const char *name, long long got, long long want) {
    if ((DWORD)got != (DWORD)want) {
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

// The last error of a call that must fail.
static long long err_of(BOOL ok) {
    return ok ? 0 : (long long)GetLastError();
}

static int wsame(const WCHAR *a, const char *b) {
    while (*b)
        if (*a++ != (WCHAR)*b++)
            return 0;
    return *a == 0;
}

static int asame(const char *a, const char *b) {
    while (*b)
        if (*a++ != *b++)
            return 0;
    return *a == 0;
}

static DWORD alen(const char *s) {
    DWORD n = 0;
    while (s[n])
        n++;
    return n;
}

static const struct {
    const char *name;
    DWORD type;
} providers[] = {
    {"Microsoft Base Cryptographic Provider v1.0", PROV_RSA_FULL},
    {"Microsoft Enhanced Cryptographic Provider v1.0", PROV_RSA_FULL},
    {"Microsoft Enhanced RSA and AES Cryptographic Provider", PROV_RSA_AES},
    {"Microsoft Strong Cryptographic Provider", PROV_RSA_FULL},
};

static void enum_providers(void) {
    WCHAR name[128];
    DWORD type, cb, i;
    for (i = 0; i < 4; i++) {
        cb = 0;
        type = 0;
        expect("enum size ok", CryptEnumProvidersW(i, NULL, 0, &type, NULL, &cb), 1);
        expect("enum size", cb, 2 * (alen(providers[i].name) + 1));
        cb = sizeof name;
        expect("enum ok", CryptEnumProvidersW(i, NULL, 0, &type, name, &cb), 1);
        expect("enum name", wsame(name, providers[i].name), 1);
        expect("enum type", type, providers[i].type);
    }
    cb = 4;
    expect("enum short", err_of(CryptEnumProvidersW(0, NULL, 0, &type, name, &cb)), ERROR_MORE_DATA);
    expect("enum short size", cb, 2 * (alen(providers[0].name) + 1));
    cb = sizeof name;
    expect("enum end", err_of(CryptEnumProvidersW(4, NULL, 0, &type, name, &cb)), ERROR_NO_MORE_ITEMS);
    DWORD reserved = 0;
    expect("enum reserved", err_of(CryptEnumProvidersW(0, &reserved, 0, &type, name, &cb)), ERROR_INVALID_PARAMETER);
    expect("enum flags", err_of(CryptEnumProvidersW(0, NULL, 1, &type, name, &cb)), NTE_BAD_FLAGS);
}

static DWORD dword_param(HCRYPTPROV p, DWORD param) {
    DWORD v = 0xDEAD, cb = sizeof v;
    if (!CryptGetProvParam(p, param, (BYTE *)&v, &cb, 0))
        return 0xFFFFFFFF;
    expect("dword size", cb, 4);
    return v;
}

static void prov_params(void) {
    HCRYPTPROV full, base, aes;
    char name[80];
    DWORD cb;
    expect("acquire full", CryptAcquireContextW(&full, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT), 1);
    expect("acquire base",
           CryptAcquireContextW(&base, NULL, L"microsoft base cryptographic provider v1.0", PROV_RSA_FULL,
                                CRYPT_VERIFYCONTEXT),
           1);
    expect("acquire aes", CryptAcquireContextW(&aes, NULL, NULL, PROV_RSA_AES, CRYPT_VERIFYCONTEXT), 1);
    cb = 0;
    expect("name size ok", CryptGetProvParam(full, PP_NAME, NULL, &cb, 0), 1);
    expect("name size", cb, alen("Microsoft Strong Cryptographic Provider") + 1);
    cb = 3;
    expect("name short", err_of(CryptGetProvParam(full, PP_NAME, (BYTE *)name, &cb, 0)), ERROR_MORE_DATA);
    cb = sizeof name;
    expect("name full", CryptGetProvParam(full, PP_NAME, (BYTE *)name, &cb, 0), 1);
    expect("name full is strong", asame(name, "Microsoft Strong Cryptographic Provider"), 1);
    cb = sizeof name;
    CryptGetProvParam(base, PP_NAME, (BYTE *)name, &cb, 0);
    expect("name base", asame(name, "Microsoft Base Cryptographic Provider v1.0"), 1);
    cb = sizeof name;
    CryptGetProvParam(aes, PP_NAME, (BYTE *)name, &cb, 0);
    expect("name aes", asame(name, "Microsoft Enhanced RSA and AES Cryptographic Provider"), 1);
    expect("provtype full", dword_param(full, PP_PROVTYPE), PROV_RSA_FULL);
    expect("provtype aes", dword_param(aes, PP_PROVTYPE), PROV_RSA_AES);
    expect("imptype", dword_param(base, PP_IMPTYPE), CRYPT_IMPL_SOFTWARE);
    expect("version", dword_param(base, PP_VERSION), 0x200);
    cb = sizeof name;
    expect("unknown param", err_of(CryptGetProvParam(base, 0x7777, (BYTE *)name, &cb, 0)), NTE_BAD_TYPE);
    expect("name flag", err_of(CryptGetProvParam(base, PP_NAME, (BYTE *)name, &cb, CRYPT_FIRST)), NTE_BAD_FLAGS);
    expect("bad context", err_of(CryptGetProvParam(0x1234, PP_NAME, (BYTE *)name, &cb, 0)), NTE_BAD_UID);
    expect("null length", err_of(CryptGetProvParam(base, PP_NAME, (BYTE *)name, NULL, 0)), ERROR_INVALID_PARAMETER);

    // The algorithms of a PROV_RSA_AES context (D1309: Windows'
    // order, run 51923981536), a PROV_RSA_FULL one without AES and SHA-2.
    PROV_ENUMALGS alg;
    cb = 0;
    expect("algs size ok", CryptGetProvParam(aes, PP_ENUMALGS, NULL, &cb, CRYPT_FIRST), 1);
    expect("algs size", cb, sizeof alg);
    HCRYPTPROV two[] = {aes, full};
    for (int p = 0; p < 2; p++) {
        int rc2 = 0, sha1 = 0, newer = 0;
        DWORD first = 0;
        cb = sizeof alg;
        for (DWORD f = CRYPT_FIRST; CryptGetProvParam(two[p], PP_ENUMALGS, (BYTE *)&alg, &cb, f); f = 0) {
            if (f)
                first = alg.aiAlgid;
            rc2 += alg.aiAlgid == CALG_RC2 && alg.dwBitLen == 128 && asame(alg.szName, "RC2");
            sha1 += alg.aiAlgid == CALG_SHA1 && alg.dwBitLen == 160 && asame(alg.szName, "SHA-1");
            newer += alg.aiAlgid == CALG_AES_256 || alg.aiAlgid == CALG_SHA_256;
            expect("algs name len", alg.dwNameLen, alen(alg.szName) + 1);
            cb = sizeof alg;
        }
        expect("algs end", GetLastError(), ERROR_NO_MORE_ITEMS);
        expect("algs rc2", rc2, 1);
        expect("algs sha1", sha1, 1);
        expect("algs aes and sha256", newer, p == 0 ? 2 : 0);
        cb = sizeof alg;
        expect("algs again", CryptGetProvParam(two[p], PP_ENUMALGS, (BYTE *)&alg, &cb, CRYPT_FIRST), 1);
        expect("algs again id", alg.aiAlgid, first);
    }

    // No keys.
    HCRYPTKEY key = 0;
    expect("user key", err_of(CryptGetUserKey(full, AT_SIGNATURE, &key)), NTE_NO_KEY);
    expect("user key exchange", err_of(CryptGetUserKey(aes, AT_KEYEXCHANGE, &key)), NTE_NO_KEY);
    expect("user key bad ctx", err_of(CryptGetUserKey(0x1234, AT_SIGNATURE, &key)), NTE_BAD_UID);
    expect("destroy key", err_of(CryptDestroyKey(0x1234)), ERROR_INVALID_PARAMETER);
    BYTE buf[64];
    cb = sizeof buf;
    expect("export key", err_of(CryptExportKey(0x1234, 0, PUBLICKEYBLOB, 0, buf, &cb)), ERROR_INVALID_PARAMETER);
    cb = 16;
    expect("decrypt", err_of(CryptDecrypt(0x1234, 0, TRUE, 0, buf, &cb)), ERROR_INVALID_PARAMETER);

    // Signing needs the context's key pair.
    HCRYPTHASH h;
    expect("hash", CryptCreateHash(aes, CALG_SHA_256, 0, 0, &h), 1);
    expect("hash data", CryptHashData(h, (const BYTE *)"abc", 3, 0), 1);
    cb = sizeof buf;
    expect("sign", err_of(CryptSignHashW(h, AT_SIGNATURE, NULL, 0, buf, &cb)), NTE_BAD_KEYSET);
    expect("sign exchange", err_of(CryptSignHashW(h, AT_KEYEXCHANGE, NULL, 0, buf, &cb)), NTE_BAD_KEYSET);
    cb = 0;
    expect("sign size", err_of(CryptSignHashW(h, AT_SIGNATURE, NULL, 0, NULL, &cb)), NTE_BAD_KEYSET);
    expect("sign spec", err_of(CryptSignHashW(h, 7, NULL, 0, buf, &cb)), NTE_BAD_ALGID);
    expect("sign flags", err_of(CryptSignHashW(h, AT_SIGNATURE, NULL, 0x100, buf, &cb)), NTE_BAD_FLAGS);
    expect("sign bad hash", err_of(CryptSignHashW(0x1234, AT_SIGNATURE, NULL, 0, buf, &cb)), NTE_BAD_HASH);

    // A hash value set.
    BYTE value[32], got[32];
    for (int i = 0; i < 32; i++)
        value[i] = (BYTE)(i * 7 + 1);
    expect("set flags", err_of(CryptSetHashParam(h, HP_HASHVAL, value, 1)), NTE_BAD_FLAGS);
    expect("set hmac", err_of(CryptSetHashParam(h, HP_HMAC_INFO, value, 0)), NTE_BAD_TYPE);
    expect("set algid", err_of(CryptSetHashParam(h, HP_ALGID, value, 0)), NTE_BAD_TYPE);
    expect("set bad hash", err_of(CryptSetHashParam(0x1234, HP_HASHVAL, value, 0)), NTE_BAD_HASH);
    expect("set value", CryptSetHashParam(h, HP_HASHVAL, value, 0), 1);
    cb = sizeof got;
    expect("get value", CryptGetHashParam(h, HP_HASHVAL, got, &cb, 0), 1);
    expect("get value size", cb, 32);
    int same = 1;
    for (int i = 0; i < 32; i++)
        same &= got[i] == value[i];
    expect("get value same", same, 1);
    expect("data after set", err_of(CryptHashData(h, (const BYTE *)"d", 1, 0)), NTE_BAD_HASH_STATE);
    expect("destroy hash", CryptDestroyHash(h), 1);

    expect("release full", CryptReleaseContext(full, 0), 1);
    expect("release base", CryptReleaseContext(base, 0), 1);
    expect("release aes", CryptReleaseContext(aes, 0), 1);
}

void entry(void) {
    enum_providers();
    prov_params();
    out(failures ? "m11_capi_keys: failed\n" : "m11_capi_keys: ok\n");
    ExitProcess(failures);
}
