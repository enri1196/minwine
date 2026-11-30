//! Published known-answer vectors for Task 36's hash-interface and key
//! derivation algorithms (D583 item 3, D590 item 4), host tests only. Every
//! value was copied out of the document each constant names by a script
//! over the documents' text, never typed: the hash vectors by
//! `target/m9/task-36/s2b/vectors/gen.py` (run 2026-11-30 over the RFC
//! texts from rfc-editor.org, the NIST CSRC example PDFs through
//! `pdftotext -layout`, and NIST CAVP's `gcmtestvectors.zip`), the key
//! derivation vectors (from `PBKDF2_RFC6070` on) by
//! `target/m9/task-36/s2c/gen/gen.py` (run 2026-11-30 over RFC 6070, 7914
//! and 5869 from rfc-editor.org, NIST CAVP's KBKDF `CounterMode.zip` and SP
//! 800-135 `tls.zip`, and NIST ACVP-Server's KDA OneStep Sp800-56Cr2
//! sample); neither is durable, the documents are public. Hex strings are
//! lowercase.

#![allow(dead_code, clippy::type_complexity)]

/// MD2: RFC 1319 Appendix A.5 ("Test suite"), every entry.
pub const MD2_SUITE: &[(&str, &str)] = &[
    ("", "8350e5a3e24c153df2275c9f80692773"),
    ("a", "32ec01ec4a6dac72c0ab96fb34c0b5d1"),
    ("abc", "da853b0d3f88d99b30283a69e6ded6bb"),
    ("message digest", "ab4f496bfb2a530b219ff33031fe06b0"),
    ("abcdefghijklmnopqrstuvwxyz", "4e8ddff3650292ab5a4108c3aa47940b"),
    ("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789", "da33def2a42df13975352846c30338cd"),
    (
        "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
        "d5976f79d83d3a0dc9806c3c66f3efd8",
    ),
];

/// MD4: RFC 1320 Appendix A.5 ("Test suite"), every entry.
pub const MD4_SUITE: &[(&str, &str)] = &[
    ("", "31d6cfe0d16ae931b73c59d7e0c089c0"),
    ("a", "bde52cb31de33e46245e05fbdbd6fb24"),
    ("abc", "a448017aaf21d8525fc10ae87aa6729d"),
    ("message digest", "d9130a8164549fe818874806e1c7014b"),
    ("abcdefghijklmnopqrstuvwxyz", "d79e1c308aa5bbcdeea8ed63df412da9"),
    ("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789", "043f8582f241db351ce627e153e7f0e4"),
    (
        "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
        "e33b4ddc9c38f2199c3e7b164fcc0536",
    ),
];

/// MD5: RFC 1321 Appendix A.5 ("Test suite"), every entry.
pub const MD5_SUITE: &[(&str, &str)] = &[
    ("", "d41d8cd98f00b204e9800998ecf8427e"),
    ("a", "0cc175b9c0f1b6a831c399e269772661"),
    ("abc", "900150983cd24fb0d6963f7d28e17f72"),
    ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
    ("abcdefghijklmnopqrstuvwxyz", "c3fcd3d76192e4007dfb496cca67e13b"),
    ("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789", "d174ab98d277d9f5a5611c2c9f419d9f"),
    (
        "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
        "57edf4a22be3c955ac49da2e2107b67a",
    ),
];

/// SHA1: NIST CSRC "Examples with Intermediate Values", SHA1.pdf (one-block and two-block samples).
pub const SHA1_EXAMPLES: &[(&str, &str)] = &[
    ("abc", "a9993e364706816aba3e25717850c26c9cd0d89d"),
    ("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "84983e441c3bd26ebaae4aa1f95129e5e54670f1"),
];

/// SHA256: NIST CSRC "Examples with Intermediate Values", SHA256.pdf (one-block and two-block samples).
pub const SHA256_EXAMPLES: &[(&str, &str)] = &[
    ("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
    (
        "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
    ),
];

/// SHA384: NIST CSRC "Examples with Intermediate Values", SHA384.pdf (one-block and two-block samples).
pub const SHA384_EXAMPLES: &[(&str, &str)] = &[
    ("abc", "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7"),
    (
        "abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
        "09330c33f71147e83d192fc782cd1b4753111b173b3b05d22fa08086e3b0f712fcc7c71a557e2db966c3e9fa91746039",
    ),
];

/// SHA512: NIST CSRC "Examples with Intermediate Values", SHA512.pdf (one-block and two-block samples).
pub const SHA512_EXAMPLES: &[(&str, &str)] = &[
    (
        "abc",
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
    ),
    (
        "abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
        "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909",
    ),
];

/// SHA3-256: NIST CSRC examples SHA3-256_Msg0.pdf (empty message) and SHA3-256_1600.pdf (200 bytes of 0xA3).
pub const SHA3_256: (&str, &str) = (
    "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a",
    "79f38adec5c20307a98ef76e8324afbfd46cfd81b22e3973c65fa1bd9de31787",
);

/// SHA3-384: NIST CSRC examples SHA3-384_Msg0.pdf (empty message) and SHA3-384_1600.pdf (200 bytes of 0xA3).
pub const SHA3_384: (&str, &str) = (
    "0c63a75b845e4f7d01107d852e4c2485c51a50aaaa94fc61995e71bbee983a2ac3713831264adb47fb6bd1e058d5f004",
    "1881de2ca7e41ef95dc4732b8f5f002b189cc1e42b74168ed1732649ce1dbcdd76197a31fd55ee989f2d7050dd473e8f",
);

/// SHA3-512: NIST CSRC examples SHA3-512_Msg0.pdf (empty message) and SHA3-512_1600.pdf (200 bytes of 0xA3).
pub const SHA3_512: (&str, &str) = (
    "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a615b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26",
    "e76dfad22084a8b1467fcf2ffa58361bec7628edf5f3fdc0e4805dc48caeeca81b7c13c30adf52a3659584739a2df46be589c51ca1a4a8416df6545a1ce8ba00",
);

/// SHAKE128: NIST CSRC examples SHAKE128_Msg0.pdf and SHAKE128_Msg1600.pdf, 4096-bit outputs.
pub const SHAKE128: (&str, &str) = (
    "7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef263cb1eea988004b93103cfb0aeefd2a686e01fa4a58e8a3639ca8a1e3f9ae57e235b8cc873c23dc62b8d260169afa2f75ab916a58d974918835d25e6a435085b2badfd6dfaac359a5efbb7bcc4b59d538df9a04302e10c8bc1cbf1a0b3a5120ea17cda7cfad765f5623474d368ccca8af0007cd9f5e4c849f167a580b14aabdefaee7eef47cb0fca9767be1fda69419dfb927e9df07348b196691abaeb580b32def58538b8d23f87732ea63b02b4fa0f4873360e2841928cd60dd4cee8cc0d4c922a96188d032675c8ac850933c7aff1533b94c834adbb69c6115bad4692d8619f90b0cdf8a7b9c264029ac185b70b83f2801f2f4b3f70c593ea3aeeb613a7f1b1de33fd75081f592305f2e4526edc09631b10958f464d889f31ba010250fda7f1368ec2967fc84ef2ae9aff268e0b1700affc6820b523a3d917135f2dff2ee06bfe72b3124721d4a26c04e53a75e30e73a7a9c4a95d91c55d495e9f51dd0b5e9d83c6d5e8ce803aa62b8d654db53d09b8dcff273cdfeb573fad8bcd45578bec2e770d01efde86e721a3f7c6cce275dabe6e2143f1af18da7efddc4c7b70b5e345db93cc936bea323491ccb38a388f546a9ff00dd4e1300b9b2153d2041d205b443e41b45a653f2a5c4492c1add544512dda2529833462b71a41a45be97290b6f",
    "131ab8d2b594946b9c81333f9bb6e0ce75c3b93104fa3469d3917457385da037cf232ef7164a6d1eb448c8908186ad852d3f85a5cf28da1ab6fe3438171978467f1c05d58c7ef38c284c41f6c2221a76f12ab1c04082660250802294fb87180213fdef5b0ecb7df50ca1f8555be14d32e10f6edcde892c09424b29f597afc270c904556bfcb47a7d40778d390923642b3cbd0579e60908d5a000c1d08b98ef933f806445bf87f8b009ba9e94f7266122ed7ac24e5e266c42a82fa1bbefb7b8db0066e16a85e0493f07df4809aec084a593748ac3dde5a6d7aae1e8b6e5352b2d71efbb47d4caeed5e6d633805d2d323e6fd81b4684b93a2677d45e7421c2c6aea259b855a698fd7d13477a1fe53e5a4a6197dbec5ce95f505b520bcd9570c4a8265a7e01f89c0c002c59bfec6cd4a5c109258953ee5ee70cd577ee217af21fa70178f0946c9bf6ca8751793479f6b537737e40b6ed28511d8a2d7e73eb75f8daac912ff906e0ab955b083bac45a8e5e9b744c8506f37e9b4e749a184b30f43eb188d855f1b70d71ff3e50c537ac1b0f8974f0fe1a6ad295ba42f6aec74d123a7abedde6e2c0711cab36be5acb1a5a11a4b1db08ba6982efccd716929a7741cfc63aa4435e0b69a9063e880795c3dc5ef3272e11c497a91acf699fefee206227a44c9fb359fd56ac0a9a75a743cff6862f17d7259ab075216c0699511643b6439",
);

/// SHAKE256: NIST CSRC examples SHAKE256_Msg0.pdf and SHAKE256_Msg1600.pdf, 4096-bit outputs.
pub const SHAKE256: (&str, &str) = (
    "46b9dd2b0ba88d13233b3feb743eeb243fcd52ea62b81b82b50c27646ed5762fd75dc4ddd8c0f200cb05019d67b592f6fc821c49479ab48640292eacb3b7c4be141e96616fb13957692cc7edd0b45ae3dc07223c8e92937bef84bc0eab862853349ec75546f58fb7c2775c38462c5010d846c185c15111e595522a6bcd16cf86f3d122109e3b1fdd943b6aec468a2d621a7c06c6a957c62b54dafc3be87567d677231395f6147293b68ceab7a9e0c58d864e8efde4e1b9a46cbe854713672f5caaae314ed9083dab4b099f8e300f01b8650f1f4b1d8fcf3f3cb53fb8e9eb2ea203bdc970f50ae55428a91f7f53ac266b28419c3778a15fd248d339ede785fb7f5a1aaa96d313eacc890936c173cdcd0fab882c45755feb3aed96d477ff96390bf9a66d1368b208e21f7c10d04a3dbd4e360633e5db4b602601c14cea737db3dcf722632cc77851cbdde2aaf0a33a07b373445df490cc8fc1e4160ff118378f11f0477de055a81a9eda57a4a2cfb0c83929d310912f729ec6cfa36c6ac6a75837143045d791cc85eff5b21932f23861bcf23a52b5da67eaf7baae0f5fb1369db78f3ac45f8c4ac5671d85735cdddb09d2b1e34a1fc066ff4a162cb263d6541274ae2fcc865f618abe27c124cd8b074ccd516301b91875824d09958f341ef274bdab0bae316339894304e35877b0c28a9b1fd166c796b9cc258a064a8f57e27f2a",
    "cd8a920ed141aa0407a22d59288652e9d9f1a7ee0c1e7c1ca699424da84a904d2d700caae7396ece96604440577da4f3aa22aeb8857f961c4cd8e06f0ae6610b1048a7f64e1074cd629e85ad7566048efc4fb500b486a3309a8f26724c0ed628001a1099422468de726f1061d99eb9e93604d5aa7467d4b1bd6484582a384317d7f47d750b8f5499512bb85a226c4243556e696f6bd072c5aa2d9b69730244b56853d16970ad817e213e470618178001c9fb56c54fefa5fee67d2da524bb3b0b61ef0e9114a92cdbb6cccb98615cfe76e3510dd88d1cc28ff99287512f24bfafa1a76877b6f37198e3a641c68a7c42d45fa7acc10dae5f3cefb7b735f12d4e589f7a456e78c0f5e4c4471fffa5e4fa0514ae974d8c2648513b5db494cea847156d277ad0e141c24c7839064cd08851bc2e7ca109fd4e251c35bb0a04fb05b364ff8c4d8b59bc303e25328c09a882e952518e1a8ae0ff265d61c465896973d7490499dc639fb8502b39456791b1b6ec5bcc5d9ac36a6df622a070d43fed781f5f149f7b62675e7d1a4d6dec48c1c7164586eae06a51208c0b791244d307726505c3ad4b26b6822377257aa152037560a739714a3ca79bd605547c9b78dd1f596f2d4f1791bc689a0e9b799a37339c04275733740143ef5d2b58b96a363d4e08076a1a9d7846436e4dca5728b6f760eef0ca92bf0be5615e96959d767197a0beeb",
);

/// HMAC-MD5: RFC 2202 §2, test cases 1 to 7: (key, data, digest), hex.
pub const HMAC_MD5_RFC2202: &[(&str, &str, &str)] = &[
    ("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b", "4869205468657265", "9294727a3638bb1c13f48ef8158bfc9d"),
    ("4a656665", "7768617420646f2079612077616e7420666f72206e6f7468696e673f", "750c783e6ab0b503eaa86e310a5db738"),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
        "56be34521d144c88dbb8c733f0e8b3f6",
    ),
    (
        "0102030405060708090a0b0c0d0e0f10111213141516171819",
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd",
        "697eaf0aca3a3aea3a75164746ffaa79",
    ),
    (
        "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c",
        "546573742057697468205472756e636174696f6e",
        "56461ef2342edc00f9bab995690efd4c",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "54657374205573696e67204c6172676572205468616e20426c6f636b2d53697a65204b6579202d2048617368204b6579204669727374",
        "6b1ab7fe4bd7bf8f0b62e6ce61b9d0cd",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "54657374205573696e67204c6172676572205468616e20426c6f636b2d53697a65204b657920616e64204c6172676572205468616e204f6e6520426c6f636b2d53697a652044617461",
        "6f630fad67cda0ee1fb1f562db3aa53e",
    ),
];

/// HMAC-SHA1: RFC 2202 §3, test cases 1 to 7: (key, data, digest), hex.
pub const HMAC_SHA1_RFC2202: &[(&str, &str, &str)] = &[
    ("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b", "4869205468657265", "b617318655057264e28bc0b6fb378c8ef146be00"),
    (
        "4a656665",
        "7768617420646f2079612077616e7420666f72206e6f7468696e673f",
        "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
        "125d7342b9ac11cd91a39af48aa17b4f63f175d3",
    ),
    (
        "0102030405060708090a0b0c0d0e0f10111213141516171819",
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd",
        "4c9007f4026250c6bc8414f9bf50c86c2d7235da",
    ),
    (
        "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c",
        "546573742057697468205472756e636174696f6e",
        "4c1a03424b55e07fe7f27be1d58bb9324a9a5a04",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "54657374205573696e67204c6172676572205468616e20426c6f636b2d53697a65204b6579202d2048617368204b6579204669727374",
        "aa4ae5e15272d00e95705637ce8a3b55ed402112",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "54657374205573696e67204c6172676572205468616e20426c6f636b2d53697a65204b657920616e64204c6172676572205468616e204f6e6520426c6f636b2d53697a652044617461",
        "e8e99d0f45237d786d6bbaa7965c7808bbff1a91",
    ),
];

/// HMAC-SHA-256/384/512: RFC 4231 §4.2 to §4.8, test cases 1 to 7: (key, data, SHA-256, SHA-384, SHA-512), hex; case 5 is the
/// RFC's 128-bit truncation.
pub const HMAC_SHA2_RFC4231: &[(&str, &str, &str, &str, &str)] = &[
    (
        "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
        "4869205468657265",
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
        "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6",
        "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854",
    ),
    (
        "4a656665",
        "7768617420646f2079612077616e7420666f72206e6f7468696e673f",
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
        "af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649",
        "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
        "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe",
        "88062608d3e6ad8a0aa2ace014c8a86f0aa635d947ac9febe83ef4e55966144b2a5ab39dc13814b94e3ab6e101a34f27",
        "fa73b0089d56a284efb0f0756c890be9b1b5dbdd8ee81a3655f83e33b2279d39bf3e848279a722c806b485a47e67c807b946a337bee8942674278859e13292fb",
    ),
    (
        "0102030405060708090a0b0c0d0e0f10111213141516171819",
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd",
        "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
        "3e8a69b7783c25851933ab6290af6ca77a9981480850009cc5577c6e1f573b4e6801dd23c4a7d679ccf8a386c674cffb",
        "b0ba465637458c6990e5a8c5f61d4af7e576d97ff94b872de76f8050361ee3dba91ca5c11aa25eb4d679275cc5788063a5f19741120c4f2de2adebeb10a298dd",
    ),
    (
        "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c",
        "546573742057697468205472756e636174696f6e",
        "a3b6167473100ee06e0c796c2955552b",
        "3abf34c3503b2a23a46efc619baef897",
        "415fad6271580a531d4179bc891d87a6",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "54657374205573696e67204c6172676572205468616e20426c6f636b2d53697a65204b6579202d2048617368204b6579204669727374",
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
        "4ece084485813e9088d2c63a041bc5b44f9ef1012a2b588f3cd11f05033ac4c60c2ef6ab4030fe8296248df163f44952",
        "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598",
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "5468697320697320612074657374207573696e672061206c6172676572207468616e20626c6f636b2d73697a65206b657920616e642061206c6172676572207468616e20626c6f636b2d73697a6520646174612e20546865206b6579206e6565647320746f20626520686173686564206265666f7265206265696e6720757365642062792074686520484d414320616c676f726974686d2e",
        "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
        "6617178e941f020d351e2f254e8fd32c602420feb0b8fb9adccebb82461e99c5a678cc31e799176d3860e6110c46523e",
        "e37b6a775dc87dbaa4dfa9f96e5e3ffddebd71f8867289865df5a32d20cdc944b6022cac3c4982b10d5eeb55c3e4de15134676fb6de0446065c97440fa8c6a58",
    ),
];

/// HMAC-SHA3-256: NIST CSRC examples HMAC_SHA3-256.pdf, samples 1 to 4: (key, text, mac), hex (sample 4's mac is its truncated tag).
pub const HMAC_SHA3_256: &[(&str, &str, &str)] = &[
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
        "53616d706c65206d65737361676520666f72206b65796c656e3c626c6f636b6c656e",
        "4fe8e202c4f058e8dddc23d8c34e467343e23555e24fc2f025d598f558f67205",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f8081828384858687",
        "53616d706c65206d65737361676520666f72206b65796c656e3d626c6f636b6c656e",
        "68b94e2e538a9be4103bebb5aa016d47961d4d1aa906061313b557f8af2c3faa",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7",
        "53616d706c65206d65737361676520666f72206b65796c656e3e626c6f636b6c656e",
        "9bcf2c238e235c3ce88404e813bd2f3a97185ac6f238c63d6229a00b07974258",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
        "53616d706c65206d65737361676520666f72206b65796c656e3c626c6f636b6c656e2c2077697468207472756e636174656420746167",
        "c8dc7148d8c1423aa549105dafdf9cad",
    ),
];

/// HMAC-SHA3-384: NIST CSRC examples HMAC_SHA3-384.pdf, samples 1 to 4: (key, text, mac), hex (sample 4's mac is its truncated tag).
pub const HMAC_SHA3_384: &[(&str, &str, &str)] = &[
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f",
        "53616d706c65206d65737361676520666f72206b65796c656e3c626c6f636b6c656e",
        "d588a3c51f3f2d906e8298c1199aa8ff6296218127f6b38a90b6afe2c5617725bc99987f79b22a557b6520db710b7f42",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f6061626364656667",
        "53616d706c65206d65737361676520666f72206b65796c656e3d626c6f636b6c656e",
        "a27d24b592e8c8cbf6d4ce6fc5bf62d8fc98bf2d486640d9eb8099e24047837f5f3bffbe92dcce90b4ed5b1e7e44fa90",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f9091929394959697",
        "53616d706c65206d65737361676520666f72206b65796c656e3e626c6f636b6c656e",
        "e5ae4c739f455279368ebf36d4f5354c95aa184c899d3870e460ebc288ef1f9470053f73f7c6da2a71bcaec38ce7d6ac",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f",
        "53616d706c65206d65737361676520666f72206b65796c656e3c626c6f636b6c656e2c2077697468207472756e636174656420746167",
        "25f4bf53606e91af79d24a4bb1fd6aecd44414a30c8ebb0a",
    ),
];

/// HMAC-SHA3-512: NIST CSRC examples HMAC_SHA3-512.pdf, samples 1 to 4: (key, text, mac), hex (sample 4's mac is its truncated tag).
pub const HMAC_SHA3_512: &[(&str, &str, &str)] = &[
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f",
        "53616d706c65206d65737361676520666f72206b65796c656e3c626c6f636b6c656e",
        "4efd629d6c71bf86162658f29943b1c308ce27cdfa6db0d9c3ce81763f9cbce5f7ebe9868031db1a8f8eb7b6b95e5c5e3f657a8996c86a2f6527e307f0213196",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f4041424344454647",
        "53616d706c65206d65737361676520666f72206b65796c656e3d626c6f636b6c656e",
        "544e257ea2a3e5ea19a590e6a24b724ce6327757723fe2751b75bf007d80f6b360744bf1b7a88ea585f9765b47911976d3191cf83c039f5ffab0d29cc9d9b6da",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f8081828384858687",
        "53616d706c65206d65737361676520666f72206b65796c656e3e626c6f636b6c656e",
        "5f464f5e5b7848e3885e49b2c385f0694985d0e38966242dc4a5fe3fea4b37d46b65ceced5dcf59438dd840bab22269f0ba7febdb9fcf74602a35666b2a32915",
    ),
    (
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f",
        "53616d706c65206d65737361676520666f72206b65796c656e3c626c6f636b6c656e2c2077697468207472756e636174656420746167",
        "7bb06d859257b25ce73ca700df34c5cbef5c898bac91029e0b27975d4e526a08",
    ),
];

/// AES-CMAC: RFC 4493 §4 "Test Vectors" (AES-128): (key, message, tag), hex.
pub const CMAC_RFC4493: &[(&str, &str, &str)] = &[
    ("2b7e151628aed2a6abf7158809cf4f3c", "", "bb1d6929e95937287fa37d129b756746"),
    ("2b7e151628aed2a6abf7158809cf4f3c", "6bc1bee22e409f96e93d7e117393172a", "070a16b46b4d4144f79bdd9dd04a287c"),
    (
        "2b7e151628aed2a6abf7158809cf4f3c",
        "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411",
        "dfa66747de9ae63030ca32611497c827",
    ),
    (
        "2b7e151628aed2a6abf7158809cf4f3c",
        "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
        "51f0bebf7e3b9d92fc49741779363cfe",
    ),
];

/// AES-CMAC: NIST SP 800-38B examples (NIST CSRC AES_CMAC.pdf), AES-128, -192 and -256: (key, message, tag), hex.
pub const CMAC_SP800_38B: &[(&str, &str, &str)] = &[
    ("2b7e151628aed2a6abf7158809cf4f3c", "", "bb1d6929e95937287fa37d129b756746"),
    ("2b7e151628aed2a6abf7158809cf4f3c", "6bc1bee22e409f96e93d7e117393172a", "070a16b46b4d4144f79bdd9dd04a287c"),
    (
        "2b7e151628aed2a6abf7158809cf4f3c",
        "6bc1bee22e409f96e93d7e117393172aae2d8a57",
        "7d85449ea6ea19c823a7bf78837dfade",
    ),
    (
        "2b7e151628aed2a6abf7158809cf4f3c",
        "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
        "51f0bebf7e3b9d92fc49741779363cfe",
    ),
    ("8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b", "", "d17ddf46adaacde531cac483de7a9367"),
    (
        "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b",
        "6bc1bee22e409f96e93d7e117393172a",
        "9e99a7bf31e710900662f65e617c5184",
    ),
    (
        "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b",
        "6bc1bee22e409f96e93d7e117393172aae2d8a57",
        "3d75c194ed96070444a9fa7ec740ecf8",
    ),
    (
        "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b",
        "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
        "a1d5df0eed790f794d77589659f39a11",
    ),
    ("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", "", "028962f61b7bf89efc6b551f4667d983"),
    (
        "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
        "6bc1bee22e409f96e93d7e117393172a",
        "28a7023f452e8f82bd4bf28d8c37c35c",
    ),
    (
        "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
        "6bc1bee22e409f96e93d7e117393172aae2d8a57",
        "156727dc0878944a023c1fe03bad6d93",
    ),
    (
        "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
        "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
        "e1992190549f6ed5696a2c056c315410",
    ),
];

/// AES-GMAC: NIST CAVP gcmtestvectors.zip, gcmEncryptExtIV128/192/256.rsp, records with IVlen = 96, PTlen = 0 and
/// Taglen = 128 (Count 0 of each AADlen group): (key, IV, AAD, tag), hex.
pub const GMAC_CAVP: &[(&str, &str, &str, &str)] = &[
    (
        "77be63708971c4e240d1cb79e8d77feb",
        "e0e00f19fed7ba0136a797f3",
        "7a43ec1d9c0a5a78a0b16533a6213cab",
        "209fcc8d3675ed938e9c7166709dd946",
    ),
    (
        "2fb45e5b8f993a2bfebc4b15b533e0b4",
        "5b05755f984d2b90f94b8027",
        "e85491b2202caf1d7dce03b97e09331c32473941",
        "c75b7832b2a2d9bd827412b6ef5769db",
    ),
    (
        "99e3e8793e686e571d8285c564f75e2b",
        "c2dd0ab868da6aa8ad9c0d23",
        "b668e42d4e444ca8b23cfdd95a9fedd5178aa521144890b093733cf5cf22526c5917ee476541809ac6867a8c399309fc",
        "3f4fba100eaf1f34b0baadaae9995d85",
    ),
    (
        "20b5b6b854e187b058a84d57bc1538b6",
        "94c1935afc061cbf254b936f",
        "ca418e71dbf810038174eaa3719b3fcb80531c7110ad9192d105eeaafa15b819ac005668752b344ed1b22faf77048baf03dbddb3b47d6b00e95c4f005e0cc9b7627ccafd3f21b3312aa8d91d3fa0893fe5bff7d44ca46f23afe0",
        "b37286ebaf4a54e0ffc2a1deafc9f6db",
    ),
    (
        "41c5da8667ef725220ffe39ae0ac590ac9fca729ab60ada0",
        "05ad13a5e2c2ab667e1a6fbc",
        "8b5c124bef6e2f0fe4d8c95cd5fa4cf1",
        "204bdb1bd62154bf08922aaa54eed705",
    ),
    (
        "093ef7551ebbff8eb0c0a8a4a62b198f0c2e838de10eeeee",
        "e656e93930ed5210ba3f0322",
        "3da22dacfd11b21b0a713157f60aec0cd22f1add",
        "1b2d2764573e20ae640bf29d48e5fe05",
    ),
    (
        "a83ac82554d5c3475d03514a9421c409ccad9bc44a5f8307",
        "38aa26f7b68dc674cae90b84",
        "0397a714939f55c18da013271348bd231e14d07f397ca0db20d3a77c42f3f41c25c64fd93bd3bd9fcd355a0bde4f1961",
        "e48b36dc683f32dbae3b13c3adb1b789",
    ),
    (
        "c25d347ffb5b7ba079be2279a0a7f220f19c74bb9c5a15b6",
        "b35f142182fea65c642368ed",
        "1967a0bd80cf2c9c58e441e12cba788f9c072177e1ce02f30d58ae981ab37eac452c0d9f1c5f3485d7b16ae09366821d23d44479d52ccc4acd8fa6f5b9013845c629f69c612c9cbbcdca3bdf43855fa7c71bff458a7d4c019ad9",
        "f5a0d64924aeab15a636c7ce4db52243",
    ),
    (
        "78dc4e0aaf52d935c3c01eea57428f00ca1fd475f5da86a49c8dd73d68c8e223",
        "d79cf22d504cc793c3fb6c8a",
        "b96baa8c1c75a671bfb2d08d06be5f36",
        "3e5d486aa2e30b22e040b85723a06e76",
    ),
    (
        "886cff5f3e6b8d0e1ad0a38fcdb26de97e8acbe79f6bed66959a598fa5047d65",
        "3a8efa1cd74bbab5448f9945",
        "519fee519d25c7a304d6c6aa1897ee1eb8c59655",
        "f6d47505ec96c98a42dc3ae719877b87",
    ),
    (
        "f4069bb739d07d0cafdcbc609ca01597f985c43db63bbaaa0debbb04d384e49c",
        "d25ff30fdc3d464fe173e805",
        "3e1449c4837f0892f9d55127c75c4b25d69be334baf5f19394d2d8bb460cbf2120e14736d0f634aa792feca20e455f11",
        "805ec2931c2181e5bfb74fa0a975f0cf",
    ),
    (
        "03ccb7dbc7b8425465c2c3fc39ed0593929ffd02a45ff583bd89b79c6f646fe9",
        "fd119985533bd5520b301d12",
        "98e68c10bf4b5ae62d434928fc6405147c6301417303ef3a703dcfd2c0c339a4d0a89bd29fe61fecf1066ab06d7a5c31a48ffbfed22f749b17e9bd0dc1c6f8fbd6fd4587184db964d5456132106d782338c3f117ec05229b0899",
        "cf54e7141349b66f248154427810c87a",
    ),
];

/// CSHAKE: NIST CSRC examples cSHAKE_samples.pdf, samples 1 to 4: (security strength, key (KMAC), data, output bits, N, S, output), hex
/// but N and S, which the document gives as character strings ("(null)" is empty).
pub const CSHAKE_SAMPLES: &[(u32, &str, &str, u32, &str, &str, &str)] = &[
    (
        128,
        "",
        "00010203",
        256,
        "",
        "Email Signature",
        "c1c36925b6409a04f1b504fcbca9d82b4017277cb5ed2b2065fc1d3814d5aaf5",
    ),
    (
        128,
        "",
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7",
        256,
        "",
        "Email Signature",
        "c5221d50e4f822d96a2e8881a961420f294b7b24fe3d2094baed2c6524cc166b",
    ),
    (
        256,
        "",
        "00010203",
        512,
        "",
        "Email Signature",
        "d008828e2b80ac9d2218ffee1d070c48b8e4c87bff32c9699d5b6896eee0edd164020e2be0560858d9c00c037e34a96937c561a74c412bb4c746469527281c8c",
    ),
    (
        256,
        "",
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7",
        512,
        "",
        "Email Signature",
        "07dc27b11e51fbac75bc7b3c1d983e8b4b85fb1defaf218912ac86430273091727f42b17ed1df63e8ec118f04b23633c1dfb1574c8fb55cb45da8e25afb092bb",
    ),
];

/// KMAC: NIST CSRC examples KMAC_samples.pdf, samples 1 to 6: (security strength, key (KMAC), data, output bits, N, S, output), hex
/// but N and S, which the document gives as character strings ("(null)" is empty).
pub const KMAC_SAMPLES: &[(u32, &str, &str, u32, &str, &str, &str)] = &[
    (
        128,
        "404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f",
        "00010203",
        256,
        "",
        "",
        "e5780b0d3ea6f7d3a429c5706aa43a00fadbd7d49628839e3187243f456ee14e",
    ),
    (
        128,
        "404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f",
        "00010203",
        256,
        "",
        "My Tagged Application",
        "3b1fba963cd8b0b59e8c1a6d71888b7143651af8ba0a7070c0979e2811324aa5",
    ),
    (
        128,
        "404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f",
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7",
        256,
        "",
        "My Tagged Application",
        "1f5b4e6cca02209e0dcb5ca635b89a15e271ecc760071dfd805faa38f9729230",
    ),
    (
        256,
        "404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f",
        "00010203",
        512,
        "",
        "My Tagged Application",
        "20c570c31346f703c9ac36c61c03cb64c3970d0cfc787e9b79599d273a68d2f7f69d4cc3de9d104a351689f27cf6f5951f0103f33f4f24871024d9c27773a8dd",
    ),
    (
        256,
        "404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f",
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7",
        512,
        "",
        "",
        "75358cf39e41494e949707927cee0af20a3ff553904c86b08f21cc414bcfd691589d27cf5e15369cbbff8b9a4c2eb17800855d0235ff635da82533ec6b759b69",
    ),
    (
        256,
        "404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f",
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7",
        512,
        "",
        "My Tagged Application",
        "b58618f71f92e1d56c1b8c55ddd7cd188b97b4ca4d99831eb2699a837da2e4d970fbacfde50033aea585f1a2708510c32d07880801bd182898fe476876fc8965",
    ),
];

/// PBKDF2-HMAC-SHA1: RFC 6070 section 2, every case (`\0` a NUL octet).
pub const PBKDF2_RFC6070: &[(&str, &str, u32, usize, &str)] = &[
    ("password", "salt", 1, 20, "0c60c80f961f0e71f3a9b524af6012062fe037a6"),
    ("password", "salt", 2, 20, "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957"),
    ("password", "salt", 4096, 20, "4b007901b765489abead49d926f721d065a429c1"),
    ("password", "salt", 16777216, 20, "eefe3d61cd4da4e4e9945b3d6ba2158c2634e984"),
    (
        "passwordPASSWORDpassword",
        "saltSALTsaltSALTsaltSALTsaltSALTsalt",
        4096,
        25,
        "3d2eec4fe41c849b80c8d83662c0e44a8b291a964cf2f07038",
    ),
    ("pass\0word", "sa\0lt", 4096, 16, "56fa6aa75548099dcc37d7f03425e0c3"),
];

/// PBKDF2-HMAC-SHA256: RFC 7914 section 11, both cases.
pub const PBKDF2_RFC7914: &[(&str, &str, u32, usize, &str)] = &[
    (
        "passwd",
        "salt",
        1,
        64,
        "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783",
    ),
    (
        "Password",
        "NaCl",
        80000,
        64,
        "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56a1d425a1225833549adb841b51c9b3176a272bdebba1d078478f62b397f33c8d",
    ),
];

/// HKDF: RFC 5869 Appendix A, test cases 1 to 7: (hash, IKM, salt, info,
/// L, PRK, OKM); an empty salt is "not provided" (HashLen zero octets).
pub const HKDF_RFC5869: &[(&str, &str, &str, &str, usize, &str, &str)] = &[
    (
        "SHA-256",
        "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
        "000102030405060708090a0b0c",
        "f0f1f2f3f4f5f6f7f8f9",
        42,
        "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5",
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865",
    ),
    (
        "SHA-256",
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f",
        "606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeaf",
        "b0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfeff",
        82,
        "06a6b88c5853361a06104c9ceb35b45cef760014904671014a193f40c15fc244",
        "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71cc30c58179ec3e87c14c01d5c1f3434f1d87",
    ),
    (
        "SHA-256",
        "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
        "",
        "",
        42,
        "19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04",
        "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8",
    ),
    (
        "SHA-1",
        "0b0b0b0b0b0b0b0b0b0b0b",
        "000102030405060708090a0b0c",
        "f0f1f2f3f4f5f6f7f8f9",
        42,
        "9b6c18c432a7bf8f0e71c8eb88f4b30baa2ba243",
        "085a01ea1b10f36933068b56efa5ad81a4f14b822f5b091568a9cdd4f155fda2c22e422478d305f3f896",
    ),
    (
        "SHA-1",
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f",
        "606162636465666768696a6b6c6d6e6f707172737475767778797a7b7c7d7e7f808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9fa0a1a2a3a4a5a6a7a8a9aaabacadaeaf",
        "b0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0c1c2c3c4c5c6c7c8c9cacbcccdcecfd0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5e6e7e8e9eaebecedeeeff0f1f2f3f4f5f6f7f8f9fafbfcfdfeff",
        82,
        "8adae09a2a307059478d309b26c4115a224cfaf6",
        "0bd770a74d1160f7c9f12cd5912a06ebff6adcae899d92191fe4305673ba2ffe8fa3f1a4e5ad79f3f334b3b202b2173c486ea37ce3d397ed034c7f9dfeb15c5e927336d0441f4c4300e2cff0d0900b52d3b4",
    ),
    (
        "SHA-1",
        "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
        "",
        "",
        42,
        "da8c8a73c7fa77288ec6f5e7c297786aa0d32d01",
        "0ac1af7002b3d761d1e55298da9d0506b9ae52057220a306e07b6b87e8df21d0ea00033de03984d34918",
    ),
    (
        "SHA-1",
        "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c",
        "",
        "",
        42,
        "2adccada18779e7c2077ad2eb19d3f3e731385dd",
        "2c91117204d745f3500d636a62f64f0ab3bae548aa53d423b0d1f27ebba6f5e5673a081d70cce7acfc48",
    ),
];

/// SP 800-108 counter mode: NIST CAVP `KDFCTR_gen.rsp` (CounterMode.zip),
/// `CTRLOCATION=BEFORE_FIXED`, `RLEN=32_BITS`, the first 8 records of each
/// PRF: (PRF, L bits, KI, FixedInputData, KO).
pub const KBKDF_CTR_CAVP: &[(&str, u32, &str, &str, &str)] = &[
    (
        "HMAC_SHA1",
        128,
        "f7591733c856593565130975351954d0155abf3c",
        "8e347ef55d5f5e99eab6de706b51de7ce004f3882889e259ff4e5cff102167a5a4bd711578d4ce17dd9abe56e51c1f2df950e2fc812ec1b217ca08d6",
        "34fe44b0d8c41b93f5fa64fb96f00e5b",
    ),
    (
        "HMAC_SHA1",
        128,
        "47ea5d00826f111bfa468e899b0ca3fda7c8336d",
        "dbed14156e1826aa1d4d66469c64a32571701131b27a8c595e8c0595665478fcf1b95c76ae997de6184c919f4b810d588548508cd4c457a541260725",
        "7de374b5ef7240fd425b7cf7c54c29f4",
    ),
    (
        "HMAC_SHA1",
        128,
        "3b16654e2e89ff4acc57a6c5c8af8064807804a6",
        "05e16ed1b560c4c9c43267f12ee454dafc0161bedce1a7d371ec17426d081efe54af8c2f2566d4eea38aabab91fb98fdbe16ccb6b114d677bcb00c66",
        "1d29a3d2499e9473dc62544d830ba773",
    ),
    (
        "HMAC_SHA1",
        128,
        "57e9fd6e0c54c90065593b44482342f2ea72c128",
        "bbbbefd47c997609c4522f64bc94a028a5c55c471181c74fef5a539ba3be77674b4eed9bb5ea0995b162027164e38dc63ceeb0ce6f5e7730ebe3471a",
        "9691f99b94f20f9c548276de4eaf0665",
    ),
    (
        "HMAC_SHA1",
        128,
        "f7ca5241794b7e6bb242414431b04c704f00e018",
        "124690ebfad3486989a0ae06a080208273b0a23fd5b706b4084a059ac769e7668e6c7a652e155b5ebc4a8325d70c25c73805346fd269faec8937483b",
        "81369f6d72726be58be6429deed8a4cb",
    ),
    (
        "HMAC_SHA1",
        128,
        "b279f2098a21f15d34b2edd452acec93985751e3",
        "96a4caa2244b55d65448c1b701d3a1a6b6ff7ddde45777d04b84944035e4a6c37b156b8d504c8b039f68e78eb98d2e1ae7bd9a137e3576206883e427",
        "4f9443ce7c76b8b7752acb18b2f9b060",
    ),
    (
        "HMAC_SHA1",
        128,
        "5a720d9e92e76e47d7a63b94bdcce70a1e2e45ad",
        "eb7be6f431c40c9e9a4ac3b2d511d7bbdb9b0e42ab6988a28d2333263eb86587fde8d7e5f733e204627aaec5ce5c7a83603612341b706c0f6b1ea95f",
        "8164b4521bc9f09b8f4663762cf55b7e",
    ),
    (
        "HMAC_SHA1",
        128,
        "433b7e6742bbd8040f7baaa7882eb3bd9e9408b8",
        "67e84acbdc0cbca9c176a11ce6af5f849aa17ecf97349def6b69f79c149fa4094630dafc76bc69a66f1c68eb249c1de2674a681ac0e2522bf5e760c2",
        "84d2c95eeeed9ae098800f337316e2a5",
    ),
    (
        "HMAC_SHA256",
        128,
        "dd1d91b7d90b2bd3138533ce92b272fbf8a369316aefe242e659cc0ae238afe0",
        "01322b96b30acd197979444e468e1c5c6859bf1b1cf951b7e725303e237e46b864a145fab25e517b08f8683d0315bb2911d80a0e8aba17f3b413faac",
        "10621342bfb0fd40046c0e29f2cfdbf0",
    ),
    (
        "HMAC_SHA256",
        128,
        "32c4003872a146194023eac1bda74ddf2b66977dad8a554b974ca2a62f7e4f43",
        "33d8cf6d0c759fb622d867ea8cf1285de4020af81cc287addf38cc2da4643e6db3b215ad3e33bfc47877c3620e336887c3c9ad4a1c6c0476b0f90a33",
        "f593af0e1a492a7b904a2662897fa1c1",
    ),
    (
        "HMAC_SHA256",
        128,
        "3c87e9cc98579b2749ff92c8b823a2ad6b367ac26622e7b5b80a2ce6f450e361",
        "777d66a24c2d3cc3299ca0718f4f6dcd1161ecbef6eb3c71f0bc145b4e765a6eece807a74ca7a698d55b2eb0d30d8d3e5cd71fd2a02b5608274c95c3",
        "ea6425f03803f2f06c42d8ba11ce4ee9",
    ),
    (
        "HMAC_SHA256",
        128,
        "de1f4abfe78c4dd6f02331c057efa939ae2db1f1e7e7c650e07537d259b1ea72",
        "4c1f00198d76f3630d3260f56d94f52507394f4a98cdc2937d4abaa76ebb3fd409a8769df074dc002917ef818a4852cf004f0225efc4663211a08c5d",
        "74182ae81ee88c6a1634ff4991beb9ee",
    ),
    (
        "HMAC_SHA256",
        128,
        "8c299beeaea05f445d59f5c354dbd0c8b4cd009f197a35369fb3b8612b75026b",
        "1a73fce114cb427dfaa6a699ab2751bf7136fa03d238da492d9a036143148334294d0bdbe4852c8ff37706bb27d722ddf909bc8bef91ac72e1841cad",
        "16614f3e848515cbe526fd2b1b5a0bc3",
    ),
    (
        "HMAC_SHA256",
        128,
        "fa1f4c6ca4268480527b37cc1635b69d4a07118f720c60bd13cedc867dfc2754",
        "464516d6f8bb6589928849b984bea6dc3a45a3e3cbe9b27a95e94801c718901764d78910e72e5fe69860e76e8f2bbba9298676e8a86b3d63563b45a2",
        "67507b8fbc813d2387f69bc4d3bda44a",
    ),
    (
        "HMAC_SHA256",
        128,
        "ab12ca4709ca38350caf5602eee5218ec950353d19e65de9efc4dc2d19fe3017",
        "a8da5b25e4f292c149c88f9203c5370822193cdac135fbcd6b03f42300b8c372f68520dd3b525c79aa25f250b786e6de7f5d73b5fb46c987671c7f76",
        "a7f44187d4ebe759b9a37e484a844e2b",
    ),
    (
        "HMAC_SHA256",
        128,
        "12a9c4b3921b4ec2754e1cf093a38a98702acf0b8eb30f4bf654b8e3a10d3990",
        "c5170e6e67ccefebe8415ee2fb6429df37d6c2ee8fbdd6b970c3a98d486e8718c2202f7fc09fe438d53dfdaeeb0874ef0fd7b4dfa209cc9c5c512baa",
        "9d1a3121760b17ea787e0f64c90bf109",
    ),
    (
        "HMAC_SHA384",
        128,
        "216ed044769c4c3908188ece61601af8819c30f501d12995df608e06f5e0e607ab54f542ee2da41906dfdb4971f20f9d",
        "638e9506a2c7be69ea346b84629a010c0e225b7548f508162c89f29c1ddbfd70472c2b58e7dc8aa6a5b06602f1c8ed4948cda79c62708218e26ac0e2",
        "d4b144bb40c7cabed13963d7d4318e72",
    ),
    (
        "HMAC_SHA384",
        128,
        "912141f04e2bcf79fe4bafe46f44dc9082ca39dcf964d9409c486139787467eac87095a8f2e2561c19d418ee6f3d836b",
        "cba728c3cb42f62b9fde6598c8628e0f88f7639fd605b39d81296a0749f27c8b75830686deab949de1bbd0062e46524b1f30746c1cba02508fb4c29f",
        "158b313c6d28b03b288ae2154eab2140",
    ),
    (
        "HMAC_SHA384",
        128,
        "43c80426677180bc073d093a809436e16d56082647ce17948765d560b6ccf0442129eb55341370768197badc754b095d",
        "fd71974c9f2d40c04d62b73aedb6a380ab65e84712e7c7dc3c109ae30311f3ede77c7ece413dd5769fd74cbccb020c92f7b87c376205ff9490b689c3",
        "e241e2c538fd0293de1d5f6e7cd56c7c",
    ),
    (
        "HMAC_SHA384",
        128,
        "06f29a5d684a2eeb623532484a691ad85040d987248dc82c51d9b0b7e7be51847e9076e26fa7d33be6856207fe4ce035",
        "56faffd4911601c217725fd816fe0c1a1fbd8f1553f20d8101422fc72058cab9c2e63a6266a726075cc31edc0a327fa4449b5ec981a86d9141932ab9",
        "a2df03f0212038cb83ba468e9e05a502",
    ),
    (
        "HMAC_SHA384",
        128,
        "fcf5db9ab3214fd36d9fb4247ab2a6f58862f1387917e585fa656fe0a19847b3c111fbee5a868092f224c79658ebdb52",
        "c792fc8b32a86c94212b5c845fc78a9a66d94ef98378e4d800b369f543f0a077fde0b6b109efb4c6bacfa1502249ddc1e39c7c56dfbe3b285d8e1970",
        "b75b0c95ae60eacf7ed7b6a216c0a395",
    ),
    (
        "HMAC_SHA384",
        128,
        "4179a34cac89de053cc0e1557d41ba96c2aea4e35a0d304dfe2d4591dfd5deedce94ffc7ba6aba8b17dcda0e9cf8c420",
        "3bfab95f22fc446e0e3682ee197f34db085ff24088fb6a26299878a309eae112ee32bf4882e218ad0a618b3062d685707e1261c15d62d14c5ce958d0",
        "49a25905c12ef9fece58c0a2861078c6",
    ),
    (
        "HMAC_SHA384",
        128,
        "816e498680e5cc39b8264709b508af653a50b927fcbdceff2ebe62ba3a25b79950268d3114ac49168c57c419fd77dc50",
        "40486cb22cacddde870b727de81e11667ef92cb4f920ce7f2f80a0ef29add016142ce2694e866e1d631b5c1c13ba1e3fd0ddc9a16447c20186fac13b",
        "79a867c0333d346f0df8ea2c6d4cb14b",
    ),
    (
        "HMAC_SHA384",
        128,
        "6cfc570a4adcebccb8651c6db504e765364079ef34315c783546605ac48cc2aa933c6f10e824acc3c7338a09c01e1a30",
        "d5f8ee6de37e3d1a54c370bc2a80c88749a546857c60c6ee6df22f4f166be188bd2999870fa5fcc1d7cc455828f3446e6a450a14a667e715d3c16622",
        "7cf844677f8970285ad148e9904ab137",
    ),
    (
        "HMAC_SHA512",
        128,
        "dd5dbd45593ee2ac139748e7645b450f223d2ff297b73fd71cbcebe71d41653c950b88500de5322d99ef18dfdd30428294c4b3094f4c954334e593bd982ec614",
        "b50b0c963c6b3034b8cf19cd3f5c4ebe4f4985af0c03e575db62e6fdf1ecfe4f28b95d7ce16df85843246e1557ce95bb26cc9a21974bbd2eb69e8355",
        "e5993bf9bd2aa1c45746042e12598155",
    ),
    (
        "HMAC_SHA512",
        128,
        "6024bdc82440473baf798653bcb846f8503d73b6edf5cebc116374538b6256ac8a8ad5fa8c7fad7b3f089933b9c7326d6b80572635c9f5f6b38643971d075b9f",
        "1472a96bc81881767f6154b2bb79f4da8578d447ac495d7ede31454834be3d643034b2e16034ba877a846e6e6e22b284b6d894395f33b4bea5f1cd7b",
        "acbd761e976576b189696d26e745a680",
    ),
    (
        "HMAC_SHA512",
        128,
        "6c7d94622a2d1c4394768a39cc340c6887e06c4a88d57aa7822f0f2b3fac0192e851f7dd39cbefe6ccd70992e27edea4729b215ca2dacb05373a411600233cca",
        "52d1ee8b4c0aec771e236e86928b4e943cec53401848b8a353fb2dc0c74d9cff74e8086ef5542e3f210209ff614d1fd3177b5df4dbf89978d1abdbaa",
        "f3048aeae11b116a234659d40711267d",
    ),
    (
        "HMAC_SHA512",
        128,
        "e0630545ebdc440f373d194fc6c4629a62aef028db52a3fadcd32da24c2ff79106d349afd8500d6b4ffbfe2a9d59803fb90f25b60fd029c3b67c21dc070d852f",
        "1821cb3b1cde82beb76e55cac866e3bbf7eb541e0aa66c3dfbe509ea7870670745acd5451d775464aed2d66e5cc4360c6b7b75b35a3820cec217a086",
        "90fbfa27119450acc8e6d74b03b05558",
    ),
    (
        "HMAC_SHA512",
        128,
        "7b3088f0fe86a0c71cc02660e3ab04d3789500ab9551dd59f030847dda0e14dda8d6a2051379d0f591269c3dff303cbfa08424f421913b3bf9c3c076012ad8fc",
        "8524fd3e73eb9476513e31005d29dfe6927d877b74734edd8c2b886ffd3f053000d28344ee9fd9340b448c29fb1725657b314db93c639f98d756cd9d",
        "5122a61add589993111739f4643ee406",
    ),
    (
        "HMAC_SHA512",
        128,
        "f4ee35d1575d273ce42a66d6a6e521e87fad64bf81c99f5773b60c0a9fe2d4d97c52e6e0c1775b4ef7e41e92a1bd32eabf3fbadb93f6a0b3e7324b7da043d6c9",
        "92364f044e0d64a8fb4c53cb1b73a665aaf66ffc9ddf4152ae9da35b470256b00b50234e26c3149f1c380dd93e75accaccd167e1d60a8a06d31bb2e8",
        "e2b4cb180ab6730bb0c16178b20548b6",
    ),
    (
        "HMAC_SHA512",
        128,
        "db3db876166713a7052a9954f2d37ef35e446368cf84ce5c315b4f59ac00d0d9eb22b119d040bab5f25f224a24d94901015a2223856203dad2260164ece61935",
        "77d5afc143648a249b17af10d688188a780542db7f2e3d4265d16e4fc94cdab158c5afb9c70af2d1668a008aad4ada64a9dbfa97b439002e4bd3dbf6",
        "b01c96baf28ca5841cb6e4e0cae30d59",
    ),
    (
        "HMAC_SHA512",
        128,
        "7c977b74cdf87721a37c6f5e9d7c91d1e11744514d51a68d12d1837d26b79611e86a05a4685dbee8eb0b30962b19b96f373f5abe92ff0235a4ae7c35380794a5",
        "8da372e4d534416d9c4fecf9d22dc576f889bc6f27453ca75458ccd8f88a8600ba03d4d19480d2ef899dc72df0732fcee8ed997fea4f2d526bec44f3",
        "b22db6ac3a88aa1aa093c0fe55e2639f",
    ),
    (
        "CMAC_AES128",
        128,
        "c10b152e8c97b77e18704e0f0bd38305",
        "98cd4cbbbebe15d17dc86e6dbad800a2dcbd64f7c7ad0e78e9cf94ffdba89d03e97eadf6c4f7b806caf52aa38f09d0eb71d71f497bcc6906b48d36c4",
        "26faf61908ad9ee881b8305c221db53f",
    ),
    (
        "CMAC_AES128",
        128,
        "e8d17992e2d4ae357ea4aed0b2b0999d",
        "99cc1e086cc9ff55e017f42b824f3b4e624e8398ea6d9e2ae680679058471a34c375cd2c3c30624b147750ee9aac3e3646c6231e5792575d3ffabe2f",
        "0afb1efa155325a3fdd3e91262c0832a",
    ),
    (
        "CMAC_AES128",
        128,
        "c4ad9d487d1210f11e550c7142a81e3b",
        "996b015638d704d416bf529e8df1937294ed8d06f5ce9cb416905663a8958344da04d311e41ed48077551b69b7234482fd8e8d2263241c60558194a2",
        "35124976f21c6de9d1c10ac256b9ca0b",
    ),
    (
        "CMAC_AES128",
        128,
        "fe13cad92acd1542f2ef7aa1d060f733",
        "5b7a0b35db1006534ec2f8887057b8c7b324871604a34ec7087d160ddc0b4de71239db8d31d91c5189d4f002acb6b3b6f3c684fefb6ef12f6c8f6721",
        "38d3bea39ff76c1c9a9ac0fe0b3ac08b",
    ),
    (
        "CMAC_AES128",
        128,
        "6ed6eeb3c4cfe164d5b6136fdd54f2f2",
        "8fbd9f23dc387c6c2b1cdadc5ec3d5ebed440aed73f76216796c0e8a63416a1013561b61db1f47130162c828d90f9b456ba98d1ac0ad605ace97c8be",
        "067c45331aeb703685eea4accbde0c04",
    ),
    (
        "CMAC_AES128",
        128,
        "6ee0468cd5944e2a80efe000f4a54e4a",
        "457550cabc3802cccbf3bcd5cea5d274eb46396ac5f3f274fd7a07e0a789c0a1663445f054ffe744cc092077a1ba1a5a49b3744cb2208e9cb37318d9",
        "5570052e5a6072b0bb4243733c2b7317",
    ),
    (
        "CMAC_AES128",
        128,
        "bb8f61b29c6c4dca6543dd860a8f1df7",
        "9465bd0611793d40e77ef8c3a26eaa4dfeb52f1b22c252a57a25e37a01ccd555774c7341484a747395d551cfea1de8ac7e8959ab9dc343869a8d8469",
        "45a98a0a7161567f8fa219bfef412ab7",
    ),
    (
        "CMAC_AES128",
        128,
        "097911547a8baf410bab0803b92bfb66",
        "f50f12a768dc54514f13974136964801744f5c9873fadd62248fd3089b7f800b101948b02cdd55f5dc8788343658c3963141a99d64f399e210bbd219",
        "fbb90e031afa4467d6b007b32352a071",
    ),
    (
        "CMAC_AES192",
        128,
        "f4267280cb8667c2cf82bb37f389da6391f58cc74deba0cc",
        "34abbc9f7b12622309a827de5abfdd51fb5bb824838fcde88ca7bc5f3953abdcb445147f13e809e294f75e6d4e3f13b66e47f2dfc881ed392e3a1bf6",
        "2d1b4b5694b6741b2ed9c02c05474225",
    ),
    (
        "CMAC_AES192",
        128,
        "186585f5cd6174e4969a3c7b0fb8eb070b87f1634a2ffb75",
        "4593adcf4bccf3fd6dde143ee533ef12ed6cb8883df20d98806dd8b4c45db81231ff1a3b63ff559d7f3c233eeb87a283f8bfe46e9eb7bd55c6730a2a",
        "d661daf98d543dbd2b84abfeb5a12188",
    ),
    (
        "CMAC_AES192",
        128,
        "353b27f52a947ef83516f63270c30a39a59d407bc6844de9",
        "95e0f835202440432a995101fb3632ab72abf8258d5e99331378f00eb5effe01c841bba760e47e47574cff1eed2dec10de522c32fa0c72e84dcf54b7",
        "40f5861135b585084d43003630217fd5",
    ),
    (
        "CMAC_AES192",
        128,
        "124661e221100bfb1757396caeb566e251f53dc7ecd48864",
        "70674027d8b8ed39b58b347a231bd77d6bae3cb9538a56664d2264f297e490befef0a3419fb32888058470d9ad1d6206d512d1cf7603db8ed80b073b",
        "d09e2091cd35eaaf42083e6cb4ef1976",
    ),
    (
        "CMAC_AES192",
        128,
        "f337b81c2dd6e82db3e6a0b78152196c6b36843f490d488c",
        "2405acba62b02851a074ba0ec40fedefe4144b92047429bdba4ddff94f981370dd35a011cf562d928a22a6771b070d0ed68927cdde213308cf0c412b",
        "d270271ed6c295f929db49c47b2454eb",
    ),
    (
        "CMAC_AES192",
        128,
        "031e34421b9c12fe13d80f41bdb082a0ccf8e7492bce3684",
        "80bc4914f76dff42dcec8869d717ffc60023a3c83bf111f00aff6429a39632691ae533ec1409486c557ed7a1409aca94d61e0a87fd947a291d8fff54",
        "cce3b7369cf3672a9f3d78bc9075371f",
    ),
    (
        "CMAC_AES192",
        128,
        "94c72df2390c70edc01ab47ae2943a0287263149307329d7",
        "0ba2efa9ab5f7c594bd115518727c54b247581b11ae9141c89e9554e1a7f1428fbee19ce24378eb830d182bc8649b6ced8c41137cacbae911a068978",
        "fcd3a270bbd64163fd53cbec8a7b7cb7",
    ),
    (
        "CMAC_AES192",
        128,
        "370b3aa730be3704d627e2d3937c7501d753e61ba75a7830",
        "d5bd68905999abc1209a0d5e11bec27e8478271b51073d401449fd73b2406a8e25309a93516a088dab2cf68054a975b662bcf80d39bea1417af8499e",
        "5804925067b079dfc30f28d85784a892",
    ),
    (
        "CMAC_AES256",
        128,
        "d0b1b3b70b2393c48ca05159e7e28cbeadea93f28a7cdae964e5136070c45d5c",
        "dd2f151a3f173492a6fbbb602189d51ddf8ef79fc8e96b8fcbe6dabe73a35b48104f9dff2d63d48786d2b3af177091d646a9efae005bdfacb61a1214",
        "8c449fb474d1c1d4d2a33827103b656a",
    ),
    (
        "CMAC_AES256",
        128,
        "ec9bf202ca734acacb4c880ab3fab2a11a27ec877c66842f16f7cf5e611b55d8",
        "29bba1516d9d58ca3b88c9e01f88e02aa04fa62f6e0314393e89e41dc8a85c91faf8d4344f550d4be9c7ca7ac736e908a257ecc77352cf8726314322",
        "1aa9c924cd2eba50e5b5aad7fb27a0f8",
    ),
    (
        "CMAC_AES256",
        128,
        "c27c7fa61435660873342571fff48be78c5e0c059c34c10d51352fb8dbd83078",
        "75c8ab290ea5507bf5ca75dd098e0b9d156aa1efbdf964d3bcf9fe09946318f9103d93197e3d6879fc2848c3f262509b9d0ae97bcbfd8420788b5e1a",
        "06cef2b5fc4507e836b8a0e73b89f0bd",
    ),
    (
        "CMAC_AES256",
        128,
        "581f402235774ead143faa69a816dc6e6d436245610fdf4498bbf6db5144407e",
        "549dda4dca35761202164bc18857e4d8e493547c8c1d30b62f92a849f5fa93b8e4f61af584623e4a2e313575129bfe3b6072e2fa5b68d02533c67532",
        "5b1b4a1056345f7dc42ab43018b9a487",
    ),
    (
        "CMAC_AES256",
        128,
        "c78b40c86a657009e11484c6d3ffdcecf1da3ab96838198c774b3e311b44dceb",
        "44a7b4390c0aff9674be6d3fc372e415faf5ab34b6a262cf066f1bdfe204986a24185252fb60c56fe204a5af76b5b41a77e280000d3d0b1d448f648b",
        "26bcf41fef27902f800f6fa99c3c89cc",
    ),
    (
        "CMAC_AES256",
        128,
        "9c001f9819980cb68f48280c12819c9feb5f8713e8acbe51776a50c025538c59",
        "ff311ad2e2db6e2e7a93f8f5122e3573cc2c3c948e70827ec051f3d359f6e1fbd71aae27144cea5662014d353ce33d56e5757d628cb7864fa3d9ca1f",
        "32e41464d69e8081bd30bce4612911af",
    ),
    (
        "CMAC_AES256",
        128,
        "4111952a4e917d8846f7dd7621aec6f70e4690e7f4fa36718f3c3c947103005d",
        "7978b93b2b05ffb65d1213f268d5a1d7494392d86647bdd2865e6e14fbad49b4f8150eb0575dbb37a6334e2f193afa866117ba5cacddb42220c88897",
        "4fb9f87e82ee3f288c3061e2d420acbe",
    ),
    (
        "CMAC_AES256",
        128,
        "5567d5d1f74ba234d36b1c105c387dee55eff876979e037dffeda8219fb4f28f",
        "f26e591668e012646602492199eef2963bab6c09993f0dd64f4c696bc601d607c4a4434705fa617ce64d07f1e1c34ea644bfc742690cbf25be9fa870",
        "01b189da9047027ece68983ceefefe1a",
    ),
];

/// TLS PRFs: NIST CAVP SP 800-135 `tls.rsp` (tls.zip), the first 4 records
/// of each section: (section, pre_master_secret, serverHello_random,
/// clientHello_random, server_random, client_random, master_secret,
/// key_block).
pub const TLS_CAVP: &[(&str, &str, &str, &str, &str, &str, &str, &str)] = &[
    (
        "TLS 1.0/1.1",
        "bded7fa5c1699c010be23dd06ada3a48349f21e5f86263d512c0c5cc379f0e780ec55d9844b2f1db02a96453513568d0",
        "135e4d557fdf3aa6406d82975d5c606a9734c9334b42136e96990fbd5358cdb2",
        "e5acaf549cd25c22d964c0d930fa4b5261d2507fad84c33715b7b9a864020693",
        "67267e650eb32444119d222a368c191af3082888dc35afe8368e638c828874be",
        "d58a7b1cd4fedaa232159df652ce188f9d997e061b9bf48e83b62990440931f6",
        "2f6962dfbc744c4b2138bb6b3d33054c5ecc14f24851d9896395a44ab3964efc2090c5bf51a0891209f46c1e1e998f62",
        "3088825988e77fce68d19f756e18e43eb7fe672433504feaf99b3c503d9091b164f166db301d70c9fc0870b4a94563907bee1a61fb786cb717576890bcc51cb9ead97e01d0a2fea99c953377b195205ff07b369589178796edc963fd80fdbe518a2fc1c35c18ae8d",
    ),
    (
        "TLS 1.0/1.1",
        "2a63fc315176b2148604263e2efbc3b51269b899bc0c26ef6f5e1392d4305cd1b4e2a873cb2e4a3b9ae54b46361d77e3",
        "a27d758b700b1fd301e293cd7fceceed59580590a92893de05dc0ed07cb30f34",
        "d9c5171a11719f7b411fe90dccd0e5d34d40a1f6a064600b88e1a6e03a05c49b",
        "e0fcd224616679cf9b437c566705052a2a846ae295d06cdd30dc11aae51d8512",
        "d2daac9e23b03832a9ec3378862e5d9fd5ed96194659252b9e3ed46af9632f42",
        "4d2358abf1396fd5270ab11e9a93305a8aa9bfe51628f823a76d240443b31a05c5cd44ecdfdf2fa1a4d8f209b06153a6",
        "34134f49603f314e3c1183a78f1d12fb94e699402112bb29f1f54c2581a781fd8950ddd2166c348ce9841ab6e6213c9a7700669a53dc68a0d2aac11d65e7e4552531c2ea267c7b595335b81efe370608773008ee491a402b03cae19a5ce6eee10e4cb611cee34a0e",
    ),
    (
        "TLS 1.0/1.1",
        "4f837e583bae8ac2d64f2e0e354be9e593e5f772f337f945fd9c8d90259bc90ff8d9b8e4920381ee2db6c8d5418bed1b",
        "9cc4c1fb0dbc33836cadce7a727f5d55d0c429c42cdd99ac2d88b64171b50dff",
        "41c251377f8c666e9ec7b2b78a0f84e1309baede339e6e8d69819d6c51e1ff5c",
        "38bb673f07eb1e4f019cbe69f27f46e4f14e42b89d5c3ac2a31e25c9f72f47b4",
        "c310396390b643d9d6864e563a0863b617f77ab1c18b7e1d94143025ed5c9b92",
        "bf35ff019b1b1aab12674f00dae08edfbc6f1d3012e291abf194cd762a8b4bdfe191c3ac41f402a40278d77cc2c26d38",
        "f50640548512e816f699e3f18e0e2a18515a372978d0fb4c4aa4a405c86838dc948f1104ab4fe1a575359b60f8551adacb7949968e5633a06c7e4e447bf33817b5e1c952e8d7e7363e80edbc21c07f5ae46a6f9f2da74f6f217275cc8e99bae7efa03577034b8179",
    ),
    (
        "TLS 1.0/1.1",
        "86051948e4d9a0cd273b6cd3a76557fc695e2ad9517cda97081ed009588a20ab48d0b128de8f917da74e711879460b60",
        "55f1f273d4cdd4abb97f6856ed10f83a799dc42403c3f60c4e504419db4fd727",
        "0b71e1f7232e675112510cf654a5e6280b3bd8ff078b67ec55276bfaddb92075",
        "a62615ee7fee41993588b2542735f90910c5a0f9c5dcb64898fdf3e90dc72a5f",
        "7798a130b732d7789e59a5fc14ad331ae91199f7d122e7fd4a594036b0694873",
        "37841ef801f8cbdb49b6a164025de3e0ea8169604ffe80bd98b45cdd34105251cedac7223045ff4c7b67c8a12bf3141c",
        "c520e2409fa54facd3da01910f50a28f2f50986beb56b0c7b4cee9122e8f7428b7f7b8277bda931c71d35fdc2ea92127a5a143f63fe145275af5bcdab26113deffbb87a67f965b3964ea1ca29df1841c1708e6f42aacd87c12c4471913f61bb994fe3790b735dd11",
    ),
    (
        "TLS 1.2, SHA-256",
        "f8938ecc9edebc5030c0c6a441e213cd24e6f770a50dda07876f8d55da062bcadb386b411fd4fe4313a604fce6c17fbc",
        "f6c9575ed7ddd73e1f7d16eca115415812a43c2b747daaaae043abfb50053fce",
        "36c129d01a3200894b9179faac589d9835d58775f9b5ea3587cb8fd0364cae8c",
        "ae6c806f8ad4d80784549dff28a4b58fd837681a51d928c3e30ee5ff14f39868",
        "62e1fd91f23f558a605f28478c58cf72637b89784d959df7e946d3f07bd1b616",
        "202c88c00f84a17a20027079604787461176455539e705be730890602c289a5001e34eeb3a043e5d52a65e66125188bf",
        "d06139889fffac1e3a71865f504aa5d0d2a2e89506c6f2279b670c3e1b74f531016a2530c51a3a0f7e1d6590d0f0566b2f387f8d11fd4f731cdd572d2eae927f6f2f81410b25e6960be68985add6c38445ad9f8c64bf8068bf9a6679485d966f1ad6f68b43495b10a683755ea2b858d70ccac7ec8b053c6bd41ca299d4e51928",
    ),
    (
        "TLS 1.2, SHA-256",
        "b9664b35350787f891966cc494cc29340fa6e7d2db0e85ef648b640129749988fcf7c49c17989b041745d768203a554e",
        "cf08c14548ac478165b03c1c08bba0ff5959a0ded3da678f03febae4a28c05cd",
        "2bde249495f104e65b3b07cc88e940cd0d31c7ab6e3990dc253ff32826eea720",
        "d2ec44801e16c23e9d4cfe4c5c238523860dcca2b3f7dea5409fb31fceefa713",
        "284806ac208958e6fff30ebf99d908cb00fc5af915a19a5b34cac30340031f65",
        "918b60d280f8471784392edbb9dd1fef7a78f823672a78fdb62822707e717a6d1ef54ca58f0b3b84a6fa092eb27089dd",
        "1910e1496131f7ef05a7a568fffe7a3d3073e4f08500c97fce69d1c42a4ccf7553e52bc1ce84b760214f2632fee46ab0c4fb2bbe1214a560c7b041cbf4be44162d559ed8e8b34ab847f66aa5e948bef5a336d9d5c1e58b9ec4484f2024c4c453d87f1e9542556fe4f4615e2bdc20f74af7cf2311bd2a02bd415868339d50414d",
    ),
    (
        "TLS 1.2, SHA-256",
        "3d72d5e9646ef7b72e13fed5152f406e1e2a697daeee4f06d06dee0809d673fb23a49e23b3d89743581eb5d3ea172619",
        "264cb1fda44e3762131d8251aa8f39a80308ab4dad6153d5af076c0011190a2d",
        "fa945b0a920a2959bef98524cb930c4a168ebf9d0f8853e05e66bb512a8bdcd7",
        "f3b23d9557df8fd110c136adb7d22c1111621360cd3259334477afb7556bd1e2",
        "0ef8bd7b2ec845c1757a50638eb43350b56696973cb7f0fd4ca5337b811fc951",
        "794a9637f27c39b4b544665712760d6cf1a54f5b05f809ce16297f5cf2c7dc37874fdd472302ab16c99adf5648ef154c",
        "04ae3b74f9a6770d654b5db2116d9b7652ee5ab023f7731509a2910d9c28862f0170f7fead6077c3544a1b75a972770840ed6c3982b3457d241a455549c0cf860410bf3678655a34e33ce3fe1be0c3e82b144323e85e6d6d16a44b6ccf14b6e68654e9d208168a3ad491390ea146b6fc1c57345536ff10c49d0053b7446834fe",
    ),
    (
        "TLS 1.2, SHA-256",
        "5752929f45b56fd50de0bfee06a68f13ff4a089833951053c84de732940f07cb1100c17e8866e338e5bcc5fd911e4804",
        "d0d3014066670b1c0003b82f45e130f3f60be8eaab2f07f71199de5ae9cf73d6",
        "b70779034a1a82e579075fa010a803d46a5133ca0dc84e911dfbb4bd8f15dce9",
        "64dc931f151f20481b1974d94b02c2d3b8100f9f9a6fa32b75c759f7e55c0b11",
        "781c8ce7911b303372a7d521cd3cfa9ac60d0dc021f59108404a20c2e274636d",
        "90c6c091fd384c5384fef2a2cb9ab65ab69c1edeb8539d2a1354281285c277671ea82544f248dbce7a9a62748fbd119f",
        "63a90ddc34e66faa4059194d5a27544b2d1335cf09ca4c7c0e561a0110ea5fe06fc82d244b391f4b15797001acaa7d01fc7d353647e8f2ff071ff5d39a21659b946740a0e5aba9f991020eaa96fc0e3fceeae306428af45cec8c203938d72064a57126956a3013d75d2d251dbe1efd7e1eefc87dcce58a6e2ebf628d1508c6f8",
    ),
    (
        "TLS 1.2, SHA-384",
        "a5e2642633f5b8c81ad3fe0c2fe3a8e5ef806b06121dd10df4bb0fe857bfdcf522558e05d2682c9a80c741a3aab1716f",
        "cb6e0b3eb02976b6466dfa9651c2919414f1648fd3a7838d02153e5bd39535b6",
        "abe4bf5527429ac8eb13574d2709e8012bd1a113c6d3b1d3aa2c3840518778ac",
        "1b1c8568344a65c30828e7483c0e353e2c68641c9551efae6927d9cd627a107c",
        "954b5fe1849c2ede177438261f099a2fcd884d001b9fe1de754364b1f6a6dd8e",
        "b4d49bfa87747fe815457bc3da15073d6ac73389e703079a3503c09e14bd559a5b3c7c601c7365f6ea8c68d3d9596827",
        "10fd89ef689c7ef033387b8a8f3e5e8e7c11f680f6bdd71fbac3246a73e98d45d03185dde686e6b2369e4503e9dc5a6d2cee3e2bf2fa3f41d3de57dff3e197c8a9d5f74cc2d277119d894f8584b07a0a5822f0bd68b3433ec6adaf5c9406c5f3ddbb71bbe17ce98f3d4d5893d3179ef369f57aad908e2bf710639100c3ce7e0c",
    ),
    (
        "TLS 1.2, SHA-384",
        "232a3e2a13c1d85a2fb290a63f701f5d3eaa592fa9828ee355c67e7d1aeff2939efe734cb9a860215d6d1733b7b6574f",
        "0ee8ec33cd65274b0dc34919d944ee2c61343f64ed44189e67e2f4b760c70c79",
        "a1c148c1b0ca25075dc7fbcb6521749c4f5ac9bf1b27e5cf0fb4530d29e2c80c",
        "c68423e2743b91bf9e2e1078bab5c5c884bd70983e0272343279e41738e943b5",
        "dce4c7973f3b0468d944de1870025bcc130e7832fd3fbfcd40ad287b13ee28f9",
        "2a1d6063b37a458b07746a7b04ed54c9ddeef5f2e488050dfb4b0f38cc5b178e3c20e6a72307efc859bd2e1c24f790c7",
        "de9f2ce42403605743e84e71b2fba535bbb2020e5899d98773c140c27abbfef4b4754ff01ea10e38604ec621f48a4af14715ee81b0ba10bdbebb5104bbc2411004a2962b0e7f5c2ebb27590678510c06cf880f9f529b164e75be0b7481881089944744bc33a0b8fd35d7f7a4f1dcc1bea500919e42aabb7f84d821fb1f018a4b",
    ),
    (
        "TLS 1.2, SHA-384",
        "53190431150c5c4415cfef6a7025e7df33d4dcf0fa6c95b3b4c690eefe667ed28babe6d0da463f5259fb9c66db0f2b4e",
        "03f3d8cc3e0b76369d4e6150ed54acbc7f2858abf663ba5cd65a4a790e0fc47a",
        "26758640c585d3590e2294147cdfab2769f0e79bd46e2183d544eeb9cfa3bfa4",
        "365453c3dea5d2db96a4013dc74aa512c62c9d00f47e37025a3fda9c975050b6",
        "890dbe80be36186bee57eb71c3f93715c4f5fdf36bb54c1454f114ca4fbab739",
        "b7afa42cc017bb244746206750f1ade1fa7040e3503eff6eb1c31c040533238aa802cebccf3b21bb030cd8beb9d11720",
        "f5d7e815131466cbb4d111507763d0e624be5637c209df31b2d894d36188c4a2bfe4f7d9c5c98b8884d3714793b980321a9eb27397f0e00d6612a03e37c61f966696597db68397a2e9cc75f2dbdb4da37a41e6664748907b72e161edef71f3f320f2af1db5f4c93a719a56a55681d27fede32bca83e4cdbfd3ec9ef3caf88fd8",
    ),
    (
        "TLS 1.2, SHA-384",
        "5fd2bd73b89a9e0f1360c8c411571271fdf52eb136650a2fdd4adbd56470aab50effcaffbfa763c0811481d3cb474bcd",
        "b74b1a3b54ad68d3d0feb12fa4d14f5cb7ffe886814e977f4d213a88d99b7419",
        "a36f1586a2cd1245345555f66a856b25d05dd7e4629416a795eb78d5c29d0779",
        "163ef353e186f0d3537614ddd1a95563ac701d24cfbd2588e47e36b6a01d9ebd",
        "2a55b61c85cbf66e0e5a6dc54b7b4e695552550121abb1e8ad9b65e335441c94",
        "222c037d460c0029884735dba6a4ae01d356c66f3234333ee5d39070f0553d16d1371dd6560e0268a1c96aa3351d65b4",
        "690bef3fc09d99725557eb72d6b1b4386e52b57e2868ce63d6fd0b14edfc7195bbb07e477a1630fc1e5ee7c4a426106a442fbd7d4710d849e5bb4c681a09d4f321af14311bba7bde2e3571f325c07f7e4755df4d8da4df937a9a9e4653fc331076de8a2b4c532d3d46cb959205d68e010c1d4d22c94889940c2827d60481903e",
    ),
    (
        "TLS 1.2, SHA-512",
        "dfef39af25c12663a91ee5d27042b9644a16ef55b81055d1bd7dcb0b8f06eb001708cdefcf82591defca1a6f1ac693ab",
        "e2339a6c681eb30808883971b1ce5b9b1ece0f3d011a96a7fff1f5f9d80ffd4b",
        "78bc5298dfe9cf8ed336c2e2f0f6b46e2456f39f35f1143cd21eaa16277025b2",
        "11cfbd3b45e5e917c4edbabc27b9feac833bbbacabd079465b2759fab3063330",
        "b5c41ac5ebd55d136d916547fee741bc1b509f766d50b29d7378b0cebace3c8a",
        "a70c5fe8d34b645a20ce98969bd30858e729c77c8a5f05d3e289219d6b5752b75b75e1ca00d3329658d7f188ed1ab7e0",
        "a56650076e6bdaad7e1ea42d68a0f5ffead9b6b5232ba538767e4cc6a3ae9abcae897b068645496cd620f865ce0879081a98901fb98b112ce1f00165e7d6b3288eb4d4ed9811fdbbc24e290b8e448c71da72498449ea67cfdafd66adc31a89d83cc44cf01c749fb531494ff8cb9a677762a7220e32b7f251fde09841bf97110e",
    ),
    (
        "TLS 1.2, SHA-512",
        "c0e2f0d9897fff0cfe6adb9916f5bf9aa2977977decff80c14f284e1d0391d0cdc320681177aeaca9f99ac398738632e",
        "02bfb194b3443d2fdf4466c88a0a05c459995d360476ff76df9a088832c8ac59",
        "c1ae884cad43fed3e2e98beb225ffbcd93c5b3ffb634f2b658a0c39b97eed8fb",
        "8e111a579904a5c79e6db0832ccb8190ee88db5fd722d8b3f96379286a19f94a",
        "00ac1cf7a2a6376548eba6b6f69ba9e10ab93cedca87521df83e84269628e45f",
        "74348710df03212b648663bd0a2b9940190e59bdb592876c747656b26f36ce0843505b999138459cf921503ab1c2bffb",
        "edeed5638bda76490ff7a3d39f8bb8bc25c9811dd8b2bcd67ddd9c588bd7f05fb8c3328bc6a3252d5a4fc6b07444f5bbb39f67a6e193adc45e282e2e40d5ffe77342101f7e414b28babb94e727cbafa0bf2fc1895ca1c3045a6b75e4d0612345988b54821072432a5b835699bba58bf7cbeb1496461fd99bd76bc82e738794b2",
    ),
    (
        "TLS 1.2, SHA-512",
        "c5a102a2d0afd0cb96b6813791b375bb3dcb202d871c1d562f858b10826962eac957a4f057fadc3d7e17dd62ed3983c7",
        "fcba9a3196ad3909346a1397a7082947e336ec7169c38691fbc3581754ea15b6",
        "2c65807ca3fcb99daacfca167df9261ad468be103790c954cbfe7199f57c3aa4",
        "cecf1f55a8b83e0ae5ff1e7fd149430b390d02dce4da627b39cfde2eb2fa3d36",
        "3829a1f269ceeac08b7c523181efbd3a9e57df46c82ec260c3effed1b81e6bd3",
        "bd7c63def271bbca9c95742b033629395d71cb64f5373206f6f9c5a1560344521292e87427329558b158619614c8a9dc",
        "1fdba5e5a5e3a576cb77bfe5f0f64aa6c995ad44d522c75752d858d94ae68017d87f43a354befc709129fe0ce8c2eafcd0b2ea33bc3126db2879f9fd6a3718b008c64a3ee00fe1398d6ed1d5f03cd44e27925575e4dcf487986b0fe06faf59d7d8658b168838f080e06212dd513bd4fc2d518e2f54edec539c170202413051a3",
    ),
    (
        "TLS 1.2, SHA-512",
        "cdfeee35756cfd4727ce3f8a327c43db426ee701894cd382bf25c692a60dd3464e4290fe62173d1ac33090cbef0633d2",
        "4d5fa613fc95a52d8b5ee699621d83a94aa159ec4dd9c093e4dc5d71c8480946",
        "6fd4a8d2d69bafed6c9bd96df2a25c6683a83f1bd0a68cf52592602f6d971ded",
        "bd41d7b7feb4585ae1e306386c6aa50551baa03e1fd6b1cc6ccad4672aed2f4f",
        "9abf757b95fd34c753bf032088575f9c2b5649311cea0b0e76a56829aebe5f60",
        "46954f1576c8d03a179784ba8586a4f817d0b7a5f108f7b7acc84887b63a937e207213246888a5b78080993ef0e34f5a",
        "352cffbb12813c829c11728077e5d52f6c0345684a8e9ce084d542a15ec88497e05316a75590ec247ff2a2a0eaff3ca2610c70e914d876aa29261e84490e0466e8d3069e005cd7086686ca06021b04b4b50247d31b6e25f43f1df845c7f1b492656874745ecfb9fdc59ad873b2c6bdbc54dacc0b98a2e605c78f5b7841b67650",
    ),
];

/// SP 800-56C Rev. 2 one-step KDF with a hash (SP 800-56A concatenation):
/// NIST ACVP-Server `KDA/OneStep/Sp800-56Cr2` sample `internalProjection.json`,
/// SHA2-512 and SHA3-512 AFT groups, pattern `t||uPartyInfo||vPartyInfo||l`
/// (`l` a 32-bit big-endian bit count), the first 5 tests of each: (hash,
/// z, t, U partyId, U ephemeralData, V partyId, V ephemeralData, l, dkm).
pub const KDA_ONESTEP_ACVP: &[(&str, &str, &str, &str, &str, &str, &str, u32, &str)] = &[
    (
        "SHA2-512",
        "bfbfc3865a3656e9e88dbfc173c00a022b3f662d22b34c6f935552f50f79a4c8343d72bbe1781352c40a08f822824165fd400c14da0efa317ba4fe6e891bf3f086e143b52607433853403c1de5c81491c3dc10036a2aaa78f298c325b067930027edc0361405420e43763e8487edc93fc9aed5",
        "1d1c1ade471858bb681687ae92c4c30a",
        "ec97e754abb2efec130831927011dabd",
        "",
        "8cac0dfa1b9f2691160872c9b1b1de4c",
        "",
        1024,
        "1e4b837e62ed9851e986b6dcebd0435fc693ffa72f630956ef6ca11d6c7e9dc1f430560f99e993864d4cc90d6dbe3aeb34a40867dbb65d8c5f093e9860f73a6babbd3ff103e655bccb744123465255a232331f5b726f2362667222572f081a6ad521f2d96b1fa5ecf1c056372795ad386c0b9129d77475538ffb3671ab2169ad",
    ),
    (
        "SHA2-512",
        "06e86658e5853889d41d9419a669ae0ad258c5f3d92f8705ee9d97ac23cc68e2c06cdab49ba5f757c74e58f6423a4ef3c7f548410f8f69e09d02fedddcffd72c14d654f45d76ff1a99d58242102408ec7b74acfbf87cb91460372a9ac0912c4991681b4a27c96874f040bec9a4c917c89cbe6e",
        "094968942f217bbec5eaef5b579e260c",
        "91d374286f3c4cb05b1bd17cd82dcefd",
        "d09d8957aa2e3fb2f36b14d4a6862b9ab238f0e84f68336f7d0925fbb67cacddba16fec5ea00d2f1b9fca493bbc810711e0d854c9df6d9ce6273587c20f8ae98ffd09db6f849a837848dde283795e2d68546f46514abae57cdf60e9238567f9824dc299e9e95b712739af74b4ea6c5700690d2",
        "01d1ac3b604c4b064b2257089fbf3cc2",
        "",
        1024,
        "f8a0cb0ccfc0830bf54d0fe449bc05d3521120e6fcc0ce2e95b973e3ee24669330d1495833e8f731a2195700e025e0c3cefb51dd309f6861128c71f775d9d155fd511b2a60058551becadaa902bb6a8cff40f69ff99ed3e745cab7ffc9b00f054deb93ab9955101d4e6b0eece57bc5824246204c7f2ee7fe605e91326d2a5d2e",
    ),
    (
        "SHA2-512",
        "18bb359db5b2c31889f78092ae30039712d00808647cee6b2427497fd017bb2d4dc2d4ea9317cc1cfc39155e27661efa88f8a48adf2eadeca5c9b581cebf529f56a8f9cc2b8c8fb65be73612689334d9a8173f22b612d6478fff7623ce2704334c7ef25c40c712c71b5a9cb5753cec1cec83a8",
        "d3f39e1d49053a933e54ab10f79dac4f",
        "14f3d49970bc42f7b108278dceb1e0eb",
        "2cbf3b8dfb026bc8b847e087ccce215ffb62ce1bb97951eaab17c1e003e8ba493e943164afff84f75203a2ee5dfdefb7f9ec749d3ce86b5d24ea8c80f9bdcb5b363d85bb851a4c6fff0a0424d675d43897ba9dcf43f087c450b67ffb6f8402562879633236877196bcb88dc3adbb14a3e6fc05",
        "283649299d7351d7f619e98ce2f3a9d6",
        "",
        1024,
        "0ed87a97ba3f84389b4de7d6bee6f374fef526d824f75a6cef357aa59a25b2f5489b2e6848a7d061951af69c418d758232af6229a93909e8eee272ac6e139ba4a3b0d2e1613a5dfcd062a54f27e129c2597a6d99451043448a8c68edb099725e32e03ded8285e9f392f2af6a338ebe5a16d2c5a48ed9ea074b4077fcac31ce9c",
    ),
    (
        "SHA2-512",
        "ba47916def66206cbb22c8e0188d0fdf944e3e23bedc20ef4bf41e65a5c870f4b0ac4f16461a914b5a1279a03e0f7c2789e603260dc7b1095ed78780b27a7e34c306ef95b498c698744bea70e67ec7d374d0df24fd33fba04204af0cb2059744825f1f06e2f1f8690b015a0867f40d0ee43a86",
        "4abf0194e20dd287ad01d199ce545264",
        "0d36539c804ec3880924413ab5181605",
        "f50a1032fe78af63534f0fbcee29f484e93dba3a946fbb2362bc0171bf7fa4fa89370d320b952d3138c6462a9833f6595d5b1fefacb2b2023c1cc82baae7299a79a7f0e58351df082c67ec4672f83f2ae7ab59e9191ea2791d9084eb9e5998250cb922d85ede05b744380d4e2ccf93c1076685",
        "76fe31d76e75d03a57ec9ba04ab2287a",
        "5b0e58f38efe2c3530f5d6d9f7cd481714c681767a9d0194eb241293c4191f24374b3802deaad4fd41b6e767e689a9ae86112aae7350e09411369e62fc6eec185dbc62a07ccf293e74f5c75b3112cb89860e02b0317ce199ecb4d207e949f308121979b1122fbd88c25c2b55eacc49e33e87ab",
        1024,
        "87c34801aa98fa8f241a8a23d09594e19d01fced827057ad9381682a337d6478e8e3131237ec49bb129267fe72bd783945612b4df6621ef5067bdbc79424411db2bf32e67797b5d086232f6e41d07fdb1e11829e3f4d9b7540736ec71c151600c8e7b2d8bc6f948904742c760ef812b3bb42c4e639daf765ce8e5a90ae7bddea",
    ),
    (
        "SHA2-512",
        "4e5b6a0c4397139ab36ee37b191d281c8aefbd765ee5707c3b9fd9c2cb89c694ec7f73759851f09866c8328493eab4f9a62bd601c9f7a6c1d0035d342f7a62e5f27765cd17cf4861f0876d04a7408099d3093c2d6fb80b524d8b44e1b2e11fd4ccd9c414838803e35846b9d449f34d14e41015",
        "4f4f2ebfb78be9561bb2a1a7aa5bb7f7",
        "dbef6a4d1316ae1420e4604d3b350a26",
        "1639f933c47e4eafb916f7e0949c57ab2e07e6a0f45c9e072ebaf369a0fdb05cc84c4c1f0e8cc5cf04d3789f0623ea1b868a006ffde3a4625807bf8a4e528332b5fe047fb8dd352f77e38499bff70fee4441bb232f665acdcc04fd44bc3cb3886c379715122f5c42ae30d657b07166564c7cc7",
        "e963df1b00fff430281dea03bfa01a58",
        "",
        1024,
        "df09f4923362fb766a595297d0031117665e8fbd5e33466dbf1bcbed7597d7b443cc75ff4535ac3543b45a0148fb14b1b5d91b07660f221984ff08df791cce7898cfd760323a71d7233ee4d32ab28e0b9cbb52004084e65cbab884cadfcabd108dcc4348b8b8a04e8099f3ce0194ddec2210a870a377cb88554305245750c6b8",
    ),
    (
        "SHA3-512",
        "dd4deb6618b41a1f8effa81393b4c1bf3ee452cbed68d407f2fc227e7dd4b2949c35d41548a59e90d89415bc8a5c17e10a6fe33b1d3ed2b163340cb745f3b4a3bc336fab95cb2e211f6f09c01a373cfeb3677131776ec70be06ae077c7be00e2542ff4c75acb497ba15baae449b31b43abd37545d608d3b0fac976",
        "df47cf7dc9545373357be8d128ad473a",
        "3e0ca6ace8826a1abf8bf20f8988a19d",
        "",
        "861c8be46d635d45b3eb89a120548967",
        "6fe01278914a3b87ff4a55d8813db214c587f52abfa2e60616e6871084d3da47d10051d4ac52b059d1b0663ad638d391daa5c6fe012b23c1b5bfca42a30d3865842c1155cf8dba8c86f755e3639cc6e0282b1ebc385f74e255206166de36512794c9d69d18fbbcf962ff5e760d79e11625a878f435cd2e5ac92a50",
        1024,
        "b0929368505833505374586a7912add0e85c97912e59727370ee4b4d6ff5da4a82798da67f7c35dadb47834b9442576c7faec268885f1adbb13fe3f8d9c07028a5e9d3f60cee9914e8f0012a0b42dab3ffd2eb37a66f33a89c45b494c58c52a85fe12c14991d83803801cfcc21d5ca951ab6f03111cd4775b050e655e8b0768e",
    ),
    (
        "SHA3-512",
        "9079f80175bdd263413415fcf4112c4804e1c8e18a22d54178ed9824c8daac78251b0eeb56d7615a3010f15d76125268c391049888d1c09f654fd8d717027433928b0f467aefd9087a50b34ac13a9050c4af273c0d3e03346289db30dfdcabe35bb39806621718eace11d78b0622284080b7b3c3e6cfe62b91725e",
        "92daa81952dcb96dea7b100877720d0c",
        "914e86ce88359964d09ec929ec10aba5",
        "185e624df04c8e84f46ff074af0bce663b3f8b8cd969457fdb6ba92abde7d88859356a516b3b357ff340a24b401b497f0bb265fda15f4982afcd8825cb82c597bb318ff88bd918a13d2cec22ecf54c639175ad837e94bae92ef52b84dc72ace0638f418d7edaf4b835e4915b487778da51659877622826fcbf0ed3",
        "f367673906c140ddd6e0f47e24180513",
        "",
        1024,
        "e5064405e0ef754563de0eb915711acdf72b6140ba7517d06a49f58361fc0484bdce26884f51582195a359bf03e3d72c9828251aae08732854095d0675132d0067c47c4b5e44505777f9f8f23c7700db337417eec809b0317d18899e073a2b80bcabcb0eb29d898cf2e22a98380155f9e3a15406095adc76b9fed998998077f0",
    ),
    (
        "SHA3-512",
        "a95bc18a4e1fb58d602f7bf0f46edbcc1e6cf1f09d7999b74585fa9d69234c3e2b48b67bff71490a388af8592553a3a0b2300e7a8c2ecb60d6c1fb9729ee185888a044980e8efc2de67e1e69da6f78411c238b817bd5de6fe1c509fb9e308856f4d2c89e95c0c43eb18a4f6b9eac26dfbd9ac7b2440c2b513eda58",
        "d2ccaeb736e9bc16004f36dce4d5d08e",
        "1847ec7ebf6d0d1ea514c7eb2d4e0382",
        "f344676baebe1fc791823d1514715e36e440fe0fcf21f5b2b14763d671aee0e35f19d29012cf32ee9590edfe9a180a2d1624ed6e826782c6d57a3ae1adb5577f80d82e1e9e755ad1af817752e7ca2cec28108bc82d60bb8e3870066da0e16f0de2d5c8c704333ea2ec1bcf3ef5bb37dbe8dbc21dc23a54489f3352",
        "ef86c0cc09e766c2ca40b33e8e9f0869",
        "5c9703f632c4960b8b397eddbdbc2a365903bbdb5a4e4f6b66c84ba924b1d800323d7e3e1aab2620b98e2781947a85826648019a9dc0c5dbd51da258e44f9ab3ba1258433e907f5a9e589c20292589092030f9bf6492138a80bdce9906c47955ae51a61e83a6b25f07652db04b4698a4b6a91d5ea549046131dcea",
        1024,
        "f8f3b67971e58b3606c16bfdc014f8083914d8a566a14f7fe25d87659c1a062e4a29326ea1ee31226f1f1aba5ea2a00561d62d00591d44670371aa681e1fe78d2b70dff70074e748b1a916fe5c0c070d125db6678d9dd1e5c35fa51122399acae34ed7efe00b2bd36922df192280a5cfc63badd1aa6f9d95e1d8ec4a175e7b93",
    ),
    (
        "SHA3-512",
        "0da18450761c2bf25e346b628bfc3d7685df4aeab37514053b26e5ddcc793074237aebdf35e15bff53e5cd931499b1c6655c3301c41e26f980ba31d11b7fd72cc87ffb3dc2a2d3b9e10f08da6e94c06df7015da4a5f8f31fb8ae81099a3c0e5cc03c28d406a9c7c200d9f9b83ddfa702c3cb0d2adb9868f05302e6",
        "8a65d392dac746b916978338052b383c",
        "b46831587f0e5d8be08790b9d150faac",
        "27b3a483ff9cdb26c9cd0da8623407c2e0a698d27a26b6e69c88909c7ecf4b12ed648dad4a9616a8d0942404df302d38b2b6494973bbf7b561ef191545abbbeed2ecd88f6cba782aef0c8d71db17d5b69ed64739bd1effc5f4fa67c3c005b55d05001cb5e6cb0efaf007687281ebafc9b2d91bfb08c0eeeea2be5b",
        "10fe1afd4ef993a4a816377afd61cd92",
        "",
        1024,
        "12a4aa3d6d048c3f902e3a8576b4f1480a3f37780cfff88d4d5bda06fab0a808b1018a7f7b439e5f0b80af6761ac229e20aa589a6673ca684055f6916fa3464478df6e53a61a1f83b1ad386e912dbe6b3d28e25c81b7306800db66aa1cb895c658a29414343f7437409e75d1d11cc734c2c33a7b3f6d73a45e62c9fa8156afac",
    ),
    (
        "SHA3-512",
        "3bd555dd892509ebaf704620c188cdb436110f66d9851af7fea63c3b9c2d9f571c667eabbc65b20dfc9c642e132a1d4974d512d12d72e9b98111423b330588139f5a4bded2428a49e23dd9c33e9b0841e2704124413eb1684550ed46ae954ad55fa2ca1c6cffb9b6fa540fdfda2f0a6e58f0d17ddbe7b66976b7de",
        "8cf8849df11cb3f2480a6132b3ed1d0c",
        "fe96c2de131c2b770c3839e431d65582",
        "0e8cd1c97141371b6bf3ba9af1e550cdf19081269625064600b932dd5281ccafc0d12662edbd3c8fafebef858ef2ebdc74b77a044c547335efbf87add0e7075b79498cdcc1c5856b94ce7a095af506886603c459dd45f84daee7277329d05d2af5497b947b51df3910574a44a1211d1732b07e2e11fca5f5dd082e",
        "0d8954ca7f48f132a99664f8389d94a1",
        "0eb1420686f5e4904d808d7bbe59ecd42a6b05118069faf7bf6efb26f09fc922fb28730bb568ed6f9eedd384c93b15f93b233448ffc23a81bdf86e7464827d210457b6d45228f75eb305d4baeab7f02ee25fa86ec0cd7ab1fcc534adc7a17472a8be3cba69f858e491f5167a743747f1a63615d8f426e040111fcc",
        1024,
        "e10c4b05fcb68eb90569869c5cdc3c52fdf6785edff1471aae5bea05c40f34e8ff47824d3adbfdcfc6e6463b8e4a7acdf70a1655aed19c91e00131a5ccabf3ce89950f71495f2b02f3096fa040ca05de6535bbfade21f027d4cb1fe07731897aa6efebc7b4a8e2c718b9d5189354aa2ee75b09a3abce5ca26e4ffc71b9f9456c",
    ),
];
