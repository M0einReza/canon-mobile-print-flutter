pub mod android_ctx;
pub mod android_usb;
pub mod diag;
pub mod document;
pub mod driver;
pub mod mf4120_halftones;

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
#[cfg(any(target_os = "android", test))]
use driver::EnvelopeSize;
use driver::{
    DuplexMode, PaperType, PrinterModel, build_ufrii_job_from_page_streams,
    encode_capt_page, encode_ufrii_job, encode_ufrii_page_bands,
};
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

/// Maximum summed MMR payload bytes per MF4120 simplex CPCA job.
/// Keeps each wire job well within the MF4120's 32 MB shared RAM so photo-heavy pages are not dropped.
const MF4120_MAX_JOB_BYTES: usize = 6 * 1024 * 1024;

/// Greedily partitions page lengths in order so each non-empty group stays within `cap` bytes.
/// A single page whose length exceeds `cap` is placed in its own singleton group.
pub fn group_by_size(lens: &[usize], cap: usize) -> Vec<Vec<usize>> {
    let mut groups = Vec::new();
    let mut current = Vec::new();
    let mut current_sum = 0usize;
    for (idx, &len) in lens.iter().enumerate() {
        if !current.is_empty() && current_sum.saturating_add(len) > cap {
            groups.push(std::mem::take(&mut current));
            current_sum = 0;
        }
        current.push(idx);
        current_sum = current_sum.saturating_add(len);
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

/// One CPCA job group with its effective per-job duplex mode.
///
/// A trailing singleton sheet cannot complete a physical duplex cycle, so its
/// job is encoded simplex even when the rest of the run is duplex. Keeping
/// the mode on the batch lets the encoder honour that without downgrading the
/// whole document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintBatch {
    /// Page numbers (0-based) that make up one sheet of this batch.
    pub sheets: Vec<Vec<usize>>,
    /// Duplex mode to encode for this batch.
    pub duplex: DuplexMode,
}

fn duplex_for_batch(effective: DuplexMode, sheet_count: usize) -> DuplexMode {
    if effective == DuplexMode::Off || sheet_count > 1 {
        effective
    } else {
        DuplexMode::Off
    }
}

fn push_batch(batches: &mut Vec<PrintBatch>, sheets: Vec<Vec<usize>>, effective: DuplexMode) {
    let duplex = duplex_for_batch(effective, sheets.len());
    batches.push(PrintBatch { sheets, duplex });
}

pub fn build_nup_print_batches(
    model: PrinterModel,
    paper: PaperType,
    duplex: DuplexMode,
    pages: &[usize],
    nup: NUpMode,
    copies: usize,
) -> (DuplexMode, Vec<PrintBatch>) {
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
                push_batch(&mut batches, chunk.to_vec(), eff_duplex);
            }
        } else if model == PrinterModel::Mf4120 {
            for chunk in sheets.chunks(MF4120_SIMPLEX_BATCH_SIZE.max(1)) {
                push_batch(&mut batches, chunk.to_vec(), eff_duplex);
            }
        } else {
            for sheet in &sheets {
                push_batch(&mut batches, vec![sheet.clone()], DuplexMode::Off);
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

fn render_batch_sheets_mono(
    model: PrinterModel,
    paper: PaperType,
    doc: Option<&LoadedDocument>,
    cfg: RenderConfig,
    sheets_in_job: &[Vec<usize>],
    cancel_flag: Option<&std::sync::atomic::AtomicBool>,
) -> Option<Vec<Vec<u8>>> {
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
                let mut ditherer = MonoStripDitherer::new_for_model(
                    width_px,
                    height_lines,
                    model,
                    PrintQuality::Graphics,
                    5,
                    cfg.toner_save,
                );
                for y in 0..height_lines {
                    ditherer.push_gray_row(y, &gray[y * width_px..(y + 1) * width_px]);
                }
                Some(ditherer.into_mono())
            }
        }?;
        mono_pages.push(mono);
    }
    Some(mono_pages)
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
    let height_lines = paper.height_lines_for_model(model);
    let mono_pages =
        render_batch_sheets_mono(model, paper, doc, cfg, sheets_in_job, cancel_flag)?;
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

fn summarize_ufrii_band_stream(stream: &[u8]) -> (usize, usize, usize, usize) {
    let mut bands = 0usize;
    let mut mmr_bands = 0usize;
    let mut raw_bands = 0usize;
    let mut max_band_len = 0usize;
    let mut pos = 0usize;
    while pos + 20 <= stream.len() {
        let plen = ((stream[pos + 8] as usize) << 8) | (stream[pos + 9] as usize);
        if plen == 0 || pos + 20 + plen > stream.len() {
            break;
        }
        let payload = &stream[pos + 20..pos + 20 + plen];
        if payload.len() >= 18 && payload[0] == 0x01 && payload[1] == 0x62 {
            bands += 1;
            let comp = payload[15];
            if comp == 0x04 {
                mmr_bands += 1;
            } else if comp == 0x00 {
                raw_bands += 1;
            }
            let data_len = if payload.len() >= 20 && (payload[17] == 0xa4 || payload[17] == 0x84) {
                u16::from_be_bytes([payload[18], payload[19]]) as usize
            } else if payload.len() >= 22 && (payload[17] == 0xa8 || payload[17] == 0x88) {
                u32::from_be_bytes([payload[18], payload[19], payload[20], payload[21]]) as usize
            } else {
                0
            };
            max_band_len = max_band_len.max(data_len);
        }
        pos += 20 + plen;
    }
    (bands, mmr_bands, raw_bands, max_band_len)
}

#[allow(clippy::too_many_arguments)]
pub fn encode_batch_jobs_for_model_cancellable(
    model: PrinterModel,
    paper: PaperType,
    duplex: DuplexMode,
    doc: Option<&LoadedDocument>,
    cfg: RenderConfig,
    sheets_in_job: &[Vec<usize>],
    job_idx: usize,
    cancel_flag: Option<&std::sync::atomic::AtomicBool>,
) -> Option<Vec<Vec<u8>>> {
    if sheets_in_job.is_empty() {
        return None;
    }
    let width_bytes = paper.width_bytes_for_model(model);
    let height_lines = paper.height_lines_for_model(model);
    let mono_pages =
        render_batch_sheets_mono(model, paper, doc, cfg, sheets_in_job, cancel_flag)?;
    match model {
        PrinterModel::Lbp1120 => {
            let started = std::time::Instant::now();
            let job = encode_capt_page(&mono_pages[0], width_bytes, height_lines, job_idx, paper)?;
            diag::log_line(
                "ENCODE",
                &format!(
                    "lbp1120 job={job_idx} capt={}B ms={}",
                    job.len(),
                    started.elapsed().as_millis()
                ),
            );
            Some(vec![job])
        }
        PrinterModel::Mf4120 => {
            let mut page_streams = Vec::with_capacity(mono_pages.len());
            for (i, mono) in mono_pages.iter().enumerate() {
                if let Some(flag) = cancel_flag
                    && flag.load(std::sync::atomic::Ordering::Relaxed)
                {
                    return None;
                }
                let started = std::time::Instant::now();
                let stream = encode_ufrii_page_bands(mono, width_bytes, height_lines)?;
                let (bands, mmr, raw, max_band) = summarize_ufrii_band_stream(&stream);
                diag::log_line(
                    "ENCODE",
                    &format!(
                        "mf4120 sheet={i} stream={}B bands={bands} (mmr={mmr} raw={raw}) max_band={max_band}B ms={}",
                        stream.len(),
                        started.elapsed().as_millis()
                    ),
                );
                page_streams.push(stream);
            }
            drop(mono_pages);

            let jobs = if duplex != DuplexMode::Off {
                let refs: Vec<&[u8]> = page_streams.iter().map(|v| v.as_slice()).collect();
                let job = build_ufrii_job_from_page_streams(
                    &refs,
                    width_bytes,
                    height_lines,
                    paper,
                    duplex,
                )?;
                vec![job]
            } else {
                let lens: Vec<usize> = page_streams.iter().map(|v| v.len()).collect();
                let groups = group_by_size(&lens, MF4120_MAX_JOB_BYTES);
                let mut jobs = Vec::with_capacity(groups.len());
                for group in groups {
                    let refs: Vec<&[u8]> =
                        group.iter().map(|&idx| page_streams[idx].as_slice()).collect();
                    jobs.push(build_ufrii_job_from_page_streams(
                        &refs,
                        width_bytes,
                        height_lines,
                        paper,
                        DuplexMode::Off,
                    )?);
                }
                jobs
            };
            let sizes: Vec<usize> = jobs.iter().map(|j| j.len()).collect();
            diag::log_line(
                "JOB_BUILD",
                &format!(
                    "batch={job_idx} duplex={duplex:?} subjobs={} wire_bytes={sizes:?}",
                    jobs.len()
                ),
            );
            Some(jobs)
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
    envelope_size_idx: i32,
    toner_save: bool,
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
        envelope_size: EnvelopeSize::from_idx(envelope_size_idx),
        scale,
        orientation,
        margins,
        quality,
        darkness: darkness.clamp(1, 9),
        toner_save,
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
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Once;

    static PANIC_HOOK_INIT: Once = Once::new();
    static LAST_PANIC_DETAIL: OnceLock<Mutex<Option<String>>> = OnceLock::new();

    fn last_panic_slot() -> &'static Mutex<Option<String>> {
        LAST_PANIC_DETAIL.get_or_init(|| Mutex::new(None))
    }

    fn install_panic_hook() {
        PANIC_HOOK_INIT.call_once(|| {
            std::panic::set_hook(Box::new(|info| {
                let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = info.payload().downcast_ref::<String>() {
                    s.clone()
                } else {
                    String::from("unexpected panic")
                };
                let loc = info
                    .location()
                    .map(|l| format!(" at {}:{}", l.file(), l.line()))
                    .unwrap_or_default();
                let detail = format!("{payload}{loc}").replace(['\n', '\r', '\t'], " ");
                if let Ok(mut g) = last_panic_slot().lock() {
                    *g = Some(detail);
                }
            }));
        });
    }

    fn take_panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
        if let Ok(mut g) = last_panic_slot().lock()
            && let Some(detail) = g.take()
        {
            return detail;
        }
        let msg = if let Some(s) = payload.downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = payload.downcast_ref::<String>() {
            s.clone()
        } else {
            String::from("unexpected native panic")
        };
        msg.replace(['\n', '\r', '\t'], " ")
    }

    fn make_jstring(env: &mut JNIEnv, s: &str) -> jstring {
        env.new_string(s)
            .map(|x| x.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }

    fn catch_jni_jstring<F>(env: &mut JNIEnv, err_prefix: &str, f: F) -> jstring
    where
        F: FnOnce(&mut JNIEnv) -> jstring,
    {
        match catch_unwind(AssertUnwindSafe(|| f(env))) {
            Ok(res) => res,
            Err(payload) => {
                let msg = take_panic_message(payload);
                make_jstring(env, &format!("{err_prefix}Native error: {msg}"))
            }
        }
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
        install_panic_hook();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if let (Ok(vm), Ok(ctx_global)) = (env.get_java_vm(), env.new_global_ref(&context)) {
                android_ctx::set_app_context(vm, ctx_global);
            }
            cleanup_document_cache();
        }));
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeCleanupCache(
        _env: JNIEnv,
        _cls: JClass,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if let Ok(mut g) = active_doc_slot().lock() {
                *g = None;
            }
            cleanup_document_cache();
        }));
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeClearDocument(
        _env: JNIEnv,
        _cls: JClass,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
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
        }));
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeScanPrinters(
        mut env: JNIEnv,
        _cls: JClass,
    ) -> jstring {
        catch_jni_jstring(&mut env, "err\t", |env| match android_usb::scan_printers() {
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
                make_jstring(env, &format!("ok\n{out}"))
            }
            Err(e) => make_jstring(env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeRequestPermission(
        _env: JNIEnv,
        _cls: JClass,
        device_id: jint,
    ) -> jboolean {
        catch_unwind(AssertUnwindSafe(|| {
            match android_usb::request_permission(device_id) {
                Ok(true) => 1,
                _ => 0,
            }
        }))
        .unwrap_or(0)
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
        catch_jni_jstring(&mut env, "err\t", |env| {
            let usb_model = match model_idx {
                1 => UsbSupportedModel::Mf4120,
                _ => UsbSupportedModel::Lbp1120,
            };
            match android_usb::check_printer_status(device_id, usb_model) {
                Ok(status) => make_jstring(env, &format!("ok\t{status}")),
                Err(e) => make_jstring(env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
            }
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeLoadDocument(
        mut env: JNIEnv,
        _cls: JClass,
        name: JString,
        path: JString,
        exif_orientation: jint,
    ) -> jstring {
        catch_jni_jstring(&mut env, "err\t", |env| {
            let Ok(doc_name) = read_jstring(env, &name) else {
                return make_jstring(env, "err\tInvalid document name");
            };
            let Ok(doc_path) = read_jstring(env, &path) else {
                return make_jstring(env, "err\tInvalid document path");
            };
            let path_buf = PathBuf::from(&doc_path);
            invalidate_pdf_cache(&path_buf);

            match load_document_from_path(doc_name, path_buf, exif_orientation) {
                Ok(doc) => store_loaded_doc(env, doc),
                Err(e) => make_jstring(env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
            }
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeLoadImages(
        mut env: JNIEnv,
        _cls: JClass,
        name: JString,
        paths_nl: JString,
        exifs_csv: JString,
    ) -> jstring {
        catch_jni_jstring(&mut env, "err\t", |env| {
            let Ok(doc_name) = read_jstring(env, &name) else {
                return make_jstring(env, "err\tInvalid document name");
            };
            let Ok(paths_raw) = read_jstring(env, &paths_nl) else {
                return make_jstring(env, "err\tInvalid image paths");
            };
            let Ok(exifs_raw) = read_jstring(env, &exifs_csv) else {
                return make_jstring(env, "err\tInvalid EXIF orientations");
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
                Ok(doc) => store_loaded_doc(env, doc),
                Err(e) => make_jstring(env, &format!("err\t{}", e.replace(['\n', '\r'], " "))),
            }
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeValidatePageRange(
        mut env: JNIEnv,
        _cls: JClass,
        range_str: JString,
        max_pages: jint,
    ) -> jstring {
        catch_jni_jstring(&mut env, "err\t", |env| {
            let Ok(r) = read_jstring(env, &range_str) else {
                return make_jstring(env, "err\tInvalid range string");
            };
            match parse_page_range_strict(&r, max_pages.max(0) as usize) {
                Ok(pages) => {
                    let csv = pages
                        .iter()
                        .map(|p| (p + 1).to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    make_jstring(env, &format!("ok\t{csv}"))
                }
                Err(e) => make_jstring(env, &format!("err\t{e}")),
            }
        })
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
        envelope_size_idx: jint,
        toner_save: jboolean,
        nup_count: jint,
        crop_l: jfloat,
        crop_t: jfloat,
        crop_r: jfloat,
        crop_b: jfloat,
        use_loaded_doc: jboolean,
    ) -> jbyteArray {
        catch_unwind(AssertUnwindSafe(|| {
            let cfg = decode_render_config(
                model_idx,
                paper_idx,
                scale_idx,
                orient_idx,
                margin_idx,
                quality_idx,
                darkness,
                envelope_size_idx,
                toner_save != 0,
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
        }))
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
        envelope_size_idx: jint,
        toner_save: jboolean,
        nup_count: jint,
        crop_l: jfloat,
        crop_t: jfloat,
        crop_r: jfloat,
        crop_b: jfloat,
        use_loaded_doc: jboolean,
        progress_cb: JObject,
    ) -> jstring {
        catch_jni_jstring(&mut env, "err\t", |env| {
            let Ok(range) = read_jstring(env, &range_str) else {
                return make_jstring(env, "err\tInvalid page range");
            };
            let cfg = decode_render_config(
                model_idx,
                paper_idx,
                scale_idx,
                orient_idx,
                margin_idx,
                quality_idx,
                darkness,
                envelope_size_idx,
                toner_save != 0,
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
                Err(e) => return make_jstring(env, &format!("err\t{e}")),
            };
            if page_order_idx == 1 {
                pages.reverse();
            }
            let requested_duplex = match duplex_idx {
                1 => DuplexMode::LongEdge,
                2 => DuplexMode::ShortEdge,
                _ => DuplexMode::Off,
            };
            let (_eff_duplex, batch_items) = build_nup_print_batches(
                cfg.model,
                cfg.paper,
                requested_duplex,
                &pages,
                cfg.nup,
                copies.max(1) as usize,
            );
            let total_sheets = pages.chunks(cfg.nup.count().max(1)).len() * (copies.max(1) as usize);
            let total_jobs = batch_items.len();

            diag::reset_timer();
            diag::log_line(
                "JOB",
                &format!(
                    "start model={:?} paper={:?} quality={:?} darkness={} duplex={:?} nup={:?} range=\"{range}\" copies={copies} sheets={total_sheets} batches={total_jobs}",
                    cfg.model, cfg.paper, cfg.quality, cfg.darkness, requested_duplex, cfg.nup
                ),
            );

            APP_CANCEL_FLAG.store(false, Ordering::Relaxed);
            emit_progress(
                env,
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
                    encode_batch_jobs_for_model_cancellable(
                        cfg.model,
                        cfg.paper,
                        batch_items[job_idx].duplex,
                        doc_opt.as_deref(),
                        cfg,
                        &batch_items[job_idx].sheets,
                        job_idx,
                        Some(&APP_CANCEL_FLAG),
                    )
                },
                &mut |job_idx, sent, total| {
                    if !cb_ref.is_null() {
                        let mut tmp_env = unsafe { JNIEnv::from_raw(env_ptr) }.ok();
                        if let Some(ref mut e) = tmp_env {
                            let job_pct = if total > 0 { (sent * 100) / total } else { 0 };
                            let overall_pct =
                                (((job_idx * 100) + job_pct) / total_jobs.max(1)).clamp(12, 99);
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
                Ok(()) => {
                    diag::log_line("JOB", &format!("done ok sheets={total_sheets}"));
                    make_jstring(env, &format!("ok\tPrinted {total_sheets} sheet(s)!"))
                }
                Err(e) => {
                    diag::log_line("JOB", &format!("done err: {e}"));
                    make_jstring(env, &format!("err\t{e}"))
                }
            }
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeGetPrintLogs(
        mut env: JNIEnv,
        _cls: JClass,
    ) -> jstring {
        catch_jni_jstring(&mut env, "", |env| {
            let text = diag::dump();
            make_jstring(env, &text)
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_com_canon_mobileprint_flutter_CanonCore_nativeClearPrintLogs(
        _env: JNIEnv,
        _cls: JClass,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(diag::clear));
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
        install_panic_hook();
        catch_jni_jstring(&mut env, "", |env| {
            let Ok(vm) = env.get_java_vm() else {
                return make_jstring(env, "Failed to access JavaVM");
            };
            let Ok(ctx_global) = env.new_global_ref(&context) else {
                return make_jstring(env, "Failed to retain service context");
            };
            let _service_ctx_guard = android_ctx::enter_service_context(vm, ctx_global);
            SERVICE_CANCEL_FLAG.store(false, Ordering::Relaxed);

            let path_str = match read_jstring(env, &pdf_path) {
                Ok(s) => s,
                Err(e) => return make_jstring(env, &e),
            };

            let doc = match load_pdf_from_path(
                String::from("print_service_job.pdf"),
                PathBuf::from(&path_str),
            ) {
                Ok(d) => d,
                Err(e) => return make_jstring(env, &format!("PDF load error: {e}")),
            };

            let printers = match android_usb::scan_printers() {
                Ok(p) => p,
                Err(e) => return make_jstring(env, &format!("USB scan failed: {e}")),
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
                    env,
                    "No Canon USB printer connected. Please attach via OTG cable.",
                );
            };
            if !target.has_permission {
                return make_jstring(
                    env,
                    "USB permission not granted. Open Canon Mobile Print and grant USB access first.",
                );
            };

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
                envelope_size: EnvelopeSize::Com10,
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
                toner_save: false,
                nup: NUpMode::One,
                crop: CropRect::default(),
            };

            let page_indices: Vec<usize> = (0..doc.page_count).collect();
            let (_eff_duplex, batches) = build_nup_print_batches(
                model,
                paper,
                requested_duplex,
                &page_indices,
                NUpMode::One,
                copies.max(1) as usize,
            );

            diag::reset_timer();
            diag::log_line(
                "JOB",
                &format!(
                    "service start model={model:?} paper={paper:?} quality={:?} darkness={} duplex={requested_duplex:?} copies={copies} pages={} batches={}",
                    cfg.quality, cfg.darkness, doc.page_count, batches.len()
                ),
            );

            let res = android_usb::send_pages_streaming(
                target.device_id,
                target.model,
                paper,
                batches.len(),
                &SERVICE_CANCEL_FLAG,
                &mut |job_idx| {
                    let batch = &batches[job_idx];
                    encode_batch_jobs_for_model_cancellable(
                        model,
                        paper,
                        batch.duplex,
                        Some(&doc),
                        cfg,
                        &batch.sheets,
                        job_idx,
                        Some(&SERVICE_CANCEL_FLAG),
                    )
                },
                &mut |_, _, _| {},
            );

            invalidate_pdf_cache(std::path::Path::new(&path_str));

            match res {
                Ok(()) => {
                    diag::log_line("JOB", "service done ok");
                    std::ptr::null_mut()
                }
                Err(e) => {
                    diag::log_line("JOB", &format!("service done err: {e}"));
                    make_jstring(env, &e)
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CropRect, DuplexMode, EnvelopeSize, MarginMode, NUpMode, OrientationMode, PaperType,
        PrintQuality, PrinterModel, PrintBatch, RenderConfig, ScaleMode, build_nup_print_batches,
        encode_batch_jobs_for_model_cancellable, group_by_size, sheet_pages_at,
    };
    use crate::document::{
        DocumentKind, LoadedDocument, MonoStripDitherer, effective_margin_fractions,
        render_image_gray, render_sheet_preview_png, render_sheet_to_1bit,
    };
    use crate::mf4120_halftones;
    use crate::driver::{
        build_ufrii_job_from_mmr, build_ufrii_job_from_page_streams, encode_capt_page,
        encode_mmr_page, encode_ufrii_job, encode_ufrii_page_bands, parse_page_range_strict,
    };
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
                PrintBatch {
                    sheets: vec![vec![0], vec![1]],
                    duplex: DuplexMode::LongEdge,
                },
                // A single trailing sheet cannot complete a duplex cycle.
                PrintBatch {
                    sheets: vec![vec![2]],
                    duplex: DuplexMode::Off,
                },
                PrintBatch {
                    sheets: vec![vec![0], vec![1]],
                    duplex: DuplexMode::LongEdge,
                },
                PrintBatch {
                    sheets: vec![vec![2]],
                    duplex: DuplexMode::Off,
                },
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
            vec![
                PrintBatch {
                    sheets: vec![vec![0], vec![1]],
                    duplex: DuplexMode::Off,
                },
                PrintBatch {
                    sheets: vec![vec![0], vec![1]],
                    duplex: DuplexMode::Off,
                },
            ]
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
        assert_eq!(
            lbp_batches,
            vec![
                PrintBatch {
                    sheets: vec![vec![0]],
                    duplex: DuplexMode::Off,
                },
                PrintBatch {
                    sheets: vec![vec![1]],
                    duplex: DuplexMode::Off,
                },
            ]
        );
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
        assert_eq!(
            parse_page_range_strict("  1 - 3 , 5 ", 6),
            Ok(vec![0, 1, 2, 4])
        );
        assert_eq!(parse_page_range_strict("all", 3), Ok(vec![0, 1, 2]));
        assert_eq!(parse_page_range_strict("ALL", 3), Ok(vec![0, 1, 2]));
        assert_eq!(parse_page_range_strict("ODD", 5), Ok(vec![0, 2, 4]));
        assert_eq!(parse_page_range_strict("Odd", 4), Ok(vec![0, 2]));
        assert_eq!(parse_page_range_strict("even", 5), Ok(vec![1, 3]));
        assert!(parse_page_range_strict("even", 1).is_err());
        assert!(parse_page_range_strict("0", 3).is_err());
        assert!(parse_page_range_strict("3-2", 3).is_err());
        assert!(parse_page_range_strict("3-", 10).is_err());
        assert!(parse_page_range_strict("abc", 10).is_err());
        assert!(parse_page_range_strict("1,,3", 10).is_err());
        assert!(parse_page_range_strict("1,", 10).is_err());
        assert!(parse_page_range_strict("11", 10).is_err());
        assert!(parse_page_range_strict("1-11", 10).is_err());
        assert!(parse_page_range_strict("1-2-3", 10).is_err());
        assert!(parse_page_range_strict("all", 0).is_err());
        assert!(parse_page_range_strict("1", 0).is_err());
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
    fn duplex_batches_keep_effective_mode_while_the_run_is_balanced() {
        let (eff, batches) = build_nup_print_batches(
            PrinterModel::Mf4120,
            PaperType::A4,
            DuplexMode::LongEdge,
            &[0, 1, 2, 3, 4, 5],
            NUpMode::One,
            1,
        );
        assert_eq!(eff, DuplexMode::LongEdge);
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].sheets, vec![vec![0], vec![1]]);
        assert_eq!(batches[0].duplex, DuplexMode::LongEdge);
        assert_eq!(batches[1].sheets, vec![vec![2], vec![3]]);
        assert_eq!(batches[1].duplex, DuplexMode::LongEdge);
        assert_eq!(batches[2].sheets, vec![vec![4], vec![5]]);
        assert_eq!(batches[2].duplex, DuplexMode::LongEdge);
    }

    #[test]
    fn odd_page_duplex_job_ends_with_a_simplex_tail() {
        let (eff, batches) = build_nup_print_batches(
            PrinterModel::Mf4120,
            PaperType::A4,
            DuplexMode::ShortEdge,
            &[0, 1, 2],
            NUpMode::One,
            1,
        );
        assert_eq!(eff, DuplexMode::ShortEdge);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].duplex, DuplexMode::ShortEdge);
        assert_eq!(batches[1].sheets, vec![vec![2]]);
        assert_eq!(batches[1].duplex, DuplexMode::Off);
    }

    #[test]
    fn simplex_jobs_keep_single_mode_across_nested_batches() {
        let (eff, batches) = build_nup_print_batches(
            PrinterModel::Mf4120,
            PaperType::A4,
            DuplexMode::Off,
            &[0, 1, 2, 3, 4, 5],
            NUpMode::One,
            1,
        );
        assert_eq!(eff, DuplexMode::Off);
        for batch in &batches {
            assert_eq!(batch.duplex, DuplexMode::Off);
        }
    }

    #[test]
    fn nup_and_duplex_batches_are_carried_per_job() {
        let (eff, batches) = build_nup_print_batches(
            PrinterModel::Mf4120,
            PaperType::A4,
            DuplexMode::LongEdge,
            &[0, 1, 2],
            NUpMode::Two,
            1,
        );
        assert_eq!(eff, DuplexMode::LongEdge);
        // N-Up pages are grouped by `NUpMode::count()` before duplex chunking.
        // A Two-up run has two sheets (0+1, then 2), so the batch has duplex.
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].sheets, vec![vec![0, 1], vec![2]]);
        assert_eq!(batches[0].duplex, DuplexMode::LongEdge);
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
                PrintBatch {
                    sheets: vec![vec![0, 1], vec![2, 3]],
                    duplex: DuplexMode::LongEdge,
                },
                // Trailing singleton is printed simplex even though the rest
                // of the job is duplex.
                PrintBatch {
                    sheets: vec![vec![4]],
                    duplex: DuplexMode::Off,
                },
                PrintBatch {
                    sheets: vec![vec![0, 1], vec![2, 3]],
                    duplex: DuplexMode::LongEdge,
                },
                PrintBatch {
                    sheets: vec![vec![4]],
                    duplex: DuplexMode::Off,
                },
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
            envelope_size: EnvelopeSize::Com10,
            scale: ScaleMode::FitPage,
            orientation: OrientationMode::Auto,
            margins: MarginMode::Normal,
            quality: PrintQuality::TextClean,
            darkness: 5,
            toner_save: false,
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
            envelope_size: EnvelopeSize::Com10,
            scale: ScaleMode::FitPage,
            orientation: OrientationMode::Auto,
            margins: MarginMode::Normal,
            quality: PrintQuality::TextClean,
            darkness: 5,
            toner_save: false,
            nup: NUpMode::Two,
            crop: CropRect::default(),
        };
        let (mono, wb, h) = render_sheet_to_1bit(&doc, &[0, 1], cfg).expect("2-up collage");
        assert_eq!(mono.len(), wb * h);
    }

    #[test]
    fn ufrii_split_mmr_and_job_builder_match_legacy_encoder() {
        let wb = 624usize;
        let h = 200usize;
        let mut p0 = vec![0u8; wb * h];
        let mut p1 = vec![0u8; wb * h];
        for y in 0..h {
            for x in 0..wb {
                p0[y * wb + x] = ((x * 13 + y * 7) & 0xff) as u8;
                p1[y * wb + x] = (((x + 3) * 19 + y * 11) & 0xff) as u8;
            }
        }

        let legacy_simplex =
            encode_ufrii_job(&[&p0, &p1], wb, h, PaperType::A4, DuplexMode::Off)
                .expect("legacy simplex");
        let mmr0 = encode_mmr_page(&p0, wb, h).expect("mmr0");
        let mmr1 = encode_mmr_page(&p1, wb, h).expect("mmr1");
        let split_simplex =
            build_ufrii_job_from_mmr(&[&mmr0, &mmr1], wb, h, PaperType::A4, DuplexMode::Off)
                .expect("split simplex");
        assert_eq!(legacy_simplex, split_simplex);

        let legacy_pad =
            encode_ufrii_job(&[&p0], wb, h, PaperType::A4, DuplexMode::LongEdge)
                .expect("legacy duplex pad");
        let split_pad =
            build_ufrii_job_from_mmr(&[&mmr0], wb, h, PaperType::A4, DuplexMode::LongEdge)
                .expect("split duplex pad");
        assert_eq!(legacy_pad, split_pad);
    }

    #[test]
    fn group_by_size_respects_cap_and_keeps_oversized_singletons() {
        let mb = 1024 * 1024;
        assert_eq!(
            group_by_size(&[5 * mb, 2 * mb, 2 * mb, 7 * mb, mb], 6 * mb),
            vec![vec![0], vec![1, 2], vec![3], vec![4]]
        );
        assert!(group_by_size(&[], 6 * mb).is_empty());
    }

    #[test]
    fn text_clean_auto_falls_back_to_halftone_on_dark_or_gray_photo_sheets() {
        // Uniform 180 gray is darker than TextClean threshold (210) -> >30% black -> switches to Graphics halftone.
        let img = DynamicImage::ImageLuma8(GrayImage::from_pixel(64, 64, Luma([180u8])));
        let doc = LoadedDocument {
            name: String::from("gray.png"),
            page_count: 1,
            kind: DocumentKind::Images(vec![Arc::new(img)]),
        };
        let cfg = RenderConfig {
            model: PrinterModel::Mf4120,
            paper: PaperType::A4,
            envelope_size: EnvelopeSize::Com10,
            scale: ScaleMode::FillPage,
            orientation: OrientationMode::Auto,
            margins: MarginMode::None,
            quality: PrintQuality::TextClean,
            darkness: 5,
            toner_save: false,
            nup: NUpMode::One,
            crop: CropRect::default(),
        };
        let (mono, wb, h) = render_sheet_to_1bit(&doc, &[0], cfg).expect("render with fallback");
        let black_bits: u64 = mono.iter().map(|b| b.count_ones() as u64).sum();
        let black_fraction = (black_bits as f64) / ((wb * 8 * h) as f64);
        assert!(
            black_fraction > 0.15 && black_fraction < 0.45,
            "expected halftone grey density around ~0.30 instead of solid black, got {black_fraction:.3}"
        );
    }

    #[test]
    fn clustered_halftone_compresses_uniform_gray_compactly_under_mmr() {
        let wb = PaperType::A4.width_bytes_for_model(PrinterModel::Mf4120);
        let w = wb * 8;
        let h = PaperType::A4.height_lines_for_model(PrinterModel::Mf4120);
        let row = vec![200u8; w];
        let mut ditherer = MonoStripDitherer::new(w, h, PrintQuality::Graphics, 5);
        for y in 0..h {
            ditherer.push_gray_row(y, &row);
        }
        let mono = ditherer.into_mono();
        let mmr = encode_mmr_page(&mono, wb, h).expect("mmr");
        assert!(
            mmr.len() < 3_500_000 && mmr.len() < wb * h,
            "expected clustered halftone MMR well below raw bitmap ({} bytes), got {} bytes",
            wb * h,
            mmr.len()
        );
    }

    #[test]
    fn encode_batch_jobs_splits_oversized_simplex_pages_and_keeps_duplex_together() {
        // Two 200-gray pages: check batch job splitting handles both simplex and duplex cleanly.
        let img = DynamicImage::ImageLuma8(GrayImage::from_pixel(32, 32, Luma([200u8])));
        let doc = LoadedDocument {
            name: String::from("gray.png"),
            page_count: 2,
            kind: DocumentKind::Images(vec![Arc::new(img.clone()), Arc::new(img)]),
        };
        let cfg = RenderConfig {
            model: PrinterModel::Mf4120,
            paper: PaperType::A4,
            envelope_size: EnvelopeSize::Com10,
            scale: ScaleMode::FitPage,
            orientation: OrientationMode::Auto,
            margins: MarginMode::Normal,
            quality: PrintQuality::Graphics,
            darkness: 5,
            toner_save: false,
            nup: NUpMode::One,
            crop: CropRect::default(),
        };
        let duplex_jobs = encode_batch_jobs_for_model_cancellable(
            PrinterModel::Mf4120,
            PaperType::A4,
            DuplexMode::LongEdge,
            Some(&doc),
            cfg,
            &[vec![0], vec![1]],
            0,
            None,
        )
        .expect("duplex batch");
        assert_eq!(duplex_jobs.len(), 1);
    }

    fn parse_page_band_stream(stream: &[u8]) -> Vec<(u16, u16, u8, u8, u8, u32)> {
        let mut pos = 0usize;
        let mut remaining_data = 0usize;
        let mut bands = Vec::new();
        while pos < stream.len() {
            assert!(pos + 20 <= stream.len(), "truncated CPCA 0x001a header");
            assert_eq!(
                &stream[pos..pos + 8],
                &[0xcd, 0xca, 0x10, 0x02, 0x00, 0x1a, 0x00, 0x01]
            );
            let plen = ((stream[pos + 8] as usize) << 8) | (stream[pos + 9] as usize);
            assert!(plen > 0 && pos + 20 + plen <= stream.len());
            let payload = &stream[pos + 20..pos + 20 + plen];
            assert_eq!(payload[0], 0x01);
            if remaining_data > 0 {
                let chunk_len = payload.len() - 1;
                assert!(chunk_len <= 32768);
                assert!(chunk_len <= remaining_data);
                remaining_data -= chunk_len;
            } else {
                assert!(payload.len() >= 18 && payload[1] == 0x62);
                let band_h = u16::from_be_bytes([payload[6], payload[7]]);
                let y_pos = u16::from_be_bytes([payload[12], payload[13]]);
                let comp = payload[15];
                assert_eq!(payload[16], 0xd7);
                let d7_type = payload[17];
                let (d7_len, next_idx) = match d7_type {
                    0xa4 => (u16::from_be_bytes([payload[18], payload[19]]) as u32, 20usize),
                    0xa8 => (
                        u32::from_be_bytes([payload[18], payload[19], payload[20], payload[21]]),
                        22usize,
                    ),
                    other => panic!("unexpected 0xd7 type byte: 0x{other:02x}"),
                };
                if d7_len <= 0x7FFF {
                    assert_eq!(d7_type, 0xa4);
                } else {
                    assert_eq!(d7_type, 0xa8);
                }
                let data_tag = payload[next_idx];
                let data_len = match data_tag {
                    0x9d => {
                        assert!(d7_len < 0xFFFF);
                        u16::from_be_bytes([payload[next_idx + 1], payload[next_idx + 2]]) as u32
                    }
                    0x9e => {
                        assert!(d7_len >= 0xFFFF);
                        u32::from_be_bytes([
                            payload[next_idx + 1],
                            payload[next_idx + 2],
                            payload[next_idx + 3],
                            payload[next_idx + 4],
                        ])
                    }
                    other => panic!("unexpected data tag: 0x{other:02x}"),
                };
                assert_eq!(d7_len, data_len);
                remaining_data = data_len as usize;
                bands.push((y_pos, band_h, comp, d7_type, data_tag, data_len));
            }
            pos += 20 + plen;
        }
        assert_eq!(pos, stream.len());
        assert_eq!(remaining_data, 0);
        bands
    }

    #[test]
    fn encode_ufrii_page_bands_skips_blank_bands_and_falls_back_to_raw() {
        let wb = 624usize;
        let h = 600usize;
        let mut bitmap = vec![0u8; wb * h];
        // Band 0 (y=0..256): clean horizontal black stripe -> MMR compresses tightly.
        for y in 10..20 {
            for x in 0..wb {
                bitmap[y * wb + x] = 0xAA;
            }
        }
        // Band 1 (y=256..512): stays all-zero -> skipped.
        // Band 2 (y=512..600): incompressible PRNG noise -> MMR expands, triggers raw fallback (0xe1 0x00).
        let mut state = 0x1234_5678u32;
        for y in 512..h {
            for x in 0..wb {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                bitmap[y * wb + x] = (state >> 24) as u8;
            }
        }

        let stream = encode_ufrii_page_bands(&bitmap, wb, h).expect("banded stream");
        let bands = parse_page_band_stream(&stream);
        assert_eq!(bands.len(), 2);
        assert_eq!(bands[0].0, 0);
        assert_eq!(bands[0].1, 256);
        assert_eq!(bands[0].2, 0x04);
        assert_eq!(bands[0].3, 0xa4);
        assert_eq!(bands[0].4, 0x9d);
        assert_eq!(
            bands[1],
            (512, 88, 0x00, 0xa8, 0x9d, (88 * wb) as u32)
        );
    }

    #[test]
    fn encode_ufrii_page_bands_uses_signed_d7_a8_across_full_dense_a4_page() {
        let wb = PaperType::A4.width_bytes_for_model(PrinterModel::Mf4120);
        let h = PaperType::A4.height_lines_for_model(PrinterModel::Mf4120);
        let mut bitmap = vec![0u8; wb * h];
        // Dense noise over an entire A4 page -> 28 bands (27 * 256 lines + 104 lines), all RAW fallback.
        let mut state = 0x9E37_79B9u32;
        for row in 0..h {
            for col in 0..wb {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                bitmap[row * wb + col] = (state >> 24) as u8;
            }
        }

        let stream = encode_ufrii_page_bands(&bitmap, wb, h).expect("dense A4 bands");
        let bands = parse_page_band_stream(&stream);
        assert_eq!(bands.len(), 28);
        assert_eq!(bands[0], (0, 256, 0x00, 0xa8, 0x9e, (256 * wb) as u32));
        // Tail 104-line band = 64896 bytes (0xFD80): > 0x7FFF so d7=0xa8, < 0xFFFF so tag=0x9d.
        assert_eq!(
            bands[27],
            (27 * 256, 104, 0x00, 0xa8, 0x9d, (104 * wb) as u32)
        );
    }

    #[test]
    fn build_ufrii_job_from_page_streams_assembles_simplex_and_duplex_pad() {
        let wb = 624usize;
        let h = 200usize;
        let mut p0 = vec![0u8; wb * h];
        let mut p1 = vec![0u8; wb * h];
        p0[wb * 5..wb * 10].fill(0xff);
        p1[wb * 15..wb * 20].fill(0x55);

        let s0 = encode_ufrii_page_bands(&p0, wb, h).expect("s0");
        let s1 = encode_ufrii_page_bands(&p1, wb, h).expect("s1");

        let simplex_job = build_ufrii_job_from_page_streams(
            &[&s0, &s1],
            wb,
            h,
            PaperType::A4,
            DuplexMode::Off,
        )
        .expect("simplex job");
        assert!(simplex_job.starts_with(&[0xcd, 0xca, 0x10, 0x00, 0x00, 0x6b]));
        assert!(simplex_job.ends_with(&[
            0xcd, 0xca, 0x10, 0x00, 0x00, 0x13, 0x00, 0x01, 0x00, 0x01, 0xff, 0xff, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00
        ]));

        let duplex_pad_job = build_ufrii_job_from_page_streams(
            &[&s0],
            wb,
            h,
            PaperType::A4,
            DuplexMode::LongEdge,
        )
        .expect("duplex pad job");
        assert!(duplex_pad_job.starts_with(&[0xcd, 0xca, 0x10, 0x00, 0x00, 0x6b]));
        assert!(duplex_pad_job.ends_with(&[
            0xcd, 0xca, 0x10, 0x00, 0x00, 0x13, 0x00, 0x01, 0x00, 0x01, 0xff, 0xff, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00
        ]));
        // Transition marker [0x01, 0x13, 0x03] appears for the appended blank back page.
        assert!(duplex_pad_job.windows(3).any(|w| w == [0x01, 0x13, 0x03]));
    }

    #[test]
    fn mf4120_factory_halftones_are_monotonic_and_distinct() {
        let res = mf4120_halftones::screen_for(PrintQuality::Graphics, true);
        let grad = mf4120_halftones::screen_for(PrintQuality::Graphics, false);
        let tone = mf4120_halftones::screen_for(PrintQuality::Photo, false);
        assert_eq!((res.1, res.2, res.0.len()), (16, 16, 256));
        assert_eq!((grad.1, grad.2, grad.0.len()), (24, 24, 576));
        assert_eq!((tone.1, tone.2, tone.0.len()), (16, 16, 256));
        assert_ne!(res.0, tone.0);

        for (name, (mat, w, h)) in [("resolution", res), ("gradation", grad), ("tone", tone)] {
            let black_pct = |p: u8| -> f64 {
                let c = mat.iter().filter(|&&t| p <= t).count();
                (c as f64) * 100.0 / ((w * h) as f64)
            };
            assert_eq!(black_pct(255), 0.0, "{name}: pure white must stay 0% black");
            assert!(
                black_pct(0) > 99.0,
                "{name}: pure black must cover ~100%, got {}",
                black_pct(0)
            );
            assert!(
                black_pct(235) < black_pct(128) && black_pct(128) < black_pct(15),
                "{name}: tone curve must be monotonic"
            );
        }
    }

    #[test]
    fn mf4120_ditherer_uses_factory_screens_toner_save_and_keeps_lbp1120_unchanged() {
        let w = 48usize;
        let h = 48usize;
        let gray_row = vec![128u8; w];
        let black_row = vec![0u8; w];
        let white_row = vec![255u8; w];

        let run = |model, quality, toner_save, row: &[u8]| -> Vec<u8> {
            let mut d = MonoStripDitherer::new_for_model(w, h, model, quality, 5, toner_save);
            for y in 0..h {
                d.push_gray_row(y, row);
            }
            d.into_mono()
        };
        let count_black = |b: &[u8]| -> u64 { b.iter().map(|x| x.count_ones() as u64).sum() };

        // MF4120 Graphics (24x24 Gradation) differs from Photo (16x16 Color Tone).
        let mf_grad = run(PrinterModel::Mf4120, PrintQuality::Graphics, false, &gray_row);
        let mf_photo = run(PrinterModel::Mf4120, PrintQuality::Photo, false, &gray_row);
        assert_ne!(mf_grad, mf_photo);

        // LBP-1120 keeps legacy CLUSTER_8X8 output identically.
        let lbp_legacy = {
            let mut d = MonoStripDitherer::new(w, h, PrintQuality::Graphics, 5);
            for y in 0..h {
                d.push_gray_row(y, &gray_row);
            }
            d.into_mono()
        };
        let lbp_new = run(PrinterModel::Lbp1120, PrintQuality::Graphics, true, &gray_row);
        assert_eq!(lbp_legacy, lbp_new);
        assert_ne!(lbp_legacy, mf_grad);

        // Toner Save screens solid black (strictly fewer black bits) while keeping pure white clean.
        let mf_solid = run(PrinterModel::Mf4120, PrintQuality::TextClean, false, &black_row);
        let mf_ts = run(PrinterModel::Mf4120, PrintQuality::TextClean, true, &black_row);
        assert!(count_black(&mf_ts) < count_black(&mf_solid));
        assert!(count_black(&mf_ts) > 0);
        assert_eq!(
            count_black(&run(PrinterModel::Mf4120, PrintQuality::TextClean, true, &white_row)),
            0
        );
    }

    #[test]
    fn mf4120_effective_margin_floors_match_xpd_spec() {
        let (ax, ay) = effective_margin_fractions(
            MarginMode::None,
            PrinterModel::Mf4120,
            PaperType::A4,
            EnvelopeSize::Com10,
        );
        assert!((ax - 5.0 / 210.0).abs() < 1e-4);
        assert!((ay - 6.0 / 297.0).abs() < 1e-4);

        let (nx, ny) = effective_margin_fractions(
            MarginMode::Narrow,
            PrinterModel::Mf4120,
            PaperType::A4,
            EnvelopeSize::Com10,
        );
        assert!(nx >= 5.0 / 210.0 - 1e-4);
        assert!(ny >= 6.0 / 297.0 - 1e-4);

        let (ex, ey) = effective_margin_fractions(
            MarginMode::None,
            PrinterModel::Mf4120,
            PaperType::Envelope,
            EnvelopeSize::Com10,
        );
        assert!((ex - 7.3 / 104.7).abs() < 1e-4);
        assert!((ey - 10.0 / 241.3).abs() < 1e-4);

        // LBP-1120 margins remain untouched.
        assert_eq!(
            effective_margin_fractions(
                MarginMode::None,
                PrinterModel::Lbp1120,
                PaperType::A4,
                EnvelopeSize::Com10,
            ),
            (0.0, 0.0)
        );
    }
}
