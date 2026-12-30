//! Native Windows 11 COM File Open (single & multi-select) and File Save dialogs.

use std::path::PathBuf;
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileOpenDialog,
            IFileSaveDialog, IShellItem, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST,
            FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
        },
    },
};

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn pwstr_to_string_and_free(ptr: PWSTR) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while *ptr.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr.0, len);
    let out = String::from_utf16_lossy(slice);
    CoTaskMemFree(Some(ptr.0 as *const _));
    Some(out)
}

unsafe fn shell_item_path(item: &IShellItem) -> Option<PathBuf> {
    let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    pwstr_to_string_and_free(raw).map(PathBuf::from)
}

/// Opens a native Windows 11 file picker on a dedicated STA thread so COM apartment
/// state never conflicts with Tauri's main thread or Rayon workers.
pub fn pick_pdf_files(multi: bool, title: &str) -> Vec<PathBuf> {
    let title_owned = title.to_string();
    std::thread::spawn(move || unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        let mut results = Vec::new();

        if let Ok(dialog) =
            CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        {
            let name_pdf = wide_null("فایل‌های PDF (*.pdf)");
            let spec_pdf = wide_null("*.pdf");
            let name_all = wide_null("همه فایل‌ها (*.*)");
            let spec_all = wide_null("*.*");
            let filters = [
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name_pdf.as_ptr()),
                    pszSpec: PCWSTR(spec_pdf.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name_all.as_ptr()),
                    pszSpec: PCWSTR(spec_all.as_ptr()),
                },
            ];
            let _ = dialog.SetFileTypes(&filters);
            let _ = dialog.SetFileTypeIndex(1);

            let title_w = wide_null(&title_owned);
            let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));

            let mut opts = dialog.GetOptions().unwrap_or_default();
            opts |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST;
            if multi {
                opts |= FOS_ALLOWMULTISELECT;
            }
            let _ = dialog.SetOptions(opts);

            if dialog.Show(None).is_ok() {
                if multi {
                    if let Ok(items) = dialog.GetResults() {
                        let count = items.GetCount().unwrap_or(0);
                        for i in 0..count {
                            if let Ok(item) = items.GetItemAt(i) {
                                if let Some(p) = shell_item_path(&item) {
                                    results.push(p);
                                }
                            }
                        }
                    }
                } else if let Ok(item) = dialog.GetResult() {
                    if let Some(p) = shell_item_path(&item) {
                        results.push(p);
                    }
                }
            }
        }

        if should_uninit {
            CoUninitialize();
        }
        results
    })
    .join()
    .unwrap_or_default()
}

/// Opens a native Windows 11 Save As dialog for PDF output.
pub fn pick_save_pdf_path(default_filename: &str, title: &str) -> Option<PathBuf> {
    let fname_owned = default_filename.to_string();
    let title_owned = title.to_string();
    std::thread::spawn(move || unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        let mut out_path = None;

        if let Ok(dialog) =
            CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
        {
            let name_pdf = wide_null("سند PDF (*.pdf)");
            let spec_pdf = wide_null("*.pdf");
            let filters = [COMDLG_FILTERSPEC {
                pszName: PCWSTR(name_pdf.as_ptr()),
                pszSpec: PCWSTR(spec_pdf.as_ptr()),
            }];
            let _ = dialog.SetFileTypes(&filters);
            let _ = dialog.SetFileTypeIndex(1);

            let ext_w = wide_null("pdf");
            let _ = dialog.SetDefaultExtension(PCWSTR(ext_w.as_ptr()));

            let title_w = wide_null(&title_owned);
            let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));

            if !fname_owned.is_empty() {
                let fname_w = wide_null(&fname_owned);
                let _ = dialog.SetFileName(PCWSTR(fname_w.as_ptr()));
            }

            let mut opts = dialog.GetOptions().unwrap_or_default();
            opts |= FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT;
            let _ = dialog.SetOptions(opts);

            if dialog.Show(None).is_ok() {
                if let Ok(item) = dialog.GetResult() {
                    out_path = shell_item_path(&item);
                }
            }
        }

        if should_uninit {
            CoUninitialize();
        }
        out_path
    })
    .join()
    .ok()
    .flatten()
}
