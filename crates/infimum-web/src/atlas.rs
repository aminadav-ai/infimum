//! HiDPI Unicode Glyph Atlas built at startup via `fontdue`.
//!
//! Uses free, open-source system fonts (`Ubuntu-R`, `Ubuntu-B`, `UbuntuMono-R`,
//! with automatic per-glyph fallback to `DejaVuSans` for symbols like `₪`, `✓`, `⚙`).
//!
//! Layout:
//! - 3 font styles stacked vertically:
//!   - Style 0 (Regular): rows 0..11
//!   - Style 1 (Bold):    rows 11..22
//!   - Style 2 (Mono):    rows 22..33
//! - 16 columns x 11 rows = 176 glyph slots per style (`0..175`).
//! - Cell size: 64x64 px -> total texture size: 1024 x 2112 (R8Unorm).
//! - Glyphs are LEFT-ALIGNED with true horizontal bearing (`pad_x = 4 + xmin`)
//!   and exact TrueType `advance_width` metrics are exported in `advances_256`
//!   so capsules achieve Chrome/native-grade proportional spacing.

use fontdue::{Font, FontSettings};
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;

pub const ATLAS_COLS: u32 = 32;
pub const ATLAS_SLOTS_PER_STYLE: usize = 176;
pub const ATLAS_STYLES: u32 = 3;
pub const STATIC_ATLAS_SLOTS: u32 = (ATLAS_SLOTS_PER_STYLE as u32) * ATLAS_STYLES; // 528
pub const STATIC_ATLAS_ROWS: u32 = STATIC_ATLAS_SLOTS.div_ceil(ATLAS_COLS); // 17
pub const ATLAS_CELL_PX: u32 = 64;
pub const ATLAS_WIDTH: u32 = ATLAS_COLS * ATLAS_CELL_PX; // 2048
/// Color emoji RGBA8 atlas dimensions (16x16 grid of 64x64 cells = 1024x1024 = 4 MB).
pub const COLOR_ATLAS_COLS: u32 = 16;
pub const COLOR_ATLAS_ROWS: u32 = 16;
pub const COLOR_ATLAS_SLOTS: u32 = COLOR_ATLAS_COLS * COLOR_ATLAS_ROWS;
pub const COLOR_ATLAS_WIDTH: u32 = COLOR_ATLAS_COLS * ATLAS_CELL_PX;
pub const COLOR_ATLAS_HEIGHT: u32 = COLOR_ATLAS_ROWS * ATLAS_CELL_PX;
pub const ATLAS_HEIGHT: u32 = STATIC_ATLAS_ROWS * ATLAS_CELL_PX; // 1088 (static base rows)
pub const ATLAS_FONT_PX: f32 = 48.0;

pub struct GlyphAtlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>, // single-channel alpha (R8Unorm)
    /// Exact TrueType horizontal advance in 1/256ths of `size` for `[style][slot]`.
    pub advances_256: [[i32; ATLAS_SLOTS_PER_STYLE]; 3],
}

#[cfg(not(target_arch = "wasm32"))]
const EMBEDDED_FALLBACK_FONT: &[u8] = include_bytes!("../assets/fallback.ttf");

#[cfg(not(target_arch = "wasm32"))]
fn win_font(name: &str) -> String {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    format!("{windir}\\Fonts\\{name}")
}

#[cfg(not(target_arch = "wasm32"))]
fn try_load_font_with_fallbacks(candidates: &[String]) -> Option<Font> {
    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                return Some(font);
            }
        }
    }
    None
}

/// Map atlas slot `0..175` back to its Unicode character.
pub fn atlas_slot_to_char(slot: u32) -> Option<char> {
    match slot {
        0..=94 => char::from_u32(32 + slot),
        96..=127 => char::from_u32(0x0410 + (slot - 96)),
        128..=159 => char::from_u32(0x0430 + (slot - 128)),
        160 => Some('\u{0401}'),
        161 => Some('\u{0451}'),
        162 => Some('₪'),
        163 => Some('✓'),
        164 => Some('№'),
        165 => Some('—'),
        166 => Some('•'),
        167 => Some('→'),
        168 => Some('■'),
        169 => Some('⚙'),
        170 => Some('€'),
        _ => None,
    }
}

impl GlyphAtlas {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn build_system_atlas() -> Self {
        let regular_candidates = vec![
            // Linux (prefer static TTFs before variable-font Ubuntu symlinks)
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/TTF/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf".to_string(),
            // macOS
            "/System/Library/Fonts/Supplemental/Arial.ttf".to_string(),
            "/System/Library/Fonts/Supplemental/Verdana.ttf".to_string(),
            "/Library/Fonts/Arial.ttf".to_string(),
            "/System/Library/Fonts/Helvetica.ttc".to_string(),
            // Windows
            win_font("segoeui.ttf"),
            win_font("arial.ttf"),
            win_font("calibri.ttf"),
        ];
        let bold_candidates = vec![
            // Linux (static bold TTFs before variable-font Ubuntu-B.ttf)
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf".to_string(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".to_string(),
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf".to_string(),
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf".to_string(),
            // macOS
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf".to_string(),
            "/System/Library/Fonts/Supplemental/Verdana Bold.ttf".to_string(),
            "/Library/Fonts/Arial Bold.ttf".to_string(),
            // Windows
            win_font("segoeuib.ttf"),
            win_font("arialbd.ttf"),
            win_font("calibrib.ttf"),
        ];
        let mono_candidates = vec![
            // Linux
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf".to_string(),
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf".to_string(),
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf".to_string(),
            "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf".to_string(),
            // macOS
            "/System/Library/Fonts/Supplemental/Courier New.ttf".to_string(),
            "/System/Library/Fonts/Supplemental/Andale Mono.ttf".to_string(),
            "/Library/Fonts/Courier New.ttf".to_string(),
            "/System/Library/Fonts/Menlo.ttc".to_string(),
            // Windows
            win_font("consola.ttf"),
            win_font("lucon.ttf"),
            win_font("cour.ttf"),
        ];
        let symbol_candidates = vec![
            // Linux
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/TTF/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf".to_string(),
            // macOS
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf".to_string(),
            "/System/Library/Fonts/Supplemental/Arial.ttf".to_string(),
            // Windows
            win_font("seguisym.ttf"),
            win_font("segoeui.ttf"),
            win_font("arial.ttf"),
        ];

        let regular = try_load_font_with_fallbacks(&regular_candidates).unwrap_or_else(|| {
            Font::from_bytes(EMBEDDED_FALLBACK_FONT, FontSettings::default())
                .expect("Embedded fallback TrueType font must be valid")
        });
        let bold = try_load_font_with_fallbacks(&bold_candidates);
        let mono = try_load_font_with_fallbacks(&mono_candidates);
        let symbol_fallback = try_load_font_with_fallbacks(&symbol_candidates);

        Self::build_from_fonts(
            &regular,
            bold.as_ref().unwrap_or(&regular),
            mono.as_ref().unwrap_or(&regular),
            symbol_fallback.as_ref().unwrap_or(&regular),
        )
    }

    #[allow(dead_code)]
    pub fn build_from_font_bytes(regular_bytes: &[u8]) -> Result<Self, String> {
        Self::build_from_font_styles(regular_bytes, None, None)
    }

    /// Build a 3-style (`Regular`, `Bold`, `Mono`) Unicode glyph atlas from raw TrueType bytes.
    /// Any omitted or empty `bold_bytes` / `mono_bytes` gracefully falls back to `regular_bytes`.
    #[allow(dead_code)]
    pub fn build_from_font_styles(
        regular_bytes: &[u8],
        bold_bytes: Option<&[u8]>,
        mono_bytes: Option<&[u8]>,
    ) -> Result<Self, String> {
        let regular = Font::from_bytes(regular_bytes, FontSettings::default())
            .map_err(|e| format!("Invalid Regular TrueType font: {e}"))?;
        let bold = match bold_bytes.filter(|b| !b.is_empty()) {
            Some(bytes) => Some(
                Font::from_bytes(bytes, FontSettings::default())
                    .map_err(|e| format!("Invalid Bold TrueType font: {e}"))?,
            ),
            None => None,
        };
        let mono = match mono_bytes.filter(|b| !b.is_empty()) {
            Some(bytes) => Some(
                Font::from_bytes(bytes, FontSettings::default())
                    .map_err(|e| format!("Invalid Mono TrueType font: {e}"))?,
            ),
            None => None,
        };
        Ok(Self::build_from_fonts(
            &regular,
            bold.as_ref().unwrap_or(&regular),
            mono.as_ref().unwrap_or(&regular),
            &regular,
        ))
    }

    fn build_from_fonts(regular: &Font, bold: &Font, mono: &Font, symbol_fallback: &Font) -> Self {
        let fonts = [regular, bold, mono];
        let mut pixels = vec![0u8; (ATLAS_WIDTH * ATLAS_HEIGHT) as usize];
        let mut advances_256 = [[140i32; ATLAS_SLOTS_PER_STYLE]; 3];
        let baseline_y = 48i32;

        for (style_idx, primary_font) in fonts.iter().enumerate() {
            for slot in 0..(ATLAS_SLOTS_PER_STYLE as u32) {
                let Some(ch) = atlas_slot_to_char(slot) else {
                    continue;
                };
                // Pick primary font if it contains the glyph, else fall back to DejaVuSans (for ₪, ✓, ⚙, etc.)
                let font = if primary_font.lookup_glyph_index(ch) != 0 {
                    *primary_font
                } else {
                    symbol_fallback
                };

                let (metrics, bitmap) = font.rasterize(ch, ATLAS_FONT_PX);
                let adv_norm = ((metrics.advance_width / ATLAS_FONT_PX) * 256.0).round() as i32;
                advances_256[style_idx][slot as usize] = adv_norm.clamp(48, 340);

                if ch == ' ' || metrics.width == 0 || metrics.height == 0 {
                    continue;
                }

                let global_slot = (style_idx as u32) * (ATLAS_SLOTS_PER_STYLE as u32) + slot;
                let col = global_slot % ATLAS_COLS;
                let row = global_slot / ATLAS_COLS;
                let cell_x = (col * ATLAS_CELL_PX) as i32;
                let cell_y = (row * ATLAS_CELL_PX) as i32;

                // Left-align glyph inside cell using true horizontal bearing (`xmin`) — NO centering jitter!
                let pad_x = 3 + metrics.xmin.clamp(-2, 10);
                let top_y = baseline_y - (metrics.height as i32) - metrics.ymin;

                for gy in 0..metrics.height {
                    let dst_y = cell_y + top_y + (gy as i32);
                    if dst_y < cell_y || dst_y >= cell_y + (ATLAS_CELL_PX as i32) {
                        continue;
                    }
                    for gx in 0..metrics.width {
                        let dst_x = cell_x + pad_x + (gx as i32);
                        if dst_x < cell_x || dst_x >= cell_x + (ATLAS_CELL_PX as i32) {
                            continue;
                        }
                        let alpha = bitmap[gy * metrics.width + gx];
                        let idx = (dst_y as u32 * ATLAS_WIDTH + dst_x as u32) as usize;
                        pixels[idx] = alpha;
                    }
                }
            }
        }

        Self {
            width: ATLAS_WIDTH,
            height: ATLAS_HEIGHT,
            pixels,
            advances_256,
        }
    }
}

/// Result of resolving a dynamic Unicode codepoint against the GPU glyph caches.
pub enum ResolvedGlyph {
    /// Monochrome alpha-mask glyph in the R8Unorm dynamic atlas (`slot >= STATIC_ATLAS_SLOTS`).
    Mono {
        slot: u32,
        upload: Option<(u32, u32, Box<[u8; 4096]>)>,
    },
    /// Full-color RGBA8 emoji glyph in the 16x16 color atlas (`slot in 0..256`).
    Color {
        slot: u32,
        upload: Option<(u32, u32, Vec<u8>)>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
fn is_emoji_candidate(cp: u32) -> bool {
    matches!(cp, 0x1F000..=0x1FFFF | 0x2600..=0x27BF | 0x2300..=0x23FF | 0x2B00..=0x2BFF | 0x00A9 | 0x00AE | 0x2122)
}

/// Dynamic LRU glyph cache occupying slots `[STATIC_ATLAS_SLOTS .. cols * rows)` in the GPU atlas.
/// Supports arbitrary Unicode (Hebrew, Chinese/CJK, Arabic, Greek, Emoji, etc.) on demand.
pub struct DynamicGlyphCache {
    cols: u32,
    rows: u32,
    max_slots: u32,
    next_free_slot: u32,
    tick: u64,
    map: HashMap<(u32, u8), (u32, u64)>,
    slot_owner: Vec<Option<(u32, u8)>>,
    color_next_free: u32,
    color_map: HashMap<u32, (u32, u64)>,
    color_slot_owner: Vec<Option<u32>>,
    #[cfg(not(target_arch = "wasm32"))]
    fonts_loaded: bool,
    #[cfg(not(target_arch = "wasm32"))]
    fallback_fonts: Vec<Font>,
    #[cfg(not(target_arch = "wasm32"))]
    cjk_fonts_loaded: bool,
    #[cfg(not(target_arch = "wasm32"))]
    cjk_font_files: Vec<Vec<u8>>,
    #[cfg(not(target_arch = "wasm32"))]
    emoji_font_loaded: bool,
    #[cfg(not(target_arch = "wasm32"))]
    emoji_font_bytes: Option<Vec<u8>>,
    #[cfg(target_arch = "wasm32")]
    canvas_ctx: Option<web_sys::CanvasRenderingContext2d>,
}

impl DynamicGlyphCache {
    pub fn new(cols: u32, rows: u32) -> Self {
        let max_slots = (cols * rows).min(2048);
        Self {
            cols,
            rows,
            max_slots,
            next_free_slot: STATIC_ATLAS_SLOTS,
            tick: 0,
            map: HashMap::new(),
            slot_owner: vec![None; max_slots as usize],
            color_next_free: 0,
            color_map: HashMap::new(),
            color_slot_owner: vec![None; COLOR_ATLAS_SLOTS as usize],
            #[cfg(not(target_arch = "wasm32"))]
            fonts_loaded: false,
            #[cfg(not(target_arch = "wasm32"))]
            fallback_fonts: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            cjk_fonts_loaded: false,
            #[cfg(not(target_arch = "wasm32"))]
            cjk_font_files: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            emoji_font_loaded: false,
            #[cfg(not(target_arch = "wasm32"))]
            emoji_font_bytes: None,
            #[cfg(target_arch = "wasm32")]
            canvas_ctx: None,
        }
    }

    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.next_free_slot = STATIC_ATLAS_SLOTS;
        self.tick = 0;
        self.map.clear();
        self.slot_owner.fill(None);
        self.color_next_free = 0;
        self.color_map.clear();
        self.color_slot_owner.fill(None);
    }

    fn alloc_color_slot(&mut self, cp: u32) -> (u32, u32, u32) {
        let slot = if self.color_next_free < COLOR_ATLAS_SLOTS {
            let s = self.color_next_free;
            self.color_next_free += 1;
            s
        } else {
            let mut lru_slot = 0u32;
            let mut lru_tick = u64::MAX;
            for &(s, t) in self.color_map.values() {
                if t < lru_tick {
                    lru_tick = t;
                    lru_slot = s;
                }
            }
            if let Some(old_cp) = self.color_slot_owner[lru_slot as usize].take() {
                self.color_map.remove(&old_cp);
            }
            lru_slot
        };
        self.color_map.insert(cp, (slot, self.tick));
        self.color_slot_owner[slot as usize] = Some(cp);
        let tex_x = (slot % COLOR_ATLAS_COLS) * ATLAS_CELL_PX;
        let tex_y = (slot / COLOR_ATLAS_COLS) * ATLAS_CELL_PX;
        (slot, tex_x, tex_y)
    }

    /// Resolve `(codepoint, style)` to either a color RGBA emoji slot or a monochrome R8 slot.
    pub fn resolve(&mut self, cp: u32, style: u8) -> ResolvedGlyph {
        self.tick = self.tick.wrapping_add(1);
        if let Some((slot, last_used)) = self.color_map.get_mut(&cp) {
            *last_used = self.tick;
            return ResolvedGlyph::Color { slot: *slot, upload: None };
        }
        let key = (cp, style.min(2));
        if let Some((slot, last_used)) = self.map.get_mut(&key) {
            *last_used = self.tick;
            return ResolvedGlyph::Mono { slot: *slot, upload: None };
        }

        let alloc_mono_slot = |this: &mut Self, tile: [u8; 4096]| -> ResolvedGlyph {
            let slot = if this.next_free_slot < this.max_slots {
                let s = this.next_free_slot;
                this.next_free_slot += 1;
                s
            } else {
                let mut lru_slot = STATIC_ATLAS_SLOTS;
                let mut lru_tick = u64::MAX;
                for &(s, t) in this.map.values() {
                    if t < lru_tick {
                        lru_tick = t;
                        lru_slot = s;
                    }
                }
                if let Some(old_key) = this.slot_owner[lru_slot as usize].take() {
                    this.map.remove(&old_key);
                }
                lru_slot
            };
            this.map.insert(key, (slot, this.tick));
            this.slot_owner[slot as usize] = Some(key);
            let tex_x = (slot % this.cols) * ATLAS_CELL_PX;
            let tex_y = (slot / this.cols) * ATLAS_CELL_PX;
            ResolvedGlyph::Mono {
                slot,
                upload: Some((tex_x, tex_y, Box::new(tile))),
            }
        };

        #[cfg(not(target_arch = "wasm32"))]
        {
            if is_emoji_candidate(cp) {
                if let Some(rgba) = self.rasterize_color_emoji_tile(cp) {
                    let (slot, tex_x, tex_y) = self.alloc_color_slot(cp);
                    return ResolvedGlyph::Color {
                        slot,
                        upload: Some((tex_x, tex_y, rgba)),
                    };
                }
            }
            let tile = self.rasterize_tile(cp, key.1);
            alloc_mono_slot(self, tile)
        }

        #[cfg(target_arch = "wasm32")]
        {
            match self.rasterize_canvas_tile(cp, key.1) {
                CanvasTile::Color(rgba) => {
                    let (slot, tex_x, tex_y) = self.alloc_color_slot(cp);
                    ResolvedGlyph::Color {
                        slot,
                        upload: Some((tex_x, tex_y, rgba)),
                    }
                }
                CanvasTile::Mono(tile) => alloc_mono_slot(self, tile),
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ensure_emoji_font(&mut self) {
        if self.emoji_font_loaded {
            return;
        }
        self.emoji_font_loaded = true;
        let candidates: Vec<String> = vec![
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf".to_string(),
            "/usr/share/fonts/noto/NotoColorEmoji.ttf".to_string(),
            "/usr/share/fonts/google-noto-emoji/NotoColorEmoji.ttf".to_string(),
            "/System/Library/Fonts/Apple Color Emoji.ttc".to_string(),
            win_font("seguiemj.ttf"),
        ];
        for p in &candidates {
            if let Ok(bytes) = fs::read(p) {
                if skrifa::FontRef::from_index(&bytes, 0).is_ok() {
                    self.emoji_font_bytes = Some(bytes);
                    return;
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Ok(out) = std::process::Command::new("fc-match")
                .args(["-f", "%{file}\n", "emoji"])
                .output()
            {
                if out.status.success() {
                    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !p.is_empty() && !candidates.contains(&p) {
                        if let Ok(bytes) = fs::read(&p) {
                            if skrifa::FontRef::from_index(&bytes, 0).is_ok() {
                                self.emoji_font_bytes = Some(bytes);
                            }
                        }
                    }
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn rasterize_color_emoji_tile(&mut self, cp: u32) -> Option<Vec<u8>> {
        use skrifa::bitmap::{BitmapData, BitmapStrikes};
        use skrifa::MetadataProvider;
        self.ensure_emoji_font();
        let bytes = self.emoji_font_bytes.as_ref()?;
        let ch = char::from_u32(cp)?;
        let font = skrifa::FontRef::from_index(bytes, 0).ok()?;
        let gid = font.charmap().map(ch)?;
        let strikes = BitmapStrikes::new(&font);
        let glyph = strikes.glyph_for_size(skrifa::instance::Size::new(128.0), gid)?;
        let png_bytes = match glyph.data {
            BitmapData::Png(data) => data,
            _ => return None,
        };
        let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        let src_w = info.width as usize;
        let src_h = info.height as usize;
        if src_w == 0 || src_h == 0 {
            return None;
        }
        let raw = &buf[..info.buffer_size()];
        let mut src_rgba = vec![0u8; src_w * src_h * 4];
        match info.color_type {
            png::ColorType::Rgba => src_rgba.copy_from_slice(&raw[..src_w * src_h * 4]),
            png::ColorType::Rgb => {
                for i in 0..(src_w * src_h) {
                    src_rgba[i * 4] = raw[i * 3];
                    src_rgba[i * 4 + 1] = raw[i * 3 + 1];
                    src_rgba[i * 4 + 2] = raw[i * 3 + 2];
                    src_rgba[i * 4 + 3] = 255;
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for i in 0..(src_w * src_h) {
                    let g = raw[i * 2];
                    src_rgba[i * 4] = g;
                    src_rgba[i * 4 + 1] = g;
                    src_rgba[i * 4 + 2] = g;
                    src_rgba[i * 4 + 3] = raw[i * 2 + 1];
                }
            }
            png::ColorType::Grayscale => {
                for i in 0..(src_w * src_h) {
                    let g = raw[i];
                    src_rgba[i * 4] = g;
                    src_rgba[i * 4 + 1] = g;
                    src_rgba[i * 4 + 2] = g;
                    src_rgba[i * 4 + 3] = 255;
                }
            }
            _ => return None,
        }
        let max_dim = 54.0f32;
        let scale = (max_dim / src_w as f32).min(max_dim / src_h as f32);
        let dst_w = ((src_w as f32 * scale).round() as usize).clamp(1, 58);
        let dst_h = ((src_h as f32 * scale).round() as usize).clamp(1, 58);
        let off_x = (64usize.saturating_sub(dst_w)) / 2;
        let off_y = (58usize.saturating_sub(dst_h)) / 2 + 2;
        let mut out = vec![0u8; 64 * 64 * 4];
        for dy in 0..dst_h {
            let sy_f = ((dy as f32 + 0.5) * src_h as f32 / dst_h as f32 - 0.5)
                .clamp(0.0, (src_h - 1) as f32);
            let y0 = sy_f.floor() as usize;
            let y1 = (y0 + 1).min(src_h - 1);
            let fy = sy_f - y0 as f32;
            for dx in 0..dst_w {
                let sx_f = ((dx as f32 + 0.5) * src_w as f32 / dst_w as f32 - 0.5)
                    .clamp(0.0, (src_w - 1) as f32);
                let x0 = sx_f.floor() as usize;
                let x1 = (x0 + 1).min(src_w - 1);
                let fx = sx_f - x0 as f32;
                let i00 = (y0 * src_w + x0) * 4;
                let i10 = (y0 * src_w + x1) * 4;
                let i01 = (y1 * src_w + x0) * 4;
                let i11 = (y1 * src_w + x1) * 4;
                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;
                let o = ((off_y + dy) * 64 + (off_x + dx)) * 4;
                for c in 0..4 {
                    let v = src_rgba[i00 + c] as f32 * w00
                        + src_rgba[i10 + c] as f32 * w10
                        + src_rgba[i01 + c] as f32 * w01
                        + src_rgba[i11 + c] as f32 * w11;
                    out[o + c] = v.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        Some(out)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ensure_fallback_fonts(&mut self) {
        if self.fonts_loaded {
            return;
        }
        self.fonts_loaded = true;
        // Fast tier only: compact vector fonts (<= 2.5 MB) for Latin Extended, Symbols,
        // Hebrew, Arabic, Greek. Large CJK collections (15-25 MB TTCs) are NOT parsed
        // eagerly via `fontdue` (which expands 65k+ CFF glyphs into ~450 MB RAM each
        // and stalls the UI thread for seconds); instead they are loaded lazily on
        // demand via zero-copy `skrifa` in `rasterize_skrifa_cjk_tile`.
        let mut paths: Vec<String> = vec![
            // Linux: broad Unicode, Symbols, Hebrew, Arabic, Greek
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/TTF/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/ancient-scripts/Symbola_hint.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/freefont/FreeSans.ttf".to_string(),
            // macOS
            "/System/Library/Fonts/Supplemental/ArialHB.ttc".to_string(),
            "/System/Library/Fonts/HelveticaNeue.ttc".to_string(),
            // Windows
            win_font("segoeui.ttf"),
            win_font("arial.ttf"),
            win_font("seguisym.ttf"),
        ];
        let mut has_hebrew = false;
        let mut has_arabic = false;
        for p in &paths {
            if std::path::Path::new(p).exists() {
                if p.contains("Hebrew") || p.contains("ArialHB") {
                    has_hebrew = true;
                }
                if p.contains("Arabic") {
                    has_arabic = true;
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            let mut queries = Vec::new();
            if !has_hebrew {
                queries.push(":lang=he");
            }
            if !has_arabic {
                queries.push(":lang=ar");
            }
            for query in queries {
                if let Ok(out) = std::process::Command::new("fc-match")
                    .args(["-f", "%{file}\n", query])
                    .output()
                {
                    if out.status.success() {
                        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        if !p.is_empty() && !paths.contains(&p) {
                            paths.push(p);
                        }
                    }
                }
            }
        }

        let mut seen = std::collections::HashSet::new();
        for path in paths {
            if !seen.insert(path.clone()) {
                continue;
            }
            if let Ok(meta) = fs::metadata(&path) {
                if meta.len() > 2_500_000 {
                    continue;
                }
            }
            if let Ok(bytes) = fs::read(&path) {
                if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                    self.fallback_fonts.push(font);
                }
            }
        }
        if let Ok(emb) = Font::from_bytes(EMBEDDED_FALLBACK_FONT, FontSettings::default()) {
            self.fallback_fonts.push(emb);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ensure_cjk_fonts(&mut self) {
        if self.cjk_fonts_loaded {
            return;
        }
        self.cjk_fonts_loaded = true;
        let candidates: Vec<String> = vec![
            // Linux CJK collections (zero-copy via skrifa — never parsed eagerly)
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".to_string(),
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc".to_string(),
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc".to_string(),
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf".to_string(),
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc".to_string(),
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc".to_string(),
            // macOS
            "/System/Library/Fonts/PingFang.ttc".to_string(),
            "/System/Library/Fonts/Hiragino Sans GB.ttc".to_string(),
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf".to_string(),
            // Windows
            win_font("msyh.ttc"),
            win_font("simsun.ttc"),
            win_font("malgun.ttf"),
        ];
        for p in &candidates {
            if let Ok(bytes) = fs::read(p) {
                if skrifa::FontRef::from_index(&bytes, 0).is_ok() {
                    self.cjk_font_files.push(bytes);
                    return;
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Ok(out) = std::process::Command::new("fc-match")
                .args(["-f", "%{file}\n", ":lang=zh-cn"])
                .output()
            {
                if out.status.success() {
                    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !p.is_empty() {
                        if let Ok(bytes) = fs::read(&p) {
                            if skrifa::FontRef::from_index(&bytes, 0).is_ok() {
                                self.cjk_font_files.push(bytes);
                            }
                        }
                    }
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn rasterize_skrifa_cjk_tile(&mut self, ch: char, style: u8) -> Option<[u8; 4096]> {
        use skrifa::instance::{LocationRef, Size};
        use skrifa::outline::DrawSettings;
        use skrifa::MetadataProvider;

        self.ensure_cjk_fonts();
        let px_size = 48.0f32;
        let size = Size::new(px_size);
        let loc = LocationRef::default();
        for bytes in &self.cjk_font_files {
            // Prefer index 2 (Simplified Chinese SC in NotoSansCJK.ttc), then 0, 1, 3.
            for idx in [2u32, 0, 1, 3] {
                let Ok(font) = skrifa::FontRef::from_index(bytes, idx) else {
                    continue;
                };
                let Some(gid) = font.charmap().map(ch) else {
                    continue;
                };
                if gid.to_u32() == 0 {
                    continue;
                }
                let outlines = font.outline_glyphs();
                let Some(outline) = outlines.get(gid) else {
                    continue;
                };
                let mut pen = SkrifaScanlinePen::default();
                let settings = DrawSettings::unhinted(size, loc);
                if outline.draw(settings, &mut pen).is_err() || pen.edges.is_empty() {
                    continue;
                }
                let adv = font
                    .glyph_metrics(size, loc)
                    .advance_width(gid)
                    .unwrap_or(px_size);
                return Some(pen.rasterize_64x64(adv, style == 1));
            }
        }
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn rasterize_tile(&mut self, cp: u32, style: u8) -> [u8; 4096] {
        self.ensure_fallback_fonts();
        let mut tile = [0u8; 4096];
        let Some(ch) = char::from_u32(cp) else {
            return tile;
        };
        let mut chosen: Option<usize> = None;
        for (idx, font) in self.fallback_fonts.iter().enumerate() {
            if font.lookup_glyph_index(ch) != 0 {
                chosen = Some(idx);
                break;
            }
        }
        let Some(font_idx) = chosen else {
            if let Some(cjk_tile) = self.rasterize_skrifa_cjk_tile(ch, style) {
                return cjk_tile;
            }
            for y in 12..50 {
                for x in 10..42 {
                    if y == 12 || y == 49 || x == 10 || x == 41 {
                        tile[y * 64 + x] = 180;
                    }
                }
            }
            return tile;
        };

        let font = &self.fallback_fonts[font_idx];
        let mut px = ATLAS_FONT_PX;
        let (mut metrics, mut bitmap) = font.rasterize(ch, px);
        if metrics.width > 56 || metrics.height > 56 {
            let scale = 54.0 / (metrics.width.max(metrics.height) as f32);
            px = (ATLAS_FONT_PX * scale).clamp(24.0, ATLAS_FONT_PX);
            let res = font.rasterize(ch, px);
            metrics = res.0;
            bitmap = res.1;
        }
        if metrics.width == 0 || metrics.height == 0 {
            return tile;
        }

        let baseline_y = 48i32;
        let pad_x = 3 + metrics.xmin.clamp(-2, 10);
        let top_y = (baseline_y - (metrics.height as i32) - metrics.ymin)
            .clamp(2, (62 - metrics.height as i32).max(2));
        let bold_smear = style == 1;

        for gy in 0..metrics.height {
            let dst_y = top_y + (gy as i32);
            if !(0..64).contains(&dst_y) {
                continue;
            }
            for gx in 0..metrics.width {
                let dst_x = pad_x + (gx as i32);
                if !(0..64).contains(&dst_x) {
                    continue;
                }
                let a = bitmap[gy * metrics.width + gx];
                let idx = (dst_y as usize) * 64 + (dst_x as usize);
                if a > tile[idx] {
                    tile[idx] = a;
                }
                if bold_smear && dst_x + 1 < 64 {
                    let idx2 = (dst_y as usize) * 64 + ((dst_x + 1) as usize);
                    let a2 = ((a as u16 * 3) / 4) as u8;
                    if a2 > tile[idx2] {
                        tile[idx2] = a2;
                    }
                }
            }
        }
        tile
    }

    #[cfg(target_arch = "wasm32")]
    fn ensure_canvas_ctx(&mut self) -> Option<&web_sys::CanvasRenderingContext2d> {
        use wasm_bindgen::JsCast;
        if self.canvas_ctx.is_none() {
            let window = web_sys::window()?;
            let document = window.document()?;
            let el = document.create_element("canvas").ok()?;
            let canvas: web_sys::HtmlCanvasElement = el.dyn_into().ok()?;
            canvas.set_width(ATLAS_CELL_PX);
            canvas.set_height(ATLAS_CELL_PX);
            let ctx = canvas
                .get_context("2d")
                .ok()??
                .dyn_into::<web_sys::CanvasRenderingContext2d>()
                .ok()?;
            self.canvas_ctx = Some(ctx);
        }
        self.canvas_ctx.as_ref()
    }

    #[cfg(target_arch = "wasm32")]
    fn rasterize_canvas_tile(&mut self, cp: u32, style: u8) -> CanvasTile {
        let mut tile = [0u8; 4096];
        let Some(ch) = char::from_u32(cp) else {
            return CanvasTile::Mono(tile);
        };
        let Some(ctx) = self.ensure_canvas_ctx() else {
            return CanvasTile::Mono(tile);
        };
        ctx.clear_rect(0.0, 0.0, 64.0, 64.0);
        let font_css = match style {
            1 => "600 44px system-ui, -apple-system, 'Noto Sans CJK SC', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans Hebrew', 'Arial Hebrew', 'Apple Color Emoji', 'Segoe UI Emoji', 'Noto Color Emoji', sans-serif",
            2 => "44px ui-monospace, 'Noto Sans Mono CJK SC', 'JetBrains Mono', 'Apple Color Emoji', 'Segoe UI Emoji', 'Noto Color Emoji', monospace",
            _ => "44px system-ui, -apple-system, 'Noto Sans CJK SC', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans Hebrew', 'Arial Hebrew', 'Apple Color Emoji', 'Segoe UI Emoji', 'Noto Color Emoji', sans-serif",
        };
        ctx.set_font(font_css);
        ctx.set_fill_style_str("#ffffff");
        ctx.set_text_baseline("alphabetic");
        ctx.set_text_align("left");
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let _ = ctx.fill_text_with_max_width(s, 3.0, 48.0, 58.0);
        if let Ok(img) = ctx.get_image_data(0.0, 0.0, 64.0, 64.0) {
            let data = img.data();
            let mut has_color = false;
            for i in 0..4096 {
                let r = data[i * 4];
                let g = data[i * 4 + 1];
                let b = data[i * 4 + 2];
                let a = data[i * 4 + 3];
                tile[i] = a;
                if a > 24 && (r.abs_diff(g) > 14 || g.abs_diff(b) > 14 || r.abs_diff(b) > 14) {
                    has_color = true;
                }
            }
            if has_color {
                return CanvasTile::Color(data.0);
            }
        }
        CanvasTile::Mono(tile)
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct SkrifaScanlinePen {
    edges: Vec<(f32, f32, f32, f32)>,
    cur_x: f32,
    cur_y: f32,
    start_x: f32,
    start_y: f32,
    has_start: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl SkrifaScanlinePen {
    fn push_edge(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        if (y1 - y0).abs() > 1e-4 {
            self.edges.push((x0, y0, x1, y1));
        }
    }

    fn rasterize_64x64(&self, advance: f32, bold: bool) -> [u8; 4096] {
        let mut tile = [0u8; 4096];
        if self.edges.is_empty() {
            return tile;
        }
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(x0, y0, x1, y1) in &self.edges {
            min_x = min_x.min(x0).min(x1);
            max_x = max_x.max(x0).max(x1);
            min_y = min_y.min(y0).min(y1);
            max_y = max_y.max(y0).max(y1);
        }
        let gw = (max_x - min_x).max(1.0);
        let gh = (max_y - min_y).max(1.0);
        let fit_scale = (56.0 / gw).min(54.0 / gh).min(1.0);
        let mut base_y = 50.0f32;
        let top_y = base_y - max_y * fit_scale;
        let bot_y = base_y - min_y * fit_scale;
        if top_y < 2.0 {
            base_y += 2.0 - top_y;
        } else if bot_y > 62.0 {
            base_y -= bot_y - 62.0;
        }
        let left_margin = if advance > gw {
            ((64.0 - gw * fit_scale) * 0.5).clamp(2.0, 12.0)
        } else {
            ((64.0 - gw * fit_scale) * 0.5).max(2.0)
        };
        let off_x = left_margin - min_x * fit_scale;

        let mut xings: Vec<(f32, i32)> = Vec::with_capacity(32);
        const SUB_Y: usize = 4;
        for py in 0..64usize {
            let mut row_cov = [0u16; 64];
            for sy in 0..SUB_Y {
                let y = py as f32 + (sy as f32 + 0.5) / (SUB_Y as f32);
                xings.clear();
                for &(ex0, ey0, ex1, ey1) in &self.edges {
                    let sy0 = base_y - ey0 * fit_scale;
                    let sy1 = base_y - ey1 * fit_scale;
                    let (dir, y_lo, y_hi, x_lo, x_hi) = if sy0 < sy1 {
                        (1i32, sy0, sy1, off_x + ex0 * fit_scale, off_x + ex1 * fit_scale)
                    } else {
                        (-1i32, sy1, sy0, off_x + ex1 * fit_scale, off_x + ex0 * fit_scale)
                    };
                    if y >= y_lo && y < y_hi {
                        let t = (y - y_lo) / (y_hi - y_lo);
                        xings.push((x_lo + t * (x_hi - x_lo), dir));
                    }
                }
                if xings.len() < 2 {
                    continue;
                }
                xings.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut winding = 0i32;
                for pair in xings.windows(2) {
                    winding += pair[0].1;
                    if winding != 0 {
                        let x_start = pair[0].0;
                        let x_end = pair[1].0;
                        if x_end > x_start {
                            let p0 = (x_start.floor() as isize).clamp(0, 64) as usize;
                            let p1 = (x_end.ceil() as isize).clamp(0, 64) as usize;
                            for (px, cov) in row_cov.iter_mut().enumerate().take(p1).skip(p0) {
                                let lo = x_start.max(px as f32);
                                let hi = x_end.min((px + 1) as f32);
                                if hi > lo {
                                    *cov = (*cov).saturating_add(((hi - lo) * 255.0).round() as u16);
                                }
                            }
                        }
                    }
                }
            }
            for (px, &cov) in row_cov.iter().enumerate() {
                tile[py * 64 + px] = (cov / (SUB_Y as u16)).min(255) as u8;
            }
        }
        if bold {
            for py in 0..64usize {
                for px in (1..64usize).rev() {
                    let idx = py * 64 + px;
                    let left = tile[idx - 1];
                    if left > tile[idx] {
                        tile[idx] = tile[idx].saturating_add(left / 2);
                    }
                }
            }
        }
        tile
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl skrifa::outline::OutlinePen for SkrifaScanlinePen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cur_x = x;
        self.cur_y = y;
        self.start_x = x;
        self.start_y = y;
        self.has_start = true;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push_edge(self.cur_x, self.cur_y, x, y);
        self.cur_x = x;
        self.cur_y = y;
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (x0, y0) = (self.cur_x, self.cur_y);
        const STEPS: usize = 6;
        let mut px = x0;
        let mut py = y0;
        for i in 1..=STEPS {
            let t = i as f32 / STEPS as f32;
            let mt = 1.0 - t;
            let nx = mt * mt * x0 + 2.0 * mt * t * cx0 + t * t * x;
            let ny = mt * mt * y0 + 2.0 * mt * t * cy0 + t * t * y;
            self.push_edge(px, py, nx, ny);
            px = nx;
            py = ny;
        }
        self.cur_x = x;
        self.cur_y = y;
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (x0, y0) = (self.cur_x, self.cur_y);
        const STEPS: usize = 8;
        let mut px = x0;
        let mut py = y0;
        for i in 1..=STEPS {
            let t = i as f32 / STEPS as f32;
            let mt = 1.0 - t;
            let nx = mt * mt * mt * x0
                + 3.0 * mt * mt * t * cx0
                + 3.0 * mt * t * t * cx1
                + t * t * t * x;
            let ny = mt * mt * mt * y0
                + 3.0 * mt * mt * t * cy0
                + 3.0 * mt * t * t * cy1
                + t * t * t * y;
            self.push_edge(px, py, nx, ny);
            px = nx;
            py = ny;
        }
        self.cur_x = x;
        self.cur_y = y;
    }
    fn close(&mut self) {
        if self.has_start {
            self.push_edge(self.cur_x, self.cur_y, self.start_x, self.start_y);
            self.cur_x = self.start_x;
            self.cur_y = self.start_y;
        }
    }
}

#[cfg(target_arch = "wasm32")]
enum CanvasTile {
    Mono([u8; 4096]),
    Color(Vec<u8>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_cyrillic_and_shekel_atlas() {
        let atlas = GlyphAtlas::build_system_atlas();
        assert_eq!(atlas.width, ATLAS_WIDTH);
        assert_eq!(atlas.height, ATLAS_HEIGHT);
        let non_zero = atlas.pixels.iter().filter(|&&b| b > 20).count();
        assert!(non_zero > 10_000, "Expected rasterized glyph pixels, got {non_zero}");
        let adv_i = atlas.advances_256[0][('i' as usize) - 32];
        let adv_w = atlas.advances_256[0][('W' as usize) - 32];
        assert!(adv_i < adv_w, "Expected Regular 'i' ({adv_i}) < 'W' ({adv_w})");
        let mono_i = atlas.advances_256[2][('i' as usize) - 32];
        let mono_w = atlas.advances_256[2][('W' as usize) - 32];
        assert_eq!(mono_i, mono_w, "Expected Mono 'i' ({mono_i}) == 'W' ({mono_w})");
    }

    #[test]
    fn build_from_font_styles_supports_optional_and_embedded_fallback() {
        let fallback_only = GlyphAtlas::build_from_font_styles(EMBEDDED_FALLBACK_FONT, None, None)
            .expect("Embedded fallback font must build");
        assert_eq!(fallback_only.width, ATLAS_WIDTH);
        assert_eq!(fallback_only.height, ATLAS_HEIGHT);
        let non_zero = fallback_only.pixels.iter().filter(|&&b| b > 20).count();
        assert!(non_zero > 10_000, "Expected rasterized fallback pixels, got {non_zero}");
    }

    #[test]
    fn dynamic_cache_rasterizes_hebrew_and_cjk() {
        let mut cache = DynamicGlyphCache::new(ATLAS_COLS, 64);
        match cache.resolve('ש' as u32, 0) {
            ResolvedGlyph::Mono { slot, upload } => {
                assert_eq!(slot, STATIC_ATLAS_SLOTS);
                let (_, _, px_he) = upload.expect("first Hebrew lookup must rasterize");
                assert!(px_he.iter().filter(|&&b| b > 30).count() > 20, "Hebrew glyph must not be empty");
            }
            ResolvedGlyph::Color { .. } => panic!("Hebrew letter should be monochrome"),
        }
        match cache.resolve('ש' as u32, 0) {
            ResolvedGlyph::Mono { slot, upload } => {
                assert_eq!(slot, STATIC_ATLAS_SLOTS);
                assert!(upload.is_none());
            }
            ResolvedGlyph::Color { .. } => panic!("cached Hebrew should stay monochrome"),
        }
        match cache.resolve('项' as u32, 1) {
            ResolvedGlyph::Mono { slot, upload } => {
                assert_eq!(slot, STATIC_ATLAS_SLOTS + 1);
                let (_, _, px_zh) = upload.expect("first CJK lookup must rasterize");
                assert!(px_zh.iter().filter(|&&b| b > 30).count() > 20, "CJK glyph must not be empty");
            }
            ResolvedGlyph::Color { .. } => panic!("CJK character should be monochrome"),
        }
    }

    #[test]
    fn dynamic_cache_rasterizes_color_emoji() {
        let mut cache = DynamicGlyphCache::new(ATLAS_COLS, 64);
        match cache.resolve('🚀' as u32, 0) {
            ResolvedGlyph::Color { slot, upload } => {
                assert_eq!(slot, 0);
                let (_, _, rgba) = upload.expect("first emoji lookup must rasterize");
                assert_eq!(rgba.len(), 64 * 64 * 4);
                let colored = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|px| px[3] > 40 && (px[0].abs_diff(px[1]) > 15 || px[1].abs_diff(px[2]) > 15))
                    .count();
                assert!(colored > 50, "Expected full-color rocket emoji pixels, got {colored}");
            }
            ResolvedGlyph::Mono { upload, .. } => {
                assert!(upload.is_some());
            }
        }
    }
}
