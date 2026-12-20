//! `tanhgamma2` (colour.md, "Imagery: tanh, Then Gamma 2"): every code of every depth survives decode → encode, black is black, diffuse white and the top code sit where the spec says, the shadows are plain gamma 2, and it is not `gamma2tanh`.

use vsf::colour::convert::*;
use vsf::visual::Encoding;

#[test]
fn every_8_bit_code_round_trips() {
    for c in 0..=255u8 {
        assert_eq!(delinearize_tanhgamma2_u8_f32(linearize_tanhgamma2_u8_f32(c)), c, "code {c}");
    }
}

#[test]
fn every_16_bit_code_round_trips() {
    for c in 0..=65535u16 {
        assert_eq!(delinearize_tanhgamma2_u16_f32(linearize_tanhgamma2_u16_f32(c)), c, "code {c}");
    }
}

#[test]
fn every_10_and_12_bit_code_round_trips() {
    for bits in [10u32, 12] {
        for c in 0..(1u32 << bits) {
            assert_eq!(delinearize_tanhgamma2_bits_f32(linearize_tanhgamma2_bits_f32(c, bits), bits), c, "{bits}-bit code {c}");
        }
    }
}

#[test]
fn black_white_and_headroom() {
    assert_eq!(linearize_tanhgamma2_u8_f32(0), 0.);
    assert_eq!(delinearize_tanhgamma2_u8_f32(0.), 0);
    // Diffuse white (linear 1.0) encodes to √tanh(1) = 0.8727, code 223 of 256; twice white is code 251.
    assert_eq!(delinearize_tanhgamma2_u8_f32(1.), 223);
    assert_eq!(delinearize_tanhgamma2_u8_f32(2.), 251);
    // The top 8-bit code starts at atanh((255/256)²), 2.77 times white: "everything from 2.8 times white up".
    let top = linearize_tanhgamma2_u8_f32(255);
    assert!((top - 2.77).abs() < 0.01, "8-bit top code decodes to {top}");
    for bits in [10u32, 12, 16] {
        assert!(linearize_tanhgamma2_bits_f32((1 << bits) - 1, bits).is_finite(), "{bits}-bit top code is finite");
    }
    // Anything brighter than the top code still encodes, to the top code.
    assert_eq!(delinearize_tanhgamma2_u8_f32(1e6), 255);
    assert_eq!(delinearize_tanhgamma2_u16_f32(1e6), 65535);
    assert_eq!(delinearize_tanhgamma2_bits_f32(1e6, 12), 4095);
}

#[test]
fn decode_is_strictly_increasing() {
    let mut last = -1.;
    for c in 0..=65535u16 {
        let l = linearize_tanhgamma2_u16_f32(c);
        assert!(l > last, "code {c}");
        last = l;
    }
}

#[test]
fn shadows_are_gamma_2() {
    // tanh(x) ≈ x near zero, so the darkest codes decode within a percent of plain gamma 2.
    for c in 1..=16u8 {
        let t = linearize_tanhgamma2_u8_f32(c);
        let g = linearize_gamma2_u8_f32(c);
        assert!((t / g - 1.).abs() < 0.01, "code {c}: tanhgamma2 {t} vs gamma2 {g}");
    }
}

#[test]
fn it_is_not_gamma2tanh() {
    // The same two steps in the other order are another curve: white sits 29 codes apart, and a reader that takes one for the other is visibly wrong there.
    assert_eq!(delinearize_gamma2tanh_u8_f32(1.), 194);
    assert_eq!(delinearize_tanhgamma2_u8_f32(1.), 223);
    assert!(linearize_gamma2tanh_u8_f32(223) > 1.7);
    assert!(linearize_tanhgamma2_u8_f32(194) < 0.7);
}

#[test]
fn the_vocabulary_decodes_as_the_free_functions() {
    for c in 0..=255u32 {
        assert_eq!(Encoding::TanhGamma2.light(c, 8), linearize_tanhgamma2_u8_f32(c as u8));
    }
    assert!(Encoding::TanhGamma2.light_f32(1.).is_finite());
    assert!(vsf::builders::compressed_image_encoded(vec![0; 4], Encoding::TanhGamma2).is_ok());
}

#[cfg(feature = "spirix")]
#[test]
fn s44_matches_f32() {
    use spirix::ScalarF4E4 as S44;
    for c in 0..=255u8 {
        let s = linearize_tanhgamma2_u8_s44(c);
        let f = linearize_tanhgamma2_u8_f32(c);
        let sf: f32 = s.into();
        assert!((sf - f).abs() <= f * 1e-3, "code {c}: S44 {sf} vs f32 {f}");
        assert_eq!(delinearize_tanhgamma2_u8_s44(s), c, "S44 code {c} round trip");
    }
    for c in 0..=65535u16 {
        let r = delinearize_tanhgamma2_u16_s44(linearize_tanhgamma2_u16_s44(c));
        assert!((r as i32 - c as i32).abs() <= 1, "S44 16-bit code {c} came back {r}");
    }
    let black: f32 = linearize_tanhgamma2_u8_s44(0).into();
    assert_eq!(black, 0.);
    assert_eq!(delinearize_tanhgamma2_u8_s44(S44::ONE), 223, "diffuse white");
}
