# D508. M9 Task 32: a diagnostic retry of Scream in run r3 (amends D477)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D511
- **Superseded by:** —

**Decision.** Run r2 installed Scream but got no audio endpoint. Before
anything else is tried, one more run, r3, uses the same pinned Scream 4.0
with a setup that records why a driver may not work and gives Windows the
usual chances to create the endpoint: after the install, a read-only step
records the driver's state, its signatures and the runner's code-integrity
settings; then the endpoint check restarts `AudioEndpointBuilder` and
`Audiosrv` and polls for a working endpoint for up to 60 s. The fixtures
run whether or not an endpoint appears, and everything goes to
`evidence/audio-setup/`. The driver, its pins and the runner's security
settings are unchanged. The user chose this retry on 2026-11-28, after r2.
This amends D477 item 2 ("If run 2 cannot install it, the run keeps its
number and evidence, and the next step goes back to the user"): the user's
answer is this retry, and the rule applies again after r3.

**What r2 shows** (`docs/m9-evidence/task32-wasapi-probe-r2-windows/
audio-setup/setup.txt`, read, never edited): the archive and the four
files matched their pins; the catalog's signature read `UnknownError`; the
signer was added to `TrustedPublisher` (`scream-signer trusted 0`); the
services ran; the Scream device was present with status OK, class MEDIA and
no problem code; no audio endpoint existed (`audio-endpoints present 0 ok
0`). The log has no `devcon` line and no `devcon-exit` line, although the
install step writes both before it restarts the services. So that step
most likely ended inside devcon's wait (it threw after 120 s, or reached
its 5-minute limit) after the device had been created, and the audio
services were then never restarted after the install. This is an
inference from the log, not an observation; r3's log says it either way.

**The setup changes** (`.github/workflows/m9-inherit-windows.yml`, the run
job, only with `audio=scream`):
1. *The install step* captures devcon's standard error as well as its
   output, and a devcon that does not end within 120 s is stopped and
   logged (`devcon-exit timeout 120 s`) instead of failing the step. The
   service restart moves to item 3.
2. *A new step, "Record the driver's state (read-only)"*, writes
   `evidence/audio-setup/diagnostics.txt`, one section per query, each
   caught so the step never fails: `sc.exe query` and `sc.exe qc` of the
   `Scream` service; `driverquery /v` and `Win32_SystemDriver` lines for
   Scream; the Scream device's PnP state with its problem code, problem
   status, driver version, date, provider, INF, service, stack and node
   status (`Get-PnpDevice`, `Get-PnpDeviceProperty`); `pnputil
   /enum-devices /class MEDIA /drivers` (with `/problem` first) and the
   Scream entries of `pnputil /enum-drivers`; every `AudioEndpoint` device,
   present or not; `Get-AuthenticodeSignature` of the catalog and of
   `Scream.sys` with the status message, signature type, signer, issuer,
   expiry and thumbprint; the last hour of
   `Microsoft-Windows-CodeIntegrity/Operational`, of the Kernel-PnP
   configuration logs (entries naming Scream or MEDIA) and of the System log
   (entries about the driver, signatures or from Kernel-PnP, CodeIntegrity
   and the Service Control Manager); `bcdedit /enum {current}` (test
   signing, integrity checks); `Confirm-SecureBootUEFI`; Device Guard's
   `Win32_DeviceGuard` (memory integrity and code-integrity enforcement);
   the two audio services.
3. *The endpoint check* restarts `AudioEndpointBuilder` (with its
   dependants) and starts `Audiosrv`, then checks for a working
   `AudioEndpoint` device at once and every 5 s for 60 s, one `poll` line
   each in `setup.txt`, then logs the services and the device as before.
   It still fails the step when no endpoint works, and the fixtures still
   run after it (`!cancelled()`).

**What it does not do.** It does not enable test signing, turn off
integrity checks, Secure Boot or memory integrity, add a policy, or use
another driver or another Scream build: those would weaken the runner or
change the pinned input (D477's Scream rules). Trusting the catalog's
signer for devcon's prompt, which r2 already did, is unchanged. If r3 has
no endpoint either, its diagnostics go to the user with the next options;
none is chosen in advance.

**The run.** r3 is the same workflow with the programs of r2 plus Task 33's
`m9_winmm` and `m9_winmm_probe` (D503, D506):
`gh workflow run m9-inherit-windows.yml --ref master -f programs="m9_wasapi_probe m9_winmm_probe m9_winmm m9_mmdevice m9_wasapi m9_wasapi_capture m9_wasapi_session m9_wasapi_activate" -f audio=scream`.
It needs the push of the commits and the user's yes. Its folders are filed
unedited under `docs/m9-evidence/task32-wasapi-probe-r3-windows/` (with
`audio-setup/`), `docs/m9-evidence/task32-wasapi-r3-windows/<program>/`,
`docs/m9-evidence/task33-winmm-probe-r3-windows/` and
`docs/m9-evidence/task33-winmm-r3-windows/`. The probe carries D507 item
6's new lines.

**Validation.** No workflow linter is installed and xtask has no workflow
check; the file was parsed with PyYAML (`python3 -I`), and the run job's
step list read back. PowerShell is not installed on the development host,
so the new script was not parsed by PowerShell before the run.

**Rules out.**
- Weakening a security setting of the runner, or a driver or build other
  than the pinned Scream 4.0, in this run.
- A setup step that fails the job before the fixtures run.
- Reading the diagnostics' event messages as Windows' API behaviour: they
  are evidence about the runner's driver, nothing more.
