use libc::{c_int, c_void, size_t};
use std::slice;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrinterModel {
    Lbp1120,
    Mf4120,
}

impl PrinterModel {
    pub fn label(self) -> &'static str {
        match self {
            PrinterModel::Lbp1120 => "Canon LBP-1120 (CAPT)",
            PrinterModel::Mf4120 => "Canon MF4120 (UFR II LT)",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            PrinterModel::Lbp1120 => "LBP-1120",
            PrinterModel::Mf4120 => "MF4120",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PaperType {
    A4 = 0,
    Letter = 1,
    Legal = 2,
    Executive = 3,
    B5 = 4,
    A5 = 5,
    Envelope = 6,
}

impl PaperType {
    pub const ALL: [PaperType; 7] = [
        PaperType::A4,
        PaperType::Letter,
        PaperType::Legal,
        PaperType::Executive,
        PaperType::B5,
        PaperType::A5,
        PaperType::Envelope,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PaperType::A4 => "A4",
            PaperType::Letter => "Letter",
            PaperType::Legal => "Legal",
            PaperType::Executive => "Executive",
            PaperType::B5 => "B5",
            PaperType::A5 => "A5",
            PaperType::Envelope => "Envelope",
        }
    }

    pub fn supports_duplex(self) -> bool {
        matches!(self, PaperType::A4 | PaperType::Letter | PaperType::Legal)
    }

    pub fn width_inches(self) -> f32 {
        match self {
            PaperType::A4 => 8.27,
            PaperType::Letter | PaperType::Legal => 8.5,
            PaperType::Executive => 7.25,
            PaperType::B5 => 7.17,
            PaperType::A5 => 5.83,
            PaperType::Envelope => 4.125,
        }
    }

    pub fn width_bytes_for_model(self, model: PrinterModel) -> usize {
        match model {
            PrinterModel::Mf4120 => match self {
                PaperType::A4 => 624,
                PaperType::A5 => 440,
                PaperType::Letter | PaperType::Legal => 640,
                PaperType::Executive => 544,
                PaperType::B5 => 540,
                PaperType::Envelope => 375,
            },
            PrinterModel::Lbp1120 => match self {
                PaperType::A4 => 592,
                PaperType::Letter | PaperType::Legal => 612,
                PaperType::Executive => 522,
                PaperType::B5 => 516,
                PaperType::A5 => 420,
                PaperType::Envelope => 312,
            },
        }
    }

    pub fn height_lines_for_model(self, model: PrinterModel) -> usize {
        match model {
            PrinterModel::Mf4120 => match self {
                PaperType::A4 => 7016,
                PaperType::A5 => 4961,
                PaperType::Letter => 6600,
                PaperType::Legal => 8400,
                PaperType::Executive => 6300,
                PaperType::B5 => 6071,
                PaperType::Envelope => 5200,
            },
            PrinterModel::Lbp1120 => match self {
                PaperType::A4 => 6968,
                PaperType::Letter => 6600,
                PaperType::Legal => 8400,
                PaperType::Executive => 6300,
                PaperType::B5 => 6070,
                PaperType::A5 => 4960,
                PaperType::Envelope => 5200,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum EnvelopeSize {
    Monarch = 0,
    #[default]
    Com10 = 1,
    Dl = 2,
    C5 = 3,
}

impl EnvelopeSize {
    pub fn from_idx(idx: i32) -> Self {
        match idx {
            0 => EnvelopeSize::Monarch,
            2 => EnvelopeSize::Dl,
            3 => EnvelopeSize::C5,
            _ => EnvelopeSize::Com10,
        }
    }

    /// Physical `(width_mm, height_mm)` from `MF4100ZK.XPD`.
    pub fn size_mm(self) -> (f32, f32) {
        match self {
            EnvelopeSize::Monarch => (98.4, 190.5),
            EnvelopeSize::Com10 => (104.7, 241.3),
            EnvelopeSize::Dl => (110.0, 220.0),
            EnvelopeSize::C5 => (162.0, 229.0),
        }
    }
}

/// Exact MF4100/MF4120 unprintable `(x_fraction, y_fraction)` margins from `MF4100ZK.XPD`.
pub fn mf4120_hw_margin_fractions(paper: PaperType, env: EnvelopeSize) -> (f32, f32) {
    let (w_mm, h_mm, lr_mm, tb_mm) = match paper {
        PaperType::A4 => (210.0, 297.0, 5.0, 6.0),
        PaperType::Letter => (215.9, 279.4, 5.0, 6.0),
        PaperType::Legal => (215.9, 355.6, 5.0, 6.0),
        PaperType::Executive => (184.2, 266.7, 5.0, 6.0),
        PaperType::B5 => (182.0, 257.0, 5.0, 6.0),
        PaperType::A5 => (148.5, 210.0, 5.0, 6.0),
        PaperType::Envelope => {
            let (ew, eh) = env.size_mm();
            (ew, eh, 7.3, 10.0)
        }
    };
    (lr_mm / w_mm, tb_mm / h_mm)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum DuplexMode {
    Off = 0,
    LongEdge = 1,
    ShortEdge = 2,
}

impl DuplexMode {
    pub fn label(self) -> &'static str {
        match self {
            DuplexMode::Off => "Simplex (Off)",
            DuplexMode::LongEdge => "Duplex Long Edge",
            DuplexMode::ShortEdge => "Duplex Short Edge",
        }
    }
}

unsafe extern "C" {
    fn capt_encode_page_lbp1120(
        mono_bitmap: *const u8,
        width_bytes: c_int,
        height_lines: c_int,
        page_num: c_int,
        paper_type: c_int,
        out_size: *mut size_t,
    ) -> *mut u8;

    fn ufrii_encode_mmr_page(
        bitmap: *const u8,
        width_bytes: c_int,
        height_lines: c_int,
        out_len: *mut c_int,
    ) -> *mut u8;

    fn ufrii_encode_page_bands(
        bitmap: *const u8,
        width_bytes: c_int,
        height_lines: c_int,
        out_size: *mut size_t,
    ) -> *mut u8;

    fn ufrii_build_job_from_page_streams(
        page_streams: *const *const u8,
        page_lens: *const size_t,
        num_pages: c_int,
        width_bytes: c_int,
        height_lines: c_int,
        paper_type: c_int,
        duplex_mode: c_int,
        out_size: *mut size_t,
    ) -> *mut u8;

    fn ufrii_build_job_from_mmr(
        mmr_pages: *const *const u8,
        mmr_lens: *const c_int,
        num_pages: c_int,
        width_bytes: c_int,
        height_lines: c_int,
        paper_type: c_int,
        duplex_mode: c_int,
        out_size: *mut size_t,
    ) -> *mut u8;

    fn ufrii_encode_job_mf4120(
        page_bitmaps: *const *const u8,
        num_pages: c_int,
        width_bytes: c_int,
        height_lines: c_int,
        paper_type: c_int,
        duplex_mode: c_int,
        out_size: *mut size_t,
    ) -> *mut u8;
}

unsafe fn take_c_buffer(ptr: *mut u8, len: usize) -> Option<Vec<u8>> {
    if ptr.is_null() || len == 0 {
        return None;
    }
    let vec = unsafe {
        let s = slice::from_raw_parts(ptr, len);
        let v = s.to_vec();
        libc::free(ptr as *mut c_void);
        v
    };
    Some(vec)
}

fn expected_bitmap_bytes(width_bytes: usize, height_lines: usize) -> Option<usize> {
    if width_bytes == 0 || height_lines == 0 {
        return None;
    }
    let total = width_bytes.checked_mul(height_lines)?;
    if width_bytes > c_int::MAX as usize || height_lines > c_int::MAX as usize {
        return None;
    }
    Some(total)
}

/// Encodes a 1-bit monochrome page for Canon LBP-1120 (CAPT).
pub fn encode_capt_page(
    mono_bitmap: &[u8],
    width_bytes: usize,
    height_lines: usize,
    page_num: usize,
    paper_type: PaperType,
) -> Option<Vec<u8>> {
    let expected = expected_bitmap_bytes(width_bytes, height_lines)?;
    if mono_bitmap.len() < expected {
        return None;
    }
    let mut out_size: size_t = 0;
    let ptr = unsafe {
        capt_encode_page_lbp1120(
            mono_bitmap.as_ptr(),
            width_bytes as c_int,
            height_lines as c_int,
            page_num.min(c_int::MAX as usize) as c_int,
            paper_type as c_int,
            &mut out_size,
        )
    };
    unsafe { take_c_buffer(ptr, out_size) }
}

/// Encodes a single 1-bit monochrome page into CCITT G4 MMR bytes for Canon MF4120.
pub fn encode_mmr_page(
    mono_bitmap: &[u8],
    width_bytes: usize,
    height_lines: usize,
) -> Option<Vec<u8>> {
    let expected = expected_bitmap_bytes(width_bytes, height_lines)?;
    if mono_bitmap.len() < expected {
        return None;
    }
    let mut out_len: c_int = 0;
    let ptr = unsafe {
        ufrii_encode_mmr_page(
            mono_bitmap.as_ptr(),
            width_bytes as c_int,
            height_lines as c_int,
            &mut out_len,
        )
    };
    if out_len <= 0 {
        if !ptr.is_null() {
            unsafe { libc::free(ptr as *mut c_void) };
        }
        return None;
    }
    unsafe { take_c_buffer(ptr, out_len as usize) }
}

/// Encodes a single 1-bit monochrome page into 256-line BDL band packets
/// (MMR with raw uncompressed fallback per band, skipping all-white bands).
pub fn encode_ufrii_page_bands(
    mono_bitmap: &[u8],
    width_bytes: usize,
    height_lines: usize,
) -> Option<Vec<u8>> {
    let expected = expected_bitmap_bytes(width_bytes, height_lines)?;
    if mono_bitmap.len() < expected {
        return None;
    }
    let mut out_size: size_t = 0;
    let ptr = unsafe {
        ufrii_encode_page_bands(
            mono_bitmap.as_ptr(),
            width_bytes as c_int,
            height_lines as c_int,
            &mut out_size,
        )
    };
    unsafe { take_c_buffer(ptr, out_size) }
}

/// Assembles a UFR II LT CPCA job stream for Canon MF4120 from pre-encoded per-page BDL band streams.
pub fn build_ufrii_job_from_page_streams(
    page_streams: &[&[u8]],
    width_bytes: usize,
    height_lines: usize,
    paper_type: PaperType,
    duplex_mode: DuplexMode,
) -> Option<Vec<u8>> {
    let _ = expected_bitmap_bytes(width_bytes, height_lines)?;
    if page_streams.is_empty()
        || page_streams.len() > c_int::MAX as usize
        || page_streams.iter().any(|p| p.is_empty())
    {
        return None;
    }
    let ptrs: Vec<*const u8> = page_streams.iter().map(|p| p.as_ptr()).collect();
    let lens: Vec<size_t> = page_streams.iter().map(|p| p.len() as size_t).collect();
    let mut out_size: size_t = 0;
    let ptr = unsafe {
        ufrii_build_job_from_page_streams(
            ptrs.as_ptr(),
            lens.as_ptr(),
            ptrs.len() as c_int,
            width_bytes as c_int,
            height_lines as c_int,
            paper_type as c_int,
            duplex_mode as c_int,
            &mut out_size,
        )
    };
    unsafe { take_c_buffer(ptr, out_size) }
}

/// Assembles a UFR II LT CPCA job stream for Canon MF4120 from pre-encoded MMR page buffers.
pub fn build_ufrii_job_from_mmr(
    mmr_pages: &[&[u8]],
    width_bytes: usize,
    height_lines: usize,
    paper_type: PaperType,
    duplex_mode: DuplexMode,
) -> Option<Vec<u8>> {
    let _ = expected_bitmap_bytes(width_bytes, height_lines)?;
    if mmr_pages.is_empty()
        || mmr_pages.len() > c_int::MAX as usize
        || mmr_pages
            .iter()
            .any(|p| p.is_empty() || p.len() > c_int::MAX as usize)
    {
        return None;
    }
    let ptrs: Vec<*const u8> = mmr_pages.iter().map(|p| p.as_ptr()).collect();
    let lens: Vec<c_int> = mmr_pages.iter().map(|p| p.len() as c_int).collect();
    let mut out_size: size_t = 0;
    let ptr = unsafe {
        ufrii_build_job_from_mmr(
            ptrs.as_ptr(),
            lens.as_ptr(),
            ptrs.len() as c_int,
            width_bytes as c_int,
            height_lines as c_int,
            paper_type as c_int,
            duplex_mode as c_int,
            &mut out_size,
        )
    };
    unsafe { take_c_buffer(ptr, out_size) }
}

/// Encodes a multi-page job for Canon MF4120 (UFR II LT) with duplex support.
pub fn encode_ufrii_job(
    pages: &[&[u8]],
    width_bytes: usize,
    height_lines: usize,
    paper_type: PaperType,
    duplex_mode: DuplexMode,
) -> Option<Vec<u8>> {
    let expected = expected_bitmap_bytes(width_bytes, height_lines)?;
    if pages.is_empty()
        || pages.len() > c_int::MAX as usize
        || pages.iter().any(|p| p.len() < expected)
    {
        return None;
    }
    let ptrs: Vec<*const u8> = pages.iter().map(|p| p.as_ptr()).collect();
    let mut out_size: size_t = 0;
    let ptr = unsafe {
        ufrii_encode_job_mf4120(
            ptrs.as_ptr(),
            ptrs.len() as c_int,
            width_bytes as c_int,
            height_lines as c_int,
            paper_type as c_int,
            duplex_mode as c_int,
            &mut out_size,
        )
    };
    unsafe { take_c_buffer(ptr, out_size) }
}

/// Strictly parses a page range string (e.g. "1-3, 5" or "all") into 0-based page indices.
pub fn parse_page_range_strict(range_str: &str, max_pages: usize) -> Result<Vec<usize>, String> {
    if max_pages == 0 {
        return Err("No pages in document".to_string());
    }
    let trimmed = range_str.trim();
    if trimmed.is_empty() {
        return Err("Enter page numbers (e.g. 1-3, 5)".to_string());
    }
    if trimmed.eq_ignore_ascii_case("all") {
        return Ok((0..max_pages).collect());
    }
    if trimmed.eq_ignore_ascii_case("odd") {
        return Ok((0..max_pages).step_by(2).collect());
    }
    if trimmed.eq_ignore_ascii_case("even") {
        if max_pages < 2 {
            return Err("Document has only 1 page (no even pages)".to_string());
        }
        return Ok((1..max_pages).step_by(2).collect());
    }
    let mut pages = Vec::new();
    for raw_part in trimmed.split(',') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err("Empty segment in range".to_string());
        }
        if let Some((start_s, end_s)) = part.split_once('-') {
            let start = start_s
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("Invalid number in \"{part}\""))?;
            let end = end_s
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("Invalid number in \"{part}\""))?;
            if start < 1 || end > max_pages || start > end {
                return Err(format!("Range {part} out of bounds (1-{max_pages})"));
            }
            for p in (start - 1)..end {
                if !pages.contains(&p) {
                    pages.push(p);
                }
            }
        } else {
            let single = part
                .parse::<usize>()
                .map_err(|_| format!("Invalid page \"{part}\""))?;
            if single < 1 || single > max_pages {
                return Err(format!("Page {single} out of range (1-{max_pages})"));
            }
            let idx = single - 1;
            if !pages.contains(&idx) {
                pages.push(idx);
            }
        }
    }
    Ok(pages)
}
