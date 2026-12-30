pub mod dialogs;
pub mod engine;
pub mod mutate;
pub mod persian;
pub mod shaper;

use std::{path::PathBuf, sync::Arc};

use serde::Serialize;
use tauri::{http::Response, Manager, State};

use crate::{
    dialogs::{pick_pdf_files, pick_save_pdf_path},
    engine::{DocumentSummary, EngineState, MergeSourceSpec, SearchResponse, with_pdfium},
    mutate::{CropRequest, HighlightPlacement, SignaturePlacement},
    shaper::{discover_persian_fonts, FontInfo, PersianTextPlacement},
};

pub struct SharedEngine(pub Arc<EngineState>);

#[derive(Clone, Debug, Serialize)]
pub struct BootPayload {
    pub fonts: Vec<FontInfo>,
    pub initial_docs: Vec<DocumentSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExternalPdfCandidate {
    pub path: String,
    pub file_name: String,
    pub page_count: usize,
}

#[tauri::command]
async fn get_boot_state(state: State<'_, SharedEngine>) -> Result<BootPayload, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let fonts = discover_persian_fonts();
        let mut initial_docs = Vec::new();

        for arg in std::env::args().skip(1) {
            let trimmed = arg.trim_matches('"');
            if trimmed.to_ascii_lowercase().ends_with(".pdf") {
                let p = PathBuf::from(trimmed);
                if p.is_file() {
                    if let Ok(sum) = eng.open_file(&p) {
                        initial_docs.push(sum);
                    }
                }
            }
        }

        Ok(BootPayload {
            fonts,
            initial_docs,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pick_and_open_pdfs(state: State<'_, SharedEngine>) -> Result<Vec<DocumentSummary>, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let paths = pick_pdf_files(true, "انتخاب فایل‌های PDF برای باز کردن");
        let mut opened = Vec::new();
        for p in paths {
            opened.push(eng.open_file(&p)?);
        }
        Ok(opened)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_pdf_path(
    path: String,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.open_file(&PathBuf::from(path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_sample_pdf(state: State<'_, SharedEngine>) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.open_sample_document())
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn close_tab(doc_id: u64, state: State<'_, SharedEngine>) {
    state.0.close_document(doc_id);
}

#[tauri::command]
async fn undo_doc(doc_id: u64, state: State<'_, SharedEngine>) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.undo(doc_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn redo_doc(doc_id: u64, state: State<'_, SharedEngine>) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.redo(doc_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_doc(
    doc_id: u64,
    save_as: bool,
    state: State<'_, SharedEngine>,
) -> Result<Option<DocumentSummary>, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let current = eng.get_summary(doc_id)?;
        let target_path = if save_as || current.file_path.is_none() {
            let Some(chosen) = pick_save_pdf_path(&current.title, "ذخیره فایل PDF") else {
                return Ok(None);
            };
            Some(chosen)
        } else {
            None
        };
        eng.save_document(doc_id, target_path).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn search_doc(
    doc_id: u64,
    query: String,
    state: State<'_, SharedEngine>,
) -> Result<SearchResponse, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.search_document(doc_id, &query))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn extract_persian_text(
    doc_id: u64,
    page_index: Option<usize>,
    state: State<'_, SharedEngine>,
) -> Result<String, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.extract_persian_page_text(doc_id, page_index))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn place_persian_text(
    doc_id: u64,
    placement: PersianTextPlacement,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.add_persian_text(doc_id, placement))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn place_highlight(
    doc_id: u64,
    highlight: HighlightPlacement,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.add_highlight(doc_id, highlight))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn place_signature(
    doc_id: u64,
    signature: SignaturePlacement,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.add_signature(doc_id, signature))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn rotate_doc_pages(
    doc_id: u64,
    page_indices: Vec<usize>,
    delta_degrees: i32,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        eng.rotate_pages(doc_id, page_indices, delta_degrees)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn crop_doc_pages(
    doc_id: u64,
    request: CropRequest,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.crop_pages(doc_id, request))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn delete_doc_pages(
    doc_id: u64,
    page_indices: Vec<usize>,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.delete_pages(doc_id, page_indices))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reorder_doc_pages(
    doc_id: u64,
    new_order: Vec<usize>,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.reorder_pages(doc_id, new_order))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pick_and_insert_pdfs(
    doc_id: u64,
    insert_at: Option<usize>,
    state: State<'_, SharedEngine>,
) -> Result<Option<DocumentSummary>, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || {
        let paths = pick_pdf_files(true, "انتخاب فایل‌های PDF برای افزودن به سند فعلی");
        if paths.is_empty() {
            return Ok(None);
        }
        eng.insert_files_into_doc(doc_id, paths, insert_at).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pick_files_for_merge() -> Result<Vec<ExternalPdfCandidate>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let paths = pick_pdf_files(true, "انتخاب فایل‌های PDF برای ادغام (Merge)");
        let mut list = Vec::with_capacity(paths.len());
        for p in paths {
            let bytes = EngineState::read_pdf_file_bytes(&p)?;
            let page_count = with_pdfium(|pdfium| {
                let d = pdfium
                    .load_pdf_from_byte_slice(&bytes, None)
                    .map_err(|e| format!("فایل PDF نامعتبر است ({}): {}", p.display(), e))?;
                Ok(d.pages().len() as usize)
            })?;
            let file_name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "فایل.pdf".to_string());
            list.push(ExternalPdfCandidate {
                path: p.to_string_lossy().into_owned(),
                file_name,
                page_count,
            });
        }
        Ok(list)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn merge_pdfs_to_tab(
    specs: Vec<MergeSourceSpec>,
    state: State<'_, SharedEngine>,
) -> Result<DocumentSummary, String> {
    let eng = Arc::clone(&state.0);
    tauri::async_runtime::spawn_blocking(move || eng.merge_into_new_tab(specs))
        .await
        .map_err(|e| e.to_string())?
}

fn parse_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v.to_string());
            }
        }
    }
    None
}

pub fn run() {
    let engine = Arc::new(EngineState::new());
    let protocol_engine = Arc::clone(&engine);

    tauri::Builder::default()
        .manage(SharedEngine(engine))
        .register_asynchronous_uri_scheme_protocol("pdfrender", move |_ctx, request, responder| {
            let query = request.uri().query().unwrap_or("");
            let doc_id = parse_query_param(query, "doc")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let page_idx = parse_query_param(query, "page")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let width_px = parse_query_param(query, "w")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(1100);
            let prewarm = parse_query_param(query, "pre")
                .map(|v| v == "1")
                .unwrap_or(false);

            let eng = Arc::clone(&protocol_engine);
            rayon::spawn(move || {
                match eng.render_page_bmp(doc_id, page_idx, width_px, prewarm) {
                    Ok(bmp_arc) => {
                        let resp = Response::builder()
                            .status(200)
                            .header("Content-Type", "image/bmp")
                            .header("Access-Control-Allow-Origin", "*")
                            .header("Cache-Control", "public, max-age=3600, immutable")
                            .body((*bmp_arc).clone())
                            .unwrap();
                        responder.respond(resp);
                    }
                    Err(err_msg) => {
                        let resp = Response::builder()
                            .status(404)
                            .header("Content-Type", "text/plain; charset=utf-8")
                            .header("Access-Control-Allow-Origin", "*")
                            .body(err_msg.into_bytes())
                            .unwrap();
                        responder.respond(resp);
                    }
                }
            });
        })
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.set_focus();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_boot_state,
            pick_and_open_pdfs,
            open_pdf_path,
            open_sample_pdf,
            close_tab,
            undo_doc,
            redo_doc,
            save_doc,
            search_doc,
            extract_persian_text,
            place_persian_text,
            place_highlight,
            place_signature,
            rotate_doc_pages,
            crop_doc_pages,
            delete_doc_pages,
            reorder_doc_pages,
            pick_and_insert_pdfs,
            pick_files_for_merge,
            merge_pdfs_to_tab,
        ])
        .run(tauri::generate_context!())
        .expect("خطا در اجرای اپلیکیشن ParsPDF");
}
