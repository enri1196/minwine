//! The user profile shared with Proton (D816, amends D813): under the
//! steam-compat entry point the prefix user is `steamuser`, and minwine's
//! `C:\Users\steamuser` is Proton's `compatdata/<appid>/pfx/drive_c/users/steamuser`,
//! so a game finds the saves it made under Proton and Steam's Cloud paths
//! (`WinSavedGames` and the rest, resolved in Proton's prefix) are the
//! game's own.
//!
//! - The profile is a host link in minwine's prefix,
//!   `drive_c/Users/steamuser` to `../../../pfx/drive_c/users/steamuser`;
//!   nothing is copied into minwine's prefix.
//! - Nothing else of `pfx/` is read or written: its registry, `windows`
//!   and `Program Files` stay Proton's; minwine's registry and system
//!   files stay in `minwine/`.
//! - Before a shared launch, while `minwine/backup/steamuser-backed-up`
//!   is missing, the profile is copied once to
//!   `minwine/backup/steamuser-<date>/` (UTC date), links as links,
//!   modification and access times kept.
//! - A link in the profile that leads out of it (Wine links profile
//!   folders to the host's home) stops the launch: minwine's file layer
//!   follows host links, so it cannot keep the game out of where such a
//!   link leads (see D816).
//! - No Proton profile: minwine makes its own, as before. A prefix made
//!   before D816 for another user keeps that user, unshared.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, symlink};
use std::path::{Component, Path, PathBuf};

/// The prefix user under the steam-compat entry point, Proton's.
pub const USER: &str = "steamuser";
/// minwine's link's target, relative to `minwine/drive_c/Users`.
const TARGET: &str = "../../../pfx/drive_c/users/steamuser";
/// Under `minwine/`: the backups and the marker that one was made.
const BACKUP_DIR: &str = "backup";
const MARKER: &str = "steamuser-backed-up";

/// Proton's profile in the per-game folder `data`.
pub fn proton_profile(data: &Path) -> PathBuf {
    data.join("pfx/drive_c/users").join(USER)
}

/// The entry `name` of `dir`, the exact name first, then without case as
/// Windows compares; links are not followed.
fn entry(dir: &Path, name: &str) -> Option<PathBuf> {
    if fs::symlink_metadata(dir.join(name)).is_ok() {
        return Some(dir.join(name));
    }
    let mut names: Vec<_> = fs::read_dir(dir).ok()?.filter_map(|e| e.ok().map(|e| e.file_name())).collect();
    names.sort();
    names.into_iter().find(|n| n.to_str().is_some_and(|n| n.eq_ignore_ascii_case(name))).map(|n| dir.join(n))
}

/// minwine's `C:\Users\steamuser` in `prefix`, if it has one.
fn mine(prefix: &Path) -> Option<PathBuf> {
    entry(&entry(&prefix.join("drive_c"), "Users")?, USER)
}

/// Was `prefix` made before D816, for another user? Its registry exists
/// and it has no `C:\Users\steamuser`: the user's profile path is in its
/// registry, fixed when the profile was made (Learn, "Renaming user
/// account doesn't change profile path").
pub fn predates(prefix: &Path) -> bool {
    prefix.join("registry/machine.hive").exists() && mine(prefix).is_none()
}

/// `p` with `.` and `..` taken away lexically.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The links below `profile` (itself a directory, not followed into
/// links) whose target is outside it, as paths relative to it. A target
/// that exists is resolved through every link; a dangling one lexically,
/// from its link's real directory.
pub fn outward_links(profile: &Path) -> io::Result<Vec<PathBuf>> {
    let root = profile.canonicalize()?;
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir)? {
            let e = e?;
            let path = e.path();
            let kind = e.file_type()?;
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_symlink() {
                let target = dir.join(fs::read_link(&path)?);
                let resolved = target.canonicalize().unwrap_or_else(|_| lexical(&target));
                if !resolved.starts_with(&root) {
                    out.push(path.strip_prefix(&root).unwrap_or(&path).to_path_buf());
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Days since 1970-01-01 as a proleptic Gregorian (year, month, day)
/// (Howard Hinnant's `civil_from_days`).
pub(crate) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Copy the tree `from` into the new directory `to`: directories and
/// regular files with their permissions and times, links as links (their
/// own times are not kept). Other kinds (sockets, FIFOs, devices) are
/// left out and counted.
fn copy_tree(from: &Path, to: &Path) -> io::Result<usize> {
    let meta = fs::symlink_metadata(from)?;
    fs::create_dir(to)?;
    let mut skipped = 0;
    for e in fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let kind = e.file_type()?;
        if kind.is_dir() {
            skipped += copy_tree(&src, &dst)?;
        } else if kind.is_symlink() {
            symlink(fs::read_link(&src)?, &dst)?;
        } else if kind.is_file() {
            fs::copy(&src, &dst)?;
            let m = fs::metadata(&src)?;
            let times = fs::FileTimes::new().set_accessed(m.accessed()?).set_modified(m.modified()?);
            fs::File::options().write(true).open(&dst)?.set_times(times)?;
        } else if kind.is_fifo() || kind.is_socket() || kind.is_block_device() || kind.is_char_device() {
            skipped += 1;
        }
    }
    fs::set_permissions(to, meta.permissions())?;
    let times = fs::FileTimes::new().set_accessed(meta.accessed()?).set_modified(meta.modified()?);
    fs::File::open(to)?.set_times(times)?;
    Ok(skipped)
}

/// Back `profile` up into `<prefix>/backup/steamuser-<date>` unless the
/// marker says it was; the backup's path when one was made.
fn backup(profile: &Path, prefix: &Path, now_secs: u64) -> io::Result<Option<PathBuf>> {
    let dir = prefix.join(BACKUP_DIR);
    if dir.join(MARKER).exists() {
        return Ok(None);
    }
    fs::create_dir_all(&dir)?;
    let (y, m, d) = civil((now_secs / 86_400) as i64);
    let base = format!("steamuser-{y:04}-{m:02}-{d:02}");
    let name = (1..)
        .map(|i| if i == 1 { base.clone() } else { format!("{base}-{i}") })
        .find(|n| fs::symlink_metadata(dir.join(n)).is_err())
        .expect("a free name");
    // Copied under a temporary name, renamed when complete: a backup
    // that stopped half-way is never taken for one.
    let partial = dir.join(format!("{name}.partial"));
    if fs::symlink_metadata(&partial).is_ok() {
        fs::remove_dir_all(&partial)?;
    }
    let skipped = copy_tree(profile, &partial)?;
    fs::rename(&partial, dir.join(&name))?;
    fs::write(dir.join(MARKER), format!("{name}\nleft out (not files, folders or links): {skipped}\n"))?;
    Ok(Some(dir.join(name)))
}

/// Share Proton's profile with `prefix` (minwine's, in the per-game folder
/// `data`) before a launch. `Ok` holds the lines to log, the launch goes
/// on; `Err` stops it.
pub fn share(data: &Path, prefix: &Path, now_secs: u64) -> Result<Vec<String>, String> {
    let proton = proton_profile(data);
    if predates(prefix) {
        return Ok(vec![format!(
            "profile: not shared: this prefix was made before D816 for another user, whose profile path its \
             registry keeps; move {} aside to share Proton's steamuser profile",
            prefix.display()
        )]);
    }
    let drive_c = prefix.join("drive_c");
    let users = match entry(&drive_c, "Users") {
        Some(u) => u,
        None => {
            let u = drive_c.join("Users");
            fs::create_dir_all(&u).map_err(|e| format!("profile: {}: {e}", u.display()))?;
            u
        }
    };
    let link = entry(&users, USER);
    let link_meta = link.as_deref().and_then(|l| fs::symlink_metadata(l).ok());
    let proton_dir = fs::symlink_metadata(&proton).is_ok_and(|m| m.is_dir());
    if !proton_dir {
        // A link of minwine's own to a profile that is gone: removed,
        // and minwine makes its own profile.
        if let (Some(l), Some(m)) = (&link, &link_meta)
            && m.file_type().is_symlink()
            && fs::read_link(l).is_ok_and(|t| t == Path::new(TARGET))
        {
            fs::remove_file(l).map_err(|e| format!("profile: {}: {e}", l.display()))?;
            return Ok(vec![
                "profile: Proton's steamuser profile is gone; minwine's link to it was removed, and the prefix gets \
                 a profile of its own"
                    .into(),
            ]);
        }
        return Ok(vec!["profile: no Proton steamuser profile to share; the prefix has its own".into()]);
    }
    let shared = match (&link, &link_meta) {
        (Some(_), Some(m)) if !m.file_type().is_symlink() => {
            return Ok(vec![
                "profile: not shared: the prefix already has a steamuser profile of its own (made before Proton's); \
                 it is kept"
                    .into(),
            ]);
        }
        (Some(l), Some(_)) => {
            let ok = l.canonicalize().ok() == proton.canonicalize().ok();
            if !ok {
                return Err(format!(
                    "profile: {} is a link but not to Proton's steamuser profile; the launch stops",
                    l.display()
                ));
            }
            true
        }
        _ => false,
    };
    let outward = outward_links(&proton).map_err(|e| format!("profile: {}: {e}", proton.display()))?;
    if !outward.is_empty() {
        let names: Vec<String> = outward.iter().map(|p| p.display().to_string()).collect();
        return Err(format!(
            "profile: Proton's steamuser profile has links that lead out of it ({}); minwine cannot keep the game \
             from following them, so the launch stops (D816). Replace them with folders to launch",
            names.join(", ")
        ));
    }
    let mut lines = Vec::new();
    match backup(&proton, prefix, now_secs) {
        Ok(Some(b)) => lines.push(format!(
            "profile: Proton's steamuser profile backed up once to {}; remove {} to back it up again",
            b.display(),
            prefix.join(BACKUP_DIR).join(MARKER).display()
        )),
        Ok(None) => {}
        Err(e) => {
            return Err(format!("profile: the backup of Proton's steamuser profile failed: {e}; the launch stops"));
        }
    }
    if !shared {
        let at = users.join(USER);
        symlink(TARGET, &at).map_err(|e| format!("profile: {}: {e}", at.display()))?;
        lines.push(format!("profile: C:\\Users\\steamuser is Proton's {}", proton.display()));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("minwine-shared-profile-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A per-game folder with a Proton profile like a target program's.
    fn game(tag: &str) -> (PathBuf, PathBuf) {
        let data = tmp(tag);
        let p = proton_profile(&data);
        fs::create_dir_all(p.join("Saved Games/Game/1")).unwrap();
        fs::create_dir_all(p.join("AppData/Roaming")).unwrap();
        fs::create_dir_all(p.join("Documents")).unwrap();
        fs::write(p.join("Saved Games/Game/1/game.sav"), b"slot").unwrap();
        symlink("./AppData/Roaming", p.join("Application Data")).unwrap();
        symlink("./Documents", p.join("My Documents")).unwrap();
        fs::write(data.join("pfx/user.reg"), b"proton's").unwrap();
        (data.clone(), data.join("minwine"))
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_433), (2025, 12, 11));
        assert_eq!(civil(-1), (1969, 12, 31));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn the_first_launch_backs_up_once_and_links_the_profile() {
        let (data, prefix) = game("first");
        let p = proton_profile(&data);
        let old = fs::metadata(p.join("Saved Games/Game/1/game.sav")).unwrap().mtime();
        let lines = share(&data, &prefix, 1_765_411_200).unwrap();
        assert_eq!(lines.len(), 2, "{lines:?}");
        let b = prefix.join("backup/steamuser-2025-12-11");
        assert_eq!(fs::read(b.join("Saved Games/Game/1/game.sav")).unwrap(), b"slot");
        assert_eq!(fs::metadata(b.join("Saved Games/Game/1/game.sav")).unwrap().mtime(), old);
        assert_eq!(fs::read_link(b.join("My Documents")).unwrap(), Path::new("./Documents"));
        let link = prefix.join("drive_c/Users/steamuser");
        assert_eq!(fs::read_link(&link).unwrap(), Path::new(TARGET));
        assert_eq!(fs::read(link.join("Saved Games/Game/1/game.sav")).unwrap(), b"slot");
        // The next launch: no second backup, the link kept.
        assert!(share(&data, &prefix, 1_765_500_000).unwrap().is_empty());
        assert_eq!(fs::read_dir(prefix.join("backup")).unwrap().count(), 2);
        // The marker removed: one more backup, under the next free name.
        fs::remove_file(prefix.join("backup").join(MARKER)).unwrap();
        assert_eq!(share(&data, &prefix, 1_765_411_300).unwrap().len(), 1);
        assert!(prefix.join("backup/steamuser-2025-12-11-2/Saved Games/Game/1/game.sav").exists());
        // Proton's other files: untouched.
        assert_eq!(fs::read(data.join("pfx/user.reg")).unwrap(), b"proton's");
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn a_link_out_of_the_profile_stops_the_launch() {
        let (data, prefix) = game("outward");
        let p = proton_profile(&data);
        symlink(&data, p.join("Desktop")).unwrap();
        symlink("../../../../../elsewhere", p.join("Documents/Music")).unwrap();
        let e = share(&data, &prefix, 0).unwrap_err();
        assert!(e.contains("Desktop") && e.contains("Documents/Music"), "{e}");
        assert!(!prefix.join("drive_c/Users/steamuser").exists());
        assert!(!prefix.join("backup").exists());
        assert_eq!(outward_links(&p).unwrap().len(), 2);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn no_proton_profile_an_own_profile_and_an_older_prefix_are_not_shared() {
        let data = tmp("none");
        let prefix = data.join("minwine");
        assert_eq!(share(&data, &prefix, 0).unwrap().len(), 1);
        assert!(mine(&prefix).is_none());
        // An own profile made before Proton's: kept.
        let (data, prefix) = game("own");
        fs::create_dir_all(prefix.join("drive_c/Users/steamuser")).unwrap();
        assert!(share(&data, &prefix, 0).unwrap()[0].contains("own"));
        assert!(!fs::symlink_metadata(prefix.join("drive_c/Users/steamuser")).unwrap().file_type().is_symlink());
        // A prefix with a registry and another user: predates D816.
        let (data2, prefix2) = game("older");
        fs::create_dir_all(prefix2.join("registry")).unwrap();
        fs::create_dir_all(prefix2.join("drive_c/Users/someone")).unwrap();
        fs::write(prefix2.join("registry/machine.hive"), b"").unwrap();
        assert!(predates(&prefix2));
        assert!(share(&data2, &prefix2, 0).unwrap()[0].contains("before D816"));
        assert!(mine(&prefix2).is_none());
        let _ = [&data, &data2].map(fs::remove_dir_all);
    }

    #[test]
    fn a_link_to_a_profile_that_is_gone_is_removed() {
        let (data, prefix) = game("gone");
        share(&data, &prefix, 0).unwrap();
        fs::remove_dir_all(data.join("pfx")).unwrap();
        assert!(share(&data, &prefix, 0).unwrap()[0].contains("removed"));
        assert!(mine(&prefix).is_none());
        let _ = fs::remove_dir_all(&data);
    }
}
