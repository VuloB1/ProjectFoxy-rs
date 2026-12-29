use crate::pixels::Pixels;

#[derive(Clone, Debug)]
pub struct Histogram {
    pub luma: [u32; 256],
    pub r: [u32; 256],
    pub g: [u32; 256],
    pub b: [u32; 256],
    pub max_count: u32,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            luma: [0; 256],
            r: [0; 256],
            g: [0; 256],
            b: [0; 256],
            max_count: 1,
        }
    }
}

pub fn compute_histogram(pixels: &Pixels) -> Histogram {
    let mut h = Histogram::default();
    if pixels.width == 0 || pixels.height == 0 {
        return h;
    }
    let total = pixels.width as f64 * pixels.height as f64;
    let step = ((total / 1_000_000.0).sqrt() as u32).max(1);
    let mut y = 0;
    while y < pixels.height {
        let mut x = 0;
        while x < pixels.width {
            let p = pixels.pixel(x, y);
            let luma = (0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64).round() as i32;
            h.luma[luma.clamp(0, 255) as usize] += 1;
            h.r[p[0] as usize] += 1;
            h.g[p[1] as usize] += 1;
            h.b[p[2] as usize] += 1;
            x += step;
        }
        y += step;
    }
    h.max_count = h
        .luma
        .iter()
        .chain(h.r.iter())
        .chain(h.g.iter())
        .chain(h.b.iter())
        .copied()
        .max()
        .unwrap_or(1)
        .max(1);
    h
}

pub fn bucket(series: &[u32; 256], index: usize, buckets: usize) -> u32 {
    let start = index * 256 / buckets;
    let end = ((index + 1) * 256 / buckets).max(start + 1);
    series[start..end.min(256)].iter().copied().max().unwrap_or(0)
}
