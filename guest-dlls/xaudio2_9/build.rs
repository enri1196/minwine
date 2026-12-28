use std::path::PathBuf;

/// FAudio's core, which `cargo xtask guest-dlls` compiles from the pinned
/// archive before it builds the DLLs (D1421).
const FAUDIO: &str = "minwine_faudio";

fn main() {
    guest_build::configure(guest_build::Dll {
        image_base: 0x3ff8_1b00_0000,
        imports: &["ntdll", "kernelbase", "ucrtbase"],
    });
    link_faudio();
}

/// Link the library of this width. A host build of the guest sources, which
/// only checks types, links nothing.
fn link_faudio() {
    println!("cargo:rerun-if-env-changed=MINWINE_FAUDIO_DIR");
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set (.cargo/config.toml sets it)"));
    if env("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    let dir = PathBuf::from(env("MINWINE_FAUDIO_DIR")).join(env("TARGET"));
    let lib = dir.join(format!("lib{FAUDIO}.a"));
    println!("cargo:rerun-if-changed={}", lib.display());
    assert!(lib.is_file(), "{} is missing: `cargo xtask guest-dlls` makes it", lib.display());
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static={FAUDIO}");
}
