//! `cargo xtask window-cases [--windows own|sdl] [case...]`: every conformance
//! case that needs a window, under minwine's own windows and under SDL's
//! (`docs/plans/wayland-without-sdl-tasks.md`, T33).
//!
//! The list is made of the cases with the `nested-wayland` profile. They run on
//! a headless sway of the run's own, which has a virtual keyboard and pointer,
//! so a window gets a focus as on a desktop. A case that cannot pass there
//! stands in [`LEFT_OUT`] with its reason; without one, a new case runs and has
//! to pass with both.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::conformance::{self, Exec};
use crate::m9check::Profile;
use crate::oracle::{self, Case};
use crate::util::{self, Result};
use crate::{bench, sway, wayland};

/// `case | own, sdl or both | reason`, one a line.
const LEFT_OUT: &str = "tests/conformance/window-cases.txt";
/// The values of `MINWINE_WINDOWS` (D1648).
const BACKENDS: [&str; 2] = ["own", "sdl"];
const LIMIT: Duration = Duration::from_secs(10);

/// A case not run with one backend or either.
#[derive(Debug, PartialEq, Eq)]
struct LeftOut {
    case: String,
    windows: String,
    reason: String,
}

fn left_out(text: &str) -> Result<Vec<LeftOut>> {
    let mut out: Vec<LeftOut> = Vec::new();
    for (n, line) in util::data_lines(text) {
        let fields: Vec<&str> = line.splitn(3, '|').map(str::trim).collect();
        let [case, windows, reason] = fields[..] else {
            return Err(format!("{LEFT_OUT}:{n}: expected case | own, sdl or both | reason"));
        };
        if !(windows == "both" || BACKENDS.contains(&windows)) || reason.is_empty() {
            return Err(format!("{LEFT_OUT}:{n}: {case}: own, sdl or both, and a reason"));
        }
        if out.iter().any(|l| l.case == case) {
            return Err(format!("{LEFT_OUT}:{n}: {case} is there twice"));
        }
        out.push(LeftOut { case: case.into(), windows: windows.into(), reason: reason.into() });
    }
    Ok(out)
}

/// Every line of the list is about a case that would run.
fn check(list: &[LeftOut], cases: &[&Case]) -> Result<()> {
    match list.iter().find(|l| !cases.iter().any(|c| c.name == l.case)) {
        Some(l) => Err(format!("{LEFT_OUT}: {} is no case with the nested-wayland profile", l.case)),
        None => Ok(()),
    }
}

pub fn run(root: &Path, windows: Option<&str>, only: &[String]) -> Result<()> {
    let backends: Vec<&str> = match windows {
        None => BACKENDS.to_vec(),
        Some(w) if BACKENDS.contains(&w) => vec![w],
        Some(w) => return Err(format!("--windows takes own or sdl, not {w:?}")),
    };
    let all = oracle::load_cases(root, &[])?;
    let cases: Vec<&Case> = all.iter().filter(|c| c.host.profiles.contains(&Profile::NestedWayland)).collect();
    if let Some(n) = only.iter().find(|n| !cases.iter().any(|c| c.name == **n)) {
        return Err(format!("{n} is no case with the nested-wayland profile"));
    }
    let list = left_out(&util::read(&root.join(LEFT_OUT))?)?;
    check(&list, &cases)?;
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "-p", "cli"]))?;
    let minwine = root.join("target/debug/minwine");
    let mut failed = Vec::new();
    for windows in backends {
        let dir = root.join("target/window-cases").join(windows);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let options = sway::Options { size: (1920, 1080), floating: true, ..sway::Options::default() };
        let compositor = bench::Compositor::start(&dir, &options)?;
        let sway = compositor.sway.as_ref().expect("started");
        let _keyboard = wayland::Keyboard::hold(&sway.socket(), LIMIT)?;
        let mut pointer = wayland::hold_pointer(&sway.socket(), LIMIT)?;
        pointer.motion(5.0, 5.0, LIMIT)?;
        let mut passed = 0;
        for case in &cases {
            let name = &case.name;
            if !only.is_empty() && !only.contains(name) {
                continue;
            }
            // A case that is named runs all the same.
            if only.is_empty()
                && let Some(l) = list.iter().find(|l| l.case == *name && (l.windows == windows || l.windows == "both"))
            {
                println!("{windows} {name}: left out: {}", l.reason);
                continue;
            }
            let mut env_set = sway.client_env();
            env_set.push(("MINWINE_WINDOWS".into(), windows.into()));
            let exec = Exec {
                outs: dir.join("cases").join(name),
                env_remove: sway::removed_vars(),
                env_set,
                keep_prefix: false,
            };
            let diffs = conformance::run_once(root, &minwine, case, &exec).unwrap_or_else(|e| vec![e]);
            if diffs.is_empty() {
                passed += 1;
                println!("{windows} {name}: ok");
                // The prefixes of all cases would fill the disk.
                let _ = std::fs::remove_dir_all(&exec.outs);
            } else {
                println!("{windows} {name}: FAILED\n  {}", diffs.join("\n  "));
                failed.push(format!("{windows} {name}"));
            }
        }
        println!("{windows}: {passed} passed");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("window-cases: {} failed: {}", failed.len(), failed.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_a_case_a_backend_and_a_reason() {
        let l = left_out("# why\na | both | needs a desktop\nb | sdl | a | b\n").unwrap();
        assert_eq!((l[0].windows.as_str(), l[1].reason.as_str()), ("both", "a | b"));
        for bad in ["a", "a | both", "a | both | ", "a | x11 | no", "a | own | x\na | sdl | y"] {
            assert!(left_out(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_list_is_about_cases_that_need_a_window() {
        let root = util::root();
        let all = oracle::load_cases(&root, &[]).unwrap();
        let cases: Vec<&Case> = all.iter().filter(|c| c.host.profiles.contains(&Profile::NestedWayland)).collect();
        check(&left_out(&util::read(&root.join(LEFT_OUT)).unwrap()).unwrap(), &cases).unwrap();
        assert!(cases.len() > 100);
    }
}
