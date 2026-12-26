# Changelog

All notable changes to VSF will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Format v11 still. One addition to a closed vocabulary: a reader from 0.11.4 or earlier refuses a plane, view or flat image tagged `tg2` by name ("unknown encoding"), cleanly and never as a misread. One change to one: an Absolute entry's scale counts photons, unit `quanta` in place of `si_radiance`, and each side refuses the other's (0.11.4 and earlier: "unknown unit 'quanta'"; this: `si_radiance` refused, and a scale without `peaks_nm`), so no IDT is ever read in the wrong unit.

### Changed (breaking)
- **An Absolute IDT counts photons** ([`idt/absolute.md`](idt/absolute.md), "`sensitivity` is the load-bearing field" and decision 2; the owner, 2026-12-26: "Yup. Needs done."). `sensitivity` is photons·m⁻² at white level, monochromatic at a new per-channel `peak_nm`, the peak of the channel's relative quantum efficiency; the curve is quantum efficiency; the unit is `quanta`. A sensor counts photons (quantum efficiency, shot noise, full well, read noise), so the one scalar that says what the counts are is a count, and the sensor-side reference spectrum is Std Q. The output is unchanged: SI radiance in VSF RGB, white Std E. The read chain gains one exact step, `H = N × hc / peak_nm`.
  - `spectral_image::EntryScale` gains `peak_nm: [f32; 3]` (zero for Relative) and `exposure_joules()`, the scale as J·m⁻² at each peak; `HC_J_NM` is hc in J·nm, exact by the SI. `Unit::SiRadiance` is gone, `Unit::Quanta` (`quanta`) is the Absolute unit.
  - Wire: `peaks_nm` `t_f5 [n, 3]` beside `sensitivities`, `gain_refs` and `units`; all four or none. A quanta scale needs positive peaks, a reflectance scale zeros.
  - **No reader for the energy form.** `si_radiance` and a scale without `peaks_nm` are refused with a message saying to re-derive the IDT. The only files that carried one were the Pixel 8 Pro's four IDTs (ferros `data/pixel-8-pro-calibration`), converted the same day: each scalar exactly thru its stored energy curve, each matrix column by the curve at the new peak, every matrix × scale product kept to f32 rounding (worst 8 × 10⁻⁸).
  - **Breaking for a patch release:** a struct literal of `EntryScale` needs `peak_nm`, and a `match` on `Unit` the new arm.

### Added
- **`tanhgamma2`, short `tg2`: VSF RGB for imagery** ([`colour.md`](colour.md), "Imagery: tanh, Then Gamma 2"; the owner, 2026-12-20). `encoded = √tanh(linear)`, decoded as `atanh(encoded²)`: the two steps of `gamma2tanh` in the other order. Diffuse white at code 223 of 256, the top 8-bit code from 2.8 times white up, 96 codes from a quarter of white to white where `g2t` has 77. It is the curve Mahere's imagery cells have stored since 2026-10-09 under a tone byte of their own, now a tag any reader knows. No headroom parameter.
  - `visual::Encoding::TanhGamma2`, one of VSF's own (`is_vsf`), so a plane, a view and the flat `image` section take it.
  - `colour::convert`: `linearize_tanhgamma2_*` and `delinearize_tanhgamma2_*` for f32 (0 to 1, 8-bit, 16-bit, any depth from 1 to 16, RGB triples) and for S44 (0 to 1, 8-bit, 16-bit), settled against the decoder as `g2t`'s are.
  - `tests/tanhgamma2.rs`: every code of 8, 10, 12 and 16 bits round-trips in f32, every 8-bit code in S44 and 16-bit within one code, white and the top code where the spec says, and the curve is told from `g2t`.
- **Equal spectra, Std n** ([`colour.md`](colour.md), "Equal Spectra: Std n"; the owner, 2026-12-26). Std n is the spectrum with power per nanometre ∝ λ⁻ⁿ, so a "flat" spectrum names its axis by one integer: **Std E** (n = 0, flat energy per nm, CIE Illuminant E, VSF RGB's white), **Std Q** (n = 1, flat photons per nm, the same light as flat energy per log-wavelength; the reference for detectors that count quanta), **Std H** (n = 2, flat energy per Hz, the same light as flat photons per log-wavelength; astronomy's AB reference) and **Std 3** (n = 3, flat photons per Hz). Lower-case n: it is an exponent, not a name.
  - `colour::spectral::equal`: `STD_E`, `STD_Q`, `STD_H`, `STD_3`, `std_n(n, nm)` (relative power per nm, 1 at 560 nm) and `std_n_vsf_rgb(n)` (colorimetric VSF RGB, green = 1); a test holds the table in `colour.md` to its three places.
- Not added: `ColourValue` gets no `tanhgamma2` methods (two more required methods would break implementors outside this crate), and the vestigial `spectral_image::Transfer` is left as it was.

## [0.11.4] - 2026-12-17

Format v11 still. One addition, bytes that 0.11.3 and earlier cannot read: such a reader refuses a value under any new marker ("Unknown signature algorithm: n", "Unknown verification key algorithm: n", "Unknown signing key algorithm: f"), cleanly and never as a misread.

### FN-DSA on Spirix arithmetic, a signature scheme of its own (the owner, 2026-12-17)

- **`VsfType::gn`** is its signature and **`VsfType::kvn`** its verification key; **`eggs::SCHEME_FN_DSA_512_SPIRIX`** (tag 3) is its place in a `gm` basket, with letter `n` in `algo_letter`, `key_type`, `scheme_of_key`, `scheme_of_letter` and `Egg::to_vsf_type` / `from_vsf_type`. The inspector names it "FN-DSA-512 on Spirix".
- **Why it is not `gf`.** The verifier is Falcon's and so are the sizes (666-byte signature, 897-byte key at degree 512), but the signer computes in Spirix where Falcon's computes in IEEE binary64. Given the same key, message and nonce the two round differently about once in several thousand signatures, and two different signatures over one nonce give away a short vector of the secret lattice. A scheme of its own keeps the keys apart: a `kvn` key is never a `kvf` key.
- **Size cannot tell them apart,** so the letter alone does. `kn` stays NTRU; the verification key is under `kv`, as Falcon's is `kvf` because `kf` is FrodoKEM.
- **Signing keys `kgf`, `kgn` and `kgs`** (the owner, 2026-12-17: "carve out the secrets in case we ever need to serialize them"): the Falcon, FN-DSA on Spirix and SPHINCS+ / SLH-DSA private keys, beside `kge` in the `kg` family, each as its scheme encodes it. Secrets, for a keys directory or an encrypted section and never the open wire; the inspector prints none of their bytes. `kgf` and `kgn` share sizes and encoding, so the letter alone tells them apart, and a reader must never load one as the other.
- **Breaking for a patch release:** `VsfType` is not `#[non_exhaustive]`, so an exhaustive `match` on it needs the five new arms.
- `types::since` lists all five at 11; `tests/since.rs` pins a sample of each in `tests/fixtures/since.txt`.

### Spirix 0.3

- The optional `spirix` dependency moves from 0.2 to 0.3. Spirix 0.3.0 adds the constant-time types `CtScalar` and `CtCircle` and changes nothing VSF uses; no VSF code changed for it. (With the sibling checkout at 0.3.0, the `spirix` feature did not resolve against a 0.2 requirement.)

## [0.11.3] - 2026-12-15

Format v11 still. Every byte a vsf writer has ever produced reads as it did. One addition below is bytes that 0.11.2 and earlier cannot read: such a reader verifies the file, reads its other sections and refuses the section that holds a wide Spirix value ("Unsupported Spirix Scalar type"), cleanly and never as a misread. No version bump for it, on the owner's ruling (2026-12-15: "No version bump, I have a couple things coming in this go and nobody's using it yet so no reason").

### Spirix fractions past 128 bits

- **`VsfType::s_wide(WideScalar)` and `VsfType::c_wide(WideCircle)`** carry a Spirix Scalar or Circle whose fraction is wider than `i128`. On the wire: `s` or `c`, a fraction marker `8`…`Z` (the fraction is `1 << marker` bits, base 36, so `8` is 256 bits and `C` is 4096), an exponent marker `4`…`7`, the fraction big-endian (two for a Circle, real then imaginary), then the exponent. The primitive pairs `s33`…`s77` and `c33`…`c77` are unchanged.
- **Narrowed at write, never in memory.** A value is written at the narrowest rung of 256 bits or more whose dropped low half is all zero, and read back at the width asked for. Infinity (all ones) is never narrowed and widens with ones.
- **Needs no `spirix` feature** to hold, write, read or inspect (`WideScalar::new(&[u64], WideExponent)`). With the feature, `From<&Scalar<Int<L>, E>>` and `TryFrom<&WideScalar>` convert to and from the Spirix 0.2 types for every rung `F8`…`FC` and exponent `E4`…`E7`, and `Display` prints through them.
- **Breaking for a patch release:** `VsfType` is not `#[non_exhaustive]`, so an exhaustive `match` on it needs the two new arms; and the optional `spirix` dependency moves from 0.1 to 0.2 (Spirix 0.2's sums floor at every exponent gap and its `Integer` trait is its own; see its CHANGELOG).
- `types::since` lists both at 11; `tests/since.rs` pins six samples of them in `tests/fixtures/since.txt`. Tests: `tests/spirix_wide.rs` (8).

### vsf refuses stray bytes (the owner, 2026-12-09)

A section's grammar is exact: `[`, in the far form its name, `n` count and `b` length, then fields edge to edge, each `(` name `)` or `(` name `:` value {`,` value} `)`, then `]`. The format defines no padding, alignment or whitespace inside a section, and no writer ever produced any: `VsfField::flatten` and the schema's `FieldValue::flatten` end at their `)`, and `VsfSection::encode`, `encode_far`, the tail forms, `encode_nested` and `SectionBuilder::encode` join fields with nothing between and close with `]`. Readers stepped over such bytes all the same, so two different byte strings read as one section. They are refused now, with an error that names the offset and the byte (`stray byte G#20 at 201`).

- **Inside a section**, a byte at a field boundary that is neither a field's `(` nor the closing `]` is an error in `VsfSection::parse` (and so `VsfHeader::sections`, `primary_section`, `Document::section`), in the lazy walk (`container::skip::skip_section`, `Document::fields` on both its paths), in `SectionBuilder::parse` and `parse_strict`, and in `Keypair::load_from_vsf`. Before, each stepped over it a byte at a time. Nested sections were already exact.
- **`SectionBuilder::parse` and `parse_strict`** no longer step over ASCII whitespace between fields, after a field's name or after a value. The forgiving `parse` forgives unknown field NAMES, as it always did, never malformed bytes.
- **After the `]`** of a slice that is exactly one section: `SectionBuilder::parse` and `parse_strict`, `Document::section` and `Document::fields` (an entry's `b` is its body's length to the byte in every writer) and the new `container::skip::skip_section_exact` refuse the rest. `VsfSection::parse` and `skip_section` take a pointer into a larger buffer and stop just past the `]`, as before.
- **The far form's hints** are held to their types in the lazy walk (`section_open`): `n` then `b`, as `VsfSection::parse` already required. `Keypair::load_from_vsf` reads them as values where it stepped over their bytes.
- **`inspect_section`** prints a stray byte where it is and stops there, as it does at a field that does not parse.
- A verified read's error for a stray byte writes the byte as `G#20`, not `0x20`.
- Not changed: bytes of a file outside every section. Those are meaningful and writers produce them (unboxed blobs, generation headers and their trailers, the tail a torn append leaves, which `Document` reports), and the file hash covers them.
- Tests: `tests/stray_bytes.rs` (6, and 2 more with `inspect` and `crypto`): for each reader, what a writer wrote still reads, and one stray byte before the first field, between fields, after the last field and after the `]` is refused, in the near form, the far form and at every level of nesting.

### vsf refuses stray commas (the owner, 2026-12-09: "Refuse stray commas. hate those things.")

A field's grammar is exact too: `(` name `)` or `(` name `:` value {`,` value} `)`. A comma stands only between two values, and a `:` only before a first value. Every writer puts them so: `VsfField::flatten` and the schema's `FieldValue::flatten` write the `:` only when there is a value and a `,` only before each value after the first; `encode_nested` writes the same (a section that is a later value opens as `,[`); the far form's tail fields are `(` name `:` one value `)`; and the header's table of contents (`VsfHeader::encode`) writes `(name:[h,][g,][k,]o,b,n)`, each comma after a value and before the next. No writer emits anything else, so nothing a vsf writer produced is refused. Readers took more: a leading comma, a doubled one, a trailing one, and in places two values with no comma between or a `:` with no value. Each is an error now, naming the offset (`field 'pair': doubled comma at 37`; a missing comma reads `stray byte G#75 at 40 after a value`).

- **`VsfField::parse`** (and so `VsfSection::parse`, `VsfHeader::decode` for the table of contents, `Document::section`, the image and spectral readers, the clip reader, `inspect_section`) stepped over one comma before any value, leading or trailing, and took `(name:)`. Two values with no comma between were read as two values.
- **`container::skip::skip_field`** (and so `skip_section`, `skip_section_exact`, `Document::fields`) and the windowed walk of a large section stepped over any run of commas anywhere among the values, and took values with none.
- **`SectionBuilder::parse` and `parse_strict`** and the nested-section reader were already exact; their errors for a leading, doubled or trailing comma now say which it is and where, in place of the value parser's "invalid type marker".
- **A verified read** (`read_verified`) refuses a stray or missing comma in every structured body, read or not, as it refuses a stray byte, and now walks nested sections itself (`container::skip::check_fields`, punctuation only, depth one counter): before, a stray byte or comma inside a nested section ended its walk of that body without an error and was left to the section's reader.
- **The header's fields** in the provenance hash's walk and the section-signature lookup (`verification.rs`) are held to the same grammar; they took any commas and a field with no `)`.
- **`Keypair::load_from_vsf`** reads its fields with `VsfField::parse`: it took a field with no closing `)`, and refused a field of several values only by accident. A field's first value is the key.
- Tests: `tests/stray_bytes.rs` (4 more, and 2 more with `inspect` and `crypto`): for each reader a field of several values still reads, and a leading, a doubled, a trailing and a missing comma are each refused with the offset named, at the top level, inside a nested section, inside the section nested in that, between two sections that are one field's values, and in a header field.

## [0.11.2] - 2026-12-09

Format v11 still. Both additions below are bytes that 0.11.0 and 0.11.1 cannot read: a 0.11.1 reader verifies such a file, reads its other sections and refuses the section that holds one ("Invalid type marker", "Invalid float size marker"), cleanly and never as a misread. The owner's ruling on the number (2026-12-09): "VSF is young. 11 has been out for a day or two. the chances of breaking shit is almost zero. Leave the version at 11". So their `since` is 11.

### The derive refuses a present field of the wrong type (the owner, 2026-12-09: "Should we send an error for plain malformed? Pretty sure I forgot that")

- `from_section` answered None for an `Option<T>` field that was present with another type, and a shorter list for a `Vec<T>` with such an element. Both are an `Err` naming the field now. Absent is still None and empty.

### Nested sections (the owner, 2026-12-09: "VSF nested sections should be valid so add it to vsf!")

- **A section is a value.** `(name:[(field:value)…])`: where a value goes, `[` fields `]` is a section named by the field that holds it (new variant `VsfType::section(NestedSection)`). A field may be repeated or hold several (`(slot:[…],[…])`); an empty one is written, as `[]`. A nested section has no table-of-contents entry and no name, count or length of its own. The grammar did not admit this before: `[` was not a value marker, and every section was a top-level body with a TOC entry (the `(name o b n)` "branch" in `file_format.rs`'s header comment was never built).
- **Writing.** `VsfSection::add_nested_section(section)` (and `add_nested_section_as(name, section)`, `.nested(section)`); `VsfSection::encode_nested`. Reading: `nested_sections(name)`, `nested_section(name)`, `VsfType::as_section`. `VsfSection::parse`, `VsfField::parse`, the lazy walk (`container::skip`, `Document::fields`) and `VsfHeader::sections` read them wherever a value is read.
- **Schemas.** `SectionSchema::nested(schema)` declares a nested kind (`TypeConstraint::Section`): zero or more, each validated against its own schema, which may declare kinds of its own. `SectionBuilder::add_nested(builder)`, `add_nested_section(section)`, `get_nested(name)`, `to_section()`; `SectionSchema::check(section, strict)` and `prune`. `parse_strict` refuses an undeclared nested kind, or an unknown field inside a declared one, at every level; `parse` drops them, as it drops unknown fields. A required field of a nested section is checked when the nested section is read or added.
- **Hostile input.** Depth is bounded only by the input's length, and nothing recurses over the data: the reader keeps its open sections on a heap stack (one entry a `[`), and `NestedSection`'s `Clone`, `==`, `Debug` (one level) and `Drop`, the writer, `byte_len`, `since` and the inspector all run over `VsfSection::walk`, a flat iterator of `SectionEvent`s. Schema validation descends by the schema's depth, never the data's. Inside a nested section the grammar is exact (no stray bytes, no missing commas).
- **Hashes unchanged.** A nested section's bytes are inside its parent's, so the file hash, the provenance hash, a section's content hash and every signature cover them with no new rule.
- **`vsfinfo`** prints nested sections indented two spaces a level; past A#64 levels the indent stops growing and each line carries its depth.
- **`#[derive(Vsf)]`** (the owner, 2026-12-09: "Def keep derive"): a field whose type is another derived struct is one nested section named by the field, `Option<T>` an optional one, `Vec<T>` a repeated one in order; plain `Vec<T>` stays repeated single-value fields. A present nested section that does not decode is an `Err` naming the path. New `from_section_strict` refuses undeclared fields and nested kinds at every level, the rule `parse_strict` has. The generated code calls this release's `VsfSection` API, so the two crates still go out together at one version.
- Tests: `tests/nested_sections.rs` (13), three more in `tests/derive_codec.rs`, a `section` line in `tests/fixtures/since.txt`.

### `f4` and `f7`: 16-bit and 128-bit IEEE floats (the owner, 2026-12-09)

- `VsfType::f4(F16)` and `f7(F128)`, with tensors `t_f4`, `t_f7`, `q_f4`, `q_f7`. Wire: `f`, the digit, then 2 or 16 bytes, most significant first, as `f5` and `f6` are written.
- **Carried as bits.** Stable Rust has no `f16` or `f128`, so `vsf::F16` holds a `u16` and `vsf::F128` a `u128` (`src/types/floats.rs`, no new dependency). A file round trip keeps every bit, a NaN's payload included. Widening is exact (`F16::to_f32`, `to_f64`, `F128::from_f32`, `from_f64`); narrowing rounds to nearest, ties to even (`F16::from_f32`, `from_f64`, `F128::to_f64`, `to_f32`), and the `try_` forms answer `None` in place of rounding. `==` is IEEE equality. No arithmetic.
- `TypeConstraint::AnyFloat` (and `AnyNumeric`, the tensor constraints) take them; `f32`/`f64` read an `f4` always and an `f7` only when it is exactly that number; `F16` and `F128` implement `IntoVsfType`/`FromVsfType`; the inspector prints them. Renderable objects' `Num` and `Nums` do not take them.
- Tests: `tests/float_widths.rs` (6), eight in `src/types/floats.rs` (the one conversion routine is checked against the compiler's own `f64 as f32` and `f32 as f64`), nine lines in `tests/fixtures/since.txt`.

## [0.11.1] - 2026-12-08 · format v11, the same wire bytes

### The std `x` codec links no codebook (2026-12-08)

The owner, 2026-12-08, on Mahere's ferros image (half of it the codebook) and every std app carrying its own copy: "try first". `text_encoding` now encodes and decodes thru `x_text::full`, and `text-encode` turns `x-full` on, so no build links `huffman_codes.bin` (8.9 MB) and the first decode builds nothing (it sorted 1.1 million entries into 4.4 MB). The wire bytes are the codebook's, as before: build.rs still checks its BLAKE3 and generates every table from it.

- **Speed:** `full` gains three first looks, generated by build.rs: every 12-bit decode window's code of 12 bits or fewer (16 KB), the codes of U+0000 to U+07FF at their own index (8 KB), and the pinned codes longer than 12 bits as contiguous keys (3 KB). Measured on the development box, ns per character, std before and after: English encode 20.2 and 15.7, decode 5.4 and 4.9; Latin with punctuation encode 25.7 and 21.2, decode 9.0 and 9.8; Devanagari, CJK, Hangul and emoji encode 32.9 and 33.7, decode 14.8 and 15.2. Without the first looks `full` decoded 4 to 8 times slower.
- **Size:** the `full` tables are 35 KB in all.
- **Tests:** `text_encoding` `every_code_both_ways` checks every scalar value's code both ways against the codebook, read in the test alone; `tests/x_variants.rs` passes, and it was run against the old std path, with the first looks in place, before the switch.

### The `handle` feature is gone (2026-12-08)

The owner, 2026-12-08: "Yeah, no handle in VSF, should have that type tho". `vsf::handle` re-exported ihi's handle functions thru an optional dependency on ihi 0.0.47, which hashes on the 0.6 lane's table, so it disagreed with ihi 0.0.49 and everything built on it for a handle holding a character whose codeword moved in v11. The module, the feature and the dependency are removed; the handle proof type `hP` stays. A crate that enabled `handle` calls ihi directly (`handle_to_proof`, `proof_to_filename`), as toka does since 0.0.3, its only known user. No wire change.

## [0.11.0] - 2026-12-08 · format v11

### `krx`, an X25519 private key; `ksb`, a BLAKE3-derived shared secret (2026-11-24)

For Lumis's accessory protocol (owner, 2026-11-24: "Looks good. add whatever you need to VSF to support the new types."): the Spin mount keeps its static X25519 key and, for each paired phone, a pairing secret in its own flash as a VSF file. Part of 0.11.0 before it is published; `since` 11 for both.

- **`kr`, key-agreement private keys:** `kr` + the algorithm's letter, the private half that agrees a `ks` with the matching public key, beside `kg` (signing) and `kv` (verifying). `krx` is the X25519 private key (32 bytes); with a `kx` it makes a `ksx`. `TypeConstraint::X25519PrivateKey` takes 32 bytes.
- **`ksb`:** a shared secret derived with BLAKE3 (`derive_key`) over other secrets, such as a hybrid pairing's X25519 and ML-KEM secrets and its transcript hash (32 bytes). `TypeConstraint::DerivedSecret` takes 32 bytes.
- Both are secrets, like `kge`: they belong in a keys file or an encrypted section, never on the open wire, and the inspector never prints their bytes.
- **Tests** (`tests/agreement_secrets.rs`): round trips, constraints, an unknown `kr` letter refused, never shown; `since` samples for both. The library builds with no default features for `riscv32imc-unknown-none-elf`.

### Packed clips: stacked exposures as frames of exact sums (2026-11-23)

For Lumis's CLIP (the owner, 2026-11-23): every completed exposure is a frame of one clip, and stacked exposures (a time-lapse, Average, Difference, Motion) need frames of exact sums wider than the band code's 10 bits. Part of 0.11.0 before it is published; no wire type change. The tables are in `idt/image.md`, "A RAW clip".

- **A clip's codec** (`clip.b0` `codec`): `cfa_band` as before, or `packed`: each frame's samples a bit-packed `p [height, width]` at the bits that frame needs, with `exposures` (how many it sums) and its own `black` and `white`. A `packed` clip whose `clip.b0` says `motion` carries a second plane in every frame, `motion`, after the samples, with `motion_black` and `motion_white`. A `packed` frame's `hash` is BLAKE3 of its samples' packed bytes, then its motion plane's. `index.b0` gains `exposures`, absent when every frame is a single exposure.
- **API** (breaking, unpublished): `ClipSpec`'s `mosaic` and `band_rows` move into `codec: ClipCodec` (`CfaBand { mosaic, band_rows }` or `Packed { motion }`). `Writer::packed_frame(meta, &Sum, samples, motion)` returns the pieces around the planes' packed bytes, which the recorder writes itself. `Sum { exposures, levels, motion }`, `Levels { black, white }`, `packed_hash`. `Reader::frame` returns `Frame { meta, samples: FrameSamples::Bands { bands, payload } | FrameSamples::Packed { sum, samples, motion } }`. `Reader::packed(k)`, `Reader::frame_planes(k)` (the sensor plane and a motion plane of role `motion`, at the frame's own width and levels). `FrameEntry::exposures`. `VsfSection::encode_far_with_packed_tails`: a section's far form around trailing `p` fields whose packed bytes the caller writes.
- **Fix:** a closed clip under 2^16 bytes opened its latest generation as generation 0 (the first read held the whole clip), so it read as cut short. Generation 0 is now the first of the chain.
- **Tests** (`tests/visual_clip.rs`): `encode_far_with_packed_tails` against `encode_far`; packed clips with and without motion, closed, cut short inside a motion plane, damaged, repaired, checked by headers then tail, each frame at its own width (past 32 bits), bit exact; the writer refuses a plane or levels its clip does not hold.

### Format v11: `ht`, a thing; one Rust type per 32-byte `h` marker (2026-11-20)

Part of 0.11.0 before it is published (crates.io's newest is 0.10.2), so no version change.

- **`ht`** names a thing: what stays the same while its content changes, such as a kist across updates, a contact across avatar changes, a hold item across edits (owner, 2026-11-20). 32 bytes, derived from what makes the thing itself (a developer key and an option, a person's identity) or minted once; each kind derives under its own context so kinds never collide. It sits beside `hp`, one version's content, and `hi`, a kind: a reference is (`hi` kind, `ht` thing), optionally with the current content as `hp`. In the hash family for the same reason as `hi`. `TypeConstraint::Thing` takes 32 bytes; `since` 11.
- **`vsf::types::hashes`:** `Hp`, `Hb`, `Hi`, `Ht`, `HP`, `HI`, `HV`, each `#[repr(transparent)]` over `[u8; 32]`, Copy, Eq, Ord, Hash, Debug (marker then hex). Each converts only to and from its own `VsfType` variant (`from_vsf`, `TryFrom<&VsfType>`, `From<_> for VsfType`, `FromVsfType`, `IntoVsfType`): an `hb` read as an `Hp` is refused with `WrongHash::Marker`, a width other than 32 with `WrongHash::Length`. The markers whose width varies (`hs`, `hm`, `hg`, `hc`, `hk`, `hR`) have no type. An identity is never a bare `[u8; 32]`.
- `crypto_algorithms::HASH_SHA512` keeps its id `t`: that table names algorithms for `CalibrationHash`, which writes SHA-512 as `hs`, never as a wire marker; `ht` on the wire is always a thing.

### RAW clips: `vsf::visual::clip`, `vsf::visual::cfa_band`, `v('c')` (2026-11-19)

RAW video for ferros's Lumis (the owner, 2026-11-19: "VSF video, yes", lossless). Part of 0.11.0 before it is published (crates.io's newest is 0.10.2); no wire type changes and no format version: a new `v` code (length-prefixed, so an older reader carries it as an opaque blob) and new section and field names. The normative tables are `idt/image.md`, "A RAW clip".

- **`v('c')`, the CFA band code** (`visual::cfa_band`, format 0): a mosaic of 10-bit samples, lossless, in bands of rows coded alone, each band two bit streams. Per-colour-plane prediction (Left, or per block of 32 the cheaper of a four-neighbour mean and LOCO-I's median), wrap and zigzag, block Rice with k by `clz`. The module documentation is the complete bitstream specification. Encoder and decoder, no_std, no alloc; the decoder reads a corrupt stream as wrong samples, never outside its slices. ferros's `ferros_rawcodec` (the device's coder, with NEON) writes the same bytes.
- **A clip** (`visual::clip`): generation 0 (`visual`, `track.b0` with `rate_num`, `rate_den`, `period_ns`; `capture`, `characterization`, `clip.b0` with the frames' plane, `codec`, `codec_format`, `mosaic`, `band_rows`), then far-form `frame` sections back to back as they are recorded (each with `index`, `at`, `exposure_s`, `gain`, `focus`, `prev`, `bands`, `hash`, then `samples` as `v('c')`), then a closing generation adding `index.b0`. A clip cut short reads up to its last whole frame by the `prev` chain and each frame's `hash`; `Reader::repair` closes it. API: `ClipSpec::head`, `Writer::{new, frame, close}` (the frame's bytes before and after its samples, so a recorder writes the samples from its own buffers), `band_digest`, `frame_hash`, `Reader::{open, frames, frame, decode, frame_plane, recovered, repair}`, `decode_frame`.
- **`VsfSection::encode_far_with_tail`**: a section's far form around a last `v` field whose payload the caller writes itself; head, payload and tail are exactly `encode_far`'s bytes.
- **`container::Appender::build_at`**: a generation appended at a given offset past bytes the document does not list (a clip's frames); `build` is `build_at` the source's end.
- **Tests** (`tests/visual_clip.rs`): a closed clip by its index, bit exact; cut short after its frames and inside a frame, recovered and repaired; a damaged frame ends it; a new clip over an older one's blocks stops at its own frames; `encode_far_with_tail` against `encode_far`; a real 4080 x 3072 frame of the Pixel 8 Pro's main camera round trip.

### Plane role `phase` (2026-11-17)

A camera's phase-detect samples get a plane role of their own: raw counts in the sensor's own order, each pupil half (each phase) a plane of its own beside the capture plane it was read with, lossless only like `sensor` (an AV1 `phase` plane is refused on write). For Lumis on ferros, whose main sensor sends its phase-detect rows beside every frame; the owner wants them kept as data for a focus map and lens rendering. Closed vocabulary, so a reader from before this fails loud on a file that carries one. Where each phase's pixels sit on the array is not described yet; fields for it follow once a sensor's layout is decoded.

### AV1 planes: `vsf::visual::av1`, features `av1-encode`, `av1-decode` and `av1` (2026-11-15)

Part of 0.11.0 before it is published (crates.io's newest is 0.10.2); no format change, since a plane's samples could already be `v('a')` and `a` was already VSF's AV1 code. The owner, 2026-11-15: "8 bit VSF can be uncompressed but it typically should be av1d since that's kinda the point of the 8 bit. HDR plus compressed so think half a meg for a still, rather than twenty megs."

- **The stream.** One key frame of exactly the plane's width, height and depth (8 or 10 bits, AV1's main profile). Three planar channels travel as VSF YCbCr 4:2:0, the transform Photon's avatars and `vsfimg` already write and `vsf::image` reads (Y = (R + 2G + B) / 4, Cb = (B - Y) / 2 + 1/2, Cr = (R - Y) / 2 + 1/2 on codes over the top code); one channel travels as monochrome. Everything else a reader needs is on the plane: `encoding` and `primaries` say what the codes mean (an 8-bit `g2t` plane in VSF RGB is Lumis's VSF 8B). The stream's colour description is unspecified and its range full.
- **API.** `visual::CODEC_AV1` (`b'a'`), `visual::codec_name`, `visual::Av1Settings` (`quantizer`, `speed`, `tiles`, `threads`; `STILL` for camera stills, `AVATAR` Photon's q32 speed 6). With `av1-encode`: `av1::encode(&[u16], channels, width, height, depth, &settings)`, `av1::encode_u8(&[u8], channels, width, height, &settings)`, `Plane::encoded_av1(track, seq, width, height, primaries, encoding, &[u8], &settings)`, `Plane::wrap_av1(&settings)`. With `av1-decode`: `av1::decode(stream, channels, width, height, depth) -> Vec<u16>` (planar codes), and `Plane::packed_samples()` decodes an AV1 plane, so `linear_samples`, `vsf_linear_samples` and `Visual::to_spectral_image` read one unchanged.
- **Without `av1-decode`**, `Plane::packed_samples` (and every reader of samples) answers "plane ... is wrapped under av1 (codec 'a'): this vsf was built without the av1-decode feature"; other codes are named too.
- **Lossless roles stay lossless.** A writer refuses AV1 on a `sensor`, `dark`, `flat`, `bias` or `mask` plane (idt/image.md).
- **Features.** `av1-decode` (rav1d, 8 and 10 bits), `av1-encode` (rav1e, pure Rust), `av1` (both; apart because rav1d 1.1.0 needs a nightly compiler on 32-bit arm, Android's armeabi-v7a, where rav1e builds on stable), `av1-threads` (rav1e's tiles on the rayon pool), `av1-asm` (rav1e's assembly; rav1d's own does not build for Android from the published 1.1.0, and decoding a 12 MP still takes 0.1 s without it). All off by default; no_std builds are unaffected. rav1e and rav1d are optimised in vsf's own dev and test builds.
- **Tests** (`tests/visual_av1.rs`): odd-sided ramps, a real-looking g2t still (size and error at both settings), a 10-bit monochrome plane, a VSF 8B visual written and read back thru the linear readers, a stream of the wrong geometry refused, a sensor plane refused, and the clean error without the feature.

### Format v11: `hi`, an idea (2026-11-10)

- **`hi`** names a meaning: 32 bytes of keyed BLAKE3 over the locale of its first phrasing and that phrasing as `x` (owner, 2026-11-10: "The VSF literally needs an idea type"). Phrasings in any language attach to the idea later and never change its name; an `hi` is a reference to meaning, never the words. In the hash family (`h` then a subtype, as `hp` names content) since every letter after `x` is EWE's, kept for integers wider than 128 bits. `TypeConstraint::Idea` takes 32 bytes; `since` 11.

### Format v11: the `x` codebook reissued in a fixed order (2026-11-10)

Part of v11, done before v11 was published (crates.io's newest is 0.10.2; owner, 2026-11-10: "when v11 hasn't even shipped"). The floor stays at 9.

- **What changed.** `huffman_codes.bin` (BLAKE3 `51b6e8eb748c56c4991ce8fe556422ec95f2bcfff78927a7778b1a892d5806f9`, was `523769a9…6dad0e`) keeps the v11 tree codeword for codeword: every code keeps its length and the set of 23- and 24-bit codewords is the same. Only which rare codepoint holds which long codeword changed. Until v11 that was the order a std `HashMap` iterated the corpus in when `frequencies.bin` was written (the original build replayed over it reproduces every code), a random permutation; now every codepoint not pinned, ascending, holds the remaining codewords in code order (the 23-bit ones, which all sort below the 24-bit ones, go to the lowest codepoints, up to U+1A3E8).
- **What did not.** Every code of 20 bits or fewer (712 characters: printable ASCII but `^`, newline, common Latin-1 and Latin Extended-A, the Russian and Ukrainian alphabets, the commonest Arabic, Devanagari, Thai, kana, CJK, Hangul, eight emoji) and every ASCII character (so `^`, tab, carriage return and the other controls too) keeps its code byte for byte: English text and every ASCII handle encode exactly as before, and their ihi hashes with them. `tests/codebook.rs` pins digests of the v11 codebook's pinned entries and codeword set and checks the v11 file against them.
- **Only rare characters' bytes change.** An `x` written before the reissue holding any other character decodes to other characters now; there is no reader for the old order (owner, 2026-11-10: "Right now only english is in use", garbled rare history accepted). A value's `y` follows its characters: pinned characters only, `y9` as before; anything else, `y11`, so a published v10 reader refuses it instead of misreading it (`types::since`, a sample in `tests/since.rs`).
- **Why.** The fixed order makes a complete decoder small: the n-th free codepoint holds the n-th free codeword, so both directions are a count of pinned entries plus arithmetic in a run of equal-length codewords. `x-full` (no_std) went from 3.25 MB to 7.3 KB of tables.
- **The generator.** `tools/codebook/` writes the codebook from `src/shape.rs` (the tree as 335 runs of equal length, and the 745 pinned entries, extracted once from the v11 file): no hash map, no heap, no tie broken by insertion order. Its test generates twice, compares, and checks the result is the vendored file. build.rs checks every codebook against the documented order. `frequencies.bin` stays pinned as the record of the corpus the tree came from; nothing reads it.

### Format v11

`VSF_VERSION` is 11 and the crate 0.11.0 (vsf-derive with it). The floor stays at 9: no byte of a v9 or v10 type changes except the renderable objects, which had no writer in use, and the strided circle tensors, which no reader could read (below). A file holding a v11 type writes `y11`, so a v10 reader refuses it by name.

### Changed

- **`a` and `d` hold `vsf::Ascii`, not `String` (2026-11-09).** `Ascii` cannot hold a byte past 127: runtime text goes through `Ascii::new` (an error naming the first character that is not ASCII), a literal through `Ascii::lit` (a `const fn`: a non-ASCII literal in a `const` fails the build), the program's own identifiers where a writer has no error to return through `Ascii::checked`, and section and field names through `Ascii::name` at encode (both panic, naming the value). Until now the writer took any `String` and wrote its UTF-8 bytes while the reader refused a byte past 127 and the whole section with it: a fgtw.org error detail with an em dash was written fine and read by no client, which took the refusal for acceptance. `AsciiText::new` returns a `Result`; `container::Appender::new` takes two `Ascii`; `#[vsf(ascii)]` String fields encode through `Ascii::checked`. Wire bytes are unchanged. When `core::ascii::Char` is stable the inside can become `[ascii::Char]`.

### Added

- **`x` text without std: `vsf::x_text`, features `x-compact`, `x-latin`, `x-lang16`, `x-full` (2026-11-10).** With one on and std's `text`/`text-encode` off, `VsfType::x` flattens and parses in a no_std build (ferros payloads on aarch64-unknown-none). Every variant writes the std encoder's bytes and NFC count for what it holds, refuses anything else with `x_text::Unsupported` naming the character, and decodes the std bytes of what it holds while refusing a stream with a code it lacks (a partial decoder cannot step over an unknown code). Tables are generated by build.rs from `huffman_codes.bin` after its pinned hash is checked. `x-compact` holds the 712 codes of 20 bits or fewer in 6.5 KB with no normalization tables (its characters are all NFC_Quick_Check=Yes, so NFC there is a stable sort of three marks); `x-latin` (1,835 characters, 13.0 KB) and `x-lang16` (2,164, 14.8 KB: every script of ferros's sixteen languages) normalize with unicode-normalization (about 120 KB linked); `x-full` holds every scalar value in 7.3 KB on the reissued codebook (below; on the old order it needed 3.25 MB). `tests/x_variants.rs` compares every variant with the std path over every scalar value alone, each variant's whole range, all 712² compact pairs, sixteen-language and mixed corpora and decomposed input; run without `text-encode` it checks the `VsfType::x` wiring.
- **`nw`, a WiFi network's name (v11).** `n w`, one length byte (0 to 32), then the octets: an IEEE 802.11 SSID element without its element ID, bit for bit as the radio carries it, no encoding assumed (an SSID is octets, often UTF-8 and sometimes not). It holds a `vsf::Ssid`, which only `Ssid::new` makes, so more than 32 octets cannot be held; a reader refuses a length past 32. inspect shows it as text when it is printable UTF-8, else hex.
- **`kge`, an Ed25519 signing seed (v11, 2026-11-10).** `k g e`, the length, then the 32-byte seed (RFC 8032's private key) that makes `ge`: the second of the `kg` family after `kgr`. A secret, for a keys directory or an encrypted section, never the open wire; inspect shows only that it is there and its size. For keys kept as VSF rather than raw files (owner, 2026-11-10: a developer key for the owner's kists, and the ferros project key). The Falcon-512 and SPHINCS+ halves of such a key are derived from the seed (fgtw `SigningBundle`), so one `kge` holds every scheme. `TypeConstraint::Ed25519SigningKey` checks it.
- **`vsf::raster`, a reference rasterizer for renderable objects** (feature `raster`, no dependencies beyond libm, no_std). A scene in, premultiplied linear VSF RGB out: boxes with squircle corners, ellipses, sectors, rings and ring segments, paths (lines, quadratic and cubic Béziers, elliptical arcs) under nonzero or even-odd, polylines, NURBS, nodes with frames and masks, solid and gradient paint, strokes with joins and caps. Curves are flattened within ⅛ px with area-preserving vertices (an inscribed polygon would shrink every shape), and filled with exact horizontal coverage on 16 sub-scanlines a pixel. Text, widgets, images and surfaces are not drawn and are named in `Rendered::skipped`. `Image::planar_u16` gives the drawn light as opsin ingests it, nothing added where nothing was drawn.
- **Vector documents**: a scene lives in a `vector` section, field `scene`, one drawable object, normally a node whose `view` says what to show. `renderable::read_scene`, `scene_section`, `SCENE_SECTION`, `SCENE_FIELD`.
- **`wl`, a human language (v11).** `w l` then three big-endian u16, 8 bytes: the ISO 639-3 letters packed base 26 (a = 0 … z = 25, first letter most significant; `spa` = 12558), the ISO 15924 numeric script, the ISO 3166-1 numeric region, 0 for an absent script or region. A reader refuses a language past 17575 and a script or region past 999. `Language::new(*b"spa").with_script(215).with_region(724)`, `code()`, `packed()`, `script()`, `region()`; `VsfType::wl`; `TypeConstraint::Language`.
- **RSA keys, deprecated on arrival: `kvr` and `kgr` (v10).** Legacy, for verifiers that take nothing else: ferros's phone bootloader holds its owner's key in `avb_custom_key`, and AVB takes only RSA.
  - `kvr` is an RSA verification key: the modulus, big-endian, with e = 65537. It joins the `kv` family (`kv` + the letter of the signature it verifies, here the existing deprecated `gr`) and is accepted as a header key field.
  - `kgr` is an RSA signing key: its primes p ‖ q, big-endian, each half the length. It opens a new family, `kg` + the signature's letter: the private key that makes that signature. VSF had no private-key type at all; these are secrets, for a keys directory or an encrypted section, never the open wire.
  - The inspector names a `kg` key and its length and never prints its bytes (`tests/signing_keys.rs`).
  - Both are marked 10 in `since.rs`, so a file holding one writes `y10`, although they arrived after 0.10.2 shipped: a 0.10.0–0.10.2 reader refuses such a file with an unknown-key error rather than misreading it. That exception was chosen over spending a format version on two legacy keys. Their samples are pinned in `tests/fixtures/since.txt` (two lines added, no other bytes moved).
- **A file's `y` is computed from what it holds.** `y` is the oldest reader that reads the file correctly; until now every writer wrote the build constant `VSF_BACKWARD_COMPAT`. `src/types/since.rs` gives every `VsfType` the version its current bytes and meaning arrived in (one line per type, an exhaustive match, so a new variant without one does not compile), plus `HEADER_SINCE` for the header and section framing. `VsfBuilder` and `Appender` write the latest of those across the file; a generation never goes below the previous one. Everything that exists today is marked 9 (tracking starts there: earlier eras changed bytes, and pre-v9 readers cannot read today's header), so every file still writes `y9`, byte for byte as before. New API: `VsfType::since` / `own_since` (nested values in renderable objects included), `VsfField::since`, `VsfSection::since`, `VsfBuilder::floor` / `requires`, `Appender::floor` / `requires`, `types::{Since, HEADER_SINCE, SINCE_TABLE}`. `requires(v)` is for what a writer sees only as bytes: pass `section.since().version` for a section you encrypt. `.version(z, y)` still sets `y`, but as a minimum: a lower request is raised to what the values need.
- **`tests/since.rs`**: one sample of every type and wire form (393 across the default, `spirix` and `text-encode` builds), its bytes pinned in `tests/fixtures/since.txt` beside its version. A byte change fails the test, and `VSF_BLESS=1` refuses it unless that type's version rose. A compile-time assertion keeps every version at or below `VSF_VERSION`. Changes of meaning in unchanged bytes (as with the dymaxion re-orientation) cannot be detected this way and are raised by hand.
- **vsfinfo** names what sets the floor on the `y` line (`y3⦉9⦊ backward compat set by header`), says when `y` was declared above the contents (expected for encrypted sections), and flags a `y` below what the contents need. `verify` adds a `floor (y)` line, kept out of the verdict: a low `y` is a writer bug, not tampering. `inspect::contents_floor` computes it.

### Changed

- **The outermost frame's +y points down the display** (image-row order, as SVG and fluor draw), so a positive angle turns clockwise on screen unless a node mirrors its frame. Until now the direction was the consumer's, and the same file could draw mirrored. No bytes change.
- **The renderable objects (`ro*`) are redesigned (v11, breaking).** They had no user, so nothing was kept for compatibility. The whole family is in `types::renderable`.
  - **Any numeric type.** Every number is a VSF value carrying its own marker: one number is a `Num` (`u3`–`u7`, `i3`–`i7`, `f5`, `f6`, Spirix `s33`–`s77`), several are a `Nums` tensor whose element type is chosen once for the slot (contiguous `t_*` of those types, or a bit-packed `p` of any width). Geometry can be Spirix F7E7 or a 1-bit grid.
  - **Frames, not a window.** Coordinates are in the containing node's units; a node (`ron`) maps its frame into its parent's by translate, rotation and scale (one number or one per axis), may declare `view` (the region it means to show), and may carry a mask. The fixed −1…+1 window is gone.
  - **Angles are turns** everywhere: rotations, arc starts and sweeps, text tilt, a conic gradient's start.
  - **Length-prefixed.** Each object is `r o letter`, its body's length in bits, then required values and tagged attributes (`tag` byte + one VSF value). A reader can step over an object whole; an unknown tag, a repeated one, a wrong shape or a wrong type is refused by name.
  - **The objects.** `rob` box: sharp, rounded, squircle or superellipse corners in fluor's curve ((r − u)/r)^n, one radius or one per corner and per axis, one exponent or one per axis. `roe` ellipse: circle, ellipse, pie sector, ring or ring segment (parametric angles). `rop` path: move, line, quadratic, cubic, elliptical arc (Canvas 2D `ellipse()` semantics) and close, verbs as a 3-bit `p` tensor, fill rule nonzero or even-odd. `rol` polyline or polygon. `ror` NURBS with weights. `ron` node, `roa` grid (a cell is any value), `rot` text, `rou` button, `roq` text input, `roi` image, `rof` surface, `rog` gradient (linear, radial, conic), `rok` stroke (join, cap, miter limit). Fill is a colour or a `rog`; a stroke is a `rok`.
  - **Retired:** `roc` (an `roe` with equal radii), `roo` (`rol`), `rox` (paths and NURBS), `rom` (a node's mask), `row` (a node's transform). The deprecated `Toka*`/`Node`/`NodeKind` structs and `types::toka_tree` are gone.
  - **No `spirix` feature needed.** The family builds everywhere, no_std included; Spirix is one number type among the others.
  - **Nesting** is bounded at 64 levels as before (VSF-08), now without a thread-local, and the reader's frames on the nesting path are kept small: 63 levels parse on a 512 KiB stack in a debug build, 128 KiB in release.
- **`TypeConstraint::AnyColour`** accepts colours only. It matched any value whose debug name began with `r`, renderable objects and the colour matrix `rm` included, and nothing at all without `errors-verbose`. `VsfType::is_colour()` is the test it uses.

### Fixed

- **`rt` and `rp` colours read back.** They were written big-endian, as all of VSF is, and read little-endian.
- **Spirix tensors read back.** The encoder writes a Spirix element type as `s`/`c`, F, E, then the shape; the reader took E from after the shape, as the first dimension, so no `t_s*`, `t_c*`, `q_s*` or `q_c*` value could be read. The reader now follows the encoder; the bytes are unchanged.
- **Circle tensors at F6E4** (`t_c64`, `q_c64`) went to the complex reader.
- **Strided circle tensors** (`q_c*`) wrote their element type as a scalar (`s`). They now write `c`; marked 11 in `since.rs`, since the bytes changed (no reader could read the old ones).
- **Renderable lists of 256 or more** (path commands, points, knots, stops) wrote a one-byte count that wrapped and corrupted the rest of the file. Counts are tensor shapes now.
- **`tests/since.rs` reads every sample back**, not only its bytes. That is how the Spirix tensor faults were found; the samples that still do not read back are listed in `NOT_YET_READ` (the hashes `hc` and `hk`, the address `wa`, and most colour types: `r`, `re`, `rx`, `rz`, `ri`, `ru`, `rs`, `rf`, `rh`, `rm`, `rd`, `rb`, `rw`, `rq` have no reader). The test fails when one starts reading back, so the list shrinks as each is fixed.

### Hostile input and verification: the security audit (2026-11-02 to 2026-11-08)

Bytes from outside are an error, never a panic, and a verified read accepts one byte form. Findings are named VSF-01 to VSF-15 as the audit numbered them.

- **Lengths and counts (VSF-01 to VSF-09, VSF-12).** Lengths are checked without wrapping, a wire count is bounded by the bytes left before anything is reserved, tensor shapes are multiplied checked, renderable nesting is bounded, the header's end is read and not indexed, container offsets and lengths are checked before a read reserves anything, and the AV1 image decoder runs a bounded send and drain loop with a frame size limit. A header with a second key, signature or rolling hash is refused.
- **Provenance (VSF-10).** The provenance hash zeroes only the signature slots the header holds, found by walking the header's structure. The earlier rule scanned the whole file, so body bytes that happened to parse as a signature were left out of the hash and files differing only there shared a provenance hash. No version change (the owner's decision): a file whose body tripped the old scan now carries a different hash than the one it stored. Readers try the header-only rule first and fall back to the retired whole-file rule on read only, so chains and records written before 2026-11-03 still verify; the fallback is marked `MIGRATION-EXPIRES: 2027-02-01` and is not to be deleted before that date. Writers never use the retired rule.
- **VSF-11.** The helper that wrote a section's key into its own header is gone.
- **`decrypt_ve` refuses a low-order ephemeral key (VSF-13, in part).** Such a key makes the X25519 shared secret all zeros whatever the recipient's secret. The rest of VSF-13 (a KDF binding both public keys) is not applied: the raw-secret format is on the wire between Photon and fgtw, and changing it needs a versioned format.
- **Ed25519 verifies strictly (VSF-14).** `verify_file_signature` and the header's eggs use `verify_strict`, which refuses a small-order key or R; under the identity key the plain check verified one signature for every message.
- **Verified reads are strict about structure (VSF-15).** `VsfHeader::decode_strict` (new) requires the closing `>` (`file_format::HEADER_UNCLOSED` names the error); `is_original`, `verify_file_hash`, `read_verified` and `verify_file_signature` use it. `read_verified`, after every integrity check, walks each structured body the table of contents names and refuses a stray byte at a field boundary. `VsfHeader::decode` and `VsfSection::parse` are unchanged. Every vsf writer already emits the `>` and puts fields edge to edge.
- **Tests:** `tests/hostile_input.rs`, `tests/verified_document.rs`.

### Also since 0.10.2

- **`v` encoding `m`** (`builders::ENCODING_H264`): an H.264 (MPEG-4 AVC) access unit, Annex B, one per value: a Photon beam's kept video track (2026-11-01).
- **`spectral_image::Transfer::Gamma2Tanh`** (`g2t`): a profile entry can say its samples carry gamma 2 with headroom (2026-10-26).
- **`sign_file` and `sign_file_with` build under `crypto-verify`**, not only `crypto`: Ed25519 signing needs no RNG, so a no_std build that verifies can sign its own envelopes (2026-10-26).
- **`ByteSource` for `File` on targets that are neither unix nor windows** (ferros, wasm): seek then `read_exact`, which moves the file's shared cursor (2026-10-27).
- **No whole-document copies or doublings on the write path (2026-11-08).** `VsfBuilder::build`, `VsfField::flatten`, `VsfSection::encode_at_offset` and `encode_far` and the schema builder fill one buffer of the exact length (a 24 MB plane had taken a 48 MB allocation at each level), and the hashes over a file with slots blanked hash it in place instead of copying it. Same bytes, same hashes.
- **`Document::fields` on a large section** (over 64 KiB, on a source with no in-memory slice) walks it thru a window and never reads its `p` and `v` payloads (2026-11-08; `tests/container_walk.rs`).
- **The embedded codebook is a `static`**, so a binary holds one copy of `huffman_codes.bin`, not one per crate and codegen unit that names it (2026-11-17).
- **vsfinfo shows every egg**: a `gm` slot lists each signature by scheme and size; verification checks the Ed25519 anchor and lists the post-quantum eggs as present (2026-11-10).
- **`visual`: text from outside is an error, not a panic (2026-11-09, breaking).** A camera's make, model, lens, a date, a profile name or a title that is not ASCII returns the error with the field named. `SpectralResponse::fields`, `Track`'s, `Capture`'s and `Foreign::fields` and `characterization_fields` return a `Result`.
- **5-6-5 colours are full range (2026-10-25).** Packing rounds to the top code (31/63/31) and unpacking divides by it; scaling by 32/64 had packed white as 32/64/32, spilling each channel into the next.
- **A linear plane naming fewer than three black or white levels** is refused as an error in `vsf_linear_samples` (it indexed past them); the schema registry and the decrypt fields are sorted or linear `Vec`s, no `BTreeMap` (2026-10-25, no wire change).

## [0.10.2] - 2026-10-25 · format v10

### Changed

- **The text codebook is read where it lies: no `HashMap` and no tree.** The codebook was loaded into a `HashMap<char, BitPattern>` (27 MB) and a pointer tree over all 1,112,064 codes (52 MB) the first time any text was encoded or decoded. Encoding now reads each code from the embedded codebook at its codepoint's own index; decoding keeps a 4,096-entry table for codes of 12 bits or fewer and the entries' order by code (4.5 MB). First use 87 ms, then 0.5 us a decode. Same bytes.

### Fixed

- **vsfinfo printed tensors as Rust debug dumps.** Only `t_u3` had a formatter, so every other `t_*` / `q_*` tensor and bit-packed `p` printed every element on one line (a 2048-value spectrum ran to 20,000 characters). Every element type now prints in notation, wire order, with values in aligned rows and the middle elided by `VSF_HEX_HEAD` / `VSF_HEX_TAIL`.

## [0.10.1] - 2026-10-20 · format v10, no code changes

### Changed

- **Licensing.** The code (this crate, `vsf-derive`, the tools) is under the Mozilla Public License 2.0, where it was the custom VSF License 0.0; the specification (`MEDIA-TYPE.md`, `colour.md`, `units.md`, `idt/`) is under CC BY 4.0; and the name is covered by the new `TRADEMARK.md`: "VSF" may describe this repository, any implementation that conforms to the specification, and any product that reads or writes conforming files, but not a format that departs from it. Both manifests say `license = "MPL-2.0"`. Versions already published (up to 0.10.0) carry the licence they were published with.
- **README rewritten** (1,052 lines to 290): it leads with the colour model and the container instead of the integer encoding, names BER and CBOR as prior art for width markers, separates what is built from what is reserved, and corrects several figures (the `Z` marker is 2^35 bits; readers handle markers up to `7`, 128 bits; 318 type variants; 32 source primaries and 37 transfer curves).

### Docs

- **A tone pass over the documentation**: facts and education, no sales and no digs at other formats. `colour.md`: the reproduction "recipes" for sRGB and D65 and the asides about D65 needing a planet, sRGB as an "impurity" and committee votes are replaced by what each definition actually requires; "legacy standards" is "xy-defined standards" where it described a choice rather than VSF's own old sections; the gamma 2 rationale is corrected (low-light sensitivity follows the square-root de Vries–Rose law rather than a logarithm, and the linear segments of sRGB and Rec.709 exist to keep the encoding's slope finite at black, which the text now says instead of "zero perceptual benefit"); the D65 description is the CIE table, not "north sky daylight". `idt/absolute.md` keeps the BaselineExposure point without an unverifiable claim about an unnamed application, and points to "Relation to ACES" instead of calling it "the ACES mistake". `idt/layers.md`, `idt/creative.md` and `idt/README.md` lose their asides. README: the "not for Adobe" line is gone, and "JSON loses precision above 2^53" is "JSON numbers are commonly parsed as 64-bit floats".
- `idt/README.md`, "Why not extend DNG?": the size point says why there is no limit — the widest marker is a 2^35-bit integer, while counting every bit the observable universe could store takes about 406 — and that today's readers implement up to 128-bit widths.

## [0.10.0] - 2026-10-20 · format v10 (reads v9 unchanged)

### Added

- **A plane can keep a source's samples exactly as written** ([`idt/fields.md`](idt/fields.md), "Untouched sources and prior"; the reasoning in [`idt/README.md`](idt/README.md), "Encodings are not transforms"). A plane gains closed `primaries` (`vsf`, absent; `srgb`, `display_p3`, `adobe_rgb`, `prophoto`, `rec2020`), and `encoding` gains a source's own transfers (`srgb`, `bt1886`, `adobe_rgb`, `prophoto`, `pq`, `hlg`), whose codes run 0 to 2ⁿ − 1 with white at the top code. The graph's new Technical `decode` op takes such a plane into VSF RGB; `Visual::still` puts it after `black_white`. `Plane::encoded` builds one, `Encoding::light` / `light_f32` decode any encoding's code or signal, `Primaries::to_vsf_rgb` gives the matrix, and `Plane::vsf_linear_samples` does the decode once for an in-memory model (`to_spectral_image` uses it). Foreign primaries require a planar plane of three channels, checked on write and on read. `tests/foreign_planes.rs`.
- **`prior` on a plane**: what was done to the samples before the file existed and is not recorded in it, as an IDT class. Absent ⇒ nothing; `technical` ⇒ mechanics only; `creative` ⇒ a look, which is every camera JPEG. A writer that cannot tell writes `creative`, and `Plane::encoded` starts there. The device stays in `capture` and the event with its evidence belongs to provenance.
- Display P3 and ProPhoto RGB matrices (`DISPLAY_P3_2VSF_RGB`, `PROPHOTO2VSF_RGB` and their inverses, f32 and S44), generated like the others: thru 1931 XYZ, colorimetric. The generator takes each space's white point (ProPhoto's is D50), and its doc template escapes `[1,1,1]` and `[red, green, blue]` (rustdoc read them as links).
- **A characterization entry can carry its magnitude** (`spectral_image::EntryScale`, `idt/fields.md`): per entry `sensitivity` (per channel, what a white-level count is: sensor-plane exposure for Absolute, a fraction of a perfect diffuser for Relative), `gain_ref` and `unit` (closed: `reflectance`, `si_radiance`, checked against the class; Creative and Technical entries carry none). Wire: `sensitivities [n,3]`, `gain_refs [n]`, `units`, all three or none. An entry with a scale has a chromatic matrix; one without keeps the v9 meaning, so no published `matrices` changes meaning. `tests/profile_scale.rs`.
- **Every common encoding a source might arrive in**, as closed values with their maths, held to colour-science 0.4.7 by `tests/encoding_references.rs`:
  - `primaries` gains `dci_p3`, `adobe_wide_gamut`, `bt601_625`, `bt601_525`, `ntsc1953`, `aces_ap0`, `aces_ap1`, `s_gamut3` (also `s_gamut`), `s_gamut3_cine`, `venice_s_gamut3`, `venice_s_gamut3_cine`, `arri_wide_gamut3`, `arri_wide_gamut4`, `v_gamut`, `cinema_gamut`, `red_wide_gamut`, `davinci_wide_gamut`, `blackmagic_wide_gamut`, `e_gamut`, `e_gamut2`, `d_gamut`, `protune_native`, `apple_rgb`, `colormatch_rgb`, `eci_rgb_v2`, `cie_rgb` and `xyz`; `rec2020` is also spelled `f_gamut` and `n_gamut`. The 26 new matrices are generated into `colour::legacy::primaries` from the generator's `XY_SPACES` table.
  - `encoding` gains `gamma18`, `gamma22`, `gamma26`, `bt709`, `smpte240m`, `dcdm`, `slog`, `slog2`, `slog3`, `logc3` (EI 800), `logc4`, `vlog`, `clog`, `clog2`, `clog3`, `flog`, `flog2`, `nlog`, `dlog`, `llog`, `apple_log`, `mi_log`, `log3g10`, `log3g12`, `acescc`, `acescct`, `cineon`, `protune`, `tlog`, `davinci_intermediate` and `bmd_film_gen5`, each a `colour::transfer` function decoding to light with 1.0 at diffuse white.
  - A source encoding's signal is its code normalised by the plane's `black` and `white`, so narrow-range video decodes as written.
- `colour::transfer::{bt1886_light, prophoto_light}`: the BT.1886 reference display (a 2.4 power) and ROMM RGB's 1.8 power with its linear toe.
- `colour::display::{abl_peak, abl_headroom}`: an emissive panel's brightness limiter. From a panel's measured white windows (area → peak), the peak a picture can have is the peak of the window that draws the same mean light, and `abl_headroom` finds the headroom the panel can sustain for a given picture, for `display_light` to aim at ([`idt/output.md`](idt/output.md), "Peak brightness depends on how much is lit").
- `colour::transfer::{pq_light, hlg_light}`: BT.2100 PQ and HLG signals → light relative to diffuse white (BT.2408: 203 cd/m² for PQ, 75 % of the HLG signal), light above white kept. One copy for every app that ingests HDR (photon previews, opsin's JPEG XL).
- `colour::display`: the display mapping, separate from storage ([`colour.md`](colour.md), "Display Mapping"). `display_light(l, headroom, content_peak)` is linear when the content fits the display and otherwise linear to a knee at 0.75 of peak with an extended-Reinhard shoulder that reaches peak at the content's brightest value; `display_lut_u8` builds the per-image table; `g2t_peak(bits)`.
- The flat `image` section carries `encoding`: `builders::compressed_image_encoded` writes it (nothing for `gamma2`), `parse_compressed_image` returns it as `colour_encoding`, and `vsf::image::decode_for_display(data, headroom)` maps a `g2t` image for the display (`decode` is headroom 1). `DecodedImage` gains `encoding`. `tests/flat_image_encoding.rs`.
- **`gamma2tanh`, VSF RGB with HDR headroom** ([`colour.md`](colour.md), "HDR: Gamma 2, Then tanh"): `encoded = tanh(√linear)`, per channel, decoded as `atanh(encoded)²`. Diffuse white (linear 1.0) lands on code 194 of 256; the top code is 3.28 stops above it at 8 bits, 3.86 at 10, 4.34 at 12 and 5.12 at 16, and shadows are plain gamma 2. Transfer functions in `colour::convert` for f32 (u8, u16, any depth from 1 to 16 bits, RGB triples) and S44, `ColourValue::{to,from}_linear_gamma2tanh`, and `gamma2tanh` as a plane/view `encoding` ([`idt/image.md`](idt/image.md)). Encoders settle the tanh estimate against the decoder, so decode → encode is exact at every code (S44 at 16 bits: within one code). `tests/gamma2tanh.rs`.
- `g2t`, the short spelling of the `gamma2tanh` encoding: a reader accepts either, and writers here write `g2t`. Closed vocabularies may now list aliases (`closed_vocab!`, `"long" | "short"`).
- **Context-coded tensors, `vc`** (`vsf::codec`): integer tensors range-coded under adaptive context models (raster, quadtree pyramid with an optional reference stream, series), wrapped as `v` data with encoding byte `c`; `codec::decode` gives back the tensor exactly. Beat whole-file zstd by a fifth on mahere's map cells. `tests/codec.rs`.
- `codec::model_of`: a `vc` value's model (raster, pyramid with its root count, series) from its header alone, so a reader can leave a pyramid coded for its own decoder.

### Changed

- **What is built is what is read.** A 1-D tensor reads back as the `Tensor` it was built as, shape `[n]`; the `Vector` type and the `v_*` variants are gone (the compact `[t][n][count][type][size]` wire form is unchanged, and every contiguous tensor now writes its header through one canonical path: the u0, f5, f6, j5 and j6 tensors used to write a 1-D tensor in the long form). Until v9 a reader matching `t_*` found nothing in a 1-D field and said nothing. Migrate: match `t_*` only. `tests/round_trip.rs` pins every tensor type, bit-packed width and scalar.
- `ColourValue` gains two required methods, `to_linear_gamma2tanh` and `from_linear_gamma2tanh` (breaking for implementors outside this crate).
- `Encoding` gains six variants and `Plane` gains `primaries` and `prior` (breaking for exhaustive matches and struct literals outside this crate). `Graph::default_still` takes the plane's `primaries`.
- `colour::display::scene_light_u8` decodes thru `Encoding::light`, unchanged for VSF's own encodings.
- `ProfileEntry` gains `scale` (breaking for struct literals: add `scale: None`). Its `illuminant` is for choosing among entries only, never for adaptation or for deriving an exposure. `transfers` stays written: photon's beam colour entry carries each camera's curve in it.
- The flat `image` section refuses a source encoding on write and read: it has no primaries, so it is always VSF RGB.

### Fixed

- **Encoding matrices are colorimetric again; no chromatic adaptation.** Since 2026-09-22 (`fa75f5e`, a change carried inside a commit about the `grades` alias) every entry matrix into VSF RGB folded in a von Kries adaptation from the source white to Illuminant E, so sRGB, Adobe RGB and Rec.2020 white landed on VSF `[1,1,1]`. That contradicts the taxonomy: neutralising a white is white balance, a Creative op, and an encoding's matrix is Technical. The matrices now carry each white as the light it is: sRGB, Display P3 and Adobe RGB white come in at about VSF (0.91, 1.03, 1.09), Rec.2020's D65 (10° fundamentals) at (0.90, 1.03, 1.06), ProPhoto's D50 at (0.99, 1.01, 0.81), luminance held. Rec.2020's D65 is scaled to the photopic luminance of Illuminant E. The ICC path no longer adapts either (below). sRGB, Display P3 and Adobe RGB now use the D65 their specifications state, xy (0.3127, 0.3290), not the tabulated D65 XYZ (about 2e-4 apart), the same rule as every other xy space. Files converted from a legacy space between 2026-09-22 and 2026-10-20 hold adapted values; re-convert from source.
- **The ICC path is colorimetric.** `XYZ_D50_2VSF_RGB` (and its S44 twin), which adapted the ICC connection space's D50 to Illuminant E, is gone. `vsfimg` undoes the profile maker's own D50 adaptation with the profile's `chad` tag (linear Bradford from its `wtpt` when a v2 profile has none) and converts with `XYZ2VSF_RGB`; a v2 sRGB profile now lands within 0.003 of `SRGB2VSF_RGB`. Breaking for callers of the removed constant.
- **Adobe RGB's transfer is 563/256 (2.19921875), as its specification states**, not 2.2. `adobe_rgb_oetf` / `adobe_rgb_eotf` and the `adobe_rgb` plane encoding.
- **Gamma 2 S44 at 16 bits now round-trips at every code.** S44's square root of a decoded code could land a hair under it, and truncation took it one low: every odd code from 257 up (64,256 of 65,536) came back one less. The S44 encoders now settle their estimate against the decoder, which S44 can do exactly here because it decodes every 16-bit code strictly above the one below. f32 and 8-bit S44 were already exact and are unchanged. `tests/gamma2_round_trip.rs`.
- `Visual::to_spectral_image` ignored the plane's `encoding`, so a `gamma2` or `g2t` plane reached the in-memory model as if its codes were linear counts. New `Plane::linear_samples` decodes an encoded plane (×2ⁿ, bucket bottom) to 16-bit linear counts with white at `65535 / max(1, peak)`, so a `g2t` plane's highlights sit above white; the bridge uses it (and limbus's raw reader). Linear planes are untouched.
- The inspector showed a `v`'s size with a hard-coded width marker `3` and the byte count minus one, matching neither the wire nor the docs. It now shows what the wire carries: the length in bits at the width the encoder wrote (100 bytes → `vb4⦉800⦊`). The `VsfType::v` docs for `b` name the bits convention; a test holds the inspector to the encoder's own bytes.
- A `view` with no `encoding` reads as `gamma2`, the same as a plane: untagged is always VSF RGB, gamma 2. It read as `linear` before. Every writer in this crate emits `encoding`, so no file written here changes meaning ([`idt/image.md`](idt/image.md)).
- `colour::transfer` imported `num_traits::Float` without the `not(feature = "std")` gate the sibling modules use, an unused-import warning in every std build.

### Format

- `provenance` is frozen as published in v9; `attest` will supersede it, and no file will carry both.
- `z` 10, floor 9: no byte of an existing v9 type changes, so v9 files read unchanged. Everything since 0.9.3, the last publish, is this one unreleased version.
- `vc` is a new `v` encoding, skipped by a v9 reader as wrapped data.
- The closed `encoding` vocabulary gains `gamma2tanh` (also `g2t`) and a source's own transfers (`srgb`, `bt1886`, `adobe_rgb`, `prophoto`, `pq`, `hlg`); a plane gains closed `primaries` and `prior`; the graph gains `decode`.
- Development builds wrote `z` 11 from 2026-10-15 to 2026-10-20. Those files say `y` 9, so this build reads them unchanged; nothing was published at 11 or 12.

### Docs

- `idt/README.md`: "Encodings are not transforms" (capture, encoding and medium told apart by what sits at each end; an encoding has no class and no tier; output-referred encodings bundle a reference medium) and "What came before the file" (`prior`, and where colour stops and provenance starts). The tier example no longer calls a JPEG read as sRGB an Absolute characterization.
- `idt/output.md`, "Peak brightness depends on how much is lit": window curves, the equal-power rule, the sustained case, and what the model leaves out. `idt/fields.md` proposes `peak_area`, `peak_luminance` and `peak_sustained` on `medium`.
- `idt/image.md`, `idt/layers.md` (the import rule keeps a named encoding untouched), `colour.md` (no chromatic adaptation in any encoding matrix, with where each white lands; ProPhoto's D50; brightness-limited headroom).
- `colour.md`, "8-bit Pictures With Headroom" *(planned)*: 8-bit pictures and previews use `gamma2tanh` only when the content has light above diffuse white; SDR stays untagged gamma 2; the flat `image` section gains `encoding` (absent ⇒ `gamma2`); AV1 previews mark their transfer unspecified.
- `idt/README.md`, "What a spectral profile is, and why": what a profile that keeps the camera's per-channel response buys over a fitted matrix (any light, any observer, any channel count, an error bar, an upgrade to Absolute), what it cannot do, and that DNG has no tag for it. "Absolute and Relative are ICC's intents, spectrally": the same distinction as ICC's colorimetric intents, with two differences: the illuminant is divided out per wavelength rather than thru a chromatic adaptation model, and the reference is a perfect reflector under the light, not the medium's own white.
- `idt/README.md`, "Why not extend DNG?": the colour model is what would change and DNG's model is its tags (white balance and adaptation to D50 on the path, 1931 fixed, no spectral or claim tags); a second model in the same file gives two answers; existing tags already mix kinds of claim (`BaselineExposure`, the Sigma fp's per-mode matrices); the container's job is wider than one image (with VSF's own: no size ceiling, any numeric type, meaning carried as types); and the specification is Adobe's. DNG stays an input and an output.
- `idt/README.md`, "Why not ACES" rewritten as "Relation to ACES", facts only: the observer fixed in the encoding (1931 xy primaries and white), the spectral sensitivities used to build an IDT and then dropped, an IDT that states no class or tier (looks kept apart by the LMT convention, not by a field), and the 1.x per-channel tone scale with its hue shifts and blue-light artefacts, which ACES 2.0's output transform replaced. Credits ACES for its scene-referred interchange and for building IDTs from spectral sensitivities.

## [0.9.x]

### Added

- **The visual container, still slice, and append-only generations (M1 of the VSF visual-data plan, 2026-10-09).** `vsf::visual` is the one model for stills, bursts and (later) video — specified in [`idt/image.md`](idt/image.md): `visual` manifest, `track.<id>`, `span.<track>.<seq>`, `plane.<track>.<seq>.<name>` (role, geometry, CFA, black/white, **`encoding` always written**, `maker_crop`, `orientation`, lineage), `capture` (the EXIF triangle, optics, Eagle instant, `WorldCoord` location, body/lens, `baseline`), `characterization` (today's `colour_profile` fields plus `observer`), `graph.<id>` (the layer program as a canonical Stack Notation DAG — `plane → black_white → idt → view ops`, an op's IDT class carried per op; the `idt` op takes the class of the entry it indexes), `view.<id>`, `foreign` (XMP/ICC verbatim, profile name, calibration signature) and `provenance`. `Visual::write` emits generation 0 with a content hash on every entry and the plane's samples last, so a lazy reader's header pass is short; `Visual::read` / `read_document` / `read_file` read new documents, hybrid appended ones, and legacy five-section `spectral_image` files as a one-track visual whose plane is **linear** (its only writer wrote linear counts — no migration table needed); `to_spectral_image` / `from_spectral_image` bridge the in-memory model both ways. `container::append`: `Appender` builds a generation — far-form bodies, a header listing every live section by absolute offset with inline `gen`/`start`/`prev`(offset + BLAKE3 of the previous header)/`tool`/`action`, its own `hp` over bodies ‖ header, and a 16-byte trailer naming the header — `append_to_file` writes it with fsyncs in the order that keeps every intermediate state readable, and `truncate_file` is undo. `Document::open` follows the trailer, falls back to the **last complete generation** after a torn append (walking forward from the original's end for a header whose `start`, `l` and trailer all agree) and reports the orphaned tail; `generations()` walks and verifies the chain; `generation_hash_ok` recomputes a generation's `hp`; `checkout(n)` is the first *n*-th-generation bytes, byte for byte; `undo_len` is where to truncate. `Visual::still_edit_generation` appends a new graph + view for an edit without touching a sample. `vsfinfo tree` shows the generations and the visual model (tracks, spans, planes, capture, characterization, graph disassembly, views, foreign); `verify` checks every generation's hash and the chain and skips inline header fields; new `history`, `checkout N OUT` and `undo` subcommands. `VsfBuilder` fix: `l` (file length) now includes unboxed blobs — earlier builders wrote it short, and `Document` tolerates those files. Tests: `visual_still.rs`, `container_append.rs` (including a torn third generation falling back to the second), `container_lazy.rs`. Version stays 9: every change is additive and a v9 reader sees generation 0 as the document it always was.
- **Lazy, partial reads — the first piece of the visual container (M0 of the VSF visual-data plan, 2026-10-09).** `container::Document` opens any `ByteSource` (a slice, a `Vec`, a `File` — positional reads, no shared cursor) by reading the header alone, lists the table of contents, and fetches a section's bytes only when asked; `Document::fields` walks a body recording where every value sits, with bit-packed planes (`p`) and wrapped payloads (`v`) located from their headers and never copied (`container::skip`); `Document::packed` / `packed_rows_u16` / `packed_range_u16` read just the rows a viewer needs. `types::BitPackedView` unpacks any sub-range, row band, tile or slab (one plane of a `[k,h,w]` tensor, which may start mid-byte) straight from the bytes — zero-copy over memory, a byte window over a file — at every depth 1–128, with `byte_window` telling a caller which bytes a range touches; `types::BitPacker` packs samples in any batches to bytes identical to `pack_*`. Both are pinned against the whole-tensor paths in `tests/bitpacked_slicing.rs` (every depth 1–16 × awkward widths × every start). `VsfSection::encode_far` emits the self-describing far form at any offset (what an appended body will use); `encode_at_offset` is unchanged in output. `VsfBuilder::content_hashes(true)` / `SectionMeta::content_hash` put `blake3(body)` into each table-of-contents entry (`hb`, the slot `vsfinfo verify` has always checked), and `Document::content_hash_ok` checks one entry without re-hashing the file — the hook append-surviving manifest signatures build on. Off by default: existing writers' bytes are unchanged.

### Fixed

- **Hostile sizes now fail loud instead of wrapping.** `parse_bitpacked_tensor` computed `elements × bits` unchecked (a forged `[2^40, 2^40]` shape wrapped to a small allocation and a read past the end); `parse_wrapped` did `(bits + 7) >> 3` and an unchecked pointer add (a length near `usize::MAX` wrapped — found by `tests/overflow.rs` on its first run); the `v` encoder's `len << 3` wrapped silently past 512 MiB on 32-bit targets (now a message naming the cap). `Tensor::try_new` is the total constructor for reader-facing code.
- README: bit depths are 1–128 (not 1–256); the "zero-copy mmap" claim now describes what exists (`Document`/`BitPackedView`); per-section signing describes what `sign_section` actually signs (the whole document) and what content hashes add.

### Changed

- **`idt/`: the four classes run both ways, and a tier says who measured — not whether they were honest.** New [`idt/output.md`](idt/output.md): a medium (emissive / reflective / transmissive) is the IDT in reverse, and the same four classes describe it; its white and black are *measurements* on the kind's scale, per primary, carrying a tier — a brightened paper reads above 1 and is kept so, never normalised, with the illuminant and geometry that make the number mean something; which class each kind can physically keep (an OLED can be Absolute, paper is the Relative case made of paper, e-ink's gamut makes Creative unavoidable); and what a renderer does about a medium's range is an op with a class — one neutral scale onto media white is Technical, a black-point lift, a gamut squeeze or an adaptation to media white is Creative, which is the distinction ICC's "relative colorimetric" bundles away. `tiers.md`: the Sigma fp writes a *per-colour-mode* look into its DNG Model slot (measured at 0.57×/0.80× true chroma against 0.92× for the Adobe-derived matrix and a 2.5 ΔE floor, five VERICHROME-target frames, 2026-10-08), so the tier cannot be read as honesty; `source` says whose, and a reader ranks sources within a tier. `fields.md`: proposed `medium` section and `maker_crop`; the gamma-direction note resolved; the open DNG-carriage question recorded. `IdtClass` and `ProfileTier` doc comments carry the sharpened definitions (Technical = no claim and no taste: mechanics and instrument remaps). No wire change.

### Fixed

- **`WorldCoord` was broken twice over; every stored value predating this entry is suspect.** The bit-field packing (`face<<59 | u<<30 | v`) stuffed `BASE = 960,383,883` (a 30-bit quantity) into a 29-bit u field, so every point with v0-weight > 0.559 — ~19% of each face, the region around v0 — overflowed into the face bits and truncated u: decodes teleported to other faces. Independently, six `FACES` entries paired vertices at distance 2.0 (not icosahedron-adjacent) — the table described a solid that does not exist. Restored the reference arithmetic divmod packing `(x·BASE + y)·20 + face` with the fold (bit fields can never hold it: 5+30+30 = 65) and verified tables. Also fixed a boundary bug latent in the reference codec itself: points exactly on a face edge (u+v = 1.0 — the antimeridian hits this on grid-aligned input) folded inside diagonal grid cells, whose mirrored codes collide with unfolded diagonal codes, decoding reflected across the hypotenuse by up to ~6,600 km. Encode now clamps overshoot onto the hypotenuse and never folds diagonal cells. The type had zero tests; it now has a suite (face-table geometry, global grid < 1 cm by chord metric, near-vertex sweeps over the old overflow region, re-encode stability, face coverage, words round-trip).

### Changed

- **The dymaxion orientation is pole-vertex, Greenwich-aligned — raw `w` values change meaning.** Vertex 0 is the north pole, vertices 1–5 the upper ring at lat atan(1/2) ≈ 26.565° (lons 0°, 72°, …), 6–10 the lower ring (lons 36°, 108°, …), vertex 11 the south pole; unit vertices, tables shared verbatim with mahere-coord and the icosahedron reference repo. Chosen on symmetry grounds: the polar axis is a 5-fold axis, so lat/lon's rotational symmetry shares its largest cyclic subgroup with the solid (C5 > C3 > C2), and the coordinate system's polar degeneracy lands exactly on the grid's two degree-5 points. Land-weighted distortion was measured orientation-insensitive (~1%), so the symmetry argument decided. Combined with the packing fix above, any `w` raw value or wire bytes written by earlier versions decode to a different place on Earth; nothing is known to have persisted them.
- **`flatten_at`/`from_wire` widths below `'6'` are spatial re-encodes, not bit truncations.** The divmod packing's high bits approximate only the barycentric x axis, so the old truncation named a strip across a face, not a region — the docs' "~10 km at w5" claim was never true. Each coarse width now re-encodes at base floor(√(2^bits/20)) (w3 ≈ 2,350 km cells, w4 ≈ 124 km, w5 ≈ 481 m) and `from_wire` reconstructs the coarse cell's center. Widths are not bit-nested; conversion goes through the sphere.

### Added

- **`WorldCell` — the Morton-coded dymaxion type, wire tag `wm` (w-family lowercase member).** Layout `[4 bits diamond 0–9][60 bits Morton(u,v)]` over the 10-diamond pairing of the shared tables, ~6.6 mm at 64 bits. The hierarchical complement of `WorldCoord`'s density: truncating 2k low bits yields the enclosing cell 2^k coarser, a tile address is a bit prefix, containment is a mask-and-compare, and wire widths `wm3`–`wm7` nest by truncation (coarse decodes re-center so degraded points read as cell centers, not corners). `encode128`/`decode128` extend the layout to `[4][124]`, and the top 64 bits of the 128-bit encoding are exactly the 64-bit value — power-of-two quantization commutes with truncation (tested). f64 inputs bound meaningful depth at ~52; the layout is exact to 62. Codec is bit-identical to mahere-coord's.
- `WorldCoord::coarse32()`/`from_coarse32()`: the 32-bit coarse dense encode at `BASE32 = floor(√(2^32/20)) = 14,654` (~481 m steps, ~140 m mean error) — the second member of the dense family (64-bit fine, 32-bit coarse), independently encoded, not nested, by design.

### Changed

- **Legacy conversions are chromatically adapted; Rec.2020 is built in LMS.** Every entry matrix into VSF RGB now folds in a von Kries adaptation (in Stockman & Sharpe 2000 10° LMS) from the source white to Illuminant E, so sRGB, Adobe RGB and Rec.2020 white land exactly on VSF `[1,1,1]` and back. Before, the matrices normalised the source to D65 and VSF to E and composed them unadapted: a D65 neutral came in off the R=G=B axis (sRGB white ≈ VSF `(1.20, 0.95, 0.91)` on the way out), which VSF's YCbCr then paid for in chroma. Rec.2020's wavelength primaries are now evaluated under the SS2000 10° fundamentals with D65 from the CIE 2019 SPD under the same fundamentals — CIE 1931 no longer touches the Rec.2020 path. `SRGB2VSF_RGB`, `ADOBE_RGB2VSF_RGB`, `REC2020_2VSF_RGB`, their inverses and S44 twins all change (max element shift ≈ 0.18); `VSF_RGB2XYZ`, `XYZ2VSF_RGB` and the LMS matrices are unchanged. Files converted from legacy spaces by earlier versions hold the unadapted values; re-convert from source to pick up the neutral white.
- **`colour.md` and the module docs now describe the conversion the code performs.** VSF RGB is the connection space (`Source → linear → VSF RGB → linear → Target`); wavelength-defined spaces enter via SS2000 10° LMS, xy-defined spaces via 1931 XYZ because an xy definition supports no other observer; adaptation is von Kries in LMS. The old text claimed everything went "thru LMS using CIE 2006 2°" and cited "accumulated transformation errors" — neither was true of the code, and the second isn't true of linear algebra.

- **`ProfileGrade` is `ProfileTier`; the `colour_profile` wire field `grades` is `tiers`.** The values (`unit`, `model`, `assumed`) are unchanged. "Grade" is this format's audience's word for the *creative* colour pass, so the characterization's trust axis was named with the industry's word for Creative — the exact opposite of what it means. "Tiered characterization" was already the docs' phrase. No file was ever written with `grades`, so there is no compatibility read: the wire name simply changed. The Rust rename is an API break for anyone matching on the enum or naming the field.

### Added

- `XYZ_D50_2VSF_RGB` (+ S44): `XYZ2VSF_RGB` with a D50 → E adaptation folded in, for ICC colorant tags, which the ICC spec adapts to the D50 profile connection space. `vsfimg` uses it for profiled input; untagged input still takes `SRGB2VSF_RGB`.
- `tools/generate_constants.rs` emits the `spirix`-gated S44 constant blocks and the committed literal style itself, so regenerating no longer clobbers hand-added blocks. The two 1nm observer tables are `#[rustfmt::skip]`, one value per line.
- `idt/` — the Input Device Transform specification: one page per class (Absolute, Relative, Creative, Technical), the tier axis, and the full image field set with the defaults absence implies and the proposed additions. `colour.md` and `README.md` link it.

## [0.9.1] - 2026-07-04

### Fixed

- **Format version markers now say v9.** 0.9.0 shipped the spirix 0.1 wire break (see below) but still wrote `z8`/`y8`, so old readers would accept new spirix-carrying files and silently misdecode them. 0.9.0 is yanked; files written by it should be re-encoded. `VSF_VERSION = 9`, `VSF_BACKWARD_COMPAT = 9`.

### Added

- **Compile-time version gate.** A const assertion ties `VSF_VERSION` to the semver-breaking number in `Cargo.toml` (minor while 0.x, major at 1.0+). A version bump without the matching format-version bump no longer builds, and since `cargo publish` runs a verify build, it can no longer be published either. A second assertion enforces `VSF_BACKWARD_COMPAT <= VSF_VERSION`.

## [0.9.0] - 2026-07-04 (YANKED — z/y markers were left at 8 despite the spirix wire break)

### Changed (breaking)

- **Spirix dependency bumped to 0.1.1** (from 0.0.12). Spirix 0.1 changes the Scalar binary representation (implicit sign bit, AMBIG=0 exponent convention), so any VSF file containing Spirix scalar payloads written under 0.0.x will decode to DIFFERENT values under 0.9.0. Circle payloads are unchanged. Spirix 0.1.1 also fixes panics reachable from ordinary arithmetic in debug builds, one of which VSF's own colour conversion tests exposed.

### Fixed

- `BitPackedTensor` is now re-exported at the crate root alongside its tensor siblings (its own doc example imported it from there).
- Repaired six broken doc examples: an unbalanced code fence in the crate docs swallowed the Quick Start section, method chains had been folded into line comments, and two examples referenced pre-refactor APIs (`schema.builder()`/`add_field`/`build` instead of `build()`/`field()`/`encode()`).
- `rand` and `aes-gcm` optional dependencies gained the `getrandom`/`std_rng` features their code paths need, so `--all-features` builds again (rand's `OsRng`/`thread_rng` are feature-gated).

### Known issues

- `examples/show_shortcode_colours.rs` (behind the `inspect` feature) predates the colour API refactor and does not compile; it needs a rewrite against `to_rgb_linear_f32`/`to_rgb_linear_s44`.

## [0.8.1] - 2026-06-16

### Added

- `VsfType::uint(u64)` — constructs the narrowest unsigned VSF type that holds the value (EWE: `u3`/`u4`/`u5`/`u6` by magnitude), so a caller passes one `u64` and it's stored at minimal width. (`IntoVsfType for u64` stays fixed-width `u6`.)

## [0.3.2] - 2026-02-20

### Added
- **Scene graph primitives** - Full set of renderable object types: `rob` (rectangle), `roc` (circle), `ron` (container), `roe` (ellipse), `rol` (line), `rop` (path), `roo` (polyline), `ror` (NURBS), `rox` (spline), `rot` (text), `rou` (button), `roi` (image), `rof` (surface), `rom` (mask), `row` (group), `rog` (gradient), `rok` (stroke)
- **Dual-pipeline colour conversion** - Separate spectral and legacy pipelines with Rec2020 support; new `RgbLinearF32`, `RgbLinearF64`, `XyzF32`, `XyzF64` types
- **Theming system (`themes.rs`)** - Centralized colour scheme with five built-in themes: `dark`, `light`, `solarized-dark`, `nord`, `gruvbox-dark`; all inspect output colours routed thru `Theme` struct
- **`inspect_vsf()` function** - Public API for programmatic VSF inspection
- **Spirix tensor/colour integration** - `VsfType::tensor` and colour types display via spirix feature

### Fixed
- **Colour API renames** - `RgbLinear` → `RgbLinearF32`, `Xyz` → `XyzF32`, `Lab` → `LabF32`, `Lch` → `LchF32`, `Oklab` → `OklabF32`, `Oklch` → `OklchF32` (F64 variants added thruout)
- **Method renames for consistency** - `to_rgb_linear()` → `to_rgb_linear_f32()`, `from_rgb_linear()` → `from_rgb_linear_f32()`, etc.
- **Toka Tree reorganization** - Consolidated `toka_tree.rs` decoder into `types/toka_tree.rs`; removed separate decode file

### Changed
- **Colour inspect wiring** - All hardcoded RGB values in `inspect.rs` replaced with theme accessors (`col_ro()`, `col_colour()`, `col_size()`, `col_pass()`, `col_fail()`, `col_hint()`, `col_punct()`)
- **Spirix dependency** - Updated to `spirix = "0.0.7"` (no longer requires local path)
- **Opcode hints (vsfinfo)** - Inline hints showing opcode meaning in literal format (e.g., `{ps} # push`, `{fr} # fill rect`) *(moved from 0.3.1)*

## [0.3.0] - 2026-02-05

### Added
- **Opcode type (`VsfType::op`)** - Added dedicated type for executable bytecode with two-character ASCII identifiers
- **Literal VSF format (vsfinfo)** - `vsfinfo` now displays 1:1 file representation showing exact wire format with colour-coded syntax
- **Proper bracket notation (vsfinfo)** - Semantic distinction between `⦉⦊` (interpreted values) and `{}` (opcodes)
- **G^0* base notation (vsfinfo)** - Hexadecimal display with proper mathematical base prefix (replaces legacy 0x)

### Fixed
- **Eagle Time millisecond precision (vsfinfo)** - Now correctly calculates milliseconds from oscillation counts for integer types (eu6, ei6) instead of truncating to .000
- **Removed DEBUG prints (vsfinfo)** - Cleaned up debug output from Eagle Time metadata parsing

### Changed
- **BREAKING**: VSF format version bumped to 7 (z7 y7)
- **BREAKING**: Backward compatibility set to v7 (cannot read v6 files due to opcode type addition)
- **Type size markers** - All type size indicators now use `⦉⦊` brackets (e.g., `z3⦉6⦊`, `hp3⦉31⦊`)
- **Crypto hash formatting** - Hash type sizes now use `⦉⦊` brackets consistently with other types

### Documentation
- Added link to full documentation at https://holdmyoscilloscope.com/vsf/
- Updated README with v0.3.0 feature descriptions
- Moved capability tokens to v0.4.0 roadmap

## [0.2.3] - 2025-01-XX

### Previous releases
- Camera RAW support with bit-packed tensors
- Ed25519 signatures and verification
- Eagle Time temporal encoding
- Huffman text compression
- Spirix arithmetic integration

---

[0.3.2]: https://github.com/nickspiker/vsf/compare/v0.3.0...v0.3.2
[0.3.0]: https://github.com/nickspiker/vsf/compare/v0.2.3...v0.3.0
[0.2.3]: https://github.com/nickspiker/vsf/releases/tag/v0.2.3
