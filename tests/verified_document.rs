//! Committed coverage for the GENERIC verified-document round-trip.
//!
//! Phases 1-3 built the pieces (VsfBuilder auto-fills hp+hb, is_original/verify_file_hash verify them, read_verified composes an un-skippable check, and SectionBuilder::parse_document reads a named section only after read_verified passes). Nothing pinned those guarantees down as tests on a NON-image document, so this module does: it builds a plain "payload" section, verifies both hashes, reads it back thru parse_document, and — the load-bearing part — proves that the things that MUST be rejected actually are (a bare error-frame-shaped doc with no integrity, a tampered byte) while the things that MUST be tolerated are (an unknown forward-compat field).

use vsf::schema::{SectionSchema, TypeConstraint};
use vsf::verification::{is_original, read_verified, verify_file_hash};
use vsf::vsf_builder::VsfBuilder;
use vsf::VsfType;

/// blake3 of a fixed input, so the digest is a real 32-byte hash rather than zeros.
fn sample_digest() -> [u8; 32] {
    *blake3::hash(b"octopus-payload-digest").as_bytes()
}

/// The schema describing the "payload" section the tests build and read back.
fn payload_schema() -> SectionSchema {
    SectionSchema::new("payload")
        .field("count", TypeConstraint::AnyUnsigned)
        .field("digest", TypeConstraint::AnyHash)
        .field("label", TypeConstraint::AnyString)
}

/// Build the canonical well-formed payload document (rolling hash, no signature).
fn build_payload_doc() -> Vec<u8> {
    VsfBuilder::new()
        .add_section(
            "payload",
            vec![
                ("count".to_string(), VsfType::u4(0xBEEF)),
                ("digest".to_string(), VsfType::hp(sample_digest().to_vec())),
                ("label".to_string(), VsfType::a(vsf::Ascii::lit("octopus"))),
            ],
        )
        .build()
        .expect("well-formed payload document must build")
}

#[test]
fn verified_round_trip_reads_fields_back() {
    let doc = build_payload_doc();

    // Both hashes the builder auto-filled must verify on the untouched bytes.
    is_original(&doc).expect("provenance (hp) must self-verify on a fresh build");
    verify_file_hash(&doc).expect("rolling hash (hb) must verify on a fresh build");

    // read_verified is the composed gate — a rolling-hash doc with no signature passes.
    read_verified(&doc, None).expect("well-formed doc must pass read_verified");

    // Read the section back thru the verifying front door.
    let parsed = vsf::schema::SectionBuilder::parse_document(payload_schema(), &doc, None)
        .expect("parse_document must read a verified section");

    let count: u16 = parsed
        .get_value("count")
        .expect("count field must be present");
    assert_eq!(count, 0xBEEF, "count must round-trip exactly");

    // The digest bytes must survive the round-trip unchanged.
    let digest_values = parsed.get("digest").expect("digest field must be present");
    let digest_bytes = match digest_values.first() {
        Some(VsfType::hp(bytes)) => bytes.clone(),
        other => panic!("digest should decode as hp, got {:?}", other),
    };
    assert_eq!(
        digest_bytes,
        sample_digest().to_vec(),
        "digest bytes must round-trip unchanged"
    );

    // And the string label too.
    let label: String = parsed.get_value("label").expect("label field must be present");
    assert_eq!(label, "octopus", "label must round-trip exactly");
}

#[test]
fn hp_only_documents_verify_on_provenance_alone() {
    // An hp-only document (provenance_only shape): for an UNSIGNED doc, hp and hb are equally self-attesting BLAKE3 anchors, so hp alone suffices — is_original is the integrity check. (Error frames are NOT filtered here — error-frame detection is a separate, explicit, FIRST step at every read; see fgtw::client::error_frame.)
    let hp_only = VsfBuilder::new()
        .provenance_only()
        .add_section(
            "error",
            vec![
                ("reason".to_string(), VsfType::a(vsf::Ascii::lit("worker_failed"))),
                (
                    "detail".to_string(),
                    VsfType::a(vsf::Ascii::lit("upstream timeout")),
                ),
            ],
        )
        .build()
        .expect("hp-only doc must build");

    is_original(&hp_only).expect("hp self-consistency");
    read_verified(&hp_only, None).expect("hp-only doc verifies on provenance alone");

    // Tampering must still be caught by the hp check.
    let mut tampered = hp_only.clone();
    let last = tampered.len() - 2;
    tampered[last] ^= 0xFF;
    read_verified(&tampered, None).expect_err("tampered hp-only doc must be rejected");

    // A PINNED-SIGNER read still refuses an unsigned doc — hp cannot substitute for authenticity.
    read_verified(&hp_only, Some([0x42; 32]))
        .expect_err("pinned-signer read must refuse an unsigned hp-only doc");

    // parse_document inherits the same acceptance.
    let schema = SectionSchema::new("error").field("reason", TypeConstraint::AnyString);
    let sec = vsf::schema::SectionBuilder::parse_document(schema, &hp_only, None)
        .expect("parse_document accepts an hp-only doc");
    let reason: String = sec.get_value("reason").expect("reason field");
    assert_eq!(reason, "worker_failed");
}

#[test]
fn tampering_breaks_both_hashes() {
    let mut doc = build_payload_doc();

    // Both hashes verify before tampering.
    is_original(&doc).expect("clean doc provenance ok");
    verify_file_hash(&doc).expect("clean doc rolling hash ok");

    // Flip a byte inside the section body (the last byte before the closing ']'). Walk back from the end to find the final ']' and tamper the byte just before it.
    let close = doc
        .iter()
        .rposition(|&b| b == b']')
        .expect("document must have a closing bracket");
    let target = close - 1;
    doc[target] ^= 0x01;

    // Provenance no longer matches the mutated content.
    assert!(
        is_original(&doc).is_err(),
        "provenance must fail after a payload byte is flipped"
    );
    // Rolling hash likewise fails.
    assert!(
        verify_file_hash(&doc).is_err(),
        "rolling hash must fail after a payload byte is flipped"
    );
    // And the composed gate refuses it.
    assert!(
        read_verified(&doc, None).is_err(),
        "read_verified must refuse a tampered doc"
    );
}

#[test]
fn parse_document_tolerates_unknown_field() {
    // Build a doc whose section carries an extra field the schema does not know about.
    let doc = VsfBuilder::new()
        .add_section(
            "payload",
            vec![
                ("count".to_string(), VsfType::u4(0xBEEF)),
                ("digest".to_string(), VsfType::hp(sample_digest().to_vec())),
                ("label".to_string(), VsfType::a(vsf::Ascii::lit("octopus"))),
                // Forward-compat: a newer writer added this; an older schema must not choke.
                ("surprise".to_string(), VsfType::u3(1)),
            ],
        )
        .build()
        .expect("doc with an extra field must build");

    // The schema deliberately omits "surprise".
    let parsed = vsf::schema::SectionBuilder::parse_document(payload_schema(), &doc, None)
        .expect("parse_document must tolerate an unknown extra field");

    // Known fields still come thru untouched.
    let count: u16 = parsed.get_value("count").expect("count still present");
    assert_eq!(count, 0xBEEF);
    let label: String = parsed.get_value("label").expect("label still present");
    assert_eq!(label, "octopus");

    // The unknown field is discarded, not surfaced.
    assert!(
        parsed.get("surprise").is_err(),
        "unknown field must be dropped from the parsed builder"
    );
}

/// Write the well-formed acceptance fixture to /tmp/accept.vsf so the vsfinfo acceptance run has a real, verified file to inspect. Not a guarantee test — a fixture emitter — but it keeps the file generation in-tree and reproducible.
#[test]
fn emit_accept_fixture() {
    let doc = build_payload_doc();
    is_original(&doc).expect("fixture provenance ok");
    verify_file_hash(&doc).expect("fixture rolling hash ok");
    std::fs::write("/tmp/accept.vsf", &doc).expect("write /tmp/accept.vsf");
}

#[cfg(feature = "crypto")]
#[test]
fn emit_accept_signed_fixture() {
    use ed25519_dalek::SigningKey;
    let signing_key = SigningKey::from_bytes(&[7u8; 32]);
    let pubkey: [u8; 32] = signing_key.verifying_key().to_bytes();
    let secret: [u8; 32] = signing_key.to_bytes();
    let unsigned = VsfBuilder::new()
        .signed_only(VsfType::ke(pubkey.to_vec()))
        .add_section(
            "payload",
            vec![
                ("count".to_string(), VsfType::u4(0xBEEF)),
                ("label".to_string(), VsfType::a(vsf::Ascii::lit("octopus"))),
            ],
        )
        .build()
        .expect("signed_only doc must build");
    let signed = vsf::verification::sign_file(unsigned, &secret).expect("sign_file");
    read_verified(&signed, Some(pubkey)).expect("signed fixture must verify");
    std::fs::write("/tmp/accept_signed.vsf", &signed).expect("write /tmp/accept_signed.vsf");
}

#[cfg(feature = "crypto")]
#[test]
fn signed_round_trip_checks_signer() {
    use ed25519_dalek::SigningKey;

    // A deterministic keypair for the test.
    let signing_key = SigningKey::from_bytes(&[7u8; 32]);
    let pubkey: [u8; 32] = signing_key.verifying_key().to_bytes();
    let secret: [u8; 32] = signing_key.to_bytes();

    // Build an unsigned doc carrying the signer pubkey (ke) + a ge placeholder, then fill the header-level signature with sign_file.
    let unsigned = VsfBuilder::new()
        .signed_only(VsfType::ke(pubkey.to_vec()))
        .add_section(
            "payload",
            vec![
                ("count".to_string(), VsfType::u4(0xBEEF)),
                ("label".to_string(), VsfType::a(vsf::Ascii::lit("octopus"))),
            ],
        )
        .build()
        .expect("signed_only doc must build");

    let signed =
        vsf::verification::sign_file(unsigned, &secret).expect("sign_file must fill the signature");

    // read_verified with the correct signer passes.
    read_verified(&signed, Some(pubkey)).expect("correct signer must pass read_verified");

    // And with no expected signer it still passes (signature itself is valid).
    read_verified(&signed, None).expect("valid signature with no pin must pass");

    // A wrong expected signer must be rejected as untrusted.
    let wrong = [9u8; 32];
    let err = read_verified(&signed, Some(wrong))
        .expect_err("wrong signer key must be rejected");
    assert!(
        err.contains("untrusted"),
        "wrong-signer rejection must name the reason, got: {err}"
    );

    // The section still reads back thru parse_document under the correct signer.
    let schema = SectionSchema::new("payload")
        .field("count", TypeConstraint::AnyUnsigned)
        .field("label", TypeConstraint::AnyString);
    let parsed = vsf::schema::SectionBuilder::parse_document(schema, &signed, Some(pubkey))
        .expect("parse_document must read a signed, verified section");
    let count: u16 = parsed.get_value("count").expect("count present in signed doc");
    assert_eq!(count, 0xBEEF);
}

/// A pinned-signer read must FAIL on an unsigned (hb-only) document — stripping ke/ge cannot demote the check to integrity-only.
#[test]
fn pinned_signer_rejects_unsigned_document() {
    let doc = vsf::VsfBuilder::new()
        .creation_time_oscillations(vsf::eagle_time_oscillations())
        .add_section("data", vec![("x".to_string(), vsf::VsfType::u(7, false))])
        .build()
        .unwrap();
    // Unpinned read: fine (hb verifies).
    assert!(vsf::verification::read_verified(&doc, None).is_ok());
    // Pinned read: must refuse the unsigned doc.
    let err = vsf::verification::read_verified(&doc, Some([0x42; 32])).unwrap_err();
    assert!(err.contains("unsigned"), "unexpected error: {err}");
}

/// A multi-scheme header: two eggs reserved, filled by a closure over the file hash, verified through the Ed25519 anchor by `read_verified` and handed up whole by `header_eggs`.
#[cfg(feature = "crypto")]
#[test]
fn multi_scheme_header_round_trips_and_anchors_on_ed25519() {
    use ed25519_dalek::{Signer, SigningKey};
    use vsf::eggs::{Egg, SCHEME_ED25519};
    let signing_key = SigningKey::from_bytes(&[9u8; 32]);
    let pubkey: [u8; 32] = signing_key.verifying_key().to_bytes();
    // Slot 0: Ed25519 (64). Slot 1: a stand-in second scheme, 100 bytes — vsf reserves what it is told and verifies only the anchor.
    let unsigned = VsfBuilder::new()
        .signed_only_eggs(VsfType::ke(pubkey.to_vec()), &[(SCHEME_ED25519, 64), (1, 100)])
        .creation_time_oscillations(vsf::eagle_time_oscillations())
        .add_section("payload", vec![("x".to_string(), VsfType::u(7, false))])
        .build()
        .expect("signed_only_eggs doc must build");
    let signed = vsf::verification::sign_file_with(unsigned, |file_hash| {
        vec![
            Egg { scheme: SCHEME_ED25519, sig: signing_key.sign(file_hash).to_bytes().to_vec() },
            Egg { scheme: 1, sig: vec![0xAB; 100] },
        ]
    })
    .expect("sign_file_with");
    read_verified(&signed, Some(pubkey)).expect("gm header verifies through its Ed25519 anchor");
    let (signer, eggs, _hash) = vsf::verification::header_eggs(&signed).expect("header_eggs");
    assert_eq!(signer, pubkey);
    assert_eq!(eggs.len(), 2);
    assert_eq!(eggs[1].sig, vec![0xAB; 100], "non-anchor eggs are handed up untouched for the caller's policy");
    // Tampering anywhere breaks the anchor.
    let mut t = signed.clone();
    let last = t.len() - 1;
    t[last] ^= 1;
    assert!(read_verified(&t, Some(pubkey)).is_err());
    // A wrong-length egg cannot be patched into the reserved slot.
    let unsigned2 = VsfBuilder::new()
        .signed_only_eggs(VsfType::ke(pubkey.to_vec()), &[(SCHEME_ED25519, 64), (1, 100)])
        .add_section("payload", vec![])
        .build()
        .unwrap();
    assert!(vsf::verification::sign_file_with(unsigned2, |h| vec![
        Egg { scheme: SCHEME_ED25519, sig: signing_key.sign(h).to_bytes().to_vec() },
        Egg { scheme: 1, sig: vec![0; 99] },
    ])
    .is_err());
}

/// Security audit VSF-14: signature verification is strict.
/// Under the identity point as public key, R = identity and s = 0 satisfy the cofactorless equation for EVERY message, so the plain `verify` accepted that forgery; `verify_strict` refuses a small-order key or R.
/// The identity's non-canonical encoding (y = p + 1) as R is refused too, and an honest signature still verifies.
#[cfg(feature = "crypto")]
#[test]
fn small_order_key_and_non_canonical_r_are_refused() {
    use ed25519_dalek::{Signature, SigningKey, Verifier, VerifyingKey};
    use vsf::eggs::{Egg, SCHEME_ED25519};
    use vsf::verification::{compute_provenance_hash, fill_provenance_hash, fill_signature, header_eggs, sign_file, sign_file_with, verify_file_signature};

    // The identity point, canonical: y = 1.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    // The identity again, non-canonical: y = p + 1 = 2^255 - 18.
    let mut non_canonical = [0xFFu8; 32];
    non_canonical[0] = 0xEE;
    non_canonical[31] = 0x7F;
    // R as given, s = 0.
    let forge = |r: [u8; 32]| -> [u8; 64] {
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&r);
        sig
    };

    // The hole being closed: the lenient check takes the forgery over any message.
    let weak = VerifyingKey::from_bytes(&identity).expect("the identity decompresses");
    assert!(weak.verify(b"any message at all", &Signature::from_bytes(&forge(identity))).is_ok());

    let forged_ge = |sig: [u8; 64]| -> Vec<u8> {
        let mut doc = VsfBuilder::new()
            .signed_only(VsfType::ke(identity.to_vec()))
            .add_section("payload", vec![("x".to_string(), VsfType::u(7, false))])
            .build()
            .expect("doc must build");
        let hp = compute_provenance_hash(&doc).expect("hp");
        fill_provenance_hash(&mut doc, &hp).expect("fill hp");
        fill_signature(&mut doc, &sig).expect("fill ge");
        doc
    };

    // Plain `ge`, small-order key with small-order R.
    let doc = forged_ge(forge(identity));
    is_original(&doc).expect("the forged document is otherwise well formed");
    assert_eq!(verify_file_signature(&doc), Ok(false));
    assert!(read_verified(&doc, None).is_err());
    assert!(read_verified(&doc, Some(identity)).is_err());

    // Plain `ge`, non-canonical R.
    let doc = forged_ge(forge(non_canonical));
    assert_eq!(verify_file_signature(&doc), Ok(false));
    assert!(read_verified(&doc, Some(identity)).is_err());

    // Multi-scheme `gm`: the Ed25519 anchor is held to the same rule.
    let unsigned = VsfBuilder::new()
        .signed_only_eggs(VsfType::ke(identity.to_vec()), &[(SCHEME_ED25519, 64)])
        .add_section("payload", vec![("x".to_string(), VsfType::u(7, false))])
        .build()
        .expect("gm doc must build");
    let signed = sign_file_with(unsigned, |_| vec![Egg { scheme: SCHEME_ED25519, sig: forge(identity).to_vec() }]).expect("the forged egg fits the slot");
    assert_eq!(header_eggs(&signed).unwrap_err(), "bad signature");
    assert_eq!(verify_file_signature(&signed), Ok(false));
    assert!(read_verified(&signed, Some(identity)).is_err());

    // An honest key and signature still verify, both slot kinds.
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let pubkey = key.verifying_key().to_bytes();
    let unsigned = VsfBuilder::new()
        .signed_only(VsfType::ke(pubkey.to_vec()))
        .add_section("payload", vec![("x".to_string(), VsfType::u(7, false))])
        .build()
        .expect("doc must build");
    let signed = sign_file(unsigned, &key.to_bytes()).expect("sign_file");
    assert_eq!(verify_file_signature(&signed), Ok(true));
    read_verified(&signed, Some(pubkey)).expect("an honest signature verifies strictly");
    let unsigned = VsfBuilder::new()
        .signed_only_eggs(VsfType::ke(pubkey.to_vec()), &[(SCHEME_ED25519, 64)])
        .add_section("payload", vec![("x".to_string(), VsfType::u(7, false))])
        .build()
        .expect("gm doc must build");
    let signed = sign_file_with(unsigned, |h| {
        use ed25519_dalek::Signer;
        vec![Egg { scheme: SCHEME_ED25519, sig: key.sign(h).to_bytes().to_vec() }]
    })
    .expect("sign_file_with");
    read_verified(&signed, Some(pubkey)).expect("an honest anchor verifies strictly");
}

/// Re-seal a hand-edited document: hp first, then hb over the file with hp filled, so the integrity checks pass and only the structure is on trial.
fn reseal(mut doc: Vec<u8>) -> Vec<u8> {
    let hp = vsf::verification::compute_provenance_hash(&doc).expect("hp");
    vsf::verification::fill_provenance_hash(&mut doc, &hp).expect("fill hp");
    let hb = vsf::verification::compute_file_hash(&doc).expect("hb");
    vsf::verification::write_file_hash(doc, &hb).expect("fill hb")
}

/// Security audit VSF-15: a header with no closing `>` decodes leniently to the same header as the closed one, so a verified read refuses it.
#[test]
fn verified_read_refuses_a_header_without_its_close() {
    // A header-only document (a zero-field section has no body): the only shape whose header can end without '>' and still decode.
    let doc = VsfBuilder::new().add_section("ping", vec![]).build().expect("ping builds");
    read_verified(&doc, None).expect("the builder's ping verifies");
    assert_eq!(*doc.last().unwrap(), b'>');

    let open = reseal(doc[..doc.len() - 1].to_vec());
    let (lenient, _) = vsf::VsfHeader::decode(&open).expect("the lenient decode takes it");
    assert_eq!(lenient.fields[0].name, "ping");
    assert_eq!(vsf::VsfHeader::decode_strict(&open).unwrap_err(), vsf::file_format::HEADER_UNCLOSED);
    assert_eq!(is_original(&open).unwrap_err(), vsf::file_format::HEADER_UNCLOSED);
    assert_eq!(verify_file_hash(&open).unwrap_err(), vsf::file_format::HEADER_UNCLOSED);
    assert_eq!(read_verified(&open, None).unwrap_err(), vsf::file_format::HEADER_UNCLOSED);
}

/// Security audit VSF-15: a body with a stray byte between fields is refused by every reader, `VsfSection::parse` among them (it stepped over the byte until 2026-12-09), and by a verified read.
#[test]
fn verified_read_refuses_a_stray_byte_in_a_section_body() {
    let doc = build_payload_doc();
    read_verified(&doc, None).expect("the builder's document verifies");
    let (_, header_end) = vsf::VsfHeader::decode(&doc).unwrap();
    assert_eq!(doc[header_end], b'[');
    assert_eq!(*doc.last().unwrap(), b']', "the payload body is the last thing in the file");

    // A space before the closing ']', and another between the first two fields.
    let mut stray = doc.clone();
    stray.insert(stray.len() - 1, b' ');
    let tampered = reseal(stray.clone());
    is_original(&tampered).expect("integrity holds: only the structure is on trial");
    let mut ptr = header_end;
    let err = vsf::VsfSection::parse(&tampered, &mut ptr).unwrap_err();
    assert!(err.contains("stray byte"), "the plain parse refuses it too since 2026-12-09: {err}");
    let err = read_verified(&tampered, None).unwrap_err();
    assert!(err.contains("stray byte"), "unexpected error: {err}");

    let mut ptr = header_end + 1;
    vsf::container::skip::skip_field(&stray, &mut ptr).expect("first field");
    stray.insert(ptr, b'#');
    let tampered = reseal(stray);
    let err = read_verified(&tampered, None).unwrap_err();
    assert!(err.contains("stray byte"), "unexpected error: {err}");
}

/// Security audit VSF-15: the strict body walk passes everything the builder writes — several sections, bulk `p` and `v` values, flags, multi-value fields, header-only entries.
#[test]
fn builder_documents_pass_the_strict_body_walk() {
    use vsf::types::BitPackedTensor;
    let samples: Vec<u16> = (0..64u16).collect();
    let doc = VsfBuilder::new()
        .add_section(
            "plane",
            vec![
                ("samples".to_string(), VsfType::p(BitPackedTensor::pack_u16(12, vec![8, 8], &samples))),
                ("sealed".to_string(), VsfType::v(b'e', vec![0xA5; 300])),
            ],
        )
        .add_section("empty", vec![])
        .add_section_direct({
            let mut s = vsf::VsfSection::new("meta");
            s.add_flag("hidden");
            s.add_field_multi("pair", vec![VsfType::u(1, false), VsfType::a(vsf::Ascii::lit("two"))]);
            s.add_field("digest", VsfType::hp(sample_digest().to_vec()));
            s
        })
        .build()
        .expect("mixed document builds");
    read_verified(&doc, None).expect("a builder document passes the strict walk");
    is_original(&doc).expect("provenance");
    verify_file_hash(&doc).expect("rolling hash");
}
