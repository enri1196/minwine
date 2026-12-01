// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M9 Task 39 slice 3 (D642 item 1, D644 item 9, slice 3e): a third-party CNG
// provider for the router probe, m9_bcrypt_router_probe (D641, D642, D644).
// It exports the seven Get*Interface functions with bcrypt_provider.h's
// prototypes and tables (the Cryptographic Provider Development Kit's
// header as microsoft/win32metadata republishes it, D633),
// MinwineTestProvId, and nothing else. kernel32 is its only import. No Windows algorithm is
// registered or replaced: each interface answers one toy algorithm of its
// own, and its Get*Interface answers STATUS_NOT_FOUND (0xC0000225) for
// any other name (names compare case-insensitively, ASCII only).
//
//   interface 1 cipher                 MinwineToyCipher
//   interface 2 hash                   MinwineToyHash
//   interface 3 asymmetric encryption  MinwineToyAsym
//   interface 4 secret agreement       MinwineToyAgree
//   interface 5 signature              MinwineToySign
//   interface 6 RNG                    MinwineToyRng (GetRngInterface has no algorithm)
//   interface 7 key derivation         MinwineToyKdf
//
// Tables: BCRYPT_INTERFACE_VERSION (two USHORTs, major then minor), then
// the entries at 8 + 8*i in the header's order. Every table is 1.0 except
// the hash table, 2.0 with its 11 entries.
//
// Variants, keyed on the provider name Get*Interface receives (compared
// case-insensitively):
// - "Minwine Router Provider": every table, hash at 2.0;
// - "Minwine Router Provider V1": a hash table at 1.0 whose two pointer
//   words after the nine entries point to functions that only record
//   "tp v1-extra-called <n>" and return STATUS_NOT_SUPPORTED;
// - "Minwine Router Provider V0": the full hash table at 0.0;
// - "Minwine Router Provider Fail": a hash table at 2.0 whose
//   OpenAlgorithmProvider records its call and returns
//   STATUS_DEVICE_NOT_READY (0xC00000A3);
// - "Minwine Router Provider NoTable": Get*Interface returns
//   STATUS_NO_SUCH_DEVICE (0xC000000E) and leaves *ppFunctionTable alone;
// - "Minwine Router Provider NullTable": Get*Interface succeeds with a
//   NULL table;
// - "Minwine Router Provider NoProps" (D644 item 9): the full tables, but
//   their GetProperty refuses HashBlockLength and PaddingSchemes with
//   STATUS_NOT_SUPPORTED (recorded as usual), the properties bcrypt.dll
//   asks at open (D644 item 2);
// - slice 3e (the probe's families of run r4, D645 item 5's "to check"):
//   - "Minwine Router Provider Multi": the hash table's GetProperty also
//     answers MultiObjectLength, 8 bytes (BCRYPT_MULTI_OBJECT_LENGTH_STRUCT:
//     cbPerObject 32, cbPerElement 24);
//   - "Minwine Router Provider Keyed": the hash table's GetProperty also
//     answers IsKeyedHash, DWORD 1 on an algorithm handle opened with
//     BCRYPT_ALG_HANDLE_HMAC_FLAG (0x8), 0 on any other object;
//   - "Minwine Router Provider Strength": the asymmetric encryption
//     table's GetProperty also answers KeyStrength, DWORD 128 (keys and
//     the algorithm handle);
//   - "Minwine Router Provider Sizes": ObjectLength 200 on the hash
//     interface's objects, 40 on the cipher interface's;
//   - "Minwine Router Provider Odd": ObjectLength 99 (hash) and 33
//     (cipher);
//   - "Minwine Router Provider Enum": the full tables; its cipher and hash
//     interfaces also answer the names MinwineEnumCipher and
//     MinwineEnumHash, exactly as MinwineToyCipher and MinwineToyHash (the
//     tables' OpenAlgorithmProvider takes these names from any provider:
//     only Get*Interface keys them on the provider name);
// - any other name: the full tables (the name is in the record).
// The variants change the hash table only (NoProps and Strength: the
// asymmetric encryption table too, Sizes and Odd the cipher table too);
// the other interfaces answer their full tables for every name except
// NoTable and NullTable.
//
// Objects. Every algorithm, hash, multi-hash, key and secret is a
// HeapAlloc(GetProcessHeap()) block with a magic, a kind and a number from
// a counter that starts at 1 when the DLL is loaded. The DLL keeps a list
// of its live objects and compares a handle argument with it by pointer
// value only (it never reads an unknown pointer). A handle prints as
// "#<n>" when it is one of its live objects, "null" for NULL, "foreign"
// otherwise; a foreign handle, or one of the wrong kind or interface,
// answers STATUS_INVALID_HANDLE (0xC0000008). Every object of a call
// that receives a caller's object buffer (pbHashObject, pbKeyObject)
// writes "TPOB" over its first 4 bytes when the buffer is not NULL and
// holds at least 4 bytes, and uses nothing else of it.
//
// Toy transforms (a reader can recompute every output):
// - Hash. State s[8] = "MWTOYHSH", each byte XORed with
//   secret[i % cbSecret] when a secret is given, and a byte counter n = 0.
//   HashData: for each byte b, s[n % 8] = (s[n % 8] * 31 + b + 1) & 0xFF,
//   n++. FinishHash: cbOutput must be 8 (else STATUS_INVALID_PARAMETER),
//   writes s, then puts back the initial state. DuplicateHash copies the
//   state. CreateMultiHash makes 1 to 8 such states;
//   ProcessMultiOperations takes operation type 1 and an array of
//   BCRYPT_MULTI_HASH_OPERATION (24 bytes each: iHash, hashOperation 1
//   data or 2 finish, pbBuffer, cbBuffer) and applies them in order.
// - Properties (every table's GetProperty, any object): ObjectLength
//   DWORD 100 on the hash interface's objects, 64 on the others;
//   HashDigestLength DWORD 8 and HashBlockLength DWORD 16 (hash
//   interface); PaddingSchemes DWORD 1 (asymmetric encryption interface);
//   BlockLength DWORD 1 (cipher interface); KeyLength DWORD 8 * key length
//   (keys); AlgorithmName the toy name with its terminator (also for an
//   object opened as an Enum name); the variants' properties above.
//   Anything else is STATUS_NOT_SUPPORTED. A NULL output answers the size; a short one
//   STATUS_BUFFER_TOO_SMALL (0xC0000023) with the size. SetProperty
//   records the name and size and succeeds.
// - Cipher. GenerateKey takes 1..32 secret bytes as the key (key
//   derivation: 1..64), else STATUS_INVALID_PARAMETER. Encrypt and
//   Decrypt are the same transform out[i] = in[i] ^ key[i % klen] ^ 0x5A
//   ^ (pbIV && cbIV ? iv[i % cbIV] : 0), *pcbResult = cbInput, a NULL
//   output a size query; the IV is not changed and padding flags are only
//   recorded. ExportKey "MinwineToyKeyBlob": "TKEY", one length byte, the
//   key bytes each XORed with m, where m is the first key byte of
//   hExportKey when that is one of its keys and 0 when NULL. ImportKey
//   reverses it (hImportKey likewise). DuplicateKey copies.
// - Key pairs (asymmetric encryption, secret agreement, signature).
//   GenerateKeyPair(dwLength): k[i] = (BYTE)(dwLength + 17 * i), i < 8.
//   FinalizeKeyPair marks the key final (recorded; operations do not
//   require it). Asymmetric Encrypt/Decrypt: out[i] = in[i] ^ k[i % 8] ^
//   0xA5. SignHash: sig[i] = k[i] ^ hash[i % cbHash] ^ (BYTE)cbHash, 8
//   bytes, a NULL output a size query. VerifySignature recomputes it;
//   another length or value is STATUS_INVALID_SIGNATURE (0xC000A000).
//   ExportKey "MinwineToyPublicBlob": "TPUB" and the 8 key bytes XORed
//   with m as above; ImportKeyPair reverses it.
// - Secret agreement. SecretAgreement(priv, pub): v[i] = priv.k[i] ^
//   pub.k[i]. DeriveKey records the KDF name and whether the parameter
//   list is NULL; a NULL output answers 32; else out[i] = (v[i % 8] + i)
//   & 0xFF and *pcbResult = cbDerivedKey.
// - RNG. GenRandom: buf[i] = (BYTE)(0x30 + i).
// - Key derivation. GenerateKey takes the secret (1..64 bytes);
//   KeyDerivation: out[i] = secret[i % len] ^ (BYTE)i ^ 0x33,
//   *pcbResult = cbDerivedKey.
//
// Records. At DLL_PROCESS_ATTACH the DLL looks up the process image's
// exports MinwineRouterSink(const char *) and MinwineRouterBase(ULONG *)
// (GetModuleHandleW(NULL), GetProcAddress); without the sink it records
// nothing. DllMain attach and detach, every Get*Interface and every table
// entry send one line starting "tp ", for example
//   tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0
//   tp CreateHash alg=#1 out=set obj=base+0/64 secret=null/0 flags=0x0 -> 0x0 new=#2
//   tp HashData h=#2 in=3 flags=0x0 -> 0x0
// Object buffers print "null", "base+<offset>" inside the buffer
// MinwineRouterBase names, or "ext", then "/<size>"; data buffers their
// size ("null/<size>" when NULL); out-pointers "null" or "set"; names as
// ASCII (other characters \uXXXX); statuses and flags in hex, sizes in
// decimal. No pointer value is ever printed.
//
// MinwineTestProvId(h) answers the number of a live object whose pointer
// equals h, else 0, without reading h.

#include <windows.h>

void *memset(void *dst, int v, size_t n) {
    volatile unsigned char *d = dst;
    for (size_t i = 0; i < n; i++)
        d[i] = (unsigned char)v;
    return dst;
}
void *memcpy(void *dst, const void *src, size_t n) {
    volatile unsigned char *d = dst;
    const volatile unsigned char *s = src;
    for (size_t i = 0; i < n; i++)
        d[i] = s[i];
    return dst;
}

typedef LONG NTS;
#define ST_INVALID_HANDLE ((NTS)0xC0000008)
#define ST_INVALID_PARAMETER ((NTS)0xC000000D)
#define ST_NO_SUCH_DEVICE ((NTS)0xC000000E)
#define ST_NO_MEMORY ((NTS)0xC0000017)
#define ST_BUFFER_TOO_SMALL ((NTS)0xC0000023)
#define ST_DEVICE_NOT_READY ((NTS)0xC00000A3)
#define ST_NOT_SUPPORTED ((NTS)0xC00000BB)
#define ST_NOT_FOUND ((NTS)0xC0000225)
#define ST_INVALID_SIGNATURE ((NTS)0xC000A000)

// ------------------------------------------------------------ records

typedef void (*sink_fn)(const char *);
typedef void *(*base_fn)(ULONG *);
static sink_fn sink_;
static unsigned char *base_;
static ULONG basesz_;
static CRITICAL_SECTION cs_;

typedef struct {
    char b[1024];
    unsigned n;
} LB;

static void lc(LB *l, char c) {
    if (l->n < sizeof l->b - 1)
        l->b[l->n++] = c;
}
static void ls(LB *l, const char *s) {
    while (*s)
        lc(l, *s++);
}
static void lx(LB *l, unsigned long long v) {
    ls(l, "0x");
    int started = 0;
    for (int i = 15; i >= 0; i--) {
        int d = (v >> (4 * i)) & 15;
        if (d || started || i == 0) {
            lc(l, "0123456789abcdef"[d]);
            started = 1;
        }
    }
}
static void ld(LB *l, unsigned long long v) {
    char t[24];
    int n = 0;
    do {
        t[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        lc(l, t[--n]);
}
static void lw(LB *l, const WCHAR *w) {
    if (!w) {
        ls(l, "(null)");
        return;
    }
    if (!*w)
        ls(l, "(empty)");
    for (unsigned k = 0; w[k] && k < 256; k++) {
        WCHAR c = w[k];
        if (c >= 0x20 && c < 0x7f && c != '\\') {
            lc(l, (char)c);
        } else {
            ls(l, "\\u");
            for (int i = 3; i >= 0; i--)
                lc(l, "0123456789abcdef"[(c >> (4 * i)) & 15]);
        }
    }
}
static void lk(LB *l, const char *k) {
    lc(l, ' ');
    ls(l, k);
    lc(l, '=');
}
static void lkx(LB *l, const char *k, unsigned long long v) {
    lk(l, k);
    lx(l, v);
}
static void lkd(LB *l, const char *k, unsigned long long v) {
    lk(l, k);
    ld(l, v);
}
static void lks(LB *l, const char *k, const char *s) {
    lk(l, k);
    ls(l, s);
}
static void lkw(LB *l, const char *k, const WCHAR *w) {
    lk(l, k);
    lw(l, w);
}
static void lstart(LB *l, const char *name) {
    l->n = 0;
    ls(l, "tp ");
    ls(l, name);
}
static void lend(LB *l, NTS st) {
    ls(l, " -> ");
    lx(l, (ULONG)st);
}
static void lsend(LB *l) {
    l->b[l->n] = 0;
    if (sink_)
        sink_(l->b);
}
/// An object buffer: "null", "base+<offset>" or "ext", then "/<size>".
static void lobj(LB *l, const char *k, const void *p, ULONG cb) {
    lk(l, k);
    const unsigned char *q = p;
    if (!q)
        ls(l, "null");
    else if (base_ && q >= base_ && q < base_ + basesz_) {
        ls(l, "base+");
        ld(l, (unsigned long long)(q - base_));
    } else
        ls(l, "ext");
    lc(l, '/');
    ld(l, cb);
}
/// A data buffer: its size, or "null/<size>" when NULL.
static void ldata(LB *l, const char *k, const void *p, ULONG cb) {
    lk(l, k);
    if (!p)
        ls(l, "null/");
    ld(l, cb);
}
static void lout(LB *l, const char *k, const void *pp) {
    lks(l, k, pp ? "set" : "null");
}

// ------------------------------------------------------------ objects

#define MAGIC 0x424F5054u
enum { K_ALG = 1, K_HASH, K_MHASH, K_KEY, K_SECRET };

typedef struct {
    DWORD magic;
    int kind;
    ULONG num;
    // Copied by the Duplicate* entries from here on.
    ULONG iface;
    ULONG flags;
    ULONG nstates;
    ULONG cnt[8];
    BYTE init[8];
    BYTE s[8][8];
    ULONG klen;
    int final_;
    BYTE key[64];
    BYTE v[8];
} OBJ;

static OBJ *live_[1024];
static ULONG next_ = 1;

static OBJ *find_(const void *h) {
    OBJ *o = 0;
    if (!h)
        return 0;
    EnterCriticalSection(&cs_);
    for (unsigned i = 0; i < sizeof live_ / sizeof live_[0]; i++)
        if ((const void *)live_[i] == h) {
            o = live_[i];
            break;
        }
    LeaveCriticalSection(&cs_);
    return o;
}

static OBJ *newobj_(int kind, ULONG iface) {
    OBJ *o = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof *o);
    if (!o)
        return 0;
    EnterCriticalSection(&cs_);
    unsigned i = 0;
    while (i < sizeof live_ / sizeof live_[0] && live_[i])
        i++;
    if (i == sizeof live_ / sizeof live_[0]) {
        LeaveCriticalSection(&cs_);
        HeapFree(GetProcessHeap(), 0, o);
        return 0;
    }
    o->magic = MAGIC;
    o->kind = kind;
    o->iface = iface;
    o->num = next_++;
    live_[i] = o;
    LeaveCriticalSection(&cs_);
    return o;
}

static void delobj_(OBJ *o) {
    EnterCriticalSection(&cs_);
    for (unsigned i = 0; i < sizeof live_ / sizeof live_[0]; i++)
        if (live_[i] == o)
            live_[i] = 0;
    LeaveCriticalSection(&cs_);
    o->magic = 0;
    HeapFree(GetProcessHeap(), 0, o);
}

static void copystate_(OBJ *d, const OBJ *s) {
    unsigned off = __builtin_offsetof(OBJ, iface);
    memcpy((BYTE *)d + off, (const BYTE *)s + off, sizeof(OBJ) - off);
}

/// " k=#<n>|null|foreign"; the object when it is one of ours of `kind`
/// (0: any) with its interface in `ifm` (0: any), else NULL with *st set
/// to STATUS_INVALID_HANDLE (when no status was set before).
static OBJ *harg(LB *l, const char *k, const void *h, int kind, unsigned ifm, NTS *st) {
    OBJ *o = find_(h);
    lk(l, k);
    if (!h)
        ls(l, "null");
    else if (!o)
        ls(l, "foreign");
    else {
        lc(l, '#');
        ld(l, o->num);
    }
    if (!o || (kind && o->kind != kind) || (ifm && !(ifm & (1u << o->iface)))) {
        if (!*st)
            *st = ST_INVALID_HANDLE;
        return 0;
    }
    return o;
}

static void lnew(LB *l, const OBJ *o) {
    if (o) {
        ls(l, " new=#");
        ld(l, o->num);
    }
}

static void tpob(void *p, ULONG cb) {
    if (p && cb >= 4) {
        BYTE *b = p;
        b[0] = 'T';
        b[1] = 'P';
        b[2] = 'O';
        b[3] = 'B';
    }
}

static const WCHAR *const algname_[8] = {0,
                                         L"MinwineToyCipher",
                                         L"MinwineToyHash",
                                         L"MinwineToyAsym",
                                         L"MinwineToyAgree",
                                         L"MinwineToySign",
                                         L"MinwineToyRng",
                                         L"MinwineToyKdf"};

// The Enum variant's own names for the cipher and hash interfaces, answered
// as the toy names are.
static const WCHAR *const enumname_[3] = {0, L"MinwineEnumCipher", L"MinwineEnumHash"};

static WCHAR fold_(WCHAR c) {
    return c >= 'A' && c <= 'Z' ? (WCHAR)(c + 32) : c;
}
static int wieq(const WCHAR *a, const WCHAR *b) {
    while (*a && fold_(*a) == fold_(*b))
        a++, b++;
    return fold_(*a) == fold_(*b);
}
static int weq_(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}
/// Is `alg` interface `iface`'s toy name, or (`enum_ok`) its Enum name?
static int algok_(ULONG iface, const WCHAR *alg, int enum_ok) {
    return wieq(alg, algname_[iface]) || (enum_ok && iface <= 2 && enumname_[iface] && wieq(alg, enumname_[iface]));
}
static unsigned wlen_(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

// Interface masks.
#define M_CIPHER (1u << 1)
#define M_HASH (1u << 2)
#define M_ASYM (1u << 3)
#define M_AGREE (1u << 4)
#define M_SIGN (1u << 5)
#define M_RNG (1u << 6)
#define M_KDF (1u << 7)
#define M_SYM (M_CIPHER | M_KDF)
#define M_PAIR (M_ASYM | M_AGREE | M_SIGN)

// ------------------------------------------------------------ common entries

static NTS open_(ULONG iface, int fail, void **ph, const WCHAR *alg, ULONG flags) {
    LB l;
    lstart(&l, "OpenAlgorithmProvider");
    lkd(&l, "if", iface);
    if (fail)
        lks(&l, "variant", "fail");
    lkw(&l, "alg", alg);
    lkx(&l, "flags", flags);
    lout(&l, "out", ph);
    NTS st = 0;
    OBJ *o = 0;
    if (fail)
        st = ST_DEVICE_NOT_READY;
    else if (!ph || !alg)
        st = ST_INVALID_PARAMETER;
    else if (!algok_(iface, alg, 1))
        st = ST_NOT_FOUND;
    else if (!(o = newobj_(K_ALG, iface)))
        st = ST_NO_MEMORY;
    else {
        o->flags = flags;
        *ph = o;
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

static NTS WINAPI e_OpenCipher(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(1, 0, ph, alg, flags);
}
static NTS WINAPI e_OpenHash(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(2, 0, ph, alg, flags);
}
static NTS WINAPI e_OpenHashFail(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(2, 1, ph, alg, flags);
}
static NTS WINAPI e_OpenAsym(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(3, 0, ph, alg, flags);
}
static NTS WINAPI e_OpenAgree(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(4, 0, ph, alg, flags);
}
static NTS WINAPI e_OpenSign(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(5, 0, ph, alg, flags);
}
static NTS WINAPI e_OpenRng(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(6, 0, ph, alg, flags);
}
static NTS WINAPI e_OpenKdf(void **ph, const WCHAR *alg, ULONG flags) {
    return open_(7, 0, ph, alg, flags);
}

static NTS WINAPI e_CloseAlgorithmProvider(void *h, ULONG flags) {
    LB l;
    lstart(&l, "CloseAlgorithmProvider");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, K_ALG, 0, &st);
    lkx(&l, "flags", flags);
    if (o)
        delobj_(o);
    lend(&l, st);
    lsend(&l);
    return st;
}

// GetProperty's variants (the provider names of the header).
enum { PV_FULL, PV_NOPROPS, PV_MULTI, PV_KEYED, PV_STRENGTH, PV_SIZES, PV_ODD };

/// GetProperty of variant `pv`: NoProps refuses HashBlockLength and
/// PaddingSchemes; Multi answers MultiObjectLength, Keyed IsKeyedHash,
/// Strength KeyStrength; Sizes and Odd change ObjectLength.
static NTS getprop_(int pv, void *h, const WCHAR *prop, PUCHAR out, ULONG cbOut, ULONG *pcb, ULONG flags) {
    LB l;
    lstart(&l, "GetProperty");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, 0, 0, &st);
    lkw(&l, "prop", prop);
    ldata(&l, "out", out, cbOut);
    lkx(&l, "flags", flags);
    DWORD dw = 0;
    ULONG multi[2] = {32, 24};  // BCRYPT_MULTI_OBJECT_LENGTH_STRUCT
    const void *src = &dw;
    ULONG n = 4;
    int noprops = pv == PV_NOPROPS;
    if (o) {
        if (!prop || !pcb)
            st = ST_INVALID_PARAMETER;
        else if (weq_(prop, L"ObjectLength")) {
            dw = o->iface == 2 ? 100 : 64;
            if (pv == PV_SIZES && (o->iface == 1 || o->iface == 2))
                dw = o->iface == 2 ? 200 : 40;
            else if (pv == PV_ODD && (o->iface == 1 || o->iface == 2))
                dw = o->iface == 2 ? 99 : 33;
        } else if (weq_(prop, L"HashDigestLength") && o->iface == 2)
            dw = 8;
        else if (weq_(prop, L"HashBlockLength") && o->iface == 2 && !noprops)
            dw = 16;
        else if (weq_(prop, L"PaddingSchemes") && o->iface == 3 && !noprops)
            dw = 1;
        else if (weq_(prop, L"BlockLength") && o->iface == 1)
            dw = 1;
        else if (weq_(prop, L"KeyLength") && o->kind == K_KEY)
            dw = 8 * o->klen;
        else if (weq_(prop, L"MultiObjectLength") && o->iface == 2 && pv == PV_MULTI) {
            src = multi;
            n = 8;
        } else if (weq_(prop, L"IsKeyedHash") && o->iface == 2 && pv == PV_KEYED)
            dw = o->kind == K_ALG && (o->flags & 8) ? 1 : 0;  // BCRYPT_ALG_HANDLE_HMAC_FLAG
        else if (weq_(prop, L"KeyStrength") && o->iface == 3 && pv == PV_STRENGTH)
            dw = 128;
        else if (weq_(prop, L"AlgorithmName")) {
            src = algname_[o->iface];
            n = 2 * (wlen_(algname_[o->iface]) + 1);
        } else
            st = ST_NOT_SUPPORTED;
        if (!st) {
            *pcb = n;
            if (out) {
                if (cbOut < n)
                    st = ST_BUFFER_TOO_SMALL;
                else
                    memcpy(out, src, n);
            }
        }
    }
    lend(&l, st);
    if (o && (!st || st == ST_BUFFER_TOO_SMALL))
        lkd(&l, "res", n);
    lsend(&l);
    return st;
}

#define GETPROP(fn, pv)                                                                                                \
    static NTS WINAPI fn(void *h, const WCHAR *prop, PUCHAR out, ULONG cbOut, ULONG *pcb, ULONG flags) {              \
        return getprop_(pv, h, prop, out, cbOut, pcb, flags);                                                          \
    }
GETPROP(e_GetProperty, PV_FULL)
GETPROP(e_GetPropertyNoProps, PV_NOPROPS)
GETPROP(e_GetPropertyMulti, PV_MULTI)
GETPROP(e_GetPropertyKeyed, PV_KEYED)
GETPROP(e_GetPropertyStrength, PV_STRENGTH)
GETPROP(e_GetPropertySizes, PV_SIZES)
GETPROP(e_GetPropertyOdd, PV_ODD)

static NTS WINAPI e_SetProperty(void *h, const WCHAR *prop, PUCHAR in, ULONG cbIn, ULONG flags) {
    LB l;
    lstart(&l, "SetProperty");
    NTS st = 0;
    harg(&l, "h", h, 0, 0, &st);
    lkw(&l, "prop", prop);
    ldata(&l, "in", in, cbIn);
    lkx(&l, "flags", flags);
    lend(&l, st);
    lsend(&l);
    return st;
}

// ------------------------------------------------------------ hash

static void hreset_(OBJ *o, ULONG j) {
    for (int i = 0; i < 8; i++)
        o->s[j][i] = o->init[i];
    o->cnt[j] = 0;
}

static void hinit_(OBJ *o, const BYTE *sec, ULONG cbs, ULONG n) {
    static const char m[] = "MWTOYHSH";
    for (ULONG i = 0; i < 8; i++)
        o->init[i] = (BYTE)(m[i] ^ (cbs ? sec[i % cbs] : 0));
    o->nstates = n;
    for (ULONG j = 0; j < n; j++)
        hreset_(o, j);
}

static void hupd_(OBJ *o, ULONG j, const BYTE *p, ULONG cb) {
    for (ULONG k = 0; k < cb; k++) {
        ULONG i = o->cnt[j] % 8;
        o->s[j][i] = (BYTE)(o->s[j][i] * 31 + p[k] + 1);
        o->cnt[j]++;
    }
}

static void hfin_(OBJ *o, ULONG j, BYTE *out) {
    for (int i = 0; i < 8; i++)
        out[i] = o->s[j][i];
    hreset_(o, j);
}

static NTS WINAPI e_CreateHash(void *alg, void **ph, PUCHAR obj, ULONG cbObj, PUCHAR sec, ULONG cbs, ULONG flags) {
    LB l;
    lstart(&l, "CreateHash");
    NTS st = 0;
    OBJ *o = 0;
    harg(&l, "alg", alg, K_ALG, M_HASH, &st);
    lout(&l, "out", ph);
    lobj(&l, "obj", obj, cbObj);
    ldata(&l, "secret", sec, cbs);
    lkx(&l, "flags", flags);
    if (!st) {
        if (!ph || cbs > 64 || (cbs && !sec))
            st = ST_INVALID_PARAMETER;
        else if (!(o = newobj_(K_HASH, 2)))
            st = ST_NO_MEMORY;
        else {
            hinit_(o, sec, cbs, 1);
            tpob(obj, cbObj);
            *ph = o;
        }
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

static NTS WINAPI e_HashData(void *h, PUCHAR in, ULONG cb, ULONG flags) {
    LB l;
    lstart(&l, "HashData");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, K_HASH, M_HASH, &st);
    ldata(&l, "in", in, cb);
    lkx(&l, "flags", flags);
    if (o) {
        if (cb && !in)
            st = ST_INVALID_PARAMETER;
        else
            hupd_(o, 0, in, cb);
    }
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_FinishHash(void *h, PUCHAR out, ULONG cb, ULONG flags) {
    LB l;
    lstart(&l, "FinishHash");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, K_HASH, M_HASH, &st);
    ldata(&l, "out", out, cb);
    lkx(&l, "flags", flags);
    if (o) {
        if (cb != 8 || !out)
            st = ST_INVALID_PARAMETER;
        else
            hfin_(o, 0, out);
    }
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_DuplicateHash(void *h, void **pnew, PUCHAR obj, ULONG cbObj, ULONG flags) {
    LB l;
    lstart(&l, "DuplicateHash");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, 0, M_HASH, &st), *n = 0;
    lout(&l, "out", pnew);
    lobj(&l, "obj", obj, cbObj);
    lkx(&l, "flags", flags);
    if (o && o->kind != K_HASH && o->kind != K_MHASH)
        st = ST_INVALID_HANDLE;
    else if (o) {
        if (!pnew)
            st = ST_INVALID_PARAMETER;
        else if (!(n = newobj_(o->kind, 2)))
            st = ST_NO_MEMORY;
        else {
            copystate_(n, o);
            tpob(obj, cbObj);
            *pnew = n;
        }
    }
    lend(&l, st);
    lnew(&l, n);
    lsend(&l);
    return st;
}

static NTS WINAPI e_DestroyHash(void *h) {
    LB l;
    lstart(&l, "DestroyHash");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, 0, M_HASH, &st);
    if (o && o->kind != K_HASH && o->kind != K_MHASH)
        st = ST_INVALID_HANDLE;
    else if (o)
        delobj_(o);
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_CreateMultiHash(void *alg, void **ph, ULONG nh, PUCHAR obj, ULONG cbObj, PUCHAR sec, ULONG cbs,
                                    ULONG flags) {
    LB l;
    lstart(&l, "CreateMultiHash");
    NTS st = 0;
    OBJ *o = 0;
    harg(&l, "alg", alg, K_ALG, M_HASH, &st);
    lout(&l, "out", ph);
    lkd(&l, "n", nh);
    lobj(&l, "obj", obj, cbObj);
    ldata(&l, "secret", sec, cbs);
    lkx(&l, "flags", flags);
    if (!st) {
        if (!ph || nh < 1 || nh > 8 || cbs > 64 || (cbs && !sec))
            st = ST_INVALID_PARAMETER;
        else if (!(o = newobj_(K_MHASH, 2)))
            st = ST_NO_MEMORY;
        else {
            hinit_(o, sec, cbs, nh);
            tpob(obj, cbObj);
            *ph = o;
        }
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

typedef struct {
    ULONG iHash;
    ULONG hashOperation;
    PUCHAR pbBuffer;
    ULONG cbBuffer;
} MHOP;  // bcrypt.h's BCRYPT_MULTI_HASH_OPERATION
_Static_assert(sizeof(MHOP) == 24, "x64 BCRYPT_MULTI_HASH_OPERATION");

static NTS WINAPI e_ProcessMultiOperations(void *h, ULONG type, void *ops, ULONG cbOps, ULONG flags) {
    LB l;
    lstart(&l, "ProcessMultiOperations");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, K_MHASH, M_HASH, &st);
    lkd(&l, "type", type);
    ldata(&l, "ops", ops, cbOps);
    lkx(&l, "flags", flags);
    ULONG done = 0;
    if (o) {
        if (type != 1 || !ops || !cbOps || cbOps % sizeof(MHOP))
            st = ST_INVALID_PARAMETER;
        for (ULONG i = 0; !st && i < cbOps / sizeof(MHOP); i++) {
            const MHOP *p = (const MHOP *)ops + i;
            if (p->iHash >= o->nstates)
                st = ST_INVALID_PARAMETER;
            else if (p->hashOperation == 1 && (p->pbBuffer || !p->cbBuffer))
                hupd_(o, p->iHash, p->pbBuffer, p->cbBuffer);
            else if (p->hashOperation == 2 && p->pbBuffer && p->cbBuffer == 8)
                hfin_(o, p->iHash, p->pbBuffer);
            else
                st = ST_INVALID_PARAMETER;
            if (!st)
                done++;
        }
    }
    lend(&l, st);
    lkd(&l, "done", done);
    lsend(&l);
    return st;
}

static NTS WINAPI e_V1Extra1(void) {
    LB l;
    lstart(&l, "v1-extra-called 1");
    lsend(&l);
    return ST_NOT_SUPPORTED;
}
static NTS WINAPI e_V1Extra2(void) {
    LB l;
    lstart(&l, "v1-extra-called 2");
    lsend(&l);
    return ST_NOT_SUPPORTED;
}

// ------------------------------------------------------------ keys

static ULONG keymax_(ULONG iface) {
    return iface == 7 ? 64 : 32;
}

/// The export mask of hExportKey or hImportKey: 0 for NULL, the first key
/// byte of one of its keys; -1 (with *st set) otherwise.
static int kmask_(LB *l, const char *k, void *h, NTS *st) {
    if (!h) {
        lks(l, k, "null");
        return 0;
    }
    OBJ *o = harg(l, k, h, K_KEY, 0, st);
    return o ? o->key[0] : -1;
}

static NTS WINAPI e_GenerateKey(void *alg, void **pk, PUCHAR obj, ULONG cbObj, PUCHAR sec, ULONG cbs, ULONG flags) {
    LB l;
    lstart(&l, "GenerateKey");
    NTS st = 0;
    OBJ *a = harg(&l, "alg", alg, K_ALG, M_SYM, &st), *o = 0;
    lout(&l, "out", pk);
    lobj(&l, "obj", obj, cbObj);
    ldata(&l, "secret", sec, cbs);
    lkx(&l, "flags", flags);
    if (a) {
        if (!pk || !sec || cbs < 1 || cbs > keymax_(a->iface))
            st = ST_INVALID_PARAMETER;
        else if (!(o = newobj_(K_KEY, a->iface)))
            st = ST_NO_MEMORY;
        else {
            memcpy(o->key, sec, cbs);
            o->klen = cbs;
            tpob(obj, cbObj);
            *pk = o;
        }
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

static NTS xcrypt_(const char *name, ULONG ifm, void *k, PUCHAR in, ULONG cbIn, void *pad, PUCHAR iv, ULONG cbIV,
                   PUCHAR out, ULONG cbOut, ULONG *pcb, ULONG flags) {
    LB l;
    lstart(&l, name);
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, ifm, &st);
    ldata(&l, "in", in, cbIn);
    lks(&l, "pad", pad ? "set" : "null");
    ldata(&l, "iv", iv, cbIV);
    ldata(&l, "out", out, cbOut);
    lkx(&l, "flags", flags);
    if (o) {
        if (!pcb || (cbIn && !in))
            st = ST_INVALID_PARAMETER;
        else {
            *pcb = cbIn;
            if (out && cbOut < cbIn)
                st = ST_BUFFER_TOO_SMALL;
            else if (out) {
                for (ULONG i = 0; i < cbIn; i++) {
                    BYTE b = in[i];
                    if (o->iface == 1)
                        b ^= (BYTE)(o->key[i % o->klen] ^ 0x5A ^ (iv && cbIV ? iv[i % cbIV] : 0));
                    else
                        b ^= (BYTE)(o->key[i % 8] ^ 0xA5);
                    out[i] = b;
                }
            }
        }
    }
    lend(&l, st);
    if (o && (!st || st == ST_BUFFER_TOO_SMALL))
        lkd(&l, "res", cbIn);
    lsend(&l);
    return st;
}

static NTS WINAPI e_CEncrypt(void *k, PUCHAR in, ULONG cbIn, void *pad, PUCHAR iv, ULONG cbIV, PUCHAR out, ULONG cbOut,
                             ULONG *pcb, ULONG flags) {
    return xcrypt_("Encrypt", M_CIPHER, k, in, cbIn, pad, iv, cbIV, out, cbOut, pcb, flags);
}
static NTS WINAPI e_CDecrypt(void *k, PUCHAR in, ULONG cbIn, void *pad, PUCHAR iv, ULONG cbIV, PUCHAR out, ULONG cbOut,
                             ULONG *pcb, ULONG flags) {
    return xcrypt_("Decrypt", M_CIPHER, k, in, cbIn, pad, iv, cbIV, out, cbOut, pcb, flags);
}
static NTS WINAPI e_AEncrypt(void *k, PUCHAR in, ULONG cbIn, void *pad, PUCHAR iv, ULONG cbIV, PUCHAR out, ULONG cbOut,
                             ULONG *pcb, ULONG flags) {
    return xcrypt_("Encrypt", M_ASYM, k, in, cbIn, pad, iv, cbIV, out, cbOut, pcb, flags);
}
static NTS WINAPI e_ADecrypt(void *k, PUCHAR in, ULONG cbIn, void *pad, PUCHAR iv, ULONG cbIV, PUCHAR out, ULONG cbOut,
                             ULONG *pcb, ULONG flags) {
    return xcrypt_("Decrypt", M_ASYM, k, in, cbIn, pad, iv, cbIV, out, cbOut, pcb, flags);
}

static NTS WINAPI e_ExportKey(void *k, void *hExp, const WCHAR *blob, PUCHAR out, ULONG cbOut, ULONG *pcb,
                              ULONG flags) {
    LB l;
    lstart(&l, "ExportKey");
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, 0, &st);
    int m = kmask_(&l, "exp", hExp, &st);
    lkw(&l, "blob", blob);
    ldata(&l, "out", out, cbOut);
    lkx(&l, "flags", flags);
    ULONG n = 0;
    if (!st && o) {
        int sym = o->iface == 1 || o->iface == 7;
        if (!pcb || !blob || !weq_(blob, sym ? L"MinwineToyKeyBlob" : L"MinwineToyPublicBlob"))
            st = ST_INVALID_PARAMETER;
        else {
            n = sym ? 5 + o->klen : 12;
            *pcb = n;
            if (out && cbOut < n)
                st = ST_BUFFER_TOO_SMALL;
            else if (out) {
                out[0] = 'T';
                if (sym) {
                    out[1] = 'K', out[2] = 'E', out[3] = 'Y', out[4] = (BYTE)o->klen;
                    for (ULONG i = 0; i < o->klen; i++)
                        out[5 + i] = (BYTE)(o->key[i] ^ m);
                } else {
                    out[1] = 'P', out[2] = 'U', out[3] = 'B';
                    for (ULONG i = 0; i < 8; i++)
                        out[4 + i] = (BYTE)(o->key[i] ^ m);
                }
            }
        }
    }
    lend(&l, st);
    if (n)
        lkd(&l, "res", n);
    lsend(&l);
    return st;
}

static NTS WINAPI e_ImportKey(void *alg, void *hImp, const WCHAR *blob, void **pk, PUCHAR obj, ULONG cbObj, PUCHAR in,
                              ULONG cbIn, ULONG flags) {
    LB l;
    lstart(&l, "ImportKey");
    NTS st = 0;
    OBJ *a = harg(&l, "alg", alg, K_ALG, M_SYM, &st), *o = 0;
    int m = kmask_(&l, "imp", hImp, &st);
    lkw(&l, "blob", blob);
    lout(&l, "out", pk);
    lobj(&l, "obj", obj, cbObj);
    ldata(&l, "in", in, cbIn);
    lkx(&l, "flags", flags);
    if (!st && a) {
        if (!pk || !blob || !weq_(blob, L"MinwineToyKeyBlob") || !in || cbIn < 6 || in[0] != 'T' || in[1] != 'K' ||
            in[2] != 'E' || in[3] != 'Y' || in[4] < 1 || in[4] > keymax_(a->iface) || cbIn != 5u + in[4])
            st = ST_INVALID_PARAMETER;
        else if (!(o = newobj_(K_KEY, a->iface)))
            st = ST_NO_MEMORY;
        else {
            o->klen = in[4];
            for (ULONG i = 0; i < o->klen; i++)
                o->key[i] = (BYTE)(in[5 + i] ^ m);
            tpob(obj, cbObj);
            *pk = o;
        }
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

static NTS WINAPI e_DuplicateKey(void *k, void **pnew, PUCHAR obj, ULONG cbObj, ULONG flags) {
    LB l;
    lstart(&l, "DuplicateKey");
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, 0, &st), *n = 0;
    lout(&l, "out", pnew);
    lobj(&l, "obj", obj, cbObj);
    lkx(&l, "flags", flags);
    if (o) {
        if (!pnew)
            st = ST_INVALID_PARAMETER;
        else if (!(n = newobj_(K_KEY, o->iface)))
            st = ST_NO_MEMORY;
        else {
            copystate_(n, o);
            tpob(obj, cbObj);
            *pnew = n;
        }
    }
    lend(&l, st);
    lnew(&l, n);
    lsend(&l);
    return st;
}

static NTS WINAPI e_DestroyKey(void *k) {
    LB l;
    lstart(&l, "DestroyKey");
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, 0, &st);
    if (o)
        delobj_(o);
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_GenerateKeyPair(void *alg, void **pk, ULONG len, ULONG flags) {
    LB l;
    lstart(&l, "GenerateKeyPair");
    NTS st = 0;
    OBJ *a = harg(&l, "alg", alg, K_ALG, M_PAIR, &st), *o = 0;
    lout(&l, "out", pk);
    lkd(&l, "length", len);
    lkx(&l, "flags", flags);
    if (a) {
        if (!pk)
            st = ST_INVALID_PARAMETER;
        else if (!(o = newobj_(K_KEY, a->iface)))
            st = ST_NO_MEMORY;
        else {
            for (ULONG i = 0; i < 8; i++)
                o->key[i] = (BYTE)(len + 17 * i);
            o->klen = 8;
            *pk = o;
        }
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

static NTS WINAPI e_FinalizeKeyPair(void *k, ULONG flags) {
    LB l;
    lstart(&l, "FinalizeKeyPair");
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, M_PAIR, &st);
    lkx(&l, "flags", flags);
    if (o) {
        lkd(&l, "final-before", o->final_);
        o->final_ = 1;
    }
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_ImportKeyPair(void *alg, void *hImp, const WCHAR *blob, void **pk, PUCHAR in, ULONG cbIn,
                                  ULONG flags) {
    LB l;
    lstart(&l, "ImportKeyPair");
    NTS st = 0;
    OBJ *a = harg(&l, "alg", alg, K_ALG, M_PAIR, &st), *o = 0;
    int m = kmask_(&l, "imp", hImp, &st);
    lkw(&l, "blob", blob);
    lout(&l, "out", pk);
    ldata(&l, "in", in, cbIn);
    lkx(&l, "flags", flags);
    if (!st && a) {
        if (!pk || !blob || !weq_(blob, L"MinwineToyPublicBlob") || !in || cbIn != 12 || in[0] != 'T' ||
            in[1] != 'P' || in[2] != 'U' || in[3] != 'B')
            st = ST_INVALID_PARAMETER;
        else if (!(o = newobj_(K_KEY, a->iface)))
            st = ST_NO_MEMORY;
        else {
            for (ULONG i = 0; i < 8; i++)
                o->key[i] = (BYTE)(in[4 + i] ^ m);
            o->klen = 8;
            o->final_ = 1;
            *pk = o;
        }
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

static void sig_(const OBJ *o, const BYTE *hash, ULONG cb, BYTE *sig) {
    for (ULONG i = 0; i < 8; i++)
        sig[i] = (BYTE)(o->key[i] ^ hash[i % cb] ^ (BYTE)cb);
}

static NTS WINAPI e_SignHash(void *k, void *pad, PUCHAR hash, ULONG cbHash, PUCHAR out, ULONG cbOut, ULONG *pcb,
                             ULONG flags) {
    LB l;
    lstart(&l, "SignHash");
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, M_ASYM | M_SIGN, &st);
    lks(&l, "pad", pad ? "set" : "null");
    ldata(&l, "hash", hash, cbHash);
    ldata(&l, "out", out, cbOut);
    lkx(&l, "flags", flags);
    if (o) {
        if (!pcb || !hash || !cbHash)
            st = ST_INVALID_PARAMETER;
        else {
            *pcb = 8;
            if (out && cbOut < 8)
                st = ST_BUFFER_TOO_SMALL;
            else if (out)
                sig_(o, hash, cbHash, out);
        }
    }
    lend(&l, st);
    if (o && (!st || st == ST_BUFFER_TOO_SMALL))
        lkd(&l, "res", 8);
    lsend(&l);
    return st;
}

static NTS WINAPI e_VerifySignature(void *k, void *pad, PUCHAR hash, ULONG cbHash, PUCHAR sig, ULONG cbSig,
                                    ULONG flags) {
    LB l;
    lstart(&l, "VerifySignature");
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, M_ASYM | M_SIGN, &st);
    lks(&l, "pad", pad ? "set" : "null");
    ldata(&l, "hash", hash, cbHash);
    ldata(&l, "sig", sig, cbSig);
    lkx(&l, "flags", flags);
    if (o) {
        if (!hash || !cbHash || !sig)
            st = ST_INVALID_PARAMETER;
        else if (cbSig != 8)
            st = ST_INVALID_SIGNATURE;
        else {
            BYTE t[8];
            sig_(o, hash, cbHash, t);
            for (int i = 0; i < 8; i++)
                if (t[i] != sig[i])
                    st = ST_INVALID_SIGNATURE;
        }
    }
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_SecretAgreement(void *priv, void *pub, void **ps, ULONG flags) {
    LB l;
    lstart(&l, "SecretAgreement");
    NTS st = 0;
    OBJ *a = harg(&l, "priv", priv, K_KEY, M_AGREE, &st);
    OBJ *b = harg(&l, "pub", pub, K_KEY, M_AGREE, &st), *o = 0;
    lout(&l, "out", ps);
    lkx(&l, "flags", flags);
    if (!st && a && b) {
        if (!ps)
            st = ST_INVALID_PARAMETER;
        else if (!(o = newobj_(K_SECRET, 4)))
            st = ST_NO_MEMORY;
        else {
            for (int i = 0; i < 8; i++)
                o->v[i] = (BYTE)(a->key[i] ^ b->key[i]);
            *ps = o;
        }
    }
    lend(&l, st);
    lnew(&l, o);
    lsend(&l);
    return st;
}

static NTS WINAPI e_DeriveKey(void *s, const WCHAR *kdf, void *params, PUCHAR out, ULONG cb, ULONG *pcb, ULONG flags) {
    LB l;
    lstart(&l, "DeriveKey");
    NTS st = 0;
    OBJ *o = harg(&l, "s", s, K_SECRET, 0, &st);
    lkw(&l, "kdf", kdf);
    lks(&l, "params", params ? "set" : "null");
    ldata(&l, "out", out, cb);
    lkx(&l, "flags", flags);
    ULONG n = 0;
    if (o) {
        if (!pcb)
            st = ST_INVALID_PARAMETER;
        else if (!out)
            n = *pcb = 32;
        else {
            for (ULONG i = 0; i < cb; i++)
                out[i] = (BYTE)(o->v[i % 8] + i);
            n = *pcb = cb;
        }
    }
    lend(&l, st);
    if (o && !st)
        lkd(&l, "res", n);
    lsend(&l);
    return st;
}

static NTS WINAPI e_DestroySecret(void *s) {
    LB l;
    lstart(&l, "DestroySecret");
    NTS st = 0;
    OBJ *o = harg(&l, "s", s, K_SECRET, 0, &st);
    if (o)
        delobj_(o);
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_GenRandom(void *h, PUCHAR buf, ULONG cb, ULONG flags) {
    LB l;
    lstart(&l, "GenRandom");
    NTS st = 0;
    OBJ *o = harg(&l, "h", h, K_ALG, M_RNG, &st);
    ldata(&l, "buf", buf, cb);
    lkx(&l, "flags", flags);
    if (o) {
        if (cb && !buf)
            st = ST_INVALID_PARAMETER;
        else
            for (ULONG i = 0; i < cb; i++)
                buf[i] = (BYTE)(0x30 + i);
    }
    lend(&l, st);
    lsend(&l);
    return st;
}

static NTS WINAPI e_KeyDerivation(void *k, void *params, PUCHAR out, ULONG cb, ULONG *pcb, ULONG flags) {
    LB l;
    lstart(&l, "KeyDerivation");
    NTS st = 0;
    OBJ *o = harg(&l, "k", k, K_KEY, M_KDF, &st);
    lks(&l, "params", params ? "set" : "null");
    ldata(&l, "out", out, cb);
    lkx(&l, "flags", flags);
    if (o) {
        if (!out || !pcb)
            st = ST_INVALID_PARAMETER;
        else {
            for (ULONG i = 0; i < cb; i++)
                out[i] = (BYTE)(o->key[i % o->klen] ^ (BYTE)i ^ 0x33);
            *pcb = cb;
        }
    }
    lend(&l, st);
    if (o && !st)
        lkd(&l, "res", cb);
    lsend(&l);
    return st;
}

// ------------------------------------------------------------ tables

typedef struct {
    USHORT major, minor;  // BCRYPT_INTERFACE_VERSION
} IVER;
typedef struct {
    IVER v;
    void *e[13];
} TABLE;
_Static_assert(__builtin_offsetof(TABLE, e) == 8, "x64 table layout: entries at 8 + 8*i");

#define F(f) ((void *)(f))
#define COMMONP(open, gp) F(open), F(gp), F(e_SetProperty), F(e_CloseAlgorithmProvider)
#define COMMON(open) COMMONP(open, e_GetProperty)
#define COMMON_NOPROPS(open) COMMONP(open, e_GetPropertyNoProps)

// BCRYPT_CIPHER_FUNCTION_TABLE, and the Sizes and Odd variants'.
#define CIPHERT(gp)                                                                                                    \
    {{1, 0},                                                                                                           \
     {COMMONP(e_OpenCipher, gp), F(e_GenerateKey), F(e_CEncrypt), F(e_CDecrypt), F(e_ImportKey), F(e_ExportKey),      \
      F(e_DuplicateKey), F(e_DestroyKey)}}
static const TABLE cipher_t = CIPHERT(e_GetProperty);
static const TABLE cipher_sizes = CIPHERT(e_GetPropertySizes);
static const TABLE cipher_odd = CIPHERT(e_GetPropertyOdd);
// BCRYPT_HASH_FUNCTION_TABLE at 2.0, 1.0 (nine entries and two extra
// words), 0.0, the failing open, and NoProps's.
#define HASH5 F(e_CreateHash), F(e_HashData), F(e_FinishHash), F(e_DuplicateHash), F(e_DestroyHash)
#define HASH9(open) COMMON(open), HASH5
static const TABLE hash_t2 = {{2, 0}, {HASH9(e_OpenHash), F(e_CreateMultiHash), F(e_ProcessMultiOperations)}};
static const TABLE hash_t1 = {{1, 0}, {HASH9(e_OpenHash), F(e_V1Extra1), F(e_V1Extra2)}};
static const TABLE hash_t0 = {{0, 0}, {HASH9(e_OpenHash), F(e_CreateMultiHash), F(e_ProcessMultiOperations)}};
static const TABLE hash_fail = {{2, 0}, {HASH9(e_OpenHashFail), F(e_CreateMultiHash), F(e_ProcessMultiOperations)}};
// The 2.0 table with the variants' GetProperty (NoProps, Multi, Keyed,
// Sizes, Odd).
#define HASHT2(gp) {{2, 0}, {COMMONP(e_OpenHash, gp), HASH5, F(e_CreateMultiHash), F(e_ProcessMultiOperations)}}
static const TABLE hash_noprops = HASHT2(e_GetPropertyNoProps);
static const TABLE hash_multi = HASHT2(e_GetPropertyMulti);
static const TABLE hash_keyed = HASHT2(e_GetPropertyKeyed);
static const TABLE hash_sizes = HASHT2(e_GetPropertySizes);
static const TABLE hash_odd = HASHT2(e_GetPropertyOdd);
// BCRYPT_ASYMMETRIC_ENCRYPTION_FUNCTION_TABLE, and the NoProps and
// Strength variants'.
#define ASYMT(gp)                                                                                                      \
    {{1, 0},                                                                                                           \
     {COMMONP(e_OpenAsym, gp), F(e_GenerateKeyPair), F(e_FinalizeKeyPair), F(e_AEncrypt), F(e_ADecrypt),              \
      F(e_ImportKeyPair), F(e_ExportKey), F(e_DestroyKey), F(e_SignHash), F(e_VerifySignature)}}
static const TABLE asym_t = ASYMT(e_GetProperty);
static const TABLE asym_noprops = ASYMT(e_GetPropertyNoProps);
static const TABLE asym_strength = ASYMT(e_GetPropertyStrength);
// BCRYPT_SECRET_AGREEMENT_FUNCTION_TABLE
static const TABLE agree_t = {{1, 0},
                              {COMMON(e_OpenAgree), F(e_SecretAgreement), F(e_DeriveKey), F(e_DestroySecret),
                               F(e_GenerateKeyPair), F(e_FinalizeKeyPair), F(e_ImportKeyPair), F(e_ExportKey),
                               F(e_DestroyKey)}};
// BCRYPT_SIGNATURE_FUNCTION_TABLE
static const TABLE sign_t = {{1, 0},
                             {COMMON(e_OpenSign), F(e_GenerateKeyPair), F(e_FinalizeKeyPair), F(e_SignHash),
                              F(e_VerifySignature), F(e_ImportKeyPair), F(e_ExportKey), F(e_DestroyKey)}};
// BCRYPT_RNG_FUNCTION_TABLE
static const TABLE rng_t = {{1, 0}, {COMMON(e_OpenRng), F(e_GenRandom)}};
// BCRYPT_KEY_DERIVATION_FUNCTION_TABLE
static const TABLE kdf_t = {{1, 0},
                            {COMMON(e_OpenKdf), F(e_GenerateKey), F(e_DestroyKey), F(e_KeyDerivation), F(e_ExportKey),
                             F(e_ImportKey), F(e_DuplicateKey)}};

// ------------------------------------------------------------ Get*Interface

enum {
    V_FULL,
    V_V1,
    V_V0,
    V_FAIL,
    V_NOTABLE,
    V_NULLTABLE,
    V_NOPROPS,
    V_MULTI,
    V_KEYED,
    V_STRENGTH,
    V_SIZES,
    V_ODD,
    V_ENUM,
    V_OTHER
};

static int variant_(const WCHAR *p) {
    static const WCHAR *const names[] = {
        L"Minwine Router Provider",          L"Minwine Router Provider V1",
        L"Minwine Router Provider V0",       L"Minwine Router Provider Fail",
        L"Minwine Router Provider NoTable",  L"Minwine Router Provider NullTable",
        L"Minwine Router Provider NoProps",  L"Minwine Router Provider Multi",
        L"Minwine Router Provider Keyed",    L"Minwine Router Provider Strength",
        L"Minwine Router Provider Sizes",    L"Minwine Router Provider Odd",
        L"Minwine Router Provider Enum"};
    if (!p)
        return V_OTHER;
    for (int i = 0; i < (int)(sizeof names / sizeof names[0]); i++)
        if (wieq(p, names[i]))
            return i;
    return V_OTHER;
}

static NTS getif_(const char *name, ULONG iface, const WCHAR *prov, const WCHAR *alg, void **pp, ULONG flags) {
    LB l;
    lstart(&l, name);
    lkw(&l, "prov", prov);
    if (iface != 6)
        lkw(&l, "alg", alg);
    lkx(&l, "flags", flags);
    int v = variant_(prov);
    NTS st = 0;
    const TABLE *t = 0;
    if (!pp)
        st = ST_INVALID_PARAMETER;
    else if (iface != 6 && (!alg || !algok_(iface, alg, v == V_ENUM)))
        st = ST_NOT_FOUND;
    else if (v == V_NOTABLE)
        st = ST_NO_SUCH_DEVICE;
    else if (v == V_NULLTABLE)
        *pp = 0;
    else {
        static const TABLE *const tables[8] = {0, &cipher_t, &hash_t2, &asym_t, &agree_t, &sign_t, &rng_t, &kdf_t};
        t = tables[iface];
        if (iface == 2)
            t = v == V_V1        ? &hash_t1
                : v == V_V0      ? &hash_t0
                : v == V_FAIL    ? &hash_fail
                : v == V_NOPROPS ? &hash_noprops
                : v == V_MULTI   ? &hash_multi
                : v == V_KEYED   ? &hash_keyed
                : v == V_SIZES   ? &hash_sizes
                : v == V_ODD     ? &hash_odd
                                 : &hash_t2;
        else if (iface == 3 && v == V_NOPROPS)
            t = &asym_noprops;
        else if (iface == 3 && v == V_STRENGTH)
            t = &asym_strength;
        else if (iface == 1 && v == V_SIZES)
            t = &cipher_sizes;
        else if (iface == 1 && v == V_ODD)
            t = &cipher_odd;
        *pp = (void *)t;
    }
    lend(&l, st);
    if (!st && t) {
        ls(&l, " v=");
        ld(&l, t->v.major);
        lc(&l, '.');
        ld(&l, t->v.minor);
    } else if (!st) {
        ls(&l, " table=null");
    }
    lsend(&l);
    return st;
}

__declspec(dllexport) NTS WINAPI GetCipherInterface(const WCHAR *prov, const WCHAR *alg, void **pp, ULONG flags) {
    return getif_("GetCipherInterface", 1, prov, alg, pp, flags);
}
__declspec(dllexport) NTS WINAPI GetHashInterface(const WCHAR *prov, const WCHAR *alg, void **pp, ULONG flags) {
    return getif_("GetHashInterface", 2, prov, alg, pp, flags);
}
__declspec(dllexport) NTS WINAPI GetAsymmetricEncryptionInterface(const WCHAR *prov, const WCHAR *alg, void **pp,
                                                                  ULONG flags) {
    return getif_("GetAsymmetricEncryptionInterface", 3, prov, alg, pp, flags);
}
__declspec(dllexport) NTS WINAPI GetSecretAgreementInterface(const WCHAR *prov, const WCHAR *alg, void **pp,
                                                             ULONG flags) {
    return getif_("GetSecretAgreementInterface", 4, prov, alg, pp, flags);
}
__declspec(dllexport) NTS WINAPI GetSignatureInterface(const WCHAR *prov, const WCHAR *alg, void **pp, ULONG flags) {
    return getif_("GetSignatureInterface", 5, prov, alg, pp, flags);
}
__declspec(dllexport) NTS WINAPI GetRngInterface(const WCHAR *prov, void **pp, ULONG flags) {
    return getif_("GetRngInterface", 6, prov, 0, pp, flags);
}
__declspec(dllexport) NTS WINAPI GetKeyDerivationInterface(const WCHAR *prov, const WCHAR *alg, void **pp,
                                                           ULONG flags) {
    return getif_("GetKeyDerivationInterface", 7, prov, alg, pp, flags);
}

/// The number of the live object whose pointer equals `h`, else 0.
__declspec(dllexport) ULONG WINAPI MinwineTestProvId(void *h) {
    OBJ *o = find_(h);
    return o ? o->num : 0;
}

// ------------------------------------------------------------ entry

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    LB l;
    if (reason == DLL_PROCESS_ATTACH) {
        InitializeCriticalSection(&cs_);
        DisableThreadLibraryCalls(instance);
        HMODULE exe = GetModuleHandleW(0);
        sink_ = (sink_fn)(void *)GetProcAddress(exe, "MinwineRouterSink");
        base_fn b = (base_fn)(void *)GetProcAddress(exe, "MinwineRouterBase");
        if (b)
            base_ = b(&basesz_);
        lstart(&l, "DllMain attach");
        lks(&l, "reserved", reserved ? "set" : "null");
        lsend(&l);
    } else if (reason == DLL_PROCESS_DETACH) {
        ULONG n = 0;
        EnterCriticalSection(&cs_);
        for (unsigned i = 0; i < sizeof live_ / sizeof live_[0]; i++)
            n += live_[i] != 0;
        LeaveCriticalSection(&cs_);
        lstart(&l, "DllMain detach");
        lks(&l, "reserved", reserved ? "set" : "null");
        lkd(&l, "live", n);
        lsend(&l);
    }
    return TRUE;
}
