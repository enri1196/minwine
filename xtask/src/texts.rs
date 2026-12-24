//! The published texts that tables in the repository are generated from
//! (D1115, D1116): fetched for the generator, never kept in the repository,
//! with their notices beside every guest DLL set.

use std::path::Path;
use std::process::Command;

use crate::deps::{Deps, PinnedFile, Texts};
use crate::m9;
use crate::util::{self, Result};

/// Where the texts are kept once fetched.
const CACHE: &str = "target/source-texts";

/// The vendored notices: `<name>/` holds the licence files and [`SOURCE`].
pub const THIRD_PARTY: &str = "docs/third-party";
/// minwine's own notice in each folder: the source, the licence and what was
/// changed.
pub const SOURCE: &str = "SOURCE.txt";

/// Every text, under its table's name in `xtask/deps.toml` and its folder's
/// name in [`THIRD_PARTY`].
pub fn all(deps: &Deps) -> [(&'static str, &Texts); 2] {
    [("win32-messages", &deps.win32_messages), ("unicode-text", &deps.unicode_text)]
}

/// The contents of `t`'s files, in their order: downloaded unless a copy with
/// the pinned hash is there, and refused with any other hash.
pub fn fetch(root: &Path, t: &Texts) -> Result<Vec<(String, String)>> {
    let cache = root.join(CACHE);
    std::fs::create_dir_all(&cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    let mut out = Vec::new();
    for PinnedFile { name, sha256: want } in &t.files {
        let local = cache.join(name.rsplit('/').next().unwrap_or(name));
        if !local.is_file() || m9::sha256_of(&local)? != *want {
            let url = format!("{}{name}", t.base);
            util::run(Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&local).arg(&url))?;
            let got = m9::sha256_of(&local)?;
            if got != *want {
                let _ = std::fs::remove_file(&local);
                return Err(format!("{url}: SHA-256 {got} does not match the pin {want}"));
            }
        }
        out.push((name.clone(), util::read(&local)?));
    }
    Ok(out)
}

/// Copy the notices of every text into `licenses/<name>` of the guest folder
/// `guest`, each licence checked against its hash first. The DLLs beside them
/// hold the tables, so `guest-dlls` does this for every set it builds.
pub fn stage_notices(root: &Path, deps: &Deps, guest: &Path) -> Result<()> {
    for (folder, t) in all(deps) {
        let from = root.join(THIRD_PARTY).join(folder);
        let to = guest.join("licenses").join(folder);
        std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        for PinnedFile { name, sha256: want } in &t.licenses {
            let got = m9::sha256_of(&from.join(name))?;
            if got != *want {
                return Err(format!("{}: SHA-256 {got}, not the pinned {want}", from.join(name).display()));
            }
        }
        for name in t.licenses.iter().map(|f| f.name.as_str()).chain([SOURCE]) {
            util::copy_new(&from.join(name), &to.join(name))?;
        }
    }
    Ok(())
}

/// Write the generated file `output`, or with `check` compare it.
pub fn emit(root: &Path, output: &str, rendered: &str, check: bool, command: &str) -> Result<()> {
    let path = root.join(output);
    if check {
        if util::read(&path).unwrap_or_default() != rendered {
            return Err(format!("{output} is stale: run `cargo xtask {command}`"));
        }
        println!("{command}: ok");
        return Ok(());
    }
    util::write(&path, rendered)?;
    println!("wrote {output}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deps;

    /// Each folder's notice names every source file and hash, and a guest
    /// folder gets the whole notice.
    #[test]
    fn the_notices_name_their_sources_and_go_with_the_dlls() {
        let root = util::root();
        let deps = deps::load(&root).unwrap();
        let guest = std::env::temp_dir().join(format!("minwine-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&guest);
        stage_notices(&root, &deps, &guest).unwrap();
        for (folder, t) in all(&deps) {
            let source = util::read(&guest.join("licenses").join(folder).join(SOURCE)).unwrap();
            for f in &t.files {
                assert!(source.contains(&f.sha256), "{folder}/{SOURCE} does not have the hash of {}", f.name);
                assert!(source.contains(f.name.rsplit('/').next().unwrap()), "{folder}: {}", f.name);
            }
            for f in &t.licenses {
                assert!(source.contains(&f.name), "{folder}/{SOURCE} does not name {}", f.name);
                assert!(guest.join("licenses").join(folder).join(&f.name).is_file());
            }
        }
        std::fs::remove_dir_all(&guest).unwrap();
    }
}
