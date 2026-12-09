//! `#[derive(Vsf)]` — one struct definition generates BOTH codec halves for a VSF section, killing the build/parse mirror-drift class and the positional-tuple churn (photon 2026-09-08).
//!
//! Field mapping is by Rust TYPE, refined by `#[vsf(...)]` attrs:
//! - `String` → text (`x`; `#[vsf(ascii)]` → `a`) · `u8..u64/usize` → auto-sized unsigned (read via as_u64 — width-agnostic, the ek-trap doctrine) · `i64` → auto-sized signed, or eagle-time `e6` with `#[vsf(eagle)]` · `bool` → flag · `[u8; N]`/`Vec<u8>` → bytes (the WIRE VARIANT must be named: `#[vsf(kind = "hb")]` etc. — byte semantics matter on the wire).
//! - `Option<T>` → optional (absent ⇒ None — the additive contract) · `Vec<T>` (non-u8) → repeated single-value fields in order.
//! - A field whose type is another `#[derive(Vsf)]` struct → one nested section, named by the field (the struct's own section name is not on the wire); `Option<T>` of one → an optional nested section; `Vec<T>` of one → a repeated nested section, in order. Any type this macro does not know as a plain value is taken to be such a struct, and the compiler says so if it is not.
//! - `#[vsf(name = "ftip")]` renames; `#[vsf(skip)]` leaves a field to hand-written code (rows with heterogeneous type-marker values stay manual).
//!
//! Readers are TOTAL for ABSENT optional/repeated fields; `Err` for a missing REQUIRED (non-Option, non-Vec, non-bool) field and for any field that is present and not its type (2026-12-09: a malformed value is never dropped silently) — fork-detector food, never a panic. A nested section that is PRESENT is held to its own struct at every level: one that does not decode (a required field of its own missing) is an `Err` naming the path, whether it sits in a plain, `Option` or `Vec` field; only an absent one is `None` or empty. Generated: `to_section(&self) -> VsfSection`, `from_section(&VsfSection) -> Result<Self, String>` and `from_section_strict`, which also refuses any field the struct does not declare, a nested section of an undeclared kind included, at every level: the same two rules as `SectionBuilder::parse` and `parse_strict` (a `#[vsf(skip)]` field is hand-written, so the strict reader does not know its name and refuses it). Field order in the struct IS the wire order (signatures cover bytes; order is part of the contract you declare).

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Ts2;
use quote::quote;
use syn::{parse_macro_input, Data, DeriveInput, Fields, LitStr, Type};

struct FieldAttrs {
    name: Option<String>,
    eagle: bool,
    ascii: bool,
    kind: Option<String>,
    skip: bool,
}

fn parse_attrs(attrs: &[syn::Attribute]) -> Result<FieldAttrs, syn::Error> {
    let mut out = FieldAttrs { name: None, eagle: false, ascii: false, kind: None, skip: false };
    for attr in attrs {
        if !attr.path().is_ident("vsf") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                out.name = Some(meta.value()?.parse::<LitStr>()?.value());
            } else if meta.path.is_ident("kind") {
                out.kind = Some(meta.value()?.parse::<LitStr>()?.value());
            } else if meta.path.is_ident("eagle") {
                out.eagle = true;
            } else if meta.path.is_ident("ascii") {
                out.ascii = true;
            } else if meta.path.is_ident("skip") {
                out.skip = true;
            } else if meta.path.is_ident("section") {
                let _ = meta.value()?.parse::<LitStr>()?; // struct-level, handled separately
            } else {
                return Err(meta.error("unknown vsf attr"));
            }
            Ok(())
        })?;
    }
    Ok(out)
}

fn struct_section_name(input: &DeriveInput) -> Option<String> {
    for attr in &input.attrs {
        if !attr.path().is_ident("vsf") {
            continue;
        }
        let mut found = None;
        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("section") {
                found = Some(meta.value()?.parse::<LitStr>()?.value());
            }
            Ok(())
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// What one Rust type means on the wire.
enum Kind {
    Text { ascii: bool },
    Uint,
    Int,
    Eagle,
    Flag,
    Bytes { kind: String, fixed: Option<usize> },
    /// Another `#[derive(Vsf)]` struct, as a nested section.
    Nested,
}

fn type_ident(ty: &Type) -> Option<String> {
    if let Type::Path(p) = ty {
        p.path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}

/// Unwrap Option<T> / Vec<T> one level; returns (container, inner).
fn unwrap_container(ty: &Type) -> (Option<&'static str>, &Type) {
    if let Type::Path(p) = ty {
        if let Some(seg) = p.path.segments.last() {
            let c = match seg.ident.to_string().as_str() {
                "Option" => Some("Option"),
                "Vec" => Some("Vec"),
                _ => None,
            };
            if let Some(c) = c {
                if let syn::PathArguments::AngleBracketed(a) = &seg.arguments {
                    if let Some(syn::GenericArgument::Type(inner)) = a.args.first() {
                        return (Some(c), inner);
                    }
                }
            }
        }
    }
    (None, ty)
}

fn classify(inner: &Type, a: &FieldAttrs, field: &str) -> Result<Kind, String> {
    if let Type::Array(arr) = inner {
        let fixed = if let syn::Expr::Lit(l) = &arr.len {
            if let syn::Lit::Int(i) = &l.lit { i.base10_parse::<usize>().ok() } else { None }
        } else {
            None
        };
        let kind = a.kind.clone().ok_or_else(|| format!("field `{field}`: byte fields need #[vsf(kind = \"hb\")] (or hp/hg/hR/ke/ge/hb…) — the wire variant is semantics"))?;
        return Ok(Kind::Bytes { kind, fixed });
    }
    match type_ident(inner).as_deref() {
        Some("String") => Ok(Kind::Text { ascii: a.ascii }),
        Some("u8") | Some("u16") | Some("u32") | Some("u64") | Some("usize") => Ok(Kind::Uint),
        Some("i64") | Some("i32") | Some("isize") => {
            if a.eagle { Ok(Kind::Eagle) } else { Ok(Kind::Int) }
        }
        Some("bool") => Ok(Kind::Flag),
        Some("Vec") => {
            // Vec<u8> only (Vec<T> handled by the container layer before classify).
            let kind = a.kind.clone().ok_or_else(|| format!("field `{field}`: byte fields need #[vsf(kind = \"...\")]"))?;
            Ok(Kind::Bytes { kind, fixed: None })
        }
        // Plain values this macro has no mapping for stay an error here, so a typo'd number type is not mistaken for a struct.
        other @ (None | Some("u128") | Some("i8") | Some("i16") | Some("i128") | Some("f32") | Some("f64") | Some("char") | Some("str") | Some("Option") | Some("Box")) => Err(format!("field `{field}`: unsupported type {:?} — use #[vsf(skip)] and hand-write it", other)),
        // Anything else is taken to be another #[derive(Vsf)] struct: a nested section.
        Some(_) => Ok(Kind::Nested),
    }
}

fn wire_variant(kind: &str, value: Ts2) -> Ts2 {
    match kind {
        "hb" => quote! { ::vsf::VsfType::hb(#value) },
        "hp" => quote! { ::vsf::VsfType::hp(#value) },
        "hg" => quote! { ::vsf::VsfType::hg(#value) },
        "hR" => quote! { ::vsf::VsfType::hR(#value) },
        "ke" => quote! { ::vsf::VsfType::ke(#value) },
        "ge" => quote! { ::vsf::VsfType::ge(#value) },
        _ => quote! { compile_error!("unknown vsf byte kind") },
    }
}

#[proc_macro_derive(Vsf, attributes(vsf))]
pub fn derive_vsf(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let ident = input.ident.clone();
    let section_name = struct_section_name(&input).unwrap_or_else(|| ident.to_string().to_lowercase());
    let fields = match &input.data {
        Data::Struct(s) => match &s.fields {
            Fields::Named(n) => &n.named,
            _ => {
                return syn::Error::new_spanned(&input, "#[derive(Vsf)] needs named fields — that's the whole point")
                    .to_compile_error()
                    .into()
            }
        },
        _ => {
            return syn::Error::new_spanned(&input, "#[derive(Vsf)] supports structs only")
                .to_compile_error()
                .into()
        }
    };

    let mut encodes: Vec<Ts2> = Vec::new();
    let mut decodes: Vec<Ts2> = Vec::new();
    let mut known: Vec<String> = Vec::new();

    for f in fields {
        let fid = f.ident.clone().unwrap();
        let fname = fid.to_string();
        let attrs = match parse_attrs(&f.attrs) {
            Ok(a) => a,
            Err(e) => return e.to_compile_error().into(),
        };
        if attrs.skip {
            decodes.push(quote! { let #fid = ::core::default::Default::default(); });
            continue;
        }
        let wire = attrs.name.clone().unwrap_or_else(|| fname.clone());
        known.push(wire.clone());
        let (container, inner) = unwrap_container(&f.ty);
        // Vec<u8> is bytes, not a repeated container.
        let container = if container == Some("Vec") && type_ident(inner).as_deref() == Some("u8") {
            None
        } else {
            container
        };
        let inner = if container.is_none() { &f.ty } else { inner };
        let kind = match classify(inner, &attrs, &fname) {
            Ok(k) => k,
            Err(msg) => {
                return syn::Error::new_spanned(f, msg).to_compile_error().into();
            }
        };

        if matches!(kind, Kind::Nested) {
            // One nested section a value, named by this field. Each is decoded by its own struct's reader, strict when this one is; the calls go as deep as the struct types do, never as deep as the data.
            let read = quote! { <#inner>::from_section_with(nested, strict).map_err(|e| format!(concat!(#wire, ": {}"), e)) };
            match container {
                None => {
                    encodes.push(quote! { section.add_nested_section_as(#wire, self.#fid.to_section()); });
                    decodes.push(quote! {
                        let #fid = {
                            let nested = section.nested_section(#wire).ok_or_else(|| format!(concat!(#wire, " missing or not a nested section")))?;
                            #read?
                        };
                    });
                }
                Some("Option") => {
                    encodes.push(quote! {
                        if let Some(v) = self.#fid.as_ref() {
                            section.add_nested_section_as(#wire, v.to_section());
                        }
                    });
                    decodes.push(quote! {
                        let #fid = match section.nested_section(#wire) {
                            Some(nested) => Some(#read?),
                            None => None,
                        };
                    });
                }
                Some("Vec") => {
                    encodes.push(quote! {
                        for v in self.#fid.iter() {
                            section.add_nested_section_as(#wire, v.to_section());
                        }
                    });
                    decodes.push(quote! {
                        let #fid = {
                            let mut all = ::std::vec::Vec::new();
                            for nested in section.nested_sections(#wire) {
                                all.push(#read?);
                            }
                            all
                        };
                    });
                }
                _ => unreachable!(),
            }
            continue;
        }

        // Per-kind fragments: (encode one value `v` into VsfType, decode one &VsfType into Option<T>).
        let (enc_one, dec_one): (Ts2, Ts2) = match &kind {
            Kind::Text { ascii } => {
                let e = if *ascii {
                    // `to_section` cannot fail, so a String that is not ASCII stops at its field, named (vsf::Ascii::checked), rather than being written for every reader to refuse.
                    quote! { ::vsf::VsfType::a(::vsf::Ascii::checked(#wire, v.clone())) }
                } else {
                    quote! { ::vsf::VsfType::x(v.clone()) }
                };
                (e, quote! { val.as_string().map(|s| s.to_string()) })
            }
            Kind::Uint => (
                quote! { ::vsf::VsfType::u(*v as usize, false) },
                quote! { val.as_u64().and_then(|n| ::core::convert::TryFrom::try_from(n).ok()) },
            ),
            Kind::Int => (
                quote! { ::vsf::VsfType::i(*v as isize) },
                quote! { val.as_i64().and_then(|n| ::core::convert::TryFrom::try_from(n).ok()) },
            ),
            Kind::Eagle => (
                quote! { ::vsf::VsfType::e(::vsf::types::EtType::e6(*v)) },
                quote! { val.as_eagle() },
            ),
            Kind::Flag => (
                quote! { ::vsf::VsfType::u0(*v) },
                quote! { Some(val.as_u64().is_some_and(|n| n != 0)) },
            ),
            Kind::Bytes { kind, fixed } => {
                let variant = wire_variant(kind, quote! { v.to_vec() });
                let dec = match fixed {
                    Some(n) => quote! { val.as_bytes().and_then(|b| <[u8; #n]>::try_from(b).ok()) },
                    None => quote! { val.as_bytes().map(|b| b.to_vec()) },
                };
                (variant, dec)
            }
            Kind::Nested => unreachable!("handled above"),
        };

        match container {
            None => {
                if matches!(kind, Kind::Flag) {
                    // A flag encodes only when true (absent = false — the additive idiom).
                    encodes.push(quote! {
                        if self.#fid {
                            let v = &self.#fid;
                            section.add_field_multi(#wire, vec![#enc_one]);
                        }
                    });
                    decodes.push(quote! {
                        let #fid = section.flag(#wire);
                    });
                } else {
                    encodes.push(quote! {
                        {
                            let v = &self.#fid;
                            section.add_field_multi(#wire, vec![#enc_one]);
                        }
                    });
                    decodes.push(quote! {
                        let #fid = section
                            .get_field(#wire)
                            .and_then(|f| f.values.first())
                            .and_then(|val| #dec_one)
                            .ok_or_else(|| format!(concat!(#wire, " missing or mistyped")))?;
                    });
                }
            }
            Some("Option") => {
                encodes.push(quote! {
                    if let Some(v) = self.#fid.as_ref() {
                        section.add_field_multi(#wire, vec![#enc_one]);
                    }
                });
                // Absent is None (the additive contract); present and not its type is an Err, never a silent None (the owner, 2026-12-09: "Should we send an error for plain malformed? Pretty sure I forgot that").
                decodes.push(quote! {
                    let #fid = match section.get_field(#wire) {
                        None => None,
                        Some(f) => Some(
                            f.values
                                .first()
                                .and_then(|val| #dec_one)
                                .ok_or_else(|| format!(concat!(#wire, " mistyped")))?,
                        ),
                    };
                });
            }
            Some("Vec") => {
                encodes.push(quote! {
                    for v in self.#fid.iter() {
                        section.add_field_multi(#wire, vec![#enc_one]);
                    }
                });
                // Every field of the name is one element; one that is not its type is an Err, never a silently shorter list.
                decodes.push(quote! {
                    let #fid = section
                        .get_fields(#wire)
                        .iter()
                        .map(|f| f.values.first().and_then(|val| #dec_one).ok_or_else(|| format!(concat!(#wire, " mistyped"))))
                        .collect::<Result<_, String>>()?;
                });
            }
            _ => unreachable!(),
        }
    }

    // Collect field idents for the constructor.
    let field_idents: Vec<syn::Ident> = fields.iter().map(|f| f.ident.clone().unwrap()).collect();
    let out = quote! {
        impl #ident {
            /// Encode into the section this struct declares — field order in the struct IS the wire order.
            pub fn to_section(&self) -> ::vsf::VsfSection {
                let mut section = ::vsf::VsfSection::new(#section_name);
                #(#encodes)*
                section
            }
            /// Decode from a parsed section. Optional/repeated/flag fields are TOTAL when absent (None/empty/false); a field present and not its type is an Err; a missing REQUIRED field is one Err — fork-detector food, never a panic.
            pub fn from_section(section: &::vsf::VsfSection) -> ::core::result::Result<Self, ::std::string::String> {
                Self::from_section_with(section, false)
            }
            /// As `from_section`, and a field this struct does not declare is an Err, a nested section of an undeclared kind included, in this section and in every section nested in it: `SectionBuilder::parse_strict`'s rule.
            pub fn from_section_strict(section: &::vsf::VsfSection) -> ::core::result::Result<Self, ::std::string::String> {
                Self::from_section_with(section, true)
            }
            #[doc(hidden)]
            pub fn from_section_with(section: &::vsf::VsfSection, strict: bool) -> ::core::result::Result<Self, ::std::string::String> {
                if strict {
                    const KNOWN: &[&str] = &[#(#known),*];
                    if let Some(unknown) = section.fields.iter().find(|f| !KNOWN.contains(&f.name.as_str())) {
                        return Err(format!("unknown field {}", unknown.name));
                    }
                }
                #(#decodes)*
                Ok(Self { #(#field_idents),* })
            }
        }
    };
    out.into()
}
