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
        160 => Some('Ё'),
        161 => Some('ё'),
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
    #[cfg(not(target_arch = "wasm32"))]
    fonts_loaded: bool,
    #[cfg(not(target_arch = "wasm32"))]
    fallback_fonts: Vec<Font>,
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
            #[cfg(not(target_arch = "wasm32"))]
            fonts_loaded: false,
            #[cfg(not(target_arch = "wasm32"))]
            fallback_fonts: Vec::new(),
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
    }

    /// Resolve `(codepoint, style)` to a GPU atlas slot `>= STATIC_ATLAS_SLOTS`.
    /// Returns `(slot, Some((tex_x, tex_y, tile_pixels)))` on cache miss so the caller
    /// can upload the single 64x64 R8 tile via `queue.write_texture`.
    pub fn resolve(&mut self, cp: u32, style: u8) -> (u32, Option<(u32, u32, [u8; 4096])>) {
        self.tick = self.tick.wrapping_add(1);
        let key = (cp, style.min(2));
        if let Some((slot, last_used)) = self.map.get_mut(&key) {
            *last_used = self.tick;
            return (*slot, None);
        }

        let slot = if self.next_free_slot < self.max_slots {
            let s = self.next_free_slot;
            self.next_free_slot += 1;
            s
        } else {
            let mut lru_slot = STATIC_ATLAS_SLOTS;
            let mut lru_tick = u64::MAX;
            for &(s, t) in self.map.values() {
                if t < lru_tick {
                    lru_tick = t;
                    lru_slot = s;
                }
            }
            if let Some(old_key) = self.slot_owner[lru_slot as usize].take() {
                self.map.remove(&old_key);
            }
            lru_slot
        };

        let tile = self.rasterize_tile(cp, key.1);
        self.map.insert(key, (slot, self.tick));
        self.slot_owner[slot as usize] = Some(key);
        let tex_x = (slot % self.cols) * ATLAS_CELL_PX;
        let tex_y = (slot / self.cols) * ATLAS_CELL_PX;
        (slot, Some((tex_x, tex_y, tile)))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ensure_fallback_fonts(&mut self) {
        if self.fonts_loaded {
            return;
        }
        self.fonts_loaded = true;
        let mut paths: Vec<String> = vec![
            // Linux: broad Unicode, Hebrew, Arabic, Greek, Symbols, CJK
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/TTF/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/freefont/FreeSans.ttf".to_string(),
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".to_string(),
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc".to_string(),
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc".to_string(),
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf".to_string(),
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc".to_string(),
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc".to_string(),
            // macOS
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf".to_string(),
            "/System/Library/Fonts/Supplemental/ArialHB.ttc".to_string(),
            "/System/Library/Fonts/PingFang.ttc".to_string(),
            "/System/Library/Fonts/Hiragino Sans GB.ttc".to_string(),
            "/System/Library/Fonts/HelveticaNeue.ttc".to_string(),
            // Windows
            win_font("segoeui.ttf"),
            win_font("arial.ttf"),
            win_font("msyh.ttc"),
            win_font("simsun.ttc"),
            win_font("malgun.ttf"),
            win_font("seguisym.ttf"),
        ];
        #[cfg(target_os = "linux")]
        {
            for query in [":lang=he", ":lang=zh-cn", ":lang=ar"] {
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
            if let Ok(bytes) = fs::read(&path) {
                let indices: &[u32] = if path.ends_with(".ttc") { &[0, 2] } else { &[0] };
                for &idx in indices {
                    let settings = FontSettings {
                        collection_index: idx,
                        ..FontSettings::default()
                    };
                    if let Ok(font) = Font::from_bytes(bytes.clone(), settings) {
                        self.fallback_fonts.push(font);
                    }
                }
            }
        }
        if let Ok(emb) = Font::from_bytes(EMBEDDED_FALLBACK_FONT, FontSettings::default()) {
            self.fallback_fonts.push(emb);
        }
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
    fn rasterize_tile(&mut self, cp: u32, style: u8) -> [u8; 4096] {
        let mut tile = [0u8; 4096];
        let Some(ch) = char::from_u32(cp) else {
            return tile;
        };
        let Some(ctx) = self.ensure_canvas_ctx() else {
            return tile;
        };
        ctx.clear_rect(0.0, 0.0, 64.0, 64.0);
        let font_css = match style {
            1 => "600 44px system-ui, -apple-system, 'Noto Sans CJK SC', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans Hebrew', 'Arial Hebrew', sans-serif",
            2 => "44px ui-monospace, 'Noto Sans Mono CJK SC', 'JetBrains Mono', monospace",
            _ => "44px system-ui, -apple-system, 'Noto Sans CJK SC', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans Hebrew', 'Arial Hebrew', sans-serif",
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
            for i in 0..4096 {
                tile[i] = data[i * 4 + 3];
            }
        }
        tile
    }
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
        let (slot_he, tile_he) = cache.resolve('ש' as u32, 0);
        assert_eq!(slot_he, STATIC_ATLAS_SLOTS);
        let (_, _, px_he) = tile_he.expect("first Hebrew lookup must rasterize");
        assert!(px_he.iter().filter(|&&b| b > 30).count() > 20, "Hebrew glyph must not be empty");
        let (slot_he2, tile_he2) = cache.resolve('ש' as u32, 0);
        assert_eq!(slot_he2, slot_he);
        assert!(tile_he2.is_none());

        let (slot_zh, tile_zh) = cache.resolve('项' as u32, 1);
        assert_eq!(slot_zh, STATIC_ATLAS_SLOTS + 1);
        let (_, _, px_zh) = tile_zh.expect("first CJK lookup must rasterize");
        assert!(px_zh.iter().filter(|&&b| b > 30).count() > 20, "CJK glyph must not be empty");
    }
}
