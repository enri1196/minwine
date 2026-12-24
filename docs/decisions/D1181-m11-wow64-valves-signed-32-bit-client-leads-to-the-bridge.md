# D1181. M11 WoW64: Valve's signed 32-bit steamclient.dll leads to the 32-bit bridge, and `--steam` installs both widths (amends D790, D837)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1183, D1184
- **Superseded by:** —

**Decision.** Under `--steam` the prefix's Steam folder gets both client DLLs, and
each of Valve's signed ones that the user has leads to the bridge of its width:

| what the registry names | the bridge beside it |
|---|---|
| `steamclient64.dll` | `minwine_steamclient64.dll` |
| `steamclient.dll` | `minwine_steamclient.dll` |

- The rule of D790 holds for each on its own: with Valve's DLL, the game's module
  has Valve's bytes and signature, none of its code runs, and its exports jump to
  the bridge's of the same name. Without Valve's DLL the bridge has the client's
  name.
- **The jump in a 32-bit image is 5 bytes,** `E9` and a relative address, where
  the 64-bit one is 14. Both modules lie below 4 GiB, so it always reaches. The
  loader picks the jump by the image's kind (`crates/runtime/src/modules.rs`); it
  is generic, and the redirect table of D837 now has two entries.
- **The 32-bit bridge comes from the `syswow64` folder** beside the folder the
  64-bit one comes from. A build without that folder installs the 64-bit one
  alone, as before.
- The registry value `SteamClientDll`, which a 32-bit `steam_api.dll` reads, was
  already written by the `steam.exe` helper (D837) and names the file above. A
  32-bit game reads `HKCU\Software\Valve\Steam`, which both registry views share.

**Context.** Some games check the signature of the client they load (D790). The
Linux client keeps Valve's 32-bit DLL beside the 64-bit one in `legacycompat`.

**What was observed.** Valve's 32-bit `steamclient.dll` exports the same 41 names
as the 64-bit one, forwards none, and has at least 16 bytes between two exports,
so a jump never runs into the next.

**Ruled out.** Running Valve's 32-bit client: it would look for a Windows Steam.
