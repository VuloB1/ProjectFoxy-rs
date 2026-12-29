use crate::pixels::Pixels;
use image::imageops::FilterType;

pub fn resize(pixels: &Pixels, width: u32, height: u32, nearest: bool) -> Pixels {
    let w = width.max(1);
    let h = height.max(1);
    let filter = if nearest {
        FilterType::Nearest
    } else {
        FilterType::Lanczos3
    };
    let img = image::imageops::resize(&pixels.to_rgba_image(), w, h, filter);
    let mut out = Pixels::from_rgba_image(img);
    if !nearest && (w > pixels.width || h > pixels.height) {
        out = unsharp_luma(&out);
    }
    out
}

fn unsharp_luma(src: &Pixels) -> Pixels {
    let mut out = src.clone();
    let w = src.width as i32;
    let h = src.height as i32;
    out.par_rows(|y, row| {
        let y = y as i32;
        for x in 0..w {
            let i = ((y as u32 * src.width + x as u32) * 4) as usize;
            let o = x as usize * 4;
            if src.rgba[i + 3] == 0 {
                continue;
            }
            let mut acc = [0f32; 3];
            let mut n = 0f32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let xx = (x + dx).clamp(0, w - 1) as u32;
                    let yy = (y + dy).clamp(0, h - 1) as u32;
                    let p = src.pixel(xx, yy);
                    acc[0] += p[0] as f32;
                    acc[1] += p[1] as f32;
                    acc[2] += p[2] as f32;
                    n += 1.0;
                }
            }
            for c in 0..3 {
                let blur = acc[c] / n;
                let sharp = src.rgba[i + c] as f32 + 0.35 * (src.rgba[i + c] as f32 - blur);
                row[o + c] = sharp.clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}
