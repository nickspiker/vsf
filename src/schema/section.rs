//! Section schema and builder with named field encoding
//!
//! ## Design: Multi-Valued Fields with Named Encoding
//!
//! **Building phase (`Vec<FieldValue>` with multi-valued support):**
//! ```text
//! let section = schema.build()
//!     .set("iso", 800u32)?                 // Single value: FieldValue { name: "iso", values: [u5(800)] }
//!     .set_multi("size", vec![3u8, 4, 5])? // Multi-value: FieldValue { name: "size", values: [u3(3), u3(4), u3(5)] }
//!     .set_empty("cloudy")?                // Empty: FieldValue { name: "cloudy", values: [] }
//!     .encode()?;
//! ```
//!
//! **Wire format (Named fields with d-type keys):**
//! ```text
//! [d"camera" (d"iso":u5{800}) (d"size":u3{3},u3{4},u3{5}) (d"cloudy")]
//!    └─name   └─single value   └─multiple values         └─empty vector
//! ```
//! Each field is encoded as:
//! - `(d"field_name":val1,val2,val3)` for multi-valued fields
//! - `(d"field_name":value)` for single value
//! - `(d"field_name")` for empty vector (no colon!)
//!
//! **Why FieldValue with `Vec<VsfType>`?**
//! - Multi-valued fields: Support multiple values per field like `(d"size":u3{3},u3{4},u3{5})`
//! - Empty vectors: Fields can be present but empty like `(d"cloudy")`
//! - Type flexibility: Each value can be different VsfType (validated against constraint)
//! - Compressible: Field names compress well with dictionary compression
//!
//! **Why named field encoding on wire?**
//! - Type flexibility: Different sections can have different field types (u5, f6, etc.)
//! - Compressible: Field names compress well (3-15 chars become 1-2 bytes with dictionary compression)
//! - Order-independent parsing: Fields can be read in any order
//! - Optional fields: Missing fields are simply omitted from encoding
//! - Future-compatible: New fields can be added without breaking existing parsers
//!
//! **Concrete example with multi-valued fields:**
//! ```text
//! Schema defines:      ["iso", "size", "cloudy"]       (Vec<FieldSchema>)
//! Builder stores:      [FieldValue { name: "iso", values: [u5(800)] },
//!                       FieldValue { name: "size", values: [u3(3), u3(4), u3(5)] },
//!                       FieldValue { name: "cloudy", values: [] }]
//! Wire bytes:          [d"camera" (d"iso":u5{800}) (d"size":u3{3},u3{4},u3{5}) (d"cloudy")]
//! ```
//!
//! ## Parse → Modify → Encode Workflow
//! ```ignore
//! // Parse existing section
//! let mut builder = SectionBuilder::parse(schema, section_bytes)?;
//!
//! // Modify specific fields
//! builder = builder.set("iso", 1600u32)?;      // Update ISO
//! builder = builder.add_value("size", 6u8)?;   // Add value to existing field
//!
//! // Re-encode with changes
//! let updated_bytes = builder.encode()?;
//! ```

use super::constraint::TypeConstraint;
use super::conversions::{FromVsfType, IntoVsfType};
use super::field::FieldSchema;
use super::validate::{ValidationError, ValidationResult};
use crate::prelude::*;
use crate::VsfType;

/// A field with a name and vector of VsfType values
///
/// Fields can have:
/// - 0 values (empty): `(d"cloudy")` - field present but empty
/// - 1 value: `(d"port":u4{41641})` - single value
/// - N values: `(d"size":u3{3},u3{4},u3{5})` - multiple comma-separated values
#[derive(Debug, Clone)]
pub struct FieldValue {
    pub name: String,
    pub values: Vec<VsfType>,
}

impl FieldValue {
    /// Create a new field with the given name and values
    pub fn new(name: impl Into<String>, values: Vec<VsfType>) -> Self {
        Self {
            name: name.into(),
            values,
        }
    }

    /// Create an empty field (no values)
    pub fn empty(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            values: Vec::new(),
        }
    }

    /// Create a field with a single value
    pub fn single(name: impl Into<String>, value: VsfType) -> Self {
        Self {
            name: name.into(),
            values: vec![value],
        }
    }

    /// Flatten this field to wire format:
    /// - Empty: `(d"name")`
    /// - Single: `(d"name":value)`
    /// - Multi: `(d"name":val1,val2,val3)`
    pub fn flatten(&self) -> Vec<u8> {
        // The parts first, then one buffer of their exact length (grown as it was filled, the closing ')' after a large value doubled it).
        let name = VsfType::d(crate::types::Ascii::name(&self.name)).flatten();
        let values: Vec<Vec<u8>> = self.values.iter().map(|v| v.flatten()).collect();
        let mut bytes = Vec::with_capacity(1 + name.len() + values.iter().map(|v| v.len() + 1).sum::<usize>() + 1);

        // Opening parenthesis
        bytes.push(b'(');

        // Field name as d-type
        bytes.extend_from_slice(&name);

        // Values (if any)
        if !values.is_empty() {
            bytes.push(b':');
            for (i, value) in values.iter().enumerate() {
                if i > 0 {
                    bytes.push(b','); // Comma separator between values
                }
                bytes.extend_from_slice(value);
            }
        }

        // Closing parenthesis
        bytes.push(b')');

        bytes
    }
}

/// Schema definition for a VSF section
///
/// Defines the structure, field types, and validation rules for a VSF section. Sections are encoded with positional field values (no field names in wire format).
///
/// # Example
/// ```rust
/// use vsf::schema::{SectionSchema, TypeConstraint};
///
/// let schema = SectionSchema::new("camera")
///     .description("Camera metadata")
///     .field("iso", TypeConstraint::AnyUnsigned)
///     .field("aperture", TypeConstraint::AnyFloat)
///     .field("timestamp", TypeConstraint::AnyEagleTime);
///
/// // Fields are encoded positionally in this order: iso, aperture, timestamp
/// ```
#[derive(Debug, Clone)]
pub struct SectionSchema {
    pub name: String,
    pub fields: Vec<FieldSchema>,
    pub description: Option<String>,
}

impl SectionSchema {
    /// Create a new section schema
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            fields: Vec::new(),
            description: None,
        }
    }

    /// Add a field to this section schema
    pub fn field(mut self, name: impl Into<String>, constraint: TypeConstraint) -> Self {
        self.fields.push(FieldSchema::new(name, constraint));
        self
    }

    /// Add description
    pub fn description(mut self, desc: impl Into<String>) -> Self {
        self.description = Some(desc.into());
        self
    }

    /// Declare a kind of nested section: a field named as `schema` is, whose values are sections that conform to `schema`. The field may appear zero or more times, and each appearance may hold several sections; every one is validated against `schema`, which may declare nested kinds of its own.
    ///
    /// ```rust
    /// use vsf::schema::{SectionSchema, TypeConstraint};
    ///
    /// let slot = SectionSchema::new("slot").field("handle_hash", TypeConstraint::Blake3Rolling);
    /// let slots = SectionSchema::new("party_slots").nested(slot);
    /// ```
    pub fn nested(mut self, schema: SectionSchema) -> Self {
        let name = schema.name.clone();
        self.fields.push(FieldSchema::new(name, TypeConstraint::Section(Box::new(schema))));
        self
    }

    /// Check a parsed section against this schema, nested sections included: every value of a known field against its constraint, every nested section against the schema declared for it, and every required field present. An unknown field (a nested section of an undeclared kind is one) is an error when `strict`, and is passed over otherwise.
    ///
    /// This descends one call for each level the SCHEMA declares, never for a level only the data has: a section nested under a field that declares none fails its constraint (or is an unknown field) without being entered. So the depth of hostile input costs no stack here.
    pub fn check(&self, section: &crate::VsfSection, strict: bool) -> ValidationResult<()> {
        for field in &section.fields {
            let field_schema = match self.validate_field(&field.name) {
                Ok(field_schema) => field_schema,
                Err(e) if strict => return Err(e),
                Err(_) => continue,
            };
            for value in &field.values {
                match (&field_schema.constraint, value) {
                    (TypeConstraint::Section(schema), VsfType::section(nested)) => schema.check(nested, strict)?,
                    _ => field_schema.validate(value)?,
                }
            }
        }
        for field_schema in &self.fields {
            if field_schema.required && !section.fields.iter().any(|f| f.name == field_schema.name) {
                return Err(ValidationError::MissingField { section: self.name.clone(), field: field_schema.name.clone() });
            }
        }
        Ok(())
    }

    /// Remove every field this schema does not know from `section` and from the sections nested in it, each by its own schema: what the forgiving reader does to a nested section, so what it hands back is safe to write again. Descends by the schema's depth, as [`Self::check`] does.
    pub fn prune(&self, section: &mut crate::VsfSection) {
        section.fields.retain(|f| self.fields.iter().any(|known| known.name == f.name));
        for field in &mut section.fields {
            let Some(TypeConstraint::Section(schema)) = self.fields.iter().find(|known| known.name == field.name).map(|known| &known.constraint) else { continue };
            for value in &mut field.values {
                if let VsfType::section(nested) = value {
                    schema.prune(nested);
                }
            }
        }
    }

    /// Create a builder for this section
    pub fn build(&self) -> SectionBuilder {
        SectionBuilder::new(self.clone())
    }

    /// Get allowed field names
    pub fn allowed_fields(&self) -> Vec<String> {
        self.fields.iter().map(|f| f.name.clone()).collect()
    }

    /// Validate a field exists in this schema
    pub fn validate_field(&self, name: &str) -> ValidationResult<&FieldSchema> {
        self.fields
            .iter()
            .find(|f| f.name == name)
            .ok_or_else(|| ValidationError::UnknownField {
                section: self.name.clone(),
                field: name.to_string(),
                allowed: self.allowed_fields(),
            })
    }
}

/// Builder for creating section instances with validation
///
/// Uses `Vec<FieldValue>` internally to support multi-valued fields. Field names are looked up via linear search (fast for typical 3-10 field schemas).
///
/// # Example
/// ```rust
/// use vsf::schema::{SectionSchema, TypeConstraint};
///
/// let schema = SectionSchema::new("image")
///     .field("width", TypeConstraint::AnyUnsigned)
///     .field("height", TypeConstraint::AnyUnsigned)
///     .field("cloudy", TypeConstraint::AnyUnsigned);
///
/// // Wire: [d"image" (d"width":u5{1920}) (d"height":u5{1080}) (d"cloudy")]
/// let section = schema.build()
///     .set("width", 1920u32)?
///     .set("height", 1080u32)?
///     .set_empty("cloudy")?
///     .encode()?;
/// # Ok::<(), vsf::schema::ValidationError>(())
/// ```
#[derive(Debug)]
pub struct SectionBuilder {
    schema: SectionSchema,
    fields: Vec<FieldValue>, // Multi-valued fields
}

impl SectionBuilder {
    /// Create new builder from schema (empty fields)
    pub fn new(schema: SectionSchema) -> Self {
        Self {
            schema,
            fields: Vec::new(),
        }
    }

    /// Set a field with a single value (replaces existing field if present)
    pub fn set<T: IntoVsfType>(
        mut self,
        name: impl AsRef<str>,
        value: T,
    ) -> ValidationResult<Self> {
        let name = name.as_ref();
        let vsf_value = value.into_vsf_type();

        // Validate field exists in schema
        let field_schema = self.schema.validate_field(name)?;

        // Validate type constraint
        field_schema.validate(&vsf_value)?;

        // Remove existing field with this name (if any)
        self.fields.retain(|f| f.name != name);

        // Add new field with single value
        self.fields.push(FieldValue::single(name, vsf_value));

        Ok(self)
    }

    /// Set an empty field (field present but no values)
    pub fn set_empty(mut self, name: impl AsRef<str>) -> ValidationResult<Self> {
        let name = name.as_ref();

        // Validate field exists in schema
        self.schema.validate_field(name)?;

        // Remove existing field with this name (if any)
        self.fields.retain(|f| f.name != name);

        // Add empty field
        self.fields.push(FieldValue::empty(name));

        Ok(self)
    }

    /// Set a field with multiple values (replaces existing field if present)
    pub fn set_multi<T: IntoVsfType>(
        mut self,
        name: impl AsRef<str>,
        values: Vec<T>,
    ) -> ValidationResult<Self> {
        let name = name.as_ref();

        // Validate field exists in schema
        let field_schema = self.schema.validate_field(name)?;

        // Convert and validate all values
        let mut vsf_values = Vec::new();
        for value in values {
            let vsf_value = value.into_vsf_type();
            field_schema.validate(&vsf_value)?;
            vsf_values.push(vsf_value);
        }

        // Remove existing field with this name (if any)
        self.fields.retain(|f| f.name != name);

        // Add new field with multiple values
        self.fields.push(FieldValue::new(name, vsf_values));

        Ok(self)
    }

    /// Append a new field with multiple values (does NOT replace existing fields) Use this for repeated fields like (contact: a, b, c)(contact: d, e, f)
    pub fn append_multi<T: IntoVsfType>(
        mut self,
        name: impl AsRef<str>,
        values: Vec<T>,
    ) -> ValidationResult<Self> {
        let name = name.as_ref();

        // Validate field exists in schema
        let field_schema = self.schema.validate_field(name)?;

        // Convert and validate all values
        let mut vsf_values = Vec::new();
        for value in values {
            let vsf_value = value.into_vsf_type();
            field_schema.validate(&vsf_value)?;
            vsf_values.push(vsf_value);
        }

        // Add new field (keep existing fields with same name)
        self.fields.push(FieldValue::new(name, vsf_values));

        Ok(self)
    }

    /// Add a value to an existing field (creates field if not present)
    pub fn add_value<T: IntoVsfType>(
        mut self,
        name: impl AsRef<str>,
        value: T,
    ) -> ValidationResult<Self> {
        let name = name.as_ref();
        let vsf_value = value.into_vsf_type();

        // Validate field exists in schema
        let field_schema = self.schema.validate_field(name)?;

        // Validate type constraint
        field_schema.validate(&vsf_value)?;

        // Find existing field or create new one
        if let Some(field) = self.fields.iter_mut().find(|f| f.name == name) {
            field.values.push(vsf_value);
        } else {
            self.fields.push(FieldValue::single(name, vsf_value));
        }

        Ok(self)
    }

    /// Nest a section built by its own schema's builder. `child`'s schema names the kind; this section's schema must declare that kind ([`SectionSchema::nested`]), and the child is checked against the DECLARED schema, strictly, so a child built from some other schema of the same name is refused unless it conforms. Appends: call it once for each nested section.
    pub fn add_nested(self, child: SectionBuilder) -> ValidationResult<Self> {
        let section = child.to_section()?;
        self.add_nested_section(section)
    }

    /// Nest a [`crate::VsfSection`] under its own name, checked as [`Self::add_nested`] checks.
    pub fn add_nested_section(mut self, section: crate::VsfSection) -> ValidationResult<Self> {
        let field_schema = self.schema.validate_field(&section.name)?;
        match &field_schema.constraint {
            TypeConstraint::Section(schema) => schema.check(&section, true)?,
            other => {
                return Err(ValidationError::TypeConstraintViolation { constraint: other.description(), got: format!("a nested section '{}'", section.name) });
            }
        }
        self.fields.push(FieldValue::single(section.name.clone(), VsfType::section(section.into())));
        Ok(self)
    }

    /// Every section nested under `name`, in order.
    pub fn get_nested(&self, name: &str) -> Vec<&crate::VsfSection> {
        self.fields.iter().filter(|f| f.name == name).flat_map(|f| f.values.iter()).filter_map(VsfType::as_section).collect()
    }

    /// What this builder holds as a [`crate::VsfSection`], named as its schema is, once every required field is set.
    pub fn to_section(&self) -> ValidationResult<crate::VsfSection> {
        self.require()?;
        Ok(crate::VsfSection {
            name: self.schema.name.clone(),
            fields: self.fields.iter().map(|f| crate::VsfField { name: f.name.clone(), values: f.values.clone() }).collect(),
            length_hint: None,
            count_hint: None,
        })
    }

    /// Every required field of the schema is set.
    fn require(&self) -> ValidationResult<()> {
        for field_schema in &self.schema.fields {
            if field_schema.required && !self.fields.iter().any(|f| f.name == field_schema.name) {
                return Err(ValidationError::MissingField { section: self.schema.name.clone(), field: field_schema.name.clone() });
            }
        }
        Ok(())
    }

    /// Get a field by name (returns the vector of values)
    pub fn get(&self, name: &str) -> ValidationResult<&Vec<VsfType>> {
        self.fields
            .iter()
            .find(|f| f.name == name)
            .map(|f| &f.values)
            .ok_or_else(|| ValidationError::Custom(format!("Field '{}' not set", name)))
    }

    /// Get the first value from a field and extract as a specific Rust type
    pub fn get_value<T: FromVsfType>(&self, name: &str) -> ValidationResult<T> {
        let values = self.get(name)?;
        let first_value = values
            .first()
            .ok_or_else(|| ValidationError::Custom(format!("Field '{}' is empty", name)))?;
        T::from_vsf_type(first_value)
    }

    /// Get all values from a field
    pub fn get_values(&self, name: &str) -> ValidationResult<Vec<VsfType>> {
        Ok(self.get(name)?.clone())
    }

    /// Get all fields with a given name (for repeated fields) Returns a Vec of references to FieldValue, each containing its values
    pub fn get_fields(&self, name: &str) -> Vec<&FieldValue> {
        self.fields.iter().filter(|f| f.name == name).collect()
    }

    /// Encode to VSF bytes Format: [d"section_name" (d"field1":val1,val2) (d"field2") ...] Uses FieldValue.flatten() for each field
    pub fn encode(&self) -> ValidationResult<Vec<u8>> {
        // Check all required fields are set
        self.require()?;

        // Build the section bytes: the fields flattened first, then one buffer of the exact length (grown as it was filled, the closing ']' after a large field doubled it).
        let fields: Vec<Vec<u8>> = self.fields.iter().map(|f| f.flatten()).collect();
        let mut bytes = Vec::with_capacity(2 + fields.iter().map(|f| f.len()).sum::<usize>());

        // Section start marker
        bytes.push(b'[');

        // NOTE: Section name is NOT included here for sections within 1MB of header. For sections >1MB away, the name would be required with metadata (not yet implemented).

        // Encode each field using FieldValue.flatten()
        for field in fields {
            bytes.extend_from_slice(&field);
        }

        // Section end marker
        bytes.push(b']');

        Ok(bytes)
    }

    /// Parse a section from VSF bytes into this builder (high-level, schema-validated)
    ///
    /// This is the **high-level** parsing API that validates against a schema. Enables the parse → modify → encode workflow with type safety.
    ///
    /// For **low-level** schema-agnostic parsing without validation, use [`crate::VsfSection::parse()`] instead. That API extracts raw data and gives the caller control over the read pointer.
    ///
    /// # Format
    /// Fields can have:
    /// - Empty: `(d"field_name")`
    /// - Single: `(d"field_name":value)`
    /// - Multi: `(d"field_name":val1,val2,val3)`
    ///
    /// ```text
    /// [d"section_name" (d"field1":val1,val2) (d"field2") (d"field3":val)]
    /// ```
    ///
    /// # Validation
    /// - Section name must match schema name
    /// - Each *known* field's values are validated against the schema's type constraints
    /// - Unknown fields are allowed and ignored (schema defines minimum requirements): their values are still parsed to advance the read pointer but are discarded, so a newer writer's extra field does not brick an older reader
    /// - A nested section under a field declared with [`SectionSchema::nested`] is validated against that schema ([`SectionSchema::check`]), its own nested sections against theirs; its unknown fields are removed here and refused by [`SectionBuilder::parse_strict`]. A nested section of an undeclared kind is an unknown field
    ///
    /// # Use Cases
    /// - Type-safe applications with defined schemas
    /// - Modifying existing sections and re-encoding
    /// - When validation and type constraints matter
    ///
    /// For the strict variant that rejects unknown fields, use [`SectionBuilder::parse_strict`].
    pub fn parse(schema: SectionSchema, section_bytes: &[u8]) -> ValidationResult<Self> {
        Self::parse_inner(schema, section_bytes, false)
    }

    /// Strict variant of [`SectionBuilder::parse`] that rejects unknown field names with [`ValidationError::UnknownField`] instead of ignoring them.
    ///
    /// Use this only when you deliberately want to forbid forward-compatible extension fields; the default `parse` is forgiving.
    pub fn parse_strict(schema: SectionSchema, section_bytes: &[u8]) -> ValidationResult<Self> {
        Self::parse_inner(schema, section_bytes, true)
    }

    fn parse_inner(
        schema: SectionSchema,
        section_bytes: &[u8],
        strict: bool,
    ) -> ValidationResult<Self> {
        use crate::decoding::parse::parse;

        let mut ptr = 0;

        // Check for '[' start marker
        if section_bytes.is_empty() || section_bytes[ptr] != b'[' {
            return Err(ValidationError::Custom(format!(
                "Expected '[' to start section, found {:?}",
                section_bytes.get(ptr)
            )));
        }
        ptr += 1;

        // Parse section name if present (encoder omits it for sections within 1MB of header)
        if ptr < section_bytes.len() && section_bytes[ptr] != b'(' && section_bytes[ptr] != b']' {
            // A byte here that opens no field and closes nothing must begin a section name: anything else is a stray byte, and the error says where it is and what it is.
            let opener = crate::file_format::stray_byte_msg("section: after '['", section_bytes, ptr);
            let section_name = parse(section_bytes, &mut ptr).map_err(|e| {
                ValidationError::Custom(format!("{opener}: no field '(', no ']' and no section name ({e})"))
            })?;
            let section_name_str = match section_name {
                crate::VsfType::d(name) => name,
                _ => {
                    return Err(ValidationError::Custom(format!("{opener}: {}", crate::type_mismatch_err!(
                        "no field '(', no ']' and no section name (d)",
                        section_name
                    ))))
                }
            };
            if section_name_str != schema.name {
                return Err(ValidationError::Custom(format!(
                    "Section name mismatch: expected '{}', found '{}'",
                    schema.name, section_name_str
                )));
            }
        }

        let mut builder = SectionBuilder::new(schema.clone());

        // Parse fields: (d"field_name":val1,val2,val3) or (d"field_name")
        // The grammar is exact (the owner, 2026-12-09: vsf refuses stray bytes; forgiving means unknown field NAMES pass, never malformed bytes).
        // `FieldValue::flatten` writes `(` name, then `:` and the values with `,` between them when there are any, then `)`, and `encode` joins the fields with nothing between: no writer puts whitespace or any other byte between those, so none is stepped over here.
        loop {
            // Check for end of section
            if ptr >= section_bytes.len() || section_bytes[ptr] == b']' {
                break;
            }

            // Expect '(' to start field
            if section_bytes[ptr] != b'(' {
                return Err(ValidationError::Custom(format!(
                    "{}: neither a field's '(' nor the closing ']'",
                    crate::file_format::stray_byte_msg("section", section_bytes, ptr)
                )));
            }
            ptr += 1;

            // Parse field name (d"name")
            let field_name_vsf = parse(section_bytes, &mut ptr).map_err(|e| {
                ValidationError::Custom(format!("Failed to parse field name: {}", e))
            })?;
            let field_name = match field_name_vsf {
                crate::VsfType::d(name) => name,
                _ => {
                    return Err(ValidationError::Custom(crate::type_mismatch_err!(
                        "Expected field name (d)",
                        field_name_vsf
                    )))
                }
            };

            // Resolve the field against the schema ONCE. Unknown fields are forward-compat extension: in the default (non-strict) mode we still parse their values to advance the read pointer but discard them and never validate. In strict mode an unknown field is a hard error.
            let known_field_schema = match schema.validate_field(&field_name) {
                Ok(fs) => Some(fs),
                Err(e) => {
                    if strict {
                        return Err(e);
                    }
                    None // unknown but tolerated — parse-and-discard below
                }
            };

            let mut values = Vec::new();

            // Check for ':' - if present, parse values
            if ptr < section_bytes.len() && section_bytes[ptr] == b':' {
                ptr += 1; // Skip ':'

                // Parse comma-separated values: a value, then a comma and another, until ')', exactly as `FieldValue::flatten` writes them.
                let mut first = true;
                loop {
                    // WHY/PROOF: `.get` reads untrusted bytes at a pointer that may be their end; None is the "end of data" error instead of an out-of-bounds panic.
                    crate::file_format::value_start(&format!("field '{field_name}'"), section_bytes.get(ptr).copied(), ptr, first).map_err(ValidationError::Custom)?;
                    first = false;
                    // Parse a value
                    let mut value = parse(section_bytes, &mut ptr).map_err(|e| {
                        ValidationError::Custom(format!(
                            "Failed to parse field '{}' value: {}",
                            field_name, e
                        ))
                    })?;

                    // Only validate values of KNOWN fields; unknown-field values are discarded.
                    // A nested section is named by the field that holds it.
                    if let VsfType::section(nested) = &mut value {
                        nested.name = field_name.as_str().into();
                    }
                    if let Some(field_schema) = known_field_schema {
                        // A nested section is held to the schema declared for its kind, all the way down: strictly when this parse is strict, and otherwise with its unknown fields removed, as this section's own are.
                        match (&field_schema.constraint, &mut value) {
                            (TypeConstraint::Section(nested_schema), VsfType::section(nested)) => {
                                nested_schema.check(nested, strict)?;
                                if !strict {
                                    nested_schema.prune(nested);
                                }
                            }
                            _ => field_schema.validate(&value)?,
                        }
                        values.push(value);
                    }

                    // Check for comma (more values) or ')' (end of field)
                    if ptr >= section_bytes.len() {
                        return Err(ValidationError::Custom(format!(
                            "Unexpected end of input while parsing field '{}'",
                            field_name
                        )));
                    }

                    if section_bytes[ptr] == b',' {
                        ptr += 1; // Skip comma, continue parsing values
                        continue;
                    } else if section_bytes[ptr] == b')' {
                        break; // End of field
                    } else {
                        return Err(ValidationError::Custom(format!(
                            "{}: expected ',' or ')' after a value",
                            crate::file_format::stray_byte_msg(&format!("field '{field_name}'"), section_bytes, ptr)
                        )));
                    }
                }
            }

            // Expect ')' to close field
            if ptr >= section_bytes.len() || section_bytes[ptr] != b')' {
                return Err(ValidationError::Custom(format!(
                    "{}: expected ':' or ')' after the field's name",
                    crate::file_format::stray_byte_msg(&format!("field '{field_name}'"), section_bytes, ptr)
                )));
            }
            ptr += 1;

            // Add field to builder only if it is a known schema field. Unknown fields (empty or with values) are consistently discarded so the parsed builder stays schema-clean and safe to re-encode.
            if known_field_schema.is_some() {
                builder.fields.push(FieldValue::new(field_name, values));
            }
        }

        // Expect ']' to close section
        if ptr >= section_bytes.len() || section_bytes[ptr] != b']' {
            return Err(ValidationError::Custom(format!(
                "Expected ']' to close section, found {:?}",
                section_bytes.get(ptr)
            )));
        }
        ptr += 1;

        // The slice is exactly one section: `encode` ends at its `]`, and a table-of-contents entry's length is the body's to the byte, so anything after it is bytes no writer produced.
        if ptr != section_bytes.len() {
            return Err(ValidationError::Custom(format!(
                "{}: {} past the section's closing ']'",
                crate::file_format::stray_byte_msg("section", section_bytes, ptr),
                section_bytes.len() - ptr
            )));
        }

        Ok(builder)
    }

    /// Verify a whole VSF document, then parse the section named by `schema` out of it.
    ///
    /// This is the safe, general front door for reading a named section from a document: it makes verification un-skippable. It first runs [`crate::verification::read_verified`] over the entire `doc` (which enforces provenance self-consistency plus either a valid signature or a valid rolling hash — a document carrying neither is rejected), then locates the header TOC entry whose name matches `schema.name`, bounds-checks its byte range, and delegates to [`SectionBuilder::parse`].
    ///
    /// This generalises the hard-coded `parse_compressed_image` helper (which only ever looked up the `"image"` section) to any schema name, and adds the mandatory verification step that the raw section parsers skip.
    ///
    /// # Arguments
    /// * `schema` - The schema whose `name` selects the section to parse
    /// * `doc` - Complete VSF file bytes (header + sections)
    /// * `expected_signer` - Optional 32-byte Ed25519 pubkey the document's signature must match (only consulted for signed docs)
    ///
    /// # Errors
    /// Returns [`ValidationError::Custom`] wrapping the verification error if the document cannot be trusted, if no TOC field matches `schema.name`, or if the field's byte range falls outside `doc`.
    pub fn parse_document(
        schema: SectionSchema,
        doc: &[u8],
        expected_signer: Option<[u8; 32]>,
    ) -> ValidationResult<Self> {
        // Un-skippable verification of the whole document. String error → ValidationError::Custom.
        let (header, _header_end) =
            crate::verification::read_verified(doc, expected_signer).map_err(ValidationError::from)?;

        // Find the TOC entry for the requested section by name.
        let field = header
            .fields
            .iter()
            .find(|f| f.name == schema.name)
            .ok_or_else(|| {
                ValidationError::Custom(format!(
                    "Section '{}' not found in document TOC",
                    schema.name
                ))
            })?;

        // Bounds-check the field's byte range against the document.
        // WHY/PROOF: offset_bytes and size_bytes are read from the document's TOC — their sum can overflow usize and wrap to a small end that passes the bounds check without this.
        let start = field.offset_bytes;
        let end = field.offset_bytes.checked_add(field.size_bytes).ok_or_else(|| {
            ValidationError::Custom(format!(
                "Section '{}' byte range overflows (offset {} + size {})",
                schema.name, field.offset_bytes, field.size_bytes
            ))
        })?;
        if end > doc.len() {
            return Err(ValidationError::Custom(format!(
                "Section '{}' byte range {}..{} out of bounds (document is {} bytes)",
                schema.name,
                start,
                end,
                doc.len()
            )));
        }

        let body = &doc[start..end];
        Self::parse(schema, body)
    }
}

#[cfg(test)]
mod tests {
    use super::super::constraint::TypeConstraint;
    use super::*;

    #[cfg(feature = "text-encode")]
    #[test]
    fn test_section_builder_round_trip() {
        // Create a schema
        let schema = SectionSchema::new("test")
            .field("width", TypeConstraint::AnyUnsigned)
            .field("height", TypeConstraint::AnyUnsigned)
            .field("name", TypeConstraint::AnyString);

        // Build a section with the schema
        let builder = schema
            .build()
            .set("width", 1920u32)
            .unwrap()
            .set("height", 1080u32)
            .unwrap()
            .set("name", "test_section".to_string())
            .unwrap();

        // Encode it
        let encoded = builder.encode().unwrap();

        // Parse it back
        let parsed = SectionBuilder::parse(schema.clone(), &encoded).unwrap();

        // Re-encode and verify it matches
        let re_encoded = parsed.encode().unwrap();
        assert_eq!(
            encoded, re_encoded,
            "Round-trip encoding should produce identical bytes"
        );
    }

    #[test]
    fn test_section_parser_validates_name() {
        // Near-form bodies are anonymous (name lives in the file header only), so name validation can only fire when a body actually carries a name. Hand-craft a named body with the wrong name and confirm the mismatch is rejected.
        let schema = SectionSchema::new("test").field("value", TypeConstraint::AnyUnsigned);

        let wrong_section = SectionSchema::new("wrong").field("value", TypeConstraint::AnyUnsigned);
        let built = wrong_section.build().set("value", 42u16).unwrap();
        let near = built.encode().unwrap(); // `[(fields)...]` — anonymous

        // Splice the wrong name into the body: `[` + d"wrong" + fields...
        let mut named = vec![b'['];
        named.extend_from_slice(&crate::VsfType::d(crate::types::Ascii::lit("wrong")).flatten());
        named.extend_from_slice(&near[1..]);

        let result = SectionBuilder::parse(schema.clone(), &named);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("name mismatch"));

        // And the anonymous near form parses fine under any schema name — no name to disagree with.
        let ok = SectionBuilder::parse(schema, &near);
        assert!(ok.is_ok());
    }

    #[test]
    fn test_section_parser_with_eagle_time() {
        use crate::types::EtType;

        let schema = SectionSchema::new("metadata")
            .field("timestamp", TypeConstraint::AnyEagleTime)
            .field("count", TypeConstraint::AnyUnsigned);

        let builder = schema
            .build()
            .set("timestamp", VsfType::e(EtType::e6(1_234_567_890_000_000)))
            .unwrap()
            .set("count", 42u32)
            .unwrap();

        let encoded = builder.encode().unwrap();
        let parsed = SectionBuilder::parse(schema, &encoded).unwrap();

        // Verify round-trip
        let re_encoded = parsed.encode().unwrap();
        assert_eq!(encoded, re_encoded);
    }

    #[test]
    fn test_multi_valued_fields() {
        // Test fields with multiple values
        let schema = SectionSchema::new("multi")
            .field("sizes", TypeConstraint::AnyUnsigned)
            .field("temperatures", TypeConstraint::AnyFloat);

        let builder = schema
            .build()
            .set_multi("sizes", vec![3u8, 4u8, 5u8])
            .unwrap()
            .set_multi("temperatures", vec![20.5f32, 21.0f32, 19.8f32])
            .unwrap();

        let encoded = builder.encode().unwrap();

        // Parse it back
        let parsed = SectionBuilder::parse(schema, &encoded).unwrap();

        // Verify we can get the values back
        let sizes = parsed.get_values("sizes").unwrap();
        assert_eq!(sizes.len(), 3);

        let temps = parsed.get_values("temperatures").unwrap();
        assert_eq!(temps.len(), 3);

        // Verify round-trip
        let re_encoded = parsed.encode().unwrap();
        assert_eq!(encoded, re_encoded);
    }

    #[test]
    fn test_empty_field() {
        // Test empty field encoding: (d"cloudy")
        let schema = SectionSchema::new("weather")
            .field("cloudy", TypeConstraint::AnyUnsigned)
            .field("temp", TypeConstraint::AnyFloat);

        let builder = schema
            .build()
            .set_empty("cloudy")
            .unwrap()
            .set("temp", 22.5f32)
            .unwrap();

        let encoded = builder.encode().unwrap();

        // Verify the wire format contains the empty field marker
        let encoded_str = String::from_utf8_lossy(&encoded);
        assert!(encoded_str.contains("cloudy"));

        // Parse it back
        let parsed = SectionBuilder::parse(schema, &encoded).unwrap();

        // Verify empty field
        let cloudy_values = parsed.get("cloudy").unwrap();
        assert_eq!(cloudy_values.len(), 0);

        // Verify round-trip
        let re_encoded = parsed.encode().unwrap();
        assert_eq!(encoded, re_encoded);
    }

    #[test]
    fn test_mixed_single_multi_empty_fields() {
        // Test a realistic mix of field types
        let schema = SectionSchema::new("data")
            .field("port", TypeConstraint::AnyUnsigned) // Single value
            .field("sizes", TypeConstraint::AnyUnsigned) // Multiple values
            .field("cloudy", TypeConstraint::AnyUnsigned) // Empty
            .field("temps", TypeConstraint::AnyFloat); // Multiple values

        let builder = schema
            .build()
            .set("port", 41641u16)
            .unwrap()
            .set_multi("sizes", vec![3u8, 4u8, 5u8])
            .unwrap()
            .set_empty("cloudy")
            .unwrap()
            .set_multi("temps", vec![20.0f32, 21.0f32])
            .unwrap();

        let encoded = builder.encode().unwrap();

        // Parse it back
        let parsed = SectionBuilder::parse(schema, &encoded).unwrap();

        // Verify all fields
        assert_eq!(parsed.get_value::<u16>("port").unwrap(), 41641);
        assert_eq!(parsed.get_values("sizes").unwrap().len(), 3);
        assert_eq!(parsed.get_values("cloudy").unwrap().len(), 0);
        assert_eq!(parsed.get_values("temps").unwrap().len(), 2);

        // Verify round-trip
        let re_encoded = parsed.encode().unwrap();
        assert_eq!(encoded, re_encoded);
    }

    #[test]
    fn test_add_value_method() {
        // Test incrementally adding values to a field
        let schema = SectionSchema::new("test").field("values", TypeConstraint::AnyUnsigned);

        let builder = schema
            .build()
            .add_value("values", 1u8)
            .unwrap()
            .add_value("values", 2u8)
            .unwrap()
            .add_value("values", 3u8)
            .unwrap();

        let values = builder.get_values("values").unwrap();
        assert_eq!(values.len(), 3);

        let encoded = builder.encode().unwrap();
        let parsed = SectionBuilder::parse(schema, &encoded).unwrap();

        // Verify we got all 3 values back
        let parsed_values = parsed.get_values("values").unwrap();
        assert_eq!(parsed_values.len(), 3);
    }
}
