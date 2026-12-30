//! Core high-speed PDF document session engine:
//! - Multi-tab in-memory document state + 24-step instant Undo/Redo snapshots
//! - Memory-mapped file ingestion (`memmap2`) without holding OS file locks
//! - Zero-compression 32-bit BGRA BMP renderer + dual LRU cache (pages + thumbnails)
//! - Proactive background neighbor page pre-warming
//! - Normalized Persian search (with broken visual-LTR fallback) + exact visual highlight rects
//! - Smart Persian Copy text extractor

use std::{
    collections::VecDeque,
    env,
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock,
    },
    time::Instant,
};

use memmap2::Mmap;
use parking_lot::{Mutex, RwLock};
use pdfium_render::prelude::*;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::{
    mutate::{
        add_highlight_to_pdf, add_signature_to_pdf, build_sample_persian_pdf, crop_pages_in_pdf,
        delete_pages_from_pdf, insert_pdf_into_pdf, merge_pdf_buffers, normalize_for_lopdf_bytes,
        reorder_pages_in_pdf, rotate_pages_in_pdf, CropRequest, HighlightPlacement,
        SignaturePlacement,
    },
    persian::{
        fix_persian_extracted_text, is_visually_reversed_line, normalize_for_search_with_map,
    },
    shaper::{inject_persian_text_into_pdf, PersianTextPlacement},
};

const MAX_UNDO_STEPS: usize = 24;
const MAX_FULL_PAGE_CACHE: usize = 36;
const MAX_THUMB_CACHE: usize = 600;

static PDFIUM_INSTANCE: LazyLock<Result<Pdfium, String>> = LazyLock::new(bind_pdfium);
static PDFIUM_FFI_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

fn bind_pdfium() -> Result<Pdfium, String> {
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();

    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidate_dirs.push(dir.to_path_buf());
            candidate_dirs.push(dir.join("bin"));
            candidate_dirs.push(dir.join("resources").join("bin"));
            if let Some(parent) = dir.parent() {
                candidate_dirs.push(parent.to_path_buf());
            }
        }
    }

    // Build-time manifest directory helps `cargo test` locate `src-tauri/bin/pdfium.dll`
    let manifest_bin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin");
    candidate_dirs.push(manifest_bin);

    if let Ok(cwd) = env::current_dir() {
        candidate_dirs.push(cwd.clone());
        candidate_dirs.push(cwd.join("bin"));
        candidate_dirs.push(cwd.join("src-tauri").join("bin"));
    }

    for dir in candidate_dirs {
        let lib_path = Pdfium::pdfium_platform_library_name_at_path(&dir);
        if lib_path.is_file() {
            if let Ok(bindings) = Pdfium::bind_to_library(&lib_path) {
                return Ok(Pdfium::new(bindings));
            }
        }
    }

    Pdfium::bind_to_system_library()
        .map(Pdfium::new)
        .map_err(|e| format!("موتور بومی PDFium یافت نشد (pdfium.dll): {}", e))
}

pub fn with_pdfium<T>(f: impl FnOnce(&Pdfium) -> Result<T, String>) -> Result<T, String> {
    let pdfium = PDFIUM_INSTANCE.as_ref().map_err(Clone::clone)?;
    let _guard = PDFIUM_FFI_LOCK.lock();
    f(pdfium)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PageMeta {
    pub index: usize,
    /// Visual width in PDF points (after `/CropBox` and `/Rotate`)
    pub width_pt: f32,
    /// Visual height in PDF points (after `/CropBox` and `/Rotate`)
    pub height_pt: f32,
    pub rotation_deg: i32,
    pub is_cropped: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DocumentSummary {
    pub doc_id: u64,
    pub title: String,
    pub file_path: Option<String>,
    pub revision: u64,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub page_count: usize,
    pub size_bytes: usize,
    pub load_ms: f64,
    pub pages: Vec<PageMeta>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NormalizedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchMatch {
    pub page_index: usize,
    pub snippet: String,
    pub rects: Vec<NormalizedRect>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub total_matches: usize,
    pub elapsed_ms: f64,
    pub matches: Vec<SearchMatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergeSourceSpec {
    /// Either an open `doc_id` or a disk `file_path`
    pub doc_id: Option<u64>,
    pub file_path: Option<String>,
    pub page_range: Option<String>,
}

struct DocSession {
    id: u64,
    title: String,
    file_path: Option<PathBuf>,
    bytes: Arc<Vec<u8>>,
    revision: u64,
    dirty: bool,
    undo_stack: Vec<Arc<Vec<u8>>>,
    redo_stack: Vec<Arc<Vec<u8>>>,
    pages: Vec<PageMeta>,
}

impl DocSession {
    fn summary(&self, load_ms: f64) -> DocumentSummary {
        DocumentSummary {
            doc_id: self.id,
            title: self.title.clone(),
            file_path: self
                .file_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            revision: self.revision,
            dirty: self.dirty,
            can_undo: !self.undo_stack.is_empty(),
            can_redo: !self.redo_stack.is_empty(),
            page_count: self.pages.len(),
            size_bytes: self.bytes.len(),
            load_ms,
            pages: self.pages.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RenderKey {
    doc_id: u64,
    revision: u64,
    page_index: usize,
    width_px: u32,
}

#[derive(Default)]
struct LruBucket {
    map: FxHashMap<RenderKey, Arc<Vec<u8>>>,
    order: VecDeque<RenderKey>,
}

impl LruBucket {
    fn get(&mut self, key: &RenderKey) -> Option<Arc<Vec<u8>>> {
        let val = self.map.get(key).cloned()?;
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(*key);
        Some(val)
    }

    fn insert(&mut self, key: RenderKey, val: Arc<Vec<u8>>, cap: usize) {
        if self.map.contains_key(&key) {
            if let Some(pos) = self.order.iter().position(|k| *k == key) {
                self.order.remove(pos);
            }
        } else if self.map.len() >= cap {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            }
        }
        self.order.push_back(key);
        self.map.insert(key, val);
    }

    fn purge_doc_except_rev(&mut self, doc_id: u64, keep_rev: Option<u64>) {
        self.map
            .retain(|k, _| k.doc_id != doc_id || Some(k.revision) == keep_rev);
        self.order
            .retain(|k| k.doc_id != doc_id || Some(k.revision) == keep_rev);
    }
}

#[derive(Default)]
struct RenderCache {
    pages: LruBucket,
    thumbs: LruBucket,
}

pub struct EngineState {
    next_id: AtomicU64,
    docs: RwLock<FxHashMap<u64, DocSession>>,
    cache: Mutex<RenderCache>,
}

impl Default for EngineState {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineState {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            docs: RwLock::new(FxHashMap::default()),
            cache: Mutex::new(RenderCache::default()),
        }
    }

    /// Reads file bytes rapidly via memory-mapping (`memmap2`) and immediately drops the OS map
    /// so Windows never locks the user's PDF file against in-place saving.
    pub fn read_pdf_file_bytes(path: &Path) -> Result<Vec<u8>, String> {
        let file = File::open(path)
            .map_err(|e| format!("خطا در باز کردن فایل {}: {}", path.display(), e))?;
        let meta = file
            .metadata()
            .map_err(|e| format!("خطا در خواندن مشخصات فایل: {}", e))?;
        if meta.len() == 0 {
            return Err("فایل انتخاب‌شده خالی است.".to_string());
        }
        // SAFETY: Read-only map copied immediately into owned buffer before dropping handle
        let mmap = unsafe {
            Mmap::map(&file).map_err(|e| format!("خطا در نگاشت حافظه فایل: {}", e))?
        };
        Ok(mmap.as_ref().to_vec())
    }

    pub fn open_file(&self, path: &Path) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());

        // If already open in a tab and clean, return existing tab summary
        {
            let docs = self.docs.read();
            for session in docs.values() {
                if session.file_path.as_deref() == Some(canonical.as_path()) && !session.dirty {
                    return Ok(session.summary(t0.elapsed().as_secs_f64() * 1000.0));
                }
            }
        }

        let bytes = Self::read_pdf_file_bytes(&canonical)?;
        let title = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "سند بدون نام.pdf".to_string());

        self.register_document(title, Some(canonical), bytes, false, t0)
    }

    pub fn open_sample_document(&self) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let bytes = with_pdfium(build_sample_persian_pdf)?;
        self.register_document(
            "راهنمای_پارس_پی‌دی‌اف.pdf".to_string(),
            None,
            bytes,
            false,
            t0,
        )
    }

    pub fn register_document(
        &self,
        title: String,
        file_path: Option<PathBuf>,
        bytes: Vec<u8>,
        dirty: bool,
        t0: Instant,
    ) -> Result<DocumentSummary, String> {
        let pages = inspect_pages_meta(&bytes)?;
        let doc_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let session = DocSession {
            id: doc_id,
            title,
            file_path,
            bytes: Arc::new(bytes),
            revision: 1,
            dirty,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pages,
        };
        let summary = session.summary(t0.elapsed().as_secs_f64() * 1000.0);
        self.docs.write().insert(doc_id, session);
        Ok(summary)
    }

    pub fn close_document(&self, doc_id: u64) {
        self.docs.write().remove(&doc_id);
        let mut cache = self.cache.lock();
        cache.pages.purge_doc_except_rev(doc_id, None);
        cache.thumbs.purge_doc_except_rev(doc_id, None);
    }

    pub fn get_summary(&self, doc_id: u64) -> Result<DocumentSummary, String> {
        self.docs
            .read()
            .get(&doc_id)
            .map(|s| s.summary(0.0))
            .ok_or_else(|| "سند مورد نظر یافت نشد.".to_string())
    }

    /// Renders a page (or serves from 0.02ms LRU RAM cache) as a 32-bit BGRA BMP image.
    pub fn render_page_bmp(
        self: &Arc<Self>,
        doc_id: u64,
        page_index: usize,
        width_px: u32,
        prewarm_neighbors: bool,
    ) -> Result<Arc<Vec<u8>>, String> {
        let clamped_width = quantize_render_width(width_px);
        let is_thumb = clamped_width <= 320;

        let (revision, pdf_bytes, page_count) = {
            let docs = self.docs.read();
            let s = docs
                .get(&doc_id)
                .ok_or_else(|| "سند مورد نظر بسته شده است.".to_string())?;
            if page_index >= s.pages.len() {
                return Err(format!("صفحه {} وجود ندارد.", page_index + 1));
            }
            (s.revision, Arc::clone(&s.bytes), s.pages.len())
        };

        let key = RenderKey {
            doc_id,
            revision,
            page_index,
            width_px: clamped_width,
        };

        {
            let mut cache = self.cache.lock();
            let hit = if is_thumb {
                cache.thumbs.get(&key)
            } else {
                cache.pages.get(&key)
            };
            if let Some(bmp) = hit {
                if prewarm_neighbors && !is_thumb {
                    self.spawn_neighbor_prewarm(doc_id, revision, page_index, page_count, clamped_width);
                }
                return Ok(bmp);
            }
        }

        let bmp = Arc::new(render_bmp_via_pdfium(&pdf_bytes, page_index, clamped_width)?);

        {
            let mut cache = self.cache.lock();
            if is_thumb {
                cache.thumbs.insert(key, Arc::clone(&bmp), MAX_THUMB_CACHE);
            } else {
                cache.pages.insert(key, Arc::clone(&bmp), MAX_FULL_PAGE_CACHE);
            }
        }

        if prewarm_neighbors && !is_thumb {
            self.spawn_neighbor_prewarm(doc_id, revision, page_index, page_count, clamped_width);
        }

        Ok(bmp)
    }

    fn spawn_neighbor_prewarm(
        self: &Arc<Self>,
        doc_id: u64,
        revision: u64,
        center_page: usize,
        page_count: usize,
        width_px: u32,
    ) {
        let mut neighbors = Vec::with_capacity(3);
        if center_page + 1 < page_count {
            neighbors.push(center_page + 1);
        }
        if center_page > 0 {
            neighbors.push(center_page - 1);
        }
        if center_page + 2 < page_count {
            neighbors.push(center_page + 2);
        }
        if neighbors.is_empty() {
            return;
        }

        // Filter to only uncached neighbors before spawning background task
        {
            let cache = self.cache.lock();
            neighbors.retain(|&p| {
                !cache.pages.map.contains_key(&RenderKey {
                    doc_id,
                    revision,
                    page_index: p,
                    width_px,
                })
            });
        }
        if neighbors.is_empty() {
            return;
        }

        let state = Arc::clone(self);
        rayon::spawn(move || {
            for p in neighbors {
                // Abort prewarm if document revision moved on
                let still_same_rev = state
                    .docs
                    .read()
                    .get(&doc_id)
                    .map(|s| s.revision == revision)
                    .unwrap_or(false);
                if !still_same_rev {
                    break;
                }
                let _ = state.render_page_bmp(doc_id, p, width_px, false);
            }
        });
    }

    fn commit_mutation(
        &self,
        doc_id: u64,
        new_bytes: Vec<u8>,
        t0: Instant,
    ) -> Result<DocumentSummary, String> {
        let new_pages = inspect_pages_meta(&new_bytes)?;
        let mut docs = self.docs.write();
        let session = docs
            .get_mut(&doc_id)
            .ok_or_else(|| "سند مورد نظر یافت نشد.".to_string())?;

        if session.undo_stack.len() >= MAX_UNDO_STEPS {
            session.undo_stack.remove(0);
        }
        session.undo_stack.push(Arc::clone(&session.bytes));
        session.redo_stack.clear();

        session.bytes = Arc::new(new_bytes);
        session.pages = new_pages;
        session.revision += 1;
        session.dirty = true;
        let keep_rev = session.revision;
        let summary = session.summary(t0.elapsed().as_secs_f64() * 1000.0);
        drop(docs);

        let mut cache = self.cache.lock();
        cache.pages.purge_doc_except_rev(doc_id, Some(keep_rev));
        cache.thumbs.purge_doc_except_rev(doc_id, Some(keep_rev));

        Ok(summary)
    }

    pub fn undo(&self, doc_id: u64) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let prev_bytes = {
            let docs = self.docs.read();
            let s = docs
                .get(&doc_id)
                .ok_or_else(|| "سند یافت نشد.".to_string())?;
            s.undo_stack
                .last()
                .cloned()
                .ok_or_else(|| "عملیاتی برای بازگردانی (Undo) وجود ندارد.".to_string())?
        };
        let prev_pages = inspect_pages_meta(&prev_bytes)?;

        let (summary, keep_rev) = {
            let mut docs = self.docs.write();
            let s = docs
                .get_mut(&doc_id)
                .ok_or_else(|| "سند یافت نشد.".to_string())?;
            let Some(popped) = s.undo_stack.pop() else {
                return Err("پشته بازگردانی خالی است.".to_string());
            };
            let current = std::mem::replace(&mut s.bytes, popped);
            s.redo_stack.push(current);
            s.pages = prev_pages;
            s.revision += 1;
            s.dirty = !s.undo_stack.is_empty();
            (s.summary(t0.elapsed().as_secs_f64() * 1000.0), s.revision)
        };

        let mut cache = self.cache.lock();
        cache.pages.purge_doc_except_rev(doc_id, Some(keep_rev));
        cache.thumbs.purge_doc_except_rev(doc_id, Some(keep_rev));
        Ok(summary)
    }

    pub fn redo(&self, doc_id: u64) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let next_bytes = {
            let docs = self.docs.read();
            let s = docs
                .get(&doc_id)
                .ok_or_else(|| "سند یافت نشد.".to_string())?;
            s.redo_stack
                .last()
                .cloned()
                .ok_or_else(|| "عملیاتی برای انجام مجدد (Redo) وجود ندارد.".to_string())?
        };
        let next_pages = inspect_pages_meta(&next_bytes)?;

        let (summary, keep_rev) = {
            let mut docs = self.docs.write();
            let s = docs
                .get_mut(&doc_id)
                .ok_or_else(|| "سند یافت نشد.".to_string())?;
            let Some(popped) = s.redo_stack.pop() else {
                return Err("پشته انجام مجدد خالی است.".to_string());
            };
            let current = std::mem::replace(&mut s.bytes, popped);
            s.undo_stack.push(current);
            s.pages = next_pages;
            s.revision += 1;
            s.dirty = true;
            (s.summary(t0.elapsed().as_secs_f64() * 1000.0), s.revision)
        };

        let mut cache = self.cache.lock();
        cache.pages.purge_doc_except_rev(doc_id, Some(keep_rev));
        cache.thumbs.purge_doc_except_rev(doc_id, Some(keep_rev));
        Ok(summary)
    }

    fn clone_doc_bytes(&self, doc_id: u64) -> Result<Arc<Vec<u8>>, String> {
        self.docs
            .read()
            .get(&doc_id)
            .map(|s| Arc::clone(&s.bytes))
            .ok_or_else(|| "سند یافت نشد.".to_string())
    }

    pub fn add_persian_text(
        &self,
        doc_id: u64,
        placement: PersianTextPlacement,
    ) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let src = self.clone_doc_bytes(doc_id)?;
        let normalized = with_pdfium(|pdfium| normalize_for_lopdf_bytes(pdfium, &src))?;
        let mutated = inject_persian_text_into_pdf(&normalized, &placement)?;
        self.commit_mutation(doc_id, mutated, t0)
    }

    pub fn add_highlight(
        &self,
        doc_id: u64,
        hl: HighlightPlacement,
    ) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let src = self.clone_doc_bytes(doc_id)?;
        let mutated = with_pdfium(|pdfium| add_highlight_to_pdf(pdfium, &src, &hl))?;
        self.commit_mutation(doc_id, mutated, t0)
    }

    pub fn add_signature(
        &self,
        doc_id: u64,
        sig: SignaturePlacement,
    ) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let src = self.clone_doc_bytes(doc_id)?;
        let mutated = with_pdfium(|pdfium| add_signature_to_pdf(pdfium, &src, &sig))?;
        self.commit_mutation(doc_id, mutated, t0)
    }

    pub fn rotate_pages(
        &self,
        doc_id: u64,
        page_indices: Vec<usize>,
        delta_degrees: i32,
    ) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let src = self.clone_doc_bytes(doc_id)?;
        let mutated =
            with_pdfium(|pdfium| rotate_pages_in_pdf(pdfium, &src, &page_indices, delta_degrees))?;
        self.commit_mutation(doc_id, mutated, t0)
    }

    pub fn crop_pages(&self, doc_id: u64, req: CropRequest) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let src = self.clone_doc_bytes(doc_id)?;
        let mutated = with_pdfium(|pdfium| crop_pages_in_pdf(pdfium, &src, &req))?;
        self.commit_mutation(doc_id, mutated, t0)
    }

    pub fn delete_pages(
        &self,
        doc_id: u64,
        page_indices: Vec<usize>,
    ) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let src = self.clone_doc_bytes(doc_id)?;
        let mutated = with_pdfium(|pdfium| delete_pages_from_pdf(pdfium, &src, &page_indices))?;
        self.commit_mutation(doc_id, mutated, t0)
    }

    pub fn reorder_pages(
        &self,
        doc_id: u64,
        new_order: Vec<usize>,
    ) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let src = self.clone_doc_bytes(doc_id)?;
        let mutated = with_pdfium(|pdfium| reorder_pages_in_pdf(pdfium, &src, &new_order))?;
        self.commit_mutation(doc_id, mutated, t0)
    }

    pub fn insert_files_into_doc(
        &self,
        doc_id: u64,
        paths: Vec<PathBuf>,
        insert_at: Option<usize>,
    ) -> Result<DocumentSummary, String> {
        if paths.is_empty() {
            return self.get_summary(doc_id);
        }
        let t0 = Instant::now();
        let mut current = (*self.clone_doc_bytes(doc_id)?).clone();
        let mut pos = insert_at.unwrap_or(usize::MAX);

        for p in paths {
            let ins_bytes = Self::read_pdf_file_bytes(&p)?;
            let added_pages = inspect_pages_meta(&ins_bytes)?.len();
            current = with_pdfium(|pdfium| insert_pdf_into_pdf(pdfium, &current, &ins_bytes, pos))?;
            if pos != usize::MAX {
                pos = pos.saturating_add(added_pages);
            }
        }

        self.commit_mutation(doc_id, current, t0)
    }

    pub fn merge_into_new_tab(&self, specs: Vec<MergeSourceSpec>) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let mut owned_buffers: Vec<(Vec<u8>, Option<String>)> = Vec::with_capacity(specs.len());

        for spec in specs {
            if let Some(id) = spec.doc_id {
                let arc = self.clone_doc_bytes(id)?;
                owned_buffers.push(((*arc).clone(), spec.page_range));
            } else if let Some(fp) = spec.file_path {
                let bytes = Self::read_pdf_file_bytes(Path::new(&fp))?;
                owned_buffers.push((bytes, spec.page_range));
            }
        }

        let refs: Vec<(&[u8], Option<&str>)> = owned_buffers
            .iter()
            .map(|(b, r)| (b.as_slice(), r.as_deref()))
            .collect();

        let merged = with_pdfium(|pdfium| merge_pdf_buffers(pdfium, &refs))?;
        self.register_document("سند_ادغام‌شده.pdf".to_string(), None, merged, true, t0)
    }

    pub fn save_document(
        &self,
        doc_id: u64,
        target_path: Option<PathBuf>,
    ) -> Result<DocumentSummary, String> {
        let t0 = Instant::now();
        let (bytes, existing_path) = {
            let docs = self.docs.read();
            let s = docs
                .get(&doc_id)
                .ok_or_else(|| "سند یافت نشد.".to_string())?;
            (Arc::clone(&s.bytes), s.file_path.clone())
        };

        let dest = target_path
            .or(existing_path)
            .ok_or_else(|| "مسیر ذخیره فایل مشخص نشده است.".to_string())?;

        // Atomic write via sibling temporary file when possible
        let tmp_path = dest.with_extension("pdf.parstmp");
        if std::fs::write(&tmp_path, bytes.as_slice()).is_ok() {
            if std::fs::rename(&tmp_path, &dest).is_err() {
                let _ = std::fs::copy(&tmp_path, &dest)
                    .map_err(|e| format!("خطا در ذخیره فایل {}: {}", dest.display(), e))?;
                let _ = std::fs::remove_file(&tmp_path);
            }
        } else {
            std::fs::write(&dest, bytes.as_slice())
                .map_err(|e| format!("خطا در نوشتن فایل {}: {}", dest.display(), e))?;
        }

        let mut docs = self.docs.write();
        let s = docs
            .get_mut(&doc_id)
            .ok_or_else(|| "سند یافت نشد.".to_string())?;
        if let Some(fname) = dest.file_name() {
            s.title = fname.to_string_lossy().into_owned();
        }
        s.file_path = Some(dest);
        s.dirty = false;
        Ok(s.summary(t0.elapsed().as_secs_f64() * 1000.0))
    }

    /// Extracts clean logical-order UTF-8 Persian text from a single page or all pages.
    pub fn extract_persian_page_text(
        &self,
        doc_id: u64,
        page_index: Option<usize>,
    ) -> Result<String, String> {
        let bytes = self.clone_doc_bytes(doc_id)?;
        with_pdfium(|pdfium| {
            let doc = pdfium
                .load_pdf_from_byte_slice(&bytes, None)
                .map_err(|e| format!("خطا در خواندن متن PDF: {}", e))?;
            let total = doc.pages().len() as usize;

            if let Some(idx) = page_index {
                if idx >= total {
                    return Err("شماره صفحه نامعتبر است.".to_string());
                }
                let page = doc
                    .pages()
                    .get(idx as PdfPageIndex)
                    .map_err(|e| format!("خطا در صفحه: {}", e))?;
                let raw = page.text().map(|t| t.all()).unwrap_or_default();
                Ok(fix_persian_extracted_text(&raw))
            } else {
                let mut combined = String::new();
                for idx in 0..total {
                    if let Ok(page) = doc.pages().get(idx as PdfPageIndex) {
                        if let Ok(t) = page.text() {
                            if !combined.is_empty() {
                                combined.push_str("\n\n─── صفحه ");
                                combined.push_str(&(idx + 1).to_string());
                                combined.push_str(" ───\n\n");
                            }
                            combined.push_str(&fix_persian_extracted_text(&t.all()));
                        }
                    }
                }
                Ok(combined)
            }
        })
    }

    /// Searches across all pages with Persian normalization (ی/ک, digits, ZWNJ, Presentation Forms,
    /// and broken visual-LTR fallback) and returns exact visual highlight rectangles!
    pub fn search_document(&self, doc_id: u64, query: &str) -> Result<SearchResponse, String> {
        let t0 = Instant::now();
        let (norm_q, _) = normalize_for_search_with_map(query.trim());
        if norm_q.is_empty() {
            return Ok(SearchResponse {
                query: query.to_string(),
                total_matches: 0,
                elapsed_ms: 0.0,
                matches: Vec::new(),
            });
        }

        let has_persian_in_q = norm_q.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c));
        let rev_norm_q: String = norm_q.chars().rev().collect();
        let bytes = self.clone_doc_bytes(doc_id)?;

        let matches = with_pdfium(|pdfium| {
            let doc = pdfium
                .load_pdf_from_byte_slice(&bytes, None)
                .map_err(|e| format!("خطا در جستجوی PDF: {}", e))?;
            let total_pages = doc.pages().len() as usize;
            let mut found = Vec::new();

            for page_idx in 0..total_pages {
                let Ok(page) = doc.pages().get(page_idx as PdfPageIndex) else {
                    continue;
                };
                let Ok(text_page) = page.text() else {
                    continue;
                };

                let media_rect = page
                    .boundaries()
                    .media()
                    .map(|b| b.bounds)
                    .unwrap_or_else(|_| PdfRect::new_from_values(0.0, 0.0, 841.89, 595.28));
                let vis_box = page
                    .boundaries()
                    .crop()
                    .map(|b| b.bounds)
                    .unwrap_or(media_rect);
                let rot = page.rotation().unwrap_or(PdfPageRenderRotation::None);

                let chars_coll = text_page.chars();
                let char_len = chars_coll.len();
                if char_len == 0 {
                    continue;
                }

                let mut raw_str = String::with_capacity(char_len * 2);
                let mut char_bounds: Vec<Option<NormalizedRect>> = Vec::with_capacity(char_len);

                for ci in 0..char_len {
                    if let Ok(ch_obj) = chars_coll.get(ci) {
                        let ch = ch_obj.unicode_char().unwrap_or(' ');
                        raw_str.push(ch);
                        let rect_opt = ch_obj
                            .loose_bounds()
                            .or_else(|_| ch_obj.tight_bounds())
                            .ok()
                            .and_then(|r| pdf_rect_to_visual_norm(r, vis_box, rot));
                        char_bounds.push(rect_opt);
                    }
                }

                let (norm_page, norm_to_orig) = normalize_for_search_with_map(&raw_str);
                if norm_page.is_empty() {
                    continue;
                }

                let norm_page_chars: Vec<char> = norm_page.chars().collect();
                let q_chars: Vec<char> = norm_q.chars().collect();
                let mut page_hits = find_char_subslice_ranges(&norm_page_chars, &q_chars);

                // Fallback for visually-reversed legacy Persian PDFs
                if page_hits.is_empty()
                    && has_persian_in_q
                    && rev_norm_q != norm_q
                    && is_visually_reversed_line(&raw_str)
                {
                    let rq_chars: Vec<char> = rev_norm_q.chars().collect();
                    page_hits = find_char_subslice_ranges(&norm_page_chars, &rq_chars);
                }

                if page_hits.is_empty() {
                    continue;
                }

                let clean_snippet_source = fix_persian_extracted_text(&raw_str);
                let snippet_preview: String = clean_snippet_source
                    .split_whitespace()
                    .take(18)
                    .collect::<Vec<_>>()
                    .join(" ");

                for (n_start, n_end) in page_hits {
                    let orig_start = norm_to_orig[n_start];
                    let orig_end = norm_to_orig[n_end.saturating_sub(1)];
                    let lo = orig_start.min(orig_end);
                    let hi = orig_start.max(orig_end);

                    let rects = merge_line_char_rects(&char_bounds[lo..=hi.min(char_bounds.len() - 1)]);
                    found.push(SearchMatch {
                        page_index: page_idx,
                        snippet: snippet_preview.clone(),
                        rects,
                    });
                }
            }

            Ok(found)
        })?;

        Ok(SearchResponse {
            query: query.to_string(),
            total_matches: matches.len(),
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            matches,
        })
    }
}

fn quantize_render_width(width_px: u32) -> u32 {
    if width_px <= 260 {
        220
    } else {
        // Snap to 64px steps so small window resizes reuse cache entries smoothly
        ((width_px.clamp(384, 3200) + 31) / 64) * 64
    }
}

fn inspect_pages_meta(pdf_bytes: &[u8]) -> Result<Vec<PageMeta>, String> {
    with_pdfium(|pdfium| {
        let doc = pdfium
            .load_pdf_from_byte_slice(pdf_bytes, None)
            .map_err(|e| format!("فایل PDF معتبر نیست یا رمزگذاری شده است: {}", e))?;
        let count = doc.pages().len() as usize;
        let mut out = Vec::with_capacity(count);

        for idx in 0..count {
            let page = doc
                .pages()
                .get(idx as PdfPageIndex)
                .map_err(|e| format!("خطا در خواندن صفحه {}: {}", idx + 1, e))?;

            // `page.width()` and `page.height()` in PDFium already reflect `/CropBox` and `/Rotate`!
            let width_pt = page.width().value.max(1.0);
            let height_pt = page.height().value.max(1.0);
            let rotation_deg = match page.rotation().unwrap_or(PdfPageRenderRotation::None) {
                PdfPageRenderRotation::None => 0,
                PdfPageRenderRotation::Degrees90 => 90,
                PdfPageRenderRotation::Degrees180 => 180,
                PdfPageRenderRotation::Degrees270 => 270,
            };

            let is_cropped = match (page.boundaries().media(), page.boundaries().crop()) {
                (Ok(m), Ok(c)) => {
                    (m.bounds.left().value - c.bounds.left().value).abs() > 1.0
                        || (m.bounds.bottom().value - c.bounds.bottom().value).abs() > 1.0
                        || (m.bounds.right().value - c.bounds.right().value).abs() > 1.0
                        || (m.bounds.top().value - c.bounds.top().value).abs() > 1.0
                }
                _ => false,
            };

            out.push(PageMeta {
                index: idx,
                width_pt,
                height_pt,
                rotation_deg,
                is_cropped,
            });
        }
        Ok(out)
    })
}

fn render_bmp_via_pdfium(
    pdf_bytes: &[u8],
    page_index: usize,
    width_px: u32,
) -> Result<Vec<u8>, String> {
    with_pdfium(|pdfium| {
        let doc = pdfium
            .load_pdf_from_byte_slice(pdf_bytes, None)
            .map_err(|e| format!("خطا در باز کردن PDF برای رندر: {}", e))?;
        let page = doc
            .pages()
            .get(page_index as PdfPageIndex)
            .map_err(|e| format!("صفحه {} وجود ندارد: {}", page_index + 1, e))?;

        let config = PdfRenderConfig::new()
            .set_target_width(width_px as i32)
            .set_reverse_byte_order(false)
            .render_form_data(true)
            .render_annotations(true);

        let bitmap = page
            .render_with_config(&config)
            .map_err(|e| format!("خطا در رندر صفحه {}: {}", page_index + 1, e))?;

        let w = bitmap.width() as u32;
        let h = bitmap.height() as u32;
        let raw = bitmap.as_raw_bytes();
        Ok(encode_top_down_bgra_bmp(w, h, &raw))
    })
}

/// Zero-compression 32-bit BGRA BMP encoder (54-byte header + memcpy).
pub fn encode_top_down_bgra_bmp(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let row_bytes = (width as usize) * 4;
    let img_bytes = row_bytes * (height as usize);
    let file_size = 54 + img_bytes;

    let mut out = Vec::with_capacity(file_size);
    // BITMAPFILEHEADER (14 bytes)
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());

    // BITMAPINFOHEADER (40 bytes), negative height => top-down scanlines
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(-(height as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(img_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    let src_stride = if height > 0 {
        bgra.len() / (height as usize)
    } else {
        row_bytes
    };

    if src_stride == row_bytes && bgra.len() >= img_bytes {
        out.extend_from_slice(&bgra[..img_bytes]);
    } else {
        for y in 0..(height as usize) {
            let start = y * src_stride;
            let end = (start + row_bytes).min(bgra.len());
            out.extend_from_slice(&bgra[start..end]);
            if end - start < row_bytes {
                out.resize(out.len() + (row_bytes - (end - start)), 255);
            }
        }
    }
    out
}

fn pdf_rect_to_visual_norm(
    rect: PdfRect,
    vis_box: PdfRect,
    rot: PdfPageRenderRotation,
) -> Option<NormalizedRect> {
    let bx0 = vis_box.left().value;
    let by0 = vis_box.bottom().value;
    let raw_w = (vis_box.right().value - bx0).max(1.0);
    let raw_h = (vis_box.top().value - by0).max(1.0);

    let ux0 = ((rect.left().value - bx0) / raw_w).clamp(0.0, 1.0);
    let ux1 = ((rect.right().value - bx0) / raw_w).clamp(0.0, 1.0);
    let uy0 = ((rect.bottom().value - by0) / raw_h).clamp(0.0, 1.0);
    let uy1 = ((rect.top().value - by0) / raw_h).clamp(0.0, 1.0);

    let (x, y, w, h) = match rot {
        PdfPageRenderRotation::Degrees90 => (uy0, ux0, uy1 - uy0, ux1 - ux0),
        PdfPageRenderRotation::Degrees180 => (1.0 - ux1, uy0, ux1 - ux0, uy1 - uy0),
        PdfPageRenderRotation::Degrees270 => (1.0 - uy1, 1.0 - ux1, uy1 - uy0, ux1 - ux0),
        PdfPageRenderRotation::None => (ux0, 1.0 - uy1, ux1 - ux0, uy1 - uy0),
    };

    if w <= 0.0005 || h <= 0.0005 {
        None
    } else {
        Some(NormalizedRect {
            x,
            y,
            width: w,
            height: h,
        })
    }
}

fn find_char_subslice_ranges(haystack: &[char], needle: &[char]) -> Vec<(usize, usize)> {
    let mut hits = Vec::new();
    if needle.is_empty() || haystack.len() < needle.len() {
        return hits;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            hits.push((i, i + needle.len()));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    hits
}

/// Coalesces per-character bounding boxes on the same visual text line into clean highlight strips.
fn merge_line_char_rects(rects: &[Option<NormalizedRect>]) -> Vec<NormalizedRect> {
    let mut merged: Vec<NormalizedRect> = Vec::new();
    for r in rects.iter().flatten() {
        if let Some(last) = merged.last_mut() {
            let same_line = (last.y - r.y).abs() < (last.height.max(r.height) * 0.65);
            if same_line {
                let x0 = last.x.min(r.x);
                let y0 = last.y.min(r.y);
                let x1 = (last.x + last.width).max(r.x + r.width);
                let y1 = (last.y + last.height).max(r.y + r.height);
                last.x = x0;
                last.y = y0;
                last.width = x1 - x0;
                last.height = y1 - y0;
                continue;
            }
        }
        merged.push(r.clone());
    }
    merged
}
