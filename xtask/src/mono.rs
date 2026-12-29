//! `cargo xtask mono-stage` (D1620): the pinned Wine Mono's files, unmodified,
//! into `target/guest/mono`, but for those xtask/deps.toml excludes, with the
//! licences and the source pointer beside the staged tree. It is the .NET
//! Framework runtime and class libraries that minwine's own mscoree.dll is to
//! start; nothing uses it yet.
//!
//! The tree has thousands of files, so one hash pins them all
//! (`tree_sha256`): the SHA-256 of a line `<SHA-256>  <path>` for each file, in
//! the byte order of the paths. A missing, changed or extra file changes it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::deps::{self, PinnedFile, WineMono};
use crate::m9;
use crate::util::{self, Result};

/// The staged tree. No version in the name: a program's prefix may name it.
const MONO: &str = "target/guest/mono";

/// Where the licences and the source pointer go with the staged tree.
const LICENSES: &str = "target/guest/licenses/wine-mono";

/// The vendored licence files, from the commits that minwine's source pointer
/// names: the release asset has none.
const THIRD_PARTY: &str = "docs/third-party/wine-mono";
/// minwine's source pointer in [`THIRD_PARTY`], copied with the licences.
const SOURCE: &str = "SOURCE.txt";

/// Fetch the pinned archive if needed and stage its files and the licences,
/// all of them checked. A tree already staged is left as it is.
pub fn stage(root: &Path) -> Result<()> {
    stage_into(root, &deps::load(root)?.wine_mono, &root.join(MONO), &root.join(LICENSES))
}

/// [`stage`] into the folder `dst`, the licences into `lic` (D823's package
/// build).
pub fn stage_into(root: &Path, mono: &WineMono, dst: &Path, lic: &Path) -> Result<()> {
    let third = root.join(THIRD_PARTY);
    for PinnedFile { name, sha256: want } in &mono.licenses {
        let path = third.join(name);
        let got = m9::sha256_of(&path)?;
        if got != *want {
            return Err(format!("{}: SHA-256 {got}, not the pinned {want} (D1620)", path.display()));
        }
    }
    let label = mono.archive.label();
    if unlike(dst, mono)?.is_none() {
        println!("{label}: {} is the pinned tree already", dst.display());
    } else {
        // Built beside `dst` and put in place whole, so no file of an older
        // version stays.
        let new = dst.with_extension(format!("new-{}", std::process::id()));
        let made = copy_pinned(root, mono, &new).and_then(|()| {
            remove(dst)?;
            std::fs::rename(&new, dst).map_err(|e| format!("{} -> {}: {e}", new.display(), dst.display()))
        });
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&new);
        }
        made?;
        println!("{label}: staged into {}", dst.display());
    }
    remove(lic)?;
    std::fs::create_dir_all(lic).map_err(|e| format!("{}: {e}", lic.display()))?;
    for name in mono.licenses.iter().map(|f| f.name.as_str()).chain([SOURCE]) {
        std::fs::copy(third.join(name), lic.join(name)).map_err(|e| format!("{}: {e}", lic.join(name).display()))?;
    }
    println!("{label}: the licences are in {}", lic.display());
    Ok(())
}

/// How the staged tree `dir` differs from the pinned one, or `None`.
pub fn unlike(dir: &Path, mono: &WineMono) -> Result<Option<String>> {
    if !dir.is_dir() {
        return Ok(Some(format!("{} is missing", dir.display())));
    }
    let mut files = Vec::new();
    for (rel, path) in walk(dir)? {
        if path.is_symlink() {
            return Ok(Some(format!("{} is a link, not a file", path.display())));
        }
        files.push(rel);
    }
    let got = tree_sha256(dir, &files)?;
    Ok((got != mono.tree_sha256).then(|| {
        format!(
            "{} is not the pinned tree: a file is missing, changed or extra ({} files, SHA-256 {got})",
            dir.display(),
            files.len()
        )
    }))
}

/// Unpack the archive and copy what is staged of it to `new`, checked against
/// the pin. The unpacked folder is used again when it is there; one that does
/// not give the pinned tree (its unpacking was stopped, say) is unpacked afresh,
/// once.
fn copy_pinned(root: &Path, mono: &WineMono, new: &Path) -> Result<()> {
    let top = Path::new(&mono.archive.check_path).components().next().ok_or("the archive has no top folder")?;
    let top = root.join(&mono.archive.unpack_dir).join(top);
    let mut why = String::new();
    for _ in 0..2 {
        m9::fetch(root, &mono.archive)?;
        remove(new)?;
        match copy_files(&top, &mono.exclude, new).and_then(|()| unlike(new, mono)) {
            Ok(None) => return Ok(()),
            Ok(Some(e)) | Err(e) => why = e,
        }
        remove(&top)?;
    }
    Err(format!("{}: {why}", mono.archive.label()))
}

/// Copy the files under `top` but `exclude` to `dst`. A symbolic link becomes a
/// copy of the file it names, which must be a file of `top` that is not
/// excluded.
fn copy_files(top: &Path, exclude: &[String], dst: &Path) -> Result<()> {
    let real = top.canonicalize().map_err(|e| format!("{}: {e}", top.display()))?;
    let excluded = |p: &Path| exclude.iter().any(|x| Path::new(x) == p);
    let files = walk(top)?;
    if let Some(x) = exclude.iter().find(|x| !files.iter().any(|(rel, _)| rel == *x)) {
        return Err(format!("{}: has no file {x}, which is excluded", top.display()));
    }
    for (rel, path) in files.iter().filter(|(rel, _)| !excluded(Path::new(rel))) {
        let from = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
        match from.strip_prefix(&real) {
            Ok(target) if from.is_file() && !excluded(target) => {}
            _ => return Err(format!("{}: links to {}, which is not staged", path.display(), from.display())),
        }
        let to = dst.join(rel);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        std::fs::copy(&from, &to).map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))?;
    }
    Ok(())
}

/// Everything under `dir` but its folders, links not followed: the path from
/// `dir` and the full one, in the byte order of the first.
fn walk(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(d) = folders.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", d.display()))?;
            let path = e.path();
            if e.file_type().map_err(|e| format!("{}: {e}", path.display()))?.is_dir() {
                folders.push(path);
                continue;
            }
            let rel = path.strip_prefix(dir).ok().and_then(Path::to_str).filter(|p| !p.contains('\n'));
            let rel = rel.ok_or_else(|| format!("{path:?}: not a name the tree's hash can hold"))?;
            found.push((rel.to_string(), path));
        }
    }
    found.sort();
    Ok(found)
}

/// The hash of `dir`'s `files` (sorted paths) as `tree_sha256` has it, by the
/// system `sha256sum`, many files at a time.
fn tree_sha256(dir: &Path, files: &[String]) -> Result<String> {
    let mut list = String::new();
    for some in files.chunks(500) {
        // -z: names as they are, each line ended by a zero byte.
        let out = util::output(Command::new("sha256sum").current_dir(dir).args(["-z", "--"]).args(some))?;
        let lines: Vec<&str> = out.split_terminator('\0').collect();
        if lines.len() != some.len() || !lines.iter().zip(some).all(|(l, f)| l.ends_with(&format!("  {f}"))) {
            return Err(format!("sha256sum did not name each file of {}", dir.display()));
        }
        lines.iter().for_each(|l| list += &format!("{l}\n"));
    }
    let failed = |e: std::io::Error| format!("sha256sum: {e}");
    let mut child = Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(failed)?;
    // Dropped at the end of the statement, which ends sha256sum's input.
    child.stdin.take().ok_or("sha256sum: no input")?.write_all(list.as_bytes()).map_err(failed)?;
    let out = child.wait_with_output().map_err(failed)?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().next().map(str::to_string).ok_or("sha256sum printed nothing".into())
}

/// Remove the folder `dir` if it is there.
fn remove(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", dir.display())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::deps::Pin;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("minwine-mono-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A small Wine Mono in the checkout `root`: a real file, a link to it, an
    /// excluded file, and one licence. The hashes are of the lists that
    /// `sha256sum` and `sort` give for those files.
    fn small(root: &Path) -> WineMono {
        let top = root.join("src/mono-1");
        put(&top.join("bin/mono.dll"), "abc");
        put(&top.join("lib/gpl.exe"), "gpl");
        std::fs::create_dir_all(top.join("lib/4.5")).unwrap();
        symlink("../../bin/mono.dll", top.join("lib/4.5/link.dll")).unwrap();
        let third = root.join(THIRD_PARTY);
        put(&third.join("LICENSE"), "abc");
        put(&third.join(SOURCE), "source");
        let tar = root.join("mono-1.tar.xz");
        util::run(Command::new("tar").arg("-cJf").arg(&tar).arg("-C").arg(root.join("src")).arg("mono-1")).unwrap();
        // SHA-256 of "abc" (FIPS 180-4's example).
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let list = root.join("list");
        put(&list, &format!("{abc}  bin/mono.dll\n{abc}  lib/4.5/link.dll\n"));
        WineMono {
            archive: Pin {
                name: "Mono".into(),
                version: "1".into(),
                url: format!("file://{}", tar.display()),
                sha256: m9::sha256_of(&tar).unwrap(),
                file: "mono-1.tar.xz".into(),
                unpack_dir: "deps".into(),
                check_path: "mono-1/bin/mono.dll".into(),
            },
            commit: "0".repeat(40),
            exclude: vec!["lib/gpl.exe".into()],
            tree_sha256: m9::sha256_of(&list).unwrap(),
            licenses: vec![PinnedFile { name: "LICENSE".into(), sha256: abc.into() }],
        }
    }

    /// The staged tree has files only, without the excluded one; staging again
    /// changes nothing, and mends a tree with a missing, changed or extra file
    /// or a link, each of which `unlike` tells.
    #[test]
    fn staging_makes_the_pinned_tree_and_mends_any_other() {
        let root = scratch("stage");
        let mono = small(&root);
        let (dst, lic) = (root.join("guest/mono"), root.join("guest/licenses/wine-mono"));
        assert!(unlike(&dst, &mono).unwrap().unwrap().ends_with("is missing"));
        put(&lic.join("OLD-LICENSE"), "of an older version");
        stage_into(&root, &mono, &dst, &lic).unwrap();
        assert_eq!(unlike(&dst, &mono).unwrap(), None);
        let link = dst.join("lib/4.5/link.dll");
        assert!(std::fs::symlink_metadata(&link).unwrap().is_file());
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "abc");
        assert!(!dst.join("lib/gpl.exe").exists());
        let mut texts: Vec<_> = std::fs::read_dir(&lic).unwrap().map(|e| e.unwrap().file_name()).collect();
        texts.sort();
        assert_eq!(texts, ["LICENSE", SOURCE]);

        let made = || std::fs::metadata(&dst).unwrap().created().unwrap();
        let first = made();
        stage_into(&root, &mono, &dst, &lic).unwrap();
        assert_eq!(made(), first, "a correct tree is not copied again");

        let breaks: [(&str, &dyn Fn()); 4] = [
            ("not the pinned tree", &|| std::fs::write(&link, "abd").unwrap()),
            ("not the pinned tree", &|| std::fs::remove_file(&link).unwrap()),
            ("not the pinned tree", &|| put(&dst.join("lib/older/extra.dll"), "x")),
            ("is a link", &|| {
                std::fs::remove_file(&link).unwrap();
                symlink("../../bin/mono.dll", &link).unwrap();
            }),
        ];
        for (want, damage) in breaks {
            damage();
            let why = unlike(&dst, &mono).unwrap().unwrap();
            assert!(why.contains(want), "{why}");
            stage_into(&root, &mono, &dst, &lic).unwrap();
            assert_eq!(unlike(&dst, &mono).unwrap(), None);
        }
        assert!(!dst.join("lib/older").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An unpacked folder that lost a file is unpacked again; an archive that
    /// does not give the pinned tree, or a licence of another text, stages
    /// nothing.
    #[test]
    fn a_wrong_source_is_unpacked_again_or_refused() {
        let root = scratch("source");
        let mut mono = small(&root);
        let (dst, lic) = (root.join("guest/mono"), root.join("guest/licenses/wine-mono"));
        stage_into(&root, &mono, &dst, &lic).unwrap();
        std::fs::remove_dir_all(&dst).unwrap();
        std::fs::remove_file(root.join("deps/mono-1/lib/4.5/link.dll")).unwrap();
        stage_into(&root, &mono, &dst, &lic).unwrap();

        std::fs::remove_dir_all(root.join("guest")).unwrap();
        let right = std::mem::replace(&mut mono.tree_sha256, "0".repeat(64));
        let e = stage_into(&root, &mono, &dst, &lic).unwrap_err();
        assert!(e.starts_with("Mono 1: ") && e.contains("not the pinned tree"), "{e}");
        assert_eq!(std::fs::read_dir(root.join("guest")).unwrap().count(), 0, "nothing is left");

        mono.tree_sha256 = right;
        std::fs::write(root.join(THIRD_PARTY).join("LICENSE"), "another").unwrap();
        let e = stage_into(&root, &mono, &dst, &lic).unwrap_err();
        assert!(e.contains("LICENSE: SHA-256") && !dst.exists(), "{e}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A link is copied only when it names a file of the tree that is staged.
    #[test]
    fn a_link_out_of_the_tree_is_refused() {
        let root = scratch("links");
        let top = root.join("top");
        put(&top.join("a.dll"), "a");
        put(&top.join("no.dll"), "n");
        put(&root.join("outside.dll"), "o");
        let exclude = ["no.dll".to_string()];
        std::fs::create_dir(top.join("folder")).unwrap();
        for (target, ok) in [
            ("a.dll", true),
            ("folder/../a.dll", true),
            ("../outside.dll", false),
            ("/etc/passwd", false),
            ("no.dll", false),
            ("folder", false),
            ("nothing.dll", false),
        ] {
            symlink(target, top.join("link.dll")).unwrap();
            let done = copy_files(&top, &exclude, &root.join("dst"));
            assert_eq!(done.is_ok(), ok, "{target}: {done:?}");
            std::fs::remove_file(top.join("link.dll")).unwrap();
        }
        let e = copy_files(&top, &["gone.dll".into()], &root.join("dst")).unwrap_err();
        assert!(e.contains("has no file gone.dll"), "{e}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_pins_and_the_licences_agree() {
        let root = util::root();
        let deps = deps::load(&root).unwrap();
        let mono = &deps.wine_mono;
        assert!(m9::fetched(&deps).iter().any(|p| p.name == mono.archive.name));
        // Every vendored file is pinned, but for the source pointer, which
        // names each of them, the commit, and each file that is left out.
        let third = root.join(THIRD_PARTY);
        let source = util::read(&third.join(SOURCE)).unwrap();
        for PinnedFile { name, sha256 } in &mono.licenses {
            assert_eq!(m9::sha256_of(&third.join(name)).unwrap(), *sha256, "{name}");
            assert!(source.contains(&format!("\n  {name} ")), "{SOURCE} does not name {name}");
        }
        assert_eq!(std::fs::read_dir(&third).unwrap().count(), mono.licenses.len() + 1);
        assert!(source.contains(&mono.commit));
        assert!(source.contains(&format!("{} files are left out", mono.exclude.len())));
        for path in &mono.exclude {
            let stem = Path::new(path).file_stem().unwrap().to_str().unwrap();
            assert!(source.contains(stem), "{SOURCE} does not name {path}");
        }
    }
}
