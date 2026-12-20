//! Decode the canonical VSF image format into an α + darkness pixel buffer — the counterpart to the `vsfimg` encoder and [`crate::builders::compressed_image`].
//!
//! A VSF image file carries a section labelled `image` whose image field is either an uncompressed `Tensor<u8>` (`t_u3`, shape `[h, w, 3]`, VSF RGB gamma2) for sources ≤ 256×256, or a `v(b'a', av1_bytes)` AV1 wrapper for larger sources. Both land in the same [`DecodedImage`] so callers don't care which path the file took. The field is matched by *type*, not name, so both the `vsfimg`/orb convention (`data`) and the [`crate::builders::compressed_image`] convention (`pixels`) decode.
//!
//! Output is packed α + darkness `u32` per the fluor/toka pixel convention: α = `0xFF` (opaque — alpha shaping lives in the rasteriser's mask), darkness = `255 − visible_RGB` so the buffer drops straight into an `under()` composite with no per-pixel inversion. Both fluor's `Icon` and toka's `Canvas` use this exact convention, so one decoder feeds both with no repack.
//!
//! VSF YCbCr inverse (matches `vsfimg`'s encoder math): `R = Y + 2(Cr − 0.5)`, `B = Y + 2(Cb − 0.5)`, `G = (4Y − R − B) / 2`. Files are VSF RGB by definition — no legacy colour tagging.

use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_get_picture, dav1d_open,
    dav1d_picture_unref, dav1d_send_data,
};
use std::ptr::NonNull;

use crate::decoding::parse::parse;
use crate::file_format::{VsfField, VsfHeader};
use crate::types::VsfType;

/// Decoded image ready to composite. Square or rectangular; the caller crops/masks at draw time.
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    /// Packed α + darkness pixels, row-major, `width * height` long. α byte = `0xFF` (opaque); RGB bytes = `255 − visible_RGB` (VSF RGB gamma2 darkness), already mapped for the display (see [`decode_for_display`]).
    pub pixels: Vec<u32>,
    /// The file's own encoding (the `image` section's `encoding` field, absent ⇒ `gamma2`), before display mapping.
    pub encoding: crate::visual::Encoding,
}

#[derive(Debug)]
pub enum ImageError {
    /// VSF parse or structural problem (header, section, field).
    Parse(String),
    /// File parsed but doesn't carry an `image` section.
    MissingImageSection,
    /// `image` section exists but carried no tensor/AV1 image field.
    MissingImageData,
    /// Image field carried a type this decoder doesn't handle (only `t_u3` tensor and `v(b'a', ...)` AV1 are supported).
    UnsupportedDataType,
    /// Tensor shape isn't `[h, w, 3]`.
    BadTensorShape(Vec<usize>),
    /// rav1d returned an error code or no picture for an AV1 payload.
    Av1Decode(String),
}

impl core::fmt::Display for ImageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ImageError::Parse(s) => write!(f, "VSF parse: {}", s),
            ImageError::MissingImageSection => write!(f, "no 'image' section in file"),
            ImageError::MissingImageData => write!(f, "'image' section has no tensor/AV1 field"),
            ImageError::UnsupportedDataType => {
                write!(f, "image field has unsupported VSF type (expected t_u3 or v(b'a', ...))")
            }
            ImageError::BadTensorShape(s) => write!(f, "tensor shape {:?} not [h, w, 3]", s),
            ImageError::Av1Decode(s) => write!(f, "AV1 decode: {}", s),
        }
    }
}

impl std::error::Error for ImageError {}

/// Decode a full VSF image file — header + `image` section + tensor / AV1 payload — into a ready-to-composite α + darkness buffer, for an SDR display (headroom 1).
pub fn decode(data: &[u8]) -> Result<DecodedImage, ImageError> {
    decode_for_display(data, 1.)
}

/// [`decode`] for a display whose peak is `headroom` × diffuse white. An untagged (gamma 2) image comes out unchanged on an SDR display. A `g2t` image is mapped through [`crate::colour::display::display_light`] for its own brightest code and re-expressed as the gamma 2 display codes this buffer carries, so its highlights fit the display instead of its codes being shown as if they were gamma 2.
pub fn decode_for_display(data: &[u8], headroom: f32) -> Result<DecodedImage, ImageError> {
    let mut img = decode_codes(data)?;
    map_for_display(&mut img, headroom);
    Ok(img)
}

/// Re-express the decoded codes as gamma 2 display codes for `headroom`: one 256-entry table per image, built for the image's brightest code. Identity for gamma 2 on an SDR display.
fn map_for_display(img: &mut DecodedImage, headroom: f32) {
    if img.encoding == crate::visual::Encoding::Gamma2 && !(headroom > 1.) {
        return;
    }
    let peak = img.pixels.iter().map(|p| 255 - (p & 0xFF).min((p >> 8) & 0xFF).min((p >> 16) & 0xFF)).max().unwrap_or(0) as u8;
    let light = crate::colour::display::display_lut_u8(img.encoding, headroom, peak);
    let mut code = [0u32; 256];
    for (c, out) in code.iter_mut().enumerate() {
        // display_light is 0 to 1 and never NaN, so this is 0 to 256, and the saturating u8 cast holds white at 255.
        *out = (light[c].sqrt() * 256.) as u8 as u32;
    }
    for p in img.pixels.iter_mut() {
        let dark = |shift: u32| (255 - code[(255 - ((*p >> shift) & 0xFF)) as usize]) << shift;
        *p = (*p & 0xFF00_0000) | dark(16) | dark(8) | dark(0);
    }
}

/// Decode to the file's own codes, no display mapping.
fn decode_codes(data: &[u8]) -> Result<DecodedImage, ImageError> {
    let (header, _consumed) = VsfHeader::decode(data).map_err(ImageError::Parse)?;

    let img_field = header
        .fields
        .iter()
        .find(|f| f.name == "image")
        .ok_or(ImageError::MissingImageSection)?;

    let mut p = img_field.offset_bytes;
    if p >= data.len() {
        return Err(ImageError::Parse(format!(
            "image section offset {} beyond file length {}",
            p,
            data.len()
        )));
    }
    if data[p] == b'>' {
        p += 1;
    }
    if p >= data.len() || data[p] != b'[' {
        return Err(ImageError::Parse(format!(
            "expected '[' at section start, got byte {:02x}",
            data.get(p).copied().unwrap_or(0)
        )));
    }
    p += 1;

    if p < data.len() && data[p] != b'(' {
        let _name =
            parse(data, &mut p).map_err(|e| ImageError::Parse(format!("section name: {:?}", e)))?;
        let _count =
            parse(data, &mut p).map_err(|e| ImageError::Parse(format!("section n: {:?}", e)))?;
        let _length =
            parse(data, &mut p).map_err(|e| ImageError::Parse(format!("section b: {:?}", e)))?;
    }

    // Match the image payload by type, not field name: `vsfimg`/orb uses `data`, `builders::compressed_image` uses `pixels`. Take the first tensor or AV1 wrapper. The `encoding` field (absent ⇒ gamma 2) may sit on either side of it, so every field is read.
    let mut image_value: Option<VsfType> = None;
    let mut encoding = crate::visual::Encoding::Gamma2;
    for _ in 0..img_field.child_count {
        let field = VsfField::parse(data, &mut p)
            .map_err(|e| ImageError::Parse(format!("field parse: {}", e)))?;
        if field.name == "encoding" {
            if let Some(VsfType::a(text)) = field.values.first() {
                encoding = crate::visual::Encoding::parse(text).map_err(|e| ImageError::Parse(format!("image encoding: {e}")))?;
                if !encoding.is_vsf() {
                    return Err(ImageError::Parse(format!("image encoding '{}': the flat image section is VSF RGB, so only linear, gamma2, g2t or tg2", encoding.as_str())));
                }
            }
            continue;
        }
        if image_value.is_some() {
            continue;
        }
        for v in field.values {
            match v {
                VsfType::t_u3(_) => {
                    image_value = Some(v);
                    break;
                }
                VsfType::v(tag, _) if tag == b'a' => {
                    image_value = Some(v);
                    break;
                }
                _ => {}
            }
        }
    }
    let image_value = image_value.ok_or(ImageError::MissingImageData)?;

    let mut img = match image_value {
        VsfType::t_u3(tensor) => from_rgb_tensor(tensor.shape, tensor.data),
        VsfType::v(tag, av1_bytes) if tag == b'a' => from_av1(&av1_bytes),
        _ => Err(ImageError::UnsupportedDataType),
    }?;
    img.encoding = encoding;
    Ok(img)
}

/// Build directly from an uncompressed `[h, w, 3]` VSF RGB gamma2 buffer.
fn from_rgb_tensor(shape: Vec<usize>, bytes: Vec<u8>) -> Result<DecodedImage, ImageError> {
    if shape.len() != 3 || shape[2] != 3 {
        return Err(ImageError::BadTensorShape(shape));
    }
    // WHY: the shape is file-supplied; a dimension past u32, or one whose product does not match the bytes given, would make the packer read past the buffer (security audit VSF-06).
    let (Ok(h), Ok(w)) = (u32::try_from(shape[0]), u32::try_from(shape[1])) else {
        return Err(ImageError::BadTensorShape(shape));
    };
    let expected = (h as usize).checked_mul(w as usize).and_then(|n| n.checked_mul(3));
    if expected != Some(bytes.len()) {
        return Err(ImageError::BadTensorShape(shape));
    }
    let pixels = pack_alpha_darkness(&bytes, w, h);
    Ok(DecodedImage { width: w, height: h, pixels, encoding: crate::visual::Encoding::Gamma2 })
}

/// Decode an AV1 OBU bitstream → YCbCr → VSF RGB gamma2 → α + darkness. YCbCr inverse mirrors `vsfimg`'s encoder math byte-for-byte. Runs single-threaded (`n_threads` left at the default, but we only ever feed one frame) — safe for the OS-less wasm target where thread spawning would panic.
fn from_av1(av1: &[u8]) -> Result<DecodedImage, ImageError> {
    let mut settings = std::mem::MaybeUninit::<Dav1dSettings>::uninit();
    unsafe { dav1d_default_settings(NonNull::new(settings.as_mut_ptr()).unwrap()) };
    let mut settings = unsafe { settings.assume_init() };
    // Single-threaded, single-frame: the OS-less wasm target can't spawn threads (default auto-threading would panic at runtime), and an avatar/icon is one keyframe — no worker pool or frame-delay buffering needed. Also keeps native decode instant for small images.
    settings.n_threads = 1;
    settings.max_frame_delay = 1;
    // The largest picture decoded here, in pixels (2048 square): rav1d's default is unlimited, and a header naming a huge frame would otherwise reserve its planes before a byte of it is checked (security audit VSF-12).
    settings.frame_size_limit = 1 << 22;

    let mut ctx: Option<Dav1dContext> = None;
    let open = unsafe {
        dav1d_open(
            NonNull::new(&mut ctx as *mut _),
            NonNull::new(&settings as *const _ as *mut _),
        )
    };
    if open.0 < 0 {
        return Err(ImageError::Av1Decode(format!("dav1d_open: {}", open.0)));
    }
    let ctx = ctx.ok_or_else(|| ImageError::Av1Decode("dav1d_open returned null context".into()))?;

    let mut d = Dav1dData::default();
    let data_ptr = unsafe { dav1d_data_create(NonNull::new(&mut d), av1.len()) };
    if data_ptr.is_null() {
        unsafe { dav1d_close(NonNull::new(&mut Some(ctx) as *mut _)) };
        return Err(ImageError::Av1Decode("dav1d_data_create returned null".into()));
    }
    unsafe { std::ptr::copy_nonoverlapping(av1.as_ptr(), data_ptr, av1.len()) };

    // dav1d answers with a negated errno; EAGAIN is 35 on the BSD family and 11 elsewhere, and rav1d passes the host's value thru.
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    const EAGAIN: i32 = -35;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
    const EAGAIN: i32 = -11;
    // Send/drain rounds before giving up: a one-picture stream needs two or three; a stream that never yields one ends here instead of spinning.
    const MAX_ROUNDS: u32 = 1 << 6;
    // THE CANONICAL LOOP (security audit VSF-12): send what is left; whether or not the decoder took it all, ask for a picture. The old pair of loops retried a send that answered EAGAIN without ever draining, and waited forever on a get that answered EAGAIN after a stream too short to hold a frame (two bytes were enough).
    let mut pic = Dav1dPicture::default();
    let mut outcome: Result<(), ImageError> = Err(ImageError::Av1Decode("no picture in the stream".into()));
    for _ in 0..MAX_ROUNDS {
        if d.sz > 0 {
            let sent = unsafe { dav1d_send_data(Some(ctx), NonNull::new(&mut d)) };
            if sent.0 < 0 && sent.0 != EAGAIN {
                outcome = Err(ImageError::Av1Decode(format!("dav1d_send_data: {}", sent.0)));
                break;
            }
        }
        let got = unsafe { dav1d_get_picture(Some(ctx), NonNull::new(&mut pic)) };
        if got.0 == 0 {
            outcome = Ok(());
            break;
        }
        if got.0 != EAGAIN {
            outcome = Err(ImageError::Av1Decode(format!("dav1d_get_picture: {}", got.0)));
            break;
        }
        // Everything sent and still nothing to get: with one thread and no frame delay, nothing is coming.
        if d.sz == 0 {
            break;
        }
    }
    if let Err(e) = outcome {
        unsafe {
            dav1d_data_unref(NonNull::new(&mut d));
            dav1d_close(NonNull::new(&mut Some(ctx) as *mut _));
        }
        return Err(e);
    }

    let width = pic.p.w as usize;
    let height = pic.p.h as usize;
    let stride_y = pic.stride[0] as usize;
    let stride_uv = pic.stride[1] as usize;
    let y_ptr = pic.data[0]
        .ok_or_else(|| ImageError::Av1Decode("missing Y plane".into()))?
        .as_ptr() as *const u8;
    let u_ptr = pic.data[1]
        .ok_or_else(|| ImageError::Av1Decode("missing U plane".into()))?
        .as_ptr() as *const u8;
    let v_ptr = pic.data[2]
        .ok_or_else(|| ImageError::Av1Decode("missing V plane".into()))?
        .as_ptr() as *const u8;

    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let y_val = unsafe { *y_ptr.add(y * stride_y + x) } as f32 / 255.0;
            let u_val = unsafe { *u_ptr.add((y / 2) * stride_uv + (x / 2)) } as f32 / 255.0;
            let v_val = unsafe { *v_ptr.add((y / 2) * stride_uv + (x / 2)) } as f32 / 255.0;
            let cb = u_val - 0.5;
            let cr = v_val - 0.5;
            let r = y_val + 2.0 * cr;
            let b = y_val + 2.0 * cb;
            let g = (4.0 * y_val - r - b) / 2.0;
            // f32 → u8 saturates (< 0 → 0, > 255 → 255, NaN → 0), so out-of-gamut maps cleanly.
            let dr = (255.0 - r * 255.0) as u8 as u32;
            let dg = (255.0 - g * 255.0) as u8 as u32;
            let db = (255.0 - b * 255.0) as u8 as u32;
            pixels.push(0xFF000000 | (dr << 16) | (dg << 8) | db);
        }
    }

    unsafe {
        dav1d_picture_unref(NonNull::new(&mut pic));
        dav1d_close(NonNull::new(&mut Some(ctx) as *mut _));
    }

    Ok(DecodedImage { width: width as u32, height: height as u32, pixels, encoding: crate::visual::Encoding::Gamma2 })
}

/// Pack VSF RGB gamma2 u8 triples into α + darkness u32: α=0xFF, darkness = 255 − visible. The buffer length must be `w * h * 3` (caller guarantees from a verified `[h, w, 3]` shape).
fn pack_alpha_darkness(rgb: &[u8], w: u32, h: u32) -> Vec<u32> {
    let count = (w as usize) * (h as usize);
    let mut pixels = Vec::with_capacity(count);
    for chunk in rgb.chunks_exact(3) {
        let dr = (255 - chunk[0]) as u32;
        let dg = (255 - chunk[1]) as u32;
        let db = (255 - chunk[2]) as u32;
        pixels.push(0xFF000000 | (dr << 16) | (dg << 8) | db);
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_alpha_darkness_inverts_rgb_and_sets_alpha_opaque() {
        let rgb = vec![0u8, 0, 0, 255, 255, 255, 128, 64, 32];
        let p = pack_alpha_darkness(&rgb, 3, 1);
        assert_eq!(p[0], 0xFFFFFFFF);
        assert_eq!(p[1], 0xFF000000);
        assert_eq!(p[2], 0xFF000000 | (127u32 << 16) | (191u32 << 8) | 223u32);
    }
}
