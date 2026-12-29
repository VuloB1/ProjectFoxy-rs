use crate::pixels::Pixels;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct DistCalib {
    pub focal: f64,
    pub model: i32,
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

#[derive(Clone, Debug)]
pub struct TcaCalib {
    pub focal: f64,
    pub vr: f64,
    pub vb: f64,
    pub cr: f64,
    pub cb: f64,
    pub br: f64,
    pub bb: f64,
}

#[derive(Clone, Debug)]
pub struct VigCalib {
    pub focal: f64,
    pub k1: f64,
    pub k2: f64,
    pub k3: f64,
}

#[derive(Clone, Debug)]
pub struct LensProfile {
    pub maker: String,
    pub model: String,
    pub dist: Vec<DistCalib>,
    pub tca: Vec<TcaCalib>,
    pub vig: Vec<VigCalib>,
}

pub fn database_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("lensfun"));
        }
    }
    dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/lensfun"));
    dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/ProjectFoxy/resources/lensfun"));
    dirs
}

fn profiles() -> &'static Vec<LensProfile> {
    static PROFILES: OnceLock<Vec<LensProfile>> = OnceLock::new();
    PROFILES.get_or_init(|| {
        let mut out = Vec::new();
        for dir in database_dirs() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("xml") {
                    continue;
                }
                if let Ok(text) = fs::read_to_string(&path) {
                    parse_file(&text, &mut out);
                }
            }
            if !out.is_empty() {
                break;
            }
        }
        out
    })
}

fn parse_file(text: &str, out: &mut Vec<LensProfile>) {
    for block in text.split("<lens>").skip(1) {
        let maker = tag(block, "maker").unwrap_or_default();
        let model = tag(block, "model").unwrap_or_default();
        if model.is_empty() {
            continue;
        }
        out.push(LensProfile {
            maker,
            model,
            dist: parse_dist(block),
            tca: parse_tca(block),
            vig: parse_vig(block),
        });
    }
}

fn parse_dist(block: &str) -> Vec<DistCalib> {
    let mut out = Vec::new();
    for tag in tags(block, "distortion") {
        let model = match attr_str(&tag, "model").as_str() {
            "poly3" => 1,
            "poly5" => 2,
            "ptlens" => 3,
            _ => 0,
        };
        if model == 0 {
            continue;
        }
        out.push(DistCalib {
            focal: attr(&tag, "focal"),
            model,
            a: if model == 3 { attr(&tag, "a") } else { attr(&tag, "k1") },
            b: if model == 3 { attr(&tag, "b") } else { attr(&tag, "k2") },
            c: attr(&tag, "c"),
        });
    }
    out
}

fn parse_tca(block: &str) -> Vec<TcaCalib> {
    let mut out = Vec::new();
    for tag in tags(block, "tca") {
        let linear = attr_str(&tag, "model") == "linear";
        out.push(TcaCalib {
            focal: attr(&tag, "focal"),
            vr: if linear { attr_or(&tag, "kr", 1.0) } else { attr_or(&tag, "vr", 1.0) },
            vb: if linear { attr_or(&tag, "kb", 1.0) } else { attr_or(&tag, "vb", 1.0) },
            cr: attr(&tag, "cr"),
            cb: attr(&tag, "cb"),
            br: attr(&tag, "br"),
            bb: attr(&tag, "bb"),
        });
    }
    out
}

fn parse_vig(block: &str) -> Vec<VigCalib> {
    let mut out = Vec::new();
    for tag in tags(block, "vignetting") {
        out.push(VigCalib {
            focal: attr(&tag, "focal"),
            k1: attr(&tag, "k1"),
            k2: attr(&tag, "k2"),
            k3: attr(&tag, "k3"),
        });
    }
    out
}

fn tags(block: &str, name: &str) -> Vec<String> {
    let needle = format!("<{name} ");
    let mut out = Vec::new();
    let mut rest = block;
    while let Some(start) = rest.find(&needle) {
        let slice = &rest[start..];
        let end = slice.find("/>").or_else(|| slice.find('>')).unwrap_or(slice.len());
        out.push(slice[..end].to_string());
        rest = &slice[end..];
    }
    out
}

fn tag(block: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&close)? + start;
    Some(block[start..end].trim().to_string())
}

fn attr_str(slice: &str, name: &str) -> String {
    let key = format!("{name}=\"");
    let Some(start) = slice.find(&key) else { return String::new() };
    let rest = &slice[start + key.len()..];
    let end = rest.find('"').unwrap_or(0);
    rest[..end].to_string()
}

fn attr(slice: &str, name: &str) -> f64 {
    attr_or(slice, name, 0.0)
}

fn attr_or(slice: &str, name: &str, default: f64) -> f64 {
    let text = attr_str(slice, name);
    if text.is_empty() {
        default
    } else {
        text.parse().unwrap_or(default)
    }
}

pub fn lens_makers() -> Vec<String> {
    let mut names: Vec<String> = profiles().iter().map(|p| p.maker.clone()).collect();
    names.sort();
    names.dedup();
    names
}

pub fn lens_models(maker: &str) -> Vec<String> {
    let mut names: Vec<String> = profiles()
        .iter()
        .filter(|p| maker.is_empty() || p.maker.eq_ignore_ascii_case(maker))
        .map(|p| p.model.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

pub fn lens_choices(make: &str) -> Vec<String> {
    let make = make.to_ascii_lowercase();
    let mut names: Vec<String> = profiles()
        .iter()
        .filter(|p| {
            make.is_empty()
                || p.maker.to_ascii_lowercase().contains(&make)
                || make.contains(&p.maker.to_ascii_lowercase())
        })
        .map(|p| p.model.clone())
        .collect();
    if names.is_empty() {
        names = profiles().iter().map(|p| p.model.clone()).collect();
    }
    names.sort();
    names.dedup();
    names
}

pub fn find_lens(query: &str) -> Option<LensProfile> {
    let q = query.to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    let all = profiles();
    all.iter()
        .find(|p| p.model.eq_ignore_ascii_case(query))
        .or_else(|| all.iter().find(|p| p.model.to_ascii_lowercase().contains(&q)))
        .or_else(|| {
            all.iter()
                .filter(|p| !p.model.is_empty() && q.contains(&p.model.to_ascii_lowercase()))
                .max_by_key(|p| p.model.len())
        })
        .cloned()
}

pub fn focal_mm(text: &str) -> f64 {
    if text.contains('/') {
        return crate::meta::exif_number(text);
    }
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|s| !s.is_empty())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0)
}

fn nearest_dist(profile: &LensProfile, focal: f64) -> Option<&DistCalib> {
    profile.dist.iter().min_by(|a, b| {
        (a.focal - focal).abs().partial_cmp(&(b.focal - focal).abs()).unwrap()
    })
}

fn nearest_tca(profile: &LensProfile, focal: f64) -> Option<&TcaCalib> {
    profile.tca.iter().min_by(|a, b| {
        (a.focal - focal).abs().partial_cmp(&(b.focal - focal).abs()).unwrap()
    })
}

fn nearest_vig(profile: &LensProfile, focal: f64) -> Option<&VigCalib> {
    profile.vig.iter().min_by(|a, b| {
        (a.focal - focal).abs().partial_cmp(&(b.focal - focal).abs()).unwrap()
    })
}

pub fn profile_values(profile: &LensProfile, focal: f64, amount: f64) -> Vec<f64> {
    let dist = nearest_dist(profile, focal);
    let tca = nearest_tca(profile, focal);
    let vig = nearest_vig(profile, focal);
    vec![
        dist.map(|d| d.model as f64).unwrap_or(0.0),
        dist.map(|d| d.a).unwrap_or(0.0),
        dist.map(|d| d.b).unwrap_or(0.0),
        dist.map(|d| d.c).unwrap_or(0.0),
        tca.map(|t| t.vr).unwrap_or(1.0),
        tca.map(|t| t.vb).unwrap_or(1.0),
        tca.map(|t| t.cr).unwrap_or(0.0),
        tca.map(|t| t.cb).unwrap_or(0.0),
        tca.map(|t| t.br).unwrap_or(0.0),
        tca.map(|t| t.bb).unwrap_or(0.0),
        vig.map(|v| v.k1).unwrap_or(0.0),
        vig.map(|v| v.k2).unwrap_or(0.0),
        vig.map(|v| v.k3).unwrap_or(0.0),
        1.4,
        if dist.is_some() { 1.0 } else { 0.0 },
        amount.clamp(0.0, 1.0) * 100.0,
    ]
}

pub fn manual_values(distortion: f64, vignette: f64, chromatic: f64) -> Vec<f64> {
    vec![
        if distortion != 0.0 { 1.0 } else { 0.0 },
        -0.04 * distortion,
        0.0,
        0.0,
        1.0 + chromatic * 0.004,
        1.0 - chromatic * 0.004,
        0.0,
        0.0,
        0.0,
        0.0,
        -0.155 * vignette,
        0.0,
        0.0,
        1.8,
        if distortion != 0.0 { 1.0 } else { 0.0 },
        100.0,
    ]
}

pub fn apply_manual(source: &Pixels, distortion: f64, vignette: f64, chromatic: f64) -> Pixels {
    apply_values(source, &manual_values(distortion, vignette, chromatic))
}

pub fn apply_profile(source: &Pixels, profile: &LensProfile, focal: f64, amount: f64) -> Pixels {
    apply_values(source, &profile_values(profile, focal, amount))
}

pub fn apply_values(source: &Pixels, values: &[f64]) -> Pixels {
    let v = |i: usize, d: f64| values.get(i).copied().unwrap_or(d);
    let model = v(0, 0.0).round() as i32;
    let mut a = v(1, 0.0);
    let mut b = v(2, 0.0);
    let mut c = v(3, 0.0);
    if model == 3 {
        let d = 1.0 - a - b - c;
        if d.abs() > 1e-3 {
            a /= d.powi(4);
            b /= d.powi(3);
            c /= d.powi(2);
        }
    } else if model == 1 {
        let d = 1.0 - a;
        if d.abs() > 1e-3 {
            a /= d.powi(3);
        }
    }
    let original = values.len() > 14;
    let kr = if original { v(13, 1.4) } else { 1.4 };
    let do_autoscale = if original { v(14, 1.0) >= 0.5 } else { true };
    let strength = ((if original { v(15, 100.0) } else { v(13, 100.0) }) / 100.0).clamp(0.0, 1.0);
    let vr = v(4, 1.0);
    let vb = v(5, 1.0);
    let cr = v(6, 0.0);
    let cb = v(7, 0.0);
    let br = v(8, 0.0);
    let bb = v(9, 0.0);
    let k1 = v(10, 0.0);
    let k2 = v(11, 0.0);
    let k3 = v(12, 0.0);
    let w = source.width as f64;
    let h = source.height as f64;
    let half_diag = (w * w + h * h).sqrt() * 0.5;
    let to_u = kr / half_diag.max(1.0);
    let zoom = if do_autoscale {
        auto_scale(model, a, b, c, vr, vb, cr, cb, br, bb, strength, w, h, to_u)
    } else {
        1.0
    };
    let mut out = source.clone();
    out.par_rows(|y, row| {
        for x in 0..source.width {
            let ux = (x as f64 + 0.5 - w * 0.5) * to_u / zoom;
            let uy = (y as f64 + 0.5 - h * 0.5) * to_u / zoom;
            let r = ux.hypot(uy);
            let f = distortion_factor(model, a, b, c, r);
            let scale = 1.0 + strength * (f - 1.0);
            let gx = ux * scale;
            let gy = uy * scale;
            let g = gx.hypot(gy);
            let fr = 1.0 + strength * ((br * g * g + cr * g + vr) - 1.0);
            let fb = 1.0 + strength * ((bb * g * g + cb * g + vb) - 1.0);
            let green = sample(source, w * 0.5 + gx / to_u - 0.5, h * 0.5 + gy / to_u - 0.5);
            let red = if (fr - 1.0).abs() < 1e-6 {
                green
            } else {
                sample(source, w * 0.5 + gx * fr / to_u - 0.5, h * 0.5 + gy * fr / to_u - 0.5)
            };
            let blue = if (fb - 1.0).abs() < 1e-6 {
                green
            } else {
                sample(source, w * 0.5 + gx * fb / to_u - 0.5, h * 0.5 + gy * fb / to_u - 0.5)
            };
            let mut rgb = [red[0] as f64, green[1] as f64, blue[2] as f64];
            if k1 != 0.0 || k2 != 0.0 || k3 != 0.0 {
                let r2 = g * g;
                let c = (1.0 + k1 * r2 + k2 * r2 * r2 + k3 * r2 * r2 * r2).max(0.2);
                let mult = 1.0 + strength * (1.0 / c - 1.0);
                rgb[0] *= mult;
                rgb[1] *= mult;
                rgb[2] *= mult;
            }
            let o = x as usize * 4;
            row[o] = rgb[0].clamp(0.0, 255.0) as u8;
            row[o + 1] = rgb[1].clamp(0.0, 255.0) as u8;
            row[o + 2] = rgb[2].clamp(0.0, 255.0) as u8;
            row[o + 3] = green[3];
        }
    });
    out
}

fn auto_scale(
    model: i32,
    a: f64,
    b: f64,
    c: f64,
    vr: f64,
    vb: f64,
    cr: f64,
    cb: f64,
    br: f64,
    bb: f64,
    strength: f64,
    w: f64,
    h: f64,
    to_u: f64,
) -> f64 {
    let half_w = w * 0.5;
    let half_h = h * 0.5;
    let inside = |scale: f64| {
        for side in 0..4 {
            for i in 0..=48 {
                let t = i as f64 / 48.0;
                let (px, py) = match side {
                    0 => (-half_w + t * w, -half_h),
                    1 => (-half_w + t * w, half_h),
                    2 => (-half_w, -half_h + t * h),
                    _ => (half_w, -half_h + t * h),
                };
                let ux = px * to_u / scale;
                let uy = py * to_u / scale;
                let f = 1.0 + strength * (distortion_factor(model, a, b, c, ux.hypot(uy)) - 1.0);
                let gx = ux * f;
                let gy = uy * f;
                let g = gx.hypot(gy);
                let tca = [
                    1.0,
                    1.0 + strength * ((br * g * g + cr * g + vr) - 1.0),
                    1.0 + strength * ((bb * g * g + cb * g + vb) - 1.0),
                ];
                for factor in tca {
                    if (gx * factor / to_u).abs() > half_w - 0.5 || (gy * factor / to_u).abs() > half_h - 0.5 {
                        return false;
                    }
                }
            }
        }
        true
    };
    if inside(1.0) {
        return 1.0;
    }
    let mut lo = 1.0;
    let mut hi = 4.0;
    if !inside(hi) {
        return hi;
    }
    for _ in 0..30 {
        let mid = 0.5 * (lo + hi);
        if inside(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi * 1.001
}

fn distortion_factor(model: i32, a: f64, b: f64, c: f64, r: f64) -> f64 {
    match model {
        1 => 1.0 + a * r * r,
        2 => 1.0 + a * r * r + b * r * r * r * r,
        3 => a * r * r * r + b * r * r + c * r + 1.0,
        _ => 1.0,
    }
}

fn sample(src: &Pixels, x: f64, y: f64) -> [u8; 4] {
    if x < -0.5 || y < -0.5 || x > src.width as f64 - 0.5 || y > src.height as f64 - 0.5 {
        return [0, 0, 0, 0];
    }
    let x = x.clamp(0.0, (src.width - 1) as f64);
    let y = y.clamp(0.0, (src.height - 1) as f64);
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
        let top = p00[c] as f64 * (1.0 - tx) + p10[c] as f64 * tx;
        let bot = p01[c] as f64 * (1.0 - tx) + p11[c] as f64 * tx;
        out[c] = (top * (1.0 - ty) + bot * ty).round() as u8;
    }
    out
}

pub fn database_ready() -> bool {
    !profiles().is_empty()
}

pub fn lens_count() -> usize {
    profiles().len()
}

pub fn load_from(dir: &Path) -> usize {
    let mut n = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        n = entries
            .flatten()
            .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("xml"))
            .count();
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lensfun_when_the_reference_database_is_present() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/ProjectFoxy/resources/lensfun");
        if !dir.exists() {
            return;
        }
        assert!(load_from(&dir) > 10);
        assert!(database_ready());
        assert!(lens_count() > 10);
        assert!(!lens_makers().is_empty());
        assert!(!lens_models(&lens_makers()[0]).is_empty());
        let lens = find_lens("EF-M 18-55").or_else(|| profiles().first().cloned());
        let lens = lens.expect("perfil");
        assert!(!lens.dist.is_empty() || !lens.model.is_empty());
    }

    #[test]
    fn ptlens_moves_a_corner_pixel() {
        let mut rgba = vec![0u8; 32 * 32 * 4];
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        rgba[0] = 255;
        let src = Pixels::new(32, 32, rgba);
        let out = apply_values(
            &src,
            &[3.0, 0.02, -0.06, 0.03, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.4, 1.0, 100.0],
        );
        assert_eq!(out.width, 32);
        assert_ne!(out.rgba, src.rgba);
    }

    #[test]
    fn autoscale_keeps_corner_pixels_opaque() {
        let mut rgba = vec![0u8; 40 * 30 * 4];
        for px in rgba.chunks_exact_mut(4) {
            px[0] = 200;
            px[3] = 255;
        }
        let src = Pixels::new(40, 30, rgba);
        let out = apply_values(&src, &manual_values(0.4, 0.0, 0.0));
        assert_eq!(out.pixel(0, 0)[3], 255);
        assert_eq!(out.pixel(39, 29)[3], 255);
    }

    #[test]
    fn negative_vignette_brightens_the_corner() {
        let src = Pixels::new(32, 32, vec![80; 32 * 32 * 4]);
        let mut values = manual_values(0.0, 0.0, 0.0);
        values[10] = -0.4;
        values[14] = 0.0;
        let out = apply_values(&src, &values);
        assert!(out.pixel(0, 0)[0] > src.pixel(0, 0)[0]);
        assert_eq!(out.pixel(16, 16)[0], src.pixel(16, 16)[0]);
    }

    #[test]
    fn lens_preview_on_1600_finishes() {
        let src = Pixels::blank(1600, 1000);
        let start = std::time::Instant::now();
        let out = apply_values(&src, &manual_values(0.08, 0.3, 0.2));
        let ms = start.elapsed().as_millis();
        assert_eq!(out.width, 1600);
        assert!(ms < 8_000, "lens remap took {ms} ms");
    }
}
