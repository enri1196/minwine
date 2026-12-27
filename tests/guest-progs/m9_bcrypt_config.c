// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 39 (D630 to D639): bcrypt.dll's CNG configuration exports,
// checked by the program itself against Windows 11 24H2's answers in native
// run r2 of m9_bcrypt_config_probe (GitHub run 46728267302, windows-2025,
// Windows Server 2025 10.0.26100, built from 2bec83d;
// docs/m9-evidence/task39-bcrypt-config-r2-windows/m9_bcrypt_config_probe/;
// run r1 46716818558 settled the earlier points, D635, D638). Wine has no
// CNG configuration (its exports are stubs), so there is no golden (D49,
// D634 item 4).
//
// The program compiles the probe itself (m9_bcrypt_config_probe.c, included
// below with its output captured) and runs its families in r2's order:
// exports, registry, enum, resolve, registered, iface, ifcall, ctx, fn,
// provider, child (a second process, this program with "--child view"),
// notify (an event set by a change another process, this program with
// "--child change", makes), concurrent, props, r2, precedence (opened and
// enumerated here and in a second process), cleanup, audit and hazard.
// Every line a family prints is compared, field by field, with r2's line of
// the same key (R2 below, copied verbatim by the awk line; crates/cng's test
// the_config_case_embeds_r2 keeps the copy equal to the evidence), and every
// R2 line must be printed. Registry dump lines are keyed by their path (and
// a value's name too). Each family changes the configuration only through
// names of its own and undoes it (the cleanup family's digests compare the
// trees with the run's start), so the case can run natively
// (m9-inherit-windows) and leaves the machine as it found it.
//
// Not run: token and priv, which observe the caller's token (minwine's
// processes answer as an elevated administrator, D637; its advapi32 lacks
// the restricted-token functions).
//
// Lines and fields not compared, with the reason the program prints at its
// start ("skip <key prefix>: <reason>", "mask <key> <field>: <reason>"):
// - the runner's own state, which an inbox system and minwine's prefix do
//   not have: the Azure Integrated HSM key storage provider's registration
//   (D639 item 2) wherever it shows (its registry keys and query lines, the
//   list it is in, the sizes and orders that count it) and the Schannel
//   cipher-suite policy (D639 item 3: its registry lines, and the 0x10002
//   function lists it filters, so the per-suite lines of Default and SSL);
//   the Cryptography key's other subkeys, which minwine does not seed;
// - recorded differences: list order for the creating process (D635 item
//   3, D638 item 4), r1's and r2's 0xC000003E resolution (D639 item 3), a
//   direct registry write signalling the notification (D639 item 4), the
//   handle counts the watcher thread changes (and GetProcessHandleCount is
//   post-M9 in minwine, read as 0), padding bytes 26100 leaves unset
//   (words= is compared by its pointers and its length, same-layout= not
//   at all, wrote= by whether it is zero), and the hazard family's three
//   statuses Windows answers before reading a bad name pointer;
// - what the run itself varies: the concurrent family's counts per
//   outcome, and Composite-ML-DSA's ParameterSetNameList (its value holds
//   pointers; minwine lacks it, a Task 38 gap);
// - r2_open's provider image version.dll, which minwine's system directory
//   does not have (so its named opens answer STATUS_DLL_NOT_FOUND there).
//
// Each family prints "<family>: ok" or one "FAIL <family> <key> <field> got
// <x> want <y>" line per difference, then "m9 bcrypt config: pass" (or
// "fail"); the exit code is the number of failures (at most 255). No
// address, pid or host path is printed.

#include <windows.h>

// The probe's output goes through WriteFile (k32.h's out_n): captured.
static BOOL WINAPI fx_write(HANDLE h, LPCVOID p, DWORD n, LPDWORD w, LPOVERLAPPED o);
#define WriteFile fx_write
#define entry probe_entry
#include "m9_bcrypt_config_probe.c"
#undef entry
#undef WriteFile

// ------------------------------------------------------------ r2's lines

// The rows between BEGIN and END are generated; never edit them by hand.
// Regenerate them with (r2's stdout as the input file):
//   awk -v F=' load exports registry enum resolve registered iface ifcall ctx fn provider child notify concurrent props r2 precedence cleanup audit hazard ' '{ sub(/\r$/, "") } /^observe begin-/ { f = substr($2, 7) } /^observe / && index(F, " " (f == "" ? "load" : f) " ") { gsub(/\\/, "\\\\"); gsub(/"/, "\\\""); print "    \"" substr($0, 9) "\"," }'
// (crates/cng's test the_config_case_embeds_r2 checks them).
// BEGIN r2
static const char *const R2[] = {
    "load-modules bcrypt=set error=0 advapi32=set ntdll=set",
    "missing GetHashInterface",
    "missing GetCipherInterface",
    "missing GetAsymmetricEncryptionInterface",
    "missing GetSecretAgreementInterface",
    "missing GetSignatureInterface",
    "missing GetRngInterface",
    "begin-exports ",
    "exports-count present=60 of=66 GetKeyDerivationInterface=no",
    "exports-directory names=60 functions=60 ordinal-base=1",
    "exports-entry BCryptAddContextFunction ordinal=1 shares=-",
    "exports-entry BCryptAddContextFunctionProvider ordinal=2 shares=-",
    "exports-entry BCryptCloseAlgorithmProvider ordinal=3 shares=-",
    "exports-entry BCryptConfigureContext ordinal=4 shares=-",
    "exports-entry BCryptConfigureContextFunction ordinal=5 shares=-",
    "exports-entry BCryptCreateContext ordinal=6 shares=-",
    "exports-entry BCryptCreateHash ordinal=7 shares=-",
    "exports-entry BCryptCreateMultiHash ordinal=8 shares=-",
    "exports-entry BCryptDecapsulate ordinal=9 shares=-",
    "exports-entry BCryptDecrypt ordinal=10 shares=-",
    "exports-entry BCryptDeleteContext ordinal=11 shares=-",
    "exports-entry BCryptDeriveKey ordinal=12 shares=-",
    "exports-entry BCryptDeriveKeyCapi ordinal=13 shares=-",
    "exports-entry BCryptDeriveKeyPBKDF2 ordinal=14 shares=-",
    "exports-entry BCryptDestroyHash ordinal=15 shares=-",
    "exports-entry BCryptDestroyKey ordinal=16 shares=-",
    "exports-entry BCryptDestroySecret ordinal=17 shares=-",
    "exports-entry BCryptDuplicateHash ordinal=18 shares=-",
    "exports-entry BCryptDuplicateKey ordinal=19 shares=-",
    "exports-entry BCryptEncapsulate ordinal=20 shares=-",
    "exports-entry BCryptEncrypt ordinal=21 shares=-",
    "exports-entry BCryptEnumAlgorithms ordinal=22 shares=-",
    "exports-entry BCryptEnumContextFunctionProviders ordinal=23 shares=-",
    "exports-entry BCryptEnumContextFunctions ordinal=24 shares=-",
    "exports-entry BCryptEnumContexts ordinal=25 shares=-",
    "exports-entry BCryptEnumProviders ordinal=26 shares=-",
    "exports-entry BCryptEnumRegisteredProviders ordinal=27 shares=-",
    "exports-entry BCryptExportKey ordinal=28 shares=-",
    "exports-entry BCryptFinalizeKeyPair ordinal=29 shares=-",
    "exports-entry BCryptFinishHash ordinal=30 shares=-",
    "exports-entry BCryptFreeBuffer ordinal=31 shares=-",
    "exports-entry BCryptGenRandom ordinal=32 shares=-",
    "exports-entry BCryptGenerateKeyPair ordinal=33 shares=-",
    "exports-entry BCryptGenerateSymmetricKey ordinal=34 shares=-",
    "exports-entry BCryptGetFipsAlgorithmMode ordinal=35 shares=-",
    "exports-entry BCryptGetProperty ordinal=36 shares=-",
    "exports-entry BCryptHash ordinal=37 shares=-",
    "exports-entry BCryptHashData ordinal=38 shares=-",
    "exports-entry BCryptImportKey ordinal=39 shares=-",
    "exports-entry BCryptImportKeyPair ordinal=40 shares=-",
    "exports-entry BCryptKeyDerivation ordinal=41 shares=-",
    "exports-entry BCryptOpenAlgorithmProvider ordinal=42 shares=-",
    "exports-entry BCryptProcessMultiOperations ordinal=43 shares=-",
    "exports-entry BCryptQueryContextConfiguration ordinal=44 shares=-",
    "exports-entry BCryptQueryContextFunctionConfiguration ordinal=45 shares=-",
    "exports-entry BCryptQueryContextFunctionProperty ordinal=46 shares=-",
    "exports-entry BCryptQueryProviderRegistration ordinal=47 shares=-",
    "exports-entry BCryptRegisterConfigChangeNotify ordinal=48 shares=-",
    "exports-entry BCryptRegisterProvider ordinal=49 shares=-",
    "exports-entry BCryptRemoveContextFunction ordinal=50 shares=-",
    "exports-entry BCryptRemoveContextFunctionProvider ordinal=51 shares=-",
    "exports-entry BCryptResolveProviders ordinal=52 shares=-",
    "exports-entry BCryptSecretAgreement ordinal=53 shares=-",
    "exports-entry BCryptSetAuditingInterface ordinal=54 shares=-",
    "exports-entry BCryptSetContextFunctionProperty ordinal=55 shares=-",
    "exports-entry BCryptSetProperty ordinal=56 shares=-",
    "exports-entry BCryptSignHash ordinal=57 shares=-",
    "exports-entry BCryptUnregisterConfigChangeNotify ordinal=58 shares=-",
    "exports-entry BCryptUnregisterProvider ordinal=59 shares=-",
    "exports-entry BCryptVerifySignature ordinal=60 shares=-",
    "begin-registry ",
    "registry-cryptography open=0 subkeys=Configuration,ECCParameters,Ngc,Providers,WebSignIn sddl=O:SYG:SYD:AI(A;CIID;KR;;;BU)(A;CIID;KA;;;BA)(A;CIID;KA;;;SY)(A;CIIOID;KA;;;CO)(A;CIID;KR;;;AC)(A;CIID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-cfg-key (root) subkeys=2 values=0 sddl=O:SYG:SYD:AI(A;CIID;KR;;;BU)(A;CIID;KA;;;BA)(A;CIID;KA;;;SY)(A;CIIOID;KA;;;CO)(A;CIID;KR;;;AC)(A;CIID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-cfg-key Domain subkeys=1 values=0 sddl=O:SYG:SYD:PAI(A;OICI;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIO;SDGXGWGR;;;CY)(A;OICIIO;RC;;;OW)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KA;;;BA)(A;CIIO;GA;;;BA)(A;;KA;;;SY)(A;CIIO;GA;;;SY)",
    "registry-cfg-key Domain/Default subkeys=0 values=1 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Domain/Default name=Flags type=4 len=4 data=00000000",
    "registry-cfg-key Local subkeys=2 values=0 sddl=O:SYG:SYD:PAI(A;OICI;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIO;SDGXGWGR;;;CY)(A;OICIIO;RC;;;OW)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KA;;;BA)(A;CIIO;GA;;;BA)(A;;KA;;;SY)(A;CIIO;GA;;;SY)",
    "registry-cfg-key Local/Default subkeys=11 values=1 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default name=Flags type=4 len=4 data=00000000",
    "registry-cfg-key Local/Default/00000001 subkeys=9 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000001 name=(empty) type=1 len=46 data=CRYPT_CIPHER_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000001 name=Functions type=7 len=124 data=AES\\u00003DES\\u00003DES_112\\u0000XTS-AES\\u0000DESX\\u0000DES\\u0000RC2\\u0000RC4\\u0000CHACHA20_POLY1305\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/3DES subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000001/3DES name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/3DES name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/3DES/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000001/3DES/Properties name=KeyLength type=3 len=4 data=80000000",
    "registry-cfg-key Local/Default/00000001/3DES_112 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000001/3DES_112 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/3DES_112 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/3DES_112/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000001/3DES_112/Properties name=KeyLength type=3 len=4 data=70000000",
    "registry-cfg-key Local/Default/00000001/AES subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000001/AES name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/AES name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/AES/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000001/AES/Properties name=KeyLength type=3 len=4 data=80000000",
    "registry-cfg-key Local/Default/00000001/CHACHA20_POLY1305 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000001/CHACHA20_POLY1305 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/CHACHA20_POLY1305 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/DES subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000001/DES name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/DES name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/DES/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000001/DES/Properties name=KeyLength type=3 len=4 data=80000000",
    "registry-cfg-key Local/Default/00000001/DESX subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000001/DESX name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/DESX name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/DESX/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000001/DESX/Properties name=KeyLength type=3 len=4 data=80000000",
    "registry-cfg-key Local/Default/00000001/RC2 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000001/RC2 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/RC2 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/RC2/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000001/RC2/Properties name=KeyLength type=3 len=4 data=80000000",
    "registry-cfg-key Local/Default/00000001/RC4 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000001/RC4 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/RC4 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000001/RC4/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000001/RC4/Properties name=KeyLength type=3 len=4 data=80000000",
    "registry-cfg-key Local/Default/00000001/XTS-AES subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000001/XTS-AES name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000001/XTS-AES name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002 subkeys=18 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000002 name=(empty) type=1 len=42 data=CRYPT_HASH_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000002 name=Functions type=7 len=276 data=SHA256\\u0000SHA384\\u0000SHA512\\u0000SHA3-256\\u0000SHA3-384\\u0000SHA3-512\\u0000CSHAKE128\\u0000CSHAKE256\\u0000KMAC128\\u0000KMAC256\\u0000SHAKE128\\u0000SHAKE256\\u0000SHA1\\u0000MD5\\u0000MD4\\u0000MD2\\u0000AES-GMAC\\u0000AES-CMAC\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/AES-CMAC subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/AES-CMAC name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/AES-CMAC name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/AES-GMAC subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/AES-GMAC name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/AES-GMAC name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/CSHAKE128 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/CSHAKE128 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/CSHAKE128 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/CSHAKE256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/CSHAKE256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/CSHAKE256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/KMAC128 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/KMAC128 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/KMAC128 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/KMAC256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/KMAC256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/KMAC256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/MD2 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/MD2 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/MD2 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/MD4 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/MD4 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/MD4 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/MD5 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/MD5 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/MD5 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHA1 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHA1 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHA1 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHA256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHA3-256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHA3-256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHA3-256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHA3-384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHA3-384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHA3-384 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHA3-512 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHA3-512 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHA3-512 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHA384 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHA512 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHA512 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHA512 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHAKE128 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHAKE128 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHAKE128 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000002/SHAKE256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000002/SHAKE256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000002/SHAKE256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000003 subkeys=1 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000003 name=(empty) type=1 len=76 data=CRYPT_ASYMMETRIC_ENCRYPTION_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000003 name=Functions type=7 len=10 data=RSA\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000003/RSA subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000003/RSA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000003/RSA name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000003/RSA/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000003/RSA/Properties name=KeyLength type=3 len=4 data=00040000",
    "registry-cfg-key Local/Default/00000004 subkeys=5 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000004 name=(empty) type=1 len=66 data=CRYPT_SECRET_AGREEMENT_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000004 name=Functions type=7 len=78 data=DH\\u0000ECDH_P256\\u0000ECDH_P384\\u0000ECDH_P521\\u0000ECDH\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000004/DH subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000004/DH name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000004/DH name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000004/DH/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000004/DH/Properties name=KeyLength type=3 len=4 data=00040000",
    "registry-cfg-key Local/Default/00000004/ECDH subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000004/ECDH name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000004/ECDH name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000004/ECDH_P256 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000004/ECDH_P256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000004/ECDH_P256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000004/ECDH_P256/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000004/ECDH_P256/Properties name=KeyLength type=3 len=4 data=00010000",
    "registry-cfg-key Local/Default/00000004/ECDH_P384 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000004/ECDH_P384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000004/ECDH_P384 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000004/ECDH_P384/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000004/ECDH_P384/Properties name=KeyLength type=3 len=4 data=80010000",
    "registry-cfg-key Local/Default/00000004/ECDH_P521 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000004/ECDH_P521 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000004/ECDH_P521 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000004/ECDH_P521/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000004/ECDH_P521/Properties name=KeyLength type=3 len=4 data=09020000",
    "registry-cfg-key Local/Default/00000005 subkeys=8 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000005 name=(empty) type=1 len=52 data=CRYPT_SIGNATURE_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000005 name=Functions type=7 len=154 data=RSA_SIGN\\u0000ECDSA_P256\\u0000ECDSA_P384\\u0000ECDSA_P521\\u0000ECDSA\\u0000DSA\\u0000ML-DSA\\u0000Composite-ML-DSA\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/Composite-ML-DSA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000005/Composite-ML-DSA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/Composite-ML-DSA name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/DSA subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000005/DSA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/DSA name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/DSA/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000005/DSA/Properties name=KeyLength type=3 len=4 data=00040000",
    "registry-cfg-key Local/Default/00000005/ECDSA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000005/ECDSA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/ECDSA name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/ECDSA_P256 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000005/ECDSA_P256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/ECDSA_P256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/ECDSA_P256/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000005/ECDSA_P256/Properties name=KeyLength type=3 len=4 data=00010000",
    "registry-cfg-key Local/Default/00000005/ECDSA_P384 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000005/ECDSA_P384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/ECDSA_P384 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/ECDSA_P384/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000005/ECDSA_P384/Properties name=KeyLength type=3 len=4 data=80010000",
    "registry-cfg-key Local/Default/00000005/ECDSA_P521 subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000005/ECDSA_P521 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/ECDSA_P521 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/ECDSA_P521/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000005/ECDSA_P521/Properties name=KeyLength type=3 len=4 data=09020000",
    "registry-cfg-key Local/Default/00000005/ML-DSA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000005/ML-DSA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/ML-DSA name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/RSA_SIGN subkeys=1 values=2",
    "registry-cfg-value Local/Default/00000005/RSA_SIGN name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000005/RSA_SIGN name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000005/RSA_SIGN/Properties subkeys=0 values=1",
    "registry-cfg-value Local/Default/00000005/RSA_SIGN/Properties name=KeyLength type=3 len=4 data=00040000",
    "registry-cfg-key Local/Default/00000006 subkeys=3 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000006 name=(empty) type=1 len=40 data=CRYPT_RNG_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000006 name=Functions type=7 len=58 data=RNG\\u0000FIPS186DSARNG\\u0000DUALECRNG\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000006/DUALECRNG subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000006/DUALECRNG name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000006/DUALECRNG name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000006/FIPS186DSARNG subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000006/FIPS186DSARNG name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000006/FIPS186DSARNG name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000006/RNG subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000006/RNG name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000006/RNG name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007 subkeys=7 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000007 name=(empty) type=1 len=62 data=CRYPT_KEY_DERIVATION_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000007 name=Functions type=7 len=160 data=SP800_108_CTR_HMAC\\u0000SP800_56A_CONCAT\\u0000PBKDF2\\u0000CAPI_KDF\\u0000TLS1_1_KDF\\u0000TLS1_2_KDF\\u0000HKDF\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007/CAPI_KDF subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000007/CAPI_KDF name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000007/CAPI_KDF name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007/HKDF subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000007/HKDF name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000007/HKDF name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007/PBKDF2 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000007/PBKDF2 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000007/PBKDF2 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007/SP800_108_CTR_HMAC subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000007/SP800_108_CTR_HMAC name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000007/SP800_108_CTR_HMAC name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007/SP800_56A_CONCAT subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000007/SP800_56A_CONCAT name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000007/SP800_56A_CONCAT name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007/TLS1_1_KDF subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000007/TLS1_1_KDF name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000007/TLS1_1_KDF name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000007/TLS1_2_KDF subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000007/TLS1_2_KDF name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000007/TLS1_2_KDF name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000008 subkeys=2 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00000008 name=(empty) type=1 len=68 data=CRYPT_KEY_ENCAPSULATION_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00000008 name=Functions type=7 len=50 data=ML-KEM\\u0000Composite-ML-KEM\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000008/Composite-ML-KEM subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000008/Composite-ML-KEM name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000008/Composite-ML-KEM name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00000008/ML-KEM subkeys=0 values=2",
    "registry-cfg-value Local/Default/00000008/ML-KEM name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00000008/ML-KEM name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010001 subkeys=1 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00010001 name=(empty) type=1 len=56 data=CRYPT_KEY_STORAGE_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00010001 name=Functions type=7 len=26 data=KEY_STORAGE\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010001/KEY_STORAGE subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010001/KEY_STORAGE name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010001/KEY_STORAGE name=Providers type=7 len=186 data=Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider\\u0000Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002 subkeys=48 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00010002 name=(empty) type=1 len=52 data=NCRYPT_SCHANNEL_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00010002 name=Functions type=7 len=1828 data=TLS_AES_256_GCM_SHA384\\u0000TLS_AES_128_GCM_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA256\\u0000TLS_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_NULL_SHA256\\u0000TLS_RSA_WITH_NULL_SHA\\u0000TLS_PSK_WITH_AES_256_GCM_SHA384\\u0000TLS_PSK_WITH_AES_128_GCM_SHA256\\u0000TLS_PSK_WITH_AES_256_CBC_SHA384\\u0000TLS_PSK_WITH_AES_128_CBC_SHA256\\u0000TLS_PSK_WITH_NULL_SHA384\\u0000TLS_PSK_WITH_NULL_SHA256\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_AES_128_GCM_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_AES_128_GCM_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_AES_128_GCM_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_AES_256_GCM_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_AES_256_GCM_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_AES_256_GCM_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_CHACHA20_POLY1305_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_CHACHA20_POLY1305_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_CHACHA20_POLY1305_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_DSS_EXPORT1024_WITH_DES_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_EXPORT1024_WITH_DES_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_EXPORT1024_WITH_DES_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_DSS_WITH_AES_128_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_128_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_128_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_DSS_WITH_AES_128_CBC_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_128_CBC_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_128_CBC_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_DSS_WITH_AES_256_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_256_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_256_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_DSS_WITH_AES_256_CBC_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_256_CBC_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_AES_256_CBC_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_DSS_WITH_DES_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_DES_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_DSS_WITH_DES_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_RSA_WITH_AES_128_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_128_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_128_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_RSA_WITH_AES_128_GCM_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_128_GCM_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_128_GCM_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_RSA_WITH_AES_256_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_256_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_256_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_DHE_RSA_WITH_AES_256_GCM_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_256_GCM_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_DHE_RSA_WITH_AES_256_GCM_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_PSK_WITH_AES_128_CBC_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_128_CBC_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_128_CBC_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_PSK_WITH_AES_128_GCM_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_128_GCM_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_128_GCM_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_PSK_WITH_AES_256_CBC_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_256_CBC_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_256_CBC_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_PSK_WITH_AES_256_GCM_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_256_GCM_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_AES_256_GCM_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_PSK_WITH_NULL_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_NULL_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_NULL_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_PSK_WITH_NULL_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_NULL_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_PSK_WITH_NULL_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_EXPORT1024_WITH_DES_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_EXPORT1024_WITH_DES_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_EXPORT1024_WITH_DES_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_EXPORT1024_WITH_RC4_56_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_EXPORT1024_WITH_RC4_56_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_EXPORT1024_WITH_RC4_56_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_EXPORT_WITH_RC4_40_MD5 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_EXPORT_WITH_RC4_40_MD5 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_EXPORT_WITH_RC4_40_MD5 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_3DES_EDE_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_3DES_EDE_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_3DES_EDE_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_AES_128_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_128_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_128_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_AES_128_CBC_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_128_CBC_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_128_CBC_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_AES_128_GCM_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_128_GCM_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_128_GCM_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_AES_256_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_256_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_256_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_AES_256_CBC_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_256_CBC_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_256_CBC_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_AES_256_GCM_SHA384 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_256_GCM_SHA384 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_AES_256_GCM_SHA384 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_DES_CBC_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_DES_CBC_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_DES_CBC_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_NULL_MD5 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_NULL_MD5 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_NULL_MD5 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_NULL_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_NULL_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_NULL_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_NULL_SHA256 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_NULL_SHA256 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_NULL_SHA256 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_RC4_128_MD5 subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_RC4_128_MD5 name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_RC4_128_MD5 name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010002/TLS_RSA_WITH_RC4_128_SHA subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_RC4_128_SHA name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010002/TLS_RSA_WITH_RC4_128_SHA name=Providers type=7 len=66 data=Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004 subkeys=10 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/Default/00010004 name=(empty) type=1 len=64 data=NCRYPT_KEY_PROTECTION_INTERFACE\\u0000",
    "registry-cfg-value Local/Default/00010004 name=Functions type=7 len=218 data=SID\\u0000SDDL\\u0000LOCAL\\u0000WEBCREDENTIALS\\u0000MSIDCRL\\u0000DRACERTIFICATE\\u0000CERTIFICATE\\u0000VAULTCREDENTIALS\\u0000KEYFILE\\u0000LOCKEDCREDENTIALS\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/CERTIFICATE subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/CERTIFICATE name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/CERTIFICATE name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/DRACERTIFICATE subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/DRACERTIFICATE name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/DRACERTIFICATE name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/KEYFILE subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/KEYFILE name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/KEYFILE name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/LOCAL subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/LOCAL name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/LOCAL name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/LOCKEDCREDENTIALS subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/LOCKEDCREDENTIALS name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/LOCKEDCREDENTIALS name=Providers type=7 len=80 data=Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/MSIDCRL subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/MSIDCRL name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/MSIDCRL name=Providers type=7 len=80 data=Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/SDDL subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/SDDL name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/SDDL name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/SID subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/SID name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/SID name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/VAULTCREDENTIALS subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/VAULTCREDENTIALS name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/VAULTCREDENTIALS name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/Default/00010004/WEBCREDENTIALS subkeys=0 values=2",
    "registry-cfg-value Local/Default/00010004/WEBCREDENTIALS name=Flags type=4 len=4 data=00000000",
    "registry-cfg-value Local/Default/00010004/WEBCREDENTIALS name=Providers type=7 len=70 data=Microsoft\\u0020Key\\u0020Protection\\u0020Provider\\u0000\\u0000",
    "registry-cfg-key Local/SSL subkeys=2 values=1 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/SSL name=Flags type=4 len=4 data=01000000",
    "registry-cfg-key Local/SSL/00010002 subkeys=0 values=3 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/SSL/00010002 name=(empty) type=1 len=52 data=NCRYPT_SCHANNEL_INTERFACE\\u0000",
    "registry-cfg-value Local/SSL/00010002 name=EccCurves type=7 len=60 data=curve25519\\u0000NistP256\\u0000NistP384\\u0000\\u0000",
    "registry-cfg-value Local/SSL/00010002 name=Functions type=7 len=1828 data=TLS_AES_256_GCM_SHA384\\u0000TLS_AES_128_GCM_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA256\\u0000TLS_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_NULL_SHA256\\u0000TLS_RSA_WITH_NULL_SHA\\u0000TLS_PSK_WITH_AES_256_GCM_SHA384\\u0000TLS_PSK_WITH_AES_128_GCM_SHA256\\u0000TLS_PSK_WITH_AES_256_CBC_SHA384\\u0000TLS_PSK_WITH_AES_128_CBC_SHA256\\u0000TLS_PSK_WITH_NULL_SHA384\\u0000TLS_PSK_WITH_NULL_SHA256\\u0000\\u0000",
    "registry-cfg-key Local/SSL/00010003 subkeys=0 values=2 sddl=O:SYG:SYD:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-cfg-value Local/SSL/00010003 name=(empty) type=1 len=72 data=NCRYPT_SCHANNEL_SIGNATURE_INTERFACE\\u0000",
    "registry-cfg-value Local/SSL/00010003 name=Functions type=7 len=300 data=RSAE-PSS/SHA256\\u0000RSAE-PSS/SHA384\\u0000RSAE-PSS/SHA512\\u0000RSA/SHA256\\u0000RSA/SHA384\\u0000RSA/SHA1\\u0000ECDSA/SHA256\\u0000ECDSA/SHA384\\u0000ECDSA/SHA1\\u0000DSA/SHA1\\u0000RSA/SHA512\\u0000ECDSA/SHA512\\u0000\\u0000",
    "registry-prov-key (root) subkeys=9 values=0 sddl=O:SYG:SYD:AI(A;CIID;KR;;;BU)(A;CIID;KA;;;BA)(A;CIID;KA;;;SY)(A;CIIOID;KA;;;CO)(A;CIID;KR;;;AC)(A;CIID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-key Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider subkeys=1 values=0 sddl=O:BAG:S-1-5-21-x-513D:AI(A;CIID;KR;;;BU)(A;CIID;KA;;;BA)(A;CIID;KA;;;SY)(A;CIIOID;KA;;;CO)(A;CIID;KR;;;AC)(A;CIID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-key Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider/UM name=Image type=1 len=28 data=azihsmksp.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 subkeys=0 values=2",
    "registry-prov-value Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Functions type=7 len=26 data=KEY_STORAGE\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Key\\u0020Protection\\u0020Provider subkeys=1 values=0 sddl=O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;KA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;CIIO;GA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;;KR;;;SY)(A;CIIO;GR;;;SY)(A;;KR;;;BA)(A;CIIO;GR;;;BA)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KR;;;AC)(A;CIIO;GR;;;AC)(A;;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;CIIO;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-key Microsoft\\u0020Key\\u0020Protection\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020Key\\u0020Protection\\u0020Provider/UM name=Image type=1 len=34 data=mskeyprotect.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 name=(empty) type=1 len=64 data=NCRYPT_KEY_PROTECTION_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 name=Flags type=4 len=4 data=00000100",
    "registry-prov-value Microsoft\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 name=Functions type=7 len=166 data=SID\\u0000SDDL\\u0000LOCAL\\u0000WEBCREDENTIALS\\u0000VAULTCREDENTIALS\\u0000DRACERTIFICATE\\u0000CERTIFICATE\\u0000KEYFILE\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider subkeys=1 values=1 sddl=O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;KA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;CIIO;GA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;;KR;;;SY)(A;CIIO;GR;;;SY)(A;;KR;;;BA)(A;CIIO;GR;;;BA)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KR;;;AC)(A;CIIO;GR;;;AC)(A;;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;CIIO;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-value Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider name=Aliases type=7 len=120 data=Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider/UM name=Image type=1 len=22 data=ngcksp.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=(empty) type=1 len=56 data=CRYPT_KEY_STORAGE_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Flags type=4 len=4 data=00000000",
    "registry-prov-value Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Functions type=7 len=26 data=KEY_STORAGE\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider subkeys=2 values=0 sddl=O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;KA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;CIIO;GA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;;KR;;;SY)(A;CIIO;GR;;;SY)(A;;KR;;;BA)(A;CIIO;GR;;;BA)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KR;;;AC)(A;CIIO;GR;;;AC)(A;;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;CIIO;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-key Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/Properties subkeys=0 values=1",
    "registry-prov-value Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/Properties name=UXImage type=1 len=22 data=credui.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/UM name=Image type=1 len=22 data=PCPKsp.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/UM/00010001 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/UM/00010001 name=(empty) type=1 len=56 data=CRYPT_KEY_STORAGE_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/UM/00010001 name=Flags type=4 len=4 data=00000000",
    "registry-prov-value Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/UM/00010001 name=Functions type=7 len=26 data=KEY_STORAGE\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider subkeys=2 values=0 sddl=O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;KA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;CIIO;GA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;;KR;;;SY)(A;CIIO;GR;;;SY)(A;;KR;;;BA)(A;CIIO;GR;;;BA)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KR;;;AC)(A;CIIO;GR;;;AC)(A;;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;CIIO;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM subkeys=8 values=1",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM name=Image type=1 len=16 data=cng.sys\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000001 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000001 name=(empty) type=1 len=46 data=CRYPT_CIPHER_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000001 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000001 name=Functions type=7 len=124 data=AES\\u00003DES\\u00003DES_112\\u0000XTS-AES\\u0000DESX\\u0000DES\\u0000RC2\\u0000RC4\\u0000CHACHA20_POLY1305\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000002 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000002 name=(empty) type=1 len=42 data=CRYPT_HASH_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000002 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000002 name=Functions type=7 len=276 data=SHA256\\u0000SHA384\\u0000SHA512\\u0000SHA1\\u0000MD5\\u0000MD4\\u0000MD2\\u0000AES-GMAC\\u0000AES-CMAC\\u0000SHA3-256\\u0000SHA3-384\\u0000SHA3-512\\u0000CSHAKE128\\u0000CSHAKE256\\u0000KMAC128\\u0000KMAC256\\u0000SHAKE128\\u0000SHAKE256\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000003 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000003 name=(empty) type=1 len=76 data=CRYPT_ASYMMETRIC_ENCRYPTION_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000003 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000003 name=Functions type=7 len=10 data=RSA\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000004 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000004 name=(empty) type=1 len=66 data=CRYPT_SECRET_AGREEMENT_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000004 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000004 name=Functions type=7 len=78 data=DH\\u0000ECDH_P256\\u0000ECDH_P384\\u0000ECDH_P521\\u0000ECDH\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000005 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000005 name=(empty) type=1 len=52 data=CRYPT_SIGNATURE_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000005 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000005 name=Functions type=7 len=146 data=RSA_SIGN\\u0000ECDSA_P256\\u0000ECDSA_P384\\u0000ECDSA_P521\\u0000ECDSA\\u0000ML-DSA\\u0000Composite-ML-DSA\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000006 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000006 name=(empty) type=1 len=40 data=CRYPT_RNG_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000006 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000006 name=Functions type=7 len=58 data=RNG\\u0000FIPS186DSARNG\\u0000DUALECRNG\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000007 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000007 name=(empty) type=1 len=62 data=CRYPT_KEY_DERIVATION_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000007 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000007 name=Functions type=7 len=160 data=SP800_108_CTR_HMAC\\u0000SP800_56A_CONCAT\\u0000PBKDF2\\u0000CAPI_KDF\\u0000TLS1_1_KDF\\u0000TLS1_2_KDF\\u0000HKDF\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/KM/00000008 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000008 name=(empty) type=1 len=68 data=CRYPT_KEY_ENCAPSULATION_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000008 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/KM/00000008 name=Functions type=7 len=50 data=ML-KEM\\u0000Composite-ML-KEM\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM subkeys=8 values=1",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM name=Image type=1 len=42 data=bcryptprimitives.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000001 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000001 name=(empty) type=1 len=46 data=CRYPT_CIPHER_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000001 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000001 name=Functions type=7 len=124 data=AES\\u00003DES\\u00003DES_112\\u0000XTS-AES\\u0000DESX\\u0000DES\\u0000RC2\\u0000RC4\\u0000CHACHA20_POLY1305\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000002 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000002 name=(empty) type=1 len=42 data=CRYPT_HASH_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000002 name=Functions type=7 len=276 data=SHA256\\u0000SHA384\\u0000SHA512\\u0000SHA1\\u0000MD5\\u0000MD4\\u0000MD2\\u0000AES-GMAC\\u0000AES-CMAC\\u0000SHA3-256\\u0000SHA3-384\\u0000SHA3-512\\u0000CSHAKE128\\u0000CSHAKE256\\u0000KMAC128\\u0000KMAC256\\u0000SHAKE128\\u0000SHAKE256\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000003 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000003 name=(empty) type=1 len=76 data=CRYPT_ASYMMETRIC_ENCRYPTION_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000003 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000003 name=Functions type=7 len=10 data=RSA\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000004 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000004 name=(empty) type=1 len=66 data=CRYPT_SECRET_AGREEMENT_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000004 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000004 name=Functions type=7 len=78 data=DH\\u0000ECDH_P256\\u0000ECDH_P384\\u0000ECDH_P521\\u0000ECDH\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000005 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000005 name=(empty) type=1 len=52 data=CRYPT_SIGNATURE_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000005 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000005 name=Functions type=7 len=154 data=RSA_SIGN\\u0000ECDSA_P256\\u0000ECDSA_P384\\u0000ECDSA_P521\\u0000ECDSA\\u0000DSA\\u0000ML-DSA\\u0000Composite-ML-DSA\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000006 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000006 name=(empty) type=1 len=40 data=CRYPT_RNG_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000006 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000006 name=Functions type=7 len=58 data=RNG\\u0000FIPS186DSARNG\\u0000DUALECRNG\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000007 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000007 name=(empty) type=1 len=62 data=CRYPT_KEY_DERIVATION_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000007 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000007 name=Functions type=7 len=160 data=SP800_108_CTR_HMAC\\u0000SP800_56A_CONCAT\\u0000PBKDF2\\u0000CAPI_KDF\\u0000TLS1_1_KDF\\u0000TLS1_2_KDF\\u0000HKDF\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Primitive\\u0020Provider/UM/00000008 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000008 name=(empty) type=1 len=68 data=CRYPT_KEY_ENCAPSULATION_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000008 name=Flags type=4 len=4 data=01000000",
    "registry-prov-value Microsoft\\u0020Primitive\\u0020Provider/UM/00000008 name=Functions type=7 len=50 data=ML-KEM\\u0000Composite-ML-KEM\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider subkeys=1 values=1 sddl=O:SYG:SYD:AI(A;CIID;KR;;;BU)(A;CIID;KA;;;BA)(A;CIID;KA;;;SY)(A;CIIOID;KA;;;CO)(A;CIID;KR;;;AC)(A;CIID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-value Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider name=Aliases type=7 len=170 data=Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider\\u0000Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider/UM name=Image type=1 len=20 data=scksp.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=(empty) type=1 len=56 data=CRYPT_KEY_STORAGE_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Flags type=4 len=4 data=00000000",
    "registry-prov-value Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Functions type=7 len=26 data=KEY_STORAGE\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider subkeys=2 values=1 sddl=O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;KA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;CIIO;GA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;;KR;;;SY)(A;CIIO;GR;;;SY)(A;;KR;;;BA)(A;CIIO;GR;;;BA)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KR;;;AC)(A;CIIO;GR;;;AC)(A;;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;CIIO;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-value Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider name=Aliases type=7 len=982 data=Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0\\u0000Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0\\u0000Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider\\u0000Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider\\u0000Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider\\u0000Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider\\u0000Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider\\u0000Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider\\u0000Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider\\u0000Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/Properties subkeys=0 values=2",
    "registry-prov-value Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/Properties name=BioProtectionBioImage type=2 len=66 data=%SystemRoot%\\u005cSystem32\\u005cwinbio.dll\\u0000",
    "registry-prov-value Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/Properties name=UXImage type=1 len=22 data=credui.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/UM name=Image type=1 len=30 data=ncryptprov.dll\\u0000",
    "registry-prov-key Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=(empty) type=1 len=56 data=CRYPT_KEY_STORAGE_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Flags type=4 len=4 data=00000100",
    "registry-prov-value Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/UM/00010001 name=Functions type=7 len=26 data=KEY_STORAGE\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider subkeys=2 values=0 sddl=O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;KA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;CIIO;GA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;;KR;;;SY)(A;CIIO;GR;;;SY)(A;;KR;;;BA)(A;CIIO;GR;;;BA)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KR;;;AC)(A;CIIO;GR;;;AC)(A;;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;CIIO;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-key Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/KM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/KM name=Image type=1 len=16 data=cng.sys\\u0000",
    "registry-prov-key Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/KM/00010002 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/KM/00010002 name=(empty) type=1 len=52 data=NCRYPT_SCHANNEL_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/KM/00010002 name=Flags type=4 len=4 data=00000000",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/KM/00010002 name=Functions type=7 len=3102 data=TLS_AES_256_GCM_SHA384\\u0000TLS_AES_128_GCM_SHA256\\u0000TLS_CHACHA20_POLY1305_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_DHE_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_DHE_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_DHE_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_DHE_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA256\\u0000TLS_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_3DES_EDE_CBC_SHA\\u0000TLS_DHE_DSS_WITH_AES_256_CBC_SHA256\\u0000TLS_DHE_DSS_WITH_AES_128_CBC_SHA256\\u0000TLS_DHE_DSS_WITH_AES_256_CBC_SHA\\u0000TLS_DHE_DSS_WITH_AES_128_CBC_SHA\\u0000TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA\\u0000TLS_RSA_WITH_RC4_128_SHA\\u0000TLS_RSA_WITH_RC4_128_MD5\\u0000TLS_RSA_WITH_DES_CBC_SHA\\u0000TLS_DHE_DSS_WITH_DES_CBC_SHA\\u0000TLS_DHE_DSS_EXPORT1024_WITH_DES_CBC_SHA\\u0000TLS_RSA_WITH_NULL_SHA256\\u0000TLS_RSA_WITH_NULL_SHA\\u0000TLS_RSA_WITH_NULL_MD5\\u0000TLS_RSA_EXPORT1024_WITH_RC4_56_SHA\\u0000TLS_RSA_EXPORT_WITH_RC4_40_MD5\\u0000TLS_RSA_EXPORT1024_WITH_DES_CBC_SHA\\u0000TLS_PSK_WITH_AES_256_GCM_SHA384\\u0000TLS_PSK_WITH_AES_128_GCM_SHA256\\u0000TLS_PSK_WITH_AES_256_CBC_SHA384\\u0000TLS_PSK_WITH_AES_128_CBC_SHA256\\u0000TLS_PSK_WITH_NULL_SHA384\\u0000TLS_PSK_WITH_NULL_SHA256\\u0000\\u0000",
    "registry-prov-key Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/UM name=Image type=1 len=30 data=ncryptsslp.dll\\u0000",
    "registry-prov-key Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/UM/00010002 subkeys=0 values=3",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/UM/00010002 name=(empty) type=1 len=52 data=NCRYPT_SCHANNEL_INTERFACE\\u0000",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/UM/00010002 name=Flags type=4 len=4 data=00000000",
    "registry-prov-value Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider/UM/00010002 name=Functions type=7 len=3102 data=TLS_AES_256_GCM_SHA384\\u0000TLS_AES_128_GCM_SHA256\\u0000TLS_CHACHA20_POLY1305_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_DHE_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_DHE_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_DHE_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_DHE_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_AES_256_GCM_SHA384\\u0000TLS_RSA_WITH_AES_128_GCM_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA256\\u0000TLS_RSA_WITH_AES_128_CBC_SHA256\\u0000TLS_RSA_WITH_AES_256_CBC_SHA\\u0000TLS_RSA_WITH_AES_128_CBC_SHA\\u0000TLS_RSA_WITH_3DES_EDE_CBC_SHA\\u0000TLS_DHE_DSS_WITH_AES_256_CBC_SHA256\\u0000TLS_DHE_DSS_WITH_AES_128_CBC_SHA256\\u0000TLS_DHE_DSS_WITH_AES_256_CBC_SHA\\u0000TLS_DHE_DSS_WITH_AES_128_CBC_SHA\\u0000TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA\\u0000TLS_RSA_WITH_RC4_128_SHA\\u0000TLS_RSA_WITH_RC4_128_MD5\\u0000TLS_RSA_WITH_DES_CBC_SHA\\u0000TLS_DHE_DSS_WITH_DES_CBC_SHA\\u0000TLS_DHE_DSS_EXPORT1024_WITH_DES_CBC_SHA\\u0000TLS_RSA_WITH_NULL_SHA256\\u0000TLS_RSA_WITH_NULL_SHA\\u0000TLS_RSA_WITH_NULL_MD5\\u0000TLS_RSA_EXPORT1024_WITH_RC4_56_SHA\\u0000TLS_RSA_EXPORT_WITH_RC4_40_MD5\\u0000TLS_RSA_EXPORT1024_WITH_DES_CBC_SHA\\u0000TLS_PSK_WITH_AES_256_GCM_SHA384\\u0000TLS_PSK_WITH_AES_128_GCM_SHA256\\u0000TLS_PSK_WITH_AES_256_CBC_SHA384\\u0000TLS_PSK_WITH_AES_128_CBC_SHA256\\u0000TLS_PSK_WITH_NULL_SHA384\\u0000TLS_PSK_WITH_NULL_SHA256\\u0000\\u0000",
    "registry-prov-key Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider subkeys=1 values=1 sddl=O:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464G:S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464D:PAI(A;;KA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;CIIO;GA;;;S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464)(A;;KR;;;SY)(A;CIIO;GR;;;SY)(A;;KR;;;BA)(A;CIIO;GR;;;BA)(A;;KR;;;BU)(A;CIIO;GR;;;BU)(A;;KR;;;AC)(A;CIIO;GR;;;AC)(A;;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;CIIO;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-prov-value Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider name=SessionLockProtectorProxy type=1 len=26 data=feclient.dll\\u0000",
    "registry-prov-key Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider/UM subkeys=1 values=1",
    "registry-prov-value Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider/UM name=Image type=1 len=34 data=mskeyprotcli.dll\\u0000",
    "registry-prov-key Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 subkeys=0 values=3",
    "registry-prov-value Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 name=(empty) type=1 len=64 data=NCRYPT_KEY_PROTECTION_INTERFACE\\u0000",
    "registry-prov-value Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 name=Flags type=4 len=4 data=00000100",
    "registry-prov-value Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider/UM/00010004 name=Functions type=7 len=54 data=MSIDCRL\\u0000LOCKEDCREDENTIALS\\u0000\\u0000",
    "registry-policy-key (root) subkeys=1 values=0 sddl=O:BAG:SYD:AI(A;ID;KR;;;AU)(A;OICIIOID;GR;;;AU)(A;ID;KA;;;SY)(A;OICIIOID;GA;;;SY)(A;ID;KA;;;BA)(A;OICIIOID;GA;;;BA)(A;ID;KR;;;AC)(A;OICIIOID;GR;;;AC)(A;ID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;OICIIOID;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-policy-key SSL subkeys=1 values=0 sddl=O:BAG:SYD:AI(A;ID;KR;;;AU)(A;OICIIOID;GR;;;AU)(A;ID;KA;;;SY)(A;OICIIOID;GA;;;SY)(A;ID;KA;;;BA)(A;OICIIOID;GA;;;BA)(A;ID;KR;;;AC)(A;OICIIOID;GR;;;AC)(A;ID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;OICIIOID;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-policy-key SSL/00010002 subkeys=0 values=2 sddl=O:BAG:SYD:AI(A;ID;KR;;;AU)(A;OICIIOID;GR;;;AU)(A;ID;KA;;;SY)(A;OICIIOID;GA;;;SY)(A;ID;KA;;;BA)(A;OICIIOID;GA;;;BA)(A;ID;KR;;;AC)(A;OICIIOID;GR;;;AC)(A;ID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)(A;OICIIOID;GR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-policy-value SSL/00010002 name=Functions type=1 len=716 data=TLS_AES_256_GCM_SHA384,TLS_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256,TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256\\u0000",
    "registry-policy-value SSL/00010002 name=EccCurves type=7 len=38 data=NistP384\\u0000NistP256\\u0000\\u0000",
    "registry-digest cfg=0xc57b49282b70619 prov=0xfe0ea5b91d7cb20c",
    "registry-write open-set-value=0",
    "begin-enum ",
    "enum-contexts-size st=0x0 cb=56",
    "enum-contexts-alloc st=0x0 cb=56 ptr=set heap=384 words=0200000002000100.@16.@32.@48.4400650066006100.75006c0074000000.530053004c000000",
    "enum-contexts-list count=2 array=@16 names=@32:Default,@48:SSL",
    "enum-contexts-own st=0x0 cb=56 ptr=same before=0 wrote=56 past=0 same-layout=yes",
    "enum-contexts-short st=0xc0000023 cb=56 ptr=same before=0 wrote=8 past=0",
    "enum-contexts-large st=0x0 cb=56 before=0 wrote=56 past=0",
    "enum-contexts-pcb-null st=0xc000000d ptr=null",
    "enum-contexts-alloc-garbage-cb st=0x0 cb=56 ptr=set",
    "enum-contexts-table 0x0=0xc000000d 0x2=0x0:1:Default 0x3=0xc000000d 0x4=0xc000000d 0x80000001=0xc000000d 0xffffffff=0xc000000d",
    "enum-ctx-Default cfg=0x0:0x0:0x10004",
    "enum-ctx-Default-0x1 functions=0x0:9:AES,3DES,3DES_112,XTS-AES,DESX,DES,RC2,RC4,CHACHA20_POLY1305",
    "enum-fn-Default-0x1-AES cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-3DES cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-3DES_112 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-XTS-AES cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-DESX cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-DES cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-RC2 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-RC4 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x1-CHACHA20_POLY1305 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x2 functions=0x0:18:SHA256,SHA384,SHA512,SHA3-256,SHA3-384,SHA3-512,CSHAKE128,CSHAKE256,KMAC128,KMAC256,SHAKE128,SHAKE256,SHA1,MD5,MD4,MD2,AES-GMAC,AES-CMAC",
    "enum-fn-Default-0x2-SHA256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHA384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHA512 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHA3-256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHA3-384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHA3-512 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-CSHAKE128 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-CSHAKE256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-KMAC128 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-KMAC256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHAKE128 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHAKE256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-SHA1 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-MD5 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-MD4 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-MD2 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-AES-GMAC cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x2-AES-CMAC cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x3 functions=0x0:1:RSA",
    "enum-fn-Default-0x3-RSA cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x4 functions=0x0:5:DH,ECDH_P256,ECDH_P384,ECDH_P521,ECDH",
    "enum-fn-Default-0x4-DH cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x4-ECDH_P256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x4-ECDH_P384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x4-ECDH_P521 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x4-ECDH cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x5 functions=0x0:8:RSA_SIGN,ECDSA_P256,ECDSA_P384,ECDSA_P521,ECDSA,DSA,ML-DSA,Composite-ML-DSA",
    "enum-fn-Default-0x5-RSA_SIGN cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x5-ECDSA_P256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x5-ECDSA_P384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x5-ECDSA_P521 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x5-ECDSA cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x5-DSA cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x5-ML-DSA cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x5-Composite-ML-DSA cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x6 functions=0x0:3:RNG,FIPS186DSARNG,DUALECRNG",
    "enum-fn-Default-0x6-RNG cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x6-FIPS186DSARNG cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x6-DUALECRNG cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x7 functions=0x0:7:SP800_108_CTR_HMAC,SP800_56A_CONCAT,PBKDF2,CAPI_KDF,TLS1_1_KDF,TLS1_2_KDF,HKDF",
    "enum-fn-Default-0x7-SP800_108_CTR_HMAC cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x7-SP800_56A_CONCAT cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x7-PBKDF2 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x7-CAPI_KDF cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x7-TLS1_1_KDF cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x7-TLS1_2_KDF cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x7-HKDF cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x8 functions=0x0:2:ML-KEM,Composite-ML-KEM",
    "enum-fn-Default-0x8-ML-KEM cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fn-Default-0x8-Composite-ML-KEM cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-ctx-Default-0x10001 functions=0x0:1:KEY_STORAGE",
    "enum-fn-Default-0x10001-KEY_STORAGE cfg=0x0:0x0:0x10204 providers=0x0:2:Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider",
    "enum-ctx-Default-0x10002 functions=0x0:10:TLS_AES_256_GCM_SHA384,TLS_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256,TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256",
    "enum-fn-Default-0x10002-TLS_AES_256_GCM_SHA384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_AES_128_GCM_SHA256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-fn-Default-0x10002-TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256 cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider",
    "enum-ctx-Default-0x10003 functions=0xc0000225",
    "enum-ctx-Default-0x10004 functions=0x0:10:SID,SDDL,LOCAL,WEBCREDENTIALS,MSIDCRL,DRACERTIFICATE,CERTIFICATE,VAULTCREDENTIALS,KEYFILE,LOCKEDCREDENTIALS",
    "enum-fn-Default-0x10004-SID cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-SDDL cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-LOCAL cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-WEBCREDENTIALS cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-MSIDCRL cfg=0x0:0x0:0x10204 providers=0x0:1:Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-DRACERTIFICATE cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-CERTIFICATE cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-VAULTCREDENTIALS cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-KEYFILE cfg=0x0:0x0:0x10204 providers=0x0:1:Microsoft\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-fn-Default-0x10004-LOCKEDCREDENTIALS cfg=0x0:0x0:0x10204 providers=0x0:1:Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider",
    "enum-ctx-SSL cfg=0x0:0x1:0x10004",
    "enum-ctx-SSL-0x1 functions=0xc0000225",
    "enum-ctx-SSL-0x2 functions=0xc0000225",
    "enum-ctx-SSL-0x3 functions=0xc0000225",
    "enum-ctx-SSL-0x4 functions=0xc0000225",
    "enum-ctx-SSL-0x5 functions=0xc0000225",
    "enum-ctx-SSL-0x6 functions=0xc0000225",
    "enum-ctx-SSL-0x7 functions=0xc0000225",
    "enum-ctx-SSL-0x8 functions=0xc0000225",
    "enum-ctx-SSL-0x10001 functions=0xc0000225",
    "enum-ctx-SSL-0x10002 functions=0x0:10:TLS_AES_256_GCM_SHA384,TLS_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256,TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256",
    "enum-fn-SSL-0x10002-TLS_AES_256_GCM_SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_AES_128_GCM_SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10002-TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-ctx-SSL-0x10003 functions=0x0:12:RSAE-PSS/SHA256,RSAE-PSS/SHA384,RSAE-PSS/SHA512,RSA/SHA256,RSA/SHA384,RSA/SHA1,ECDSA/SHA256,ECDSA/SHA384,ECDSA/SHA1,DSA/SHA1,RSA/SHA512,ECDSA/SHA512",
    "enum-fn-SSL-0x10003-RSAE-PSS/SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-RSAE-PSS/SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-RSAE-PSS/SHA512 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-RSA/SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-RSA/SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-RSA/SHA1 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-ECDSA/SHA256 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-ECDSA/SHA384 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-ECDSA/SHA1 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-DSA/SHA1 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-RSA/SHA512 cfg=0xc0000225 providers=0xc0000225",
    "enum-fn-SSL-0x10003-ECDSA/SHA512 cfg=0xc0000225 providers=0xc0000225",
    "enum-ctx-SSL-0x10004 functions=0xc0000225",
    "enum-ctxcfg-size st=0x0 cb=8",
    "enum-ctxcfg-alloc st=0x0 cb=8 ptr=set heap=384 words=0000000004000100",
    "enum-ctxcfg-cfg flags=0x0 reserved=0x10004",
    "enum-ctxcfg-own st=0x0 cb=8 ptr=same before=0 wrote=8 past=0 same-layout=yes",
    "enum-ctxcfg-short st=0xc0000023 cb=8 ptr=same before=0 wrote=0 past=0",
    "enum-ctxcfg-large st=0x0 cb=8 before=0 wrote=8 past=0",
    "enum-ctxcfg-pcb-null st=0xc000000d ptr=null",
    "enum-ctxcfg-alloc-garbage-cb st=0x0 cb=8 ptr=set",
    "enum-functions-size st=0x0 cb=434",
    "enum-functions-alloc st=0x0 cb=434 ptr=set heap=434 words=1200000002020100.@16.@160.@174.@188.@202.@220.@238.@256.@276.@296.@312.@328.@346.@364.@374.@382.@390.@398.@416.5300480041003200.3500360000005300.4800410033003800.3400000053004800.4100350031003200.0000530048004100.33002d0032003500.3600000053004800.410033002d003300.3800340000005300.4800410033002d00.3500310032000000.4300530048004100.4b00450031003200.3800000043005300.480041004b004500.3200350036000000.4b004d0041004300.3100320038000000.4b004d0041004300.3200350036000000.5300480041004b00.4500310032003800.0000530048004100.4b00450032003500.3600000053004800.4100310000004d00.4400350000004d00.4400340000004d00.4400320000004100.450053002d004700.4d00410043000000.4100450053002d00.43004d0041004300.0000",
    "enum-functions-list count=18 array=@16 names=@160:SHA256,@174:SHA384,@188:SHA512,@202:SHA3-256,@220:SHA3-384,@238:SHA3-512,@256:CSHAKE128,@276:CSHAKE256,@296:KMAC128,@312:KMAC256,@328:SHAKE128,@346:SHAKE256,@364:SHA1,@374:MD5,@382:MD4,@390:MD2,@398:AES-GMAC,@416:AES-CMAC",
    "enum-functions-own st=0x0 cb=434 ptr=same before=0 wrote=434 past=0 same-layout=yes",
    "enum-functions-short st=0xc0000023 cb=434 ptr=same before=0 wrote=8 past=0",
    "enum-functions-large st=0x0 cb=434 before=0 wrote=434 past=0",
    "enum-functions-pcb-null st=0xc000000d ptr=null",
    "enum-functions-alloc-garbage-cb st=0x0 cb=434 ptr=set",
    "enum-fncfg-size st=0x0 cb=8",
    "enum-fncfg-alloc st=0x0 cb=8 ptr=set heap=384 words=0000000004020100",
    "enum-fncfg-cfg flags=0x0 reserved=0x10204",
    "enum-fncfg-own st=0x0 cb=8 ptr=same before=0 wrote=8 past=0 same-layout=yes",
    "enum-fncfg-short st=0xc0000023 cb=8 ptr=same before=0 wrote=0 past=0",
    "enum-fncfg-large st=0x0 cb=8 before=0 wrote=8 past=0",
    "enum-fncfg-pcb-null st=0xc000000d ptr=null",
    "enum-fncfg-alloc-garbage-cb st=0x0 cb=8 ptr=set",
    "enum-fnprov-size st=0x0 cb=82",
    "enum-fnprov-alloc st=0x0 cb=82 ptr=set heap=384 words=0100000002030100.@16.@24.4d00690063007200.6f0073006f006600.7400200050007200.69006d0069007400.6900760065002000.500072006f007600.6900640065007200.0000",
    "enum-fnprov-list count=1 array=@16 names=@24:Microsoft\\u0020Primitive\\u0020Provider",
    "enum-fnprov-own st=0x0 cb=82 ptr=same before=0 wrote=82 past=0 same-layout=yes",
    "enum-fnprov-short st=0xc0000023 cb=82 ptr=same before=0 wrote=8 past=0",
    "enum-fnprov-large st=0x0 cb=82 before=0 wrote=82 past=0",
    "enum-fnprov-pcb-null st=0xc000000d ptr=null",
    "enum-fnprov-alloc-garbage-cb st=0x0 cb=82 ptr=set",
    "enum-errors cfg-unknown=0xc0000225 cfg-null=0x0:0x0:0x10004 cfg-empty=0x0:0x0:0x10004 cfg-lowercase=0x0:0x0:0x10004 cfg-domain=0x0:0x0:0x10004 functions-unknown-ctx=0xc0000225 functions-if-0x0=0xc000000d functions-if-0x9=0xc000000d functions-if-0x10000=0xc000000d functions-if-0x10005=0xc000000d functions-if-0xffffffff=0xc000000d fncfg-unknown-fn=0xc0000225 fnprov-unknown-fn=0xc0000225 fncfg-lowercase=0x0:0x0:0x10204 fnprov-lowercase=0x0:1:Microsoft\\u0020Primitive\\u0020Provider fncfg-null-fn=0xc000000d fnprov-null-fn=0xc000000d fnprov-wrong-if=0xc0000225 prop-unknown=0xc0000225 prop-null=0xc000000d",
    "begin-resolve ",
    "resolve-all-um st=0xc000000d cb=384 ptr=null",
    "resolve-sha256-size st=0x0 cb=224",
    "resolve-sha256-alloc st=0x0 cb=224 ptr=set heap=384 words=0100000000000200.@16.@24.0200000000000000.@80.@96.0000000041003200.0000000000000000.@160.0000000000000000.5300480041003200.3500360000000000.4d00690063007200.6f0073006f006600.7400200050007200.69006d0069007400.6900760065002000.500072006f007600.6900640065007200.0000000000000000.@176.0100000000000000.6200630072007900.7000740070007200.69006d0069007400.6900760065007300.2e0064006c006c00.0000000000000000",
    "resolve-sha256-refs count=1 array=@16",
    "resolve-sha256-ref0 at=@24 if=0x2 fn=@80:SHA256 prov=@96:Microsoft\\u0020Primitive\\u0020Provider props=0 props-array=null um=@160:@176:bcryptprimitives.dll:0x1 km=null",
    "resolve-sha256-own st=0x0 cb=224 ptr=same before=0 wrote=224 past=0 same-layout=yes",
    "resolve-sha256-short st=0xc0000023 cb=224 ptr=same before=0 wrote=8 past=0",
    "resolve-sha256-large st=0x0 cb=224 before=0 wrote=224 past=0",
    "resolve-sha256-pcb-null st=0xc000000d ptr=null",
    "resolve-sha256-alloc-garbage-cb st=0x0 cb=224 ptr=set",
    "resolve-sha256-km st=0x0 cb=192 ptr=set heap=384 words=0100000000000200.@16.@24.0200000000000000.@80.@96.0000000041003200.0000000000000000.0000000000000000.@160.5300480041003200.3500360000000000.4d00690063007200.6f0073006f006600.7400200050007200.69006d0069007400.6900760065002000.500072006f007600.6900640065007200.0000000000000000.@176.0100000000000000.63006e0067002e00.7300790073000000",
    "resolve-sha256-km-refs count=1 array=@16",
    "resolve-sha256-km-ref0 at=@24 if=0x2 fn=@80:SHA256 prov=@96:Microsoft\\u0020Primitive\\u0020Provider props=0 props-array=null um=null km=@160:@176:cng.sys:0x1",
    "resolve-sha256-mm st=0x0 cb=256 ptr=set heap=384 words=0100000000000200.@16.@24.0200000000000000.@80.@96.0000000041003200.0000000000000000.@160.@224.5300480041003200.3500360000000000.4d00690063007200.6f0073006f006600.7400200050007200.69006d0069007400.6900760065002000.500072006f007600.6900640065007200.0000000000000000.@176.0100000000000000.6200630072007900.7000740070007200.69006d0069007400.6900760065007300.2e0064006c006c00.0000000000000000.@240.0100000000000000.63006e0067002e00.7300790073000000",
    "resolve-sha256-mm-refs count=1 array=@16",
    "resolve-sha256-mm-ref0 at=@24 if=0x2 fn=@80:SHA256 prov=@96:Microsoft\\u0020Primitive\\u0020Provider props=0 props-array=null um=@160:@176:bcryptprimitives.dll:0x1 km=@224:@240:cng.sys:0x1",
    "resolve-mode-0 r=0xc000000d",
    "resolve-mode-any r=0xc000000d",
    "resolve-mode-5 r=0xc000000d",
    "resolve-flags-all-fn r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-flags-all-prov r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-flags-4 r=0xc000000d",
    "resolve-flags-ffff r=0xc000000d",
    "resolve-ctx-empty r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-ctx-default r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-ctx-lowercase r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-ctx-unknown r=0xc0000225",
    "resolve-if0-aes r=0x0:1:AES/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if0-sha256 r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if0-rsa r=0x0:1:RSA/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if0-ecdh-p256 r=0x0:1:ECDH_P256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if0-rng r=0x0:1:RNG/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if0-pbkdf2 r=0x0:1:PBKDF2/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if0-mlkem r=0x0:1:ML-KEM/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if0-null r=0xc000000d",
    "resolve-if-kdf-all r=0x0:7:SP800_108_CTR_HMAC/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SP800_56A_CONCAT/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:PBKDF2/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:CAPI_KDF/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:TLS1_1_KDF/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:TLS1_2_KDF/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:HKDF/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if-kem-all r=0x0:2:ML-KEM/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:Composite-ML-KEM/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-if-ksp-all r=0x0:5:KEY_STORAGE/Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider/ncryptprov.dll:KEY_STORAGE/Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider/azihsmksp.dll:KEY_STORAGE/Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider/ngcksp.dll:KEY_STORAGE/Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider/PCPKsp.dll:KEY_STORAGE/Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider/scksp.dll",
    "resolve-if9 r=0xc000000d",
    "resolve-wrong-if r=0xc0000225",
    "resolve-fn-lowercase r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-fn-unknown r=0xc0000225",
    "resolve-fn-empty r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-prov-ms r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-prov-ms-lowercase r=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-prov-unknown r=0xc0000225",
    "resolve-prov-ksp r=0xc0000225",
    "resolve-all-hash r=0x0:18:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA384/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA512/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA3-256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA3-384/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA3-512/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:CSHAKE128/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:CSHAKE256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:KMAC128/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:KMAC256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHAKE128/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHAKE256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA1/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:MD5/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:MD4/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:MD2/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "resolve-size-not-found st=0xc0000225 cb=untouched",
    "begin-registered ",
    "registered-list-size st=0x0 cb=774",
    "registered-list-alloc st=0x0 cb=774 ptr=set heap=774 words=0900000003000000.@16.@88.@192.@260.@340.@410.@468.@552.@632.@696.4d00690063007200.6f0073006f006600.7400200041007a00.7500720065002000.49006e0074006500.6700720061007400.6500640020004800.53004d0020004b00.6500790020005300.74006f0072006100.6700650020005000.72006f0076006900.6400650072000000.4d00690063007200.6f0073006f006600.740020004b006500.7900200050007200.6f00740065006300.740069006f006e00.2000500072006f00.7600690064006500.720000004d006900.630072006f007300.6f00660074002000.5000610073007300.70006f0072007400.20004b0065007900.2000530074006f00.7200610067006500.2000500072006f00.7600690064006500.720000004d006900.630072006f007300.6f00660074002000.50006c0061007400.66006f0072006d00.2000430072007900.700074006f002000.500072006f007600.6900640065007200.00004d0069006300.72006f0073006f00.6600740020005000.720069006d006900.7400690076006500.2000500072006f00.7600690064006500.720000004d006900.630072006f007300.6f00660074002000.53006d0061007200.7400200043006100.7200640020004b00.6500790020005300.74006f0072006100.6700650020005000.72006f0076006900.6400650072000000.4d00690063007200.6f0073006f006600.7400200053006f00.6600740077006100.7200650020004b00.6500790020005300.74006f0072006100.6700650020005000.72006f0076006900.6400650072000000.4d00690063007200.6f0073006f006600.7400200053005300.4c00200050007200.6f0074006f006300.6f006c0020005000.72006f0076006900.6400650072000000.570069006e006400.6f00770073002000.43006c0069006500.6e00740020004b00.6500790020005000.72006f0074006500.6300740069006f00.6e00200050007200.6f00760069006400.650072000000",
    "registered-list-list count=9 array=@16 names=@88:Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider,@192:Microsoft\\u0020Key\\u0020Protection\\u0020Provider,@260:Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider,@340:Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider,@410:Microsoft\\u0020Primitive\\u0020Provider,@468:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider,@552:Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider,@632:Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider,@696:Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider",
    "registered-list-own st=0x0 cb=774 ptr=same before=0 wrote=774 past=0 same-layout=yes",
    "registered-list-short st=0xc0000023 cb=774 ptr=same before=0 wrote=8 past=0",
    "registered-list-large st=0x0 cb=774 before=0 wrote=774 past=0",
    "registered-list-pcb-null st=0xc000000d ptr=null",
    "registered-list-alloc-garbage-cb st=0x0 cb=774 ptr=set",
    "registered-prov-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x4 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:152 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x1 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:152 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x2 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-prov-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x3 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x1 cb=32",
    "registered-reg-0x1-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x2 cb=32",
    "registered-reg-0x2-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x3 cb=32",
    "registered-reg-0x3-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x4 cb=32",
    "registered-reg-0x4-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x5 cb=32",
    "registered-reg-0x5-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x6 cb=32",
    "registered-reg-0x6-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x7 cb=32",
    "registered-reg-0x7-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x8 cb=32",
    "registered-reg-0x8-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x10001 cb=152",
    "registered-reg-0x10001-reg aliases=0 alias-array=null um=@32 km=null",
    "registered-reg-0x10001-um at=@32 image=@56:azihsmksp.dll interfaces=1 array=@88",
    "registered-reg-0x10001-um-if0 at=@96 if=0x10001 flags=0x1 functions=1 array=@120 names=@128:KEY_STORAGE",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x10002 cb=32",
    "registered-reg-0x10002-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x10003 cb=32",
    "registered-reg-0x10003-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider-0x10004 cb=32",
    "registered-reg-0x10004-reg aliases=0 alias-array=null um=null km=null",
    "registered-prov-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x4 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:360",
    "registered-prov-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x1 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:360",
    "registered-prov-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x2 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-prov-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x3 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x1 cb=32",
    "registered-reg-0x1-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x2 cb=32",
    "registered-reg-0x2-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x3 cb=32",
    "registered-reg-0x3-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x4 cb=32",
    "registered-reg-0x4-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x5 cb=32",
    "registered-reg-0x5-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x6 cb=32",
    "registered-reg-0x6-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x7 cb=32",
    "registered-reg-0x7-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x8 cb=32",
    "registered-reg-0x8-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x10001 cb=32",
    "registered-reg-0x10001-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x10002 cb=32",
    "registered-reg-0x10002-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x10003 cb=32",
    "registered-reg-0x10003-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Key\\u0020Protection\\u0020Provider-0x10004 cb=360",
    "registered-reg-0x10004-reg aliases=0 alias-array=null um=@32 km=null",
    "registered-reg-0x10004-um at=@32 image=@56:mskeyprotect.dll interfaces=1 array=@96",
    "registered-reg-0x10004-um-if0 at=@104 if=0x10004 flags=0x10000 functions=8 array=@128 names=@192:SID,@200:SDDL,@210:LOCAL,@222:WEBCREDENTIALS,@252:VAULTCREDENTIALS,@286:DRACERTIFICATE,@316:CERTIFICATE,@340:KEYFILE",
    "registered-prov-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x4 0x1=0x0:160 0x2=0x0:160 0x3=0x0:160 0x4=0x0:160 0x5=0x0:160 0x6=0x0:160 0x7=0x0:160 0x8=0x0:160 0x10001=0x0:272 0x10002=0x0:160 0x10003=0x0:160 0x10004=0x0:160",
    "registered-prov-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x1 0x1=0x0:160 0x2=0x0:160 0x3=0x0:160 0x4=0x0:160 0x5=0x0:160 0x6=0x0:160 0x7=0x0:160 0x8=0x0:160 0x10001=0x0:272 0x10002=0x0:160 0x10003=0x0:160 0x10004=0x0:160",
    "registered-prov-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x2 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-prov-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x3 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x1 cb=160",
    "registered-reg-0x1-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x2 cb=160",
    "registered-reg-0x2-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x3 cb=160",
    "registered-reg-0x3-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x4 cb=160",
    "registered-reg-0x4-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x5 cb=160",
    "registered-reg-0x5-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x6 cb=160",
    "registered-reg-0x6-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x7 cb=160",
    "registered-reg-0x7-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x8 cb=160",
    "registered-reg-0x8-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x10001 cb=272",
    "registered-reg-0x10001-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=@160 km=null",
    "registered-reg-0x10001-um at=@160 image=@184:ngcksp.dll interfaces=1 array=@208",
    "registered-reg-0x10001-um-if0 at=@216 if=0x10001 flags=0x0 functions=1 array=@240 names=@248:KEY_STORAGE",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x10002 cb=160",
    "registered-reg-0x10002-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x10003 cb=160",
    "registered-reg-0x10003-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider-0x10004 cb=160",
    "registered-reg-0x10004-reg aliases=1 alias-array=@32 alias=@40:Microsoft\\u0020Next\\u0020Generation\\u0020Credentials\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-prov-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x4 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:144 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x1 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:144 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x2 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-prov-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x3 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x1 cb=32",
    "registered-reg-0x1-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x2 cb=32",
    "registered-reg-0x2-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x3 cb=32",
    "registered-reg-0x3-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x4 cb=32",
    "registered-reg-0x4-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x5 cb=32",
    "registered-reg-0x5-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x6 cb=32",
    "registered-reg-0x6-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x7 cb=32",
    "registered-reg-0x7-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x8 cb=32",
    "registered-reg-0x8-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x10001 cb=144",
    "registered-reg-0x10001-reg aliases=0 alias-array=null um=@32 km=null",
    "registered-reg-0x10001-um at=@32 image=@56:PCPKsp.dll interfaces=1 array=@80",
    "registered-reg-0x10001-um-if0 at=@88 if=0x10001 flags=0x0 functions=1 array=@112 names=@120:KEY_STORAGE",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x10002 cb=32",
    "registered-reg-0x10002-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x10003 cb=32",
    "registered-reg-0x10003-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider-0x10004 cb=32",
    "registered-reg-0x10004-reg aliases=0 alias-array=null um=null km=null",
    "registered-prov-Microsoft\\u0020Primitive\\u0020Provider-0x4 0x1=0x0:608 0x2=0x0:1056 0x3=0x0:240 0x4=0x0:448 0x5=0x0:624 0x6=0x0:368 0x7=0x0:640 0x8=0x0:336 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020Primitive\\u0020Provider-0x1 0x1=0x0:336 0x2=0x0:560 0x3=0x0:152 0x4=0x0:256 0x5=0x0:352 0x6=0x0:216 0x7=0x0:352 0x8=0x0:200 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020Primitive\\u0020Provider-0x2 0x1=0x0:304 0x2=0x0:528 0x3=0x0:120 0x4=0x0:224 0x5=0x0:304 0x6=0x0:184 0x7=0x0:320 0x8=0x0:168 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020Primitive\\u0020Provider-0x3 0x1=0x0:608 0x2=0x0:1056 0x3=0x0:240 0x4=0x0:448 0x5=0x0:624 0x6=0x0:368 0x7=0x0:640 0x8=0x0:336 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:32",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x1 cb=608",
    "registered-reg-0x1-reg aliases=0 alias-array=null um=@32 km=@336",
    "registered-reg-0x1-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x1-um-if0 at=@112 if=0x1 flags=0x1 functions=9 array=@136 names=@208:AES,@216:3DES,@226:3DES_112,@244:XTS-AES,@260:DESX,@270:DES,@278:RC2,@286:RC4,@294:CHACHA20_POLY1305",
    "registered-reg-0x1-km at=@336 image=@360:cng.sys interfaces=1 array=@376",
    "registered-reg-0x1-km-if0 at=@384 if=0x1 flags=0x1 functions=9 array=@408 names=@480:AES,@488:3DES,@498:3DES_112,@516:XTS-AES,@532:DESX,@542:DES,@550:RC2,@558:RC4,@566:CHACHA20_POLY1305",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x2 cb=1056",
    "registered-reg-0x2-reg aliases=0 alias-array=null um=@32 km=@560",
    "registered-reg-0x2-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x2-um-if0 at=@112 if=0x2 flags=0x1 functions=18 array=@136 names=@280:SHA256,@294:SHA384,@308:SHA512,@322:SHA1,@332:MD5,@340:MD4,@348:MD2,@356:AES-GMAC,@374:AES-CMAC,@392:SHA3-256,@410:SHA3-384,@428:SHA3-512,@446:CSHAKE128,@466:CSHAKE256,@486:KMAC128,@502:KMAC256,@518:SHAKE128,@536:SHAKE256",
    "registered-reg-0x2-km at=@560 image=@584:cng.sys interfaces=1 array=@600",
    "registered-reg-0x2-km-if0 at=@608 if=0x2 flags=0x1 functions=18 array=@632 names=@776:SHA256,@790:SHA384,@804:SHA512,@818:SHA1,@828:MD5,@836:MD4,@844:MD2,@852:AES-GMAC,@870:AES-CMAC,@888:SHA3-256,@906:SHA3-384,@924:SHA3-512,@942:CSHAKE128,@962:CSHAKE256,@982:KMAC128,@998:KMAC256,@1014:SHAKE128,@1032:SHAKE256",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x3 cb=240",
    "registered-reg-0x3-reg aliases=0 alias-array=null um=@32 km=@152",
    "registered-reg-0x3-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x3-um-if0 at=@112 if=0x3 flags=0x1 functions=1 array=@136 names=@144:RSA",
    "registered-reg-0x3-km at=@152 image=@176:cng.sys interfaces=1 array=@192",
    "registered-reg-0x3-km-if0 at=@200 if=0x3 flags=0x1 functions=1 array=@224 names=@232:RSA",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x4 cb=448",
    "registered-reg-0x4-reg aliases=0 alias-array=null um=@32 km=@256",
    "registered-reg-0x4-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x4-um-if0 at=@112 if=0x4 flags=0x1 functions=5 array=@136 names=@176:DH,@182:ECDH_P256,@202:ECDH_P384,@222:ECDH_P521,@242:ECDH",
    "registered-reg-0x4-km at=@256 image=@280:cng.sys interfaces=1 array=@296",
    "registered-reg-0x4-km-if0 at=@304 if=0x4 flags=0x1 functions=5 array=@328 names=@368:DH,@374:ECDH_P256,@394:ECDH_P384,@414:ECDH_P521,@434:ECDH",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x5 cb=624",
    "registered-reg-0x5-reg aliases=0 alias-array=null um=@32 km=@352",
    "registered-reg-0x5-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x5-um-if0 at=@112 if=0x5 flags=0x1 functions=8 array=@136 names=@200:RSA_SIGN,@218:ECDSA_P256,@240:ECDSA_P384,@262:ECDSA_P521,@284:ECDSA,@296:DSA,@304:ML-DSA,@318:Composite-ML-DSA",
    "registered-reg-0x5-km at=@352 image=@376:cng.sys interfaces=1 array=@392",
    "registered-reg-0x5-km-if0 at=@400 if=0x5 flags=0x1 functions=7 array=@424 names=@480:RSA_SIGN,@498:ECDSA_P256,@520:ECDSA_P384,@542:ECDSA_P521,@564:ECDSA,@576:ML-DSA,@590:Composite-ML-DSA",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x6 cb=368",
    "registered-reg-0x6-reg aliases=0 alias-array=null um=@32 km=@216",
    "registered-reg-0x6-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x6-um-if0 at=@112 if=0x6 flags=0x1 functions=3 array=@136 names=@160:RNG,@168:FIPS186DSARNG,@196:DUALECRNG",
    "registered-reg-0x6-km at=@216 image=@240:cng.sys interfaces=1 array=@256",
    "registered-reg-0x6-km-if0 at=@264 if=0x6 flags=0x1 functions=3 array=@288 names=@312:RNG,@320:FIPS186DSARNG,@348:DUALECRNG",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x7 cb=640",
    "registered-reg-0x7-reg aliases=0 alias-array=null um=@32 km=@352",
    "registered-reg-0x7-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x7-um-if0 at=@112 if=0x7 flags=0x1 functions=7 array=@136 names=@192:SP800_108_CTR_HMAC,@230:SP800_56A_CONCAT,@264:PBKDF2,@278:CAPI_KDF,@296:TLS1_1_KDF,@318:TLS1_2_KDF,@340:HKDF",
    "registered-reg-0x7-km at=@352 image=@376:cng.sys interfaces=1 array=@392",
    "registered-reg-0x7-km-if0 at=@400 if=0x7 flags=0x1 functions=7 array=@424 names=@480:SP800_108_CTR_HMAC,@518:SP800_56A_CONCAT,@552:PBKDF2,@566:CAPI_KDF,@584:TLS1_1_KDF,@606:TLS1_2_KDF,@628:HKDF",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x8 cb=336",
    "registered-reg-0x8-reg aliases=0 alias-array=null um=@32 km=@200",
    "registered-reg-0x8-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-reg-0x8-um-if0 at=@112 if=0x8 flags=0x1 functions=2 array=@136 names=@152:ML-KEM,@166:Composite-ML-KEM",
    "registered-reg-0x8-km at=@200 image=@224:cng.sys interfaces=1 array=@240",
    "registered-reg-0x8-km-if0 at=@248 if=0x8 flags=0x1 functions=2 array=@272 names=@288:ML-KEM,@302:Composite-ML-KEM",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x10001 cb=32",
    "registered-reg-0x10001-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x10002 cb=32",
    "registered-reg-0x10002-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x10003 cb=32",
    "registered-reg-0x10003-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020Primitive\\u0020Provider-0x10004 cb=32",
    "registered-reg-0x10004-reg aliases=0 alias-array=null um=null km=null",
    "registered-prov-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x4 0x1=0x0:216 0x2=0x0:216 0x3=0x0:216 0x4=0x0:216 0x5=0x0:216 0x6=0x0:216 0x7=0x0:216 0x8=0x0:216 0x10001=0x0:328 0x10002=0x0:216 0x10003=0x0:216 0x10004=0x0:216",
    "registered-prov-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x1 0x1=0x0:216 0x2=0x0:216 0x3=0x0:216 0x4=0x0:216 0x5=0x0:216 0x6=0x0:216 0x7=0x0:216 0x8=0x0:216 0x10001=0x0:328 0x10002=0x0:216 0x10003=0x0:216 0x10004=0x0:216",
    "registered-prov-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x2 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-prov-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x3 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x1 cb=216",
    "registered-reg-0x1-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x2 cb=216",
    "registered-reg-0x2-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x3 cb=216",
    "registered-reg-0x3-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x4 cb=216",
    "registered-reg-0x4-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x5 cb=216",
    "registered-reg-0x5-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x6 cb=216",
    "registered-reg-0x6-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x7 cb=216",
    "registered-reg-0x7-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x8 cb=216",
    "registered-reg-0x8-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x10001 cb=328",
    "registered-reg-0x10001-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=@216 km=null",
    "registered-reg-0x10001-um at=@216 image=@240:scksp.dll interfaces=1 array=@264",
    "registered-reg-0x10001-um-if0 at=@272 if=0x10001 flags=0x0 functions=1 array=@296 names=@304:KEY_STORAGE",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x10002 cb=216",
    "registered-reg-0x10002-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x10003 cb=216",
    "registered-reg-0x10003-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider-0x10004 cb=216",
    "registered-reg-0x10004-reg aliases=2 alias-array=@32 alias=@48:Microsoft\\u0020Base\\u0020Smart\\u0020Card\\u0020Crypto\\u0020Provider alias=@132:Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider um=null km=null",
    "registered-prov-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x4 0x1=0x0:1096 0x2=0x0:1096 0x3=0x0:1096 0x4=0x0:1096 0x5=0x0:1096 0x6=0x0:1096 0x7=0x0:1096 0x8=0x0:1096 0x10001=0x0:1216 0x10002=0x0:1096 0x10003=0x0:1096 0x10004=0x0:1096",
    "registered-prov-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x1 0x1=0x0:1096 0x2=0x0:1096 0x3=0x0:1096 0x4=0x0:1096 0x5=0x0:1096 0x6=0x0:1096 0x7=0x0:1096 0x8=0x0:1096 0x10001=0x0:1216 0x10002=0x0:1096 0x10003=0x0:1096 0x10004=0x0:1096",
    "registered-prov-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x2 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-prov-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x3 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x1 cb=1096",
    "registered-reg-0x1-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x2 cb=1096",
    "registered-reg-0x2-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x3 cb=1096",
    "registered-reg-0x3-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x4 cb=1096",
    "registered-reg-0x4-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x5 cb=1096",
    "registered-reg-0x5-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x6 cb=1096",
    "registered-reg-0x6-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x7 cb=1096",
    "registered-reg-0x7-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x8 cb=1096",
    "registered-reg-0x8-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x10001 cb=1216",
    "registered-reg-0x10001-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=@1096 km=null",
    "registered-reg-0x10001-um at=@1096 image=@1120:ncryptprov.dll interfaces=1 array=@1152",
    "registered-reg-0x10001-um-if0 at=@1160 if=0x10001 flags=0x10000 functions=1 array=@1184 names=@1192:KEY_STORAGE",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x10002 cb=1096",
    "registered-reg-0x10002-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x10003 cb=1096",
    "registered-reg-0x10003-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-reg-Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider-0x10004 cb=1096",
    "registered-reg-0x10004-reg aliases=10 alias-array=@32 alias=@112:Microsoft\\u0020Base\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@198:Microsoft\\u0020Enhanced\\u0020Cryptographic\\u0020Provider\\u0020v1.0 alias=@292:Microsoft\\u0020Strong\\u0020Cryptographic\\u0020Provider alias=@372:Microsoft\\u0020RSA\\u0020Signature\\u0020Cryptographic\\u0020Provider alias=@466:Microsoft\\u0020RSA\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@558:Microsoft\\u0020Base\\u0020DSS\\u0020Cryptographic\\u0020Provider alias=@642:Microsoft\\u0020Base\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@764:Microsoft\\u0020Enhanced\\u0020DSS\\u0020and\\u0020Diffie-Hellman\\u0020Cryptographic\\u0020Provider alias=@894:Microsoft\\u0020DH\\u0020SChannel\\u0020Cryptographic\\u0020Provider alias=@984:Microsoft\\u0020Enhanced\\u0020RSA\\u0020and\\u0020AES\\u0020Cryptographic\\u0020Provider um=null km=null",
    "registered-prov-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x4 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:7168 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x1 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:3608 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x2 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:3592 0x10003=0x0:32 0x10004=0x0:32",
    "registered-prov-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x3 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:7168 0x10003=0x0:32 0x10004=0x0:32",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x1 cb=32",
    "registered-reg-0x1-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x2 cb=32",
    "registered-reg-0x2-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x3 cb=32",
    "registered-reg-0x3-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x4 cb=32",
    "registered-reg-0x4-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x5 cb=32",
    "registered-reg-0x5-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x6 cb=32",
    "registered-reg-0x6-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x7 cb=32",
    "registered-reg-0x7-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x8 cb=32",
    "registered-reg-0x8-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x10001 cb=32",
    "registered-reg-0x10001-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x10002 cb=7168",
    "registered-reg-0x10002-reg aliases=0 alias-array=null um=@32 km=@3608",
    "registered-reg-0x10002-um at=@32 image=@56:ncryptsslp.dll interfaces=1 array=@88",
    "registered-reg-0x10002-um-if0 at=@96 if=0x10002 flags=0x0 functions=48 array=@120 names=@504:TLS_AES_256_GCM_SHA384,@550:TLS_AES_128_GCM_SHA256,@596:TLS_CHACHA20_POLY1305_SHA256,@654:TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,@734:TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,@814:TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,@890:TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,@966:TLS_DHE_RSA_WITH_AES_256_GCM_SHA384,@1038:TLS_DHE_RSA_WITH_AES_128_GCM_SHA256,@1110:TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384,@1190:TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256,@1270:TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384,@1346:TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256,@1422:TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA,@1496:TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA,@1570:TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA,@1640:TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA,@1710:TLS_DHE_RSA_WITH_AES_256_CBC_SHA,@1776:TLS_DHE_RSA_WITH_AES_128_CBC_SHA,@1842:TLS_RSA_WITH_AES_256_GCM_SHA384,@1906:TLS_RSA_WITH_AES_128_GCM_SHA256,@1970:TLS_RSA_WITH_AES_256_CBC_SHA256,@2034:TLS_RSA_WITH_AES_128_CBC_SHA256,@2098:TLS_RSA_WITH_AES_256_CBC_SHA,@2156:TLS_RSA_WITH_AES_128_CBC_SHA,@2214:TLS_RSA_WITH_3DES_EDE_CBC_SHA,@2274:TLS_DHE_DSS_WITH_AES_256_CBC_SHA256,@2346:TLS_DHE_DSS_WITH_AES_128_CBC_SHA256,@2418:TLS_DHE_DSS_WITH_AES_256_CBC_SHA,@2484:TLS_DHE_DSS_WITH_AES_128_CBC_SHA,@2550:TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA,@2618:TLS_RSA_WITH_RC4_128_SHA,@2668:TLS_RSA_WITH_RC4_128_MD5,@2718:TLS_RSA_WITH_DES_CBC_SHA,@2768:TLS_DHE_DSS_WITH_DES_CBC_SHA,@2826:TLS_DHE_DSS_EXPORT1024_WITH_DES_CBC_SHA,@2906:TLS_RSA_WITH_NULL_SHA256,@2956:TLS_RSA_WITH_NULL_SHA,@3000:TLS_RSA_WITH_NULL_MD5,@3044:TLS_RSA_EXPORT1024_WITH_RC4_56_SHA,@3114:TLS_RSA_EXPORT_WITH_RC4_40_MD5,@3176:TLS_RSA_EXPORT1024_WITH_DES_CBC_SHA,@3248:TLS_PSK_WITH_AES_256_GCM_SHA384,@3312:TLS_PSK_WITH_AES_128_GCM_SHA256,@3376:TLS_PSK_WITH_AES_256_CBC_SHA384,@3440:TLS_PSK_WITH_AES_128_CBC_SHA256,@3504:TLS_PSK_WITH_NULL_SHA384,@3554:TLS_PSK_WITH_NULL_SHA256",
    "registered-reg-0x10002-km at=@3608 image=@3632:cng.sys interfaces=1 array=@3648",
    "registered-reg-0x10002-km-if0 at=@3656 if=0x10002 flags=0x0 functions=48 array=@3680 names=@4064:TLS_AES_256_GCM_SHA384,@4110:TLS_AES_128_GCM_SHA256,@4156:TLS_CHACHA20_POLY1305_SHA256,@4214:TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,@4294:TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,@4374:TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,@4450:TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,@4526:TLS_DHE_RSA_WITH_AES_256_GCM_SHA384,@4598:TLS_DHE_RSA_WITH_AES_128_GCM_SHA256,@4670:TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384,@4750:TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256,@4830:TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384,@4906:TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256,@4982:TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA,@5056:TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA,@5130:TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA,@5200:TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA,@5270:TLS_DHE_RSA_WITH_AES_256_CBC_SHA,@5336:TLS_DHE_RSA_WITH_AES_128_CBC_SHA,@5402:TLS_RSA_WITH_AES_256_GCM_SHA384,@5466:TLS_RSA_WITH_AES_128_GCM_SHA256,@5530:TLS_RSA_WITH_AES_256_CBC_SHA256,@5594:TLS_RSA_WITH_AES_128_CBC_SHA256,@5658:TLS_RSA_WITH_AES_256_CBC_SHA,@5716:TLS_RSA_WITH_AES_128_CBC_SHA,@5774:TLS_RSA_WITH_3DES_EDE_CBC_SHA,@5834:TLS_DHE_DSS_WITH_AES_256_CBC_SHA256,@5906:TLS_DHE_DSS_WITH_AES_128_CBC_SHA256,@5978:TLS_DHE_DSS_WITH_AES_256_CBC_SHA,@6044:TLS_DHE_DSS_WITH_AES_128_CBC_SHA,@6110:TLS_DHE_DSS_WITH_3DES_EDE_CBC_SHA,@6178:TLS_RSA_WITH_RC4_128_SHA,@6228:TLS_RSA_WITH_RC4_128_MD5,@6278:TLS_RSA_WITH_DES_CBC_SHA,@6328:TLS_DHE_DSS_WITH_DES_CBC_SHA,@6386:TLS_DHE_DSS_EXPORT1024_WITH_DES_CBC_SHA,@6466:TLS_RSA_WITH_NULL_SHA256,@6516:TLS_RSA_WITH_NULL_SHA,@6560:TLS_RSA_WITH_NULL_MD5,@6604:TLS_RSA_EXPORT1024_WITH_RC4_56_SHA,@6674:TLS_RSA_EXPORT_WITH_RC4_40_MD5,@6736:TLS_RSA_EXPORT1024_WITH_DES_CBC_SHA,@6808:TLS_PSK_WITH_AES_256_GCM_SHA384,@6872:TLS_PSK_WITH_AES_128_GCM_SHA256,@6936:TLS_PSK_WITH_AES_256_CBC_SHA384,@7000:TLS_PSK_WITH_AES_128_CBC_SHA256,@7064:TLS_PSK_WITH_NULL_SHA384,@7114:TLS_PSK_WITH_NULL_SHA256",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x10003 cb=32",
    "registered-reg-0x10003-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider-0x10004 cb=32",
    "registered-reg-0x10004-reg aliases=0 alias-array=null um=null km=null",
    "registered-prov-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x4 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:200",
    "registered-prov-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x1 0x1=0x0:32 0x2=0x0:32 0x3=0x0:32 0x4=0x0:32 0x5=0x0:32 0x6=0x0:32 0x7=0x0:32 0x8=0x0:32 0x10001=0x0:32 0x10002=0x0:32 0x10003=0x0:32 0x10004=0x0:200",
    "registered-prov-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x2 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-prov-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x3 0x1=0xc0000225:untouched 0x2=0xc0000225:untouched 0x3=0xc0000225:untouched 0x4=0xc0000225:untouched 0x5=0xc0000225:untouched 0x6=0xc0000225:untouched 0x7=0xc0000225:untouched 0x8=0xc0000225:untouched 0x10001=0xc0000225:untouched 0x10002=0xc0000225:untouched 0x10003=0xc0000225:untouched 0x10004=0xc0000225:untouched",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x1 cb=32",
    "registered-reg-0x1-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x2 cb=32",
    "registered-reg-0x2-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x3 cb=32",
    "registered-reg-0x3-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x4 cb=32",
    "registered-reg-0x4-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x5 cb=32",
    "registered-reg-0x5-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x6 cb=32",
    "registered-reg-0x6-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x7 cb=32",
    "registered-reg-0x7-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x8 cb=32",
    "registered-reg-0x8-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x10001 cb=32",
    "registered-reg-0x10001-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x10002 cb=32",
    "registered-reg-0x10002-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x10003 cb=32",
    "registered-reg-0x10003-reg aliases=0 alias-array=null um=null km=null",
    "registered-reg-Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider-0x10004 cb=200",
    "registered-reg-0x10004-reg aliases=0 alias-array=null um=@32 km=null",
    "registered-reg-0x10004-um at=@32 image=@56:mskeyprotcli.dll interfaces=1 array=@96",
    "registered-reg-0x10004-um-if0 at=@104 if=0x10004 flags=0x10000 functions=2 array=@128 names=@144:MSIDCRL,@160:LOCKEDCREDENTIALS",
    "registered-ms-hash-size st=0x0 cb=560",
    "registered-ms-hash-alloc st=0x0 cb=560 ptr=set heap=560 words=0000000002000000.0000000000000000.@32.0000000000000000.@56.0100000063007200.@104.6200630072007900.7000740070007200.69006d0069007400.6900760065007300.2e0064006c006c00.0000000040000000.@112.0200000001000000.1200000000000000.@136.@280.@294.@308.@322.@332.@340.@348.@356.@374.@392.@410.@428.@446.@466.@486.@502.@518.@536.5300480041003200.3500360000005300.4800410033003800.3400000053004800.4100350031003200.0000530048004100.310000004d004400.350000004d004400.340000004d004400.3200000041004500.53002d0047004d00.4100430000004100.450053002d004300.4d00410043000000.5300480041003300.2d00320035003600.0000530048004100.33002d0033003800.3400000053004800.410033002d003500.3100320000004300.5300480041004b00.4500310032003800.0000430053004800.41004b0045003200.3500360000004b00.4d00410043003100.3200380000004b00.4d00410043003200.3500360000005300.480041004b004500.3100320038000000.5300480041004b00.4500320035003600.0000000000000000",
    "registered-ms-hash-reg aliases=0 alias-array=null um=@32 km=null",
    "registered-ms-hash-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-ms-hash-um-if0 at=@112 if=0x2 flags=0x1 functions=18 array=@136 names=@280:SHA256,@294:SHA384,@308:SHA512,@322:SHA1,@332:MD5,@340:MD4,@348:MD2,@356:AES-GMAC,@374:AES-CMAC,@392:SHA3-256,@410:SHA3-384,@428:SHA3-512,@446:CSHAKE128,@466:CSHAKE256,@486:KMAC128,@502:KMAC256,@518:SHAKE128,@536:SHAKE256",
    "registered-ms-hash-own st=0x0 cb=560 ptr=same before=0 wrote=559 past=0 same-layout=no",
    "registered-ms-hash-short st=0xc0000023 cb=560 ptr=same before=0 wrote=8 past=0",
    "registered-ms-hash-large st=0x0 cb=560 before=0 wrote=559 past=0",
    "registered-ms-hash-pcb-null st=0xc000000d ptr=null",
    "registered-ms-hash-alloc-garbage-cb st=0x0 cb=560 ptr=set",
    "registered-ms-hash-mm st=0x0 cb=1056 ptr=set heap=1056 words=0000000002000000.0000000000000000.@32.@560.@56.0100000063007200.@104.6200630072007900.7000740070007200.69006d0069007400.6900760065007300.2e0064006c006c00.00007f1640000000.@112.0200000001000000.1200000000000000.@136.@280.@294.@308.@322.@332.@340.@348.@356.@374.@392.@410.@428.@446.@466.@486.@502.@518.@536.5300480041003200.3500360000005300.4800410033003800.3400000053004800.4100350031003200.0000530048004100.310000004d004400.350000004d004400.340000004d004400.3200000041004500.53002d0047004d00.4100430000004100.450053002d004300.4d00410043000000.5300480041003300.2d00320035003600.0000530048004100.33002d0033003800.3400000053004800.410033002d003500.3100320000004300.5300480041004b00.4500310032003800.0000430053004800.41004b0045003200.3500360000004b00.4d00410043003100.3200380000004b00.4d00410043003200.3500360000005300.480041004b004500.3100320038000000.5300480041004b00.4500320035003600.0000000000000000.@584.0100000000000000.@600.63006e0067002e00.7300790073000000.@608.0200000001000000.1200000000000000.@632.@776.@790.@804.@818.@828.@836.@844.@852.@870.@888.@906.@924.@942.@962.@982.@998.@1014.@1032.5300480041003200.3500360000005300.4800410033003800.3400000053004800.4100350031003200.0000530048004100.310000004d004400.350000004d004400.340000004d004400.3200000041004500.53002d0047004d00.4100430000004100.450053002d004300.4d00410043000000.5300480041003300.2d00320035003600.0000530048004100.33002d0033003800.3400000053004800.410033002d003500.3100320000004300.5300480041004b00.4500310032003800.0000430053004800.41004b0045003200.3500360000004b00.4d00410043003100.3200380000004b00.4d00410043003200.3500360000005300.480041004b004500.3100320038000000.5300480041004b00.4500320035003600.0000000000000000",
    "registered-ms-hash-mm-reg aliases=0 alias-array=null um=@32 km=@560",
    "registered-ms-hash-mm-um at=@32 image=@56:bcryptprimitives.dll interfaces=1 array=@104",
    "registered-ms-hash-mm-um-if0 at=@112 if=0x2 flags=0x1 functions=18 array=@136 names=@280:SHA256,@294:SHA384,@308:SHA512,@322:SHA1,@332:MD5,@340:MD4,@348:MD2,@356:AES-GMAC,@374:AES-CMAC,@392:SHA3-256,@410:SHA3-384,@428:SHA3-512,@446:CSHAKE128,@466:CSHAKE256,@486:KMAC128,@502:KMAC256,@518:SHAKE128,@536:SHAKE256",
    "registered-ms-hash-mm-km at=@560 image=@584:cng.sys interfaces=1 array=@600",
    "registered-ms-hash-mm-km-if0 at=@608 if=0x2 flags=0x1 functions=18 array=@632 names=@776:SHA256,@790:SHA384,@804:SHA512,@818:SHA1,@828:MD5,@836:MD4,@844:MD2,@852:AES-GMAC,@870:AES-CMAC,@888:SHA3-256,@906:SHA3-384,@924:SHA3-512,@942:CSHAKE128,@962:CSHAKE256,@982:KMAC128,@998:KMAC256,@1014:SHAKE128,@1032:SHAKE256",
    "registered-errors null=0xc000000d empty=0xc000000d unknown=0xc0000225 lowercase=0x0 mode-0=0xc000000d mode-5=0xc000000d if-0=0x0 if-9=0xc000000d if-ksp=0x0",
    "begin-iface ",
    "iface-present hash=no cipher=no asym=no secret=no sign=no rng=no kdf=no",
    "begin-ifcall ",
    "ifcall-skipped missing-export",
    "begin-ctx ",
    "ctx-sweep default-flags=0x0 default-sha256-prov=0xc0000225 default-sha256-prov2=0xc0000225 default-pfn-prov=0xc0000225 default-pcipher-prov=0xc0000225 default-pfn-prov2=0xc0000225 default-pcipher-prov2=0xc0000225 default-pfn=0xc0000225 default-pcipher=0xc0000225 ctx=0xc0000225 ctx2=0xc0000225 ctx3=0xc0000225 prov=0xc0000225 prov2=0xc0000225",
    "ctx-create first=0x0 again=0xc0000035 other-case=0xc0000035",
    "ctx-listed contexts=0x0:3:Default,SSL,MinwineProbe39",
    "ctx-cfg-size st=0x0 cb=8",
    "ctx-cfg-alloc st=0x0 cb=8 ptr=set heap=384 words=0000000004000100",
    "ctx-cfg-cfg flags=0x0 reserved=0x10004",
    "ctx-cfg-own st=0x0 cb=8 ptr=same before=0 wrote=8 past=0 same-layout=yes",
    "ctx-cfg-short st=0xc0000023 cb=8 ptr=same before=0 wrote=0 past=0",
    "ctx-cfg-large st=0x0 cb=8 before=0 wrote=8 past=0",
    "ctx-cfg-pcb-null st=0xc000000d ptr=null",
    "ctx-cfg-alloc-garbage-cb st=0x0 cb=8 ptr=set",
    "ctx-empty 0x1=0xc0000225 0x2=0xc0000225 0x3=0xc0000225 0x4=0xc0000225 0x5=0xc0000225 0x6=0xc0000225 0x7=0xc0000225 0x8=0xc0000225 0x10001=0xc0000225 0x10002=0xc0000225 0x10003=0xc0000225 0x10004=0xc0000225",
    "registry-ctx-new-key (root) subkeys=0 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-ctx-new-value (root) name=Flags type=4 len=4 data=00000000",
    "ctx-configure-exclusive st=0x0 then=0x0:0x1:0x10004",
    "ctx-configure-override st=0xc000000d then=0x0:0x1:0x10004",
    "ctx-configure-both st=0xc000000d then=0x0:0x1:0x10004",
    "ctx-configure-flag2 st=0xc000000d then=0x0:0x1:0x10004",
    "ctx-configure-all st=0xc000000d then=0x0:0x1:0x10004",
    "ctx-configure-reserved st=0x0 then=0x0:0x0:0x10004",
    "ctx-configure-zero st=0x0 then=0x0:0x0:0x10004",
    "ctx-configure-errors null-config=0xc000000d unknown=0xc0000225 domain=0xc0000225 table-0=0xc000000d null-name=0x0 default-then=0x0:0x1:0x10004 default-flags=0x0 default-restored=0x0:0x0:0x10004",
    "registry-ctx-exclusive-key (root) subkeys=0 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-ctx-exclusive-value (root) name=Flags type=4 len=4 data=01000000",
    "ctx-create-config st=0xc000000d then=0xc0000225 delete=0xc0000225 all-flags=0xc000000d then=0xc0000225 delete2=0xc0000225",
    "ctx-create-errors domain=0x0 table-0=0xc000000d table-3=0xc000000d null-name=0xc000000d empty-name=0xc000000d backslash=0x0 long-name=0xc000000d default=0xc0000035",
    "ctx-delete first=0x0 again=0xc0000225 query-after=0xc0000225 null-name=0xc000000d domain=0xc0000225 add=0x0 with-function=0x0 query-after2=0xc0000225",
    "ctx-digest cfg-restored=yes",
    "begin-fn ",
    "fn-create-ctx st=0x0",
    "fn-add sha256-bottom=0x0 then=0x0:1:SHA256 sha384-top=0x0 then=0x0:2:SHA384,SHA256 md5-at-1=0x0 then=0x0:3:SHA384,MD5,SHA256 sha1-at-100=0x0 then=0x0:4:SHA384,MD5,SHA256,SHA1 sha256-again-top=0x0 then=0x0:4:SHA256,SHA384,MD5,SHA1 lowercase-bottom=0x0 then=0x0:4:SHA384,MD5,SHA1,sha256",
    "registry-fn-added-key (root) subkeys=1 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-fn-added-value (root) name=Flags type=4 len=4 data=00000000",
    "registry-fn-added-key 00000002 subkeys=0 values=1",
    "registry-fn-added-value 00000002 name=Functions type=7 len=48 data=SHA384\\u0000MD5\\u0000SHA1\\u0000sha256\\u0000\\u0000",
    "fn-add-other unknown-alg=0x0 hash-name-in-cipher=0x0 0x1=0x0 0x3=0x0 0x4=0x0 0x5=0x0 0x6=0x0 0x7=0x0 0x8=0x0 0x10001=0x0 0x10002=0x0 0x10003=0x0 0x10004=0x0 if-0=0xc000000d if-9=0xc000000d null-fn=0xc000000d empty-fn=0xc000000d unknown-ctx=0xc0000225 domain=0xc0000225",
    "fn-interfaces 0x1=0x0:2:SHA256,MinwineProbeFn 0x2=0x0:5:SHA384,MD5,SHA1,sha256,MinwineNoSuchAlg 0x3=0x0:1:MinwineProbeFn 0x4=0x0:1:MinwineProbeFn 0x5=0x0:1:MinwineProbeFn 0x6=0x0:1:MinwineProbeFn 0x7=0x0:1:MinwineProbeFn 0x8=0x0:1:MinwineProbeFn 0x10001=0x0:1:MinwineProbeFn 0x10002=0x0:10:TLS_AES_256_GCM_SHA384,TLS_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256,TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384,TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256 0x10003=0x0:1:MinwineProbeFn 0x10004=0x0:1:MinwineProbeFn",
    "fn-enum-size st=0x0 cb=136",
    "fn-enum-alloc st=0x0 cb=136 ptr=set heap=384 words=0500000002020100.@16.@56.@70.@78.@88.@102.5300480041003300.3800340000004d00.4400350000005300.4800410031000000.7300680061003200.3500360000004d00.69006e0077006900.6e0065004e006f00.5300750063006800.41006c0067000000",
    "fn-enum-list count=5 array=@16 names=@56:SHA384,@70:MD5,@78:SHA1,@88:sha256,@102:MinwineNoSuchAlg",
    "fn-enum-own st=0x0 cb=136 ptr=same before=0 wrote=136 past=0 same-layout=yes",
    "fn-enum-short st=0xc0000023 cb=136 ptr=same before=0 wrote=8 past=0",
    "fn-enum-large st=0x0 cb=136 before=0 wrote=136 past=0",
    "fn-enum-pcb-null st=0xc000000d ptr=null",
    "fn-enum-alloc-garbage-cb st=0x0 cb=136 ptr=set",
    "fn-configure-exclusive st=0x0 then=0x0:0x1:0x10204",
    "fn-configure-override st=0xc000000d then=0x0:0x1:0x10204",
    "fn-configure-flag2 st=0xc000000d then=0x0:0x1:0x10204",
    "fn-configure-all st=0xc000000d then=0x0:0x1:0x10204",
    "fn-configure-reserved st=0x0 then=0x0:0x0:0x10204",
    "fn-configure-zero st=0x0 then=0x0:0x0:0x10204",
    "fn-configure-errors null-config=0x0 fn-not-in-ctx=0x0 then=0x0:0x1:0x10204 list-then=0x0:5:SHA384,MD5,SHA1,sha256,MinwineNoSuchAlg unknown-ctx=0xc0000225 wrong-if=0x0",
    "fn-cfg-size st=0x0 cb=8",
    "fn-cfg-alloc st=0x0 cb=8 ptr=set heap=384 words=0100000004020100",
    "fn-cfg-cfg flags=0x1 reserved=0x10204",
    "fn-cfg-own st=0x0 cb=8 ptr=same before=0 wrote=8 past=0 same-layout=yes",
    "fn-cfg-short st=0xc0000023 cb=8 ptr=same before=0 wrote=0 past=0",
    "fn-cfg-large st=0x0 cb=8 before=0 wrote=8 past=0",
    "fn-cfg-pcb-null st=0xc000000d ptr=null",
    "fn-cfg-alloc-garbage-cb st=0x0 cb=8 ptr=set",
    "registry-fn-configured-key (root) subkeys=12 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-fn-configured-value (root) name=Flags type=4 len=4 data=00000000",
    "registry-fn-configured-key 00000001 subkeys=1 values=1",
    "registry-fn-configured-value 00000001 name=Functions type=7 len=46 data=SHA256\\u0000MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00000001/SHA256 subkeys=0 values=1",
    "registry-fn-configured-value 00000001/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-configured-key 00000002 subkeys=2 values=1",
    "registry-fn-configured-value 00000002 name=Functions type=7 len=82 data=SHA384\\u0000MD5\\u0000SHA1\\u0000sha256\\u0000MinwineNoSuchAlg\\u0000\\u0000",
    "registry-fn-configured-key 00000002/SHA256 subkeys=0 values=1",
    "registry-fn-configured-value 00000002/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-configured-key 00000002/SHA512 subkeys=0 values=1",
    "registry-fn-configured-value 00000002/SHA512 name=Flags type=4 len=4 data=01000000",
    "registry-fn-configured-key 00000003 subkeys=0 values=1",
    "registry-fn-configured-value 00000003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00000004 subkeys=0 values=1",
    "registry-fn-configured-value 00000004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00000005 subkeys=0 values=1",
    "registry-fn-configured-value 00000005 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00000006 subkeys=0 values=1",
    "registry-fn-configured-value 00000006 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00000007 subkeys=0 values=1",
    "registry-fn-configured-value 00000007 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00000008 subkeys=0 values=1",
    "registry-fn-configured-value 00000008 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00010001 subkeys=0 values=1",
    "registry-fn-configured-value 00010001 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00010002 subkeys=0 values=1",
    "registry-fn-configured-value 00010002 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00010003 subkeys=0 values=1",
    "registry-fn-configured-value 00010003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-configured-key 00010004 subkeys=0 values=1",
    "registry-fn-configured-value 00010004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "fn-property-set four=0x0 string=0x0 zero-length=0xc00000e5 null-value=0xc0000225 null-zero=0xc0000225 null-name=0xc000000d empty-name=0xc000000d fn-not-in-ctx=0x0 unknown-ctx=0xc0000225",
    "fn-prop-size st=0x0 cb=8",
    "fn-prop-alloc st=0x0 cb=4 ptr=set heap=384 words=01020304",
    "fn-prop-value bytes=01020304",
    "fn-prop-own st=0x0 cb=4 ptr=same before=0 wrote=4 past=0 same-layout=yes",
    "fn-prop-short st=0x0 cb=4 ptr=same before=0 wrote=4 past=0",
    "fn-prop-large st=0x0 cb=4 before=0 wrote=4 past=0",
    "fn-prop-pcb-null st=0xc000000d ptr=null",
    "fn-prop-alloc-garbage-cb st=0x0 cb=4 ptr=set",
    "fn-property-get p=MinwineStr:0x0:10:74006500780074000000 p=MinwineEmpty:0xc0000225:384 p=MinwineNullValue:0xc0000225:384 p=MinwineNullZero:0xc0000225:384 p=minwineprop:0x0:4:01020304 p=MinwineNoSuchProperty:0xc0000225:384",
    "fn-property-replace nine=0x0 then=0x0:9:090807060504030201",
    "registry-fn-properties-key (root) subkeys=12 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-fn-properties-value (root) name=Flags type=4 len=4 data=00000000",
    "registry-fn-properties-key 00000001 subkeys=1 values=1",
    "registry-fn-properties-value 00000001 name=Functions type=7 len=46 data=SHA256\\u0000MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00000001/SHA256 subkeys=0 values=1",
    "registry-fn-properties-value 00000001/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-properties-key 00000002 subkeys=2 values=1",
    "registry-fn-properties-value 00000002 name=Functions type=7 len=82 data=SHA384\\u0000MD5\\u0000SHA1\\u0000sha256\\u0000MinwineNoSuchAlg\\u0000\\u0000",
    "registry-fn-properties-key 00000002/SHA256 subkeys=1 values=1",
    "registry-fn-properties-value 00000002/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-properties-key 00000002/SHA256/Properties subkeys=0 values=2",
    "registry-fn-properties-value 00000002/SHA256/Properties name=MinwineProp type=3 len=9 data=090807060504030201",
    "registry-fn-properties-value 00000002/SHA256/Properties name=MinwineStr type=3 len=10 data=74006500780074000000",
    "registry-fn-properties-key 00000002/SHA512 subkeys=1 values=1",
    "registry-fn-properties-value 00000002/SHA512 name=Flags type=4 len=4 data=01000000",
    "registry-fn-properties-key 00000002/SHA512/Properties subkeys=0 values=1",
    "registry-fn-properties-value 00000002/SHA512/Properties name=MinwineProp type=3 len=4 data=01020304",
    "registry-fn-properties-key 00000003 subkeys=0 values=1",
    "registry-fn-properties-value 00000003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00000004 subkeys=0 values=1",
    "registry-fn-properties-value 00000004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00000005 subkeys=0 values=1",
    "registry-fn-properties-value 00000005 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00000006 subkeys=0 values=1",
    "registry-fn-properties-value 00000006 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00000007 subkeys=0 values=1",
    "registry-fn-properties-value 00000007 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00000008 subkeys=0 values=1",
    "registry-fn-properties-value 00000008 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00010001 subkeys=0 values=1",
    "registry-fn-properties-value 00010001 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00010002 subkeys=0 values=1",
    "registry-fn-properties-value 00010002 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00010003 subkeys=0 values=1",
    "registry-fn-properties-value 00010003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-properties-key 00010004 subkeys=0 values=1",
    "registry-fn-properties-value 00010004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "fn-property-remove null-zero-existing=0x0 then=0xc0000225",
    "fn-providers before=0x0:0: add-ms=0x0 then=0x0:1:Microsoft\\u0020Primitive\\u0020Provider add-unregistered=0xc0000225 then=0x0:1:Microsoft\\u0020Primitive\\u0020Provider add-ms-again-top=0x0 then=0x0:1:Microsoft\\u0020Primitive\\u0020Provider add-fn-not-in-ctx=0x0 sha512-then=0x0:1:Microsoft\\u0020Primitive\\u0020Provider list-then=0x0:5:SHA384,MD5,SHA1,sha256,MinwineNoSuchAlg add-null-prov=0xc000000d add-unknown-ctx=0xc0000225",
    "fn-prov-size st=0x0 cb=82",
    "fn-prov-alloc st=0x0 cb=82 ptr=set heap=384 words=0100000002030100.@16.@24.4d00690063007200.6f0073006f006600.7400200050007200.69006d0069007400.6900760065002000.500072006f007600.6900640065007200.0000",
    "fn-prov-list count=1 array=@16 names=@24:Microsoft\\u0020Primitive\\u0020Provider",
    "fn-prov-own st=0x0 cb=82 ptr=same before=0 wrote=82 past=0 same-layout=yes",
    "fn-prov-short st=0xc0000023 cb=82 ptr=same before=0 wrote=8 past=0",
    "fn-prov-large st=0x0 cb=82 before=0 wrote=82 past=0",
    "fn-prov-pcb-null st=0xc000000d ptr=null",
    "fn-prov-alloc-garbage-cb st=0x0 cb=82 ptr=set",
    "registry-fn-providers-key (root) subkeys=12 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-fn-providers-value (root) name=Flags type=4 len=4 data=00000000",
    "registry-fn-providers-key 00000001 subkeys=1 values=1",
    "registry-fn-providers-value 00000001 name=Functions type=7 len=46 data=SHA256\\u0000MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00000001/SHA256 subkeys=0 values=1",
    "registry-fn-providers-value 00000001/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-providers-key 00000002 subkeys=2 values=1",
    "registry-fn-providers-value 00000002 name=Functions type=7 len=82 data=SHA384\\u0000MD5\\u0000SHA1\\u0000sha256\\u0000MinwineNoSuchAlg\\u0000\\u0000",
    "registry-fn-providers-key 00000002/SHA256 subkeys=1 values=2",
    "registry-fn-providers-value 00000002/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-providers-value 00000002/SHA256 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-fn-providers-key 00000002/SHA256/Properties subkeys=0 values=1",
    "registry-fn-providers-value 00000002/SHA256/Properties name=MinwineStr type=3 len=10 data=74006500780074000000",
    "registry-fn-providers-key 00000002/SHA512 subkeys=1 values=2",
    "registry-fn-providers-value 00000002/SHA512 name=Flags type=4 len=4 data=01000000",
    "registry-fn-providers-value 00000002/SHA512 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-fn-providers-key 00000002/SHA512/Properties subkeys=0 values=1",
    "registry-fn-providers-value 00000002/SHA512/Properties name=MinwineProp type=3 len=4 data=01020304",
    "registry-fn-providers-key 00000003 subkeys=0 values=1",
    "registry-fn-providers-value 00000003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00000004 subkeys=0 values=1",
    "registry-fn-providers-value 00000004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00000005 subkeys=0 values=1",
    "registry-fn-providers-value 00000005 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00000006 subkeys=0 values=1",
    "registry-fn-providers-value 00000006 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00000007 subkeys=0 values=1",
    "registry-fn-providers-value 00000007 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00000008 subkeys=0 values=1",
    "registry-fn-providers-value 00000008 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00010001 subkeys=0 values=1",
    "registry-fn-providers-value 00010001 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00010002 subkeys=0 values=1",
    "registry-fn-providers-value 00010002 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00010003 subkeys=0 values=1",
    "registry-fn-providers-value 00010003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-providers-key 00010004 subkeys=0 values=1",
    "registry-fn-providers-value 00010004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "fn-resolve sha256=0xc000003e sha384-no-providers=0x0:1:SHA384/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll sha512-not-in-ctx=0x0:1:SHA512/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll aes-if-not-in-ctx=0x0:1:AES/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll all-hash=0x0:18:SHA384/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:MD5/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA1/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA512/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA3-256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA3-384/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA3-512/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:CSHAKE128/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:CSHAKE256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:KMAC128/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:KMAC256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHAKE128/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHAKE256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:MD4/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:MD2/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll ctx-exclusive=0x0 excl-sha512=0x0:1:SHA512/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll excl-aes=0x0:1:AES/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "fn-remove prov-ms=0x0 then=0x0:0: prov-ms-again=0xc0000225 prov-unregistered=0xc0000225 prov-never-added=0xc0000225 md5=0x0 then=0x0:4:SHA384,SHA1,sha256,MinwineNoSuchAlg md5-again=0xc0000225 sha1-lowercase=0x0 then=0x0:3:SHA384,sha256,MinwineNoSuchAlg wrong-if=0x0 unknown-ctx=0xc0000225 null-fn=0xc000000d sha256-with-props=0x0 prop-after=0x0:10:74006500780074000000 then=0x0:2:SHA384,MinwineNoSuchAlg",
    "registry-fn-removed-key (root) subkeys=12 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-fn-removed-value (root) name=Flags type=4 len=4 data=00000000",
    "registry-fn-removed-key 00000001 subkeys=1 values=1",
    "registry-fn-removed-value 00000001 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00000001/SHA256 subkeys=0 values=1",
    "registry-fn-removed-value 00000001/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-removed-key 00000002 subkeys=2 values=1",
    "registry-fn-removed-value 00000002 name=Functions type=7 len=50 data=SHA384\\u0000MinwineNoSuchAlg\\u0000\\u0000",
    "registry-fn-removed-key 00000002/SHA256 subkeys=1 values=1",
    "registry-fn-removed-value 00000002/SHA256 name=Flags type=4 len=4 data=01000000",
    "registry-fn-removed-key 00000002/SHA256/Properties subkeys=0 values=1",
    "registry-fn-removed-value 00000002/SHA256/Properties name=MinwineStr type=3 len=10 data=74006500780074000000",
    "registry-fn-removed-key 00000002/SHA512 subkeys=1 values=2",
    "registry-fn-removed-value 00000002/SHA512 name=Flags type=4 len=4 data=01000000",
    "registry-fn-removed-value 00000002/SHA512 name=Providers type=7 len=60 data=Microsoft\\u0020Primitive\\u0020Provider\\u0000\\u0000",
    "registry-fn-removed-key 00000002/SHA512/Properties subkeys=0 values=1",
    "registry-fn-removed-value 00000002/SHA512/Properties name=MinwineProp type=3 len=4 data=01020304",
    "registry-fn-removed-key 00000003 subkeys=0 values=1",
    "registry-fn-removed-value 00000003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00000004 subkeys=0 values=1",
    "registry-fn-removed-value 00000004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00000005 subkeys=0 values=1",
    "registry-fn-removed-value 00000005 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00000006 subkeys=0 values=1",
    "registry-fn-removed-value 00000006 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00000007 subkeys=0 values=1",
    "registry-fn-removed-value 00000007 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00000008 subkeys=0 values=1",
    "registry-fn-removed-value 00000008 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00010001 subkeys=0 values=1",
    "registry-fn-removed-value 00010001 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00010002 subkeys=0 values=1",
    "registry-fn-removed-value 00010002 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00010003 subkeys=0 values=1",
    "registry-fn-removed-value 00010003 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "registry-fn-removed-key 00010004 subkeys=0 values=1",
    "registry-fn-removed-value 00010004 name=Functions type=7 len=32 data=MinwineProbeFn\\u0000\\u0000",
    "fn-digest delete=0x0 cfg-restored=yes",
    "begin-provider ",
    "provider-register first=0x0 again=0xc0000035 overwrite=0x0 flags-2=0xc000000d null-reg=0xc000000d null-name=0xc000000d empty-name=0xc000000d no-images=0xc000000d",
    "registry-provider-registered-key (root) subkeys=1 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;CIID;KR;;;BU)(A;CIID;KA;;;BA)(A;CIID;KA;;;SY)(A;CIIOID;KA;;;CO)(A;CIID;KR;;;AC)(A;CIID;KR;;;S-1-15-3-1024-1065365936-1281604716-3511738428-1654721687-432734479-3232135806-4053264122-3456934681)",
    "registry-provider-registered-value (root) name=Aliases type=7 len=38 data=MinwineProbeAlias\\u0000\\u0000",
    "registry-provider-registered-key UM subkeys=2 values=1",
    "registry-provider-registered-value UM name=Image type=1 len=50 data=minwine_probe_absent.dll\\u0000",
    "registry-provider-registered-key UM/00000001 subkeys=0 values=2",
    "registry-provider-registered-value UM/00000001 name=Flags type=4 len=4 data=01000000",
    "registry-provider-registered-value UM/00000001 name=Functions type=7 len=40 data=MINWINEPROBECIPHER\\u0000\\u0000",
    "registry-provider-registered-key UM/00000002 subkeys=0 values=2",
    "registry-provider-registered-value UM/00000002 name=Flags type=4 len=4 data=01000000",
    "registry-provider-registered-value UM/00000002 name=Functions type=7 len=50 data=MINWINEPROBEHASH\\u0000SHA256\\u0000\\u0000",
    "provider-listed providers=0x0:10:Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Key\\u0020Protection\\u0020Provider,Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider,Microsoft\\u0020Primitive\\u0020Provider,Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider,Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider,Minwine\\u0020Probe\\u0020Provider",
    "provider-reg-hash st=0x0 cb=256 ptr=set heap=384 words=0100000002000000.@32.@80.0000000000000000.@40.4d0069006e007700.69006e0065005000.72006f0062006500.41006c0069006100.7300000069006400.@104.0100000000000000.@160.6d0069006e007700.69006e0065005f00.700072006f006200.65005f0061006200.730065006e007400.2e0064006c006c00.0000000000000000.@168.0200000001000000.0200000000000000.@192.@208.@242.4d0049004e005700.49004e0045005000.52004f0042004500.4800410053004800.0000530048004100.3200350036000000",
    "provider-reg-hash-reg aliases=1 alias-array=@32 alias=@40:MinwineProbeAlias um=@80 km=null",
    "provider-reg-hash-um at=@80 image=@104:minwine_probe_absent.dll interfaces=1 array=@160",
    "provider-reg-hash-um-if0 at=@168 if=0x2 flags=0x1 functions=2 array=@192 names=@208:MINWINEPROBEHASH,@242:SHA256",
    "provider-reg-cipher st=0x0 cb=240 ptr=set heap=384",
    "provider-reg-cipher-reg aliases=1 alias-array=@32 alias=@40:MinwineProbeAlias um=@80 km=null",
    "provider-reg-cipher-um at=@80 image=@104:minwine_probe_absent.dll interfaces=1 array=@160",
    "provider-reg-cipher-um-if0 at=@168 if=0x1 flags=0x1 functions=1 array=@192 names=@200:MINWINEPROBECIPHER",
    "provider-reg-rng st=0x0 cb=80 ptr=set heap=384",
    "provider-reg-rng-reg aliases=1 alias-array=@32 alias=@40:MinwineProbeAlias um=null km=null",
    "provider-reg-by-alias st=0x0 cb=256 ptr=set heap=384",
    "provider-reg-by-alias-reg aliases=1 alias-array=@32 alias=@40:MinwineProbeAlias um=@80 km=null",
    "provider-reg-by-alias-um at=@80 image=@104:minwine_probe_absent.dll interfaces=1 array=@160",
    "provider-reg-by-alias-um-if0 at=@168 if=0x2 flags=0x1 functions=2 array=@192 names=@208:MINWINEPROBEHASH,@242:SHA256",
    "provider-resolve registered-only=0x0:1:MINWINEPROBEHASH/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll sha256-default=0x0:2:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll sha256-prov=0x0:1:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll add-fn=0x0 add-fn-prov=0x0 in-ctx=0x0:1:MINWINEPROBEHASH/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll add-sha256-prov=0x0 add-sha256-ms=0x0 ctx-sha256=0x0:2:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll ctx-sha256-first=0x0:1:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll ctx-sha256-ms=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "provider-resolve-ctx st=0x0 cb=424 ptr=set heap=424 words=0200000000000200.@16.@32.@224.02000000ffffffff.@88.@104.0000000065005000.0000000000000000.@152.0000000000000000.5300480041003200.3500360000000000.4d0069006e007700.69006e0065002000.500072006f006200.6500200050007200.6f00760069006400.6500720000000000.@168.0100000000000000.6d0069006e007700.69006e0065005f00.700072006f006200.65005f0061006200.730065006e007400.2e0064006c006c00.0000000000000000.0200000000000000.@280.@296.0000000000000000.0000000000000000.@360.0000000000000000.5300480041003200.3500360000000000.4d00690063007200.6f0073006f006600.7400200050007200.69006d0069007400.6900760065002000.500072006f007600.6900640065007200.0000000000000000.@376.0100000000000000.6200630072007900.7000740070007200.69006d0069007400.6900760065007300.2e0064006c006c00.0000000000000000",
    "provider-resolve-ctx-refs count=2 array=@16",
    "provider-resolve-ctx-ref0 at=@32 if=0x2 fn=@88:SHA256 prov=@104:Minwine\\u0020Probe\\u0020Provider props=0 props-array=null um=@152:@168:minwine_probe_absent.dll:0x1 km=null",
    "provider-resolve-ctx-ref1 at=@224 if=0x2 fn=@280:SHA256 prov=@296:Microsoft\\u0020Primitive\\u0020Provider props=0 props-array=null um=@360:@376:bcryptprimitives.dll:0x1 km=null",
    "provider-open pfn-null=0xc0000135 pfn-prov=0xc0000135 sha256-prov=0xc0000135 sha256-alias=0xc0000135 enum-pfn=0x0:1:Minwine\\u0020Probe\\u0020Provider enum-sha256=0x0:2:Microsoft\\u0020Primitive\\u0020Provider:Minwine\\u0020Probe\\u0020Provider",
    "provider-unregister first=0x0 ctx-providers-after=0x0:1:Microsoft\\u0020Primitive\\u0020Provider ctx-sha256-after=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll again=0xc0000225 null=0xc000000d unknown=0xc0000225 alias=0xc0000225 query-after=0xc0000225:384",
    "provider-digest cfg-restored=yes prov-restored=yes",
    "begin-child ",
    "child-setup ctx=0x0 fn=0x0 fn2=0x0 prop=0xc0000225 prov=0x0 fn-prov=0x0",
    "child-child start=0",
    "child-view contexts=0x0:3:Default,MinwineProbe39,SSL functions=0x0:2:SHA384,SHA256 prop=0xc0000225 fn-providers=0x0:1:Minwine\\u0020Probe\\u0020Provider registered=0x0:10:Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Key\\u0020Protection\\u0020Provider,Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider,Microsoft\\u0020Primitive\\u0020Provider,Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider,Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider,Minwine\\u0020Probe\\u0020Provider resolve=0x0:2:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "child-child-exit 0",
    "child-after-remove st=0x0",
    "child-child start=0",
    "child-view contexts=0x0:3:Default,MinwineProbe39,SSL functions=0x0:1:SHA256 prop=0xc0000225 fn-providers=0x0:1:Minwine\\u0020Probe\\u0020Provider registered=0x0:10:Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Key\\u0020Protection\\u0020Provider,Microsoft\\u0020Passport\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Platform\\u0020Crypto\\u0020Provider,Microsoft\\u0020Primitive\\u0020Provider,Microsoft\\u0020Smart\\u0020Card\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020Software\\u0020Key\\u0020Storage\\u0020Provider,Microsoft\\u0020SSL\\u0020Protocol\\u0020Provider,Windows\\u0020Client\\u0020Key\\u0020Protection\\u0020Provider,Minwine\\u0020Probe\\u0020Provider resolve=0x0:2:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll",
    "child-child-exit 0",
    "child-digest cfg-restored=yes prov-restored=yes",
    "begin-notify ",
    "notify-register first=0x0 event=Event:access=0x1f0003:attributes=0x0:event-type=1:state=0:flags=0x0 second=0x0 event2=Event:access=0x1f0003:attributes=0x0:event-type=1:state=0:flags=0x0 distinct=yes null=0xc000000d handles-added=2",
    "notify-initial e1=timeout",
    "notify-create-context st=0x0 e1=signaled e2=signaled e1-again=timeout e1-now=Event:access=0x1f0003:attributes=0x0:event-type=1:state=0:flags=0x0",
    "notify-registry-write open=0 set=0 e1=timeout delete=0 e1-delete=timeout",
    "notify-register-provider st=0x0 e1=signaled unregister=0x0 e1-unregister=signaled",
    "notify-child start=0",
    "child-change create=0x0 delete=0x0",
    "notify-child-exit 0",
    "notify-child-change e1=signaled",
    "notify-unrelated-write create=0 e1=timeout delete=0",
    "notify-configure st=0x0 e1=signaled",
    "notify-unregister first=0x0 handles-removed=0 e1-after=type?:handle-info-err=6 change=0x0 e2=signaled e1=err:6 again=0xc0000008 null=0xc000000d own-event=0x0 own-after=type?:handle-info-err=6 second=0x0 handles-end=1",
    "notify-close close-e1=6 close-e2=6",
    "notify-digest cfg-restored=yes prov-restored=yes",
    "begin-concurrent ",
    "concurrent-result finished=yes writer-ok=600 writer-not-found=0 writer-other=0 writer-exc=0 reader-ok=600 reader-not-found=0 reader-other=0 reader-exc=0 saw-1=269 saw-2=331 saw-0=0 final=0x0:1:SHA256",
    "begin-props ",
    "props-alg-Composite-ML-DSA open=0x0 AlgorithmName=str:Composite-ML-DSA\\u0000:q=34 KeyLength=st:0xc00000bb KeyStrength=st:0xc00000bb BlockLength=st:0xc00000bb SignatureLength=st:0xc00000bb PaddingSchemes=st:0xc00000bb ECCCurveName=st:0xc00000bb ECCParameters=st:0xc00000bb DHParameters=st:0xc00000bb DSAParameters=st:0xc00000bb ParameterSetName=st:0xc00000bb KEMSharedSecretLength=st:0xc00000bb KEMCiphertextLength=st:0xc00000bb PublicKeyLength=st:0xc00000bb PrimitiveType=5:q=4 ObjectLength=st:0xc00000bb KeyObjectLength=st:0xc00000bb KeyLengths=st:0xc00000bb HashDigestLength=st:0xc00000bb ChainingMode=st:0xc00000bb IV=st:0xc00000bb MessageBlockLength=st:0xc00000bb IsIfxTpmWeakKey=st:0xc00000bb SecretAgreementParam=st:0xc00000bb ParameterSetNameList=len:216:040000000000000020878177f67f000040878177f67f00006a878177f67f000094878177f67f0000be878177f67f0000340034002d00450043004400530041002d0050003200350036002d005300480041003200350036000000360035002d00450043004400530041002d0050003200350036002d005300480041003500310032000000360035002d00450043004400530041002d0050003300380034002d005300480041003500310032000000380037002d00450043004400530041002d0050003300380034002d005300480041003500310032000000:q=216 ECCCurveNameList=st:0xc00000bb ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc00000bb EffectiveKeyLength=st:0xc00000bb HashBlockLength=st:0xc00000bb AuthTagLength=st:0xc00000bb",
    "props-pending-Composite-ML-DSA gen=0x0 AlgorithmName=str:Composite-ML-DSA\\u0000:q=34 KeyLength=st:0xc0000008 KeyStrength=st:0xc0000008 BlockLength=st:0xc0000008 SignatureLength=st:0xc0000008 PaddingSchemes=st:0xc0000008 ECCCurveName=st:0xc0000008 ECCParameters=st:0xc0000008 DHParameters=st:0xc0000008 DSAParameters=st:0xc0000008 ParameterSetName=st:0xc0000008 KEMSharedSecretLength=st:0xc0000008 KEMCiphertextLength=st:0xc0000008 PublicKeyLength=st:0xc0000008 PrimitiveType=5:q=4 ObjectLength=st:0xc0000008 KeyObjectLength=st:0xc0000008 KeyLengths=st:0xc0000008 HashDigestLength=st:0xc0000008 ChainingMode=st:0xc0000008 IV=st:0xc0000008 MessageBlockLength=st:0xc0000008 IsIfxTpmWeakKey=st:0xc0000008 SecretAgreementParam=st:0xc0000008 ParameterSetNameList=st:0xc0000008 ECCCurveNameList=st:0xc0000008 ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc0000008 EffectiveKeyLength=st:0xc0000008 HashBlockLength=st:0xc0000008 AuthTagLength=st:0xc0000008",
    "props-alg-Composite-ML-KEM open=0x0 AlgorithmName=str:Composite-ML-KEM\\u0000:q=34 KeyLength=st:0xc00000bb KeyStrength=st:0xc00000bb BlockLength=st:0xc00000bb SignatureLength=st:0xc00000bb PaddingSchemes=st:0xc00000bb ECCCurveName=st:0xc00000bb ECCParameters=st:0xc00000bb DHParameters=st:0xc00000bb DSAParameters=st:0xc00000bb ParameterSetName=st:0xc00000bb KEMSharedSecretLength=32:q=4 KEMCiphertextLength=st:0xc00000bb PublicKeyLength=st:0xc00000bb PrimitiveType=8:q=4 ObjectLength=st:0xc00000bb KeyObjectLength=st:0xc00000bb KeyLengths=st:0xc00000bb HashDigestLength=st:0xc00000bb ChainingMode=st:0xc00000bb IV=st:0xc00000bb MessageBlockLength=st:0xc00000bb IsIfxTpmWeakKey=st:0xc00000bb SecretAgreementParam=st:0xc00000bb ParameterSetNameList=st:0xc00000bb ECCCurveNameList=st:0xc00000bb ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc00000bb EffectiveKeyLength=st:0xc00000bb HashBlockLength=st:0xc00000bb AuthTagLength=st:0xc00000bb",
    "props-pending-Composite-ML-KEM gen=0x0 AlgorithmName=str:Composite-ML-KEM\\u0000:q=34 KeyLength=st:0xc0000008 KeyStrength=st:0xc0000008 BlockLength=st:0xc0000008 SignatureLength=st:0xc0000008 PaddingSchemes=st:0xc0000008 ECCCurveName=st:0xc0000008 ECCParameters=st:0xc0000008 DHParameters=st:0xc0000008 DSAParameters=st:0xc0000008 ParameterSetName=st:0xc0000008 KEMSharedSecretLength=32:q=4 KEMCiphertextLength=st:0xc0000008 PublicKeyLength=st:0xc0000008 PrimitiveType=8:q=4 ObjectLength=st:0xc0000008 KeyObjectLength=st:0xc0000008 KeyLengths=st:0xc0000008 HashDigestLength=st:0xc0000008 ChainingMode=st:0xc0000008 IV=st:0xc0000008 MessageBlockLength=st:0xc0000008 IsIfxTpmWeakKey=st:0xc0000008 SecretAgreementParam=st:0xc0000008 ParameterSetNameList=st:0xc0000008 ECCCurveNameList=st:0xc0000008 ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc0000008 EffectiveKeyLength=st:0xc0000008 HashBlockLength=st:0xc0000008 AuthTagLength=st:0xc0000008",
    "props-key-cmldsa-44 gen=0x0 pset=0x0 fin=0x0 AlgorithmName=str:Composite-ML-DSA\\u0000:q=34 KeyLength=st:0xc00000bb KeyStrength=st:0xc00000bb BlockLength=st:0xc00000bb SignatureLength=2492:q=4 PaddingSchemes=st:0xc00000bb ECCCurveName=st:0xc00000bb ECCParameters=st:0xc00000bb DHParameters=st:0xc00000bb DSAParameters=st:0xc00000bb ParameterSetName=str:44-ECDSA-P256-SHA256\\u0000:q=42 KEMSharedSecretLength=st:0xc00000bb KEMCiphertextLength=st:0xc00000bb PublicKeyLength=11016:q=4 PrimitiveType=5:q=4 ObjectLength=st:0xc00000bb KeyObjectLength=st:0xc00000bb KeyLengths=st:0xc00000bb HashDigestLength=st:0xc00000bb ChainingMode=st:0xc00000bb IV=st:0xc00000bb MessageBlockLength=st:0xc00000bb IsIfxTpmWeakKey=st:0xc00000bb SecretAgreementParam=st:0xc00000bb ParameterSetNameList=st:0xc00000bb ECCCurveNameList=st:0xc00000bb ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc00000bb EffectiveKeyLength=st:0xc00000bb HashBlockLength=st:0xc00000bb AuthTagLength=st:0xc00000bb",
    "props-set-cmldsa-44 ParameterSetName=0xc0000008 KeyLength=0xc0000008 ChainingMode=0xc0000008 ECCCurveName=0xc0000008",
    "props-key-cmldsa-87 gen=0x0 pset=0x0 fin=0x0 AlgorithmName=str:Composite-ML-DSA\\u0000:q=34 KeyLength=st:0xc00000bb KeyStrength=st:0xc00000bb BlockLength=st:0xc00000bb SignatureLength=4731:q=4 PaddingSchemes=st:0xc00000bb ECCCurveName=st:0xc00000bb ECCParameters=st:0xc00000bb DHParameters=st:0xc00000bb DSAParameters=st:0xc00000bb ParameterSetName=str:87-ECDSA-P384-SHA512\\u0000:q=42 KEMSharedSecretLength=st:0xc00000bb KEMCiphertextLength=st:0xc00000bb PublicKeyLength=21512:q=4 PrimitiveType=5:q=4 ObjectLength=st:0xc00000bb KeyObjectLength=st:0xc00000bb KeyLengths=st:0xc00000bb HashDigestLength=st:0xc00000bb ChainingMode=st:0xc00000bb IV=st:0xc00000bb MessageBlockLength=st:0xc00000bb IsIfxTpmWeakKey=st:0xc00000bb SecretAgreementParam=st:0xc00000bb ParameterSetNameList=st:0xc00000bb ECCCurveNameList=st:0xc00000bb ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc00000bb EffectiveKeyLength=st:0xc00000bb HashBlockLength=st:0xc00000bb AuthTagLength=st:0xc00000bb",
    "props-set-cmldsa-87 ParameterSetName=0xc0000008 KeyLength=0xc0000008 ChainingMode=0xc0000008 ECCCurveName=0xc0000008",
    "props-key-cmlkem-768-x25519 gen=0x0 pset=0x0 fin=0x0 AlgorithmName=str:Composite-ML-KEM\\u0000:q=34 KeyLength=st:0xc00000bb KeyStrength=st:0xc00000bb BlockLength=st:0xc00000bb SignatureLength=st:0xc00000bb PaddingSchemes=st:0xc00000bb ECCCurveName=st:0xc00000bb ECCParameters=st:0xc00000bb DHParameters=st:0xc00000bb DSAParameters=st:0xc00000bb ParameterSetName=str:768-X25519\\u0000:q=22 KEMSharedSecretLength=32:q=4 KEMCiphertextLength=1120:q=4 PublicKeyLength=9728:q=4 PrimitiveType=8:q=4 ObjectLength=st:0xc00000bb KeyObjectLength=st:0xc00000bb KeyLengths=st:0xc00000bb HashDigestLength=st:0xc00000bb ChainingMode=st:0xc00000bb IV=st:0xc00000bb MessageBlockLength=st:0xc00000bb IsIfxTpmWeakKey=st:0xc00000bb SecretAgreementParam=st:0xc00000bb ParameterSetNameList=st:0xc00000bb ECCCurveNameList=st:0xc00000bb ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc00000bb EffectiveKeyLength=st:0xc00000bb HashBlockLength=st:0xc00000bb AuthTagLength=st:0xc00000bb",
    "props-set-cmlkem-768-x25519 ParameterSetName=0xc0000008 KeyLength=0xc00000bb ChainingMode=0xc00000bb ECCCurveName=0xc00000bb",
    "props-key-cmlkem-1024-p384 gen=0x0 pset=0x0 fin=0x0 AlgorithmName=str:Composite-ML-KEM\\u0000:q=34 KeyLength=st:0xc00000bb KeyStrength=st:0xc00000bb BlockLength=st:0xc00000bb SignatureLength=st:0xc00000bb PaddingSchemes=st:0xc00000bb ECCCurveName=st:0xc00000bb ECCParameters=st:0xc00000bb DHParameters=st:0xc00000bb DSAParameters=st:0xc00000bb ParameterSetName=str:1024-P384\\u0000:q=20 KEMSharedSecretLength=32:q=4 KEMCiphertextLength=1665:q=4 PublicKeyLength=13320:q=4 PrimitiveType=8:q=4 ObjectLength=st:0xc00000bb KeyObjectLength=st:0xc00000bb KeyLengths=st:0xc00000bb HashDigestLength=st:0xc00000bb ChainingMode=st:0xc00000bb IV=st:0xc00000bb MessageBlockLength=st:0xc00000bb IsIfxTpmWeakKey=st:0xc00000bb SecretAgreementParam=st:0xc00000bb ParameterSetNameList=st:0xc00000bb ECCCurveNameList=st:0xc00000bb ProviderHandle=cb:8:q=8 MultiObjectLength=st:0xc00000bb EffectiveKeyLength=st:0xc00000bb HashBlockLength=st:0xc00000bb AuthTagLength=st:0xc00000bb",
    "props-set-cmlkem-1024-p384 ParameterSetName=0xc0000008 KeyLength=0xc00000bb ChainingMode=0xc00000bb ECCCurveName=0xc00000bb",
    "begin-r2 ",
    "r2-prop-sizes 1:set=0x0:size=0x0/8:alloc=0x0/1/heap=384:own=0x0/1 2:set=0x0:size=0x0/8:alloc=0x0/2/heap=384:own=0x0/2 3:set=0x0:size=0x0/8:alloc=0x0/3/heap=384:own=0x0/3 4:set=0x0:size=0x0/8:alloc=0x0/4/heap=384:own=0x0/4 5:set=0x0:size=0x0/8:alloc=0x0/5/heap=384:own=0x0/5 8:set=0x0:size=0x0/8:alloc=0x0/8/heap=384:own=0x0/8 9:set=0x0:size=0x0/9:alloc=0x0/9/heap=384:own=0x0/9 10:set=0x0:size=0x0/10:alloc=0x0/10/heap=384:own=0x0/10 16:set=0x0:size=0x0/16:alloc=0x0/16/heap=384:own=0x0/16",
    "r2-fail-cb contexts-bad-table=0xc000000d/untouched:size=0xc000000d/untouched ctxcfg-unknown=0xc0000225/384:size=0xc0000225/untouched functions-unknown=0xc0000225/384:size=0xc0000225/untouched functions-if9=0xc000000d/untouched:size=0xc000000d/untouched fncfg-unknown=0xc0000225/384:size=0xc0000225/untouched fnprov-unknown=0xc0000225/384:size=0xc0000225/untouched prop-unknown=0xc0000225/384:size=0xc0000225/untouched resolve-unknown=0xc0000225/384:size=0xc0000225/untouched resolve-mode7=0xc000000d/untouched:size=0xc000000d/untouched reg-unknown=0xc0000225/384:size=0xc0000225/untouched",
    "r2-resolve-steps listed=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll with-provider=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll with-prop4=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll with-prop10=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll fn-exclusive=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll ctx-exclusive=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll props-removed=0x0:1:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll provider-removed=0xc0000225 listed-lowercase=0xc0000225 lowercase-prop=0xc0000225",
    "r2-resolve-props st=0xc0000225 cb=384 ptr=null",
    "r2-resolve-aes st=0x0 cb=280 ptr=set heap=384 words=0100000000000200.@16.@24.0100000000000000.@80.@88.0100000053000000.@152.@216.0000000000000000.4100450053000000.4d00690063007200.6f0073006f006600.7400200050007200.69006d0069007400.6900760065002000.500072006f007600.6900640065007200.0000000000000000.@160.@184.0400000000000000.@208.4b00650079004c00.65006e0067007400.6800000000000000.8000000000000000.@232.0100000000000000.6200630072007900.7000740070007200.69006d0069007400.6900760065007300.2e0064006c006c00.0000000000000000",
    "r2-resolve-aes-refs count=1 array=@16",
    "r2-resolve-aes-ref0 at=@24 if=0x1 fn=@80:AES prov=@88:Microsoft\\u0020Primitive\\u0020Provider props=1 props-array=@152 prop=@160:KeyLength:4:@208:80000000 um=@216:@232:bcryptprimitives.dll:0x1 km=null",
    "r2-configure-fn-null exclusive=0x0 null=0x0 then=0xc0000225 null-absent-fn=0xc0000225 then-absent=0xc0000225",
    "registry-r2-ctx-key (root) subkeys=1 values=1 sddl=O:BAG:S-1-5-21-x-513D:AI(A;OICIID;CCDCLCSWRPWPSDRC;;;CY)(A;OICIIOID;SDGXGWGR;;;CY)(A;OICIID;RC;;;OW)(A;ID;KR;;;BU)(A;CIIOID;GR;;;BU)(A;ID;KA;;;BA)(A;CIIOID;GA;;;BA)(A;ID;KA;;;SY)(A;CIIOID;GA;;;SY)",
    "registry-r2-ctx-value (root) name=Flags type=4 len=4 data=01000000",
    "registry-r2-ctx-key 00000002 subkeys=0 values=1",
    "registry-r2-ctx-value 00000002 name=Functions type=7 len=16 data=sha256\\u0000\\u0000",
    "r2-open-bare-no-tables register=0x0 named=0xc0000139 add-top=0x0 unnamed=0x0 remove=0x0 unregister=0x0",
    "r2-open-full-no-tables register=0x0 named=0xc0000139 add-top=0x0 unnamed=0x0 remove=0x0 unregister=0x0",
    "r2-open-full-absent register=0x0 named=0xc0000135 add-top=0x0 unnamed=0x0 remove=0x0 unregister=0x0",
    "r2-digest cfg-restored=yes prov-restored=yes",
    "begin-precedence ",
    "precedence-before providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider",
    "precedence-add register=0x0 add-top=0x0 providers=0x0:2:Minwine\\u0020Probe\\u0020Provider,Microsoft\\u0020Primitive\\u0020Provider resolve-first=0x0:1:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll open-null=0x0 open-ms=0x0 open-prov=0xc0000135 enum=0x0:2:Minwine\\u0020Probe\\u0020Provider:Microsoft\\u0020Primitive\\u0020Provider",
    "precedence-child start=0",
    "child-open sha256=0x0 sha256-ms=0x0 sha256-prov=0xc0000135 enum-sha256=0x0:2:Minwine\\u0020Probe\\u0020Provider:Microsoft\\u0020Primitive\\u0020Provider resolve=0x0:1:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll",
    "precedence-child-exit 0",
    "precedence-remove remove=0x0 providers=0x0:1:Microsoft\\u0020Primitive\\u0020Provider unregister=0x0 default-restored=yes open-after=0x0",
    "precedence-bottom add=0x0 resolve=0x0:2:SHA256/Microsoft\\u0020Primitive\\u0020Provider/bcryptprimitives.dll:SHA256/Minwine\\u0020Probe\\u0020Provider/minwine_probe_absent.dll remove=0x0 unregister=0x0 default-restored=yes",
    "begin-cleanup ",
    "cleanup-sweep default-flags=0x0 default-sha256-prov=0xc0000225 default-sha256-prov2=0xc0000225 default-pfn-prov=0xc0000225 default-pcipher-prov=0xc0000225 default-pfn-prov2=0xc0000225 default-pcipher-prov2=0xc0000225 default-pfn=0xc0000225 default-pcipher=0xc0000225 ctx=0xc0000225 ctx2=0xc0000225 ctx3=0xc0000225 prov=0xc0000225 prov2=0xc0000225",
    "cleanup-digest cfg-restored=yes prov-restored=yes restored=yes",
    "begin-audit ",
    "audit-set null=0xc0000061",
    "audit-ops-before open-aes=0x0 gen-key=0x0 destroy-key=0x0 close=0x0 open-rsa=0x0 gen-pair=0x0 fin=0x0 destroy-pair=0x0 random=0x0 open-sha256=0x0 stubs=-",
    "audit-set-table st=0xc0000061",
    "audit-ops-with-table open-aes=0x0 gen-key=0x0 destroy-key=0x0 close=0x0 open-rsa=0x0 gen-pair=0x0 fin=0x0 destroy-pair=0x0 random=0x0 open-sha256=0x0 stubs=-",
    "audit-set-null-again st=0xc0000061",
    "audit-ops-after-null open-aes=0x0 gen-key=0x0 destroy-key=0x0 close=0x0 open-rsa=0x0 gen-pair=0x0 fin=0x0 destroy-pair=0x0 random=0x0 open-sha256=0x0 stubs=-",
    "begin-hazard ",
    "hazard-pointers enum-pcb=exc:0xc0000005 enum-pp=exc:0xc0000005 query-name=0xc0000023 resolve-ctx=0xc0000023 query-reg-name=exc:0xc0000005 create-name=exc:0xc0000005 create-config=exc:0xc0000005 register-reg=0xc0000005 notify-out=exc:0xc0000005 unnotify-garbage=0xc0000008",
    "hazard-sweep default-flags=0x0 default-sha256-prov=0xc0000225 default-sha256-prov2=0xc0000225 default-pfn-prov=0xc0000225 default-pcipher-prov=0xc0000225 default-pfn-prov2=0xc0000225 default-pcipher-prov2=0xc0000225 default-pfn=0xc0000225 default-pcipher=0xc0000225 ctx=0xc0000225 ctx2=0xc0000225 ctx3=0xc0000225 prov=0xc0000225 prov2=0xc0000225",
};
// END r2
#define NR2 (sizeof R2 / sizeof R2[0])

// ------------------------------------------------------------ the comparison rules

/// Lines not compared, by key prefix (a registry line's key is its tag and
/// path), with the reason.
static const char *const SKIPPED[][2] = {
    {"missing ", "which functions the system lacks"},
    {"registry-prov-key Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM", "the runner image's Azure HSM provider (D639 item 2)"},
    {"registry-prov-value Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM", "the runner image's Azure HSM provider (D639 item 2)"},
    {"registered-prov-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM", "the runner image's Azure HSM provider (D639 item 2)"},
    {"registered-reg-Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM", "the runner image's Azure HSM provider (D639 item 2)"},
    {"registered-list-", "the list counts the Azure HSM provider (D639 item 2)"},
    {"registry-policy-", "the runner's Schannel cipher-suite policy (D639 item 3)"},
    {"enum-fn-Default-0x10002-", "the suites the Schannel policy lists (D639 item 3)"},
    {"enum-fn-SSL-0x10002-", "the suites the Schannel policy lists (D639 item 3)"},
};

/// Fields not compared: (line key, field, reason).
static const char *const MASKED[][3] = {
    {"registry-cryptography", "subkeys", "keys minwine does not seed (D631 item 2)"},
    {"registry-digest", "cfg", "the trees hold the Azure HSM provider and the policy (D639 items 2 and 3)"},
    {"registry-digest", "prov", "the trees hold the Azure HSM provider (D639 item 2)"},
    {"registry-prov-key (root)", "subkeys", "the Azure HSM provider (D639 item 2)"},
    {"registry-cfg-value Local/Default/00010001/KEY_STORAGE name=Providers", "len", "the Azure HSM provider (D639 item 2)"},
    {"registry-cfg-value Local/Default/00010001/KEY_STORAGE name=Providers", "data", "the Azure HSM provider (D639 item 2)"},
    {"enum-fn-Default-0x10001-KEY_STORAGE", "providers", "the Azure HSM provider (D639 item 2)"},
    {"resolve-if-ksp-all", "r", "the Azure HSM provider (D639 item 2)"},
    {"provider-listed", "providers", "the Azure HSM provider; registration order (D638 item 4)"},
    {"child-view", "registered", "the Azure HSM provider; registration order (D638 item 4)"},
    {"enum-ctx-Default-0x10002", "functions", "the Schannel policy (D639 item 3)"},
    {"enum-ctx-SSL-0x10002", "functions", "the Schannel policy (D639 item 3)"},
    {"fn-interfaces", "0x10002", "the Schannel policy (D639 item 3)"},
    {"ctx-listed", "contexts", "the creating process's order (D635 item 3)"},
    {"fn-resolve", "sha256", "r1's and r2's unreproduced resolution status (D639 item 3)"},
    {"notify-register", "handles-added", "the watcher thread's handles (D639 item 4)"},
    {"notify-unregister", "handles-removed", "the watcher thread's handles (D639 item 4)"},
    {"notify-unregister", "handles-end", "the watcher thread's handles (D639 item 4)"},
    {"notify-registry-write", "e1", "a direct registry write signals under minwine (D639 item 4)"},
    {"notify-registry-write", "e1-delete", "a direct registry write signals under minwine (D639 item 4)"},
    {"concurrent-result", "saw-1", "the run's interleaving"},
    {"concurrent-result", "saw-2", "the run's interleaving"},
    {"props-alg-Composite-ML-DSA", "ParameterSetNameList", "pointers in the value; minwine lacks it (Task 38)"},
    {"r2-open-bare-no-tables", "named", "version.dll is not in minwine's system directory"},
    {"r2-open-full-no-tables", "named", "version.dll is not in minwine's system directory"},
    {"hazard-pointers", "query-name", "26100 checks the buffer before a bad name pointer"},
    {"hazard-pointers", "resolve-ctx", "26100 checks the buffer before a bad name pointer"},
    {"hazard-pointers", "register-reg", "26100 returns the fault as a status"},
};

// ------------------------------------------------------------ output

static void real_out_n(const char *s, unsigned n) {
    DWORD w;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, n, &w, 0);
}

static void real_out(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    real_out_n(s, n);
}

static unsigned failures, fam_failures;
static const char *fx_fam = "load";
static unsigned char seen[NR2], skip_row[NR2];
static unsigned hint;
static int passthrough;  // "--child <mode>": the probe's lines go out as they are
static int got_azure;    // the printed lines are inside the Azure HSM provider's

static unsigned zlen(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static unsigned tok_len(const char *s) {
    unsigned n = 0;
    while (s[n] && s[n] != ' ')
        n++;
    return n;
}

static int mem_eq(const char *a, const char *b, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

static int starts(const char *s, const char *p) {
    while (*p)
        if (*s++ != *p++)
            return 0;
    return 1;
}

static int fx_same(const char *a, unsigned an, const char *b) {
    return zlen(b) == an && mem_eq(a, b, an);
}

/// A line's key: its first token; a registry dump line's tag and path, and
/// a value's name.
static unsigned key_len(const char *s) {
    unsigned n = tok_len(s);
    if (!starts(s, "registry-") || starts(s, "registry-cryptography") || starts(s, "registry-digest") ||
        starts(s, "registry-write"))
        return n;
    int value = n >= 6 && mem_eq(s + n - 6, "-value", 6);
    if (s[n])
        n += 1 + tok_len(s + n + 1);
    if (value && s[n])
        n += 1 + tok_len(s + n + 1);
    return n;
}

static void fail(const char *key, unsigned kn, const char *field, unsigned fn, const char *got, unsigned gn,
                 const char *want, unsigned wn) {
    failures++;
    fam_failures++;
    real_out("FAIL ");
    real_out(fx_fam);
    real_out(" ");
    real_out_n(key, kn);
    real_out(" ");
    real_out_n(field, fn);
    real_out(" got ");
    real_out_n(got, gn > 200 ? 200 : gn);
    real_out(" want ");
    real_out_n(want, wn > 200 ? 200 : wn);
    real_out("\n");
}

static int skipped(const char *key, unsigned kn) {
    for (unsigned i = 0; i < N(SKIPPED); i++) {
        unsigned pn = zlen(SKIPPED[i][0]);
        if (pn <= kn + 1 && mem_eq(key, SKIPPED[i][0], pn > kn ? kn : pn) &&
            (pn <= kn || SKIPPED[i][0][pn - 1] == ' '))
            return 1;
    }
    return 0;
}

static int masked(const char *key, unsigned kn, const char *field, unsigned fn) {
    for (unsigned i = 0; i < N(MASKED); i++)
        if (fx_same(key, kn, MASKED[i][0]) && fx_same(field, fn, MASKED[i][1]))
            return 1;
    return 0;
}

/// Is the line inside the Azure HSM provider's lines of the registered
/// family? Its "registered-reg-0x..." structure lines follow its own
/// "registered-reg-<provider>-<interface>" line.
static int azure_block(int *state, const char *key, unsigned kn) {
    if (starts(key, "registered-reg-0x"))
        return *state;
    *state = starts(key, "registered-reg-Microsoft\\u0020Azure") || starts(key, "registered-prov-Microsoft\\u0020Azure");
    (void)kn;
    return *state;
}

/// Mark R2's rows nobody compares.
static void mark_rows(void) {
    int state = 0;
    for (unsigned i = 0; i < NR2; i++) {
        unsigned kn = key_len(R2[i]);
        int azure = azure_block(&state, R2[i], kn);
        skip_row[i] = (unsigned char)(azure || skipped(R2[i], kn));
    }
}

/// The row whose key is `key`, searched from the last match on.
static int find_row(const char *key, unsigned kn) {
    for (unsigned j = 0; j < NR2; j++) {
        unsigned i = (hint + j) % NR2;
        if (skip_row[i])
            continue;
        const char *r = R2[i];
        if (key_len(r) == kn && mem_eq(r, key, kn)) {
            hint = i + 1;
            return (int)i;
        }
    }
    return -1;
}

/// Text read as a word (four UTF-16 units, the last two 0) is a number below
/// 2^32, which the probe prints as "ext" when it happens to be the address of
/// mapped memory: `6500720000000000` ("er") is 0x720065.
static int ext_or_text(const char *g, unsigned gn, const char *w, unsigned wn) {
    return gn == 3 && mem_eq(g, "ext", 3) && wn == 16 && mem_eq(w + 8, "00000000", 8);
}

/// words=: the same number of words, the same pointers.
static int same_words(const char *g, unsigned gn, const char *w, unsigned wn) {
    unsigned gi = 0, wi = 0;
    for (;;) {
        unsigned ga = gi, wa = wi;
        while (gi < gn && g[gi] != '.')
            gi++;
        while (wi < wn && w[wi] != '.')
            wi++;
        int gp = g[ga] == '@', wp = w[wa] == '@';
        if (gp != wp || (gp && (gi - ga != wi - wa || !mem_eq(g + ga, w + wa, gi - ga))))
            return 0;
        if (!gp && gi - ga != wi - wa && !ext_or_text(g + ga, gi - ga, w + wa, wi - wa))
            return 0;
        if (gi >= gn || wi >= wn)
            return gi >= gn && wi >= wn;
        gi++;
        wi++;
    }
}

/// Compare a printed line (without "observe ") with r2's line of its key.
static void compare(const char *got) {
    unsigned kn = key_len(got);
    int azure = azure_block(&got_azure, got, kn);
    if (azure || skipped(got, kn))
        return;
    int i = find_row(got, kn);
    if (i < 0) {
        unsigned rest = zlen(got + kn);
        fail(got, kn, "line", 4, rest ? got + kn + 1 : "-", rest ? rest - 1 : 1, "-", 1);
        return;
    }
    seen[i] = 1;
    const char *want = R2[i];
    const char *g = got + kn, *w = want + kn;
    for (;;) {
        while (*g == ' ')
            g++;
        while (*w == ' ')
            w++;
        if (!*g && !*w)
            return;
        unsigned gn = tok_len(g), wn = tok_len(w);
        unsigned gf = 0, wf = 0;
        while (gf < gn && g[gf] != '=')
            gf++;
        while (wf < wn && w[wf] != '=')
            wf++;
        if (*w && (fx_same(w, wf, "sddl") || masked(got, kn, w, wf) || fx_same(w, wf, "same-layout"))) {
            if (*g && gf == wf && mem_eq(g, w, wf))
                g += gn;
            w += wn;
            continue;
        }
        if (!*g || !*w || gf != wf || !mem_eq(g, w, wf)) {
            fail(got, kn, *w ? w : "end", *w ? wf : 3, *g ? g : "-", *g ? gn : 1, *w ? w : "-", *w ? wn : 1);
            return;
        }
        const char *gv = g + gf + (gf < gn), *wv = w + wf + (wf < wn);
        unsigned gvn = gn - gf - (gf < gn), wvn = wn - wf - (wf < wn);
        int eq;
        if (fx_same(w, wf, "words"))
            eq = same_words(gv, gvn, wv, wvn);
        else if (fx_same(w, wf, "wrote"))
            eq = (gvn == 1 && gv[0] == '0') == (wvn == 1 && wv[0] == '0');
        else
            eq = gvn == wvn && mem_eq(gv, wv, gvn);
        if (!eq)
            fail(got, kn, w, wf, gv, gvn, wv, wvn);
        g += gn;
        w += wn;
    }
}

static char lbuf[1 << 16];
static unsigned lnum;

static BOOL WINAPI fx_write(HANDLE h, LPCVOID p, DWORD n, LPDWORD w, LPOVERLAPPED o) {
    if (passthrough)
        return WriteFile(h, p, n, w, o);
    const char *s = p;
    for (DWORD i = 0; i < n; i++) {
        if (s[i] != '\n') {
            if (lnum + 1 < sizeof lbuf)
                lbuf[lnum++] = s[i];
            continue;
        }
        lbuf[lnum] = 0;
        if (lnum > 8 && starts(lbuf, "observe "))
            compare(lbuf + 8);
        lnum = 0;
    }
    if (w)
        *w = n;
    return TRUE;
}

/// After family `name`: every R2 row of it was printed.
static void family_done(const char *name) {
    int in = 0;
    for (unsigned i = 0; i < NR2; i++) {
        const char *r = R2[i];
        unsigned kn = tok_len(r);
        if (starts(r, "begin-")) {
            in = fx_same(r + 6, kn - 6, name);
            continue;
        }
        if (!in || seen[i] || skip_row[i])
            continue;
        unsigned k = key_len(r);
        fail(r, k, "missing", 7, "-", 1, r + k + (r[k] ? 1 : 0), tok_len(r + k + (r[k] ? 1 : 0)));
    }
    if (!fam_failures) {
        real_out(name);
        real_out(": ok\n");
    }
}

static void hint_family(const char *name) {
    for (unsigned i = 0; i < NR2; i++)
        if (starts(R2[i], "begin-") && fx_same(R2[i] + 6, tok_len(R2[i]) - 6, name)) {
            hint = i;
            return;
        }
}

// ------------------------------------------------------------ the run

static const struct {
    const char *name;
    void (*fn)(void);
} FAMILIES[] = {
    {"exports", fam_exports},     {"registry", fam_registry}, {"enum", fam_enum},       {"resolve", fam_resolve},
    {"registered", fam_registered}, {"iface", fam_iface},     {"ifcall", fam_ifcall},   {"ctx", fam_ctx},
    {"fn", fam_fn},               {"provider", fam_provider}, {"child", fam_child},     {"notify", fam_notify},
    {"concurrent", fam_concurrent}, {"props", fam_props},     {"r2", fam_r2},           {"precedence", fam_precedence},
    {"cleanup", fam_cleanup},     {"audit", fam_audit},       {"hazard", fam_hazard},
};

void entry(void) {
    int at = arg_at("--child");
    if (at) {
        passthrough = 1;
        child_entry(at);
    }
    for (unsigned i = 0; i < N(SKIPPED); i++) {
        real_out("skip ");
        real_out(SKIPPED[i][0]);
        real_out(": ");
        real_out(SKIPPED[i][1]);
        real_out("\n");
    }
    for (unsigned i = 0; i < N(MASKED); i++) {
        real_out("mask ");
        real_out(MASKED[i][0]);
        real_out(" ");
        real_out(MASKED[i][1]);
        real_out(": ");
        real_out(MASKED[i][2]);
        real_out("\n");
    }
    mark_rows();
    fx_fam = "load";
    fam_failures = 0;
    load_all();
    for (unsigned i = 0; i < NR2 && !starts(R2[i], "begin-"); i++)
        if (!seen[i] && !skip_row[i])
            fail(R2[i], key_len(R2[i]), "missing", 7, "-", 1, "-", 1);
    if (!fam_failures)
        real_out("load: ok\n");
    int ended = 1;
    for (unsigned f = 0; ended && f < N(FAMILIES); f++) {
        fx_fam = FAMILIES[f].name;
        fam_failures = 0;
        hint_family(FAMILIES[f].name);
        ended = fam(FAMILIES[f].name, FAMILIES[f].fn);
        family_done(FAMILIES[f].name);
    }
    if (!ended)
        fail("run", 3, "family-timeout", 14, "-", 1, "-", 1);
    real_out(failures ? "m9 bcrypt config: fail\n" : "m9 bcrypt config: pass\n");
    ExitProcess(failures > 255 ? 255 : (UINT)failures);
}
