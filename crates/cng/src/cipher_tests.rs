//! Host tests of cipher keys (M9 Task 37, D612 item 2, D613): the published
//! vectors (each copied from the document and section its comment names;
//! the values were extracted from the documents' text, never typed from
//! memory: `target/m9/task-37/s2/vectors.txt`), calls split in odd pieces
//! against one call, and native run r1's lines (read from the filed stdout,
//! so Windows' outputs, sizes and statuses are checks too).

use crate::cipher::{self as cc, BlockCipher, Call, Cipher, Dir, Iv, Key, SetCipher};
use crate::hash_tests::hex;
use crate::key::{self as ck, Blob};
use crate::prop::Prop;
use crate::state::{CBC, CFB, ECB, GCM, NA};
use crate::status::*;
use std::string::ToString;
use std::vec::Vec;

const R1: &str = include_str!(
    "../../../docs/m9-evidence/task37-bcrypt-key-r1-windows/m9_bcrypt_key_probe/m9_bcrypt_key_probe-stdout.txt"
);

/// r1's line `observe <key> ...` (the first one).
fn r1(key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    R1.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("r1 has no {key}"))
}

/// The value of `name=` on a line.
fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

fn st(v: &str) -> u32 {
    u32::from_str_radix(v.trim_start_matches("0x"), 16).unwrap()
}

/// One published vector.
struct V {
    name: &'static str,
    key: &'static str,
    iv: &'static str,
    pt: &'static str,
    ct: &'static str,
    eff: u32,
    ks: &'static [(usize, &'static str)],
}

#[rustfmt::skip]
const VECTORS: &[V] = &[
    // NIST SP 800-38A (2001), Appendix F, F.1.1 ECB-AES128.Encrypt (docs/sp800-38a.txt lines key 1314; plaintext 1316-1331; ciphertext 1319-1334; cross-c)
    V { name: "sp800-38a-ecb-aes128", key: "2b7e151628aed2a6abf7158809cf4f3c", iv: "", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "3ad77bb40d7a3660a89ecaf32466ef97f5d3d58503b9699de785895a96fdbaaf43b1cd7f598ece23881b00e3ed0306887b0c785e27e8ad3f8223207104725dd4", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.1.3 ECB-AES192.Encrypt (docs/sp800-38a.txt lines key 1364; plaintext 1366-1381; ciphertext 1369-1384; cross-c)
    V { name: "sp800-38a-ecb-aes192", key: "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b", iv: "", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "bd334f1d6e45f25ff712a214571fa5cc974104846d0ad3ad7734ecb3ecee4eefef7afd2270e2e60adce0ba2face6444e9a4b41ba738d6c72fb16691603c18e0e", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.1.5 ECB-AES256.Encrypt (docs/sp800-38a.txt lines key 1414,1415; plaintext 1417-1432; ciphertext 1420-1435; cr)
    V { name: "sp800-38a-ecb-aes256", key: "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", iv: "", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "f3eed1bdb5d2a03c064b5a7e3db181f8591ccb10d410ed26dc5ba74a31362870b6ed21b99ca6f4f9f153e7b1beafed1d23304b7a39f9f3ff067d8d8f9e24ecc7", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.2.1 CBC-AES128.Encrypt (docs/sp800-38a.txt lines key 1468; iv 1469; plaintext 1471-1486; ciphertext 1474-1489)
    V { name: "sp800-38a-cbc-aes128", key: "2b7e151628aed2a6abf7158809cf4f3c", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b273bed6b8e3c1743b7116e69e222295163ff1caa1681fac09120eca307586e1a7", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.2.3 CBC-AES192.Encrypt (docs/sp800-38a.txt lines key 1519; iv 1520; plaintext 1522-1537; ciphertext 1525-1540)
    V { name: "sp800-38a-cbc-aes192", key: "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "4f021db243bc633d7178183a9fa071e8b4d9ada9ad7dedf4e5e738763f69145a571b242012fb7ae07fa9baac3df102e008b0e27988598881d920a9e64f5615cd", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.2.5 CBC-AES256.Encrypt (docs/sp800-38a.txt lines key 1567,1572; iv 1573; plaintext 1575-1590; ciphertext 1578)
    V { name: "sp800-38a-cbc-aes256", key: "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "f58c4c04d6e5f1ba779eabfb5f7bfbd69cfc4e967edb808d679f777bc6702c7d39f23369a9d9bacfa530e26304231461b2eb05e2c39be9fcda6c19078c6a9d1b", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.3.7 CFB8-AES128.Encrypt (docs/sp800-38a.txt lines key 2165; iv 2166; plaintext 2170-2262; ciphertext 2171-2263)
    V { name: "sp800-38a-cfb8-aes128", key: "2b7e151628aed2a6abf7158809cf4f3c", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d", ct: "3b79424c9c0dd436bace9e0ed4586a4f32b9", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.3.9 CFB8-AES192.Encrypt (docs/sp800-38a.txt lines key 2365; iv 2370; plaintext 2374-2462; ciphertext 2375-2463)
    V { name: "sp800-38a-cfb8-aes192", key: "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d", ct: "cda2521ef0a905ca44cd057cbf0d47a0678a", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.3.11 CFB8-AES256.Encrypt (docs/sp800-38a.txt lines key 2567,2568; iv 2569; plaintext 2573-2665; ciphertext 2574)
    V { name: "sp800-38a-cfb8-aes256", key: "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d", ct: "dc1f1a8520a64db55fcc8ac554844e889700", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.3.13 CFB128-AES128.Encrypt (docs/sp800-38a.txt lines key 2770; iv 2771; plaintext 2775-2790; ciphertext 2776-2791)
    V { name: "sp800-38a-cfb128-aes128", key: "2b7e151628aed2a6abf7158809cf4f3c", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "3b3fd92eb72dad20333449f8e83cfb4ac8a64537a0b3a93fcde3cdad9f1ce58b26751f67a3cbb140b1808cf187a4f4dfc04b05357c5d1c0eeac4c66f9ff7f2e6", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.3.15 CFB128-AES192.Encrypt (docs/sp800-38a.txt lines key 2818; iv 2819; plaintext 2827-2842; ciphertext 2828-2843)
    V { name: "sp800-38a-cfb128-aes192", key: "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "cdc80d6fddf18cab34c25909c99a417467ce7f7f81173621961a2b70171d3d7a2e1e8a1dd59b88b1c8e60fed1efac4c9c05f9f9ca9834fa042ae8fba584b09ff", eff: 0, ks: &[] },
    // NIST SP 800-38A (2001), Appendix F, F.3.17 CFB128-AES256.Encrypt (docs/sp800-38a.txt lines key 2870,2871; iv 2872; plaintext 2876-2895; ciphertext 2877)
    V { name: "sp800-38a-cfb128-aes256", key: "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", iv: "000102030405060708090a0b0c0d0e0f", pt: "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710", ct: "dc7e84bfda79164b7ecd8486985d386039ffed143b28b1c832113c6331e5407bdf10132415e54b92a13ed0a8267ae2f975a385741ab9cef82031623d55b1e471", eff: 0, ks: &[] },
    // FIPS PUB 81 (1980), Appendix B, Table B1 (ECB, encrypt) (docs/fips81.txt (OCR; checked against docs/fips81.pdf) lines key 818; rows 828-830 (decrypt rows 840-842 agree); no OCR c)
    V { name: "fips81-b1-des-ecb", key: "0123456789abcdef", iv: "", pt: "4e6f77206973207468652074696d6520666f7220616c6c20", ct: "3fa40e8a984d48156a271787ab8883f9893d51ec4b563b53", eff: 0, ks: &[] },
    // FIPS PUB 81, Appendix C, Table C1 (CBC, encrypt) (docs/fips81.txt (OCR; checked against docs/fips81.pdf) lines key 930; iv 932; rows 944-946 (decrypt rows 958-960 agree); )
    V { name: "fips81-c1-des-cbc", key: "0123456789abcdef", iv: "1234567890abcdef", pt: "4e6f77206973207468652074696d6520666f7220616c6c20", ct: "e5c7cdde872bf27c43e934008c389c0f683788499a7c05f6", eff: 0, ks: &[] },
    // FIPS PUB 81, Appendix D, Table D2 (8-bit CFB, encrypt), 10 segments, plaintext "Now is the" (docs/fips81.txt (OCR; checked against docs/fips81.pdf) lines key 1097; iv 1100; rows 1110-1119 (P and C columns; decrypt )
    V { name: "fips81-d2-des-cfb8", key: "0123456789abcdef", iv: "1234567890abcdef", pt: "4e6f7720697320746865", ct: "f31fda07011462ee187f", eff: 0, ks: &[] },
    // FIPS PUB 81, Appendix D, Table D3 (64-bit CFB, encrypt) (docs/fips81.txt (OCR; checked against docs/fips81.pdf) lines key 1156; iv 1158; rows 1169-1171 (decrypt rows 1182-1184 ag)
    V { name: "fips81-d3-des-cfb64", key: "0123456789abcdef", iv: "1234567890abcdef", pt: "4e6f77206973207468652074696d6520666f7220616c6c20", ct: "f3096249c7f46e51a69e839b1a92f78403467133898ea622", eff: 0, ks: &[] },
    // NIST SP 800-67 Rev. 1 (January 2012), Appendix B, B.1 TDEA forward cipher, ECB, Keying Option 1 (docs/sp800-67r1.txt lines keys 853-855; plaintext 860-862; C1 888, C2 899, C3 910; con)
    V { name: "sp800-67r1-tdea-ecb", key: "0123456789abcdef23456789abcdef01456789abcdef0123", iv: "", pt: "54686520717566636b2062726f776e20666f78206a756d70", ct: "a826fd8ce53b855fcce21c8112256fe668d5c05dd9b6b900", eff: 0, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 1 (RC2, single block) (docs/rfc2268.txt lines 401-405 (key length 8 bytes))
    V { name: "rfc2268-rc2-1", key: "0000000000000000", iv: "", pt: "0000000000000000", ct: "ebb773f993278eff", eff: 63, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 2 (RC2, single block) (docs/rfc2268.txt lines 407-411 (key length 8 bytes))
    V { name: "rfc2268-rc2-2", key: "ffffffffffffffff", iv: "", pt: "ffffffffffffffff", ct: "278b27e42e2f0d49", eff: 64, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 3 (RC2, single block) (docs/rfc2268.txt lines 413-417 (key length 8 bytes))
    V { name: "rfc2268-rc2-3", key: "3000000000000000", iv: "", pt: "1000000000000001", ct: "30649edf9be7d2c2", eff: 64, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 4 (RC2, single block) (docs/rfc2268.txt lines 419-423 (key length 1 bytes))
    V { name: "rfc2268-rc2-4", key: "88", iv: "", pt: "0000000000000000", ct: "61a8a244adacccf0", eff: 64, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 5 (RC2, single block) (docs/rfc2268.txt lines 425-429 (key length 7 bytes))
    V { name: "rfc2268-rc2-5", key: "88bca90e90875a", iv: "", pt: "0000000000000000", ct: "6ccf4308974c267f", eff: 64, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 6 (RC2, single block) (docs/rfc2268.txt lines 431-435 (key length 16 bytes))
    V { name: "rfc2268-rc2-6", key: "88bca90e90875a7f0f79c384627bafb2", iv: "", pt: "0000000000000000", ct: "1a807d272bbe5db1", eff: 64, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 7 (RC2, single block) (docs/rfc2268.txt lines 437-441 (key length 16 bytes))
    V { name: "rfc2268-rc2-7", key: "88bca90e90875a7f0f79c384627bafb2", iv: "", pt: "0000000000000000", ct: "2269552ab0f85ca6", eff: 128, ks: &[] },
    // RFC 2268 (March 1998), Section 5, vector 8 (RC2, single block) (docs/rfc2268.txt lines 443-456 (key length 33 bytes))
    V { name: "rfc2268-rc2-8", key: "88bca90e90875a7f0f79c384627bafb216f80a6f85920584c42fceb0be255daf1e", iv: "", pt: "0000000000000000", ct: "5b78d3a43dfff1f1", eff: 129, ks: &[] },
    // RFC 6229 (May 2011), Section 2, key 0x0102... (Key 1), 40 bits (docs/rfc6229.txt lines key 129; blocks 131-148)
    V { name: "rfc6229-rc4-40", key: "0102030405", iv: "", pt: "", ct: "", eff: 0, ks: &[(0, "b2396305f03dc027ccc3524a0a1118a8"), (16, "6982944f18fc82d589c403a47a0d0919"), (240, "28cb1132c96ce286421dcaadb8b69eae"), (256, "1cfcf62b03eddb641d77dfcf7f8d8c93"), (496, "42b7d0cdd918a8a33dd51781c81f4041"), (512, "6459844432a7da923cfb3eb4980661f6"), (752, "ec10327bde2beefd18f9277680457e22"), (768, "eb62638d4f0ba1fe9fca20e05bf8ff2b"), (1008, "45129048e6a0ed0b56b490338f078da5"), (1024, "30abbcc7c20b01609f23ee2d5f6bb7df"), (1520, "3294f744d8f9790507e70f62e5bbceea"), (1536, "d8729db41882259bee4f825325f5a130"), (2032, "1eb14a0c13b3bf47fa2a0ba93ad45b8b"), (2048, "cc582f8ba9f265e2b1be9112e975d2d7"), (3056, "f2e30f9bd102ecbf75aaade9bc35c43c"), (3072, "ec0e11c479dc329dc8da7968fe965681"), (4080, "068326a2118416d21f9d04b2cd1ca050"), (4096, "ff25b58995996707e51fbdf08b34d875"), ] },
    // RFC 6229 (May 2011), Section 2, key 0x0102... (Key 1), 56 bits (docs/rfc6229.txt lines key 176; blocks 178-195)
    V { name: "rfc6229-rc4-56", key: "01020304050607", iv: "", pt: "", ct: "", eff: 0, ks: &[(0, "293f02d47f37c9b633f2af5285feb46b"), (16, "e620f1390d19bd84e2e0fd752031afc1"), (240, "914f02531c9218810df60f67e338154c"), (256, "d0fdb583073ce85ab83917740ec011d5"), (496, "75f81411e871cffa70b90c74c592e454"), (512, "0bb87202938dad609e87a5a1b079e5e4"), (752, "c2911246b612e7e7b903dfeda1dad866"), (768, "32828f91502b6291368de8081de36fc2"), (1008, "f3b9a7e3b297bf9ad804512f9063eff1"), (1024, "8ecb67a9ba1f55a5a067e2b026a3676f"), (1520, "d2aa902bd42d0d7cfd340cd45810529f"), (1536, "78b272c96e42eab4c60bd914e39d06e3"), (2032, "f4332fd31a079396ee3cee3f2a4ff049"), (2048, "05459781d41fda7f30c1be7e1246c623"), (3056, "adfd3868b8e51485d5e610017e3dd609"), (3072, "ad26581c0c5be45f4cea01db2f3805d5"), (4080, "f3172ceffc3b3d997c85ccd5af1a950c"), (4096, "e74b0b9731227fd37c0ec08a47ddd8b8"), ] },
    // RFC 6229 (May 2011), Section 2, key 0x0102... (Key 1), 64 bits (docs/rfc6229.txt lines key 198; blocks 200-217)
    V { name: "rfc6229-rc4-64", key: "0102030405060708", iv: "", pt: "", ct: "", eff: 0, ks: &[(0, "97ab8a1bf0afb96132f2f67258da15a8"), (16, "8263efdb45c4a18684ef87e6b19e5b09"), (240, "9636ebc9841926f4f7d1f362bddf6e18"), (256, "d0a990ff2c05fef5b90373c9ff4b870a"), (496, "73239f1db7f41d80b643c0c52518ec63"), (512, "163b319923a6bdb4527c626126703c0f"), (752, "49d6c8af0f97144a87df21d91472f966"), (768, "44173a103b6616c5d5ad1cee40c863d0"), (1008, "273c9c4b27f322e4e716ef53a47de7a4"), (1024, "c6d0e7b226259fa9023490b26167ad1d"), (1520, "1fe8986713f07c3d9ae1c163ff8cf9d3"), (1536, "8369e1a965610be887fbd0c79162aafb"), (2032, "0a0127abb44484b9fbef5abcae1b579f"), (2048, "c2cdadc6402e8ee866e1f37bdb47e42c"), (3056, "26b51ea37df8e1d6f76fc3b66a7429b3"), (3072, "bc7683205d4f443dc1f29dda3315c87b"), (4080, "d5fa5a3469d29aaaf83d23589db8c85b"), (4096, "3fb46e2c8f0f068edce8cdcd7dfc5862"), ] },
    // RFC 6229 (May 2011), Section 2, key 0x0102... (Key 1), 80 bits (docs/rfc6229.txt lines key 232; blocks 234-251)
    V { name: "rfc6229-rc4-80", key: "0102030405060708090a", iv: "", pt: "", ct: "", eff: 0, ks: &[(0, "ede3b04643e586cc907dc21851709902"), (16, "03516ba78f413beb223aa5d4d2df6711"), (240, "3cfd6cb58ee0fdde640176ad0000044d"), (256, "48532b21fb6079c9114c0ffd9c04a1ad"), (496, "3e8cea98017109979084b1ef92f99d86"), (512, "e20fb49bdb337ee48b8d8dc0f4afeffe"), (752, "5c2521eacd7966f15e056544bea0d315"), (768, "e067a7031931a246a6c3875d2f678acb"), (1008, "a64f70af88ae56b6f87581c0e23e6b08"), (1024, "f449031de312814ec6f319291f4a0516"), (1520, "bdae85924b3cb1d0a2e33a30c6d79599"), (1536, "8a0feddbac865a09bcd127fb562ed60a"), (2032, "b55a0a5b51a12a8be34899c3e047511a"), (2048, "d9a09cea3ce75fe39698070317a71339"), (3056, "552225ed1177f44584ac8cfa6c4eb5fc"), (3072, "7e82cbabfc95381b080998442129c2f8"), (4080, "1f135ed14ce60a91369d2322bef25e3c"), (4096, "08b6be45124a43e2eb77953f84dc8553"), ] },
    // RFC 6229 (May 2011), Section 2, key 0x0102... (Key 1), 128 bits (docs/rfc6229.txt lines key 254; blocks 256-273)
    V { name: "rfc6229-rc4-128", key: "0102030405060708090a0b0c0d0e0f10", iv: "", pt: "", ct: "", eff: 0, ks: &[(0, "9ac7cc9a609d1ef7b2932899cde41b97"), (16, "5248c4959014126a6e8a84f11d1a9e1c"), (240, "065902e4b620f6cc36c8589f66432f2b"), (256, "d39d566bc6bce3010768151549f3873f"), (496, "b6d1e6c4a5e4771cad79538df295fb11"), (512, "c68c1d5c559a974123df1dbc52a43b89"), (752, "c5ecf88de897fd57fed301701b82a259"), (768, "eccbe13de1fcc91c11a0b26c0bc8fa4d"), (1008, "e7a72574f8782ae26aabcf9ebcd66065"), (1024, "bdf0324e6083dcc6d3cedd3ca8c53c16"), (1520, "b40110c4190b5622a96116b0017ed297"), (1536, "ffa0b514647ec04f6306b892ae661181"), (2032, "d03d1bc03cd33d70dff9fa5d71963ebd"), (2048, "8a44126411eaa78bd51e8d87a8879bf5"), (3056, "fabeb76028ade2d0e48722e46c4615a3"), (3072, "c05d88abd50357f935a63c59ee537623"), (4080, "ff38265c1642c1abe8d3c2fe5e572bf8"), (4096, "a36a4c301ae8ac13610ccbc12256cacc"), ] },
    // RFC 6229 (May 2011), Section 2, key 0x0102... (Key 1), 192 bits (docs/rfc6229.txt lines key 288; blocks 290-307)
    V { name: "rfc6229-rc4-192", key: "0102030405060708090a0b0c0d0e0f101112131415161718", iv: "", pt: "", ct: "", eff: 0, ks: &[(0, "0595e57fe5f0bb3c706edac8a4b2db11"), (16, "dfde31344a1af769c74f070aee9e2326"), (240, "b06b9b1e195d13d8f4a7995c4553ac05"), (256, "6bd2378ec341c9a42f37ba79f88a32ff"), (496, "e70bce1df7645adb5d2c4130215c3522"), (512, "9a5730c7fcb4c9af51ffda89c7f1ad22"), (752, "0485055fd4f6f0d963ef5ab9a5476982"), (768, "591fc66bcda10e452b03d4551f6b62ac"), (1008, "2753cc83988afa3e1688a1d3b42c9a02"), (1024, "93610d523d1d3f0062b3c2a3bbc7c7f0"), (1520, "96c248610aadedfeaf8978c03de8205a"), (1536, "0e317b3d1c73b9e9a4688f296d133a19"), (2032, "bdf0e6c3cca5b5b9d533b69c56ada120"), (2048, "88a218b6e2ece1e6246d44c759d19b10"), (3056, "6866397e95c140534f94263421006e40"), (3072, "32cb0a1e9542c6b3b8b398abc3b0f1d5"), (4080, "29a0b8aed54a132324c62e423f54b4c8"), (4096, "3cb0f3b5020a98b82af9fe154484a168"), ] },
    // RFC 6229 (May 2011), Section 2, key 0x0102... (Key 1), 256 bits (docs/rfc6229.txt lines key 310; blocks 312-329)
    V { name: "rfc6229-rc4-256", key: "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20", iv: "", pt: "", ct: "", eff: 0, ks: &[(0, "eaa6bd25880bf93d3f5d1e4ca2611d91"), (16, "cfa45c9f7e714b54bdfa80027cb14380"), (240, "114ae344ded71b35f2e60febad727fd8"), (256, "02e1e7056b0f623900496422943e97b6"), (496, "91cb93c787964e10d9527d999c6f936b"), (512, "49b18b42f8e8367cbeb5ef104ba1c7cd"), (752, "87084b3ba700bade955610672745b374"), (768, "e7a7b9e9ec540d5ff43bdb12792d1b35"), (1008, "c799b596738f6b018c76c74b1759bd90"), (1024, "7fec5bfd9f9b89ce6548309092d7e958"), (1520, "40f250b26d1f096a4afd4c340a588815"), (1536, "3e34135c79db010200767651cf263073"), (2032, "f656abccf88dd827027b2ce917d464ec"), (2048, "18b62503bfbc077fbabb98f20d98ab34"), (3056, "8aed95ee5b0dcbfbef4eb21d3a3f52f9"), (3072, "625a1ab00ee39a5327346bddb01a9c18"), (4080, "a13a7c79c7e119b5ab0296ab28c300b9"), (4096, "f3e4c0a2e02d1d01f7f0a74618af2b48"), ] },
    // RFC 3394 (September 2002), Section 4.1 Wrap 128 bits of Key Data with a 128-bit KEK (docs/rfc3394.txt lines KEK 424; key data 425; ciphertext 501)
    V { name: "rfc3394-4.1", key: "000102030405060708090a0b0c0d0e0f", iv: "", pt: "00112233445566778899aabbccddeeff", ct: "1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5", eff: 0, ks: &[] },
    // RFC 3394 (September 2002), Section 4.2 Wrap 128 bits of Key Data with a 192-bit KEK (docs/rfc3394.txt lines KEK 590; key data 591; ciphertext 664)
    V { name: "rfc3394-4.2", key: "000102030405060708090a0b0c0d0e0f1011121314151617", iv: "", pt: "00112233445566778899aabbccddeeff", ct: "96778b25ae6ca435f92b5b97c050aed2468ab8a17ad84e5d", eff: 0, ks: &[] },
    // RFC 3394 (September 2002), Section 4.3 Wrap 128 bits of Key Data with a 256-bit KEK (docs/rfc3394.txt lines KEK 759; key data 760; ciphertext 837)
    V { name: "rfc3394-4.3", key: "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f", iv: "", pt: "00112233445566778899aabbccddeeff", ct: "64e8c3f9ce0f5ba263e9777905818a2a93c8191e7d6e8ae7", eff: 0, ks: &[] },
    // RFC 3394 (September 2002), Section 4.4 Wrap 192 bits of Key Data with a 192-bit KEK (docs/rfc3394.txt lines KEK 926; key data 927; ciphertext 1104,1105)
    V { name: "rfc3394-4.4", key: "000102030405060708090a0b0c0d0e0f1011121314151617", iv: "", pt: "00112233445566778899aabbccddeeff0001020304050607", ct: "031d33264e15d33268f24ec260743edce1c6c7ddee725a936ba814915c6762d2", eff: 0, ks: &[] },
    // RFC 3394 (September 2002), Section 4.5 Wrap 192 bits of Key Data with a 256-bit KEK (docs/rfc3394.txt lines KEK 1299; key data 1300; ciphertext 1479,1480)
    V { name: "rfc3394-4.5", key: "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f", iv: "", pt: "00112233445566778899aabbccddeeff0001020304050607", ct: "a8f9bc1612c68b3ff6e6f4fbe30e71e4769c8b80a32cb8958cd5d17d6b254da1", eff: 0, ks: &[] },
    // RFC 3394 (September 2002), Section 4.6 Wrap 256 bits of Key Data with a 256-bit KEK (docs/rfc3394.txt lines KEK 1665; key data 1667; ciphertext 1920,1921)
    V { name: "rfc3394-4.6", key: "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f", iv: "", pt: "00112233445566778899aabbccddeeff000102030405060708090a0b0c0d0e0f", ct: "28c9f404c4b810f4cbccb35cfb87f8263f5786e2d80ed326cbc7f0e71a99f43bfb988b9b7a02dd21", eff: 0, ks: &[] },
    // IEEE P1619/D16 (May 2007, unapproved draft), Annex B; retrieved from web.archive.org copy of grouper.ieee.org/groups/1619/email/pdf00086.pdf, Vector 1 (XTS-AES-128) (docs/ieee1619/p86.txt (from p86.pdf) lines 1080-1086 of docs/ieee1619/p86.txt (pdftotext -layout))
    V { name: "ieee-p1619-d16-xts-v1", key: "0000000000000000000000000000000000000000000000000000000000000000", iv: "0000000000000000", pt: "0000000000000000000000000000000000000000000000000000000000000000", ct: "917cf69ebd68b2ec9b9fe9a3eadda692cd43d2f59598ed858c02c2652fbf922e", eff: 0, ks: &[] },
    // IEEE P1619/D16 (May 2007, unapproved draft), Annex B; retrieved from web.archive.org copy of grouper.ieee.org/groups/1619/email/pdf00086.pdf, Vector 2 (XTS-AES-128) (docs/ieee1619/p86.txt (from p86.pdf) lines 1088-1094 of docs/ieee1619/p86.txt (pdftotext -layout))
    V { name: "ieee-p1619-d16-xts-v2", key: "1111111111111111111111111111111122222222222222222222222222222222", iv: "3333333333000000", pt: "4444444444444444444444444444444444444444444444444444444444444444", ct: "c454185e6a16936e39334038acef838bfb186fff7480adc4289382ecd6d394f0", eff: 0, ks: &[] },
    // IEEE P1619/D16 (May 2007, unapproved draft), Annex B; retrieved from web.archive.org copy of grouper.ieee.org/groups/1619/email/pdf00086.pdf, Vector 4 (XTS-AES-128) (docs/ieee1619/p86.txt (from p86.pdf) lines 1106-1120, 1129-1150 (page break 1121-1128) of docs/ieee1619)
    V { name: "ieee-p1619-d16-xts-v4", key: "2718281828459045235360287471352631415926535897932384626433832795", iv: "0000000000000000", pt: "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfeff000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfeff", ct: "27a7479befa1d476489f308cd4cfa6e2a96e4bbe3208ff25287dd3819616e89cc78cf7f5e543445f8333d8fa7f56000005279fa5d8b5e4ad40e736ddb4d35412328063fd2aab53e5ea1e0a9f332500a5df9487d07a5c92cc512c8866c7e860ce93fdf166a24912b422976146ae20ce846bb7dc9ba94a767aaef20c0d61ad02655ea92dc4c4e41a8952c651d33174be51a10c421110e6d81588ede82103a252d8a750e8768defffed9122810aaeb99f9172af82b604dc4b8e51bcb08235a6f4341332e4ca60482a4ba1a03b3e65008fc5da76b70bf1690db4eae29c5f1badd03c5ccf2a55d705ddcd86d449511ceb7ec30bf12b1fa35b913f9f747a8afd1b130e94bff94effd01a91735ca1726acd0b197c4e5b03393697e126826fb6bbde8ecc1e08298516e2c9ed03ff3c1b7860f6de76d4cecd94c8119855ef5297ca67e9f3e7ff72b1e99785ca0a7e7720c5b36dc6d72cac9574c8cbbc2f801e23e56fd344b07f22154beba0f08ce8891e643ed995c94d9a69c9f1b5f499027a78572aeebd74d20cc39881c213ee770b1010e4bea718846977ae119f7a023ab58cca0ad752afe656bb3c17256a9f6e9bf19fdd5a38fc82bbe872c5539edb609ef4f79c203ebb140f2e583cb2ad15b4aa5b655016a8449277dbd477ef2c8d6c017db738b18deb4a427d1923ce3ff262735779a418f20a282df920147beabe421ee5319d0568", eff: 0, ks: &[] },

];

fn vector(name: &str) -> &'static V {
    VECTORS.iter().find(|v| v.name == name).unwrap()
}

fn key(cipher: Cipher, mode: u32, segment: u32, key_len: usize) -> Key {
    Key { cipher, mode, segment, effective: 128, unit: 0, key_len: key_len as u32 }
}

/// A call as bcrypt.dll makes it: the plan, then the transform of the
/// input moved into the output (`pieces` splits it, the IV carried).
fn run(k: &Key, kb: &[u8], dir: Dir, iv: &[u8], input: &[u8], pieces: usize) -> (Vec<u8>, Vec<u8>) {
    let e = BlockCipher::new(k, kb).unwrap();
    let mut chain = [0u8; 16];
    chain[..iv.len()].copy_from_slice(iv);
    let mut out = input.to_vec();
    let step = if pieces == 0 { input.len().max(1) } else { pieces };
    for piece in out.chunks_mut(step) {
        let c = Call {
            dir,
            cb_input: piece.len() as u32,
            input_null: false,
            output_null: false,
            cb_output: piece.len() as u32,
            iv_null: k.mode == ECB,
            cb_iv: if k.mode == ECB { 0 } else { k.block() },
            padding_info_null: true,
            flags: 0,
        };
        let p = cc::plan(k, &c).unwrap();
        let segment = if k.mode == CFB { k.segment } else { k.block() };
        e.run(k.mode, segment, dir, &mut chain, piece);
        assert_eq!(p.size as usize, piece.len());
    }
    (out, chain[..k.block() as usize].to_vec())
}

fn cipher_of(name: &str) -> (Cipher, u32, u32) {
    let mode = if name.contains("ecb") || name.contains("tdea") {
        ECB
    } else if name.contains("cbc") {
        CBC
    } else {
        CFB
    };
    let seg = if name.contains("cfb8") {
        1
    } else if name.starts_with("fips81") || name.contains("tdea") {
        8
    } else {
        16
    };
    let c = if name.contains("aes") {
        Cipher::Aes
    } else if name.contains("tdea") {
        Cipher::Tdes
    } else {
        Cipher::Des
    };
    (c, mode, seg)
}

#[test]
fn block_vectors_one_call_pieces_and_round_trip() {
    for v in VECTORS
        .iter()
        .filter(|v| v.name.starts_with("sp800-38a") || v.name.starts_with("fips81") || v.name.contains("tdea"))
    {
        let (c, mode, seg) = cipher_of(v.name);
        let kb = hex(v.key);
        let k = key(c, mode, seg, kb.len());
        let (pt, ct, iv) = (hex(v.pt), hex(v.ct), hex(v.iv));
        let (out, next) = run(&k, &kb, Dir::Encrypt, &iv, &pt, 0);
        assert_eq!(out, ct, "{}", v.name);
        // Pieces of one message block, then of three, carry the IV.
        for pieces in [seg as usize, 3 * seg as usize] {
            assert_eq!(run(&k, &kb, Dir::Encrypt, &iv, &pt, pieces).0, ct, "{} pieces {pieces}", v.name);
        }
        let (back, dnext) = run(&k, &kb, Dir::Decrypt, &iv, &ct, 0);
        assert_eq!(back, pt, "{}", v.name);
        if mode != ECB {
            // The IV written back: CBC's last ciphertext block, CFB's shift
            // register (its last block of ciphertext), on both directions.
            let b = k.block() as usize;
            assert_eq!(next, ct[ct.len() - b..].to_vec(), "{}", v.name);
            assert_eq!(next, dnext, "{}", v.name);
        }
    }
}

#[test]
fn rc2_vectors_and_windows_truncation() {
    for i in 1..=8 {
        let v = vector(&std::format!("rfc2268-rc2-{i}"));
        let kb = hex(v.key);
        match i {
            4 => {
                // A 1-byte key: refused (r1 kat-rc2-rfc2268-4-* gen=0xc000000d).
                assert_eq!(Cipher::Rc2.generate_len(1), Err(INVALID_PARAMETER));
                assert_eq!(st(field(r1("kat-rc2-rfc2268-4-key-eff"), "gen")), INVALID_PARAMETER);
            }
            8 => {
                // Windows keeps 16 of the 33 bytes (D613 item 1).
                let n = Cipher::Rc2.generate_len(kb.len() as u32).unwrap() as usize;
                assert_eq!(n, 16);
                let mut k = key(Cipher::Rc2, ECB, 8, n);
                k.effective = v.eff;
                let out = run(&k, &kb[..n], Dir::Encrypt, &[], &hex(v.pt), 0).0;
                assert_eq!(out, hex(field(r1("kat-rc2-rfc2268-8-key-eff"), "out")));
                assert_ne!(out, hex(v.ct));
            }
            _ => {
                let mut k = key(Cipher::Rc2, ECB, 8, kb.len());
                k.effective = v.eff;
                assert_eq!(run(&k, &kb, Dir::Encrypt, &[], &hex(v.pt), 0).0, hex(v.ct), "{}", v.name);
                assert_eq!(hex(field(r1(&std::format!("kat-rc2-rfc2268-{i}-alg-eff")), "out")), hex(v.ct));
            }
        }
    }
}

#[test]
fn rc4_keystream_offsets_and_pieces() {
    for v in VECTORS.iter().filter(|v| v.name.starts_with("rfc6229")) {
        let kb = hex(v.key);
        let mut whole = std::vec![0u8; 4112];
        cc::rc4_keystream(&mut cc::rc4_new(&kb).unwrap(), &mut whole);
        for &(off, b) in v.ks {
            assert_eq!(&whole[off..off + 16], hex(b).as_slice(), "{} at {off}", v.name);
        }
        let mut r = cc::rc4_new(&kb).unwrap();
        let mut pieces = Vec::new();
        for c in whole.chunks(7) {
            let mut b = std::vec![0u8; c.len()];
            cc::rc4_keystream(&mut r, &mut b);
            pieces.extend(b);
        }
        assert_eq!(pieces, whole);
    }
    // r1's 40-bit key: the duplicated key's next 9 bytes are bytes 7 to 15.
    let mut ks = [0u8; 16];
    cc::rc4_keystream(&mut cc::rc4_new(&[1, 2, 3, 4, 5]).unwrap(), &mut ks);
    assert_eq!(hex(field(r1("kdup-rc4-midstream"), "dup-next9")), ks[7..16].to_vec());
}

#[test]
fn aes_wrap_vectors_tamper_and_r1() {
    for i in 1..=6 {
        let v = vector(&std::format!("rfc3394-4.{i}"));
        let (kek, data, ct) = (hex(v.key), hex(v.pt), hex(v.ct));
        let mut out = std::vec![0u8; data.len() + 8];
        cc::wrap(&kek, &data, &mut out).unwrap();
        assert_eq!(out, ct, "{}", v.name);
        assert_eq!(hex(field(r1(&std::format!("kwrap-export-rfc3394-4.{i}")), "blob")), ct);
        let mut back = std::vec![0u8; 80];
        let n = cc::unwrap(&kek, &ct, &mut back).unwrap();
        assert_eq!(&back[..n], data.as_slice());
        let mut bad = ct.clone();
        bad[3] ^= 1;
        assert_eq!(cc::unwrap(&kek, &bad, &mut back), Err(cc::AUTH_TAG_MISMATCH));
        assert_eq!(cc::unwrap(&kek, &ct[..8], &mut back), Err(cc::AUTH_TAG_MISMATCH));
    }
    // An 8-byte key wraps to 16 bytes (r1 kwrap-keys des-8=0x0:16).
    let mut out = [0u8; 16];
    assert!(cc::wrap(&[0u8; 16], &[7u8; 8], &mut out).is_ok());
}

#[test]
fn xts_vectors_units_and_r1() {
    for (v, line) in [
        ("ieee-p1619-d16-xts-v1", "xts-v1-iv8"),
        ("ieee-p1619-d16-xts-v2", "xts-v2-iv8"),
        ("ieee-p1619-d16-xts-v4", ""),
    ] {
        let v = vector(v);
        let (kb, pt, ct) = (hex(v.key), hex(v.pt), hex(v.ct));
        let seq = u64::from_le_bytes(hex(v.iv).try_into().unwrap());
        let mut d = pt.clone();
        cc::xts(&kb, pt.len() as u32, seq, Dir::Encrypt, &mut d);
        assert_eq!(d, ct, "{}", v.name);
        if !line.is_empty() {
            assert_eq!(hex(field(r1(line), "out")), ct);
        }
        cc::xts(&kb, pt.len() as u32, seq, Dir::Decrypt, &mut d);
        assert_eq!(d, pt);
    }
    // Two 32-byte units in one call: the second takes the next sequence
    // number (r1 xts-units-two-in-one-call).
    let v4 = vector("ieee-p1619-d16-xts-v4");
    let mut d = hex(v4.pt)[..64].to_vec();
    cc::xts(&hex(v4.key), 32, 0, Dir::Encrypt, &mut d);
    assert_eq!(d, hex(field(r1("xts-units-two-in-one-call"), "out")));
}

#[test]
fn r1_windows_only_outputs() {
    // SP 800-67 Rev. 1's key and plaintext with FIPS 81's IV, and 3DES_112 with
    // its first two keys; DESX with K, W, V (r1 fam_kat, fam_desx).
    let tdea = vector("sp800-67r1-tdea-ecb");
    let (k3, p3, f81iv) = (hex(tdea.key), hex(tdea.pt), hex(vector("fips81-c1-des-cbc").iv));
    let cases: [(&str, Cipher, u32, Vec<u8>); 4] = [
        ("kat-3des-cbc-sp80067-f81iv", Cipher::Tdes, CBC, k3.clone()),
        ("kat-3des112-ecb-sp80067-k1k2", Cipher::Tdes112, ECB, k3[..16].to_vec()),
        ("kat-3des112-cbc-f81iv", Cipher::Tdes112, CBC, k3[..16].to_vec()),
        ("kat-desx-cbc-kwv-fips81pt", Cipher::Desx, CBC, hex("0123456789abcdef112233445566778899aabbccddeeff00")),
    ];
    let fips = hex(vector("fips81-c1-des-cbc").pt);
    for (line, c, mode, kb) in cases {
        let k = key(c, mode, 8, kb.len());
        let pt = if c == Cipher::Desx { &fips } else { &p3 };
        let iv = if mode == ECB { std::vec![] } else { f81iv.clone() };
        assert_eq!(run(&k, &kb, Dir::Encrypt, &iv, pt, 0).0, hex(field(r1(line), "out")), "{line}");
    }
    // The CFB default is CFB8 over the whole input (r1 kat-aes128-cfb-default).
    let v = vector("sp800-38a-cfb8-aes128");
    let pt = hex(vector("sp800-38a-cbc-aes128").pt);
    let k = key(Cipher::Aes, CFB, 1, 16);
    let line = r1("kat-aes128-cfb-default-sp80038a");
    assert_eq!(run(&k, &hex(v.key), Dir::Encrypt, &hex(v.iv), &pt, 0).0, hex(field(line, "out")));
    // A NULL pbIV takes the key's own IV, left by the calls before at their
    // last ciphertext block (r1 enc-iv-null-len0 after enc-cbc-split, and
    // enc-iv-null-len16 after a zero-IV call).
    let k = key(Cipher::Aes, CBC, 16, 16);
    let kb = hex(v.key);
    let ct = hex(vector("sp800-38a-cbc-aes128").ct);
    let out0 = run(&k, &kb, Dir::Encrypt, &ct[48..64], &pt[..16], 0).0;
    assert_eq!(out0, hex(field(r1("enc-iv-null-len0"), "out")));
    let ecb0 = hex(vector("sp800-38a-ecb-aes128").ct)[..16].to_vec();
    let out16 = run(&k, &kb, Dir::Encrypt, &ecb0, &pt[..16], 0).0;
    assert_eq!(out16, hex(field(r1("enc-iv-null-len16"), "out")));
}

#[test]
fn padding_rules_against_r1() {
    // Encryption sizes (r1 enc-size).
    let k = key(Cipher::Aes, CBC, 16, 16);
    let line = r1("enc-size");
    for (name, n, null_in, flags) in [
        ("q64", 64, false, 0),
        ("q63", 63, false, 0),
        ("q0", 0, false, 0),
        ("q63-pad", 63, false, 1),
        ("q64-pad", 64, false, 1),
        ("q0-pad", 0, false, 1),
        ("q16-null-in", 16, true, 0),
        ("q0-null-in", 0, true, 0),
    ] {
        let c = Call {
            dir: Dir::Encrypt,
            cb_input: n,
            input_null: null_in,
            output_null: true,
            cb_output: 0,
            iv_null: false,
            cb_iv: 16,
            padding_info_null: true,
            flags,
        };
        let got = match cc::plan(&k, &c) {
            Ok(r) => std::format!("0x{:x}:{}", 0, r.size),
            Err(f) => std::format!("0x{:x}:{}", f.status, f.result.unwrap()),
        };
        assert_eq!(got, field(line, name), "{name}");
    }
    // Malformed paddings (r1 pad-aes-*, pad-des-*): the decrypted last block
    // the probe built, the result and the bytes written.
    for (alg, b) in [("aes", 16usize), ("des", 8usize)] {
        let pattern: Vec<u8> = (0..2 * b as u8).collect();
        for (name, last, other, at) in [
            ("last0", 0u8, 0u8, -1i32),
            ("last-block-plus1", 0, 0, -2),
            ("last-0xff", 0xff, 0, -1),
            ("two-inconsistent", 2, 3, 1),
            ("full-ok", 0, 0, -3),
            ("full-one-off", 0, 0, -4),
        ] {
            let mut l = pattern[b..].to_vec();
            match at {
                -1 => l[b - 1] = last,
                -2 => l[b - 1] = b as u8 + 1,
                -3 | -4 => {
                    l.fill(b as u8);
                    if at == -4 {
                        l[0] = b as u8 - 1;
                    }
                }
                _ => {
                    l[b - 1] = last;
                    l[b - 2] = other;
                }
            }
            let (res, copy, status) = cc::unpad(&l, 2 * b as u32);
            let line = r1(&std::format!("pad-{alg}-{name}"));
            assert_eq!(res.to_string(), field(line, "res"), "{alg} {name}");
            assert_eq!((b + copy).to_string(), field(line, "wrote"), "{alg} {name}");
            assert_eq!(status, st(field(line, "st")), "{alg} {name}");
        }
    }
    // Every good padding: PKCS #7 (r1 pad-aes-<n> last-block=).
    for n in [0usize, 1, 7, 8, 15, 16, 17, 31, 32] {
        let line = r1(&std::format!("pad-aes-{n}"));
        let last = hex(field(line, "last-block"));
        let (res, copy, status) = cc::unpad(&last, (n / 16 + 1) as u32 * 16);
        assert_eq!((res as usize, status), (n, SUCCESS));
        assert_eq!(copy, n % 16);
    }
}

#[test]
fn call_rules_against_r1() {
    let k = key(Cipher::Aes, CBC, 16, 16);
    let base = Call {
        dir: Dir::Encrypt,
        cb_input: 64,
        input_null: false,
        output_null: false,
        cb_output: 64,
        iv_null: false,
        cb_iv: 16,
        padding_info_null: true,
        flags: 0,
    };
    // Short outputs (r1 enc-enc-out-*): the size, nothing written.
    for n in [0u32, 15, 16, 48, 63] {
        let f = cc::plan(&k, &Call { cb_output: n, ..base }).unwrap_err();
        let line = r1(&std::format!("enc-enc-out-{n}"));
        assert_eq!((f.status, f.result), (st(field(line, "st")), Some(64)));
    }
    // IV lengths (r1 enc-iv-len-*), with 16 bytes in and out.
    for n in [0u32, 1, 8, 15, 17, 32] {
        let c = Call { cb_input: 16, cb_output: 16, cb_iv: n, ..base };
        let got = cc::plan(&k, &c).map_or_else(|f| f.status, |_| SUCCESS);
        assert_eq!(got, st(field(r1(&std::format!("enc-iv-len-{n}")), "st")), "cbIV {n}");
    }
    // NULL pbIV: the key's IV; ECB with an IV refused (r1 enc-iv-ecb).
    assert_eq!(cc::plan(&k, &Call { iv_null: true, ..base }).unwrap().iv, Iv::Key);
    let e = key(Cipher::Aes, ECB, 16, 16);
    assert_eq!(cc::plan(&e, &base).unwrap_err().status, st(field(r1("enc-iv-ecb"), "st")));
    // Flags and padding information (r1 enc-args).
    let args = r1("enc-args");
    for f in [2u32, 4, 0x100, 0x8000_0000, 0x40] {
        let got = cc::plan(&k, &Call { flags: f, ..base }).map_or_else(|f| f.status, |_| SUCCESS);
        assert_eq!(
            std::format!("0x{f:x}:0x{got:x}"),
            args.split(' ').find(|w| w.starts_with(&std::format!("flags=0x{f:x}:"))).unwrap()[6..]
        );
    }
    assert_eq!(
        cc::plan(&k, &Call { padding_info_null: false, ..base }).unwrap_err().status,
        st(field(args, "padinfo-junk"))
    );
    let null_in = Call { cb_input: 0, input_null: true, cb_output: 16, ..base };
    let f = cc::plan(&k, &null_in).unwrap_err();
    assert_eq!((f.status, f.result), (st(field(args, "null-in-len0")), Some(0)));
    // Not a multiple of the block (r1 enc-not-multiple, prec-encrypt).
    let nm = Call { cb_input: 15, cb_output: 4, ..base };
    let f = cc::plan(&k, &nm).unwrap_err();
    assert_eq!((f.status, f.result), (INVALID_BUFFER_SIZE, Some(15)));
    let prec = r1("prec-encrypt");
    let f = cc::plan(&k, &Call { cb_input: 32, cb_output: 4, cb_iv: 8, ..base }).unwrap_err();
    assert_eq!(
        (f.status, f.result.unwrap().to_string()),
        (st(field(prec, "badiv-short")), field(prec, "badiv-short-res").into())
    );
    // A padded decryption needs the ciphertext less one block (r1
    // prec-decrypt short-padding).
    let dp = Call { dir: Dir::Decrypt, cb_input: 32, cb_output: 4, flags: 1, ..base };
    let f = cc::plan(&k, &dp).unwrap_err();
    let pd = r1("prec-decrypt");
    assert_eq!(
        (f.status, f.result.unwrap().to_string()),
        (st(field(pd, "short-padding")), field(pd, "short-padding-res").into())
    );
    assert!(cc::plan(&k, &Call { cb_output: 16, ..dp }).is_ok());
    // Full-block CFB refuses a partial block; CFB8 takes any length (r1 cfb-aes-*).
    let full = key(Cipher::Aes, CFB, 16, 16);
    assert_eq!(cc::plan(&full, &Call { cb_input: 3, ..base }).unwrap_err().status, st(field(r1("cfb-aes-full"), "st")));
    assert!(cc::plan(&key(Cipher::Aes, CFB, 1, 16), &Call { cb_input: 3, ..base }).is_ok());
    // RC4: no IV; the padding flag ignored (r1 rc4-args, pad-other-modes).
    let r = key(Cipher::Rc4, NA, 1, 16);
    let rc = Call { cb_input: 5, cb_output: 64, iv_null: true, flags: 1, ..base };
    assert_eq!(cc::plan(&r, &rc).unwrap().size, 5);
    assert_eq!(cc::plan(&r, &Call { iv_null: false, ..rc }).unwrap_err().status, st(field(r1("rc4-args"), "iv16")));
    // XTS: a data unit, an 8-byte IV, whole units; failures leave the size alone.
    let mut x = key(Cipher::Xts, NA, 1, 32);
    let xc = Call { cb_input: 32, cb_output: 32, cb_iv: 8, ..base };
    assert_eq!(cc::plan(&x, &xc).unwrap_err(), cc::Fail { status: INVALID_PARAMETER, result: None });
    x.unit = 32;
    assert_eq!(cc::plan(&x, &xc).unwrap().iv, Iv::Sequence);
    for n in [16u32, 33, 48, 63, 8] {
        assert_eq!(cc::plan(&x, &Call { cb_input: n, cb_output: 64, ..xc }).unwrap_err().status, INVALID_PARAMETER);
    }
    assert_eq!(cc::plan(&x, &Call { cb_iv: 16, ..xc }).unwrap_err().result, None);
    assert_eq!(cc::plan(&x, &Call { flags: 1, ..xc }).unwrap_err().result, None);
    // The authenticated modes wait for slice 2b.
    assert_eq!(cc::plan(&key(Cipher::Aes, GCM, 1, 16), &base).unwrap_err().status, NOT_IMPLEMENTED);
}

/// r1's `ok=` list ("16,24,32-80") as the lengths 1 to 80 it names.
fn ok_list(s: &str) -> Vec<u32> {
    let mut v = Vec::new();
    for part in s.split(',') {
        match part.split_once('-') {
            Some((a, b)) => v.extend(a.parse::<u32>().unwrap()..=b.parse::<u32>().unwrap()),
            None => v.push(part.parse().unwrap()),
        }
    }
    v
}

#[test]
fn key_lengths_strengths_and_footprints_against_r1() {
    for c in Cipher::ALL {
        let generated = ok_list(field(r1(&std::format!("kgen-lengths-{}", c.name())), "ok"));
        let mine: Vec<u32> = (1..=80).filter(|&n| c.generate_len(n).is_ok()).collect();
        assert_eq!(mine, generated, "{}", c.name());
        let imp = ok_list(field(r1(&std::format!("kblob-import-lengths-{}", c.name())), "ok"));
        let mine: Vec<u32> = (1..=80).filter(|&n| c.import_len(n).is_ok()).collect();
        assert_eq!(mine, imp, "{}", c.name());
        for l in R1.lines().filter(|l| l.starts_with(&std::format!("observe kgen-secret-{} ", c.name()))) {
            let n = c.generate_len(field(l, "len").parse().unwrap()).unwrap();
            assert_eq!((n * 8).to_string(), field(l, "keylen"));
            assert_eq!(c.strength(n, 128).to_string(), field(l, "strength"), "{}", c.name());
            assert_eq!(n.to_string(), field(l, "cbkeydata"));
        }
        // The longest key fits the shortest buffer Windows accepts.
        let min: u32 = field(r1(&std::format!("kgen-min-{}-aligned", c.name())), "min").parse().unwrap();
        assert_eq!(min, c.object_length() - crate::hash::KEY_SLACK);
        assert!(c.used(c.generate_len(80).unwrap()) <= min, "{}", c.name());
    }
}

#[test]
fn key_properties_and_settings_against_r1() {
    let get = |k: &Key, p: Prop| match cc::property(k, p, 0).unwrap() {
        cc::KeyAnswer::Plain(crate::prop::Answer::Dword(v)) => v.to_string(),
        cc::KeyAnswer::Plain(crate::prop::Answer::Str(s, _)) => s.into(),
        cc::KeyAnswer::Iv(n) => n.to_string(),
        a => std::format!("{a:?}"),
    };
    for (tag, c, mode, len) in [
        ("AES", Cipher::Aes, CBC, 16),
        ("AES-CFB", Cipher::Aes, CFB, 16),
        ("AES-GCM", Cipher::Aes, GCM, 16),
        ("DES", Cipher::Des, CBC, 8),
        ("3DES", Cipher::Tdes, CBC, 24),
        ("DESX", Cipher::Desx, CBC, 24),
        ("RC4", Cipher::Rc4, NA, 16),
        ("XTS-AES", Cipher::Xts, NA, 32),
        ("CHACHA20_POLY1305", Cipher::ChaCha, NA, 32),
    ] {
        let k = key(c, mode, 1, len);
        for (p, name) in [
            (Prop::KeyLength, "KeyLength"),
            (Prop::KeyStrength, "KeyStrength"),
            (Prop::BlockLength, "BlockLength"),
            (Prop::ChainingMode, "ChainingMode"),
            (Prop::MessageBlockLength, "MessageBlockLength"),
        ] {
            assert_eq!(get(&k, p), field(r1(&std::format!("kprops-{tag}-{name}")), "v"), "{tag} {name}");
        }
        for name in [Prop::ObjectLength, Prop::KeyLengths, Prop::AuthTagLength, Prop::EffectiveKeyLength] {
            assert_eq!(cc::property(&k, name, 0), Err(NOT_SUPPORTED));
        }
    }
    // MessageBlockLength in CFB, on XTS and elsewhere (r1 kmode-msgblock-*).
    let set = |k: &Key, p: Prop, v: u32| cc::set_property(k, p, 4, || v, |_| 0);
    let cfb = key(Cipher::Aes, CFB, 1, 16);
    let line = r1("kmode-msgblock-aes-cfb");
    for v in [0u32, 1, 2, 8, 15, 16, 17, 32, 512, 4096] {
        let got = set(&cfb, Prop::MessageBlockLength, v).map_or_else(|e| e, |_| SUCCESS);
        assert_eq!(
            std::format!("set={v}:0x{got:x}"),
            line.split(' ').find(|w| w.starts_with(&std::format!("set={v}:"))).unwrap()
        );
    }
    let xts = key(Cipher::Xts, NA, 1, 32);
    let line = r1("kmode-msgblock-xts");
    for v in [0u32, 1, 2, 8, 15, 16, 17, 32, 512, 4096] {
        let got = set(&xts, Prop::MessageBlockLength, v).map_or_else(|e| e, |_| SUCCESS);
        assert_eq!(
            std::format!("set={v}:0x{got:x}"),
            line.split(' ').find(|w| w.starts_with(&std::format!("set={v}:"))).unwrap()
        );
    }
    assert_eq!(set(&key(Cipher::Aes, CBC, 1, 16), Prop::MessageBlockLength, 16), Err(NOT_SUPPORTED));
    assert_eq!(cc::set_property(&cfb, Prop::MessageBlockLength, 2, || 1, |_| 0), Err(INVALID_PARAMETER));
    assert_eq!(set(&key(Cipher::Rc2, CBC, 1, 16), Prop::EffectiveKeyLength, 129), Ok(SetCipher::Effective(129)));
    assert_eq!(set(&key(Cipher::Rc2, CBC, 1, 16), Prop::EffectiveKeyLength, 1025), Err(INVALID_PARAMETER));
    assert_eq!(set(&key(Cipher::Aes, CBC, 1, 16), Prop::EffectiveKeyLength, 128), Err(NOT_SUPPORTED));
    assert_eq!(cc::set_property(&key(Cipher::Des, CBC, 1, 8), Prop::IV, 8, || 0, |_| 0), Ok(SetCipher::Iv));
    assert_eq!(cc::set_property(&key(Cipher::Des, CBC, 1, 8), Prop::IV, 16, || 0, |_| 0), Err(INVALID_PARAMETER));
    assert_eq!(cc::set_property(&key(Cipher::Rc4, NA, 1, 16), Prop::IV, 1, || 0, |_| 0), Err(NOT_SUPPORTED));
    assert_eq!(cc::set_property(&key(Cipher::ChaCha, NA, 1, 32), Prop::IV, 1, || 0, |_| 0), Ok(SetCipher::Iv));
    assert_eq!(set(&key(Cipher::Aes, CBC, 1, 16), Prop::KeyLength, 128), Err(NOT_SUPPORTED));
}

#[test]
fn blobs_against_r1() {
    // KEY_DATA (r1 kblob-keydata-AES blob=).
    let line = r1("kblob-keydata-AES");
    let mut blob = ck::key_data_header(16).to_vec();
    blob.extend(0u8..16);
    assert_eq!(blob, hex(field(line, "blob")));
    let h: [u8; 12] = blob[..12].try_into().unwrap();
    assert_eq!(ck::key_data_len(&h, 28), Ok(16));
    assert_eq!(ck::key_data_len(&h, 32), Ok(16));
    assert_eq!(ck::key_data_len(&h, 27), Err(INVALID_PARAMETER));
    let mut bad = h;
    bad[0] = 0;
    assert_eq!(ck::key_data_len(&bad, 28), Err(INVALID_PARAMETER));
    let mut bad = h;
    bad[4] = 2;
    assert_eq!(ck::key_data_len(&bad, 28), Err(INVALID_PARAMETER));
    assert_eq!(Cipher::Aes.import_len(15), Err(INVALID_PARAMETER));
    // Names, exactly (r1 kblob-import-args).
    let name = |s: &str| {
        let u: Vec<u16> = s.encode_utf16().chain([0]).collect();
        ck::blob(|i| u[i])
    };
    assert_eq!(name("KeyDataBlob"), Ok(Blob::KeyData));
    assert_eq!(name("OpaqueKeyBlob"), Ok(Blob::Opaque));
    assert_eq!(name("Rfc3565KeyWrapBlob"), Ok(Blob::AesWrap));
    for s in ["keydatablob", "KeyDataBlob ", "Foo", "", "PUBLICBLOB", "RSAPUBLICBLOB"] {
        assert_eq!(name(s), Err(NOT_SUPPORTED), "{s:?}");
    }
    // The opaque blobs r1 prints whole: XTS-AES and CHACHA20_POLY1305 with
    // the key bytes 00..1f.
    let kb: Vec<u8> = (0u8..32).collect();
    for c in [Cipher::Xts, Cipher::ChaCha] {
        let want = hex(field(r1(&std::format!("kblob-opaque-{}", c.name())), "blob"));
        let mut out = std::vec![0u8; cc::opaque_size(c, 32).unwrap() as usize];
        cc::opaque_write(c, &kb, &mut out);
        assert_eq!(out, want, "{}", c.name());
        assert_eq!(cc::opaque_parse(c, &out), Ok(32));
        let mut f = out.clone();
        f[12] ^= 1;
        assert_eq!(cc::opaque_parse(c, &f), Ok(32));
        for at in [0usize, 4, 8, 16] {
            let mut f = out.clone();
            f[at] ^= 1;
            assert_eq!(cc::opaque_parse(c, &f), Err(INVALID_PARAMETER), "{} flip {at}", c.name());
        }
        assert_eq!(cc::opaque_parse(c, &out[..out.len() - 1]), Err(INVALID_PARAMETER));
    }
    assert_eq!(
        cc::opaque_parse(Cipher::Xts, &hex(field(r1("kblob-opaque-CHACHA20_POLY1305"), "blob"))),
        Err(INVALID_PARAMETER)
    );
    assert_eq!(cc::opaque_size(Cipher::Aes, 16), None);
    assert_eq!(cc::opaque_parse(Cipher::Aes, &[0u8; 560]), Err(NOT_IMPLEMENTED));
    // Key-encryption keys (r1 kwrap-keks).
    let keks = r1("kwrap-keks");
    for (tag, c, mode) in [
        ("aes-ecb", Cipher::Aes, ECB),
        ("aes-gcm", Cipher::Aes, GCM),
        ("des", Cipher::Des, CBC),
        ("3des", Cipher::Tdes, CBC),
        ("xts", Cipher::Xts, NA),
        ("rc4", Cipher::Rc4, NA),
        ("chacha", Cipher::ChaCha, NA),
    ] {
        assert_eq!(cc::kek_check(&key(c, mode, 1, 16)), Err(st(field(keks, tag))), "{tag}");
    }
    assert_eq!(cc::kek_check(&key(Cipher::Aes, CBC, 1, 16)), Ok(()));
    assert_eq!(cc::kek_check(&key(Cipher::Aes, CFB, 1, 16)), Err(NOT_IMPLEMENTED));
}

#[test]
fn desx_composition_is_des_with_whitening() {
    // r1 desx-layout-*: K alone is DES; K, W, 0 is DES(P ^ W).
    let p = hex(vector("fips81-b1-des-ecb").pt)[..8].to_vec();
    let line = r1("desx-layout-K00");
    let k00 = hex("0123456789abcdef00000000000000000000000000000000");
    let k = key(Cipher::Desx, ECB, 8, 24);
    assert_eq!(run(&k, &k00, Dir::Encrypt, &[], &p, 0).0, hex(field(line, "out")));
    for tag in ["KW0", "K0W", "KWV"] {
        let w = "1122334455667788";
        let v = "99aabbccddeeff00";
        let z = "0000000000000000";
        let parts: Vec<&str> = tag
            .chars()
            .map(|c| match c {
                'K' => "0123456789abcdef",
                'W' => w,
                'V' => v,
                _ => z,
            })
            .collect();
        let kb = hex(&parts.concat());
        assert_eq!(
            run(&k, &kb, Dir::Encrypt, &[], &p, 0).0,
            hex(field(r1(&std::format!("desx-layout-{tag}")), "out")),
            "{tag}"
        );
    }
}
