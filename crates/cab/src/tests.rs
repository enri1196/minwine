use super::*;
use alloc::string::ToString;
use alloc::vec;
use redist::fixture::{Sym, cabinet, mszip_fixed, mszip_stored, stored};

#[test]
fn stored_files_come_back_across_blocks() {
    let big: Vec<u8> = (0..BLOCK + 100).map(|i| (i % 251) as u8).collect();
    let c = stored(&[("a.dll_amd64", b"first"), ("big.bin", &big), ("c.txt", b"third")]);
    let cab = Cabinet::parse(&c).unwrap();
    let names: Vec<&str> = cab.files().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["a.dll_amd64", "big.bin", "c.txt"]);
    let all = cab.extract(|_| true).unwrap();
    assert_eq!(all[0], ("a.dll_amd64".to_string(), b"first".to_vec()));
    assert_eq!(all[1].1, big);
    assert_eq!(all[2].1, b"third");
    let one = cab.extract(|e| e.name == "c.txt").unwrap();
    assert_eq!(one, [("c.txt".to_string(), b"third".to_vec())]);
    assert!(cab.extract(|_| false).unwrap().is_empty());
}

#[test]
fn mszip_blocks_reach_back_into_the_previous_blocks() {
    // Block 1: "abcd", stored inside deflate. Block 2: a copy of 4 bytes
    // from 4 back (block 1's "abcd"), then "e". Block 3: a copy of 3 from
    // 1 back ("eee"), whose source is in block 2.
    let blocks =
        [mszip_stored(b"abcd"), mszip_fixed(&[Sym::Copy(4, 4), Sym::Lit(b'e')], 5), mszip_fixed(&[Sym::Copy(3, 1)], 3)];
    let c = cabinet(MSZIP, &blocks, &[("one", 0, 6), ("two", 6, 6)], None);
    let cab = Cabinet::parse(&c).unwrap();
    let got = cab.extract(|_| true).unwrap();
    assert_eq!(got[0].1, b"abcdab");
    assert_eq!(got[1].1, b"cdeeee");
}

#[test]
fn lzx_blocks_are_one_stream() {
    // No translation (one bit 0), an uncompressed block (3) of 6 bytes, then
    // the three recent offsets and the data, over two CFDATA blocks.
    let mut first = vec![0x00, 0x30, 0x60, 0x00];
    first.extend_from_slice(&[1, 0, 0, 0].repeat(3));
    first.extend_from_slice(b"abcd");
    let blocks = [(first, 4), (b"ef".to_vec(), 2)];
    let c = cabinet(0x0F03, &blocks, &[("one", 0, 3), ("two", 3, 3)], None);
    let got = Cabinet::parse(&c).unwrap().extract(|_| true).unwrap();
    assert_eq!((got[0].1.as_slice(), got[1].1.as_slice()), (&b"abc"[..], &b"def"[..]));
}

#[test]
fn reserved_fields_are_skipped() {
    let c = cabinet(NONE, &[(b"hello".to_vec(), 5)], &[("h", 0, 5)], Some((20, 3, 2)));
    let cab = Cabinet::parse(&c).unwrap();
    assert_eq!(cab.extract(|_| true).unwrap()[0].1, b"hello");
}

#[test]
fn bytes_after_the_cabinet_are_ignored() {
    let mut c = stored(&[("x", b"xyz")]);
    c.extend_from_slice(&[0xFF; 64]);
    assert_eq!(Cabinet::parse(&c).unwrap().extract(|_| true).unwrap()[0].1, b"xyz");
}

#[test]
fn bad_cabinets_are_errors() {
    let good = stored(&[("x", b"xyz")]);
    assert_eq!(Cabinet::parse(b"MSCX").unwrap_err(), CabError::NotCabinet);
    assert_eq!(Cabinet::parse(&good[..20]).unwrap_err(), CabError::Truncated);
    let mut v = good.clone();
    v[25] = 2;
    assert_eq!(Cabinet::parse(&v).unwrap_err(), CabError::Version(2, 3));
    let mut spanned = good.clone();
    spanned[30] = 2;
    assert_eq!(Cabinet::parse(&spanned).unwrap_err(), CabError::Spanned);
    // A file continued from the previous cabinet (iFolder 0xFFFD).
    let files_at = u32::from_le_bytes(good[16..20].try_into().unwrap()) as usize;
    let mut continued = good.clone();
    continued[files_at + 8..files_at + 10].copy_from_slice(&0xFFFDu16.to_le_bytes());
    assert_eq!(Cabinet::parse(&continued).unwrap_err(), CabError::Spanned);
    let mut folder = good.clone();
    folder[files_at + 8] = 1;
    assert_eq!(Cabinet::parse(&folder).unwrap_err(), CabError::Corrupt("a file's folder index"));
    // Quantum (2), with its level and memory as `typeCompress` writes them.
    let quantum = cabinet(0x1472, &[(b"x".to_vec(), 1)], &[("x", 0, 1)], None);
    assert_eq!(Cabinet::parse(&quantum).unwrap().extract(|_| true).unwrap_err(), CabError::Unsupported(0x1472));
    // LZX (3) with a 21-bit window, cut short.
    let lzx = cabinet(0x1503, &[(b"xx".to_vec(), 1)], &[("x", 0, 1)], None);
    assert_eq!(Cabinet::parse(&lzx).unwrap().extract(|_| true).unwrap_err(), CabError::Truncated);
    // A file past its folder's data.
    let short = cabinet(NONE, &[(b"ab".to_vec(), 2)], &[("x", 0, 3)], None);
    assert_eq!(Cabinet::parse(&short).unwrap().extract(|_| true).unwrap_err(), CabError::Truncated);
    // A block's data past the cabinet.
    let mut cut = stored(&[("x", b"xyz")]);
    let n = cut.len();
    cut[8..12].copy_from_slice(&((n - 1) as u32).to_le_bytes());
    assert_eq!(Cabinet::parse(&cut).unwrap().extract(|_| true).unwrap_err(), CabError::Truncated);
    // MSZIP without CK, and a block that decodes to fewer bytes than it says.
    let no_ck = cabinet(MSZIP, &[(b"XX\x01\x01\x00\xfe\xffa".to_vec(), 1)], &[("x", 0, 1)], None);
    assert!(matches!(Cabinet::parse(&no_ck).unwrap().extract(|_| true), Err(CabError::Corrupt(_))));
    let (block, _) = mszip_stored(b"ab");
    let liar = cabinet(MSZIP, &[(block, 3)], &[("x", 0, 3)], None);
    assert!(matches!(Cabinet::parse(&liar).unwrap().extract(|_| true), Err(CabError::Corrupt(_))));
    let stored_liar = cabinet(NONE, &[(b"ab".to_vec(), 3)], &[("x", 0, 2)], None);
    assert!(matches!(Cabinet::parse(&stored_liar).unwrap().extract(|_| true), Err(CabError::Corrupt(_))));
}
