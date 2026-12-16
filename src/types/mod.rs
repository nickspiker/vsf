//! VSF Type System
//!
//! This module contains all type definitions for VSF v2:
//! - VsfType: Main enum with all supported types
//! - EtType: Eagle Time numeric representations
//! - EagleTime: Eagle Time abstraction
//! - Tensor: Contiguous tensor types
//! - StridedTensor: Strided tensor types
//! - WorldCoord: Dymaxion geographic coordinates

pub mod eagle_time;
pub mod floats;
pub mod hashes;
pub mod network;
pub mod tensor;
pub mod packed_view;
pub mod since;
#[cfg(feature = "spirix")]
pub mod spirix_wide;
pub mod ascii;
pub mod vsf_type;
pub mod world_cell;
pub mod world_coord;

pub mod language;
pub mod renderable;

// Re-export main types
pub use eagle_time::{
    datetime_to_eagle_time, from_tai_ns, from_unix_ns, legacy_to_lock, lock_eagle_now, tai_minus_utc, to_tai_ns, to_unix_ns, EagleTime, EtType, GpsTai, PtpTai, TaiSource, EAGLE_EPOCH_TAI_SECS,
    EAGLE_EPOCH_UNIX_SECS, LEAP_TABLE, LOCK_MINUS_LEGACY_SECS, OSCILLATIONS_PER_SECOND,
};
#[cfg(feature = "std")]
pub use eagle_time::{set_leap_table, NtpTai};
#[cfg(feature = "std")]
pub use eagle_time::{eagle_time_nanos, eagle_time_oscillations};
pub use floats::{F128, F16};
pub use hashes::{Hb, Hi, Hp, Ht, WrongHash, HI, HP, HV};
pub use network::{NaScheme, Ssid, WaAddress};
pub use tensor::{BitPackedTensor, LayoutOrder, StridedTensor, Tensor};
pub use packed_view::{BitPackedView, BitPacker};
pub use since::{Since, HEADER_SINCE, SINCE_TABLE};
#[cfg(feature = "spirix")]
pub use spirix_wide::{ExponentRung, WideCircle, WideExponent, WideMismatch, WideScalar};
pub use ascii::{Ascii, NotAscii};
pub use vsf_type::VsfType;
pub use world_cell::WorldCell;
pub use world_coord::WorldCoord;

pub use language::Language;

// The ro* family's object and paint types.
pub use renderable::{
    Align, Button, ButtonVariant, Cap, Ellipse, FillRule, Gradient, GradientKind, Grid, Image, Input, Join, Node, Num, Nums, Nurbs, Paint, Path, PerAxis, Polyline, Rect, Stroke, Surface, Text, Verb,
};
