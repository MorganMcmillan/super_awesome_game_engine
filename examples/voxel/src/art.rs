//! Textures: drawn as SVG (a 16x16 grid of units), rendered at 8x the size,
//! then cut down to 16x16 pixels by nearest neighbor (the middle sample of
//! every 8x8 block), so no pixel is ever a blend of two.

use std::collections::BTreeMap;

use sage_assets::{BitmapFont, Image};
use sage_core::host::UiFrame;
use sage_platform::sprite::render_ui;
use sage_ui::svg;

pub const SIZE: u32 = 16;
pub const SUPER: u32 = 8;

macro_rules! sources {
    ($($n:literal),*) => { &[$(($n, include_str!(concat!("../assets/svg/", $n, ".svg")))),*] };
}

/// Every texture by name: the SVG source it is drawn from.
pub const SOURCES: &[(&str, &str)] = sources![
    "dirt",
    "grass_top",
    "grass_side",
    "stone",
    "cobble",
    "sand",
    "log_side",
    "log_top",
    "leaves",
    "planks",
    "coal_ore",
    "stick",
    "berry",
    "coal",
    "wood_pick",
    "stone_pick",
    "wood_sword",
    "stone_sword",
    "furnace_front",
    "furnace_side",
    "furnace_top",
    "charcoal",
    "roasted_berry"
];

fn render(svg: &svg::Svg, clear: [u8; 4]) -> Image {
    let px = (SIZE * SUPER) as f32;
    let frame = UiFrame {
        size: [px, px],
        draws: svg::draw(svg, [0.0, 0.0], [px, px], None),
    };
    render_ui(
        &frame,
        &BitmapFont::builtin(),
        &[],
        clear,
        [SIZE * SUPER; 2],
    )
}

/// Draws one SVG into a 16x16 image. Pixels the drawing leaves empty are
/// transparent (found by drawing over two different backgrounds).
pub fn rasterize(markup: &str) -> Result<Image, String> {
    let doc = svg::parse(markup)?;
    let (ca, cb) = ([255, 0, 255, 255], [0, 255, 0, 255]);
    let (a, b) = (render(&doc, ca), render(&doc, cb));
    let mut out = Image::solid(SIZE, SIZE, [0; 4]);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (sx, sy) = (x * SUPER + SUPER / 2, y * SUPER + SUPER / 2);
            let (p, q) = (a.pixel(sx, sy), b.pixel(sx, sy));
            if p != ca || q != cb {
                out.set_pixel(x, y, [p[0], p[1], p[2], 255]);
            }
        }
    }
    Ok(out)
}

pub fn all() -> Result<BTreeMap<&'static str, Image>, String> {
    SOURCES
        .iter()
        .map(|(n, s)| Ok((*n, rasterize(s).map_err(|e| format!("{n}.svg: {e}"))?)))
        .collect()
}

/// The average opaque color of an image (what a faraway face is drawn with).
pub fn average(img: &Image) -> [u8; 4] {
    let (mut s, mut n) = ([0u32; 3], 0u32);
    for p in img.rgba.chunks(4).filter(|p| p[3] > 0) {
        (0..3).for_each(|i| s[i] += u32::from(p[i]));
        n += 1;
    }
    let n = n.max(1);
    [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8, 255]
}
