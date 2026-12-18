//! VSF file format with headers and hierarchical fields
//!
//! Binary structure (authoritative order; see VsfHeader::decode):
//! ```text
//! RÅ<                                    Magic + header start z[version]                           Version number y[backward_compat]                   Backward compatibility version b[header_len]                         Header length in BYTES l[file_len]?                         Optional total file/wire length e[creation_time]?                    Optional creation timestamp (eu6 default, ef5/ef6 legacy) hp[32B]                              Provenance hash (BLAKE3) — REQUIRED (ke[pubkey] ge[sig] | hb[hash])?           Signature (pubkey + sig) OR rolling integrity hash, mutually exclusive n[field_count]                       Number of header field definitions
//!
//!   (d[section_name] h?[hash] g?[sig] k?[key] o[offset] b[size] n[count])  Header field (section pointer)
//!   ...
//! >                                      Header end
//!
//! [                                      Section start (if n > 0) d[section_name]                      Section name (d[field_name]:[value])              Field definition (leaf) (d[field_name]:[ (d[field_name]:[value]) ... ])  Nested section: a section as a field's value, named by the field ... ]                                      Section end
//!
//! [raw_bytes...]                         Unboxed data (if n = 0)
//! ```

use crate::prelude::*;
use crate::types::VsfType;

/// Validate VSF section or field name
///
/// Rules:
/// - Must start with lowercase letter
/// - Can contain: lowercase letters, digits, underscores
/// - Dots allowed for hierarchy (each segment follows same rules)
/// - No trailing/leading dots, no consecutive dots
/// - No trailing/leading underscores, no consecutive underscores
/// - Regex: ^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*$
///
/// # Examples
/// ```
/// use vsf::file_format::validate_name;
/// assert!(validate_name("camera").is_ok());
/// assert!(validate_name("camera_sensor").is_ok());
/// assert!(validate_name("camera.sensor").is_ok());
/// assert!(validate_name("iso_speed_100").is_ok());
/// assert!(validate_name("Camera").is_err());       // uppercase
/// assert!(validate_name("9camera").is_err());      // starts with digit
/// assert!(validate_name(".camera").is_err());      // starts with dot
/// assert!(validate_name("camera.").is_err());      // ends with dot
/// assert!(validate_name("camera..sensor").is_err()); // double dot
/// assert!(validate_name("camera__sensor").is_err()); // double underscore
/// ```
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Name cannot be empty".to_string());
    }

    // Check for leading/trailing dots or underscores
    if name.starts_with('.') || name.ends_with('.') {
        return Err(format!(
            "Invalid name '{}' - cannot start or end with dot",
            name
        ));
    }
    if name.starts_with('_') || name.ends_with('_') {
        return Err(format!(
            "Invalid name '{}' - cannot start or end with underscore",
            name
        ));
    }

    // Check for consecutive dots or underscores
    if name.contains("..") {
        return Err(format!(
            "Invalid name '{}' - cannot contain consecutive dots",
            name
        ));
    }
    if name.contains("__") {
        return Err(format!(
            "Invalid name '{}' - cannot contain consecutive underscores",
            name
        ));
    }

    // Split by dots and validate each segment
    for segment in name.split('.') {
        if segment.is_empty() {
            return Err(format!("Invalid name '{}' - empty segment", name));
        }

        // First character must be lowercase letter
        let first = segment.chars().next().unwrap();
        if !first.is_ascii_lowercase() {
            return Err(format!(
                "Invalid name '{}' - segment '{}' must start with lowercase letter (found '{}')",
                name, segment, first
            ));
        }

        // Rest can be lowercase, digits, underscores
        for ch in segment.chars() {
            if !ch.is_ascii_lowercase() && !ch.is_ascii_digit() && ch != '_' {
                return Err(format!(
                    "Invalid name '{}' - use lowercase letters, digits, and underscores only (found '{}')",
                    name, ch
                ));
            }
        }
    }

    Ok(())
}

/// VSF file header
#[derive(Debug, Clone)]
pub struct VsfHeader {
    pub version: usize,
    pub backward_compat: usize,
    pub file_length: usize, // Total file length in bytes (for TCP streaming)
    /// Creation timestamp. `None` when the device cannot know what time it is (no RTC, no network, etc) — in that case the wire-format header omits the `e` field entirely. `Some(VsfType::e(…))` carries the standard `eu6`/`ef5`/`ef6` value.
    pub creation_time: Option<VsfType>,
    pub provenance_hash: VsfType, // Required: BLAKE3 hash of immutable content (hp)
    pub rolling_hash: Option<VsfType>, // Optional: BLAKE3 hash of current state (hb) - OR signature
    pub signer_pubkey: Option<VsfType>, // Optional: Ed25519 public key (ke) - for signed files
    pub signature: Option<VsfType>, // Optional: Ed25519 signature (ge) - replaces rolling_hash
    pub fields: Vec<HeaderField>,
}

/// Header field definition (section pointer with positional values) Format: (d[section_name] o[offset] b[size] n[count]) Note: Header fields use POSITIONAL values (no colons or commas) For inline fields (no section body): (d[name]:value,value,...)
#[derive(Debug, Clone)]
pub struct HeaderField {
    pub name: String,
    pub hash: Option<VsfType>, // h: optional hash of section data (VsfType::h)
    pub signature: Option<VsfType>, // g: optional signature of section data (VsfType::g)
    pub key: Option<VsfType>,  // k: optional cryptographic key (VsfType::k)
    pub offset_bytes: usize,   // Offset in bytes (byte-aligned)
    pub size_bytes: usize,     // Size in bytes (byte-aligned)
    pub child_count: usize,    // 0 = unboxed blob, N = N structured children
    pub inline_values: Vec<VsfType>, // For header-only fields (no section body)
}

impl VsfHeader {
    /// Create a new header with no creation_time set. Callers that know what time it is should set `header.creation_time = Some(VsfType::e(EtType::e6(...)))` before encoding. Devices without a clock leave it as `None` and the encoded header omits the `e` field entirely.
    pub fn new(version: usize, backward_compat: usize) -> Self {
        Self {
            version,
            backward_compat,
            file_length: 0, // Placeholder, filled during build
            creation_time: None,
            provenance_hash: VsfType::hp(vec![0u8; 32]), // Placeholder, filled during build
            rolling_hash: None,
            signer_pubkey: None,
            signature: None,
            fields: Vec::new(),
        }
    }

    /// Add a header field definition (section pointer)
    pub fn add_field(&mut self, field: HeaderField) {
        self.fields.push(field);
    }

    /// Encode header to bytes (following basecalc pattern)
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut header = Vec::new();

        // Magic number
        header.extend_from_slice("RÅ".as_bytes());

        // Header start marker
        header.push(b'<');

        // Version (MUST come first to determine encoding)
        header.extend_from_slice(&VsfType::z(self.version).flatten());

        // Backward compatibility
        header.extend_from_slice(&VsfType::y(self.backward_compat).flatten());

        // Header length placeholder (after version/backward_compat)
        let header_length_placeholder = VsfType::b(0, true).flatten();
        header.extend_from_slice(&header_length_placeholder);

        // File length placeholder (for TCP streaming)
        let file_length_placeholder = VsfType::l(0, true).flatten();
        header.extend_from_slice(&file_length_placeholder);

        // Creation time — emitted only if the caller set it. Devices without a clock omit the field entirely.
        if let Some(ref et) = self.creation_time {
            header.extend_from_slice(&et.flatten());
        }

        // Provenance hash (always present)
        header.extend_from_slice(&self.provenance_hash.flatten());

        // Rolling hash OR signature (mutually exclusive) If signature present, include ke (pubkey) + ge (signature) instead of hb
        if let Some(ref pubkey) = self.signer_pubkey {
            header.extend_from_slice(&pubkey.flatten());
        }
        if let Some(ref sig) = self.signature {
            header.extend_from_slice(&sig.flatten());
        } else if let Some(ref hash) = self.rolling_hash {
            header.extend_from_slice(&hash.flatten());
        }

        // Header field count (number of section pointers)
        header.extend_from_slice(&VsfType::n(self.fields.len()).flatten());

        // Header field definitions (section pointers with : and , separators)
        for field in &self.fields {
            header.push(b'(');

            // Section name
            header.extend_from_slice(&VsfType::d(crate::types::Ascii::name(&field.name)).flatten());

            // Separator after section name
            header.push(b':');

            // Optional hash (VsfType::h with algorithm)
            if let Some(ref hash_type) = field.hash {
                header.extend_from_slice(&hash_type.flatten());
                header.push(b',');
            }

            // Optional signature (VsfType::g with algorithm)
            if let Some(ref sig_type) = field.signature {
                header.extend_from_slice(&sig_type.flatten());
                header.push(b',');
            }

            // Optional key (VsfType::k with algorithm)
            if let Some(ref key_type) = field.key {
                header.extend_from_slice(&key_type.flatten());
                header.push(b',');
            }

            // Offset (in bytes)
            header.extend_from_slice(&VsfType::o(field.offset_bytes).flatten());
            header.push(b',');

            // Size (in bytes)
            header.extend_from_slice(&VsfType::b(field.size_bytes, false).flatten());
            header.push(b',');

            // Child count
            header.extend_from_slice(&VsfType::n(field.child_count).flatten());

            header.push(b')');
        }

        // Header end marker
        header.push(b'>');

        Ok(header)
    }

    /// Decode a VSF header from bytes
    ///
    /// Parses the binary header structure and returns a VsfHeader instance. Returns the parsed header and the number of bytes consumed.
    ///
    /// # Format
    /// ```text
    /// RÅ<                          Magic + header start
    ///   z[version]                 Version number
    ///   y[backward_compat]         Backward compatibility version
    ///   b[header_length_bytes]     Header length in BYTES
    ///   e[creation_time]           Creation timestamp (eu6 default, ef5/ef6 legacy)
    ///   hp[hash]                   Provenance hash (BLAKE3)
    ///   hb[hash]?                  Optional rolling hash (BLAKE3)
    ///   n[field_count]             Number of header fields
    ///   (...)                      Header fields
    /// >                            Header end
    /// ```
    pub fn decode(data: &[u8]) -> Result<(Self, usize), String> {
        Self::decode_with(data, false)
    }

    /// [`Self::decode`] for VERIFIED reads (security audit VSF-15): the header must close with its `>`.
    /// The lenient decode takes a header that runs to the end of the data with no `>`, so two byte strings decode to the same header; every vsf writer emits the `>`, so an honest document always passes this.
    /// Unknown header types are still skipped, as in [`Self::decode`]: that is forward compatibility, not malleability.
    pub fn decode_strict(data: &[u8]) -> Result<(Self, usize), String> {
        Self::decode_with(data, true)
    }

    fn decode_with(data: &[u8], strict: bool) -> Result<(Self, usize), String> {
        use crate::decoding::parse::parse;

        // Check magic number "RÅ<" (R=0x52, Å=0xC3,0x85)
        if data.len() < 4 {
            return Err("Data too short for VSF header".to_string());
        }
        if &data[0..3] != "RÅ".as_bytes() || data[3] != b'<' {
            return Err(format!(
                "Invalid VSF magic number (expected 'RÅ<', found '{}{}{}')",
                data[0] as char, data[1] as char, data[2] as char
            ));
        }

        let mut ptr = 4; // After "RÅ<"

        // Parse version (z)
        let version_type =
            parse(data, &mut ptr).map_err(|e| format!("Failed to parse version: {}", e))?;
        let version = match version_type {
            VsfType::z(v) => v,
            _ => {
                return Err(crate::type_mismatch_err!(
                    "Expected version (z)",
                    version_type
                ))
            }
        };

        // Parse backward compatibility (y)
        let backward_compat_type =
            parse(data, &mut ptr).map_err(|e| format!("Failed to parse backward_compat: {}", e))?;
        let backward_compat = match backward_compat_type {
            VsfType::y(v) => v,
            _ => {
                return Err(crate::type_mismatch_err!(
                    "Expected backward_compat (y)",
                    backward_compat_type
                ))
            }
        };

        // ENFORCE the version fields, both directions — same rules as verification::parse_full_header, applied here too so every consumer that decodes a header (toka capsule load, worker request routing, activity log) inherits them. Without this, a version-skewed file sails past the header and misparses downstream into garbage (e.g. a VM stack underflow) instead of a one-line version error.
        if backward_compat > crate::VSF_VERSION {
            return Err(format!(
                "File requires VSF v{} but this implementation is v{}",
                backward_compat,
                crate::VSF_VERSION
            ));
        }
        if version < crate::VSF_BACKWARD_COMPAT {
            return Err(format!(
                "File is VSF v{} but this build reads v{}+ — a compat-v{} feature of vsf is required to read this archive",
                version,
                crate::VSF_BACKWARD_COMPAT,
                version
            ));
        }

        // Parse header length (b) - we validate but don't use it for parsing
        let header_length_type =
            parse(data, &mut ptr).map_err(|e| format!("Failed to parse header_length: {}", e))?;
        let _header_length = match header_length_type {
            VsfType::b(len, _) => len,
            _ => {
                return Err(crate::type_mismatch_err!(
                    "Expected header_length (b)",
                    header_length_type
                ))
            }
        };

        // Parse optional file length (l) - for TCP streaming (default on, but optional for compat)
        let file_length = if ptr < data.len() && data[ptr] == b'l' {
            match parse(data, &mut ptr) {
                Ok(VsfType::l(len, _)) => len,
                Ok(other) => {
                    return Err(crate::type_mismatch_err!(
                        "Expected l value after l marker",
                        other
                    ))
                }
                Err(e) => return Err(format!("Failed to parse file_length: {}", e)),
            }
        } else {
            0 // No l field present - use 0 to indicate unknown
        };

        // Parse optional creation time (e). Devices without a clock omit the field entirely; peek the marker byte and only parse if it is `e`.
        let creation_time = if ptr < data.len() && data[ptr] == b'e' {
            let v = parse(data, &mut ptr)
                .map_err(|e| format!("Failed to parse creation_time: {}", e))?;
            if !matches!(v, VsfType::e(_)) {
                return Err(crate::type_mismatch_err!("Expected creation_time (e)", v));
            }
            Some(v)
        } else {
            None
        };

        // Parse provenance hash (hp)
        let provenance_hash =
            parse(data, &mut ptr).map_err(|e| format!("Failed to parse provenance_hash: {}", e))?;
        if !matches!(provenance_hash, VsfType::hp(_)) {
            return Err(crate::type_mismatch_err!(
                "Expected provenance_hash (hp)",
                provenance_hash
            ));
        }

        // Parse remaining header until '>' using VSF dispatch pattern See byte → dispatch to parser → repeat
        let mut rolling_hash = None;
        let mut signer_pubkey = None;
        let mut signature = None;
        let mut fields = Vec::new();

        while ptr < data.len() && data[ptr] != b'>' {
            match data[ptr] {
                // ONE key, ONE signature, ONE rolling hash: a second of any is refused, never "the last one wins" (security audit VSF-04: the verifier reads the FIRST `ke`, so a header carrying the attacker's key first and the victim's second verified under the attacker's key while this decode named the victim as signer).
                b'k' | b'g' | b'h' if (data[ptr] == b'k' && signer_pubkey.is_some()) || (data[ptr] == b'g' && signature.is_some()) || (data[ptr] == b'h' && rolling_hash.is_some()) => {
                    return Err(format!("header carries a second '{}' item", data[ptr] as char));
                }
                b'k' => {
                    // Key type (ke, kx, etc.)
                    signer_pubkey = Some(
                        parse(data, &mut ptr)
                            .map_err(|e| format!("Failed to parse signer_pubkey: {}", e))?,
                    );
                }
                b'g' => {
                    // Signature type (ge, gp, etc.)
                    signature = Some(
                        parse(data, &mut ptr)
                            .map_err(|e| format!("Failed to parse signature: {}", e))?,
                    );
                }
                b'h' => {
                    // Hash type (hb, hp, etc.)
                    rolling_hash = Some(
                        parse(data, &mut ptr)
                            .map_err(|e| format!("Failed to parse rolling_hash: {}", e))?,
                    );
                }
                b'n' => {
                    // Field count - just parse and discard (we count fields from '(' markers)
                    let _ = parse(data, &mut ptr)
                        .map_err(|e| format!("Failed to parse field_count: {}", e))?;
                }
                b'(' => {
                    // Header field
                    let field = VsfField::parse(data, &mut ptr)
                        .map_err(|e| format!("Failed to parse header field: {}", e))?;

                    // Extract typed values from the parsed field
                    let mut hash = None;
                    let mut field_signature = None;
                    let mut key = None;
                    let mut offset_bytes = 0;
                    let mut size_bytes = 0;
                    let mut child_count = 0;
                    let mut has_offset = false;
                    let mut inline_values = Vec::new();

                    for value in &field.values {
                        match value {
                            // Hash types
                            VsfType::hp(_) | VsfType::hb(_) | VsfType::hs(_) => {
                                hash = Some(value.clone());
                            }
                            // Signature types
                            VsfType::ge(_) | VsfType::gp(_) | VsfType::gr(_) | VsfType::gm(_) | VsfType::gf(_) | VsfType::gn(_) | VsfType::gs(_) | VsfType::gd(_) => {
                                field_signature = Some(value.clone());
                            }
                            // Key types
                            VsfType::ke(_) | VsfType::kx(_) | VsfType::kc(_) | VsfType::ka(_) | VsfType::kvf(_) | VsfType::kvn(_) | VsfType::kvs(_) | VsfType::kvr(_) => {
                                key = Some(value.clone());
                            }
                            // Offset - indicates this field points to a section body
                            VsfType::o(o) => {
                                offset_bytes = *o;
                                has_offset = true;
                            }
                            // Size in bytes
                            VsfType::b(b, _) => {
                                size_bytes = *b;
                            }
                            // Child count
                            VsfType::n(n) => {
                                child_count = *n;
                            }
                            // Capture inline values (u, i, d, l, x, f, etc.) for header-only fields
                            _ => {
                                inline_values.push(value.clone());
                            }
                        }
                    }

                    // If no offset, this is a metadata-only field (no section body)
                    if !has_offset {
                        offset_bytes = 0;
                        size_bytes = 0;
                        child_count = 0;
                    }

                    fields.push(HeaderField {
                        name: field.name,
                        hash,
                        signature: field_signature,
                        key,
                        offset_bytes,
                        size_bytes,
                        child_count,
                        inline_values,
                    });
                }
                _ => {
                    // Unknown type - just parse and continue (VSF is extensible)
                    let _ = parse(data, &mut ptr).map_err(|e| {
                        format!("Failed to parse unknown type at byte {}: {}", ptr, e)
                    })?;
                }
            }
        }

        // Skip past '>'
        if ptr < data.len() && data[ptr] == b'>' {
            ptr += 1;
        } else if strict {
            return Err(HEADER_UNCLOSED.to_string());
        }

        Ok((
            VsfHeader {
                version,
                backward_compat,
                file_length,
                creation_time,
                provenance_hash,
                rolling_hash,
                signer_pubkey,
                signature,
                fields,
            },
            ptr, // Return number of bytes consumed
        ))
    }

    /// Update header length field after knowing final size
    pub fn update_header_length(header_bytes: &mut Vec<u8>) -> Result<(), String> {
        // Find the position after "RÅ<" (4 bytes: R=1, Å=2, <=1)
        if header_bytes.len() < 5 {
            return Err("Header too short".to_string());
        }

        // Structure is now: RÅ< z y b ... (version, backward_compat, then header length) Skip past z (version) and y (backward_compat) to find b (header length)
        let mut ptr = 4; // After "RÅ<"

        // Skip version (z) field
        if ptr >= header_bytes.len() || header_bytes[ptr] != b'z' {
            return Err("Expected 'z' (version) marker after header start".to_string());
        }
        ptr += 1;
        while ptr < header_bytes.len() && header_bytes[ptr] != b'y' {
            ptr += 1;
        }

        // Skip backward_compat (y) field
        if ptr >= header_bytes.len() || header_bytes[ptr] != b'y' {
            return Err("Expected 'y' (backward compat) marker after version".to_string());
        }
        ptr += 1;
        while ptr < header_bytes.len() && header_bytes[ptr] != b'b' {
            ptr += 1;
        }

        // Now at b (header length) field
        if ptr >= header_bytes.len() || header_bytes[ptr] != b'b' {
            return Err("Expected 'b' (header length) marker after backward compat".to_string());
        }

        let _b_start = ptr;
        ptr += 1; // Skip 'b'

        // Find end of b (header length) value: stop at the next field marker. The b value is immediately followed by the l (file length) field on the encode path, then optionally e (creation time), then hp (provenance) — so l must be a stop too. Without the l stop the scan overruns and the drain below swallows the whole l field, leaving update_file_length nothing to patch and VsfHeader::decode reporting file_length = 0.
        let value_start = ptr;
        while ptr < header_bytes.len()
            && header_bytes[ptr] != b'l'
            && header_bytes[ptr] != b'e'
            && header_bytes[ptr] != b'h'
        {
            ptr += 1;
        }
        let placeholder_len = ptr - value_start;

        // Calculate what the header length will be AFTER we replace the placeholder
        let mut header_length_bytes = header_bytes.len();
        let mut length_encoded = VsfType::b(header_length_bytes, true).flatten();

        // Iterate until stable (in case encoding size changes)
        loop {
            let new_total = header_bytes.len() - placeholder_len + (length_encoded.len() - 1); // -1 for 'b' marker
            if new_total == header_length_bytes {
                break; // Stable!
            }
            header_length_bytes = new_total;
            length_encoded = VsfType::b(header_length_bytes, true).flatten();
        }

        // Remove old b field value (keep the 'b' marker)
        header_bytes.drain(value_start..value_start + placeholder_len);

        // Insert new length encoding value (skip first 'b' since it's already there)
        for (i, byte) in length_encoded.iter().skip(1).enumerate() {
            header_bytes.insert(value_start + i, *byte);
        }

        // Also update L (file length) if present - for header-only files, L = header length
        Self::update_file_length(header_bytes)?;

        Ok(())
    }

    /// Update the file length (L) field in a header to match actual size Called automatically by update_header_length() for header-only files
    pub fn update_file_length(header_bytes: &mut Vec<u8>) -> Result<(), String> {
        // Find L field (after b, before e or h)
        let mut ptr = 4; // After "RÅ<"

        // Skip z (version)
        while ptr < header_bytes.len() && header_bytes[ptr] != b'y' {
            ptr += 1;
        }
        // Skip y (backward compat)
        while ptr < header_bytes.len() && header_bytes[ptr] != b'b' {
            ptr += 1;
        }
        // Skip b (header length)
        if ptr >= header_bytes.len() || header_bytes[ptr] != b'b' {
            return Ok(()); // No b field, nothing to do
        }
        ptr += 1;
        while ptr < header_bytes.len()
            && header_bytes[ptr] != b'l'
            && header_bytes[ptr] != b'e'
            && header_bytes[ptr] != b'h'
        {
            ptr += 1;
        }

        // Check if l field exists
        if ptr >= header_bytes.len() || header_bytes[ptr] != b'l' {
            return Ok(()); // No l field, nothing to do
        }

        ptr += 1; // Skip 'l'

        // Find end of l field value
        let value_start = ptr;
        while ptr < header_bytes.len() && header_bytes[ptr] != b'e' && header_bytes[ptr] != b'h' {
            ptr += 1;
        }
        let placeholder_len = ptr - value_start;

        // Calculate file length with stabilization loop
        let mut file_length = header_bytes.len();
        let mut length_encoded = VsfType::l(file_length, true).flatten();

        loop {
            let new_total = header_bytes.len() - placeholder_len + (length_encoded.len() - 1);
            if new_total == file_length {
                break;
            }
            file_length = new_total;
            length_encoded = VsfType::l(file_length, true).flatten();
        }

        // Remove old l field value (keep 'l' marker)
        header_bytes.drain(value_start..value_start + placeholder_len);

        // Insert new length encoding (skip 'l' marker)
        for (i, byte) in length_encoded.iter().skip(1).enumerate() {
            header_bytes.insert(value_start + i, *byte);
        }

        Ok(())
    }

    /// Parse the file's PRIMARY section — the one the first TOC entry names — with HEADER-ONLY sections as first-class citizens.
    ///
    /// A zero-field section encodes as a name-only TOC entry and NO body: no `[` follows the header, the TOC entry carries no offset/size/count. That shape is deliberate and load-bearing (pings, acks, empty registries — the minimal-bytes message form), but [`VsfSection::parse`] alone can't read it, so every consumer used to hand-roll "if no `[`, the section name lives in the header". This method is that knowledge's home in the library:
    /// - body present → parse it, resolving the anonymous near-form name from the TOC;
    /// - no body + TOC entry claims none → a zero-field [`VsfSection`] carrying the TOC name;
    /// - no body + TOC entry CLAIMS body bytes/children → an error (truncation stays loud, never a silent empty).
    ///
    /// `header_end` is the offset [`VsfHeader::decode`] returned. Header-inline values (`(name:v1,v2)` TOC entries) remain accessible on [`VsfHeader::fields`]; they don't materialise as section fields here.
    pub fn primary_section(&self, data: &[u8], header_end: usize) -> Result<VsfSection, String> {
        let entry = self
            .fields
            .first()
            .ok_or_else(|| "VsfHeader: no TOC entries — the file names no sections".to_string())?;
        if header_end >= data.len() || data[header_end] != b'[' {
            if entry.size_bytes != 0 || entry.child_count != 0 {
                return Err(format!(
                    "VsfHeader: TOC names section '{}' with {} bytes / {} children but no body follows the header (truncated?)",
                    entry.name, entry.size_bytes, entry.child_count
                ));
            }
            return VsfSection::try_new(entry.name.clone());
        }
        let mut ptr = header_end;
        let mut section = VsfSection::parse(data, &mut ptr)?;
        if section.name.is_empty() {
            validate_name(&entry.name)?;
            section.name = entry.name.clone();
        }
        Ok(section)
    }

    /// Parse EVERY section the TOC names, in TOC order — [`Self::primary_section`]'s plural. Repeated same-name sections are first-class (e.g. one `manifest.photon.dev` section per artefact): each TOC entry resolves to its own [`VsfSection`], anonymous near-form bodies get their names from their TOC entries, and header-only entries (no body bytes, no children) come back as zero-field sections. Bodies are located by each entry's own TOC offset, so section order never matters and a truncated body fails loud.
    pub fn sections(&self, data: &[u8], header_end: usize) -> Result<Vec<VsfSection>, String> {
        let mut out = Vec::with_capacity(self.fields.len());
        for entry in &self.fields {
            if entry.size_bytes == 0 && entry.child_count == 0 {
                out.push(VsfSection::try_new(entry.name.clone())?);
                continue;
            }
            // TOC offsets are from file start; fall back to header_end for legacy zero-offset entries (the primary_section shape).
            let mut ptr = if entry.offset_bytes != 0 { entry.offset_bytes } else { header_end };
            if ptr >= data.len() || data[ptr] != b'[' {
                return Err(format!(
                    "VsfHeader: TOC names section '{}' at offset {} but no body starts there (truncated?)",
                    entry.name, ptr
                ));
            }
            let mut section = VsfSection::parse(data, &mut ptr)?;
            if section.name.is_empty() {
                validate_name(&entry.name)?;
                section.name = entry.name.clone();
            }
            out.push(section);
        }
        Ok(out)
    }
}

/// The start of every stray-byte error: where the byte is and what it is, the byte in hex after `G#`.
/// At the end of the data it says so instead.
// WHY/PROOF: `at` is a read position in untrusted bytes and may be their end; `.get` makes that the "end of data" wording instead of an out-of-bounds panic.
pub(crate) fn stray_byte_msg(what: &str, data: &[u8], at: usize) -> String {
    match data.get(at) {
        Some(byte) => format!("{what}: stray byte G#{byte:02X} at {at}"),
        None => format!("{what}: end of data at {at}"),
    }
}

/// A field's values are exact: `(` name `)` or `(` name `:` value {`,` value} `)` (the owner, 2026-12-09: "Refuse stray commas").
/// Every writer puts them so: `VsfField::flatten`, the schema's `FieldValue::flatten`, `encode_nested`, the far form's tail fields and the header's table of contents write the `:` only before a first value and a `,` only between one value and the next.
/// This is the check where a value must start, `byte` the one at `at`: just past the `:` (`first`) or just past a `,`. A comma there is a leading or doubled one, a `)` an empty `:` or a trailing comma.
// WHY/PROOF: `byte` is `data.get(at)` on untrusted input, None at its end; that is the "end of data" error instead of an out-of-bounds panic.
pub(crate) fn value_start(what: &str, byte: Option<u8>, at: usize, first: bool) -> Result<(), String> {
    match (byte, first) {
        (None, _) => Err(format!("{what}: end of data at {at} where a value must start")),
        (Some(b','), true) => Err(format!("{what}: leading comma at {at}, no value before it")),
        (Some(b','), false) => Err(format!("{what}: doubled comma at {at}, no value between it and the one before")),
        (Some(b')'), true) => Err(format!("{what}: ':' with no value, the field closes at {at}")),
        // Not first, so the byte before `at` is the comma just read and `at` is at least 1.
        (Some(b')'), false) => Err(format!("{what}: trailing comma at {}, no value after it", at - 1)),
        _ => Ok(()),
    }
}

/// The check just past a value, `byte` the one at `at`: true at a `,` (another value must follow it), false at the field's `)`. Any other byte is a value with no comma before it, or a stray byte.
// WHY/PROOF: as `value_start`, `byte` is None at the end of untrusted input.
pub(crate) fn value_end(what: &str, byte: Option<u8>, at: usize) -> Result<bool, String> {
    match byte {
        None => Err(format!("{what}: end of data at {at} inside a field")),
        Some(b',') => Ok(true),
        Some(b')') => Ok(false),
        Some(byte) => Err(format!("{what}: stray byte G#{byte:02X} at {at} after a value, where only a ',' and another value or the closing ')' may stand (a missing comma)")),
    }
}

/// The error [`VsfHeader::decode_strict`] gives for a header with no closing `>` (security audit VSF-15).
pub const HEADER_UNCLOSED: &str = "header has no closing '>'";

/// Section of structured data (has children)
#[derive(Debug, Clone)]
pub struct VsfSection {
    pub name: String,
    pub fields: Vec<VsfField>,
    /// Optional length hint from `b{}` prefix (for forensics/validation) Only present when section was encoded at offset > 1MB
    pub length_hint: Option<usize>,
    /// Optional field count hint from `n{}` prefix (for forensics/validation) Only present when section was encoded at offset > 1MB
    pub count_hint: Option<usize>,
}

/// Single field in a section
#[derive(Debug, Clone)]
pub struct VsfField {
    pub name: String,
    pub values: Vec<VsfType>, // Empty vec = flag, 1 elem = single value, N elems = multi-value
}

impl VsfField {
    /// Create a new field with the given name and no values
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            values: Vec::new(),
        }
    }

    /// Create a field with name and values
    pub fn with_values(name: impl Into<String>, values: Vec<VsfType>) -> Self {
        Self {
            name: name.into(),
            values,
        }
    }

    /// Add a value to the field (builder pattern)
    pub fn with_value(mut self, value: VsfType) -> Self {
        self.values.push(value);
        self
    }

    /// Add a value to the field (mutable)
    pub fn add_value(&mut self, value: VsfType) -> &mut Self {
        self.values.push(value);
        self
    }

    /// Flatten field to bytes with automatic separator handling
    ///
    /// Format: (name:value1,value2,value3)
    /// - '(' starts the field
    /// - name is encoded as VsfType::d
    /// - ':' separates name from values (only if values present)
    /// - ',' separates values from each other
    /// - ')' ends the field
    pub fn flatten(&self) -> Vec<u8> {
        // The parts first, then one buffer of their exact length: grown as it was filled, the closing ')' pushed past a large value's exact fit doubled it (a 24 MB plane took a 48 MB buffer, 2026-11-08).
        let name = VsfType::d(crate::types::Ascii::name(&self.name)).flatten();
        let values: Vec<Vec<u8>> = self.values.iter().map(|v| v.flatten()).collect();
        let len = 1 + name.len() + values.iter().map(|v| v.len() + 1).sum::<usize>() + 1;
        let mut bytes = Vec::with_capacity(len);

        bytes.push(b'(');
        bytes.extend_from_slice(&name);

        if !values.is_empty() {
            bytes.push(b':');

            for (i, value) in values.iter().enumerate() {
                if i > 0 {
                    bytes.push(b',');
                }
                bytes.extend_from_slice(value);
            }
        }

        bytes.push(b')');
        bytes
    }

    /// Parse a field from bytes
    ///
    /// Expects format: (name:value1,value2,value3) Updates ptr to point after the closing ')'
    pub fn parse(data: &[u8], ptr: &mut usize) -> Result<Self, String> {
        // Expect '('
        if *ptr >= data.len() || data[*ptr] != b'(' {
            return Err(format!(
                "Expected '(' at position {}, found {:?}",
                ptr,
                data.get(*ptr)
            ));
        }
        *ptr += 1;

        // Parse field name
        let name = match crate::parse(data, ptr)
            .map_err(|e| format!("VsfField: Failed to parse name: {}", e))?
        {
            VsfType::d(s) => s,
            other => {
                return Err(crate::type_mismatch_err!(
                    "VsfField: Expected field name (d type)",
                    other
                ))
            }
        };

        let mut values = Vec::new();

        // Check for ':' separator (values present)
        if *ptr < data.len() && data[*ptr] == b':' {
            *ptr += 1;

            // A value, then a comma and another, until ')': exactly what `flatten` writes, so a comma stands only between two values.
            let mut first = true;
            loop {
                value_start(&format!("field '{name}'"), data.get(*ptr).copied(), *ptr, first)?;
                let mut value = crate::parse(data, ptr)
                    .map_err(|e| format!("VsfField: Failed to parse value: {}", e))?;
                // A nested section is named by the field that holds it; the value parser does not know which that is.
                if let VsfType::section(nested) = &mut value {
                    nested.name = name.as_str().into();
                }
                values.push(value);
                if !value_end(&format!("field '{name}'"), data.get(*ptr).copied(), *ptr)? {
                    break;
                }
                *ptr += 1;
                first = false;
            }
        }

        // Expect ')'
        if *ptr >= data.len() || data[*ptr] != b')' {
            return Err(format!(
                "Expected ')' at position {}, found {:?}",
                ptr,
                data.get(*ptr)
            ));
        }
        *ptr += 1;

        Ok(Self { name: name.into_string(), values })
    }
}

impl VsfSection {
    /// Create new section with validated name
    ///
    /// A section named by bytes someone else wrote (a parsed table of contents): the name is checked and refused, never panicked on (security audit VSF-03: a TOC entry named `Abc` passed `read_verified`, then `primary_section` panicked in [`Self::new`]).
    pub fn try_new(name: impl Into<String>) -> Result<Self, String> {
        let name_str = name.into();
        validate_name(&name_str).map_err(|e| format!("Invalid section name: {e}"))?;
        Ok(Self { name: name_str, fields: Vec::new(), length_hint: None, count_hint: None })
    }

    /// # Panics
    /// Panics if the section name contains invalid characters
    pub fn new(name: impl Into<String>) -> Self {
        let name_str = name.into();
        validate_name(&name_str).unwrap_or_else(|e| panic!("Invalid section name: {}", e));
        Self {
            name: name_str,
            fields: Vec::new(),
            length_hint: None,
            count_hint: None,
        }
    }

    /// Add a field to the section with validated field name (single value)
    ///
    /// # Panics
    /// Panics if the field name contains invalid characters
    pub fn add_field(&mut self, name: impl Into<String>, value: VsfType) {
        let name_str = name.into();
        validate_name(&name_str).unwrap_or_else(|e| panic!("Invalid field name: {}", e));
        self.fields.push(VsfField {
            name: name_str,
            values: vec![value],
        });
    }

    /// Add a flag/marker field with no values
    ///
    /// # Panics
    /// Panics if the field name contains invalid characters
    pub fn add_flag(&mut self, name: impl Into<String>) {
        let name_str = name.into();
        validate_name(&name_str).unwrap_or_else(|e| panic!("Invalid field name: {}", e));
        self.fields.push(VsfField {
            name: name_str,
            values: vec![],
        });
    }

    /// Add a field with multiple values
    ///
    /// # Panics
    /// Panics if the field name contains invalid characters
    pub fn add_field_multi(&mut self, name: impl Into<String>, values: Vec<VsfType>) {
        let name_str = name.into();
        validate_name(&name_str).unwrap_or_else(|e| panic!("Invalid field name: {}", e));
        self.fields.push(VsfField {
            name: name_str,
            values,
        });
    }

    /// Add a field to the section (builder pattern)
    ///
    /// Returns self for method chaining
    ///
    /// # Panics
    /// Panics if the field name contains invalid characters
    ///
    /// # Example
    /// ```ignore
    /// let section = VsfSection::new("metadata")
    ///     .field("width", VsfType::u(1920, false))
    ///     .field("height", VsfType::u(1080, false));
    /// ```
    pub fn field(mut self, name: impl Into<String>, value: VsfType) -> Self {
        self.add_field(name, value);
        self
    }

    /// Add an optional field to the section (builder pattern)
    ///
    /// Only adds the field if the Option is Some. Returns self for method chaining.
    ///
    /// # Panics
    /// Panics if the field name contains invalid characters
    ///
    /// # Example
    /// ```ignore
    /// let section = VsfSection::new("metadata")
    ///     .field("width", VsfType::u(1920, false))
    ///     .field_opt("description", description_opt);  // Only added if Some
    /// ```
    pub fn field_opt(mut self, name: impl Into<String>, value: Option<VsfType>) -> Self {
        if let Some(v) = value {
            self.add_field(name, v);
        }
        self
    }

    /// Add multiple fields from a vector (builder pattern)
    ///
    /// Returns self for method chaining
    ///
    /// # Panics
    /// Panics if any field name contains invalid characters
    ///
    /// # Example
    /// ```ignore
    /// let fields = vec![
    ///     ("width".to_string(), VsfType::u(1920, false)),
    ///     ("height".to_string(), VsfType::u(1080, false)),
    /// ];
    /// let section = VsfSection::new("metadata").fields(fields);
    /// ```
    pub fn fields(mut self, fields: Vec<(String, VsfType)>) -> Self {
        for (name, value) in fields {
            self.add_field(name, value);
        }
        self
    }

    /// Encode section to bytes (no preamble - crypto moved to header labels)
    ///
    /// Format: [dsection_name(field:value)...]
    /// - Empty values: (dfield)
    /// - Single value: (dfield:value)
    /// - Multi-value: (dfield:v1,v2,v3)
    pub fn encode(&self) -> Vec<u8> {
        self.encode_at_offset(0)
    }

    /// Encode section for encryption (always includes n{count}b{length})
    ///
    /// Use this when encoding a section that will be encrypted and sent without a VSF header. The `n` and `b` fields allow validation after decryption.
    ///
    /// Format: [d{name}n{count}b{length}(field:value)...] Empty sections produce: [d{name}n{0}b{X}]
    pub fn encode_encrypted(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.push(b'[');

        // Section name
        let name_bytes = VsfType::d(crate::types::Ascii::name(&self.name)).flatten();
        bytes.extend_from_slice(&name_bytes);

        // Encode fields to know their size
        let mut fields_bytes = Vec::new();
        for field in &self.fields {
            fields_bytes.extend_from_slice(&field.flatten());
        }

        // n{count}
        let n_encoded = VsfType::n(self.fields.len()).flatten();

        // b{length} with inclusive encoding (includes its own size)
        let base_without_b = 1 + name_bytes.len() + n_encoded.len() + fields_bytes.len() + 1;
        let mut b_encoded = VsfType::b(base_without_b, true).flatten();

        loop {
            let total = base_without_b + b_encoded.len();
            let new_b = VsfType::b(total, true).flatten();
            if new_b.len() == b_encoded.len() {
                b_encoded = new_b;
                break;
            }
            b_encoded = new_b;
        }

        bytes.extend_from_slice(&n_encoded);
        bytes.extend_from_slice(&b_encoded);
        bytes.extend_from_slice(&fields_bytes);
        bytes.push(b']');
        bytes
    }

    /// Encode section with optional `n{count}b{length}` suffix for large files.
    ///
    /// When `file_offset > 1MB`, appends metadata AFTER the section name for fast seeking and forensic validation. Small files/packets get no suffix (zero overhead).
    ///
    /// # Format
    ///
    /// ```text
    /// Small files:  [d"section_name"(d"field":val)...]
    /// Large files:  [d"section_name"n{5}b{203}(d"field":val)...]
    ///                               ↑    ↑
    ///                               |    total section length (inclusive)
    ///                               field count
    /// ```
    ///
    /// # Inclusive Length Encoding
    ///
    /// The `b{}` value uses **inclusive encoding** - it includes its own size in the total. This avoids the "255 + overhead = 256 BOINK" problem where adding the length field's size pushes you into a larger encoding:
    ///
    /// ```text
    /// Content = 252 bytes, need to add b{} (3 bytes for values < 256)
    /// Naive:  252 + 3 = 255 → fits in u8 → b3{255} ✓
    /// But:    253 + 3 = 256 → needs u16 → b4{} is 4 bytes!
    ///         253 + 4 = 257 → still fits u16 ✓
    ///
    /// Inclusive encoding handles this automatically by including its own overhead in the encoded value, converging to the correct size.
    /// ```
    ///
    /// # Why name-first?
    ///
    /// Putting metadata after the name means you know WHAT you're looking at before you see HOW BIG it is. Reading `[d"attachments"n{12}b{1847}` tells you "this is attachments, 12 fields, 1847 bytes" in natural order.
    pub fn encode_at_offset(&self, file_offset: usize) -> Vec<u8> {
        const ONE_MB: usize = 1_048_576;
        if file_offset > ONE_MB {
            return self.encode_far();
        }
        // Empty sections have no body - the header already declares them
        if self.fields.is_empty() {
            return Vec::new();
        }
        // No metadata suffix for near sections: the name lives only in the header TOC. The fields flattened first, then one buffer of the exact length (the closing ']' pushed past a large field's exact fit doubled it).
        let fields: Vec<Vec<u8>> = self.fields.iter().map(|f| f.flatten()).collect();
        let mut bytes = Vec::with_capacity(2 + fields.iter().map(|f| f.len()).sum::<usize>());
        bytes.push(b'[');
        for field in fields {
            bytes.extend_from_slice(&field);
        }
        bytes.push(b']');
        bytes
    }

    /// The self-describing FAR form at any offset: `[ d{name} n{count} b{length} fields… ]`. `encode_at_offset` emits it past 1 MB; a body appended to an existing document uses it unconditionally, so the body reads on its own — name, count and length in front of the fields — wherever it lands and whatever the table of contents says.
    pub fn encode_far(&self) -> Vec<u8> {
        // Empty sections have no body - the header already declares them
        if self.fields.is_empty() {
            return Vec::new();
        }

        // Encode fields to know their size (each flattened once, joined only into the final buffer, which is allocated at its exact length: grown as it was filled, a large section doubled at its closing ']').
        let fields: Vec<Vec<u8>> = self.fields.iter().map(|f| f.flatten()).collect();
        let fields_len: usize = fields.iter().map(|f| f.len()).sum();
        let name_bytes = VsfType::d(crate::types::Ascii::name(&self.name)).flatten();
        let field_count = self.fields.len();
        let mut bytes;
        {
            // Use inclusive encoding for b{} - iterate until stable (adding b{} size might push us into a larger encoding class) Total = '[' + name + n{} + b{} + fields + ']'
            let n_encoded = VsfType::n(field_count).flatten();

            // Start with base size, iterate until b{} encoding is stable
            let base_without_b = 1 + name_bytes.len() + n_encoded.len() + fields_len + 1;
            let mut b_encoded = VsfType::b(base_without_b, true).flatten();

            loop {
                let total = base_without_b + b_encoded.len();
                let new_b = VsfType::b(total, true).flatten();
                if new_b.len() == b_encoded.len() {
                    b_encoded = new_b;
                    break;
                }
                b_encoded = new_b;
            }

            bytes = Vec::with_capacity(base_without_b + b_encoded.len());
            bytes.push(b'[');
            bytes.extend_from_slice(&name_bytes);
            bytes.extend_from_slice(&n_encoded);
            bytes.extend_from_slice(&b_encoded);
            for field in fields {
                bytes.extend_from_slice(&field);
            }
        }

        bytes.push(b']');
        bytes
    }

    /// The FAR form of this section with one more field after its own, `(tail:v{code}...)`, whose payload of `tail_len` bytes the caller writes itself: returns the bytes before the payload and the bytes after it, so `head ‖ payload ‖ tail` is exactly what [`Self::encode_far`] writes with that field added.
    /// For a payload too large to copy into a value (a RAW video frame, written to flash as it is encoded): the section's length, its field count and the wrapped value's length are all known from `tail_len`, so nothing is patched afterwards.
    pub fn encode_far_with_tail(&self, tail: &str, code: u8, tail_len: usize) -> (Vec<u8>, Vec<u8>) {
        use crate::encoding::traits::EncodeNumber;
        // The value's head as VsfType::flatten writes a `v`: its code, then the payload's length in bits as EWE.
        let mut value_head = alloc::vec![b'v', code];
        let bits = (tail_len as u64) << 3;
        let bits = usize::try_from(bits).expect("wrapped payload exceeds 512 MiB, the limit of a 32-bit length-in-bits");
        value_head.extend_from_slice(&bits.encode_number());
        let mut pieces = self.encode_far_around(&[(tail, value_head, tail_len)]);
        let after = pieces.pop().expect("a piece after the payload");
        (pieces.pop().expect("a piece before the payload"), after)
    }

    /// As [`Self::encode_far_with_tail`] with one or more fields after the section's own, each a bit-packed tensor `p` of `(name, bit_depth, shape)`, whose packed bytes (`BitPackedTensor::data`) the caller writes itself: returns the n + 1 pieces around the n payloads, so `pieces[0] ‖ data[0] ‖ pieces[1] ‖ … ‖ data[n - 1] ‖ pieces[n]` is exactly what [`Self::encode_far`] writes with those fields added.
    /// For planes of exact sums too large to copy into a section (a stacked RAW frame).
    pub fn encode_far_with_packed_tails(&self, tails: &[(&str, u8, &[usize])]) -> Vec<Vec<u8>> {
        use crate::encoding::traits::EncodeNumber;
        let tails: Vec<(&str, Vec<u8>, usize)> = tails
            .iter()
            .map(|&(name, bit_depth, shape)| {
                let elements = crate::types::packed_view::shape_elements(shape).expect("bit-packed tensor shape overflows the address space");
                let len = crate::types::packed_view::packed_bytes(elements, bit_depth).expect("bit-packed tensor bit length overflows the address space");
                // The value's head as VsfType::flatten writes a `p`: rank, bits a sample, each dimension.
                let mut value_head = alloc::vec![b'p'];
                value_head.extend_from_slice(&shape.len().encode_number());
                value_head.push(bit_depth);
                for &d in shape {
                    value_head.extend_from_slice(&d.encode_number());
                }
                (name, value_head, len)
            })
            .collect();
        self.encode_far_around(&tails)
    }

    /// The far form around payloads the caller writes: each tail is a field name, its value's bytes before the payload, and the payload's length.
    fn encode_far_around(&self, tails: &[(&str, Vec<u8>, usize)]) -> Vec<Vec<u8>> {
        let fields: Vec<Vec<u8>> = self.fields.iter().map(|f| f.flatten()).collect();
        // Each tail field as VsfField::flatten writes it: `(` name `:` the value's head, the payload, `)`.
        let tail_heads: Vec<Vec<u8>> = tails
            .iter()
            .map(|(name, value_head, _)| {
                let mut h = alloc::vec![b'('];
                h.extend_from_slice(&VsfType::d(crate::types::Ascii::name(name)).flatten());
                h.push(b':');
                h.extend_from_slice(value_head);
                h
            })
            .collect();
        let tails_len: usize = tails.iter().zip(&tail_heads).map(|((_, _, len), h)| h.len() + len + 1).sum();
        let fields_len: usize = fields.iter().map(|f| f.len()).sum::<usize>() + tails_len;
        let name_bytes = VsfType::d(crate::types::Ascii::name(&self.name)).flatten();
        let n_encoded = VsfType::n(self.fields.len() + tails.len()).flatten();
        // Inclusive b{}, iterated until its own width is stable, as encode_far does.
        let base_without_b = 1 + name_bytes.len() + n_encoded.len() + fields_len + 1;
        let mut b_encoded = VsfType::b(base_without_b, true).flatten();
        loop {
            let new_b = VsfType::b(base_without_b + b_encoded.len(), true).flatten();
            if new_b.len() == b_encoded.len() {
                b_encoded = new_b;
                break;
            }
            b_encoded = new_b;
        }
        let mut head = Vec::new();
        head.push(b'[');
        head.extend_from_slice(&name_bytes);
        head.extend_from_slice(&n_encoded);
        head.extend_from_slice(&b_encoded);
        for f in fields {
            head.extend_from_slice(&f);
        }
        let mut pieces = alloc::vec![head];
        for h in tail_heads {
            pieces.last_mut().expect("the head is a piece").extend_from_slice(&h);
            pieces.push(alloc::vec![b')']);
        }
        pieces.last_mut().expect("the head is a piece").push(b']');
        pieces
    }

    /// Parse a section from bytes (low-level, schema-agnostic)
    ///
    /// Expects format: `[d"section_name"(d"field":value)...]` Updates ptr to point after the closing `]`
    ///
    /// This is the **low-level** parsing API that extracts raw data without validation. Each field is stored as a single `VsfField` with one value.
    ///
    /// For **schema-validated** parsing with type constraints and multi-value field support, use [`crate::schema::SectionBuilder::parse()`] instead. That API validates against a schema and returns a builder for the parse→modify→encode workflow.
    ///
    /// # Use Cases
    /// - Reading unknown/arbitrary VSF data
    /// - Debugging or inspecting files
    /// - Building tooling that handles any section type
    /// - When you don't have or need a schema
    pub fn parse(data: &[u8], ptr: &mut usize) -> Result<Self, String> {
        // Expect '['
        if *ptr >= data.len() || data[*ptr] != b'[' {
            return Err(format!(
                "Expected '[' at position {}, found {:?}",
                ptr,
                data.get(*ptr)
            ));
        }
        let section_start = *ptr;
        *ptr += 1;

        // For sections <1MB, no name is present - fields start immediately with '(' For sections >1MB, name is REQUIRED with n{count}b{length}: [d"name"n{count}b{length}(fields...)]
        let (name, length_hint, count_hint) = if *ptr < data.len() && data[*ptr] == b'(' {
            // No name - section within 1MB of header
            (String::from(""), None, None)
        } else {
            // Parse section name
            // A byte here that opens no field must begin the far form's name: anything else is a stray byte, and the error says where it is and what it is.
            let opener = stray_byte_msg("VsfSection: after '['", data, *ptr);
            let section_name = match crate::parse(data, ptr)
                .map_err(|e| format!("{opener}: no field '(' and no far-form section name ({e})"))?
            {
                VsfType::d(s) => s,
                other => {
                    return Err(format!("{opener}: {}", crate::type_mismatch_err!(
                        "no field '(' and no far-form section name (d type)",
                        other
                    )))
                }
            };

            // When section name is present, n{count} and b{length} are REQUIRED Parse n{count}
            let count = match crate::parse(data, ptr) {
                Ok(VsfType::n(c)) => c,
                Ok(other) => {
                    return Err(crate::type_mismatch_err!(
                        "VsfSection: Expected n{{count}} after section name",
                        other
                    ))
                }
                Err(e) => return Err(format!("VsfSection: Failed to parse n{{count}}: {}", e)),
            };

            // Parse b{length}
            let length = match crate::parse(data, ptr) {
                Ok(VsfType::b(len, _)) => len,
                Ok(other) => {
                    return Err(crate::type_mismatch_err!(
                        "VsfSection: Expected b{{length}} after n{{count}}",
                        other
                    ))
                }
                Err(e) => return Err(format!("VsfSection: Failed to parse b{{length}}: {}", e)),
            };

            (section_name.into_string(), Some(length), Some(count))
        };

        let mut fields = Vec::new();

        // Parse fields until ']'
        // The grammar is exact: fields sit edge to edge, so the byte at a field boundary opens a field or closes the section (the owner, 2026-12-09: vsf refuses stray bytes).
        // Every writer puts them so: `VsfField::flatten` ends at its `)`, and `encode_at_offset`, `encode_far` and `encode_far_around` join the fields with nothing between and close with `]`; the format defines no padding or alignment inside a section.
        while *ptr < data.len() && data[*ptr] != b']' {
            if data[*ptr] != b'(' {
                return Err(format!("{}: neither a field's '(' nor the closing ']'", stray_byte_msg("VsfSection: between fields", data, *ptr)));
            }
            let field = VsfField::parse(data, ptr)?;
            fields.push(field);
        }

        // Expect ']'
        if *ptr >= data.len() || data[*ptr] != b']' {
            return Err(format!(
                "Expected ']' at position {}, found {:?}",
                ptr,
                data.get(*ptr)
            ));
        }
        *ptr += 1;

        // Validate length hint if present (section_start to current position)
        let actual_length = *ptr - section_start;
        if let Some(expected) = length_hint {
            if actual_length != expected {
                // Don't fail - just log for forensics. The hints are informational. In debug builds this could warn, but we want to parse corrupted files.
            }
        }

        // Validate count hint if present
        if let Some(expected) = count_hint {
            if fields.len() != expected {
                // Same - informational, don't fail parse
            }
        }

        Ok(Self {
            name,
            fields,
            length_hint,
            count_hint,
        })
    }

    /// Get a field by name
    pub fn get_field(&self, name: &str) -> Option<&VsfField> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// Get all fields with a given name (for repeated fields like "peer")
    pub fn get_fields(&self, name: &str) -> Vec<&VsfField> {
        self.fields.iter().filter(|f| f.name == name).collect()
    }

    // ── Semantic accessors (2026-09-08): read a named field by MEANING, not representation. The width/variant rules live HERE, once — `uint` rides as_u64 (an auto-sized write decodes as the smallest concrete width, so exact-variant matches never fire on wire values: the ek parse-death class), `eagle` rides as_eagle (same doctrine for the e-family), `text` takes x/a/d alike. First value of the first matching field — the dominant single-value idiom; multi-value rows keep the manual walk. Absent or wrong-typed reads None: readers stay total, the additive-evolution contract. ──

    /// First value of `name` as UTF-8 text (x/a/d).
    pub fn text(&self, name: &str) -> Option<&str> {
        self.first_value(name).and_then(|v| v.as_string())
    }

    /// First value of `name` as a width-agnostic unsigned integer.
    pub fn uint(&self, name: &str) -> Option<u64> {
        self.first_value(name).and_then(|v| v.as_u64())
    }

    /// First value of `name` as a width-agnostic signed integer (unsigned wire values that fit also answer).
    pub fn int(&self, name: &str) -> Option<i64> {
        self.first_value(name).and_then(|v| v.as_i64())
    }

    /// First value of `name` as eagle-time oscillations, width-agnostic across the e-family.
    pub fn eagle(&self, name: &str) -> Option<i64> {
        self.first_value(name).and_then(|v| v.as_eagle())
    }

    /// First value of `name` as raw bytes (hash family, keys, signatures, wrapped/vector data).
    pub fn bytes(&self, name: &str) -> Option<&[u8]> {
        self.first_value(name).and_then(|v| v.as_bytes())
    }

    /// First value of `name` as exactly 32 bytes — the hash/pubkey convenience (None on any other length).
    pub fn bytes32(&self, name: &str) -> Option<[u8; 32]> {
        self.bytes(name).and_then(|b| <[u8; 32]>::try_from(b).ok())
    }

    /// Is the flag `name` set? True for a present zero-value field OR a truthy unsigned (both flag idioms in the wild).
    pub fn flag(&self, name: &str) -> bool {
        match self.get_field(name) {
            Some(f) if f.values.is_empty() => true,
            Some(f) => f.values.first().and_then(|v| v.as_u64()).is_some_and(|n| n != 0),
            None => false,
        }
    }

    fn first_value(&self, name: &str) -> Option<&VsfType> {
        self.get_field(name).and_then(|f| f.values.first())
    }

    // ── Semantic setters — the writing twins. Auto-sized numerics (EWE: the encoder picks the narrowest width; readers above don't care), e6 for times, x for text. Each `set_*` APPENDS a field; the `_opt` forms are the additive-field idiom (absent Option = absent field = None on read). ──

    /// Append a UTF-8 text field.
    pub fn set_text(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.add_field(name, VsfType::x(value.into()));
    }

    /// Append a text field only when Some — the additive-optional idiom.
    pub fn set_text_opt(&mut self, name: impl Into<String>, value: Option<impl Into<String>>) {
        if let Some(v) = value {
            self.set_text(name, v);
        }
    }

    /// Append an auto-sized unsigned field.
    pub fn set_uint(&mut self, name: impl Into<String>, value: u64) {
        self.add_field(name, VsfType::u(value as usize, false));
    }

    /// Append an auto-sized signed field.
    pub fn set_int(&mut self, name: impl Into<String>, value: i64) {
        self.add_field(name, VsfType::i(value as isize));
    }

    /// Append an eagle-time field (e6, the standard form).
    pub fn set_eagle(&mut self, name: impl Into<String>, value: i64) {
        self.add_field(name, VsfType::e(crate::types::EtType::e6(value)));
    }

    /// Append an eagle-time field only when Some.
    pub fn set_eagle_opt(&mut self, name: impl Into<String>, value: Option<i64>) {
        if let Some(v) = value {
            self.set_eagle(name, v);
        }
    }
}

// ── Nested sections (2026-12-09): a section as a value of a field of another section, `(name:[(field:value)…])`. The field's name is the nested section's name, the body is the near form `[ fields ]` (an empty one is `[]`), and a field may hold several (`(slot:[…],[…])`) or be repeated. A nested section has no table-of-contents entry: its bytes are inside its parent's, so every hash and signature over the parent covers it. Nothing here recurses over the data, so a hostile file nested as deep as its length allows costs heap in proportion to its bytes and no stack: the reader, the writer, `Clone`, `==`, `Drop` and the walk below all keep their place on an explicit stack. ──

/// A section held as a value: `VsfType::section`. It reads as the [`VsfSection`] it holds (`Deref`).
pub struct NestedSection(Box<VsfSection>);

fn hollow() -> VsfSection {
    VsfSection { name: String::new(), fields: Vec::new(), length_hint: None, count_hint: None }
}

impl NestedSection {
    pub fn new(section: VsfSection) -> Self {
        NestedSection(Box::new(section))
    }

    /// The section itself, owned.
    pub fn into_section(mut self) -> VsfSection {
        core::mem::replace(&mut *self.0, hollow())
    }
}

impl From<VsfSection> for NestedSection {
    fn from(section: VsfSection) -> Self {
        NestedSection::new(section)
    }
}

impl core::ops::Deref for NestedSection {
    type Target = VsfSection;
    fn deref(&self) -> &VsfSection {
        &self.0
    }
}

impl core::ops::DerefMut for NestedSection {
    fn deref_mut(&mut self) -> &mut VsfSection {
        &mut self.0
    }
}

/// Dismantled from the outside in: each nested section hands its fields to one list before it is dropped, so no drop runs inside another's.
impl Drop for NestedSection {
    fn drop(&mut self) {
        let mut pending: Vec<VsfField> = core::mem::take(&mut self.0.fields);
        while let Some(mut field) = pending.pop() {
            for value in field.values.iter_mut() {
                if let VsfType::section(nested) = value {
                    pending.append(&mut nested.0.fields);
                }
            }
        }
    }
}

impl Clone for NestedSection {
    fn clone(&self) -> Self {
        let mut open: Vec<VsfSection> = Vec::new();
        for event in self.walk() {
            match event {
                SectionEvent::Open(section, _) => open.push(VsfSection { name: section.name.clone(), fields: Vec::with_capacity(section.fields.len()), length_hint: section.length_hint, count_hint: section.count_hint }),
                SectionEvent::Field(field) => open.last_mut().expect("a field is inside a section").fields.push(VsfField { name: field.name.clone(), values: Vec::with_capacity(field.values.len()) }),
                SectionEvent::Value(value, _) => open.last_mut().and_then(|s| s.fields.last_mut()).expect("a value is inside a field").values.push(value.clone()),
                SectionEvent::FieldEnd => {}
                SectionEvent::Close => {
                    let done = open.pop().expect("a close follows its open");
                    match open.last_mut() {
                        Some(parent) => parent.fields.last_mut().expect("a nested section is inside a field").values.push(VsfType::section(NestedSection::new(done))),
                        None => return NestedSection::new(done),
                    }
                }
            }
        }
        unreachable!("a walk ends with the close of its root")
    }
}

/// The same fields with the same values in the same order, all the way down. A nested section's own name is its field's, so it is compared there.
impl PartialEq for NestedSection {
    fn eq(&self, other: &Self) -> bool {
        let (mut left, mut right) = (self.walk(), other.walk());
        loop {
            match (left.next(), right.next()) {
                (None, None) => return true,
                (Some(SectionEvent::Open(a, _)), Some(SectionEvent::Open(b, _))) if a.fields.len() == b.fields.len() => {}
                (Some(SectionEvent::Field(a)), Some(SectionEvent::Field(b))) if a.name == b.name && a.values.len() == b.values.len() => {}
                (Some(SectionEvent::Value(a, _)), Some(SectionEvent::Value(b, _))) if a == b => {}
                (Some(SectionEvent::FieldEnd), Some(SectionEvent::FieldEnd)) | (Some(SectionEvent::Close), Some(SectionEvent::Close)) => {}
                _ => return false,
            }
        }
    }
}

/// One level only: the fields' names and how many values each holds. A section nested inside prints as `[…]`, so printing a deep value costs no stack.
impl core::fmt::Debug for NestedSection {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "[")?;
        for field in &self.0.fields {
            write!(f, "({}", field.name)?;
            for (idx, value) in field.values.iter().enumerate() {
                write!(f, "{}", if idx == 0 { ":" } else { "," })?;
                match value {
                    VsfType::section(_) => write!(f, "[…]")?,
                    other => write!(f, "{other:?}")?,
                }
            }
            write!(f, ")")?;
        }
        write!(f, "]")
    }
}

/// One step of [`VsfSection::walk`].
pub enum SectionEvent<'a> {
    /// A section begins: the root first, then each nested one where it sits among its field's values (the number is its place there, from 0).
    Open(&'a VsfSection, usize),
    /// A field of the section now open begins.
    Field(&'a VsfField),
    /// A value that is not a section, and its place among its field's values, from 0.
    Value(&'a VsfType, usize),
    /// The field now open ends.
    FieldEnd,
    /// The section now open ends.
    Close,
}

struct WalkFrame<'a> {
    section: &'a VsfSection,
    field: usize,
    value: usize,
    in_field: bool,
}

/// A section and everything nested in it, in wire order, with no recursion: [`VsfSection::walk`].
pub struct SectionWalk<'a> {
    root: Option<&'a VsfSection>,
    stack: Vec<WalkFrame<'a>>,
}

impl<'a> Iterator for SectionWalk<'a> {
    type Item = SectionEvent<'a>;

    fn next(&mut self) -> Option<SectionEvent<'a>> {
        if let Some(root) = self.root.take() {
            self.stack.push(WalkFrame { section: root, field: 0, value: 0, in_field: false });
            return Some(SectionEvent::Open(root, 0));
        }
        let frame = self.stack.last_mut()?;
        let section = frame.section;
        if frame.field == section.fields.len() {
            self.stack.pop();
            return Some(SectionEvent::Close);
        }
        let field = &section.fields[frame.field];
        if !frame.in_field {
            frame.in_field = true;
            frame.value = 0;
            return Some(SectionEvent::Field(field));
        }
        if frame.value == field.values.len() {
            frame.in_field = false;
            frame.field += 1;
            return Some(SectionEvent::FieldEnd);
        }
        let place = frame.value;
        frame.value += 1;
        match &field.values[place] {
            VsfType::section(nested) => {
                let nested: &'a VsfSection = nested;
                self.stack.push(WalkFrame { section: nested, field: 0, value: 0, in_field: false });
                Some(SectionEvent::Open(nested, place))
            }
            value => Some(SectionEvent::Value(value, place)),
        }
    }
}

impl VsfSection {
    /// Nest `section` in this one: a field named as `section` is, whose value is the section. Call it again for another of the same name; they read back in order with [`Self::nested_sections`].
    ///
    /// # Panics
    /// Panics if the nested section's name is not a valid field name.
    pub fn add_nested_section(&mut self, section: VsfSection) {
        validate_name(&section.name).unwrap_or_else(|e| panic!("Invalid nested section name: {}", e));
        self.fields.push(VsfField { name: section.name.clone(), values: vec![VsfType::section(NestedSection::new(section))] });
    }

    /// Nest `section` under `name`, whatever the section itself is called: on the wire a nested section is named by its field alone.
    ///
    /// # Panics
    /// Panics if `name` is not a valid field name.
    pub fn add_nested_section_as(&mut self, name: impl Into<String>, mut section: VsfSection) {
        section.name = name.into();
        self.add_nested_section(section);
    }

    /// [`Self::add_nested_section`] in the builder pattern.
    pub fn nested(mut self, section: VsfSection) -> Self {
        self.add_nested_section(section);
        self
    }

    /// Every section nested directly in this one under `name`, in order, whether each sits in its own field or several share one.
    pub fn nested_sections<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a VsfSection> + 'a {
        self.fields.iter().filter(move |f| f.name == name).flat_map(|f| f.values.iter()).filter_map(VsfType::as_section)
    }

    /// The first section nested directly in this one under `name`.
    pub fn nested_section(&self, name: &str) -> Option<&VsfSection> {
        self.fields.iter().filter(|f| f.name == name).flat_map(|f| f.values.iter()).find_map(VsfType::as_section)
    }

    /// This section and every section nested in it as a flat run of events in wire order. The walk keeps its place on the heap, so the depth of the data costs no stack.
    pub fn walk(&self) -> SectionWalk<'_> {
        SectionWalk { root: Some(self), stack: Vec::new() }
    }

    /// The bytes of this section as a value: `[ fields ]`, the near form, written even when it has no fields. What `VsfType::section` flattens to.
    pub fn encode_nested(&self) -> Vec<u8> {
        // The pieces first (each value flattened once, the punctuation between them), then one buffer of their exact length, as `encode` does: grown as it was filled, a large value doubled it.
        let mut pieces: Vec<Vec<u8>> = Vec::new();
        for event in self.walk() {
            match event {
                SectionEvent::Open(_, place) => pieces.push(if place > 0 { vec![b',', b'['] } else { vec![b'['] }),
                SectionEvent::Field(field) => {
                    let mut head = vec![b'('];
                    head.extend_from_slice(&VsfType::d(crate::types::Ascii::name(&field.name)).flatten());
                    if !field.values.is_empty() {
                        head.push(b':');
                    }
                    pieces.push(head);
                }
                SectionEvent::Value(value, place) => {
                    if place > 0 {
                        pieces.push(vec![b',']);
                    }
                    pieces.push(value.flatten());
                }
                SectionEvent::FieldEnd => pieces.push(vec![b')']),
                SectionEvent::Close => pieces.push(vec![b']']),
            }
        }
        let mut bytes = Vec::with_capacity(pieces.iter().map(|p| p.len()).sum());
        for piece in pieces {
            bytes.extend_from_slice(&piece);
        }
        bytes
    }

    /// The length of [`Self::encode_nested`], counted without writing it.
    pub fn nested_len(&self) -> usize {
        let mut len = 0usize;
        for event in self.walk() {
            len += match event {
                SectionEvent::Open(_, place) => 1 + (place > 0) as usize,
                SectionEvent::Field(field) => 1 + VsfType::d(crate::types::Ascii::name(&field.name)).byte_len() + !field.values.is_empty() as usize,
                SectionEvent::Value(value, place) => value.byte_len() + (place > 0) as usize,
                SectionEvent::FieldEnd | SectionEvent::Close => 1,
            };
        }
        len
    }
}

/// A section being read: the field that holds it, the fields finished so far, and the field now open.
struct ReadFrame {
    name: String,
    fields: Vec<VsfField>,
    open: Option<VsfField>,
}

/// Read a nested section, the pointer just past its `[`. Called by the value parser. The sections nested inside it are named after the fields that hold them; its own name is left empty for the field reader that asked for the value to fill in ([`VsfField::parse`], the schema reader, the lazy walk).
///
/// The grammar is exact: `[` then fields, each `(` name `)` or `(` name `:` value {`,` value} `)`, then `]`, with nothing between. A value that is itself a section is read here, on the heap's stack of open sections, never by calling back into the value parser, so the depth of the input costs no stack; every other value goes to the value parser, which cannot reach a section (a renderable object reads its own values).
// WHY/PROOF: every byte read here is untrusted file or network input. Each `.get` is the end-of-buffer test that turns a truncated or forged section into an Err instead of an out-of-bounds panic; the stack of open sections grows by one entry for each `[` the input holds, so its size is bounded by the input's own length.
pub(crate) fn parse_nested(data: &[u8], ptr: &mut usize) -> Result<NestedSection, crate::decoding::traits::DecodeError> {
    use crate::decoding::traits::DecodeError;
    let eof = |what: &str| DecodeError::UnexpectedEofMsg(format!("nested section ends inside {what}"));
    let mut stack: Vec<ReadFrame> = vec![ReadFrame { name: String::new(), fields: Vec::new(), open: None }];
    loop {
        let frame = stack.last_mut().expect("the section being read is on the stack");
        let Some(field) = frame.open.as_mut() else {
            // Between fields: a field opens or the section closes.
            match data.get(*ptr) {
                None => return Err(eof("a section")),
                Some(b'(') => {
                    *ptr += 1;
                    let name = match crate::parse(data, ptr)? {
                        VsfType::d(name) => name.into_string(),
                        other => return Err(DecodeError::InvalidDataMsg(crate::type_mismatch_err!("nested section: expected a field name (d)", other))),
                    };
                    let mut field = VsfField { name, values: Vec::new() };
                    match data.get(*ptr) {
                        None => return Err(eof("a field")),
                        Some(b')') => {
                            *ptr += 1;
                            frame.fields.push(field);
                        }
                        Some(b':') => {
                            *ptr += 1;
                            // The first value, or the `[` of a section that is the first value.
                            value_start(&format!("nested section: field '{}'", field.name), data.get(*ptr).copied(), *ptr, true).map_err(DecodeError::InvalidDataMsg)?;
                            match data.get(*ptr) {
                                None => return Err(eof("a field")),
                                Some(b'[') => {
                                    *ptr += 1;
                                    let name = field.name.clone();
                                    frame.open = Some(field);
                                    stack.push(ReadFrame { name, fields: Vec::new(), open: None });
                                }
                                Some(_) => {
                                    field.values.push(crate::parse(data, ptr)?);
                                    frame.open = Some(field);
                                }
                            }
                        }
                        Some(&other) => return Err(DecodeError::InvalidDataMsg(format!("nested section: expected ':' or ')' after a field name at {}, found byte {other}", *ptr))),
                    }
                }
                Some(b']') => {
                    *ptr += 1;
                    let done = stack.pop().expect("the section being read is on the stack");
                    let section = NestedSection::new(VsfSection { name: done.name, fields: done.fields, length_hint: None, count_hint: None });
                    match stack.last_mut() {
                        None => return Ok(section),
                        Some(parent) => parent.open.as_mut().expect("a nested section was opened inside a field").values.push(VsfType::section(section)),
                    }
                }
                Some(&other) => return Err(DecodeError::InvalidDataMsg(format!("nested section: expected '(' or ']' at {}, found byte {other}", *ptr))),
            }
            continue;
        };
        // After a value: another follows, or the field closes.
        match data.get(*ptr) {
            None => return Err(eof("a field")),
            Some(b')') => {
                *ptr += 1;
                let field = frame.open.take().expect("the field is open");
                frame.fields.push(field);
            }
            Some(b',') => {
                *ptr += 1;
                value_start(&format!("nested section: field '{}'", field.name), data.get(*ptr).copied(), *ptr, false).map_err(DecodeError::InvalidDataMsg)?;
                match data.get(*ptr) {
                    None => return Err(eof("a field")),
                    Some(b'[') => {
                        *ptr += 1;
                        let name = field.name.clone();
                        stack.push(ReadFrame { name, fields: Vec::new(), open: None });
                    }
                    Some(_) => field.values.push(crate::parse(data, ptr)?),
                }
            }
            Some(&other) => return Err(DecodeError::InvalidDataMsg(format!("nested section: field '{}': stray byte G#{other:02X} at {} after a value, where only a ',' and another value or the closing ')' may stand (a missing comma)", field.name, *ptr))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Semantic accessors: meaning over representation. An auto-sized write decodes as the narrowest concrete width and STILL answers `uint`; e5/e6 both answer `eagle`; both flag idioms read true; absent/wrong-typed reads are None (total readers, the additive contract).
    #[test]
    fn semantic_accessors_are_width_agnostic_and_total() {
        let mut s = VsfSection::new("t");
        // `a` not `x` here: the default test build has no Huffman feature, and the accessor covers both alike.
        s.add_field("name", VsfType::a(crate::types::Ascii::lit("Ada")));
        s.set_uint("small", 7); // auto-sized: decodes u3 on the wire, must still answer uint()
        s.set_uint("big", 4_000_000_000);
        s.set_int("neg", -5);
        s.set_eagle("when", 2_555_000_000_000_000_000);
        s.add_field("when5", VsfType::e(crate::types::EtType::e5(1234)));
        s.add_field("h", VsfType::hp(vec![9u8; 32]));
        s.add_flag("armed");
        s.add_field("armed_u", VsfType::u0(true));
        // Round-trip thru the wire so accessors face DECODED variants, not the ones we wrote.
        let bytes = s.encode();
        let mut ptr = 0;
        let d = VsfSection::parse(&bytes, &mut ptr).unwrap();
        assert_eq!(d.text("name"), Some("Ada"));
        assert_eq!(d.uint("small"), Some(7));
        assert_eq!(d.uint("big"), Some(4_000_000_000));
        assert_eq!(d.int("neg"), Some(-5));
        assert_eq!(d.eagle("when"), Some(2_555_000_000_000_000_000));
        assert_eq!(d.eagle("when5"), Some(1234));
        assert_eq!(d.bytes32("h"), Some([9u8; 32]));
        assert!(d.flag("armed") && d.flag("armed_u"));
        // Totality: absent and wrong-typed are None/false, never a panic or error.
        assert_eq!(d.text("nope"), None);
        assert_eq!(d.uint("name"), None);
        assert_eq!(d.eagle("h"), None);
        assert!(!d.flag("nope"));
        // The optional-setter idiom: None writes nothing.
        let mut o = VsfSection::new("o");
        o.set_eagle_opt("t", None::<i64>);
        assert!(o.fields.is_empty());
    }

    /// Header-only sections are first-class: a zero-field section builds to a name-only TOC entry with NO body (the ping/ack/empty-registry shape), and primary_section reads it back as a zero-field section carrying the TOC name — while a TOC entry that CLAIMS a body with none present still fails loudly.
    #[test]
    fn test_primary_section_reads_header_only_and_body_forms() {
        // Zero-field section → header-only file.
        let empty = crate::VsfBuilder::new()
            .creation_time_oscillations(crate::eagle_time_oscillations())
            .add_section_direct(VsfSection::new("ping"))
            .build()
            .unwrap();
        let (header, header_end) = VsfHeader::decode(&empty).unwrap();
        assert_eq!(header_end, empty.len(), "header-only file has no body bytes");
        let section = header.primary_section(&empty, header_end).unwrap();
        assert_eq!(section.name, "ping");
        assert!(section.fields.is_empty());

        // One-field section → anonymous near-form body; the TOC name is resolved onto it.
        let mut s = VsfSection::new("pong");
        s.add_field("x", crate::VsfType::u(7, false));
        let one = crate::VsfBuilder::new()
            .creation_time_oscillations(crate::eagle_time_oscillations())
            .add_section_direct(s)
            .build()
            .unwrap();
        let (header, header_end) = VsfHeader::decode(&one).unwrap();
        let section = header.primary_section(&one, header_end).unwrap();
        assert_eq!(section.name, "pong");
        assert_eq!(section.fields.len(), 1);

        // Truncation stays an error: chop the body off the one-field file — the TOC still claims it.
        let truncated = &one[..header_end];
        let (header, header_end) = VsfHeader::decode(truncated).unwrap();
        let err = header.primary_section(truncated, header_end).unwrap_err();
        assert!(err.contains("truncated"), "claimed-body-missing must fail loudly: {err}");
    }

    #[test]
    fn test_header_encoding() {
        let mut header = VsfHeader::new(crate::VSF_VERSION, crate::VSF_BACKWARD_COMPAT);
        header.add_field(HeaderField {
            name: "test section".to_string(),
            hash: None,
            signature: None,
            key: None,
            offset_bytes: 512,
            size_bytes: 256,
            child_count: 3,
            inline_values: Vec::new(),
        });

        let encoded = header.encode().unwrap();

        // Verify magic number (RÅ is 3 bytes in UTF-8: 0x52, 0xC3, 0x85)
        assert_eq!(&encoded[0..3], "RÅ".as_bytes());
        assert_eq!(encoded[3], b'<');

        // Should contain header markers
        assert!(encoded.contains(&b'z')); // Version
        assert!(encoded.contains(&b'y')); // Backward compat
        assert!(encoded.contains(&b'n')); // Count (was 'c', now 'n')
        assert!(encoded.contains(&b'>')); // Header end
    }

    /// Regression: update_header_length must NOT strip the l (file length) field. Before the fix the b-value scan overran the l marker, drained the whole l field, and VsfHeader::decode then reported file_length = 0 on the encode/rebuild path.
    #[test]
    fn test_update_header_length_preserves_file_length() {
        let mut header = VsfHeader::new(crate::VSF_VERSION, crate::VSF_BACKWARD_COMPAT);
        header.add_field(HeaderField {
            name: "payload".to_string(),
            hash: None,
            signature: None,
            key: None,
            offset_bytes: 0,
            size_bytes: 128,
            child_count: 0,
            inline_values: Vec::new(),
        });

        // Encode via the VsfHeader::encode path, then finalise the lengths in place.
        let mut bytes = header.encode().unwrap();
        VsfHeader::update_header_length(&mut bytes).unwrap();

        // Decode the finalised bytes and confirm the file length survived.
        let (decoded, header_end) = VsfHeader::decode(&bytes).unwrap();
        assert_ne!(decoded.file_length, 0, "file_length was stripped to 0");
        assert_eq!(
            decoded.file_length,
            bytes.len(),
            "file_length must equal the finalised document length"
        );
        // The whole header must still parse cleanly (no overrun / trailing garbage before '>').
        assert_eq!(header_end, bytes.len());
    }

    #[test]
    fn test_section_encoding() {
        let mut section = VsfSection::new("test");
        section.add_field("width", VsfType::u(4096, false));
        section.add_field("height", VsfType::u(3072, false));

        let encoded = section.encode();

        // Verify no preamble (starts with '[')
        assert_eq!(encoded[0], b'[');
        assert_eq!(encoded[encoded.len() - 1], b']');

        // Verify parentheses for fields
        assert!(encoded.contains(&b'('));
        assert!(encoded.contains(&b')'));
        assert!(encoded.contains(&b':')); // Separator
    }

    #[test]
    fn test_field_syntax_variations() {
        let mut section = VsfSection::new("test");

        // Test flag/marker (no values, no colon)
        section.add_flag("enabled");

        // Test single value (colon + value)
        section.add_field("width", VsfType::u(1920, false));

        // Test multi-value (colon + comma-separated values)
        section.add_field_multi(
            "resolution",
            vec![VsfType::u(1920, false), VsfType::u(1080, false)],
        );

        let encoded = section.encode();
        let encoded_str = String::from_utf8_lossy(&encoded);

        // Flag should have no colon: (d"enabled")
        assert!(encoded_str.contains("enabled"));
        // Find the enabled field and verify no colon after it
        let enabled_pos = encoded_str.find("enabled").unwrap();
        let after_enabled = &encoded_str[enabled_pos + 7..enabled_pos + 8];
        assert_eq!(after_enabled, ")"); // Should close immediately, no colon

        // Single value should have colon
        assert!(encoded_str.contains("width"));

        // Multi-value should have comma
        assert!(encoded.contains(&b','));
    }

    #[test]
    fn test_validate_name_valid() {
        assert!(validate_name("camera").is_ok());
        assert!(validate_name("iso_speed").is_ok());
        assert!(validate_name("camera.sensor").is_ok());
        assert!(validate_name("lens_min_focal_m").is_ok());
        assert!(validate_name("shutter_time_s").is_ok());
        assert!(validate_name("test123").is_ok());
        assert!(validate_name("camera2").is_ok());
        assert!(validate_name("camera.sensor.temperature").is_ok());
        assert!(validate_name("a").is_ok());
        assert!(validate_name("a1").is_ok());
        assert!(validate_name("a_b_c").is_ok());
    }

    #[test]
    fn test_validate_name_invalid() {
        // Empty
        assert!(validate_name("").is_err());

        // Uppercase
        assert!(validate_name("Camera").is_err());
        assert!(validate_name("cameraA").is_err());

        // Invalid characters
        assert!(validate_name("iso speed").is_err()); // space
        assert!(validate_name("iso-speed").is_err()); // hyphen
        assert!(validate_name("camera(main)").is_err()); // paren
        assert!(validate_name("camera:sensor").is_err()); // colon
        assert!(validate_name("lens/model").is_err()); // slash

        // Invalid start
        assert!(validate_name("9camera").is_err()); // starts with digit
        assert!(validate_name("_camera").is_err()); // starts with underscore
        assert!(validate_name(".camera").is_err()); // starts with dot
        assert!(validate_name("1test").is_err()); // starts with digit

        // Invalid end
        assert!(validate_name("camera_").is_err()); // ends with underscore
        assert!(validate_name("camera.").is_err()); // ends with dot

        // Consecutive separators
        assert!(validate_name("camera..sensor").is_err()); // double dot
        assert!(validate_name("camera__sensor").is_err()); // double underscore

        // Invalid segment start in hierarchical names
        assert!(validate_name("camera.9sensor").is_err()); // segment starts with digit
        assert!(validate_name("camera._private").is_err()); // segment starts with underscore
    }

    #[test]
    #[should_panic(expected = "Invalid section name")]
    fn test_section_name_validation_panics() {
        VsfSection::new("Camera Sensor"); // uppercase and space
    }

    #[test]
    #[should_panic(expected = "Invalid field name")]
    fn test_field_name_validation_panics() {
        let mut section = VsfSection::new("camera");
        section.add_field("ISO Speed", VsfType::f5(800.0)); // uppercase and space
    }

    #[test]
    fn test_header_decode_basic() {
        // Create a simple header
        let mut header = VsfHeader::new(crate::VSF_VERSION, crate::VSF_BACKWARD_COMPAT);
        header.add_field(HeaderField {
            name: "test_section".to_string(),
            hash: None,
            signature: None,
            key: None,
            offset_bytes: 256,
            size_bytes: 128,
            child_count: 2,
            inline_values: Vec::new(),
        });

        // Encode it
        let encoded = header.encode().unwrap();

        // Decode it
        let (decoded, bytes_consumed) = VsfHeader::decode(&encoded).unwrap();

        // Verify decoded matches original
        assert_eq!(decoded.version, crate::VSF_VERSION);
        assert_eq!(decoded.backward_compat, crate::VSF_BACKWARD_COMPAT);
        assert_eq!(decoded.fields.len(), 1);
        assert_eq!(decoded.fields[0].name, "test_section");
        assert_eq!(decoded.fields[0].offset_bytes, 256);
        assert_eq!(decoded.fields[0].size_bytes, 128);
        assert_eq!(decoded.fields[0].child_count, 2);
        assert_eq!(bytes_consumed, encoded.len());
    }

    #[test]
    fn test_header_decode_with_crypto() {
        // Create a header with crypto fields
        let mut header = VsfHeader::new(crate::VSF_VERSION, crate::VSF_BACKWARD_COMPAT);
        header.add_field(HeaderField {
            name: "encrypted_section".to_string(),
            hash: Some(VsfType::hb(vec![0u8; 32])), // BLAKE3 rolling hash
            signature: Some(VsfType::ge(vec![0u8; 64])), // Ed25519 signature
            key: Some(VsfType::kx(vec![0u8; 32])),  // X25519 key
            offset_bytes: 512,
            size_bytes: 1024,
            child_count: 0,
            inline_values: Vec::new(),
        });

        // Encode it
        let encoded = header.encode().unwrap();

        // Decode it
        let (decoded, bytes_consumed) = VsfHeader::decode(&encoded).unwrap();

        // Verify decoded matches original
        assert_eq!(decoded.version, crate::VSF_VERSION);
        assert_eq!(decoded.fields.len(), 1);
        assert_eq!(decoded.fields[0].name, "encrypted_section");
        assert!(decoded.fields[0].hash.is_some());
        assert!(decoded.fields[0].signature.is_some());
        assert!(decoded.fields[0].key.is_some());
        assert_eq!(decoded.fields[0].child_count, 0);
        assert_eq!(bytes_consumed, encoded.len());
    }

    #[test]
    fn test_header_decode_invalid_magic() {
        let invalid = b"WRONG<";
        let result = VsfHeader::decode(invalid);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Invalid VSF magic number"));
    }

    #[test]
    fn test_header_decode_too_short() {
        let invalid = b"RA";
        let result = VsfHeader::decode(invalid);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Data too short"));
    }

    #[test]
    fn test_section_parse_roundtrip() {
        // Near form (≤1MB from file start): name lives ONLY in the header's section-pointer entry, not the body. Parse of a bare near-form body therefore yields name="" — by design, not data loss.
        let mut section = VsfSection::new("test_section");
        section.add_field("width", VsfType::u(1920, false));
        section.add_field("height", VsfType::u(1080, false));
        section.add_field("key", VsfType::ke(vec![1, 2, 3, 4, 5, 6, 7, 8]));

        // Encode to bytes
        let encoded = section.encode();

        // Parse back
        let mut ptr = 0;
        let parsed = VsfSection::parse(&encoded, &mut ptr).unwrap();

        // Verify roundtrip: fields survive; name is anonymous in the near form.
        assert_eq!(parsed.name, "");
        assert_eq!(parsed.fields.len(), 3);
        assert_eq!(parsed.fields[0].name, "width");
        assert_eq!(parsed.fields[1].name, "height");
        assert_eq!(parsed.fields[2].name, "key");

        // Test get_field helper
        let width = parsed.get_field("width").unwrap();
        assert_eq!(width.values.len(), 1);

        // Test get_fields for multiple
        let all_fields = parsed.get_fields("width");
        assert_eq!(all_fields.len(), 1);

        // Far form (>1MB): name + n{}b{} embedded for self-description; full name roundtrip.
        let far = section.encode_at_offset(2 * 1024 * 1024);
        let mut ptr = 0;
        let parsed_far = VsfSection::parse(&far, &mut ptr).unwrap();
        assert_eq!(parsed_far.name, "test_section");
        assert_eq!(parsed_far.fields.len(), 3);
    }

    #[test]
    fn test_section_encode_no_suffix_small_offset() {
        // Near form: no name, no n{}b{} suffix — fields start immediately. The name is the header's job.
        let mut section = VsfSection::new("test");
        section.add_field("value", VsfType::u(42, false));

        let encoded = section.encode_at_offset(0);

        assert_eq!(encoded[0], b'[');
        assert_eq!(encoded[1], b'('); // First field opens immediately; no d-name in body
    }

    #[test]
    fn test_section_encode_with_suffix_large_offset() {
        // Sections at >1MB offset SHOULD have n{}b{} suffix after name
        let mut section = VsfSection::new("test");
        section.add_field("value", VsfType::u(42, false));

        let offset_2mb = 2 * 1024 * 1024;
        let encoded = section.encode_at_offset(offset_2mb);

        // Should start with '[d' (name first)
        assert_eq!(encoded[0], b'[');
        assert_eq!(encoded[1], b'd'); // Name comes first

        // Parse it back and verify hints are captured
        let mut ptr = 0;
        let parsed = VsfSection::parse(&encoded, &mut ptr).unwrap();

        assert_eq!(parsed.name, "test");
        assert!(parsed.length_hint.is_some());
        assert!(parsed.count_hint.is_some());
        assert_eq!(parsed.length_hint.unwrap(), encoded.len());
        assert_eq!(parsed.count_hint.unwrap(), 1); // One field
    }

    #[test]
    fn test_section_parse_without_suffix() {
        // Near form parses without name or hints — anonymous body, fields intact.
        let mut section = VsfSection::new("legacy");
        section.add_field("data", VsfType::u(123, false));

        let encoded = section.encode(); // No offset = near form: no name, no suffix

        let mut ptr = 0;
        let parsed = VsfSection::parse(&encoded, &mut ptr).unwrap();

        assert_eq!(parsed.name, "");
        assert!(parsed.length_hint.is_none());
        assert!(parsed.count_hint.is_none());
        assert_eq!(parsed.fields.len(), 1);
        assert_eq!(parsed.fields[0].name, "data");
    }

    #[test]
    fn test_section_suffix_length_accuracy() {
        // Verify that the length in b{} matches actual section length (inclusive)
        let mut section = VsfSection::new("data");
        section.add_field("field1", VsfType::u(100, false));
        section.add_field("field2", VsfType::u(200, false));
        section.add_field("field3", VsfType::a(crate::types::Ascii::lit("hello")));

        let offset_5mb = 5 * 1024 * 1024;
        let encoded = section.encode_at_offset(offset_5mb);

        let mut ptr = 0;
        let parsed = VsfSection::parse(&encoded, &mut ptr).unwrap();

        // Length hint should match actual encoded length (inclusive encoding)
        assert_eq!(parsed.length_hint.unwrap(), encoded.len());
        // Count hint should match field count
        assert_eq!(parsed.count_hint.unwrap(), 3);
    }
}
