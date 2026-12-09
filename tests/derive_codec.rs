//! `#[derive(Vsf)]` contract tests: byte-identity against a hand-built section (the migration guarantee — converting a codec must not move the wire), round-trip fidelity, the additive/total reader rules, and the required-field Err.
#![cfg(feature = "derive")]

use vsf::types::EtType;
use vsf::{Vsf, VsfSection, VsfType};

#[derive(Vsf, Debug, PartialEq, Default, Clone)]
#[vsf(section = "depart_req")]
struct DepartReq {
    #[vsf(eagle, name = "t")]
    t: i64,
    #[vsf(kind = "ge", name = "cs")]
    cs: Vec<u8>,
    #[vsf(name = "it")]
    it: Option<u64>,
    #[vsf(kind = "hp", name = "wc")]
    wc: Option<[u8; 32]>,
}

#[test]
fn derive_bytes_match_the_hand_built_section() {
    let req = DepartReq { t: 123_456_789, cs: vec![7u8; 64], it: Some(1), wc: Some([9u8; 32]) };
    let derived = req.to_section().encode();
    // The hand-built twin, exactly as network/fgtw/protocol.rs builds it today.
    let mut hand = VsfSection::new("depart_req");
    hand.add_field("t", VsfType::e(EtType::e6(123_456_789)));
    hand.add_field("cs", VsfType::ge(vec![7u8; 64]));
    hand.add_field("it", VsfType::u(1, false));
    hand.add_field("wc", VsfType::hp(vec![9u8; 32]));
    assert_eq!(derived, hand.encode(), "derive output must be byte-identical to the hand codec — the migration guarantee");
}

#[test]
fn derive_round_trips_and_optionals_are_total() {
    let full = DepartReq { t: -5, cs: vec![1, 2, 3], it: Some(255), wc: Some([4u8; 32]) };
    let bytes = full.to_section().encode();
    let mut ptr = 0;
    let sec = VsfSection::parse(&bytes, &mut ptr).unwrap();
    assert_eq!(DepartReq::from_section(&sec).unwrap(), full);

    // Optionals absent → None; a legacy section (pre-intent build) parses clean.
    let minimal = DepartReq { t: 9, cs: vec![5], it: None, wc: None };
    let bytes = minimal.to_section().encode();
    let mut ptr = 0;
    let sec = VsfSection::parse(&bytes, &mut ptr).unwrap();
    let got = DepartReq::from_section(&sec).unwrap();
    assert_eq!(got, minimal);
    // Unknown extra fields skip (a NEWER sender): additive both directions.
    let mut future = minimal.to_section();
    future.add_field("brand_new", VsfType::u(3, false));
    let bytes = future.encode();
    let mut ptr = 0;
    let sec = VsfSection::parse(&bytes, &mut ptr).unwrap();
    assert_eq!(DepartReq::from_section(&sec).unwrap(), minimal);
}

#[test]
fn missing_required_field_is_one_err_not_a_panic() {
    let mut sec = VsfSection::new("depart_req");
    sec.add_field("cs", VsfType::ge(vec![1]));
    let err = DepartReq::from_section(&sec).unwrap_err();
    assert!(err.contains('t'), "the error names the missing field: {err}");
}

#[derive(Vsf, Debug, PartialEq, Default)]
#[vsf(section = "m")]
struct Repeats {
    #[vsf(eagle, name = "wt")]
    woven: Vec<i64>,
    // ascii: the derive-feature test build carries no Huffman codebook; the x path is photon's (text feature) and the attr is the point under test either way.
    #[vsf(ascii, name = "md")]
    dests: Vec<String>,
    armed: bool,
}

#[test]
fn repeated_fields_and_flags() {
    let m = Repeats { woven: vec![10, -20], dests: vec!["a".into(), "b".into()], armed: true };
    let bytes = m.to_section().encode();
    let mut ptr = 0;
    let sec = VsfSection::parse(&bytes, &mut ptr).unwrap();
    assert_eq!(Repeats::from_section(&sec).unwrap(), m);
    // Empty vecs + false flag encode NO FIELDS (additive). A fieldless section body is ZERO bytes by design (the header TOC declares it — the ping idiom), so the bare-body round trip goes thru encode_encrypted, the sealed form that carries the name+counts itself (exactly how pongsec travels).
    let empty = Repeats::default();
    assert!(empty.to_section().encode().is_empty(), "fieldless body encodes empty — header-declared");
    let bytes = empty.to_section().encode_encrypted();
    let mut ptr = 0;
    let sec = VsfSection::parse(&bytes, &mut ptr).unwrap();
    assert_eq!(Repeats::from_section(&sec).unwrap(), empty);
}

#[test]
fn a_present_field_of_the_wrong_type_is_an_err_never_dropped() {
    // An optional field present with another type: until 2026-12-09 this read as None.
    let mut sec = VsfSection::new("depart_req");
    sec.add_field("t", VsfType::e(vsf::types::EtType::e6(5)));
    sec.add_field("cs", VsfType::ge(vec![1]));
    sec.add_field("it", VsfType::ge(vec![9]));
    let err = DepartReq::from_section(&sec).unwrap_err();
    assert!(err.contains("it"), "the error names the mistyped field: {err}");
    // Absent stays None.
    let mut sec = VsfSection::new("depart_req");
    sec.add_field("t", VsfType::e(vsf::types::EtType::e6(5)));
    sec.add_field("cs", VsfType::ge(vec![1]));
    assert_eq!(DepartReq::from_section(&sec).unwrap().it, None);
    // A repeated field with one element of another type: until 2026-12-09 the list came back one shorter.
    let mut sec = VsfSection::new("m");
    sec.add_field("wt", VsfType::e(vsf::types::EtType::e6(10)));
    sec.add_field("wt", VsfType::ge(vec![1]));
    let err = Repeats::from_section(&sec).unwrap_err();
    assert!(err.contains("wt"), "the error names the mistyped field: {err}");
}

// ── Nested sections: a field whose type is another derived struct. ──

#[derive(Vsf, Debug, PartialEq, Default, Clone)]
#[vsf(section = "offer")]
struct Offer {
    #[vsf(kind = "hb")]
    handle_hash: [u8; 32],
    port: u16,
    #[vsf(ascii)]
    note: Option<String>,
}

#[derive(Vsf, Debug, PartialEq, Default, Clone)]
#[vsf(section = "slot")]
struct Slot {
    seat: u8,
    offer: Offer,
    counter: Option<Offer>,
}

#[derive(Vsf, Debug, PartialEq, Default, Clone)]
#[vsf(section = "party")]
struct Party {
    round: u32,
    #[vsf(name = "slot")]
    slots: Vec<Slot>,
    host: Option<Offer>,
    open: bool,
}

fn offer(seed: u8) -> Offer {
    Offer { handle_hash: [seed; 32], port: 4000 + seed as u16, note: (seed & 1 == 1).then(|| format!("note {seed}")) }
}

fn party() -> Party {
    Party {
        round: 7,
        slots: vec![Slot { seat: 0, offer: offer(1), counter: None }, Slot { seat: 1, offer: offer(2), counter: Some(offer(3)) }, Slot { seat: 2, offer: offer(4), counter: None }],
        host: Some(offer(5)),
        open: true,
    }
}

fn reparse(section: &VsfSection) -> VsfSection {
    let bytes = section.encode();
    let mut ptr = 0;
    let back = VsfSection::parse(&bytes, &mut ptr).unwrap();
    assert_eq!(ptr, bytes.len());
    back
}

#[test]
fn nested_structs_round_trip_as_nested_sections() {
    let p = party();
    let section = p.to_section();
    // The wire is nested sections named by their fields: three `slot`s in order, each holding an `offer`, the second a `counter` too.
    let slots: Vec<&VsfSection> = section.nested_sections("slot").collect();
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[1].nested_section("counter").unwrap().uint("port"), Some(4003));
    assert!(slots[0].nested_section("counter").is_none());
    assert_eq!(section.nested_section("host").unwrap().name, "host");

    // Byte for byte what the section API writes by hand.
    let hand_offer = |name: &str, o: &Offer| {
        let mut s = VsfSection::new(name);
        s.add_field("handle_hash", VsfType::hb(o.handle_hash.to_vec()));
        s.add_field("port", VsfType::u(o.port as usize, false));
        if let Some(n) = &o.note {
            s.add_field("note", VsfType::a(vsf::Ascii::new(n.clone()).unwrap()));
        }
        s
    };
    let mut hand = VsfSection::new("party");
    hand.add_field("round", VsfType::u(7, false));
    for slot in &p.slots {
        let mut s = VsfSection::new("slot");
        s.add_field("seat", VsfType::u(slot.seat as usize, false));
        s.add_nested_section(hand_offer("offer", &slot.offer));
        if let Some(c) = &slot.counter {
            s.add_nested_section(hand_offer("counter", c));
        }
        hand.add_nested_section(s);
    }
    hand.add_nested_section(hand_offer("host", &p.host.clone().unwrap()));
    hand.add_field("open", VsfType::u0(true));
    assert_eq!(section.encode(), hand.encode());

    let back = reparse(&section);
    assert_eq!(Party::from_section(&back).unwrap(), p);
    assert_eq!(Party::from_section_strict(&back).unwrap(), p);

    // Absent optional and repeated nested sections are None and empty.
    let bare = Party { round: 1, slots: Vec::new(), host: None, open: false };
    let back = reparse(&bare.to_section());
    assert_eq!(Party::from_section_strict(&back).unwrap(), bare);
}

#[test]
fn a_missing_required_nested_section_is_an_err_not_a_panic() {
    // A slot with no `offer`.
    let mut slot = VsfSection::new("slot");
    slot.add_field("seat", VsfType::u(1, false));
    let err = Slot::from_section(&reparse(&slot)).unwrap_err();
    assert!(err.contains("offer"), "{err}");

    // A plain value where the nested section should be.
    slot.add_field("offer", VsfType::u(5, false));
    let err = Slot::from_section(&reparse(&slot)).unwrap_err();
    assert!(err.contains("offer"), "{err}");

    // A nested section that is present but lacks a required field of its own is an Err naming the path, in a plain, an optional and a repeated field alike: present and broken is never read as absent.
    let broken = || VsfSection::new("x").field("port", VsfType::u(9, false));
    let mut slot = Slot { seat: 1, offer: offer(1), counter: None }.to_section();
    slot.add_nested_section_as("counter", broken());
    let err = Slot::from_section(&reparse(&slot)).unwrap_err();
    assert!(err.contains("counter") && err.contains("handle_hash"), "{err}");

    let mut p = party().to_section();
    p.add_nested_section_as("slot", VsfSection::new("x").field("seat", VsfType::u(3, false)));
    let err = Party::from_section(&reparse(&p)).unwrap_err();
    assert!(err.contains("slot") && err.contains("offer"), "{err}");

    let mut slot = VsfSection::new("slot");
    slot.add_field("seat", VsfType::u(1, false));
    slot.add_nested_section_as("offer", broken());
    let err = Slot::from_section(&reparse(&slot)).unwrap_err();
    assert!(err.contains("offer") && err.contains("handle_hash"), "{err}");
}

#[test]
fn unknown_nested_kinds_follow_the_schema_readers_rule() {
    let p = party();
    // A nested section of a kind the struct does not declare, at the top and two levels down: passed over by the forgiving reader, refused by the strict one, as SectionBuilder::parse and parse_strict do.
    let mut top = p.to_section();
    top.add_nested_section(VsfSection::new("stowaway").field("n", VsfType::u(1, false)));
    let back = reparse(&top);
    assert_eq!(Party::from_section(&back).unwrap(), p);
    let err = Party::from_section_strict(&back).unwrap_err();
    assert!(err.contains("stowaway"), "{err}");

    let mut inner = offer(1).to_section();
    inner.add_nested_section(VsfSection::new("stowaway").field("n", VsfType::u(1, false)));
    let mut slot = VsfSection::new("slot");
    slot.add_field("seat", VsfType::u(0, false));
    slot.add_nested_section_as("offer", inner);
    let mut deep = VsfSection::new("party");
    deep.add_field("round", VsfType::u(7, false));
    deep.add_nested_section(slot);
    let back = reparse(&deep);
    assert_eq!(Party::from_section(&back).unwrap().slots[0].offer, offer(1));
    let err = Party::from_section_strict(&back).unwrap_err();
    assert!(err.contains("slot") && err.contains("offer") && err.contains("stowaway"), "{err}");

    // The hand-written schema path over the same bytes gives the same two answers.
    use vsf::schema::{SectionBuilder, SectionSchema, TypeConstraint};
    let offer_schema = |name: &str| SectionSchema::new(name).field("handle_hash", TypeConstraint::Blake3Rolling).field("port", TypeConstraint::AnyUnsigned).field("note", TypeConstraint::AsciiText);
    let schema = SectionSchema::new("party")
        .field("round", TypeConstraint::AnyUnsigned)
        .nested(SectionSchema::new("slot").field("seat", TypeConstraint::AnyUnsigned).nested(offer_schema("offer")).nested(offer_schema("counter")))
        .nested(offer_schema("host"))
        .field("open", TypeConstraint::AnyUnsigned);
    for bytes in [top.encode(), deep.encode()] {
        assert!(SectionBuilder::parse(schema.clone(), &bytes).is_ok());
        assert!(SectionBuilder::parse_strict(schema.clone(), &bytes).is_err());
    }
    assert!(SectionBuilder::parse_strict(schema, &p.to_section().encode()).is_ok());
}
