//! The host process environment kept as minwine set it (D804, D837).
//!
//! A host library a host extension loads into minwine's process (D837) may
//! change the process environment, for instance shader-cache variables
//! that make the host Vulkan driver and layers write elsewhere (D804). So
//! the extension records the environment before the library loads
//! ([`keep`]), and every variable the library added, changed or removed is
//! put back afterwards ([`restore`]): after each of the extension's calls,
//! and before each Vulkan instance or device is created. The whole
//! difference is put back, not a list of names.
//!
//! [`restore`] is cheap when nothing changed: it compares the `environ`
//! array's entries (one pointer per variable) with those it saw last, and
//! only reads the strings when one differs.
//!
//! Thread safety: glibc's `setenv` and `unsetenv` hold its environment lock,
//! so a restore and the library's own changes do not interleave. `getenv`
//! takes no lock. A restore changes existing entries in place where it can
//! (a changed value is a new string in the same slot; a removal shifts the
//! later slots), which never frees the array a concurrent `getenv` walks;
//! only a variable the library removed is added back, which may grow the
//! array. glibc never frees the strings `setenv` made, so a value another
//! thread read stays valid.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::sync::Mutex;

/// The environment as name to value, in name order.
pub type Vars = BTreeMap<Vec<u8>, Vec<u8>>;

/// One step that puts a variable back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Set `name` to `value` (it was changed or removed).
    Set(Vec<u8>, Vec<u8>),
    /// Remove `name` (it was added).
    Unset(Vec<u8>),
}

impl Change {
    /// The variable's name.
    pub fn name(&self) -> &[u8] {
        match self {
            Change::Set(n, _) | Change::Unset(n) => n,
        }
    }
}

/// The steps that turn `now` back into `kept`: changed values first, then
/// removals of added names, then the removed names added back (the one
/// kind that may grow `environ`).
pub fn delta(kept: &Vars, now: &Vars) -> Vec<Change> {
    let mut changed = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (name, value) in now {
        match kept.get(name) {
            Some(v) if v != value => changed.push(Change::Set(name.clone(), v.clone())),
            Some(_) => {}
            None => added.push(Change::Unset(name.clone())),
        }
    }
    for (name, value) in kept {
        if !now.contains_key(name) {
            removed.push(Change::Set(name.clone(), value.clone()));
        }
    }
    changed.into_iter().chain(added).chain(removed).collect()
}

/// An environment [`restore_with`] can read and change: the process's, or
/// a test's.
pub trait Env {
    fn vars(&self) -> Vars;
    fn apply(&mut self, change: &Change);
}

/// Put `env` back to `kept`; the names of the variables put back, in the
/// order they were.
pub fn restore_with(env: &mut dyn Env, kept: &Vars) -> Vec<String> {
    let steps = delta(kept, &env.vars());
    for c in &steps {
        env.apply(c);
    }
    steps.iter().map(|c| String::from_utf8_lossy(c.name()).into_owned()).collect()
}

/// The process's environment through libc.
struct Process;

impl Env for Process {
    fn vars(&self) -> Vars {
        let mut vars = Vars::new();
        for p in entries() {
            // SAFETY: each entry of `environ` is a NUL-terminated string
            // that glibc keeps alive (strings `setenv` made are never freed).
            let entry = unsafe { CStr::from_ptr(p as *const libc::c_char) }.to_bytes();
            // An entry without '=' is not a variable getenv finds.
            if let Some(eq) = entry.iter().position(|&b| b == b'=') {
                vars.entry(entry[..eq].to_vec()).or_insert_with(|| entry[eq + 1..].to_vec());
            }
        }
        vars
    }

    fn apply(&mut self, change: &Change) {
        // Names and values come from the environment's own strings, which
        // hold no NUL; a name with '=' cannot be set and is left alone.
        match change {
            Change::Set(name, value) => {
                let (Ok(n), Ok(v)) = (CString::new(name.clone()), CString::new(value.clone())) else { return };
                // SAFETY: both strings are NUL-terminated; glibc's setenv
                // holds its environment lock (module comment).
                unsafe { libc::setenv(n.as_ptr(), v.as_ptr(), 1) };
            }
            Change::Unset(name) => {
                let Ok(n) = CString::new(name.clone()) else { return };
                // SAFETY: as above.
                unsafe { libc::unsetenv(n.as_ptr()) };
            }
        }
    }
}

/// The `environ` array's entries, as addresses.
fn entries() -> Vec<usize> {
    let mut out = Vec::new();
    // SAFETY: reading the `environ` pointer, which libc defines.
    let mut p = unsafe { libc::environ } as *const *const libc::c_char;
    if p.is_null() {
        return out;
    }
    loop {
        // SAFETY: `environ` is a NULL-terminated array of string pointers.
        let e = unsafe { *p };
        if e.is_null() {
            return out;
        }
        out.push(e as usize);
        // SAFETY: e was not the terminator, so the next slot exists.
        p = unsafe { p.add(1) };
    }
}

struct Kept {
    vars: Vars,
    /// The `environ` entries at the last check.
    seen: Vec<usize>,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// Record the process environment as the one to keep. A later call
/// replaces it.
pub fn keep() {
    let k = Kept { vars: Process.vars(), seen: entries() };
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
}

/// Put back every variable changed since [`keep`]; the names put back.
/// Nothing before [`keep`].
pub fn restore() -> Vec<String> {
    let mut guard = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(k) = guard.as_mut() else { return Vec::new() };
    let now = entries();
    if now == k.seen {
        return Vec::new();
    }
    let names = restore_with(&mut Process, &k.vars);
    k.seen = entries();
    names
}

/// Take variable `name` out of the process environment, and out of what
/// [`restore`] puts back: its value, unless it is not text.
pub fn take(name: &str) -> Option<String> {
    let mut guard = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let value = std::env::var(name).ok()?;
    Process.apply(&Change::Unset(name.into()));
    if let Some(k) = guard.as_mut() {
        k.vars.remove(name.as_bytes());
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vars);

    impl Env for Fake {
        fn vars(&self) -> Vars {
            self.0.clone()
        }
        fn apply(&mut self, change: &Change) {
            match change {
                Change::Set(n, v) => {
                    self.0.insert(n.clone(), v.clone());
                }
                Change::Unset(n) => {
                    self.0.remove(n);
                }
            }
        }
    }

    fn vars(list: &[(&str, &str)]) -> Vars {
        list.iter().map(|(n, v)| (n.as_bytes().to_vec(), v.as_bytes().to_vec())).collect()
    }

    /// What a host library did to the environment (D804): variables
    /// added, one changed, one removed. The restore puts back exactly the
    /// recorded environment, whatever the names.
    #[test]
    fn the_whole_delta_is_restored() {
        let kept = vars(&[
            ("HOME", "/h"),
            ("MESA_SHADER_CACHE_DIR", "/own"),
            ("DISABLE_VK_LAYER_EXAMPLE_1", "1"),
            ("APP_ID", "480"),
        ]);
        let mut env = Fake(kept.clone());
        env.0.insert(b"ENABLE_VK_LAYER_EXAMPLE_1".to_vec(), b"1".to_vec());
        env.0.insert(b"LAYER_DUMP_PATH".to_vec(), b"/lib/x".to_vec());
        env.0.insert(b"__GL_SHADER_DISK_CACHE_PATH".to_vec(), b"/lib/y".to_vec());
        env.0.insert(b"MESA_SHADER_CACHE_DIR".to_vec(), b"/lib/z".to_vec());
        env.0.remove(b"DISABLE_VK_LAYER_EXAMPLE_1".as_slice());
        let names = restore_with(&mut env, &kept);
        assert_eq!(env.0, kept);
        assert_eq!(
            names,
            [
                "MESA_SHADER_CACHE_DIR",
                "ENABLE_VK_LAYER_EXAMPLE_1",
                "LAYER_DUMP_PATH",
                "__GL_SHADER_DISK_CACHE_PATH",
                "DISABLE_VK_LAYER_EXAMPLE_1",
            ]
        );
        // Nothing changed: nothing to do.
        assert!(restore_with(&mut env, &kept).is_empty());
    }

    /// A variable taken is gone, and a second time there is none.
    #[test]
    fn a_variable_is_taken_once() {
        let name = "MINWINE_TEST_TAKEN_ONCE";
        assert_eq!(take(name), None);
        Process.apply(&Change::Set(name.into(), b"token".to_vec()));
        assert_eq!(take(name).as_deref(), Some("token"));
        assert_eq!(take(name), None);
    }

    #[test]
    fn the_process_environment_reads_as_std_sees_it() {
        let ours = Process.vars();
        for (n, v) in std::env::vars_os() {
            use std::os::unix::ffi::OsStrExt;
            assert_eq!(ours.get(n.as_bytes()).map(Vec::as_slice), Some(v.as_bytes()));
        }
    }
}
