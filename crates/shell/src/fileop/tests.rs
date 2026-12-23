extern crate std;

use super::*;
use std::collections::BTreeMap;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

/// A tree by upper-case path: attributes and contents.
struct Mem {
    files: BTreeMap<String, (u32, String)>,
    from: Vec<&'static str>,
    to: Vec<&'static str>,
    finds: Vec<Vec<(String, u32)>>,
    answers: Vec<Answer>,
    asked: Vec<(Question, String)>,
    /// Renames of directories fail, as across volumes.
    volumes: bool,
}

fn key(p: &PathBuf) -> String {
    String::from_utf16(p.units()).unwrap().to_uppercase()
}

fn mem(files: &[&str], from: &[&'static str], to: &[&'static str]) -> Mem {
    let mut m = Mem {
        files: BTreeMap::new(),
        from: from.to_vec(),
        to: to.to_vec(),
        finds: Vec::new(),
        answers: Vec::new(),
        asked: Vec::new(),
        volumes: false,
    };
    for f in files {
        let f = f.to_uppercase();
        let (name, a) = match f.strip_suffix('\\') {
            Some(d) => (d.to_string(), ATTR_DIRECTORY),
            None => (f.clone(), 0),
        };
        for (i, _) in name.match_indices('\\').filter(|(i, _)| *i > 2) {
            m.files.entry(name[..i].to_string()).or_insert((ATTR_DIRECTORY, String::new()));
        }
        m.files.insert(name.clone(), (a, name));
    }
    m
}

impl Mem {
    /// Every path, with a file's original name as its contents.
    fn tree(&self) -> Vec<String> {
        self.files
            .iter()
            .map(|(k, v)| if v.0 & ATTR_DIRECTORY != 0 { format!("{k}\\") } else { format!("{k}={}", v.1) })
            .collect()
    }
    fn run(&mut self, func: u32, flags: u16) -> Outcome {
        run(self, func, flags)
    }
    fn nth(list: &[&str], i: usize, out: &mut PathBuf) -> Result<bool, u32> {
        out.clear();
        Ok(list.get(i).is_some_and(|s| out.push_str(s)))
    }
}

impl Disk for Mem {
    fn source(&mut self, i: usize, out: &mut PathBuf) -> Result<bool, u32> {
        Mem::nth(&self.from, i, out)
    }
    fn target(&mut self, i: usize, out: &mut PathBuf) -> Result<bool, u32> {
        Mem::nth(&self.to, i, out)
    }
    fn attributes(&mut self, path: &mut PathBuf) -> Option<u32> {
        self.files.get(&key(path)).map(|f| f.0)
    }
    fn find_first(&mut self, pattern: &mut PathBuf, e: &mut Entry) -> Option<u64> {
        let p = key(pattern);
        let (dir, pat) = p.rsplit_once('\\').unwrap();
        let suffix = pat.trim_start_matches('*').to_string();
        let mut l: Vec<_> = [(".", ATTR_DIRECTORY), ("..", ATTR_DIRECTORY)].map(|(n, a)| (n.to_string(), a)).into();
        l.extend(self.files.iter().filter_map(|(k, v)| {
            let n = k.strip_prefix(dir)?.strip_prefix('\\')?;
            (!n.contains('\\') && n.ends_with(&suffix)).then(|| (n.to_string(), v.0))
        }));
        l.reverse();
        self.finds.push(l);
        let h = self.finds.len() as u64 - 1;
        self.find_next(h, e).then_some(h)
    }
    fn find_next(&mut self, h: u64, e: &mut Entry) -> bool {
        let Some((n, a)) = self.finds[h as usize].pop() else { return false };
        *e = Entry::new();
        e.attributes = a;
        for (i, c) in n.encode_utf16().enumerate() {
            e.name[i] = c;
        }
        true
    }
    fn find_close(&mut self, h: u64) {
        self.finds[h as usize].clear();
    }
    fn mkdir(&mut self, path: &mut PathBuf) -> Result<(), u32> {
        match self.files.get(&key(path)) {
            Some(f) if f.0 & ATTR_DIRECTORY == 0 => Err(183),
            Some(_) => Ok(()),
            None => {
                self.files.insert(key(path), (ATTR_DIRECTORY, String::new()));
                Ok(())
            }
        }
    }
    fn rmdir(&mut self, path: &mut PathBuf) -> Result<(), u32> {
        let k = key(path);
        if self.files[&k].0 & ATTR_REPARSE == 0 && self.files.keys().any(|f| f.starts_with(&format!("{k}\\"))) {
            return Err(145);
        }
        self.files.remove(&k).map(|_| ()).ok_or(2)
    }
    fn delete(&mut self, path: &mut PathBuf) -> Result<(), u32> {
        self.files.remove(&key(path)).map(|_| ()).ok_or(2)
    }
    fn copy(&mut self, from: &mut PathBuf, to: &mut PathBuf) -> Result<(), u32> {
        let f = self.files.get(&key(from)).cloned().ok_or(2u32)?;
        self.files.insert(key(to), f);
        Ok(())
    }
    fn rename(&mut self, from: &mut PathBuf, to: &mut PathBuf) -> Result<(), u32> {
        let (a, b) = (key(from), key(to));
        if self.volumes && self.files[&a].0 & ATTR_DIRECTORY != 0 {
            return Err(17);
        }
        let moved: Vec<_> =
            self.files.keys().filter(|k| **k == a || k.starts_with(&format!("{a}\\"))).cloned().collect();
        for k in moved {
            let v = self.files.remove(&k).unwrap();
            self.files.insert(format!("{b}{}", &k[a.len()..]), v);
        }
        Ok(())
    }
    fn ask(&mut self, q: Question, path: &mut PathBuf) -> Answer {
        self.asked.push((q, key(path)));
        self.answers.pop().unwrap_or(Answer::Cancel)
    }
}

const QUIET: u16 = FOF_NOCONFIRMATION;
const OK: Outcome = Outcome { code: 0, aborted: false };

#[test]
fn copies_into_a_directory_and_to_a_new_name() {
    let mut m = mem(&[r"C:\A\1.TXT", r"C:\B\"], &[r"C:\A\1.txt"], &[r"C:\B"]);
    assert_eq!(m.run(FO_COPY, QUIET), OK);
    assert_eq!(m.tree(), [r"C:\A\", r"C:\A\1.TXT=C:\A\1.TXT", r"C:\B\", r"C:\B\1.TXT=C:\A\1.TXT"]);
    let mut m = mem(&[r"C:\A\1.TXT"], &[r"C:\A\1.txt"], &[r"C:\A\2.txt"]);
    assert_eq!(m.run(FO_COPY, QUIET), OK);
    assert_eq!(m.tree(), [r"C:\A\", r"C:\A\1.TXT=C:\A\1.TXT", r"C:\A\2.TXT=C:\A\1.TXT"]);
}

#[test]
fn copies_a_tree_and_wildcard_matches_into_a_directory_it_makes() {
    let files = [r"C:\A\1.TXT", r"C:\A\S\T\2.TXT", r"C:\A\3.DAT"];
    let mut m = mem(&files, &[r"C:\A\*.*"], &[r"C:\N"]);
    // The memory listing knows `*suffix` only.
    m.from = [r"C:\A\*"].to_vec();
    assert_eq!(m.run(FO_COPY, QUIET), OK);
    let n: Vec<_> = m.tree().into_iter().filter(|p| p.starts_with(r"C:\N")).collect();
    assert_eq!(
        n,
        [
            r"C:\N\",
            r"C:\N\1.TXT=C:\A\1.TXT",
            r"C:\N\3.DAT=C:\A\3.DAT",
            r"C:\N\S\",
            r"C:\N\S\T\",
            r"C:\N\S\T\2.TXT=C:\A\S\T\2.TXT"
        ]
    );
    let mut m = mem(&files, &[r"C:\A\*"], &[r"C:\N"]);
    assert_eq!(m.run(FO_COPY, QUIET | FOF_FILESONLY), OK);
    assert!(m.files.contains_key(r"C:\N\3.DAT") && !m.files.contains_key(r"C:\N\S"));
}

#[test]
fn each_source_can_have_its_own_target() {
    let files = [r"C:\A\1", r"C:\A\2"];
    let mut m = mem(&files, &[r"C:\A\1", r"C:\A\2"], &[r"C:\A\3", r"C:\A\4"]);
    assert_eq!(m.run(FO_MOVE, QUIET | FOF_MULTIDESTFILES), OK);
    assert_eq!(m.tree(), [r"C:\A\", r"C:\A\3=C:\A\1", r"C:\A\4=C:\A\2"]);
    let mut m = mem(&files, &[r"C:\A\1", r"C:\A\2", r"C:\A\1"], &[r"C:\A\3", r"C:\A\4"]);
    assert_eq!(m.run(FO_COPY, QUIET | FOF_MULTIDESTFILES).code, DE_MANYDEST);
}

#[test]
fn a_move_merges_into_a_directory_that_is_there_and_across_volumes() {
    for volumes in [false, true] {
        let mut m = mem(&[r"C:\A\S\1", r"C:\A\S\U\2", r"C:\B\S\1", r"C:\B\S\9"], &[r"C:\A\S"], &[r"C:\B"]);
        m.volumes = volumes;
        assert_eq!(m.run(FO_MOVE, QUIET), OK);
        let want = [
            r"C:\A\",
            r"C:\B\",
            r"C:\B\S\",
            r"C:\B\S\1=C:\A\S\1",
            r"C:\B\S\9=C:\B\S\9",
            r"C:\B\S\U\",
            r"C:\B\S\U\2=C:\A\S\U\2",
        ];
        assert_eq!(m.tree(), want);
    }
}

#[test]
fn replacing_asks_and_a_no_keeps_both() {
    let mut m = mem(&[r"C:\A\1", r"C:\A\2", r"C:\B\1"], &[r"C:\A\1", r"C:\A\2"], &[r"C:\B"]);
    m.answers = [Answer::No].to_vec();
    assert_eq!(m.run(FO_MOVE, 0), Outcome { code: 0, aborted: true });
    assert_eq!(m.asked, [(Question::Replace, r"C:\B\1".to_string())]);
    assert_eq!(m.tree(), [r"C:\A\", r"C:\A\1=C:\A\1", r"C:\B\", r"C:\B\1=C:\B\1", r"C:\B\2=C:\A\2"]);
    let mut m = mem(&[r"C:\A\1", r"C:\B\1"], &[r"C:\A\1"], &[r"C:\B"]);
    assert_eq!(m.run(FO_COPY, 0), Outcome { code: DE_OPCANCELLED, aborted: true });
    let mut m = mem(&[r"C:\A\1.X", r"C:\B\1.X", r"C:\B\1 (2).X"], &[r"C:\A\1.X"], &[r"C:\B"]);
    assert_eq!(m.run(FO_COPY, FOF_RENAMEONCOLLISION), OK);
    assert_eq!(m.files[r"C:\B\1 (3).X"].1, r"C:\A\1.X");
}

#[test]
fn deletes_trees_once_confirmed_and_leaves_what_a_link_leads_to() {
    let files = [r"C:\A\D\1", r"C:\A\D\E\2", r"C:\A\L\KEEP", r"C:\A\3"];
    let mut m = mem(&files, &[r"C:\A\D\", r"C:\A\L"], &[]);
    m.files.get_mut(r"C:\A\L").unwrap().0 |= ATTR_REPARSE;
    m.answers = [Answer::Yes].to_vec();
    assert_eq!(m.run(FO_DELETE, 0), OK);
    assert_eq!(m.asked.len(), 1);
    assert_eq!(m.tree(), [r"C:\A\", r"C:\A\3=C:\A\3", r"C:\A\L\KEEP=C:\A\L\KEEP"]);
    let mut m = mem(&files, &[r"C:\A\D"], &[]);
    assert_eq!(m.run(FO_DELETE, 0), Outcome { code: DE_OPCANCELLED, aborted: true });
    assert_eq!(m.files.len(), 8);
}

#[test]
fn refuses_what_would_eat_itself() {
    let f = [r"C:\A\1", r"C:\A\S\"];
    let code = |from: &'static str, to: &'static str, func| mem(&f, &[from], &[to]).run(func, QUIET).code;
    assert_eq!(code(r"C:\A\1", r"C:\A", FO_COPY), DE_SAMEFILE);
    assert_eq!(code(r"C:\A", r"C:\A\S", FO_MOVE), DE_DESTSUBTREE);
    assert_eq!(code(r"C:\A\NONE", r"C:\B", FO_COPY), ERROR_FILE_NOT_FOUND);
    assert_eq!(code(r"C:\", r"C:\B", FO_DELETE), ERROR_FILE_NOT_FOUND);
    assert_eq!(mem(&f, &[], &[r"C:\B"]).run(FO_COPY, QUIET).code, DE_INVALIDFILES);
    assert_eq!(mem(&f, &[], &[]).run(FO_DELETE, QUIET).code, DE_INVALIDFILES);
    assert_eq!(mem(&f, &[r"C:\A\1"], &[]).run(9, QUIET).code, ERROR_INVALID_PARAMETER);
    let mut m = mem(&f, &[r"C:\"], &[]);
    m.files.insert(r"C:\".to_string(), (ATTR_DIRECTORY, String::new()));
    assert_eq!(m.run(FO_DELETE, QUIET).code, DE_ROOTDIR);
    assert_eq!(m.files.len(), 4);
}

#[test]
fn renames_one_file_and_nothing_onto_another() {
    let mut m = mem(&[r"C:\A\1", r"C:\A\2"], &[r"C:\A\1"], &[r"C:\A\3"]);
    assert_eq!(m.run(FO_RENAME, 0), OK);
    assert_eq!(m.tree(), [r"C:\A\", r"C:\A\2=C:\A\2", r"C:\A\3=C:\A\1"]);
    assert_eq!(mem(&[r"C:\A\1", r"C:\A\2"], &[r"C:\A\1"], &[r"C:\A\2"]).run(FO_RENAME, QUIET).code, 183);
    assert_eq!(mem(&[r"C:\A\1"], &[r"C:\A\1", r"C:\A\2"], &[r"C:\A\3"]).run(FO_RENAME, 0).code, DE_MANYDEST);
}

#[test]
fn type_names() {
    let t = |n: &str, d| {
        let mut p = PathBuf::new();
        type_name(&n.encode_utf16().collect::<Vec<_>>(), d, &mut p);
        String::from_utf16(p.units()).unwrap()
    };
    assert_eq!(t("a.exe", false), "Application");
    assert_eq!(t("a.b.cfg", false), "CFG File");
    assert_eq!(t("noext", false), "File");
    assert_eq!(t("a.exe", true), "File folder");
}
