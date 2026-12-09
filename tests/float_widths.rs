//! `f4` (IEEE binary16) and `f7` (IEEE binary128): scalars and tensors, carried as their bits in `F16` and `F128`.
//!
//! Round trips that keep every bit (a NaN's payload included), the exact wire bytes, what a schema accepts and refuses, conversions that say when they are exact, and truncated input refused without a panic.

use vsf::schema::{FromVsfType, IntoVsfType, SectionBuilder, SectionSchema, TypeConstraint};
use vsf::{parse, StridedTensor, Tensor, VsfBuilder, VsfType, F128, F16};

const HALVES: [u16; 10] = [0x0000, 0x8000, 0x3C00, 0xBE00, 0x0001, 0x03FF, 0x7BFF, 0x7C00, 0xFC00, 0x7E01];
const PI_QUAD: u128 = 0x4000_921F_B544_42D1_8469_898C_C517_01B8;

fn quads() -> [u128; 8] {
    [0, 1 << 127, 0x3FFF << 112, PI_QUAD, 1, (0x7FFE << 112) | (u128::MAX >> 16), 0x7FFF << 112, (0x7FFF << 112) | 0x1234]
}

fn round_trip(value: &VsfType) -> VsfType {
    let bytes = value.flatten();
    assert_eq!(value.byte_len(), bytes.len());
    let mut ptr = 0;
    let back = parse(&bytes, &mut ptr).unwrap();
    assert_eq!(ptr, bytes.len());
    assert_eq!(back.flatten(), bytes);
    back
}

#[test]
fn scalars_keep_every_bit() {
    for bits in HALVES {
        let bytes = VsfType::f4(F16::from_bits(bits)).flatten();
        // `f`, `4`, then the two bytes, most significant first.
        assert_eq!(bytes, [b'f', b'4', (bits >> 8) as u8, bits as u8]);
        match round_trip(&VsfType::f4(F16::from_bits(bits))) {
            VsfType::f4(back) => assert_eq!(back.to_bits(), bits),
            other => panic!("f4 read back as {other:?}"),
        }
    }
    for bits in quads() {
        let bytes = VsfType::f7(F128::from_bits(bits)).flatten();
        assert_eq!(bytes.len(), 18);
        assert_eq!(&bytes[..2], b"f7");
        assert_eq!(bytes[2..], bits.to_be_bytes());
        match round_trip(&VsfType::f7(F128::from_bits(bits))) {
            VsfType::f7(back) => assert_eq!(back.to_bits(), bits),
            other => panic!("f7 read back as {other:?}"),
        }
    }
}

#[test]
fn tensors_keep_every_bit() {
    let halves: Vec<F16> = HALVES[..8].iter().map(|&b| F16::from_bits(b)).collect();
    let quads: Vec<F128> = quads().iter().map(|&b| F128::from_bits(b)).collect();
    let half_bits = |t: &[F16]| t.iter().map(|x| x.to_bits()).collect::<Vec<u16>>();
    let quad_bits = |t: &[F128]| t.iter().map(|x| x.to_bits()).collect::<Vec<u128>>();

    for shape in [vec![8], vec![2, 4], vec![2, 2, 2]] {
        match round_trip(&VsfType::t_f4(Tensor::new(shape.clone(), halves.clone()))) {
            VsfType::t_f4(t) => assert_eq!((t.shape, half_bits(&t.data)), (shape.clone(), half_bits(&halves))),
            other => panic!("t_f4 read back as {other:?}"),
        }
        match round_trip(&VsfType::t_f7(Tensor::new(shape.clone(), quads.clone()))) {
            VsfType::t_f7(t) => assert_eq!((t.shape, quad_bits(&t.data)), (shape.clone(), quad_bits(&quads))),
            other => panic!("t_f7 read back as {other:?}"),
        }
    }
    match round_trip(&VsfType::q_f4(StridedTensor::new(vec![2, 4], vec![4, 1], halves.clone()))) {
        VsfType::q_f4(t) => assert_eq!((t.shape, t.stride, half_bits(&t.data)), (vec![2, 4], vec![4, 1], half_bits(&halves))),
        other => panic!("q_f4 read back as {other:?}"),
    }
    match round_trip(&VsfType::q_f7(StridedTensor::new(vec![2, 4], vec![4, 1], quads.clone()))) {
        VsfType::q_f7(t) => assert_eq!((t.shape, t.stride, quad_bits(&t.data)), (vec![2, 4], vec![4, 1], quad_bits(&quads))),
        other => panic!("q_f7 read back as {other:?}"),
    }
    // Eight halves are sixteen bytes after the header: half an f5 tensor's.
    let half_len = VsfType::t_f4(Tensor::new(vec![8], halves)).flatten().len();
    let single_len = VsfType::t_f5(Tensor::new(vec![8], vec![0f32; 8])).flatten().len();
    assert_eq!(single_len - half_len, 16);
}

fn samples() -> Vec<VsfType> {
    let halves: Vec<F16> = HALVES[..4].iter().map(|&b| F16::from_bits(b)).collect();
    let quads: Vec<F128> = quads()[..4].iter().map(|&b| F128::from_bits(b)).collect();
    vec![
        VsfType::f4(F16::from_bits(0xBE00)),
        VsfType::f7(F128::from_bits(PI_QUAD)),
        VsfType::t_f4(Tensor::new(vec![4], halves.clone())),
        VsfType::t_f4(Tensor::new(vec![2, 2], halves.clone())),
        VsfType::q_f4(StridedTensor::new(vec![2, 2], vec![2, 1], halves)),
        VsfType::t_f7(Tensor::new(vec![4], quads.clone())),
        VsfType::t_f7(Tensor::new(vec![2, 2], quads.clone())),
        VsfType::q_f7(StridedTensor::new(vec![2, 2], vec![2, 1], quads)),
    ]
}

#[test]
fn truncated_at_every_byte_is_an_error() {
    for value in samples() {
        let bytes = value.flatten();
        for cut in 0..bytes.len() {
            let piece = &bytes[..cut];
            let read = std::panic::catch_unwind(|| parse(piece, &mut 0).is_err()).unwrap_or_else(|_| panic!("{value:?} cut at {cut} panicked"));
            assert!(read, "{value:?} cut at {cut} parsed");
        }
    }
    // A forged element count is refused, not allocated.
    for input in [&b"tn6\xff\xff\xff\xff\xff\xff\xff\xfcf4"[..], b"tn6\xff\xff\xff\xff\xff\xff\xff\xfcf7", b"tn5\x7f\xff\xff\xfff4\x00\x00"] {
        assert!(std::panic::catch_unwind(|| parse(input, &mut 0).is_err()).expect("a forged count panicked"));
    }
    // Widths that do not exist stay errors.
    for input in [&b"f3\x00"[..], b"f8\x00\x00", b"f0", b"tn3\x01f3\x00"] {
        assert!(parse(input, &mut 0).is_err());
    }
}

#[test]
fn a_schema_accepts_them_as_floats_and_nowhere_else() {
    let half = VsfType::f4(F16::from_f32(0.5));
    let quad = VsfType::f7(F128::from_f64(0.5));
    for value in [&half, &quad] {
        assert!(TypeConstraint::AnyFloat.matches(value));
        assert!(TypeConstraint::AnyNumeric.matches(value));
        assert!(TypeConstraint::Any.matches(value));
        for refuses in [TypeConstraint::AnyUnsigned, TypeConstraint::AnySigned, TypeConstraint::AnyInteger, TypeConstraint::AnyComplex, TypeConstraint::AnyString, TypeConstraint::AnyHash] {
            assert!(!refuses.matches(value), "{refuses:?} took {value:?}");
        }
        assert!(!TypeConstraint::Tensor(Box::new(TypeConstraint::AnyFloat)).matches(value));
    }
    for tensor in &samples()[2..] {
        let contiguous = matches!(tensor, VsfType::t_f4(_) | VsfType::t_f7(_));
        assert_eq!(TypeConstraint::Tensor(Box::new(TypeConstraint::AnyFloat)).matches(tensor), contiguous);
        assert_eq!(TypeConstraint::StridedTensor(Box::new(TypeConstraint::AnyFloat)).matches(tensor), !contiguous);
        assert!(!TypeConstraint::AnyFloat.matches(tensor));
    }

    let schema = SectionSchema::new("exposure").field("gain", TypeConstraint::AnyFloat).field("count", TypeConstraint::AnyUnsigned);
    let bytes = schema.build().set("gain", F16::from_f32(1.5)).unwrap().set("count", 3u8).unwrap().encode().unwrap();
    let back = SectionBuilder::parse_strict(schema.clone(), &bytes).unwrap();
    assert_eq!(back.get_value::<F16>("gain").unwrap().to_bits(), 0x3E00);
    assert_eq!(back.get_value::<f32>("gain").unwrap(), 1.5);
    assert!(schema.build().set("count", F16::from_f32(1.5)).is_err());
    assert!(schema.build().set("count", F128::from_f64(1.5)).is_err());
    assert!(schema.build().set("gain", F128::from_bits(PI_QUAD)).is_ok());
}

#[test]
fn conversions_say_when_they_are_exact() {
    // Up is always exact.
    assert_eq!(f32::from_vsf_type(&F16::from_bits(0x3555).into_vsf_type()).unwrap(), 0.333251953125);
    assert_eq!(f64::from_vsf_type(&F16::from_bits(0x0001).into_vsf_type()).unwrap(), 5.960464477539063e-8);
    assert_eq!(F128::from_vsf_type(&VsfType::f6(std::f64::consts::PI)).unwrap().try_to_f64(), Some(std::f64::consts::PI));
    assert_eq!(F128::from_vsf_type(&VsfType::f4(F16::from_bits(0xBE00))).unwrap().to_bits(), F128::from_f64(-1.5).to_bits());
    // Down is taken only when nothing is lost; rounding is the caller's to ask for.
    assert_eq!(f64::from_vsf_type(&VsfType::f7(F128::from_f64(0.1))).unwrap(), 0.1);
    assert!(f64::from_vsf_type(&VsfType::f7(F128::from_bits(PI_QUAD))).is_err());
    assert_eq!(F128::from_bits(PI_QUAD).to_f64(), std::f64::consts::PI);
    assert!(f32::from_vsf_type(&VsfType::f7(F128::from_f64(0.1))).is_err());
    assert!(F16::from_vsf_type(&VsfType::f5(1.0)).is_err());
    assert!(F16::try_from_f64(0.1).is_none());
    assert_eq!(F16::from_f64(0.1).to_bits(), 0x2E66);
}

#[test]
fn a_file_holds_them() {
    let doc = VsfBuilder::new()
        .add_section("frame", vec![("gain".to_string(), VsfType::f4(F16::from_f32(2.0))), ("sum".to_string(), VsfType::f7(F128::from_bits(PI_QUAD))), ("plane".to_string(), VsfType::t_f4(Tensor::new(vec![2, 2], vec![F16::from_f32(0.25); 4])))])
        .build()
        .unwrap();
    let (header, header_end) = vsf::verification::read_verified(&doc, None).unwrap();
    let section = header.primary_section(&doc, header_end).unwrap();
    assert!(matches!(section.get_field("gain").unwrap().values[0], VsfType::f4(x) if x.to_bits() == 0x4000));
    assert!(matches!(section.get_field("sum").unwrap().values[0], VsfType::f7(x) if x.to_bits() == PI_QUAD));
    assert!(matches!(&section.get_field("plane").unwrap().values[0], VsfType::t_f4(t) if t.shape == [2, 2] && t.data.iter().all(|x| x.to_bits() == 0x3400)));
    // The file says which reader it needs: these types arrived with v11.
    assert_eq!(header.backward_compat, 11);
}
