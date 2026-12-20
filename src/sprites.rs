//! 16-bit style pixel-art sprites, drawn square by square.
//!
//! Each sprite is rows of characters; each character is a colour and '.' is
//! see-through. Materials come in four-step light ramps (shadow, base,
//! light, highlight) with light falling from the top left, like SNES-era
//! art. Two ramps are tinted per use, so every hero gets their own colours:
//! `q w e r` (dark to light) follow the first tint, `z x c v` the second.

use eframe::egui::{Color32, Painter, Pos2, Rect, Vec2};

pub type Sprite = &'static [&'static str];

pub const OUTLINE: Color32 = Color32::from_rgb(0x24, 0x18, 0x2b);
pub const GOLD: Color32 = Color32::from_rgb(0xff, 0xd7, 0x5e);
pub const GOLD_DARK: Color32 = Color32::from_rgb(0xb8, 0x7a, 0x1c);
pub const PINK: Color32 = Color32::from_rgb(0xff, 0x8f, 0xb8);
pub const MINT: Color32 = Color32::from_rgb(0x6c, 0xe0, 0xa4);
pub const SKY: Color32 = Color32::from_rgb(0x74, 0xc8, 0xff);
pub const RED: Color32 = Color32::from_rgb(0xe8, 0x50, 0x5b);
pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0x9a, 0x3c);
pub const LILAC: Color32 = Color32::from_rgb(0xa8, 0x8c, 0xff);
pub const TEAL: Color32 = Color32::from_rgb(0x3c, 0xc8, 0xc0);

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Shadow, base-dark, base and highlight shades of a tint colour.
pub fn ramp(c: Color32) -> [Color32; 4] {
    let mul = |f: f32| {
        Color32::from_rgb(
            (c.r() as f32 * f) as u8,
            (c.g() as f32 * f * 0.95) as u8,
            (c.b() as f32 * f * 1.05).min(255.0) as u8,
        )
    };
    let lift = |f: f32| {
        let l = |x: u8| (x as f32 + (255.0 - x as f32) * f) as u8;
        Color32::from_rgb(l(c.r()), l(c.g()), l(c.b()))
    };
    [mul(0.42), mul(0.68), c, lift(0.45)]
}

fn palette(ch: char, a: &[Color32; 4], b: &[Color32; 4]) -> Option<Color32> {
    Some(match ch {
        'k' => OUTLINE,
        'W' => rgb(0xfffaf0),
        // skin
        's' => rgb(0xb8694a),
        'S' => rgb(0xe39a6c),
        'd' => rgb(0xf7c79a),
        'p' => rgb(0xff8fa8),
        // gold
        'G' => rgb(0x8a5a14),
        'g' => rgb(0xd99a22),
        'h' => rgb(0xffcf4a),
        'H' => rgb(0xfff2b8),
        // wood
        'N' => rgb(0x3e2315),
        'n' => rgb(0x6e3f22),
        'm' => rgb(0x9a6235),
        'M' => rgb(0xc78f58),
        // iron
        'i' => rgb(0x34374a),
        'o' => rgb(0x666d88),
        'O' => rgb(0xa4adc8),
        'I' => rgb(0xe8eeff),
        // fire
        'R' => rgb(0x9e2430),
        'f' => rgb(0xe4462e),
        'F' => rgb(0xff8c2a),
        'y' => rgb(0xffd246),
        'Y' => rgb(0xfff7cc),
        // slime
        'l' => rgb(0x1c6446),
        'L' => rgb(0x38b874),
        'j' => rgb(0x86eeb2),
        'J' => rgb(0xe8fff2),
        // tints
        'q' => a[0],
        'w' => a[1],
        'e' => a[2],
        'r' => a[3],
        'z' => b[0],
        'x' => b[1],
        'c' => b[2],
        'v' => b[3],
        _ => return None,
    })
}

/// Draw a sprite with its top-left corner at `pos`, each pixel `scale`
/// points wide, using two tint colours.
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
    draw_rows(p, sprite, sprite.len(), pos, scale, a, b, alpha);
}

/// Draw only the first `rows` rows (a head-and-shoulders portrait).
#[allow(clippy::too_many_arguments)]
pub fn draw_rows(
    p: &Painter,
    sprite: Sprite,
    rows: usize,
    pos: Pos2,
    scale: f32,
    a: Color32,
    b: Color32,
    alpha: f32,
) {
    let (ra, rb) = (ramp(a), ramp(b));
    let pos = Pos2::new(pos.x.round(), pos.y.round());
    for (y, row) in sprite.iter().take(rows).enumerate() {
        // Merge runs of one colour into one rectangle.
        let chars: Vec<char> = row.chars().collect();
        let mut x = 0;
        while x < chars.len() {
            let ch = chars[x];
            let mut end = x + 1;
            while end < chars.len() && chars[end] == ch {
                end += 1;
            }
            if let Some(col) = palette(ch, &ra, &rb) {
                let min = pos + Vec2::new(x as f32 * scale, y as f32 * scale);
                let size = Vec2::new((end - x) as f32 * scale, scale);
                p.rect_filled(
                    Rect::from_min_size(min, size),
                    0.0,
                    col.gamma_multiply(alpha),
                );
            }
            x = end;
        }
    }
}

pub fn width(sprite: Sprite) -> usize {
    sprite[0].chars().count()
}

/// The sprite as an RGBA image, for the window icon.
pub fn to_rgba(sprite: Sprite, scale: usize, a: Color32, b: Color32) -> (Vec<u8>, u32, u32) {
    let (ra, rb) = (ramp(a), ramp(b));
    let w = width(sprite) * scale;
    let h = sprite.len() * scale;
    let mut out = vec![0u8; w * h * 4];
    for (y, row) in sprite.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let Some(c) = palette(ch, &ra, &rb) else {
                continue;
            };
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

/// A hooded adventurer. The hood follows the first tint, the tunic and
/// boots the second.
pub const HERO: Sprite = &[
    "......kkkk......",
    "....kkrrrekk....",
    "...krrreeeewk...",
    "..krreeeeeeewk..",
    "..kreeeeeeeeewk.",
    ".kreeekkkkkkewqk",
    ".kreekdddddSkwqk",
    ".kreekdkddkSkwqk",
    ".kreekdkddkSkwqk",
    ".kreekpddddpkwqk",
    ".kqeeksSSSSskqqk",
    "..kqwwkkkkkkwqk.",
    "..kkvcccccccxkk.",
    ".kdkvccHhcccxkSk",
    ".kSkvcccccccxksk",
    ".kkkGhhhhhhhGkkk",
    "...kxccccccxxk..",
    "...kxxk..kxxk...",
    "...kzzk..kzzk...",
    "...kkkk..kkkk...",
];

/// The same adventurer mid-step.
pub const HERO_STEP: Sprite = &[
    "......kkkk......",
    "....kkrrrekk....",
    "...krrreeeewk...",
    "..krreeeeeeewk..",
    "..kreeeeeeeeewk.",
    ".kreeekkkkkkewqk",
    ".kreekdddddSkwqk",
    ".kreekdkddkSkwqk",
    ".kreekdkddkSkwqk",
    ".kreekpddddpkwqk",
    ".kqeeksSSSSskqqk",
    "..kqwwkkkkkkwqk.",
    "..kkvcccccccxkk.",
    ".kdkvccHhcccxkSk",
    ".kSkvcccccccxksk",
    ".kkkGhhhhhhhGkkk",
    "...kxccccccxxk..",
    "..kxxk....kxxk..",
    "..kzzk....kzzk..",
    "..kkkk....kkkk..",
];

/// The mascot: a glossy slime with rosy cheeks.
pub const SLIME: Sprite = &[
    "......kkkk......",
    "....kkjjjLkk....",
    "...kjJJjLLLLk...",
    "..kjJjLLLLLLLk..",
    ".kjjLLLLLLLLLLk.",
    ".kjLLkWLLLkWLLk.",
    "kjLLLkkLLLkkLLlk",
    "kjLLpLLLLLLLpLlk",
    "kLLLLLLkkLLLLLlk",
    "kLLLLLLLLLLLLllk",
    "klLLLLLLLLLLLllk",
    ".kllllllllllllk.",
    "..kkkkkkkkkkkk..",
];

/// A treasure chest: one per open game.
pub const CHEST: Sprite = &[
    "..kkkkkkkkkkkk..",
    ".kMmmmmmmmmmmmnk",
    "kMmmmmmmmmmmmnNk",
    "knnnnnnnnnnnnnNk",
    "kGhhhhhhhhhhhhGk",
    "kNNNNNkkkkNNNNNk",
    "kMmmmkHhhgkmmmnk",
    "kmmmmkhgGgkmmmnk",
    "kmmmmkgkGGkmmmnk",
    "knnnnkkkkkknnnNk",
    "kGhhhhhhhhhhhhGk",
    "knnnnnnnnnnnnnNk",
    "kNNNNNNNNNNNNNNk",
    ".kkkkkkkkkkkkkk.",
];

/// A golden key.
pub const KEY: Sprite = &[
    ".kkkk.........",
    "kHhhgkkkkkkkk.",
    "kh..ghhhhhhhhk",
    "kgGGGkkkkGGkGk",
    ".kkkk....kGkk.",
    ".........kk...",
];

/// Wall torch: iron bowl on a wooden handle. The flame sits above it.
pub const TORCH: Sprite = &[
    "kiOOOOik", "kiooooik", ".kiiiik.", "..kMnk..", "..kmnk..", "..kmNk..", ".kiOoik.", "..kmnk..",
    "..kmNk..", "...kk...",
];

pub const FLAMES: [Sprite; 4] = [
    &[
        "....f...", "...fF...", "...FFf..", "..fFyF..", "..FyyFf.", ".fFyYyF.", ".FyYYyFf",
        ".FyYYyF.", ".fFyyFf.", "..fFFf..", "..RffR..", "...RR...",
    ],
    &[
        "...f....", "..fF....", "..FFf...", ".fFyF...", ".FyyFf..", ".fFyYyF.", "fFyYYyF.",
        ".FyYYyF.", ".fFyyFf.", "..fFFf..", "..RffR..", "...RR...",
    ],
    &[
        ".....f..", "....Ff..", "...fFF..", "...FyFf.", "..fFyyF.", ".fFyYyF.", ".FyYYyFf",
        ".FyYYyF.", ".fFyyFf.", "..fFFf..", "..RffR..", "...RR...",
    ],
    &[
        "...f....", "...Ff...", "...FF...", "..fFyf..", "..FyyF..", ".fFyYyF.", ".FyYYyFf",
        ".FyYYyF.", ".fFyyFf.", "..fFFf..", "..RffR..", "...RR...",
    ],
];

/// A wooden door with iron bands and a gold handle.
pub const DOOR: Sprite = &[
    "...kkkkkk...",
    "..kMmmmmnk..",
    ".kMmnMmmnNk.",
    "kMmmnMmmmnNk",
    "kiOOoiOOooik",
    "kMmmnMmmmnNk",
    "kMmmnMmmmnNk",
    "kMmmnMmmhHNk",
    "kMmmnMmmGgNk",
    "kMmmnMmmmnNk",
    "kMmmnMmmmnNk",
    "kiOOoiOOooik",
    "kMmmnMmmmnNk",
    "kMmmnMmmmnNk",
    "kNNNNNNNNNNk",
    "kkkkkkkkkkkk",
];

/// A four-point twinkle in the first tint.
pub const SPARKLE: Sprite = &[
    "...e...", "...r...", "..rWr..", "erWWWre", "..rWr..", "...r...", "...e...",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_are_rectangles_with_known_colours() {
        let ramp0 = ramp(OUTLINE);
        let all: Vec<Sprite> = [HERO, HERO_STEP, SLIME, CHEST, KEY, TORCH, DOOR, SPARKLE]
            .into_iter()
            .chain(FLAMES)
            .collect();
        for s in all {
            let w = width(s);
            for row in s {
                assert_eq!(row.chars().count(), w, "uneven row {row:?}");
                for c in row.chars() {
                    assert!(
                        c == '.' || palette(c, &ramp0, &ramp0).is_some(),
                        "unknown colour {c:?}"
                    );
                }
            }
        }
    }
}
