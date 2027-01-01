use crate::pixels::Pixels;
use rayon::prelude::*;

const PATCH_R: i32 = 2;
const SEARCH_R: i32 = 3;
const MARGIN: i32 = PATCH_R + SEARCH_R;
const PATCH_SIDE: i32 = 2 * PATCH_R + 1;
const BAND: usize = 24;
const FLAT_BIAS: f32 = 1.12;

pub fn denoise_color(src: &Pixels, luma: f64, chroma: f64) -> Pixels {
    let luma = luma.clamp(0.0, 100.0);
    let chroma = chroma.clamp(0.0, 100.0);
    if src.width < 2 || src.height < 2 || (luma <= 0.0 && chroma <= 0.0) {
        return src.clone();
    }
    let sigma = estimate_noise(src);
    let h_y = 0.06 + 1.2 * luma as f32 / 100.0;
    let h_c = 0.06 + 2.4 * chroma as f32 / 100.0;
    let inv_hy2 = 1.0 / (h_y * h_y);
    let inv_hc2 = 1.0 / (h_c * h_c);
    let mut out = src.clone();
    let h = src.height as usize;
    let bands: Vec<(usize, usize)> = (0..h).step_by(BAND).map(|y0| (y0, (y0 + BAND).min(h))).collect();
    let parts: Vec<Vec<u8>> = bands
        .par_iter()
        .map(|&(y0, y1)| nlm_band(src, y0, y1, sigma, inv_hy2, inv_hc2))
        .collect();
    let stride = src.width as usize * 4;
    for (i, part) in parts.into_iter().enumerate() {
        let y0 = i * BAND;
        out.rgba[y0 * stride..y0 * stride + part.len()].copy_from_slice(&part);
    }
    out
}

fn to_ycocg(px: &[u8]) -> [f32; 3] {
    let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
    [(r + 2.0 * g + b) * 0.25, (r - b) * 0.5, (2.0 * g - r - b) * 0.25]
}

fn from_ycocg(y: f32, co: f32, cg: f32) -> [u8; 3] {
    [to_byte(y - cg + co), to_byte(y + cg), to_byte(y - cg - co)]
}

fn to_byte(v: f32) -> u8 {
    if v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        (v + 0.5) as u8
    }
}

fn exp_neg(t: f32) -> f32 {
    let mut u = (1.0 - t / 32.0).max(0.0);
    u *= u;
    u *= u;
    u *= u;
    u *= u;
    u *= u;
    u
}

fn estimate_noise(src: &Pixels) -> [f32; 3] {
    const BINS: usize = 1024;
    let h = src.height as i32;
    let mut hist = vec![0u32; 3 * BINS];
    let mut blocks: [Vec<f32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut by = 0;
    while by + 8 <= h {
        let mut bx = 0;
        while bx + 8 <= src.width as i32 {
            let mut sv = [0.0f64; 3];
            let mut sxv = [0.0f64; 3];
            let mut syv = [0.0f64; 3];
            let mut sv2 = [0.0f64; 3];
            for j in 0..8 {
                for i in 0..8 {
                    let p = src.pixel((bx + i) as u32, (by + j) as u32);
                    let v = to_ycocg(&p);
                    let xc = i as f64 - 3.5;
                    let yc = j as f64 - 3.5;
                    for p in 0..3 {
                        sv[p] += v[p] as f64;
                        sxv[p] += xc * v[p] as f64;
                        syv[p] += yc * v[p] as f64;
                        sv2[p] += (v[p] as f64) * (v[p] as f64);
                    }
                }
            }
            for p in 0..3 {
                let rss = sv2[p] - sv[p] * sv[p] / 64.0 - sxv[p] * sxv[p] / 336.0 - syv[p] * syv[p] / 336.0;
                blocks[p].push((rss.max(0.0) / 61.0) as f32);
            }
            bx += 8;
        }
        by += 8;
    }
    let mut y = 1;
    while y < h - 1 {
        if y % 3 == 1 {
            for x in 1..src.width as i32 - 1 {
                let sample = |xx: i32, yy: i32| to_ycocg(&src.pixel(xx as u32, yy as u32));
                let a = [sample(x - 1, y - 1), sample(x, y - 1), sample(x + 1, y - 1)];
                let b = [sample(x - 1, y), sample(x, y), sample(x + 1, y)];
                let c = [sample(x - 1, y + 1), sample(x, y + 1), sample(x + 1, y + 1)];
                for p in 0..3 {
                    let l = a[0][p] + a[2][p] + c[0][p] + c[2][p] - 2.0 * (a[1][p] + c[1][p] + b[0][p] + b[2][p]) + 4.0 * b[1][p];
                    let bin = ((l.abs() * 4.0) as usize).min(BINS - 1);
                    hist[p * BINS + bin] += 1;
                }
            }
        }
        y += 1;
    }
    let mut sigma = [1.0f32; 3];
    for p in 0..3 {
        let count: u32 = hist[p * BINS..(p + 1) * BINS].iter().sum();
        if count == 0 {
            continue;
        }
        let mut seen = 0u32;
        let mut bin = 0;
        while bin < BINS {
            seen += hist[p * BINS + bin];
            if seen * 2 >= count {
                break;
            }
            bin += 1;
        }
        let median = (bin as f32 + 0.5) * 0.25;
        let mut estimate = median / (0.6745 * 6.0);
        if blocks[p].len() >= 20 {
            let tenth = blocks[p].len() / 10;
            blocks[p].select_nth_unstable_by(tenth, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            estimate = estimate.max(blocks[p][tenth].sqrt() * FLAT_BIAS);
        }
        sigma[p] = estimate.clamp(0.5, 50.0);
    }
    sigma
}

fn nlm_band(src: &Pixels, y0: usize, y1: usize, sigma: [f32; 3], inv_hy2: f32, inv_hc2: f32) -> Vec<u8> {
    let w = src.width as i32;
    let h = src.height as i32;
    let bh = (y1 - y0) as i32;
    let pw = w + 2 * MARGIN;
    let ph = bh + 2 * MARGIN;
    let inv = [1.0 / sigma[0], 1.0 / sigma[1], 1.0 / sigma[2]];
    let mut ny = vec![0.0f32; (pw * ph) as usize];
    let mut nco = vec![0.0f32; (pw * ph) as usize];
    let mut ncg = vec![0.0f32; (pw * ph) as usize];
    for j in 0..ph {
        let sy = (y0 as i32 - MARGIN + j).clamp(0, h - 1) as u32;
        for i in 0..pw {
            let sx = (i - MARGIN).clamp(0, w - 1) as u32;
            let v = to_ycocg(&src.pixel(sx, sy));
            let k = (j * pw + i) as usize;
            ny[k] = v[0] * inv[0];
            nco[k] = v[1] * inv[1];
            ncg[k] = v[2] * inv[2];
        }
    }
    let n = (w * bh) as usize;
    let mut acc_y = vec![0.0f32; n];
    let mut acc_co = vec![0.0f32; n];
    let mut acc_cg = vec![0.0f32; n];
    let mut sum_y = vec![1.0f32; n];
    let mut sum_c = vec![1.0f32; n];
    for y in 0..bh {
        for x in 0..w {
            let k = ((y + MARGIN) * pw + (x + MARGIN)) as usize;
            let o = (y * w + x) as usize;
            acc_y[o] = ny[k];
            acc_co[o] = nco[k];
            acc_cg[o] = ncg[k];
        }
    }
    let ew = w + 2 * PATCH_R;
    let eh = bh + 2 * PATCH_R;
    let mut diff = vec![0.0f32; (ew * eh) as usize];
    let mut boxed = vec![0.0f32; (eh * w) as usize];
    let per_value = 1.0 / (3 * PATCH_SIDE * PATCH_SIDE) as f32;
    for dy in -SEARCH_R..=SEARCH_R {
        for dx in -SEARCH_R..=SEARCH_R {
            if dx == 0 && dy == 0 {
                continue;
            }
            let shift = dy * pw + dx;
            for v in 0..eh {
                let base = (v + SEARCH_R) * pw + SEARCH_R;
                for u in 0..ew {
                    let i0 = (base + u) as usize;
                    let i1 = (base + u + shift) as usize;
                    let a = ny[i0] - ny[i1];
                    let b = nco[i0] - nco[i1];
                    let c = ncg[i0] - ncg[i1];
                    diff[(v * ew + u) as usize] = a * a + b * b + c * c;
                }
            }
            for v in 0..eh {
                for x in 0..w {
                    let e = (v * ew + x) as usize;
                    boxed[(v * w + x) as usize] = diff[e] + diff[e + 1] + diff[e + 2] + diff[e + 3] + diff[e + 4];
                }
            }
            for y in 0..bh {
                for x in 0..w {
                    let mut sum = 0.0;
                    for k in 0..5 {
                        sum += boxed[((y + k) * w + x) as usize];
                    }
                    let excess = (sum * per_value - 2.0).max(0.0);
                    let wy = exp_neg(excess * inv_hy2);
                    let wc = exp_neg(excess * inv_hc2);
                    let src_i = ((y + MARGIN + dy) * pw + (x + MARGIN + dx)) as usize;
                    let o = (y * w + x) as usize;
                    sum_y[o] += wy;
                    acc_y[o] += wy * ny[src_i];
                    sum_c[o] += wc;
                    acc_co[o] += wc * nco[src_i];
                    acc_cg[o] += wc * ncg[src_i];
                }
            }
        }
    }
    let mut out = vec![0u8; n * 4];
    for y in 0..bh {
        for x in 0..w {
            let o = (y * w + x) as usize;
            let rgb = from_ycocg(acc_y[o] / sum_y[o] * sigma[0], acc_co[o] / sum_c[o] * sigma[1], acc_cg[o] / sum_c[o] * sigma[2]);
            out[o * 4] = rgb[0];
            out[o * 4 + 1] = rgb[1];
            out[o * 4 + 2] = rgb[2];
            out[o * 4 + 3] = src.pixel(x as u32, (y0 as i32 + y) as u32)[3];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denoise_calms_speckle_and_keeps_a_flat_field() {
        let mut noisy = vec![0u8; 48 * 48 * 4];
        let mut flat = vec![0u8; 48 * 48 * 4];
        for (i, px) in noisy.chunks_exact_mut(4).enumerate() {
            let n = 120i32 + ((i * 17 + 3) % 21) as i32 - 10;
            px[0] = n as u8;
            px[1] = n as u8;
            px[2] = n as u8;
            px[3] = 255;
        }
        for px in flat.chunks_exact_mut(4) {
            px[0] = 120;
            px[1] = 120;
            px[2] = 120;
            px[3] = 255;
        }
        let noisy = Pixels::new(48, 48, noisy);
        let flat = Pixels::new(48, 48, flat);
        let cleaned = denoise_color(&noisy, 80.0, 80.0);
        let kept = denoise_color(&flat, 80.0, 80.0);
        let variance = |img: &Pixels| {
            let n = (img.width * img.height) as f64;
            let mean = img.rgba.chunks_exact(4).map(|p| p[0] as f64).sum::<f64>() / n;
            img.rgba.chunks_exact(4).map(|p| (p[0] as f64 - mean).powi(2)).sum::<f64>() / n
        };
        assert!(variance(&cleaned) < variance(&noisy) * 0.7);
        assert!(variance(&kept) < 1.0);
    }
}
