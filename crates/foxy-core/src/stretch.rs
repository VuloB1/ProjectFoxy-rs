use crate::pixels::Pixels;

struct AxisMap {
    cum: Vec<f64>,
    total: f64,
}

impl AxisMap {
    fn out_length(&self) -> usize {
        self.total.round().max(2.0) as usize
    }
}

fn smooth_step01(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn build_axis(n: usize, mut g1: f64, mut g2: f64, scale: f64, smooth: f64, keep: bool) -> AxisMap {
    g2 = g2.max(g1 + 0.02);
    g1 = g1.clamp(0.0, 1.0);
    g2 = g2.clamp(0.0, 1.0);
    let a1 = g1 * n as f64;
    let a2 = g2 * n as f64;
    let half_band = (a2 - a1) * 0.5;
    let t = smooth * half_band;
    let mut s = vec![0.0; n];
    let mut inside = vec![0.0; n];
    for i in 0..n {
        let x = i as f64 + 0.5;
        let m = if t < 0.5 {
            if x >= a1 && x < a2 { 1.0 } else { 0.0 }
        } else {
            smooth_step01((x - (a1 - t)) / (2.0 * t)) * (1.0 - smooth_step01((x - (a2 - t)) / (2.0 * t)))
        };
        inside[i] = m;
        s[i] = 1.0 + (scale - 1.0) * m;
    }
    let mut f = 1.0;
    if keep {
        let mut in_sum = 0.0;
        let mut out_sum = 0.0;
        for i in 0..n {
            in_sum += s[i] * inside[i];
            out_sum += s[i] * (1.0 - inside[i]);
        }
        if out_sum > 1e-6 {
            f = ((n as f64 - in_sum) / out_sum).clamp(0.05, 20.0);
        }
    }
    let mut cum = vec![0.0; n + 1];
    for i in 0..n {
        cum[i + 1] = cum[i] + s[i] * lerp(f, 1.0, inside[i]);
    }
    AxisMap { total: cum[n], cum }
}

fn source_of_output(map: &AxisMap, n: usize) -> Vec<f64> {
    let l = map.out_length();
    let mut src = vec![0.0; l + 1];
    for o in 0..=l {
        let pos = o as f64 * map.total / l as f64;
        let i = map.cum.partition_point(|&c| c <= pos).saturating_sub(1).min(n - 1);
        let span = map.cum[i + 1] - map.cum[i];
        src[o] = i as f64 + if span > 1e-12 { (pos - map.cum[i]) / span } else { 0.0 };
    }
    src
}

fn sample(src: &Pixels, x: f64, y: f64) -> [f64; 4] {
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
    let mut out = [0.0; 4];
    for c in 0..4 {
        let a = p00[c] as f64 * (1.0 - tx) + p10[c] as f64 * tx;
        let b = p01[c] as f64 * (1.0 - tx) + p11[c] as f64 * tx;
        out[c] = a * (1.0 - ty) + b * ty;
    }
    out
}

pub fn guide_fraction(n: u32, g1: f64, g2: f64, scale: f64, smooth: f64, keep: bool, guide: f64) -> f64 {
    let map = build_axis(n as usize, g1, g2, scale, smooth, keep);
    let i = ((guide.clamp(0.0, 1.0) * n as f64).floor() as usize).min(n.saturating_sub(1) as usize);
    if map.total <= 1e-6 { guide } else { map.cum[i] / map.total }
}

pub fn stretch(src: &Pixels, values: &[f64]) -> Pixels {
    let v = |i: usize, d: f64| values.get(i).copied().unwrap_or(d);
    let (g1x, g2x, g1y, g2y, sx, sy, smooth, keep) = if values.len() >= 8 {
        (v(0, 35.0) / 100.0, v(1, 65.0) / 100.0, v(2, 35.0) / 100.0, v(3, 65.0) / 100.0, v(4, 150.0) / 100.0, v(5, 100.0) / 100.0, v(6, 0.0) / 100.0, v(7, 0.0) >= 0.5)
    } else {
        (0.0, 1.0, 0.0, 1.0, v(0, 150.0) / 100.0, v(1, 100.0) / 100.0, 0.0, false)
    };
    let w = src.width as usize;
    let h = src.height as usize;
    let mx = build_axis(w, g1x, g2x, sx, smooth, keep);
    let my = build_axis(h, g1y, g2y, sy, smooth, keep);
    let sx_map = source_of_output(&mx, w);
    let sy_map = source_of_output(&my, h);
    let out_w = mx.out_length() as u32;
    let out_h = my.out_length() as u32;
    let mut out = Pixels::blank(out_w, out_h);
    out.par_rows(|y, row| {
        let y = y as usize;
        let y0 = sy_map[y];
        let y1 = sy_map[y + 1];
        let ty = ((y1 - y0).abs().ceil() as i32).clamp(1, 6);
        for x in 0..out_w as usize {
            let x0 = sx_map[x];
            let x1 = sx_map[x + 1];
            let tx = ((x1 - x0).abs().ceil() as i32).clamp(1, 6);
            let mut acc = [0.0; 4];
            for j in 0..ty {
                let py = lerp(y0, y1, (j as f64 + 0.5) / ty as f64) - 0.5;
                for i in 0..tx {
                    let px = lerp(x0, x1, (i as f64 + 0.5) / tx as f64) - 0.5;
                    let p = sample(src, px, py);
                    for c in 0..4 {
                        acc[c] += p[c];
                    }
                }
            }
            let inv = 1.0 / (tx * ty) as f64;
            for c in 0..4 {
                row[x * 4 + c] = (acc[c] * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_widens_the_band_between_guides() {
        let src = Pixels::new(20, 10, vec![180; 20 * 10 * 4]);
        let out = stretch(&src, &[35.0, 65.0, 35.0, 65.0, 150.0, 100.0, 0.0, 0.0]);
        assert!(out.width > src.width);
        assert_eq!(out.height, src.height);
    }

    #[test]
    fn keep_size_holds_the_canvas() {
        let src = Pixels::new(20, 10, vec![180; 20 * 10 * 4]);
        let out = stretch(&src, &[35.0, 65.0, 35.0, 65.0, 150.0, 100.0, 0.0, 1.0]);
        assert_eq!((out.width, out.height), (20, 10));
    }
}
