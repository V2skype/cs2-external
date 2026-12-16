use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};

pub const FIRST_CHAR: u8 = 32;
pub const LAST_CHAR: u8 = 126;

#[derive(Clone, Copy, Default)]
pub struct Glyph {
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    pub off: [f32; 2],
    pub size: [f32; 2],
    pub advance: f32,
}

// Single-channel (R8) glyph atlas built from a Windows system font at startup.
// Texel (0,0) is solid white and is used for every solid shape.
pub struct FontAtlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub glyphs: Vec<Glyph>,
    pub line_height: f32,
}

const FONT_CANDIDATES: [&str; 4] = [
    "C:/Windows/Fonts/segoeui.ttf",
    "C:/Windows/Fonts/arial.ttf",
    "C:/Windows/Fonts/tahoma.ttf",
    "C:/Windows/Fonts/consola.ttf",
];

const PIXEL_SIZE: f32 = 18.0;
const ATLAS_W: u32 = 512;
const ATLAS_H: u32 = 256;

pub fn build() -> Option<FontAtlas> {
    let data = FONT_CANDIDATES
        .iter()
        .find_map(|p| std::fs::read(p).ok())?;
    let font = FontRef::try_from_slice(&data).ok()?;

    let scale = PxScale::from(PIXEL_SIZE);
    let scaled = font.as_scaled(scale);
    let ascent = scaled.ascent();
    let line_height = scaled.height();

    let mut pixels = vec![0u8; (ATLAS_W * ATLAS_H) as usize];
    pixels[0] = 255;

    let mut glyphs = Vec::with_capacity((LAST_CHAR - FIRST_CHAR + 1) as usize);
    let mut pen_x = 2u32;
    let mut pen_y = 2u32;
    let mut row_h = 0u32;

    for code in FIRST_CHAR..=LAST_CHAR {
        let ch = code as char;
        let gid = font.glyph_id(ch);
        let advance = scaled.h_advance(gid);
        let mut g = Glyph {
            advance,
            ..Default::default()
        };

        let positioned = gid.with_scale_and_position(scale, point(0.0, ascent));
        if let Some(outlined) = font.outline_glyph(positioned) {
            let b = outlined.px_bounds();
            let gw = b.width().max(0.0) as u32;
            let gh = b.height().max(0.0) as u32;
            if gw > 0 && gh > 0 {
                if pen_x + gw + 1 > ATLAS_W {
                    pen_x = 2;
                    pen_y += row_h + 1;
                    row_h = 0;
                }
                if pen_y + gh + 1 > ATLAS_H {
                    return None;
                }
                let bx = pen_x;
                let by = pen_y;
                outlined.draw(|gx, gy, coverage| {
                    let x = bx + gx;
                    let y = by + gy;
                    if x < ATLAS_W && y < ATLAS_H {
                        let value = (coverage.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        let idx = (y * ATLAS_W + x) as usize;
                        if value > pixels[idx] {
                            pixels[idx] = value;
                        }
                    }
                });
                g.uv0 = [bx as f32 / ATLAS_W as f32, by as f32 / ATLAS_H as f32];
                g.uv1 = [
                    (bx + gw) as f32 / ATLAS_W as f32,
                    (by + gh) as f32 / ATLAS_H as f32,
                ];
                g.off = [b.min.x, b.min.y];
                g.size = [gw as f32, gh as f32];
                pen_x += gw + 1;
                row_h = row_h.max(gh);
            }
        }
        glyphs.push(g);
    }

    Some(FontAtlas {
        width: ATLAS_W,
        height: ATLAS_H,
        pixels,
        glyphs,
        line_height,
    })
}
