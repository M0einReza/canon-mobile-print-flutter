//! Document loading, Android `PdfRenderer` JNI bridge, image decoding,
//! layout transforms (scale/orientation/margins/N-Up), quality/darkness tuning,
//! and PNG preview generation.

use crate::diag;
use crate::driver::{EnvelopeSize, PaperType, PrinterModel, mf4120_hw_margin_fractions};
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, GenericImageView, ImageEncoder, codecs::png::PngEncoder};
#[cfg(target_os = "android")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
#[cfg(target_os = "android")]
use std::sync::atomic::Ordering;

/// Set to `false` to undo mid-render cancellation checks during PDF strip rendering.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const CHECK_RENDER_CANCEL: bool = true;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleMode {
    FitPage,
    FillPage,
    ActualSize,
}

impl ScaleMode {
    pub fn label(self) -> &'static str {
        match self {
            ScaleMode::FitPage => "Fit",
            ScaleMode::FillPage => "Fill",
            ScaleMode::ActualSize => "Actual",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrientationMode {
    Auto,
    Portrait,
    Landscape,
}

impl OrientationMode {
    pub fn label(self) -> &'static str {
        match self {
            OrientationMode::Auto => "Auto",
            OrientationMode::Portrait => "Portrait",
            OrientationMode::Landscape => "Landscape",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarginMode {
    Normal,
    Narrow,
    None,
}

impl MarginMode {
    pub fn label(self) -> &'static str {
        match self {
            MarginMode::Normal => "Normal",
            MarginMode::Narrow => "Narrow",
            MarginMode::None => "None",
        }
    }

    pub fn margin_fraction(self) -> f32 {
        match self {
            MarginMode::Normal => 0.045,
            MarginMode::Narrow => 0.02,
            MarginMode::None => 0.0,
        }
    }
}

/// Effective `(x_fraction, y_fraction)` margins; clamps `MF4120` to `MF4100ZK.XPD` hardware floor.
pub fn effective_margin_fractions(
    margins: MarginMode,
    model: PrinterModel,
    paper: PaperType,
    envelope_size: EnvelopeSize,
) -> (f32, f32) {
    let base = margins.margin_fraction();
    if model != PrinterModel::Mf4120 {
        return (base, base);
    }
    let (hw_x, hw_y) = mf4120_hw_margin_fractions(paper, envelope_size);
    match margins {
        MarginMode::None => (hw_x, hw_y),
        MarginMode::Narrow | MarginMode::Normal => (base.max(hw_x), base.max(hw_y)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintQuality {
    TextClean,
    Graphics,
    Photo,
}

impl PrintQuality {
    pub fn label(self) -> &'static str {
        match self {
            PrintQuality::TextClean => "Text",
            PrintQuality::Graphics => "Graphics",
            PrintQuality::Photo => "Photo",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOrder {
    Forward,
    Reverse,
}

impl PageOrder {
    pub fn label(self) -> &'static str {
        match self {
            PageOrder::Forward => "Forward",
            PageOrder::Reverse => "Reverse",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NUpMode {
    One = 1,
    Two = 2,
    Four = 4,
}

impl NUpMode {
    pub fn count(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            NUpMode::One => "1-in-1",
            NUpMode::Two => "2-in-1",
            NUpMode::Four => "4-in-1",
        }
    }

    pub fn actual_size_factor(self) -> f32 {
        match self {
            NUpMode::One => 1.0,
            NUpMode::Two => std::f32::consts::FRAC_1_SQRT_2,
            NUpMode::Four => 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Default for CropRect {
    fn default() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
        }
    }
}

impl CropRect {
    pub fn is_full(self) -> bool {
        self.left <= 0.001 && self.top <= 0.001 && self.right >= 0.999 && self.bottom >= 0.999
    }
}

#[derive(Debug, Clone)]
pub enum DocumentKind {
    Pdf { cache_path: PathBuf },
    Images(Vec<Arc<DynamicImage>>),
}

#[derive(Debug, Clone)]
pub struct LoadedDocument {
    pub name: String,
    pub page_count: usize,
    pub kind: DocumentKind,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderConfig {
    pub model: PrinterModel,
    pub paper: PaperType,
    pub envelope_size: EnvelopeSize,
    pub scale: ScaleMode,
    pub orientation: OrientationMode,
    pub margins: MarginMode,
    pub quality: PrintQuality,
    pub darkness: i32,
    pub toner_save: bool,
    pub nup: NUpMode,
    pub crop: CropRect,
}

pub fn cleanup_document_cache() {
    #[cfg(target_os = "android")]
    android_pdf::cleanup_cache();
}

pub fn invalidate_pdf_cache(_path: &std::path::Path) {
    #[cfg(target_os = "android")]
    android_pdf::invalidate_session_for(Some(_path));
}

#[cfg(target_os = "android")]
mod android_pdf {
    use super::*;
    use crate::android_ctx::get_env;
    use jni::objects::{GlobalRef, JByteBuffer, JObject, JString, JValue};
    use std::sync::{Mutex, OnceLock};
    use std::time::SystemTime;

    struct JErr(String);

    impl From<jni::errors::Error> for JErr {
        fn from(e: jni::errors::Error) -> Self {
            Self(e.to_string())
        }
    }

    struct CachedPdfSession {
        path: PathBuf,
        file_len: u64,
        modified: Option<SystemTime>,
        pfd: GlobalRef,
        renderer: GlobalRef,
        page_count: usize,
    }

    static PDF_SESSION: OnceLock<Mutex<Option<CachedPdfSession>>> = OnceLock::new();

    fn pdf_session_mutex() -> &'static Mutex<Option<CachedPdfSession>> {
        PDF_SESSION.get_or_init(|| Mutex::new(None))
    }

    fn close_quietly(env: &mut jni::JNIEnv, obj: &Option<JObject>, method: &str) {
        if let Some(o) = obj {
            if !o.is_null() && env.call_method(o, method, "()V", &[]).is_err() {
                let _ = env.exception_clear();
            }
        }
    }

    fn close_session_objects(env: &mut jni::JNIEnv, session: CachedPdfSession) {
        if env
            .call_method(session.renderer.as_obj(), "close", "()V", &[])
            .is_err()
        {
            let _ = env.exception_clear();
        }
        if env
            .call_method(session.pfd.as_obj(), "close", "()V", &[])
            .is_err()
        {
            let _ = env.exception_clear();
        }
        drop(session);
    }

    pub fn invalidate_session_for(path_filter: Option<&Path>) {
        let mut guard = pdf_session_mutex().lock().unwrap_or_else(|e| e.into_inner());
        let matches = match (guard.as_ref(), path_filter) {
            (Some(s), Some(p)) => s.path == p,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if !matches {
            return;
        }
        if let Some(old) = guard.take() {
            if let Ok((_vm, mut env, _ctx)) = get_env() {
                close_session_objects(&mut env, old);
            }
        }
    }

    fn resolve_cache_dir(env: &mut jni::JNIEnv, context: &JObject) -> Result<PathBuf, JErr> {
        let cache_dir = env
            .call_method(context, "getCacheDir", "()Ljava/io/File;", &[])
            .map_err(|e| JErr(format!("getCacheDir error: {e}")))?
            .l()
            .map_err(|e| JErr(format!("Cache dir obj error: {e}")))?;
        let path_obj = env
            .call_method(&cache_dir, "getAbsolutePath", "()Ljava/lang/String;", &[])
            .map_err(|e| JErr(format!("getAbsolutePath error: {e}")))?
            .l()
            .map_err(|e| JErr(format!("path string error: {e}")))?;
        let path_jstr = JString::from(path_obj);
        let cache_path: String = env
            .get_string(&path_jstr)
            .map_err(|e| JErr(format!("get_string error: {e}")))?
            .into();
        Ok(PathBuf::from(cache_path))
    }

    pub fn cleanup_cache() {
        invalidate_session_for(None);
        let Ok((_vm, mut env, context)) = get_env() else {
            return;
        };
        let res = env.with_local_frame::<_, _, JErr>(16, |env| {
            let dir = resolve_cache_dir(env, context.as_obj())?;
            let _ = std::fs::remove_file(dir.join("canon_current.pdf"));
            let _ = std::fs::remove_file(dir.join("canon_current.pdf.tmp"));
            Ok(())
        });
        if res.is_err() {
            let _ = env.exception_clear();
        }
    }

    fn open_pdf_renderer<'a>(
        env: &mut jni::JNIEnv<'a>,
        pdf_path: &Path,
    ) -> Result<(JObject<'a>, JObject<'a>), JErr> {
        let jpath = env
            .new_string(pdf_path.to_string_lossy().as_ref())
            .map_err(|e| JErr(format!("new_string error: {e}")))?;
        let jfile = env
            .new_object("java/io/File", "(Ljava/lang/String;)V", &[JValue::Object(&jpath)])
            .map_err(|e| JErr(format!("File::new error: {e}")))?;
        // ParcelFileDescriptor.MODE_READ_ONLY = 0x10000000
        let pfd = env
            .call_static_method(
                "android/os/ParcelFileDescriptor",
                "open",
                "(Ljava/io/File;I)Landroid/os/ParcelFileDescriptor;",
                &[JValue::Object(&jfile), JValue::Int(0x10000000)],
            )
            .map_err(|e| JErr(format!("ParcelFileDescriptor.open error: {e}")))?
            .l()
            .map_err(|e| JErr(format!("PFD object error: {e}")))?;

        match env.new_object(
            "android/graphics/pdf/PdfRenderer",
            "(Landroid/os/ParcelFileDescriptor;)V",
            &[JValue::Object(&pfd)],
        ) {
            Ok(renderer) => Ok((pfd, renderer)),
            Err(e) => {
                close_quietly(env, &Some(pfd), "close");
                Err(JErr(format!("PdfRenderer error: {e}")))
            }
        }
    }

    fn with_cached_renderer<T>(
        env: &mut jni::JNIEnv,
        pdf_path: &Path,
        f: impl FnOnce(&mut jni::JNIEnv, &JObject, usize) -> Result<T, JErr>,
    ) -> Result<T, JErr> {
        let meta = std::fs::metadata(pdf_path).ok();
        let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta.as_ref().and_then(|m| m.modified().ok());

        let mut guard = pdf_session_mutex().lock().unwrap_or_else(|e| e.into_inner());
        let needs_reopen = match guard.as_ref() {
            Some(s) => s.path != pdf_path || s.file_len != file_len || s.modified != modified,
            None => true,
        };
        if needs_reopen {
            if let Some(old) = guard.take() {
                close_session_objects(env, old);
            }
            let (pfd_local, renderer_local) = open_pdf_renderer(env, pdf_path)?;
            let count_res = env
                .call_method(&renderer_local, "getPageCount", "()I", &[])
                .map_err(|e| JErr(format!("getPageCount error: {e}")))
                .and_then(|v| v.i().map_err(|e| JErr(format!("pageCount int error: {e}"))));
            let page_count = match count_res {
                Ok(c) => c.max(0) as usize,
                Err(e) => {
                    close_quietly(env, &Some(renderer_local), "close");
                    close_quietly(env, &Some(pfd_local), "close");
                    return Err(e);
                }
            };
            let pfd = env
                .new_global_ref(pfd_local)
                .map_err(|e| JErr(format!("GlobalRef(pfd) error: {e}")))?;
            let renderer = env
                .new_global_ref(renderer_local)
                .map_err(|e| JErr(format!("GlobalRef(renderer) error: {e}")))?;
            *guard = Some(CachedPdfSession {
                path: pdf_path.to_path_buf(),
                file_len,
                modified,
                pfd,
                renderer,
                page_count,
            });
        }
        let session = guard
            .as_ref()
            .ok_or_else(|| JErr("PDF session cache empty after open".to_string()))?;
        let res = f(env, session.renderer.as_obj(), session.page_count);
        if res.is_err() {
            if let Some(old) = guard.take() {
                close_session_objects(env, old);
            }
        }
        res
    }

    pub fn count_pdf_pages(pdf_path: &Path) -> Result<usize, String> {
        let (_vm, mut env, _context) = get_env()?;
        let res = env.with_local_frame::<_, _, JErr>(24, |env| {
            with_cached_renderer(env, pdf_path, |_env, _renderer, page_count| Ok(page_count))
        });
        match res {
            Ok(v) => Ok(v),
            Err(e) => {
                let _ = env.exception_clear();
                Err(e.0)
            }
        }
    }

    pub fn stream_pdf_page_rows(
        pdf_path: &Path,
        page_idx: usize,
        target_w: usize,
        target_h: usize,
        paper_width_in: f32,
        scale_mode: ScaleMode,
        orientation: OrientationMode,
        margin_fracs: (f32, f32),
        crop: CropRect,
        cancel_flag: Option<&AtomicBool>,
        on_row: &mut dyn FnMut(usize, &[u8]),
    ) -> Result<(), String> {
        let (_vm, mut env, _context) = get_env()?;
        let res = env.with_local_frame::<_, _, JErr>(48, |env| {
            with_cached_renderer(env, pdf_path, |env, renderer_ref, page_count| {
                if page_idx >= page_count {
                    return Err(JErr(format!(
                        "Page index {} out of bounds (total {})",
                        page_idx + 1,
                        page_count
                    )));
                }
                let mut page_opt: Option<JObject> = None;
                let mut bmp_opt: Option<JObject> = None;

                let inner = (|| -> Result<(), JErr> {
                    let page = env
                        .call_method(
                            renderer_ref,
                            "openPage",
                            "(I)Landroid/graphics/pdf/PdfRenderer$Page;",
                            &[JValue::Int(page_idx as i32)],
                        )
                        .map_err(|e| JErr(format!("openPage error: {e}")))?
                        .l()
                        .map_err(|e| JErr(format!("Page object error: {e}")))?;
                    page_opt = Some(page);

                    let page_ref = page_opt
                        .as_ref()
                        .ok_or_else(|| JErr("openPage returned null".to_string()))?;
                    let src_w = env
                        .call_method(page_ref, "getWidth", "()I", &[])
                        .and_then(|v| v.i())
                        .unwrap_or(595)
                        .max(1) as f32;
                    let src_h = env
                        .call_method(page_ref, "getHeight", "()I", &[])
                        .and_then(|v| v.i())
                        .unwrap_or(842)
                        .max(1) as f32;

                    let cfg_cls = env
                        .find_class("android/graphics/Bitmap$Config")
                        .map_err(|e| JErr(format!("Bitmap.Config class error: {e}")))?;
                    let argb_cfg = env
                        .get_static_field(&cfg_cls, "ARGB_8888", "Landroid/graphics/Bitmap$Config;")
                        .map_err(|e| JErr(format!("ARGB_8888 field error: {e}")))?
                        .l()
                        .map_err(|e| JErr(format!("ARGB_8888 obj error: {e}")))?;

                    // 128-row strip keeps bitmap + direct buffer ~2.4 MB even at 600 DPI.
                    let strip_h = target_h.clamp(1, 128);
                    let bmp = env
                        .call_static_method(
                            "android/graphics/Bitmap",
                            "createBitmap",
                            "(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;",
                            &[
                                JValue::Int(target_w as i32),
                                JValue::Int(strip_h as i32),
                                JValue::Object(&argb_cfg),
                            ],
                        )
                        .map_err(|e| JErr(format!("createBitmap error: {e}")))?
                        .l()
                        .map_err(|e| JErr(format!("Bitmap obj error: {e}")))?;
                    bmp_opt = Some(bmp);
                    let bmp_ref = bmp_opt
                        .as_ref()
                        .ok_or_else(|| JErr("createBitmap returned null".to_string()))?;

                    let base_matrix = env
                        .new_object("android/graphics/Matrix", "()V", &[])
                        .map_err(|e| JErr(format!("Matrix::new error: {e}")))?;

                    let crop_l = crop.left.clamp(0.0, 0.95);
                    let crop_t = crop.top.clamp(0.0, 0.95);
                    let crop_r = crop.right.clamp(crop_l + 0.05, 1.0);
                    let crop_b = crop.bottom.clamp(crop_t + 0.05, 1.0);
                    let crop_w = src_w * (crop_r - crop_l);
                    let crop_h = src_h * (crop_b - crop_t);

                    let rotate_90 = match orientation {
                        OrientationMode::Landscape => crop_h > crop_w,
                        OrientationMode::Portrait => crop_w > crop_h,
                        OrientationMode::Auto => (crop_w > crop_h) != (target_w > target_h),
                    };

                    let (eff_w, eff_h) = if rotate_90 {
                        (crop_h, crop_w)
                    } else {
                        (crop_w, crop_h)
                    };

                    let margin_px_x = (target_w as f32) * margin_fracs.0;
                    let margin_px_y = (target_h as f32) * margin_fracs.1;
                    let avail_w = (target_w as f32 - 2.0 * margin_px_x).max(1.0);
                    let avail_h = (target_h as f32 - 2.0 * margin_px_y).max(1.0);

                    let scale = match scale_mode {
                        ScaleMode::FitPage => (avail_w / eff_w).min(avail_h / eff_h),
                        ScaleMode::FillPage => (avail_w / eff_w).max(avail_h / eff_h),
                        ScaleMode::ActualSize => target_w as f32 / (paper_width_in * 72.0),
                    };

                    if !crop.is_full() {
                        let _ = env.call_method(
                            &base_matrix,
                            "postTranslate",
                            "(FF)Z",
                            &[JValue::Float(-crop_l * src_w), JValue::Float(-crop_t * src_h)],
                        );
                    }

                    if rotate_90 {
                        let _ = env.call_method(
                            &base_matrix,
                            "postRotate",
                            "(FFF)Z",
                            &[
                                JValue::Float(90.0),
                                JValue::Float(crop_w / 2.0),
                                JValue::Float(crop_h / 2.0),
                            ],
                        );
                        let dx = (eff_w - crop_w) / 2.0;
                        let dy = (eff_h - crop_h) / 2.0;
                        let _ = env.call_method(
                            &base_matrix,
                            "postTranslate",
                            "(FF)Z",
                            &[JValue::Float(dx), JValue::Float(dy)],
                        );
                    }

                    let _ = env.call_method(
                        &base_matrix,
                        "postScale",
                        "(FF)Z",
                        &[JValue::Float(scale), JValue::Float(scale)],
                    );
                    let tx = margin_px_x + (avail_w - eff_w * scale) / 2.0;
                    let ty = margin_px_y + (avail_h - eff_h * scale) / 2.0;
                    let _ = env.call_method(
                        &base_matrix,
                        "postTranslate",
                        "(FF)Z",
                        &[JValue::Float(tx), JValue::Float(ty)],
                    );

                    let clip_bounds = if !crop.is_full() {
                        let cl = tx.round().clamp(0.0, target_w as f32) as i32;
                        let ct = ty.round().clamp(0.0, target_h as f32) as i32;
                        let cr = (tx + eff_w * scale)
                            .round()
                            .clamp(cl as f32 + 1.0, target_w as f32)
                            as i32;
                        let cb = (ty + eff_h * scale)
                            .round()
                            .clamp(ct as f32 + 1.0, target_h as f32)
                            as i32;
                        Some((cl, ct, cr, cb))
                    } else {
                        None
                    };

                    let mut rgba = vec![255u8; target_w * strip_h * 4];
                    let jbuf: JByteBuffer = unsafe {
                        env.new_direct_byte_buffer(rgba.as_mut_ptr(), rgba.len())
                            .map_err(|e| JErr(format!("new_direct_byte_buffer error: {e}")))?
                    };
                    let mut row_gray = vec![255u8; target_w];
                    let white_row = vec![255u8; target_w];

                    let mut y0 = 0usize;
                    while y0 < target_h {
                        if super::CHECK_RENDER_CANCEL
                            && cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed))
                        {
                            return Err(JErr("Print job cancelled".to_string()));
                        }
                        let sh = (target_h - y0).min(strip_h);
                        let mut rendered_strip = false;
                        env.with_local_frame::<_, _, JErr>(16, |env| {
                            let strip_clip = if let Some((cl, ct, cr, cb)) = clip_bounds {
                                let st = ct - y0 as i32;
                                let sb = cb - y0 as i32;
                                if sb <= 0 || st >= sh as i32 {
                                    return Ok(());
                                }
                                let c_top = st.clamp(0, sh as i32);
                                let c_bot = sb.clamp(c_top, sh as i32);
                                if c_bot <= c_top {
                                    return Ok(());
                                }
                                Some(
                                    env.new_object(
                                        "android/graphics/Rect",
                                        "(IIII)V",
                                        &[
                                            JValue::Int(cl),
                                            JValue::Int(c_top),
                                            JValue::Int(cr),
                                            JValue::Int(c_bot),
                                        ],
                                    )
                                    .map_err(|e| JErr(format!("Rect::new error: {e}")))?,
                                )
                            } else if sh < strip_h {
                                Some(
                                    env.new_object(
                                        "android/graphics/Rect",
                                        "(IIII)V",
                                        &[
                                            JValue::Int(0),
                                            JValue::Int(0),
                                            JValue::Int(target_w as i32),
                                            JValue::Int(sh as i32),
                                        ],
                                    )
                                    .map_err(|e| JErr(format!("Rect::new error: {e}")))?,
                                )
                            } else {
                                None
                            };

                            let _ = env.call_method(bmp_ref, "eraseColor", "(I)V", &[JValue::Int(-1)]);
                            let strip_matrix = env
                                .new_object(
                                    "android/graphics/Matrix",
                                    "(Landroid/graphics/Matrix;)V",
                                    &[JValue::Object(&base_matrix)],
                                )
                                .map_err(|e| JErr(format!("Matrix copy error: {e}")))?;
                            if y0 > 0 {
                                let _ = env.call_method(
                                    &strip_matrix,
                                    "postTranslate",
                                    "(FF)Z",
                                    &[JValue::Float(0.0), JValue::Float(-(y0 as f32))],
                                );
                            }

                            // PdfRenderer.Page.RENDER_MODE_FOR_PRINT = 2
                            env.call_method(
                                page_ref,
                                "render",
                                "(Landroid/graphics/Bitmap;Landroid/graphics/Rect;Landroid/graphics/Matrix;I)V",
                                &[
                                    JValue::Object(bmp_ref),
                                    JValue::Object(strip_clip.as_ref().unwrap_or(&JObject::null())),
                                    JValue::Object(&strip_matrix),
                                    JValue::Int(2),
                                ],
                            )
                            .map_err(|e| JErr(format!("PdfRenderer.Page.render error: {e}")))?;

                            let _ = env.call_method(&jbuf, "rewind", "()Ljava/nio/Buffer;", &[]);
                            env.call_method(
                                bmp_ref,
                                "copyPixelsToBuffer",
                                "(Ljava/nio/Buffer;)V",
                                &[JValue::Object(&jbuf)],
                            )
                            .map_err(|e| JErr(format!("copyPixelsToBuffer error: {e}")))?;
                            rendered_strip = true;
                            Ok(())
                        })?;

                        if rendered_strip {
                            for dy in 0..sh {
                                let row_off = dy * target_w * 4;
                                for (dst, px) in row_gray
                                    .iter_mut()
                                    .zip(rgba[row_off..row_off + target_w * 4].chunks_exact(4))
                                {
                                    *dst = ((px[0] as u32 * 77
                                        + px[1] as u32 * 150
                                        + px[2] as u32 * 29)
                                        >> 8) as u8;
                                }
                                on_row(y0 + dy, &row_gray);
                            }
                        } else {
                            for dy in 0..sh {
                                on_row(y0 + dy, &white_row);
                            }
                        }
                        y0 += sh;
                    }
                    Ok(())
                })();

                close_quietly(env, &bmp_opt, "recycle");
                close_quietly(env, &page_opt, "close");
                inner
            })
        });

        match res {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = env.exception_clear();
                Err(e.0)
            }
        }
    }
}

pub fn apply_exif_orientation(img: DynamicImage, exif_orientation: i32) -> DynamicImage {
    match exif_orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

fn load_single_image(path: &PathBuf, exif_orientation: i32) -> Result<Arc<DynamicImage>, String> {
    let img = image::ImageReader::open(path)
        .map_err(|e| format!("Failed opening image/document: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Unsupported image/document format: {e}"))?
        .decode()
        .map_err(|e| format!("Unsupported image/document format: {e}"))?;
    let oriented = apply_exif_orientation(img, exif_orientation);
    let (iw, ih) = oriented.dimensions();
    let normalized = if iw > 3600 || ih > 3600 {
        DynamicImage::ImageLuma8(oriented.resize(3600, 3600, FilterType::Triangle).to_luma8())
    } else {
        DynamicImage::ImageLuma8(oriented.to_luma8())
    };
    Ok(Arc::new(normalized))
}

pub fn load_images_from_paths(
    name: String,
    items: &[(PathBuf, i32)],
) -> Result<LoadedDocument, String> {
    if items.is_empty() {
        return Err("No images selected".to_string());
    }
    let mut images = Vec::with_capacity(items.len());
    for (path, exif_orientation) in items {
        images.push(load_single_image(path, *exif_orientation)?);
    }
    Ok(LoadedDocument {
        page_count: images.len(),
        name,
        kind: DocumentKind::Images(images),
    })
}

pub fn load_document_from_path(
    name: String,
    path: PathBuf,
    exif_orientation: i32,
) -> Result<LoadedDocument, String> {
    let mut header = [0u8; 4];
    let is_pdf_hdr = std::fs::File::open(&path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut header))
        .is_ok()
        && &header == b"%PDF";
    if name.to_lowercase().ends_with(".pdf") || is_pdf_hdr {
        return load_pdf_from_path(name, path);
    }

    let img = load_single_image(&path, exif_orientation)?;
    Ok(LoadedDocument {
        name,
        page_count: 1,
        kind: DocumentKind::Images(vec![img]),
    })
}

pub fn load_pdf_from_path(name: String, path: PathBuf) -> Result<LoadedDocument, String> {
    #[cfg(target_os = "android")]
    let page_count = android_pdf::count_pdf_pages(&path)?;
    #[cfg(not(target_os = "android"))]
    let page_count = 1usize;

    Ok(LoadedDocument {
        name,
        page_count: page_count.max(1),
        kind: DocumentKind::Pdf { cache_path: path },
    })
}

pub fn render_image_gray(
    img: &DynamicImage,
    target_w: usize,
    target_h: usize,
    paper_width_in: f32,
    scale_mode: ScaleMode,
    orientation: OrientationMode,
    margins: MarginMode,
    crop: CropRect,
) -> Vec<u8> {
    let m = margins.margin_fraction();
    let mut canvas = vec![255u8; target_w * target_h];
    stream_image_cell_rows(
        img,
        target_w,
        target_h,
        paper_width_in,
        scale_mode,
        orientation,
        (m, m),
        crop,
        &mut |y, row| {
            let dst = y * target_w;
            canvas[dst..dst + target_w].copy_from_slice(row);
        },
    );
    canvas
}

fn stream_image_cell_rows(
    img: &DynamicImage,
    target_w: usize,
    target_h: usize,
    paper_width_in: f32,
    scale_mode: ScaleMode,
    orientation: OrientationMode,
    margin_fracs: (f32, f32),
    crop: CropRect,
    on_row: &mut dyn FnMut(usize, &[u8]),
) {
    let cropped = if !crop.is_full() {
        let (iw, ih) = img.dimensions();
        let x = ((crop.left.clamp(0.0, 0.95) * iw as f32) as u32).min(iw.saturating_sub(1));
        let y = ((crop.top.clamp(0.0, 0.95) * ih as f32) as u32).min(ih.saturating_sub(1));
        let w = (((crop.right.clamp(crop.left + 0.05, 1.0) - crop.left.clamp(0.0, 0.95))
            * iw as f32) as u32)
            .clamp(1, iw - x);
        let h = (((crop.bottom.clamp(crop.top + 0.05, 1.0) - crop.top.clamp(0.0, 0.95))
            * ih as f32) as u32)
            .clamp(1, ih - y);
        Some(img.crop_imm(x, y, w, h))
    } else {
        None
    };
    let src_img = cropped.as_ref().unwrap_or(img);
    let (src_w, src_h) = src_img.dimensions();
    let rotate_90 = match orientation {
        OrientationMode::Landscape => src_h > src_w,
        OrientationMode::Portrait => src_w > src_h,
        OrientationMode::Auto => (src_w > src_h) != (target_w > target_h),
    };

    let rotated;
    let oriented: &DynamicImage = if rotate_90 {
        rotated = src_img.rotate90();
        &rotated
    } else {
        src_img
    };
    let (ow, oh) = (oriented.width().max(1) as f32, oriented.height().max(1) as f32);
    let margin_x = (target_w as f32) * margin_fracs.0;
    let margin_y = (target_h as f32) * margin_fracs.1;
    let avail_w = (target_w as f32 - 2.0 * margin_x).max(1.0);
    let avail_h = (target_h as f32 - 2.0 * margin_y).max(1.0);

    let scale = match scale_mode {
        ScaleMode::FitPage => (avail_w / ow).min(avail_h / oh),
        ScaleMode::FillPage => (avail_w / ow).max(avail_h / oh),
        // Anchor image "Actual Size" at 96 CSS px/inch so preview and 600 DPI print match physically.
        ScaleMode::ActualSize => (target_w as f32) / (paper_width_in.max(1.0) * 96.0),
    };

    let rw = (ow * scale).round().max(1.0) as u32;
    let rh = (oh * scale).round().max(1.0) as u32;
    let ox = (margin_x + (avail_w - rw as f32) / 2.0).round() as isize;
    let oy = (margin_y + (avail_h - rh as f32) / 2.0).round() as isize;

    let pre_resized_storage;
    let owned_luma;
    let use_direct_match;
    let src_luma: &image::GrayImage = if (rw as usize).saturating_mul(rh as usize) <= 2_500_000
        || oriented.width() > rw.saturating_mul(2)
        || oriented.height() > rh.saturating_mul(2)
    {
        pre_resized_storage = oriented.resize_exact(rw, rh, FilterType::Triangle).to_luma8();
        use_direct_match = true;
        &pre_resized_storage
    } else {
        use_direct_match = false;
        if let Some(l) = oriented.as_luma8() {
            l
        } else {
            owned_luma = oriented.to_luma8();
            &owned_luma
        }
    };

    let sw = src_luma.width().max(1);
    let sh = src_luma.height().max(1);
    let src_raw = src_luma.as_raw();
    let mut row_buf = vec![255u8; target_w];
    let dx_start = ox.max(0) as usize;
    let dx_end = (ox + rw as isize).min(target_w as isize).max(0) as usize;

    for dy in 0..target_h {
        let y_img = dy as isize - oy;
        if y_img < 0 || y_img >= rh as isize || dx_start >= dx_end {
            row_buf.fill(255);
            on_row(dy, &row_buf);
            continue;
        }
        row_buf[..dx_start].fill(255);
        row_buf[dx_end..].fill(255);

        if use_direct_match {
            let srow = (y_img as usize) * (rw as usize);
            let sx_off = (dx_start as isize - ox) as usize;
            let len = dx_end - dx_start;
            row_buf[dx_start..dx_end].copy_from_slice(&src_raw[srow + sx_off..srow + sx_off + len]);
        } else {
            let sy_f =
                ((y_img as f32 + 0.5) * (sh as f32 / rh as f32) - 0.5).clamp(0.0, (sh - 1) as f32);
            let y0 = (sy_f.floor() as u32).min(sh - 1);
            let y1 = (y0 + 1).min(sh - 1);
            let wy1 = ((sy_f - y0 as f32) * 256.0).round() as u32;
            let wy0 = 256 - wy1;
            let row0 = (y0 as usize) * (sw as usize);
            let row1 = (y1 as usize) * (sw as usize);
            let x_ratio = sw as f32 / rw as f32;
            let x_max_f = (sw - 1) as f32;
            for dx in dx_start..dx_end {
                let x_img = (dx as isize - ox) as f32;
                let sx_f = ((x_img + 0.5) * x_ratio - 0.5).clamp(0.0, x_max_f);
                let x0 = (sx_f.floor() as u32).min(sw - 1) as usize;
                let x1 = (x0 + 1).min(sw as usize - 1);
                let wx1 = ((sx_f - x0 as f32) * 256.0).round() as u32;
                let wx0 = 256 - wx1;
                let p00 = src_raw[row0 + x0] as u32;
                let p10 = src_raw[row0 + x1] as u32;
                let p01 = src_raw[row1 + x0] as u32;
                let p11 = src_raw[row1 + x1] as u32;
                let top = p00 * wx0 + p10 * wx1;
                let bot = p01 * wx0 + p11 * wx1;
                row_buf[dx] = ((top * wy0 + bot * wy1 + 32768) >> 16) as u8;
            }
        }
        on_row(dy, &row_buf);
    }
}

fn stream_document_cell_rows(
    doc: &LoadedDocument,
    page_idx: usize,
    cell_w: usize,
    cell_h: usize,
    cell_paper_w_in: f32,
    cfg: RenderConfig,
    cancel_flag: Option<&AtomicBool>,
    on_row: &mut dyn FnMut(usize, &[u8]),
) -> Result<(), String> {
    let margin_fracs =
        effective_margin_fractions(cfg.margins, cfg.model, cfg.paper, cfg.envelope_size);
    match &doc.kind {
        DocumentKind::Pdf { cache_path } => {
            #[cfg(target_os = "android")]
            {
                android_pdf::stream_pdf_page_rows(
                    cache_path,
                    page_idx,
                    cell_w,
                    cell_h,
                    cell_paper_w_in,
                    cfg.scale,
                    cfg.orientation,
                    margin_fracs,
                    cfg.crop,
                    cancel_flag,
                    on_row,
                )
            }
            #[cfg(not(target_os = "android"))]
            {
                let _ = (cache_path, page_idx, cell_paper_w_in, cfg, margin_fracs, cancel_flag);
                let row = vec![245u8; cell_w];
                for y in 0..cell_h {
                    on_row(y, &row);
                }
                Ok(())
            }
        }
        DocumentKind::Images(imgs) => {
            if let Some(img) = imgs.get(page_idx) {
                stream_image_cell_rows(
                    img,
                    cell_w,
                    cell_h,
                    cell_paper_w_in,
                    cfg.scale,
                    cfg.orientation,
                    margin_fracs,
                    cfg.crop,
                    on_row,
                );
            }
            Ok(())
        }
    }
}

/// Computes the grayscale cutoff `[0..255]` for a given quality mode and darkness (`1..=9`).
///
/// `TextClean` uses a higher cutoff so thin anti-aliased lines and gray table borders
/// (such as `#808080` hairlines scaled to fit page margins) remain crisp black instead
/// of vanishing when binarized without dithering.
fn quality_threshold(quality: PrintQuality, darkness: i32) -> i32 {
    let d = darkness.clamp(1, 9) - 5;
    match quality {
        PrintQuality::TextClean => (210 + d * 9).clamp(90, 246),
        PrintQuality::Graphics | PrintQuality::Photo => (145 + d * 14).clamp(30, 230),
    }
}

/// Clustered-dot 8x8 ordered halftone matrix (75 lpi at 600 DPI).
/// Keeps halftone dots grouped rather than isolated 1-pixel scatter so CCITT G4 MMR
/// compresses bands compactly and prints crisp tones on laser drums.
const CLUSTER_8X8: [[u8; 8]; 8] = [
    [24, 10, 12, 26, 35, 47, 49, 37],
    [8, 0, 2, 14, 45, 59, 61, 51],
    [22, 6, 4, 16, 43, 57, 63, 53],
    [30, 20, 18, 28, 33, 41, 55, 39],
    [34, 46, 48, 36, 25, 11, 13, 27],
    [44, 58, 60, 50, 9, 1, 3, 15],
    [42, 56, 62, 52, 23, 7, 5, 17],
    [32, 40, 54, 38, 31, 21, 19, 29],
];

/// If a sheet binarized in `TextClean` mode exceeds this fraction of black pixels,
/// automatically re-render it with `Graphics` halftoning: a light-gray photo background
/// below the 210 threshold otherwise turns into a solid black page.
const TEXT_MODE_PHOTO_BLACK_FRACTION: f64 = 0.30;

/// Streaming row-by-row 1-bit binarizer / clustered-dot halftone screen without holding a full-page grayscale buffer.
pub struct MonoStripDitherer {
    width: usize,
    height: usize,
    width_bytes: usize,
    model: PrinterModel,
    quality: PrintQuality,
    threshold: i32,
    halftone: bool,
    darkness: i32,
    toner_save: bool,
    out: Vec<u8>,
}

impl MonoStripDitherer {
    pub fn new(width: usize, height: usize, quality: PrintQuality, darkness: i32) -> Self {
        Self::new_for_model(width, height, PrinterModel::Lbp1120, quality, darkness, false)
    }

    pub fn new_for_model(
        width: usize,
        height: usize,
        model: PrinterModel,
        quality: PrintQuality,
        darkness: i32,
        toner_save: bool,
    ) -> Self {
        let width_bytes = (width + 7) / 8;
        let clamped_darkness = darkness.clamp(1, 9);
        let effective_ts = model == PrinterModel::Mf4120 && toner_save;
        let threshold = quality_threshold(quality, clamped_darkness);
        let halftone = !matches!(quality, PrintQuality::TextClean) || effective_ts;
        Self {
            width,
            height,
            width_bytes,
            model,
            quality,
            threshold,
            halftone,
            darkness: clamped_darkness,
            toner_save: effective_ts,
            out: vec![0u8; width_bytes * height],
        }
    }

    pub fn reset_error(&mut self) {}

    pub fn push_gray_row(&mut self, y: usize, row: &[u8]) {
        if y >= self.height {
            return;
        }
        let out_row = y * self.width_bytes;
        if !self.halftone {
            let thr = self.threshold;
            for x in 0..self.width {
                if (row[x] as i32) < thr {
                    self.out[out_row + (x >> 3)] |= 1 << (7 - (x & 7));
                }
            }
            return;
        }

        let shift = (self.darkness - 5) * 12;
        if self.model == PrinterModel::Mf4120 {
            let (mat, mw, mh) = crate::mf4120_halftones::screen_for(self.quality, self.toner_save);
            let m_row = &mat[(y % mh) * mw..(y % mh + 1) * mw];
            for x in 0..self.width {
                let raw = row[x];
                if raw >= 250 {
                    continue;
                }
                let p = (raw as i32 - shift).clamp(0, 255);
                // Software Toner Save lifts pure black (0) to 96 so solids print screened.
                let tone = if self.toner_save {
                    96 + (p * (255 - 96)) / 255
                } else {
                    p
                };
                if tone <= m_row[x % mw] as i32 {
                    self.out[out_row + (x >> 3)] |= 1 << (7 - (x & 7));
                }
            }
            return;
        }

        let cluster_row = &CLUSTER_8X8[y & 7];
        for x in 0..self.width {
            let raw = row[x];
            if raw >= 250 {
                continue;
            }
            let p = (raw as i32 - shift).clamp(0, 255);
            let limit = (cluster_row[x & 7] as i32) * 4 + 2;
            if p < limit {
                self.out[out_row + (x >> 3)] |= 1 << (7 - (x & 7));
            }
        }
    }

    pub fn into_mono(self) -> Vec<u8> {
        self.out
    }
}

fn render_sheet_mono_into(
    doc: &LoadedDocument,
    sheet_pages: &[usize],
    target_w: usize,
    target_h: usize,
    cfg: RenderConfig,
    cancel_flag: Option<&AtomicBool>,
) -> Result<Vec<u8>, String> {
    let started = std::time::Instant::now();
    let mono = render_sheet_mono_pass(doc, sheet_pages, target_w, target_h, cfg, cancel_flag)?;
    let total_pixels = (target_w * target_h).max(1) as f64;
    let black_pixels = |buf: &[u8]| -> u64 { buf.iter().map(|b| b.count_ones() as u64).sum() };

    let mut out = mono;
    let mut fell_back = false;
    if cfg.quality == PrintQuality::TextClean
        && !(cfg.model == PrinterModel::Mf4120 && cfg.toner_save)
        && !sheet_pages.is_empty()
        && target_w > 0
        && target_h > 0
    {
        let frac = (black_pixels(&out) as f64) / total_pixels;
        if frac > TEXT_MODE_PHOTO_BLACK_FRACTION {
            fell_back = true;
            let mut fallback_cfg = cfg;
            fallback_cfg.quality = PrintQuality::Graphics;
            out = render_sheet_mono_pass(
                doc,
                sheet_pages,
                target_w,
                target_h,
                fallback_cfg,
                cancel_flag,
            )?;
        }
    }

    if target_w >= 2000 {
        let black_pct = (black_pixels(&out) as f64) * 100.0 / total_pixels;
        let ms = started.elapsed().as_millis();
        diag::log_line(
            "RENDER",
            &format!(
                "pages={sheet_pages:?} quality={:?} {}x{} black={black_pct:.1}% fallback={fell_back} ms={ms}",
                cfg.quality, target_w, target_h
            ),
        );
    }

    Ok(out)
}

fn render_sheet_mono_pass(
    doc: &LoadedDocument,
    sheet_pages: &[usize],
    target_w: usize,
    target_h: usize,
    cfg: RenderConfig,
    cancel_flag: Option<&AtomicBool>,
) -> Result<Vec<u8>, String> {
    let mut ditherer = MonoStripDitherer::new_for_model(
        target_w,
        target_h,
        cfg.model,
        cfg.quality,
        cfg.darkness,
        cfg.toner_save,
    );
    if sheet_pages.is_empty() {
        return Ok(ditherer.into_mono());
    }
    let cell_paper_w_in = cfg.paper.width_inches() * cfg.nup.actual_size_factor();

    match cfg.nup {
        NUpMode::One => {
            stream_document_cell_rows(
                doc,
                sheet_pages[0],
                target_w,
                target_h,
                cell_paper_w_in,
                cfg,
                cancel_flag,
                &mut |y, row| ditherer.push_gray_row(y, row),
            )?;
        }
        NUpMode::Two => {
            let top_h = target_h / 2;
            let bot_h = target_h - top_h;
            stream_document_cell_rows(
                doc,
                sheet_pages[0],
                target_w,
                top_h,
                cell_paper_w_in,
                cfg,
                cancel_flag,
                &mut |y, row| ditherer.push_gray_row(y, row),
            )?;
            if let Some(&p1) = sheet_pages.get(1) {
                ditherer.reset_error();
                stream_document_cell_rows(
                    doc,
                    p1,
                    target_w,
                    bot_h,
                    cell_paper_w_in,
                    cfg,
                    cancel_flag,
                    &mut |y, row| ditherer.push_gray_row(top_h + y, row),
                )?;
            }
        }
        NUpMode::Four => {
            let left_w = target_w / 2;
            let right_w = target_w - left_w;
            let top_h = target_h / 2;
            let bot_h = target_h - top_h;
            let bands = [(0usize, top_h, 0usize, 1usize), (top_h, bot_h, 2usize, 3usize)];
            let mut row_buf = vec![255u8; target_w];

            for (y_off, band_h, li, ri) in bands {
                match (sheet_pages.get(li).copied(), sheet_pages.get(ri).copied()) {
                    (Some(lp), Some(rp)) => {
                        let mut left_gray = vec![255u8; left_w * band_h];
                        stream_document_cell_rows(
                            doc,
                            lp,
                            left_w,
                            band_h,
                            cell_paper_w_in,
                            cfg,
                            cancel_flag,
                            &mut |y, l_row| {
                                let dst = y * left_w;
                                left_gray[dst..dst + left_w].copy_from_slice(l_row);
                            },
                        )?;
                        stream_document_cell_rows(
                            doc,
                            rp,
                            right_w,
                            band_h,
                            cell_paper_w_in,
                            cfg,
                            cancel_flag,
                            &mut |y, r_row| {
                                let src = y * left_w;
                                row_buf[..left_w].copy_from_slice(&left_gray[src..src + left_w]);
                                row_buf[left_w..].copy_from_slice(r_row);
                                ditherer.push_gray_row(y_off + y, &row_buf);
                            },
                        )?;
                    }
                    (Some(lp), None) => {
                        row_buf[left_w..].fill(255);
                        stream_document_cell_rows(
                            doc,
                            lp,
                            left_w,
                            band_h,
                            cell_paper_w_in,
                            cfg,
                            cancel_flag,
                            &mut |y, l_row| {
                                row_buf[..left_w].copy_from_slice(l_row);
                                ditherer.push_gray_row(y_off + y, &row_buf);
                            },
                        )?;
                    }
                    (None, Some(rp)) => {
                        row_buf[..left_w].fill(255);
                        stream_document_cell_rows(
                            doc,
                            rp,
                            right_w,
                            band_h,
                            cell_paper_w_in,
                            cfg,
                            cancel_flag,
                            &mut |y, r_row| {
                                row_buf[left_w..].copy_from_slice(r_row);
                                ditherer.push_gray_row(y_off + y, &row_buf);
                            },
                        )?;
                    }
                    (None, None) => {}
                }
                ditherer.reset_error();
            }
        }
    }

    Ok(ditherer.into_mono())
}

pub fn render_sheet_to_1bit_cancellable(
    doc: &LoadedDocument,
    sheet_pages: &[usize],
    cfg: RenderConfig,
    cancel_flag: Option<&AtomicBool>,
) -> Result<(Vec<u8>, usize, usize), String> {
    let width_bytes = cfg.paper.width_bytes_for_model(cfg.model);
    let width_px = width_bytes * 8;
    let height_lines = cfg.paper.height_lines_for_model(cfg.model);
    let mono = render_sheet_mono_into(doc, sheet_pages, width_px, height_lines, cfg, cancel_flag)?;
    Ok((mono, width_bytes, height_lines))
}

pub fn render_sheet_to_1bit(
    doc: &LoadedDocument,
    sheet_pages: &[usize],
    cfg: RenderConfig,
) -> Result<(Vec<u8>, usize, usize), String> {
    render_sheet_to_1bit_cancellable(doc, sheet_pages, cfg, None)
}

pub fn render_sheet_preview_png(
    doc: &LoadedDocument,
    sheet_pages: &[usize],
    cfg: RenderConfig,
) -> Result<Arc<[u8]>, String> {
    let full_w = cfg.paper.width_bytes_for_model(cfg.model) * 8;
    let full_h = cfg.paper.height_lines_for_model(cfg.model);
    let prev_w_aligned = 1600usize;
    let prev_h = ((prev_w_aligned as f32) * (full_h as f32 / full_w as f32))
        .round()
        .max(120.0) as usize;

    let mono = render_sheet_mono_into(doc, sheet_pages, prev_w_aligned, prev_h, cfg, None)?;

    let wb = prev_w_aligned / 8;
    let mut rgb = vec![255u8; prev_w_aligned * prev_h];
    for y in 0..prev_h {
        let row = y * prev_w_aligned;
        let mrow = y * wb;
        for x in 0..prev_w_aligned {
            if (mono[mrow + (x >> 3)] & (1 << (7 - (x & 7)))) != 0 {
                rgb[row + x] = 18;
            }
        }
    }

    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(
            &rgb,
            prev_w_aligned as u32,
            prev_h as u32,
            ColorType::L8.into(),
        )
        .map_err(|e| format!("PNG encode error: {e}"))?;

    Ok(Arc::from(png_bytes))
}
