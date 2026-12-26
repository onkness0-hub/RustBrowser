// SPDX-License-Identifier: MIT

//! Иконка приложения, нарисованная в коде (без внешних ресурсов).

use tao::window::Icon;

const SIZE: usize = 64;

/// RGBA-иконка 64×64: синий скруглённый квадрат с белой буквой R и жёлтой точкой.
pub fn app_icon() -> Option<Icon> {
    let mut pixels = vec![0u8; SIZE * SIZE * 4];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let alpha = rounded_square_alpha(fx, fy);
            if alpha <= 0.0 {
                continue;
            }
            // Диагональный градиент синего: сверху светлее, снизу темнее.
            let t = ((fx + fy) / (2.0 * SIZE as f32)).clamp(0.0, 1.0);
            let top = (63.0, 140.0, 255.0);
            let bottom = (29.0, 78.0, 216.0);
            let r = top.0 + (bottom.0 - top.0) * t;
            let g = top.1 + (bottom.1 - top.1) * t;
            let b = top.2 + (bottom.2 - top.2) * t;
            blend(&mut pixels, x, y, r, g, b, alpha);
        }
    }

    // Белая буква R (пиксельная сетка 5×7), с лёгкой тенью.
    const LETTER: [&str; 7] = [
        "11110", "10001", "10001", "11110", "10100", "10010", "10001",
    ];
    const CELL: usize = 4;
    let start_x = (SIZE - 5 * CELL) / 2;
    let start_y = (SIZE - 7 * CELL) / 2;
    for (row, line) in LETTER.iter().enumerate() {
        for (col, cell) in line.bytes().enumerate() {
            if cell != b'1' {
                continue;
            }
            for dy in 0..CELL {
                for dx in 0..CELL {
                    let px = start_x + col * CELL + dx;
                    let py = start_y + row * CELL + dy;
                    blend(&mut pixels, px + 1, py + 1, 5.0, 18.0, 60.0, 0.35);
                }
            }
        }
    }
    for (row, line) in LETTER.iter().enumerate() {
        for (col, cell) in line.bytes().enumerate() {
            if cell != b'1' {
                continue;
            }
            for dy in 0..CELL {
                for dx in 0..CELL {
                    let px = start_x + col * CELL + dx;
                    let py = start_y + row * CELL + dy;
                    blend(&mut pixels, px, py, 255.0, 255.0, 255.0, 1.0);
                }
            }
        }
    }

    // Жёлтая точка-акцент в правом нижнем углу.
    let (dot_x, dot_y, dot_r) = (47.0_f32, 47.0_f32, 4.2_f32);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dist = ((fx - dot_x).powi(2) + (fy - dot_y).powi(2)).sqrt();
            let alpha = (dot_r - dist + 0.5).clamp(0.0, 1.0);
            if alpha > 0.0 {
                blend(&mut pixels, x, y, 246.0, 195.0, 68.0, alpha);
            }
        }
    }

    Icon::from_rgba(pixels, SIZE as u32, SIZE as u32).ok()
}

/// Альфа-канал скруглённого квадрата со стороной 64 и радиусом 14.
fn rounded_square_alpha(x: f32, y: f32) -> f32 {
    let half = SIZE as f32 / 2.0;
    let radius = 14.0_f32;
    let inner = half - radius;
    let dx = (x - half).abs() - inner;
    let dy = (y - half).abs() - inner;
    let distance = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    (radius - distance + 0.5).clamp(0.0, 1.0)
}

/// Накладывает цвет с прозрачностью `alpha` на пиксель (обычный source-over).
fn blend(pixels: &mut [u8], x: usize, y: usize, r: f32, g: f32, b: f32, alpha: f32) {
    if x >= SIZE || y >= SIZE || alpha <= 0.0 {
        return;
    }
    let i = (y * SIZE + x) * 4;
    let dst_a = pixels[i + 3] as f32 / 255.0;
    let src_a = alpha.clamp(0.0, 1.0);
    let out_a = src_a + dst_a * (1.0 - src_a);
    if out_a <= f32::EPSILON {
        return;
    }
    let mix = |src: f32, dst: u8| -> u8 {
        let dst = dst as f32;
        ((src * src_a + dst * dst_a * (1.0 - src_a)) / out_a).round() as u8
    };
    pixels[i] = mix(r, pixels[i]);
    pixels[i + 1] = mix(g, pixels[i + 1]);
    pixels[i + 2] = mix(b, pixels[i + 2]);
    pixels[i + 3] = (out_a * 255.0).round() as u8;
}
