use crate::histogram::compute_histogram;
use crate::pixels::{luma, to_byte, Pixels};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoKind {
    Color,
    Levels,
    Contrast,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelsChannel {
    pub in_black: f64,
    pub gamma: f64,
    pub in_white: f64,
}

impl Default for LevelsChannel {
    fn default() -> Self {
        Self {
            in_black: 0.0,
            gamma: 1.0,
            in_white: 1.0,
        }
    }
}

impl LevelsChannel {
    fn identity(&self) -> bool {
        self.in_black == 0.0 && self.gamma == 1.0 && self.in_white == 1.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdjustOp {
    pub exposure: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub highlights: f64,
    pub shadows: f64,
    pub whites: f64,
    pub blacks: f64,
    pub gamma: f64,
    pub temperature: f64,
    pub tint: f64,
    pub saturation: f64,
    pub vibrance: f64,
    pub hue: f64,
    pub clarity: f64,
    pub sharpness: f64,
    pub vignette: f64,
    pub grain: f64,
    pub grain_type: i32,
    pub grain_mono: bool,
    pub negative: bool,
    pub levels: [LevelsChannel; 4],
    pub out_black: f64,
    pub out_white: f64,
    pub curves: [Vec<(f64, f64)>; 4],
}

impl Default for AdjustOp {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            gamma: 0.0,
            temperature: 0.0,
            tint: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            hue: 0.0,
            clarity: 0.0,
            sharpness: 0.0,
            vignette: 0.0,
            grain: 0.0,
            grain_type: 1,
            grain_mono: false,
            negative: false,
            levels: Default::default(),
            out_black: 0.0,
            out_white: 1.0,
            curves: Default::default(),
        }
    }
}

impl AdjustOp {
    pub fn is_identity(&self) -> bool {
        self.exposure == 0.0
            && self.brightness == 0.0
            && self.contrast == 0.0
            && self.highlights == 0.0
            && self.shadows == 0.0
            && self.whites == 0.0
            && self.blacks == 0.0
            && self.gamma == 0.0
            && self.temperature == 0.0
            && self.tint == 0.0
            && self.saturation == 0.0
            && self.vibrance == 0.0
            && self.hue == 0.0
            && self.clarity == 0.0
            && self.sharpness == 0.0
            && self.vignette == 0.0
            && self.grain == 0.0
            && !self.negative
            && self.out_black == 0.0
            && self.out_white == 1.0
            && self.levels.iter().all(LevelsChannel::identity)
            && self.curves.iter().all(|c| is_identity_curve(c))
    }
}

#[derive(Clone, Debug, Default)]
pub struct GradeExtras {
    pub gradient: bool,
    pub stops: [[f64; 3]; 3],
    pub shadow_offset: [f64; 3],
    pub highlight_offset: [f64; 3],
    pub vignette: f64,
    pub grain: f64,
    pub grain_type: i32,
    pub grain_mono: bool,
}

impl GradeExtras {
    pub fn is_active(&self) -> bool {
        self.gradient
            || self.vignette != 0.0
            || self.grain != 0.0
            || self.shadow_offset.iter().any(|v| *v != 0.0)
            || self.highlight_offset.iter().any(|v| *v != 0.0)
    }
}

fn is_identity_curve(pts: &[(f64, f64)]) -> bool {
    pts.len() < 2 || (pts.len() == 2 && pts[0] == (0.0, 0.0) && pts[1] == (1.0, 1.0))
}

fn apply_levels(v: f64, lv: &LevelsChannel) -> f64 {
    if lv.identity() {
        return v;
    }
    let range = (lv.in_white - lv.in_black).max(1e-4);
    let t = ((v - lv.in_black) / range).clamp(0.0, 1.0);
    t.powf(1.0 / lv.gamma.max(0.01))
}

pub fn sample_curve(pts: &[(f64, f64)], v: f64) -> f64 {
    if is_identity_curve(pts) {
        return v;
    }
    let mut pts = pts.to_vec();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    if v <= pts[0].0 {
        return pts[0].1;
    }
    if v >= pts[pts.len() - 1].0 {
        return pts[pts.len() - 1].1;
    }
    for w in pts.windows(2) {
        if v >= w[0].0 && v <= w[1].0 {
            let t = (v - w[0].0) / (w[1].0 - w[0].0).max(1e-9);
            return (w[0].1 + (w[1].1 - w[0].1) * t).clamp(0.0, 1.0);
        }
    }
    v
}

pub fn build_adjust_lut(op: &AdjustOp) -> [[u8; 256]; 3] {
    let wb = [
        (1.0 + 0.30 * op.temperature) * (1.0 - 0.10 * op.tint),
        1.0 + 0.25 * op.tint,
        (1.0 - 0.30 * op.temperature) * (1.0 - 0.10 * op.tint),
    ];
    let exposure_gain = (0.9 * op.exposure).exp2();
    let gamma_inverse = 1.0 / 3.0_f64.powf(op.gamma);
    let contrast = 1.0 + op.contrast;
    let mut lut = [[0u8; 256]; 3];
    for ch in 0..3 {
        for i in 0..256 {
            let mut v = i as f64 / 255.0;
            v = (v * wb[ch]).clamp(0.0, 1.0);
            v = (v * exposure_gain).clamp(0.0, 1.0);
            v = apply_levels(v, &op.levels[1 + ch]);
            v = apply_levels(v, &op.levels[0]);
            v = op.out_black + v * (op.out_white - op.out_black);
            v = v.clamp(0.0, 1.0).powf(gamma_inverse);
            v = (v + op.blacks * 0.20 * (1.0 - v).powi(3)).clamp(0.0, 1.0);
            v = (v + op.whites * 0.20 * v * v * v).clamp(0.0, 1.0);
            v = sample_curve(&op.curves[0], v);
            v = sample_curve(&op.curves[1 + ch], v);
            v = v + op.brightness;
            v = (v - 0.5) * contrast + 0.5;
            lut[ch][i] = to_byte(v);
        }
    }
    lut
}

fn mix_color(op: &AdjustOp, r: &mut f64, g: &mut f64, b: &mut f64) {
    if op.shadows != 0.0 || op.highlights != 0.0 {
        let l = luma(*r, *g, *b);
        let ts = (1.0 - 2.0 * l).clamp(0.0, 1.0);
        let th = (2.0 * l - 1.0).clamp(0.0, 1.0);
        let add = op.shadows * 0.40 * (ts * ts.sqrt()) + op.highlights * 0.40 * (th * th.sqrt());
        *r += add;
        *g += add;
        *b += add;
    }
    if op.saturation != 0.0 {
        let l = luma(*r, *g, *b);
        let f = 1.0 + op.saturation;
        *r = l + (*r - l) * f;
        *g = l + (*g - l) * f;
        *b = l + (*b - l) * f;
    }
    if op.vibrance != 0.0 {
        let chroma = ((*r).max(*g).max(*b) - (*r).min(*g).min(*b)).clamp(0.0, 1.0);
        let f = 1.0 + op.vibrance * (1.0 - chroma);
        let l = luma(*r, *g, *b);
        *r = l + (*r - l) * f;
        *g = l + (*g - l) * f;
        *b = l + (*b - l) * f;
    }
    if op.hue != 0.0 {
        let a = op.hue * std::f64::consts::PI;
        let c = a.cos();
        let s = a.sin();
        let m = [
            0.213 + c * 0.787 - s * 0.213,
            0.715 - c * 0.715 - s * 0.715,
            0.072 - c * 0.072 + s * 0.928,
            0.213 - c * 0.213 + s * 0.143,
            0.715 + c * 0.285 + s * 0.140,
            0.072 - c * 0.072 - s * 0.283,
            0.213 - c * 0.213 - s * 0.787,
            0.715 - c * 0.715 + s * 0.715,
            0.072 + c * 0.928 + s * 0.072,
        ];
        let nr = m[0] * *r + m[1] * *g + m[2] * *b;
        let ng = m[3] * *r + m[4] * *g + m[5] * *b;
        let nb = m[6] * *r + m[7] * *g + m[8] * *b;
        *r = nr;
        *g = ng;
        *b = nb;
    }
    *r = r.clamp(0.0, 1.0);
    *g = g.clamp(0.0, 1.0);
    *b = b.clamp(0.0, 1.0);
    if op.negative {
        *r = 1.0 - *r;
        *g = 1.0 - *g;
        *b = 1.0 - *b;
    }
}

fn noise_hash(x: i32, y: i32, channel: u32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(0x9E3779B1)
        .wrapping_add((y as u32).wrapping_mul(0x85EBCA77))
        .wrapping_add(channel.wrapping_mul(0xC2B2AE3D));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846CA68B);
    h ^= h >> 16;
    h
}

fn apply_noise(x: i32, y: i32, amount: f64, scale: f64, kind: i32, mono: bool, c: &mut [f64; 3]) {
    if kind == 2 {
        let share = amount * 0.12;
        for i in 0..3 {
            let u = ((noise_hash(x, y, if mono { 0 } else { i as u32 }) & 0xFFFF) as f64 + 0.5) / 65536.0;
            if u < share * 0.5 {
                c[i] = 0.0;
            } else if u < share {
                c[i] = 1.0;
            }
        }
        return;
    }
    let l = luma(c[0], c[1], c[2]);
    let sigma = amount * scale * (0.6 + 0.4 * (1.0 - (2.0 * l - 1.0) * (2.0 * l - 1.0)));
    if mono {
        let n = noise_sample(kind, noise_hash(x, y, 0)) * sigma;
        c[0] += n;
        c[1] += n;
        c[2] += n;
    } else {
        for i in 0..3 {
            c[i] += noise_sample(kind, noise_hash(x, y, i as u32)) * sigma;
        }
    }
}

fn noise_sample(kind: i32, h: u32) -> f64 {
    match kind {
        0 => {
            let u = (h & 0xFFFF) as f64 / 65535.0;
            (2.0 * u - 1.0) * 1.7320508075688772
        }
        3 => {
            let v = ((h & 0xFFFF) as f64 + 0.5) / 65536.0 - 0.5;
            let a = 1.0 - 2.0 * v.abs();
            (if v < 0.0 { 1.0 } else { -1.0 }) * a.ln() * 0.7071067811865476
        }
        _ => {
            let u1 = ((h & 0xFFFF) as f64 + 1.0) / 65536.0;
            let u2 = (h >> 16) as f64 / 65536.0;
            (-2.0 * u1.ln()).sqrt() * (6.283185307179586 * u2).cos()
        }
    }
}

fn vignette_mask(px: f64, py: f64, width: u32, height: u32) -> f64 {
    let cx = width as f64 * 0.5;
    let cy = height as f64 * 0.5;
    let max_dist = (cx * cx + cy * cy).sqrt().max(1.0);
    let d = (((px - cx).powi(2) + (py - cy).powi(2)).sqrt() / max_dist).clamp(0.0, 1.0);
    d * d * 0.85
}

fn apply_vignette(amount: f64, mask: f64, c: &mut [f64; 3]) {
    for v in c.iter_mut() {
        *v = if amount >= 0.0 {
            *v * (1.0 - amount * mask)
        } else {
            *v + (1.0 - *v) * (-amount) * mask
        };
    }
}

pub fn cas_channel(n: [f32; 9], strength: f32) -> f32 {
    let (a, b, c, d, e, f, g, h, i) = (n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7], n[8]);
    let mut mn = d.min(e).min(f).min(b.min(h));
    mn += mn.min(a).min(c).min(g.min(i));
    let mut mx = d.max(e).max(f).max(b.max(h));
    mx += mx.max(a).max(c).max(g.max(i));
    let mut amp = if mx > 0.0 {
        (mn.min(2.0 - mx) / mx).clamp(0.0, 1.0)
    } else {
        0.0
    };
    amp = amp.sqrt();
    let w = -amp / (8.0 + (5.0 - 8.0) * strength);
    let sharpened = (((b + d + f + h) * w + e) / (1.0 + 4.0 * w)).clamp(0.0, 1.0);
    e + strength * (sharpened - e)
}

pub fn apply_grade(source: &Pixels, tone: &AdjustOp, extras: &GradeExtras, amount: f64) -> Pixels {
    let amount = amount.clamp(0.0, 1.0);
    let mut stages = tone.clone();
    stages.clarity = 0.0;
    stages.sharpness = 0.0;
    stages.vignette = 0.0;
    stages.grain = 0.0;
    if amount <= 0.0 || (stages.is_identity() && !extras.is_active()) {
        return apply_detail(source, tone);
    }
    let lut = build_adjust_lut(&stages);
    let mut out = source.clone();
    let w = source.width;
    out.rgba.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w as usize {
            let i = x * 4;
            let mut r = lut[0][source.rgba[(y * w as usize + x) * 4] as usize] as f64 / 255.0;
            let mut g = lut[1][source.rgba[(y * w as usize + x) * 4 + 1] as usize] as f64 / 255.0;
            let mut b = lut[2][source.rgba[(y * w as usize + x) * 4 + 2] as usize] as f64 / 255.0;
            mix_color(&stages, &mut r, &mut g, &mut b);
            let mut c = [r, g, b];
            apply_extras(extras, x as i32, y as i32, w, source.height, &mut c);
            if amount < 1.0 {
                let sr = source.rgba[(y * w as usize + x) * 4] as f64 / 255.0;
                let sg = source.rgba[(y * w as usize + x) * 4 + 1] as f64 / 255.0;
                let sb = source.rgba[(y * w as usize + x) * 4 + 2] as f64 / 255.0;
                c[0] = sr + (c[0] - sr) * amount;
                c[1] = sg + (c[1] - sg) * amount;
                c[2] = sb + (c[2] - sb) * amount;
            }
            row[i] = to_byte(c[0]);
            row[i + 1] = to_byte(c[1]);
            row[i + 2] = to_byte(c[2]);
        }
    });
    apply_detail(&out, tone)
}

fn apply_extras(e: &GradeExtras, x: i32, y: i32, width: u32, height: u32, c: &mut [f64; 3]) {
    if e.gradient {
        let l = luma(c[0], c[1], c[2]);
        let (from, to, t) = if l < 0.5 {
            (e.stops[0], e.stops[1], l * 2.0)
        } else {
            (e.stops[1], e.stops[2], (l - 0.5) * 2.0)
        };
        for i in 0..3 {
            c[i] = from[i] + (to[i] - from[i]) * t;
        }
    }
    let l = luma(c[0], c[1], c[2]);
    let sw = (1.0 - l) * (1.0 - l);
    let hw = l * l;
    for i in 0..3 {
        c[i] = (c[i] + e.shadow_offset[i] * sw + e.highlight_offset[i] * hw).clamp(0.0, 1.0);
    }
    if e.vignette != 0.0 {
        apply_vignette(e.vignette, vignette_mask(x as f64 + 0.5, y as f64 + 0.5, width, height), c);
    }
    if e.grain > 0.0 {
        apply_noise(x, y, e.grain, 0.09, e.grain_type, e.grain_mono, c);
    }
}

pub fn apply_detail(adjusted: &Pixels, tone: &AdjustOp) -> Pixels {
    if tone.clarity == 0.0 && tone.sharpness == 0.0 && tone.vignette == 0.0 && tone.grain == 0.0 {
        return adjusted.clone();
    }
    let mut out = adjusted.clone();
    let w = adjusted.width;
    let h = adjusted.height;
    out.par_rows(|y, row| {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let o = x as usize * 4;
            if adjusted.rgba[i + 3] == 0 {
                continue;
            }
            let mut value = [
                adjusted.rgba[i] as f64 / 255.0,
                adjusted.rgba[i + 1] as f64 / 255.0,
                adjusted.rgba[i + 2] as f64 / 255.0,
            ];
            if tone.sharpness > 0.0 {
                for ch in 0..3 {
                    let mut n = [0f32; 9];
                    let mut k = 0;
                    for dy in [-1i32, 0, 1] {
                        for dx in [-1i32, 0, 1] {
                            let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as u32;
                            let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as u32;
                            n[k] = adjusted.pixel(xx, yy)[ch] as f32 / 255.0;
                            k += 1;
                        }
                    }
                    value[ch] = cas_channel(n, tone.sharpness as f32) as f64;
                }
            }
            if tone.vignette != 0.0 {
                apply_vignette(
                    tone.vignette,
                    vignette_mask(x as f64 + 0.5, y as f64 + 0.5, w, h),
                    &mut value,
                );
            }
            if tone.grain > 0.0 {
                apply_noise(
                    x as i32,
                    y as i32,
                    tone.grain,
                    0.20,
                    tone.grain_type,
                    tone.grain_mono,
                    &mut value,
                );
            }
            row[o] = to_byte(value[0]);
            row[o + 1] = to_byte(value[1]);
            row[o + 2] = to_byte(value[2]);
        }
    });
    out
}

pub fn apply_adjust(source: &Pixels, op: &AdjustOp) -> Pixels {
    apply_grade(source, op, &GradeExtras::default(), 1.0)
}

pub fn auto_adjusted(mut base: AdjustOp, image: &Pixels, kind: AutoKind) -> AdjustOp {
    for level in &mut base.levels {
        *level = LevelsChannel::default();
    }
    if image.width == 0 || image.height == 0 {
        return base;
    }
    let hist = compute_histogram(image);
    match kind {
        AutoKind::Contrast => {
            let (lo, hi) = trimmed_range(&hist.luma, 0.005);
            if hi - lo >= 8 {
                base.levels[0] = LevelsChannel {
                    in_black: lo as f64 / 255.0,
                    gamma: 1.0,
                    in_white: hi as f64 / 255.0,
                };
            }
        }
        AutoKind::Levels => {
            for (i, bins) in [&hist.r, &hist.g, &hist.b].into_iter().enumerate() {
                let (lo, hi) = trimmed_range(bins, 0.005);
                if hi - lo >= 8 {
                    base.levels[1 + i] = LevelsChannel {
                        in_black: lo as f64 / 255.0,
                        gamma: 1.0,
                        in_white: hi as f64 / 255.0,
                    };
                }
            }
        }
        AutoKind::Color => {
            let means = [mean_of(&hist.r), mean_of(&hist.g), mean_of(&hist.b)];
            let target = (means[0] + means[1] + means[2]) / 3.0;
            let mut gains = [0.0; 3];
            let mut smallest = 1e9_f64;
            for c in 0..3 {
                gains[c] = (target / means[c].max(0.02)).clamp(0.6, 1.6);
                smallest = smallest.min(gains[c]);
            }
            for c in 0..3 {
                base.levels[1 + c].in_white = 1.0 / (gains[c] / smallest).min(1.6);
            }
        }
    }
    base
}

fn trimmed_range(bins: &[u32; 256], clip: f64) -> (usize, usize) {
    let total: u32 = bins.iter().sum();
    if total == 0 {
        return (0, 255);
    }
    let cut = ((total as f64) * clip).ceil() as u32;
    let mut seen = 0;
    let mut lo = 0;
    for (i, count) in bins.iter().enumerate() {
        seen += *count;
        if seen > cut {
            lo = i;
            break;
        }
    }
    seen = 0;
    let mut hi = 255;
    for (i, count) in bins.iter().enumerate().rev() {
        seen += *count;
        if seen > cut {
            hi = i;
            break;
        }
    }
    (lo, hi.max(lo))
}

fn mean_of(bins: &[u32; 256]) -> f64 {
    let mut sum = 0.0;
    let mut n = 0.0;
    for (i, count) in bins.iter().enumerate() {
        sum += i as f64 * *count as f64;
        n += *count as f64;
    }
    if n == 0.0 { 0.0 } else { sum / n }
}

pub fn apply_cas(source: &Pixels, strength: f32) -> Pixels {
    cas(source, strength, false)
}

/// CAS that stays inside the 3×3 it came from, so an enlargement does not grow a halo.
pub fn apply_cas_within(source: &Pixels, strength: f32) -> Pixels {
    cas(source, strength, true)
}

fn cas(source: &Pixels, strength: f32, within: bool) -> Pixels {
    if strength <= 0.0 {
        return source.clone();
    }
    let mut out = source.clone();
    let w = source.width;
    let h = source.height;
    out.par_rows(|y, row| {
        for x in 0..w {
            let o = x as usize * 4;
            for ch in 0..3 {
                let mut n = [0f32; 9];
                let mut k = 0;
                for dy in [-1i32, 0, 1] {
                    for dx in [-1i32, 0, 1] {
                        let xx = (x as i32 + dx).clamp(0, w as i32 - 1) as u32;
                        let yy = (y as i32 + dy).clamp(0, h as i32 - 1) as u32;
                        n[k] = source.pixel(xx, yy)[ch] as f32 / 255.0;
                        k += 1;
                    }
                }
                let mut v = cas_channel(n, strength);
                if within {
                    let lo = n.iter().copied().fold(1.0f32, f32::min);
                    let hi = n.iter().copied().fold(0.0f32, f32::max);
                    v = v.clamp(lo, hi);
                }
                row[o + ch] = to_byte(v as f64);
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_contrast_stretches_a_flat_gray_ramp() {
        let mut rgba = vec![0u8; 32 * 8 * 4];
        for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
            let v = 80 + (i % 32) as u8;
            px[0] = v;
            px[1] = v;
            px[2] = v;
            px[3] = 255;
        }
        let src = Pixels::new(32, 8, rgba);
        let op = auto_adjusted(AdjustOp::default(), &src, AutoKind::Contrast);
        assert!(op.levels[0].in_black > 0.2);
        assert!(op.levels[0].in_white < 0.6);
    }

    #[test]
    fn every_look_applies_without_overflow() {
        let src = Pixels::new(8, 8, vec![180; 8 * 8 * 4]);
        for look in crate::looks::all_looks() {
            let out = crate::looks::apply_look(&src, look.id, 1.0);
            assert_eq!(out.rgba.len(), src.rgba.len());
        }
    }
}
