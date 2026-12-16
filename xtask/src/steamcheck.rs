//! `cargo xtask steam-check` (D787 slice 1, D788 slice 2): `SteamAPI_Init`
//! as app 480 (Spacewar, Valve's test app) under minwine, through the
//! user's own signed-in Steam client, then a read-only request
//! (`ISteamUtils::CheckFileSignature`) whose callback and call result come
//! back through `SteamAPI_RunCallbacks`.
//!
//! - The `steam_api64.dll` is Valve's, from a local game: the path in
//!   `MINWINE_STEAM_API64`, else a short list of known install paths. The
//!   Steam library folder is never scanned.
//! - It is copied, read-only, into `target/steam-check/` beside
//!   `m11_steam_init.exe` and a `steam_appid.txt` of 480, and the program
//!   runs there with `SteamAppId=480`: no run writes into a game folder.
//! - Skipped, not failed, when no DLL is found, when no Steam client is
//!   running, or when it runs in another network namespace (the client's
//!   IPC is a loopback TCP connection, D787 §2).
//!
//! The program prints relations only (never the Steam ID or the account),
//! and so does this runner. It is a manual check: CI has no Steam.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::util::{self, Result};

/// Known copies of a `steam_api64.dll` whose SDK the description covers
/// (SteamClient023, SteamUser023, SteamUtils010), below the Steam library.
const KNOWN: [&str; 1] = ["steamapps/common/Deadlock/game/bin/win64/steam_api64.dll"];

/// The lines a good run prints, in order.
const EXPECTED: [&str; 24] = [
    // D900: what minwine's steam.exe holds while the game runs.
    "steam-events: yes",
    "steam-window: yes",
    "app-running: yes",
    "load: ok",
    "init: ok",
    "user-interface: yes",
    "utils-interface: yes",
    "logged-on: yes",
    "steam-id-valid: yes",
    "app-id-is-480: yes",
    "warning-hook: set",
    "check-file-signature-call: yes",
    "call-completed-callback: yes",
    "check-file-signature-result: yes",
    // D915: the four interfaces Clair Obscur needs.
    "remote-storage-interface: yes",
    "cloud-file-count: yes",
    "matchmaking-interface: yes",
    "favorite-count: yes",
    "networking-interface: yes",
    "p2p-poll: done",
    "servers-interface: yes",
    "lan-request: yes",
    "lan-refresh-complete: yes",
    "shutdown: done",
];

/// How long one run may take.
const TIMEOUT: Duration = Duration::from_secs(90);

/// The host pid of a running Steam client, from `~/.steam/steam.pid`.
fn steam_pid(home: &Path) -> Option<i32> {
    let pid: i32 = std::fs::read_to_string(home.join(".steam/steam.pid")).ok()?.trim().parse().ok()?;
    Path::new(&format!("/proc/{pid}")).exists().then_some(pid)
}

/// The DLL to test: `MINWINE_STEAM_API64`, else the first known path.
fn find_dll(home: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MINWINE_STEAM_API64") {
        return Some(PathBuf::from(p));
    }
    let library = home.join(".local/share/Steam");
    KNOWN.iter().map(|k| library.join(k)).find(|p| p.is_file())
}

/// Whether the lines of a run's output are exactly the good ones.
fn verdict(stdout: &str) -> std::result::Result<(), String> {
    let lines: Vec<&str> = stdout.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    if lines == EXPECTED {
        return Ok(());
    }
    let first_bad = EXPECTED.iter().zip(&lines).position(|(e, l)| e != l).unwrap_or(lines.len().min(EXPECTED.len()));
    Err(format!("expected {:?} at line {}", EXPECTED.get(first_bad), first_bad + 1))
}

/// A minwine line about the bridge, with no long number in it (a Steam
/// ID is 17 digits).
fn bridge_line(l: &str) -> bool {
    let longest = l.split(|c: char| !c.is_ascii_digit()).map(str::len).max().unwrap_or(0);
    l.starts_with("minwine") && l.to_ascii_lowercase().contains("steam") && longest < 10
}

fn skip(why: &str) -> Result<()> {
    println!("steam-check: skipped: {why}");
    Ok(())
}

pub fn run(root: &Path) -> Result<()> {
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
    let Some(pid) = steam_pid(&home) else { return skip("no Steam client is running (~/.steam/steam.pid)") };
    let ns = |p: &str| std::fs::read_link(p).ok();
    if ns("/proc/self/ns/net") != ns(&format!("/proc/{pid}/ns/net")) {
        return skip("the Steam client is in another network namespace");
    }
    let Some(dll) = find_dll(&home) else {
        return skip("no steam_api64.dll (set MINWINE_STEAM_API64 to one)");
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "-q", "-p", "cli"]))?;
    crate::guest::build_dlls(root, false)?;
    crate::guest::build_progs(root)?;

    let dir = root.join("target/steam-check");
    let app = dir.join("app");
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).map_err(|e| e.to_string())?;
    let copy = app.join("steam_api64.dll");
    std::fs::copy(&dll, &copy).map_err(|e| format!("{}: {e}", dll.display()))?;
    let mut perms = std::fs::metadata(&copy).map_err(|e| e.to_string())?.permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&copy, perms).map_err(|e| e.to_string())?;
    std::fs::write(app.join("steam_appid.txt"), "480\n").map_err(|e| e.to_string())?;
    let exe = app.join("m11_steam_init.exe");
    std::fs::copy(root.join("target/guest-progs/m11_steam_init.exe"), &exe).map_err(|e| e.to_string())?;
    println!("steam-check: {} copied read-only into {}", dll.display(), app.display());

    let mut child = Command::new(root.join("target/debug/minwine"))
        .arg("run")
        .arg("--steam")
        .arg("--console=none")
        .arg("--prefix")
        .arg(dir.join("prefix"))
        .arg("--system32")
        .arg(root.join("target/guest/system32"))
        .args(["--env", "SteamAppId=480"])
        .arg(&exe)
        .current_dir(&app)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Both pipes drained on threads, so a chatty run never blocks on them.
    let drain = |p: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut p) = p {
                let _ = p.read_to_string(&mut s);
            }
            s
        })
    };
    let out = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() > TIMEOUT {
            // This run's own child, by its exact pid.
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("steam-check: no exit within {}s", TIMEOUT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    for line in stdout.lines() {
        println!("  {line}");
    }
    // minwine's own lines about the bridge (D787): what was not bridged.
    // Valve's DLL prints the Steam ID on stderr: its lines are never shown.
    for line in stderr.lines().filter(|l| bridge_line(l)) {
        println!("  [minwine] {line}");
    }
    println!("steam-check: {status}");
    match verdict(&stdout) {
        Ok(()) if status.success() => {
            println!("steam-check: passed");
            Ok(())
        }
        Ok(()) => Err(format!("steam-check: failed: exit status {status}")),
        Err(why) => Err(format!("steam-check: failed: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_verdict_wants_every_line() {
        let good = EXPECTED.join("\n") + "\n";
        assert_eq!(verdict(&good), Ok(()));
        assert_eq!(verdict(&good.replace("\n", "\r\n")), Ok(()));
        assert!(verdict(&good.replace("app-id-is-480: yes", "app-id-is-480: no")).unwrap_err().contains("line 10"));
        assert!(verdict(&good.replace("steam-window: yes", "steam-window: no")).unwrap_err().contains("line 2"));
        assert!(
            verdict("steam-events: yes\nsteam-window: yes\napp-running: yes\nload: ok\ninit: failed, result 2: x\n")
                .unwrap_err()
                .contains("line 5")
        );
        assert!(verdict("").is_err());
    }

    #[test]
    fn only_minwines_bridge_lines_are_shown() {
        assert!(bridge_line("minwine[guest]: steamclient64: SteamUser023 slot 7 (x) is not bridged yet (D787)"));
        assert!(!bridge_line("SteamInternal_SetMinidumpSteamID:  Caching Steam ID:  76561190000000000"));
        assert!(!bridge_line("minwine[guest]: steam id 76561190000000000"));
        assert!(!bridge_line("minwine: something else"));
    }

    #[test]
    fn the_known_paths_never_name_the_library_root_alone() {
        for k in KNOWN {
            assert!(k.starts_with("steamapps/common/") && k.ends_with("steam_api64.dll"));
            assert!(!k.to_ascii_lowercase().contains("witcher"));
        }
    }
}
