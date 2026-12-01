//! The short-Weierstrass curves of `ECCCurveNameList` that no per-curve
//! RustCrypto crate covers (Task 38 slice 2b): each one built the way
//! `bp256` and `bp384` 0.14.0 build theirs, with `primefield`'s Montgomery
//! field elements (crypto-bigint's `ConstMontyForm`, the crates' `bigint`
//! backend) for the base and scalar fields and `primeorder`'s
//! `PrimeCurveParams` (complete addition formulas) for the points, plus the
//! `ecdsa::EcdsaCurve` marker. No field or point arithmetic is written here:
//! `curve!` only names the constants and implements the crates' traits.
//!
//! Where these curves differ from the crates': a field element and a scalar
//! are serialized at one width (`elliptic_curve::Curve::FieldBytesSize`,
//! which `CurveArithmetic` requires both `Repr`s to be), and five curves
//! here have an order one byte longer than the field (secP160k1/r1/r2,
//! wtls9: 161-bit orders over 160-bit fields; secP224k1: 225 over 224). So
//! the width is the longer of the two, Windows' `cbKey` (r1
//! `eccblob-curve-params-secP160k1 ecdh-cbkey=21`), and the field's
//! `MontyFieldParams` is written out with that `ByteSize` instead of the
//! `monty_field_params!` macro, which derives it from the modulus. For the
//! same reason the scalar's `Reduce<FieldBytes>` goes through
//! `elliptic_curve::field::bytes_to_uint`, as `p224` does, rather than
//! `monty_field_reduce!` (which needs the integer's width to be the byte
//! width).
//!
//! Each curve's `multiplicative_generator` is the smallest quadratic
//! non-residue modulo p (or n): what crypto-bigint's `PrimeParams` and
//! primefield's own constant tests check of it. The constants are generated
//! by `target/m9/task-38/s2b/curves-from-documents.py` from the documents
//! each curve's comment names (or r1's bytes), never typed.

/// One curve: `$Curve` (a unit struct in module `$m`), its integer type,
/// its serialized width (`cbKey`), p and n (hex at the integer's width) with
/// their generators, a, b and G (hex at the serialized width), and the
/// point formulas for its `a` (zero, -3 or generic).
macro_rules! curve {
    (
        $(#[$meta:meta])*
        $Curve:ident in $m:ident {
            uint: $Uint:ident,
            bytes: $Bytes:ident,
            p: $p:literal,
            p_generator: $pg:literal,
            n: $n:literal,
            n_generator: $ng:literal,
            a: $a:literal,
            b: $b:literal,
            gx: $gx:literal,
            gy: $gy:literal,
            arithmetic: $arith:ident,
        }
    ) => {
        pub mod $m {
            use elliptic_curve::bigint::modular::ConstMontyParams;
            use elliptic_curve::bigint::{$Uint as Uint, Odd};
            use elliptic_curve::consts::$Bytes as Bytes;
            use elliptic_curve::ff::PrimeField;
            use elliptic_curve::hazmat::FieldArithmetic;
            use elliptic_curve::ops::{BatchInvert, Reduce};
            use elliptic_curve::scalar::{FromUintUnchecked, IsHigh};
            use elliptic_curve::subtle::{Choice, ConstantTimeEq, ConstantTimeGreater, CtOption};
            use elliptic_curve::{CurveArithmetic, FieldBytes, PrimeCurveArithmetic};
            use primeorder::{PrimeCurveParams, mul_backend, point_arithmetic, wnaf};

            $(#[$meta])*
            #[derive(Copy, Clone, Debug, Default, Eq, PartialEq, PartialOrd, Ord)]
            pub struct $Curve;

            impl elliptic_curve::Curve for $Curve {
                type FieldBytesSize = Bytes;
                type Uint = Uint;
                const ORDER: Odd<Uint> = Odd::<Uint>::from_be_hex($n);
            }

            impl elliptic_curve::PrimeCurve for $Curve {}

            impl ecdsa::EcdsaCurve for $Curve {
                const NORMALIZE_S: bool = false;
            }

            primefield::bigint::const_prime_monty_params!(FieldParams, Uint, $p, $pg, "The field modulus p.");

            impl primefield::MontyFieldParams<{ Uint::LIMBS }> for FieldParams {
                type ByteSize = Bytes;
                const BYTE_ORDER: primefield::ByteOrder = primefield::ByteOrder::BigEndian;
                const MODULUS_HEX: &'static str = $p;
                const T: Uint = primefield::compute_t(FieldParams::PARAMS.modulus().as_ref());
            }

            primefield::monty_field_element! {
                name: FieldElement,
                params: FieldParams,
                uint: Uint,
                doc: "An element of the base field, modulo p."
            }

            primefield::monty_field_arithmetic! {
                name: FieldElement,
                params: FieldParams,
                uint: Uint
            }

            impl BatchInvert for FieldElement {}

            primefield::bigint::const_prime_monty_params!(ScalarParams, Uint, $n, $ng, "The group order n.");

            impl primefield::MontyFieldParams<{ Uint::LIMBS }> for ScalarParams {
                type ByteSize = Bytes;
                const BYTE_ORDER: primefield::ByteOrder = primefield::ByteOrder::BigEndian;
                const MODULUS_HEX: &'static str = $n;
                const T: Uint = primefield::compute_t(ScalarParams::PARAMS.modulus().as_ref());
            }

            primefield::monty_field_element! {
                name: Scalar,
                params: ScalarParams,
                uint: Uint,
                doc: "An element of the scalar field, modulo n."
            }

            primefield::monty_field_arithmetic! {
                name: Scalar,
                params: ScalarParams,
                uint: Uint
            }

            impl Reduce<Uint> for Scalar {
                fn reduce(w: &Uint) -> Self {
                    Self(primefield::MontyFieldElement::<ScalarParams, { Uint::LIMBS }>::reduce(w))
                }
            }

            impl Reduce<FieldBytes<$Curve>> for Scalar {
                fn reduce(bytes: &FieldBytes<$Curve>) -> Self {
                    Self::reduce(&elliptic_curve::field::bytes_to_uint::<$Curve>(bytes))
                }
            }

            elliptic_curve::scalar_impls!($Curve, Scalar);

            wnaf::impl_wnaf_size_for_scalar!(Scalar);

            impl AsRef<Scalar> for Scalar {
                fn as_ref(&self) -> &Scalar {
                    self
                }
            }

            impl FromUintUnchecked for Scalar {
                type Uint = Uint;

                fn from_uint_unchecked(uint: Self::Uint) -> Self {
                    Self::from_uint_unchecked(uint)
                }
            }

            impl IsHigh for Scalar {
                fn is_high(&self) -> Choice {
                    const HALF: Uint = <$Curve as elliptic_curve::Curve>::ORDER.as_ref().shr_vartime(1);
                    self.to_canonical().ct_gt(&HALF)
                }
            }

            impl CurveArithmetic for $Curve {
                type AffinePoint = primeorder::AffinePoint<$Curve>;
                type ProjectivePoint = primeorder::ProjectivePoint<$Curve>;
                type Scalar = Scalar;
            }

            impl FieldArithmetic for $Curve {
                type FieldElement = FieldElement;
            }

            impl PrimeCurveArithmetic for $Curve {
                type CurveGroup = primeorder::ProjectivePoint<$Curve>;
            }

            impl PrimeCurveParams for $Curve {
                type PointArithmetic = point_arithmetic::$arith;
                type Backend = mul_backend::VariableOnly;

                const EQUATION_A: FieldElement = FieldElement::from_hex_vartime($a);
                const EQUATION_B: FieldElement = FieldElement::from_hex_vartime($b);
                const GENERATOR: (FieldElement, FieldElement) =
                    (FieldElement::from_hex_vartime($gx), FieldElement::from_hex_vartime($gy));
            }
        }

        pub use $m::$Curve;
    };
}

// BEGIN generated by target/m9/task-38/s2b/curves-from-documents.py
curve! {
    /// secP160k1 (SEC 2 version 1.0 (2000) §2.4.1 `secp160k1`).
    SecP160k1 in sec_p160k1 {
        uint: U192,
        bytes: U21,
        p: "00000000fffffffffffffffffffffffffffffffeffffac73",
        p_generator: 2,
        n: "0000000100000000000000000001b8fa16dfab9aca16b6b3",
        n_generator: 2,
        a: "000000000000000000000000000000000000000000",
        b: "000000000000000000000000000000000000000007",
        gx: "003b4c382ce37aa192a4019e763036f4f5dd4d7ebb",
        gy: "00938cf935318fdced6bc28286531733c3f03c4fee",
        arithmetic: EquationAIsZero,
    }
}

curve! {
    /// secP160r1 (SEC 2 version 1.0 (2000) §2.4.2 `secp160r1`).
    SecP160r1 in sec_p160r1 {
        uint: U192,
        bytes: U21,
        p: "00000000ffffffffffffffffffffffffffffffff7fffffff",
        p_generator: 3,
        n: "0000000100000000000000000001f4c8f927aed3ca752257",
        n_generator: 7,
        a: "00ffffffffffffffffffffffffffffffff7ffffffc",
        b: "001c97befc54bd7a8b65acf89f81d4d4adc565fa45",
        gx: "004a96b5688ef573284664698968c38bb913cbfc82",
        gy: "0023a628553168947d59dcc912042351377ac5fb32",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// secP160r2 (SEC 2 version 1.0 (2000) §2.4.3 `secp160r2`).
    SecP160r2 in sec_p160r2 {
        uint: U192,
        bytes: U21,
        p: "00000000fffffffffffffffffffffffffffffffeffffac73",
        p_generator: 2,
        n: "0000000100000000000000000000351ee786a818f3a1a16b",
        n_generator: 2,
        a: "00fffffffffffffffffffffffffffffffeffffac70",
        b: "00b4e134d3fb59eb8bab57274904664d5af50388ba",
        gx: "0052dcb034293a117e1f4ff11b30f7199d3144ce6d",
        gy: "00feaffef2e331f296e071fa0df9982cfea7d43f2e",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// wtls9 (WAP-261-WTLS-20010406-a Appendix A, curve 9).
    Wtls9 in wtls9 {
        uint: U192,
        bytes: U21,
        p: "00000000fffffffffffffffffffffffffffffffffffc808f",
        p_generator: 3,
        n: "0000000100000000000000000001cdc98ae0e2de574abf33",
        n_generator: 2,
        a: "000000000000000000000000000000000000000000",
        b: "000000000000000000000000000000000000000003",
        gx: "000000000000000000000000000000000000000001",
        gy: "000000000000000000000000000000000000000002",
        arithmetic: EquationAIsZero,
    }
}

curve! {
    /// secP192k1 (SEC 2 version 2.0 (2010) §2.2.1 `secp192k1`).
    SecP192k1 in sec_p192k1 {
        uint: U192,
        bytes: U24,
        p: "fffffffffffffffffffffffffffffffffffffffeffffee37",
        p_generator: 3,
        n: "fffffffffffffffffffffffe26f2fc170f69466a74defd8d",
        n_generator: 2,
        a: "000000000000000000000000000000000000000000000000",
        b: "000000000000000000000000000000000000000000000003",
        gx: "db4ff10ec057e9ae26b07d0280b7f4341da5d1b1eae06c7d",
        gy: "9b2f2f6d9c5628a7844163d015be86344082aa88d95e2f9d",
        arithmetic: EquationAIsZero,
    }
}

curve! {
    /// secP224k1 (SEC 2 version 2.0 (2010) §2.3.1 `secp224k1`).
    SecP224k1 in sec_p224k1 {
        uint: U256,
        bytes: U29,
        p: "00000000fffffffffffffffffffffffffffffffffffffffffffffffeffffe56d",
        p_generator: 2,
        n: "000000010000000000000000000000000001dce8d2ec6184caf0a971769fb1f7",
        n_generator: 3,
        a: "0000000000000000000000000000000000000000000000000000000000",
        b: "0000000000000000000000000000000000000000000000000000000005",
        gx: "00a1455b334df099df30fc28a169a467e9e47075a90f7e650eb6b7a45c",
        gy: "007e089fed7fba344282cafbd6f7e319f7c0b0bd59e2ca4bdb556d61a5",
        arithmetic: EquationAIsZero,
    }
}

curve! {
    /// brainpoolP160r1 (RFC 5639 §3.1).
    BrainpoolP160r1 in bp160r1 {
        uint: U192,
        bytes: U20,
        p: "00000000e95e4a5f737059dc60dfc7ad95b3d8139515620f",
        p_generator: 3,
        n: "00000000e95e4a5f737059dc60df5991d45029409e60fc09",
        n_generator: 5,
        a: "340e7be2a280eb74e2be61bada745d97e8f7c300",
        b: "1e589a8595423412134faa2dbdec95c8d8675e58",
        gx: "bed5af16ea3f6a4f62938c4631eb5af7bdbcdbc3",
        gy: "1667cb477a1a8ec338f94741669c976316da6321",
        arithmetic: EquationAIsGeneric,
    }
}

curve! {
    /// brainpoolP160t1 (RFC 5639 §3.1 (p from brainpoolP160r1)).
    BrainpoolP160t1 in bp160t1 {
        uint: U192,
        bytes: U20,
        p: "00000000e95e4a5f737059dc60dfc7ad95b3d8139515620f",
        p_generator: 3,
        n: "00000000e95e4a5f737059dc60df5991d45029409e60fc09",
        n_generator: 5,
        a: "e95e4a5f737059dc60dfc7ad95b3d8139515620c",
        b: "7a556b6dae535b7b51ed2c4d7daa7a0b5c55f380",
        gx: "b199b13b9b34efc1397e64baeb05acc265ff2378",
        gy: "add6718b7c7c1961f0991b842443772152c9e0ad",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// brainpoolP192r1 (RFC 5639 §3.2).
    BrainpoolP192r1 in bp192r1 {
        uint: U192,
        bytes: U24,
        p: "c302f41d932a36cda7a3463093d18db78fce476de1a86297",
        p_generator: 3,
        n: "c302f41d932a36cda7a3462f9e9e916b5be8f1029ac4acc1",
        n_generator: 7,
        a: "6a91174076b1e0e19c39c031fe8685c1cae040e5c69a28ef",
        b: "469a28ef7c28cca3dc721d044f4496bcca7ef4146fbf25c9",
        gx: "c0a0647eaab6a48753b033c56cb0f0900a2f5c4853375fd6",
        gy: "14b690866abd5bb88b5f4828c1490002e6773fa2fa299b8f",
        arithmetic: EquationAIsGeneric,
    }
}

curve! {
    /// brainpoolP192t1 (RFC 5639 §3.2 (p from brainpoolP192r1)).
    BrainpoolP192t1 in bp192t1 {
        uint: U192,
        bytes: U24,
        p: "c302f41d932a36cda7a3463093d18db78fce476de1a86297",
        p_generator: 3,
        n: "c302f41d932a36cda7a3462f9e9e916b5be8f1029ac4acc1",
        n_generator: 7,
        a: "c302f41d932a36cda7a3463093d18db78fce476de1a86294",
        b: "13d56ffaec78681e68f9deb43b35bec2fb68542e27897b79",
        gx: "3ae9e58c82f63c30282e1fe7bbf43fa72c446af6f4618129",
        gy: "097e2c5667c2223a902ab5ca449d0084b7e5b3de7ccc01c9",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// brainpoolP224r1 (RFC 5639 §3.3).
    BrainpoolP224r1 in bp224r1 {
        uint: U256,
        bytes: U28,
        p: "00000000d7c134aa264366862a18302575d1d787b09f075797da89f57ec8c0ff",
        p_generator: 3,
        n: "00000000d7c134aa264366862a18302575d0fb98d116bc4b6ddebca3a5a7939f",
        n_generator: 3,
        a: "68a5e62ca9ce6c1c299803a6c1530b514e182ad8b0042a59cad29f43",
        b: "2580f63ccfe44138870713b1a92369e33e2135d266dbb372386c400b",
        gx: "0d9029ad2c7e5cf4340823b2a87dc68c9e4ce3174c1e6efdee12c07d",
        gy: "58aa56f772c0726f24c6b89e4ecdac24354b9e99caa3f6d3761402cd",
        arithmetic: EquationAIsGeneric,
    }
}

curve! {
    /// brainpoolP224t1 (RFC 5639 §3.3 (p from brainpoolP224r1)).
    BrainpoolP224t1 in bp224t1 {
        uint: U256,
        bytes: U28,
        p: "00000000d7c134aa264366862a18302575d1d787b09f075797da89f57ec8c0ff",
        p_generator: 3,
        n: "00000000d7c134aa264366862a18302575d0fb98d116bc4b6ddebca3a5a7939f",
        n_generator: 3,
        a: "d7c134aa264366862a18302575d1d787b09f075797da89f57ec8c0fc",
        b: "4b337d934104cd7bef271bf60ced1ed20da14c08b3bb64f18a60888d",
        gx: "6ab1e344ce25ff3896424e7ffe14762ecb49f8928ac0c76029b4d580",
        gy: "0374e9f5143e568cd23f3f4d7c0d4b1e41c8cc0d1c6abd5f1a46db4c",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// brainpoolP320r1 (RFC 5639 §3.5).
    BrainpoolP320r1 in bp320r1 {
        uint: U384,
        bytes: U40,
        p: "0000000000000000d35e472036bc4fb7e13c785ed201e065f98fcfa6f6f40def4f92b9ec7893ec28fcd412b1f1b32e27",
        p_generator: 5,
        n: "0000000000000000d35e472036bc4fb7e13c785ed201e065f98fcfa5b68f12a32d482ec7ee8658e98691555b44c59311",
        n_generator: 3,
        a: "3ee30b568fbab0f883ccebd46d3f3bb8a2a73513f5eb79da66190eb085ffa9f492f375a97d860eb4",
        b: "520883949dfdbc42d3ad198640688a6fe13f41349554b49acc31dccd884539816f5eb4ac8fb1f1a6",
        gx: "43bd7e9afb53d8b85289bcc48ee5bfe6f20137d10a087eb6e7871e2a10a599c710af8d0d39e20611",
        gy: "14fdd05545ec1cc8ab4093247f77275e0743ffed117182eaa9c77877aaac6ac7d35245d1692e8ee1",
        arithmetic: EquationAIsGeneric,
    }
}

curve! {
    /// brainpoolP320t1 (RFC 5639 §3.5 (p from brainpoolP320r1)).
    BrainpoolP320t1 in bp320t1 {
        uint: U384,
        bytes: U40,
        p: "0000000000000000d35e472036bc4fb7e13c785ed201e065f98fcfa6f6f40def4f92b9ec7893ec28fcd412b1f1b32e27",
        p_generator: 5,
        n: "0000000000000000d35e472036bc4fb7e13c785ed201e065f98fcfa5b68f12a32d482ec7ee8658e98691555b44c59311",
        n_generator: 3,
        a: "d35e472036bc4fb7e13c785ed201e065f98fcfa6f6f40def4f92b9ec7893ec28fcd412b1f1b32e24",
        b: "a7f561e038eb1ed560b3d147db782013064c19f27ed27c6780aaf77fb8a547ceb5b4fef422340353",
        gx: "925be9fb01afc6fb4d3e7d4990010f813408ab106c4f09cb7ee07868cc136fff3357f624a21bed52",
        gy: "63ba3a7a27483ebf6671dbef7abb30ebee084e58a0b077ad42a5a0989d1ee71b1b9bc0455fb0d2c3",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// brainpoolP512r1 (RFC 5639 §3.7).
    BrainpoolP512r1 in bp512r1 {
        uint: U512,
        bytes: U64,
        p: "aadd9db8dbe9c48b3fd4e6ae33c9fc07cb308db3b3c9d20ed6639cca703308717d4d9b009bc66842aecda12ae6a380e62881ff2f2d82c68528aa6056583a48f3",
        p_generator: 2,
        n: "aadd9db8dbe9c48b3fd4e6ae33c9fc07cb308db3b3c9d20ed6639cca70330870553e5c414ca92619418661197fac10471db1d381085ddaddb58796829ca90069",
        n_generator: 7,
        a: "7830a3318b603b89e2327145ac234cc594cbdd8d3df91610a83441caea9863bc2ded5d5aa8253aa10a2ef1c98b9ac8b57f1117a72bf2c7b9e7c1ac4d77fc94ca",
        b: "3df91610a83441caea9863bc2ded5d5aa8253aa10a2ef1c98b9ac8b57f1117a72bf2c7b9e7c1ac4d77fc94cadc083e67984050b75ebae5dd2809bd638016f723",
        gx: "81aee4bdd82ed9645a21322e9c4c6a9385ed9f70b5d916c1b43b62eef4d0098eff3b1f78e2d0d48d50d1687b93b97d5f7c6d5047406a5e688b352209bcb9f822",
        gy: "7dde385d566332ecc0eabfa9cf7822fdf209f70024a57b1aa000c55b881f8111b2dcde494a5f485e5bca4bd88a2763aed1ca2b2fa8f0540678cd1e0f3ad80892",
        arithmetic: EquationAIsGeneric,
    }
}

curve! {
    /// brainpoolP512t1 (RFC 5639 §3.7 (p from brainpoolP512r1)).
    BrainpoolP512t1 in bp512t1 {
        uint: U512,
        bytes: U64,
        p: "aadd9db8dbe9c48b3fd4e6ae33c9fc07cb308db3b3c9d20ed6639cca703308717d4d9b009bc66842aecda12ae6a380e62881ff2f2d82c68528aa6056583a48f3",
        p_generator: 2,
        n: "aadd9db8dbe9c48b3fd4e6ae33c9fc07cb308db3b3c9d20ed6639cca70330870553e5c414ca92619418661197fac10471db1d381085ddaddb58796829ca90069",
        n_generator: 7,
        a: "aadd9db8dbe9c48b3fd4e6ae33c9fc07cb308db3b3c9d20ed6639cca703308717d4d9b009bc66842aecda12ae6a380e62881ff2f2d82c68528aa6056583a48f0",
        b: "7cbbbcf9441cfab76e1890e46884eae321f70c0bcb4981527897504bec3e36a62bcdfa2304976540f6450085f2dae145c22553b465763689180ea2571867423e",
        gx: "640ece5c12788717b9c1ba06cbc2a6feba85842458c56dde9db1758d39c0313d82ba51735cdb3ea499aa77a7d6943a64f7a3f25fe26f06b51baa2696fa9035da",
        gy: "5b534bd595f5af0fa2c892376c84ace1bb4e3019b71634c01131159cae03cee9d9932184beef216bd71df2dadf86a627306ecff96dbb8bace198b61e00f8b332",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// x962P192v2 (Windows' own bytes, run r1 `eccblob-curve-params-x962P192v2` (no fetchable document; D618 item 2)).
    X962P192v2 in x962_p192v2 {
        uint: U192,
        bytes: U24,
        p: "fffffffffffffffffffffffffffffffeffffffffffffffff",
        p_generator: 11,
        n: "fffffffffffffffffffffffe5fb1a724dc80418648d8dd31",
        n_generator: 7,
        a: "fffffffffffffffffffffffffffffffefffffffffffffffc",
        b: "cc22d6dfb95c6b25e49c0d6364a4e5980c393aa21668d953",
        gx: "eea2bae7e1497842f2de7769cfe9c989c072ad696f48034a",
        gy: "6574d11d69b6ec7a672bb82a083df2f2b0847de970b2de15",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// x962P192v3 (Windows' own bytes, run r1 `eccblob-curve-params-x962P192v3` (no fetchable document; D618 item 2)).
    X962P192v3 in x962_p192v3 {
        uint: U192,
        bytes: U24,
        p: "fffffffffffffffffffffffffffffffeffffffffffffffff",
        p_generator: 11,
        n: "ffffffffffffffffffffffff7a62d031c83f4294f640ec13",
        n_generator: 2,
        a: "fffffffffffffffffffffffffffffffefffffffffffffffc",
        b: "22123dc2395a05caa7423daeccc94760a7d462256bd56916",
        gx: "7d29778100c65a1da1783716588dce2b8b4aee8e228f1896",
        gy: "38a90f22637337334b49dcb66a6dc8f9978aca7648a943b0",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// x962P239v1 (Windows' own bytes, run r1 `eccblob-curve-params-x962P239v1` (no fetchable document; D618 item 2)).
    X962P239v1 in x962_p239v1 {
        uint: U256,
        bytes: U30,
        p: "00007fffffffffffffffffffffff7fffffffffff8000000000007fffffffffff",
        p_generator: 11,
        n: "00007fffffffffffffffffffffff7fffff9e5e9a9f5d9071fbd1522688909d0b",
        n_generator: 2,
        a: "7fffffffffffffffffffffff7fffffffffff8000000000007ffffffffffc",
        b: "6b016c3bdcf18941d0d654921475ca71a9db2fb27d1d37796185c2942c0a",
        gx: "0ffa963cdca8816ccc33b8642bedf905c3d358573d3f27fbbd3b3cb9aaaf",
        gy: "7debe8e4e90a5dae6e4054ca530ba04654b36818ce226b39fccb7b02f1ae",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// x962P239v2 (Windows' own bytes, run r1 `eccblob-curve-params-x962P239v2` (no fetchable document; D618 item 2)).
    X962P239v2 in x962_p239v2 {
        uint: U256,
        bytes: U30,
        p: "00007fffffffffffffffffffffff7fffffffffff8000000000007fffffffffff",
        p_generator: 11,
        n: "00007fffffffffffffffffffffff800000cfa7e8594377d414c03821bc582063",
        n_generator: 2,
        a: "7fffffffffffffffffffffff7fffffffffff8000000000007ffffffffffc",
        b: "617fab6832576cbbfed50d99f0249c3fee58b94ba0038c7ae84c8c832f2c",
        gx: "38af09d98727705120c921bb5e9e26296a3cdcf2f35757a0eafd87b830e7",
        gy: "5b0125e4dbea0ec7206da0fc01d9b081329fb555de6ef460237dff8be4ba",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// x962P239v3 (Windows' own bytes, run r1 `eccblob-curve-params-x962P239v3` (no fetchable document; D618 item 2)).
    X962P239v3 in x962_p239v3 {
        uint: U256,
        bytes: U30,
        p: "00007fffffffffffffffffffffff7fffffffffff8000000000007fffffffffff",
        p_generator: 11,
        n: "00007fffffffffffffffffffffff7fffff975deb41b3a6057c3c432146526551",
        n_generator: 3,
        a: "7fffffffffffffffffffffff7fffffffffff8000000000007ffffffffffc",
        b: "255705fa2a306654b1f4cb03d6a750a30c250102d4988717d9ba15ab6d3e",
        gx: "6768ae8e18bb92cfcf005c949aa2c6d94853d0e660bbf854b1c9505fe95a",
        gy: "1607e6898f390c06bc1d552bad226f3b6fcfe48b6e818499af18e3ed6cf3",
        arithmetic: EquationAIsMinusThree,
    }
}

curve! {
    /// ec192wapi (Windows' own bytes, run r1 `eccblob-curve-params-ec192wapi` (no fetchable document; D618 item 2)).
    Ec192Wapi in ec192wapi {
        uint: U192,
        bytes: U24,
        p: "bdb6f4fe3e8b1d9e0da8c0d46f4c318cefe4afe3b6b8551f",
        p_generator: 11,
        n: "bdb6f4fe3e8b1d9e0da8c0d40fc962195dfae76f56564677",
        n_generator: 5,
        a: "bb8e5e8fbc115e139fe6a814fe48aaa6f0ada1aa5df91985",
        b: "1854bebdc31b21b7aefc80ab0ecd10d5b1b3308e6dbf11c1",
        gx: "4ad5f7048de709ad51236de65e4d4b482c836dc6e4106640",
        gy: "02bb3a02d4aaadacae24817a4ca3a1b014b5270432db27d2",
        arithmetic: EquationAIsGeneric,
    }
}
// END generated
