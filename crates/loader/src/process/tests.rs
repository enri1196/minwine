use super::*;

type P = RtlUserProcessParameters;

fn fixture(name: &str) -> (Image, Vec<u8>) {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let image = pe::parse(&bytes).unwrap();
    let mapped = pe::map(&bytes, &image);
    (image, mapped)
}

fn wide(b: &[u8]) -> String {
    String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
}

/// The structure at the start of a parameters block.
fn params_of(b: &[u8]) -> P {
    P::read_from(b).unwrap()
}

/// A `UNICODE_STRING` of a block `b` built for `base`: its text, and its
/// `MaximumLength`.
fn unicode_at(b: &[u8], base: u64, s: UnicodeString) -> (String, u16) {
    let len = s.length as usize;
    let max = s.maximum_length;
    let buf = (s.buffer.addr() - base) as usize;
    assert!(buf >= P::SIZE && buf + max as usize <= b.len(), "buffer inside the block");
    assert_eq!(&b[buf + len..buf + len + 2], &[0, 0], "NUL-terminated");
    (wide(&b[buf..buf + len]), max)
}

/// `CommandLineToArgvW`'s rules for the arguments after the first, written
/// from Microsoft's documentation, to check [`command_line`] round-trips.
fn parse_args(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    loop {
        while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
            i += 1;
        }
        if i == chars.len() {
            return out;
        }
        let (mut arg, mut quoted) = (String::new(), false);
        while i < chars.len() && (quoted || (chars[i] != ' ' && chars[i] != '\t')) {
            match chars[i] {
                '\\' => {
                    let n = chars[i..].iter().take_while(|&&c| c == '\\').count();
                    i += n;
                    if chars.get(i) == Some(&'"') {
                        arg.extend(std::iter::repeat_n('\\', n / 2));
                        if n % 2 == 1 {
                            arg.push('"');
                            i += 1;
                        }
                    } else {
                        arg.extend(std::iter::repeat_n('\\', n));
                    }
                }
                '"' if quoted && chars.get(i + 1) == Some(&'"') => {
                    arg.push('"');
                    i += 2;
                }
                '"' => {
                    quoted = !quoted;
                    i += 1;
                }
                c => {
                    arg.push(c);
                    i += 1;
                }
            }
        }
        out.push(arg);
    }
}

#[test]
fn command_line_round_trips_through_command_line_to_argv() {
    let args: Vec<String> = [
        "plain",
        "",
        "two words",
        "tab\there",
        r"C:\path\",
        r#"quote"inside"#,
        r#"back\"slash"#,
        r"trailing\\",
        r#"\\"both\\"#,
        "\"",
        "uni\u{e8}code",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let mut argv = vec![r"C:\app\t.exe".to_string()];
    argv.extend(args.iter().cloned());
    let cl = command_line(&argv).unwrap();
    let (first, rest) = cl.split_once(' ').unwrap();
    assert_eq!(first, r"C:\app\t.exe");
    assert_eq!(parse_args(rest), args);
}

#[test]
fn command_line_first_argument_and_limits() {
    assert_eq!(command_line(&[r"C:\app\a b.exe".into(), "x".into()]).unwrap(), r#""C:\app\a b.exe" x"#);
    assert_eq!(command_line(&[r"C:\app\t.exe".into()]).unwrap(), r"C:\app\t.exe");
    assert_eq!(command_line(&[]).unwrap(), "");
    assert!(matches!(command_line(&["a\"b".into()]), Err(LoadError::BadFileName(_))));
    let long = "x".repeat(MAX_COMMAND_LINE);
    assert_eq!(command_line(std::slice::from_ref(&long)).unwrap().len(), MAX_COMMAND_LINE);
    assert_eq!(command_line(&[long, "y".into()]), Err(LoadError::CommandLineTooLong));
}

#[test]
fn image_path_validates_the_file_name() {
    assert_eq!(image_path("hello.exe").unwrap(), r"C:\app\hello.exe");
    assert_eq!(image_path("with space.exe").unwrap(), r"C:\app\with space.exe");
    for bad in ["", "a:b.exe", "a\"b.exe", "a\\b", "a/b", "a|b", "a?b", "a*b", "a<b", "a>b", "tab\t", "dot.", "sp "] {
        assert!(matches!(image_path(bad), Err(LoadError::BadFileName(_))), "{bad:?}");
    }
    assert!(image_path(&"x".repeat(256)).is_err());
}

#[test]
fn environment_is_fixed_overridable_and_sorted() {
    let env = environment(6, &[]).unwrap();
    let names: Vec<&str> = env.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names.len(), BASE_ENVIRONMENT.len() + 1);
    assert!(env.contains(&("NUMBER_OF_PROCESSORS".into(), "6".into())), "the PEB's count");
    let mut sorted = names.clone();
    sorted.sort_by_key(|k| k.to_ascii_uppercase());
    assert_eq!(names, sorted);
    assert!(env.contains(&("SystemRoot".into(), r"C:\Windows".into())));
    assert!(!names.contains(&"HOME"), "the host environment is never passed through");

    let extra =
        [("path".into(), r"C:\x".into()), ("NEW".into(), "1".into()), ("number_of_processors".into(), "2".into())];
    let env = environment(6, &extra).unwrap();
    assert!(env.contains(&("PATH".into(), r"C:\x".into())), "case-insensitive replace keeps the first spelling");
    assert!(env.contains(&("NEW".into(), "1".into())));
    assert!(env.contains(&("NUMBER_OF_PROCESSORS".into(), "2".into())), "--env may override it");
    assert_eq!(env.len(), BASE_ENVIRONMENT.len() + 2);

    for bad in [
        ("".to_string(), "v".to_string()),
        ("A=B".into(), "v".into()),
        ("A\0".into(), "v".into()),
        ("A".into(), "\0".into()),
    ] {
        assert!(matches!(environment(1, &[bad]), Err(LoadError::BadEnvironment(_))));
    }
}

#[test]
fn environment_block_encoding_and_bound() {
    let b = environment_block(&[("A".into(), "1".into()), ("B".into(), "".into())]).unwrap();
    assert_eq!(wide(&b), "A=1\0B=\0\0");
    assert_eq!(environment_block(&[]).unwrap(), vec![0, 0]);
    let huge = vec![("X".to_string(), "y".repeat(MAX_ENVIRONMENT / 2))];
    assert_eq!(environment_block(&huge), Err(LoadError::EnvironmentTooLarge));
}

#[test]
fn process_parameters_layout() {
    let base = 0x5_0000;
    let p = ProcessParams::new(r"C:\app\t.exe".into(), r"C:\app\t.exe a".into(), 0x6_0000, 0x40);
    let b = process_parameters(&p, base).unwrap();
    assert_eq!(b.len(), process_parameters_len(&p).unwrap());
    let s = params_of(&b);
    assert_eq!(s.maximum_length as usize, b.len());
    assert_eq!(s.length as usize, b.len());
    assert_eq!(s.flags, P::FLAG_NORMALIZED);
    assert_eq!(s.console_handle, 0);
    assert_eq!(s.standard_input, 4);
    assert_eq!(s.standard_output, 8);
    assert_eq!(s.standard_error, 12);
    assert_eq!(s.environment, 0x6_0000);
    assert_eq!(s.environment_size, 0x40);
    assert_eq!(s.current_directory.handle, 0);
    let mut p = p;
    p.current_directory_handle = Handle(0x10);
    p.console_handle = nt_types::console::CONNECTION_MARKER;
    let s = params_of(&process_parameters(&p, base).unwrap());
    assert_eq!(s.current_directory.handle, 0x10);
    assert_eq!(s.console_handle, nt_types::console::CONNECTION_MARKER, "D651 item 1");
    assert_eq!((s.console_flags, s._pad0), (0, [0; 4]));
    p.console_flags = P::CONSOLE_IGNORE_CTRL_C;
    assert_eq!((s.window_flags, s.show_window_flags), (0, 0));
    p.show_window = Some(7);
    let b = process_parameters(&p, base).unwrap();
    let s = params_of(&b);
    assert_eq!((s.console_flags, s._pad0), (1, [0; 4]), "D654 item 2: CREATE_NEW_PROCESS_GROUP");
    assert_eq!((s.window_flags, s.show_window_flags), (1, 7), "D1138: STARTF_USESHOWWINDOW");
    assert_eq!(unicode_at(&b, base, s.current_directory.dos_path), (r"C:\work\".into(), 520));
    assert_eq!(unicode_at(&b, base, s.image_path_name).0, r"C:\app\t.exe");
    assert_eq!(unicode_at(&b, base, s.command_line).0, r"C:\app\t.exe a");
    assert_eq!(unicode_at(&b, base, s.window_title).0, r"C:\app\t.exe");
    for empty in [s.dll_path, s.desktop_info, s.shell_info, s.runtime_data] {
        assert_eq!(empty, UnicodeString::default());
    }
}

#[test]
fn process_parameters_carry_the_runtime_data() {
    // D674 item 7: the creator's lpReserved2 bytes in RuntimeData, after the
    // strings, Length and MaximumLength their count, the buffer absolute.
    let base = 0x5_0000;
    let mut p = ProcessParams::new(r"C:\app\t.exe".into(), r"C:\app\t.exe a".into(), 0x6_0000, 0x40);
    let without = process_parameters(&p, base).unwrap();
    for data in [vec![0x5A], (0..=255u8).cycle().take(580).collect::<Vec<u8>>(), vec![7; MAX_RUNTIME_DATA]] {
        p.runtime_data = Some(data.clone());
        let b = process_parameters(&p, base).unwrap();
        assert_eq!(b.len(), process_parameters_len(&p).unwrap());
        assert_eq!(b.len(), without.len().next_multiple_of(8) + data.len());
        let s = params_of(&b);
        assert_eq!(s.length as usize, b.len());
        let f = s.runtime_data;
        assert_eq!(f.length as usize, data.len());
        assert_eq!(f.maximum_length as usize, data.len());
        let at = (f.buffer.addr() - base) as usize;
        assert!(at >= without.len(), "after the strings");
        assert_eq!(&b[at..at + data.len()], data.as_slice());
        // The strings are where they were.
        assert_eq!(&b[P::SIZE..without.len()], &without[P::SIZE..]);
        assert_eq!(unicode_at(&b, base, s.command_line).0, r"C:\app\t.exe a");
    }
    // Empty is no runtime data; more than a WORD's worth is refused.
    p.runtime_data = Some(Vec::new());
    assert_eq!(process_parameters(&p, base).unwrap(), without);
    p.runtime_data = Some(vec![0; MAX_RUNTIME_DATA + 1]);
    assert_eq!(process_parameters(&p, base), Err(LoadError::RuntimeDataTooLarge));
    assert_eq!(process_parameters_len(&p), Err(LoadError::RuntimeDataTooLarge));
}

#[test]
fn process_parameters_refuses_a_long_current_directory() {
    let mut p = ProcessParams::new("a".into(), "a".into(), 0, 0);
    p.current_directory = "x".repeat(P::CURRENT_DIRECTORY_CHARS);
    assert!(process_parameters(&p, 0).is_err());
}

#[test]
fn peb_fields() {
    let b = peb(&PebInfo {
        image_base: 0x1_4000_0000,
        process_parameters: 0x5_0000,
        number_of_processors: 8,
        subsystem: 3,
        subsystem_version: (10, 0),
    });
    assert_eq!(b.len(), Peb::ALLOC_SIZE);
    let p = Peb::read_from(&b).unwrap();
    assert_eq!(p.being_debugged, 0);
    assert_eq!(p.image_base_address, 0x1_4000_0000);
    assert_eq!(p.ldr, 0);
    assert_eq!(p.process_parameters, 0x5_0000);
    assert_eq!(p.process_heap, 0);
    assert_eq!(p.number_of_processors, 8);
    assert_eq!(p.os_major_version, 10);
    assert_eq!(p.os_minor_version, 0);
    assert_eq!(p.os_build_number, 26100);
    assert_eq!(p.os_platform_id, 2);
    assert_eq!(p.image_subsystem, 3);
    assert_eq!(p.session_id, 1);
    assert_eq!((p.image_subsystem_major_version, p.image_subsystem_minor_version), (10, 0));
    assert!(b[Peb::SIZE..].iter().all(|&x| x == 0), "nothing past the structure");
}

#[test]
fn teb_fields_and_null_tls_pointer() {
    let info = TebInfo {
        teb: 0x7_0000,
        peb: 0x6_0000,
        stack_base: 0x20_0000,
        stack_limit: 0x10_1000,
        deallocation_stack: 0x10_0000,
        process_id: 42,
        thread_id: 43,
    };
    let b = teb(&info);
    assert_eq!(b.len(), Teb::ALLOC_SIZE);
    let t = Teb::read_from(&b).unwrap();
    assert_eq!(t.exception_list, 0, "ExceptionList is unused on x64");
    assert_eq!(t.stack_base, 0x20_0000);
    assert_eq!(t.stack_limit, 0x10_1000);
    assert_eq!(t.nt_tib_self, 0x7_0000);
    assert_eq!(t.client_id, ClientId { unique_process: 42, unique_thread: 43 });
    assert_eq!(t.thread_local_storage_pointer, 0, "the runtime lays out static TLS (D55)");
    assert_eq!(t.process_environment_block, 0x6_0000);
    assert_eq!(t.last_error_value, 0);
    assert_eq!(t.deallocation_stack, 0x10_0000);
    assert_eq!(t.tls_slots, [0; 64]);
    assert_eq!(t.current_locale, 0x409, "the user's default LCID (D862)");
    assert_eq!(u32::from_le_bytes(b[0x108..0x10C].try_into().unwrap()), 0x409, "CurrentLocale is at 0x108");
    assert!(b[Teb::SIZE..].iter().all(|&x| x == 0), "minwine's slots past the structure start NULL");
}

#[test]
fn kuser_shared_data_version_fields() {
    let b = kuser_shared_data();
    assert_eq!(b.len(), 0x1000);
    let k = KuserSharedData::read_from(&b).unwrap();
    assert_eq!(k.nt_major_version, 10);
    assert_eq!(k.nt_minor_version, 0);
    assert_eq!(k.nt_build_number, 26100);
    assert_eq!(k.nt_product_type, 1);
    assert_eq!(k.product_type_is_valid, 1);
    assert_eq!(k.native_processor_architecture, 9);
    assert_eq!(k.image_number_low, 0x8664);
    assert_eq!(k.image_number_high, 0x8664);
    assert_eq!(String::from_utf16(&k.nt_system_root[..11]).unwrap(), "C:\\Windows\0");
    // Native run r1 of m9_version_probe (D595).
    assert_eq!(k.test_ret_instruction, 0xC3);
    assert_eq!(k.active_group_count, 1);
    // The client run (D604).
    assert_eq!(k.suite_mask, 0x110);
    assert_eq!(k.mitigation_policies, 0x0A);
    assert_eq!(k.shared_data_flags, 0x100);
    assert_eq!(b[0x2ED], 0, "VirtualizationFlags: the machine's (D604)");
}

#[test]
fn accepts_executables_with_and_without_imports() {
    let (image, _) = fixture("min.exe");
    assert_eq!(check_image(&image, "min.exe", false), Ok(()));
    let (image, _) = fixture("fixexe.exe");
    assert_eq!(check_image(&image, "fixexe.exe", false), Ok(()), "imports bind from M3 (D46)");
}

#[test]
fn accepts_images_with_a_tls_directory() {
    // Static TLS is supported from M4 (D29 is superseded).
    let (mut image, _) = fixture("min.exe");
    image.dirs.tls = Some(pe::Dir { rva: 0x2000, size: 40 });
    assert_eq!(check_image(&image, "min.exe", false), Ok(()));
}

#[test]
fn refuses_the_wrong_kind_except_a_managed_exe_as_a_library() {
    let (image, _) = fixture("fixdll.dll");
    assert_eq!(check_image(&image, "fixdll.dll", false), Err(LoadError::NotAnExecutable));
    let (image, _) = fixture("min.exe");
    assert_eq!(check_image(&image, "min.exe", true), Err(LoadError::NotADll("min.exe".into())));
    let (mut image, _) = fixture("min.exe");
    image.dirs.clr = Some(pe::Dir { rva: 0x2000, size: 0x48 });
    assert_eq!(check_image(&image, "min.exe", false), Ok(()));
    assert_eq!(check_image(&image, "min.exe", true), Ok(()));
}
