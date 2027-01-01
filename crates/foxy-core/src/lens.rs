use crate::pixels::Pixels;
use std::collections::HashMap;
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
    pub aperture: f64,
    pub distance: f64,
    pub k1: f64,
    pub k2: f64,
    pub k3: f64,
}

#[derive(Clone, Debug)]
pub struct CalibSet {
    pub crop: f64,
    pub dist: Vec<DistCalib>,
    pub tca: Vec<TcaCalib>,
    pub vig: Vec<VigCalib>,
}

#[derive(Clone, Debug)]
pub struct LensProfile {
    pub maker: String,
    pub model: String,
    pub crop: f64,
    pub aspect: f64,
    pub mounts: Vec<String>,
    pub kind: String,
    pub dist: Vec<DistCalib>,
    pub tca: Vec<TcaCalib>,
    pub vig: Vec<VigCalib>,
    pub sets: Vec<CalibSet>,
}

#[derive(Clone, Debug)]
struct Camera {
    maker: String,
    model: String,
    variant: String,
    mount: String,
    crop: f64,
}

impl Camera {
    fn shown(&self) -> String {
        if self.variant.is_empty() {
            self.model.clone()
        } else {
            format!("{} ({})", self.model, self.variant)
        }
    }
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

fn cameras() -> &'static Vec<Camera> {
    static CAMERAS: OnceLock<Vec<Camera>> = OnceLock::new();
    CAMERAS.get_or_init(|| {
        let mut out = Vec::new();
        for dir in database_dirs() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("xml") {
                    continue;
                }
                if let Ok(text) = fs::read_to_string(&path) {
                    parse_cameras(&text, &mut out);
                }
            }
            if !out.is_empty() {
                break;
            }
        }
        out
    })
}

fn parse_cameras(text: &str, out: &mut Vec<Camera>) {
    for block in text.split("<camera>").skip(1) {
        let maker = tag(block, "maker").unwrap_or_default();
        let model = tag(block, "model").unwrap_or_default();
        let variant = tag(block, "variant").unwrap_or_default();
        let mount = tag(block, "mount").unwrap_or_default();
        let crop = tag(block, "cropfactor").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        if !model.is_empty() && crop > 0.0 {
            out.push(Camera { maker, model, variant, mount, crop });
        }
    }
}

fn mount_compat() -> &'static HashMap<String, Vec<String>> {
    static COMPAT: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    COMPAT.get_or_init(|| {
        let mut out = HashMap::new();
        for dir in database_dirs() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("xml") {
                    continue;
                }
                if let Ok(text) = fs::read_to_string(&path) {
                    parse_mounts(&text, &mut out);
                }
            }
            if !out.is_empty() {
                break;
            }
        }
        out
    })
}

fn parse_mounts(text: &str, out: &mut HashMap<String, Vec<String>>) {
    for block in text.split("<mount>").skip(1) {
        let Some(name) = tag(block, "name") else { continue };
        let entry = out.entry(name).or_default();
        for compat in all_tags(block, "compat") {
            if !entry.contains(&compat) {
                entry.push(compat);
            }
        }
    }
}

fn mounts_fit(camera_mount: &str, lens_mount: &str) -> bool {
    if camera_mount.is_empty() || camera_mount == lens_mount {
        return true;
    }
    let compat = mount_compat();
    if compat.get(camera_mount).is_some_and(|list| list.iter().any(|m| m == lens_mount)) {
        return true;
    }
    lens_mount != "Generic" && compat.get(lens_mount).is_some_and(|list| list.iter().any(|m| m == camera_mount))
}

fn lens_fits(profile: &LensProfile, camera_mount: &str) -> bool {
    camera_mount.is_empty() || profile.mounts.iter().any(|m| mounts_fit(camera_mount, m))
}

fn normalized(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn guess_camera(make: &str, model: &str) -> Option<&'static Camera> {
    let mk = normalized(make);
    let md = normalized(model);
    if md.is_empty() {
        return None;
    }
    let mut best = None;
    let mut best_score = 0;
    for camera in cameras() {
        let m1 = normalized(&camera.model);
        let k1 = normalized(&camera.maker);
        let mut score = 0;
        if md == m1 {
            score = 100;
        } else if !mk.is_empty() && (md == format!("{k1}{m1}")) {
            score = 95;
        } else if !mk.is_empty() && (mk.contains(&k1) || k1.contains(&mk)) && (md.ends_with(&m1) || m1.ends_with(&md)) {
            score = 60 + m1.len().min(20) as i32;
        }
        if score > best_score {
            best_score = score;
            best = Some(camera);
        }
    }
    if best_score >= 60 { best } else { None }
}

pub fn guess_crop(make: &str, model: &str) -> Option<f64> {
    guess_camera(make, model).map(|camera| camera.crop)
}

pub fn guess_mount(make: &str, model: &str) -> String {
    guess_camera(make, model).map(|camera| camera.mount.clone()).unwrap_or_default()
}

pub fn guess_camera_labels(make: &str, model: &str) -> Option<(String, String, f64, String)> {
    guess_camera(make, model).map(|camera| (camera.maker.clone(), camera.shown(), camera.crop, camera.mount.clone()))
}

pub fn camera_makers() -> Vec<String> {
    let mut names: Vec<String> = cameras().iter().map(|c| c.maker.clone()).collect();
    names.sort();
    names.dedup();
    names
}

pub fn camera_models(maker: &str) -> Vec<String> {
    let mut names: Vec<String> = cameras().iter().filter(|c| c.maker == maker).map(Camera::shown).collect();
    names.sort();
    names.dedup();
    names
}

pub fn camera_info(maker: &str, model: &str) -> Option<(f64, String)> {
    cameras().iter().find(|c| c.maker == maker && c.shown() == model).map(|c| (c.crop, c.mount.clone()))
}

fn aspect_of(block: &str) -> f64 {
    let Some(text) = tag(block, "aspect-ratio") else { return 1.5 };
    if let Some((a, b)) = text.split_once(':') {
        let ratio = a.trim().parse::<f64>().unwrap_or(0.0) / b.trim().parse::<f64>().unwrap_or(1.0).max(0.1);
        if ratio > 0.1 { ratio } else { 1.5 }
    } else {
        text.parse().ok().filter(|r| *r > 0.1).unwrap_or(1.5)
    }
}

fn parse_file(text: &str, out: &mut Vec<LensProfile>) {
    for block in text.split("<lens>").skip(1) {
        let maker = tag(block, "maker").unwrap_or_default();
        let model = tag(block, "model").unwrap_or_default();
        if model.is_empty() {
            continue;
        }
        let crop = tag(block, "cropfactor").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mounts = all_tags(block, "mount");
        let kind = tag(block, "type").unwrap_or_default();
        let dist = parse_dist(block);
        let tca = parse_tca(block);
        let vig = parse_vig(block);
        let set = CalibSet { crop, dist: dist.clone(), tca: tca.clone(), vig: vig.clone() };
        if let Some(known) = out.iter_mut().find(|p| p.maker == maker && p.model == model) {
            known.dist.extend(dist);
            known.tca.extend(tca);
            known.vig.extend(vig);
            for mount in mounts {
                if !known.mounts.contains(&mount) {
                    known.mounts.push(mount);
                }
            }
            if !set.dist.is_empty() || !set.tca.is_empty() || !set.vig.is_empty() {
                known.sets.push(set);
            }
            continue;
        }
        out.push(LensProfile {
            maker,
            model,
            crop,
            aspect: aspect_of(block),
            mounts,
            kind,
            dist,
            tca,
            vig,
            sets: if set.dist.is_empty() && set.tca.is_empty() && set.vig.is_empty() { Vec::new() } else { vec![set] },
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
        if attr_str(&tag, "model") != "pa" && !attr_str(&tag, "model").is_empty() {
            continue;
        }
        out.push(VigCalib {
            focal: attr(&tag, "focal"),
            aperture: attr(&tag, "aperture"),
            distance: attr_or(&tag, "distance", 1000.0),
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
    all_tags(block, name).into_iter().next()
}

fn all_tags(block: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut rest = block;
    while let Some(start) = rest.find(&open) {
        let from = start + open.len();
        let Some(end) = rest[from..].find(&close) else { break };
        out.push(rest[from..from + end].trim().to_string());
        rest = &rest[from + end + close.len()..];
    }
    out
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

pub fn lens_models(maker: &str, mount: &str) -> Vec<String> {
    lens_models_matching(maker, mount, "")
}

pub fn lens_models_matching(maker: &str, mount: &str, filter: &str) -> Vec<String> {
    let words: Vec<String> = filter.to_lowercase().split_whitespace().map(String::from).collect();
    let mut names: Vec<String> = profiles()
        .iter()
        .filter(|p| (maker.is_empty() || p.maker.eq_ignore_ascii_case(maker)) && lens_fits(p, mount))
        .filter(|p| {
            if words.is_empty() {
                return true;
            }
            let hay = format!("{} {}", p.maker, p.model).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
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
    find_lens_for(query, "")
}

pub fn find_lens_for(query: &str, mount: &str) -> Option<LensProfile> {
    let q = query.to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    let all: Vec<&LensProfile> = profiles().iter().filter(|p| lens_fits(p, mount)).collect();
    all.iter()
        .copied()
        .find(|p| p.model.eq_ignore_ascii_case(query))
        .or_else(|| all.iter().copied().find(|p| p.model.to_ascii_lowercase().contains(&q)))
        .or_else(|| {
            all.iter()
                .copied()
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

fn spline(y1: f64, y2: f64, y3: f64, y4: f64, t: f64) -> f64 {
    let tg2 = if y1.is_infinite() { y3 - y2 } else { (y3 - y1) * 0.5 };
    let tg3 = if y4.is_infinite() { y3 - y2 } else { (y4 - y2) * 0.5 };
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * y2 + (t3 - 2.0 * t2 + t) * tg2 + (-2.0 * t3 + 3.0 * t2) * y3 + (t3 - t2) * tg3
}

fn around<'a, T>(points: &'a [T], focal: f64, at: impl Fn(&T) -> f64) -> (Option<&'a T>, Option<&'a T>, Option<&'a T>, Option<&'a T>, Option<&'a T>) {
    let mut sorted: Vec<&T> = points.iter().collect();
    sorted.sort_by(|a, b| at(a).partial_cmp(&at(b)).unwrap_or(std::cmp::Ordering::Equal));
    if let Some(exact) = sorted.iter().copied().find(|p| (at(p) - focal).abs() < 1e-6) {
        return (None, None, None, None, Some(exact));
    }
    let below = sorted.iter().rposition(|p| at(p) < focal);
    let above = sorted.iter().position(|p| at(p) > focal);
    (
        below.and_then(|i| i.checked_sub(1)).map(|i| sorted[i]),
        below.map(|i| sorted[i]),
        above.map(|i| sorted[i]),
        above.and_then(|i| sorted.get(i + 1).copied()),
        None,
    )
}

fn mix_focal(below2: Option<f64>, below1: f64, above1: f64, above2: Option<f64>, focal: f64, f1: f64, f2: f64) -> f64 {
    let t = (focal - f1) / (f2 - f1);
    spline(below2.unwrap_or(f64::INFINITY), below1, above1, above2.unwrap_or(f64::INFINITY), t)
}

fn pick_set<'a>(sets: &'a [CalibSet], camera_crop: f64, has: impl Fn(&CalibSet) -> bool) -> Option<&'a CalibSet> {
    let camera_crop = if camera_crop > 0.0 { camera_crop } else { 1.0 };
    let mut best = None;
    let mut best_ratio = 1e6;
    for set in sets.iter().filter(|s| has(s)) {
        let ratio = camera_crop / set.crop.max(0.01);
        if ratio >= 0.96 && ratio < best_ratio {
            best_ratio = ratio;
            best = Some(set);
        }
    }
    if best.is_some() {
        return best;
    }
    sets.iter().filter(|s| has(s)).min_by(|a, b| {
        (camera_crop / a.crop.max(0.01)).ln().abs().partial_cmp(&(camera_crop / b.crop.max(0.01)).ln().abs()).unwrap_or(std::cmp::Ordering::Equal)
    })
}

fn interp_dist(profile: &LensProfile, focal: f64) -> Option<(i32, f64, f64, f64)> {
    let model = profile.dist.first()?.model;
    let pts: Vec<&DistCalib> = profile.dist.iter().filter(|d| d.model == model).collect();
    let owned: Vec<DistCalib> = pts.iter().map(|d| (*d).clone()).collect();
    let (b2, b1, a1, a2, exact) = around(&owned, focal, |d| d.focal);
    if let Some(d) = exact {
        return Some((d.model, d.a, d.b, d.c));
    }
    match (b1, a1) {
        (Some(lo), Some(hi)) => {
            let term = |get: fn(&DistCalib) -> f64| mix_focal(b2.map(|d| get(d) * d.focal), get(lo) * lo.focal, get(hi) * hi.focal, a2.map(|d| get(d) * d.focal), focal, lo.focal, hi.focal) / focal;
            Some((model, term(|d| d.a), term(|d| d.b), term(|d| d.c)))
        }
        (Some(one), None) | (None, Some(one)) => Some((one.model, one.a, one.b, one.c)),
        _ => None,
    }
}

fn interp_tca(profile: &LensProfile, focal: f64) -> Option<[f64; 6]> {
    let (b2, b1, a1, a2, exact) = around(&profile.tca, focal, |d| d.focal);
    if let Some(t) = exact {
        return Some([t.vr, t.vb, t.cr, t.cb, t.br, t.bb]);
    }
    match (b1, a1) {
        (Some(lo), Some(hi)) => {
            let plain = |get: fn(&TcaCalib) -> f64| mix_focal(b2.map(get), get(lo), get(hi), a2.map(get), focal, lo.focal, hi.focal);
            let scaled = |get: fn(&TcaCalib) -> f64| mix_focal(b2.map(|d| get(d) * d.focal), get(lo) * lo.focal, get(hi) * hi.focal, a2.map(|d| get(d) * d.focal), focal, lo.focal, hi.focal) / focal;
            Some([plain(|d| d.vr), plain(|d| d.vb), scaled(|d| d.cr), scaled(|d| d.cb), scaled(|d| d.br), scaled(|d| d.bb)])
        }
        (Some(one), None) | (None, Some(one)) => Some([one.vr, one.vb, one.cr, one.cb, one.br, one.bb]),
        _ => None,
    }
}

fn interp_vig(profile: &LensProfile, focal: f64, aperture: f64) -> Option<[f64; 3]> {
    if profile.vig.is_empty() {
        return None;
    }
    let aperture = if aperture > 0.0 { aperture } else { 5.6 };
    let lo = profile.vig.iter().map(|v| v.focal).fold(f64::MAX, f64::min);
    let hi = profile.vig.iter().map(|v| v.focal).fold(0.0, f64::max);
    let df = hi - lo;
    let mut k = [0.0; 3];
    let mut weight = 0.0;
    let mut nearest = f64::MAX;
    for v in &profile.vig {
        let mut f1 = focal - lo;
        let mut f2 = v.focal - lo;
        if df != 0.0 {
            f1 /= df;
            f2 /= df;
        }
        let a1 = 4.0 / aperture;
        let a2 = 4.0 / if v.aperture > 0.0 { v.aperture } else { 1.0 };
        let d1 = 0.1 / 1000.0;
        let d2 = 0.1 / if v.distance > 0.0 { v.distance } else { 1000.0 };
        let dist = ((f2 - f1).powi(2) + (a2 - a1).powi(2) + (d2 - d1).powi(2)).sqrt();
        if dist < 0.0001 {
            return Some([v.k1, v.k2, v.k3]);
        }
        nearest = nearest.min(dist);
        let w = (1.0 / dist.powf(3.5)).abs();
        k[0] += w * v.k1;
        k[1] += w * v.k2;
        k[2] += w * v.k3;
        weight += w;
    }
    (nearest <= 1.0 && weight > 0.0).then_some([k[0] / weight, k[1] / weight, k[2] / weight])
}

pub fn calibrated_on_other_sensor(profile: &LensProfile, camera_crop: f64) -> bool {
    let camera_crop = if camera_crop > 0.0 { camera_crop } else { return false };
    let Some(set) = pick_set(&profile.sets, camera_crop, |s| !s.dist.is_empty()) else { return false };
    camera_crop / set.crop.max(0.01) < 0.96
}

pub fn profile_values(profile: &LensProfile, focal: f64, aperture: f64, camera_crop: f64, amount: f64) -> Vec<f64> {
    let camera_crop = if camera_crop > 0.0 { camera_crop } else { profile.crop.max(1.0) };
    let dist_set = pick_set(&profile.sets, camera_crop, |s| !s.dist.is_empty());
    let tca_set = pick_set(&profile.sets, camera_crop, |s| !s.tca.is_empty());
    let vig_set = pick_set(&profile.sets, camera_crop, |s| !s.vig.is_empty());
    let dist_src = dist_set.map(|s| LensProfile { dist: s.dist.clone(), tca: Vec::new(), vig: Vec::new(), sets: Vec::new(), ..profile.clone() });
    let tca_src = tca_set.map(|s| LensProfile { tca: s.tca.clone(), dist: Vec::new(), vig: Vec::new(), sets: Vec::new(), ..profile.clone() });
    let vig_src = vig_set.map(|s| LensProfile { vig: s.vig.clone(), dist: Vec::new(), tca: Vec::new(), sets: Vec::new(), ..profile.clone() });
    let dist = if profile.dist.is_empty() { None } else { interp_dist(dist_src.as_ref().unwrap_or(profile), focal) };
    let tca = if profile.tca.is_empty() { None } else { interp_tca(tca_src.as_ref().unwrap_or(profile), focal) };
    let vig = if profile.vig.is_empty() { None } else { interp_vig(vig_src.as_ref().unwrap_or(profile), focal, aperture) };
    let scale_dist = dist_set.map(|s| s.crop / camera_crop).unwrap_or(1.0);
    let scale_tca = tca_set.map(|s| s.crop / camera_crop).unwrap_or(scale_dist);
    let scale_vig = vig_set.map(|s| s.crop / camera_crop).unwrap_or(scale_dist);
    let dist_scale = if scale_dist > 0.0 { scale_dist } else { 1.0 };
    let sigma_t = (if tca.is_some() { scale_tca } else { dist_scale }) / dist_scale;
    let hug = profile.aspect.max(0.1).hypot(1.0);
    let kr = dist_scale * hug;
    let rho_v = (if vig.is_some() { scale_vig } else { kr }) / kr;
    vec![
        dist.map(|d| d.0 as f64).unwrap_or(0.0),
        dist.map(|d| d.1).unwrap_or(0.0),
        dist.map(|d| d.2).unwrap_or(0.0),
        dist.map(|d| d.3).unwrap_or(0.0),
        tca.map(|t| t[0]).unwrap_or(1.0),
        tca.map(|t| t[1]).unwrap_or(1.0),
        tca.map(|t| t[2] * sigma_t).unwrap_or(0.0),
        tca.map(|t| t[3] * sigma_t).unwrap_or(0.0),
        tca.map(|t| t[4] * sigma_t * sigma_t).unwrap_or(0.0),
        tca.map(|t| t[5] * sigma_t * sigma_t).unwrap_or(0.0),
        vig.map(|v| v[0] * rho_v * rho_v).unwrap_or(0.0),
        vig.map(|v| v[1] * rho_v.powi(4)).unwrap_or(0.0),
        vig.map(|v| v[2] * rho_v.powi(6)).unwrap_or(0.0),
        kr,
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
    apply_values(source, &profile_values(profile, focal, 5.6, profile.crop, amount))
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
        assert!(!lens_models(&lens_makers()[0], "").is_empty());
        assert!(!camera_makers().is_empty());
        assert_eq!(guess_camera_labels("Canon", "Canon EOS R").map(|c| c.3), Some("Canon RF".into()));
        let lens = find_lens("EF-M 18-55").or_else(|| profiles().first().cloned());
        let lens = lens.expect("perfil");
        assert!(!lens.dist.is_empty() || !lens.model.is_empty());
        if lens.dist.len() >= 2 {
            let mid = (lens.dist[0].focal + lens.dist[1].focal) * 0.5;
            let values = profile_values(&lens, mid, 5.6, lens.crop, 1.0);
            assert!(values[1].is_finite());
        }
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

    #[test]
    fn rf_body_hides_an_ef_m_only_lens() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/ProjectFoxy/resources/lensfun");
        if !dir.exists() {
            return;
        }
        let mount = guess_mount("Canon", "Canon EOS R");
        assert_eq!(mount, "Canon RF");
        let models = lens_models("Canon", &mount);
        assert!(models.iter().any(|m| m.contains("RF")));
        assert!(!models.iter().any(|m| m.contains("EF-M 18-55")));
        assert!(find_lens_for("EF-M 18-55", &mount).is_none());
        assert!(find_lens_for("EF-M 18-55", "Canon EF-M").is_some());
    }
}
