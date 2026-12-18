// level: kernel32-only
// link: crypt32 advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11, God of War Ragnarök's PS PC SDK (D959 to D961): DPAPI.
//
// - CryptProtectData / CryptUnprotectData: round trips with and without a
//   description and entropy, empty data, CRYPTPROTECT_LOCAL_MACHINE; the
//   blob's Windows layout (version 1, the provider GUID, master key
//   version 1, the stored flags, the description, CALG_AES_256 256,
//   a 32-byte salt, no HMAC key, CALG_SHA_512 512, a 32-byte HMAC2 key, the
//   data padded to whole blocks, a 64-byte signature); two blobs of the
//   same data differ but name the same master key; the output and the
//   description are LocalAlloc blocks.
// - The failures: ERROR_INVALID_DATA for wrong or missing entropy and a
//   changed data or signature byte; ERROR_INVALID_PARAMETER for a NULL
//   pDataIn or pDataOut, a cut blob, garbage and a prompt struct with a
//   wrong cbSize; ERROR_NOT_SUPPORTED for a prompt (inferred, D960).
// - The user's master key store: %APPDATA%\Microsoft\Protect\<SID>\ holds
//   Preferred (24 bytes, the blob's master key GUID first) and the key file
//   named after the GUID (version 2, the GUID's text, the master key and
//   backup records, D959).
// - CryptProtectMemory / CryptUnprotectMemory: each scope's round trip, a
//   changed buffer, ERROR_INVALID_PARAMETER for a size not a multiple of
//   16 and unknown flags.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference, the failure count as the exit code. Where D959 to D961 say
// inferred, the expected values are minwine's; no native run yet. The
// blob layout and its key derivation are checked against real Windows
// blobs in `cargo test -p dpapi`.

#include "k32.h"
#include <wincrypt.h>
#include <sddl.h>

#ifndef CRYPTPROTECT_LOCAL_MACHINE
#define CRYPTPROTECT_LOCAL_MACHINE 0x4
#endif

static int failures;

static void expect(const char *name, long long got, long long want) {
    got = (unsigned)got;
    want = (unsigned)want;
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

static int equal(const BYTE *a, const BYTE *b, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static void copy(BYTE *to, const BYTE *from, DWORD n) {
    for (DWORD i = 0; i < n; i++)
        to[i] = from[i];
}

static DWORD u32(const BYTE *p) {
    return p[0] | p[1] << 8 | p[2] << 16 | (DWORD)p[3] << 24;
}

static unsigned long long u64(const BYTE *p) {
    return u32(p) | (unsigned long long)u32(p + 4) << 32;
}

static const BYTE PROVIDER[16] = {0xd0, 0x8c, 0x9d, 0xdf, 0x01, 0x15, 0xd1, 0x11,
                                  0x8c, 0x7a, 0x00, 0xc0, 0x4f, 0xc2, 0x97, 0xeb};
static const char SECRET[] = "minwine dpapi secret";
static const char ENTROPY[] = "entropy";
static const char OTHER[] = "entrop!";

/// The fields of a blob, as offsets into it.
struct Fields {
    DWORD version, mk_version, flags, desc_len, alg, bits, salt_len, hmac_len, hash, hash_bits,
        hmac2_len, data_len, sign_len;
    DWORD mk_at, data_at, sign_at, end;
    int provider;
};

static void fields(const BYTE *b, struct Fields *f) {
    DWORD at = 0;
    f->version = u32(b);
    f->provider = equal(b + 4, PROVIDER, 16);
    f->mk_version = u32(b + 20);
    f->mk_at = 24;
    f->flags = u32(b + 40);
    f->desc_len = u32(b + 44);
    at = 48 + f->desc_len;
    f->alg = u32(b + at);
    f->bits = u32(b + at + 4);
    f->salt_len = u32(b + at + 8);
    at += 12 + f->salt_len;
    f->hmac_len = u32(b + at);
    at += 4 + f->hmac_len;
    f->hash = u32(b + at);
    f->hash_bits = u32(b + at + 4);
    f->hmac2_len = u32(b + at + 8);
    at += 12 + f->hmac2_len;
    f->data_len = u32(b + at);
    f->data_at = at + 4;
    at += 4 + f->data_len;
    f->sign_len = u32(b + at);
    f->sign_at = at + 4;
    f->end = at + 4 + f->sign_len;
}

static DATA_BLOB text_blob(const char *s, DWORD n) {
    DATA_BLOB b = {n, (BYTE *)s};
    return b;
}

/// Unprotect `in` with `entropy`; the call's result and last error.
static DWORD unprotect_error(DATA_BLOB *in, DATA_BLOB *entropy) {
    DATA_BLOB o = {0, 0};
    SetLastError(0xdead);
    BOOL ok = CryptUnprotectData(in, 0, entropy, 0, 0, 0, &o);
    DWORD e = GetLastError();
    if (ok) {
        LocalFree(o.pbData);
        return 0;
    }
    return e;
}

static BYTE master_guid[16];

static void data_checks(void) {
    DATA_BLOB in = text_blob(SECRET, sizeof SECRET);
    DATA_BLOB ent = text_blob(ENTROPY, 7);
    DATA_BLOB other = text_blob(OTHER, 7);
    DATA_BLOB blob = {0, 0}, blob2 = {0, 0}, o = {0, 0};
    expect("protect", CryptProtectData(&in, L"Desc", &ent, 0, 0, 0, &blob), 1);
    if (!blob.pbData)
        return;
    struct Fields f;
    fields(blob.pbData, &f);
    expect("version", f.version, 1);
    expect("provider", f.provider, 1);
    expect("mk-version", f.mk_version, 1);
    expect("flags", f.flags, 0);
    expect("desc-len", f.desc_len, 10);
    expect("desc-text", equal(blob.pbData + 48, (const BYTE *)L"Desc", 10), 1);
    expect("alg", f.alg, CALG_AES_256);
    expect("bits", f.bits, 256);
    expect("salt-len", f.salt_len, 32);
    expect("hmac-len", f.hmac_len, 0);
    expect("hash", f.hash, CALG_SHA_512);
    expect("hash-bits", f.hash_bits, 512);
    expect("hmac2-len", f.hmac2_len, 32);
    expect("data-len", f.data_len, (sizeof SECRET / 16 + 1) * 16);
    expect("sign-len", f.sign_len, 64);
    expect("blob-len", blob.cbData, f.end);
    copy(master_guid, blob.pbData + f.mk_at, 16);

    LPWSTR desc = 0;
    expect("unprotect", CryptUnprotectData(&blob, &desc, &ent, 0, 0, 0, &o), 1);
    expect("plain-len", o.cbData, sizeof SECRET);
    expect("plain", o.pbData && equal(o.pbData, (const BYTE *)SECRET, sizeof SECRET), 1);
    expect("desc", desc && desc[0] == 'D' && desc[3] == 'c' && desc[4] == 0, 1);
    expect("free-out", LocalFree(o.pbData) == 0, 1);
    expect("free-desc", LocalFree(desc) == 0, 1);

    expect("protect-2", CryptProtectData(&in, L"Desc", &ent, 0, 0, 0, &blob2), 1);
    if (blob2.pbData) {
        expect("blobs-differ", blob2.cbData == blob.cbData && equal(blob2.pbData, blob.pbData, blob.cbData), 0);
        expect("same-master-key", equal(blob2.pbData + f.mk_at, master_guid, 16), 1);
        LocalFree(blob2.pbData);
    }

    expect("wrong-entropy", unprotect_error(&blob, &other), ERROR_INVALID_DATA);
    expect("no-entropy", unprotect_error(&blob, 0), ERROR_INVALID_DATA);
    blob.pbData[f.data_at] ^= 1;
    expect("changed-data", unprotect_error(&blob, &ent), ERROR_INVALID_DATA);
    blob.pbData[f.data_at] ^= 1;
    blob.pbData[f.sign_at + 5] ^= 1;
    expect("changed-sign", unprotect_error(&blob, &ent), ERROR_INVALID_DATA);
    blob.pbData[f.sign_at + 5] ^= 1;
    expect("restored", unprotect_error(&blob, &ent), 0);
    DATA_BLOB cut = {f.sign_at, blob.pbData};
    expect("cut", unprotect_error(&cut, &ent), ERROR_INVALID_PARAMETER);
    DATA_BLOB garbage = text_blob(SECRET, sizeof SECRET);
    expect("garbage", unprotect_error(&garbage, 0), ERROR_INVALID_PARAMETER);
    LocalFree(blob.pbData);

    // No description, no entropy, empty data.
    DATA_BLOB empty = {0, 0};
    SetLastError(0xdead);
    expect("protect-empty", CryptProtectData(&empty, 0, 0, 0, 0, 0, &blob), 1);
    if (blob.pbData) {
        fields(blob.pbData, &f);
        expect("empty-desc-len", f.desc_len, 2);
        expect("empty-data-len", f.data_len, 16);
        desc = 0;
        expect("unprotect-empty", CryptUnprotectData(&blob, &desc, 0, 0, 0, 0, &o), 1);
        expect("empty-plain-len", o.cbData, 0);
        expect("empty-desc", desc && desc[0] == 0, 1);
        LocalFree(o.pbData);
        LocalFree(desc);
        LocalFree(blob.pbData);
    }

    // Arguments.
    SetLastError(0xdead);
    expect("null-in", CryptProtectData(0, 0, 0, 0, 0, 0, &blob), 0);
    expect("null-in-err", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0xdead);
    expect("null-out", CryptProtectData(&in, 0, 0, 0, 0, 0, 0), 0);
    expect("null-out-err", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0xdead);
    expect("unprotect-null-out", CryptUnprotectData(&in, 0, 0, 0, 0, 0, 0), 0);
    expect("unprotect-null-out-err", GetLastError(), ERROR_INVALID_PARAMETER);
    CRYPTPROTECT_PROMPTSTRUCT prompt = {sizeof prompt - 1, 0, 0, 0};
    SetLastError(0xdead);
    expect("prompt-size", CryptProtectData(&in, 0, 0, 0, &prompt, 0, &blob), 0);
    expect("prompt-size-err", GetLastError(), ERROR_INVALID_PARAMETER);
    prompt.cbSize = sizeof prompt;
    expect("prompt-none", CryptProtectData(&in, 0, 0, 0, &prompt, 0, &blob), 1);
    if (blob.pbData)
        LocalFree(blob.pbData);
    prompt.dwPromptFlags = CRYPTPROTECT_PROMPT_ON_PROTECT;
    SetLastError(0xdead);
    expect("prompt-flags", CryptProtectData(&in, 0, 0, 0, &prompt, 0, &blob), 0);
    expect("prompt-flags-err", GetLastError(), ERROR_NOT_SUPPORTED);
}

static void machine_checks(void) {
    DATA_BLOB in = text_blob(SECRET, sizeof SECRET);
    DATA_BLOB blob = {0, 0}, o = {0, 0};
    expect("machine-protect", CryptProtectData(&in, 0, 0, 0, 0, CRYPTPROTECT_LOCAL_MACHINE, &blob), 1);
    if (!blob.pbData)
        return;
    struct Fields f;
    fields(blob.pbData, &f);
    expect("machine-flags", f.flags, CRYPTPROTECT_LOCAL_MACHINE);
    expect("machine-other-key", equal(blob.pbData + f.mk_at, master_guid, 16), 0);
    expect("machine-unprotect", CryptUnprotectData(&blob, 0, 0, 0, 0, 0, &o), 1);
    expect("machine-plain", o.pbData && o.cbData == sizeof SECRET && equal(o.pbData, (const BYTE *)SECRET, sizeof SECRET), 1);
    LocalFree(o.pbData);
    LocalFree(blob.pbData);
}

/// Read up to `cap` bytes of `path`; the length, or -1.
static long long read_all(const WCHAR *path, BYTE *buf, DWORD cap) {
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE)
        return -1;
    DWORD n = 0;
    BOOL ok = ReadFile(h, buf, cap, &n, 0);
    CloseHandle(h);
    return ok ? n : -1;
}

static void append(WCHAR *to, DWORD *at, const WCHAR *s) {
    while (*s && *at < 511)
        to[(*at)++] = *s++;
    to[*at] = 0;
}

/// The GUID's text, lowercase, without braces.
static void guid_text(const BYTE *g, WCHAR *out36) {
    // Data1, Data2 and Data3 little-endian, Data4 in order.
    static const int order[16] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
    int n = 0;
    for (int i = 0; i < 16; i++) {
        if (i == 4 || i == 6 || i == 8 || i == 10)
            out36[n++] = '-';
        out36[n++] = "0123456789abcdef"[g[order[i]] >> 4];
        out36[n++] = "0123456789abcdef"[g[order[i]] & 15];
    }
    out36[n] = 0;
}

static void store_checks(void) {
    // Static: the frame stays under a page (no __chkstk).
    static WCHAR dir[512], raw[400], key[200], path[512];
    static BYTE buf[600];
    HANDLE token = 0;
    BYTE info[128];
    DWORD ret = 0;
    LPWSTR sid = 0;
    expect("token", OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token), 1);
    expect("token-user", GetTokenInformation(token, TokenUser, info, sizeof info, &ret), 1);
    CloseHandle(token);
    expect("sid-text", ConvertSidToStringSidW(((TOKEN_USER *)info)->User.Sid, &sid), 1);
    if (!sid)
        return;
    // The roaming AppData folder of the user's profile (D959): the User
    // Shell Folders value, its %USERPROFILE% the profile ProfileList names
    // (the fixture environment's USERPROFILE is another folder).
    DWORD cb = sizeof raw;
    expect("appdata", RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders",
                                   L"AppData", RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, 0, raw, &cb),
           0);
    DWORD k = 0;
    key[0] = 0;
    append(key, &k, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList\\");
    append(key, &k, sid);
    cb = 400 * sizeof(WCHAR);
    expect("profile",
           RegGetValueW(HKEY_LOCAL_MACHINE, key, L"ProfileImagePath", RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, 0, dir, &cb), 0);
    DWORD n = 0;
    while (n < 399 && dir[n])
        n++;
    const WCHAR *var = L"%USERPROFILE%";
    int at = 0;
    while (var[at] && (raw[at] | 0x20) == (var[at] | 0x20))
        at++;
    expect("appdata-in-profile", var[at] == 0, 1);
    append(dir, &n, raw + at);
    append(dir, &n, L"\\Microsoft\\Protect\\");
    append(dir, &n, sid);
    append(dir, &n, L"\\");
    LocalFree(sid);

    DWORD m = 0;
    path[0] = 0;
    append(path, &m, dir);
    append(path, &m, L"Preferred");
    expect("preferred-len", read_all(path, buf, sizeof buf), 24);
    expect("preferred-guid", equal(buf, master_guid, 16), 1);

    // The key file: named after the GUID's text, lowercase, no braces.
    WCHAR name[40];
    guid_text(master_guid, name);
    m = 0;
    path[0] = 0;
    append(path, &m, dir);
    append(path, &m, name);
    expect("key-len", read_all(path, buf, sizeof buf), 128 + 176 + 176);
    expect("key-version", u32(buf), 2);
    expect("key-guid-text", equal(buf + 12, (const BYTE *)name, 72), 1);
    expect("key-flags", u32(buf + 92), 5);
    expect("key-master-len", u64(buf + 96), 176);
    expect("key-backup-len", u64(buf + 104), 176);
    expect("key-credhist-len", u64(buf + 112), 0);
    expect("key-domain-len", u64(buf + 120), 0);
    expect("record-version", u32(buf + 128), 2);
    expect("record-hash", u32(buf + 152), CALG_SHA_512);
    expect("record-cipher", u32(buf + 156), CALG_AES_256);
}

static void memory_checks(void) {
    static const DWORD scopes[3] = {CRYPTPROTECTMEMORY_SAME_PROCESS, CRYPTPROTECTMEMORY_CROSS_PROCESS,
                                    CRYPTPROTECTMEMORY_SAME_LOGON};
    BYTE buf[48], plain[48];
    for (int i = 0; i < 48; i++)
        plain[i] = (BYTE)(i * 7 + 1);
    for (int s = 0; s < 3; s++) {
        copy(buf, plain, 48);
        expect("memory-protect", CryptProtectMemory(buf, 48, scopes[s]), 1);
        expect("memory-changed", equal(buf, plain, 48), 0);
        expect("memory-unprotect", CryptUnprotectMemory(buf, 48, scopes[s]), 1);
        expect("memory-plain", equal(buf, plain, 48), 1);
    }
    SetLastError(0xdead);
    expect("memory-size", CryptProtectMemory(buf, 15, 0), 0);
    expect("memory-size-err", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0xdead);
    expect("memory-flags", CryptProtectMemory(buf, 16, 3), 0);
    expect("memory-flags-err", GetLastError(), ERROR_INVALID_PARAMETER);
    SetLastError(0xdead);
    expect("unprotect-memory-size", CryptUnprotectMemory(buf, 17, 0), 0);
    expect("unprotect-memory-size-err", GetLastError(), ERROR_INVALID_PARAMETER);
    expect("memory-unchanged", equal(buf, plain, 16), 1);
}

void entry(void) {
    data_checks();
    machine_checks();
    store_checks();
    memory_checks();
    out(failures ? "m11 dpapi: failures\n" : "m11 dpapi: ok\n");
    ExitProcess(failures);
}
