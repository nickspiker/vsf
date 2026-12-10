//! vsf refuses stray bytes (the owner, 2026-12-09): a byte inside a section that is neither a field's `(` nor the closing `]` is an error, and so are bytes after the `]` of a slice given as exactly one section.
//!
//! For each reader: a valid document still reads, and the same document with one stray byte before the first field, between two fields, after the last field and after the `]` is refused.
//! Nested sections are held to the same four places.
//! No writer produces such bytes: every case here is made by inserting a byte into what a writer wrote.

use std::cell::Cell;
use vsf::container::skip::{skip_field, skip_section, skip_section_exact, ValueKind};
use vsf::container::{ByteSource, Document, SourceError};
use vsf::file_format::{VsfHeader, VsfSection};
use vsf::schema::{SectionBuilder, SectionSchema, TypeConstraint};
use vsf::verification::read_verified;
use vsf::{VsfBuilder, VsfType};

/// The bytes tried at every place: a space and a newline (what the schema reader once stepped over), a zero, a printable byte that is no marker, and G#FF.
const STRAYS: [u8; 5] = [b' ', b'\n', 0, b'#', 0xFF];

/// A section with a plain field, a field of several values, a flag, a field holding two nested sections (one of them holding a section of its own) and a last plain field.
fn sample() -> VsfSection {
    let mut deeper = VsfSection::new("deeper");
    deeper.add_field("depth", VsfType::u3(2));
    deeper.add_field("more", VsfType::u3(3));
    let mut slot_zero = VsfSection::new("slot");
    slot_zero.add_field("port", VsfType::u4(41641));
    slot_zero.add_nested_section(deeper);
    slot_zero.add_field("tail", VsfType::u3(9));
    let mut slot_one = VsfSection::new("slot");
    slot_one.add_field("port", VsfType::u4(8080));
    slot_one.add_field("tail", VsfType::u3(8));
    let mut section = VsfSection::new("sample");
    section.add_field("round", VsfType::u3(7));
    section.add_field_multi("pair", vec![VsfType::u3(1), VsfType::u3(2)]);
    section.add_flag("armed");
    section.add_nested_section(slot_zero);
    section.add_nested_section(slot_one);
    section.add_field("last", VsfType::u3(5));
    section
}

fn deeper_schema() -> SectionSchema {
    SectionSchema::new("deeper").field("depth", TypeConstraint::AnyUnsigned).field("more", TypeConstraint::AnyUnsigned)
}

fn slot_schema() -> SectionSchema {
    SectionSchema::new("slot").field("port", TypeConstraint::AnyUnsigned).field("tail", TypeConstraint::AnyUnsigned).nested(deeper_schema())
}

/// Every field of [`sample`] declared: what `parse_strict` needs.
fn full_schema() -> SectionSchema {
    SectionSchema::new("sample").field("round", TypeConstraint::AnyUnsigned).field("pair", TypeConstraint::AnyUnsigned).field("armed", TypeConstraint::Any).field("last", TypeConstraint::AnyUnsigned).nested(slot_schema())
}

/// Only some of them declared: the forgiving `parse` passes the unknown names, and still refuses a stray byte.
fn partial_schema() -> SectionSchema {
    SectionSchema::new("sample").field("round", TypeConstraint::AnyUnsigned).nested(slot_schema())
}

/// Where one stray byte goes inside a section body: before its first field, between its first two fields and after its last field.
/// `open` is the offset of the body's `[`; the first field is at `first`, which is `open + 1` in the near form and past the name and hints in the far form.
struct Places {
    before_first: usize,
    between: usize,
    after_last: usize,
    /// One past the body's `]`.
    end: usize,
}

fn places(bytes: &[u8], open: usize) -> Places {
    let mut ptr = open;
    vsf::container::skip::section_open(bytes, &mut ptr).expect("the section opens");
    let before_first = ptr;
    skip_field(bytes, &mut ptr).expect("a first field");
    let between = ptr;
    while bytes[ptr] == b'(' {
        skip_field(bytes, &mut ptr).expect("a field");
    }
    assert_eq!(bytes[ptr], b']');
    Places { before_first, between, after_last: ptr, end: ptr + 1 }
}

fn with_stray(bytes: &[u8], at: usize, stray: u8) -> Vec<u8> {
    let mut out = bytes.to_vec();
    out.insert(at, stray);
    out
}

/// The spans `start..end` of every nested section in `bytes`, at every depth, outermost first.
fn nested_spans(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut open = vec![0usize];
    while let Some(start) = open.pop() {
        let mut ptr = start + 1;
        while bytes[ptr] == b'(' {
            let field = skip_field(bytes, &mut ptr).expect("a field");
            for value in field.values {
                if let ValueKind::Other(VsfType::section(_)) = value.kind {
                    spans.push((value.start, value.end));
                    open.push(value.start);
                }
            }
        }
    }
    spans
}

/// The readers that are handed exactly one section and so refuse bytes after its `]` too.
fn exact_readers() -> Vec<(&'static str, Box<dyn Fn(&[u8]) -> Result<(), String>>)> {
    vec![
        ("skip_section_exact", Box::new(|b: &[u8]| skip_section_exact(b).map(|_| ()).map_err(|e| e.to_string()))),
        ("SectionBuilder::parse", Box::new(|b: &[u8]| SectionBuilder::parse(partial_schema(), b).map(|_| ()).map_err(|e| e.to_string()))),
        ("SectionBuilder::parse_strict", Box::new(|b: &[u8]| SectionBuilder::parse_strict(full_schema(), b).map(|_| ()).map_err(|e| e.to_string()))),
        ("Document::section", Box::new(|b: &[u8]| in_a_document(b, |doc, entry| doc.section(entry).map(|_| ()).map_err(|e| e.to_string())))),
        ("Document::fields", Box::new(|b: &[u8]| in_a_document(b, |doc, entry| doc.fields(entry).map(|_| ()).map_err(|e| e.to_string())))),
    ]
}

/// The readers that take a pointer into a larger buffer: they stop at the `]` and say where, so bytes after it are the caller's.
fn pointer_readers() -> Vec<(&'static str, Box<dyn Fn(&[u8], &mut usize) -> Result<(), String>>)> {
    vec![
        ("VsfSection::parse", Box::new(|b: &[u8], p: &mut usize| VsfSection::parse(b, p).map(|_| ()))),
        ("skip_section", Box::new(|b: &[u8], p: &mut usize| skip_section(b, p).map(|_| ()).map_err(|e| e.to_string()))),
    ]
}

/// `body` as the one entry of a document: an entry whose span is exactly these bytes, as a table of contents names a section.
fn in_a_document(body: &[u8], read: impl Fn(&Document<Vec<u8>>, &vsf::file_format::HeaderField) -> Result<(), String>) -> Result<(), String> {
    let file = VsfBuilder::new().add_unboxed("sample", body.to_vec()).build().expect("the file builds");
    let doc = Document::open(file).map_err(|e| e.to_string())?;
    let entry = doc.entry("sample").expect("the entry").clone();
    assert_eq!(doc.span(&entry).1, body.len() as u64);
    read(&doc, &entry)
}

fn refused(reader: &str, place: &str, stray: u8, outcome: Result<(), String>) -> String {
    match outcome {
        Ok(()) => panic!("{reader} read a section with stray byte G#{stray:02X} {place}"),
        Err(e) => e,
    }
}

/// The error names the offset and the byte.
fn names(reader: &str, place: &str, error: &str, at: usize, stray: u8) {
    let wanted = format!("stray byte G#{stray:02X} at {at}");
    assert!(error.contains(&wanted), "{reader}, {place}: the error does not say `{wanted}`: {error}");
}

#[test]
fn near_form_every_reader_every_place() {
    let good = sample().encode();
    let at = places(&good, 0);
    assert_eq!(at.before_first, 1);
    assert_eq!(at.end, good.len());

    for (reader, read) in exact_readers() {
        read(&good).unwrap_or_else(|e| panic!("{reader} refused what the writer wrote: {e}"));
        for stray in STRAYS {
            for (place, offset) in [("before the first field", at.before_first), ("between fields", at.between), ("after the last field", at.after_last), ("after ']'", at.end)] {
                let error = refused(reader, place, stray, read(&with_stray(&good, offset, stray)));
                names(reader, place, &error, offset, stray);
            }
        }
    }

    for (reader, read) in pointer_readers() {
        let mut ptr = 0;
        read(&good, &mut ptr).unwrap_or_else(|e| panic!("{reader} refused what the writer wrote: {e}"));
        assert_eq!(ptr, good.len());
        for stray in STRAYS {
            for (place, offset) in [("before the first field", at.before_first), ("between fields", at.between), ("after the last field", at.after_last)] {
                let error = refused(reader, place, stray, read(&with_stray(&good, offset, stray), &mut 0));
                names(reader, place, &error, offset, stray);
            }
            // After the `]` the pointer stops and says where: the byte is not this section's, and the reader of the larger buffer answers for it.
            let mut ptr = 0;
            read(&with_stray(&good, at.end, stray), &mut ptr).unwrap_or_else(|e| panic!("{reader}: {e}"));
            assert_eq!(ptr, at.end);
        }
    }
}

#[test]
fn far_form_keeps_its_hints_and_nothing_else() {
    let good = sample().encode_far();
    let at = places(&good, 0);
    assert!(at.before_first > 1, "the far form has a name, a count and a length before its first field");
    assert_eq!(at.end, good.len());

    // The name, `n` and `b` are the format's own: they read. `SectionBuilder::parse` has never read the far form, so it is not in this list.
    let exact: Vec<_> = exact_readers().into_iter().filter(|(name, _)| !name.starts_with("SectionBuilder")).collect();
    for (reader, read) in &exact {
        read(&good).unwrap_or_else(|e| panic!("{reader} refused the far form: {e}"));
        for stray in STRAYS {
            // Before the name the byte is refused too, by whichever rule meets it first, so only the refusal is asserted there.
            refused(reader, "before the name", stray, read(&with_stray(&good, 1, stray)));
            for (place, offset) in [("after the hints", at.before_first), ("between fields", at.between), ("after the last field", at.after_last), ("after ']'", at.end)] {
                let error = refused(reader, place, stray, read(&with_stray(&good, offset, stray)));
                names(reader, place, &error, offset, stray);
            }
        }
    }
    for (reader, read) in pointer_readers() {
        let mut ptr = 0;
        read(&good, &mut ptr).unwrap_or_else(|e| panic!("{reader} refused the far form: {e}"));
        assert_eq!(ptr, good.len());
        for stray in STRAYS {
            refused(reader, "before the name", stray, read(&with_stray(&good, 1, stray), &mut 0));
            for (place, offset) in [("after the hints", at.before_first), ("between fields", at.between), ("after the last field", at.after_last)] {
                let error = refused(reader, place, stray, read(&with_stray(&good, offset, stray), &mut 0));
                names(reader, place, &error, offset, stray);
            }
        }
    }

    // Hints of another type are not the far form: a count where the length goes is refused.
    let mut ptr = 0;
    let name_end = {
        let mut p = 1;
        vsf::parse(&good, &mut p).expect("the name");
        p
    };
    let mut twice = good[..name_end].to_vec();
    twice.extend_from_slice(&VsfType::n(6).flatten());
    twice.extend_from_slice(&VsfType::n(6).flatten());
    twice.extend_from_slice(&good[at.before_first..]);
    assert!(skip_section(&twice, &mut ptr).is_err());
    assert!(VsfSection::parse(&twice, &mut 0).is_err());
}

#[test]
fn nested_sections_every_reader_every_place() {
    let good = sample().encode();
    let spans = nested_spans(&good);
    assert_eq!(spans.len(), 3, "two slots and the section inside the first");

    for (start, end) in spans {
        let at = places(&good, start);
        assert_eq!(at.end, end);
        let wheres = [("before a nested section's first field", at.before_first), ("between a nested section's fields", at.between), ("after a nested section's last field", at.after_last), ("after a nested section's ']'", at.end)];
        for stray in STRAYS {
            for (place, offset) in wheres {
                let bad = with_stray(&good, offset, stray);
                for (reader, read) in exact_readers() {
                    refused(reader, place, stray, read(&bad));
                }
                for (reader, read) in pointer_readers() {
                    refused(reader, place, stray, read(&bad, &mut 0));
                }
                // The value parser, which reads a nested section wherever a value is read.
                assert!(vsf::parse(&bad, &mut 0).is_err(), "the value parser read stray byte G#{stray:02X} {place}");
            }
        }
    }
}

/// A source with no in-memory slice, so a section past the walk's window is read a step at a time (`Document::fields`' second path).
struct Remote {
    bytes: Vec<u8>,
    largest: Cell<usize>,
}

impl ByteSource for Remote {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        self.largest.set(self.largest.get().max(buf.len()));
        buf.copy_from_slice(&self.bytes[offset as usize..offset as usize + buf.len()]);
        Ok(())
    }
}

#[test]
fn windowed_walk_every_place() {
    // A section larger than the walk's window (2^16 bytes): a wrapped payload of 2^17 bytes between two small fields.
    let mut section = sample();
    section.add_field("bulk", VsfType::v(b'r', vec![0x5A; 1 << 17]));
    section.add_field("end", VsfType::u3(1));
    let good = section.encode();
    let at = places(&good, 0);

    let read = |body: &[u8]| -> Result<usize, String> {
        let file = VsfBuilder::new().add_unboxed("sample", body.to_vec()).build().expect("the file builds");
        let remote = Remote { bytes: file, largest: Cell::new(0) };
        let doc = Document::open(&remote).map_err(|e| e.to_string())?;
        let entry = doc.entry("sample").expect("the entry").clone();
        let fields = doc.fields(&entry).map_err(|e| e.to_string())?;
        assert!(remote.largest.get() < 1 << 17, "the walk read the bulk payload");
        Ok(fields.len())
    };

    assert_eq!(read(&good).expect("the windowed walk reads what the writer wrote"), section.fields.len());
    for stray in STRAYS {
        for (place, offset) in [("before the first field", at.before_first), ("between fields", at.between), ("after the last field", at.after_last), ("after ']'", at.end)] {
            match read(&with_stray(&good, offset, stray)) {
                Ok(_) => panic!("the windowed walk read stray byte G#{stray:02X} {place}"),
                Err(e) => assert!(e.contains("stray"), "{place}: {e}"),
            }
        }
    }
}

/// Forgiving means unknown field NAMES pass: the forgiving reader drops them and keeps the rest, and it is the bytes it does not forgive.
#[test]
fn forgiving_parse_passes_unknown_names_only() {
    let good = sample().encode();
    let parsed = SectionBuilder::parse(partial_schema(), &good).expect("unknown names pass");
    assert!(parsed.get("round").is_ok());
    assert!(parsed.get("last").is_err(), "an undeclared field is dropped, not an error");
    assert_eq!(parsed.get_nested("slot").len(), 2);
    assert!(SectionBuilder::parse_strict(partial_schema(), &good).is_err(), "the strict reader refuses the unknown names");

    // The whitespace the schema reader once stepped over, in each place it did: between fields, after a field's name and after a value.
    let between = places(&good, 0).between;
    let name_end = {
        let mut p = 2;
        vsf::parse(&good, &mut p).expect("the first field's name");
        p
    };
    assert_eq!(good[name_end], b':');
    assert_eq!(good[between - 1], b')');
    for space in [b' ', b'\t', b'\n', b'\r'] {
        for offset in [between, name_end, between - 1] {
            let bad = with_stray(&good, offset, space);
            assert!(SectionBuilder::parse(partial_schema(), &bad).is_err(), "whitespace G#{space:02X} at {offset} was stepped over");
            assert!(SectionBuilder::parse_strict(full_schema(), &bad).is_err());
        }
    }
}

/// A whole file from the builder: every reader takes it, and its section entries span exactly their bodies.
#[test]
fn a_built_file_still_reads_everywhere() {
    let file = VsfBuilder::new().add_section_direct(sample()).add_section("second", vec![("n".to_string(), VsfType::u3(1))]).build().expect("the file builds");
    let (header, header_end) = read_verified(&file, None).expect("the verified read takes it");
    let sections = header.sections(&file, header_end).expect("every section reads");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0].fields.len(), sample().fields.len());

    let doc = Document::open(file.clone()).expect("the document opens");
    for entry in doc.entries().to_vec() {
        let section = doc.section(&entry).expect("the section reads");
        let fields = doc.fields(&entry).expect("the fields are located");
        assert_eq!(section.fields.len(), fields.len());
        let raw = doc.raw(&entry).expect("the body");
        skip_section_exact(&raw).expect("an entry's span is exactly its section");
    }
    let (decoded, _) = VsfHeader::decode(&file).expect("the header decodes");
    assert_eq!(SectionBuilder::parse_strict(full_schema(), &doc.raw(&decoded.fields[0]).unwrap()).expect("the schema reader takes the body").get_nested("slot").len(), 2);
}

/// The section inspector shows a stray byte where it is and stops there; it prints what the writer wrote without that line.
#[cfg(feature = "inspect")]
#[test]
fn the_inspector_shows_a_stray_byte() {
    let good = sample().encode();
    let at = places(&good, 0);
    let shown = vsf::inspect::strip_ansi(&vsf::inspect::inspect_section(&good).expect("the inspector prints it"));
    assert!(!shown.contains("stray byte"), "{shown}");
    for stray in STRAYS {
        for offset in [at.between, at.after_last] {
            let shown = vsf::inspect::strip_ansi(&vsf::inspect::inspect_section(&with_stray(&good, offset, stray)).expect("the inspector prints it"));
            assert!(shown.contains(&format!("stray byte G#{stray:02X} at {offset}")), "{shown}");
        }
    }
}

/// The key file loader reads a section's fields edge to edge and refuses a byte between them.
#[cfg(feature = "crypto")]
#[test]
fn the_key_loader_refuses_a_stray_byte() {
    use ed25519_dalek::SigningKey;
    let secret = SigningKey::from_bytes(&[7u8; 32]);
    let mut section = VsfSection::new("device_key");
    section.add_field("secret", VsfType::ke(secret.to_bytes().to_vec()));
    section.add_field("public", VsfType::ke(secret.verifying_key().to_bytes().to_vec()));
    // The loader reads a named body, so the far form (name, count, length) is the one a writer gives it.
    let good = section.encode_far();
    let at = places(&good, 0);

    let dir = std::env::temp_dir().join(format!("vsf-stray-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let load = |body: &[u8]| {
        let path = dir.join("key.vsf");
        std::fs::write(&path, VsfBuilder::new().add_unboxed("device_key", body.to_vec()).build().unwrap()).unwrap();
        vsf::decrypt::Keypair::load_from_vsf(&path).map(|_| ())
    };
    load(&good).expect("the loader reads what the writer wrote");
    for stray in STRAYS {
        for offset in [at.before_first, at.between, at.after_last] {
            let error = load(&with_stray(&good, offset, stray)).unwrap_err();
            assert!(error.contains(&format!("stray byte G#{stray:02X}")), "{error}");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

// Stray commas (the owner, 2026-12-09: "Refuse stray commas. hate those things."): a field is `(` name `)` or `(` name `:` value {`,` value} `)`, so a comma stands only between two values.
// Every case below is made by inserting or removing one comma in what a writer wrote.

/// A section whose fields of several values sit at every level: plain values at the top, inside a nested section and inside the section nested in that, and one field whose two values are themselves sections.
fn comma_sample() -> VsfSection {
    let mut deeper = VsfSection::new("deeper");
    deeper.add_field_multi("pair", vec![VsfType::u3(6), VsfType::u3(7)]);
    let mut slot = VsfSection::new("slot");
    slot.add_field_multi("pair", vec![VsfType::u4(41641), VsfType::u3(4), VsfType::u3(5)]);
    slot.add_nested_section(deeper);
    let twin = |n: u8| {
        let mut s = VsfSection::new("twin");
        s.add_field("n", VsfType::u3(n));
        VsfType::section(vsf::file_format::NestedSection::new(s))
    };
    let mut section = VsfSection::new("sample");
    section.add_field("round", VsfType::u3(7));
    section.add_field_multi("pair", vec![VsfType::u3(1), VsfType::u3(2), VsfType::u3(3)]);
    section.add_nested_section(slot);
    section.add_field_multi("twin", vec![twin(0), twin(1)]);
    section.add_field("last", VsfType::u3(5));
    section
}

fn comma_schema() -> SectionSchema {
    let deeper = SectionSchema::new("deeper").field("pair", TypeConstraint::AnyUnsigned);
    let slot = SectionSchema::new("slot").field("pair", TypeConstraint::AnyUnsigned).nested(deeper);
    let twin = SectionSchema::new("twin").field("n", TypeConstraint::AnyUnsigned);
    SectionSchema::new("sample").field("round", TypeConstraint::AnyUnsigned).field("pair", TypeConstraint::AnyUnsigned).field("last", TypeConstraint::AnyUnsigned).nested(slot).nested(twin)
}

/// The same schema with the top level's `pair` undeclared: the forgiving reader drops the field and still holds its commas to the grammar.
fn comma_schema_partial() -> SectionSchema {
    let deeper = SectionSchema::new("deeper").field("pair", TypeConstraint::AnyUnsigned);
    let slot = SectionSchema::new("slot").field("pair", TypeConstraint::AnyUnsigned).nested(deeper);
    SectionSchema::new("sample").field("round", TypeConstraint::AnyUnsigned).nested(slot)
}

/// One field of several values in `bytes`: where its first value starts (just past the `:`), where that value ends (the first comma) and where its last value ends (the `)`), and how deep it is nested.
#[derive(Debug, Clone, Copy)]
struct Multi {
    first: usize,
    comma: usize,
    close: usize,
    depth: usize,
}

/// Every field of two or more values in the section at `bytes[0]`, at every depth.
fn multis(bytes: &[u8]) -> Vec<Multi> {
    let mut found = Vec::new();
    let mut open = vec![(0usize, 0usize)];
    while let Some((start, depth)) = open.pop() {
        let mut ptr = start + 1;
        while bytes[ptr] == b'(' {
            let field = skip_field(bytes, &mut ptr).expect("a field");
            if field.values.len() > 1 {
                found.push(Multi { first: field.values[0].start, comma: field.values[0].end, close: field.values[field.values.len() - 1].end, depth });
            }
            for value in &field.values {
                if let ValueKind::Other(VsfType::section(_)) = value.kind {
                    open.push((value.start, depth + 1));
                }
            }
        }
    }
    found
}

/// The four ways a field's commas go wrong, each one comma inserted into or removed from `good`: the tampered bytes and the offset the error must name.
fn comma_cases(good: &[u8], m: Multi) -> Vec<(&'static str, Vec<u8>, usize)> {
    assert_eq!(good[m.first - 1], b':');
    assert_eq!(good[m.comma], b',');
    assert_eq!(good[m.close], b')');
    let mut missing = good.to_vec();
    missing.remove(m.comma);
    vec![
        // `(name:,v,v)`: the comma at the first value's place.
        ("a leading comma", with_stray(good, m.first, b','), m.first),
        // `(name:v,,v)`: the second of the two.
        ("a doubled comma", with_stray(good, m.comma, b','), m.comma + 1),
        // `(name:v,v,)`: the comma at the `)`'s old place.
        ("a trailing comma", with_stray(good, m.close, b','), m.close),
        // `(name:vv)`: the second value's first byte where the comma was.
        ("a missing comma", missing, m.comma),
    ]
}

fn comma_exact_readers() -> Vec<(&'static str, Box<dyn Fn(&[u8]) -> Result<(), String>>)> {
    vec![
        ("skip_section_exact", Box::new(|b: &[u8]| skip_section_exact(b).map(|_| ()).map_err(|e| e.to_string()))),
        ("SectionBuilder::parse", Box::new(|b: &[u8]| SectionBuilder::parse(comma_schema_partial(), b).map(|_| ()).map_err(|e| e.to_string()))),
        ("SectionBuilder::parse_strict", Box::new(|b: &[u8]| SectionBuilder::parse_strict(comma_schema(), b).map(|_| ()).map_err(|e| e.to_string()))),
        ("Document::section", Box::new(|b: &[u8]| in_a_document(b, |doc, entry| doc.section(entry).map(|_| ()).map_err(|e| e.to_string())))),
        ("Document::fields", Box::new(|b: &[u8]| in_a_document(b, |doc, entry| doc.fields(entry).map(|_| ()).map_err(|e| e.to_string())))),
        ("VsfSection::parse", Box::new(|b: &[u8]| VsfSection::parse(b, &mut 0).map(|_| ()))),
        ("skip_section", Box::new(|b: &[u8]| skip_section(b, &mut 0).map(|_| ()).map_err(|e| e.to_string()))),
        // The value parser reads a section wherever a value is read: the whole body as one nested section.
        ("the value parser", Box::new(|b: &[u8]| vsf::parse(b, &mut 0).map(|_| ()).map_err(|e| e.to_string()))),
    ]
}

/// The error names the offset of the comma, or of the byte standing where a comma is missing.
fn names_offset(reader: &str, case: &str, error: &str, at: usize) {
    assert!(error.contains(&format!(" at {at}")), "{reader}, {case}: the error does not name offset {at}: {error}");
}

#[test]
fn stray_commas_every_reader_every_level() {
    let good = comma_sample().encode();
    let all = multis(&good);
    assert_eq!(all.len(), 4, "pair at the top, twin, pair in slot, pair in deeper: {all:?}");
    assert!(all.iter().any(|m| m.depth == 2), "{all:?}");

    for (reader, read) in comma_exact_readers() {
        read(&good).unwrap_or_else(|e| panic!("{reader} refused the fields of several values a writer wrote: {e}"));
        for m in &all {
            for (case, bad, at) in comma_cases(&good, *m) {
                match read(&bad) {
                    Ok(()) => panic!("{reader} read {case} at depth {}", m.depth),
                    Err(e) => names_offset(reader, case, &e, at),
                }
            }
        }
    }

    // What the writers' values read back as, commas and all.
    let back = VsfSection::parse(&good, &mut 0).expect("it reads");
    assert_eq!(back.fields[1].values.len(), 3);
    assert_eq!(back.nested_sections("twin").count(), 2);
    let strict = SectionBuilder::parse_strict(comma_schema(), &good).expect("it reads");
    assert_eq!(strict.get("pair").expect("pair").len(), 3);
    assert_eq!(strict.get_nested("twin").len(), 2);
}

/// The two field readers themselves, handed one field.
#[test]
fn stray_commas_the_field_readers() {
    use vsf::file_format::VsfField;
    let mut field = VsfField::new("pair");
    for n in 0..3u8 {
        field.add_value(VsfType::u3(n));
    }
    let good = field.flatten();
    let name_end = {
        let mut p = 1;
        vsf::parse(&good, &mut p).expect("the name");
        p
    };
    // `(` name `:` u3 0 `,` u3 1 `,` u3 2 `)`: a u3 is three bytes.
    let m = Multi { first: name_end + 1, comma: name_end + 4, close: good.len() - 1, depth: 0 };

    let mut ptr = 0;
    assert_eq!(VsfField::parse(&good, &mut ptr).expect("VsfField::parse reads it").values.len(), 3);
    assert_eq!(ptr, good.len());
    let mut ptr = 0;
    assert_eq!(skip_field(&good, &mut ptr).expect("skip_field reads it").values.len(), 3);
    assert_eq!(ptr, good.len());

    for (case, bad, at) in comma_cases(&good, m) {
        match VsfField::parse(&bad, &mut 0) {
            Ok(_) => panic!("VsfField::parse read {case}"),
            Err(e) => names_offset("VsfField::parse", case, &e, at),
        }
        match skip_field(&bad, &mut 0) {
            Ok(_) => panic!("skip_field read {case}"),
            Err(e) => names_offset("skip_field", case, &e.to_string(), at),
        }
    }

    // A `:` with no value after it is no writer's either: a field with no values is `(` name `)`.
    let mut empty = good[..name_end + 1].to_vec();
    empty.push(b')');
    assert!(VsfField::parse(&empty, &mut 0).is_err());
    assert!(skip_field(&empty, &mut 0).is_err());
    let flag = VsfField::new("pair").flatten();
    assert_eq!(flag.len(), name_end + 1);
    assert!(VsfField::parse(&flag, &mut 0).expect("a flag reads").values.is_empty());
    assert!(skip_field(&flag, &mut 0).expect("a flag reads").values.is_empty());
}

#[test]
fn stray_commas_the_windowed_walk() {
    // Past the walk's window (2^16 bytes), so `Document::fields` reads a step at a time.
    let mut section = comma_sample();
    section.add_field("bulk", VsfType::v(b'r', vec![0x5A; 1 << 17]));
    section.add_field_multi("after", vec![VsfType::u3(1), VsfType::u3(2)]);
    let good = section.encode();
    let all = multis(&good);
    assert_eq!(all.len(), 5);

    let read = |body: &[u8]| -> Result<usize, String> {
        let file = VsfBuilder::new().add_unboxed("sample", body.to_vec()).build().expect("the file builds");
        let remote = Remote { bytes: file, largest: Cell::new(0) };
        let doc = Document::open(&remote).map_err(|e| e.to_string())?;
        let entry = doc.entry("sample").expect("the entry").clone();
        let fields = doc.fields(&entry).map_err(|e| e.to_string())?;
        assert!(remote.largest.get() < 1 << 17, "the walk read the bulk payload");
        Ok(fields.len())
    };

    assert_eq!(read(&good).expect("the windowed walk reads what the writer wrote"), section.fields.len());
    for m in all {
        for (case, bad, at) in comma_cases(&good, m) {
            match read(&bad) {
                Ok(_) => panic!("the windowed walk read {case} at depth {}", m.depth),
                // A nested section is read whole from a window of the source, so its offsets count from that window: only the top level's are the body's.
                Err(e) if m.depth == 0 => names_offset("the windowed walk", case, &e, at),
                Err(_) => {}
            }
        }
    }
}

/// Re-seal a hand-edited document: hp first, then hb over the file with hp filled, so the integrity checks pass and only the structure is on trial.
fn reseal(mut doc: Vec<u8>) -> Vec<u8> {
    let hp = vsf::verification::compute_provenance_hash(&doc).expect("hp");
    vsf::verification::fill_provenance_hash(&mut doc, &hp).expect("fill hp");
    let hb = vsf::verification::compute_file_hash(&doc).expect("hb");
    vsf::verification::write_file_hash(doc, &hb).expect("fill hb")
}

/// A verified read refuses a stray comma in any body, read or not, as it refuses a stray byte; and the header's own fields are held to the same grammar.
#[test]
fn stray_commas_a_verified_read_and_the_header() {
    let file = VsfBuilder::new().add_section_direct(comma_sample()).build().expect("the file builds");
    let (_, header_end) = read_verified(&file, None).expect("the verified read takes what the builder wrote");
    assert_eq!(file[header_end], b'[');
    assert_eq!(*file.last().unwrap(), b']', "the body is the last thing in the file");
    let body = &file[header_end..];
    for m in multis(body) {
        for (case, bad, at) in comma_cases(body, m) {
            let mut tampered = file[..header_end].to_vec();
            tampered.extend_from_slice(&bad);
            let tampered = reseal(tampered);
            vsf::verification::is_original(&tampered).expect("integrity holds: only the structure is on trial");
            match read_verified(&tampered, None) {
                Ok(_) => panic!("a verified read took {case} at depth {}", m.depth),
                Err(e) => names_offset("read_verified", case, &e, header_end + at),
            }
        }
    }

    // A stray byte inside a nested section, at any depth, is refused by the verified read too: it walks nested sections itself.
    for (start, _) in nested_spans(body) {
        let at = places(body, start);
        for offset in [at.before_first, at.after_last] {
            let mut tampered = file[..header_end].to_vec();
            tampered.extend_from_slice(&with_stray(body, offset, b' '));
            let error = read_verified(&reseal(tampered), None).expect_err("a verified read took a stray byte inside a nested section");
            names("read_verified", "inside a nested section", &error, header_end + offset, b' ');
        }
    }

    // The header's table of contents entry, `(name:o,b,n)`: found from the header's end, the last `(` before its `>`.
    assert_eq!(file[header_end - 1], b'>');
    let entry_open = file[..header_end].iter().rposition(|&b| b == b'(').expect("an entry");
    let mut ptr = entry_open;
    let entry = skip_field(&file, &mut ptr).expect("the entry is a field");
    assert_eq!(ptr, header_end - 1);
    assert_eq!(entry.values.len(), 3, "offset, length and count");
    let m = Multi { first: entry.values[0].start, comma: entry.values[0].end, close: entry.values[2].end, depth: 0 };
    for (case, bad, at) in comma_cases(&file, m) {
        match VsfHeader::decode(&bad) {
            Ok(_) => panic!("VsfHeader::decode read {case} in a header field"),
            Err(e) => names_offset("VsfHeader::decode", case, &e, at),
        }
        assert!(read_verified(&bad, None).is_err(), "a verified read took {case} in a header field");
        // The provenance hash's own walk of the header, which no decode stands in front of.
        match vsf::verification::compute_provenance_hash(&bad) {
            Ok(_) => panic!("the provenance walk read {case} in a header field"),
            Err(e) => names_offset("compute_provenance_hash", case, &e, at),
        }
    }
}

/// The section inspector prints a field of several values, and says where a stray comma is.
#[cfg(feature = "inspect")]
#[test]
fn stray_commas_the_inspector() {
    let good = comma_sample().encode();
    let shown = vsf::inspect::strip_ansi(&vsf::inspect::inspect_section(&good).expect("the inspector prints it"));
    assert!(!shown.contains("parse error"), "{shown}");
    for m in multis(&good) {
        for (case, bad, at) in comma_cases(&good, m) {
            let shown = vsf::inspect::strip_ansi(&vsf::inspect::inspect_section(&bad).expect("the inspector prints it"));
            assert!(shown.contains("parse error") && shown.contains(&format!(" at {at}")), "{case} at depth {}: {shown}", m.depth);
        }
    }
}

/// The key file loader reads a field by the same grammar: a field of several values reads (its first is the key), and a stray comma is refused.
#[cfg(feature = "crypto")]
#[test]
fn stray_commas_the_key_loader() {
    use ed25519_dalek::SigningKey;
    let secret = SigningKey::from_bytes(&[7u8; 32]);
    let mut section = VsfSection::new("device_key");
    section.add_field_multi("secret", vec![VsfType::ke(secret.to_bytes().to_vec()), VsfType::u3(1)]);
    section.add_field_multi("public", vec![VsfType::ke(secret.verifying_key().to_bytes().to_vec()), VsfType::u3(1)]);
    let good = section.encode_far();
    let mut open = 0;
    vsf::container::skip::section_open(&good, &mut open).expect("the far form opens");

    let dir = std::env::temp_dir().join(format!("vsf-stray-comma-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let load = |body: &[u8]| {
        let path = dir.join("key.vsf");
        std::fs::write(&path, VsfBuilder::new().add_unboxed("device_key", body.to_vec()).build().unwrap()).unwrap();
        vsf::decrypt::Keypair::load_from_vsf(&path).map(|_| ())
    };
    load(&good).expect("the loader reads a field of several values");
    let mut ptr = open;
    while good[ptr] == b'(' {
        let field = skip_field(&good, &mut ptr).expect("a field");
        let m = Multi { first: field.values[0].start, comma: field.values[0].end, close: field.values[1].end, depth: 0 };
        for (case, bad, _) in comma_cases(&good, m) {
            let error = match load(&bad) {
                Ok(()) => panic!("the key loader read {case}"),
                Err(e) => e,
            };
            assert!(error.contains("comma"), "{case}: {error}");
        }
    }
    // A field left open, `(secret:ke…` with no `)` before the next field, was read until 2026-12-09.
    let mut ptr = open;
    let first = skip_field(&good, &mut ptr).expect("a field");
    let mut unclosed = good.clone();
    unclosed.remove(first.values[1].end);
    assert!(load(&unclosed).is_err(), "the key loader read a field with no ')'");
    std::fs::remove_dir_all(&dir).unwrap();
}
