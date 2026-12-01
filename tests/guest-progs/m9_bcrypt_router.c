// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 39 slices 3d and 3f (D641 to D647): bcrypt.dll's router for
// third-party CNG providers, checked by the program itself against Windows
// 11 24H2's answers in native run r4 of m9_bcrypt_router_probe (GitHub run
// 46761946949, windows-2025, Windows Server 2025 10.0.26100, built from
// 413b8dc; docs/m9-evidence/task39-bcrypt-router-r4-windows/
// m9_bcrypt_router_probe/; D647; runs r1 to r3 settled the earlier points,
// D643 to D645). Wine has no router for third-party providers, so there is
// no golden (D49, D645 item 9).
//
// The program compiles the probe itself (m9_bcrypt_router_probe.c, included
// below with its entry renamed probe_entry). Run with no argument, it starts
// itself as "<this program>" --probe, with stdout and stderr on one pipe,
// reads every line the child prints and compares them, in order, with r4's
// lines (R4 below, every line of r4's stdout, copied verbatim by the sed
// line; crates/cng's test the_router_case_embeds_r4 keeps the copy equal to
// the evidence). "--probe" runs the probe's entry unchanged; the probe
// starts this program again as "--child <family>" for each provider
// family, which runs the probe's entry too (its child mode). The probe
// undoes every change it makes (its cleanup family deletes the provider's
// copy in the system directory and compares the configuration's digests
// with the run's start), so the case can run natively
// (m9-inherit-windows, the DLL m9_bcrypt_testprov next to the exe).
//
// Fields not compared exactly, with the reason the program prints at its
// start ("mask <key>: <reason>"):
// - time-rank= of the provorder-key lines: 26100's registry gives the keys
//   one registration writes one last-write time, minwine's gives each key
//   its own, so the ranks within a registration differ; the order of the
//   registrations, which BCryptEnumProviders follows (D647 item 6), is
//   compared exactly in every providers= line.
// Every other line and field, the provider's DllMain records included, is
// compared exactly.
//
// A difference prints "observe mismatch line=<n> want=<r4's line>
// got=<the child's line>" (n is r4's line number, or "-" for a line the
// child printed past r4's end; a missing line is "-"), at most 20, then
// "m9 bcrypt router: fail <count>" and exit 1; a child that exits other
// than 0 is one more difference ("observe mismatch child-exit=<code>",
// decimal). Otherwise "m9 bcrypt router: pass" and exit 0. On a pass no
// status, address, pid or host path is printed.
//
// Native run: gh workflow run m9-inherit-windows.yml --ref master
// -f programs=m9_bcrypt_router -f dlls=m9_bcrypt_testprov -f runner=windows-2025

#define entry probe_entry
#include "m9_bcrypt_router_probe.c"
#undef entry

// ------------------------------------------------------------ r4's lines

// The rows between BEGIN and END are generated; never edit them by hand.
// Regenerate them with (r4's stdout as the input file):
//   sed -e 's/\r$//' -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/^/    "/' -e 's/$/",/'
// (crates/cng's test the_router_case_embeds_r4 checks them).
// BEGIN r4
static const char *const R4[] = {
    "m9 bcrypt router probe: start",
    "observe load-modules bcrypt=set error=0 advapi32=set",
    "observe begin-setup ",
    "observe setup-dll exists=yes loaded=no",
    "observe setup-sweep fnprov-removed=0 fn-removed=0 unregistered=0",
    "observe setup-copy st=ok exists=yes",
    "observe setup-digest taken=yes",
    "observe setup-register-prov st=0x0",
    "observe setup-register-v1 st=0x0",
    "observe setup-register-v0 st=0x0",
    "observe setup-register-fail st=0x0",
    "observe setup-register-notable st=0x0",
    "observe setup-register-nulltable st=0x0",
    "observe setup-register-noprops st=0x0",
    "observe setup-enum algorithms=0x0:19 toy=yes providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps default=0xc0000225 loaded=no",
    "observe begin-image ",
    "observe image-register-bare st=0x0",
    "observe image-bare st=0x0 h=wrapped loaded=yes",
    "observe image-tp DllMain attach reserved=null",
    "observe image-tp GetHashInterface prov=Minwine Router Provider Image alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe image-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe image-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe image-close st=0x0 loaded=yes",
    "observe image-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe image-unregister-bare st=0x0 loaded=yes",
    "observe image-register-system-full st=0x0",
    "observe image-system-full st=0x0 h=wrapped loaded=yes",
    "observe image-tp GetHashInterface prov=Minwine Router Provider Image alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe image-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#2",
    "observe image-tp GetProperty h=#2 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe image-close st=0x0 loaded=yes",
    "observe image-tp CloseAlgorithmProvider h=#2 flags=0x0 -> 0x0",
    "observe image-unregister-system-full st=0x0 loaded=yes",
    "observe image-register-nodir-full st=0x0",
    "observe image-nodir-full st=0x0 h=wrapped loaded=yes",
    "observe image-tp GetHashInterface prov=Minwine Router Provider Image alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe image-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#3",
    "observe image-tp GetProperty h=#3 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe image-close st=0x0 loaded=yes",
    "observe image-tp CloseAlgorithmProvider h=#3 flags=0x0 -> 0x0",
    "observe image-unregister-nodir-full st=0x0 loaded=yes",
    "observe image-register-progdir-full st=0x0",
    "observe image-progdir-full st=0xc0000135 h=untouched loaded=yes",
    "observe image-unregister-progdir-full st=0x0 loaded=yes",
    "observe image-child-exit 0",
    "observe begin-hash ",
    "observe hash-open-exact st=0x0 h=wrapped loaded=yes",
    "observe hash-tp DllMain attach reserved=null",
    "observe hash-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe hash-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe hash-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-open-lowerprov st=0x0 h=wrapped loaded=yes",
    "observe hash-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe hash-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#2",
    "observe hash-tp GetProperty h=#2 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-open-loweralg st=0x0 h=wrapped loaded=yes",
    "observe hash-tp GetHashInterface prov=Minwine Router Provider alg=minwinetoyhash flags=0x0 -> 0x0 v=2.0",
    "observe hash-tp OpenAlgorithmProvider if=2 alg=minwinetoyhash flags=0x0 out=set -> 0x0 new=#3",
    "observe hash-tp GetProperty h=#3 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-open-hmac st=0x0 h=wrapped loaded=yes",
    "observe hash-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe hash-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x8 out=set -> 0x0 new=#4",
    "observe hash-tp GetProperty h=#4 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-open-reusable st=0x0 h=wrapped loaded=yes",
    "observe hash-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe hash-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x20 out=set -> 0x0 new=#5",
    "observe hash-tp GetProperty h=#5 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-open-multi st=0x0 h=wrapped loaded=yes",
    "observe hash-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe hash-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x40 out=set -> 0x0 new=#6",
    "observe hash-tp GetProperty h=#6 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-relation exact-lowerprov=other exact-hmac=other",
    "observe hash-close-lowerprov st=0x0 loaded=yes",
    "observe hash-tp CloseAlgorithmProvider h=#2 flags=0x0 -> 0x0",
    "observe hash-close-loweralg st=0x0 loaded=yes",
    "observe hash-tp CloseAlgorithmProvider h=#3 flags=0x0 -> 0x0",
    "observe hash-close-reusable st=0x0 loaded=yes",
    "observe hash-tp CloseAlgorithmProvider h=#5 flags=0x0 -> 0x0",
    "observe hash-prop-objlen size=0x0 size-res=4 st=0x0 res=4 value=170",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-prop-hashlen size=0x0 size-res=4 st=0x0 res=4 value=8",
    "observe hash-tp GetProperty h=#1 prop=HashDigestLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe hash-tp GetProperty h=#1 prop=HashDigestLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-prop-hashblock size=0x0 size-res=4 st=0x0 res=4 value=16",
    "observe hash-tp GetProperty h=#1 prop=HashBlockLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe hash-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-prop-algname size=0x0 size-res=30 st=0x0 res=30 value=MinwineToyHash",
    "observe hash-tp GetProperty h=#1 prop=AlgorithmName out=null/0 flags=0x0 -> 0x0 res=30",
    "observe hash-tp GetProperty h=#1 prop=AlgorithmName out=126 flags=0x0 -> 0x0 res=30",
    "observe hash-create-base st=0x0 h=wrapped at-buffer=yes tpob=no",
    "observe hash-tp CreateHash alg=#1 out=set obj=base+48/122 secret=null/0 flags=0x0 -> 0x0 new=#7",
    "observe hash-create-small st=0xc0000023 h=untouched tpob=no",
    "observe hash-create-null st=0x0 h=wrapped at-buffer=no",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#1 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#8",
    "observe hash-create-nullout st=0xc000000d",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-create-secret st=0x0 h=wrapped at-buffer=no",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#1 out=set obj=ext/122 secret=4 flags=0x0 -> 0x0 new=#9",
    "observe hash-data-abc st=0x0",
    "observe hash-tp HashData h=#7 in=3 flags=0x0 -> 0x0",
    "observe hash-finish st=0x0 out=b5ec904f59485348",
    "observe hash-tp FinishHash h=#7 out=8 flags=0x0 -> 0x0",
    "observe hash-finish-short st=0xc000000d",
    "observe hash-tp FinishHash h=#7 out=4 flags=0x0 -> 0xc000000d",
    "observe hash-data-abc2 st=0x0",
    "observe hash-tp HashData h=#7 in=3 flags=0x0 -> 0x0",
    "observe hash-duplicate st=0x0 h=wrapped at-buffer=yes tpob=no",
    "observe hash-tp DuplicateHash h=#7 out=set obj=base+1072/122 flags=0x0 -> 0x0 new=#10",
    "observe hash-data-def st=0x0",
    "observe hash-tp HashData h=#7 in=3 flags=0x0 -> 0x0",
    "observe hash-dup-data-xyz st=0x0",
    "observe hash-tp HashData h=#10 in=3 flags=0x0 -> 0x0",
    "observe hash-finish-orig st=0x0 out=b5ec90f62d1f5348",
    "observe hash-tp FinishHash h=#7 out=8 flags=0x0 -> 0x0",
    "observe hash-finish-dup st=0x0 out=b5ec900a41335348",
    "observe hash-tp FinishHash h=#10 out=8 flags=0x0 -> 0x0",
    "observe hash-hash-prop-hashlen size=0x0 size-res=4 st=0x0 res=4 value=8",
    "observe hash-tp GetProperty h=#7 prop=HashDigestLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe hash-tp GetProperty h=#7 prop=HashDigestLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-secret-data st=0x0",
    "observe hash-tp HashData h=#9 in=3 flags=0x0 -> 0x0",
    "observe hash-secret-finish st=0x0 out=fc71d77e322d2a79",
    "observe hash-tp FinishHash h=#9 out=8 flags=0x0 -> 0x0",
    "observe hash-null-data st=0x0",
    "observe hash-tp HashData h=#8 in=3 flags=0x0 -> 0x0",
    "observe hash-null-finish st=0x0 out=b5ec904f59485348",
    "observe hash-tp FinishHash h=#8 out=8 flags=0x0 -> 0x0",
    "observe hash-tpob base0=no base1024=no",
    "observe hash-destroy-base st=0x0",
    "observe hash-tp DestroyHash h=#7 -> 0x0",
    "observe hash-destroy-dup st=0x0",
    "observe hash-tp DestroyHash h=#10 -> 0x0",
    "observe hash-destroy-secret st=0x0",
    "observe hash-tp DestroyHash h=#9 -> 0x0",
    "observe hash-destroy-null st=0x0",
    "observe hash-tp DestroyHash h=#8 -> 0x0",
    "observe hash-oneshot st=0x0 out=b5ec904f59485348",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#1 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#11",
    "observe hash-tp HashData h=#11 in=3 flags=0x0 -> 0x0",
    "observe hash-tp FinishHash h=#11 out=8 flags=0x0 -> 0x0",
    "observe hash-tp DestroyHash h=#11 -> 0x0",
    "observe hash-oneshot-hmac st=0x0 out=fc71d77e322d2a79",
    "observe hash-tp GetProperty h=#4 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#4 out=set obj=ext/122 secret=4 flags=0x0 -> 0x0 new=#12",
    "observe hash-tp HashData h=#12 in=3 flags=0x0 -> 0x0",
    "observe hash-tp FinishHash h=#12 out=8 flags=0x0 -> 0x0",
    "observe hash-tp DestroyHash h=#12 -> 0x0",
    "observe hash-multi-plain-create st=0xc00000bb h=untouched",
    "observe hash-tp GetProperty h=#1 prop=MultiObjectLength out=8 flags=0x0 -> 0xc00000bb",
    "observe hash-multi-flag-create st=0xc00000bb h=untouched",
    "observe hash-tp GetProperty h=#6 prop=MultiObjectLength out=8 flags=0x0 -> 0xc00000bb",
    "observe hash-v1-open st=0x0 h=wrapped loaded=yes",
    "observe hash-tp GetHashInterface prov=Minwine Router Provider V1 alg=MinwineToyHash flags=0x0 -> 0x0 v=1.0",
    "observe hash-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#13",
    "observe hash-tp GetProperty h=#13 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-v1-multi st=0xc00000bb h=untouched",
    "observe hash-tp GetProperty h=#13 prop=MultiObjectLength out=8 flags=0x0 -> 0xc00000bb",
    "observe hash-v1-create st=0x0 h=wrapped at-buffer=no",
    "observe hash-tp GetProperty h=#13 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#13 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#14",
    "observe hash-v1-data st=0x0",
    "observe hash-tp HashData h=#14 in=3 flags=0x0 -> 0x0",
    "observe hash-v1-finish st=0x0 out=b5ec904f59485348",
    "observe hash-tp FinishHash h=#14 out=8 flags=0x0 -> 0x0",
    "observe hash-v1-destroy st=0x0",
    "observe hash-tp DestroyHash h=#14 -> 0x0",
    "observe hash-v1-close st=0x0 loaded=yes",
    "observe hash-tp CloseAlgorithmProvider h=#13 flags=0x0 -> 0x0",
    "observe hash-pbkdf2 st=0xc0000008",
    "observe hash-tp GetProperty h=#4 prop=IsKeyedHash out=4 flags=0x0 -> 0xc00000bb",
    "observe hash-capi st=0x0 out=e0b3642c8080c480a00364381010c010",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#1 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#15",
    "observe hash-tp HashData h=#15 in=3 flags=0x0 -> 0x0",
    "observe hash-tp GetProperty h=#15 prop=HashDigestLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp FinishHash h=#15 out=8 flags=0x0 -> 0x0",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#1 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#16",
    "observe hash-tp HashData h=#16 in=64 flags=0x0 -> 0x0",
    "observe hash-tp FinishHash h=#16 out=8 flags=0x0 -> 0x0",
    "observe hash-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe hash-tp CreateHash alg=#1 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#17",
    "observe hash-tp HashData h=#17 in=64 flags=0x0 -> 0x0",
    "observe hash-tp FinishHash h=#17 out=8 flags=0x0 -> 0x0",
    "observe hash-tp DestroyHash h=#16 -> 0x0",
    "observe hash-tp DestroyHash h=#17 -> 0x0",
    "observe hash-capi-destroy st=0x0",
    "observe hash-tp DestroyHash h=#15 -> 0x0",
    "observe hash-close-exact st=0x0 loaded=yes",
    "observe hash-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe hash-close-hmac st=0x0 loaded=yes",
    "observe hash-tp CloseAlgorithmProvider h=#4 flags=0x0 -> 0x0",
    "observe hash-close-multi st=0x0 loaded=yes",
    "observe hash-tp CloseAlgorithmProvider h=#6 flags=0x0 -> 0x0",
    "observe hash-child-exit 0",
    "observe begin-unnamed-prov ",
    "observe unnamed-prov-add-prov add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-prov-after-add algorithms=0x0:19 toy=yes providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-prov-open st=0x0 h=wrapped loaded=yes",
    "observe unnamed-prov-tp DllMain attach reserved=null",
    "observe unnamed-prov-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-prov-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe unnamed-prov-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-prov-close st=0x0 loaded=yes",
    "observe unnamed-prov-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe unnamed-prov-named-v1 st=0x0 h=wrapped loaded=yes",
    "observe unnamed-prov-tp GetHashInterface prov=Minwine Router Provider V1 alg=MinwineToyHash flags=0x0 -> 0x0 v=1.0",
    "observe unnamed-prov-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#2",
    "observe unnamed-prov-tp GetProperty h=#2 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-prov-named-close st=0x0 loaded=yes",
    "observe unnamed-prov-tp CloseAlgorithmProvider h=#2 flags=0x0 -> 0x0",
    "observe unnamed-prov-named-v0 st=0xc00000bb h=untouched loaded=yes",
    "observe unnamed-prov-tp GetHashInterface prov=Minwine Router Provider V0 alg=MinwineToyHash flags=0x0 -> 0x0 v=0.0",
    "observe unnamed-prov-named-notable st=0xc000000e h=untouched loaded=yes",
    "observe unnamed-prov-tp GetHashInterface prov=Minwine Router Provider NoTable alg=MinwineToyHash flags=0x0 -> 0xc000000e",
    "observe unnamed-prov-named-fail st=0xc00000a3 h=untouched loaded=yes",
    "observe unnamed-prov-tp GetHashInterface prov=Minwine Router Provider Fail alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-prov-tp OpenAlgorithmProvider if=2 variant=fail alg=MinwineToyHash flags=0x0 out=set -> 0xc00000a3",
    "observe unnamed-prov-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe unnamed-prov-restored providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-prov-child-exit 0",
    "observe begin-unnamed-v0top ",
    "observe unnamed-v0top-add-prov add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-v0top-top-v0 add=0x0 default=0x0:2:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-v0top-open st=0x0 h=wrapped loaded=yes",
    "observe unnamed-v0top-tp DllMain attach reserved=null",
    "observe unnamed-v0top-tp GetHashInterface prov=Minwine Router Provider V0 alg=MinwineToyHash flags=0x0 -> 0x0 v=0.0",
    "observe unnamed-v0top-tp DllMain detach reserved=null live=0",
    "observe unnamed-v0top-tp DllMain attach reserved=null",
    "observe unnamed-v0top-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-v0top-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe unnamed-v0top-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-v0top-close st=0x0 loaded=yes",
    "observe unnamed-v0top-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe unnamed-v0top-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe unnamed-v0top-restored providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-v0top-child-exit 0",
    "observe begin-unnamed-notabletop ",
    "observe unnamed-notabletop-add-prov add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-notabletop-top-notable add=0x0 default=0x0:2:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-notabletop-open st=0x0 h=wrapped loaded=yes",
    "observe unnamed-notabletop-tp DllMain attach reserved=null",
    "observe unnamed-notabletop-tp GetHashInterface prov=Minwine Router Provider NoTable alg=MinwineToyHash flags=0x0 -> 0xc000000e",
    "observe unnamed-notabletop-tp DllMain detach reserved=null live=0",
    "observe unnamed-notabletop-tp DllMain attach reserved=null",
    "observe unnamed-notabletop-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-notabletop-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe unnamed-notabletop-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-notabletop-close st=0x0 loaded=yes",
    "observe unnamed-notabletop-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe unnamed-notabletop-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe unnamed-notabletop-restored providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-notabletop-child-exit 0",
    "observe begin-unnamed-failtop ",
    "observe unnamed-failtop-add-prov add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-failtop-top-fail add=0x0 default=0x0:2:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-failtop-open st=0x0 h=wrapped loaded=yes",
    "observe unnamed-failtop-tp DllMain attach reserved=null",
    "observe unnamed-failtop-tp GetHashInterface prov=Minwine Router Provider Fail alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-failtop-tp OpenAlgorithmProvider if=2 variant=fail alg=MinwineToyHash flags=0x0 out=set -> 0xc00000a3",
    "observe unnamed-failtop-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-failtop-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe unnamed-failtop-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-failtop-close st=0x0 loaded=yes",
    "observe unnamed-failtop-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe unnamed-failtop-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe unnamed-failtop-restored providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-failtop-child-exit 0",
    "observe begin-unnamed-failonly ",
    "observe unnamed-failonly-add-fail add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider\\u0020Fail",
    "observe unnamed-failonly-open st=0x0 h=wrapped loaded=yes",
    "observe unnamed-failonly-tp DllMain attach reserved=null",
    "observe unnamed-failonly-tp GetHashInterface prov=Minwine Router Provider Fail alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-failonly-tp OpenAlgorithmProvider if=2 variant=fail alg=MinwineToyHash flags=0x0 out=set -> 0xc00000a3",
    "observe unnamed-failonly-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-failonly-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe unnamed-failonly-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-failonly-close st=0x0 loaded=yes",
    "observe unnamed-failonly-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe unnamed-failonly-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe unnamed-failonly-restored providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-failonly-child-exit 0",
    "observe begin-unnamed-nopropstop ",
    "observe unnamed-nopropstop-add-prov add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-nopropstop-top-noprops add=0x0 default=0x0:2:Minwine\\u0020Router\\u0020Provider\\u0020NoProps:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-nopropstop-open st=0xc00000bb h=untouched loaded=yes",
    "observe unnamed-nopropstop-tp DllMain attach reserved=null",
    "observe unnamed-nopropstop-tp GetHashInterface prov=Minwine Router Provider NoProps alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-nopropstop-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe unnamed-nopropstop-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0xc00000bb",
    "observe unnamed-nopropstop-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe unnamed-nopropstop-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe unnamed-nopropstop-restored providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-nopropstop-child-exit 0",
    "observe begin-unnamed-cache ",
    "observe unnamed-cache-add-prov add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-cache-open-1 st=0x0 h=wrapped loaded=yes",
    "observe unnamed-cache-tp DllMain attach reserved=null",
    "observe unnamed-cache-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-cache-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe unnamed-cache-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-cache-close-1 st=0x0 loaded=yes",
    "observe unnamed-cache-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe unnamed-cache-top-fail add=0x0 default=0x0:2:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider",
    "observe unnamed-cache-open-2 st=0x0 h=wrapped loaded=yes",
    "observe unnamed-cache-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-cache-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#2",
    "observe unnamed-cache-tp GetProperty h=#2 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-cache-close-2 st=0x0 loaded=yes",
    "observe unnamed-cache-tp CloseAlgorithmProvider h=#2 flags=0x0 -> 0x0",
    "observe unnamed-cache-remove-prov st=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider\\u0020Fail",
    "observe unnamed-cache-open-3 st=0x0 h=wrapped loaded=yes",
    "observe unnamed-cache-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe unnamed-cache-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#3",
    "observe unnamed-cache-tp GetProperty h=#3 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe unnamed-cache-close-3 st=0x0 loaded=yes",
    "observe unnamed-cache-tp CloseAlgorithmProvider h=#3 flags=0x0 -> 0x0",
    "observe unnamed-cache-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe unnamed-cache-restored providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe unnamed-cache-child-exit 0",
    "observe begin-cipher ",
    "observe cipher-open st=0x0 h=wrapped loaded=yes",
    "observe cipher-tp DllMain attach reserved=null",
    "observe cipher-tp GetCipherInterface prov=Minwine Router Provider alg=MinwineToyCipher flags=0x0 -> 0x0 v=1.0",
    "observe cipher-tp OpenAlgorithmProvider if=1 alg=MinwineToyCipher flags=0x0 out=set -> 0x0 new=#1",
    "observe cipher-prop-objlen size=0x0 size-res=4 st=0x0 res=4 value=126",
    "observe cipher-tp GetProperty h=#1 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe cipher-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe cipher-prop-blocklen size=0x0 size-res=4 st=0x0 res=4 value=1",
    "observe cipher-tp GetProperty h=#1 prop=BlockLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe cipher-tp GetProperty h=#1 prop=BlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe cipher-key st=0x0 k=wrapped at-buffer=yes",
    "observe cipher-tp GenerateKey alg=#1 out=set obj=base+32/94 secret=16 flags=0x0 -> 0x0 new=#2",
    "observe cipher-key-tpob base0=no",
    "observe cipher-key-small st=0xc0000023 k=untouched",
    "observe cipher-key-small-tpob base4096=no",
    "observe cipher-encrypt size=0x0 size-res=12 st=0x0 res=12 out=030c0701004d1d0616155d4e iv-after=01020304",
    "observe cipher-tp Encrypt k=#2 in=12 pad=null iv=4 out=null/0 flags=0x0 -> 0x0 res=12",
    "observe cipher-tp Encrypt k=#2 in=12 pad=null iv=4 out=256 flags=0x0 -> 0x0 res=12",
    "observe cipher-decrypt size=0x0 size-res=12 st=0x0 res=12 out=68656c6c6f20726f75746572 iv-after=01020304",
    "observe cipher-tp Decrypt k=#2 in=12 pad=null iv=4 out=null/0 flags=0x0 -> 0x0 res=12",
    "observe cipher-tp Decrypt k=#2 in=12 pad=null iv=4 out=256 flags=0x0 -> 0x0 res=12",
    "observe cipher-roundtrip same=yes",
    "observe cipher-key2 st=0x0 k=wrapped at-buffer=no",
    "observe cipher-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe cipher-tp GenerateKey alg=#1 out=set obj=ext/94 secret=2 flags=0x0 -> 0x0 new=#3",
    "observe cipher-export-null size=0x0 size-res=21 st=0x0 res=21 out=544b45591030313233343536373839616263646566",
    "observe cipher-tp ExportKey k=#2 exp=null blob=MinwineToyKeyBlob out=null/0 flags=0x0 -> 0x0 res=21",
    "observe cipher-tp ExportKey k=#2 exp=null blob=MinwineToyKeyBlob out=256 flags=0x0 -> 0x0 res=21",
    "observe cipher-export-key2 size=0x0 size-res=21 st=0x0 res=21 out=544b4559107b7a79787f7e7d7c73722a29282f2e2d",
    "observe cipher-tp ExportKey k=#2 exp=#3 blob=MinwineToyKeyBlob out=null/0 flags=0x0 -> 0x0 res=21",
    "observe cipher-tp ExportKey k=#2 exp=#3 blob=MinwineToyKeyBlob out=256 flags=0x0 -> 0x0 res=21",
    "observe cipher-import-key2 st=0x0 k=wrapped at-buffer=no",
    "observe cipher-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe cipher-tp ImportKey alg=#1 imp=#3 blob=MinwineToyKeyBlob out=set obj=ext/94 in=21 flags=0x0 -> 0x0 new=#4",
    "observe cipher-import-encrypt size=0x0 size-res=12 st=0x0 res=12 out=030c0701004d1d0616155d4e iv-after=01020304",
    "observe cipher-tp Encrypt k=#4 in=12 pad=null iv=4 out=null/0 flags=0x0 -> 0x0 res=12",
    "observe cipher-tp Encrypt k=#4 in=12 pad=null iv=4 out=256 flags=0x0 -> 0x0 res=12",
    "observe cipher-import-same same=yes",
    "observe cipher-duplicate st=0x0 k=wrapped at-buffer=yes tpob=no",
    "observe cipher-tp DuplicateKey k=#2 out=set obj=base+2080/94 flags=0x0 -> 0x0 new=#5",
    "observe cipher-duplicate-encrypt size=0x0 size-res=12 st=0x0 res=12 out=030c0701004d1d0616155d4e iv-after=01020304",
    "observe cipher-tp Encrypt k=#5 in=12 pad=null iv=4 out=null/0 flags=0x0 -> 0x0 res=12",
    "observe cipher-tp Encrypt k=#5 in=12 pad=null iv=4 out=256 flags=0x0 -> 0x0 res=12",
    "observe cipher-duplicate-same same=yes",
    "observe cipher-key-prop-keylen size=0x0 size-res=4 st=0x0 res=4 value=128",
    "observe cipher-tp GetProperty h=#2 prop=KeyLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe cipher-tp GetProperty h=#2 prop=KeyLength out=4 flags=0x0 -> 0x0 res=4",
    "observe cipher-key-prop-algname size=0x0 size-res=34 st=0x0 res=34 value=MinwineToyCipher",
    "observe cipher-tp GetProperty h=#2 prop=AlgorithmName out=null/0 flags=0x0 -> 0x0 res=34",
    "observe cipher-tp GetProperty h=#2 prop=AlgorithmName out=126 flags=0x0 -> 0x0 res=34",
    "observe cipher-set-chaining st=0x0",
    "observe cipher-tp SetProperty h=#2 prop=ChainingMode in=32 flags=0x0 -> 0x0",
    "observe cipher-set-toy st=0x0",
    "observe cipher-tp SetProperty h=#2 prop=MinwineToyProp in=4 flags=0x0 -> 0x0",
    "observe cipher-hash-open st=0x0 h=wrapped loaded=yes",
    "observe cipher-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe cipher-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#6",
    "observe cipher-tp GetProperty h=#6 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe cipher-encrypt-hash st=0xc0000008 res=untouched",
    "observe cipher-tp GetProperty h=#6 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe cipher-tp CreateHash alg=#6 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#7",
    "observe cipher-hash-destroy st=0x0",
    "observe cipher-tp DestroyHash h=#7 -> 0x0",
    "observe cipher-hash-close st=0x0 loaded=yes",
    "observe cipher-tp CloseAlgorithmProvider h=#6 flags=0x0 -> 0x0",
    "observe cipher-destroy-key st=0x0",
    "observe cipher-tp DestroyKey k=#2 -> 0x0",
    "observe cipher-destroy-key2 st=0x0",
    "observe cipher-tp DestroyKey k=#3 -> 0x0",
    "observe cipher-destroy-import st=0x0",
    "observe cipher-tp DestroyKey k=#4 -> 0x0",
    "observe cipher-destroy-duplicate st=0x0",
    "observe cipher-tp DestroyKey k=#5 -> 0x0",
    "observe cipher-close st=0x0 loaded=yes",
    "observe cipher-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe cipher-child-exit 0",
    "observe begin-asym ",
    "observe asym-open st=0x0 h=wrapped loaded=yes",
    "observe asym-tp DllMain attach reserved=null",
    "observe asym-tp GetAsymmetricEncryptionInterface prov=Minwine Router Provider alg=MinwineToyAsym flags=0x0 -> 0x0 v=1.0",
    "observe asym-tp OpenAlgorithmProvider if=3 alg=MinwineToyAsym flags=0x0 out=set -> 0x0 new=#1",
    "observe asym-tp GetProperty h=#1 prop=PaddingSchemes out=4 flags=0x0 -> 0x0 res=4",
    "observe asym-prop-padding size=0x0 size-res=4 st=0x0 res=4 value=1",
    "observe asym-tp GetProperty h=#1 prop=PaddingSchemes out=null/0 flags=0x0 -> 0x0 res=4",
    "observe asym-tp GetProperty h=#1 prop=PaddingSchemes out=4 flags=0x0 -> 0x0 res=4",
    "observe asym-keypair st=0x0 k=wrapped finalize=0x0",
    "observe asym-tp GenerateKeyPair alg=#1 out=set length=512 flags=0x0 -> 0x0 new=#2",
    "observe asym-tp FinalizeKeyPair k=#2 flags=0x0 final-before=0 -> 0x0",
    "observe asym-encrypt size=0x0 size-res=9 st=0x0 res=9 out=c4c7fefbc194a2a6c4",
    "observe asym-tp Encrypt k=#2 in=9 pad=null iv=null/0 out=null/0 flags=0x0 -> 0x0 res=9",
    "observe asym-tp Encrypt k=#2 in=9 pad=null iv=null/0 out=256 flags=0x0 -> 0x0 res=9",
    "observe asym-decrypt size=0x0 size-res=9 st=0x0 res=9 out=6173796d2064617461",
    "observe asym-tp Decrypt k=#2 in=9 pad=null iv=null/0 out=null/0 flags=0x0 -> 0x0 res=9",
    "observe asym-tp Decrypt k=#2 in=9 pad=null iv=null/0 out=256 flags=0x0 -> 0x0 res=9",
    "observe asym-roundtrip same=yes",
    "observe asym-sign size=0xc00000bb size-res=untouched st=0xc00000bb res=untouched",
    "observe asym-tp GetProperty h=#2 prop=KeyStrength out=4 flags=0x0 -> 0xc00000bb",
    "observe asym-tp GetProperty h=#2 prop=KeyStrength out=4 flags=0x0 -> 0xc00000bb",
    "observe asym-verify st=0xc000000d",
    "observe asym-tp Encrypt k=#2 in=8 pad=null iv=null/0 out=8 flags=0x0 -> 0x0 res=8",
    "observe asym-export size=0x0 size-res=12 st=0x0 res=12 out=545055420011223344556677",
    "observe asym-tp ExportKey k=#2 exp=null blob=MinwineToyPublicBlob out=null/0 flags=0x0 -> 0x0 res=12",
    "observe asym-tp ExportKey k=#2 exp=null blob=MinwineToyPublicBlob out=256 flags=0x0 -> 0x0 res=12",
    "observe asym-import st=0x0 k=wrapped",
    "observe asym-tp ImportKeyPair alg=#1 imp=null blob=MinwineToyPublicBlob out=set in=12 flags=0x0 -> 0x0 new=#3",
    "observe asym-import-encrypt size=0x0 size-res=9 st=0x0 res=9 out=c4c7fefbc194a2a6c4",
    "observe asym-tp Encrypt k=#3 in=9 pad=null iv=null/0 out=null/0 flags=0x0 -> 0x0 res=9",
    "observe asym-tp Encrypt k=#3 in=9 pad=null iv=null/0 out=256 flags=0x0 -> 0x0 res=9",
    "observe asym-import-same same=yes",
    "observe asym-duplicate st=0xc00000bb k=untouched",
    "observe asym-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe asym-destroy st=0x0",
    "observe asym-tp DestroyKey k=#2 -> 0x0",
    "observe asym-destroy-import st=0x0",
    "observe asym-tp DestroyKey k=#3 -> 0x0",
    "observe asym-close st=0x0 loaded=yes",
    "observe asym-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe asym-child-exit 0",
    "observe begin-agree ",
    "observe agree-open st=0x0 h=wrapped loaded=yes",
    "observe agree-tp DllMain attach reserved=null",
    "observe agree-tp GetSecretAgreementInterface prov=Minwine Router Provider alg=MinwineToyAgree flags=0x0 -> 0x0 v=1.0",
    "observe agree-tp OpenAlgorithmProvider if=4 alg=MinwineToyAgree flags=0x0 out=set -> 0x0 new=#1",
    "observe agree-keypair-a st=0x0 k=wrapped finalize=0x0",
    "observe agree-tp GenerateKeyPair alg=#1 out=set length=256 flags=0x0 -> 0x0 new=#2",
    "observe agree-tp FinalizeKeyPair k=#2 flags=0x0 final-before=0 -> 0x0",
    "observe agree-keypair-b st=0x0 k=wrapped finalize=0x0",
    "observe agree-tp GenerateKeyPair alg=#1 out=set length=384 flags=0x0 -> 0x0 new=#3",
    "observe agree-tp FinalizeKeyPair k=#3 flags=0x0 final-before=0 -> 0x0",
    "observe agree-secret st=0x0 s=wrapped",
    "observe agree-tp SecretAgreement priv=#2 pub=#3 out=set flags=0x0 -> 0x0 new=#4",
    "observe agree-derive size=0x0 size-res=32 st=0x0 res=32 out=808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
    "observe agree-tp DeriveKey s=#4 kdf=HASH params=null out=null/0 flags=0x0 -> 0x0 res=32",
    "observe agree-tp DeriveKey s=#4 kdf=HASH params=null out=32 flags=0x0 -> 0x0 res=32",
    "observe agree-secret-prop-algname size=0x0 size-res=32 st=0x0 res=32 value=MinwineToyAgree",
    "observe agree-tp GetProperty h=#4 prop=AlgorithmName out=null/0 flags=0x0 -> 0x0 res=32",
    "observe agree-tp GetProperty h=#4 prop=AlgorithmName out=126 flags=0x0 -> 0x0 res=32",
    "observe agree-secret-prop-objlen size=0x0 size-res=4 st=0x0 res=4 value=126",
    "observe agree-tp GetProperty h=#4 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe agree-tp GetProperty h=#4 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe agree-secret-prop-keylen size=0xc00000bb size-res=untouched st=0xc00000bb res=untouched",
    "observe agree-tp GetProperty h=#4 prop=KeyLength out=null/0 flags=0x0 -> 0xc00000bb",
    "observe agree-tp GetProperty h=#4 prop=KeyLength out=4 flags=0x0 -> 0xc00000bb",
    "observe agree-destroy-secret st=0x0",
    "observe agree-tp DestroySecret s=#4 -> 0x0",
    "observe agree-destroy-a st=0x0",
    "observe agree-tp DestroyKey k=#2 -> 0x0",
    "observe agree-destroy-b st=0x0",
    "observe agree-tp DestroyKey k=#3 -> 0x0",
    "observe agree-close st=0x0 loaded=yes",
    "observe agree-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe agree-child-exit 0",
    "observe begin-sign ",
    "observe sign-open st=0x0 h=wrapped loaded=yes",
    "observe sign-tp DllMain attach reserved=null",
    "observe sign-tp GetSignatureInterface prov=Minwine Router Provider alg=MinwineToySign flags=0x0 -> 0x0 v=1.0",
    "observe sign-tp OpenAlgorithmProvider if=5 alg=MinwineToySign flags=0x0 out=set -> 0x0 new=#1",
    "observe sign-keypair st=0x0 k=wrapped finalize=0x0",
    "observe sign-tp GenerateKeyPair alg=#1 out=set length=256 flags=0x0 -> 0x0 new=#2",
    "observe sign-tp FinalizeKeyPair k=#2 flags=0x0 final-before=0 -> 0x0",
    "observe sign-sign size=0x0 size-res=8 st=0x0 res=8 out=001e2c3e485e6c7e",
    "observe sign-tp SignHash k=#2 pad=null hash=8 out=null/0 flags=0x0 -> 0x0 res=8",
    "observe sign-tp SignHash k=#2 pad=null hash=8 out=256 flags=0x0 -> 0x0 res=8",
    "observe sign-verify-good st=0x0",
    "observe sign-tp VerifySignature k=#2 pad=null hash=8 sig=8 flags=0x0 -> 0x0",
    "observe sign-verify-flipped st=0xc000a000",
    "observe sign-tp VerifySignature k=#2 pad=null hash=8 sig=8 flags=0x0 -> 0xc000a000",
    "observe sign-encrypt st=0xc00000bb res=untouched",
    "observe sign-export size=0x0 size-res=12 st=0x0 res=12 out=545055420011223344556677",
    "observe sign-tp ExportKey k=#2 exp=null blob=MinwineToyPublicBlob out=null/0 flags=0x0 -> 0x0 res=12",
    "observe sign-tp ExportKey k=#2 exp=null blob=MinwineToyPublicBlob out=256 flags=0x0 -> 0x0 res=12",
    "observe sign-destroy st=0x0",
    "observe sign-tp DestroyKey k=#2 -> 0x0",
    "observe sign-close st=0x0 loaded=yes",
    "observe sign-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe sign-child-exit 0",
    "observe begin-rng ",
    "observe rng-open st=0x0 h=wrapped loaded=yes",
    "observe rng-tp DllMain attach reserved=null",
    "observe rng-tp GetRngInterface prov=Minwine Router Provider flags=0x0 -> 0x0 v=1.0",
    "observe rng-tp OpenAlgorithmProvider if=6 alg=MinwineToyRng flags=0x0 out=set -> 0x0 new=#1",
    "observe rng-gen st=0x0 out=303132333435363738393a3b3c3d3e3f",
    "observe rng-tp GenRandom h=#1 buf=16 flags=0x0 -> 0x0",
    "observe rng-gen-entropy st=0x0 out=303132333435363738393a3b3c3d3e3f",
    "observe rng-tp GenRandom h=#1 buf=16 flags=0x1 -> 0x0",
    "observe rng-close st=0x0 loaded=yes",
    "observe rng-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe rng-child-exit 0",
    "observe begin-kdf ",
    "observe kdf-open st=0x0 h=wrapped loaded=yes",
    "observe kdf-tp DllMain attach reserved=null",
    "observe kdf-tp GetKeyDerivationInterface prov=Minwine Router Provider alg=MinwineToyKdf flags=0x0 -> 0x0 v=1.0",
    "observe kdf-tp OpenAlgorithmProvider if=7 alg=MinwineToyKdf flags=0x0 out=set -> 0x0 new=#1",
    "observe kdf-key st=0x0 k=wrapped at-buffer=no",
    "observe kdf-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe kdf-tp GenerateKey alg=#1 out=set obj=ext/94 secret=9 flags=0x0 -> 0x0 new=#2",
    "observe kdf-derive st=0x0 res=16 out=58565743525547514f515d5e4c5b5e4e",
    "observe kdf-tp KeyDerivation k=#2 params=null out=16 flags=0x0 -> 0x0 res=16",
    "observe kdf-destroy st=0x0",
    "observe kdf-tp DestroyKey k=#2 -> 0x0",
    "observe kdf-close st=0x0 loaded=yes",
    "observe kdf-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe kdf-child-exit 0",
    "observe begin-mix ",
    "observe mix-aes-open st=0x0 loaded=no",
    "observe mix-aes-key st=0x0",
    "observe mix-toy-open st=0x0 h=wrapped loaded=yes",
    "observe mix-tp DllMain attach reserved=null",
    "observe mix-tp GetCipherInterface prov=Minwine Router Provider alg=MinwineToyCipher flags=0x0 -> 0x0 v=1.0",
    "observe mix-tp OpenAlgorithmProvider if=1 alg=MinwineToyCipher flags=0x0 out=set -> 0x0 new=#1",
    "observe mix-toy-key st=0x0 k=wrapped at-buffer=no",
    "observe mix-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe mix-tp GenerateKey alg=#1 out=set obj=ext/94 secret=7 flags=0x0 -> 0x0 new=#2",
    "observe mix-toy-export-aes st=0xc000000d res=untouched",
    "observe mix-aes-export-toy st=0xc0000008 res=0",
    "observe mix-tp GetProperty h=#2 prop=BlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe mix-toy-export-null size=0x0 size-res=12 st=0x0 res=12 out=544b455907746f796b657931",
    "observe mix-tp ExportKey k=#2 exp=null blob=MinwineToyKeyBlob out=null/0 flags=0x0 -> 0x0 res=12",
    "observe mix-tp ExportKey k=#2 exp=null blob=MinwineToyKeyBlob out=256 flags=0x0 -> 0x0 res=12",
    "observe mix-toy-import-aes st=0xc000000d k=untouched",
    "observe mix-agree-open st=0x0 h=wrapped loaded=yes",
    "observe mix-tp GetSecretAgreementInterface prov=Minwine Router Provider alg=MinwineToyAgree flags=0x0 -> 0x0 v=1.0",
    "observe mix-tp OpenAlgorithmProvider if=4 alg=MinwineToyAgree flags=0x0 out=set -> 0x0 new=#3",
    "observe mix-agree-key st=0x0 k=wrapped finalize=0x0",
    "observe mix-tp GenerateKeyPair alg=#3 out=set length=256 flags=0x0 -> 0x0 new=#4",
    "observe mix-tp FinalizeKeyPair k=#4 flags=0x0 final-before=0 -> 0x0",
    "observe mix-ecdh-open st=0x0 loaded=yes",
    "observe mix-ecdh-key st=0x0 finalize=0x0",
    "observe mix-agree-toy-ecdh st=0xc0000008 s=untouched",
    "observe mix-tp SecretAgreement priv=#4 pub=foreign out=set flags=0x0 -> 0xc0000008",
    "observe mix-agree-ecdh-toy st=0xc000000d s=untouched",
    "observe mix-toy-open2 st=0x0 h=wrapped loaded=yes",
    "observe mix-tp GetCipherInterface prov=Minwine Router Provider alg=MinwineToyCipher flags=0x0 -> 0x0 v=1.0",
    "observe mix-tp OpenAlgorithmProvider if=1 alg=MinwineToyCipher flags=0x0 out=set -> 0x0 new=#5",
    "observe mix-toy-key2 st=0x0 k=wrapped at-buffer=no",
    "observe mix-tp GetProperty h=#5 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe mix-tp GenerateKey alg=#5 out=set obj=ext/94 secret=7 flags=0x0 -> 0x0 new=#6",
    "observe mix-toy-export-toy2 st=0x0 res=12 out=544b455907001b0d1f110d45",
    "observe mix-tp ExportKey k=#2 exp=#6 blob=MinwineToyKeyBlob out=256 flags=0x0 -> 0x0 res=12",
    "observe mix-destroy-toy st=0x0",
    "observe mix-tp DestroyKey k=#2 -> 0x0",
    "observe mix-destroy-toy2 st=0x0",
    "observe mix-tp DestroyKey k=#6 -> 0x0",
    "observe mix-destroy-agree st=0x0",
    "observe mix-tp DestroyKey k=#4 -> 0x0",
    "observe mix-destroy-ecdh st=0x0",
    "observe mix-destroy-aes st=0x0",
    "observe mix-close-toy st=0x0 loaded=yes",
    "observe mix-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe mix-close-toy2 st=0x0 loaded=yes",
    "observe mix-tp CloseAlgorithmProvider h=#5 flags=0x0 -> 0x0",
    "observe mix-close-agree st=0x0 loaded=yes",
    "observe mix-tp CloseAlgorithmProvider h=#3 flags=0x0 -> 0x0",
    "observe mix-close-ecdh st=0x0 loaded=yes",
    "observe mix-close-aes st=0x0 loaded=yes",
    "observe mix-child-exit 0",
    "observe begin-lifetime ",
    "observe lifetime-start loaded=no",
    "observe lifetime-open st=0x0 h=wrapped loaded=yes",
    "observe lifetime-tp DllMain attach reserved=null",
    "observe lifetime-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe lifetime-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe lifetime-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe lifetime-create st=0x0 h=wrapped loaded=yes",
    "observe lifetime-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe lifetime-tp CreateHash alg=#1 out=set obj=ext/122 secret=null/0 flags=0x0 -> 0x0 new=#2",
    "observe lifetime-close-alg st=0x0 loaded=yes",
    "observe lifetime-data-after-close st=0x0 loaded=yes",
    "observe lifetime-tp HashData h=#2 in=3 flags=0x0 -> 0x0",
    "observe lifetime-finish-after-close st=0x0 out=b5ec904f59485348",
    "observe lifetime-tp FinishHash h=#2 out=8 flags=0x0 -> 0x0",
    "observe lifetime-destroy st=0x0 loaded=yes",
    "observe lifetime-tp DestroyHash h=#2 -> 0x0",
    "observe lifetime-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe lifetime-open-1 st=0x0 h=wrapped loaded=yes",
    "observe lifetime-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe lifetime-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#3",
    "observe lifetime-tp GetProperty h=#3 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe lifetime-open-2 st=0x0 h=wrapped loaded=yes",
    "observe lifetime-tp GetHashInterface prov=Minwine Router Provider alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe lifetime-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#4",
    "observe lifetime-tp GetProperty h=#4 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe lifetime-close-1 st=0x0 loaded=yes",
    "observe lifetime-tp CloseAlgorithmProvider h=#3 flags=0x0 -> 0x0",
    "observe lifetime-close-2 st=0x0 loaded=yes",
    "observe lifetime-tp CloseAlgorithmProvider h=#4 flags=0x0 -> 0x0",
    "observe lifetime-after-sleep loaded=yes",
    "observe lifetime-child-exit 0",
    "observe begin-nulltable ",
    "observe nulltable-add-prov add-function=0x0 add=0x0 default=0x0:1:Minwine\\u0020Router\\u0020Provider",
    "observe nulltable-top-nulltable add=0x0 default=0x0:2:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider",
    "observe nulltable-unnamed-open st=exc:0xc0000005 h=untouched loaded=yes",
    "observe nulltable-tp DllMain attach reserved=null",
    "observe nulltable-tp GetHashInterface prov=Minwine Router Provider NullTable alg=MinwineToyHash flags=0x0 -> 0x0 table=null",
    "observe nulltable-restore configure-null=0x0 remove-function=0x0 default=0xc0000225",
    "observe nulltable-named-open st=exc:0xc0000005 h=untouched loaded=yes",
    "observe nulltable-tp GetHashInterface prov=Minwine Router Provider NullTable alg=MinwineToyHash flags=0x0 -> 0x0 table=null",
    "observe nulltable-child-exit 0",
    "observe begin-noprops ",
    "observe noprops-open st=0xc00000bb h=untouched loaded=yes",
    "observe noprops-tp DllMain attach reserved=null",
    "observe noprops-tp GetHashInterface prov=Minwine Router Provider NoProps alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe noprops-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe noprops-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0xc00000bb",
    "observe noprops-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe noprops-child-exit 0",
    "observe begin-multi ",
    "observe multi-register st=0x0",
    "observe multi-open st=0x0 h=wrapped loaded=yes",
    "observe multi-tp DllMain attach reserved=null",
    "observe multi-tp GetHashInterface prov=Minwine Router Provider Multi alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe multi-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe multi-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe multi-prop-objlen size=0x0 size-res=4 st=0x0 res=4 value=170",
    "observe multi-tp GetProperty h=#1 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe multi-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe multi-prop-multilen size=0x0 size-res=8 short=0xc0000023 short-res=8 st=0x0 res=8 per-object=102 per-element=24",
    "observe multi-tp GetProperty h=#1 prop=MultiObjectLength out=null/0 flags=0x0 -> 0x0 res=8",
    "observe multi-tp GetProperty h=#1 prop=MultiObjectLength out=4 flags=0x0 -> 0xc0000023 res=8",
    "observe multi-tp GetProperty h=#1 prop=MultiObjectLength out=8 flags=0x0 -> 0x0 res=8",
    "observe multi-create-null st=0x0 h=wrapped at-buffer=no size=0",
    "observe multi-tp GetProperty h=#1 prop=MultiObjectLength out=8 flags=0x0 -> 0x0 res=8",
    "observe multi-tp CreateMultiHash alg=#1 out=set n=2 obj=ext/102 secret=null/0 flags=0x0 -> 0x0 new=#2",
    "observe multi-null-process st=0x0 out0=b5ec904f59485348 out1=cc03544f59485348",
    "observe multi-tp ProcessMultiOperations h=#2 type=1 ops=96 flags=0x0 -> 0x0 done=4",
    "observe multi-null-destroy st=0x0",
    "observe multi-tp DestroyHash h=#2 -> 0x0",
    "observe multi-create-objlen st=0x0 h=wrapped at-buffer=yes size=170 tpob=no",
    "observe multi-tp CreateMultiHash alg=#1 out=set n=2 obj=base+48/122 secret=null/0 flags=0x0 -> 0x0 new=#3",
    "observe multi-objlen-process st=0x0 out0=b5ec904f59485348 out1=cc03544f59485348",
    "observe multi-tp ProcessMultiOperations h=#3 type=1 ops=96 flags=0x0 -> 0x0 done=4",
    "observe multi-objlen-destroy st=0x0",
    "observe multi-tp DestroyHash h=#3 -> 0x0",
    "observe multi-create-multilen st=0x0 h=wrapped at-buffer=yes size=150 tpob=no",
    "observe multi-tp CreateMultiHash alg=#1 out=set n=2 obj=base+8240/102 secret=null/0 flags=0x0 -> 0x0 new=#4",
    "observe multi-multilen-process st=0x0 out0=b5ec904f59485348 out1=cc03544f59485348",
    "observe multi-tp ProcessMultiOperations h=#4 type=1 ops=96 flags=0x0 -> 0x0 done=4",
    "observe multi-multilen-destroy st=0x0",
    "observe multi-tp DestroyHash h=#4 -> 0x0",
    "observe multi-close st=0x0 loaded=yes",
    "observe multi-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe multi-unregister st=0x0 loaded=yes",
    "observe multi-child-exit 0",
    "observe begin-pbkdf2 ",
    "observe pbkdf2-register st=0x0",
    "observe pbkdf2-open-hmac st=0x0 h=wrapped loaded=yes",
    "observe pbkdf2-tp DllMain attach reserved=null",
    "observe pbkdf2-tp GetHashInterface prov=Minwine Router Provider Keyed alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe pbkdf2-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x8 out=set -> 0x0 new=#1",
    "observe pbkdf2-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-hmac-prop-keyed size=0x0 size-res=4 st=0x0 res=4 value=1",
    "observe pbkdf2-tp GetProperty h=#1 prop=IsKeyedHash out=null/0 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp GetProperty h=#1 prop=IsKeyedHash out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-hmac-2-16 st=0x0 out=ec61ef3b08e642e6ec61ef3b08e642e2",
    "observe pbkdf2-tp GetProperty h=#1 prop=IsKeyedHash out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp GetProperty h=#1 prop=HashDigestLength out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp CreateHash alg=#1 out=set obj=ext/114 secret=2 flags=0x0 -> 0x0 new=#2",
    "observe pbkdf2-tp HashData h=#2 in=4 flags=0x0 -> 0x0",
    "observe pbkdf2-tp HashData h=#2 in=4 flags=0x0 -> 0x0",
    "observe pbkdf2-tp FinishHash h=#2 out=8 flags=0x0 -> 0x0",
    "observe pbkdf2-tp DestroyHash h=#2 -> 0x0",
    "observe pbkdf2-tp CreateHash alg=#1 out=set obj=ext/114 secret=2 flags=0x0 -> 0x0 new=#3",
    "observe pbkdf2-tp HashData h=#3 in=8 flags=0x0 -> 0x0",
    "observe pbkdf2-tp FinishHash h=#3 out=8 flags=0x0 -> 0x0",
    "observe pbkdf2-tp DestroyHash h=#3 -> 0x0",
    "observe pbkdf2-tp CreateHash alg=#1 out=set obj=ext/114 secret=2 flags=0x0 -> 0x0 new=#4",
    "observe pbkdf2-tp HashData h=#4 in=4 flags=0x0 -> 0x0",
    "observe pbkdf2-tp HashData h=#4 in=4 flags=0x0 -> 0x0",
    "observe pbkdf2-tp FinishHash h=#4 out=8 flags=0x0 -> 0x0",
    "observe pbkdf2-tp DestroyHash h=#4 -> 0x0",
    "observe pbkdf2-tp CreateHash alg=#1 out=set obj=ext/114 secret=2 flags=0x0 -> 0x0 new=#5",
    "observe pbkdf2-tp HashData h=#5 in=8 flags=0x0 -> 0x0",
    "observe pbkdf2-tp FinishHash h=#5 out=8 flags=0x0 -> 0x0",
    "observe pbkdf2-tp DestroyHash h=#5 -> 0x0",
    "observe pbkdf2-hmac-1-8 st=0x0 out=d742c93df8a23ea3",
    "observe pbkdf2-tp GetProperty h=#1 prop=IsKeyedHash out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp GetProperty h=#1 prop=HashDigestLength out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp CreateHash alg=#1 out=set obj=ext/114 secret=2 flags=0x0 -> 0x0 new=#6",
    "observe pbkdf2-tp HashData h=#6 in=4 flags=0x0 -> 0x0",
    "observe pbkdf2-tp HashData h=#6 in=4 flags=0x0 -> 0x0",
    "observe pbkdf2-tp FinishHash h=#6 out=8 flags=0x0 -> 0x0",
    "observe pbkdf2-tp DestroyHash h=#6 -> 0x0",
    "observe pbkdf2-close-hmac st=0x0 loaded=yes",
    "observe pbkdf2-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe pbkdf2-open-plain st=0x0 h=wrapped loaded=yes",
    "observe pbkdf2-tp GetHashInterface prov=Minwine Router Provider Keyed alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe pbkdf2-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#7",
    "observe pbkdf2-tp GetProperty h=#7 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-plain-prop-keyed size=0x0 size-res=4 st=0x0 res=4 value=0",
    "observe pbkdf2-tp GetProperty h=#7 prop=IsKeyedHash out=null/0 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-tp GetProperty h=#7 prop=IsKeyedHash out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-plain-2-16 st=0xc0000008",
    "observe pbkdf2-tp GetProperty h=#7 prop=IsKeyedHash out=4 flags=0x0 -> 0x0 res=4",
    "observe pbkdf2-close-plain st=0x0 loaded=yes",
    "observe pbkdf2-tp CloseAlgorithmProvider h=#7 flags=0x0 -> 0x0",
    "observe pbkdf2-unregister st=0x0 loaded=yes",
    "observe pbkdf2-child-exit 0",
    "observe begin-asymsign ",
    "observe asymsign-register st=0x0",
    "observe asymsign-open st=0x0 h=wrapped loaded=yes",
    "observe asymsign-tp DllMain attach reserved=null",
    "observe asymsign-tp GetAsymmetricEncryptionInterface prov=Minwine Router Provider Strength alg=MinwineToyAsym flags=0x0 -> 0x0 v=1.0",
    "observe asymsign-tp OpenAlgorithmProvider if=3 alg=MinwineToyAsym flags=0x0 out=set -> 0x0 new=#1",
    "observe asymsign-tp GetProperty h=#1 prop=PaddingSchemes out=4 flags=0x0 -> 0x0 res=4",
    "observe asymsign-prop-strength size=0x0 size-res=4 st=0x0 res=4 value=128",
    "observe asymsign-tp GetProperty h=#1 prop=KeyStrength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe asymsign-tp GetProperty h=#1 prop=KeyStrength out=4 flags=0x0 -> 0x0 res=4",
    "observe asymsign-keypair st=0x0 k=wrapped finalize=0x0",
    "observe asymsign-tp GenerateKeyPair alg=#1 out=set length=512 flags=0x0 -> 0x0 new=#2",
    "observe asymsign-tp FinalizeKeyPair k=#2 flags=0x0 final-before=0 -> 0x0",
    "observe asymsign-key-prop-strength size=0x0 size-res=4 st=0x0 res=4 value=128",
    "observe asymsign-tp GetProperty h=#2 prop=KeyStrength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe asymsign-tp GetProperty h=#2 prop=KeyStrength out=4 flags=0x0 -> 0x0 res=4",
    "observe asymsign-sign8 size=0x0 size-res=8 st=0xc000000d res=untouched",
    "observe asymsign-tp GetProperty h=#2 prop=KeyStrength out=4 flags=0x0 -> 0x0 res=4",
    "observe asymsign-tp SignHash k=#2 pad=null hash=8 out=null/0 flags=0x0 -> 0x0 res=8",
    "observe asymsign-tp GetProperty h=#2 prop=KeyStrength out=4 flags=0x0 -> 0x0 res=4",
    "observe asymsign-sign16 size=0x0 size-res=8 st=0xc000000d res=untouched",
    "observe asymsign-tp GetProperty h=#2 prop=KeyStrength out=4 flags=0x0 -> 0x0 res=4",
    "observe asymsign-tp SignHash k=#2 pad=null hash=16 out=null/0 flags=0x0 -> 0x0 res=8",
    "observe asymsign-tp GetProperty h=#2 prop=KeyStrength out=4 flags=0x0 -> 0x0 res=4",
    "observe asymsign-verify8-signed skipped=no-signature",
    "observe asymsign-verify16-signed skipped=no-signature",
    "observe asymsign-verify8-computed st=0xc000000d sig-len=8",
    "observe asymsign-tp Encrypt k=#2 in=8 pad=null iv=null/0 out=8 flags=0x0 -> 0x0 res=8",
    "observe asymsign-verify16-computed st=0xc000000d sig-len=16",
    "observe asymsign-tp Encrypt k=#2 in=16 pad=null iv=null/0 out=16 flags=0x0 -> 0x0 res=16",
    "observe asymsign-verify8-wrong st=0xc000000d sig-len=8",
    "observe asymsign-tp Encrypt k=#2 in=8 pad=null iv=null/0 out=8 flags=0x0 -> 0x0 res=8",
    "observe asymsign-destroy st=0x0",
    "observe asymsign-tp DestroyKey k=#2 -> 0x0",
    "observe asymsign-close st=0x0 loaded=yes",
    "observe asymsign-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe asymsign-unregister st=0x0 loaded=yes",
    "observe asymsign-child-exit 0",
    "observe begin-enumalg ",
    "observe enumalg-before-all st=0x0 count=60 list=AES:0x1:0x0,3DES:0x1:0x0,3DES_112:0x1:0x0,XTS-AES:0x1:0x0,DESX:0x1:0x0,DES:0x1:0x0,RC2:0x1:0x0,RC4:0x1:0x0,CHACHA20_POLY1305:0x1:0x0,MinwineToyCipher:0x1:0x0,SHA256:0x2:0x0,SHA384:0x2:0x0,SHA512:0x2:0x0,SHA3-256:0x2:0x0,SHA3-384:0x2:0x0,SHA3-512:0x2:0x0,CSHAKE128:0x2:0x0,CSHAKE256:0x2:0x0,KMAC128:0x2:0x0,KMAC256:0x2:0x0,SHAKE128:0x2:0x0,SHAKE256:0x2:0x0,SHA1:0x2:0x0,MD5:0x2:0x0,MD4:0x2:0x0,MD2:0x2:0x0,AES-GMAC:0x2:0x0,AES-CMAC:0x2:0x0,MinwineToyHash:0x2:0x0,RSA:0x3:0x0,MinwineToyAsym:0x3:0x0,DH:0x4:0x0,ECDH_P256:0x4:0x0,ECDH_P384:0x4:0x0,ECDH_P521:0x4:0x0,ECDH:0x4:0x0,MinwineToyAgree:0x4:0x0,RSA_SIGN:0x5:0x0,ECDSA_P256:0x5:0x0,ECDSA_P384:0x5:0x0,ECDSA_P521:0x5:0x0,ECDSA:0x5:0x0,DSA:0x5:0x0,ML-DSA:0x5:0x0,Composite-ML-DSA:0x5:0x0,MinwineToySign:0x5:0x0,RNG:0x6:0x0,FIPS186DSARNG:0x6:0x0,DUALECRNG:0x6:0x0,MinwineToyRng:0x6:0x0,SP800_108_CTR_HMAC:0x7:0x0,SP800_56A_CONCAT:0x7:0x0,PBKDF2:0x7:0x0,CAPI_KDF:0x7:0x0,TLS1_1_KDF:0x7:0x0,TLS1_2_KDF:0x7:0x0,HKDF:0x7:0x0,MinwineToyKdf:0x7:0x0,ML-KEM:0x8:0x0,Composite-ML-KEM:0x8:0x0",
    "observe enumalg-before-hash st=0x0 count=19 list=SHA256:0x2:0x0,SHA384:0x2:0x0,SHA512:0x2:0x0,SHA3-256:0x2:0x0,SHA3-384:0x2:0x0,SHA3-512:0x2:0x0,CSHAKE128:0x2:0x0,CSHAKE256:0x2:0x0,KMAC128:0x2:0x0,KMAC256:0x2:0x0,SHAKE128:0x2:0x0,SHAKE256:0x2:0x0,SHA1:0x2:0x0,MD5:0x2:0x0,MD4:0x2:0x0,MD2:0x2:0x0,AES-GMAC:0x2:0x0,AES-CMAC:0x2:0x0,MinwineToyHash:0x2:0x0",
    "observe enumalg-register st=0x0",
    "observe enumalg-registered-all st=0x0 count=62 list=AES:0x1:0x0,3DES:0x1:0x0,3DES_112:0x1:0x0,XTS-AES:0x1:0x0,DESX:0x1:0x0,DES:0x1:0x0,RC2:0x1:0x0,RC4:0x1:0x0,CHACHA20_POLY1305:0x1:0x0,MinwineToyCipher:0x1:0x0,MinwineEnumCipher:0x1:0x0,SHA256:0x2:0x0,SHA384:0x2:0x0,SHA512:0x2:0x0,SHA3-256:0x2:0x0,SHA3-384:0x2:0x0,SHA3-512:0x2:0x0,CSHAKE128:0x2:0x0,CSHAKE256:0x2:0x0,KMAC128:0x2:0x0,KMAC256:0x2:0x0,SHAKE128:0x2:0x0,SHAKE256:0x2:0x0,SHA1:0x2:0x0,MD5:0x2:0x0,MD4:0x2:0x0,MD2:0x2:0x0,AES-GMAC:0x2:0x0,AES-CMAC:0x2:0x0,MinwineToyHash:0x2:0x0,MinwineEnumHash:0x2:0x0,RSA:0x3:0x0,MinwineToyAsym:0x3:0x0,DH:0x4:0x0,ECDH_P256:0x4:0x0,ECDH_P384:0x4:0x0,ECDH_P521:0x4:0x0,ECDH:0x4:0x0,MinwineToyAgree:0x4:0x0,RSA_SIGN:0x5:0x0,ECDSA_P256:0x5:0x0,ECDSA_P384:0x5:0x0,ECDSA_P521:0x5:0x0,ECDSA:0x5:0x0,DSA:0x5:0x0,ML-DSA:0x5:0x0,Composite-ML-DSA:0x5:0x0,MinwineToySign:0x5:0x0,RNG:0x6:0x0,FIPS186DSARNG:0x6:0x0,DUALECRNG:0x6:0x0,MinwineToyRng:0x6:0x0,SP800_108_CTR_HMAC:0x7:0x0,SP800_56A_CONCAT:0x7:0x0,PBKDF2:0x7:0x0,CAPI_KDF:0x7:0x0,TLS1_1_KDF:0x7:0x0,TLS1_2_KDF:0x7:0x0,HKDF:0x7:0x0,MinwineToyKdf:0x7:0x0,ML-KEM:0x8:0x0,Composite-ML-KEM:0x8:0x0",
    "observe enumalg-registered-hash st=0x0 count=20 list=SHA256:0x2:0x0,SHA384:0x2:0x0,SHA512:0x2:0x0,SHA3-256:0x2:0x0,SHA3-384:0x2:0x0,SHA3-512:0x2:0x0,CSHAKE128:0x2:0x0,CSHAKE256:0x2:0x0,KMAC128:0x2:0x0,KMAC256:0x2:0x0,SHAKE128:0x2:0x0,SHAKE256:0x2:0x0,SHA1:0x2:0x0,MD5:0x2:0x0,MD4:0x2:0x0,MD2:0x2:0x0,AES-GMAC:0x2:0x0,AES-CMAC:0x2:0x0,MinwineToyHash:0x2:0x0,MinwineEnumHash:0x2:0x0",
    "observe enumalg-providers hash=0x0:1:Minwine\\u0020Router\\u0020Provider\\u0020Enum cipher=0x0:1:Minwine\\u0020Router\\u0020Provider\\u0020Enum",
    "observe enumalg-open-hash st=0x0 h=wrapped loaded=yes",
    "observe enumalg-tp DllMain attach reserved=null",
    "observe enumalg-tp GetHashInterface prov=Minwine Router Provider Enum alg=MinwineEnumHash flags=0x0 -> 0x0 v=2.0",
    "observe enumalg-tp OpenAlgorithmProvider if=2 alg=MinwineEnumHash flags=0x0 out=set -> 0x0 new=#1",
    "observe enumalg-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe enumalg-close-hash st=0x0 loaded=yes",
    "observe enumalg-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe enumalg-open-cipher st=0x0 h=wrapped loaded=yes",
    "observe enumalg-tp GetCipherInterface prov=Minwine Router Provider Enum alg=MinwineEnumCipher flags=0x0 -> 0x0 v=1.0",
    "observe enumalg-tp OpenAlgorithmProvider if=1 alg=MinwineEnumCipher flags=0x0 out=set -> 0x0 new=#2",
    "observe enumalg-close-cipher st=0x0 loaded=yes",
    "observe enumalg-tp CloseAlgorithmProvider h=#2 flags=0x0 -> 0x0",
    "observe enumalg-unregister st=0x0 loaded=yes",
    "observe enumalg-after-all st=0x0 count=60 list=AES:0x1:0x0,3DES:0x1:0x0,3DES_112:0x1:0x0,XTS-AES:0x1:0x0,DESX:0x1:0x0,DES:0x1:0x0,RC2:0x1:0x0,RC4:0x1:0x0,CHACHA20_POLY1305:0x1:0x0,MinwineToyCipher:0x1:0x0,SHA256:0x2:0x0,SHA384:0x2:0x0,SHA512:0x2:0x0,SHA3-256:0x2:0x0,SHA3-384:0x2:0x0,SHA3-512:0x2:0x0,CSHAKE128:0x2:0x0,CSHAKE256:0x2:0x0,KMAC128:0x2:0x0,KMAC256:0x2:0x0,SHAKE128:0x2:0x0,SHAKE256:0x2:0x0,SHA1:0x2:0x0,MD5:0x2:0x0,MD4:0x2:0x0,MD2:0x2:0x0,AES-GMAC:0x2:0x0,AES-CMAC:0x2:0x0,MinwineToyHash:0x2:0x0,RSA:0x3:0x0,MinwineToyAsym:0x3:0x0,DH:0x4:0x0,ECDH_P256:0x4:0x0,ECDH_P384:0x4:0x0,ECDH_P521:0x4:0x0,ECDH:0x4:0x0,MinwineToyAgree:0x4:0x0,RSA_SIGN:0x5:0x0,ECDSA_P256:0x5:0x0,ECDSA_P384:0x5:0x0,ECDSA_P521:0x5:0x0,ECDSA:0x5:0x0,DSA:0x5:0x0,ML-DSA:0x5:0x0,Composite-ML-DSA:0x5:0x0,MinwineToySign:0x5:0x0,RNG:0x6:0x0,FIPS186DSARNG:0x6:0x0,DUALECRNG:0x6:0x0,MinwineToyRng:0x6:0x0,SP800_108_CTR_HMAC:0x7:0x0,SP800_56A_CONCAT:0x7:0x0,PBKDF2:0x7:0x0,CAPI_KDF:0x7:0x0,TLS1_1_KDF:0x7:0x0,TLS1_2_KDF:0x7:0x0,HKDF:0x7:0x0,MinwineToyKdf:0x7:0x0,ML-KEM:0x8:0x0,Composite-ML-KEM:0x8:0x0",
    "observe enumalg-after-hash st=0x0 count=19 list=SHA256:0x2:0x0,SHA384:0x2:0x0,SHA512:0x2:0x0,SHA3-256:0x2:0x0,SHA3-384:0x2:0x0,SHA3-512:0x2:0x0,CSHAKE128:0x2:0x0,CSHAKE256:0x2:0x0,KMAC128:0x2:0x0,KMAC256:0x2:0x0,SHAKE128:0x2:0x0,SHAKE256:0x2:0x0,SHA1:0x2:0x0,MD5:0x2:0x0,MD4:0x2:0x0,MD2:0x2:0x0,AES-GMAC:0x2:0x0,AES-CMAC:0x2:0x0,MinwineToyHash:0x2:0x0",
    "observe enumalg-child-exit 0",
    "observe begin-objlen ",
    "observe objlen-sizes-register st=0x0",
    "observe objlen-sizes-open-hash st=0x0 h=wrapped loaded=yes",
    "observe objlen-tp DllMain attach reserved=null",
    "observe objlen-tp GetHashInterface prov=Minwine Router Provider Sizes alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe objlen-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#1",
    "observe objlen-tp GetProperty h=#1 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-sizes-open-cipher st=0x0 h=wrapped loaded=yes",
    "observe objlen-tp GetCipherInterface prov=Minwine Router Provider Sizes alg=MinwineToyCipher flags=0x0 -> 0x0 v=1.0",
    "observe objlen-tp OpenAlgorithmProvider if=1 alg=MinwineToyCipher flags=0x0 out=set -> 0x0 new=#2",
    "observe objlen-sizes-hash-objlen size=0x0 size-res=4 st=0x0 res=4 value=270",
    "observe objlen-tp GetProperty h=#1 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-sizes-hash-create-buffer st=0x0 h=wrapped at-buffer=yes size=270 tpob=no",
    "observe objlen-tp CreateHash alg=#1 out=set obj=base+48/222 secret=null/0 flags=0x0 -> 0x0 new=#3",
    "observe objlen-sizes-hash-create-null st=0x0 h=wrapped at-buffer=no size=0",
    "observe objlen-tp GetProperty h=#1 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp CreateHash alg=#1 out=set obj=ext/222 secret=null/0 flags=0x0 -> 0x0 new=#4",
    "observe objlen-sizes-hash-data st=0x0",
    "observe objlen-tp HashData h=#3 in=3 flags=0x0 -> 0x0",
    "observe objlen-sizes-hash-finish st=0x0 out=b5ec904f59485348",
    "observe objlen-tp FinishHash h=#3 out=8 flags=0x0 -> 0x0",
    "observe objlen-sizes-hash-destroy-buffer st=0x0",
    "observe objlen-tp DestroyHash h=#3 -> 0x0",
    "observe objlen-sizes-hash-destroy-null st=0x0",
    "observe objlen-tp DestroyHash h=#4 -> 0x0",
    "observe objlen-sizes-cipher-objlen size=0x0 size-res=4 st=0x0 res=4 value=102",
    "observe objlen-tp GetProperty h=#2 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp GetProperty h=#2 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-sizes-key-buffer st=0x0 k=wrapped at-buffer=yes",
    "observe objlen-tp GenerateKey alg=#2 out=set obj=base+8224/70 secret=9 flags=0x0 -> 0x0 new=#5",
    "observe objlen-sizes-key-buffer-tpob size=102 tpob=no",
    "observe objlen-sizes-key-null st=0x0 k=wrapped at-buffer=no",
    "observe objlen-tp GetProperty h=#2 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp GenerateKey alg=#2 out=set obj=ext/70 secret=9 flags=0x0 -> 0x0 new=#6",
    "observe objlen-sizes-key-destroy-buffer st=0x0",
    "observe objlen-tp DestroyKey k=#5 -> 0x0",
    "observe objlen-sizes-key-destroy-null st=0x0",
    "observe objlen-tp DestroyKey k=#6 -> 0x0",
    "observe objlen-sizes-close-hash st=0x0 loaded=yes",
    "observe objlen-tp CloseAlgorithmProvider h=#1 flags=0x0 -> 0x0",
    "observe objlen-sizes-close-cipher st=0x0 loaded=yes",
    "observe objlen-tp CloseAlgorithmProvider h=#2 flags=0x0 -> 0x0",
    "observe objlen-sizes-unregister st=0x0 loaded=yes",
    "observe objlen-odd-register st=0x0",
    "observe objlen-odd-open-hash st=0x0 h=wrapped loaded=yes",
    "observe objlen-tp GetHashInterface prov=Minwine Router Provider Odd alg=MinwineToyHash flags=0x0 -> 0x0 v=2.0",
    "observe objlen-tp OpenAlgorithmProvider if=2 alg=MinwineToyHash flags=0x0 out=set -> 0x0 new=#7",
    "observe objlen-tp GetProperty h=#7 prop=HashBlockLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-odd-open-cipher st=0x0 h=wrapped loaded=yes",
    "observe objlen-tp GetCipherInterface prov=Minwine Router Provider Odd alg=MinwineToyCipher flags=0x0 -> 0x0 v=1.0",
    "observe objlen-tp OpenAlgorithmProvider if=1 alg=MinwineToyCipher flags=0x0 out=set -> 0x0 new=#8",
    "observe objlen-odd-hash-objlen size=0x0 size-res=4 st=0x0 res=4 value=169",
    "observe objlen-tp GetProperty h=#7 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp GetProperty h=#7 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-odd-hash-create-buffer st=0x0 h=wrapped at-buffer=yes size=169 tpob=no",
    "observe objlen-tp CreateHash alg=#7 out=set obj=base+48/121 secret=null/0 flags=0x0 -> 0x0 new=#9",
    "observe objlen-odd-hash-create-null st=0x0 h=wrapped at-buffer=no size=0",
    "observe objlen-tp GetProperty h=#7 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp CreateHash alg=#7 out=set obj=ext/121 secret=null/0 flags=0x0 -> 0x0 new=#10",
    "observe objlen-odd-hash-data st=0x0",
    "observe objlen-tp HashData h=#9 in=3 flags=0x0 -> 0x0",
    "observe objlen-odd-hash-finish st=0x0 out=b5ec904f59485348",
    "observe objlen-tp FinishHash h=#9 out=8 flags=0x0 -> 0x0",
    "observe objlen-odd-hash-destroy-buffer st=0x0",
    "observe objlen-tp DestroyHash h=#9 -> 0x0",
    "observe objlen-odd-hash-destroy-null st=0x0",
    "observe objlen-tp DestroyHash h=#10 -> 0x0",
    "observe objlen-odd-cipher-objlen size=0x0 size-res=4 st=0x0 res=4 value=95",
    "observe objlen-tp GetProperty h=#8 prop=ObjectLength out=null/0 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp GetProperty h=#8 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-odd-key-buffer st=0x0 k=wrapped at-buffer=yes",
    "observe objlen-tp GenerateKey alg=#8 out=set obj=base+8224/63 secret=9 flags=0x0 -> 0x0 new=#11",
    "observe objlen-odd-key-buffer-tpob size=95 tpob=no",
    "observe objlen-odd-key-null st=0x0 k=wrapped at-buffer=no",
    "observe objlen-tp GetProperty h=#8 prop=ObjectLength out=4 flags=0x0 -> 0x0 res=4",
    "observe objlen-tp GenerateKey alg=#8 out=set obj=ext/63 secret=9 flags=0x0 -> 0x0 new=#12",
    "observe objlen-odd-key-destroy-buffer st=0x0",
    "observe objlen-tp DestroyKey k=#11 -> 0x0",
    "observe objlen-odd-key-destroy-null st=0x0",
    "observe objlen-tp DestroyKey k=#12 -> 0x0",
    "observe objlen-odd-close-hash st=0x0 loaded=yes",
    "observe objlen-tp CloseAlgorithmProvider h=#7 flags=0x0 -> 0x0",
    "observe objlen-odd-close-cipher st=0x0 loaded=yes",
    "observe objlen-tp CloseAlgorithmProvider h=#8 flags=0x0 -> 0x0",
    "observe objlen-odd-unregister st=0x0 loaded=yes",
    "observe objlen-child-exit 0",
    "observe begin-provorder ",
    "observe provorder-register-order-c st=0x0",
    "observe provorder-register-order-a st=0x0",
    "observe provorder-register-order-b st=0x0",
    "observe provorder-enum providers=0x0:10:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps:Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020C:Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020A:Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020B",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider time-rank=2",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM/00000001 time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000001 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000001 name=Functions type=7 len=36 data=MinwineToyCipher\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM/00000002 time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM/00000003 time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000003 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000003 name=Functions type=7 len=32 data=MinwineToyAsym\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM/00000004 time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000004 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000004 name=Functions type=7 len=34 data=MinwineToyAgree\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM/00000005 time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000005 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000005 name=Functions type=7 len=32 data=MinwineToySign\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM/00000006 time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000006 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000006 name=Functions type=7 len=30 data=MinwineToyRng\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider/UM/00000007 time-rank=2",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000007 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider/UM/00000007 name=Functions type=7 len=30 data=MinwineToyKdf\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020V1 time-rank=3",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020V1/UM time-rank=3",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020V1/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020V1/UM/00000002 time-rank=3",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020V1/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020V1/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020V0 time-rank=4",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020V0/UM time-rank=4",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020V0/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020V0/UM/00000002 time-rank=4",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020V0/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020V0/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Fail time-rank=5",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Fail/UM time-rank=5",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Fail/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Fail/UM/00000002 time-rank=5",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Fail/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Fail/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NoTable time-rank=6",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NoTable/UM time-rank=6",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NoTable/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NoTable/UM/00000002 time-rank=6",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NoTable/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NoTable/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NullTable time-rank=7",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NullTable/UM time-rank=7",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NullTable/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NullTable/UM/00000002 time-rank=7",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NullTable/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NullTable/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NoProps time-rank=8",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NoProps/UM time-rank=8",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NoProps/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020NoProps/UM/00000002 time-rank=8",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NoProps/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020NoProps/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020C time-rank=9",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020C/UM time-rank=9",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020C/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020C/UM/00000002 time-rank=9",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020C/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020C/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020A time-rank=10",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020A/UM time-rank=10",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020A/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020A/UM/00000002 time-rank=10",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020A/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020A/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020B time-rank=11",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020B/UM time-rank=11",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020B/UM name=Image type=1 len=62 data=minwine_m9_bcrypt_testprov.dll\\u0000",
    "observe provorder-key providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020B/UM/00000002 time-rank=11",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020B/UM/00000002 name=Flags type=4 len=4 data=01000000",
    "observe provorder-value providers Minwine\\u0020Router\\u0020Provider\\u0020Order\\u0020B/UM/00000002 name=Functions type=7 len=32 data=MinwineToyHash\\u0000\\u0000",
    "observe provorder-key providers (root) time-rank=11",
    "observe provorder-key configuration (root) time-rank=1",
    "observe provorder-unregister-order-c st=0x0 loaded=no",
    "observe provorder-unregister-order-a st=0x0 loaded=no",
    "observe provorder-unregister-order-b st=0x0 loaded=no",
    "observe provorder-enum-after providers=0x0:7:Minwine\\u0020Router\\u0020Provider:Minwine\\u0020Router\\u0020Provider\\u0020V1:Minwine\\u0020Router\\u0020Provider\\u0020V0:Minwine\\u0020Router\\u0020Provider\\u0020Fail:Minwine\\u0020Router\\u0020Provider\\u0020NoTable:Minwine\\u0020Router\\u0020Provider\\u0020NullTable:Minwine\\u0020Router\\u0020Provider\\u0020NoProps",
    "observe provorder-child-exit 0",
    "observe begin-cleanup ",
    "observe cleanup-sweep fnprov-removed=0 fn-removed=0 unregistered=7",
    "observe cleanup-copy-delete st=ok loaded=no",
    "observe cleanup-digest cfg-restored=yes prov-restored=yes copy-removed=yes",
    "observe final loaded=no",
    "m9 bcrypt router probe: done",
};
// END r4
#define NR4 (sizeof R4 / sizeof R4[0])

// ------------------------------------------------------------ the comparison rules

#define TIME_RANKS "26100's registry gives the keys one registration writes one last-write time, minwine's gives each key its own; the registrations' order is compared in every providers= line (D647 item 6)"

/// What is not compared exactly: (key, reason), printed at the start.
static const char *const MASKS[][2] = {
    {"provorder-key time-rank", TIME_RANKS},
};

static unsigned rc_len(const char *s) {
    unsigned n = 0;
    while (s[n])
        n++;
    return n;
}

static int rc_starts(const char *s, const char *p) {
    while (*p)
        if (*s++ != *p++)
            return 0;
    return 1;
}

static int rc_eq(const char *a, unsigned an, const char *b, unsigned bn) {
    if (an != bn)
        return 0;
    for (unsigned i = 0; i < an; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}

/// The length of the token at `s` (up to a space or the end).
static unsigned rc_tok(const char *s) {
    unsigned n = 0;
    while (s[n] && s[n] != ' ')
        n++;
    return n;
}

/// One line of r4 against one line the child printed: exact, but a
/// provorder-key line's time-rank= field.
static int same_line(const char *w, const char *g) {
    unsigned wn = rc_len(w), gn = rc_len(g);
    static const char key[] = "observe provorder-key ";
    if (!rc_starts(w, key) || !rc_starts(g, key))
        return rc_eq(w, wn, g, gn);
    unsigned i = 0, j = 0;
    for (;;) {
        unsigned a = rc_tok(w + i), b = rc_tok(g + j);
        if (!(rc_starts(w + i, "time-rank=") && rc_starts(g + j, "time-rank=")) && !rc_eq(w + i, a, g + j, b))
            return 0;
        i += a;
        j += b;
        if (!w[i] || !g[j])
            return !w[i] && !g[j];
        i++;
        j++;
    }
}

// ------------------------------------------------------------ the child

#define GOT_MAX 8192
static char gbuf_[1 << 21];
static unsigned glen_, gover_;
static const char *got_[GOT_MAX];
static unsigned ngot_;
static WCHAR rc_self_[MAX_PATH + 1];
static WCHAR rc_cmd_[MAX_PATH + 160];

/// Run this program as "--probe", keep its stdout and stderr (one pipe);
/// its exit code, or -1 when it did not start, -2 when it did not end.
static long long run_probe(void) {
    DWORD n = GetModuleFileNameW(0, rc_self_, MAX_PATH);
    rc_self_[n < MAX_PATH ? n : MAX_PATH] = 0;
    WCHAR *c = rc_cmd_;
    *c++ = '"';
    c = wput(c, rc_self_);
    *c++ = '"';
    wput(c, L" --probe");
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
    DWORD w = WaitForSingleObject(pi.hProcess, 600000);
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
    if (arg_at("--probe") || arg_at("--child"))
        probe_entry();
    for (unsigned i = 0; i < N(MASKS); i++) {
        out("mask ");
        out(MASKS[i][0]);
        out(": ");
        out(MASKS[i][1]);
        out("\n");
    }
    long long code = run_probe();
    split_lines();
    // r4's and the child's lines, every one (the provider's DllMain
    // records included: minwine loads and unloads the image as 26100 does,
    // D645 item 6).
    unsigned n = NR4 > ngot_ ? NR4 : ngot_;
    for (unsigned k = 0; k < n; k++) {
        const char *w = k < NR4 ? R4[k] : 0;
        const char *g = k < ngot_ ? got_[k] : 0;
        if (!w || !g || !same_line(w, g))
            mismatch(w ? (long long)k + 1 : -1, w, g);
    }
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
        out("m9 bcrypt router: fail ");
        dec(failures_);
        out("\n");
        ExitProcess(1);
    }
    out("m9 bcrypt router: pass\n");
    ExitProcess(0);
}
