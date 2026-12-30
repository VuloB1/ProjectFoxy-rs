use crate::blend::blend_rgb;
use crate::pixels::{box_blur, luma, to_byte, Pixels};

fn hash2(x: i32, y: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1).wrapping_add((y as u32).wrapping_mul(0x85EB_CA77)).wrapping_add(salt.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    h
}

fn hash_unit(h: u32) -> f64 {
    (h >> 8) as f64 / 16_777_216.0
}

struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed | 1)
    }
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f64 / 16_777_216.0
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn gauss(&mut self) -> f64 {
        let u = self.unit().max(1e-6);
        let v = self.unit();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

fn clampd(v: f64, a: f64, b: f64) -> f64 {
    v.clamp(a, b)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn smooth01(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn unpack(packed: f64) -> [f64; 3] {
    let c = packed.clamp(0.0, 16_777_215.0) as u32;
    [((c >> 16) & 255) as f64, ((c >> 8) & 255) as f64, (c & 255) as f64]
}

fn sample(src: &Pixels, x: f64, y: f64) -> [u8; 4] {
    let x = x.clamp(0.0, src.width.saturating_sub(1) as f64);
    let y = y.clamp(0.0, src.height.saturating_sub(1) as f64);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(src.width - 1);
    let y1 = (y0 + 1).min(src.height - 1);
    let tx = x - x0 as f64;
    let ty = y - y0 as f64;
    let p00 = src.pixel(x0, y0);
    let p10 = src.pixel(x1, y0);
    let p01 = src.pixel(x0, y1);
    let p11 = src.pixel(x1, y1);
    let mut out = [0u8; 4];
    for c in 0..4 {
        let a = p00[c] as f64 * (1.0 - tx) + p10[c] as f64 * tx;
        let b = p01[c] as f64 * (1.0 - tx) + p11[c] as f64 * tx;
        out[c] = (a * (1.0 - ty) + b * ty).round().clamp(0.0, 255.0) as u8;
    }
    out
}

fn put(row: &mut [u8], x: u32, p: [u8; 4]) {
    let o = x as usize * 4;
    row[o..o + 4].copy_from_slice(&p);
}

pub fn pixelize(src: &Pixels, amount: f64, long: f64) -> Pixels {
    let cell = ((amount / 100.0) * 0.04 * long).max(2.0) as u32;
    let mut out = src.clone();
    let mut y = 0;
    while y < src.height {
        let mut x = 0;
        while x < src.width {
            let p = src.pixel(x, y);
            for yy in y..(y + cell).min(src.height) {
                for xx in x..(x + cell).min(src.width) {
                    let i = ((yy * src.width + xx) * 4) as usize;
                    out.rgba[i..i + 4].copy_from_slice(&p);
                }
            }
            x += cell;
        }
        y += cell;
    }
    out
}

pub fn mosaic(src: &Pixels, amount: f64, long: f64) -> Pixels {
    let block = (long * (0.003 + amount / 100.0 * 0.057)).round().max(2.0) as u32;
    let mut out = src.clone();
    let mut y0 = 0;
    while y0 < src.height {
        let y1 = (y0 + block).min(src.height);
        let mut x0 = 0;
        while x0 < src.width {
            let x1 = (x0 + block).min(src.width);
            let mut sum = [0u64; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = src.pixel(x, y);
                    for c in 0..4 {
                        sum[c] += p[c] as u64;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let avg = [
                ((sum[0] + n / 2) / n) as u8,
                ((sum[1] + n / 2) / n) as u8,
                ((sum[2] + n / 2) / n) as u8,
                ((sum[3] + n / 2) / n) as u8,
            ];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * src.width + x) * 4) as usize;
                    out.rgba[i..i + 4].copy_from_slice(&avg);
                }
            }
            x0 += block;
        }
        y0 += block;
    }
    out
}

pub fn crystallize(src: &Pixels, size: f64, long: f64) -> Pixels {
    let cell = (long * (0.006 + size / 100.0 * 0.050)).max(3.0);
    let soft = box_blur(src, (cell * 0.25).round().max(1.0) as i32);
    let nx = (src.width as f64 / cell).ceil() as i32 + 2;
    let ny = (src.height as f64 / cell).ceil() as i32 + 2;
    let mut seeds = vec![(0.0, 0.0, [0u8; 4]); (nx * ny) as usize];
    for j in 0..ny {
        for i in 0..nx {
            let gi = i - 1;
            let gj = j - 1;
            let sx = (gi as f64 + 0.15 + 0.70 * hash_unit(hash2(gi, gj, 1))) * cell;
            let sy = (gj as f64 + 0.15 + 0.70 * hash_unit(hash2(gi, gj, 2))) * cell;
            let px = sx.round().clamp(0.0, src.width as f64 - 1.0) as u32;
            let py = sy.round().clamp(0.0, src.height as f64 - 1.0) as u32;
            seeds[(j * nx + i) as usize] = (sx, sy, soft.pixel(px, py));
        }
    }
    let mut out = src.clone();
    out.par_rows(|y, row| {
        let cj = (y as f64 / cell).floor() as i32 + 1;
        for x in 0..src.width {
            let ci = (x as f64 / cell).floor() as i32 + 1;
            let mut best = f64::MAX;
            let mut pick = [0u8; 4];
            for j in cj - 1..=cj + 1 {
                for i in ci - 1..=ci + 1 {
                    let jj = j.clamp(0, ny - 1);
                    let ii = i.clamp(0, nx - 1);
                    let s = seeds[(jj * nx + ii) as usize];
                    let dist = (s.0 - x as f64).powi(2) + (s.1 - y as f64).powi(2);
                    if dist < best {
                        best = dist;
                        pick = s.2;
                    }
                }
            }
            put(row, x, pick);
        }
    });
    out
}

pub fn halftone(src: &Pixels, size: f64, angle: f64, color: bool) -> Pixels {
    let long = src.width.max(src.height) as f64;
    let cell = (long * (0.004 + size / 100.0 * 0.020)).max(5.0);
    let blurred = box_blur(src, (cell * 0.35).round().max(1.0) as i32);
    let rad = angle.to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let corners = [(0.0, 0.0), (src.width as f64 - 1.0, 0.0), (0.0, src.height as f64 - 1.0), (src.width as f64 - 1.0, src.height as f64 - 1.0)];
    let mut umin = f64::MAX;
    let mut umax = f64::MIN;
    let mut wmin = f64::MAX;
    let mut wmax = f64::MIN;
    for (x, y) in corners {
        let u = x * ca + y * sa;
        let w = -x * sa + y * ca;
        umin = umin.min(u);
        umax = umax.max(u);
        wmin = wmin.min(w);
        wmax = wmax.max(w);
    }
    let ci0 = (umin / cell).floor() as i32 - 1;
    let ci1 = (umax / cell).floor() as i32 + 1;
    let cj0 = (wmin / cell).floor() as i32 - 1;
    let cj1 = (wmax / cell).floor() as i32 + 1;
    let gw = (ci1 - ci0 + 1) as usize;
    let gh = (cj1 - cj0 + 1) as usize;
    let mut dots = vec![(0.0, [0u8; 3]); gw * gh];
    for j in 0..gh {
        for i in 0..gw {
            let cu = (ci0 + i as i32) as f64 * cell + cell * 0.5;
            let cv = (cj0 + j as i32) as f64 * cell + cell * 0.5;
            let px = (cu * ca - cv * sa).round().clamp(0.0, src.width as f64 - 1.0) as u32;
            let py = (cu * sa + cv * ca).round().clamp(0.0, src.height as f64 - 1.0) as u32;
            let p = blurred.pixel(px, py);
            let lum = luma(p[0] as f64, p[1] as f64, p[2] as f64);
            dots[j * gw + i] = (cell * 0.72 * (1.0 - lum / 255.0).sqrt(), if color { [p[0], p[1], p[2]] } else { [0, 0, 0] });
        }
    }
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let u = x as f64 * ca + y as f64 * sa;
            let w = -(x as f64) * sa + y as f64 * ca;
            let ci = (u / cell).floor() as i32;
            let cj = (w / cell).floor() as i32;
            let mut cover = 0.0;
            let mut col = [0u8; 3];
            for dj in -1..=1 {
                for di in -1..=1 {
                    let ii = (ci + di - ci0) as usize;
                    let jj = (cj + dj - cj0) as usize;
                    if ii >= gw || jj >= gh {
                        continue;
                    }
                    let dot = dots[jj * gw + ii];
                    let du = u - (ci + di) as f64 * cell - cell * 0.5;
                    let dv = w - (cj + dj) as f64 * cell - cell * 0.5;
                    let reach = dot.0 + 0.5;
                    let dist2 = du * du + dv * dv;
                    if dist2 >= reach * reach {
                        continue;
                    }
                    let c = (reach - dist2.sqrt()).clamp(0.0, 1.0);
                    if c > cover {
                        cover = c;
                        col = dot.1;
                    }
                }
            }
            let src_a = src.pixel(x, y)[3];
            put(row, x, [
                (255.0 * (1.0 - cover) + col[0] as f64 * cover).round() as u8,
                (255.0 * (1.0 - cover) + col[1] as f64 * cover).round() as u8,
                (255.0 * (1.0 - cover) + col[2] as f64 * cover).round() as u8,
                src_a,
            ]);
        }
    });
    out
}

fn spot(shape: i32, u: f64, v: f64) -> f64 {
    match shape {
        1 => u.abs().max(v.abs()),
        2 => u.abs() + v.abs(),
        3 => v.abs(),
        _ => u * u + v * v,
    }
}

fn spot_rank(shape: i32, u: f64, v: f64) -> f64 {
    let f = spot(shape, u, v);
    let fmax = match shape {
        1 => 0.5,
        2 => 1.0,
        3 => 0.5,
        _ => 0.5,
    };
    (f / fmax).clamp(0.0, 1.0)
}

fn screen_cover(x: f64, y: f64, angle: f64, pitch: f64, shape: i32, amount: f64) -> f64 {
    if amount <= 0.004 {
        return 0.0;
    }
    if amount >= 0.996 {
        return 1.0;
    }
    let rank = |px: f64, py: f64| {
        let rad = angle.to_radians();
        let (ca, sa) = (rad.cos(), rad.sin());
        let u = (px * ca + py * sa) / pitch;
        let v = (-px * sa + py * ca) / pitch;
        spot_rank(shape, u - u.floor() - 0.5, v - v.floor() - 0.5)
    };
    let r = rank(x, y);
    let width = ((rank(x + 1.0, y) - r).abs() + (rank(x, y + 1.0) - r).abs()).max(1e-3);
    ((amount - r) / width + 0.5).clamp(0.0, 1.0)
}

pub fn halftone_print(src: &Pixels, size: f64, ink: f64, shape: f64, angle: f64, gain: f64, paper: f64) -> Pixels {
    let long = src.width.max(src.height) as f64;
    let pitch = (long * (0.002 + size * 0.000113)).max(3.0);
    let mode = ink.round().clamp(0.0, 2.0) as i32;
    let shape = shape.round().clamp(0.0, 3.0) as i32;
    let gain = gain / 100.0 * 0.5;
    let paper = unpack(paper);
    let tone = box_blur(src, (pitch * 0.35).round().max(1.0) as i32);
    let screens: Vec<(f64, f64)> = if mode == 0 {
        vec![(45.0 + angle, pitch), (22.5 + angle, pitch), (angle, pitch)]
    } else if mode == 1 {
        vec![(15.0 + angle, pitch), (75.0 + angle, pitch), (angle, pitch), (45.0 + angle, pitch)]
    } else {
        vec![(45.0 + angle, pitch)]
    };
    let gained = |c: f64| (c + gain * c * (1.0 - c) * 2.0).clamp(0.0, 1.0);
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let t = tone.pixel(x, y);
            let r = t[0] as f64 / 255.0;
            let g = t[1] as f64 / 255.0;
            let b = t[2] as f64 / 255.0;
            let mut c = 1.0 - r;
            let mut m = 1.0 - g;
            let mut yy = 1.0 - b;
            let mut k = 0.0;
            if mode == 1 {
                k = c.min(m).min(yy);
                let rest = 1.0 - k;
                if rest > 1e-6 {
                    c = (c - k) / rest;
                    m = (m - k) / rest;
                    yy = (yy - k) / rest;
                } else {
                    c = 0.0;
                    m = 0.0;
                    yy = 0.0;
                }
            } else if mode == 2 {
                k = 1.0 - (0.299 * r + 0.587 * g + 0.114 * b);
            }
            let mut out_rgb = paper;
            if mode == 2 {
                let cov = screen_cover(x as f64, y as f64, screens[0].0, pitch, shape, gained(k));
                for ch in &mut out_rgb {
                    *ch *= 1.0 - cov;
                }
            } else {
                out_rgb[0] *= 1.0 - screen_cover(x as f64, y as f64, screens[0].0, pitch, shape, gained(c));
                out_rgb[1] *= 1.0 - screen_cover(x as f64, y as f64, screens[1].0, pitch, shape, gained(m));
                out_rgb[2] *= 1.0 - screen_cover(x as f64, y as f64, screens[2].0, pitch, shape, gained(yy));
                if mode == 1 {
                    let cov = screen_cover(x as f64, y as f64, screens[3].0, pitch, shape, gained(k));
                    for ch in &mut out_rgb {
                        *ch *= 1.0 - cov;
                    }
                }
            }
            put(row, x, [out_rgb[0].round() as u8, out_rgb[1].round() as u8, out_rgb[2].round() as u8, src.pixel(x, y)[3]]);
        }
    });
    out
}

fn extreme_max(src: &[f32], w: usize, h: usize, reach: i32) -> Vec<f32> {
    let mut tmp = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut m = 0.0f32;
            for dx in -reach..=reach {
                let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                m = m.max(src[y * w + xx]);
            }
            tmp[y * w + x] = m;
        }
    }
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut m = 0.0f32;
            for dy in -reach..=reach {
                let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                m = m.max(tmp[yy * w + x]);
            }
            out[y * w + x] = m;
        }
    }
    out
}

fn box_mean(src: &[f32], w: usize, h: usize, reach: i32) -> Vec<f32> {
    let reach = reach.max(0);
    let mut tmp = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            let mut n = 0.0;
            for dx in -reach..=reach {
                let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                sum += src[y * w + xx];
                n += 1.0;
            }
            tmp[y * w + x] = sum / n;
        }
    }
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            let mut n = 0.0;
            for dy in -reach..=reach {
                let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;
                sum += tmp[yy * w + x];
                n += 1.0;
            }
            out[y * w + x] = sum / n;
        }
    }
    out
}

fn sample_small(plane: &[f32], w: usize, h: usize, x: u32, y: u32, factor: f64) -> f32 {
    let sx = ((x as f64 + 0.5) / factor - 0.5).clamp(0.0, w as f64 - 1.0);
    let sy = ((y as f64 + 0.5) / factor - 0.5).clamp(0.0, h as f64 - 1.0);
    let x0 = sx.floor() as usize;
    let y0 = sy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = (sx - x0 as f64) as f32;
    let ty = (sy - y0 as f64) as f32;
    let a = plane[y0 * w + x0] * (1.0 - tx) + plane[y0 * w + x1] * tx;
    let b = plane[y1 * w + x0] * (1.0 - tx) + plane[y1 * w + x1] * tx;
    a * (1.0 - ty) + b * ty
}

pub fn document(src: &Pixels, kind: f64, radius: f64, strength: f64, shadow: f64, keep_color: bool) -> Pixels {
    let kind = kind.round().clamp(0.0, 3.0) as i32;
    let long = src.width.max(src.height) as f64;
    let small = src.resized_max(640);
    let factor = long / small.width.max(small.height).max(1) as f64;
    let (ww, wh) = (small.width as usize, small.height as usize);
    let mut ch = [vec![0.0f32; ww * wh], vec![0.0f32; ww * wh], vec![0.0f32; ww * wh]];
    for y in 0..wh {
        for x in 0..ww {
            let p = small.pixel(x as u32, y as u32);
            for c in 0..3 {
                ch[c][y * ww + x] = p[c] as f32 / 255.0;
            }
        }
    }
    let reach = ((long * (0.008 + radius * 0.05)) / factor).round().max(3.0) as i32;
    let mut bg = [Vec::new(), Vec::new(), Vec::new()];
    for c in 0..3 {
        let ext = extreme_max(&ch[c], ww, wh, reach);
        bg[c] = box_mean(&box_mean(&ext, ww, wh, reach / 2 + 1), ww, wh, reach / 2 + 1);
    }
    let mut bg_luma = vec![0.0f32; ww * wh];
    let mut bg_mean = 0.0;
    for i in 0..bg_luma.len() {
        bg_luma[i] = luma(bg[0][i] as f64, bg[1][i] as f64, bg[2][i] as f64) as f32;
        bg_mean += bg_luma[i] as f64;
    }
    bg_mean = (bg_mean / bg_luma.len() as f64).max(0.05);
    let lo = if kind == 2 { strength * 0.3 } else { strength * 0.5 };
    let hi = if kind == 2 { 1.0 - strength * 0.2 } else { 1.0 - strength * 0.25 };
    let threshold_k = 0.5 - 0.45 * strength;
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let p = src.pixel(x, y);
            let inn = [p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0];
            let bl = (sample_small(&bg_luma, ww, wh, x, y, factor) as f64).max(0.04);
            let light = lerp(bg_mean, bl, shadow);
            let mut o = [0.0; 3];
            if kind == 0 {
                for c in 0..3 {
                    let b = if keep_color { bl } else { (sample_small(&bg[c], ww, wh, x, y, factor) as f64).max(0.04) };
                    o[c] = (inn[c] / b).clamp(0.0, 1.0);
                }
            } else if kind == 1 {
                let g = (luma(inn[0], inn[1], inn[2]) / light.max(0.04)).clamp(0.0, 1.0);
                let e = ((g - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0);
                o = [e, e, e];
            } else if kind == 2 {
                for c in 0..3 {
                    let b = lerp(bg_mean, sample_small(&bg[c], ww, wh, x, y, factor) as f64, shadow).max(0.04);
                    o[c] = (((inn[c] / b).clamp(0.0, 1.0) - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0);
                }
            } else {
                let l = luma(inn[0], inn[1], inn[2]);
                let cut = bl * (1.0 - threshold_k);
                let e = smooth01((l - cut * 0.92) / (cut * 0.16).max(1e-3));
                o = [e, e, e];
            }
            put(row, x, [to_byte(o[0]), to_byte(o[1]), to_byte(o[2]), p[3]]);
        }
    });
    out
}

pub fn vignette(src: &Pixels, amount: f64, size: f64, softness: f64, roundness: f64, cx_off: f64, cy_off: f64) -> Pixels {
    if amount == 0.0 {
        return src.clone();
    }
    let r0 = size * 1.1;
    let r1 = r0 + 0.05 + softness;
    let w = src.width as f64;
    let h = src.height as f64;
    let hw = (w * 0.5).max(1.0);
    let hh = (h * 0.5).max(1.0);
    let cx = hw + cx_off / 100.0 * hw;
    let cy = hh + cy_off / 100.0 * hh;
    let corner = (hw * hw + hh * hh).sqrt();
    let mut out = src.clone();
    out.par_rows(|y, row| {
        let ny = (y as f64 + 0.5 - cy) / hh;
        for x in 0..src.width {
            let nx = (x as f64 + 0.5 - cx) / hw;
            let ellipse = (nx * nx + ny * ny).sqrt() * 0.7071067811865476;
            let dist = if roundness > 0.0 {
                let circle = ((nx * hw).powi(2) + (ny * hh).powi(2)).sqrt() / corner;
                ellipse + (circle - ellipse) * roundness
            } else if roundness < 0.0 {
                let boxed = nx.abs().max(ny.abs());
                ellipse + (boxed - ellipse) * -roundness
            } else {
                ellipse
            };
            let mask = smooth01((dist - r0) / (r1 - r0).max(1e-3));
            let p = src.pixel(x, y);
            let mut o = p;
            for c in 0..3 {
                let v = p[c] as f64;
                o[c] = if amount >= 0.0 {
                    (v * (1.0 - amount * mask)).round() as u8
                } else {
                    (v + (255.0 - v) * -amount * mask).round() as u8
                };
            }
            put(row, x, o);
        }
    });
    out
}

pub fn frosted(src: &Pixels, amount: f64, long: f64) -> Pixels {
    if amount <= 0.0 {
        return src.clone();
    }
    let spread = 1.0 + amount * 0.008 * long;
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let sx = x as f64 + (hash_unit(hash2(x as i32, y as i32, 11)) - 0.5) * 2.0 * spread;
            let sy = y as f64 + (hash_unit(hash2(x as i32, y as i32, 12)) - 0.5) * 2.0 * spread;
            put(row, x, sample(src, sx, sy));
        }
    });
    out
}

pub fn swirl(src: &Pixels, angle: f64, radius: f64, cx: f64, cy: f64) -> Pixels {
    if angle.abs() < 1e-6 {
        return src.clone();
    }
    let ox = (src.width as f64 - 1.0) * (0.5 + cx / 200.0);
    let oy = (src.height as f64 - 1.0) * (0.5 + cy / 200.0);
    let radius = (radius * 0.5 * (src.width as f64).hypot(src.height as f64)).max(1.0);
    let rad = angle.to_radians();
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let r = dx.hypot(dy);
            if r >= radius {
                put(row, x, src.pixel(x, y));
                continue;
            }
            let t = 1.0 - r / radius;
            let a = rad * t * t;
            let (ca, sa) = (a.cos(), a.sin());
            put(row, x, sample(src, ox + dx * ca + dy * sa, oy - dx * sa + dy * ca));
        }
    });
    out
}

fn stroke(dist: f64, width: f64) -> f64 {
    (width * 0.5 + 0.5 - dist).clamp(0.0, 1.0)
}

fn over(row: &mut [u8], x: u32, rgb: [f64; 3], alpha: f64) {
    let o = x as usize * 4;
    let a = alpha.clamp(0.0, 1.0);
    for c in 0..3 {
        row[o + c] = (row[o + c] as f64 * (1.0 - a) + rgb[c] * a).round().clamp(0.0, 255.0) as u8;
    }
}

fn paint(fill: f64, color: f64, second: f64, t: f64) -> [f64; 3] {
    let a = unpack(color);
    match fill.round() as i32 {
        1 => {
            let b = unpack(second);
            let u = t.clamp(0.0, 1.0);
            [lerp(a[0], b[0], u), lerp(a[1], b[1], u), lerp(a[2], b[2], u)]
        }
        2 => {
            let h = (t.fract() * 6.0).clamp(0.0, 5.999);
            let i = h.floor() as i32;
            let f = h - i as f64;
            let q = (1.0 - f) * 255.0;
            let p = f * 255.0;
            match i {
                0 => [255.0, p, 0.0],
                1 => [q, 255.0, 0.0],
                2 => [0.0, 255.0, p],
                3 => [0.0, q, 255.0],
                4 => [p, 0.0, 255.0],
                _ => [255.0, 0.0, q],
            }
        }
        _ => a,
    }
}

pub fn lines(src: &Pixels, density: f64, thickness: f64, pattern: f64, angle: f64, opacity: f64, color: f64, offset: f64, fill: f64, second: f64) -> Pixels {
    let long = src.width.max(src.height) as f64;
    let spacing = (long * 0.95 / density.max(1.0)).max(2.5);
    let thick = (spacing * thickness / 100.0).max(1.0);
    let kind = pattern.round().clamp(0.0, 4.0) as i32;
    let psi = angle.to_radians();
    let phase = offset / 100.0 * spacing;
    let dirs: &[(f64,)] = &[];
    let _ = dirs;
    let mut angles = [0.0; 2];
    let mut count = 1;
    match kind {
        0 => angles[0] = 0.0,
        1 => angles[0] = std::f64::consts::FRAC_PI_2,
        2 => {
            angles[0] = 0.0;
            angles[1] = std::f64::consts::FRAC_PI_2;
            count = 2;
        }
        3 => angles[0] = psi,
        _ => {
            angles[0] = psi;
            angles[1] = psi + std::f64::consts::FRAC_PI_2;
            count = 2;
        }
    }
    let mut out = src.clone();
    let w = src.width as f64;
    let h = src.height as f64;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let mut cover: f64 = 0.0;
            for i in 0..count {
                let nx = -angles[i].sin();
                let ny = angles[i].cos();
                let s = x as f64 * nx + y as f64 * ny + phase;
                let mut m = s.rem_euclid(spacing);
                if m < 0.0 {
                    m += spacing;
                }
                cover = cover.max(stroke(m.min(spacing - m), thick));
            }
            if cover <= 0.0 {
                continue;
            }
            over(row, x, paint(fill, color, second, y as f64 / h), cover * opacity);
            let _ = w;
        }
    });
    out
}

fn ring_radius(shape: i32, dx: f64, dy: f64) -> f64 {
    match shape {
        1 => dx.abs().max(dy.abs()),
        2 => dx.abs() + dy.abs(),
        3 => (dx.abs() * 0.8660254 + dy.abs() * 0.5).max(dy.abs()),
        _ => dx.hypot(dy),
    }
}

pub fn rings(src: &Pixels, shape: f64, density: f64, thickness: f64, inner: f64, outer: f64, cx: f64, cy: f64, color: f64, opacity: f64, fill: f64, second: f64) -> Pixels {
    let long = src.width.max(src.height) as f64;
    let spacing = (long * 0.95 / density.max(1.0)).max(2.5);
    let thick = (spacing * thickness / 100.0).max(1.0);
    let shape = shape.round().clamp(0.0, 3.0) as i32;
    let w = src.width as f64;
    let h = src.height as f64;
    let ox = (w - 1.0) * cx / 100.0;
    let oy = (h - 1.0) * cy / 100.0;
    let mut reach: f64 = 1.0;
    for i in 0..4 {
        let px = if i & 1 == 1 { w - 1.0 } else { 0.0 };
        let py = if i & 2 == 2 { h - 1.0 } else { 0.0 };
        reach = reach.max(ring_radius(shape, px - ox, py - oy));
    }
    let rin = inner / 100.0 * reach;
    let rout = outer / 100.0 * reach;
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let rho = ring_radius(shape, x as f64 - ox, y as f64 - oy);
            if rho < rin - thick || rho > rout + thick {
                continue;
            }
            let mut m = (rho - rin).rem_euclid(spacing);
            if m < 0.0 {
                m += spacing;
            }
            let mut cover = stroke((m - spacing * 0.5).abs(), thick);
            cover *= (rho - rin + 0.5).clamp(0.0, 1.0) * (rout - rho + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            over(row, x, paint(fill, color, second, x as f64 / w), cover * opacity);
        }
    });
    out
}

pub fn speed(src: &Pixels, style: f64, amount: f64, thickness: f64, inner: f64, outer: f64, cx: f64, cy: f64, color: f64, opacity: f64, variation: f64, seed: f64, fill: f64, second: f64) -> Pixels {
    let style = style.round().clamp(0.0, 3.0) as i32;
    let count = amount.round().clamp(3.0, 400.0) as i32;
    let width_k = thickness / 100.0;
    let w = src.width as f64;
    let h = src.height as f64;
    let ox = (w - 1.0) * cx / 100.0;
    let oy = (h - 1.0) * cy / 100.0;
    let mut reach: f64 = 1.0;
    for i in 0..4 {
        let px = if i & 1 == 1 { w - 1.0 } else { 0.0 };
        let py = if i & 2 == 2 { h - 1.0 } else { 0.0 };
        reach = reach.max((px - ox).hypot(py - oy));
    }
    let rin = inner / 100.0 * reach;
    let rout = (outer / 100.0 * reach).max(rin + 1.0);
    let variation = variation.clamp(0.0, 1.0);
    let seed = seed.round() as u32;
    let sector = std::f64::consts::TAU / count as f64;
    let mut rays = Vec::with_capacity(count as usize);
    for i in 0..count {
        let mut rng = Rng::new(seed.wrapping_mul(7919).wrapping_add(i as u32 * 104729).wrapping_add(13));
        let jitter = (rng.unit() - 0.5) * variation;
        let w_scale = 1.0 - variation * rng.unit() * 0.85;
        rays.push((
            (i as f64 + 0.5 + jitter * 0.8) * sector,
            width_k * sector * 0.5 * if style == 0 { 1.0 } else { w_scale },
            if style == 3 { rin + (rout - rin) * variation * rng.unit() * 0.8 } else { rin },
        ));
    }
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let r = dx.hypot(dy);
            if r < rin || r > rout + 1.0 {
                continue;
            }
            let theta = dy.atan2(dx) + std::f64::consts::PI;
            let idx = (theta / sector) as i32;
            let mut cover: f64 = 0.0;
            for di in -1..=1 {
                let k = (idx + di).rem_euclid(count) as usize;
                let ray = rays[k];
                if r < ray.2 {
                    continue;
                }
                let mut dtheta = theta - ray.0;
                dtheta = (dtheta + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                let dist = dtheta.abs() * r;
                let reach_frac = ((r - ray.2) / (rout - ray.2).max(1.0)).clamp(0.0, 1.0);
                let half = if style == 0 {
                    ray.1 * r
                } else if style == 1 {
                    ray.1 * r * reach_frac
                } else if style == 2 {
                    (width_k * 0.012 * w.max(h)).max(0.5)
                } else {
                    ray.1 * r * (0.35 + 0.65 * reach_frac)
                };
                cover = cover.max((half + 0.5 - dist).clamp(0.0, 1.0));
            }
            cover *= (r - rin + 0.5).clamp(0.0, 1.0) * (rout - r + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            over(row, x, paint(fill, color, second, r / reach), cover * opacity);
        }
    });
    out
}

fn fract(v: f64) -> f64 {
    v - v.floor()
}

fn edge_step(d: f64, aa: f64) -> f64 {
    (d / aa.max(1e-4) + 0.5).clamp(0.0, 1.0)
}

fn value_noise(x: f64, y: f64, salt: u32) -> f64 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let fx = smooth01(x - xi as f64);
    let fy = smooth01(y - yi as f64);
    let a = hash_unit(hash2(xi, yi, salt));
    let b = hash_unit(hash2(xi + 1, yi, salt));
    let c = hash_unit(hash2(xi, yi + 1, salt));
    let d = hash_unit(hash2(xi + 1, yi + 1, salt));
    lerp(lerp(a, b, fx), lerp(c, d, fx), fy)
}

fn motif(kind: i32, u: f64, v: f64, aa: f64) -> f64 {
    match kind {
        1 => {
            let row = v.floor();
            let dx = fract(u + if row as i32 & 1 == 1 { 0.5 } else { 0.0 }) - 0.5;
            let dy = fract(v) - 0.5;
            edge_step(0.26 - dx.hypot(dy), aa)
        }
        2 => edge_step(0.25 - (fract(v) - 0.5).abs(), aa),
        3 => edge_step(0.25 - (fract(u) - 0.5).abs(), aa),
        4 => edge_step(0.25 - (fract(u + v) - 0.5).abs(), aa),
        5 => {
            let fu = fract(u);
            let fv = fract(v);
            let parity = (u.floor() as i32 + v.floor() as i32) & 1;
            let edge = fu.min(1.0 - fu).min(fv).min(1.0 - fv);
            0.5 + if parity == 1 { 0.5 } else { -0.5 } * (edge / aa).clamp(0.0, 1.0)
        }
        6 => {
            let band_h = edge_step(0.16 - (fract(v) - 0.5).abs(), aa);
            let band_v = edge_step(0.16 - (fract(u) - 0.5).abs(), aa);
            (0.5 * band_h + 0.5 * band_v).clamp(0.0, 1.0)
        }
        7 => {
            let s = u + v;
            let t = u - v;
            let fs = fract(s);
            let ft = fract(t);
            let parity = (s.floor() as i32 + t.floor() as i32) & 1;
            let edge = fs.min(1.0 - fs).min(ft).min(1.0 - ft);
            0.5 + if parity == 1 { 0.5 } else { -0.5 } * (edge / (aa * 1.4)).clamp(0.0, 1.0)
        }
        8 => {
            let tri = (fract(u) - 0.5).abs() * 2.0;
            edge_step(0.16 - (fract(v + tri * 0.5) - 0.5).abs(), aa)
        }
        9 => edge_step(0.16 - (fract(v + 0.18 * (u * std::f64::consts::TAU).sin()) - 0.5).abs(), aa),
        10 => {
            let row = v.floor();
            let fu = fract(u + if row as i32 & 1 == 1 { 0.5 } else { 0.0 });
            let fv = fract(v);
            let edge = fu.min(1.0 - fu).min(fv).min(1.0 - fv);
            1.0 - edge_step(0.06 - edge, aa)
        }
        11 => {
            let rh = 1.7320508;
            let wrap = |a: f64, b: f64| a - b * (a / b).floor();
            let ax = wrap(u, 1.0) - 0.5;
            let ay = wrap(v * rh, rh) - rh * 0.5;
            let bx = wrap(u - 0.5, 1.0) - 0.5;
            let by = wrap(v * rh - rh * 0.5, rh) - rh * 0.5;
            let first = ax * ax + ay * ay < bx * bx + by * by;
            let gx = if first { ax.abs() } else { bx.abs() };
            let gy = if first { ay.abs() } else { by.abs() };
            edge_step(gx.max(gx * 0.5 + gy * 0.8660254) - 0.43, aa)
        }
        12 => {
            let ry = v / 0.8660254;
            let iy = ry.floor();
            let fy = fract(ry);
            let fx = fract(u + if iy as i32 & 1 == 1 { 0.5 } else { 0.0 });
            edge_step((1.0 - 2.0 * (fx - 0.5).abs() - fy) * 0.45, aa)
        }
        13 => {
            let dx = (fract(u) - 0.5).abs();
            let dy = (fract(v) - 0.5).abs();
            edge_step(0.62 - (dx.sqrt() + dy.sqrt()), aa * 2.0)
        }
        14 => {
            let dx = (fract(u) - 0.5).abs();
            let dy = (fract(v) - 0.5).abs();
            (edge_step(0.09 - dy, aa) * edge_step(0.32 - dx, aa)).max(edge_step(0.09 - dx, aa) * edge_step(0.32 - dy, aa))
        }
        15 => {
            let row = (v * 2.0).floor();
            let fu = fract(u + if row as i32 & 1 == 1 { 0.5 } else { 0.0 }) - 0.5;
            let fv = fract(v * 2.0);
            edge_step(0.07 - (fu.hypot(fv) - 0.5).abs(), aa * 2.0)
        }
        16 => {
            let column = u.floor();
            let fu = fract(u);
            let t = if column as i32 & 1 == 1 { fu + v } else { -fu + v };
            edge_step(0.22 - (fract(t * 2.0) - 0.5).abs(), aa * 2.0)
        }
        17 => {
            let n = 0.55 * value_noise(u * 1.2, v * 1.2, 5) + 0.3 * value_noise(u * 2.6, v * 2.6, 6) + 0.15 * value_noise(u * 5.0, v * 5.0, 7);
            if n < 0.42 { 0.0 } else if n < 0.58 { 0.45 } else if n < 0.7 { 0.75 } else { 1.0 }
        }
        18 => value_noise(u * 24.0, v * 24.0, 9) * 0.8 + value_noise(u * 60.0, v * 60.0, 3) * 0.2,
        19 => edge_step(0.03 - fract(u).min(1.0 - fract(u)), aa).max(edge_step(0.03 - fract(v).min(1.0 - fract(v)), aa)),
        20 => {
            let ci = u.floor() as i32;
            let cj = v.floor() as i32;
            let mut best = 1e9;
            let mut second = 1e9;
            let mut id = 0;
            for j in -1..=1 {
                for i in -1..=1 {
                    let px = (ci + i) as f64 + 0.15 + 0.7 * hash_unit(hash2(ci + i, cj + j, 21));
                    let py = (cj + j) as f64 + 0.15 + 0.7 * hash_unit(hash2(ci + i, cj + j, 22));
                    let d = (px - u).hypot(py - v);
                    if d < best {
                        second = best;
                        best = d;
                        id = hash2(ci + i, cj + j, 23);
                    } else if d < second {
                        second = d;
                    }
                }
            }
            (0.25 + 0.75 * hash_unit(id)) * edge_step(second - best - 0.05, aa * 2.0)
        }
        21 => {
            let fu = fract(u) - 0.5;
            let fv = fract(v) - 0.5;
            edge_step(0.3 - fu.abs().max(fv.abs()), aa)
        }
        _ => {
            let dx = fract(u) - 0.5;
            let dy = fract(v) - 0.5;
            edge_step(0.28 - dx.hypot(dy), aa)
        }
    }
}

pub fn pattern(src: &Pixels, motif_id: f64, ink: f64, bg: f64, scale: f64, rotate: f64, ox: f64, oy: f64, opacity: f64) -> Pixels {
    let long = src.width.max(src.height) as f64;
    let cell = (long * 0.03 * scale / 100.0).max(4.0);
    let rad = rotate.to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let fg = unpack(ink);
    let back = unpack(bg);
    let kind = motif_id.round().clamp(0.0, 21.0) as i32;
    let aa = 1.0 / cell;
    let w = src.width as f64;
    let h = src.height as f64;
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let px = x as f64 - w * 0.5;
            let py = y as f64 - h * 0.5;
            let u = (px * ca + py * sa) / cell + ox / 100.0;
            let v = (-px * sa + py * ca) / cell + oy / 100.0;
            let m = motif(kind, u, v, aa).clamp(0.0, 1.0);
            over(row, x, [lerp(back[0], fg[0], m), lerp(back[1], fg[1], m), lerp(back[2], fg[2], m)], opacity);
        }
    });
    out
}

fn rounded_sdf(px: f64, py: f64, cx: f64, cy: f64, hx: f64, hy: f64, r: f64) -> f64 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

pub fn edgeline(src: &Pixels, thickness: f64, margin: f64, roundness: f64, style: f64, color: f64, opacity: f64) -> Pixels {
    let long = src.width.max(src.height) as f64;
    let thick = (long * 0.02 * thickness / 100.0).max(1.0);
    let w = src.width as f64;
    let h = src.height as f64;
    let margin = w.min(h) * 0.2 * margin / 100.0 + thick * 0.5;
    let hx = w * 0.5 - margin;
    let hy = h * 0.5 - margin;
    if hx < 2.0 || hy < 2.0 {
        return src.clone();
    }
    let r = hx.min(hy) * roundness / 100.0;
    let style = style.round().clamp(0.0, 4.0) as i32;
    let ink = unpack(color);
    let cx = w * 0.5;
    let cy = h * 0.5;
    let dash = thick * 4.0;
    let gap = thick * 2.5;
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let sd = rounded_sdf(x as f64 + 0.5, y as f64 + 0.5, cx, cy, hx, hy, r);
            let mut cover = if style == 4 {
                let one = thick * 0.38;
                let off = thick * 0.5 - one * 0.5 + one * 0.6;
                stroke((sd + off).abs(), one).max(stroke((sd - off).abs(), one))
            } else {
                stroke(sd.abs(), thick)
            };
            if cover <= 0.0 {
                continue;
            }
            if (1..=3).contains(&style) {
                let s = outline_param(x as f64 + 0.5, y as f64 + 0.5, cx, cy, hx, hy, r);
                let pattern = if style == 1 {
                    let period = dash + gap;
                    let m = s.rem_euclid(period);
                    (m.min(dash - m) + 0.5).clamp(0.0, 1.0)
                } else if style == 2 {
                    let period = thick * 2.2;
                    let m = s.rem_euclid(period) - period * 0.5;
                    cover = 1.0;
                    (stroke(m.hypot(sd), thick)).clamp(0.0, 1.0)
                } else {
                    let period = dash + gap * 2.0 + thick;
                    let m = s.rem_euclid(period);
                    let dash_p = (m.min(dash - m) + 0.5).clamp(0.0, 1.0);
                    let dot_c = dash + gap + thick * 0.5;
                    let dot_p = (thick * 0.5 + 0.5 - (m - dot_c).abs()).clamp(0.0, 1.0);
                    dash_p.max(dot_p)
                };
                cover *= pattern;
            }
            if cover <= 0.0 {
                continue;
            }
            over(row, x, ink, cover * opacity);
        }
    });
    out
}

fn outline_param(px: f64, py: f64, cx: f64, cy: f64, hx: f64, hy: f64, r: f64) -> f64 {
    let sx = hx - r;
    let sy = hy - r;
    let rx = px - cx;
    let ry = py - cy;
    let a = 0.5 * std::f64::consts::PI * r;
    let t = 2.0 * sx;
    let s = 2.0 * sy;
    let quarter = 0.5 * std::f64::consts::PI;
    let q = |angle: f64, first: f64| ((angle - first) / quarter).clamp(0.0, 1.0) * a;
    if rx > sx && ry < -sy {
        return t + q((ry + sy).atan2(rx - sx), -quarter);
    }
    if rx > sx && ry > sy {
        return t + a + s + q((ry - sy).atan2(rx - sx), 0.0);
    }
    if rx < -sx && ry > sy {
        let mut ang = (ry - sy).atan2(rx + sx);
        if ang < 0.0 {
            ang += std::f64::consts::TAU;
        }
        return 2.0 * t + 2.0 * a + s + q(ang, quarter);
    }
    if rx < -sx && ry < -sy {
        let mut ang = (ry + sy).atan2(rx + sx);
        if ang < 0.0 {
            ang += std::f64::consts::TAU;
        }
        return 2.0 * t + 3.0 * a + 2.0 * s + q(ang, std::f64::consts::PI);
    }
    if rx.abs() <= sx {
        return if ry < 0.0 { rx + sx } else { t + 2.0 * a + s + (sx - rx) };
    }
    if rx > 0.0 { t + a + (ry + sy) } else { 2.0 * t + 3.0 * a + s + (sy - ry) }
}

struct Light {
    w: i32,
    h: i32,
    d: Vec<f32>,
}

impl Light {
    fn new(w: i32, h: i32) -> Self {
        Self { w, h, d: vec![0.0; (w * h * 3) as usize] }
    }
    fn add(&mut self, x: i32, y: i32, c: [f32; 3], k: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = ((y * self.w + x) * 3) as usize;
        self.d[i] += c[0] * k;
        self.d[i + 1] += c[1] * k;
        self.d[i + 2] += c[2] * k;
    }
    fn sample(&self, fx: f64, fy: f64) -> [f32; 3] {
        let fx = fx.clamp(0.0, (self.w - 1) as f64);
        let fy = fy.clamp(0.0, (self.h - 1) as f64);
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let tx = (fx - x0 as f64) as f32;
        let ty = (fy - y0 as f64) as f32;
        let at = |x: i32, y: i32| {
            let i = ((y * self.w + x) * 3) as usize;
            [self.d[i], self.d[i + 1], self.d[i + 2]]
        };
        let a = at(x0, y0);
        let b = at(x1, y0);
        let c = at(x0, y1);
        let e = at(x1, y1);
        let mut out = [0.0; 3];
        for k in 0..3 {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bot = c[k] + (e[k] - c[k]) * tx;
            out[k] = top + (bot - top) * ty;
        }
        out
    }
}

fn lay(src: &Pixels, layer: &Light, factor: f64) -> Pixels {
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let c = layer.sample((x as f64 + 0.5) / factor - 0.5, (y as f64 + 0.5) / factor - 0.5);
            let m = c[0].max(c[1]).max(c[2]);
            if m <= 0.002 {
                continue;
            }
            let inv = 1.0 / m;
            let top = [c[0] * inv, c[1] * inv, c[2] * inv];
            let o = x as usize * 4;
            let base = [row[o] as f32 / 255.0, row[o + 1] as f32 / 255.0, row[o + 2] as f32 / 255.0];
            let mixed = blend_rgb(6, base, top);
            let alpha = m.min(1.0);
            for k in 0..3 {
                row[o + k] = ((base[k] * (1.0 - alpha) + mixed[k] * alpha) * 255.0).round() as u8;
            }
        }
    });
    out
}

fn layer_size(src: &Pixels, max_long: u32) -> (Light, f64) {
    let long = src.width.max(src.height);
    let factor = if long > max_long { long as f64 / max_long as f64 } else { 1.0 };
    let w = ((src.width as f64 / factor).round() as i32).max(2);
    let h = ((src.height as f64 / factor).round() as i32).max(2);
    (Light::new(w, h), factor)
}

fn hsv(h: f64, s: f64, v: f64) -> [f32; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i as i32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r as f32, g as f32, b as f32]
}

fn draw_disk(layer: &mut Light, cx: f64, cy: f64, r: f64, soft: f64, color: [f32; 3], alpha: f64) {
    let x0 = (cx - r - 2.0).floor() as i32;
    let x1 = (cx + r + 2.0).ceil() as i32;
    let y0 = (cy - r - 2.0).floor() as i32;
    let y1 = (cy + r + 2.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = (x as f64 - cx).hypot(y as f64 - cy) / r.max(1.0);
            let edge = ((1.0 - d) / soft.max(0.05)).clamp(0.0, 1.0);
            if edge > 0.0 {
                layer.add(x, y, color, (edge * alpha) as f32);
            }
        }
    }
}

pub fn bokeh(src: &Pixels, amount: f64, size: f64, variation: f64, shape: f64, softness: f64, brightness: f64, distribution: f64, rim: f64, colors: f64, tint: f64, seed: f64) -> Pixels {
    let (mut layer, factor) = layer_size(src, 1600);
    let short = layer.w.min(layer.h) as f64;
    let count = 6 + (amount * 220.0).round() as i32;
    let base_r = short * (0.012 + 0.07 * size);
    let shape = shape.round().clamp(0.0, 5.0) as i32;
    let soft = 0.08 + 0.55 * softness;
    let spread = distribution.round().clamp(0.0, 4.0) as i32;
    let mut rng = Rng::new(seed.round() as u32 + 31);
    let tint = unpack(tint);
    let tint_f = [(tint[0] / 255.0) as f32, (tint[1] / 255.0) as f32, (tint[2] / 255.0) as f32];
    for _ in 0..count {
        let mut fx = rng.unit();
        let mut fy = rng.unit();
        match spread {
            1 => {
                let a = rng.range(0.0, std::f64::consts::TAU);
                let rr = 0.38 + 0.62 * rng.unit().sqrt();
                fx = (0.5 + 0.55 * rr * a.cos()).clamp(0.0, 1.0);
                fy = (0.5 + 0.55 * rr * a.sin()).clamp(0.0, 1.0);
            }
            2 => {
                fx = (0.5 + 0.22 * rng.gauss()).clamp(0.0, 1.0);
                fy = (0.5 + 0.22 * rng.gauss()).clamp(0.0, 1.0);
            }
            3 => fy = 1.0 - fy * fy,
            4 => fy *= fy,
            _ => {}
        }
        let size_k = 1.0 + variation * (rng.unit().powf(2.2) * 2.4 - 0.45);
        let r = (base_r * size_k).max(2.0);
        let alpha = (0.25 + 0.75 * rng.unit()) * (0.35 + 0.65 * brightness) * (0.6 + 0.4 * (base_r / r));
        let color = if colors.round() as i32 == 1 {
            tint_f
        } else if colors.round() as i32 == 2 {
            hsv(rng.range(0.0, 360.0), 0.55, 1.0)
        } else {
            let px = (fx * (src.width - 1) as f64) as u32;
            let py = (fy * (src.height - 1) as f64) as u32;
            let p = src.pixel(px.min(src.width - 1), py.min(src.height - 1));
            [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
        };
        let cx = fx * (layer.w - 1) as f64;
        let cy = fy * (layer.h - 1) as f64;
        draw_disk(&mut layer, cx, cy, r, soft, color, alpha * 0.55);
        if shape == 5 || rim > 0.0 {
            draw_disk(&mut layer, cx, cy, r * 1.02, 0.12, color, alpha * rim * 0.35);
        }
        let _ = shape;
    }
    lay(src, &layer, factor)
}

pub fn flare(src: &Pixels, px: f64, py: f64, bright: f64, size: f64, rays: f64, ray_len: f64, ghosts: f64, halo: f64, color: f64, rainbow: f64, turn: f64) -> Pixels {
    let (mut layer, factor) = layer_size(src, 1400);
    let w = layer.w as f64;
    let h = layer.h as f64;
    let short = w.min(h);
    let sx = px * (w - 1.0);
    let sy = py * (h - 1.0);
    let r0 = short * (0.06 + 0.22 * size);
    let bright = bright * 1.6;
    let style = rays.round().clamp(0.0, 3.0) as i32;
    let ray_length = short * (0.15 + 0.85 * ray_len);
    let tint = unpack(color);
    let tint_f = [(tint[0] / 255.0) as f32, (tint[1] / 255.0) as f32, (tint[2] / 255.0) as f32];
    let mut angles = match style {
        1 => vec![0.0, std::f64::consts::FRAC_PI_2],
        2 => vec![0.0, std::f64::consts::PI / 6.0, std::f64::consts::PI / 3.0, std::f64::consts::FRAC_PI_2, 2.0 * std::f64::consts::PI / 3.0, 5.0 * std::f64::consts::PI / 6.0],
        3 => vec![0.0],
        _ => vec![],
    };
    let turn = turn.to_radians();
    for a in &mut angles {
        *a += turn;
    }
    for y in 0..layer.h {
        for x in 0..layer.w {
            let dx = x as f64 - sx;
            let dy = y as f64 - sy;
            let d = dx.hypot(dy);
            let white = 1.25 * (-(d * d) / (0.16 * r0 * r0)).exp() + 0.55 / (1.0 + (d * d) / (r0 * r0 * 0.9)) + 0.18 / (1.0 + d / (r0 * 2.2));
            let mut extra = 0.0;
            for a in &angles {
                let (ca, sa) = (a.cos(), a.sin());
                let perp = (-sa * dx + ca * dy).abs();
                let along = (ca * dx + sa * dy).abs();
                let thin = if style == 3 { short * 0.006 } else { short * 0.0035 };
                let len = if style == 3 { ray_length * 1.6 } else { ray_length };
                extra += 0.8 * (-perp / thin).exp() * (-along / (len * 0.55)).exp();
            }
            let mut c = [((white + extra) * tint_f[0] as f64) as f32, ((white + extra) * tint_f[1] as f64) as f32, ((white + extra) * tint_f[2] as f64) as f32];
            if style == 3 {
                c[2] += (extra * 0.35) as f32;
                c[0] *= 0.92;
            }
            if halo > 0.0 {
                let ring_r = r0 * 2.1;
                let t = (d - ring_r) / (r0 * 0.14);
                let ring = (-t * t).exp() * 0.55 * halo;
                let hue = hsv(220.0 + t.clamp(-2.0, 2.0) * 60.0, 0.9, 1.0);
                for k in 0..3 {
                    c[k] += (ring * (tint_f[k] as f64 * (1.0 - rainbow) + hue[k] as f64 * rainbow)) as f32;
                }
            }
            layer.add(x, y, c, bright as f32);
        }
    }
    if ghosts > 0.0 {
        let mut rng = Rng::new(77);
        let along = [-0.55, -0.25, 0.35, 0.62, 1.35, 1.9];
        for (i, s) in along.iter().enumerate() {
            let gx = w * 0.5 + (sx - w * 0.5) * s;
            let gy = h * 0.5 + (sy - h * 0.5) * s;
            let col = hsv(rng.range(10.0, 330.0), 0.25 + 0.55 * rainbow, 1.0);
            let mut mixed = [0.0; 3];
            for k in 0..3 {
                mixed[k] = col[k] * 0.7 + tint_f[k] * 0.3;
            }
            draw_disk(&mut layer, gx, gy, r0 * rng.range(0.25, 0.8), 0.5, mixed, 0.5 * ghosts * rng.range(0.35, 1.0) * bright);
            let _ = i;
        }
    }
    lay(src, &layer, factor)
}

pub fn leak(src: &Pixels, style: f64, origin: f64, size: f64, strength: f64, streaks: f64, both: bool, seed: f64) -> Pixels {
    let (mut layer, factor) = layer_size(src, 1000);
    let w = layer.w as f64;
    let h = layer.h as f64;
    let diag = w.hypot(h);
    let style = style.round().clamp(0.0, 5.0) as usize;
    let angle = origin.to_radians();
    let size = 0.25 + 0.75 * size;
    let palettes = [
        [[255.0, 215.0, 120.0], [255.0, 120.0, 40.0], [220.0, 30.0, 40.0]],
        [[255.0, 210.0, 235.0], [255.0, 90.0, 170.0], [150.0, 40.0, 200.0]],
        [[255.0, 245.0, 190.0], [255.0, 190.0, 60.0], [230.0, 110.0, 20.0]],
        [[190.0, 220.0, 255.0], [90.0, 80.0, 255.0], [170.0, 40.0, 220.0]],
        [[220.0, 255.0, 230.0], [60.0, 230.0, 160.0], [20.0, 140.0, 200.0]],
        [[255.0, 255.0, 180.0], [255.0, 80.0, 120.0], [60.0, 120.0, 255.0]],
    ];
    let mut blobs = Vec::new();
    let mut add = |a: f64, salt: u32| {
        let mut rng = Rng::new(seed.round() as u32 * 131 + salt);
        let dirx = a.cos();
        let diry = a.sin();
        let ex = w * 0.5 + dirx * w * 0.5;
        let ey = h * 0.5 + diry * h * 0.5;
        for i in 0..4 {
            let slide = rng.range(-0.5, 0.5) * diag * 0.45;
            blobs.push((
                ex - dirx * diag * 0.04 * i as f64 * size + (-diry) * slide,
                ey - diry * diag * 0.04 * i as f64 * size + dirx * slide,
                diag * size * rng.range(0.16, 0.34),
                diag * size * rng.range(0.1, 0.22),
                a + rng.range(-0.8, 0.8),
                rng.range(0.6, 1.0) * if i == 0 { 1.0 } else { 0.75 },
                if style == 5 { i % 3 } else if i == 0 { 0 } else { 1 },
            ));
        }
    };
    add(angle, 1);
    if both {
        add(angle + std::f64::consts::PI, 2);
    }
    for y in 0..layer.h {
        for x in 0..layer.w {
            let mut rgb = [0.0; 3];
            for b in &blobs {
                let dx = x as f64 - b.0;
                let dy = y as f64 - b.1;
                let (ca, sa) = (b.4.cos(), b.4.sin());
                let u = (dx * ca + dy * sa) / b.2;
                let t = (-dx * sa + dy * ca) / b.3;
                let q = u * u + t * t;
                if q > 9.0 {
                    continue;
                }
                let fall = (-q * 1.1).exp() * b.5;
                let mix = (q.sqrt() * 0.8).clamp(0.0, 1.999);
                let i0 = mix.floor() as usize;
                let f = mix - i0 as f64;
                let turn = if style == 5 { b.6 } else { 0 };
                let c0 = palettes[style][(i0 + turn) % 3];
                let c1 = palettes[style][((i0 + 1).min(2) + turn) % 3];
                for k in 0..3 {
                    rgb[k] += fall * lerp(c0[k], c1[k], f);
                }
            }
            if rgb[0] + rgb[1] + rgb[2] <= 0.0 {
                continue;
            }
            let band = 1.0 - streaks * 0.65 * (0.5 + 0.5 * ((x as f64 * (angle + 1.57).cos() + y as f64 * (angle + 1.57).sin()) * 0.045 + value_noise(x as f64 * 0.02, y as f64 * 0.02, seed.round() as u32) * 6.0).sin());
            let blotch = 0.65 + 0.7 * value_noise(x as f64 * 0.012 + 3.0, y as f64 * 0.012, seed.round() as u32 + 5);
            let k = strength * band * blotch / 255.0;
            layer.add(x, y, [(rgb[0] * k) as f32, (rgb[1] * k) as f32, (rgb[2] * k) as f32], 1.0);
        }
    }
    lay(src, &layer, factor)
}

pub fn beams(src: &Pixels, ox: f64, oy: f64, bright: f64, dir: f64, spread: f64, count: f64, length: f64, soft: f64, color: f64, variation: f64, seed: f64) -> Pixels {
    let (mut layer, factor) = layer_size(src, 1200);
    let w = layer.w as f64;
    let h = layer.h as f64;
    let diag = w.hypot(h);
    let sx = ox * (w - 1.0);
    let sy = oy * (h - 1.0);
    let dir = dir.to_radians();
    let spread = spread.to_radians();
    let count = count.round().clamp(1.0, 30.0) as i32;
    let length = diag * (0.15 + 0.95 * length);
    let soft = 0.15 + 0.85 * soft;
    let tint = unpack(color);
    let mut rng = Rng::new(seed.round() as u32 + 5);
    let mut bands = Vec::new();
    for i in 0..count {
        let c = (if count == 1 { 0.0 } else { i as f64 / (count - 1) as f64 - 0.5 }) * spread * 0.9 + (rng.unit() - 0.5) * variation * spread * 0.25;
        let wd = spread / (count as f64 * 1.0).max(2.5) * (0.35 + soft * 0.9) * (1.0 - variation * 0.5 + variation * rng.unit());
        bands.push((c, wd.max(0.004), rng.range(0.45, 1.0) * (1.0 - variation * 0.5 * rng.unit())));
    }
    for y in 0..layer.h {
        for x in 0..layer.w {
            let dx = x as f64 - sx;
            let dy = y as f64 - sy;
            let d = dx.hypot(dy);
            let mut a = dy.atan2(dx) - dir;
            a = (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let envelope = 1.0 - smooth01((a.abs() - spread * 0.5 * 0.7) / (spread * 0.5 * 0.3).max(1e-3));
            if envelope <= 0.0 {
                continue;
            }
            let mut sum = 0.0;
            for b in &bands {
                let t = (a - b.0) / b.1;
                sum += b.2 * (-t * t).exp();
            }
            let radial = (-d / length).exp() * (1.0 - (-d / (diag * 0.02 + 1.0)).exp());
            let k = (sum * 0.9 + 0.12) * envelope * radial * bright * 1.5;
            layer.add(x, y, [(tint[0] / 255.0) as f32, (tint[1] / 255.0) as f32, (tint[2] / 255.0) as f32], k as f32);
        }
    }
    lay(src, &layer, factor)
}

pub fn dust(src: &Pixels, amount: f64, size: f64, bright: f64, color: f64, variation: f64, blur: f64, seed: f64) -> Pixels {
    let (mut layer, factor) = layer_size(src, 2000);
    let short = layer.w.min(layer.h) as f64;
    let count = 20 + (amount * 2000.0).round() as i32;
    let base = short * (0.0015 + 0.006 * size);
    let tint = unpack(color);
    let mut rng = Rng::new(seed.round() as u32 + 91);
    for _ in 0..count {
        let fx = rng.unit();
        let fy = rng.unit();
        let defocused = rng.unit() < blur * 0.6;
        let size_k = 1.0 + variation * (rng.unit().powi(3) * 3.0 - 0.3);
        let r = (base * size_k * if defocused { 2.6 + rng.unit() * 3.0 } else { 1.0 }).max(1.2);
        let alpha = (if defocused { 0.18 } else { 0.55 }) * (0.3 + 0.7 * rng.unit()) * (0.3 + 0.9 * bright);
        let warm = rng.range(-0.08, 0.08);
        let col = [((tint[0] / 255.0) + warm).min(1.0) as f32, (tint[1] / 255.0) as f32, ((tint[2] / 255.0) - warm).max(0.0) as f32];
        let px = fx * (layer.w - 1) as f64;
        let py = fy * (layer.h - 1) as f64;
        draw_disk(&mut layer, px, py, r, if defocused { 0.7 } else { 0.45 }, col, alpha);
        if !defocused && rng.unit() < 0.18 {
            draw_disk(&mut layer, px, py, r * 4.5, 0.95, col, alpha * 0.18);
        }
    }
    lay(src, &layer, factor)
}

pub fn sparkles(src: &Pixels, count: f64, size: f64, points: f64, bright: f64, color: f64, turn: f64, placement: f64, seed: f64) -> Pixels {
    let (mut layer, factor) = layer_size(src, 1800);
    let short = layer.w.min(layer.h) as f64;
    let count = count.round().clamp(1.0, 100.0) as i32;
    let base = short * (0.02 + 0.12 * size);
    let points = if points < 0.5 { 4 } else if points < 1.5 { 6 } else { 8 };
    let turn = turn.to_radians();
    let on_lights = placement >= 0.5;
    let tint = unpack(color);
    let tint_f = [(tint[0] / 255.0) as f32, (tint[1] / 255.0) as f32, (tint[2] / 255.0) as f32];
    let mut rng = Rng::new(seed.round() as u32 + 11);
    let mut spots = Vec::new();
    if on_lights {
        let small = src.resized_max(96);
        let mut cells = Vec::new();
        for y in 1..small.height.saturating_sub(1) {
            for x in 1..small.width.saturating_sub(1) {
                let p = small.pixel(x, y);
                let l = luma(p[0] as f64, p[1] as f64, p[2] as f64);
                let mut peak = true;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let q = small.pixel((x as i32 + dx) as u32, (y as i32 + dy) as u32);
                        if luma(q[0] as f64, q[1] as f64, q[2] as f64) > l {
                            peak = false;
                        }
                    }
                }
                if peak && l > 150.0 {
                    cells.push((l, (x as f64 + 0.5) / small.width as f64, (y as f64 + 0.5) / small.height as f64));
                }
            }
        }
        cells.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        spots = cells.into_iter().map(|c| (c.1, c.2)).collect();
    }
    for i in 0..count {
        let (fx, fy) = if on_lights && (i as usize) < spots.len() {
            spots[i as usize]
        } else {
            (rng.unit(), rng.unit())
        };
        let size = base * rng.range(0.45, 1.0) * if on_lights && (i as usize) < spots.len() { 1.0 - 0.5 * i as f64 / count.max(1) as f64 } else { 1.0 };
        let px = fx * (layer.w - 1) as f64;
        let py = fy * (layer.h - 1) as f64;
        let strength = bright * rng.range(0.7, 1.0) * 1.35;
        let rot = turn + rng.range(-0.08, 0.08);
        let x0 = (px - size * 2.0).floor().max(0.0) as i32;
        let x1 = (px + size * 2.0).ceil().min((layer.w - 1) as f64) as i32;
        let y0 = (py - size * 2.0).floor().max(0.0) as i32;
        let y1 = (py + size * 2.0).ceil().min((layer.h - 1) as f64) as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f64 - px;
                let dy = y as f64 - py;
                let d = dx.hypot(dy);
                let mut k = 1.1 * (-(d * d) / (0.025 * size * size)).exp() + 0.25 * (-d / (size * 0.18)).exp();
                for j in 0..points {
                    let a = rot + std::f64::consts::PI * j as f64 / points as f64;
                    let perp = (-a.sin() * dx + a.cos() * dy).abs();
                    let along = (a.cos() * dx + a.sin() * dy).abs();
                    let longer = if j % 2 == 0 || points == 4 { 1.0 } else { 0.62 };
                    k += 1.3 * (-perp / (size * 0.03)).exp() * (-along / (size * 0.6 * longer)).exp();
                }
                if k > 0.002 {
                    layer.add(x, y, tint_f, (k * strength) as f32);
                }
            }
        }
    }
    lay(src, &layer, factor)
}

pub fn glow(src: &Pixels, threshold: f64, radius: f64, amount: f64, color: f64, cx: f64, cy: f64) -> Pixels {
    let long = src.width.max(src.height) as f64;
    let sigma = (long * (0.004 + radius * 0.05)).max(2.0);
    let mut hi = src.clone();
    for px in hi.rgba.chunks_exact_mut(4) {
        let l = luma(px[0] as f64, px[1] as f64, px[2] as f64) / 255.0;
        let k = ((l - threshold) / (1.0 - threshold).max(0.02)).clamp(0.0, 1.0);
        for c in 0..3 {
            px[c] = (px[c] as f64 * k).round() as u8;
        }
    }
    let tight = box_blur(&hi, sigma.round() as i32);
    let wide = box_blur(&tight, (sigma * 2.2).round() as i32);
    let tint = unpack(color);
    let dx = (cx / 100.0) * src.width as f64 * 0.35;
    let dy = (cy / 100.0) * src.height as f64 * 0.35;
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let a = sample(&tight, x as f64 - dx, y as f64 - dy);
            let b = sample(&wide, x as f64 - dx, y as f64 - dy);
            let o = x as usize * 4;
            for c in 0..3 {
                let lift = (a[c] as f64 * 0.65 + b[c] as f64 * 0.7) / 255.0 * amount * 2.2 * (tint[c] / 255.0);
                row[o + c] = (row[o + c] as f64 + lift * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

fn mirror_h(src: &Pixels) -> Pixels {
    let mut out = src.clone();
    for y in 0..src.height {
        for x in 0..src.width {
            let p = src.pixel(src.width - 1 - x, y);
            let i = ((y * src.width + x) * 4) as usize;
            out.rgba[i..i + 4].copy_from_slice(&p);
        }
    }
    out
}

fn mirror_v(src: &Pixels) -> Pixels {
    let mut out = src.clone();
    for y in 0..src.height {
        for x in 0..src.width {
            let p = src.pixel(x, src.height - 1 - y);
            let i = ((y * src.width + x) * 4) as usize;
            out.rgba[i..i + 4].copy_from_slice(&p);
        }
    }
    out
}

fn keystone(src: &Pixels, kappa: f64, vertical: bool, flip: bool, crop: bool, background: Option<[u8; 3]>) -> Pixels {
    if kappa <= 1e-9 {
        return src.clone();
    }
    let mut image = src.clone();
    if flip {
        image = if vertical { mirror_v(&image) } else { mirror_h(&image) };
    }
    if !vertical {
        image = image.rotate90_cw();
    }
    let w = image.width as f64;
    let h = image.height as f64;
    let out_h = (h / (1.0 + kappa)).round().max(2.0) as u32;
    let out_w = if crop { (w / (1.0 + kappa)).round().max(2.0) as u32 } else { image.width };
    let mut out = Pixels::blank(out_w, out_h);
    out.par_rows(|y, row| {
        let yo = y as f64 + 0.5;
        let ys = yo / (1.0 - kappa * yo / h);
        let stretch = 1.0 + kappa * ys / h;
        for x in 0..out_w {
            let xo = (x as f64 + 0.5) - out_w as f64 * 0.5;
            let xs = w * 0.5 + xo * stretch;
            let inside = xs.min(w - xs);
            let cov = (inside + 0.5).clamp(0.0, 1.0);
            let mut c = [0.0; 4];
            if cov > 0.0 {
                let p = sample(&image, xs - 0.5, ys - 0.5);
                for k in 0..4 {
                    c[k] = p[k] as f64 * cov;
                }
            }
            let o = x as usize * 4;
            if let Some(bg) = background {
                let a = c[3] / 255.0;
                row[o] = (c[0] + bg[0] as f64 * (1.0 - a)).round() as u8;
                row[o + 1] = (c[1] + bg[1] as f64 * (1.0 - a)).round() as u8;
                row[o + 2] = (c[2] + bg[2] as f64 * (1.0 - a)).round() as u8;
                row[o + 3] = 255;
            } else {
                for k in 0..4 {
                    row[o + k] = c[k].round() as u8;
                }
            }
        }
    });
    if !vertical {
        out = out.rotate90_ccw();
    }
    if flip {
        out = if vertical { mirror_v(&out) } else { mirror_h(&out) };
    }
    out
}

pub fn perspective(src: &Pixels, vertical: f64, horizontal: f64, crop: bool, solid: bool, bg: f64) -> Pixels {
    let kappa = |slider: f64| 0.416 * slider.abs() / 50.0;
    let color = unpack(bg);
    let background = solid.then_some([color[0] as u8, color[1] as u8, color[2] as u8]);
    let image = keystone(src, kappa(vertical), true, vertical < 0.0, crop, background);
    keystone(&image, kappa(horizontal), false, horizontal < 0.0, crop, background)
}
