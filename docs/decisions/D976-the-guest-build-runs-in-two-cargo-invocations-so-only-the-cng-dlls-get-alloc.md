# D976. The guest build runs in two cargo invocations, so only the cng DLLs get `alloc` (amends D971)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

xtask builds the guest workspace in two cargo invocations on the same
target directory: first the guest packages whose normal dependencies
reach `crates/cng`, then `--workspace` without them. cng's RustCrypto
closure turns on `alloc` features, and cargo unifies features only among
the packages of one invocation, so those features now stay among the cng
DLLs. `rtl` keeps `md-5` as a normal dependency (D971's
`md5::block_api::compress`), and ntdll and every other DLL link it without
`alloc`. The refusing global allocators that D971 added to combase,
comctl32, msvcp140 and icacls for that reason are taken out again. The
user chose this on 2026-12-18 ("Split the build"), after asking that the
existing crypto crates be reused rather than MD5 written by hand.

## Why the features leaked

`cargo tree -e features` over the guest workspace (2026-12-18):

- `hybrid-array/alloc` is turned on by `ml-dsa`'s `alloc` feature, which
  the workspace entry asks for; `zeroize/alloc` by `rsa`, `dsa` and `der`.
  All of them are dependencies of `crates/cng` only.
- The guest packages that link cng are advapi32, bcrypt and
  bcryptprimitives. All three already have an allocator (bcrypt its real
  one, D623; the others D682 item 3's refusing one).
- `cargo tree -p ntdll` alone, and all other guest members together
  without those three, resolve neither crate with `alloc` (crypt32 with
  its `dpapi` feature included). With bcrypt added, `zeroize/alloc`
  returns.
- `xtask/src/guest.rs`'s `build_dlls_into` ran one `cargo build` over the
  whole workspace, so `alloc` reached every DLL that links `rtl`.
  rustc then asks such a DLL for a global allocator ("no global memory
  allocator found"), which is why D971 added the four markers.

## What changes

- `build_dlls_into` reads the group from `cargo metadata`'s resolve graph
  (the workspace members whose normal dependencies reach `cng`), so a DLL
  that starts to use cng joins the group by itself. It runs `cargo build
  -p <group>` and then `cargo build --workspace --exclude <group>`, each
  with the same `--release`, `--target-dir` and `adjust` hook (D823's
  package build passes `--locked`, its remapped flags and stripped
  symbols; the metadata query takes the hook too). The copy step is
  unchanged. `guest-dlls`, `package`, `bench` and `steam-check` all build
  through it.
- rustc asks for the allocator in `cargo check` as well, so guest clippy
  over the whole workspace in one run fails on the same DLLs. `cargo xtask
  guest-clippy [--target TRIPLE]` runs clippy `-D warnings` in the same two
  selections (default target `x86_64-unknown-linux-gnu`); CI's guest
  clippy step uses it. A clippy run with `-p` over packages of one side
  only (m9-validation's `-p ntdll -p kernelbase`) stays as it is.
- `cargo xtask check-guest-binaries` also fails if any crate resolves an
  `alloc` feature in the second selection (`cargo tree -e normal -f '{p}
  [{f}]' --workspace --exclude <group>`). That covers `zeroize` and
  `hybrid-array` and any later crate. The check costs two cargo queries
  and no build; it uses cargo's own resolver on the selection the build
  uses, where an `xtask` test over `cargo metadata` could not see it:
  metadata resolves features for the whole workspace at once. Before it
  was added, nothing in the second selection had an `alloc` feature.

## Options rejected

- **A cng feature alone** (bcrypt turning on a feature of cng that pulls
  in the `alloc` crates): features still unify across one `cargo build`,
  so `alloc` would still reach ntdll whenever bcrypt is in the same
  invocation.
- **A second guest workspace** for the crypto DLLs: two lockfiles, two
  sets of pins to keep in step, and the shared crates (guest-common,
  guest-build, rtl) built under both; more to maintain than a second
  invocation of the same workspace.
- **Keeping the markers:** each DLL that links `rtl` and has no
  allocator of its own would need one, for a cause outside it; the next
  such DLL would fail to link the same way.
- **A hand-written MD5 block function** in `rtl` (no dependencies, `md-5`
  as a dev-dependency for the tests): the user asked for the existing
  RustCrypto base to be reused, and the split makes that possible.

## Consequences

- A guest DLL installs `explicit_allocators_only!()` only when it uses
  `alloc` itself; D682 item 3 is unchanged.
- A DLL that starts to reach cng moves to the first invocation and gets
  `alloc` there; it needs an allocator then, as advapi32 and
  bcryptprimitives have.
- A non-cng DLL that wants a crate's `alloc` feature fails
  `check-guest-binaries`; it is a new decision, since every DLL of the
  second selection would then link `alloc`.
- `cargo tree -p rtl` in the guest workspace is not a build selection:
  `rtl` is not a member, and cargo then resolves the whole workspace.
