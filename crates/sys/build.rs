//! Links FAudio's core archive (M9 Task 34, D550 item 3): `libFAudio-core.a`
//! from the pinned prefix `cargo xtask faudio-build` installs, never a system
//! FAudio. `.cargo/config.toml` names the directory (`MINWINE_FAUDIO_LIBDIR`,
//! forced like SDL's `PKG_CONFIG_LIBDIR`). The archive needs SDL3's symbols,
//! and `sdl3-sys` (a dependency of this crate) links the pinned static SDL3
//! after this crate's native libraries, which is the order D550 asks for.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=MINWINE_FAUDIO_LIBDIR");
    println!("cargo:rerun-if-changed=build.rs");
    let dir = match std::env::var_os("MINWINE_FAUDIO_LIBDIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/deps/faudio-26.11/lib"),
    };
    let lib = dir.join("libFAudio-core.a");
    // Relink when `faudio-build` remakes the archive.
    println!("cargo:rerun-if-changed={}", lib.display());
    if !lib.is_file() {
        panic!("{} is missing: run `cargo xtask sdl-build` and `cargo xtask faudio-build` first", lib.display());
    }
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=FAudio-core");
}
