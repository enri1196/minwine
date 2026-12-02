// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 41 slice 1 (D666 items 3, 6, 7): an observation-only probe of
// resource language fallback, MUI satellite paths, the RT_MUI configuration
// resource, ntdll's private resource helpers and indirect strings, on
// native Windows (run r1) and under minwine for comparison. No verdict and
// no golden: every line is "observe <family>-<key> <values...>" and the
// program exits 0. NTSTATUS, HRESULT, flags and LANGIDs print in hex,
// counts and sizes in decimal, strings with spaces and non-printables as
// \uXXXX. Pointers and handles never print: a pointer prints as where it
// points (null, sentinel, image-self+<offset>, image-other, mapped-self,
// mapped-other, private-..., unmapped). Paths print relative to
// %SystemRoot% ("%SystemRoot%\..."), to the work directory ("<work>\...")
// or as "<other>\<file name>".
//
// Every function outside kernel32's link-time set is resolved at run time;
// a missing one prints "observe missing <name>" once and its calls return 0
// (the private ntdll ones print "observe ldrres-<name> missing" and are
// skipped). The probe writes its resource DLL with
// tests/fixtures/task41/pe_writer.h into "m9_mui_probe.tmp" under the
// current directory and removes it at the end.
//
// The generated DLL (<work>\m9mui.dll, ImageBase 0x180000000; r1 wrote
// 0x500000000 with relocations stripped, which 26100 refused with 487, so
// fallback, ldrres-gen and the generated-DLL lines of the other families
// first run on Windows in probe r2, D667 item 7):
//   type "LANGTAG", data "lang=<LLLL> id=<n>":
//     id 1 in 0000 0400 0409 0809 0410 0407; id 2 in 0407 0809; id 3 in 0410;
//     id 4 in 0400 0809; id 5 in 0000; id 6 in 0407
//   RT_STRING, each string "<LLLL>:<id>":
//     block 1 (ids 0-15) in all six: id 1 in all, id 2 only in 0407 and
//     0809, id 3 only in 0000; block 2 (ids 16-31, id 16) in 0410 0407;
//     block 3 (ids 32-47, id 32) in 0809
// so the language a call returned is read from the data (<LLLL>).
//
// Lines, family by family (each family runs in its own thread, at most
// 60 s; "observe begin <family>" first, "observe family-exception <family>
// <code>" if one escapes):
//
// fallback (settings: default, thread-list = SetThreadPreferredUILanguages
// it-IT;de-DE;en-GB, thread-ui = SetThreadUILanguage 0x0410, process-list =
// SetProcessPreferredUILanguages de-DE):
//   observe fallback-set-<setting> <ret> <error> [n=<count>|before=<langid>]
//   observe fallback-unset-<setting> <ret> <error>
//   observe fallback-<setting>-threadui <GetThreadUILanguage hex>
//   observe fallback-<setting>-findres <id>:<LLLL>|-<error> ...        (FindResourceW, LANGTAG ids 1-7)
//   observe fallback-<setting>-findresex-<id> <lang>:<LLLL>|-<error> ... (FindResourceExW, LANGTAG)
//   observe fallback-<setting>-findstr <block>:<LLLL>|-<error> ...      (FindResourceW, RT_STRING blocks 1-4)
//   observe fallback-<setting>-findstrex-<block> <lang>:<LLLL>|-<error> ...
//   observe fallback-<setting>-<fn> <id>:<ret>:<text>|<id>:0!<error> ...
//     fn: lsw-user32 lsa-user32 lsw-kernelbase lsa-kernelbase lsbw lsbexw
//     (LoadStringW/A, LoadStringBaseW, LoadStringBaseExW), string ids
//     1 2 3 5 16 32 48, buffer 64
//   observe fallback-<setting>-ldrfind-<what> <lang>:<LLLL>|!<NTSTATUS> ...
//     (LdrFindResource_U then LdrAccessResource; what: tag<id> or str<block>)
//   observe fallback-<setting>-rtlls-<lang> <id>:st=<hex>,len=<n>,text=<..>,lname=<..>,llen=<n> ...
//     (RtlLoadString; lang: null, de-DE, it-IT)
//   observe fallback-lsbexw-lang410 ...  (LoadStringBaseExW with a fifth argument 0x0410; a guess, see below)
//
// muipath (GetFileMUIPath; files: kernelbase (full path), kernelbase-rel
// ("kernelbase.dll"), ntdll, exe (this program), gen, missing):
//   observe muipath-<file>-<flags> <i> r=<ret> e=<error> lang=<text> lcch=<n> path=<path> pcch=<n> en=<n|large>
//   observe muipath-<file>-sizeq|short|nolang|in-<lang> ... (same fields)
// muiinfo (GetFileMUIInfo with each flag; same files):
//   observe muiinfo-<file>-<flags> sizeq r=<ret> e=<error> cb=<n>
//   observe muiinfo-<file>-<flags> r=<ret> e=<error> cb=<n> size=<n> ver=<n> type=<hex> cks=<hex> scks=<hex> lang=<text>
//   observe muiinfo-<file>-<flags>-types main=<size>@<off>:<ids> mainnames@<off>:<names> mui=<size>@<off>:<ids> muinames@<off>:<names>
//
// muiconfig (RT_MUI = type "MUI", id 1; files: kernelbase, satellite):
//   observe muiconfig-<file>-path <path> [r=<GetFileMUIPath ret> e=<error>]
//   observe muiconfig-<file> via=raw read=<0|error> pe=<1|0|-1> found=<yes|no> lang=<hex> size=<n> cp=<n>
//   observe muiconfig-<file>-dw-<offset> <value hex>         (each DWORD of the first 0x88 bytes)
//   observe muiconfig-<file>-pair-<i> at=<off> off=<hex> size=<n> in-range=<yes|no> utf16=<text>
//     (the DWORDs at 0x48+8i read as offset/size, phnt's MUI_RC_CONFIG reading; an interpretation to check)
//   observe muiconfig-<file>-row-<offset> <16 bytes hex>     (the rest, at most 64 rows)
//   observe muiconfig-<file>-image found=<yes|-error> size=<n> same=<yes|no>   (FindResourceW on the loaded kernelbase)
//   observe muiconfig-<file>-datafile load=<ok|-error> found=<yes|-error> size=<n> same=<yes|no>
//
// ldrres (modules: kernelbase (resources msg = RT_MESSAGETABLE 1, mui =
// "MUI" 1), gen (tag = LANGTAG 1, str = RT_STRING 1)):
//   observe ldrres-<module>-<res>-find-<flags>[-<lang>] st=<hex>|exc:<code> buf=<where> len=<n|sentinel> culture=<text> clen=<n|sentinel> data=<LLLL|hex8> same=<yes|no>
//   observe ldrres-<module>-<res>-search-<variant> (LdrResSearchResource, same fields)
//   observe ldrres-<module>-<res>-dir st=... dir=<where> named=<n> ids=<n> keys=<hex,...> culture=.. clen=..
//   observe ldrres-<module>-release-<flags> st=<hex>|exc:<code>
//   observe ldrres-<module>-rcconfig-<len>-<alt> st=... out=<where>|data first=<dwords hex>
//   observe ldrres-<module>-mapsize-<arg> size=<n|sentinel> eq-image=<yes|no>|exc:<code>
//   observe ldrres-<module>-resdir st=... dir=<where> at-resource-rva=<yes|no> hdrs=<where> at-nt=<yes|no>
//   observe ldrres-<module>-loadalt[-<lang>] st=... base=<where> size=<n|sentinel>
//   observe ldrres-<module>-unloadalt[-ex] ret=<low byte hex>|exc:<code>
//   observe ldrres-<module>-after-unload found=<yes|-error>
//   observe ldrres-flushalt ret=<low byte hex>|exc:<code>
//   observe ldrres-enabled ret=<low byte hex>|exc:<code>
//   observe ldrres-<name> no-public-prototype export=<yes|no>
//
// indirect (SHLoadIndirectString from shlwapi and kernelbase,
// RegLoadMUIStringW/A from advapi32 on values of a key
// HKCU\Software\m9_mui_probe the probe creates and deletes):
//   observe indirect-sh-<impl>-<key>[-cch<n>] hr=<hex> text=<text>
//   observe indirect-reg-<key>[-<variant>] ret=<error> cb=<n|sentinel> text=<text>
//   observe indirect-rega-<key> ret=<error> cb=<n|sentinel> text=<text>
//
// Probe r2 (D667 item 7) adds two families after r1's; r1's lines are
// unchanged, except that the generated DLL now loads, so fallback and
// ldrres-gen print their lines instead of "load-gen 487".
//
// satellite: MUI satellites the probe writes in "m9_mui_probe.sat" under
// the current directory (paths print as "<sat>\..."), removed at the end.
//   observe satellite-process-clear <ret> <error> n=<count>   (SetProcessPreferredUILanguages NULL)
//   observe satellite-realmui-path <path>       (kernelbase.dll's satellite, GetFileMUIPath)
//   observe satellite-realmui load=<ok|-error> found=<yes|-error> size=<n>
//   observe satellite-realmui-dw-<offset>|pair-<i>|row-<offset> ...   (as muiconfig; r1's raw read
//     could not parse the satellite, whose optional header is PE32, so it is read through a
//     LOAD_LIBRARY_AS_DATAFILE|AS_IMAGE_RESOURCE mapping)
//   observe satellite-<v>-write <0|error|-1>
//   observe satellite-<v>-muiinfo-<ln|it|de>-<flags> ...   (GetFileMUIInfo, muiinfo's lines)
//   per setting <s> (default; thread-it, thread-de, thread-fr =
//   SetThreadPreferredUILanguages it-IT, de-DE, fr-FR (no fr-FR satellite);
//   process-de = SetProcessPreferredUILanguages de-DE), the LN file loaded
//   afresh by LoadLibraryW:
//     observe satellite-<v>-<s>-set|unset <ret> <error> n=<count>   (unset: the list NULL)
//     observe satellite-<v>-<s>-load <ok|null> <error>
//     observe satellite-<v>-<s>-tui <GetThreadUILanguage>
//     observe satellite-<v>-<s>-muipath-<flags|in-<lang>> <i> r= e= lang= lcch= path= pcch= en=   (muipath's fields)
//     observe satellite-<v>-<s>-findres <M9TAG 1 text> str:<RT_STRING 1 first string> main:<M9MAIN 1 text>
//       (FindResourceW; "-<error>" when not found)
//     observe satellite-<v>-<s>-findresex <lang>:<text>|-<error> ...   (FindResourceExW, M9TAG 1)
//     observe satellite-<v>-<s>-findstrex <lang>:<first string>|-<error> ...   (RT_STRING block 1)
//     observe satellite-<v>-<s>-lsw-<user32|kernelbase> <id>:<ret>:<text>|<id>:0!<error> ...  (LoadStringW, ids 1-6)
//     observe satellite-<v>-<s>-ldrres-<lang> st= buf=<where> len= culture= clen= data=<text>
//       (LdrResFindResource M9TAG 1, flags 0)
//     observe satellite-<v>-<s>-loadalt[-<lang>] st= base=<where> size=   (LdrLoadAlternateResourceModule(Ex))
//     observe satellite-<v>-<s>-unloadalt ret=<hex>; observe satellite-<v>-<s>-free <ret> <error>
//   then cached-default/cached-it: the LN loaded once, searched under the
//   default list, then under thread list it-IT without reloading.
//   observe satellite-flushalt ret=<hex>; observe satellite-cleanup <failures> <first error>
// The files, for each variant <v> (int: m9sat.dll, ultimate fallback
// location 1; ext: m9satx.dll, location 2, kernelbase.dll's value):
//   <sat>\<ln>        language-neutral: "MUI" 1 lang 0409 (the LN
//                     configuration), "M9MAIN" 1 0000 "main:0000", "M9TAG" 1 in
//                     0000 "ln:0000" and 0409 "ln:0409", RT_STRING block 1 in
//                     0000 (1 "ln-0000:1", 5 "ln-0000:5") and 0409 (1
//                     "ln-0409:1", 2 "ln-0409:2")
//   <sat>\it-IT\<ln>.mui "MUI" 1 0410 (the satellite configuration), "M9TAG" 1
//                     0410 "sat:it-IT", RT_STRING block 1 0410 (1 "it-IT:1",
//                     3 "it-IT:3")
//   <sat>\de-DE\<ln>.mui the same in 0407 ("sat:de-DE", "de-DE:1", 4 "de-DE:4")
// all written by pe_writer.h (PE32+, ImageBase 0x180000000).
//
// The RT_MUI configuration written (r1's muiconfig dump of kernelbase.dll,
// 216 bytes, gives every offset; the satellite's own bytes were not dumped
// by r1, only its size, 192, and its GetFileMUIInfo fields, so its layout
// is the LN one's read the same way, and r2's realmui lines check it):
//   0x00 signature 0xFECDFECD; 0x04 total length; 0x08 version 0x10000;
//   0x0c 0 (kernelbase: 0); 0x10 file type: 0x11 LN (kernelbase's value),
//   0x12 satellite (a guess: GetFileMUIInfo reports type 2 for the LN and
//   4 for the satellite); 0x14 system attributes 0; 0x18 ultimate fallback
//   location (kernelbase: 2); 0x1c 16-byte service checksum (GetFileMUIInfo's
//   pServiceChecksum in r1); 0x2c 16-byte checksum (pChecksum); the same two
//   in the LN file and its satellites (here 0x80..0x8f and 0x40..0x4f);
//   0x3c..0x53 zero; then offset/size pairs, offsets from the resource's
//   start, 0/0 when absent: 0x54 main type names, 0x5c main type IDs,
//   0x64 MUI type names, 0x6c MUI type IDs, 0x74 language name, 0x7c
//   ultimate fallback language name; 0x84 zero. The data follow from 0x88,
//   each item at the next 8-byte boundary in that order, and the length is
//   rounded up to 8 (kernelbase: 0x88 "MUI" 14, 0x98 {0x10} 4, 0xa0
//   "MOFDATA","MUI" 30, 0xc0 {0xb,0x10} 8, 0xc8 "en-US" 12, length 0xd8). A
//   type name list is the names, each with its NUL, then three more NUL
//   units ("MUI" is 14 bytes); an ID list is DWORDs; a language name is the
//   name and its NUL.
//   LN file:   main names "M9MAIN","MUI"; MUI names "M9TAG","MUI"; MUI IDs
//              {6}; no main IDs; no language; fallback "en-US" (224 bytes).
//   Satellite: no main lists; MUI names "M9TAG","MUI"; MUI IDs {6};
//              language "it-IT" or "de-DE"; no fallback (192 bytes: the
//              size r1 saw for kernelbase.dll's en-US satellite, whose
//              lists have the same shape).
//
// loadcheck: why r1's generated DLL failed with 487. Images with the same
// resources as the generated DLL, under <work>\lc<i>.dll: r1's headers at
// 0x500000000 and at 0x180000000 (PW_R1), r2's headers with
// RELOCS_STRIPPED and no relocation directory (PW_STRIPPED), r2's with no
// relocation directory (PW_NORELOC), and r2's at both bases:
//   observe loadcheck-<variant> base-free=<yes|no> load=<ok|null> e=<error> st=<RtlGetLastNtStatus>
//       [at-base=<yes|no> res=<LANGTAG 1 language>] deleted=<1|0>
//   (base-free: VirtualQuery of the ImageBase before the load says MEM_FREE.)
//
// Private ntdll prototypes (D666 item 6), all from phnt
// (github.com/winsiderss/phnt, ntldr.h and ntrtl.h, master, fetched
// 2026-12-02); every call is under __try, out-pointers start as sentinels:
//   NTSTATUS LdrResFindResource(PVOID DllHandle, PCWSTR Type, PCWSTR Name,
//       PCWSTR Language, PVOID *ResourceBuffer, PSIZE_T ResourceLength,
//       PVOID CultureName, PULONG CultureNameLength, ULONG Flags)
//   NTSTATUS LdrResFindResourceDirectory(PVOID DllHandle, PCWSTR Type,
//       PCWSTR Name, PIMAGE_RESOURCE_DIRECTORY *ResourceDirectory,
//       PVOID CultureName, PULONG CultureNameLength, ULONG Flags)
//   NTSTATUS LdrResSearchResource(PVOID DllHandle, PULONG_PTR ResourcePath,
//       ULONG ResourcePathCount, ULONG Flags, PVOID *ResourceBuffer,
//       PSIZE_T ResourceLength, PWSTR CultureName, PULONG CultureNameLength)
//   NTSTATUS LdrResGetRCConfig(PVOID DllHandle, SIZE_T Length,
//       PMUI_RC_CONFIG *Config, ULONG Flags, BOOLEAN AlternateResource)
//     (Config passed as a 1 KiB sentinel buffer, so a copy or a pointer
//     both fit)
//   NTSTATUS LdrResRelease(PVOID DllHandle, PCWSTR CultureNameOrId, ULONG Flags)
//   VOID LdrpResGetMappingSize(PVOID BaseAddress, PSIZE_T Size, ULONG Flags,
//       BOOLEAN GetFileSizeFromLoadAsDataTable)
//   NTSTATUS LdrpResGetResourceDirectory(PVOID DllHandle, SIZE_T Size,
//       ULONG Flags, PIMAGE_RESOURCE_DIRECTORY *ResourceDirectory,
//       PIMAGE_NT_HEADERS *OutHeaders)
//   NTSTATUS LdrLoadAlternateResourceModule(PVOID DllHandle, PVOID *BaseAddress,
//       SIZE_T *Size, ULONG Flags)
//   NTSTATUS LdrLoadAlternateResourceModuleEx(PVOID DllHandle, LANGID LanguageId,
//       PVOID *BaseAddress, SIZE_T *Size, ULONG Flags)
//   BOOLEAN LdrUnloadAlternateResourceModule(PVOID DllHandle)
//   BOOLEAN LdrUnloadAlternateResourceModuleEx(PVOID DllHandle, ULONG Flags)
//   BOOLEAN LdrFlushAlternateResourceModules(VOID)
//   NTSTATUS LdrFindResource_U(PVOID DllHandle, PULONG_PTR ResourcePath,
//       ULONG Count, PIMAGE_RESOURCE_DATA_ENTRY *ResourceDataEntry)
//   NTSTATUS LdrAccessResource(PVOID DllHandle, PIMAGE_RESOURCE_DATA_ENTRY Entry,
//       PVOID *ResourceBuffer, ULONG *ResourceLength)
//   NTSTATUS RtlLoadString(PVOID DllHandle, ULONG StringId, PCWSTR StringLanguage,
//       ULONG Flags, PCWSTR *ReturnString, PUSHORT ReturnStringLen,
//       PWSTR ReturnLanguageName, PULONG ReturnLanguageLen)
// No public prototype (phnt and the ReactOS NDK have none): LdrRscIsTypeExist,
// LdrSetMUICacheType, LdrAccessOutOfProcessResource are not called (a
// "no-public-prototype" line); LdrAlternateResourcesEnabled is called as a
// getter with four zero register arguments (zeros, so a pointer argument it
// might take faults under __try instead of writing), its low byte printed.
// kernel32's LoadStringBaseW/LoadStringBaseExW have no public declaration
// either: they are called with LoadStringW's four arguments (Ex with a
// fifth, 0), and once with a fifth argument 0x0410, all under __try with a
// sentinel buffer, so a wrong guess shows.

#include "m9probe.h"
#include "../fixtures/task41/pe_writer.h"

// ------------------------------------------------------------ declarations

typedef BOOL(WINAPI *set_langs_fn)(DWORD, PCZZWSTR, PULONG);
typedef LANGID(WINAPI *set_ui_fn)(LANGID);
typedef LANGID(WINAPI *get_ui_fn)(void);
typedef BOOL(WINAPI *mui_path_fn)(DWORD, PCWSTR, PWSTR, PULONG, PWSTR, PULONG, PULONGLONG);
typedef BOOL(WINAPI *mui_info_fn)(DWORD, PCWSTR, PFILEMUIINFO, DWORD *);
typedef int(WINAPI *loadstrw_fn)(HINSTANCE, UINT, LPWSTR, int);
typedef int(WINAPI *loadstra_fn)(HINSTANCE, UINT, LPSTR, int);
typedef int(WINAPI *loadstrex_fn)(HINSTANCE, UINT, LPWSTR, int, ULONG_PTR);
typedef HRESULT(WINAPI *shload_fn)(LPCWSTR, LPWSTR, UINT, void **);
typedef LONG(WINAPI *regmuiw_fn)(HKEY, LPCWSTR, LPWSTR, DWORD, LPDWORD, DWORD, LPCWSTR);
typedef LONG(WINAPI *regmuia_fn)(HKEY, LPCSTR, LPSTR, DWORD, LPDWORD, DWORD, LPCSTR);
typedef LONG(WINAPI *regcreate_fn)(HKEY, LPCWSTR, DWORD, LPWSTR, DWORD, REGSAM, LPSECURITY_ATTRIBUTES, PHKEY, LPDWORD);
typedef LONG(WINAPI *regset_fn)(HKEY, LPCWSTR, DWORD, DWORD, const BYTE *, DWORD);
typedef LONG(WINAPI *regclose_fn)(HKEY);
typedef LONG(WINAPI *regdel_fn)(HKEY, LPCWSTR);

typedef LONG(NTAPI *ldr_find_u_fn)(PVOID, PULONG_PTR, ULONG, PIMAGE_RESOURCE_DATA_ENTRY *);
typedef LONG(NTAPI *ldr_access_fn)(PVOID, PIMAGE_RESOURCE_DATA_ENTRY, PVOID *, ULONG *);
typedef LONG(NTAPI *rtl_load_string_fn)(PVOID, ULONG, PCWSTR, ULONG, PCWSTR *, PUSHORT, PWSTR, PULONG);
typedef LONG(NTAPI *res_find_fn)(PVOID, PCWSTR, PCWSTR, PCWSTR, PVOID *, PSIZE_T, PVOID, PULONG, ULONG);
typedef LONG(NTAPI *res_find_dir_fn)(PVOID, PCWSTR, PCWSTR, PIMAGE_RESOURCE_DIRECTORY *, PVOID, PULONG, ULONG);
typedef LONG(NTAPI *res_search_fn)(PVOID, PULONG_PTR, ULONG, ULONG, PVOID *, PSIZE_T, PWSTR, PULONG);
typedef LONG(NTAPI *res_rcconfig_fn)(PVOID, SIZE_T, PVOID, ULONG, BOOLEAN);
typedef LONG(NTAPI *res_release_fn)(PVOID, PCWSTR, ULONG);
typedef void(NTAPI *res_mapsize_fn)(PVOID, PSIZE_T, ULONG, BOOLEAN);
typedef LONG(NTAPI *res_getdir_fn)(PVOID, SIZE_T, ULONG, PIMAGE_RESOURCE_DIRECTORY *, PIMAGE_NT_HEADERS *);
typedef LONG(NTAPI *load_alt_fn)(PVOID, PVOID *, SIZE_T *, ULONG);
typedef LONG(NTAPI *load_alt_ex_fn)(PVOID, LANGID, PVOID *, SIZE_T *, ULONG);
typedef BOOLEAN(NTAPI *unload_alt_fn)(PVOID);
typedef BOOLEAN(NTAPI *unload_alt_ex_fn)(PVOID, ULONG);
typedef ULONG_PTR(NTAPI *zero4_fn)(ULONG_PTR, ULONG_PTR, ULONG_PTR, ULONG_PTR);

static HMODULE k32_, kb_, nt_, u32_, shlw_, adv_;

static set_langs_fn SetThreadPreferredUILanguages_, SetProcessPreferredUILanguages_;
static set_ui_fn SetThreadUILanguage_;
static get_ui_fn GetThreadUILanguage_;
static mui_path_fn GetFileMUIPath_;
static mui_info_fn GetFileMUIInfo_;
static loadstrw_fn LoadStringW_u32, LoadStringW_kb, LoadStringBaseW_;
static loadstra_fn LoadStringA_u32, LoadStringA_kb;
static loadstrex_fn LoadStringBaseExW_;
static shload_fn SHLoad_shlwapi, SHLoad_kb;
static regmuiw_fn RegLoadMUIStringW_;
static regmuia_fn RegLoadMUIStringA_;
static regcreate_fn RegCreateKeyExW_;
static regset_fn RegSetValueExW_;
static regclose_fn RegCloseKey_;
static regdel_fn RegDeleteKeyW_;

static ldr_find_u_fn LdrFindResource_U_;
static ldr_access_fn LdrAccessResource_;
static rtl_load_string_fn RtlLoadString_;
static res_find_fn LdrResFindResource_;
static res_find_dir_fn LdrResFindResourceDirectory_;
static res_search_fn LdrResSearchResource_;
static res_rcconfig_fn LdrResGetRCConfig_;
static res_release_fn LdrResRelease_;
static res_mapsize_fn LdrpResGetMappingSize_;
static res_getdir_fn LdrpResGetResourceDirectory_;
static load_alt_fn LdrLoadAlternateResourceModule_;
static load_alt_ex_fn LdrLoadAlternateResourceModuleEx_;
static unload_alt_fn LdrUnloadAlternateResourceModule_;
static unload_alt_ex_fn LdrUnloadAlternateResourceModuleEx_;
static zero4_fn LdrFlushAlternateResourceModules_, LdrAlternateResourcesEnabled_;

#define IS_MISSING(f) ((void *)(f) == (void *)missing_fn)
#define SENT_PTR ((void *)0xCCCCCCCCCCCCCCCCull)
#define SENT_SIZE ((SIZE_T)0xCCCCCCCCCCCCCCCCull)
#define SENT_U32 0xCCCCCCCCu

// ------------------------------------------------------------ text

static WCHAR sysroot[MAX_PATH], sysdir[MAX_PATH], workdir[MAX_PATH], gen_path[MAX_PATH], exe_path[MAX_PATH];
static WCHAR kb_path[MAX_PATH], nt_path[MAX_PATH], missing_path[MAX_PATH];
static unsigned sysroot_n, workdir_n;
static WCHAR satdir[MAX_PATH];
static unsigned satdir_n;

static WCHAR wlow(WCHAR c) {
    return c >= 'A' && c <= 'Z' ? (WCHAR)(c + 32) : c;
}

static int wpre(const WCHAR *p, const WCHAR *pre, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (wlow(p[i]) != wlow(pre[i]))
            return 0;
    return 1;
}

/// UTF-16 text: printable ASCII but space as is, other units \uXXXX.
static void put_w(const WCHAR *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    if (n == 0)
        out("(empty)");
    for (unsigned i = 0; i < n; i++) {
        WCHAR c = s[i];
        if (c > 0x20 && c < 0x7f) {
            char ch = (char)c;
            out_n(&ch, 1);
        } else {
            char t[6] = {'\\', 'u', d[(c >> 12) & 15], d[(c >> 8) & 15], d[(c >> 4) & 15], d[c & 15]};
            out_n(t, 6);
        }
    }
}

/// Bytes as text (each byte one unit).
static void put_a(const char *s, unsigned n) {
    static const char d[] = "0123456789abcdef";
    if (n == 0)
        out("(empty)");
    for (unsigned i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c > 0x20 && c < 0x7f) {
            out_n((const char *)&c, 1);
        } else {
            char t[6] = {'\\', 'u', '0', '0', d[c >> 4], d[c & 15]};
            out_n(t, 6);
        }
    }
}

/// A NUL-terminated text of at most `max` units; "(unterminated)" if the
/// sentinel 0xAAAA or the limit comes first.
static void put_wz(const WCHAR *s, unsigned max) {
    if (max && s[0] == 0xAAAA) {
        out("sentinel");
        return;
    }
    unsigned n = 0;
    while (n < max && s[n] && s[n] != 0xAAAA)
        n++;
    if (n < max && s[n] == 0)
        put_w(s, n);
    else {
        put_w(s, n);
        out("(unterminated)");
    }
}

/// A path relative to the work directory or %SystemRoot%, else its file name.
static void put_path(const WCHAR *p, unsigned n) {
    if (satdir_n && n >= satdir_n && wpre(p, satdir, satdir_n) && (n == satdir_n || p[satdir_n] == '\\')) {
        out("<sat>");
        put_w(p + satdir_n, n - satdir_n);
    } else if (workdir_n && n >= workdir_n && wpre(p, workdir, workdir_n) && (n == workdir_n || p[workdir_n] == '\\')) {
        out("<work>");
        put_w(p + workdir_n, n - workdir_n);
    } else if (sysroot_n && n >= sysroot_n && wpre(p, sysroot, sysroot_n) && (n == sysroot_n || p[sysroot_n] == '\\')) {
        out("%SystemRoot%");
        put_w(p + sysroot_n, n - sysroot_n);
    } else {
        unsigned b = n;
        while (b && p[b - 1] != '\\' && p[b - 1] != '/' && p[b - 1] != ':')
            b--;
        if (b == 0)
            put_w(p, n);
        else {
            out("<other>\\");
            put_w(p + b, n - b);
        }
    }
}

static void put_pathz(const WCHAR *p, unsigned max) {
    if (max && p[0] == 0xAAAA) {
        out("sentinel");
        return;
    }
    unsigned n = 0;
    while (n < max && p[n] && p[n] != 0xAAAA)
        n++;
    if (n == 0)
        out("(empty)");
    else
        put_path(p, n);
    if (n == max || p[n] != 0)
        out("(unterminated)");
}

static void put_hex4(unsigned v) {
    static const char d[] = "0123456789abcdef";
    char t[4] = {d[(v >> 12) & 15], d[(v >> 8) & 15], d[(v >> 4) & 15], d[v & 15]};
    out_n(t, 4);
}

static void wfill(WCHAR *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        p[i] = 0xAAAA;
}

static WCHAR *wcat(WCHAR *d, const WCHAR *s) {
    return wput(d, s);
}

static char keybuf_[4][128];
static unsigned keynext_;
/// "a-b[-c]" in a rotating buffer.
static const char *key3(const char *a, const char *b, const char *c) {
    char *k = keybuf_[keynext_++ & 3];
    unsigned n = 0;
    for (const char *s = a; s && *s && n < 120; s++)
        k[n++] = *s;
    if (b && *b) {
        k[n++] = '-';
        for (const char *s = b; *s && n < 120; s++)
            k[n++] = *s;
    }
    if (c && *c) {
        k[n++] = '-';
        for (const char *s = c; *s && n < 125; s++)
            k[n++] = *s;
    }
    k[n] = 0;
    return k;
}

/// Where a pointer points, relative to module `mod` (never its value).
static void put_where(const void *p, const void *mod) {
    if (!p) {
        out("null");
        return;
    }
    if (p == SENT_PTR) {
        out("sentinel");
        return;
    }
    MEMORY_BASIC_INFORMATION mb;
    if (!VirtualQuery(p, &mb, sizeof mb) || mb.State != MEM_COMMIT) {
        out("unmapped");
        return;
    }
    out(mb.Type == MEM_IMAGE ? "image" : mb.Type == MEM_MAPPED ? "mapped" : mb.Type == MEM_PRIVATE ? "private" : "other");
    ULONG_PTR m = (ULONG_PTR)mod & ~(ULONG_PTR)3;
    if (m && mb.AllocationBase == (void *)m) {
        out("-self+");
        out(numx((ULONG_PTR)p - m));
    } else
        out("-other");
}

static int readable(const void *p) {
    if (!p || p == SENT_PTR)
        return 0;
    MEMORY_BASIC_INFORMATION mb;
    return VirtualQuery(p, &mb, sizeof mb) && mb.State == MEM_COMMIT &&
           !(mb.Protect & (PAGE_NOACCESS | PAGE_GUARD));
}

// ------------------------------------------------------------ the generated DLL

static const unsigned L6[6] = {0x0000, 0x0400, 0x0409, 0x0809, 0x0410, 0x0407};

static char tagdata[16][24];
static unsigned char strdata[12][256];
static pw_res gen_res[32];
static unsigned gen_n;

static void hex4_into(char *d, unsigned v) {
    static const char x[] = "0123456789abcdef";
    d[0] = x[(v >> 12) & 15];
    d[1] = x[(v >> 8) & 15];
    d[2] = x[(v >> 4) & 15];
    d[3] = x[v & 15];
}

static unsigned tag_n;
static void add_tag(unsigned id, unsigned lang) {
    char *d = tagdata[tag_n++];
    const char *pre = "lang=";
    unsigned n = 0;
    while (pre[n])
        d[n] = pre[n], n++;
    hex4_into(d + n, lang);
    n += 4;
    d[n++] = ' ';
    d[n++] = 'i';
    d[n++] = 'd';
    d[n++] = '=';
    d[n++] = (char)('0' + id);
    pw_res *r = &gen_res[gen_n++];
    r->type_s = L"LANGTAG";
    r->type_id = 0;
    r->name_s = 0;
    r->name_id = id;
    r->lang = lang;
    r->data = d;
    r->size = n;
}

static unsigned str_n;
/// Block `block` in `lang`, with the given string ids (within the block)
/// non-empty, each "<LLLL>:<id>".
static void add_block(unsigned block, unsigned lang, const unsigned *ids, unsigned nids) {
    unsigned char *d = strdata[str_n++];
    unsigned at = 0;
    for (unsigned slot = 0; slot < 16; slot++) {
        unsigned id = (block - 1) * 16 + slot;
        int present = 0;
        for (unsigned i = 0; i < nids; i++)
            if (ids[i] == id)
                present = 1;
        if (!present) {
            pw16(d, at, 0);
            at += 2;
            continue;
        }
        char t[12];
        hex4_into(t, lang);
        unsigned n = 4;
        t[n++] = ':';
        if (id >= 10)
            t[n++] = (char)('0' + id / 10);
        t[n++] = (char)('0' + id % 10);
        pw16(d, at, n);
        for (unsigned i = 0; i < n; i++)
            pw16(d, at + 2 + 2 * i, (unsigned char)t[i]);
        at += 2 + 2 * n;
    }
    pw_res *r = &gen_res[gen_n++];
    r->type_s = 0;
    r->type_id = 6;
    r->name_s = 0;
    r->name_id = block;
    r->lang = lang;
    r->data = d;
    r->size = at;
}

static int write_file(const WCHAR *path, const void *data, unsigned n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if (f == INVALID_HANDLE_VALUE)
        return (int)GetLastError();
    DWORD w = 0;
    BOOL ok = WriteFile(f, data, n, &w, 0) && w == n;
    DWORD e = GetLastError();
    CloseHandle(f);
    return ok ? 0 : (int)e;
}

static int make_gen(void) {
    for (unsigned i = 0; i < 6; i++)
        add_tag(1, L6[i]);
    add_tag(2, 0x0407);
    add_tag(2, 0x0809);
    add_tag(3, 0x0410);
    add_tag(4, 0x0400);
    add_tag(4, 0x0809);
    add_tag(5, 0x0000);
    add_tag(6, 0x0407);
    for (unsigned i = 0; i < 6; i++) {
        unsigned ids[3], n = 0;
        ids[n++] = 1;
        if (L6[i] == 0x0407 || L6[i] == 0x0809)
            ids[n++] = 2;
        if (L6[i] == 0x0000)
            ids[n++] = 3;
        add_block(1, L6[i], ids, n);
    }
    static const unsigned id16[1] = {16}, id32[1] = {32};
    add_block(2, 0x0410, id16, 1);
    add_block(2, 0x0407, id16, 1);
    add_block(3, 0x0809, id32, 1);
    if (!pw_build(0, 0x180000000ull, gen_res, gen_n))
        return -1;
    return write_file(gen_path, pw_file, pw_len);
}

/// The language a resource's data names: "lang=LLLL" (kind 0) or the
/// first non-empty string "LLLL:<id>" of a string block (kind 1).
static void put_lang_of(const void *p, unsigned n, int kind) {
    const unsigned char *d = (const unsigned char *)p;
    if (!d) {
        out("nodata");
        return;
    }
    if (kind == 0) {
        if (n >= 9 && d[0] == 'l' && d[4] == '=') {
            out_n((const char *)d + 5, 4);
            return;
        }
        out("?");
        return;
    }
    unsigned at = 0;
    for (unsigned slot = 0; slot < 16 && at + 2 <= n; slot++) {
        unsigned l = pr16(d, at);
        if (l && at + 2 + 2 * l <= n && l >= 4) {
            char t[4];
            for (unsigned i = 0; i < 4; i++)
                t[i] = (char)pr16(d, at + 2 + 2 * i);
            out_n(t, 4);
            return;
        }
        at += 2 + 2 * l;
    }
    out("?");
}

// ------------------------------------------------------------ fallback

static HMODULE gen_;

static const unsigned EXL[11] = {0x0000, 0x0400, 0x0800, 0x0409, 0x0809, 0x0410, 0x0407, 0x040c, 0x0009, 0x0007, 0x0c09};
static const unsigned LDRL[7] = {0x0000, 0x0400, 0x0409, 0x0809, 0x0410, 0x0407, 0x040c};
static const unsigned SIDS[7] = {1, 2, 3, 5, 16, 32, 48};

static void tok_found(HMODULE h, HRSRC r, int kind) {
    if (!r) {
        out("-");
        out(num(GetLastError()));
        return;
    }
    HGLOBAL g = LoadResource(h, r);
    put_lang_of(g ? LockResource(g) : 0, SizeofResource(h, r), kind);
}

static WCHAR lsw[80];
static char lsa[80];

static void ls_line(const char *setting, const char *fn, int which) {
    const void *f = which == 0   ? (const void *)LoadStringW_u32
                    : which == 1 ? (const void *)LoadStringA_u32
                    : which == 2 ? (const void *)LoadStringW_kb
                    : which == 3 ? (const void *)LoadStringA_kb
                    : which == 4 ? (const void *)LoadStringBaseW_
                                 : (const void *)LoadStringBaseExW_;
    if (IS_MISSING(f)) {
        obs_s("fallback", key3(setting, fn, 0), "missing");
        return;
    }
    head("fallback", key3(setting, fn, 0));
    for (unsigned i = 0; i < 7; i++) {
        if (i)
            out(" ");
        int r = 0;
        DWORD exc = 0;
        wfill(lsw, 80);
        fill(lsa, 80, 0xAA);
        SetLastError(0);
        __try {
            switch (which) {
            case 0: r = LoadStringW_u32(gen_, SIDS[i], lsw, 64); break;
            case 1: r = LoadStringA_u32(gen_, SIDS[i], lsa, 64); break;
            case 2: r = LoadStringW_kb(gen_, SIDS[i], lsw, 64); break;
            case 3: r = LoadStringA_kb(gen_, SIDS[i], lsa, 64); break;
            case 4: r = LoadStringBaseW_(gen_, SIDS[i], lsw, 64); break;
            case 5: r = LoadStringBaseExW_(gen_, SIDS[i], lsw, 64, 0); break;
            default: r = LoadStringBaseExW_(gen_, SIDS[i], lsw, 64, 0x0410); break;
            }
        } __except (exc = GetExceptionCode(), 1) {
        }
        DWORD e = GetLastError();
        out(num(SIDS[i]));
        if (exc) {
            out(":exc:");
            out(numx(exc));
            continue;
        }
        out(":");
        out(num(r));
        if (r <= 0) {
            out("!");
            out(num(e));
            continue;
        }
        out(":");
        if (which == 1 || which == 3)
            put_a(lsa, r > 64 ? 64 : (unsigned)r);
        else
            put_w(lsw, r > 64 ? 64 : (unsigned)r);
    }
    out("\n");
}

static void ldr_line(const char *setting, const char *what, ULONG_PTR type, ULONG_PTR name, int kind) {
    head("fallback", key3(setting, "ldrfind", what));
    for (unsigned i = 0; i < 7; i++) {
        if (i)
            out(" ");
        put_hex4(LDRL[i]);
        out(":");
        ULONG_PTR path[3] = {type, name, LDRL[i]};
        PIMAGE_RESOURCE_DATA_ENTRY e = (PIMAGE_RESOURCE_DATA_ENTRY)SENT_PTR;
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = LdrFindResource_U_(gen_, path, 3, &e);
        } __except (exc = GetExceptionCode(), 1) {
        }
        if (exc) {
            out("exc:");
            out(numx(exc));
            continue;
        }
        if (st) {
            out("!");
            out(numx((unsigned)st));
            continue;
        }
        PVOID data = SENT_PTR;
        ULONG len = SENT_U32;
        __try {
            st = LdrAccessResource_(gen_, e, &data, &len);
        } __except (exc = GetExceptionCode(), 1) {
        }
        if (exc || st || !readable(data)) {
            out("access!");
            out(numx(exc ? exc : (unsigned)st));
            continue;
        }
        put_lang_of(data, len, kind);
    }
    out("\n");
}

static WCHAR rls_lname[128];

static void rtlls_line(const char *setting, const char *lkey, const WCHAR *lang) {
    head("fallback", key3(setting, "rtlls", lkey));
    for (unsigned i = 0; i < 7; i++) {
        if (i)
            out(" ");
        PCWSTR s = (PCWSTR)SENT_PTR;
        USHORT len = 0xCCCC;
        ULONG llen = 32;
        wfill(rls_lname, 128);
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = RtlLoadString_(gen_, SIDS[i], lang, 0, &s, &len, rls_lname, &llen);
        } __except (exc = GetExceptionCode(), 1) {
        }
        out(num(SIDS[i]));
        if (exc) {
            out(":exc:");
            out(numx(exc));
            continue;
        }
        out(":st=");
        out(numx((unsigned)st));
        out(",len=");
        out(len == 0xCCCC ? "sentinel" : num(len));
        out(",text=");
        if (readable(s) && len != 0xCCCC) {
            __try {
                put_w(s, len > 64 ? 64 : len);
            } __except (1) {
                out("(fault)");
            }
        } else {
            put_where(s, gen_);
        }
        out(",lname=");
        put_wz(rls_lname, 40);
        out(",llen=");
        out(llen == SENT_U32 ? "sentinel" : num(llen));
    }
    out("\n");
}

static void fallback_run(const char *s) {
    head("fallback", key3(s, "threadui", 0));
    out(numx(GetThreadUILanguage_()));
    out("\n");
    head("fallback", key3(s, "findres", 0));
    for (unsigned id = 1; id <= 7; id++) {
        if (id > 1)
            out(" ");
        out(num(id));
        out(":");
        SetLastError(0);
        tok_found(gen_, FindResourceW(gen_, MAKEINTRESOURCEW(id), L"LANGTAG"), 0);
    }
    out("\n");
    for (unsigned id = 1; id <= 6; id++) {
        head("fallback", key3(s, "findresex", num(id)));
        for (unsigned i = 0; i < 11; i++) {
            if (i)
                out(" ");
            put_hex4(EXL[i]);
            out(":");
            SetLastError(0);
            tok_found(gen_, FindResourceExW(gen_, L"LANGTAG", MAKEINTRESOURCEW(id), (WORD)EXL[i]), 0);
        }
        out("\n");
    }
    head("fallback", key3(s, "findstr", 0));
    for (unsigned b = 1; b <= 4; b++) {
        if (b > 1)
            out(" ");
        out(num(b));
        out(":");
        SetLastError(0);
        tok_found(gen_, FindResourceW(gen_, MAKEINTRESOURCEW(b), MAKEINTRESOURCEW(6)), 1);
    }
    out("\n");
    for (unsigned b = 1; b <= 3; b++) {
        head("fallback", key3(s, "findstrex", num(b)));
        for (unsigned i = 0; i < 11; i++) {
            if (i)
                out(" ");
            put_hex4(EXL[i]);
            out(":");
            SetLastError(0);
            tok_found(gen_, FindResourceExW(gen_, MAKEINTRESOURCEW(6), MAKEINTRESOURCEW(b), (WORD)EXL[i]), 1);
        }
        out("\n");
    }
    ls_line(s, "lsw-user32", 0);
    ls_line(s, "lsa-user32", 1);
    ls_line(s, "lsw-kernelbase", 2);
    ls_line(s, "lsa-kernelbase", 3);
    ls_line(s, "lsbw", 4);
    ls_line(s, "lsbexw", 5);
    if (IS_MISSING(LdrFindResource_U_) || IS_MISSING(LdrAccessResource_)) {
        obs_s("fallback", key3(s, "ldrfind", 0), "missing");
    } else {
        static const char *const tags[6] = {"tag1", "tag2", "tag3", "tag4", "tag5", "tag6"};
        for (unsigned id = 1; id <= 6; id++)
            ldr_line(s, tags[id - 1], (ULONG_PTR)L"LANGTAG", id, 0);
        ldr_line(s, "str1", 6, 1, 1);
        ldr_line(s, "str2", 6, 2, 1);
        ldr_line(s, "str3", 6, 3, 1);
    }
    if (IS_MISSING(RtlLoadString_)) {
        obs_s("fallback", key3(s, "rtlls", 0), "missing");
    } else {
        rtlls_line(s, "null", 0);
        rtlls_line(s, "de-DE", L"de-DE");
        rtlls_line(s, "it-IT", L"it-IT");
    }
}

static void family_fallback(void) {
    gen_ = LoadLibraryW(gen_path);
    if (!gen_) {
        obs("fallback-load", "gen", GetLastError());
        return;
    }
    fallback_run("default");

    ULONG n = SENT_U32;
    SetLastError(0);
    BOOL r = SetThreadPreferredUILanguages_(MUI_LANGUAGE_NAME, L"it-IT\0de-DE\0en-GB\0", &n);
    head("fallback", "set-thread-list");
    out(num(r));
    out(" ");
    out(num(GetLastError()));
    out(" n=");
    out(n == SENT_U32 ? "sentinel" : num(n));
    out("\n");
    fallback_run("thread-list");
    SetLastError(0);
    r = SetThreadPreferredUILanguages_(0, 0, 0);
    obs2("fallback", "unset-thread-list", r, GetLastError());

    LANGID before = GetThreadUILanguage_();
    SetLastError(0);
    LANGID l = SetThreadUILanguage_(0x0410);
    head("fallback", "set-thread-ui");
    out(numx(l));
    out(" ");
    out(num(GetLastError()));
    out(" before=");
    out(numx(before));
    out("\n");
    fallback_run("thread-ui");
    SetLastError(0);
    l = SetThreadUILanguage_(before);
    head("fallback", "unset-thread-ui");
    out(numx(l));
    out(" ");
    out(num(GetLastError()));
    out("\n");

    n = SENT_U32;
    SetLastError(0);
    r = SetProcessPreferredUILanguages_(MUI_LANGUAGE_NAME, L"de-DE\0", &n);
    head("fallback", "set-process-list");
    out(num(r));
    out(" ");
    out(num(GetLastError()));
    out(" n=");
    out(n == SENT_U32 ? "sentinel" : num(n));
    out("\n");
    fallback_run("process-list");
    SetLastError(0);
    r = SetProcessPreferredUILanguages_(0, 0, 0);
    obs2("fallback", "unset-process-list", r, GetLastError());

    // The guessed fifth argument last: a fault here leaves nothing after it.
    ls_line("lsbexw", "lang410", 6);
    FreeLibrary(gen_);
    gen_ = 0;
}

// ------------------------------------------------------------ muipath, muiinfo

static WCHAR mp_lang[64];
static WCHAR mp_path[1024];
/// The family mp_line, mi_one and dump_mui print under (the satellite
/// family reuses them).
static const char *mp_fam = "muipath", *mi_fam = "muiinfo", *dm_fam = "muiconfig";

static void put_en(ULONGLONG en) {
    out(" en=");
    if (en < 0x100000)
        out(num((long long)en));
    else
        out("large");
}

static void mp_line(const char *k, int i, BOOL r, DWORD e, ULONG cl, ULONG cp, ULONGLONG en, int lang_null,
                    int path_null) {
    head(mp_fam, k);
    if (i >= 0) {
        out(num(i));
        out(" ");
    }
    out("r=");
    out(num(r));
    out(" e=");
    out(num(e));
    out(" lang=");
    if (lang_null)
        out("(null)");
    else
        put_wz(mp_lang, 64);
    out(" lcch=");
    out(cl == SENT_U32 ? "sentinel" : num(cl));
    out(" path=");
    if (path_null)
        out("(null)");
    else
        put_pathz(mp_path, 1024);
    out(" pcch=");
    out(cp == SENT_U32 ? "sentinel" : num(cp));
    put_en(en);
    out("\n");
}

static void mp_enum(const char *fkey, const char *vkey, const WCHAR *file, DWORD flags, const WCHAR *inlang) {
    ULONGLONG en = 0;
    for (int i = 0; i < 8; i++) {
        wfill(mp_lang, 64);
        mp_lang[0] = 0;
        if (inlang)
            wput(mp_lang, inlang);
        wfill(mp_path, 1024);
        ULONG cl = 64, cp = 1024;
        SetLastError(0);
        BOOL r = GetFileMUIPath_(flags, file, mp_lang, &cl, mp_path, &cp, &en);
        DWORD e = GetLastError();
        mp_line(key3(fkey, vkey, 0), i, r, e, cl, cp, en, 0, 0);
        if (!r)
            break;
    }
}

static unsigned char mi_buf[16384];

static void put_ids(DWORD size, DWORD off, DWORD cb) {
    out(num(size));
    out("@");
    out(num(off));
    out(":");
    unsigned n = 0;
    for (DWORD i = 0; i < size && i < 32 && off && off + 4 * i + 4 <= cb; i++, n++) {
        if (i)
            out(",");
        out(numx(pr32(mi_buf, off + 4 * i)));
    }
    if (!n)
        out("-");
}

static void put_msz(DWORD off, DWORD cb) {
    out(num(off));
    out(":");
    if (!off || off >= cb) {
        out("-");
        return;
    }
    unsigned at = off, items = 0;
    while (at + 2 <= cb && items < 40) {
        unsigned len = 0;
        while (at + 2 * len + 2 <= cb && pr16(mi_buf, at + 2 * len))
            len++;
        if (!len)
            break;
        if (items++)
            out(",");
        put_w((const WCHAR *)(mi_buf + at), len > 64 ? 64 : len);
        at += 2 * len + 2;
    }
    if (!items)
        out("(empty)");
}

static void mi_one(const char *fkey, const WCHAR *file, DWORD flags) {
    const char *k = key3(fkey, numx(flags), 0);

    DWORD cb = 0;
    SetLastError(0);
    BOOL r = GetFileMUIInfo_(flags, file, 0, &cb);
    DWORD e = GetLastError();
    head(mi_fam, k);
    out("sizeq r=");
    out(num(r));
    out(" e=");
    out(num(e));
    out(" cb=");
    out(num(cb));
    out("\n");
    DWORD want = cb > sizeof(FILEMUIINFO) ? cb : sizeof(FILEMUIINFO);
    if (want > sizeof mi_buf) {
        obs_s(mi_fam, k, "too-big");
        return;
    }
    fill(mi_buf, sizeof mi_buf, 0);
    FILEMUIINFO *fi = (FILEMUIINFO *)mi_buf;
    fi->dwSize = want;
    fi->dwVersion = MUI_FILEINFO_VERSION;
    cb = want;
    SetLastError(0);
    r = GetFileMUIInfo_(flags, file, fi, &cb);
    e = GetLastError();
    head(mi_fam, k);
    out("r=");
    out(num(r));
    out(" e=");
    out(num(e));
    out(" cb=");
    out(num(cb));
    out(" size=");
    out(num(fi->dwSize));
    out(" ver=");
    out(num(fi->dwVersion));
    out(" type=");
    out(numx(fi->dwFileType));
    out(" cks=");
    put_hexbytes(fi->pChecksum, 16);
    out(" scks=");
    put_hexbytes(fi->pServiceChecksum, 16);
    out(" lang=");
    DWORD lo = fi->dwLanguageNameOffset;
    if (lo && lo + 2 <= want) {
        unsigned n = 0;
        while (lo + 2 * n + 2 <= want && pr16(mi_buf, lo + 2 * n) && n < 64)
            n++;
        out(num(lo));
        out(":");
        put_w((const WCHAR *)(mi_buf + lo), n);
    } else {
        out(num(lo));
        out(":-");
    }
    out("\n");
    head(mi_fam, key3(k, "types", 0));
    out("main=");
    put_ids(fi->dwTypeIDMainSize, fi->dwTypeIDMainOffset, want);
    out(" mainnames@");
    put_msz(fi->dwTypeNameMainOffset, want);
    out(" mui=");
    put_ids(fi->dwTypeIDMUISize, fi->dwTypeIDMUIOffset, want);
    out(" muinames@");
    put_msz(fi->dwTypeNameMUIOffset, want);
    out("\n");
}

static void mp_file(const char *fkey, const WCHAR *file) {
    if (IS_MISSING(GetFileMUIPath_)) {
        obs_s("muipath", fkey, "missing");
        return;
    }
    static const DWORD flags[11] = {0, 0x4, 0x8, 0x8 | 0x10, 0x8 | 0x20, 0x8 | 0x40, 0x8 | 0x100, 0x8 | 0x200,
                                    0x8 | 0x40 | 0x100, 0x1, 0x4 | 0x8};
    for (unsigned i = 0; i < 11; i++)
        mp_enum(fkey, numx(flags[i]), file, flags[i], 0);
    mp_enum(fkey, "in-en-US", file, MUI_LANGUAGE_NAME, L"en-US");
    mp_enum(fkey, "in-de-DE", file, MUI_LANGUAGE_NAME, L"de-DE");
    mp_enum(fkey, "in-0409", file, MUI_LANGUAGE_ID, L"0409");

    // Size query: NULL path buffer, size 0.
    ULONGLONG en = 0;
    wfill(mp_lang, 64);
    mp_lang[0] = 0;
    ULONG cl = 64, cp = 0;
    SetLastError(0);
    BOOL r = GetFileMUIPath_(MUI_LANGUAGE_NAME, file, mp_lang, &cl, 0, &cp, &en);
    mp_line(key3(fkey, "sizeq", 0), -1, r, GetLastError(), cl, cp, en, 0, 1);
    ULONG need = cp;
    if (need > 1 && need != SENT_U32 && need < 1024) {
        en = 0;
        wfill(mp_lang, 64);
        mp_lang[0] = 0;
        wfill(mp_path, 1024);
        cl = 64;
        cp = need - 1;
        SetLastError(0);
        r = GetFileMUIPath_(MUI_LANGUAGE_NAME, file, mp_lang, &cl, mp_path, &cp, &en);
        mp_line(key3(fkey, "short", 0), -1, r, GetLastError(), cl, cp, en, 0, 0);
    }
    en = 0;
    wfill(mp_path, 1024);
    cl = 0;
    cp = 1024;
    SetLastError(0);
    r = GetFileMUIPath_(MUI_LANGUAGE_NAME, file, 0, &cl, mp_path, &cp, &en);
    mp_line(key3(fkey, "nolang", 0), -1, r, GetLastError(), cl, cp, en, 1, 0);
}

static void family_muipath(void) {
    gen_ = LoadLibraryW(gen_path);
    mp_file("kernelbase", kb_path);
    mp_file("kernelbase-rel", L"kernelbase.dll");
    mp_file("ntdll", nt_path);
    mp_file("exe", exe_path);
    mp_file("gen", gen_path);
    mp_file("missing", missing_path);
    static const DWORD iflags[7] = {MUI_QUERY_TYPE, MUI_QUERY_CHECKSUM, MUI_QUERY_LANGUAGE_NAME, MUI_QUERY_RESOURCE_TYPES,
                                    0xF, 0, 0x10};
    static const char *const fk[5] = {"kernelbase", "ntdll", "exe", "gen", "missing"};
    const WCHAR *fp[5] = {kb_path, nt_path, exe_path, gen_path, missing_path};
    if (IS_MISSING(GetFileMUIInfo_)) {
        obs_s("muiinfo", 0, "missing");
    } else {
        for (unsigned f = 0; f < 5; f++)
            for (unsigned i = 0; i < 7; i++)
                mi_one(fk[f], fp[f], iflags[i]);
    }
    // The satellite itself.
    ULONGLONG en = 0;
    wfill(mp_lang, 64);
    mp_lang[0] = 0;
    wfill(mp_path, 1024);
    ULONG cl = 64, cp = 1024;
    if (IS_MISSING(GetFileMUIInfo_)) {
    } else if (GetFileMUIPath_(MUI_LANGUAGE_NAME, kb_path, mp_lang, &cl, mp_path, &cp, &en)) {
        for (unsigned i = 0; i < 7; i++)
            mi_one("satellite", mp_path, iflags[i]);
    } else {
        obs_s("muiinfo", "satellite", "no-path");
    }
    if (gen_)
        FreeLibrary(gen_);
    gen_ = 0;
}

// ------------------------------------------------------------ muiconfig

static unsigned char *fbuf_;
static unsigned fbuf_len_;

/// Read a whole file into fbuf_ (VirtualAlloc). 0 or the error.
static DWORD read_whole(const WCHAR *path) {
    if (fbuf_)
        VirtualFree(fbuf_, 0, MEM_RELEASE);
    fbuf_ = 0;
    fbuf_len_ = 0;
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        return GetLastError();
    LARGE_INTEGER sz;
    if (!GetFileSizeEx(f, &sz) || sz.QuadPart > (64ll << 20)) {
        DWORD e = GetLastError();
        CloseHandle(f);
        return e ? e : 8;
    }
    fbuf_ = (unsigned char *)VirtualAlloc(0, (SIZE_T)sz.QuadPart + 16, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!fbuf_) {
        CloseHandle(f);
        return GetLastError();
    }
    DWORD got = 0;
    BOOL ok = ReadFile(f, fbuf_, (DWORD)sz.QuadPart, &got, 0);
    DWORD e = GetLastError();
    CloseHandle(f);
    if (!ok)
        return e;
    fbuf_len_ = got;
    return 0;
}

typedef struct {
    int found;
    unsigned lang, rva, size, cp;
} mui_hit;

static void mui_leaf(void *ctx, const pr_key k[3], unsigned eo, unsigned doff, unsigned rva, unsigned size, unsigned cp) {
    (void)eo;
    (void)doff;
    mui_hit *h = (mui_hit *)ctx;
    if (h->found || !pr_key_is(&k[0], "MUI", 0) || !pr_key_is(&k[1], 0, 1))
        return;
    h->found = 1;
    h->lang = k[2].id;
    h->rva = rva;
    h->size = size;
    h->cp = cp;
}

static void dump_mui(const char *f, const unsigned char *d, unsigned n) {
    unsigned hdr = n < 0x88 ? n & ~3u : 0x88;
    for (unsigned o = 0; o < hdr; o += 4) {
        head(dm_fam, key3(f, "dw", numx(o)));
        out(numx(pr32(d, o)));
        out("\n");
    }
    for (unsigned i = 0; i < 8 && 0x48 + 8 * i + 8 <= n; i++) {
        unsigned at = 0x48 + 8 * i, off = pr32(d, at), sz = pr32(d, at + 4);
        int in = off < n && sz <= n - off;
        head(dm_fam, key3(f, "pair", num(i)));
        out("at=");
        out(numx(at));
        out(" off=");
        out(numx(off));
        out(" size=");
        out(num(sz));
        out(in ? " in-range=yes utf16=" : " in-range=no utf16=-");
        if (in) {
            unsigned units = sz / 2 > 48 ? 48 : sz / 2;
            put_w((const WCHAR *)(d + off), units);
        }
        out("\n");
    }
    unsigned rows = 0;
    for (unsigned o = hdr; o < n; o += 16) {
        if (rows++ == 64) {
            head(dm_fam, key3(f, "rows-truncated", 0));
            out(num(n - o));
            out("\n");
            break;
        }
        head(dm_fam, key3(f, "row", numx(o)));
        put_hexbytes(d + o, n - o < 16 ? n - o : 16);
        out("\n");
    }
}

static int bytes_eq(const void *a, const void *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (((const unsigned char *)a)[i] != ((const unsigned char *)b)[i])
            return 0;
    return 1;
}

static void mui_file(const char *f, const WCHAR *path, int image) {
    head("muiconfig", key3(f, "path", 0));
    put_pathz(path, MAX_PATH);
    out("\n");
    DWORD e = read_whole(path);
    mui_hit h = {0, 0, 0, 0, 0};
    pr_pe p;
    p.ok = 0;
    const unsigned char *data = 0;
    if (!e) {
        pr_open(&p, fbuf_, fbuf_len_);
        if (p.ok == 1)
            pr_walk(&p, &h, mui_leaf, 0);
        if (h.found) {
            unsigned o = pr_off(&p, h.rva, h.size);
            if (o != ~0u)
                data = fbuf_ + o;
        }
    }
    head("muiconfig", f);
    out("via=raw read=");
    out(num(e));
    out(" pe=");
    out(num(p.ok));
    out(" found=");
    out(data ? "yes" : "no");
    out(" lang=");
    out(numx(h.lang));
    out(" size=");
    out(num(h.size));
    out(" cp=");
    out(num(h.cp));
    out("\n");
    if (data)
        dump_mui(f, data, h.size);
    if (image) {
        SetLastError(0);
        HRSRC r = FindResourceW(kb_, MAKEINTRESOURCEW(1), L"MUI");
        head("muiconfig", key3(f, "image", 0));
        if (!r) {
            out("found=-");
            out(num(GetLastError()));
            out("\n");
        } else {
            DWORD n = SizeofResource(kb_, r);
            const void *d = LockResource(LoadResource(kb_, r));
            out("found=yes size=");
            out(num(n));
            out(" same=");
            out(data && d && n == h.size && bytes_eq(d, data, n) ? "yes" : "no");
            out("\n");
        }
    }
    SetLastError(0);
    HMODULE m = LoadLibraryExW(path, 0, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    head("muiconfig", key3(f, "datafile", 0));
    if (!m) {
        out("load=-");
        out(num(GetLastError()));
        out("\n");
        return;
    }
    out("load=ok");
    SetLastError(0);
    HRSRC r = FindResourceW(m, MAKEINTRESOURCEW(1), L"MUI");
    if (!r) {
        out(" found=-");
        out(num(GetLastError()));
    } else {
        DWORD n = SizeofResource(m, r);
        const void *d = LockResource(LoadResource(m, r));
        out(" found=yes size=");
        out(num(n));
        out(" same=");
        out(data && d && n == h.size && bytes_eq(d, data, n) ? "yes" : "no");
    }
    out("\n");
    FreeLibrary(m);
}

static WCHAR sat_path[1024];

static void family_muiconfig(void) {
    mui_file("kernelbase", kb_path, 1);
    ULONGLONG en = 0;
    wfill(mp_lang, 64);
    mp_lang[0] = 0;
    wfill(sat_path, 1024);
    ULONG cl = 64, cp = 1024;
    SetLastError(0);
    BOOL r = GetFileMUIPath_(MUI_LANGUAGE_NAME, kb_path, mp_lang, &cl, sat_path, &cp, &en);
    DWORD e = GetLastError();
    if (!r) {
        WCHAR *q = wput(sat_path, sysdir);
        wput(q, L"\\en-US\\kernelbase.dll.mui");
    }
    head("muiconfig", "satellite-source");
    out(r ? "GetFileMUIPath" : "constructed");
    out(" r=");
    out(num(r));
    out(" e=");
    out(num(e));
    out("\n");
    mui_file("satellite", sat_path, 0);
    if (fbuf_)
        VirtualFree(fbuf_, 0, MEM_RELEASE);
    fbuf_ = 0;
}

// ------------------------------------------------------------ ldrres

static WCHAR culture[128];
static ULONG_PTR rcbuf[128];

static unsigned image_size(const void *mod) {
    const unsigned char *b = (const unsigned char *)((ULONG_PTR)mod & ~(ULONG_PTR)3);
    unsigned nt = pr32(b, 0x3c);
    return pr32(b, nt + 24 + 56);
}

static unsigned resource_rva(const void *mod) {
    const unsigned char *b = (const unsigned char *)((ULONG_PTR)mod & ~(ULONG_PTR)3);
    unsigned nt = pr32(b, 0x3c);
    return pr32(b, nt + 24 + 112 + 16);
}

static void put_st(LONG st, DWORD exc) {
    if (exc) {
        out("exc:");
        out(numx(exc));
    } else {
        out("st=");
        out(numx((unsigned)st));
    }
}

static void put_culture(ULONG clen) {
    out(" culture=");
    put_wz(culture, 40);
    out(" clen=");
    out(clen == SENT_U32 ? "sentinel" : num(clen));
}

/// The data a lookup found: the language for the generated DLL, else the
/// first 8 bytes; and whether it is FindResourceExW's.
static void put_data(HMODULE h, const void *buf, SIZE_T len, int kind, const WCHAR *type, const WCHAR *name, WORD lang) {
    out(" data=");
    if (!readable(buf) || len == SENT_SIZE) {
        out("-");
    } else if (kind >= 0) {
        __try {
            put_lang_of(buf, (unsigned)len, kind);
        } __except (1) {
            out("(fault)");
        }
    } else {
        __try {
            put_hexbytes((const unsigned char *)buf, len < 8 ? (unsigned)len : 8);
        } __except (1) {
            out("(fault)");
        }
    }
    HRSRC r = FindResourceExW(h, type, name, lang);
    const void *d = r ? LockResource(LoadResource(h, r)) : 0;
    out(" same=");
    out(d && d == buf ? "yes" : "no");
}

static void res_find(const char *mk, const char *rk, HMODULE h, const WCHAR *type, const WCHAR *name, int kind,
                     ULONG flags, WORD lang, int nullculture) {
    PVOID buf = SENT_PTR;
    SIZE_T len = SENT_SIZE;
    ULONG clen = 64;
    wfill(culture, 128);
    LONG st = 0;
    DWORD exc = 0;
    __try {
        st = LdrResFindResource_(h, type, name, (PCWSTR)(ULONG_PTR)lang, &buf, &len, nullculture ? 0 : culture,
                                 nullculture ? 0 : &clen, flags);
    } __except (exc = GetExceptionCode(), 1) {
    }
    char v[48];
    const char *fx = numx(flags);
    unsigned n = 0;
    for (const char *s = "find-"; *s; s++)
        v[n++] = *s;
    for (const char *s = fx; *s; s++)
        v[n++] = *s;
    if (lang) {
        v[n++] = '-';
        hex4_into(v + n, lang);
        n += 4;
    }
    if (nullculture)
        for (const char *s = "-noculture"; *s; s++)
            v[n++] = *s;
    v[n] = 0;
    head("ldrres", key3(mk, rk, v));
    put_st(st, exc);
    out(" buf=");
    put_where(buf, h);
    out(" len=");
    out(len == SENT_SIZE ? "sentinel" : num((long long)len));
    if (nullculture)
        out(" culture=(null) clen=(null)");
    else
        put_culture(clen);
    put_data(h, buf, len, kind, type, name, lang);
    out("\n");
}

static void res_search(const char *mk, const char *rk, HMODULE h, const WCHAR *type, const WCHAR *name, int kind,
                       const char *vk, ULONG count, ULONG flags) {
    ULONG_PTR path[4] = {(ULONG_PTR)type, (ULONG_PTR)name, 0, 0};
    PVOID buf = SENT_PTR;
    SIZE_T len = SENT_SIZE;
    ULONG clen = 64;
    wfill(culture, 128);
    LONG st = 0;
    DWORD exc = 0;
    __try {
        st = LdrResSearchResource_(h, path, count, flags, &buf, &len, culture, &clen);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("ldrres", key3(mk, rk, vk));
    put_st(st, exc);
    out(" buf=");
    put_where(buf, h);
    out(" len=");
    out(len == SENT_SIZE ? "sentinel" : num((long long)len));
    put_culture(clen);
    put_data(h, buf, len, kind, type, name, 0);
    out("\n");
}

static void res_dir(const char *mk, const char *rk, HMODULE h, const WCHAR *type, const WCHAR *name) {
    PIMAGE_RESOURCE_DIRECTORY dir = (PIMAGE_RESOURCE_DIRECTORY)SENT_PTR;
    ULONG clen = 64;
    wfill(culture, 128);
    LONG st = 0;
    DWORD exc = 0;
    __try {
        st = LdrResFindResourceDirectory_(h, type, name, &dir, culture, &clen, 0);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("ldrres", key3(mk, rk, "dir"));
    put_st(st, exc);
    out(" dir=");
    put_where(dir, h);
    if (readable(dir)) {
        __try {
            unsigned named = dir->NumberOfNamedEntries, ids = dir->NumberOfIdEntries;
            out(" named=");
            out(num(named));
            out(" ids=");
            out(num(ids));
            out(" keys=");
            const IMAGE_RESOURCE_DIRECTORY_ENTRY *e = (const IMAGE_RESOURCE_DIRECTORY_ENTRY *)(dir + 1);
            for (unsigned i = 0; i < named + ids && i < 12; i++) {
                if (i)
                    out(",");
                out(numx(e[i].Name));
            }
        } __except (1) {
            out(" (fault)");
        }
    }
    put_culture(clen);
    out("\n");
}

static void ldrres_module(const char *mk, HMODULE h, const char *rk1, const WCHAR *t1, const WCHAR *n1, int kind1,
                          const char *rk2, const WCHAR *t2, const WCHAR *n2, int kind2) {
    const char *rks[2] = {rk1, rk2};
    const WCHAR *ts[2] = {t1, t2}, *ns[2] = {n1, n2};
    int kinds[2] = {kind1, kind2};
    for (unsigned i = 0; i < 2; i++) {
        if (!IS_MISSING(LdrResFindResource_)) {
            static const ULONG fl[4] = {0, 0x100, 0x200, 0x400};
            for (unsigned f = 0; f < 4; f++)
                res_find(mk, rks[i], h, ts[i], ns[i], kinds[i], fl[f], 0, 0);
            res_find(mk, rks[i], h, ts[i], ns[i], kinds[i], 0, 0x409, 0);
            res_find(mk, rks[i], h, ts[i], ns[i], kinds[i], 0, 0x407, 0);
            res_find(mk, rks[i], h, ts[i], ns[i], kinds[i], 0, 0, 1);
        }
        if (!IS_MISSING(LdrResSearchResource_)) {
            res_search(mk, rks[i], h, ts[i], ns[i], kinds[i], "search-3-0x0", 3, 0);
            res_search(mk, rks[i], h, ts[i], ns[i], kinds[i], "search-3-0x100", 3, 0x100);
            res_search(mk, rks[i], h, ts[i], ns[i], kinds[i], "search-2-0x2", 2, 0x2);
        }
        if (!IS_MISSING(LdrResFindResourceDirectory_))
            res_dir(mk, rks[i], h, ts[i], ns[i]);
    }
    if (!IS_MISSING(LdrResRelease_)) {
        static const ULONG fl[2] = {0, 0x100};
        for (unsigned f = 0; f < 2; f++) {
            LONG st = 0;
            DWORD exc = 0;
            __try {
                st = LdrResRelease_(h, 0, fl[f]);
            } __except (exc = GetExceptionCode(), 1) {
            }
            head("ldrres", key3(mk, "release", numx(fl[f])));
            put_st(st, exc);
            out("\n");
        }
    }
    if (!IS_MISSING(LdrResGetRCConfig_)) {
        static const SIZE_T lens[2] = {0, sizeof rcbuf};
        for (unsigned l = 0; l < 2; l++)
            for (unsigned alt = 0; alt < 2; alt++) {
                for (unsigned i = 0; i < 128; i++)
                    rcbuf[i] = (ULONG_PTR)SENT_PTR;
                LONG st = 0;
                DWORD exc = 0;
                __try {
                    st = LdrResGetRCConfig_(h, lens[l], rcbuf, 0, (BOOLEAN)alt);
                } __except (exc = GetExceptionCode(), 1) {
                }
                head("ldrres", key3(mk, "rcconfig", key3(num((long long)lens[l]), alt ? "alt" : "noalt", 0)));
                put_st(st, exc);
                const unsigned *dw = (const unsigned *)rcbuf;
                if (dw[0] == 0xFEEDFACEu) {
                    out(" out=data first=");
                    for (unsigned i = 0; i < 8; i++) {
                        if (i)
                            out(",");
                        out(numx(dw[i]));
                    }
                } else {
                    out(" out=");
                    put_where((const void *)rcbuf[0], h);
                    if (readable((const void *)rcbuf[0])) {
                        out(" first=");
                        __try {
                            const unsigned *q = (const unsigned *)rcbuf[0];
                            for (unsigned i = 0; i < 8; i++) {
                                if (i)
                                    out(",");
                                out(numx(q[i]));
                            }
                        } __except (1) {
                            out("(fault)");
                        }
                    }
                    unsigned changed = 0;
                    for (unsigned i = 1; i < 128; i++)
                        changed += rcbuf[i] != (ULONG_PTR)SENT_PTR;
                    out(" other-qwords-changed=");
                    out(num(changed));
                }
                out("\n");
            }
    }
    if (!IS_MISSING(LdrpResGetMappingSize_)) {
        for (unsigned arg = 0; arg < 2; arg++) {
            SIZE_T size = SENT_SIZE;
            DWORD exc = 0;
            __try {
                LdrpResGetMappingSize_(h, &size, 0, (BOOLEAN)arg);
            } __except (exc = GetExceptionCode(), 1) {
            }
            head("ldrres", key3(mk, "mapsize", arg ? "true" : "false"));
            if (exc) {
                out("exc:");
                out(numx(exc));
            } else {
                out("size=");
                out(size == SENT_SIZE ? "sentinel" : num((long long)size));
                out(" eq-image=");
                out(size == image_size(h) ? "yes" : "no");
            }
            out("\n");
        }
    }
    if (!IS_MISSING(LdrpResGetResourceDirectory_)) {
        PIMAGE_RESOURCE_DIRECTORY dir = (PIMAGE_RESOURCE_DIRECTORY)SENT_PTR;
        PIMAGE_NT_HEADERS hdrs = (PIMAGE_NT_HEADERS)SENT_PTR;
        LONG st = 0;
        DWORD exc = 0;
        __try {
            st = LdrpResGetResourceDirectory_(h, image_size(h), 0, &dir, &hdrs);
        } __except (exc = GetExceptionCode(), 1) {
        }
        const unsigned char *b = (const unsigned char *)((ULONG_PTR)h & ~(ULONG_PTR)3);
        head("ldrres", key3(mk, "resdir", 0));
        put_st(st, exc);
        out(" dir=");
        put_where(dir, h);
        out(" at-resource-rva=");
        out((const unsigned char *)dir == b + resource_rva(h) ? "yes" : "no");
        out(" hdrs=");
        put_where(hdrs, h);
        out(" at-nt=");
        out((const unsigned char *)hdrs == b + pr32(b, 0x3c) ? "yes" : "no");
        out("\n");
    }
}

static void loadalt_line(const char *mk, HMODULE h, const char *vk, int ex, LANGID lang) {
    PVOID base = SENT_PTR;
    SIZE_T size = SENT_SIZE;
    LONG st = 0;
    DWORD exc = 0;
    __try {
        if (ex)
            st = LdrLoadAlternateResourceModuleEx_(h, lang, &base, &size, 0);
        else
            st = LdrLoadAlternateResourceModule_(h, &base, &size, 0);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("ldrres", key3(mk, vk, 0));
    put_st(st, exc);
    out(" base=");
    put_where(base, h);
    out(" size=");
    out(size == SENT_SIZE ? "sentinel" : num((long long)size));
    out("\n");
}

static void alt_module(const char *mk, HMODULE h, const WCHAR *type, const WCHAR *name) {
    if (!IS_MISSING(LdrLoadAlternateResourceModule_))
        loadalt_line(mk, h, "loadalt", 0, 0);
    if (!IS_MISSING(LdrLoadAlternateResourceModuleEx_)) {
        loadalt_line(mk, h, "loadalt-0000", 1, 0);
        loadalt_line(mk, h, "loadalt-0409", 1, 0x409);
        loadalt_line(mk, h, "loadalt-0407", 1, 0x407);
    }
    if (!IS_MISSING(LdrUnloadAlternateResourceModule_)) {
        BOOLEAN r = 0;
        DWORD exc = 0;
        __try {
            r = LdrUnloadAlternateResourceModule_(h);
        } __except (exc = GetExceptionCode(), 1) {
        }
        head("ldrres", key3(mk, "unloadalt", 0));
        if (exc) {
            out("exc:");
            out(numx(exc));
        } else {
            out("ret=");
            out(numx(r));
        }
        out("\n");
    }
    if (!IS_MISSING(LdrUnloadAlternateResourceModuleEx_)) {
        BOOLEAN r = 0;
        DWORD exc = 0;
        __try {
            r = LdrUnloadAlternateResourceModuleEx_(h, 0);
        } __except (exc = GetExceptionCode(), 1) {
        }
        head("ldrres", key3(mk, "unloadalt-ex", 0));
        if (exc) {
            out("exc:");
            out(numx(exc));
        } else {
            out("ret=");
            out(numx(r));
        }
        out("\n");
    }
    SetLastError(0);
    HRSRC r = FindResourceExW(h, type, name, 0);
    head("ldrres", key3(mk, "after-unload", 0));
    out(r ? "found=yes" : "found=-");
    if (!r)
        out(num(GetLastError()));
    out("\n");
}

static void zero4_line(const char *k, zero4_fn f) {
    if (IS_MISSING(f)) {
        obs_s("ldrres", k, "missing");
        return;
    }
    ULONG_PTR r = 0;
    DWORD exc = 0;
    __try {
        r = f(0, 0, 0, 0);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("ldrres", k);
    if (exc) {
        out("exc:");
        out(numx(exc));
    } else {
        out("ret=");
        out(numx(r & 0xff));
    }
    out("\n");
}

static void family_ldrres(void) {
    static const char *const nopro[3] = {"LdrRscIsTypeExist", "LdrSetMUICacheType", "LdrAccessOutOfProcessResource"};
    for (unsigned i = 0; i < 3; i++) {
        head("ldrres", nopro[i]);
        out("no-public-prototype export=");
        out(has_export(nt_, nopro[i]) ? "yes" : "no");
        out("\n");
    }
    gen_ = LoadLibraryW(gen_path);
    if (!gen_)
        obs("ldrres-load", "gen", GetLastError());
    zero4_line("enabled", LdrAlternateResourcesEnabled_);
    ldrres_module("kernelbase", kb_, "msg", MAKEINTRESOURCEW(11), MAKEINTRESOURCEW(1), -1, "mui", L"MUI",
                  MAKEINTRESOURCEW(1), -1);
    if (gen_)
        ldrres_module("gen", gen_, "tag", L"LANGTAG", MAKEINTRESOURCEW(1), 0, "str", MAKEINTRESOURCEW(6),
                      MAKEINTRESOURCEW(1), 1);
    alt_module("kernelbase", kb_, MAKEINTRESOURCEW(11), MAKEINTRESOURCEW(1));
    if (gen_)
        alt_module("gen", gen_, L"LANGTAG", MAKEINTRESOURCEW(1));
    zero4_line("flushalt", LdrFlushAlternateResourceModules_);
    zero4_line("enabled-after", LdrAlternateResourcesEnabled_);
    if (gen_)
        FreeLibrary(gen_);
    gen_ = 0;
}

// ------------------------------------------------------------ indirect

static WCHAR ind_out[600];
static char ind_outa[600];
static WCHAR ind_src[MAX_PATH + 64];

typedef struct {
    const char *key;
    const WCHAR *text; /* 0: built from the generated DLL's path */
    int gen_id;
} ind_case;

static const ind_case IND[] = {
    {"shell32-21770", L"@%SystemRoot%\\system32\\shell32.dll,-21770", 0},
    {"shell32-8964", L"@%SystemRoot%\\system32\\shell32.dll,-8964", 0},
    {"shell32-rel", L"@shell32.dll,-21770", 0},
    {"shell32-comment", L"@%SystemRoot%\\system32\\shell32.dll,-21770;v1", 0},
    {"shell32-noneg", L"@%SystemRoot%\\system32\\shell32.dll,21770", 0},
    {"gen-1", 0, 1},
    {"gen-16", 0, 16},
    {"gen-2", 0, 2},
    {"gen-5", 0, 5},
    {"gen-999", 0, 999},
    {"literal", L"plain text", 0},
    {"at", L"@", 0},
    {"noid", L"@shell32.dll", 0},
    {"badid", L"@shell32.dll,-abc", 0},
    {"nofile", L"@,-1", 0},
    {"missing", L"@%SystemRoot%\\system32\\m9-missing.dll,-1", 0},
    {"package", L"@{Microsoft.Windows.M9Missing_1.0.0.0_neutral__8wekyb3d8bbwe?ms-resource://M9Missing/x}", 0},
    {"empty", L"", 0},
};
#define NIND (sizeof IND / sizeof IND[0])

static const WCHAR *ind_text(const ind_case *c) {
    if (c->text)
        return c->text;
    WCHAR *p = wput(ind_src, L"@");
    p = wput(p, gen_path);
    p = wput(p, L",-");
    wnum(p, (unsigned)c->gen_id);
    return ind_src;
}

static void sh_line(const char *impl, shload_fn f, const ind_case *c, UINT cch, const char *suffix) {
    if (IS_MISSING(f)) {
        if (c == &IND[0] && !suffix)
            obs_s("indirect", key3("sh", impl, 0), "missing");
        return;
    }
    wfill(ind_out, 600);
    const WCHAR *src = ind_text(c);
    HRESULT hr = 0;
    DWORD exc = 0;
    __try {
        hr = f(src, ind_out, cch, 0);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("indirect", key3("sh", impl, key3(c->key, suffix, 0)));
    if (exc) {
        out("exc:");
        out(numx(exc));
    } else {
        out("hr=");
        out(numx((unsigned)hr));
    }
    out(" text=");
    put_wz(ind_out, cch ? (cch < 600 ? cch : 600) : 1);
    out("\n");
}

static HKEY ind_key;

static void reg_line(const ind_case *c, const char *variant, DWORD cb, DWORD flags, const WCHAR *dir, int nullbuf,
                     const WCHAR *value) {
    wfill(ind_out, 600);
    DWORD got = SENT_U32;
    LONG r = 0;
    DWORD exc = 0;
    __try {
        r = RegLoadMUIStringW_(ind_key, value, nullbuf ? 0 : ind_out, cb, &got, flags, dir);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("indirect", key3("reg", c ? c->key : "value", variant));
    if (exc) {
        out("exc:");
        out(numx(exc));
    } else {
        out("ret=");
        out(num(r));
    }
    out(" cb=");
    out(got == SENT_U32 ? "sentinel" : num(got));
    out(" text=");
    if (nullbuf)
        out("(null)");
    else
        put_wz(ind_out, cb / 2 ? (cb / 2 < 600 ? cb / 2 : 600) : 1);
    out("\n");
}

static WCHAR vname[64];

static const WCHAR *value_name(unsigned i) {
    WCHAR *p = wput(vname, L"v");
    wnum(p, i);
    return vname;
}

static void family_indirect(void) {
    for (unsigned i = 0; i < NIND; i++) {
        sh_line("shlwapi", SHLoad_shlwapi, &IND[i], 512, 0);
        sh_line("kernelbase", SHLoad_kb, &IND[i], 512, 0);
    }
    sh_line("shlwapi", SHLoad_shlwapi, &IND[0], 0, "cch0");
    sh_line("shlwapi", SHLoad_shlwapi, &IND[0], 1, "cch1");
    sh_line("shlwapi", SHLoad_shlwapi, &IND[0], 4, "cch4");
    sh_line("shlwapi", SHLoad_shlwapi, &IND[5], 4, "cch4");
    sh_line("shlwapi", SHLoad_shlwapi, &IND[10], 4, "cch4");
    sh_line("kernelbase", SHLoad_kb, &IND[0], 4, "cch4");

    if (IS_MISSING(RegCreateKeyExW_) || IS_MISSING(RegLoadMUIStringW_)) {
        obs_s("indirect", "reg", "skipped");
        return;
    }
    LONG r = RegCreateKeyExW_(HKEY_CURRENT_USER, L"Software\\m9_mui_probe", 0, 0, 0, KEY_ALL_ACCESS, 0, &ind_key, 0);
    if (r) {
        obs("indirect", "reg-create", r);
        return;
    }
    for (unsigned i = 0; i < NIND; i++) {
        const WCHAR *t = ind_text(&IND[i]);
        int expand = 0;
        for (unsigned k = 0; t[k]; k++)
            if (t[k] == '%')
                expand = 1;
        RegSetValueExW_(ind_key, value_name(i), 0, expand ? REG_EXPAND_SZ : REG_SZ, (const BYTE *)t, 2 * (wlen(t) + 1));
    }
    // The same %SystemRoot% text as REG_SZ, and a REG_DWORD.
    RegSetValueExW_(ind_key, L"sz", 0, REG_SZ, (const BYTE *)IND[0].text, 2 * (wlen(IND[0].text) + 1));
    DWORD dw = 5;
    RegSetValueExW_(ind_key, L"dword", 0, REG_DWORD, (const BYTE *)&dw, 4);
    RegSetValueExW_(ind_key, L"reldir", 0, REG_SZ, (const BYTE *)L"@shell32.dll,-21770", 2 * 20);
    for (unsigned i = 0; i < NIND; i++) {
        WCHAR vn[16];
        WCHAR *p = wput(vn, L"v");
        wnum(p, i);
        reg_line(&IND[i], 0, 1024, 0, 0, 0, vn);
    }
    reg_line(&IND[0], "sizeq", 0, 0, 0, 1, L"v0");
    reg_line(&IND[0], "cb8", 8, 0, 0, 0, L"v0");
    reg_line(&IND[0], "cb8-trunc", 8, REG_MUI_STRING_TRUNCATE, 0, 0, L"v0");
    reg_line(&IND[0], "cb8-trunc-null", 8, REG_MUI_STRING_TRUNCATE, 0, 1, L"v0");
    reg_line(&IND[0], "odd", 33, 0, 0, 0, L"v0");
    reg_line(&IND[0], "flag2", 1024, 2, 0, 0, L"v0");
    reg_line(&IND[0], "sz", 1024, 0, 0, 0, L"sz");
    reg_line(0, "dword", 1024, 0, 0, 0, L"dword");
    reg_line(0, "absent", 1024, 0, 0, 0, L"absent");
    reg_line(0, "reldir-null", 1024, 0, 0, 0, L"reldir");
    reg_line(0, "reldir-sysdir", 1024, 0, sysdir, 0, L"reldir");
    reg_line(0, "reldir-work", 1024, 0, workdir, 0, L"reldir");
    reg_line(0, "default", 1024, 0, 0, 0, 0);
    {
        DWORD got = SENT_U32;
        LONG ra = 0;
        DWORD exc = 0;
        fill(ind_outa, sizeof ind_outa, 0xAA);
        __try {
            ra = RegLoadMUIStringA_(ind_key, "v0", ind_outa, 512, &got, 0, 0);
        } __except (exc = GetExceptionCode(), 1) {
        }
        head("indirect", "rega-shell32-21770");
        if (exc) {
            out("exc:");
            out(numx(exc));
        } else {
            out("ret=");
            out(num(ra));
        }
        out(" cb=");
        out(got == SENT_U32 ? "sentinel" : num(got));
        out(" first=");
        put_hexbytes((const unsigned char *)ind_outa, 4);
        out("\n");
    }
    RegCloseKey_(ind_key);
    RegDeleteKeyW_(HKEY_CURRENT_USER, L"Software\\m9_mui_probe");
}

// ------------------------------------------------------------ satellite

typedef ULONG(NTAPI *last_status_fn)(void);
typedef ULONG(NTAPI *status_to_error_fn)(LONG);
static last_status_fn RtlGetLastNtStatus_;
static status_to_error_fn RtlNtStatusToDosError_;

static char kbuf_[6][128];
static unsigned knext_;
/// "a-b" in a rotating buffer of its own (key3's four are left to callees).
static const char *kcat(const char *a, const char *b) {
    char *k = kbuf_[knext_++ % 6];
    unsigned n = 0;
    for (const char *s = a; *s && n < 120; s++)
        k[n++] = *s;
    if (b && *b) {
        k[n++] = '-';
        for (const char *s = b; *s && n < 126; s++)
            k[n++] = *s;
    }
    k[n] = 0;
    return k;
}

/// One multi-string of the RT_MUI data area: its units (each name and its
/// NUL, not the list's final NUL) and three more NUL units, as r1's
/// kernelbase.dll has them ("MUI" in 14 bytes, "MOFDATA","MUI" in 30).
static void cfg_msz(unsigned char *d, unsigned *at, unsigned pair, const WCHAR *list) {
    unsigned units = 0;
    while (list[units]) {
        while (list[units])
            units++;
        units++;
    }
    *at = pw_align(*at, 8);
    pw32(d, pair, *at);
    pw32(d, pair + 4, 2 * (units + 3));
    for (unsigned i = 0; i < units; i++)
        pw16(d, *at + 2 * i, list[i]);
    *at += 2 * (units + 3);
}

static void cfg_str(unsigned char *d, unsigned *at, unsigned pair, const WCHAR *s) {
    unsigned n = wlen(s) + 1;
    *at = pw_align(*at, 8);
    pw32(d, pair, *at);
    pw32(d, pair + 4, 2 * n);
    for (unsigned i = 0; i < n; i++)
        pw16(d, *at + 2 * i, s[i]);
    *at += 2 * n;
}

/// An RT_MUI configuration in the layout r1 dumped from kernelbase.dll
/// (see the header). `mui` 0 writes a language-neutral file's, 1 a
/// satellite's for `lang`. Returns its length.
static unsigned mui_cfg(unsigned char *d, int mui, unsigned location, const WCHAR *lang) {
    fill(d, 256, 0);
    pw32(d, 0x00, 0xFECDFECDu);
    pw32(d, 0x08, 0x10000);
    pw32(d, 0x10, mui ? 0x12 : 0x11);
    pw32(d, 0x18, location);
    for (unsigned i = 0; i < 16; i++) {
        d[0x1c + i] = (unsigned char)(0x80 + i); /* service checksum */
        d[0x2c + i] = (unsigned char)(0x40 + i); /* checksum */
    }
    unsigned at = 0x88;
    if (!mui)
        cfg_msz(d, &at, 0x54, L"M9MAIN\0MUI\0");
    cfg_msz(d, &at, 0x64, L"M9TAG\0MUI\0");
    at = pw_align(at, 8);
    pw32(d, 0x6c, at);
    pw32(d, 0x70, 4);
    pw32(d, at, 6); /* RT_STRING */
    at += 4;
    if (mui)
        cfg_str(d, &at, 0x74, lang);
    else
        cfg_str(d, &at, 0x7c, L"en-US");
    at = pw_align(at, 8);
    pw32(d, 0x04, at);
    return at;
}

/// An RT_STRING block with the given strings (index = id within the block).
static unsigned sb_make(unsigned char *d, const char *const s[16]) {
    unsigned at = 0;
    for (unsigned slot = 0; slot < 16; slot++) {
        unsigned n = s[slot] ? slen_(s[slot]) : 0;
        pw16(d, at, n);
        for (unsigned i = 0; i < n; i++)
            pw16(d, at + 2 + 2 * i, (unsigned char)s[slot][i]);
        at += 2 + 2 * n;
    }
    return at;
}

static const char *const SAT_VK[2] = {"int", "ext"};      /* UltimateFallbackLocation 1 and 2 */
static const WCHAR *const SAT_NAME[2] = {L"m9sat.dll", L"m9satx.dll"};
static const WCHAR *const SAT_LANG[2] = {L"it-IT", L"de-DE"};
static const unsigned SAT_LID[2] = {0x0410, 0x0407};
static WCHAR sat_ln[2][MAX_PATH], sat_mui[2][2][MAX_PATH], sat_sub[2][MAX_PATH];
static unsigned char sat_cfg[256], sat_sb[2][512];
static pw_res sat_res[8];

static void sres(unsigned i, const WCHAR *type_s, unsigned type_id, unsigned lang, const void *data, unsigned size) {
    sat_res[i].type_s = type_s;
    sat_res[i].type_id = type_id;
    sat_res[i].name_s = 0;
    sat_res[i].name_id = 1;
    sat_res[i].lang = lang;
    sat_res[i].data = data;
    sat_res[i].size = size;
}

/// Write the LN file of variant `v` and its two satellites; 0 or the first
/// error (-1: the image did not fit).
static int sat_write(unsigned v) {
    unsigned cl = mui_cfg(sat_cfg, 0, v ? 2 : 1, 0);
    static const char *const ln0[16] = {0, "ln-0000:1", 0, 0, 0, "ln-0000:5"};
    static const char *const ln9[16] = {0, "ln-0409:1", "ln-0409:2"};
    unsigned n0 = sb_make(sat_sb[0], ln0), n9 = sb_make(sat_sb[1], ln9);
    sres(0, L"MUI", 0, 0x0409, sat_cfg, cl);
    sres(1, L"M9MAIN", 0, 0x0000, "main:0000", 9);
    sres(2, L"M9TAG", 0, 0x0000, "ln:0000", 7);
    sres(3, L"M9TAG", 0, 0x0409, "ln:0409", 7);
    sres(4, 0, 6, 0x0000, sat_sb[0], n0);
    sres(5, 0, 6, 0x0409, sat_sb[1], n9);
    if (!pw_build(0, 0x180000000ull, sat_res, 6))
        return -1;
    int e = write_file(sat_ln[v], pw_file, pw_len);
    if (e)
        return e;
    for (unsigned l = 0; l < 2; l++) {
        static const char *const it[16] = {0, "it-IT:1", 0, "it-IT:3"};
        static const char *const de[16] = {0, "de-DE:1", 0, 0, "de-DE:4"};
        unsigned cm = mui_cfg(sat_cfg, 1, v ? 2 : 1, SAT_LANG[l]);
        unsigned ns = sb_make(sat_sb[0], l ? de : it);
        sres(0, L"MUI", 0, SAT_LID[l], sat_cfg, cm);
        sres(1, L"M9TAG", 0, SAT_LID[l], l ? "sat:de-DE" : "sat:it-IT", 9);
        sres(2, 0, 6, SAT_LID[l], sat_sb[0], ns);
        if (!pw_build(0, 0x180000000ull, sat_res, 3))
            return -1;
        e = write_file(sat_mui[v][l], pw_file, pw_len);
        if (e)
            return e;
    }
    return 0;
}

/// A resource's data as text (ASCII), or the first string of a string block.
static void sat_text(HMODULE h, HRSRC r, int block) {
    if (!r) {
        out("-");
        out(num(GetLastError()));
        return;
    }
    DWORD n = SizeofResource(h, r);
    const unsigned char *d = (const unsigned char *)LockResource(LoadResource(h, r));
    if (!d) {
        out("nodata");
        return;
    }
    if (!block) {
        put_a((const char *)d, n > 48 ? 48 : n);
        return;
    }
    unsigned at = 0;
    for (unsigned slot = 0; slot < 16 && at + 2 <= n; slot++) {
        unsigned l = pr16(d, at);
        if (l && at + 2 + 2 * l <= n) {
            put_w((const WCHAR *)(d + at + 2), l > 32 ? 32 : l);
            return;
        }
        at += 2 + 2 * l;
    }
    out("?");
}

static const unsigned SATL[9] = {0x0000, 0x0400, 0x0800, 0x0409, 0x0410, 0x0407, 0x040c, 0x0010, 0x0007};

static void sat_find(const char *pfx, HMODULE h) {
    head("satellite", kcat(pfx, "findres"));
    SetLastError(0);
    sat_text(h, FindResourceW(h, MAKEINTRESOURCEW(1), L"M9TAG"), 0);
    out(" str:");
    SetLastError(0);
    sat_text(h, FindResourceW(h, MAKEINTRESOURCEW(1), MAKEINTRESOURCEW(6)), 1);
    out(" main:");
    SetLastError(0);
    sat_text(h, FindResourceW(h, MAKEINTRESOURCEW(1), L"M9MAIN"), 0);
    out("\n");
    head("satellite", kcat(pfx, "findresex"));
    for (unsigned i = 0; i < 9; i++) {
        if (i)
            out(" ");
        put_hex4(SATL[i]);
        out(":");
        SetLastError(0);
        sat_text(h, FindResourceExW(h, L"M9TAG", MAKEINTRESOURCEW(1), (WORD)SATL[i]), 0);
    }
    out("\n");
    head("satellite", kcat(pfx, "findstrex"));
    for (unsigned i = 0; i < 9; i++) {
        if (i)
            out(" ");
        put_hex4(SATL[i]);
        out(":");
        SetLastError(0);
        sat_text(h, FindResourceExW(h, MAKEINTRESOURCEW(6), MAKEINTRESOURCEW(1), (WORD)SATL[i]), 1);
    }
    out("\n");
}

static void sat_ls(const char *pfx, const char *fk, loadstrw_fn f, HMODULE h) {
    if (IS_MISSING(f)) {
        obs_s("satellite", kcat(pfx, fk), "missing");
        return;
    }
    head("satellite", kcat(pfx, fk));
    for (unsigned id = 1; id <= 6; id++) {
        if (id > 1)
            out(" ");
        int r = 0;
        DWORD exc = 0;
        wfill(lsw, 80);
        SetLastError(0);
        __try {
            r = f(h, id, lsw, 64);
        } __except (exc = GetExceptionCode(), 1) {
        }
        DWORD e = GetLastError();
        out(num(id));
        if (exc) {
            out(":exc:");
            out(numx(exc));
        } else if (r <= 0) {
            out(":");
            out(num(r));
            out("!");
            out(num(e));
        } else {
            out(":");
            out(num(r));
            out(":");
            put_w(lsw, r > 64 ? 64 : (unsigned)r);
        }
    }
    out("\n");
}

static void sat_ldrres(const char *pfx, HMODULE h, unsigned lang) {
    PVOID buf = SENT_PTR;
    SIZE_T len = SENT_SIZE;
    ULONG clen = 64;
    wfill(culture, 128);
    LONG st = 0;
    DWORD exc = 0;
    __try {
        st = LdrResFindResource_(h, L"M9TAG", MAKEINTRESOURCEW(1), (PCWSTR)(ULONG_PTR)lang, &buf, &len, culture, &clen,
                                 0);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("satellite", kcat(kcat(pfx, "ldrres"), numx(lang)));
    put_st(st, exc);
    out(" buf=");
    put_where(buf, h);
    out(" len=");
    out(len == SENT_SIZE ? "sentinel" : num((long long)len));
    put_culture(clen);
    out(" data=");
    if (readable(buf) && len != SENT_SIZE) {
        __try {
            put_a((const char *)buf, len > 48 ? 48 : (unsigned)len);
        } __except (1) {
            out("(fault)");
        }
    } else
        out("-");
    out("\n");
}

static void sat_loadalt(const char *pfx, HMODULE h, int ex, unsigned lang) {
    PVOID base = SENT_PTR;
    SIZE_T size = SENT_SIZE;
    LONG st = 0;
    DWORD exc = 0;
    __try {
        if (ex)
            st = LdrLoadAlternateResourceModuleEx_(h, (LANGID)lang, &base, &size, 0);
        else
            st = LdrLoadAlternateResourceModule_(h, &base, &size, 0);
    } __except (exc = GetExceptionCode(), 1) {
    }
    head("satellite", ex ? kcat(kcat(pfx, "loadalt"), numx(lang)) : kcat(pfx, "loadalt"));
    put_st(st, exc);
    out(" base=");
    put_where(base, h);
    out(" size=");
    out(size == SENT_SIZE ? "sentinel" : num((long long)size));
    out("\n");
}

/// Every check of one setting on the LN file `path` (loaded as `h`, or 0).
static void sat_checks(const char *pfx, const WCHAR *path, HMODULE h) {
    head("satellite", kcat(pfx, "tui"));
    out(numx(GetThreadUILanguage_()));
    out("\n");
    if (IS_MISSING(GetFileMUIPath_)) {
        obs_s("satellite", kcat(pfx, "muipath"), "missing");
    } else {
        static const DWORD flags[11] = {0, 0x4, 0x8, 0x8 | 0x10, 0x8 | 0x20, 0x8 | 0x40, 0x8 | 0x100, 0x8 | 0x200,
                                        0x8 | 0x40 | 0x100, 0x1, 0x4 | 0x8};
        static char fk[128];
        const char *k = kcat(pfx, "muipath");
        unsigned n = 0;
        while ((fk[n] = k[n]))
            n++;
        mp_fam = "satellite";
        for (unsigned i = 0; i < 11; i++)
            mp_enum(fk, numx(flags[i]), path, flags[i], 0);
        mp_enum(fk, "in-it-IT", path, MUI_LANGUAGE_NAME, L"it-IT");
        mp_enum(fk, "in-de-DE", path, MUI_LANGUAGE_NAME, L"de-DE");
        mp_enum(fk, "in-fr-FR", path, MUI_LANGUAGE_NAME, L"fr-FR");
        mp_enum(fk, "in-en-US", path, MUI_LANGUAGE_NAME, L"en-US");
        mp_fam = "muipath";
    }
    if (!h)
        return;
    sat_find(pfx, h);
    sat_ls(pfx, "lsw-user32", LoadStringW_u32, h);
    sat_ls(pfx, "lsw-kernelbase", LoadStringW_kb, h);
    if (IS_MISSING(LdrResFindResource_)) {
        obs_s("satellite", kcat(pfx, "ldrres"), "missing");
    } else {
        static const unsigned ll[5] = {0, 0x0410, 0x0407, 0x0409, 0x040c};
        for (unsigned i = 0; i < 5; i++)
            sat_ldrres(pfx, h, ll[i]);
    }
    if (IS_MISSING(LdrLoadAlternateResourceModule_))
        obs_s("satellite", kcat(pfx, "loadalt"), "missing");
    else
        sat_loadalt(pfx, h, 0, 0);
    if (IS_MISSING(LdrLoadAlternateResourceModuleEx_)) {
        obs_s("satellite", kcat(pfx, "loadalt-ex"), "missing");
    } else {
        static const unsigned al[4] = {0x0410, 0x0407, 0x040c, 0x0409};
        for (unsigned i = 0; i < 4; i++)
            sat_loadalt(pfx, h, 1, al[i]);
    }
}

static void sat_unload(const char *pfx, HMODULE h) {
    if (!IS_MISSING(LdrUnloadAlternateResourceModule_)) {
        BOOLEAN r = 0;
        DWORD exc = 0;
        __try {
            r = LdrUnloadAlternateResourceModule_(h);
        } __except (exc = GetExceptionCode(), 1) {
        }
        head("satellite", kcat(pfx, "unloadalt"));
        if (exc) {
            out("exc:");
            out(numx(exc));
        } else {
            out("ret=");
            out(numx(r));
        }
        out("\n");
    }
    SetLastError(0);
    BOOL f = FreeLibrary(h);
    obs2("satellite", kcat(pfx, "free"), f, GetLastError());
}

static HMODULE sat_load(const char *pfx, unsigned v) {
    SetLastError(0);
    HMODULE h = LoadLibraryW(sat_ln[v]);
    head("satellite", kcat(pfx, "load"));
    out(h ? "ok " : "null ");
    out(num(GetLastError()));
    out("\n");
    return h;
}

/// Apply setting `s` (1 thread it-IT, 2 thread de-DE, 3 thread fr-FR, 4
/// process de-DE) or undo it (`undo`).
static void sat_setting(const char *pfx, unsigned s, int undo) {
    static const WCHAR *const L[5] = {0, L"it-IT\0", L"de-DE\0", L"fr-FR\0", L"de-DE\0"};
    if (!s)
        return;
    set_langs_fn f = s == 4 ? SetProcessPreferredUILanguages_ : SetThreadPreferredUILanguages_;
    ULONG n = SENT_U32;
    SetLastError(0);
    BOOL r = f(MUI_LANGUAGE_NAME, undo ? 0 : L[s], &n);
    head("satellite", kcat(pfx, undo ? "unset" : "set"));
    out(num(r));
    out(" ");
    out(num(GetLastError()));
    out(" n=");
    out(n == SENT_U32 ? "sentinel" : num(n));
    out("\n");
}

static WCHAR rm_lang[64];

/// The RT_MUI of kernelbase.dll's own satellite, read through a data-file
/// mapping (r1's raw read stopped at its PE32 header).
static void sat_realmui(void) {
    if (IS_MISSING(GetFileMUIPath_)) {
        obs_s("satellite", "realmui", "missing");
        return;
    }
    ULONGLONG en = 0;
    wfill(rm_lang, 64);
    rm_lang[0] = 0;
    wfill(sat_path, 1024);
    ULONG cl = 64, cp = 1024;
    SetLastError(0);
    if (!GetFileMUIPath_(MUI_LANGUAGE_NAME, kb_path, rm_lang, &cl, sat_path, &cp, &en)) {
        obs("satellite", "realmui-path", -(long long)GetLastError());
        return;
    }
    head("satellite", "realmui-path");
    put_pathz(sat_path, 1024);
    out("\n");
    SetLastError(0);
    HMODULE m = LoadLibraryExW(sat_path, 0, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    head("satellite", "realmui");
    if (!m) {
        out("load=-");
        out(num(GetLastError()));
        out("\n");
        return;
    }
    SetLastError(0);
    HRSRC r = FindResourceW(m, MAKEINTRESOURCEW(1), L"MUI");
    const unsigned char *d = r ? (const unsigned char *)LockResource(LoadResource(m, r)) : 0;
    DWORD n = r ? SizeofResource(m, r) : 0;
    if (!d) {
        out("load=ok found=-");
        out(num(GetLastError()));
        out("\n");
    } else {
        out("load=ok found=yes size=");
        out(num(n));
        out("\n");
        dm_fam = "satellite";
        dump_mui("realmui", d, n);
        dm_fam = "muiconfig";
    }
    FreeLibrary(m);
}

static void family_satellite(void) {
    // The process list is process-wide: clear what an earlier family may
    // have left (fallback's reset passes flags 0).
    ULONG pn = SENT_U32;
    SetLastError(0);
    BOOL pr = SetProcessPreferredUILanguages_(MUI_LANGUAGE_NAME, 0, &pn);
    head("satellite", "process-clear");
    out(num(pr));
    out(" ");
    out(num(GetLastError()));
    out(" n=");
    out(pn == SENT_U32 ? "sentinel" : num(pn));
    out("\n");
    sat_realmui();
    CreateDirectoryW(satdir, 0);
    for (unsigned l = 0; l < 2; l++) {
        WCHAR *p = wput(sat_sub[l], satdir);
        p = wput(p, L"\\");
        wput(p, SAT_LANG[l]);
        CreateDirectoryW(sat_sub[l], 0);
    }
    for (unsigned v = 0; v < 2; v++) {
        WCHAR *p = wput(sat_ln[v], satdir);
        p = wput(p, L"\\");
        wput(p, SAT_NAME[v]);
        for (unsigned l = 0; l < 2; l++) {
            p = wput(sat_mui[v][l], sat_sub[l]);
            p = wput(p, L"\\");
            p = wput(p, SAT_NAME[v]);
            wput(p, L".mui");
        }
        obs("satellite", kcat(SAT_VK[v], "write"), sat_write(v));
    }
    static const DWORD iflags[5] = {MUI_QUERY_TYPE, MUI_QUERY_CHECKSUM, MUI_QUERY_LANGUAGE_NAME,
                                    MUI_QUERY_RESOURCE_TYPES, 0xF};
    static const char *const SK[5] = {"default", "thread-it", "thread-de", "thread-fr", "process-de"};
    for (unsigned v = 0; v < 2; v++) {
        const char *vk = SAT_VK[v];
        if (IS_MISSING(GetFileMUIInfo_)) {
            obs_s("satellite", kcat(vk, "muiinfo"), "missing");
        } else {
            mi_fam = "satellite";
            static const char *const fk[2][3] = {{"int-muiinfo-ln", "int-muiinfo-it", "int-muiinfo-de"},
                                                 {"ext-muiinfo-ln", "ext-muiinfo-it", "ext-muiinfo-de"}};
            const WCHAR *fp[3] = {sat_ln[v], sat_mui[v][0], sat_mui[v][1]};
            for (unsigned f = 0; f < 3; f++)
                for (unsigned i = 0; i < 5; i++)
                    mi_one(fk[v][f], fp[f], iflags[i]);
            mi_fam = "muiinfo";
        }
        for (unsigned s = 0; s < 5; s++) {
            static char pfx[64];
            const char *k = kcat(vk, SK[s]);
            unsigned n = 0;
            while ((pfx[n] = k[n]))
                n++;
            sat_setting(pfx, s, 0);
            HMODULE h = sat_load(pfx, v);
            sat_checks(pfx, sat_ln[v], h);
            if (h)
                sat_unload(pfx, h);
            sat_setting(pfx, s, 1);
        }
        // A satellite chosen under the default list, then the list changed
        // without reloading: whether the choice is kept per module.
        static char pfx2[64], pfx3[64];
        const char *k = kcat(vk, "cached-default");
        unsigned n = 0;
        while ((pfx2[n] = k[n]))
            n++;
        k = kcat(vk, "cached-it");
        n = 0;
        while ((pfx3[n] = k[n]))
            n++;
        HMODULE h = sat_load(pfx2, v);
        if (h) {
            sat_find(pfx2, h);
            sat_setting(pfx3, 1, 0);
            sat_find(pfx3, h);
            sat_ls(pfx3, "lsw-user32", LoadStringW_u32, h);
            sat_setting(pfx3, 1, 1);
            sat_unload(pfx3, h);
        }
    }
    if (IS_MISSING(LdrFlushAlternateResourceModules_)) {
        obs_s("satellite", "flushalt", "missing");
    } else {
        ULONG_PTR r = 0;
        DWORD exc = 0;
        __try {
            r = LdrFlushAlternateResourceModules_(0, 0, 0, 0);
        } __except (exc = GetExceptionCode(), 1) {
        }
        head("satellite", "flushalt");
        if (exc) {
            out("exc:");
            out(numx(exc));
        } else {
            out("ret=");
            out(numx(r & 0xff));
        }
        out("\n");
    }
    unsigned failed = 0;
    DWORD first = 0;
    for (unsigned v = 0; v < 2; v++) {
        for (unsigned l = 0; l < 2; l++)
            if (!DeleteFileW(sat_mui[v][l]) && !failed++)
                first = GetLastError();
        if (!DeleteFileW(sat_ln[v]) && !failed++)
            first = GetLastError();
    }
    for (unsigned l = 0; l < 2; l++)
        if (!RemoveDirectoryW(sat_sub[l]) && !failed++)
            first = GetLastError();
    if (!RemoveDirectoryW(satdir) && !failed++)
        first = GetLastError();
    obs2("satellite", "cleanup", failed, first);
}

// ------------------------------------------------------------ loadcheck

static WCHAR lc_path[MAX_PATH];

static void family_loadcheck(void) {
    static const struct {
        const char *key;
        unsigned flags;
        unsigned long long base;
    } V[6] = {
        {"r1-0x500000000", PW_R1, 0x500000000ull},
        {"r1-0x180000000", PW_R1, 0x180000000ull},
        {"stripped-0x180000000", PW_STRIPPED, 0x180000000ull},
        {"noreloc-0x180000000", PW_NORELOC, 0x180000000ull},
        {"r2-0x500000000", 0, 0x500000000ull},
        {"r2-0x180000000", 0, 0x180000000ull},
    };
    for (unsigned i = 0; i < 6; i++) {
        WCHAR *p = wput(lc_path, workdir);
        p = wput(p, L"\\lc");
        p = wnum(p, i);
        wput(p, L".dll");
        head("loadcheck", V[i].key);
        if (!pw_build(V[i].flags, V[i].base, gen_res, gen_n)) {
            out("build=failed\n");
            continue;
        }
        int e = write_file(lc_path, pw_file, pw_len);
        if (e) {
            out("write=");
            out(num(e));
            out("\n");
            continue;
        }
        MEMORY_BASIC_INFORMATION mb;
        int freebase = VirtualQuery((void *)(ULONG_PTR)V[i].base, &mb, sizeof mb) && mb.State == MEM_FREE;
        out("base-free=");
        out(freebase ? "yes" : "no");
        // RtlNtStatusToDosError records its argument as the thread's last
        // NTSTATUS: start from 0, so the status printed is the load's.
        if (!IS_MISSING(RtlNtStatusToDosError_))
            RtlNtStatusToDosError_(0);
        SetLastError(0);
        HMODULE h = LoadLibraryW(lc_path);
        DWORD err = GetLastError();
        ULONG st = IS_MISSING(RtlGetLastNtStatus_) ? 0 : RtlGetLastNtStatus_();
        out(h ? " load=ok e=" : " load=null e=");
        out(num(err));
        out(" st=");
        out(IS_MISSING(RtlGetLastNtStatus_) ? "missing" : numx(st));
        if (h) {
            out(" at-base=");
            out((ULONG_PTR)h == V[i].base ? "yes" : "no");
            SetLastError(0);
            HRSRC r = FindResourceW(h, MAKEINTRESOURCEW(1), L"LANGTAG");
            out(" res=");
            if (r)
                tok_found(h, r, 0);
            else {
                out("-");
                out(num(GetLastError()));
            }
            FreeLibrary(h);
        }
        out(" deleted=");
        out(num(DeleteFileW(lc_path)));
        out("\n");
    }
}

// ------------------------------------------------------------ entry

#define K(m, t, n) ((t)(void *)resolve(m, n))

void entry(void) {
    k32_ = GetModuleHandleW(L"kernel32.dll");
    nt_ = GetModuleHandleW(L"ntdll.dll");
    kb_ = LoadLibraryW(L"kernelbase.dll");
    u32_ = LoadLibraryW(L"user32.dll");
    shlw_ = LoadLibraryW(L"shlwapi.dll");
    adv_ = LoadLibraryW(L"advapi32.dll");
    head("modules", 0);
    out("kernelbase=");
    out(kb_ ? "yes" : "no");
    out(" user32=");
    out(u32_ ? "yes" : "no");
    out(" shlwapi=");
    out(shlw_ ? "yes" : "no");
    out(" advapi32=");
    out(adv_ ? "yes" : "no");
    out("\n");

    SetThreadPreferredUILanguages_ = K(k32_, set_langs_fn, "SetThreadPreferredUILanguages");
    SetProcessPreferredUILanguages_ = K(k32_, set_langs_fn, "SetProcessPreferredUILanguages");
    SetThreadUILanguage_ = K(k32_, set_ui_fn, "SetThreadUILanguage");
    GetThreadUILanguage_ = K(k32_, get_ui_fn, "GetThreadUILanguage");
    GetFileMUIPath_ = K(k32_, mui_path_fn, "GetFileMUIPath");
    GetFileMUIInfo_ = K(k32_, mui_info_fn, "GetFileMUIInfo");
    LoadStringBaseW_ = K(k32_, loadstrw_fn, "LoadStringBaseW");
    LoadStringBaseExW_ = K(k32_, loadstrex_fn, "LoadStringBaseExW");
    LoadStringW_u32 = K(u32_, loadstrw_fn, "LoadStringW");
    LoadStringA_u32 = K(u32_, loadstra_fn, "LoadStringA");
    // kernelbase's own LoadStringW/A, under their names in kernelbase.
    LoadStringW_kb = (loadstrw_fn)(void *)GetProcAddress(kb_, "LoadStringW");
    LoadStringA_kb = (loadstra_fn)(void *)GetProcAddress(kb_, "LoadStringA");
    if (!LoadStringW_kb) {
        obs_s("missing", 0, "kernelbase!LoadStringW");
        LoadStringW_kb = (loadstrw_fn)(void *)missing_fn;
    }
    if (!LoadStringA_kb) {
        obs_s("missing", 0, "kernelbase!LoadStringA");
        LoadStringA_kb = (loadstra_fn)(void *)missing_fn;
    }
    SHLoad_shlwapi = K(shlw_, shload_fn, "SHLoadIndirectString");
    SHLoad_kb = (shload_fn)(void *)GetProcAddress(kb_, "SHLoadIndirectString");
    if (!SHLoad_kb) {
        obs_s("missing", 0, "kernelbase!SHLoadIndirectString");
        SHLoad_kb = (shload_fn)(void *)missing_fn;
    }
    RegLoadMUIStringW_ = K(adv_, regmuiw_fn, "RegLoadMUIStringW");
    RegLoadMUIStringA_ = K(adv_, regmuia_fn, "RegLoadMUIStringA");
    RegCreateKeyExW_ = K(adv_, regcreate_fn, "RegCreateKeyExW");
    RegSetValueExW_ = K(adv_, regset_fn, "RegSetValueExW");
    RegCloseKey_ = K(adv_, regclose_fn, "RegCloseKey");
    RegDeleteKeyW_ = K(adv_, regdel_fn, "RegDeleteKeyW");

    LdrFindResource_U_ = K(nt_, ldr_find_u_fn, "LdrFindResource_U");
    LdrAccessResource_ = K(nt_, ldr_access_fn, "LdrAccessResource");
    RtlLoadString_ = K(nt_, rtl_load_string_fn, "RtlLoadString");
    LdrResFindResource_ = K(nt_, res_find_fn, "LdrResFindResource");
    LdrResFindResourceDirectory_ = K(nt_, res_find_dir_fn, "LdrResFindResourceDirectory");
    LdrResSearchResource_ = K(nt_, res_search_fn, "LdrResSearchResource");
    LdrResGetRCConfig_ = K(nt_, res_rcconfig_fn, "LdrResGetRCConfig");
    LdrResRelease_ = K(nt_, res_release_fn, "LdrResRelease");
    LdrpResGetMappingSize_ = K(nt_, res_mapsize_fn, "LdrpResGetMappingSize");
    LdrpResGetResourceDirectory_ = K(nt_, res_getdir_fn, "LdrpResGetResourceDirectory");
    LdrLoadAlternateResourceModule_ = K(nt_, load_alt_fn, "LdrLoadAlternateResourceModule");
    LdrLoadAlternateResourceModuleEx_ = K(nt_, load_alt_ex_fn, "LdrLoadAlternateResourceModuleEx");
    LdrUnloadAlternateResourceModule_ = K(nt_, unload_alt_fn, "LdrUnloadAlternateResourceModule");
    LdrUnloadAlternateResourceModuleEx_ = K(nt_, unload_alt_ex_fn, "LdrUnloadAlternateResourceModuleEx");
    LdrFlushAlternateResourceModules_ = K(nt_, zero4_fn, "LdrFlushAlternateResourceModules");
    LdrAlternateResourcesEnabled_ = K(nt_, zero4_fn, "LdrAlternateResourcesEnabled");

    sysroot_n = GetWindowsDirectoryW(sysroot, MAX_PATH);
    if (sysroot_n >= MAX_PATH)
        sysroot_n = 0;
    GetSystemDirectoryW(sysdir, MAX_PATH);
    WCHAR *p = wput(kb_path, sysdir);
    wput(p, L"\\kernelbase.dll");
    p = wput(nt_path, sysdir);
    wput(p, L"\\ntdll.dll");
    p = wput(missing_path, sysdir);
    wput(p, L"\\m9-missing.dll");
    GetModuleFileNameW(0, exe_path, MAX_PATH);
    unsigned n = GetCurrentDirectoryW(MAX_PATH - 40, workdir);
    if (n && workdir[n - 1] == '\\')
        workdir[--n] = 0;
    wcat(workdir + n, L"\\m9_mui_probe.tmp");
    workdir_n = wlen(workdir);
    CreateDirectoryW(workdir, 0);
    p = wput(gen_path, workdir);
    wput(p, L"\\m9mui.dll");
    obs("setup", "gen", make_gen());
    n = GetCurrentDirectoryW(MAX_PATH - 40, satdir);
    if (n && satdir[n - 1] == '\\')
        satdir[--n] = 0;
    wcat(satdir + n, L"\\m9_mui_probe.sat");
    satdir_n = wlen(satdir);

    if (fam("fallback", family_fallback) && fam("muipath", family_muipath) && fam("muiconfig", family_muiconfig) &&
        fam("ldrres", family_ldrres) && fam("indirect", family_indirect)) {
        // Probe r2's families (D667 item 7), after r1's. RtlGetLastNtStatus
        // is resolved here so a missing one prints after r1's lines.
        RtlGetLastNtStatus_ = K(nt_, last_status_fn, "RtlGetLastNtStatus");
        RtlNtStatusToDosError_ = K(nt_, status_to_error_fn, "RtlNtStatusToDosError");
        if (fam("satellite", family_satellite) && fam("loadcheck", family_loadcheck))
            obs_s("end", 0, "ok");
    }
    SetLastError(0);
    BOOL d = DeleteFileW(gen_path);
    obs2("cleanup", "gen", d, GetLastError());
    d = RemoveDirectoryW(workdir);
    obs2("cleanup", "dir", d, GetLastError());
    ExitProcess(0);
}
