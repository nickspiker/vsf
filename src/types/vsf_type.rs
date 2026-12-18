use crate::prelude::*;
use num_complex::Complex;

#[cfg(feature = "spirix")]
use spirix::{
    // All 25 valid Circle combinations (F3-F7 × E3-E7)
    CircleF3E3,
    CircleF3E4,
    CircleF3E5,
    CircleF3E6,
    CircleF3E7,
    CircleF4E3,
    CircleF4E4,
    CircleF4E5,
    CircleF4E6,
    CircleF4E7,
    CircleF5E3,
    CircleF5E4,
    CircleF5E5,
    CircleF5E6,
    CircleF5E7,
    CircleF6E3,
    CircleF6E4,
    CircleF6E5,
    CircleF6E6,
    CircleF6E7,
    CircleF7E3,
    CircleF7E4,
    CircleF7E5,
    CircleF7E6,
    CircleF7E7,
    // All 25 valid Scalar combinations (F3-F7 × E3-E7)
    ScalarF3E3,
    ScalarF3E4,
    ScalarF3E5,
    ScalarF3E6,
    ScalarF3E7,
    ScalarF4E3,
    ScalarF4E4,
    ScalarF4E5,
    ScalarF4E6,
    ScalarF4E7,
    ScalarF5E3,
    ScalarF5E4,
    ScalarF5E5,
    ScalarF5E6,
    ScalarF5E7,
    ScalarF6E3,
    ScalarF6E4,
    ScalarF6E5,
    ScalarF6E6,
    ScalarF6E7,
    ScalarF7E3,
    ScalarF7E4,
    ScalarF7E5,
    ScalarF7E6,
    ScalarF7E7,
};

use super::eagle_time::EtType;
use super::network::WaAddress;
use super::tensor::{BitPackedTensor, StridedTensor, Tensor};
use super::world_cell::WorldCell;
use super::world_coord::WorldCoord;
use super::language::Language;
use super::renderable::{Button, Ellipse, Gradient, Grid, Image, Input, Node, Nurbs, Path, Polyline, Rect, Stroke, Surface, Text};

/// Main VSF type enum representing all supported data types
///
/// # Type System
///
/// ## Primitives
/// - `u0`, `u`, `u3`-`u7`: Unsigned integers (bool, auto, u8, u16, u32, u64, u128)
/// - `i`, `i3`-`i7`: Signed integers (auto, i8, i16, i32, i64, i128)
/// - `f4`, `f5`, `f6`, `f7`: IEEE 754 floats (binary16 as `F16`, f32, f64, binary128 as `F128`)
/// - `j5`, `j6`: IEEE 754 complex (`Complex<f32>`, `Complex<f64>`)
///
/// ## Spirix Types
/// - `s33`-`s77`: Spirix Scalars (25 F×E combinations)
/// - `c33`-`c77`: Spirix Circles (25 F×E combinations)
/// - `s_wide`, `c_wide`: Spirix Scalars and Circles past the primitive rungs (fraction markers `8`-`Z`, exponent `4`-`7`), the rung carried by the value
///
/// ## Tensors (Dynamic Dimensionality)
/// - `t_*`: Contiguous tensors (row-major, any number of dimensions)
/// - `q_*`: Strided tensors (explicit stride, any dimensions)
///
/// Element types supported in tensors:
/// - Primitives: u0, u3-u7, i3-i7, f4-f7, j5-j6
/// - Spirix: s33-s77, c33-c77 (common types)
///
/// ## Text Types
/// VSF provides three distinct text types for different use cases:
///
/// - `d`: Dictionary key - Internal naming (section names, field names, dictionary keys); raw bytes on the wire
/// - `x`: Unicode text - User-facing text, NFC-normalized + Huffman-coded on the wire (never raw UTF-8)
/// - `a`: ASCII text - User-facing text restricted to ASCII characters; raw bytes on the wire
///
/// Example usage in named fields:
/// ```text
/// (d"name":a"nick")      // Field name uses 'd', ASCII value uses 'a'
/// (d"greeting":x"Hello 世界")  // Field name uses 'd', Unicode value uses 'x'
/// ```
///
/// ## Other Metadata
/// - `e`: Eagle Time
/// - `o`: Offset in Bytes
/// - `b`: Length in Bytes of the structure it annotates (header, section, field)
/// - `l`: Length in Bytes of the entire file (exactly one per file)
/// - `n`: Number/count
/// - `z`: Version
/// - `y`: Backward version
/// - `a`: ASCII text
/// - `m`: Message Authentication Code (MAC)
/// - `h`: Hash
/// - `g`: Signature
/// - `k`: Cryptographic key
/// - `w`: World coordinate (Dymaxion icosahedral)
/// - `v`: Wrapped/encoded data (optional: compression, error correction, encryption)
#[derive(Debug, Clone, PartialEq)]
#[allow(non_camel_case_types)]
pub enum VsfType {
    // VSF Structure
    d(crate::types::Ascii), // VSF internal dictionary key (internal naming: section names, field names, keys)
    o(usize),  // Offset in Bytes from file start (header TOC entries, section pointers)
    b(usize, bool), // Length in Bytes of the structure this field annotates — header size, section b{length}, field size. Distinct letter from l so the order-independent header can tell header-size from file-length apart without positional rules. inclusive_mode: the value counts its own encoded bytes (stabilized by iteration in builders).
    l(usize, bool), // Length in Bytes of the ENTIRE file; exactly one per file. Lets TCP readers preallocate and stream without parse-as-you-go. Same (value, inclusive_mode) mechanics as b.
    n(usize),       // Number/count
    z(usize),       // Version
    y(usize),       // Backward version

    // ==================== NETWORK FAMILY (n + lowercase) ==================== n + digit = count/number — no conflict, different second-char class
    na(u8, String, Option<u16>), // Network address: scheme(u8) + host + optional port
    // scheme: 0=https 1=http 2=ftp 3=sftp 4=ssh 5=ntp 6=smtp 7=ws 8=wss
    nh(String),      // Network host: bare hostname or IP string
    ni([u8; 4]),     // Network IPv4: 4 bytes
    nj([u8; 16]),    // Network IPv6: 16 bytes
    nc(String, u8),  // Network CIDR: address string + prefix length
    nm([u8; 6]),     // Network MAC: 6 bytes
    nw(crate::types::Ssid), // Network WiFi name (v11): an 802.11 SSID's 0 to 32 octets, one length byte then the octets
    np(u16),         // Network port: standalone port number
    ns(String, u16), // Network socket: host + port (no scheme)
    nu(String),      // Network URL: full URL including path/query
    nn(String),      // Network name: DNS name (validated format)

    // ==================== CRYPTOGRAPHIC TYPES ==================== Hash algorithms
    hp(Vec<u8>), // BLAKE3 provenance hash (immutable content identity)
    hb(Vec<u8>), // BLAKE3 rolling hash (current file state)
    hs(Vec<u8>), // SHA hash (SHA-256, SHA-512, etc.)
    hm(Vec<u8>), // Smear hash (XOR of BLAKE3 + SHA3-256 + SHA-512)
    hg(Vec<u8>), // Spaghetti hash (domain-separated, maximally weird mixing)
    hc(Vec<u8>), // SHA-3/Keccak
    hk(Vec<u8>), // BLAKE2

    // Application-specific hashes (capital letter = app-specific)
    hP(Vec<u8>), // Photon handle proof (memory-hard PoW result, 32 bytes)
    hR(Vec<u8>), // Random material used for padding, obscurity and other ambiguous Photon uses
    hI(Vec<u8>), // Photon identity seed (BLAKE3-derived network/contacts root, 32 bytes)
    hV(Vec<u8>), // Photon vault seed (BLAKE3-derived local storage root, 32 bytes)
    hi(Vec<u8>), // An idea: a meaning, named by 32 bytes of keyed BLAKE3 over its first phrasing's locale and its text as `x` (owner, 2026-11-10: "The VSF literally needs an idea type"); phrasings in any language attach to it later. A reference to meaning, never the words themselves
    ht(Vec<u8>), // A thing: what stays the same while its content changes (a kist across updates, a contact across avatars, a hold item across edits), named by 32 bytes derived or minted once per thing (owner, 2026-11-20). Beside `hp`, one version's content, and `hi`, a kind: a reference is (`hi` kind, `ht` thing), optionally with the current content as `hp`

    // Signature algorithms
    ge(Vec<u8>), // Ed25519 signature
    gm(Vec<u8>), // Multi-scheme egg list (crate::eggs) — several signatures over the same bytes, every one of which must verify
    gp(Vec<u8>), // ECDSA-P256 signature
    gd(Vec<u8>), // Dilithium/ML-DSA
    gs(Vec<u8>), // SPHINCS+ / SLH-DSA signature (one egg; the same bytes as scheme 2 inside a `gm`)
    gf(Vec<u8>), // Falcon signature (one egg; the same bytes as scheme 1 inside a `gm`)
    gn(Vec<u8>), // FN-DSA on Spirix arithmetic signature (one egg; the same bytes as scheme 3 inside a `gm`). The same verifier as `gf` reads it; the signer computes in Spirix and holds a key of its own, never a `gf` key
    gH(Vec<u8>), // Signed integrity hash (application specific)
    #[deprecated(
        since = "0.1.7",
        note = "RSA is legacy - prefer Ed25519 for new applications"
    )]
    gr(Vec<u8>), // RSA signature (deprecated)

    // Cryptographic keys
    ke(Vec<u8>), // Ed25519 public key (32B)
    kx(Vec<u8>), // X25519 public key (32B)
    kp(Vec<u8>), // ECDSA/ECDH P-curve keys (33/65B P-256, 49/97B P-384 - size disambiguates)
    kk(Vec<u8>), // secp256k1 public key (33B compressed)
    kc(Vec<u8>), // ChaCha20-Poly1305 symmetric key (32B)
    ka(Vec<u8>), // AES-256-GCM symmetric key (32B)
    km(Vec<u8>), // ML-KEM public key (800/1184/1568B for 512/768/1024 - size disambiguates)
    kf(Vec<u8>), // FrodoKEM public key (9616/15632/21520B for 640/976/1344 - size disambiguates)
    kl(Vec<u8>), // Classic McEliece public key (up to ~1MB - size disambiguates variant)
    kn(Vec<u8>), // NTRU public key (699/930/1230B for HPS-509/677/821, 1138B for HRSS-701)
    kh(Vec<u8>), // HQC public key (2249/4522/7245B for 128/192/256 - size disambiguates)
    kd(Vec<u8>), // Dilithium/ML-DSA public key
    kb(Vec<u8>), // BIKE public key

    // Signature verification keys — `kv` + the signature's letter, for schemes whose two-letter `k` slot is taken (`kf` is FrodoKEM, `ks` is the shared-secret prefix). `ke`/`kd` keep their two-letter forms.
    kvf(Vec<u8>), // Falcon public key (897B for 512, 1793B for 1024 - size disambiguates); verifies `gf`
    kvn(Vec<u8>), // FN-DSA on Spirix arithmetic public key (897B for 512, 1793B for 1024 - size disambiguates); verifies `gn`. The sizes are `kvf`'s, so the letter alone tells the two apart
    kvs(Vec<u8>), // SPHINCS+ / SLH-DSA public key (32/48/64B for 128/192/256 - size disambiguates); verifies `gs`
    #[deprecated(
        since = "0.10.3",
        note = "RSA is legacy - for verifiers that take nothing else (a phone bootloader's avb_custom_key); prefer Ed25519 or a post-quantum scheme"
    )]
    kvr(Vec<u8>), // RSA public key: the modulus n, big-endian (256/512/1024B for RSA-2048/4096/8192 - size disambiguates), e = 65537; verifies `gr`

    // Signing keys — `kg` + the signature's letter: the private key that makes that signature. Secret: for a keys directory or an encrypted section, never the open wire.
    #[deprecated(
        since = "0.10.3",
        note = "RSA is legacy - for verifiers that take nothing else (a phone bootloader's avb_custom_key); prefer Ed25519 or a post-quantum scheme"
    )]
    kgr(Vec<u8>), // RSA private key: its primes p ‖ q, each big-endian and half the length (256/512/1024B for RSA-2048/4096/8192), e = 65537; makes `gr`
    kge(Vec<u8>), // Ed25519 signing seed (32B, RFC 8032's private key); makes `ge`. Secret: a keys directory or an encrypted section, never the open wire (owner, 2026-11-10: the developer and project keys, stored as VSF)
    kgf(Vec<u8>), // Falcon signing key, as the scheme encodes it (1281B for 512, 2305B for 1024 - size disambiguates); makes `gf`. Secret, as `kge` is
    kgn(Vec<u8>), // FN-DSA on Spirix arithmetic signing key (1281B for 512, 2305B for 1024 - size disambiguates); makes `gn`. Secret. The sizes and the encoding are `kgf`'s, so the letter alone tells the two apart, and one must never be loaded as the other: the same key signing under both arithmetics is what the separate scheme exists to prevent
    kgs(Vec<u8>), // SPHINCS+ / SLH-DSA signing key (64/96/128B for 128/192/256 - size disambiguates); makes `gs`. Secret

    // Key-agreement private keys — `kr` + the algorithm's letter: the private half that agrees a `ks` with the matching public key. Secret: for a keys file or an encrypted section, never the open wire.
    krx(Vec<u8>), // X25519 private key (32B, RFC 7748's scalar before clamping); with a `kx` makes `ksx` (owner, 2026-11-24: an accessory's static key, kept in its flash)

    // Shared secrets
    ksx(Vec<u8>), // X25519 shared secret (32B)
    ksp(Vec<u8>), // P-curve ECDH shared secret (32B P-256, 48B P-384 - size disambiguates)
    ksk(Vec<u8>), // secp256k1 shared secret (32B)
    ksf(Vec<u8>), // FrodoKEM shared secret (24B)
    ksn(Vec<u8>), // NTRU shared secret (32B)
    ksl(Vec<u8>), // Classic McEliece shared secret (32B)
    ksh(Vec<u8>), // HQC shared secret (64B)
    ksm(Vec<u8>), // ML-KEM shared secret (32B)
    ksb(Vec<u8>), // BLAKE3-derived shared secret (32B): derive_key over other secrets, such as a hybrid pairing's X25519 and ML-KEM secrets and its transcript (owner, 2026-11-24). Secret: a keys file or an encrypted section, never the open wire

    // MAC (Message Authentication Code) — m + lowercase
    mh(Vec<u8>), // HMAC-SHA256 (32B or 64B)
    mp(Vec<u8>), // Poly1305 (16B)
    mb(Vec<u8>), // BLAKE3-keyed (variable, default 32B)
    mc(Vec<u8>), // CMAC-AES (16B)

    // ==================== UNSIGNED INTEGERS ====================
    u0(bool),       // Boolean
    u(usize, bool), // Auto-sized unsigned (value, inclusive_mode)
    u3(u8),         // 8-bit unsigned
    u4(u16),        // 16-bit unsigned
    u5(u32),        // 32-bit unsigned
    u6(u64),        // 64-bit unsigned
    u7(u128),       // 128-bit unsigned

    // ==================== SIGNED INTEGERS ====================
    i(isize), // Auto-sized signed
    i3(i8),   // 8-bit signed
    i4(i16),  // 16-bit signed
    i5(i32),  // 32-bit signed
    i6(i64),  // 64-bit signed
    i7(i128), // 128-bit signed

    // ==================== IEEE FLOATS ====================
    f4(crate::types::F16), // 16-bit float (IEEE binary16), carried as its bits
    f5(f32), // 32-bit float
    f6(f64), // 64-bit float
    f7(crate::types::F128), // 128-bit float (IEEE binary128), carried as its bits

    // ==================== NESTED SECTION ====================
    section(crate::file_format::NestedSection), // A section as a value of a field: wire `[` fields `]`, named by the field that holds it

    // ==================== IEEE COMPLEX ====================
    j5(Complex<f32>), // Complex<f32>
    j6(Complex<f64>), // Complex<f64>

    // ==================== METADATA & SPECIAL TYPES ====================
    x(String),     // UTF-8 text (Unicode, user-facing, Huffman compressed)
    a(crate::types::Ascii),     // ASCII text (user-facing, ASCII-only alternative to x)
    e(EtType),     // Eagle Time
    w(WorldCoord), // World coordinate (Dymaxion icosahedral) — wire: w[3-7] + 2^N bytes
    wm(WorldCell), // World cell (Morton-coded Dymaxion) — wire: wm[3-7] + 2^(N-3) bytes, truncation-nested: prefix = enclosing cell
    wl(Language),  // Human language (v11): ISO 639-3 packed base 26, ISO 15924 script, ISO 3166-1 region — wire: wl + three big-endian u16

    // ==================== WORLD ADDRESS FAMILY (w + lowercase) ==================== w + digit (w3..w7) = WorldCoord at 2^N-bit resolution w + lowercase letter = other world types (wa = postal address)
    wa(WaAddress), // World address: structured postal address (all fields optional)
    // wb reserved: world bounds (geographic bounding box) wc..wz reserved for future world/physical types

    // ==================== WRAPPED/ENCODED DATA ====================
    /// Wrapped/encoded VSF data with compression, error correction, encryption, units or other encoding
    ///
    /// **Format:** `v[encoding][size_bits][count]{data...}`
    ///
    /// **Size notation:** The digit after encoding (e.g., `vb3`, `vz3`) indicates element size as 2^N bits:
    /// - `vb3` = binary blob, 2^3 = 8 bits = bytes (most common for raw files)
    /// - `vb0` = binary blob, 2^0 = 1 bit (bit-packed data)
    /// - `vz3` = zstd compressed, 2^3 = 8 bits = bytes
    ///
    /// element size is implicit for byte vectors. The parser/encoder handles size automatically.
    ///
    /// **Encoding identifier convention:**
    /// - **Lowercase** = VSF-standardized encodings (formally recognized by spec)
    /// - **Uppercase** = Application-specific custom encodings (per-application basis)
    ///
    /// **Standard encoding identifiers** (lowercase, VSF spec):
    /// - `b` = Binary blob (raw bytes, no encoding, vb#⦉size of blob in BITS⦊ where # represents the 2^# bits of the size field itself — 100 bytes is `vb4⦉800⦊`)
    /// - `c` = the CFA band code: a camera mosaic's samples, lossless, as bands of two bit streams each (`vsf::visual::cfa_band`, format 0); in a RAW clip's `frame` (`vsf::visual::clip`)
    /// - `a` = AV1 (image/video compression): one stream per value; on a visual plane, one key frame of the plane's geometry and depth in VSF YCbCr 4:2:0 or monochrome (`vsf::visual::av1`, features `av1-decode` and `av1`)
    /// - `o` = Opus audio packet (one packet per value; an empty value is a declared hole, so a stream keeps its timing)
    /// - `m` = H.264 (MPEG-4 AVC) video access unit, Annex B byte stream, one access unit per value (Photon beams, kept only when the user opts in — Nick 2026-11-01)
    /// - `z` = zstd compression
    /// - `r` = Reed-Solomon error correction
    /// - `x` = XZ/LZMA compression
    /// - `e` = Encryption (algorithm-specific)
    /// - `u` = Measurement in specified units
    ///
    /// **KEM ciphertext identifiers** (for key encapsulation):
    /// - `f` = FrodoKEM ciphertext (15744/21632/31296B for 640/976/1344)
    /// - `n` = NTRU ciphertext (699/930/1230B for HPS, 1138B for HRSS-701)
    /// - `l` = Classic McEliece ciphertext (128/188/240B depending on variant)
    /// - `h` = HQC ciphertext (4481/9026/14469B for 128/192/256)
    ///
    /// **Application-specific encodings** (uppercase, NOT for standard file storage):
    /// - `B` = Application-specific internal binary format
    /// - `A`-`Z` = Custom encodings defined per-application. These are not standardized by VSF and should not be used for general file storage.
    ///
    /// Example usage:
    /// ```ignore
    /// // Binary blob (raw bytes, no encoding) - displays as vb#⦉bits⦊
    /// let file_bytes = std::fs::read("image.png")?;
    /// let binary = VsfType::v(b'b', file_bytes);
    /// let raw_bytes: &[u8] = binary.as_bytes(); // Convenience helper
    ///
    /// // Compress VSF data with zstd - displays as vz#⦉bits⦊
    /// let original = VsfType::t_u3(tensor);
    /// let compressed = compress_zstd(&original.flatten());
    /// let wrapped = VsfType::v(b'z', compressed);
    ///
    /// // Can nest wrappers (compress then error-correct)
    /// let inner = VsfType::v(b'z', compressed_bytes);
    /// let outer = VsfType::v(b'r', reed_solomon_encode(&inner.flatten()));
    ///
    /// // KEM ciphertext (FrodoKEM-976 encapsulation output)
    /// let ciphertext = VsfType::v(b'f', frodo_ciphertext_bytes);
    /// ```
    ///
    /// **For file storage:** Use `v(b'b', ...)` (standard binary blob). **For app-specific:** Use uppercase encodings only for internal formats.
    v(u8, Vec<u8>), // Wrapped data (encoding byte, raw bytes)

    // ==================== COLOUR TYPES ====================
    /// VSF Colour Encoding
    ///
    /// # Format Overview
    ///
    /// ## 0. General Format: `r[channels][depth][data]`
    /// - **channels**: Single byte base-36 digit (0-9, A-Z) = 0-35 channels
    /// - **depth**: Single byte digit (0-9) where bits_per_channel = 2^depth
    ///   - 0 → 1 bit, 1 → 2 bits, 2 → 4 bits, 3 → 8 bits
    ///   - 4 → 16 bits, 5 → 32 bits, 6 → 64 bits, 7 → 128 bits, 8 → 256 bits, 9 → 512 bits. Uppercase letters might be used for depths > 9 or f32 types in future versions.
    /// - **data**: channel_count × (2^depth / 8) bytes
    ///
    /// Examples:
    /// - `r33[3 bytes]` = 3 channels × 8 bits = RGB
    /// - `r45[8 bytes]` = 4 channels × 32 bits = RGBA (integer)
    /// - `rG3[16 bytes]` = 16 channels × 8 bits = multispectral
    ///
    /// ## 1. Named Shortcuts (zero-data, 3 bytes total - 'c' prefix for colour)
    /// - `rcb` = Blue       - `rcc` = Cyan      - `rcg` = Middle grey (50%)
    /// - `rcj` = Magenta    - `rck` = Black     - `rcl` = Lime
    /// - `rcn` = Green      - `rco` = Orange    - `rcq` = Aqua
    /// - `rcr` = Red        - `rcv` = Violet    - `rcw` = White
    /// - `rcy` = Yellow
    ///
    /// ## 2. Format Shortcuts (with data, where {#} indicates size in Bytes)
    /// Greyscale:
    /// - `re{1}` = 8-bit greyscale
    /// - `rx{2}` = 16-bit greyscale
    /// - `rz{4}` = IEEE 754 f32 greyscale
    /// - `rd{4}` = Spirix ScalarF4E4 greyscale (spirix feature)
    ///
    /// Packed RGB:
    /// - `ri{1}` = 8-bit packed RGB (6×7×6): `((R*7)+G)*6+B` where R∈[0,5], G∈[0,6], B∈[0,5]
    /// - `rp{2}` = 16-bit packed RGB (5-6-5): `RRRRR GGGGGG BBBBB` (bit-aligned)
    ///
    /// Standard RGB/RGBA:
    /// - `ru{3}` = 24-bit RGB (8 bits per channel)
    /// - `rs{6}` = 48-bit RGB (16 bits per channel)
    /// - `rf{12}` = 96-bit RGB (IEEE 754 f32 × 3)
    /// - `rb{12}` = 96-bit RGB (Spirix ScalarF4E4 × 3, spirix feature)
    /// - `ra{4}` = 32-bit RGBA (8 bits per channel)
    /// - `rt{8}` = 64-bit RGBA (16 bits per channel)
    /// - `rh{16}` = 128-bit RGBA (IEEE 754 f32 × 4)
    /// - `rw{16}` = 128-bit RGBA (Spirix ScalarF4E4 × 4, spirix feature)
    ///
    /// General Spirix Format (spirix feature):
    /// - `rq[F][E][C]{data}` = General Spirix colour (F=fraction exp 3-7, E=exponent exp 3-7, C=channels)
    ///
    /// ## 3. Magic Matrix: `rm[f5][N][3]{matrix_data}{gamma}`
    /// Colour transform matrix: N input channels → 3 LMS outputs
    /// - Format follows tensor notation: 'f' '5' [N] [3] [N×3×4 bytes matrix] [4 bytes gamma]
    /// - Matrix: N×3 f32 values (4 bytes each)
    /// - Gamma: Single f32 value (4 bytes), no type prefix
    /// - Total: 2 + 2 + size(N) + size(3) + (N×3×4) + 4 bytes
    ///
    /// # Examples
    /// ```text
    /// // Purple using 6×7×6 packing: ri{0x83}
    /// // RGB = (130, 0, 255) → (3, 0, 5) → ((3*7)+0)*6+5 = 131 = 0x83
    ///
    /// // Standard RGB red: ru{255, 0, 0}
    /// // RGBA semi-transparent blue: ra{0, 0, 255, 128}
    /// // 16-channel spectral: rG3[16 bytes]
    /// ```
    // General format colour
    r(u8, u8, Vec<u8>), // r(channels_base36, depth_exp, data)

    // Named shortcuts (zero-data)
    rcb, // Blue
    rcc, // Cyan
    rcg, // Grey
    rcj, // Magenta
    rck, // Black
    rcl, // Lime
    rcn, // Green
    rco, // Orange
    rcq, // Aqua
    rcr, // Red
    rcv, // Purple
    rcw, // White
    rcy, // Yellow

    // Format shortcuts (with data)
    re(u8),       // 8-bit greyscale
    rx(u16),      // 16-bit greyscale
    rz(f32),      // IEEE 754 f32 greyscale
    ri(u8),       // 8-bit packed RGB (6×7×6)
    rp(u16),      // 16-bit packed RGB (5-6-5)
    ru([u8; 3]),  // 24-bit RGB (8bpc)
    rs([u16; 3]), // 48-bit RGB (16bpc)
    rf([f32; 3]), // 96-bit RGB (32f×3)
    ra([u8; 4]),  // 32-bit RGBA (8bpc)
    rt([u16; 4]), // 64-bit RGBA (16bpc)
    rh([f32; 4]), // 128-bit RGBA (32f×4)

    // Spirix ScalarF4E4 colour shortcuts (most common - gated on spirix feature)
    #[cfg(feature = "spirix")]
    rd(ScalarF4E4), // ScalarF4E4 greyscale
    #[cfg(feature = "spirix")]
    rb([ScalarF4E4; 3]), // ScalarF4E4 RGB
    #[cfg(feature = "spirix")]
    rw([ScalarF4E4; 4]), // ScalarF4E4 RGBA

    // General Spirix colour format: rq[F][E][C]{data} F = fraction exponent (3-7), E = exponent exponent (3-7), C = channels
    #[cfg(feature = "spirix")]
    rq(u8, u8, u8, Vec<u8>), // rq(fraction_exp, exponent_exp, channels, data)

    // Magic matrix colour transform
    rm(usize, usize, Vec<f32>, f32), // rm(input_channels, output_channels, matrix_NxM, gamma)
    // Where: input_channels - Number of input colour channels (N) output_channels - Number of output colour channels (M, usually 3 for LMS) matrix_NxM - Flattened N×M matrix as Vec<f32> gamma - Gamma correction value as f32

    // ==================== RENDERABLE OBJECTS (v11) ==================== The ro* family: shapes, containers, UI elements and their paint. Every number is any VSF numeric type, coordinates are in the containing node's frame, angles are in turns, and every object is length-prefixed. See `types::renderable` for the wire grammar and each object's fields.
    rob(Box<Rect>),     // Box: sharp, rounded, squircle-cornered, pill, superellipse
    roe(Box<Ellipse>),  // Ellipse: circle, ellipse, pie sector, ring, ring segment
    rop(Box<Path>),     // Path: lines, Béziers, elliptical arcs
    rol(Box<Polyline>), // Polyline or polygon
    ror(Box<Nurbs>),    // NURBS curve
    ron(Box<Node>),     // Node: a frame (translate, rotate, scale), an optional mask, children
    roa(Box<Grid>),     // Grid of cells
    rot(Box<Text>),     // Text
    rou(Box<Button>),   // Button
    roq(Box<Input>),    // Text input
    roi(Box<Image>),    // Image held by the consumer
    rof(Box<Surface>),  // Pixel surface held by the consumer
    rog(Box<Gradient>), // Gradient paint
    rok(Box<Stroke>),   // Stroke

    // ==================== SPIRIX SCALARS ====================
    #[cfg(feature = "spirix")]
    // F3 (i8 fraction)
    s33(ScalarF3E3),
    #[cfg(feature = "spirix")]
    s34(ScalarF3E4),
    #[cfg(feature = "spirix")]
    s35(ScalarF3E5),
    #[cfg(feature = "spirix")]
    s36(ScalarF3E6),
    #[cfg(feature = "spirix")]
    s37(ScalarF3E7),
    #[cfg(feature = "spirix")]
    // F4 (i16 fraction)
    s43(ScalarF4E3),
    #[cfg(feature = "spirix")]
    s44(ScalarF4E4),
    #[cfg(feature = "spirix")]
    s45(ScalarF4E5),
    #[cfg(feature = "spirix")]
    s46(ScalarF4E6),
    #[cfg(feature = "spirix")]
    s47(ScalarF4E7),
    #[cfg(feature = "spirix")]
    // F5 (i32 fraction)
    s53(ScalarF5E3),
    #[cfg(feature = "spirix")]
    s54(ScalarF5E4),
    #[cfg(feature = "spirix")]
    s55(ScalarF5E5),
    #[cfg(feature = "spirix")]
    s56(ScalarF5E6),
    #[cfg(feature = "spirix")]
    s57(ScalarF5E7),
    #[cfg(feature = "spirix")]
    // F6 (i64 fraction)
    s63(ScalarF6E3),
    #[cfg(feature = "spirix")]
    s64(ScalarF6E4),
    #[cfg(feature = "spirix")]
    s65(ScalarF6E5),
    #[cfg(feature = "spirix")]
    s66(ScalarF6E6),
    #[cfg(feature = "spirix")]
    s67(ScalarF6E7),
    #[cfg(feature = "spirix")]
    // F7 (i128 fraction)
    s73(ScalarF7E3),
    #[cfg(feature = "spirix")]
    s74(ScalarF7E4),
    #[cfg(feature = "spirix")]
    s75(ScalarF7E5),
    #[cfg(feature = "spirix")]
    s76(ScalarF7E6),
    #[cfg(feature = "spirix")]
    s77(ScalarF7E7),

    // ==================== SPIRIX CIRCLES ====================
    #[cfg(feature = "spirix")]
    // F3 (i8 fraction)
    c33(CircleF3E3),
    #[cfg(feature = "spirix")]
    c34(CircleF3E4),
    #[cfg(feature = "spirix")]
    c35(CircleF3E5),
    #[cfg(feature = "spirix")]
    c36(CircleF3E6),
    #[cfg(feature = "spirix")]
    c37(CircleF3E7),
    #[cfg(feature = "spirix")]
    // F4 (i16 fraction)
    c43(CircleF4E3),
    #[cfg(feature = "spirix")]
    c44(CircleF4E4),
    #[cfg(feature = "spirix")]
    c45(CircleF4E5),
    #[cfg(feature = "spirix")]
    c46(CircleF4E6),
    #[cfg(feature = "spirix")]
    c47(CircleF4E7),
    #[cfg(feature = "spirix")]
    // F5 (i32 fraction)
    c53(CircleF5E3),
    #[cfg(feature = "spirix")]
    c54(CircleF5E4),
    #[cfg(feature = "spirix")]
    c55(CircleF5E5),
    #[cfg(feature = "spirix")]
    c56(CircleF5E6),
    #[cfg(feature = "spirix")]
    c57(CircleF5E7),
    #[cfg(feature = "spirix")]
    // F6 (i64 fraction)
    c63(CircleF6E3),
    #[cfg(feature = "spirix")]
    c64(CircleF6E4),
    #[cfg(feature = "spirix")]
    c65(CircleF6E5),
    #[cfg(feature = "spirix")]
    c66(CircleF6E6),
    #[cfg(feature = "spirix")]
    c67(CircleF6E7),
    #[cfg(feature = "spirix")]
    // F7 (i128 fraction)
    c73(CircleF7E3),
    #[cfg(feature = "spirix")]
    c74(CircleF7E4),
    #[cfg(feature = "spirix")]
    c75(CircleF7E5),
    #[cfg(feature = "spirix")]
    c76(CircleF7E6),
    #[cfg(feature = "spirix")]
    c77(CircleF7E7),

    // ==================== SPIRIX PAST THE PRIMITIVE RUNGS ==================== `s8E`–`sZE` and `c8E`–`cZE`, E in 4–7: one variant each, the rung carried by the value (types::spirix_wide)
    #[cfg(feature = "spirix")]
    s_wide(crate::types::WideScalar),
    #[cfg(feature = "spirix")]
    c_wide(crate::types::WideCircle),

    // ==================== CONTIGUOUS TENSORS (DYNAMIC DIMS) ==================== Primitive element types
    t_u0(Tensor<bool>),
    t_u3(Tensor<u8>),
    t_u4(Tensor<u16>),
    t_u5(Tensor<u32>),
    t_u6(Tensor<u64>),
    t_u7(Tensor<u128>),
    t_i3(Tensor<i8>),
    t_i4(Tensor<i16>),
    t_i5(Tensor<i32>),
    t_i6(Tensor<i64>),
    t_i7(Tensor<i128>),
    t_f4(Tensor<crate::types::F16>),
    t_f5(Tensor<f32>),
    t_f6(Tensor<f64>),
    t_f7(Tensor<crate::types::F128>),
    t_j5(Tensor<Complex<f32>>),
    t_j6(Tensor<Complex<f64>>),

    // ==================== SPIRIX SCALAR TENSORS ==================== F3 (i8 fraction)
    #[cfg(feature = "spirix")]
    t_s33(Tensor<ScalarF3E3>),
    #[cfg(feature = "spirix")]
    t_s34(Tensor<ScalarF3E4>),
    #[cfg(feature = "spirix")]
    t_s35(Tensor<ScalarF3E5>),
    #[cfg(feature = "spirix")]
    t_s36(Tensor<ScalarF3E6>),
    #[cfg(feature = "spirix")]
    t_s37(Tensor<ScalarF3E7>),
    // F4 (i16 fraction)
    #[cfg(feature = "spirix")]
    t_s43(Tensor<ScalarF4E3>),
    #[cfg(feature = "spirix")]
    t_s44(Tensor<ScalarF4E4>),
    #[cfg(feature = "spirix")]
    t_s45(Tensor<ScalarF4E5>),
    #[cfg(feature = "spirix")]
    t_s46(Tensor<ScalarF4E6>),
    #[cfg(feature = "spirix")]
    t_s47(Tensor<ScalarF4E7>),
    // F5 (i32 fraction)
    #[cfg(feature = "spirix")]
    t_s53(Tensor<ScalarF5E3>),
    #[cfg(feature = "spirix")]
    t_s54(Tensor<ScalarF5E4>),
    #[cfg(feature = "spirix")]
    t_s55(Tensor<ScalarF5E5>),
    #[cfg(feature = "spirix")]
    t_s56(Tensor<ScalarF5E6>),
    #[cfg(feature = "spirix")]
    t_s57(Tensor<ScalarF5E7>),
    // F6 (i64 fraction)
    #[cfg(feature = "spirix")]
    t_s63(Tensor<ScalarF6E3>),
    #[cfg(feature = "spirix")]
    t_s64(Tensor<ScalarF6E4>),
    #[cfg(feature = "spirix")]
    t_s65(Tensor<ScalarF6E5>),
    #[cfg(feature = "spirix")]
    t_s66(Tensor<ScalarF6E6>),
    #[cfg(feature = "spirix")]
    t_s67(Tensor<ScalarF6E7>),
    // F7 (i128 fraction)
    #[cfg(feature = "spirix")]
    t_s73(Tensor<ScalarF7E3>),
    #[cfg(feature = "spirix")]
    t_s74(Tensor<ScalarF7E4>),
    #[cfg(feature = "spirix")]
    t_s75(Tensor<ScalarF7E5>),
    #[cfg(feature = "spirix")]
    t_s76(Tensor<ScalarF7E6>),
    #[cfg(feature = "spirix")]
    t_s77(Tensor<ScalarF7E7>),

    // ==================== SPIRIX CIRCLE TENSORS ==================== F3 (i8 fraction)
    #[cfg(feature = "spirix")]
    t_c33(Tensor<CircleF3E3>),
    #[cfg(feature = "spirix")]
    t_c34(Tensor<CircleF3E4>),
    #[cfg(feature = "spirix")]
    t_c35(Tensor<CircleF3E5>),
    #[cfg(feature = "spirix")]
    t_c36(Tensor<CircleF3E6>),
    #[cfg(feature = "spirix")]
    t_c37(Tensor<CircleF3E7>),
    // F4 (i16 fraction)
    #[cfg(feature = "spirix")]
    t_c43(Tensor<CircleF4E3>),
    #[cfg(feature = "spirix")]
    t_c44(Tensor<CircleF4E4>),
    #[cfg(feature = "spirix")]
    t_c45(Tensor<CircleF4E5>),
    #[cfg(feature = "spirix")]
    t_c46(Tensor<CircleF4E6>),
    #[cfg(feature = "spirix")]
    t_c47(Tensor<CircleF4E7>),
    // F5 (i32 fraction)
    #[cfg(feature = "spirix")]
    t_c53(Tensor<CircleF5E3>),
    #[cfg(feature = "spirix")]
    t_c54(Tensor<CircleF5E4>),
    #[cfg(feature = "spirix")]
    t_c55(Tensor<CircleF5E5>),
    #[cfg(feature = "spirix")]
    t_c56(Tensor<CircleF5E6>),
    #[cfg(feature = "spirix")]
    t_c57(Tensor<CircleF5E7>),
    // F6 (i64 fraction)
    #[cfg(feature = "spirix")]
    t_c63(Tensor<CircleF6E3>),
    #[cfg(feature = "spirix")]
    t_c64(Tensor<CircleF6E4>),
    #[cfg(feature = "spirix")]
    t_c65(Tensor<CircleF6E5>),
    #[cfg(feature = "spirix")]
    t_c66(Tensor<CircleF6E6>),
    #[cfg(feature = "spirix")]
    t_c67(Tensor<CircleF6E7>),
    // F7 (i128 fraction)
    #[cfg(feature = "spirix")]
    t_c73(Tensor<CircleF7E3>),
    #[cfg(feature = "spirix")]
    t_c74(Tensor<CircleF7E4>),
    #[cfg(feature = "spirix")]
    t_c75(Tensor<CircleF7E5>),
    #[cfg(feature = "spirix")]
    t_c76(Tensor<CircleF7E6>),
    #[cfg(feature = "spirix")]
    t_c77(Tensor<CircleF7E7>),

    // ==================== STRIDED TENSORS ====================
    // Primitive element types
    q_u0(StridedTensor<bool>),
    q_u3(StridedTensor<u8>),
    q_u4(StridedTensor<u16>),
    q_u5(StridedTensor<u32>),
    q_u6(StridedTensor<u64>),
    q_u7(StridedTensor<u128>),
    q_i3(StridedTensor<i8>),
    q_i4(StridedTensor<i16>),
    q_i5(StridedTensor<i32>),
    q_i6(StridedTensor<i64>),
    q_i7(StridedTensor<i128>),
    q_f4(StridedTensor<crate::types::F16>),
    q_f5(StridedTensor<f32>),
    q_f6(StridedTensor<f64>),
    q_f7(StridedTensor<crate::types::F128>),
    q_j5(StridedTensor<Complex<f32>>),
    q_j6(StridedTensor<Complex<f64>>),

    // ==================== SPIRIX SCALAR STRIDED TENSORS ==================== F3 (i8 fraction)
    #[cfg(feature = "spirix")]
    q_s33(StridedTensor<ScalarF3E3>),
    #[cfg(feature = "spirix")]
    q_s34(StridedTensor<ScalarF3E4>),
    #[cfg(feature = "spirix")]
    q_s35(StridedTensor<ScalarF3E5>),
    #[cfg(feature = "spirix")]
    q_s36(StridedTensor<ScalarF3E6>),
    #[cfg(feature = "spirix")]
    q_s37(StridedTensor<ScalarF3E7>),
    // F4 (i16 fraction)
    #[cfg(feature = "spirix")]
    q_s43(StridedTensor<ScalarF4E3>),
    #[cfg(feature = "spirix")]
    q_s44(StridedTensor<ScalarF4E4>),
    #[cfg(feature = "spirix")]
    q_s45(StridedTensor<ScalarF4E5>),
    #[cfg(feature = "spirix")]
    q_s46(StridedTensor<ScalarF4E6>),
    #[cfg(feature = "spirix")]
    q_s47(StridedTensor<ScalarF4E7>),
    // F5 (i32 fraction)
    #[cfg(feature = "spirix")]
    q_s53(StridedTensor<ScalarF5E3>),
    #[cfg(feature = "spirix")]
    q_s54(StridedTensor<ScalarF5E4>),
    #[cfg(feature = "spirix")]
    q_s55(StridedTensor<ScalarF5E5>),
    #[cfg(feature = "spirix")]
    q_s56(StridedTensor<ScalarF5E6>),
    #[cfg(feature = "spirix")]
    q_s57(StridedTensor<ScalarF5E7>),
    // F6 (i64 fraction)
    #[cfg(feature = "spirix")]
    q_s63(StridedTensor<ScalarF6E3>),
    #[cfg(feature = "spirix")]
    q_s64(StridedTensor<ScalarF6E4>),
    #[cfg(feature = "spirix")]
    q_s65(StridedTensor<ScalarF6E5>),
    #[cfg(feature = "spirix")]
    q_s66(StridedTensor<ScalarF6E6>),
    #[cfg(feature = "spirix")]
    q_s67(StridedTensor<ScalarF6E7>),
    // F7 (i128 fraction)
    #[cfg(feature = "spirix")]
    q_s73(StridedTensor<ScalarF7E3>),
    #[cfg(feature = "spirix")]
    q_s74(StridedTensor<ScalarF7E4>),
    #[cfg(feature = "spirix")]
    q_s75(StridedTensor<ScalarF7E5>),
    #[cfg(feature = "spirix")]
    q_s76(StridedTensor<ScalarF7E6>),
    #[cfg(feature = "spirix")]
    q_s77(StridedTensor<ScalarF7E7>),

    // ==================== SPIRIX CIRCLE STRIDED TENSORS ==================== F3 (i8 fraction)
    #[cfg(feature = "spirix")]
    q_c33(StridedTensor<CircleF3E3>),
    #[cfg(feature = "spirix")]
    q_c34(StridedTensor<CircleF3E4>),
    #[cfg(feature = "spirix")]
    q_c35(StridedTensor<CircleF3E5>),
    #[cfg(feature = "spirix")]
    q_c36(StridedTensor<CircleF3E6>),
    #[cfg(feature = "spirix")]
    q_c37(StridedTensor<CircleF3E7>),
    // F4 (i16 fraction)
    #[cfg(feature = "spirix")]
    q_c43(StridedTensor<CircleF4E3>),
    #[cfg(feature = "spirix")]
    q_c44(StridedTensor<CircleF4E4>),
    #[cfg(feature = "spirix")]
    q_c45(StridedTensor<CircleF4E5>),
    #[cfg(feature = "spirix")]
    q_c46(StridedTensor<CircleF4E6>),
    #[cfg(feature = "spirix")]
    q_c47(StridedTensor<CircleF4E7>),
    // F5 (i32 fraction)
    #[cfg(feature = "spirix")]
    q_c53(StridedTensor<CircleF5E3>),
    #[cfg(feature = "spirix")]
    q_c54(StridedTensor<CircleF5E4>),
    #[cfg(feature = "spirix")]
    q_c55(StridedTensor<CircleF5E5>),
    #[cfg(feature = "spirix")]
    q_c56(StridedTensor<CircleF5E6>),
    #[cfg(feature = "spirix")]
    q_c57(StridedTensor<CircleF5E7>),
    // F6 (i64 fraction)
    #[cfg(feature = "spirix")]
    q_c63(StridedTensor<CircleF6E3>),
    #[cfg(feature = "spirix")]
    q_c64(StridedTensor<CircleF6E4>),
    #[cfg(feature = "spirix")]
    q_c65(StridedTensor<CircleF6E5>),
    #[cfg(feature = "spirix")]
    q_c66(StridedTensor<CircleF6E6>),
    #[cfg(feature = "spirix")]
    q_c67(StridedTensor<CircleF6E7>),
    // F7 (i128 fraction)
    #[cfg(feature = "spirix")]
    q_c73(StridedTensor<CircleF7E3>),
    #[cfg(feature = "spirix")]
    q_c74(StridedTensor<CircleF7E4>),
    #[cfg(feature = "spirix")]
    q_c75(StridedTensor<CircleF7E5>),
    #[cfg(feature = "spirix")]
    q_c76(StridedTensor<CircleF7E6>),
    #[cfg(feature = "spirix")]
    q_c77(StridedTensor<CircleF7E7>),

    // ==================== BITPACKED TENSORS ====================
    p(BitPackedTensor), // Bitpacked tensor (1-256 bits per sample)

    // ==================== TOKA TREE (LOOM) TYPES ====================
    /// Toka Tree layout nodes are encoded as wrapped data: `vt`
    ///
    /// **Format:** `v(b't', inner_data)` where inner_data contains:
    /// - Type marker byte (b/g/c/l/x/u/p/i/s)
    /// - Node-specific data using Spirix types (CircleF4E4, ScalarF4E4)
    ///
    /// **Type markers:**
    /// - `b` = Box, `g` = Group, `c` = Circle, `l` = Line
    /// - `x` = Text, `u` = Button, `p` = Path
    /// - `i` = Image, `s` = Surface
    ///
    /// See `vsf::types::toka_tree` module for TokaNode encoding/decoding.

    // ==================== TOKA OPCODES ====================
    /// Toka VM opcode - two lowercase letters encoded as `{xx}`
    ///
    /// Binary format: `{` `a` `b` `}` (4 bytes) Where a and b are ASCII lowercase letters (a-z)
    ///
    /// Examples:
    /// - `{ps}` = push
    /// - `{ad}` = add
    /// - `{hl}` = halt
    op(u8, u8), // Opcode (first_letter, second_letter)
}

impl core::fmt::Display for VsfType {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            // Opcodes - descriptive names without brackets
            VsfType::op(a, b) => {
                let opcode = ((*a as u16) << 8) | (*b as u16);
                write!(f, "{}", opcode_name(opcode))
            }

            // Spirix scalars - delegate to their Display (already has ⦉⦊)
            #[cfg(feature = "spirix")]
            VsfType::s33(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s34(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s35(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s36(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s37(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s43(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s44(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s45(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s46(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s47(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s53(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s54(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s55(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s56(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s57(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s63(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s64(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s65(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s66(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s67(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s73(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s74(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s75(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s76(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s77(v) => v.fmt(f),

            // Spirix circles - delegate to their Display (already has ⦇⦈)
            #[cfg(feature = "spirix")]
            VsfType::c33(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c34(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c35(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c36(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c37(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c43(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c44(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c45(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c46(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c47(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c53(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c54(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c55(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c56(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c57(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c63(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c64(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c65(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c66(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c67(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c73(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c74(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c75(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c76(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c77(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::s_wide(v) => v.fmt(f),
            #[cfg(feature = "spirix")]
            VsfType::c_wide(v) => v.fmt(f),

            // Standard numeric types - wrap in ⦉⦊
            VsfType::u0(b) => write!(f, "⦉{}⦊", b),
            VsfType::u(v, _) => write!(f, "⦉{}⦊", v),
            VsfType::u3(v) => write!(f, "⦉{}⦊", v),
            VsfType::u4(v) => write!(f, "⦉{}⦊", v),
            VsfType::u5(v) => write!(f, "⦉{}⦊", v),
            VsfType::u6(v) => write!(f, "⦉{}⦊", v),
            VsfType::u7(v) => write!(f, "⦉{}⦊", v),
            VsfType::i(v) => write!(f, "⦉{}⦊", v),
            VsfType::i3(v) => write!(f, "⦉{}⦊", v),
            VsfType::i4(v) => write!(f, "⦉{}⦊", v),
            VsfType::i5(v) => write!(f, "⦉{}⦊", v),
            VsfType::i6(v) => write!(f, "⦉{}⦊", v),
            VsfType::i7(v) => write!(f, "⦉{}⦊", v),

            // Text types
            VsfType::d(s) => write!(f, "⦉{}⦊", s),
            VsfType::a(s) => write!(f, "⦉{}⦊", s),
            VsfType::x(s) => write!(f, "⦉{}⦊", s.escape_default()),

            // For all other types, fall back to Debug — but only when the errors-verbose feature is on. Without it, write a placeholder so the linker can drop the <VsfType as Debug>::fmt impl (and with it the IEEE-754 float-to-string code).
            #[cfg(feature = "errors-verbose")]
            _ => write!(f, "{:?}", self),
            #[cfg(not(feature = "errors-verbose"))]
            _ => write!(f, "⦉?⦊"),
        }
    }
}

impl VsfType {
    /// True for a colour value: every `r` type except the renderable objects (`ro*`) and the colour matrix (`rm`).
    pub fn is_colour(&self) -> bool {
        #[cfg(feature = "spirix")]
        if matches!(self, VsfType::rd(_) | VsfType::rb(_) | VsfType::rw(_) | VsfType::rq(..)) {
            return true;
        }
        matches!(
            self,
            VsfType::r(..)
                | VsfType::rcb
                | VsfType::rcc
                | VsfType::rcg
                | VsfType::rcj
                | VsfType::rck
                | VsfType::rcl
                | VsfType::rcn
                | VsfType::rco
                | VsfType::rcq
                | VsfType::rcr
                | VsfType::rcv
                | VsfType::rcw
                | VsfType::rcy
                | VsfType::re(_)
                | VsfType::rx(_)
                | VsfType::rz(_)
                | VsfType::ri(_)
                | VsfType::rp(_)
                | VsfType::ru(_)
                | VsfType::rs(_)
                | VsfType::rf(_)
                | VsfType::ra(_)
                | VsfType::rt(_)
                | VsfType::rh(_)
        )
    }

    /// The narrowest unsigned VSF type that holds `value`, using exponential-width encoding: `u3` ≤ 255, `u4` ≤ 65535, `u5` ≤ 2³²−1, otherwise `u6`. Pass one `u64` and the value is stored at minimal width without choosing a size marker by hand — unlike `IntoVsfType for u64`, which is fixed at `u6`.
    pub fn uint(value: u64) -> VsfType {
        if value <= u8::MAX as u64 {
            VsfType::u3(value as u8)
        } else if value <= u16::MAX as u64 {
            VsfType::u4(value as u16)
        } else if value <= u32::MAX as u64 {
            VsfType::u5(value as u32)
        } else {
            VsfType::u6(value)
        }
    }

    /// Extract value as usize
    ///
    /// Supports: u0, u3, u4, u5, u6, u7, u, o, n Returns None for incompatible types or overflow
    pub fn as_usize(&self) -> Option<usize> {
        match self {
            VsfType::u0(b) => Some(*b as usize),
            VsfType::u3(n) => Some(*n as usize),
            VsfType::u4(n) => Some(*n as usize),
            VsfType::u5(n) => Some(*n as usize),
            VsfType::u6(n) => {
                if *n <= usize::MAX as u64 {
                    Some(*n as usize)
                } else {
                    None
                }
            }
            VsfType::u7(n) => {
                if *n <= usize::MAX as u128 {
                    Some(*n as usize)
                } else {
                    None
                }
            }
            VsfType::u(n, _) | VsfType::o(n) | VsfType::n(n) => Some(*n),
            _ => None,
        }
    }

    /// Extract value as u64
    ///
    /// Supports: u0, u3, u4, u5, u6, u, o, n (if fits) Returns None for u7 (u128 may overflow) or incompatible types
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            VsfType::u0(b) => Some(*b as u64),
            VsfType::u3(n) => Some(*n as u64),
            VsfType::u4(n) => Some(*n as u64),
            VsfType::u5(n) => Some(*n as u64),
            VsfType::u6(n) => Some(*n),
            VsfType::u(n, _) | VsfType::o(n) | VsfType::n(n) => {
                if *n <= u64::MAX as usize {
                    Some(*n as u64)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Extract value as u128
    ///
    /// Supports: u0, u3, u4, u5, u6, u7, u, o, n — the widest unsigned accessor, and the only one that reaches u7 (u128), which no other accessor covers. Never overflows: every supported variant widens losslessly into u128.
    pub fn as_u128(&self) -> Option<u128> {
        match self {
            VsfType::u0(b) => Some(*b as u128),
            VsfType::u3(n) => Some(*n as u128),
            VsfType::u4(n) => Some(*n as u128),
            VsfType::u5(n) => Some(*n as u128),
            VsfType::u6(n) => Some(*n as u128),
            VsfType::u7(n) => Some(*n),
            VsfType::u(n, _) | VsfType::o(n) | VsfType::n(n) => Some(*n as u128),
            _ => None,
        }
    }

    /// Extract value as i64
    ///
    /// Supports: i3, i4, i5, i6, i (auto-sized), plus any unsigned that fits — a non-negative quantity is legitimately written either signed or unsigned, and the READER must not care which width (or sign form) the encoder chose. The signed sibling of [`as_u64`](Self::as_u64); readers of parsed data use these, never exact-variant matches (auto-sized writes decode as the smallest concrete width, so a `VsfType::i(..)`/`VsfType::u(..)` match never fires on a wire value).
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            VsfType::i3(n) => Some(*n as i64),
            VsfType::i4(n) => Some(*n as i64),
            VsfType::i5(n) => Some(*n as i64),
            VsfType::i6(n) => Some(*n),
            VsfType::i(n) => i64::try_from(*n as i128).ok(),
            _ => self.as_u64().and_then(|n| i64::try_from(n).ok()),
        }
    }

    /// Extract value as u8
    ///
    /// Supports: u0, u3, u4 (with bounds check) Returns None for larger types or overflow
    pub fn as_u8(&self) -> Option<u8> {
        match self {
            VsfType::u0(b) => Some(*b as u8),
            VsfType::u3(n) => Some(*n),
            VsfType::u4(n) => {
                if *n <= u8::MAX as u16 {
                    Some(*n as u8)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Extract as string reference
    ///
    /// Supports: x (UTF-8 text), a (ASCII text), d (dictionary key) Extract an eagle time as i64 oscillations — width-agnostic across the e-family (e5 widens, e7 narrows when it fits), the temporal sibling of [`as_u64`](Self::as_u64). Readers use THIS, never an exact `EtType::e6` match: the same doctrine that killed the ek parse-death class for integers applies to times.
    pub fn as_eagle(&self) -> Option<i64> {
        match self {
            VsfType::e(EtType::e5(t)) => Some(*t as i64),
            VsfType::e(EtType::e6(t)) => Some(*t),
            VsfType::e(EtType::e7(t)) => i64::try_from(*t).ok(),
            _ => None,
        }
    }

    pub fn as_string(&self) -> Option<&str> {
        match self {
            VsfType::x(s) => Some(s),
            VsfType::a(s) | VsfType::d(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Extract as byte slice
    ///
    /// Supports: v (wrapped bytes), t_u3 (a tensor of bytes, 1-D or not), the standard hash family (hp/hb/hs/hm/hg/hc/hk), the application-specific Photon hashes (hP/hR/hI/hV), an idea (hi), a thing (ht), public/symmetric keys (ke/kx/kc/ka, the verification keys kvf/kvs/kvr, the RSA signing key kgr), and signatures (ge/gp). Photon reads handle-proofs as `hP` and blobs as `ge`, so those two must be covered here.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            VsfType::v(_, bytes) => Some(bytes),
            VsfType::t_u3(tensor) => Some(&tensor.data),
            VsfType::hp(bytes)
            | VsfType::hb(bytes)
            | VsfType::hs(bytes)
            | VsfType::hm(bytes)
            | VsfType::hg(bytes)
            | VsfType::hc(bytes)
            | VsfType::hk(bytes)
            | VsfType::hP(bytes)
            | VsfType::hR(bytes)
            | VsfType::hI(bytes)
            | VsfType::hV(bytes)
            | VsfType::hi(bytes)
            | VsfType::ht(bytes)
            | VsfType::ke(bytes)
            | VsfType::kx(bytes)
            | VsfType::kc(bytes)
            | VsfType::ka(bytes)
            | VsfType::kvf(bytes)
            | VsfType::kvn(bytes)
            | VsfType::kvs(bytes)
            | VsfType::kvr(bytes)
            | VsfType::kge(bytes)
            | VsfType::kgf(bytes)
            | VsfType::kgn(bytes)
            | VsfType::kgs(bytes)
            | VsfType::krx(bytes)
            | VsfType::ksb(bytes)
            | VsfType::kgr(bytes)
            | VsfType::ge(bytes)
            | VsfType::gp(bytes)
            | VsfType::gm(bytes)
            | VsfType::gf(bytes)
            | VsfType::gn(bytes)
            | VsfType::gs(bytes)
            | VsfType::gd(bytes) => Some(bytes),
            _ => None,
        }
    }

    /// Check if value is truthy (non-zero)
    ///
    /// Returns true for any non-zero numeric value. Returns error for non-numeric types.
    ///
    /// Supported types: s44, c44, u/u3-u7, i/i3-i7, u0 (bool)
    pub fn is_truthy(&self) -> Result<bool, String> {
        match self {
            // Spirix types
            #[cfg(feature = "spirix")]
            VsfType::s44(v) => Ok(!v.is_zero()),
            #[cfg(feature = "spirix")]
            VsfType::c44(v) => Ok(!v.is_zero()),

            // Boolean
            VsfType::u0(v) => Ok(*v),

            // Unsigned integers
            VsfType::u(v, _) => Ok(*v != 0),
            VsfType::u3(v) => Ok(*v != 0),
            VsfType::u4(v) => Ok(*v != 0),
            VsfType::u5(v) => Ok(*v != 0),
            VsfType::u6(v) => Ok(*v != 0),
            VsfType::u7(v) => Ok(*v != 0),

            // Signed integers
            VsfType::i(v) => Ok(*v != 0),
            VsfType::i3(v) => Ok(*v != 0),
            VsfType::i4(v) => Ok(*v != 0),
            VsfType::i5(v) => Ok(*v != 0),
            VsfType::i6(v) => Ok(*v != 0),
            VsfType::i7(v) => Ok(*v != 0),

            _ => Err(crate::type_mismatch_err!(
                "Cannot check truthiness of non-numeric type",
                self
            )),
        }
    }

    /// The section this value is, when it is a nested section.
    pub fn as_section(&self) -> Option<&crate::file_format::VsfSection> {
        match self {
            VsfType::section(nested) => Some(nested),
            _ => None,
        }
    }

    /// Check if this is a numeric type
    ///
    /// Returns true for all integer, boolean, and scalar types. Does not require the value to be truthy.
    pub fn is_numeric(&self) -> bool {
        match self {
            #[cfg(feature = "spirix")]
            VsfType::s44(_) | VsfType::c44(_) => true,
            VsfType::u0(_)
            | VsfType::u(_, _)
            | VsfType::u3(_)
            | VsfType::u4(_)
            | VsfType::u5(_)
            | VsfType::u6(_)
            | VsfType::u7(_) => true,
            VsfType::i(_)
            | VsfType::i3(_)
            | VsfType::i4(_)
            | VsfType::i5(_)
            | VsfType::i6(_)
            | VsfType::i7(_) => true,
            _ => false,
        }
    }
}

/// Opcode name lookup for Toka opcodes
fn opcode_name(opcode: u16) -> &'static str {
    match opcode {
        // Stack manipulation
        0x7073 => "push",
        0x7070 => "pop",
        0x6470 => "dup",
        0x646e => "dup_n",
        0x7377 => "swap",
        0x7274 => "rotate",

        // Local variables
        0x6c61 => "local_alloc",
        0x6c67 => "local_get",
        0x6c73 => "local_set",
        0x6c74 => "local_tee",

        // Arithmetic
        0x6164 => "add",
        0x7362 => "sub",
        0x6d6c => "mul",
        0x6476 => "div",
        0x7263 => "recip",
        0x6d64 => "mod",
        0x6e67 => "neg",
        0x6162 => "abs",
        0x7371 => "sqrt",
        0x7077 => "pow",
        0x6d6e => "min",
        0x6d78 => "max",
        0x636d => "clamp",
        0x666c => "floor",
        0x636c => "ceil",
        0x726e => "round",
        0x6661 => "frac",
        0x6c70 => "lerp",

        // Trigonometry
        0x736e => "sin",
        0x6373 => "cos",
        0x746e => "tan",
        0x6973 => "asin",
        0x6963 => "acos",
        0x6961 => "atan",
        0x6132 => "atan2",

        // Comparison
        0x6571 => "eq",
        0x6e65 => "ne",
        0x6c6f => "lt",
        0x6c65 => "le",
        0x6774 => "gt",
        0x6765 => "ge",

        // Logic
        0x616e => "and",
        0x6f72 => "or",
        0x6e74 => "not",

        // Type system
        0x7479 => "typeof",
        0x7473 => "to_s44",
        0x7475 => "to_u32",
        0x7478 => "to_string",

        // Arrays
        0x6177 => "array_new",
        0x616c => "array_len",
        0x6167 => "array_get",
        0x6165 => "array_set",
        0x6170 => "array_push",
        0x616f => "array_pop",

        // Strings
        0x7363 => "string_concat",
        0x736c => "string_len",
        0x7373 => "string_slice",

        // Handles
        0x6872 => "handle_read",
        0x6877 => "handle_write",
        0x6863 => "handle_call",
        0x6871 => "handle_query",

        // Drawing
        0x6372 => "clear",
        0x6672 => "fill_rect",
        0x7372 => "stroke_rect",
        0x6663 => "fill_circle",
        0x736f => "stroke_circle",
        0x646c => "draw_line",
        0x6474 => "draw_text",
        0x7366 => "set_font",

        // Colour utilities
        0x6361 => "rgba",
        0x6362 => "rgb",
        0x6369 => "colour_lerp",
        0x6368 => "hsla",

        // Control flow
        0x636e => "call",
        0x6364 => "call_indirect",
        0x7265 => "return",
        0x7276 => "return_value",
        0x6a6d => "jump",
        0x6a69 => "jump_if",
        0x6a7a => "jump_zero",

        // Random numbers
        0x7264 => "random",
        0x7267 => "random_gauss",
        0x7272 => "random_range",

        // Cryptography
        0x6268 => "blake3",

        // Time
        0x746d => "timestamp",

        // Error handling
        0x6172 => "assert",
        0x686c => "halt",

        // Debug
        0x6462 => "debug_print",
        0x6473 => "debug_stack",
        0x6e70 => "nop",

        _ => "unknown_opcode",
    }
}
