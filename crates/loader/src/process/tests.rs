use super::*;

fn fixture(name: &str) -> (Image, Vec<u8>) {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let image = pe::parse(&bytes).unwrap();
    let mapped = pe::map(&bytes, &image);
    (image, mapped)
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn wide(b: &[u8]) -> String {
    String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
}

/// The `UNICODE_STRING` at `field` of a block built for `base`: its text,
/// and its `MaximumLength`.
fn unicode_at(b: &[u8], base: u64, field: usize) -> (String, u16) {
    let len = u16_at(b, field) as usize;
    let max = u16_at(b, field + 2);
    let buf = (u64_at(b, field + 8) - base) as usize;
    assert!(buf >= pp::SIZE && buf + max as usize <= b.len(), "buffer inside the block");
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
    assert_eq!(u32_at(&b, pp::MAXIMUM_LENGTH) as usize, b.len());
    assert_eq!(u32_at(&b, pp::LENGTH) as usize, b.len());
    assert_eq!(u32_at(&b, pp::FLAGS), pp::FLAG_NORMALIZED);
    assert_eq!(u64_at(&b, pp::CONSOLE_HANDLE), 0);
    assert_eq!(u64_at(&b, pp::STANDARD_INPUT), 4);
    assert_eq!(u64_at(&b, pp::STANDARD_OUTPUT), 8);
    assert_eq!(u64_at(&b, pp::STANDARD_ERROR), 12);
    assert_eq!(u64_at(&b, pp::ENVIRONMENT), 0x6_0000);
    assert_eq!(u64_at(&b, pp::ENVIRONMENT_SIZE), 0x40);
    assert_eq!(u64_at(&b, pp::CURRENT_DIRECTORY_HANDLE), 0);
    let mut p = p;
    p.current_directory_handle = Handle(0x10);
    p.console_handle = nt_types::console::CONNECTION_MARKER;
    let b = process_parameters(&p, base).unwrap();
    assert_eq!(u64_at(&b, pp::CURRENT_DIRECTORY_HANDLE), 0x10);
    assert_eq!(u64_at(&b, pp::CONSOLE_HANDLE), nt_types::console::CONNECTION_MARKER, "D651 item 1");
    assert_eq!(u64_at(&b, pp::CONSOLE_FLAGS), 0);
    p.console_flags = pp::CONSOLE_IGNORE_CTRL_C;
    let b = process_parameters(&p, base).unwrap();
    assert_eq!(u64_at(&b, pp::CONSOLE_FLAGS), 1, "D654 item 2: CREATE_NEW_PROCESS_GROUP");
    assert_eq!(unicode_at(&b, base, pp::CURRENT_DIRECTORY_DOS_PATH), (r"C:\work\".into(), 520));
    assert_eq!(unicode_at(&b, base, pp::IMAGE_PATH_NAME).0, r"C:\app\t.exe");
    assert_eq!(unicode_at(&b, base, pp::COMMAND_LINE).0, r"C:\app\t.exe a");
    assert_eq!(unicode_at(&b, base, pp::WINDOW_TITLE).0, r"C:\app\t.exe");
    for empty in [pp::DLL_PATH, pp::DESKTOP_INFO, pp::SHELL_INFO, pp::RUNTIME_DATA] {
        assert_eq!(&b[empty..empty + 16], &[0; 16]);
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
        assert_eq!(u32_at(&b, pp::LENGTH) as usize, b.len());
        let f = pp::RUNTIME_DATA;
        assert_eq!(u16_at(&b, f + unicode_string::LENGTH) as usize, data.len());
        assert_eq!(u16_at(&b, f + unicode_string::MAXIMUM_LENGTH) as usize, data.len());
        let at = (u64_at(&b, f + unicode_string::BUFFER) - base) as usize;
        assert!(at >= without.len(), "after the strings");
        assert_eq!(&b[at..at + data.len()], data.as_slice());
        // The strings are where they were.
        assert_eq!(&b[pp::SIZE..without.len()], &without[pp::SIZE..]);
        assert_eq!(unicode_at(&b, base, pp::COMMAND_LINE).0, r"C:\app\t.exe a");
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
    p.current_directory = "x".repeat(pp::CURRENT_DIRECTORY_CHARS);
    assert!(process_parameters(&p, 0).is_err());
}

#[test]
fn peb_fields() {
    let b = peb(&PebInfo {
        image_base: 0x1_4000_0000,
        process_parameters: 0x5_0000,
        number_of_processors: 8,
        subsystem: 3,
    });
    assert_eq!(b.len(), peb::ALLOC_SIZE);
    assert_eq!(b[peb::BEING_DEBUGGED], 0);
    assert_eq!(u64_at(&b, peb::IMAGE_BASE_ADDRESS), 0x1_4000_0000);
    assert_eq!(u64_at(&b, peb::LDR), 0);
    assert_eq!(u64_at(&b, peb::PROCESS_PARAMETERS), 0x5_0000);
    assert_eq!(u64_at(&b, peb::PROCESS_HEAP), 0);
    assert_eq!(u32_at(&b, peb::NUMBER_OF_PROCESSORS), 8);
    assert_eq!(u32_at(&b, peb::OS_MAJOR_VERSION), 10);
    assert_eq!(u32_at(&b, peb::OS_MINOR_VERSION), 0);
    assert_eq!(u16_at(&b, peb::OS_BUILD_NUMBER), 26100);
    assert_eq!(u32_at(&b, peb::OS_PLATFORM_ID), 2);
    assert_eq!(u32_at(&b, peb::IMAGE_SUBSYSTEM), 3);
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
    assert_eq!(b.len(), teb::ALLOC_SIZE);
    assert_eq!(u64_at(&b, 0), 0, "ExceptionList is unused on x64");
    assert_eq!(u64_at(&b, teb::STACK_BASE), 0x20_0000);
    assert_eq!(u64_at(&b, teb::STACK_LIMIT), 0x10_1000);
    assert_eq!(u64_at(&b, teb::SELF), 0x7_0000);
    assert_eq!(u64_at(&b, teb::CLIENT_ID_PROCESS), 42);
    assert_eq!(u64_at(&b, teb::CLIENT_ID_THREAD), 43);
    assert_eq!(u64_at(&b, teb::THREAD_LOCAL_STORAGE_POINTER), 0, "the runtime lays out static TLS (D55)");
    assert_eq!(u64_at(&b, teb::PEB), 0x6_0000);
    assert_eq!(u32_at(&b, teb::LAST_ERROR_VALUE), 0);
    assert_eq!(u64_at(&b, teb::DEALLOCATION_STACK), 0x10_0000);
    assert!(b[teb::TLS_SLOTS..teb::TLS_SLOTS + 64 * 8].iter().all(|&x| x == 0));
}

#[test]
fn kuser_shared_data_version_fields() {
    let b = kuser_shared_data();
    assert_eq!(b.len(), 0x1000);
    assert_eq!(u32_at(&b, kusd::NT_MAJOR_VERSION), 10);
    assert_eq!(u32_at(&b, kusd::NT_MINOR_VERSION), 0);
    assert_eq!(u32_at(&b, kusd::NT_BUILD_NUMBER), 26100);
    assert_eq!(u32_at(&b, kusd::NT_PRODUCT_TYPE), 1);
    assert_eq!(b[kusd::PRODUCT_TYPE_IS_VALID], 1);
    assert_eq!(u16_at(&b, kusd::NATIVE_PROCESSOR_ARCHITECTURE), 9);
    assert_eq!(u16_at(&b, kusd::IMAGE_NUMBER_LOW), 0x8664);
    assert_eq!(u16_at(&b, kusd::IMAGE_NUMBER_HIGH), 0x8664);
    assert_eq!(wide(&b[kusd::NT_SYSTEM_ROOT..kusd::NT_SYSTEM_ROOT + 22]), "C:\\Windows\0");
    // Native run r1 of m9_version_probe (D595).
    assert_eq!(u64_at(&b, kusd::TEST_RET_INSTRUCTION), 0xC3);
    assert_eq!(b[kusd::ACTIVE_GROUP_COUNT], 1);
    // The client run (D604).
    assert_eq!(u32_at(&b, kusd::SUITE_MASK), 0x110);
    assert_eq!(b[kusd::MITIGATION_POLICIES], 0x0A);
    assert_eq!(u32_at(&b, kusd::SHARED_DATA_FLAGS), 0x100);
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
fn refuses_the_wrong_kind_and_managed_images() {
    let (image, _) = fixture("fixdll.dll");
    assert_eq!(check_image(&image, "fixdll.dll", false), Err(LoadError::NotAnExecutable));
    let (image, _) = fixture("min.exe");
    assert_eq!(check_image(&image, "min.exe", true), Err(LoadError::NotADll("min.exe".into())));
    let (mut image, _) = fixture("min.exe");
    image.dirs.clr = Some(pe::Dir { rva: 0x2000, size: 0x48 });
    assert_eq!(check_image(&image, "min.exe", false), Err(LoadError::Managed));
}
