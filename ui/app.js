(() => {
  "use strict";

  const tauriCore = window.__TAURI__?.core;
  const tauriWin = window.__TAURI__?.window?.getCurrentWindow?.();
  const invoke = tauriCore ? tauriCore.invoke : async () => { throw new Error("Tauri bridge unavailable"); };

  const FA_DIGITS = ["۰", "۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹"];
  const toFa = (val) => String(val).replace(/\d/g, (d) => FA_DIGITS[Number(d)]);
  const toEn = (str) =>
    String(str)
      .replace(/[۰-۹]/g, (c) => String(c.charCodeAt(0) - 0x06f0))
      .replace(/[٠-٩]/g, (c) => String(c.charCodeAt(0) - 0x0660));

  const state = {
    fonts: [],
    tabs: [], // [{ summary, zoom, currentPage, scrollTop, search }]
    activeDocId: null,
    tool: "select", // "select" | "text" | "highlight" | "signature" | "crop"
    highlightColor: "#FACC15",
    signatureDataUrl: null,
    sigInkColor: "#1D4ED8",
    capsuleCollapsed: false,
    smartInvert: false,
    // Active canvas editors
    activeTextEditor: null,
    activeCropState: null, // { pageIndex, x, y, width, height, scope }
    activeSigPlacement: null, // { pageIndex, x, y, width, height }
    // Page Studio modal state
    studioOrder: [], // permutation of original 0-based page indices
    studioSelected: new Set(), // indices in studioOrder
    // Merge modal state
    mergeQueue: [], // [{ label, pageCount, docId?, filePath?, pageRange }]
  };

  // DOM Elements
  const el = {
    tabsContainer: document.getElementById("tabsContainer"),
    btnOpenPdf: document.getElementById("btnOpenPdf"),
    btnSearchToggle: document.getElementById("btnSearchToggle"),
    btnCommandBar: document.getElementById("btnCommandBar"),
    btnUndo: document.getElementById("btnUndo"),
    btnRedo: document.getElementById("btnRedo"),
    btnCopyPersian: document.getElementById("btnCopyPersian"),
    btnSmartInvert: document.getElementById("btnSmartInvert"),
    btnThemeToggle: document.getElementById("btnThemeToggle"),
    btnSavePdf: document.getElementById("btnSavePdf"),
    winMin: document.getElementById("winMin"),
    winMax: document.getElementById("winMax"),
    winClose: document.getElementById("winClose"),

    floatingSearchBar: document.getElementById("floatingSearchBar"),
    searchInput: document.getElementById("searchInput"),
    searchStats: document.getElementById("searchStats"),
    btnSearchPrev: document.getElementById("btnSearchPrev"),
    btnSearchNext: document.getElementById("btnSearchNext"),
    btnSearchClose: document.getElementById("btnSearchClose"),

    welcomeView: document.getElementById("welcomeView"),
    btnWelcomeOpen: document.getElementById("btnWelcomeOpen"),
    btnWelcomeSample: document.getElementById("btnWelcomeSample"),
    btnWelcomeMerge: document.getElementById("btnWelcomeMerge"),

    pdfViewport: document.getElementById("pdfViewport"),
    pagesStage: document.getElementById("pagesStage"),

    pageCapsule: document.getElementById("pageCapsule"),
    capsuleCounter: document.getElementById("capsuleCounter"),
    btnToggleCapsule: document.getElementById("btnToggleCapsule"),
    capsuleList: document.getElementById("capsuleList"),
    btnOpenGridFromCapsule: document.getElementById("btnOpenGridFromCapsule"),
    btnExpandCapsule: document.getElementById("btnExpandCapsule"),
    collapsedPageLabel: document.getElementById("collapsedPageLabel"),

    zoomPill: document.getElementById("zoomPill"),
    btnZoomOut: document.getElementById("btnZoomOut"),
    btnZoomReset: document.getElementById("btnZoomReset"),
    btnZoomIn: document.getElementById("btnZoomIn"),
    perfBadge: document.getElementById("perfBadge"),

    toolSubBar: document.getElementById("toolSubBar"),
    floatingDock: document.getElementById("floatingDock"),
    btnDockRotate: document.getElementById("btnDockRotate"),
    btnDockDeletePage: document.getElementById("btnDockDeletePage"),
    btnDockMerge: document.getElementById("btnDockMerge"),
    btnDockGrid: document.getElementById("btnDockGrid"),

    pageStudioModal: document.getElementById("pageStudioModal"),
    btnCloseStudio: document.getElementById("btnCloseStudio"),
    btnSelectAllPages: document.getElementById("btnSelectAllPages"),
    btnSelectOddPages: document.getElementById("btnSelectOddPages"),
    btnSelectEvenPages: document.getElementById("btnSelectEvenPages"),
    btnClearPageSelection: document.getElementById("btnClearPageSelection"),
    studioSelCount: document.getElementById("studioSelCount"),
    btnStudioInsertPdf: document.getElementById("btnStudioInsertPdf"),
    btnStudioRotateCW: document.getElementById("btnStudioRotateCW"),
    btnStudioRotateCCW: document.getElementById("btnStudioRotateCCW"),
    btnStudioResetCrop: document.getElementById("btnStudioResetCrop"),
    btnStudioDelete: document.getElementById("btnStudioDelete"),
    numCropTop: document.getElementById("numCropTop"),
    numCropBottom: document.getElementById("numCropBottom"),
    numCropRight: document.getElementById("numCropRight"),
    numCropLeft: document.getElementById("numCropLeft"),
    btnStudioApplyMarginCrop: document.getElementById("btnStudioApplyMarginCrop"),
    studioGrid: document.getElementById("studioGrid"),
    studioOrderStatus: document.getElementById("studioOrderStatus"),
    btnStudioApplyOrder: document.getElementById("btnStudioApplyOrder"),

    mergeModal: document.getElementById("mergeModal"),
    btnCloseMerge: document.getElementById("btnCloseMerge"),
    btnAddMergeFiles: document.getElementById("btnAddMergeFiles"),
    btnAddOpenTabsToMerge: document.getElementById("btnAddOpenTabsToMerge"),
    mergeList: document.getElementById("mergeList"),
    btnAppendToCurrent: document.getElementById("btnAppendToCurrent"),
    btnExecuteMerge: document.getElementById("btnExecuteMerge"),

    signatureModal: document.getElementById("signatureModal"),
    btnCloseSig: document.getElementById("btnCloseSig"),
    btnClearSigCanvas: document.getElementById("btnClearSigCanvas"),
    sigPadCanvas: document.getElementById("sigPadCanvas"),
    sigFileInput: document.getElementById("sigFileInput"),
    btnUseSignature: document.getElementById("btnUseSignature"),

    commandModal: document.getElementById("commandModal"),
    cmdInput: document.getElementById("cmdInput"),
    cmdList: document.getElementById("cmdList"),

    toastPill: document.getElementById("toastPill"),
  };

  let pageObserver = null;
  let toastTimer = null;

  function showToast(msg) {
    el.toastPill.textContent = msg;
    el.toastPill.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.toastPill.classList.add("hidden"), 2700);
  }

  function setPerfBadge(ms, label = "رندر") {
    if (typeof ms === "number" && ms > 0) {
      el.perfBadge.textContent = `${label}: ${toFa(ms.toFixed(1))} م‌ث`;
    } else {
      el.perfBadge.textContent = label;
    }
  }

  function getActiveTab() {
    return state.tabs.find((t) => t.summary.doc_id === state.activeDocId) || null;
  }

  function pageRenderUrl(docId, rev, pageIdx, widthPx, prewarm = false) {
    return `http://pdfrender.localhost/render?doc=${docId}&rev=${rev}&page=${pageIdx}&w=${Math.round(widthPx)}&pre=${prewarm ? 1 : 0}`;
  }

  // ─── Tab & Document Lifecycle ───
  function upsertTabFromSummary(summary, makeActive = true) {
    let tab = state.tabs.find((t) => t.summary.doc_id === summary.doc_id);
    if (!tab) {
      tab = {
        summary,
        zoom: 1.0,
        currentPage: 0,
        scrollTop: 0,
        search: { query: "", matches: [], activeIdx: -1 },
      };
      state.tabs.push(tab);
    } else {
      tab.summary = summary;
      if (tab.currentPage >= summary.page_count) {
        tab.currentPage = Math.max(0, summary.page_count - 1);
      }
    }

    if (makeActive) {
      const prev = getActiveTab();
      if (prev && prev.summary.doc_id !== summary.doc_id) {
        prev.scrollTop = el.pdfViewport.scrollTop;
      }
      state.activeDocId = summary.doc_id;
    }

    setPerfBadge(summary.load_ms, "عملیات");
    renderAllChrome();
    if (makeActive) {
      rebuildDocumentStage(true);
    }
  }

  async function closeTab(docId, ev) {
    if (ev) ev.stopPropagation();
    const idx = state.tabs.findIndex((t) => t.summary.doc_id === docId);
    if (idx === -1) return;
    try {
      await invoke("close_tab", { docId });
    } catch (_) {}

    state.tabs.splice(idx, 1);
    if (state.activeDocId === docId) {
      const next = state.tabs[idx] || state.tabs[idx - 1] || null;
      state.activeDocId = next ? next.summary.doc_id : null;
    }
    state.activeTextEditor = null;
    state.activeCropState = null;
    state.activeSigPlacement = null;
    renderAllChrome();
    rebuildDocumentStage(false);
  }

  function switchTab(docId) {
    if (state.activeDocId === docId) return;
    const prev = getActiveTab();
    if (prev) prev.scrollTop = el.pdfViewport.scrollTop;
    state.activeDocId = docId;
    state.activeTextEditor = null;
    state.activeCropState = null;
    state.activeSigPlacement = null;
    renderAllChrome();
    rebuildDocumentStage(false);
    const cur = getActiveTab();
    if (cur) {
      requestAnimationFrame(() => {
        el.pdfViewport.scrollTop = cur.scrollTop || 0;
      });
    }
  }

  function renderAllChrome() {
    // Tabs
    el.tabsContainer.innerHTML = "";
    let activeTabEl = null;
    for (const t of state.tabs) {
      const s = t.summary;
      const isActive = s.doc_id === state.activeDocId;
      const btn = document.createElement("div");
      btn.className = `tab-pill ${isActive ? "active" : ""}`;
      btn.title = s.title;
      btn.onclick = () => switchTab(s.doc_id);
      btn.onauxclick = (e) => {
        if (e.button === 1) closeTab(s.doc_id, e);
      };
      if (isActive) activeTabEl = btn;

      if (s.dirty) {
        const dot = document.createElement("span");
        dot.className = "tab-dirty";
        dot.title = "تغییرات ذخیره نشده";
        btn.appendChild(dot);
      }

      const title = document.createElement("span");
      title.className = "tab-title";
      title.textContent = s.title;
      btn.appendChild(title);

      const closeBtn = document.createElement("button");
      closeBtn.className = "tab-close";
      closeBtn.textContent = "×";
      closeBtn.title = "بستن تب";
      closeBtn.onclick = (e) => closeTab(s.doc_id, e);
      btn.appendChild(closeBtn);

      el.tabsContainer.appendChild(btn);
    }

    if (activeTabEl) {
      requestAnimationFrame(() => {
        activeTabEl.scrollIntoView({ block: "nearest", inline: "nearest" });
      });
    }

    const active = getActiveTab();
    const hasDoc = Boolean(active);

    el.welcomeView.classList.toggle("hidden", hasDoc);
    el.pdfViewport.classList.toggle("hidden", !hasDoc);
    el.floatingDock.classList.toggle("hidden", !hasDoc);
    el.zoomPill.classList.toggle("hidden", !hasDoc);
    el.btnSearchToggle.disabled = !hasDoc;

    if (!hasDoc) {
      el.floatingSearchBar.classList.add("hidden");
      el.btnSearchToggle.classList.remove("active");
      el.pageCapsule.classList.add("hidden");
      el.btnExpandCapsule.classList.add("hidden");
      el.toolSubBar.classList.add("hidden");
      el.btnUndo.disabled = true;
      el.btnRedo.disabled = true;
      el.btnSavePdf.disabled = true;
      return;
    }

    el.pageCapsule.classList.toggle("hidden", state.capsuleCollapsed);
    el.btnExpandCapsule.classList.toggle("hidden", !state.capsuleCollapsed);

    const s = active.summary;
    el.btnUndo.disabled = !s.can_undo;
    el.btnRedo.disabled = !s.can_redo;
    el.btnSavePdf.disabled = false;
    el.btnSavePdf.querySelector("span").textContent = s.dirty ? "ذخیره •" : "ذخیره";
    el.btnZoomReset.textContent = `${toFa(Math.round(active.zoom * 100))}٪`;

    updatePageIndicators();
    renderToolSubBar();
  }

  function updatePageIndicators() {
    const active = getActiveTab();
    if (!active) return;
    const label = `${toFa(active.currentPage + 1)} / ${toFa(active.summary.page_count)}`;
    el.capsuleCounter.textContent = label;
    el.collapsedPageLabel.textContent = label;

    document.querySelectorAll(".page-card").forEach((card) => {
      const idx = Number(card.dataset.pageIndex);
      card.classList.toggle("active-page", idx === active.currentPage);
    });
    el.capsuleList.querySelectorAll(".thumb-item").forEach((item) => {
      const idx = Number(item.dataset.pageIndex);
      const isAct = idx === active.currentPage;
      item.classList.toggle("active", isAct);
    });
  }

  // ─── High-FPS Virtualized PDF Stage & Right Thumbnail Capsule ───
  function rebuildDocumentStage(preserveScroll = true) {
    const active = getActiveTab();
    const prevScroll = el.pdfViewport.scrollTop;
    if (pageObserver) {
      pageObserver.disconnect();
      pageObserver = null;
    }

    el.pagesStage.innerHTML = "";
    el.capsuleList.innerHTML = "";
    if (!active) return;

    const s = active.summary;
    const dpr = Math.min(window.devicePixelRatio || 1, 2.25);
    const baseCssWidth = 760 * active.zoom;

    pageObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const card = entry.target;
          const img = card.querySelector(".page-img");
          if (img && !img.dataset.loaded) {
            img.src = img.dataset.src;
            img.dataset.loaded = "1";
          }
        }
      },
      { root: el.pdfViewport, rootMargin: "950px 0px" }
    );

    for (const p of s.pages) {
      const aspect = p.height_pt / Math.max(1, p.width_pt);
      const landscapeBoost = p.width_pt > p.height_pt ? 1.22 : 1.0;
      const cssW = Math.round(baseCssWidth * landscapeBoost);
      const cssH = Math.round(cssW * aspect);
      const renderW = Math.round(cssW * dpr);

      const card = document.createElement("div");
      card.className = `page-card ${p.index === active.currentPage ? "active-page" : ""}`;
      card.dataset.pageIndex = String(p.index);
      card.style.width = `${cssW}px`;
      card.style.height = `${cssH}px`;

      const img = document.createElement("img");
      img.className = "page-img";
      img.alt = `صفحه ${p.index + 1}`;
      img.dataset.src = pageRenderUrl(s.doc_id, s.revision, p.index, renderW, true);
      if (Math.abs(p.index - active.currentPage) <= 1) {
        img.src = img.dataset.src;
        img.dataset.loaded = "1";
      }
      card.appendChild(img);

      const overlay = document.createElement("div");
      overlay.className = "page-overlay";
      attachOverlayInteractions(overlay, p.index);
      card.appendChild(overlay);

      const numTag = document.createElement("span");
      numTag.className = "page-number-tag";
      numTag.textContent = `صفحه ${toFa(p.index + 1)}${p.is_cropped ? " • برش‌خورده" : ""}`;
      card.appendChild(numTag);

      el.pagesStage.appendChild(card);
      pageObserver.observe(card);

      // Right-hand Floating Capsule Mini-Thumbnail (supports drag-and-drop reorder!)
      const thumb = document.createElement("div");
      thumb.className = `thumb-item ${p.index === active.currentPage ? "active" : ""}`;
      thumb.dataset.pageIndex = String(p.index);
      thumb.draggable = true;

      const tImg = document.createElement("img");
      tImg.loading = "lazy";
      tImg.src = pageRenderUrl(s.doc_id, s.revision, p.index, 220, false);
      thumb.appendChild(tImg);

      const tLbl = document.createElement("span");
      tLbl.className = "thumb-label";
      tLbl.textContent = toFa(p.index + 1);
      thumb.appendChild(tLbl);

      thumb.onclick = () => scrollToPage(p.index);
      attachCapsuleThumbDrag(thumb, p.index);
      el.capsuleList.appendChild(thumb);
    }

    renderSearchHighlightsOnStage();
    if (state.tool === "crop") {
      ensureCropOverlayOnActivePage();
    } else if (state.activeSigPlacement) {
      mountSignaturePlacementBox();
    }

    if (preserveScroll) {
      el.pdfViewport.scrollTop = prevScroll;
    }
  }

  function attachCapsuleThumbDrag(thumbEl, fromIdx) {
    thumbEl.addEventListener("dragstart", (e) => {
      e.dataTransfer.setData("text/plain", String(fromIdx));
      e.dataTransfer.effectAllowed = "move";
    });
    thumbEl.addEventListener("dragover", (e) => {
      e.preventDefault();
      thumbEl.classList.add("drag-over");
    });
    thumbEl.addEventListener("dragleave", () => thumbEl.classList.remove("drag-over"));
    thumbEl.addEventListener("drop", async (e) => {
      e.preventDefault();
      thumbEl.classList.remove("drag-over");
      const active = getActiveTab();
      if (!active) return;
      const srcIdx = Number(e.dataTransfer.getData("text/plain"));
      if (Number.isNaN(srcIdx) || srcIdx === fromIdx) return;

      const order = active.summary.pages.map((p) => p.index);
      const [moved] = order.splice(srcIdx, 1);
      order.splice(fromIdx, 0, moved);
      try {
        const updated = await invoke("reorder_doc_pages", {
          docId: active.summary.doc_id,
          newOrder: order,
        });
        active.currentPage = fromIdx;
        upsertTabFromSummary(updated, true);
        showToast(`صفحه ${toFa(srcIdx + 1)} به جایگاه ${toFa(fromIdx + 1)} منتقل شد.`);
      } catch (err) {
        showToast(String(err));
      }
    });
  }

  function scrollToPage(pageIndex) {
    const active = getActiveTab();
    if (!active) return;
    const clamped = Math.max(0, Math.min(active.summary.page_count - 1, pageIndex));
    active.currentPage = clamped;
    const card = el.pagesStage.querySelector(`.page-card[data-page-index="${clamped}"]`);
    if (card) {
      card.scrollIntoView({ behavior: "smooth", block: "start" });
    }
    updatePageIndicators();
  }

  // Track active page while scrolling
  el.pdfViewport.addEventListener("scroll", () => {
    const active = getActiveTab();
    if (!active) return;
    const vpRect = el.pdfViewport.getBoundingClientRect();
    const midY = vpRect.top + vpRect.height * 0.36;
    let bestIdx = active.currentPage;
    let bestDist = Infinity;

    el.pagesStage.querySelectorAll(".page-card").forEach((card) => {
      const r = card.getBoundingClientRect();
      const dist = Math.abs((r.top + r.bottom) * 0.5 - midY);
      if (dist < bestDist) {
        bestDist = dist;
        bestIdx = Number(card.dataset.pageIndex);
      }
    });

    if (bestIdx !== active.currentPage) {
      active.currentPage = bestIdx;
      updatePageIndicators();
      if (state.tool === "crop" && !state.activeCropState) {
        ensureCropOverlayOnActivePage();
      }
    }
  });

  // Ctrl + Mouse Wheel smooth zoom
  el.pdfViewport.addEventListener(
    "wheel",
    (e) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      setZoomDelta(e.deltaY < 0 ? 0.15 : -0.15);
    },
    { passive: false }
  );

  function setZoomDelta(delta, exact = null) {
    const active = getActiveTab();
    if (!active) return;
    const next = exact !== null ? exact : Math.min(2.8, Math.max(0.5, active.zoom + delta));
    if (Math.abs(next - active.zoom) < 0.01) return;
    active.zoom = Number(next.toFixed(2));
    el.btnZoomReset.textContent = `${toFa(Math.round(active.zoom * 100))}٪`;
    rebuildDocumentStage(true);
  }

  // ─── Tool Switching & Sub-Toolbar ───
  function setTool(toolName) {
    state.tool = toolName;
    document.body.dataset.tool = toolName;
    el.floatingDock.querySelectorAll(".dock-btn[data-tool]").forEach((b) => {
      b.classList.toggle("active", b.dataset.tool === toolName);
    });

    clearTemporaryCanvasWidgets();

    if (toolName === "signature" && !state.signatureDataUrl) {
      openSignatureModal();
    } else if (toolName === "crop") {
      ensureCropOverlayOnActivePage();
    }

    renderToolSubBar();
  }

  function clearTemporaryCanvasWidgets() {
    el.pagesStage.querySelectorAll(".rtl-text-editor-wrap, .crop-overlay-mask, .sig-place-box").forEach((n) => n.remove());
    state.activeTextEditor = null;
    state.activeCropState = null;
    state.activeSigPlacement = null;
  }

  function renderToolSubBar() {
    const active = getActiveTab();
    if (!active) {
      el.toolSubBar.classList.add("hidden");
      return;
    }

    if (state.tool === "highlight") {
      el.toolSubBar.classList.remove("hidden");
      const colors = [
        { hex: "#FACC15", name: "زرد" },
        { hex: "#4ADE80", name: "سبز" },
        { hex: "#38BDF8", name: "آبی" },
        { hex: "#F472B6", name: "صورتی" },
        { hex: "#FB923C", name: "نارنجی" },
      ];
      el.toolSubBar.innerHTML = `<span style="font-size:11.5px;color:var(--muted)">رنگ هایلایت (روی متن بکشید):</span>`;
      for (const c of colors) {
        const dot = document.createElement("button");
        dot.className = `color-dot ${state.highlightColor === c.hex ? "active" : ""}`;
        dot.style.background = c.hex;
        dot.title = c.name;
        dot.onclick = () => {
          state.highlightColor = c.hex;
          renderToolSubBar();
        };
        el.toolSubBar.appendChild(dot);
      }
      return;
    }

    if (state.tool === "signature") {
      el.toolSubBar.classList.remove("hidden");
      el.toolSubBar.innerHTML = `
        <span style="font-size:11.5px;color:var(--muted)">روی محل دلخواه صفحه کلیک کنید تا امضا/مهر قرار گیرد</span>
        <button id="btnChangeSig" class="chip-btn accent-chip">طراحی امضا / مهر جدید</button>
      `;
      document.getElementById("btnChangeSig").onclick = () => openSignatureModal();
      return;
    }

    if (state.tool === "text") {
      el.toolSubBar.classList.remove("hidden");
      el.toolSubBar.innerHTML = `
        <span style="font-size:11.5px;color:var(--muted)">روی هر نقطه از صفحه کلیک کنید تا کادر متن فارسی باز شود (Ctrl+Enter برای ثبت)</span>
      `;
      return;
    }

    el.toolSubBar.classList.add("hidden");
  }

  // ─── Interactive Page Overlay Handlers (Persian Text, Highlight, Signature, Crop) ───
  function attachOverlayInteractions(overlay, pageIndex) {
    overlay.addEventListener("mousedown", (e) => {
      if (e.target !== overlay) return;
      const rect = overlay.getBoundingClientRect();
      const nx = Math.max(0, Math.min(0.96, (e.clientX - rect.left) / rect.width));
      const ny = Math.max(0, Math.min(0.96, (e.clientY - rect.top) / rect.height));

      if (state.tool === "text") {
        e.preventDefault();
        spawnPersianTextEditor(overlay, pageIndex, nx, ny);
      } else if (state.tool === "highlight") {
        e.preventDefault();
        startHighlightDrag(overlay, pageIndex, rect, nx, ny);
      } else if (state.tool === "signature") {
        e.preventDefault();
        if (!state.signatureDataUrl) {
          openSignatureModal();
          return;
        }
        state.activeSigPlacement = {
          pageIndex,
          x: Math.min(0.74, nx),
          y: Math.min(0.86, ny),
          width: 0.24,
          height: 0.1,
        };
        mountSignaturePlacementBox();
      } else if (state.tool === "crop") {
        const active = getActiveTab();
        if (active && active.currentPage !== pageIndex) {
          active.currentPage = pageIndex;
          updatePageIndicators();
          ensureCropOverlayOnActivePage();
        }
      }
    });
  }

  // 1) Floating Contextual Persian RTL Text Editor (Design 2)
  function spawnPersianTextEditor(overlay, pageIndex, nx, ny) {
    el.pagesStage.querySelectorAll(".rtl-text-editor-wrap").forEach((n) => n.remove());

    const defaultW = Math.min(0.55, 0.96 - nx);
    const wrap = document.createElement("div");
    wrap.className = "rtl-text-editor-wrap";
    wrap.style.left = `${(nx * 100).toFixed(2)}%`;
    wrap.style.top = `${(ny * 100).toFixed(2)}%`;
    wrap.style.width = `${(Math.max(0.28, defaultW) * 100).toFixed(2)}%`;

    const fontOpts = state.fonts
      .map((f) => `<option value="${f.id}">${f.label}</option>`)
      .join("");

    const bar = document.createElement("div");
    bar.className = "rtl-popover-bar";
    bar.innerHTML = `
      <select class="rt-font" title="فونت فارسی سیستم">${fontOpts}</select>
      <input class="rt-size" type="number" min="8" max="96" value="15" title="اندازه قلم">
      <input class="rt-color" type="color" value="#0f172a" title="رنگ متن">
      <select class="rt-bg" title="رنگ پس‌زمینه کادر">
        <option value="transparent">پس‌زمینه شفاف</option>
        <option value="#FFFFFF">کادر سفید</option>
        <option value="#FEF9C3">یادداشت زرد</option>
        <option value="#E0F2FE">کادر آبی</option>
      </select>
      <button type="button" class="chip-btn rt-zwnj" title="درج نیم‌فاصله (Shift+Space)">نیم‌فاصله</button>
      <button type="button" class="chip-btn rt-dir" data-rtl="1" title="جهت نوشتار">راست‌چین</button>
      <button type="button" class="chip-btn accent-chip rt-commit">ثبت ✓</button>
      <button type="button" class="mini-icon-btn rt-cancel" title="لغو">✕</button>
    `;

    const ta = document.createElement("textarea");
    ta.className = "rtl-textarea";
    ta.dir = "rtl";
    ta.placeholder = "متن فارسی را اینجا بنویسید... (Shift+Space = نیم‌فاصله، Ctrl+Enter = ثبت)";

    wrap.appendChild(bar);
    wrap.appendChild(ta);
    overlay.appendChild(wrap);
    setTimeout(() => ta.focus(), 10);

    const dirBtn = bar.querySelector(".rt-dir");
    dirBtn.onclick = () => {
      const nextRtl = dirBtn.dataset.rtl !== "1";
      dirBtn.dataset.rtl = nextRtl ? "1" : "0";
      dirBtn.textContent = nextRtl ? "راست‌چین" : "چپ‌چین";
      ta.dir = nextRtl ? "rtl" : "ltr";
      ta.focus();
    };

    const insertZwnj = () => {
      const s = ta.selectionStart;
      const e = ta.selectionEnd;
      ta.value = ta.value.slice(0, s) + "\u200C" + ta.value.slice(e);
      ta.selectionStart = ta.selectionEnd = s + 1;
      ta.focus();
    };
    bar.querySelector(".rt-zwnj").onclick = insertZwnj;

    ta.addEventListener("keydown", (ev) => {
      if ((ev.shiftKey && ev.code === "Space") || (ev.ctrlKey && ev.shiftKey && ev.key === "2")) {
        ev.preventDefault();
        insertZwnj();
      } else if (ev.ctrlKey && ev.key === "Enter") {
        ev.preventDefault();
        commitText();
      } else if (ev.key === "Escape") {
        wrap.remove();
      }
    });

    bar.querySelector(".rt-cancel").onclick = () => wrap.remove();

    const commitText = async () => {
      const text = ta.value;
      if (!text.trim()) {
        wrap.remove();
        return;
      }
      const active = getActiveTab();
      if (!active) return;

      const ovRect = overlay.getBoundingClientRect();
      const taRect = ta.getBoundingClientRect();
      const finalX = Math.max(0, (taRect.left - ovRect.left) / ovRect.width);
      const finalY = Math.max(0, (taRect.top - ovRect.top) / ovRect.height);
      const finalW = Math.min(1 - finalX, taRect.width / ovRect.width);
      const isRtl = dirBtn.dataset.rtl === "1";
      const bgVal = bar.querySelector(".rt-bg").value;

      try {
        const updated = await invoke("place_persian_text", {
          docId: active.summary.doc_id,
          placement: {
            page_index: pageIndex,
            x: finalX,
            y: finalY,
            width: finalW,
            font_id: bar.querySelector(".rt-font").value || null,
            font_size: Number(bar.querySelector(".rt-size").value) || 15,
            color_hex: bar.querySelector(".rt-color").value,
            bg_hex: bgVal === "transparent" ? null : bgVal,
            align: isRtl ? "right" : "left",
            rtl: isRtl,
            text,
          },
        });
        wrap.remove();
        upsertTabFromSummary(updated, true);
        showToast("متن فارسی با شکل‌دهی برداری HarfBuzz روی صفحه ثبت شد.");
      } catch (err) {
        showToast(String(err));
      }
    };

    bar.querySelector(".rt-commit").onclick = commitText;
  }

  // 2) Drag-to-Highlight (Multiply vector highlight)
  function startHighlightDrag(overlay, pageIndex, ovRect, startX, startY) {
    const preview = document.createElement("div");
    preview.className = "drag-rect-preview";
    preview.style.background = `${state.highlightColor}66`;
    preview.style.borderColor = state.highlightColor;
    overlay.appendChild(preview);

    let curBox = { x: startX, y: startY, w: 0, h: 0 };

    const onMove = (ev) => {
      const mx = Math.max(0, Math.min(1, (ev.clientX - ovRect.left) / ovRect.width));
      const my = Math.max(0, Math.min(1, (ev.clientY - ovRect.top) / ovRect.height));
      curBox = {
        x: Math.min(startX, mx),
        y: Math.min(startY, my),
        w: Math.abs(mx - startX),
        h: Math.abs(my - startY),
      };
      preview.style.left = `${curBox.x * 100}%`;
      preview.style.top = `${curBox.y * 100}%`;
      preview.style.width = `${curBox.w * 100}%`;
      preview.style.height = `${curBox.h * 100}%`;
    };

    const onUp = async () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      preview.remove();
      if (curBox.w < 0.01 || curBox.h < 0.006) return;
      const active = getActiveTab();
      if (!active) return;

      try {
        const updated = await invoke("place_highlight", {
          docId: active.summary.doc_id,
          highlight: {
            page_index: pageIndex,
            x: curBox.x,
            y: curBox.y,
            width: curBox.w,
            height: curBox.h,
            color_hex: state.highlightColor,
            opacity: 0.38,
          },
        });
        upsertTabFromSummary(updated, true);
      } catch (err) {
        showToast(String(err));
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  // 3) Interactive Signature & Stamp Placement Box
  function mountSignaturePlacementBox() {
    el.pagesStage.querySelectorAll(".sig-place-box").forEach((n) => n.remove());
    const sp = state.activeSigPlacement;
    if (!sp || !state.signatureDataUrl) return;

    const card = el.pagesStage.querySelector(`.page-card[data-page-index="${sp.pageIndex}"]`);
    if (!card) return;
    const overlay = card.querySelector(".page-overlay");

    const box = document.createElement("div");
    box.className = "sig-place-box";
    const syncStyle = () => {
      box.style.left = `${sp.x * 100}%`;
      box.style.top = `${sp.y * 100}%`;
      box.style.width = `${sp.width * 100}%`;
      box.style.height = `${sp.height * 100}%`;
    };
    syncStyle();

    const img = document.createElement("img");
    img.src = state.signatureDataUrl;
    box.appendChild(img);

    const handleSe = document.createElement("div");
    handleSe.className = "crop-handle se";
    box.appendChild(handleSe);

    const pill = document.createElement("div");
    pill.className = "crop-action-pill";
    pill.innerHTML = `
      <button type="button" class="chip-btn accent-chip sig-apply">ثبت امضا ✓</button>
      <button type="button" class="mini-icon-btn sig-cancel">✕</button>
    `;
    box.appendChild(pill);
    overlay.appendChild(box);

    makeNormalizedBoxInteractive(box, overlay, sp, syncStyle);

    pill.querySelector(".sig-cancel").onclick = (e) => {
      e.stopPropagation();
      state.activeSigPlacement = null;
      box.remove();
    };

    pill.querySelector(".sig-apply").onclick = async (e) => {
      e.stopPropagation();
      const active = getActiveTab();
      if (!active) return;
      try {
        const updated = await invoke("place_signature", {
          docId: active.summary.doc_id,
          signature: {
            page_index: sp.pageIndex,
            x: sp.x,
            y: sp.y,
            width: sp.width,
            height: sp.height,
            png_base64: state.signatureDataUrl,
          },
        });
        state.activeSigPlacement = null;
        box.remove();
        upsertTabFromSummary(updated, true);
        showToast("امضا / مهر شفاف با موفقیت روی صفحه درج شد.");
      } catch (err) {
        showToast(String(err));
      }
    };
  }

  // 4) Interactive Visual Crop Overlay (Phase 3)
  function ensureCropOverlayOnActivePage() {
    el.pagesStage.querySelectorAll(".crop-overlay-mask").forEach((n) => n.remove());
    const active = getActiveTab();
    if (!active || state.tool !== "crop") return;

    if (!state.activeCropState || state.activeCropState.pageIndex !== active.currentPage) {
      state.activeCropState = {
        pageIndex: active.currentPage,
        x: 0.08,
        y: 0.08,
        width: 0.84,
        height: 0.84,
        scope: "selected",
      };
    }

    const cs = state.activeCropState;
    const card = el.pagesStage.querySelector(`.page-card[data-page-index="${cs.pageIndex}"]`);
    if (!card) return;
    const overlay = card.querySelector(".page-overlay");

    const mask = document.createElement("div");
    mask.className = "crop-overlay-mask";
    const syncStyle = () => {
      mask.style.left = `${cs.x * 100}%`;
      mask.style.top = `${cs.y * 100}%`;
      mask.style.width = `${cs.width * 100}%`;
      mask.style.height = `${cs.height * 100}%`;
    };
    syncStyle();

    for (const dir of ["nw", "ne", "sw", "se"]) {
      const h = document.createElement("div");
      h.className = `crop-handle ${dir}`;
      h.dataset.handle = dir;
      mask.appendChild(h);
    }

    const pill = document.createElement("div");
    pill.className = "crop-action-pill";
    pill.innerHTML = `
      <select class="crop-scope">
        <option value="selected">همین صفحه (${toFa(cs.pageIndex + 1)})</option>
        <option value="all">همه صفحات</option>
        <option value="odd">صفحات فرد</option>
        <option value="even">صفحات زوج</option>
      </select>
      <button type="button" class="chip-btn accent-chip crop-apply">اعمال برش ✓</button>
      <button type="button" class="chip-btn crop-reset" title="بازگرداندن به کادر اصلی">بازنشانی</button>
      <button type="button" class="mini-icon-btn crop-cancel">✕</button>
    `;
    mask.appendChild(pill);
    overlay.appendChild(mask);

    makeNormalizedBoxInteractive(mask, overlay, cs, syncStyle);

    const scopeSel = pill.querySelector(".crop-scope");
    scopeSel.value = cs.scope;
    scopeSel.onchange = () => { cs.scope = scopeSel.value; };
    scopeSel.onmousedown = (e) => e.stopPropagation();

    pill.querySelector(".crop-cancel").onclick = (e) => {
      e.stopPropagation();
      setTool("select");
    };

    pill.querySelector(".crop-reset").onclick = async (e) => {
      e.stopPropagation();
      await runCropRequest({
        page_indices: [cs.pageIndex],
        scope: scopeSel.value,
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        reset: true,
      });
    };

    pill.querySelector(".crop-apply").onclick = async (e) => {
      e.stopPropagation();
      await runCropRequest({
        page_indices: [cs.pageIndex],
        scope: scopeSel.value,
        x: cs.x,
        y: cs.y,
        width: cs.width,
        height: cs.height,
        reset: false,
      });
    };
  }

  async function runCropRequest(request) {
    const active = getActiveTab();
    if (!active) return;
    try {
      const updated = await invoke("crop_doc_pages", {
        docId: active.summary.doc_id,
        request,
      });
      state.activeCropState = null;
      setTool("select");
      upsertTabFromSummary(updated, true);
      showToast(request.reset ? "کادر برش بازنشانی شد." : "برش صفحات با موفقیت اعمال شد.");
    } catch (err) {
      showToast(String(err));
    }
  }

  function makeNormalizedBoxInteractive(boxEl, overlayEl, model, onUpdate) {
    boxEl.addEventListener("mousedown", (e) => {
      if (e.target.closest(".crop-action-pill")) return;
      e.stopPropagation();
      e.preventDefault();

      const ovRect = overlayEl.getBoundingClientRect();
      const handle = e.target.classList.contains("crop-handle")
        ? e.target.dataset.handle || "se"
        : "move";

      const startMouseX = e.clientX;
      const startMouseY = e.clientY;
      const init = { x: model.x, y: model.y, w: model.width, h: model.height };

      const onMove = (ev) => {
        const dx = (ev.clientX - startMouseX) / ovRect.width;
        const dy = (ev.clientY - startMouseY) / ovRect.height;

        if (handle === "move") {
          model.x = Math.max(0, Math.min(1 - init.w, init.x + dx));
          model.y = Math.max(0, Math.min(1 - init.h, init.y + dy));
        } else {
          let x0 = init.x;
          let y0 = init.y;
          let x1 = init.x + init.w;
          let y1 = init.y + init.h;
          if (handle.includes("w")) x0 = Math.max(0, Math.min(x1 - 0.04, init.x + dx));
          if (handle.includes("e")) x1 = Math.min(1, Math.max(x0 + 0.04, init.x + init.w + dx));
          if (handle.includes("n")) y0 = Math.max(0, Math.min(y1 - 0.04, init.y + dy));
          if (handle.includes("s")) y1 = Math.min(1, Math.max(y0 + 0.04, init.y + init.h + dy));
          model.x = x0;
          model.y = y0;
          model.width = x1 - x0;
          model.height = y1 - y0;
        }
        onUpdate();
      };

      const onUp = () => {
        window.removeEventListener("mousemove", onMove);
        window.removeEventListener("mouseup", onUp);
      };

      window.addEventListener("mousemove", onMove);
      window.addEventListener("mouseup", onUp);
    });
  }

  // ─── Signature Pad & Official Persian Stamp Studio ───
  function initSignatureCanvas() {
    const canvas = el.sigPadCanvas;
    const ctx = canvas.getContext("2d");
    let drawing = false;
    let lastPt = null;

    const getPt = (e) => {
      const r = canvas.getBoundingClientRect();
      return {
        x: ((e.clientX - r.left) / r.width) * canvas.width,
        y: ((e.clientY - r.top) / r.height) * canvas.height,
      };
    };

    canvas.addEventListener("mousedown", (e) => {
      drawing = true;
      lastPt = getPt(e);
    });

    window.addEventListener("mousemove", (e) => {
      if (!drawing) return;
      const pt = getPt(e);
      ctx.strokeStyle = state.sigInkColor;
      ctx.lineWidth = 3.2;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.beginPath();
      ctx.moveTo(lastPt.x, lastPt.y);
      ctx.lineTo(pt.x, pt.y);
      ctx.stroke();
      lastPt = pt;
    });

    window.addEventListener("mouseup", () => {
      drawing = false;
    });

    el.btnClearSigCanvas.onclick = () => {
      ctx.clearRect(0, 0, canvas.width, canvas.height);
    };

    el.signatureModal.querySelectorAll(".sig-colors .color-dot").forEach((dot) => {
      dot.onclick = () => {
        state.sigInkColor = dot.dataset.ink;
        el.signatureModal
          .querySelectorAll(".sig-colors .color-dot")
          .forEach((d) => d.classList.toggle("active", d === dot));
      };
    });

    // Official Persian Office Stamp Generator with live Solar Hijri (Jalali) Date!
    el.signatureModal.querySelectorAll(".stamp-preset").forEach((btn) => {
      btn.onclick = () => {
        const title = btn.dataset.stamp;
        ctx.clearRect(0, 0, canvas.width, canvas.height);
        const cx = canvas.width / 2;
        const cy = canvas.height / 2;
        const w = 320;
        const h = 124;

        ctx.save();
        ctx.translate(cx, cy);
        ctx.rotate(-0.04);

        ctx.strokeStyle = state.sigInkColor;
        ctx.fillStyle = state.sigInkColor;
        ctx.lineWidth = 4;
        ctx.strokeRect(-w / 2, -h / 2, w, h);
        ctx.lineWidth = 1.5;
        ctx.strokeRect(-w / 2 + 7, -h / 2 + 7, w - 14, h - 14);

        ctx.font = 'bold 34px "Tahoma", "Segoe UI", sans-serif';
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(title, 0, -12);

        let jalaliDate = "";
        try {
          jalaliDate = new Intl.DateTimeFormat("fa-IR").format(new Date());
        } catch (_) {
          jalaliDate = "۱۴۰۵/۱۰/۰۹";
        }
        ctx.font = '16px "Tahoma", "Segoe UI", sans-serif';
        ctx.fillText(`تاریخ: ${jalaliDate}`, 0, 32);
        ctx.restore();
      };
    });

    el.sigFileInput.onchange = (e) => {
      const file = e.target.files?.[0];
      if (!file) return;
      const reader = new FileReader();
      reader.onload = () => {
        state.signatureDataUrl = String(reader.result);
        el.signatureModal.classList.add("hidden");
        setTool("signature");
        showToast("تصویر PNG بارگذاری شد؛ روی صفحه کلیک کنید.");
      };
      reader.readAsDataURL(file);
    };

    el.btnUseSignature.onclick = () => {
      const trimmed = exportTrimmedTransparentPng(canvas);
      if (!trimmed) {
        showToast("لطفاً ابتدا امضای خود را روی بوم بکشید یا مهر انتخاب کنید.");
        return;
      }
      state.signatureDataUrl = trimmed;
      el.signatureModal.classList.add("hidden");
      setTool("signature");
      showToast("امضا آماده است؛ روی محل دلخواه در صفحه PDF کلیک کنید.");
    };
  }

  function exportTrimmedTransparentPng(canvas) {
    const ctx = canvas.getContext("2d");
    const { width, height } = canvas;
    const data = ctx.getImageData(0, 0, width, height).data;
    let minX = width, minY = height, maxX = -1, maxY = -1;

    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        if (data[(y * width + x) * 4 + 3] > 10) {
          if (x < minX) minX = x;
          if (x > maxX) maxX = x;
          if (y < minY) minY = y;
          if (y > maxY) maxY = y;
        }
      }
    }
    if (maxX < minX) return null;

    const pad = 8;
    const sx = Math.max(0, minX - pad);
    const sy = Math.max(0, minY - pad);
    const sw = Math.min(width - sx, maxX - minX + 1 + pad * 2);
    const sh = Math.min(height - sy, maxY - minY + 1 + pad * 2);

    const out = document.createElement("canvas");
    out.width = sw;
    out.height = sh;
    out.getContext("2d").drawImage(canvas, sx, sy, sw, sh, 0, 0, sw, sh);
    return out.toDataURL("image/png");
  }

  function openSignatureModal() {
    el.signatureModal.classList.remove("hidden");
  }

  // ─── Phase 3: Page Studio Lightbox Grid (Reorder, Batch Rotate, Margin Crop, Delete, Insert PDF) ───
  function openPageStudio() {
    const active = getActiveTab();
    if (!active) return;
    state.studioOrder = active.summary.pages.map((p) => p.index);
    state.studioSelected = new Set([active.currentPage]);
    renderStudioGrid();
    el.pageStudioModal.classList.remove("hidden");
  }

  function isIdentityOrder(arr) {
    return arr.every((val, idx) => val === idx);
  }

  function renderStudioGrid() {
    const active = getActiveTab();
    if (!active) return;
    const s = active.summary;
    el.studioGrid.innerHTML = "";

    state.studioOrder.forEach((origPageIdx, slotIdx) => {
      const pMeta = s.pages[origPageIdx];
      const card = document.createElement("div");
      card.className = `grid-page-card ${state.studioSelected.has(slotIdx) ? "selected" : ""}`;
      card.draggable = true;

      const img = document.createElement("img");
      img.src = pageRenderUrl(s.doc_id, s.revision, origPageIdx, 240, false);
      card.appendChild(img);

      const metaRow = document.createElement("div");
      metaRow.className = "grid-card-meta";

      const title = document.createElement("span");
      title.textContent =
        origPageIdx === slotIdx
          ? `صفحه ${toFa(slotIdx + 1)}`
          : `صفحه ${toFa(slotIdx + 1)} (قبلاً ${toFa(origPageIdx + 1)})`;
      metaRow.appendChild(title);

      const badges = document.createElement("div");
      badges.className = "grid-badges";
      if (pMeta?.rotation_deg) {
        const b = document.createElement("span");
        b.className = "mini-tag";
        b.textContent = `${toFa(pMeta.rotation_deg)}°`;
        badges.appendChild(b);
      }
      if (pMeta?.is_cropped) {
        const b = document.createElement("span");
        b.className = "mini-tag";
        b.textContent = "برش";
        badges.appendChild(b);
      }
      metaRow.appendChild(badges);
      card.appendChild(metaRow);

      card.onclick = (e) => {
        if (e.ctrlKey || e.metaKey) {
          if (state.studioSelected.has(slotIdx)) state.studioSelected.delete(slotIdx);
          else state.studioSelected.add(slotIdx);
        } else if (e.shiftKey && state.studioSelected.size > 0) {
          const anchor = [...state.studioSelected].pop();
          const lo = Math.min(anchor, slotIdx);
          const hi = Math.max(anchor, slotIdx);
          for (let i = lo; i <= hi; i++) state.studioSelected.add(i);
        } else {
          state.studioSelected = new Set([slotIdx]);
        }
        renderStudioGrid();
      };

      // Drag & Drop Reordering
      card.addEventListener("dragstart", (e) => {
        e.dataTransfer.setData("text/plain", String(slotIdx));
        e.dataTransfer.effectAllowed = "move";
      });
      card.addEventListener("dragover", (e) => {
        e.preventDefault();
        card.classList.add("drag-target");
      });
      card.addEventListener("dragleave", () => card.classList.remove("drag-target"));
      card.addEventListener("drop", (e) => {
        e.preventDefault();
        card.classList.remove("drag-target");
        const fromSlot = Number(e.dataTransfer.getData("text/plain"));
        if (Number.isNaN(fromSlot) || fromSlot === slotIdx) return;
        const [moved] = state.studioOrder.splice(fromSlot, 1);
        state.studioOrder.splice(slotIdx, 0, moved);
        state.studioSelected = new Set([slotIdx]);
        renderStudioGrid();
      });

      el.studioGrid.appendChild(card);
    });

    el.studioSelCount.textContent = `${toFa(state.studioSelected.size)} صفحه انتخاب‌شده`;
    const changed = !isIdentityOrder(state.studioOrder);
    el.btnStudioApplyOrder.classList.toggle("hidden", !changed);
    el.studioOrderStatus.textContent = changed
      ? "ترتیب صفحات تغییر کرده است — برای نهایی‌سازی روی «ثبت ترتیب جدید صفحات» کلیک کنید."
      : `مجموعاً ${toFa(s.page_count)} صفحه`;
  }

  async function flushPendingStudioOrderIfNeeded() {
    const active = getActiveTab();
    if (!active || isIdentityOrder(state.studioOrder)) return active?.summary;
    const updated = await invoke("reorder_doc_pages", {
      docId: active.summary.doc_id,
      newOrder: state.studioOrder,
    });
    upsertTabFromSummary(updated, true);
    state.studioOrder = updated.pages.map((p) => p.index);
    return updated;
  }

  // ─── Multi-PDF Merge Studio (Phase 3) ───
  function openMergeStudio() {
    if (state.mergeQueue.length === 0 && state.tabs.length > 0) {
      state.mergeQueue = state.tabs.map((t) => ({
        label: t.summary.title,
        pageCount: t.summary.page_count,
        docId: t.summary.doc_id,
        filePath: null,
        pageRange: "",
      }));
    }
    renderMergeQueue();
    el.mergeModal.classList.remove("hidden");
  }

  function renderMergeQueue() {
    el.mergeList.innerHTML = "";
    if (state.mergeQueue.length === 0) {
      el.mergeList.innerHTML = `<div style="text-align:center;color:var(--muted);padding:38px 10px">فایلی اضافه نشده است. روی «+ انتخاب فایل‌های PDF از ویندوز» کلیک کنید.</div>`;
      return;
    }

    state.mergeQueue.forEach((item, idx) => {
      const row = document.createElement("div");
      row.className = "merge-row";
      row.innerHTML = `
        <span style="color:var(--accent);font-weight:700">${toFa(idx + 1)}.</span>
        <span class="merge-row-title">${item.label} <small style="color:var(--muted)">(${toFa(item.pageCount)} صفحه)</small></span>
        <input class="merge-range-input" type="text" placeholder="همه (مثلاً 1-3,5)" value="${item.pageRange || ""}" title="بازه صفحات به انگلیسی، خالی = همه صفحات">
        <button class="mini-icon-btn m-up" title="انتقال به بالا">▲</button>
        <button class="mini-icon-btn m-down" title="انتقال به پایین">▼</button>
        <button class="mini-icon-btn m-del" title="حذف از لیست">✕</button>
      `;

      row.querySelector(".merge-range-input").oninput = (e) => {
        item.pageRange = toEn(e.target.value);
      };
      row.querySelector(".m-up").onclick = () => {
        if (idx === 0) return;
        [state.mergeQueue[idx - 1], state.mergeQueue[idx]] = [state.mergeQueue[idx], state.mergeQueue[idx - 1]];
        renderMergeQueue();
      };
      row.querySelector(".m-down").onclick = () => {
        if (idx + 1 >= state.mergeQueue.length) return;
        [state.mergeQueue[idx + 1], state.mergeQueue[idx]] = [state.mergeQueue[idx], state.mergeQueue[idx + 1]];
        renderMergeQueue();
      };
      row.querySelector(".m-del").onclick = () => {
        state.mergeQueue.splice(idx, 1);
        renderMergeQueue();
      };

      el.mergeList.appendChild(row);
    });
  }

  // ─── Normalized Persian Search & Visual Highlighting ───
  let searchDebounce = null;

  function openSearchBar() {
    if (!getActiveTab()) return;
    el.floatingSearchBar.classList.remove("hidden");
    el.btnSearchToggle.classList.add("active");
    el.searchInput.focus();
    el.searchInput.select();
  }

  function closeSearchBar() {
    el.floatingSearchBar.classList.add("hidden");
    el.btnSearchToggle.classList.remove("active");
    const active = getActiveTab();
    if (active) {
      active.search = { query: "", matches: [], activeIdx: -1 };
      renderSearchHighlightsOnStage();
    }
  }

  async function executePersianSearch(query) {
    const active = getActiveTab();
    if (!active) return;
    const trimmed = query.trim();
    if (!trimmed) {
      active.search = { query: "", matches: [], activeIdx: -1 };
      el.searchStats.textContent = "۰ نتیجه";
      renderSearchHighlightsOnStage();
      return;
    }

    try {
      const res = await invoke("search_doc", {
        docId: active.summary.doc_id,
        query: trimmed,
      });
      active.search = {
        query: trimmed,
        matches: res.matches,
        activeIdx: res.matches.length > 0 ? 0 : -1,
      };
      setPerfBadge(res.elapsed_ms, "جستجو");
      updateSearchReadoutAndFocus(true);
    } catch (err) {
      showToast(String(err));
    }
  }

  function stepSearchMatch(delta) {
    const active = getActiveTab();
    if (!active || active.search.matches.length === 0) return;
    const len = active.search.matches.length;
    active.search.activeIdx = (active.search.activeIdx + delta + len) % len;
    updateSearchReadoutAndFocus(true);
  }

  function updateSearchReadoutAndFocus(scrollIntoHit) {
    const active = getActiveTab();
    if (!active) return;
    const { matches, activeIdx } = active.search;
    if (matches.length === 0) {
      el.searchStats.textContent = "یافت نشد";
    } else {
      el.searchStats.textContent = `${toFa(activeIdx + 1)} از ${toFa(matches.length)}`;
    }
    renderSearchHighlightsOnStage();

    if (scrollIntoHit && activeIdx >= 0 && matches[activeIdx]) {
      scrollToPage(matches[activeIdx].page_index);
    }
  }

  function renderSearchHighlightsOnStage() {
    el.pagesStage.querySelectorAll(".search-hit-rect").forEach((n) => n.remove());
    const active = getActiveTab();
    if (!active || !active.search.matches.length) return;

    active.search.matches.forEach((m, mIdx) => {
      const card = el.pagesStage.querySelector(`.page-card[data-page-index="${m.page_index}"]`);
      if (!card) return;
      const overlay = card.querySelector(".page-overlay");
      for (const r of m.rects) {
        const div = document.createElement("div");
        div.className = `search-hit-rect ${mIdx === active.search.activeIdx ? "focused-hit" : ""}`;
        div.style.left = `${(r.x * 100).toFixed(2)}%`;
        div.style.top = `${(r.y * 100).toFixed(2)}%`;
        div.style.width = `${(r.width * 100).toFixed(2)}%`;
        div.style.height = `${(r.height * 100).toFixed(2)}%`;
        overlay.appendChild(div);
      }
    });
  }

  // ─── Command Palette (Ctrl+K) ───
  const COMMANDS = [
    { label: "باز کردن فایل PDF...", shortcut: "Ctrl+O", run: () => triggerOpenPdfs() },
    { label: "باز کردن سند نمونه فارسی (۳ صفحه)", shortcut: "", run: () => triggerOpenSample() },
    { label: "ذخیره تغییرات سند فعلی", shortcut: "Ctrl+S", run: () => triggerSave(false) },
    { label: "ذخیره در فایل جدید (Save As)...", shortcut: "Ctrl+Shift+S", run: () => triggerSave(true) },
    { label: "جستجوی هوشمند در متن فارسی", shortcut: "Ctrl+F", run: () => openSearchBar() },
    { label: "کپی هوشمند متن اصلاح‌شده فارسی این صفحه", shortcut: "", run: () => copyCleanPersianText(false) },
    { label: "کپی کل متن فارسی تمام صفحات سند", shortcut: "", run: () => copyCleanPersianText(true) },
    { label: "ابزار: درج متن فارسی راست‌به‌چپ", shortcut: "T", run: () => setTool("text") },
    { label: "ابزار: هایلایت متن", shortcut: "H", run: () => setTool("highlight") },
    { label: "ابزار: درج امضای شفاف و مهر اداری فارسی", shortcut: "S", run: () => openSignatureModal() },
    { label: "ابزار: برش صفحه (Crop)", shortcut: "C", run: () => setTool("crop") },
    { label: "چرخش ۹۰ درجه ساعت‌گرد صفحه فعلی", shortcut: "R", run: () => rotateActivePage(90) },
    { label: "حذف صفحه فعلی", shortcut: "Del", run: () => deleteActivePage() },
    { label: "میز مدیریت صفحات (جابجایی، چرخش گروهی، برش، حذف)", shortcut: "G", run: () => openPageStudio() },
    { label: "ادغام چند فایل PDF با یکدیگر (Merge)...", shortcut: "M", run: () => openMergeStudio() },
    { label: "تغییر حالت مطالعه شبانه (Smart Invert)", shortcut: "I", run: () => toggleSmartInvert() },
  ];

  function openCommandPalette() {
    el.commandModal.classList.remove("hidden");
    el.cmdInput.value = "";
    renderCommandList("");
    el.cmdInput.focus();
  }

  function renderCommandList(filter) {
    el.cmdList.innerHTML = "";
    const q = toEn(filter.trim()).toLowerCase();

    // Support quick page jump: e.g. "3" or "صفحه 3"
    const pageMatch = q.match(/^(?:صفحه\s*|p\s*)?(\d+)$/);
    const active = getActiveTab();
    if (pageMatch && active) {
      const pNum = Number(pageMatch[1]);
      if (pNum >= 1 && pNum <= active.summary.page_count) {
        const jumpBtn = document.createElement("button");
        jumpBtn.className = "cmd-item active";
        jumpBtn.innerHTML = `<span>پرش سریع به صفحه ${toFa(pNum)}</span><kbd>Enter</kbd>`;
        jumpBtn.onclick = () => {
          el.commandModal.classList.add("hidden");
          scrollToPage(pNum - 1);
        };
        el.cmdList.appendChild(jumpBtn);
      }
    }

    const filtered = COMMANDS.filter((c) => !q || c.label.toLowerCase().includes(q));
    filtered.forEach((cmd, idx) => {
      const item = document.createElement("button");
      item.className = `cmd-item ${idx === 0 && !el.cmdList.children.length ? "active" : ""}`;
      item.innerHTML = `<span>${cmd.label}</span>${cmd.shortcut ? `<kbd>${cmd.shortcut}</kbd>` : ""}`;
      item.onclick = () => {
        el.commandModal.classList.add("hidden");
        cmd.run();
      };
      el.cmdList.appendChild(item);
    });
  }

  // ─── Direct Backend Action Helpers ───
  async function triggerOpenPdfs() {
    try {
      const list = await invoke("pick_and_open_pdfs");
      for (const sum of list) {
        upsertTabFromSummary(sum, true);
      }
    } catch (err) {
      showToast(String(err));
    }
  }

  async function triggerOpenSample() {
    try {
      const sum = await invoke("open_sample_pdf");
      upsertTabFromSummary(sum, true);
      showToast("سند نمونه فارسی آماده آزمایش است.");
    } catch (err) {
      showToast(String(err));
    }
  }

  async function triggerSave(saveAs = false) {
    const active = getActiveTab();
    if (!active) return;
    try {
      const res = await invoke("save_doc", {
        docId: active.summary.doc_id,
        saveAs,
      });
      if (res) {
        upsertTabFromSummary(res, true);
        showToast(`فایل «${res.title}» با موفقیت ذخیره شد.`);
      }
    } catch (err) {
      showToast(String(err));
    }
  }

  async function copyCleanPersianText(allPages = false) {
    const active = getActiveTab();
    if (!active) return;
    try {
      const text = await invoke("extract_persian_text", {
        docId: active.summary.doc_id,
        pageIndex: allPages ? null : active.currentPage,
      });
      if (!text.trim()) {
        showToast("متن قابل استخراجی در این صفحه یافت نشد (احتمالاً تصویر اسکن‌شده است).");
        return;
      }
      await navigator.clipboard.writeText(text);
      showToast(
        allPages
          ? "متن اصلاح‌شده کل سند در کلیپ‌بورد کپی شد."
          : `متن اصلاح‌شده فارسی صفحه ${toFa(active.currentPage + 1)} کپی شد.`
      );
    } catch (err) {
      showToast(String(err));
    }
  }

  async function rotateActivePage(deltaDeg) {
    const active = getActiveTab();
    if (!active) return;
    try {
      const updated = await invoke("rotate_doc_pages", {
        docId: active.summary.doc_id,
        pageIndices: [active.currentPage],
        deltaDegrees: deltaDeg,
      });
      upsertTabFromSummary(updated, true);
    } catch (err) {
      showToast(String(err));
    }
  }

  async function deleteActivePage() {
    const active = getActiveTab();
    if (!active) return;
    const delPage = active.currentPage;
    try {
      const updated = await invoke("delete_doc_pages", {
        docId: active.summary.doc_id,
        pageIndices: [delPage],
      });
      upsertTabFromSummary(updated, true);
      showToast(`صفحه ${toFa(delPage + 1)} حذف شد (با Ctrl+Z قابل بازگردانی است).`);
    } catch (err) {
      showToast(String(err));
    }
  }

  function toggleSmartInvert() {
    state.smartInvert = !state.smartInvert;
    document.body.classList.toggle("smart-invert", state.smartInvert);
    el.btnSmartInvert.classList.toggle("active", state.smartInvert);
  }

  // ─── Event Wiring ───
  function wireEvents() {
    // Window controls
    el.winMin.onclick = () => tauriWin?.minimize();
    el.winMax.onclick = () => tauriWin?.toggleMaximize();
    el.winClose.onclick = () => tauriWin?.close();

    // Header & Welcome
    el.btnOpenPdf.onclick = triggerOpenPdfs;
    el.btnWelcomeOpen.onclick = triggerOpenPdfs;
    el.btnWelcomeSample.onclick = triggerOpenSample;
    el.btnWelcomeMerge.onclick = openMergeStudio;
    el.btnSearchToggle.onclick = () => {
      if (el.floatingSearchBar.classList.contains("hidden")) {
        openSearchBar();
      } else {
        closeSearchBar();
      }
    };
    el.btnCommandBar.onclick = openCommandPalette;
    el.tabsContainer.addEventListener(
      "wheel",
      (e) => {
        if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
          e.preventDefault();
          el.tabsContainer.scrollBy({ left: -e.deltaY, behavior: "auto" });
        }
      },
      { passive: false }
    );

    el.btnUndo.onclick = async () => {
      const active = getActiveTab();
      if (!active) return;
      try {
        upsertTabFromSummary(await invoke("undo_doc", { docId: active.summary.doc_id }), true);
      } catch (err) {
        showToast(String(err));
      }
    };

    el.btnRedo.onclick = async () => {
      const active = getActiveTab();
      if (!active) return;
      try {
        upsertTabFromSummary(await invoke("redo_doc", { docId: active.summary.doc_id }), true);
      } catch (err) {
        showToast(String(err));
      }
    };

    el.btnCopyPersian.onclick = () => copyCleanPersianText(false);
    el.btnSmartInvert.onclick = toggleSmartInvert;
    el.btnThemeToggle.onclick = () => {
      const html = document.documentElement;
      html.dataset.theme = html.dataset.theme === "dark" ? "light" : "dark";
    };
    el.btnSavePdf.onclick = (e) => triggerSave(e.shiftKey);

    // Search
    el.searchInput.oninput = () => {
      clearTimeout(searchDebounce);
      searchDebounce = setTimeout(() => executePersianSearch(el.searchInput.value), 160);
    };
    el.searchInput.onkeydown = (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        stepSearchMatch(e.shiftKey ? -1 : 1);
      } else if (e.key === "Escape") {
        closeSearchBar();
      }
    };
    el.btnSearchNext.onclick = () => stepSearchMatch(1);
    el.btnSearchPrev.onclick = () => stepSearchMatch(-1);
    el.btnSearchClose.onclick = closeSearchBar;

    // Right Capsule & Zoom
    el.btnToggleCapsule.onclick = () => {
      state.capsuleCollapsed = true;
      renderAllChrome();
    };
    el.btnExpandCapsule.onclick = () => {
      state.capsuleCollapsed = false;
      renderAllChrome();
    };
    el.btnOpenGridFromCapsule.onclick = openPageStudio;

    el.btnZoomIn.onclick = () => setZoomDelta(0.2);
    el.btnZoomOut.onclick = () => setZoomDelta(-0.2);
    el.btnZoomReset.onclick = () => setZoomDelta(0, 1.0);

    // Floating Bottom Island Dock
    el.floatingDock.querySelectorAll(".dock-btn[data-tool]").forEach((btn) => {
      btn.onclick = () => setTool(btn.dataset.tool);
    });
    el.btnDockRotate.onclick = (e) => rotateActivePage(e.shiftKey ? -90 : 90);
    el.btnDockDeletePage.onclick = deleteActivePage;
    el.btnDockMerge.onclick = openMergeStudio;
    el.btnDockGrid.onclick = openPageStudio;

    // Page Studio Modal
    el.btnCloseStudio.onclick = () => el.pageStudioModal.classList.add("hidden");
    el.btnSelectAllPages.onclick = () => {
      state.studioSelected = new Set(state.studioOrder.map((_, i) => i));
      renderStudioGrid();
    };
    el.btnSelectOddPages.onclick = () => {
      state.studioSelected = new Set(state.studioOrder.map((_, i) => i).filter((i) => i % 2 === 0));
      renderStudioGrid();
    };
    el.btnSelectEvenPages.onclick = () => {
      state.studioSelected = new Set(state.studioOrder.map((_, i) => i).filter((i) => i % 2 === 1));
      renderStudioGrid();
    };
    el.btnClearPageSelection.onclick = () => {
      state.studioSelected.clear();
      renderStudioGrid();
    };

    el.btnStudioApplyOrder.onclick = async () => {
      try {
        await flushPendingStudioOrderIfNeeded();
        renderStudioGrid();
        showToast("ترتیب جدید صفحات ثبت شد.");
      } catch (err) {
        showToast(String(err));
      }
    };

    const runStudioBatchRotate = async (deg) => {
      const active = getActiveTab();
      if (!active || state.studioSelected.size === 0) return;
      try {
        await flushPendingStudioOrderIfNeeded();
        const indices = [...state.studioSelected];
        const updated = await invoke("rotate_doc_pages", {
          docId: active.summary.doc_id,
          pageIndices: indices,
          deltaDegrees: deg,
        });
        upsertTabFromSummary(updated, true);
        state.studioOrder = updated.pages.map((p) => p.index);
        renderStudioGrid();
      } catch (err) {
        showToast(String(err));
      }
    };
    el.btnStudioRotateCW.onclick = () => runStudioBatchRotate(90);
    el.btnStudioRotateCCW.onclick = () => runStudioBatchRotate(-90);

    el.btnStudioDelete.onclick = async () => {
      const active = getActiveTab();
      if (!active || state.studioSelected.size === 0) return;
      try {
        await flushPendingStudioOrderIfNeeded();
        const indices = [...state.studioSelected];
        const updated = await invoke("delete_doc_pages", {
          docId: active.summary.doc_id,
          pageIndices: indices,
        });
        upsertTabFromSummary(updated, true);
        state.studioOrder = updated.pages.map((p) => p.index);
        state.studioSelected = new Set([0]);
        renderStudioGrid();
        showToast(`${toFa(indices.length)} صفحه حذف شد.`);
      } catch (err) {
        showToast(String(err));
      }
    };

    el.btnStudioApplyMarginCrop.onclick = async () => {
      const active = getActiveTab();
      if (!active || state.studioSelected.size === 0) {
        showToast("حداقل یک صفحه را انتخاب کنید.");
        return;
      }
      const top = Math.min(45, Math.max(0, Number(el.numCropTop.value) || 0)) / 100;
      const bottom = Math.min(45, Math.max(0, Number(el.numCropBottom.value) || 0)) / 100;
      const right = Math.min(45, Math.max(0, Number(el.numCropRight.value) || 0)) / 100;
      const left = Math.min(45, Math.max(0, Number(el.numCropLeft.value) || 0)) / 100;
      try {
        await flushPendingStudioOrderIfNeeded();
        const updated = await invoke("crop_doc_pages", {
          docId: active.summary.doc_id,
          request: {
            page_indices: [...state.studioSelected],
            scope: "selected",
            x: left,
            y: top,
            width: Math.max(0.05, 1 - left - right),
            height: Math.max(0.05, 1 - top - bottom),
            reset: false,
          },
        });
        upsertTabFromSummary(updated, true);
        state.studioOrder = updated.pages.map((p) => p.index);
        renderStudioGrid();
        showToast("برش حاشیه‌ها روی صفحات انتخابی اعمال شد.");
      } catch (err) {
        showToast(String(err));
      }
    };

    el.btnStudioResetCrop.onclick = async () => {
      const active = getActiveTab();
      if (!active || state.studioSelected.size === 0) return;
      try {
        await flushPendingStudioOrderIfNeeded();
        const updated = await invoke("crop_doc_pages", {
          docId: active.summary.doc_id,
          request: {
            page_indices: [...state.studioSelected],
            scope: "selected",
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            reset: true,
          },
        });
        upsertTabFromSummary(updated, true);
        state.studioOrder = updated.pages.map((p) => p.index);
        renderStudioGrid();
        showToast("برش صفحات انتخابی بازنشانی شد.");
      } catch (err) {
        showToast(String(err));
      }
    };

    el.btnStudioInsertPdf.onclick = async () => {
      const active = getActiveTab();
      if (!active) return;
      try {
        await flushPendingStudioOrderIfNeeded();
        const anchor =
          state.studioSelected.size > 0
            ? Math.max(...state.studioSelected) + 1
            : active.summary.page_count;
        const res = await invoke("pick_and_insert_pdfs", {
          docId: active.summary.doc_id,
          insertAt: anchor,
        });
        if (res) {
          upsertTabFromSummary(res, true);
          state.studioOrder = res.pages.map((p) => p.index);
          renderStudioGrid();
          showToast("صفحات فایل جدید در مکان انتخابی درج شدند.");
        }
      } catch (err) {
        showToast(String(err));
      }
    };

    // Merge Modal
    el.btnCloseMerge.onclick = () => el.mergeModal.classList.add("hidden");
    el.btnAddMergeFiles.onclick = async () => {
      try {
        const picked = await invoke("pick_files_for_merge");
        for (const f of picked) {
          state.mergeQueue.push({
            label: f.file_name,
            pageCount: f.page_count,
            docId: null,
            filePath: f.path,
            pageRange: "",
          });
        }
        renderMergeQueue();
      } catch (err) {
        showToast(String(err));
      }
    };
    el.btnAddOpenTabsToMerge.onclick = () => {
      for (const t of state.tabs) {
        state.mergeQueue.push({
          label: `${t.summary.title} (تب باز)`,
          pageCount: t.summary.page_count,
          docId: t.summary.doc_id,
          filePath: null,
          pageRange: "",
        });
      }
      renderMergeQueue();
    };
    el.btnAppendToCurrent.onclick = async () => {
      const active = getActiveTab();
      if (!active) {
        showToast("ابتدا یک سند باز داشته باشید یا از دکمه ساخت در تب جدید استفاده کنید.");
        return;
      }
      try {
        const res = await invoke("pick_and_insert_pdfs", {
          docId: active.summary.doc_id,
          insertAt: null,
        });
        if (res) {
          el.mergeModal.classList.add("hidden");
          upsertTabFromSummary(res, true);
          showToast("فایل‌های انتخابی به انتهای سند فعلی اضافه شدند.");
        }
      } catch (err) {
        showToast(String(err));
      }
    };
    el.btnExecuteMerge.onclick = async () => {
      if (state.mergeQueue.length === 0) {
        showToast("ابتدا فایل‌های مورد نظر برای ادغام را اضافه کنید.");
        return;
      }
      try {
        const specs = state.mergeQueue.map((item) => ({
          doc_id: item.docId || null,
          file_path: item.filePath || null,
          page_range: item.pageRange.trim() ? item.pageRange.trim() : null,
        }));
        const merged = await invoke("merge_pdfs_to_tab", { specs });
        el.mergeModal.classList.add("hidden");
        upsertTabFromSummary(merged, true);
        showToast(`سند ادغام‌شده با ${toFa(merged.page_count)} صفحه آماده شد!`);
      } catch (err) {
        showToast(String(err));
      }
    };

    // Signature Modal Close
    el.btnCloseSig.onclick = () => el.signatureModal.classList.add("hidden");

    // Command Palette
    el.cmdInput.oninput = () => renderCommandList(el.cmdInput.value);
    el.cmdInput.onkeydown = (e) => {
      if (e.key === "Escape") {
        el.commandModal.classList.add("hidden");
      } else if (e.key === "Enter") {
        const first = el.cmdList.querySelector(".cmd-item");
        if (first) first.click();
      }
    };

    // Backdrop click closes modals
    [el.pageStudioModal, el.mergeModal, el.signatureModal, el.commandModal].forEach((backdrop) => {
      backdrop.addEventListener("mousedown", (e) => {
        if (e.target === backdrop) backdrop.classList.add("hidden");
      });
    });

    // Global Keyboard Shortcuts
    window.addEventListener("keydown", (e) => {
      const inInput = ["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement?.tagName);

      if (e.ctrlKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        openCommandPalette();
        return;
      }
      if (e.ctrlKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        openSearchBar();
        return;
      }
      if (e.ctrlKey && e.key.toLowerCase() === "o") {
        e.preventDefault();
        triggerOpenPdfs();
        return;
      }
      if (e.ctrlKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        triggerSave(e.shiftKey);
        return;
      }
      if (!inInput && e.ctrlKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) el.btnRedo.click();
        else el.btnUndo.click();
        return;
      }
      if (!inInput && e.ctrlKey && e.key.toLowerCase() === "y") {
        e.preventDefault();
        el.btnRedo.click();
        return;
      }
      if (inInput) return;

      const k = e.key.toLowerCase();
      if (k === "v" || e.key === "Escape") setTool("select");
      else if (k === "t") setTool("text");
      else if (k === "h") setTool("highlight");
      else if (k === "c") setTool("crop");
      else if (k === "g") openPageStudio();
      else if (k === "m") openMergeStudio();
      else if (k === "r") rotateActivePage(e.shiftKey ? -90 : 90);
    });

    // Native Windows File Drag & Drop into ParsPDF
    if (tauriWin?.onDragDropEvent) {
      tauriWin.onDragDropEvent(async (event) => {
        if (event.payload?.type !== "drop") return;
        const paths = (event.payload.paths || []).filter((p) =>
          p.toLowerCase().endsWith(".pdf")
        );
        for (const p of paths) {
          try {
            const sum = await invoke("open_pdf_path", { path: p });
            upsertTabFromSummary(sum, true);
          } catch (err) {
            showToast(String(err));
          }
        }
      });
    }
  }

  async function boot() {
    initSignatureCanvas();
    wireEvents();
    try {
      const payload = await invoke("get_boot_state");
      state.fonts = payload.fonts || [];
      if (payload.initial_docs && payload.initial_docs.length > 0) {
        for (const d of payload.initial_docs) {
          upsertTabFromSummary(d, true);
        }
      } else {
        renderAllChrome();
      }
    } catch (err) {
      showToast(String(err));
      renderAllChrome();
    }
  }

  boot();
})();
