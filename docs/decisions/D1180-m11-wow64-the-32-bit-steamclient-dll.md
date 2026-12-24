# D1180. M11 WoW64: the 32-bit steamclient.dll is the 64-bit bridge built for i686, with thunks of its own and copies of what the client answers with pointers to (amends D787, D788, D1045, D1053)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1183
- **Superseded by:** —

**Decision.** A 32-bit game's `steam_api.dll` gets a `steamclient.dll` that is
the crate `guest-dlls/steamclient64` built for i686. Everything the 64-bit bridge
forwards, it forwards. The host side stays one: the same extension, the same
engine and the same 64-bit `steamclient.so`. Only the 32-bit DLL knows that the
game is a 32-bit one.

**Context.** A 32-bit guest runs in a 64-bit host process (D1125), so the client
is the user's 64-bit `steamclient.so` for it too, and its memory is the game's
memory. Four things differ from a 64-bit game:

- the methods are `__thiscall`, and the method pops its arguments;
- a pointer inside a struct or an array of the game's takes 4 bytes;
- what the client answers with a pointer to lies above 4 GiB, where the game
  cannot read;
- a 32-bit game calls back with `__thiscall` methods and `__cdecl` functions.

**How it is built.**

1. **The thunks are generated twice** from `api/steam/interfaces.txt`:
   `thunks.rs` for x64 and `thunks_x86.rs` for x86, where each parameter is as
   wide as the method's. The description says for every argument whether it takes
   one stack word or two (`int`, `i64`), and what is a text, a handle or an array
   of pointers.
2. **The widths are checked against Valve's.** The test
   `the_thunks_pop_what_valves_do` compares the bytes each method pops with the
   `ret n` of the same slot in Valve's 32-bit `steamclient.dll`
   (`docs/m11-evidence/steam-layer/steamclient32-pops.txt`). A wrong width would
   leave the game's stack wrong after the call, far from its cause.
3. **The struct layouts need no third table.** 32-bit Windows lays out the
   callback and argument structs as 64-bit Windows does (8-byte packing, 8-byte
   aligned 64-bit numbers), except for the few with pointers. Those have their own
   (`X86_CALLBACKS`). `cargo xtask steam-gen --layouts` has clang compute every
   size and offset for the three targets and compares.
4. **The hand-written part is shared.** `lib.rs` is one file for both. `x86.rs`
   has what only a 32-bit game needs:
   - arrays of pointers, tag lists and networking options are widened for the
     call;
   - a text or a `gameserveritem_t` a method returns is copied. The copy keeps
     one address for each of the client's, and stays for the life of the process;
   - a callback's struct is copied into the game's heap, with the texts and the
     picture it points to, until `Steam_FreeLastCallback`;
   - an `HServerListRequest` is a small number;
   - a networking message is one of the DLL's own, 208 bytes. The client's is
     released as soon as it is copied. A message the game sends is copied into one
     the client allocates.
5. **Three operations of the Steam extension** read and write the client's memory
   for the DLL: `CLIENT_READ` (14), `CLIENT_TEXT` (15) and `CLIENT_WRITE` (16).
   Guest memory calls stop at the guest's address range, so these go through
   `steam-sys`, where the kernel makes the copy: an address that is not there is an
   error, not a crash.
6. **`MinwineExtension` is open to 32-bit code** (`crates/nt-abi/src/wow64.rs`):
   its block has 8-byte slots in both widths, so nothing is converted. This is for
   every extension; the core knows nothing of Steam (D837).

**What was observed, and what is inferred.**

- The message's layout on x86 (the identity at 12, the functions at 176 and 180,
  the lane at 200) is that of Valve's own allocator in the 32-bit
  `steamclient.dll`.
- The bytes every method pops are read from the same DLL, except the slots its
  evidence file lists.
- That Windows' client keeps a returned text at one address as long as the text
  is the same is inferred. The copies behave so.
- No 32-bit Windows run was made.

**Checks.** `cargo xtask steam-check --x86 --bridge` runs the bridge's probe as a
32-bit program. On 2026-12-24 it gave the 64-bit probe's 133 lines, line for line,
against the same running client, as app 480 and in the throwaway prefix. The probe
writes nothing to the account that the 64-bit one does not.

**Consequences.**

- An interface or a callback added to the description serves both widths, or the
  generator refuses it.
- An old game's interface versions are D1182's.
- A game that writes into a text the client returned changes only its copy.

**Ruled out.**

- Loading the user's 32-bit `steamclient.so`: a 64-bit process cannot.
- A second hand-written DLL, or conversions in the host engine: the engine would
  have to know the width of each caller, and the copies must lie in the game's
  heap.
- Refusing a method because it has a pointer in it.
