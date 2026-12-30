//! PDF mutation operations:
//! - Vector Multiply-blend Highlights & Notes (`lopdf`)
//! - Transparent-alpha PNG Signatures / Stamps (`lopdf` Image XObject + `/SMask`)
//! - Page Studio: Rotate, Crop (visual/numeric/odd/even/all/reset), Delete, Reorder, Merge (`pdfium-render`)
//! - Built-in multi-page Persian showcase PDF generator

use std::{fmt::Write as FmtWrite, io::Cursor};

use base64::{engine::general_purpose::STANDARD as BASE64_STD, Engine as _};
use flate2::{write::ZlibEncoder, Compression};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};

use crate::shaper::{
    append_isolated_overlay_stream, inject_persian_text_into_pdf, PersianTextPlacement,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HighlightPlacement {
    pub page_index: usize,
    /// Normalized [0.0 .. 1.0] visual coordinates from top-left
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color_hex: String,
    pub opacity: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignaturePlacement {
    pub page_index: usize,
    /// Normalized [0.0 .. 1.0] visual coordinates from top-left
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// `data:image/png;base64,...` or raw base64 PNG bytes
    pub png_base64: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CropRequest {
    /// Target page indices when `scope == "selected"`
    pub page_indices: Vec<usize>,
    /// `"selected"`, `"all"`, `"odd"`, `"even"`
    pub scope: String,
    /// Normalized [0.0 .. 1.0] visual crop box from top-left of current visible page
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// If true, resets `/CropBox` back to `/MediaBox` on target pages
    pub reset: bool,
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::with_capacity(data.len() / 2), Compression::fast());
    use std::io::Write;
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_else(|_| data.to_vec())
}

fn parse_hex_rgb(hex: &str) -> (f32, f32, f32) {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() >= 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(230) as f32 / 255.0;
        let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(66) as f32 / 255.0;
        (r, g, b)
    } else {
        (1.0, 0.90, 0.25)
    }
}

/// Ensures `lopdf::Document::load_mem` succeeds even on PDFs with exotic XRef/Object streams
/// by normalizing through PDFium's `save_to_bytes` if direct load fails.
pub fn load_lopdf_normalized(pdfium: &Pdfium, pdf_bytes: &[u8]) -> Result<Document, String> {
    if let Ok(doc) = Document::load_mem(pdf_bytes) {
        return Ok(doc);
    }
    let normalized = pdfium
        .load_pdf_from_byte_slice(pdf_bytes, None)
        .and_then(|d| d.save_to_bytes())
        .map_err(|e| format!("خطا در بازخوانی ساختار PDF: {}", e))?;
    Document::load_mem(&normalized)
        .map_err(|e| format!("خطا در پردازش ساختار داخلی PDF: {}", e))
}

pub fn normalize_for_lopdf_bytes(pdfium: &Pdfium, pdf_bytes: &[u8]) -> Result<Vec<u8>, String> {
    if Document::load_mem(pdf_bytes).is_ok() {
        Ok(pdf_bytes.to_vec())
    } else {
        pdfium
            .load_pdf_from_byte_slice(pdf_bytes, None)
            .and_then(|d| d.save_to_bytes())
            .map_err(|e| format!("خطا در استانداردسازی PDF: {}", e))
    }
}

fn resolve_inherited_entry<'a>(
    doc: &'a Document,
    mut dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Object> {
    for _ in 0..16 {
        if let Ok(val) = dict.get(key) {
            return doc.dereference(val).ok().map(|(_, o)| o).or(Some(val));
        }
        let Ok(parent_ref) = dict.get(b"Parent").and_then(Object::as_reference) else {
            break;
        };
        let Ok(parent_dict) = doc.get_dictionary(parent_ref) else {
            break;
        };
        dict = parent_dict;
    }
    None
}

fn obj_to_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn visual_transform_for_page(doc: &Document, page_id: ObjectId) -> (f32, f32, [f32; 6]) {
    let default_box = [0.0f32, 0.0, 595.28, 841.89];
    let (bbox, rotation) = if let Ok(page_dict) = doc.get_dictionary(page_id) {
        let parse_box = |key: &[u8]| -> Option<[f32; 4]> {
            let obj = resolve_inherited_entry(doc, page_dict, key)?;
            let arr = obj.as_array().ok()?;
            if arr.len() < 4 {
                return None;
            }
            let x0 = obj_to_f32(&arr[0])?;
            let y0 = obj_to_f32(&arr[1])?;
            let x1 = obj_to_f32(&arr[2])?;
            let y1 = obj_to_f32(&arr[3])?;
            Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
        };
        let b = parse_box(b"CropBox")
            .or_else(|| parse_box(b"MediaBox"))
            .unwrap_or(default_box);
        let r = resolve_inherited_entry(doc, page_dict, b"Rotate")
            .and_then(|o| o.as_i64().ok())
            .map(|v| ((v % 360) + 360) as i32 % 360)
            .unwrap_or(0);
        (b, r)
    } else {
        (default_box, 0)
    };

    let raw_w = (bbox[2] - bbox[0]).max(1.0);
    let raw_h = (bbox[3] - bbox[1]).max(1.0);
    match rotation {
        90 => (raw_h, raw_w, [0.0, 1.0, -1.0, 0.0, bbox[2], bbox[1]]),
        180 => (raw_w, raw_h, [-1.0, 0.0, 0.0, -1.0, bbox[2], bbox[3]]),
        270 => (raw_h, raw_w, [0.0, -1.0, 1.0, 0.0, bbox[0], bbox[3]]),
        _ => (raw_w, raw_h, [1.0, 0.0, 0.0, 1.0, bbox[0], bbox[1]]),
    }
}

fn ensure_page_resource_subdict(
    doc: &mut Document,
    page_id: ObjectId,
    subdict_name: &[u8],
    entry_key: &[u8],
    target_id: ObjectId,
) -> Result<(), String> {
    let inherited_res = {
        let page_dict = doc
            .get_dictionary(page_id)
            .map_err(|e| format!("خطا در دیکشنری صفحه: {}", e))?;
        if page_dict.has(b"Resources") {
            None
        } else {
            resolve_inherited_entry(doc, page_dict, b"Resources").cloned()
        }
    };
    if let Some(res_obj) = inherited_res {
        if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
            page_dict.set("Resources", res_obj);
        }
    }

    let res_ref = {
        let page_dict = doc
            .get_dictionary_mut(page_id)
            .map_err(|e| format!("خطا در دیکشنری صفحه: {}", e))?;
        if !page_dict.has(b"Resources") {
            page_dict.set("Resources", Object::Dictionary(Dictionary::new()));
        }
        page_dict
            .get(b"Resources")
            .ok()
            .and_then(|o| o.as_reference().ok())
    };

    if let Some(res_id) = res_ref {
        let sub_ref = {
            let res_dict = doc
                .get_dictionary_mut(res_id)
                .map_err(|e| format!("خطا در منابع صفحه: {}", e))?;
            if !res_dict.has(subdict_name) {
                res_dict.set(subdict_name.to_vec(), Object::Dictionary(Dictionary::new()));
            }
            res_dict
                .get(subdict_name)
                .ok()
                .and_then(|o| o.as_reference().ok())
        };
        if let Some(sid) = sub_ref {
            let sdict = doc
                .get_dictionary_mut(sid)
                .map_err(|e| format!("خطا در زیرمنابع صفحه: {}", e))?;
            sdict.set(entry_key.to_vec(), Object::Reference(target_id));
        } else {
            let res_dict = doc.get_dictionary_mut(res_id).unwrap();
            let sdict = res_dict
                .get_mut(subdict_name)
                .and_then(Object::as_dict_mut)
                .map_err(|e| format!("خطا در زیرمنابع صفحه: {}", e))?;
            sdict.set(entry_key.to_vec(), Object::Reference(target_id));
        }
    } else {
        let sub_ref = {
            let page_dict = doc.get_dictionary_mut(page_id).unwrap();
            let res_dict = page_dict
                .get_mut(b"Resources")
                .and_then(Object::as_dict_mut)
                .map_err(|e| format!("خطا در منابع صفحه: {}", e))?;
            if !res_dict.has(subdict_name) {
                res_dict.set(subdict_name.to_vec(), Object::Dictionary(Dictionary::new()));
            }
            res_dict
                .get(subdict_name)
                .ok()
                .and_then(|o| o.as_reference().ok())
        };
        if let Some(sid) = sub_ref {
            let sdict = doc.get_dictionary_mut(sid).unwrap();
            sdict.set(entry_key.to_vec(), Object::Reference(target_id));
        } else {
            let page_dict = doc.get_dictionary_mut(page_id).unwrap();
            let res_dict = page_dict.get_mut(b"Resources").unwrap().as_dict_mut().unwrap();
            let sdict = res_dict.get_mut(subdict_name).unwrap().as_dict_mut().unwrap();
            sdict.set(entry_key.to_vec(), Object::Reference(target_id));
        }
    }

    Ok(())
}

/// Adds a vector translucent Multiply-blend highlight box onto a page.
pub fn add_highlight_to_pdf(
    pdfium: &Pdfium,
    pdf_bytes: &[u8],
    hl: &HighlightPlacement,
) -> Result<Vec<u8>, String> {
    let mut doc = load_lopdf_normalized(pdfium, pdf_bytes)?;
    let pages = doc.get_pages();
    let page_num = (hl.page_index + 1) as u32;
    let &page_id = pages
        .get(&page_num)
        .ok_or_else(|| format!("صفحه {} یافت نشد.", page_num))?;

    let (vis_w, vis_h, cm) = visual_transform_for_page(&doc, page_id);
    let rx = hl.x.clamp(0.0, 1.0) * vis_w;
    let rw = hl.width.clamp(0.005, 1.0) * vis_w;
    let rh = hl.height.clamp(0.005, 1.0) * vis_h;
    let ry = (1.0 - (hl.y.clamp(0.0, 1.0) + hl.height.clamp(0.005, 1.0))).max(0.0) * vis_h;

    let alpha = hl.opacity.unwrap_or(0.38).clamp(0.08, 0.95);
    let mut gs_dict = Dictionary::new();
    gs_dict.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs_dict.set("BM", Object::Name(b"Multiply".to_vec()));
    gs_dict.set("ca", Object::Real(alpha));
    gs_dict.set("CA", Object::Real(alpha));
    let gs_id = doc.add_object(gs_dict);
    let gs_name = format!("GSPars{}", gs_id.0);

    ensure_page_resource_subdict(&mut doc, page_id, b"ExtGState", gs_name.as_bytes(), gs_id)?;

    let (r, g, b) = parse_hex_rgb(&hl.color_hex);
    let mut ops = String::with_capacity(200);
    let _ = writeln!(
        ops,
        "q {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} cm /{} gs {:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f Q",
        cm[0], cm[1], cm[2], cm[3], cm[4], cm[5], gs_name, r, g, b, rx, ry, rw, rh
    );

    append_isolated_overlay_stream(&mut doc, page_id, ops.into_bytes())?;

    let mut out = Vec::with_capacity(pdf_bytes.len() + 2048);
    doc.save_to(&mut out)
        .map_err(|e| format!("خطا در ذخیره هایلایت: {}", e))?;
    Ok(out)
}

/// Decodes a transparent PNG signature/stamp and embeds it as a PDF Image XObject + `/SMask`.
pub fn add_signature_to_pdf(
    pdfium: &Pdfium,
    pdf_bytes: &[u8],
    sig: &SignaturePlacement,
) -> Result<Vec<u8>, String> {
    let raw_b64 = sig
        .png_base64
        .split_once("base64,")
        .map(|(_, b)| b)
        .unwrap_or(sig.png_base64.as_str())
        .trim();
    let png_bytes = BASE64_STD
        .decode(raw_b64)
        .map_err(|e| format!("داده تصویر امضا معتبر نیست: {}", e))?;

    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("خطا در خواندن PNG امضا: {}", e))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| "ابعاد تصویر امضا بیش از حد بزرگ است.".to_string())?;
    let mut img_buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut img_buf)
        .map_err(|e| format!("خطا در دیکود پیکسل‌های امضا: {}", e))?;
    let pixels = &img_buf[..info.buffer_size()];
    let px_count = (info.width as usize) * (info.height as usize);

    let mut rgb = Vec::with_capacity(px_count * 3);
    let mut alpha = Vec::with_capacity(px_count);

    match info.color_type {
        png::ColorType::Rgba => {
            for chunk in pixels.chunks_exact(4) {
                rgb.extend_from_slice(&chunk[0..3]);
                alpha.push(chunk[3]);
            }
        }
        png::ColorType::Rgb => {
            rgb.extend_from_slice(pixels);
            alpha.resize(px_count, 255);
        }
        png::ColorType::GrayscaleAlpha => {
            for chunk in pixels.chunks_exact(2) {
                rgb.extend_from_slice(&[chunk[0], chunk[0], chunk[0]]);
                alpha.push(chunk[1]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in pixels {
                rgb.extend_from_slice(&[g, g, g]);
                alpha.push(255);
            }
        }
        png::ColorType::Indexed => {
            return Err("فرمت PNG نمایه‌ای پشتیبانی نمی‌شود؛ از RGBA استفاده کنید.".to_string());
        }
    }

    let mut doc = load_lopdf_normalized(pdfium, pdf_bytes)?;
    let pages = doc.get_pages();
    let page_num = (sig.page_index + 1) as u32;
    let &page_id = pages
        .get(&page_num)
        .ok_or_else(|| format!("صفحه {} یافت نشد.", page_num))?;

    let mut smask_dict = Dictionary::new();
    smask_dict.set("Type", Object::Name(b"XObject".to_vec()));
    smask_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    smask_dict.set("Width", Object::Integer(info.width as i64));
    smask_dict.set("Height", Object::Integer(info.height as i64));
    smask_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
    smask_dict.set("BitsPerComponent", Object::Integer(8));
    smask_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let smask_id = doc.add_object(Stream::new(smask_dict, zlib_compress(&alpha)));

    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(info.width as i64));
    img_dict.set("Height", Object::Integer(info.height as i64));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    img_dict.set("SMask", Object::Reference(smask_id));
    img_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let img_id = doc.add_object(Stream::new(img_dict, zlib_compress(&rgb)));

    let xobj_name = format!("ImSig{}", img_id.0);
    ensure_page_resource_subdict(&mut doc, page_id, b"XObject", xobj_name.as_bytes(), img_id)?;

    let (vis_w, vis_h, cm) = visual_transform_for_page(&doc, page_id);
    let sx = sig.x.clamp(0.0, 0.98) * vis_w;
    let sw = sig.width.clamp(0.02, 1.0) * vis_w;
    let sh = sig.height.clamp(0.01, 1.0) * vis_h;
    let sy = (1.0 - (sig.y.clamp(0.0, 0.98) + sig.height.clamp(0.01, 1.0))).max(0.0) * vis_h;

    let mut ops = String::with_capacity(200);
    let _ = writeln!(
        ops,
        "q {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} cm q {:.3} 0 0 {:.3} {:.3} {:.3} cm /{} Do Q Q",
        cm[0], cm[1], cm[2], cm[3], cm[4], cm[5], sw, sh, sx, sy, xobj_name
    );

    append_isolated_overlay_stream(&mut doc, page_id, ops.into_bytes())?;

    let mut out = Vec::with_capacity(pdf_bytes.len() + 16_384);
    doc.save_to(&mut out)
        .map_err(|e| format!("خطا در ذخیره امضا در PDF: {}", e))?;
    Ok(out)
}

/// Rotates specified 0-based pages by `delta_degrees` (multiples of 90).
pub fn rotate_pages_in_pdf(
    pdfium: &Pdfium,
    pdf_bytes: &[u8],
    page_indices: &[usize],
    delta_degrees: i32,
) -> Result<Vec<u8>, String> {
    let doc = pdfium
        .load_pdf_from_byte_slice(pdf_bytes, None)
        .map_err(|e| format!("خطا در بارگذاری PDF: {}", e))?;
    let total = doc.pages().len() as usize;

    for &idx in page_indices {
        if idx >= total {
            continue;
        }
        let mut page = doc
            .pages()
            .get(idx as PdfPageIndex)
            .map_err(|e| format!("خطا در دسترسی به صفحه {}: {}", idx + 1, e))?;
        let cur_deg = match page.rotation().unwrap_or(PdfPageRenderRotation::None) {
            PdfPageRenderRotation::None => 0,
            PdfPageRenderRotation::Degrees90 => 90,
            PdfPageRenderRotation::Degrees180 => 180,
            PdfPageRenderRotation::Degrees270 => 270,
        };
        let next_deg = ((cur_deg + delta_degrees) % 360 + 360) % 360;
        let next_rot = match next_deg {
            90 => PdfPageRenderRotation::Degrees90,
            180 => PdfPageRenderRotation::Degrees180,
            270 => PdfPageRenderRotation::Degrees270,
            _ => PdfPageRenderRotation::None,
        };
        page.set_rotation(next_rot);
    }

    doc.save_to_bytes()
        .map_err(|e| format!("خطا در ذخیره چرخش صفحات: {}", e))
}

/// Crops target pages (`selected`, `all`, `odd`, `even`) using normalized visual coordinates,
/// or resets `/CropBox` back to `/MediaBox` when `req.reset == true`.
pub fn crop_pages_in_pdf(
    pdfium: &Pdfium,
    pdf_bytes: &[u8],
    req: &CropRequest,
) -> Result<Vec<u8>, String> {
    if !req.reset && (req.width < 0.03 || req.height < 0.03) {
        return Err("ناحیه برش بیش از حد کوچک است.".to_string());
    }

    let doc = pdfium
        .load_pdf_from_byte_slice(pdf_bytes, None)
        .map_err(|e| format!("خطا در بارگذاری PDF: {}", e))?;
    let total = doc.pages().len() as usize;

    let targets: Vec<usize> = match req.scope.as_str() {
        "all" => (0..total).collect(),
        "odd" => (0..total).filter(|i| i % 2 == 0).collect(),  // 1-based odd: 1, 3, 5 -> 0, 2, 4
        "even" => (0..total).filter(|i| i % 2 == 1).collect(), // 1-based even: 2, 4, 6 -> 1, 3, 5
        _ => req
            .page_indices
            .iter()
            .copied()
            .filter(|&i| i < total)
            .collect(),
    };

    if targets.is_empty() {
        return Err("هیچ صفحه‌ای برای برش انتخاب نشده است.".to_string());
    }

    let nx = req.x.clamp(0.0, 0.96);
    let ny = req.y.clamp(0.0, 0.96);
    let nw = req.width.clamp(0.03, 1.0 - nx);
    let nh = req.height.clamp(0.03, 1.0 - ny);

    for idx in targets {
        let mut page = doc
            .pages()
            .get(idx as PdfPageIndex)
            .map_err(|e| format!("خطا در خواندن صفحه {}: {}", idx + 1, e))?;

        let media_rect = page
            .boundaries()
            .media()
            .map(|b| b.bounds)
            .unwrap_or_else(|_| PdfRect::new_from_values(0.0, 0.0, 841.89, 595.28));

        if req.reset {
            page.boundaries_mut()
                .set_crop(media_rect)
                .map_err(|e| format!("خطا در بازنشانی برش صفحه {}: {}", idx + 1, e))?;
            continue;
        }

        let cur_box = page
            .boundaries()
            .crop()
            .map(|b| b.bounds)
            .unwrap_or(media_rect);

        let bx0 = cur_box.left().value;
        let by0 = cur_box.bottom().value;
        let bx1 = cur_box.right().value;
        let by1 = cur_box.top().value;
        let raw_w = (bx1 - bx0).max(1.0);
        let raw_h = (by1 - by0).max(1.0);

        let vx0 = nx;
        let vx1 = nx + nw;
        let vy_top = 1.0 - ny;
        let vy_bot = 1.0 - (ny + nh);

        let rot = page.rotation().unwrap_or(PdfPageRenderRotation::None);
        let (new_left, new_bottom, new_right, new_top) = match rot {
            PdfPageRenderRotation::Degrees90 => (
                bx0 + ny * raw_w,
                by0 + vx0 * raw_h,
                bx0 + (ny + nh) * raw_w,
                by0 + vx1 * raw_h,
            ),
            PdfPageRenderRotation::Degrees180 => (
                bx0 + (1.0 - vx1) * raw_w,
                by0 + ny * raw_h,
                bx0 + (1.0 - vx0) * raw_w,
                by0 + (ny + nh) * raw_h,
            ),
            PdfPageRenderRotation::Degrees270 => (
                bx0 + vy_bot * raw_w,
                by0 + (1.0 - vx1) * raw_h,
                bx0 + vy_top * raw_w,
                by0 + (1.0 - vx0) * raw_h,
            ),
            PdfPageRenderRotation::None => (
                bx0 + vx0 * raw_w,
                by0 + vy_bot * raw_h,
                bx0 + vx1 * raw_w,
                by0 + vy_top * raw_h,
            ),
        };

        let crop_rect = PdfRect::new_from_values(new_bottom, new_left, new_top, new_right);
        page.boundaries_mut()
            .set_crop(crop_rect)
            .map_err(|e| format!("خطا در اعمال برش صفحه {}: {}", idx + 1, e))?;
    }

    doc.save_to_bytes()
        .map_err(|e| format!("خطا در ذخیره برش صفحات: {}", e))
}

/// Deletes specified 0-based page indices by rebuilding the document cleanly via single-pass
/// `FPDF_ImportPages` so deleted page streams are physically purged.
pub fn delete_pages_from_pdf(
    pdfium: &Pdfium,
    pdf_bytes: &[u8],
    delete_indices: &[usize],
) -> Result<Vec<u8>, String> {
    let src = pdfium
        .load_pdf_from_byte_slice(pdf_bytes, None)
        .map_err(|e| format!("خطا در بارگذاری PDF: {}", e))?;
    let total = src.pages().len() as usize;

    let del_set: rustc_hash::FxHashSet<usize> = delete_indices.iter().copied().collect();
    let kept_order: Vec<usize> = (0..total).filter(|i| !del_set.contains(i)).collect();

    if kept_order.is_empty() {
        return Err("نمی‌توان تمام صفحات سند را حذف کرد (حداقل ۱ صفحه باید باقی بماند).".to_string());
    }
    if kept_order.len() == total {
        return Ok(pdf_bytes.to_vec());
    }

    reorder_pages_with_loaded_doc(pdfium, &src, &kept_order)
}

/// Reorders (or subsets/duplicates) pages according to 0-based `new_order` in one shared-resource pass.
pub fn reorder_pages_in_pdf(
    pdfium: &Pdfium,
    pdf_bytes: &[u8],
    new_order: &[usize],
) -> Result<Vec<u8>, String> {
    if new_order.is_empty() {
        return Err("ترتیب جدید صفحات خالی است.".to_string());
    }
    let src = pdfium
        .load_pdf_from_byte_slice(pdf_bytes, None)
        .map_err(|e| format!("خطا در بارگذاری PDF: {}", e))?;
    reorder_pages_with_loaded_doc(pdfium, &src, new_order)
}

fn reorder_pages_with_loaded_doc(
    pdfium: &Pdfium,
    src: &PdfDocument<'_>,
    new_order: &[usize],
) -> Result<Vec<u8>, String> {
    let total = src.pages().len() as usize;
    let mut csv = String::with_capacity(new_order.len() * 4);
    for &idx in new_order {
        if idx >= total {
            return Err(format!("شماره صفحه {} خارج از محدوده سند است.", idx + 1));
        }
        if !csv.is_empty() {
            csv.push(',');
        }
        let _ = write!(csv, "{}", idx + 1);
    }

    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|e| format!("خطا در ساخت سند جدید: {}", e))?;
    dest.pages_mut()
        .copy_pages_from_document(src, &csv, 0)
        .map_err(|e| format!("خطا در بازچینی صفحات: {}", e))?;

    dest.save_to_bytes()
        .map_err(|e| format!("خطا در ذخیره ترتیب جدید صفحات: {}", e))
}

/// Merges multiple PDF buffers (each with an optional 1-based page range string like `"1-3,5"`)
/// into a single combined PDF buffer.
pub fn merge_pdf_buffers(
    pdfium: &Pdfium,
    sources: &[(&[u8], Option<&str>)],
) -> Result<Vec<u8>, String> {
    if sources.is_empty() {
        return Err("هیچ فایلی برای ادغام انتخاب نشده است.".to_string());
    }

    let mut dest = pdfium
        .create_new_pdf()
        .map_err(|e| format!("خطا در ایجاد سند ادغام: {}", e))?;

    for (idx, (bytes, page_spec)) in sources.iter().enumerate() {
        let src = pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(|e| format!("خطا در خواندن فایل شماره {} هنگام ادغام: {}", idx + 1, e))?;
        let count = src.pages().len();
        if count == 0 {
            continue;
        }
        let dst_pos = dest.pages().len();
        let default_range = if count == 1 {
            "1".to_string()
        } else {
            format!("1-{}", count)
        };
        let spec = page_spec
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_range);

        dest.pages_mut()
            .copy_pages_from_document(&src, spec, dst_pos)
            .map_err(|e| format!("خطا در ادغام صفحات ({}): {}", spec, e))?;
    }

    if dest.pages().is_empty() {
        return Err("سند ادغام‌شده هیچ صفحه‌ای ندارد.".to_string());
    }

    dest.save_to_bytes()
        .map_err(|e| format!("خطا در ذخیره سند ادغام‌شده: {}", e))
}

/// Inserts all pages of `insert_bytes` into `base_bytes` at 0-based `insert_at` (`0..=base_len`).
pub fn insert_pdf_into_pdf(
    pdfium: &Pdfium,
    base_bytes: &[u8],
    insert_bytes: &[u8],
    insert_at: usize,
) -> Result<Vec<u8>, String> {
    let mut base_doc = pdfium
        .load_pdf_from_byte_slice(base_bytes, None)
        .map_err(|e| format!("خطا در بارگذاری سند اصلی: {}", e))?;
    let ins_doc = pdfium
        .load_pdf_from_byte_slice(insert_bytes, None)
        .map_err(|e| format!("خطا در بارگذاری فایل ورودی برای ادغام: {}", e))?;

    let ins_count = ins_doc.pages().len();
    if ins_count == 0 {
        return Err("فایل انتخاب‌شده هیچ صفحه‌ای ندارد.".to_string());
    }

    let base_count = base_doc.pages().len() as usize;
    let dst_idx = insert_at.min(base_count) as PdfPageIndex;
    let spec = if ins_count == 1 {
        "1".to_string()
    } else {
        format!("1-{}", ins_count)
    };

    base_doc
        .pages_mut()
        .copy_pages_from_document(&ins_doc, &spec, dst_idx)
        .map_err(|e| format!("خطا در درج صفحات فایل جدید: {}", e))?;

    base_doc
        .save_to_bytes()
        .map_err(|e| format!("خطا در ذخیره ادغام: {}", e))
}

/// Generates a rich 3-page Persian RTL showcase PDF in memory so users can immediately test
/// Persian search, copy, text insertion, highlight, signature, crop, rotate, reorder, delete & merge.
pub fn build_sample_persian_pdf(pdfium: &Pdfium) -> Result<Vec<u8>, String> {
    let mut doc = pdfium
        .create_new_pdf()
        .map_err(|e| format!("خطا در ساخت سند نمونه: {}", e))?;

    for _ in 0..3 {
        let end = doc.pages().len();
        doc.pages_mut()
            .create_page_at_index(PdfPagePaperSize::a4(), end)
            .map_err(|e| format!("خطا در افزودن صفحه نمونه: {}", e))?;
    }

    let mut bytes = doc
        .save_to_bytes()
        .map_err(|e| format!("خطا در ذخیره اولیه سند نمونه: {}", e))?;

    let placements = [
        // Page 1
        PersianTextPlacement {
            page_index: 0,
            x: 0.08,
            y: 0.09,
            width: 0.84,
            font_id: None,
            font_size: 24.0,
            color_hex: "#0F172A".to_string(),
            bg_hex: Some("#EFF6FF".to_string()),
            align: Some("right".to_string()),
            rtl: true,
            text: "پارس پی‌دی‌اف (ParsPDF) — ویرایشگر فوق‌سریع PDF فارسی".to_string(),
        },
        PersianTextPlacement {
            page_index: 0,
            x: 0.08,
            y: 0.21,
            width: 0.84,
            font_id: None,
            font_size: 13.5,
            color_hex: "#1E293B".to_string(),
            bg_hex: None,
            align: Some("right".to_string()),
            rtl: true,
            text: "به پارس پی‌دی‌اف خوش آمدید! این سند نمونه با موتور بومی Rust و شکل‌دهی دقیق حروف فارسی (HarfBuzz / BiDi) تولید شده است.\n\nامکانات آماده آزمایش در این صفحه:\n۱. جستجوی هوشمند فارسی (Ctrl+F یا Ctrl+K): عبارت «می‌شود» یا شماره «1405» را حتی بدون نیم‌فاصله یا با ی/ک عربی جستجو کنید.\n۲. درج متن فارسی، هایلایت با ترکیب رنگ واقعی (Multiply) و امضای شفاف از داک شناور پایین.\n۳. کپی استاندارد متن فارسی بدون برعکس شدن حروف و با حفظ نیم‌فاصله‌ها.".to_string(),
        },
        PersianTextPlacement {
            page_index: 0,
            x: 0.08,
            y: 0.56,
            width: 0.84,
            font_id: None,
            font_size: 13.0,
            color_hex: "#0369A1".to_string(),
            bg_hex: Some("#F0F9FF".to_string()),
            align: Some("right".to_string()),
            rtl: true,
            text: "نمونه قرارداد آزمایشی سال ۱۴۰۵ — مبلغ ۲۵۰,۰۰۰,۰۰۰ ریال (Status: Approved)".to_string(),
        },
        // Page 2
        PersianTextPlacement {
            page_index: 1,
            x: 0.08,
            y: 0.10,
            width: 0.84,
            font_id: None,
            font_size: 20.0,
            color_hex: "#0F172A".to_string(),
            bg_hex: Some("#FEF3C7".to_string()),
            align: Some("right".to_string()),
            rtl: true,
            text: "صفحه دوم — آزمایش برش (Crop)، چرخش ۹۰ درجه و امضا".to_string(),
        },
        PersianTextPlacement {
            page_index: 1,
            x: 0.08,
            y: 0.23,
            width: 0.84,
            font_id: None,
            font_size: 13.5,
            color_hex: "#334155".to_string(),
            bg_hex: None,
            align: Some("right".to_string()),
            rtl: true,
            text: "در داک شناور پایین روی «برش» کلیک کنید و کادر دلخواه را بکشید؛ می‌توانید برش را روی همین صفحه، صفحات زوج، فرد یا کل صفحات اعمال کنید.\n\nمحل امضای دیجیتال یا دستی در کادر زیر:".to_string(),
        },
        // Page 3
        PersianTextPlacement {
            page_index: 2,
            x: 0.08,
            y: 0.10,
            width: 0.84,
            font_id: None,
            font_size: 20.0,
            color_hex: "#0F172A".to_string(),
            bg_hex: Some("#DCFCE7".to_string()),
            align: Some("right".to_string()),
            rtl: true,
            text: "صفحه سوم — استودیو صفحات: جابجایی، حذف و ادغام فایل‌ها".to_string(),
        },
        PersianTextPlacement {
            page_index: 2,
            x: 0.08,
            y: 0.23,
            width: 0.84,
            font_id: None,
            font_size: 13.5,
            color_hex: "#334155".to_string(),
            bg_hex: None,
            align: Some("right".to_string()),
            rtl: true,
            text: "روی دکمه «نمای شبکه‌ای ⊞» در کپسول سمت راست یا داک پایین کلیک کنید تا وارد میز مدیریت صفحات شوید.\nدر آن نما می‌توانید صفحات را با کشیدن و رها کردن (Drag & Drop) جابجا کنید، بچرخانید، حذف کنید یا چند فایل PDF را با هم ادغام (Merge) نمایید.".to_string(),
        },
    ];

    for p in &placements {
        bytes = inject_persian_text_into_pdf(&bytes, p)?;
    }

    Ok(bytes)
}
