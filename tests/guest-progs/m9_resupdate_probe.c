// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 41 slice 1 (D666 items 4 and 7): an observation-only probe of
// BeginUpdateResourceW/A, UpdateResourceW/A and EndUpdateResourceW/A on
// native Windows (run r1) and under minwine for comparison. No verdict and
// no golden: every line is "observe resupdate-<key> <values...>" and the
// program exits 0. Flags, offsets, RVAs, checksums and LANGIDs print in
// hex, counts and sizes in decimal, text with spaces and non-printables as
// \uXXXX. No handle or pointer value prints ("ok" or "null"); paths do not
// print.
//
// The functions are resolved at run time ("observe missing <name>"; a
// missing one returns 0). The probe works in "m9_resupdate_probe.tmp" under
// the current directory, which it creates and removes. Each case writes a
// fresh DLL with tests/fixtures/task41/pe_writer.h (ImageBase 0x180000000;
// r1 wrote 0x520000000 with relocations stripped, which 26100 would not
// load: since probe r2 (D667 item 7) the image is relocatable and the
// "loaded" case runs; the headers, so every file's size-independent hashes
// and checksums, differ from r1's):
//   base:     .rdata (with the relocation directory), .rsrc (last)
//   norsrc:   .rdata only
//   mid:      .rdata, .rsrc, .data (.rsrc before another section)
//   cert:     base + a WIN_CERTIFICATE appended (data directory 4) and a
//             valid nonzero CheckSum
//   checksum: base + a valid nonzero CheckSum, no certificate
// with the resources 10/1/0409 "rc1-0409", 10/1/0410 "rc1-0410",
// 10/2/0409 "rc2-0409", 10/"NAMED"/0409 "named-0409", "ZETA"/"ALPHA"/0409
// "zeta-alpha", "ZETA"/7/0409 "zeta-7", and RT_STRING 6/1/0409 (string 1
// "base string").
//
// Lines per case <key>:
//   observe resupdate-<key>-before size=<n> fnv=<hex> checksum=<hex> checksum-valid=<yes|no> secdir=<off>,<size>
//   observe resupdate-<key>-begin <ok|null> <error>          (BeginUpdateResource; -begin2 for a second handle)
//   observe resupdate-<key>-update-<label> <ret> <error>     (UpdateResource)
//   observe resupdate-<key>-end[-<n>] <ret> <error>          (EndUpdateResource)
//   observe resupdate-<key>-<step> <value> <error>           (case-specific steps: load, free, attrs, ...)
// then the file after the commit, parsed by the probe:
//   observe resupdate-<key>-file read=<error> size=<n> fnv=<hex> pe=<1|0|-1> nsec=<n> sizeofimage=<hex>
//       sizeofheaders=<hex> checksum=<hex> checksum-valid=<yes|no> tds=<zero|nonzero> initdata=<n> filealign=<hex>
//   observe resupdate-<key>-sec-<i> name=<text> vsize=<n> rva=<hex> rawsize=<n> raw=<hex> chars=<hex> fnv=<hex of raw data>
//   observe resupdate-<key>-dirs res=<rva>,<size> sec=<off>,<size> cert-in-file=<yes|no> cert=<len>,<rev hex>,<type hex> certfnv=<hex> nonzero-dirs=<i,...>
//   observe resupdate-<key>-tables <off>:<level>:<named>/<ids> ...    (directory tables in walk order, offsets from the directory start)
//   observe resupdate-<key>-res-<n> <type>/<name>/<lang> entry=<off> dataent=<off> data=+<off>|rva:<rva> size=<n> cp=<n> text=<text>|hex:<16 bytes>
//   observe resupdate-<key>-leaves <n>|bad
//   observe resupdate-<key>-find load=<ok|-error> <query>:<text>|-<error> ...
//     (LoadLibraryExW LOAD_LIBRARY_AS_DATAFILE and FindResourceExW; type
//     and name print as decimal IDs or "quoted" names)
//   observe resupdate-discard-unchanged <yes|no>
//   observe resupdate-<key>-cleanup <ret> <error>
//
// Cases: add (a type, a name and a language), replace (bigger, smaller,
// the same key twice), delete (NULL data; a whole type's names; an absent
// key; non-NULL data of size 0), deleteall (bDeleteExistingResources with
// one new resource), deleteall-empty (and nothing added), names (mixed
// case strings, "#123", "#77"/"#5", lower case), ansi (the A functions),
// discard (fDiscard TRUE), norsrc, mid, mid-big (a 6000-byte resource
// that grows .rsrc past its section), cert, checksum, loaded (LoadLibraryW
// held across the update), loaded-datafile (LoadLibraryExW AS_DATAFILE
// held), readonly, missing, nullpath, nonpe, truncated (0x700 bytes),
// truncated-hdr (0x100 bytes), twohandles, empty (0 bytes), badhandle.

#include "m9probe.h"
#include "../fixtures/task41/pe_writer.h"

typedef HANDLE(WINAPI *beginw_fn)(LPCWSTR, BOOL);
typedef HANDLE(WINAPI *begina_fn)(LPCSTR, BOOL);
typedef BOOL(WINAPI *updatew_fn)(HANDLE, LPCWSTR, LPCWSTR, WORD, LPVOID, DWORD);
typedef BOOL(WINAPI *updatea_fn)(HANDLE, LPCSTR, LPCSTR, WORD, LPVOID, DWORD);
typedef BOOL(WINAPI *endw_fn)(HANDLE, BOOL);

static beginw_fn BeginW;
static begina_fn BeginA;
static updatew_fn UpdateW;
static updatea_fn UpdateA;
static endw_fn EndW, EndA;

static WCHAR workdir[MAX_PATH];
static WCHAR cur_path[MAX_PATH];
static char cur_patha[MAX_PATH * 2];

// ------------------------------------------------------------ text

static void put_w(const WCHAR *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    if (n == 0)
        out("(empty)");
    for (unsigned i = 0; i < n; i++) {
        WCHAR c = s[i];
        if (c > 0x20 && c < 0x7f && c != '"') {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            char t[6] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15]};
            out_n(t, 6);
        }
    }
}

/// Bytes: as text if all printable ASCII, else "hex:" and up to 16 bytes.
static void put_text(const unsigned char *p, unsigned n) {
    int printable = n > 0;
    for (unsigned i = 0; i < n; i++)
        if (p[i] < 0x20 || p[i] > 0x7e)
            printable = 0;
    if (!printable) {
        out("hex:");
        if (!n)
            out("-");
        put_hexbytes(p, n < 16 ? n : 16);
        return;
    }
    static const char d[] = "0123456789abcdef";
    for (unsigned i = 0; i < n && i < 48; i++) {
        unsigned char c = p[i];
        if (c > 0x20 && c < 0x7f)
            out_n((const char *)&c, 1);
        else {
            char t[6] = {'\\', 'u', '0', '0', d[c >> 4], d[c & 15]};
            out_n(t, 6);
        }
    }
}

static const char *kk(const char *a, const char *b) {
    static char buf[4][96];
    static unsigned next;
    char *k = buf[next++ & 3];
    unsigned n = 0;
    for (const char *s = a; *s && n < 90; s++)
        k[n++] = *s;
    if (b && *b) {
        k[n++] = '-';
        for (const char *s = b; *s && n < 94; s++)
            k[n++] = *s;
    }
    k[n] = 0;
    return k;
}

// ------------------------------------------------------------ files

static unsigned char *fbuf_;
static unsigned fbuf_len_;
static unsigned fbuf_cap_;

static DWORD read_whole(const WCHAR *path) {
    fbuf_len_ = 0;
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING,
                           0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return GetLastError();
    LARGE_INTEGER sz;
    if (!GetFileSizeEx(f, &sz) || sz.QuadPart > (16ll << 20)) {
        DWORD e = GetLastError();
        CloseHandle(f);
        return e ? e : 8;
    }
    if ((unsigned)sz.QuadPart + 16 > fbuf_cap_) {
        if (fbuf_)
            VirtualFree(fbuf_, 0, MEM_RELEASE);
        fbuf_cap_ = (unsigned)sz.QuadPart + 0x10000;
        fbuf_ = (unsigned char *)VirtualAlloc(0, fbuf_cap_, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if (!fbuf_) {
            fbuf_cap_ = 0;
            CloseHandle(f);
            return GetLastError();
        }
    }
    DWORD got = 0;
    BOOL ok = sz.QuadPart == 0 || ReadFile(f, fbuf_, (DWORD)sz.QuadPart, &got, 0);
    DWORD e = GetLastError();
    CloseHandle(f);
    if (!ok)
        return e;
    fbuf_len_ = got;
    return 0;
}

static DWORD write_file(const WCHAR *path, const void *data, unsigned n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return GetLastError();
    DWORD w = 0;
    BOOL ok = n == 0 || (WriteFile(f, data, n, &w, 0) && w == n);
    DWORD e = GetLastError();
    CloseHandle(f);
    return ok ? 0 : e;
}

static void set_path(const char *key) {
    WCHAR *p = wput(cur_path, workdir);
    p = wput(p, L"\\");
    while (*key)
        *p++ = (WCHAR)*key++;
    wput(p, L".dll");
    WideCharToMultiByte(CP_ACP, 0, cur_path, -1, cur_patha, sizeof cur_patha, 0, 0);
}

// ------------------------------------------------------------ the inputs

static unsigned char str_block[64];
static unsigned str_block_n;
static pw_res base_res[8];

static void base_init(void) {
    static const char *const s = "base string";
    unsigned at = 0;
    pw16(str_block, at, 0); /* id 0 empty */
    at += 2;
    unsigned n = 0;
    while (s[n])
        n++;
    pw16(str_block, at, n);
    for (unsigned i = 0; i < n; i++)
        pw16(str_block, at + 2 + 2 * i, (unsigned char)s[i]);
    at += 2 + 2 * n;
    for (unsigned i = 2; i < 16; i++, at += 2)
        pw16(str_block, at, 0);
    str_block_n = at;
    static const pw_res r[7] = {
        {0, 10, 0, 1, 0x409, "rc1-0409", 8},
        {0, 10, 0, 1, 0x410, "rc1-0410", 8},
        {0, 10, 0, 2, 0x409, "rc2-0409", 8},
        {0, 10, L"NAMED", 0, 0x409, "named-0409", 10},
        {L"ZETA", 0, L"ALPHA", 0, 0x409, "zeta-alpha", 10},
        {L"ZETA", 0, 0, 7, 0x409, "zeta-7", 6},
        {0, 6, 0, 1, 0x409, 0, 0},
    };
    for (unsigned i = 0; i < 7; i++) {
        base_res[i].type_s = r[i].type_s;
        base_res[i].type_id = r[i].type_id;
        base_res[i].name_s = r[i].name_s;
        base_res[i].name_id = r[i].name_id;
        base_res[i].lang = r[i].lang;
        base_res[i].data = r[i].data;
        base_res[i].size = r[i].size;
    }
    base_res[6].data = str_block;
    base_res[6].size = str_block_n;
}

static unsigned file_fnv(const unsigned char *p, unsigned n) {
    return (unsigned)fnv(p, n);
}

/// Write the input file for `key` (pe_writer flags) and print "before".
static int prepare(const char *key, unsigned flags) {
    set_path(key);
    if (!pw_build(flags, 0x180000000ull, base_res, 7)) {
        obs_s("resupdate", kk(key, "build"), "failed");
        return 0;
    }
    DWORD e = write_file(cur_path, pw_file, pw_len);
    head("resupdate", kk(key, "before"));
    if (e) {
        out("write=");
        out(num(e));
        out("\n");
        return 0;
    }
    unsigned cks = pr32(pw_file, PW_OPT + 64);
    out("size=");
    out(num(pw_len));
    out(" fnv=");
    out(numx(file_fnv(pw_file, pw_len)));
    out(" checksum=");
    out(numx(cks));
    out(" checksum-valid=");
    out(cks == pw_checksum(pw_file, pw_len, PW_OPT + 64) ? "yes" : "no");
    out(" secdir=");
    out(numx(pr32(pw_file, PW_OPT + 112 + 32)));
    out(",");
    out(num(pr32(pw_file, PW_OPT + 112 + 36)));
    out("\n");
    return 1;
}

// ------------------------------------------------------------ the calls

static HANDLE begin_w(const char *key, const char *step, const WCHAR *path, BOOL del) {
    HANDLE h = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        h = BeginW(path, del);
    } __except (exc = GetExceptionCode(), 1) {
    }
    DWORD e = GetLastError();
    head("resupdate", kk(key, step));
    if (exc) {
        out("exc:");
        out(numx(exc));
        out("\n");
        return 0;
    }
    out(h ? "ok " : "null ");
    out(num(e));
    out("\n");
    return h;
}

static void update_w(const char *key, const char *label, HANDLE h, const WCHAR *type, const WCHAR *name, WORD lang,
                     const void *data, DWORD n) {
    BOOL r = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        r = UpdateW(h, type, name, lang, (void *)data, n);
    } __except (exc = GetExceptionCode(), 1) {
    }
    DWORD e = GetLastError();
    head("resupdate", kk(kk(key, "update"), label));
    if (exc) {
        out("exc:");
        out(numx(exc));
    } else {
        out(num(r));
        out(" ");
        out(num(e));
    }
    out("\n");
}

static void end_w(const char *key, const char *step, HANDLE h, BOOL discard, int ansi) {
    BOOL r = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        r = ansi ? EndA(h, discard) : EndW(h, discard);
    } __except (exc = GetExceptionCode(), 1) {
    }
    DWORD e = GetLastError();
    head("resupdate", kk(key, step));
    if (exc) {
        out("exc:");
        out(numx(exc));
    } else {
        out(num(r));
        out(" ");
        out(num(e));
    }
    out("\n");
}

// ------------------------------------------------------------ the report

typedef struct {
    const char *key;
    unsigned resrva;
    unsigned n;
} walk_ctx;

static void put_key(const pr_key *k) {
    if (!k->named) {
        out(num(k->id));
        return;
    }
    WCHAR t[64];
    unsigned n = k->n < 64 ? k->n : 64;
    for (unsigned i = 0; i < n; i++)
        t[i] = (WCHAR)pr16(k->s, 2 * i);
    out("\"");
    put_w(t, n);
    out("\"");
}

static void report_leaf(void *ctx, const pr_key k[3], unsigned eo, unsigned doff, unsigned rva, unsigned size,
                        unsigned cp) {
    walk_ctx *w = (walk_ctx *)ctx;
    if (w->n >= 40) {
        w->n++;
        return;
    }
    head("resupdate", kk(kk(w->key, "res"), num(w->n)));
    w->n++;
    put_key(&k[0]);
    out("/");
    put_key(&k[1]);
    out("/");
    if (k[2].named)
        put_key(&k[2]);
    else
        out(numx(k[2].id));
    out(" entry=");
    out(numx(eo));
    out(" dataent=");
    out(numx(doff));
    out(" data=");
    if (rva >= w->resrva) {
        out("+");
        out(numx(rva - w->resrva));
    } else {
        out("rva:");
        out(numx(rva));
    }
    out(" size=");
    out(num(size));
    out(" cp=");
    out(num(cp));
    out(" text=");
    pr_pe p;
    pr_open(&p, fbuf_, fbuf_len_);
    unsigned o = pr_off(&p, rva, size);
    if (o == ~0u)
        out("(outside)");
    else
        put_text(fbuf_ + o, size);
    out("\n");
}

static unsigned tables_n;
static void report_dir(void *ctx, unsigned level, unsigned off, unsigned named, unsigned ids) {
    (void)ctx;
    if (tables_n >= 40)
        return;
    if (tables_n++)
        out(" ");
    out(numx(off));
    out(":");
    out(num(level));
    out(":");
    out(num(named));
    out("/");
    out(num(ids));
}

typedef struct {
    const WCHAR *type_s;
    unsigned type_id;
    const WCHAR *name_s;
    unsigned name_id;
    unsigned lang;
} query;

static const query Q[] = {
    {0, 10, 0, 1, 0x409},          {0, 10, 0, 1, 0x410},           {0, 10, 0, 1, 0x407},
    {0, 10, 0, 1, 0},              {0, 10, 0, 2, 0x409},           {0, 10, 0, 3, 0x409},
    {0, 10, L"NAMED", 0, 0x409},   {L"ZETA", 0, L"ALPHA", 0, 0x409}, {L"ZETA", 0, 0, 7, 0x409},
    {L"NEWTYPE", 0, 0, 1, 0x409},  {0, 10, 0, 123, 0x409},         {L"MIXED", 0, L"NAME", 0, 0x409},
    {L"MiXed", 0, L"NaMe", 0, 0x409}, {0, 77, 0, 5, 0x409},        {L"ANSITYPE", 0, L"ANSINAME", 0, 0x409},
    {0, 10, 0, 5, 0x409},          {0, 10, 0, 6, 0x409},           {0, 10, L"LOWER", 0, 0x409},
    {0, 10, 0, 9, 0x409},          {0, 6, 0, 1, 0x409},
};
#define NQ (sizeof Q / sizeof Q[0])

static void put_query(const query *q) {
    if (q->type_s) {
        out("\"");
        put_w(q->type_s, wlen(q->type_s));
        out("\"");
    } else
        out(num(q->type_id));
    out("/");
    if (q->name_s) {
        out("\"");
        put_w(q->name_s, wlen(q->name_s));
        out("\"");
    } else
        out(num(q->name_id));
    out("/");
    out(numx(q->lang));
}

static void report_find(const char *key, const WCHAR *path) {
    head("resupdate", kk(key, "find"));
    SetLastError(0);
    HMODULE m = LoadLibraryExW(path, 0, LOAD_LIBRARY_AS_DATAFILE);
    if (!m) {
        out("load=-");
        out(num(GetLastError()));
        out("\n");
        return;
    }
    out("load=ok");
    for (unsigned i = 0; i < NQ; i++) {
        out(" ");
        put_query(&Q[i]);
        out(":");
        const WCHAR *t = Q[i].type_s ? Q[i].type_s : MAKEINTRESOURCEW(Q[i].type_id);
        const WCHAR *n = Q[i].name_s ? Q[i].name_s : MAKEINTRESOURCEW(Q[i].name_id);
        SetLastError(0);
        HRSRC r = FindResourceExW(m, t, n, (WORD)Q[i].lang);
        if (!r) {
            out("-");
            out(num(GetLastError()));
            continue;
        }
        DWORD sz = SizeofResource(m, r);
        const unsigned char *d = (const unsigned char *)LockResource(LoadResource(m, r));
        if (!d)
            out("nodata");
        else
            put_text(d, sz);
    }
    out("\n");
    FreeLibrary(m);
}

static void report(const char *key, const WCHAR *path) {
    DWORD e = read_whole(path);
    head("resupdate", kk(key, "file"));
    out("read=");
    out(num(e));
    if (e) {
        out("\n");
        return;
    }
    pr_pe p;
    pr_open(&p, fbuf_, fbuf_len_);
    out(" size=");
    out(num(fbuf_len_));
    out(" fnv=");
    out(numx(file_fnv(fbuf_, fbuf_len_)));
    out(" pe=");
    out(num(p.ok));
    if (p.ok != 1) {
        out("\n");
        return;
    }
    unsigned cks = pr32(fbuf_, p.opt + 64);
    out(" nsec=");
    out(num(p.nsec));
    out(" sizeofimage=");
    out(numx(pr32(fbuf_, p.opt + 56)));
    out(" sizeofheaders=");
    out(numx(pr32(fbuf_, p.opt + 60)));
    out(" checksum=");
    out(numx(cks));
    out(" checksum-valid=");
    out(cks == pw_checksum(fbuf_, fbuf_len_, p.opt + 64) ? "yes" : "no");
    out(" tds=");
    out(pr32(fbuf_, p.nt + 8) ? "nonzero" : "zero");
    out(" initdata=");
    out(num(pr32(fbuf_, p.opt + 8)));
    out(" filealign=");
    out(numx(pr32(fbuf_, p.opt + 36)));
    out("\n");
    for (unsigned i = 0; i < p.nsec && i < 16; i++) {
        unsigned s = p.sec + 40 * i;
        head("resupdate", kk(kk(key, "sec"), num(i)));
        out("name=");
        put_text(fbuf_ + s, fbuf_[s + 7] ? 8 : slen_((const char *)fbuf_ + s));
        unsigned rs = pr32(fbuf_, s + 16), ro = pr32(fbuf_, s + 20);
        out(" vsize=");
        out(num(pr32(fbuf_, s + 8)));
        out(" rva=");
        out(numx(pr32(fbuf_, s + 12)));
        out(" rawsize=");
        out(num(rs));
        out(" raw=");
        out(numx(ro));
        out(" chars=");
        out(numx(pr32(fbuf_, s + 36)));
        out(" fnv=");
        if (ro <= fbuf_len_ && rs <= fbuf_len_ - ro)
            out(numx(file_fnv(fbuf_ + ro, rs)));
        else
            out("(outside)");
        out("\n");
    }
    unsigned rsize, rrva = pr_dir(&p, 2, &rsize), csize, coff = pr_dir(&p, 4, &csize);
    head("resupdate", kk(key, "dirs"));
    out("res=");
    out(numx(rrva));
    out(",");
    out(num(rsize));
    out(" sec=");
    out(numx(coff));
    out(",");
    out(num(csize));
    int incert = coff && csize && coff <= fbuf_len_ && csize <= fbuf_len_ - coff;
    out(" cert-in-file=");
    out(incert ? "yes" : "no");
    if (incert && csize >= 8) {
        out(" cert=");
        out(num(pr32(fbuf_, coff)));
        out(",");
        out(numx(pr16(fbuf_, coff + 4)));
        out(",");
        out(numx(pr16(fbuf_, coff + 6)));
        out(" certfnv=");
        out(numx(file_fnv(fbuf_ + coff, csize)));
    }
    out(" nonzero-dirs=");
    int any = 0;
    for (unsigned i = 0; i < p.ndirs; i++) {
        unsigned sz, v = pr_dir(&p, i, &sz);
        if (v || sz) {
            if (any++)
                out(",");
            out(num(i));
        }
    }
    if (!any)
        out("-");
    out("\n");
    walk_ctx w = {key, rrva, 0};
    head("resupdate", kk(key, "tables"));
    tables_n = 0;
    // Directory tables first (one line), then the leaves.
    int r = pr_walk(&p, 0, 0, report_dir);
    if (!tables_n)
        out("-");
    out("\n");
    r = pr_walk(&p, &w, report_leaf, 0);
    head("resupdate", kk(key, "leaves"));
    if (r < 0)
        out("bad");
    else
        out(num(r));
    out("\n");
    report_find(key, path);
}

static void cleanup(const char *key) {
    SetFileAttributesW(cur_path, FILE_ATTRIBUTE_NORMAL);
    SetLastError(0);
    BOOL d = DeleteFileW(cur_path);
    obs2("resupdate", kk(key, "cleanup"), d, GetLastError());
}

// ------------------------------------------------------------ cases

#define RC MAKEINTRESOURCEW(10)
#define ID(n) MAKEINTRESOURCEW(n)

static void case_add(void) {
    const char *k = "add";
    if (!prepare(k, 0))
        return;
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "newtype", h, L"NEWTYPE", ID(1), 0x409, "new-type", 8);
        update_w(k, "newname", h, RC, ID(3), 0x409, "new-name", 8);
        update_w(k, "newlang", h, RC, ID(1), 0x407, "new-lang", 8);
        update_w(k, "neutral", h, RC, ID(9), 0, "neutral", 7);
        end_w(k, "end", h, FALSE, 0);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_replace(void) {
    const char *k = "replace";
    if (!prepare(k, 0))
        return;
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "bigger", h, RC, ID(1), 0x409, "replaced-with-longer-data-0123456789", 36);
        update_w(k, "smaller", h, RC, ID(2), 0x409, "r", 1);
        update_w(k, "twice-1", h, L"ZETA", L"ALPHA", 0x409, "first", 5);
        update_w(k, "twice-2", h, L"ZETA", L"ALPHA", 0x409, "second", 6);
        end_w(k, "end", h, FALSE, 0);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_delete(void) {
    const char *k = "delete";
    if (!prepare(k, 0))
        return;
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "lang", h, RC, ID(1), 0x410, 0, 0);
        update_w(k, "zeta-alpha", h, L"ZETA", L"ALPHA", 0x409, 0, 0);
        update_w(k, "zeta-7", h, L"ZETA", ID(7), 0x409, 0, 0);
        update_w(k, "absent", h, RC, ID(99), 0x409, 0, 0);
        update_w(k, "size0", h, RC, ID(2), 0x409, "x", 0);
        update_w(k, "null-size4", h, RC, L"NAMED", 0x409, 0, 4);
        end_w(k, "end", h, FALSE, 0);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_deleteall(int add) {
    const char *k = add ? "deleteall" : "deleteall-empty";
    if (!prepare(k, 0))
        return;
    HANDLE h = begin_w(k, "begin", cur_path, TRUE);
    if (h) {
        if (add)
            update_w(k, "only", h, RC, ID(1), 0x409, "only", 4);
        end_w(k, "end", h, FALSE, 0);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_names(void) {
    const char *k = "names";
    if (!prepare(k, 0))
        return;
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "mixed", h, L"MiXed", L"NaMe", 0x409, "mixed-case", 10);
        update_w(k, "hash123", h, RC, L"#123", 0x409, "hash-123", 8);
        update_w(k, "hash77-5", h, L"#77", L"#5", 0x409, "hash-77-5", 9);
        update_w(k, "lower", h, RC, L"lower", 0x409, "lower-name", 10);
        update_w(k, "named-lower", h, RC, L"named", 0x409, "named-lower", 11);
        end_w(k, "end", h, FALSE, 0);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_ansi(void) {
    const char *k = "ansi";
    if (!prepare(k, 0))
        return;
    HANDLE h = 0;
    DWORD exc = 0;
    SetLastError(0);
    __try {
        h = BeginA(cur_patha, FALSE);
    } __except (exc = GetExceptionCode(), 1) {
    }
    DWORD e = GetLastError();
    head("resupdate", kk(k, "begin"));
    out(exc ? "exc " : h ? "ok " : "null ");
    out(num(exc ? exc : e));
    out("\n");
    if (h) {
        static const struct {
            const char *label, *type, *name, *data;
        } U[3] = {
            {"ansitype", "AnsiType", "ansiname", "ansi-data"},
            {"hash", "#10", "#5", "ansi-hash"},
            {"rcdata", (const char *)10, "#6", "ansi-id"},
        };
        for (unsigned i = 0; i < 3; i++) {
            BOOL r = 0;
            SetLastError(0);
            __try {
                r = UpdateA(h, U[i].type, U[i].name, 0x409, (void *)U[i].data, slen_(U[i].data));
            } __except (exc = GetExceptionCode(), 1) {
            }
            obs2("resupdate", kk(kk(k, "update"), U[i].label), r, GetLastError());
        }
        end_w(k, "end", h, FALSE, 1);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_discard(void) {
    const char *k = "discard";
    if (!prepare(k, 0))
        return;
    unsigned before = file_fnv(pw_file, pw_len), blen = pw_len;
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "add", h, RC, ID(5), 0x409, "discarded", 9);
        update_w(k, "delete", h, RC, ID(1), 0x409, 0, 0);
        end_w(k, "end", h, TRUE, 0);
    }
    DWORD e = read_whole(cur_path);
    head("resupdate", "discard-unchanged");
    if (e) {
        out("read=");
        out(num(e));
    } else
        out(fbuf_len_ == blen && file_fnv(fbuf_, fbuf_len_) == before ? "yes" : "no");
    out("\n");
    report(k, cur_path);
    cleanup(k);
}

static void case_layout(const char *k, unsigned flags, unsigned big) {
    if (!prepare(k, flags))
        return;
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        if (big) {
            static unsigned char blob[6000];
            for (unsigned i = 0; i < sizeof blob; i++)
                blob[i] = (unsigned char)('a' + i % 26);
            update_w(k, "big", h, RC, ID(9), 0x409, blob, sizeof blob);
        } else {
            update_w(k, "add", h, RC, ID(9), 0x409, "added", 5);
        }
        end_w(k, "end", h, FALSE, 0);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_loaded(int datafile) {
    const char *k = datafile ? "loaded-datafile" : "loaded";
    if (!prepare(k, 0))
        return;
    SetLastError(0);
    HMODULE m = datafile ? LoadLibraryExW(cur_path, 0, LOAD_LIBRARY_AS_DATAFILE) : LoadLibraryW(cur_path);
    head("resupdate", kk(k, "load"));
    out(m ? "ok " : "null ");
    out(num(GetLastError()));
    out("\n");
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "replace", h, RC, ID(1), 0x409, "while-loaded", 12);
        end_w(k, "end", h, FALSE, 0);
    }
    if (m) {
        SetLastError(0);
        HRSRC r = FindResourceExW(m, RC, ID(1), 0x409);
        head("resupdate", kk(k, "module-sees"));
        if (r) {
            const unsigned char *d = (const unsigned char *)LockResource(LoadResource(m, r));
            if (d)
                put_text(d, SizeofResource(m, r));
            else
                out("nodata");
        } else {
            out("-");
            out(num(GetLastError()));
        }
        out("\n");
        SetLastError(0);
        BOOL f = FreeLibrary(m);
        obs2("resupdate", kk(k, "free"), f, GetLastError());
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_readonly(void) {
    const char *k = "readonly";
    if (!prepare(k, 0))
        return;
    SetLastError(0);
    BOOL a = SetFileAttributesW(cur_path, FILE_ATTRIBUTE_READONLY);
    obs2("resupdate", kk(k, "attrs"), a, GetLastError());
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "add", h, RC, ID(9), 0x409, "ro", 2);
        end_w(k, "end", h, FALSE, 0);
    }
    head("resupdate", kk(k, "attrs-after"));
    out(numx(GetFileAttributesW(cur_path)));
    out("\n");
    report(k, cur_path);
    cleanup(k);
}

static void case_raw(const char *k, const void *data, unsigned n) {
    set_path(k);
    DWORD e = write_file(cur_path, data, n);
    head("resupdate", kk(k, "before"));
    out("write=");
    out(num(e));
    out(" size=");
    out(num(n));
    out(" fnv=");
    out(numx(file_fnv((const unsigned char *)data, n)));
    out("\n");
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h) {
        update_w(k, "add", h, RC, ID(9), 0x409, "added", 5);
        end_w(k, "end", h, FALSE, 0);
    }
    report(k, cur_path);
    cleanup(k);
}

static void case_missing(void) {
    const char *k = "missing";
    set_path(k);
    HANDLE h = begin_w(k, "begin", cur_path, FALSE);
    if (h)
        end_w(k, "end", h, TRUE, 0);
    head("resupdate", kk(k, "exists-after"));
    out(GetFileAttributesW(cur_path) == INVALID_FILE_ATTRIBUTES ? "no" : "yes");
    out("\n");
    cleanup(k);
    h = begin_w("nullpath", "begin", 0, FALSE);
    if (h)
        end_w("nullpath", "end", h, TRUE, 0);
    h = begin_w("dirpath", "begin", workdir, FALSE);
    if (h)
        end_w("dirpath", "end", h, TRUE, 0);
}

static void case_twohandles(void) {
    const char *k = "twohandles";
    if (!prepare(k, 0))
        return;
    HANDLE h1 = begin_w(k, "begin", cur_path, FALSE);
    HANDLE h2 = begin_w(k, "begin2", cur_path, FALSE);
    if (h1)
        update_w(k, "h1", h1, RC, ID(5), 0x409, "from-h1", 7);
    if (h2)
        update_w(k, "h2", h2, RC, ID(6), 0x409, "from-h2", 7);
    if (h1)
        end_w(k, "end-1", h1, FALSE, 0);
    if (h2)
        end_w(k, "end-2", h2, FALSE, 0);
    report(k, cur_path);
    cleanup(k);
}

static void case_badhandle(void) {
    const char *k = "badhandle";
    update_w(k, "null", 0, RC, ID(1), 0x409, "x", 1);
    update_w(k, "invalid", INVALID_HANDLE_VALUE, RC, ID(1), 0x409, "x", 1);
    end_w(k, "end-null", 0, FALSE, 0);
    end_w(k, "end-invalid", INVALID_HANDLE_VALUE, FALSE, 0);
    end_w(k, "end-null-discard", 0, TRUE, 0);
}

static void family_resupdate(void) {
    base_init();
    case_add();
    case_replace();
    case_delete();
    case_deleteall(1);
    case_deleteall(0);
    case_names();
    case_ansi();
    case_discard();
    case_layout("norsrc", PW_NO_RSRC, 0);
    case_layout("mid", PW_DATA_AFTER, 0);
    case_layout("mid-big", PW_DATA_AFTER, 1);
    case_layout("cert", PW_CERT | PW_CHECKSUM, 0);
    case_layout("checksum", PW_CHECKSUM, 0);
    case_loaded(0);
    case_loaded(1);
    case_readonly();
    case_missing();
    static const char notpe[] = "this is not a PE file\r\n";
    case_raw("nonpe", notpe, sizeof notpe - 1);
    if (pw_build(0, 0x180000000ull, base_res, 7)) {
        // pw_file is rewritten by prepare(); copy the prefixes first.
        static unsigned char trunc[0x700];
        for (unsigned i = 0; i < sizeof trunc; i++)
            trunc[i] = pw_file[i];
        case_raw("truncated", trunc, 0x700);
        case_raw("truncated-hdr", trunc, 0x100);
    }
    case_twohandles();
    case_raw("empty", "", 0);
    case_badhandle();
}

#define K(m, t, n) ((t)(void *)resolve(m, n))

void entry(void) {
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    BeginW = K(k32, beginw_fn, "BeginUpdateResourceW");
    BeginA = K(k32, begina_fn, "BeginUpdateResourceA");
    UpdateW = K(k32, updatew_fn, "UpdateResourceW");
    UpdateA = K(k32, updatea_fn, "UpdateResourceA");
    EndW = K(k32, endw_fn, "EndUpdateResourceW");
    EndA = K(k32, endw_fn, "EndUpdateResourceA");
    unsigned n = GetCurrentDirectoryW(MAX_PATH - 40, workdir);
    if (n && workdir[n - 1] == '\\')
        workdir[--n] = 0;
    wput(workdir + n, L"\\m9_resupdate_probe.tmp");
    SetLastError(0);
    BOOL c = CreateDirectoryW(workdir, 0);
    obs2("resupdate", "workdir", c, GetLastError());
    if (fam("resupdate", family_resupdate))
        obs_s("end", 0, "ok");
    SetLastError(0);
    BOOL d = RemoveDirectoryW(workdir);
    obs2("resupdate", "workdir-removed", d, GetLastError());
    ExitProcess(0);
}
