// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D797): minwine's own firmware tables, self-checking.
//
//   check enum-rsmb       EnumSystemFirmwareTables('RSMB'): one id, 0
//   check enum-acpi/firm  no ACPI or raw firmware tables: 0
//   check null-size       GetSystemFirmwareTable('RSMB', 0, NULL, 0) is
//                         the size, ERROR_INSUFFICIENT_BUFFER (inferred)
//   check short           a buffer one byte short: the size again
//   check get             the right size: the size, the table written
//   check head            RawSMBIOSData: 0, 3.3, DmiRevision 0, Length is
//                         the size less 8
//   check types           structures 0, 1, 3, 32, 127 with the formatted
//                         lengths 1Ah, 1Bh, 16h, 0Bh, 4, each ending in a
//                         double NUL
//   check uuid            type 1's UUID is RFC 4122 version 4 in SMBIOS
//                         order (byte 7's high nibble 4, byte 8's top bits
//                         10b), and the same on a second read
//   check strings         type 0 has no strings; type 1's are the
//                         "To be filled by O.E.M." placeholder
//   check not-vm          type 0's extension byte 2 bit 4 is clear
//   check acpi-missing    GetSystemFirmwareTable('ACPI', 'PCAF') is 0,
//                         ERROR_NOT_FOUND (native run 48735496584, D806)
//   check bad-provider    an unknown provider, and 'FIRM', are 0,
//                         ERROR_INVALID_FUNCTION, enumerated and got (D806)
//   check success-error   a success sets the last error to 0 (D806)
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. The UUID is checked, never printed.

#include "k32.h"

#define SIG(a, b, c, d) ((DWORD)(a) << 24 | (DWORD)(b) << 16 | (DWORD)(c) << 8 | (DWORD)(d))
#define RSMB SIG('R', 'S', 'M', 'B')
#define ACPI SIG('A', 'C', 'P', 'I')
#define FIRM SIG('F', 'I', 'R', 'M')

static int failures;

static void verify(const char *label, int ok) {
    check(label, ok);
    if (!ok) {
        out("FAIL ");
        out(label);
        out("\n");
        failures++;
    }
}

static BYTE table[4096], again[4096];
static DWORD ids[16];

void entry(void) {
    UINT n = EnumSystemFirmwareTables(RSMB, ids, sizeof ids);
    verify("enum-rsmb", n == 4 && ids[0] == 0 && EnumSystemFirmwareTables(RSMB, 0, 0) == 4);
    verify("enum-rsmb-short", EnumSystemFirmwareTables(RSMB, ids, 2) == 4);
    SetLastError(0xdead);
    verify("enum-acpi", EnumSystemFirmwareTables(ACPI, ids, sizeof ids) == 0 && GetLastError() == 0);
    SetLastError(0);
    verify("enum-firm",
           EnumSystemFirmwareTables(FIRM, ids, sizeof ids) == 0 && GetLastError() == ERROR_INVALID_FUNCTION);
    SetLastError(0);
    verify("enum-bad-provider", EnumSystemFirmwareTables(SIG('X', 'X', 'X', 'X'), ids, sizeof ids) == 0 &&
                                    GetLastError() == ERROR_INVALID_FUNCTION);

    SetLastError(0);
    UINT size = GetSystemFirmwareTable(RSMB, 0, 0, 0);
    verify("null-size", size > 8 && size < sizeof table && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    if (size <= 8 || size >= sizeof table)
        ExitProcess(failures);
    verify("short", GetSystemFirmwareTable(RSMB, 0, table, size - 1) == size);
    SetLastError(0xdead);
    verify("get", GetSystemFirmwareTable(RSMB, 0, table, sizeof table) == size);
    verify("success-error", GetLastError() == 0);
    DWORD length = *(DWORD *)(table + 4);
    verify("head", table[0] == 0 && table[1] == 3 && table[2] == 3 && table[3] == 0 && length == size - 8);

    static const BYTE kinds[] = {0, 1, 3, 32, 127};
    static const BYTE lengths[] = {0x1a, 0x1b, 0x16, 0x0b, 4};
    const BYTE *p = table + 8, *end = table + size;
    const BYTE *at[5] = {0};
    int ok = 1, i = 0;
    for (; i < 5 && p + 4 <= end; i++) {
        ok &= p[0] == kinds[i] && p[1] == lengths[i];
        at[i] = p;
        const BYTE *q = p + p[1];
        while (q + 1 < end && !(q[0] == 0 && q[1] == 0))
            q++;
        p = q + 2;
    }
    verify("types", ok && i == 5 && p == end);
    if (!at[1])
        ExitProcess(failures);

    const BYTE *u = at[1] + 8;
    int zero = 1;
    for (int k = 0; k < 16; k++)
        zero &= u[k] == 0;
    verify("uuid", !zero && u[7] >> 4 == 4 && u[8] >> 6 == 2);
    verify("uuid-stable", GetSystemFirmwareTable(RSMB, 0, again, sizeof again) == size);
    int same_uuid = 1;
    for (int k = 0; k < 16; k++)
        same_uuid &= again[(u - table) + k] == u[k];
    verify("uuid-same", same_uuid);

    verify("strings-t0", at[0][4] == 0 && at[0][5] == 0 && at[0][8] == 0 && at[0][0x1a] == 0 && at[0][0x1b] == 0);
    const char *s = (const char *)(at[1] + 0x1b);
    verify("strings-t1", at[1][4] == 1 && at[1][7] == 4 && same(s, "To be filled by O.E.M."));
    verify("not-vm", (at[0][0x13] & 0x10) == 0);

    SetLastError(0);
    verify("acpi-missing", GetSystemFirmwareTable(ACPI, SIG('P', 'C', 'A', 'F'), table, sizeof table) == 0 &&
                               GetLastError() == ERROR_NOT_FOUND);
    SetLastError(0);
    verify("bad-provider", GetSystemFirmwareTable(SIG('X', 'X', 'X', 'X'), 0, table, sizeof table) == 0 &&
                               GetLastError() == ERROR_INVALID_FUNCTION);
    SetLastError(0);
    verify("firm-get", GetSystemFirmwareTable(FIRM, 0xC0000, table, sizeof table) == 0 &&
                           GetLastError() == ERROR_INVALID_FUNCTION);
    ExitProcess(failures);
}
