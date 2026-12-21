# D1023. M11: only UpdateFfxApiProvider is forwarded; the provider reaches System32 through a per-run link (amends D1021, D1022)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** D1024
- **Superseded by:** —

`amdxc64.dll`'s `IAmdExtFfxApi` forwards only to the provider's
`UpdateFfxApiProvider`. It does not forward `UpdateFfxApiProviderEx`. The
installed provider reaches a prefix through a symbolic link that each run
makes, and the switch that turns the upgrade off is named
`MINWINE_FSR_UPGRADE`.

## Ex is not forwarded

D1021 said `UpdateFfxApiProviderEx` "is forwarded the same way". That cannot
be done:

- `IAmdExtFfxApi` has exactly one method, `UpdateFfxApiProvider(void *,
  UINT)`. This is observed in the FidelityFX loader's `ffx_provider.cpp`,
  which is all the loader calls. There is no slot through which a game could
  reach `Ex`.
- `Ex` takes a chain of provider options whose layout is inferred from
  OptiScaler. OptiScaler uses it to switch on FSR 4's frame generation
  as a per-game policy. Calling it from the driver side would be a minwine
  policy that no game asks for.

So FSR 4 upscaling replaces a game's FSR 3.1 upscaler, and frame generation
stays the game's own. Turning on FSR 4's frame generation needs its own
entry, with the policy it implies.

## How the provider reaches System32

D1022 said the installed copy "is shown in a prefix's System32 only on an
AMD host, like the vendor DLLs of D848". It works this way:

- `minwine fsr4 install` writes `amdxcffx64.dll` to
  `$HOME/.local/share/minwine/fsr4/`. It writes a temporary file first and
  then renames it.
- Every `minwine run` links `drive_c/Windows/System32/amdxcffx64.dll` in the
  prefix to that file. When nothing is installed, or the upgrade is off, the
  run removes its own link. A regular file the user put there is left alone.
- `amdxcffx64.dll` is one of D848's vendor files for AMD, so it is hidden
  from System32 on a host without an AMD card.
- The compatibility-tool and package staging refuse any file named
  `amdxcffx64.dll`.

## The switch

`MINWINE_FSR_UPGRADE=0` (or `off`) turns the upgrade off for a run: no link
is made, and `IAmdExtFfxApi` stays `E_NOINTERFACE`. Without the variable the
upgrade is on whenever the provider is installed (D1021).

## The download waits for a decoder

The pinned download is an xz file (D1022), and no workspace crate decodes
xz. Until a decoder is chosen in its own entry, `minwine fsr4 install`
without `--from` prints the notice and the pins, then stops with an error.
`--from` installs a local copy under the pinned DLL hash.
