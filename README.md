<p align="center">
  <img src="vsf.png" alt="VSF Logo" width="400"/>
</p>

# VSF (Versatile Serial Format)

A self-describing binary format for any kind of data. For images, it adds a colour model that says what each one claims.

Every value carries its type. Every file carries its hash. Every number is as wide as it needs to be and no wider. Every colour entry says whether it was measured or assumed, and by whom. Having all of it in one open format, checked by default, is the point.

**Readable by people and by AI.** Every value carries its type and size, and every section its name, so a file can be printed exactly as it is stored, with no schema and without the program that wrote it. `vsfinfo` shows each value in VSF's own notation, type and size first (`z3⦉9⦊ version`, `l5⦉96002205⦊ File length`), each section by name, offset and size, and whether the hashes verify. A person can read that, and so can a language model, which can then explain or check a file it has never seen. The printout is for reading; files are written by code.

**Crate:** `vsf` 0.11.4, format v11, reads v9. **Docs and examples:** https://holdmyoscilloscope.com/vsf/

**In this repository:** [`colour.md`](colour.md), the VSF RGB colourspace · [`idt/`](idt/README.md), Input Device Transforms: the four classes, tiers, and the image field set · [`units.md`](units.md), the base-unit system · [`MEDIA-TYPE.md`](MEDIA-TYPE.md), the media type registrations.

---

## What it carries

- **The container.** Typed values, sections with a table of contents, a BLAKE3 hash on every file, per-section content hashes, Ed25519 signatures and lazy partial reads. Edits are appended as generations, so the original bytes never move and any earlier state can be checked out (`vsfinfo history`, `checkout`, `undo`).
- **Images.** VSF RGB (primaries at 703/523/462 nm, Illuminant E white), four IDT classes with tiers, spectral camera profiles, and 32 source primaries and 37 transfer curves (sRGB, Display P3, Rec.2020, ACES, S-Log3, LogC4, Apple Log and the rest) kept exactly as they arrived, each held to colour-science 0.4.7 in `tests/encoding_references.rs`.
- **Raw photography.** [opsin](https://github.com/nickspiker/opsin) converts a DNG to VSF with its matrices, illuminants and calibration signature kept verbatim, renders it bit for bit as the source did, and writes a characterization made here back into a DNG every reader applies.
- **Audio and video.** Photon carries encrypted, compressed, multi-track audio and video in VSF. A RAW clip (`visual::clip`) is one document written while it records: each frame a section of its own, lossless, in the CFA band code (`visual::cfa_band`, 10-bit mosaics) or bit-packed at the bits the frame needs, and a clip whose writer died reads up to its last whole frame. An 8- or 10-bit plane can travel as one AV1 key frame (`visual::av1`, features `av1-encode` and `av1-decode`); sensor and calibration planes stay lossless.
- **Drawings.** The `ro*` renderable objects hold a scene of shapes, paths, nodes and paint (a `vector` section), and `vsf::raster` (feature `raster`, no_std) is the reference rasterizer for them.
- **Numbers, time and place.** Integers of any width, IEEE and Spirix floats, complex numbers, bit-packed tensors, Eagle Time, Dymaxion WorldCoord and Huffman-compressed Unicode text.

---

## What a colour entry says

Every colour transform in a VSF file carries a class, saying what it claims: Absolute (the light, as it was), Relative (the object, with the illuminant divided out), Creative (a deliberate look) or Technical (no claim about the scene). It also carries a tier, saying who measured it: this unit, the model, or a convention. A camera JPEG is Creative, because white balance alone decides it.

A camera's spectral response can travel with the file, so the transform can be rebuilt for any light and any observer. Conversions between sRGB, Display P3, Adobe RGB, Rec.2020, ACES and the camera log spaces are colorimetric, with no hidden white balance. [`idt/README.md`](idt/README.md) is the full model, and how it relates to DNG, ICC and ACES.

---

## Exponential Width Encoding

Every integer on the wire is a type letter, one marker byte, then the bytes, big-endian:

```
Value 42:         'u' '3' 0x2A           8 bits
Value 4,096:      'u' '4' 0x10 0x00      16 bits
Value 2^32 - 1:   'u' '5' + 4 bytes      32 bits
Value 2^64 - 1:   'u' '6' + 8 bytes      64 bits
Value 2^128 - 1:  'u' '7' + 16 bytes     128 bits
```

The marker is a base36 digit. `0` to `9` are 0 to 9, `A` to `Z` are 10 to 35. A marker of value N means 2^N bits follow. So `u0` is a bool, `u3` a byte, `u6` a u64, `uA` 1024 bits, and `uZ` 2^35 bits, which is 4 GiB and more than any single integer will need.

What that buys:

0. **O(1) skip.** Read the marker, know the width, move on. No continuation bits, no length-of-length.
1. **No ceiling.** The marker is the exponent. Thirty-six exponents cover bool to 4 GiB with one byte.
2. **Canonical form.** A writer emits the narrowest marker that holds the value, and a reader rejects a value a narrower marker would have held. One number has exactly one byte form, so two byte strings never decode to the same value. That is what makes byte-exact hashing and signatures mean something.
3. **Printable.** Markers are ASCII, so a hex dump reads.

Width markers before an integer have a long history, from ASN.1 BER (1988) to CBOR. VSF makes the marker the exponent directly, holds every width to a power of two, requires the minimal form, and uses the same scheme for every length, offset and count in the file, so nothing in the format has a size limit the data did not bring.

---

## Type tags

Every value is `⦉letter(s)⦊⦉size⦊⦉data⦊`. The letters say the type. The second byte says which of three things you are looking at, and the ranges never overlap:

| Second byte | ASCII | Meaning |
|---|---|---|
| `0` to `9` | 0x30 to 0x39 | size exponent, base36 low |
| `A` to `Z` | 0x41 to 0x5A | size exponent, base36 high |
| `a` to `z` | 0x61 to 0x7A | named family member |

```
u3  u6  f4  f5  f6  f7  i4  s44  c55     sized primitives
hp  hb  ge  ke  na  nh  wa       family members
d   o   l   x   a   e   w   v    single-letter types
```

`f4`/`f5`/`f6`/`f7` are 16-, 32-, 64- and 128-bit IEEE floats (the digit is log2 of the width; Rust has no stable `f16` or `f128`, so `f4` and `f7` are carried as their bits in `vsf::F16` and `vsf::F128`, with conversions that say when they round), `j5`/`j6` complex, `s44` a Spirix scalar with a 16-bit fraction and 16-bit exponent, and so on.

### Families

| Prefix | Family | Members |
|---|---|---|
| `h` | Hash | `hp` provenance (BLAKE3 of source bytes) `hb` file hash `hs` `hm` `hg` `hc` `hk`, `hi` an idea (a kind, a meaning) `ht` a thing (the same across its versions), plus Photon's `hP` `hR` `hI` `hV`; the 32-byte ones have Rust types `Hp` `Hb` `Hi` `Ht` `HP` `HI` `HV` |
| `g` | Signature | `ge` Ed25519 `gp` `gd` `gs` `gf` `gn` `gr` `gm` `gH` |
| `k` | Key | `ke` Ed25519 `kx` X25519 `kp` `kc` `ka` and more; private halves `kge` `kgf` `kgn` `kgs` (signing, `kg` + the signature it makes) and `krx` (X25519, `kr` + the algorithm it agrees with) |
| `ks` | Shared secret | `ksx` `ksp` `ksk` `ksf` `ksn` `ksl` `ksh` `ksm`, `ksb` BLAKE3-derived |
| `m` | MAC | `mh` HMAC-SHA256 `mp` Poly1305 `mb` BLAKE3-keyed `mc` CMAC |
| `n` | Network | `na` address `nh` host `ni` IPv4 `nj` IPv6 `nc` CIDR `nm` MAC address `np` port `ns` socket `nu` URL `nn` DNS name `nw` WiFi network name (an SSID's 0 to 32 octets) |
| `r` | Colour / raster | `re` `ru` `ra` `rf` and the rest; `ro*` are drawable objects (shapes, nodes, paint) whose numbers take any numeric type, in the containing node's frame, angles in turns |
| `t_` | Tensor, contiguous | one per element type |
| `q_` | Tensor, strided | one per element type |
| `p` | Bit-packed tensor | 1 to 128 bits per element |
| `s`, `c` | Spirix scalar, circle | 25 each, F3 to F7 × E3 to E7 |
| `d` `o` `l` | Dictionary key, offset, length | the container's own structure |
| `a` `x` | ASCII text, Huffman Unicode | `a` and `d` hold a `vsf::Ascii`, which cannot hold a byte past 127 |
| `e` | Eagle Time | |
| `w` | World | `w` coordinate `wm` cell `wa` postal address `wl` language (ISO 639-3, 15924, 3166-1) |
| `op` | Opcode | executable bytecode |

329 variants in `VsfType` today. The enum is the format: add a variant and the encoder, decoder and `vsfinfo` will not compile until they handle it. The code is Rust, with the usual Rust guarantees and no others; a format parser still has to bound what it allocates against what it was handed, and a bug report is the right response to one that does not.

---

## What the types buy

### Bit-packed tensors

A 14-bit sensor stores 14 bits, not 16. A 4-bit quantised model stores 4. Phred scores store 6.

```rust
let raw = BitPackedTensor::pack(12, vec![4096, 3072], &samples);  // 18 MB, not 24
```

1 to 128 bits per element. `BitPackedView` unpacks any rows or tile straight from the bytes without copying the rest, and with the `rayon` feature pack and unpack go parallel with byte-identical output.

### Cryptographic primitives as types

```rust
VsfType::h(HASH_BLAKE3, hash)       // hash, with its algorithm
VsfType::g(SIG_ED25519, signature)  // signature
VsfType::k(KEY_ED25519, pubkey)     // key
VsfType::m(MAC_HMAC_SHA256, tag)    // MAC
```

The algorithm travels in the type, so a SHA-256 hash cannot be handed to code expecting BLAKE3. Implemented today: BLAKE3 hashing (always on), Ed25519 verification and whole-file signing (`sign_file`, `verify_file_signature`: `crypto-verify`, no_std), and section signing, X25519, ChaCha20-Poly1305 and AES-GCM (`crypto`).

### Spirix

Two's-complement floating point. One zero. One infinity, for actual singularities. Values too small or too large to represent keep their sign. `a × b = 0` exactly when `a = 0` or `b = 0`. Undefined results record why they are undefined. Precision and range chosen independently, F3E3 to F7E7. VSF stores all 25 scalar and 25 circle (complex) types as primitives; the arithmetic is the optional `spirix` crate.

### WorldCoord and Eagle Time

A Dymaxion-projected Earth coordinate, 2.14 mm average and 5.06 mm worst case in 64 bits. Eagle Time is physics-bounded consensus time, optional in the header: a clockless device omits it rather than writing a placeholder.

### Huffman text

`x` is NFC-normalised Unicode under a global frequency table shipped with the crate (`huffman_codes.bin`, BLAKE3-verified at every build). Since v11 the table is in a fixed order (`tools/codebook/`, deterministic): the 712 codes of 20 bits or fewer and all of ASCII as they always were, every other codepoint ascending on the remaining codewords, so a no_std build can carry all of it in 7.3 KB (`x-full`). About 36% smaller than UTF-8 on typical text, 83 MB/s encode and over 100 MB/s decode on a 2025 desktop. The table is the wire format: ihi's identity handles derive from it, which is why the 0.6 lane exists (below).

---

## Integrity and provenance

Every file built by `VsfBuilder` carries a BLAKE3 hash of the whole file in its header. There is no opt-out. `verification::read_verified` checks it before handing anything back, on a desktop or in an nRF52840 bootloader with `default-features = false` and `crypto-verify`. A verified read is strict where the plain parsers are lenient: it refuses a header with no closing `>` and a stray byte between a section's fields, and Ed25519 signatures are checked with `verify_strict`, which refuses a small-order key.

Three layers above that:

0. **Content hashes per section.** `VsfBuilder::content_hashes(true)` gives every table-of-contents entry a BLAKE3 of its body, checked by `Document::content_hash_ok`. A section that is never moved stays provable whatever is appended after it.
1. **Signatures.** `sign_section` signs a hash of the whole document with that section's signature slot zeroed, so it proves the file as built, and the per-section content hashes keep each section provable on its own.
2. **Calibration hashes.** A RAW names its dark, flat, bias, vignette and distortion frames by hash, so the wrong frame is caught before it corrupts a photograph.

BLAKE3 hashes at several GB/s per core, so on most storage the hash adds little to the time spent reading or writing the file.

---

## Lazy reads

`container::Document` opens any `ByteSource` (a slice, a `Vec`, a `File`) by reading the header alone, then fetches a section's bytes only when asked. `Document::packed` finds a bit-packed plane without copying it, and `packed_rows_u16` reads just the rows a viewer needs. The older parsers in `parse` and `VsfSection::parse` still materialise whole values; use `Document` when that matters.

---

## Quick start

```toml
[dependencies]
vsf = "0.11"
```

```rust
use vsf::{VsfType, BitPackedTensor, Tensor};
use vsf::crypto_algorithms::HASH_BLAKE3;

// 12-bit camera RAW, packed at 12 bits
let raw = BitPackedTensor::pack(12, vec![4096, 3072], &pixel_data);
let encoded = VsfType::p(raw).flatten();

// 8-bit greyscale as a tensor
let img = VsfType::t_u3(Tensor::new(vec![1920, 1080], grey));

// Text, Huffman compressed (needs the `text-encode` feature)
let doc = VsfType::x("Kia ora".to_string());

// A hash that knows its algorithm
let hash = VsfType::h(HASH_BLAKE3, hash_bytes);

// Round trip
let decoded = VsfType::parse(&encoded)?;
assert_eq!(original, decoded);
```

### A minimal RAW

```rust
use vsf::builders::build_raw_image;
use vsf::types::BitPackedTensor;

let samples: Vec<u64> = vec![2048; 4096 * 3072];
let image = BitPackedTensor::pack(12, vec![4096, 3072], &samples);
let bytes = build_raw_image(image, None, None, None)?;   // file hash included
```

The other three arguments are `RawMetadata` (CFA pattern, black and white levels, calibration frame hashes), `CameraSettings` (ISO, shutter, aperture, focal length) and `LensInfo`. See `examples/create_raw_image.rs`.

### Features

| Feature | Enables |
|---|---|
| (default) | `std`, the schema registry, verbose decode errors |
| `derive` | `#[derive(Vsf)]`, one struct definition for both codec halves |
| `text-encode` | `VsfType::x` Huffman text (std; the `x-full` tables, about 35 KB, since 2026-12-08: the 8.9 MB codebook is no longer linked) |
| `x-compact`, `x-latin`, `x-lang16`, `x-full` | `VsfType::x` without std (`vsf::x_text`), the same bytes from generated tables: the 712 commonest characters in 6.5 KB, the Latin blocks, those plus Cyrillic and Devanagari, or every Unicode scalar value in 7.3 KB (the last three link `unicode-normalization` for NFC) |
| `text` | `vsfinfo` and friends: inspect + text-encode + clap |
| `crypto-verify` | Ed25519 verification only, no_std |
| `crypto` | signing, X25519, ChaCha20-Poly1305, AES-GCM |
| `spirix` | Spirix arithmetic for the `s`/`c` types |
| `rayon` | parallel bit-pack and unpack |
| `logging`, `log-bridge` | the durable VSF log sink, and routing the `log` crate into it |
| `image-tools`, `image-decode` | the `vsfimg` converter, and the decode half on its own |
| `av1-decode`, `av1-encode`, `av1` | AV1 planes in `vsf::visual`: read (rav1d, 8 and 10 bits), write (rav1e), or both |
| `av1-threads`, `av1-asm` | rav1e's tiles on the rayon pool, and rav1e's assembly (aarch64 and x86-64; x86-64 needs NASM) |
| `markdown` | `vsf::tuhinga::from_markdown`: a Markdown document read into a tuhinga (`vsf::tuhinga`, always built), one way only (pulldown-cmark) |
| `raster` | `vsf::raster`, the reference rasterizer for `ro*` scenes, no_std |
| `inspect` | `vsf::inspect`, the formatter behind `vsfinfo` (coloured output) |
| `registry`, `errors-verbose` | default: the global schema registry (needs atomics), and `{:?}` of the value in decode errors |

Embedded builds use `default-features = false`; everything that needs an allocator or atomics is behind a feature.

### Binaries

- `vsfinfo`: a 1:1 literal dump of any VSF file (`--features text`).
- `vsflog`: read a `.log.vsf` structured log, with level and grep filters and `-f` (default features).
- `vsfimg`: any PNG, JPEG, WebP or TIFF to a canonical VSF image, ICC honoured (`--features image-tools`).

---

## Parsing

Two tiers. `VsfSection::parse` is schema-agnostic: it returns a section's name and raw fields, no validation, caller holds the pointer. `SectionBuilder::parse` takes a `SectionSchema`, validates the section name and each field's type, and returns a builder you can modify and re-encode:

```rust
use vsf::schema::{SectionSchema, SectionBuilder, TypeConstraint};

let schema = SectionSchema::new("camera")
    .field("iso", TypeConstraint::AnyUnsigned)
    .field("shutter", TypeConstraint::AnyFloat)
    .field("model", TypeConstraint::AnyString);

let builder = SectionBuilder::parse(schema, &section_bytes)?;
builder.set("iso", 1600u32)?;
let bytes = builder.encode()?;
```

Both parse the same `[d"name"(d"field":value)...]` bytes.

### Nested sections

A value can itself be a section: `(d"slot":[(d"port":u4…)…])`. The field's name names the nested section, the body is `[` fields `]`, and a field may be repeated or hold several. A nested section has no table-of-contents entry: its bytes are inside its parent's, so the file's hash, the parent's content hash and any signature cover it as they cover every other value.

```rust
let mut slots = VsfSection::new("party_slots");
for slot in &party_slots {
    let mut s = VsfSection::new("slot");
    s.add_field("handle_hash", VsfType::hb(slot.handle_hash.to_vec()));
    s.add_field("offer_x25519_pub", VsfType::kx(slot.x25519_pub.to_vec()));
    slots.add_nested_section(s);
}
// Reading: every `slot`, in order.
for slot in section.nested_sections("slot") { let hash = slot.bytes32("handle_hash"); }

// With a schema: a nested kind is declared with its own schema, may appear zero or more times, and each one is validated against it.
let slot = SectionSchema::new("slot").field("handle_hash", TypeConstraint::Blake3Rolling).field("offer_x25519_pub", TypeConstraint::X25519Key);
let schema = SectionSchema::new("party_slots").nested(slot.clone());
let bytes = schema.build().add_nested(slot.build().set("handle_hash", VsfType::hb(h))?.set("offer_x25519_pub", VsfType::kx(k))?)?.encode()?;
let parsed = SectionBuilder::parse_strict(schema, &bytes)?;   // an undeclared nested kind is refused; `parse` drops it
let slots = parsed.get_nested("slot");
```

Nesting is as deep as the data needs. No reader, writer, copy, comparison or drop recurses over it (`VsfSection::walk` gives the whole tree as a flat run of events), so a hostile file nested as deep as it is long costs heap in proportion to its bytes and no stack. `vsfinfo` prints nested sections indented. `#[derive(Vsf)]` maps a field whose type is another derived struct to a nested section (`Option<T>` optional, `Vec<T>` repeated). Readers before this (0.11.0, 0.11.1) refuse a section that holds one, by name (`Invalid type marker: [`); they read the file's other sections as before. Official schemas (image, camera, audio, network_peer, announce) and examples are in [`src/schema/README.md`](src/schema/README.md). Section names take dots (`camera.sensor`).

File I/O is out of scope on purpose. The crate gives you bytes; a file, a socket, an mmap or a database blob is your decision.

---

## Versioning

From 0.8.0 the crate minor is the format version: vsf 0.11.x writes v11 files. Any breaking change, wire or API, bumps both. Every file header carries two numbers: `z`, the version that wrote it, and `y`, the oldest reader that reads it correctly. A writer works `y` out from what the file holds: each type records the version its current bytes arrived in ([`src/types/since.rs`](src/types/since.rs)), and `y` is the latest of those across the file. A file using only v9 types says `y9` whatever wrote it, so a v9 reader opens it. Readers enforce both numbers by name ("file is v7, this build reads v9+"), never by misparsing.

The 0.6 lane (`0.6.42`) is the frozen encoder for [ihi](https://crates.io/crates/ihi): byte-identical to 0.8.0, published so the identity-critical `x` encoder can never move under handle-proof derivation. Do not pin `"0.6"` unless you are ihi. It changes only for coordinated encoder emergencies. ihi up to 0.0.48 pins that lane; from 0.0.49 ihi hashes handles on v11's fixed-order codebook (`x-full`), where a handle made only of the 747 characters that kept their codewords hashes as before. vsf itself has no handle function since 0.11.1: the handle proof is a type here (`hP`), and making one is ihi's.

Yank policy: a release that wrote wrong bytes is yanked (0.4.0, 0.4.1). A release that misread valid files but never wrote a bad byte is superseded and left in history (0.4.2, 0.5.0). `tests/frozen_wire.rs` pins the exact bytes of `x`, `a` and `d`, and `tests/since.rs` pins every type's bytes beside its version, refusing a byte change unless that type's version rises with it. Full history in [`CHANGELOG.md`](CHANGELOG.md).

---

## The rest of the stack

VSF is the encoding the rest of it serialises thru: Spirix (arithmetic), TOKEN (identity), Eagle Time (time), Dymaxion (location), ihi, tohu, manifestus and Photon. The vocabulary those layers share is defined once, in `docs/GLOSSARY.md` in the ferros repo.

---

## Contributing

Active development. The core encoding and decoding are stable and pinned by tests. Issues and pull requests are open; the name on the commits is whoever wrote them.

---

## License

Three things, three licenses:

- **Code** (this crate, `vsf-derive`, the tools): [Mozilla Public License 2.0](LICENSE). Use it anywhere, including in closed products and in hardware. Change a file from this repo and ship it, and that file's source ships too. That is the whole obligation, and it is what keeps the format from ever going closed: every improvement to the encoding comes back out. MPL carries its own patent grant from every contributor.
- **Specification** (`MEDIA-TYPE.md`, `colour.md`, `units.md`, `idt/`): [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Implement it in any language, under any license, for any purpose. It is published, dated and public so that nobody can patent it out from under anyone.
- **Name**: [TRADEMARK.md](TRADEMARK.md). "VSF" means files that open in every VSF reader. Conforming implementations may call themselves VSF. A fork that changes the wire is a different format and picks a different name.

Nobody is asked for money, attribution beyond what MPL requires, or permission. Sell what you build with it. The format itself stays free, for everyone, forever, and the licenses above are the mechanism, not a request.
