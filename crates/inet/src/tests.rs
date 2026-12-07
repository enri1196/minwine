use super::*;

fn w(s: &str) -> [u16; 128] {
    let mut out = [0u16; 128];
    for (o, c) in out.iter_mut().zip(s.encode_utf16()) {
        *o = c;
    }
    out
}

fn text(url: &str, p: Part) -> &str {
    &url[p.start..p.start + p.len]
}

/// The components of `url`, as text, for the byte form; the UTF-16 form
/// must agree.
fn parts(url: &str) -> Result<([&str; 6], i32, u16), u32> {
    let c = crack(url.as_bytes())?;
    let wide = w(url);
    assert_eq!(crack(&wide[..url.encode_utf16().count()]), Ok(c), "A and W agree for {url}");
    Ok(([c.scheme, c.user, c.password, c.host, c.path, c.extra].map(|p| text(url, p)), c.scheme_id, c.port))
}

#[test]
fn a_full_http_url_splits_into_every_component() {
    assert_eq!(
        parts("http://user:pw@example.com:8080/a/b.html?x=1#frag"),
        Ok((["http", "user", "pw", "example.com", "/a/b.html", "?x=1#frag"], scheme::HTTP, 8080))
    );
}

#[test]
fn default_ports_follow_the_scheme_and_the_name_ignores_case() {
    assert_eq!(parts("HTTPS://host"), Ok((["HTTPS", "", "", "host", "", ""], scheme::HTTPS, 443)));
    assert_eq!(parts("ftp://h/f").map(|p| (p.1, p.2)), Ok((scheme::FTP, 21)));
    assert_eq!(parts("gopher://h/").map(|p| p.2), Ok(70));
    assert_eq!(parts("http://h:/p").map(|p| (p.0[3], p.2)), Ok(("h", 80)), "an empty port is the default");
}

#[test]
fn notepad_plus_plus_update_url() {
    let url = "https://notepad-plus-plus.org/update/getDownloadUrl.php?version=8.99&param=x64";
    assert_eq!(
        parts(url),
        Ok((
            ["https", "", "", "notepad-plus-plus.org", "/update/getDownloadUrl.php", "?version=8.99&param=x64"],
            scheme::HTTPS,
            443
        ))
    );
}

#[test]
fn unknown_schemes_succeed_and_missing_ones_fail() {
    assert_eq!(parts("xyz://h/p").map(|p| (p.1, p.2, p.0[3])), Ok((scheme::UNKNOWN, 0, "h")));
    assert_eq!(parts("mailto:someone@example.com"), Ok((["mailto", "", "", "", "someone@example.com", ""], 7, 0)));
    assert_eq!(parts("no scheme here"), Err(UNRECOGNIZED_SCHEME));
    assert_eq!(parts(""), Err(UNRECOGNIZED_SCHEME));
    assert_eq!(parts(":nothing"), Err(UNRECOGNIZED_SCHEME));
    assert_eq!(parts("ht tp://h"), Err(UNRECOGNIZED_SCHEME));
}

#[test]
fn bad_ports_are_invalid_urls() {
    assert_eq!(parts("http://h:80x/"), Err(INVALID_URL));
    assert_eq!(parts("http://h:65536/"), Err(INVALID_URL));
    assert_eq!(parts("http://h:65535/").map(|p| p.2), Ok(65535));
}

#[test]
fn the_last_at_sign_ends_the_user_information() {
    assert_eq!(parts("ftp://a@b:c@host/").map(|p| [p.0[1], p.0[2], p.0[3]]), Ok(["a@b", "c", "host"]));
    assert_eq!(parts("ftp://anon@host/").map(|p| [p.0[1], p.0[2]]), Ok(["anon", ""]));
}

#[test]
fn extra_information_starts_at_a_question_mark_or_a_hash() {
    assert_eq!(parts("http://h#top").map(|p| [p.0[4], p.0[5]]), Ok(["", "#top"]));
    assert_eq!(parts("http://h?q").map(|p| [p.0[4], p.0[5]]), Ok(["", "?q"]));
    assert_eq!(parts("file:///C:/dir/x.txt").map(|p| [p.0[3], p.0[4]]), Ok(["", "/C:/dir/x.txt"]));
}

#[test]
fn decoding_turns_percent_escapes_into_units() {
    let mut out = [0u8; 32];
    let mut i = 0;
    let src = b"a%20b%2fc%zz%4";
    let n = decode(&src[..], Part { start: 0, len: src.len() }, |c| {
        out[i] = c;
        i += 1;
    });
    assert_eq!(&out[..n], b"a b/c%zz%4");
    let mut wout = [0u16; 8];
    let mut j = 0;
    let src = w("%e9%41");
    decode(&src[..], Part { start: 0, len: 6 }, |c| {
        wout[j] = c;
        j += 1;
    });
    assert_eq!(&wout[..j], [0xe9, 0x41], "a decoded byte is one unit of its value");
}

#[test]
fn component_fields_ask_for_nothing_a_pointer_or_a_copy() {
    assert_eq!(want(true, 0), Want::Nothing);
    assert_eq!(want(false, 0), Want::Nothing);
    assert_eq!(want(true, 1), Want::Pointer);
    assert_eq!(want(false, 9), Want::Copy(9));
    assert_eq!(fit(5, 4), Ok(()));
    assert_eq!(fit(4, 4), Err(5), "no room for the NUL");
    assert_eq!(fit(1, 0), Ok(()));
}

#[test]
fn decoding_stops_at_the_component_end() {
    let src = b"x/%41%4";
    let mut v = [0u8; 8];
    let mut i = 0;
    let n = decode(&src[..], Part { start: 2, len: 5 }, |c| {
        v[i] = c;
        i += 1;
    });
    assert_eq!(&v[..n], b"A%4", "a %xx cut by the component's end is kept as it is");
}
