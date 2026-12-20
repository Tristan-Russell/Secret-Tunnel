//! Tiny pixel-art sprites, drawn square by square.
//!
//! Each sprite is rows of characters; each character is a palette colour
//! and '.' is see-through. 'a' and 'b' are tint colours chosen per use, so
//! every hero in the party gets their own colours.

use eframe::egui::{Color32, Painter, Pos2, Rect, Vec2};

pub type Sprite = &'static [&'static str];

pub const OUTLINE: Color32 = Color32::from_rgb(0x1a, 0x14, 0x23);
pub const GOLD: Color32 = Color32::from_rgb(0xf6, 0xc9, 0x45);
pub const GOLD_DARK: Color32 = Color32::from_rgb(0xc9, 0x8a, 0x1b);
pub const CREAM: Color32 = Color32::from_rgb(0xf4, 0xf0, 0xe8);
pub const PINK: Color32 = Color32::from_rgb(0xff, 0x8f, 0xb1);
pub const MINT: Color32 = Color32::from_rgb(0x7d, 0xe8, 0xb0);
pub const SKY: Color32 = Color32::from_rgb(0x7f, 0xe3, 0xff);
pub const RED: Color32 = Color32::from_rgb(0xe0, 0x52, 0x5b);
pub const ORANGE: Color32 = Color32::from_rgb(0xf3, 0x9b, 0x3a);
pub const LILAC: Color32 = Color32::from_rgb(0xb7, 0x9c, 0xff);

fn palette(c: char, a: Color32, b: Color32) -> Option<Color32> {
    Some(match c {
        'k' => OUTLINE,
        'w' => CREAM,
        's' => Color32::from_rgb(0xf2, 0xc7, 0x9b),
        'p' => PINK,
        'g' => GOLD,
        'G' => GOLD_DARK,
        'r' => RED,
        'o' => ORANGE,
        'y' => Color32::from_rgb(0xff, 0xe8, 0x7a),
        'n' => Color32::from_rgb(0x9a, 0x5e, 0x34),
        'N' => Color32::from_rgb(0x5e, 0x36, 0x20),
        'm' => Color32::from_rgb(0xa8, 0xae, 0xc4),
        'M' => Color32::from_rgb(0x5b, 0x60, 0x75),
        'c' => SKY,
        'C' => Color32::from_rgb(0x3f, 0x9c, 0xc9),
        'l' => MINT,
        'L' => Color32::from_rgb(0x3d, 0xa8, 0x72),
        'a' => a,
        'b' => b,
        _ => return None,
    })
}

/// Draw a sprite with its top-left corner at `pos`, each pixel `scale`
/// points wide.
pub fn draw(p: &Painter, sprite: Sprite, pos: Pos2, scale: f32, a: Color32, b: Color32) {
    draw_alpha(p, sprite, pos, scale, a, b, 1.0);
}

pub fn draw_alpha(
    p: &Painter,
    sprite: Sprite,
    pos: Pos2,
    scale: f32,
    a: Color32,
    b: Color32,
    alpha: f32,
) {
    for (y, row) in sprite.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if let Some(col) = palette(ch, a, b) {
                let min = pos + Vec2::new(x as f32 * scale, y as f32 * scale);
                p.rect_filled(
                    Rect::from_min_size(min, Vec2::splat(scale)),
                    0.0,
                    col.gamma_multiply(alpha),
                );
            }
        }
    }
}

/// The sprite as an RGBA image, for the window icon.
pub fn to_rgba(sprite: Sprite, scale: usize, a: Color32, b: Color32) -> (Vec<u8>, u32, u32) {
    let w = sprite[0].chars().count() * scale;
    let h = sprite.len() * scale;
    let mut out = vec![0u8; w * h * 4];
    for (y, row) in sprite.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let Some(c) = palette(ch, a, b) else { continue };
            for dy in 0..scale {
                for dx in 0..scale {
                    let i = ((y * scale + dy) * w + x * scale + dx) * 4;
                    out[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), 255]);
                }
            }
        }
    }
    (out, w as u32, h as u32)
}

/// A friendly adventurer. 'a' is the hood, 'b' the band and boots.
pub const HERO: Sprite = &[
    "...kkkk...",
    "..kaaaak..",
    ".kaaaaaak.",
    ".kbbbbbbk.",
    ".kssssssk.",
    ".kskssksk.",
    ".kpsssspk.",
    "..kkkkkk..",
    ".kaaaaaak.",
    "kskaaaaksk",
    "..kaaaak..",
    "..kb..bk..",
    "..kk..kk..",
];

/// The same adventurer mid-step.
pub const HERO_STEP: Sprite = &[
    "...kkkk...",
    "..kaaaak..",
    ".kaaaaaak.",
    ".kbbbbbbk.",
    ".kssssssk.",
    ".kskssksk.",
    ".kpsssspk.",
    "..kkkkkk..",
    ".kaaaaaak.",
    "kskaaaaksk",
    "..kaaaak..",
    ".kb....bk.",
    ".kk....kk.",
];

/// The mascot: a little slime with rosy cheeks.
pub const SLIME: Sprite = &[
    "....kkkk....",
    "..kkllllkk..",
    ".kllllllwlk.",
    ".klllllllwlk",
    "kllkllllkllk",
    "kllkllllkllk",
    "klpllkkllplk",
    "kllllllllllk",
    ".kLLLLLLLLk.",
    "..kkkkkkkk..",
];

/// A treasure chest: one per open game.
pub const CHEST: Sprite = &[
    ".kkkkkkkkkk.",
    "knnnnnnnnnnk",
    "kNNNNNNNNNNk",
    "kggggkkggggk",
    "kGGGkgGkGGGk",
    "knnnnkknnnnk",
    "knnnnnnnnnnk",
    "kNNNNNNNNNNk",
    ".kkkkkkkkkk.",
];

/// A golden key.
pub const KEY: Sprite = &[
    ".kkk.......",
    "kgggkkkkkk.",
    "kg.gggggggk",
    "kgggkkgkgk.",
    ".kkk..k.k..",
];

/// Wall torch bracket; the flame is drawn above it.
pub const TORCH: Sprite = &[
    "kmmmmmmk", ".kMmmMk.", "..knnk..", "..knNk..", "..knnk..", "..knNk..", "...kk...",
];

pub const FLAMES: [Sprite; 3] = [
    &[
        "...y....", "..yoy...", "..yooy..", ".yorroy.", ".yorrroy", "..yrrry.", "...ooo..",
    ],
    &[
        "....y...", "...yoy..", "..yooy..", ".yorroy.", "yorrroy.", ".yrrry..", "..ooo...",
    ],
    &[
        "...yy...", "..yooy..", ".yoroy..", ".yorroy.", ".yorrroy", ".yrrrry.", "..oooo..",
    ],
];

/// A little twinkle.
pub const SPARKLE: Sprite = &["..w..", ".wcw.", "wcccw", ".wcw.", "..w.."];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_are_rectangles_with_known_colours() {
        let all: Vec<Sprite> = [HERO, HERO_STEP, SLIME, CHEST, KEY, TORCH, SPARKLE]
            .into_iter()
            .chain(FLAMES)
            .collect();
        for s in all {
            let w = s[0].chars().count();
            for row in s {
                assert_eq!(row.chars().count(), w, "uneven row {row:?}");
                for c in row.chars() {
                    assert!(
                        c == '.' || palette(c, OUTLINE, OUTLINE).is_some(),
                        "unknown colour {c:?}"
                    );
                }
            }
        }
    }
}
