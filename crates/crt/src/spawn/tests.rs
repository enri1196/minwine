extern crate std;

use std::string::String;
use std::vec;
use std::vec::Vec;

use super::*;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn text(v: &[u16]) -> String {
    String::from_utf16(v).unwrap()
}

fn joined(args: &[&str]) -> Result<(String, usize), u32> {
    let a: Vec<Vec<u16>> = args.iter().map(|s| w(s)).collect();
    let mut out = Vec::new();
    let n = join(a.len(), |i| a[i].as_slice(), |u| out.push(u))?;
    assert_eq!(out.pop(), Some(0), "NUL-terminated");
    assert_eq!(out.len(), n);
    Ok((text(&out), n))
}

#[test]
fn join_is_single_spaces_without_quoting() {
    // r2/r3 argv-v: spaces, tabs, quotes and backslashes pass unchanged,
    // an empty argument is two spaces, argv[0] is as given.
    let (s, _) = joined(&["my prog", "@argv", "two words", "tab\there", "q\"uote", "back\\\"q", "", "end"]).unwrap();
    assert_eq!(s, "my prog @argv two words tab\there q\"uote back\\\"q  end");
    let (s, _) = joined(&["\"quoted0\"", "x"]).unwrap();
    assert_eq!(s, "\"quoted0\" x");
    assert_eq!(joined(&["only"]).unwrap().0, "only");
}

#[test]
fn join_bounds_the_line_at_32766_units() {
    // r2 errno-long: 32,766 units run; 32,767 and 32,768 are 206.
    let fill = |total: usize| -> String { "a".repeat(total - 2) };
    assert_eq!(joined(&["x", &fill(32_766)]).unwrap().1, 32_766);
    assert_eq!(joined(&["x", &fill(32_767)]), Err(206));
    assert_eq!(joined(&["x", &fill(32_768)]), Err(206));
    // Nothing is written when the line is too long.
    let long = w(&"b".repeat(40_000));
    let mut n = 0;
    assert_eq!(join(1, |_| long.as_slice(), |_| n += 1), Err(206));
    assert_eq!(n, 0);
}

type Block = Result<Vec<String>, u32>;

fn block(entries: &[&str], drives: &[&str], root: Option<&str>) -> Block {
    let e: Vec<Vec<u16>> = entries.iter().map(|s| w(s)).collect();
    let d: Vec<Vec<u16>> = drives.iter().map(|s| w(s)).collect();
    let r = root.map(w);
    let rs = r.as_deref();
    let mut out = Vec::new();
    let n = env_block(e.len(), |i| e[i].as_slice(), d.len(), |i| d[i].as_slice(), rs.as_ref(), |u| out.push(u))?;
    assert_eq!(n, out.len());
    assert_eq!(&out[out.len() - 2..], &[0, 0], "double NUL");
    let body = &out[..out.len() - 1];
    Ok(body.split(|&u| u == 0).filter(|s| !s.is_empty()).map(text).collect())
}

#[test]
fn env_block_keeps_the_list_and_appends_system_root() {
    // r2/r3 env-explicit: order kept, duplicates and case kept, =Q: as
    // given, SystemRoot appended after the list.
    let got = block(&["M9P_Z=z", "M9P_A=a", "m9p_lower=l", "=Q:=Q:\\", "M9P_D=1", "M9P_D=2"], &[], Some(r"C:\Windows"));
    assert_eq!(
        got.unwrap(),
        ["M9P_Z=z", "M9P_A=a", "m9p_lower=l", "=Q:=Q:\\", "M9P_D=1", "M9P_D=2", r"SystemRoot=C:\Windows"]
    );
}

#[test]
fn env_block_counts_any_case_of_system_root_as_present() {
    // r3 sysroot: SYSTEMROOT=x counts as present.
    assert_eq!(block(&["M9P_A=a", "SYSTEMROOT=x"], &[], Some(r"C:\Windows")).unwrap(), ["M9P_A=a", "SYSTEMROOT=x"]);
    assert_eq!(block(&["systemroot="], &[], Some("r")).unwrap(), ["systemroot="]);
    // A longer or shorter name does not count.
    assert_eq!(block(&["SystemRootX=1"], &[], Some("r")).unwrap(), ["SystemRootX=1", "SystemRoot=r"]);
}

#[test]
fn env_block_empty_list() {
    // r2/r3 env-empty: only SystemRoot.
    assert_eq!(block(&[], &[], Some("r")).unwrap(), ["SystemRoot=r"]);
    // Without a SystemRoot either: two NULs.
    let mut out = Vec::new();
    let none: Option<&&[u16]> = None;
    let n = env_block(0, |_| &[][..], 0, |_| &[][..], none, |u| out.push(u)).unwrap();
    assert_eq!((n, out), (2, vec![0, 0]));
}

#[test]
fn env_block_puts_the_drive_variables_first() {
    // D676 item 1: the process's = variables come first.
    assert_eq!(block(&["M9P_A=a"], &["=C:=C:\\x"], Some("r")).unwrap(), ["=C:=C:\\x", "M9P_A=a", "SystemRoot=r"]);
}

#[test]
fn env_block_refuses_an_entry_without_equals() {
    // r1 env-noeq: 87 (CreateProcessW refuses the block natively).
    assert_eq!(block(&["M9P_NOEQ", "M9P_OK=ok"], &[], Some("r")), Err(87));
    let mut n = 0;
    let e = [w("M9P_OK=ok"), w("BAD")];
    let none: Option<&&[u16]> = None;
    assert_eq!(env_block(2, |i| e[i].as_slice(), 0, |_| &[][..], none, |_| n += 1), Err(87));
    assert_eq!(n, 0);
    // "=" alone has an equals sign.
    assert!(block(&["="], &[], None).is_ok());
}

#[test]
fn names_ends_at_the_first_equals_after_the_first_unit() {
    let e = w("=C:=C:\\");
    assert!(names(&e.as_slice(), b"=C:"));
    let e = w("SystemRoot=x");
    assert!(names(&e.as_slice(), b"SYSTEMROOT"));
    assert!(!names(&e.as_slice(), b"SystemRoo"));
    let e = w("Syst\u{e9}mRoot=x");
    assert!(!names(&e.as_slice(), b"SystemRoot"));
}

#[test]
fn separators_and_extensions() {
    let has = |s: &str| has_extension(&w(s).as_slice());
    let sep = |s: &str| has_separator(&w(s).as_slice());
    assert!(has("m9cps.exe") && has("m9cps.") && has("M9CPS.EXE") && has("a.b\\c.d"));
    assert!(!has("m9cps") && !has("dir.x\\prog") && !has("dir.x/prog") && !has(""));
    assert!(sep("sub\\x") && sep("sub/x") && sep(".\\x") && sep("C:x"));
    assert!(!sep("m9cps.exe"));
}

/// A file system of (path, kind) entries; anything else is missing.
fn fs<'a>(files: &'a [(&'a str, Kind)]) -> impl FnMut(&[u16]) -> Kind + 'a {
    move |p: &[u16]| {
        let s = text(&p[..p.len() - 1]).to_ascii_lowercase();
        files.iter().find(|(n, _)| n.to_ascii_lowercase() == s).map_or(Kind::Missing, |(_, k)| *k)
    }
}

/// Run the search; `start` succeeds for a file in `files`, gives 216 for a
/// batch file (minwine's CreateProcessW, D676 item 5), 5 for a directory
/// and 2 or 3 otherwise. Returns the started path or the error, and every
/// path given to `start`.
fn run(name: &str, path: Option<&str>, use_path: bool, files: &[(&str, Kind)]) -> (Result<String, u32>, Vec<String>) {
    let n = w(name);
    let p = path.map(w);
    let mut buf = vec![0u16; 32_768];
    let mut tried = Vec::new();
    let mut lookup = fs(files);
    let mut kind_of = fs(files);
    let r = search(
        &n.as_slice(),
        p.as_deref().as_ref(),
        use_path,
        &mut buf,
        |c| lookup(c),
        |c| {
            let s = text(&c[..c.len() - 1]);
            tried.push(s.clone());
            match kind_of(c) {
                Kind::File if s.ends_with(".bat") || s.ends_with(".cmd") => Err(216),
                Kind::File => Ok(s),
                Kind::Directory => Err(5),
                Kind::Missing if s.contains("nosuch") => Err(3),
                Kind::Missing => Err(2),
            }
        },
    );
    (r, tried)
}

const PATHDIR: &str = r"C:\p";

#[test]
fn search_order_of_extensions() {
    // r3 search-order: .com, .exe, .bat, .cmd; the bare name never.
    let all = [
        (r"C:\p\m9cps", Kind::File),
        (r"C:\p\m9cps.com", Kind::File),
        (r"C:\p\m9cps.exe", Kind::File),
        (r"C:\p\m9cps.bat", Kind::File),
        (r"C:\p\m9cps.cmd", Kind::File),
    ];
    assert_eq!(run("m9cps", Some(PATHDIR), true, &all).0, Ok(r"C:\p\m9cps.com".into()));
    assert_eq!(run("m9cps", Some(PATHDIR), true, &all[2..]).0, Ok(r"C:\p\m9cps.exe".into()));
    // A batch file is found and handed to CreateProcessW, whose failure
    // ends the search (216 is EINVAL, not ENOENT).
    let (r, tried) = run("m9cps", Some(PATHDIR), true, &[all[0], all[3], all[4]]);
    assert_eq!(r, Err(216));
    assert_eq!(tried, [r"C:\p\m9cps.bat"]);
    assert_eq!(run("m9cps", Some(PATHDIR), true, &all[..1]).0, Err(2));
}

#[test]
fn search_explicit_extensions_run_as_given() {
    let files = [(r"C:\p\m9cps.m9x", Kind::File), (r"C:\p\m9cps", Kind::File)];
    assert_eq!(run("m9cps.m9x", Some(PATHDIR), true, &files).0, Ok(r"C:\p\m9cps.m9x".into()));
    // A trailing dot is an (empty) extension: the name goes as given.
    let (_, tried) = run("m9cps.", Some(PATHDIR), true, &files);
    assert_eq!(tried, ["m9cps.", r"C:\p\m9cps."]);
}

#[test]
fn search_the_working_directory_first_even_without_path() {
    let files = [("m9cpw.exe", Kind::File), (r"C:\p\m9cpw.exe", Kind::File)];
    assert_eq!(run("m9cpw", Some(PATHDIR), true, &files).0, Ok("m9cpw.exe".into()));
    assert_eq!(run("m9cpw", None, true, &files[..1]).0, Ok("m9cpw.exe".into()));
    assert_eq!(run("m9cpw", Some(";"), true, &files[..1]).0, Ok("m9cpw.exe".into()));
    // r3 search-nopath-exe: no PATH, not in the working directory.
    assert_eq!(run("m9cps.exe", None, true, &[]).0, Err(2));
    assert_eq!(run("m9cps.exe", Some(";"), true, &[]), (Err(2), vec!["m9cps.exe".into()]));
}

#[test]
fn search_names_with_a_separator_are_not_searched() {
    let files = [(r"sub\m9cpq.exe", Kind::File), (r"C:\p\sub\m9cpq.exe", Kind::File)];
    assert_eq!(run(r"sub\m9cpq", Some(PATHDIR), true, &files).0, Ok(r"sub\m9cpq.exe".into()));
    assert_eq!(run("sub/m9cpq.exe", Some(PATHDIR), true, &[]).1, ["sub/m9cpq.exe"]);
    // r3 search-sep-notfound: CreateProcessW's 3 is the result.
    assert_eq!(run(r"nosuch\m9cps.exe", Some(PATHDIR), true, &[]), (Err(3), vec![r"nosuch\m9cps.exe".into()]));
}

#[test]
fn search_skips_directories_and_empty_entries() {
    // r3 search-dir and search-dir-and-exe.
    let files = [(r"C:\p\m9cpdir", Kind::Directory), (r"C:\p\m9cpdir.com", Kind::Directory)];
    assert_eq!(run("m9cpdir", Some(PATHDIR), true, &files).0, Err(2));
    let files = [(r"C:\p\m9cpdirx", Kind::Directory), (r"C:\p\m9cpdirx.exe", Kind::File)];
    assert_eq!(run("m9cpdirx", Some(PATHDIR), true, &files).0, Ok(r"C:\p\m9cpdirx.exe".into()));
    let files = [(r"C:\q\x.exe", Kind::File)];
    assert_eq!(run("x", Some(r";;C:\none;C:\q\;"), true, &files).0, Ok(r"C:\q\x.exe".into()));
    assert_eq!(run("x", Some("C:/q/"), true, &[("C:/q/x.exe", Kind::File)]).0, Ok("C:/q/x.exe".into()));
}

#[test]
fn search_plain_forms_add_extensions_without_path() {
    // r3 search-v-noext: _spawnv of <dir>\m9cps runs m9cps.com.
    let files = [(r"C:\p\m9cps", Kind::File), (r"C:\p\m9cps.com", Kind::File)];
    assert_eq!(run(r"C:\p\m9cps", None, false, &files).0, Ok(r"C:\p\m9cps.com".into()));
    assert_eq!(run("m9cps", Some(PATHDIR), false, &[(r"C:\p\m9cps.exe", Kind::File)]).0, Err(2));
    // A directory named with an extension goes to CreateProcessW (r3
    // errno-directory: 5, EACCES).
    assert_eq!(run(r"C:\m9cp.tmp", None, false, &[(r"C:\m9cp.tmp", Kind::Directory)]).0, Err(5));
}

#[test]
fn search_stops_at_a_failure_other_than_enoent() {
    let files = [("x.exe", Kind::Directory), (r"C:\p\x.exe", Kind::File)];
    // A directory with an extension in the working directory: 5 stops it.
    assert_eq!(run("x.exe", Some(PATHDIR), true, &files).0, Err(5));
}

#[test]
fn search_reports_names_that_do_not_fit() {
    let long = "a".repeat(40_000);
    assert_eq!(run(&long, None, false, &[]).0, Err(206));
}

#[test]
fn pipe_modes_of_the_native_runs() {
    // r2/r3 pipe-mode.
    let ok = |m, text, inherit| assert_eq!(pipe_mode(m), Some(PipeMode { text, inherit }), "{m:#x}");
    ok(0, None, true);
    ok(O_TEXT, Some(true), true);
    ok(O_BINARY, Some(false), true);
    ok(O_NOINHERIT, None, false);
    ok(O_TEXT | O_NOINHERIT, Some(true), false);
    ok(O_BINARY | O_NOINHERIT, Some(false), false);
    for bad in [0x10000, 0x20000, 0x40000, 0x10000 | O_NOINHERIT, O_TEXT | O_BINARY, 0x0080_0000, 0x0002] {
        assert_eq!(pipe_mode(bad), None, "{bad:#x}");
    }
}

#[test]
fn the_interpreter_line_is_comspec_switch_command_unquoted() {
    // r3 interp-popr0, sysenv-*-sys: `<ComSpec> /c <command>`, the command
    // as given (quotes and spaces unchanged), ComSpec unquoted.
    let switch = &SWITCH[..2];
    assert_eq!(text(switch), "/c");
    assert_eq!(SWITCH[2], 0);
    let line = |comspec: &str, command: &str| -> String {
        let (c, m) = (w(comspec), w(command));
        let parts: [&[u16]; 3] = [&c, switch, &m];
        let mut out = Vec::new();
        join(3, |i| parts[i], |u| out.push(u)).unwrap();
        out.pop();
        text(&out)
    };
    assert_eq!(line(r"C:\a b\self.exe", "@interp k 0 out \"a b\""), "C:\\a b\\self.exe /c @interp k 0 out \"a b\"");
    assert_eq!(line("cmd.exe", "\"quoted\""), "cmd.exe /c \"quoted\"");
    assert_eq!(line("x", ""), "x /c ");
    assert_eq!(text(&INTERPRETER[..7]), "cmd.exe");
    assert_eq!(INTERPRETER[7], 0);
}

#[test]
fn the_interpreter_falls_back_only_for_a_missing_or_refused_comspec() {
    assert!(interpreter_fallback(dosmap::ENOENT));
    assert!(interpreter_fallback(dosmap::EACCES));
    for e in [0, dosmap::EINVAL, dosmap::ENOEXEC, dosmap::E2BIG, dosmap::ENOMEM, dosmap::EMFILE] {
        assert!(!interpreter_fallback(e), "{e}");
    }
}

#[test]
fn popen_modes_of_the_native_runs() {
    let m = |s: &str| popen_mode(&w(s).as_slice());
    let ok = |write, text, stray| Some(PopenMode { write, text, stray });
    // r3 popen-*: r, w, rt, rb, wt, wb work; r+ gives a stream and runs the
    // handler; x and an empty mode are NULL with EINVAL.
    assert_eq!(m("r"), ok(false, None, false));
    assert_eq!(m("w"), ok(true, None, false));
    assert_eq!(m("rt"), ok(false, Some(true), false));
    assert_eq!(m("rb"), ok(false, Some(false), false));
    assert_eq!(m("wt"), ok(true, Some(true), false));
    assert_eq!(m("wb"), ok(true, Some(false), false));
    assert_eq!(m("r+"), ok(false, None, true));
    assert_eq!(m("x"), None);
    assert_eq!(m(""), None);
    // Not observed natively (D679): the last of t and b counts, a stray
    // character anywhere after the first is reported once, the first
    // character is case-sensitive.
    assert_eq!(m("rtb"), ok(false, Some(false), false));
    assert_eq!(m("wbt"), ok(true, Some(true), false));
    assert_eq!(m("w+b"), ok(true, Some(false), true));
    assert_eq!(m("R"), None);
    assert_eq!(m("+r"), None);
}
