//! The built-in assembly store (D316): minwine's own manifests for the
//! in-box Common-Controls 6.0 and 5.82, written to
//! `C:\Windows\WinSxS\Manifests` when the prefix is created. Their files
//! resolve to `C:\Windows\System32`, which is SysWOW64 to a 32-bit
//! process (D1153).

use crate::compile::Ident;

/// The store's directory.
pub const DIR: &str = r"C:\Windows\WinSxS\Manifests";
/// Where store assemblies' files are.
pub const FILES_DIR: &str = r"C:\Windows\System32";

/// The class names comctl32 registers (`WC_*` and the other names in
/// Microsoft's `commctrl.h` documentation).
macro_rules! classes {
    ($v:literal) => {
        concat!(
            "<windowClass versioned=\"",
            $v,
            "\">Button</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ButtonListBox</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ComboBoxEx32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ComboLBox</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ComboBox</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">Edit</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ListBox</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">NativeFontCtl</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ReBarWindow32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ScrollBar</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">Static</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysAnimate32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysDateTimePick32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysHeader32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysIPAddress32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysLink</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysListView32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysMonthCal32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysPager</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysTabControl32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">SysTreeView32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">ToolbarWindow32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">tooltips_class32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">msctls_hotkey32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">msctls_progress32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">msctls_statusbar32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">msctls_trackbar32</windowClass>",
            "<windowClass versioned=\"",
            $v,
            "\">msctls_updown32</windowClass>",
        )
    };
}

/// The Common-Controls 6.0 manifest for assembly version `$v`.
macro_rules! comctl6 {
    ($v:literal, $arch:literal) => {
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
            "<!-- minwine's built-in assembly store (D316). -->\r\n",
            "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n",
            "<assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"",
            $v,
            "\" ",
            "processorArchitecture=\"",
            $arch,
            "\" publicKeyToken=\"6595b64144ccf1df\"/>\r\n",
            "<file name=\"comctl32.dll\">",
            classes!("yes"),
            "</file>\r\n</assembly>\r\n"
        )
    };
}

/// Common-Controls 6.0: the version the client run shows for 10.0.26100.8037
/// (`comctl-v6-context index=2 ... version="6.0.26100.8037"`, D605). Its
/// versioned class names are `6.0.26100.8037!<class>`.
pub const COMCTL6: &str = comctl6!("6.0.26100.8037", "amd64");
/// The same for 32-bit processes (D1153).
pub const COMCTL6_X86: &str = comctl6!("6.0.26100.8037", "x86");

/// The Common-Controls 5.82 manifest for architecture `$arch`.
macro_rules! comctl5 {
    ($arch:literal) => {
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
            "<!-- minwine's built-in assembly store (D316). -->\r\n",
            "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n",
            "<assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"5.82.19041.1\" ",
            "processorArchitecture=\"",
            $arch,
            "\" publicKeyToken=\"6595b64144ccf1df\"/>\r\n",
            "<file name=\"comctl32.dll\">",
            classes!("no"),
            "</file>\r\n</assembly>\r\n"
        )
    };
}

/// Common-Controls 5.82, the system default context's (run r1: without a
/// manifest Windows redirects comctl32.dll to its 5.82 assembly, and
/// `Button` is not versioned).
pub const COMCTL5: &str = comctl5!("amd64");
/// The same for 32-bit processes (D1153).
pub const COMCTL5_X86: &str = comctl5!("x86");

/// Texts an earlier minwine wrote for a store file that a later one
/// changes (D605): a prefix's file that still holds exactly one of them is
/// minwine's, and is rewritten with [`FILES`]' text; any other content is
/// kept, as someone may have edited it. Name in [`DIR`], old text.
pub const SUPERSEDED: &[(&str, &str)] =
    &[("amd64_microsoft.windows.common-controls_6595b64144ccf1df_6.0_none.manifest", comctl6!("6.0.19041.1", "amd64"))];

/// The store's files: name in [`DIR`], text.
pub const FILES: &[(&str, &str)] = &[
    ("amd64_microsoft.windows.common-controls_6595b64144ccf1df_6.0_none.manifest", COMCTL6),
    ("amd64_microsoft.windows.common-controls_6595b64144ccf1df_5.82_none.manifest", COMCTL5),
    ("x86_microsoft.windows.common-controls_6595b64144ccf1df_6.0_none.manifest", COMCTL6_X86),
    ("x86_microsoft.windows.common-controls_6595b64144ccf1df_5.82_none.manifest", COMCTL5_X86),
];

/// A process's `processorArchitecture` (D1153): 64-bit, and 32-bit.
pub const AMD64: &str = "amd64";
pub const X86: &str = "x86";

/// The Visual C++ 2005 runtime that minwine has built in, for 32-bit processes
/// (D1637): `msvcr80.dll` and `msvcp80.dll`. Its version is above every one that
/// a redistributable of Visual Studio 2005 has.
const VC80_CRT_X86: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n",
    "<!-- minwine's built-in assembly store (D1637). -->\r\n",
    "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\r\n",
    "<assemblyIdentity type=\"win32\" name=\"Microsoft.VC80.CRT\" version=\"8.0.50727.65535\" ",
    "processorArchitecture=\"x86\" publicKeyToken=\"1fc8b3b9a1e18e3b\"/>\r\n",
    "<file name=\"msvcr80.dll\"/>\r\n<file name=\"msvcp80.dll\"/>\r\n</assembly>\r\n"
);

/// The versions of the assembly that its publisher policy redirects, as
/// Microsoft's do: those of Visual C++ 2005's betas, and of its releases.
const VC80_CRT_VERSIONS: [core::ops::RangeInclusive<[u16; 4]>; 2] =
    [[8, 0, 41204, 256]..=[8, 0, 50608, 0], [8, 0, 50727, 42]..=[8, 0, 50727, 65535]];

/// The assembly to take for `id` when neither the store on disk nor the program
/// has one: its file name in [`DIR`], where no such file is, and its text. An
/// installed or a private one is Microsoft's and has everything, so this comes
/// after both. Its files are in [`FILES_DIR`].
pub fn fallback(id: &Ident, arch: &str) -> Option<(&'static str, &'static str)> {
    let asked = id.version?;
    let is = id.is_neutral_for(arch)
        && arch == X86
        && id.name.as_str().eq_ignore_ascii_case("Microsoft.VC80.CRT")
        && id.token.as_str().eq_ignore_ascii_case("1fc8b3b9a1e18e3b")
        && VC80_CRT_VERSIONS.iter().any(|versions| versions.contains(&asked));
    is.then_some(("x86_microsoft.vc80.crt_1fc8b3b9a1e18e3b_8.0.50727.65535_none.manifest", VC80_CRT_X86))
}

/// The store file name for a request of a process of architecture `arch`
/// (lower-case name and token, the requested `a.b`; D316), written into
/// `out`.
pub fn file_name<'o>(id: &Ident, arch: &str, out: &'o mut [u8]) -> Option<&'o str> {
    let v = id.version?;
    if !id.is_neutral_for(arch) || id.name.as_str().is_empty() || id.token.as_str().is_empty() {
        return None;
    }
    let mut n = 0;
    let mut push = |s: &[u8], lower: bool| -> Option<()> {
        for &c in s {
            *out.get_mut(n)? = if lower { c.to_ascii_lowercase() } else { c };
            n += 1;
        }
        Some(())
    };
    push(arch.as_bytes(), false)?;
    push(b"_", false)?;
    push(id.name.as_str().as_bytes(), true)?;
    push(b"_", false)?;
    push(id.token.as_str().as_bytes(), true)?;
    push(b"_", false)?;
    let mut num = [0u8; 12];
    for (k, part) in v[..2].iter().enumerate() {
        let mut x = *part;
        let mut t = 0;
        loop {
            num[t] = b'0' + (x % 10) as u8;
            t += 1;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        num[..t].reverse();
        push(&num[..t], false)?;
        if k == 0 {
            push(b".", false)?;
        }
    }
    push(b"_none.manifest", false)?;
    let len = n;
    core::str::from_utf8(&out[..len]).ok()
}
