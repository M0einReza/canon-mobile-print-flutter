pub mod android_ctx;
pub mod android_usb;
pub mod document;
pub mod driver;

#[cfg(target_os = "android")]
use android_usb::UsbSupportedModel;
#[cfg(any(target_os = "android", test))]
use document::CropRect;
#[cfg(target_os = "android")]
use document::DocumentKind;
use document::{LoadedDocument, NUpMode, PrintQuality, RenderConfig};
#[cfg(any(target_os = "android", test))]
use document::{MarginMode, OrientationMode, ScaleMode};
#[cfg(target_os = "android")]
use document::{
    cleanup_document_cache, invalidate_pdf_cache, load_document_from_path,
    load_images_from_paths, load_pdf_from_path, render_sheet_preview_png,
};
use document::MonoStripDitherer;
use document::render_sheet_to_1bit_cancellable;
use driver::{DuplexMode, PaperType, PrinterModel, encode_capt_page, encode_ufrii_job};
#[cfg(target_os = "android")]
use driver::parse_page_range_strict;
#[cfg(target_os = "android")]
use image::{DynamicImage, GrayImage};
#[cfg(target_os = "android")]
use std::path::PathBuf;
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "android")]
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(target_os = "android")]
static APP_CANCEL_FLAG: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "android")]
static SERVICE_CANCEL_FLAG: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "android")]
static ACTIVE_DOC: OnceLock<Mutex<Option<Arc<LoadedDocument>>>> = OnceLock::new();

#[cfg(target_os = "android")]
fn active_doc_slot() -> &'static Mutex<Option<Arc<LoadedDocument>>> {
    ACTIVE_DOC.get_or_init(|| Mutex::new(None))
}

/// Set to `1` to undo MF4120 multi-sheet simplex batching (reverts to 1 sheet per CPCA job).
const MF4120_SIMPLEX_BATCH_SIZE: usize = 6;

pub fn build_nup_print_batches(
    model: PrinterModel,
    paper: PaperType,
    duplex: DuplexMode,
    pages: &[usize],
    nup: NUpMode,
    copies: usize,
) -> (DuplexMode, Vec<Vec<Vec<usize>>>) {
    let eff_duplex = if model == PrinterModel::Mf4120 && paper.supports_duplex() {
        duplex
    } else {
        DuplexMode::Off
    };
    let sheets: Vec<Vec<usize>> = pages
        .chunks(nup.count().max(1))
        .map(|c| c.to_vec())
        .collect();
    let mut batches = Vec::new();
    for _ in 0..copies.max(1) {
        if model == PrinterModel::Mf4120 && eff_duplex != DuplexMode::Off {
            for chunk in sheets.chunks(2) {
                batches.push(chunk.to_vec());
            }
        } else if model == PrinterModel::Mf4120 {
            for chunk in sheets.chunks(MF4120_SIMPLEX_BATCH_SIZE.max(1)) {
                batches.push(chunk.to_vec());
            }
        } else {
            for sheet in &sheets {
                batches.push(vec![sheet.clone()]);
            }
        }
    }
    (eff_duplex, batches)
}

pub fn sheet_pages_at(total_pages: usize, start_page: usize, nup: NUpMode) -> Vec<usize> {
    let max_p = total_pages.max(1);
    let start = start_page.min(max_p.saturating_sub(1));
    (start..(start + nup.count()).min(max_p)).collect()
}

fn generate_test_grayscale(width: usize, height: usize) -> Vec<u8> {
    let mut gray = vec![255u8; width * height];
    let margin_x = width / 12;
    let bar_top = height / 14;
    let bar_bottom = bar_top + (height / 30).max(24);
    for y in bar_top..bar_bottom.min(height) {
        let row = y * width;
        for x in margin_x..(width - margin_x) {
            gray[row + x] = 24;
        }
    }
    for stripe in 0..8usize {
        let y_start = bar_bottom + (stripe + 1) * (height / 20).max(32);
        let y_end = (y_start + 8).min(height);
        for y in y_start..y_end {
            let row = y * width;
            for x in margin_x..(width - margin_x) {
                gray[row + x] = if stripe % 2 == 0 { 40 } else { 110 };
            }
        }
    }
    gray
}

#[cfg(target_os = "android")]
fn build_test_doc(paper: PaperType, model: PrinterModel) -> LoadedDocument {
    let w = (paper.width_bytes_for_model(model) * 8) / 4;
    let h = paper.height_lines_for_model(model) / 4;
    let gray = generate_test_grayscale(w, h);
    let img = GrayImage::from_raw(w as u32, h as u32, gray)
        .map(DynamicImage::ImageLuma8)
        .unwrap_or_else(|| DynamicImage::new_luma8(100, 140));
    LoadedDocument {
        name: String::from("Test Pattern"),
        page_count: 1,
        kind: DocumentKind::Images(vec![Arc::new(img)]),
    }
}

pub fn encode_batch_for_model(
    model: PrinterModel,
    paper: PaperType,
    duplex: DuplexMode,
    doc: Option<&LoadedDocument>,
    cfg: RenderConfig,
    sheets_in_job: &[Vec<usize>],
    job_idx: usize,
) -> Option<Vec<u8>> {
    encode_batch_for_model_cancellable(model, paper, duplex, doc, cfg, sheets_in_job, job_idx, None)
}

pub fn encode_batch_for_model_cancellable(
    model: PrinterModel,
    paper: PaperType,
    duplex: DuplexMode,
    doc: Option<&LoadedDocument>,
    cfg: RenderConfig,
    sheets_in_job: &[Vec<usize>],
    job_idx: usize,
    cancel_flag: Option<&std::sync::atomic::AtomicBool>,
) -> Option<Vec<u8>> {
    let width_bytes = paper.width_bytes_for_model(model);
    let width_px = width_bytes * 8;
    let height_lines = paper.height_lines_for_model(model);
    let mut mono_pages = Vec::with_capacity(sheets_in_job.len());
    for sheet in sheets_in_job {
        let mono = match doc {
            Some(d) => render_sheet_to_1bit_cancellable(d, sheet, cfg, cancel_flag)
                .ok()
                .map(|x| x.0),
            None => {
                let gray = generate_test_grayscale(width_px, height_lines);
                let mut ditherer =
                    MonoStripDitherer::new(width_px, height_lines, PrintQuality::Graphics, 5);
                for y in 0..height_lines {
                    ditherer.push_gray_row(y, &gray[y * width_px..(y + 1) * width_px]);
                }
                Some(ditherer.into_mono())
            }
        }?;
        mono_pages.push(mono);
    }
    match model {
        PrinterModel::Lbp1120 => {
            encode_capt_page(&mono_pages[0], width_bytes, height_lines, job_idx, paper)
        }
        PrinterModel::Mf4120 => {
            let refs: Vec<&[u8]> = mono_pages.iter().map(|v| v.as_slice()).collect();
            encode_ufrii_job(&refs, width_bytes, height_lines, paper, duplex)
        }
    }
}

#[cfg(target_os = "android")]
fn decode_model(idx: i32) -> PrinterModel {
    match idx {
        1 => PrinterModel::Mf4120,
        _ => PrinterModel::Lbp1120,
    }
}

#[cfg(target_os = "android")]
fn decode_paper(idx: i32) -> PaperType {
    match idx {
        1 => PaperType::Letter,
        2 => PaperType::Legal,
        3 => PaperType::Executive,
        4 => PaperType::B5,
        5 => PaperType::A5,
        6 => PaperType::Envelope,
        _ => PaperType::A4,
    }
}

#[cfg(target_os = "android")]
fn decode_render_config(
    model_idx: i32,
    paper_idx: i32,
    scale_idx: i32,
    orient_idx: i32,
    margin_idx: i32,
    quality_idx: i32,
    darkness: i32,
    nup_count: i32,
    crop_l: f32,
    crop_t: f32,
    crop_r: f32,
    crop_b: f32,
) -> RenderConfig {
    let scale = match scale_idx {
        1 => ScaleMode::FillPage,
        2 => ScaleMode::ActualSize,
        _ => ScaleMode::FitPage,
    };
    let orientation = match orient_idx {
        1 => OrientationMode::Portrait,
        2 => OrientationMode::Landscape,
        _ => OrientationMode::Auto,
    };
    let margins = match margin_idx {
        1 => MarginMode::Narrow,
        2 => MarginMode::None,
        _ => MarginMode::Normal,
    };
    let quality = match quality_idx {
        1 => PrintQuality::Graphics,
        2 => PrintQuality::Photo,
        _ => PrintQuality::TextClean,
    };
    let nup = match nup_count {
        2 => NUpMode::Two,
        4 => NUpMode::Four,
        _ => NUpMode::One,
    };
    RenderConfig {
        model: decode_model(model_idx),
        paper: decode_paper(paper_idx),
        scale,
        orientation,
        margins,
        quality,
        darkness: darkness.clamp(1, 9),
        nup,
        crop: CropRect {
            left: crop_l,
            top: crop_t,
            right: crop_r,
            bottom: crop_b,
        },
    }
}

#[cfg(target_os = "android")]
mod jni_bridge {
    use super::*;
    use jni::JNIEnv;
    use jni::objects::{JClass, JObject, JString, JValue};
    use jni::sys::{jboolean, jbyteArray, jfloat, jint, jstring};

    fn make_jstring(env: &mut JNIEnv, s: &str) -> jstring {
        env.new_string(s)
            .map(|x| x.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    fn read_jstring(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
        env.get_string(s)
            .map(|x| x.to_string_lossy().into_owned())
            .map_err(|e| format!("Invalid JNI string: {e}"))
    }

    fn emit_progress(env: &mut JNIEnv, cb: &JObject, pct: i32, msg: &str) {
        if cb.is_null() {
            return;
        }
        let _ = env.with_local_frame::<_, _, jni::errors::Error>(8, |env| {
            let jmsg = env.new_string(msg)?;
            let _ = env.call_method(
                cb,
                "onProgress",
                "(ILjava/lang/String;)V",
                &[JValue::Int(pct), JValue::Object(&jmsg)],
            );
            Ok(())
        });
        let _ = env.exception_clear();
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeInit(
        env: JNIEnv,
        _cls: JClass,
        context: JObject,
    ) {
        if let (Ok(vm), Ok(ctx_global)) = (env.get_java_vm(), env.new_global_ref(&context)) {
            android_ctx::set_app_context(vm, ctx_global);
        }
        cleanup_document_cache();
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeCleanupCache(
        _env: JNIEnv,
        _cls: JClass,
    ) {
        if let Ok(mut g) = active_doc_slot().lock() {
            *g = None;
        }
        cleanup_document_cache();
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeClearDocument(
        _env: JNIEnv,
        _cls: JClass,
    ) {
        let prev_path = active_doc_slot()
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .and_then(|doc| match &doc.kind {
                DocumentKind::Pdf { cache_path } => Some(cache_path.clone()),
                _ => None,
            });
        if let Some(p) = prev_path {
            invalidate_pdf_cache(&p);
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeScanPrinters(
        mut env: JNIEnv,
        _cls: JClass,
    ) -> jstring {
        match android_usb::scan_printers() {
            Ok(printers) => {
                let mut out = String::new();
                for p in printers {
                    let model_idx = match p.model {
                        UsbSupportedModel::Mf4120 => 1,
                        _ => 0,
                    };
                    let perm = if p.has_permission { 1 } else { 0 };
                    let clean_name = p.device_name.replace(['\t', '\n', '\r'], " ");
                    out.push_str(&format!(
                        "{}\t{}\t{}\t{}\t{}\t{}\n",
                        p.device_id, p.vendor_id, p.product_id, model_idx, perm, clean_name
                    ));
                }
                make_jstring(&mut env, &format!("ok\n{out}"))
            }
            Err(e) => make_jstring(&mut env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeRequestPermission(
        _env: JNIEnv,
        _cls: JClass,
        device_id: jint,
    ) -> jboolean {
        match android_usb::request_permission(device_id) {
            Ok(true) => 1,
            _ => 0,
        }
    }

    fn store_loaded_doc(env: &mut JNIEnv, doc: LoadedDocument) -> jstring {
        let pages = doc.page_count;
        let clean_name = doc.name.replace(['\t', '\n', '\r'], " ");
        if let Ok(mut g) = active_doc_slot().lock() {
            *g = Some(Arc::new(doc));
        }
        make_jstring(env, &format!("ok\t{pages}\t{clean_name}"))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeCheckPrinterStatus(
        mut env: JNIEnv,
        _cls: JClass,
        device_id: jint,
        model_idx: jint,
    ) -> jstring {
        let usb_model = match model_idx {
            1 => UsbSupportedModel::Mf4120,
            _ => UsbSupportedModel::Lbp1120,
        };
        match android_usb::check_printer_status(device_id, usb_model) {
            Ok(status) => make_jstring(&mut env, &format!("ok\t{status}")),
            Err(e) => make_jstring(&mut env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeLoadDocument(
        mut env: JNIEnv,
        _cls: JClass,
        name: JString,
        path: JString,
        exif_orientation: jint,
    ) -> jstring {
        let Ok(doc_name) = read_jstring(&mut env, &name) else {
            return make_jstring(&mut env, "err\tInvalid document name");
        };
        let Ok(doc_path) = read_jstring(&mut env, &path) else {
            return make_jstring(&mut env, "err\tInvalid document path");
        };
        let path_buf = PathBuf::from(&doc_path);
        invalidate_pdf_cache(&path_buf);

        match load_document_from_path(doc_name, path_buf, exif_orientation) {
            Ok(doc) => store_loaded_doc(&mut env, doc),
            Err(e) => make_jstring(&mut env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeLoadImages(
        mut env: JNIEnv,
        _cls: JClass,
        name: JString,
        paths_nl: JString,
        exifs_csv: JString,
    ) -> jstring {
        let Ok(doc_name) = read_jstring(&mut env, &name) else {
            return make_jstring(&mut env, "err\tInvalid document name");
        };
        let Ok(paths_raw) = read_jstring(&mut env, &paths_nl) else {
            return make_jstring(&mut env, "err\tInvalid image paths");
        };
        let Ok(exifs_raw) = read_jstring(&mut env, &exifs_csv) else {
            return make_jstring(&mut env, "err\tInvalid EXIF orientations");
        };
        let exifs: Vec<i32> = exifs_raw
            .split(',')
            .map(|s| s.trim().parse::<i32>().unwrap_or(1))
            .collect();
        let items: Vec<(PathBuf, i32)> = paths_raw
            .lines()
            .filter(|l| !l.trim().is_empty())
            .enumerate()
            .map(|(i, p)| (PathBuf::from(p), *exifs.get(i).unwrap_or(&1)))
            .collect();
        invalidate_pdf_cache(std::path::Path::new(""));

        match load_images_from_paths(doc_name, &items) {
            Ok(doc) => store_loaded_doc(&mut env, doc),
            Err(e) => make_jstring(&mut env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeValidatePageRange(
        mut env: JNIEnv,
        _cls: JClass,
        range_str: JString,
        max_pages: jint,
    ) -> jstring {
        let Ok(r) = read_jstring(&mut env, &range_str) else {
            return make_jstring(&mut env, "err\tInvalid range string");
        };
        match parse_page_range_strict(&r, max_pages.max(0) as usize) {
            Ok(pages) => make_jstring(&mut env, &format!("ok\t{}", pages.len())),
            Err(e) => make_jstring(&mut env, &format!("err\t{e}")),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeRenderPreviewPng(
        env: JNIEnv,
        _cls: JClass,
        sheet_start_page: jint,
        model_idx: jint,
        paper_idx: jint,
        scale_idx: jint,
        orient_idx: jint,
        margin_idx: jint,
        quality_idx: jint,
        darkness: jint,
        nup_count: jint,
        crop_l: jfloat,
        crop_t: jfloat,
        crop_r: jfloat,
        crop_b: jfloat,
        use_loaded_doc: jboolean,
    ) -> jbyteArray {
        let cfg = decode_render_config(
            model_idx,
            paper_idx,
            scale_idx,
            orient_idx,
            margin_idx,
            quality_idx,
            darkness,
            nup_count,
            crop_l,
            crop_t,
            crop_r,
            crop_b,
        );

        let doc_opt = if use_loaded_doc != 0 {
            active_doc_slot().lock().ok().and_then(|g| g.clone())
        } else {
            None
        };

        let temp_test;
        let (doc_ref, sheet) = match doc_opt.as_deref() {
            Some(d) => (
                d,
                sheet_pages_at(d.page_count, sheet_start_page.max(0) as usize, cfg.nup),
            ),
            None => {
                temp_test = build_test_doc(cfg.paper, cfg.model);
                (&temp_test, vec![0usize])
            }
        };

        let Ok(png) = render_sheet_preview_png(doc_ref, &sheet, cfg) else {
            return std::ptr::null_mut();
        };
        env.byte_array_from_slice(&png)
            .map(|a| a.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeCancelAppPrint(
        _env: JNIEnv,
        _cls: JClass,
    ) {
        APP_CANCEL_FLAG.store(true, Ordering::Relaxed);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeStartPrintJob(
        mut env: JNIEnv,
        _cls: JClass,
        device_id: jint,
        copies: jint,
        range_str: JString,
        page_order_idx: jint,
        duplex_idx: jint,
        model_idx: jint,
        paper_idx: jint,
        scale_idx: jint,
        orient_idx: jint,
        margin_idx: jint,
        quality_idx: jint,
        darkness: jint,
        nup_count: jint,
        crop_l: jfloat,
        crop_t: jfloat,
        crop_r: jfloat,
        crop_b: jfloat,
        use_loaded_doc: jboolean,
        progress_cb: JObject,
    ) -> jstring {
        let Ok(range) = read_jstring(&mut env, &range_str) else {
            return make_jstring(&mut env, "err\tInvalid page range");
        };
        let cfg = decode_render_config(
            model_idx,
            paper_idx,
            scale_idx,
            orient_idx,
            margin_idx,
            quality_idx,
            darkness,
            nup_count,
            crop_l,
            crop_t,
            crop_r,
            crop_b,
        );
        let doc_opt = if use_loaded_doc != 0 {
            active_doc_slot().lock().ok().and_then(|g| g.clone())
        } else {
            None
        };
        let doc_pages = doc_opt.as_ref().map(|d| d.page_count).unwrap_or(1);
        let mut pages = match parse_page_range_strict(&range, doc_pages) {
            Ok(p) => p,
            Err(e) => return make_jstring(&mut env, &format!("err\t{e}")),
        };
        if page_order_idx == 1 {
            pages.reverse();
        }
        let requested_duplex = match duplex_idx {
            1 => DuplexMode::LongEdge,
            2 => DuplexMode::ShortEdge,
            _ => DuplexMode::Off,
        };
        let (eff_duplex, batch_items) = build_nup_print_batches(
            cfg.model,
            cfg.paper,
            requested_duplex,
            &pages,
            cfg.nup,
            copies.max(1) as usize,
        );
        let total_sheets = pages.chunks(cfg.nup.count().max(1)).len() * (copies.max(1) as usize);
        let total_jobs = batch_items.len();

        APP_CANCEL_FLAG.store(false, Ordering::Relaxed);
        emit_progress(
            &mut env,
            &progress_cb,
            10,
            &format!("Rendering {total_sheets} sheet(s)..."),
        );

        let usb_model = match cfg.model {
            PrinterModel::Lbp1120 => UsbSupportedModel::Lbp1120,
            PrinterModel::Mf4120 => UsbSupportedModel::Mf4120,
        };

        // Hold a raw non-owning Env pointer inside send_pages_streaming closures on this exact thread.
        let env_ptr = env.get_native_interface();
        let cb_ref = &progress_cb;
        let res = android_usb::send_pages_streaming(
            device_id,
            usb_model,
            cfg.paper,
            total_jobs,
            &APP_CANCEL_FLAG,
            &mut |job_idx| {
                encode_batch_for_model_cancellable(
                    cfg.model,
                    cfg.paper,
                    eff_duplex,
                    doc_opt.as_deref(),
                    cfg,
                    &batch_items[job_idx],
                    job_idx,
                    Some(&APP_CANCEL_FLAG),
                )
            },
            &mut |job_idx, sent, total| {
                if !cb_ref.is_null() {
                    let mut tmp_env = unsafe { JNIEnv::from_raw(env_ptr) }.ok();
                    if let Some(ref mut e) = tmp_env {
                        let job_pct = if total > 0 { (sent * 100) / total } else { 0 };
                        let overall_pct = (((job_idx * 100) + job_pct) / total_jobs.max(1)).clamp(12, 99);
                        let msg = format!(
                            "Sending job {}/{} ({}%)",
                            job_idx + 1,
                            total_jobs,
                            overall_pct
                        );
                        emit_progress(e, cb_ref, overall_pct as i32, &msg);
                    }
                }
            },
        );

        match res {
            Ok(()) => make_jstring(&mut env, &format!("ok\tPrinted {total_sheets} sheet(s)!")),
            Err(e) => make_jstring(&mut env, &format!("err\t{e}")),
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonPrintService_nativeCancelPrint(
        _env: JNIEnv,
        _cls: JClass,
    ) {
        SERVICE_CANCEL_FLAG.store(true, Ordering::Relaxed);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonPrintService_nativePrintPdf(
        mut env: JNIEnv,
        _cls: JClass,
        context: JObject,
        pdf_path: JString,
        device_id: jint,
        paper_id: jint,
        duplex_mode: jint,
        copies: jint,
        scale_idx: jint,
        orient_idx: jint,
        margin_idx: jint,
        quality_idx: jint,
        darkness: jint,
    ) -> jstring {
        let Ok(vm) = env.get_java_vm() else {
            return make_jstring(&mut env, "Failed to access JavaVM");
        };
        let Ok(ctx_global) = env.new_global_ref(&context) else {
            return make_jstring(&mut env, "Failed to retain service context");
        };
        let _service_ctx_guard = android_ctx::enter_service_context(vm, ctx_global);
        SERVICE_CANCEL_FLAG.store(false, Ordering::Relaxed);

        let path_str = match read_jstring(&mut env, &pdf_path) {
            Ok(s) => s,
            Err(e) => return make_jstring(&mut env, &e),
        };

        let doc = match load_pdf_from_path(
            String::from("print_service_job.pdf"),
            PathBuf::from(&path_str),
        ) {
            Ok(d) => d,
            Err(e) => return make_jstring(&mut env, &format!("PDF load error: {e}")),
        };

        let printers = match android_usb::scan_printers() {
            Ok(p) => p,
            Err(e) => return make_jstring(&mut env, &format!("USB scan failed: {e}")),
        };
        let target = if device_id >= 0 {
            printers
                .iter()
                .find(|p| p.device_id == device_id)
                .or_else(|| printers.first())
        } else {
            printers.first()
        };
        let Some(target) = target else {
            return make_jstring(
                &mut env,
                "No Canon USB printer connected. Please attach via OTG cable.",
            );
        };
        if !target.has_permission {
            return make_jstring(
                &mut env,
                "USB permission not granted. Open Canon Mobile Print and grant USB access first.",
            );
        }

        let model = match target.model {
            UsbSupportedModel::Mf4120 => PrinterModel::Mf4120,
            _ => PrinterModel::Lbp1120,
        };
        let paper = decode_paper(paper_id);
        let requested_duplex = match duplex_mode {
            1 => DuplexMode::LongEdge,
            2 => DuplexMode::ShortEdge,
            _ => DuplexMode::Off,
        };

        let cfg = RenderConfig {
            model,
            paper,
            scale: match scale_idx {
                1 => ScaleMode::FillPage,
                2 => ScaleMode::ActualSize,
                _ => ScaleMode::FitPage,
            },
            orientation: match orient_idx {
                1 => OrientationMode::Portrait,
                2 => OrientationMode::Landscape,
                _ => OrientationMode::Auto,
            },
            margins: match margin_idx {
                1 => MarginMode::Narrow,
                2 => MarginMode::None,
                _ => MarginMode::Normal,
            },
            quality: match quality_idx {
                1 => PrintQuality::Graphics,
                2 => PrintQuality::Photo,
                _ => PrintQuality::TextClean,
            },
            darkness: darkness.clamp(1, 9),
            nup: NUpMode::One,
            crop: CropRect::default(),
        };

        let page_indices: Vec<usize> = (0..doc.page_count).collect();
        let (eff_duplex, batches) = build_nup_print_batches(
            model,
            paper,
            requested_duplex,
            &page_indices,
            NUpMode::One,
            copies.max(1) as usize,
        );

        let res = android_usb::send_pages_streaming(
            target.device_id,
            target.model,
            paper,
            batches.len(),
            &SERVICE_CANCEL_FLAG,
            &mut |job_idx| {
                encode_batch_for_model_cancellable(
                    model,
                    paper,
                    eff_duplex,
                    Some(&doc),
                    cfg,
                    &batches[job_idx],
                    job_idx,
                    Some(&SERVICE_CANCEL_FLAG),
                )
            },
            &mut |_, _, _| {},
        );

        invalidate_pdf_cache(std::path::Path::new(&path_str));

        match res {
            Ok(()) => std::ptr::null_mut(),
            Err(e) => make_jstring(&mut env, &e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CropRect, DuplexMode, MarginMode, NUpMode, OrientationMode, PaperType, PrintQuality,
        PrinterModel, RenderConfig, ScaleMode, build_nup_print_batches, sheet_pages_at,
    };
    use crate::document::{
        DocumentKind, LoadedDocument, MonoStripDitherer, render_image_gray,
        render_sheet_preview_png, render_sheet_to_1bit,
    };
    use crate::driver::{encode_capt_page, encode_ufrii_job, parse_page_range_strict};
    use image::{DynamicImage, GrayImage, Luma};
    use std::sync::Arc;

    #[test]
    fn ffi_wrappers_reject_truncated_bitmaps() {
        let too_short = vec![0u8; 100];
        assert!(encode_capt_page(&too_short, 592, 104, 0, PaperType::A4).is_none());
        assert!(
            encode_ufrii_job(&[&too_short], 624, 100, PaperType::A4, DuplexMode::Off).is_none()
        );
    }

    #[test]
    fn build_print_batches_keeps_copies_separate_and_gates_duplex() {
        let (eff, batches) = build_nup_print_batches(
            PrinterModel::Mf4120,
            PaperType::A4,
            DuplexMode::LongEdge,
            &[0, 1, 2],
            NUpMode::One,
            2,
        );
        assert_eq!(eff, DuplexMode::LongEdge);
        assert_eq!(
            batches,
            vec![
                vec![vec![0], vec![1]],
                vec![vec![2]],
                vec![vec![0], vec![1]],
                vec![vec![2]],
            ]
        );

        let (eff_small, small_batches) = build_nup_print_batches(
            PrinterModel::Mf4120,
            PaperType::A5,
            DuplexMode::LongEdge,
            &[0, 1],
            NUpMode::One,
            2,
        );
        assert_eq!(eff_small, DuplexMode::Off);
        assert_eq!(
            small_batches,
            vec![vec![vec![0], vec![1]], vec![vec![0], vec![1]]]
        );

        let (eff_lbp, lbp_batches) = build_nup_print_batches(
            PrinterModel::Lbp1120,
            PaperType::A4,
            DuplexMode::Off,
            &[0, 1],
            NUpMode::One,
            1,
        );
        assert_eq!(eff_lbp, DuplexMode::Off);
        assert_eq!(lbp_batches, vec![vec![vec![0]], vec![vec![1]]]);
    }

    #[test]
    fn image_actual_size_scales_proportionally_for_preview_and_print() {
        let mut img = GrayImage::from_pixel(400, 400, Luma([255u8]));
        for y in 100..300 {
            for x in 100..300 {
                img.put_pixel(x, y, Luma([0u8]));
            }
        }
        let dyn_img = DynamicImage::ImageLuma8(img);
        let prev = render_image_gray(
            &dyn_img,
            1000,
            1405,
            PaperType::A4.width_inches(),
            ScaleMode::ActualSize,
            OrientationMode::Portrait,
            MarginMode::Normal,
            CropRect::default(),
        );
        let print = render_image_gray(
            &dyn_img,
            4000,
            5620,
            PaperType::A4.width_inches(),
            ScaleMode::ActualSize,
            OrientationMode::Portrait,
            MarginMode::Normal,
            CropRect::default(),
        );
        let prev_dark = prev.iter().filter(|&&p| p < 128).count() as f64 / prev.len() as f64;
        let print_dark = print.iter().filter(|&&p| p < 128).count() as f64 / print.len() as f64;
        assert!((prev_dark - print_dark).abs() < 0.005);
    }

    #[test]
    fn parse_page_range_strict_handles_valid_and_invalid_inputs() {
        assert_eq!(parse_page_range_strict(" 3, 1-2, 2 ", 5), Ok(vec![2, 0, 1]));
        assert_eq!(parse_page_range_strict("all", 3), Ok(vec![0, 1, 2]));
        assert_eq!(parse_page_range_strict("ODD", 5), Ok(vec![0, 2, 4]));
        assert_eq!(parse_page_range_strict("even", 5), Ok(vec![1, 3]));
        assert!(parse_page_range_strict("even", 1).is_err());
        assert!(parse_page_range_strict("0", 3).is_err());
        assert!(parse_page_range_strict("3-2", 3).is_err());
    }

    #[test]
    fn mono_strip_ditherer_handles_clean_white_and_dithering() {
        let width = 16usize;
        let height = 2usize;
        let mut dither = MonoStripDitherer::new(width, height, PrintQuality::Graphics, 5);
        dither.push_gray_row(0, &[255u8; 16]);
        dither.push_gray_row(1, &[0u8; 16]);
        let mono = dither.into_mono();
        assert_eq!(&mono[0..2], &[0x00, 0x00]);
        assert_eq!(&mono[2..4], &[0xFF, 0xFF]);
    }

    #[test]
    fn nup_batching_and_rendering_produce_expected_sheets() {
        let (eff, batches) = build_nup_print_batches(
            PrinterModel::Mf4120,
            PaperType::A4,
            DuplexMode::LongEdge,
            &[0, 1, 2, 3, 4],
            NUpMode::Two,
            2,
        );
        assert_eq!(eff, DuplexMode::LongEdge);
        assert_eq!(
            batches,
            vec![
                vec![vec![0, 1], vec![2, 3]],
                vec![vec![4]],
                vec![vec![0, 1], vec![2, 3]],
                vec![vec![4]],
            ]
        );
        assert_eq!(sheet_pages_at(5, 2, NUpMode::Two), vec![2, 3]);

        let img = GrayImage::from_pixel(120, 240, Luma([40u8]));
        let doc = LoadedDocument {
            name: String::from("test.png"),
            page_count: 1,
            kind: DocumentKind::Images(vec![Arc::new(DynamicImage::ImageLuma8(img))]),
        };
        let cfg = RenderConfig {
            model: PrinterModel::Lbp1120,
            paper: PaperType::A4,
            scale: ScaleMode::FitPage,
            orientation: OrientationMode::Auto,
            margins: MarginMode::Normal,
            quality: PrintQuality::TextClean,
            darkness: 5,
            nup: NUpMode::Four,
            crop: CropRect::default(),
        };
        let preview = render_sheet_preview_png(&doc, &[0, 0, 0, 0], cfg).expect("4-up preview");
        assert!(preview.starts_with(&[0x89, b'P', b'N', b'G']));
        let (mono, wb, h) = render_sheet_to_1bit(&doc, &[0, 0], cfg).expect("4-up mono");
        assert_eq!(mono.len(), wb * h);
    }

    #[test]
    fn text_clean_preserves_antialiased_gray_hairlines_and_drops_light_tint() {
        // Row 0: light cream shading (235) -> must stay pure white.
        // Row 1: scaled #808080 horizontal hairline (197) -> must render solid black.
        let width = 16usize;
        let height = 2usize;
        let mut ditherer = MonoStripDitherer::new(width, height, PrintQuality::TextClean, 5);
        ditherer.push_gray_row(0, &[235u8; 16]);
        ditherer.push_gray_row(1, &[197u8; 16]);
        let mono = ditherer.into_mono();
        assert_eq!(&mono[0..2], &[0x00, 0x00]);
        assert_eq!(&mono[2..4], &[0xFF, 0xFF]);
    }

    #[test]
    fn load_document_from_path_accepts_extensionless_images() {
        let img = DynamicImage::ImageLuma8(GrayImage::from_pixel(32, 24, Luma([128u8])));
        let tmp = std::env::temp_dir().join("canon_test_extensionless_img");
        {
            let mut f = std::fs::File::create(&tmp).expect("create temp image");
            img.write_to(&mut f, image::ImageFormat::Png)
                .expect("write png");
        }
        let doc = crate::document::load_document_from_path(
            String::from("photo.jpg"),
            tmp.clone(),
            1,
        )
        .expect("extensionless image should load via magic bytes");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(doc.page_count, 1);
    }

    #[test]
    fn load_images_from_paths_combines_multiple_images_for_nup() {
        let img1 = DynamicImage::ImageLuma8(GrayImage::from_pixel(24, 24, Luma([20u8])));
        let img2 = DynamicImage::ImageLuma8(GrayImage::from_pixel(24, 24, Luma([200u8])));
        let p1 = std::env::temp_dir().join("canon_test_multi_1");
        let p2 = std::env::temp_dir().join("canon_test_multi_2");
        {
            let mut f1 = std::fs::File::create(&p1).expect("create temp 1");
            img1.write_to(&mut f1, image::ImageFormat::Png).expect("write 1");
            let mut f2 = std::fs::File::create(&p2).expect("create temp 2");
            img2.write_to(&mut f2, image::ImageFormat::Png).expect("write 2");
        }
        let doc = crate::document::load_images_from_paths(
            String::from("2 images"),
            &[(p1.clone(), 1), (p2.clone(), 1)],
        )
        .expect("multi image load");
        let _ = std::fs::remove_file(&p1);
        let _ = std::fs::remove_file(&p2);
        assert_eq!(doc.page_count, 2);

        let cfg = RenderConfig {
            model: PrinterModel::Mf4120,
            paper: PaperType::A4,
            scale: ScaleMode::FitPage,
            orientation: OrientationMode::Auto,
            margins: MarginMode::Normal,
            quality: PrintQuality::TextClean,
            darkness: 5,
            nup: NUpMode::Two,
            crop: CropRect::default(),
        };
        let (mono, wb, h) = render_sheet_to_1bit(&doc, &[0, 1], cfg).expect("2-up collage");
        assert_eq!(mono.len(), wb * h);
    }
}
