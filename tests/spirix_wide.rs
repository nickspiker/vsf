//! Spirix values past the primitive rungs (`s8E`–`sZE`, `c8E`–`cZE`, E in `4`–`7`): bytes, narrowing at write, exact read-back, and the reader's refusals.
#![cfg(feature = "spirix")]

use spirix::*;
use vsf::types::{WideCircle, WideExponent, WideMismatch, WideScalar};
use vsf::{parse, VsfType};

fn decode(bytes: &[u8]) -> VsfType {
    let mut pointer = 0;
    let value = parse(bytes, &mut pointer).expect("parses");
    assert_eq!(pointer, bytes.len(), "the reader stops at the value's end");
    value
}

fn scalar_bits<F: Integer, E: Integer>(a: &Scalar<F, E>, b: &Scalar<F, E>) -> bool {
    a.fraction == b.fraction && a.exponent == b.exponent
}

/// Every rung Spirix builds, at every exponent width: the bytes are the markers, the fraction and the exponent, and the value reads back bit for bit.
macro_rules! every_rung_round_trips {
    ($($F:ident $marker:literal),*) => {$(
        every_rung_round_trips!(@e $F $marker, i16 b'4', i32 b'5', i64 b'6', i128 b'7');
    )*};
    (@e $F:ident $marker:literal, $($E:ident $e:literal),*) => {$({
        type S = Scalar<$F, $E>;
        type C = Circle<$F, $E>;
        let fraction_bytes = std::mem::size_of::<$F>();
        let exponent_bytes = std::mem::size_of::<$E>();
        // A third fills every limb, so nothing narrows.
        for value in [S::ONE / S::from(3), S::from(-7) / S::from(3), S::PI, S::INFINITY] {
            let bytes = VsfType::s_wide(value.into()).flatten();
            assert_eq!(&bytes[..3], &[b's', $marker, $e]);
            assert_eq!(bytes.len(), 3 + fraction_bytes + exponent_bytes);
            let VsfType::s_wide(wide) = decode(&bytes) else { panic!("not a wide scalar") };
            let back = S::try_from(&wide).unwrap();
            assert!(scalar_bits(&back, &value), "{} read back as {}", value, back);
        }
        for value in [C::from((1, -2)) / C::from(3), C::PI / C::from((3, 7)), C::INFINITY] {
            let bytes = VsfType::c_wide(value.into()).flatten();
            assert_eq!(&bytes[..3], &[b'c', $marker, $e]);
            assert_eq!(bytes.len(), 3 + 2 * fraction_bytes + exponent_bytes);
            let VsfType::c_wide(wide) = decode(&bytes) else { panic!("not a wide circle") };
            let back = C::try_from(&wide).unwrap();
            assert!(back.real == value.real && back.imaginary == value.imaginary && back.exponent == value.exponent);
        }
    })*};
}

#[test]
fn every_built_rung_round_trips() {
    every_rung_round_trips!(F8 b'8', F9 b'9', FA b'A', FB b'B', FC b'C');
}

#[test]
fn the_bytes_are_big_endian_fraction_then_exponent() {
    // 1.0 at F8E4: fraction 1000…0 (a Scalar's sign is implicit, so the leading one is the top bit), then the stored exponent.
    let bytes = VsfType::s_wide(ScalarF8E4::ONE.into()).flatten();
    let mut expected = vec![b's', b'8', b'4', 0x80];
    expected.extend_from_slice(&[0; 31]);
    expected.extend_from_slice(&ScalarF8E4::ONE.exponent.to_be_bytes());
    assert_eq!(bytes, expected);
    // And they are the primitive rung's bytes, extended: the same value at F7E4 is the same prefix.
    let primitive = VsfType::s74(ScalarF7E4::ONE).flatten();
    assert_eq!(&primitive[3..19], &bytes[3..19]);
    assert_eq!(&primitive[19..], &bytes[35..]);
}

#[test]
fn a_value_is_written_at_the_narrowest_rung_that_holds_it() {
    // −1.5 has one significant limb; from a 4096-bit type it is written at 256 bits, the first rung of this variant.
    let value = ScalarFCE6::from(-1.5);
    let bytes = VsfType::s_wide(value.into()).flatten();
    assert_eq!(&bytes[..3], b"s86");
    assert_eq!(bytes.len(), 3 + 32 + 8);
    let VsfType::s_wide(wide) = decode(&bytes) else { panic!() };
    assert_eq!(wide.fraction_marker(), 8);
    // Read back at the width it came from, at a width between, and at its own: all the same number, bit for bit against Spirix's own widening.
    assert!(scalar_bits(&ScalarFCE6::try_from(&wide).unwrap(), &value));
    assert!(scalar_bits(&ScalarFAE6::try_from(&wide).unwrap(), &ScalarFAE6::from(-1.5)));
    assert!(scalar_bits(&ScalarF8E6::try_from(&wide).unwrap(), &ScalarF8E6::from(-1.5)));

    // A value needing 512 bits stops there.
    let third_512 = ScalarFBE6::from(&(ScalarF9E6::ONE / ScalarF9E6::from(3)));
    let wide = WideScalar::from(third_512);
    assert_eq!(wide.fraction_marker(), 9);
    assert!(scalar_bits(&ScalarFBE6::try_from(&wide).unwrap(), &third_512));

    // Zero and the escaped classes narrow (their pattern is in the top bits); infinity is all ones and keeps its width, and one read into a wider type is all ones there too.
    assert_eq!(WideScalar::from(ScalarFAE6::ZERO).fraction_marker(), 8);
    let mut exploded = ScalarFAE4::TWO;
    for _ in 0..1 << 4 {
        exploded = exploded.square();
    }
    let wide = WideScalar::from(exploded);
    assert_eq!(wide.fraction_marker(), 8);
    assert!(ScalarFAE4::try_from(&wide).unwrap().exploded());
    assert!(scalar_bits(&ScalarFAE4::try_from(&wide).unwrap(), &exploded));
    assert_eq!(WideScalar::from(ScalarFAE6::INFINITY).fraction_marker(), 0xA);
    let infinity = ScalarFAE6::try_from(&WideScalar::from(ScalarF8E6::INFINITY)).unwrap();
    assert!(scalar_bits(&infinity, &ScalarFAE6::INFINITY));

    // A Circle narrows only as far as both components allow.
    let lopsided = CircleFAE6 { real: CircleFAE6::ONE.real, imaginary: (ScalarFAE6::ONE / ScalarFAE6::from(3)).fraction >> 2usize, exponent: CircleFAE6::ONE.exponent };
    assert_eq!(WideCircle::from(lopsided).fraction_marker(), 0xA);
    assert_eq!(WideCircle::from(CircleFAE6::from((3, -4))).fraction_marker(), 8);
    let infinity = CircleF9E6::try_from(&WideCircle::from(CircleF8E6::INFINITY)).unwrap();
    assert!(infinity.is_infinite() && infinity.real == CircleF9E6::INFINITY.real && infinity.imaginary == CircleF9E6::INFINITY.imaginary);
}

#[test]
fn a_wrong_width_is_refused_not_converted() {
    let wide = WideScalar::from(ScalarF9E6::ONE / ScalarF9E6::from(3));
    assert_eq!(ScalarF8E6::try_from(&wide).err(), Some(WideMismatch::Fraction { held: 9, wanted: 8 }));
    assert_eq!(ScalarF9E5::try_from(&wide).err(), Some(WideMismatch::Exponent { held: 6, wanted: 5 }));
    assert!(ScalarFAE6::try_from(&wide).is_ok());
}

#[test]
fn rungs_past_the_arithmetic_still_carry() {
    // FD (8192 bits) has no Spirix arithmetic behind it yet; the format carries it all the same.
    let limbs: Vec<u64> = (0..1u64 << 7).map(|i| i.wrapping_mul(0x9E3779B97F4A7C15) | 1).collect();
    let wide = WideScalar::new(&limbs, WideExponent::E5(-12345));
    assert_eq!(wide.fraction_marker(), 0xD);
    let bytes = VsfType::s_wide(wide.clone()).flatten();
    assert_eq!(&bytes[..3], b"sD5");
    assert_eq!(bytes.len(), 3 + (1 << 10) + 4);
    assert_eq!(decode(&bytes), VsfType::s_wide(wide.clone()));
    assert!(format!("{wide}").contains("stored exponent -12345"));
}

#[test]
fn the_reader_holds_a_claimed_width_to_the_bytes_present() {
    // `sZ7` claims a 2^32-byte fraction; with a handful of bytes behind it that is an error, not an allocation and not a panic.
    for claim in [&b"sZ7"[..], b"cZ7", b"s86", b"cC3"] {
        let mut bytes = claim.to_vec();
        bytes.extend_from_slice(&[0xAB; 20]);
        let mut pointer = 0;
        assert!(parse(&bytes, &mut pointer).is_err(), "{:?}", std::str::from_utf8(claim));
    }
    // One byte short of a real value.
    let bytes = VsfType::s_wide((ScalarF8E6::ONE / ScalarF8E6::from(3)).into()).flatten();
    let mut pointer = 0;
    assert!(parse(&bytes[..bytes.len() - 1], &mut pointer).is_err());
}

#[test]
fn no_exponent_past_seven_and_no_other_marker() {
    // E stops at 7 on every rung, the primitive ones included; past the primitive rungs it starts at 4, since an 8-bit exponent cannot count that fraction's bits; lowercase and punctuation are no markers.
    for claim in [&b"s88"[..], b"s83", b"c93", b"sZ3", b"s8Z", b"s78", b"c98", b"s8a", b"sa6", b"s:6", b"s82", b"s[6"] {
        let mut bytes = claim.to_vec();
        bytes.extend_from_slice(&[0; 1 << 10]);
        let mut pointer = 0;
        assert!(parse(&bytes, &mut pointer).is_err(), "{:?}", std::str::from_utf8(claim));
    }
}

#[test]
fn display_is_the_spirix_type_own() {
    let third = ScalarF8E6::ONE / ScalarF8E6::from(3);
    assert_eq!(format!("{}", VsfType::s_wide(third.into())), format!("{third}"));
    let z = CircleF9E4::from((3, -4));
    // Narrowed to 256 bits on the way in, so it prints as that rung does.
    assert_eq!(format!("{}", VsfType::c_wide(z.into())), format!("{}", CircleF8E4::from((3, -4))));
}
