//! `cargo xtask gamepad-db [--check] [--commit <sha> --sha256 <hash>]`
//! (M9 Task 29, D455): the pinned SDL_GameControllerDB's Linux mappings,
//! vendored as the generated file `crates/sys/data/gamecontrollerdb-linux.txt`
//! with its licence beside it.
//!
//! The command downloads `gamecontrollerdb.txt` and `LICENSE` at the pinned
//! commit into `target/downloads/` (a copy already there with the right hash
//! is reused), refuses either unless its SHA-256 matches, keeps the mapping
//! lines whose `platform:` field is `Linux` in their upstream order, and
//! writes them under a header naming the source, commit, upstream hash,
//! licence and this command. `--check` regenerates both files the same way
//! and compares them with the committed ones. Updating the pin is this
//! command with `--commit` and `--sha256`, the constants below changed to
//! match, and a decision amending D455.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{self, Result};

/// The upstream repository.
const REPO: &str = "https://github.com/mdqinc/SDL_GameControllerDB";
/// Raw files at a commit: `<RAW>/<commit>/<file>`.
const RAW: &str = "https://raw.githubusercontent.com/mdqinc/SDL_GameControllerDB";
/// The pinned commit (D455, 2026-11-26).
pub const COMMIT: &str = "01af257a606ebec9b932f274129c383873bbda67";
/// SHA-256 of `gamecontrollerdb.txt` at [`COMMIT`].
pub const DB_SHA256: &str = "70215ee73f266b91e863fe42bd798bd5a1cee471932748c6660d9c9b97b96c7c";
/// SHA-256 of `LICENSE` at [`COMMIT`]. A licence that changes stops the
/// command: the new text needs its own look and decision.
pub const LICENSE_SHA256: &str = "97f35b302b361680ec1e891e95d2d52097bb95abff361434916d99dc1305f127";

/// The generated mapping file and its licence (D455).
pub const OUTPUT: &str = "crates/sys/data/gamecontrollerdb-linux.txt";
pub const LICENSE_OUTPUT: &str = "crates/sys/data/gamecontrollerdb-LICENSE.txt";

/// `cargo xtask gamepad-db [--check] [--commit <sha> --sha256 <hash>]`.
pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let mut check = false;
    let (mut commit, mut sha256) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--check" => check = true,
            "--commit" => commit = Some(it.next().ok_or("--commit needs a commit id")?.clone()),
            "--sha256" => sha256 = Some(it.next().ok_or("--sha256 needs a hash")?.clone()),
            other => return Err(format!("usage: gamepad-db [--check] [--commit <sha> --sha256 <hash>], not {other}")),
        }
    }
    let (commit, sha256) = match (commit, sha256) {
        (None, None) => (COMMIT.to_string(), DB_SHA256.to_string()),
        (Some(c), Some(h)) => (c, h),
        _ => return Err("gamepad-db: --commit and --sha256 go together".into()),
    };
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("gamepad-db: {commit} is not a full commit id"));
    }
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("gamepad-db: {sha256} is not a SHA-256"));
    }
    let db = fetch(root, &commit, "gamecontrollerdb.txt", &sha256)?;
    let license = fetch(root, &commit, "LICENSE", LICENSE_SHA256)?;
    let rendered = render(&util::read(&db)?, &commit, &sha256)?;
    let license_text = util::read(&license)?;
    let (out, license_out) = (root.join(OUTPUT), root.join(LICENSE_OUTPUT));
    if check {
        if util::read(&out).unwrap_or_default() != rendered {
            return Err(format!("{OUTPUT} is stale: run `cargo xtask gamepad-db`"));
        }
        if util::read(&license_out).unwrap_or_default() != license_text {
            return Err(format!("{LICENSE_OUTPUT} is stale: run `cargo xtask gamepad-db`"));
        }
        println!("gamepad-db: ok");
        return Ok(());
    }
    util::write(&out, &rendered)?;
    util::write(&license_out, &license_text)?;
    println!("wrote {OUTPUT} and {LICENSE_OUTPUT}");
    Ok(())
}

/// The upstream `file` at `commit` in `target/downloads/`, downloaded unless
/// a copy with hash `sha256` is there; refused (and removed) unless its
/// hash is `sha256`.
fn fetch(root: &Path, commit: &str, file: &str, sha256: &str) -> Result<PathBuf> {
    let downloads = root.join("target/downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| format!("{}: {e}", downloads.display()))?;
    let local = downloads.join(format!("gamecontrollerdb-{commit}-{file}"));
    if local.exists() && crate::corpus::sha256(&local)? == sha256 {
        return Ok(local);
    }
    let url = format!("{RAW}/{commit}/{file}");
    util::run(Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&local).arg(&url))?;
    let got = crate::corpus::sha256(&local)?;
    if got != sha256 {
        let _ = std::fs::remove_file(&local);
        return Err(format!("{url}: SHA-256 {got} does not match the pin {sha256}"));
    }
    println!("gamepad-db: verified {file} at {commit} ({sha256})");
    Ok(local)
}

/// Is `line` a mapping for Linux: a mapping line (GUID, name, then fields)
/// with a `platform:Linux` field?
fn linux_mapping(line: &str) -> bool {
    let line = line.trim_end_matches('\r');
    !line.starts_with('#') && line.split(',').skip(2).any(|f| f.trim() == "platform:Linux")
}

/// The generated file: the header, then the Linux mapping lines of `db` in
/// their upstream order.
fn render(db: &str, commit: &str, sha256: &str) -> Result<String> {
    let lines: Vec<&str> = db.lines().filter(|l| linux_mapping(l)).map(|l| l.trim_end_matches('\r')).collect();
    if lines.is_empty() {
        return Err("gamepad-db: the upstream file has no platform:Linux mapping".into());
    }
    let mut s = String::new();
    s.push_str("# SDL_GameControllerDB: the Linux mappings (D455). Generated: never edit by hand.\n");
    s.push_str(&format!("# Source: {REPO}\n"));
    s.push_str(&format!("# Commit: {commit}\n"));
    s.push_str(&format!("# Upstream gamecontrollerdb.txt SHA-256: {sha256}\n"));
    s.push_str("# Licence: Zlib, in gamecontrollerdb-LICENSE.txt beside this file\n");
    s.push_str("# Command: cargo xtask gamepad-db (`--check` regenerates and compares)\n");
    s.push_str(&format!("# Lines: {} mappings whose platform field is Linux, in upstream order\n", lines.len()));
    for l in lines {
        s.push_str(l);
        s.push('\n');
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_linux_mapping_lines_are_kept_in_order() {
        let db = "# Game Controller DB\n\n# Windows\n\
                  0300,Pad W,a:b0,platform:Windows,\n\
                  0301,Pad L1,a:b0,platform:Linux,\n\
                  # platform:Linux in a comment\n\
                  0302,Pad M,a:b0,platform:Mac OS X,\n\
                  0303,Pad L2,a:b1,platform:Linux,\r\n";
        let out = render(db, COMMIT, DB_SHA256).unwrap();
        let body: Vec<&str> = out.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(body, ["0301,Pad L1,a:b0,platform:Linux,", "0303,Pad L2,a:b1,platform:Linux,"]);
        assert!(out.contains(COMMIT) && out.contains(DB_SHA256) && out.contains("# Lines: 2 "));
        assert!(render("# nothing\n", COMMIT, DB_SHA256).is_err());
    }
}
