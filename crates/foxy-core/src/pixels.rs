use image::{imageops, RgbaImage};
use rayon::prelude::*;

#[derive(Clone, Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Pixels {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        Self { width, height, rgba }
    }

    pub fn blank(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width as usize * height as usize * 4],
        }
    }

    pub fn from_rgba_image(img: RgbaImage) -> Self {
        let (width, height) = img.dimensions();
        Self {
            width,
            height,
            rgba: img.into_raw(),
        }
    }

    pub fn to_rgba_image(&self) -> RgbaImage {
        RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
            .unwrap_or_else(|| RgbaImage::new(self.width.max(1), self.height.max(1)))
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    /// Runs `f(y, row)` for every row, spread across CPU cores.
    pub(crate) fn par_rows(&mut self, f: impl Fn(u32, &mut [u8]) + Sync + Send) {
        let stride = self.width as usize * 4;
        if stride > 0 {
            self.rgba.par_chunks_exact_mut(stride).enumerate().for_each(|(y, row)| f(y as u32, row));
        }
    }

    /// Runs `f(byte offset, pixel)` for every pixel, spread across CPU cores.
    pub(crate) fn par_pixels(&mut self, f: impl Fn(usize, &mut [u8]) + Sync + Send) {
        self.rgba.par_chunks_exact_mut(4).with_min_len(4096).enumerate().for_each(|(k, px)| f(k * 4, px));
    }

    pub fn resized_max(&self, max_side: u32) -> Self {
        let long = self.width.max(self.height);
        if long <= max_side || max_side == 0 {
            return self.clone();
        }
        let scale = max_side as f32 / long as f32;
        let w = ((self.width as f32 * scale).round() as u32).max(1);
        let h = ((self.height as f32 * scale).round() as u32).max(1);
        let img = imageops::resize(&self.to_rgba_image(), w, h, imageops::FilterType::Triangle);
        Self::from_rgba_image(img)
    }

    pub fn apply_orientation(&self, orientation: u32) -> Self {
        let img = self.to_rgba_image();
        let out = match orientation {
            2 => imageops::flip_horizontal(&img),
            3 => imageops::rotate180(&img),
            4 => imageops::flip_vertical(&img),
            5 => imageops::flip_horizontal(&imageops::rotate90(&img)),
            6 => imageops::rotate90(&img),
            7 => imageops::flip_horizontal(&imageops::rotate270(&img)),
            8 => imageops::rotate270(&img),
            _ => return self.clone(),
        };
        Self::from_rgba_image(out)
    }

    pub fn rotate90_cw(&self) -> Self {
        Self::from_rgba_image(imageops::rotate90(&self.to_rgba_image()))
    }

    pub fn rotate90_ccw(&self) -> Self {
        Self::from_rgba_image(imageops::rotate270(&self.to_rgba_image()))
    }

    pub fn rotate_degrees(&self, degrees: f64, nearest: bool) -> Self {
        let turn = ((degrees % 360.0) + 360.0) % 360.0;
        if turn.abs() < 1e-6 {
            return self.clone();
        }
        let rad = turn.to_radians();
        let (sin, cos) = rad.sin_cos();
        let w = self.width as f64;
        let h = self.height as f64;
        let cx = w * 0.5;
        let cy = h * 0.5;
        let rotate = |x: f64, y: f64, s: f64, c: f64| {
            let dx = x - cx;
            let dy = y - cy;
            (cx + dx * c + dy * s, cy - dx * s + dy * c)
        };
        let corners = [
            rotate(0.0, 0.0, sin, cos),
            rotate(w, 0.0, sin, cos),
            rotate(0.0, h, sin, cos),
            rotate(w, h, sin, cos),
        ];
        let min_x = corners.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let max_x = corners.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let min_y = corners.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let max_y = corners.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        let out_w = (max_x - min_x).ceil().max(1.0) as u32;
        let out_h = (max_y - min_y).ceil().max(1.0) as u32;
        let ocx = out_w as f64 * 0.5;
        let ocy = out_h as f64 * 0.5;
        let mut out = Self::blank(out_w, out_h);
        out.par_rows(|y, row| {
            for x in 0..out_w {
                let dx = x as f64 + 0.5 - ocx;
                let dy = y as f64 + 0.5 - ocy;
                let sx = cx + dx * cos - dy * sin;
                let sy = cy + dx * sin + dy * cos;
                let sample = if nearest {
                    sample_nearest(self, sx, sy)
                } else {
                    sample_bilinear(self, sx, sy)
                };
                let i = x as usize * 4;
                row[i..i + 4].copy_from_slice(&sample);
            }
        });
        out
    }

    pub fn flip_h(&self) -> Self {
        Self::from_rgba_image(imageops::flip_horizontal(&self.to_rgba_image()))
    }

    pub fn flip_v(&self) -> Self {
        Self::from_rgba_image(imageops::flip_vertical(&self.to_rgba_image()))
    }

    pub fn crop_norm(&self, x: f32, y: f32, w: f32, h: f32) -> Self {
        let x0 = ((x.clamp(0.0, 1.0) * self.width as f32).floor() as u32).min(self.width.saturating_sub(1));
        let y0 = ((y.clamp(0.0, 1.0) * self.height as f32).floor() as u32).min(self.height.saturating_sub(1));
        let cw = ((w.clamp(0.0, 1.0) * self.width as f32).round() as u32).max(1).min(self.width - x0);
        let ch = ((h.clamp(0.0, 1.0) * self.height as f32).round() as u32).max(1).min(self.height - y0);
        let img = imageops::crop_imm(&self.to_rgba_image(), x0, y0, cw, ch).to_image();
        Self::from_rgba_image(img)
    }
}

/// Box blur with clamped edges, using running sums so the cost ignores the radius.
pub(crate) fn box_blur(src: &Pixels, radius: i32) -> Pixels {
    if radius <= 0 || src.rgba.is_empty() {
        return src.clone();
    }
    let (w, h) = (src.width as i32, src.height as i32);
    let stride = w as usize * 4;
    let n = ((2 * radius + 1) * (2 * radius + 1)) as u32;
    let line = |y: i32| {
        let at = y.clamp(0, h - 1) as usize * stride;
        &src.rgba[at..at + stride]
    };
    let mut out = Pixels::blank(src.width, src.height);
    // Each band rebuilds its column sums once, so keep bands at least as tall as the window.
    let band = (radius as usize * 2).max(32);
    out.rgba.par_chunks_mut(stride * band).enumerate().for_each(|(b, chunk)| {
        let top = (b * band) as i32;
        let mut cols = vec![0u32; stride];
        for y in top - radius..=top + radius {
            for (c, &v) in cols.iter_mut().zip(line(y)) {
                *c += v as u32;
            }
        }
        let col = |cols: &[u32], x: i32, c: usize| cols[x.clamp(0, w - 1) as usize * 4 + c];
        for (k, row) in chunk.chunks_exact_mut(stride).enumerate() {
            let y = top + k as i32;
            if k > 0 {
                let (add, drop) = (line(y + radius), line(y - radius - 1));
                for i in 0..stride {
                    cols[i] = cols[i] + add[i] as u32 - drop[i] as u32;
                }
            }
            let mut acc = [0u32; 4];
            for x in -radius..=radius {
                for c in 0..4 {
                    acc[c] += col(&cols, x, c);
                }
            }
            for x in 0..w {
                for c in 0..4 {
                    row[x as usize * 4 + c] = (acc[c] / n) as u8;
                    acc[c] = acc[c] + col(&cols, x + radius + 1, c) - col(&cols, x - radius, c);
                }
            }
        }
    });
    out
}

fn sample_nearest(src: &Pixels, x: f64, y: f64) -> [u8; 4] {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    if ix < 0 || iy < 0 || ix >= src.width as i32 || iy >= src.height as i32 {
        [0, 0, 0, 0]
    } else {
        src.pixel(ix as u32, iy as u32)
    }
}

fn sample_bilinear(src: &Pixels, x: f64, y: f64) -> [u8; 4] {
    if x < 0.0 || y < 0.0 || x >= src.width as f64 || y >= src.height as f64 {
        return [0, 0, 0, 0];
    }
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(src.width - 1);
    let y1 = (y0 + 1).min(src.height - 1);
    let tx = (x - x0 as f64) as f32;
    let ty = (y - y0 as f64) as f32;
    let p00 = src.pixel(x0, y0);
    let p10 = src.pixel(x1, y0);
    let p01 = src.pixel(x0, y1);
    let p11 = src.pixel(x1, y1);
    let mut out = [0u8; 4];
    for i in 0..4 {
        let a = p00[i] as f32 * (1.0 - tx) + p10[i] as f32 * tx;
        let b = p01[i] as f32 * (1.0 - tx) + p11[i] as f32 * tx;
        out[i] = (a * (1.0 - ty) + b * ty).round().clamp(0.0, 255.0) as u8;
    }
    out
}

pub fn to_byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

pub fn luma(r: f64, g: f64, b: f64) -> f64 {
    0.299 * r + 0.587 * g + 0.114 * b
}
