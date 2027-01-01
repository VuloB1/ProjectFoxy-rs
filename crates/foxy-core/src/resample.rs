use crate::pixels::Pixels;
use image::imageops::FilterType;

pub fn resize(pixels: &Pixels, width: u32, height: u32, nearest: bool) -> Pixels {
    resize_with(pixels, width, height, nearest, true)
}

pub fn resize_with(pixels: &Pixels, width: u32, height: u32, nearest: bool, enhance: bool) -> Pixels {
    let w = width.max(1);
    let h = height.max(1);
    let filter = if nearest {
        FilterType::Nearest
    } else {
        FilterType::Lanczos3
    };
    let img = image::imageops::resize(&pixels.to_rgba_image(), w, h, filter);
    let mut out = Pixels::from_rgba_image(img);
    let enlargement = ((w as f64 / pixels.width.max(1) as f64) * (h as f64 / pixels.height.max(1) as f64)).sqrt();
    if !nearest && enhance && enlargement > 1.05 {
        let strength = (0.35 + 0.35 * enlargement).clamp(0.5, 1.0) as f32;
        out = crate::adjust::apply_cas_within(&out, strength);
    }
    out
}
