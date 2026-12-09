//! The carriers for `f4` (IEEE 754 binary16) and `f7` (IEEE 754 binary128).
//!
//! Stable Rust has no `f16` or `f128`, so each value is carried as its raw bits: [`F16`] holds a `u16`, [`F128`] a `u128`. The bits are the value: nothing is rounded on the way in or out of a file, and a NaN keeps its payload. The conversions to and from `f32` and `f64` are written here, with no dependency, and each one says whether it can lose anything:
//!
//! - widening is always exact: every binary16 is an `f32` and an `f64`, and every `f32` and `f64` is a binary128;
//! - narrowing rounds to nearest, ties to even, as IEEE 754 does by default: `F16::from_f32`, `F16::from_f64`, `F128::to_f64`, `F128::to_f32`. The `try_` forms answer `None` in place of rounding.
//!
//! No arithmetic is offered: a program that computes in these widths does so on its own hardware types (a GPU's half, a platform's quad) and hands the bits over.

use core::fmt;

/// An IEEE 754 binary interchange format: the widths of its exponent and of its trailing significand.
#[derive(Clone, Copy)]
struct Format {
    exponent_bits: u32,
    mantissa_bits: u32,
}

const BINARY16: Format = Format { exponent_bits: 5, mantissa_bits: 10 };
const BINARY32: Format = Format { exponent_bits: 8, mantissa_bits: 23 };
const BINARY64: Format = Format { exponent_bits: 11, mantissa_bits: 52 };
const BINARY128: Format = Format { exponent_bits: 15, mantissa_bits: 112 };

/// Re-encode `bits` from one binary format into another, rounding to nearest with ties to even. The second answer is whether the result is the same number (for a NaN, whether its payload survived).
fn convert(bits: u128, from: Format, to: Format) -> (u128, bool) {
    let sign = (bits >> (from.exponent_bits + from.mantissa_bits)) & 1;
    let exponent_all = (1u128 << from.exponent_bits) - 1;
    let exponent = (bits >> from.mantissa_bits) & exponent_all;
    let mantissa = bits & ((1u128 << from.mantissa_bits) - 1);
    let to_sign = sign << (to.exponent_bits + to.mantissa_bits);
    let to_exponent_all = (1u128 << to.exponent_bits) - 1;
    let to_infinity = to_sign | (to_exponent_all << to.mantissa_bits);

    if exponent == exponent_all {
        if mantissa == 0 {
            return (to_infinity, true);
        }
        // A NaN: the payload keeps its leading bits (the quiet bit first), so widening then narrowing restores it.
        let (payload, kept) = if to.mantissa_bits >= from.mantissa_bits {
            (mantissa << (to.mantissa_bits - from.mantissa_bits), true)
        } else {
            let drop = from.mantissa_bits - to.mantissa_bits;
            (mantissa >> drop, mantissa & ((1u128 << drop) - 1) == 0)
        };
        // A payload whose kept bits are all zero would read as infinity: it becomes the quiet NaN.
        let payload = if payload == 0 { 1u128 << (to.mantissa_bits - 1) } else { payload };
        return (to_infinity | payload, kept);
    }
    if exponent == 0 && mantissa == 0 {
        return (to_sign, true);
    }

    // The value is `significand * 2^scale`, the significand an integer.
    let bias = (1i32 << (from.exponent_bits - 1)) - 1;
    let (significand, scale) = if exponent == 0 {
        (mantissa, 1 - bias - from.mantissa_bits as i32)
    } else {
        (mantissa | (1u128 << from.mantissa_bits), exponent as i32 - bias - from.mantissa_bits as i32)
    };
    let top = 127 - significand.leading_zeros() as i32;
    let to_bias = (1i32 << (to.exponent_bits - 1)) - 1;
    let to_least = 1 - to_bias;
    // The weight of the result's last place: a normal number's, or the fixed one all subnormals share.
    let value_exponent = scale + top;
    let leading = if value_exponent > to_least { value_exponent } else { to_least };
    let mut quantum = leading - to.mantissa_bits as i32;

    let (mut units, exact) = if scale >= quantum {
        (significand << (scale - quantum) as u32, true)
    } else {
        let shift = (quantum - scale) as u32;
        if shift > 128 {
            (0, false)
        } else if shift == 128 {
            ((significand > 1u128 << 127) as u128, false)
        } else {
            let floor = significand >> shift;
            let rest = significand & ((1u128 << shift) - 1);
            let half = 1u128 << (shift - 1);
            let up = rest > half || (rest == half && floor & 1 == 1);
            (floor + up as u128, rest == 0)
        }
    };

    if units == 0 {
        return (to_sign, false);
    }
    if units < 1u128 << to.mantissa_bits {
        return (to_sign | units, exact);
    }
    if units == 1u128 << (to.mantissa_bits + 1) {
        units >>= 1;
        quantum += 1;
    }
    let field = quantum + to.mantissa_bits as i32 + to_bias;
    if field >= to_exponent_all as i32 {
        return (to_infinity, false);
    }
    (to_sign | ((field as u128) << to.mantissa_bits) | (units - (1u128 << to.mantissa_bits)), exact)
}

/// IEEE equality over raw bits: a NaN equals nothing, the two zeros are equal, anything else is equal when its bits are.
fn ieee_eq(a: u128, b: u128, format: Format) -> bool {
    let magnitude = (1u128 << (format.exponent_bits + format.mantissa_bits)) - 1;
    let infinity = ((1u128 << format.exponent_bits) - 1) << format.mantissa_bits;
    let nan = |x: u128| x & magnitude > infinity;
    if nan(a) || nan(b) {
        return false;
    }
    a == b || (a | b) & magnitude == 0
}

/// A 16-bit IEEE 754 float (binary16, a half) as its raw bits: the value of an `f4`.
///
/// `==` is IEEE equality (a NaN equals nothing, `+0 == -0`); compare [`F16::to_bits`] for the bits themselves.
#[derive(Clone, Copy, Default)]
pub struct F16(pub u16);

impl F16 {
    /// The value whose bits these are.
    pub const fn from_bits(bits: u16) -> Self {
        F16(bits)
    }

    /// The raw bits: sign, 5 exponent bits, 10 significand bits.
    pub const fn to_bits(self) -> u16 {
        self.0
    }

    /// The nearest half to `x`, ties to even. Not exact in general: a half has 11 significant bits and reaches A#65504; anything past that becomes an infinity, anything below the least subnormal a zero.
    pub fn from_f32(x: f32) -> Self {
        F16(convert(x.to_bits() as u128, BINARY32, BINARY16).0 as u16)
    }

    /// The nearest half to `x`, ties to even. Not exact in general, as [`F16::from_f32`].
    pub fn from_f64(x: f64) -> Self {
        F16(convert(x.to_bits() as u128, BINARY64, BINARY16).0 as u16)
    }

    /// `x` as a half when a half holds exactly that number (for a NaN, its whole payload); `None` otherwise.
    pub fn try_from_f32(x: f32) -> Option<Self> {
        let (bits, exact) = convert(x.to_bits() as u128, BINARY32, BINARY16);
        exact.then_some(F16(bits as u16))
    }

    /// `x` as a half when a half holds exactly that number; `None` otherwise.
    pub fn try_from_f64(x: f64) -> Option<Self> {
        let (bits, exact) = convert(x.to_bits() as u128, BINARY64, BINARY16);
        exact.then_some(F16(bits as u16))
    }

    /// This value as an `f32`. Always exact.
    pub fn to_f32(self) -> f32 {
        f32::from_bits(convert(self.0 as u128, BINARY16, BINARY32).0 as u32)
    }

    /// This value as an `f64`. Always exact.
    pub fn to_f64(self) -> f64 {
        f64::from_bits(convert(self.0 as u128, BINARY16, BINARY64).0 as u64)
    }

    pub fn is_nan(self) -> bool {
        self.0 & 0x7FFF > 0x7C00
    }
}

impl PartialEq for F16 {
    fn eq(&self, other: &Self) -> bool {
        ieee_eq(self.0 as u128, other.0 as u128, BINARY16)
    }
}

impl fmt::Debug for F16 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.to_f32())
    }
}

impl fmt::Display for F16 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_f32())
    }
}

/// A 128-bit IEEE 754 float (binary128, a quad) as its raw bits: the value of an `f7`.
///
/// `==` is IEEE equality (a NaN equals nothing, `+0 == -0`); compare [`F128::to_bits`] for the bits themselves.
#[derive(Clone, Copy, Default)]
pub struct F128(pub u128);

impl F128 {
    /// The value whose bits these are.
    pub const fn from_bits(bits: u128) -> Self {
        F128(bits)
    }

    /// The raw bits: sign, 15 exponent bits, 112 significand bits.
    pub const fn to_bits(self) -> u128 {
        self.0
    }

    /// `x` as a quad. Always exact.
    pub fn from_f32(x: f32) -> Self {
        F128(convert(x.to_bits() as u128, BINARY32, BINARY128).0)
    }

    /// `x` as a quad. Always exact.
    pub fn from_f64(x: f64) -> Self {
        F128(convert(x.to_bits() as u128, BINARY64, BINARY128).0)
    }

    /// The nearest `f64`, ties to even. Not exact in general: a quad has 113 significant bits and an `f64` 53.
    pub fn to_f64(self) -> f64 {
        f64::from_bits(convert(self.0, BINARY128, BINARY64).0 as u64)
    }

    /// The nearest `f32`, ties to even. Not exact in general.
    pub fn to_f32(self) -> f32 {
        f32::from_bits(convert(self.0, BINARY128, BINARY32).0 as u32)
    }

    /// This value as an `f64` when an `f64` holds exactly that number (for a NaN, its whole payload); `None` otherwise.
    pub fn try_to_f64(self) -> Option<f64> {
        let (bits, exact) = convert(self.0, BINARY128, BINARY64);
        exact.then_some(f64::from_bits(bits as u64))
    }

    /// This value as an `f32` when an `f32` holds exactly that number; `None` otherwise.
    pub fn try_to_f32(self) -> Option<f32> {
        let (bits, exact) = convert(self.0, BINARY128, BINARY32);
        exact.then_some(f32::from_bits(bits as u32))
    }

    pub fn is_nan(self) -> bool {
        self.0 & (u128::MAX >> 1) > 0x7FFFu128 << 112
    }
}

impl PartialEq for F128 {
    fn eq(&self, other: &Self) -> bool {
        ieee_eq(self.0, other.0, BINARY128)
    }
}

/// The nearest `f64`, and the bits beside it when that `f64` is not the same number.
impl fmt::Debug for F128 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.try_to_f64() {
            Some(x) => write!(f, "{x:?}"),
            None => write!(f, "~{:?} (bits {:032X})", self.to_f64(), self.0),
        }
    }
}

impl fmt::Display for F128 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator, so the sweep below needs no dependency and repeats exactly.
    fn next(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    /// The conversion is one routine for every pair of widths, so the compiler's own `f64 as f32` and `f32 as f64` check its rounding, its subnormals and its overflow.
    #[test]
    fn agrees_with_the_compiler_between_f32_and_f64() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for round in 0..(1usize << 18) {
            let mut bits = next(&mut state);
            // Every fourth value sits where an f32 is subnormal or overflows; every eighth is a tie or one bit off it.
            if round & 3 == 0 {
                let exponent = [873u64, 880, 896, 897, 1022, 1023, 1150, 1151][(round >> 2) & 7];
                bits = (bits & !(0x7FFu64 << 52)) | (exponent << 52);
            }
            if round & 7 == 1 {
                bits = (bits & !0x3FFF_FFFF) | [0x1000_0000u64, 0x0FFF_FFFF, 0x1000_0001, 0x3000_0000][(round >> 3) & 3];
            }
            let x = f64::from_bits(bits);
            let (narrow, exact) = convert(bits as u128, BINARY64, BINARY32);
            if x.is_nan() {
                assert!(f32::from_bits(narrow as u32).is_nan());
                continue;
            }
            assert_eq!(narrow as u32, (x as f32).to_bits(), "f64 {bits:016X}");
            assert_eq!(exact, (x as f32) as f64 == x, "f64 {bits:016X}");

            let single = f32::from_bits(bits as u32);
            let (wide, exact) = convert(single.to_bits() as u128, BINARY32, BINARY64);
            if single.is_nan() {
                assert!(f64::from_bits(wide as u64).is_nan());
                continue;
            }
            assert_eq!(wide as u64, (single as f64).to_bits(), "f32 {:08X}", bits as u32);
            assert!(exact);
        }
    }

    #[test]
    fn half_known_values() {
        for (x, bits) in [
            (0.0f32, 0x0000u16),
            (-0.0, 0x8000),
            (1.0, 0x3C00),
            (-2.0, 0xC000),
            (0.5, 0x3800),
            (65504.0, 0x7BFF),
            (f32::INFINITY, 0x7C00),
            (f32::NEG_INFINITY, 0xFC00),
            (6.103515625e-5, 0x0400),
            (5.9604644775390625e-8, 0x0001),
            (0.333251953125, 0x3555),
        ] {
            assert_eq!(F16::from_f32(x).to_bits(), bits, "{x}");
            assert_eq!(F16::try_from_f32(x).map(F16::to_bits), Some(bits), "{x}");
            assert_eq!(F16(bits).to_f32().to_bits(), x.to_bits(), "{x}");
            assert_eq!(F16(bits).to_f64().to_bits(), (x as f64).to_bits(), "{x}");
            assert_eq!(F16::from_f64(x as f64).to_bits(), bits, "{x}");
        }
    }

    #[test]
    fn half_rounds_and_says_so() {
        // 0.1 is not a half: the nearest is G#2E66.
        assert_eq!(F16::from_f32(0.1).to_bits(), 0x2E66);
        assert!(F16::try_from_f32(0.1).is_none());
        // Halfway between G#3C00 (1) and G#3C01 goes to the even one; one bit past halfway goes up.
        assert_eq!(F16::from_f32(1.0 + 1.0 / 2048.0).to_bits(), 0x3C00);
        assert_eq!(F16::from_f32(1.0 + 3.0 / 2048.0).to_bits(), 0x3C02);
        assert_eq!(F16::from_f64(1.0 + 1.0 / 2048.0 + 1e-9).to_bits(), 0x3C01);
        // Past the largest half by half a step or more is an infinity; under half the least subnormal is a zero.
        assert_eq!(F16::from_f32(65519.0).to_bits(), 0x7BFF);
        assert_eq!(F16::from_f32(65520.0).to_bits(), 0x7C00);
        assert!(F16::try_from_f32(65520.0).is_none());
        assert_eq!(F16::from_f32(-2.0e-8).to_bits(), 0x8000);
        assert!(F16::try_from_f32(2.0e-8).is_none());
        // A subnormal's last place rounds up into the least normal.
        assert_eq!(F16::from_f64(6.103515625e-5 - 1e-12).to_bits(), 0x0400);
    }

    #[test]
    fn every_half_survives_f32_and_f64() {
        for bits in 0..=u16::MAX {
            let h = F16(bits);
            if h.is_nan() {
                assert!(h.to_f32().is_nan() && h.to_f64().is_nan());
                // The payload rides in the leading bits and comes back.
                assert_eq!(F16::try_from_f32(h.to_f32()).map(F16::to_bits), Some(bits));
                assert_eq!(F16::try_from_f64(h.to_f64()).map(F16::to_bits), Some(bits));
                continue;
            }
            assert_eq!(F16::try_from_f32(h.to_f32()).map(F16::to_bits), Some(bits));
            assert_eq!(F16::try_from_f64(h.to_f64()).map(F16::to_bits), Some(bits));
            assert_eq!(h.to_f32() as f64, h.to_f64());
        }
    }

    #[test]
    fn quad_known_values() {
        for (x, bits) in [
            (0.0f64, 0u128),
            (-0.0, 1u128 << 127),
            (1.0, 0x3FFFu128 << 112),
            (-2.0, 0xC000u128 << 112),
            (f64::INFINITY, 0x7FFFu128 << 112),
            (1.5, (0x3FFFu128 << 112) | (1u128 << 111)),
            // The least f64 subnormal, 2^-1074, is a normal quad.
            (f64::from_bits(1), (16383u128 - 1074) << 112),
        ] {
            assert_eq!(F128::from_f64(x).to_bits(), bits, "{x}");
            assert_eq!(F128(bits).try_to_f64().map(f64::to_bits), Some(x.to_bits()), "{x}");
        }
        assert_eq!(F128::from_f32(1.5).to_bits(), F128::from_f64(1.5).to_bits());
    }

    #[test]
    fn every_f64_survives_a_quad() {
        let mut state = 0x0123_4567_89AB_CDEFu64;
        for _ in 0..(1usize << 16) {
            let bits = next(&mut state);
            let x = f64::from_bits(bits);
            assert_eq!(F128::from_f64(x).try_to_f64().map(f64::to_bits), Some(bits));
            let single = f32::from_bits(bits as u32);
            assert_eq!(F128::from_f32(single).try_to_f32().map(f32::to_bits), Some(single.to_bits()));
        }
    }

    #[test]
    fn quad_rounds_and_says_so() {
        // One bit below an f64's last place: not an f64, and a tie that goes to the even neighbour (1).
        let one = 0x3FFFu128 << 112;
        let tie = F128(one | 1u128 << 59);
        assert!(tie.try_to_f64().is_none());
        assert_eq!(tie.to_f64(), 1.0);
        assert_eq!(F128(one | 1u128 << 59 | 1).to_f64(), 1.0 + f64::EPSILON);
        // The largest quad is far past an f64: an infinity, and said to be inexact.
        let huge = F128((0x7FFEu128 << 112) | (u128::MAX >> 16));
        assert_eq!(huge.to_f64(), f64::INFINITY);
        assert!(huge.try_to_f64().is_none());
        // The least quad subnormal is a zero as an f64.
        assert_eq!(F128(1).to_f64().to_bits(), 0);
        assert!(F128(1).try_to_f64().is_none());
    }

    #[test]
    fn equality_is_ieee() {
        assert_eq!(F16(0x0000), F16(0x8000));
        assert_ne!(F16(0x7E00), F16(0x7E00));
        assert_eq!(F16(0x3C00), F16(0x3C00));
        assert_ne!(F16(0x3C00), F16(0xBC00));
        assert_eq!(F128(0), F128(1u128 << 127));
        assert_ne!(F128(0x7FFF_8u128 << 108), F128(0x7FFF_8u128 << 108));
        assert!(F16(0x7E00).is_nan() && !F16(0x7C00).is_nan());
        assert!(F128(0x7FFF_8u128 << 108).is_nan() && !F128(0x7FFFu128 << 112).is_nan());
    }
}
