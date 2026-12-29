use crate::pixels::{box_blur, Pixels};
use rayon::prelude::*;
use crate::resample::resize;

const PI: f64 = std::f64::consts::PI;
const MAX_CANVAS_PIXELS: f64 = 100e6;
const MAX_CANVAS_SIDE: f64 = 20000.0;
const MAX_MITER: f64 = 2.6;

type Pt = (f64, f64);

fn add(a: Pt, b: Pt) -> Pt { (a.0 + b.0, a.1 + b.1) }
fn sub(a: Pt, b: Pt) -> Pt { (a.0 - b.0, a.1 - b.1) }
fn mul(a: Pt, s: f64) -> Pt { (a.0 * s, a.1 * s) }
fn dot(a: Pt, b: Pt) -> f64 { a.0 * b.0 + a.1 * b.1 }
fn len(a: Pt) -> f64 { a.0.hypot(a.1) }
fn unit(a: Pt) -> Pt {
    let l = len(a);
    if l > 1e-12 { (a.0 / l, a.1 / l) } else { (0.0, 0.0) }
}

fn v(values: &[f64], i: usize, d: f64) -> f64 {
    values.get(i).copied().unwrap_or(d)
}

fn unpack(packed: f64) -> [u8; 3] {
    let c = packed.clamp(0.0, 16_777_215.0) as u32;
    [((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8]
}

pub fn pack_color(r: u8, g: u8, b: u8) -> f64 {
    (((r as u32) << 16) | ((g as u32) << 8) | b as u32) as f64
}

fn shape_vertices(shape: i32, w: f64, h: f64) -> Vec<Pt> {
    match shape {
        1 => {
            let n = (PI * (w + h) / 12.0).clamp(96.0, 1440.0) as i32;
            (0..n)
                .map(|i| {
                    let a = 2.0 * PI * i as f64 / n as f64;
                    (w * 0.5 + w * 0.5 * a.cos(), h * 0.5 + h * 0.5 * a.sin())
                })
                .collect()
        }
        2 => vec![(0.0, h * 0.5), (w * 0.25, 0.0), (w * 0.75, 0.0), (w, h * 0.5), (w * 0.75, h), (w * 0.25, h)],
        3 => {
            let c = 1.0 / (2.0 + 2.0_f64.sqrt());
            vec![
                (w * c, 0.0), (w * (1.0 - c), 0.0), (w, h * c), (w, h * (1.0 - c)),
                (w * (1.0 - c), h), (w * c, h), (0.0, h * (1.0 - c)), (0.0, h * c),
            ]
        }
        4 => vec![(w * 0.5, 0.0), (w, h * 0.5), (w * 0.5, h), (0.0, h * 0.5)],
        5 => vec![(w * 0.5, 0.0), (w, h), (0.0, h)],
        6 => {
            let inner = 0.4;
            let x0 = -(2.0 * PI / 5.0).sin();
            let x1 = -x0;
            let y0 = -1.0;
            let y1 = -(PI * 4.0 / 5.0).cos();
            (0..10)
                .map(|i| {
                    let a = -PI / 2.0 + PI * i as f64 / 5.0;
                    let rad = if i % 2 == 0 { 1.0 } else { inner };
                    let x = rad * a.cos();
                    let y = rad * a.sin();
                    ((x - x0) / (x1 - x0) * w, (y - y0) / (y1 - y0) * h)
                })
                .collect()
        }
        7 => {
            let n = 240;
            let mut raw = Vec::with_capacity(n);
            let mut min_x = 1e9f64;
            let mut max_x = -1e9f64;
            let mut min_y = 1e9f64;
            let mut max_y = -1e9f64;
            for i in 0..n {
                let t = 2.0 * PI * i as f64 / n as f64;
                let x = 16.0 * t.sin().powi(3);
                let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                let py = -y;
                raw.push((x, py));
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(py);
                max_y = max_y.max(py);
            }
            raw.into_iter()
                .map(|(x, y)| ((x - min_x) / (max_x - min_x) * w, (y - min_y) / (max_y - min_y) * h))
                .collect()
        }
        _ => vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)],
    }
}

fn orientation(r: &[Pt]) -> f64 {
    let mut area = 0.0;
    for i in 0..r.len() {
        let a = r[i];
        let b = r[(i + 1) % r.len()];
        area += a.0 * b.1 - b.0 * a.1;
    }
    if area >= 0.0 { 1.0 } else { -1.0 }
}

fn corner_distances(r: &[Pt], shape: i32, radius: f64, corner_mask: i32) -> Vec<f64> {
    let n = r.len();
    let mut d = vec![0.0; n];
    if shape == 1 || shape == 7 || radius <= 0.0 {
        return d;
    }
    for i in 0..n {
        let a = len(sub(r[i], r[(i + n - 1) % n]));
        let b = len(sub(r[(i + 1) % n], r[i]));
        d[i] = radius / 100.0 * 0.5 * a.min(b);
        if shape == 0 && ((corner_mask >> i) & 1) == 0 {
            d[i] = 0.0;
        }
    }
    d
}

fn offset_ring(input: &[Pt], d: &[f64], style: i32, dist: f64) -> (Vec<Pt>, Vec<f64>) {
    let n = input.len();
    let mut out = vec![(0.0, 0.0); n];
    let mut out_d = vec![0.0; n];
    let sgn = orientation(input);
    for i in 0..n {
        let p = input[i];
        let prev = input[(i + n - 1) % n];
        let next = input[(i + 1) % n];
        let t1 = unit(sub(p, prev));
        let t2 = unit(sub(next, p));
        let n1 = (t1.1 * sgn, -t1.0 * sgn);
        let n2 = (t2.1 * sgn, -t2.0 * sgn);
        let k = (1.0 + dot(n1, n2)).max(0.05);
        let mut mv = mul(add(n1, n2), dist / k);
        let longest = MAX_MITER * dist.abs();
        if len(mv) > longest && longest > 0.0 {
            mv = mul(mv, longest / len(mv));
        }
        out[i] = add(p, mv);
        if d[i] <= 0.0 {
            continue;
        }
        let cos_theta = dot(unit(sub(prev, p)), unit(sub(next, p))).clamp(-1.0, 1.0);
        let theta = cos_theta.acos();
        let half = (theta * 0.5).max(1e-3);
        let cross = (t1.0 * t2.1 - t1.1 * t2.0) * sgn;
        let s = if cross >= 0.0 { 1.0 } else { -1.0 };
        let mut nd = d[i];
        match style {
            2 => nd += s * dist * (1.0 / half.sin() - 1.0) / half.cos().max(1e-3),
            3 => nd -= s * dist,
            _ => nd += s * dist / half.tan(),
        }
        out_d[i] = nd.max(0.0);
    }
    for i in 0..n {
        let a = len(sub(out[i], out[(i + n - 1) % n]));
        let b = len(sub(out[(i + 1) % n], out[i]));
        out_d[i] = out_d[i].min(0.5 * a.min(b));
    }
    (out, out_d)
}

fn cubic(p0: Pt, p1: Pt, p2: Pt, p3: Pt, t: f64) -> Pt {
    let u = 1.0 - t;
    add(add(mul(p0, u * u * u), mul(p1, 3.0 * u * u * t)), add(mul(p2, 3.0 * u * t * t), mul(p3, t * t * t)))
}

fn tessellate(v: &[Pt], dist: &[f64], style: i32) -> Vec<Pt> {
    let n = v.len();
    if n < 3 {
        return Vec::new();
    }
    let mut a = v.to_vec();
    let mut b = v.to_vec();
    let mut c1 = v.to_vec();
    let mut c2 = v.to_vec();
    let mut kind = vec![0u8; n];
    for i in 0..n {
        let p = v[i];
        let prev = v[(i + n - 1) % n];
        let next = v[(i + 1) % n];
        let mut d = dist[i];
        if d <= 0.01 {
            continue;
        }
        let u = unit(sub(prev, p));
        let w = unit(sub(next, p));
        let edge = 0.5 * len(sub(prev, p)).min(len(sub(next, p)));
        d = d.min(edge);
        let theta = dot(u, w).clamp(-1.0, 1.0).acos();
        if theta > PI - 0.02 || theta < 0.02 {
            continue;
        }
        match style {
            2 => {
                a[i] = add(p, mul(u, d));
                b[i] = add(p, mul(w, d));
                kind[i] = 2;
            }
            1 => {
                let e = (d * 1.28).min(edge);
                a[i] = add(p, mul(u, e));
                b[i] = add(p, mul(w, e));
                c1[i] = add(p, mul(u, 0.22 * e));
                c2[i] = add(p, mul(w, 0.22 * e));
                kind[i] = 1;
            }
            3 => {
                let h = 4.0 / 3.0 * (theta / 4.0).tan() * d;
                a[i] = add(p, mul(u, d));
                b[i] = add(p, mul(w, d));
                let dir0 = unit(sub(w, mul(u, dot(w, u))));
                let dir3 = unit(sub(u, mul(w, dot(u, w))));
                c1[i] = add(a[i], mul(dir0, h));
                c2[i] = add(b[i], mul(dir3, h));
                kind[i] = 1;
            }
            _ => {
                let radius = d * (theta * 0.5).tan();
                let h = 4.0 / 3.0 * ((PI - theta) * 0.25).tan() * radius;
                a[i] = add(p, mul(u, d));
                b[i] = add(p, mul(w, d));
                c1[i] = sub(a[i], mul(u, h));
                c2[i] = sub(b[i], mul(w, h));
                kind[i] = 1;
            }
        }
    }
    let mut poly = Vec::new();
    poly.push(b[0]);
    for i in 1..n {
        poly.push(a[i]);
        match kind[i] {
            1 => {
                for s in 1..=8 {
                    poly.push(cubic(a[i], c1[i], c2[i], b[i], s as f64 / 8.0));
                }
            }
            2 => poly.push(b[i]),
            _ => {}
        }
    }
    poly.push(a[0]);
    match kind[0] {
        1 => {
            for s in 1..=8 {
                poly.push(cubic(a[0], c1[0], c2[0], b[0], s as f64 / 8.0));
            }
        }
        2 => poly.push(b[0]),
        _ => {}
    }
    poly
}

fn bounds(r: &[Pt]) -> (f64, f64, f64, f64) {
    let mut x0 = 1e18f64;
    let mut y0 = 1e18f64;
    let mut x1 = -1e18f64;
    let mut y1 = -1e18f64;
    for p in r {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    (x0, y0, x1, y1)
}

struct Layout {
    ring: Vec<Pt>,
    d: Vec<f64>,
    outer: Vec<Pt>,
    outer_d: Vec<f64>,
    stroke: f64,
    stroke_inside: bool,
    shadow_off: Pt,
    shadow_blur: f64,
    has_shadow: bool,
    origin: Pt,
    scale: f64,
    size: (u32, u32),
}

fn compute_layout(w: i32, h: i32, values: &[f64], style: i32) -> Layout {
    let s = w.min(h) as f64;
    let shape = v(values, 0, 0.0).round().clamp(0.0, 7.0) as i32;
    let ring = shape_vertices(shape, w as f64, h as f64);
    let d = corner_distances(&ring, shape, v(values, 2, 14.0), v(values, 3, 15.0).round() as i32);
    let stroke = v(values, 4, 3.0) / 100.0 * s;
    let stroke_inside = v(values, 7, 0.0) >= 0.5;
    let (outer, outer_d) = if stroke > 0.01 && !stroke_inside {
        offset_ring(&ring, &d, style, stroke)
    } else {
        (ring.clone(), d.clone())
    };
    let frame_box = bounds(&outer);
    let margin = v(values, 8, 0.0) / 100.0 * s;
    let mut canvas = (frame_box.0 - margin, frame_box.1 - margin, frame_box.2 + margin, frame_box.3 + margin);
    let has_shadow = v(values, 10, 35.0) > 0.0;
    let mut shadow_off = (0.0, 0.0);
    let mut shadow_blur = 0.0;
    if has_shadow {
        let dist = v(values, 12, 3.0) / 100.0 * s;
        let angle = v(values, 14, 45.0) * PI / 180.0;
        shadow_off = (angle.cos() * dist, angle.sin() * dist);
        shadow_blur = v(values, 13, 4.0) / 100.0 * s;
        let e = 1.5 * shadow_blur;
        canvas.0 = canvas.0.min(frame_box.0 + shadow_off.0 - e);
        canvas.1 = canvas.1.min(frame_box.1 + shadow_off.1 - e);
        canvas.2 = canvas.2.max(frame_box.2 + shadow_off.0 + e);
        canvas.3 = canvas.3.max(frame_box.3 + shadow_off.1 + e);
    }
    let eps = 1e-4;
    let left = (canvas.0 + eps).floor();
    let top = (canvas.1 + eps).floor();
    let mut cw = (canvas.2 - eps).ceil() - left;
    let mut ch = (canvas.3 - eps).ceil() - top;
    let mut origin = (left, top);
    let mut scale = 1.0;
    let size = if v(values, 9, 0.0) >= 0.5 {
        scale = (w as f64 / cw).min(h as f64 / ch);
        let nw = w as f64 / scale;
        let nh = h as f64 / scale;
        origin = (left - (nw - cw) * 0.5, top - (nh - ch) * 0.5);
        (w as u32, h as u32)
    } else {
        if cw * ch > MAX_CANVAS_PIXELS || cw.max(ch) > MAX_CANVAS_SIDE {
            scale = (MAX_CANVAS_PIXELS / (cw * ch)).sqrt().min(MAX_CANVAS_SIDE / cw.max(ch));
        }
        cw *= scale;
        ch *= scale;
        ((cw.round().max(1.0) as u32), (ch.round().max(1.0) as u32))
    };
    Layout { ring, d, outer, outer_d, stroke, stroke_inside, shadow_off, shadow_blur, has_shadow, origin, scale, size }
}

fn to_device(p: Pt, layout: &Layout) -> Pt {
    ((p.0 - layout.origin.0) * layout.scale, (p.1 - layout.origin.1) * layout.scale)
}

fn map_poly(poly: &[Pt], layout: &Layout) -> Vec<Pt> {
    poly.iter().map(|p| to_device(*p, layout)).collect()
}

/// Sorted x positions where the outline crosses the scanline at `y`.
fn crossings(poly: &[Pt], y: f64) -> Vec<f64> {
    let mut xs = Vec::new();
    let n = poly.len();
    if n < 3 {
        return xs;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) {
            xs.push((xj - xi) * (y - yi) / (yj - yi + 1e-18) + xi);
        }
        j = i;
    }
    xs.sort_by(f64::total_cmp);
    xs
}

/// Antialiased even-odd coverage of `poly` along row `y`.
fn coverage_row(poly: &[Pt], y: u32) -> impl Fn(u32) -> f32 {
    let scans = [crossings(poly, y as f64 + 0.25), crossings(poly, y as f64 + 0.75)];
    move |x| {
        let mut hit = 0;
        for xs in &scans {
            for ox in [0.25, 0.75] {
                let sx = x as f64 + ox;
                hit += (xs.len() - xs.partition_point(|&c| c <= sx)) % 2;
            }
        }
        hit as f32 / 4.0
    }
}

fn over(dst: &mut [u8], src: [f32; 4]) {
    let sa = src[3].clamp(0.0, 1.0);
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        dst.copy_from_slice(&[0, 0, 0, 0]);
        return;
    }
    for c in 0..3 {
        let s = src[c] * sa;
        let d = dst[c] as f32 / 255.0 * da;
        dst[c] = ((s + d * (1.0 - sa)) / out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn dest_out(dst: &mut [u8], cover: f32) {
    let keep = 1.0 - cover.clamp(0.0, 1.0);
    for c in 0..4 {
        dst[c] = (dst[c] as f32 * keep).round() as u8;
    }
}

fn dest_over(dst: &mut [u8], src: [f32; 4]) {
    let da = dst[3] as f32 / 255.0;
    if da >= 0.999 {
        return;
    }
    let under = [src[0], src[1], src[2], src[3] * (1.0 - da)];
    over(dst, under);
}

fn blur_alpha(alpha: &mut [f32], w: usize, h: usize, radius: i32) {
    if radius <= 0 || w == 0 || h == 0 {
        return;
    }
    let r = radius as usize;
    let n = (2 * r + 1) as f64;
    let mut tmp = vec![0.0f32; alpha.len()];
    for _ in 0..3 {
        tmp.par_chunks_mut(w).zip(alpha.par_chunks(w)).for_each(|(dst, src)| {
            let at = |x: isize| src[x.clamp(0, w as isize - 1) as usize] as f64;
            let r = r as isize;
            let mut acc: f64 = (-r..=r).map(at).sum();
            for x in 0..w as isize {
                dst[x as usize] = (acc / n).max(0.0) as f32;
                acc += at(x + r + 1) - at(x - r);
            }
        });
        let band = (2 * r).max(32);
        let tmp = &tmp;
        alpha.par_chunks_mut(w * band).enumerate().for_each(|(b, chunk)| {
            let line = |y: isize| {
                let y = y.clamp(0, h as isize - 1) as usize;
                &tmp[y * w..(y + 1) * w]
            };
            let (top, r) = ((b * band) as isize, r as isize);
            let mut acc = vec![0.0f64; w];
            for y in top - r..=top + r {
                for (a, &v) in acc.iter_mut().zip(line(y)) {
                    *a += v as f64;
                }
            }
            for (k, row) in chunk.chunks_mut(w).enumerate() {
                let y = top + k as isize;
                let (add, drop) = (line(y + r + 1), line(y - r));
                for x in 0..w {
                    row[x] = (acc[x] / n).max(0.0) as f32;
                    acc[x] += add[x] as f64 - drop[x] as f64;
                }
            }
        });
    }
}

fn sample_src(src: &Pixels, x: f64, y: f64) -> [u8; 4] {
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

pub fn default_frame_values() -> Vec<f64> {
    vec![
        0.0, 0.0, 14.0, 15.0, 3.0, pack_color(255, 255, 255), 100.0, 0.0, 0.0, 0.0,
        35.0, pack_color(0, 0, 0), 3.0, 4.0, 45.0, 2.0, pack_color(255, 255, 255),
        pack_color(120, 120, 130), 90.0, 100.0, 6.0,
    ]
}

pub fn frame_preset(name: &str) -> Vec<f64> {
    let mut v = default_frame_values();
    match name {
        "Esquinas redondas" => {
            v[4] = 0.0;
            v[10] = 0.0;
        }
        "Pegatina" => {
            v[2] = 16.0;
            v[4] = 4.0;
            v[10] = 45.0;
            v[12] = 2.5;
            v[13] = 5.0;
        }
        "Marco blanco" => {
            v[2] = 0.0;
            v[4] = 5.0;
            v[10] = 30.0;
            v[12] = 2.0;
            v[13] = 4.0;
            v[15] = 0.0;
            v[16] = pack_color(235, 235, 235);
            v[8] = 6.0;
        }
        "Círculo" => {
            v[0] = 1.0;
            v[4] = 2.0;
            v[10] = 40.0;
        }
        "Insignia" => {
            v[0] = 2.0;
            v[2] = 25.0;
            v[4] = 4.0;
            v[10] = 40.0;
        }
        "Entrada" => {
            v[1] = 3.0;
            v[2] = 12.0;
            v[4] = 0.0;
            v[10] = 35.0;
            v[8] = 4.0;
        }
        "Con la foto de fondo" => {
            v[2] = 10.0;
            v[4] = 0.0;
            v[10] = 50.0;
            v[8] = 12.0;
            v[15] = 3.0;
        }
        _ => {}
    }
    v
}

pub fn apply_frame(src: &Pixels, values: &[f64]) -> Pixels {
    if values.len() <= 1 {
        return simple_border(src, v(values, 0, 20.0) / 100.0);
    }
    let style = v(values, 1, 0.0).round().clamp(0.0, 3.0) as i32;
    let layout = compute_layout(src.width as i32, src.height as i32, values, style);
    let (ow, oh) = layout.size;
    let mut out = Pixels::blank(ow, oh);
    let picture = if (layout.scale - 1.0).abs() < 1e-9 {
        src.clone()
    } else {
        resize(src, ((src.width as f64) * layout.scale).round().max(1.0) as u32, ((src.height as f64) * layout.scale).round().max(1.0) as u32, false)
    };
    out.par_rows(|y, row| {
        for x in 0..ow {
            let nx = x as f64 / layout.scale + layout.origin.0;
            let ny = y as f64 / layout.scale + layout.origin.1;
            let p = sample_src(&picture, nx * layout.scale, ny * layout.scale);
            let o = x as usize * 4;
            row[o..o + 4].copy_from_slice(&p);
        }
    });
    let shape = map_poly(&tessellate(&layout.ring, &layout.d, style), &layout);
    out.par_rows(|y, row| {
        let shape_cover = coverage_row(&shape, y);
        for x in 0..ow {
            let cover = shape_cover(x);
            if cover < 1.0 {
                let o = x as usize * 4;
                dest_out(&mut row[o..o + 4], 1.0 - cover);
            }
        }
    });
    let stroke_rgb = unpack(v(values, 5, pack_color(255, 255, 255)));
    let stroke_a = (v(values, 6, 100.0) / 100.0) as f32;
    if layout.stroke > 0.01 && layout.stroke_inside {
        let (inner, inner_d) = offset_ring(&layout.ring, &layout.d, style, -layout.stroke);
        let hole = map_poly(&tessellate(&inner, &inner_d, style), &layout);
        out.par_rows(|y, row| {
            let hole_cover = coverage_row(&hole, y);
            let shape_cover = coverage_row(&shape, y);
            for x in 0..ow {
                let band = (shape_cover(x) - hole_cover(x)).clamp(0.0, 1.0);
                if band > 0.0 {
                    let o = x as usize * 4;
                    let a = row[o + 3] as f32 / 255.0;
                    over(&mut row[o..o + 4], [stroke_rgb[0] as f32 / 255.0, stroke_rgb[1] as f32 / 255.0, stroke_rgb[2] as f32 / 255.0, stroke_a * band * a]);
                }
            }
        });
    } else if layout.stroke > 0.01 {
        let outer = map_poly(&tessellate(&layout.outer, &layout.outer_d, style), &layout);
        let (inner, inner_d) = offset_ring(&layout.ring, &layout.d, style, -1.0 / layout.scale.max(1e-3));
        let hole = map_poly(&tessellate(&inner, &inner_d, style), &layout);
        out.par_rows(|y, row| {
            let hole_cover = coverage_row(&hole, y);
            let outer_cover = coverage_row(&outer, y);
            for x in 0..ow {
                let band = (outer_cover(x) - hole_cover(x)).clamp(0.0, 1.0);
                if band > 0.0 {
                    let o = x as usize * 4;
                    dest_over(&mut row[o..o + 4], [stroke_rgb[0] as f32 / 255.0, stroke_rgb[1] as f32 / 255.0, stroke_rgb[2] as f32 / 255.0, stroke_a * band]);
                }
            }
        });
    }
    if layout.has_shadow {
        let shadow_rgb = unpack(v(values, 11, 0.0));
        let shadow_a = (v(values, 10, 35.0) / 100.0) as f32;
        let mut shifted = layout.outer.clone();
        for p in &mut shifted {
            p.0 += layout.shadow_off.0;
            p.1 += layout.shadow_off.1;
        }
        let shadow_poly = map_poly(&tessellate(&shifted, &layout.outer_d, style), &layout);
        let mut alpha = vec![0.0f32; ow as usize * oh as usize];
        alpha.par_chunks_mut(ow as usize).enumerate().for_each(|(y, row)| {
            let cover = coverage_row(&shadow_poly, y as u32);
            for (x, a) in row.iter_mut().enumerate() {
                *a = cover(x as u32);
            }
        });
        let radius = (layout.shadow_blur * layout.scale * 0.5).round() as i32;
        blur_alpha(&mut alpha, ow as usize, oh as usize, radius.max(0));
        out.par_rows(|y, row| {
            for x in 0..ow {
                let a = alpha[(y * ow + x) as usize] * shadow_a;
                if a > 0.0 {
                    let o = x as usize * 4;
                    dest_over(&mut row[o..o + 4], [shadow_rgb[0] as f32 / 255.0, shadow_rgb[1] as f32 / 255.0, shadow_rgb[2] as f32 / 255.0, a]);
                }
            }
        });
    }
    let bg = v(values, 15, 2.0).round().clamp(0.0, 3.0) as i32;
    if bg != 2 {
        let c1 = unpack(v(values, 16, pack_color(255, 255, 255)));
        let c2 = unpack(v(values, 17, pack_color(120, 120, 130)));
        let op = (v(values, 19, 100.0) / 100.0) as f32;
        let angle = v(values, 18, 90.0) * PI / 180.0;
        let dir = (angle.cos(), angle.sin());
        let photo = if bg == 3 {
            let small = src.resized_max(640);
            Some(box_blur(&small, (v(values, 20, 6.0) / 8.0).round().max(1.0) as i32))
        } else {
            None
        };
        out.par_rows(|y, row| {
            for x in 0..ow {
                let o = x as usize * 4;
                if row[o + 3] == 255 {
                    continue;
                }
                let color = if bg == 0 {
                    [c1[0] as f32 / 255.0, c1[1] as f32 / 255.0, c1[2] as f32 / 255.0, op]
                } else if bg == 1 {
                    let t = {
                        let px = x as f64 / ow.max(1) as f64 - 0.5;
                        let py = y as f64 / oh.max(1) as f64 - 0.5;
                        ((px * dir.0 + py * dir.1) + 0.5).clamp(0.0, 1.0) as f32
                    };
                    [
                        (c1[0] as f32 * (1.0 - t) + c2[0] as f32 * t) / 255.0,
                        (c1[1] as f32 * (1.0 - t) + c2[1] as f32 * t) / 255.0,
                        (c1[2] as f32 * (1.0 - t) + c2[2] as f32 * t) / 255.0,
                        op,
                    ]
                } else if let Some(photo) = &photo {
                    let sx = ((x as f32 + 0.5) / ow as f32 * photo.width as f32) as u32;
                    let sy = ((y as f32 + 0.5) / oh as f32 * photo.height as f32) as u32;
                    let p = photo.pixel(sx.min(photo.width - 1), sy.min(photo.height - 1));
                    [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, 1.0]
                } else {
                    continue;
                };
                dest_over(&mut row[o..o + 4], color);
            }
        });
    }
    out
}

fn simple_border(src: &Pixels, amount: f64) -> Pixels {
    let border = ((src.width.min(src.height) as f64) * amount * 0.25).round().max(1.0) as u32;
    let mut out = src.clone();
    for y in 0..src.height {
        for x in 0..src.width {
            if x < border || y < border || x + border >= src.width || y + border >= src.height {
                let i = ((y * src.width + x) * 4) as usize;
                out.rgba[i] = 245;
                out.rgba[i + 1] = 245;
                out.rgba[i + 2] = 245;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_frame_grows_and_cuts_corners() {
        let src = Pixels::new(32, 24, vec![200; 32 * 24 * 4]);
        let out = apply_frame(&src, &default_frame_values());
        assert!(out.width >= src.width && out.height >= src.height);
        assert_eq!(out.pixel(0, 0)[3], 0);
        let cx = out.width / 2;
        let cy = out.height / 2;
        assert!(out.pixel(cx, cy)[3] > 200);
    }

    #[test]
    fn circle_preset_clears_the_corners() {
        let src = Pixels::new(24, 24, vec![180; 24 * 24 * 4]);
        let out = apply_frame(&src, &frame_preset("Círculo"));
        assert_eq!(out.pixel(0, 0)[3], 0);
    }
}
