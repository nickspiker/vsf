//! Walk a section's bytes recording WHERE each value is, without materialising the big ones. The bulk types — bit-packed planes `p` and wrapped payloads `v` — are located from their headers alone; everything else is small and goes through the ordinary parser, which doubles as the skip.

use crate::decoding::helpers::decode_usize;
use crate::decoding::traits::DecodeError;
use crate::prelude::*;
use crate::types::packed_view::{packed_bytes, shape_elements};
use crate::types::VsfType;

/// What a value is, and where its payload bytes sit (offsets relative to the buffer the walk ran over).
#[derive(Debug, Clone, PartialEq)]
pub enum ValueKind {
    /// A bit-packed tensor: its header decoded, its samples left in place.
    Packed { bit_depth: u8, shape: Vec<usize>, data_start: usize, data_len: usize },
    /// Wrapped bytes under a codec/encryption code, left in place.
    Wrapped { code: u8, data_start: usize, data_len: usize },
    /// Anything else — small; parsed and returned.
    Other(VsfType),
}

/// One value's span inside the buffer: `start..end` is the whole encoding including its type marker.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueSpan {
    pub start: usize,
    pub end: usize,
    pub kind: ValueKind,
}

/// One field: its name and the spans of its values in order (a flag has none).
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSpan {
    pub name: String,
    pub values: Vec<ValueSpan>,
}

fn eof(what: &str) -> DecodeError {
    DecodeError::UnexpectedEofMsg(what.into())
}

// WHY/PROOF: every byte this module reads is untrusted file or network input — each `.get` and checked end below is the end-of-buffer test that turns a truncated or forged section into an Err instead of an out-of-bounds panic.
/// Advance past one value, locating a `p` or `v` payload without copying it.
pub fn skip_value(data: &[u8], ptr: &mut usize) -> Result<ValueKind, DecodeError> {
    skip_value_within(data, ptr, data.len())
}

/// `skip_value` over a window of a larger section: `limit` is where the section ends counted from the window's start, so a `p` or `v` payload may run past the bytes at hand (it is located, never read); everything else must be in `data`.
pub fn skip_value_within(data: &[u8], ptr: &mut usize, limit: usize) -> Result<ValueKind, DecodeError> {
    let start = *ptr;
    match data.get(*ptr).copied() {
        None => Err(eof("value")),
        Some(b'p') => {
            *ptr += 1;
            let ndim = decode_usize(data, ptr)?;
            if ndim > 64 {
                return Err(DecodeError::InvalidTensor(format!("{ndim}-dimensional bit-packed tensor")));
            }
            let bit_depth = *data.get(*ptr).ok_or_else(|| eof("bit depth"))?;
            *ptr += 1;
            if bit_depth == 0 {
                return Err(DecodeError::InvalidTensor("256-bit samples are reserved and unsupported".into()));
            }
            let mut shape = Vec::with_capacity(ndim);
            for _ in 0..ndim {
                shape.push(decode_usize(data, ptr)?);
            }
            let n = shape_elements(&shape).map_err(DecodeError::InvalidTensor)?;
            let data_len = packed_bytes(n, bit_depth).map_err(DecodeError::InvalidTensor)?;
            let data_start = *ptr;
            let end = data_start.checked_add(data_len).filter(|&e| e <= limit).ok_or_else(|| eof("bit-packed samples"))?;
            *ptr = end;
            Ok(ValueKind::Packed { bit_depth, shape, data_start, data_len })
        }
        Some(b'v') => {
            *ptr += 1;
            let code = *data.get(*ptr).ok_or_else(|| eof("wrapper code"))?;
            *ptr += 1;
            let bits = decode_usize(data, ptr)?;
            let data_len = bits.div_ceil(8);
            let data_start = *ptr;
            let end = data_start.checked_add(data_len).filter(|&e| e <= limit).ok_or_else(|| eof("wrapped payload"))?;
            *ptr = end;
            Ok(ValueKind::Wrapped { code, data_start, data_len })
        }
        Some(_) => {
            *ptr = start;
            Ok(ValueKind::Other(crate::parse(data, ptr)?))
        }
    }
}

/// Walk one field `(name[:v,v,…])` at `ptr`. The grammar is the writers', exact: `(` name `)` or `(` name `:` value {`,` value} `)`, a comma only between two values.
// WHY/PROOF: every `.get` here reads untrusted bytes at a pointer that may be their end; None becomes an Err instead of an out-of-bounds panic.
pub fn skip_field(data: &[u8], ptr: &mut usize) -> Result<FieldSpan, DecodeError> {
    use crate::file_format::{value_end, value_start};
    if data.get(*ptr) != Some(&b'(') {
        return Err(DecodeError::Other(format!("expected '(' at {}", *ptr)));
    }
    *ptr += 1;
    let name = field_name(data, ptr)?;
    let mut values = Vec::new();
    if data.get(*ptr) == Some(&b':') {
        *ptr += 1;
        let mut first = true;
        loop {
            value_start(&format!("field '{name}'"), data.get(*ptr).copied(), *ptr, first).map_err(DecodeError::Other)?;
            let start = *ptr;
            let mut kind = skip_value(data, ptr)?;
            // A nested section is named by the field that holds it. It is small data beside a plane, so it is parsed whole, bulk values inside it included.
            if let ValueKind::Other(VsfType::section(nested)) = &mut kind {
                nested.name = name.clone();
            }
            values.push(ValueSpan { start, end: *ptr, kind });
            if !value_end(&format!("field '{name}'"), data.get(*ptr).copied(), *ptr).map_err(DecodeError::Other)? {
                break;
            }
            *ptr += 1;
            first = false;
        }
    }
    if data.get(*ptr) != Some(&b')') {
        return Err(DecodeError::Other(format!("{}: expected ':' or ')' after the field's name", crate::file_format::stray_byte_msg(&format!("field '{name}'"), data, *ptr))));
    }
    *ptr += 1;
    Ok(FieldSpan { name, values })
}

/// Why [`check_fields`] stopped: the punctuation is not what a writer produces (a stray byte, a stray or missing comma), or the walk cannot follow the body (a name or value that does not decode, which may be a type this build does not read, or a truncation).
pub(crate) enum BodyFault {
    Grammar(String),
    Unread,
}

impl From<DecodeError> for BodyFault {
    fn from(_: DecodeError) -> Self {
        BodyFault::Unread
    }
}

/// The punctuation of a section body from just past its opening (`section_open`) to its `]`, nested sections included at every depth, building nothing: fields edge to edge, each `(` name `)` or `(` name `:` value {`,` value} `)`.
/// For the verified read, which refuses a `Grammar` fault and leaves an `Unread` body to the section's own reader.
/// A nested section is walked here and never handed to the value parser, so its faults are told apart too; the depth is one counter, so a deep input costs no stack and no heap.
// WHY/PROOF: every `.get` here reads untrusted bytes at a pointer that may be their end; None is the `Unread` answer instead of an out-of-bounds panic.
pub(crate) fn check_fields(data: &[u8], ptr: &mut usize) -> Result<(), BodyFault> {
    use crate::file_format::{stray_byte_msg, value_end, value_start};
    enum At {
        Boundary,
        ValueStart(bool),
        ValueEnd,
    }
    let mut at = At::Boundary;
    // Nested sections open around the pointer; each is a value of a field of the one outside it.
    let mut depth = 0usize;
    loop {
        let byte = *data.get(*ptr).ok_or(BodyFault::Unread)?;
        match at {
            At::Boundary => match byte {
                b']' => {
                    *ptr += 1;
                    if depth == 0 {
                        return Ok(());
                    }
                    depth -= 1;
                    at = At::ValueEnd;
                }
                b'(' => {
                    *ptr += 1;
                    field_name(data, ptr)?;
                    match data.get(*ptr) {
                        None => return Err(BodyFault::Unread),
                        Some(b':') => at = At::ValueStart(true),
                        Some(b')') => {}
                        Some(_) => return Err(BodyFault::Grammar(format!("{}: expected ':' or ')' after a field's name", stray_byte_msg("field", data, *ptr)))),
                    }
                    *ptr += 1;
                }
                _ => return Err(BodyFault::Grammar(format!("{} between fields: neither a field's '(' nor the closing ']'", stray_byte_msg("section", data, *ptr)))),
            },
            At::ValueStart(first) => {
                value_start("field", Some(byte), *ptr, first).map_err(BodyFault::Grammar)?;
                if byte == b'[' {
                    *ptr += 1;
                    depth += 1;
                    at = At::Boundary;
                } else {
                    skip_value(data, ptr)?;
                    at = At::ValueEnd;
                }
            }
            At::ValueEnd => {
                at = if value_end("field", Some(byte), *ptr).map_err(BodyFault::Grammar)? { At::ValueStart(false) } else { At::Boundary };
                *ptr += 1;
            }
        }
    }
}

/// A field's name, the `d` value just past its `(`.
pub fn field_name(data: &[u8], ptr: &mut usize) -> Result<String, DecodeError> {
    match crate::parse(data, ptr)? {
        VsfType::d(s) => Ok(s.into_string()),
        other => Err(DecodeError::Other(format!("expected a field name, found {other:?}"))),
    }
}

/// A section body's opening at `ptr`: its `[`, and in the far form the name and the `n` and `b` hints after it. The name, empty in the near form.
pub fn section_open(data: &[u8], ptr: &mut usize) -> Result<String, DecodeError> {
    if data.get(*ptr) != Some(&b'[') {
        return Err(DecodeError::Other(format!("expected '[' at {}", *ptr)));
    }
    *ptr += 1;
    let mut name = String::new();
    if data.get(*ptr) != Some(&b'(') && data.get(*ptr) != Some(&b']') {
        // A byte here that opens no field and closes nothing must begin the far form's name: anything else is a stray byte, and the error says where it is and what it is.
        let opener = crate::file_format::stray_byte_msg("section: after '['", data, *ptr);
        match crate::parse(data, ptr).map_err(|e| DecodeError::Other(format!("{opener}: no field '(', no ']' and no far-form section name ({e})")))? {
            VsfType::d(s) => name = s.into_string(),
            other => return Err(DecodeError::Other(format!("{opener}: no field '(', no ']' and no far-form section name, found {other:?}"))),
        }
        // Far form: n{count} b{length} follow the name, as `encode_far` writes them, and nothing else does.
        match crate::parse(data, ptr)? {
            VsfType::n(_) => {}
            other => return Err(DecodeError::Other(format!("expected n{{count}} after a section name, found {other:?}"))),
        }
        match crate::parse(data, ptr)? {
            VsfType::b(..) => {}
            other => return Err(DecodeError::Other(format!("expected b{{length}} after a section's count, found {other:?}"))),
        }
    }
    Ok(name)
}

/// Walk a whole section body `[ … ]` at `ptr` (near form, or far form with its `name n b` hints), returning its name (empty in the near form) and every field's spans.
pub fn skip_section(data: &[u8], ptr: &mut usize) -> Result<(String, Vec<FieldSpan>), DecodeError> {
    let name = section_open(data, ptr)?;
    let mut fields = Vec::new();
    loop {
        match data.get(*ptr) {
            None => return Err(eof("section")),
            Some(b']') => {
                *ptr += 1;
                break;
            }
            Some(b'(') => fields.push(skip_field(data, ptr)?),
            // The grammar is exact: every writer puts fields edge to edge (`VsfField::flatten` ends at its `)`, the section encoders join fields with nothing between), so any other byte here is one no writer produced.
            Some(_) => return Err(stray(data, *ptr)),
        }
    }
    Ok((name, fields))
}

/// The error for a byte at a field boundary that neither opens a field nor closes the section.
pub fn stray(data: &[u8], at: usize) -> DecodeError {
    DecodeError::Other(format!("{}: neither a field's '(' nor the closing ']'", crate::file_format::stray_byte_msg("section", data, at)))
}

/// Walk a slice that is exactly one section body, as [`skip_section`] does, and refuse bytes after its `]`.
/// A table-of-contents entry's `b` is the body's length to the byte (`VsfBuilder::build` and the appender write the encoded section's own length), so bytes past the `]` inside that span are ones no writer produced.
pub fn skip_section_exact(data: &[u8]) -> Result<(String, Vec<FieldSpan>), DecodeError> {
    let mut ptr = 0;
    let section = skip_section(data, &mut ptr)?;
    if ptr != data.len() {
        return Err(DecodeError::Other(format!("{}: {} past the section's closing ']'", crate::file_format::stray_byte_msg("section", data, ptr), data.len() - ptr)));
    }
    Ok(section)
}
