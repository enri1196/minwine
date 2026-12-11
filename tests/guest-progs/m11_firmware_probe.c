// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D797): an observation-only probe of the firmware tables, for the
// next native run: what GetSystemFirmwareTable and EnumSystemFirmwareTables
// give for the 'RSMB', 'ACPI' and 'FIRM' providers, and their errors.
//
//   enum.*     EnumSystemFirmwareTables per provider: the size a NULL
//              buffer gives, the last error, the count of ids; for 'ACPI'
//              which of a few standard tables are listed
//   get.*      GetSystemFirmwareTable('RSMB'): NULL buffer, a buffer too
//              small, the right size, another table id; a bad provider, a
//              missing ACPI table id, a FIRM id; the last error each time
//              (preset to 0xdead, so an untouched error shows as 57005)
//   head       RawSMBIOSData's head: the calling method, the version,
//              DmiRevision, and whether Length is the size less 8
//   s          one line per structure, in order: its type, formatted
//              length, and number of strings
//   t0 t1 t2 t3  for BIOS, System, Baseboard and Enclosure structures:
//              which string fields are unset (0) and, for set ones, a class
//              of the string (oem = "To be filled by O.E.M.", default =
//              "Default string", blank = only spaces, other), never the
//              string; type 0's characteristics bits and sizes; type 1's
//              UUID class (zero, ff, other), whether its version nibble
//              read both ways is 4 or another defined version (never the
//              nibble), its variant bits, its wake-up type
//
// No UUID, serial number, vendor or product string, or other identifying
// byte is printed, and the sizes only to the KiB. Every line is
// "observe <name> <values>". Exit code 0.

#include "k32.h"

#define SIG(a, b, c, d) ((DWORD)(a) << 24 | (DWORD)(b) << 16 | (DWORD)(c) << 8 | (DWORD)(d))
#define RSMB SIG('R', 'S', 'M', 'B')
#define ACPI SIG('A', 'C', 'P', 'I')
#define FIRM SIG('F', 'I', 'R', 'M')
#define PRESET 0xdead

static BYTE table[1 << 16];
static DWORD ids[1024];

static void put(const char *s) {
    out(s);
}

static void putd(long long v) {
    dec(v);
}

static void puth(unsigned long long v) {
    hex(v);
}

static void err_tail(DWORD e) {
    put(" err=");
    putd(e);
    put("\n");
}

static void enum_line(const char *name, DWORD provider) {
    SetLastError(PRESET);
    UINT need = EnumSystemFirmwareTables(provider, 0, 0);
    DWORD e = GetLastError();
    put("observe enum.");
    put(name);
    put(".null ret=");
    putd(need);
    err_tail(e);
    SetLastError(PRESET);
    UINT got = EnumSystemFirmwareTables(provider, ids, sizeof ids);
    e = GetLastError();
    put("observe enum.");
    put(name);
    put(" ret=");
    putd(got);
    put(" same-as-null=");
    put(got == need ? "yes" : "no");
    put(" count=");
    putd(got <= sizeof ids ? got / 4 : -1);
    err_tail(e);
    if (provider == RSMB && got >= 4 && got <= sizeof ids) {
        put("observe enum.rsmb.first ");
        puth(ids[0]);
        put("\n");
    }
    if (provider == ACPI && got <= sizeof ids) {
        static const char *names[] = {"FACP", "APIC", "DSDT", "SSDT", "HPET", "MCFG", "BGRT", "WAET", "FPDT", "TPM2"};
        for (unsigned n = 0; n < sizeof names / sizeof names[0]; n++) {
            const char *s = names[n];
            // A table id is the signature's bytes as a little-endian DWORD.
            DWORD want = SIG(s[3], s[2], s[1], s[0]);
            int count = 0;
            for (UINT i = 0; i < got / 4; i++)
                count += ids[i] == want;
            put("observe enum.acpi.has ");
            put(s);
            put(" ");
            putd(count);
            put("\n");
        }
    }
}

static void get_line(const char *name, DWORD provider, DWORD id, void *buf, DWORD size, UINT expect) {
    SetLastError(PRESET);
    UINT r = GetSystemFirmwareTable(provider, id, buf, size);
    DWORD e = GetLastError();
    put("observe get.");
    put(name);
    put(" ret-zero=");
    put(r == 0 ? "yes" : "no");
    put(" ret-is-size=");
    put(expect && r == expect ? "yes" : "no");
    put(" ret-gt-buffer=");
    put(r > size ? "yes" : "no");
    err_tail(e);
}

/// The string `n` (1-based) of the set at `p`, or 0.
static const char *string_at(const BYTE *p, const BYTE *end, int n) {
    for (int i = 1; p < end && *p; i++) {
        if (i == n)
            return (const char *)p;
        while (p < end && *p)
            p++;
        p++;
    }
    return 0;
}

static void string_class(const char *field, const BYTE *formatted, int length, int offset, const BYTE *strings,
                         const BYTE *end) {
    put(" ");
    put(field);
    put("=");
    if (offset >= length) {
        put("absent");
        return;
    }
    int n = formatted[offset];
    if (n == 0) {
        put("unset");
        return;
    }
    const char *s = string_at(strings, end, n);
    if (!s) {
        put("missing");
        return;
    }
    int blank = 1;
    for (const char *c = s; *c; c++)
        blank &= *c == ' ';
    if (same(s, "To be filled by O.E.M."))
        put("oem");
    else if (same(s, "Default string"))
        put("default");
    else if (blank)
        put("blank");
    else
        put("other");
}

static void uuid_line(const BYTE *u) {
    int zero = 1, ff = 1;
    for (int i = 0; i < 16; i++) {
        zero &= u[i] == 0;
        ff &= u[i] == 0xff;
    }
    put(" uuid=");
    put(zero ? "zero" : ff ? "ff" : "other");
    // SMBIOS 2.6+ order puts time_hi_and_version little-endian: its
    // version nibble is byte 7's high nibble; in RFC order, byte 6's.
    // Only whether each is a defined version (1 to 5) is printed, not the
    // nibble, which in the other order is random.
    put(" version-smbios-order=");
    put(u[7] >> 4 == 4 ? "4" : u[7] >> 4 >= 1 && u[7] >> 4 <= 5 ? "1-5" : "other");
    put(" version-rfc-order=");
    put(u[6] >> 4 == 4 ? "4" : u[6] >> 4 >= 1 && u[6] >> 4 <= 5 ? "1-5" : "other");
    put(" variant-bits=");
    putd(u[8] >> 6);
}

static void structure_details(const BYTE *f, int len, const BYTE *strings, const BYTE *end) {
    int type = f[0];
    if (type == 0) {
        put("observe t0");
        string_class("vendor", f, len, 4, strings, end);
        string_class("version", f, len, 5, strings, end);
        string_class("date", f, len, 8, strings, end);
        if (len >= 0x12) {
            put(" segment=");
            puth(f[6] | f[7] << 8);
            put(" rom-size=");
            puth(f[9]);
            unsigned long long ch = 0;
            for (int i = 7; i >= 0; i--)
                ch = ch << 8 | f[10 + i];
            put(" characteristics=");
            puth(ch);
        }
        if (len >= 0x14) {
            put(" ext1=");
            puth(f[0x12]);
            put(" ext2=");
            puth(f[0x13]);
        }
        if (len >= 0x18) {
            put(" bios-release-ff=");
            put(f[0x14] == 0xff && f[0x15] == 0xff ? "yes" : "no");
            put(" ec-release-ff=");
            put(f[0x16] == 0xff && f[0x17] == 0xff ? "yes" : "no");
        }
        if (len >= 0x1a) {
            put(" ext-rom-size=");
            puth(f[0x18] | f[0x19] << 8);
        }
        put("\n");
    } else if (type == 1) {
        put("observe t1");
        string_class("manufacturer", f, len, 4, strings, end);
        string_class("product", f, len, 5, strings, end);
        string_class("version", f, len, 6, strings, end);
        string_class("serial", f, len, 7, strings, end);
        if (len >= 0x19) {
            uuid_line(f + 8);
            put(" wake-up=");
            puth(f[0x18]);
        }
        string_class("sku", f, len, 0x19, strings, end);
        string_class("family", f, len, 0x1a, strings, end);
        put("\n");
    } else if (type == 2) {
        put("observe t2");
        string_class("manufacturer", f, len, 4, strings, end);
        string_class("product", f, len, 5, strings, end);
        string_class("version", f, len, 6, strings, end);
        string_class("serial", f, len, 7, strings, end);
        string_class("asset", f, len, 8, strings, end);
        if (len >= 0x0e) {
            put(" features=");
            puth(f[9]);
            put(" board-type=");
            puth(f[0x0d]);
        }
        put("\n");
    } else if (type == 3) {
        put("observe t3");
        string_class("manufacturer", f, len, 4, strings, end);
        string_class("version", f, len, 6, strings, end);
        string_class("serial", f, len, 7, strings, end);
        string_class("asset", f, len, 8, strings, end);
        if (len >= 0x0d) {
            put(" type=");
            puth(f[5]);
            put(" states=");
            puth(f[9]);
            put(",");
            puth(f[10]);
            put(",");
            puth(f[11]);
            put(",");
            puth(f[12]);
        }
        if (len >= 0x15) {
            put(" height=");
            puth(f[0x11]);
            put(" cords=");
            puth(f[0x12]);
            put(" elements=");
            putd(f[0x13]);
        }
        put("\n");
    }
}

void entry(void) {
    enum_line("rsmb", RSMB);
    enum_line("acpi", ACPI);
    enum_line("firm", FIRM);
    enum_line("bad", SIG('X', 'X', 'X', 'X'));

    SetLastError(PRESET);
    UINT size = GetSystemFirmwareTable(RSMB, 0, 0, 0);
    DWORD e = GetLastError();
    put("observe get.rsmb.null kib=");
    putd(size / 1024);
    err_tail(e);
    if (size == 0 || size > sizeof table) {
        put("observe done 0\n");
        ExitProcess(0);
    }
    get_line("rsmb.short8", RSMB, 0, table, 8, size);
    get_line("rsmb.short-by-one", RSMB, 0, table, size - 1, size);
    get_line("rsmb.zero-size-buffer", RSMB, 0, table, 0, size);
    get_line("rsmb.id1", RSMB, 1, table, sizeof table, size);
    get_line("rsmb.id-rsmb", RSMB, RSMB, table, sizeof table, size);
    get_line("bad-provider", SIG('X', 'X', 'X', 'X'), 0, table, sizeof table, 0);
    get_line("acpi.missing", ACPI, SIG('X', 'X', 'X', 'X'), table, sizeof table, 0);
    get_line("acpi.facp-zero-size", ACPI, SIG('P', 'C', 'A', 'F'), 0, 0, 0);
    get_line("firm.c0000", FIRM, 0xC0000, table, sizeof table, 0);
    get_line("rsmb.big-buffer", RSMB, 0, table, sizeof table, size);

    SetLastError(PRESET);
    UINT got = GetSystemFirmwareTable(RSMB, 0, table, size);
    e = GetLastError();
    put("observe get.rsmb ret-is-size=");
    put(got == size ? "yes" : "no");
    err_tail(e);
    if (got != size) {
        put("observe done 0\n");
        ExitProcess(0);
    }
    DWORD length = table[4] | table[5] << 8 | table[6] << 16 | (DWORD)table[7] << 24;
    put("observe head used20=");
    putd(table[0]);
    put(" major=");
    putd(table[1]);
    put(" minor=");
    putd(table[2]);
    put(" dmirev=");
    putd(table[3]);
    put(" length-is-size-minus-8=");
    put(length == size - 8 ? "yes" : "no");
    put("\n");

    const BYTE *p = table + 8, *end = table + 8 + (length <= size - 8 ? length : size - 8);
    int index = 0, end_seen = 0;
    while (p + 4 <= end && index < 400) {
        int type = p[0], len = p[1];
        if (len < 4 || p + len > end) {
            put("observe s.bad-length index=");
            putd(index);
            put("\n");
            break;
        }
        const BYTE *strings = p + len, *q = strings;
        int nstrings = 0;
        if (q + 1 < end && q[0] == 0 && q[1] == 0) {
            q += 2;
        } else {
            while (q < end && *q) {
                nstrings++;
                while (q < end && *q)
                    q++;
                q++;
            }
            q++;
        }
        put("observe s index=");
        putd(index);
        put(" type=");
        putd(type);
        put(" length=");
        puth(len);
        put(" strings=");
        putd(nstrings);
        put("\n");
        structure_details(p, len, strings, q);
        index++;
        p = q;
        if (type == 127) {
            end_seen = 1;
            break;
        }
    }
    put("observe tail type127=");
    put(end_seen ? "yes" : "no");
    put(" bytes-after=");
    putd(end > p ? end - p : 0);
    put(" structures=");
    putd(index);
    put("\n");
    put("observe done 1\n");
    ExitProcess(0);
}
