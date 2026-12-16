use super::*;
extern crate std;
use std::string::String;
use std::vec::Vec;

const PRODUCT: &str = "{4D696E77-696E-4500-8000-000000000001}";

fn text(v: Value<'_>) -> String {
    let mut out = crate::tests::Text::default();
    v.write(&mut out);
    out.0
}

#[test]
fn install_with_options_and_properties() {
    let c = parse(r#"/i "C:\some dir\app.msi" /qn /l*v C:\log.txt ADDLOCAL=ALL TARGETDIR="C:\x y""#).unwrap();
    assert_eq!(c.action, Action::Install);
    let Target::Package(p) = c.target else { panic!("{:?}", c.target) };
    assert_eq!(text(p), r"C:\some dir\app.msi");
    assert_eq!(c.ui, Ui::None);
    assert_eq!(text(c.log.unwrap()), r"C:\log.txt");
    assert_eq!(c.properties().collect::<Vec<_>>(), [r#"ADDLOCAL=ALL"#, r#"TARGETDIR="C:\x y""#]);
}

#[test]
fn uninstall_by_product_code_in_both_forms() {
    for line in
        [std::format!("/x {PRODUCT} /quiet"), std::format!("/X{PRODUCT} /quiet"), std::format!("-uninstall {PRODUCT}")]
    {
        let c = parse(&line).unwrap();
        assert_eq!((c.action, c.target), (Action::Uninstall, Target::Product(PRODUCT)), "{line}");
    }
    // The UninstallString Windows writes (run 49606840429).
    let line = std::format!("/I{PRODUCT}");
    let c = parse(&line).unwrap();
    assert_eq!((c.action, c.target, c.ui), (Action::Install, Target::Product(PRODUCT), Ui::Full));
}

#[test]
fn ui_levels_and_restart_options() {
    for (opt, ui) in [
        ("/q", Ui::None),
        ("/qn", Ui::None),
        ("/QN+", Ui::None),
        ("/qb", Ui::Basic),
        ("/qb!", Ui::Basic),
        ("/qr", Ui::Reduced),
        ("/qf", Ui::Full),
        ("/passive", Ui::Basic),
        ("/quiet", Ui::None),
    ] {
        let line = std::format!("/i a.msi {opt} /norestart");
        let c = parse(&line).unwrap();
        assert_eq!(c.ui, ui, "{opt}");
        assert_eq!(
            c.ui.level(),
            match ui {
                Ui::None => 2,
                Ui::Basic => 3,
                Ui::Reduced => 4,
                Ui::Full => 5,
            }
        );
    }
    assert_eq!(text(parse("/i a.msi /log out.log").unwrap().log.unwrap()), "out.log");
}

#[test]
fn bad_command_lines_are_invalid() {
    for line in [
        "",
        "/i",
        "/i /qn",
        "/qn",
        "a.msi",
        "/i a.msi stray",
        "/i a.msi /x b.msi",
        "/i a.msi /qz",
        "/i a.msi /l",
        "/i a.msi /lz log",
        "/i a.msi /bogus",
        "/i \"a.msi",
        "/I{not-a-guid}",
    ] {
        assert_eq!(parse(line), Err(Bad::Invalid), "{line:?}");
    }
}

#[test]
fn other_actions_are_unsupported() {
    for (line, opt) in [("/a a.msi", "a"), ("/p patch.msp", "p"), ("/fa a.msi", "fa"), ("/update x.msp", "update")] {
        assert_eq!(parse(line), Err(Bad::Unsupported(opt)), "{line}");
    }
}

#[test]
fn product_codes() {
    assert!(is_product_code(PRODUCT));
    assert!(!is_product_code("{4D696E77-696E-4500-8000-00000000000}"));
    assert!(!is_product_code("4D696E77-696E-4500-8000-000000000001"));
    assert!(!is_product_code("{4D696E77x696E-4500-8000-000000000001}"));
}
