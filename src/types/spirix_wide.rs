//! Spirix values whose fraction is past the primitive rungs: `s8E`–`sZE` and `c8E`–`cZE`, with `E` in `4`–`7`.
//!
//! The markers read as they do on the primitive rungs: `s`, the fraction's width marker, the exponent's width marker. A marker `m` is 2^m bits, so `8` is 256 bits and `Z` (35) is 2^35. The exponent runs from `4` to `7`. It stops at `7` (128 bits) because a wider one is range nothing reaches. It starts at `4` because an exponent has to be able to count its own fraction's bits, and 256 does not fit 8 bits: Spirix builds no such type, and no reader accepts one.
//!
//! The bytes are those of the primitive rungs too: the fraction big-endian (a Circle's real, then its imaginary), then the exponent big-endian.
//!
//! A value here holds the narrowest rung that carries its bits. A fraction is left-aligned, so its low half being zero means the rung below holds it exactly; the rung is halved until that stops or it reaches `8`. Spirix keeps every value at its type's full width in memory; this is where the width becomes the value's own. Reading back into a wider Spirix type restores the dropped zeros, so the round trip is exact, bit for bit. Infinity is the one pattern whose low bits are ones, so it is never narrowed, and one read into a wider type is filled with ones.

use crate::prelude::*;
use spirix::{Circle, Int, Integer, Scalar};

/// Fraction marker of the first rung held here (256 bits). Below it the primitive variants (`s33`–`s77`) carry the value.
pub const WIDE_MARKER_FIRST: u8 = 8;
/// Fraction marker of the last rung (`Z`, 2^35 bits).
pub const WIDE_MARKER_LAST: u8 = 35;
/// log2 of a limb's bits.
const LIMB_LOG: u8 = 6;
/// Limbs of the first rung.
const LIMBS_FIRST: usize = 1 << (WIDE_MARKER_FIRST - LIMB_LOG);
/// Exponent markers a wide value takes, first and last.
pub const WIDE_EXPONENT_FIRST: u8 = 4;
pub const WIDE_EXPONENT_LAST: u8 = 7;

/// The exponent of a wide Spirix value: one of four primitive widths, markers `4`–`7`. The stored bits, as Spirix holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WideExponent {
    E4(i16),
    E5(i32),
    E6(i64),
    E7(i128),
}

impl WideExponent {
    /// The width marker, `4`–`7`.
    pub fn marker(&self) -> u8 {
        match self {
            WideExponent::E4(_) => 4,
            WideExponent::E5(_) => 5,
            WideExponent::E6(_) => 6,
            WideExponent::E7(_) => 7,
        }
    }

    /// Whether this is Spirix's ambiguous exponent (stored zero), under which the fraction's top bits name the class.
    pub fn is_ambiguous(&self) -> bool {
        match *self {
            WideExponent::E4(e) => e == 0,
            WideExponent::E5(e) => e == 0,
            WideExponent::E6(e) => e == 0,
            WideExponent::E7(e) => e == 0,
        }
    }

    pub(crate) fn push_be(&self, flat: &mut Vec<u8>) {
        match self {
            WideExponent::E4(e) => flat.extend_from_slice(&e.to_be_bytes()),
            WideExponent::E5(e) => flat.extend_from_slice(&e.to_be_bytes()),
            WideExponent::E6(e) => flat.extend_from_slice(&e.to_be_bytes()),
            WideExponent::E7(e) => flat.extend_from_slice(&e.to_be_bytes()),
        }
    }

    /// Reads the exponent a marker names from exactly its bytes. The decoder has checked the marker is `4`–`7` and that `bytes` is 2^(marker − 3) long; anything else here is a bug in it, and panics.
    pub(crate) fn from_be(marker: u8, bytes: &[u8]) -> Self {
        match marker {
            4 => WideExponent::E4(i16::from_be_bytes(bytes.try_into().unwrap())),
            5 => WideExponent::E5(i32::from_be_bytes(bytes.try_into().unwrap())),
            6 => WideExponent::E6(i64::from_be_bytes(bytes.try_into().unwrap())),
            7 => WideExponent::E7(i128::from_be_bytes(bytes.try_into().unwrap())),
            _ => unreachable!("exponent marker {marker} reached the wide Spirix reader"),
        }
    }
}

/// A primitive exponent type a limb rung pairs with, `i16`–`i128`.
pub trait ExponentRung: Integer {
    fn wrap(self) -> WideExponent;
    fn unwrap(exponent: WideExponent) -> Option<Self>;
}

macro_rules! exponent_rung {
    ($($t:ty => $v:ident),*) => {$(
        impl ExponentRung for $t {
            fn wrap(self) -> WideExponent {
                WideExponent::$v(self)
            }
            fn unwrap(exponent: WideExponent) -> Option<Self> {
                match exponent {
                    WideExponent::$v(e) => Some(e),
                    _ => None,
                }
            }
        }
    )*};
}
exponent_rung!(i16 => E4, i32 => E5, i64 => E6, i128 => E7);

/// Why a wide value does not go into the Spirix type asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WideMismatch {
    /// The value's exponent is another width than the type's. Convert between Spirix types to change it: that is arithmetic, with escapes, not a relabelling.
    Exponent { held: u8, wanted: u8 },
    /// The value's fraction is wider than the type's. Read it at its own width and narrow in Spirix, where the floor is defined.
    Fraction { held: u8, wanted: u8 },
}

impl core::fmt::Display for WideMismatch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            WideMismatch::Exponent { held, wanted } => write!(f, "Spirix exponent marker {} held, {} wanted", marker_char(*held), marker_char(*wanted)),
            WideMismatch::Fraction { held, wanted } => write!(f, "Spirix fraction marker {} held, wider than {} wanted", marker_char(*held), marker_char(*wanted)),
        }
    }
}

/// A width marker as its wire character: `0`–`9`, then `A`–`Z` for 10–35.
pub fn marker_char(marker: u8) -> char {
    (if marker < 10 { b'0' + marker } else { b'A' + (marker - 10) }) as char
}

/// The width marker a wire byte names, `None` if the byte is no marker.
pub fn marker_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'Z' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Marker of a fraction of `limbs` limbs. `limbs` is a power of two (every constructor here holds that).
fn marker_of(limbs: usize) -> u8 {
    limbs.trailing_zeros() as u8 + LIMB_LOG
}

/// A rung's limb count must be a power of two from the first rung up: anything else is no Spirix type, and a caller that built one has a bug to find.
fn assert_rung(limbs: usize) {
    assert!(limbs.is_power_of_two() && limbs >= LIMBS_FIRST, "{limbs} limbs is no Spirix rung past 7");
}

/// How many limbs the narrowest rung holding every one of `fractions` has. All are the same length, a rung's. Infinity is all ones at whatever width it was built, so its low half is never zero and it keeps its width.
fn narrowest(fractions: &[&[u64]]) -> usize {
    let mut limbs = fractions[0].len();
    while limbs > LIMBS_FIRST {
        let full = fractions[0].len();
        let half = limbs >> 1;
        // The low half of the limbs still kept: [full − limbs, full − half).
        let droppable = fractions.iter().all(|f| f[full - limbs..full - half].iter().all(|&l| l == 0));
        if !droppable {
            break;
        }
        limbs = half;
    }
    limbs
}

/// Whether every limb is all ones: with the ambiguous exponent, Spirix's infinity.
fn all_ones(fraction: &[u64]) -> bool {
    fraction.iter().all(|&l| l == u64::MAX)
}

/// Places `held` (little-endian limbs) at the top of an `L`-limb fraction. The limbs below are zero, or ones when the value is infinity.
fn widen<const L: usize>(held: &[u64], infinity: bool) -> Int<L> {
    let mut limbs = [if infinity { u64::MAX } else { 0 }; L];
    limbs[L - held.len()..].copy_from_slice(held);
    Int(limbs)
}

fn push_fraction_be(flat: &mut Vec<u8>, fraction: &[u64]) {
    for limb in fraction.iter().rev() {
        flat.extend_from_slice(&limb.to_be_bytes());
    }
}

/// Reads a fraction of `limbs` limbs from `bytes`, which the caller has checked is `limbs << 3` long.
fn read_fraction_be(bytes: &[u8], limbs: usize) -> Vec<u64> {
    let mut fraction = vec![0u64; limbs];
    for (limb, chunk) in fraction.iter_mut().rev().zip(bytes.chunks_exact(1 << 3)) {
        *limb = u64::from_be_bytes(chunk.try_into().unwrap());
    }
    fraction
}

/// A Spirix Scalar past the primitive rungs, at the narrowest rung that holds its bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WideScalar {
    /// Little-endian limbs, a power of two of them.
    fraction: Vec<u64>,
    exponent: WideExponent,
}

impl WideScalar {
    /// From a fraction's little-endian limbs and its exponent. Panics unless `fraction` is a rung past 7 (a power of two of limbs, four or more).
    pub fn new(fraction: &[u64], exponent: WideExponent) -> Self {
        assert_rung(fraction.len());
        let limbs = narrowest(&[fraction]);
        Self { fraction: fraction[fraction.len() - limbs..].to_vec(), exponent }
    }

    /// The fraction's width marker, `8`–`Z` as a number (8–35).
    pub fn fraction_marker(&self) -> u8 {
        marker_of(self.fraction.len())
    }

    /// The fraction, little-endian limbs.
    pub fn fraction(&self) -> &[u64] {
        &self.fraction
    }

    pub fn exponent(&self) -> WideExponent {
        self.exponent
    }

    /// The whole value on the wire: `s`, both markers, the fraction, the exponent.
    pub(crate) fn flatten(&self) -> Vec<u8> {
        let mut flat = vec![b's', marker_char(self.fraction_marker()) as u8, marker_char(self.exponent.marker()) as u8];
        push_fraction_be(&mut flat, &self.fraction);
        self.exponent.push_be(&mut flat);
        flat
    }

    /// Reads the bytes after the two markers: exactly `wire_len` of them, which the decoder has checked against the data it holds.
    pub(crate) fn from_wire(fraction_marker: u8, exponent_marker: u8, bytes: &[u8]) -> Self {
        let limbs = 1usize << (fraction_marker - LIMB_LOG);
        let (fraction, exponent) = bytes.split_at(limbs << 3);
        let exponent = WideExponent::from_be(exponent_marker, exponent);
        Self::new(&read_fraction_be(fraction, limbs), exponent)
    }
}

/// A Spirix Circle past the primitive rungs, at the narrowest rung that holds both its components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WideCircle {
    real: Vec<u64>,
    imaginary: Vec<u64>,
    exponent: WideExponent,
}

impl WideCircle {
    /// From the two components' little-endian limbs and their shared exponent. Panics unless both are the same rung past 7.
    pub fn new(real: &[u64], imaginary: &[u64], exponent: WideExponent) -> Self {
        assert_rung(real.len());
        assert!(real.len() == imaginary.len(), "a Circle's components are one width: {} and {} limbs", real.len(), imaginary.len());
        let limbs = narrowest(&[real, imaginary]);
        let from = real.len() - limbs;
        Self { real: real[from..].to_vec(), imaginary: imaginary[from..].to_vec(), exponent }
    }

    pub fn fraction_marker(&self) -> u8 {
        marker_of(self.real.len())
    }

    pub fn real(&self) -> &[u64] {
        &self.real
    }

    pub fn imaginary(&self) -> &[u64] {
        &self.imaginary
    }

    pub fn exponent(&self) -> WideExponent {
        self.exponent
    }

    pub(crate) fn flatten(&self) -> Vec<u8> {
        let mut flat = vec![b'c', marker_char(self.fraction_marker()) as u8, marker_char(self.exponent.marker()) as u8];
        push_fraction_be(&mut flat, &self.real);
        push_fraction_be(&mut flat, &self.imaginary);
        self.exponent.push_be(&mut flat);
        flat
    }

    pub(crate) fn from_wire(fraction_marker: u8, exponent_marker: u8, bytes: &[u8]) -> Self {
        let limbs = 1usize << (fraction_marker - LIMB_LOG);
        let (real, rest) = bytes.split_at(limbs << 3);
        let (imaginary, exponent) = rest.split_at(limbs << 3);
        let exponent = WideExponent::from_be(exponent_marker, exponent);
        Self::new(&read_fraction_be(real, limbs), &read_fraction_be(imaginary, limbs), exponent)
    }
}

/// Bytes after the two markers of a wide Scalar (`components` 1) or Circle (2): the fractions, then the exponent. In `u64` because a `Z` fraction is 2^32 bytes, past a 32-bit `usize`.
pub(crate) fn wire_len(fraction_marker: u8, exponent_marker: u8, components: u64) -> u64 {
    (components << (fraction_marker - 3)) + (1 << (exponent_marker - 3))
}

impl<const L: usize, E: ExponentRung> From<&Scalar<Int<L>, E>> for WideScalar
where
    Int<L>: Integer,
{
    fn from(scalar: &Scalar<Int<L>, E>) -> Self {
        Self::new(&scalar.fraction.0, scalar.exponent.wrap())
    }
}

impl<const L: usize, E: ExponentRung> From<Scalar<Int<L>, E>> for WideScalar
where
    Int<L>: Integer,
{
    fn from(scalar: Scalar<Int<L>, E>) -> Self {
        Self::from(&scalar)
    }
}

impl<const L: usize, E: ExponentRung> TryFrom<&WideScalar> for Scalar<Int<L>, E>
where
    Int<L>: Integer,
{
    type Error = WideMismatch;

    /// Exact: the same bits, with the limbs narrowing dropped put back. Refuses an exponent of another width and a fraction wider than `L` limbs; both are conversions Spirix does, with its own rounding and escapes.
    fn try_from(wide: &WideScalar) -> Result<Self, WideMismatch> {
        assert_rung(L);
        let exponent = E::unwrap(wide.exponent).ok_or(WideMismatch::Exponent { held: wide.exponent.marker(), wanted: (core::mem::size_of::<E>().trailing_zeros() + 3) as u8 })?;
        if wide.fraction.len() > L {
            return Err(WideMismatch::Fraction { held: wide.fraction_marker(), wanted: marker_of(L) });
        }
        let infinity = wide.exponent.is_ambiguous() && all_ones(&wide.fraction);
        Ok(Scalar { fraction: widen(&wide.fraction, infinity), exponent })
    }
}

impl<const L: usize, E: ExponentRung> From<&Circle<Int<L>, E>> for WideCircle
where
    Int<L>: Integer,
{
    fn from(circle: &Circle<Int<L>, E>) -> Self {
        Self::new(&circle.real.0, &circle.imaginary.0, circle.exponent.wrap())
    }
}

impl<const L: usize, E: ExponentRung> From<Circle<Int<L>, E>> for WideCircle
where
    Int<L>: Integer,
{
    fn from(circle: Circle<Int<L>, E>) -> Self {
        Self::from(&circle)
    }
}

impl<const L: usize, E: ExponentRung> TryFrom<&WideCircle> for Circle<Int<L>, E>
where
    Int<L>: Integer,
{
    type Error = WideMismatch;

    /// Exact, as for a Scalar. A Circle's infinity is both components all ones.
    fn try_from(wide: &WideCircle) -> Result<Self, WideMismatch> {
        assert_rung(L);
        let exponent = E::unwrap(wide.exponent).ok_or(WideMismatch::Exponent { held: wide.exponent.marker(), wanted: (core::mem::size_of::<E>().trailing_zeros() + 3) as u8 })?;
        if wide.real.len() > L {
            return Err(WideMismatch::Fraction { held: wide.fraction_marker(), wanted: marker_of(L) });
        }
        let infinity = wide.exponent.is_ambiguous() && all_ones(&wide.real) && all_ones(&wide.imaginary);
        Ok(Circle { real: widen(&wide.real, infinity), imaginary: widen(&wide.imaginary, infinity), exponent })
    }
}

/// Limbs most-significant first, in hex: how a rung with no arithmetic behind it is shown.
fn write_hex(f: &mut core::fmt::Formatter<'_>, fraction: &[u64]) -> core::fmt::Result {
    for limb in fraction.iter().rev() {
        write!(f, "{limb:016X}")?;
    }
    Ok(())
}

fn write_exponent(f: &mut core::fmt::Formatter<'_>, exponent: &WideExponent) -> core::fmt::Result {
    match exponent {
        WideExponent::E4(e) => write!(f, "{e}"),
        WideExponent::E5(e) => write!(f, "{e}"),
        WideExponent::E6(e) => write!(f, "{e}"),
        WideExponent::E7(e) => write!(f, "{e}"),
    }
}

/// Shows a value thru the Spirix type of its own rung where Spirix builds that rung's arithmetic (and so its `Display`), and as raw fraction and stored exponent past those.
macro_rules! display_at_own_rung {
    ($wide:ty, $spirix:ident, $limbs:ident, $raw:expr, $($F:ident),*) => {
        impl core::fmt::Display for $wide {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                let limbs = self.$limbs.len();
                $(
                    if limbs == core::mem::size_of::<spirix::$F>() >> 3 {
                        return match self.exponent {
                            WideExponent::E4(_) => $spirix::<spirix::$F, i16>::try_from(self).unwrap().fmt(f),
                            WideExponent::E5(_) => $spirix::<spirix::$F, i32>::try_from(self).unwrap().fmt(f),
                            WideExponent::E6(_) => $spirix::<spirix::$F, i64>::try_from(self).unwrap().fmt(f),
                            WideExponent::E7(_) => $spirix::<spirix::$F, i128>::try_from(self).unwrap().fmt(f),
                        };
                    }
                )*
                let raw: fn(&Self, &mut core::fmt::Formatter<'_>) -> core::fmt::Result = $raw;
                raw(self, f)
            }
        }
    };
}

display_at_own_rung!(
    WideScalar,
    Scalar,
    fraction,
    |wide, f| {
        write!(f, "⦉0x")?;
        write_hex(f, &wide.fraction)?;
        write!(f, " stored exponent ")?;
        write_exponent(f, &wide.exponent)?;
        write!(f, "⦊")
    },
    F8,
    F9,
    FA,
    FB,
    FC
);

display_at_own_rung!(
    WideCircle,
    Circle,
    real,
    |wide, f| {
        write!(f, "⦇0x")?;
        write_hex(f, &wide.real)?;
        write!(f, ",0x")?;
        write_hex(f, &wide.imaginary)?;
        write!(f, " stored exponent ")?;
        write_exponent(f, &wide.exponent)?;
        write!(f, "⦈")
    },
    F8,
    F9,
    FA,
    FB,
    FC
);
