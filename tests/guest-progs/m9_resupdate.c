// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 41 slice 4 (D666 item 4, D667 items 1 and 5, D668 item 1):
// BeginUpdateResourceW/A, UpdateResourceW/A and EndUpdateResourceW/A,
// checked by the program itself against Windows' answers in native run r2
// of m9_resupdate_probe (GitHub run 46923264251, windows-2025, Windows
// Server 2025 10.0.26100.33828, built from 89f94f1;
// docs/m9-evidence/task41-resupdate-r2-windows/m9_resupdate_probe/; D668
// item 1, which supersedes run r1 for this probe). Wine is not Windows
// here, so there is no golden (D49).
//
// The program compiles the probe itself (m9_resupdate_probe.c, included
// below with its entry renamed probe_entry; m9_resupdate_probe.exe still
// builds from the same file for native probe runs). Run with no argument,
// it starts itself as "<this program>" --probe, with stdout and stderr on
// one pipe, reads every line the child prints and compares them, in
// order, with r2's lines (R2 below, every line of r2's stdout, copied
// verbatim by the sed line; crates/nt-layer's test
// the_resupdate_case_embeds_r2 keeps the copy equal to the evidence).
// "--probe" runs the probe's entry unchanged. The probe writes its files
// under the current directory and removes them.
//
// The rules below apply to r2's lines and the child's alike, before the
// comparison. Each is a documented difference, not a tolerance:
// - SKIP drops a line:
//   - every "-find" line: the probe opens the rebuilt file with
//     LoadLibraryExW(LOAD_LIBRARY_AS_DATAFILE), which minwine refuses
//     (ERROR_NOT_SUPPORTED) until Task 46 (D445). The probe's own parse of
//     the file (the -file, -sec-, -dirs, -tables, -res- and -leaves lines)
//     reads the same tree and is compared.
//   - "loaded-datafile-load", "-module-sees" and "-free": the same
//     LoadLibraryExW data-file load. The case's update and its file are
//     compared.
//   - the "loaded" case's commit and file ("loaded-end", "-file", "-sec-",
//     "-dirs", "-tables", "-res-", "-leaves"): 26100 refuses to replace a
//     file a process has loaded as an image (ERROR_ACCESS_DENIED, the file
//     unchanged). minwine's module loader reads a DLL into a private copy
//     and takes no image record of its file (D445's records are the
//     memory manager's SEC_IMAGE sections'), so the rename succeeds and the
//     file is rebuilt; the loaded module keeps its old resources either
//     way ("module-sees" is compared). The loader's image record is Task
//     46's (D668 item 2). Its load, update, "module-sees" and "free" lines
//     are compared.
//   - the "truncated-hdr" case's file ("-file" and the parse lines after
//     it): a file cut to its first 0x100 bytes is rebuilt on both, at r2's
//     size (1,536 bytes), but Windows' result is not a PE to the probe
//     (pe=0, so r2 has no more lines for it) and r2 does not show its
//     bytes; minwine's is the cut headers with a new .rsrc section, which
//     the probe parses.
//   - "readonly-attrs-after": the read-only file's attributes after the
//     refused Begin. 26100 reports 0x1; minwine reports 0x21 because it
//     does not keep the archive bit and reports it on every regular file
//     (crates/nt-layer files.rs `attributes`), not a resource-update
//     difference. Begin's refusal (19) and the unchanged file are compared.
// - MASK the "fnv=" of the -file line and of the .rsrc -sec- line of each
//   case whose EndUpdateResource commits (add, replace, deleteall,
//   deleteall-empty, names, ansi, norsrc, mid, mid-big, cert, checksum,
//   loaded-datafile, truncated, twohandles): every structure the probe
//   reads is compared (sizes, offsets, tables, entries, code pages, data),
//   but the bytes Windows writes that no structure holds (the directory
//   tables' Characteristics, TimeDateStamp and version, the section's
//   padding) are not in r2, and no layout tried reproduces its hashes
//   (zero fields and padding, the old section's bytes, PADDINGXX and
//   constant fills, every version and a full TimeDateStamp scan). minwine
//   writes them as zero. The cases whose file stays as it was (delete,
//   discard, loaded, readonly, nonpe, empty) compare their hashes exactly.
// Every other line is compared exactly: the calls' results and errors,
// the table order and offsets, the moved sections, SizeOfImage, the
// unchanged CheckSum and the dropped certificate table.
//
// A difference prints "observe mismatch line=<n> want=<r2's line>
// got=<the child's line>" (n counts the compared lines), at most 20, then
// "m9 resupdate: fail <count>" and exit 1; a child that exits other than 0
// is one more difference. Otherwise "m9 resupdate: pass" and exit 0.
//
// Native run: gh workflow run m9-inherit-windows.yml --ref master
// -f programs=m9_resupdate -f runner=windows-2025

#include <windows.h>

#define entry probe_entry
#include "m9_resupdate_probe.c"
#undef entry

// ------------------------------------------------------------ r2's lines

// The rows between BEGIN and END are generated; never edit them by hand.
// Regenerate them with (r2's stdout as the input file):
//   sed -e 's/\r$//' -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/^/    "/' -e 's/$/",/'
// (crates/nt-layer's test the_resupdate_case_embeds_r2 checks them).
// BEGIN r2
static const char *const R2[] = {
    "observe resupdate-workdir 1 0",
    "observe begin-resupdate ",
    "observe resupdate-add-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-add-begin ok 0",
    "observe resupdate-add-update-newtype 1 0",
    "observe resupdate-add-update-newname 1 0",
    "observe resupdate-add-update-newlang 1 0",
    "observe resupdate-add-update-neutral 1 0",
    "observe resupdate-add-end 1 0",
    "observe resupdate-add-file read=0 size=2560 fnv=0xc4f158db pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-add-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-add-sec-1 name=.rsrc vsize=788 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xac05a1a8",
    "observe resupdate-add-dirs res=0x2000,788 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-add-tables 0x0:0:2/2 0x30:1:0/1 0xb8:2:0/1 0x48:1:1/1 0xd0:2:0/1 0xe8:2:0/1 0x68:1:0/1 0x100:2:0/1 0x80:1:1/4 0x118:2:0/1 0x130:2:0/3 0x158:2:0/1 0x170:2:0/1 0x188:2:0/1",
    "observe resupdate-add-res-0 \"NEWTYPE\"/1/0x409 entry=0xc8 dataent=0x1a0 data=+0x284 size=8 cp=1252 text=new-type",
    "observe resupdate-add-res-1 \"ZETA\"/\"ALPHA\"/0x409 entry=0xe0 dataent=0x1b0 data=+0x28c size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-add-res-2 \"ZETA\"/7/0x409 entry=0xf8 dataent=0x1c0 data=+0x298 size=6 cp=1252 text=zeta-7",
    "observe resupdate-add-res-3 6/1/0x409 entry=0x110 dataent=0x1d0 data=+0x2a0 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-add-res-4 10/\"NAMED\"/0x409 entry=0x128 dataent=0x1e0 data=+0x2d8 size=10 cp=1252 text=named-0409",
    "observe resupdate-add-res-5 10/1/0x407 entry=0x140 dataent=0x1f0 data=+0x2e4 size=8 cp=1252 text=new-lang",
    "observe resupdate-add-res-6 10/1/0x409 entry=0x148 dataent=0x200 data=+0x2ec size=8 cp=1252 text=rc1-0409",
    "observe resupdate-add-res-7 10/1/0x410 entry=0x150 dataent=0x210 data=+0x2f4 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-add-res-8 10/2/0x409 entry=0x168 dataent=0x220 data=+0x2fc size=8 cp=1252 text=rc2-0409",
    "observe resupdate-add-res-9 10/3/0x409 entry=0x180 dataent=0x230 data=+0x304 size=8 cp=1252 text=new-name",
    "observe resupdate-add-res-10 10/9/0x0 entry=0x198 dataent=0x240 data=+0x30c size=7 cp=1252 text=neutral",
    "observe resupdate-add-leaves 11",
    "observe resupdate-add-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:new-lang 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:new-name 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:new-type 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:neutral 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-add-cleanup 1 0",
    "observe resupdate-replace-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-replace-begin ok 0",
    "observe resupdate-replace-update-bigger 1 0",
    "observe resupdate-replace-update-smaller 1 0",
    "observe resupdate-replace-update-twice-1 1 0",
    "observe resupdate-replace-update-twice-2 1 0",
    "observe resupdate-replace-end 1 0",
    "observe resupdate-replace-file read=0 size=2560 fnv=0xdb2ae248 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-replace-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-replace-sec-1 name=.rsrc vsize=568 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xdbd866ab",
    "observe resupdate-replace-dirs res=0x2000,568 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-replace-tables 0x0:0:1/2 0x28:1:1/1 0x88:2:0/1 0xa0:2:0/1 0x48:1:0/1 0xb8:2:0/1 0x60:1:1/2 0xd0:2:0/1 0xe8:2:0/2 0x108:2:0/1",
    "observe resupdate-replace-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0x98 dataent=0x120 data=+0x1b4 size=6 cp=1252 text=second",
    "observe resupdate-replace-res-1 \"ZETA\"/7/0x409 entry=0xb0 dataent=0x130 data=+0x1bc size=6 cp=1252 text=zeta-7",
    "observe resupdate-replace-res-2 6/1/0x409 entry=0xc8 dataent=0x140 data=+0x1c4 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-replace-res-3 10/\"NAMED\"/0x409 entry=0xe0 dataent=0x150 data=+0x1fc size=10 cp=1252 text=named-0409",
    "observe resupdate-replace-res-4 10/1/0x409 entry=0xf8 dataent=0x160 data=+0x208 size=36 cp=1252 text=replaced-with-longer-data-0123456789",
    "observe resupdate-replace-res-5 10/1/0x410 entry=0x100 dataent=0x170 data=+0x22c size=8 cp=1252 text=rc1-0410",
    "observe resupdate-replace-res-6 10/2/0x409 entry=0x118 dataent=0x180 data=+0x234 size=1 cp=1252 text=r",
    "observe resupdate-replace-leaves 7",
    "observe resupdate-replace-find load=ok 10/1/0x409:replaced-with-longer-data-0123456789 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:replaced-with-longer-data-0123456789 10/2/0x409:r 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:second \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-replace-cleanup 1 0",
    "observe resupdate-delete-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-delete-begin ok 0",
    "observe resupdate-delete-update-lang 1 0",
    "observe resupdate-delete-update-zeta-alpha 1 0",
    "observe resupdate-delete-update-zeta-7 1 0",
    "observe resupdate-delete-update-absent 0 87",
    "observe resupdate-delete-update-size0 0 87",
    "observe resupdate-delete-update-null-size4 0 87",
    "observe resupdate-delete-end 0 1359",
    "observe resupdate-delete-file read=0 size=2560 fnv=0xdf1d0e76 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-delete-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-delete-sec-1 name=.rsrc vsize=560 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xaa5c36d5",
    "observe resupdate-delete-dirs res=0x2000,560 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-delete-tables 0x0:0:1/2 0x28:1:1/1 0x88:2:0/1 0xa0:2:0/1 0x48:1:0/1 0xb8:2:0/1 0x60:1:1/2 0xd0:2:0/1 0xe8:2:0/2 0x108:2:0/1",
    "observe resupdate-delete-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0x98 dataent=0x120 data=+0x1b8 size=10 cp=0 text=zeta-alpha",
    "observe resupdate-delete-res-1 \"ZETA\"/7/0x409 entry=0xb0 dataent=0x130 data=+0x1c8 size=6 cp=0 text=zeta-7",
    "observe resupdate-delete-res-2 6/1/0x409 entry=0xc8 dataent=0x140 data=+0x1d0 size=54 cp=0 text=hex:00000b00620061007300650020007300",
    "observe resupdate-delete-res-3 10/\"NAMED\"/0x409 entry=0xe0 dataent=0x150 data=+0x208 size=10 cp=0 text=named-0409",
    "observe resupdate-delete-res-4 10/1/0x409 entry=0xf8 dataent=0x160 data=+0x218 size=8 cp=0 text=rc1-0409",
    "observe resupdate-delete-res-5 10/1/0x410 entry=0x100 dataent=0x170 data=+0x220 size=8 cp=0 text=rc1-0410",
    "observe resupdate-delete-res-6 10/2/0x409 entry=0x118 dataent=0x180 data=+0x228 size=8 cp=0 text=rc2-0409",
    "observe resupdate-delete-leaves 7",
    "observe resupdate-delete-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-delete-cleanup 1 0",
    "observe resupdate-deleteall-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-deleteall-begin ok 0",
    "observe resupdate-deleteall-update-only 1 0",
    "observe resupdate-deleteall-end 1 0",
    "observe resupdate-deleteall-file read=0 size=2048 fnv=0x16fbf7ac pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1024 filealign=0x200",
    "observe resupdate-deleteall-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-deleteall-sec-1 name=.rsrc vsize=92 rva=0x2000 rawsize=512 raw=0x600 chars=0x40000040 fnv=0x3755411b",
    "observe resupdate-deleteall-dirs res=0x2000,92 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-deleteall-tables 0x0:0:0/1 0x18:1:0/1 0x30:2:0/1",
    "observe resupdate-deleteall-res-0 10/1/0x409 entry=0x40 dataent=0x48 data=+0x58 size=4 cp=1252 text=only",
    "observe resupdate-deleteall-leaves 1",
    "observe resupdate-deleteall-find load=ok 10/1/0x409:only 10/1/0x410:-1815 10/1/0x407:-1815 10/1/0x0:only 10/2/0x409:-1814 10/3/0x409:-1814 10/\"NAMED\"/0x409:-1814 \"ZETA\"/\"ALPHA\"/0x409:-1813 \"ZETA\"/7/0x409:-1813 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:-1813",
    "observe resupdate-deleteall-cleanup 1 0",
    "observe resupdate-deleteall-empty-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-deleteall-empty-begin ok 0",
    "observe resupdate-deleteall-empty-end 1 0",
    "observe resupdate-deleteall-empty-file read=0 size=2048 fnv=0x2de04704 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1024 filealign=0x200",
    "observe resupdate-deleteall-empty-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-deleteall-empty-sec-1 name=.rsrc vsize=16 rva=0x2000 rawsize=512 raw=0x600 chars=0x40000040 fnv=0x7a4c9107",
    "observe resupdate-deleteall-empty-dirs res=0x2000,16 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-deleteall-empty-tables 0x0:0:0/0",
    "observe resupdate-deleteall-empty-leaves 0",
    "observe resupdate-deleteall-empty-find load=ok 10/1/0x409:-1813 10/1/0x410:-1813 10/1/0x407:-1813 10/1/0x0:-1813 10/2/0x409:-1813 10/3/0x409:-1813 10/\"NAMED\"/0x409:-1813 \"ZETA\"/\"ALPHA\"/0x409:-1813 \"ZETA\"/7/0x409:-1813 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1813 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1813 10/6/0x409:-1813 10/\"LOWER\"/0x409:-1813 10/9/0x409:-1813 6/1/0x409:-1813",
    "observe resupdate-deleteall-empty-cleanup 1 0",
    "observe resupdate-names-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-names-begin ok 0",
    "observe resupdate-names-update-mixed 1 0",
    "observe resupdate-names-update-hash123 1 0",
    "observe resupdate-names-update-hash77-5 1 0",
    "observe resupdate-names-update-lower 1 0",
    "observe resupdate-names-update-named-lower 1 0",
    "observe resupdate-names-end 1 0",
    "observe resupdate-names-file read=0 size=2560 fnv=0xa646ab7b pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-names-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-names-sec-1 name=.rsrc vsize=888 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0x4d57a14",
    "observe resupdate-names-dirs res=0x2000,888 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-names-tables 0x0:0:3/2 0x38:1:1/0 0xd8:2:0/1 0x50:1:1/0 0xf0:2:0/1 0x68:1:1/1 0x108:2:0/1 0x120:2:0/1 0x88:1:0/1 0x138:2:0/1 0xa0:1:3/2 0x150:2:0/1 0x168:2:0/1 0x180:2:0/1 0x198:2:0/2 0x1b8:2:0/1",
    "observe resupdate-names-res-0 \"#77\"/\"#5\"/0x409 entry=0xe8 dataent=0x1d0 data=+0x2dc size=9 cp=1252 text=hash-77-5",
    "observe resupdate-names-res-1 \"MIXED\"/\"NAME\"/0x409 entry=0x100 dataent=0x1e0 data=+0x2e8 size=10 cp=1252 text=mixed-case",
    "observe resupdate-names-res-2 \"ZETA\"/\"ALPHA\"/0x409 entry=0x118 dataent=0x1f0 data=+0x2f4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-names-res-3 \"ZETA\"/7/0x409 entry=0x130 dataent=0x200 data=+0x300 size=6 cp=1252 text=zeta-7",
    "observe resupdate-names-res-4 6/1/0x409 entry=0x148 dataent=0x210 data=+0x308 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-names-res-5 10/\"#123\"/0x409 entry=0x160 dataent=0x220 data=+0x340 size=8 cp=1252 text=hash-123",
    "observe resupdate-names-res-6 10/\"LOWER\"/0x409 entry=0x178 dataent=0x230 data=+0x348 size=10 cp=1252 text=lower-name",
    "observe resupdate-names-res-7 10/\"NAMED\"/0x409 entry=0x190 dataent=0x240 data=+0x354 size=11 cp=1252 text=named-lower",
    "observe resupdate-names-res-8 10/1/0x409 entry=0x1a8 dataent=0x250 data=+0x360 size=8 cp=1252 text=rc1-0409",
    "observe resupdate-names-res-9 10/1/0x410 entry=0x1b0 dataent=0x260 data=+0x368 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-names-res-10 10/2/0x409 entry=0x1c8 dataent=0x270 data=+0x370 size=8 cp=1252 text=rc2-0409",
    "observe resupdate-names-leaves 11",
    "observe resupdate-names-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-lower \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:mixed-case \"MiXed\"/\"NaMe\"/0x409:mixed-case 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:lower-name 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-names-cleanup 1 0",
    "observe resupdate-ansi-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-ansi-begin ok 0",
    "observe resupdate-ansi-update-ansitype 1 0",
    "observe resupdate-ansi-update-hash 1 0",
    "observe resupdate-ansi-update-rcdata 1 0",
    "observe resupdate-ansi-end 1 0",
    "observe resupdate-ansi-file read=0 size=2560 fnv=0x51a5fc50 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-ansi-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-ansi-sec-1 name=.rsrc vsize=828 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xb72a8567",
    "observe resupdate-ansi-dirs res=0x2000,828 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-ansi-tables 0x0:0:3/2 0x38:1:1/0 0xd0:2:0/1 0x50:1:1/0 0xe8:2:0/1 0x68:1:1/1 0x100:2:0/1 0x118:2:0/1 0x88:1:0/1 0x130:2:0/1 0xa0:1:2/2 0x148:2:0/1 0x160:2:0/1 0x178:2:0/2 0x198:2:0/1",
    "observe resupdate-ansi-res-0 \"#10\"/\"#5\"/0x409 entry=0xe0 dataent=0x1b0 data=+0x2ac size=9 cp=1252 text=ansi-hash",
    "observe resupdate-ansi-res-1 \"ANSITYPE\"/\"ANSINAME\"/0x409 entry=0xf8 dataent=0x1c0 data=+0x2b8 size=9 cp=1252 text=ansi-data",
    "observe resupdate-ansi-res-2 \"ZETA\"/\"ALPHA\"/0x409 entry=0x110 dataent=0x1d0 data=+0x2c4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-ansi-res-3 \"ZETA\"/7/0x409 entry=0x128 dataent=0x1e0 data=+0x2d0 size=6 cp=1252 text=zeta-7",
    "observe resupdate-ansi-res-4 6/1/0x409 entry=0x140 dataent=0x1f0 data=+0x2d8 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-ansi-res-5 10/\"#6\"/0x409 entry=0x158 dataent=0x200 data=+0x310 size=7 cp=1252 text=ansi-id",
    "observe resupdate-ansi-res-6 10/\"NAMED\"/0x409 entry=0x170 dataent=0x210 data=+0x318 size=10 cp=1252 text=named-0409",
    "observe resupdate-ansi-res-7 10/1/0x409 entry=0x188 dataent=0x220 data=+0x324 size=8 cp=1252 text=rc1-0409",
    "observe resupdate-ansi-res-8 10/1/0x410 entry=0x190 dataent=0x230 data=+0x32c size=8 cp=1252 text=rc1-0410",
    "observe resupdate-ansi-res-9 10/2/0x409 entry=0x1a8 dataent=0x240 data=+0x334 size=8 cp=1252 text=rc2-0409",
    "observe resupdate-ansi-leaves 10",
    "observe resupdate-ansi-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:ansi-data 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-ansi-cleanup 1 0",
    "observe resupdate-discard-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-discard-begin ok 0",
    "observe resupdate-discard-update-add 1 0",
    "observe resupdate-discard-update-delete 1 0",
    "observe resupdate-discard-end 1 0",
    "observe resupdate-discard-unchanged yes",
    "observe resupdate-discard-file read=0 size=2560 fnv=0xdf1d0e76 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-discard-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-discard-sec-1 name=.rsrc vsize=560 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xaa5c36d5",
    "observe resupdate-discard-dirs res=0x2000,560 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-discard-tables 0x0:0:1/2 0x28:1:1/1 0x88:2:0/1 0xa0:2:0/1 0x48:1:0/1 0xb8:2:0/1 0x60:1:1/2 0xd0:2:0/1 0xe8:2:0/2 0x108:2:0/1",
    "observe resupdate-discard-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0x98 dataent=0x120 data=+0x1b8 size=10 cp=0 text=zeta-alpha",
    "observe resupdate-discard-res-1 \"ZETA\"/7/0x409 entry=0xb0 dataent=0x130 data=+0x1c8 size=6 cp=0 text=zeta-7",
    "observe resupdate-discard-res-2 6/1/0x409 entry=0xc8 dataent=0x140 data=+0x1d0 size=54 cp=0 text=hex:00000b00620061007300650020007300",
    "observe resupdate-discard-res-3 10/\"NAMED\"/0x409 entry=0xe0 dataent=0x150 data=+0x208 size=10 cp=0 text=named-0409",
    "observe resupdate-discard-res-4 10/1/0x409 entry=0xf8 dataent=0x160 data=+0x218 size=8 cp=0 text=rc1-0409",
    "observe resupdate-discard-res-5 10/1/0x410 entry=0x100 dataent=0x170 data=+0x220 size=8 cp=0 text=rc1-0410",
    "observe resupdate-discard-res-6 10/2/0x409 entry=0x118 dataent=0x180 data=+0x228 size=8 cp=0 text=rc2-0409",
    "observe resupdate-discard-leaves 7",
    "observe resupdate-discard-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-discard-cleanup 1 0",
    "observe resupdate-norsrc-before size=1536 fnv=0x650e64cd checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-norsrc-begin ok 0",
    "observe resupdate-norsrc-update-add 1 0",
    "observe resupdate-norsrc-end 1 0",
    "observe resupdate-norsrc-file read=0 size=2048 fnv=0x4b03727 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1024 filealign=0x200",
    "observe resupdate-norsrc-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-norsrc-sec-1 name=.rsrc vsize=96 rva=0x2000 rawsize=512 raw=0x600 chars=0x40000040 fnv=0x1076356c",
    "observe resupdate-norsrc-dirs res=0x2000,96 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-norsrc-tables 0x0:0:0/1 0x18:1:0/1 0x30:2:0/1",
    "observe resupdate-norsrc-res-0 10/9/0x409 entry=0x40 dataent=0x48 data=+0x58 size=5 cp=1252 text=added",
    "observe resupdate-norsrc-leaves 1",
    "observe resupdate-norsrc-find load=ok 10/1/0x409:-1814 10/1/0x410:-1814 10/1/0x407:-1814 10/1/0x0:-1814 10/2/0x409:-1814 10/3/0x409:-1814 10/\"NAMED\"/0x409:-1814 \"ZETA\"/\"ALPHA\"/0x409:-1813 \"ZETA\"/7/0x409:-1813 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:added 6/1/0x409:-1813",
    "observe resupdate-norsrc-cleanup 1 0",
    "observe resupdate-mid-before size=3072 fnv=0xca2a432 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-mid-begin ok 0",
    "observe resupdate-mid-update-add 1 0",
    "observe resupdate-mid-end 1 0",
    "observe resupdate-mid-file read=0 size=3072 fnv=0x5faada0d pe=1 nsec=3 sizeofimage=0x4000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=2048 filealign=0x200",
    "observe resupdate-mid-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-mid-sec-1 name=.rsrc vsize=604 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0x809543ca",
    "observe resupdate-mid-sec-2 name=.data vsize=33 rva=0x3000 rawsize=512 raw=0xa00 chars=0xc0000040 fnv=0xda48ead",
    "observe resupdate-mid-dirs res=0x2000,604 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-mid-tables 0x0:0:1/2 0x28:1:1/1 0x90:2:0/1 0xa8:2:0/1 0x48:1:0/1 0xc0:2:0/1 0x60:1:1/3 0xd8:2:0/1 0xf0:2:0/2 0x110:2:0/1 0x128:2:0/1",
    "observe resupdate-mid-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0xa0 dataent=0x140 data=+0x1e4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-mid-res-1 \"ZETA\"/7/0x409 entry=0xb8 dataent=0x150 data=+0x1f0 size=6 cp=1252 text=zeta-7",
    "observe resupdate-mid-res-2 6/1/0x409 entry=0xd0 dataent=0x160 data=+0x1f8 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-mid-res-3 10/\"NAMED\"/0x409 entry=0xe8 dataent=0x170 data=+0x230 size=10 cp=1252 text=named-0409",
    "observe resupdate-mid-res-4 10/1/0x409 entry=0x100 dataent=0x180 data=+0x23c size=8 cp=1252 text=rc1-0409",
    "observe resupdate-mid-res-5 10/1/0x410 entry=0x108 dataent=0x190 data=+0x244 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-mid-res-6 10/2/0x409 entry=0x120 dataent=0x1a0 data=+0x24c size=8 cp=1252 text=rc2-0409",
    "observe resupdate-mid-res-7 10/9/0x409 entry=0x138 dataent=0x1b0 data=+0x254 size=5 cp=1252 text=added",
    "observe resupdate-mid-leaves 8",
    "observe resupdate-mid-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:added 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-mid-cleanup 1 0",
    "observe resupdate-mid-big-before size=3072 fnv=0xca2a432 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-mid-big-begin ok 0",
    "observe resupdate-mid-big-update-big 1 0",
    "observe resupdate-mid-big-end 1 0",
    "observe resupdate-mid-big-file read=0 size=8704 fnv=0x5199ed23 pe=1 nsec=3 sizeofimage=0x5000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=7680 filealign=0x200",
    "observe resupdate-mid-big-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-mid-big-sec-1 name=.rsrc vsize=6596 rva=0x2000 rawsize=6656 raw=0x600 chars=0x40000040 fnv=0x781fe4da",
    "observe resupdate-mid-big-sec-2 name=.data vsize=33 rva=0x4000 rawsize=512 raw=0x2000 chars=0xc0000040 fnv=0xda48ead",
    "observe resupdate-mid-big-dirs res=0x2000,6596 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-mid-big-tables 0x0:0:1/2 0x28:1:1/1 0x90:2:0/1 0xa8:2:0/1 0x48:1:0/1 0xc0:2:0/1 0x60:1:1/3 0xd8:2:0/1 0xf0:2:0/2 0x110:2:0/1 0x128:2:0/1",
    "observe resupdate-mid-big-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0xa0 dataent=0x140 data=+0x1e4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-mid-big-res-1 \"ZETA\"/7/0x409 entry=0xb8 dataent=0x150 data=+0x1f0 size=6 cp=1252 text=zeta-7",
    "observe resupdate-mid-big-res-2 6/1/0x409 entry=0xd0 dataent=0x160 data=+0x1f8 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-mid-big-res-3 10/\"NAMED\"/0x409 entry=0xe8 dataent=0x170 data=+0x230 size=10 cp=1252 text=named-0409",
    "observe resupdate-mid-big-res-4 10/1/0x409 entry=0x100 dataent=0x180 data=+0x23c size=8 cp=1252 text=rc1-0409",
    "observe resupdate-mid-big-res-5 10/1/0x410 entry=0x108 dataent=0x190 data=+0x244 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-mid-big-res-6 10/2/0x409 entry=0x120 dataent=0x1a0 data=+0x24c size=8 cp=1252 text=rc2-0409",
    "observe resupdate-mid-big-res-7 10/9/0x409 entry=0x138 dataent=0x1b0 data=+0x254 size=6000 cp=1252 text=abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuv",
    "observe resupdate-mid-big-leaves 8",
    "observe resupdate-mid-big-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuv 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-mid-big-cleanup 1 0",
    "observe resupdate-cert-before size=2584 fnv=0xdf198e4e checksum=0x5ade checksum-valid=yes secdir=0xa00,24",
    "observe resupdate-cert-begin ok 0",
    "observe resupdate-cert-update-add 1 0",
    "observe resupdate-cert-end 1 0",
    "observe resupdate-cert-file read=0 size=2560 fnv=0x795121d3 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x5ade checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-cert-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-cert-sec-1 name=.rsrc vsize=604 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0x809543ca",
    "observe resupdate-cert-dirs res=0x2000,604 sec=0xa00,24 cert-in-file=no nonzero-dirs=2,4,5",
    "observe resupdate-cert-tables 0x0:0:1/2 0x28:1:1/1 0x90:2:0/1 0xa8:2:0/1 0x48:1:0/1 0xc0:2:0/1 0x60:1:1/3 0xd8:2:0/1 0xf0:2:0/2 0x110:2:0/1 0x128:2:0/1",
    "observe resupdate-cert-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0xa0 dataent=0x140 data=+0x1e4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-cert-res-1 \"ZETA\"/7/0x409 entry=0xb8 dataent=0x150 data=+0x1f0 size=6 cp=1252 text=zeta-7",
    "observe resupdate-cert-res-2 6/1/0x409 entry=0xd0 dataent=0x160 data=+0x1f8 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-cert-res-3 10/\"NAMED\"/0x409 entry=0xe8 dataent=0x170 data=+0x230 size=10 cp=1252 text=named-0409",
    "observe resupdate-cert-res-4 10/1/0x409 entry=0x100 dataent=0x180 data=+0x23c size=8 cp=1252 text=rc1-0409",
    "observe resupdate-cert-res-5 10/1/0x410 entry=0x108 dataent=0x190 data=+0x244 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-cert-res-6 10/2/0x409 entry=0x120 dataent=0x1a0 data=+0x24c size=8 cp=1252 text=rc2-0409",
    "observe resupdate-cert-res-7 10/9/0x409 entry=0x138 dataent=0x1b0 data=+0x254 size=5 cp=1252 text=added",
    "observe resupdate-cert-leaves 8",
    "observe resupdate-cert-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:added 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-cert-cleanup 1 0",
    "observe resupdate-checksum-before size=2560 fnv=0xc0c9351b checksum=0xcc09 checksum-valid=yes secdir=0x0,0",
    "observe resupdate-checksum-begin ok 0",
    "observe resupdate-checksum-update-add 1 0",
    "observe resupdate-checksum-end 1 0",
    "observe resupdate-checksum-file read=0 size=2560 fnv=0xa353281c pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0xcc09 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-checksum-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-checksum-sec-1 name=.rsrc vsize=604 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0x809543ca",
    "observe resupdate-checksum-dirs res=0x2000,604 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-checksum-tables 0x0:0:1/2 0x28:1:1/1 0x90:2:0/1 0xa8:2:0/1 0x48:1:0/1 0xc0:2:0/1 0x60:1:1/3 0xd8:2:0/1 0xf0:2:0/2 0x110:2:0/1 0x128:2:0/1",
    "observe resupdate-checksum-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0xa0 dataent=0x140 data=+0x1e4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-checksum-res-1 \"ZETA\"/7/0x409 entry=0xb8 dataent=0x150 data=+0x1f0 size=6 cp=1252 text=zeta-7",
    "observe resupdate-checksum-res-2 6/1/0x409 entry=0xd0 dataent=0x160 data=+0x1f8 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-checksum-res-3 10/\"NAMED\"/0x409 entry=0xe8 dataent=0x170 data=+0x230 size=10 cp=1252 text=named-0409",
    "observe resupdate-checksum-res-4 10/1/0x409 entry=0x100 dataent=0x180 data=+0x23c size=8 cp=1252 text=rc1-0409",
    "observe resupdate-checksum-res-5 10/1/0x410 entry=0x108 dataent=0x190 data=+0x244 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-checksum-res-6 10/2/0x409 entry=0x120 dataent=0x1a0 data=+0x24c size=8 cp=1252 text=rc2-0409",
    "observe resupdate-checksum-res-7 10/9/0x409 entry=0x138 dataent=0x1b0 data=+0x254 size=5 cp=1252 text=added",
    "observe resupdate-checksum-leaves 8",
    "observe resupdate-checksum-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:added 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-checksum-cleanup 1 0",
    "observe resupdate-loaded-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-loaded-load ok 0",
    "observe resupdate-loaded-begin ok 0",
    "observe resupdate-loaded-update-replace 1 0",
    "observe resupdate-loaded-end 0 5",
    "observe resupdate-loaded-module-sees rc1-0409",
    "observe resupdate-loaded-free 1 0",
    "observe resupdate-loaded-file read=0 size=2560 fnv=0xdf1d0e76 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-loaded-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-loaded-sec-1 name=.rsrc vsize=560 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xaa5c36d5",
    "observe resupdate-loaded-dirs res=0x2000,560 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-loaded-tables 0x0:0:1/2 0x28:1:1/1 0x88:2:0/1 0xa0:2:0/1 0x48:1:0/1 0xb8:2:0/1 0x60:1:1/2 0xd0:2:0/1 0xe8:2:0/2 0x108:2:0/1",
    "observe resupdate-loaded-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0x98 dataent=0x120 data=+0x1b8 size=10 cp=0 text=zeta-alpha",
    "observe resupdate-loaded-res-1 \"ZETA\"/7/0x409 entry=0xb0 dataent=0x130 data=+0x1c8 size=6 cp=0 text=zeta-7",
    "observe resupdate-loaded-res-2 6/1/0x409 entry=0xc8 dataent=0x140 data=+0x1d0 size=54 cp=0 text=hex:00000b00620061007300650020007300",
    "observe resupdate-loaded-res-3 10/\"NAMED\"/0x409 entry=0xe0 dataent=0x150 data=+0x208 size=10 cp=0 text=named-0409",
    "observe resupdate-loaded-res-4 10/1/0x409 entry=0xf8 dataent=0x160 data=+0x218 size=8 cp=0 text=rc1-0409",
    "observe resupdate-loaded-res-5 10/1/0x410 entry=0x100 dataent=0x170 data=+0x220 size=8 cp=0 text=rc1-0410",
    "observe resupdate-loaded-res-6 10/2/0x409 entry=0x118 dataent=0x180 data=+0x228 size=8 cp=0 text=rc2-0409",
    "observe resupdate-loaded-leaves 7",
    "observe resupdate-loaded-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-loaded-cleanup 1 0",
    "observe resupdate-loaded-datafile-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-loaded-datafile-load ok 0",
    "observe resupdate-loaded-datafile-begin ok 0",
    "observe resupdate-loaded-datafile-update-replace 1 0",
    "observe resupdate-loaded-datafile-end 1 0",
    "observe resupdate-loaded-datafile-module-sees rc1-0409",
    "observe resupdate-loaded-datafile-free 1 0",
    "observe resupdate-loaded-datafile-file read=0 size=2560 fnv=0xf2073980 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-loaded-datafile-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-loaded-datafile-sec-1 name=.rsrc vsize=552 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xa86b5a37",
    "observe resupdate-loaded-datafile-dirs res=0x2000,552 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-loaded-datafile-tables 0x0:0:1/2 0x28:1:1/1 0x88:2:0/1 0xa0:2:0/1 0x48:1:0/1 0xb8:2:0/1 0x60:1:1/2 0xd0:2:0/1 0xe8:2:0/2 0x108:2:0/1",
    "observe resupdate-loaded-datafile-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0x98 dataent=0x120 data=+0x1b4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-loaded-datafile-res-1 \"ZETA\"/7/0x409 entry=0xb0 dataent=0x130 data=+0x1c0 size=6 cp=1252 text=zeta-7",
    "observe resupdate-loaded-datafile-res-2 6/1/0x409 entry=0xc8 dataent=0x140 data=+0x1c8 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-loaded-datafile-res-3 10/\"NAMED\"/0x409 entry=0xe0 dataent=0x150 data=+0x200 size=10 cp=1252 text=named-0409",
    "observe resupdate-loaded-datafile-res-4 10/1/0x409 entry=0xf8 dataent=0x160 data=+0x20c size=12 cp=1252 text=while-loaded",
    "observe resupdate-loaded-datafile-res-5 10/1/0x410 entry=0x100 dataent=0x170 data=+0x218 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-loaded-datafile-res-6 10/2/0x409 entry=0x118 dataent=0x180 data=+0x220 size=8 cp=1252 text=rc2-0409",
    "observe resupdate-loaded-datafile-leaves 7",
    "observe resupdate-loaded-datafile-find load=ok 10/1/0x409:while-loaded 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:while-loaded 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-loaded-datafile-cleanup 1 0",
    "observe resupdate-readonly-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-readonly-attrs 1 0",
    "observe resupdate-readonly-begin null 19",
    "observe resupdate-readonly-attrs-after 0x1",
    "observe resupdate-readonly-file read=0 size=2560 fnv=0xdf1d0e76 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-readonly-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-readonly-sec-1 name=.rsrc vsize=560 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xaa5c36d5",
    "observe resupdate-readonly-dirs res=0x2000,560 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-readonly-tables 0x0:0:1/2 0x28:1:1/1 0x88:2:0/1 0xa0:2:0/1 0x48:1:0/1 0xb8:2:0/1 0x60:1:1/2 0xd0:2:0/1 0xe8:2:0/2 0x108:2:0/1",
    "observe resupdate-readonly-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0x98 dataent=0x120 data=+0x1b8 size=10 cp=0 text=zeta-alpha",
    "observe resupdate-readonly-res-1 \"ZETA\"/7/0x409 entry=0xb0 dataent=0x130 data=+0x1c8 size=6 cp=0 text=zeta-7",
    "observe resupdate-readonly-res-2 6/1/0x409 entry=0xc8 dataent=0x140 data=+0x1d0 size=54 cp=0 text=hex:00000b00620061007300650020007300",
    "observe resupdate-readonly-res-3 10/\"NAMED\"/0x409 entry=0xe0 dataent=0x150 data=+0x208 size=10 cp=0 text=named-0409",
    "observe resupdate-readonly-res-4 10/1/0x409 entry=0xf8 dataent=0x160 data=+0x218 size=8 cp=0 text=rc1-0409",
    "observe resupdate-readonly-res-5 10/1/0x410 entry=0x100 dataent=0x170 data=+0x220 size=8 cp=0 text=rc1-0410",
    "observe resupdate-readonly-res-6 10/2/0x409 entry=0x118 dataent=0x180 data=+0x228 size=8 cp=0 text=rc2-0409",
    "observe resupdate-readonly-leaves 7",
    "observe resupdate-readonly-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-readonly-cleanup 1 0",
    "observe resupdate-missing-begin null 2",
    "observe resupdate-missing-exists-after no",
    "observe resupdate-missing-cleanup 0 2",
    "observe resupdate-nullpath-begin null 87",
    "observe resupdate-dirpath-begin null 19",
    "observe resupdate-nonpe-before write=0 size=23 fnv=0x7a04e171",
    "observe resupdate-nonpe-begin null 193",
    "observe resupdate-nonpe-file read=0 size=23 fnv=0x7a04e171 pe=0",
    "observe resupdate-nonpe-cleanup 1 0",
    "observe resupdate-truncated-before write=0 size=1792 fnv=0x8c3be142",
    "observe resupdate-truncated-begin ok 0",
    "observe resupdate-truncated-update-add 1 0",
    "observe resupdate-truncated-end 1 0",
    "observe resupdate-truncated-file read=0 size=2048 fnv=0x4b03727 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1024 filealign=0x200",
    "observe resupdate-truncated-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-truncated-sec-1 name=.rsrc vsize=96 rva=0x2000 rawsize=512 raw=0x600 chars=0x40000040 fnv=0x1076356c",
    "observe resupdate-truncated-dirs res=0x2000,96 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-truncated-tables 0x0:0:0/1 0x18:1:0/1 0x30:2:0/1",
    "observe resupdate-truncated-res-0 10/9/0x409 entry=0x40 dataent=0x48 data=+0x58 size=5 cp=1252 text=added",
    "observe resupdate-truncated-leaves 1",
    "observe resupdate-truncated-find load=ok 10/1/0x409:-1814 10/1/0x410:-1814 10/1/0x407:-1814 10/1/0x0:-1814 10/2/0x409:-1814 10/3/0x409:-1814 10/\"NAMED\"/0x409:-1814 \"ZETA\"/\"ALPHA\"/0x409:-1813 \"ZETA\"/7/0x409:-1813 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:-1814 10/\"LOWER\"/0x409:-1814 10/9/0x409:added 6/1/0x409:-1813",
    "observe resupdate-truncated-cleanup 1 0",
    "observe resupdate-truncated-hdr-before write=0 size=256 fnv=0x9c5960ba",
    "observe resupdate-truncated-hdr-begin ok 0",
    "observe resupdate-truncated-hdr-update-add 1 0",
    "observe resupdate-truncated-hdr-end 1 0",
    "observe resupdate-truncated-hdr-file read=0 size=1536 fnv=0x63740451 pe=0",
    "observe resupdate-truncated-hdr-cleanup 1 0",
    "observe resupdate-twohandles-before size=2560 fnv=0xdf1d0e76 checksum=0x0 checksum-valid=no secdir=0x0,0",
    "observe resupdate-twohandles-begin ok 0",
    "observe resupdate-twohandles-begin2 ok 0",
    "observe resupdate-twohandles-update-h1 1 0",
    "observe resupdate-twohandles-update-h2 1 0",
    "observe resupdate-twohandles-end-1 1 0",
    "observe resupdate-twohandles-end-2 1 0",
    "observe resupdate-twohandles-file read=0 size=2560 fnv=0x1c622804 pe=1 nsec=2 sizeofimage=0x3000 sizeofheaders=0x400 checksum=0x0 checksum-valid=no tds=zero initdata=1536 filealign=0x200",
    "observe resupdate-twohandles-sec-0 name=.rdata vsize=76 rva=0x1000 rawsize=512 raw=0x400 chars=0x40000040 fnv=0x7c552dc3",
    "observe resupdate-twohandles-sec-1 name=.rsrc vsize=604 rva=0x2000 rawsize=1024 raw=0x600 chars=0x40000040 fnv=0xa1dd5df7",
    "observe resupdate-twohandles-dirs res=0x2000,604 sec=0x0,0 cert-in-file=no nonzero-dirs=2,5",
    "observe resupdate-twohandles-tables 0x0:0:1/2 0x28:1:1/1 0x90:2:0/1 0xa8:2:0/1 0x48:1:0/1 0xc0:2:0/1 0x60:1:1/3 0xd8:2:0/1 0xf0:2:0/2 0x110:2:0/1 0x128:2:0/1",
    "observe resupdate-twohandles-res-0 \"ZETA\"/\"ALPHA\"/0x409 entry=0xa0 dataent=0x140 data=+0x1e4 size=10 cp=1252 text=zeta-alpha",
    "observe resupdate-twohandles-res-1 \"ZETA\"/7/0x409 entry=0xb8 dataent=0x150 data=+0x1f0 size=6 cp=1252 text=zeta-7",
    "observe resupdate-twohandles-res-2 6/1/0x409 entry=0xd0 dataent=0x160 data=+0x1f8 size=54 cp=1252 text=hex:00000b00620061007300650020007300",
    "observe resupdate-twohandles-res-3 10/\"NAMED\"/0x409 entry=0xe8 dataent=0x170 data=+0x230 size=10 cp=1252 text=named-0409",
    "observe resupdate-twohandles-res-4 10/1/0x409 entry=0x100 dataent=0x180 data=+0x23c size=8 cp=1252 text=rc1-0409",
    "observe resupdate-twohandles-res-5 10/1/0x410 entry=0x108 dataent=0x190 data=+0x244 size=8 cp=1252 text=rc1-0410",
    "observe resupdate-twohandles-res-6 10/2/0x409 entry=0x120 dataent=0x1a0 data=+0x24c size=8 cp=1252 text=rc2-0409",
    "observe resupdate-twohandles-res-7 10/6/0x409 entry=0x138 dataent=0x1b0 data=+0x254 size=7 cp=1252 text=from-h2",
    "observe resupdate-twohandles-leaves 8",
    "observe resupdate-twohandles-find load=ok 10/1/0x409:rc1-0409 10/1/0x410:rc1-0410 10/1/0x407:-1815 10/1/0x0:rc1-0409 10/2/0x409:rc2-0409 10/3/0x409:-1814 10/\"NAMED\"/0x409:named-0409 \"ZETA\"/\"ALPHA\"/0x409:zeta-alpha \"ZETA\"/7/0x409:zeta-7 \"NEWTYPE\"/1/0x409:-1813 10/123/0x409:-1814 \"MIXED\"/\"NAME\"/0x409:-1813 \"MiXed\"/\"NaMe\"/0x409:-1813 77/5/0x409:-1813 \"ANSITYPE\"/\"ANSINAME\"/0x409:-1813 10/5/0x409:-1814 10/6/0x409:from-h2 10/\"LOWER\"/0x409:-1814 10/9/0x409:-1814 6/1/0x409:hex:00000b00620061007300650020007300",
    "observe resupdate-twohandles-cleanup 1 0",
    "observe resupdate-empty-before write=0 size=0 fnv=0x84222325",
    "observe resupdate-empty-begin null 1006",
    "observe resupdate-empty-file read=0 size=0 fnv=0x84222325 pe=0",
    "observe resupdate-empty-cleanup 1 0",
    "observe resupdate-badhandle-update-null 0 87",
    "observe resupdate-badhandle-update-invalid 0 87",
    "observe resupdate-badhandle-end-null 0 87",
    "observe resupdate-badhandle-end-invalid 0 6",
    "observe resupdate-badhandle-end-null-discard 0 87",
    "observe end ok",
    "observe resupdate-workdir-removed 1 0",
};
// END r2
#define NR2 (sizeof R2 / sizeof R2[0])

// ------------------------------------------------------------ the rules

/// Cases whose EndUpdateResource commits: their -file and .rsrc -sec-
/// hashes are masked (the header's MASK).
static const char *const COMMITTED[] = {
    "add",  "replace", "deleteall", "deleteall-empty", "names", "ansi",      "norsrc",
    "mid",  "mid-big", "cert",      "checksum",        "loaded-datafile", "truncated", "twohandles",
};

static int starts(const char *s, const char *p) {
    while (*p && *s == *p)
        s++, p++;
    return !*p;
}

/// The text after "observe resupdate-" when it is `key` followed by `rest`.
static int is(const char *k, const char *key, const char *rest) {
    while (*key && *k == *key)
        k++, key++;
    return !*key && starts(k, rest);
}

static int contains(const char *s, const char *p) {
    for (; *s; s++)
        if (starts(s, p))
            return 1;
    return 0;
}

/// `line` as compared (in `buf`), or 0 when it is not compared.
static const char *normalize(const char *line, char *buf) {
    if (!starts(line, "observe resupdate-"))
        return line;
    const char *k = line + 18;
    // SKIP: the data-file loads (Task 46, D445) and the header-cut file.
    const char *sp = k;
    while (*sp && *sp != ' ')
        sp++;
    if (sp - k >= 5 && starts(sp - 5, "-find "))
        return 0;
    if (is(k, "loaded-datafile", "-load ") || is(k, "loaded-datafile", "-module-sees ") ||
        is(k, "loaded-datafile", "-free ") || is(k, "readonly", "-attrs-after "))
        return 0;
    // SKIP: the loaded image's file replaced (Task 46, D668 item 2).
    static const char *const LOADED[] = {"-end ", "-file ", "-sec-", "-dirs ", "-tables ", "-res-", "-leaves "};
    for (unsigned i = 0; i < sizeof LOADED / sizeof LOADED[0]; i++)
        if (is(k, "loaded", LOADED[i]) || (i > 0 && is(k, "truncated-hdr", LOADED[i])))
            return 0;
    int mask = 0;
    for (unsigned i = 0; i < sizeof COMMITTED / sizeof COMMITTED[0]; i++)
        if (is(k, COMMITTED[i], "-file ") || (is(k, COMMITTED[i], "-sec-") && contains(k, " name=.rsrc ")))
            mask = 1;
    if (!mask)
        return line;
    // MASK: " fnv=<hex>" becomes " fnv=*".
    unsigned n = 0;
    for (const char *s = line; *s && n < 1000;) {
        if (starts(s, " fnv=")) {
            for (const char *f = " fnv=*"; *f;)
                buf[n++] = *f++;
            s += 5;
            while (*s && *s != ' ')
                s++;
            continue;
        }
        buf[n++] = *s++;
    }
    buf[n] = 0;
    return buf;
}

static char wnorm_[1024], gnorm_[1024];

// ------------------------------------------------------------ the child

#define GOT_MAX 4096
static char gbuf_[1 << 19];
static unsigned glen_, gover_;
static const char *got_[GOT_MAX];
static unsigned ngot_;
static WCHAR rc_self_[MAX_PATH + 1];
static WCHAR rc_cmd_[MAX_PATH + 16];

/// Is "--probe" a word of the command line?
static int probe_arg(void) {
    const WCHAR *cl = GetCommandLineW();
    const char *w = "--probe";
    for (unsigned i = 0; cl[i]; i++) {
        unsigned j = 0;
        while (w[j] && cl[i + j] == (WCHAR)w[j])
            j++;
        if (!w[j] && (cl[i + j] == ' ' || cl[i + j] == 0) && (i == 0 || cl[i - 1] == ' '))
            return 1;
    }
    return 0;
}

/// Run this program as "--probe", keep its stdout and stderr (one pipe);
/// its exit code, or -1 when it did not start, -2 when it did not end.
static long long run_probe(void) {
    DWORD n = GetModuleFileNameW(0, rc_self_, MAX_PATH);
    rc_self_[n < MAX_PATH ? n : MAX_PATH] = 0;
    WCHAR *c = rc_cmd_;
    *c++ = '"';
    for (const WCHAR *s = rc_self_; *s;)
        *c++ = *s++;
    *c++ = '"';
    for (const WCHAR *s = L" --probe"; *s;)
        *c++ = *s++;
    *c = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE rd = 0, wr = 0;
    if (!CreatePipe(&rd, &wr, &sa, 0))
        return -1;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    si.hStdInput = 0;
    PROCESS_INFORMATION pi;
    zero(&pi, sizeof pi);
    BOOL started = CreateProcessW(0, rc_cmd_, 0, 0, TRUE, 0, 0, 0, &si, &pi);
    CloseHandle(wr);
    if (!started) {
        CloseHandle(rd);
        return -1;
    }
    static char cbuf[4096];
    for (;;) {
        DWORD got = 0;
        if (!ReadFile(rd, cbuf, sizeof cbuf, &got, 0) || got == 0)
            break;
        for (DWORD i = 0; i < got; i++) {
            if (glen_ + 1 < sizeof gbuf_)
                gbuf_[glen_++] = cbuf[i];
            else
                gover_ = 1;
        }
    }
    DWORD w = WaitForSingleObject(pi.hProcess, 100000);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(rd);
    return w == WAIT_OBJECT_0 ? (long long)code : -2;
}

/// The child's output as lines (a trailing '\r' dropped).
static void split_lines(void) {
    gbuf_[glen_] = 0;
    unsigned s = 0;
    for (unsigned i = 0; i <= glen_; i++) {
        if (i < glen_ && gbuf_[i] != '\n')
            continue;
        if (i == glen_ && s == i)
            break;
        unsigned e = i;
        if (e > s && gbuf_[e - 1] == '\r')
            e--;
        gbuf_[e] = 0;
        if (ngot_ < GOT_MAX)
            got_[ngot_++] = gbuf_ + s;
        else
            gover_ = 1;
        s = i + 1;
    }
}

// ------------------------------------------------------------ the run

static unsigned failures_;

static void mismatch(long long line, const char *want, const char *got) {
    failures_++;
    if (failures_ > 20)
        return;
    out("observe mismatch line=");
    if (line < 0)
        out("-");
    else
        dec(line);
    out(" want=");
    out(want ? want : "-");
    out(" got=");
    out(got ? got : "-");
    out("\n");
}

void entry(void) {
    if (probe_arg())
        probe_entry();
    long long code = run_probe();
    split_lines();
    // r2's compared lines and the child's, in order.
    unsigned a = 0, b = 0, k = 0;
    for (;;) {
        const char *w = 0, *g = 0;
        while (a < NR2 && !(w = normalize(R2[a], wnorm_)))
            a++;
        while (b < ngot_ && !(g = normalize(got_[b], gnorm_)))
            b++;
        if (!w && !g)
            break;
        k++;
        if (!w || !g || !same(w, g))
            mismatch(w ? (long long)k : -1, w ? R2[a] : 0, g ? got_[b] : 0);
        if (w)
            a++;
        if (g)
            b++;
    }
    out("compared lines=");
    dec(k);
    out("\n");
    if (gover_) {
        failures_++;
        out("observe mismatch output-too-long\n");
    }
    if (code != 0) {
        failures_++;
        out("observe mismatch child-exit=");
        if (code == -1)
            out("not-started");
        else if (code == -2)
            out("timeout");
        else
            dec(code);
        out("\n");
    }
    if (failures_) {
        out("m9 resupdate: fail ");
        dec(failures_);
        out("\n");
        ExitProcess(1);
    }
    out("m9 resupdate: pass\n");
    ExitProcess(0);
}
