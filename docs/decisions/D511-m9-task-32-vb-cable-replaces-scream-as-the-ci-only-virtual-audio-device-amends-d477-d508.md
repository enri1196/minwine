# D511. M9 Task 32: VB-CABLE replaces Scream as the CI-only virtual audio device (amends D477, D508)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The native runs' virtual audio device is VB-Audio's
VB-CABLE Driver Pack 46, not Scream 4.0. The `m9-inherit-windows`
workflow fetches it only inside the run job, from
`https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip`,
pinned by size and SHA-256, and pins the SHA-256 of each file the install
uses (`vbMmeCable64_win10.inf`, the catalog it names and the driver
binaries it names). The pins are UNPINNED until a pin run prints them, as
Scream's were: the vendor publishes no checksum. The device is installed
with Windows' own SetupAPI and newdev from the job's PowerShell, with no
devcon and no other third-party tool, and no certificate is added to any
trust store. The workflow's `audio` input becomes `none` or `vbcable`;
`scream` and every Scream step are removed. D508's read-only diagnostics,
the restart of the audio services and the 60 s endpoint poll stay. The
user decided on 2026-11-28 to replace Scream with VB-CABLE Pack 46, after
run r3, and that minwine is a personal project, so VB-CABLE's free use
applies.

**Why Scream goes** (run r3, 46177838678, `docs/m9-evidence/
task32-wasapi-probe-r3-windows/audio-setup/setup.txt` and
`diagnostics.txt`, read, never edited): the catalog's and `Scream.sys`'s
signature read "A required certificate is not within its validity period"
(signer Tom Kistner, issuer Sectigo RSA Code Signing CA, not after
2023-07-06); devcon ran into its 120 s timeout (`devcon-exit timeout 120
s`), most likely on a publisher prompt that nobody answers in a
non-interactive session (an inference); no Scream service existed; a
`ROOT\MEDIA\0000` device was left with status OK and no driver; no audio
endpoint appeared within the 60 s poll. CodeIntegrity event 3085 ("Code
Integrity will disable WHQL driver enforcement for this boot session.
Settings 0x0") and `confirm-securebootuefi False` describe the runner.
Making Scream load would need test signing, a weaker code-integrity policy
or a certificate trusted by hand, which this project does not do (below).
D508's install step also added Scream's signer to `TrustedPublisher` for
r2 and r3; that step is gone and is ruled out from now on.

**Why VB-CABLE.** LABSN/sound-ci-helpers (`windows/setup_sound.ps1` at
commit 9df0c70, run 45644471382 on `windows-2025`) installs this pack with
`devcon install vbMmeCable64_win10.inf VBAudioVACWDM` in about 2 s with no
`TrustedPublisher` step (its script adds a certificate only in a fallback
to the Windows 7 package, which minwine never uses); the device is
`ROOT\MEDIA\0000` with status OK, and WASAPI then lists the render
endpoints "Speakers (VB-Audio Virtual Cable)" and "CABLE In 16 Ch
(VB-Audio Virtual Cable)" and the capture endpoint "CABLE Output
(VB-Audio Virtual Cable)", with the driver's own loopback from CABLE In to
CABLE Output. The vendor's page (`https://vb-audio.com/Cable/`, read
2026-11-28) lists Pack 46 at that URL, 1.29 MB, NOV 2026, XP to Windows 11,
x64 and Arm64. These are a third party's observations: r4 records
Windows' own answers on our runner.

**The install** (`.github/workflows/m9-inherit-windows.yml`, the run job,
only with `audio=vbcable`):
1. *Fetch and verify.* The archive's size and SHA-256 are printed and,
   once pinned, checked; every file of the archive is listed with its size
   and SHA-256 (`vbcable-file`); the files the install uses are the
   `.inf`, every `CatalogFile` it names and every `.sys` it names, taken
   from the `.inf`'s directory, each printed (`vbcable-uses`) and, once
   pinned, checked against `VBCABLE_FILES`; a used file without a pin
   stops the job. The catalog's signature status, signer, issuer and EKUs
   are printed (`vbcable-cat-eku`): `1.3.6.1.4.1.311.10.3.5` is WHQL,
   `1.3.6.1.4.1.311.10.3.5.1` attestation signing. While the archive is
   UNPINNED the step stops after printing all of this, before anything is
   installed, and no later audio step runs (they need `VBCABLE_READY`,
   which only a verified pack sets).
2. *Install,* in a separate `pwsh` stopped and logged after 120 s (D508's
   rule for an install that does not end): `SetupDiGetINFClassW` on the
   `.inf`, `SetupDiCreateDeviceInfoList` of that class,
   `SetupDiCreateDeviceInfoW` with the class name and `DICD_GENERATE_ID`
   (a root-enumerated `ROOT\MEDIA\NNNN`),
   `SetupDiSetDeviceRegistryPropertyW(SPDRP_HARDWAREID, "VBAudioVACWDM\0\0")`,
   `SetupDiCallClassInstaller(DIF_REGISTERDEVICE)`, then
   `UpdateDriverForPlugAndPlayDevicesW(NULL, "VBAudioVACWDM", <inf>,
   INSTALLFLAG_FORCE | INSTALLFLAG_NONINTERACTIVE, &reboot)`. Microsoft
   Learn's pages for these functions and for DIF_REGISTERDEVICE were read
   on 2026-11-28; the flag values are `<setupapi.h>`'s and `<newdev.h>`'s.
   `INSTALLFLAG_NONINTERACTIVE` makes an attempt to show UI fail instead
   of waiting, so a prompt like r3's becomes an error line with its Win32
   code. Every failure names its function and the Win32 error.
3. *Diagnostics* (D508, read-only, every section caught): the device's PnP
   state, its service (`sc.exe query`/`qc`), pnputil, every audio endpoint
   with its name, the catalog's and the driver's signatures with status
   message, signer, issuer, expiry and EKUs, CodeIntegrity events 3084 and
   3085 since boot, the last hour of CodeIntegrity, Kernel-PnP and System
   entries, `bcdedit`, Secure Boot, Device Guard and the audio services.
4. *Endpoint check* (D508): `AudioEndpointBuilder` restarted, `Audiosrv`
   started, a working endpoint polled for every 5 s for 60 s, each
   endpoint's status and name logged; no endpoint fails the step, and the
   fixtures still run.
5. *Microphone consent.* `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\
   CapabilityAccessManager\ConsentStore\microphone` and its `NonPackaged`
   subkey get `Value` = `Allow`, the before and after values logged. This
   is Windows' per-user privacy setting "Let desktop apps access your
   microphone" for the runner's own user on an ephemeral runner, which
   desktop programs may need before capture works (seen needed on
   `windows-2022` by CapSoftware/Cap's CI); it is not a security control.

**Devcon or SetupAPI.** The Scream archive's `helpers/devcon-x64.exe`
(blob `ae9a3896…`, verified by run 46173812177) could have stayed the
installer, with Scream's pins kept only for it. SetupAPI is chosen
instead: it is the same sequence devcon's `install` runs, from Windows'
own DLLs, so the job runs no third-party binary besides the driver itself
and fetches one archive, not two. The cost is a C# block compiled by
`Add-Type` on the runner that no local PowerShell has parsed (PowerShell
is not installed on the development host); the workflow was parsed with
PyYAML (`python3 -I`) and the step list read back.

**Licence.** VB-CABLE is donationware: free for end users and personal
use; a licence is required for professional or business use (VB-Audio's
licensing page, read 2026-11-28). The user decided on 2026-11-28 that
minwine is a personal project, so the free use applies. The pack is never
redistributed: it is downloaded by the CI job from the vendor's URL and
never committed (`docs/dependencies.md` §1e).

**Risk.** Run r3's event 3085 says the hosted image does not enforce WHQL
for drivers this boot. If VB-CABLE's catalog carries the attestation EKU
and not WHQL's, a future image that enforces WHQL could refuse it; the
diagnostics then show the refusal, and the run keeps its number and its
evidence (D477 item 2's rule, as D508 continued it).

**The runs.** The pin run, then r4, each with the push and the user's yes;
the exact commands are in Task 32's execution record (slice 8).

**Rules out.**
- Test signing, a weaker code-integrity policy, Secure Boot or memory
  integrity changes, and any certificate added to a trust store
  (`TrustedPublisher` included), on the runner or anywhere else.
- The Windows 7 package of VB-CABLE, whose install needs a trusted
  certificate.
- Fetching VB-CABLE, or any driver, on a development host, or committing
  it.
- devcon or another third-party installer in the job.
- Reading the setup's or the diagnostics' lines as Windows' API behaviour:
  they are evidence about the runner's driver, nothing more.
