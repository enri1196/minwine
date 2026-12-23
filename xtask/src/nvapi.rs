//! `cargo xtask nvapi-stage` (D1080): DXVK-NVAPI 0.9.3's x64 `nvapi64.dll`,
//! verified, into the guest System32 the conformance runs use, with its MIT
//! licence and the source pointer beside the staged tree. The runtime shows
//! it only on a host with an NVIDIA card under NVIDIA's driver (D848).
//!
//! `cargo xtask nvapi-check` runs upstream's own unit tests, from the same
//! archive, under minwine.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::conformance::{self, Ended};
use crate::m9;
use crate::util::{Result, copy_new};

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// Where the licence and the source pointer go with the staged DLL.
const LICENSES: &str = "target/guest/licenses/dxvk-nvapi";

/// The archive's directory of 64-bit DLLs, under the pin's unpack
/// directory.
const X64: &str = "x64";

/// The DLL staged from `x64/` and its SHA-256. `nvofapi64.dll` (optical
/// flow) is not staged.
pub const DLLS: [(&str, &str); 1] =
    [("nvapi64.dll", "b22c6acdbae08a4ff97fe846e55afb40d9730a6eec7026bfbe54bcf96607c42d")];

/// The vendored licence files: the asset's `LICENSE`, byte for byte, and
/// minwine's source pointer.
const THIRD_PARTY: &str = "docs/third-party/dxvk-nvapi";
pub const LICENSE_FILES: [(&str, Option<&str>); 2] =
    [("LICENSE", Some("0f2092e013b5d234835ad2ac04e382fe67eca8810424ba157d527280e062f02c")), ("SOURCE.txt", None)];

/// Fetch the pinned archive if needed, check the DLL's and the licence's
/// hash, then copy them. A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst`, the licence into `lic` (D823's
/// package build).
pub fn stage_into(root: &Path, dst: &Path, lic: &Path) -> Result<()> {
    m9::fetch(root, &m9::DXVK_NVAPI)?;
    let src = root.join(m9::DXVK_NVAPI.unpack_dir).join(X64);
    for (name, want) in DLLS {
        let got = m9::sha256_of(&src.join(name))?;
        if got != want {
            return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D1080)", src.join(name).display()));
        }
    }
    let third = root.join(THIRD_PARTY);
    for (name, want) in LICENSE_FILES {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if want.is_some_and(|w| w != got) {
            return Err(format!("{}: SHA-256 {got}, not the asset's (D1080)", path.display()));
        }
    }
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for (name, _) in DLLS {
        copy_new(&src.join(name), &dst.join(name))?;
    }
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for (name, _) in LICENSE_FILES {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!(
        "{}: staged {} DLL into {} and the licence into {}",
        m9::DXVK_NVAPI.name,
        DLLS.len(),
        dst.display(),
        lic.display()
    );
    Ok(())
}

/// Upstream's test program in `x64/` and its SHA-256. It links DXVK-NVAPI's
/// code rather than loading `nvapi64.dll`, and is never staged or shipped.
const TESTS: (&str, &str) = ("nvapi64-tests.exe", "0215e665f04ef60786f269e1ec3560db6c8966209e556d4a204dbcb1c9966dfa");

/// Its unit tests, over mocks of DXVK, vkd3d-proton, NVML and Vulkan: they
/// need no card, no Vulkan driver and no display. Without the argument the
/// program queries the system's own GPUs instead.
const UNIT_TESTS: &str = "[@unit-tests]";

/// How many test cases the pinned build's unit tests have.
const UNIT_TEST_CASES: u32 = 21;

const TESTS_TIMEOUT: Duration = Duration::from_secs(300);

/// Run the pinned archive's unit tests under minwine, in a prefix of their
/// own under `target/nvapi-check`. The program imports DXVK's and
/// vkd3d-proton's DLLs, so `dxvk-stage` and `vkd3d-stage` come first.
pub fn check(root: &Path) -> Result<()> {
    m9::fetch(root, &m9::DXVK_NVAPI)?;
    let (name, want) = TESTS;
    let exe = root.join(m9::DXVK_NVAPI.unpack_dir).join(X64).join(name);
    let got = m9::sha256_of(&exe)?;
    if got != want {
        return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D1080)", exe.display()));
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    crate::util::run(Command::new(cargo).current_dir(root).args(["build", "-p", "cli"]))?;
    let dir = root.join("target/nvapi-check");
    let _ = std::fs::remove_dir_all(&dir);
    let work = dir.join("work");
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let (out, err) = (dir.join("stdout"), dir.join("stderr"));
    let create = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    let mut child = Command::new(root.join("target/debug/minwine"))
        .arg("run")
        .arg("--prefix")
        .arg(dir.join("prefix"))
        .arg("--system32")
        .arg(root.join(SYSTEM32))
        .arg("--work-dir")
        .arg(&work)
        .arg(&exe)
        .arg(UNIT_TESTS)
        .current_dir(&work)
        .stdin(Stdio::null())
        .stdout(create(&out)?)
        .stderr(create(&err)?)
        .process_group(0)
        .spawn()
        .map_err(|e| format!("minwine: {e}"))?;
    let pgid = child.id();
    let ended = conformance::run_bounded(&mut child, TESTS_TIMEOUT)?;
    conformance::kill_exact(&conformance::leftovers(&work, Some(pgid)));
    let text = std::fs::read(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let summary = verdict(&ended, &String::from_utf8_lossy(&text))
        .map_err(|e| format!("{name} {UNIT_TESTS}: {e}; stdout and stderr in {}", dir.display()))?;
    println!("{} {name} {UNIT_TESTS}: {summary}", m9::DXVK_NVAPI.name);
    Ok(())
}

/// The test program's summary line, if it passed: exit code 0 and Catch2's
/// `All tests passed (N assertions in M test cases)` for every unit test. An
/// exit code alone would also pass a run that matched fewer tests.
fn verdict(ended: &Ended, stdout: &str) -> Result<String> {
    let summary = stdout.lines().map(str::trim).rfind(|l| l.starts_with("All tests passed ("));
    match (ended, summary) {
        (Ended::Exit(0), Some(s)) if s.ends_with(&format!(" assertions in {UNIT_TEST_CASES} test cases)")) => {
            Ok(s.to_string())
        }
        (Ended::Exit(0), Some(s)) => Err(format!("not {UNIT_TEST_CASES} test cases: {s}")),
        (Ended::Exit(0), None) => Err("exit code 0 without `All tests passed`".into()),
        _ => Err(format!("ended with {ended}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_passing_run_of_the_unit_tests_counts() {
        let passed = "Randomness seeded to: 1\r\n===\r\nAll tests passed (31652 assertions in 21 test cases)\r\n\r\n";
        assert_eq!(verdict(&Ended::Exit(0), passed).unwrap(), "All tests passed (31652 assertions in 21 test cases)");
        assert!(verdict(&Ended::Exit(1), passed).is_err());
        assert!(verdict(&Ended::Signal(11), passed).is_err());
        assert!(verdict(&Ended::TimedOut(TESTS_TIMEOUT), passed).is_err());
        assert!(verdict(&Ended::Exit(0), "All tests passed (4 assertions in 1 test case)\r\n").is_err());
        assert!(verdict(&Ended::Exit(0), "No tests ran\r\n").is_err());
        assert!(verdict(&Ended::Exit(0), "").is_err());
        // The pinned program is not among the staged DLLs.
        assert!(TESTS.1.len() == 64 && !DLLS.iter().any(|(n, _)| *n == TESTS.0));
    }

    #[test]
    fn the_pin_the_dll_and_the_licence_agree() {
        assert!(m9::DXVK_NVAPI.check_path.starts_with(X64));
        assert!(m9::PINS.iter().any(|p| p.name == m9::DXVK_NVAPI.name));
        for (name, hash) in DLLS {
            assert!(name.ends_with(".dll") && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        // The name is no guest DLL of minwine's, no absent one (D735) and
        // none of DXVK's or vkd3d-proton's, so no other command overwrites
        // the staged DLL.
        let root = crate::util::root();
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        for (name, _) in DLLS {
            let stem = name.trim_end_matches(".dll");
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
            assert!(!crate::dxvk::DLLS.iter().chain(&crate::vkd3d::DLLS).any(|(d, _)| *d == name), "{name}");
        }
        // The vendored licence is the asset's, byte for byte.
        for (name, hash) in LICENSE_FILES {
            let got = m9::sha256_of(&root.join(THIRD_PARTY).join(name)).unwrap();
            if let Some(h) = hash {
                assert_eq!(got, h, "{name}");
            }
        }
    }
}
