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
//! - No Proton profile: an empty one is made there, for Steam's Cloud paths
//!   lead there whether Proton ran or not (D1658). A prefix made before D816
//!   for another user keeps that user, unshared.
//! - `Application Data`, `Local Settings\Application Data` and `My Documents`
//!   are links to the folders that they name on Windows. Steam makes them as
//!   folders in a new profile; what is in those is moved to where the game
//!   looks (D1658).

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
/// The junctions of a Windows profile that Steam's Cloud paths go through
/// (D980): the folder that holds each, its name, where it leads and the
/// link's text, which is Proton's.
const JUNCTIONS: [(&str, &str, &str, &str); 3] = [
    ("", "Application Data", "AppData/Roaming", "./AppData/Roaming"),
    ("Local Settings", "Application Data", "AppData/Local", "../AppData/Local"),
    ("", "My Documents", "Documents", "./Documents"),
];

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

/// A free name in `dir`: `base`, or `base-2` and on.
fn free_name(dir: &Path, base: &str) -> String {
    (1..)
        .map(|i| if i == 1 { base.to_string() } else { format!("{base}-{i}") })
        .find(|n| fs::symlink_metadata(dir.join(n)).is_err())
        .expect("a free name")
}

fn date(now_secs: u64) -> String {
    let (y, m, d) = civil((now_secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Back `profile` up into `<prefix>/backup/steamuser-<date>` unless the
/// marker says it was; the backup's path when one was made.
fn backup(profile: &Path, prefix: &Path, now_secs: u64) -> io::Result<Option<PathBuf>> {
    let dir = prefix.join(BACKUP_DIR);
    if dir.join(MARKER).exists() {
        return Ok(None);
    }
    fs::create_dir_all(&dir)?;
    let name = free_name(&dir, &format!("steamuser-{}", date(now_secs)));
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

/// Is `path` a folder itself, not a link to one?
fn is_folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// Are they two files of the same bytes?
fn same_file(a: &Path, b: &Path) -> io::Result<bool> {
    let (x, y) = (fs::symlink_metadata(a)?, fs::symlink_metadata(b)?);
    Ok(x.is_file() && y.is_file() && x.len() == y.len() && fs::read(a)? == fs::read(b)?)
}

/// Where the files go that lost their name to another.
struct Aside {
    dir: PathBuf,
    count: usize,
}

impl Aside {
    fn new(prefix: &Path, now_secs: u64) -> Aside {
        let dir = prefix.join(BACKUP_DIR);
        let name = free_name(&dir, &format!("steamuser-replaced-{}", date(now_secs)));
        Aside { dir: dir.join(name), count: 0 }
    }

    /// Take `path` away, to `rel` or a free name like it.
    fn take(&mut self, path: &Path, rel: &Path) -> io::Result<()> {
        let to = self.dir.join(rel);
        let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        fs::create_dir_all(dir)?;
        fs::rename(path, dir.join(free_name(dir, &name.to_string_lossy())))?;
        self.count += 1;
        Ok(())
    }
}

/// Which of two files of one name keeps it: the one in Steam's folder. The
/// game never saw that one, so its own is of a start from nothing, however new.
#[derive(Clone, Copy, PartialEq)]
enum Steams {
    Moved,
    There,
}

/// Move what is in the folder `from` to the folder `to`, whose place in the
/// profile is `rel`, and remove `from`. Of two files of one name `steams`
/// keeps it, and the other goes `aside`. Each step is a rename, so one that
/// stops half-way goes on at the next launch.
fn merge(from: &Path, to: &Path, rel: &Path, steams: Steams, aside: &mut Aside) -> io::Result<()> {
    for e in fs::read_dir(from)?.collect::<io::Result<Vec<_>>>()? {
        let (old, name) = (e.path(), e.file_name());
        let rel = rel.join(&name);
        let place = match name.to_str() {
            Some(n) => entry(to, n),
            None => Some(to.join(&name)).filter(|p| fs::symlink_metadata(p).is_ok()),
        };
        let Some(place) = place else {
            fs::rename(&old, to.join(&name))?;
            continue;
        };
        if is_folder(&old) && place.is_dir() {
            // A link to the folder itself has nothing of its own.
            if old.canonicalize()? != place.canonicalize()? {
                merge(&old, &place, &rel, steams, aside)?;
            }
        } else if same_file(&old, &place)? {
            fs::remove_file(&old)?;
        } else if steams == Steams::There {
            aside.take(&old, &rel)?;
        } else {
            aside.take(&place, &rel)?;
            fs::rename(&old, &place)?;
        }
    }
    fs::remove_dir(from)
}

/// The folder `rel` of `profile`, in the case that it has there; made if
/// missing.
fn folder(profile: &Path, rel: &str) -> io::Result<PathBuf> {
    let mut at = profile.to_path_buf();
    for name in rel.split('/').filter(|n| !n.is_empty()) {
        at = entry(&at, name).unwrap_or_else(|| at.join(name));
        fs::create_dir_all(&at)?;
    }
    Ok(at)
}

/// Make the [`JUNCTIONS`] of `profile` that are missing, or folders.
fn junctions(profile: &Path, aside: &mut Aside) -> io::Result<Vec<String>> {
    let mut lines = Vec::new();
    for (holder, name, leads, text) in JUNCTIONS {
        let target = folder(profile, leads)?;
        let holder = folder(profile, holder)?;
        // Wine had some of these the other way around: a link to the old name.
        let other_way = |p: &Path| p.canonicalize().ok() == target.canonicalize().ok();
        let at = match entry(&holder, name) {
            None => holder.join(name),
            Some(old) if !is_folder(&old) || other_way(&old) => continue,
            Some(old) => {
                merge(&old, &target, Path::new(leads), Steams::Moved, aside)?;
                lines.push(format!("profile: what was in {} is now in {}", old.display(), target.display()));
                old
            }
        };
        // The text is for these names; a profile that has them in another case gets its own.
        let text = match target.strip_prefix(profile) {
            Ok(t) if t != Path::new(leads) => match text.strip_suffix(leads) {
                Some(up) => Path::new(up).join(t),
                None => PathBuf::from(text),
            },
            _ => PathBuf::from(text),
        };
        symlink(text, &at)?;
    }
    Ok(lines)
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
    let failed = |p: &Path, e: io::Error| format!("profile: {}: {e}; the launch stops", p.display());
    let drive_c = prefix.join("drive_c");
    let users = match entry(&drive_c, "Users") {
        Some(u) => u,
        None => {
            let u = drive_c.join("Users");
            fs::create_dir_all(&u).map_err(|e| failed(&u, e))?;
            u
        }
    };
    let mut lines = Vec::new();
    let made = fs::symlink_metadata(&proton).is_err();
    if made {
        fs::create_dir_all(&proton).map_err(|e| failed(&proton, e))?;
        lines.push(format!("profile: {} was missing and is new", proton.display()));
    } else if !is_folder(&proton) {
        return Ok(vec![format!("profile: not shared: {} is not a folder", proton.display())]);
    }
    let at = entry(&users, USER);
    let own = at.as_deref().filter(|p| is_folder(p));
    if let Some(l) = at.as_deref().filter(|_| own.is_none())
        && l.canonicalize().ok() != proton.canonicalize().ok()
    {
        return Err(format!(
            "profile: {} is a link but not to Proton's steamuser profile; the launch stops",
            l.display()
        ));
    }
    for p in [Some(proton.as_path()), own].into_iter().flatten() {
        let outward = outward_links(p).map_err(|e| failed(p, e))?;
        if !outward.is_empty() {
            let names: Vec<String> = outward.iter().map(|p| p.display().to_string()).collect();
            return Err(format!(
                "profile: {} has links that lead out of it ({}); minwine cannot keep the game from following them, so \
                 the launch stops (D816). Replace them with folders to launch",
                p.display(),
                names.join(", ")
            ));
        }
    }
    match if made { Ok(None) } else { backup(&proton, prefix, now_secs) } {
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
    let mut aside = Aside::new(prefix, now_secs);
    lines.extend(junctions(&proton, &mut aside).map_err(|e| failed(&proton, e))?);
    if let Some(own) = own {
        merge(own, &proton, Path::new(""), Steams::There, &mut aside).map_err(|e| failed(own, e))?;
        lines.push(format!("profile: what was in {} is now in {}", own.display(), proton.display()));
    }
    if aside.count != 0 {
        let files = if aside.count == 1 { "file" } else { "files" };
        lines.push(format!(
            "profile: {} {files} had to make room for another of the same name; now in {}",
            aside.count,
            aside.dir.display()
        ));
    }
    if at.is_none() || own.is_some() {
        let at = users.join(USER);
        symlink(TARGET, &at).map_err(|e| failed(&at, e))?;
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

    /// A file of `text`, changed at `secs`.
    fn put(path: &Path, text: &str, secs: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    fn text(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn an_older_prefix_is_not_shared() {
        // A prefix with a registry and another user: predates D816.
        let (data, prefix) = game("older");
        fs::create_dir_all(prefix.join("registry")).unwrap();
        fs::create_dir_all(prefix.join("drive_c/Users/someone")).unwrap();
        fs::write(prefix.join("registry/machine.hive"), b"").unwrap();
        assert!(predates(&prefix));
        assert!(share(&data, &prefix, 0).unwrap()[0].contains("before D816"));
        assert!(mine(&prefix).is_none());
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn a_missing_profile_is_made_with_its_junctions() {
        let data = tmp("none");
        let (prefix, p) = (data.join("minwine"), proton_profile(&data));
        assert_eq!(share(&data, &prefix, 0).unwrap().len(), 2);
        // What Steam puts there is the game's, and the other way around.
        let c = prefix.join("drive_c/Users/steamuser");
        put(&p.join("Local Settings/Application Data/Game/1.save"), "cloud", 1);
        assert_eq!(text(c.join("AppData/Local/Game/1.save")), "cloud");
        put(&c.join("Documents/Game/2.save"), "game", 1);
        assert_eq!(text(p.join("My Documents/Game/2.save")), "game");
        put(&c.join("AppData/Roaming/3.save"), "game", 1);
        assert_eq!(text(p.join("Application Data/3.save")), "game");
        // Gone with its `pfx`: made again, and the link still leads there.
        fs::remove_dir_all(data.join("pfx")).unwrap();
        assert_eq!(share(&data, &prefix, 0).unwrap().len(), 1);
        assert!(c.join("Documents").is_dir());
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn folders_that_steam_made_are_merged_and_no_file_is_lost() {
        let data = tmp("cloud");
        let (prefix, p) = (data.join("minwine"), proton_profile(&data));
        let (old, new) = (p.join("Local Settings/Application Data/Game"), p.join("AppData/Local/game"));
        put(&old.join("slot0/a.save"), "cloud", 10);
        put(&new.join("SLOT0/a.save"), "game, newer", 20);
        put(&old.join("slot1/a.save"), "cloud", 20);
        put(&new.join("slot1/a.save"), "game, older", 10);
        put(&old.join("slot2/a.save"), "only in the cloud", 5);
        put(&new.join("slot3/a.save"), "only the game's", 5);
        put(&old.join("same"), "same", 5);
        put(&new.join("same"), "same", 6);
        put(&old.join("kind"), "a file", 9);
        put(&new.join("kind/x"), "a folder", 5);
        put(&p.join("My Documents/My Games/s"), "documents", 5);
        let lines = share(&data, &prefix, 0).unwrap();
        assert!(lines.iter().any(|l| l.contains("3 files had")), "{lines:?}");
        assert_eq!(text(new.join("SLOT0/a.save")), "cloud");
        assert_eq!(text(new.join("slot1/a.save")), "cloud");
        assert_eq!(text(new.join("slot2/a.save")), "only in the cloud");
        assert_eq!(text(new.join("slot3/a.save")), "only the game's");
        assert_eq!(text(new.join("kind")), "a file");
        assert_eq!(text(p.join("Documents/My Games/s")), "documents");
        // The time stays: Steam compares it.
        assert_eq!(fs::metadata(new.join("slot2/a.save")).unwrap().mtime(), 5);
        let aside = prefix.join("backup/steamuser-replaced-1970-01-01/AppData/Local/Game");
        assert_eq!(text(aside.join("slot0/a.save")), "game, newer");
        assert_eq!(text(aside.join("slot1/a.save")), "game, older");
        assert_eq!(text(aside.join("kind/x")), "a folder");
        assert_eq!(fs::read_link(p.join("Local Settings/Application Data")).unwrap(), Path::new("../AppData/Local"));
        assert_eq!(fs::read_link(p.join("My Documents")).unwrap(), Path::new("./Documents"));
        // The next launch has nothing to do.
        assert!(share(&data, &prefix, 0).unwrap().is_empty());
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn an_own_profile_of_before_is_merged_into_the_shared_one() {
        let (data, prefix) = game("own");
        let own = prefix.join("drive_c/Users/steamuser");
        put(&own.join("Saved Games/Game/2/game.sav"), "minwine's", 5);
        put(&own.join("Saved Games/Game/1/game.sav"), "minwine's, newer", 9_999_999_999);
        let lines = share(&data, &prefix, 0).unwrap();
        assert!(lines.iter().any(|l| l.contains("1 file had")), "{lines:?}");
        assert_eq!(fs::read_link(&own).unwrap(), Path::new(TARGET));
        let p = proton_profile(&data);
        assert_eq!(text(p.join("Saved Games/Game/2/game.sav")), "minwine's");
        assert_eq!(text(p.join("Saved Games/Game/1/game.sav")), "slot");
        assert_eq!(
            text(prefix.join("backup/steamuser-replaced-1970-01-01/Saved Games/Game/1/game.sav")),
            "minwine's, newer"
        );
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn a_profile_with_the_links_the_other_way_around_stays() {
        let data = tmp("around");
        let (prefix, p) = (data.join("minwine"), proton_profile(&data));
        put(&p.join("My Documents/s"), "save", 5);
        symlink("My Documents", p.join("Documents")).unwrap();
        share(&data, &prefix, 0).unwrap();
        assert_eq!(text(p.join("Documents/s")), "save");
        assert!(is_folder(&p.join("My Documents")));
        let _ = fs::remove_dir_all(&data);
    }
}
