//! `cargo xtask nvapi-stage` (D1080): the pinned DXVK-NVAPI's x64
//! `nvapi64.dll`, verified, into the guest System32 the conformance runs use,
//! and the 32-bit `nvapi.dll` into the SysWOW64 beside it (D1170), with their
//! MIT licence and the source pointer beside the staged tree. The runtime shows
//! them only on a host with an NVIDIA card under NVIDIA's driver (D848).
//!
//! `cargo xtask nvapi-check` runs upstream's own unit tests, from the same
//! archive, under minwine.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::conformance::{self, Ended};
use crate::deps::{self, DxvkNvapi, PinnedFile};
use crate::guest;
use crate::m9;
use crate::util::{Result, copy_new};

/// Where `guest-dlls` puts minwine's DLLs and the conformance runs find
/// System32 (`--system32`).
const SYSTEM32: &str = "target/guest/system32";

/// Where the licence and the source pointer go with the staged DLL.
const LICENSES: &str = "target/guest/licenses/dxvk-nvapi";

/// The vendored licence files: the asset's `LICENSE`, byte for byte, and
/// minwine's source pointer.
const THIRD_PARTY: &str = "docs/third-party/dxvk-nvapi";
/// minwine's source pointer in [`THIRD_PARTY`], copied with the licence.
const SOURCE: &str = "SOURCE.txt";

/// Fetch the pinned archive if needed, check the DLLs' and the licence's
/// hashes, then copy them. A mismatch stops before anything is copied.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &deps::load(root)?.dxvk_nvapi, &root.join(SYSTEM32), &root.join(LICENSES))
}

/// [`stage`] into the System32 folder `dst` and the SysWOW64 beside it, the
/// licence into `lic` (D823's package build).
pub fn stage_into(root: &Path, nvapi: &DxvkNvapi, dst: &Path, lic: &Path) -> Result<()> {
    m9::fetch(root, &nvapi.archive)?;
    let unpacked = root.join(&nvapi.archive.unpack_dir);
    let dst32 = guest::syswow64(dst);
    let sets = [
        (unpacked.join(&nvapi.dll_dir), dst, &nvapi.dlls),
        (unpacked.join(&nvapi.dll32_dir), dst32.as_path(), &nvapi.dlls32),
    ];
    for (src, _, dlls) in &sets {
        for PinnedFile { name, sha256: want } in *dlls {
            let got = m9::sha256_of(&src.join(name))?;
            if got != *want {
                return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D1080)", src.join(name).display()));
            }
        }
    }
    let third = root.join(THIRD_PARTY);
    for PinnedFile { name, sha256: want } in &nvapi.licenses {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if got != *want {
            return Err(format!("{}: SHA-256 {got}, not the asset's (D1080)", path.display()));
        }
    }
    for (src, dst, dlls) in &sets {
        std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        for PinnedFile { name, .. } in *dlls {
            copy_new(&src.join(name), &dst.join(name))?;
        }
    }
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for name in nvapi.licenses.iter().map(|f| f.name.as_str()).chain([SOURCE]) {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!(
        "{}: staged {} DLLs into {}, {} into {} and the licence into {}",
        nvapi.archive.label(),
        nvapi.dlls.len(),
        dst.display(),
        nvapi.dlls32.len(),
        dst32.display(),
        lic.display()
    );
    Ok(())
}

/// The unit tests of upstream's test program, over mocks of DXVK,
/// vkd3d-proton, NVML and Vulkan: they need no card, no Vulkan driver and no
/// display. Without the argument the program queries the system's own GPUs
/// instead.
const UNIT_TESTS: &str = "[@unit-tests]";

/// How many test cases the pinned build's unit tests have.
const UNIT_TEST_CASES: u32 = 21;

const TESTS_TIMEOUT: Duration = Duration::from_secs(300);

/// Run the pinned archive's unit tests under minwine, in a prefix of their
/// own under `target/nvapi-check`. The program imports DXVK's and
/// vkd3d-proton's DLLs, so `dxvk-stage` and `vkd3d-stage` come first.
pub fn check(root: &Path) -> Result<()> {
    let nvapi = deps::load(root)?.dxvk_nvapi;
    m9::fetch(root, &nvapi.archive)?;
    let PinnedFile { name, sha256: want } = &nvapi.tests;
    let exe = root.join(&nvapi.archive.unpack_dir).join(&nvapi.dll_dir).join(name);
    let got = m9::sha256_of(&exe)?;
    if got != *want {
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
    println!("{} {name} {UNIT_TESTS}: {summary}", nvapi.archive.label());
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
        let nvapi = deps::load(&crate::util::root()).unwrap().dxvk_nvapi;
        assert!(!nvapi.dlls.iter().any(|f| f.name == nvapi.tests.name));
    }

    #[test]
    fn the_pin_the_dll_and_the_licence_agree() {
        let root = crate::util::root();
        let deps = deps::load(&root).unwrap();
        let nvapi = &deps.dxvk_nvapi;
        assert!(nvapi.archive.check_path.starts_with(&nvapi.dll_dir));
        assert!(m9::fetched(&deps).iter().any(|p| p.name == nvapi.archive.name));
        let all = || nvapi.dlls.iter().chain(&nvapi.dlls32);
        assert!(all().all(|f| f.name.ends_with(".dll")));
        // No name is a guest DLL of minwine's, an absent one (D735) or one
        // of DXVK's or vkd3d-proton's, so no other command overwrites a
        // staged DLL.
        let absent = crate::util::read(&root.join("docs/absent-dlls.txt")).unwrap();
        for PinnedFile { name, .. } in all() {
            let stem = name.trim_end_matches(".dll");
            assert!(!root.join("guest-dlls").join(stem).exists(), "{name}");
            assert!(!absent.lines().any(|l| l.trim() == name), "{name}");
            assert!(!deps.dxvk.dlls.iter().chain(&deps.vkd3d_proton.dlls).any(|d| d.name == *name), "{name}");
        }
        // The vendored licence is the asset's, byte for byte.
        let third = root.join(THIRD_PARTY);
        for PinnedFile { name, sha256 } in &nvapi.licenses {
            assert_eq!(m9::sha256_of(&third.join(name)).unwrap(), *sha256, "{name}");
        }
        // The source pointer names each DLL's hash.
        let source = crate::util::read(&third.join(SOURCE)).unwrap();
        assert!(all().all(|f| source.contains(&f.sha256)));
    }
}
