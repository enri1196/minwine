/* Original PE32+ image writer and raw-file reader for the M9 Task 41 probes
 * (D666: m9_mui_probe, m9_resupdate_probe). Included by guest programs built
 * freestanding (no CRT: no memset/memcpy, static buffers only). The layout
 * follows the Microsoft PE/COFF specification: DOS stub header, PE
 * signature, COFF file header, PE32+ optional header with 16 data
 * directories, section table, and the resource directory of section 6.9
 * (directory tables, named entries before ID entries, each group ascending,
 * then data entries, name strings and data). No compiler-produced binary is
 * committed and no other implementation's source was used.
 *
 * Image written by pw_build():
 *   headers           file 0x000, SizeOfHeaders 0x400, FileAlignment 0x200
 *   .rdata            RVA 0x1000, file 0x400, 0x200 bytes: a marker string,
 *                     and at RVA 0x1040 the base relocation directory (one
 *                     12-byte block: page RVA 0x1000, two
 *                     IMAGE_REL_BASED_ABSOLUTE entries, which relocate
 *                     nothing); VirtualSize 0x4c
 *   .rsrc (optional)  after .rdata, the resource tree
 *   .data (optional)  after .rsrc (PW_DATA_AFTER): .rsrc is then not last
 *   certificate       (PW_CERT) one WIN_CERTIFICATE appended at the end,
 *                     data directory 4 holding its file offset and size
 *   CheckSum          (PW_CHECKSUM) the image checksum: 16-bit one's
 *                     complement sum of the file with the CheckSum field
 *                     taken as 0, folded, plus the file length
 * SectionAlignment 0x1000. No code, imports or entry point.
 *
 * The headers (probe r2, D667 item 7) are the ones the pinned toolchain
 * writes for a DLL (llvm-readobj --file-headers of
 * target/guest-progs/m9_delay_present.dll, which 26100 loads in r1's
 * delayload run): Characteristics EXECUTABLE_IMAGE|LARGE_ADDRESS_AWARE|DLL
 * (0x2022), DllCharacteristics HIGH_ENTROPY_VA|DYNAMIC_BASE|NX_COMPAT
 * (0x160), Subsystem 2, OS and subsystem version 6.0, stack and heap
 * 1 MiB reserved and 4 KiB committed, the caller's ImageBase (the probes
 * pass the toolchain's 0x180000000). Unlike that DLL, the image carries a
 * base relocation directory, so it is relocatable by its data and not only
 * by its flags.
 *
 * Why r1's image failed with 487. Run r1 wrote IMAGE_FILE_RELOCS_STRIPPED
 * (Characteristics 0x2023), DllCharacteristics 0 and an ImageBase of
 * 0x500000000 or 0x520000000, and LoadLibraryW failed with 487
 * (ERROR_INVALID_ADDRESS). 487 is the Win32 error of
 * STATUS_CONFLICTING_ADDRESSES: an image that says its relocations are
 * stripped can be mapped only at its ImageBase, and the view was not
 * placed there (the address was taken, or the system relocates every image
 * and the loader then refuses one it cannot fix up). Every other header
 * field of r1's image matches a DLL 26100 loads, and 193 (not 487) is what
 * a malformed header gives. r2 drops RELOCS_STRIPPED, sets DYNAMIC_BASE and
 * carries a relocation directory, so the image loads wherever it is
 * mapped. m9_mui_probe's "loadcheck" family loads r1's headers again beside
 * the r2 variants (PW_R1, PW_STRIPPED, PW_NORELOC) and prints the NTSTATUS,
 * so r2 confirms which of the two it was.
 */

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-function"

/* ------------------------------------------------------------ writing */

typedef struct pw_res {
    const WCHAR *type_s; /* named type, or 0 for type_id */
    unsigned type_id;
    const WCHAR *name_s; /* named name, or 0 for name_id */
    unsigned name_id;
    unsigned lang;
    const void *data;
    unsigned size;
} pw_res;

#define PW_NO_RSRC 1u
#define PW_DATA_AFTER 2u
#define PW_CERT 4u
#define PW_CHECKSUM 8u
/* Header variants for m9_mui_probe's loadcheck family only. */
#define PW_R1 16u       /* run r1's headers exactly (see above) */
#define PW_STRIPPED 32u /* r2's headers with RELOCS_STRIPPED and no relocation directory */
#define PW_NORELOC 64u  /* r2's headers with no relocation directory (as m9_delay_present.dll) */

#define PW_MAX_RES 96
#define PW_FILE_MAX (1u << 17)

static unsigned char pw_file[PW_FILE_MAX];
static unsigned pw_len;

static void pw16(unsigned char *b, unsigned p, unsigned v) {
    b[p] = (unsigned char)v;
    b[p + 1] = (unsigned char)(v >> 8);
}
static void pw32(unsigned char *b, unsigned p, unsigned v) {
    pw16(b, p, v & 0xffff);
    pw16(b, p + 2, v >> 16);
}
static unsigned pr16(const unsigned char *b, unsigned p) {
    return b[p] | (unsigned)b[p + 1] << 8;
}
static unsigned pr32(const unsigned char *b, unsigned p) {
    return pr16(b, p) | pr16(b, p + 2) << 16;
}
static unsigned pw_align(unsigned v, unsigned a) {
    return (v + a - 1) & ~(a - 1);
}

/* Order of two keys: a string sorts before an ID; strings by UTF-16 unit
 * value, IDs numerically. */
static int pw_keycmp(const WCHAR *as, unsigned ai, const WCHAR *bs, unsigned bi) {
    if (as && !bs)
        return -1;
    if (!as && bs)
        return 1;
    if (!as)
        return ai < bi ? -1 : ai > bi;
    while (*as && *as == *bs)
        as++, bs++;
    return *as < *bs ? -1 : *as > *bs;
}

static int pw_rescmp(const pw_res *a, const pw_res *b) {
    int c = pw_keycmp(a->type_s, a->type_id, b->type_s, b->type_id);
    if (!c)
        c = pw_keycmp(a->name_s, a->name_id, b->name_s, b->name_id);
    if (!c)
        c = a->lang < b->lang ? -1 : a->lang > b->lang;
    return c;
}

static unsigned pw_wlen(const WCHAR *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

/* The resource section's bytes at `o` (offset 0 = RVA `rva`). Returns its
 * length, or 0 if it would not fit in `cap`. */
static unsigned pw_tree(unsigned char *o, unsigned cap, unsigned rva, const pw_res *in, unsigned n) {
    const pw_res *r[PW_MAX_RES];
    if (n > PW_MAX_RES)
        return 0;
    for (unsigned i = 0; i < n; i++) {
        unsigned j = i;
        while (j && pw_rescmp(r[j - 1], &in[i]) > 0) {
            r[j] = r[j - 1];
            j--;
        }
        r[j] = &in[i];
    }
    /* Pass A: counts and sizes. */
    unsigned types = 0, names = 0, tnamed = 0, strbytes = 0;
    unsigned tn_named[PW_MAX_RES], tn_id[PW_MAX_RES], nl[PW_MAX_RES];
    for (unsigned k = 0; k < n; k++) {
        int newtype = k == 0 || pw_keycmp(r[k]->type_s, r[k]->type_id, r[k - 1]->type_s, r[k - 1]->type_id);
        int newname = newtype || pw_keycmp(r[k]->name_s, r[k]->name_id, r[k - 1]->name_s, r[k - 1]->name_id);
        if (newtype) {
            tn_named[types] = tn_id[types] = 0;
            if (r[k]->type_s) {
                tnamed++;
                strbytes += pw_align(2 + 2 * pw_wlen(r[k]->type_s), 4);
            }
            types++;
        }
        if (newname) {
            if (r[k]->name_s) {
                tn_named[types - 1]++;
                strbytes += pw_align(2 + 2 * pw_wlen(r[k]->name_s), 4);
            } else
                tn_id[types - 1]++;
            nl[names++] = 0;
        }
        nl[names - 1]++;
    }
    unsigned dirbytes = 16 * (1 + types + names) + 8 * (types + names + n);
    unsigned tpos = 16 + 8 * types, npos = 16 * (1 + types) + 8 * (types + names);
    unsigned dpos = dirbytes, spos = dirbytes + 16 * n, end = pw_align(spos + strbytes, 8);
    unsigned total = end;
    for (unsigned k = 0; k < n; k++)
        total = pw_align(total + r[k]->size, 8);
    if (total > cap)
        return 0;
    for (unsigned i = 0; i < total; i++)
        o[i] = 0;
    /* Pass B: write. */
    pw16(o, 12, tnamed);
    pw16(o, 14, types - tnamed);
    unsigned ti = 0, ni = 0, te = 0, ne = 0, le = 0, tdir = 0, ndir = 0;
    for (unsigned k = 0; k < n; k++) {
        int newtype = k == 0 || pw_keycmp(r[k]->type_s, r[k]->type_id, r[k - 1]->type_s, r[k - 1]->type_id);
        int newname = newtype || pw_keycmp(r[k]->name_s, r[k]->name_id, r[k - 1]->name_s, r[k - 1]->name_id);
        if (newtype) {
            tdir = tpos;
            tpos += 16 + 8 * (tn_named[ti] + tn_id[ti]);
            pw16(o, tdir + 12, tn_named[ti]);
            pw16(o, tdir + 14, tn_id[ti]);
            unsigned key = r[k]->type_id;
            if (r[k]->type_s) {
                unsigned l = pw_wlen(r[k]->type_s);
                pw16(o, spos, l);
                for (unsigned i = 0; i < l; i++)
                    pw16(o, spos + 2 + 2 * i, r[k]->type_s[i]);
                key = 0x80000000u | spos;
                spos += pw_align(2 + 2 * l, 4);
            }
            pw32(o, 16 + 8 * te, key);
            pw32(o, 20 + 8 * te, 0x80000000u | tdir);
            te++;
            ti++;
            ne = 0;
        }
        if (newname) {
            ndir = npos;
            npos += 16 + 8 * nl[ni];
            pw16(o, ndir + 14, nl[ni]);
            unsigned key = r[k]->name_id;
            if (r[k]->name_s) {
                unsigned l = pw_wlen(r[k]->name_s);
                pw16(o, spos, l);
                for (unsigned i = 0; i < l; i++)
                    pw16(o, spos + 2 + 2 * i, r[k]->name_s[i]);
                key = 0x80000000u | spos;
                spos += pw_align(2 + 2 * l, 4);
            }
            pw32(o, tdir + 16 + 8 * ne, key);
            pw32(o, tdir + 20 + 8 * ne, 0x80000000u | ndir);
            ne++;
            ni++;
            le = 0;
        }
        pw32(o, ndir + 16 + 8 * le, r[k]->lang);
        pw32(o, ndir + 20 + 8 * le, dpos);
        le++;
        pw32(o, dpos, rva + end);
        pw32(o, dpos + 4, r[k]->size);
        pw32(o, dpos + 8, 0);
        dpos += 16;
        for (unsigned i = 0; i < r[k]->size; i++)
            o[end + i] = ((const unsigned char *)r[k]->data)[i];
        end = pw_align(end + r[k]->size, 8);
    }
    return total;
}

/* The image checksum of `len` bytes with the CheckSum field at `at`. */
static unsigned pw_checksum(const unsigned char *f, unsigned len, unsigned at) {
    unsigned long long sum = 0;
    for (unsigned i = 0; i + 1 < len; i += 2) {
        if (i == at || i == at + 2)
            continue;
        sum += pr16(f, i);
        sum = (sum & 0xffff) + (sum >> 16);
    }
    if (len & 1)
        sum += f[len - 1];
    sum = (sum & 0xffff) + (sum >> 16);
    sum = (sum & 0xffff) + (sum >> 16);
    return (unsigned)sum + len;
}

#define PW_OPT 0x98u
#define PW_SECTIONS (PW_OPT + 240u)

static void pw_section(unsigned i, const char *name, unsigned vsize, unsigned rva, unsigned rawsize, unsigned raw,
                       unsigned chars) {
    unsigned s = PW_SECTIONS + 40 * i;
    for (unsigned k = 0; k < 8 && name[k]; k++)
        pw_file[s + k] = (unsigned char)name[k];
    pw32(pw_file, s + 8, vsize);
    pw32(pw_file, s + 12, rva);
    pw32(pw_file, s + 16, rawsize);
    pw32(pw_file, s + 20, raw);
    pw32(pw_file, s + 36, chars);
}

/* Build an image in pw_file; returns its length (also pw_len), 0 on
 * overflow. */
static unsigned pw_build(unsigned flags, unsigned long long image_base, const pw_res *res, unsigned n) {
    for (unsigned i = 0; i < PW_FILE_MAX; i++)
        pw_file[i] = 0;
    pw16(pw_file, 0, 0x5a4d);
    pw32(pw_file, 0x3c, 0x80);
    pw32(pw_file, 0x80, 0x4550);
    unsigned nsec = 1 + !(flags & PW_NO_RSRC) + !!(flags & PW_DATA_AFTER);
    pw16(pw_file, 0x84, 0x8664);
    pw16(pw_file, 0x86, nsec);
    pw16(pw_file, 0x94, 240);
    int r1 = (flags & PW_R1) != 0, reloc = !(flags & (PW_R1 | PW_STRIPPED | PW_NORELOC));
    /* r1: RELOCS_STRIPPED|EXECUTABLE|LARGE_ADDRESS_AWARE|DLL; r2: the same
     * without RELOCS_STRIPPED unless PW_STRIPPED asks for it. */
    pw16(pw_file, 0x96, r1 || (flags & PW_STRIPPED) ? 0x2023 : 0x2022);
    unsigned o = PW_OPT;
    pw16(pw_file, o, 0x20b);
    pw32(pw_file, o + 20, 0x1000);
    pw32(pw_file, o + 24, (unsigned)image_base);
    pw32(pw_file, o + 28, (unsigned)(image_base >> 32));
    pw32(pw_file, o + 32, 0x1000);
    pw32(pw_file, o + 36, 0x200);
    pw16(pw_file, o + 40, 6);
    pw16(pw_file, o + 48, 6);
    pw32(pw_file, o + 60, 0x400);
    pw16(pw_file, o + 68, r1 ? 3 : 2);
    pw16(pw_file, o + 70, r1 ? 0 : 0x160); /* HIGH_ENTROPY_VA|DYNAMIC_BASE|NX_COMPAT */
    pw32(pw_file, o + 72, 0x100000);
    pw32(pw_file, o + 80, 0x1000);
    pw32(pw_file, o + 88, 0x100000);
    pw32(pw_file, o + 96, 0x1000);
    pw32(pw_file, o + 108, 16);
    /* .rdata */
    static const char marker[] = "minwine task41 probe image .rdata";
    for (unsigned i = 0; marker[i]; i++)
        pw_file[0x400 + i] = (unsigned char)marker[i];
    unsigned rdata_vsize = sizeof marker;
    if (reloc) {
        /* IMAGE_BASE_RELOCATION: VirtualAddress 0x1000, SizeOfBlock 12,
         * then two entries of type IMAGE_REL_BASED_ABSOLUTE (0), which
         * the PE/COFF specification defines as padding that is skipped. */
        pw32(pw_file, 0x440, 0x1000);
        pw32(pw_file, 0x444, 12);
        pw16(pw_file, 0x448, 0);
        pw16(pw_file, 0x44a, 0);
        pw32(pw_file, o + 112 + 40, 0x1040);
        pw32(pw_file, o + 112 + 44, 12);
        rdata_vsize = 0x4c;
    }
    pw_section(0, ".rdata", rdata_vsize, 0x1000, 0x200, 0x400, 0x40000040);
    unsigned raw = 0x600, rva = 0x2000, idx = 1, init = 0x200;
    if (!(flags & PW_NO_RSRC)) {
        unsigned len = pw_tree(pw_file + raw, PW_FILE_MAX - raw - 0x1000, rva, res, n);
        if (!len)
            return 0;
        unsigned rawsize = pw_align(len, 0x200);
        pw_section(idx++, ".rsrc", len, rva, rawsize, raw, 0x40000040);
        pw32(pw_file, o + 112 + 16, rva);
        pw32(pw_file, o + 112 + 20, len);
        raw += rawsize;
        rva += pw_align(len, 0x1000);
        init += rawsize;
    }
    if (flags & PW_DATA_AFTER) {
        static const char dmark[] = "minwine task41 probe image .data";
        for (unsigned i = 0; dmark[i]; i++)
            pw_file[raw + i] = (unsigned char)dmark[i];
        pw_section(idx++, ".data", sizeof dmark, rva, 0x200, raw, 0xC0000040);
        raw += 0x200;
        rva += 0x1000;
        init += 0x200;
    }
    pw32(pw_file, o + 8, init);
    pw32(pw_file, o + 56, rva);
    unsigned len = raw;
    if (flags & PW_CERT) {
        /* WIN_CERTIFICATE: dwLength, wRevision 0x0200, wCertificateType
         * 0x0002 (PKCS_SIGNED_DATA), then bCertificate. Its content is not a
         * valid signature; only the table's presence is observed. */
        static const char cert[] = "m9 probe cert..";
        unsigned clen = 8 + sizeof cert;
        pw32(pw_file, len, clen);
        pw16(pw_file, len + 4, 0x0200);
        pw16(pw_file, len + 6, 0x0002);
        for (unsigned i = 0; i < sizeof cert; i++)
            pw_file[len + 8 + i] = (unsigned char)cert[i];
        pw32(pw_file, o + 112 + 32, len);
        pw32(pw_file, o + 112 + 36, clen);
        len += pw_align(clen, 8);
    }
    if (flags & PW_CHECKSUM)
        pw32(pw_file, o + 64, pw_checksum(pw_file, len, o + 64));
    pw_len = len;
    return len;
}

/* ------------------------------------------------------------ reading */

/* A raw PE32+ file: headers checked against its length. */
typedef struct pr_pe {
    const unsigned char *f;
    unsigned len;
    unsigned nt, opt, nsec, sec, ndirs;
    int ok; /* 1 PE32+, 0 not a PE, -1 truncated or bad */
} pr_pe;

static int pr_open(pr_pe *p, const unsigned char *f, unsigned len) {
    p->f = f;
    p->len = len;
    p->ok = 0;
    p->nt = p->opt = p->nsec = p->sec = p->ndirs = 0;
    if (len < 0x40 || pr16(f, 0) != 0x5a4d)
        return 0;
    unsigned nt = pr32(f, 0x3c);
    if (nt > len - 24 || nt > 0x10000000) {
        p->ok = -1;
        return -1;
    }
    if (pr32(f, nt) != 0x4550)
        return 0;
    unsigned optsize = pr16(f, nt + 20);
    p->nt = nt;
    p->opt = nt + 24;
    p->nsec = pr16(f, nt + 6);
    p->sec = p->opt + optsize;
    if (p->opt + 112 > len || pr16(f, p->opt) != 0x20b || p->sec + 40 * p->nsec > len) {
        p->ok = -1;
        return -1;
    }
    p->ndirs = pr32(f, p->opt + 108);
    if (p->ndirs > 16)
        p->ndirs = 16;
    if (p->opt + 112 + 8 * p->ndirs > len) {
        p->ok = -1;
        return -1;
    }
    p->ok = 1;
    return 1;
}

/* Data directory `i`: RVA (or file offset for 4), size in *size. */
static unsigned pr_dir(const pr_pe *p, unsigned i, unsigned *size) {
    if (p->ok != 1 || i >= p->ndirs) {
        *size = 0;
        return 0;
    }
    *size = pr32(p->f, p->opt + 112 + 8 * i + 4);
    return pr32(p->f, p->opt + 112 + 8 * i);
}

/* File offset of `n` bytes at `rva`, or ~0u. */
static unsigned pr_off(const pr_pe *p, unsigned rva, unsigned n) {
    if (p->ok != 1)
        return ~0u;
    for (unsigned i = 0; i < p->nsec; i++) {
        unsigned s = p->sec + 40 * i;
        unsigned va = pr32(p->f, s + 12), rs = pr32(p->f, s + 16), ro = pr32(p->f, s + 20);
        unsigned vs = pr32(p->f, s + 8);
        unsigned span = vs > rs ? vs : rs;
        if (rva >= va && rva - va < span && rva - va + n <= rs) {
            unsigned off = ro + (rva - va);
            if (off <= p->len && n <= p->len - off)
                return off;
            return ~0u;
        }
    }
    return ~0u;
}

/* One resource key: an ID, or a counted UTF-16 name in the file. */
typedef struct pr_key {
    int named;
    unsigned id;           /* ID, or the name's offset in the section */
    const unsigned char *s; /* name units (little-endian) */
    unsigned n;            /* name length in units */
} pr_key;

typedef void (*pr_leaf_fn)(void *ctx, const pr_key k[3], unsigned entry_off, unsigned data_off, unsigned data_rva,
                           unsigned size, unsigned cp);
typedef void (*pr_dir_fn)(void *ctx, unsigned level, unsigned off, unsigned named, unsigned ids);

/* Walk the resource tree of `p` in file order (entry order). `entry_off`
 * and `data_off` are relative to the resource directory's start. Returns
 * the number of leaves, or -1 if the tree is bad (stops there). */
static int pr_walk_(const pr_pe *p, unsigned base, unsigned size, unsigned dir, unsigned level, pr_key k[3], void *ctx,
                    pr_leaf_fn leaf, pr_dir_fn dfn, unsigned *budget) {
    if (dir > size || size - dir < 16)
        return -1;
    unsigned named = pr16(p->f, base + dir + 12), ids = pr16(p->f, base + dir + 14);
    if (dfn)
        dfn(ctx, level, dir, named, ids);
    int leaves = 0;
    for (unsigned i = 0; i < named + ids; i++) {
        if (!(*budget)--)
            return -1;
        unsigned e = dir + 16 + 8 * i;
        if (e > size || size - e < 8)
            return -1;
        unsigned key = pr32(p->f, base + e), off = pr32(p->f, base + e + 4);
        pr_key *kk = &k[level];
        kk->named = (key & 0x80000000u) != 0;
        kk->id = key & 0x7fffffffu;
        kk->s = 0;
        kk->n = 0;
        if (kk->named) {
            unsigned so = kk->id;
            if (so > size || size - so < 2)
                return -1;
            kk->n = pr16(p->f, base + so);
            if (size - so - 2 < 2 * kk->n)
                return -1;
            kk->s = p->f + base + so + 2;
        }
        if (off & 0x80000000u) {
            if (level >= 2)
                return -1;
            int r = pr_walk_(p, base, size, off & 0x7fffffffu, level + 1, k, ctx, leaf, dfn, budget);
            if (r < 0)
                return -1;
            leaves += r;
        } else {
            if (level != 2 || off > size || size - off < 16)
                return -1;
            unsigned drva = pr32(p->f, base + off), dsz = pr32(p->f, base + off + 4), cp = pr32(p->f, base + off + 8);
            if (leaf)
                leaf(ctx, k, e, off, drva, dsz, cp);
            leaves++;
        }
    }
    return leaves;
}

static int pr_walk(const pr_pe *p, void *ctx, pr_leaf_fn leaf, pr_dir_fn dfn) {
    unsigned size, rva = pr_dir(p, 2, &size);
    if (!rva || !size)
        return 0;
    unsigned base = pr_off(p, rva, size);
    if (base == ~0u)
        return -1;
    pr_key k[3];
    unsigned budget = 4096;
    return pr_walk_(p, base, size, 0, 0, k, ctx, leaf, dfn, &budget);
}

/* Does key `k` match the name `s` (ASCII case-insensitive) or ID `id`? */
static int pr_key_is(const pr_key *k, const char *s, unsigned id) {
    if (!s)
        return !k->named && k->id == id;
    if (!k->named)
        return 0;
    unsigned i = 0;
    for (; i < k->n && s[i]; i++) {
        unsigned c = pr16(k->s, 2 * i), d = (unsigned char)s[i];
        if (c >= 'a' && c <= 'z')
            c -= 32;
        if (d >= 'a' && d <= 'z')
            d -= 32;
        if (c != d)
            return 0;
    }
    return i == k->n && !s[i];
}

#pragma clang diagnostic pop
