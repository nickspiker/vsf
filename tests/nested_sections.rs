//! Nested sections: a section as a value of a field of another section, `(name:[(field:value)…])`.
//!
//! Round trips thru the section API, the file builder and the schema layer; what a schema accepts and refuses; hostile input (truncated at every byte, unbalanced brackets, nesting as deep as the input is long) refused with an error and never a panic or a stack overflow; and the existing hashes covering nested bytes.

use vsf::file_format::{VsfHeader, VsfSection};
use vsf::schema::{SectionBuilder, SectionSchema, TypeConstraint, ValidationError};
use vsf::verification::read_verified;
use vsf::{parse, SectionEvent, VsfBuilder, VsfType};

fn hash(seed: u8) -> Vec<u8> {
    blake3::hash(&[seed]).as_bytes().to_vec()
}

/// The house rules' example: a `party_slots` section holding one `slot` section a slot.
fn party_slots(count: u8) -> VsfSection {
    let mut slots_section = VsfSection::new("party_slots");
    slots_section.add_field("round", VsfType::u3(7));
    for slot in 0..count {
        let mut slot_section = VsfSection::new("slot");
        slot_section.add_field("handle_hash", VsfType::hb(hash(slot)));
        slot_section.add_field("offer_x25519_pub", VsfType::kx(hash(slot ^ 0x80)));
        slots_section.add_nested_section(slot_section);
    }
    slots_section
}

fn slot_schema() -> SectionSchema {
    SectionSchema::new("slot").field("handle_hash", TypeConstraint::Blake3Rolling).field("offer_x25519_pub", TypeConstraint::X25519Key)
}

fn slots_schema() -> SectionSchema {
    SectionSchema::new("party_slots").field("round", TypeConstraint::AnyUnsigned).nested(slot_schema())
}

#[test]
fn a_section_nests_and_reads_back() {
    let section = party_slots(3);
    let bytes = section.encode();
    let mut ptr = 0;
    let back = VsfSection::parse(&bytes, &mut ptr).unwrap();
    assert_eq!(ptr, bytes.len());
    assert_eq!(back.uint("round"), Some(7));
    let slots: Vec<&VsfSection> = back.nested_sections("slot").collect();
    assert_eq!(slots.len(), 3);
    for (slot, nested) in slots.iter().enumerate() {
        assert_eq!(nested.name, "slot");
        assert_eq!(nested.bytes("handle_hash"), Some(&hash(slot as u8)[..]));
        assert_eq!(nested.bytes("offer_x25519_pub"), Some(&hash(slot as u8 ^ 0x80)[..]));
    }
    assert_eq!(back.nested_section("slot").unwrap().bytes("handle_hash"), Some(&hash(0)[..]));
    assert!(back.nested_section("absent").is_none());
    // Byte for byte the same when written again.
    assert_eq!(back.encode(), bytes);
}

#[test]
fn the_wire_form_is_a_section_in_value_position() {
    let mut inner = VsfSection::new("slot");
    inner.add_field("port", VsfType::u3(9));
    let mut outer = VsfSection::new("slots");
    outer.add_nested_section(inner);
    outer.add_nested_section(VsfSection::new("slot"));
    // `[` `(` d"slot" `:` `[` `(` d"port" `:` u3 9 `)` `]` `)` `(` d"slot" `:` `[` `]` `)` `]`: an empty nested section is written, as `[]`.
    assert_eq!(outer.encode(), b"[(d3\x04slot:[(d3\x04port:u3\x09)])(d3\x04slot:[])]");
    // Several in one field, comma separated, read the same way.
    let several = b"[(d3\x04slot:[(d3\x04port:u3\x09)],[],[(d3\x04port:u3\x0a)])]";
    let back = VsfSection::parse(several, &mut 0).unwrap();
    let ports: Vec<Option<u64>> = back.nested_sections("slot").map(|s| s.uint("port")).collect();
    assert_eq!(ports, [Some(9), None, Some(10)]);
    assert_eq!(back.encode(), several);
}

#[test]
fn three_levels_keep_their_order_and_their_values() {
    let mut leaf = VsfSection::new("leaf");
    leaf.add_field("n", VsfType::u4(1000));
    leaf.add_flag("ripe");
    let mut branch = VsfSection::new("branch");
    branch.add_field("before", VsfType::i3(-1));
    branch.add_nested_section(leaf.clone());
    branch.add_field("between", VsfType::a(vsf::Ascii::lit("octopus")));
    branch.add_nested_section(leaf);
    let tree = VsfSection::new("tree").nested(branch.clone()).field("after", VsfType::u0(true)).nested(branch);
    let bytes = tree.encode();
    let back = VsfSection::parse(&bytes, &mut 0).unwrap();
    assert_eq!(back.encode(), bytes);
    let names: Vec<&str> = back.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["branch", "after", "branch"]);
    let second = back.nested_sections("branch").nth(1).unwrap();
    let inner: Vec<&str> = second.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(inner, ["before", "leaf", "between", "leaf"]);
    assert_eq!(second.nested_sections("leaf").nth(1).unwrap().uint("n"), Some(1000));
    assert!(second.nested_section("leaf").unwrap().flag("ripe"));
    // The walk is the whole tree, flat: 1 + 2 + 4 sections open and close.
    let (mut opens, mut closes, mut values) = (0, 0, 0);
    for event in back.walk() {
        match event {
            SectionEvent::Open(..) => opens += 1,
            SectionEvent::Close => closes += 1,
            SectionEvent::Value(..) => values += 1,
            _ => {}
        }
    }
    assert_eq!((opens, closes, values), (7, 7, 1 + 2 * (2 + 2)));
}

#[test]
fn a_file_carries_nested_sections_under_its_existing_hashes() {
    let doc = VsfBuilder::new().creation_time_oscillations(1).content_hashes(true).add_section_direct(party_slots(2)).build().unwrap();
    let (header, header_end) = read_verified(&doc, None).unwrap();
    // One table-of-contents entry: the nested sections have none of their own, and count as fields of their parent.
    assert_eq!(header.fields.len(), 1);
    assert_eq!(header.fields[0].child_count, 3);
    let sections = header.sections(&doc, header_end).unwrap();
    assert_eq!(sections[0].nested_sections("slot").count(), 2);
    assert_eq!(header.primary_section(&doc, header_end).unwrap().name, "party_slots");

    // The lazy reader checks the section's content hash over the same bytes.
    let lazy = vsf::Document::open(&doc[..]).unwrap();
    let entry = lazy.entry("party_slots").unwrap();
    assert_eq!(lazy.content_hash_ok(entry).unwrap(), Some(true));
    assert_eq!(lazy.section(entry).unwrap().nested_sections("slot").count(), 2);
    // Its walk hands a nested section over whole, named by its field.
    let spans = lazy.fields(entry).unwrap();
    assert_eq!(spans.len(), 3);
    assert!(spans[1..].iter().all(|f| matches!(&f.values[0].kind, vsf::container::skip::ValueKind::Other(VsfType::section(n)) if n.name == "slot" && n.fields.len() == 2)));

    // A nested section's bytes are inside its parent's: changing one is caught by the file's hashes and by the section's.
    let needle = hash(1);
    let at = doc.windows(32).position(|w| w == &needle[..]).expect("the second slot's hash is in the file");
    let mut forged = doc.clone();
    forged[at + 5] ^= 1;
    assert!(read_verified(&forged, None).is_err());
    let lazy = vsf::Document::open(&forged[..]).unwrap();
    assert_eq!(lazy.content_hash_ok(lazy.entry("party_slots").unwrap()).unwrap(), Some(false));
}

#[test]
fn a_schema_builds_and_reads_nested_sections() {
    let schema = slots_schema();
    let mut builder = schema.build().set("round", 7u8).unwrap();
    for slot in 0..3u8 {
        let child = slot_schema().build().set("handle_hash", VsfType::hb(hash(slot))).unwrap().set("offer_x25519_pub", VsfType::kx(hash(slot ^ 0x80))).unwrap();
        builder = builder.add_nested(child).unwrap();
    }
    let bytes = builder.encode().unwrap();
    // The schema builder and the section API write the same bytes.
    assert_eq!(bytes, party_slots(3).encode());

    for parsed in [SectionBuilder::parse(schema.clone(), &bytes).unwrap(), SectionBuilder::parse_strict(schema.clone(), &bytes).unwrap()] {
        assert_eq!(parsed.get_value::<u8>("round").unwrap(), 7);
        let slots = parsed.get_nested("slot");
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[2].bytes("handle_hash"), Some(&hash(2)[..]));
        assert_eq!(parsed.encode().unwrap(), bytes);
    }

    // Zero nested sections is valid: the kind is declared, not required.
    let none = schema.build().set("round", 1u8).unwrap().encode().unwrap();
    assert!(SectionBuilder::parse_strict(schema.clone(), &none).unwrap().get_nested("slot").is_empty());

    // In a verified file.
    let doc = VsfBuilder::new().add_section_direct(party_slots(3)).build().unwrap();
    assert_eq!(SectionBuilder::parse_document(schema, &doc, None).unwrap().get_nested("slot").len(), 3);
}

#[test]
fn a_schema_refuses_what_it_did_not_declare() {
    let schema = slots_schema();

    // A value of the wrong type inside a nested section.
    let mut wrong = VsfSection::new("party_slots");
    let mut slot = VsfSection::new("slot");
    slot.add_field("handle_hash", VsfType::u3(1));
    wrong.add_nested_section(slot);
    assert!(matches!(SectionBuilder::parse(schema.clone(), &wrong.encode()), Err(ValidationError::TypeConstraintViolation { .. })));

    // A nested section where the schema declares a number, and a number where it declares a nested section.
    let mut swapped = VsfSection::new("party_slots");
    swapped.add_nested_section(VsfSection::new("round").field("n", VsfType::u3(1)));
    assert!(matches!(SectionBuilder::parse(schema.clone(), &swapped.encode()), Err(ValidationError::TypeConstraintViolation { .. })));
    let mut flat = VsfSection::new("party_slots");
    flat.add_field("slot", VsfType::u3(1));
    assert!(matches!(SectionBuilder::parse(schema.clone(), &flat.encode()), Err(ValidationError::TypeConstraintViolation { .. })));

    // A nested section of a kind the schema does not declare: refused when strict, dropped otherwise.
    let mut extra = party_slots(1);
    extra.add_nested_section(VsfSection::new("stowaway").field("n", VsfType::u3(1)));
    let bytes = extra.encode();
    assert!(matches!(SectionBuilder::parse_strict(schema.clone(), &bytes), Err(ValidationError::UnknownField { .. })));
    let lenient = SectionBuilder::parse(schema.clone(), &bytes).unwrap();
    assert!(lenient.get_nested("stowaway").is_empty());
    assert_eq!(lenient.encode().unwrap(), party_slots(1).encode());

    // An unknown field inside a declared nested section, and an undeclared section nested a level further down: the same rule, at every level.
    for stray in [VsfType::u3(1), VsfType::section(VsfSection::new("deeper").field("n", VsfType::u3(1)).into())] {
        let mut slot = VsfSection::new("slot");
        slot.add_field("handle_hash", VsfType::hb(hash(0)));
        slot.add_field("offer_x25519_pub", VsfType::kx(hash(0x80)));
        slot.add_field("stray", stray);
        let mut outer = VsfSection::new("party_slots");
        outer.add_field("round", VsfType::u3(7));
        outer.add_nested_section(slot);
        let bytes = outer.encode();
        assert!(matches!(SectionBuilder::parse_strict(schema.clone(), &bytes), Err(ValidationError::UnknownField { .. })));
        let lenient = SectionBuilder::parse(schema.clone(), &bytes).unwrap();
        assert!(lenient.get_nested("slot")[0].get_field("stray").is_none());
        assert_eq!(lenient.encode().unwrap(), party_slots(1).encode());
    }

    // The builder refuses the same things as it is filled.
    assert!(schema.build().add_nested(SectionSchema::new("stowaway").build()).is_err());
    assert!(schema.build().add_nested_section(VsfSection::new("round")).is_err());
    assert!(schema.build().add_nested_section(VsfSection::new("slot").field("handle_hash", VsfType::u3(1))).is_err());
    assert!(schema.build().add_nested_section(VsfSection::new("slot").field("stray", VsfType::u3(1))).is_err());
}

#[test]
fn a_required_field_of_a_nested_section_is_required() {
    let mut slot = SectionSchema::new("slot").field("note", TypeConstraint::AsciiText);
    slot.fields.push(vsf::schema::FieldSchema::new("handle_hash", TypeConstraint::Blake3Rolling).required());
    let schema = SectionSchema::new("party_slots").nested(slot.clone());

    let mut bare = VsfSection::new("party_slots");
    bare.add_nested_section(VsfSection::new("slot"));
    assert!(matches!(SectionBuilder::parse(schema.clone(), &bare.encode()), Err(ValidationError::MissingField { .. })));
    assert!(matches!(schema.build().add_nested(slot.build()), Err(ValidationError::MissingField { .. })));

    let ok = schema.build().add_nested(slot.build().set("handle_hash", VsfType::hb(hash(0))).unwrap()).unwrap().encode().unwrap();
    assert_eq!(SectionBuilder::parse_strict(schema, &ok).unwrap().get_nested("slot").len(), 1);
}

/// Every reader that can meet a nested section, over one input: none may panic.
fn read_every_way(bytes: &[u8]) -> [bool; 4] {
    let value = std::panic::catch_unwind(|| parse(bytes, &mut 0).is_ok()).expect("the value parser panicked");
    let section = std::panic::catch_unwind(|| VsfSection::parse(bytes, &mut 0).is_ok()).expect("the section parser panicked");
    let lenient = std::panic::catch_unwind(|| SectionBuilder::parse(slots_schema(), bytes).is_ok()).expect("the schema parser panicked");
    let strict = std::panic::catch_unwind(|| SectionBuilder::parse_strict(slots_schema(), bytes).is_ok()).expect("the strict schema parser panicked");
    [value, section, lenient, strict]
}

#[test]
fn truncated_at_every_byte_is_an_error() {
    let bytes = party_slots(2).encode();
    assert_eq!(read_every_way(&bytes), [true; 4]);
    for cut in 0..bytes.len() {
        assert_eq!(read_every_way(&bytes[..cut]), [false; 4], "cut at {cut} of {}", bytes.len());
    }
    // And as a whole file: every truncation is refused by the verified read, and the header's own readers do not panic.
    let doc = VsfBuilder::new().add_section_direct(party_slots(2)).build().unwrap();
    for cut in 0..doc.len() {
        let piece = &doc[..cut];
        assert!(std::panic::catch_unwind(|| read_verified(piece, None).is_err()).expect("the verified read panicked"), "cut at {cut}");
        let _ = std::panic::catch_unwind(|| VsfHeader::decode(piece).map(|(h, end)| h.sections(piece, end).is_ok())).expect("the header reader panicked");
    }
}

#[test]
fn every_single_byte_changed_never_panics() {
    let bytes = party_slots(2).encode();
    for at in 0..bytes.len() {
        for change in [1u8, 0x20, 0x5b ^ 0x5d, 0xff] {
            let mut forged = bytes.clone();
            forged[at] ^= change;
            let _ = read_every_way(&forged);
        }
    }
}

#[test]
fn unbalanced_brackets_are_errors() {
    let field = b"(d3\x01a:u3\x01)";
    let cases: Vec<Vec<u8>> = vec![
        // A nested section that never closes, at one level and at two.
        [&b"[(d3\x01s:["[..], field, b")]"].concat(),
        [&b"[(d3\x01s:[(d3\x01t:["[..], field, b"])]"].concat(),
        // A field that never closes inside a nested section.
        b"[(d3\x01s:[(d3\x01a:u3\x01])]".to_vec(),
        // A close with nothing open, in value position.
        b"[(d3\x01s:])]".to_vec(),
        // A stray byte between a nested section's fields, and a second value with no comma inside a nested section.
        [&b"[(d3\x01s:["[..], field, b"!", field, b"])]"].concat(),
        b"[(d3\x01s:[(d3\x01t:[][])])]".to_vec(),
        // The far form (name, count, length) is not a nested section's form.
        b"[(d3\x01s:[d3\x01sn3\x00b3\x08])]".to_vec(),
        // A comma with no value after it, and a colon with none.
        b"[(d3\x01s:[(d3\x01a:u3\x01,)])]".to_vec(),
        b"[(d3\x01s:[(d3\x01a:)])]".to_vec(),
    ];
    for bytes in cases {
        let outcome = std::panic::catch_unwind(|| (parse(&bytes, &mut 0).is_ok(), VsfSection::parse(&bytes, &mut 0).is_ok())).expect("a reader panicked");
        assert_eq!(outcome, (false, false), "{:?}", String::from_utf8_lossy(&bytes));
    }
    // One more close than opens: the value ends at its own close and the pointer says where.
    let extra = b"[(d3\x01s:[])]]";
    let mut ptr = 0;
    assert!(parse(extra, &mut ptr).is_ok());
    assert_eq!(ptr, extra.len() - 1);
}

/// `levels` sections, each the only value of field `a` of the one outside it.
fn deep(levels: usize) -> Vec<u8> {
    let mut bytes = vec![b'['];
    for _ in 0..levels {
        bytes.extend_from_slice(b"(d3\x01a:[");
    }
    for _ in 0..levels {
        bytes.extend_from_slice(b"])");
    }
    bytes.push(b']');
    bytes
}

/// Depth is bounded only by the input's length. A reader that recursed a level would need a stack frame for each of these 2^18 levels, far past a test thread's stack; every step here is on an explicit stack instead.
#[test]
fn nesting_as_deep_as_the_input_is_long_costs_no_stack() {
    let levels = 1usize << 18;
    let bytes = deep(levels);

    let mut ptr = 0;
    let value = parse(&bytes, &mut ptr).unwrap();
    assert_eq!(ptr, bytes.len());
    // Written again, measured, compared, copied, printed, dated and dropped: none of it recurses over the data.
    assert_eq!(value.flatten(), bytes);
    assert_eq!(value.byte_len(), bytes.len());
    let copy = value.clone();
    assert!(copy == value);
    assert!(format!("{value:?}").len() < 1 << 10);
    assert_eq!(value.since().version, 11);
    let mut depth = 0usize;
    let mut deepest = 0usize;
    for event in value.as_section().unwrap().walk() {
        match event {
            SectionEvent::Open(..) => {
                depth += 1;
                deepest = if depth > deepest { depth } else { deepest };
            }
            SectionEvent::Close => depth -= 1,
            _ => {}
        }
    }
    assert_eq!((deepest, depth), (levels + 1, 0));
    drop(copy);
    drop(value);

    // As a section body, and thru a schema that declares one level of `a`: the level below it is an unknown field, refused when strict and removed otherwise, without being entered.
    let mut section = VsfSection::parse(&bytes, &mut 0).unwrap();
    assert_eq!(section.encode(), bytes);
    section.name = "root".into();
    let schema = SectionSchema::new("root").nested(SectionSchema::new("a").field("n", TypeConstraint::AnyUnsigned));
    assert!(matches!(SectionBuilder::parse_strict(schema.clone(), &bytes), Err(ValidationError::UnknownField { .. })));
    let lenient = SectionBuilder::parse(schema, &bytes).unwrap();
    assert_eq!(lenient.encode().unwrap(), b"[(d3\x01a:[])]");

    // Cut anywhere, or closed once too few: an error, and the half-built sections are dropped without recursion too.
    for cut in [bytes.len() - 1, bytes.len() - 2, bytes.len() / 2, bytes.len() / 2 + 3, levels * 7, 9] {
        assert!(parse(&bytes[..cut], &mut 0).is_err(), "cut at {cut}");
        assert!(VsfSection::parse(&bytes[..cut], &mut 0).is_err(), "cut at {cut}");
    }

    // In a whole file, verified and read back.
    let doc = VsfBuilder::new().add_section_direct(section).build().unwrap();
    let (header, header_end) = read_verified(&doc, None).unwrap();
    assert_eq!(header.sections(&doc, header_end).unwrap()[0].encode(), bytes);
}

/// The file's `y` counts what its nested sections hold: a value two levels down sets it as one at the top does.
#[test]
fn a_nested_value_sets_the_floor() {
    let mut inner = VsfSection::new("inner");
    inner.add_field("lang", VsfType::wl(vsf::Language::new(*b"eng")));
    let outer = VsfSection::new("outer").nested(VsfSection::new("middle").nested(inner));
    assert_eq!(outer.since().version, 11);
    let doc = VsfBuilder::new().add_section_direct(outer).build().unwrap();
    assert_eq!(VsfHeader::decode(&doc).unwrap().0.backward_compat, 11);
}

#[cfg(feature = "inspect")]
#[test]
fn the_inspector_prints_nested_sections_indented() {
    let mut leaf = VsfSection::new("leaf");
    leaf.add_field("n", VsfType::u3(5));
    let tree = VsfSection::new("tree").field("top", VsfType::u3(1)).nested(VsfSection::new("branch").field("mid", VsfType::u3(2)).nested(leaf));
    let doc = VsfBuilder::new().add_section_direct(tree.clone()).build().unwrap();
    let shown = vsf::inspect::strip_ansi(&vsf::inspect::inspect_vsf(&doc).unwrap());
    let column = |needle: &str| shown.lines().find_map(|l| l.find(needle)).unwrap_or_else(|| panic!("{needle} not shown in:\n{shown}"));
    // Each level sits further in than the one that holds it.
    assert!(column("top") < column("mid") && column("mid") < column("n "), "{shown}");
    assert!(shown.contains("branch") && shown.contains("leaf"), "{shown}");

    let literal = vsf::inspect::strip_ansi(&vsf::inspect::format_value_literal(&VsfType::section(tree.into())));
    assert_eq!(literal, "[\n  (d3⦉3⦊top : u3⦉1⦊)\n  (d3⦉6⦊branch : [\n    (d3⦉3⦊mid : u3⦉2⦊)\n    (d3⦉4⦊leaf : [\n      (d3⦉1⦊n : u3⦉5⦊)\n    ])\n  ])\n]");

    // A hostile depth prints in space proportional to the input, and without recursion.
    let value = parse(&deep(1 << 14), &mut 0).unwrap();
    let literal = vsf::inspect::format_value_literal(&value);
    assert!(literal.len() < (1 << 14) * (1 << 9));
}
