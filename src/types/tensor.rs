//! Tensor types for VSF: contiguous, strided, and bitpacked

use crate::prelude::*;

/// Layout order for tensor data
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutOrder {
    RowMajor,    // C-style (default for Tensor)
    ColumnMajor, // Fortran-style
}

/// Contiguous tensor with row-major layout (no stride stored)
///
/// Binary format: `[t][dim_count][type][shape...][data...]`
/// - Always row-major, contiguous in memory
/// - No stride information stored (implicitly computed)
/// - 95% of use cases (normal arrays, images, ML tensors)
/// - Dynamic dimensionality (1D, 2D, 3D, 4D, or more)
///
/// # Examples
/// ```
/// use vsf::Tensor;
///
/// // 2D image: 1920×1080 u16 pixels
/// let img = Tensor::new(
///     vec![1920, 1080],
///     vec![0u16; 1920 * 1080]
/// );
///
/// // 3D tensor: 100×200×3 RGB
/// let rgb = Tensor::new(
///     vec![100, 200, 3],
///     vec![0u8; 100 * 200 * 3]
/// );
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Tensor<T> {
    pub shape: Vec<usize>,
    pub data: Vec<T>,
}

// A 1-D tensor is a `Tensor` with one dimension; on the wire it takes the compact form `[t][n][count][type][size][data...]` (an IPv4 address: `[t][n][0x04][u][3][4 bytes]`), and reads back as the same `Tensor` (v10; until v9 it read back as a separate vector type).

/// Tensor with explicit stride for non-contiguous layouts
///
/// Binary format: `[q][dim_count][type][shape...][stride...][data...]`
/// - Supports arbitrary memory layouts (column-major, slices, views)
/// - Stores explicit stride information
/// - Use for: slices, transposed views, column-major matrices
///
/// # Examples
/// ```
/// use vsf::StridedTensor;
///
/// // Column-major 1000×1000 matrix
/// let mat = StridedTensor::new(
///     vec![1000, 1000],
///     vec![1, 1000],  // Column-major stride
///     vec![0.0f64; 1_000_000]
/// );
///
/// // 2D slice with custom stride
/// let slice = StridedTensor::new(
///     vec![100, 50],
///     vec![200, 2],  // Every other element
///     vec![0u8; 10_000]
/// );
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct StridedTensor<T> {
    pub shape: Vec<usize>,
    pub stride: Vec<usize>,
    pub data: Vec<T>,
}

impl<T> Tensor<T> {
    /// A tensor whose `shape` must account for every element of `data`, refusing overflow — the total reader-facing constructor; [`Self::new`] keeps panicking on a mismatch for in-process callers.
    pub fn try_new(shape: Vec<usize>, data: Vec<T>) -> Result<Self, String> {
        let n = crate::types::packed_view::shape_elements(&shape)?;
        if n != data.len() {
            return Err(format!("shape {:?} holds {n} elements but {} were given", shape, data.len()));
        }
        Ok(Self { shape, data })
    }

    /// Create a new contiguous tensor with given shape and data
    pub fn new(shape: Vec<usize>, data: Vec<T>) -> Self {
        // A shape whose product does not fit a usize is a caller bug like a wrong length, said as loudly (security audit VSF-06: an unchecked product wrapped to 0 and matched empty data).
        let expected_len = crate::types::packed_view::shape_elements(&shape).expect("tensor shape overflows a usize");
        assert_eq!(
            data.len(),
            expected_len,
            "Data length {} doesn't match shape {:?} (expected {})",
            data.len(),
            shape,
            expected_len
        );
        Tensor { shape, data }
    }

    /// Get number of dimensions
    pub fn ndim(&self) -> usize {
        self.shape.len()
    }

    /// Calculate total number of elements
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }

    /// Check if tensor is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T> StridedTensor<T> {
    /// Create a new strided tensor with given shape, stride, and data
    pub fn new(shape: Vec<usize>, stride: Vec<usize>, data: Vec<T>) -> Self {
        assert_eq!(
            shape.len(),
            stride.len(),
            "Shape and stride must have same number of dimensions"
        );
        StridedTensor {
            shape,
            stride,
            data,
        }
    }

    /// Get number of dimensions
    pub fn ndim(&self) -> usize {
        self.shape.len()
    }

    /// Calculate total number of elements
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }

    /// Check if tensor is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Check if tensor is contiguous (row-major)
    pub fn is_contiguous(&self) -> bool {
        let ndim = self.ndim();
        let mut expected_stride = 1;
        for i in (0..ndim).rev() {
            if self.stride[i] != expected_stride {
                return false;
            }
            expected_stride *= self.shape[i];
        }
        true
    }
}

/// Bitpacked tensor for arbitrary bit depths (1-128 bits per sample)
///
/// Binary format: `[p][dim_count][bit_depth][shape...][packed_data...]`
/// - bit_depth stored as u8: 0x01-0x80 (1-128 bits)
/// - Samples packed MSB-first, big-endian across byte boundaries
/// - Only low `bit_depth` bits of input values are packed; high bits ignored
/// - Final byte zero-padded to align to 8-bit boundary
/// - Row-major storage (like `Tensor<T>`)
///
/// # Use Cases
/// - Camera RAW data (10-bit, 12-bit, 14-bit sensors)
/// - Compressed representations
/// - Scientific instruments with non-standard bit depths
///
/// # Examples
/// ```
/// use vsf::BitPackedTensor;
///
/// // Option 1: Generic "just works" (most common)
/// let samples: Vec<u16> = vec![2048; 1920 * 1080]; // 12-bit values (0-4095)
/// let tensor = BitPackedTensor::pack(12, vec![1920, 1080], &samples);
/// let unpacked = tensor.unpack().into_u64(); // Auto-sized, then promoted
///
/// // Option 2: Explicit type control (when you need guarantees)
/// let tensor = BitPackedTensor::pack_u16(12, vec![1920, 1080], &samples);
/// let unpacked: Vec<u16> = tensor.unpack_u16(); // Explicit, no enum
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct BitPackedTensor {
    /// Bits per sample (1-128): 0x01-0x80
    pub bit_depth: u8,
    /// Tensor dimensions (row-major)
    pub shape: Vec<usize>,
    /// Packed bytes: (total_elements * bit_depth + 7) / 8 bytes
    pub data: Vec<u8>,
}

/// Trait for types that can be packed into a BitPackedTensor
///
/// This exists solely to enable the generic pack() convenience method. For explicit type handling, use pack_u8(), pack_u16(), etc. directly.
pub trait PackableUnsigned: Copy {
    fn pack_samples(bit_depth: u8, shape: Vec<usize>, samples: &[Self]) -> BitPackedTensor;
}

// Macro to generate explicit pack_u* methods on BitPackedTensor
macro_rules! impl_bitpack {
    ($fn_name:ident, $t:ty, $work_t:ty) => {
        impl BitPackedTensor {
            #[doc = concat!("Pack ", stringify!($t), " samples into bitpacked tensor\n\n")]
            #[doc = "# Arguments\n"]
            #[doc = "* `bit_depth` - Bits per sample (1-128 supported, 0 reserved for future 256-bit)\n"]
            #[doc = "* `shape` - Tensor dimensions\n"]
            #[doc = "* `samples` - Sample values (only low `bit_depth` bits are packed, high bits ignored)\n\n"]
            #[doc = "# Panics\n"]
            #[doc = "* If bit_depth exceeds the type's bit width\n"]
            #[doc = "* If bit_depth > 128 (256-bit not yet supported)\n"]
            #[doc = "* If samples.len() doesn't match shape product\n"]
            pub fn $fn_name(bit_depth: u8, shape: Vec<usize>, samples: &[$t]) -> Self {
                let total_elements: usize = shape.iter().product();
                assert_eq!(
                    samples.len(),
                    total_elements,
                    "Sample count {} doesn't match shape {:?} (expected {})",
                    samples.len(),
                    shape,
                    total_elements
                );

                let bits_per_sample = if bit_depth == 0 {
                    panic!("bit_depth=0 (256-bit) not yet supported - use 1-128");
                } else {
                    bit_depth as usize
                };

                // Reject >128 bit depths until hardware support
                if bits_per_sample > 128 {
                    panic!("bit_depth > 128 not yet supported (waiting for native u256 support)");
                }

                // Type-level check: can this type hold bit_depth bits?
                if bits_per_sample > <$t>::BITS as usize {
                    panic!(
                        "Cannot pack {}-bit values into {}-bit type {}",
                        bits_per_sample,
                        <$t>::BITS,
                        core::any::type_name::<$t>()
                    );
                }

                // Calculate total bits and bytes needed
                let total_bits = total_elements * bits_per_sample;
                let byte_count = (total_bits + 7) / 8;

                // Streaming MSB-first packer: shift each sample into an accumulator, drain whole bytes out — ~bits/8 ops per sample instead of ~6 per BIT, byte-identical output (final partial byte top-aligned, zero-padded). Needs the accumulator to hold a partial byte (≤7 bits) plus one sample, so depths within 7 bits of the work type take the per-bit fallback below.
                if bits_per_sample <= <$work_t>::BITS as usize - 7 {
                    let mask: $work_t = ((1 as $work_t) << bits_per_sample) - 1;
                    // Streams `chunk` into `out`, returning the bytes written. Whole-byte drains except possibly the very last chunk's tail (top-aligned, zero-padded) — identical bytes to the per-bit reference path.
                    let write = |out: &mut [u8], chunk: &[$t]| -> usize {
                        let mut acc: $work_t = 0;
                        let mut nbits: usize = 0;
                        let mut pos = 0usize;
                        for &sample in chunk {
                            acc = (acc << bits_per_sample) | (sample as $work_t & mask);
                            nbits += bits_per_sample;
                            while nbits >= 8 {
                                nbits -= 8;
                                out[pos] = (acc >> nbits) as u8;
                                pos += 1;
                            }
                        }
                        if nbits > 0 {
                            out[pos] = (acc << (8 - nbits)) as u8;
                            pos += 1;
                        }
                        pos
                    };
                    let mut data = vec![0u8; byte_count];
                    // With the rayon feature, split at 4096-sample boundaries: 8 samples always span exactly `bits` bytes, so every multiple-of-8 chunk starts byte-aligned and the chunks pack independently into disjoint output slices (the trailing partial chunk is the only one that can emit a padded final byte, same as serial).
                    #[cfg(feature = "rayon")]
                    {
                        use rayon::prelude::*;
                        const CHUNK_SAMPLES: usize = 4096;
                        let chunk_bytes = CHUNK_SAMPLES * bits_per_sample / 8;
                        data.par_chunks_mut(chunk_bytes)
                            .zip(samples.par_chunks(CHUNK_SAMPLES))
                            .for_each(|(out, chunk)| {
                                write(out, chunk);
                            });
                    }
                    #[cfg(not(feature = "rayon"))]
                    {
                        let written = write(&mut data, samples);
                        debug_assert_eq!(written, byte_count);
                    }
                    return BitPackedTensor { bit_depth, shape, data };
                }

                let mut data = vec![0u8; byte_count];

                // Pack samples MSB-first, big-endian Only low bit_depth bits are read; high bits are ignored
                let mut bit_offset = 0;
                for &sample in samples {
                    let value = sample as $work_t;
                    for bit_idx in (0..bits_per_sample).rev() {
                        let bit = if (value >> bit_idx) & 1 == 1 { 1u8 } else { 0u8 };
                        let byte_idx = bit_offset / 8;
                        let bit_pos = 7 - (bit_offset % 8);
                        data[byte_idx] |= bit << bit_pos;
                        bit_offset += 1;
                    }
                }

                BitPackedTensor {
                    bit_depth,
                    shape,
                    data,
                }
            }
        }
    };
}

// Generate pack_* methods for each unsigned type Use u64 as work type for u8/u16/u32/u64 (native 64-bit ops) Use u128 for u128 (unavoidably emulated until hardware u256 support)
impl_bitpack!(pack_u8, u8, u64);
impl_bitpack!(pack_u16, u16, u64);
impl_bitpack!(pack_u32, u32, u64);
impl_bitpack!(pack_u64, u64, u64);
impl_bitpack!(pack_u128, u128, u128);
impl_bitpack!(pack_usize, usize, u64);

// Trait implementations that delegate to explicit pack_u* methods
impl PackableUnsigned for u8 {
    fn pack_samples(bit_depth: u8, shape: Vec<usize>, samples: &[Self]) -> BitPackedTensor {
        BitPackedTensor::pack_u8(bit_depth, shape, samples)
    }
}

impl PackableUnsigned for u16 {
    fn pack_samples(bit_depth: u8, shape: Vec<usize>, samples: &[Self]) -> BitPackedTensor {
        BitPackedTensor::pack_u16(bit_depth, shape, samples)
    }
}

impl PackableUnsigned for u32 {
    fn pack_samples(bit_depth: u8, shape: Vec<usize>, samples: &[Self]) -> BitPackedTensor {
        BitPackedTensor::pack_u32(bit_depth, shape, samples)
    }
}

impl PackableUnsigned for u64 {
    fn pack_samples(bit_depth: u8, shape: Vec<usize>, samples: &[Self]) -> BitPackedTensor {
        BitPackedTensor::pack_u64(bit_depth, shape, samples)
    }
}

impl PackableUnsigned for u128 {
    fn pack_samples(bit_depth: u8, shape: Vec<usize>, samples: &[Self]) -> BitPackedTensor {
        BitPackedTensor::pack_u128(bit_depth, shape, samples)
    }
}

impl PackableUnsigned for usize {
    fn pack_samples(bit_depth: u8, shape: Vec<usize>, samples: &[Self]) -> BitPackedTensor {
        BitPackedTensor::pack_usize(bit_depth, shape, samples)
    }
}

/// Unpacked samples from a BitPackedTensor
///
/// The enum variant matches the minimal type needed for the bit depth. For explicit type control, use unpack_u8(), unpack_u16(), etc. directly.
#[derive(Debug, Clone, PartialEq)]
pub enum UnpackedSamples {
    U8(Vec<u8>),     // 1-8 bit depths
    U16(Vec<u16>),   // 9-16 bit depths
    U32(Vec<u32>),   // 17-32 bit depths
    U64(Vec<u64>),   // 33-64 bit depths
    U128(Vec<u128>), // 65-128 bit depths
}

impl UnpackedSamples {
    /// Convert to u64, promoting smaller types (panics for >64 bit)
    pub fn into_u64(self) -> Vec<u64> {
        match self {
            UnpackedSamples::U8(v) => v.into_iter().map(|x| x as u64).collect(),
            UnpackedSamples::U16(v) => v.into_iter().map(|x| x as u64).collect(),
            UnpackedSamples::U32(v) => v.into_iter().map(|x| x as u64).collect(),
            UnpackedSamples::U64(v) => v,
            UnpackedSamples::U128(_) => {
                panic!("Cannot convert >64 bit samples to u64 (would truncate)")
            }
        }
    }

    /// Convert to u128, promoting all types
    pub fn into_u128(self) -> Vec<u128> {
        match self {
            UnpackedSamples::U8(v) => v.into_iter().map(|x| x as u128).collect(),
            UnpackedSamples::U16(v) => v.into_iter().map(|x| x as u128).collect(),
            UnpackedSamples::U32(v) => v.into_iter().map(|x| x as u128).collect(),
            UnpackedSamples::U64(v) => v.into_iter().map(|x| x as u128).collect(),
            UnpackedSamples::U128(v) => v,
        }
    }

    /// Get the number of samples
    pub fn len(&self) -> usize {
        match self {
            UnpackedSamples::U8(v) => v.len(),
            UnpackedSamples::U16(v) => v.len(),
            UnpackedSamples::U32(v) => v.len(),
            UnpackedSamples::U64(v) => v.len(),
            UnpackedSamples::U128(v) => v.len(),
        }
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl BitPackedTensor {
    /// Pack samples with automatic type dispatch (convenience wrapper)
    ///
    /// Calls the appropriate pack_u* method based on the input type. Use explicit pack_u8(), pack_u16() etc. methods if you need compile-time guarantees.
    ///
    /// # Examples
    /// ```ignore
    /// // Generic - works with any unsigned type
    /// let samples: Vec<u16> = vec![2048; 1920 * 1080];
    /// let tensor = BitPackedTensor::pack(12, vec![1920, 1080], &samples);
    /// ```
    pub fn pack<T: PackableUnsigned>(bit_depth: u8, shape: Vec<usize>, samples: &[T]) -> Self {
        T::pack_samples(bit_depth, shape, samples)
    }

    /// Unpack to the minimal type that fits bit_depth
    ///
    /// Returns:
    /// - `Vec<u8>` for 1-8 bit depths
    /// - `Vec<u16>` for 9-16 bit depths
    /// - `Vec<u32>` for 17-32 bit depths
    /// - `Vec<u64>` for 33-64 bit depths
    /// - `Vec<u128>` for 65-128 bit depths
    ///
    /// Use explicit unpack_u8(), unpack_u16() etc. if you need a specific type.
    ///
    /// # Examples
    /// ```ignore
    /// let tensor = BitPackedTensor::pack(12, vec![100, 100], &samples);
    /// // Auto-sized, then promoted to u64
    /// let unpacked = tensor.unpack().into_u64();
    /// ```
    pub fn unpack(&self) -> UnpackedSamples {
        let bits = self.bit_depth as usize;
        match bits {
            1..=8 => UnpackedSamples::U8(self.unpack_to_u8()),
            9..=16 => UnpackedSamples::U16(self.unpack_to_u16()),
            17..=32 => UnpackedSamples::U32(self.unpack_to_u32()),
            33..=64 => UnpackedSamples::U64(self.unpack_to_u64()),
            65..=128 => UnpackedSamples::U128(self.unpack_to_u128()),
            _ => panic!("bit_depth {} not supported (max 128)", self.bit_depth),
        }
    }

    /// Unpack to u8 samples
    ///
    /// # Panics
    /// Panics if bit_depth > 8 (data wouldn't fit)
    pub fn unpack_u8(&self) -> Vec<u8> {
        if self.bit_depth > 8 {
            panic!(
                "Cannot unpack {}-bit data into u8 (would truncate)",
                self.bit_depth
            );
        }
        self.unpack_to_u8()
    }

    /// Unpack to u16 samples
    ///
    /// # Panics
    /// Panics if bit_depth > 16 (data wouldn't fit)
    pub fn unpack_u16(&self) -> Vec<u16> {
        if self.bit_depth > 16 {
            panic!(
                "Cannot unpack {}-bit data into u16 (would truncate)",
                self.bit_depth
            );
        }
        self.unpack_to_u16()
    }

    /// Unpack to u32 samples
    ///
    /// # Panics
    /// Panics if bit_depth > 32 (data wouldn't fit)
    pub fn unpack_u32(&self) -> Vec<u32> {
        if self.bit_depth > 32 {
            panic!(
                "Cannot unpack {}-bit data into u32 (would truncate)",
                self.bit_depth
            );
        }
        self.unpack_to_u32()
    }

    /// Unpack to u64 samples
    ///
    /// # Panics
    /// Panics if bit_depth > 64 (data wouldn't fit)
    pub fn unpack_u64(&self) -> Vec<u64> {
        if self.bit_depth > 64 {
            panic!(
                "Cannot unpack {}-bit data into u64 (would truncate)",
                self.bit_depth
            );
        }
        self.unpack_to_u64()
    }

    /// Unpack to u128 samples (works for all current bit depths 1-128)
    pub fn unpack_u128(&self) -> Vec<u128> {
        self.unpack_to_u128()
    }

    // Private unpack helpers for each type.
    //
    // ≤16-bit paths use window extraction instead of bit-by-bit assembly: read a 4-byte big-endian window covering the sample (intra-byte offset ≤ 7 + 16 bits = 23 < 32), one shift, one mask — ~6 ops/sample vs ~6·bit_depth. A 24MP 14-bit sensor plane unpacks in ~20ms instead of ~250ms. The last ≤3 samples may need a zero-padded window at the buffer tail (packing pads the final byte, not the final u32).
    fn unpack_to_u8(&self) -> Vec<u8> {
        let total_elements: usize = self.shape.iter().product();
        let bits = self.bit_depth as usize;
        let mask = ((1u32 << bits) - 1) as u8;
        let mut samples = Vec::with_capacity(total_elements);
        let data = &self.data;
        let mut bit_offset = 0usize;
        for _ in 0..total_elements {
            let byte = bit_offset >> 3;
            let intra = bit_offset & 7;
            let window = if byte + 4 <= data.len() {
                u32::from_be_bytes([data[byte], data[byte + 1], data[byte + 2], data[byte + 3]])
            } else {
                let mut b = [0u8; 4];
                for (i, slot) in b.iter_mut().enumerate() {
                    if byte + i < data.len() {
                        *slot = data[byte + i];
                    }
                }
                u32::from_be_bytes(b)
            };
            samples.push(((window >> (32 - bits - intra)) as u8) & mask);
            bit_offset += bits;
        }
        samples
    }

    fn unpack_to_u16(&self) -> Vec<u16> {
        let total_elements: usize = self.shape.iter().product();
        let bits = self.bit_depth as usize;
        let mask = if bits >= 16 { u16::MAX } else { ((1u32 << bits) - 1) as u16 };
        let data = &self.data;
        // Every sample's bit offset is computable from its index alone, so with the rayon feature the pass splits across the pool (this is the hot camera-depth path — a 24MP plane per image load).
        let sample = |i: usize| -> u16 {
            let bit_offset = i * bits;
            let byte = bit_offset >> 3;
            let intra = bit_offset & 7;
            let window = if byte + 4 <= data.len() {
                u32::from_be_bytes([data[byte], data[byte + 1], data[byte + 2], data[byte + 3]])
            } else {
                let mut b = [0u8; 4];
                for (i, slot) in b.iter_mut().enumerate() {
                    if byte + i < data.len() {
                        *slot = data[byte + i];
                    }
                }
                u32::from_be_bytes(b)
            };
            ((window >> (32 - bits - intra)) as u16) & mask
        };
        #[cfg(feature = "rayon")]
        {
            use rayon::prelude::*;
            (0..total_elements).into_par_iter().map(sample).collect()
        }
        #[cfg(not(feature = "rayon"))]
        {
            (0..total_elements).map(sample).collect()
        }
    }

    fn unpack_to_u32(&self) -> Vec<u32> {
        let total_elements: usize = self.shape.iter().product();
        let bits_per_sample = self.bit_depth as usize;
        let mut samples = Vec::with_capacity(total_elements);

        let mut bit_offset = 0;
        for _ in 0..total_elements {
            let mut sample = 0u32;
            for _ in 0..bits_per_sample {
                let byte_idx = bit_offset / 8;
                let bit_pos = 7 - (bit_offset % 8);
                let bit = (self.data[byte_idx] >> bit_pos) & 1;
                sample = (sample << 1) | (bit as u32);
                bit_offset += 1;
            }
            samples.push(sample);
        }
        samples
    }

    fn unpack_to_u64(&self) -> Vec<u64> {
        let total_elements: usize = self.shape.iter().product();
        let bits_per_sample = self.bit_depth as usize;
        let mut samples = Vec::with_capacity(total_elements);

        let mut bit_offset = 0;
        for _ in 0..total_elements {
            let mut sample = 0u64;
            for _ in 0..bits_per_sample {
                let byte_idx = bit_offset / 8;
                let bit_pos = 7 - (bit_offset % 8);
                let bit = (self.data[byte_idx] >> bit_pos) & 1;
                sample = (sample << 1) | (bit as u64);
                bit_offset += 1;
            }
            samples.push(sample);
        }
        samples
    }

    fn unpack_to_u128(&self) -> Vec<u128> {
        let total_elements: usize = self.shape.iter().product();
        let bits_per_sample = self.bit_depth as usize;
        let mut samples = Vec::with_capacity(total_elements);

        let mut bit_offset = 0;
        for _ in 0..total_elements {
            let mut sample = 0u128;
            for _ in 0..bits_per_sample {
                let byte_idx = bit_offset / 8;
                let bit_pos = 7 - (bit_offset % 8);
                let bit = (self.data[byte_idx] >> bit_pos) & 1;
                sample = (sample << 1) | (bit as u128);
                bit_offset += 1;
            }
            samples.push(sample);
        }
        samples
    }

    /// Get number of dimensions
    pub fn ndim(&self) -> usize {
        self.shape.len()
    }

    /// Calculate total number of elements
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }

    /// Check if tensor is empty
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod pack_layout_tests {
    use super::*;

    /// The wire layout is MSB-first with the final partial byte top-aligned and zero-padded — assert exact BYTES, not just round-trip, so the streaming fast path can never drift from the format.
    #[test]
    fn streaming_pack_bytes_are_msb_first_with_tail_padding() {
        // 12-bit [0xABC, 0x123] → AB C1 23 (whole bytes, no padding).
        assert_eq!(BitPackedTensor::pack_u16(12, vec![2], &[0xABC, 0x123]).data, vec![0xAB, 0xC1, 0x23]);
        // 14-bit [0x3FFF, 0x0001] → FF FC 00 10 (last byte carries 4 pad zeros).
        assert_eq!(BitPackedTensor::pack_u16(14, vec![2], &[0x3FFF, 0x0001]).data, vec![0xFF, 0xFC, 0x00, 0x10]);
        // 10-bit [0x3FF, 0x155] → FF D5 50.
        assert_eq!(BitPackedTensor::pack_u16(10, vec![2], &[0x3FF, 0x155]).data, vec![0xFF, 0xD5, 0x50]);
        // High bits above bit_depth are ignored: 0xFABC packs like 0xABC at 12-bit.
        assert_eq!(BitPackedTensor::pack_u16(12, vec![1], &[0xFABC]).data, vec![0xAB, 0xC0]);
    }

    #[test]
    fn per_bit_fallback_depths_still_round_trip() {
        // 64-bit in a u64 work type exceeds the streaming gate (BITS-7) — exercises the per-bit path.
        let v = [u64::MAX, 0x0123_4567_89AB_CDEF];
        let t = BitPackedTensor::pack_u64(64, vec![2], &v);
        assert_eq!(t.unpack_u64(), v.to_vec());
        // 61-bit rides the gate boundary region; round-trip through the u64 unpacker.
        let w = [(1u64 << 61) - 1, 1];
        let t = BitPackedTensor::pack_u64(61, vec![2], &w);
        assert_eq!(t.unpack_u64(), w.to_vec());
    }
}
