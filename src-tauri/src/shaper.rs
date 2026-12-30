//! BiDi + HarfBuzz (rustybuzz) Persian RTL text shaping and vector TrueType
//! Type0 / CIDFontType2 (Identity-H) PDF embedding via lopdf.

use std::{
    collections::BTreeMap,
    env,
    fmt::Write as FmtWrite,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

use flate2::{write::ZlibEncoder, Compression};
use lopdf::{content::Content, Dictionary, Document, Object, ObjectId, Stream};
use parking_lot::RwLock;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use unicode_bidi::{BidiInfo, Level};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FontInfo {
    pub id: String,
    pub label: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersianTextPlacement {
    pub page_index: usize,
    /// Normalized [0.0 .. 1.0] coordinates relative to visible top-left of the page
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub font_id: Option<String>,
    pub font_size: f32,
    pub color_hex: String,
    pub bg_hex: Option<String>,
    pub align: Option<String>, // "right" (default), "center", "left"
    pub rtl: bool,
    pub text: String,
}

struct ShapedGlyph {
    gid: u16,
    /// Offset from the start of the line (visual left = 0) in PDF points
    x_pt: f32,
    y_pt: f32,
    adv_units: u16,
    unicode_text: String,
}

struct ShapedLine {
    glyphs: Vec<ShapedGlyph>,
    total_width_pt: f32,
}

static FONT_CACHE: LazyLock<RwLock<FxHashMap<String, Arc<Vec<u8>>>>> =
    LazyLock::new(|| RwLock::new(FxHashMap::default()));

/// Discovers Persian-capable TrueType fonts installed on Windows.
pub fn discover_persian_fonts() -> Vec<FontInfo> {
    let mut dirs = vec![PathBuf::from(r"C:\Windows\Fonts")];
    if let Ok(local_app) = env::var("LOCALAPPDATA") {
        let user_fonts = PathBuf::from(local_app).join(r"Microsoft\Windows\Fonts");
        if user_fonts.is_dir() {
            dirs.push(user_fonts);
        }
    }

    // Curated priority order: popular Persian fonts first, then built-in Windows fonts
    let candidates: &[(&str, &str, &[&str])] = &[
        ("vazirmatn", "وزیرمتن (Vazirmatn)", &["Vazirmatn-Regular.ttf", "Vazirmatn.ttf", "Vazir.ttf"]),
        ("iransans", "ایران‌سنس (IRANSans)", &["IRANSansWeb.ttf", "IRANSans.ttf", "IRANSansX-Regular.ttf"]),
        ("bnazanin", "بی نازنین (B Nazanin)", &["BNazanin.ttf", "BNAZANIN.TTF"]),
        ("btitr", "بی تیتر (B Titr)", &["BTitrBd.ttf", "BTITRBD.TTF"]),
        ("sahel", "ساحل (Sahel)", &["Sahel.ttf"]),
        ("shabnam", "شبنم (Shabnam)", &["Shabnam.ttf"]),
        ("tahoma", "تاهوما (Tahoma)", &["tahoma.ttf", "TAHOMA.TTF"]),
        ("tahoma-bold", "تاهوما ضخیم (Tahoma Bold)", &["tahomabd.ttf", "TAHOMABD.TTF"]),
        ("segoeui", "سگو (Segoe UI)", &["segoeui.ttf", "SEGOEUI.TTF"]),
        ("segoeui-bold", "سگو ضخیم (Segoe UI Bold)", &["segoeuib.ttf", "SEGOEUIB.TTF"]),
        ("arial", "آریال (Arial)", &["arial.ttf", "ARIAL.TTF"]),
        ("times", "تایمز (Times New Roman)", &["times.ttf", "TIMES.TTF"]),
    ];

    let mut found = Vec::new();
    for (id, label, filenames) in candidates {
        'dir_loop: for dir in &dirs {
            for fname in *filenames {
                let candidate = dir.join(fname);
                if candidate.is_file() {
                    found.push(FontInfo {
                        id: (*id).to_string(),
                        label: (*label).to_string(),
                        path: candidate.to_string_lossy().into_owned(),
                    });
                    break 'dir_loop;
                }
            }
        }
    }
    found
}

pub fn load_font_bytes(font_id: Option<&str>) -> Result<(String, Arc<Vec<u8>>), String> {
    let fonts = discover_persian_fonts();
    let chosen = if let Some(req_id) = font_id {
        fonts
            .iter()
            .find(|f| f.id.eq_ignore_ascii_case(req_id))
            .or_else(|| fonts.first())
    } else {
        fonts.first()
    }
    .ok_or_else(|| "هیچ فونت فارسی استانداردی در ویندوز یافت نشد.".to_string())?;

    if let Some(cached) = FONT_CACHE.read().get(&chosen.path) {
        return Ok((chosen.id.clone(), Arc::clone(cached)));
    }

    let bytes = fs::read(Path::new(&chosen.path))
        .map_err(|e| format!("خطا در خواندن فایل فونت {}: {}", chosen.path, e))?;
    let arc = Arc::new(bytes);
    FONT_CACHE.write().insert(chosen.path.clone(), Arc::clone(&arc));
    Ok((chosen.id.clone(), arc))
}

fn parse_hex_rgb(hex: &str) -> (f32, f32, f32) {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() >= 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(20) as f32 / 255.0;
        let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(24) as f32 / 255.0;
        let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(32) as f32 / 255.0;
        (r, g, b)
    } else {
        (0.08, 0.10, 0.14)
    }
}

/// Replaces punctuation glyphs missing from certain Persian fonts (e.g. em-dash U+2014)
/// with supported equivalents so `.notdef` tofu boxes never appear in rendered PDFs.
fn sanitize_for_font(face: &rustybuzz::Face<'_>, input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '\u{200C}' | '\u{200D}' | '\u{200E}' | '\u{200F}' | ' ' | '\t') {
            out.push(ch);
            continue;
        }
        if face.glyph_index(ch).is_some() {
            out.push(ch);
        } else {
            match ch {
                '\u{2014}' | '\u{2013}' | '\u{2212}' => out.push('-'),
                '\u{06CC}' if face.glyph_index('\u{064A}').is_some() => out.push('\u{064A}'),
                '\u{06A9}' if face.glyph_index('\u{0643}').is_some() => out.push('\u{0643}'),
                _ => out.push(' '),
            }
        }
    }
    out
}

/// Shapes a single logical line into visual left-to-right positioned glyphs using
/// UAX #9 BiDi (`unicode-bidi`) + OpenType Arabic/Persian shaping (`rustybuzz`).
fn shape_line(
    face: &rustybuzz::Face<'_>,
    raw_line: &str,
    font_size_pt: f32,
    default_rtl: bool,
) -> ShapedLine {
    let sanitized = sanitize_for_font(face, raw_line);
    let line = sanitized.as_str();
    if line.is_empty() {
        return ShapedLine {
            glyphs: Vec::new(),
            total_width_pt: 0.0,
        };
    }

    let upem = face.units_per_em().max(1) as f32;
    let scale_pt = font_size_pt / upem;
    let base_level = if default_rtl {
        Some(Level::rtl())
    } else {
        Some(Level::ltr())
    };

    let bidi = BidiInfo::new(line, base_level);
    let mut glyphs = Vec::new();
    let mut cursor_x_pt = 0.0f32;

    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for run in runs {
            let run_str = &line[run.clone()];
            if run_str.is_empty() {
                continue;
            }
            let is_rtl = levels[run.start].is_rtl();

            let mut buf = rustybuzz::UnicodeBuffer::new();
            buf.push_str(run_str);
            buf.guess_segment_properties();
            buf.set_direction(if is_rtl {
                rustybuzz::Direction::RightToLeft
            } else {
                rustybuzz::Direction::LeftToRight
            });

            let out = rustybuzz::shape(face, &[], buf);
            let infos = out.glyph_infos();
            let positions = out.glyph_positions();

            // Precompute cluster byte boundaries inside run_str for accurate /ToUnicode mapping
            let mut cluster_starts: Vec<usize> =
                infos.iter().map(|i| (i.cluster as usize).min(run_str.len())).collect();
            cluster_starts.sort_unstable();
            cluster_starts.dedup();

            let mut assigned_clusters = rustc_hash::FxHashSet::default();

            for (info, pos) in infos.iter().zip(positions.iter()) {
                let gid = info.glyph_id as u16;
                let c_start = (info.cluster as usize).min(run_str.len());
                let unicode_text = if assigned_clusters.insert(c_start) {
                    let c_end = cluster_starts
                        .iter()
                        .copied()
                        .find(|&b| b > c_start)
                        .unwrap_or(run_str.len());
                    run_str.get(c_start..c_end).unwrap_or("").to_string()
                } else {
                    String::new()
                };

                let x_off_pt = pos.x_offset as f32 * scale_pt;
                let y_off_pt = pos.y_offset as f32 * scale_pt;
                let x_adv_pt = pos.x_advance as f32 * scale_pt;
                let adv_units = ((pos.x_advance.max(0) as f32 * 1000.0) / upem).round() as u16;

                glyphs.push(ShapedGlyph {
                    gid,
                    x_pt: cursor_x_pt + x_off_pt,
                    y_pt: y_off_pt,
                    adv_units,
                    unicode_text,
                });

                cursor_x_pt += x_adv_pt;
            }
        }
    }

    ShapedLine {
        glyphs,
        total_width_pt: cursor_x_pt,
    }
}

/// Wraps a paragraph by words if its shaped width exceeds `max_width_pt`.
fn wrap_and_shape_text(
    face: &rustybuzz::Face<'_>,
    text: &str,
    font_size_pt: f32,
    max_width_pt: f32,
    rtl: bool,
) -> Vec<ShapedLine> {
    let mut lines = Vec::new();
    let effective_max = max_width_pt.max(font_size_pt * 2.5);

    for raw_line in text.split('\n') {
        let clean = raw_line.trim_end_matches('\r');
        if clean.is_empty() {
            lines.push(ShapedLine {
                glyphs: Vec::new(),
                total_width_pt: 0.0,
            });
            continue;
        }

        let full_shaped = shape_line(face, clean, font_size_pt, rtl);
        if full_shaped.total_width_pt <= effective_max || !clean.contains(' ') {
            lines.push(full_shaped);
            continue;
        }

        // Greedy word wrap
        let mut current = String::new();
        for word in clean.split(' ') {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", current, word)
            };
            let shaped_cand = shape_line(face, &candidate, font_size_pt, rtl);
            if shaped_cand.total_width_pt > effective_max && !current.is_empty() {
                lines.push(shape_line(face, &current, font_size_pt, rtl));
                current = word.to_string();
            } else {
                current = candidate;
            }
        }
        if !current.is_empty() {
            lines.push(shape_line(face, &current, font_size_pt, rtl));
        }
    }

    lines
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::with_capacity(data.len() / 2), Compression::fast());
    use std::io::Write;
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_else(|_| data.to_vec())
}

fn build_tounicode_cmap(glyph_to_text: &BTreeMap<u16, String>) -> Vec<u8> {
    let entries: Vec<(u16, String)> = glyph_to_text
        .iter()
        .filter(|(_, s)| !s.is_empty())
        .map(|(&gid, s)| {
            let mut hex = String::new();
            for unit in s.encode_utf16() {
                let _ = write!(hex, "{:04X}", unit);
            }
            (gid, hex)
        })
        .filter(|(_, hex)| !hex.is_empty())
        .collect();

    let mut cmap = String::with_capacity(512 + entries.len() * 24);
    cmap.push_str(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );

    for chunk in entries.chunks(100) {
        let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
        for (gid, utf16_hex) in chunk {
            let _ = writeln!(cmap, "<{:04X}> <{}>", gid, utf16_hex);
        }
        cmap.push_str("endbfchar\n");
    }

    cmap.push_str(
        "endcmap\n\
         CMapName currentdict /CMap defineresource pop\n\
         end\n\
         end\n",
    );
    cmap.into_bytes()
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

fn extract_visible_box_and_rotation(doc: &Document, page_id: ObjectId) -> ([f32; 4], i32) {
    let default_box = [0.0, 0.0, 595.28, 841.89];
    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return (default_box, 0);
    };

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

    let bbox = parse_box(b"CropBox")
        .or_else(|| parse_box(b"MediaBox"))
        .unwrap_or(default_box);

    let rot = resolve_inherited_entry(doc, page_dict, b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .map(|r| ((r % 360) + 360) as i32 % 360)
        .unwrap_or(0);

    (bbox, rot)
}

/// Embeds a TrueType Identity-H Persian font and appends vector shaped RTL text
/// onto the specified PDF page, returning the updated PDF bytes.
pub fn inject_persian_text_into_pdf(
    pdf_bytes: &[u8],
    placement: &PersianTextPlacement,
) -> Result<Vec<u8>, String> {
    if placement.text.trim().is_empty() {
        return Err("متن واردشده خالی است.".to_string());
    }

    let mut doc = Document::load_mem(pdf_bytes)
        .map_err(|e| format!("خطا در بازخوانی ساختار PDF: {}", e))?;

    let pages = doc.get_pages();
    let page_num = (placement.page_index + 1) as u32;
    let &page_id = pages
        .get(&page_num)
        .ok_or_else(|| format!("صفحه {} در سند یافت نشد.", page_num))?;

    let (font_tag, font_bytes) = load_font_bytes(placement.font_id.as_deref())?;
    let face = rustybuzz::Face::from_slice(&font_bytes, 0)
        .ok_or_else(|| "فایل فونت معتبر نیست.".to_string())?;

    let (bbox, rotation) = extract_visible_box_and_rotation(&doc, page_id);
    let raw_w = (bbox[2] - bbox[0]).max(1.0);
    let raw_h = (bbox[3] - bbox[1]).max(1.0);

    // Visual width & height as seen by the user after page /Rotate
    let (vis_w, vis_h, cm_matrix) = match rotation {
        90 => (raw_h, raw_w, [0.0, 1.0, -1.0, 0.0, bbox[2], bbox[1]]),
        180 => (raw_w, raw_h, [-1.0, 0.0, 0.0, -1.0, bbox[2], bbox[3]]),
        270 => (raw_h, raw_w, [0.0, -1.0, 1.0, 0.0, bbox[0], bbox[3]]),
        _ => (raw_w, raw_h, [1.0, 0.0, 0.0, 1.0, bbox[0], bbox[1]]),
    };

    let font_size = placement.font_size.clamp(6.0, 140.0);
    let pad = (font_size * 0.35).max(4.0);
    let box_x = placement.x.clamp(0.0, 0.98) * vis_w;
    let box_w = (placement.width.clamp(0.05, 1.0) * vis_w).min(vis_w - box_x);
    let box_top_y = (1.0 - placement.y.clamp(0.0, 0.98)) * vis_h;

    let shaped_lines =
        wrap_and_shape_text(&face, &placement.text, font_size, (box_w - 2.0 * pad).max(24.0), placement.rtl);

    // Collect used glyph metrics and Unicode strings
    let mut glyph_widths: BTreeMap<u16, u16> = BTreeMap::new();
    let mut glyph_tounicode: BTreeMap<u16, String> = BTreeMap::new();
    for line in &shaped_lines {
        for g in &line.glyphs {
            glyph_widths.entry(g.gid).or_insert(g.adv_units);
            if !g.unicode_text.is_empty() {
                glyph_tounicode
                    .entry(g.gid)
                    .or_insert_with(|| g.unicode_text.clone());
            }
        }
    }

    // Embed TrueType font file stream (/FontFile2)
    let upem = face.units_per_em().max(1) as f32;
    let ascender = ((face.ascender() as f32 * 1000.0) / upem).round() as i64;
    let descender = ((face.descender() as f32 * 1000.0) / upem).round() as i64;
    let gb = face.global_bounding_box();
    let font_bbox = vec![
        Object::Integer(((gb.x_min as f32 * 1000.0) / upem).round() as i64),
        Object::Integer(((gb.y_min as f32 * 1000.0) / upem).round() as i64),
        Object::Integer(((gb.x_max as f32 * 1000.0) / upem).round() as i64),
        Object::Integer(((gb.y_max as f32 * 1000.0) / upem).round() as i64),
    ];

    let mut ff2_dict = Dictionary::new();
    ff2_dict.set("Length1", Object::Integer(font_bytes.len() as i64));
    ff2_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let ff2_id = doc.add_object(Stream::new(ff2_dict, zlib_compress(&font_bytes)));

    let base_font_name = format!("ParsPDF-{}", font_tag.replace('-', ""));

    let mut descriptor = Dictionary::new();
    descriptor.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    descriptor.set("FontName", Object::Name(base_font_name.as_bytes().to_vec()));
    descriptor.set("Flags", Object::Integer(32));
    descriptor.set("FontBBox", Object::Array(font_bbox));
    descriptor.set("ItalicAngle", Object::Integer(0));
    descriptor.set("Ascent", Object::Integer(ascender));
    descriptor.set("Descent", Object::Integer(descender));
    descriptor.set("CapHeight", Object::Integer(ascender));
    descriptor.set("StemV", Object::Integer(80));
    descriptor.set("FontFile2", Object::Reference(ff2_id));
    let descriptor_id = doc.add_object(descriptor);

    // Build /W width array: [gid [width] ...]
    let mut w_array = Vec::with_capacity(glyph_widths.len() * 2);
    for (gid, w) in &glyph_widths {
        w_array.push(Object::Integer(*gid as i64));
        w_array.push(Object::Array(vec![Object::Integer(*w as i64)]));
    }

    let mut cid_sys = Dictionary::new();
    cid_sys.set("Registry", Object::string_literal("Adobe"));
    cid_sys.set("Ordering", Object::string_literal("Identity"));
    cid_sys.set("Supplement", Object::Integer(0));

    let mut cid_font = Dictionary::new();
    cid_font.set("Type", Object::Name(b"Font".to_vec()));
    cid_font.set("Subtype", Object::Name(b"CIDFontType2".to_vec()));
    cid_font.set("BaseFont", Object::Name(base_font_name.as_bytes().to_vec()));
    cid_font.set("CIDSystemInfo", Object::Dictionary(cid_sys));
    cid_font.set("FontDescriptor", Object::Reference(descriptor_id));
    cid_font.set("DW", Object::Integer(600));
    cid_font.set("W", Object::Array(w_array));
    cid_font.set("CIDToGIDMap", Object::Name(b"Identity".to_vec()));
    let cid_font_id = doc.add_object(cid_font);

    // /ToUnicode CMap stream
    let cmap_bytes = build_tounicode_cmap(&glyph_tounicode);
    let mut cmap_dict = Dictionary::new();
    cmap_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let cmap_id = doc.add_object(Stream::new(cmap_dict, zlib_compress(&cmap_bytes)));

    let mut type0_font = Dictionary::new();
    type0_font.set("Type", Object::Name(b"Font".to_vec()));
    type0_font.set("Subtype", Object::Name(b"Type0".to_vec()));
    type0_font.set("BaseFont", Object::Name(base_font_name.as_bytes().to_vec()));
    type0_font.set("Encoding", Object::Name(b"Identity-H".to_vec()));
    type0_font.set(
        "DescendantFonts",
        Object::Array(vec![Object::Reference(cid_font_id)]),
    );
    type0_font.set("ToUnicode", Object::Reference(cmap_id));
    let type0_id = doc.add_object(type0_font);

    // Register unique font key in page /Resources -> /Font
    let font_res_name = format!("FPars{}", type0_id.0);
    attach_font_to_page_resources(&mut doc, page_id, font_res_name.as_bytes(), type0_id)?;

    // Build PDF drawing stream
    let line_height = font_size * 1.38;
    let total_box_h = shaped_lines.len() as f32 * line_height + 2.0 * pad;
    let box_bottom_y = box_top_y - total_box_h;

    let mut stream_buf = String::with_capacity(1024);
    let _ = writeln!(
        stream_buf,
        "q {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} cm",
        cm_matrix[0], cm_matrix[1], cm_matrix[2], cm_matrix[3], cm_matrix[4], cm_matrix[5]
    );

    // Optional solid background fill behind text annotation
    if let Some(bg) = placement.bg_hex.as_deref().filter(|s| !s.is_empty() && *s != "transparent") {
        let (br, bg_c, bb) = parse_hex_rgb(bg);
        let _ = writeln!(
            stream_buf,
            "{:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f",
            br, bg_c, bb, box_x, box_bottom_y, box_w, total_box_h
        );
    }

    let (tr, tg, tb) = parse_hex_rgb(&placement.color_hex);
    let align = placement
        .align
        .as_deref()
        .unwrap_or(if placement.rtl { "right" } else { "left" });

    let _ = writeln!(
        stream_buf,
        "BT /{} {:.2} Tf {:.3} {:.3} {:.3} rg",
        font_res_name, font_size, tr, tg, tb
    );

    for (idx, line) in shaped_lines.iter().enumerate() {
        let baseline_y = box_top_y - pad - font_size * 0.86 - (idx as f32 * line_height);
        let line_start_x = match align {
            "left" => box_x + pad,
            "center" => box_x + ((box_w - line.total_width_pt) * 0.5).max(pad),
            _ => (box_x + box_w - pad - line.total_width_pt).max(box_x + 2.0),
        };

        for g in &line.glyphs {
            let gx = line_start_x + g.x_pt;
            let gy = baseline_y + g.y_pt;
            let _ = writeln!(stream_buf, "1 0 0 1 {:.3} {:.3} Tm <{:04X}> Tj", gx, gy, g.gid);
        }
    }

    stream_buf.push_str("ET\nQ\n");

    append_isolated_overlay_stream(&mut doc, page_id, stream_buf.into_bytes())?;

    let mut out = Vec::with_capacity(pdf_bytes.len() + 32_768);
    doc.save_to(&mut out)
        .map_err(|e| format!("خطا در ذخیره‌سازی متن فارسی در PDF: {}", e))?;
    Ok(out)
}

fn attach_font_to_page_resources(
    doc: &mut Document,
    page_id: ObjectId,
    font_key: &[u8],
    font_obj_id: ObjectId,
) -> Result<(), String> {
    // Ensure the page has its own /Resources dictionary (cloning inherited /Resources if needed)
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

    let res_ref_or_inline = {
        let page_dict = doc
            .get_dictionary_mut(page_id)
            .map_err(|e| format!("خطا در دیکشنری صفحه: {}", e))?;
        if !page_dict.has(b"Resources") {
            page_dict.set("Resources", Object::Dictionary(Dictionary::new()));
        }
        page_dict.get(b"Resources").ok().and_then(|o| o.as_reference().ok())
    };

    if let Some(res_id) = res_ref_or_inline {
        let font_dict_ref = {
            let res_dict = doc
                .get_dictionary_mut(res_id)
                .map_err(|e| format!("خطا در منابع صفحه: {}", e))?;
            if !res_dict.has(b"Font") {
                res_dict.set("Font", Object::Dictionary(Dictionary::new()));
            }
            res_dict.get(b"Font").ok().and_then(|o| o.as_reference().ok())
        };
        if let Some(fdict_id) = font_dict_ref {
            let fdict = doc
                .get_dictionary_mut(fdict_id)
                .map_err(|e| format!("خطا در لیست فونت‌های صفحه: {}", e))?;
            fdict.set(font_key.to_vec(), Object::Reference(font_obj_id));
        } else {
            let res_dict = doc.get_dictionary_mut(res_id).unwrap();
            if let Ok(fdict) = res_dict.get_mut(b"Font").and_then(Object::as_dict_mut) {
                fdict.set(font_key.to_vec(), Object::Reference(font_obj_id));
            }
        }
    } else {
        let font_dict_ref = {
            let page_dict = doc.get_dictionary_mut(page_id).unwrap();
            let res_dict = page_dict
                .get_mut(b"Resources")
                .and_then(Object::as_dict_mut)
                .map_err(|e| format!("خطا در منابع صفحه: {}", e))?;
            if !res_dict.has(b"Font") {
                res_dict.set("Font", Object::Dictionary(Dictionary::new()));
            }
            res_dict.get(b"Font").ok().and_then(|o| o.as_reference().ok())
        };
        if let Some(fdict_id) = font_dict_ref {
            let fdict = doc.get_dictionary_mut(fdict_id).unwrap();
            fdict.set(font_key.to_vec(), Object::Reference(font_obj_id));
        } else {
            let page_dict = doc.get_dictionary_mut(page_id).unwrap();
            let res_dict = page_dict.get_mut(b"Resources").unwrap().as_dict_mut().unwrap();
            let fdict = res_dict.get_mut(b"Font").unwrap().as_dict_mut().unwrap();
            fdict.set(font_key.to_vec(), Object::Reference(font_obj_id));
        }
    }

    Ok(())
}

/// Wraps existing page `/Contents` inside `q ... Q` and appends our new compressed stream
/// so any unclosed CTM transformation in the original PDF cannot distort our overlay.
pub fn append_isolated_overlay_stream(
    doc: &mut Document,
    page_id: ObjectId,
    overlay_ops: Vec<u8>,
) -> Result<(), String> {
    let q_open_id = doc.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));

    let mut post_bytes = Vec::with_capacity(overlay_ops.len() + 4);
    post_bytes.extend_from_slice(b"Q\n");
    post_bytes.extend_from_slice(&overlay_ops);

    let mut overlay_dict = Dictionary::new();
    overlay_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
    let overlay_id = doc.add_object(Stream::new(overlay_dict, zlib_compress(&post_bytes)));

    let existing_contents = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Contents").ok().cloned());

    let mut new_array = Vec::new();
    match existing_contents {
        Some(Object::Reference(id)) => {
            new_array.push(Object::Reference(q_open_id));
            new_array.push(Object::Reference(id));
            new_array.push(Object::Reference(overlay_id));
        }
        Some(Object::Array(arr)) if !arr.is_empty() => {
            new_array.push(Object::Reference(q_open_id));
            new_array.extend(arr);
            new_array.push(Object::Reference(overlay_id));
        }
        _ => {
            let mut direct_dict = Dictionary::new();
            direct_dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            let direct_id = doc.add_object(Stream::new(direct_dict, zlib_compress(&overlay_ops)));
            new_array.push(Object::Reference(direct_id));
        }
    }

    let _ = Content { operations: Vec::new() }; // keep lopdf content module linked
    let page_dict = doc
        .get_dictionary_mut(page_id)
        .map_err(|e| format!("خطا در ثبت لایه متنی: {}", e))?;
    page_dict.set("Contents", Object::Array(new_array));
    Ok(())
}
