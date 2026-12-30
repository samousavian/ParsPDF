use std::{io::Cursor, sync::Arc};

use base64::{engine::general_purpose::STANDARD as BASE64_STD, Engine as _};
use parspdf::{
    engine::{EngineState, MergeSourceSpec},
    mutate::{CropRequest, HighlightPlacement, SignaturePlacement},
    persian::{fix_persian_extracted_text, normalize_for_search_with_map},
    shaper::PersianTextPlacement,
};

fn build_tiny_rgba_png_base64() -> String {
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(Cursor::new(&mut png_bytes), 4, 4);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        // 4x4 semi-transparent blue pixels
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for _ in 0..16 {
            rgba.extend_from_slice(&[29, 78, 216, 200]);
        }
        writer.write_image_data(&rgba).expect("png data");
    }
    format!("data:image/png;base64,{}", BASE64_STD.encode(&png_bytes))
}

#[test]
fn test_persian_search_normalization_and_copy_fixer() {
    // 1. Arabic Yeh/Kaf, vowel marks, ZWNJ, and Persian/Arabic digits all unify cleanly
    let (n1, map1) = normalize_for_search_with_map("مِی‌خُواهَم در سال ۱۴۰۵ كد يكتا بگيرم");
    let (n2, _) = normalize_for_search_with_map("میخواهم در سال 1405 کد یکتا بگیرم");
    assert_eq!(n1, n2);
    assert_eq!(n1.chars().count(), map1.len());

    // 2. Visually-reversed LTR Presentation Forms ("ﻡﻼﺳ") -> clean logical "سلام"
    let reversed_salam = "\u{FEE2}\u{FEFC}\u{FEB3}";
    assert_eq!(fix_persian_extracted_text(reversed_salam), "سلام");

    // 3. Visually-reversed "می‌شود" in Presentation Forms recovers ZWNJ (نیم‌فاصله)
    // Logical: م (init FEE3) + ی (final FEF2) + ش (init FEB7) + و (final FEEE) + د (isol FEA9)
    // Visual LTR: FEA9 FEEE FEB7 FEF2 FEE3
    let reversed_mishavad = "\u{FEA9}\u{FEEE}\u{FEB7}\u{FEF2}\u{FEE3}";
    assert_eq!(fix_persian_extracted_text(reversed_mishavad), "می‌شود");
}

#[test]
fn test_full_pdf_engine_lifecycle_persian_and_page_studio() {
    let engine = Arc::new(EngineState::new());

    // 1. Generate 3-page sample Persian PDF shaped with HarfBuzz + TrueType Identity-H
    let doc1 = engine.open_sample_document().expect("sample Persian PDF");
    assert_eq!(doc1.page_count, 3);

    // 2. Render full page & thumbnail to 32-bit BGRA BMP and verify cache hit
    let bmp = engine
        .render_page_bmp(doc1.doc_id, 0, 900, false)
        .expect("render page 0");
    assert_eq!(&bmp[0..2], b"BM");
    assert!(bmp.len() > 500_000);

    let bmp_cached = engine
        .render_page_bmp(doc1.doc_id, 0, 900, false)
        .expect("cached page 0");
    assert!(Arc::ptr_eq(&bmp, &bmp_cached));

    // 3. Normalized Persian search across embedded /ToUnicode shaped glyphs
    // Searches ASCII "1405" against Persian "۱۴۰۵" inside the PDF!
    let search_res = engine
        .search_document(doc1.doc_id, "1405")
        .expect("search 1405");
    assert!(
        search_res.total_matches >= 1,
        "Expected ASCII 1405 to match Persian ۱۴۰۵ in PDF"
    );
    assert!(!search_res.matches[0].rects.is_empty());

    // Search without ZWNJ ("میشود") against text containing ZWNJ ("می‌شود")
    let search_zwnj = engine
        .search_document(doc1.doc_id, "میشود")
        .expect("search without zwnj");
    assert!(search_zwnj.total_matches >= 1);

    // 4. Smart Persian text extraction
    let extracted_p1 = engine
        .extract_persian_page_text(doc1.doc_id, Some(0))
        .expect("extract page 1");
    assert!(extracted_p1.contains("پارس"));

    // 5. Phase 2 Mutations: RTL Persian Text + Multiply Highlight + Transparent PNG Signature
    let after_text = engine
        .add_persian_text(
            doc1.doc_id,
            PersianTextPlacement {
                page_index: 1,
                x: 0.12,
                y: 0.45,
                width: 0.70,
                font_id: None,
                font_size: 16.0,
                color_hex: "#1E293B".to_string(),
                bg_hex: Some("#FEF9C3".to_string()),
                align: Some("right".to_string()),
                rtl: true,
                text: "یادداشت آزمایشی: کتاب‌های فارسی ۲۰۲۶".to_string(),
            },
        )
        .expect("place persian text");
    assert!(after_text.dirty);
    assert!(after_text.can_undo);

    engine
        .add_highlight(
            doc1.doc_id,
            HighlightPlacement {
                page_index: 1,
                x: 0.10,
                y: 0.20,
                width: 0.50,
                height: 0.05,
                color_hex: "#FACC15".to_string(),
                opacity: Some(0.38),
            },
        )
        .expect("place highlight");

    engine
        .add_signature(
            doc1.doc_id,
            SignaturePlacement {
                page_index: 1,
                x: 0.20,
                y: 0.65,
                width: 0.25,
                height: 0.10,
                png_base64: build_tiny_rgba_png_base64(),
            },
        )
        .expect("place transparent signature");

    // Verify our newly inserted Persian text is searchable inside the mutated PDF!
    let search_inserted = engine
        .search_document(doc1.doc_id, "کتابهای فارسی")
        .expect("search inserted text without ZWNJ");
    assert_eq!(search_inserted.total_matches, 1);
    assert_eq!(search_inserted.matches[0].page_index, 1);

    // 6. Phase 3: Rotate page 2 by 90 degrees -> portrait A4 becomes landscape
    let orig_w = after_text.pages[1].width_pt;
    let orig_h = after_text.pages[1].height_pt;
    let rotated = engine
        .rotate_pages(doc1.doc_id, vec![1], 90)
        .expect("rotate 90");
    assert_eq!(rotated.pages[1].rotation_deg, 90);
    assert!((rotated.pages[1].width_pt - orig_h).abs() < 1.0);
    assert!((rotated.pages[1].height_pt - orig_w).abs() < 1.0);

    // 7. Phase 3: Crop page 1 to 50% width x 50% height, then reset crop
    let cropped = engine
        .crop_pages(
            doc1.doc_id,
            CropRequest {
                page_indices: vec![0],
                scope: "selected".to_string(),
                x: 0.10,
                y: 0.10,
                width: 0.50,
                height: 0.50,
                reset: false,
            },
        )
        .expect("crop page 0");
    assert!(cropped.pages[0].is_cropped);
    assert!((cropped.pages[0].width_pt - orig_w * 0.5).abs() < 2.0);

    let uncropped = engine
        .crop_pages(
            doc1.doc_id,
            CropRequest {
                page_indices: vec![0],
                scope: "selected".to_string(),
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
                reset: true,
            },
        )
        .expect("reset crop");
    assert!(!uncropped.pages[0].is_cropped);
    assert!((uncropped.pages[0].width_pt - orig_w).abs() < 2.0);

    // 8. Phase 3: Reorder pages [1, 2, 0] -> page 1 (with our inserted text) moves to index 0!
    let reordered = engine
        .reorder_pages(doc1.doc_id, vec![1, 2, 0])
        .expect("reorder pages");
    assert_eq!(reordered.page_count, 3);
    let search_after_reorder = engine
        .search_document(doc1.doc_id, "کتابهای فارسی")
        .expect("search after reorder");
    assert_eq!(search_after_reorder.matches[0].page_index, 0);

    // 9. Phase 3: Delete guard (cannot delete all pages) + Delete 1 page + Undo/Redo
    assert!(engine.delete_pages(doc1.doc_id, vec![0, 1, 2]).is_err());

    let after_del = engine
        .delete_pages(doc1.doc_id, vec![2])
        .expect("delete last page");
    assert_eq!(after_del.page_count, 2);

    let undone = engine.undo(doc1.doc_id).expect("undo delete");
    assert_eq!(undone.page_count, 3);

    let redone = engine.redo(doc1.doc_id).expect("redo delete");
    assert_eq!(redone.page_count, 2);

    // 10. Phase 3: Merge multiple documents (with page range filter!) into a new tab
    let doc2 = engine.open_sample_document().expect("second doc");
    let merged = engine
        .merge_into_new_tab(vec![
            MergeSourceSpec {
                doc_id: Some(doc1.doc_id),
                file_path: None,
                page_range: None, // all 2 pages of doc1
            },
            MergeSourceSpec {
                doc_id: Some(doc2.doc_id),
                file_path: None,
                page_range: Some("1-2".to_string()), // first 2 pages of doc2
            },
        ])
        .expect("merge two PDFs");
    assert_eq!(merged.page_count, 4);
}
